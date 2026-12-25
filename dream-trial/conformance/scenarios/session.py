import re
import time

from lib import PROTOCOLS, Call, Reply, contains, equal, expect, scenario
from lib import readers

TASK = "Read the file a.txt in this folder and write"
FOLLOW = "Now go on with the next part of that same work"
INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST = -32603, -32602, -32600


def ended(result, reason="end_turn"):
    equal(result["stopReason"], reason, "the prompt ends with this stop reason")


def make_file(world):
    (world.workspace / "a.txt").write_text("alpha\nbeta\n")


def saved_chat(world, *answers, engine=None):
    engine = engine or world.engine()
    session = engine.new_session()
    world.script(*(Reply(text=answer) for answer in answers))
    for number in range(len(answers)):
        ended(session.ask(TASK if number == 0 else f"{FOLLOW} number {number}"))
    equal(engine.close(), 0, "exit status")
    return session.id


def talk(request):
    return [(m["role"], m["content"]) for m in request.messages if m["role"] in ("user", "assistant")]


def check_order(records):
    equal([r["seq"] for r in records], list(range(1, len(records) + 1)), "the sequence numbers")
    equal({r["v"] for r in records}, {1}, "the version of every record")
    now = time.time() * 1000
    expect(all(isinstance(r["ts"], int) and now - 600000 < r["ts"] < now + 60000 for r in records), "every record has the time in milliseconds")


@scenario("session")
def log_of_a_turn(world):
    make_file(world)
    session = world.session()
    world.script(Reply(text="Reading it. ", calls=Call("read_file", {"path": "a.txt"}), usage={"input": 100, "output": 9}), Reply(text="It says alpha.", usage={"input": 120, "output": 5}))
    ended(session.ask(TASK))
    records = world.records(session.id)
    check_order(records)
    first = records[0]
    equal((first["kind"], first["id"], first["workspace"], first["role"], first["host"]), ("session_created", session.id, str(world.workspace), "root", "acp"), "the first record")
    settings = {r["key"]: r["value"] for r in records if r["kind"] == "set"}
    equal(settings["permissions"], {"schema_version": 2, "next_generation": 1, "rules": []}, "permissions")
    prefs = settings["prefs"]
    equal((prefs["provider"]["name"], prefs["model"], prefs["effort"], prefs["fast_mode"]), ("fake", "fake-model", "auto", False), "preferences")
    expect(re.fullmatch(r"[0-9a-f]{64}", prefs["provider"]["binding"]), "the connection's identity", prefs)
    expect(settings.get("title"), "the title is saved", settings)
    turn = [r for r in records if r.get("turn") == 1]
    equal((turn[0]["kind"], turn[-1]["kind"]), ("turn_started", "turn_committed"), "the ends of the turn")
    items = [(r["type"], r["data"]) for r in turn if r["kind"] == "item"]
    kinds = [kind for kind, _ in items]
    wanted = ["user", "assistant", "tool_call", "tool_result", "assistant", "turn_end"]
    equal([k for k in kinds if k in wanted], wanted, "the order of the items")
    equal(items[0], ("user", {"text": TASK, "images": [], "work_id": None}), "the prompt")
    call = next(d for k, d in items if k == "tool_call")
    equal((call["call_id"], call["tool_name"], call["arguments_json"]), ("call_1", "read_file", '{"path": "a.txt"}'), "the call")
    result = next(d for k, d in items if k == "tool_result")
    equal((result["call_id"], result["tool_name"], result["status"]), ("call_1", "read_file", "success"), "the result")
    contains(result["preview"], "alpha", "the preview")
    end = next(d for k, d in items if k == "turn_end")
    summary = end["turn_summary"]
    expect(summary["completed_at_ms"] >= summary["started_at_ms"] > 0, "the times of the turn", summary)


@scenario("session")
def the_app_can_read_a_chat(world):
    make_file(world)
    session = world.session()
    world.script(Reply(text="Reading it. ", calls=Call("read_file", {"path": "a.txt"}), usage={"input": 100, "output": 9}), Reply(text="It says alpha.", usage={"input": 120, "output": 5}))
    ended(session.ask(TASK))
    began = time.time() * 1000
    row = readers.app_threads(world.sessions)[session.id]
    equal((row["title"], row["workspace"], row["parent"]), ("Read the file a.txt in this folder and", str(world.workspace), None), "the row in the sidebar")
    expect(abs(row["updated"] - began) < 60000, "the time of the last change", row)
    usage = readers.app_usage(world.sessions)
    equal(list(usage), [("fake", "fake-model")], "one model in the usage view")
    row = usage[("fake", "fake-model")]
    equal((row["calls"], row["input"], row["output"]), (2, 220, 14), "the numbers in the usage view")
    expect(abs(row["last"] - began) < 60000, "the time of the last call", row)
    equal(readers.app_transcript(world.log_path(session.id)), [("user", TASK), ("assistant", "Reading it. "), ("assistant", "It says alpha.")], "the transcript the app recovers")


@scenario("session")
def failed_calls_cost_nothing(world):
    session = world.session()
    world.script(Reply(status=500), Reply(text="Fine now.", usage={"input": 10, "output": 2}))
    ended(session.ask(TASK))
    row = readers.app_usage(world.sessions)[("fake", "fake-model")]
    equal((row["calls"], row["input"], row["output"]), (1, 10, 2), "the numbers in the usage view")


@scenario("session")
def index_lines(world):
    session = world.session()
    world.script(Reply(text="One answer."), Reply(text="Two answers."))
    ended(session.ask(TASK))
    ended(session.ask(FOLLOW))
    session.engine.close()
    mine = [r for r in world.index() if r["id"] == session.id]
    last = mine[-1]
    folder = str(world.workspace)
    equal((last["op"], last["role"], last["host"], last["workspace"], last["origin"]), ("put", "root", "acp", folder, folder), "the last line")
    equal(last["turns"], 2, "the number of turns")
    equal(last["log"], world.log_path(session.id).stat().st_size, "the size of the log")
    expect(last["created"] <= last["updated"], "the times", last)


@scenario("session")
def private_files(world):
    make_file(world)
    session = world.session()
    world.script(Reply(calls=Call("read_file", {"path": "a.txt"})), Reply(text="It says alpha."))
    ended(session.ask(TASK))
    session.engine.close()
    for path in [world.sessions, *world.sessions.rglob("*")]:
        mode = path.stat().st_mode & 0o777
        expect(mode & 0o077 == 0, f"{path.relative_to(world.home)} is closed to others", oct(mode))


@scenario("session")
def nothing_is_written_to_the_workspace(world):
    session = world.session()
    world.script(Reply(text="One answer."))
    ended(session.ask(TASK))
    session.engine.close()
    equal(list(world.workspace.iterdir()), [], "files in the workspace")


@scenario("session")
def a_prompt_is_saved_before_it_is_sent(world):
    session = world.session()
    seen = []

    def look(request):
        seen.extend(readers.app_transcript(world.log_path(session.id)))
        return Reply(text="One answer.")

    world.script(look)
    ended(session.ask(TASK))
    equal(seen, [("user", TASK)], "the log when the model gets the request")


@scenario("session")
def cancelled_turn_in_the_log(world):
    session = world.session()
    world.script(Reply(text="A partial answer", hang=True))
    number = session.start(TASK)
    session.until_text("A partial")
    session.cancel()
    ended(session.finish(number, 5), "cancelled")
    records = world.records(session.id)
    check_order(records)
    kinds = [r["kind"] for r in records if r.get("turn") == 1 and r["kind"] != "item"]
    equal(kinds, ["turn_started", "turn_cancelling", "turn_interrupted"], "the turn")
    equal([r["reason"] for r in records if r["kind"] == "turn_interrupted"], ["cancel"], "the reason")
    stop = next(r["data"] for r in records if r.get("type") == "interruption")
    equal((stop["reason"], stop["partial_text"]), ("cancelled", "A partial answer"), "the partial answer")


def damaged(world, damage):
    chat = saved_chat(world, "answer zero", "answer one")
    path = world.log_path(chat)
    path.write_bytes(damage(path.read_bytes()))
    engine = world.engine()
    session = engine.load_session(chat)
    equal(session.text(), "answer zeroanswer one", "both answers are shown")
    world.script(Reply(text="answer two"))
    ended(session.ask(f"{FOLLOW} at last"))
    equal(talk(world.provider.requests[-1])[-5:], [("user", TASK), ("assistant", "answer zero"), ("user", f"{FOLLOW} number 1"), ("assistant", "answer one"), ("user", f"{FOLLOW} at last")], "the request holds the whole chat")
    equal(engine.close(), 0, "exit status")
    check_order(world.records(chat))
    equal(world.engine().load_session(chat).text(), "answer zeroanswer oneanswer two", "all answers after another start")


@scenario("session")
def torn_tail(world):
    damaged(world, lambda data: data + b'{"v":1,"seq":99,"ts":17')


@scenario("session")
def torn_tail_of_zeros(world):
    damaged(world, lambda data: data + bytes(300))


@scenario("session")
def last_line_cut_in_half(world):
    damaged(world, lambda data: data[:-20])


@scenario("session")
def last_line_without_its_newline(world):
    damaged(world, lambda data: data[:-1])


@scenario("session")
def damage_in_the_middle_is_not_hidden(world):
    chat = saved_chat(world, "answer zero", "answer one")
    path = world.log_path(chat)
    changed = path.read_bytes().replace(b"answer zero", b"answer 0ero")
    path.write_bytes(changed)
    engine = world.engine()
    params = {"sessionId": chat, "cwd": str(world.workspace), "mcpServers": []}
    equal(engine.refused("session/load", params, INTERNAL_ERROR)["message"], "Session could not be loaded", "the message")
    equal(path.read_bytes(), changed, "the damaged file stays as it is")
    world.script(Reply(text="a new chat works"))
    ended(engine.new_session().ask(TASK))


@scenario("session")
def lost_index(world):
    chat = saved_chat(world, "answer zero")
    (world.sessions / "index.jsonl").unlink()
    session = world.engine().load_session(chat)
    equal(session.text(), "answer zero", "the answer")
    world.script(Reply(text="answer one"))
    ended(session.ask(FOLLOW))
    expect(chat in readers.app_threads(world.sessions), "the chat is in the index again")


@scenario("session")
def torn_index(world):
    chat = saved_chat(world, "answer zero")
    path = world.sessions / "index.jsonl"
    path.write_bytes(path.read_bytes() + b'{"op":"put","id":"half')
    engine = world.engine()
    session = engine.new_session()
    world.script(Reply(text="answer one"))
    ended(session.ask(TASK))
    engine.close()
    rows = readers.app_threads(world.sessions)
    equal(set(rows), {chat, session.id}, "both chats are in the sidebar")


@scenario("session")
def kill_in_mid_turn(world):
    session = world.session()
    world.script(Reply(text="answer zero"), Reply(text="A partial answer", hang=True))
    ended(session.ask(TASK))
    session.start(FOLLOW)
    session.until_text("A partial")
    session.engine.kill()
    equal(readers.app_transcript(world.log_path(session.id))[-1], ("user", FOLLOW), "the prompt is on disk")
    engine = world.engine()
    again = engine.load_session(session.id)
    equal(again.text("user_message_chunk"), TASK + FOLLOW, "both prompts are shown")
    equal(again.text(), "answer zerovouy stopped before this turn finished", "the answers")
    world.script(Reply(text="answer two"))
    ended(again.ask("Please continue where that stopped"))
    request = talk(world.provider.requests[-1])
    equal(request[-1], ("user", "Please continue where that stopped"), "the new prompt")
    contains(request[-2][1], "<turn_aborted>", "the model hears that the turn was stopped")
    equal(engine.close(), 0, "exit status")
    records = world.records(session.id)
    check_order(records)
    equal([r["reason"] for r in records if r["kind"] == "turn_interrupted"], ["crash"], "the reason in the log")
    equal([r["turn"] for r in records if r["kind"] == "turn_committed"], [1, 3], "the finished turns")


@scenario("session", timeout=30)
def kill_at_many_moments(world):
    chat = saved_chat(world, "answer zero")
    for number in range(6):
        engine = world.engine()
        session = engine.load_session(chat)
        world.script(Reply(text=[f"word{n} " for n in range(20)], pace=0.004))
        session.start(f"{FOLLOW} number {number}")
        world.provider.wait_requests(number + 2)
        time.sleep(0.02 * number)
        engine.kill()
    engine = world.engine()
    session = engine.load_session(chat)
    for number in range(6):
        contains(session.text("user_message_chunk"), f"{FOLLOW} number {number}", "every prompt survives")
    world.script(Reply(text="the end is here"))
    ended(session.ask("Please finish this work for me now"))
    equal(engine.close(), 0, "exit status")
    check_order(world.records(chat))


@scenario("session")
def kill_while_a_tool_runs(world):
    session = world.session()
    session.set("mode", "full-access")
    world.script(Reply(calls=Call("shell", {"command": "echo started > mark; sleep 30"})))
    session.start("Run the slow command that is in the notes")
    world.eventually(lambda: (world.workspace / "mark").exists(), "the command to start")
    session.engine.kill()
    engine = world.engine()
    again = engine.load_session(session.id)
    world.script(Reply(text="I will not run it again."))
    ended(again.ask("Please go on with something else instead"))
    request = world.provider.requests[-1]
    calls = [c["id"] for m in request.messages for c in m.get("tool_calls") or []]
    results = [m["tool_call_id"] for m in request.messages if m["role"] == "tool"]
    equal(calls, results, "every call in the request has a result")


@scenario("session")
def two_engines_one_chat(world):
    first = world.engine()
    session = first.new_session()
    world.script(Reply(text="answer zero"))
    ended(session.ask(TASK))
    second = world.engine()
    params = {"sessionId": session.id, "cwd": str(world.workspace), "mcpServers": []}
    for method in ("session/load", "session/resume"):
        error = second.refused(method, params, INTERNAL_ERROR)
        equal(error["message"], "Session is busy", "the message")
        equal(error["data"]["_meta"]["vouy"]["holderPid"], first.pid, "who holds the chat")
    first.close()
    again = second.load_session(session.id)
    world.script(Reply(text="answer one"))
    ended(again.ask(FOLLOW))


@scenario("session")
def a_killed_engine_holds_nothing(world):
    first = world.engine()
    session = first.new_session()
    world.script(Reply(text="answer zero"))
    ended(session.ask(TASK))
    first.kill()
    equal(world.engine().load_session(session.id).text(), "answer zero", "the answer")


@scenario("session")
def closing_a_chat_lets_it_go(world):
    first = world.engine()
    session = first.new_session()
    world.script(Reply(text="answer zero"))
    ended(session.ask(TASK))
    session.close()
    equal(world.engine().load_session(session.id).text(), "answer zero", "another engine opens it")


@scenario("session", timeout=30)
def two_engines_side_by_side(world):
    sessions = [world.session() for _ in range(3)]
    world.provider.when(lambda request: True, lambda request: Reply(text=["The answer to ", request.user_text().rsplit("#", 1)[-1]]))
    for turn in range(5):
        started = [(s, s.start(f"Please work on this small task #{at}-{turn}")) for at, s in enumerate(sessions)]
        for session, number in started:
            ended(session.finish(number))
    for session in sessions:
        session.engine.close()
        check_order(world.records(session.id))
    index = world.index()
    rows = readers.app_threads(world.sessions)
    equal(set(rows), {s.id for s in sessions}, "every chat is in the index")
    for at, session in enumerate(sessions):
        equal(session.text(), "".join(f"The answer to {at}-{turn}" for turn in range(5)), "each chat got its own answers")
        equal([r for r in index if r["id"] == session.id][-1]["turns"], 5, "the number of turns")


@scenario("session")
def connection_changed_after_the_chat(world):
    chat = saved_chat(world, "answer zero")
    good = (world.home / ".vouy/settings.json").read_text()
    world.configure(base_url=world.provider.url + "/other")
    params = {"sessionId": chat, "cwd": str(world.workspace), "mcpServers": []}
    message = world.engine().refused("session/load", params, INVALID_REQUEST)["message"]
    contains(message, "This session's custom connection changed in ~/.vouy/settings.json", "the message")
    world.write_settings(good)
    equal(world.engine().load_session(chat).text(), "answer zero", "the answer after the change is taken back")


def fork(world, chat, **more):
    done = world.command("session", "fork", chat, **more)
    equal((done.returncode, done.stderr), (0, ""), "the fork command")
    found = re.fullmatch(r"\[session fork\] copied (\S+) to (\S+)\nhistory_turns: (\d+)\nresume: vouy --resume (\S+)\n", done.stdout)
    expect(found, "the output of the fork command", done.stdout)
    equal((found[1], found[4]), (chat, found[2]), "the ids in the output")
    return found[2], int(found[3])


@scenario("session")
def fork_a_chat(world):
    chat = saved_chat(world, "answer zero", "answer one")
    before = world.log_path(chat).read_bytes()
    copy, turns = fork(world, chat)
    equal(turns, 2, "the number of turns")
    equal(world.log_path(chat).read_bytes(), before, "the first chat stays as it is")
    records = world.records(copy)
    equal([r["seq"] for r in records], list(range(1, len(records) + 1)), "the sequence numbers")
    equal((records[0]["id"], records[0]["forked_from"]["id"]), (copy, chat), "the first record")
    rows = readers.app_threads(world.sessions)
    equal(rows[copy]["title"], rows[chat]["title"] + " (fork)", "the title")
    equal(rows[copy]["workspace"], str(world.workspace), "the folder")
    expect(rows[copy]["updated"] >= rows[chat]["updated"], "the copy is the newest", rows)
    engine = world.engine()
    session = engine.load_session(copy)
    equal(session.text(), "answer zeroanswer one", "the answers")
    world.script(Reply(text="answer in the copy"))
    ended(session.ask(FOLLOW))
    contains(world.provider.requests[-1].messages, "answer zero", "the model sees the history")
    engine.close()
    equal(world.log_path(chat).read_bytes(), before, "the first chat still stays as it is")


@scenario("session")
def fork_an_open_chat(world):
    session = world.session()
    world.script(Reply(text="answer zero"), Reply(text="answer one"))
    ended(session.ask(TASK))
    copy, turns = fork(world, session.id)
    equal(turns, 1, "the number of turns")
    ended(session.ask(FOLLOW))
    equal(world.engine().load_session(copy).text(), "answer zero", "the copy holds the first turn only")


@scenario("session")
def fork_a_missing_chat(world):
    done = world.command("session", "fork", "zzzzzzzzzzzz")
    equal((done.returncode, done.stdout, done.stderr), (1, "", "vouy session: record not found\n"), "the refusal")


def imported(world, chat, turns):
    folder = world.sessions / chat
    (folder / "blobs").mkdir(parents=True)
    (folder / "lock").touch()
    stamp = 1700000000000
    records = [{"kind": "session_created", "id": chat, "workspace": str(world.workspace), "role": "root", "host": "app"}]
    values = {"prefs": {"model": "vouy-import-default", "effort": "auto", "fast_mode": False}, "permissions": {"schema_version": 2, "next_generation": 1, "rules": []}, "language": "und"}
    records += [{"kind": "set", "key": key, "value": value} for key, value in values.items()]
    for number, (prompt, answer) in enumerate(turns, 1):
        records.append({"kind": "turn_started", "turn": number})
        records.append({"kind": "item", "turn": number, "type": "user", "data": {"text": prompt, "images": [], "work_id": None}})
        records.append({"kind": "item", "turn": number, "type": "assistant", "data": {"text": answer, "standalone_response": False}})
        records.append({"kind": "item", "turn": number, "type": "turn_end", "data": {"files": []}})
        records.append({"kind": "turn_committed", "turn": number})
    records += [{"kind": "set", "key": "title", "value": "An imported chat"}, {"kind": "closed"}]
    text = "".join(readers.sealed({"v": 1, "seq": number, "ts": stamp, **record}) for number, record in enumerate(records, 1))
    (folder / "log.jsonl").write_text(text)
    row = {"op": "put", "id": chat, "role": "root", "host": "app", "title": "An imported chat", "workspace": str(world.workspace), "origin": str(world.workspace), "created": stamp, "updated": stamp, "turns": len(turns), "opened": [0, 0, 0, 0, 0]}
    with open(world.sessions / "index.jsonl", "a") as index:
        index.write(readers.sealed(row))


@scenario("session")
def chat_imported_by_the_app(world):
    imported(world, "imp-claude-0123456789ab", [("Fix the token refresh", "It is fixed. 🎉"), ("Thank you", "Glad to help.")])
    engine = world.engine()
    listed = engine.ok("session/list", {})["sessions"]
    equal([(s["sessionId"], s["title"]) for s in listed], [("imp-claude-0123456789ab", "An imported chat")], "the list")
    session = engine.load_session("imp-claude-0123456789ab")
    equal(session.text(), "It is fixed. 🎉Glad to help.", "the answers")
    world.script(Reply(text="More help."))
    ended(session.ask(FOLLOW))
    contains(world.provider.requests[-1].messages, "Fix the token refresh", "the model sees the history")
    engine.close()
    records = world.records(session.id)
    equal([r["seq"] for r in records], list(range(1, len(records) + 1)), "the sequence numbers")


@scenario("session")
def chat_deleted_by_the_app(world):
    first, second = saved_chat(world, "answer zero"), saved_chat(world, "answer one")
    with open(world.sessions / "index.jsonl", "a") as index:
        index.write(readers.sealed({"op": "del", "id": first, "ts": int(time.time() * 1000)}))
    for path in sorted((world.sessions / first).rglob("*"), reverse=True):
        path.rmdir() if path.is_dir() else path.unlink()
    (world.sessions / first).rmdir()
    engine = world.engine()
    equal([s["sessionId"] for s in engine.ok("session/list", {})["sessions"]], [second], "the list")
    engine.refused("session/load", {"sessionId": first, "cwd": str(world.workspace), "mcpServers": []}, INVALID_PARAMS)
    engine.close()
    equal(set(readers.app_threads(world.sessions)), {second}, "the sidebar")


def relay(world, protocol, order):
    make_file(world)
    world.configure(protocol)
    engine = world.engine(other=order[0])
    session = engine.new_session()
    world.script(Reply(reasoning="I need the file.", text="Reading it. ", calls=Call("read_file", {"path": "a.txt"}), usage={"input": 100, "output": 9}), Reply(text="It says alpha. 🎉", usage={"input": 120, "output": 5}))
    ended(session.ask(TASK))
    ended_answers = ["Reading it. ", "It says alpha. 🎉"]
    equal(engine.close(), 0, "exit status of the first engine")
    for number, other in enumerate(order[1:], 1):
        engine = world.engine(other=other)
        listed = engine.ok("session/list", {})["sessions"]
        equal([s["sessionId"] for s in listed], [session.id], f"the list of engine {number + 1}")
        again = engine.load_session(session.id)
        equal(again.text(), "".join(ended_answers), f"the answers shown by engine {number + 1}")
        tool = again.tools()[0]
        equal((tool["toolCallId"], tool["name"], tool["status"]), ("call_1", "read_file", "completed"), f"the call shown by engine {number + 1}")
        world.script(Reply(text=f"Answer {number} from the relay."))
        ended(again.ask(f"{FOLLOW} number {number}"))
        ended_answers.append(f"Answer {number} from the relay.")
        messages = world.provider.requests[-1].messages
        for part in ("alpha", "beta", TASK, *ended_answers[:-1]):
            contains(messages, part, f"the model of engine {number + 1} sees the history")
        equal(engine.close(), 0, f"exit status of engine {number + 1}")
        records = world.records(session.id)
        check_order(records)
        equal([r["turn"] for r in records if r["kind"] == "turn_committed"], list(range(1, number + 2)), "the finished turns")
    equal(list(readers.app_threads(world.sessions)), [session.id], "the sidebar")


NAMES = {PROTOCOLS[0]: "chat", PROTOCOLS[1]: "responses", PROTOCOLS[2]: "anthropic"}
for chosen in PROTOCOLS:
    def there_and_back(world, protocol=chosen):
        relay(world, protocol, (False, True, False))

    def back_and_there(world, protocol=chosen):
        relay(world, protocol, (True, False, True))

    there_and_back.__name__ = f"interop_this_other_this_{NAMES[chosen]}"
    back_and_there.__name__ = f"interop_other_this_other_{NAMES[chosen]}"
    scenario("session", interop=True)(there_and_back)
    scenario("session", interop=True)(back_and_there)


def crash_and_hand_over(world, first):
    engine = world.engine(other=first)
    session = engine.new_session()
    world.script(Reply(text="A partial answer", hang=True))
    session.start(TASK)
    session.until_text("A partial")
    engine.kill()
    engine = world.engine(other=not first)
    again = engine.load_session(session.id)
    equal(again.text("user_message_chunk"), TASK, "the prompt survives")
    world.script(Reply(text="answer one"))
    ended(again.ask(FOLLOW))
    engine.close()
    check_order(world.records(session.id))
    world.engine(other=first).load_session(session.id)


@scenario("session", interop=True)
def interop_after_a_crash_of_this(world):
    crash_and_hand_over(world, False)


@scenario("session", interop=True)
def interop_after_a_crash_of_the_other(world):
    crash_and_hand_over(world, True)


@scenario("session", interop=True)
def interop_shared_lock(world):
    for first in (False, True):
        holder = world.engine(other=first)
        session = holder.new_session()
        world.script(Reply(text="answer zero"))
        ended(session.ask(TASK))
        params = {"sessionId": session.id, "cwd": str(world.workspace), "mcpServers": []}
        error = world.engine(other=not first).refused("session/load", params, INTERNAL_ERROR)
        equal(error["message"], "Session is busy", "the message")
        equal(error["data"]["_meta"]["vouy"]["holderPid"], holder.pid, "who holds the chat")
        holder.close()


@scenario("session", interop=True)
def interop_fork(world):
    for first in (False, True):
        chat = saved_chat(world, "answer zero", engine=world.engine(other=first))
        copy, turns = fork(world, chat, other=not first)
        equal(turns, 1, "the number of turns")
        equal(world.engine(other=first).load_session(copy).text(), "answer zero", "the answers in the copy")


@scenario("session", interop=True)
def interop_same_records(world):
    make_file(world)
    shapes = []
    for other in (False, True):
        engine = world.engine(other=other)
        session = engine.new_session()
        world.script(Reply(text="Reading it. ", calls=Call("read_file", {"path": "a.txt"}), usage={"input": 100, "output": 9}), Reply(text="It says alpha.", usage={"input": 120, "output": 5}))
        ended(session.ask(TASK))
        engine.close()
        shape = {}
        for record in world.records(session.id):
            name = record.get("type") or f"{record['kind']}:{record.get('key', '')}"
            fields = set(record) | {f"data.{key}" for key in record.get("data", {})}
            shape.setdefault(name, set()).update(fields)
        shapes.append({name: sorted(fields) for name, fields in shape.items()})
    for name in sorted(set(shapes[0]) | set(shapes[1])):
        equal(shapes[0].get(name), shapes[1].get(name), f"the fields of {name} in this engine and in the other")
