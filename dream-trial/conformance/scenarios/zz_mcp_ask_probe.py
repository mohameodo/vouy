import copy, json, time
from pathlib import Path
from lib import DEFAULT_CLIENT, Failure, scenario
from .mcp import *
from ._bench import *
ASKER = str(Path(__file__).parent / "_mcp_asker.py")
def client(**modes):
    c = copy.deepcopy(DEFAULT_CLIENT); c["clientCapabilities"]["elicitation"] = modes; return c
FORM={"message":"Which <b> team?\x1b[1m","requestedSchema":{"type":"object","properties":{"team":{"type":"string","title":"Team","enum":["a","b"],"enumNames":["A","B"]},"n":{"type":"integer","minimum":1,"maximum":5,"default":2}},"required":["team"],"$schema":"x"}}
OK={"message":"Name?","requestedSchema":{"type":"object","properties":{"name":{"type":"string","minLength":2}},"required":["name"]}}
SECRET={"message":"Key?","requestedSchema":{"type":"object","properties":{"apiKey":{"type":"string"}}}}
BAD={"message":"Bad","requestedSchema":{"type":"object","properties":{"x":{"type":"object"}}}}
FMT={"message":"Fmt","requestedSchema":{"type":"object","properties":{"x":{"type":"string","format":"hostname"}}}}
def URL(u="https://example.test/a?b=1", id="E1"): 
    d={"mode":"url","message":"Open it","url":u}
    if id: d["elicitationId"]=id
    return d
def run(w, args, answer, modes=None, notes=True, **env):
    c = client(**(modes if modes is not None else {"form":{},"url":{}}))
    if modes is None and False: pass
    if not notes: c["clientCapabilities"].pop("session")
    env.setdefault("SERVER_LOG", str(w.folder/"demo.log"))
    server={"name":"demo","command":python(),"args":[ASKER],"env":[{"name":k,"value":v} for k,v in env.items()]}
    session=open_session(w,"full-access",client=c,mcpServers=[server])
    e=session.engine
    seen=[]
    def reply(p):
        seen.append(p); 
        a = answer[min(len(seen),len(answer))-1] if isinstance(answer,list) else answer
        if isinstance(a,Exception): raise a
        return a
    e.answers["elicitation/create"]=reply
    t=time.monotonic()
    out=exchange(w, session, use("mcp_demo_ask", args))[0]
    out+=f" [{time.monotonic()-t:.1f}s]"
    others=[m for m in e.received if m.get("method") not in ("session/update","session/request_permission","elicitation/create",None)]
    lg=log(w)
    raise Failure("\n".join(["out: "+out]+["seen: "+json.dumps({k:v for k,v in p.items() if k!='sessionId'}) for p in seen]+["other: "+json.dumps(m) for m in others]+[f"notices: {session.notices()}"]+["init: "+json.dumps(m) for m in lg if m.get("method") in ("initialize","server/discover")][-2:]+["srv: "+json.dumps(m)[:700] for m in lg if m.get("method") in ("tools/call",None)]+["upd: "+json.dumps(u) for u in session.updates() if u["sessionUpdate"] not in("available_commands_update","usage_update","agent_message_chunk","user_message_chunk")]))
A={"action":"accept","content":{"name":"Bob"}}
CASES={
 "form": lambda w,**k: run(w,{"questions":[FORM]},{"action":"accept","content":{"team":"a","n":3},"extra":1},**k),
 "ok2": lambda w,**k: run(w,{"questions":[OK,OK]},[A,{"action":"decline","content":{"name":"no"}}],**k),
 "cancel": lambda w,**k: run(w,{"questions":[OK,OK]},[{"action":"cancel"},A],**k),
 "wrong": lambda w,**k: run(w,{"questions":[OK,OK]},[{"action":"accept","content":{"name":"x"}},{"action":"accept"}],**k),
 "odd": lambda w,**k: run(w,{"questions":[OK,OK]},[{"action":"zap"},{}],**k),
 "err": lambda w,**k: run(w,{"questions":[OK]},ValueError("x"),**k),
 "secret": lambda w,**k: run(w,{"questions":[SECRET]},A,**k),
 "bad": lambda w,**k: run(w,{"questions":[BAD]},A,**k),
 "fmt": lambda w,**k: run(w,{"questions":[FMT]},A,**k),
 "url": lambda w,**k: run(w,{"questions":[URL(id="E1" if "SERVER_MODERN" not in k else None)]},{"action":"accept"},**k),
 "urlno": lambda w,**k: run(w,{"questions":[URL(id="E1" if "SERVER_MODERN" not in k else None)]},{"action":"decline"},**k),
 "urlbad": lambda w,**k: run(w,{"questions":[URL("http://example.test/x",id="E1" if "SERVER_MODERN" not in k else None)]},{"action":"accept"},**k),
 "urljs": lambda w,**k: run(w,{"questions":[URL("javascript:x",id="E1" if "SERVER_MODERN" not in k else None)]},{"action":"accept"},**k),
 "nocap": lambda w,**k: run(w,{"questions":[OK]},A,modes={},**k),
 "formonly": lambda w,**k: run(w,{"questions":[URL(id="E1" if "SERVER_MODERN" not in k else None)]},{"action":"accept"},modes={"form":{}},**k),
 "nonotice": lambda w,**k: run(w,{"questions":[SECRET]},A,notes=False,**k),
}
for name,fn in CASES.items():
    for era,extra in (("old",{}),("new",{"SERVER_MODERN":"1"})):
        def f(w,fn=fn,extra=extra): fn(w,**extra)
        f.__name__=f"{era}_{name}"
        scenario("zz",timeout=40)(f)
@scenario("zz",timeout=40)
def old_june(w): run(w,{"questions":[FORM,URL()]},{"action":"accept","content":{"team":"a"}},SERVER_VERSION="2025-06-18")
@scenario("zz",timeout=40)
def old_giveup(w): 
    run(w,{"questions":[OK],"give_up":1},None)
@scenario("zz",timeout=40)
def new_rounds(w): run(w,{"rounds":[[OK],[],[OK,OK]]},A,SERVER_MODERN="1")
@scenario("zz",timeout=40)
def new_many(w): run(w,{"rounds":[[]]*12},A,SERVER_MODERN="1")
