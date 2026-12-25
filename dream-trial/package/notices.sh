#!/bin/sh
set -eu
source=$(cd "${1:?usage: notices.sh ENGINE_SOURCE OUTPUT_FOLDER [KIND: app or engine]}" && pwd)
target=${2:?usage: notices.sh ENGINE_SOURCE OUTPUT_FOLDER [KIND: app or engine]}
kind=${3:-app}
here=$(cd "$(dirname "$0")" && pwd)
texts=
for vouy in ${VOUY_SOURCE:+"$VOUY_SOURCE"} "$source/.." "$here/../.."; do
    if [ -f "$vouy/LICENSES/AGPL-3.0-or-later.txt" ] && [ -d "$vouy/app/assets/licenses" ]; then
        texts=$vouy/LICENSES/AGPL-3.0-or-later.txt
        notice=$vouy/LICENSE
        others=$vouy/app/assets/licenses
        break
    fi
done
if [ -z "$texts" ]; then
    texts=$source/licenses/AGPL-3.0-or-later.txt
    notice=$source/licenses/LICENSE
    others=$source/licenses
fi
for file in "$texts" "$notice"; do
    [ -f "$file" ] || { echo "notices.sh: the licence texts of Vouy were not found. Set VOUY_SOURCE to the folder of the Vouy repository." >&2; exit 1; }
done
mkdir -p "$target"
cp "$notice" "$target/LICENSE"
cp "$texts" "$target/"
cp "$here/licenses/dream-MIT.txt" "$target/"
if [ "$kind" = app ]; then cp "$others"/*-MIT.txt "$others"/*-OFL.txt "$others"/*-CC0.txt "$target/"; fi
cat > "$target/NOTICES.txt" <<'TEXT'
Vouy, its app and the engine written in Dream are Copyright 2026 Woozlit.
Licence: GNU Affero General Public License, version 3 or later. The full text
is in AGPL-3.0-or-later.txt. There is no warranty.

The engine is a program made with Dream (https://github.com/zeronsh/dream) and
contains parts of the Dream library, Copyright 2026 Wing, MIT licence. The text
is in dream-MIT.txt.

The source of the engine is the file vouy-dream-source.tar.gz, given out beside
this package, and the folder dream-trial in the branch
new-coding-language-rewrite of https://github.com/mohameodo/vouy
The source of the app 0.1.41 is the tag v0.1.41 of the same repository.
TEXT
if [ "$kind" = app ]; then cat >> "$target/NOTICES.txt" <<'TEXT'

The app contains fonts and icons of other people. Their licences are in the
other text files of this folder.
TEXT
fi
chmod 644 "$target"/*.txt "$target/LICENSE"
