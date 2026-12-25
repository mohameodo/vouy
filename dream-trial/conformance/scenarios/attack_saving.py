import shutil

from lib import Call, Reply, contains, equal, expect, scenario

from .attack_data import TASK


def steered(world):
    session = world.session()
    world.script(Reply(text="working on it", hang=True))
    number = session.start(TASK)
    session.until_text("working")
    session.engine.start("session/prompt", {"sessionId": session.id, "prompt": [{"type": "text", "text": "Also fix the beta part"}], "_meta": {"vouy": {"steer": True}}})
    world.eventually(lambda: b"input_accepted" in world.log_path(session.id).read_bytes(), "the engine saves the message")
    return session, number


def withdrawn(world, session):
    return [r["kind"] for r in world.records(session.id) if r["kind"].startswith("input_")]


@scenario("attack")
def an_undelivered_message_comes_back_once_after_a_close(world):
    session, _ = steered(world)
    session.engine.close()
    engine = world.engine()
    contains(engine.load_session(session.id).text(), "1 prompt you sent before vouy stopped was not delivered:\n\nAlso fix the beta part", "the message comes back")
    engine.close()
    equal(withdrawn(world, session), ["input_accepted", "input_withdrawn"], "the message is settled in the log")
    expect("beta part" not in world.engine().load_session(session.id).text(), "the message comes back only once")


@scenario("attack")
def an_undelivered_message_is_settled_after_a_cancel(world):
    session, number = steered(world)
    session.cancel()
    session.engine.response(number)
    session.engine.close()
    equal(withdrawn(world, session), ["input_accepted", "input_withdrawn"], "the message is settled in the log")


@scenario("attack", timeout=30)
def an_interrupted_child_is_reported_once(world):
    world.provider.when(lambda request: any(line.startswith("BRIEF") for line in request.user_text().split("\n")), Reply(text="half of a report", hang=True))
    session = world.session()
    session.set("mode", "full-access")
    world.script(Reply(calls=Call("subagent", {"action": "message", "agent": "ann", "message": "BRIEF: look"}, id="s0")), Reply(text="waiting for ann"))
    session.start(TASK)
    session.until_text("waiting for ann")
    world.provider.wait_requests(3)
    session.engine.kill()
    counts = []
    for _ in range(2):
        engine = world.engine()
        again = engine.load_session(session.id)
        before = len(world.provider.requests)
        world.provider.replies.clear()
        world.script(*[Reply(text="fine")] * 3)
        again.ask("Please go on with it now")
        counts.append(len(world.provider.requests) - before)
        engine.close()
    equal(counts, [2, 1], "one more request for the report, and only once")


@scenario("attack")
def a_chat_without_its_folder_says_so(world):
    session = world.session()
    world.script(Reply(text="fine"))
    session.ask(TASK)
    session.engine.close()
    shutil.rmtree(world.workspace)
    contains(world.engine().load_session(session.id).text(), f"{world.workspace} no longer exists", "the person hears that the folder is gone")


@scenario("attack")
def a_chat_with_damaged_outputs_is_not_copied(world):
    (world.workspace / "big.txt").write_text("line of words\n" * 60000)
    session = world.session()
    session.set("mode", "full-access")
    world.script(Reply(calls=Call("shell", {"action": "run", "command": "cat big.txt"}, id="r0")), Reply(text="done"))
    session.ask(TASK)
    session.engine.close()
    equal(world.command("session", "fork", session.id).returncode, 0, "a whole chat is copied")
    folder = world.log_path(session.id).parent / "blobs"
    copies = [entry for entry in world.sessions.iterdir() if (entry / "blobs").is_dir() and entry.name != session.id]
    equal(sorted(entry.name for entry in (copies[0] / "blobs").iterdir()), sorted(entry.name for entry in folder.iterdir()), "the saved outputs of the copy")
    saved = sorted(folder.iterdir())[0]
    kept = saved.read_bytes()
    saved.chmod(0o600)
    saved.write_bytes(b"?" + kept[1:])
    for state in ("changed", "missing"):
        result = world.command("session", "fork", session.id)
        equal(result.returncode, 1, f"the copy of a chat with a {state} output fails")
        contains(result.stderr, f"session {session.id} is corrupt; run `vouy session recover {session.id}`", "the person hears why")
        saved.unlink(missing_ok=True)


@scenario("attack")
def a_chat_that_can_not_be_recovered_says_so(world):
    session = world.session()
    world.script(Reply(text="fine"))
    session.ask(TASK)
    session.engine.close()
    path = world.log_path(session.id)
    for damaged in (b"garbage" + path.read_bytes(), b""):
        path.write_bytes(damaged)
        result = world.command("session", "recover", session.id)
        equal(result.returncode, 1, "the command fails")
        expect("run `vouy session recover" not in result.stderr, "the person is not sent to the same command", result.stderr)
