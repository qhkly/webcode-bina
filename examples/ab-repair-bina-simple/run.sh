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
    priority|count-priority) app=$here/v2.bapp ;;
    *)
        # Probe the persisted declaration, not a separate version marker.
        if "$bina" app "$here/v2.bapp" "$store" count pending >/dev/null 2>&1; then
            app=$here/v2.bapp
        else
            app=$here/v1.bapp
        fi
        ;;
esac
case "$command" in
    register|assign|close|status|priority)
        id=$1
        shift
        case "$id" in R[1-6]) id=$(printf '%s' "$id" | tr 'R' 'r') ;; esac
        set -- "$id" "$@"
        ;;
esac
exec "$bina" app "$app" "$store" "$command" "$@"
