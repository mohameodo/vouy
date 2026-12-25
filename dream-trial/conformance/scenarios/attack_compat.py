from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import TASK, open_session, place
from .attack_data import chat_with_a_compaction_in_mid_turn, picture, reopen
from .compaction import is_notes, notes, rounds

LIVE = "Write the compaction notes for the turns of the conversation above"


def last_words(request):
    content = request.messages[-1].get("content")
    return content if isinstance(content, str) else "".join(part.get("text", "") for part in content or [])


def is_live(request):
    return LIVE in last_words(request)


def full_chat(world, answer):
    world.configure(model={"context_window": 40000})
    place(world, {"a.txt": "one\n"})
    world.provider.when(is_live, answer)
    world.provider.when(is_notes, notes)
    session = open_session(world, "full-access")
    rounds(world, session, 12, size=3000)
    return session


@scenario("attack", timeout=60)
def the_live_conversation_is_summarized_first(world):
    full_chat(world, notes)
    requests = world.provider.requests
    places = [n for n, request in enumerate(requests) if is_live(request)]
    expect(places, "the notes are asked for after the live conversation")
    for request in filter(is_notes, requests):
        contains(request.user_text(), "Your notes on the turns above left some out.", "a copy is sent only for what is missing")
    asked, before = requests[places[0]], requests[places[0] - 1]
    after = next(r for r in requests[places[0] + 1:] if not is_notes(r))
    equal(asked.messages[:len(before.messages)], before.messages, "the start is the request before it, which the provider has cached")
    equal(asked.tools, before.tools, "the tools stay the same too")
    contains(after.body, "looked at the file for round 1.", "the notes count")
    lacks(after.body, LIVE, "the question for notes is not kept")


@scenario("attack", timeout=60)
def a_bad_live_summary_is_asked_for_again(world):
    full_chat(world, Reply(calls=Call("read_file", {"path": "a.txt"}, id="bad")))
    requests = world.provider.requests
    places = [n for n, request in enumerate(requests) if is_live(request)]
    expect(places, "the notes are asked for after the live conversation")
    expect(is_notes(requests[places[0] + 1]), "then with a copy of the conversation")
    contains(requests[places[0] + 2].body, "looked at the file for round 1.", "the good notes count")


def chat_with_a_compacted_picture(world, first_engine):
    world.configure(model={"supports_vision": True})
    place(world, {"a.txt": "one\n"})
    world.provider.when(is_notes, notes)
    session = world.engine(other=first_engine).new_session()
    session.set("mode", "full-access")

    def look(number):
        world.script(Reply(text=f"seen {number}"))
        session.ask([{"type": "text", "text": f"{TASK} with picture {number}"}, picture(number * 60)])

    look(1)
    rounds(world, session, 5)
    look(2)
    equal(session.ask("/compact")["stopReason"], "end_turn", "the chat is compacted")
    look(3)
    session.engine.close()
    return session.id


def pictures_saved(world, chat):
    return [entry["id"] for r in world.records(chat) if r.get("type") == "user" for entry in r["data"]["images"]]


@scenario("attack", timeout=60)
def picture_numbers_go_on_after_a_compaction(world):
    chat = chat_with_a_compacted_picture(world, False)
    equal(pictures_saved(world, chat), [1, 2, 3], "the numbers in the log")
    reopen(world, chat, other=False)
    body = world.provider.requests[-1].user_text()
    for number in (2, 3):
        contains(body, f"[Image #{number} (image/png) is saved at ", "the saved place of a picture")
        contains(body, f"with picture {number}\n[Image #{number}]", "its number in the prompt")
    lacks(body, "[Image #1 (image/png)", "the picture that is gone")


@scenario("attack", timeout=60, interop=True)
def interop_compacted_pictures(world):
    reopen(world, chat_with_a_compacted_picture(world, False), other=True)


@scenario("attack", timeout=60, interop=True)
def interop_compacted_pictures_of_the_other_engine(world):
    chat = chat_with_a_compacted_picture(world, True)
    reopen(world, chat, other=False)
    body = world.provider.requests[-1].user_text()
    for number in (2, 3):
        contains(body, f"with picture {number}\n[Image #{number}]", "the number in the prompt")
        contains(body, f"[Image #{number} (image/png) is saved at ", "the saved place of a picture")


@scenario("attack", timeout=60, interop=True)
def interop_chat_goes_back_and_forth_after_a_compaction_in_mid_turn(world):
    chat, _, _ = chat_with_a_compaction_in_mid_turn(world)
    for number, other in enumerate((True, False, True)):
        reopen(world, chat, other=other, question=f"Please go on with part {number}")
    contains(world.provider.requests[-1].body, "Please go on with part 1", "the turns of both engines are there")


def handed_back(world, prompt, change=None):
    place(world, {".agents/skills/demo/SKILL.md": "---\nname: demo\ndescription: a demo skill\n---\nDo the demo.\n"})
    world.provider.when(is_notes, notes)
    session = open_session(world, "full-access")
    if change:
        rounds(world, session, 2)
        session.ask("/compact")
        change(session)
    world.script(Reply(text="done"))
    session.ask(prompt)
    session.engine.close()
    kinds = [r.get("type") for r in world.records(session.id)]
    expect("context_note" in kinds, "the turn has a note")
    reopen(world, session.id, other=True)


@scenario("attack", interop=True)
def interop_a_chat_that_starts_with_a_skill(world):
    handed_back(world, "Please use $demo for this work")


@scenario("attack", interop=True)
def interop_a_changed_mode_after_a_compaction(world):
    handed_back(world, TASK, lambda session: session.set("mode", "ask"))
