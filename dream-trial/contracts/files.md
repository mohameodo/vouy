# files: src/tools/files/ and src/text/diff.dream
Owner: files

## Tools
Each of `tools.files.read_file`, `write_file`, `edit_file` offers:

    pub fn face() -> ToolFace needs Alloc
    pub fn tidied(arguments: str) -> String needs Alloc
    pub fn preflight(context: ToolContext, arguments: str) -> Option<ToolOutput> needs Alloc, Fs
    pub fn need(context: ToolContext, arguments: str) -> Need needs Alloc, Fs
    pub fn run(context: ToolContext, arguments: str) -> ToolOutput needs Alloc, Fs        (write_file and edit_file also need Rand)

Order for one call:
1. `tidied` gives the arguments with small slips of the model mended (`file_path`, `"2"` for 2, a wrapper object). Good arguments come back
   unchanged. Show this as rawInput. The other functions do the same by themselves, so this step is only for show.
2. `preflight` gives Some(failure) when the call can only fail (missing file, text not found, path outside). Answer with it and ask nobody.
   It writes nothing. A core that skips it stays correct, but the user is then asked about calls that fail anyway.
3. `need` gives ReadFile or WriteFile with the absolute path, links resolved. Nothing only for arguments that `run` refuses.
4. For write_file and edit_file: `stamp(context, arguments) -> Option<String> needs Alloc, Fs` before the question. It names the file, its bytes and the new bytes.
5. `run`, with `context.approved_path = Some(path of the need)` and `context.approved_stamp` = the stamp. A call that now leads to another file,
   or a file that changed while the user was asked, is refused. Without a stamp `run` works on the file as it is then.

`run` reads the file, makes the new text, checks again that the file and its folders are the same, and puts the new file in place with a rename.
`changes` holds one FileChange, `locations` the file (a line only for read_file with start_line), `pictures` the picture.
FileChange text is for show only: bytes that are not UTF-8 are replaced in it. Never write it back to a file.
The real engine sends no `locations` for these tools over ACP.
A picture is given also for a model that cannot see pictures. The loop then puts the real engine's note before the text.
Long results are not shortened here. The loop makes the preview with a handle.

## Card and short words: tools.files.card
- `card(change: FileChange, shown: str, is_edit: bool) -> String` the `committed_file_presentation` JSON of the chat's log. `shown` is the path in the workspace. `is_edit` is true for edit_file; write_file is always "added", also over an old file.
- `short_failure(text: str) -> Option<String>` a failed edit in a few words, such as "text not found".

## Mending arguments of any tool: tools.files.repair
- `contract_of(schema: str) -> Option<Contract>` reads the JSON schema of a ToolFace.
- `repair(contract, arguments: str, accepts: fn(Tree) -> bool, items: Option<(String, Contract)> = None) -> Option<Tree>` None means: use the arguments as they are.
  `accepts` says if your tool takes the call. `fits(contract, tree)` is a plain check against the schema. Do not use it for MCP and host tools.

## Diff: text.diff
- `compare(old, new) -> Vec<DiffLine>` all lines, with line numbers from 1.
- `preview(old: Option<str>, new) -> Preview` at most 6 rows for a card, with counts.
- `unified(old, new, context = 2) -> String` text for a terminal.
- `visible(text, most) -> (String, bool)` control and hidden characters as text; true when it was cut.
