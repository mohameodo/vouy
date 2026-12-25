import base64
import hashlib
import json
import time

from lib import Call, Reply, contains, equal, expect, scenario

from . import _routes
from ._bench import open_session, place
from .compaction import is_notes, notes
from .routes import FOLLOW, TASK, ended, ready

USED_UP = {"error": {"code": 429, "message": "You have reached your monthly allowance for gemini-4-neon"}}


def plan_login(world):
    key = base64.urlsafe_b64encode(hashlib.sha256(b"a key for tests").digest()).decode().rstrip("=")
    later = int(time.time()) + 86400
    account = {"subject": "1", "email": "a@b.example", "client_id": "c", "refresh_token": "r", "refresh_token_expires_at_s": later, "access_token": "google-token-0123456789", "access_token_expires_at_s": later, "dpop_private_key": key, "dpop_nonce": "n", "granted_scopes": ["openid", "https://www.googleapis.com/auth/generative-language.per-user-quota"]}
    folder = world.home / ".vouy"
    folder.mkdir(mode=0o700, exist_ok=True)
    path = folder / "google-auth.json"
    path.write_text(json.dumps({"schema_version": 1, "active_account_sub": "1", "accounts": {"1": account}}, separators=(",", ":")) + "\n")
    path.chmod(0o600)


def on_plan(world):
    plan_login(world)
    (world.workspace / "a.txt").write_text("alpha\n")
    routes = _routes.open_routes(world, "google", "gemini-4-neon", {"credential_source": "google_subscription"}, signed_in=())
    return routes, world.session()


@scenario("edges", timeout=30)
def plan_waits_after_unavailable(world):
    routes, session = on_plan(world)
    gone = Reply(status=503, body={"error": {"code": 503, "message": "The service is currently unavailable."}}, headers={"Retry-After": "9"})
    routes.script(gone, gone, Reply(text="Back again."))
    ended(session.ask(TASK))
    contains(session.text(), "Back again.", "the answer")
    turn = [r for r in routes.requests if TASK in r.raw.decode() and r.body.get("tools")]
    gaps = [b.at - a.at for a, b in zip(turn, turn[1:])]
    equal([round(g) for g in gaps[:2]], [2, 4], "the waits")


@scenario("edges", timeout=30)
def plan_gives_up_after_its_waits(world):
    routes, session = on_plan(world)
    routes.when(lambda r: True, Reply(status=504, body={"error": {"code": 504, "message": "Deadline."}}))
    end = session.ask(TASK)
    turn = [r for r in routes.requests if TASK in r.raw.decode() and r.body.get("tools")]
    equal((len(turn), end["stopReason"]), (3, "refusal"), "three tries and the end")
    contains(session.text(), "Gemini service error (HTTP 504); please retry.", "what the person reads")


@scenario("edges", timeout=30)
def used_up_plan_sends_only_for_the_person(world):
    routes, session = on_plan(world)
    spent = [True]
    routes.when(lambda r: spent[0], Reply(status=429, body=USED_UP))
    end = session.ask(TASK)
    equal(end["stopReason"], "refusal", "the first turn")
    contains(session.text(), "Monthly Google AI Ultra plan allowance used up. All Gemini models share it.", "what the person reads")
    count = len(routes.requests)
    session.ask(FOLLOW)
    equal(len(routes.requests), count + 1, "the person tries again with one request")
    spent[0] = False
    routes.script(Reply(calls=Call("read_file", {"path": "a.txt"}, id="c1")), Reply(text="It works again."))
    ended(session.ask(FOLLOW))
    contains(session.text(), "It works again.", "the allowance is back")


@scenario("edges", timeout=30)
def used_up_plan_stops_the_next_step(world):
    routes, session = on_plan(world)
    session.set("mode", "full-access")
    routes.when(lambda r: "BRIEF" in r.raw.decode() and "s1" not in r.raw.decode(), Reply(status=429, body=USED_UP, headers={"Retry-After": "7200"}, delay=0.4))
    routes.script(Reply(calls=Call("subagent", {"action": "message", "agent": "helper", "message": "BRIEF: look at a.txt"}, id="s1")), Reply(calls=Call("shell", {"command": "sleep 1"}, id="w1")))
    routes.when(lambda r: "w1" in r.raw.decode(), Reply(text="It works again."))
    session.ask(TASK)
    sent = [r for r in routes.requests if "w1" in r.raw.decode() and "Subagent report" not in r.raw.decode()]
    equal(sent, [], "the next step is not sent")
    contains(session.text(), "Monthly Google AI Ultra plan allowance used up; resets in", "what the person reads")
    ended(session.ask(FOLLOW))
    contains(session.text(), "It works again.", "the person's own try goes out")


from ._bench import open_session, place
from .compaction import asked_for_notes, is_notes, notes, rounds, work


TOO_LONG = Reply(status=400, body={"error": {"message": "This model's maximum context length is 8192 tokens.", "type": "invalid_request_error", "code": "context_length_exceeded"}})
NO_NOTES = Reply(status=400, body={"error": {"message": "no notes today", "type": "invalid_request_error"}})


def wants_notes(request):
    return "You write compaction notes" in request.raw.decode() or "Write only these notes" in request.raw.decode()


def filled(world, session, first, count, usage=None):
    ends = []
    for n in range(first, first + count):
        def used():
            return {"input": len(world.provider.requests[-1].raw) // usage, "output": 50} if usage else None

        world.script(lambda r, n=n: Reply(calls=Call("read_file", {"path": "a.txt"}, id=f"r{n}"), usage=used()), lambda r, n=n: Reply(text=f"Answer number {n} about apples{' pear' * 3000}", usage=used()))
        before = len(world.provider.requests)
        end = session.engine.response(session.start(f"{TASK} round {n}"), 15)
        world.provider.replies.clear()
        ends.append((end.get("error", {}).get("code") or end["result"]["stopReason"], sum(wants_notes(r) for r in world.provider.requests[before:])))
    return ends


def small_window(world):
    place(world, {"a.txt": "one\n"})
    world.configure(model={"context_window": 40000})


@scenario("edges", timeout=60)
def a_failed_compaction_ends_the_turn(world):
    small_window(world)
    broken = [True]
    world.provider.when(lambda r: broken[0] and wants_notes(r), NO_NOTES)
    world.provider.when(is_notes, notes)
    session = open_session(world, "full-access")
    ends = filled(world, session, 0, 9)
    equal(ends, [("end_turn", 0)] * 7 + [(-32603, 2)] * 2, "how the turns end and how often notes are asked for")
    broken[0] = False
    world.script(NO_NOTES, Reply(text="fine"))
    end = session.engine.response(session.start(f"{TASK} at last"), 15)
    expect(any("<compacted_conversation>" in r.raw.decode() for r in world.provider.requests[-2:]), "the next try compacts", end)
    contains(world.provider.requests[-1].raw.decode(), "at last", "the newest prompt")


@scenario("edges", timeout=30)
def too_long_with_nothing_to_compact(world):
    small_window(world)
    world.provider.when(lambda r: True, TOO_LONG)
    session = open_session(world, "full-access")
    equal(session.ask(TASK)["stopReason"], "refusal", "how the turn ends")
    equal(len(world.provider.requests), 1, "one request")
    contains(session.text(), "maximum context length is 8192 tokens", "the provider's own words")


def point_after_a_reload(name, usage, wanted):
    def run(world):
        small_window(world)
        world.provider.when(wants_notes, NO_NOTES)
        session = open_session(world, "full-access")
        filled(world, session, 0, wanted, usage)
        session.engine.close()
        again = world.engine().load_session(session.id)
        again.set("mode", "full-access")
        equal(filled(world, again, wanted, 1, usage), [(-32603, 2)], "the first turn after the reload compacts")

    run.__name__ = f"compaction_point_after_a_reload_{name}"
    scenario("edges", 60)(run)


point_after_a_reload("counted_high", 3, 4)
point_after_a_reload("not_counted", None, 7)


@scenario("edges", timeout=60)
def low_counts_move_the_point_after_a_reload(world):
    small_window(world)
    world.provider.when(wants_notes, NO_NOTES)
    session = open_session(world, "full-access")
    filled(world, session, 0, 7, 8)
    session.engine.close()
    again = world.engine().load_session(session.id)
    again.set("mode", "full-access")
    equal(filled(world, again, 7, 2, 8), [("end_turn", 0)] * 2, "the count of the provider still holds")
