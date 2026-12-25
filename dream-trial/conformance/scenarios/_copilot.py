import json
import ssl
import subprocess
import time

from lib.provider import Handler, Provider

HOST = "api.githubcopilot.com"
BASE_URL = f"https://{HOST}"
HELPER_TOKEN = "copilot-token-0123456789"

MODELS = [
    {"id": "claude-x", "supported_endpoints": ["/v1/messages"]},
    {"id": "gpt-x", "supported_endpoints": ["/responses", "ws:/responses"]},
    {"id": "chat-x", "supported_endpoints": ["/chat/completions"], "model_picker_enabled": True, "is_chat_default": True, "capabilities": {"type": "chat", "supports": {"tool_calls": True}}},
]


def make_certificate(folder):
    folder.mkdir()
    ca, key = folder / "ca.pem", folder / "key.pem"
    config = folder / "openssl.cnf"
    config.write_text(f"[req]\ndistinguished_name=name\nx509_extensions=ends\nprompt=no\n[name]\nCN=vouy test\n[ends]\nsubjectAltName=DNS:{HOST}\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,digitalSignature,keyCertSign\nextendedKeyUsage=serverAuth\n")
    subprocess.run(["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "2", "-keyout", str(key), "-out", str(ca), "-config", str(config)], check=True, capture_output=True)
    return ca, key


class CopilotHandler(Handler):
    def do_CONNECT(self):
        self.close_connection = True
        if self.path != f"{HOST}:443":
            self.provider.problems.append(f"unexpected tunnel to {self.path}")
            self.send_error(403)
            return
        self.wfile.write(b"HTTP/1.1 200 Connection established\r\n\r\n")
        self.wfile.flush()
        inside = type("Inside", (Inside,), {"provider": self.provider})
        with self.provider.identity.wrap_socket(self.connection, server_side=True) as secure:
            inside(secure, self.client_address, self.server)


class Inside(Handler):
    def do_GET(self):
        self.look_up("GET", b"")

    def do_POST(self):
        path = self.path.split("?")[0]
        if path in ("/auto", "/models/session"):
            self.look_up("POST", self.rfile.read(int(self.headers.get("Content-Length") or 0)))
        else:
            super().do_POST()

    def look_up(self, method, raw):
        self.close_connection = True
        self.provider.asked.append((method, self.path, raw.decode(), {k.lower(): v for k, v in self.headers.items()}))
        answer = self.provider.answers.get(self.path, (404, {"message": "not found"}))
        status, body = answer(raw) if callable(answer) else answer
        self.whole(status, body, {})


class Copilot(Provider):
    def __init__(self, folder):
        super().__init__()
        self.certificate, key = make_certificate(folder)
        self.identity = ssl.create_default_context(ssl.Purpose.CLIENT_AUTH)
        self.identity.load_cert_chain(self.certificate, key)
        self.server.RequestHandlerClass = type("Handler", (CopilotHandler,), {"provider": self})
        self.asked = []
        self.answers = {"/models": (200, {"data": MODELS})}

    def paths(self):
        return [path for _, path, _, _ in self.asked]


def chosen(model, token="session-token-1", seconds=3600, **more):
    return 200, {"session_token": token, "expires_at": int(time.time()) + seconds, "selected_model": {"id": model, **more}}


def open_copilot(world, model, **connection):
    world.provider.close()
    copilot = world.provider = Copilot(world.folder / "copilot")
    helper = world.folder / "helper.sh"
    helper.write_text(f"#!/bin/sh\necho '{json.dumps({"token": HELPER_TOKEN})}'\n")
    helper.chmod(0o700)
    metadata = {name: {"context_window": 100000, "supports_tool_use": True, "supports_vision": True, "reasoning_efforts": {"high": {"reasoning_effort": "high"}}} for name in ("auto", "claude-x", "gpt-x", "chat-x")}
    entry = {"protocol": "openai-chat-completions", "base_url": BASE_URL, "auth": {"type": "command", "command": [str(helper)]}, "model_metadata": metadata, **connection}
    world.write_settings({"provider": "copilot", "models": {"copilot": model}, "providers": {"copilot": entry}})
    world.environment.update({"HTTPS_PROXY": f"http://127.0.0.1:{copilot.port}", "SSL_CERT_FILE": str(copilot.certificate)})
    return copilot
