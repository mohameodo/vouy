import json
import re
from pathlib import Path

from lib import Call, Reply, equal, expect, scenario

from ._bench import CANCELLED, TASK, Row, asked, inner, last_result, open_session, parsed, permission, place, result_of, table

OFFERED = json.loads((Path(__file__).parent / "_offered_tools.json").read_text())
QUESTION = {"question": "Which colour?", "options": [{"label": "Red", "description": "warm"}, {"label": "Blue"}]}


@scenario("tools")
def the_model_is_offered_the_same_tools(world):
    world.script(Reply(text="ok"))
    open_session(world, "ask").ask(TASK)
    offered = world.provider.requests[0].body["tools"]
    equal([t["function"]["name"] for t in offered], [t["function"]["name"] for t in OFFERED], "the names and their order")
    for have, want in zip(offered, OFFERED):
        equal(have, want, f"what the model reads about {want['function']['name']}")


@scenario("tools", timeout=30)
def update_plan(world):
    session = table(world, [
        Row("update_plan", {"plan": [{"step": "a", "status": "in_progress"}, {"step": "b", "status": "pending"}], "explanation": "why"}, re.compile(re.escape("Plan updated: 0/2 done\nwhy\n[>] a\n[ ] b\n") + r"(\n\n<project-rules-omitted [^>]*>)?")),
        Row("update_plan", {"plan": [{"step": "a", "status": "completed"}, {"step": "b", "status": "in_progress"}]}, 'Plan updated: 1/2 done\n[x] a\n[>] b\n'),
        Row("update_plan", {"plan": [{"step": "a", "status": "completed"}]}, 'Plan updated: 1/1 done\n[x] a\nEvery step is done.\n'),
        Row("update_plan", {"plan": [{"step": "a", "status": "in_progress"}, {"step": "b", "status": "in_progress"}]}, 'update_plan allows at most one step in_progress at a time; 2 are', True),
        Row("update_plan", {"plan": []}, 'update_plan field "plan" must list at least one step', True),
        Row("update_plan", {}, 'update_plan requires array field "plan"', True),
        Row("update_plan", {"plan": [{"step": "a", "status": "zz"}]}, 'update_plan step 1 "status" must be pending, in_progress, or completed', True),
        Row("update_plan", {"plan": [{"step": "", "status": "pending"}]}, 'update_plan step 1 needs a non-empty "step" string', True),
        Row("update_plan", {"plan": [{"status": "pending"}]}, 'update_plan step 1 needs a "step" string', True),
        Row("update_plan", {"plan": [{"step": str(n), "status": "pending"} for n in range(51)]}, 'update_plan field "plan" must list at most 50 steps; group smaller ones', True),
        Row("update_plan", {"plan": "a"}, 'update_plan field "plan" must be an array of {step, status}', True),
    ])
    return session


@scenario("tools")
def ask_user_question_asks_the_client(world):
    two = [QUESTION, {"question": "Which size?", "options": [{"label": "S"}, {"label": "M"}]}, {"question": "Any wish?", "options": [{"label": "No"}, {"label": "Yes"}]}]
    world.script(Reply(calls=Call("ask_user_question", {"questions": two}, id="q")), Reply(text="done"))
    session = open_session(world, "ask")
    answers = iter(["q1", "q0", "__text__:a \"quiet\" one"])
    session.engine.answers["session/request_permission"] = lambda params: permission(next(answers))
    session.ask(TASK)
    equal(parsed(result_of(world, "q")), [{"question": "Which colour?", "answer": "Blue"}, {"question": "Which size?", "answer": "S"}, {"question": "Any wish?", "answer": 'a "quiet" one'}], "the answers the model gets")
    first, second, _ = asked(session.engine)
    equal(first["sessionId"], session.id, "the session of the question")
    call = dict(first["toolCall"])
    expect(re.fullmatch(r"question-\d+-0", call.pop("toolCallId")), "the id of a question", first)
    equal(call, {"title": "Which colour?", "kind": "other", "status": "pending", "_meta": {"vouy": {"question": True, "index": 0, "count": 3}}}, "how a question is asked")
    equal(first["options"], [{"optionId": "q0", "name": "Red", "kind": "allow_once"}, {"optionId": "q1", "name": "Blue", "kind": "allow_once"}], "the options")
    equal(second["toolCall"]["_meta"]["vouy"], {"question": True, "index": 1, "count": 3}, "the second question")


@scenario("tools")
def ask_user_question_can_be_dismissed(world):
    world.script(Reply(calls=Call("ask_user_question", {"questions": [QUESTION]}, id="q")), Reply(text="done"))
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = CANCELLED
    end = session.ask(TASK)
    equal((end["stopReason"], result_of(world, "q")), ("end_turn", "(user cancelled the question)"), "the turn goes on without an answer")


@scenario("tools", timeout=30)
def ask_user_question_refuses_bad_input(world):
    table(world, [
        Row("ask_user_question", {"questions": []}, '(ask_user_question: provide 1 to 20 questions)'),
        Row("ask_user_question", {}, '(ask_user_question: missing required array "questions")'),
        Row("ask_user_question", {"questions": [{"question": "Q?", "options": [{"label": "A"}]}]}, '(ask_user_question: question 1: provide 2 to 6 options)'),
        Row("ask_user_question", {"questions": [{"question": "", "options": [{"label": "A"}, {"label": "B"}]}]}, '(ask_user_question: question 1: question text must not be empty)'),
        Row("ask_user_question", {"questions": [{"question": "Q?", "options": [{"label": str(n)} for n in range(7)]}]}, '(ask_user_question: question 1: provide 2 to 6 options)'),
        Row("ask_user_question", {"questions": "x"}, '(ask_user_question: "questions" must be an array)'),
    ])


@scenario("tools", timeout=30)
def web_fetch_refuses_private_and_bad_addresses(world):
    table(world, [
        Row("web_fetch", {}, 'web_fetch field "url" is required', True),
        Row("web_fetch", {"url": 5}, 'web_fetch field "url" must be a string', True),
        Row("web_fetch", {"url": "nonsense"}, 'web_fetch url must start with http:// or https://', True),
        Row("web_fetch", {"url": "file:///etc/passwd"}, 'web_fetch url must start with http:// or https://', True),
        Row("web_fetch", {"url": f"http://127.0.0.1:{world.provider.port}/v1/models"}, "web_fetch only fetches known public HTTP(S) URLs", True),
        Row("web_fetch", {"url": "http://localhost/x"}, 'web_fetch only fetches known public HTTP(S) URLs', True),
        Row("web_fetch", {"url": "http://169.254.169.254/latest"}, 'web_fetch only fetches known public HTTP(S) URLs', True),
        Row("web_fetch", {"url": "http://10.1.2.3/"}, 'web_fetch only fetches known public HTTP(S) URLs', True),
        Row("web_fetch", {"url": "http://192.168.0.1/"}, 'web_fetch only fetches known public HTTP(S) URLs', True),
        Row("web_fetch", {"url": "http://[::1]/"}, 'web_fetch only fetches known public HTTP(S) URLs', True),
        Row("web_fetch", {"url": "http://[::ffff:127.0.0.1]/"}, 'web_fetch only fetches known public HTTP(S) URLs', True),
        Row("web_fetch", {"url": "http://2130706433/"}, 'web_fetch url is malformed', True),
        Row("web_fetch", {"url": "http://0x7f.1/"}, 'web_fetch url is malformed', True),
        Row("web_fetch", {"url": "http://user:secret@example.com/"}, 'web_fetch refuses credential-bearing URLs', True),
    ])
    equal(world.provider.model_requests, [], "nothing on this computer was fetched")


@scenario("tools", timeout=30)
def read_tool_result_pages(world):
    def big(request):
        return parsed(last_result(request))["full_output_handle"]

    handle = []

    def more(**arguments):
        def reply(request):
            if not handle:
                handle.append(big(request))
            return Reply(calls=Call("read_tool_result", {"handle": handle[0], **arguments}, id=f"r{len(world.provider.requests)}"))
        return reply

    world.script(
        Reply(calls=Call("shell", {"command": "seq 1 60000"}, id="r1")),
        more(), more(query="59999"), more(query="nothing here"), more(start_byte=100, byte_count=20), more(start_byte=99999999), more(start_byte=0), more(byte_count=0),
        Reply(text="done"),
    )
    open_session(world).ask(TASK)
    texts = [result_of(world, f"r{n}").replace(handle[0], "HANDLE") for n in range(2, 9)]
    opening = '<command_output handle="HANDLE" start_byte="1" end_byte="8192" total_bytes="1728894">\n[stdout]\n1\\x0a\n[/stdout]\n[stdout]\n2\\x0a\n'
    equal(texts[0][:len(opening)], opening, "the first page")
    expect(8192 <= len(texts[0]) < 8400 and texts[0].endswith("</command_output>"), "the size of a page", texts[0])
    equal(texts[1:], [
        '<command_output_query handle="HANDLE">\nquery: "59999"\n[stdout]\n59999\\x0a\n[/stdout]\n</command_output_query>',
        '<command_output_query handle="HANDLE">\nquery: "nothing here"\n(no matches)\n</command_output_query>',
        '<command_output handle="HANDLE" start_byte="100" end_byte="119" total_bytes="1728894">\n\n[stdout]\n5\\x0a\n[/st</command_output>',
        '<command_output handle="HANDLE" start_byte="1728895" end_byte="1728894" total_bytes="1728894">\n</command_output>',
        'read_tool_result field "start_byte" must be a positive integer',
        'read_tool_result field "byte_count" must be a positive integer',
    ], "the other pages")


@scenario("tools", timeout=30)
def read_tool_result_refuses_bad_input(world):
    table(world, [
        Row("read_tool_result", {}, 'read_tool_result requires string field "handle"', True),
        Row("read_tool_result", {"handle": "zz"}, 'read_tool_result failed for handle zz: ResultHandleNotFound. No exact match exists in the active tool-result store; handles are session-scoped and must be copied exactly from the tool result preview.', True),
        Row("read_tool_result", {"handle": "../../lock"}, 'read_tool_result failed for handle ../../lock: InvalidHandle', True),
        Row("read_tool_result", {"handle": "T1"}, 'read_tool_result failed for handle compacted-T1.txt: ResultHandleNotFound. No exact match exists in the active tool-result store; handles are session-scoped and must be copied exactly from the tool result preview.', True),
        Row("read_tool_result", {"search": ["seq"]}, '<saved_search query=["seq"] matches="0">\n(no saved turns or tool calls match)\n</saved_search>\n'),
        Row("read_tool_result", {"search": []}, 'read_tool_result field "search" must be 1 to 3 non-empty strings', True),
        Row("read_tool_result", {"search": ["a", "b", "c", "d"]}, 'read_tool_result field "search" must be 1 to 3 non-empty strings', True),
        Row("read_tool_result", {"handle": "zz", "search": ["a"]}, "read_tool_result: search finds saved turns and takes no handle; to find text in this handle's output, pass query instead", True),
    ])


@scenario("tools", timeout=30)
def unknown_tools_and_repeated_mistakes(world):
    table(world, [
        Row("unknown_tool", {"a": 1}, "Unsupported tool: unknown_tool", True),
        Row("Read", {"file_path": "x"}, "Unsupported tool: Read", True),
        Row("read_file", {"path": "gone"}, "Path not found: gone", True),
        Row("read_file", {"path": "gone"}, 'Path not found: gone\n\nThis exact call has already failed 2 times this turn with the same arguments. Do not retry it unchanged.', True),
        Row("read_file", {"path": "gone"}, 'Path not found: gone\n\nThis exact call has already failed 3 times this turn with the same arguments. Do not retry it unchanged.', True),
        Row("read_file", {"path": "other"}, 'Path not found: other', True),
    ])


@scenario("tools", timeout=30)
def install_skill_from_a_folder(world):
    place(world, {"src/SKILL.md": "---\nname: tidy-up\ndescription: Tidies the desk.\n---\nPut things away.\n", "empty/readme": "x"})
    table(world, [
        Row("toolbox", inner("install_skill", {}), 'install_skill field "source" is required', True),
        Row("toolbox", inner("install_skill", {"source": "{workspace}/empty"}), 'No matching skills were installed into vouy from {workspace}/empty.'),
        Row("toolbox", inner("install_skill", {"source": "{workspace}/gone"}), 'install_skill failed: SkillInstallFailed', True),
        Row("toolbox", {"run": "install_skill", "arguments": {"source": str(world.workspace / "src")}}, 'Installed 1 skill(s) into vouy.\n- tidy-up\n'),
        Row("toolbox", {"search": "tidy"}, '{"skills":[{"name":"tidy-up","description":"Tidies the desk.","location":"{home}/.vouy/skills/src"}],"mcp_tools":[],"counts":{"skills":1,"mcp_tools":0},"total_matches":{"skills":1,"mcp_tools":0},"mcp_state":"unavailable"}'),
        Row("toolbox", {"open": "tidy-up"}, '<skill_content name="tidy-up" resource="SKILL.md" offset="0" next_offset="69">\n---\nname: tidy-up\ndescription: Tidies the desk.\n---\nPut things away.\n\n</skill_content>'),
    ])
    found = [str(p.relative_to(world.home)) for p in world.home.rglob("SKILL.md")]
    equal(found, [".vouy/skills/src/SKILL.md"], "where the skill went")
