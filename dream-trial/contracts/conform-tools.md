# conform-tools

Scenarios for the groups `tools`, `permissions`, `mcp`, `skills`, `compaction`, `subagents`, `hooks` and `cli`, on top of `contracts/conformance.md`.

Run one area: `python3 conformance/run.py ENGINE --group tools --only shell`.

`conformance/scenarios/_bench.py` holds the shared helpers:
- `Row(tool, arguments, wanted, failed=False)`: one tool call and the exact text the model must see. `wanted` is a string with `{workspace}` and `{home}` filled in, a compiled pattern for a full match, a dict for JSON results without the clocks, or a function that returns a complaint.
- `table(world, rows, mode="full-access")`: runs the calls one per step in one session and reports every row that differs.
- `inner(name, arguments)`: the arguments of `toolbox` that run a tool from the toolbox.
- `place(world, files)`: writes files below the workspace.

`conformance/scenarios/_mcp_server.py` is a small MCP server for stdio and HTTP.
All wanted texts were seen from the real engine v0.1.41.

`conformance/scenarios/_report.py` runs all eight groups on `out/vouy-dream` (or the engine you name) and writes the part of `contracts/FAILURES.md` between the conform-tools marks again. It leaves the rest of the file alone.

Seen in the real engine and kept as they are, so ask before you copy them:
- A refusal that carries a reason (a `PermissionRequest` hook that denies, or a refused question of a subagent) ends the turn with `InvalidToolHistory` on `openai-chat-completions` and `anthropic-messages`. `appendPermissionFeedback` in src/core/agent/runtime/tool_batch.zig puts a tool_call_id on a user message, and the check of the history refuses that. It works on `openai-responses`. The scenarios for the reason run there. On chat completions they only want that nobody is asked and that nothing runs, so an engine without the bug passes too.
- `write_file` on `../name` in full access is refused with "approved target no longer matches the call", while an absolute path outside the workspace is written.
- A session that is open in the engine while a new skill arrives can open it, but its toolbox menu, and that of new sessions in the same process, does not list it.
- `ask --allow-all`, which app/src/integrations.rs uses, is not a flag of the engine: exit status 2.

Not covered: commands that would destroy a machine or a home. No scenario sends one, because an engine that fails the check would run it. The commands in use are harmless even when they run. Also not covered: a real sign-in, `tides run`, and web pages from outside.
