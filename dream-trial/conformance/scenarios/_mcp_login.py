import json
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

from ._mcp_server import respond


class LoginServer:
    def __init__(self):
        self.good = {"a1"}
        self.refresh = {"r1": ("a2", "r2")}
        self.token_status = 200
        self.lasts = 3600
        self.wants_more = None
        self.seen = []
        self.tokens = []
        outer = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *arguments):
                pass

            def reply(self, status, body=b"", kind="application/json", **headers):
                self.send_response(status)
                self.send_header("Content-Type", kind)
                for name, value in headers.items():
                    self.send_header(name.replace("_", "-"), value)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                if self.path.startswith("/.well-known/oauth-protected-resource"):
                    return self.reply(200, json.dumps({"resource": outer.url, "authorization_servers": [outer.base]}).encode())
                if self.path.startswith("/.well-known/oauth-authorization-server"):
                    return self.reply(200, json.dumps({"issuer": outer.base, "authorization_endpoint": outer.base + "/authorize", "token_endpoint": outer.base + "/token", "response_types_supported": ["code"], "code_challenge_methods_supported": ["S256"]}).encode())
                self.reply(405 if self.path == "/mcp" else 404)

            def do_DELETE(self):
                self.reply(200)

            def do_POST(self):
                raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
                if self.path == "/token":
                    return self.token({k: v[0] for k, v in parse_qs(raw.decode()).items()})
                message = json.loads(raw)
                token = (self.headers.get("Authorization") or "").removeprefix("Bearer ")
                outer.seen.append((message.get("method"), token))
                if token not in outer.good:
                    return self.reply(401, b"{}", WWW_Authenticate=f'Bearer error="invalid_token", error_description="The token is stale", resource_metadata="{outer.base}/.well-known/oauth-protected-resource/mcp"')
                if outer.wants_more and message.get("method") == "tools/call":
                    return self.reply(403, b"{}", WWW_Authenticate=f'Bearer error="insufficient_scope", scope="{outer.wants_more}"')
                answer = respond(message)
                if answer is None:
                    return self.reply(202)
                extra = {"Mcp_Session_Id": "fake-session"} if message.get("method") == "initialize" else {}
                self.reply(200, json.dumps(answer).encode(), **extra)

            def token(self, given):
                outer.tokens.append(given.get("refresh_token"))
                if outer.token_status != 200:
                    return self.reply(outer.token_status, b"{}")
                pair = outer.refresh.pop(given.get("refresh_token"), None)
                if pair is None:
                    return self.reply(400, b'{"error":"invalid_grant","error_description":"The refresh token is not known"}')
                outer.good.add(pair[0])
                self.reply(200, json.dumps({"access_token": pair[0], "token_type": "Bearer", "refresh_token": pair[1], "expires_in": outer.lasts}).encode())

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.base = f"http://127.0.0.1:{self.server.server_port}"
        self.url = self.base + "/mcp"
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True).start()

    def calls(self):
        return [token for method, token in self.seen if method == "tools/call"]

    def close(self):
        self.server.shutdown()
        self.server.server_close()


def save_login(world, server, access="a1", refresh="r1", left=3600, name="web"):
    credential = {
        "access": access, "refresh": refresh, "expires_at_ms": int((time.time() + left) * 1000), "skew_ms": 30000, "token_endpoint": server.base + "/token",
        "revocation_endpoint": None, "resource": server.url, "client_id": "c1", "client_secret": None, "method": "none", "scope": ["read"], "step_up": [],
    }
    folder = world.home / ".vouy/mcp-credentials"
    folder.mkdir(mode=0o700, exist_ok=True)
    path = folder / "credentials-v3.json"
    path.write_text(json.dumps({"version": 2, "servers": [{"name": name, "url": server.url, "credential": json.dumps(credential)}]}))
    path.chmod(0o600)


def saved_login(world):
    path = world.home / ".vouy/mcp-credentials/credentials-v3.json"
    entries = json.loads(path.read_text())["servers"] if path.exists() else []
    return [(json.loads(e["credential"])["access"], json.loads(e["credential"])["refresh"]) for e in entries]
