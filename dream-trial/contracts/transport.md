# transport: src/provider/{failure,sse,http,chat,retry,wire}.dream
Owner: transport. Everything here allocates in the Alloc in scope: give an Arena per model step, or per attempt.
The transport never logs keys. Failure texts have the key and every header value masked before anything is cut.

## The codec interface: src/provider/failure.dream (Codec, CodecTrouble)
```
pub struct CodecTrouble { pub name: String, pub resend: bool, pub status: Option<u16> = None, pub reply: String = "" }
pub fn trouble(name: str) -> CodecTrouble          pub fn trouble_of(error: CodecError) -> CodecTrouble

pub trait Codec {
    fn begin(mut self) -> String needs Alloc fails CodecTrouble         forget the last reply, give the request body
    fn accept(mut self, data: str) -> Vec<StreamEvent> needs Alloc fails CodecTrouble      the joined data lines of ONE SSE event
    fn done(self) -> bool                                               stop reading
    fn finish(mut self) -> Vec<StreamEvent> needs Alloc fails CodecTrouble                 called once, after done() or the end
}
```
`name` is the real engine's error name. `resend` means an unreadable reply. A `status` makes the trouble an HTTP failure with `reply` as its body: an error event of the Messages format is one.
A codec holds its ModelRequest and its options. `begin` is called before EVERY attempt, so one codec value serves all tries of a request.
The rules for events in contracts/codecs.md hold for every codec.

## Which wire format: src/provider/wire.dream
```
pub enum WireFormat { ChatCompletions Responses Messages Interactions }
pub fn open_codec(format: WireFormat, request: ModelRequest, options: CodecOptions, use_completion_limit: bool = false) -> AnyCodec needs Alloc
```
`pub fn request_path(format) -> str` is what follows the base URL. `pub fn add_format_headers(format, mut headers)` adds `anthropic-version: 2023-06-01` for Messages unless the connection gives one. Call it for each Endpoint.
A Responses reply that failed for good gives its text as a `Text` event and then the failure ModelError, as the real engine does.
`AnyCodec` implements Codec. The four formats are chat.dream (mine) and responses, anthropic, gemini (codecs developer).
`use_completion_limit` sends `max_completion_tokens` in place of `max_tokens` (chat only).

## One attempt: src/provider/http.dream
```
pub struct Endpoint {
    pub url: String                                  the whole URL of the request, path included
    pub authorization: Option<String> = None         whole header value, such as "Bearer KEY"
    pub headers: Vec<(String, String)> = []          extra headers of the connection
    pub connection: String = ""                      name for texts about timeouts
    pub user_agent: String = ""                      set it to "vouy/VERSION"
    pub connect_ms: i64 = 30000
    pub first_response_ms: i64 = 120000
    pub stall_ms: i64 = 600000
    pub trust_problem: Option<String> = None         from Trust, below
}
pub fn stream<C: Codec>(endpoint: Endpoint, mut codec: C, each: fn(StreamEvent)) -> FinishReason
    needs Net, Io, Env, Alloc fails Cancelled, Failure
```
`each` gets the events in order while they come. `Finished(reason)` is given to `each` too, and is what `stream` returns.
A `Failed` event of a codec does not reach `each`: `stream` fails with a Failure.
Cancelling the task (Io.race, Io.within, a cancelled scope) closes the socket and fails with Cancelled.
```
pub struct Reply { pub status: u16, pub body: String }
pub fn ask_once(endpoint: Endpoint, body: Option<str>, most_bytes: usize = 4 MiB, time_ms: i64 = 30000) -> Reply
    needs Net, Io, Env, Alloc fails Cancelled, Failure
```
`ask_once` is GET without a body and POST with one, accept is application/json. For model lists and small calls. A status other than 200 is a Reply, not a failure.

### Trust: once at the start of the process
```
pub struct Trust { pub roots: Roots, pub problem: Option<String> }
pub fn load_trust() -> Trust needs Fs, Env, Alloc
```
In main: `let trust = load_trust()`, then `provide Net = Tls { roots: move trust.roots }`. `SSL_CERT_FILE` adds to the system store. Copy `problem` into each Endpoint: https requests then fail with that text. Plain http still works. Only TLS 1.3 servers can be reached.
A redirect is never followed: any status but 200 fails, so the key goes to no other host.
Proxy variables are read per request: http_proxy, https_proxy, all_proxy, no_proxy, small and capital letters. `pub fn proxy_note() -> Option<String> needs Env, Alloc` gives the sentence for a proxy variable that cannot be used.

## All tries of a request: src/provider/retry.dream
```
pub enum RetryState { Waiting Retrying Recovered Failed }
pub struct RetryNote { pub state: RetryState, pub attempt: u32, pub cause: String, pub message: Option<String> }
pub fn stream_with_retries<C: Codec>(endpoint: Endpoint, mut codec: C, each: fn(StreamEvent), tell: fn(RetryNote), budget_ms: Option<i64> = None) -> FinishReason
    needs Net, Io, Env, Alloc fails Cancelled, Failure
```
It repeats without end for connection loss, 5xx and 429, with the real engine's waits, until the task is cancelled or the budget (vouy ask: `ASK_BUDGET_MS`) is over. It gives up at the third unreadable reply. `Retry-After` is obeyed up to 30 s.
`tell` gets `Retrying` just BEFORE a new attempt starts. Throw away the text, reasoning and calls collected from the failed attempt then. When text was already shown, the real engine sends the notice `↻ Restarted the answer`.
The words in `cause` are those of the real log.jsonl: offline, dropped, server, rate_limited, unreadable. `message` is None for Recovered.

## Failure: src/provider/failure.dream
```
pub struct Failure {
    pub kind: FailureKind            Http, Provider, Codec, Offline, Dropped, Unreadable, Setup
    pub name: String                 the real engine's name: "ProviderError", "IncompleteStream", "rate_limited", "bad_gateway"...
    pub status: Option<u16>
    pub detail: String               body or text, normalised and masked
    pub retry_after_s: Option<u64>
    pub status_cause: Option<String>
}
failure.retry_cause() -> RetryCause?     Offline, Dropped, Server, RateLimited, Unreadable, or None when it is final
failure.is_refusal() -> bool             an HTTP status answered. ACP: send turn_text as an agent message, then stopReason "refusal"
failure.turn_text(model: str, context_window: Option<u64>, max_output: Option<u64>) -> String needs Alloc
failure.context_overflow() -> bool       413, or 400 with a known phrase
failure.out_of_credits() -> bool
failure.short() -> String                a few words, such as "connection refused"
```
When `is_refusal()` is false the real ACP server answers session/prompt with the JSON-RPC error -32603 and `name` as its message.

## chat only: src/provider/chat.dream
`ChatCodec.new(request, options, use_completion_limit) -> ChatCodec`, `chat_body(request, options, use_completion_limit) -> String fails CodecTrouble`.
Tool calls come only when the reply is whole (at `finish`), as in the real engine. A reply cut by its length limit gives no calls and `Finished(Length)`.
A structured reply can be asked for with a `response_format` SettingField in request_fields.

## What the core does before a request
- A Replay whose call ids are not the calls of its message fails with InvalidProviderState: drop such a Replay.
- Arguments of an earlier call that are not a JSON object must be replaced by `{}`.
