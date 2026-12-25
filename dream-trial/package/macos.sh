#!/bin/sh
set -eu
usage="usage: macos.sh ENGINE_SOURCE OUTPUT_FOLDER"
source=$(cd "${1:?$usage}" && pwd)
mkdir -p "${2:?$usage}"
output=$(cd "$2" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
dream=${DREAM:-/home/user/zeronsh/dream/target/release/dream}
work=$(mktemp -d "${TMPDIR:-/tmp}/vouy-dream-macos.XXXXXX")
trap 'rm -rf "$work"' EXIT
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1766620800}"
version=$(sed -n 's/^\(pub \)\{0,1\}const VERSION: str = "\([^"]*\)".*/\2/p' "$source/src/cli/command.dream" | head -1)
[ -n "$version" ] || { echo "The version of the engine was not found in the source" >&2; exit 1; }

echo "Engine and launcher"
cd "$source"
build() { "$dream" build "$@" 2> "$work/build.log" || { cat "$work/build.log" >&2; exit 1; }; }
build -O --small --target=aarch64-macos -o "$work/vouy-dream" src/main.dream
build -O --target=aarch64-macos -o "$work/vouy" launcher/main.dream
for file in vouy-dream vouy; do python3 -I "$here/macos/check_program.py" "$work/$file" 14.4; done

echo "Package with the start file"
name=Vouy-Dream-macos-arm64
mkdir -p "$work/$name/bin"
install -m 755 "$work/vouy-dream" "$work/vouy" "$work/$name/bin/"
install -m 755 "$here/macos/Start Vouy Dream.command" "$work/$name/"
sed "s/@VERSION@/$version/g" "$here/macos/README.md" > "$work/$name/README.md"
"$here/notices.sh" "$source" "$work/$name/licenses" engine
chmod -R u=rwX,go=rX "$work/$name"
python3 -I - "$work" "$name" "$work/$name.zip" <<'PY'
import os, sys, time, zipfile
root, name, target = sys.argv[1:]
stamp = time.gmtime(int(os.environ["SOURCE_DATE_EPOCH"]))[:6]
paths = [name]
for folder, folders, files in os.walk(os.path.join(root, name)):
    paths += [os.path.relpath(os.path.join(folder, one), root) for one in folders + files]
with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as out:
    for path in sorted(paths):
        full = os.path.join(root, path)
        is_folder = os.path.isdir(full)
        entry = zipfile.ZipInfo(path + "/" * is_folder, stamp)
        entry.create_system = 3
        entry.external_attr = os.stat(full).st_mode << 16 | 0x10 * is_folder
        entry.compress_type = zipfile.ZIP_STORED if is_folder else zipfile.ZIP_DEFLATED
        out.writestr(entry, b"" if is_folder else open(full, "rb").read())
PY
mv -f "$work/$name.zip" "$output/"

echo "Engine alone"
name=vouy-dream-engine-macos-arm64
mkdir -p "$work/$name"
install -m 755 "$work/vouy-dream" "$work/$name/"
sed "s/@VERSION@/$version/g" "$here/macos/engine-README.md" > "$work/$name/README.md"
"$here/notices.sh" "$source" "$work/$name/licenses" engine
chmod -R u=rwX,go=rX "$work/$name"
tar -C "$work" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" -cf - "$name" | gzip -9n > "$work/$name.tar.gz"
mv -f "$work/$name.tar.gz" "$output/"
echo "Made the macOS packages with engine $version. They were not run: that needs a Mac."
