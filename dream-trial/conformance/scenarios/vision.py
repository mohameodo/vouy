import base64
import json

from lib import Call, Reply, contains, equal, lacks, scenario

from .routes import PNG, TASK, ready

SEEN = json.dumps({"images": [{"image_id": 1, "status": "ok", "summary": "A dot", "visible_text": ["hey"], "details": []}]})
LIST = "<available_images>\\n[Image #1]\\n</available_images>"


def picture():
    return {"type": "image", "mimeType": "image/png", "data": PNG}


def words(text=TASK):
    return {"type": "text", "text": text}


def looks(request):
    return "Extract only factual visual evidence" in request.raw.decode()


def look(id, **arguments):
    return Reply(calls=Call("vision", arguments, id=id))


def blind(world, model="alibaba/qwen-4", mode="full-access", reader=None):
    routes, session = ready(world, "gateway", model)
    session.set("mode", mode)
    (world.workspace / "p.png").write_bytes(base64.b64decode(PNG))
    (world.workspace / "t.png").write_text("not a picture")
    world.provider.when(looks, reader or Reply(text=SEEN))
    return session


def prompt(session, *blocks):
    engine = session.engine
    return engine.response(engine.start("session/prompt", {"sessionId": session.id, "prompt": list(blocks)}), 20)


def turns(world):
    return [r for r in world.provider.requests if TASK in r.raw.decode() and not looks(r) and r.tools]


def readers(world):
    return [r for r in world.provider.requests if looks(r)]


def results(world):
    found = {}
    for message in turns(world)[-1].body["prompt"]:
        if message["role"] != "tool":
            continue
        for part in message["content"]:
            found[part["toolCallId"]] = part["output"]["value"]
    return found


@scenario("vision", timeout=30)
def a_blind_model_looks_through_another(world):
    session = blind(world)
    world.provider.script(look("v1", image_ids=[1], focus="what is it"), Reply(text="Done"))
    equal(prompt(session, words(), picture())["result"]["stopReason"], "end_turn", "the end")
    first, second = turns(world)[:2]
    equal((first.tools, first.body["toolChoice"]), (["vision"], {"type": "required"}), "the first request")
    contains(first.raw.decode(), LIST, "the names of the pictures")
    lacks(first.raw.decode(), PNG[:40], "the picture itself")
    equal((second.tools[-1], second.body["toolChoice"]), ("vision", {"type": "auto"}), "the next request")
    asked = readers(world)[0]
    equal(asked.headers.get("ai-language-model-id"), "google/gemini-2.5-flash", "who looks")
    contains(asked.raw.decode(), "Focus:\\nwhat is it\\n\\nRequested images:\\n- image_id=1 media_type=image/png\\n", "the question")
    form = asked.body["responseFormat"]
    equal((form["type"], form["name"], form["schema"]["properties"]["images"]["maxItems"]), ("json", "vouy_vision_evidence", 1), "the form of the answer")
    equal((asked.tools, asked.body["toolChoice"], "maxOutputTokens" in asked.body), ([], {"type": "none"}, False), "nothing else is asked")
    equal(json.loads(results(world)["v1"]), json.loads(SEEN), "what the model reads")


@scenario("vision", timeout=30)
def a_file_is_looked_at_and_never_sent(world):
    session = blind(world)
    world.provider.script(look("v1", paths=["p.png"], focus="q"), Reply(calls=Call("read_file", {"path": "p.png"}, id="r1")), Reply(text="Done"))
    prompt(session, words())
    equal(json.loads(results(world)["v1"]), json.loads(SEEN), "the file")
    contains(results(world)["r1"], "this model receives image input through the vision tool, not inline", "the note")
    lacks(turns(world)[-1].raw.decode(), PNG[:40], "the picture itself")


@scenario("vision", timeout=30)
def the_look_may_not_be_skipped(world):
    session = blind(world)
    world.provider.script(Reply(text="I did not look."))
    equal(prompt(session, words(), picture())["error"]["code"], -32603, "the end")


@scenario("vision", timeout=30)
def looks_that_fail_say_why(world):
    session = blind(world)
    world.provider.script(
        look("a", image_ids=[7], focus="x"), look("b", image_ids=[0], focus="x"), look("c", image_ids=[1], focus=" "), look("d", image_ids=[1], paths=["p.png"], focus="q"),
        look("e", paths=["none.png"], focus="x"), look("f", paths=["t.png"], focus="x"), look("g", paths=["p.png", "./p.png"], focus="q"), look("h", image_ids=[1], paths=[], focus="q"), Reply(text="ok"))
    prompt(session, words())
    said = results(world)
    contains(said["a"], "UnauthorizedImageId", "a number nobody attached")
    contains(said["b"], "InvalidImageId. Image ids are positive integers.", "zero")
    contains(said["c"], "EmptyFocus", "no focus")
    contains(said["d"], "InvalidVisionRequest", "two sources")
    contains(said["e"], "Path not found", "no such file")
    contains(said["f"], "UnsupportedImageType", "not a picture")
    contains(said["g"], "two paths resolve to the same file", "one file twice")
    contains(said["h"], "UnauthorizedImageId", "an unused source")
    equal(len(readers(world)), 0, "nobody was asked")


@scenario("vision", timeout=30)
def an_outage_and_a_bad_answer(world):
    down = [True]
    session = blind(world, reader=lambda r: Reply(status=400, body={"error": {"message": "no", "type": "invalid_request_error"}}) if down[0] else Reply(text="hello"))
    world.provider.script(look("v1", image_ids=[1], focus="x"), Reply(text="ok"))
    prompt(session, words(), picture())
    contains(results(world)["v1"], '"code":"vision_unavailable"', "the outage")
    contains(turns(world)[-1].raw.decode(), "None of the requested images were read by Vision.", "the remark")
    equal(len(readers(world)), 1, "an outage is not asked again")
    down[0] = False
    world.provider.script(look("v2", image_ids=[1], focus="x"), Reply(text="ok"))
    prompt(session, words())
    contains(results(world)["v2"], '"code":"provider_response_invalid"', "the bad answer")
    equal(len(readers(world)), 3, "a bad answer is asked for once more")


@scenario("vision", timeout=30)
def an_unlisted_model_may_recover(world):
    session = blind(world, model="nobody/knows")
    equal(prompt(session, words(), picture())["error"]["code"], -32602, "pictures")
    world.provider.script(Reply(calls=Call("read_file", {"path": "p.png"}, id="r1")), Reply(text="ok"))
    prompt(session, words())
    contains(results(world)["r1"], "could not confirm image input support for this model", "the note")
    lacks(turns(world)[-1].tools, "vision", "the tools")


OVER = {}


def shape(protocol, field):
    def run(world):
        world.configure(protocol, model={"supports_vision": False}, vision_model="small/eyes", tool_choice_mode="send")
        session = world.session()
        session.set("mode", "full-access")
        world.provider.when(looks, Reply(text=SEEN) if protocol != "anthropic-messages" else Reply(calls=Call("vouy_vision_evidence", json.loads(SEEN), id="e1")))
        world.provider.script(look("v1", image_ids=[1], focus="x"), Reply(text="ok"))
        equal(prompt(session, words(), picture())["result"]["stopReason"], "end_turn", "the end")
        asked = readers(world)[0]
        equal(asked.body["model"], "small/eyes", "who looks")
        contains(json.dumps(asked.body[field]), "vouy_vision_evidence", "the form of the answer")
        first = turns(world)[0]
        equal((first.tools, first.body["tool_choice"]), (["vision"], {"type": "any"} if protocol == "anthropic-messages" else "required"), "the first request")
        contains(turns(world)[-1].raw.decode(), "A dot", "what the model reads")
    run.__name__ = "looks_over_" + protocol.replace("-", "_").replace(".", "_")
    OVER[protocol] = run
    scenario("vision", timeout=30)(run)


shape("openai-chat-completions", "response_format")
shape("openai-responses", "text")
shape("anthropic-messages", "tools")
