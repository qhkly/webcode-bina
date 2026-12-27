# Repair service — Python + SQLite

Python 3, standard library only. Run from this directory:

```sh
sh run.sh /tmp/repair-example.db init
sh run.sh /tmp/repair-example.db register R1
sh run.sh /tmp/repair-example.db assign R1 junior
sh run.sh /tmp/repair-example.db status R1
sh run.sh /tmp/repair-example.db close R1 junior
sh run.sh /tmp/repair-example.db count closed
sh run.sh /tmp/repair-example.db upgrade
sh run.sh /tmp/repair-example.db register R2
sh run.sh /tmp/repair-example.db priority R2 urgent
sh run.sh /tmp/repair-example.db assign R2 senior
sh run.sh /tmp/repair-example.db count-priority urgent
```

Use a new private store path for each run. Supported tickets are R1–R6,
technicians junior/senior, statuses pending/assigned/closed, and priorities
normal/urgent. Init creates the V1 schema (even with the V2-capable program),
register creates pending rows, and upgrade adds the priority column to that
same table in a transaction. Upgrade is idempotent, init does not reset or
downgrade the store, and SQLite assigns normal priority to old and new rows.
The same entry point supports both schema versions. Commands print compact
JSON; argument errors outside the defined values are handled by argparse.
Call init before the other commands and upgrade before setting priority.

DB constraints protect the finite set of values and consistency between
status, assignee and priority. Application transitions are serialized by
BEGIN IMMEDIATE; every invocation closes the connection after commit.

Run reproducible tests:

```sh
python3 test_repair.py
```

The test uses temporary stores and new processes for calls through the shell
entry point, including concurrent register/assign attempts. It checks the
V1 -> V2 migration preserves the file inode, table root page, row IDs and
existing row values, then exercises V2 rules and storage constraints.
