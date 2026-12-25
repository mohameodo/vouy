import json
import re

from lib import DEFAULT_CLIENT, Reply, contains, equal, expect, lacks, scenario

TASK = "Read the notes in this folder and write"
FOLLOW = "Now go on with the next part of that same work"
INVALID_REQUEST, METHOD_NOT_FOUND, INVALID_PARAMS, PARSE_ERROR = -32600, -32601, -32602, -32700


def ended(result, reason="end_turn"):
    equal(result["stopReason"], reason, "the prompt ends with this stop reason")


@scenario("core")
def handshake(world):
    engine = world.engine(initialize=False)
    engine.refused("session/new", {"cwd": str(world.workspace), "mcpServers": []}, INVALID_REQUEST)
    agent = engine.initialize()
    equal(agent["protocolVersion"], 1, "the protocol version")
    offered = agent["agentCapabilities"]
    expect(offered["loadSession"] is True, "the engine can load sessions", offered)
    equal(offered["promptCapabilities"], {"image": True, "audio": False, "embeddedContext": True}, "prompt capabilities")
    equal(offered["mcpCapabilities"], {"http": True, "sse": False, "acp": False}, "MCP capabilities")
    equal(offered["sessionCapabilities"], {"list": {}, "resume": {}, "close": {}, "systemPrompt": {}}, "session capabilities")
    equal(offered["_meta"]["vouy"], {"steering": True, "historyPages": True}, "extensions")
    equal(agent["authMethods"], [], "authentication methods")
    equal((agent["agentInfo"]["name"], agent["agentInfo"]["title"]), ("vouy", "vouy"), "the engine's name")
    expect(agent["agentInfo"]["version"], "the engine names its version", agent["agentInfo"])
    engine.refused("initialize", DEFAULT_CLIENT, INVALID_REQUEST)
    equal(engine.close(), 0, "exit status after stdin closed")


@scenario("core")
def handshake_with_a_newer_client(world):
    agent = world.engine(client={**DEFAULT_CLIENT, "protocolVersion": 99}).agent
    equal(agent["protocolVersion"], 1, "the engine answers with the version it speaks")


@scenario("core")
def unknown_method(world):
    engine = world.engine()
    equal(engine.refused("nothing/here", {}, METHOD_NOT_FOUND)["message"], "Method not found", "the message")
    engine.notify("nothing/here", {})
    engine.ok("session/list", {})
    equal(len([m for m in engine.received if "error" in m]), 1, "a notification gets no answer")


@scenario("core")
def broken_json(world):
    engine = world.engine()
    engine.send("{broken")
    answer = engine.until(lambda: next((m for m in engine.received if "error" in m), None), "a parse error")
    equal(answer["error"]["code"], PARSE_ERROR, "the error code")
    expect("id" in answer and answer["id"] is None, "a parse error has the id null", answer)
    engine.ok("session/list", {})


@scenario("core")
def string_request_ids(world):
    engine = world.engine()
    engine.send({"jsonrpc": "2.0", "id": "é-1", "method": "session/list", "params": {}})
    answer = engine.until(lambda: next((m for m in engine.received if m.get("id") == "é-1"), None), "an answer with the string id")
    equal(answer["result"], {"sessions": []}, "the list")


@scenario("core")
def input_in_small_pieces(world):
    engine = world.engine()
    data = json.dumps({"jsonrpc": "2.0", "id": "é", "method": "session/list", "params": {}}, ensure_ascii=False).encode() + b"\n"
    for at in range(0, len(data), 3):
        engine.send_bytes(data[at:at + 3])
    engine.until(lambda: any(m.get("id") == "é" and "result" in m for m in engine.received), "the answer")


@scenario("core")
def two_requests_in_one_write(world):
    engine = world.engine()
    lines = [json.dumps({"jsonrpc": "2.0", "id": f"r{n}", "method": "session/list", "params": {}}) for n in range(20)]
    engine.send("\n".join(lines))
    engine.until(lambda: len([m for m in engine.received if str(m.get("id")).startswith("r")]) == 20, "20 answers")
    equal([m["id"] for m in engine.received if str(m.get("id")).startswith("r")], [f"r{n}" for n in range(20)], "answers in order")


@scenario("core")
def wrong_parameters(world):
    engine = world.engine()
    folder = str(world.workspace)
    ghost = {"sessionId": "zzzzzzzzzzzz"}
    cases = [
        ("session/new", {"cwd": "relative/path", "mcpServers": []}, "cwd must be an absolute path"),
        ("session/load", {**ghost, "cwd": folder, "mcpServers": []}, "Session not found"),
        ("session/resume", {**ghost, "cwd": folder, "mcpServers": []}, "Session not found"),
        ("session/close", ghost, "Session is not active"),
        ("session/prompt", {}, "No active session"),
        ("session/prompt", {**ghost, "prompt": [{"type": "text", "text": "x"}]}, "No active session"),
        ("session/set_config_option", {**ghost, "configId": "mode", "value": "ask"}, "No active session"),
    ]
    for method, params, message in cases:
        equal(engine.refused(method, params, INVALID_PARAMS)["message"], message, f"{method} with {params}")
    session = engine.new_session()
    mine = {"sessionId": session.id}
    cases = [
        ("session/prompt", {}, "Missing sessionId"),
        ("session/prompt", {**ghost, "prompt": [{"type": "text", "text": "x"}]}, "Session is not active"),
        ("session/prompt", {**mine, "prompt": []}, "Empty prompt"),
        ("session/set_config_option", {**mine, "configId": "mode", "value": "nope"}, "Unknown mode"),
        ("session/set_config_option", {**mine, "configId": "nope", "value": "ask"}, "Unknown config option"),
    ]
    for method, params, message in cases:
        equal(engine.refused(method, params, INVALID_PARAMS)["message"], message, f"{method} with {params}")
    world.script(Reply(text="still here"))
    ended(session.ask(TASK))


@scenario("core")
def session_ids_cannot_leave_the_folder(world):
    engine = world.engine()
    for bad in ("../../../etc", "a/b", "", ".", "..", "a" * 5000):
        engine.refused("session/load", {"sessionId": bad, "cwd": str(world.workspace), "mcpServers": []}, INVALID_PARAMS)


@scenario("core")
def options(world):
    session = world.session()
    expect(re.fullmatch(r"[A-Za-z0-9_-]{12}", session.id), "a session id has 12 plain characters", session.id)
    provider, model, mode = (session.option(name) for name in ("provider", "model", "mode"))
    equal([o["id"] for o in session.opened["configOptions"]], ["provider", "model", "mode"], "the options in order")
    equal(provider["currentValue"], "fake", "the provider")
    equal([o["value"] for o in provider["options"]], ["gateway", "google", "codex", "grok", "fake"], "the providers")
    equal(model["currentValue"], "fake/fake-model", "the model")
    equal(model["options"], [{"group": "fake", "name": "fake", "options": [{"value": "fake/fake-model", "name": "fake-model"}]}], "the models")
    equal(model["category"], "model", "the category of the model")
    equal(mode["currentValue"], "auto", "the first mode")
    equal([o["value"] for o in mode["options"]], ["auto", "ask", "full-access"], "the modes")
    equal([m["id"] for m in session.opened["modes"]["availableModes"]], ["auto", "ask", "full-access"], "the modes of the older field")
    session.engine.until(lambda: session.updates("available_commands_update"), "the commands")
    names = [c["name"] for c in session.updates("available_commands_update")[-1]["availableCommands"]]
    for name in ("compact", "rename", "help", "status", "model"):
        expect(name in names, f"the command {name} is offered", names)


@scenario("core")
def change_mode(world):
    session = world.session()
    changed = session.set("mode", "ask")["configOptions"]
    equal(next(o for o in changed if o["id"] == "mode")["currentValue"], "ask", "the new mode comes back")
    engine = session.engine
    engine.ok("session/set_mode", {"sessionId": session.id, "modeId": "full-access"})
    changed = session.set("mode", "full-access")["configOptions"]
    equal(next(o for o in changed if o["id"] == "mode")["currentValue"], "full-access", "the mode after set_mode")


@scenario("core")
def change_model(world):
    metadata = {name: {"context_window": 100000, "supports_tool_use": True} for name in ("fake-model", "vendor/other:free")}
    world.configure(model_metadata=metadata)
    session = world.session()
    changed = session.set("model", "fake/vendor/other:free")["configOptions"]
    equal(next(o for o in changed if o["id"] == "model")["currentValue"], "fake/vendor/other:free", "the new model comes back")
    world.script(Reply(text="ok"))
    ended(session.ask(TASK))
    equal(world.provider.requests[-1].body["model"], "vendor/other:free", "the model that was asked")


@scenario("core")
def chat(world):
    session = world.session()
    world.script(Reply(text=["The notes ", "say ", "hello."]))
    ended(session.ask(TASK))
    equal(session.text(), "The notes say hello.", "the streamed answer")
    chunks = session.updates("agent_message_chunk")
    equal(len({c["messageId"] for c in chunks}), 1, "one message id for one answer")
    expect(re.fullmatch(r"[0-9a-f]{32}", chunks[0]["messageId"]), "a message id has 32 hex digits", chunks[0])
    world.provider.wait_requests(1)
    request = world.provider.requests[0]
    equal(request.path, "/v1/chat/completions", "the request path")
    equal(request.messages[-1], {"role": "user", "content": TASK}, "the prompt is the last message")
    equal(request.messages[0]["role"], "system", "the first message")
    expect("read_file" in request.tools and "shell" in request.tools, "a task gets the tools", request.tools)
    session.engine.until(lambda: session.updates("session_info_update"), "the title")
    equal(session.updates("session_info_update")[-1]["title"], TASK, "the title comes from the prompt")
    equal(session.notices(), [], "no notices")


@scenario("core")
def chunks_arrive_while_the_model_writes(world):
    session = world.session()
    world.script(Reply(text=["first part"], hang=True))
    session.start(TASK)
    session.until_text("first part", timeout=5)


@scenario("core")
def greeting_fast_path(world):
    session = world.session()
    world.script(Reply(text="Hello!"), Reply(text="Done."))
    ended(session.ask("hi"))
    equal(session.text(), "Hello!", "the answer")
    request = world.provider.requests[0]
    equal(request.tools, [], "a greeting gets no tools")
    equal(request.body.get("max_tokens"), 512, "a greeting has a small output limit")
    expect(len(request.raw) < 2000, "a greeting is a small request", len(request.raw))
    ended(session.ask(TASK))
    request = world.provider.requests[1]
    expect("read_file" in request.tools, "the next task gets the tools", request.tools)
    expect("max_tokens" not in request.body, "the next task has no small limit", request.body.get("max_tokens"))
    contains(request.messages, "Hello!", "the next task remembers the greeting")


@scenario("core")
def two_prompts_keep_history(world):
    session = world.session()
    world.script(Reply(text="answer one"), Reply(text="answer two"))
    ended(session.ask(TASK))
    ended(session.ask(FOLLOW))
    tail = [(m["role"], m["content"]) for m in world.provider.requests[1].messages if m["role"] != "system"]
    equal(tail[-3:], [("user", TASK), ("assistant", "answer one"), ("user", FOLLOW)], "the second request holds the first turn")


ODD_TEXT = "naïve café 漢字 🎉 👩‍👩‍👧 \u200b \\ \" \t end"


@scenario("core")
def unicode_split_over_chunks(world):
    for ascii_only in (False, True):
        for size in (1, 7):
            world.script(Reply(text=[ODD_TEXT, ODD_TEXT], split_bytes=size, ascii=ascii_only))
    session = world.session()
    for number in range(4):
        before = len(session.text())
        ended(session.ask(f"{TASK} {ODD_TEXT} number {number}"))
        equal(session.text()[before:], ODD_TEXT * 2, f"answer {number} keeps every character")
        contains(world.provider.requests[-1].messages[-1]["content"], ODD_TEXT, "the prompt keeps every character")


@scenario("core")
def only_json_on_stdout(world):
    session = world.session()
    world.script(Reply(text="line one\nline two\r\n\u2028 {\"jsonrpc\": 1}\n"), Reply(status=400, message="bad\nthing"))
    ended(session.ask(TASK))
    session.ask(FOLLOW)
    equal(session.engine.close(), 0, "exit status")
    equal(session.engine.bad_lines, [], "lines that are no messages")


@scenario("core")
def large_prompt_and_answer(world):
    session = world.session()
    prompt = TASK + "\n" + "0123456789abcdef" * 6000
    answer = "x" * 300000
    world.script(Reply(text=[answer[at:at + 5000] for at in range(0, len(answer), 5000)]))
    ended(session.ask(prompt))
    equal(len(session.text()), len(answer), "the length of the answer")
    equal(world.provider.requests[0].messages[-1]["content"], prompt, "the prompt")


@scenario("core")
def cancel(world):
    session = world.session()
    world.script(Reply(text=["part", "ial"], hang=True), Reply(text="next"))
    number = session.start(TASK)
    session.until_text("partial")
    session.cancel()
    ended(session.finish(number, 5), "cancelled")
    expect(world.provider.requests[0].client_gone.wait(5), "the engine drops the connection to the model")
    ended(session.ask(FOLLOW))
    roles = [(m["role"], m["content"]) for m in world.provider.requests[1].messages if m["role"] != "system"]
    equal(roles[-4], ("user", TASK), "the cancelled prompt stays")
    equal(roles[-3], ("assistant", "partial\n\nThe previous response ended before completion."), "the partial answer stays")
    contains(roles[-2][1], "<turn_aborted>", "the model hears that the turn was stopped")
    equal(roles[-1], ("user", FOLLOW), "the new prompt")


@scenario("core")
def cancel_before_the_first_token(world):
    session = world.session()
    world.script(Reply(hang=True, delay=60), Reply(text="next"))
    number = session.start(TASK)
    world.provider.wait_requests(1)
    session.cancel()
    ended(session.finish(number, 5), "cancelled")
    equal(session.text(), "", "nothing was said")
    ended(session.ask(FOLLOW))


@scenario("core")
def cancel_without_a_turn(world):
    session = world.session()
    session.cancel()
    world.script(Reply(text="fine"))
    ended(session.ask(TASK))
    session.cancel()
    world.script(Reply(text="fine again"))
    ended(session.ask(FOLLOW))


@scenario("core")
def requests_during_a_turn(world):
    session = world.session()
    world.script(Reply(text="busy with the work", hang=True))
    number = session.start(TASK)
    session.until_text("busy with")
    refusals = [("session/list", {}), ("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "x"}]})]
    for method, params in refusals:
        equal(session.engine.refused(method, params, INVALID_REQUEST, timeout=3)["message"], "Prompt already in progress", f"{method} during a turn")
    session.cancel()
    ended(session.finish(number, 5), "cancelled")


@scenario("core")
def new_session_ends_a_running_turn(world):
    session = world.session()
    world.script(Reply(text="busy with the work", hang=True), Reply(text="a fresh start"))
    number = session.start(TASK)
    session.until_text("busy with")
    other = session.engine.new_session()
    ended(session.finish(number, 5), "cancelled")
    expect(other.id != session.id, "another chat", other.id)
    ended(other.ask(FOLLOW))
    lacks(world.provider.requests[1].messages, TASK, "the new chat knows nothing of the old one")


def finished_session(world, *answers):
    session = world.session()
    world.script(*(Reply(text=answer) for answer in answers))
    for number, _ in enumerate(answers):
        ended(session.ask(TASK if number == 0 else f"{FOLLOW} number {number}"))
    equal(session.engine.close(), 0, "exit status")
    return session


@scenario("core")
def reload(world):
    old = finished_session(world, "saved reply")
    engine = world.engine()
    session = engine.load_session(old.id)
    equal(session.text("user_message_chunk"), TASK, "the prompt is shown again")
    equal(session.text(), "saved reply", "the answer is shown again")
    equal([o["id"] for o in session.opened["configOptions"]], ["provider", "model", "mode"], "the options")
    kinds = [u["sessionUpdate"] for u in session.updates() if u["sessionUpdate"].endswith("message_chunk")]
    equal(kinds, ["user_message_chunk", "agent_message_chunk"], "the order")
    equal(world.provider.requests[1:], [], "loading asks no model")


@scenario("core")
def continue_after_two_reloads(world):
    old = finished_session(world, "answer zero")
    for number in (1, 2):
        engine = world.engine()
        session = engine.load_session(old.id)
        world.script(Reply(text=f"answer {number}"))
        ended(session.ask(f"{FOLLOW} number {number}"))
        equal(engine.close(), 0, "exit status")
    seen = [(m["role"], m["content"]) for m in world.provider.requests[-1].messages if m["role"] in ("user", "assistant")]
    wanted = [("user", TASK), ("assistant", "answer zero"), ("user", f"{FOLLOW} number 1"), ("assistant", "answer 1"), ("user", f"{FOLLOW} number 2")]
    equal(seen[-5:], wanted, "the last request holds the whole chat")
    session = world.engine().load_session(old.id)
    equal(session.text(), "answer zeroanswer 1answer 2", "all answers are shown")


@scenario("core")
def the_mode_stays_after_a_reload(world):
    session = world.session()
    world.script(Reply(text="ok"))
    ended(session.ask(TASK))
    session.set("mode", "ask")
    session.engine.close()
    again = world.engine().load_session(session.id)
    equal(again.option("mode")["currentValue"], again.opened["modes"]["currentModeId"], "both fields name one mode")


@scenario("core")
def stdin_close_while_idle(world):
    session = world.session()
    equal(session.engine.close(), 0, "exit status")
    equal(world.leftovers(), [], "processes left behind")


@scenario("core")
def stdin_close_in_mid_turn(world):
    session = world.session()
    world.script(Reply(text="partial", hang=True))
    session.start(TASK)
    session.until_text("partial")
    session.engine.close()
    expect(world.provider.requests[0].client_gone.wait(3), "the model connection ends")
    again = world.engine().load_session(session.id)
    equal(again.text("user_message_chunk"), TASK, "the prompt survives")


@scenario("core")
def stdin_close_before_initialize(world):
    equal(world.engine(initialize=False).close(), 0, "exit status")


@scenario("core")
def list_sessions(world):
    engine = world.engine()
    equal(engine.ok("session/list", {}), {"sessions": []}, "an empty list")
    first = engine.new_session()
    equal(engine.ok("session/list", {}), {"sessions": []}, "a chat without a prompt is not listed")
    world.script(Reply(text="one"))
    ended(first.ask(TASK))
    entry = engine.ok("session/list", {})["sessions"]
    equal(len(entry), 1, "one chat")
    equal((entry[0]["sessionId"], entry[0]["cwd"], entry[0]["title"]), (first.id, str(world.workspace), TASK), "the entry")
    expect(re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", entry[0]["updatedAt"]), "the time", entry[0])
    engine.close()
    engine = world.engine()
    equal([s["sessionId"] for s in engine.ok("session/list", {})["sessions"]], [first.id], "the list after a restart")
    equal([s["sessionId"] for s in engine.ok("session/list", {"cwd": str(world.workspace)})["sessions"]], [first.id], "the list of this folder")
    equal(engine.ok("session/list", {"cwd": str(world.home)}), {"sessions": []}, "the list of another folder")


@scenario("core")
def resume_is_silent(world):
    old = finished_session(world, "saved reply")
    engine = world.engine()
    session = engine.resume_session(old.id)
    equal(session.text() + session.text("user_message_chunk"), "", "resume shows no history")
    world.script(Reply(text="more"))
    ended(session.ask(FOLLOW))
    contains(world.provider.requests[-1].messages, "saved reply", "the model still sees the history")
    equal(session.text(), "more", "only the new answer is shown")


@scenario("core")
def close_session(world):
    session = world.session()
    world.script(Reply(text="ok"), Reply(text="again"))
    ended(session.ask(TASK))
    session.close()
    engine = session.engine
    engine.refused("session/close", {"sessionId": session.id}, INVALID_PARAMS)
    engine.refused("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "x"}]}, INVALID_PARAMS)
    again = engine.load_session(session.id)
    ended(again.ask(FOLLOW))


@scenario("core")
def close_session_in_mid_turn(world):
    session = world.session()
    world.script(Reply(text="partial", hang=True))
    number = session.start(TASK)
    session.until_text("partial")
    session.close()
    ended(session.finish(number, 5), "cancelled")


@scenario("core")
def image_in_a_prompt(world):
    world.configure(model={"supports_vision": True})
    session = world.session()
    world.script(Reply(text="a dot"))
    pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
    ended(session.ask([{"type": "text", "text": "What does this picture show, please describe it"}, {"type": "image", "mimeType": "image/png", "data": pixel}]))
    content = world.provider.requests[0].messages[-1]["content"]
    expect(isinstance(content, list), "the message has parts", content)
    contains([p for p in content if p.get("type") == "image_url"], f"data:image/png;base64,{pixel}", "the picture reaches the model")


@scenario("core")
def files_named_in_a_prompt(world):
    session = world.session()
    world.script(Reply(text="ok"))
    blocks = [
        {"type": "text", "text": "Compare this file with the notes for me please"},
        {"type": "resource", "resource": {"uri": "file:///notes.txt", "mimeType": "text/plain", "text": "EMBEDDED-TEXT"}},
    ]
    ended(session.ask(blocks))
    text = world.provider.requests[0].user_text()
    contains(text, "EMBEDDED-TEXT", "the embedded file")
    contains(text, "File: file:///notes.txt", "its name")


@scenario("core")
def settings_file_is_broken(world):
    world.write_settings("{ not json")
    engine = world.engine(initialize=False)
    error = engine.refused("initialize", DEFAULT_CLIENT)
    expect(error["message"], "the refusal says why", error)
    equal(engine.close(), 0, "exit status")


@scenario("core")
def connection_setting_is_wrong(world):
    world.configure(nonsense=True)
    engine = world.engine(initialize=False)
    message = engine.refused("initialize", DEFAULT_CLIENT, INVALID_REQUEST)["message"]
    contains(message, "fake.nonsense", "the refusal names the setting")
    contains(message, "check its spelling or remove it", "the refusal says what to do")


@scenario("core")
def turn_end_reaches_a_waiting_client_last(world):
    session = world.session()
    world.script(Reply(text=[f"piece {n} " for n in range(200)]))
    number = session.start(TASK)
    ended(session.finish(number))
    received = session.engine.received
    end = next(at for at, m in enumerate(received) if m.get("id") == number and "result" in m)
    last = max(at for at, m in enumerate(received) if m.get("method") == "session/update" and m["params"]["update"]["sessionUpdate"] == "agent_message_chunk")
    expect(last < end, "every chunk comes before the end of the turn", (last, end))
    equal(session.text().count("piece "), 200, "no chunk is lost")
