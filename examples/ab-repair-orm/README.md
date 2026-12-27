# Repair service (SQLAlchemy ORM)

Python 3.11+ with SQLAlchemy, SQLite storage. From this directory:

```sh
python3 -m venv .venv
.venv/bin/python -m pip install -r requirements.txt
export REPAIR_ORM_PYTHON="$PWD/.venv/bin/python"
sh run.sh /tmp/repair.sqlite init
sh run.sh /tmp/repair.sqlite register R1
sh run.sh /tmp/repair.sqlite assign R1 senior
sh run.sh /tmp/repair.sqlite close R1 senior
sh run.sh /tmp/repair.sqlite count closed
sh run.sh /tmp/repair.sqlite upgrade
sh run.sh /tmp/repair.sqlite register R2
sh run.sh /tmp/repair.sqlite priority R2 urgent
sh run.sh /tmp/repair.sqlite assign R2 junior  # unavailable
sh run.sh /tmp/repair.sqlite assign R2 senior
sh run.sh /tmp/repair.sqlite count-priority normal
```

The launcher prefers the experiment's preinstalled virtual environment when present, otherwise the supplied Python or python3. The store is not recreated on each operation. CLI dispatches to the service, which owns rules and transaction boundaries; the repository handles mapped entities and queries. The migration module manages schema.

`init` creates the V1 schema. `upgrade` performs a single in-place SQLite schema alteration, checked before applying. No data export, copy, or reset. The V2 priority enum is persisted using a non-null checked VARCHAR with a server default of normal; SQLite supplies that value for existing rows and new inserts. The runtime selects a version-appropriate SQLAlchemy mapper so V1 commands still work before upgrade and the same commands work afterward.

Run the self-contained black-box regression: `python3 test_cli.py` (or the configured virtual environment's Python). Each assertion launches a fresh CLI process against a temporary database; the test verifies the same file and retained rows across upgrade.
