"""Run with the path to a Windows Vouy executable. Uses disposable profiles only."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if "id" not in request:
            self.send_response(202)
            self.end_headers()
            return
        if request["method"] == "initialize":
            result = dict(protocolVersion=request["params"]["protocolVersion"],
                          capabilities={"tools": {}}, serverInfo=dict(name="fixture", version="1"))
        else:
            result = {"tools": [dict(name="hello", description="fixture", inputSchema={"type": "object"})]}
        data = json.dumps(dict(jsonrpc="2.0", id=request["id"], result=result)).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def check(exe, url, shared):
    with tempfile.TemporaryDirectory() as root:
        folder = Path(root) / ".vouy"
        env = dict(os.environ, HOME=root, USERPROFILE=root, VOUY_HOME=str(folder),
                   VOUY_NO_OPEN_BROWSER="1")

        def run(*args, success=True):
            result = subprocess.run([exe, "mcp", *args], cwd=root, env=env,
                                    capture_output=True, timeout=20)
            if (result.returncode == 0) != success:
                raise RuntimeError(args[0], result.stderr)
            return result.stdout

        if shared:
            folder.mkdir()
            subprocess.run(["icacls", folder, "/grant", "*S-1-1-0:(OI)(CI)R"], check=True)
        run("add", "--global", "--no-login", "fixture", url, success=not shared)
        if shared:
            assert not (folder / "mcp.json").exists()
            return
        assert json.loads(run("list", "--json"))["servers"][0]["name"] == "fixture"
        report = json.loads(run("show", "fixture", "--json"))
        assert report["status"] == "ready" and report["tools"][0]["name"] == "hello"
        run("remove", "--global", "fixture")
        assert not json.loads(run("list", "--json"))["servers"]


if __name__ == "__main__":
    exe = str(Path(sys.argv[1]).resolve(strict=True))
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for shared in (False, True):
                check(exe, f"http://127.0.0.1:{server.server_port}/mcp", shared)
        finally:
            server.shutdown()
    print("Fresh and shared profile checks passed")
