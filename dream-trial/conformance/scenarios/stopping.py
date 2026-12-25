import re

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import TASK, open_session, result_of, tool_results
from .attack_parity import NEXT, reload, seen_output

RUNNING = Call("shell", {"command": "echo started-ok; sleep 20"}, id="s")


def after_first_output(world, *before, text="Go on. "):
    session = open_session(world)
    world.script(Reply(text=text, calls=[*before, RUNNING]))
    turn = session.start(TASK)
    seen_output(session, "started-ok\\n")
    return session, turn


@scenario("session", timeout=40)
def closing_after_a_finished_write_shows_the_text_once(world):
    session, _ = after_first_output(world, Call("write_file", {"path": "made.txt", "content": "q\n"}, id="w"))
    again = reload(world, session)
    equal(again.text().count("Go on."), 1, "how often the text of the step is shown")
    equal([t["toolCallId"] for t in again.tools()], ["w", "s"], "the calls after a reload")
    world.script(Reply(text="done"))
    again.ask(NEXT)
    contains(result_of(world, "s"), "vouy stopped while this tool was running", "what the model hears of the open call")


@scenario("session", timeout=40)
def closing_during_an_answer_does_not_say_that_the_user_stopped(world):
    session = open_session(world)
    world.script(Reply(text=["Half an ", "answer ", "more ", "words"], pace=1.5))
    session.start(TASK)
    session.engine.until(lambda: "Half an " in session.text(), "the start of the answer")
    again = reload(world, session)
    lacks(again.text(), "Cancelled", "nobody stopped the turn")
    contains(again.text(), "vouy stopped before this turn finished", "why the turn has no end")


@scenario("tools", timeout=40)
def the_model_reads_the_output_of_a_stopped_command(world):
    session, turn = after_first_output(world)
    session.cancel()
    session.finish(turn)
    again = reload(world, session)
    world.script(Reply(text="done"))
    again.ask(NEXT)
    handle = re.search(r"<command_output_handle>(.+?)</command_output_handle>", result_of(world, "s"))
    expect(handle, "the handle is still there after a reload")
    world.script(Reply(calls=Call("read_tool_result", {"handle": handle[1]}, id="r")), Reply(text="done"))
    again.ask(NEXT)
    contains(tool_results(world.provider.requests[-1].messages).get("r", ""), "started-ok", "the saved output")


@scenario("tools", timeout=40)
def a_call_that_never_started_is_shown_as_cancelled(world):
    session = open_session(world)
    world.script(Reply(calls=[RUNNING, Call("shell", {"command": "touch late.txt"}, id="z")]))
    turn = session.start(TASK)
    seen_output(session, "started-ok\\n")
    session.cancel()
    session.finish(turn)
    late = [t for t in session.tools() if t["toolCallId"] == "z"]
    equal([(t["status"], t["content"][0]["content"]["text"]) for t in late], [("failed", "Cancelled")], "the second call")
    expect(not (world.workspace / "late.txt").exists(), "the second call must not run")


def handed_over(world, first, close):
    session = world.engine(other=first).new_session()
    session.set("mode", "full-access")
    world.script(Reply(text="Go on. ", calls=[Call("write_file", {"path": "made.txt", "content": "q\n"}, id="w"), RUNNING]))
    turn = session.start(TASK)
    seen_output(session, "started-ok\\n")
    if not close:
        session.cancel()
        session.finish(turn)
    session.engine.close()
    again = world.engine(other=not first).load_session(session.id)
    contains(again.text(), "vouy stopped before this turn finished" if close else "Cancelled", "how the turn ended")
    world.script(Reply(text="done"))
    again.ask(NEXT)
    contains(result_of(world, "s"), "vouy stopped while" if close else "<command_output_handle>", "what the model hears of the open call")


@scenario("session", timeout=40, interop=True)
def interop_a_stopped_command_from_the_first_engine(world):
    handed_over(world, False, False)


@scenario("session", timeout=40, interop=True)
def interop_a_stopped_command_from_the_other_engine(world):
    handed_over(world, True, False)


@scenario("session", timeout=40, interop=True)
def interop_a_closed_app_from_the_first_engine(world):
    handed_over(world, False, True)


@scenario("session", timeout=40, interop=True)
def interop_a_closed_app_from_the_other_engine(world):
    handed_over(world, True, True)
