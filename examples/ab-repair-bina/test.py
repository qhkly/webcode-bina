"""Acceptance through public entry; each operation opens a fresh process."""
import json
import pathlib
import subprocess
import tempfile

here = pathlib.Path(__file__).resolve().parent
checks = 0

def expect(store, wanted, *args):
    global checks
    expected = json.dumps(
        {"count": wanted} if isinstance(wanted, int) else {"result": wanted},
        separators=(",", ":"),
    ) + "\n"
    result = subprocess.run(
        ["sh", str(here / "run.sh"), str(store), *args],
        text=True, capture_output=True,
    )
    assert (result.returncode, result.stdout, result.stderr) == (0, expected, ""), (
        args, expected, result.returncode, result.stdout, result.stderr)
    checks += 1

with tempfile.TemporaryDirectory(prefix="repair-bina-") as tmp:
    s = pathlib.Path(tmp)
    expect(s, "initialized", "init")
    for i in range(1, 7):
        expect(s, "missing", "status", f"R{i}")
    for state in ("pending", "assigned", "closed"):
        expect(s, 0, "count", state)
    expect(s, "missing", "assign", "R6", "junior")
    expect(s, "missing", "close", "R6", "senior")
    for i in (1, 2, 3):
        expect(s, "registered", "register", f"R{i}")
        expect(s, "exists", "register", f"R{i}")
        expect(s, "pending", "status", f"R{i}")
    expect(s, "unavailable", "close", "R1", "junior")
    expect(s, "assigned", "assign", "R2", "junior")
    expect(s, "unavailable", "assign", "R2", "senior")
    expect(s, "unavailable", "close", "R2", "senior")
    expect(s, "assigned", "assign", "R3", "senior")
    expect(s, "closed", "close", "R3", "senior")
    expect(s, "exists", "register", "R3")
    expect(s, "unavailable", "close", "R3", "senior")
    expect(s, "unavailable", "assign", "R3", "junior")
    for state in ("pending", "assigned", "closed"):
        expect(s, 1, "count", state)
    print(f"V1: {checks} public commands passed")

    wal = s / "wal/current.log"
    before, inode = wal.read_bytes(), wal.stat().st_ino
    expect(s, "evolved", "upgrade")
    evolved = wal.read_bytes()
    assert evolved.startswith(before) and len(evolved) > len(before)
    assert wal.stat().st_ino == inode
    expect(s, "already-evolved", "upgrade")
    assert wal.read_bytes() == evolved
    for ticket, state in (("R1","pending"),("R2","assigned"),("R3","closed")):
        expect(s, state, "status", ticket)
    for state in ("pending", "assigned", "closed"):
        expect(s, 1, "count", state)
    expect(s, 3, "count-priority", "normal")
    expect(s, 0, "count-priority", "urgent")
    expect(s, "missing", "priority", "R6", "urgent")
    expect(s, "unavailable", "priority", "R2", "urgent")
    expect(s, "unavailable", "priority", "R3", "urgent")
    expect(s, "updated", "priority", "R1", "urgent")
    expect(s, "updated", "priority", "R1", "urgent")
    expect(s, "unavailable", "assign", "R1", "junior")
    expect(s, "pending", "status", "R1")
    expect(s, "assigned", "assign", "R1", "senior")
    expect(s, "unavailable", "close", "R1", "junior")
    expect(s, "closed", "close", "R1", "senior")
    expect(s, "unavailable", "priority", "R1", "normal")
    expect(s, "unavailable", "close", "R2", "senior")
    expect(s, "closed", "close", "R2", "junior")
    expect(s, "exists", "register", "R2")
    expect(s, "registered", "register", "R4")
    expect(s, 3, "count-priority", "normal")
    expect(s, 1, "count-priority", "urgent")
    expect(s, "updated", "priority", "R4", "urgent")
    expect(s, 2, "count-priority", "normal")
    expect(s, 2, "count-priority", "urgent")
    expect(s, "updated", "priority", "R4", "normal")
    expect(s, "assigned", "assign", "R4", "junior")
    expect(s, "registered", "register", "R5")
    expect(s, "registered", "register", "R6")
    expect(s, 2, "count", "pending")
    expect(s, 1, "count", "assigned")
    expect(s, 3, "count", "closed")
    expect(s, 5, "count-priority", "normal")
    expect(s, 1, "count-priority", "urgent")
    print(f"V2: total {checks} public commands passed; WAL {len(before)} -> {len(evolved)} bytes, same inode and prefix")

# Regression for authority bug: neither real technician has ever been assigned.
with tempfile.TemporaryDirectory(prefix="repair-bina-fresh-") as tmp:
    s = pathlib.Path(tmp)
    expect(s, "initialized", "init")
    expect(s, "registered", "register", "R1")
    expect(s, "unavailable", "assign", "R1", "nobody")
    expect(s, "evolved", "upgrade")
    expect(s, "updated", "priority", "R1", "urgent")
    expect(s, "unavailable", "assign", "R1", "junior")
    expect(s, "assigned", "assign", "R1", "senior")
    expect(s, "assigned", "status", "R1")
    print(f"Fresh-roster regression: total {checks} public commands passed")
