#!/usr/bin/env python3
import fnmatch
import json
import re
import sys
import time
from pathlib import Path

MODULES = [
    ("core.*setting*", "config and core"),
    ("provider.bearer_key_is_missing", "config and core"),
    ("provider.output_limit*", "core"),
    ("provider.broken_arguments", "core"),
    ("provider.rate_limit*", "core and transport"),
    ("provider.server_error*", "core and transport"),
    ("provider.dropped*", "core and transport"),
    ("provider.stalled*", "core and transport"),
    ("provider.slow*", "core and transport"),
    ("provider.nobody*", "core and transport"),
    ("provider.cancel*", "core and transport"),
    ("core.*model", "config"),
    ("core.*reload*", "session"),
    ("core.list_sessions", "session"),
    ("core.resume*", "session"),
    ("core.session_ids*", "session"),
    ("core.*", "core"),
    ("provider.model_list*", "transport"),
    ("provider.*header*", "transport"),
    ("provider.*key*", "transport"),
    ("provider.command_auth*", "transport"),
    ("provider.text*", "codecs"),
    ("provider.reasoning*", "codecs"),
    ("provider.*tool*", "codecs"),
    ("provider.usage*", "codecs"),
    ("provider.split*", "codecs"),
    ("provider.*stream", "codecs"),
    ("provider.*fields*", "codecs"),
    ("provider.*", "transport"),
    ("session.*fork*", "cli and session"),
    ("session.*", "session"),
]


def main():
    if len(sys.argv) != 3:
        print("Usage: report.py RESULTS.json FAILURES.md", file=sys.stderr)
        return 2
    summary = json.loads(Path(sys.argv[1]).read_text())
    target = Path(sys.argv[2])
    begin, end = "<!-- conform-core begin -->", "<!-- conform-core end -->"
    lines = [begin, "# Failures from core, provider and session", ""]
    lines.append(f"Run on {time.strftime('%Y-%m-%d %H:%M', time.gmtime())} UTC: {summary['pass']} passed, {summary['fail']} failed, {summary['skip']} skipped.")
    lines.append("See one with `python3 conformance/run.py out/vouy-dream --only NAME`. The module is a first guess from the scenario's name.")
    groups = {}
    for result in summary["results"]:
        if result["status"] == "fail":
            module = next(module for pattern, module in MODULES if fnmatch.fnmatch(result["name"], pattern))
            groups.setdefault(module, []).append(result)
    for module in sorted(groups):
        lines += ["", f"## {module}"]
        for result in groups[module]:
            reason = [re.sub(r"\s+", " ", line).strip()[:260] for line in result["reason"].splitlines() if not line.strip().startswith("sent:")]
            lines.append(f"- `{result['name']}`: " + " | ".join(reason[:5]))
    section = "\n".join([*lines, end])
    old = target.read_text() if target.exists() else ""
    if begin in old and end in old:
        new = old[:old.index(begin)] + section + old[old.index(end) + len(end):]
    else:
        new = old.rstrip() + ("\n\n" if old.strip() else "") + section + "\n"
    target.write_text(new)
    return 0


if __name__ == "__main__":
    sys.exit(main())
