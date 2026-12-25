#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dream=${DREAM:-/home/user/zeronsh/dream/target/release/dream}
cd "$here"
mkdir -p out
fresh="out/.fresh.$$"
trap 'rm -f "$fresh"' EXIT
"$dream" build ${QUICK:--O --small} -o "$fresh" src/main.dream
mv -f "$fresh" out/vouy-dream
"$dream" build -O -o "$fresh" launcher/main.dream
mv -f "$fresh" out/vouy
