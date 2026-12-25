import copy
import json
from pathlib import Path

from lib import DEFAULT_CLIENT, equal, scenario

from .mcp import exchange, log, open_session, python, use

ASKER = str(Path(__file__).parent / "_mcp_asker.py")
NAME = {"message": "Name?", "requestedSchema": {"type": "object", "properties": {"name": {"type": "string", "minLength": 2}}, "required": ["name"]}}
TEAM = {
    "message": "Which team?",
    "requestedSchema": {
        "$schema": "x",
        "type": "object",
        "properties": {"team": {"type": "string", "enum": ["a", "b"], "enumNames": ["A", "B"]}, "count": {"type": "integer", "minimum": 1, "maximum": 5}},
        "required": ["team"],
    },
}
SECRET = {"message": "Key?", "requestedSchema": {"type": "object", "properties": {"apiKey": {"type": "string"}}}}
NESTED = {"message": "Odd", "requestedSchema": {"type": "object", "properties": {"x": {"type": "object"}}}}
BOB = {"action": "accept", "content": {"name": "Bob"}}
NOTICE = "MCP server 'demo' asked for input, and vouy declined it: %s."
CANNOT = "MCP server 'demo' ended the call: the server asked for input vouy can't give."
BOTH = {"form": {}, "url": {}}


def link(url="https://example.test/a?b=1", **more):
    return {"mode": "url", "message": "Open it", "url": url, **more}


def ask(world, answers, modes=BOTH, modern=False, version=None, **arguments):
    client = copy.deepcopy(DEFAULT_CLIENT)
    client["clientCapabilities"]["elicitation"] = modes
    settings = {"SERVER_LOG": str(world.folder / "demo.log")}
    if modern:
        settings["SERVER_MODERN"] = "1"
    if version:
        settings["SERVER_VERSION"] = version
    server = {"name": "demo", "command": python(), "args": [ASKER], "env": [{"name": k, "value": v} for k, v in settings.items()]}
    session = open_session(world, "full-access", client=client, mcpServers=[server])
    seen = []
    left = list(answers)

    def reply(params):
        seen.append(params)
        return left.pop(0)

    session.engine.answers["elicitation/create"] = reply
    text = exchange(world, session, use("mcp_demo_ask", arguments))[0]
    got = json.loads(json.loads(text)["result"]["content"][0]["text"]) if text.startswith("{") else text
    return session, seen, got


def opened(session):
    return [m["params"]["elicitationId"] for m in session.engine.received if m.get("method") == "elicitation/complete"]


@scenario("mcp")
def a_server_asks_with_a_form(world):
    session, seen, got = ask(world, [{"action": "accept", "content": {"team": "a", "count": 3}, "extra": 1}, {"action": "decline", "content": {"name": "no"}}], questions=[TEAM, NAME])
    equal(seen[0], {
        "sessionId": session.id,
        "toolCallId": seen[0]["toolCallId"],
        "mode": "form",
        "message": "vouy received a form request from MCP server demo. Which team?",
        "requestedSchema": {"type": "object", "properties": {"team": {"type": "string", "enum": ["a", "b"]}, "count": {"type": "integer", "minimum": 1, "maximum": 5}}, "required": ["team"]},
    }, "what the app was asked")
    equal(got, [{"result": {"action": "accept", "content": {"team": "a", "count": 3}}}, {"result": {"action": "decline"}}], "what the server got")
    equal(session.notices(), [], "the notices")
    hello = [m for m in log(world) if m.get("method") == "initialize"][0]
    equal(hello["params"]["capabilities"], {"elicitation": BOTH}, "what the server was told")


@scenario("mcp")
def a_new_server_asks_in_rounds(world):
    session, seen, got = ask(world, [BOB, {"action": "cancel"}], modern=True, rounds=[[NAME], [], [NAME, NAME]])
    equal(len(seen), 2, "the number of questions")
    equal(got, [{"q0": {"action": "cancel"}, "q1": {"action": "cancel"}}, "3"], "what the server got")
    calls = [m["params"] for m in log(world) if m.get("method") == "tools/call"]
    equal([c.get("inputResponses") for c in calls], [None, {"q0": BOB}, None, {"q0": {"action": "cancel"}, "q1": {"action": "cancel"}}], "the answers sent")
    equal([c.get("requestState") for c in calls], [None, "1", "2", "3"], "the states sent")


@scenario("mcp")
def a_server_that_asks_without_end(world):
    session, seen, got = ask(world, [], modern=True, rounds=[[]] * 12)
    equal(got, "MCP server 'demo' ended the call: the server asked for input too many times.", "what the server got")
    equal(len([m for m in log(world) if m.get("method") == "tools/call"]), 10, "the number of calls")


@scenario("mcp")
def a_server_asks_to_open_a_link(world):
    session, seen, got = ask(world, [{"action": "accept"}, {"action": "decline"}], questions=[link(elicitationId="E1"), link(elicitationId="E2")])
    equal(seen[0]["message"], "vouy received a URL request from MCP server demo for host example.test. Open it", "the message")
    equal(seen[0]["url"], "https://example.test/a?b=1", "the link")
    equal(got, [{"result": {"action": "accept"}}, {"result": {"action": "decline"}}], "what the server got")
    equal(opened(session), [seen[0]["elicitationId"]], "the links said to be opened")


@scenario("mcp")
def a_new_server_asks_to_open_a_link(world):
    session, seen, got = ask(world, [{"action": "accept"}], modern=True, questions=[link()])
    equal(got, [{"q0": {"action": "accept"}}, "1"], "what the server got")
    equal(opened(session), [seen[0]["elicitationId"]], "the links said to be opened")


@scenario("mcp")
def questions_that_vouy_declines(world):
    session, seen, got = ask(world, [], questions=[SECRET, link("http://example.test/x", elicitationId="E1")])
    equal(seen, [], "the questions")
    equal(got, [{"result": {"action": "decline"}}] * 2, "what the server got")
    equal(session.notices(), [NOTICE % "vouy can't show the form: it is invalid, has a field type vouy doesn't support, or asks for a secret"], "the notices")


@scenario("mcp")
def a_new_server_asks_for_an_unsafe_link(world):
    session, seen, got = ask(world, [], modern=True, questions=[link("http://example.test/x")])
    equal(got, CANNOT, "what the server got")
    equal(session.notices(), [NOTICE % "the link in it is not a safe web address"], "the notices")


@scenario("mcp")
def answers_that_do_not_fit_the_form(world):
    session, seen, got = ask(world, [{"action": "accept", "content": {"name": "x"}}, {"action": "accept"}], questions=[NAME, NAME])
    equal(got, [{"result": {"action": "decline"}}] * 2, "what the server got")
    equal(session.notices(), [NOTICE % "the answers did not fit the form"], "the notices")


@scenario("mcp")
def an_app_that_answers_with_nonsense(world):
    session, seen, got = ask(world, [{"action": "zap"}], questions=[NAME])
    equal(got, [{"result": {"action": "decline"}}], "what the server got")
    equal(session.notices(), [NOTICE % "it asks for input that vouy can't take here"], "the notices")


@scenario("mcp")
def questions_that_are_not_supported(world):
    session, seen, got = ask(world, [], modes={"form": {}}, questions=[NESTED, link(elicitationId="E1")])
    equal(got, [{"error": {"code": -32602, "message": "Unsupported elicitation"}}] * 2, "what the server got")
    equal(seen, [], "the questions")
    hello = [m for m in log(world) if m.get("method") == "initialize"][0]
    equal(hello["params"]["capabilities"], {"elicitation": {"form": {}}}, "what the server was told")


@scenario("mcp")
def an_app_without_questions(world):
    session, seen, got = ask(world, [], modes={}, questions=[NAME])
    equal(got, [{"error": {"code": -32602, "message": "Unsupported elicitation"}}], "what the server got")
    hello = [m for m in log(world) if m.get("method") == "initialize"][0]
    equal(hello["params"]["capabilities"], {}, "what the server was told")
