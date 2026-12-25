import json
import re
import sys
import time
from pathlib import Path

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import TASK, Row, asked, open_session, parsed, permission, place, result_of, table
from ._mcp_server import HttpServer

PROGRAM = str(Path(__file__).parent / "_mcp_server.py")
PROFILE = {"_meta": {"vouy": {"profileMcpServers": True}}}
BY_USER = '{"error":{"type":"tool_permission_denied","tool_name":"%s","message":"Permission denied by user","reason":"user_denied","denied":true,"suggestion":"The tool did not run. Do not retry unchanged; explain the denial or use a safer allowed alternative."}}'
NEXT = "Now go on with the next part of that same work"


def python():
    return "/usr/bin/python3" if Path("/usr/bin/python3").exists() else sys.executable


def stdio(world, name="demo", **environment):
    environment.setdefault("SERVER_LOG", str(world.folder / f"{name}.log"))
    return {"name": name, "command": python(), "args": [PROGRAM, "--flag"], "env": [{"name": k, "value": v} for k, v in environment.items()]}


def profile(world, **servers):
    (world.home / ".vouy/mcp.json").write_text(json.dumps({"mcpServers": servers}))


def profile_stdio(world, name="demo", **environment):
    environment.setdefault("SERVER_LOG", str(world.folder / f"{name}.log"))
    return {"command": python(), "args": [PROGRAM], "env": environment}


def log(world, name="demo"):
    path = world.folder / f"{name}.log"
    return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []


def use(tool, arguments=None):
    return "toolbox", {"run": tool, "arguments": arguments or {}}


def first_page(text):
    page = parsed(text)
    if [t["name"] for t in page["mcp_tools"]] != [f"mcp_demo_{n}" for n in ("crash", "fail", "large", "look", "refuse")]:
        return "the first five tools by name should come"
    if page["mcp_tools"][3] != {"name": "mcp_demo_look", "server": "demo", "description": "Looks and changes nothing.", "usage": ["mcp", "demo", "look"], "arguments": {"type": "object", "properties": {}}}:
        return "a tool should come with its server, usage and arguments"
    if page["total_matches"] != {"skills": 0, "mcp_tools": 8} or not page.get("next_cursor"):
        return "the total and a cursor should come"


@scenario("mcp", timeout=40)
def a_stdio_server_of_the_session(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world, SERVER_KEY="k1")])
    table(world, [
        Row("toolbox", {"search": "", "server": "demo"}, first_page),
        Row("toolbox", {"search": "say"}, '{"skills":[],"mcp_tools":[{"name":"mcp_demo_say","server":"demo","description":"Says the text back.","usage":["mcp","demo","say"],"arguments":{"type":"object","properties":{"text":{"type":"string","description":"What to say."}},"required":["text"]}}],"counts":{"skills":0,"mcp_tools":1},"total_matches":{"skills":0,"mcp_tools":1}}'),
        Row("toolbox", {"open": "demo"}, 'Tools of MCP server demo, each with its arguments:\n{"tools":[{"name":"mcp_demo_crash","server":"demo","description":"Ends the server.","usage":["mcp","demo","crash"],"arguments":{"type":"object","properties":{}}},{"name":"mcp_demo_fail","server":"demo","description":"Always reports an error.","usage":["mcp","demo","fail"],"arguments":{"type":"object","properties":{}}},{"name":"mcp_demo_large","server":"demo","description":"Returns a lot of text.","usage":["mcp","demo","large"],"arguments":{"type":"object","properties":{}}},{"name":"mcp_demo_look","server":"demo","description":"Looks and changes nothing.","usage":["mcp","demo","look"],"arguments":{"type":"object","properties":{}}},{"name":"mcp_demo_refuse","server":"demo","description":"Answers with a protocol error.","usage":["mcp","demo","refuse"],"arguments":{"type":"object","properties":{}}},{"name":"mcp_demo_say","server":"demo","description":"Says the text back.","usage":["mcp","demo","say"],"arguments":{"type":"object","properties":{"text":{"type":"string","description":"What to say."}},"required":["text"]}},{"name":"mcp_demo_slow","server":"demo","description":"Takes a long time.","usage":["mcp","demo","slow"],"arguments":{"type":"object","properties":{}}},{"name":"mcp_demo_structured","server":"demo","description":"Returns fields.","usage":["mcp","demo","structured"],"arguments":{"type":"object","properties":{}}}],"count":8,"total_matches":8,"more_available":false,"next_cursor":null}\nRun one with toolbox run: its name and arguments matching its schema.'),
        Row("toolbox", {"open": "mcp_demo_say"}, '{"type":"function","name":"mcp_demo_say","description":"Says the text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string","description":"What to say."}},"required":["text"]}}\nRun it with toolbox run: "mcp_demo_say" and arguments matching this schema.'),
        Row("toolbox", {"run": "mcp_demo_say", "arguments": {"text": "hé"}}, '{"server":"demo","tool":"mcp_demo_say","result":{"content":[{"type":"text","text":"said hé"}],"isError":false}}'),
        Row("toolbox", {"run": "mcp_demo_look", "arguments": {}}, '{"server":"demo","tool":"mcp_demo_look","result":{"content":[{"type":"text","text":"looked with KEY=k1"}],"isError":false}}'),
        Row("toolbox", {"run": "mcp_demo_fail", "arguments": {}}, '{"server":"demo","tool":"mcp_demo_fail","result":{"content":[{"type":"text","text":"it went wrong"}],"isError":true}}', True),
        Row("toolbox", {"run": "mcp_demo_refuse", "arguments": {}}, 'MCP protocol error -32000: not today', True),
        Row("toolbox", {"run": "mcp_demo_structured", "arguments": {}}, '{"server":"demo","tool":"mcp_demo_structured","result":{"content":[],"structuredContent":{"answer":42},"isError":false}}'),
        Row("toolbox", {"run": "mcp_demo_nothing", "arguments": {}}, 'No tool named mcp_demo_nothing is in the toolbox. Use toolbox search to find it.', True),
        Row("toolbox", {"run": "mcp_demo_say", "arguments": {}}, '{"server":"demo","tool":"mcp_demo_say","result":{"content":[{"type":"text","text":"said None"}],"isError":false}}'),
        Row("toolbox", {"run": "mcp_demo_say", "arguments": {"text": 5}}, '{"server":"demo","tool":"mcp_demo_say","result":{"content":[{"type":"text","text":"said 5"}],"isError":false}}'),
    ], session=session)
    menu = next(m["content"] for m in world.provider.requests[0].messages if m["role"] == "system" and "<toolbox>" in m["content"])
    contains(menu, "demo", "the menu names the server")


def exchange(world, session, *calls, prompt=TASK):
    start = len(world.provider.requests)
    world.script(*[Reply(calls=Call(name, arguments, id=f"n{start}_{n}")) for n, (name, arguments) in enumerate(calls)], Reply(text="done"))
    equal(session.ask(prompt, timeout=40)["stopReason"], "end_turn", "the turn ends")
    return [result_of(world, f"n{start}_{n}") for n in range(len(calls))]


@scenario("mcp", timeout=40)
def the_server_gets_a_proper_handshake(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world, SERVER_KEY="k1")])
    exchange(world, session, use("mcp_demo_say", {"text": "x"}))
    lines = log(world)
    equal(lines[0]["started"], ["--flag"], "the arguments of the program")
    equal(lines[0]["cwd"], str(world.workspace), "the folder of the program")
    expect("SERVER_KEY" in lines[0]["environment"], "the environment of the program", lines[0])
    lines[1:] = [m for m in lines[1:] if m["method"] != "server/discover"]
    methods = [m["method"] for m in lines[1:]]
    equal(methods[:2], ["initialize", "notifications/initialized"], "the first messages")
    equal([m for m in methods[2:] if m != "ping"], ["tools/list", "tools/call"], "the later messages")
    hello = lines[1]["params"]
    equal(hello["clientInfo"]["name"], "vouy", "the client's name")
    expect(re.fullmatch(r"20\d\d-\d\d-\d\d", hello["protocolVersion"]), "the protocol version", hello)
    contains(lines[-1]["params"], '"name": "say"', "the tool's own name")


@scenario("mcp", timeout=40)
def the_next_page_of_tools(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    first = parsed(exchange(world, session, ("toolbox", {"search": "", "server": "demo"}))[0])
    second = parsed(exchange(world, session, ("toolbox", {"search": "", "server": "demo", "cursor": first["next_cursor"]}), prompt=NEXT)[0])
    equal([t["name"] for t in second["mcp_tools"]], ["mcp_demo_say", "mcp_demo_slow", "mcp_demo_structured"], "the second page")
    expect(not second.get("next_cursor"), "no third page", second)


@scenario("mcp", timeout=40)
def an_http_server(world):
    server = HttpServer()
    try:
        entry = {"type": "http", "name": "web", "url": server.url, "headers": [{"name": "X-Team", "value": "blue"}]}
        session = open_session(world, "full-access", mcpServers=[entry])
        results = exchange(world, session, use("mcp_web_say", {"text": "x"}), use("mcp_web_fail"))
        equal(results, ['{"server":"web","tool":"mcp_web_say","result":{"content":[{"type":"text","text":"said x"}],"isError":false}}', '{"server":"web","tool":"mcp_web_fail","result":{"content":[{"type":"text","text":"it went wrong"}],"isError":true}}'], "the results")
        server.seen[:] = [(h, m) for h, m in server.seen if m["method"] != "server/discover"]
        methods = [m["method"] for _, m in server.seen]
        equal(methods[0], "initialize", "the first message")
        for headers, message in server.seen:
            equal(headers.get("x-team"), "blue", "the header of the user")
            if message["method"] != "initialize":
                equal(headers.get("mcp-session-id"), "fake-session", f"the session of {message['method']}")
        accept = server.seen[0][0].get("accept", "")
        expect("application/json" in accept and "text/event-stream" in accept, "both kinds of answers are accepted", accept)
        expect("mcp-protocol-version" in server.seen[-1][0], "the protocol version of later messages", server.seen[-1][0])
    finally:
        server.close()


@scenario("mcp", timeout=40)
def an_http_server_that_streams(world):
    server = HttpServer(stream=True)
    try:
        session = open_session(world, "full-access", mcpServers=[{"type": "http", "name": "web", "url": server.url, "headers": []}])
        results = exchange(world, session, use("mcp_web_say", {"text": "x"}))
        contains(results[0], "said x", "the result from the stream")
    finally:
        server.close()


@scenario("mcp", timeout=40)
def an_http_server_that_wants_a_login(world):
    server = HttpServer(token="right")
    try:
        entry = {"type": "http", "name": "web", "url": server.url, "headers": []}
        session = open_session(world, "full-access", mcpServers=[entry])
        results = exchange(world, session, use("mcp_web_say", {"text": "x"}), ("toolbox", {"open": "web"}))
        lacks(results[0], "said x", "no tool runs without a login")
        entry = {**entry, "name": "known", "headers": [{"name": "Authorization", "value": "Bearer right"}]}
        other = session.engine.new_session(mcpServers=[entry])
        other.set("mode", "full-access")
        contains(exchange(world, other, use("mcp_known_say", {"text": "y"}))[0], "said y", "with a token the tool runs")
    finally:
        server.close()


@scenario("mcp", timeout=40)
def servers_of_the_profile(world):
    profile(world, demo=profile_stdio(world, SERVER_KEY="k2"))
    session = open_session(world, "full-access", **PROFILE)
    contains(exchange(world, session, use("mcp_demo_look"))[0], "looked with KEY=k2", "the tool of a profile server")


@scenario("mcp", timeout=40)
def servers_of_the_profile_only_on_request(world):
    profile(world, demo=profile_stdio(world))
    session = open_session(world, "full-access")
    results = exchange(world, session, use("mcp_demo_look"))
    equal(results, ["No tool named mcp_demo_look is in the toolbox. Use toolbox search to find it."], "a client that did not ask for them")
    equal(log(world), [], "the server was not started")


@scenario("mcp", timeout=40)
def ask_mode_asks_before_a_tool(world):
    session = open_session(world, "ask", mcpServers=[stdio(world)])
    session.engine.answers["session/request_permission"] = permission("allow_always")
    exchange(world, session, use("mcp_demo_say", {"text": "a"}), use("mcp_demo_say", {"text": "b"}), use("mcp_demo_look"))
    questions = [(q["toolCall"]["title"], q["toolCall"]["kind"], q["toolCall"]["rawInput"], [o["kind"] for o in q["options"]]) for q in asked(session.engine)]
    every = ["allow_once", "allow_always", "reject_once"]
    equal(questions, [("Demo to say", "other", {"text": "a"}, every), ("Demo to look", "other", {}, every)], "the questions; an answer for the session covers the tool")


@scenario("mcp", timeout=40)
def a_rejected_tool_does_not_reach_the_server(world):
    session = open_session(world, "ask", mcpServers=[stdio(world)])
    session.engine.answers["session/request_permission"] = permission("reject_once")
    results = exchange(world, session, use("mcp_demo_say", {"text": "a"}))
    equal(results, [BY_USER % "mcp_demo_say"], "what the model hears")
    expect("tools/call" not in [m.get("method") for m in log(world)], "the server was not asked")


@scenario("mcp", timeout=40)
def rules_for_tools_of_servers(world):
    world.configure(settings={"permission": {"mcp_demo_say": "allow", "mcp_demo_look": "deny"}})
    session = open_session(world, "ask", mcpServers=[stdio(world)])
    session.engine.answers["session/request_permission"] = permission("reject_once")
    results = exchange(world, session, use("mcp_demo_say", {"text": "a"}), use("mcp_demo_look"), use("mcp_demo_fail"))
    equal(len(asked(session.engine)), 1, "only the tool without a rule asks")
    contains(results[0], "said a", "an allowed tool runs")
    equal(results[1:], ["No tool named mcp_demo_look is in the toolbox. Use toolbox search to find it.", BY_USER % "mcp_demo_fail"], "a denied tool is hidden")


@scenario("mcp", timeout=40)
def a_tool_call_as_the_client_sees_it(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    exchange(world, session, use("mcp_demo_say", {"text": "a"}))
    tool = session.tools()[0]
    tool.pop("toolCallId")
    text = '{"server":"demo","tool":"mcp_demo_say","result":{"content":[{"type":"text","text":"said a"}],"isError":false}}'
    equal(tool, {"history": ["pending", "in_progress", "completed"], "name": "mcp_demo_say", "title": "say", "kind": "other", "status": "completed", "rawInput": {"text": "a"}, "_meta": {"vouy": {"toolCall": {"internal": False, "mcp": {"server": "demo", "tool": "say"}}}}, "content": [{"type": "content", "content": {"type": "text", "text": text}}]}, "the tool call")


@scenario("mcp", timeout=40)
def a_large_result_is_shortened(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    result = exchange(world, session, use("mcp_demo_large"))[0]
    expect(len(result) < 60000 and "row 0" in result, "the size of the result", f"{len(result)}: {result[:600]} ... {result[-600:]}")
    end = r"</tool_result_preview>\n<tool_result_handle>result-[0-9a-f]{64}\.txt</tool_result_handle>\nFull result is stored outside session JSON\. Use read_tool_result with this handle to inspect a byte range or literal query\.\s*"
    expect(re.search(end + r"\Z", result), "the result ends with a handle for the rest", result[-400:])


@scenario("mcp", timeout=40)
def cancel_ends_a_slow_tool(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    world.script(Reply(calls=Call(*use("mcp_demo_slow"), id="s")))
    turn = session.start(TASK)
    world.eventually(lambda: "tools/call" in [m.get("method") for m in log(world)], "the call to reach the server", 15)
    began = time.monotonic()
    session.cancel()
    equal(session.finish(turn)["stopReason"], "cancelled", "the turn is cancelled")
    expect(time.monotonic() - began < 5, "cancel is quick")
    contains(exchange(world, session, use("mcp_demo_say", {"text": "a"}), prompt=NEXT)[0], "said a", "the server still works")


@scenario("mcp", timeout=40)
def a_server_that_crashes_comes_back(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    results = exchange(world, session, use("mcp_demo_crash"), use("mcp_demo_say", {"text": "again"}))
    lacks(results[0], '"isError":false', "the crash is an error")
    contains(results[1], "said again", "the next call starts the server again")


@scenario("mcp", timeout=40)
def a_server_that_does_not_start(world):
    bad = {"name": "broken", "command": str(world.folder / "no-such-program"), "args": [], "env": []}
    session = open_session(world, "full-access", mcpServers=[bad, stdio(world)])
    results = exchange(world, session, ("toolbox", {"open": "broken"}), use("mcp_broken_say", {"text": "a"}), use("mcp_demo_say", {"text": "a"}))
    contains(results[2], "said a", "the other server works")
    equal(results[:2], ["Nothing named broken is in the toolbox menu. Use toolbox search to find it.", "MCP server 'broken' is unavailable: its command was not found"], "what the model hears")


@scenario("mcp", timeout=40)
def servers_end_with_the_engine(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    exchange(world, session, use("mcp_demo_say", {"text": "a"}))
    running = lambda: [line for _, line in world.leftovers() if "_mcp_server.py" in line]
    expect(running(), "the server runs")
    session.engine.close()
    world.eventually(lambda: not running(), "the end of the server")


@scenario("mcp", timeout=40)
def bad_servers_are_refused(world):
    engine = world.engine()
    start = lambda servers: engine.call("session/new", {"cwd": str(world.workspace), "mcpServers": servers}).get("error")
    errors = [start("x"), start([{"name": "a"}]), start([{"command": "/bin/true", "args": [], "env": []}]), start([stdio(world), stdio(world)]), start([{"type": "sse", "name": "s", "url": "http://127.0.0.1:1/", "headers": []}]), start([{"name": "rel", "command": "true", "args": [], "env": []}])]
    equal([e and (e["code"], e["message"]) for e in errors], [
        (-32602, "mcpServers must be an array"), (-32602, "Each stdio MCP server requires command"), (-32602, "Each MCP server requires name"),
        (-32602, "MCP server names must be unique: demo appears more than once"), None, (-32602, "MCP server command must be an absolute executable path"),
    ], "the refusals")


@scenario("mcp", timeout=40)
def project_servers_wait_for_approval(world):
    place(world, {".mcp.json": json.dumps({"mcpServers": {"demo": profile_stdio(world)}})})
    session = open_session(world, "full-access", **PROFILE)
    results = exchange(world, session, use("mcp_demo_say", {"text": "a"}))
    lacks(results[0], "said a", "a server of the project does not run on its own")
    equal(log(world), [], "it was not even started")


@scenario("mcp", timeout=40)
def the_mcp_command_edits_the_profile(world):
    told = []
    for words in (["add", "demo", "--", "python3", "x.py", "--a"], ["add", "--env", "A=1", "other", "--", "node"], ["add", "--no-login", "--header", "K=V", "web", "http://127.0.0.1:9/mcp"], ["add", "demo", "--", "true"], ["list"], ["remove", "demo"], ["remove", "demo"], ["add", "bad name", "--", "true"], ["nonsense"]):
        done = world.command("mcp", *words)
        told.append([done.returncode, done.stdout.replace(str(world.home), "{home}"), done.stderr.replace(str(world.home), "{home}")])
    equal(json.loads((world.home / ".vouy/mcp.json").read_text()), {"mcpServers": {"other": {"command": "node", "env": {"A": "1"}}, "web": {"type": "http", "url": "http://127.0.0.1:9/mcp", "headers": {"K": "V"}}}}, "the file")
    equal([line[0] for line in told], [0, 0, 0, 1, 0, 0, 1, 2, 2], "the exit statuses")
    equal([told[n][1] + told[n][2] for n in (0, 3, 5, 6)], [
        "Added demo to ~/.vouy/mcp.json.\n", "Couldn't add demo to ~/.vouy/mcp.json: that name is already in the file; remove it first.\n",
        "Removed demo from ~/.vouy/mcp.json.\n", "No MCP server named demo in ~/.vouy/mcp.json or .mcp.json.\n",
    ], "what the command says")
    contains(told[4][1], "demo   ~/.vouy/mcp.json  stdio      idle", "the table of servers")
    contains(told[7][2], "'bad name' can't be a server name: use letters, digits, '-' and '_'.", "a bad name")


@scenario("mcp", timeout=40)
def the_mcp_list_for_the_app(world):
    profile(world, demo=profile_stdio(world))
    done = world.command("mcp", "list", "--json", cwd=world.home)
    equal((done.returncode, parsed(done.stdout)), (0, {"servers": [{"name": "demo", "source": "profile", "file": str(world.home / ".vouy/mcp.json"), "transport": "stdio", "status": "idle", "login": None, "error": None, "tools_error": None, "tools_left_out": None, "tools": None}]}), "the list")
    equal(log(world), [], "listing starts no server")


@scenario("mcp", timeout=40)
def the_mcp_command_shows_a_server(world):
    profile(world, demo=profile_stdio(world))
    done = world.command("mcp", "show", "demo", "--json", cwd=world.home)
    shown = parsed(done.stdout or "{}")
    equal((done.returncode, {k: shown.get(k) for k in ("name", "source", "transport", "status", "error", "command")}), (0, {"name": "demo", "source": "profile", "transport": "stdio", "status": "ready", "error": None, "command": f"{python()} {PROGRAM}"}), "the server")
    equal([t["name"] for t in shown["tools"]], ["say", "look", "fail", "refuse", "large", "slow", "structured", "crash"], "its tools")
