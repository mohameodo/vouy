import json


class Failure(AssertionError):
    pass


def shorten(value, limit=900):
    text = value if isinstance(value, str) else json.dumps(value, ensure_ascii=False, default=repr)
    if len(text) <= limit:
        return text
    half = limit // 2
    return f"{text[:half]} [... {len(text) - 2 * half} more characters ...] {text[-half:]}"


def expect(condition, what, seen=None):
    if not condition:
        raise Failure(what if seen is None else f"{what}\n  seen: {shorten(seen)}")


def equal(actual, wanted, what):
    if actual != wanted:
        raise Failure(f"{what}\n  wanted: {shorten(wanted)}\n  got:    {shorten(actual)}")


def flat(value):
    if isinstance(value, str):
        return value
    if isinstance(value, list) and all(isinstance(entry, str) for entry in value):
        return "\n".join(value)
    return json.dumps(value, ensure_ascii=False)


def contains(text, part, what):
    text = flat(text)
    if part not in text:
        raise Failure(f"{what}\n  wanted to find: {shorten(part)}\n  in:             {shorten(text)}")


def lacks(text, part, what):
    text = flat(text)
    if part in text:
        raise Failure(f"{what}\n  must not hold: {shorten(part)}\n  in:            {shorten(text)}")
