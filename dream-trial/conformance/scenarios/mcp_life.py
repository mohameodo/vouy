import json
import os
import signal

from lib import Call, Failure, Reply, equal, expect, scenario

from ._bench import TASK, open_session, result_of
from .mcp import profile_stdio, stdio, use


def busy_engine(world, **environment):
    session = open_session(world, "full-access", mcpServers=[stdio(world, **environment)])
    world.script(
        Reply(calls=Call("shell", {"command": "echo up; exec sleep 300", "yield_time_ms": 250}, id="long")),
        Reply(calls=Call(*use("mcp_demo_say", {"text": "x"}), id="said")),
        Reply(text="done"),
    )
    equal(session.ask(TASK, timeout=20)["stopReason"], "end_turn", "the turn ends")
    expect("said x" in result_of(world, "said"), "the server works", result_of(world, "said"))
    world.eventually(lambda: any("sleep 300" in line for _, line in world.leftovers()), "the command runs")
    expect(any("_mcp_server.py" in line for _, line in world.leftovers()), "the server runs", world.leftovers())
    return session


def none_left(world, what):
    world.eventually(lambda: not world.leftovers(), f"{what}; still running: {world.leftovers()}", timeout=8)


def stopped_by(world, number):
    session = busy_engine(world)
    os.kill(session.engine.pid, number)
    status = session.engine.wait_exit(8, "after the signal")
    none_left(world, "nothing the engine started is left")
    return status


@scenario("mcp", timeout=40)
def a_polite_stop_ends_servers_and_commands(world):
    equal(stopped_by(world, signal.SIGTERM), -signal.SIGTERM, "the exit status")


@scenario("mcp", timeout=40)
def an_interrupt_ends_servers_and_commands(world):
    equal(stopped_by(world, signal.SIGINT), -signal.SIGINT, "the exit status")


@scenario("mcp", timeout=40)
def a_client_that_goes_away_ends_servers_and_commands(world):
    session = busy_engine(world)
    equal(session.engine.close(), 0, "the exit status")
    none_left(world, "nothing the engine started is left")


@scenario("mcp", timeout=40)
def a_client_that_goes_away_during_a_turn(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    world.script(Reply(calls=[Call("shell", {"command": "exec sleep 300", "yield_time_ms": 60000}, id="long"), Call(*use("mcp_demo_slow"), id="slow")]), Reply(text="done"))
    session.start(TASK)
    world.eventually(lambda: any("sleep 300" in line for _, line in world.leftovers()), "the command runs", timeout=10)
    session.engine.close()
    none_left(world, "nothing the engine started is left")


@scenario("mcp", timeout=40)
def a_stop_during_a_turn(world):
    session = open_session(world, "full-access", mcpServers=[stdio(world)])
    world.script(Reply(calls=Call("shell", {"command": "exec sleep 300", "yield_time_ms": 60000}, id="long")), Reply(text="done"))
    session.start(TASK)
    world.eventually(lambda: any("sleep 300" in line for _, line in world.leftovers()), "the command runs", timeout=10)
    os.kill(session.engine.pid, signal.SIGTERM)
    session.engine.wait_exit(8, "after the signal")
    none_left(world, "nothing the engine started is left")


@scenario("mcp", timeout=40)
def a_killed_engine_leaves_no_command(world):
    session = busy_engine(world)
    session.engine.kill()
    none_left(world, "nothing the engine started is left")


@scenario("mcp", timeout=40)
def a_stubborn_server_is_ended_too(world):
    ends = {}
    for name, end in {"signal": lambda e: (os.kill(e.pid, signal.SIGTERM), e.wait_exit(10)), "closed": lambda e: e.close(10), "killed": lambda e: e.kill()}.items():
        session = busy_engine(world, SERVER_STUBBORN="1")
        end(session.engine)
        try:
            none_left(world, name)
            ends[name] = "ended"
        except Failure:
            ends[name] = [line for _, line in world.leftovers()]
            for pid, _ in world.leftovers():
                os.kill(pid, signal.SIGKILL)
    equal(ends, {"signal": "ended", "closed": "ended", "killed": "ended"}, "what is left")


@scenario("mcp", timeout=40)
def a_stop_ends_what_the_ask_command_started(world):
    (world.home / ".vouy/mcp.json").write_text(json.dumps({"mcpServers": {"demo": profile_stdio(world, SERVER_STUBBORN="1")}}))
    ends = []
    for number in (signal.SIGTERM, signal.SIGINT):
        world.script(Reply(calls=Call(*use("mcp_demo_say", {"text": "x"}), id="said")), Reply(calls=Call("shell", {"command": "exec sleep 300", "yield_time_ms": 60000}, id="long")), Reply(text="done"))
        engine = world.engine(initialize=False, arguments=("ask", "--full-access", TASK))
        world.eventually(lambda: any("sleep 300" in line for _, line in world.leftovers()), "the command runs", timeout=12)
        expect(any("_mcp_server.py" in line for _, line in world.leftovers()), "the server runs", world.leftovers())
        os.kill(engine.pid, number)
        ends.append(engine.wait_exit(8, "after the signal"))
        none_left(world, "nothing the engine started is left")
        world.provider.replies.clear()
    equal(ends, [-signal.SIGTERM, -signal.SIGINT], "the exit statuses")
