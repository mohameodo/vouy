#!/usr/bin/env python3
import ctypes
import http.client
import json
import os
import signal
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HOME = Path(os.environ["HOME"])
SESSIONS = HOME / ".vouy/sessions/v2"


def update_of(message):
    return message.get("params", {}).get("update", {}) if message.get("method") == "session/update" else {}


def chatter(message):
    return [b"debug: a line for people\n", message]


def question_marks(message):
    update = update_of(message)
    if update.get("sessionUpdate") == "agent_message_chunk":
        update["content"]["text"] = update["content"]["text"].encode("ascii", "replace").decode()
    return [message]


def says_all_is_well(message):
    if "stopReason" in (message.get("result") or {}):
        message["result"]["stopReason"] = "end_turn"
    return [message]


def loses_usage(message):
    if "usage" in (message.get("result") or {}):
        message["result"]["usage"] = {}
    return [message]


def says_it_twice(message):
    return [message, message] if update_of(message).get("sessionUpdate") == "agent_message_chunk" else [message]


def hides_old_prompts(message):
    return [] if update_of(message).get("sessionUpdate") == "user_message_chunk" else [message]


def hides_recovery(message):
    return [] if "_meta" in update_of(message) and update_of(message).get("sessionUpdate") == "session_info_update" else [message]


def wrong_error_code(message):
    if "error" in message:
        message["error"]["code"] = -32000
    return [message]


def swallows_cancel(message):
    return [] if message.get("method") == "session/cancel" else [message]


def forgets(body):
    kept = [m for m in body.get("messages", []) if m["role"] == "system"]
    body["messages"] = kept + body.get("messages", [])[-1:]


def without_tools(body):
    body.pop("tools", None)


def half_the_result(body):
    for message in body.get("messages", []):
        if message["role"] == "tool":
            message["content"] = message["content"][:10]


def flips_a_checksum():
    for path in SESSIONS.glob("*/log.jsonl"):
        data = path.read_bytes()
        at = data.rfind(b'"crc":"') + 7
        path.write_bytes(data[:at] + (b"0" if data[at:at + 1] != b"0" else b"1") + data[at + 1:])


def cuts_the_index():
    path = SESSIONS / "index.jsonl"
    if path.exists():
        path.write_bytes(path.read_bytes()[:-30])


def opens_files_to_all():
    for path in SESSIONS.rglob("*"):
        path.chmod(0o755 if path.is_dir() else 0o644)


def ignores_locks():
    for path in SESSIONS.glob("*/lock"):
        path.unlink()
        path.touch(0o600)


OUTPUT = {f.__name__: f for f in (chatter, question_marks, says_all_is_well, loses_usage, says_it_twice, hides_old_prompts, hides_recovery, wrong_error_code)}
INPUT = {f.__name__: f for f in (swallows_cancel,)}
REQUEST = {f.__name__: f for f in (forgets, without_tools, half_the_result)}
AT_EXIT = {f.__name__: f for f in (flips_a_checksum, cuts_the_index, opens_files_to_all)}
AT_START = {f.__name__: f for f in (ignores_locks,)}
OTHER = ("nothing", "never_ends", "fork_says_no")
NAMES = [*OUTPUT, *INPUT, *REQUEST, *AT_EXIT, *AT_START, *OTHER]


def relay_requests(change):
    path = HOME / ".vouy/settings.json"
    settings = json.loads(path.read_text())
    connection = settings["providers"]["fake"]
    port = int(connection["base_url"].split(":")[2].split("/")[0])
    memory = HOME / "relay.json"
    own, target = json.loads(memory.read_text()) if memory.exists() else (0, port)

    class Relay(BaseHTTPRequestHandler):
        def log_message(self, *arguments):
            pass

        def do_POST(self):
            self.close_connection = True
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            change(body)
            headers = {k: v for k, v in self.headers.items() if k.lower() not in ("content-length", "host")}
            upstream = http.client.HTTPConnection("127.0.0.1", target)
            upstream.request("POST", self.path, json.dumps(body, ensure_ascii=False).encode(), headers)
            answer = upstream.getresponse()
            self.send_response(answer.status)
            for name, value in answer.getheaders():
                if name.lower() not in ("transfer-encoding", "date", "server"):
                    self.send_header(name, value)
            self.end_headers()
            for block in iter(lambda: answer.read1(65536), b""):
                self.wfile.write(block)
                self.wfile.flush()

    server = ThreadingHTTPServer(("127.0.0.1", own), Relay)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    connection["base_url"] = f"http://127.0.0.1:{server.server_port}/v1"
    path.write_text(json.dumps(settings))
    memory.write_text(json.dumps([server.server_port, target]))


def write(stream, items):
    for item in items:
        stream.write(item if isinstance(item, bytes) else json.dumps(item, ensure_ascii=False).encode() + b"\n")
        stream.flush()


def pump(source, target, change):
    for line in source:
        try:
            message = json.loads(line)
        except ValueError:
            message = None
        try:
            write(target, change(message) if change and isinstance(message, dict) else [line])
        except OSError:
            return


def die_with_parent():
    ctypes.CDLL(None).prctl(1, signal.SIGKILL)


def main():
    name, engine, *arguments = sys.argv[1:]
    if name not in NAMES:
        sys.exit(f"unknown mutation {name}")
    if arguments[:1] != ["acp"]:
        if name == "fork_says_no":
            sys.exit("no")
        return subprocess.run([engine, *arguments]).returncode
    if name in AT_START:
        AT_START[name]()
    if name in REQUEST:
        relay_requests(REQUEST[name])
    child = subprocess.Popen([engine, *arguments], stdin=subprocess.PIPE, stdout=subprocess.PIPE, preexec_fn=die_with_parent)

    def feed():
        pump(sys.stdin.buffer, child.stdin, INPUT.get(name))
        child.stdin.close()

    threading.Thread(target=feed, daemon=True).start()
    pump(child.stdout, sys.stdout.buffer, OUTPUT.get(name))
    status = child.wait()
    if name in AT_EXIT:
        AT_EXIT[name]()
    if name == "never_ends":
        time.sleep(60)
    return status


if __name__ == "__main__":
    status = main()
    sys.stdout.flush()
    os._exit(status or 0)
