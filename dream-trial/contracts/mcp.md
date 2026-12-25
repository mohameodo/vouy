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
- `call(hub, session, tool, arguments, cap) -> ToolOutput needs Alloc, Io, Progress`: progress goes to Progress.output. A cancelled task tells the server.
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

## Not in this version
Questions from a server to the user (elicitation), `vouy mcp call`, resources and prompts (the Zig engine has none either), servers shared between vouy processes, servers from mods, the macOS Keychain, a repeat of a sign-out that the server did not confirm.
