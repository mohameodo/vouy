# web: src/tools/web/, src/tools/plan.dream, src/tools/question.dream, src/tools/result.dream
Owner: web. Every tool module has `face() -> ToolFace`, `need(context: ToolContext, arguments: str) -> Need` and `run(context: ToolContext, arguments: str) -> ToolOutput`.

## update_plan: src/tools/plan.dream
    pub fn run(context, arguments) -> ToolOutput needs Alloc
Need is Nothing. The real engine sends NO `plan` session update. The app builds its checklist from the `tool_call` with name "update_plan"
and `rawInput` = the arguments, so send those like for every other tool.
    pub fn plan_update(arguments: str) -> Option<String> needs Alloc
gives the standard ACP object `{"sessionUpdate":"plan","entries":[..]}` for a client that wants it. The Vouy app does not need it.

## ask_user_question: src/tools/question.dream
    pub fn run(context, arguments) -> ToolOutput needs Alloc, Client fails Cancelled
Need is Nothing. It sends one `session/request_permission` for each question with `toolCall._meta.vouy.question = true` and waits. This is a question,
not a permission check: do not add an own card. For a subagent call this instead of `run`:
    pub fn for_parent(arguments: str) -> ParentQuestion needs Alloc
    pub enum ParentQuestion { Ask { message: String }  Answer(ToolOutput) }
On Ask send `message` to the parent, then answer the call with `sent_to_parent()` or `not_sent_to_parent(why: str)` (both -> ToolOutput needs Alloc).

## read_tool_result: src/tools/result.dream
    pub fn run(context, arguments) -> ToolOutput needs Alloc, Fs, Records
Need is Nothing. Saved results are files `{context.session_folder}/blobs/{sha256 hex}`, mode 0400, as in a real v2 session. Handle: `result-{hex}.txt`.
Handles `vouy-command-replay-{12 hex}-{sha256}.bin` of the shell are read from the same folder.
For every tool result, before it goes to the model:
    pub fn shorten(context: ToolContext, tool: str, text: str, most: usize = 32768) -> String needs Alloc, Fs
A text that fits comes back as it is. A longer one is saved and replaced by a preview with its handle. `most` is settings.max_tool_result_bytes;
`shell` and tools whose name starts with `mcp_` are cut at 16 KiB by themselves. Call it for read_tool_result too: that one is only cut at the end, not saved again.
    pub fn save(folder: str, text: str) -> String needs Alloc, Fs fails SaveTrouble          the handle; folder = session_folder
    pub fn save_blob(folder: str, bytes: [u8]) -> String needs Alloc, Fs fails SaveTrouble   the hex name of the blob
    pub fn put_blob(folder: str, bytes: [u8]) -> String needs Alloc, Fs fails IoError         the same with the exact error
    pub fn save_pictures(folder: str, pictures: [ToolPicture]) -> String needs Alloc, Fs fails SaveTrouble   the handle `image-result-..`
    pub enum SaveTrouble { NoSession  ResultTooLarge  NotWritten }
    pub service Records {
        fn read_record(folder: str, file: str) -> Option<String>            file = "compacted-T12.txt" (T tool call, M turn, L compaction, P part)
        fn search_records(folder: str, phrases: [String]) -> Option<String>   the finished text; None: nothing can be searched
    }
    pub struct NoRecords {}     nothing is saved, search says that it is unavailable
Real handlers are in src/tools/saved_search.dream:
    pub struct SavedRecords {}  plain files `{session_folder}/compacted-*.txt`, as `FolderRecords { folder: session_folder }` of the context module writes them
    pub struct BlobRecords { blobs: Vec<(String, String)> }   (record name, sha256 hex) for a session that keeps its records as blobs (`compaction_records`)

## web_fetch: src/tools/web/fetch.dream
    pub fn run(context, arguments) -> ToolOutput needs Alloc, Net, Io, Fs, PageCache fails Cancelled
Need is Fetch { url } with the canonical https address, or Nothing when the arguments are refused (run then tells the model).
`Net` MUST be able to do `Net.secure`: `provide Net = Tls { roots: Roots.of_system()? }`. As in the real engine it connects directly, not through a proxy,
to an address that was checked. A Net handler for a proxy must pass `connect` and `lookup` on unchanged.
    src/tools/web/pages.dream: pub service PageCache { fn recall(url: str) -> Option<Page>  fn keep(url: str, page: Page) }
    pub struct Page { url, status, mime, kind: Kind, content, size, blob, extension }     pub enum Kind { Html Text Binary }
    `NoPages {}` keeps nothing. `KeptPages.new() -> KeptPages needs Alloc, Io` keeps pages for 15 minutes (1024 pages, 50 MiB).
    Make ONE per running engine and provide it under the process Heap, never inside of a turn's Arena: `provide PageCache = KeptPages.new()`.

## web_search: src/tools/web/search.dream
Only models of the Vouy gateway have it: the provider runs it, never a custom connection. Do not list it in `tools` otherwise.
    pub fn run(context, arguments) -> ToolOutput needs Alloc, SearchEngine fails Cancelled
    pub service SearchEngine { fn search(question: SearchQuestion) -> Vec<SearchPart> fails SearchFailure }
    pub enum SearchFailure { Unavailable  Failed { name: String }  Stopped }
    pub struct NoSearch {}       always Unavailable: the tool gives the real engine's "unavailable" text
    pub fn read_question(arguments: str) -> SearchQuestion needs Alloc fails SearchTrouble
    pub fn results_text(query: str, parts: [SearchPart]) -> String needs Alloc
For the one who writes the gateway's SearchEngine: `gateway_tools(engine, question)` gives the tools field, `gateway_part(call_id, result)` reads a result,
WORKER_PROMPT and MOST_WORKER_TOKENS belong to the request. NOT THERE: the transport of that request (the gateway's v4 language-model protocol).

## Helpers anyone may use
    src/tools/web/shown_url.dream   pub fn shown(url: str) -> String needs Alloc        an address without its secrets, for people and logs
    src/tools/web/words.dream       pub fn terminal_safe(text: str) -> String needs Alloc
                                    pub fn scalar(text: str) -> String needs Alloc      for values inside of tags in model text
                                    pub fn failure_json(tool, message, details: [(str, str)], suggestion) -> String needs Alloc     details hold JSON values
