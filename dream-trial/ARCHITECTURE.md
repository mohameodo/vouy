# The vouy engine in Dream

One program, `out/vouy-dream`, does the work of the Zig engine for the desktop app: `vouy-dream acp` speaks the Agent Client Protocol over stdin and stdout, `ask` answers one prompt, and other commands manage sessions, servers, hooks, settings, sign-in and tides. It reads and writes the same files in `~/.vouy`. Licence: AGPL-3.0-or-later.

Build with `./build.sh`. Run dream commands from this folder, because dream.toml names the http and tls packages.

## Folders
- `src/main.dream` chooses the command and gives the program its real services.
- `src/acp/` is the server. `server.dream` reads messages and owns the open chat, `prompt.dream` prepares and runs one prompt, `gate.dream` asks for permission, `nursery.dream` runs subagents, `asking.dream` runs `ask`, `client.dream` and `wire.dream` do requests to the app, `cell.dream` holds state that tasks share.
- `src/agent/` is the turn. `turn.dream` is the loop, `model.dream` lists the services it needs, `talk.dream` keeps the conversation and its session, `route.dream` picks the connection, `hooking.dream` calls hooks, `context*.dream` write what the model is told, `compaction*.dream` shorten long chats.
- `src/tools/` has the tools. `registry.dream` is the table with one line for each tool.
- `src/provider/` streams from models, `src/session/` has the log files, `src/config/` the settings, `src/permissions/` the rules, `src/process/` running shells, `src/mcp/` servers, `src/skills/`, `src/hooks/`, `src/agents/`, `src/auth/`, `src/cli/`, `src/monitor/` tides, `src/json/`, `src/core/` shared types.
- `contracts/` has one page for each module. `conformance/` plays scenarios against this engine or the Zig engine. `bench/bench.py ENGINE OTHER` measures two engines side by side in about a minute.

## Tasks
The server has one reader task, one writer task, one task that owns the open chat, one desk for shells, one hub for servers, one team for subagents, and one task for each running prompt or child. Tasks share state only through a `Cell` or messages. The owner task never waits for a prompt, so cancel, mode changes and questions work during a turn.

## One prompt
1. `server.dream` checks the prompt and answers small talk without tools.
2. `prepare` loads skills, project rules and runtime facts. System messages stay the same bytes in a chat, so that the provider can cache them. Only the project instructions are read again for each prompt. Later changes are added to the newest message, also after each step with tool calls.
3. `run_turn` repeats steps: compact when needed, stream the model, plan each call (hooks, scoped rules), then for each call check, ask for permission, run and send the result. Each step has its own Arena, which is freed after it.
4. Every finished step is in the session log before the next one starts. A stopped turn is closed in the log, so that a chat can go on after a stop or a crash.
5. When a subagent has a report, a new turn of the same prompt reads it.

## Rules that must hold
- A tool never asks for permission. It says what it needs, and `gate.dream` decides. A host tool with an approval map always asks.
- `run_turn` sees the outside only through services, so tests can give it scripted ones.
- Nothing may panic on data from outside.
- When stdin closes, the server ends its prompts, shells, servers and children, tells the SessionEnd hooks, and exits with 0.

## Known differences from the Zig engine
- There is no terminal interface.
- `tides run` and `tides serve` belong to the app program. The launcher in `launcher/` sends them there, see README.md.
- When another program holds the lock of the session list, a turn goes on and adds its row later. The Zig engine waits.
- After tool calls, the log has the recovery record in the same write as the results. The Zig engine writes it on its own just before them. The fields are the same.
- `_vouy/tides` and `tides` read the local time zone from TZ or /etc/localtime on Unix. On Windows they use the current difference to UTC that the system gives.
- On Windows, paths are kept and shown with forward slashes. Commands and hooks run in PowerShell. The Zig engine tries /bin/sh for hooks and fails there.
- In auto mode, a git command asks a person when the settings or hooks of the repository could start a program. The Zig engine runs some of these commands without a question.
- In auto mode, harmless commands such as `git status` or `node -v` skip the review only with the clean shell profile. With the user's profile, which is the default, they are always reviewed. The Zig engine skips the review there too, unless the startup files change the command.
- On Windows, a command never gets the shortcut for safe commands with fixed programs. An allow rule and the list of harmless commands count only when PowerShell cuts the command into the same words as a Unix shell. All else asks or is reviewed.
- On Windows there is no door for `vouy mcp call`, as in the Zig engine. Private files rely on the access list of the user folder.
- When a PermissionRequest hook denies a call, the model hears the reason and the turn goes on. The Zig engine ends the turn with the error InvalidToolHistory.
- Project instructions beside a file outside the workspace are not loaded. The Zig engine loads them when the model may read them without a question.
- A mode change during a turn counts for the main agent at once. A running subagent keeps its mode until its next turn.
- `ask --no-save` may use a terminal for a command. The Zig engine wants a saved session for that.
- See contracts/REQUESTS.md for open points between modules.
