#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dream=${DREAM:-/home/user/zeronsh/dream/target/release/dream}
cd "$here"
mkdir -p out
fresh="out/.vouy-dream.$$"
trap 'rm -f "$fresh"' EXIT
"$dream" build ${QUICK:-"-O"} -o "$fresh" src/main.dream
mv -f "$fresh" out/vouy-dream
