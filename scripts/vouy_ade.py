"""Local ADEBench adapter. Fresh SQLite in memory via test stdio, no LLM.
Original dates and structured entity/attribute keys are passed as native tags.
Episodes use newline-separated input and output. No live user profile."""
import atexit
import json
import os
import re
import subprocess
import time

from adebench.sets import current


class Vouy:
    def __init__(self):
        self.proc = subprocess.Popen(
            [os.environ["VOUY_MEMORY_TEST_EXE"], "--ignored", "--exact",
             "memory::isolated_tool_stdio", "--nocapture"],
            env=dict(os.environ, VOUY_MEMORY_TEST_STDIO="1"),
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf8",
        )
        atexit.register(self.close)
        self.calls = []
        w = current()
        for row in w.cards:
            self.add("card", row["text"], row.get("date"))
        for row in w.facts:
            key = ""
            if row.get("entity") and row.get("attribute"):
                key = f"setting:{row['entity']}.{row['attribute']}"
            self.add("fact", row["text"], row.get("date"), key)
        for row in w.corrections:
            self.add("correction", row["content"])
        for row in w.aliases:
            self.add("alias", row["alias"] + " = " + row["canonical"])
        for row in w.episodes:
            self.add("episode", row["input"] + "\n" + row["output"], row["created_at"])

    def close(self):
        self.proc.stdin.close()
        self.proc.wait(timeout=10)

    def call(self, action, **args):
        print(json.dumps(dict(action=action, **args)), file=self.proc.stdin, flush=True)
        for line in self.proc.stdout:
            if line.startswith("VOUY "):
                response = json.loads(line[5:])
                if "Err" in response:
                    raise RuntimeError(response["Err"])
                return response["Ok"]
        raise RuntimeError("Memory test process stopped")

    def add(self, category, content, date=None, key=""):
        result = self.call("add", category=category, scope="global", content=content,
                           tags=(key + (" date:" + date[:10] if date else "")).strip())
        return re.search(r"#(\d+)", result)[1]

    def write_fact(self, text):
        return self.add("fact", text)

    def import_memory(self, text, written_at):
        return self.add("fact", text, written_at)

    def forget_memory(self, memory_id):
        return bool(self.call("delete", id=int(memory_id)))

    @staticmethod
    def episode(row):
        question, _, answer = row["content"].partition("\n")
        return dict(input_summary=question, output_summary=answer,
                    created_at=row["tags"].removeprefix("date:"))

    def door_text(self, query, door):
        start = time.perf_counter()
        text = self.call("search", query=query)
        self.calls.append(dict(door=door, ms=(time.perf_counter()-start)*1000,
                               chars=len(text), http=200))
        rows = json.loads(text)["matches"]
        return text, dict(
            semantic=[dict(source="keyword", content=r["content"]) for r in rows
                      if r["category"] != "episode"],
            episodic=[self.episode(r) for r in rows if r["category"] == "episode"],
        )

    def ask(self, query):
        return self.door_text(query, self.doors()[0])[1]

    def recent_days(self, n):
        return sorted({r["tags"][5:] for r in json.loads(self.call("list"))["memories"]
                       if r["category"] == "episode" and r["tags"].startswith("date:")},
                      reverse=True)[:n]

    def episodes_of_day(self, day, limit):
        rows = json.loads(self.call("search", query="", date=day, limit=25))["matches"]
        return [self.episode(r) for r in rows if r["category"] == "episode"][:limit]

    def health(self): return self.proc.poll() is None
    def health_report(self): return {"backend": "Vouy SQLite in memory", "setup": __doc__}, []
    def doors(self): return ["memory_manage"]
    def measured_doors(self): return self.doors()
    def traces(self): return self.calls
    def event_date_share(self): return tuple(json.loads(self.call("_test_date_counts")))
    def warm_up(self):
        start = time.perf_counter()
        self.call("search", query="warm up")
        return (time.perf_counter() - start) * 1000
    def probe_doors(self, questions): pass
    def door_cut(self, door): return None

    # No equivalent dedicated APIs in memory_manage.
    def signed_episodes(self, prefix): return 0
    def cards(self): return []
    def corrections(self): return []
    def aliases(self): return []
    def update_trace(self): return {}
    def working_read(self, session, key): return None
    def working_clear(self, session): pass
    def working_age_minutes(self, session, key): return None
    def working_write(self, session, key, value, ttl_hours): return False
    def file_search(self, query, limit): return []
    def graph_edges(self, entity): return 0
    def graph_orphans(self): return 0, 0
    def graph_counts(self): return {}
