import json
import os
import signal
import subprocess
import threading
import time

from .check import Failure, shorten

DEFAULT_CLIENT = {
    "protocolVersion": 1,
    "clientCapabilities": {
        "fs": {"readTextFile": False, "writeTextFile": False},
        "terminal": False,
        "session": {"notices": {}},
        "_meta": {"vouy": {"configOptionUpdates": True}},
    },
    "clientInfo": {"name": "vouy-app", "version": "0"},
}


class Engine:
    def __init__(self, world, command, environment, cwd):
        self.world = world
        self.received = []
        self.sent = []
        self.wire = []
        self.updates = []
        self.requests = []
        self.answers = {}
        self.bad_lines = []
        self.errors = bytearray()
        self.next_id = 0
        self.ended = False
        self.changed = threading.Condition()
        self.sending = threading.Lock()
        self.process = subprocess.Popen(command, env=environment, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
        self.readers = [threading.Thread(target=self.read_output, daemon=True), threading.Thread(target=self.read_errors, daemon=True)]
        for reader in self.readers:
            reader.start()

    @property
    def pid(self):
        return self.process.pid

    def read_errors(self):
        for block in iter(lambda: self.process.stderr.read1(65536), b""):
            self.errors.extend(block)

    def read_output(self):
        for line in self.process.stdout:
            message = None
            try:
                message = json.loads(line.decode("utf-8"))
            except ValueError:
                pass
            answer = None
            with self.changed:
                self.wire.append(("<", line.decode("utf-8", "replace").rstrip("\n")))
                if not isinstance(message, dict) or message.get("jsonrpc") != "2.0" or not line.endswith(b"\n"):
                    self.bad_lines.append(line)
                else:
                    self.received.append(message)
                    if message.get("method") == "session/update":
                        self.updates.append(message["params"])
                    elif "method" in message and message.get("id") is not None:
                        self.requests.append(message)
                        answer = message
                self.changed.notify_all()
            if answer:
                self.answer(answer)
        with self.changed:
            self.ended = True
            self.changed.notify_all()

    def answer(self, message):
        respond = self.answers.get(message["method"])
        if respond is None:
            reply = {"error": {"code": -32601, "message": "the test client does not offer this"}}
        else:
            try:
                value = respond(message["params"]) if callable(respond) else respond
            except Exception as problem:
                self.world.problems.append(f"the answer to {message['method']} failed: {problem!r}")
                reply = {"error": {"code": -32603, "message": "the test client failed"}}
            else:
                if value is None:
                    return
                reply = {"result": value}
        try:
            self.send({"jsonrpc": "2.0", "id": message["id"], **reply})
        except OSError:
            pass

    def send(self, message):
        text = message if isinstance(message, str) else json.dumps(message, ensure_ascii=False)
        self.send_bytes(text.encode() + b"\n")

    def send_bytes(self, data):
        with self.sending:
            self.wire.append((">", data.decode("utf-8", "replace").rstrip("\n")))
            self.process.stdin.write(data)
            self.process.stdin.flush()

    def start(self, method, params=None):
        self.next_id += 1
        message = {"jsonrpc": "2.0", "id": self.next_id, "method": method}
        if params is not None:
            message["params"] = params
        self.send(message)
        return self.next_id

    def notify(self, method, params):
        self.send({"jsonrpc": "2.0", "method": method, "params": params})

    def until(self, check, what, timeout=10):
        end = min(time.monotonic() + timeout, self.world.deadline)
        with self.changed:
            while True:
                value = check()
                if value:
                    return value
                if self.ended:
                    value = check()
                    if value:
                        return value
                    raise Failure(f"the engine ended while waiting for {what} (exit status {self.process.poll()})")
                left = end - time.monotonic()
                if left <= 0:
                    raise Failure(f"timed out waiting for {what}")
                self.changed.wait(min(left, 0.25))

    def response(self, number, timeout=10):
        def find():
            return next((m for m in self.received if "method" not in m and m.get("id") == number and type(m.get("id")) is type(number)), None)

        return self.until(find, f"the response to request {number}", timeout)

    def call(self, method, params=None, timeout=10):
        return self.response(self.start(method, params), timeout)

    def ok(self, method, params=None, timeout=10):
        response = self.call(method, params, timeout)
        if "result" not in response:
            raise Failure(f"{method} was refused\n  got: {shorten(response)}")
        return response["result"]

    def refused(self, method, params=None, code=None, timeout=10):
        response = self.call(method, params, timeout)
        if "error" not in response:
            raise Failure(f"{method} should be refused\n  sent: {shorten(params)}\n  got:  {shorten(response)}")
        if code is not None and response["error"].get("code") != code:
            raise Failure(f"{method} was refused with the wrong code\n  wanted: {code}\n  got:    {shorten(response['error'])}")
        return response["error"]

    def initialize(self, client=None):
        self.agent = self.ok("initialize", client or DEFAULT_CLIENT)
        return self.agent

    def new_session(self, cwd=None, **more):
        params = {"cwd": str(cwd or self.world.workspace), "mcpServers": [], **more}
        opened = self.ok("session/new", params)
        return Session(self, opened["sessionId"], opened)

    def load_session(self, session_id, cwd=None, **more):
        params = {"sessionId": session_id, "cwd": str(cwd or self.world.workspace), "mcpServers": [], **more}
        return Session(self, session_id, self.ok("session/load", params))

    def resume_session(self, session_id, cwd=None, **more):
        params = {"sessionId": session_id, "cwd": str(cwd or self.world.workspace), "mcpServers": [], **more}
        return Session(self, session_id, self.ok("session/resume", params))

    def close(self, timeout=8):
        if not self.process.stdin.closed:
            try:
                self.process.stdin.close()
            except OSError:
                pass
        return self.wait_exit(timeout, "after stdin closed")

    def wait_exit(self, timeout=8, why=""):
        try:
            status = self.process.wait(max(0.1, min(timeout, self.world.deadline - time.monotonic())))
        except subprocess.TimeoutExpired:
            raise Failure(f"the engine did not exit within {timeout} seconds {why}".rstrip()) from None
        for reader in self.readers:
            reader.join(2)
        return status

    def kill(self):
        if self.process.poll() is None:
            os.kill(self.process.pid, signal.SIGKILL)
        self.process.wait(10)
        for reader in self.readers:
            reader.join(2)

    def destroy(self):
        try:
            os.killpg(self.process.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass
        self.process.wait(10)

    def log(self, lines=14):
        shown = [f"    {way} {shorten(text, 420)}" for way, text in self.wire if '"available_commands_update"' not in text][-lines:]
        errors = self.errors.decode("utf-8", "replace").strip()
        if errors:
            shown.append(f"    stderr: {shorten(errors, 900)}")
        return shown


class Session:
    def __init__(self, engine, session_id, opened):
        self.engine = engine
        self.id = session_id
        self.opened = opened

    def updates(self, kind=None):
        found = [p["update"] for p in list(self.engine.updates) if p["sessionId"] == self.id]
        return found if kind is None else [u for u in found if u["sessionUpdate"] == kind]

    def text(self, kind="agent_message_chunk"):
        return "".join(u["content"].get("text", "") for u in self.updates(kind))

    def thoughts(self):
        return self.text("agent_thought_chunk")

    def notices(self):
        return [u.get("title", "") for u in self.updates("notice")]

    def tools(self):
        merged = {}
        for update in self.updates():
            if update["sessionUpdate"] in ("tool_call", "tool_call_update"):
                entry = merged.setdefault(update["toolCallId"], {"history": []})
                entry.update({k: v for k, v in update.items() if v is not None and k != "sessionUpdate"})
                if update.get("status"):
                    entry["history"].append(update["status"])
        return list(merged.values())

    def option(self, option_id):
        return next((o for o in self.opened["configOptions"] if o["id"] == option_id), None)

    def set(self, option_id, value):
        return self.engine.ok("session/set_config_option", {"sessionId": self.id, "configId": option_id, "value": value})

    def start(self, prompt):
        blocks = [{"type": "text", "text": prompt}] if isinstance(prompt, str) else prompt
        return self.engine.start("session/prompt", {"sessionId": self.id, "prompt": blocks})

    def finish(self, number, timeout=15):
        response = self.engine.response(number, timeout)
        if "result" not in response:
            raise Failure(f"the prompt was refused\n  got: {shorten(response)}")
        return response["result"]

    def ask(self, prompt, timeout=15):
        return self.finish(self.start(prompt), timeout)

    def cancel(self):
        self.engine.notify("session/cancel", {"sessionId": self.id})

    def until_text(self, part, timeout=10, kind="agent_message_chunk"):
        return self.engine.until(lambda: part in self.text(kind), f"{part!r} in {kind}", timeout)

    def close(self):
        return self.engine.ok("session/close", {"sessionId": self.id})
