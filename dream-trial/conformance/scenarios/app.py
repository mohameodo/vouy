import json

from lib import Call, Reply, equal, scenario

TASK = "Please write a long page about the names in this folder"
FOLLOW = "Now go on with the next part of that same work"


@scenario("app")
def a_stopped_prompt_keeps_the_title(world):
    world.script(Reply(text="The first page."), Reply(text=["One ", "two "], hang=True))
    session = world.session()
    session.ask(TASK)
    before = session.updates("session_info_update")[-1]["title"]
    number = session.start(FOLLOW)
    session.until_text("two")
    session.cancel()
    equal(session.finish(number, 5)["stopReason"], "cancelled", "the stop reason")
    titles = [u["title"] for u in session.updates("session_info_update") if "title" in u]
    equal(titles, [before, before], "the title that the app shows")


def stop_a_command(world, command, ready):
    world.script(Reply(calls=[Call("shell", {"action": "run", "command": command}, id="s1")], usage={"input": 9, "output": 2}))
    session = world.session()
    session.set("mode", "full-access")
    number = session.start(TASK)
    session.engine.until(lambda: ready(session), "the command to run")
    session.cancel()
    equal(session.finish(number, 8)["stopReason"], "cancelled", "the stop reason")
    return session.updates("tool_call_update")[-1]


@scenario("app")
def a_stopped_command_keeps_its_output(world):
    last = stop_a_command(world, "echo one; echo two; sleep 30", lambda s: "two" in json.dumps(s.updates("tool_call_update")))
    equal((last["toolCallId"], last["status"]), ("s1", "failed"), "the end of the call")
    equal(last["content"], [{"type": "content", "content": {"type": "text", "text": "one\ntwo\n"}}], "the output that the app keeps")


@scenario("app")
def a_stopped_command_without_output(world):
    last = stop_a_command(world, "sleep 30", lambda s: any(u.get("status") == "in_progress" for u in s.updates("tool_call_update")))
    equal((last["status"], last["content"]), ("failed", [{"type": "content", "content": {"type": "text", "text": ""}}]), "the end of the call")


@scenario("app")
def a_stopped_command_with_much_output(world):
    last = stop_a_command(world, "seq 1 3000; sleep 30", lambda s: "3000" in json.dumps(s.updates("tool_call_update")))
    text = last["content"][0]["content"]["text"]
    whole = "".join(f"{n}\n" for n in range(1, 3001))
    head, mark = text[:4000], text[4000:]
    equal((head, mark), (whole[:4000], "\n... output truncated ..."), "the output that the app keeps")
