#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
app=${1:?usage: launcher/try.sh PATH-TO-VOUY-APP [HOME-FOLDER]}
app=$(cd "$(dirname "$app")" && pwd)/$(basename "$app")
home=${2:-$(mktemp -d "${TMPDIR:-/tmp}/vouy-trial.XXXXXX")}
for file in "$here/out/vouy" "$here/out/vouy-dream"; do
    [ -x "$file" ] || { echo "$file is missing. Run ./build.sh first." >&2; exit 1; }
done
mkdir -p "$home"
home=$(cd "$home" && pwd)
[ "$home" != "$(cd "$HOME" && pwd)" ] || { echo "Choose another folder than your own home folder." >&2; exit 1; }
echo "Home folder of this trial: $home"
unset VOUY_HOME
HOME=$home VOUY_BIN=$here/out/vouy VOUY_ENGINE=$here/out/vouy-dream VOUY_APP=$app VOUY_AUTO_UPGRADE=0 VOUY_DISABLE_KEYCHAIN=1 exec "$app" --gui
