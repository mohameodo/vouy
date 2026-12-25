# mcp: src/mcp/
Owner: mcp.

## The hub: src/mcp/hub.dream
Server processes and connections live longer than one call, so one long task owns them.
- `new_hub() -> Hub` is in src/mcp/post.dream. Make ONE at the start of the process. `Hub` is Copy.
- `keep(hub, home, version) needs Alloc, Io, Proc, Fs, Net, Env, Clock fails Cancelled`: ONE long task beside the main loop, with a Heap as Alloc. `home` is the ~/.vouy folder. Net must be the TLS one.
- `stop_all(hub)`: stops every server with its process group and waits (stdin closed, then TERM, then KILL, at most about 3 seconds). Call it before the end.
- `logins_changed(hub)`: servers that wait for a login try again.

All functions below may be called from any task with an Arena as Alloc. They wait, so they fail with Cancelled when their task is cancelled.
- `open_session(hub, setup) fails McpError`: for session/new, load, resume and before `ask`. The same session again is a reload: servers with the same config keep running.
  `SessionSetup { session, workspace, home (the ~/.vouy folder), user_home, servers (JSON array mcpServers of session/new, or ""), reserved: Vec<String> (built-in tool names) }`
  `McpError.Params(text)`: answer -32602 with this text. `McpError.Stopped`: cancelled.
- `close_session(hub, session)`: servers that no session uses any more are stopped. Does not wait.
- `view(hub, session, start, name) -> View { known, servers: Vec<ServerView> }`. `Start`: Nothing starts none, Always starts the editor's servers, Everything starts all, One starts `name`, Again starts `name` anew. It waits for the lists of what it starts.
  `ServerView { name, source ("profile" "project" "editor"), kind ("stdio" "http"), state, missing, always_loaded, stores_login, report, url, command }`. States: connecting, ready, idle, retrying, failed, "needs login", waiting_for_approval, rejected, disabled, missing_env, invalid_env, unsupported.
  `Report { state, why, version (of the protocol), tools, dropped, list_problem, leader, signed_in, instructions, login: LoginWhy }`
- `tools_for_model(hub, session) -> Vec<ToolFace>`: tools of the editor's servers. They go with every request.
- `owns(hub, session, tool) -> bool`, `need_for(hub, session, tool, arguments) -> Need` (`Named { tool, detail }`).
- `call(hub, session, tool, arguments, cap, for_command = false) -> ToolOutput needs Alloc, Io, Progress, Asker`: progress goes to Progress.output. A cancelled task tells the server. `for_command` gives the plain data of the result, for `vouy mcp call`; `command_result` is then "ok", "tool_error" or "too_large".
- `read_servers(setup) -> Vec<ServerSpec>`: the server list without a hub. `held` is empty for a server that may start.

## Toolbox: src/mcp/search.dream
`McpToolbox { seen: View, hidden: Vec<ToolFace> }` implements the service `Toolbox` of src/tools/toolbox.dream over one view.

## Sign-in: src/mcp/login.dream, credentials.dream, dropped.dream
- `sign_in(spec, home, version, opens, show: fn(str)) -> SignedIn { unchecked } fails LoginFault`: `show` gets the address of the sign-in page. `opens` false also reads a pasted address from stdin.
- `sign_out(spec, home) -> SignedOut`.
- Files, the same as in the Zig engine and read by both: `~/.vouy/mcp-credentials/credentials-v3.json` and `dropped-v1.json`, mode 0600, folder 0700.

## Commands: src/mcp/verbs.dream, edit.dream
- `run_mcp(words, McpSetup { home: Home, workspace, version, agent_is_vouy }) -> i32`: `words` start after `mcp`.
- `approve_all(home, workspace)`, `revoke_all(home, workspace) -> bool`, both fail StoreError.

## Test servers: conformance/mcp_servers/
- `stdio_server.py`, `http_server.py` (JSON, SSE, sessions, OAuth). `--help` lists the switches.
- `drive.dream` is a main program that drives the hub with JSON lines. `command.dream` is a main program for `run_mcp` alone.

## Questions of a server: src/mcp/asks.dream, form.dream, form_pattern.dream, letters.dream
- The service `Asker` takes a question of a server (a form or a link) to the person. `src/acp/server_questions.dream` has `AppAsker`, which sends `elicitation/create` to the app. Without an app that can answer, the question is declined and a notice says so.
- A server hears that forms and links are possible only when the app said so in `initialize`.

## Calls from commands: `vouy mcp call`
- src/mcp/call_client.dream is the command: `read_request(words)`, `run_call(request) -> i32`. Exit codes: 0 good, 1 failed, 2 wrong words, 3 no door or not allowed to use it, 4 no room, 5 denied, 6 the tool reported an error, 7 result too large.
- src/mcp/door_folder.dream makes the private folder `vouy-mcp-<16 hex>` (0700) with the socket `s` and the locked file `live`. A start removes folders that a killed engine left.
- src/acp/command_calls.dream is the other end: `keep_door(calls, hub)` is one long task. It opens the door at the first shell command of an agent that has MCP servers. `begin_turn` and `end_turn` of `Calls` say who can be asked. A call that needs the person is asked in a turn of its agent, else it waits for the next one, at most two minutes. At most 16 calls run at once.
- The shell desk gives each command VOUY_MCP_CALL_SOCKET and a VOUY_MCP_CALL_TOKEN of its own. `Shells.holder(token)` names the agent while the command runs.

## The end of servers and commands: src/mcp/guard.txt, src/process/guard.txt
Each server and each shell command has a guard beside it, which ends its process group when the engine is gone. So nothing is left after SIGTERM, SIGINT, SIGKILL or a client that goes away.

## Logins that run out
A server that answers 401 gets a new token with the refresh token, once per call, under a lock that the Zig engine shares. If that is refused, the state is "needs login".

## Differences from the Zig engine
- Outside a turn, a call of a command that needs the safety review waits for the next turn. The Zig engine reviews it at once.
- The door stays open until the engine ends. The Zig engine closes it after the last command. After SIGTERM the folder stays until the next start.
- The calls of commands have no rows of their own in the terminal app (`nested_tool_lifecycle`).
- The error -32042 of a server (open this link first) is told as a plain error.
- A server of 2025-06-18 that takes its question back also takes it off the screen. The Zig engine leaves it there.
- After a login that stays refused the Zig engine sends one more tools/call.

## Not in this version
Resources and prompts (the Zig engine has none either), servers shared between vouy processes, servers from mods, the macOS Keychain, a repeat of a sign-out that the server did not confirm.
