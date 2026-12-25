#!/usr/bin/env python3
import json
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "conformance"))

from lib import Call, Reply
from lib.world import World

PARENT = """
import os, subprocess, sys
os.environ["VOUY_PARENT_PID"] = str(os.getpid())
subprocess.Popen(sys.argv[1:], process_group=0, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).wait()
"""


def show(what, good, seen=""):
    print("PASS" if good else "FAIL", what, "" if good else seen)
    return good


def app_commands(world, launcher):
    (world.home / ".vouy/keys.json").write_text('{"fake": "key-1"}')
    key = world.command("provider-key", "fake")
    yield show("provider-key is answered by the app", json.loads(key.stdout or "null") == {"token": "key-1"}, key)
    world.configure(auth={"type": "command", "command": [launcher, "provider-key", "fake"]})
    world.script(Reply(text="Fine."))
    asked = world.command("ask", "--", "Please look at the names in this folder")
    sent = [r.headers.get("authorization") for r in world.provider.requests]
    yield show("the engine sends the key of the app", sent == ["Bearer key-1"], (sent, asked.stderr))
    for command in ("copilot-token", "kimi-token"):
        token = world.command(command)
        yield show(f"{command} is answered by the app", token.returncode == 1 and "Not signed in" in token.stderr, token)


def tides(world):
    world.script(Reply(text="The tide is done."))
    added = world.command("tides", "add", "Look at the names in this folder", "--name", "Names", "--folder", str(world.workspace), "--every", "1h")
    tide = json.loads(added.stdout)["tide"]["id"]
    ran = world.command("tides", "run", tide, timeout=30)
    seen = json.loads(world.command("tides", "list", "--json").stdout)["tides"][0]
    yield show("a tide runs", (ran.returncode, seen["lastStatus"], len(world.provider.requests)) == (0, "ok", 1), (ran, seen))


def lone_run(world, launcher):
    world.script(Reply(calls=[Call("shell", {"action": "run", "command": "touch started; sleep 60"}, id="s1")]), Reply(text="Done."))
    app = subprocess.Popen([sys.executable, "-c", PARENT, launcher, "ask", "--full-access", "--no-save", "--", "Please run the slow command here"], env=world.environment, cwd=world.workspace)
    world.eventually(lambda: (world.workspace / "started").exists(), "the command", 10)
    app.kill()
    app.wait()
    end = time.monotonic() + 8
    while world.leftovers() and time.monotonic() < end:
        time.sleep(0.1)
    yield show("a run ends when the app is gone", not world.leftovers(), world.leftovers())


def main():
    if len(sys.argv) != 4:
        sys.exit("usage: launcher/check.py LAUNCHER ENGINE APP")
    launcher, engine, app = (str(Path(name).resolve()) for name in sys.argv[1:])
    good = []
    for part in (lambda w: app_commands(w, launcher), tides, lambda w: lone_run(w, launcher)):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            world = World([launcher], folder, 90)
            world.environment.update(VOUY_BIN=launcher, VOUY_ENGINE=engine, VOUY_APP=app)
            try:
                good.extend(part(world))
            finally:
                world.close()
    sys.exit(0 if all(good) else 1)


main()
