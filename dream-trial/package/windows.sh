#!/bin/sh
set -eu
usage="usage: windows.sh ENGINE_SOURCE OUTPUT_FOLDER [app|engine]"
kind=${3:-all}
case $kind in all|app|engine) ;; *) echo "$usage" >&2; exit 1 ;; esac
source=$(cd "${1:?$usage}" && pwd)
mkdir -p "${2:?$usage}"
output=$(cd "$2" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
dream=${DREAM:-/home/user/zeronsh/dream/target/release/dream}
release=https://github.com/mohameodo/vouy/releases/download/v0.1.41
released_sum=42d2db3acf82414ed699a72ee83cbe1bc5c413663effbefecde9fb997fd2ec4a
cache=${PACKAGE_CACHE:-${TMPDIR:-/tmp}/vouy-dream-package-cache}
work=$(mktemp -d "${TMPDIR:-/tmp}/vouy-dream-windows.XXXXXX")
trap 'rm -rf "$work"' EXIT
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1798156800}"
version=$(sed -n 's/^\(pub \)\{0,1\}const VERSION: str = "\([^"]*\)".*/\2/p' "$source/src/cli/command.dream" | head -1)
[ -n "$version" ] || { echo "The version of the engine was not found in the source" >&2; exit 1; }

echo "Released app"
mkdir -p "$cache"
app=$cache/vouy-app-0.1.41.exe
if ! echo "$released_sum  $app" | sha256sum -c --status 2>/dev/null; then
    curl -fsSL --retry 3 -o "$app.new" "$release/vouy-app.exe"
    curl -fsSL --retry 3 -o "$app.sums" "$release/SHA256SUMS"
    grep -q "^$released_sum  vouy-app.exe\$" "$app.sums" || { echo "SHA256SUMS of the release has another sum for vouy-app.exe" >&2; exit 1; }
    echo "$released_sum  $app.new" | sha256sum -c --quiet
    mv -f "$app.new" "$app"
fi

echo "Engine and launcher"
cd "$source"
build() { "$dream" build "$@" 2> "$work/build.log" || { cat "$work/build.log" >&2; exit 1; }; }
build -O --small --target=x86_64-windows -o "$work/vouy-dream.exe" src/main.dream
build -O --target=x86_64-windows -o "$work/vouy.exe" launcher/main.dream

text() { sed "s/@VERSION@/$version/g; s/\$/\r/" "$here/windows/$1" > "$2/$1"; }

pack() {
    chmod -R u=rwX,go=rX "$work/$1"
    python3 -I - "$work" "$1" "$work/$1.zip" <<'PY'
import os, sys, time, zipfile
root, name, target = sys.argv[1:]
stamp = time.gmtime(int(os.environ["SOURCE_DATE_EPOCH"]))[:6]
paths = []
for folder, _, files in os.walk(os.path.join(root, name)):
    paths += [os.path.relpath(os.path.join(folder, one), root) for one in files]
with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as out:
    for path in sorted(paths):
        entry = zipfile.ZipInfo(path, stamp)
        entry.create_system = 0
        entry.compress_type = zipfile.ZIP_DEFLATED
        with open(os.path.join(root, path), "rb") as file: out.writestr(entry, file.read())
PY
    mv -f "$work/$1.zip" "$output/"
}

if [ "$kind" != engine ]; then
echo "Package with the app"
name=Vouy-Dream-windows-x86_64
mkdir -p "$work/$name/bin"
for icon in ${VOUY_SOURCE:+"$VOUY_SOURCE/app/assets/icon/vouy.ico"} "$source/../app/assets/icon/vouy.ico" "$here/../../app/assets/icon/vouy.ico"; do [ -f "$icon" ] && break; done
[ -f "$icon" ] || { echo "The icon was not found. Set VOUY_SOURCE to the folder of the Vouy repository." >&2; exit 1; }
python3 -I "$here/windows/make_app.py" "$app" "$work/$name/bin/vouy-app.exe"
ICON=$icon sh "$here/windows/starter.sh" "$source" "$work/$name/Vouy Dream.exe"
cp "$work/vouy-dream.exe" "$work/vouy.exe" "$work/$name/bin/"
for file in vouy-dream.cmd README.txt; do text "$file" "$work/$name"; done
"$here/notices.sh" "$source" "$work/$name/licenses" app
cat >> "$work/$name/licenses/NOTICES.txt" <<'TEXT'

The app in this package was changed on 25 December 2026: names, addresses and
the data folder. The script package/windows/make_app.py in the source shows
every change and makes the same file from the released app.
The program "Vouy Dream.exe" is made from package/windows/starter. It contains
parts of the MinGW-w64 runtime, which is free to use in any program.
TEXT
pack "$name"

echo "Setup"
command -v makensis > /dev/null || { echo "makensis is missing. Install the package nsis (version 3.09 or later)." >&2; exit 1; }
[ -d /usr/share/nsis/Plugins/amd64-unicode ] || { echo "This nsis cannot make 64-bit programs. Use the package of Debian or Ubuntu." >&2; exit 1; }
find "$work/$name" -exec touch -d "@$SOURCE_DATE_EPOCH" {} +
python3 -I - "$work/$name" "$work" <<'PY'
import os, sys
root, work = sys.argv[1:]
install, remove, folders = [], [], []
for folder, inner, files in os.walk(root):
    inner.sort()
    part = os.path.relpath(folder, root).replace("/", "\\")
    target = "$INSTDIR" if part == "." else "$INSTDIR\\" + part
    if part != ".": folders.append(target)
    install.append(f'SetOutPath "{target}"')
    for file in sorted(files):
        if "$" in file or '"' in file: sys.exit("A file name does not fit into the setup: " + file)
        install.append(f'File "{os.path.join(folder, file)}"')
        remove.append(f'Delete "{target}\\{file}"')
remove += [f'RMDir "{one}"' for one in reversed(folders)]
for name, lines in (("install.nsh", install), ("remove.nsh", remove)):
    with open(os.path.join(work, name), "w", encoding="utf-8") as out: out.write("\n".join(lines) + "\n")
PY
size=$(du -sk --apparent-size "$work/$name" | cut -f1)
makensis -V2 -INPUTCHARSET UTF8 -X"Target amd64-unicode" -DVERSION="$version" -DSIZE="$size" -DWORK="$work" -DICON="$icon" -DPICTURE="$here/windows/setup.bmp" -DOUTPUT="$work/VouyDreamSetup.exe" "$here/windows/setup.nsi"
mv -f "$work/VouyDreamSetup.exe" "$output/"
fi

if [ "$kind" != app ]; then
echo "Engine alone"
name=vouy-dream-engine-windows-x86_64
mkdir -p "$work/$name/bin"
cp "$work/vouy-dream.exe" "$work/$name/bin/"
for file in vouy-dream.cmd ENGINE-README.txt; do text "$file" "$work/$name"; done
mv "$work/$name/ENGINE-README.txt" "$work/$name/README.txt"
"$here/notices.sh" "$source" "$work/$name/licenses" engine
pack "$name"
fi
echo "Made the Windows packages with engine $version. They were not run: that needs Windows or Wine."
