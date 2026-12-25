import json

from .check import Failure
from . import windows

TABLE = []
for number in range(256):
    value = number
    for _ in range(8):
        value = (value >> 1) ^ (0x82F63B78 if value & 1 else 0)
    TABLE.append(value)


def crc32c(data):
    value = 0xFFFFFFFF
    for byte in data:
        value = (value >> 8) ^ TABLE[(value ^ byte) & 0xFF]
    return value ^ 0xFFFFFFFF


def sealed(record):
    body = json.dumps(record, ensure_ascii=False, separators=(",", ":"))[:-1]
    return f'{body},"crc":"{crc32c(body.encode()):08x}"}}\n'


def checksum_problem(line):
    body, mark, tail = line.rpartition(b',"crc":"')
    if not mark:
        return "the line has no crc"
    wanted = f"{crc32c(body):08x}"
    if tail != f'{wanted}"}}'.encode():
        return f"the crc should be {wanted}, the line ends with {tail.decode('utf-8', 'replace')}"
    return None


def read_records(path):
    data = path.read_bytes()
    if data and not data.endswith(b"\n"):
        raise Failure(f"{path.name} does not end with a newline")
    records = []
    for number, line in enumerate(data.splitlines(), 1):
        try:
            record = json.loads(line)
        except ValueError:
            raise Failure(f"{path.name} line {number} is not JSON: {line[:300]!r}") from None
        problem = checksum_problem(line)
        if problem:
            raise Failure(f"{path.name} line {number}: {problem}\n  line: {line[:300]!r}")
        records.append(windows.plain(record))
    return records


def lenient(path):
    values = []
    if not path.exists():
        return values
    for line in path.read_text("utf-8").split("\n"):
        try:
            value = json.loads(line)
        except ValueError:
            continue
        if isinstance(value, dict):
            values.append(windows.plain(value))
    return values


def text(value):
    return value if isinstance(value, str) else ""


def app_threads(root):
    rows, gone = {}, set()
    for value in lenient(root / "index.jsonl"):
        identity = text(value.get("id"))
        if not identity:
            continue
        if value.get("op") == "del":
            rows.pop(identity, None)
            gone.add(identity)
            continue
        if identity in gone and not identity.startswith("imp-") or value.get("op") == "opened":
            continue
        parent = value.get("parent_id") if isinstance(value.get("parent_id"), str) else value.get("parent")
        parent = parent if isinstance(parent, str) and parent else None
        if isinstance(value.get("role"), str) and value["role"] != "root" and parent is None:
            continue
        workspace, title = text(value.get("workspace")), text(value.get("title"))
        if "/.vouy/internal" in workspace or title.startswith(("INSTANT ", "You are Glide", "You are Vouy")):
            continue
        updated = value.get("updated")
        rows[identity] = {"id": identity, "title": title, "workspace": workspace, "updated": updated if isinstance(updated, int) and updated >= 0 else 0, "parent": parent}
    return rows


def app_usage(root):
    totals = {}
    for folder in sorted(root.iterdir()):
        for value in lenient(folder / "log.jsonl") if folder.is_dir() else []:
            data = value.get("data")
            if value.get("type") != "model_call" or not isinstance(data, dict):
                continue
            purpose = data.get("purpose")
            if isinstance(purpose, str) and purpose != "turn" or data.get("outcome") == "failed":
                continue
            provider = data["provider"] if isinstance(data.get("provider"), str) else "unknown"
            model = next((data[key] for key in ("served_model", "model") if isinstance(data.get(key), str)), "unknown")
            row = totals.setdefault((provider, model.removeprefix(provider + "/")), {"calls": 0, "input": 0, "output": 0, "cached": 0, "last": 0})
            row["calls"] += 1
            for name, key in (("input", "input_tokens"), ("output", "output_tokens"), ("cached", "cache_read_tokens")):
                row[name] += data[key] if isinstance(data.get(key), int) else 0
            row["last"] = max(row["last"], data["at_ms"] if isinstance(data.get("at_ms"), int) else 0)
    return totals


def app_transcript(path):
    items = []
    for value in lenient(path):
        data = value.get("data")
        if isinstance(data, dict) and isinstance(data.get("text"), str) and value.get("type") in ("user", "assistant"):
            items.append((value["type"], data["text"]))
    return items[-80:]
