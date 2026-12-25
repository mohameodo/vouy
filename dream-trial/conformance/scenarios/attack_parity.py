import json

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from .hooks import command, install, settings
from ._bench import TASK, open_session, permission, place, result_of, tool_results

NEXT = "Now go on with the next part of that same work"


def ask_nothing(params):
    return None


def reload(world, session):
    session.engine.close()
    return world.engine().load_session(session.id)


def seen_output(session, part):
    session.engine.until(lambda: any(part in json.dumps(u.get("content"), ensure_ascii=False) for u in session.updates("tool_call_update")), f"the output {part!r}")


@scenario("session", timeout=40)
def a_stop_at_a_question_keeps_the_step_after_a_reload(world):
    session = open_session(world, "ask")
    engine = session.engine
    engine.answers["session/request_permission"] = lambda params: permission("allow_once") if len(engine.requests) == 1 else None
    world.script(Reply(text="Two things. ", calls=[Call("write_file", {"path": "made.txt", "content": "q\n"}, id="w"), Call("shell", {"command": "touch zz"}, id="s")]))
    turn = session.start(TASK)
    engine.until(lambda: len(engine.requests) == 2, "the second question")
    session.cancel()
    equal(session.finish(turn)["stopReason"], "cancelled", "the turn ends")
    equal((world.workspace / "made.txt").read_text(), "q\n", "the first call has run")
    again = reload(world, session)
    contains(again.text(), "Two things.", "the text of the stopped step after a reload")
    contains([t["toolCallId"] for t in again.tools()], "w", "the finished call after a reload")
    world.script(Reply(text="done"))
    again.ask(NEXT)
    contains(tool_results(world.provider.requests[-1].messages).get("w", "no result"), "wrote made.txt", "the model still knows about the written file")


@scenario("session", timeout=40)
def a_stop_at_a_question_is_not_told_as_a_refusal(world):
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = ask_nothing
    world.script(Reply(calls=Call("shell", {"command": "touch zz"}, id="s")))
    turn = session.start(TASK)
    session.engine.until(lambda: session.engine.requests, "the question")
    session.cancel()
    session.finish(turn)
    contains(session.tools()[0]["content"], "Cancelled", "what the client shows")
    world.script(Reply(text="done"))
    session.ask(NEXT)
    equal(result_of(world, "s"), "aborted by user", "what the model hears")


@scenario("tools", timeout=40)
def a_stopped_command_keeps_its_output_handle(world):
    session = open_session(world)
    world.script(Reply(calls=Call("shell", {"command": "echo started-ok; sleep 20"}, id="s")))
    turn = session.start(TASK)
    seen_output(session, "started-ok\\n")
    session.cancel()
    session.finish(turn)
    world.script(Reply(text="done"))
    session.ask(NEXT)
    contains(result_of(world, "s"), "<command_output_handle>vouy-command-replay-", "the model can read the output so far")


@scenario("tools", timeout=40)
def running_output_has_no_escape_codes(world):
    session = open_session(world)
    world.script(Reply(calls=Call("shell", {"command": "printf 'a\\033[31mred\\033[0m\\n'; sleep 0.5"}, id="s")), Reply(text="done"))
    session.ask(TASK)
    running = [u for u in session.updates("tool_call_update") if u.get("content") and u.get("status") not in ("completed", "failed")]
    equal(running[0]["content"][0]["content"]["text"], "ared\n", "the output while the command runs")


@scenario("skills", timeout=40)
def a_chat_that_starts_with_a_skill_gets_its_title_later(world):
    place(world, {".vouy/skills/my-skill/SKILL.md": "---\nname: my-skill\ndescription: Does things\n---\nBODY\n"})
    session = world.session()
    world.script(Reply(text="ok"), Reply(text="ok"))
    session.ask("/my-skill")
    session.ask("Fix the login page of my shop")
    equal(session.updates("session_info_update")[-1]["title"], "Fix the login page of my shop", "the title")


@scenario("core", timeout=40)
def changed_project_rules_reach_the_next_prompt(world):
    place(world, {"AGENTS.md": "OLD RULE\n"})
    session = open_session(world)
    world.script(Reply(text="ok"), Reply(text="ok"))
    session.ask(TASK)
    contains(json.dumps(world.provider.requests[-1].messages), "OLD RULE", "the first rules")
    place(world, {"AGENTS.md": "NEW RULE\n"})
    session.ask(NEXT)
    sent = json.dumps(world.provider.requests[-1].messages)
    contains(sent, "NEW RULE", "the changed rules")
    lacks(sent, "OLD RULE", "the old rules")


@scenario("core", timeout=40)
def a_new_branch_is_told_in_the_same_turn(world):
    session = open_session(world)
    world.script(Reply(calls=Call("shell", {"command": "git init -q . && git checkout -q -b topic"}, id="s")), Reply(text="ok"))
    session.ask(TASK)
    contains(result_of(world, "s"), "git_branch: topic", "the context at the end of the result")


@scenario("session", timeout=40)
def the_open_session_can_be_loaded_again(world):
    session = open_session(world)
    world.script(Reply(text="One answer."), Reply(text="ok"))
    session.ask(TASK)
    before = len(session.updates("agent_message_chunk"))
    session.engine.load_session(session.id)
    expect(len(session.updates("agent_message_chunk")) > before, "the history is sent again")
    session.engine.resume_session(session.id)
    equal(session.ask(NEXT)["stopReason"], "end_turn", "the session goes on")


@scenario("subagents", timeout=40)
def a_child_is_not_streamed_to_a_client_that_did_not_ask(world):
    session = open_session(world)

    def reply(request):
        if "CHILD JOB" in request.user_text() and "parent" not in request.user_text():
            return Reply(text="child result")
        return Reply(text="ok") if tool_results(request.messages) else Reply(calls=Call("subagent", {"action": "message", "agent": "kid", "message": "CHILD JOB"}, id="k"))

    world.provider.when(lambda request: True, reply)
    session.ask("parent: use a helper", timeout=30)
    equal({u["sessionId"] for u in session.engine.updates}, {session.id}, "the sessions the client hears about")


@scenario("tools", timeout=40)
def secrets_in_arguments_are_hidden_from_the_client(world):
    session = open_session(world)
    world.script(Reply(calls=[Call("shell", {"command": "API_KEY=abc123secretvalue true"}, id="a"), Call("write_file", {"path": "k.txt", "content": "password=hunter2hunter2\n"}, id="b")]), Reply(text="ok"))
    session.ask(TASK)
    shown = json.dumps([t["rawInput"] for t in session.tools()])
    lacks(shown, "abc123secretvalue", "the arguments of the command")
    lacks(shown, "hunter2hunter2", "the text of the new file")
    equal((world.workspace / "k.txt").read_text(), "password=hunter2hunter2\n", "the file itself is whole")


@scenario("tools", timeout=40)
def an_unknown_shell_name_gets_a_hint(world):
    session = open_session(world)
    world.script(Reply(calls=Call("bash", {"command": "echo a"}, id="s")), Reply(text="ok"))
    session.ask(TASK)
    equal(result_of(world, "s"), "Unsupported tool: bash. Use shell instead.", "the answer")


@scenario("hooks", timeout=40)
def answers_before_a_stop_hook_are_shown_after_a_reload(world):
    settings(world)
    install(world, Stop=[(None, command(world, "more", {"decision": "block", "reason": "go on"}))])
    session = open_session(world)
    world.script(*[Reply(text=f"Answer {number}. ") for number in range(12)])
    session.ask(TASK)
    live = session.text()
    contains(live, "Answer 1. ", "the hook keeps the turn going")
    equal(reload(world, session).text(), live, "the answers after a reload")


@scenario("session", timeout=40)
def closing_the_app_during_a_command_keeps_the_open_call(world):
    session = open_session(world)
    world.script(Reply(text="Go on. ", calls=Call("shell", {"command": "echo started-ok; sleep 20"}, id="s")))
    session.start(TASK)
    seen_output(session, "started-ok\\n")
    again = reload(world, session)
    equal([t["toolCallId"] for t in again.tools()], ["s"], "the call after a reload")
    lacks(again.text(), "Cancelled", "nobody stopped the turn")
    contains(again.text(), "vouy stopped before this turn finished", "why the turn has no end")


@scenario("session", timeout=40)
def a_killed_first_turn_still_names_the_chat(world):
    session = open_session(world)
    world.script(Reply(calls=Call("shell", {"command": "echo started-ok; sleep 20"}, id="s")))
    session.start(TASK)
    seen_output(session, "started-ok\\n")
    session.engine.kill()
    again = world.engine().load_session(session.id)
    world.script(Reply(text="ok"))
    again.ask(NEXT)
    equal(again.updates("session_info_update")[-1]["title"], "Please carry out the steps that I described", "the title comes from the first prompt")
