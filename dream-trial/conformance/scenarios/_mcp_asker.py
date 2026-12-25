import json
import os
import queue
import sys
import threading

MODERN = "2026-07-28"
ASK = {"name": "ask", "description": "Asks the person.", "inputSchema": {"type": "object", "properties": {"questions": {"type": "array"}}}}
waiting = {}
writing = threading.Lock()
numbers = iter(range(9000, 99999))


def send(message):
    with writing:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        sys.stdout.flush()


def note(message):
    path = os.environ.get("SERVER_LOG")
    if path:
        with writing, open(path, "a") as file:
            file.write(json.dumps(message) + "\n")


def done(values):
    return {"content": [{"type": "text", "text": json.dumps(values)}], "resultType": "complete"}


def ask_directly(message):
    got = []
    arguments = message["params"].get("arguments") or {}
    for question in arguments.get("questions", []):
        number = next(numbers)
        waiting[number] = queue.Queue()
        send({"id": number, "method": "elicitation/create", "params": question})
        if arguments.get("give_up"):
            try:
                got.append(waiting[number].get(timeout=0.7))
            except queue.Empty:
                send({"method": "notifications/cancelled", "params": {"requestId": number, "reason": "too slow"}})
                got.append("gave up")
            continue
        got.append(waiting[number].get(timeout=30))
        if question.get("elicitationId") and got[-1].get("result", {}).get("action") == "accept":
            send({"method": "notifications/elicitation/complete", "params": {"elicitationId": question["elicitationId"]}})
    send({"id": message["id"], "result": done(got)})


def ask_in_rounds(message):
    params = message["params"]
    arguments = params.get("arguments") or {}
    rounds = arguments.get("rounds") or [arguments.get("questions", [])]
    at = int(params.get("requestState") or 0)
    if at < len(rounds) and (at == 0 or arguments.get("rounds")) and "inputResponses" not in params or at < len(rounds) and at > 0:
        asked = {f"q{n}": {"method": "elicitation/create", "params": question} for n, question in enumerate(rounds[at])}
        result = {"resultType": "input_required", "requestState": str(at + 1)}
        if asked:
            result["inputRequests"] = asked
        return send({"id": message["id"], "result": result})
    send({"id": message["id"], "result": done([params.get("inputResponses"), params.get("requestState")])})


def answer(message, is_modern):
    method = message.get("method")
    if method is None:
        if message.get("id") in waiting:
            waiting[message["id"]].put({k: message[k] for k in ("result", "error") if k in message})
        return
    if "id" not in message:
        return
    if method == "server/discover" and is_modern:
        send({"id": message["id"], "result": {"supportedVersions": [MODERN], "capabilities": {"tools": {}}, "serverInfo": {"name": "asker", "version": "1"}, "resultType": "complete"}})
    elif method == "initialize" and not is_modern:
        version = os.environ.get("SERVER_VERSION") or message["params"]["protocolVersion"]
        send({"id": message["id"], "result": {"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": {"name": "asker", "version": "1"}}})
    elif method == "tools/list":
        send({"id": message["id"], "result": {"tools": [ASK], "resultType": "complete"}})
    elif method == "tools/call":
        (ask_in_rounds if is_modern else ask_directly)(message)
    else:
        send({"id": message["id"], "error": {"code": -32601, "message": "Method not found"}})


if __name__ == "__main__":
    modern = bool(os.environ.get("SERVER_MODERN"))
    for line in sys.stdin:
        if line.strip():
            message = json.loads(line)
            note(message)
            threading.Thread(target=answer, args=(message, modern), daemon=True).start()
