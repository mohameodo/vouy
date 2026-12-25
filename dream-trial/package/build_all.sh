#!/bin/bash
set -euo pipefail
usage="usage: build_all.sh ENGINE_SOURCE OUTPUT_FOLDER [linux] [macos] [windows]"
source=$(cd "${1:?$usage}" && pwd)
mkdir -p "${2:?$usage}"
output=$(cd "$2" && pwd)
shift 2
here=$(cd "$(dirname "$0")" && pwd)
systems=("$@")
[ ${#systems[@]} -gt 0 ] || systems=(linux macos windows)
version=$(sed -n 's/^\(pub \)\{0,1\}const VERSION: str = "\([^"]*\)".*/\2/p' "$source/src/cli/command.dream" | head -1)
[ -n "$version" ] || { echo "The version of the engine was not found in the source" >&2; exit 1; }
work=$(mktemp -d "${TMPDIR:-/tmp}/vouy-dream-all.XXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/packages" "$work/source"
failed=()
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1798156800}"

echo "== source"
tar -C "$source" --exclude=./out --exclude=.dream --exclude=__pycache__ --exclude='*.tmp' -cf - . | (mkdir "$work/source/vouy-dream-source" && tar -C "$work/source/vouy-dream-source" -xf -)
"$here/notices.sh" "$source" "$work/source/vouy-dream-source/licenses" app
frozen=$work/source/vouy-dream-source
tar -C "$work/source" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" -cf - vouy-dream-source | gzip -9n > "$work/packages/vouy-dream-source.tar.gz"

for system in "${systems[@]}"; do
    echo "== $system"
    if [ ! -x "$here/$system.sh" ]; then echo "$here/$system.sh is not there"; failed+=("$system"); continue; fi
    "$here/$system.sh" "$frozen" "$work/packages" || failed+=("$system")
done

echo "== versions"
says() {
    local seen
    seen=$(timeout 60 env HOME="$work/home" "${@:2}" 2>/dev/null) || true
    if [ "$seen" = "$version" ]; then echo "$1: $seen"; else echo "$1: expected $version, got '$seen'"; failed+=("version of $1"); fi
}
mkdir -p "$work/home" "$work/try"
for file in "$work"/packages/vouy-dream-engine-linux-*.tar.gz; do
    [ -f "$file" ] || continue
    name=$(basename "$file" .tar.gz)
    tar -C "$work/try" -xzf "$file"
    run=("$work/try/$name/vouy-dream")
    if [ "${name##*-}" != "$(uname -m)" ]; then
        emulator=$(command -v "qemu-${name##*-}-static" || command -v "qemu-${name##*-}" || true)
        [ -n "$emulator" ] || { echo "$name: not checked, no emulator here"; continue; }
        run=("$emulator" "${run[@]}")
    fi
    says "$name" "${run[@]}" --version
done
image=$work/packages/Vouy-Dream-x86_64.AppImage
if [ -f "$image" ] && [ "$(uname -m)" = x86_64 ]; then
    says Vouy-Dream-x86_64.AppImage env TMPDIR="$work" APPIMAGE_EXTRACT_AND_RUN=1 "$image" --version
fi

cp "$here/README.md" "$work/packages/README.md"
mv -f "$work"/packages/* "$output/"
(cd "$output" && find . -maxdepth 1 -type f ! -name SHA256SUMS ! -name '.*' -printf '%f\n' | LC_ALL=C sort | xargs -d '\n' sha256sum > SHA256SUMS)
cat "$output/SHA256SUMS"
if [ ${#failed[@]} -gt 0 ]; then printf 'Failed: %s\n' "${failed[@]}" >&2; exit 1; fi
