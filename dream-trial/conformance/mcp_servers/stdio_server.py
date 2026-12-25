import argparse
import json
import os
import signal
import subprocess
import sys
import threading

from tool_server import ToolServer


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--era", default="legacy", choices=["legacy", "modern", "old"])
    parser.add_argument("--log")
    parser.add_argument("--silent", action="store_true")
    parser.add_argument("--stubborn", action="store_true")
    parser.add_argument("--child", action="store_true")
    options = parser.parse_args()
    server = ToolServer(options.era, log=options.log)
    server.log("pid", os.getpid())
    server.log("folder", os.getcwd())
    if options.child:
        server.log("child", subprocess.Popen(["sleep", "300"], stdout=subprocess.DEVNULL, stdin=subprocess.DEVNULL).pid)
    if options.stubborn:
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
    lock = threading.Lock()

    def send(message):
        if message is None or options.silent:
            return
        server.log("out", message)
        with lock:
            sys.stdout.write(json.dumps(message) + "\n")
            sys.stdout.flush()

    print("a word on stderr", file=sys.stderr, flush=True)
    for line in sys.stdin:
        if line.strip():
            message = json.loads(line)
            threading.Thread(target=lambda m=message: send(server.answer(m, send)), daemon=True).start()
    server.log("closed", True)
    if options.stubborn:
        while True:
            signal.pause()
    os._exit(0)


main()
