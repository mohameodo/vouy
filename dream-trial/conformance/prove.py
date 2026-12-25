#!/usr/bin/env python3
import json
import os
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
CASES = {
    "nothing": ([], ["core.chat", "core.cancel", "provider.usage_chat", "session.fork_a_chat", "session.kill_in_mid_turn"]),
    "chatter": (["core.chat", "core.only_json_on_stdout"], []),
    "question_marks": (["core.unicode_split_over_chunks", "provider.split_bytes_anthropic", "provider.text_responses"], ["core.chat"]),
    "says_all_is_well": (["core.cancel", "provider.refused_key_chat", "session.cancelled_turn_in_the_log"], ["core.chat"]),
    "loses_usage": (["provider.usage_chat", "provider.usage_responses", "provider.usage_anthropic"], ["core.chat"]),
    "says_it_twice": (["core.chat", "core.reload", "provider.text_chat"], ["core.handshake"]),
    "hides_old_prompts": (["core.reload", "session.kill_in_mid_turn"], ["core.chat"]),
    "hides_recovery": (["provider.rate_limit_chat", "provider.server_error_responses", "provider.dropped_stream_anthropic", "provider.stalled_stream_chat"], ["core.chat"]),
    "wrong_error_code": (["core.handshake", "core.unknown_method", "core.broken_json", "core.wrong_parameters", "session.two_engines_one_chat"], ["core.chat"]),
    "swallows_cancel": (["core.cancel", "core.cancel_before_the_first_token", "provider.cancel_while_waiting_to_retry"], ["core.chat"]),
    "forgets": (["core.two_prompts_keep_history", "core.continue_after_two_reloads", "core.resume_is_silent", "session.torn_tail"], ["core.chat"]),
    "without_tools": (["core.greeting_fast_path", "core.chat"], ["core.reload"]),
    "half_the_result": (["provider.tool_call_in_fragments_chat", "provider.two_tool_calls_at_once_chat"], ["core.chat"]),
    "flips_a_checksum": (["session.fork_a_chat", "session.kill_at_many_moments"], ["core.chat"]),
    "cuts_the_index": (["session.index_lines"], ["core.chat"]),
    "opens_files_to_all": (["session.private_files"], ["core.chat"]),
    "ignores_locks": (["session.two_engines_one_chat"], ["session.a_killed_engine_holds_nothing"]),
    "never_ends": (["core.stdin_close_while_idle", "core.reload"], ["core.chat"]),
    "fork_says_no": (["session.fork_a_chat", "session.fork_a_missing_chat"], ["core.chat"]),
}


def main():
    if len(sys.argv) < 2:
        print("Usage: prove.py ENGINE [WORK_FOLDER]", file=sys.stderr)
        return 2
    engine = os.path.abspath(sys.argv[1])
    wrong = 0
    with tempfile.TemporaryDirectory(dir=sys.argv[2] if len(sys.argv) > 2 else None) as folder:
        for name, (caught, fine) in CASES.items():
            program = Path(folder) / name
            program.write_text("#!/bin/sh\nexec " + shlex.join([sys.executable, str(HERE / "mutant.py"), name, engine]) + ' "$@"\n')
            program.chmod(0o755)
            report = Path(folder) / "report.json"
            only = [part for scenario in caught + fine for part in ("--only", scenario)]
            done = subprocess.run([sys.executable, str(HERE / "run.py"), str(program), "--jobs", "3", "--work", folder, "--json", str(report), *only], capture_output=True, text=True)
            if not report.exists():
                print(f"WRONG {name}: the runner failed\n{done.stderr}")
                wrong += 1
                continue
            results = {r["name"]: r for r in json.loads(report.read_text())["results"]}
            report.unlink()
            bad = [s for s in caught if results.get(s, {}).get("status") != "fail"] + [s for s in fine if results.get(s, {}).get("status") != "pass"]
            wrong += bool(bad)
            print(f"{'WRONG' if bad else 'GOOD '} {name}: {len(caught)} scenarios fail, {len(fine)} pass" + (f", but not as planned: {', '.join(bad)}" if bad else ""), flush=True)
            for scenario in caught + [s for s in fine if s in bad]:
                lines = results.get(scenario, {}).get("reason", "no failure").splitlines()
                print("\n".join(f"      {line[:200]}" for line in [scenario, *lines[:3]]))
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
