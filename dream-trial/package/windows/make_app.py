import hashlib, os, struct, sys

RELEASED_SUM = "42d2db3acf82414ed699a72ee83cbe1bc5c413663effbefecde9fb997fd2ec4a"
MADE_SUM = "aa8cba6f2426485b3b6009a0705ef6f159045a16368031f935647ba9e15a789f"

PROFILE = bytes.fromhex("8f856c5e220e60479afeea3317b67173")
LOCAL_APP_DATA = bytes.fromhex("8527b3f1ba6fcf4f9d557b8e7f157091")

LINK_BEFORE = (
    b"$k='HKCU:\\Software\\Classes\\vouy'; New-Item -Force \"$k\\shell\\open\\command\" > $null; "
    b"Set-ItemProperty $k '(default)' 'URL:Vouy'; Set-ItemProperty $k 'URL Protocol' ''; "
    b"Set-ItemProperty \"$k\\shell\\open\\command\" '(default)' '\""
)
LINK_AFTER = (
    b"$k='HKCU:\\Software\\Classes\\vdrm'; function f($v){$c=\"$k\\shell\\open\\command\"; "
    b"ni -Force $c > $null; sp $k 'URL Protocol' ''; "
    b"sp $c '(default)' $v.Replace('bin\\vouy-app','Vouy Dream')}; "
)
LINK_CALL = b"f '\""
LINK_AFTER = LINK_AFTER + b" " * (len(LINK_BEFORE) - len(LINK_AFTER) - len(LINK_CALL)) + LINK_CALL

CHANGES = [
    ("data folder", PROFILE, LOCAL_APP_DATA),
    ("folder of screen pictures", b"Join-Path $env:USERPROFILE \".vouy\\cache\\screen\"", b"Join-Path $env:LOCALAPPDATA .vouy\\cache\\screen "),
    ("name of the background task", b"src\\tides.rs\0Vouy Tides._- +-()", b"src\\tides.rs\0Dream Tide._- +-()"),
    ("registration of links", LINK_BEFORE, LINK_AFTER),
    ("link in a notification", b" activationType=\"protocol\" launch=\"vouy://task/", b" activationType=\"protocol\" launch=\"vdrm://task/"),
    ("link that the app opens", bytes.fromhex("48ba") + b"vouy://t" + bytes.fromhex("483310448b40084981f0") + b"ask/", bytes.fromhex("48ba") + b"vdrm://t" + bytes.fromhex("483310448b40084981f0") + b"ask/"),
    ("address of updates", b"src\\syntax.rs\0https://vo.uy/agentsCould not check for updates", b"src\\syntax.rs\0http://127.0.0.1:9/xCould not check for updates"),
]


def fail(text):
    print("make_app: " + text, file=sys.stderr)
    sys.exit(1)


def header(data):
    if data[:2] != b"MZ":
        fail("the file is not a Windows program")
    start = struct.unpack_from("<I", data, 0x3C)[0]
    if data[start:start + 4] != b"PE\0\0" or struct.unpack_from("<H", data, start + 24)[0] != 0x20B:
        fail("the file is not a 64-bit Windows program")
    return start + 24


def checksum(data, place):
    body = bytes(data[:place]) + bytes(4) + bytes(data[place + 4:])
    body += bytes(-len(body) % 4)
    total = sum(memoryview(body).cast("I"))
    while total >> 16:
        total = (total & 0xFFFF) + (total >> 16)
    return (total + len(data)) & 0xFFFFFFFF


def main():
    if len(sys.argv) != 3:
        fail("usage: make_app.py RELEASED_EXE OUTPUT_EXE")
    source, target = sys.argv[1:]
    if os.path.exists(target) and os.path.samefile(source, target):
        fail("the output must be another file than the released app")
    with open(source, "rb") as file:
        data = bytearray(file.read())
    if hashlib.sha256(data).hexdigest() != RELEASED_SUM:
        fail("the released app has another check sum than expected")
    optional = header(data)
    if struct.unpack_from("<II", data, optional + 112 + 4 * 8) != (0, 0):
        fail("the released app is signed, and a changed copy would have a broken signature")
    size = len(data)
    for name, before, after in CHANGES:
        if len(before) != len(after):
            fail("the change has another length: " + name)
        found = data.count(before)
        if found != 1:
            fail("expected 1 place, found %d: %s" % (found, name))
        place = data.index(before)
        data[place:place + len(before)] = after
        print("0x%08x %s" % (place, name))
    struct.pack_into("<I", data, optional + 64, checksum(data, optional + 64))
    made = hashlib.sha256(data).hexdigest()
    if len(data) != size or made != MADE_SUM:
        fail("the result has another check sum than expected: " + made)
    fresh = target + ".new"
    with open(fresh, "wb") as file:
        file.write(data)
    os.replace(fresh, target)
    print(made + "  " + os.path.basename(target))


main()
