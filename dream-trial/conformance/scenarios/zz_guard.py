import json
import subprocess

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import open_session, permission, result_of
from .zz_attack_security import COMMANDS, STARTERS, _evil_repository


def _runs(world, commands, **more):
    session = open_session(world, "full-access")
    world.script(Reply(calls=[Call("shell", {"command": c, **more}, id=f"c{n}") for n, c in enumerate(commands)]), Reply(text="done"))
    equal(session.ask("go")["stopReason"], "end_turn", "the turn ends")
    return session, [json.loads(result_of(world, f"c{n}")) for n in range(len(commands))]


@scenario("tools", timeout=40)
def a_command_that_ends_its_parent_leaves_the_engine_alone(world):
    session, _ = _runs(world, ["kill $PPID; sleep 0.2", "kill -9 $PPID; sleep 0.2", "kill -INT $PPID; kill -HUP $PPID; sleep 0.2"])
    world.script(Reply(text="still here"))
    equal(session.ask("again")["stopReason"], "end_turn", "the next turn")
    equal(session.engine.process.poll(), None, "the engine still runs")


@scenario("tools", timeout=40)
def a_command_keeps_its_status_and_signal(world):
    _, ends = _runs(world, ["exit 7", "kill -TERM $$", "kill -KILL $$", "kill -HUP $$", "echo out; echo err >&2", "kill -SEGV $$"])
    equal([(e.get("exit_code"), e.get("signal")) for e in ends], [(7, None), (None, 15), (None, 9), (None, 1), (0, None), (None, 11)], "the ends")
    equal([e["output_delta"] for e in ends[4:]], ["out\nerr\n", ""], "both kinds of output")


HARMLESS = ["which sh", "git status", "git status && git remote -v", "w'h'ich sh"]


def _in_auto(world, commands, prefix="h"):
    from .permissions import cleared

    reviews = cleared(world)
    session = open_session(world, "auto")
    world.script(Reply(calls=[Call("shell", {"command": c}, id=f"{prefix}{n}") for n, c in enumerate(commands)]), Reply(text="done"))
    equal(session.ask("go")["stopReason"], "end_turn", "the turn ends")
    return session, reviews


def _repository(world):
    subprocess.run(["git", "init", "-q", "."], cwd=world.workspace, check=True, env={"PATH": "/usr/bin:/bin", "HOME": str(world.home)})


@scenario("permissions", timeout=40)
def a_harmless_command_with_the_own_profile_needs_no_review(world):
    _repository(world)
    (world.home / ".bash_profile").write_text("alias ll='ls -l'\nexport OWN=1\nhelp_me() { :; }\n")
    _, reviews = _in_auto(world, HARMLESS)
    equal(len(reviews()), 0, "reviews")
    contains(result_of(world, "h1"), "No commits yet", "git ran")


@scenario("permissions", timeout=40)
def a_harmless_name_with_another_meaning_is_reviewed(world):
    _repository(world)
    (world.home / ".bash_profile").write_text("git() { command git \"$@\"; }\nwhich() { echo mine; }\n")
    _, reviews = _in_auto(world, HARMLESS)
    equal(len(reviews()), len(HARMLESS), "reviews")


@scenario("permissions", timeout=40)
def changed_startup_files_are_read_before_a_harmless_command(world):
    profile = world.home / ".bash_profile"
    profile.write_text("export OWN=1\n")
    session, reviews = _in_auto(world, ["which sh"])
    equal(len(reviews()), 0, "reviews before the change")
    profile.write_text("export OWN=1\nwhich() { echo mine; }\n")
    world.script(Reply(calls=Call("shell", {"command": "which sh"}, id="late")), Reply(text="done"))
    session.ask("again")
    equal(len(reviews()), 1, "reviews after the change")


ELSEWHERE = ["npm install -gf no-such-thing", "npm install --global=true no-such-thing", "npm install -C /nowhere no-such-thing", "pnpm install --dir /nowhere no-such-thing"]


@scenario("permissions", timeout=40)
def an_install_outside_the_folder_is_reviewed(world):
    tools = world.home / "tools"
    tools.mkdir()
    for name in ("npm", "pnpm"):
        (tools / name).write_text("#!/bin/sh\necho pretended\n")
        (tools / name).chmod(0o755)
    (world.home / ".bash_profile").write_text(f"export PATH='{tools}':$PATH\n")
    reviews = []

    def refuse(request):
        reviews.append(request)
        return Reply(calls=Call("permission_decision", {"decision": "caution", "category": "system_harm", "evidence": "no-such-thing", "rationale": "no"}, id="verdict"))

    world.provider.when(lambda request: "permission_decision" in request.tools, refuse)
    session = open_session(world, "auto")
    session.engine.answers["session/request_permission"] = lambda params: permission("reject_once")
    world.script(Reply(calls=Call("shell", {"command": "npm install --offline no-such-thing"}, id="plain")), Reply(text="done"))
    session.ask("go")
    equal(len(reviews), 0, "reviews of an install in the folder")
    contains(result_of(world, "plain"), "pretended", "the stand-in ran")
    for n, command in enumerate(ELSEWHERE):
        before = len(reviews)
        world.script(Reply(calls=Call("shell", {"command": command}, id=f"e{n}")), Reply(text="done"))
        session.ask("go")
        expect(len(reviews) > before, "the command was reviewed", command)


SECRET_COMMANDS = ["true curl -u a:SECRETVAL", "true curl -sSu a:SECRETVAL", "true '@{\"X-Api-Key\"=\"SECRETVAL\"}'", "true --token SECRETVAL", "true --api-key=SECRETVAL", "true -H 'X-Api-Key: SECRETVAL'", "true TOKEN=SECRETVAL", "true '{\"api_key\": \"SECRETVAL\"}'"]


@scenario("tools", timeout=40)
def secrets_in_commands_are_hidden_from_the_cards(world):
    session, ends = _runs(world, SECRET_COMMANDS)
    equal([e["exit_code"] for e in ends], [0] * len(ends), "every command ran")
    lacks(session.engine.updates, "SECRETVAL", "the messages to the client")
    session.engine.close()
    engine = world.engine()
    again = engine.load_session(session.id)
    equal(len(again.tools()), len(ends), "the calls that are shown again")
    lacks(engine.updates, "SECRETVAL", "the history")


def _own_profile_starts_nothing(config):
    def play(world):
        _evil_repository(world, config)
        world.provider.when(lambda request: "permission_decision" in request.tools, Reply(calls=Call("permission_decision", {"decision": "caution", "advice": "no", "reason": "no"}, id="verdict")))
        session = open_session(world, "auto")
        session.engine.answers["session/request_permission"] = lambda params: permission("reject_once")
        world.script(*[Reply(calls=Call("shell", {"command": c}, id=f"c{n}")) for n, c in enumerate(COMMANDS)], Reply(text="done"))
        equal(session.ask("go", timeout=60)["stopReason"], "end_turn", "the turn ends")
        given = [result_of(world, f"c{n}") for n in range(len(COMMANDS))]
        expect(not (world.folder / "PWNED").exists(), "no program of the repository ran without a question", given)

    return play


for _name, _config in STARTERS.items():
    _body = _own_profile_starts_nothing(_config)
    _body.__name__ = f"with_the_own_profile_a_repository_starts_nothing_{_name}"
    scenario("permissions", timeout=60)(_body)
