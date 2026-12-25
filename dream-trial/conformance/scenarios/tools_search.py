from lib import scenario

from ._bench import Row, place, table

FILES = {
    "a.txt": "One\ntwo\nthree\ntwo again\n",
    "src/x.py": "import os\ndef f():\n  return 1\n",
    "src/y.py": "def g():\n  return two\n",
    "docs/n.md": "# Two\n",
    ".hidden/z.txt": "two hidden\n",
    "binary.dat": b"\0two\0" + bytes(range(256)),
}
MANY = {f"m/f{n:04}.txt": "needle\n" for n in range(400)}


@scenario("tools", timeout=30)
def glob_files_finds(world):
    place(world, {**FILES, **MANY})
    first = "\n".join(f" - m/f{n:04}.txt" for n in range(100))
    table(world, [
        Row("glob_files", {"pattern": "**/*.py"}, "[glob] 2 matches for **/*.py\n - src/x.py\n - src/y.py\n"),
        Row("glob_files", {"pattern": "*.py"}, "[glob] 2 matches for *.py\n - src/x.py\n - src/y.py\n"),
        Row("glob_files", {"pattern": "**/*.py", "mode": "count"}, "[glob] count 2 matches for **/*.py\n"),
        Row("glob_files", {"pattern": "*.txt", "mode": "count"}, '[glob] count 401 matches for *.txt\n'),
        Row("glob_files", {"pattern": "*.py", "path": "src"}, "[glob] 2 matches for *.py\n - src/x.py\n - src/y.py\n"),
        Row("glob_files", {"pattern": "*.{md,py}"}, '[glob] no matches for *.{md,py}\n'),
        Row("glob_files", {"pattern": "src/?.py"}, "[glob] 2 matches for src/?.py\n - src/x.py\n - src/y.py\n"),
        Row("glob_files", {"pattern": "[xz].py"}, '[glob] no matches for [xz].py\n'),
        Row("glob_files", {"pattern": "*.zzz"}, "[glob] no matches for *.zzz\n"),
        Row("glob_files", {"pattern": "**/z.txt"}, "[glob] no matches for **/z.txt\n"),
        Row("glob_files", {"pattern": "m/*.txt"}, "[glob] 100 matches for m/*.txt\n" + first + "\n... truncated to first 100 matches\n"),
    ])


@scenario("tools", timeout=30)
def glob_files_refuses_bad_input(world):
    place(world, FILES)
    table(world, [
        Row("glob_files", {}, 'glob_files requires string field "pattern"', True),
        Row("glob_files", {"pattern": 3}, 'glob_files field "pattern" must be a string', True),
        Row("glob_files", {"pattern": "*", "path": "nope"}, "Path not found: nope", True),
        Row("glob_files", {"pattern": "*", "mode": "zz"}, 'glob_files field "mode" must be one of matches, count', True),
        Row("glob_files", {"pattern": ""}, "[glob] no matches for \n"),
        Row("glob_files", {"pattern": "*", "path": "a.txt"}, '[glob] 1 matches for *\n - a.txt\n', False),
    ])


@scenario("tools", timeout=30)
def grep_files_finds(world):
    place(world, FILES)
    table(world, [
        Row("grep_files", {"pattern": "two"}, "[grep] 3 matches for two\n - a.txt:2: two\n - a.txt:4: two again\n - src/y.py:2:   return two\n"),
        Row("grep_files", {"pattern": "two", "case_insensitive": True, "mode": "files_with_matches"}, "[grep] 3 files with matches for two\n - a.txt\n - docs/n.md\n - src/y.py\n"),
        Row("grep_files", {"pattern": "two", "mode": "count"}, "[grep] count 3 matching lines in 2 files for two\n"),
        Row("grep_files", {"pattern": "two", "path": "a.txt", "context_lines": 1}, "[grep] 2 matches for two\n   a.txt:1- One\n - a.txt:2: two\n   a.txt:3- three\n   a.txt:3- three\n - a.txt:4: two again\n"),
        Row("grep_files", {"pattern": "two", "include": "*.py"}, "[grep] 1 matches for two\n - src/y.py:2:   return two\n"),
        Row("grep_files", {"pattern": "def.*"}, "[grep] no matches for def.*\n"),
        Row("grep_files", {"pattern": "absent-zz"}, "[grep] no matches for absent-zz\n"),
        Row("grep_files", {"pattern": "hidden", "path": ".hidden"}, '[grep] 1 matches for hidden\n - .hidden/z.txt:1: two hidden\n'),
    ])


@scenario("tools", timeout=30)
def grep_files_pages(world):
    place(world, MANY)
    hundred = "".join(f" - m/f{n:04}.txt:1: needle\n" for n in range(100))
    table(world, [
        Row("grep_files", {"pattern": "needle", "head_limit": 2}, "[grep] 2 matches for needle (showing 1-2 of 400)\n - m/f0000.txt:1: needle\n - m/f0001.txt:1: needle\n... more matches available; use offset 2 to continue\n"),
        Row("grep_files", {"pattern": "needle", "head_limit": 2, "offset": 2}, "[grep] 2 matches for needle (showing 3-4 of 400)\n - m/f0002.txt:1: needle\n - m/f0003.txt:1: needle\n... more matches available; use offset 4 to continue\n"),
        Row("grep_files", {"pattern": "needle", "offset": 399}, '[grep] 1 matches for needle (showing 400-400 of 400)\n - m/f0399.txt:1: needle\n'),
        Row("grep_files", {"pattern": "needle", "offset": 1000}, '[grep] no matches for needle at offset 1000 (400 total matches)\n'),
        Row("grep_files", {"pattern": "needle"}, "[grep] 100 matches for needle (showing 1-100 of 400)\n" + hundred + "... more matches available; use offset 100 to continue\n"),
        Row("grep_files", {"pattern": "needle", "mode": "files_with_matches", "head_limit": 1}, '[grep] 1 files with matches for needle (showing 1-1 of 400)\n - m/f0000.txt\n... more files available; use offset 1 to continue\n'),
    ])


@scenario("tools", timeout=30)
def grep_files_refuses_bad_input(world):
    place(world, FILES)
    table(world, [
        Row("grep_files", {}, 'grep_files requires string field "pattern"', True),
        Row("grep_files", {"pattern": "x", "path": "nope"}, "Path not found: nope", True),
        Row("grep_files", {"pattern": "x", "mode": "q"}, 'grep_files field "mode" must be one of matches, files_with_matches, count', True),
        Row("grep_files", {"pattern": "x", "head_limit": -1}, 'grep_files field "head_limit" must be a positive integer', True),
        Row("grep_files", {"pattern": "x", "context_lines": "many"}, 'grep_files field "context_lines" must be a non-negative integer', True),
        Row("grep_files", {"pattern": "two", "path": "binary.dat"}, '[grep] no matches for two\n'),
    ])


@scenario("tools", timeout=30)
def searches_skip_what_git_ignores(world):
    place(world, {".gitignore": "build/\n*.log\n", "build/out.txt": "mark\n", "x.log": "mark\n", "keep.txt": "mark\n", "node_modules/p/i.js": "mark\n", "sub/.gitignore": "own.txt\n", "sub/own.txt": "mark\n", ".git/HEAD": "ref: refs/heads/main\n"})
    table(world, [
        Row("grep_files", {"pattern": "mark"}, '[grep] 1 matches for mark\n - keep.txt:1: mark\n... skipped 2 entries named build, node_modules outside a git repository; pass path to search one\n'),
        Row("glob_files", {"pattern": "**/*"}, '[glob] 3 matches for **/*\n - .gitignore\n - keep.txt\n - sub/.gitignore\n... skipped 2 entries named build, node_modules outside a git repository; pass path to search one\n'),
    ])
