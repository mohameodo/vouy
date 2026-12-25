# cli: src/cli/ and src/auth/
Owner: cli. Text returned is owned by the Alloc in scope.

## For core: every command except `acp` and `ask`
`src/cli/command.dream`
- `pub fn run_command(arguments: [str], workspace: str) -> i32 needs Alloc, Web, Env, Fs, Io, Clock, Rand, Proc, Net, Out, Err, ServerTrust`. arguments come without the program name. It gives the exit status and never ends the process.
- It runs --version, help, login, logout, session, sessions, hook, mcp and config. Other commands of the real engine print that they are not in this engine yet and give 1. An unknown word close to a known one gives 2, any other word gives 1.
- Provide `Net` with TLS and the proxy of the environment, `Web = RealWeb {}` (src/auth/web.dream) and `ServerTrust` (src/hooks/command.dream) first.

`src/cli/ask.dream`
- `pub enum AskStart { Run { job: AskJob, printer: AskPrinter } End(i32) }`
- `pub fn start_ask(arguments: [str], workspace: str) -> AskStart` reads flags, prompt (also from stdin) and image paths. arguments come without the word `ask`. On a bad call it has printed the reason.
- `AskJob`: prompt, pictures, provider, model, effort, permission (ask, auto, full-access), fast, ultrafast, provider_order, provider_strict, system, bare, save, resume (a session id that was found), command_seconds, settings (`Setting { key, value }`), prompt_permissions, workspace. None means not said.
- `pub service AskWatch`: `started(session, model, provider)`, `text(text)`, `tool_started(call, name, title, target, arguments)`, `tool_ended(call, status, output)`, `notice(topic, tone, text)`, `blocked(call, name, title, arguments)`. status is completed, failed or denied. arguments is the JSON of the call. Secrets are masked by the printer.
- `Showing { printer }` is the handler. It looks at the printer, it does not own it.
- `AskEnd`, all fields with defaults: exit_code, model, served_model, provider (resolved by the gateway, "" prints null), session, steps, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens (`Option<i64>`), error (a code, "" for none), message (printed as `vouy ask: ..`), note (printed as it is), auth_failure (JSON or ""), interrupted (gives 130 and prints no result).
- `printer.finish(end) -> i32` prints the result and gives the exit status.

    match start_ask(words[1..], workspace) {
        End(status) => Proc.exit(status)
        Run { job, printer } => {
            let end = { provide AskWatch = Showing { printer }; run_job(job) }
            Proc.exit(printer.finish(end))
        }
    }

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
