import json
import os
import time

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from . import _routes
from ._bench import TASK, parsed, place, result_of
from .cli import events, good, run


def settings(world):
    return json.loads((world.home / ".vouy/settings.json").read_text())


def spoken(request):
    return [m["content"] if isinstance(m["content"], str) else json.dumps(m["content"]) for m in request.messages]


@scenario("commands", timeout=40)
def workspace_folders_are_saved_and_used(world):
    other = world.folder / "other"
    other.mkdir()
    (other / "far.txt").write_text("far away\n")
    contains(good(run(world, "workspace", "add", "../other")), str(other), "the answer of add")
    listed = parsed(good(run(world, "workspace", "list", "--json")))
    contains(json.dumps(listed), str(other), "the list")
    equal(settings(world)["workspaces"][str(world.workspace)]["additional_directories"], [str(other)], "the saved folder")
    world.script(Reply(calls=Call("read_file", {"path": str(other / "far.txt")}, id="r")), Reply(text="ok"))
    good(run(world, "ask", "--no-save", "--ask", "--", TASK))
    contains(result_of(world, "r"), "far away", "the file is read without a question")
    note = next((text for text in spoken(world.provider.requests[0]) if "additional directories are access-authorized" in text), "")
    contains(note, f"- {other}\n", "the model is told about the folder")
    good(run(world, "workspace", "remove", str(other)))
    lacks(json.dumps(settings(world)), "additional_directories", "nothing is left")
    again = run(world, "workspace", "remove", str(other))
    equal(again.returncode, 1, "a folder that is not there")


@scenario("commands", timeout=40)
def folders_of_one_run(world):
    for name in ("saved", "extra"):
        (world.folder / name).mkdir()
    good(run(world, "workspace", "add", "../saved"))
    world.script(Reply(text="ok"), Reply(text="ok"), Reply(text="ok"))
    good(run(world, "--add-dir", "../extra", "ask", "--no-save", "--", TASK))
    good(run(world, "--no-additional-dirs", "--add-dir=../extra", "ask", "--no-save", "--", TASK))
    good(run(world, "--no-additional-dirs", "ask", "--no-save", "--", TASK))
    seen = ["\n".join(spoken(request)) for request in world.provider.requests]
    equal([[f"- {world.folder / name}\n" in text for name in ("saved", "extra")] for text in seen], [[True, True], [False, True], [False, False]], "the folders of each run")
    wrong = run(world, "--add-dir", "/no/such/folder", "ask", TASK)
    equal((wrong.returncode, wrong.stderr), (1, "vouy: path not found\n"), "a folder that is not there")
    own = run(world, "--add-dir", ".", "ask", TASK)
    equal((own.returncode, own.stderr), (1, "vouy: primary directory\n"), "the folder of the run")


@scenario("commands", timeout=40)
def limits_and_places_of_one_run(world):
    world.script(Reply(text="ok"), Reply(text="ok"))
    good(run(world, "ask", "--no-save", "--", TASK))
    good(run(world, "--tool-placement", "shell=on_demand", "--tool-placement=web_search=always", "--context-limit", "skill_file_bytes=off", "ask", "--no-save", "--", TASK))
    before, after = (request.tools for request in world.provider.requests)
    expect("shell" in before and "shell" not in after, "the shell moves behind the toolbox", after)
    for words, text in ((["--context-limit", "bar"], "--context-limit takes <limit>=<bytes> or <limit>=off"), (["--tool-placement", "shell=x"], "--tool-placement takes always or on_demand after the tool's name")):
        wrong = run(world, *words, "ask", TASK)
        equal((wrong.returncode, wrong.stderr.splitlines()[0]), (2, "vouy: " + text), "a wrong value")
    older = run(world, "--tool-placement", "shell=toolbox", "status")
    equal((older.returncode, older.stderr.splitlines()[0]), (0, "vouy: --tool-placement: toolbox is now on_demand; vouy 0.0.24 stops taking the older word"), "the older word")


@scenario("commands", timeout=40)
def provider_changes_the_saved_choice(world):
    whole = settings(world)
    whole["providers"]["second"] = {**whole["providers"]["fake"], "model_metadata": {"other-model": {"context_window": 50000}}}
    world.write_settings(whole)
    equal(good(run(world, "provider", "second")), "Provider set to second.\n", "the answer")
    saved = settings(world)
    equal((saved["provider"], saved["models"]), ("second", {"fake": "fake-model", "second": "other-model"}), "the saved choice")
    world.script(Reply(text="ok"))
    good(run(world, "ask", "--no-save", "--", TASK))
    equal(world.provider.requests[0].body["model"], "other-model", "the model of the next run")
    for words, code, text in (([], 2, "usage: vouy provider <name>"), (["x y"], 2, "vouy provider: expected gateway, google, codex, grok, or a configured name"), (["gateway"], 1, "vouy provider: configure a Gateway credential first")):
        wrong = run(world, "provider", *words)
        equal((wrong.returncode, wrong.stderr), (code, text + "\n"), "a choice that cannot be made")


@scenario("commands", timeout=40)
def theme_is_shown_and_saved(world):
    equal(good(run(world, "theme", "show")).splitlines()[0], "theme     vouy, the default", "the start")
    good(run(world, "theme", "set", "Dark"))
    equal(settings(world)["theme"], "dark", "the saved theme")
    shown = parsed(good(run(world, "theme", "show", "--json")))
    equal((shown["value"], shown["origin"], shown["mode"], shown["terminal_mode_from"]), ("dark", "global", "dark", "pin"), "what is shown")
    listed = parsed(good(run(world, "theme", "list", "--json")))
    equal([one["name"] for one in listed["themes"]], ["off", "vouy", "geist", "breadbin", "dotmatrix", "beige"], "the themes")
    wrong = run(world, "theme", "set", "nope")
    equal((wrong.returncode, wrong.stderr), (2, "vouy theme: invalid value for theme: nope (use off, vouy, light, dark, geist, breadbin, dotmatrix, or beige)\n"), "a theme that is not there")


@scenario("commands", timeout=40)
def crew_is_kept(world):
    made = parsed(good(run(world, "crew", "create", "Bob", "--role", "tester", "--json")))
    contains(json.dumps(made), "Bob", "the new one")
    contains(good(run(world, "crew", "list")), "Bob", "the list")
    good(run(world, "crew", "rm", "Bob"))
    lacks(good(run(world, "crew", "list")), "Bob", "the list without it")
    expect(run(world, "crew", "pin", "Bob").returncode != 0, "one that is gone")


@scenario("commands", timeout=40)
def completion_scripts(world):
    for shell, words in (("bash", "complete "), ("zsh", "compdef"), ("fish", "complete ")):
        contains(good(run(world, "completion", shell)), words, "the script for " + shell)
    equal(run(world, "completion", "tcsh").returncode, 2, "a shell that is not known")


@scenario("commands", timeout=40)
def upgrade_leaves_the_program_alone(world):
    program = os.path.realpath(world.engine_command[0])
    before = os.stat(program).st_mtime_ns
    wrong = run(world, "upgrade", "--channel", "nope")
    equal(wrong.returncode, 2, "a wrong channel")
    equal(os.stat(program).st_mtime_ns, before, "the program")


def repository(world):
    import subprocess

    environment = {**world.environment, "GIT_CONFIG_NOSYSTEM": "1"}
    place(world, {"a.txt": "one\n"})
    for words in (["init", "-q", "-b", "side"], ["add", "a.txt"], ["-c", "user.name=T", "-c", "user.email=t@example.com", "commit", "-q", "-m", "First words"]):
        subprocess.run(["git", *words], cwd=world.workspace, env=environment, check=True, capture_output=True)
    place(world, {"a.txt": "two\n"})


@scenario("commands", timeout=60)
def pr_drafts_from_the_repository(world):
    outside = run(world, "pr")
    equal((outside.returncode, outside.stderr), (1, "vouy pr: requires running inside a git repository\n"), "outside a repository")
    repository(world)
    world.script(Reply(text="Add words\n\n## Summary\nx"), Reply(text="Bug\n\n## Summary\ny"))
    equal(good(run(world, "pr", "ready", "for", "review")), "Add words\n\n## Summary\nx", "the draft")
    good(run(world, "issue", "--model", "other-model", "--", "-x"))
    first, second = world.provider.requests
    asked = spoken(first)[-1]
    for words in ("Draft a GitHub pull request for the current branch.", "Additional context: ready for review.", "Git snapshot\nBranch: side\n\nStatus:\n## side\n M a.txt\n\nRecent commits:\n", "First words", "Staged diff stat:\nnone\n\nUnstaged diff stat:\na.txt | 2 +-\n", "'## Summary' and '## Testing'"):
        contains(asked, words, "the request for the draft")
    contains(spoken(second)[-1], "Draft a GitHub issue from the current context.", "the request for the issue")
    equal(second.body["model"], "other-model", "the model of the issue")
    equal(run(world, "pr", "--nope").returncode, 2, "a wrong flag")


@scenario("commands", timeout=60)
def pr_create_hands_the_draft_to_gh(world):
    repository(world)
    tools = world.folder / "tools"
    tools.mkdir()
    (tools / "gh").write_text('#!/bin/sh\nfor word in "$@"; do printf "%s|" "$word"; done > "$(dirname "$0")/seen"\necho https://example.com/pull/1\n')
    (tools / "gh").chmod(0o755)
    world.script(Reply(text="## Add words\n\n## Summary\nx"), Reply(text="Only a title"))
    environment = {"PATH": f"{tools}:{world.environment['PATH']}"}
    equal(good(run(world, "pr", "--create", environment=environment)), "https://example.com/pull/1\n", "the output")
    equal((tools / "seen").read_text(), "pr|create|--title|Add words|--body|## Summary\nx|", "what gh was given")
    (tools / "seen").unlink()
    bad = run(world, "pr", "--create", environment=environment)
    equal((bad.returncode, bad.stderr.splitlines()[-1]), (1, "vouy pr: failed to parse drafted PR title/body"), "a draft without a body")
    expect(not (tools / "seen").exists(), "gh is not started")


@scenario("commands", timeout=40)
def doctor_removes_only_old_side_folders(world):
    world.script(Reply(text="ok"))
    good(run(world, "ask", "--", TASK))
    kept = parsed(good(run(world, "sessions", "--json")))["sessions"][0]["id"]
    root = world.home / ".vouy/session-files"
    root.mkdir(exist_ok=True, mode=0o700)
    old = time.time() - 3 * 86400
    for name in ("OldOrphan0001", "NewOrphan0002", kept):
        (root / name).mkdir(exist_ok=True, mode=0o700)
        (root / name / "note.txt").write_text("x")
        if name != "NewOrphan0002":
            os.utime(root / name, (old, old))
    contains(run(world, "doctor", "sessions").stdout, "1 old terminal or side folder(s) whose session is gone can be removed", "the check")
    expect((root / "OldOrphan0001").exists(), "a check removes nothing")
    contains(run(world, "doctor", "sessions", "--fix").stdout, "removed 1 terminal or side folder(s) whose session is gone", "the repair")
    equal(sorted(path.name for path in root.iterdir()), sorted(["NewOrphan0002", kept]), "what stays")


@scenario("commands", timeout=40)
def effort_of_the_app_server(world):
    world.configure(model={"reasoning_efforts": {"low": {"reasoning_effort": "low"}, "high": {"reasoning_effort": "high"}}})
    world.script(Reply(text="ok"))
    engine = world.engine(arguments=("acp", "--effort", "high"))
    engine.new_session().ask(TASK)
    equal(world.provider.requests[0].body.get("reasoning_effort"), "high", "the effort of the first request")


@scenario("commands", timeout=40)
def ask_shows_a_search_of_the_gateway(world):
    routes = _routes.open_routes(world, "gateway", "openai/gpt-5.5")
    found = {"results": [{"title": "Zig news", "url": "https://ziglang.org/news", "highlights": ["x"]}]}
    routes.script(Reply(raw=_routes.search_events("zig news", found, "Found it.")))
    done = run(world, "ask", "--no-save", "--json", "--", TASK)
    told = parsed(good(done))
    equal((told["output"], told["steps"], told["tool_calls"]), ("Found it.", 0, []), "a search of the gateway is no tool call")
    contains(done.stderr, "Searching", "what a person sees")
    lacks(done.stderr, "Trying a tool", "what a person sees")
    routes.script(Reply(raw=_routes.search_events("zig news", found, "Found it.")))
    lines = [line for line in events(run(world, "ask", "--no-save", "--stream-events", "--", TASK)) if line["type"].startswith("tool_")]
    equal([(line["type"], line["call_id"], line.get("status")) for line in lines], [("tool_start", "srv_1", None), ("tool_end", "srv_1", "completed")], "the events of the search")


@scenario("commands", timeout=40)
def ask_names_the_file_with_the_whole_output(world):
    world.script(Reply(calls=Call("shell", {"action": "run", "command": "seq 1 60000"}, id="c")), Reply(text="ok"))
    told = parsed(good(run(world, "ask", "--full-access", "--json", "--", TASK)))
    ran = told["tool_calls"][0]["command_result"]
    equal((ran["truncated"], ran["stdout_bytes"], ran["exit_code"]), (True, 348894, 0), "the command")
    contains(ran["output_file"], "vouy-command-replay-", "the file")
    contains(json.dumps(result_of(world, "c")), ran["output_file"], "the name the model gets")


@scenario("commands", timeout=40)
def credits_belong_to_the_gateway(world):
    done = run(world, "credits")
    equal((done.returncode, done.stderr), (1, "[credits] error: Credits are unavailable for the selected provider.\n"), "another provider")
    told = run(world, "credits", "--json")
    equal((told.returncode, parsed(told.stdout)), (1, {"kind": "credits", "error": "Credits are unavailable for the selected provider."}), "the same as JSON")


@scenario("commands", timeout=40)
def pr_refuses_wrong_flags(world):
    repository(world)
    wrong = run(world, "issue", "--creat")
    equal((wrong.returncode, wrong.stderr.splitlines()[0]), (2, "vouy issue: unknown flag --creat (did you mean --create?)"), "a flag with a typing mistake")
    equal(run(world, "pr", "--provider", "nope").returncode, 1, "a provider that is not known")
    equal(len(world.provider.requests), 0, "no request is sent")
