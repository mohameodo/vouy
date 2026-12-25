import argparse
import base64
import hashlib
import json
import queue
import secrets
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlencode, urlparse

from tool_server import MODERN, ToolServer


class State:
    def __init__(self, options):
        self.options = options
        self.server = ToolServer(options.era, log=options.log)
        self.sessions = {}
        self.listeners = []
        self.kept = {}
        self.codes = {}
        self.access = set()
        self.refresh = {}
        self.clients = {name: {} for name in options.client or []}
        self.calls = 0


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *parts):
        pass

    @property
    def state(self):
        return self.server.state

    @property
    def base(self):
        return f"http://127.0.0.1:{self.server.server_address[1]}"

    def reply(self, status, body=b"", kind="application/json", headers=()):
        if isinstance(body, (dict, list)):
            body = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers:
            self.send_header(name, value)
        try:
            self.end_headers()
            self.wfile.write(body)
        except OSError:
            self.close_connection = True

    def body(self):
        return self.rfile.read(int(self.headers.get("Content-Length") or 0))

    def permitted(self):
        if not self.state.options.oauth:
            return True
        given = self.headers.get("Authorization", "")
        if given.startswith("Bearer ") and given[7:] in self.state.access:
            return True
        self.reply(401, {"error": "invalid_token"}, headers=[("WWW-Authenticate", f'Bearer resource_metadata="{self.base}/.well-known/oauth-protected-resource/mcp", scope="read"')])
        return False

    def do_GET(self):
        path = urlparse(self.path)
        if path.path == "/.well-known/oauth-protected-resource/mcp":
            return self.reply(200, {"resource": self.base + "/mcp", "authorization_servers": [self.base], "scopes_supported": ["read", "write"]})
        if path.path == "/.well-known/oauth-authorization-server":
            return self.reply(200, {
                "issuer": self.base, "authorization_endpoint": self.base + "/authorize", "token_endpoint": self.base + "/token",
                "registration_endpoint": self.base + "/register", "revocation_endpoint": self.base + "/revoke", "response_types_supported": ["code"],
                "code_challenge_methods_supported": ["S256"], "scopes_supported": ["read", "write", "offline_access"],
                "token_endpoint_auth_methods_supported": ["none"], "authorization_response_iss_parameter_supported": True,
            })
        if path.path == "/authorize":
            return self.authorize({k: v[0] for k, v in parse_qs(path.query).items()})
        if path.path != "/mcp":
            return self.reply(404)
        if not self.permitted():
            return None
        last = self.headers.get("Last-Event-ID")
        self.state.server.log("get", {"last": last})
        if last in self.state.kept:
            return self.stream([self.state.kept.pop(last)])
        if not self.state.options.listen:
            return self.reply(405)
        waiting = queue.Queue()
        self.state.listeners.append(waiting)
        self.begin_stream()
        try:
            while True:
                try:
                    self.event(waiting.get(timeout=1))
                except queue.Empty:
                    self.wfile.write(b": still here\n\n")
                    self.wfile.flush()
        except OSError:
            self.state.listeners.remove(waiting)

    def do_DELETE(self):
        session = self.headers.get("Mcp-Session-Id")
        self.state.server.log("delete", session)
        self.state.sessions.pop(session, None)
        self.reply(200)

    def begin_stream(self, headers=()):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.close_connection = True

    def event(self, message, number=None):
        start = f"id: {number}\n" if number is not None else ""
        self.wfile.write(f"{start}event: message\ndata: {json.dumps(message)}\n\n".encode())
        self.wfile.flush()

    def stream(self, messages, headers=()):
        self.begin_stream(headers)
        for message in messages:
            self.event(message)

    def do_POST(self):
        path = urlparse(self.path).path
        raw = self.body()
        if path == "/register":
            return self.register(json.loads(raw))
        if path == "/token":
            return self.token({k: v[0] for k, v in parse_qs(raw.decode()).items()})
        if path == "/revoke":
            given = parse_qs(raw.decode())
            self.state.server.log("revoke", given["token_type_hint"][0])
            return self.reply(200, {})
        if path != "/mcp":
            return self.reply(404)
        if not self.permitted():
            return None
        message = json.loads(raw)
        self.state.server.log("headers", {k.lower(): v for k, v in self.headers.items()})
        if self.state.options.more and message.get("params", {}).get("name") == "add":
            return self.reply(403, {"error": "insufficient_scope"}, headers=[("WWW-Authenticate", f'Bearer error="insufficient_scope", scope="{self.state.options.more}"')])
        modern = self.state.options.era == "modern"
        extra = []
        if modern:
            if message.get("method") != self.headers.get("Mcp-Method") or self.headers.get("MCP-Protocol-Version") != MODERN:
                return self.reply(400, {"jsonrpc": "2.0", "id": message.get("id"), "error": {"code": -32020, "message": "Header mismatch"}})
        elif message.get("method") == "initialize":
            session = secrets.token_hex(8)
            self.state.sessions[session] = 0
            extra = [("Mcp-Session-Id", session)]
        else:
            session = self.headers.get("Mcp-Session-Id")
            if session not in self.state.sessions:
                return self.reply(404 if session else 400, b"no session", "text/plain")
            if message.get("method") == "tools/call":
                self.state.sessions[session] += 1
                limit = self.state.options.expire_after
                if limit and self.state.sessions[session] > limit:
                    del self.state.sessions[session]
                    return self.reply(404, b"gone", "text/plain")
        if message.get("id") is None:
            self.state.server.answer(message, None)
            return self.reply(202)
        if self.state.options.json:
            answer = self.state.server.answer(message, self.tell)
            return self.reply(200, answer, headers=extra) if answer else self.reply(202)
        name = (message.get("params") or {}).get("name")
        if message.get("method") == "tools/call" and name == "resource" and self.state.options.breaks:
            answer = self.state.server.answer(message, None)
            self.begin_stream(extra)
            self.state.kept["part-1"] = answer
            self.wfile.write(b"retry: 100\nid: part-1\ndata:\n\n")
            return None
        self.begin_stream(extra)
        try:
            answer = self.state.server.answer(message, lambda m: self.event(m) if "progress" in m["method"] else self.tell(m))
            if answer:
                self.event(answer)
        except OSError:
            self.state.server.log("dropped", message.get("id"))

    def tell(self, message):
        for listener in list(self.state.listeners):
            listener.put(message)

    def register(self, given):
        self.state.server.log("register", given)
        number = secrets.token_hex(4)
        self.state.clients[number] = given
        self.reply(201, {**given, "client_id": number})

    def authorize(self, given):
        self.state.server.log("authorize", given)
        client = self.state.clients.get(given.get("client_id"))
        if client is None or given.get("redirect_uri") not in client.get("redirect_uris", [given.get("redirect_uri")]) or given.get("code_challenge_method") != "S256":
            return self.reply(400, b"bad request", "text/plain")
        code = secrets.token_urlsafe(16)
        self.state.codes[code] = given
        place = given["redirect_uri"] + "?" + urlencode({"code": code, "state": given["state"], "iss": self.base})
        self.reply(302, headers=[("Location", place)])

    def token(self, given):
        self.state.server.log("token", given)
        kind = given.get("grant_type")
        if kind == "authorization_code":
            asked = self.state.codes.pop(given.get("code"), None)
            proof = base64.urlsafe_b64encode(hashlib.sha256(given.get("code_verifier", "").encode()).digest()).rstrip(b"=").decode()
            if not asked or asked["code_challenge"] != proof or asked["redirect_uri"] != given.get("redirect_uri"):
                return self.reply(400, {"error": "invalid_grant"})
        elif kind != "refresh_token" or given.get("refresh_token") not in self.state.refresh:
            return self.reply(400, {"error": "invalid_grant", "error_description": "The refresh token is not known"})
        else:
            del self.state.refresh[given["refresh_token"]]
            self.state.access.clear()
        access, refresh = secrets.token_urlsafe(16), secrets.token_urlsafe(16)
        self.state.access.add(access)
        self.state.refresh[refresh] = True
        lasts = self.state.options.lasts
        if lasts:
            threading.Thread(target=lambda: (time.sleep(lasts), self.state.access.discard(access)), daemon=True).start()
        self.reply(200, {"access_token": access, "token_type": "Bearer", "refresh_token": refresh, "expires_in": 3600, "scope": "read"})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=0)
    parser.add_argument("--era", default="legacy", choices=["legacy", "modern", "old"])
    parser.add_argument("--log")
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--listen", action="store_true")
    parser.add_argument("--breaks", action="store_true")
    parser.add_argument("--oauth", action="store_true")
    parser.add_argument("--more")
    parser.add_argument("--client", action="append")
    parser.add_argument("--lasts", type=float, default=0)
    parser.add_argument("--expire-after", type=int, default=0)
    options = parser.parse_args()
    server = ThreadingHTTPServer(("127.0.0.1", options.port), Handler)
    server.daemon_threads = True
    server.state = State(options)
    print(server.server_address[1], flush=True)
    server.serve_forever()


main()
