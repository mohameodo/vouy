# Conformance suite

`python3 conformance/run.py ENGINE [--group G] [--only PATTERN] [--jobs 1..3] [--json FILE] [--interop OTHER] [--work FOLDER] [--keep] [--list] [--timeout-factor N]`

Exit status: 0 all passed, 1 a scenario failed, 2 wrong use. Prove a scenario on the real engine before you use it on ours.

## Adding scenarios

Put a file in `conformance/scenarios/`. The runner imports every `*.py` there. `lib/`, `run.py`, `core.py`, `provider.py` and `session.py` belong to conform-core.

```python
from lib import scenario, Reply, Call, equal, expect, contains, lacks

@scenario("tools", timeout=20)
def reads_a_file(world):
    (world.workspace / "a.txt").write_text("one\n")
    world.script(Reply(calls=Call("read_file", {"path": "a.txt"})), Reply(text="done"))
    session = world.session()
    equal(session.ask("Read the file a.txt and tell me about it")["stopReason"], "end_turn", "the turn ends")
    contains(world.provider.requests[-1].messages, "one", "the model sees the file")
```

The name becomes `tools.reads_a_file`. Raise `Skip("why")` to skip. `interop=True` marks a scenario that needs a second engine.

## world
- `home`, `workspace` (has a space in its name), `sessions` (the v2 folder), `environment` (dict, edit before an engine starts), `provider`
- `configure(protocol=..., settings={...}, model={...}, **connection)` rewrites settings.json. `write_settings(value)` writes it whole.
- `script(*replies)` queues model replies. A reply may be a function of the request.
- `engine(initialize=True, client=None, arguments=("acp",), other=False, environment=None) -> Engine`; `session(**params) -> Session` starts one engine and one new session
- `command(*arguments, other=False, cwd=None) -> CompletedProcess` runs the engine once
- `records(session_id)`, `index()` read files strictly: whole lines, JSON, CRC32C. `log_path(session_id)`
- `eventually(check, what, timeout=5)`; `leftovers() -> [(pid, command line)]` processes that still have this HOME

## Engine
`call`, `ok` (result or failure), `refused(method, params, code=None) -> error`, `start -> id`, `response(id)`, `notify`, `send(message or raw text)`, `send_bytes`, `until(check, what)`, `new_session`, `load_session(id)`, `resume_session(id)`, `close() -> exit status`, `kill()`, `wait_exit()`.
Lists: `received`, `updates` (whole params), `requests` (from the engine), `bad_lines`. `answers[method]` is a value or a function of params; returning None leaves the request open. An unknown method is answered with -32601. `client=` replaces `DEFAULT_CLIENT` for initialize.

## Session
`id`, `opened`, `ask(text or blocks) -> result`, `start -> id`, `finish(id)`, `cancel()`, `set(option, value)`, `option(id)`, `updates(kind=None)`, `text()`, `thoughts()`, `notices()`, `tools()` (one merged dict per call, with `history` of statuses), `until_text(part)`, `close()`.

## provider
`requests` (POST: `path`, `headers` in lower case, `body`, `messages`, `tools` as names, `user_text()`, `client_gone`), `model_requests` (GET), `models` (list or None for 404), `when(matches, reply)` answers matching requests first (use it for permission reviews), `wait_requests(count)`, `release` ends hanging replies. A request without a reply left fails the scenario.
`Reply(text, reasoning, calls, usage={"input","output","cached","reasoning"}, finish, model, status, message, body, headers, delay, pace, hang, drop, split_bytes, ascii, chunked, raw)` works for all three protocols. `Call(name, arguments, id="call_1", pieces=1)`.

## Always checked
Every stdout line is a JSON-RPC message, every request body is JSON, and no model request came without a planned reply. At the end every process with the scenario's HOME is killed.

## Other programs
- `prove.py ENGINE [WORK_FOLDER]` runs known faults (`mutant.py`) in front of a good engine and checks that the scenarios notice them.
- `report.py RESULTS.json contracts/FAILURES.md` rewrites the part of conform-core in FAILURES.md.
- Read failures of files, crash and two-process cases with `--keep`; the folder of the failed scenario stays.
