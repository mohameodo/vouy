import json
from pathlib import Path

from lib import Call, Reply, equal, scenario

from ._bench import open_session
from .mcp import PROGRAM, python


def _say(world, arguments):
    server = {"name": "demo", "command": python(), "args": [PROGRAM],
              "env": [{"name": "SERVER_LOG", "value": str(world.folder / "demo.log")}]}
    session = open_session(world, "full-access", mcpServers=[server])
    world.script(Reply(calls=Call("mcp_demo_say", arguments, id="c0")), Reply(text="done"))
    equal(session.ask("go")["stopReason"], "end_turn", "the turn ends")
    return [t for t in session.tools() if t["toolCallId"] == "c0"][0]["rawInput"]


@scenario("mcp", timeout=40)
def mcp_secret_argument_is_redacted_in_raw_input(world):
    raw = _say(world, {"apiKey": "SECRETVAL", "text": "hi"})
    equal(raw, {"apiKey": "[REDACTED]", "text": "hi"}, "a secret-named value is hidden in the shown input")


@scenario("mcp", timeout=40)
def mcp_nested_secret_argument_is_redacted(world):
    raw = _say(world, {"nested": {"password": "SECRETVAL"}})
    equal(raw, {"nested": {"password": "[REDACTED]"}}, "a nested secret-named value is hidden too")
