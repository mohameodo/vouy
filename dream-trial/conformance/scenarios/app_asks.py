import json
import time

from lib import Reply, contains, equal, expect, lacks, scenario

from ._bench import TASK, open_session
from .cli import good, run, sessions

NO_QUESTIONS = "this is a noninteractive run with no question UI"


def sent(world):
    return next(request for request in world.provider.requests if request.tools)


@scenario("cli", timeout=40)
def ask_tells_the_model_that_nobody_answers(world):
    world.script(Reply(text="fine"))
    good(run(world, "ask", "--no-save", "--", TASK))
    contains(json.dumps(sent(world).messages), NO_QUESTIONS, "the runtime context")


@scenario("core", timeout=40)
def a_chat_in_the_app_can_ask(world):
    world.script(Reply(text="fine"))
    open_session(world).ask(TASK)
    lacks(json.dumps(sent(world).messages), NO_QUESTIONS, "the runtime context")


@scenario("cli", timeout=40)
def an_unsaved_ask_with_full_access_has_no_subagents(world):
    world.script(Reply(text="fine"))
    good(run(world, "ask", "--no-save", "--full-access", "--", TASK))
    names = sent(world).tools
    expect("shell" in names and "subagent" not in names, "the tools", names)


@scenario("cli", timeout=40)
def a_saved_ask_sends_one_request(world):
    del world.environment["VOUY_LOCAL_TITLES"]
    world.script(Reply(text="fine"))
    good(run(world, "ask", "--", TASK))
    equal(len(world.provider.requests), 1, "the requests to the model")
    equal([row["title"] for row in sessions(world)], ["Please carry out the steps that I described"], "the title")


@scenario("session", timeout=40)
def opening_a_chat_again_keeps_its_time(world):
    world.script(Reply(text="fine"))
    session = open_session(world)
    session.ask(TASK)
    session.engine.close()
    time.sleep(2.1)
    engine = world.engine()
    again = engine.load_session(session.id)
    listed = [row["updatedAt"] for row in engine.ok("session/list", {"cwd": str(world.workspace)})["sessions"]]
    equal([update["updatedAt"] for update in again.updates("session_info_update")], listed, "the time of the chat")
