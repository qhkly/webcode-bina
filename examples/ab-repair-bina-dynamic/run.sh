#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
bina=${BINA_BIN:-"$here/../../target/schema-evolution-cache/debug/bina"}
store=$1
command=$2
shift 2
case "$command" in
    init) exec "$bina" app "$here/v1.bapp" "$store" init "$@" ;;
    upgrade) exec "$bina" app-evolve "$here/v1.bapp" "$here/v2.bapp" "$store" --shared-defaults ;;
esac
exec "$bina" app-current "$store" "$command" --raw-text "$here/v1.bapp" "$here/v2.bapp" -- "$@"
