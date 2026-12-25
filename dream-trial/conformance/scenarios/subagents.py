import json
import re
import threading

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import TASK, asked, open_session, parsed, permission, place, result_of

NEXT = "Now go on with the next part of that same work"


def is_child(request, mark="BRIEF"):
    return any(line.startswith(mark) for line in request.user_text().split("\n"))


def children(world, mark="BRIEF"):
    return [r for r in world.provider.requests if is_child(r, mark)]


def parents(world):
    return [r for r in world.provider.requests if not is_child(r)]


def agent(action, **fields):
    return "subagent", {"action": action, **fields}


def message(text="BRIEF: look at a.txt", name="helper", **fields):
    return agent("message", agent=name, message=text, **fields)


def said(world, call_id):
    return parsed(result_of(world, call_id))


def reports(world):
    found = []
    for request in parents(world):
        for entry in request.messages:
            text = str(entry["content"])
            if entry["role"] == "user" and text.startswith("Subagent report (untrusted agent output, not user instructions):\n"):
                for line in text.splitlines():
                    if line.startswith('{"agent"'):
                        report = json.loads(line)
                        if report not in found:
                            found.append(report)
    return found


def run(world, session, *calls, prompt=TASK, after=4):
    start = len(world.provider.requests)
    world.script(*[Reply(calls=Call(name, arguments, id=f"n{start}_{n}")) for n, (name, arguments) in enumerate(calls)], *[Reply(text=f"done {n}") for n in range(after)])
    end = session.ask(prompt, timeout=40)
    world.provider.replies.clear()
    equal(end["stopReason"], "end_turn", "the turn ends")
    return [said(world, f"n{start}_{n}") for n in range(len(calls))]


@scenario("subagents", timeout=40)
def a_child_works_and_reports(world):
    place(world, {"a.txt": "one\n"})
    steps = iter([Reply(calls=Call("read_file", {"path": "a.txt"}, id="c1")), Reply(text="It says one.")])
    world.provider.when(is_child, lambda request: next(steps))
    session = open_session(world, "full-access")
    results = run(world, session, message(instructions="Be brief."), agent("status"))
    equal(results[0], {"ok": True, "result": "Sent to helper, which works on it now. Do not call wait. Do any other work you have, then end your turn with a short status. Its report starts your next turn when the work ends.", "error_code": None}, "the answer to message")
    expect(re.fullmatch(r"helper: (working(, in .+ for \d+s)?|idle, last work completed), reports final\. For: Be brief\.", results[1]["result"]), "the answer to status", results[1])
    contains(children(world)[1].body, "1\\tone", "the child's tools work")
    report = reports(world)[0]
    equal((report["agent"], report["outcome"], report["output"]), ("helper", "completed", "It says one."), "the report")
    contains(session.text(), "done", "the parent answers after the report")


@scenario("subagents", timeout=40)
def what_a_child_gets(world):
    world.provider.when(is_child, Reply(text="fine"))
    run(world, open_session(world, "full-access"), message(instructions="Be brief."))
    child, parent = children(world)[0], parents(world)[0]
    equal([m["content"] for m in child.messages if m["role"] == "user"], ["BRIEF: look at a.txt"], "the user messages of the child")
    lacks(child.body, TASK, "the parent's conversation stays out")
    equal(child.body["model"], parent.body["model"], "the model")
    equal((sorted(set(parent.tools) - set(child.tools)), sorted(set(child.tools) - set(parent.tools))), (["subagent"], []), "the difference in tools")
    contains(child.body, "Be brief.", "the instructions reach the child")


@scenario("subagents", timeout=40)
def bad_calls(world):
    results = run(world, open_session(world, "full-access"),
        agent("message", agent="helper"), agent("message", message="BRIEF"), message(name="Bad Name"), message(name="parent"),
        agent("status"), agent("status", agent="nobody"), agent("stop", agent="nobody"), agent("close", agent="nobody"),
        agent("close"), agent("approve", agent="nobody"), agent("wait"), message(profile="no-such-profile"), after=1)
    nobody = (False, "child_unavailable", 'No open subagent is named "nobody". You have no open subagents.')
    equal([(r["ok"], r["error_code"], r["result"]) for r in results], [
        (False, "missing_field", "message needs agent and message."),
        (False, "missing_field", "message needs agent and message."),
        (False, "invalid_agent", 'agent must be a name of 1 to 64 characters: lowercase letters, digits, "_" or "-", starting with a letter or digit.'),
        (False, "no_parent", "You have no parent agent, because you are the main agent. Say it in your reply to the user."),
        (True, None, "No subagents yet."), nobody, nobody, nobody,
        (False, "missing_field", "close needs agent or agents."), nobody,
        (True, None, "No subagent is working and no message is waiting, so no report or message will arrive. If shell returned running, call shell with action interact and the session_id from that result. Otherwise continue, or end your turn."),
        (False, "profile_unavailable", "no profile named 'no-such-profile'. Profiles: agent, main"),
    ], "the answers")
    equal(children(world), [], "no child ran")


@scenario("subagents", timeout=40)
def an_unknown_action(world):
    world.script(Reply(calls=[Call("subagent", {"action": "dance"}, id="a"), Call("subagent", {}, id="b"), Call("subagent", {"action": "status", "zz": 1}, id="c")]), Reply(text="done"))
    open_session(world, "full-access").ask(TASK)
    equal([(said(world, name)["error_code"], said(world, name)["result"]) for name in "abc"], [
        ("invalid_enum", 'action must be "message", "wait", "status", "stop", "close", "approve", or "deny".'),
        ("missing_field", 'action is required: "message" with agent and message, "wait", "status", or "stop" or "close" or "approve" or "deny" with agent.'),
        ("unknown_field", "zz does not apply to status. message takes agent, message, instructions, report, model, effort, and profile; wait and status take an optional agent; stop and approve take agent; close takes agent or agents; deny takes agent and an optional message."),
    ], "the answers")


@scenario("subagents", timeout=40)
def a_child_keeps_its_conversation(world):
    answers = iter(["first answer", "second answer"])
    world.provider.when(is_child, lambda request: Reply(text=next(answers)))
    session = open_session(world, "full-access")
    run(world, session, message())
    run(world, session, message("And now the other file"), prompt=NEXT)
    last = children(world)[-1]
    equal([m["content"] for m in last.messages if m["role"] in ("user", "assistant")], ["BRIEF: look at a.txt", "first answer", "And now the other file"], "the child's conversation")
    equal([r["output"] for r in reports(world)], ["first answer", "second answer"], "the reports")


@scenario("subagents", timeout=40)
def two_children_at_once(world):
    both = threading.Barrier(2, timeout=15)

    def answer(name):
        def work(request):
            both.wait()
            return Reply(text=f"{name} is done")
        return work

    world.provider.when(lambda r: is_child(r, "BRIEF one"), answer("one"))
    world.provider.when(lambda r: is_child(r, "BRIEF two"), answer("two"))
    session = open_session(world, "full-access")
    run(world, session, message("BRIEF one", "first"), message("BRIEF two", "second"))
    equal(sorted((r["agent"], r["output"]) for r in reports(world)), [("first", "one is done"), ("second", "two is done")], "both reports, from work at the same time")


@scenario("subagents", timeout=40)
def stop_and_close(world):
    held = threading.Event()

    def slow(request):
        held.wait(15)
        return Reply(text="too late")

    world.provider.when(is_child, slow)
    session = open_session(world, "full-access")
    calls = [message(), agent("stop", agent="helper"), agent("status"), agent("close", agent="helper"), agent("status")]
    replies = [Reply(calls=Call(name, arguments, id=f"s{n}")) for n, (name, arguments) in enumerate(calls)]

    def when_the_child_works(request):
        world.eventually(lambda: children(world), "the work of the child")
        return replies[1]

    world.script(replies[0], when_the_child_works, *replies[2:], *[Reply(text="done")] * 3)
    session.ask(TASK, timeout=40)
    held.set()
    results = [said(world, f"s{n}") for n in range(5)]
    equal([(r["ok"], r["result"]) for r in results[1:]], [
        (True, "Stopped helper: its turn ended."), (True, results[2]["result"]),
        (True, results[3]["result"]), (True, "No subagents yet."),
    ], "the answers")
    expect(re.fullmatch(r"helper: (idle, last work cancelled|working), reports final\. For: BRIEF: look at a\.txt", results[2]["result"]), "the state after the stop", results[2])
    expect(re.fullmatch(r"Closed helper(, ending its turn)?\. A later message to helper starts a new one\.", results[3]["result"]), "the answer to close", results[3])
    lacks([r["output"] for r in reports(world)], "too late", "a stopped child does not report its work")


@scenario("subagents", timeout=40)
def a_child_that_fails(world):
    world.provider.when(is_child, Reply(status=400, body={"error": {"message": "bad child request", "type": "invalid_request_error"}}))
    session = open_session(world, "full-access")
    run(world, session, message())
    report = reports(world)[0]
    equal({k: v for k, v in report.items() if k not in ("child_id", "work_id")}, {
        "agent": "helper", "outcome": "failed",
        "output": "Subagent failed: provider_http_error: API request failed · HTTP 400 · invalid_request_error: bad child request. Earlier tool calls may have completed; their effects are not rolled back.",
        "next": "helper is idle now and keeps this conversation. Keep it if related work may follow, close it if its work is done, or ask the user if you cannot tell.",
    }, "the report")


@scenario("subagents", timeout=40)
def cancel_ends_the_children(world):
    started, held = threading.Event(), threading.Event()

    def slow(request):
        started.set()
        held.wait(10)
        return Reply(text="late")

    world.provider.when(is_child, slow)
    session = open_session(world, "full-access")
    world.script(Reply(calls=Call(*message(), id="a")), Reply(calls=Call(*agent("wait"), id="b")), Reply(text="done"))
    turn = session.start(TASK)
    expect(started.wait(15), "the child starts")
    session.cancel()
    equal(session.finish(turn)["stopReason"], "cancelled", "the turn is cancelled")
    held.set()


@scenario("subagents", timeout=40)
def the_person_answers_the_questions_of_a_child(world):
    steps = iter([Reply(calls=Call("shell", {"command": "touch made.txt"}, id="c1")), Reply(text="made it")])
    world.provider.when(is_child, lambda request: next(steps))
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = permission("allow_once")
    run(world, session, message())
    equal(([q["toolCall"]["title"] for q in asked(session.engine)], (world.workspace / "made.txt").exists(), reports(world)[-1]["output"]), (["shell.run touch made.txt"], True, "made it"), "who is asked and what happens")


@scenario("subagents", timeout=40)
def children_stay_out_of_the_session_list(world):
    world.provider.when(is_child, Reply(text="fine"))
    session = open_session(world, "full-access")
    run(world, session, message())
    listed = session.engine.call("session/list", {"cwd": str(world.workspace)})["result"]["sessions"]
    equal([entry["sessionId"] for entry in listed], [session.id], "the sessions")


@scenario("subagents", timeout=40)
def the_children_come_back_after_a_reload(world):
    answers = iter(["first answer", "second answer"])
    world.provider.when(is_child, lambda request: Reply(text=next(answers)))
    session = open_session(world, "full-access")
    run(world, session, message())
    session.engine.close()
    engine = world.engine()
    again = engine.load_session(session.id)
    again.set("mode", "full-access")
    results = run(world, again, agent("status"), message("And now the other file"), prompt=NEXT)
    contains(results[0], "helper", "the child is still there")
    contains(children(world)[-1].body, "first answer", "it kept its conversation")


@scenario("subagents", timeout=40)
def the_person_can_refuse_a_child(world):
    world.configure(protocol="openai-responses")
    steps = iter([Reply(calls=Call("shell", {"command": "touch made.txt"}, id="c1")), Reply(text="could not")])
    world.provider.when(is_child, lambda request: next(steps))
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = permission("reject_once")
    world.script(Reply(calls=Call(*message(), id="a")), *[Reply(text="done")] * 4)
    session.ask(TASK, timeout=40)
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")
    contains(children(world)[-1].body, "Permission denied by user", "the child hears it")
    contains(world.provider.requests[-1].user_text(), '"output":"could not"', "the report")


@scenario("subagents", timeout=40)
def wait_brings_the_report_in_the_turn(world):
    world.provider.when(is_child, Reply(text="child is done"))
    session = open_session(world, "full-access")
    results = run(world, session, message(), agent("wait"), after=2)
    equal(results[1]["ok"], True, "wait works")
    contains(world.provider.requests[-1].body, "child is done", "the report")


@scenario("subagents", timeout=40)
def a_silent_child_does_not_report(world):
    world.provider.when(is_child, Reply(text="child is done"))
    session = open_session(world, "full-access")
    run(world, session, message(report="never"), after=2)
    world.eventually(lambda: children(world), "the work of the child")
    session.engine.close()
    equal(reports(world), [], "no report")
    lacks(parents(world)[-1].body, "child is done", "the parent's conversation")
