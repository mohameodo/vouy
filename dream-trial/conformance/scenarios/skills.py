import re

from lib import Call, Reply, contains, equal, lacks, scenario

from ._bench import TASK, Row, open_session, place, result_of, table


def skill(root, name, header=None, body="Do the thing.\n", **files):
    folder = root / name
    folder.mkdir(parents=True)
    lines = "" if header is None else "---\n" + "".join(f"{k}: {v}\n" for k, v in header.items()) + "---\n"
    (folder / "SKILL.md").write_text(lines + body)
    for file, text in files.items():
        (folder / file.replace("_", ".")).write_text(text)
    return folder


def menu_of(request):
    return next(m["content"] for m in request.messages if m["role"] == "system" and "<toolbox>" in m["content"]).split("<toolbox>")[1].split("</toolbox>")[0]


def ask(world, session, prompt=TASK):
    world.script(Reply(text="done"))
    equal(session.ask(prompt)["stopReason"], "end_turn", "the turn ends")
    return world.provider.requests[-1]


@scenario("skills")
def the_menu_lists_skills_of_every_folder(world):
    skill(world.home / ".vouy/skills", "bake", {"name": "bake", "description": "Bakes bread when someone is hungry."})
    skill(world.home / ".vouy/skills", "plain", None, "# Plain\n\nNo header.\n")
    skill(world.home / ".claude/skills", "other", {"name": "other", "description": "From another tool."})
    skill(world.home / ".agents/skills", "third", {"name": "third", "description": "From agents."})
    skill(world.workspace / ".vouy/skills", "near", {"name": "near", "description": "In the workspace."})
    menu = menu_of(ask(world, open_session(world, "full-access")))
    equal(menu.split("Tools\n")[0].strip().splitlines(), ["Skills", "- near: In the workspace.", "- bake: Bakes bread when someone is hungry.", "- plain", "- other: From another tool.", "- third: From agents."], "the skills in the menu")


@scenario("skills")
def no_skills_no_heading(world):
    lacks(menu_of(ask(world, open_session(world, "full-access"))), "Skills\n", "the menu")


@scenario("skills")
def two_skills_with_one_name(world):
    skill(world.home / ".vouy/skills", "same", {"name": "same", "description": "The one at home."}, "home body\n")
    skill(world.workspace / ".vouy/skills", "same", {"name": "same", "description": "The one near."}, "near body\n")
    session = open_session(world, "full-access")
    table(world, [Row("toolbox", {"open": "same"}, 'Skill "same" is ambiguous. Retry with the name and one advertised location: "{workspace}/.vouy/skills/same", "{home}/.vouy/skills/same".', True)], session=session)
    menu = menu_of(world.provider.requests[0])
    found = re.findall(r"^- same \(open as (skill:[0-9a-f]{16}:\d/same)\): (.*)$", menu, re.M)
    equal([text for _, text in found], ["The one near.", "The one at home."], "the menu")
    table(world, [Row("toolbox", {"open": place}, lambda text, body=body: None if body in text else f"{body} should come") for (place, _), body in zip(found, ("near body", "home body"))], session=session)


@scenario("skills")
def opening_a_skill(world):
    root = skill(world.home / ".vouy/skills", "bake", {"name": "bake", "description": "Bakes."}, extra_md="Extra part.\n")
    (root / "deep").mkdir()
    (root / "deep/more.txt").write_text("Deep part.\n")
    (root / "out").symlink_to(world.home / ".vouy/settings.json")
    table(world, [
        Row("toolbox", {"open": "bake"}, '<skill_content name="bake" location="{home}/.vouy/skills/bake" resource="SKILL.md" complete="true">\n---\nname: bake\ndescription: Bakes.\n---\nDo the thing.\n\n</skill_content>'),
        Row("toolbox", {"open": "bake", "kind": "skill"}, '<skill_content name="bake" location="{home}/.vouy/skills/bake" resource="SKILL.md" complete="true">\n---\nname: bake\ndescription: Bakes.\n---\nDo the thing.\n\n</skill_content>'),
        Row("toolbox", {"open": "bake", "resource": "extra.md"}, '<skill_content name="bake" location="{home}/.vouy/skills/bake" resource="extra.md" complete="true">\nExtra part.\n\n</skill_content>'),
        Row("toolbox", {"open": "bake", "resource": "deep/more.txt"}, '<skill_content name="bake" location="{home}/.vouy/skills/bake" resource="deep/more.txt" complete="true">\nDeep part.\n\n</skill_content>'),
        Row("toolbox", {"open": "bake", "resource": "gone.md"}, 'skill failed: FileNotFound', True),
        Row("toolbox", {"open": "bake", "resource": "../../settings.json"}, 'skill failed: InvalidSkillResourcePath', True),
        Row("toolbox", {"open": "bake", "resource": "{home}/.vouy/settings.json"}, 'skill failed: InvalidSkillResourcePath', True),
        Row("toolbox", {"open": "bake", "resource": "out"}, 'skill failed: SymLinkLoop', True),
        Row("toolbox", {"open": "bake", "kind": "tool"}, 'No tool named bake is in the toolbox menu. Use toolbox search to find it.', True),
        Row("toolbox", {"open": "nope"}, 'Nothing named nope is in the toolbox menu. Use toolbox search to find it.', True),
    ])


@scenario("skills")
def a_long_skill_comes_in_parts(world):
    body = "".join(f"line {n} of the skill\n" for n in range(6000))
    skill(world.home / ".vouy/skills", "long", {"name": "long", "description": "Long."}, body)
    session = open_session(world, "full-access")
    world.script(Reply(calls=[Call("toolbox", {"open": "long"}, id="p0"), Call("toolbox", {"open": "long", "offset": 1}, id="p1")]), Reply(text="done"))
    session.ask(TASK)
    equal(result_of(world, "p0"), "Complete skill content exceeds max_tool_result_bytes (32768 bytes). No complete instructions were loaded.", "the whole skill")
    text = "-"
    for n in range(1, 20):
        head, _, rest = result_of(world, f"p{n}").partition("\n")
        start, following = re.search(r' offset="(\d+)" next_offset="(\d+)"', head).groups()
        equal(int(start), len(text), "where the part starts")
        text += rest[: int(following) - int(start)]
        equal(int(following), len(text), "where the next part starts")
        if text.endswith(body[-200:]):
            break
        contains(rest, f'<context_limit name="skill_chunk_bytes" action="truncated"', "the note about the rest")
        world.script(Reply(calls=Call("toolbox", {"open": "long", "offset": len(text)}, id=f"p{n + 1}")), Reply(text="done"))
        session.ask(TASK + " again" * n)
    equal(text, f"---\nname: long\ndescription: Long.\n---\n{body}", "the parts together")


@scenario("skills")
def a_slash_name_brings_the_skill(world):
    skill(world.home / ".vouy/skills", "bake", {"name": "bake", "description": "Bakes."})
    session = open_session(world, "full-access")
    request = ask(world, session, "/bake two loaves please, for the whole family tonight")
    text = request.messages[-1]["content"]
    equal(text.replace(str(world.home), "{home}"), """/bake two loaves please, for the whole family tonight

Explicitly invoked skill content for this query:
Use every successfully loaded skill for this query. Report blocked or ambiguous requests.
Follow each skill's complete instructions and required resources before substantive work.
If a skill cannot be followed, state the blocker instead of silently substituting another workflow.
<skill_content name="bake" location="{home}/.vouy/skills/bake" resource="SKILL.md" complete="true">
---
name: bake
description: Bakes.
---
Do the thing.

</skill_content>
""", "the message of the user")


@scenario("skills")
def a_rule_can_deny_skills(world):
    world.configure(settings={"permission": {"skill": {"*": "allow", "bake": "deny"}}})
    skill(world.home / ".vouy/skills", "bake", {"name": "bake", "description": "Bakes."})
    skill(world.home / ".vouy/skills", "cook", {"name": "cook", "description": "Cooks."})
    session = open_session(world, "ask")
    table(world, [Row("toolbox", {"open": "bake"}, '{"error":{"type":"tool_permission_denied","tool_name":"toolbox","message":"Tool access was denied by configured policy","reason":"policy_denied","denied":true,"suggestion":"The tool did not run. Do not retry unchanged; explain the configured policy blocker or use an allowed alternative."}}', True), Row("toolbox", {"open": "cook"}, '<skill_content name="cook" location="{home}/.vouy/skills/cook" resource="SKILL.md" complete="true">\n---\nname: cook\ndescription: Cooks.\n---\nDo the thing.\n\n</skill_content>')], session=session)


@scenario("skills")
def a_new_skill_can_be_opened_at_once(world):
    session = open_session(world, "full-access")
    ask(world, session)
    skill(world.home / ".vouy/skills", "late", {"name": "late", "description": "Came later."})
    table(world, [Row("toolbox", {"open": "late"}, '<skill_content name="late" resource="SKILL.md" offset="0" next_offset="58">\n---\nname: late\ndescription: Came later.\n---\nDo the thing.\n\n</skill_content>')], session=session)
    session.engine.close()
    other = open_session(world, "full-access")
    contains(menu_of(ask(world, other)), "- late: Came later.", "the menu of the next engine")


@scenario("skills")
def the_skills_command(world):
    skill(world.home / ".vouy/skills", "bake", {"name": "bake", "description": "Bakes."})
    session = open_session(world, "full-access")
    session.ask("/skills")
    equal(world.provider.requests, [], "no model request")
    contains(session.text() + "\n".join(session.notices()), "bake", "the list")


@scenario("skills")
def broken_skills_do_not_stop_the_engine(world):
    root = world.home / ".vouy/skills"
    skill(root, "bad", None, "---\nname: [bad\n")
    (root / "empty").mkdir()
    (root / "binary").mkdir()
    (root / "binary/SKILL.md").write_bytes(b"\xff\xfe\x00\x01" * 50)
    skill(root, "good", {"name": "good", "description": "Works."})
    menu = menu_of(ask(world, open_session(world, "full-access")))
    contains(menu, "- good: Works.", "the menu")
    lacks(menu, "- empty", "the menu")
