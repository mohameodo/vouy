#!/bin/sh
here=$(cd "$(dirname "$0")" && pwd -P) || exit 1
engine=$here/bin/vouy-dream
launcher=$here/bin/vouy
tested=0.1.41

stop() {
    echo
    echo "Vouy Dream did not start."
    for line in "$@"; do echo "$line"; done
    echo
    exit 1
}

[ "$(uname -s)" = Darwin ] || stop "This package is for macOS."
[ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] || stop "It needs a Mac with an Apple chip (M1 or newer). This Mac has an Intel processor."
system=$(sw_vers -productVersion)
major=${system%%.*}
rest=${system#*.}
[ "$rest" != "$system" ] || rest=0
minor=${rest%%.*}
if [ "$major" -lt 14 ] || { [ "$major" -eq 14 ] && [ "$minor" -lt 4 ]; }; then
    stop "It needs macOS 14.4 or newer. This Mac has macOS $system."
fi

app=
for place in "${VOUY_DREAM_APP:-}" "$here/Vouy.app" "$(dirname "$here")/Vouy.app" /Applications/Vouy.app "$HOME/Applications/Vouy.app"; do
    if [ -n "$place" ] && [ -x "$place/Contents/MacOS/Vouy" ]; then app=$(cd "$place" && pwd -P); break; fi
done
[ -n "$app" ] || stop "The app Vouy was not found in the folder Applications or beside this file." \
    "Get Vouy.dmg for version $tested from https://github.com/mohameodo/vouy/releases/tag/v$tested and install it first."
program=$app/Contents/MacOS/Vouy
version=$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$app/Contents/Info.plist" 2>/dev/null)

for file in "$engine" "$launcher"; do
    [ -x "$file" ] || stop "$file is missing. Unpack the whole zip file again."
    seen=$(VOUY_ENGINE=$engine "$file" --version 2>&1) || stop "macOS did not let this program run: $file" \
        "$seen" \
        "These programs are not signed by a known developer, so macOS stops them after a download." \
        "README.md in this folder says how to allow them, for this folder only."
done

data=${VOUY_DREAM_HOME:-$HOME/vouy-dream-data}
mkdir -p "$data" && data=$(cd "$data" && pwd -P) || stop "The data folder could not be made: $data"
[ "$data" != "$(cd "$HOME" && pwd -P)" ] || stop "Choose another data folder than your home folder."
if [ ! -f "$data/.vouy-dream-home" ]; then
    [ -z "$(ls -A "$data")" ] || stop "The folder $data already has other files in it." "Set VOUY_DREAM_HOME to a new folder."
    chmod 700 "$data"
    printf '[include]\n\tpath = "%s/.config/git/config"\n[include]\n\tpath = "%s/.gitconfig"\n' "$HOME" "$HOME" > "$data/.gitconfig"
    mkdir -p "$data/Library"
    echo "This file keeps the trial away from the background service of your real Vouy." > "$data/Library/LaunchAgents"
    echo "Data of Vouy Dream. Delete this whole folder to remove it." > "$data/.vouy-dream-home"
fi

echo "Engine: Dream $seen"
echo "App:    $app, version ${version:-unknown}"
[ "$version" = "$tested" ] || echo "        The engine was made for version $tested. Another version may not work with it."
echo "Data:   $data"
echo
echo "Leave this window open while you use the app. Closing it ends the app."

unset VOUY_HOME VOUY_DREAM_HOME VOUY_DREAM_APP APPIMAGE ZDOTDIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME
export HOME="$data" VOUY_BIN="$launcher" VOUY_ENGINE="$engine" VOUY_APP="$program"
export VOUY_AUTO_UPGRADE=0 VOUY_DISABLE_KEYCHAIN=1 VOUY_SITE=http://127.0.0.1:9
cd "$HOME" || exit 1
exec "$program" --gui
