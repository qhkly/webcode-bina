#!/bin/sh
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
python=${REPAIR_ORM_PYTHON:-"$here/../../target/ab-repair-orm-venv/bin/python"}
if [ ! -x "$python" ]; then
    python=${REPAIR_ORM_PYTHON:-python3}
fi
exec "$python" -B "$here/cli.py" "$@"
