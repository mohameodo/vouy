import json
import select
import socket
import struct
import threading
import time
from dataclasses import dataclass, field
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from . import windows


@dataclass
class Call:
    name: str
    arguments: object = field(default_factory=dict)
    id: str = "call_1"
    pieces: int = 1

    def text(self):
        return windows.native(self.arguments if isinstance(self.arguments, str) else json.dumps(self.arguments, ensure_ascii=False))

    def parts(self):
        text = self.text()
        size = max(1, -(-len(text) // max(1, self.pieces)))
        return [text[at:at + size] for at in range(0, len(text), size)] or [""]


@dataclass
class Reply:
    text: object = ()
    reasoning: object = ()
    calls: object = ()
    usage: dict = None
    finish: str = None
    model: str = None
    status: int = 200
    message: str = "fake failure"
    body: object = None
    headers: dict = field(default_factory=dict)
    delay: float = 0
    pace: float = 0
    hang: bool = False
    drop: bool = False
    split_bytes: int = 0
    ascii: bool = False
    chunked: bool = True
    raw: list = None

    def texts(self):
        return [self.text] if isinstance(self.text, str) else list(self.text)

    def thoughts(self):
        return [self.reasoning] if isinstance(self.reasoning, str) else list(self.reasoning)

    def tool_calls(self):
        return [self.calls] if isinstance(self.calls, Call) else list(self.calls)


class Request:
    def __init__(self, method, path, headers, raw):
        self.method = method
        self.path = path
        self.headers = {name.lower(): value for name, value in headers.items()}
        self.raw = raw
        self.at = time.monotonic()
        self.answered = threading.Event()
        self.client_gone = threading.Event()
        self.bad_json = False
        try:
            self.body = windows.plain(json.loads(raw)) if raw else None
        except ValueError:
            self.body = None
            self.bad_json = True

    @property
    def tools(self):
        names = []
        for tool in (self.body or {}).get("tools") or []:
            names.append(tool.get("name") or tool.get("function", {}).get("name"))
        return names

    @property
    def messages(self):
        body = self.body or {}
        return body.get("messages") or body.get("input") or []

    def user_text(self):
        parts = []
        for message in self.messages:
            if message.get("role") == "user":
                content = message.get("content")
                if isinstance(content, str):
                    parts.append(content)
                else:
                    parts.extend(block.get("text", "") for block in content or [] if isinstance(block, dict))
        return "\n".join(parts)

    def __repr__(self):
        return f"{self.method} {self.path} {len(self.raw)} bytes, {len(self.messages)} messages, {len(self.tools)} tools"


def chat_events(reply, model):
    def event(delta, finish=None, **more):
        choices = [{"index": 0, "delta": delta, "finish_reason": finish}]
        return None, {"id": "chat-1", "object": "chat.completion.chunk", "created": 1, "model": model, "choices": choices, **more}

    yield event({"role": "assistant", "content": ""})
    for part in reply.thoughts():
        yield event({"reasoning_content": part})
    for part in reply.texts():
        yield event({"content": part})
    if reply.hang or reply.drop:
        return
    calls = reply.tool_calls()
    for index, call in enumerate(calls):
        for turn, part in enumerate(call.parts()):
            entry = {"index": index, "function": {"arguments": part}}
            if turn == 0:
                entry.update(id=call.id, type="function")
                entry["function"]["name"] = call.name
            yield event({"tool_calls": [entry]})
    yield event({}, reply.finish or ("tool_calls" if calls else "stop"))
    if reply.usage:
        given = reply.usage
        usage = {"prompt_tokens": given.get("input", 0), "completion_tokens": given.get("output", 0), "total_tokens": given.get("input", 0) + given.get("output", 0)}
        if "cached" in given:
            usage["prompt_tokens_details"] = {"cached_tokens": given["cached"]}
        if "reasoning" in given:
            usage["completion_tokens_details"] = {"reasoning_tokens": given["reasoning"]}
        yield None, {"id": "chat-1", "object": "chat.completion.chunk", "created": 1, "model": model, "choices": [], "usage": usage}
    yield None, "[DONE]"


def responses_events(reply, model):
    sequence = 0

    def event(kind, **fields):
        nonlocal sequence
        sequence += 1
        return kind, {"type": kind, "sequence_number": sequence, **fields}

    shell = {"id": "resp_1", "object": "response", "created_at": 1, "model": model, "status": "in_progress", "output": []}
    yield event("response.created", response=shell)
    output = []
    thoughts = reply.thoughts()
    if thoughts:
        index = len(output)
        item = {"id": "rs_1", "type": "reasoning", "summary": []}
        yield event("response.output_item.added", output_index=index, item=item)
        yield event("response.reasoning_summary_part.added", item_id="rs_1", output_index=index, summary_index=0, part={"type": "summary_text", "text": ""})
        for part in thoughts:
            yield event("response.reasoning_summary_text.delta", item_id="rs_1", output_index=index, summary_index=0, delta=part)
        whole = "".join(thoughts)
        yield event("response.reasoning_summary_text.done", item_id="rs_1", output_index=index, summary_index=0, text=whole)
        done = {**item, "summary": [{"type": "summary_text", "text": whole}]}
        yield event("response.output_item.done", output_index=index, item=done)
        output.append(done)
    texts = reply.texts()
    if texts:
        index = len(output)
        item = {"id": "msg_1", "type": "message", "role": "assistant", "status": "in_progress", "content": []}
        yield event("response.output_item.added", output_index=index, item=item)
        yield event("response.content_part.added", item_id="msg_1", output_index=index, content_index=0, part={"type": "output_text", "text": "", "annotations": []})
        for part in texts:
            yield event("response.output_text.delta", item_id="msg_1", output_index=index, content_index=0, delta=part)
        if reply.hang or reply.drop:
            return
        whole = "".join(texts)
        yield event("response.output_text.done", item_id="msg_1", output_index=index, content_index=0, text=whole)
        done = {**item, "status": "completed", "content": [{"type": "output_text", "text": whole, "annotations": []}]}
        yield event("response.output_item.done", output_index=index, item=done)
        output.append(done)
    if reply.hang or reply.drop:
        return
    for number, call in enumerate(reply.tool_calls()):
        index = len(output)
        item = {"id": f"fc_{number + 1}", "type": "function_call", "call_id": call.id, "name": call.name, "arguments": "", "status": "in_progress"}
        yield event("response.output_item.added", output_index=index, item=item)
        for part in call.parts():
            yield event("response.function_call_arguments.delta", item_id=item["id"], output_index=index, delta=part)
        yield event("response.function_call_arguments.done", item_id=item["id"], output_index=index, arguments=call.text())
        done = {**item, "arguments": call.text(), "status": "completed"}
        yield event("response.output_item.done", output_index=index, item=done)
        output.append(done)
    given = reply.usage or {}
    usage = {
        "input_tokens": given.get("input", 0),
        "input_tokens_details": {"cached_tokens": given.get("cached", 0)},
        "output_tokens": given.get("output", 0),
        "output_tokens_details": {"reasoning_tokens": given.get("reasoning", 0)},
        "total_tokens": given.get("input", 0) + given.get("output", 0),
    }
    final = {**shell, "status": "completed", "output": output, "usage": usage if reply.usage else None}
    kind = "response.completed"
    if reply.finish == "length":
        kind = "response.incomplete"
        final.update(status="incomplete", incomplete_details={"reason": "max_output_tokens"})
    yield event(kind, response=final)


def anthropic_events(reply, model):
    given = reply.usage or {}
    usage = {"input_tokens": given.get("input", 0) - given.get("cached", 0), "cache_read_input_tokens": given.get("cached", 0), "cache_creation_input_tokens": 0, "output_tokens": 1}
    message = {"id": "msg_1", "type": "message", "role": "assistant", "model": model, "content": [], "stop_reason": None, "stop_sequence": None, "usage": usage}
    yield "message_start", {"type": "message_start", "message": message}
    yield "ping", {"type": "ping"}
    index = 0

    def start(block):
        return "content_block_start", {"type": "content_block_start", "index": index, "content_block": block}

    def delta(part):
        return "content_block_delta", {"type": "content_block_delta", "index": index, "delta": part}

    def stop():
        return "content_block_stop", {"type": "content_block_stop", "index": index}

    if reply.thoughts():
        yield start({"type": "thinking", "thinking": "", "signature": ""})
        for part in reply.thoughts():
            yield delta({"type": "thinking_delta", "thinking": part})
        yield delta({"type": "signature_delta", "signature": "c2lnbmF0dXJl"})
        yield stop()
        index += 1
    if reply.texts():
        yield start({"type": "text", "text": ""})
        for part in reply.texts():
            yield delta({"type": "text_delta", "text": part})
        if reply.hang or reply.drop:
            return
        yield stop()
        index += 1
    if reply.hang or reply.drop:
        return
    for call in reply.tool_calls():
        yield start({"type": "tool_use", "id": call.id, "name": call.name, "input": {}})
        for part in call.parts():
            yield delta({"type": "input_json_delta", "partial_json": part})
        yield stop()
        index += 1
    finish = {"stop": "end_turn", "length": "max_tokens"}.get(reply.finish, reply.finish)
    finish = finish or ("tool_use" if reply.tool_calls() else "end_turn")
    yield "message_delta", {"type": "message_delta", "delta": {"stop_reason": finish, "stop_sequence": None}, "usage": {"output_tokens": given.get("output", 1)}}
    yield "message_stop", {"type": "message_stop"}


RENDERERS = {"/chat/completions": chat_events, "/responses": responses_events, "/messages": anthropic_events}


class Provider:
    def __init__(self):
        self.replies = []
        self.rules = []
        self.requests = []
        self.model_requests = []
        self.problems = []
        self.models = None
        self.models_status = 200
        self.release = threading.Event()
        self.changed = threading.Condition()
        self.stopped = False
        handler = type("Handler", (Handler,), {"provider": self})
        self.server = Server(("127.0.0.1", 0), handler)
        self.port = self.server.server_port
        self.url = f"http://127.0.0.1:{self.port}/v1"
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True).start()

    def script(self, *replies):
        self.replies.extend(replies)

    def when(self, matches, answer):
        self.rules.append((matches, answer))

    def choose(self, request):
        for matches, answer in self.rules:
            if matches(request):
                return answer(request) if callable(answer) else answer
        if not self.replies:
            self.problems.append(f"unexpected request {request!r}: {request.user_text()[-300:]!r}")
            return Reply(status=400, message="the scenario has no reply left for this request")
        reply = self.replies.pop(0)
        return reply(request) if callable(reply) else reply

    def note(self, request):
        with self.changed:
            self.requests.append(request)
            self.changed.notify_all()

    def wait_requests(self, count, timeout=10):
        with self.changed:
            if not self.changed.wait_for(lambda: len(self.requests) >= count, timeout):
                from .check import Failure
                raise Failure(f"wanted {count} model requests within {timeout} seconds, got {len(self.requests)}")
            return self.requests[count - 1]

    def close(self):
        self.stopped = True
        self.release.set()
        self.server.shutdown()
        self.server.server_close()


class Server(ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 64

    def handle_error(self, request, client_address):
        pass


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    provider = None

    def log_message(self, *arguments):
        pass

    def do_GET(self):
        self.close_connection = True
        request = Request("GET", self.path, dict(self.headers), b"")
        with self.provider.changed:
            self.provider.model_requests.append(request)
            self.provider.changed.notify_all()
        if self.path.split("?")[0].endswith("/models") and self.provider.models is not None:
            status = self.provider.models_status(request) if callable(self.provider.models_status) else self.provider.models_status
            body = {"object": "list", "data": [entry if isinstance(entry, dict) else {"id": entry, "object": "model"} for entry in self.provider.models]}
            if status != 200:
                body = {"error": {"message": "models refused"}}
            self.whole(status, body, {})
        else:
            self.whole(404, {"error": {"message": "not found"}}, {})

    def do_POST(self):
        self.close_connection = True
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        request = Request("POST", self.path, dict(self.headers), raw)
        if request.bad_json:
            self.provider.problems.append("a request body was not JSON")
        self.provider.note(request)
        renderer = next((r for end, r in RENDERERS.items() if self.path.split("?")[0].endswith(end)), None)
        if renderer is None:
            self.provider.problems.append(f"unknown path {self.path}")
            return self.whole(404, {"error": {"message": "not found"}}, {})
        reply = self.provider.choose(request)
        try:
            self.answer(request, reply, renderer)
        except (BrokenPipeError, ConnectionResetError):
            request.client_gone.set()
        finally:
            request.answered.set()

    def whole(self, status, body, headers):
        data = body if isinstance(body, bytes) else (body if isinstance(body, str) else json.dumps(body)).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        for name, value in headers.items():
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)
        self.wfile.flush()

    def answer(self, request, reply, renderer):
        if reply.delay and self.wait_for_release(request, reply.delay):
            return
        if reply.status != 200:
            return self.whole(reply.status, reply.body if reply.body is not None else {"error": {"message": reply.message}}, reply.headers)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        if reply.chunked:
            self.send_header("Transfer-Encoding", "chunked")
        for name, value in reply.headers.items():
            self.send_header(name, value)
        self.end_headers()
        self.wfile.flush()
        self.connection.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        model = reply.model or (request.body or {}).get("model") or "unknown"
        for piece in reply.raw if reply.raw is not None else self.pieces(reply, renderer, model):
            size = reply.split_bytes or len(piece)
            for at in range(0, len(piece), size):
                self.send(piece[at:at + size], reply.chunked)
            if reply.pace:
                time.sleep(reply.pace)
        if reply.hang:
            self.wait_for_release(request, 120)
            return self.reset()
        if reply.drop:
            return self.reset()
        if reply.chunked:
            self.wfile.write(b"0\r\n\r\n")
            self.wfile.flush()

    def pieces(self, reply, renderer, model):
        for name, value in renderer(reply, model):
            data = value if isinstance(value, str) else json.dumps(value, ensure_ascii=reply.ascii)
            head = f"event: {name}\n" if name else ""
            yield f"{head}data: {data}\n\n".encode()

    def send(self, data, chunked):
        self.wfile.write(b"%x\r\n%s\r\n" % (len(data), data) if chunked else data)
        self.wfile.flush()

    def wait_for_release(self, request, seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end and not self.provider.release.is_set():
            readable, _, _ = select.select([self.connection], [], [], 0.05)
            if readable:
                try:
                    gone = self.connection.recv(1, socket.MSG_PEEK) == b""
                except OSError:
                    gone = True
                if gone:
                    request.client_gone.set()
                    return True
        return False

    def reset(self):
        try:
            self.connection.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            self.connection.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
