#!/usr/bin/env python3
import argparse
import fnmatch
import importlib
import json
import os
import shutil
import sys
import tempfile
import threading
import time
import traceback
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE))

from lib import SCENARIOS, Failure, Skip, World, windows

MOST_JOBS = 3


def options():
    parser = argparse.ArgumentParser(description="Runs black-box scenarios against a Vouy engine.")
    parser.add_argument("engine", nargs="?", help="engine program; the suite adds its own arguments")
    parser.add_argument("--only", action="append", default=[], metavar="PATTERN", help="part of a name or a pattern such as 'provider.*retry*'; repeatable")
    parser.add_argument("--group", action="append", default=[], help="only this group; repeatable")
    parser.add_argument("--jobs", type=int, default=2, help="scenarios at once, 1 to 3")
    parser.add_argument("--timeout-factor", type=float, default=1.0, help="multiplies every scenario's time limit")
    parser.add_argument("--json", metavar="FILE", help="write the results as JSON; - for stdout")
    parser.add_argument("--interop", metavar="OTHER_ENGINE", help="second engine for sessions that change hands")
    parser.add_argument("--work", metavar="FOLDER", help="where the throwaway folders go")
    parser.add_argument("--keep", action="store_true", help="keep the folders of failed scenarios")
    parser.add_argument("--windows", action="store_true", help="the engine is a Windows program behind windows/engine.py, see that folder")
    parser.add_argument("--list", action="store_true", help="list the scenarios")
    return parser.parse_args()


def load():
    for path in sorted((HERE / "scenarios").glob("*.py")):
        if not path.name.startswith("_"):
            importlib.import_module(f"scenarios.{path.stem}")


def wanted(entry, args):
    if args.group and entry.group not in args.group:
        return False
    name = entry.full_name
    return not args.only or any(part in name or fnmatch.fnmatch(name, part) for part in args.only)


def describe(problem):
    place = next((f for f in reversed(traceback.extract_tb(problem.__traceback__)) if "/scenarios/" in f.filename), None)
    where = f"\n  at: {Path(place.filename).name}:{place.lineno} {place.line}" if place else ""
    if isinstance(problem, (Failure, Skip)):
        return f"{problem}{where}"
    if isinstance(problem, (KeyError, IndexError, TypeError, StopIteration)) and place:
        return f"something the scenario reads is missing ({type(problem).__name__}: {problem}){where}"
    if isinstance(problem, FileNotFoundError) and place:
        return f"this file or folder is missing: {problem.filename}{where}"
    return "".join(traceback.format_exception(problem)).strip()


def attempt(entry, args):
    began = time.monotonic()
    result = {"name": entry.full_name, "group": entry.group, "status": "pass"}
    if entry.interop and not args.interop:
        return {**result, "status": "skip", "seconds": 0, "reason": "needs --interop OTHER_ENGINE"}
    if args.windows and entry.full_name in windows.UNREACHABLE:
        return {**result, "status": "skip", "seconds": 0, "reason": windows.UNREACHABLE[entry.full_name]}
    limit = entry.timeout * args.timeout_factor
    folder = tempfile.mkdtemp(prefix="conform-", dir=args.work)
    world = None
    outcome = []

    def body():
        try:
            entry.run(world)
            world.check_clean()
        except BaseException as problem:
            outcome.append(problem)

    try:
        world = World([args.engine], folder, limit, [args.interop] if args.interop else None)
        worker = threading.Thread(target=body, daemon=True)
        worker.start()
        worker.join(limit + 1)
        problem = outcome[0] if outcome else (Failure(f"the scenario took longer than {limit:g} seconds") if worker.is_alive() else None)
    except Exception as error:
        problem = error
    if isinstance(problem, Skip):
        result.update(status="skip", reason=str(problem))
    elif problem is not None:
        result.update(status="fail", reason=describe(problem), log=world.log() if world else "")
    if world:
        world.close()
    if args.keep and result["status"] == "fail":
        result["folder"] = folder
    else:
        shutil.rmtree(folder, ignore_errors=True)
    result["seconds"] = round(time.monotonic() - began, 2)
    return result


def show(result):
    print(f"{result['status'].upper():4} {result['seconds']:6.2f}s {result['name']}", flush=True)
    if result["status"] == "skip":
        print(f"  {result['reason']}")
    if result["status"] == "fail":
        print("  " + result["reason"].replace("\n", "\n  "))
        print(result["log"])
        if "folder" in result:
            print(f"  folder: {result['folder']}")
        sys.stdout.flush()


def main():
    args = options()
    windows.on = args.windows
    load()
    chosen = [entry for entry in SCENARIOS if wanted(entry, args)]
    if args.list:
        for entry in chosen:
            print(entry.full_name + (" (needs --interop)" if entry.interop else ""))
        return 0
    if not args.engine:
        print("Name the engine program to test.", file=sys.stderr)
        return 2
    args.engine = os.path.abspath(args.engine)
    args.interop = os.path.abspath(args.interop) if args.interop else None
    for program in filter(None, (args.engine, args.interop)):
        if not os.access(program, os.X_OK) or os.path.isdir(program):
            print(f"This is not a program: {program}", file=sys.stderr)
            return 2
    if not chosen:
        print("No scenario has such a name.", file=sys.stderr)
        return 2
    if args.work:
        args.work = os.path.abspath(args.work)
        os.makedirs(args.work, exist_ok=True)
    began = time.monotonic()
    lock = threading.Lock()
    results = []

    def one(entry):
        result = attempt(entry, args)
        with lock:
            results.append(result)
            show(result)

    with ThreadPoolExecutor(max(1, min(MOST_JOBS, args.jobs))) as pool:
        list(pool.map(one, chosen))
    counts = {status: sum(r["status"] == status for r in results) for status in ("pass", "fail", "skip")}
    seconds = round(time.monotonic() - began, 2)
    print(f"{counts['pass']} passed, {counts['fail']} failed, {counts['skip']} skipped in {seconds}s", flush=True)
    if args.json:
        order = {entry.full_name: number for number, entry in enumerate(chosen)}
        summary = {"engine": args.engine, "interop": args.interop, "seconds": seconds, **counts, "results": sorted(results, key=lambda r: order[r["name"]])}
        text = json.dumps(summary, indent=2, ensure_ascii=False)
        if args.json == "-":
            print(text)
        else:
            Path(args.json).write_text(text + "\n")
    return 1 if counts["fail"] else 0


if __name__ == "__main__":
    sys.exit(main())
