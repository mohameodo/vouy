# Known differences from the original engine

This list compares the Dream engine with the engine of Vouy 0.1.41, which is written in Zig. State of 2026-12-25. The first part is for people who use Vouy. The second part is for developers.

# For users

## What was tried, and what was not
- Everything was checked with a made-up model provider on the same computer. No real provider was called in these checks.
- Linux on Intel and AMD had the most checks. ARM Linux ran only in an emulator. Nothing ran on a real Mac.
- On real Windows only an earlier version ran, on one computer with Windows 11. The window and the sign-in to Grok worked. Saving a chat failed. This is repaired, but the repair ran only in Wine, a program that imitates Windows.
- The packages are not signed. Windows and macOS warn about them, and Smart App Control in Windows 11 can block them.

## What is missing
- There is no interface in the terminal. Without a command, the launcher opens the app.
- `vouy mod`, `vouy slack` and `vouy teams` say that they are not in this engine yet. `vouy upgrade` replaces nothing.
- The Google sign-in needs a secret that only the real release has.
- When an MCP server answers that you must open a link first, you see this as an error. The original leads you to the link.
- There is no build for Macs with Intel processors, and macOS must be 14.4 or newer.

## What you may notice
- In Auto mode, a git command asks you when the settings or hooks of the repository could start a program. The original runs some of these commands without a question.
- In Auto mode, a change to a file in `.git` or `.vouy`, or to files such as `.gitconfig`, is reviewed more often.
- When the automatic review of a subagent's action failed and you then refuse the action, the subagent hears it and goes on. In the original the subagent ends with an error.
- When a hook denies an action, the model hears the reason and goes on. The original ends the turn with an error.
- Secrets in the flags of a command, such as `--token x`, are hidden on its card. The original shows them. Neither engine hides secrets in the output of a command.
- The output of a command in terminal mode is shown while it runs. The original shows it at the end.
- Stopping a command can take up to about a second when it has started a program that goes on by itself.
- Instructions (AGENTS.md) beside a file outside the project are not loaded. The original loads them when it may read them without a question.
- When the disk is full or read-only, a chat that could not be saved must be opened again before it can go on. The original does the same.

## Memory and speed
Measured on Linux on a busy computer, one or two runs for each number, against the original engine. Times are rough.

| | Dream | Original |
|---|---|---|
| Memory after two prompts | 9 MiB | 13 MiB |
| Memory after 200 prompts | 13 MiB | 23 MiB |
| Most memory while opening a chat of 2000 turns | 18 MiB | 16 MiB |
| Start until the engine answers | 8 ms | 4 ms |
| Open a chat of 2000 turns | 60 ms | 224 ms |
| First prompt after opening an old chat of 2000 turns | 2.0 s | 1.1 s |

- Very large chats need more memory than in the original. A chat with a log of 287 MB took about twice as much when it was last measured: 1172 MB against 613 MB to open it, 2342 MB against 1002 MB for the next prompt. That was before the newest work on memory and was not measured again.
- The first prompt after opening an old chat that was never summarised saves all of its turns. This happens once and takes longer the longer the chat is: 7.4 s against 4.4 s with 5000 turns. With 12000 such turns both engines refused the prompt. A chat that you make in the app is summarised on the way and should not get there.
- These numbers are for the engine only. The window is a program of its own and needs much more: about 220 MB on Linux without a graphics card. This engine does not change that. A change to the app that saves about 20 MB is ready in `dream-patches-app/memory.patch`, but it is not in the packages, because the app must be built again for it.
- The memory on real Windows was not measured for this list.
- On Windows, when the window is in the background for 30 seconds, "Vouy Dream.exe" asks Windows to take unused memory back from the window and the engine. The number in the Task Manager should fall then, and rise again when you use the window. This was built and called in Wine, but its effect was not seen there.

## Windows
- Commands and hooks run in PowerShell. Hooks written for a Unix shell do not work. The original tries `/bin/sh` for hooks and fails there.
- Paths are shown with forward slashes.
- Commands are asked about or reviewed more often, because fewer of them are known to be safe.
- Commands cannot call tools of MCP servers with `vouy mcp call`. The model itself can. The original has the same limit.
- Terminal sessions of the agent did not work in Wine and were not tried on real Windows.
- Windows PowerShell 5.1 and links between folders were not tried.
- Keys are in a file that is as private as your user folder.
- The Windows package keeps its data apart from a real Vouy. So it starts empty, and it finds no chats of other programs to import. README.txt in the package tells more.

## macOS
- Keys that the real Vouy saved in the Keychain are not found.
- Certificates of a company that are only in the Keychain are not used, unless `SSL_CERT_FILE` names a file with them. Names that only a VPN knows may not be found.
- When you stop a command, a program that it started and that detached itself can go on.

# For developers

## Commands and protocol
- `tides run` and `tides serve` belong to the app program. The launcher in `launcher/` sends them there, see README.md.
- `acp --log-file` and the `--control-` flags answer that they are not in this engine yet.
- `status --json` has an empty `build_revision`.
- `ask --no-save` may use a terminal for a command. The Zig engine wants a saved session for that.
- When the gateway searches the web, `ask` says "Searching web" without the words of the search, and names it `web_search` in the events. The Zig engine shows the words and names it `exa_search`. In JSON, `final_output` holds only the text after the search.
- `--tool-placement`: a tool that is started through `toolbox` is named by what it does, not as "Running shell request". `update_plan` works there at once. The Zig engine first asks the model to try again.
- `command_result` counts all output as `stdout_bytes`. The Zig engine counts `stderr_bytes` apart.
- A stopped turn shows and ends the calls that did not start one by one. The Zig engine shows all of them first. It also sends one more `usage_update`.
- `session/new` and `session/load` answer "Invalid params" when `params` is a list. The Zig engine says "Invalid hooks".
- A message with an id and a damaged `method` key gets no answer.
- Settings that are nested deeper than 512 levels are refused.
- Read calls of one reply run one after the other. The Zig engine runs them at the same time.
- `_vouy/tides` and `tides` read the local time zone from TZ or /etc/localtime on Unix. On Windows they use the current difference to UTC.

## Processes and permissions
- Each command on Linux and macOS runs under a helper, which is this program started as `vouy-dream __vouy_hold_command__`. The Zig engine has such a helper too, but there a signal to it stops the command. Here TERM, INT and HUP to it do nothing.
- On Linux, `VOUY_COMMAND_ID` finds the programs that left the process group of a command. A program that clears its environment and leaves the group is not found. Programs of hooks have no such mark.
- In auto mode, harmless commands such as `git status` skip the review, also with the user's shell profile. As in the Zig engine, they are reviewed when the startup files define one of their words, and the command does not run when the startup files changed after the check. On Windows the profile is never loaded.
- In auto mode, other spellings of a global package install, such as `npm install -gf x` or `--global=true`, and installs into another folder, such as `-C`, `--dir` or `--cwd`, are reviewed. The Zig engine runs them without a review. Some rare spellings, such as `npm install --userconf=x` or `yarn install --modules-folder x`, still run without one in both.
- The check of a repository's git settings looks at the folder where the command runs. `cd other && git ..` and `git -C other ..` are judged by the reviewer.
- On Windows a command never gets the shortcut for safe commands with fixed programs. An allow rule and the list of harmless commands count only when PowerShell cuts the command into the same words as a Unix shell.
- A question for permission shows the whole input, also secrets. The logs keep the arguments as they are, as in the Zig engine.
- A call of `vouy mcp call` that needs the safety review outside of a turn waits for the next turn of the agent.
- After a refused sign-in to an MCP server, the Zig engine sends one more `tools/call`. The door for `vouy mcp call` stays open until the engine ends.

## Sessions and compaction
- When another program holds the lock of the session list, a turn goes on and adds its row later. The Zig engine waits.
- After tool calls, the log has the recovery record in the same write as the results. The Zig engine writes it on its own just before them. The fields are the same. The log of a subagent is written step by step.
- After a compaction inside a turn, the runtime context from the start of the chat is saved. The Zig engine saves the current one. Both engines open such chats.
- At a context window of 40000 tokens, some random test chats are compacted at another point or keep another number of messages.
- The summaries that some Claude and GPT models write themselves on the gateway are not used. Our own summary is used, as the Zig engine does when that fails.
- There is no cache warming.
- A first compaction with more records than one session may hold fails with "Compaction could not confirm saved context". The Zig engine says "TooLarge". The search for a name in `src/agent/record_store.dream` goes through the whole list and may cost part of the time.

## Models and Grok
- `vouy models` without a login names the way to sign in and ends with 1. The Zig engine says AuthenticationRejected for Codex and Grok, and shows the public list for the gateway and Google. `--json` has no `name` for models of the gateway and Google.
- `vouy usage` can not read the usage of the gateway, Codex or Grok. It says so and ends with 1.
- After the Grok login has ended, the next prompt says to run `vouy login grok`. The Zig engine sends the old token once more.

## Older notes
These come from earlier comparisons and were not checked again for this list.
- An extra `accept: text/event-stream` header goes to the gateway.
- Small texts differ for some wrong flags and for the output of a stopped command with colour codes.
- See `contracts/REQUESTS.md` for open points between modules.
