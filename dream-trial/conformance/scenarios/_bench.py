import json
import re
from dataclasses import dataclass

from lib import Call, Failure, Reply
from lib.check import shorten

TASK = "Please carry out the steps that I described in the project file"


@dataclass
class Row:
    tool: str
    arguments: object
    wanted: object
    failed: bool = False


def place(world, files):
    for name, content in files.items():
        path = world.workspace / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content if isinstance(content, bytes) else content.encode())


def inner(name, arguments=None):
    return {"run": name, "arguments": arguments or {}}


def tool_results(messages):
    return {m["tool_call_id"]: m["content"] for m in messages if m.get("role") == "tool"}


def text_of(content):
    if isinstance(content, str):
        return content
    return "".join(part.get("text", "") for part in content or [])


def result_of(world, call_id):
    for request in reversed(world.provider.requests):
        found = tool_results(request.messages)
        if call_id in found:
            return text_of(found[call_id])
    raise Failure(f"the model never got a result for {call_id}")


def last_result(request):
    message = next((m for m in reversed(request.messages) if m.get("role") == "tool"), None)
    if message is None:
        raise Failure("the model request holds no tool result")
    return text_of(message["content"])


def fill(world, text):
    return text.replace("{workspace}", str(world.workspace)).replace("{home}", str(world.home)).replace("{folder}", str(world.folder))


def fill_all(world, value):
    if isinstance(value, str):
        return fill(world, value)
    if isinstance(value, dict):
        return {name: fill_all(world, part) for name, part in value.items()}
    if isinstance(value, list):
        return [fill_all(world, part) for part in value]
    return value


def json_complaint(world, wanted, got):
    try:
        value = json.loads(got)
    except ValueError:
        return f"wanted a JSON object, got: {shorten(got)!r}"
    clocks = [name for name in ("duration_ms", "running_ms", "quiet_ms") if name in value]
    bad = [name for name in clocks if type(value[name]) is not int or value[name] < 0]
    if bad:
        return f"{bad[0]} should be a count of milliseconds, got: {shorten(got)!r}"
    if "exit_code" in value and "duration_ms" not in clocks and value.get("backend") != "tty":
        return f"a finished command should tell duration_ms, got: {shorten(got)!r}"
    rest = {name: part for name, part in value.items() if name not in clocks}
    for name in sorted(set(wanted) | set(rest)):
        want, have = wanted.get(name, "(absent)"), rest.get(name, "(absent)")
        if callable(want):
            fine = want(have)
        elif isinstance(want, re.Pattern):
            fine = isinstance(have, str) and want.fullmatch(have)
        else:
            fine = have == (fill(world, want) if isinstance(want, str) else want)
        if not fine:
            shown = want.pattern if isinstance(want, re.Pattern) else want
            return f"field {name}\n    wanted: {shorten(shown)!r}\n    got:    {shorten(have)!r}\n    in:     {shorten(got)!r}"
    return None


def complaint(world, wanted, got):
    if wanted is None:
        return f"no wanted text is set\n    got: {got[:3000]!r}"
    if isinstance(wanted, str):
        wanted = fill(world, wanted)
        return None if got == wanted else f"wanted: {shorten(wanted)!r}\n    got:    {shorten(got)!r}"
    if isinstance(wanted, dict):
        return json_complaint(world, wanted, got)
    if isinstance(wanted, re.Pattern):
        return None if wanted.fullmatch(got) else f"wanted a match of: {wanted.pattern!r}\n    got: {shorten(got)!r}"
    said = wanted(got)
    return f"{said}\n    got: {shorten(got)!r}" if said else None


def open_session(world, mode="full-access", client=None, **more):
    session = world.engine(client=client).new_session(**more)
    session.set("mode", mode)
    return session


def table(world, rows, mode="full-access", session=None):
    replies = []
    first = len(world.provider.requests) + 1
    for number, row in enumerate(rows, first):
        arguments = fill_all(world, row.arguments)
        replies.append(Reply(calls=Call(row.tool, arguments, id=f"row_{number}")))
    world.script(*replies, Reply(text="done"))
    session = session or open_session(world, mode)
    end = session.ask(TASK, timeout=60)
    problems = []
    if end.get("stopReason") != "end_turn":
        problems.append(f"the turn ended with {end!r}")
    shown = {tool["toolCallId"]: tool for tool in session.tools()}
    given = tool_results(world.provider.requests[-1].messages)
    for number, row in enumerate(rows, first):
        call_id = f"row_{number}"
        name = f"{row.tool} {shorten(json.dumps(row.arguments, ensure_ascii=False), 200)}"
        if call_id not in given:
            problems.append(f"{name}\n    the model got no result")
            continue
        said = complaint(world, row.wanted, text_of(given[call_id]))
        if said:
            problems.append(f"{name}\n    {said}")
        status = shown.get(call_id, {}).get("status")
        right = "failed" if row.failed else "completed"
        if status != right:
            problems.append(f"{name}\n    the client should see the status {right}, it saw {status}")
    if problems:
        raise Failure(f"{len(problems)} differences\n  " + "\n  ".join(problems))
    return session


def parsed(text, what="the answer"):
    try:
        return json.JSONDecoder().raw_decode(text)[0]
    except ValueError:
        raise Failure(f"{what} should be JSON\n  got: {shorten(text, 400)!r}") from None


def permission(option):
    return {"outcome": {"outcome": "selected", "optionId": option}}


CANCELLED = {"outcome": {"outcome": "cancelled"}}


def asked(engine):
    return [r["params"] for r in engine.requests if r["method"] == "session/request_permission"]
