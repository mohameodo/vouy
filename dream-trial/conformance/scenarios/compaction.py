import re

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import TASK, open_session, place, result_of

ROLE = "You write compaction notes"


def is_notes(request):
    return any(m["role"] == "system" and str(m["content"]).startswith(ROLE) for m in request.messages)


def notes(request):
    text = request.user_text()
    lines = []
    for number, calls in re.findall(r"^Turn (\d+)(?: \((T[^)]*)\))?$", text, re.M):
        lines += [f"Turn {number}" + (f" ({calls})" if calls else ""), f"In between: looked at the file for round {number}."]
        lines += [f"{call}: read the file and it said one." for call in re.findall(rf"\[Tool call (T\d+): ", text) if calls and call in expand(calls)]
        lines.append("")
    for heading in ("Rules", "Facts", "Decisions", "Status", "Open"):
        lines += [f"{heading}:", "F1 (T1): a.txt says one." if heading == "Facts" and "T1" in text else "none", ""]
    if "\nEarlier:\n" in text:
        lines += ["Earlier:", "The user asked for steps of a project file. The file was read twice. It said one. Nothing was changed."]
    return Reply(text="\n".join(lines))


def expand(calls):
    found = set()
    for part in calls.split(","):
        ends = [int(n) for n in re.findall(r"\d+", part)]
        found.update(f"T{n}" for n in range(ends[0], ends[-1] + 1))
    return found


def rounds(world, session, count, size=0, first=0):
    for number in range(first, first + count):
        world.script(Reply(calls=Call("read_file", {"path": "a.txt"}, id=f"r{number}")), Reply(text=f"Answer number {number} about apples{' pear' * size}"))
        equal(session.ask(f"{TASK} round {number}")["stopReason"], "end_turn", "the turn ends")


def asked_for_notes(world):
    return [r for r in world.provider.requests if is_notes(r)]


def work(world):
    return [r for r in world.provider.requests if not is_notes(r)]


def compact(session):
    return session.engine.call("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "/compact"}]}, timeout=20)


def opened(world, mode="full-access"):
    place(world, {"a.txt": "one\n"})
    world.provider.when(is_notes, notes)
    return open_session(world, mode)


@scenario("compaction", timeout=40)
def on_request(world):
    session = opened(world)
    rounds(world, session, 6)
    equal(session.ask("/compact")["stopReason"], "end_turn", "the command ends")
    equal(len(asked_for_notes(world)), 1, "one request for notes")
    request = asked_for_notes(world)[0]
    equal(request.tools, [], "no tools for the notes")
    contains(request.user_text(), "[Tool call T1: read_file]", "the calls have saved ids")
    rounds(world, session, 1, first=6)
    first = [m for m in work(world)[12].messages if m["role"] != "system"]
    text = first[0]["content"]
    expect(text.startswith("<compacted_conversation>\n"), "the compacted part comes first", text[:300])
    for part in (f"User 1:\n{TASK} round 0\n", "Assistant 1, final reply:\nAnswer number 0 about apples\n", "looked at the file for round 1.", "read the file and it said one", "a.txt says one.", "</compacted_conversation>"):
        contains(text, part, "the compacted part")
    equal([m["content"] for m in first[1:] if m["role"] == "user"], [f"{TASK} round {n}" for n in (2, 3, 4, 5, 6)], "the newest turns stay whole")


@scenario("compaction", timeout=40)
def saved_turns_can_be_searched(world):
    session = opened(world)
    rounds(world, session, 6)
    session.ask("/compact")
    world.script(Reply(calls=[
        Call("read_tool_result", {"search": ["apples"]}, id="a"), Call("read_tool_result", {"handle": "T1"}, id="b"),
        Call("read_tool_result", {"handle": "M2"}, id="c"), Call("read_tool_result", {"search": ["melon"]}, id="d"),
        Call("read_tool_result", {"handle": "T99"}, id="e"),
    ]), Reply(text="done"))
    session.ask(f"{TASK} after")
    found = result_of(world, "a")
    contains(found, '<saved_search query=["apples"] matches="2">', "the search")
    contains(found, "Answer number 1 about apples", "the search")
    lacks(found, "Answer number 2", "turns that were not compacted")
    contains(result_of(world, "b"), '<tool_result handle="compacted-T1.txt" start_byte="1" end_byte="117" total_bytes="117">\nT1 read_file: a.txt\nCall ID: r0\n\nArguments:\n{"path": "a.txt"}\n\nResult:\n<path>a.txt</path>\n<content>\n1\tone\n</content>\n', "a saved call")
    contains(result_of(world, "c"), f"{TASK} round 1", "a saved turn")
    equal(result_of(world, "d"), '<saved_search query=["melon"] matches="0">\n(no saved turns or tool calls match)\n</saved_search>\n', "nothing found")
    contains(result_of(world, "e"), "read_tool_result failed for handle compacted-T99.txt: ResultHandleNotFound.", "an unknown call")


@scenario("compaction", timeout=40)
def nothing_to_compact(world):
    session = opened(world)
    equal(compact(session).get("error"), {"code": -32600, "message": "No context to compact."}, "an empty session")
    rounds(world, session, 1)
    equal(compact(session).get("error"), {"code": -32600, "message": "No context to compact."}, "one short turn")
    equal(len(asked_for_notes(world)), 0, "nothing worth a request")


@scenario("compaction", timeout=60)
def on_its_own_when_the_context_fills(world):
    world.configure(model={"context_window": 40000})
    session = opened(world)
    rounds(world, session, 12, size=3000)
    expect(asked_for_notes(world), "the engine asked for notes")
    sizes = [len(r.raw) for r in work(world)]
    expect(max(sizes) < 40000 * 4, "no request outgrows the context", sizes)
    contains(work(world)[-1].body, "<compacted_conversation>", "the last request")
    contains(work(world)[-1].body, f"{TASK} round 11", "the newest prompt")


@scenario("compaction", timeout=40)
def the_setting_moves_the_point(world):
    world.configure(model={"context_window": 40000}, settings={"auto_compact_percent": 80})
    late = opened(world)
    rounds(world, late, 7, size=3000)
    count = len(work(world)) if not asked_for_notes(world) else [is_notes(r) for r in world.provider.requests].index(True)
    late.engine.close()
    world.provider.requests.clear()
    world.configure(model={"context_window": 40000}, settings={"auto_compact_percent": 45})
    early = open_session(world, "full-access")
    rounds(world, early, 7, size=3000)
    expect(asked_for_notes(world), "a low setting compacts")
    expect([is_notes(r) for r in world.provider.requests].index(True) < count, "a low setting compacts sooner")


@scenario("compaction", timeout=40)
def when_the_provider_says_too_long(world):
    session = opened(world)
    rounds(world, session, 6)
    world.script(Reply(status=400, body={"error": {"message": "This model's maximum context length is 8192 tokens. However, your messages resulted in 9000 tokens.", "type": "invalid_request_error", "code": "context_length_exceeded"}}), Reply(text="now it fits"))
    end = session.ask(f"{TASK} once more", timeout=30)
    equal(end["stopReason"], "end_turn", "the turn ends well")
    equal(len(asked_for_notes(world)), 1, "one request for notes")
    contains(session.text(), "now it fits", "the answer")
    contains(work(world)[-1].body, "<compacted_conversation>", "the second try")


@scenario("compaction", timeout=40)
def bad_notes_are_asked_for_again(world):
    place(world, {"a.txt": "one\n"})
    replies = iter([Reply(text="no idea")])
    world.provider.when(is_notes, lambda request: next(replies, None) or notes(request))
    session = open_session(world, "full-access")
    rounds(world, session, 6)
    session.ask("/compact")
    equal(len(asked_for_notes(world)), 2, "a second request")
    contains(asked_for_notes(world)[1].user_text(), "Your notes on the turns above left some out.", "what it says")
    rounds(world, session, 1, first=6)
    contains(work(world)[-1].body, "looked at the file for round 1.", "the good notes count")


@scenario("compaction", timeout=40)
def when_the_notes_fail(world):
    place(world, {"a.txt": "one\n"})
    world.provider.when(is_notes, Reply(status=400, body={"error": {"message": "no notes today", "type": "invalid_request_error"}}))
    session = open_session(world, "full-access")
    rounds(world, session, 6)
    equal(compact(session).get("error"), {"code": -32603, "message": "Compaction failed. Try /compact again."}, "the answer to the command")
    rounds(world, session, 1, first=6)
    contains(work(world)[-1].body, "Answer number 0 about apples", "nothing is lost")
    lacks(work(world)[-1].body, "<compacted_conversation>", "the conversation stays as it was")


@scenario("compaction", timeout=40)
def compaction_survives_a_reload(world):
    session = opened(world)
    rounds(world, session, 6)
    session.ask("/compact")
    session.engine.close()
    engine = world.engine()
    again = engine.load_session(session.id)
    again.set("mode", "full-access")
    world.script(Reply(calls=Call("read_tool_result", {"handle": "T1"}, id="b")), Reply(text="done"))
    again.ask(f"{TASK} after the reload")
    body = work(world)[-1].body
    contains(body, "<compacted_conversation>", "the compacted part")
    contains(body, f"{TASK} round 5", "the newest turns")
    contains(result_of(world, "b"), "T1 read_file: a.txt", "the saved call")


@scenario("compaction", timeout=60)
def compacting_twice_keeps_the_first_words(world):
    session = opened(world)
    rounds(world, session, 6)
    session.ask("/compact")
    rounds(world, session, 6, first=6)
    session.ask("/compact")
    rounds(world, session, 1, first=12)
    body = work(world)[-1].body
    contains(body, "Earlier compactions are saved whole as L1", "the first compaction is kept aside")
    contains(body, "The file was read twice. It said one.", "its short form stays")
    for number in (2, 7, 12):
        contains(body, f"{TASK} round {number}", "the words of the user")
    equal(len(asked_for_notes(world)), 2, "two requests for notes")
    contains(asked_for_notes(world)[1].user_text(), "it is saved whole as L1", "the second request builds on the first")
    world.script(Reply(calls=Call("read_tool_result", {"handle": "L1"}, id="old")), Reply(text="done"))
    session.ask(f"{TASK} at last")
    contains(result_of(world, "old"), f"{TASK} round 0", "the first words can still be opened")
