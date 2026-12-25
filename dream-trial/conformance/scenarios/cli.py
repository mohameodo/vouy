import base64
import json
import re
import subprocess

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import TASK, open_session, parsed, place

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
