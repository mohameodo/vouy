import json
import re
import time

from lib import Call, Reply, contains, equal, expect, scenario

from ._bench import TASK, Row, last_result, open_session, parsed, place, table

HANDLE = re.compile(r"vouy-command-replay-[0-9a-f]{12}-[0-9a-f]{64}\.bin")
LOST = '{"error":{"tool":"shell","code":"ExecutionNotFound","retryable":false}}'


def finished(output, code=0, **more):
    return {"state": "completed", "exit_code": code, "output_delta": output, **more}


def wrong(problem):
    return json.dumps({"error": {"code": "invalid_shell_request", "executed": False, "problems": [problem]}}, separators=(",", ":"))


@scenario("tools", timeout=30)
def shell_runs_commands(world):
    place(world, {"x/k.txt": "k\n"})
    table(world, [
        Row("shell", {"command": "echo out; echo err >&2; exit 3"}, finished("out\nerr\n", 3), True),
        Row("shell", {"action": "run", "command": "pwd", "cwd": "x"}, finished("{workspace}/x\n")),
        Row("shell", {"command": "pwd"}, finished("{workspace}\n")),
        Row("shell", {"command": "pwd", "cwd": "{home}"}, finished("{home}\n")),
        Row("shell", {"command": "printf 'é 你好'"}, finished("é 你好")),
        Row("shell", {"command": "cat"}, finished("")),
        Row("shell", {"command": "kill -9 $$"}, {"state": "completed", "signal": 9, "output_delta": ""}, True),
        Row("shell", {"command": "command_that_is_not_there"}, finished(re.compile(r"[^\n]*command_that_is_not_there: command not found\n"), 127), True),
        Row("shell", {"command": "echo clean", "profile": "clean"}, finished("clean\n")),
        Row("shell", {"command": "export KEEP=1; cd x"}, finished("")),
        Row("shell", {"command": "echo [$KEEP]; pwd"}, finished("[]\n{workspace}\n")),
        Row("shell", {"command": "echo x", "yield_time_ms": 400000}, finished("x\n")),
    ])


@scenario("tools", timeout=30)
def shell_reads_the_startup_files(world):
    (world.home / ".bashrc").write_text("export FROM_START=yes\n")
    (world.home / ".bash_profile").write_text(". ~/.bashrc\n")
    table(world, [
        Row("shell", {"command": "echo [$FROM_START]"}, finished("[yes]\n")),
        Row("shell", {"command": "echo [$FROM_START]", "profile": "clean"}, finished("[]\n")),
    ])


@scenario("tools", timeout=30)
def shell_tells_commands_about_the_session(world):
    session = open_session(world)
    table(world, [Row("shell", {"command": "echo $VOUY_SESSION_ID"}, finished(session.id + "\n"))], session=session)


@scenario("tools", timeout=30)
def shell_refuses_bad_input(world):
    table(world, [
        Row("shell", {}, wrong("action is required."), True),
        Row("shell", {"command": ""}, wrong("command must contain 1-65536 bytes."), True),
        Row("shell", {"command": "x" * 65537}, '{"error":{"code":"invalid_shell_request","executed":false,"problems":["Arguments are too large to suggest a repair; submit the intended action with only its required fields."]}}', True),
        Row("shell", {"action": "zz"}, wrong("action must be run, interact, or stop; put the shell command in command."), True),
        Row("shell", {"action": "interact"}, wrong("session_id is required for interact."), True),
        Row("shell", {"action": "stop"}, wrong("session_id is required for stop."), True),
        Row("shell", {"command": "true", "profile": "zz"}, wrong("profile must be an advertised value."), True),
        Row("shell", {"command": "echo x", "yield_time_ms": -5}, wrong("yield_time_ms must be an integer."), True),
        Row("shell", {"command": "echo x", "timeout_ms": 0}, '{"error":{"code":"invalid_shell_request","executed":false,"problems":["timeout_ms must be at least 1; choose the intended deadline."]}}', True),
        Row("shell", {"command": "echo x", "unknown": 1}, '{"error":{"code":"invalid_shell_request","executed":false,"problems":["action is required.","unknown is not accepted for run."]}}', True),
        Row("shell", {"command": 5}, '{"error":{"code":"invalid_shell_request","executed":false,"problems":["command must be a string."]}}', True),
        Row("shell", {"command": "pwd", "cwd": "nope"}, "shell: the folder in cwd does not exist: nope. Leave cwd out to run in the workspace.", True),
        Row("shell", {"action": "interact", "session_id": "zzz"}, LOST, True),
        Row("shell", {"action": "stop", "session_id": "yyy"}, LOST, True),
    ])


@scenario("tools", timeout=30)
def shell_shortens_large_output(world):
    def part(text):
        return text.startswith("1\n2\n3\n") and text.rstrip().endswith("60000") and 4000 < len(text) < 17000

    world.script(
        Reply(calls=Call("shell", {"command": "seq 1 60000"}, id="big")),
        lambda request: Reply(calls=Call("read_tool_result", {"handle": parsed(last_result(request))["full_output_handle"], "query": "31337"}, id="more")),
        lambda request: Reply(text="done" if "31337\\x0a" in last_result(request) else "lost: " + last_result(request)),
    )
    session = open_session(world)
    session.ask(TASK)
    from ._bench import json_complaint, result_of
    said = json_complaint(world, finished(part, output_truncated=True, full_output_handle=HANDLE), result_of(world, "big"))
    expect(not said, "the shortened result", said)
    equal(session.text(), "done", "the whole output can be searched later")


@scenario("tools", timeout=30)
def shell_makes_binary_output_safe(world):
    table(world, [Row("shell", {"command": "printf 'a\\000b\\377c\\n'"}, finished("a\\x00b\\xffc\\x0a", output_terminal_safe=True, full_output_handle=HANDLE))])


@scenario("tools", timeout=30)
def shell_stops_at_the_deadline(world):
    place(world, {"slow.sh": "sleep 25 & sleep 25\n"})
    began = time.monotonic()
    table(world, [Row("shell", {"command": "bash slow.sh", "timeout_ms": 400}, {"state": "stopped", "error": "TimeoutExpired", "output_delta": ""}, True)])
    expect(time.monotonic() - began < 10, "the deadline ends the command", time.monotonic() - began)
    world.eventually(lambda: not [line for _, line in world.leftovers() if "sleep 25" in line], "the end of the command's children")


@scenario("tools", timeout=30)
def shell_shows_output_while_it_runs(world):
    world.script(Reply(calls=Call("shell", {"command": "echo first; while [ ! -e go ]; do sleep 0.05; done; echo second"}, id="s")), Reply(text="done"))
    session = open_session(world)
    turn = session.start(TASK)
    session.engine.until(lambda: any("first" in json.dumps(t.get("content", "")) for t in session.tools()), "the first line before the command ends")
    equal(session.tools()[0]["history"], ["pending", "in_progress"], "the command still runs")
    (world.workspace / "go").touch()
    session.finish(turn)
    tool = session.tools()[0]
    equal(tool["content"][0]["content"]["text"], "first\nsecond\n", "the final output")
    result = tool["command_result"]
    fixed = {k: result[k] for k in ("kind", "cwd", "exit_code", "signal", "timed_out", "stdout_bytes", "stderr_bytes", "truncated")}
    equal(fixed, {"kind": "command", "cwd": str(world.workspace), "exit_code": 0, "signal": None, "timed_out": False, "stdout_bytes": 13, "stderr_bytes": 0, "truncated": False}, "the result for the client")
    expect(type(result["duration_ms"]) is int, "the time the command took", result)
    equal((tool["title"], tool["kind"], tool["rawInput"]["action"]), ("Running", "execute", "run"), "how the command is shown")


@scenario("tools", timeout=40)
def shell_keeps_a_command_running(world):
    seen = []

    def step(arguments):
        def reply(request):
            seen.append(parsed(last_result(request)))
            filled = {k: seen[0]["session_id"] if v == "$" else v for k, v in arguments.items()}
            return Reply(calls=Call("shell", filled, id=f"s{len(seen)}"))
        return reply

    def end(request):
        seen.append(parsed(last_result(request)))
        return Reply(text="done")

    world.script(
        Reply(calls=Call("shell", {"command": "echo start; while [ ! -e go ]; do sleep 0.05; done; echo end", "yield_time_ms": 300}, id="s0")),
        step({"command": "touch go"}),
        step({"action": "interact", "session_id": "$"}),
        step({"action": "interact", "session_id": "$"}),
        end,
    )
    open_session(world).ask(TASK, timeout=30)
    first, _, second, third = seen
    equal({k: first[k] for k in ("state", "backend", "persistence", "output_delta")}, {"state": "running", "backend": "captured", "persistence": "process", "output_delta": "start\n"}, "the running command")
    expect("exit_code" not in first and first["running_ms"] >= 250, "a running command has no exit code", first)
    equal((second["state"], second["exit_code"], second["output_delta"]), ("completed", 0, "end\n"), "only the new output comes")
    equal((third["state"], third["exit_code"], third["output_delta"]), ("completed", 0, ""), "a finished command can be asked again")


@scenario("tools", timeout=40)
def shell_stops_a_running_command(world):
    seen = []

    def step(**arguments):
        def reply(request):
            seen.append(parsed(last_result(request)))
            return Reply(calls=Call("shell", {**arguments, "session_id": seen[0]["session_id"]}, id=f"s{len(seen)}"))
        return reply

    def end(request):
        seen.append(parsed(last_result(request)))
        return Reply(text="done")

    world.script(
        Reply(calls=Call("shell", {"command": "sleep 28 & sleep 27; echo no", "yield_time_ms": 250}, id="s0")),
        step(action="interact", chars="x\n", yield_time_ms=100),
        step(action="stop"),
        step(action="stop"),
        end,
    )
    open_session(world).ask(TASK, timeout=30)
    equal(seen[1], {"error": {"tool": "shell", "code": "InvalidBackend", "retryable": False}}, "a command without a terminal takes no typing")
    equal((seen[2]["state"], seen[2]["signal"], seen[2]["output_delta"]), ("stopped", 15, ""), "the stopped command")
    equal(seen[3]["state"], "stopped", "stopping twice is fine")
    world.eventually(lambda: not [line for _, line in world.leftovers() if "sleep 2" in line], "the end of the whole group")


@scenario("tools", timeout=40)
def shell_offers_a_terminal(world):
    seen = []

    def type_in(request):
        seen.append(parsed(last_result(request)))
        return Reply(calls=Call("shell", {"action": "interact", "session_id": seen[0]["session_id"], "chars": "hey\r", "yield_time_ms": 3000}, id="s1"))

    def end(request):
        seen.append(parsed(last_result(request)))
        return Reply(text="done")

    world.script(Reply(calls=Call("shell", {"command": "test -t 0 && test -t 1 && read x; echo got $x", "tty": True, "yield_time_ms": 400}, id="s0")), type_in, end)
    open_session(world).ask(TASK, timeout=30)
    equal((seen[0]["state"], seen[0]["backend"], seen[0]["persistence"]), ("running", "tty", "session"), "a command in a terminal waits for typing")
    equal((seen[1]["state"], seen[1]["exit_code"], seen[1]["accepted_bytes"]), ("completed", 0, 4), "the typed line ends it")
    contains(seen[1]["output_delta"], "got hey\r\n", "the program read what was typed")


@scenario("tools", timeout=40)
def shell_commands_end_with_the_engine(world):
    world.script(Reply(calls=Call("shell", {"command": "sleep 29", "yield_time_ms": 250}, id="s0")), Reply(text="done"))
    session = open_session(world)
    session.ask(TASK)
    running = lambda: [line for _, line in world.leftovers() if "sleep 29" in line]
    expect(running(), "the command outlives the turn")
    session.engine.close()
    world.eventually(lambda: not running(), "the end of the command after the engine closed")


@scenario("tools", timeout=40)
def cancel_ends_a_running_command(world):
    world.script(Reply(calls=Call("shell", {"command": "echo here; sleep 26 & sleep 26"}, id="s0")))
    session = open_session(world)
    turn = session.start(TASK)
    session.engine.until(lambda: any("here" in json.dumps(t.get("content", "")) for t in session.tools()), "the command to run")
    began = time.monotonic()
    session.cancel()
    equal(session.finish(turn)["stopReason"], "cancelled", "the prompt ends as cancelled")
    expect(time.monotonic() - began < 5, "cancel is quick")
    world.eventually(lambda: not [line for _, line in world.leftovers() if "sleep 26" in line], "the end of the command and its children")
    expect(session.tools()[0]["status"] in ("failed", "completed", "cancelled"), "no tool call stays open", session.tools()[0])
    world.script(Reply(text="fresh"))
    equal(session.ask("Now do the next part of the work that I described")["stopReason"], "end_turn", "the session goes on")


@scenario("tools", timeout=30)
def several_commands_run_in_one_step(world):
    world.script(Reply(calls=[Call("shell", {"command": f"echo n{n}"}, id=f"c{n}") for n in range(4)] + [Call("read_file", {"path": "gone"}, id="gone")]), Reply(text="done"))
    session = open_session(world)
    session.ask(TASK)
    given = [m for m in world.provider.requests[-1].messages if m.get("role") == "tool"]
    equal([m["tool_call_id"] for m in given], ["c0", "c1", "c2", "c3", "gone"], "every call has its result, in order")
    for number in range(4):
        contains(given[number]["content"], f"n{number}\\n", "the result belongs to its call")
    equal([t["status"] for t in session.tools()], ["completed"] * 4 + ["failed"], "each call has its own status")
