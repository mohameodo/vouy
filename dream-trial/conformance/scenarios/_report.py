import collections
import json
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

TRIAL = Path(__file__).resolve().parents[2]
GROUPS = ("tools", "permissions", "mcp", "skills", "compaction", "subagents", "hooks", "cli")
OF_TOOLS = (
    ("web", "web"), ("shell", "shell"), ("command", "shell"), ("background", "shell"), ("grep", "search"), ("glob", "search"), ("regex", "search"),
    ("tree", "search"), ("outline", "search"), ("symbol", "search"), ("git", "search"), ("json_query", "search"), ("diff", "search"),
    ("toolbox", "skills"), ("skill", "skills"), ("ask_", "core"), ("plan", "core"), ("offered", "core"), ("unknown", "core"), ("read_tool_result", "core"),
)
OF_GROUPS = {"subagents": "agents", "compaction": "context", "hooks": "hooks (no contract yet)"}
BEGIN, END = "<!-- conform-tools begin -->", "<!-- conform-tools end -->"


def module(group, name):
    if group == "tools":
        return next((where for part, where in OF_TOOLS if part in name), "files")
    return OF_GROUPS.get(group, group)


def short(reason):
    lines = [re.sub(r"\s+", " ", line.strip()) for line in reason.splitlines() if line.strip()]
    if lines and lines[0].startswith("Traceback"):
        lines = lines[-1:]
    lines = [re.sub(r"\S*/conform-[^/ ]+/", "", line) for line in lines]
    place = [line for line in lines if line.startswith("at: ")]
    text = " | ".join(line for line in lines if not line.startswith("at: "))
    return text[:420] + (" ..." if len(text) > 420 else "") + (" | " + place[-1].split(" ")[1] if place else "")


def main(engine):
    with tempfile.TemporaryDirectory() as folder:
        copy = Path(folder) / "engine"
        shutil.copy(engine, copy)
        told = Path(folder) / "results.json"
        groups = [word for group in GROUPS for word in ("--group", group)]
        subprocess.run([sys.executable, str(TRIAL / "conformance/run.py"), str(copy), *groups, "--json", str(told)], stdout=subprocess.DEVNULL)
        results = json.loads(told.read_text())
    failures = collections.defaultdict(list)
    for entry in results["results"]:
        if entry["status"] == "fail":
            name = entry["name"].split(".", 1)[1]
            failures[module(entry["group"], name)].append(f"- `{entry['name']}`: {short(entry['reason'])}")
    head = [
        BEGIN, "# Failures from tools, permissions, mcp, skills, compaction, subagents, hooks and cli", "",
        f"Run on {time.strftime('%Y-%m-%d %H:%M', time.gmtime())} UTC: {results['pass']} passed, {results['fail']} failed, {results['skip']} skipped.",
        "See one with `python3 conformance/run.py out/vouy-dream --only NAME`. The module is a first guess from the scenario's name.",
        "Write this part again with `python3 conformance/scenarios/_report.py`.",
    ]
    text = "\n".join(head + [line for name in sorted(failures) for line in ("", f"## {name}", *failures[name])] + [END])
    path = TRIAL / "contracts/FAILURES.md"
    old = path.read_text() if path.exists() else ""
    if BEGIN in old and END in old:
        before, rest = old.split(BEGIN, 1)
        whole = before + text + rest.split(END, 1)[1]
    else:
        whole = old.rstrip("\n") + ("\n\n" if old else "") + text + "\n"
    path.write_text(whole)
    print(f"{results['pass']} passed, {results['fail']} failed", {name: len(lines) for name, lines in failures.items()})


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else str(TRIAL / "out/vouy-dream"))
