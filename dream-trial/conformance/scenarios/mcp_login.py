import time

from lib import equal, scenario

from ._mcp_login import LoginServer, save_login, saved_login
from .mcp import NEXT, PROFILE, TASK, exchange, open_session, profile, use

STALE = "MCP server 'web' needs a login: web refused the saved login (invalid_token: \"The token is stale\"). Ask the user to run vouy mcp login web in a terminal, then try again."
NOT_RENEWED = "MCP server 'web' is unavailable: its login couldn't be renewed: the sign-in server didn't answer; vouy tries again"
NOT_RENEWED_NOW = "MCP server 'web' ended the call: its login couldn't be renewed because the sign-in server didn't answer. The tool didn't run; try again shortly."


class NewTokens(dict):
    def __init__(self):
        super().__init__()
        self.count = 1

    def pop(self, name, other=None):
        self.count += 1
        return f"a{self.count}", f"r{self.count}"


class NothingGood(set):
    def add(self, item):
        pass


def said(text):
    return '{"server":"web","tool":"mcp_web_say","result":{"content":[{"type":"text","text":"said ' + text + '"}],"isError":false}}'


def calls(world, server, count, before=None, change=None, **login):
    try:
        if before:
            before(server)
        save_login(world, server, **login)
        profile(world, web={"type": "http", "url": server.url})
        session = open_session(world, "full-access", **PROFILE)
        results = []
        for at in range(count):
            if at == 1 and change:
                change(server)
            results.append(exchange(world, session, use("mcp_web_say", {"text": str(at)}), prompt=NEXT if at else TASK)[0])
        return results
    finally:
        server.close()


def go_stale(server):
    server.good.clear()


def go_stale_for_good(server):
    server.good.clear()
    server.refresh.clear()


def sign_in_goes_down(server):
    server.good.clear()
    server.token_status = 503


def nothing_works(server):
    server.good = NothingGood()
    server.refresh = NewTokens()


@scenario("mcp", timeout=40)
def an_old_login_is_renewed_before_the_start(world):
    server = LoginServer()
    equal(calls(world, server, 1, go_stale, left=-10), [said("0")], "the result")
    equal({token for _, token in server.seen}, {"a2"}, "the tokens the server saw")
    equal(server.tokens, ["r1"], "the renewals")
    equal(saved_login(world), [("a2", "r2")], "the saved login")


@scenario("mcp", timeout=40)
def a_login_that_ends_during_a_session_is_renewed(world):
    server = LoginServer()
    equal(calls(world, server, 2, change=go_stale), [said("0"), said("1")], "the results")
    equal(server.calls(), ["a1", "a1", "a2"], "the tokens of the calls")
    equal(server.tokens, ["r1"], "the renewals")


@scenario("mcp", timeout=40)
def a_login_is_renewed_before_it_runs_out(world):
    server = LoginServer()
    equal(calls(world, server, 2, change=lambda server: time.sleep(2), left=31), [said("0"), said("1")], "the results")
    equal(server.calls(), ["a1", "a2"], "the tokens of the calls")
    equal(server.tokens, ["r1"], "the renewals")


@scenario("mcp", timeout=40)
def a_refused_renewal_drops_the_login(world):
    server = LoginServer()
    equal(calls(world, server, 3, change=go_stale_for_good)[1:], [STALE.replace("web refused the saved login (invalid_token: \"The token is stale\")", "The sign-in server refused to renew the saved login (invalid_grant)")] * 2, "the results")
    equal(server.tokens, ["r1"], "the renewals")
    equal(saved_login(world), [], "the saved login")


@scenario("mcp", timeout=40)
def a_server_is_left_alone_until_there_is_a_login(world):
    server = LoginServer()
    calls(world, server, 3, go_stale_for_good, left=-10)
    equal(server.seen, [], "what the server saw")
    equal(server.tokens, ["r1"], "the renewals")


@scenario("mcp", timeout=40)
def a_new_login_is_taken_up(world):
    server = LoginServer()

    def sign_in(server):
        server.good.add("b1")
        save_login(world, server, access="b1", refresh="q1")

    equal(calls(world, server, 2, go_stale_for_good, sign_in, left=-10)[1], said("1"), "the second result")
    equal(server.calls(), ["b1"], "the tokens of the calls")


@scenario("mcp", timeout=40)
def a_silent_sign_in_server_keeps_the_login(world):
    server = LoginServer()
    equal(calls(world, server, 3, change=sign_in_goes_down), [said("0"), NOT_RENEWED_NOW, NOT_RENEWED_NOW], "the results")
    equal(set(server.calls()), {"a1"}, "the tokens of the calls")
    equal(server.tokens, ["r1", "r1"], "the renewals")
    equal(saved_login(world), [("a1", "r1")], "the saved login")


@scenario("mcp", timeout=40)
def a_silent_sign_in_server_at_the_start(world):
    server = LoginServer()

    def comes_back(server):
        server.token_status = 200

    equal(calls(world, server, 3, sign_in_goes_down, comes_back, left=-10), [NOT_RENEWED, said("1"), said("2")], "the results")
    equal({token for _, token in server.seen}, {"a2"}, "the tokens the server saw")
    equal(saved_login(world), [("a2", "r2")], "the saved login")


@scenario("mcp", timeout=40)
def a_refused_new_login_is_not_renewed_in_a_loop(world):
    server = LoginServer()
    equal(calls(world, server, 3, nothing_works), [STALE] * 3, "the results")
    equal([token for _, token in server.seen], ["a1", "a2"], "the tokens the server saw")
    equal(server.tokens, ["r1"], "the renewals")
