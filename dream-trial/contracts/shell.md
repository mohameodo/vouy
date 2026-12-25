# shell: src/tools/shell/ and src/process/
Owner: shell

## Running shells live in a Desk
Commands that go on after their call need state that outlives the call. `src/process/desk.dream`:
- `pub service Shells` with the handler `pub struct Desk`. `pub fn new_desk() -> Desk needs Alloc, Io`.
- Make ONE for the whole process, under the process Heap (not an Arena), and provide it for everything:
  `provide Shells = new_desk()`. In scope at that place: Alloc (Heap), Io, Proc, Fs, Env, Users, Rand, Clock.
- `Shells.serve() fails Cancelled`: run it as ONE long task beside the main loop. It hosts every running command.
  Cancel it (and wait for it) at the end of the process: it kills all commands with their groups.
- `Shells.close_owner(session)` when a chat is closed: kills and forgets the commands of that chat. Does not wait.

## Tool
`src/tools/shell/shell.dream`
- `pub fn face() -> ToolFace needs Alloc`
- `pub fn need(context: ToolContext, arguments: str) -> Need needs Alloc, Fs, Shells`: RunCommand for run, Nothing for interact, stop and bad arguments
- `pub fn run(context: ToolContext, arguments: str) -> ToolOutput needs Alloc, Io, Fs, Proc, Clock, Rand, Progress, Shells fails Cancelled`
  Works with an Arena as Alloc. Partial output goes to Progress.output. When its task is cancelled the command that it started is killed, and Progress.stopped gets the handle of its output.
  `npx skills add ..` and `bunx .. skills add ..` go to `skills.install.run_command` in place of a shell.
- `ToolOutput.command_result`: the JSON object that the real engine sends as `command_result` in the last tool_call_update of a command that ended.
- `pub fn runs_plain(arguments: str) -> bool needs Alloc`: true when no startup files are read (for names_clear)
- `pub fn shell_path(arguments: str) -> String needs Alloc, Shells`: the shell of the call

`src/tools/shell/monitor.dream`: face, need, run without services but Alloc. The real engine does not offer `monitor` over ACP, so do not list it for the model.

## Saved output
Every command with output saves it and names it in `command_result.output_file`. Output that is cut or escaped also has a `full_output_handle` for the model:
`vouy-command-replay-{12 hex}-{sha256 hex}.bin`. Its bytes are the file
`{session_folder}/blobs/{sha256 hex}`, mode 0400, in the format of the real engine: `FXRPLY01`, then frames of
1 byte stream (0), 8 bytes little endian length, the bytes. `src/process/replay.dream`: `pub fn replay_text(file: [u8]) -> Option<Vec<u8>> needs Alloc`.

## Quiet commands and fast output
`Shells.observe(number)` answers a `Seen` with `is_long_quiet`, `uses_processor` and `writes_files`. A running command without a terminal that printed nothing for 120 s gets a `quiet_notice` in each result. `VOUY_TEST_SHELL_QUIET_NOTICE_MS` (100 to 120000) changes the limit.
`Shells.watch(number, true)` keeps all new output for `take_fresh` and slows the reader when 1 MiB waits, so the app gets every byte. End it with `watch(number, false)`. A live update has at most 64 KiB.

## Helper for other modules
`src/process/launch.dream`: run one program with input, limits and a kill of its whole group. See the signatures in the file:
- `pub fn launch(order: Launch) -> Launched needs Alloc, Io, Proc, Fs fails LaunchError, Cancelled`
