# search: src/tools/search/
Owner: search

## Tools
Modules `glob_files`, `grep_files`, `regex_search`, `folder_tree`, `file_outline`, `find_symbol`, `json_query`,
`diff_files`, `git_history` in `tools.search`. Each offers:

    pub fn face() -> ToolFace needs Alloc
    pub fn need(context: ToolContext, arguments: str) -> Need needs Alloc
    pub fn run(context: ToolContext, arguments: str) -> ToolOutput needs Alloc, Fs, Env

`git_history.run` also needs `Proc, Io`. `need` of glob_files and grep_files also needs `Fs`.

All nine only read. glob_files and grep_files may leave the workspace, so their `need` is ReadFile with the real path
of the search root (Nothing when the arguments or the path are bad; then `run` gives the refusal). The other seven stay
inside the workspace and their `need` is Nothing. glob_files and grep_files repair slightly wrong arguments
themselves; toolbox tools do not.
Give each call its own Arena as Alloc: a search of a big folder makes many small strings.

## Shared
`tools.search.listing`

    pub fn list_files(root: str, home: str, options: ListOptions = ListOptions {}) -> Listing needs Alloc, Fs, Env

Files below a folder with git ignore rules, relative and sorted. `listing.notes()` says what was left out.

`tools.search.safe_git`

    pub fn prepare(folder: str, home: str, limit: Duration) -> ReadyGit needs Alloc, Fs, Io, Proc, Env fails GitRefusal
    git.read(words: [str], limit: Duration, most: usize) -> Vec<u8> needs Alloc, Fs, Io, Proc, Env fails GitFailure

Runs git for reading only, with the filters, hooks, pager and transports of the repository turned off.
The caller gives the subcommand and its own safety words, such as `log --no-ext-diff --no-textconv`.

`tools.search.pattern`: the linear-time regex engine. `compile(pattern)`, then `Matcher {}` `.matches(regex, text)`.
`tools.search.lines.compare(a, b)`: the shortest line diff.
`tools.search.json_document`: JSON with places of errors and the first name order kept.
