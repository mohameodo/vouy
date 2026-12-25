#!/bin/sh
start=$(dirname "$(readlink -f "$0")")
HOME=$(dirname "$start")
export HOME
read -r open < "$start/open"
[ -O "$open/usr/bin/vouy" ] && exec "$open/usr/bin/vouy" "$@"
read -r file < "$start/file"
exec "$file" "$@"
