#!/bin/sh
set -eu
usage="usage: linux.sh ENGINE_SOURCE OUTPUT_FOLDER"
source=$(cd "${1:?$usage}" && pwd)
mkdir -p "${2:?$usage}"
output=$(cd "$2" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
dream=${DREAM:-/home/user/zeronsh/dream/target/release/dream}
release=https://github.com/mohameodo/vouy/releases/download/v0.1.41
released_sum=213ffad552d8214eee9a76f358da39cada1be1474c7d1d7c2ff3bfd50a3c9df2
cache=${PACKAGE_CACHE:-${TMPDIR:-/tmp}/vouy-dream-package-cache}
work=$(mktemp -d "${TMPDIR:-/tmp}/vouy-dream-linux.XXXXXX")
trap 'rm -rf "$work"' EXIT
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1798156800}"
command -v mksquashfs >/dev/null || { echo "linux.sh needs mksquashfs, from the package squashfs-tools" >&2; exit 1; }

echo "Released app"
mkdir -p "$cache"
app=$cache/Vouy-0.1.41.AppImage
if ! echo "$released_sum  $app" | sha256sum -c --status 2>/dev/null; then
    curl -fsSL --retry 3 -o "$app.new" "$release/Vouy.AppImage"
    curl -fsSL --retry 3 -o "$app.sums" "$release/SHA256SUMS"
    grep -q "^$released_sum  Vouy.AppImage\$" "$app.sums" || { echo "SHA256SUMS of the release has another sum for Vouy.AppImage" >&2; exit 1; }
    echo "$released_sum  $app.new" | sha256sum -c --quiet
    mv -f "$app.new" "$app"
fi
offset=$(python3 -I - "$app" <<'PY'
import struct, sys
head = open(sys.argv[1], "rb").read(64)
sections, size, count = struct.unpack_from("<Q", head, 40)[0], *struct.unpack_from("<HH", head, 58)
print(sections + size * count)
PY
)
unsquashfs -q -n -no-xattrs -o "$offset" -d "$work/app" "$app" >/dev/null

echo "Engine and launcher"
cd "$source"
for target in x86_64 aarch64; do
    if [ -n "${PREBUILT:-}" ]; then cp "$PREBUILT/engine-$target" "$work/"; continue; fi
    "$dream" build -O --small --target=$target-linux -o "$work/engine-$target" src/main.dream 2> "$work/build.log" || { cat "$work/build.log" >&2; exit 1; }
done
"$dream" build -O -o "$work/launcher" launcher/main.dream
version=$("$work/engine-x86_64" --version)

echo "AppImage"
tree=$work/app
mv "$tree/usr/bin/vouy" "$tree/usr/bin/vouy-app"
install -m 755 "$work/engine-x86_64" "$tree/usr/bin/vouy-dream"
install -m 755 "$work/launcher" "$tree/usr/bin/vouy"
install -m 755 "$here/appimage/AppRun" "$tree/AppRun"
mkdir -p "$tree/usr/share/vouy-dream"
install -m 755 "$here/appimage/again.sh" "$tree/usr/share/vouy-dream/again.sh"
"$here/notices.sh" "$source" "$tree/usr/share/doc/vouy" app
install -m 644 "$here/README.md" "$tree/usr/share/doc/vouy/README.md"
rm "$tree/uy.vo.app.desktop"
cat > "$tree/uy.vo.dream.desktop" <<'TEXT'
[Desktop Entry]
Type=Application
Name=Vouy Dream
Comment=Trial of Vouy with an engine written in Dream
Exec=vouy
Icon=vouy
Categories=Development;
Terminal=false
StartupWMClass=uy.vo.app
TEXT
chmod -R u=rwX,go=rX "$tree"
mksquashfs "$tree" "$work/image" -quiet -no-progress -root-owned -noappend -no-xattrs -comp zstd -Xcompression-level 19 -b 131072 -processors "${JOBS:-2}" >/dev/null
head -c "$offset" "$app" > "$work/Vouy-Dream-x86_64.AppImage"
cat "$work/image" >> "$work/Vouy-Dream-x86_64.AppImage"
chmod 755 "$work/Vouy-Dream-x86_64.AppImage"
mv -f "$work/Vouy-Dream-x86_64.AppImage" "$output/"

echo "Engine alone"
for target in x86_64 aarch64; do
    name=vouy-dream-engine-linux-$target
    mkdir -p "$work/$name"
    install -m 755 "$work/engine-$target" "$work/$name/vouy-dream"
    "$here/notices.sh" "$source" "$work/$name/licenses" engine
    sed "s/@TARGET@/$target/g; s/@VERSION@/$version/g" "$here/engine-README.md" > "$work/$name/README.md"
    chmod -R u=rwX,go=rX "$work/$name"
    tar -C "$work" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" -cf - "$name" | gzip -9n > "$work/$name.tar.gz"
    mv -f "$work/$name.tar.gz" "$output/"
done
echo "Made the Linux packages with engine $version"
