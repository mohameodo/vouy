import json
import os
import signal
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TEXT = {"type": "object", "properties": {"text": {"type": "string", "description": "What to say."}}, "required": ["text"]}
TOOLS = [
    {"name": "say", "description": "Says the text back.", "inputSchema": TEXT},
    {"name": "look", "description": "Looks and changes nothing.", "inputSchema": {"type": "object", "properties": {}}, "annotations": {"readOnlyHint": True}},
    {"name": "fail", "description": "Always reports an error.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "refuse", "description": "Answers with a protocol error.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "large", "description": "Returns a lot of text.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "slow", "description": "Takes a long time.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "structured", "description": "Returns fields.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "crash", "description": "Ends the server.", "inputSchema": {"type": "object", "properties": {}}},
]


def content(text, **more):
    return {"content": [{"type": "text", "text": text}], **more}


def call(name, arguments):
    if name == "say":
        return {"result": content("said " + str(arguments.get("text")))}
    if name == "look":
        return {"result": content("looked with KEY=" + os.environ.get("SERVER_KEY", "none"))}
    if name == "fail":
        return {"result": content("it went wrong", isError=True)}
    if name == "large":
        return {"result": content("".join(f"row {n}\n" for n in range(20000)))}
    if name == "structured":
        return {"result": content('{"answer":42}', structuredContent={"answer": 42})}
    if name == "slow":
        time.sleep(30)
        return {"result": content("late")}
    if name == "crash":
        os._exit(3)
    if name == "refuse":
        return {"error": {"code": -32000, "message": "not today"}}
    return {"error": {"code": -32602, "message": f"Unknown tool: {name}"}}


def respond(message, tools=TOOLS):
    method = message.get("method")
    params = message.get("params") or {}
    if "id" not in message or method is None:
        return None
    if method == "initialize":
        body = {"result": {"protocolVersion": params.get("protocolVersion", "2025-06-18"), "capabilities": {"tools": {}}, "serverInfo": {"name": "fake-mcp", "version": "1.2.3"}}}
    elif method == "ping":
        body = {"result": {}}
    elif method == "tools/list":
        body = {"result": {"tools": tools}}
    elif method == "tools/call":
        body = call(params.get("name"), params.get("arguments") or {})
    else:
        body = {"error": {"code": -32601, "message": "Method not found"}}
    return {"jsonrpc": "2.0", "id": message["id"], **body}


def note(message):
    path = os.environ.get("SERVER_LOG")
    if path:
        with open(path, "a") as file:
            file.write(json.dumps(message) + "\n")


def serve_stdio():
    writing = threading.Lock()

    def handle(message):
        answer = respond(message)
        if answer:
            with writing:
                sys.stdout.write(json.dumps(answer) + "\n")
                sys.stdout.flush()

    if os.environ.get("SERVER_STUBBORN"):
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        signal.signal(signal.SIGINT, signal.SIG_IGN)
    note({"started": sys.argv[1:], "cwd": os.getcwd(), "environment": sorted(os.environ)})
    for line in sys.stdin:
        if line.strip():
            message = json.loads(line)
            note(message)
            threading.Thread(target=handle, args=(message,), daemon=True).start()
    if os.environ.get("SERVER_STUBBORN"):
        time.sleep(300)


class HttpServer:
    def __init__(self, stream=False, token=None):
        self.seen = []
        outer = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *arguments):
                pass

            def reply(self, status, body=b"", **headers):
                self.send_response(status)
                for name, value in headers.items():
                    self.send_header(name.replace("_", "-"), value)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                self.reply(405 if self.path == "/mcp" else 404)

            def do_DELETE(self):
                outer.seen.append(({k.lower(): v for k, v in self.headers.items()}, {"method": "(delete)"}))
                self.reply(200)

            def do_POST(self):
                message = json.loads(self.rfile.read(int(self.headers.get("Content-Length") or 0)))
                headers = {k.lower(): v for k, v in self.headers.items()}
                outer.seen.append((headers, message))
                if token and headers.get("authorization") != f"Bearer {token}":
                    return self.reply(401)
                answer = respond(message)
                if answer is None:
                    return self.reply(202)
                extra = {"Mcp_Session_Id": "fake-session"} if message.get("method") == "initialize" else {}
                data = json.dumps(answer)
                if stream:
                    self.reply(200, f"event: message\ndata: {data}\n\n".encode(), Content_Type="text/event-stream", **extra)
                else:
                    self.reply(200, data.encode(), Content_Type="application/json", **extra)

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.url = f"http://127.0.0.1:{self.server.server_port}/mcp"
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


if __name__ == "__main__":
    serve_stdio()
