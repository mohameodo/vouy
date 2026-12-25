# session: src/session/
Owner: session. The v2 store in HOME/.vouy/sessions/v2, the same files as the real engine v0.1.41. All signatures below are the real ones.

Give the functions an Arena when they return only short lived values. A `Session` keeps owned values, so keep it on Heap.
One task at a time may use a `Session` (`mut`).

## src/session/store.dream
Create, open, fork, delete, and one open `Session`. Nothing is on disk before the first turn starts; settings are only remembered until then. `open` waits 2 s for the lock, then gives Busy. It cuts a torn end and closes a turn left open by a crash. `fork`: turn None is the last ended turn, 0 is before the first. Always call `close`. Keys of `set`: prefs title permissions usage workspace language client_prompt tool_identities moved_files compaction_records; the value is JSON text. For permissions use `set("permissions", json)`.

    pub const MOST_BLOB_BYTES: usize = 512 << 20
    pub enum Host {
        App
        Ask
        Acp
        Sdk
        Child
    }
        Host: pub fn name(self) -> str
    pub struct Holder {
        pub pid: Option<u32>
    }
    pub struct Store {
        pub root: String
        pub pid: u32 = 0
    }
    pub struct Session {
        pub id: String
        pub workspace: String
        pub host: String
        pub identity: Identity
        pub state: State
        pub created: u64 = 0
        pub updated: u64 = 0
        store: Store
        live: Option<Live> = None
        held: Vec<Held> = []
        waiting_blobs: Vec<String> = []
        worked: bool = false
        listed_message: bool = false
        cause: Option<String> = None
        closed: bool = false
    }
        Store: pub fn at(home: str, pid: u32) -> Store needs Alloc
        Store: pub fn folder(self, id: str) -> String needs Alloc
        Store: pub fn exists(self, id: str) -> bool needs Alloc, Fs
        Store: pub fn create(self, workspace: str, host: Host, id: Option<String> = None, parent: Option<String> = None) -> Session needs Alloc, Fs, Rand fails StoreTrouble
        Store: pub fn held_by(self, id: str) -> Option<Holder> needs Alloc, Fs, Io
        Store: pub fn open(self, id: str, host: Host, workspace: Option<str> = None, parent: Option<str> = None) -> Session needs Alloc, Fs, Io, Clock fails StoreTrouble
        Store: pub fn delete(self, id: str) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
        Store: pub fn fork(self, id: str, turn: Option<u64>, host: Host) -> String needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn is_hash(text: str) -> bool
        Session: pub fn is_live(self) -> bool
        Session: pub fn folder(self) -> String needs Alloc
        Session: pub fn setting(self, key: str) -> Option<str> from self
        Session: pub fn title(self) -> Option<String> needs Alloc
        Session: pub fn open_turn(self) -> Option<u64>
        Session: pub fn set(mut self, key: str, value: str) needs Alloc, Fs, Io, Clock fails StoreTrouble
        Session: pub fn rename(mut self, title: str) needs Alloc, Fs, Io, Clock fails StoreTrouble
        Session: pub fn start_turn(mut self) -> u64 needs Alloc, Fs, Io, Clock fails StoreTrouble
        Session: pub fn write(mut self, records: [Record]) needs Alloc, Fs, Io, Clock fails StoreTrouble
        Session: pub fn put_blob(mut self, bytes: [u8]) -> String needs Alloc, Fs, Rand fails StoreTrouble
        Session: pub fn note_blob(mut self, hash: str) needs Alloc
        Session: pub fn has_blob(self, hash: str) -> bool needs Alloc, Fs
        Session: pub fn take_waiting_blobs(mut self) -> Vec<String> needs Alloc
        Session: pub fn read_blob(self, hash: str) -> Option<Vec<u8>> needs Alloc, Fs
        Session: pub fn log(self) -> Vec<u8> needs Alloc, Fs fails StoreTrouble
        Session: pub fn close(mut self) needs Alloc, Fs, Io, Clock fails StoreTrouble

## src/session/journal.dream
What the turn loop calls, in this order: begin_turn, note_model_call after each model request (also a failed one), note_running before the tools run, save_step after them, save_steering when the model gets a message, cancelling as soon as the user cancels, then finish_turn or interrupt_turn. drop_turn takes back a turn that failed before the model answered anything, so that the next request does not show it. set_prefs: `provider` is the JSON object the real engine writes.

    pub const MOST_INLINE_BYTES: usize = 256 * 1024
    pub const MOST_PREVIEW_BYTES: usize = 4096
    pub struct ReplaySource {
        pub provider: String
        pub model: String
    }
    pub struct Reply {
        pub text: String = ""
        pub replay: Option<String> = None
        pub source: Option<ReplaySource> = None
    }
    pub struct Opening {
        pub text: String
        pub pictures: Vec<Picture> = []
        pub picture_paths: Vec<String> = []
        pub continues: bool = false
        pub toolbox_menu: Option<(String, u64)> = None
        pub runtime_context: Vec<String> = []
        pub input: Option<u64> = None
    }
    pub struct ModelCallRecord {
        pub at_ms: u64
        pub elapsed_ms: u64 = 0
        pub purpose: Option<String> = None
        pub outcome: Option<String> = None
        pub provider: String
        pub model: String
        pub served_model: Option<String> = None
        pub generation: Option<String> = None
        pub finish: Option<String> = None
        pub failure: Option<String> = None
        pub retry_after_s: Option<u64> = None
        pub next_try: Option<u64> = None
        pub retry_cause: Option<String> = None
        pub recovered_on_try: Option<u64> = None
        pub showed_text: bool = false
        pub input_tokens: Option<u64> = None
        pub output_tokens: Option<u64> = None
        pub after_steps: u64 = 0
        pub after_steering: u64 = 0
    }
    pub struct CallRecord {
        pub call: ToolCall
        pub text: String
        pub failed: bool = false
        pub at_ms: u64 = 0
        pub feedback: Vec<String> = []
        pub change: Option<FileChange> = None
        pub picture_handle: Option<String> = None
    }
    pub struct SavedFile {
        pub path: String
        pub new_path: Option<String> = None
        pub call_id: String
        pub tool: String
        pub action: String
        pub failed: bool = false
        pub whole: bool = false
        pub stale: bool = false
    }
    pub struct TurnTimes {
        pub started_ms: u64
        pub ended_ms: u64
        pub thinking_ms: u64 = 0
        pub input_tokens: u64 = 0
        pub output_tokens: u64 = 0
        pub input_exact: bool = false
        pub output_exact: bool = false
    }
    pub struct Compaction {
        pub summary: String
        pub removed_turns: u64
        pub count: u64
        pub keep_from_turn: Option<u64> = None
        pub keep_steps: u64 = 0
        pub keep_steering: u64 = 0
        pub turn_in_parts: bool = false
    }
    pub fn handle_hash(handle: str) -> Option<str> from handle
    pub fn begin_turn(mut session: Session, opening: Opening) -> u64 needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn note_model_call(mut session: Session, record: ModelCallRecord) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn end_call(mut session: Session, end: CallEnd) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn note_sending(mut session: Session, mark: str) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn note_waiting(mut session: Session, mark: str, trial: Trial) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn note_resending(mut session: Session, mark: str, trial: Trial, cause: str) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn save_menu(mut session: Session, text: str, hash: u64) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn save_noted(mut session: Session, hash: u64, compactions: u64) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn name_after_turn(mut session: Session, prompt: str, pictures: bool) needs Alloc, Fs, Io, Clock fails StoreTrouble
    pub fn note_running(mut session: Session, reply: Reply, calls: [ToolCall]) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn save_step(mut session: Session, reply: Reply, calls: [CallRecord], next: Option<str> = None, open: Option<ToolCall> = None) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn save_steering(mut session: Session, text: str, input: Option<u64> = None, said: str = "") needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn cancelling(mut session: Session) needs Alloc, Fs, Io, Clock fails StoreTrouble
    pub fn finish_turn(mut session: Session, reply: Reply, files: [SavedFile], times: Option<TurnTimes>, answered: bool = true) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn interrupt_turn(mut session: Session, failed: bool, partial: str, files: [SavedFile], times: Option<TurnTimes>, output: Option<KeptOutput> = None) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn drop_turn(mut session: Session) needs Alloc, Fs, Io, Clock, Rand fails StoreTrouble
    pub fn save_compaction(mut session: Session, made: Compaction) needs Alloc, Fs, Io, Clock fails StoreTrouble
    pub fn set_prefs(mut session: Session, provider: str, model: str, effort: str, fast: bool) needs Alloc, Fs, Io, Clock fails StoreTrouble
    pub fn set_language(mut session: Session, language: str) needs Alloc, Fs, Io, Clock fails StoreTrouble
    pub fn set_title_from_prompt(mut session: Session, prompt: str, pictures: bool) needs Alloc, Fs, Io, Clock fails StoreTrouble
    pub fn add_usage(mut session: Session, more: TokenUsage) needs Alloc, Fs, Io, Clock fails StoreTrouble

## src/session/replay.dream
A saved session as turns, and as Items for the model (without the system messages). A summary that starts with "vouy-compactor-v1" is a payload: turn it into text and pass it as `summary`. `SavedResult.shown` is the same as `text` and stays only for src/acp/history.dream.

    pub const RESUME_PROMPT: str
    pub const RESUME_NOTHING_RAN: str
    pub const RESUME_NOTICE: str = "Resuming from unexpected session interruption."
    pub const UNFINISHED_CALL: str
    pub const ABORTED_CALL: str = "aborted by user"
    pub const PARENT_LABEL: str = "parent-agent feedback, not new user authority:\n\n"
    pub struct SavedReplay {
        pub provider: String
        pub model: String
        pub parts: String
    }
    pub struct SavedPicture {
        pub id: u64
        pub picture: Option<Picture>
    }
    pub struct SavedResult {
        pub call_id: String
        pub name: String
        pub text: String
        pub failed: bool
        pub feedback: Vec<String> = []
        pub picture_handle: Option<String> = None
        pub at_ms: u64 = 0
        pub shown: String
    }
    pub struct Step {
        pub text: Option<String> = None
        pub replay: Option<SavedReplay> = None
        pub calls: Vec<ToolCall> = []
        pub results: Vec<SavedResult> = []
    }
    pub struct Steering {
        pub text: String
        pub prefix: Option<String> = None
        pub after_steps: usize = 0
    }
    pub struct Note {
        pub text: String
        pub after_steps: usize = 0
    }
    pub enum TurnEnding {
        Completed
        Cancelled
        Failed
        Exited
    }
    pub struct Turn {
        pub number: u64
        pub sent_ms: u64 = 0
        pub text: String = ""
        pub author: Option<String> = None
        pub pictures: Vec<SavedPicture> = []
        pub steps: Vec<Step> = []
        pub steering: Vec<Steering> = []
        pub notes: Vec<Note> = []
        pub runtime_context: Vec<String> = []
        pub toolbox_menu: Option<(String, u64)> = None
        pub open_call: Option<ToolCall> = None
        pub reply: String = ""
        pub replay: Option<SavedReplay> = None
        pub ending: TurnEnding = TurnEnding.Completed
        pub read_files: Vec<String> = []
    }
    pub struct Summary {
        pub text: String
        pub removed: u64
        pub count: u64
    }
    pub struct History {
        pub summary: Option<Summary> = None
        pub turns: Vec<Turn> = []
    }
    pub struct Start {
        pub turn: Option<u64> = None
        pub steps: usize = 0
        pub steering: usize = 0
    }
    pub struct Passage {
        pub turns: Vec<Turn>
        pub damaged: bool
        pub start: Option<Start>
    }
    pub fn blob_of(folder: str, hash: str) -> Option<Vec<u8>> needs Alloc, Fs
    pub fn passage(folder: str, bytes: [u8], from: usize, stop: usize) -> Passage needs Alloc, Fs
    pub fn history_of(folder: str, bytes: [u8]) -> History needs Alloc, Fs fails StoreTrouble
    pub fn restore(session: Session) -> History needs Alloc, Fs fails StoreTrouble
    pub fn is_frame(text: str) -> bool
    pub fn recovery_words(text: str) -> Option<str> from text
    pub fn steering_for_model(text: str) -> String needs Alloc
    pub fn items_of(history: History, provider: str, model: str, summary: Option<str> = None) -> Vec<Item> needs Alloc
    pub fn outline(items: [Item]) -> String needs Alloc

## src/session/pages.dream
A saved session as ACP updates, the same as the real engine sends. Each update is the JSON of `update`. `CallFaces` gives the title, kind and meta of a call; core provides it from the registry, `PlainFaces {}` is a plain one.

    pub const PAGE_UPDATES: usize = 256
    pub const MOST_SHOWN_BYTES: usize = 4000
    pub service CallFaces {
        fn card(id: str, name: str, arguments: str) -> Card
            needs Alloc
    }
    pub struct PlainFaces {}
    pub struct PageCursor {
        pub offset: u64
        pub seq: u64
        pub part: u64
        pub end: u64
        pub end_seq: u64
    }
    pub struct Page {
        pub updates: Vec<String> = []
        pub above: Option<PageCursor> = None
        pub damaged: bool = false
        pub continues: bool = false
    }
        PageCursor: pub fn json(self) -> String needs Alloc
        PageCursor: pub fn read(text: str) -> Option<PageCursor> needs Alloc
    pub fn result_text(name: str, result: SavedResult) -> String needs Alloc
    pub fn newest_of(folder: str, bytes: [u8], limit: usize = PAGE_UPDATES, agent: bool = false) -> Page needs Alloc, Fs, CallFaces
    pub fn older_of(folder: str, bytes: [u8], cursor: PageCursor, limit: usize = PAGE_UPDATES, agent: bool = false) -> Page needs Alloc, Fs, CallFaces
    pub fn newest(session: Session, limit: usize = PAGE_UPDATES) -> Page needs Alloc, Fs, CallFaces fails StoreTrouble
    pub fn older(session: Session, cursor: PageCursor, limit: usize = PAGE_UPDATES) -> Page needs Alloc, Fs, CallFaces fails StoreTrouble

## src/session/catalog.dream
The list, index.jsonl. `root` is `Store.root`. Times are ms.

    pub const HOSTS: [str; 5] = ["app", "ask", "acp", "sdk", "child"]
    pub struct Row {
        pub id: String
        pub is_child: bool = false
        pub host: String
        pub workspace: String
        pub origin: Option<String> = None
        pub title: Option<String> = None
        pub language: Option<String> = None
        pub parent: Option<String> = None
        pub created: u64 = 0
        pub updated: u64 = 0
        pub turns: u64 = 0
        pub opened: [u64; 5] = [0; 5]
        pub log: u64 = 0
        pub log_mtime: u64 = 0
    }
    pub struct Cursor {
        pub updated: u64
        pub id: String
    }
    pub struct Listing {
        pub rows: Vec<Row>
        pub next: Option<Cursor>
    }
    pub struct Index {
        pub rows: Map<String, Row>
        pub gone: Set<String>
        pub damaged: bool
        pub bytes: u64
    }
    pub fn put_line(row: Row) -> String needs Alloc
    pub fn gone_line(id: str, time: u64) -> String needs Alloc
    pub fn opened_at(host: str, time: u64) -> [u64; 5]
    pub fn read_index(bytes: [u8]) -> Index needs Alloc
    pub fn append(root: str, line: str) needs Alloc, Fs, Io
    pub fn summary(loaded: Loaded, stamp: (u64, u64), opened: [u64; 5]) -> Row needs Alloc
    pub fn list(root: str, workspace: Option<str>, limit: usize, after: Option<Cursor>) -> Listing needs Alloc, Fs, Io, Clock
    pub fn rebuild(root: str) needs Alloc, Fs, Io, Clock

## src/session/files.dream
The errors (Display gives the text for the user) and small file helpers.

    pub enum StoreTrouble {
        NotFound
        Busy { pid: Option<u32> }
    pub fn failed(e: IoError) -> StoreTrouble needs Alloc
    pub fn corrupt(why: str) -> StoreTrouble needs Alloc
    pub fn refused(why: str) -> StoreTrouble needs Alloc
    pub fn now_ms() -> u64 needs Clock
    pub fn valid_id(id: str) -> bool
    pub fn new_id() -> String needs Alloc, Rand
    pub fn random_hex() -> String needs Alloc, Rand
    pub fn is_plain_file(path: str) -> bool needs Fs
    pub fn is_plain_folder(path: str) -> bool needs Fs
    pub fn make_folder(path: str) needs Alloc, Fs fails IoError
    pub fn write_whole(file: File, position: u64, bytes: [u8]) needs Fs fails IoError
    pub fn create_file(path: str, mode: u32, bytes: [u8]) needs Fs fails IoError
    pub fn load_plain(path: str) -> Vec<u8> needs Alloc, Fs fails StoreTrouble
    pub fn stamp_of(path: str) -> (u64, u64) needs Fs fails IoError
    pub fn pid_in(bytes: [u8]) -> Option<u32>
    pub fn read_pid(path: str) -> Option<u32> needs Alloc, Fs

## src/session/fold.dream
The records and the state that a log folds into. Only `Record` and `Reason` matter to others: child chats use `session.write([Record.Spawned {..}])` and `Record.Finished {..}`.

    pub const MOST_OPEN_INPUTS: usize = 256
    pub const MOST_TURN: u64 = u64.MAX - 1
    pub const SETTING_KEYS: [str; 11] = [
    pub enum Reason {
        Cancel
        Failed
        Closed
        Crash
    }
        Reason: pub fn name(self) -> str
    pub enum Record {
        TurnStarted
        Item { type_: String, data: String, blobs: Vec<String> }
    pub struct FoldTrouble { pub why: str }
    pub struct Child {
        pub id: String
        pub work_id: String
        pub open: bool = true
        pub seq: u64 = 0
        pub outcome: Option<String> = None
        pub spawn_data: Option<String> = None
        pub finish_data: Option<String> = None
    }
    pub struct OpenInput {
        pub id: u64
        pub seq: u64
        pub offset: u64
    }
    pub struct Setting {
        pub key: String
        pub value: String
    }
    pub struct State {
        pub open_turn: Option<u64> = None
        pub cancelling: bool = false
        pub continues: bool = false
        pub last_turn: u64 = 0
        pub committed: u64 = 0
        pub interrupted: u64 = 0
        pub continued: u64 = 0
        pub last_interrupted: Option<(u64, String)> = None
        pub settings: Vec<Setting> = []
        pub children: Vec<Child> = []
        pub compaction_seq: Option<u64> = None
        pub compaction_offset: Option<u64> = None
        pub open_inputs: Vec<OpenInput> = []
        pub inputs_known: bool = true
        pub last_input: u64 = 0
        pub reports_from: Option<(u64, u64)> = None
        pub clean_exit: bool = false
        pub last_seq: u64 = 0
    }
    pub struct Event {
        pub seq: u64
        pub offset: u64
        pub kind: str
        pub body: str
    }
    pub struct Prepared {
        pub kind: String
        pub body: String
        pub version: u64
    }
        State: pub fn setting(self, key: str) -> Option<str> from self
        State: pub fn put_setting(mut self, key: str, value: str) needs Alloc
        State: pub fn listed_turns(self) -> u64
        State: pub fn child(self, id: str) -> Option<usize>
        State: pub fn open_work(self, id: str) -> Option<str> from self
        State: pub fn forget_inputs(mut self)
        State: pub fn apply(mut self, event: Event, fork_seq: u64) needs Alloc fails FoldTrouble
        State: pub fn encode(self) -> String needs Alloc
    pub struct Decoded {
        pub state: State
        pub complete: bool
    }
    pub fn decode(raw: str) -> Decoded needs Alloc fails FoldTrouble
    pub fn prepare(state: State, records: [Record]) -> Vec<Prepared> needs Alloc fails FoldTrouble

lines.dream, log.dream and locks.dream are inside parts: one line with its CRC, reading a log, lock files.

## Records of a model request

`agent.call_log.CallLog` in `Talk.calls` writes them. Before a request: `note_sending` with `RecoveryMark.encoded()` of recovery.dream. When a try fails and waits: `end_call` for the failed call, then `note_waiting`. When it is sent again: `note_resending`. When it is answered: `end_call` with `answered: true`, which also saves the usage and clears the recovery record. After tool calls, `save_step` gets the mark of the next request as `next`, and that record carries the blobs of the results. `open` is a call that was stopped before its result.

`language_of(text, before)` of language.dream gives the language tag of a prompt. `name_after_turn` saves it with the title when the first turn is over, also a stopped one. `Note.sources` and `Turn.toolbox_noted` of replay.dream are read back by `talk.recall`.

`Opening.author` ("child" for a report, "parent" for work of a child) and `Opening.work_id` have a default. A child is created with `Host.Child`; its log has no title.
