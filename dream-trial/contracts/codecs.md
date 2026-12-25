# Codecs: responses, anthropic, gemini, copilot (developer: codecs)
Files: src/provider/codec_parts.dream (shared by my codecs), responses.dream, anthropic.dream, gemini.dream, copilot.dream. All pure: no network, no files, only `needs Alloc`.

## One shape for all three wire formats
`use provider.codec_parts.{CodecError, CodecOptions, SettingField}`
```
pub struct SettingField { pub name: String, pub value: String }        value is JSON text
pub struct CodecOptions {
    pub send_tool_choice: bool = false                                  settings "tool_choice" is "send"
    pub request_fields: Vec<SettingField> = []                          the model's own request fields from the settings
    pub effort_fields: Option<Vec<SettingField>> = None                 fields of the level in request.effort; None: the level is not declared
    pub include_reasoning: bool = false                                 responses: ask for encrypted reasoning (model declares effort levels)
    pub reencrypts_reasoning: bool = false                              responses: true for GitHub Copilot
    pub secrets: Vec<String> = []                                       masked in failure texts
}
```
Each of `provider.responses`, `provider.anthropic`, `provider.gemini` has
```
pub const PATH: str                                                     "/responses", "/messages", "/v1beta/interactions"
pub fn request_body(request: ModelRequest, options: CodecOptions) -> String needs Alloc fails CodecError
pub struct Reducer
    pub fn start(request: ModelRequest, options: CodecOptions) -> Reducer needs Alloc fails CodecError
    pub fn accept(mut self, data: str) -> Vec<StreamEvent> needs Alloc fails CodecError     data = the joined data lines of ONE SSE event
    pub fn done(self) -> bool                                           stop reading the stream
    pub fn finish(mut self) -> Vec<StreamEvent> needs Alloc fails CodecError
```
Use: `accept` every event until `done()` or the end of the stream, then ALWAYS `finish()` once. `finish` fails with an incomplete stream when the reply did not end properly.
`finish` gives, in order: CallEnded for calls still open, Served, Usage, Replay (when there is state to keep), then Finished or Failed. A comment or an empty event must not reach `accept`. "[DONE]" may be passed on.

`CodecError` implements Display with the real engine's error name. `error.resend()` is true when the reply was damaged or cut on the way and the same request may be sent again.
`Failed.message` is short text for people. `Failed.code` is the provider's own code.

## Meaning of the events
- `CallStarted.index` counts the calls of one reply from 0. A SECOND `CallStarted` for the same index starts that call again: drop its earlier id and arguments. This happens when a provider replaces arguments, and when a call repeats an earlier call and gets its first id back.
- Ids are already made unique (`vouy_call_N` when missing, empty or used before). Keep the id from the last CallStarted.
- A call without arguments gives "{}". Malformed arguments come as sent; the tool loop answers them.
- `Reasoning("")` means that reasoning started and has no text yet.
- `Served.model` is set only when the reply names another model than the request.
- `Usage.input` is the whole prompt, cached parts included. `Usage.output` includes reasoning.

## Replay
`Replay(text)` belongs to the whole assistant reply: keep it in `Item.Assistant.replay` together with the reply's whole text, or in `Item.Reasoning.replay` when there is no text. One of the two, not both. Order of items of one reply: Reasoning, Assistant, Call...
Replay is bound to the connection AND the model that made it. Whoever builds the ModelRequest must leave it None when either differs, as the real engine does. A replay of the wrong form fails with InvalidProviderState.

## Notes
- `required_tool` forces that tool. It must be in `tools`.
- Anthropic cache control: the real engine sends none by itself for this protocol. A connection that wants it sets `cache_control` in its request fields, and it is written as given. Cache counts are read.
- Gemini: `request.effort` is the thinking level by name, "auto" or None sends none. A level the model does not have fails with UnsupportedGoogleThinkingLevel. Google gets no output limit, as in the real engine.

## copilot
```
pub enum Protocol { ChatCompletions Responses Messages }
pub const AUTO_MODEL, AUTO_PATH, SESSION_PATH, MODELS_PATH: str
pub fn serves(base_url: str, has_auth_command: bool) -> bool needs Alloc
pub fn has_pictures(items: [Item]) -> bool
pub struct Listed { pub id: String, pub protocol: Protocol }
pub fn listed_models(body: str) -> Option<Vec<Listed>> needs Alloc      body of GET /models
pub fn included_model(body: str) -> Option<Listed> needs Alloc          the model when Auto is out of reach
pub fn base_url_for(base_url: str, protocol: Protocol) -> String needs Alloc
pub fn auto_body(items: [Item]) -> Option<String> needs Alloc           body for POST /auto; None: go to /models/session
pub const SESSION_BODY: str                                             body for POST /models/session
pub struct Chosen { pub model: String, pub token: String, pub protocol: Option<Protocol>, pub vision: Option<bool>, pub expires_at: i64 }
pub fn chosen_in(body: str) -> Option<Chosen> needs Alloc               the reply of /auto and of /models/session
pub struct Header { pub name: String, pub value: String }
pub fn request_headers(items: [Item], starts_user_turn: bool, session_token: Option<str>) -> Vec<Header> needs Alloc
pub fn session_usable(chosen: Chosen, now: i64, images: bool) -> bool
pub fn drops_session(status: u32) -> bool
```
The transport makes the calls and keeps the sessions and the model list. As in the real engine:
- A named model: read GET /models once per connection (10 s). A model that is not listed keeps the protocol of the connection.
- Model "auto": use the kept session when `session_usable`. Else POST `auto_body` to /auto (5 s), then SESSION_BODY to /models/session (5 s). A fresh session is used with images = false. When both fail: GET /models and `included_model`, else send the request unchanged.
- `Chosen.protocol` None: look the model up in the model list. Keep 32 sessions, one for each connection and conversation. Forget one when `drops_session(status)`.
- A lookup that fails never fails the request. Only a cancel does. The token is a secret: put it into `CodecOptions.secrets`.

## Do not start tools early
All `CallEnded` events come from `finish()`. Run the calls only when `finish()` ended with `Finished(ToolCalls)`. After `Finished(Length)` or `ContentFilter` a call may be cut: discard it.
