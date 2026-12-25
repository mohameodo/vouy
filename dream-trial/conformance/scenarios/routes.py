import base64
import json
import time

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from . import _copilot, _routes

TASK = "Read the file a.txt in this folder and say what it holds"
FOLLOW = "Now go on with the next part of that same work"
PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
MODELS = {"gateway": "anthropic/claude-opus-5.5", "google": "gemini-4-neon", "codex": "gpt-6-sol", "grok": "grok-4.7"}
WINDOWS = {"gateway": 1000000, "google": 1048576, "codex": 272000, "grok": 500000}
PATHS = {"gateway": "/gateway/v4/ai/language-model", "google": "/google/v1beta/interactions", "codex": "/codex/responses", "grok": "/grok/responses"}


def every_route(timeout=25):
    def register(function):
        for provider in MODELS:
            def run(world, provider=provider):
                function(world, provider)

            run.__name__ = f"{function.__name__}_{provider}"
            scenario("routes", timeout)(run)
        return function

    return register


def ready(world, provider, model=None, **more):
    (world.workspace / "a.txt").write_text("alpha\nbeta\n")
    routes = _routes.open_routes(world, provider, model or MODELS[provider], **more)
    session = world.session()
    settled(session)
    return routes, session


def newest(session):
    updates = session.updates("config_option_update")
    return updates[-1]["configOptions"] if updates else session.opened["configOptions"]


def groups_of(options):
    model = next(o for o in options if o["id"] == "model")
    return {g["group"]: g["options"] for g in model["options"]}


def settled(session, count=4):
    session.engine.until(lambda: len(groups_of(newest(session))) >= count, "the model lists of the signed in providers")


def ended(result, reason="end_turn"):
    equal(result["stopReason"], reason, "the prompt ends with this stop reason")
    return result


def option(options, name):
    return next((o for o in options if o["id"] == name), None)


@every_route()
def tool_turn_with_a_picture(world, provider):
    routes, session = ready(world, provider)
    routes.script(Reply(text="Reading.", reasoning="Think", calls=[Call("read_file", {"path": "a.txt"})], usage={"input": 100, "output": 20}), Reply(text="It holds alpha."), Reply(text="More."))
    ended(session.ask([{"type": "text", "text": TASK}, {"type": "image", "mimeType": "image/png", "data": PNG}]))
    ended(session.ask(FOLLOW))
    equal(session.text(), "Reading.It holds alpha.More.", "the answers")
    equal([r.path for r in routes.requests], [PATHS[provider]] * 3, "the paths")
    first, second, third = [r.raw.decode() for r in routes.requests]
    contains(first, PNG, "the first request")
    contains(second, "1\\\\talpha" if "1\\\\talpha" in second else "1\\talpha", "the second request")
    contains(third, "It holds alpha.", "the third request")
    shown = session.updates("usage_update")
    equal((shown[0]["used"], shown[0]["size"]), (120, WINDOWS[provider]), "the context in use")


@scenario("routes", 25)
def lists_of_every_provider(world):
    routes, session = ready(world, "gateway")
    groups = groups_of(newest(session))
    equal(set(groups), {"gateway", "google", "codex", "grok"}, "the groups")
    names = [o["value"] for o in groups["codex"]]
    expect("codex/gpt-6-sol" in names and "codex/gpt-hidden" not in names, "a hidden model is not offered", names)
    names = [o["value"] for o in groups["gateway"]]
    expect(not any("embedding" in n for n in names), "only language models are offered", names)
    names = [o["value"] for o in groups["grok"]]
    expect("grok/grok-chat" not in names, "only models of the Responses API are offered", names)


@scenario("routes", 25)
def fast_mode_and_effort(world):
    routes, session = ready(world, "codex")
    options = newest(session)
    expect(option(options, "effort"), "the model has efforts", options)
    changed = session.set("effort", "high")["configOptions"]
    equal(option(changed, "effort")["currentValue"], "high", "the effort")
    fast = option(changed, "fast")
    expect(fast, "the model has a fast mode", changed)
    session.set("fast", "true")
    routes.script(Reply(text="Done."))
    ended(session.ask(TASK))
    body = routes.requests[0].body
    equal(body["reasoning"]["effort"], "high", "the effort in the request")
    equal(body.get("service_tier"), "priority", "the service tier")


@scenario("routes", 25)
def gateway_body(world):
    routes, session = ready(world, "gateway")
    routes.script(Reply(text="Done."))
    ended(session.ask(TASK))
    request = routes.requests[0]
    equal(request.headers.get("ai-language-model-id"), MODELS["gateway"], "the model header")
    equal(request.headers.get("authorization"), f"Bearer {_routes.GATEWAY_KEY}", "the key")
    body = request.body
    marked = [m for m in body["prompt"] if m["role"] == "system" and m.get("providerOptions")]
    expect(marked, "a system message is marked for the cache", body["prompt"][:1])
    names = [t.get("name") for t in body["tools"]]
    expect("exa_search" in names, "the search tool of the gateway is offered", names)


@scenario("routes", 25)
def gateway_search(world):
    routes, session = ready(world, "gateway")
    found = {"results": [{"title": "Zig news", "url": "https://ziglang.org/news", "highlights": ["x"]}]}
    routes.script(Reply(raw=_routes.search_events("zig news", found, "Found it.")), Reply(text="Second."))
    ended(session.ask("What is new in the Zig language this month, search the web"))
    equal(session.text(), "Found it.", "the answer")
    card = [u for u in session.updates("tool_call") if u["title"] == "Searching web"]
    equal(len(card), 1, "one card for the search")
    ends = [u for u in session.updates("tool_call_update") if u["toolCallId"] == card[0]["toolCallId"]]
    equal(ends[-1]["status"], "completed", "the search ends")
    ended(session.ask(FOLLOW))
    prompt = json.dumps(routes.requests[1].body["prompt"])
    contains(prompt, "ziglang.org/news", "the next request holds the search result")
    contains(prompt, '"tool-call"', "the next request holds the search call")


@scenario("routes", 25)
def gateway_search_unfinished(world):
    routes, session = ready(world, "gateway")
    cut = [
        {"type": "stream-start", "warnings": []},
        {"type": "tool-input-start", "id": "srv_1", "toolName": "exa_search", "providerExecuted": True},
        {"type": "tool-call", "toolCallId": "srv_1", "toolName": "exa_search", "input": "{\"query\":\"x\"}", "providerExecuted": True},
        {"type": "finish", "finishReason": {"unified": "stop", "raw": "stop"}, "usage": {"inputTokens": {"total": 5}, "outputTokens": {"total": 1}}},
        "[DONE]",
    ]
    routes.script(Reply(raw=_routes.gateway_lines(*cut)))
    response = session.engine.response(session.start(TASK))
    expect("error" in response or response["result"]["stopReason"] == "refusal", "a search without its result does not pass as a reply", response)


@every_route()
def refused_key_names_the_sign_in(world, provider):
    routes, session = ready(world, provider)
    routes.script(*[Reply(status=401, message="bad key")] * 3)
    ended(session.ask(TASK), "refusal")
    contains(session.text(), "HTTP 401", "the refusal")
    if provider != "google":
        contains(session.text(), "authentication failed", "the refusal")


def google_error(code, message, **detail):
    kind = detail.pop("kind", None)
    more = {"details": [{"@type": f"type.googleapis.com/google.rpc.{kind}", **detail}]} if kind else {}
    return Reply(status=code, body={"error": {"code": code, "message": message, **more}})


def google_words(name, reply, words, stop="refusal"):
    def run(world):
        routes, session = ready(world, "google")
        routes.script(reply)
        ended(session.ask(TASK), stop)
        contains(session.text(), words, "the refusal")
        equal(len(routes.requests), 1, "the request is sent once")

    run.__name__ = f"google_words_{name}"
    scenario("routes", 25)(run)


google_words("bad_key", google_error(400, "API key not valid. Please pass a valid API key."), "Google refused this Gemini API key. Paste a valid key: vouy login google --api-key.", "end_turn")
google_words("forbidden", google_error(403, "denied"), "Google refused this Gemini API key (HTTP 403). denied")
google_words("disabled", google_error(403, "off", kind="ErrorInfo", reason="SERVICE_DISABLED"), "Generative Language API is disabled for this Google project.")
google_words("location", google_error(400, "User location is not supported for the API use."), "Gemini API is not available in your current location.")
google_words("not_found", google_error(404, "gone"), "Gemini endpoint or project is not allowlisted (HTTP 404).")
google_words("daily_limit", google_error(429, "You have reached today's allowance for gemini-4-neon", kind="RetryInfo", retryDelay="7200s"), "Daily limit reached for gemini-4-neon; resets in 2 h. Switch models or try again after reset.")
google_words("no_quota", google_error(429, "Quota", kind="QuotaFailure", violations=[{"quotaId": "X", "quotaValue": "0"}]), "This Gemini model is unavailable on this route. Switch to a supported Gemini model.")


@scenario("routes", 25)
def slow_lists_do_not_hold_the_session(world):
    routes = _routes.open_routes(world, "gateway", MODELS["gateway"])
    lists = dict(routes.lists)

    class Slow(dict):
        def __getitem__(self, name):
            time.sleep(1.5)
            return lists[name]

    routes.lists = Slow(lists)
    engine = world.engine()
    began = time.monotonic()
    session = engine.new_session()
    expect(time.monotonic() - began < 1.2, "the session opens before the lists arrive", time.monotonic() - began)
    settled(session)


@scenario("routes", 25)
def no_credential_is_told(world):
    _routes.open_routes(world, "google", MODELS["google"], signed_in=())
    engine = world.engine(initialize=False)
    engine.refused("initialize", {"protocolVersion": 1, "clientCapabilities": {}}, code=-32600)


def copilot_turn(world, model, answers=None, replies=(), effort=None):
    (world.workspace / "a.txt").write_text("alpha\nbeta\n")
    copilot = _copilot.open_copilot(world, model)
    copilot.answers.update(answers or {})
    session = world.session()
    if effort:
        session.set("effort", effort)
    copilot.script(*(replies or [Reply(text="Reading.", calls=[Call("read_file", {"path": "a.txt"})]), Reply(text="Done.")]))
    return copilot, session


def copilot_route(name, model, path, fields):
    def run(world):
        copilot, session = copilot_turn(world, model, effort="high")
        ended(session.ask(TASK))
        equal(session.text(), "Reading.Done.", "the answer")
        equal([r.path for r in copilot.requests], [path] * 2, "the endpoint of the model")
        equal([r.headers.get("x-initiator") for r in copilot.requests], ["user", "agent"], "who started each request")
        equal(copilot.paths(), ["/models"], "the model list is read once")
        for key, value in fields.items():
            equal(copilot.requests[0].body.get(key), value, f"the field {key}")

    run.__name__ = f"copilot_{name}_model"
    scenario("routes", 25)(run)


copilot_route("chat", "chat-x", "/chat/completions", {"reasoning_effort": "high"})
copilot_route("responses", "gpt-x", "/responses", {"reasoning": {"effort": "high", "summary": "auto"}, "include": ["reasoning.encrypted_content"]})
copilot_route("messages", "claude-x", "/v1/messages", {"thinking": {"type": "adaptive"}, "output_config": {"effort": "high"}})


@scenario("routes", 25)
def copilot_auto_keeps_its_session(world):
    copilot, session = copilot_turn(world, "auto", {"/auto": _copilot.chosen("gpt-x")}, [Reply(text="One."), Reply(text="Two.")])
    ended(session.ask(TASK))
    ended(session.ask(FOLLOW))
    equal(copilot.paths(), ["/auto", "/models"], "one Auto session serves both turns")
    equal(json.loads(copilot.asked[0][2])["tier"], "balance", "the tier")
    contains(json.loads(copilot.asked[0][2])["prompt"], TASK, "the prompt")
    for request in copilot.requests:
        equal((request.path, request.body["model"], request.headers.get("copilot-session-token")), ("/responses", "gpt-x", "session-token-1"), "the chosen model and its token")


@scenario("routes", 25)
def copilot_auto_falls_back(world):
    copilot, session = copilot_turn(world, "auto", {"/models/session": _copilot.chosen("claude-x")}, [Reply(text="One.")])
    ended(session.ask(TASK))
    equal(copilot.paths()[:2], ["/auto", "/models/session"], "the older call follows")
    equal(copilot.requests[0].body["model"], "claude-x", "the model")
    lacks(session.text(), "session-token", "the token stays hidden")


@scenario("routes", 25)
def copilot_without_auto_uses_an_included_model(world):
    copilot, session = copilot_turn(world, "auto", {}, [Reply(text="One.")])
    ended(session.ask(TASK))
    equal(copilot.paths(), ["/auto", "/models/session", "/models"], "every way is tried")
    equal((copilot.requests[0].path, copilot.requests[0].body["model"]), ("/chat/completions", "chat-x"), "the model of the plan")
    equal(copilot.requests[0].headers.get("copilot-session-token"), None, "no session token")


@scenario("routes", 25)
def copilot_refusal_ends_the_auto_session(world):
    copilot, session = copilot_turn(world, "auto", {"/auto": _copilot.chosen("gpt-x")}, [Reply(status=403, message="this is not allowed"), Reply(text="Two.")])
    ended(session.ask(TASK), "refusal")
    ended(session.ask(FOLLOW))
    equal(copilot.paths().count("/auto"), 2, "a refusal asks for a new session")


def picture_call(world, sees):
    (world.workspace / "p.png").write_bytes(base64.b64decode(PNG))
    world.configure(model={"supports_vision": sees})
    world.script(Reply(calls=[Call("read_file", {"path": "p.png"})]), Reply(text="Done."), Reply(text="More."))
    session = world.session()
    ended(session.ask(TASK))
    ident = session.id
    session.engine.close()
    ended(world.engine().load_session(ident).ask(FOLLOW))
    results = [r["data"] for r in world.records(ident) if r.get("type") == "tool_result"]
    tools = [next(m["content"] for m in r.body["messages"] if m["role"] == "tool") for r in world.provider.requests[1:3]]
    return results[0]["tool_image_handle"], tools, world.provider.requests[2].body["messages"]


@scenario("routes", 25)
def tool_picture_is_kept_for_later(world):
    handle, tools, messages = picture_call(world, True)
    expect((handle or "").startswith("image-result-"), "the log names the picture", handle)
    expect(tools[0].startswith(f"Saved images: {handle}. Use read_tool_result with this handle to load them again.\n<path>p.png</path>"), "the handle is told", tools[0])
    expect(tools[1].startswith("<path>p.png</path>"), "a loaded session tells no handle", tools[1])
    contains(json.dumps(messages), PNG, "a loaded session sends the picture again")


@scenario("routes", 25)
def tool_picture_for_a_blind_model(world):
    handle, tools, messages = picture_call(world, False)
    for text, saved in zip(tools, (f"Saved images: {handle}. Use read_tool_result with this handle to load them again.\n", "")):
        contains(text, f"switch to a vision-capable model.]\n{saved}<path>p.png</path>", "why the picture was not sent")
    lacks(json.dumps(messages), PNG, "no picture is sent")


EFFORTS = {
    "openai-chat-completions": {"reasoning_effort": "high"},
    "openai-responses": {"reasoning": {"effort": "high"}},
    "anthropic-messages": {"thinking": {"type": "enabled", "budget_tokens": 2048}},
}


def effort_of(protocol, fields):
    def run(world):
        world.configure(protocol, model={"max_output_tokens": 5000, "reasoning_efforts": {"high": fields}, "request": {"temperature": 0.5}})
        world.script(Reply(text="One."))
        session = world.session()
        session.set("effort", "high")
        ended(session.ask(TASK))
        body = world.provider.requests[0].body
        for name, value in {**fields, "temperature": 0.5}.items():
            sent = body.get(name)
            equal({k: sent.get(k) for k in value} if isinstance(value, dict) and isinstance(sent, dict) else sent, value, name)

    run.__name__ = f"connection_effort_{protocol.replace('-', '_')}"
    scenario("routes", 25)(run)


for protocol, fields in EFFORTS.items():
    effort_of(protocol, fields)


@scenario("routes", 25)
def google_bad_key_keeps_the_turn(world):
    routes, session = ready(world, "google")
    routes.script(Reply(status=400, body={"error": {"code": 400, "message": "API key not valid."}}), Reply(text="Second."), Reply(text="Third."))
    ended(session.ask(TASK))
    ended(session.ask(FOLLOW))
    ident = session.id
    session.engine.close()
    ended(world.engine().load_session(ident).ask("And one more part of that same work"))
    for request in routes.requests[1:3]:
        for words in (TASK, "The previous response ended before completion.", "<turn_aborted>", FOLLOW):
            contains(request.raw.decode(), words, "the failed turn stays in the talk")
    ends = [r["reason"] for r in world.records(ident) if r["kind"] == "turn_interrupted"]
    equal(ends, ["failed"], "how the log ends the turn")


@scenario("routes", 25)
def gateway_search_after_a_reload(world):
    routes, session = ready(world, "gateway")
    found = {"results": [{"title": "Zig news", "url": "https://ziglang.org/news", "highlights": ["x"]}]}
    routes.script(Reply(raw=_routes.search_events("zig news", found, "Found it.")), Reply(text="Second."))
    ended(session.ask("What is new in the Zig language this month, search the web"))
    kinds = [r.get("type") for r in world.records(session.id) if r["kind"] == "item"]
    equal(kinds.count("recovery"), 2, "one mark before the request and one after it")
    session.engine.close()
    loaded = world.engine().load_session(session.id)
    cards = [(u["name"], u["title"], u["kind"], u["rawInput"]) for u in loaded.updates("tool_call")]
    equal(cards, [("web_search", "Searching zig news", "search", {"query": "zig news"})], "the card of the search")
    ended(loaded.ask(FOLLOW))
    contains(json.dumps(routes.requests[1].body["prompt"]), "ziglang.org/news", "the next request holds the result")


REFUSED_UPDATE = {"error": {"message": "No.", "type": "AI_UnsupportedFunctionalityError", "param": {"functionality": "Message-level reasoningEffortUpdate"}}}


def effort_messages(request):
    prompt = request.body["prompt"]
    said = []
    for at, message in enumerate(prompt):
        level = message.get("providerOptions", {}).get("openai", {}).get("reasoningEffortUpdate")
        if level:
            equal((message["role"], message["content"], prompt[at + 1]["role"]), ("system", "", "user"), "an effort message stands before its turn")
            said.append(level)
    return request.body.get("reasoning"), said


@scenario("routes", 25)
def gateway_effort_changes_go_as_messages(world):
    routes, session = ready(world, "gateway", "openai/gpt-6-sol")
    session.set("effort", "high")
    routes.script(Reply(text="One."), Reply(text="Two."), Reply(text="Three."), Reply(text="Four."), Reply(text="Five."))
    ended(session.ask(TASK))
    session.set("effort", "low")
    ended(session.ask(FOLLOW))
    ended(session.ask(FOLLOW))
    session.set("effort", "auto")
    ended(session.ask(FOLLOW))
    equal([effort_messages(r) for r in routes.requests], [("high", []), ("high", ["low"]), ("high", ["low"]), ("high", ["low", "medium"])], "the first effort stays")
    session.engine.close()
    ended(world.engine().load_session(session.id).ask(FOLLOW))
    equal(effort_messages(routes.requests[4])[1][:2], ["low", "medium"], "a loaded session sends the same messages")
    saved = [r["data"] for r in world.records(session.id) if r.get("type") == "turn_effort"]
    equal(saved[:4], [{"effort": "high"}, {"effort": "low", "update": "low"}, {"effort": "low"}, {"effort": "auto", "update": "medium"}], "the log")


@scenario("routes", 25)
def gateway_effort_message_refused(world):
    routes, session = ready(world, "gateway", "openai/gpt-6-sol")
    session.set("effort", "high")
    routes.script(Reply(text="One."), Reply(status=400, body=REFUSED_UPDATE), Reply(text="Two."), Reply(text="Three."))
    ended(session.ask(TASK))
    session.set("effort", "low")
    ended(session.ask(FOLLOW))
    ended(session.ask(FOLLOW))
    equal([effort_messages(r) for r in routes.requests], [("high", []), ("high", ["low"]), ("low", []), ("high", ["low"])], "one request goes without the messages")
    states = [u["_meta"]["vouy"]["modelResponseRecovery"] for u in session.updates("session_info_update") if "modelResponseRecovery" in u.get("_meta", {}).get("vouy", {})]
    equal([s and (s["state"], s["cause"]) for s in states], [("retrying", "rejected"), None, ("recovered", "rejected")], "what the client is told")


def turns_after_compaction(world, provider, model):
    routes, session = ready(world, provider, model)
    routes.script(*[Reply(text=f"Answer {n}.") for n in range(5)])
    for n in range(4):
        ended(session.ask(f"{FOLLOW} {n}"))
    ended(session.ask("/compact"))
    ended(session.ask(TASK))
    body = routes.requests[-1].body
    return [m for m in body.get("prompt") or body["input"] if m.get("role") == "assistant"]


@scenario("routes", 25)
def compaction_keeps_no_bound_thinking(world):
    equal(turns_after_compaction(world, "gateway", "openai/gpt-6-sol"), [], "no turn follows the summary")


@scenario("routes", 25)
def compaction_keeps_turns_of_other_models(world):
    expect(turns_after_compaction(world, "gateway", "openai/gpt-5.6-sol") != [], "the newest turns follow the summary")
