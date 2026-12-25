import json
import os
import re
import stat
import time

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import TASK, asked, open_session, permission, result_of
from .cli import run as run_vouy
from .mcp import exchange, log, profile, profile_stdio, stdio
from .subagents import children, is_child, message, run as delegate

NEXT = "Now go on with the next part of that same work"
SHELL = 'call() { "$VOUY_BIN" mcp call "$@"; }\n'
SAY = """call mcp_demo_say '{"text":"a"}'"""
ALLOW, REJECT, ALWAYS = permission("allow_once"), permission("reject_once"), permission("allow_always")
ASK = {
    "options": [
        {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
        {"optionId": "allow_always", "name": "Allow for this session", "kind": "allow_always"},
        {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
    ]
}
STARTED = "Allowed. The command's vouy mcp call runs."
REFUSED = "Refused. The command's vouy mcp call runs nothing."
TURN_OVER = "The turn ended before an answer. The command's vouy mcp call asks again in the next turn."
P = "vouy mcp call: "


def script_of(cases):
    text = SHELL
    for number, case in enumerate(cases):
        text += f"echo '#### {number}'\n( {case} ) 2>e.txt >o.txt; echo $?; cat o.txt; echo '~~~~'; cat e.txt\n"
    return text


def outcomes(world, session, cases):
    (world.workspace / "go.sh").write_text(script_of(cases))
    exchange(world, session, ("shell", {"command": "bash go.sh >all.txt 2>&1", "yield_time_ms": 25000}))
    text = (world.workspace / "all.txt").read_text()
    found = []
    for part in re.split(r"^#### \d+\n", text, flags=re.M)[1:]:
        status, _, rest = part.partition("\n")
        out, _, err = rest.partition("~~~~\n")
        found.append((int(status), out, err))
    equal(len(found), len(cases), "the number of answers")
    return found


def check(world, table):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    for (case, *wanted), got in zip(table, outcomes(world, session, [row[0] for row in table])):
        equal(got, tuple(wanted), f"the answer to {case}")
    return session


def answers(session, *replies):
    left = list(replies)
    session.engine.answers["session/request_permission"] = lambda params: left.pop(0)


def ask_mode(world, command, *replies, wait=20000):
    session = open_session(world, "ask", mcpServers=[stdio(world)])
    answers(session, ALLOW, *replies)
    text = exchange(world, session, ("shell", {"command": SHELL + command, "yield_time_ms": wait}))[0]
    return session, text


def cards(session):
    return [u for u in session.updates() if str(u.get("toolCallId", "")).startswith("vouy-mcp-call-")]


def ended(card, status, text):
    return {"sessionUpdate": "tool_call_update", "toolCallId": card, "status": status, "content": [{"type": "content", "content": {"type": "text", "text": text}}]}


def calls_at_the_server(world):
    return [m["params"]["name"] for m in log(world) if m.get("method") == "tools/call"]


def speak(world, line):
    program = "import os,socket,sys\ns=socket.socket(socket.AF_UNIX);s.connect(os.environ['VOUY_MCP_CALL_SOCKET'])\ns.sendall(sys.argv[1].replace('TOKEN',os.environ['VOUY_MCP_CALL_TOKEN']).encode()+b'\\n')\nwhile True:\n  d=s.recv(4096)\n  if not d: break\n  sys.stdout.write(d.decode())\n"
    (world.workspace / "speak.py").write_text(program)
    return f"python3 speak.py '{line}'"


@scenario("mcp", timeout=40)
def a_command_gets_the_data_of_a_tool(world):
    check(world, [
        ("""call mcp_demo_say '{"text":"hé"}'""", 0, "said hé\n", P + "wrote 9 bytes of text in 1 lines\n"),
        ("""printf '{"text":"in"}' | call mcp_demo_say -""", 0, "said in\n", P + "wrote 8 bytes of text in 1 lines\n"),
        ("call mcp_demo_look", 0, "looked with KEY=none\n", P + "wrote 21 bytes of text in 1 lines\n"),
        ("call mcp_demo_structured '{}'", 0, '{"answer":42}\n', P + "wrote 14 bytes of JSON: {answer: number}\n"),
        ("call mcp_demo_large 2>/dev/null >large.txt; wc -c <large.txt", 0, "188890\n", ""),
    ])


@scenario("mcp", timeout=40)
def a_command_hears_why_a_tool_failed(world):
    built_in = "shell is a built-in tool; vouy mcp call runs MCP tools only.\n"
    unknown = "No MCP tool named mcp_demo_nothing is available to this agent. Find tool names with vouy mcp call search.\n"
    check(world, [
        ("call mcp_demo_fail", 6, "", P + "mcp_demo_fail returned an error:\nit went wrong\n"),
        ("call mcp_demo_refuse", 1, "", P + "MCP protocol error -32000: not today\n"),
        ("call mcp_demo_nothing", 5, "", P + "mcp_demo_nothing did not run. " + unknown),
        ("call shell '{}'", 5, "", P + "shell did not run. " + built_in),
        ("call help mcp_demo_nothing", 1, "", P + unknown),
        ("call help shell", 1, "", P + built_in),
        ("call list nope", 1, "", P + "No MCP server by that name is available to this agent.\n"),
        ("call mcp_demo_crash", 1, "", P + "MCP server 'demo' ended the call: the server went away. The tool may have run.\n"),
        (SAY, 0, "said a\n", P + "wrote 7 bytes of text in 1 lines\n"),
    ])


@scenario("mcp", timeout=40)
def a_command_finds_tools_and_their_arguments(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    listed, found, nothing, say, look = outcomes(world, session, ["call list demo", "call search says text", "call search zzzz", "call help mcp_demo_say", "call help mcp_demo_look"])
    lines = listed[1].splitlines()
    equal((listed[0], listed[2], len(lines)), (0, "", 8), "the list")
    expect("mcp_demo_say\tSays the text back." in lines and lines == sorted(lines), "one line for each tool", lines)
    equal((found[0], found[1].splitlines()[0]), (0, "mcp_demo_say\tSays the text back."), "the best match first")
    equal(nothing, (0, "", ""), "no match")
    equal(say, (0, "mcp_demo_say\nSays the text back.\n\nArguments, as one JSON object:\n  text: string  What to say.\n", ""), "help")
    equal(look, (0, "mcp_demo_look\nLooks and changes nothing.\n\nArguments: none; pass {} or nothing.\n", ""), "help without arguments")


@scenario("mcp", timeout=40)
def wrong_words_for_a_call(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    table = [
        ("call", "vouy mcp call needs a TOOL, or list, search, or help."),
        ("call mcp_demo_say a b", "vouy mcp call needs a TOOL and at most one JSON argument."),
        ("call list", "vouy mcp call list needs one server NAME."),
        ("call list demo x", "vouy mcp call list needs one server NAME."),
        ("call search", "vouy mcp call search needs a QUERY."),
        ("call help", "vouy mcp call help needs one TOOL."),
        ("call mcp_demo_say '[1]'", P + "the arguments must be one JSON object, such as '{\"team\":\"ENG\"}'."),
        ("call mcp_demo_say '{'", P + "the arguments must be one JSON object, such as '{\"team\":\"ENG\"}'."),
        ("call mcp_demo_say \"$(python3 -c 'print(\"{\\\"a\\\":\"*200+\"1\"+\"}\"*200)')\"", P + "the arguments nest deeper than 128 levels."),
        ("python3 -c 'print(\" \"*1100000)' | call mcp_demo_say -", P + "the arguments on stdin are larger than 1048576 bytes."),
    ]
    for (case, wanted), (status, out, err) in zip(table, outcomes(world, session, [row[0] for row in table])):
        equal((status, out, err.splitlines()[0]), (2, "", wanted), f"the answer to {case}")
    equal(calls_at_the_server(world), [], "nothing ran")


@scenario("mcp", timeout=40)
def a_call_needs_the_door_of_its_command(world):
    outside = "no running vouy shell command to reach. It works only in a command that vouy's shell tool runs, until that command ends.\n"
    session = check(world, [
        ("VOUY_MCP_CALL_TOKEN=" + "0" * 64 + " call mcp_demo_look", 3, "", P + "This command was not started by vouy's shell tool, or it has ended.\n"),
        ("VOUY_MCP_CALL_TOKEN=zz call mcp_demo_look", 3, "", P + outside),
        ("env -u VOUY_MCP_CALL_SOCKET \"$VOUY_BIN\" mcp call mcp_demo_look", 3, "", P + outside),
        ("VOUY_MCP_CALL_SOCKET=/nope/s call mcp_demo_look", 3, "", P + "cannot reach vouy (FileNotFound). The command that ran this call has ended, or vouy has exited.\n"),
    ])
    first, second = exchange(world, session, *[("shell", {"command": "echo $VOUY_MCP_CALL_SOCKET $VOUY_MCP_CALL_TOKEN"})] * 2)
    (door, one), (_, two) = [json.loads(text)["output_delta"].split() for text in (first, second)]
    expect(re.fullmatch(r".*/vouy-mcp-[0-9a-f]{16}/s", door), "the place of the door", door)
    expect(re.fullmatch("[0-9a-f]{64}", one) and one != two, "a token of its own for each command", [one, two])
    late = exchange(world, session, ("shell", {"command": f"VOUY_MCP_CALL_TOKEN={two} \"$VOUY_BIN\" mcp call mcp_demo_look; echo $?"}))[0]
    contains(late, "was not started by vouy's shell tool, or it has ended.", "the token of a command that ended")
    equal(calls_at_the_server(world), [], "nothing ran")


@scenario("mcp", timeout=40)
def the_door_is_private_and_goes_with_the_engine(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    world.script(Reply(calls=Call("shell", {"command": "echo $VOUY_MCP_CALL_SOCKET >door.txt; sleep 300", "yield_time_ms": 250}, id="d")), Reply(text="done"))
    session.ask(TASK)
    world.eventually(lambda: (world.workspace / "door.txt").exists() and (world.workspace / "door.txt").read_text().strip(), "the command writes its door")
    door = (world.workspace / "door.txt").read_text().strip()
    folder = os.path.dirname(door)
    equal(stat.S_IMODE(os.stat(folder).st_mode), 0o700, "who can open the folder")
    expect(stat.S_ISSOCK(os.stat(door).st_mode), "the door is a socket")
    equal(stat.S_IMODE(os.stat(folder + "/live").st_mode), 0o600, "who can read the live file")
    session.engine.close()
    world.eventually(lambda: not os.path.exists(folder), "the folder goes")


@scenario("mcp", timeout=40)
def what_the_door_says_to_other_requests(world):
    call = '"op":"call","tool":"mcp_demo_look","arguments":{}'
    malformed = "The request was not an vouy mcp call request. Send requests with the vouy that started the session."
    version = "This vouy mcp call is from another vouy version than the running session. Run the vouy that started the session, or restart the session with this one."
    stranger = "This command was not started by vouy's shell tool, or it has ended."

    def refused(reason, text):
        return f'{{"v":1,"status":"refused","reason":"{reason}","bytes":{len(text)}}}\n{text}'

    table = [
        ("hello", refused("malformed", malformed)),
        ('{"v":1,"token":"TOKEN","op":"list"}', refused("malformed", malformed)),
        ('{"v":1,"token":"TOKEN","op":"run","tool":"t","arguments":{}}', refused("malformed", malformed)),
        ('{"v":2,"token":"TOKEN",' + call + "}", refused("unsupported_version", version)),
        ('{"v":2,"token":"nothex",' + call + "}", refused("unauthorized", stranger)),
        ('{"v":1,"token":"TOKEN",' + call + "}", '{"v":1,"status":"ok","bytes":21}\nlooked with KEY=none\n'),
    ]
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    for (line, wanted), got in zip(table, outcomes(world, session, [speak(world, row[0]) for row in table])):
        equal(got, (0, wanted, ""), f"the answer to {line}")


@scenario("mcp", timeout=40)
def ask_mode_asks_before_a_command_calls_a_tool(world):
    session, text = ask_mode(world, SAY + "; echo $?", ALLOW)
    contains(text, "said a", "the tool ran")
    card = "vouy-mcp-call-0-turn-1"
    question = asked(session.engine)[1]
    equal(question["toolCall"], {"toolCallId": card, "name": "mcp_demo_say", "title": "Demo to say", "kind": "other", "status": "pending", "rawInput": {"text": "a"}}, "the question")
    equal(question["options"], ASK["options"], "the choices")
    equal(cards(session), [
        {"sessionUpdate": "tool_call", "toolCallId": card, "name": "mcp_demo_say", "title": "say", "kind": "other", "status": "pending", "rawInput": {"text": "a"}, "_meta": {"vouy": {"toolCall": {"internal": False, "mcp": {"server": "demo", "tool": "say"}}}}},
        ended(card, "completed", STARTED),
    ], "the card")


@scenario("mcp", timeout=40)
def a_refused_call_of_a_command_runs_nothing(world):
    session, text = ask_mode(world, SAY + " 2>&1; echo $?", REJECT)
    equal(json.loads(text)["output_delta"], P + "mcp_demo_say did not run. Permission denied by user. The tool did not run. Do not retry unchanged; explain the denial or use a safer allowed alternative.\n5\n", "what the command hears")
    equal(cards(session)[1:], [ended("vouy-mcp-call-0-turn-1", "failed", REFUSED)], "the end of the card")
    equal(calls_at_the_server(world), [], "nothing ran")


@scenario("mcp", timeout=40)
def an_answer_for_the_session_covers_later_calls_of_commands(world):
    session, text = ask_mode(world, f"{SAY}; {SAY}; call list demo >/dev/null; call mcp_demo_look", ALWAYS, REJECT)
    equal([q["toolCall"]["toolCallId"] for q in asked(session.engine)[1:]], ["vouy-mcp-call-0-turn-1", "vouy-mcp-call-3-turn-1"], "the questions")
    equal(calls_at_the_server(world), ["say", "say"], "what ran")


@scenario("mcp", timeout=40)
def a_call_between_turns_waits_for_the_next_turn(world):
    session, _ = ask_mode(world, f"sleep 1; {SAY} >late.txt 2>/dev/null; echo $? >>late.txt", ALLOW, ALLOW, wait=250)
    time.sleep(1.6)
    equal(len(asked(session.engine)), 1, "nobody is asked between turns")
    expect(calls_at_the_server(world) == [], "nothing ran yet")
    exchange(world, session, ("shell", {"command": "sleep 1; cat late.txt"}), prompt=NEXT)
    expect("vouy-mcp-call-0-turn-2" in [q["toolCall"]["toolCallId"] for q in asked(session.engine)], "the question of the next turn", asked(session.engine))
    equal((world.workspace / "late.txt").read_text(), "said a\n0\n", "what the command got")


@scenario("mcp", timeout=40)
def a_call_that_finds_no_turn_gives_up(world):
    engine = world.engine(environment={"VOUY_TEST_MCP_CALL_TURN_WAIT_MS": "500"})
    session = engine.new_session(mcpServers=[stdio(world)])
    session.set("mode", "ask")
    answers(session, ALLOW)
    exchange(world, session, ("shell", {"command": SHELL + f"sleep 1; {SAY} >late.txt 2>&1; echo $? >>late.txt", "yield_time_ms": 250}))
    late = world.workspace / "late.txt"
    world.eventually(lambda: late.exists() and late.read_text().endswith("3\n"), "the call gives up", timeout=8)
    equal(late.read_text(), P + "This call needs a person's approval, and the agent that ran this command had no turn in 500 ms to ask. Nothing ran; run it again while the agent works on a prompt.\n3\n", "what the command hears")


@scenario("mcp", timeout=40)
def a_free_call_between_turns_runs_at_once(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    exchange(world, session, ("shell", {"command": SHELL + f"sleep 1; {SAY} >late.txt 2>/dev/null; echo $? >>late.txt", "yield_time_ms": 250}))
    late = world.workspace / "late.txt"
    world.eventually(lambda: late.exists() and late.read_text() == "said a\n0\n", "the call runs", timeout=8)


@scenario("mcp", timeout=40)
def more_calls_than_run_at_once_wait_their_turn(world):
    engine = world.engine(environment={"VOUY_TEST_MCP_CALL_ROOM_WAIT_MS": "700"})
    session = engine.new_session(mcpServers=[stdio(world)])
    session.set("mode", "full-access")
    many = "for i in $(seq 16); do call mcp_demo_slow >/dev/null 2>&1 & done; sleep 2; call mcp_demo_look; echo $?; kill $(jobs -p)"
    text = json.loads(exchange(world, session, ("shell", {"command": SHELL + many, "yield_time_ms": 20000}))[0])["output_delta"]
    contains(text, P + "vouy already runs 16 vouy mcp call requests at once in this process, and this one waited 700 ms for one to finish. Nothing ran; run it again when they finish.\n4\n", "the call that found no room")


@scenario("mcp", timeout=40)
def a_child_may_call_tools_from_its_commands(world):
    steps = iter([Reply(calls=Call("shell", {"command": SHELL + SAY + "; echo $?"}, id="c1")), Reply(text="Called.")])
    world.provider.when(is_child, lambda request: next(steps))
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    delegate(world, session, message())
    contains(children(world)[1].body, "said a", "what the child's command got")


@scenario("mcp", timeout=40)
def commands_of_a_run_without_an_app_call_tools_too(world):
    profile(world, demo=profile_stdio(world))
    world.script(Reply(calls=Call("shell", {"command": SHELL + SAY + "; echo $?"}, id="a")), Reply(text="done"))
    run_vouy(world, "ask", "--yolo", "--", TASK)
    contains(result_of(world, "a"), "said a", "what the command got")


@scenario("mcp", timeout=40)
def a_cancel_refuses_the_open_question_of_a_command(world):
    session = open_session(world, "ask", mcpServers=[stdio(world)])
    seen = []

    def reply(params):
        seen.append(params)
        if len(seen) == 1:
            return ALLOW
        session.cancel()
        return {"outcome": {"outcome": "cancelled"}}

    session.engine.answers["session/request_permission"] = reply
    world.script(Reply(calls=Call("shell", {"command": SHELL + SAY, "yield_time_ms": 20000}, id="a")), Reply(text="done"))
    equal(session.ask(TASK)["stopReason"], "cancelled", "the turn is cancelled")
    world.eventually(lambda: len(cards(session)) == 2, "the end of the card")
    equal(cards(session)[1], ended("vouy-mcp-call-0-turn-1", "failed", REFUSED), "the end of the card")
    equal(calls_at_the_server(world), [], "nothing ran")


@scenario("mcp", timeout=40)
def the_command_of_a_child_asks_through_its_parent(world):
    steps = iter([Reply(calls=Call("shell", {"command": SHELL + SAY + "; echo $?"}, id="c1")), Reply(text="Called.")])
    world.provider.when(is_child, lambda request: next(steps))
    session = open_session(world, "ask", mcpServers=[stdio(world)])
    session.engine.answers["session/request_permission"] = lambda params: ALLOW
    delegate(world, session, message())
    card = "subagent:helper:vouy-mcp-call-0"
    equal(asked(session.engine)[1]["toolCall"], {"toolCallId": card, "name": "mcp_demo_say", "title": "Demo to say", "kind": "other", "status": "pending", "rawInput": {"text": "a"}}, "the question")
    equal([u for u in session.updates() if u.get("toolCallId") == card], [
        {"sessionUpdate": "tool_call", "toolCallId": card, "name": "mcp_demo_say", "title": "helper: say", "kind": "other", "status": "pending", "rawInput": {"text": "a"}, "_meta": {"vouy": {"toolCall": {"internal": False, "mcp": {"server": "demo", "tool": "say"}}}}},
        ended(card, "completed", "The parent's check allowed this call."),
    ], "the card")


@scenario("mcp", timeout=40)
def no_door_without_servers(world):
    session = open_session(world, "full-access")
    text = json.loads(exchange(world, session, ("shell", {"command": "env | grep -c VOUY_MCP_CALL"}))[0])
    equal(text["output_delta"], "0\n", "the variables of the door")
