#!/usr/bin/env python3
import base64, fcntl, json, os, re, select, signal, socket, struct, subprocess, sys, threading, time, uuid

HERE = os.path.dirname(os.path.abspath(__file__))
PREFIX = os.environ.get("WINE_ENGINE_PREFIX", HERE + "/prefix")
SERVER = "/usr/lib/wine/wineserver64"
PROGRAM = os.environ.get("WINE_ENGINE", HERE + "/run/engine.exe")
UNIX = "Z:" + HERE + "/unix/"
NAMES = ("python3", "bash", "sh", "node", "true")
WINDOWS_ONLY = ("SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "PATHEXT", "PATH", "HOME", "STRICT_SERVER", "STRICT_LOG", "STRICT_SCANNER", "TEMP", "TMP", "TMPDIR")


def into(text):
    text = re.sub(r"(?<![A-Za-z0-9:/._~-])/tmp/", "Z:/tmp/", text).replace("file:///tmp/", "file:///Z:/tmp/")
    return re.sub(r"(?<![A-Za-z0-9:/._~!-])(?:/usr/local/bin|/usr/bin|/bin)/(python3|bash|sh|true)(?![A-Za-z0-9])", lambda m: UNIX + m.group(1) + ".exe", text)


def back(data):
    data = data.replace(UNIX.encode() + b"python3.exe", sys.executable.encode())
    data = re.sub(rb"Z:\\\\tmp((?:\\\\|[^\"\n\\])*)", lambda m: b"/tmp" + m.group(1).replace(b"\\\\", b"/"), data)
    data = data.replace(b"file:///Z:/", b"file:///")
    data = re.sub(rb"Z:\\tmp\\([^\"\r\n]*)", lambda m: b"/tmp/" + m.group(1).replace(b"\\", b"/"), data)
    return data.replace(b"Z:/tmp/", b"/tmp/")


def scanner():
    try:
        return open(HERE + "/scanner").read().strip()
    except OSError:
        return "0"


def server_id():
    for name in os.listdir("/proc"):
        if name.isdigit():
            try:
                if b"wineserver64" in open(f"/proc/{name}/cmdline", "rb").read() and f"WINEPREFIX={PREFIX}\0".encode() in open(f"/proc/{name}/environ", "rb").read():
                    return name
            except OSError:
                pass
    return "0"


def marked(mark):
    found = []
    for name in os.listdir("/proc"):
        if name.isdigit() and int(name) != os.getpid():
            try:
                if mark in open(f"/proc/{name}/environ", "rb").read():
                    found.append((int(name), open(f"/proc/{name}/cmdline", "rb").read()))
            except OSError:
                pass
    return found


def stop(ids):
    for number in ids:
        try:
            os.kill(number, signal.SIGKILL)
        except OSError:
            pass


def script_of(words):
    text = words[-1]
    cut = text.find("catch {}; ")
    if cut >= 0:
        text = text[cut + 10:]
    end = text.find("\n\nif (-not $?)")
    return text[:end] if end >= 0 else text


def serve(line, home, path, own):
    line.settimeout(None)
    stream = line.makefile("rb")

    def frame():
        head = stream.read(5)
        if len(head) < 5:
            return "gone", b""
        size = struct.unpack("<I", head[1:])[0]
        return chr(head[0]), stream.read(size)

    words, given, folder, program, screen = [], {}, "/", "", False
    while True:
        kind, data = frame()
        if kind == "gone":
            return
        text = data.decode("utf8", "replace")
        if kind == "g":
            break
        if kind == "p":
            program = text.replace("\\", "/").rsplit("/", 1)[1][:-4].lower()
        if kind == "d":
            folder = text[2:].replace("\\", "/") if text[:2] == "Z:" else home
        if kind == "a":
            words.append(text)
        if kind == "t":
            screen = True
        if kind == "e" and "=" in text[1:]:
            name, value = text.split("=", 1)
            if name.upper() not in WINDOWS_ONLY and not name.startswith(("WINE", "UNIX_")):
                given[name] = value.replace("Z:/tmp/", "/tmp/")
    plain = [word.replace("Z:/tmp/", "/tmp/").replace("Z:\\tmp\\", "/tmp/") for word in words]
    if program in ("powershell", "pwsh"):
        line_ = ["/bin/bash", "-c", script_of(plain)]
    else:
        line_ = [program, *plain]
    mark = f"UNIX_CALL={uuid.uuid4().hex}"
    given.update({"WINE_ENGINE_MARK": own, "HOME": home, "PATH": path, "LANG": "C.UTF-8", "UNIX_CALL": mark[10:]})
    lock = threading.Lock()

    def tell(kind, data):
        with lock:
            line.sendall(kind.encode() + struct.pack("<I", len(data)) + data)

    try:
        child = subprocess.Popen(line_, cwd=folder, env=given, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
    except OSError as problem:
        tell("r", f"{line_[0]}: {problem}\n".encode())
        tell("x", struct.pack("<i", 127))
        return
    over = threading.Event()

    def pump(kind, source):
        for data in iter(lambda: source.read1(65536), b""):
            try:
                tell(kind, back(data) if program == "none" else data.replace(b"/tmp/", b"Z:/tmp/") if program == "git" else data)
            except OSError:
                return

    def feed():
        while True:
            kind, data = frame()
            if kind == "i":
                try:
                    child.stdin.write(data)
                    child.stdin.flush()
                except (OSError, ValueError):
                    pass
            else:
                try:
                    child.stdin.close()
                except OSError:
                    pass
            if kind == "gone":
                if not over.is_set():
                    for _ in range(3):
                        stop(number for number, _ in marked(mark.encode()))
                return

    pumps = [threading.Thread(target=pump, args=pair, daemon=True) for pair in (("o", child.stdout), ("r", child.stderr))]
    for one in pumps:
        one.start()
    threading.Thread(target=feed, daemon=True).start()
    code = child.wait()
    for one in pumps:
        one.join(5)
    try:
        tell("x", struct.pack("<i", code if code >= 0 else 128 - code))
        over.set()
        line.shutdown(socket.SHUT_WR)
        time.sleep(0.2)
    except OSError:
        pass


def guard(door, news, keeps, mark, home, path):
    def accept():
        while True:
            line, _ = door.accept()
            threading.Thread(target=serve, args=(line, home, path, mark[17:].decode()), daemon=True).start()

    threading.Thread(target=accept, daemon=True).start()
    while True:
        said = os.read(news, 1)
        if said == b"c":
            os.close(keeps)
        elif said == b"":
            found = marked(mark)
            stop(number for number, words in found if b"engine.exe" in words)
            stop(number for number, words in found)
            os._exit(0)


def main():
    subprocess.run([SERVER, "-p60"], env={"PATH": "/usr/bin:/bin", "WINEPREFIX": PREFIX, "HOME": "/root"}, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    home = os.environ.get("HOME", "/tmp")
    path = os.environ.get("PATH", "/usr/bin:/bin")
    mark = f"WINE_ENGINE_MARK={uuid.uuid4().hex}"
    door = socket.create_server(("127.0.0.1", 0))
    env = {"PATH": "/usr/bin:/bin", "WINEPREFIX": PREFIX, "USER": "root", "XDG_RUNTIME_DIR": HERE + "/prefix", "WINEDEBUG": "fixme-all,err-all", "WINEDLLOVERRIDES": "mscoree,mshtml=", "HOME": "/root"}
    for name, value in os.environ.items():
        if name in ("HOME", "PATH", "USER", "TMPDIR", "LD_LIBRARY_PATH", "SHELL") or name.startswith("XDG"):
            continue
        env.setdefault(name, into(" " + value)[1:])
    env.update(FXHOME="Z:" + home, UNIX_PORT=str(door.getsockname()[1]), WINEPATH="Z:" + HERE + "/unix", WINE_ENGINE_MARK=mark[17:])
    env.update(STRICT_SERVER=server_id(), STRICT_SCANNER=scanner(), STRICT_LOG="Z:" + HERE + "/strict.log")
    reads, writes = os.pipe()
    news, tells = os.pipe()
    subprocess.Popen([sys.executable, __file__, "--guard", str(door.fileno()), str(news), str(writes), mark, home, path], env={}, pass_fds=(door.fileno(), news, writes), start_new_session=True, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=None if os.environ.get("GUARD_TALKS") else subprocess.DEVNULL)
    door.close()
    os.close(news)
    words = ["/usr/lib/wine/wine64", HERE + "/start.exe", "Z:" + PROGRAM, *(into(" " + word)[1:] for word in sys.argv[1:])]
    child = subprocess.Popen(words, env=env, stdin=reads, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    os.close(reads)

    def feed():
        try:
            for line in iter(sys.stdin.buffer.readline, b""):
                rest = into(line.decode("utf8", "surrogateescape")).encode("utf8", "surrogateescape")
                while rest:
                    rest = rest[os.write(writes, rest):]
        except OSError:
            pass
        os.write(tells, b"c")
        os.close(writes)

    def pump(source, target):
        for line in iter(source.readline, b""):
            target.write(back(line))
            target.flush()

    def ended(*_):
        os._exit(143)

    signal.signal(signal.SIGTERM, ended)
    threading.Thread(target=feed, daemon=True).start()
    pumps = [threading.Thread(target=pump, args=pair) for pair in ((child.stdout, sys.stdout.buffer), (child.stderr, sys.stderr.buffer))]
    for one in pumps:
        one.start()
    code = child.wait()
    for one in pumps:
        one.join(3)
    sys.stdout.flush()
    os._exit(code & 255)


if sys.argv[1:2] == ["--guard"]:
    guard(socket.socket(fileno=int(sys.argv[2])), int(sys.argv[3]), int(sys.argv[4]), sys.argv[5].encode(), sys.argv[6], sys.argv[7])
main()
