import json

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from .compaction import opened, rounds, work
from .hooks import command, install, settings
from ._bench import TASK, open_session, permission, place, result_of, tool_results

NEXT = "Now go on with the next part of that same work"


def with_file(uri):
    return [{"type": "text", "text": TASK}, {"type": "resource", "resource": {"uri": uri, "text": "body"}}]


def sent(world):
    return json.dumps(world.provider.requests[-1].messages, ensure_ascii=False)


@scenario("core", timeout=40)
def a_mode_change_during_a_turn_counts_at_once(world):
    session = open_session(world, "full-access")
    engine = session.engine
    engine.answers["session/request_permission"] = lambda params: permission("allow_once")
    world.script(Reply(calls=Call("shell", {"command": "sleep 1; echo a"}, id="a")), Reply(calls=Call("shell", {"command": "touch b"}, id="b")), Reply(text="ok"))
    turn = session.start(TASK)
    engine.until(lambda: any(u.get("status") == "in_progress" for u in session.updates("tool_call_update")), "the running command")
    session.set("mode", "ask")
    session.finish(turn)
    contains(result_of(world, "a"), "permission mode is ask", "the context at the end of the result")
    equal(len(engine.requests), 1, "the next command asks")


@scenario("core", timeout=40)
def an_unchanged_context_is_not_repeated(world):
    session = open_session(world)
    world.script(Reply(calls=Call("shell", {"command": "echo a"}, id="a")), Reply(text="ok"))
    session.ask(TASK)
    lacks(sent(world), "The runtime context changed during this session", "the request after the command")


@scenario("core", timeout=40)
def rules_of_an_attached_file_reach_the_model(world):
    place(world, {"sub/AGENTS.md": "SUB RULE\n", "sub/a.txt": "body\n"})
    session = open_session(world)
    world.script(Reply(text="ok"), Reply(calls=Call("write_file", {"path": "sub/b.txt", "content": "b"}, id="w")), Reply(text="ok"))
    session.ask(with_file(f"file://{world.workspace}/sub/a.txt"))
    equal(sent(world).count("SUB RULE"), 1, "how often the model has the rules")
    session.ask(NEXT)
    equal((world.workspace / "sub/b.txt").read_text(), "b", "the rules do not hold back a later call")
    equal(sent(world).count("SUB RULE"), 1, "how often the model has the rules later")


@scenario("core", timeout=40)
def an_attachment_without_a_local_path_is_told(world):
    session = open_session(world)
    world.script(Reply(text="ok"))
    session.ask(with_file("https://example.test/doc.md"))
    contains(sent(world), 'project-rules-omitted from=\\"https://example.test/doc.md\\" reason=\\"unsafe target\\"', "the mark for the model")
    contains(json.dumps(session.updates()), "vouy left out the project instructions in", "the notice")


@scenario("subagents", timeout=40)
def a_child_is_streamed_once_the_client_asked(world):
    session = open_session(world)

    def reply(request):
        if "CHILD JOB" in request.user_text() and "parent" not in request.user_text():
            return Reply(text="child result")
        return Reply(text="ok") if tool_results(request.messages) else Reply(calls=Call("subagent", {"action": "message", "agent": "kid", "message": "CHILD JOB"}, id="k"))

    world.provider.when(lambda request: True, reply)
    session.engine.ok("_vouy/subagent", {"sessionId": session.id, "action": "list"})
    session.ask("parent: use a helper", timeout=30)
    heard = [u for u in session.engine.updates if u["sessionId"] != session.id]
    contains(json.dumps(heard), "child result", "what the client hears of the subagent")


@scenario("hooks", timeout=40)
def a_permission_hook_that_denies_keeps_the_turn(world):
    settings(world)
    install(world, PermissionRequest=[(None, command(world, "no", {"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "deny", "message": "Not on Fridays"}}}))])
    session = open_session(world, "ask")
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="s")), Reply(text="ok"))
    equal(session.ask(TASK)["stopReason"], "end_turn", "the end of the turn")
    contains(sent(world), "Not on Fridays", "what the model hears")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")


@scenario("compaction", timeout=60)
def a_changed_context_outlives_the_compaction(world):
    world.configure(model={"context_window": 40000})
    session = opened(world)
    world.script(Reply(calls=Call("shell", {"command": "git init -q . && git checkout -q -b topic"}, id="g")), Reply(text="ok"))
    session.ask(TASK)
    contains(result_of(world, "g"), "git_branch: topic", "the context at the end of the result")
    rounds(world, session, 12, size=3000)
    request = work(world)[-1]
    contains(request.body, "<compacted_conversation>", "the last request")
    contains(request.body, "git_branch: topic", "the last request")
