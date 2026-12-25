import json

from lib import DEFAULT_CLIENT, PROTOCOLS, Call, Reply, contains, equal, expect, lacks, scenario

TASK = "Read the file a.txt in this folder and write"
FOLLOW = "Now go on with the next part of that same work"
SHORT = {"openai-chat-completions": "chat", "openai-responses": "responses", "anthropic-messages": "anthropic"}
CHAT, RESPONSES, ANTHROPIC = PROTOCOLS
INTERNAL_ERROR, INVALID_REQUEST = -32603, -32600


def every_protocol(timeout=20):
    def register(function):
        for protocol in PROTOCOLS:
            def run(world, protocol=protocol):
                function(world, protocol)

            run.__name__ = f"{function.__name__}_{SHORT[protocol]}"
            scenario("provider", timeout)(run)
        return function

    return register


def ended(result, reason="end_turn"):
    equal(result["stopReason"], reason, "the prompt ends with this stop reason")
    return result


def ready(world, protocol=CHAT, **connection):
    (world.workspace / "a.txt").write_text("alpha\nbeta\n")
    world.configure(protocol, **connection)
    return world.session()


def recoveries(session):
    found = [(u.get("_meta") or {}).get("vouy", {}) for u in session.updates("session_info_update")]
    return [entry["modelResponseRecovery"] for entry in found if entry.get("modelResponseRecovery")]


def model_calls(world, session):
    seen = {}
    for record in world.records(session.id):
        if record.get("type") == "model_call":
            seen[json.dumps(record["data"], sort_keys=True)] = record["data"]
    return list(seen.values())


@every_protocol()
def text(world, protocol):
    session = ready(world, protocol)
    world.script(Reply(text=["Hello ", "wörld 🎉 ", "again"]))
    ended(session.ask(TASK))
    equal(session.text(), "Hello wörld 🎉 again", "the answer")
    request = world.provider.requests[0]
    path = {CHAT: "/v1/chat/completions", RESPONSES: "/v1/responses", ANTHROPIC: "/v1/messages"}[protocol]
    equal(request.path, path, "the request path")
    equal((request.body["model"], request.body["stream"]), ("fake-model", True), "model and stream")
    equal(request.headers.get("accept"), "text/event-stream", "the accept header")
    equal(request.headers.get("content-type"), "application/json", "the content type")
    expect(request.headers.get("user-agent", "").startswith("vouy/"), "the user agent", request.headers)
    expect("authorization" not in request.headers, "no key is sent without one", list(request.headers))
    if protocol == CHAT:
        equal(request.body["stream_options"], {"include_usage": True}, "chat asks for usage")
        equal(request.messages[-1], {"role": "user", "content": TASK}, "the prompt")
        expect("max_tokens" not in request.body, "no output limit", request.body.get("max_tokens"))
    if protocol == RESPONSES:
        equal(request.body["store"], False, "responses are not stored")
        equal(request.messages[-1], {"role": "user", "content": [{"type": "input_text", "text": TASK}]}, "the prompt")
        expect("instructions" not in request.body, "the system text travels in the input")
    if protocol == ANTHROPIC:
        equal(request.headers.get("anthropic-version"), "2023-06-01", "the version header")
        equal(request.body["max_tokens"], 16384, "the output limit")
        equal(request.messages[-1]["content"][-1]["text"], TASK, "the prompt")
        expect(request.body["system"], "the system text has its own field")


@every_protocol()
def reasoning(world, protocol):
    session = ready(world, protocol)
    world.script(Reply(reasoning=["Let me ", "think."], text="The answer is four."))
    ended(session.ask(TASK))
    equal(session.thoughts(), "Let me think.", "the thoughts")
    equal(session.text(), "The answer is four.", "the answer holds no thoughts")
    kinds = [u["sessionUpdate"] for u in session.updates() if u["sessionUpdate"].startswith("agent_")]
    equal(kinds[0], "agent_thought_chunk", "thoughts come first")


@every_protocol()
def tool_call_in_fragments(world, protocol):
    session = ready(world, protocol)
    call = Call("read_file", {"path": "a.txt"}, id="call_abc", pieces=9)
    world.script(Reply(reasoning="I need the file.", text="Reading it now. ", calls=call), Reply(text="It says alpha."))
    ended(session.ask(TASK))
    tool = session.tools()[0]
    equal((tool["toolCallId"], tool["name"], tool["kind"], tool["rawInput"]), ("call_abc", "read_file", "read", {"path": "a.txt"}), "the call")
    equal(tool["history"], ["pending", "in_progress", "completed"], "the states of the call")
    contains(tool["content"], "alpha", "the output")
    messages = world.provider.requests[1].messages
    if protocol == CHAT:
        equal(messages[-2]["role"], "assistant", "the call is an assistant message")
        equal(messages[-2]["content"], "Reading it now. ", "with its text")
        sent = messages[-2]["tool_calls"][0]
        equal((sent["id"], sent["type"], sent["function"]["name"], json.loads(sent["function"]["arguments"])), ("call_abc", "function", "read_file", {"path": "a.txt"}), "the call in the history")
        equal((messages[-1]["role"], messages[-1]["tool_call_id"]), ("tool", "call_abc"), "the result")
        contains(messages[-1]["content"], "alpha", "the result text")
        equal(messages[-2].get("reasoning_content"), "I need the file.", "the thoughts go back")
    if protocol == RESPONSES:
        equal([m["type"] for m in messages[-3:]], ["message", "function_call", "function_call_output"], "the items")
        equal((messages[-2]["call_id"], messages[-2]["name"], json.loads(messages[-2]["arguments"])), ("call_abc", "read_file", {"path": "a.txt"}), "the call in the history")
        equal(messages[-1]["call_id"], "call_abc", "the result")
        contains(messages[-1]["output"], "alpha", "the result text")
    if protocol == ANTHROPIC:
        equal([b["type"] for b in messages[-2]["content"]], ["thinking", "text", "tool_use"], "the blocks")
        equal(messages[-2]["content"][0], {"type": "thinking", "thinking": "I need the file.", "signature": "c2lnbmF0dXJl"}, "the signed thoughts go back")
        equal(messages[-2]["content"][2], {"type": "tool_use", "id": "call_abc", "name": "read_file", "input": {"path": "a.txt"}}, "the call in the history")
        block = messages[-1]["content"][0]
        equal((messages[-1]["role"], block["type"], block["tool_use_id"]), ("user", "tool_result", "call_abc"), "the result")
        contains(block["content"], "alpha", "the result text")


@every_protocol()
def two_tool_calls_at_once(world, protocol):
    session = ready(world, protocol)
    (world.workspace / "b.txt").write_text("gamma\n")
    calls = [Call("read_file", {"path": "a.txt"}, id="call_a", pieces=3), Call("read_file", {"path": "b.txt"}, id="call_b", pieces=3)]
    world.script(Reply(calls=calls), Reply(text="Both are read."))
    ended(session.ask(TASK))
    equal([(t["toolCallId"], t["status"]) for t in session.tools()], [("call_a", "completed"), ("call_b", "completed")], "the calls")
    messages = world.provider.requests[1].messages
    if protocol == ANTHROPIC:
        results = [(b["tool_use_id"], b["content"]) for b in messages[-1]["content"]]
    else:
        key = "tool_call_id" if protocol == CHAT else "call_id"
        results = [(m[key], m.get("content") or m.get("output")) for m in messages[-2:]]
    equal([r[0] for r in results], ["call_a", "call_b"], "results in the order of the calls")
    contains(results[0][1], "alpha", "the first result")
    contains(results[1][1], "gamma", "the second result")


@every_protocol()
def tool_definitions(world, protocol):
    session = ready(world, protocol)
    world.script(Reply(text="Nothing to do."))
    ended(session.ask(TASK))
    for tool in world.provider.requests[0].body["tools"]:
        if protocol == CHAT:
            equal(tool["type"], "function", "the kind of a tool")
            tool = tool["function"]
        schema = tool["input_schema"] if protocol == ANTHROPIC else tool["parameters"]
        equal(schema["type"], "object", f"the schema of {tool['name']}")
        expect(tool["description"], f"{tool['name']} has a description")


@every_protocol()
def usage(world, protocol):
    session = ready(world, protocol)
    counts = [{"input": 1000, "output": 20, "cached": 400}, {"input": 1100, "output": 7}]
    world.script(Reply(calls=Call("read_file", {"path": "a.txt"}), usage=counts[0]), Reply(text="It says alpha.", usage=counts[1]))
    total = ended(session.ask(TASK))["usage"]
    equal((total["inputTokens"], total["outputTokens"], total["cacheReadTokens"]), (2100, 27, 400), "the tokens of the turn")
    shown = session.updates("usage_update")
    equal(shown[-1]["used"], 1107, "the context in use")
    equal(shown[-1]["size"], 100000, "the context size")
    equal([(c["input_tokens"], c["output_tokens"]) for c in model_calls(world, session)], [(1000, 20), (1100, 7)], "the tokens in the log")


@every_protocol()
def split_bytes(world, protocol):
    session = ready(world, protocol)
    odd = "漢字 🎉 naïve \\ \" end"
    world.script(Reply(text=[odd, odd], split_bytes=1), Reply(text=odd, split_bytes=5, chunked=False))
    ended(session.ask(TASK))
    ended(session.ask(FOLLOW))
    equal(session.text(), odd * 3, "every character")


@every_protocol()
def refused_key(world, protocol):
    session = ready(world, protocol)
    world.script(Reply(status=401, message="bad key"), Reply(text="Fine again."))
    ended(session.ask(TASK), "refusal")
    contains(session.text(), "HTTP 401", "the answer names the status")
    equal(len(world.provider.requests), 1, "a refused key is not tried again")
    ended(session.ask(FOLLOW))


@every_protocol()
def bad_request_is_final(world, protocol):
    session = ready(world, protocol)
    world.script(Reply(status=400, message="field nonsense is wrong"))
    ended(session.ask(TASK), "refusal")
    contains(session.text(), "HTTP 400", "the answer names the status")
    contains(session.text(), "field nonsense is wrong", "the answer keeps the server's words")
    equal(len(world.provider.requests), 1, "a bad request is not sent again")


def recovers(world, session, cause, failure, tries=2):
    ended(session.ask(TASK))
    expect(session.text().endswith("Fine now."), "the answer after the retry", session.text())
    equal(len(world.provider.requests), tries, "how often the request was sent")
    states = recoveries(session)
    equal({s["cause"] for s in states}, {cause}, "the cause")
    equal(states[0]["state"], "waiting", "the first state")
    contains(states[0]["message"], "(try 2)", "the first message")
    equal((states[-1]["state"], states[-1]["attempt"]), ("recovered", tries), "the last state")
    calls = model_calls(world, session)
    equal([c["outcome"] for c in calls], ["failed"] * (tries - 1) + ["completed"], "the calls in the log")
    equal(calls[0]["failure"], failure, "the reason in the log")
    first, second = world.provider.requests[:2]
    equal(second.body, first.body, "the same request goes out again")
    return second.at - first.at


@every_protocol()
def rate_limit(world, protocol):
    session = ready(world, protocol)
    world.script(Reply(status=429, message="slow down"), Reply(text="Fine now."))
    waited = recovers(world, session, "rate_limited", "rate_limited")
    expect(0.5 <= waited <= 2, "the first wait is about one second", waited)


@scenario("provider")
def rate_limit_with_retry_after(world):
    session = ready(world)
    world.script(Reply(status=429, message="slow down", headers={"Retry-After": "2"}), Reply(text="Fine now."))
    waited = recovers(world, session, "rate_limited", "rate_limited")
    expect(1.9 <= waited <= 3.5, "the engine waits as long as the server asks", waited)


@every_protocol()
def server_error(world, protocol):
    session = ready(world, protocol)
    world.script(Reply(status=500, message="oops"), Reply(text="Fine now."))
    recovers(world, session, "server", "server_error")


@scenario("provider")
def server_errors_back_off(world):
    session = ready(world)
    world.script(Reply(status=500), Reply(status=503), Reply(text="Fine now."))
    first = recovers(world, session, "server", "server_error", tries=3)
    second = world.provider.requests[2].at - world.provider.requests[1].at
    expect(second > first and second > 1.2, "the second wait is longer", (first, second))


@every_protocol()
def dropped_stream(world, protocol):
    session = ready(world, protocol)
    world.script(Reply(text="A partial answer ", drop=True), Reply(text="Fine now."))
    recovers(world, session, "dropped", "ReadFailed")
    contains(session.notices(), "Restarted the answer", "the person hears that the answer starts again")
    ids = {u["messageId"] for u in session.updates("agent_message_chunk")}
    equal(len(ids), 2, "the new answer has its own id")
    saved = [r["data"]["text"] for r in world.records(session.id) if r.get("type") == "assistant"]
    equal(saved, ["Fine now."], "only the whole answer is saved")


@scenario("provider")
def dropped_before_the_first_token(world):
    session = ready(world)
    world.script(Reply(drop=True), Reply(text="Fine now."))
    recovers(world, session, "dropped", "ReadFailed")
    equal(session.text(), "Fine now.", "the answer")


@scenario("provider")
def nobody_listens_at_first(world):
    session = ready(world)
    world.provider.server.shutdown()
    world.provider.server.server_close()
    number = session.start(TASK)
    session.engine.until(lambda: recoveries(session), "a waiting state")
    equal(recoveries(session)[0]["cause"], "offline", "the cause")
    session.cancel()
    ended(session.finish(number, 5), "cancelled")


@every_protocol()
def stalled_stream(world, protocol):
    session = ready(world, protocol, timeouts={"stall_ms": 600})
    world.script(Reply(text="A partial answer ", hang=True), Reply(text="Fine now."))
    recovers(world, session, "dropped", "StreamStalled")
    expect(world.provider.requests[0].client_gone.wait(3), "the stalled connection is closed")


@scenario("provider")
def slow_first_response(world):
    session = ready(world, timeouts={"first_response_ms": 600})
    world.script(Reply(text="late", delay=30), Reply(text="Fine now."))
    recovers(world, session, "dropped", "Timeout")
    contains(recoveries(session)[0]["message"], "fake did not send a first response within 600 ms; raise timeouts.first_response_ms", "the message")


@scenario("provider")
def cancel_while_waiting_to_retry(world):
    session = ready(world)
    world.script(Reply(status=429, headers={"Retry-After": "30"}))
    number = session.start(TASK)
    session.engine.until(lambda: recoveries(session), "a waiting state")
    session.cancel()
    ended(session.finish(number, 3), "cancelled")
    equal(len(world.provider.requests), 1, "nothing more is sent")


@scenario("provider")
def output_limit_reached(world):
    session = ready(world)
    world.script(Reply(text="This part was cut", finish="length"), Reply(text=" and this is the rest."))
    ended(session.ask(TASK))
    equal(session.text(), "This part was cut and this is the rest.", "the answer")
    contains(session.notices(), "reached its output limit", "the notice")
    second = world.provider.requests[1]
    equal(second.body.get("max_tokens"), 12500, "the next output limit")
    contains(second.messages, "This part was cut", "the model sees where it stopped")


@scenario("provider")
def broken_arguments(world):
    session = ready(world)
    world.script(Reply(calls=Call("read_file", '{"path": ')), Reply(text="I will stop here."))
    ended(session.ask(TASK))
    tool = session.tools()[0]
    equal(tool["status"], "failed", "the call fails")
    contains(tool["content"], "Tool arguments ended before the JSON was complete", "the reason")
    contains(world.provider.requests[1].messages[-1]["content"], "Reissue the complete call", "the model hears what to do")


@scenario("provider")
def unknown_tool(world):
    session = ready(world)
    world.script(Reply(calls=Call("no_such_tool", {})), Reply(text="I will stop here."))
    ended(session.ask(TASK))
    equal(session.tools()[0]["status"], "failed", "the call fails")
    contains(world.provider.requests[1].messages[-1]["content"], "Unsupported tool: no_such_tool", "the reason")


@scenario("provider")
def unreadable_stream(world):
    session = ready(world)
    broken = Reply(raw=[b"data: {broken\n\n"])
    world.script(broken, broken, broken, Reply(text="Fine again."))
    error = session.engine.response(session.start(TASK))
    equal(error.get("error", {}).get("code"), INTERNAL_ERROR, "the prompt fails")
    equal(session.engine.ok("session/list", {}).keys(), {"sessions"}, "the engine lives on")


@scenario("provider")
def comments_and_line_ends_in_the_stream(world):
    session = ready(world)

    def line(delta, finish=None):
        return json.dumps({"id": "x", "object": "chat.completion.chunk", "model": "fake-model", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}).encode()

    pieces = [b": keep alive\r\n\r\n", b"id: 7\r\nevent: message\r\ndata: " + line({"content": "Hello "}) + b"\r\n\r\n", b":\n\n", b"data:" + line({"content": "world."}) + b"\n\n", b"data: " + line({}, "stop") + b"\n\n", b"data: [DONE]\n\n"]
    world.script(Reply(raw=pieces))
    ended(session.ask(TASK))
    equal(session.text(), "Hello world.", "the answer")


@scenario("provider")
def another_model_answers(world):
    session = ready(world)
    world.script(Reply(text="Hello there.", model="other-model"))
    ended(session.ask(TASK))
    contains(session.notices(), 'requested model "fake-model", but the server answered with "other-model"', "the notice")
    equal(model_calls(world, session)[0]["served_model"], "other-model", "the model in the log")


@every_protocol()
def bearer_key(world, protocol):
    world.environment["MY_KEY"] = "sk-secret-123456"
    session = ready(world, protocol, auth={"type": "bearer", "env": "MY_KEY"})
    world.script(Reply(text="Hello there."), Reply(status=400, message="the key sk-secret-123456 is odd"))
    ended(session.ask(TASK))
    equal(world.provider.requests[0].headers.get("authorization"), "Bearer sk-secret-123456", "the key travels")
    ended(session.ask(FOLLOW), "refusal")
    lacks(session.text(), "sk-secret-123456", "the key is hidden in an error")
    contains(session.text(), "is odd", "the rest of the error stays")
    session.engine.close()
    for path in world.home.rglob("*"):
        if path.is_file():
            lacks(path.read_bytes().decode("utf-8", "replace"), "sk-secret-123456", f"the key is not on disk in {path.name}")


@scenario("provider")
def bearer_key_is_missing(world):
    world.configure(auth={"type": "bearer", "env": "MY_KEY"})
    engine = world.engine(initialize=False)
    equal(engine.refused("initialize", DEFAULT_CLIENT, INVALID_REQUEST)["message"], "Configured provider authentication is unavailable", "the message")


@scenario("provider")
def extra_headers(world):
    world.environment["TEAM"] = "blue-secret"
    session = ready(world, headers={"X-Team": {"env": "TEAM"}})
    world.script(Reply(text="Hello there."))
    ended(session.ask(TASK))
    equal(world.provider.requests[0].headers.get("x-team"), "blue-secret", "the header")


@scenario("provider")
def request_fields_of_a_model(world):
    session = ready(world, model={"request": {"temperature": 0.5, "extra": {"a": [1, None]}}, "max_output_tokens": 777, "output_limit_field": "max_completion_tokens"})
    world.script(Reply(text="Hello there."))
    ended(session.ask(TASK))
    body = world.provider.requests[0].body
    equal((body["temperature"], body["extra"]), (0.5, {"a": [1, None]}), "the fields")
    equal((body.get("max_completion_tokens"), "max_tokens" in body), (777, False), "the output limit")


@scenario("provider")
def model_list(world):
    world.provider.models = ["fake-model", "listed-one", "vendor/listed-two:free"]
    world.configure(fetch_models=True)
    session = world.session()

    def names():
        options = session.opened["configOptions"]
        for update in session.updates("config_option_update"):
            options = update["configOptions"]
        model = next(o for o in options if o["id"] == "model")
        return [entry["value"] for group in model["options"] for entry in group["options"]]

    session.engine.until(lambda: "fake/listed-one" in names(), "the listed models")
    equal(sorted(names()), ["fake/fake-model", "fake/listed-one", "fake/vendor/listed-two:free"], "the models")
    equal(world.provider.model_requests[0].path, "/v1/models", "the path")
    session.set("model", "fake/vendor/listed-two:free")
    world.script(Reply(text="Hello there."))
    ended(session.ask(TASK))
    equal(world.provider.requests[0].body["model"], "vendor/listed-two:free", "the model that was asked")


@scenario("provider")
def model_list_is_off(world):
    world.provider.models = ["listed-one"]
    session = ready(world)
    world.script(Reply(text="Hello there."))
    ended(session.ask(TASK))
    equal(len(world.provider.requests), 1, "the prompt reaches the model")
    equal(world.provider.model_requests, [], "nobody asks for the list")


@scenario("provider")
def model_list_fails(world):
    world.provider.models = ["listed-one"]
    world.provider.models_status = 500
    session = ready(world, fetch_models=True)
    world.script(Reply(text="Hello there."))
    ended(session.ask(TASK))
    equal(session.option("model")["currentValue"], "fake/fake-model", "the declared model still works")


def helper(world, body):
    path = world.folder / "helper.sh"
    path.write_text("#!/bin/sh\n" + body)
    path.chmod(0o755)
    return {"type": "command", "command": [str(path), "first argument"]}


@scenario("provider")
def command_auth(world):
    runs = world.folder / "runs"
    auth = helper(world, f'echo "$1" >> "{runs}"\necho \'{{"token":"token-one","headers":{{"X-Helper":"yes"}}}}\'\n')
    session = ready(world, auth=auth)
    world.script(Reply(text="Hello there."), Reply(text="Hello again."))
    ended(session.ask(TASK))
    ended(session.ask(FOLLOW))
    for request in world.provider.requests:
        equal((request.headers.get("authorization"), request.headers.get("x-helper")), ("Bearer token-one", "yes"), "the headers")
    equal(runs.read_text(), "first argument\n", "the helper runs once and gets its argument")


@scenario("provider")
def command_auth_after_a_refusal(world):
    runs = world.folder / "runs"
    auth = helper(world, f'echo x >> "{runs}"\nn=$(wc -l < "{runs}" | tr -d " ")\necho "{{\\"token\\":\\"token-$n\\"}}"\n')
    session = ready(world, auth=auth)
    world.script(Reply(status=401), Reply(text="Fine now."))
    ended(session.ask(TASK))
    equal([r.headers.get("authorization") for r in world.provider.requests], ["Bearer token-1", "Bearer token-2"], "a new token is used once")
    world.script(Reply(status=401), Reply(status=401))
    ended(session.ask(FOLLOW), "refusal")
    equal(len(world.provider.requests), 4, "a second refusal is final")


@scenario("provider")
def command_auth_fails(world):
    session = ready(world, auth=helper(world, "echo broken helper >&2\nexit 3\n"))
    response = session.engine.response(session.start(TASK))
    expect("error" in response or response["result"]["stopReason"] == "refusal", "the prompt fails", response)
    equal(world.provider.requests, [], "nothing is sent without a token")
