# cli: src/cli/ and src/auth/
Owner: cli. Text returned is owned by the Alloc in scope.

## For core: every command except `acp` and `ask`
`src/cli/command.dream`
- `pub fn run_command(arguments: [str], workspace: str) -> i32 needs Alloc, Web, Env, Fs, Io, Clock, Rand, Proc, Net, Out, Err, ServerTrust`. arguments come without the program name. It gives the exit status and never ends the process.
- It runs --version, help, login, logout, session (with fork and recover), sessions, hook, mcp, config, tides, status, doctor, usage, models, permissions, theme, workspace, provider, completion, upgrade, credits and crew. mod, slack and teams print that they are not in this engine yet and give 1. An unknown word gives 2. `upgrade` changes nothing and says how to get a newer trial build.
- `src/main.dream` first calls `read_front(words)` of src/cli/launch.dream. It takes off `--lang` and checks the flags before the command. `Front.Stop(status)` ends the process. `--context-limit`, `--tool-placement`, `--add-dir` and `--no-additional-dirs` count for one run. `--control-*` is not in this engine yet and gives 1.
- `read_acp(words)` of the same file reads the flags of `acp`. Mode, provider and model take effect through `LaunchValues`, an `Env` that puts the chosen values over the environment. Effort and speed go the same way. `--log-file` gives 1 with a clear text.
- `src/cli/health.dream` has status, doctor, usage and models. doctor starts no MCP servers, reads no themes and does not ask built-in providers about the login; it says so. `--fix` removes old folders of sessions that are gone.
- `src/cli/saved.dream` has session and sessions, `src/cli/transcript.dream` the view of one session. `Store.fork_whole(id, turn, host) -> Forked { id, copied_agents, files_complete }` and `Store.recover(id, host)` make the copies.
- Provide `Net` with TLS and the proxy of the environment, `Web = RealWeb {}` (src/auth/web.dream) and `ServerTrust` (src/hooks/command.dream) first.

`src/cli/ask.dream`
- `pub enum AskStart { Run { job: AskJob, printer: AskPrinter } End(i32) }`
- `pub fn start_ask(arguments: [str], workspace: str) -> AskStart` reads flags, prompt (also from stdin) and image paths. arguments come without the word `ask`. On a bad call it has printed the reason.
- `AskJob`: prompt, pictures, provider, model, effort, permission (ask, auto, full-access), fast, ultrafast, provider_order, provider_strict, system, bare, save, resume (a session id that was found), command_seconds, settings (`Setting { key, value }`), prompt_permissions, workspace. None means not said.
- `pub service AskWatch`: `started(session, model, provider)`, `text(text)`, `tool_started(call, name, title, target, arguments)`, `asked(call, name, arguments)` for a question, which gives a record and no event, `command_text(text)` for the output of a running command (stderr), `tool_ended(call, status, shown, output, command_result)`, `notice(topic, tone, text)`, `recovery(note)` with the JSON of a model request that was sent again, `blocked(call, name, title, arguments, is_auto, by_rule)`. status is completed, failed or denied. shown is what a person reads, output what the model reads, command_result the JSON of a command or "". arguments is the JSON of the call. Secrets are masked by the printer.
- `Showing { printer }` is the handler. It looks at the printer, it does not own it.
- `AskEnd`, all fields with defaults: exit_code, model, served_model, provider (resolved by the gateway, "" prints null), session, steps, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens (`Option<i64>`), error (a code, "" for none), message (printed as `vouy ask: ..`), note (printed as it is, not with --json), auth_failure (JSON or ""), interrupted (gives 130 and prints no result).
- `printer.finish(end) -> i32` prints the result and gives the exit status.

    match start_ask(words[1..], workspace) {
        End(status) => Proc.exit(status)
        Run { job, printer } => {
            let end = { provide AskWatch = Showing { printer }; run_job(job) }
            Proc.exit(printer.finish(end))
        }
    }

`--config` values are checked by `read_setting(home, key, raw)` of src/config/command.dream, put in `job.settings` and laid over the settings by `override_settings` in `run_ask`. A session that is resumed keeps its model and its folder.

The printer takes only the updates of the session of the run. What subagents say and do is not shown; `AskEnd.agents` (`AgentUse { name, session, usage }`) gives their usage as `subagents`.

`src/cli/drafts.dream` has `start_draft(name, words, folder, home)` and `publish_draft(name, text, folder)` for pr and issue. src/main.dream runs the draft like ask and gives it to `gh` with `--create`.

A search that the gateway runs is no tool call: `AskWatch.searching(call, what)` gives a line and the two events, named web_search.

Core checks what needs the settings: an unknown provider (exit 2, `unknown provider X; expected gateway, google, codex, grok, or a name under "providers" in ~/.vouy/settings.json or an installed mod`), a missing credential and the values of `job.settings`.

## After a sign-in
`src/cli/desks.dream` has `ProviderDesk { choose_after_login(provider) -> Option<Switched> fails DeskError }`. `run_command` provides the real one, `Chooser` of src/cli/choose.dream: it loads the model list with the new login and saves provider, model and credential source. `Missing` is for tests.

## For providers: saved logins
`src/auth/access.dream`
- `pub enum Login { Codex Grok Google Woozlit }`, with `label()`, `source()` and `advice(why: AuthError) -> String` (the text for the user).
- `pub struct Pass { token, account, expires_at_ms: i64, team_slug }`. account is the ChatGPT-Account-ID for Codex, x-userid for Grok, the email for Google and the team id for Woozlit.
- `pub fn open_pass(login: Login, folder: str, how: Freshness = IfNeeded) -> Option<Pass> needs Web, Env, Fs, Io, Clock, Alloc fails AuthError`. folder is `home.root`. None: not signed in. It refreshes under the lock of the real engine, so processes of both engines can run beside each other.
- `Freshness` is in src/auth/subscription.dream: `IfNeeded`, `Force`, `Stored`, `Rejected(token)` for the token that the server refused with 401.
- `pub fn has_login(login: Login, folder: str) -> bool` reads the file only.
- `pub fn send_kept(login: Login, folder: str) -> Option<Claimed>` sends sign-outs that an earlier run could not send.

`src/auth/fault.dream`: `AuthError` with `code()` and `advice(label)`.
`src/auth/keys.dream`: `save_key` and `drop_key` for the files `api-key` (`GATEWAY_KEY`) and `gemini-api-key` (`GEMINI_KEY`).
`src/auth/web.dream`: `Web { send(request: WebRequest) -> WebAnswer fails WebFault }`. `RealWeb { seconds: 15 }` follows no redirects and sends the user agent `vouy/0.0.20` unless the request has its own.

## Files in ~/.vouy, the same as in the real engine
chatgpt-auth.json, grok-auth.json, google-auth.json, auth.json (Woozlit), each with a .lock beside it, and the *-revocations.json files. Mode 0600, folder 0700.

## Google client secret
The secret is empty in this source. VOUY_TEST_GOOGLE_CLIENT_ID and VOUY_TEST_GOOGLE_CLIENT_SECRET count only when VOUY_TEST_GOOGLE_TOKEN_URL is an address on this computer. Without them it is missing, so `vouy login google` says that there is no Google client secret.
