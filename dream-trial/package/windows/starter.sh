#!/bin/sh
set -eu
usage="usage: starter.sh SOURCE OUTPUT_EXE"
source=$(cd "${1:?$usage}" && pwd)
target=${2:?$usage}
here=$(cd "$(dirname "$0")/starter" && pwd)
icon=${ICON:-$source/../app/assets/icon/vouy.ico}
tools=${MINGW:-x86_64-w64-mingw32}
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1798156800}"
version=$(sed -n 's/^\(pub \)\{0,1\}const VERSION: str = "\([^"]*\)".*/\2/p' "$source/src/cli/command.dream" | head -1)
[ -n "$version" ] || { echo "The version of the engine was not found in the source" >&2; exit 1; }
work=$(mktemp -d "${TMPDIR:-/tmp}/vouy-starter.XXXXXX")
trap 'rm -rf "$work"' EXIT
cp "$here/starter.rc" "$here/starter.manifest" "$here/starter.c" "$work/"
cp "$icon" "$work/vouy.ico"
numbers=$(echo "$version" | tr . ,),0
cd "$work"
sed -i "s/ICON_FILE/\"vouy.ico\"/; s/NUMBERS/$numbers/; s/VERSION\$/\"$version\"/" starter.rc
"$tools-windres" -i starter.rc -o starter.o
"$tools-gcc" -std=c11 -Os -Wall -Wextra -Werror -municode -mwindows -static -s -Wl,--no-insert-timestamp,--dynamicbase,--high-entropy-va,--nxcompat -o starter.exe starter.c starter.o -lole32 -lshell32 -luuid
cd - >/dev/null
mv -f "$work/starter.exe" "$target"
