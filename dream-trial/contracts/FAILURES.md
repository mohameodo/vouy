<!-- conform-core begin -->
# Failures from core, provider and session

Run on 2026-12-25 02:45 UTC: 97 passed, 44 failed, 0 skipped.
See one with `python3 conformance/run.py out/vouy-dream --only NAME`. The module is a first guess from the scenario's name.

## cli and session
- `session.fork_a_chat`: the fork command | wanted: [0, ""] | got: [2, "This engine does not know that command yet.\n"] | at: session.py:378 equal((done.returncode, done.stderr), (0, ""), "the fork command")
- `session.fork_an_open_chat`: the fork command | wanted: [0, ""] | got: [2, "This engine does not know that command yet.\n"] | at: session.py:378 equal((done.returncode, done.stderr), (0, ""), "the fork command")
- `session.fork_a_missing_chat`: the refusal | wanted: [1, "", "vouy session: record not found\n"] | got: [2, "", "This engine does not know that command yet.\n"] | at: session.py:423 equal((done.returncode, done.stdout, done.stderr), (1, "", "vouy session: record not found\n"), "the refusal")
- `session.interop_fork`: the fork command | wanted: [0, ""] | got: [2, "This engine does not know that command yet.\n"] | at: session.py:378 equal((done.returncode, done.stderr), (0, ""), "the fork command")

## codecs
- `provider.usage_chat`: something the scenario reads is missing (IndexError: list index out of range) | at: provider.py:163 equal(shown[-1]["used"], 1107, "the context in use")
- `provider.usage_responses`: something the scenario reads is missing (IndexError: list index out of range) | at: provider.py:163 equal(shown[-1]["used"], 1107, "the context in use")
- `provider.usage_anthropic`: something the scenario reads is missing (IndexError: list index out of range) | at: provider.py:163 equal(shown[-1]["used"], 1107, "the context in use")

## config and core
- `core.settings_file_is_broken`: initialize should be refused | got: {"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": true, "promptCapabilities": {"image": true, "audio": false, "embeddedContext": true}, "mcpCapabilities": {"http": false, "sse": false, "acp": false}, "sessio | at: core.py:481 error = engine.refused("initialize", DEFAULT_CLIENT)
- `core.connection_setting_is_wrong`: initialize should be refused | got: {"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": true, "promptCapabilities": {"image": true, "audio": false, "embeddedContext": true}, "mcpCapabilities": {"http": false, "sse": false, "acp": false}, "sessio | at: core.py:490 message = engine.refused("initialize", DEFAULT_CLIENT, INVALID_REQUEST)["message"]
- `provider.bearer_key_is_missing`: initialize should be refused | got: {"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1, "agentCapabilities": {"loadSession": true, "promptCapabilities": {"image": true, "audio": false, "embeddedContext": true}, "mcpCapabilities": {"http": false, "sse": false, "acp": false}, "sessio | at: provider.py:390 equal(engine.refused("initialize", DEFAULT_CLIENT, INVALID_REQUEST)["message"], "Configured provider authentication is unavailable", "the message")

## core
- `core.handshake`: MCP capabilities | wanted: {"http": true, "sse": false, "acp": false} | got: {"http": false, "sse": false, "acp": false} | at: core.py:24 equal(offered["mcpCapabilities"], {"http": True, "sse": False, "acp": False}, "MCP capabilities")
- `core.options`: the command compact is offered | seen: [] | at: core.py:140 expect(name in names, f"the command {name} is offered", names)
- `core.chat`: a task gets the tools | seen: ["read_file", "glob_files", "grep_files", "edit_file", "write_file", "update_plan"] | at: core.py:180 expect("read_file" in request.tools and "shell" in request.tools, "a task gets the tools", request.tools)
- `provider.output_limit_reached`: the next output limit | wanted: 12500 | got: null | at: provider.py:314 equal(second.body.get("max_tokens"), 12500, "the next output limit")
- `provider.broken_arguments`: the prompt was refused | got: {"jsonrpc": "2.0", "id": 3, "error": {"code": -32603, "message": "InvalidToolArguments"}} | at: provider.py:322 ended(session.ask(TASK))

## core and transport
- `provider.rate_limit_chat`: the cause | wanted: "{'rate_limited'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.rate_limit_responses`: the cause | wanted: "{'rate_limited'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.rate_limit_anthropic`: the cause | wanted: "{'rate_limited'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.rate_limit_with_retry_after`: the cause | wanted: "{'rate_limited'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.server_error_chat`: the cause | wanted: "{'server'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.server_error_responses`: the cause | wanted: "{'server'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.server_error_anthropic`: the cause | wanted: "{'server'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.server_errors_back_off`: the cause | wanted: "{'server'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.dropped_stream_chat`: the cause | wanted: "{'dropped'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.dropped_stream_responses`: the cause | wanted: "{'dropped'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.dropped_stream_anthropic`: the cause | wanted: "{'dropped'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.dropped_before_the_first_token`: the cause | wanted: "{'dropped'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.nobody_listens_at_first`: timed out waiting for a waiting state | at: provider.py:273 session.engine.until(lambda: recoveries(session), "a waiting state")
- `provider.stalled_stream_chat`: the cause | wanted: "{'dropped'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.stalled_stream_responses`: the cause | wanted: "{'dropped'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.stalled_stream_anthropic`: the cause | wanted: "{'dropped'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.slow_first_response`: the cause | wanted: "{'dropped'}" | got: "set()" | at: provider.py:203 equal({s["cause"] for s in states}, {cause}, "the cause")
- `provider.cancel_while_waiting_to_retry`: timed out waiting for a waiting state | at: provider.py:300 session.engine.until(lambda: recoveries(session), "a waiting state")

## session
- `session.log_of_a_turn`: something the scenario reads is missing (KeyError: 'permissions') | at: session.py:52 equal(settings["permissions"], {"schema_version": 2, "next_generation": 1, "rules": []}, "permissions")
- `session.the_app_can_read_a_chat`: one model in the usage view | wanted: [["fake", "fake-model"]] | got: [["{\"name\":\"fake\",\"binding\":\"ad68a35d601fc17811aeec2dc17326c4cf1e60c6abf69d3d4e04be5e2d0fb0ae\"}", "fake-model"]] | at: session.py:85 equal(list(usage), [("fake", "fake-model")], "one model in the usage view")
- `session.failed_calls_cost_nothing`: something the scenario reads is missing (KeyError: ('fake', 'fake-model')) | at: session.py:97 row = readers.app_usage(world.sessions)[("fake", "fake-model")]
- `session.damage_in_the_middle_is_not_hidden`: the message | wanted: Session could not be loaded | got: Session could not be loaded: The saved session is damaged: a line does not match its checksum. | at: session.py:212 equal(engine.refused("session/load", params, INTERNAL_ERROR)["message"], "Session could not be loaded", "the message")
- `session.kill_in_mid_turn`: the answers | wanted: answer zerovouy stopped before this turn finished | got: answer zero | at: session.py:255 equal(again.text(), "answer zerovouy stopped before this turn finished", "the answers")
- `session.kill_while_a_tool_runs`: timed out waiting for the command to start | at: session.py:295 world.eventually(lambda: (world.workspace / "mark").exists(), "the command to start")
- `session.connection_changed_after_the_chat`: session/load should be refused | got: {"jsonrpc": "2.0", "id": 2, "result": {"configOptions": [{"id": "provider", "name": "Provider", "category": "model_config", "type": "select", "currentValue": "fake", "options": [{"value": "gateway", "name": "Woozlit AI Gateway"}, {"value": "google", "name | at: session.py:370 message = world.engine().refused("session/load", params, INVALID_REQUEST)["message"]
- `session.interop_same_records`: the fields of recovery in this engine and in the other | wanted: ["blobs", "crc", "data", "data.record", "kind", "seq", "ts", "turn", "type", "v"] | got: null | at: session.py:590 equal(shapes[0].get(name), shapes[1].get(name), f"the fields of {name} in this engine and in the other")

## transport
- `provider.model_list`: timed out waiting for the listed models | at: provider.py:425 session.engine.until(lambda: "fake/listed-one" in names(), "the listed models")
- `provider.command_auth`: the prompt was refused | got: {"jsonrpc": "2.0", "id": 3, "error": {"code": -32603, "message": "This build cannot run a key command for a connection yet."}} | at: provider.py:466 ended(session.ask(TASK))
- `provider.command_auth_after_a_refusal`: the prompt was refused | got: {"jsonrpc": "2.0", "id": 3, "error": {"code": -32603, "message": "This build cannot run a key command for a connection yet."}} | at: provider.py:479 ended(session.ask(TASK))
<!-- conform-core end -->

<!-- conform-tools begin -->
# Failures from tools, permissions, mcp, skills, compaction, subagents, hooks and cli

Run on 2026-12-25 02:48 UTC: 30 passed, 160 failed, 0 skipped.
See one with `python3 conformance/run.py out/vouy-dream --only NAME`. The module is a first guess from the scenario's name.
Write this part again with `python3 conformance/scenarios/_report.py`.

## agents
- `subagents.a_child_works_and_reports`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.what_a_child_gets`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.bad_calls`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.an_unknown_action`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.a_child_keeps_its_conversation`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.two_children_at_once`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.stop_and_close`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.a_child_that_fails`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.cancel_ends_the_children`: the child starts | subagents.py:202
- `subagents.the_person_answers_the_questions_of_a_child`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.children_stay_out_of_the_session_list`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.the_children_come_back_after_a_reload`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.the_person_can_refuse_a_child`: something the scenario reads is missing (IndexError: list index out of range) | subagents.py:252
- `subagents.wait_brings_the_report_in_the_turn`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151
- `subagents.a_silent_child_does_not_report`: the answer should be JSON | got: 'Unsupported tool: subagent' | _bench.py:151

## cli
- `cli.ask_prints_the_answer`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_without_the_dashes`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_with_the_prompt_on_stdin`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_streams_events`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_prints_json`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_read_only`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_mode_refuses_without_a_person`: the refusal | wanted: [1, "Running touch made.txt\nvouy ask: this action needs your approval, and vouy ask can't ask you\nvouy ask: blocked action: Running touch made.txt\nvouy ask: rerun with --auto to let the safety review check this exact action, or approve it in an interactive vouy session\n"] | got: [2, "This engine does not know that command yet.\n"] | cli.py:100
- `cli.ask_with_full_access`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_with_a_system_text`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_bare`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_with_a_picture`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_says_when_effort_is_unavailable`: the refusal | wanted: [2, "", "vouy ask: Reasoning effort is unavailable for the active model\n"] | got: [2, "", "This engine does not know that command yet.\n"] | cli.py:144
- `cli.ask_goes_on_with_a_session`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.ask_reports_a_provider_error`: the exit status and the output | wanted: [1, ""] | got: [2, ""] | cli.py:162
- `cli.ask_refuses_bad_flags`: the refusals | wanted: [[2, "vouy ask: missing prompt"], [2, "vouy ask: unknown flag --nope"], [2, "vouy ask: --provider needs a value"], [2, "vouy ask: --permission-mode accepts ask, auto, or full-access"], [1, "vouy ask: failed to attach image \"gone.png\": image file not found"], [2, "vouy ask: --no-save cannot be used with --resume"], [1, "vouy: session not found"], [2, "vouy ask: unknown provider nope"]] | got:  ... | cli.py:175
- `cli.fork_copies_a_session`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.fork_of_a_session_in_use`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.config_changes_one_setting`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.sessions_and_one_session`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.the_version`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.tides_for_the_app`: the exit status, with the errors This engine does not know that command yet. | wanted: 0 | got: 2 | cli.py:21
- `cli.signing_in_and_out_without_a_terminal`: the refusals | wanted: [[2, "", "usage: vouy logout [woozlit|google|codex|grok] [--disconnect]\n"], [1, "", "No MCP server named nope. vouy mcp list shows them.\n"]] | got: [[2, "", "This engine does not know that command yet.\n"], [2, "", "This engine does not know that command yet.\n"]] | cli.py:269

## context
- `compaction.on_request`: the command ends | wanted: end_turn | got: refusal | compaction.py:64
- `compaction.saved_turns_can_be_searched`: the search | wanted to find: <saved_search query=["apples"] matches="2"> | in: Unsupported tool: read_tool_result | compaction.py:90
- `compaction.nothing_to_compact`: an empty session | wanted: {"code": -32600, "message": "No context to compact."} | got: null | compaction.py:102
- `compaction.on_its_own_when_the_context_fills`: the engine asked for notes | compaction.py:113
- `compaction.the_setting_moves_the_point`: a low setting compacts | compaction.py:131
- `compaction.when_the_provider_says_too_long`: the turn ends well | wanted: end_turn | got: refusal | compaction.py:141
- `compaction.bad_notes_are_asked_for_again`: a second request | wanted: 2 | got: 0 | compaction.py:155
- `compaction.when_the_notes_fail`: the answer to the command | wanted: {"code": -32603, "message": "Compaction failed. Try /compact again."} | got: null | compaction.py:167
- `compaction.compaction_survives_a_reload`: the compacted part | wanted to find: <compacted_conversation> | in: {"model": "fake-model", "stream": true, "stream_options": {"include_usage": true}, "messages": [{"role": "system", "content": "# Identity and context\n\nYou are vouy, a local coding CLI assistant with tool access. Vouy is built by Woozlit (https://vo.uy).\n\nYou work in the user's real local workspace. It is the source of truth for code, docs, comman ... | compaction.py:185
- `compaction.compacting_twice_keeps_the_first_words`: the first compaction is kept aside | wanted to find: Earlier compactions are saved whole as L1 | in: {"model": "fake-model", "stream": true, "stream_options": {"include_usage": true}, "messages": [{"role": "system", "content": "# Identity and context\n\nYou are vouy, a local coding CLI assistant with tool access. Vouy is built by Woozlit (https://vo.uy).\n\nYou work in the user's real local workspace. It is the sourc ... | compaction.py:199

## core
- `tools.the_model_is_offered_the_same_tools`: the names and their order | wanted: ["read_file", "glob_files", "grep_files", "edit_file", "write_file", "shell", "subagent", "toolbox", "update_plan", "ask_user_question", "web_fetch", "read_tool_result"] | got: ["read_file", "glob_files", "grep_files", "edit_file", "write_file", "update_plan"] | tools_other.py:18
- `tools.ask_user_question_asks_the_client`: the answer should be JSON | got: 'Unsupported tool: ask_user_question' | _bench.py:151
- `tools.ask_user_question_can_be_dismissed`: the turn goes on without an answer | wanted: ["end_turn", "(user cancelled the question)"] | got: ["end_turn", "Unsupported tool: ask_user_question"] | tools_other.py:65
- `tools.ask_user_question_refuses_bad_input`: 12 differences | ask_user_question {"questions": []} | wanted: '(ask_user_question: provide 1 to 20 questions)' | got: 'Unsupported tool: ask_user_question' | ask_user_question {"questions": []} | the client should see the status completed, it saw failed | ask_user_question {} | wanted: '(ask_user_question: missing required array "questions")' | got: 'Unsupported tool: ask_user_question' | ask_user_question {} | the  ... | _bench.py:143
- `tools.read_tool_result_pages`: timed out waiting for the response to request 4 | tools_other.py:120
- `tools.read_tool_result_refuses_bad_input`: 9 differences | read_tool_result {} | wanted: 'read_tool_result requires string field "handle"' | got: 'Unsupported tool: read_tool_result' | read_tool_result {"handle": "zz"} | wanted: 'read_tool_result failed for handle zz: ResultHandleNotFound. No exact match exists in the active tool-result store; handles are session-scoped and must be copied exactly from the tool result preview.' | got: 'Unsupported tool: read_t ... | _bench.py:143
- `tools.unknown_tools_and_repeated_mistakes`: 2 differences | read_file {"path": "gone"} | wanted: 'Path not found: gone\n\nThis exact call has already failed 2 times this turn with the same arguments. Do not retry it unchanged.' | got: 'Path not found: gone' | read_file {"path": "gone"} | wanted: 'Path not found: gone\n\nThis exact call has already failed 3 times this turn with the same arguments. Do not retry it unchanged.' | got: 'Path not found: gone' | _bench.py:143

## files
- `tools.read_file_refuses_bad_input`: the prompt was refused | got: {"jsonrpc": "2.0", "id": 4, "error": {"code": -32603, "message": "InvalidToolArguments"}} | _bench.py:123
- `tools.read_file_keeps_pictures_from_a_text_model`: 1 differences | read_file {"path": "dot.png"} | wanted a match of: '\\[Tool\\ images\\ were\\ retained\\ but\\ not\\ sent:\\ this\\ model\\ does\\ not\\ accept\\ inline\\ images\\ and\\ no\\ vision\\ fallback\\ is\\ available\\.\\ Ask\\ the\\ user\\ to\\ attach\\ the\\ image\\ directly\\ or\\ switch\\ to\\ a\\ vision\\-capable\\ model\\.\\]\\\nSaved\\ images:\\ image\\-result\\-[0-9a-f]{64}\\.txt\\.\\ Use\\ read_tool ... | _bench.py:143
- `tools.write_file_outside_the_workspace`: 2 differences | write_file {"path": "../out2.txt", "content": "x\n"} | wanted: 'file mutation preparation failed: approved target no longer matches the call' | got: 'wrote out2.txt (2 bytes)' | write_file {"path": "../out2.txt", "content": "x\n"} | the client should see the status failed, it saw completed | _bench.py:143

## hooks (no contract yet)
- `hooks.what_each_event_tells_the_hook`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.hooks_wait_for_trust`: the tool runs | wanted to find: hi | in: Unsupported tool: shell | hooks.py:89
- `hooks.hooks_are_off_without_the_setting`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.a_changed_file_loses_its_trust`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.before_a_tool_a_hook_can_refuse`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.before_a_tool_status_two_refuses`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.before_a_tool_a_broken_hook`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.before_a_tool_a_hook_can_change_the_call`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.before_a_tool_a_hook_can_make_it_ask`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.a_hook_allows_in_place_of_the_person`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.a_hook_refuses_in_place_of_the_person`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.the_model_hears_why_a_hook_refused`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.after_a_tool_a_hook_can_replace_the_result`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.a_hook_can_stop_the_turn`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.a_prompt_hook_can_block`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.a_prompt_hook_can_add_and_change`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.a_stop_hook_keeps_the_turn_going`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.session_start_context`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.a_matcher_is_a_pattern`: the status of hook trust: This engine does not know that command yet. | wanted: 0 | got: 2 | hooks.py:33
- `hooks.the_hook_commands_for_the_app`: the answer should be JSON | got: '' | _bench.py:151
- `hooks.the_hooks_of_a_folder_wait_for_trust`: trust | wanted: 0 | got: 2 | hooks.py:301

## mcp
- `mcp.a_stdio_server_of_the_session`: the answer should be JSON | got: 'Unsupported tool: toolbox' | _bench.py:151
- `mcp.the_server_gets_a_proper_handshake`: something the scenario reads is missing (IndexError: list index out of range) | mcp.py:88
- `mcp.the_next_page_of_tools`: the answer should be JSON | got: 'Unsupported tool: toolbox' | _bench.py:151
- `mcp.an_http_server`: the results | wanted: ["{\"server\":\"web\",\"tool\":\"mcp_web_say\",\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"said x\"}],\"isError\":false}}", "{\"server\":\"web\",\"tool\":\"mcp_web_fail\",\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"it went wrong\"}],\"isError\":true}}"] | got: ["Unsupported tool: toolbox", "Unsupported tool: toolbox"] | mcp.py:117
- `mcp.an_http_server_that_streams`: the result from the stream | wanted to find: said x | in: Unsupported tool: toolbox | mcp.py:138
- `mcp.an_http_server_that_wants_a_login`: with a token the tool runs | wanted to find: said y | in: Unsupported tool: toolbox | mcp.py:154
- `mcp.servers_of_the_profile`: the tool of a profile server | wanted to find: looked with KEY=k2 | in: Unsupported tool: toolbox | mcp.py:163
- `mcp.servers_of_the_profile_only_on_request`: a client that did not ask for them | wanted: ["No tool named mcp_demo_look is in the toolbox. Use toolbox search to find it."] | got: ["Unsupported tool: toolbox"] | mcp.py:171
- `mcp.ask_mode_asks_before_a_tool`: the questions; an answer for the session covers the tool | wanted: [["Demo to say", "other", {"text": "a"}, ["allow_once", "allow_always", "reject_once"]], ["Demo to look", "other", {}, ["allow_once", "allow_always", "reject_once"]]] | got: [] | mcp.py:182
- `mcp.a_rejected_tool_does_not_reach_the_server`: what the model hears | wanted: ["{\"error\":{\"type\":\"tool_permission_denied\",\"tool_name\":\"mcp_demo_say\",\"message\":\"Permission denied by user\",\"reason\":\"user_denied\",\"denied\":true,\"suggestion\":\"The tool did not run. Do not retry unchanged; explain the denial or use a safer allowed alternative.\"}}"] | got: ["Unsupported tool: toolbox"] | mcp.py:190
- `mcp.rules_for_tools_of_servers`: only the tool without a rule asks | wanted: 1 | got: 0 | mcp.py:200
- `mcp.a_tool_call_as_the_client_sees_it`: the tool call | wanted: {"history": ["pending", "in_progress", "completed"], "name": "mcp_demo_say", "title": "say", "kind": "other", "status": "completed", "rawInput": {"text": "a"}, "_meta": {"vouy": {"toolCall": {"internal": false, "mcp": {"server": "demo", "tool": "say"}}}}, "content": [{"type": "content", "content": {"type": "text", "text": "{\"server\":\"demo\",\"tool\":\"mcp_demo_say\",\"result\":{\"content\": ... | mcp.py:212
- `mcp.a_large_result_is_shortened`: the size of the result | seen: 25: Unsupported tool: toolbox ... Unsupported tool: toolbox | mcp.py:219
- `mcp.cancel_ends_a_slow_tool`: timed out waiting for the call to reach the server | mcp.py:229
- `mcp.a_server_that_crashes_comes_back`: the next call starts the server again | wanted to find: said again | in: Unsupported tool: toolbox | mcp.py:242
- `mcp.a_server_that_does_not_start`: the other server works | wanted to find: said a | in: Unsupported tool: toolbox | mcp.py:250
- `mcp.servers_end_with_the_engine`: the server runs | mcp.py:259
- `mcp.bad_servers_are_refused`: the refusals | wanted: [[-32602, "mcpServers must be an array"], [-32602, "Each stdio MCP server requires command"], [-32602, "Each MCP server requires name"], [-32602, "MCP server names must be unique: demo appears more than once"], null, [-32602, "MCP server command must be an absolute executable path"]] | got: [null, null, null, null, null, null] | mcp.py:269
- `mcp.the_mcp_command_edits_the_profile`: this file or folder is missing: home/.vouy/mcp.json | mcp.py:290
- `mcp.the_mcp_list_for_the_app`: the answer should be JSON | got: '' | _bench.py:151
- `mcp.the_mcp_command_shows_a_server`: the server | wanted: [0, {"name": "demo", "source": "profile", "transport": "stdio", "status": "ready", "error": null, "command": "/usr/bin/python3 /home/user/vouy/dream-trial/conformance/scenarios/_mcp_server.py"}] | got: [2, {"name": null, "source": null, "transport": null, "status": null, "error": null, "command": null}] | mcp.py:313

## permissions
- `permissions.ask_mode_asks_before_a_command`: the number of questions | wanted: 1 | got: 0 | permissions.py:68
- `permissions.ask_mode_asks_before_a_change`: the questions | wanted: [["write_file", "file_mutation", "edit"], ["edit_file", "file_mutation", "edit"]] | got: [["write_file", "write_file work space/b.txt", "edit"], ["edit_file", "edit_file work space/a.txt", "edit"]] | permissions.py:83
- `permissions.a_rejected_call_does_not_run`: the number of questions | wanted: 3 | got: 2 | permissions.py:104
- `permissions.allow_once_counts_once`: the same command asks again | wanted: 2 | got: 0 | permissions.py:114
- `permissions.allow_for_the_session_remembers_a_command`: only the exact command is remembered | wanted: ["echo hi", "echo other"] | got: [] | permissions.py:120
- `permissions.allow_for_the_session_survives_a_reload`: an answer for the session does not outlive the engine | wanted: 1 | got: 0 | permissions.py:137
- `permissions.allow_for_the_session_stays_in_its_session`: another session asks | wanted: 1 | got: 0 | permissions.py:146
- `permissions.risky_commands_say_why`: the titles | wanted: ["shell.run rm -r sub (risk: command may remove files forcefully; safer: inspect targets first)", "shell.run ls && rm a.txt (risk: command may remove files forcefully; safer: inspect targets first)", "shell.run ls (safer: use glob_files for discovery)", "shell.run cat a.txt (safer: use read_file for file inspection)", "shell.run grep one a.txt (safer: use grep_files for exact local search)", "she ... | permissions.py:155
- `permissions.full_access_asks_nothing`: everything ran | permissions.py:169
- `permissions.the_mode_can_change_between_turns`: ask mode asks | wanted: 1 | got: 0 | permissions.py:178
- `permissions.a_dismissed_question_does_not_run_the_call`: what the model hears | wanted: ["{\"error\":{\"type\":\"tool_permission_denied\",\"tool_name\":\"shell\",\"message\":\"Permission denied by user\",\"reason\":\"user_denied\",\"denied\":true,\"suggestion\":\"The tool did not run. Do not retry unchanged; explain the denial or use a safer allowed alternative.\"}}"] | got: ["Unsupported tool: shell"] | permissions.py:184
- `permissions.cancel_while_a_question_is_open`: timed out waiting for the question | permissions.py:208
- `permissions.cancel_without_an_answer_to_the_question`: timed out waiting for the question | permissions.py:225
- `permissions.rules_allow_and_deny_commands`: which commands ask | wanted: ["pwd", "echo a && touch b.txt", "echo a > c.txt"] | got: [] | permissions.py:238
- `permissions.full_access_ignores_the_rules`: full access runs without rules | seen: ["Unsupported tool: shell"] | permissions.py:259
- `permissions.auto_mode_lets_the_reviewer_decide`: a cleared command runs | seen: Unsupported tool: shell | permissions.py:283
- `permissions.the_reviewer_sees_the_exact_action`: something the scenario reads is missing (IndexError: list index out of range) | permissions.py:294
- `permissions.auto_mode_asks_when_the_review_fails`: the person is asked | wanted: 1 | got: 0 | permissions.py:308
- `permissions.host_tools_under_review_in_auto_mode`: only the review level is reviewed | wanted: [0, 1, ["ok", "ok", "ok"]] | got: [1, 0, ["ok", "ok", "ok"]] | permissions.py:359
- `permissions.one_word_rules`: everything is denied | wanted: ["{\"error\":{\"type\":\"tool_permission_denied\",\"tool_name\":\"shell\",\"message\":\"Tool access was denied by configured policy\",\"reason\":\"policy_denied\",\"denied\":true,\"suggestion\":\"The tool did not run. Do not retry unchanged; explain the configured policy blocker or use an allowed alternative.\"}}", "{\"error\":{\"type\":\"tool_permission_denied\",\"tool_name\":\"write_f ... | permissions.py:379
- `permissions.later_rules_win`: the rule for edits comes later | wanted: ["{\"error\":{\"type\":\"tool_permission_denied\",\"tool_name\":\"shell\",\"message\":\"Tool access was denied by configured policy\",\"reason\":\"policy_denied\",\"denied\":true,\"suggestion\":\"The tool did not run. Do not retry unchanged; explain the configured policy blocker or use an allowed alternative.\"}}", "wrote b.txt (2 bytes)"] | got: ["Unsupported tool: shell", "w ... | permissions.py:387
- `permissions.a_bad_rule_is_refused`: the message | wanted: {"code": -32603, "message": "Failed to load startup state"} | got: null | permissions.py:395

## search
- `tools.file_outline`: 19 differences | toolbox {"run": "file_outline", "arguments": {"path": "m.py"}} | wanted: '[outline] m.py (python, 8 lines, 3 symbols)\n 3: def helper(a):\n 6: class Shop:\n 7: def buy(self):\n' | got: 'Unsupported tool: toolbox' | toolbox {"run": "file_outline", "arguments": {"path": "m.py"}} | the client should see the status completed, it saw failed | toolbox {"run": "file_outline", "arguments": {"path": "n.rs"}}  ... | _bench.py:143
- `tools.regex_search`: 20 differences | toolbox {"run": "regex_search", "arguments": {"pattern": "def \\w+"}} | wanted: '[regex] 2 matches for def \\w+\n - m.py:3: def helper(a):\n - m.py:7: def buy(self):\n... skipped 1 binary or non-UTF-8 file\n' | got: 'Unsupported tool: toolbox' | toolbox {"run": "regex_search", "arguments": {"pattern": "def \\w+"}} | the client should see the status completed, it saw failed | toolbox {"run": "regex_se ... | _bench.py:143
- `tools.json_query`: 23 differences | toolbox {"run": "json_query", "arguments": {"path": "p.json", "query": "scripts.build"}} | wanted: '[json] p.json $.scripts.build = a string\n"make"\n' | got: 'Unsupported tool: toolbox' | toolbox {"run": "json_query", "arguments": {"path": "p.json", "query": "scripts.build"}} | the client should see the status completed, it saw failed | toolbox {"run": "json_query", "arguments": {"path": "p.json", " ... | _bench.py:143
- `tools.diff_files`: 14 differences | toolbox {"run": "diff_files", "arguments": {"path": "old.txt", "other_path": "new.txt"}} | wanted: '[diff] old.txt -> new.txt: 1 hunk, +1 -1 lines\n--- old.txt\n+++ new.txt\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n' | got: 'Unsupported tool: toolbox' | toolbox {"run": "diff_files", "arguments": {"path": "old.txt", "other_path": "new.txt"}} | the client should see the status completed, it saw failed | toolbo ... | _bench.py:143
- `tools.find_symbol`: 9 differences | toolbox {"run": "find_symbol", "arguments": {"name": "helper"}} | wanted: '[symbol] helper: 1 definition, 1 other line in 1 file (12 searched)\ndefinitions:\n - m.py:3: def helper(a):\nreferences:\n - m.py:8: return helper(LIMIT)\n... skipped 1 large, binary or unreadable file\n' | got: 'Unsupported tool: toolbox' | toolbox {"run": "find_symbol", "arguments": {"name": "helper"}} | the client should se ... | _bench.py:143
- `tools.git_history`: 12 differences | toolbox {"run": "git_history", "arguments": {"path": "old.txt"}} | wanted: '[git] commits to old.txt\nd5a4d02 2024-01-03 T: second one\naacd89e 2024-01-02 T: first one\n' | got: 'Unsupported tool: toolbox' | toolbox {"run": "git_history", "arguments": {"path": "old.txt"}} | the client should see the status completed, it saw failed | toolbox {"run": "git_history", "arguments": {}} | wanted: '[git] com ... | _bench.py:143
- `tools.git_history_needs_a_repository`: 1 differences | toolbox {"run": "git_history", "arguments": {"path": "a.txt"}} | wanted: 'git_history: a.txt is not in a git repository.' | got: 'Unsupported tool: toolbox' | _bench.py:143
- `tools.folder_tree`: 10 differences | toolbox {"run": "folder_tree", "arguments": {}} | wanted: '[tree] . (13 files, depth 2)\nz/ (1)\n q/ (1)\nbad.json\nbinary.dat\nc.json\nd.md\nempty.txt\ng.go\nm.py\nn.rs\nnew.txt\nold.txt\np.json\nt.ts\n... skipped 1 entry named node_modules outside a git repository; pass path to search one\n' | got: 'Unsupported tool: toolbox' | toolbox {"run": "folder_tree", "arguments": {}} | the client should see ... | _bench.py:143

## shell
- `tools.shell_runs_commands`: 21 differences | shell {"command": "echo out; echo err >&2; exit 3"} | wanted a JSON object, got: 'Unsupported tool: shell' | shell {"action": "run", "command": "pwd", "cwd": "x"} | wanted a JSON object, got: 'Unsupported tool: shell' | shell {"action": "run", "command": "pwd", "cwd": "x"} | the client should see the status completed, it saw failed | shell {"command": "pwd"} | wanted a JSON object, got: 'Unsupported  ... | _bench.py:143
- `tools.shell_reads_the_startup_files`: 4 differences | shell {"command": "echo [$FROM_START]"} | wanted a JSON object, got: 'Unsupported tool: shell' | shell {"command": "echo [$FROM_START]"} | the client should see the status completed, it saw failed | shell {"command": "echo [$FROM_START]", "profile": "clean"} | wanted a JSON object, got: 'Unsupported tool: shell' | shell {"command": "echo [$FROM_START]", "profile": "clean"} | the client should see the  ... | _bench.py:143
- `tools.shell_tells_commands_about_the_session`: 2 differences | shell {"command": "echo $VOUY_SESSION_ID"} | wanted a JSON object, got: 'Unsupported tool: shell' | shell {"command": "echo $VOUY_SESSION_ID"} | the client should see the status completed, it saw failed | _bench.py:143
- `tools.shell_refuses_bad_input`: 14 differences | shell {} | wanted: '{"error":{"code":"invalid_shell_request","executed":false,"problems":["action is required."]}}' | got: 'Unsupported tool: shell' | shell {"command": ""} | wanted: '{"error":{"code":"invalid_shell_request","executed":false,"problems":["command must contain 1-65536 bytes."]}}' | got: 'Unsupported tool: shell' | shell {"command": "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx ... | _bench.py:143
- `tools.shell_shortens_large_output`: the shortened result | seen: wanted a JSON object, got: 'Unsupported tool: shell' | tools_shell.py:90
- `tools.shell_makes_binary_output_safe`: 2 differences | shell {"command": "printf 'a\\000b\\377c\\n'"} | wanted a JSON object, got: 'Unsupported tool: shell' | shell {"command": "printf 'a\\000b\\377c\\n'"} | the client should see the status completed, it saw failed | _bench.py:143
- `tools.shell_stops_at_the_deadline`: 1 differences | shell {"command": "bash slow.sh", "timeout_ms": 400} | wanted a JSON object, got: 'Unsupported tool: shell' | _bench.py:143
- `tools.shell_shows_output_while_it_runs`: timed out waiting for the first line before the command ends | tools_shell.py:113
- `tools.shell_keeps_a_command_running`: ValueError: not enough values to unpack (expected 4, got 0)
- `tools.shell_stops_a_running_command`: something the scenario reads is missing (IndexError: list index out of range) | tools_shell.py:178
- `tools.shell_offers_a_terminal`: something the scenario reads is missing (IndexError: list index out of range) | tools_shell.py:198
- `tools.shell_commands_end_with_the_engine`: the command outlives the turn | tools_shell.py:209
- `tools.cancel_ends_a_running_command`: timed out waiting for the command to run | tools_shell.py:219
- `tools.several_commands_run_in_one_step`: the result belongs to its call | wanted to find: n0\n | in: Unsupported tool: shell | tools_shell.py:238

## skills
- `skills.the_menu_lists_skills_of_every_folder`: something the scenario reads is missing (StopIteration: ) | skills.py:19
- `skills.no_skills_no_heading`: something the scenario reads is missing (StopIteration: ) | skills.py:19
- `skills.two_skills_with_one_name`: 1 differences | toolbox {"open": "same"} | wanted: 'Skill "same" is ambiguous. Retry with the name and one advertised location: work space/.vouy/skills/same", home/.vouy/skills/same".' | got: 'Unsupported tool: toolbox' | _bench.py:143
- `skills.opening_a_skill`: 14 differences | toolbox {"open": "bake"} | wanted: '<skill_content name="bake" home/.vouy/skills/bake" resource="SKILL.md" complete="true">\n---\nname: bake\ndescription: Bakes.\n---\nDo the thing.\n\n</skill_content>' | got: 'Unsupported tool: toolbox' | toolbox {"open": "bake"} | the client should see the status completed, it saw failed | toolbox {"open": "bake", "kind": "skill"} | wanted: '<skill_content name="ba ... | _bench.py:143
- `skills.a_long_skill_comes_in_parts`: the whole skill | wanted: Complete skill content exceeds max_tool_result_bytes (32768 bytes). No complete instructions were loaded. | got: Unsupported tool: toolbox | skills.py:83
- `skills.a_slash_name_brings_the_skill`: the message of the user | wanted: /bake two loaves please, for the whole family tonight | Explicitly invoked skill content for this query: | Use every successfully loaded skill for this query. Report blocked or ambiguous requests. | Follow each skill's complete instructions and required resources before substantive work. | If a skill cannot be followed, state the blocker instead of silently substituting another workf ... | skills.py:105
- `skills.a_rule_can_deny_skills`: 3 differences | toolbox {"open": "bake"} | wanted: '{"error":{"type":"tool_permission_denied","tool_name":"toolbox","message":"Tool access was denied by configured policy","reason":"policy_denied","denied":true,"suggestion":"The tool did not run. Do not retry unchanged; explain the configured policy blocker or use an allowed alternative."}}' | got: 'Unsupported tool: toolbox' | toolbox {"open": "cook"} | wanted: '<sk ... | _bench.py:143
- `skills.a_new_skill_can_be_opened_at_once`: 2 differences | toolbox {"open": "late"} | wanted: '<skill_content name="late" resource="SKILL.md" offset="0" next_offset="58">\n---\nname: late\ndescription: Came later.\n---\nDo the thing.\n\n</skill_content>' | got: 'Unsupported tool: toolbox' | toolbox {"open": "late"} | the client should see the status completed, it saw failed | _bench.py:143
- `skills.the_skills_command`: no model request | wanted: [] | got: ["POST /v1/chat/completions 12130 bytes, 6 messages, 6 tools"] | skills.py:147
- `skills.broken_skills_do_not_stop_the_engine`: something the scenario reads is missing (StopIteration: ) | skills.py:19
- `tools.toolbox_opens_tools`: 18 differences | toolbox {"open": "install_skill"} | wanted: '{"type":"function","name":"install_skill","description":"Install a skill into vouy\'s skill storage when the user asks. Pass the source as given; vouy checks it.","inputSchema":{"type":"object","properties":{"source":{"type":"string","description":"GitHub repo, local path, skills.vo.uy URL, owner/repo@skill, or an `npx skills add` command."},"skill":{"type ... | _bench.py:143
- `tools.toolbox_lists_its_tools_to_the_model`: 1 differences | toolbox {"open": "nope"} | wanted: 'Nothing named nope is in the toolbox menu. Use toolbox search to find it.' | got: 'Unsupported tool: toolbox' | _bench.py:143
- `tools.toolbox_searches`: 8 differences | toolbox {"search": "json"} | wanted: '{"skills":[],"mcp_tools":[],"counts":{"skills":0,"mcp_tools":0,"tools":1},"total_matches":{"skills":0,"mcp_tools":0,"tools":1},"mcp_state":"unavailable","tools":[{"name":"json_query","description":"Read one value from a JSON file by path, such as scripts.build or items[0].name, or check that a","arguments":{"type":"object","properties":{"path":{"type":"string","de ... | _bench.py:143
- `tools.toolbox_refuses_bad_input`: 8 differences | toolbox {} | wanted: 'toolbox needs one of open, run, or search' | got: 'Unsupported tool: toolbox' | toolbox {"open": "file_outline", "run": "x"} | wanted: 'toolbox takes exactly one of open, run, or search' | got: 'Unsupported tool: toolbox' | toolbox {"run": "nope"} | wanted: 'No tool named nope is in the toolbox. Use toolbox search to find it.' | got: 'Unsupported tool: toolbox' | toolbox {"search ... | _bench.py:143
- `tools.toolbox_runs_listed_tools_too`: 4 differences | toolbox {"run": "read_file", "arguments": {"path": "old.txt"}} | wanted: '<path>old.txt</path>\n<content>\n1\ta\n2\tb\n3\tc\n</content>' | got: 'Unsupported tool: toolbox' | toolbox {"run": "read_file", "arguments": {"path": "old.txt"}} | the client should see the status completed, it saw failed | file_outline {"path": "d.md"} | wanted: '[outline] d.md (markdown, 6 lines, 2 symbols)\n 1: # Top\n 3: ## ... | _bench.py:143
- `tools.install_skill_from_a_folder`: 10 differences | toolbox {"run": "install_skill", "arguments": {}} | wanted: 'install_skill field "source" is required' | got: 'Unsupported tool: toolbox' | toolbox {"run": "install_skill", "arguments": {"source": "{workspace}/empty"}} | wanted: 'No matching skills were installed into vouy from work space/empty.' | got: 'Unsupported tool: toolbox' | toolbox {"run": "install_skill", "arguments": {"source": "{workspace ... | _bench.py:143

## web
- `tools.web_fetch_refuses_private_and_bad_addresses`: 14 differences | web_fetch {} | wanted: 'web_fetch field "url" is required' | got: 'Unsupported tool: web_fetch' | web_fetch {"url": 5} | wanted: 'web_fetch field "url" must be a string' | got: 'Unsupported tool: web_fetch' | web_fetch {"url": "nonsense"} | wanted: 'web_fetch url must start with http:// or https://' | got: 'Unsupported tool: web_fetch' | web_fetch {"url": "file:///etc/passwd"} | wanted: 'web_fetch ur ... | _bench.py:143
<!-- conform-tools end -->
