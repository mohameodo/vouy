import json
import os
import signal
import subprocess
import time
from pathlib import Path

from .check import Failure, shorten
from .engine import Engine
from .provider import Provider
from . import readers

PROTOCOLS = ("openai-chat-completions", "openai-responses", "anthropic-messages")


class World:
    def __init__(self, engine_command, folder, timeout, other_command=None):
        self.engine_command = list(engine_command)
        self.other_command = list(other_command) if other_command else None
        self.folder = Path(folder)
        self.home = self.folder / "home"
        self.workspace = self.folder / "work space"
        self.deadline = time.monotonic() + timeout
        self.engines = []
        self.problems = []
        self.environment = {
            "PATH": "/usr/local/bin:/usr/bin:/bin",
            "HOME": str(self.home),
            "TMPDIR": str(self.folder / "tmp"),
            "SHELL": "/bin/bash",
            "LANG": "C.UTF-8",
            "NO_PROXY": "127.0.0.1,localhost",
            "VOUY_LOCAL_TITLES": "1",
            "VOUY_DISABLE_KEYCHAIN": "1",
            "VOUY_AUTO_UPGRADE": "0",
            "VOUY_CACHE_WARMING": "0",
            "VOUY_NO_OPEN_BROWSER": "1",
        }
        (self.home / ".vouy").mkdir(parents=True, mode=0o700)
        (self.folder / "tmp").mkdir()
        self.workspace.mkdir()
        self.provider = Provider()
        self.configure()

    @property
    def sessions(self):
        return self.home / ".vouy/sessions/v2"

    def configure(self, protocol=PROTOCOLS[0], settings=None, model=None, **connection):
        metadata = {"context_window": 100000, "supports_tool_use": True, **(model or {})}
        entry = {"protocol": protocol, "base_url": self.provider.url, "auth": {"type": "none"}, "model_metadata": {"fake-model": metadata}, **connection}
        whole = {"provider": "fake", "models": {"fake": "fake-model"}, "providers": {"fake": entry}, **(settings or {})}
        self.write_settings(whole)

    def write_settings(self, value):
        text = value if isinstance(value, str) else json.dumps(value, indent=2)
        (self.home / ".vouy/settings.json").write_text(text)

    def script(self, *replies):
        self.provider.script(*replies)

    def engine(self, initialize=True, client=None, arguments=("acp",), other=False, environment=None):
        command = self.other_command if other else self.engine_command
        if command is None:
            raise Failure("this scenario needs --interop OTHER_ENGINE")
        engine = Engine(self, [*command, *arguments], {**self.environment, **(environment or {})}, str(self.home))
        self.engines.append(engine)
        if initialize:
            engine.initialize(client)
        return engine

    def session(self, **more):
        return self.engine().new_session(**more)

    def command(self, *arguments, other=False, timeout=15, cwd=None):
        command = self.other_command if other else self.engine_command
        left = max(0.1, min(timeout, self.deadline - time.monotonic()))
        try:
            return subprocess.run([*command, *arguments], env=self.environment, cwd=str(cwd or self.workspace), stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=left, start_new_session=True)
        except subprocess.TimeoutExpired:
            raise Failure(f"the command {' '.join(arguments)} did not end within {timeout} seconds") from None

    def eventually(self, check, what, timeout=5):
        end = min(time.monotonic() + timeout, self.deadline)
        while True:
            value = check()
            if value:
                return value
            if time.monotonic() >= end:
                raise Failure(f"timed out waiting for {what}")
            time.sleep(0.03)

    def log_path(self, session_id):
        return self.sessions / session_id / "log.jsonl"

    def records(self, session_id):
        return readers.read_records(self.log_path(session_id))

    def index(self):
        return readers.read_records(self.sessions / "index.jsonl")

    def leftovers(self):
        mark = f"HOME={self.home}".encode()
        found = []
        for entry in Path("/proc").iterdir():
            if entry.name.isdigit() and int(entry.name) != os.getpid():
                try:
                    if mark in (entry / "environ").read_bytes().split(b"\0"):
                        found.append((int(entry.name), (entry / "cmdline").read_bytes().replace(b"\0", b" ").decode("utf-8", "replace").strip()))
                except OSError:
                    pass
        return found

    def close(self):
        for engine in self.engines:
            engine.destroy()
        for pid, _ in self.leftovers():
            try:
                os.kill(pid, signal.SIGKILL)
            except OSError:
                pass
        self.provider.close()

    def check_clean(self):
        for engine in self.engines:
            if engine.bad_lines:
                raise Failure(f"the engine wrote something other than JSON-RPC lines to stdout\n  seen: {shorten(repr(engine.bad_lines[0]))}")
        problems = self.provider.problems + self.problems
        if problems:
            raise Failure("\n  ".join(problems))

    def log(self):
        lines = []
        for number, engine in enumerate(self.engines, 1):
            lines.append(f"  engine {number} ({' '.join(engine.process.args)}), exit status {engine.process.poll()}:")
            lines.extend(engine.log())
        if self.provider.requests:
            lines.append("  model requests:")
            lines.extend(f"    {request!r}" for request in self.provider.requests[-6:])
        return "\n".join(lines)
