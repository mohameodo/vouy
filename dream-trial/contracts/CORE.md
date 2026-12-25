# CORE (developer: core)
Owns src/main.dream, src/acp/, src/agent/turn.dream, src/tools/registry.dream, dream.toml, dream.lock, build.sh.

## What the running engine offers to modules
`src/acp/client.dream`
- `pub enum Reply { Result(String) Error(String) Cancelled Closed Full }` (JSON text of the result or error)
- `pub service Client`
  - `fn request(method: str, params: str) -> Reply` sends a JSON-RPC request to the app and waits. Only the waiting task is held. The id is made by the engine.
  - `fn notify(method: str, params: str)`
  - `fn update(session: str, update: str)` sends `session/update` with this update object (JSON text)
  - `fn wants_notices() -> bool`

## How a tool is called
1. `need(context, arguments)` is asked first. The turn loop turns the Need into a permission check and the question to the user. A tool never asks for permission itself.
2. `run(context, arguments)` runs in its own task with an Arena as Alloc (freed after the call). Services in scope: Alloc, Fs, Io, Proc, Net, Clock, Rand, Env, Progress, Client. Use only what you need. `run` must not fail: make a ToolOutput with failed = true. For a cancel, `fails Cancelled` is allowed and wanted when you wait in Io.
3. State that must outlive a call (running shells, saved results, plans) belongs to a service or a struct that your module defines. Write in your contract how to make it and how to end it.
4. Need.Nothing means the tool is safe and runs without a question.

## Order of one step
model stream, then each tool call in the order the model gave, then the next model step.

## Build and run
`./build.sh` in dream-trial makes out/vouy-dream and replaces it atomically. `out/vouy-dream acp` is the server.

## JSON with unknown members: src/json/tree.dream
`read_tree(text) -> Tree fails TreeError` gives an owned tree (no leak on a Heap), keeps number text and member order, refuses more than 256 levels. `tree.get(name)`, `text_at`, `truth_at`, `whole_at`, `items()`, `members()`, `compact()`. `quoted(text)` gives a JSON string. Anyone may use it.

## State shared by tasks: src/acp/cell.dream
`Cell.of(value)`, `cell.with(|mut v| ..)`, `cell.look(|v| ..)`. A second task waits until the cell is free, also when the body waits for a file or a lock. Never enter the same cell twice in one task: that hangs.

## State of out/vouy-dream
Build with `./build.sh` (-O, replaced atomically). Only core builds into out/; for your own experiments build elsewhere with `dream build -o`.
All modules are plugged in: sessions, transport, settings, permissions, tools, servers, skills, hooks, subagents, compaction, `ask`, the commands and tides.
ARCHITECTURE.md has the map of the program, the order of a prompt and the list of what is missing.

## Ports of the turn loop: src/agent/model.dream
Services Model, Hear, Book, Bench, Gate, Outline, Room, Hooks, News. src/agent/turn.dream runs one prompt with them and with an Arena for each model step.
Subagents and `vouy ask` can call `run_turn` with their own handlers.
