import base64
import json
import resource
import struct
import zlib

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from .compaction import is_notes, notes, rounds

TASK = "Please work on the long task in this folder"
LINES = "".join(f"pear number {n} of many\n" for n in range(1800))


def chat_with_a_compaction_in_mid_turn(world):
    world.configure(model={"context_window": 40000})
    (world.workspace / "a.txt").write_text(LINES)
    world.provider.when(is_notes, notes)
    session = world.session()
    session.set("mode", "full-access")
    rounds(world, session, 2)
    steps = [Reply(text=f"step {n} ", calls=Call("read_file", {"path": "a.txt", "start_line": 1 + n * 20, "line_count": 700}, id=f"m{n}")) for n in range(8)]
    world.script(*steps, Reply(text="all steps done"))
    equal(session.ask(f"{TASK} in many steps", timeout=40)["stopReason"], "end_turn", "the turn ends")
    session.engine.close()
    records = world.records(session.id)
    places = [n for n, r in enumerate(records) if r["kind"] == "compacted"]
    expect(places and records[places[0]].get("turn") == 3, "the chat was compacted in the middle of its third turn")
    return session.id, records, places[0]


def reopen(world, chat, other, question="Please go on after the reload"):
    engine = world.engine(other=other)
    session = engine.load_session(chat)
    world.provider.replies.clear()
    world.script(Reply(text="it goes on"))
    equal(session.ask(question)["stopReason"], "end_turn", "the next turn ends")
    engine.close()


@scenario("attack", timeout=60)
def log_of_a_compaction_in_mid_turn(world):
    _, records, place = chat_with_a_compaction_in_mid_turn(world)
    late = [r["seq"] for r in records[place:] if r.get("type") == "runtime_context"]
    equal(late, [], "no runtime context in the middle of a turn")


@scenario("attack", timeout=60, interop=True)
def interop_compaction_in_mid_turn(world):
    chat, _, _ = chat_with_a_compaction_in_mid_turn(world)
    reopen(world, chat, other=True)


def picture(red):
    def part(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    rows = (b"\0" + bytes([red, 0, 0] * 2)) * 2
    whole = b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0)) + part(b"IDAT", zlib.compress(rows)) + part(b"IEND", b"")
    return {"type": "image", "mimeType": "image/png", "data": base64.b64encode(whole).decode()}


def chat_with_two_pictures(world):
    world.configure(model={"supports_vision": True})
    session = world.session()
    for number in range(2):
        world.script(Reply(text=f"answer {number}"))
        session.ask([{"type": "text", "text": f"Look at this picture with number {number}"}, picture(number * 90)])
    session.engine.close()
    return session.id


@scenario("attack")
def pictures_have_their_own_numbers(world):
    chat = chat_with_two_pictures(world)
    numbers = [entry["id"] for r in world.records(chat) if r.get("type") == "user" for entry in r["data"]["images"]]
    equal(numbers, [1, 2], "the numbers of the pictures in the log")


@scenario("attack", interop=True)
def interop_two_pictures(world):
    reopen(world, chat_with_two_pictures(world), other=True, question="Which of the pictures is red now")


@scenario("attack")
def a_message_that_was_not_delivered_comes_back(world):
    session = world.session()
    world.script(Reply(text="working on it", hang=True))
    session.start(TASK)
    session.until_text("working")
    session.engine.start("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "Also fix the beta part"}], "_meta": {"vouy": {"steer": True}}})
    world.eventually(lambda: b"input_accepted" in world.log_path(session.id).read_bytes(), "the engine saves the message")
    session.engine.kill()
    again = world.engine().load_session(session.id)
    contains(again.text(), "Also fix the beta part", "the person gets the message back")


@scenario("attack", timeout=30)
def a_killed_child_is_reported(world):
    world.provider.when(lambda request: any(line.startswith("BRIEF") for line in request.user_text().split("\n")), Reply(text="half of a report", hang=True))
    session = world.session()
    session.set("mode", "full-access")
    world.script(Reply(calls=Call("subagent", {"action": "message", "agent": "ann", "message": "BRIEF: look"}, id="s0")), Reply(text="waiting for ann"))
    session.start(TASK)
    session.until_text("waiting for ann")
    world.provider.wait_requests(3)
    session.engine.kill()
    again = world.engine().load_session(session.id)
    world.script(*[Reply(text="fine")] * 3)
    again.ask("Please go on with it now")

    def told():
        return any('\\"outcome\\":\\"interrupted\\"' in json.dumps(r.messages) for r in world.provider.requests[3:])

    world.eventually(told, "the model to hear that the work of ann was interrupted")


@scenario("attack", timeout=30)
def a_turn_that_can_not_be_saved_stops(world):
    world.engine_command = ["bash", "-c", "trap '' XFSZ; exec \"$@\"", "engine", *world.engine_command]
    session = world.session()
    session.set("mode", "full-access")

    def step(request):
        number = len(world.provider.requests)
        if number == 3:
            size = world.log_path(session.id).stat().st_size
            resource.prlimit(session.engine.pid, resource.RLIMIT_FSIZE, (size + 10, resource.RLIM_INFINITY))
        if number > 8:
            return Reply(text="all files are written")
        return Reply(text=f"step {number} ", calls=Call("write_file", {"path": f"f{number}.txt", "content": f"new {number}"}, id=f"w{number}"))

    world.provider.when(lambda request: True, step)
    answer = session.engine.call("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": TASK}]}, timeout=20)
    made = sorted(entry.name for entry in world.workspace.iterdir())
    expect(len(made) <= 3, "no more files are changed when the chat can not be saved", made)
    lacks(session.text(), "all files are written", "the turn does not go on")
    expect("error" in answer, "the person hears that the chat is not saved", answer)


@scenario("attack")
def title_of_a_chat_killed_in_its_first_turn(world):
    session = world.session()
    world.script(Reply(text="half an answer", hang=True))
    session.start("Alpha beta gamma delta epsilon first")
    session.until_text("half")
    session.engine.kill()
    engine = world.engine()
    again = engine.load_session(session.id)
    world.script(Reply(text="fine"))
    again.ask("Zeta eta theta iota kappa second")
    titles = [entry["title"] for entry in engine.ok("session/list", {})["sessions"]]
    equal(titles, ["Alpha beta gamma delta epsilon first"], "the chat is named after its first prompt")
