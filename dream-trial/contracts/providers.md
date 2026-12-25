# Providers: gateway, google, codex, grok, Copilot
Files: src/provider/built_in.dream (sign-ins, endpoints, model lists), gateway_catalog.dream and plan_catalog.dream (reading the lists), gateway.dream (codec of the gateway's own protocol), gemini_errors.dream (Google's error wording), copilot.dream (pure parts), copilot_calls.dream (network calls and sessions). src/agent/route.dream joins them.

## A route
`open_route` gives a `Route`. For a built-in provider `route.built` is set and the model list is not read yet: call `settle(mut route, model)` before the first request. It fills efforts, window, pictures and the reviewer model, and turns off fast modes that the model lacks. `route.ride(fast, ultrafast, session, parent)` sets the speed and the ids that the providers get as headers.
`Purpose` says what a request is for. Only `Turn` sends effort, speed, search and the trace header. `Review` sends no session id.

## Service Keys
A method of a service cannot fail with memory of its handler, so results are kept and read by a second call:
- `open_built` then `ticket()` or `no_ticket()`
- `prepare` then `known(one)`. Lists are kept 300 s, a failure 60 s.
- `steer` then `way()`: which model, endpoint and headers Copilot gives for a request. `leave` drops an Auto session after a refusal.

## Copilot
A connection with a command sign-in and a host of githubcopilot.com. The model list is read once per connection. Auto sessions are kept in the shelf of config/keep.dream, 32 at most, by connection and session id. No lookup makes a request fail: without an answer the connection's own protocol is used.
A replay is sent only when the model in the request is the model of the setting. A session of Auto therefore sends none, as the real engine does.

## Tests
conformance groups `routes`, `grok` (headers, body, renewal of the login, limits, broken replies) and `vision`. scenarios/_routes.py is a fake of the four providers, scenarios/_copilot.py a fake of Copilot behind a local proxy with its own throwaway certificate (SSL_CERT_FILE).

## Effort and compaction on the gateway
GPT-6 and later take a change of effort as a message (`src/agent/effort_updates.dream`). Every request names the first effort of the session. `Talk.efforts` keeps one entry per turn and the journal saves it as `turn_effort`. When the gateway refuses the messages, the request goes once more without them.
A summary keeps no turn after it when the model binds its thinking to the text before it (`src/agent/bound_thinking.dream`).

## Pictures for models that see none
`Route.sight` says how a model gets pictures: `Native`, `Reader(model)`, `Blind`, or `Unknown` when the list does not name the model. With a reader the model gets names such as `[Image #1]` and the tool `vision` (src/tools/vision.dream), which asks the reader for facts. The first request of a turn with a new picture offers only that tool. The gateway reads with google/gemini-2.5-flash, a connection with its `vision_model`. Codex, Google and Grok have no reader.

## The models command
`vouy models` asks the chosen built-in provider for its list. Without a login it names the way to sign in. The Zig engine only says AuthenticationRejected there, and shows the public list for the gateway and Google. `--json` has no `name` for models of the gateway and Google.

## Not built
- `vouy usage` for the gateway, Codex and Grok. It says so and ends with 1.
- The compaction block that Claude 4.6 and GPT-6 write themselves on the gateway. Our own summary is used, as the real engine does when the block fails.
- Cache warming, and the gateway routing settings other than provider order and strict.
- The pause of the Google plan when its allowance is used up, and its own waits of 2 s and 4 s after 503 and 504. The usual retry waits apply.
