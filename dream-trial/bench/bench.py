#!/usr/bin/env python3
"""Measures the speed and memory of Vouy engines, side by side on this machine."""
import argparse
import json
import os
import re
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent / "conformance"))

from lib.readers import sealed

TASK = "Please carry out the steps that I described in the project file"
ANSWER = "The change is in place. I read the module, moved the check to the caller and ran the tests. " * 4
CHUNKS = 2000


def event(delta, finish=None):
    whole = {"id": "chat-1", "object": "chat.completion.chunk", "created": 1, "model": "fake-model", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
    return b"data: " + json.dumps(whole).encode() + b"\n\n"


def text_reply(*parts):
    return [event({"role": "assistant", "content": ""}), *(event({"content": part}) for part in parts), event({}, "stop"), b"data: [DONE]\n\n"]


def call_reply(name, arguments, number):
    call = {"index": 0, "id": f"call_{number}", "type": "function", "function": {"name": name, "arguments": json.dumps(arguments)}}
    return [event({"role": "assistant", "content": ""}), event({"tool_calls": [call]}), event({}, "tool_calls"), b"data: [DONE]\n\n"]


class Provider:
    def __init__(self):
        self.replies = []
        self.arrivals = []
        self.answers = []
        self.last = b""
        self.listener = socket.create_server(("127.0.0.1", 0), backlog=64)
        self.port = self.listener.getsockname()[1]
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            try:
                connection, _ = self.listener.accept()
            except OSError:
                return
            threading.Thread(target=self.answer, args=(connection,), daemon=True).start()

    def answer(self, connection):
        with connection:
            connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            data = b""
            while b"\r\n\r\n" not in data:
                block = connection.recv(65536)
                if not block:
                    return
                data += block
            head, _, body = data.partition(b"\r\n\r\n")
            found = re.search(rb"content-length: *(\d+)", head, re.I)
            blocks, left = [body], (int(found[1]) if found else 0) - len(body)
            while left > 0:
                block = connection.recv(min(left, 1 << 20))
                if not block:
                    return
                blocks.append(block)
                left -= len(block)
            if not head.startswith(b"POST"):
                connection.sendall(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                return
            self.arrivals.append(time.perf_counter())
            self.last = b"".join(blocks)
            if not self.replies:
                print(f"an unexpected model request that ends with {self.last[-300:]!r}", file=sys.stderr)
                connection.sendall(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                return
            pieces = self.replies.pop(0)
            sent = b"".join(b"%x\r\n%s\r\n" % (len(piece), piece) for piece in pieces)
            self.answers.append(time.perf_counter())
            connection.sendall(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n" + sent + b"0\r\n\r\n")


class Engine:
    def __init__(self, bench, home, command):
        environment = {
            "PATH": "/usr/local/bin:/usr/bin:/bin", "HOME": str(home), "TMPDIR": str(bench.folder / "tmp"), "SHELL": "/bin/bash", "LANG": "C.UTF-8",
            "NO_PROXY": "127.0.0.1,localhost", "VOUY_LOCAL_TITLES": "1", "VOUY_DISABLE_KEYCHAIN": "1", "VOUY_AUTO_UPGRADE": "0", "VOUY_CACHE_WARMING": "0", "VOUY_NO_OPEN_BROWSER": "1",
        }
        self.bench = bench
        self.next_id = 0
        self.first_text = None
        self.bytes = 0
        self.began = time.perf_counter()
        self.process = subprocess.Popen([command, "acp"], env=environment, cwd=str(home), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, start_new_session=True)
        bench.engines.append(self)

    def call(self, method, params):
        self.next_id += 1
        self.first_text = None
        mark = b'"id":%d,' % self.next_id
        end = b'"id":%d}' % self.next_id
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}).encode() + b"\n")
        self.process.stdin.flush()
        for line in self.process.stdout:
            self.bytes += len(line)
            if self.first_text is None and b'"agent_message_chunk"' in line:
                self.first_text = time.perf_counter()
            if b'"method":"session/update"' in line or mark not in line and not line.rstrip().endswith(end):
                continue
            message = json.loads(line)
            if message.get("id") == self.next_id and "method" not in message:
                if "error" in message:
                    raise SystemExit(f"{self.process.args[0]}: {method} was refused: {message['error']}")
                return message["result"]
        raise SystemExit(f"{self.process.args[0]} ended during {method}")

    def initialize(self):
        return self.call("initialize", {"protocolVersion": 1, "clientCapabilities": {"fs": {"readTextFile": False, "writeTextFile": False}, "terminal": False, "session": {"notices": {}}, "_meta": {"vouy": {"configOptionUpdates": True}}}, "clientInfo": {"name": "vouy-app", "version": "0"}})

    def open(self, folder):
        self.session = self.call("session/new", {"cwd": str(folder), "mcpServers": []})["sessionId"]
        self.call("session/set_config_option", {"sessionId": self.session, "configId": "mode", "value": "full-access"})

    def ask(self, *replies):
        self.bench.provider.replies[:] = replies
        end = self.call("session/prompt", {"sessionId": self.session, "prompt": [{"type": "text", "text": TASK}]})
        if end["stopReason"] != "end_turn" or self.bench.provider.replies:
            raise SystemExit(f"{self.process.args[0]}: the turn ended with {end}")

    def busy(self):
        return time.clock_gettime_ns((~self.process.pid << 3) | 2) / 1e6

    def memory(self, name):
        found = re.search(rf"{name}:\s+(\d+) kB", Path(f"/proc/{self.process.pid}/status").read_text())
        return int(found[1]) / 1024

    def stop(self):
        began = time.perf_counter()
        self.process.stdin.close()
        self.process.stdout.read()
        self.process.wait(20)
        return (time.perf_counter() - began) * 1000


class Bench:
    def __init__(self, folder, commands, repository, turns, prompts):
        self.folder = Path(folder)
        (self.folder / "tmp").mkdir()
        self.commands = commands
        self.repository = repository
        self.turns = turns
        self.prompts = prompts
        self.provider = Provider()
        self.engines = []
        self.numbers = {name: {} for name in commands}
        self.homes = {}
        self.saved = {}
        self.loads = {}
        for name in commands:
            home = self.folder / name / "home"
            (home / ".vouy").mkdir(parents=True, mode=0o700)
            (home / "work").mkdir()
            connection = {"protocol": "openai-chat-completions", "base_url": f"http://127.0.0.1:{self.provider.port}/v1", "auth": {"type": "none"}, "model_metadata": {"fake-model": {"context_window": 2000000, "supports_tool_use": True}}}
            (home / ".vouy/settings.json").write_text(json.dumps({"provider": "fake", "models": {"fake": "fake-model"}, "providers": {"fake": connection}}))
            self.homes[name] = home
            self.saved[name] = self.save_long_chat(home, f"long-chat-{name}", self.find_prefs(name))

    def find_prefs(self, name):
        engine = self.start(name)
        engine.open(self.homes[name] / "work")
        engine.ask(text_reply("Ready."))
        engine.stop()
        log = self.homes[name] / ".vouy/sessions/v2" / engine.session / "log.jsonl"
        records = [json.loads(line) for line in log.read_text().splitlines()]
        return [record["value"] for record in records if record.get("key") == "prefs"][-1]

    def save_long_chat(self, home, chat, prefs):
        folder = home / ".vouy/sessions/v2" / chat
        (folder / "blobs").mkdir(parents=True)
        (folder / "lock").touch()
        workspace = str(home / "work")
        stamp = 1700000000000
        records = [{"kind": "session_created", "id": chat, "workspace": workspace, "role": "root", "host": "app"}]
        values = {"prefs": prefs, "permissions": {"schema_version": 2, "next_generation": 1, "rules": []}, "language": "und"}
        records += [{"kind": "set", "key": key, "value": value} for key, value in values.items()]
        for number in range(1, self.turns + 1):
            records.append({"kind": "turn_started", "turn": number})
            records.append({"kind": "item", "turn": number, "type": "user", "data": {"text": f"Question {number}: {TASK}", "images": [], "work_id": None}})
            records.append({"kind": "item", "turn": number, "type": "assistant", "data": {"text": f"Answer {number}: {ANSWER}", "standalone_response": False}})
            records.append({"kind": "item", "turn": number, "type": "turn_end", "data": {"files": []}})
            records.append({"kind": "turn_committed", "turn": number})
        records += [{"kind": "set", "key": "title", "value": "A long chat"}, {"kind": "closed"}]
        log = "".join(sealed({"v": 1, "seq": number, "ts": stamp, **record}) for number, record in enumerate(records, 1))
        row = {"op": "put", "id": chat, "role": "root", "host": "app", "title": "A long chat", "workspace": workspace, "origin": workspace, "created": stamp, "updated": stamp, "turns": self.turns, "opened": [0, 0, 0, 0, 0]}
        (home / ".vouy/sessions/v2/index.jsonl").write_text(sealed(row))
        return folder / "log.jsonl", log

    def note(self, name, what, value):
        self.numbers[name].setdefault(what, []).append(value)

    def timed(self, engine, name, what, work):
        busy, began = engine.busy(), time.perf_counter()
        work()
        self.note(name, f"{what} (ms)", (time.perf_counter() - began) * 1000)
        self.note(name, f"{what}, processor (ms)", engine.busy() - busy)

    def start(self, name):
        engine = Engine(self, self.homes[name], self.commands[name])
        engine.initialize()
        return engine

    def short(self, name):
        home = self.homes[name]
        engine = Engine(self, home, self.commands[name])
        engine.initialize()
        self.note(name, "start to initialize (ms)", (time.perf_counter() - engine.began) * 1000)
        self.note(name, "memory after initialize (MiB)", engine.memory("VmRSS"))
        began = time.perf_counter()
        engine.open(home / "work")
        self.note(name, "session/new and mode (ms)", (time.perf_counter() - began) * 1000)
        for turn in ("first", "second"):
            began = time.perf_counter()
            engine.ask(text_reply("Hello there."))
            self.note(name, f"{turn} prompt to first token (ms)", (engine.first_text - began) * 1000)
        self.note(name, "memory after two prompts (MiB)", engine.memory("VmRSS"))
        self.note(name, "stop (ms)", engine.stop())

    def stream(self, name):
        engine = self.start(name)
        engine.open(self.homes[name] / "work")
        engine.ask(text_reply("Ready."))
        self.timed(engine, name, f"answer of {CHUNKS} chunks", lambda: engine.ask(text_reply(*(f"word {number} " for number in range(CHUNKS)))))
        engine.stop()

    def tools(self, name):
        engine = self.start(name)
        engine.open(self.repository)
        engine.ask(text_reply("Ready."))
        calls = {
            "grep, many matches": ("grep_files", {"pattern": "return"}),
            "grep, no match": ("grep_files", {"pattern": "zq" + "xjk" + "vwq"}),
            "grep, expression": ("grep_files", {"pattern": "fn +read[A-Z][A-Za-z]*\\("}),
            "glob": ("glob_files", {"pattern": "**/*.zig"}),
        }
        for number, (what, (tool, arguments)) in enumerate(calls.items()):
            self.timed(engine, name, what, lambda: engine.ask(call_reply(tool, arguments, number), text_reply("Done.")))
        self.note(name, "peak memory after searches (MiB)", engine.memory("VmHWM"))
        engine.stop()

    def shell(self, name):
        engine = self.start(name)
        engine.open(self.homes[name] / "work")
        engine.ask(text_reply("Ready."))
        for what, command in {"shell, true": "true", "shell, 14 MB of output": "seq 1 2000000"}.items():
            self.timed(engine, name, what, lambda: engine.ask(call_reply("shell", {"action": "run", "command": command}, 1), text_reply("Done.")))
        self.note(name, "peak memory after shell (MiB)", engine.memory("VmHWM"))
        engine.stop()

    def long_chat(self, name):
        engine = self.start(name)
        engine.open(self.homes[name] / "work")

        def play():
            for number in range(self.prompts):
                engine.ask(text_reply(f"Answer {number}: {ANSWER}"))

        self.timed(engine, name, f"{self.prompts} prompts", play)
        self.note(name, f"memory after {self.prompts} prompts (MiB)", engine.memory("VmRSS"))
        self.note(name, f"peak memory of {self.prompts} prompts (MiB)", engine.memory("VmHWM"))
        engine.stop()

    def load(self, name):
        log, text = self.saved[name]
        log.write_text(text)
        self.loads[name] = self.loads.get(name, 0) + 1
        is_fresh = self.loads[name] < 3
        if is_fresh:
            shutil.rmtree(log.parent / "blobs", ignore_errors=True)
            (log.parent / "blobs").mkdir()
        engine = self.start(name)
        engine.session = log.parent.name
        whole = {"sessionId": engine.session, "cwd": str(self.homes[name] / "work"), "mcpServers": []}
        self.timed(engine, name, f"load {self.turns} turns, whole", lambda: engine.call("session/load", whole))
        self.note(name, "load, written to the app (MB)", engine.bytes / 1e6)
        self.note(name, "peak memory of the load (MiB)", engine.memory("VmHWM"))
        engine.stop()
        engine = self.start(name)
        engine.session = log.parent.name
        self.timed(engine, name, f"load {self.turns} turns, newest page", lambda: engine.call("session/load", {**whole, "_meta": {"vouy": {"historyPages": True}}}))
        self.timed(engine, name, "prompt after the load, records are new" if is_fresh else "prompt after the load, records are there", lambda: engine.ask(text_reply("More.")))
        self.note(name, "peak memory of load and prompt (MiB)", engine.memory("VmHWM"))
        engine.stop()

    def close(self):
        for engine in self.engines:
            if engine.process.poll() is None:
                try:
                    os.killpg(engine.process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                engine.process.wait(10)
        self.provider.listener.close()


def build_times(compiler, folder):
    times = []
    for extra in ([], ["-O"]):
        cache = folder / f"cache{len(times)}"
        began = time.perf_counter()
        subprocess.run([compiler, "build", *extra, "--cache", str(cache), "-o", str(folder / "built"), "src/main.dream"], cwd=HERE.parent, check=True, capture_output=True)
        times.append(time.perf_counter() - began)
    return times


def shown(values):
    if values is None:
        return "-"
    middle = statistics.median(values)
    digits = 0 if middle >= 100 else 1
    return f"{middle:.{digits}f} ({min(values):.{digits}f} to {max(values):.{digits}f})"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ours", nargs="?", default=str(HERE.parent / "out/vouy-dream"))
    parser.add_argument("other", nargs="?", help="a second engine to compare with")
    parser.add_argument("--rounds", type=int, default=3, help="rounds of the short measurements; the long ones take fewer")
    parser.add_argument("--turns", type=int, default=2000)
    parser.add_argument("--prompts", type=int, default=200)
    parser.add_argument("--only", action="append", default=[], choices=["short", "stream", "tools", "shell", "long_chat", "load"])
    parser.add_argument("--repository", default=str(HERE.parent.parent), help="the folder to search")
    parser.add_argument("--work", help="where the throwaway folder goes")
    parser.add_argument("--build", metavar="DREAM", help="also measure a build from nothing with this compiler")
    parser.add_argument("--json", metavar="FILE")
    options = parser.parse_args()
    commands = {"dream": os.path.abspath(options.ours)}
    if options.other:
        commands["other"] = os.path.abspath(options.other)
    if options.work:
        os.makedirs(options.work, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix="bench-", dir=options.work))
    began = time.perf_counter()
    bench = Bench(folder, commands, options.repository, options.turns, options.prompts)
    rounds = {"short": options.rounds * 2, "stream": options.rounds, "tools": options.rounds, "shell": options.rounds, "long_chat": max(1, options.rounds // 2), "load": max(1, options.rounds // 2 + 1)}
    try:
        for part, count in rounds.items():
            if options.only and part not in options.only:
                continue
            for number in range(count):
                names = list(commands) if number % 2 == 0 else list(commands)[::-1]
                for name in names:
                    getattr(bench, part)(name)
        for name, command in commands.items():
            bench.note(name, "program size (MiB)", os.path.getsize(command) / 1048576)
        if options.build:
            debug, release = build_times(options.build, folder)
            bench.note("dream", "build, not optimized (s)", debug)
            bench.note("dream", "build, optimized (s)", release)
    finally:
        bench.close()
        shutil.rmtree(folder, ignore_errors=True)
    lines = list(dict.fromkeys(what for values in bench.numbers.values() for what in values))
    print(f"{'median (lowest to highest)':<56}" + "".join(f"{name:>28}" for name in commands) + (f"{'dream / other':>16}" if options.other else ""))
    for what in lines:
        cells = [bench.numbers[name].get(what) for name in commands]
        ratio = ""
        if len(cells) == 2 and None not in cells and statistics.median(cells[1]) > 0:
            ratio = f"{statistics.median(cells[0]) / statistics.median(cells[1]):>16.2f}"
        print(f"{what:<56}" + "".join(f"{shown(cell):>28}" for cell in cells) + ratio)
    print(f"took {time.perf_counter() - began:.0f} s, load average {os.getloadavg()[0]:.1f} on {os.cpu_count()} processors")
    if options.json:
        Path(options.json).write_text(json.dumps(bench.numbers, indent=1))


if __name__ == "__main__":
    main()
