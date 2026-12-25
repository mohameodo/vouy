# permissions: src/permissions/
Owner: permissions

The turn loop calls `decide` once for each tool call, after the tool's `need` and before `run`, also when the need is Nothing. When unsure the answer is Ask, Review or Deny.
Every function needs Alloc only, unless it says more. An Arena is fine.

## The one question: src/permissions/decide.dream
- `pub fn decide(case: Case, policy: Policy) -> Verdict needs Alloc, Fs, Env`
- `pub struct Case { tool: String, need: Need, arguments: String, level: Level, background: bool = false, workspace: String, home: String, guarded: Vec<String> = [], name: Option<String> = None, folders: Vec<String> = [], hook: HookWish = Silent, names_clear: bool = false, terminal_name: Option<String> = None, file_key: Option<Vec<u8>> = None, changes_nothing: bool = false }`
  - `tool` is the name the model called. `home` is the user's home folder. `folders` are settings.additional_directories.
  - `level` is `builtin_level(tool)` or `host_level(approval, arguments)`. A host tool may have Need.Nothing, its level then decides.
  - `guarded` are absolute files and folders that no file tool may write in any mode: the hooks trust file and the control folder.
  - `name` is the permission name `mcp_<server>_<tool>` of an MCP tool. `Need.Named` with such a tool works too.
  - `hook` is the answer of a PreToolUse hook: `HookWish { Silent Allow Ask }`. A hook that denies never comes here.
  - `names_clear` is true ONLY when the command runs without the user's shell startup files, or when it is known that they redefine none of its words. When false, a build or test command goes to the reviewer in auto mode.
  - `terminal_name` is `command_name(...)` of the shell tool for a run on a terminal, else None. `file_key` is the key of `Bench.change`. Both find saved rules.
  - `changes_nothing` is true when a file tool would write the bytes that are there. Such a call needs no answer, unless a rule keeps read_file from the file or a hook asks.
- `pub fn is_waved_through(case, policy) -> bool`: true when the call would be admitted without looking at the change (full access, a rule, a grant or a hook).
- `pub struct Policy { mode: Mode = Auto, rules: Vec<Rule> = [], grants: Vec<Grant> = [], can_ask: bool = false, saved: Vec<SavedRule> = [] }`. One for each session. `can_ask` is false when nobody can answer (vouy ask).
- `pub enum Verdict {`
  - `Allow { command: Option<String> }`: run it. If `command` is Some, run EXACTLY this text in place of the command. `with_command(arguments, text)` writes it into the arguments. The card keeps the old text. Never drop it: the old text could start programs that the repository names.
  - `Ask { grants: Vec<Grant> }`: ask the user (see ask.dream). On Session call `remember(mut policy.grants, grants)`.
  - `Review { grants: Vec<Grant> }`: auto mode, call the reviewer. Not allowed until it says Cleared.
  - `Deny { reason: Reason }`: do not run. The text for the model is `denied_text(tool, reason)`.
  `}`
- `pub fn hidden(tool: str, name: Option<str>, policy: Policy) -> bool`: leave this tool out of the model's list.
- `pub fn with_command(arguments: str, command: str) -> Option<String>`. None: treat it as denied.

After a question or a review the user or the reviewer has seen the OLD text, so run that one.
For a file set `ToolContext.approved_path` to the path of the need.
For bad arguments the answer is `Deny { Unreadable }`. When the tool has a `preflight`, call that before `decide` and give its text to the model.

## Modes and rules: src/permissions/rules.dream
- `pub enum Mode { Ask Auto Full }`, `Mode.read(text: str) -> Option<Mode>` (ask, auto, full-access, yolo), `mode.label()`, `mode.shown()`. Default is Auto.
- `pub struct Rule { permission: String, pattern: String, action: Action }`, the last rule that matches wins.
- `pub fn read_rules(node: Tree) -> Vec<Rule> fails RuleError` reads the `permission` value of the settings (`json.tree.Tree`). Put the rules of the workspace after those of the user.
- `pub struct Grant { permission: String, pattern: String }`, `pub fn remember(mut grants: Vec<Grant>, more: [Grant])`
- `pub fn idle_domain_rules(rules: [Rule]) -> usize`: how many web_fetch rules can never match, for a warning.

## Levels: src/permissions/levels.dream
- `pub enum Level { Free AskOnly Review }`, `pub fn builtin_level(tool: str) -> Level` (an unknown tool is Review)
- `pub fn read_approval(node: Tree) -> Approval fails ApprovalError`
- `pub fn host_level(approval: Option<Approval>, arguments: str) -> Level`. An action that the map does not name is Review. No map at all is Free.

## Words: src/permissions/ask.dream
- `pub fn ask_params(question: Question) -> String` the params of session/request_permission; `Question { session_id, call_id, tool, title, kind, arguments, explanation: Option<String> = None }`
- `pub fn label(tool: str, need: Need) -> String` the title of the card
- `pub enum Answer { Once Session Reject Cancelled }`, `pub fn read_answer(result: str) -> Answer`. Everything unclear is Reject. A Reject answers the model with `denied_text(tool, User)`.
- `pub enum Reason { User Policy NobodyToAsk UnsafeGit Guarded Unreadable }`, `pub fn denied_text(tool: str, reason: Reason) -> String`
- `pub enum Held { Caution { advice } Incomplete Malformed { cause } NoAnswer { tries, cause } Refused { cause } BudgetUsed NoReviewer AnswersUnread }`, `held.is_unavailable()`, `pub fn held_text(tool: str, held: Held) -> String`, `pub fn explain(held: Held) -> String`

## Saved rules of a session: src/permissions/saved.dream
- `read_saved(text) -> Vec<SavedRule> fails Damaged` reads the session setting `permissions`. A session with damaged rules does not open.
- A saved deny wins over every allow except full access. A saved allow does not win over a rule that denies or a hook that asks.
- `for_child(rules)` keeps only the denies: a subagent never gets a saved allow.

## Automatic review: src/permissions/reviewer.dream, src/permissions/evidence.dream, wired in src/acp/review.dream
- `subject_of(session, call, need, facts)` makes the action, the targets and the branch. `Reviews.judge(call, subject)` asks. Without a person (`vouy ask`) an unavailable review is held. A subagent asks its parent.
- `is_sensitive` in paths.dream names more places than the Zig engine (all of .git and .vouy, .gitconfig, .envrc and others), so those writes go to the reviewer here and not there.
- `pub fn review_in_turn<E>(mut turn: ReviewTurn, job: ReviewJob, call: fn(ModelRequest) -> ReviewReply fails E) -> Outcome fails E`. Make one `ReviewTurn {}` for each user turn. It remembers held actions and stops after 64 reviews without an answer.
- `pub fn review<E>(job, call) -> Outcome fails E` is the same without the memory. `call` runs up to four times.
- `pub enum Outcome { Cleared { note: String } Stopped(Held) }`. Only Cleared lets the action run.
  Stopped and `held.is_unavailable()` and can_ask: ask the user with `explanation: Some(explain(held))`. Every other Stopped: answer the model with `held_text`.
- `pub enum ReviewReply { Answered { calls: Vec<ToolCall> } Failed { temporary: bool, cause: String, tries: usize } }`. `call` gives each try 30 s (REVIEW_SECONDS) and retries temporary failures for up to 2 minutes (REVIEW_RETRY_SECONDS). `cause` is "HTTP 503" or a short name, never a key or a body.
- `ReviewJob { model (settings.review_model, else DEFAULT_REVIEW_MODEL; "" means none is set up), call: ToolCall, action: ReviewAction, targets: Vec<(role, path)>, words: Vec<String> (all prompts of the user in this chat, oldest first, nothing else), words_gone: usize (earlier prompts that a compaction dropped), branch: Option<String> (set only when a push names the branch the folder is on), results: Vec<PriorResult> (finished tool results before the call, oldest first, without held ones), from_child: bool }`
- `ReviewAction { Command { command, folder, background, shell, startup_files } Input { arguments, receiver: Option<Receiver> } Change { tool, path, before: Option<String>, after } Tool { tool, arguments, schema: Option<String>, from_server } }`
- `PriorResult { call_id, tool, text, answers: Vec<AnsweredQuestion { question, answer }> = [] }`. Fill `answers` only for ask_user_question: they count as the user's own words.
