#!/bin/sh
set -eu
usage="usage: setup.sh ENGINE_SOURCE OUTPUT_FOLDER"
exec "$(dirname "$0")/windows.sh" "${1:?$usage}" "${2:?$usage}" app
