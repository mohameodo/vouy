import json

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from .hooks import command, install, settings
from ._bench import TASK, open_session, result_of, tool_results

NEXT = "Now go on with the next part of that same work"


def reload(world, session):
    session.engine.close()
    return world.engine().load_session(session.id)


def keep_going(world):
    settings(world)
    install(world, Stop=[(None, command(world, "more", {"decision": "block", "reason": "go on"}))])


@scenario("session", timeout=40)
def an_answer_before_a_live_message_is_shown_after_a_reload(world):
    session = open_session(world)
    world.script(Reply(text=["First answer that is long enough\n", "tail\n"], pace=0.6), Reply(text="Second answer"), Reply(text="ok"))
    turn = session.start(TASK)
    session.until_text("First")
    session.engine.start("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "Use blue"}], "_meta": {"vouy": {"steer": True}}})
    session.finish(turn)
    again = reload(world, session)
    equal(again.text(), session.text(), "the answers after a reload")
    again.ask(NEXT)
    sent = json.dumps(world.provider.requests[-1].messages)
    expect(sent.index("First answer") < sent.index("Use blue") < sent.index("Second answer"), "the model sees the same order")


@scenario("session", timeout=40)
def an_answer_that_was_cut_off_is_whole_after_a_reload(world):
    session = open_session(world)
    world.script(Reply(text="Part one ", finish="length"), Reply(text="part two"))
    session.ask(TASK)
    equal(reload(world, session).text(), "Part one part two", "the answer after a reload")


@scenario("hooks", timeout=40)
def a_stop_after_a_stop_hook_keeps_the_answers(world):
    keep_going(world)
    session = open_session(world)
    world.script(Reply(text="Answer 0. "), Reply(text="half of a longer answer\n", hang=True))
    turn = session.start(TASK)
    session.until_text("half of")
    session.cancel()
    equal(session.finish(turn)["stopReason"], "cancelled", "the turn ends")
    equal(reload(world, session).text(), "Answer 0. half of a longer answer\nCancelled", "the answers after a reload")


@scenario("hooks", timeout=40)
def an_answer_is_kept_when_the_person_stops_a_slow_stop_hook(world):
    settings(world)
    script = world.folder / "slow.sh"
    script.write_text("#!/bin/sh\ntouch \"$(dirname \"$0\")/began\"\nexec sleep 20\n")
    script.chmod(0o755)
    install(world, Stop=[(None, {"type": "command", "command": f"sh '{script}'"})])
    session = open_session(world)
    world.script(Reply(text="The whole answer."), Reply(text="ok"))
    turn = session.start(TASK)
    session.engine.until(lambda: (world.folder / "began").exists(), "the hook")
    session.cancel()
    session.finish(turn)
    contains(reload(world, session).text(), "The whole answer.", "the answer after a reload")


@scenario("session", timeout=40)
def a_refused_load_leaves_the_open_session_alone(world):
    session = open_session(world)
    world.script(Reply(text="one"), Reply(text="two"))
    session.ask(TASK)
    for wrong in ({"cwd": "relative"}, {"mcpServers": 5}, {"sessionId": "unknown12345"}):
        given = {"sessionId": session.id, "cwd": str(world.workspace), "mcpServers": [], **wrong}
        expect("error" in session.engine.call("session/load", given), "the load is refused", wrong)
    equal(session.ask(NEXT)["stopReason"], "end_turn", "the session goes on")


@scenario("session", timeout=40)
def the_open_session_moves_to_another_folder(world):
    session = open_session(world)
    world.script(Reply(text="one"), Reply(calls=Call("shell", {"command": "pwd"}, id="p")), Reply(text="ok"))
    session.ask(TASK)
    other = world.folder / "other place"
    other.mkdir()
    session.engine.load_session(session.id, cwd=str(other))
    session.set("mode", "full-access")
    session.ask(NEXT)
    contains(result_of(world, "p"), str(other), "the folder of a command")
    session.engine.close()
    equal(world.engine().load_session(session.id).id, session.id, "nobody holds the session after the engine ends")


@scenario("subagents", timeout=40)
def helpers_work_after_the_open_session_is_loaded_again(world):
    session = open_session(world)

    def reply(request):
        if "CHILD JOB" in request.user_text() and "parent" not in request.user_text():
            return Reply(text="child result")
        return Reply(text="ok") if tool_results(request.messages) else Reply(calls=Call("subagent", {"action": "message", "agent": "kid", "message": "CHILD JOB"}, id="k"))

    world.provider.when(lambda request: "parent" not in request.user_text() and "CHILD JOB" not in request.user_text(), lambda request: Reply(text="hello"))
    world.provider.when(lambda request: True, reply)
    session.ask("Say something about this folder please")
    session.engine.load_session(session.id)
    equal(session.ask("parent: use a helper", timeout=30)["stopReason"], "end_turn", "the turn ends")
    contains(json.dumps(world.provider.requests[-1].messages), "child result", "the report of the helper")


@scenario("cli", timeout=40)
def permissions_in_a_chat_shows_mode_and_rules(world):
    world.configure(settings={"permission": {"edit": {"src/*": "allow"}, "open_url": "ask"}})
    session = open_session(world, "ask")
    session.ask("/permissions")
    said = session.text()
    contains(said, "[permissions] mode=ask\n[permissions] configured rules:\n - allow edit -> src/*\n - ask open_url -> *\n[permissions] session grants: (none)", "the answer")
    lacks(said, "not in this engine", "the answer")


@scenario("core", timeout=40)
def malformed_messages_get_clear_errors(world):
    engine = world.engine()

    def told(line):
        before = len(engine.received)
        engine.send_bytes(line.encode() + b"\n")
        engine.until(lambda: len(engine.received) > before, f"an answer to {line!r}")
        error = engine.received[-1].get("error", {})
        return error.get("code"), error.get("message")

    def ask(method, params):
        return told(f'{{"jsonrpc":"2.0","id":77,"method":"{method}"{params}}}')

    for params in (',"params":{"cwd":5}', ',"params":{"cwd":"rel"}', ',"params":{"cursor":"zz"}', ',"params":{"cursor":"12:"}', ',"params":[]', ',"params":5'):
        equal(ask("session/list", params), (-32602, "Invalid params"), f"session/list with {params}")
    equal(ask("session/new", ""), (-32602, "Missing params"), "session/new without params")
    for line in ("{bad", "   ", '{"jsonrpc":"2.0","id":7,"method":"session/list","params":{},"params":{}}', '{"jsonrpc":"2.0","id":7,"method":"session/list","params":{"cwd":"/a","cwd":"/b"}}'):
        equal(told(line), (-32700, "Parse error"), line)
    for line in ("[]", "5", '{"jsonrpc":"2.0","id":7}'):
        equal(told(line), (-32600, "Parse error"), line)
    expect("sessions" in engine.ok("session/list", {}), "the engine goes on")


@scenario("cli", timeout=40)
def odd_settings_are_saved_or_kept(world):
    path = world.home / ".vouy" / "settings.json"
    path.write_text('{"x":' + "[" * 300 + "]" * 300 + "}\n")
    path.chmod(0o600)
    equal(world.command("config", "set", "session_titles", "false").returncode, 0, "a deep value is no trouble")
    equal(json.loads(path.read_text())["session_titles"], False, "the setting is saved")
    broken = b'{"effort":"high","x":"\xff\xfe"}\n'
    path.write_bytes(broken)
    expect(world.command("config", "set", "session_titles", "true").returncode != 0, "a broken file is refused")
    equal(path.read_bytes(), broken, "the file is left alone")
    copies = [entry.read_bytes() for entry in (path.parent / "backups").iterdir() if ".corrupt." in entry.name]
    equal(copies, [broken], "a copy is kept")


@scenario("session", timeout=40, interop=True)
def interop_answers_before_a_stop_hook_change_hands(world):
    keep_going(world)
    for first in (False, True):
        session = open_session(world) if not first else None
        engine = session.engine if session else world.engine(other=True)
        session = session or engine.new_session()
        world.script(*[Reply(text=f"Answer {number}. ") for number in range(4)])
        session.ask(TASK)
        engine.close()
        again = world.engine(other=not first).load_session(session.id)
        equal(again.text(), "Answer 0. Answer 1. Answer 2. Answer 3. ", "the answers in the other engine")
