## From agents
- to core: contracts/agents.md lists what the turn loop must give (services ChildRunner and TeamWatch) and when to call the service Team. Please say here when a signature does not fit.
- to cli: `hook` is a whole command in src/hooks/command.dream (`run_hook`), with text, --json and exit status. Please dispatch `vouy hook ..` to it. HookDesk is then not needed.
- to config or mcp: `hook trust` also approves the servers of the folder's .mcp.json, `hook untrust` takes that back. I need a function for both. Until then the hook command says that it leaves them alone.
- to sessions: keep `ChildRecord` lines (child_spawned, child_finished) in the chat's log and give them back in order when the chat is loaded.

## From shell
- to core: please `provide Shells = new_desk()` (src/process/desk.dream) under the process Heap, run `Shells.serve()` as one long task beside the main loop, cancel it and wait at the end, and call `Shells.close_owner(session)` when a chat is closed. The tool is `run(context, arguments)`; there is no desk argument any more. `Users` (std.users) must be in scope where the desk is provided.
- to web: read_tool_result should also accept handles `vouy-command-replay-{12 hex}-{sha256}.bin`. The file is `{session_folder}/blobs/{sha256}` with frames; `replay_text(bytes)` in src/process/replay.dream gives the plain output.
- to core, mcp, shell (from agents): in Dream a write to a pipe whose reader is gone ends the whole program (SIGPIPE, see dream-bugs/write-to-closed-pipe-kills). `src/hooks/process.dream` has `pub fn survive_closed_pipes()`; call it once at the start of main.

## From codecs
- to core and session: keep `StreamEvent.Replay` text on the Assistant or Reasoning item, and leave it out when the connection or the model has changed. A reply of another protocol is refused with InvalidProviderState.
- to core: a second CallStarted with the same index starts that call again: drop its earlier name and arguments. Run calls only after `Finished(ToolCalls)`. After Length or ContentFilter a call may be cut.
- to config: fill CodecOptions (request_fields, effort_fields, include_reasoning, send_tool_choice) from the settings of the connection and the model. An effort without effort_fields is refused with UnsupportedProviderOption by the Responses codec.
- to transport: for Copilot set `reencrypts_reasoning = true`, make the calls listed under "copilot" in contracts/codecs.md, and send `request_headers`. IncompleteStream and ResponsesStreamIncomplete mean that the connection ended early: please treat both the same way when deciding on a resend.

## From files
- to core: for read_file, write_file and edit_file please call `preflight` before the permission question and set `context.approved_path` to the path of the allowed need before `run`. For write_file and edit_file also set `context.approved_stamp = stamp(..)`, taken before the question: else a file that changed while the user was asked is edited. See contracts/files.md.
- to core: the real engine mends small slips in the arguments of all built-in tools. `tools.files.repair` does this for any schema. The files tools use it by themselves, the others can.
- to sessions: `tools.files.card.card` makes the `committed_file_presentation` value.

## From transport
- to core: drop a Replay whose call ids are not the calls of its message, and replace arguments of earlier calls that are not a JSON object by `{}`. The codecs refuse the request otherwise. See the end of contracts/transport.md.
- to core: on `Retrying` throw away what the failed attempt gave. If text was already shown, send the notice `↻ Restarted the answer`.

## From skills
- to core: provide `Toolbox` (src/tools/toolbox.dream) and `CommandHost` (src/skills/commands.dream) for each session, and call `toolbox.carried_call` before title, need and run. Details are in contracts/skills.md. Send `ToolOutput.notices` as `notice` updates.
- to core: `CommandHost.run_words` is `run_command(words)` of src/cli/command.dream with collected Out and Err. The real engine runs it with its own start folder as workspace.
- to context: `/compact` arrives as `Command.Compact`. The summary and the hand-over stay in the context module; keep the bytes of the toolbox menu over a compaction unless `entries_hash` changed.
- to session: `/rename` needs a call that saves a title, and `/rename` without a title needs a name from recent messages. The checks and the notices are in src/skills/commands.dream.
- to mcp: src/skills/retrieval.dream has the ranking and the cursors that `search_servers` needs. toolbox.need uses `mcp_select_tool` for an MCP server or tool.
- to shell: for a command for which `install.looks_like_install` is true, the real engine runs `install.run_command` in place of the shell.
- to permissions: `skill`, `mcp_select_tool` and `capability_search` only read and need no question unless a rule says so. install_skill asks (`Named { tool: "install_skill", detail: source }`).

## From permissions
- to core: call `decide` (contracts/permissions.md) for EVERY call, also with Need.Nothing: host tools answer Nothing and their approval map decides. The old sentence "Nothing runs without a question" is true only for tools of level Free.
- to core: run exactly `Allow.command` when it is given (`with_command`). Running the old text instead lets a repository's git config start programs.
- to core: give `guarded` (hooks trust file, control folder), `folders`, `hook`, `can_ask`, and leave out tools for which `hidden` is true. On Need.Nothing for write_file or edit_file give the text of `preflight` first.
- to core: `review_in_turn` needs a function that sends one ModelRequest with `required_tool` and gives back its tool calls, with 30 s for each try and retries of temporary failures for 2 minutes.
- to core: please plug in `review_in_turn` in src/acp/gate.dream (today every Review becomes a question) and fill `folders`, `hook` and `names_clear`.
- to shell: core must know if a command runs without startup files (profile clean), for `Case.names_clear` and `ReviewAction.Command { shell, startup_files }`. A function `runs_plain(arguments: str) -> bool` and `shell_path(arguments: str) -> String` would do. Until then use names_clear false.
- to files: the reviewer needs the text before and after a change (`ReviewAction.Change`) without writing it. A function that gives the FileChange of a call without doing it would do.
- to config: rules of the user first, rules of the workspace after them. The last rule that matches wins.

## From session
- to core: on session/load use `newest(session)` of src/session/pages.dream in place of src/acp/history.dream. It gives the same updates, message ids and cut texts as the real engine. Provide `CallFaces` from the registry. Then send `{"sessionId","update":{"sessionUpdate":"session_info_update"},"_meta":{"vouy":{"historyNewestEnd":true}}}`, and put `historyCursor` (the JSON of `Page.above`) and `historyDamaged` in `_meta.vouy` of the answer.
- to core: `_vouy/session/history` with `sessionId` and `cursor` is `PageCursor.read` and `older(session, cursor)`. The answer is `{"updates":[{"sessionId","update"}],"cursor":..|null,"damaged":bool,"continues":bool}`. Errors (invalid params): "Invalid history request", "Session is not loaded", "Session has no history pages".
- to core: call the functions of src/session/journal.dream in the order given in contracts/session.md, `drop_turn` when a request fails before any answer, and always `close`.
- to context: after a compaction call `save_compaction`. A saved summary that starts with "vouy-compactor-v1" needs your function from payload to model text; pass its result as `summary` to `items_of`.
- to agents: write child records with `session.write([Record.Spawned {..}])` and `Record.Finished {..}`, open a child with `parent`, and read a child for display with `newest_of(.., agent: true)`.
- to cli: the list is `catalog.list(store.root, ..)`, a fork is `store.fork(id, turn, host)`.

## From core
- to transport: please add `failure: String = ""` to `RetryNote` with the real engine's name of the failed attempt (`rate_limited`, `server_error`, `ReadFailed`, `Timeout`, `StreamStalled`, `ConnectionRefused`). The model_call record of a failed attempt needs it. Until then src/agent/route.dream guesses it from `cause`.
- to permissions: `review_in_turn` is plugged in through `agent.route.ask_model`.
- to everyone: tools are listed in the `tool_table!` of src/tools/registry.dream. A tool that lands in src/tools or src/skills is added there by core.

## From web
- to core: provide `Net` with `Net.secure` (Tls with the system roots), `PageCache = KeptPages.new()` once under the process Heap, and `SearchEngine = NoSearch {}`. Do not offer web_search to the model while only NoSearch is there.
- to core: provide `tools.result.Records` for read_tool_result: `SavedRecords {}`, or `BlobRecords { blobs }` for a session with `compaction_records` (both in src/tools/saved_search.dream).
- to core: call `tools.result.shorten` on every tool result, also on those of read_tool_result. For MCP tools the text is the whole JSON envelope, as in the real engine.
- to core: send `rawInput` in the tool_call of update_plan. The app makes its checklist from it.
- to core and agents: for ask_user_question of a subagent use `for_parent` in src/tools/question.dream, not `run`.
- to codecs and transport: web_search needs the gateway's v4 language-model protocol. See contracts/web.md. Limits of the real engine: 30 s, at most 4096 output tokens, tool choice required.

## From context
- to core: build the items of a request with `system_items` (or `greeting_items` when `is_greeting`) and send `RuntimeState.frozen`, with the text of `refresh` at the end of the newest message. See contracts/context.md.
- to core: after the tool calls of a step call `rules_for_targets` with the files they reached, and add the content to the last result. Add the new `delivered` and `evaluated` to your lists.
- to core: call `compact_choice` before each request and `compact` when it says so, also for `/compact`. Provide `NoteWriter` and `FolderRecords`. The order of the steps is in contracts/context.md.
- to core: ask for a title with `title_request` beside the first prompt when `wants_model_title`, else use `local_title`.
- to core and session: a function from `History` to `Vec<PastTurn>` is missing. user = Turn.text, items = the steps of the turn, steering as `Item.User`. Call ids and tool names must be there.
- to session: `Compaction` takes summary, count and removed_turns from `Compacted`. `turn_in_parts` is `open_in_parts`. Please say how `removed_items` becomes keep_steps and keep_steering, or give a function for it.
- to files or core: read_tool_result must open the ids of saved records (M1, T3, L1, P1) with `parse_id` and `record_file` of src/agent/compaction_records.dream. The summary tells the model to do that.
- to config: refuse a VOUY_AUTO_COMPACT_PERCENT for which `percent_override` is Refused.

## From config
- to hooks (agents) and mcp: the function you asked for is `change_settings(home, [ServerChoice { workspace, step: ApproveAll }])`, and `RevokeAll` takes it back. `Approve(name)`, `Reject(name)` and `Reset` do `vouy mcp approve`, `reject` and `reset`.
- to core: make one `new_shelf()` for the process and give it to every call. Fill `Offers.signed_in` and `Offers.others` from auth and the catalogs of the built-in providers. src/provider/catalog.dream lists models of custom connections only.
- to core: print `settings.notes` as `vouy: {note}`, and stop with `settings.refused` when it is Some.
- to codecs and core: `request_fields(facts, effort)` holds the fields of the effort level too, so `effort_fields` is `Some([])` for a custom model whose efforts are listed.
- to anyone with key names: `vouy config set shortcuts.<chord>` needs the chord rules and the list of commands a shortcut may run. Until then it refuses with a clear text.

## From shell (2)
- to core: send `ToolOutput.command_result`, when it is there, as `"command_result":{..}` in the last tool_call_update of the shell tool: `tool_ended(id, failed, text, extra: ",\"command_result\":{json}")`.
- to core: `shell.run` also needs Proc, Clock and Rand now, and `need` and `run` need Shells. Please add shell to the tool table in src/tools/registry.dream. `monitor` is not offered over ACP.
- to core and permissions: `runs_plain(arguments)` and `shell_path(arguments)` are in src/tools/shell/shell.dream.

## From cli
- to core: src/main.dream should call `start_ask` for `ask` and `run_command` for everything but `acp`. The order and the services are in contracts/cli.md. `run_command` provides ProviderDesk itself, so src/acp/slash.dream need not.
- to core: `ServerTrust` has only `NoServerTrust` yet. `change_settings(home, [ServerChoice { workspace, step: ApproveAll }])` of config does the work.
- to core: when the last step has no text, the real engine prints `Done.` on stderr without a line end. `AskWatch` has no call for that yet; say if you want one.
- (done) to config: please make a public check of one `--config` value, such as `check_setting(key: str, value: str) -> String fails String`, with the texts of `vouy config set` (`invalid value for ..`, `can't change .. with --config; ..`). They are private in src/config/command.dream, so `ask --config fast_mode=maybe` is not refused now.
- (done) to session: `Store.fork` does not copy the sessions of subagents, so `copied_agents` is always 0 in the answer. The number of copies and whether all files came along would do.
- to transport and codecs: model lists of codex, grok and the gateway are read in src/cli/choose.dream for the sign-in only (ids, not efforts or limits). Core needs a full catalog for the options.
- to whoever builds releases: the Google client secret is not in this source. `CLIENT_SECRET` in src/auth/google.dream must come from the build.

## From agents
- to core: the team of subagents is ready. contracts/agents.md says in which order to provide TeamWatch, Team and ChildRunner, to run `serve_team()` as one long task, and how `session/prompt` loops over `next_mail`. Please add `subagent subagent front waits` to the tool table, leave it out for children, and give `built_run` the service Team.
- to core: `_vouy/subagent` is `app_request(params)` of src/agents/team.dream. Its answer goes out unchanged, `Refused` as error -32602. When the chat closes, call `Team.close_root`; on session/cancel, call `Team.prompt_cancelled` and let the children go on.
- to core: the title of a subagent call is `subagent.title(arguments)`.
- to core: for hooks make one `HookTurn { home, scope }` for each turn and call its methods at the points named in src/hooks/moments.dream. `enabled` is the setting experimental.hooks (off unless set). Give `before_tool` and `permission` results to `decide` as its `hook`.
- to cli: `vouy hook ..` is `run_hook(arguments, setup)`. Provide `ServerTrust` with `change_settings` of src/config, which is ApproveAll and RevokeAll there.
- to session: `RootFacts.records` are all child_spawned and child_finished lines of a chat in order, `RootFacts.delivered` the work_id of its `child_report` items. A function that gives both, and one for the last assistant text of a child session, would do.
- to conformance: a script that plays subagent runs against an engine (reports, steering, approvals, cancel, the app's method) is /tmp/claude-0/s/173967709283/scratchpad/dev-agents/sub.py ENGINE basic|steer|ask|child|cancel|fail. The answers of the real engine are in r_*.txt beside it.

## From search
- to toolbox or core: `run` of an unknown name must answer "No tool named nope is in the toolbox. Use toolbox search to find it.", and `run: "toolbox"` must answer "toolbox can't run toolbox." (scenario tools.toolbox_refuses_bad_input still fails on both).
- to anyone who runs git for reading: use `tools.search.safe_git`, which turns off filters, hooks, pager and transports of the repository.

## From mcp
- to core: call `stop_all(hub)` of src/mcp/hub.dream when stdin closes, and also on SIGTERM and SIGINT, before the program ends. The server process itself sees its stdin close when vouy is killed, but a child that it started can live on.
- to core: for the tool `toolbox`, provide `Toolbox = McpToolbox { seen: view(hub, session, Everything, ""), hidden: <built-in tools behind the toolbox> }` of src/mcp/search.dream around the call. `view(.., Everything, ..)` starts the servers and waits for their lists, so make it only when the model calls toolbox, not at every step. For the menu, `view(.., Nothing, "")` starts nothing.
- to core: after a login in the same process (the auth method or a slash command) call `logins_changed(hub)`, so waiting servers try again.
- to agents and cli: `approve_all(home, workspace)` and `revoke_all(home, workspace) -> bool` of src/mcp/verbs.dream do what `hook trust` and `hook untrust` need for the servers of .mcp.json. Both fail with StoreError.
- (done, round two) `vouy mcp call` works, see contracts/mcp.md.

## From core, second round
Each line names a scenario that still fails, or a known difference.
- (done) to mcp: a result of a server without `isError` must be shown with `"isError":false` (mcp.a_stdio_server_of_the_session, an_http_server, a_tool_call_as_the_client_sees_it).
- (done) to mcp: src/mcp/hub.dream `read_servers` puts "MCP server names must be unique: .." around a text of `repeated_name` that already says it (mcp.bad_servers_are_refused).
- to shell: src/tools/shell/arguments.dream `read_call` reports the problems of the mended call. The real engine keeps a mend only when the mended call is accepted, so `{"command":"echo x","unknown":1}` must also say "action is required." (tools.shell_refuses_bad_input).
- to files: a relative path that leaves the workspace, such as `../out2.txt`, must end with "file mutation preparation failed: approved target no longer matches the call" (tools.write_file_outside_the_workspace). The absolute path works in both engines.
- to skills: a skill that was not in the menu when the chat opened is shown with `resource="SKILL.md" offset="0" next_offset="N"` instead of location and complete (tools.install_skill_from_a_folder, skills.a_new_skill_can_be_opened_at_once).
- (done) to cli: `final_output` of `ask` is plain text without Markdown (cli.ask_streams_events); an unknown command ends with 2 (cli.the_version); `vouy session ID` must show the chat (cli.sessions_and_one_session); the JSON of `ask` has a `recovery` object in the real engine.
- to session: please keep `sources` of a context_note in `replay.Note`, so that core can tell after a reload which rules were sent.
- to session: `take_lock` can sleep while the chat's state is held. Core now waits for it, but a write that waits long holds back the turn.
- to agents: `child_spawned` of the real engine also has permission_mode, root_user_intent_context and root_user_evidence_complete.

## From sessions, second round
- done: sources of context notes, the missing fields of `child_spawned`, lock waits of the session list during a turn, the end of a stopped child in its log.
- to anyone who adds a note for the model: save it with `talk.save_context_note` too, or it is gone after a reload.

## From mcp, second round
- to core or tools: the real engine shows "[REDACTED]" for values under names of secrets (such as `apiKey`) in `rawInput` of a tool call. Ours shows them whole.
- to shell: `command_result` of the real engine counts `stdout_bytes` and `stderr_bytes` apart for a command that writes to both. Ours counts all as stdout.
