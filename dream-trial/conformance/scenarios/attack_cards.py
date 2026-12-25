from lib import Call, Reply, contains, equal, scenario

from ._bench import TASK, open_session, place


def play(world, *steps, answers=None):
    session = open_session(world)
    session.set("mode", "ask" if answers else "full-access")
    if answers:
        session.engine.answers["session/request_permission"] = answers
    replies = [Reply(calls=[Call(name, arguments, id=f"c{i}-{j}") for j, (name, arguments) in enumerate(step)]) for i, step in enumerate(steps)]
    world.script(*replies, Reply(text="done"))
    session.ask(TASK, timeout=30)
    return session


def shell(command, **more):
    return ("shell", {"command": command, **more})


def text_of(update):
    return "".join(part["content"]["text"] for part in update.get("content") or [])


def statuses(session, call):
    return [u["status"] for u in session.updates() if u.get("toolCallId") == call and u.get("status")]


def last(session, call):
    return [u for u in session.updates("tool_call_update") if u["toolCallId"] == call][-1]


def running(session, call):
    return "".join(text_of(u) for u in session.updates("tool_call_update") if u["toolCallId"] == call and "status" not in u)


@scenario("tools", timeout=40)
def running_output_is_plain_text(world):
    link = "\\033]8;;http://x.test\\033\\\\docs\\033]8;;\\033\\\\"
    session = play(world, [shell(f"printf 'a\\033[31mred\\033[0m\\n'; sleep 0.3; printf '\\377\\376z\\n'; sleep 0.3; printf '\\303'; sleep 0.3; printf '\\251 {link}\\n'")])
    equal(running(session, "c0-0"), "ared\n\\xff\\xfez\né [docs](http://x.test)\n", "the output while the command runs")


@scenario("tools", timeout=40)
def long_output_is_marked_as_cut(world):
    place(world, {"long.txt": "".join(f"line {i}\n" for i in range(9000))})
    session = play(
        world,
        [shell("head -c 32768 long.txt")],
        [shell("head -c 32769 long.txt")],
        [shell("head -c 40000 long.txt; sleep 1; echo end", yield_time_ms=400)],
        [("shell", {"action": "interact", "session_id": "shell-3", "yield_time_ms": 3000})],
    )
    equal([last(session, f"c{i}-0")["command_result"]["truncated"] for i in (0, 1, 3)], [False, True, True], "the marks of the results")
    equal(text_of(last(session, "c3-0")), "end\n... output truncated ...", "the end of a long output")


@scenario("tools", timeout=40)
def reads_of_one_step_are_all_shown_first(world):
    place(world, {"a.txt": "one\n", "b.txt": "two\n"})
    session = play(world, [("read_file", {"path": "a.txt"}), ("read_file", {"path": "gone"}), ("grep_files", {"pattern": "one"}), shell("true"), ("read_file", {"path": "b.txt"})])
    shown = [(u["sessionUpdate"], u["toolCallId"]) for u in session.updates() if u["sessionUpdate"].startswith("tool_call")]
    equal(shown[:3], [("tool_call", f"c0-{i}") for i in range(3)], "the first cards")
    equal([call for kind, call in shown if kind == "tool_call"], [f"c0-{i}" for i in range(5)], "each card is shown once")
    equal([statuses(session, f"c0-{i}")[-1] for i in range(5)], ["completed", "failed", "completed", "completed", "completed"], "how the calls ended")


@scenario("tools", timeout=40)
def cards_name_tools_in_words(world):
    session = play(
        world,
        [("mcp_select_tool", {"name": "x"})],
        [("mcp_foo_bar_baz", {})],
        [("mcp__x__y", {})],
        [("read_tool_result", {})],
        [("toolbox", {"run": "nosuch", "arguments": {}})],
        [("toolbox", {"run": "mcp_a_getIssue", "arguments": {}})],
        [("toolbox", {"run": "mcp__x__y", "arguments": {}})],
    )
    titles = [u["title"] for u in session.updates("tool_call")]
    equal(titles, ["Select to tool", "an MCP tool", "mcp__x__y", "Reading saved output", "nosuch", "A to get issue", "an MCP tool"], "the titles")
    ends = [text_of(last(session, f"c{i}-0")) for i in (0, 1, 2, 4, 5, 6)]
    equal(ends, ["vouy can't find Select to tool.", "vouy can't find an MCP tool.", "vouy can't find an MCP tool.", "vouy has no tool named nosuch.", "vouy can't find A to get issue.", "vouy can't find an MCP tool."], "what the person reads")
    told = [m["content"] for m in world.provider.requests[-1].messages if m.get("role") == "tool"]
    contains(told[4], "No tool named nosuch is in the toolbox", "what the model reads")


@scenario("tools", timeout=40)
def an_edit_that_finds_nothing_was_running(world):
    place(world, {"a.txt": "one\n"})
    session = play(world, [("edit_file", {"path": "a.txt", "old_string": "zzz", "new_string": "2"})], [("edit_file", {"path": "gone", "old_string": "zzz", "new_string": "2"})])
    equal(statuses(session, "c0-0"), ["pending", "in_progress", "failed"], "an edit with a wrong text")
    equal(statuses(session, "c1-0"), ["pending", "failed"], "an edit of a missing file")


@scenario("tools", timeout=40)
def an_edit_that_finds_nothing_does_not_ask(world):
    place(world, {"a.txt": "one\n"})
    session = play(world, [("edit_file", {"path": "a.txt", "old_string": "zzz", "new_string": "2"})], answers={"outcome": {"outcome": "cancelled"}})
    equal(statuses(session, "c0-0"), ["pending", "failed"], "the card")
    equal(len(session.engine.requests), 0, "questions")


@scenario("tools", timeout=40)
def a_command_without_output_has_empty_content(world):
    session = play(world, [shell("true")])
    equal(last(session, "c0-0")["content"], [{"type": "content", "content": {"type": "text", "text": ""}}], "the content")


@scenario("tools", timeout=40)
def reads_after_a_stopped_command_end_once(world):
    session = open_session(world)
    session.set("mode", "full-access")
    world.script(Reply(calls=[Call("shell", {"command": "echo a; sleep 9"}, id="s"), Call("read_file", {"path": "a"}, id="r1"), Call("read_file", {"path": "b"}, id="r2")]))
    number = session.start(TASK)
    session.engine.until(lambda: running(session, "s"), "output")
    session.cancel()
    session.finish(number)
    equal((last(session, "s")["status"], text_of(last(session, "s"))), ("failed", "a\n"), "the stopped command")
    for call in ("r1", "r2"):
        equal(statuses(session, call), ["pending", "failed"], "a call that never ran")


@scenario("tools", timeout=40)
def reloaded_cards_say_the_same(world):
    session = play(world, [shell("true")], [("toolbox", {"run": "nosuch", "arguments": {}})], [("mcp_select_tool", {})], [("toolbox", {"open": "mcp_a_b"})], [("write_file", {"path": ".", "content": "x"})])
    live = [text_of(last(session, f"c{i}-0")) for i in range(5)]
    equal(live[1:3] + live[4:], ["vouy has no tool named nosuch.", "vouy can't find Select to tool.", "file mutation target resolution failed: invalid_path"], "the texts")
    titles = [u["title"] for u in session.updates("tool_call")]
    equal(titles[3], "Opening A to b", "the title of an opened tool")
    session.engine.close()
    again = world.engine().load_session(session.id)
    equal([text_of(last(again, f"c{i}-0")) for i in range(5)], live, "the texts after a reload")
    equal([u["title"] for u in again.updates("tool_call")], titles, "the titles after a reload")
    equal("content" in last(again, "c0-0"), True, "a command without output keeps its content")


@scenario("cli")
def wrong_words_get_a_hint(world):
    rows = [
        (["fork"], 1, "vouy requires an interactive terminal (TTY)."),
        (["mode"], 1, "vouy requires an interactive terminal (TTY)."),
        (["--resume", "zz"], 1, "vouy requires an interactive terminal (TTY)."),
        (["resume"], 2, "vouy: vouy resume was removed; use vouy --resume [last|<id>] or vouy session resume [last|<id>]"),
        (["team"], 2, "vouy: unknown command team (did you mean teams?)"),
        (["team", "x"], 2, "vouy: unknown command team (did you mean teams?)"),
        (["version"], 2, "vouy: unknown command version (did you mean --version?)"),
        (["-p", "hi"], 2, "vouy: -p isn't an vouy flag; to run one request and exit, use vouy ask \"hi\""),
        (["--print=hi"], 2, "vouy: --print isn't an vouy flag; to run one request and exit, use vouy ask \"hi\""),
        (["--print"], 2, "vouy: --print isn't an vouy flag; to run one request and exit, use vouy ask \"<prompt>\""),
        (["skills", "--json"], 2, "vouy: unknown flag --json"),
        (["fix", "the", "bug"], 2, "vouy: put the prompt in quotes: vouy \"fix the bug\""),
    ]
    for words, status, line in rows:
        ended = world.command(*words)
        equal((ended.returncode, ended.stdout, ended.stderr.split("\n")[0]), (status, "", line), " ".join(words))
