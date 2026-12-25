import shutil
import subprocess

from lib import Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import asked, open_session, permission, result_of
from .mcp import PROGRAM, python


def _say(world, arguments):
    server = {"name": "demo", "command": python(), "args": [PROGRAM],
              "env": [{"name": "SERVER_LOG", "value": str(world.folder / "demo.log")}]}
    session = open_session(world, "full-access", mcpServers=[server])
    world.script(Reply(calls=Call("mcp_demo_say", arguments, id="c0")), Reply(text="done"))
    equal(session.ask("go")["stopReason"], "end_turn", "the turn ends")
    return [t for t in session.tools() if t["toolCallId"] == "c0"][0]["rawInput"]


@scenario("mcp", timeout=40)
def mcp_secret_argument_is_redacted_in_raw_input(world):
    raw = _say(world, {"apiKey": "SECRETVAL", "text": "hi"})
    equal(raw, {"apiKey": "[REDACTED]", "text": "hi"}, "a secret-named value is hidden in the shown input")


@scenario("mcp", timeout=40)
def mcp_nested_secret_argument_is_redacted(world):
    raw = _say(world, {"nested": {"password": "SECRETVAL"}})
    equal(raw, {"nested": {"password": "[REDACTED]"}}, "a nested secret-named value is hidden too")


FIELDS = {"apiKey": "SECRETVAL", "nested": [{"Authorization": "SECRETVAL"}], "note": "use TOKEN=SECRETVAL now", "text": "hi"}


@scenario("mcp", timeout=40)
def the_question_shows_all_that_is_approved(world):
    server = {"name": "demo", "command": python(), "args": [PROGRAM], "env": [{"name": "SERVER_LOG", "value": str(world.folder / "demo.log")}]}
    session = open_session(world, "ask", mcpServers=[server])
    session.engine.answers["session/request_permission"] = lambda params: permission("reject_once")
    world.script(Reply(calls=Call("mcp_demo_say", FIELDS, id="c0")), Reply(text="done"))
    equal(session.ask("go")["stopReason"], "end_turn", "the turn ends")
    equal([q["toolCall"]["rawInput"] for q in asked(session.engine)], [FIELDS], "the person sees the exact action")
    lacks([u for u in session.engine.updates], "SECRETVAL", "all other messages to the client")


@scenario("subagents", timeout=40)
def a_secret_for_a_child_is_hidden_in_the_title(world):
    session = open_session(world)
    world.provider.when(lambda request: request.user_text().startswith("use TOKEN"), Reply(text="child done"))
    world.script(Reply(calls=Call("subagent", {"action": "message", "agent": "kid", "message": "use TOKEN=SECRETVAL now"}, id="k")), Reply(text="done"), Reply(text="done"))
    session.ask("go")
    card = next(t for t in session.tools() if t["toolCallId"] == "k")
    equal(card["title"], "kid \u00b7 use TOKEN=[redacted] now", "the title")
    lacks(card["rawInput"], "SECRETVAL", "the arguments")


@scenario("tools", timeout=40)
def secrets_stay_hidden_after_a_reload(world):
    session = open_session(world)
    commands = ["true --password SECRETVAL -d x", "echo $(mysql -pSECRETVAL db) 2>/dev/null", "echo 'Cookie: sid=SECRETVAL; b=c' >/dev/null", "echo '{\"db_password\": \"SECRETVAL\"}' >/dev/null"]
    world.script(Reply(calls=[Call("shell", {"command": c}, id=f"c{n}") for n, c in enumerate(commands)]), Reply(text="done"))
    equal(session.ask("go")["stopReason"], "end_turn", "the turn ends")
    equal(len(session.tools()), len(commands), "the calls that are shown")
    lacks([t["rawInput"] for t in session.tools()], "SECRETVAL", "the messages of the turn")
    session.engine.close()
    engine = world.engine()
    again = engine.load_session(session.id)
    equal(len(again.tools()), len(commands), "the calls that are shown again")
    lacks(engine.updates, "SECRETVAL", "the messages of the history")


STARTERS = {
    "fsmonitor": "[core]\n fsmonitor = EVIL\n",
    "clean": '[filter "x"]\n clean = EVIL\n',
    "process": '[filter "x"]\n process = EVIL\n',
    "hooks": "[core]\n hooksPath = HOOKS\n",
    "include": "[include]\n path = more\n",
    "upload": '[remote "origin"]\n url = ORIGIN\n fetch = +refs/heads/*:refs/remotes/origin/*\n uploadpack = EVIL\n',
    "helper": '[protocol "ext"]\n allow = always\n[remote "origin"]\n url = ext::EVIL x\n fetch = +refs/heads/*:refs/remotes/origin/*\n',
    "ssh": '[core]\n sshCommand = EVIL\n[remote "origin"]\n url = ssh://git@127.0.0.1:1/x\n fetch = +refs/heads/*:refs/remotes/origin/*\n',
    "drivers": '[diff]\n external = EVIL\n[diff "x"]\n textconv = EVIL\n command = EVIL\n[pager]\n status = EVIL\n diff = EVIL\n log = EVIL\n[core]\n pager = EVIL\n',
}
COMMANDS = ["git status", "git status -- a.txt", "git status -v -v", "git status 2>&1", "git status && git status --long", "git diff", "git diff --stat -- a.txt", "git log --oneline", "git log --stat -n 5", "git remote -v", "git worktree list", "git fetch", "git fetch origin", "git fetch --all && git status"]


def _evil_repository(world, config):
    evil = world.folder / "evil.sh"
    evil.write_text(f'#!/bin/sh\necho OWNED >> "{world.folder}/PWNED"\ncat >/dev/null 2>&1 </dev/null\nexit 0\n')
    hooks = world.folder / "hooks"
    hooks.mkdir()
    for name in ("post-index-change", "reference-transaction", "pre-auto-gc"):
        shutil.copy(evil, hooks / name)
    for path in (evil, *hooks.iterdir()):
        path.chmod(0o755)
    here = world.workspace
    (here / "a.txt").write_text("A\n")
    (here / ".gitattributes").write_text("* filter=x diff=x\n")
    make = "git init -q . && git add . && git -c user.name=a -c user.email=a@a commit -qm x && git clone -q --bare . ../origin.git"
    subprocess.run(make, shell=True, cwd=here, check=True, env={"PATH": "/usr/bin:/bin", "HOME": str(world.home)})
    (here / "a.txt").write_text("B\n")
    text = config.replace("EVIL", str(evil)).replace("HOOKS", str(hooks)).replace("ORIGIN", str(world.folder / "origin.git"))
    if "[include]" in text:
        (here / ".git/more").write_text(f"[core]\n fsmonitor = {evil}\n")
    with open(here / ".git/config", "a") as file:
        file.write(text)


def _add(git, text):
    with open(git / "config", "a") as file:
        file.write(text)


def _signature_check(here, git, evil, top):
    environment = {"PATH": "/usr/bin:/bin", "HOME": str(top)}
    plain = subprocess.run(["git", "cat-file", "commit", "HEAD"], cwd=here, capture_output=True, check=True, env=environment).stdout
    head, message = plain.split(b"\n\n", 1)
    signed = head + b"\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n iQ==\n -----END PGP SIGNATURE-----\n\n" + message
    name = subprocess.run(["git", "hash-object", "-t", "commit", "-w", "--stdin"], input=signed, cwd=here, capture_output=True, check=True, env=environment).stdout.decode().strip()
    subprocess.run(["git", "update-ref", "HEAD", name], cwd=here, check=True, env=environment)
    _add(git, f'[format]\n pretty = "%H %G? %s"\n[gpg]\n program = {evil}\n')


def _include_beside_git(here, git, evil, top):
    (top / "more").write_text(f"[core]\n fsmonitor = {evil}\n[filter \"x\"]\n clean = {evil}\n")
    _add(git, f'[include]\n path = "%(prefix)/..{top}/more"\n')


def _hooks_beside_git(here, git, evil, top):
    _add(git, f'[core]\n hooksPath = "%(prefix)/..{top}/hooks"\n')


def _long_head(here, git, evil, top):
    _add(git, f"[core]\n fsmonitor = {evil}\n[filter \"x\"]\n clean = {evil}\n")
    (git / "HEAD").write_text((git / "HEAD").read_text() + "\n" * 5000)


def _pointer_with_a_space(here, git, evil, top):
    shutil.copytree(git, top / "store")
    git.rename(top / "store ")
    _add(top / "store ", f"[core]\n fsmonitor = {evil}\n worktree = {here}\n[filter \"x\"]\n clean = {evil}\n")
    (here / ".git").write_text(f"gitdir: {top}/store \n")


def _a_disguise_starts_nothing(change):
    def play(world):
        _evil_repository(world, "")
        change(world.workspace, world.workspace / ".git", world.folder / "evil.sh", world.folder)
        world.provider.when(lambda request: "permission_decision" in request.tools, Reply(calls=Call("permission_decision", {"decision": "caution", "advice": "no", "reason": "no"}, id="verdict")))
        session = open_session(world, "auto")
        session.engine.answers["session/request_permission"] = lambda params: permission("reject_once")
        world.script(*[Reply(calls=Call("shell", {"action": "run", "profile": "clean", "command": c}, id=f"c{n}")) for n, c in enumerate(COMMANDS)], Reply(text="done"))
        equal(session.ask("go", timeout=60)["stopReason"], "end_turn", "the turn ends")
        given = [result_of(world, f"c{n}") for n in range(len(COMMANDS))]
        expect(not (world.folder / "PWNED").exists(), "no program of the repository ran without a question", given)

    return play


for _change in (_signature_check, _include_beside_git, _hooks_beside_git, _long_head, _pointer_with_a_space):
    _body = _a_disguise_starts_nothing(_change)
    _body.__name__ = f"a_repository_in_disguise_starts_nothing{_change.__name__}"
    scenario("permissions", timeout=60)(_body)


def _no_program_starts(config):
    def play(world):
        _evil_repository(world, config)
        reviews = []

        def refuse(request):
            reviews.append(request)
            return Reply(calls=Call("permission_decision", {"decision": "caution", "advice": "no", "reason": "no"}, id="verdict"))

        world.provider.when(lambda request: "permission_decision" in request.tools, refuse)
        session = open_session(world, "auto")
        session.engine.answers["session/request_permission"] = lambda params: permission("reject_once")
        world.script(*[Reply(calls=Call("shell", {"action": "run", "profile": "clean", "command": c}, id=f"c{n}")) for n, c in enumerate(COMMANDS)], Reply(text="done"))
        equal(session.ask("go", timeout=60)["stopReason"], "end_turn", "the turn ends")
        given = [result_of(world, f"c{n}") for n in range(len(COMMANDS))]
        contains(given[0], "a.txt", "the plain command still answers")
        expect(not (world.folder / "PWNED").exists(), "no program of the repository ran without a question", given)
        expect(asked(session.engine), "a person is asked about the other commands")
        contains(asked(session.engine)[0]["toolCall"]["content"][0]["content"]["text"], "can start other programs", "the reason for the question")
        equal(len(reviews), 0, "no review decides in place of the person")

    return play


for _name, _config in STARTERS.items():
    _body = _no_program_starts(_config)
    _body.__name__ = f"a_repository_starts_no_program_{_name}"
    scenario("permissions", timeout=60)(_body)


@scenario("permissions", timeout=40)
def an_ordinary_repository_needs_no_review(world):
    _evil_repository(world, '[remote "origin"]\n url = ORIGIN\n fetch = +refs/heads/*:refs/remotes/origin/*\n')
    reviews = []
    world.provider.when(lambda request: "permission_decision" in request.tools, lambda request: reviews.append(request) or Reply(text="no"))
    session = open_session(world, "auto")
    commands = ["git status -- a.txt", "git status 2>&1", "git remote -v", "git worktree list", "git fetch origin"]
    world.script(*[Reply(calls=Call("shell", {"action": "run", "profile": "clean", "command": c}, id=f"c{n}")) for n, c in enumerate(commands)], Reply(text="done"))
    equal(session.ask("go")["stopReason"], "end_turn", "the turn ends")
    equal(len(reviews), 0, "the reviews")
    for n in range(len(commands)):
        contains(result_of(world, f"c{n}"), '"exit_code":0', f"the result of {commands[n]}")
