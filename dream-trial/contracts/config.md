# config: src/config/ and src/provider/{catalog,presets}.dream
Owner: config. All returned text is owned by the Alloc in scope. Give an Arena or keep the value. Imports are `use config.settings.{..}`.

## config.tree: JSON of any shape, order and unknown fields kept
- `pub enum Node { Null Flag(bool) Whole(i64) Real(f64) Raw(String) Text(String) List(Vec<Node>) Group(Vec<Entry>) }`, `pub struct Entry { pub key: String, pub value: Node }`
- `read_tree(text) -> Node fails TreeError` (a key that repeats is an error, as in the real engine), `write_tree(node) -> String` (compact), `put_node(mut out, node)`, `put_string(mut out, text)`, `text_node(text)`, `empty_group()`
- `node.get(key)`, `has(key)`, `text()`, `flag()`, `whole()`, `entries()`, `items()`, `set(key, value) -> bool`, `remove(key) -> bool`

## config.home: folders
- `pub struct Home { pub home: String, pub root: String, pub moved: bool }`
- `find_home() -> Home needs Env, Alloc fails HomeError` reads HOME and VOUY_HOME; `{error}` is the text for the user. `home_from(home, moved_to)` is for tests.
- `home.path(name)`, `home.shown(text)` (writes `~/.vouy` as `$VOUY_HOME` when it is moved)

## config.settings: one resolved view of settings.json, .vouy.json, the workspace entry and VOUY_* variables
- `load_settings(home: Home, workspace: str) -> Settings needs Alloc, Fs, Env fails SettingsError`. `plain_settings()` has the defaults only.
- `Settings`: provider, connections, permission_mode, effort, fast_mode, fast_mode_bound, ultrafast_mode, max_agent_steps, max_tool_result_bytes, auto_compact_percent, context, provider_order, provider_strict, review_model, first_call_tool_choice, additional_directories, run_model (VOUY_MODEL), merged (Node), user_rules and folder_rules (Node of `permission`; user first, folder after), origins, notes, quiet_notes, refused
- Print each of `notes` as `vouy: {note}` on stderr. `quiet_notes` are for a doctor only. If `refused` is Some, a VOUY_* value is wrong and startup of a chat stops with that text.
- Methods: `switch(path)` for each true or false setting (`settings.switch("session_titles")`, `"experimental.hooks"`, `"sound.max"`), `words(path)`, `origin(path)`, `connection(name)`, `knows(provider)`, `saved_model(provider)`, `model_for(provider)`, `first_model()`, `limit(name)` (context_limits), `on_demand(tool)` (tool_placement)
- `binding_problem(settings, provider, saved_binding) -> Option<str>`, `no_model_message(provider)`

## config.store: writes settings.json with lock, backups and atomic replace
- `change_settings(home, changes: [Change], by_command: bool = false) -> bool needs Alloc, Fs, Rand, Clock fails StoreError`. true: something changed. `{error}` is the reason in words.
- `Change`: `Put { path, value }`, `Drop { path }`, `Model { provider, model }`, `AddRule { workspace, category, pattern, action }`, `DropRule`, `ResetRules { workspace, scope }`, `AddFolder { workspace, folder }`, `DropFolder`, `ClearFolders { workspace }`, `Servers { workspace, approved, rejected, all }`, `ServerChoice { workspace, step }` with `ServerStep { Approve(name) Reject(name) ApproveAll RevokeAll Reset }`. A workspace of None means the user's own rules.

## config.connections: custom providers
- `Connection { id, protocol, base_url, auth, send_tool_choice, reviewer_model, title_model, vision_model, headers, timeouts, fetch_models, defaults, models }`
- `connection.request_url()`, `models_url()`, `first_model()`, `declared(id)`, `model(id) -> Option<ModelFacts>`, `effort_names(id)`, `binding()` (64 hex digits, as saved in a session's prefs)
- `request_fields(facts, effort) -> Vec<RequestField>`: extra top level JSON fields of a request, in order. They already hold the fields of the effort level.

## config.effort
- `parse_effort(text)`, `effort_label(effort)`, `is_auto(effort)`, `effective_effort(asked, listed)`

## config.keep and config.access: keys and headers of a connection
- `new_shelf() -> Shelf`: call it ONCE for the process, under the process Alloc. It keeps tokens and model lists.
- `open_access(connection, shelf, home_folder, limit_ms = 30000) -> Access needs Alloc, Io, Proc, Fs, Clock, Env fails AccessError`. home_folder is `home.home`. The helper command runs one at a time.
- `Access { authorization, headers, token, from_helper }`. After a 401 call `refuse_token(connection, access, shelf)` and, if `access.from_helper`, open once more.
- `has_key(connection) -> bool`, `header_message(connections)`

## config.options: ACP configOptions
- `Choice { provider, model, mode, effort, fast, ultrafast }`, `first_choice(settings) -> Option<Choice>`
- `Offers { models, others, signed_in }`: models of the active provider (`Listing.models`), models of the other built-in providers, and the names of the built-in providers with a login
- `write_options(settings, offers, choice, in_session = true) -> String` gives the JSON array, `write_modes(mode)` the `modes` object
- `apply_option(settings, shelf, home_folder, mut offers, mut choice, id, value, trust_problem = None) fails ChangeError { Refused(OptionError) Cancelled }` does one `session/set_config_option`. `OptionError { code, message, data }` is the JSON-RPC error; data is JSON text.
- For a built-in provider put its catalog into `offers.others` first; without it the answer is "Provider returned no supported models".

## config.command: `vouy config ...`
- `run_config(arguments: [str], home, workspace) -> i32` prints and gives the exit status. arguments are the words after `config`.

## provider.presets
- `PRESETS` (gateway, google, codex, grok), `preset(id)`, `preset_for(word)`, `route_name(id)`, `no_credential_text(id)`, `NO_CONNECTION_KEY`

## provider.catalog: model lists
- `list_models(connection, shelf, home_folder, force = false, trust_problem = None) -> Listing needs Alloc, Net, Io, Proc, Fs, Clock, Env fails Cancelled`. `Listing { models: Vec<ModelInfo>, trouble: Option<ModelsTrouble> }`; good lists are kept for 5 minutes, failures for 60 s.
- `declared_models(connection)`, `read_model_ids(body)`, `trouble_text(provider, trouble, kind, how_to_sign_in)`
