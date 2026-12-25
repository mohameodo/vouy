# context: src/agent/{context,compaction,title,estimate}.dream and the helpers context_*, compaction_*
Owner: context. The texts are those of the real engine, byte for byte. What was compared is at the end.

## src/agent/context.dream: the system messages
Order in a request: stable messages, runtime messages, effort text, response language. Each is its own `Item.System`.

    pub enum PermissionMode { Ask Auto Full }
    pub struct Standing { terminal: bool = true, toolbox: String = "", host: String = "", client: String = "", project: String = "" }
    pub fn stable_messages(standing: Standing) -> Vec<String>
        terminal = params._meta.vouy.terminal of initialize, true when missing. toolbox = the whole toolbox message (skills owner).
        host = instructions of the app, client = client_prompt(params) of session/new, project = ProjectRules.content.
    pub fn client_prompt(params: str) -> Option<String> fails ClientPromptTrouble      Display gives the error text
    pub struct TurnFacts { workspace, model, permission = Ask, version = "0.0.20", channel = "stable", interactive = true, extra_folders = [], subagents = None }
    pub fn runtime_messages(facts: TurnFacts) -> Vec<String>
    pub struct RuntimeState { frozen: Option<Vec<String>> = None, known_update: Option<String> = None }
        fn refresh(mut self, current: [String]) -> Option<String>
            Once per step. Always send `frozen` as the runtime messages. A returned text goes to the end of the newest message, after "\n\n".
        fn after_summary(mut self, saved: [String], kept_update: Option<String>, current: [String]) -> Option<String>
            After a compaction or a resume with one. saved = saved_runtime_context(summary), kept_update = newest text in the kept turns for which is_update is true.
    pub fn system_items(stable: [String], runtime: [String], effort: str, main_agent: bool) -> Vec<Item>
    pub fn language_correction() -> Item
    pub fn is_greeting(prompt: str, has_tools_in_history: bool, has_attachments: bool, resumed: bool) -> bool     main agent only
    pub fn greeting_items() -> Vec<Item>          send no tools and max_output_tokens = GREETING_MAX_TOKENS
    pub fn greeting_effort(listed: [String]) -> Option<String>

## src/agent/context_rules.dream: AGENTS.md, VOUY.md, vouy.md
The real engine does not read CLAUDE.md, so neither do we.

    pub service RuleGate          which files outside the workspace may be read. `WorkspaceOnly {}` is the strict handler
    pub struct RuleQuery { workspace, home, vouy_home, targets: Vec<RuleTarget { path, folder }>, delivered, evaluated, remind, omitted, limits }
    pub struct ProjectRules { content, delivered, evaluated, notices, reminders, reminded }
    pub fn gather_rules(query: RuleQuery) -> ProjectRules            once, when a session opens
    pub fn rules_for_targets(query: RuleQuery) -> ProjectRules       when tool calls reach files
        A non-empty content goes to the end of the step's last tool result, after "\n\n".
        `delivered` and `evaluated` of the answer hold ONLY the new entries. Add them to the lists you pass next time, do not replace the lists.

## src/agent/estimate.dream
    pub fn text_tokens(text: str) -> u64 / texts_tokens(texts: [str]) -> u64
    pub fn measure(body: str) -> RequestCost                         body = the JSON of the whole request. `.tokens` is the estimate
    pub fn measure_with_pictures(body, payloads, identity) -> RequestCost
    pub fn calibrate(cost: RequestCost, before: RequestCost, exact: u64) -> RequestCost     with the count of the provider for the request before

## src/agent/compaction.dream: when, what and the result
    pub fn percent_override(text: Option<str>) -> PercentChoice { Unset Percent(u64) Refused }      VOUY_AUTO_COMPACT_PERCENT. Refused stops the start: PERCENT_RULE
    pub fn is_compact_command(prompt: str) -> bool
    pub fn compact_choice(signs: CompactSigns { size, something_old, requested, overflow_pending }) -> CompactChoice { Leave Compact CannotFit }
    pub struct CompactRequest {
        turns: Vec<PastTurn>            all turns after the last summary, oldest first, the running one last
        running: bool                   the last turn still runs
        summary: Option<String>         the saved summary before (encoded), count = its count
        size: Size                      Size.of(window, max output, percent), then set request, fixed, correction, overflow
        model, fallback: Option<String>  fallback_model(gateway, model)
        after_conversation: bool        true for automatic compaction: the notes request goes after the conversation as it was sent
        keeps_turns: bool = true        false when the model binds its reasoning to the whole conversation
        records: bool = true            false when the session has no folder
        instructions                    from the PreCompact hook
        toolbox: Option<String>         name of the toolbox tool
        runtime_context: Vec<String>    the runtime messages in force
        toolbox_menu: Option<ToolboxMenu>
    }
    pub fn compact(request: CompactRequest) -> Compacted needs Alloc, Records, NoteWriter fails CompactTrouble
    pub struct Compacted { summary, text, kept: Vec<PastTurn>, removed_turns, removed_items, kept_turns, count, tool_count, open_in_parts }
        summary is saved. removed_items counts items of the turn that was cut inside. kept_turns leaves out the running turn.
    pub fn summary_item(summary: str) -> Item         the first Item.User of the next request, before the kept turns
    pub fn summary_text(summary: str) -> String       the same as text, also for old summaries without the marker
    pub fn failure_text(trouble: CompactTrouble) -> str, NOT_STARTED, SCHEDULED, thinking_note(model, in_editor)
    pub fn notes_effort(listed: [String]) -> Option<String>        effort for a notes request that is not after the conversation
    pub fn hold_back_old_pictures(items: [Item], request_bytes: usize, limits: PictureLimits, most_result_bytes: usize) -> Vec<Item>

`PastTurn { user, items, answers, handles }` (compaction_window): user = the text of the prompt, items = everything after it, answers = replies of the user to questions,
handles = (call id, handle) of results that were saved elsewhere because they were long.

### Services to provide
    NoteWriter (compaction_notes)     fn write_notes(prompt: NotePrompt { model, system, user, after_conversation }) -> NoteAnswer { Notes(text) TooLong Incomplete Failed } fails Cancelled
        after_conversation false: system and user are the whole request, no tools.
        after_conversation true: send the last request again with its tools and settings, plus one Item.User with `user`. If the model calls a tool answer Incomplete.
    Records (compaction_records)      `FolderRecords { folder }` with one folder for each session. read_tool_result opens a record by its id (M1, T3, L1, P1): record_file(id).

### Order of the automatic case, at each step before the request is sent
1. Build the request, measure it, set size.request, ask compact_choice.
2. Compact: run the PreCompact hook, call compact, save it, replace the history by summary_item and kept, call after_summary, forget the calibration, build again.
3. CannotFit: end the turn with failure_text(NoRoom).
4. If the provider answers that the context is too long: set size.overflow and overflow_pending and go to 1, once for each step.
A summary that is ready is saved even when the user cancels at that moment. When a compaction fails nothing is changed in the history.

## src/agent/title.dream
    pub fn wants_model_title(gate: TitleGate) -> bool                false with VOUY_LOCAL_TITLES
    pub fn title_request(model: str, prompt: str) -> Option<ModelRequest>
    pub fn recent_title_request(model: str, items: [Item]) -> Option<ModelRequest>      for /rename without a title
    pub fn clean_title(raw: str) -> Option<String>
    pub fn local_title(prompt: str, has_pictures: bool) -> String
    TITLE_WAIT_MS, TITLE_GRACE_MS

## Compared with the real engine
Same bytes: all system messages except the toolbox message (skills owner), greeting, root rules, scoped rules, context updates after a change of mode, title request and local titles,
notes requests (written out, after the conversation, follow-up, compacting again) and the summaries they lead to, and the step at which automatic compaction starts.
Ported with tests but not compared: retry after a context overflow, the other model of the gateway, notes in several parts, calibration, held back pictures.
Not there: notes of a provider's own compaction, the progress percentage, search in the records, host instruction files, facts of macOS and Windows.
