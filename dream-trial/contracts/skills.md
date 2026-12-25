# skills: src/skills/ and src/tools/toolbox.dream
Owner: skills. All of this is written and tested.

## Catalog: src/skills/catalog.dream
    pub fn load(workspace: str, home: str, managed: str, configured: [String] = [], mods: [ModRoot] = []) -> Catalog needs Alloc, Fs, Env
`managed` is HOME/.vouy/skills. `configured` are folders from the settings, `mods` are skill folders of mods. Load it once for each turn.
Catalog has `skills`, `diagnostics`, `authorities`, `namespace`, `roots`.

## Menu (the second system message): src/skills/menu.dream
    pub fn menu_message(catalog: Catalog, servers: [String], behind: [ToolFace], context_window: Option<u64>) -> Bounded { menu, shortened } needs Alloc
    pub fn all_entries(catalog: Catalog, servers: [String], behind: [ToolFace]) -> Vec<Entry> needs Alloc
    pub fn entries_hash(entries: [Entry]) -> u64 needs Alloc
    pub fn change_note(entries: [Entry]) -> String needs Alloc
`behind` in this order: install_skill, monitor, file_outline, regex_search, json_query, diff_files, find_symbol, git_history, folder_tree
(only those that are there). The menu is made once for a session and kept with the same bytes. When `entries_hash` changes, add
`change_note` as a system message at the end.

## Skills named in a prompt ($name, /name, "use the X skill"): src/skills/mentions.dream
    pub fn explicit_section(catalog: Catalog, prompt: str) -> Option<Section> needs Alloc, Fs
Put `"{prompt}\n\n{section.text}"` in the user's message for the model. `summary`, `notice` and `diagnostic` are notices for the person.

## Tools
`skills.install` is install_skill: `face()`, `need(context, arguments)`, `run(context, arguments) fails Cancelled` needs Alloc, Fs, Io, Proc, Clock, Rand.
`install.looks_like_install(command)` and `install.run_command(context, command)` are for the shell tool ("npx skills add ..").
`tools.toolbox` is toolbox: `face()`, `need(..)` and `run(..)` need Alloc, Fs, Env, Toolbox. `title(arguments)` is the title of the tool call.
Its update has `_meta.vouy.toolCall.internal` true. `ToolOutput.notices` are notes for the person (severity info).
A `Need.Named` of toolbox has the tool names of the permission rules: `skill`, `mcp_select_tool`, `capability_search`. They only read.

toolbox needs the service `Toolbox`, which the core provides for each session from the registry and MCP:
    fn behind() -> Vec<ToolFace> needs Alloc                 built-in tools behind toolbox
    fn servers() -> Vec<String> needs Alloc                  MCP servers in the menu
    fn describe(name: str) -> Option<Described> needs Alloc  an MCP tool: Definition(json) or Unavailable(why)
    fn list_server(name: str) -> Option<String> needs Alloc  one line for each tool; None when there is no such server
    fn search_servers(search: ServerSearch { query, server, limit, cursor, most_bytes }) -> String needs Alloc
        the JSON page `{"tools":[..],"count":n,"total_matches":n,"more_available":b,"next_cursor":..}`
`pub struct NoServers { tools: Vec<ToolFace> = [] }` implements it for a session without MCP.

A `toolbox {run}` is NOT run by `toolbox.run`. Before title, need and run the core calls
    pub fn carried_call(arguments: str) -> Option<Carried { name, arguments }> needs Alloc
and when it gives Some and the tool is there, handles it as if the model had called that tool. The result still answers the toolbox call.
When there is no such tool, call `toolbox.run`: it says why.

## Ranking: src/skills/retrieval.dream
    pub fn retrieve(search: Search, domain: Domain, documents: [Document]) -> Page fails CursorFault
The ranking and the cursors of the engine's search, also for MCP tools (Domain.McpPages). `page.cursor_after(kept)` is next_cursor.

## Slash commands: src/skills/commands.dream
    pub fn advertised(mods: bool = false) -> String needs Alloc         the availableCommands JSON array
    pub fn command_of(text: str) -> Option<Command> needs Alloc         Compact, Rename { title }, or Slash { name, rest }
    pub fn answer(name: str, rest: str, skills: [Skill]) -> String needs Alloc, CommandHost     fenced text, sent as one agent_message_chunk; then end_turn
    pub fn checked_title(raw: str) -> str fails TitleFault              `fault.message()` goes with error -32602
    pub fn renamed_note(title) / kept_note(title, why)                  the notices of /rename (info / warning)
    pub const NOTHING_TO_COMPACT                                        error -32600 of /compact with an empty chat
Use `command_of` only when the prompt is exactly one non-empty text block.
    pub service CommandHost { fn run_words(words: [String]) -> Ran { code, text } needs Alloc   fn options() -> String needs Alloc   fn mods_are_on() -> bool }
`run_words` runs the command line words (`["status"]`, `["doctor", "install", ..]`, `["--version"]`, `["mcp", "list"]`, `["config"]`) and collects
Out and Err. `options` is the configOptions JSON array of the session.

## Settings
`src/skills/rules.dream`: `skill_rules(settings) -> SkillRules` reads `skill_symlink_authorities` and the limits `skill_description_bytes`, `skill_catalog_bytes`, `skill_file_bytes` and `skill_chunk_bytes` of `context_limits`. Pass it as `ToolContext.skills`. `known` holds the skills of the first menu of the chat: only these open with their location.
In `src/acp/prompt.dream` a loaded mention tells only `notice` and `diagnostic`, not `summary`. A note about the context (project rules, skills, limits) has severity info and is told once in a session: `tell_once` in prompt.dream, `Book.is_news` in the turn.
