# agents: src/agents/ and src/hooks/
Owner: agents.

# Subagents
One `TeamDesk` for the whole process holds the subagents of every open chat. It is a handler of the service `Team`.
A subagent of a chat gets no `subagent` tool itself: the real engine does not offer it over ACP either. A call from a child is still answered (only a message to "parent" is taken).

## How the core plugs it in, in this order, all under the process Heap
    provide TeamWatch = ..        yours, see below
    provide Team = new_team()
    provide ChildRunner = ..      yours. Its impl may `needs Team`, because it is provided after Team
    then ONE long task beside the main loop: serve_team()?       cancel it at the end of the process. Without it every call answers "not available"

## src/agents/team.dream: free functions
    pub fn open_chat(facts: RootFacts) needs Alloc, Team, ChildRunner                       once for each chat that is made or loaded
    pub fn next_mail(session: str) -> Option<Mail> needs Alloc, Team fails Cancelled
        Waits until a report or message is there. None: nothing works any more. See "The prompt" below.
    pub fn call_subagent(session, call_id, arguments: str) -> ToolOutput needs Alloc, Team fails Cancelled      used by subagent.run
    pub fn take_joined(child: str) -> Vec<Joined> needs Alloc, Team                         in a child's turn, before each model step
    pub fn ask_parent(child: str, ask: ParentAsk) -> Verdict needs Alloc, Team fails Cancelled
        In a child's turn, when its permission mode leaves a call to a person. Blocks until the parent, the user or the check answered.
    pub fn app_request(params: str) -> AppAnswer needs Alloc, Team, ChildRunner             the method `_vouy/subagent`
    pub enum AppAnswer { Result(String)  Refused(String) }                                  Refused is error -32602 with this message
Direct calls of the service:
    Team.note(session) -> Option<String>           the system note for TurnFacts.subagents (None: no children). Read it again after a subagent call and at the start of a turn
    Team.prompt_cancelled(session)                 after session/cancel. Requests for approval are refused; the children go on, as in the real engine
    Team.close_root(session) fails Cancelled       the chat closes: children are cancelled and recorded, waits until they ended
    Team.doing(child, label: Option<str>)          a tool call of a child starts (its name) or ends (None): shown by status and the app
    Team.tell_parent(child, text, typed: [String]) -> Told      for ask_user_question of a child: `for_parent` of tools/question.dream, then this. `refusal_of(told)` + `sentence` give the reason
All other functions of the service are for team.dream itself.

    pub struct RootFacts { session, workspace: String, home: Option<String> (HOME/.vouy), models: Vec<String> = [] (catalog, [] when unknown),
                           records: Vec<ChildRecord> = [] (all child lines of the saved session, in order), delivered: Vec<String> = [] (work ids of its `child_report` items) }
    pub struct Mail { text: String, child: String, work: String ("" for a message), call: Option<String> }
    pub struct Joined { text: String, by_user: bool }
    pub struct ParentAsk { label: String ("file_mutation"), tool: String, arguments: String, call: String }
    pub enum Verdict { Allowed  Denied { reason: Option<String> } }
    pub struct ChildRecord { spawned: bool, child, work: String, outcome: String = "" (ok failed cancelled interrupted lost), data: Option<String> = None }
(RootFacts, Mail, Joined, ParentAsk, Verdict, ChildRecord, ChildTurn, ChildEnd, Told and refusal_of are in src/agents/desk.dream. Outcome is in reports.dream.)

## The prompt (seen in the real engine)
`session/prompt` answers only when the chat is quiet:
    run the user's turn; then: while next_mail(session)? is Some(mail) { run one more turn whose user text is mail.text }
For each Mail before its turn:
  - `call` is Some: send `tool_call_update` {toolCallId: call, status: "completed", content: [text of the mail]}, also for a failed child.
  - save the user item, and when `work` is not "" the item `child_report` {child, work_id}.
  - no `user_message_chunk` for the chat.
On session/cancel: stop the turn or the wait in next_mail, call Team.prompt_cancelled, answer "cancelled". Mail that comes later waits and is given out by the loop after the next prompt's turn.

## What the core gives
    pub service ChildRunner {
        fn run(turn: ChildTurn) -> ChildEnd needs Alloc fails Cancelled     one turn of a child with the core's turn loop. It is cancelled when the child is stopped. Use an Arena of your own
        fn last_text(child: str) -> String needs Alloc                      the last text the child wrote, "" for none. Asked after a cancel and when a chat is loaded
        fn history(child: str) -> Option<ChildHistory> needs Alloc          None: it cannot be read
    }
    pub struct ChildTurn { session (the child's id, make its session with `parent` = root when `first`), root, workspace, agent, work: String, first: bool, by_user: bool, text: String,
        instructions: String ("" for none), profile: Profile, model, effort: Option<String> (None: as the child's saved session, else as the chat) }
    pub struct ChildEnd { outcome: Outcome (Completed Failed), text: String (last reply), cause: Option<String> = None ("provider_http_error: API request failed .."), files: Vec<String> = [] (changed files, named when the turn did not complete) }
    pub struct ChildHistory { updates: Vec<String> (JSON of session/update params {"sessionId","update"}), earlier: bool }
A child's turn: system prompt = `system_prompt(profile, base)` + `role_text(agent, "main", instructions)` of reports.dream; the user item is `text` unchanged.
Tools: what `allows_tool(profile, ..)` lets through, never `subagent`. Permission mode of the chat, unless profile.permission_mode is Some.
Its updates go out as session/update with the child's id as sessionId, first `user_message_chunk` with the text.
A Joined text goes in as a User item: `parent_steering(text)` of reports.dream, or your usual steering text when by_user.

    pub service TeamWatch {
        fn changed(root: str, params: str)              send the notification `_vouy/subagent/changed` with these params. Only called after the app asked once
        fn record(root: str, record: ChildRecord)       append it to the chat's saved session: Record.Spawned or Record.Finished
        fn check(root: str, agent: str, ask: ParentAsk) -> Checked needs Alloc fails Cancelled
            check the child's call with the chat's own permissions, as if the parent made it; ask the client when they say so.
            Allowed, Refused(why), or Unchecked when it cannot be checked. The real engine sends for it a request_permission whose toolCallId is "subagent:{agent}:{ask.call}",
            and a tool_call "{agent}: Writing" that ends "completed" with the text "The parent's check allowed this call."
    }

## src/agents/subagent.dream: the tool
    pub fn face() -> ToolFace needs Alloc
    pub fn title(arguments: str) -> String needs Alloc                           "tester · Review a.txt", "checked subagents", as the real engine
    pub fn need(context: ToolContext, arguments: str) -> Need needs Alloc        always Nothing
    pub fn run(context: ToolContext, arguments: str) -> ToolOutput needs Alloc, Team fails Cancelled
In the tool table: `subagent subagent front waits`.

## src/agents/profiles.dream
    pub struct Profile { name, description: String, source: Source, model, effort, permission_mode: Option<String> ("ask" "auto" "yolo"), tools, mcp_servers: Option<Vec<String>>, prompt: String, prompt_mode: PromptMode, ignored: Vec<Ignored> }
    pub struct Roots { home: Option<String> (HOME/.vouy), workspace: Option<String> }
    pub fn load_profile(roots: Roots, name: str) -> Profile needs Alloc, Fs fails ProfileTrouble
    pub fn list_profiles(roots: Roots) -> Vec<Profile> needs Alloc, Fs
    pub fn allows_tool(profile: Profile, tool: str, behind: [String]) -> bool
    pub fn allows_server(profile: Profile, server: str) -> bool
    pub fn system_prompt(profile: Profile, base: str) -> String needs Alloc

# Hooks
Nothing is kept between events: hook files and trust are read again for each event, as a person may change them.
Hooks are off unless the setting experimental.hooks is on, as in the real engine: give that as HookHome.enabled.

## src/hooks/moments.dream: what the turn loop calls
    pub const DENIED_RETRIES: usize = 3
    pub struct HookTurn { home: HookHome, scope: Scope }
    pub struct Shown { warning: bool, text: String }
    pub struct ToolMoment { name: String, arguments: String, call: String, is_mcp: bool = false, permission_name: Option<String> = None, aliases_of_others: Vec<String> = [], inside_toolbox: bool = false }
    enum Hint { Unset, Allow, Ask }
    pub struct BeforeTool { hint: Hint = Unset, arguments: Option<String> = None, blocked: Option<String> = None, stop: Option<String> = None, context: Option<String> = None, shown: Vec<Shown> = [] }
    pub struct AfterTool { output: Option<String> = None, context: Option<String> = None, stop: Option<String> = None, shown: Vec<Shown> = [] }
    pub struct AtPrompt { blocked: Option<String> = None, prompt: Option<String> = None, context: Option<String> = None, shown: Vec<Shown> = [] }
    pub enum PermissionAnswer { Ask, Allow, Deny(String), Stopped(String) }
    pub struct AtCompact { blocked: Option<String> = None, by_changed_hook: bool = false, instructions: Option<String> = None, shown: Vec<Shown> = [] }
    pub struct Change { refusal: Option<String> = None, shown: Vec<Shown> = [] }
    pub fn show_notices(notices: [Notice]) -> Vec<Shown>
    pub fn frame(event: str, tool: Option<str>, body: str) -> String
      pub fn before_tool(self, tool: ToolMoment) -> BeforeTool
      pub fn permission(self, tool: ToolMoment, label: str) -> (PermissionAnswer, Vec<Shown>)
      pub fn denied(self, tool: ToolMoment, why: str, retries: usize) -> (bool, Vec<Shown>)
      pub fn after_tool(self, tool: ToolMoment, output: str, failed: bool) -> AfterTool
      pub fn after_batch(self, tools: [ToolMoment]) -> AfterTool
      pub fn prompt(self, prompt: str) -> AtPrompt
      pub fn session_start(self, resumed: bool) -> (Option<String>, Vec<Shown>)
      pub fn session_end(self, reason: str, at_exit: bool)
      pub fn stop(self, last_reply: str, continuations: u32) -> (Option<String>, Vec<Shown>)
      pub fn before_compact(self, trigger: str) -> AtCompact
      pub fn after_compact(self, trigger: str, removed_turns: i64, summary_bytes: i64) -> Vec<Shown>
      pub fn interrupt(self) -> Vec<Shown>
      pub fn stop_failure(self, status: i64, detail: str) -> Vec<Shown>
      pub fn before_model(self, model: str, messages: i64) -> Vec<Shown>
      pub fn after_model(self, model: str, outcome: str, input_tokens: Option<i64>, output_tokens: Option<i64>) -> Vec<Shown>
      pub fn notification(self, kind: str, message: str)
      pub fn may_load_instructions(self, path: str, nested: bool) -> bool
      pub fn config_change(self, source: str, key: str, old_value: Option<str>, new_value: str) -> Change
      pub fn before_model_switch(self, old_model: str, new_model: str) -> Change
      pub fn after_model_switch(self, old_model: str, new_model: str) -> (Option<String>, Vec<Shown>)
      pub fn held(self) -> Vec<Shown>
Every method of HookTurn needs Alloc, Fs, Io, Proc, Env, Clock and fails Cancelled (held: Alloc and Fs only). Send each Shown as a `notice` update (severity warning or info).
Still for the core: cut `AfterTool.output` to the tool result limit, with the notice "Hook output for {tool} was cut to {n} bytes, the tool result limit".

## src/hooks/event.dream
    pub struct Scope { surface, session_id, chat_session_id, agent, turn_id, subagent_id, folder, project, permission_mode, transcript }

## src/hooks/loader.dream, src/hooks/host.dream
    pub struct HookHome { enabled: bool, home: String (HOME), root: String (HOME/.vouy or VOUY_HOME), workspace: String, trust_required: bool = true }
    pub fn dispatch(home: HookHome, event: Event, within_ms: Option<i64> = None) -> Option<Outcome> needs Alloc, Fs, Io, Proc, Env, Clock fails Cancelled
    pub fn held_notices(home: HookHome, surface: Surface) -> Held { waiting, changed }        what to tell the person about hooks that are not approved
    pub enum Decision { Proceed Allow Ask Deny }

## src/hooks/command.dream: `vouy hook ...`
    pub fn run_hook(arguments: [str] (after "hook"), setup: HookSetup) -> i32 needs Alloc, Fs, Io, Proc, Env, Clock, Rand, Out, Err, ServerTrust fails Cancelled
    pub struct HookSetup { home: Option<HookHome>, agent_is_vouy: bool (AI_AGENT == "vouy") }
    pub service ServerTrust { fn approve_all(workspace) fails String;  fn revoke_all(workspace) -> bool fails String }       NoServerTrust refuses
`run_hook` starts programs whose input may be closed early: see survive_closed_pipes in src/hooks/process.dream.
