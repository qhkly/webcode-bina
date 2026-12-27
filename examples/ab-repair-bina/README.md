# Repair ticket A/B experiment (Bina arm)

From this directory, using the existing cached binary in the repository:

```sh
D=$(mktemp -d)
sh run.sh "$D" init
sh run.sh "$D" register R1
sh run.sh "$D" upgrade
sh run.sh "$D" priority R1 urgent
sh run.sh "$D" assign R1 junior
sh run.sh "$D" assign R1 senior
sh run.sh "$D" count-priority urgent
# Remove the temporary directory after your experiment.
python3 test.py
```

Set BINA_BIN to an absolute path to another already-built compatible binary if needed.
The test opens a new process for each command, uses isolated temporary directories,
asserts byte-exact JSON output, and verifies in-place upgrade preserves the original
WAL inode and byte prefix, including idempotent repeat upgrade.

V1 registers live Ticket objects into the tickets collection, keyed by the six
preprinted identities. The technician class includes an internal nobody
sentinel (not an actual technician), and a typed grade. The read-only roster
makes both actual technician grades available to assign from an empty store.
Registration, assignment, closure, status and counts are compiled Bina programs.
The assignment update writes both assignee and state in one host transaction.

V2 adds a typed TicketPriority field with normal as its shared default.
Upgrade uses the same store and the runtime's app-evolve --shared-defaults.
The constructor and all unchanged operation programs are reused byte-for-byte.
Only the assignment program changes to reject junior-grade urgent assignments;
two new Bina operations implement priority update and priority count.

run.sh only selects the declaration by a read-only Bina probe and normalizes the
public uppercase preprinted ID to its lowercase graph label. It keeps no extra
business data. Tests are single-caller sequential process restarts; concurrency
with an upgrade, invalid argument handling beyond the stated contract, and
general production workload scaling are not part of this experiment.
