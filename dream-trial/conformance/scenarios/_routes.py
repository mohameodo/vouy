import base64
import json
import time

from lib.provider import RENDERERS, Handler, Provider

GATEWAY_KEY = "gateway-key-0123456789"
GEMINI_KEY = "gemini-key-0123456789"
CODEX_CLAIMS = {"https://api.openai.com/auth": {"chatgpt_account_id": "acct_1"}}
CODEX_TOKEN = f"e30.{base64.urlsafe_b64encode(json.dumps(CODEX_CLAIMS).encode()).decode().rstrip('=')}.c2ln"
GROK_TOKEN = "grok-token-0123456789"
GOOGLE_TOKEN = "google-token-0123456789"

GATEWAY_MODELS = [
    {"id": "openai/gpt-5.6-sol", "type": "language", "owned_by": "openai", "released": 300, "name": "GPT-5.6 Sol", "context_window": 400000, "max_tokens": 128000, "tags": ["tool-use", "reasoning", "vision"], "reasoning_options": [{"type": "effort", "values": ["minimal", "low", "medium", "high", "xhigh"]}], "pricing": {"input": "1", "output": "2", "service_tiers": {"priority": {"input": "2", "output": "4"}, "ultrafast": {"input": "6", "output": "9"}}}},
    {"id": "openai/gpt-5.6-luna", "type": "language", "owned_by": "openai", "released": 300, "context_window": 400000, "max_tokens": 128000, "tags": ["tool-use", "reasoning"], "reasoning_options": [{"type": "effort", "values": ["low", "medium"]}]},
    {"id": "anthropic/claude-opus-5.5", "type": "language", "owned_by": "anthropic", "released": 400, "context_window": 1000000, "max_tokens": 64000, "tags": ["tool-use", "reasoning", "vision", "explicit-caching"], "reasoning_options": [{"type": "effort", "values": ["low", "medium", "high", "max"]}], "fast_options": [{"type": "toggle"}]},
    {"id": "anthropic/claude-sonnet-5", "type": "language", "owned_by": "anthropic", "released": 350, "context_window": 200000, "max_tokens": 64000, "tags": ["tool-use", "vision"]},
    {"id": "google/gemini-4-neon", "type": "language", "owned_by": "google", "released": 380, "context_window": 1048576, "max_tokens": 65536, "tags": ["tool-use", "reasoning", "vision"], "reasoning_options": [{"type": "effort", "values": ["low", "medium", "high", "xhigh"]}]},
    {"id": "google/gemini-4-carbon", "type": "language", "owned_by": "google", "released": 381, "context_window": 1048576, "max_tokens": 65536, "tags": ["tool-use", "vision"]},
    {"id": "xai/grok-4.5", "type": "language", "owned_by": "xai", "released": 200, "context_window": 256000, "max_tokens": 32000, "tags": ["tool-use"], "pricing": {"fast": {"input": "1"}}},
    {"id": "alibaba/qwen-4", "type": "language", "owned_by": "alibaba", "released": 100, "context_window": 128000, "max_tokens": 8192, "tags": ["tool-use"]},
    {"id": "openai/gpt-6-sol", "type": "language", "owned_by": "openai", "released": 290, "name": "GPT-6 Sol", "context_window": 400000, "max_tokens": 128000, "tags": ["tool-use", "reasoning", "vision"], "reasoning_options": [{"type": "effort", "values": ["low", "medium", "high"]}]},
    {"id": "openai/gpt-5-mini", "type": "language", "owned_by": "openai", "released": 90, "context_window": 128000, "max_tokens": 128000, "tags": ["tool-use"]},
    {"id": "zai/glm-5.2", "type": "language", "owned_by": "zai", "released": 120, "context_window": 200000, "max_tokens": 32000, "tags": ["tool-use"]},
    {"id": "zai/glm-5.2-fast", "type": "language", "owned_by": "zai", "released": 121, "fast_variant_of": "zai/glm-5.2", "tags": ["tool-use"]},
    {"id": "openai/text-embedding-9", "type": "embedding"},
]
CODEX_MODELS = [
    {"slug": "gpt-6-sol", "visibility": "list", "supported_in_api": True, "supported_reasoning_levels": [{"effort": "low"}, {"effort": "medium"}, {"effort": "high"}, {"effort": "xhigh"}], "additional_speed_tiers": ["fast"], "input_modalities": ["text", "image"], "context_window": 272000},
    {"slug": "gpt-5.6-luna", "visibility": "list", "supported_in_api": True, "supported_reasoning_levels": [{"effort": "low"}, {"effort": "medium"}], "additional_speed_tiers": [], "input_modalities": ["text"], "context_window": 128000},
    {"slug": "gpt-hidden", "visibility": "hide", "supported_in_api": True, "supported_reasoning_levels": [], "additional_speed_tiers": [], "input_modalities": ["text"], "context_window": 128000},
]
GROK_MODELS = [
    {"model": "grok-4.7", "api_backend": "responses", "supports_reasoning_effort": True, "reasoning_efforts": [{"value": "low"}, {"value": "high"}], "context_window": 500000, "max_completion_tokens": 30000},
    {"model": "grok-4.5", "api_backend": "responses", "supports_reasoning_effort": False, "reasoning_efforts": [], "context_window": 256000},
    {"model": "grok-chat", "api_backend": "chat", "supports_reasoning_effort": False, "reasoning_efforts": [], "context_window": 256000},
]
GROK_MODALITIES = [{"id": "grok-4.7", "input_modalities": ["text", "image"]}, {"id": "grok-4.5", "input_modalities": ["text"]}]
GOOGLE_MODELS = [
    {"name": "models/gemini-3.5-flash-lite", "supportedGenerationMethods": ["generateContent"], "inputTokenLimit": 1048576, "outputTokenLimit": 65536},
    {"name": "models/gemini-4-carbon", "supportedGenerationMethods": ["generateContent"], "inputTokenLimit": 1048576, "outputTokenLimit": 65536},
    {"name": "models/gemini-4-neon", "supportedGenerationMethods": ["generateContent"], "inputTokenLimit": 1048576, "outputTokenLimit": 65536},
    {"name": "models/gemini-9-new", "supportedGenerationMethods": ["generateContent"], "inputTokenLimit": 5000, "outputTokenLimit": 500},
    {"name": "models/gemini-4-neon-tts", "supportedGenerationMethods": ["generateContent"]},
    {"name": "models/text-embedding-9", "supportedGenerationMethods": ["embedContent"]},
]


def gateway_events(reply, model):
    given = reply.usage or {}
    yield None, {"type": "stream-start", "warnings": []}
    yield None, {"type": "response-metadata", "id": "gen_1", "modelId": model}
    if reply.thoughts():
        yield None, {"type": "reasoning-start", "id": "r1"}
        for part in reply.thoughts():
            yield None, {"type": "reasoning-delta", "id": "r1", "delta": part}
        yield None, {"type": "reasoning-end", "id": "r1", "providerMetadata": {"anthropic": {"signature": "c2ln"}}}
    if reply.texts():
        yield None, {"type": "text-start", "id": "t1"}
        for part in reply.texts():
            yield None, {"type": "text-delta", "id": "t1", "delta": part}
        if reply.hang or reply.drop:
            return
        yield None, {"type": "text-end", "id": "t1"}
    if reply.hang or reply.drop:
        return
    for call in reply.tool_calls():
        yield None, {"type": "tool-input-start", "id": call.id, "toolName": call.name}
        for part in call.parts():
            yield None, {"type": "tool-input-delta", "id": call.id, "delta": part}
        yield None, {"type": "tool-input-end", "id": call.id}
        yield None, {"type": "tool-call", "toolCallId": call.id, "toolName": call.name, "input": call.text()}
    finish = reply.finish or ("tool-calls" if reply.tool_calls() else "stop")
    usage = {"inputTokens": {"total": given.get("input", 0), "cacheRead": given.get("cached", 0), "cacheWrite": 0}, "outputTokens": {"total": given.get("output", 0), "reasoning": given.get("reasoning", 0)}}
    yield None, {"type": "finish", "finishReason": {"unified": finish, "raw": finish}, "usage": usage, "providerMetadata": {"gateway": {"generationId": "gen_1", "routing": {"finalProvider": "fake"}}}}
    yield None, "[DONE]"


def google_events(reply, model):
    def event(kind, **more):
        return kind, {"event_type": kind, **more}

    yield event("interaction.created", interaction={"id": "", "model": model, "status": "in_progress"})
    index = 0
    if reply.thoughts():
        yield event("step.start", index=index, step={"type": "thought"})
        for part in reply.thoughts():
            yield event("step.delta", index=index, delta={"type": "thought_summary", "content": {"type": "text", "text": part}})
        yield event("step.delta", index=index, delta={"type": "thought_signature", "signature": "c2ln"})
        yield event("step.stop", index=index)
        index += 1
    if reply.texts():
        yield event("step.start", index=index, step={"type": "model_output"})
        for part in reply.texts():
            yield event("step.delta", index=index, delta={"type": "text", "text": part})
        if reply.hang or reply.drop:
            return
        yield event("step.stop", index=index)
        index += 1
    if reply.hang or reply.drop:
        return
    for call in reply.tool_calls():
        yield event("step.start", index=index, step={"type": "function_call", "id": call.id, "name": call.name, "signature": "ZmM=", "arguments": {}})
        for part in call.parts():
            yield event("step.delta", index=index, delta={"type": "arguments_delta", "arguments": part})
        yield event("step.stop", index=index)
        index += 1
    given = reply.usage or {}
    usage = {"total_input_tokens": given.get("input", 0), "total_output_tokens": given.get("output", 0), "total_thought_tokens": given.get("reasoning", 0), "total_cached_tokens": given.get("cached", 0)}
    status = "requires_action" if reply.tool_calls() else "incomplete" if reply.finish == "length" else "completed"
    yield event("interaction.completed", interaction={"id": "", "model": model, "status": status, "usage": usage})
    yield None, "[DONE]"


RENDERERS["/language-model"] = gateway_events
RENDERERS["/interactions"] = google_events
RENDERERS["/interactions:createPerUserQuota"] = google_events


class RoutesHandler(Handler):
    def do_GET(self):
        path = self.path.split("?")[0]
        lists = self.provider.lists
        if path not in lists:
            return super().do_GET()
        self.close_connection = True
        self.provider.asked.append((path, self.path, {k.lower(): v for k, v in self.headers.items()}))
        status, body = lists[path]
        self.whole(status, body, {})


class Routes(Provider):
    def __init__(self):
        super().__init__()
        self.server.RequestHandlerClass = type("Handler", (RoutesHandler,), {"provider": self})
        self.asked = []
        self.lists = {
            "/gateway/models": (200, {"object": "list", "data": GATEWAY_MODELS}),
            "/codex/models": (200, {"models": CODEX_MODELS}),
            "/grok/models": (200, {"data": GROK_MODELS}),
            "/grok/modalities": (200, {"models": GROK_MODALITIES}),
            "/google/v1beta/models": (200, {"models": GOOGLE_MODELS}),
        }

    @property
    def environment(self):
        root = f"http://127.0.0.1:{self.port}"
        return {
            "VOUY_TEST_GATEWAY_CHAT_URL": f"{root}/gateway/v4/ai/language-model",
            "VOUY_TEST_GATEWAY_MODELS_URL": f"{root}/gateway/models",
            "VOUY_TEST_GEMINI_BASE_URL": f"{root}/google",
            "VOUY_TEST_OPENAI_CODEX_RESPONSES_URL": f"{root}/codex/responses",
            "VOUY_TEST_OPENAI_CODEX_MODELS_URL": f"{root}/codex/models",
            "VOUY_TEST_XAI_GROK_RESPONSES_URL": f"{root}/grok/responses",
            "VOUY_TEST_XAI_GROK_MODELS_URL": f"{root}/grok/models",
            "VOUY_TEST_XAI_GROK_MODALITIES_URL": f"{root}/grok/modalities",
        }


def keep_login(world, name, token, account="acct_1"):
    path = world.home / ".vouy" / name
    ends = int(time.time() * 1000) + 86_400_000
    path.write_text(json.dumps({"version": 1, "access_token": token, "refresh_token": "refresh-1", "expires_at_ms": ends, "account_id": account}) + "\n")
    path.chmod(0o600)


def open_routes(world, provider, model=None, settings=None, signed_in=("gateway", "google", "codex", "grok")):
    world.provider.close()
    routes = world.provider = Routes()
    chosen = {"provider": provider, **({"models": {provider: model}} if model else {}), **(settings or {})}
    world.write_settings(chosen)
    world.environment.update(routes.environment)
    if "gateway" in signed_in:
        world.environment["AI_GATEWAY_API_KEY"] = GATEWAY_KEY
    if "google" in signed_in:
        world.environment["GEMINI_API_KEY"] = GEMINI_KEY
    if "codex" in signed_in:
        keep_login(world, "chatgpt-auth.json", CODEX_TOKEN)
    if "grok" in signed_in:
        keep_login(world, "grok-auth.json", GROK_TOKEN)
    return routes


def gateway_lines(*events):
    return [f"data: {event if isinstance(event, str) else json.dumps(event)}\n\n".encode() for event in events]


def search_events(query, result, text, tool="exa_search", call_id="srv_1", failed=False):
    finish = {"type": "finish", "finishReason": {"unified": "stop", "raw": "stop"}, "usage": {"inputTokens": {"total": 50}, "outputTokens": {"total": 9}}}
    return gateway_lines(
        {"type": "stream-start", "warnings": []},
        {"type": "tool-input-start", "id": call_id, "toolName": tool, "providerExecuted": True},
        {"type": "tool-input-delta", "id": call_id, "delta": json.dumps({"query": query})},
        {"type": "tool-input-end", "id": call_id},
        {"type": "tool-call", "toolCallId": call_id, "toolName": tool, "input": json.dumps({"query": query}), "providerExecuted": True},
        {"type": "tool-result", "toolCallId": call_id, "toolName": tool, "result": result, **({"isError": True} if failed else {})},
        {"type": "text-start", "id": "t1"},
        {"type": "text-delta", "id": "t1", "delta": text},
        {"type": "text-end", "id": "t1"},
        finish,
        "[DONE]",
    )
