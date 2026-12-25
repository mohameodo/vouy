import json
import threading

from lib import Call, Reply, contains, equal, expect, scenario

from ._bench import TASK, asked, open_session, permission
from .subagents import agent, is_child, message, reports


def put_agent(world, name, mode):
    folder = world.home / ".vouy" / "agents" / name
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "profile.json").write_text(json.dumps({"description": "Works", "permission_mode": mode}))


def switch_while_a_child_works(world, before, after, **fields):
    started, held = threading.Event(), threading.Event()

    def first(request):
        started.set()
        held.wait(10)
        return Reply(calls=Call("shell", {"command": "touch made.txt"}, id="c1"))

    steps = iter([first, lambda request: Reply(text="made it")])
    world.provider.when(is_child, lambda request: next(steps)(request))
    session = open_session(world, before)
    session.engine.answers["session/request_permission"] = permission("allow_once")
    world.script(Reply(calls=Call(*message(**fields), id="a")), Reply(calls=Call(*agent("wait"), id="b")), *[Reply(text="done")] * 3)
    turn = session.start(TASK)
    expect(started.wait(15), "the child starts")
    if after:
        session.set("mode", after)
    held.set()
    equal(session.finish(turn, timeout=30)["stopReason"], "end_turn", "the turn ends")
    world.eventually(lambda: (world.workspace / "made.txt").exists(), "the command of the child")
    return [question["toolCall"]["title"] for question in asked(session.engine)]


@scenario("leftovers", timeout=40)
def a_working_child_hears_that_the_person_wants_to_be_asked(world):
    equal(switch_while_a_child_works(world, "full-access", "ask"), ["shell.run touch made.txt"], "the questions")


@scenario("leftovers", timeout=40)
def a_working_child_hears_that_no_questions_are_needed(world):
    equal(switch_while_a_child_works(world, "ask", "full-access"), [], "the questions")


@scenario("leftovers", timeout=40)
def the_mode_of_an_agent_file_never_goes_above_the_chat(world):
    put_agent(world, "eager", "full-access")
    equal(switch_while_a_child_works(world, "ask", None, profile="eager"), ["shell.run touch made.txt"], "the questions")


@scenario("leftovers", timeout=40)
def a_new_chat_can_be_loaded_before_its_first_prompt(world):
    session = open_session(world)
    session.engine.load_session(session.id)
    session.engine.resume_session(session.id)
    world.script(Reply(text="hello there"))
    equal(session.ask(TASK)["stopReason"], "end_turn", "the chat goes on")
    contains(session.text(), "hello there", "the answer")


@scenario("leftovers", timeout=40)
def late_output_stays_on_the_card_of_its_command(world):
    session = open_session(world)
    world.script(
        Reply(calls=Call("shell", {"command": "echo one; sleep 2; echo two; sleep 1; echo three", "yield_time_ms": 1000}, id="first")),
        lambda request: Reply(calls=Call("shell", {"action": "interact", "session_id": running(request), "yield_time_ms": 5000}, id="later")),
        Reply(text="done"),
    )
    session.ask(TASK, timeout=30)
    where = {}
    for update in session.updates("tool_call_update"):
        text = json.dumps(update)
        for word in ("two", "three"):
            if word in text and update.get("status") is None:
                where.setdefault(word, update["toolCallId"])
    equal(where, {"two": "first", "three": "first"}, "the card of the late output")


def running(request):
    last = [m for m in request.messages if m.get("role") == "tool"][-1]["content"]
    text = last if isinstance(last, str) else last[0]["text"]
    return json.loads(text)["session_id"]


def report_after(world, leave):
    started = threading.Event()

    def slow(request):
        started.set()
        return Reply(text="half of a report", hang=True)

    world.provider.when(is_child, slow)
    session = open_session(world, "full-access")
    world.script(Reply(calls=Call(*message(), id="a")), Reply(calls=Call(*agent("wait"), id="b")))
    session.start(TASK)
    expect(started.wait(15), "the child starts")
    leave(session)
    world.script(*[Reply(text="fine")] * 4)
    world.engine().load_session(session.id).ask("Please go on with it now")
    return reports(world)[-1]


@scenario("leftovers", timeout=40)
def work_cut_by_closing_the_app_is_told_as_interrupted(world):
    report = report_after(world, lambda session: session.engine.close())
    equal(report["outcome"], "interrupted", "how the work ended")
    contains(report["output"], "vouy stopped before it finished.", "why")


@scenario("leftovers", timeout=40)
def the_log_names_the_saved_output_of_a_command(world):
    session = open_session(world)
    world.script(Reply(calls=[Call("shell", {"command": "echo kept words"}, id="s"), Call("read_file", {"path": "none"}, id="r")]), Reply(text="done"))
    session.ask(TASK)
    saved = {r["data"]["call_id"]: r["data"] for r in world.records(session.id) if r.get("type") == "tool_result"}
    handle = saved["s"]["command_replay_ref"]
    expect(handle and handle.startswith("vouy-command-replay-"), "the handle of the output", handle)
    blob = world.log_path(session.id).parent / "blobs" / handle.rsplit("-", 1)[1].removesuffix(".bin")
    equal(saved["s"]["command_replay_bytes"], blob.stat().st_size, "the size of the output")
    equal((saved["r"]["command_replay_ref"], saved["r"]["command_replay_bytes"]), (None, None), "a call without a command")


@scenario("leftovers", timeout=40)
def the_question_about_typing_into_a_command(world):
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = permission("allow_once")
    world.script(
        Reply(calls=Call("shell", {"command": "read x; echo got $x", "tty": True, "yield_time_ms": 300}, id="first")),
        lambda request: Reply(calls=Call("shell", {"action": "interact", "session_id": running(request), "chars": "hey\r"}, id="look")),
        lambda request: Reply(calls=Call("shell", {"action": "stop", "session_id": "none"}, id="end")),
        Reply(text="done"),
    )
    session.ask(TASK, timeout=30)
    equal([q["toolCall"]["title"] for q in asked(session.engine)], ["shell.run read x; echo got $x", "shell interact", "shell stop"], "the questions")


@scenario("leftovers", timeout=40)
def a_message_that_a_stop_left_behind_is_answered_as_dropped(world):
    session = open_session(world)
    world.script(Reply(text="working on it", hang=True))
    turn = session.start(TASK)
    session.until_text("working")
    late = session.engine.start("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "Also fix the beta part"}], "_meta": {"vouy": {"steer": True}}})
    world.eventually(lambda: b"input_accepted" in world.log_path(session.id).read_bytes(), "the engine saves the message")
    session.cancel()
    equal(session.finish(turn)["stopReason"], "cancelled", "the turn is cancelled")
    equal(session.engine.response(late).get("result"), {"stopReason": "cancelled", "_meta": {"vouy": {"steering": "dropped"}}}, "the answer to the message")


@scenario("leftovers", timeout=40)
def a_search_of_the_web_that_is_not_there_says_so(world):
    session = open_session(world, "full-access")
    world.script(Reply(calls=Call("web_search", {"query": "pears"}, id="w")), Reply(text="done"))
    session.ask(TASK)
    said = [m["content"] for m in world.provider.requests[-1].messages if m.get("role") == "tool"][-1]
    contains(json.dumps(said), "web_search is unavailable: no local runtime with a configured Gateway transport policy is installed", "what the model hears")
