import base64
import re

from lib import Call, Reply, contains, equal, expect, scenario

from ._bench import TASK, Row, open_session, place, result_of, table

LINES = "".join(f"line {n} some filler text here to be long\n" for n in range(1, 6001))
PIXEL = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
NOT_FOUND = "edit_file failed: old_string not found in file. Re-read the file to see its current contents; if the change is already applied, do not retry this edit."


def page(path, *lines):
    return "\n".join([f"<path>{path}</path>", "<content>", *lines, "</content>"])


@scenario("tools", timeout=30)
def read_file_reads_text(world):
    place(world, {"a.txt": "one\ntwo\nthree\n", "empty.txt": "", "open end.txt": "x", "crlf.txt": "a\r\nb\r\n", "d/e/deep.txt": "déjà vu 你好\n"})
    table(world, [
        Row("read_file", {"path": "a.txt"}, page("a.txt", "1\tone", "2\ttwo", "3\tthree")),
        Row("read_file", {"path": "{workspace}/a.txt"}, page("a.txt", "1\tone", "2\ttwo", "3\tthree")),
        Row("read_file", {"path": "./d/e/../e/deep.txt"}, page("d/e/deep.txt", "1\tdéjà vu 你好")),
        Row("read_file", {"path": "empty.txt"}, page("empty.txt")),
        Row("read_file", {"path": "open end.txt"}, page("open end.txt", "1\tx")),
        Row("read_file", {"path": "crlf.txt"}, page("crlf.txt", "1\ta\r", "2\tb\r")),
        Row("read_file", {"path": "a.txt", "extra": 1}, page("a.txt", "1\tone", "2\ttwo", "3\tthree")),
    ])


@scenario("tools", timeout=30)
def read_file_takes_a_range(world):
    place(world, {"a.txt": "one\ntwo\nthree\n", "big.txt": LINES})
    whole = page("a.txt", "1\tone", "2\ttwo", "3\tthree")
    table(world, [
        Row("read_file", {"path": "a.txt", "start_line": 2, "line_count": 1}, page("a.txt", "2\ttwo", "... [showing 1 of 3 lines; use start_line/line_count to read more.]")),
        Row("read_file", {"path": "a.txt", "start_line": 9}, page("a.txt", "... [start_line 9 is beyond end of file; total lines 3]")),
        Row("read_file", {"path": "a.txt", "start_line": 0}, whole),
        Row("read_file", {"path": "a.txt", "line_count": 0}, whole),
        Row("read_file", {"path": "big.txt", "start_line": 5999, "line_count": 50}, page("big.txt", "5999\tline 5999 some filler text here to be long", "6000\tline 6000 some filler text here to be long", "... [showing 2 of 6000 lines; use start_line/line_count to read more.]")),
    ])


@scenario("tools", timeout=30)
def read_file_limits_large_files(world):
    place(world, {"big.txt": LINES, "wide.txt": "y" * 5000 + "\n"})

    def big(text):
        if len(text) > 20000:
            return f"{len(text)} characters are too many"
        if "line 1 some" not in text or "of 6000 lines" not in text:
            return "the start of the file and the total of lines should be there"

    def wide(text):
        if not 1500 < len(text) < 3000 or "yyyy" not in text:
            return f"a long line should be cut near 2000 characters, the result has {len(text)}"

    table(world, [Row("read_file", {"path": "big.txt"}, big), Row("read_file", {"path": "wide.txt"}, wide)])


@scenario("tools", timeout=30)
def read_file_refuses_bad_input(world):
    place(world, {"d/a.txt": "one\n", "binary.dat": bytes(range(256)) * 4, "bad.txt": b"ok\xff\xfe\n"})
    table(world, [
        Row("read_file", {}, 'read_file requires string field "path"', True),
        Row("read_file", {"path": 5}, 'read_file field "path" must be a string', True),
        Row("read_file", {"path": ""}, 'read_file field "path" must not be empty', True),
        Row("read_file", "{bad", '{"error":{"type":"tool_execution_failed","tool_name":"read_file","message":"Tool arguments were not valid JSON, so vouy did not run the call. The conversation shows its arguments as {}.","details":{"failure":"syntax_error","received_bytes":4,"error_offset":1},"suggestion":"Reissue the call with valid JSON. Parsing failed at error_offset; escape quotes, backslashes, and newlines inside strings."}}', True),
        Row("read_file", {"path": "missing.txt"}, "Path not found: missing.txt", True),
        Row("read_file", {"path": "d"}, '{"error":{"type":"tool_execution_failed","tool_name":"read_file","message":"read_file requires a regular file","details":{"field":"path","path":"{workspace}/d","error":"NotRegularFile"},"suggestion":"Use glob_files to inspect directory contents, then choose a regular file."}}', True),
        Row("read_file", {"path": "binary.dat"}, "<path>binary.dat</path>\n<content>binary or non-utf8 file omitted (1024 bytes)</content>"),
        Row("read_file", {"path": "bad.txt"}, "<path>bad.txt</path>\n<content>binary or non-utf8 file omitted (5 bytes)</content>"),
    ])


@scenario("tools", timeout=30)
def read_file_reads_outside_the_workspace_in_full_access(world):
    outside = world.folder / "outside.txt"
    outside.write_text("far\n")
    table(world, [
        Row("read_file", {"path": str(outside)}, page(str(outside), "1\tfar")),
        Row("read_file", {"path": "../outside.txt"}, page(str(outside), "1\tfar")),
    ])


@scenario("tools", timeout=30)
def read_file_shows_pictures(world):
    world.configure(model={"supports_vision": True})
    place(world, {"dot.png": PIXEL, "fake.png": b"hello\n"})
    table(world, [
        Row("read_file", {"path": "fake.png"}, page("fake.png", "1\thello")),
        Row("read_file", {"path": "dot.png"}, lambda text: None if "<path>dot.png</path>\n<content>image attached (image/png, 70 bytes)</content>" in text else "it should say that an image is attached"),
    ])


@scenario("tools", timeout=30)
def read_file_keeps_pictures_from_a_text_model(world):
    place(world, {"dot.png": PIXEL})
    note = re.escape("[Tool images were retained but not sent: this model does not accept inline images and no vision fallback is available. Ask the user to attach the image directly or switch to a vision-capable model.]\nSaved images: image-result-")
    rest = r"[0-9a-f]{64}\.txt" + re.escape(". Use read_tool_result with this handle to load them again.\n<path>dot.png</path>\n<content>image attached (image/png, 70 bytes)</content>")
    table(world, [Row("read_file", {"path": "dot.png"}, re.compile(note + rest))])
    expect("iVBORw0KGgo" not in world.provider.requests[-1].raw.decode(), "a text model gets no picture data")


@scenario("tools", timeout=30)
def write_file_writes(world):
    place(world, {"old.txt": "before\n"})
    table(world, [
        Row("write_file", {"path": "new/deep/n.txt", "content": "héllo\n"}, "wrote new/deep/n.txt (7 bytes)"),
        Row("write_file", {"path": "old.txt", "content": "over\n"}, "wrote old.txt (5 bytes)"),
        Row("write_file", {"path": "old.txt", "content": "over\n"}, "No changes to old.txt; it already contains the requested content"),
        Row("write_file", {"path": "empty.txt", "content": ""}, "wrote empty.txt (0 bytes)"),
        Row("write_file", {"path": "{workspace}/abs.txt", "content": "a\r\nb"}, "wrote abs.txt (4 bytes)"),
    ])
    equal((world.workspace / "new/deep/n.txt").read_text(), "héllo\n", "the new file")
    equal((world.workspace / "old.txt").read_text(), "over\n", "the changed file")
    equal((world.workspace / "empty.txt").read_bytes(), b"", "the empty file")
    equal((world.workspace / "abs.txt").read_bytes(), b"a\r\nb", "line ends stay as given")
    equal(sorted(p.name for p in world.workspace.iterdir()), ["abs.txt", "empty.txt", "new", "old.txt"], "no temporary files stay")


@scenario("tools", timeout=30)
def write_file_refuses_bad_input(world):
    place(world, {"d/k": "1"})
    table(world, [
        Row("write_file", {"path": "z.txt"}, 'write_file requires string field "content"', True),
        Row("write_file", {"content": "x"}, 'write_file requires string field "path"', True),
        Row("write_file", {"path": "", "content": "x"}, "file mutation target resolution failed: invalid_path", True),
        Row("write_file", {"path": "d", "content": "x"}, "file mutation preparation failed: target is not a regular file", True),
        Row("write_file", {"path": "d/k/z", "content": "x"}, "file mutation target resolution failed: not_directory", True),
    ])
    equal((world.workspace / "d/k").read_text(), "1", "the file in the way is unchanged")
    expect(not (world.workspace / "z.txt").exists(), "a refused call writes nothing")


@scenario("tools", timeout=30)
def write_file_keeps_mode_and_follows_no_surprise(world):
    place(world, {"run.sh": "#!/bin/sh\n", "real.txt": "r\n"})
    (world.workspace / "run.sh").chmod(0o755)
    (world.workspace / "link.txt").symlink_to("real.txt")
    table(world, [
        Row("write_file", {"path": "run.sh", "content": "#!/bin/sh\necho 1\n"}, "wrote run.sh (17 bytes)"),
        Row("write_file", {"path": "link.txt", "content": "new\n"}, 'file mutation preparation failed: target is not a regular file', True),
    ])
    equal((world.workspace / "run.sh").stat().st_mode & 0o777, 0o755, "the file mode stays")


@scenario("tools", timeout=30)
def write_file_outside_the_workspace(world):
    table(world, [
        Row("write_file", {"path": "{folder}/out.txt", "content": "x\n"}, "wrote {folder}/out.txt (2 bytes)"),
        Row("write_file", {"path": "../out2.txt", "content": "x\n"}, 'file mutation preparation failed: approved target no longer matches the call', True),
    ])


@scenario("tools", timeout=30)
def edit_file_replaces(world):
    place(world, {"a.txt": "one\ntwo\ntwo\nfour\n", "b.txt": "alpha\nbeta\n", "crlf.txt": "q\r\nw\r\n", "binary.dat": b"\0ab\0"})
    table(world, [
        Row("edit_file", {"path": "a.txt", "old_string": "one", "new_string": "ONE"}, "edited a.txt (17 bytes)"),
        Row("edit_file", {"path": "a.txt", "old_string": "two", "new_string": "x"}, "edit_file failed: old_string is not unique (found 2 occurrences, on lines 2, 3), provide more context\nLines 1-2 read:\nONE\ntwo\nLine 3 reads:\ntwo", True),
        Row("edit_file", {"path": "a.txt", "old_string": "two", "new_string": "x", "replace_all": True}, "edited a.txt (13 bytes)"),
        Row("edit_file", {"path": "b.txt", "edits": [{"old_string": "alpha", "new_string": "A"}, {"old_string": "beta", "new_string": "B"}]}, "edited b.txt (4 bytes)"),
        Row("edit_file", {"path": "crlf.txt", "old_string": "q\nw", "new_string": "e\nr"}, "edited crlf.txt (6 bytes)"),
        Row("edit_file", {"path": "binary.dat", "old_string": "ab", "new_string": "cd"}, "edited binary.dat (4 bytes)"),
    ])
    read = lambda name: (world.workspace / name).read_bytes()
    equal(read("a.txt"), b"ONE\nx\nx\nfour\n", "a.txt")
    equal(read("b.txt"), b"A\nB\n", "b.txt")
    equal(read("crlf.txt"), b"e\r\nr\r\n", "Windows line ends stay")
    equal(read("binary.dat"), b"\0cd\0", "binary.dat")


@scenario("tools", timeout=30)
def edit_file_refuses_bad_input(world):
    place(world, {"a.txt": "A\nB\n", "d/k": "1"})
    table(world, [
        Row("edit_file", {"path": "a.txt", "old_string": "zzz", "new_string": "x"}, NOT_FOUND, True),
        Row("edit_file", {"path": "a.txt", "old_string": "", "new_string": "x"}, NOT_FOUND, True),
        Row("edit_file", {"path": "a.txt", "old_string": "A", "new_string": "A"}, "edit_file failed: old_string and new_string are identical", True),
        Row("edit_file", {"path": "none.txt", "old_string": "x", "new_string": "y"}, "file mutation target resolution failed: file_not_found", True),
        Row("edit_file", {"path": "a.txt"}, 'edit_file requires string field "old_string"', True),
        Row("edit_file", {"path": "a.txt", "edits": []}, 'edit_file field "edits" must be a non-empty array', True),
        Row("edit_file", {"path": "a.txt", "edits": [{"old_string": "A", "new_string": "Z"}, {"old_string": "nope", "new_string": "B"}]}, NOT_FOUND, True),
        Row("edit_file", {"path": "a.txt", "edits": [{"old_string": "A\nB", "new_string": "1"}, {"old_string": "B", "new_string": "2"}]}, 'edit_file failed: old_string not found in file. Re-read the file to see its current contents; if the change is already applied, do not retry this edit.', True),
        Row("edit_file", {"path": "a.txt", "old_string": "A", "new_string": "1", "edits": [{"old_string": "B", "new_string": "2"}]}, "edit_file takes either old_string and new_string, or edits, not both. Put every replacement in edits.", True),
        Row("edit_file", {"path": "d", "old_string": "ab", "new_string": "cd"}, "file mutation preparation failed: target is not a regular file", True),
    ])
    equal((world.workspace / "a.txt").read_text(), "A\nB\n", "a refused edit changes nothing, not even in part")


@scenario("tools", timeout=30)
def edits_show_up_for_the_client(world):
    place(world, {"a.txt": "one\n"})
    world.script(
        Reply(calls=[Call("read_file", {"path": "a.txt"}, id="r"), Call("write_file", {"path": "b.txt", "content": "hello\n"}, id="w"), Call("edit_file", {"path": "a.txt", "old_string": "one", "new_string": "two"}, id="e")]),
        Reply(text="done"),
    )
    session = open_session(world)
    session.ask(TASK)
    tools = {tool["toolCallId"]: tool for tool in session.tools()}
    wanted = {
        "r": ("read_file", "Reading", "read", {"path": "a.txt"}),
        "w": ("write_file", "Writing", "edit", {"path": "b.txt", "content": "hello\n"}),
        "e": ("edit_file", "Editing", "edit", {"path": "a.txt", "old_string": "one", "new_string": "two"}),
    }
    for call_id, face in wanted.items():
        tool = tools[call_id]
        equal((tool["name"], tool["title"], tool["kind"], tool["rawInput"]), face, "how the call is shown")
        equal(tool["history"], ["pending", "in_progress", "completed"], f"the statuses of {tool['name']}")
        equal(tool["_meta"]["vouy"]["toolCall"], {"internal": False}, "the mark of an outside call")
        equal(tool["content"], [{"type": "content", "content": {"type": "text", "text": result_of(world, call_id)}}], "the client sees what the model sees")
    order = [m["tool_call_id"] for m in world.provider.requests[-1].messages if m["role"] == "tool"]
    equal(order, ["r", "w", "e"], "results keep the order of the calls")
    contains(session.text(), "done", "the answer comes after the tools")
