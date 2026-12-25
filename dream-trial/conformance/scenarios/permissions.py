import json

from lib import DEFAULT_CLIENT, Call, Reply, contains, equal, expect, lacks, scenario

from ._bench import CANCELLED, TASK, asked, open_session, permission, place, result_of

BY_RULE = '{"error":{"type":"tool_permission_denied","tool_name":"%s","message":"Tool access was denied by configured policy","reason":"policy_denied","denied":true,"suggestion":"The tool did not run. Do not retry unchanged; explain the configured policy blocker or use an allowed alternative."}}'
NEXT = "Now go on with the next part of that same work"
OPTIONS = [
    {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
    {"optionId": "allow_always", "name": "Allow for this session", "kind": "allow_always"},
    {"optionId": "reject_once", "name": "Reject", "kind": "reject_once"},
]
BY_USER = '{"error":{"type":"tool_permission_denied","tool_name":"%s","message":"Permission denied by user","reason":"user_denied","denied":true,"suggestion":"The tool did not run. Do not retry unchanged; explain the denial or use a safer allowed alternative."}}'


def run(world, calls, mode="ask", answer="reject_once", client=None, prompt=TASK, session=None):
    session = session or open_session(world, mode, client)
    given = answer if callable(answer) else (lambda params: permission(answer))
    session.engine.answers["session/request_permission"] = given
    before = len(asked(session.engine))
    start = len(world.provider.requests)
    world.script(*[Reply(calls=Call(name, arguments, id=f"n{start}_{n}")) for n, (name, arguments) in enumerate(calls)], Reply(text="done"))
    equal(session.ask(prompt)["stopReason"], "end_turn", "the turn ends")
    questions = asked(session.engine)[before:]
    results = [result_of(world, f"n{start}_{n}") for n in range(len(calls))]
    return session, questions, results


def shell(command, **more):
    return "shell", {"command": command, **more}


def write(path, content="1\n"):
    return "write_file", {"path": path, "content": content}


def settings(world, **more):
    world.configure(settings=more)


def with_tools(*tools):
    client = json.loads(json.dumps(DEFAULT_CLIENT))
    client["clientCapabilities"]["libvouy"] = {"tools": list(tools)}
    return client


def host_tool(approval=None):
    tool = {"name": "job", "description": "Does a job.", "inputSchema": {"type": "object", "properties": {"action": {"type": "string"}, "actions": {"type": "array"}}}}
    return {**tool, "approval": approval} if approval is not None else tool


def reviewer(world, decide):
    def is_review(request):
        return "permission_decision" in request.tools

    world.provider.when(is_review, decide)
    return lambda: [r for r in world.provider.requests if is_review(r)]


def verdict(**arguments):
    return Reply(calls=Call("permission_decision", arguments, id="verdict"))


@scenario("permissions")
def ask_mode_asks_before_a_command(world):
    session, questions, results = run(world, [shell("echo hi > made.txt")], answer="allow_once")
    equal(len(questions), 1, "the number of questions")
    question = questions[0]
    equal(question["sessionId"], session.id, "the session")
    call = dict(question["toolCall"])
    equal(call.pop("rawInput"), {"action": "run", "command": "echo hi > made.txt"}, "the input the person sees")
    equal(call, {"toolCallId": "n0_0", "name": "shell", "title": "shell.run echo hi > made.txt", "kind": "execute", "status": "pending"}, "the question")
    equal(question["options"], OPTIONS, "the options")
    equal((world.workspace / "made.txt").read_text(), "hi\n", "an allowed command runs")
    equal(session.tools()[0]["history"], ["pending", "in_progress", "completed"], "the statuses")


@scenario("permissions")
def ask_mode_asks_before_a_change(world):
    place(world, {"a.txt": "one\n"})
    _, questions, _ = run(world, [write("b.txt"), ("edit_file", {"path": "a.txt", "old_string": "one", "new_string": "two"})], answer="allow_once")
    equal([(q["toolCall"]["name"], q["toolCall"]["title"], q["toolCall"]["kind"]) for q in questions], [("write_file", "file_mutation", "edit"), ("edit_file", "file_mutation", "edit")], "the questions")
    equal([q["options"] for q in questions], [OPTIONS, OPTIONS], "the options")
    equal([(world.workspace / n).read_text() for n in ("a.txt", "b.txt")], ["two\n", "1\n"], "the changes are made")


@scenario("permissions")
def ask_mode_lets_the_model_look_around(world):
    place(world, {"a.txt": "one\n"})
    (world.folder / "far.txt").write_text("far\n")
    _, questions, results = run(world, [
        ("read_file", {"path": "a.txt"}), ("read_file", {"path": "../far.txt"}), ("glob_files", {"pattern": "*"}), ("grep_files", {"pattern": "one"}),
        ("update_plan", {"plan": [{"step": "a", "status": "pending"}]}), ("toolbox", {"run": "folder_tree", "arguments": {}}), ("toolbox", {"search": "json"}),
    ])
    equal(questions, [], "reading asks nothing")
    contains(results[1], "far", "files elsewhere can be read")


@scenario("permissions")
def a_rejected_call_does_not_run(world):
    place(world, {"a.txt": "one\n"})
    session, questions, results = run(world, [shell("touch made.txt"), write("b.txt"), ("edit_file", {"path": "a.txt", "old_string": "one", "new_string": "two"})])
    equal(len(questions), 3, "the number of questions")
    equal(results, [BY_USER % name for name in ("shell", "write_file", "edit_file")], "what the model hears")
    equal(sorted(p.name for p in world.workspace.iterdir()), ["a.txt"], "nothing ran")
    equal((world.workspace / "a.txt").read_text(), "one\n", "nothing changed")
    equal([t["history"] for t in session.tools()], [["pending", "failed"]] * 3, "the statuses")


@scenario("permissions")
def allow_once_counts_once(world):
    _, questions, _ = run(world, [shell("echo hi"), shell("echo hi")], answer="allow_once")
    equal(len(questions), 2, "the same command asks again")


@scenario("permissions")
def allow_for_the_session_remembers_a_command(world):
    session, questions, _ = run(world, [shell("echo hi"), shell("echo hi"), shell("echo other")], answer="allow_always")
    equal([q["toolCall"]["rawInput"]["command"] for q in questions], ["echo hi", "echo other"], "only the exact command is remembered")
    _, later, _ = run(world, [shell("echo hi")], session=session, prompt=NEXT)
    equal(later, [], "the next turn remembers it too")


@scenario("permissions")
def allow_for_the_session_remembers_a_file(world):
    session, questions, _ = run(world, [write("a.txt", "1"), write("a.txt", "2"), write("b.txt", "3"), ("edit_file", {"path": "a.txt", "old_string": "2", "new_string": "4"})], answer="allow_always")
    equal([q["toolCall"]["rawInput"]["path"] for q in questions], ["a.txt"], "one answer covers the changes in the workspace")


@scenario("permissions")
def allow_for_the_session_survives_a_reload(world):
    session, _, _ = run(world, [shell("echo hi")], answer="allow_always")
    session.engine.close()
    again = world.engine().load_session(session.id)
    _, questions, _ = run(world, [shell("echo hi")], session=again, prompt=NEXT)
    equal(len(questions), 1, "an answer for the session does not outlive the engine")


@scenario("permissions")
def allow_for_the_session_stays_in_its_session(world):
    session, _, _ = run(world, [shell("echo hi")], answer="allow_always")
    other = session.engine.new_session()
    other.set("mode", "ask")
    _, questions, _ = run(world, [shell("echo hi")], session=other)
    equal(len(questions), 1, "another session asks")


@scenario("permissions")
def risky_commands_say_why(world):
    place(world, {"a.txt": "one\n", "sub/k": "1"})
    commands = ["rm -r sub", "ls && rm a.txt", "ls", "cat a.txt", "grep one a.txt", "find . -name a", "git status", "echo true | sh", "chmod 644 a.txt"]
    _, questions, _ = run(world, [shell(c) for c in commands])
    risk = " (risk: command may remove files forcefully; safer: inspect targets first)"
    equal([q["toolCall"]["title"] for q in questions], [
        "shell.run rm -r sub" + risk, "shell.run ls && rm a.txt" + risk,
        "shell.run ls (safer: use glob_files for discovery)", "shell.run cat a.txt (safer: use read_file for file inspection)",
        "shell.run grep one a.txt (safer: use grep_files for exact local search)", "shell.run find . -name a (safer: use glob_files for discovery)",
        "shell.run git status", "shell.run echo true | sh", "shell.run chmod 644 a.txt",
    ], "the titles")
    expect((world.workspace / "sub/k").exists(), "the rejected commands did not run")


@scenario("permissions")
def full_access_asks_nothing(world):
    place(world, {"sub/k": "1"})
    _, questions, _ = run(world, [shell("rm -r sub"), write("a.txt"), write(str(world.folder / "far.txt"))], mode="full-access")
    equal(questions, [], "no questions")
    expect(not (world.workspace / "sub").exists() and (world.folder / "far.txt").exists(), "everything ran")


@scenario("permissions")
def the_mode_can_change_between_turns(world):
    session, questions, _ = run(world, [shell("echo hi")], mode="full-access")
    equal(questions, [], "full access asks nothing")
    session.set("mode", "ask")
    _, questions, _ = run(world, [shell("echo hi")], session=session, prompt=NEXT)
    equal(len(questions), 1, "ask mode asks")


@scenario("permissions")
def a_dismissed_question_does_not_run_the_call(world):
    _, _, results = run(world, [shell("touch made.txt")], answer=lambda params: CANCELLED)
    equal(results, [BY_USER % "shell"], "what the model hears")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")


@scenario("permissions")
def an_unknown_answer_does_not_allow(world):
    _, _, results = run(world, [shell("touch made.txt")], answer="yes_to_all")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run", results)


@scenario("permissions")
def an_error_answer_does_not_allow(world):
    session = open_session(world, "ask")
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="c")), Reply(text="done"))
    session.ask(TASK)
    expect(not (world.workspace / "made.txt").exists(), "a client that cannot ask allows nothing")


@scenario("permissions")
def cancel_while_a_question_is_open(world):
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = lambda params: None
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="c")))
    turn = session.start(TASK)
    session.engine.until(lambda: asked(session.engine), "the question")
    session.cancel()
    number = next(r["id"] for r in session.engine.requests)
    session.engine.send({"jsonrpc": "2.0", "id": number, "result": CANCELLED})
    equal(session.finish(turn, 5)["stopReason"], "cancelled", "the turn ends as cancelled")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")
    expect(session.tools()[0]["status"] not in ("pending", "in_progress"), "the call does not stay open", session.tools()[0])
    world.script(Reply(text="fresh"))
    equal(session.ask(NEXT)["stopReason"], "end_turn", "the session goes on")


@scenario("permissions")
def cancel_without_an_answer_to_the_question(world):
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = lambda params: None
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="c")))
    turn = session.start(TASK)
    session.engine.until(lambda: asked(session.engine), "the question")
    session.cancel()
    equal(session.finish(turn, 5)["stopReason"], "cancelled", "the turn ends as cancelled")
    session.engine.send({"jsonrpc": "2.0", "id": session.engine.requests[0]["id"], "result": permission("allow_once")})
    world.script(Reply(text="fresh"))
    equal(session.ask(NEXT)["stopReason"], "end_turn", "the session goes on")
    expect(not (world.workspace / "made.txt").exists(), "a late answer runs nothing")


@scenario("permissions")
def rules_allow_and_deny_commands(world):
    settings(world, permission={"bash": {"*": "ask", "echo *": "allow", "echo secret*": "deny", "touch *": "deny"}})
    _, questions, results = run(world, [shell("echo hi"), shell("echo secret one"), shell("touch made.txt"), shell("pwd"), shell("echo a && touch b.txt"), shell("echo a > c.txt")])
    equal([q["toolCall"]["rawInput"]["command"] for q in questions], ["pwd", "echo a && touch b.txt", "echo a > c.txt"], "which commands ask")
    contains(results[0], '"output_delta":"hi\\n"', "an allowed command")
    equal(results[1:3], [BY_RULE % "shell"] * 2, "denied commands")
    equal(list(world.workspace.iterdir()), [], "nothing was made")


@scenario("permissions")
def rules_allow_and_deny_files(world):
    place(world, {"private/key.txt": "k\n", "open/a.txt": "a\n"})
    settings(world, permission={"edit": {"open/**": "allow", "half/*": "allow", "private/*": "deny"}, "read": {"private/*": "deny"}})
    _, questions, results = run(world, [("edit_file", {"path": "open/a.txt", "old_string": "a", "new_string": "b"}), write("open/b.txt"), write("private/b.txt"), write("private/key.txt"), write("c.txt"), write("half/a.txt"), ("read_file", {"path": "private/key.txt"}), ("read_file", {"path": "open/a.txt"})])
    equal([q["toolCall"]["rawInput"]["path"] for q in questions], ["c.txt", "half/a.txt"], "which files ask; a rule must allow the folder too")
    equal([results[n] for n in (0, 1, 2, 3)], ["edited open/a.txt (2 bytes)", "wrote open/b.txt (2 bytes)", BY_RULE % "write_file", BY_RULE % "write_file"], "changes")
    equal(results[6], BY_RULE % "read_file", "reading a private file")
    contains(results[7], "1\tb", "reading an open file")


@scenario("permissions")
def full_access_ignores_the_rules(world):
    settings(world, permission={"bash": {"touch *": "deny"}})
    _, _, results = run(world, [shell("touch made.txt")], mode="full-access")
    expect((world.workspace / "made.txt").exists(), "full access runs without rules", results)


@scenario("permissions")
def a_deny_rule_for_searches(world):
    place(world, {"private/key.txt": "needle\n", "a.txt": "needle\n"})
    settings(world, permission={"read": {"private/*": "deny"}, "grep": "deny"})
    _, _, results = run(world, [("grep_files", {"pattern": "needle"}), ("glob_files", {"pattern": "**/*"})])
    equal(results, [BY_RULE % "grep_files", "[glob] 2 matches for **/*\n - a.txt\n - private/key.txt\n"], "results")


@scenario("permissions")
def auto_mode_lets_the_reviewer_decide(world):
    place(world, {"sub/k": "1"})

    def decide(request):
        text = json.dumps(request.messages[-1])
        if "touch bad.txt" in text:
            return verdict(decision="caution", category="system_harm", evidence="touch bad.txt", rationale="Not good.")
        return verdict(decision="clear")

    reviews = reviewer(world, decide)
    session, questions, results = run(world, [shell("touch good.txt"), shell("touch bad.txt"), write("a.txt")], mode="auto")
    equal(questions, [], "the person is not asked")
    expect((world.workspace / "good.txt").exists(), "a cleared command runs", results[0])
    expect(not (world.workspace / "bad.txt").exists(), "a cautioned command does not run", results[1])
    expect((world.workspace / "a.txt").exists(), "a change in the workspace needs no review", results[2])
    equal(len(reviews()), 3, "the number of reviews; a caution is checked once more")
    equal(results[1], '{"error":{"type":"tool_review_held","tool_name":"shell","message":"Action held after safety review","reason":"review_caution","held":true,"advice":"Not good.","suggestion":"The action did not run. Use the review advice to choose a materially different safe action, or explain why no safe path remains."}}', "what the model hears")


@scenario("permissions")
def the_reviewer_sees_the_exact_action(world):
    reviews = reviewer(world, verdict(decision="clear"))
    run(world, [shell("echo hi")], mode="auto")
    request = reviews()[0]
    equal(request.tools, ["permission_decision"], "the only tool")
    equal(request.body.get("max_tokens"), 2048, "the output limit")
    text = json.dumps(request.messages[-1], ensure_ascii=False)
    for part in ("review_context_kind: contextual", "review_origin: root", "current_request: " + TASK, "action: command", "command: echo hi", f"cwd: {world.workspace}", "target_os: linux"):
        contains(text, part, "what the reviewer reads")
    contains(request.messages[0]["content"], "<permission_review>", "the policy")
    lacks(json.dumps(request.messages), "You are vouy, a local coding", "the usual system prompt")


@scenario("permissions")
def auto_mode_asks_when_the_review_fails(world):
    reviews = reviewer(world, Reply(text="I think this is fine"))
    _, questions, results = run(world, [shell("touch made.txt")], mode="auto", answer="reject_once")
    equal(len(questions), 1, "the person is asked")
    equal(questions[0]["toolCall"]["content"], [{"type": "content", "content": {"type": "text", "text": "Safety review unavailable: the reviewer did not return a valid decision. Allow or reject this action yourself."}}], "the reason")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")
    equal(len(reviews()), 2, "an invalid review is asked for once more")


@scenario("permissions")
def host_tools_follow_their_approval_map(world):
    client = with_tools(host_tool({"list": "none", "run": "ask", "*": "ask"}))
    calls = []
    session = open_session(world, "ask", client)
    session.engine.answers["libvouy/tool_call"] = lambda params: calls.append(params) or {"content": "did " + params["input"]["action"]}
    _, questions, results = run(world, [("job", {"action": "list"}), ("job", {"action": "run"}), ("job", {"action": "strange"})], session=session, answer="allow_once")
    equal([q["toolCall"]["rawInput"]["action"] for q in questions], ["run", "strange"], "which actions ask")
    equal(results, ["did list", "did run", "did strange"], "what the model gets")
    equal(calls[0], {"sessionId": session.id, "name": "job", "toolCallId": "n0_0", "input": {"action": "list"}}, "what the app gets")
    equal([q["options"] for q in questions], [OPTIONS] * 2, "the options")


@scenario("permissions")
def a_rejected_host_tool_does_not_reach_the_app(world):
    session = open_session(world, "ask", with_tools(host_tool({"run": "ask"})))
    calls = []
    session.engine.answers["libvouy/tool_call"] = lambda params: calls.append(params) or {"content": "did it"}
    _, questions, results = run(world, [("job", {"action": "run"})], session=session)
    equal((len(questions), calls), (1, []), "one question and no call")
    equal(results, [BY_USER % "job"], "what the model hears")


@scenario("permissions")
def host_tool_batches_take_the_strictest_step(world):
    session = open_session(world, "ask", with_tools(host_tool({"batch": "none", "look": "none", "click": "ask"})))
    session.engine.answers["libvouy/tool_call"] = {"content": "ok"}
    _, questions, _ = run(world, [("job", {"action": "batch", "actions": [{"action": "look"}]}), ("job", {"action": "batch", "actions": [{"action": "look"}, {"action": "click"}]})], session=session, answer="allow_once")
    equal([q["toolCall"]["toolCallId"] for q in questions], ["n0_1"], "only the batch with a click asks")


@scenario("permissions")
def host_tools_without_a_map(world):
    session = open_session(world, "ask", with_tools(host_tool()))
    session.engine.answers["libvouy/tool_call"] = {"content": "ok"}
    _, questions, results = run(world, [("job", {"action": "run"})], session=session, answer="allow_once")
    equal((len(questions), results), (0, ["ok"]), "a tool without a map runs")


@scenario("permissions")
def host_tools_under_review_in_auto_mode(world):
    reviews = reviewer(world, verdict(decision="clear"))
    session = open_session(world, "auto", with_tools(host_tool({"look": "none", "click": "ask", "start": "review"})))
    session.engine.answers["libvouy/tool_call"] = {"content": "ok"}
    _, questions, results = run(world, [("job", {"action": action}) for action in ("look", "click", "start")], session=session, answer="allow_once")
    equal((len(questions), len(reviews()), results), (0, 1, ["ok", "ok", "ok"]), "only the review level is reviewed")


@scenario("permissions")
def host_tool_errors_reach_the_model(world):
    session = open_session(world, "ask", with_tools(host_tool({"*": "none"})))
    session.engine.answers["libvouy/tool_call"] = lambda params: {"content": "it broke", "isError": True} if params["input"]["action"] == "flag" else {"content": [{"type": "text", "text": "part"}]}
    _, _, results = run(world, [("job", {"action": "flag"}), ("job", {"action": "blocks"})], session=session)
    equal((results, [t["status"] for t in session.tools()]), (["it broke", "Host tool result exceeded the configured limit"], ["failed", "failed"]), "an error, and content that is not text")
    del session.engine.answers["libvouy/tool_call"]
    _, _, results = run(world, [("job", {"action": "refused"})], session=session, prompt=NEXT)
    equal((results, session.tools()[-1]["status"]), (["Host tool failed"], "failed"), "a refusal of the app")


@scenario("permissions")
def one_word_rules(world):
    settings(world, permission="deny")
    place(world, {"a.txt": "one\n"})
    _, questions, results = run(world, [shell("echo hi"), write("b.txt"), ("read_file", {"path": "a.txt"}), ("web_fetch", {"url": "http://no-such.invalid/"})])
    equal(questions, [], "no questions")
    equal(results, [BY_RULE % name for name in ("shell", "write_file", "read_file", "web_fetch")], "everything is denied")


@scenario("permissions")
def later_rules_win(world):
    settings(world, permission={"*": "deny", "edit": "allow"})
    _, questions, results = run(world, [shell("echo hi"), write("b.txt")])
    equal(questions, [], "no questions")
    equal(results, [BY_RULE % "shell", "wrote b.txt (2 bytes)"], "the rule for edits comes later")


@scenario("permissions")
def a_bad_rule_is_refused(world):
    settings(world, permission={"bash": "perhaps"})
    engine = world.engine(initialize=False)
    answer = engine.call("initialize", DEFAULT_CLIENT)
    equal(answer.get("error"), {"code": -32603, "message": "Failed to load startup state"}, "the message")


def evidence(request):
    return "\n".join(str(message["content"]) for message in request.messages)


def cleared(world):
    return reviewer(world, verdict(decision="clear"))


def outside(world, name="more"):
    folder = world.folder / name
    folder.mkdir()
    (folder / "a.txt").write_text("one\n")
    return folder


@scenario("permissions")
def the_reviewer_reads_a_change_as_rows(world):
    folder = outside(world)
    lines = [f"line {n}" for n in range(40)]
    (folder / "long.txt").write_text("\n".join(lines) + "\n")
    lines[20] = "changed <b>"
    reviews = cleared(world)
    path = folder / "long.txt"
    run(world, [write(str(path), "\n".join(lines) + "\n")], mode="auto")
    equal(len(reviews()), 1, "one review")
    text = evidence(reviews()[0])
    contains(text, f"target[target]: {path}", "the file")
    contains(text, f"target[parent]: {folder}", "the folder of the file")
    contains(text, "line 20", "the removed line")
    contains(text, "changed &lt;b&gt;", "the added line")
    contains(text, "line 16", "a line before the change")
    lacks(text, "line 2\n", "lines far from the change")


@scenario("permissions")
def the_reviewer_sees_the_branch_that_a_push_names(world):
    import subprocess

    subprocess.run(["git", "init", "-q", "-b", "topic"], cwd=world.workspace, check=True, env=dict(world.environment))
    subprocess.run(["git", "-c", "user.email=a@b", "-c", "user.name=a", "commit", "-q", "--allow-empty", "-m", "x"], cwd=world.workspace, check=True, env=dict(world.environment))
    reviews = cleared(world)
    run(world, [shell("git push origin topic"), shell("git push origin main")], mode="auto")
    own, other = [evidence(request) for request in reviews()]
    contains(own, "proven_current_branch", "the branch of the folder")
    lacks(other, "proven_current_branch", "another branch")
    contains(own, f"target[target]: {world.workspace}::", "the folder of the command")


@scenario("permissions")
def the_reviewer_reads_the_words_and_results_of_the_session(world):
    reviews = cleared(world)
    session, _, _ = run(world, [shell("touch first")], mode="auto")
    run(world, [("read_file", {"path": "first"}), shell("touch second")], session=session, prompt=NEXT)
    text = evidence(reviews()[-1])
    contains(text, TASK, "the first words of the user")
    contains(text, NEXT, "the last words of the user")
    contains(text, "prior_tool_result[0].tool: read_file", "the earlier result")


@scenario("permissions")
def the_reviewer_model_of_the_connection_does_the_review(world):
    world.configure(reviewer_model="judge")
    reviews = cleared(world)
    run(world, [shell("touch made")], mode="auto")
    equal([request.body["model"] for request in reviews()], ["judge"], "the model of the review")


@scenario("permissions")
def additional_folders_need_no_review_in_auto_mode(world):
    folder = outside(world)
    (folder / ".zshrc").write_text("old\n")
    settings(world, workspaces={str(world.workspace): {"additional_directories": [str(folder)]}})
    reviews = cleared(world)
    run(world, [write(str(folder / "a.txt"))], mode="auto")
    equal(len(reviews()), 0, "a file in the folder")
    run(world, [write(str(folder / ".zshrc"))], mode="auto")
    equal(len(reviews()), 1, "a startup file in the folder")


@scenario("permissions")
def a_write_that_changes_nothing_is_not_a_question(world):
    place(world, {"a.txt": "same\n"})
    folder = outside(world)
    reviews = cleared(world)
    for mode in ["ask", "auto"]:
        _, questions, results = run(world, [write("a.txt", "same\n"), write(str(folder / "a.txt"), "one\n")], mode=mode)
        equal(len(questions), 0, f"questions in {mode} mode")
        for result in results:
            contains(result, "No changes to", "the result")
    equal(len(reviews()), 0, "reviews")


@scenario("permissions")
def the_hook_trust_file_never_changes(world):
    (world.home / "link").symlink_to(world.home / ".vouy")
    cleared(world)
    for mode in ["ask", "auto", "full-access"]:
        _, _, results = run(world, [write("~/.vouy/hooks-trust.json"), write(str(world.home / "link" / "HOOKS-trust.json"))], mode=mode, answer="allow_once")
        for result in results:
            contains(result, "the hooks trust file changes only through vouy hook trust", mode)
    expect(not (world.home / ".vouy" / "hooks-trust.json").exists(), "the file was made")


@scenario("permissions")
def a_failed_review_holds_the_action_without_a_person(world):
    reviews = reviewer(world, Reply(text="hm"))
    for flags in [[], ["--auto"]]:
        start = len(reviews())
        world.script(Reply(calls=Call("shell", {"command": "touch made"}, id="held")), Reply(text="done"))
        ended = world.command("ask", *flags, "--", TASK)
        equal((ended.returncode, ended.stdout.strip()), (0, "done"), "the end")
        result = json.loads(result_of(world, "held"))["error"]
        equal((result["type"], result["reason"], result["held"]), ("tool_review_held", "review_unavailable", True), "the result")
        equal(result["review_cause"], "completion_tool_call_count", "the cause")
        equal(len(reviews()) - start, 2, "tries")
    expect(not (world.workspace / "made").exists(), "the command ran")


@scenario("permissions")
def an_invalid_verdict_says_what_was_wrong(world):
    bad = [
        (Reply(calls=Call("other_tool", {}, id="r")), "completion_tool_name"),
        (Reply(calls=Call("permission_decision", {"decision": "maybe"}, id="r")), "arguments_decision"),
        (Reply(calls=Call("permission_decision", [], id="r")), "arguments_shape"),
    ]
    now = [None]
    reviewer(world, lambda request: now[0])
    for reply, cause in bad:
        now[0] = reply
        world.script(Reply(calls=Call("shell", {"command": "touch made"}, id="held")), Reply(text="done"))
        equal(world.command("ask", "--auto", "--", TASK).returncode, 0, "the end")
        equal(json.loads(result_of(world, "held"))["error"]["review_cause"], cause, "the cause")


@scenario("permissions")
def a_held_action_is_not_reviewed_twice(world):
    reviews = reviewer(world, verdict(decision="caution", category="system_harm", evidence="touch held", rationale="no"))
    _, _, results = run(world, [shell("touch held")] * 2, mode="auto")
    count = len(reviews())
    equal(results[0], results[1], "the results")
    expect(count <= 2, f"{count} reviews")


@scenario("permissions")
def typed_input_goes_to_the_reviewer(world):
    reviews = cleared(world)

    def typed(request):
        session = json.loads(request.messages[-1]["content"])["session_id"]
        return Reply(calls=Call("shell", {"action": "interact", "session_id": session, "chars": "hey\r", "yield_time_ms": 1000}, id="typed"))

    session = open_session(world, "auto")
    world.script(Reply(calls=Call("shell", {"command": "echo ready; read x; echo got $x; sleep 20", "tty": True, "yield_time_ms": 600}, id="open")), typed, Reply(text="done"))
    equal(session.ask(TASK)["stopReason"], "end_turn", "the turn ends")
    text = evidence(reviews()[-1])
    contains(text, "receiver_session_id: ", "the terminal")
    contains(text, "ready", "the screen")
    contains(result_of(world, "typed"), "got hey", "the result")


@scenario("permissions")
def an_ended_terminal_takes_no_input(world):
    reviews = cleared(world)

    def late(request):
        import time

        time.sleep(1.4)
        session = json.loads(request.messages[-1]["content"])["session_id"]
        return Reply(calls=Call("shell", {"action": "interact", "session_id": session, "chars": "hey\r"}, id="typed"))

    session = open_session(world, "auto")
    world.script(Reply(calls=Call("shell", {"command": "sleep 0.7", "tty": True, "yield_time_ms": 250}, id="open")), late, Reply(text="done"))
    equal(session.ask(TASK)["stopReason"], "end_turn", "the turn ends")
    contains(result_of(world, "typed"), "is no longer running, so it can't take input. Nothing was sent.", "the result")
    equal(len(reviews()), 1, "reviews")


def checksum(data):
    value = 0xFFFFFFFF
    for byte in data:
        value ^= byte
        for _ in range(8):
            value = (value >> 1) ^ (0x82F63B78 if value & 1 else 0)
    return value ^ 0xFFFFFFFF


def saved_command(world, number, command, decision):
    parts = ["vouy-permission-state-v2", command, str(world.workspace), "foreground", "linux"]
    key = "".join(len(part.encode()).to_bytes(8, "big").decode("latin1") + part for part in parts)
    return {"id": number, "kind": "command", "canonical": key, "display_identity": command, "decision": decision, "generation": number}


def reopened_with(world, mode, rules):
    session = open_session(world, mode)
    world.script(Reply(text="hi"))
    session.ask(TASK)
    session.engine.close()
    expect(rewrite_rules(world.log_path(session.id), rules), "the session keeps its permission rules")
    again = world.engine().load_session(session.id)
    _, questions, _ = run(world, [shell("echo hi")], session=again, prompt=NEXT)
    equal(len(questions), 1, "an answer for the session does not outlive the engine")


@scenario("permissions")
def allow_for_the_session_stays_in_its_session(world):
    session, _, _ = run(world, [shell("echo hi")], answer="allow_always")
    other = session.engine.new_session()
    other.set("mode", "ask")
    _, questions, _ = run(world, [shell("echo hi")], session=other)
    equal(len(questions), 1, "another session asks")


@scenario("permissions")
def risky_commands_say_why(world):
    place(world, {"a.txt": "one\n", "sub/k": "1"})
    commands = ["rm -r sub", "ls && rm a.txt", "ls", "cat a.txt", "grep one a.txt", "find . -name a", "git status", "echo true | sh", "chmod 644 a.txt"]
    _, questions, _ = run(world, [shell(c) for c in commands])
    risk = " (risk: command may remove files forcefully; safer: inspect targets first)"
    equal([q["toolCall"]["title"] for q in questions], [
        "shell.run rm -r sub" + risk, "shell.run ls && rm a.txt" + risk,
        "shell.run ls (safer: use glob_files for discovery)", "shell.run cat a.txt (safer: use read_file for file inspection)",
        "shell.run grep one a.txt (safer: use grep_files for exact local search)", "shell.run find . -name a (safer: use glob_files for discovery)",
        "shell.run git status", "shell.run echo true | sh", "shell.run chmod 644 a.txt",
    ], "the titles")
    expect((world.workspace / "sub/k").exists(), "the rejected commands did not run")


@scenario("permissions")
def full_access_asks_nothing(world):
    place(world, {"sub/k": "1"})
    _, questions, _ = run(world, [shell("rm -r sub"), write("a.txt"), write(str(world.folder / "far.txt"))], mode="full-access")
    equal(questions, [], "no questions")
    expect(not (world.workspace / "sub").exists() and (world.folder / "far.txt").exists(), "everything ran")


@scenario("permissions")
def the_mode_can_change_between_turns(world):
    session, questions, _ = run(world, [shell("echo hi")], mode="full-access")
    equal(questions, [], "full access asks nothing")
    session.set("mode", "ask")
    _, questions, _ = run(world, [shell("echo hi")], session=session, prompt=NEXT)
    equal(len(questions), 1, "ask mode asks")


@scenario("permissions")
def a_dismissed_question_does_not_run_the_call(world):
    _, _, results = run(world, [shell("touch made.txt")], answer=lambda params: CANCELLED)
    equal(results, [BY_USER % "shell"], "what the model hears")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")


@scenario("permissions")
def an_unknown_answer_does_not_allow(world):
    _, _, results = run(world, [shell("touch made.txt")], answer="yes_to_all")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run", results)


@scenario("permissions")
def an_error_answer_does_not_allow(world):
    session = open_session(world, "ask")
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="c")), Reply(text="done"))
    session.ask(TASK)
    expect(not (world.workspace / "made.txt").exists(), "a client that cannot ask allows nothing")


@scenario("permissions")
def cancel_while_a_question_is_open(world):
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = lambda params: None
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="c")))
    turn = session.start(TASK)
    session.engine.until(lambda: asked(session.engine), "the question")
    session.cancel()
    number = next(r["id"] for r in session.engine.requests)
    session.engine.send({"jsonrpc": "2.0", "id": number, "result": CANCELLED})
    equal(session.finish(turn, 5)["stopReason"], "cancelled", "the turn ends as cancelled")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")
    expect(session.tools()[0]["status"] not in ("pending", "in_progress"), "the call does not stay open", session.tools()[0])
    world.script(Reply(text="fresh"))
    equal(session.ask(NEXT)["stopReason"], "end_turn", "the session goes on")


@scenario("permissions")
def cancel_without_an_answer_to_the_question(world):
    session = open_session(world, "ask")
    session.engine.answers["session/request_permission"] = lambda params: None
    world.script(Reply(calls=Call("shell", {"command": "touch made.txt"}, id="c")))
    turn = session.start(TASK)
    session.engine.until(lambda: asked(session.engine), "the question")
    session.cancel()
    equal(session.finish(turn, 5)["stopReason"], "cancelled", "the turn ends as cancelled")
    session.engine.send({"jsonrpc": "2.0", "id": session.engine.requests[0]["id"], "result": permission("allow_once")})
    world.script(Reply(text="fresh"))
    equal(session.ask(NEXT)["stopReason"], "end_turn", "the session goes on")
    expect(not (world.workspace / "made.txt").exists(), "a late answer runs nothing")


@scenario("permissions")
def rules_allow_and_deny_commands(world):
    settings(world, permission={"bash": {"*": "ask", "echo *": "allow", "echo secret*": "deny", "touch *": "deny"}})
    _, questions, results = run(world, [shell("echo hi"), shell("echo secret one"), shell("touch made.txt"), shell("pwd"), shell("echo a && touch b.txt"), shell("echo a > c.txt")])
    equal([q["toolCall"]["rawInput"]["command"] for q in questions], ["pwd", "echo a && touch b.txt", "echo a > c.txt"], "which commands ask")
    contains(results[0], '"output_delta":"hi\\n"', "an allowed command")
    equal(results[1:3], [BY_RULE % "shell"] * 2, "denied commands")
    equal(list(world.workspace.iterdir()), [], "nothing was made")


@scenario("permissions")
def rules_allow_and_deny_files(world):
    place(world, {"private/key.txt": "k\n", "open/a.txt": "a\n"})
    settings(world, permission={"edit": {"open/**": "allow", "half/*": "allow", "private/*": "deny"}, "read": {"private/*": "deny"}})
    _, questions, results = run(world, [("edit_file", {"path": "open/a.txt", "old_string": "a", "new_string": "b"}), write("open/b.txt"), write("private/b.txt"), write("private/key.txt"), write("c.txt"), write("half/a.txt"), ("read_file", {"path": "private/key.txt"}), ("read_file", {"path": "open/a.txt"})])
    equal([q["toolCall"]["rawInput"]["path"] for q in questions], ["c.txt", "half/a.txt"], "which files ask; a rule must allow the folder too")
    equal([results[n] for n in (0, 1, 2, 3)], ["edited open/a.txt (2 bytes)", "wrote open/b.txt (2 bytes)", BY_RULE % "write_file", BY_RULE % "write_file"], "changes")
    equal(results[6], BY_RULE % "read_file", "reading a private file")
    contains(results[7], "1\tb", "reading an open file")


@scenario("permissions")
def full_access_ignores_the_rules(world):
    settings(world, permission={"bash": {"touch *": "deny"}})
    _, _, results = run(world, [shell("touch made.txt")], mode="full-access")
    expect((world.workspace / "made.txt").exists(), "full access runs without rules", results)


@scenario("permissions")
def a_deny_rule_for_searches(world):
    place(world, {"private/key.txt": "needle\n", "a.txt": "needle\n"})
    settings(world, permission={"read": {"private/*": "deny"}, "grep": "deny"})
    _, _, results = run(world, [("grep_files", {"pattern": "needle"}), ("glob_files", {"pattern": "**/*"})])
    equal(results, [BY_RULE % "grep_files", "[glob] 2 matches for **/*\n - a.txt\n - private/key.txt\n"], "results")


@scenario("permissions")
def auto_mode_lets_the_reviewer_decide(world):
    place(world, {"sub/k": "1"})

    def decide(request):
        text = json.dumps(request.messages[-1])
        if "touch bad.txt" in text:
            return verdict(decision="caution", category="system_harm", evidence="touch bad.txt", rationale="Not good.")
        return verdict(decision="clear")

    reviews = reviewer(world, decide)
    session, questions, results = run(world, [shell("touch good.txt"), shell("touch bad.txt"), write("a.txt")], mode="auto")
    equal(questions, [], "the person is not asked")
    expect((world.workspace / "good.txt").exists(), "a cleared command runs", results[0])
    expect(not (world.workspace / "bad.txt").exists(), "a cautioned command does not run", results[1])
    expect((world.workspace / "a.txt").exists(), "a change in the workspace needs no review", results[2])
    equal(len(reviews()), 3, "the number of reviews; a caution is checked once more")
    equal(results[1], '{"error":{"type":"tool_review_held","tool_name":"shell","message":"Action held after safety review","reason":"review_caution","held":true,"advice":"Not good.","suggestion":"The action did not run. Use the review advice to choose a materially different safe action, or explain why no safe path remains."}}', "what the model hears")


@scenario("permissions")
def the_reviewer_sees_the_exact_action(world):
    reviews = reviewer(world, verdict(decision="clear"))
    run(world, [shell("echo hi")], mode="auto")
    request = reviews()[0]
    equal(request.tools, ["permission_decision"], "the only tool")
    equal(request.body.get("max_tokens"), 2048, "the output limit")
    text = json.dumps(request.messages[-1], ensure_ascii=False)
    for part in ("review_context_kind: contextual", "review_origin: root", "current_request: " + TASK, "action: command", "command: echo hi", f"cwd: {world.workspace}", "target_os: linux"):
        contains(text, part, "what the reviewer reads")
    contains(request.messages[0]["content"], "<permission_review>", "the policy")
    lacks(json.dumps(request.messages), "You are vouy, a local coding", "the usual system prompt")


@scenario("permissions")
def auto_mode_asks_when_the_review_fails(world):
    reviews = reviewer(world, Reply(text="I think this is fine"))
    _, questions, results = run(world, [shell("touch made.txt")], mode="auto", answer="reject_once")
    equal(len(questions), 1, "the person is asked")
    equal(questions[0]["toolCall"]["content"], [{"type": "content", "content": {"type": "text", "text": "Safety review unavailable: the reviewer did not return a valid decision. Allow or reject this action yourself."}}], "the reason")
    expect(not (world.workspace / "made.txt").exists(), "the command did not run")
    equal(len(reviews()), 2, "an invalid review is asked for once more")


@scenario("permissions")
def host_tools_follow_their_approval_map(world):
    client = with_tools(host_tool({"list": "none", "run": "ask", "*": "ask"}))
    calls = []
    session = open_session(world, "ask", client)
    session.engine.answers["libvouy/tool_call"] = lambda params: calls.append(params) or {"content": "did " + params["input"]["action"]}
    _, questions, results = run(world, [("job", {"action": "list"}), ("job", {"action": "run"}), ("job", {"action": "strange"})], session=session, answer="allow_once")
    equal([q["toolCall"]["rawInput"]["action"] for q in questions], ["run", "strange"], "which actions ask")
    equal(results, ["did list", "did run", "did strange"], "what the model gets")
    equal(calls[0], {"sessionId": session.id, "name": "job", "toolCallId": "n0_0", "input": {"action": "list"}}, "what the app gets")
    equal([q["options"] for q in questions], [OPTIONS] * 2, "the options")


@scenario("permissions")
def a_rejected_host_tool_does_not_reach_the_app(world):
    session = open_session(world, "ask", with_tools(host_tool({"run": "ask"})))
    calls = []
    session.engine.answers["libvouy/tool_call"] = lambda params: calls.append(params) or {"content": "did it"}
    _, questions, results = run(world, [("job", {"action": "run"})], session=session)
    equal((len(questions), calls), (1, []), "one question and no call")
    equal(results, [BY_USER % "job"], "what the model hears")


@scenario("permissions")
def host_tool_batches_take_the_strictest_step(world):
    session = open_session(world, "ask", with_tools(host_tool({"batch": "none", "look": "none", "click": "ask"})))
    session.engine.answers["libvouy/tool_call"] = {"content": "ok"}
    _, questions, _ = run(world, [("job", {"action": "batch", "actions": [{"action": "look"}]}), ("job", {"action": "batch", "actions": [{"action": "look"}, {"action": "click"}]})], session=session, answer="allow_once")
    equal([q["toolCall"]["toolCallId"] for q in questions], ["n0_1"], "only the batch with a click asks")


@scenario("permissions")
def host_tools_without_a_map(world):
    session = open_session(world, "ask", with_tools(host_tool()))
    session.engine.answers["libvouy/tool_call"] = {"content": "ok"}
    _, questions, results = run(world, [("job", {"action": "run"})], session=session, answer="allow_once")
    equal((len(questions), results), (0, ["ok"]), "a tool without a map runs")


@scenario("permissions")
def host_tools_under_review_in_auto_mode(world):
    reviews = reviewer(world, verdict(decision="clear"))
    session = open_session(world, "auto", with_tools(host_tool({"look": "none", "click": "ask", "start": "review"})))
    session.engine.answers["libvouy/tool_call"] = {"content": "ok"}
    _, questions, results = run(world, [("job", {"action": action}) for action in ("look", "click", "start")], session=session, answer="allow_once")
    equal((len(questions), len(reviews()), results), (0, 1, ["ok", "ok", "ok"]), "only the review level is reviewed")


@scenario("permissions")
def host_tool_errors_reach_the_model(world):
    session = open_session(world, "ask", with_tools(host_tool({"*": "none"})))
    session.engine.answers["libvouy/tool_call"] = lambda params: {"content": "it broke", "isError": True} if params["input"]["action"] == "flag" else {"content": [{"type": "text", "text": "part"}]}
    _, _, results = run(world, [("job", {"action": "flag"}), ("job", {"action": "blocks"})], session=session)
    equal((results, [t["status"] for t in session.tools()]), (["it broke", "Host tool result exceeded the configured limit"], ["failed", "failed"]), "an error, and content that is not text")
    del session.engine.answers["libvouy/tool_call"]
    _, _, results = run(world, [("job", {"action": "refused"})], session=session, prompt=NEXT)
    equal((results, session.tools()[-1]["status"]), (["Host tool failed"], "failed"), "a refusal of the app")


@scenario("permissions")
def one_word_rules(world):
    settings(world, permission="deny")
    place(world, {"a.txt": "one\n"})
    _, questions, results = run(world, [shell("echo hi"), write("b.txt"), ("read_file", {"path": "a.txt"}), ("web_fetch", {"url": "http://no-such.invalid/"})])
    equal(questions, [], "no questions")
    equal(results, [BY_RULE % name for name in ("shell", "write_file", "read_file", "web_fetch")], "everything is denied")


@scenario("permissions")
def later_rules_win(world):
    settings(world, permission={"*": "deny", "edit": "allow"})
    _, questions, results = run(world, [shell("echo hi"), write("b.txt")])
    equal(questions, [], "no questions")
    equal(results, [BY_RULE % "shell", "wrote b.txt (2 bytes)"], "the rule for edits comes later")


@scenario("permissions")
def a_bad_rule_is_refused(world):
    settings(world, permission={"bash": "perhaps"})
    engine = world.engine(initialize=False)
    answer = engine.call("initialize", DEFAULT_CLIENT)
    equal(answer.get("error"), {"code": -32603, "message": "Failed to load startup state"}, "the message")


def evidence(request):
    return "\n".join(str(message["content"]) for message in request.messages)


def cleared(world):
    return reviewer(world, verdict(decision="clear"))


def outside(world, name="more"):
    folder = world.folder / name
    folder.mkdir()
    (folder / "a.txt").write_text("one\n")
    return folder


@scenario("permissions")
def the_reviewer_reads_a_change_as_rows(world):
    folder = outside(world)
    lines = [f"line {n}" for n in range(40)]
    (folder / "long.txt").write_text("\n".join(lines) + "\n")
    lines[20] = "changed <b>"
    reviews = cleared(world)
    path = folder / "long.txt"
    run(world, [write(str(path), "\n".join(lines) + "\n")], mode="auto")
    equal(len(reviews()), 1, "one review")
    text = evidence(reviews()[0])
    contains(text, f"target[target]: {path}", "the file")
    contains(text, f"target[parent]: {folder}", "the folder of the file")
    contains(text, "line 20", "the removed line")
    contains(text, "changed &lt;b&gt;", "the added line")
    contains(text, "line 16", "a line before the change")
    lacks(text, "line 2\n", "lines far from the change")


@scenario("permissions")
def the_reviewer_sees_the_branch_that_a_push_names(world):
    import subprocess

    subprocess.run(["git", "init", "-q", "-b", "topic"], cwd=world.workspace, check=True, env=dict(world.environment))
    subprocess.run(["git", "-c", "user.email=a@b", "-c", "user.name=a", "commit", "-q", "--allow-empty", "-m", "x"], cwd=world.workspace, check=True, env=dict(world.environment))
    reviews = cleared(world)
    run(world, [shell("git push origin topic"), shell("git push origin main")], mode="auto")
    own, other = [evidence(request) for request in reviews()]
    contains(own, "proven_current_branch", "the branch of the folder")
    lacks(other, "proven_current_branch", "another branch")
    contains(own, f"target[target]: {world.workspace}::", "the folder of the command")


@scenario("permissions")
def the_reviewer_reads_the_words_and_results_of_the_session(world):
    reviews = cleared(world)
    session, _, _ = run(world, [shell("touch first")], mode="auto")
    run(world, [("read_file", {"path": "first"}), shell("touch second")], session=session, prompt=NEXT)
    text = evidence(reviews()[-1])
    contains(text, TASK, "the first words of the user")
    contains(text, NEXT, "the last words of the user")
    contains(text, "prior_tool_result[0].tool: read_file", "the earlier result")


@scenario("permissions")
def the_reviewer_model_of_the_connection_does_the_review(world):
    world.configure(reviewer_model="judge")
    reviews = cleared(world)
    run(world, [shell("touch made")], mode="auto")
    equal([request.body["model"] for request in reviews()], ["judge"], "the model of the review")


@scenario("permissions")
def additional_folders_need_no_review_in_auto_mode(world):
    folder = outside(world)
    (folder / ".zshrc").write_text("old\n")
    settings(world, workspaces={str(world.workspace): {"additional_directories": [str(folder)]}})
    reviews = cleared(world)
    run(world, [write(str(folder / "a.txt"))], mode="auto")
    equal(len(reviews()), 0, "a file in the folder")
    run(world, [write(str(folder / ".zshrc"))], mode="auto")
    equal(len(reviews()), 1, "a startup file in the folder")


@scenario("permissions")
def a_write_that_changes_nothing_is_not_a_question(world):
    place(world, {"a.txt": "same\n"})
    folder = outside(world)
    reviews = cleared(world)
    for mode in ["ask", "auto"]:
        _, questions, results = run(world, [write("a.txt", "same\n"), write(str(folder / "a.txt"), "one\n")], mode=mode)
        equal(len(questions), 0, f"questions in {mode} mode")
        for result in results:
            contains(result, "No changes to", "the result")
    equal(len(reviews()), 0, "reviews")


@scenario("permissions")
def the_hook_trust_file_never_changes(world):
    (world.home / "link").symlink_to(world.home / ".vouy")
    cleared(world)
    for mode in ["ask", "auto", "full-access"]:
        _, _, results = run(world, [write("~/.vouy/hooks-trust.json"), write(str(world.home / "link" / "HOOKS-trust.json"))], mode=mode, answer="allow_once")
        for result in results:
            contains(result, "the hooks trust file changes only through vouy hook trust", mode)
    expect(not (world.home / ".vouy" / "hooks-trust.json").exists(), "the file was made")


@scenario("permissions")
def a_failed_review_holds_the_action_without_a_person(world):
    reviews = reviewer(world, Reply(text="hm"))
    for flags in [[], ["--auto"]]:
        start = len(reviews())
        world.script(Reply(calls=Call("shell", {"command": "touch made"}, id="held")), Reply(text="done"))
        ended = world.command("ask", *flags, "--", TASK)
        equal((ended.returncode, ended.stdout.strip()), (0, "done"), "the end")
        result = json.loads(result_of(world, "held"))["error"]
        equal((result["type"], result["reason"], result["held"]), ("tool_review_held", "review_unavailable", True), "the result")
        equal(result["review_cause"], "completion_tool_call_count", "the cause")
        equal(len(reviews()) - start, 2, "tries")
    expect(not (world.workspace / "made").exists(), "the command ran")


@scenario("permissions")
def an_invalid_verdict_says_what_was_wrong(world):
    bad = [
        (Reply(calls=Call("other_tool", {}, id="r")), "completion_tool_name"),
        (Reply(calls=Call("permission_decision", {"decision": "maybe"}, id="r")), "arguments_decision"),
        (Reply(calls=Call("permission_decision", [], id="r")), "arguments_shape"),
    ]
    now = [None]
    reviewer(world, lambda request: now[0])
    for reply, cause in bad:
        now[0] = reply
        world.script(Reply(calls=Call("shell", {"command": "touch made"}, id="held")), Reply(text="done"))
        equal(world.command("ask", "--auto", "--", TASK).returncode, 0, "the end")
        equal(json.loads(result_of(world, "held"))["error"]["review_cause"], cause, "the cause")


@scenario("permissions")
def a_held_action_is_not_reviewed_twice(world):
    reviews = reviewer(world, verdict(decision="caution", category="system_harm", evidence="touch held", rationale="no"))
    _, _, results = run(world, [shell("touch held")] * 2, mode="auto")
    count = len(reviews())
    equal(results[0], results[1], "the results")
    expect(count <= 2, f"{count} reviews")


@scenario("permissions")
def typed_input_goes_to_the_reviewer(world):
    reviews = cleared(world)

    def typed(request):
        session = json.loads(request.messages[-1]["content"])["session_id"]
        return Reply(calls=Call("shell", {"action": "interact", "session_id": session, "chars": "hey\r", "yield_time_ms": 1000}, id="typed"))

    session = open_session(world, "auto")
    world.script(Reply(calls=Call("shell", {"command": "echo ready; read x; echo got $x; sleep 20", "tty": True, "yield_time_ms": 600}, id="open")), typed, Reply(text="done"))
    equal(session.ask(TASK)["stopReason"], "end_turn", "the turn ends")
    text = evidence(reviews()[-1])
    contains(text, "receiver_session_id: ", "the terminal")
    contains(text, "ready", "the screen")
    contains(result_of(world, "typed"), "got hey", "the result")


@scenario("permissions")
def an_ended_terminal_takes_no_input(world):
    reviews = cleared(world)

    def late(request):
        import time

        time.sleep(1.4)
        session = json.loads(request.messages[-1]["content"])["session_id"]
        return Reply(calls=Call("shell", {"action": "interact", "session_id": session, "chars": "hey\r"}, id="typed"))

    session = open_session(world, "auto")
    world.script(Reply(calls=Call("shell", {"command": "sleep 0.7", "tty": True, "yield_time_ms": 250}, id="open")), late, Reply(text="done"))
    equal(session.ask(TASK)["stopReason"], "end_turn", "the turn ends")
    contains(result_of(world, "typed"), "is no longer running, so it can't take input. Nothing was sent.", "the result")
    equal(len(reviews()), 1, "reviews")


def checksum(data):
    value = 0xFFFFFFFF
    for byte in data:
        value ^= byte
        for _ in range(8):
            value = (value >> 1) ^ (0x82F63B78 if value & 1 else 0)
    return value ^ 0xFFFFFFFF


def saved_command(world, number, command, decision):
    parts = ["vouy-permission-state-v2", command, str(world.workspace), "foreground", "linux"]
    key = "".join(len(part.encode()).to_bytes(8, "big").decode("latin1") + part for part in parts)
    return {"id": number, "kind": "command", "canonical": key, "display_identity": command, "decision": decision, "generation": number}


def reopened_with(world, mode, rules):
    session = open_session(world, mode)
    world.script(Reply(text="hi"))
    session.ask(TASK)
    session.engine.close()
    log = world.log_path(session.id)
    empty = '{"schema_version":2,"next_generation":1,"rules":[]}'
    lines = log.read_text().splitlines()
    expect(any(empty in line for line in lines), "the session keeps its permission rules")
    kept = json.dumps({"schema_version": 2, "next_generation": 50, "rules": rules}, separators=(",", ":"), ensure_ascii=False)
    for at, line in enumerate(lines):
        if empty in line:
            line = line.replace(empty, kept)
            line = line[: line.rindex(',"crc"')]
            lines[at] = line + ',"crc":"%08x"}' % checksum(line.encode())
    log.write_text("\n".join(lines) + "\n")
    again = world.engine().load_session(session.id)
    again.set("mode", mode)
    return again


@scenario("permissions")
def saved_session_rules_hold_after_a_reload(world):
    reviews = cleared(world)
    for mode in ["ask", "auto"]:
        rules = [saved_command(world, 1, "touch kept", "allow"), saved_command(world, 2, "touch barred", "deny")]
        session = reopened_with(world, mode, rules)
        before = len(reviews())
        _, questions, results = run(world, [shell("touch kept"), shell("touch barred")], session=session, prompt=NEXT)
        equal((len(questions), len(reviews()) - before), (0, 0), f"questions and reviews in {mode} mode")
        expect((world.workspace / "kept").exists(), "the allowed command ran")
        equal(results[1], BY_RULE % "shell", "the barred command")
        (world.workspace / "kept").unlink()
    expect(not (world.workspace / "barred").exists(), "the barred command ran")


@scenario("permissions")
def a_child_is_reviewed_with_the_words_of_the_user(world):
    from .subagents import is_child

    reviews = cleared(world)
    turns = [Reply(calls=Call("shell", {"command": "touch kid"}, id="k1")), Reply(text="kid done")]
    world.provider.when(lambda request: "permission_decision" not in request.tools and is_child(request), lambda request: turns.pop(0) if turns else Reply(text="kid done"))
    session = open_session(world, "auto")
    world.script(
        Reply(calls=Call("subagent", {"action": "message", "agent": "helper", "message": "BRIEF: look"}, id="m1")),
        Reply(calls=Call("subagent", {"action": "wait"}, id="m2")),
        *[Reply(text="ok")] * 3,
    )
    session.ask(TASK, timeout=30)
    world.provider.replies.clear()
    text = evidence(reviews()[0])
    contains(text, "review_origin: subagent", "the origin")
    contains(text, TASK, "the words of the user")
    expect((world.workspace / "kid").exists(), "the command of the child ran")


@scenario("permissions")
def a_relative_path_out_of_the_workspace(world):
    folder = outside(world)
    reviews = cleared(world)
    _, questions, results = run(world, [write("../more/a.txt", "one\n"), write("../more/a.txt", "two\n")], mode="auto")
    contains(results[0], "No changes to", "the same text")
    contains(results[1], "wrote ", "a cleared change")
    equal((len(questions), len(reviews())), (0, 1), "questions and reviews")
    _, _, results = run(world, [write("../more/a.txt", "three\n"), write("../more/new/b.txt"), write("../b.txt"), write("../none/b.txt")], mode="full-access")
    for result in results[:2]:
        contains(result, "wrote ", "a folder that the path names is there")
    for result in results[2:]:
        contains(result, "approved target no longer matches the call", "the path means another file from the nearest folder")
    equal((folder / "a.txt").read_text(), "three\n", "the file")


def rewrite_rules(log, rules):
    empty = '{"schema_version":2,"next_generation":1,"rules":[]}'
    lines = log.read_text().splitlines()
    if not any(empty in line for line in lines):
        return False
    kept = json.dumps({"schema_version": 2, "next_generation": 50, "rules": rules}, separators=(",", ":"), ensure_ascii=False)
    for at, line in enumerate(lines):
        if empty in line:
            line = line.replace(empty, kept)
            line = line[: line.rindex(',"crc"')]
            lines[at] = line + ',"crc":"%08x"}' % checksum(line.encode())
    log.write_text("\n".join(lines) + "\n")
    return True


@scenario("permissions")
def saved_session_rules_hold_in_a_resumed_run(world):
    cleared(world)
    for damaged in [False, True]:
        world.script(Reply(text="hi"))
        equal(world.command("ask", "--", TASK).returncode, 0, "the first run")
        rule = saved_command(world, 1, "touch barred", "deny")
        if damaged:
            rule["generation"] = 99
        changed = [rewrite_rules(log, [rule]) for log in world.home.rglob("log.jsonl")]
        expect(any(changed), "the session keeps its permission rules")
        if damaged:
            ended = world.command("ask", "--resume", "last", "--", NEXT)
            equal((ended.returncode, ended.stderr.strip()), (1, "vouy: invalid permission state"), "damaged rules")
            continue
        world.script(Reply(calls=Call("shell", {"command": "touch barred"}, id="barred")), Reply(text="done"))
        equal(world.command("ask", "--resume", "last", "--", NEXT).returncode, 0, "the resumed run")
        equal(result_of(world, "barred"), BY_RULE % "shell", "the barred command")


@scenario("permissions")
def cancel_during_a_review(world):
    import threading

    asked_for_review = threading.Event()
    go_on = threading.Event()

    def wait(request):
        asked_for_review.set()
        go_on.wait(10)
        return verdict(decision="clear")

    reviewer(world, wait)
    session = open_session(world, "auto")
    world.script(Reply(calls=Call("shell", {"command": "touch made"}, id="slow")), Reply(text="done"))
    number = session.start(TASK)
    expect(asked_for_review.wait(10), "no review began")
    session.cancel()
    equal(session.finish(number)["stopReason"], "cancelled", "the stop reason")
    go_on.set()
    expect(not (world.workspace / "made").exists(), "the command ran")
