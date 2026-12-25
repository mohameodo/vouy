import os
import subprocess

from lib import equal, scenario

from ._bench import Row, inner, place, table

CODE = "import os\nLIMIT = 3\ndef helper(a):\n    return a\n\nclass Shop:\n    def buy(self):\n        return helper(LIMIT)\n"
FILES = {
    "m.py": CODE,
    "n.rs": "pub fn go() {}\nstruct A;\nenum B { X }\nimpl A { fn z(&self) {} }\n",
    "t.ts": "export interface Shape { a: number }\nexport function area(s: Shape) {\n  return 1\n}\nexport const twice = (n: number) => n * 2\nclass Box extends Object {\n  open() {}\n}\n",
    "g.go": "package main\n\ntype T struct {}\n\nfunc (t T) Go() {}\nfunc main() {}\n",
    "d.md": "# Top\ntext\n## Sub\n```\n# not a heading\n```\n",
    "p.json": '{"scripts":{"build":"make"},"items":[{"name":"n0"},null,true],"key.dots":"k","n":1.50}',
    "c.json": '{\n  // note\n  "a": [1, 2,],\n}\n',
    "bad.json": '{"a":',
    "old.txt": "a\nb\nc\n",
    "new.txt": "a\nB\nc\n",
    "empty.txt": "",
    "binary.dat": bytes(range(256)),
    "z/q/r.txt": "1",
}


def commit(world, message, day, first=False):
    settings = {"PATH": os.environ["PATH"], "HOME": str(world.home), "GIT_CONFIG_NOSYSTEM": "1", "GIT_AUTHOR_DATE": f"2024-01-0{day}T03:04:05Z", "GIT_COMMITTER_DATE": f"2024-01-0{day}T03:04:05Z"}
    run = lambda *words: subprocess.run(["git", "-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", *words], cwd=world.workspace, env=settings, check=True, capture_output=True)
    if first:
        run("init", "-q", "-b", "main")
    run("add", ".")
    run("commit", "-qm", message)


@scenario("tools", timeout=30)
def toolbox_opens_tools(world):
    table(world, [
        Row("toolbox", {"open": "install_skill"}, '{"type":"function","name":"install_skill","description":"Install a skill into vouy\'s skill storage when the user asks. Pass the source as given; vouy checks it.","inputSchema":{"type":"object","properties":{"source":{"type":"string","description":"GitHub repo, local path, skills.vo.uy URL, owner/repo@skill, or an `npx skills add` command."},"skill":{"type":"string","description":"Which skill to install from a source that has several."}},"required":["source"]}}\nRun it with toolbox run: "install_skill" and arguments matching this schema.'),
        Row("toolbox", {"open": "file_outline"}, '{"type":"function","name":"file_outline","description":"List the functions, types, and headings of one workspace file with their line numbers, to find what to read in a large file. Heuristic, by file extension.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"A file in the workspace."}},"additionalProperties":false,"required":["path"]}}\nRun it with toolbox run: "file_outline" and arguments matching this schema.'),
        Row("toolbox", {"open": "regex_search"}, '{"type":"function","name":"regex_search","description":"Search workspace file contents with a regular expression, when literal text is not enough. Linear-time engine: no backreferences, lookaround, \\\\b, or {n} bounds.","inputSchema":{"type":"object","properties":{"pattern":{"type":"string","description":"Such as fn \\\\w+Alloc\\\\( or TODO|FIXME. Matched against each line."},"path":{"type":"string","description":"File or folder in the workspace. Defaults to the workspace."},"include":{"type":"string","description":"Only search files matching this glob, such as *.ts."},"case_insensitive":{"type":"boolean"},"mode":{"type":"string","enum":["matches","files_with_matches","count"]},"head_limit":{"type":"integer","description":"Maximum results."},"offset":{"type":"integer","description":"Results to skip, for paging."}},"additionalProperties":false,"required":["pattern"]}}\nRun it with toolbox run: "regex_search" and arguments matching this schema.'),
        Row("toolbox", {"open": "json_query"}, '{"type":"function","name":"json_query","description":"Read one value from a JSON file by path, such as scripts.build or items[0].name, or check that a file is valid JSON. Comments and trailing commas are accepted.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"A JSON file in the workspace."},"query":{"type":"string","description":"Such as compilerOptions.paths, items[0].name, or [\\"key.with.dots\\"]. Empty for the whole file."}},"additionalProperties":false,"required":["path"]}}\nRun it with toolbox run: "json_query" and arguments matching this schema.'),
        Row("toolbox", {"open": "diff_files"}, '{"type":"function","name":"diff_files","description":"Show a unified diff between two workspace files, or between a file and given text.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"A file in the workspace."},"other_path":{"type":"string","description":"A second workspace file to compare with."},"text":{"type":"string","description":"Content to compare the file with, instead of other_path."},"context_lines":{"type":"integer","description":"Unchanged lines around each change, 0 to 20. Defaults to 3."}},"additionalProperties":false,"required":["path"]}}\nRun it with toolbox run: "diff_files" and arguments matching this schema.'),
        Row("toolbox", {"open": "find_symbol"}, '{"type":"function","name":"find_symbol","description":"Find where a function, type, or constant is defined and every line that uses its name as a whole word. Heuristic, by file extension.","inputSchema":{"type":"object","properties":{"name":{"type":"string","description":"One identifier, such as parseConfig."},"path":{"type":"string","description":"File or folder in the workspace. Defaults to the workspace."}},"additionalProperties":false,"required":["name"]}}\nRun it with toolbox run: "find_symbol" and arguments matching this schema.'),
        Row("toolbox", {"open": "git_history"}, '{"type":"function","name":"git_history","description":"Show the commits that touched a file or folder, or who last changed given lines (blame).","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"File or folder in the workspace. Defaults to the workspace."},"start_line":{"type":"integer","description":"Blame a file from this line instead of listing commits."},"limit":{"type":"integer","description":"Commits (default 20), or lines to blame (default 40)."}},"additionalProperties":false}}\nRun it with toolbox run: "git_history" and arguments matching this schema.'),
        Row("toolbox", {"open": "folder_tree"}, '{"type":"function","name":"folder_tree","description":"Show a project\'s folders as a tree with file counts, to learn its layout in one call.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"Folder in the workspace. Defaults to the workspace."},"depth":{"type":"integer","description":"Folder levels to list, 1 to 8. Defaults to 2."}},"additionalProperties":false}}\nRun it with toolbox run: "folder_tree" and arguments matching this schema.'),
        Row("toolbox", {"open": "file_outline", "kind": "tool"}, '{"type":"function","name":"file_outline","description":"List the functions, types, and headings of one workspace file with their line numbers, to find what to read in a large file. Heuristic, by file extension.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"A file in the workspace."}},"additionalProperties":false,"required":["path"]}}\nRun it with toolbox run: "file_outline" and arguments matching this schema.'),
    ])


@scenario("tools", timeout=30)
def toolbox_lists_its_tools_to_the_model(world):
    table(world, [Row("toolbox", {"open": "nope"}, "Nothing named nope is in the toolbox menu. Use toolbox search to find it.", True)])
    systems = [m["content"] for m in world.provider.requests[0].messages if m["role"] == "system"]
    menu = next((text for text in systems if "<toolbox>" in text), "")
    equal(menu, """Skills, MCP servers, and tools you can use through the toolbox tool are listed below; they are not in your tool list.
With toolbox, open a name to read a skill or see a tool's arguments, search for what you need, or run a tool. To use an MCP server, search it with its name as server, then run what you find.
Use named skills and clearly matching skills before substantive work, and read a selected skill completely, including its required references. A listed server is not a reason to use MCP.
<toolbox>
Tools
- install_skill: Install a skill into vouy's skill storage when the user asks.
- file_outline: List the functions, types, and headings of one workspace file with their line numbers, to find what…
- regex_search: Search workspace file contents with a regular expression, when literal text is not enough.
- json_query: Read one value from a JSON file by path, such as scripts.build or items[0].name, or check that a…
- diff_files: Show a unified diff between two workspace files, or between a file and given text.
- find_symbol: Find where a function, type, or constant is defined and every line that uses its name as a whole…
- git_history: Show the commits that touched a file or folder, or who last changed given lines (blame).
- folder_tree: Show a project's folders as a tree with file counts, to learn its layout in one call.
</toolbox>
""", "the toolbox menu")


@scenario("tools", timeout=30)
def toolbox_searches(world):
    table(world, [
        Row("toolbox", {"search": "json"}, '{"skills":[],"mcp_tools":[],"counts":{"skills":0,"mcp_tools":0,"tools":1},"total_matches":{"skills":0,"mcp_tools":0,"tools":1},"mcp_state":"unavailable","tools":[{"name":"json_query","description":"Read one value from a JSON file by path, such as scripts.build or items[0].name, or check that a","arguments":{"type":"object","properties":{"path":{"type":"string","description":"A JSON file in the workspace."},"query":{"type":"string","description":"Such as compilerOptions.paths, items[0].name, or [\\"key.with.dots\\"]. Empty for the whole file."}},"additionalProperties":false,"required":["path"]}}]}'),
        Row("toolbox", {"search": "zzzzqq"}, '{"skills":[],"mcp_tools":[],"counts":{"skills":0,"mcp_tools":0},"total_matches":{"skills":0,"mcp_tools":0},"mcp_state":"unavailable"}'),
        Row("toolbox", {"search": "find", "limit": 1}, '{"skills":[],"mcp_tools":[],"counts":{"skills":0,"mcp_tools":0,"tools":2},"total_matches":{"skills":0,"mcp_tools":0,"tools":2},"mcp_state":"unavailable","tools":[{"name":"find_symbol","description":"Find where a function, type, or constant is defined and every line that uses its name as a whole","arguments":{"type":"object","properties":{"name":{"type":"string","description":"One identifier, such as parseConfig."},"path":{"type":"string","description":"File or folder in the workspace. Defaults to the workspace."}},"additionalProperties":false,"required":["name"]}},{"name":"file_outline","description":"List the functions, types, and headings of one workspace file with their line numbers, to find what","arguments":{"type":"object","properties":{"path":{"type":"string","description":"A file in the workspace."}},"additionalProperties":false,"required":["path"]}}]}'),
        Row("toolbox", {"search": "x", "server": "nope"}, '{"skills":[],"mcp_tools":[],"counts":{"skills":0,"mcp_tools":0},"total_matches":{"skills":0,"mcp_tools":0},"mcp_state":"unavailable"}'),
    ])


@scenario("tools", timeout=30)
def toolbox_refuses_bad_input(world):
    place(world, FILES)
    table(world, [
        Row("toolbox", {}, "toolbox needs one of open, run, or search", True),
        Row("toolbox", {"open": "file_outline", "run": "x"}, "toolbox takes exactly one of open, run, or search", True),
        Row("toolbox", {"run": "nope"}, "No tool named nope is in the toolbox. Use toolbox search to find it.", True),
        Row("toolbox", {"search": "a", "limit": 50}, "toolbox limit must be a whole number from 1 to 20", True),
        Row("toolbox", {"open": "file_outline", "kind": "skill"}, 'Nothing named file_outline is in the toolbox menu. Use toolbox search to find it.', True),
        Row("toolbox", {"run": "json_query", "arguments": "text"}, 'toolbox arguments must be an object', True),
        Row("toolbox", {"open": 5}, 'toolbox open, run, and search take a string', True),
        Row("toolbox", {"run": "toolbox", "arguments": {}}, "toolbox can't run toolbox.", True),
    ])


@scenario("tools", timeout=30)
def toolbox_runs_listed_tools_too(world):
    place(world, FILES)
    table(world, [
        Row("toolbox", inner("read_file", {"path": "old.txt"}), "<path>old.txt</path>\n<content>\n1\ta\n2\tb\n3\tc\n</content>"),
        Row("file_outline", {"path": "d.md"}, '[outline] d.md (markdown, 6 lines, 2 symbols)\n     1: # Top\n     3: ## Sub\n'),
    ])


@scenario("tools", timeout=30)
def file_outline(world):
    place(world, FILES)
    table(world, [
        Row("toolbox", inner("file_outline", {"path": "m.py"}), '[outline] m.py (python, 8 lines, 3 symbols)\n     3: def helper(a):\n     6: class Shop:\n     7:   def buy(self):\n'),
        Row("toolbox", inner("file_outline", {"path": "n.rs"}), '[outline] n.rs (rust, 4 lines, 4 symbols)\n     1: pub fn go() {}\n     2: struct A;\n     3: enum B { X }\n     4: impl A { fn z(&self) {} }\n'),
        Row("toolbox", inner("file_outline", {"path": "t.ts"}), '[outline] t.ts (js/ts, 8 lines, 4 symbols)\n     1: export interface Shape { a: number }\n     2: export function area(s: Shape)\n     5: export const twice = (n: number) => n * 2\n     6: class Box extends Object\n'),
        Row("toolbox", inner("file_outline", {"path": "g.go"}), '[outline] g.go (go, 6 lines, 3 symbols)\n     3: type T struct {}\n     5: func (t T) Go() {}\n     6: func main() {}\n'),
        Row("toolbox", inner("file_outline", {"path": "d.md"}), '[outline] d.md (markdown, 6 lines, 2 symbols)\n     1: # Top\n     3: ## Sub\n'),
        Row("toolbox", inner("file_outline", {"path": "p.json"}), '[outline] p.json (generic, 1 lines, 0 symbols)\nNo functions, types, or headings found. Use read_file to read it.\n'),
        Row("toolbox", inner("file_outline", {"path": "empty.txt"}), '[outline] empty.txt (generic, 0 lines, 0 symbols)\nNo functions, types, or headings found. Use read_file to read it.\n'),
        Row("toolbox", inner("file_outline", {"path": "binary.dat"}), 'file_outline: binary.dat is not UTF-8 text.', True),
        Row("toolbox", inner("file_outline", {"path": "none.py"}), 'Path not found: none.py', True),
        Row("toolbox", inner("file_outline", {"path": "z"}), 'file_outline: z is a folder, not a file.', True),
        Row("toolbox", inner("file_outline", {}), 'file_outline requires string field "path"', True),
        Row("toolbox", inner("file_outline", {"path": "../home/.vouy/settings.json"}), 'Path is outside the workspace: ../home/.vouy/settings.json', True),
    ])


@scenario("tools", timeout=30)
def regex_search(world):
    place(world, FILES)
    table(world, [
        Row("toolbox", inner("regex_search", {"pattern": "def \\w+"}), '[regex] 2 matches for def \\w+\n - m.py:3: def helper(a):\n - m.py:7:     def buy(self):\n... skipped 1 binary or non-UTF-8 file\n'),
        Row("toolbox", inner("regex_search", {"pattern": "^(class|struct) [A-Z]\\w*", "mode": "files_with_matches"}), '[regex] 3 files match ^(class|struct) [A-Z]\\w*\n - m.py\n - n.rs\n - t.ts\n... skipped 1 binary or non-UTF-8 file\n'),
        Row("toolbox", inner("regex_search", {"pattern": "HELPER", "case_insensitive": True, "mode": "count"}), '[regex] 2 matches in 1 files for HELPER (12 files searched)\n... skipped 1 binary or non-UTF-8 file\n'),
        Row("toolbox", inner("regex_search", {"pattern": "return|func", "head_limit": 1, "offset": 1}), '[regex] 6 matches for return|func (showing 2-2)\n - g.go:6: func main() {}\n... more matches available; use offset 2 to continue\n... skipped 1 binary or non-UTF-8 file\n'),
        Row("toolbox", inner("regex_search", {"pattern": "a$", "include": "*.txt"}), '[regex] 2 matches for a$\n - new.txt:1: a\n - old.txt:1: a\n'),
        Row("toolbox", inner("regex_search", {"pattern": "zzz9"}), '[regex] no matches for zzz9 (12 files searched)\n... skipped 1 binary or non-UTF-8 file\n'),
        Row("toolbox", inner("regex_search", {"pattern": "("}), 'regex_search field "pattern" is not a supported regex at byte 0 ("("). This ( is never closed; close it or escape it as \\(. Supported: literals, . ^ $ ( ) (?:) | * + ? and lazy forms, [...] classes, \\d \\w \\s \\D \\W \\S.', True),
        Row("toolbox", inner("regex_search", {"pattern": "a{2}"}), 'regex_search field "pattern" is not a supported regex at byte 1 ("{2}"). {n} bounds are not supported; repeat the atom, such as [0-9][0-9] for [0-9]{2}. Supported: literals, . ^ $ ( ) (?:) | * + ? and lazy forms, [...] classes, \\d \\w \\s \\D \\W \\S.', True),
        Row("toolbox", inner("regex_search", {"pattern": "[a"}), 'regex_search field "pattern" is not a supported regex at byte 0 ("["). This [ is never closed; close it or escape it as \\[. Supported: literals, . ^ $ ( ) (?:) | * + ? and lazy forms, [...] classes, \\d \\w \\s \\D \\W \\S.', True),
        Row("toolbox", inner("regex_search", {"pattern": "\\bx"}), 'regex_search field "pattern" is not a supported regex at byte 0 ("\\b"). \\b is not supported; use a class such as [^A-Za-z0-9_] or drop it. Supported: literals, . ^ $ ( ) (?:) | * + ? and lazy forms, [...] classes, \\d \\w \\s \\D \\W \\S.', True),
        Row("toolbox", inner("regex_search", {"pattern": "*a"}), 'regex_search field "pattern" is not a supported regex at byte 0 ("*"). There is nothing before this to repeat; escape it with a backslash to match it literally. Supported: literals, . ^ $ ( ) (?:) | * + ? and lazy forms, [...] classes, \\d \\w \\s \\D \\W \\S.', True),
        Row("toolbox", inner("regex_search", {"pattern": ""}), 'regex_search field "pattern" must not be empty', True),
        Row("toolbox", inner("regex_search", {}), 'regex_search requires string field "pattern"', True),
        Row("toolbox", inner("regex_search", {"pattern": "a", "path": "nope"}), 'Path not found: nope', True),
    ])


@scenario("tools", timeout=30)
def json_query(world):
    place(world, FILES)
    table(world, [
        Row("toolbox", inner("json_query", {"path": "p.json", "query": "scripts.build"}), '[json] p.json $.scripts.build = a string\n"make"\n'),
        Row("toolbox", inner("json_query", {"path": "p.json", "query": "items[0].name"}), '[json] p.json $.items[0].name = a string\n"n0"\n'),
        Row("toolbox", inner("json_query", {"path": "p.json", "query": '["key.dots"]'}), '[json] p.json $["key.dots"] = a string\n"k"\n'),
        Row("toolbox", inner("json_query", {"path": "p.json", "query": "items[1]"}), '[json] p.json $.items[1] = null\nnull\n'),
        Row("toolbox", inner("json_query", {"path": "p.json", "query": "items[2]"}), '[json] p.json $.items[2] = a boolean\ntrue\n'),
        Row("toolbox", inner("json_query", {"path": "p.json", "query": "n"}), '[json] p.json $.n = a number\n1.5\n'),
        Row("toolbox", inner("json_query", {"path": "p.json"}), '[json] p.json $ = an object with 4 keys\n{\n  "scripts": {\n    "build": "make"\n  },\n  "items": [\n    {\n      "name": "n0"\n    },\n    null,\n    true\n  ],\n  "key.dots": "k",\n  "n": 1.5\n}\n'),
        Row("toolbox", inner("json_query", {"path": "c.json"}), '[json] c.json $ = an object with 1 keys (read as JSON with comments)\n{\n  "a": [\n    1,\n    2\n  ]\n}\n'),
        Row("toolbox", inner("json_query", {"path": "p.json", "query": "items[4]"}), 'json_query: $.items has 3 items, so it has no item [4].', True),
        Row("toolbox", inner("json_query", {"path": "p.json", "query": "scripts.nope"}), 'json_query: $.scripts has no key nope. Its keys: build', True),
        Row("toolbox", inner("json_query", {"path": "p.json", "query": "n.x"}), 'json_query: $.n is a number, not an object, so it has no key x.', True),
        Row("toolbox", inner("json_query", {"path": "p.json", "query": "items["}), 'json_query field "query" must be a path such as a.b[0].c, ["key.with.dots"], or empty for the whole file', True),
        Row("toolbox", inner("json_query", {"path": "bad.json"}), 'json_query: bad.json is not valid JSON: the file ends early at line 1, column 6.', True),
        Row("toolbox", inner("json_query", {"path": "none.json"}), 'Path not found: none.json', True),
        Row("toolbox", inner("json_query", {}), 'json_query requires string field "path"', True),
    ])


@scenario("tools", timeout=30)
def diff_files(world):
    place(world, FILES)
    table(world, [
        Row("toolbox", inner("diff_files", {"path": "old.txt", "other_path": "new.txt"}), '[diff] old.txt -> new.txt: 1 hunk, +1 -1 lines\n--- old.txt\n+++ new.txt\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n'),
        Row("toolbox", inner("diff_files", {"path": "old.txt", "text": "a\nb\nc\nd"}), '[diff] old.txt -> (given text): 1 hunk, +1 -0 lines\n--- old.txt\n+++ (given text)\n@@ -1,3 +1,4 @@\n a\n b\n c\n+d\n'),
        Row("toolbox", inner("diff_files", {"path": "m.py", "text": CODE.replace("LIMIT = 3", "LIMIT = 4"), "context_lines": 0}), '[diff] m.py -> (given text): 1 hunk, +1 -1 lines\n--- m.py\n+++ (given text)\n@@ -2,1 +2,1 @@\n-LIMIT = 3\n+LIMIT = 4\n'),
        Row("toolbox", inner("diff_files", {"path": "old.txt", "other_path": "old.txt"}), '[diff] old.txt and old.txt are identical\n'),
        Row("toolbox", inner("diff_files", {"path": "old.txt"}), 'diff_files needs exactly one of other_path (a second file) or text (content to compare the file with)', True),
        Row("toolbox", inner("diff_files", {"path": "old.txt", "other_path": "new.txt", "text": "x"}), 'diff_files needs exactly one of other_path (a second file) or text (content to compare the file with)', True),
        Row("toolbox", inner("diff_files", {"path": "old.txt", "other_path": "none.txt"}), 'diff_files: no file or folder at none.txt. Check the path with glob_files.', True),
        Row("toolbox", inner("diff_files", {"path": "old.txt", "other_path": "binary.dat"}), 'diff_files: binary.dat is not UTF-8 text.', True),
        Row("toolbox", inner("diff_files", {"path": "old.txt", "other_path": "new.txt", "context_lines": 50}), 'diff_files field "context_lines" must be from 0 to 20', True),
        Row("toolbox", inner("diff_files", {}), 'diff_files requires string field "path"', True),
    ])


@scenario("tools", timeout=30)
def find_symbol(world):
    place(world, FILES)
    table(world, [
        Row("toolbox", inner("find_symbol", {"name": "helper"}), '[symbol] helper: 1 definition, 1 other line in 1 file (12 searched)\ndefinitions:\n - m.py:3: def helper(a):\nreferences:\n - m.py:8: return helper(LIMIT)\n... skipped 1 large, binary or unreadable file\n'),
        Row("toolbox", inner("find_symbol", {"name": "Shape", "path": "t.ts"}), '[symbol] Shape: 1 definition, 1 other line in 1 file (1 searched)\ndefinitions:\n - t.ts:1: export interface Shape { a: number }\nreferences:\n - t.ts:2: export function area(s: Shape) {\n'),
        Row("toolbox", inner("find_symbol", {"name": "zz"}), '[symbol] zz: 0 definitions, 0 other lines in 0 files (12 searched)\n... skipped 1 large, binary or unreadable file\n'),
        Row("toolbox", inner("find_symbol", {"name": "two words"}), 'find_symbol field "name" must be one identifier, such as parseConfig. Use grep_files or regex_search for other text.', True),
        Row("toolbox", inner("find_symbol", {"name": "helper", "path": "nope"}), 'Path not found: nope', True),
        Row("toolbox", inner("find_symbol", {}), 'find_symbol requires string field "name"', True),
    ])


@scenario("tools", timeout=30)
def git_history(world):
    place(world, FILES)
    commit(world, "first one", 2, first=True)
    (world.workspace / "old.txt").write_text("a\nb2\nc\n")
    commit(world, "second one", 3)
    table(world, [
        Row("toolbox", inner("git_history", {"path": "old.txt"}), '[git] commits to old.txt\nd5a4d02 2024-01-03 T: second one\naacd89e 2024-01-02 T: first one\n'),
        Row("toolbox", inner("git_history", {}), '[git] commits to .\nd5a4d02 2024-01-03 T: second one\naacd89e 2024-01-02 T: first one\n'),
        Row("toolbox", inner("git_history", {"limit": 1}), '[git] commits to .\nd5a4d02 2024-01-03 T: second one\n'),
        Row("toolbox", inner("git_history", {"path": "old.txt", "start_line": 1}), '[git] blame of old.txt\n^aacd89e (T 2024-01-02 1) a\nd5a4d02b (T 2024-01-03 2) b2\n^aacd89e (T 2024-01-02 3) c\n'),
        Row("toolbox", inner("git_history", {"path": "old.txt", "start_line": 2, "limit": 1}), '[git] blame of old.txt\nd5a4d02b (T 2024-01-03 2) b2\n'),
        Row("toolbox", inner("git_history", {"path": "old.txt", "start_line": 90}), 'git_history: git cannot blame old.txt. It may not be committed yet, or start_line may be past its end.', True),
        Row("toolbox", inner("git_history", {"path": "none"}), 'Path not found: none', True),
    ])


@scenario("tools", timeout=30)
def git_history_needs_a_repository(world):
    place(world, {"a.txt": "one\n"})
    table(world, [Row("toolbox", inner("git_history", {"path": "a.txt"}), 'git_history: a.txt is not in a git repository.', True)])


@scenario("tools", timeout=30)
def folder_tree(world):
    place(world, {**FILES, "node_modules/p/i.js": "1", ".hidden/x": "1"})
    table(world, [
        Row("toolbox", inner("folder_tree"), '[tree] . (13 files, depth 2)\nz/ (1)\n  q/ (1)\nbad.json\nbinary.dat\nc.json\nd.md\nempty.txt\ng.go\nm.py\nn.rs\nnew.txt\nold.txt\np.json\nt.ts\n... skipped 1 entry named node_modules outside a git repository; pass path to search one\n'),
        Row("toolbox", inner("folder_tree", {"path": "z"}), '[tree] z (1 files, depth 2)\nq/ (1)\n  r.txt\n'),
        Row("toolbox", inner("folder_tree", {"depth": 1}), '[tree] . (13 files, depth 1)\nz/ (1)\nbad.json\nbinary.dat\nc.json\nd.md\nempty.txt\ng.go\nm.py\nn.rs\nnew.txt\nold.txt\np.json\nt.ts\n... skipped 1 entry named node_modules outside a git repository; pass path to search one\n'),
        Row("toolbox", inner("folder_tree", {"depth": 9}), '[tree] . (13 files, depth 8)\nz/ (1)\n  q/ (1)\n    r.txt\nbad.json\nbinary.dat\nc.json\nd.md\nempty.txt\ng.go\nm.py\nn.rs\nnew.txt\nold.txt\np.json\nt.ts\n... skipped 1 entry named node_modules outside a git repository; pass path to search one\n'),
        Row("toolbox", inner("folder_tree", {"path": "none"}), 'Path not found: none', True),
        Row("toolbox", inner("folder_tree", {"path": "m.py"}), 'folder_tree: m.py is not a folder.', True),
    ])
