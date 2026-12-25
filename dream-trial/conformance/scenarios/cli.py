import base64
import json
import re
import subprocess
import threading
import urllib.request
from urllib.parse import parse_qs, urlsplit

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import TASK, open_session, parsed, place
from . import _routes
from ._mcp_login import LoginServer, saved_login
from .subagents import is_child, message, run as delegate

PIXEL = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="


def run(world, *arguments, stdin=None, environment=None, cwd=None):
    return subprocess.run(
        [*world.engine_command, *arguments], env={**world.environment, **(environment or {})}, cwd=str(cwd or world.workspace),
        stdin=subprocess.DEVNULL if stdin is None else None, input=stdin, capture_output=True, text=True, timeout=30, start_new_session=True,
    )


def good(done):
    equal(done.returncode, 0, "the exit status, with the errors " + done.stderr[-600:])
    return done.stdout


def events(done):
    return [parsed(line) for line in good(done).splitlines() if line.strip()]


def reading(world, answer="It says **one**.", usage=None):
    place(world, {"a.txt": "one\n"})
    world.script(Reply(calls=Call("read_file", {"path": "a.txt"}, id="c1"), usage=usage), Reply(text=answer, usage=usage))


def sessions(world):
    return parsed(good(run(world, "sessions", "--json")))["sessions"]


@scenario("cli", timeout=40)
def ask_prints_the_answer(world):
    reading(world)
    done = run(world, "ask", "--", TASK)
    equal((good(done), done.stderr), ("It says **one**.", "Reading a.txt\n"), "the output and the progress")
    equal(len(sessions(world)), 1, "the session is saved")


@scenario("cli", timeout=40)
def ask_without_the_dashes(world):
    reading(world)
    equal(good(run(world, "ask", TASK)), "It says **one**.", "the output")


@scenario("cli", timeout=40)
def ask_with_the_prompt_on_stdin(world):
    world.script(Reply(text="fine"))
    equal(good(run(world, "ask", "--no-save", "--ask", stdin=TASK + "\nwith a second line", environment={"VOUY_READ_ONLY": "1"})), "fine", "the output")
    contains(world.provider.requests[0].messages[-1]["content"], TASK + "\nwith a second line", "the prompt")
    equal(sessions(world), [], "nothing is saved")


@scenario("cli", timeout=40)
def ask_streams_events(world):
    reading(world, usage={"input": 100, "output": 7})
    lines = events(run(world, "ask", "--no-save", "--stream-events", "--", TASK, environment={"VOUY_MAX_AGENT_STEPS": "10"}))
    equal([line["type"] for line in lines if line["type"] != "text"], ["turn_start", "tool_start", "tool_end", "result"], "the kinds of events")
    equal(lines[0], {"type": "turn_start", "session_id": "", "model": "fake-model", "provider": "fake"}, "the first event")
    start = next(line for line in lines if line["type"] == "tool_start")
    equal((start["call_id"], start["name"], start["target"], start["arguments"]), ("c1", "read_file", "a.txt", {"path": "a.txt"}), "the start of a tool")
    expect(re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z", start["started_at"]), "the time", start)
    end = next(line for line in lines if line["type"] == "tool_end")
    equal((end["call_id"], end["name"], end["status"]), ("c1", "read_file", "completed"), "the end of a tool")
    last = lines[-1]
    equal({k: last.get(k) for k in ("output", "final_output", "exit_code", "model", "session_id", "steps", "usage", "notices")}, {
        "output": "It says **one**.", "final_output": "It says one.", "exit_code": 0, "model": "fake-model", "session_id": "", "steps": 1,
        "usage": {"input_tokens": 200, "output_tokens": 14}, "notices": [],
    }, "the result")
    equal(last["tool_calls"][0]["result"], {"text": "<path>a.txt</path>\n<content>\n1\tone\n</content>", "bytes": 45, "truncated": False}, "the tool in the result")


@scenario("cli", timeout=40)
def ask_prints_json(world):
    reading(world)
    told = parsed(good(run(world, "ask", "--json", "--", TASK)))
    equal((told["output"], told["exit_code"], [c["name"] for c in told["tool_calls"]], [c["status"] for c in told["tool_calls"]]), ("It says **one**.", 0, ["read_file"], ["success"]), "the answer")
    equal(told["session_id"], sessions(world)[0]["id"], "the session")


@scenario("cli", timeout=40)
def ask_read_only(world):
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="s")), Reply(calls=Call("write_file", {"path": "b.txt", "content": "x"}, id="w")), Reply(text="no"))
    lines = events(run(world, "ask", "--no-save", "--stream-events", "--ask", "--", TASK, environment={"VOUY_READ_ONLY": "1"}))
    equal(world.provider.requests[0].tools, ["read_file", "glob_files", "grep_files", "toolbox", "update_plan", "web_fetch", "read_tool_result"], "the tools on offer")
    equal([line["status"] for line in lines if line["type"] == "tool_end"], ["denied", "denied"], "the tools that change something")
    equal(list(world.workspace.iterdir()), [], "nothing changed")


@scenario("cli", timeout=40)
def ask_mode_refuses_without_a_person(world):
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="s")), Reply(text="no"))
    done = run(world, "ask", "--no-save", "--ask", "--", TASK)
    equal((done.returncode, done.stderr), (1, "Running touch made.txt\nvouy ask: this action needs your approval, and vouy ask can't ask you\nvouy ask: blocked action: Running touch made.txt\nvouy ask: rerun with --auto to let the safety review check this exact action, or approve it in an interactive vouy session\n"), "the refusal")
    expect(not (world.workspace / "made.txt").exists(), "nothing changed")


@scenario("cli", timeout=40)
def ask_with_full_access(world):
    for flags in (["--full-access"], ["--yolo"], ["--permission-mode", "full-access"]):
        world.script(Reply(calls=Call("shell", {"command": "echo x >> made.txt"}, id=flags[0])), Reply(text="ok"))
        good(run(world, "ask", "--no-save", *flags, "--", TASK))
    equal((world.workspace / "made.txt").read_text(), "x\nx\nx\n", "every form runs the command")


@scenario("cli", timeout=40)
def ask_with_a_system_text(world):
    world.script(Reply(text="ok"))
    good(run(world, "ask", "--no-save", "--ask", "--system", "You are a pirate.", "--no-color", "--timeout", "300", "--model", "other-model", "--", TASK))
    request = world.provider.requests[0]
    equal((request.messages[0]["content"].strip(), request.body["model"]), ("You are a pirate.", "other-model"), "the base text and the model")
    expect("read_file" in request.tools, "the tools stay")


@scenario("cli", timeout=40)
def ask_bare(world):
    world.script(Reply(text=["ba", "re"], usage={"input": 9, "output": 2}))
    lines = events(run(world, "ask", "--bare", "--stream-events", "--system", "You are short.", stdin="What is this?"))
    equal("".join(line["text"] for line in lines if line["type"] == "text"), "bare", "the text events")
    equal((lines[-1]["output"], lines[-1]["usage"], lines[-1].get("error")), ("bare", {"input_tokens": 9, "output_tokens": 2}, None), "the result")
    request = world.provider.requests[0]
    equal((request.tools, request.messages[0]["content"], request.messages[-1]["content"]), ([], "You are short.", "What is this?"), "the request")
    equal(sessions(world), [], "nothing is saved")


@scenario("cli", timeout=40)
def ask_with_a_picture(world):
    world.configure(model={"supports_vision": True})
    (world.workspace / "p.png").write_bytes(base64.b64decode(PIXEL))
    world.script(Reply(text="a dot"))
    good(run(world, "ask", "--bare", "--stream-events", "--system", "Look.", "--provider", "fake", "--model", "fake-model", "--image", str(world.workspace / "p.png"), stdin="What does this show?"))
    contains(world.provider.requests[0].messages[-1]["content"], f"data:image/png;base64,{PIXEL}", "the picture reaches the model")


@scenario("cli", timeout=40)
def ask_says_when_effort_is_unavailable(world):
    done = run(world, "ask", "--no-save", "--ask", "--effort", "low", stdin=TASK)
    equal((done.returncode, done.stdout, done.stderr), (2, "", "vouy ask: Reasoning effort is unavailable for the active model\n"), "the refusal")


@scenario("cli", timeout=40)
def ask_goes_on_with_a_session(world):
    world.script(Reply(text="first"), Reply(text="second"), Reply(text="third"))
    good(run(world, "ask", "--", TASK))
    good(run(world, "ask", "--resume", "last", "--", "Now the next part of that same work"))
    session_id = sessions(world)[0]["id"]
    good(run(world, "ask", "--resume", session_id, "--", "And now the last part of that same work"))
    equal([m["content"] for m in world.provider.requests[-1].messages if m["role"] == "assistant"], ["first", "second"], "the conversation")
    equal(len(sessions(world)), 1, "one session")


@scenario("cli", timeout=40)
def ask_reports_a_provider_error(world):
    world.script(Reply(status=400, message="bad day"), Reply(status=400, message="bad day"))
    done = run(world, "ask", "--no-save", "--", TASK)
    equal((done.returncode, done.stdout), (1, ""), "the exit status and the output")
    equal(done.stderr, "vouy ask: API request failed · HTTP 400 · bad day\n", "the error")
    done = run(world, "ask", "--no-save", "--stream-events", "--", TASK)
    last = parsed((done.stdout.splitlines() or [""])[-1])
    equal((done.returncode, last["type"], last["exit_code"], last["output"], last["final_output"]), (1, "result", 1, "API request failed · HTTP 400 · bad day\n", ""), "the result event")


@scenario("cli", timeout=40)
def ask_refuses_bad_flags(world):
    found = []
    for words in (["ask"], ["ask", "--nope", "x"], ["ask", "--provider"], ["ask", "--permission-mode", "wild", "--", "x"], ["ask", "--image", "gone.png", "--", "x"], ["ask", "--no-save", "--resume", "last", "--", "x"], ["ask", "--resume", "nope", "--", "x"], ["ask", "--provider", "nope", "--", "x"]):
        done = run(world, *words)
        found.append((done.returncode, done.stderr.splitlines()[0] if done.stderr else ""))
    equal([(status, text.split(";")[0]) for status, text in found], [
        (2, "vouy ask: missing prompt"), (2, "vouy ask: unknown flag --nope"), (2, "vouy ask: --provider needs a value"),
        (2, "vouy ask: --permission-mode accepts ask, auto, or full-access"), (1, 'vouy ask: failed to attach image "gone.png": image file not found'),
        (2, "vouy ask: --no-save cannot be used with --resume"), (1, "vouy: session not found"), (2, "vouy ask: unknown provider nope"),
    ], "the refusals")
    equal(world.provider.requests, [], "no model request")


@scenario("cli", timeout=40)
def fork_copies_a_session(world):
    session = open_session(world, "full-access")
    world.script(Reply(text="first"), Reply(text="on the copy"))
    session.ask(TASK)
    session.engine.close()
    words = good(run(world, "session", "fork", session.id))
    fork = re.fullmatch(rf"\[session fork\] copied {session.id} to (\S+)\nhistory_turns: 1\nresume: vouy --resume (\S+)\n", words)
    expect(fork and fork[1] == fork[2] and fork[1] != session.id, "the words of the command", words)
    engine = world.engine()
    listed = engine.ok("session/list", {"cwd": str(world.workspace)})["sessions"]
    equal(sorted(entry["sessionId"] for entry in listed), sorted([session.id, fork[1]]), "both sessions are listed")
    copy = engine.load_session(fork[1])
    contains(copy.text(), "first", "the copy replays the history")
    copy.ask("Now go on with the copy of that same work")
    contains(world.provider.requests[-1].body, TASK, "the copy remembers")
    engine.close()
    told = parsed(good(run(world, "session", "fork", session.id, "--json")))
    equal({k: v for k, v in told.items() if k != "fork_id"}, {"kind": "session_fork", "source_id": session.id, "workspace_root": str(world.workspace), "history_turns": 1, "copied_agents": 0, "files_complete": True}, "the fork as JSON")


@scenario("cli", timeout=40)
def fork_of_a_session_in_use(world):
    session = open_session(world, "full-access")
    world.script(Reply(text="first"), Reply(text="second"))
    session.ask(TASK)
    contains(good(run(world, "session", "fork", session.id)), "history_turns: 1", "a live session can be copied")
    equal(session.ask("Now go on with that same work")["stopReason"], "end_turn", "the first one goes on")
    done = run(world, "session", "fork", "nope")
    equal((done.returncode, done.stdout, done.stderr), (1, "", "vouy session: record not found\n"), "an unknown session")


@scenario("cli", timeout=40)
def config_changes_one_setting(world):
    path = world.home / ".vouy/settings.json"
    before = json.loads(path.read_text())
    equal(good(run(world, "config", "set", "experimental.hooks", "true")), "experimental.hooks set to true in ~/.vouy/settings.json.\n", "the words of the command")
    equal(json.loads(path.read_text()), {**before, "experimental": {"hooks": True}}, "the file")
    equal(good(run(world, "config", "get", "experimental.hooks")), "true\n", "the value")
    equal(good(run(world, "config", "unset", "experimental.hooks")), "experimental.hooks removed from ~/.vouy/settings.json.\n", "the words of the command")
    lacks(good(run(world, "config")), "experimental.hooks", "the list")
    refused = [run(world, "config", "set", "nope.x", "1"), run(world, "config", "set", "fast_mode", "maybe")]
    equal([(d.returncode, d.stderr.splitlines()[0]) for d in refused], [(2, "vouy config: unknown setting nope"), (2, "vouy config: invalid value for fast_mode: maybe (use true or false)")], "the refusals")


@scenario("cli", timeout=40)
def sessions_and_one_session(world):
    world.script(Reply(text="first"))
    good(run(world, "ask", "--", TASK))
    entry = sessions(world)[0]
    equal((entry["title"], entry["workspace_root"], entry["history_len"]), ("Please carry out the steps that I described", str(world.workspace), 1), "the entry")
    contains(good(run(world, "sessions")), entry["id"], "the table")
    shown = good(run(world, "session", entry["id"], "--tail", "1"))
    contains(shown, TASK, "the turn")
    contains(shown, "first", "the turn")


@scenario("cli", timeout=40)
def the_version(world):
    expect(re.fullmatch(r"\d+\.\d+\.\d+\S*\n", good(run(world, "--version"))), "the version")
    expect("ask" in good(run(world, "--help")), "the help")
    done = run(world, "no-such-command", "x")
    equal((done.returncode, done.stdout), (2, ""), "an unknown command")


@scenario("cli", timeout=40)
def tides_for_the_app(world):
    equal(parsed(good(run(world, "tides", "list", "--json")))["tides"], [], "none at first")
    made = parsed(good(run(world, "tides", "add", "Look at the news", "--name", "News", "--folder", str(world.workspace), "--access", "read", "--every", "1d", "--model", "fake-model")))
    first = parsed(good(run(world, "tides", "list", "--json")))["tides"][0]
    name = first["id"]
    states = [first]
    for words in (["pause", name], ["access", name, "full"], ["resume", name]):
        parsed(good(run(world, "tides", *words)))
        states.append(parsed(good(run(world, "tides", "list", "--json")))["tides"][0])
    parsed(good(run(world, "tides", "rm", name)))
    equal(parsed(good(run(world, "tides", "list", "--json")))["tides"], [], "none at the end")
    fields = {"id": "tide-1", "name": "News", "prompt": "Look at the news", "workspace": str(world.workspace), "model": "fake-model", "schedule": "1d", "lastRunMs": None, "lastSession": None, "lastStatus": None}
    expect(all(isinstance(s.pop("nextRunMs"), int) for s in states), "the time of the next run", states)
    equal(states, [{**fields, "access": access, "paused": paused} for access, paused in (("read", False), ("read", True), ("full", True), ("full", False))], "the entries")
    equal(made["tide"]["id"], name, "the new entry")


@scenario("cli", timeout=40)
def signing_in_and_out_without_a_terminal(world):
    found = [run(world, "logout", "nope"), run(world, "mcp", "login", "nope")]
    equal([(d.returncode, d.stdout, d.stderr) for d in found], [(2, "", "usage: vouy logout [woozlit|google|codex|grok] [--disconnect]\n"), (1, "", "No MCP server named nope. vouy mcp list shows them.\n")], "the refusals")


@scenario("cli", timeout=40)
def tides_run_belongs_to_the_app(world):
    done = run(world, "tides", "run", "tide-1")
    equal((done.returncode, done.stdout, done.stderr), (2, "", "vouy tides: serve and run start agent turns; run them with the Vouy app binary\n"), "the refusal")


@scenario("cli", timeout=40)
def servers_added_and_removed_by_the_app(world):
    equal(good(run(world, "mcp", "add", "--global", "--no-login", "web", "http://127.0.0.1:9/mcp")), "Added web to ~/.vouy/mcp.json.\n", "a web server")
    equal(good(run(world, "mcp", "add", "--global", "--no-login", "local", "--", "python3", "x.py", "--a")), "Added local to ~/.vouy/mcp.json.\n", "a program")
    listed = parsed(good(run(world, "mcp", "list", "--json")))["servers"]
    equal([(entry["name"], entry["source"], entry["transport"], entry["status"]) for entry in listed], [("web", "profile", "http", "idle"), ("local", "profile", "stdio", "idle")], "the list")
    equal(good(run(world, "mcp", "remove", "--global", "web")), "Removed web from ~/.vouy/mcp.json.\n", "the removal")
    done = run(world, "mcp", "remove", "--global", "web")
    equal((done.returncode, done.stdout, done.stderr), (1, "", "No MCP server named web in ~/.vouy/mcp.json.\n"), "a server that is gone")
    done = run(world, "mcp", "remove", "--project", "local")
    equal(done.returncode, 1, "the other folder has no such server")
    equal([entry["name"] for entry in parsed(good(run(world, "mcp", "list", "--json")))["servers"]], ["local"], "the server that stays")


@scenario("cli", timeout=40)
def signing_in_says_why_it_cannot(world):
    done = run(world, "login", "nope")
    equal((done.returncode, done.stdout, done.stderr), (2, "", "usage: vouy login [woozlit|google|codex|grok] [--api-key]\n"), "an unknown login")
    done = run(world, "logout", "google")
    equal((done.returncode, done.stdout, done.stderr), (0, "No Google API key found.\n", ""), "a login that is not there")


@scenario("cli", timeout=40)
def ask_stops_at_the_step_limit(world):
    place(world, {"a.txt": "one\n"})
    world.script(*[Reply(text="Looking.", calls=Call("read_file", {"path": "a.txt"}, id=f"c{n}")) for n in range(3)])
    done = run(world, "ask", "--no-save", "--json", "--", TASK, environment={"VOUY_MAX_AGENT_STEPS": "3"})
    told = parsed(done.stdout)
    equal((done.returncode, told["exit_code"], told["final_output"], told["steps"], told.get("partial")), (1, 1, "", 3, True), "the result")
    equal(done.stderr.splitlines()[-1], "Agent step limit reached; continue with a follow-up prompt if needed.", "the reason")
    equal(len(world.provider.requests), 3, "the model requests")
    done = run(world, "ask", "--no-save", "--json", "--", TASK, environment={"VOUY_MAX_AGENT_STEPS": "many"})
    equal((done.returncode, parsed(done.stdout)["error"], done.stderr), (1, "InvalidMaxAgentStepsOverride", ""), "a limit that is not a number")
    done = run(world, "ask", "--no-save", "--", TASK, environment={"VOUY_MAX_AGENT_STEPS": "many"})
    equal((done.returncode, done.stderr), (1, "vouy: VOUY_MAX_AGENT_STEPS accepts a whole number, or 0 for no limit\n"), "the words for a person")


@scenario("cli", timeout=40)
def ask_stops_at_the_input_limit(world):
    done = run(world, "ask", "--no-save", "--json", "--", TASK, environment={"VOUY_TURN_INPUT_LIMIT": "100"})
    told = parsed(done.stdout)
    equal((done.returncode, told["exit_code"], told["output"], told["steps"]), (1, 1, "", 0), "the result")
    equal(done.stderr, "Estimated input limit reached. Reduce the context or adjust the limit in Agent & Runtime.\n", "the reason")
    equal(world.provider.requests, [], "nothing was sent")
    world.script(Reply(text="fine"), Reply(text="fine"))
    for limit in ("0", "10000000"):
        equal(good(run(world, "ask", "--no-save", "--", TASK, environment={"VOUY_TURN_INPUT_LIMIT": limit})), "fine", "a limit that leaves room")


@scenario("cli", timeout=40)
def ask_stops_when_the_input_limit_is_used_up(world):
    place(world, {"a.txt": "one\n"})
    world.script(Reply(calls=Call("read_file", {"path": "a.txt"}, id="c1")), Reply(text="end"))
    good(run(world, "ask", "--no-save", "--", TASK))
    sent = len(world.provider.requests[0].raw) // 4
    world.script(Reply(calls=Call("read_file", {"path": "a.txt"}, id="c1")))
    done = run(world, "ask", "--no-save", "--", TASK, environment={"VOUY_TURN_INPUT_LIMIT": str(sent * 2)})
    equal((done.returncode, done.stderr.splitlines()[-1]), (1, "Estimated input limit reached. Reduce the context or adjust the limit in Agent & Runtime."), "the second request does not fit")
    equal(len(world.provider.requests), 3, "the model requests")


@scenario("cli", timeout=40)
def ask_reports_a_refused_login(world):
    world.script(Reply(status=401, message="no"), Reply(status=403, message="no"))
    done = run(world, "ask", "--no-save", "--stream-events", "--", TASK)
    last = parsed(done.stdout.splitlines()[-1])
    equal((done.returncode, last["exit_code"], last["auth_failure"]), (1, 1, {"source": "configured provider", "reason": "http_unauthorized", "http_status": 401}), "the refused login")
    done = run(world, "ask", "--no-save", "--stream-events", "--", TASK)
    last = parsed(done.stdout.splitlines()[-1])
    equal((done.returncode, last["output"], "auth_failure" in last), (1, "API access denied · HTTP 403 · no\n", False), "no access")


@scenario("cli", timeout=40)
def ask_reports_a_recovered_request(world):
    world.script(Reply(status=500, message="oops"), Reply(text="fine"))
    done = run(world, "ask", "--no-save", "--json", "--", TASK)
    told = parsed(good(done))
    equal((told["final_output"], told["recovery"]), ("fine", {"state": "recovered", "attempt": 2, "cause": "server"}), "the recovery")
    expect(told["notices"], "a notice says it", told)
    equal([list(told).index("usage") < list(told).index("recovery") < list(told).index("notices")], [True], "the order of the fields")


@scenario("cli", timeout=40)
def ask_tells_how_a_command_ended(world):
    world.script(Reply(calls=Call("shell", {"action": "run", "command": "exit 3"}, id="s1")), Reply(calls=Call("shell", {"action": "run", "command": "printf hi"}, id="s2")), Reply(calls=Call("nope", {}, id="s3")), Reply(text="end"))
    done = run(world, "ask", "--no-save", "--full-access", "--stream-events", "--", TASK)
    lines = events(done)
    equal([(line["status"], line.get("error")) for line in lines if line["type"] == "tool_end"], [("failed", "Exited 3: Running exit 3"), ("completed", None), ("failed", "Failed: Trying a tool vouy doesn't have: nope")], "the ends of the tools")
    failed, ran, unknown = lines[-1]["tool_calls"]
    equal((failed["status"], failed["action"], failed["error"], failed["command_result"]["exit_code"]), ("error", "run", {"category": "command_failed", "code": "nonzero_exit"}, 3), "the failed command")
    equal((ran["status"], "action" in ran, "error" in ran, ran["command_result"]["stdout_bytes"], parsed(ran["result"]["text"])["output_delta"]), ("success", False, False, 2, "hi"), "the command that ran")
    equal((unknown["status"], unknown["result"]["text"], "error" in unknown), ("error", "Unsupported tool: nope", False), "the unknown tool")
    equal(done.stderr, "Full access enabled: vouy permission checks disabled\nRunning exit 3\nRunning printf hi\nhi\nTrying a tool vouy doesn't have: nope\n", "the progress")
    world.script(Reply(text="end"))
    equal(run(world, "ask", "--no-save", "--full-access", "--", TASK).stderr, "", "the warning about full access comes once")
    equal(json.loads((world.home / ".vouy/settings.json").read_text())["yolo_acknowledged"], True, "it is remembered")


@scenario("cli", timeout=40)
def ask_reports_a_blocked_action_once(world):
    world.script(Reply(calls=Call("shell", {"action": "run", "command": "touch z"}, id="s1")))
    done = run(world, "ask", "--no-save", "--ask", "--stream-events", "--", TASK)
    lines = [parsed(line) for line in done.stdout.splitlines()]
    end = next(line for line in lines if line["type"] == "tool_end")
    equal((end["status"], end["error"]), ("denied", "NonInteractivePermissionRequired"), "the end of the tool")
    last = lines[-1]
    equal((done.returncode, last["error"], len(last["tool_calls"])), (1, "NonInteractivePermissionRequired", 1), "the result")
    call = last["tool_calls"][0]
    equal((call["status"], call["result"]["text"], call["action"], call["error"]), ("error", "Permission required", "run", {"category": "rejected", "code": "rejected"}), "the record")


@scenario("cli", timeout=40)
def ask_blocked_by_a_rule_says_so(world):
    world.configure(settings={"permission": {"bash": {"touch *": "ask"}}})
    world.script(Reply(calls=Call("shell", {"action": "run", "command": "touch z"}, id="s1")))
    done = run(world, "ask", "--no-save", "--auto", "--", TASK)
    equal((done.returncode, done.stderr), (1, "Running touch z\nvouy ask: a permission rule asks before this action, and vouy ask can't ask you\nvouy ask: blocked action: Running touch z\nvouy ask: to allow it, approve it in an interactive vouy session, or add a narrow permission rule that allows it\n"), "the refusal")


@scenario("cli", timeout=40)
def ask_keeps_a_question_in_the_record(world):
    asked = {"questions": [{"question": " Which? ", "header": "h", "options": [{"label": "a", "description": "b"}, {"label": "c", "description": "d"}]}]}
    world.script(Reply(text="Hm.", calls=Call("ask_user_question", asked, id="q1")), Reply(text="end"))
    lines = events(run(world, "ask", "--no-save", "--stream-events", "--", TASK))
    equal([line["type"] for line in lines], ["turn_start", "result"], "a question is no visible tool")
    last = lines[-1]
    equal((last["steps"], last["output"], [(call["name"], call["status"], call["question"]) for call in last["tool_calls"]]), (0, "Hm.\n\nend", [("ask_user_question", "success", "Which?")]), "the record")
    equal(last["tool_calls"][0]["result"]["text"], "(ask_user_question is only available in the interactive shell; ask the user freeform instead)", "the answer to the model")


@scenario("cli", timeout=40)
def ask_goes_back_to_the_folder_of_the_session(world):
    world.configure(model={}, settings={"models": {"fake": "fake-model"}})
    world.script(Reply(text="first"), Reply(text="second"))
    good(run(world, "ask", "--model", "other-model", "--", TASK))
    session_id = sessions(world)[0]["id"]
    done = run(world, "ask", "--resume", session_id, "--json", "--", "Now the next part of that same work", cwd=world.home)
    told = parsed(good(done))
    equal((told["model"], world.provider.requests[-1].body["model"], done.stderr), ("other-model", "other-model", f"vouy ask: working in {world.workspace}, this session's folder\n"), "the model and the folder of the session")


@scenario("cli", timeout=40)
def ask_refusals_carry_a_code(world):
    found = []
    for words in (["--effort", "low"], ["--provider", "nope"], ["--resume", "nope"], ["--image", "gone.png"], ["--provider", "codex"], ["--allow-all"]):
        done = run(world, "ask", "--json", *words, "--", TASK)
        told = parsed(done.stdout)
        found.append((done.returncode, told["exit_code"], told.get("error")))
    equal(found, [
        (2, 2, "UnavailableReasoningEffort"), (2, 2, "UnknownConfiguredProvider"), (1, 1, "SessionNotFound"), (1, 1, "FileNotFound: gone.png"), (1, 1, "CodexModelNotSelected"), (2, 2, "InvalidAskArgs"),
    ], "the codes")
    equal(world.provider.requests, [], "no model request")


@scenario("cli", timeout=40)
def ask_takes_settings_for_one_run(world):
    before = (world.home / ".vouy/settings.json").read_text()
    place(world, {"a.txt": "one\n"})
    world.script(Reply(calls=Call("read_file", {"path": "a.txt"}, id="c1")))
    done = run(world, "ask", "--no-save", "--config", "max_agent_steps=1", "--", TASK)
    equal((done.returncode, done.stderr.splitlines()[-1]), (1, "Agent step limit reached; continue with a follow-up prompt if needed."), "the setting takes effect")
    refused = [run(world, "ask", "--config", text, "--", "x") for text in ("max_agent_steps", "nope=1", "max_agent_steps=few")]
    equal([(done.returncode, done.stdout, done.stderr.startswith("vouy ask: ")) for done in refused], [(2, "", True)] * 3, "the refusals")
    equal((world.home / ".vouy/settings.json").read_text(), before, "the file stays as it was")


@scenario("cli", timeout=40)
def the_language_of_the_app(world):
    world.script(Reply(text="fine"), Reply(text="fine"))
    equal(good(run(world, "ask", "--no-save", "--", TASK, environment={"VOUY_LANG": "fr"})), "fine", "by the environment")
    equal(good(run(world, "--lang", "zh", "ask", "--no-save", "--", TASK)), "fine", "by the flag")
    expect(re.fullmatch(r"\d+\.\d+\.\d+\S*\n", good(run(world, "--lang=zh", "--version"))), "before the version")


@scenario("cli", timeout=40)
def recover_copies_a_session(world):
    world.script(Reply(text="first"), Reply(text="on the copy"))
    good(run(world, "ask", "--", TASK))
    session_id = sessions(world)[0]["id"]
    before = world.log_path(session_id).read_bytes()
    words = good(run(world, "session", "recover", session_id))
    copy = re.fullmatch(rf"\[session recovery\] copied {session_id} to (\S+)\nhistory_turns: 1\nresume: vouy --resume (\S+)\n", words)
    expect(copy and copy[1] == copy[2] and copy[1] != session_id, "the words of the command", words)
    equal(world.log_path(session_id).read_bytes(), before, "the first session stays as it was")
    good(run(world, "ask", "--resume", copy[1], "--", "Now go on with the copy of that same work"))
    contains(world.provider.requests[-1].body, TASK, "the copy remembers")
    done = run(world, "session", "recover", "nope")
    equal((done.returncode, done.stdout, done.stderr), (1, "", "vouy session: record not found\n"), "an unknown session")


@scenario("cli", timeout=40)
def status_and_doctor(world):
    told = parsed(good(run(world, "status", "--json")))
    contains(json.dumps(told), "fake-model", "the status")
    told = parsed(run(world, "doctor", "--json").stdout)
    expect(told, "the checks", told)
    for words in (["status", "--nope"], ["doctor", "x"], ["usage", "--nope"], ["models", "--nope"]):
        done = run(world, *words)
        equal((done.returncode, done.stdout), (2, ""), " ".join(words))


@scenario("cli", timeout=40)
def ask_limits_the_time_of_a_command(world):
    world.script(Reply(calls=Call("shell", {"action": "run", "command": "sleep 9"}, id="s1")), Reply(calls=Call("shell", {"action": "run", "command": "sleep 1.2; echo x", "timeout_ms": 9000}, id="s2")), Reply(text="end"))
    told = parsed(good(run(world, "ask", "--no-save", "--full-access", "--timeout", "1", "--json", "--", TASK)))
    first, second = told["tool_calls"]
    equal((first["error"], first["command_result"]["timed_out"]), ({"category": "command_failed", "code": "timeout"}, True), "the limit of the run")
    equal((second["status"], second["command_result"]["exit_code"]), ("success", 0), "the limit the model gave wins")


@scenario("cli", timeout=40)
def ask_refuses_a_speed_it_cannot_have(world):
    for words in (["--ultrafast"], ["--config", "ultrafast_mode=on"]):
        done = run(world, "ask", "--no-save", *words, "--", TASK)
        equal((done.returncode, done.stdout, done.stderr), (1, "", "vouy: ultrafast unavailable\n"), " ".join(words))
    world.script(Reply(text="fine"))
    equal(good(run(world, "ask", "--no-save", "--fast", "--", TASK)), "fine", "fast mode does no harm")
    lacks(world.provider.requests[0].tools, "subagent", "the tools of a run that is not saved")


@scenario("cli", timeout=40)
def sessions_that_are_open_now(world):
    session = open_session(world, "full-access")
    world.script(Reply(text="first"), Reply(text="second"))
    session.ask(TASK)
    good(run(world, "ask", "--", TASK))
    live = parsed(good(run(world, "sessions", "--live", "--json")))["sessions"]
    equal([entry["id"] for entry in live], [session.id], "only the open session")
    done = run(world, "ask", "--resume", session.id, "--", "Now the next part of that same work")
    equal((done.returncode, done.stdout), (1, ""), "an open session cannot be resumed")
    session.engine.close()
    equal(parsed(good(run(world, "sessions", "--live", "--json")))["sessions"], [], "none after it closed")


@scenario("cli", timeout=40)
def acp_refuses_bad_flags(world):
    found = []
    for words in (["acp", "--nope"], ["acp", "extra"], ["acp", "--model"], ["acp", "--permission-mode", "wild"]):
        done = run(world, *words)
        found.append((done.returncode, done.stdout, bool(done.stderr)))
    equal(found, [(2, "", True)] * 4, "the refusals")


@scenario("cli", timeout=40)
def acp_starts_with_the_mode_and_the_model_of_its_flags(world):
    engine = world.engine(arguments=("acp", "--permission-mode", "full-access", "--model", "other-model"))
    session = engine.new_session()
    world.script(Reply(calls=Call("shell", {"action": "run", "command": "touch made.txt"}, id="s1")), Reply(text="done"))
    session.ask(TASK)
    equal(world.provider.requests[0].body["model"], "other-model", "the model")
    expect((world.workspace / "made.txt").exists(), "the command ran without a question")


@scenario("cli", timeout=40)
def fork_takes_the_agents_along(world):
    session = open_session(world, "full-access")
    world.provider.when(is_child, lambda request: Reply(text="child answer"))
    delegate(world, session, message())
    session.engine.close()
    told = parsed(good(run(world, "session", "fork", session.id, "--json")))
    equal((told["copied_agents"], told["files_complete"]), (1, True), "the agents of the copy")
    contains(good(run(world, "session", told["fork_id"])), "BRIEF", "the copy shows the work of the agent")


@scenario("cli", timeout=40)
def signing_in_to_a_server(world):
    server = LoginServer()
    server.refresh[None] = ("a9", "r9")
    server.good.add("a9")
    (world.home / ".vouy/mcp.json").write_text(json.dumps({"mcpServers": {"web": {"type": "http", "url": server.url, "oauth": {"client_id": "c1"}}}}))
    process = subprocess.Popen(
        [*world.engine_command, "mcp", "login", "web"], env=world.environment, cwd=str(world.workspace),
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True,
    )
    lines = []
    reader = threading.Thread(target=lambda: lines.extend(iter(process.stdout.readline, "")), daemon=True)
    reader.start()
    try:
        address = world.eventually(lambda: next((line.strip() for line in lines if "/authorize?" in line), None), "the address to open", timeout=10)
        asked = {name: values[0] for name, values in parse_qs(urlsplit(address).query).items()}
        equal((asked["client_id"], asked["response_type"], asked["code_challenge_method"], asked["resource"]), ("c1", "code", "S256", server.url), "the address")
        plain = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        equal(plain.open(f"{asked['redirect_uri']}?code=k&state={asked['state']}", timeout=5).status, 200, "the page the browser ends on")
        equal(process.wait(timeout=10), 0, "the exit status")
        reader.join(5)
    finally:
        process.kill()
        server.close()
    contains("".join(lines), "Signed in to web", "the words at the end")
    equal(saved_login(world), [("a9", "r9")], "the saved login")


@scenario("cli", timeout=40)
def the_app_reads_why_a_turn_met_its_limit(world):
    place(world, {"a.txt": "one\n"})
    for name, notice, sent in (("VOUY_MAX_AGENT_STEPS", "Agent step limit reached; continue with a follow-up prompt if needed.", 1), ("VOUY_TURN_INPUT_LIMIT", "Estimated input limit reached. Reduce the context or adjust the limit in Agent & Runtime.", 0)):
        world.provider.requests.clear()
        engine = world.engine(environment={name: "1"})
        session = engine.new_session()
        world.provider.replies.clear()
        world.script(*[Reply(calls=Call("read_file", {"path": "a.txt"}, id=f"c{n}")) for n in range(sent)])
        equal((session.ask(TASK)["stopReason"], session.text().strip(), len(world.provider.requests)), ("max_turn_requests", notice, sent), name)
        session.engine.close()


@scenario("cli", timeout=40)
def ask_counts_its_agents_apart(world):
    place(world, {"a.txt": "one\n"})
    replies = iter([Reply(calls=Call("read_file", {"path": "a.txt"}, id="k1"), usage={"input": 11, "output": 3}), Reply(text="the words of the agent", usage={"input": 7, "output": 2})])
    world.provider.when(is_child, lambda request: next(replies))
    name, arguments = message("BRIEF: look  at a.txt\nnow")
    world.script(Reply(calls=Call(name, arguments, id="m1")), Reply(text="waiting"), Reply(text="all done"))
    done = run(world, "ask", "--full-access", "--json", "--", TASK)
    told = parsed(good(done))
    equal((told["output"], told["final_output"], told["steps"], [call["name"] for call in told["tool_calls"]]), ("waiting\n\nall done", "all done", 1, ["subagent"]), "only the work of the run itself")
    equal([(agent["name"], agent["usage"]) for agent in told["subagents"]], [("helper", {"input_tokens": 18, "output_tokens": 5})], "what the agent used")
    contains(done.stderr, "helper working · BRIEF: look at a.txt now\n", "the line of the message")


@scenario("cli", timeout=40)
def tides_serve_belongs_to_the_app(world):
    for words in (["--background"], ["--with-app"], []):
        done = run(world, "tides", "serve", *words)
        equal((done.returncode, done.stdout, done.stderr), (2, "", "vouy tides: serve and run start agent turns; run them with the Vouy app binary\n"), " ".join(words))


@scenario("cli", timeout=40)
def ask_keeps_to_the_listed_providers(world):
    routes = _routes.open_routes(world, "gateway", "anthropic/claude-opus-5.5", settings={"provider_order": ["vertex"], "provider_strict": True})
    for words, wanted in (
        ([], {"only": ["vertex"]}), (["--no-provider-strict"], {"order": ["vertex"]}),
        (["--provider-order", "bedrock,anthropic"], {"only": ["bedrock", "anthropic"]}), (["--provider-order", "bedrock", "--fast"], {"speed": "fast", "only": ["bedrock"]}),
    ):
        routes.requests.clear()
        routes.script(Reply(text="ok"))
        good(run(world, "ask", "--no-save", *words, "--", TASK))
        equal(routes.requests[0].body["providerOptions"], {"gateway": {"caching": "auto", **wanted}}, " ".join(words))


@scenario("cli", timeout=40)
def a_session_of_the_app_keeps_to_the_listed_providers(world):
    routes = _routes.open_routes(world, "gateway", "anthropic/claude-opus-5.5", settings={"provider_order": ["vertex"], "provider_strict": True})
    place(world, {"a.txt": "one\n"})
    routes.script(Reply(calls=Call("read_file", {"path": "a.txt"}, id="c1")), Reply(text="ok"))
    world.engine().new_session().ask(TASK)
    equal([request.body["providerOptions"]["gateway"].get("only") for request in routes.requests], [["vertex"]] * 2, "every request of the turn")
