import json
import os
import threading
import time

MODERN = "2026-07-28"
LEGACY = ["2025-11-25", "2025-06-18", "2025-03-26"]
PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="


def tool(name, description, properties=None, **more):
    schema = {"type": "object", "properties": properties or {}}
    return {"name": name, "description": description, "inputSchema": schema, **more}


TOOLS = [
    tool("echo", "Gives the text back.", {"text": {"type": "string"}}, title="Echo"),
    tool("add", "Adds two numbers.", {"a": {"type": "integer"}, "b": {"type": "integer"}}),
    tool("picture", "Gives a picture."),
    tool("resource", "Gives a text resource and a link."),
    tool("slow", "Works in steps and reports each one.", {"steps": {"type": "integer"}, "wait": {"type": "number"}}),
    tool("hang", "Never answers."),
    tool("crash", "Ends the server."),
    tool("fail", "Says that it failed."),
    tool("refuse", "Answers with a protocol error."),
    tool("big", "Gives a long text.", {"size": {"type": "integer"}}),
    tool("structured", "Gives structured content and the same as text."),
    tool("malformed", "Gives an answer without content."),
    tool("environment", "Gives the names of the environment."),
    tool("grow", "Adds a tool to the list."),
    tool("region", "Needs a header.", {"region": {"type": "string", "x-mcp-header": "Region"}}),
    tool("dotted.name", "Has a name that needs a hash."),
]
BROKEN = [{"name": "no_schema"}, {"name": "echo", "inputSchema": {"type": "object"}}]


class ToolServer:
    def __init__(self, era="legacy", page=6, log=None):
        self.era = era
        self.page = page
        self.log_path = log or os.environ.get("MCP_TEST_LOG")
        self.extra = []
        self.cancelled = set()
        self.lock = threading.Lock()

    def log(self, kind, value):
        if not self.log_path:
            return
        with self.lock, open(self.log_path, "a") as f:
            f.write(json.dumps({"kind": kind, "value": value}) + "\n")

    def answer(self, message, send):
        self.log("in", message)
        method = message.get("method")
        params = message.get("params") or {}
        number = message.get("id")
        if method == "notifications/cancelled":
            self.cancelled.add(params.get("requestId"))
            return None
        if number is None or method is None:
            return None

        def good(result):
            if self.era == "modern":
                result.setdefault("resultType", "complete")
            return {"jsonrpc": "2.0", "id": number, "result": result}

        def bad(code, text, data=None):
            error = {"code": code, "message": text}
            if data is not None:
                error["data"] = data
            return {"jsonrpc": "2.0", "id": number, "error": error}

        if method == "server/discover":
            if self.era != "modern":
                return bad(-32601, "Method not found")
            return good({"supportedVersions": [MODERN], "capabilities": {"tools": {}}, "serverInfo": {"name": "test", "version": "3.0"}, "instructions": "Be kind."})
        if method == "initialize":
            if self.era == "modern":
                return bad(-32022, "Unsupported protocol version", {"supported": [MODERN]})
            wanted = params.get("protocolVersion")
            version = "1999-01-01" if self.era == "old" else (wanted if wanted in LEGACY else LEGACY[0])
            return good({"protocolVersion": version, "capabilities": {"tools": {"listChanged": True}}, "serverInfo": {"name": "test", "version": "1.0"}})
        if method == "ping":
            return good({})
        if method == "tools/list":
            everything = TOOLS + self.extra + BROKEN
            at = int(params.get("cursor") or 0)
            result = {"tools": everything[at:at + self.page]}
            if at + self.page < len(everything):
                result["nextCursor"] = str(at + self.page)
            return good(result)
        if method != "tools/call":
            return bad(-32601, "Method not found")
        return self.call(params, number, good, bad, send)

    def call(self, params, number, good, bad, send):
        name = params.get("name")
        given = params.get("arguments") or {}
        token = (params.get("_meta") or {}).get("progressToken")

        def text(value, **more):
            return good({"content": [{"type": "text", "text": value}], **more})

        if name == "echo":
            return text(str(given.get("text")))
        if name == "add":
            if type(given.get("a")) is not int or type(given.get("b")) is not int:
                return bad(-32602, "a and b must be integers", {"got": given})
            return text(str(given["a"] + given["b"]))
        if name == "picture":
            return good({"content": [{"type": "text", "text": "here"}, {"type": "image", "data": PNG, "mimeType": "image/png"}]})
        if name == "resource":
            return good({"content": [{"type": "resource", "resource": {"uri": "test://one", "mimeType": "text/plain", "text": "inside"}}, {"type": "resource_link", "uri": "test://two", "name": "two"}]})
        if name == "slow":
            for step in range(given.get("steps", 3)):
                time.sleep(given.get("wait", 0.05))
                if number in self.cancelled:
                    self.log("stopped", number)
                    return None
                send({"jsonrpc": "2.0", "method": "notifications/progress", "params": {"progressToken": token, "progress": step + 1, "message": f"step {step + 1}"}})
            return text("done")
        if name == "hang":
            for _ in range(600):
                time.sleep(0.05)
                if number in self.cancelled:
                    self.log("stopped", number)
                    return None
            return None
        if name == "crash":
            os._exit(3)
        if name == "fail":
            return text("it went wrong", isError=True)
        if name == "refuse":
            return bad(-32000, "no way", {"why": "test"})
        if name == "big":
            return text("x" * given.get("size", 100000))
        if name == "structured":
            return good({"content": [{"type": "text", "text": '{"a": 1}'}], "structuredContent": {"a": 1}})
        if name == "malformed":
            return good({})
        if name == "environment":
            return text(",".join(sorted(os.environ)))
        if name == "grow":
            self.extra.append(tool("fresh", "A new tool."))
            send({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})
            return text("grown")
        if name == "region":
            return text(str(given.get("region")))
        if name == "dotted.name":
            return text("dotted")
        return bad(-32602, "Unknown tool: " + str(name))
