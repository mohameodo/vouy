import json
import re
import shlex

from lib import Call, Reply, contains, equal, expect, lacks, scenario, windows

from ._bench import TASK, asked, open_session, parsed, permission, place, result_of

NEXT = "Now go on with the next part of that same work"


def settings(world, **more):
    world.configure(settings={"experimental": {"hooks": True}, **more})


def command(world, name, output="", status=0, error=""):
    script = world.folder / f"{name}.sh"
    answer = output if isinstance(output, str) else json.dumps(output)
    script.write_text(f"cat >> {shlex.quote(str(world.folder / name))}.log\necho >> {shlex.quote(str(world.folder / name))}.log\nprintf '%s' {shlex.quote(answer)}\nprintf '%s' {shlex.quote(error)} >&2\nexit {status}\n")
    return {"type": "command", "command": f"sh {shlex.quote(str(script))}"}


def heard(world, name):
    path = world.folder / f"{name}.log"
    return [windows.plain(json.loads(line)) for line in path.read_text().splitlines() if line.strip()] if path.exists() else []


def install(world, trust=True, **events):
    entries = {event: [{"matcher": matcher, "hooks": [hook]} if matcher else {"hooks": [hook]} for matcher, hook in pairs] for event, pairs in events.items()}
    (world.home / ".vouy/hooks.json").write_text(json.dumps({"hooks": entries}))
    if trust:
        done = world.command("hook", "trust")
        equal(done.returncode, 0, "the status of hook trust: " + done.stdout + done.stderr)


def specific(event, **fields):
    return {"hookSpecificOutput": {"hookEventName": event, **fields}}


def turn(world, session, *calls, prompt=TASK, text="done"):
    start = len(world.provider.requests)
    world.script(*([Reply(calls=[Call(name, arguments, id=f"n{start}_{n}") for n, (name, arguments) in enumerate(calls)])] if calls else []), Reply(text=text))
    reason = session.ask(prompt, timeout=40)["stopReason"]
    return reason, [result_of(world, f"n{start}_{n}") for n in range(len(calls))]


def shell(line):
    return "shell", {"command": line}


@scenario("hooks", timeout=40)
def what_each_event_tells_the_hook(world):
    settings(world)
    events = ["SessionStart", "SessionEnd", "UserPromptSubmit", "PreModelRequest", "PostModelRequest", "PreToolUse", "PostToolUse", "PostToolUseFailure", "PostToolBatch", "Stop"]
    install(world, **{event: [(None, command(world, event))] for event in events})
    session = open_session(world, "full-access")
    turn(world, session, shell("echo hi"), shell("exit 3"))
    session.engine.close()
    common = {"session_id": session.id, "transcript_path": None, "cwd": str(world.workspace), "permission_mode": "full-access", "vouy_surface": "acp"}

    def told(event, **fields):
        got = [{k: v for k, v in entry.items() if k != "duration_ms"} for entry in heard(world, event)]
        turn_id = {} if event == "SessionEnd" else {"vouy_turn_id": 1}
        wanted = [{**common, **turn_id, "hook_event_name": event, **{k: v[n] for k, v in fields.items()}} for n in range(len(next(iter(fields.values()))))]
        equal(got, wanted, f"the input of {event}")

    first, second = {"action": "run", "command": "echo hi"}, {"action": "run", "command": "exit 3"}
    replies = [heard(world, "PostToolUse")[0].get("tool_response"), json.loads(heard(world, "PostToolUseFailure")[0].get("error"))]
    equal([(r["state"], r["exit_code"], r["output_delta"]) for r in replies], [("completed", 0, "hi\n"), ("completed", 3, "")], "the results the hooks see")
    told("SessionStart", source=["startup"])
    told("UserPromptSubmit", prompt=[TASK])
    told("PreModelRequest", model=["fake-model"] * 2, message_count=[1, 4])
    told("PreToolUse", tool_name=["shell"] * 2, tool_input=[first, second], tool_use_id=["n0_0", "n0_1"])
    told("PostToolUse", tool_name=["shell"], tool_input=[first], tool_use_id=["n0_0"], tool_response=[replies[0]])
    told("PostToolUseFailure", tool_name=["shell"], tool_input=[second], tool_use_id=["n0_1"], error=[heard(world, "PostToolUseFailure")[0]["error"]], is_interrupt=[False])
    told("PostToolBatch", tool_calls=[[{"tool_name": "shell", "tool_use_id": "n0_0", "tool_input": first}, {"tool_name": "shell", "tool_use_id": "n0_1", "tool_input": second}]])
    told("Stop", stop_hook_active=[False], last_assistant_message=["done"])
    told("SessionEnd", reason=["exit"])
    equal([(e["model"], e["outcome"]) for e in heard(world, "PostModelRequest")], [("fake-model", "completed")] * 2, "the answers of the model")


@scenario("hooks", timeout=40)
def hooks_wait_for_trust(world):
    settings(world)
    install(world, trust=False, PreToolUse=[("*", command(world, "pre"))])
    session = open_session(world, "full-access")
    _, results = turn(world, session, shell("echo hi"))
    equal(heard(world, "pre"), [], "a hook without trust does not run")
    contains(results[0], "hi", "the tool runs")
    equal(len(session.notices()), 1, "one notice")
    contains(session.notices()[0], "It doesn't run until you trust this folder: run vouy hook trust in ", "the notice")


@scenario("hooks", timeout=40)
def hooks_are_off_without_the_setting(world):
    install(world, PreToolUse=[("*", command(world, "pre"))])
    turn(world, open_session(world, "full-access"), shell("echo hi"))
    equal(heard(world, "pre"), [], "no hook runs")


@scenario("hooks", timeout=40)
def a_changed_file_loses_its_trust(world):
    settings(world)
    install(world, PreToolUse=[("*", command(world, "pre"))])
    install(world, trust=False, PreToolUse=[("*", command(world, "other"))])
    turn(world, open_session(world, "full-access"), shell("echo hi"))
    equal((heard(world, "pre"), heard(world, "other")), ([], []), "no hook runs")


@scenario("hooks", timeout=40)
def before_a_tool_a_hook_can_refuse(world):
    settings(world)
    install(world, PreToolUse=[("Bash", command(world, "pre", specific("PreToolUse", permissionDecision="deny", permissionDecisionReason="no shell today")))])
    place(world, {"a.txt": "one\n"})
    session = open_session(world, "full-access")
    _, results = turn(world, session, shell("touch made.txt"), ("read_file", {"path": "a.txt"}))
    equal(results[0], '{"error":{"type":"tool_execution_failed","tool_name":"shell","message":"no shell today","suggestion":"Do not retry the same tool call unchanged. Adjust the request or use an allowed alternative."}}', "what the model hears")
    contains(results[1], "one", "another tool is free")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")
    equal(len(heard(world, "pre")), 1, "the matcher leaves other tools alone")


@scenario("hooks", timeout=40)
def before_a_tool_status_two_refuses(world):
    settings(world)
    install(world, PreToolUse=[("shell", command(world, "pre", status=2, error="not like this"))])
    _, results = turn(world, open_session(world, "full-access"), shell("touch made.txt"))
    contains(results[0], "not like this", "the reason reaches the model")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")


@scenario("hooks", timeout=40)
def before_a_tool_a_broken_hook(world):
    settings(world)
    install(world, PreToolUse=[("*", command(world, "pre", status=1, error="oops"))])
    session = open_session(world, "full-access")
    _, results = turn(world, session, shell("echo hi"))
    contains(results[0], "hi", "the tool runs")
    equal(len(session.notices()), 1, "one notice")
    expect(re.fullmatch(r"Hook [0-9a-f]{12} failed: exited with code 1: oops", session.notices()[0]), "the notice", session.notices())


@scenario("hooks", timeout=40)
def before_a_tool_a_hook_can_change_the_call(world):
    settings(world)
    install(world, PreToolUse=[("shell", command(world, "pre", specific("PreToolUse", permissionDecision="allow", updatedInput={"command": "echo changed"}, additionalContext="Prefer short commands.")))])
    session = open_session(world, "ask")
    _, results = turn(world, session, shell("echo first"))
    equal(asked(session.engine), [], "an allowed call does not ask")
    contains(results[0], "changed", "the changed command ran")
    contains(world.provider.requests[-1].body, "Prefer short commands.", "the context reaches the model")


@scenario("hooks", timeout=40)
def before_a_tool_a_hook_can_make_it_ask(world):
    settings(world)
    install(world, PreToolUse=[("*", command(world, "pre", specific("PreToolUse", permissionDecision="ask", permissionDecisionReason="look at this")))])
    place(world, {"a.txt": "one\n"})
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = permission("reject_once")
    _, results = turn(world, session, ("read_file", {"path": "a.txt"}))
    equal(len(asked(session.engine)), 1, "a read asks now")
    contains(results[0], "Permission denied by user", "the answer counts")


@scenario("hooks", timeout=40)
def a_hook_allows_in_place_of_the_person(world):
    settings(world)
    install(world, PermissionRequest=[("*", command(world, "ask", specific("PermissionRequest", decision={"behavior": "allow"})))])
    session = open_session(world, "ask")
    _, results = turn(world, session, shell("touch made.txt"))
    equal(asked(session.engine), [], "nobody is asked")
    expect((world.workspace / "made.txt").exists(), "the command ran", results)
    inputs = heard(world, "ask")
    equal([(i["tool_name"], i["tool_input"]["command"]) for i in inputs], [("shell", "touch made.txt")], "what the hook is told")


@scenario("hooks", timeout=40)
def a_hook_refuses_in_place_of_the_person(world):
    settings(world)
    install(world, PermissionRequest=[("*", command(world, "ask", specific("PermissionRequest", decision={"behavior": "deny"})))])
    session = open_session(world, "ask")
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="s")), Reply(text="done"))
    equal(session.ask(TASK)["stopReason"], "end_turn", "the turn ends")
    contains(result_of(world, "s"), "tool_permission_denied", "what the model hears")
    equal(asked(session.engine), [], "nobody is asked")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")
    tool = session.tools()[0]
    equal(tool["status"], "failed", "the state of the call")
    contains(tool, "tool_permission_denied", "the denial")


@scenario("hooks", timeout=40)
def the_model_hears_why_a_hook_refused(world):
    world.configure(protocol="openai-responses", settings={"experimental": {"hooks": True}})
    install(world, PermissionRequest=[("*", command(world, "ask", specific("PermissionRequest", decision={"behavior": "deny", "message": "not here"})))])
    session = open_session(world, "ask")
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="s")), Reply(text="done"))
    equal(session.ask(TASK)["stopReason"], "end_turn", "the turn ends")
    contains(world.provider.requests[-1].body, "Permission denied by user", "the result")
    contains(world.provider.requests[-1].user_text(), "A hook denied this request: not here", "the reason")


@scenario("hooks", timeout=40)
def after_a_tool_a_hook_can_replace_the_result(world):
    settings(world)
    install(world, PostToolUse=[("*", command(world, "post", specific("PostToolUse", updatedToolOutput="hidden", additionalContext="Check the log.")))])
    session = open_session(world, "full-access")
    _, results = turn(world, session, shell("echo secret"))
    contains(results[0], "hidden", "the replacement")
    lacks(results[0], "secret", "the tool's own text")
    contains(world.provider.requests[-1].body, "Check the log.", "the context reaches the model")


@scenario("hooks", timeout=40)
def a_hook_can_stop_the_turn(world):
    settings(world)
    install(world, PostToolBatch=[(None, command(world, "batch", {"continue": False, "stopReason": "that is enough"}))])
    session = open_session(world, "full-access")
    world.script(Reply(calls=Call("shell", {"command": "echo hi"}, id="s")), Reply(text="not reached"))
    reason = session.ask(TASK, timeout=40)["stopReason"]
    equal(len(world.provider.requests), 1, "no further request")
    equal((reason, session.notices(), session.text()), ("end_turn", ["A hook ended the turn: that is enough"], ""), "the end of the turn")


@scenario("hooks", timeout=40)
def a_prompt_hook_can_block(world):
    settings(world)
    install(world, UserPromptSubmit=[(None, command(world, "prompt", {"decision": "block", "reason": "not that"}))])
    session = open_session(world, "full-access")
    world.script(Reply(text="not reached"))
    reason = session.ask(TASK, timeout=40)["stopReason"]
    equal(world.provider.requests, [], "no request")
    equal((reason, session.notices(), session.text()), ("refusal", ["A hook blocked this prompt: not that"], ""), "the end of the turn")


@scenario("hooks", timeout=40)
def a_prompt_hook_can_add_and_change(world):
    settings(world)
    install(world, UserPromptSubmit=[(None, command(world, "prompt", specific("UserPromptSubmit", additionalContext="The sky is green.", updatedPrompt="Tell me about the weather in the north")))])
    turn(world, open_session(world, "full-access"))
    body = world.provider.requests[0].body
    contains(body, "The sky is green.", "the context")
    contains(body, "weather in the north", "the new prompt")


@scenario("hooks", timeout=40)
def a_stop_hook_keeps_the_turn_going(world):
    settings(world)
    install(world, Stop=[(None, command(world, "stop", {"decision": "block", "reason": "Run the tests too."}))])
    session = open_session(world, "full-access")
    world.script(*[Reply(text=f"answer {n}") for n in range(20)])
    session.ask(TASK, timeout=40)
    contains(world.provider.requests[1].body, "Run the tests too.", "the reason reaches the model")
    equal((len(world.provider.requests), [e.get("stop_hook_active") for e in heard(world, "stop")]), (4, [False, True, True]), "how often it can go on")


@scenario("hooks", timeout=40)
def session_start_context(world):
    settings(world)
    install(world, SessionStart=[(None, command(world, "start", specific("SessionStart", additionalContext="Today is a good day.")))])
    session = open_session(world, "full-access")
    turn(world, session)
    turn(world, session, prompt=NEXT)
    contains(world.provider.requests[0].body, "Today is a good day.", "the context")
    equal(len(heard(world, "start")), 1, "once for a session")


@scenario("hooks", timeout=40)
def a_matcher_is_a_pattern(world):
    settings(world)
    install(world, PreToolUse=[("read_.*|glob_files", command(world, "one")), ("Write", command(world, "two")), ("nothing", command(world, "three"))])
    place(world, {"a.txt": "one\n"})
    turn(world, open_session(world, "full-access"), ("read_file", {"path": "a.txt"}), ("glob_files", {"pattern": "*"}), shell("echo hi"), ("write_file", {"path": "b.txt", "content": "x"}))
    equal({name: [e["tool_name"] for e in heard(world, name)] for name in ("one", "two", "three")}, {"one": ["read_file", "glob_files"], "two": ["write_file"], "three": []}, "the tools")


@scenario("hooks", timeout=40)
def the_hook_commands_for_the_app(world):
    settings(world)
    install(world, trust=False, PreToolUse=[("Bash", {"type": "command", "command": "true"})])
    read = lambda: parsed(world.command("hook", "list", "--json").stdout)
    before = read()
    hook = before["hooks"][0]
    equal({**before, "workspace": None, "hooks": [{**hook, "file": None}]}, {"kind": "hook_list", "enabled": True, "workspace": None, "trust_refused": False, "hooks": [{"id": hook["id"], "event": "PreToolUse", "matcher": "Bash", "command": "true", "layer": "profile", "file": None, "status": "waiting"}], "problems": []}, "the list")
    equal(world.command("hook", "trust").returncode, 0, "trust")
    trusted = read()["hooks"][0]["status"]
    equal(world.command("hook", "disable", hook["id"]).returncode, 0, "disable")
    disabled = read()["hooks"][0]["status"]
    equal(world.command("hook", "enable", hook["id"]).returncode, 0, "enable")
    equal((hook["status"], trusted, disabled, read()["hooks"][0]["status"]), ("waiting", "trusted", "disabled", "trusted"), "the states")
    expect(world.command("hook", "disable", "nope").returncode != 0, "an unknown hook is refused")


@scenario("hooks", timeout=40)
def the_hooks_of_a_folder_wait_for_trust(world):
    settings(world)
    place(world, {".vouy/hooks.json": json.dumps({"hooks": {"PreToolUse": [{"matcher": "*", "hooks": [command(world, "pre")]}]}})})
    turn(world, open_session(world, "full-access"), shell("echo hi"))
    equal(heard(world, "pre"), [], "a folder is not trusted at first")
    equal(world.command("hook", "trust").returncode, 0, "trust")
    turn(world, open_session(world, "full-access"), shell("echo hi"))
    equal(len(heard(world, "pre")), 1, "after trust it runs")
