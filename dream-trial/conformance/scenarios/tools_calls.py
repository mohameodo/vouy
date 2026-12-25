import json
import re

from lib import Call, Reply, contains, equal, expect, scenario

from ._bench import TASK, Row, open_session, parsed, place, result_of, table
from .permissions import with_tools
from .skills import ask, menu_of, skill

PIXEL = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
PICTURE = {"type": "image", "mimeType": "image/png", "data": PIXEL}
NO_PICTURE = "was not sent with this request: this model does not accept inline images and no vision fallback is available. Ask the user to describe it or switch to a vision-capable model if you need it.]"


def play(world, *calls, mode="full-access"):
    world.script(*[Reply(calls=Call(name, arguments, id=f"c{n}")) for n, (name, arguments) in enumerate(calls)], Reply(text="done"))
    session = open_session(world, mode)
    equal(session.ask(TASK, timeout=60)["stopReason"], "end_turn", "the turn ends")
    return session


def sent_arguments(world):
    last = world.provider.requests[-1].messages
    return {c["id"]: json.loads(c["function"]["arguments"]) for m in last for c in m.get("tool_calls") or []}


def steps_of(session, call_id):
    return [u for u in session.updates() if u.get("toolCallId") == call_id]


@scenario("tools", timeout=30)
def a_call_is_mended_before_it_is_kept_and_shown(world):
    place(world, {"a.txt": "one\ntwo\nthree\n"})
    session = play(
        world,
        ("shell", {"cmd": "echo x"}),
        ("shell", {"command": "echo", "yield_time_ms": "50", "tty": "false"}),
        ("read_file", {"file_path": "a.txt", "limit": "1"}),
        ("grep_files", {"pattern": "two", "head_limit": "3", "offset": None}),
    )
    wanted = {
        "c0": {"action": "run", "command": "echo x"},
        "c1": {"action": "run", "command": "echo", "yield_time_ms": 50, "tty": False},
        "c2": {"path": "a.txt", "line_count": 1},
        "c3": {"pattern": "two", "head_limit": 3},
    }
    kept = sent_arguments(world)
    for call_id, arguments in wanted.items():
        equal({k: v for k, v in kept[call_id].items() if k not in ("profile",)}, arguments, f"the arguments of {call_id} in the conversation")
        shown = next(u["rawInput"] for u in steps_of(session, call_id) if u.get("rawInput"))
        equal(shown, kept[call_id], f"the arguments of {call_id} in the app")
    contains(result_of(world, "c3"), "a.txt:2: two", "the search")


@scenario("tools", timeout=30)
def a_call_that_cannot_be_read_never_starts(world):
    session = play(world, ("glob_files", {}), ("read_file", '{"path":'), ("write_file", '{"path":"a","path":"b","content":""}'), ("shell", {"action": "run"}))
    for call_id in ("c0", "c1", "c2", "c3"):
        equal([u["status"] for u in steps_of(session, call_id) if u.get("status")], ["pending", "failed"], f"the states of {call_id}")
    contains(result_of(world, "c1"), "Tool arguments ended before the JSON was complete", "a cut call")
    expect(not (world.workspace / "a").exists() and not (world.workspace / "b").exists(), "a call with one name twice writes nothing")


@scenario("tools", timeout=30)
def a_finished_command_names_its_saved_output(world):
    session = play(world, ("shell", {"action": "run", "command": "printf hello"}), ("shell", {"action": "run", "command": "true"}), ("shell", {"action": "run", "command": "printf no; exit 3"}))
    ends = [next(u for u in steps_of(session, f"c{n}") if u.get("status") in ("completed", "failed")) for n in range(3)]
    found = [end["command_result"] for end in ends]
    expect(re.fullmatch(r"vouy-command-replay-[0-9a-f]{12}-[0-9a-f]{64}\.bin", found[0]["output_file"]), "small output is saved too", found[0])
    equal(found[1]["output_file"], None, "no output is no file")
    equal([(f["command"], f["exit_code"], f["stdout_bytes"], f["timed_out"], f["truncated"]) for f in found], [("printf hello", 0, 5, False, False), ("true", 0, 0, False, False), ("printf no; exit 3", 3, 2, False, False)], "what the last update tells")


@scenario("tools", timeout=40)
def a_quiet_command_gets_a_note(world):
    world.environment["VOUY_TEST_SHELL_QUIET_NOTICE_MS"] = "400"
    play(
        world,
        ("shell", {"action": "run", "command": "sleep 60", "yield_time_ms": 100}),
        ("shell", {"action": "interact", "session_id": "shell-1", "yield_time_ms": 100}),
        ("shell", {"action": "stop", "session_id": "shell-1"}),
        ("shell", {"action": "run", "command": "while :; do :; done", "yield_time_ms": 1200}),
        ("shell", {"action": "stop", "session_id": "shell-2"}),
    )
    first, later, busy = (parsed(result_of(world, c)) for c in ("c0", "c1", "c3"))
    expect("quiet_notice" not in first, "a command that just began gets no note", first)
    expect(re.fullmatch(r"No output for \d+ s\. Check whether this command is still working or has hung; a server or watcher can stay quiet while it works\.", later["quiet_notice"]), "the note asks for a check", later)
    expect(re.fullmatch(r"No output for \d+ s, still active \(using CPU\)\.", busy["quiet_notice"]), "a busy command is told as busy", busy)


@scenario("tools", timeout=40)
def a_long_output_reaches_the_app_whole(world):
    session = play(world, ("shell", {"action": "run", "command": "seq 1 1200000"}))
    parts = [u["content"][0]["content"]["text"] for u in steps_of(session, "c0") if u.get("content") and not u.get("status")]
    whole = "".join(parts)
    equal((len(whole), whole[-8:]), (8488896, "1200000\n"), "the output in the app")


@scenario("tools", timeout=30)
def a_picture_is_refused_by_a_model_that_cannot_see(world):
    session = world.session()
    error = session.engine.refused("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "What does this picture show"}, PICTURE]})
    equal((error["code"], error["message"]), (-32602, "Image prompts are unavailable for the selected model"), "the refusal")
    equal(world.provider.requests, [], "nothing is sent")
    world.script(Reply(text="ok"))
    session.ask("Then please answer something else")
    expect("What does this picture show" not in world.provider.requests[0].raw.decode(), "the refused prompt is forgotten")


@scenario("tools", timeout=30)
def an_earlier_picture_is_explained_to_a_model_that_cannot_see(world):
    world.configure(model={"supports_vision": True})
    session = world.session()
    world.script(Reply(text="ok"), Reply(text="ok"))
    session.ask([{"type": "text", "text": "What do these pictures show"}, PICTURE, PICTURE])
    text = world.provider.requests[0].user_text()
    saved = re.findall(r'\[Image #(\d) \(image/png\) is saved at "([^"]+)"\.\]\n', text)
    equal([n for n, _ in saved], ["1", "2"], "each picture is named with its file")
    expect(all(path.startswith(str(world.sessions / session.id / "blobs")) for _, path in saved), "the files are those of the session", saved)
    session.engine.close()
    world.configure(model={"supports_vision": False})
    world.engine().load_session(session.id).ask("After the change of the model")
    request = world.provider.requests[-1]
    contains(request.raw.decode(), f"[Image #1 {NO_PICTURE}\\n[Image #2 {NO_PICTURE}\\nWhat do these pictures show", "the note")
    expect(PIXEL not in request.raw.decode(), "no picture is sent")


@scenario("skills")
def limits_cut_skills_and_say_so(world):
    world.configure(settings={"context_limits": {"skill_chunk_bytes": 100, "skill_description_bytes": 10}})
    skill(world.home / ".vouy/skills", "flow", {"name": "flow", "description": "Runs the whole flow."}, "line one\nline two\n" * 20)
    session = open_session(world, "full-access")
    table(world, [Row("toolbox", {"open": "flow"}, lambda text: None if '<context_limit name="skill_chunk_bytes" action="truncated"' in text and 'source="global settings" next_offset="' in text else "the skill should be cut")], session=session)
    contains(menu_of(world.provider.requests[0]), "- flow: Runs the", "the short description")
    notices = "\n".join(session.notices())
    contains(notices, "1 skill description was cut to the skill_description_bytes limit set in your settings", "the notice about the description")
    contains(notices, 'Skill file "flow/SKILL.md" was cut', "the notice about the file")


@scenario("skills")
def linked_skills_need_a_configured_folder(world):
    far = world.folder / "far"
    skill(far, "away", {"name": "away", "description": "Lives far away."})
    near = world.workspace / ".codex/skills"
    near.mkdir(parents=True)
    (near / "away").symlink_to(far / "away")
    session = open_session(world, "full-access")
    expect("away" not in menu_of(ask(world, session)), "a link out of the workspace is not followed")
    contains("\n".join(session.notices()), "its linked skill directory could not be resolved to an authorized readable directory", "the notice")
    session.engine.close()
    world.configure(settings={"skill_symlink_authorities": [str(far)]})
    contains(menu_of(ask(world, open_session(world, "full-access"))), "- away: Lives far away.", "the menu with the folder allowed")


@scenario("tools", timeout=30)
def host_tools_get_arguments_of_the_right_type(world):
    client = with_tools({"name": "job", "description": "Does a job.", "inputSchema": {"type": "object", "properties": {"count": {"type": "integer"}, "deep": {"type": "boolean"}, "name": {"type": "string"}}}})
    seen = []
    world.script(Reply(calls=Call("job", {"count": "3", "deep": "true", "name": "7"}, id="h")), Reply(text="done"))
    session = open_session(world, "full-access", client)
    session.engine.answers["libvouy/tool_call"] = lambda params: seen.append(params["input"]) or {"content": "ok"}
    session.ask(TASK)
    equal(seen, [{"count": 3, "deep": True, "name": "7"}], "what the app gets")


@scenario("core")
def rename_and_compact_are_commands(world):
    session = world.session()
    equal(session.engine.refused("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "/compact"}]})["message"], "No context to compact.", "an empty session")
    session.ask("/rename")
    contains("\n".join(session.notices()), 'Kept "Untitled session": nothing to name yet', "a name without messages")
    session.ask("/rename My new name")
    equal(session.updates("session_info_update")[-1]["title"], "My new name", "the new name")
    equal(session.engine.refused("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "/rename a\nb"}]})["message"], "Title must be one line", "a name of two lines")
    equal(world.provider.requests, [], "no command reaches the model")
    world.script(Reply(text="ok"))
    session.ask("/compact now please")
    contains(world.provider.requests[0].user_text(), "/compact now please", "words after /compact make it a message")


@scenario("skills")
def a_note_is_told_once_in_a_session(world):
    skill(world.home / ".vouy/skills", "flow", {"name": "flow", "description": "Runs."})
    (world.home / ".vouy/skills/bad").mkdir()
    (world.home / ".vouy/skills/bad/SKILL.md").write_text("---\nname: bad\n")
    (world.workspace / "AGENTS.md").symlink_to(world.home / "nothing")
    session = open_session(world, "full-access")
    for _ in range(2):
        world.script(Reply(calls=Call("toolbox", {"open": "flow"}, id="t")), Reply(text="done"))
        session.ask(TASK)
    notes = [(u["severity"], u["title"]) for u in session.updates("notice")]
    equal([severity for severity, _ in notes], ["info", "info"], "one note each")
    contains(notes[0][1], "vouy left out the project instructions in", "the first note")
    contains(notes[1][1], "skill discovery warning: candidate", "the second note")


@scenario("skills")
def an_app_without_notices_gets_the_note_as_text(world):
    (world.home / ".vouy/skills/bad").mkdir(parents=True)
    (world.home / ".vouy/skills/bad/SKILL.md").write_text("---\nname: bad\n")
    session = open_session(world, "full-access", {"protocolVersion": 1, "clientCapabilities": {}})
    ask(world, session)
    expect(re.fullmatch(r"skill discovery warning: candidate [^\n]+\n\ndone", session.text()), "the note comes before the reply", session.text())
