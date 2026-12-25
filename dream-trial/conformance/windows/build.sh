#!/bin/sh
set -eu
[ $# = 2 ] || { echo "usage: build.sh ENGINE_EXE NEW_FOLDER" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
engine=$(realpath "$1")
[ ! -e "$2" ] || { echo "This folder exists already: $2" >&2; exit 2; }
mkdir -p "$2/run" "$2/unix"
to=$(cd "$2" && pwd)
gcc=x86_64-w64-mingw32-gcc
$gcc -O2 -w -shared -o "$to/run/ntdlx.dll" "$here/newer.c" "$here/strict.c" "$here/strict.def" -lntdll -Wl,--exclude-all-symbols
$gcc -O2 -w -o "$to/start.exe" "$here/start.c"
$gcc -O2 -w -o "$to/unix/sh.exe" "$here/unix.c" -lws2_32 -lshell32 -lntdll
for name in bash python3 node git true; do cp "$to/unix/sh.exe" "$to/unix/$name.exe"; done
python3 -I -c 'import sys; open(sys.argv[2], "wb").write(open(sys.argv[1], "rb").read().replace(b"ntdll.dll", b"ntdlx.dll"))' "$engine" "$to/run/engine.exe"
cp "$here/engine.py" "$to/engine.py"
chmod +x "$to/engine.py"
env -i PATH=/usr/bin:/bin HOME="$to" WINEPREFIX="$to/prefix" WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" /usr/lib/wine/wine64 wineboot --init
shell="$to/prefix/drive_c/windows/system32/WindowsPowerShell/v1.0"
mkdir -p "$shell"
cp "$to/unix/sh.exe" "$shell/powershell.exe"
git="$to/prefix/drive_c/Program Files/Git/cmd"
mkdir -p "$git"
cp "$to/unix/git.exe" "$git/git.exe"
echo "$to/engine.py"
