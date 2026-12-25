import random
import time

from lib import Call, Reply, contains, equal, expect, scenario

from ._bench import TASK, last_result, open_session, parsed

DETACHED = "(setsid sleep 71 &) ; touch up; sleep 72"
STUBBORN = "(setsid bash -c 'trap \"\" TERM INT HUP; while :; do sleep 1; done' &) ; touch up; sleep 73"
TIDY = "trap 'sleep 0.2; echo bye > bye; exit 0' TERM; touch up; while :; do sleep 0.05; done"


def begin(world, command, **more):
    session = open_session(world)
    world.script(Reply(calls=Call("shell", {"command": command, **more}, id="s")), Reply(text="done"))
    turn = session.start(TASK)
    session.engine.until(lambda: (world.workspace / "up").exists(), "the command")
    time.sleep(0.2)
    return session, turn


def nothing_left(world, engine=None):
    until = time.monotonic() + 4
    while time.monotonic() < until:
        left = [one for one in world.leftovers() if engine is None or one[0] != engine.pid]
        if not left:
            return
        time.sleep(0.05)
    equal(left, [], "programs that still run")


@scenario("session", timeout=60)
def quick_stops_never_spoil_a_chat(world):
    world.provider.when(lambda request: True, lambda request: Reply(text="fine"))
    for seed in range(4):
        chance = random.Random(seed)
        session = open_session(world)
        for number in range(60):
            turn = session.start(f"Please do job number {number} of the work")
            time.sleep(chance.random() * 0.012)
            session.cancel()
            expect(session.finish(turn)["stopReason"] in ("end_turn", "cancelled"), "how the turn ends")
        equal(session.ask(TASK)["stopReason"], "end_turn", "the turn after the stops")


@scenario("tools", timeout=30)
def a_stop_ends_programs_that_left_the_command(world):
    session, turn = begin(world, DETACHED)
    session.cancel()
    equal(session.finish(turn)["stopReason"], "cancelled", "how the turn ends")
    nothing_left(world, session.engine)


@scenario("tools", timeout=30)
def a_deadline_ends_programs_that_left_the_command(world):
    session, turn = begin(world, DETACHED, timeout_ms=1000)
    session.finish(turn)
    nothing_left(world, session.engine)


@scenario("tools", timeout=30)
def closing_ends_programs_that_left_the_command(world):
    session, _ = begin(world, STUBBORN)
    session.engine.close()
    nothing_left(world)


@scenario("tools", timeout=30)
def a_killed_engine_leaves_no_programs(world):
    session, _ = begin(world, DETACHED)
    session.engine.kill()
    nothing_left(world)


@scenario("tools", timeout=30)
def a_service_started_apart_lives_on(world):
    session = open_session(world)
    world.script(Reply(calls=Call("shell", {"command": "setsid sleep 74 >/dev/null 2>&1 & sleep 0.2; echo up"}, id="s")), Reply(text="done"))
    session.ask(TASK)
    contains(parsed(last_result(world.provider.requests[-1]))["output_delta"], "up", "the output")
    expect(any("sleep 74" in name for _, name in world.leftovers()), "the service still runs")


@scenario("tools", timeout=30)
def a_stopped_command_can_clean_up(world):
    session, turn = begin(world, TIDY)
    session.cancel()
    session.finish(turn)
    equal((world.workspace / "bye").read_text(), "bye\n", "what the command wrote at its end")
