import json
import time

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from . import _routes
from .routes import FOLLOW, TASK, ended, newest, option, settled

OLD = _routes.GROK_TOKEN
NEW = "grok-token-renewed-987"
GRANT = {"access_token": NEW, "refresh_token": "refresh-2", "expires_in": 3600, "token_type": "Bearer"}


def opened(world, grant=(200, GRANT), account="acct_1", expired=False, model="grok-4.7", models=None):
    (world.workspace / "a.txt").write_text("alpha\nbeta\n")
    routes = _routes.open_routes(world, "grok", model, signed_in=("grok",))
    routes.renewals = []
    if models:
        routes.lists["/grok/models"] = models

    class Handler(_routes.RoutesHandler):
        provider = routes

        def do_POST(self):
            if self.path != "/grok/token":
                return super().do_POST()
            self.close_connection = True
            routes.renewals.append(self.rfile.read(int(self.headers["Content-Length"])).decode())
            time.sleep(0.1)
            self.whole(*grant, {})

    routes.server.RequestHandlerClass = Handler
    routes.lists["/grok/userinfo"] = (200, {"sub": account})
    root = f"http://127.0.0.1:{routes.port}/grok"
    world.environment.update({"VOUY_TEST_GROK_TOKEN_URL": f"{root}/token", "VOUY_TEST_GROK_USERINFO_URL": f"{root}/userinfo", "VOUY_TEST_GROK_REVOKE_URL": f"{root}/revoke"})
    if expired:
        saved = login(world)
        saved["expires_at_ms"] = int(time.time() * 1000) - 1000
        place(world).write_text(json.dumps(saved) + "\n")
    session = world.session()
    return routes, session


def place(world):
    return world.home / ".vouy" / "grok-auth.json"


def login(world):
    return json.loads(place(world).read_text())


def bearer(request):
    headers = request if isinstance(request, dict) else request.headers
    return headers.get("authorization")


@scenario("grok", 25)
def the_list_and_the_first_request(world):
    routes, session = opened(world)
    settled(session, 1)
    session.engine.until(lambda: option(newest(session), "effort"), "the efforts of the model")
    levels = option(newest(session), "effort")
    equal([o["value"] for o in levels["options"]], ["auto", "low", "high"], "the efforts")
    session.set("effort", "high")
    session.set("fast", "true")
    routes.script(Reply(text="Reading.", reasoning="Think", calls=[Call("read_file", {"path": "a.txt"})]), Reply(text=["It ", "holds ", "alpha."]))
    ended(session.ask(TASK))
    asked = {path: headers for path, _, headers in routes.asked}
    listed = asked["/grok/models"]
    equal([listed.get(k) for k in ("authorization", "x-xai-token-auth", "x-userid", "x-grok-client-version", "x-grok-client-identifier")], [f"Bearer {OLD}", "xai-grok-cli", "acct_1", "1.0.106", "vouy"], "the headers of the list")
    equal([asked["/grok/modalities"].get(k) for k in ("authorization", "x-xai-token-auth", "x-userid")], [f"Bearer {OLD}", None, None], "the headers of the second list")
    first, second = routes.requests
    names = ("authorization", "accept", "x-xai-token-auth", "x-authenticateresponse", "x-grok-client-version", "x-grok-client-identifier", "x-grok-model-override", "x-grok-user-id", "x-grok-conv-id")
    for request in routes.requests:
        equal([request.headers.get(k) for k in names], [f"Bearer {OLD}", "text/event-stream", "xai-grok-cli", "authenticate-response", "1.0.106", "vouy", "grok-4.7", "acct_1", session.id], "the headers of the request")
    body = first.body
    equal(list(body), ["model", "store", "stream", "instructions", "input", "tools", "tool_choice", "parallel_tool_calls", "include", "text", "reasoning", "service_tier", "max_output_tokens"], "the fields")
    equal([body[k] for k in ("model", "store", "stream", "tool_choice", "parallel_tool_calls", "include", "text", "reasoning", "service_tier", "max_output_tokens")], ["grok-4.7", False, True, "auto", True, ["reasoning.encrypted_content"], {"verbosity": "low"}, {"effort": "high", "summary": "auto"}, "priority", 30000], "the values")
    kinds = [i.get("type") for i in second.body["input"]]
    equal(kinds[-2:], ["function_call", "function_call_output"], "the call and its result")
    pieces = [u["content"]["text"] for u in session.updates("agent_message_chunk")]
    expect(len(pieces) >= 3, "the answer arrives in pieces", pieces)


@scenario("grok", 25)
def a_model_without_efforts(world):
    routes, session = opened(world, model="grok-4.5")
    settled(session, 1)
    levels = option(newest(session), "effort")
    expect(levels is None or [o["value"] for o in levels["options"]] == ["auto"], "no efforts are offered", levels)
    routes.script(Reply(text="Fine."))
    ended(session.ask(TASK))
    lacks(json.dumps({k: v for k, v in routes.requests[0].body.items() if k in ("reasoning", "service_tier", "max_output_tokens")}), "e", "nothing unknown is sent")


@scenario("grok", 25)
def an_old_login_is_renewed_once(world):
    routes, session = opened(world, expired=True)
    settled(session, 1)
    routes.script(Reply(text="Fine."), Reply(text="More."))
    ended(session.ask(TASK))
    ended(session.ask(FOLLOW))
    equal(routes.renewals, ["grant_type=refresh_token&client_id=b1a00492-073a-47ea-816f-4c329264a828&refresh_token=refresh-1"], "one renewal")
    equal([bearer(r) for r in routes.requests], [f"Bearer {NEW}"] * 2, "the new token is used")
    saved = login(world)
    equal((saved["access_token"], saved["refresh_token"], saved["account_id"]), (NEW, "refresh-2", "acct_1"), "the saved login")
    expect(saved["expires_at_ms"] > time.time() * 1000 + 3000000, "its end", saved["expires_at_ms"])


@scenario("grok", 25)
def a_refused_token_is_renewed_in_the_turn(world):
    routes, session = opened(world)
    settled(session, 1)
    routes.script(Reply(text="Reading.", calls=[Call("read_file", {"path": "a.txt"})]), Reply(status=401, message="expired"), Reply(text="It holds alpha."))
    ended(session.ask(TASK))
    equal(session.text(), "Reading.It holds alpha.", "the answer")
    equal([bearer(r) for r in routes.requests], [f"Bearer {OLD}", f"Bearer {OLD}", f"Bearer {NEW}"], "the tokens")
    equal(len(routes.renewals), 1, "one renewal")


@scenario("grok", 25)
def an_ended_login_asks_to_sign_in(world):
    routes, session = opened(world, grant=(400, {"error": "invalid_grant"}))
    settled(session, 1)
    routes.script(Reply(status=401, message="expired"))
    response = session.engine.response(session.start(TASK))
    said = json.dumps(response) + session.text()
    contains(said, "Grok subscription authentication failed", "the reason")
    lacks(said, OLD, "the token stays hidden")
    expect(not place(world).exists(), "the ended login is removed")


@scenario("grok", 25)
def an_outage_keeps_the_login(world):
    routes, session = opened(world, grant=(503, {"error": "busy"}))
    settled(session, 1)
    routes.script(Reply(status=401, message="expired"), Reply(text="Back."))
    session.engine.response(session.start(TASK))
    equal(login(world)["refresh_token"], "refresh-1", "the login stays")
    ended(session.ask(FOLLOW))
    contains(session.text(), "Back.", "the next prompt works")


@scenario("grok", 40)
def limits_wait_and_say_why(world):
    routes, session = opened(world)
    settled(session, 1)
    routes.script(Reply(status=429, message="slow down", headers={"Retry-After": "1"}), Reply(text="Fine."))
    began = time.monotonic()
    ended(session.ask(TASK))
    expect(time.monotonic() - began >= 0.9, "the wait that Grok asks for is kept", time.monotonic() - began)
    equal(session.text(), "Fine.", "the answer")
    routes.script(Reply(status=403, body={"error": f"You have run out of credits {OLD}"}))
    session.engine.response(session.start(FOLLOW))
    said = session.text()
    contains(said, "run out of credits", "the reason")
    lacks(said, OLD, "the token stays hidden")
    equal(len(routes.renewals), 0, "a limit renews nothing")


def lines(*events):
    return [f"event: {e['type']}\ndata: {json.dumps(e)}\n\n".encode() for e in ({**e, "sequence_number": i} for i, e in enumerate(events))]


def whole(**more):
    return {"id": "resp_1", "object": "response", "created_at": 1, "model": "grok-4.7", "store": False, "status": "in_progress", "output": [], "usage": None, "error": None, "incomplete_details": None, **more}


THOUGHT = {"id": "rs_1", "type": "reasoning", "status": "completed", "summary": [{"type": "summary_text", "text": "I read it."}], "encrypted_content": "c2VjcmV0"}
CALL = {"id": "fc_1", "type": "function_call", "status": "completed", "call_id": "call_1", "name": "read_file", "arguments": "{\"path\":\"a.txt\"}"}
SPENT = {"input_tokens": 100, "input_tokens_details": {"cached_tokens": 60}, "output_tokens": 20, "output_tokens_details": {"reasoning_tokens": 12}, "total_tokens": 120, "num_sources_used": 0, "num_server_side_tools_used": 0, "cost_in_usd_ticks": 12345}


def like_grok():
    return lines(
        {"type": "response.created", "response": whole()},
        {"type": "response.in_progress", "response": whole()},
        {"type": "response.output_item.added", "output_index": 0, "item": {"id": "rs_1", "type": "reasoning", "status": "in_progress", "summary": []}},
        {"type": "response.reasoning_summary_part.added", "item_id": "rs_1", "output_index": 0, "summary_index": 0, "part": {"type": "summary_text", "text": ""}},
        {"type": "response.reasoning_summary_text.delta", "item_id": "rs_1", "output_index": 0, "summary_index": 0, "delta": "I read "},
        {"type": "response.reasoning_summary_text.delta", "item_id": "rs_1", "output_index": 0, "summary_index": 0, "delta": "it."},
        {"type": "response.reasoning_summary_text.done", "item_id": "rs_1", "output_index": 0, "summary_index": 0, "text": "I read it."},
        {"type": "response.reasoning_summary_part.done", "item_id": "rs_1", "output_index": 0, "summary_index": 0, "part": {"type": "summary_text", "text": "I read it."}},
        {"type": "response.output_item.done", "output_index": 0, "item": THOUGHT},
        {"type": "response.output_item.added", "output_index": 1, "item": {**CALL, "status": "in_progress", "arguments": ""}},
        {"type": "response.function_call_arguments.delta", "item_id": "fc_1", "output_index": 1, "delta": CALL["arguments"]},
        {"type": "response.function_call_arguments.done", "item_id": "fc_1", "output_index": 1, "arguments": CALL["arguments"]},
        {"type": "response.output_item.done", "output_index": 1, "item": CALL},
        {"type": "response.completed", "response": whole(status="completed", output=[THOUGHT, CALL], usage=SPENT)},
    )


@scenario("grok", 25)
def thinking_goes_back_as_it_came(world):
    routes, session = opened(world)
    settled(session, 1)
    routes.script(Reply(raw=like_grok()), Reply(text="It holds alpha."), Reply(text="More."))
    ended(session.ask(TASK))
    equal("".join(u["content"]["text"] for u in session.updates("agent_thought_chunk")).strip(), "I read it.", "the thinking")
    equal(session.updates("usage_update")[0]["used"], 120, "the context in use")
    session.engine.close()
    ended(world.engine().load_session(session.id).ask(FOLLOW))
    for request in routes.requests[1:]:
        given = request.body["input"]
        at = next(i for i, item in enumerate(given) if item.get("type") == "reasoning")
        equal([given[at].get(k) for k in ("summary", "encrypted_content")], [THOUGHT["summary"], "c2VjcmV0"], "the thinking")
        equal([(i["type"], i["call_id"]) for i in given[at + 1:at + 3]], [("function_call", "call_1"), ("function_call_output", "call_1")], "the call and its result follow")


@scenario("grok", 40)
def a_reply_that_breaks_is_asked_again(world):
    routes, session = opened(world)
    settled(session, 1)
    routes.script(Reply(raw=like_grok()[:5], drop=True), Reply(text="Fine."))
    ended(session.ask(TASK))
    equal(session.text(), "Fine.", "the answer")
    equal(len(routes.requests), 2, "the requests")


@scenario("grok", 25)
def a_failure_inside_the_reply(world):
    routes, session = opened(world)
    settled(session, 1)
    bad = whole(status="failed", error={"code": "invalid_prompt", "message": f"The prompt {OLD} is not allowed"})
    routes.script(Reply(raw=lines({"type": "response.created", "response": whole()}, {"type": "response.failed", "response": bad})))
    response = session.engine.response(session.start(TASK))
    said = json.dumps(response) + session.text()
    contains(said, "is not allowed", "the reason")
    lacks(said, OLD, "the token stays hidden")


@scenario("grok", 25)
def an_expired_login_is_renewed_once_for_two_chats(world):
    routes, session = opened(world, expired=True)
    other = world.engine().new_session()
    settled(session, 1)
    settled(other, 1)
    routes.script(Reply(text="Fine."), Reply(text="Fine."))
    ended(session.ask(TASK))
    ended(other.ask(TASK))
    equal(len(routes.renewals), 1, "one renewal")
    equal([bearer(r) for r in routes.requests], [f"Bearer {NEW}"] * 2, "the tokens")


@scenario("grok", 25)
def a_list_that_fails_does_not_stop_the_chat(world):
    routes, session = opened(world, models=(503, {}))
    routes.script(Reply(text="Fine."))
    ended(session.ask(TASK))
    equal(session.text(), "Fine.", "the answer")
    lacks(json.dumps(list(routes.requests[0].body)), "reasoning", "the fields")


def listed(world, *words, models=None, signed_in=("grok",)):
    routes = _routes.open_routes(world, "grok", "grok-4.7", signed_in=signed_in)
    if models:
        routes.lists["/grok/models"] = models
    done = world.command("models", *words)
    return done.returncode, done.stdout, done.stderr


@scenario("grok", 25)
def the_models_command_asks_grok(world):
    equal(listed(world), (0, "[models] 2 available\n - grok-4.7 \u00b7 Grok subscription\n - grok-4.5 \u00b7 Grok subscription\n", ""), "the list")
    rows = [{"id": name, "source": "Grok subscription"} for name in ("grok-4.7", "grok-4.5")]
    code, out, _ = listed(world, "--json")
    equal((code, json.loads(out)), (0, {"kind": "models", "count": 2, "shown_count": 2, "more_count": 0, "private_models_hidden": False, "ids": ["grok-4.7", "grok-4.5"], "models": rows}), "the list as JSON")
    equal(listed(world, models=(401, {})), (1, "", "vouy models: could not list models: AuthenticationRejected\n"), "a refused login")
    equal(listed(world, models=(503, {})), (1, "", "vouy models: could not list models: Unavailable\n"), "an outage")
    code, out, _ = listed(world, "--json", models=(200, {"data": "x"}))
    equal((code, json.loads(out)["code"]), (1, "MalformedResponse"), "an odd answer")
    place(world).unlink()
    code, out, said = listed(world, signed_in=())
    equal((code, out, said.startswith("vouy models: could not list models: ")), (1, "", True), "without a login")
