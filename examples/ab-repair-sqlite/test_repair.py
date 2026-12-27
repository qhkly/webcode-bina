"""Black-box checks: every call starts a fresh shell/Python process."""
from concurrent.futures import ThreadPoolExecutor
import pathlib
import sqlite3
import subprocess
import tempfile

ENTRY = pathlib.Path(__file__).with_name("run.sh")
checks = 0


def call(store, *args):
    proc = subprocess.run(
        ["sh", str(ENTRY), str(store), *args],
        capture_output=True, text=True, check=True,
    )
    assert proc.stderr == "", proc.stderr
    return proc.stdout


def expect(store, expected, *args):
    global checks
    key = "count" if isinstance(expected, int) else "result"
    value = str(expected) if isinstance(expected, int) else f'"{expected}"'
    actual = call(store, *args)
    assert actual == f'{{"{key}":{value}}}\n', (args, actual, expected)
    checks += 1


def v1(store):
    expect(store, "initialized", "init")
    for i in range(1, 7):
        expect(store, "missing", "status", f"R{i}")
    for state in ("pending", "assigned", "closed"):
        expect(store, 0, "count", state)
    expect(store, "missing", "assign", "R1", "junior")
    expect(store, "missing", "close", "R1", "senior")
    expect(store, "registered", "register", "R1")
    expect(store, "exists", "register", "R1")
    expect(store, "pending", "status", "R1")
    expect(store, "unavailable", "close", "R1", "junior")

    expect(store, "registered", "register", "R2")
    expect(store, "assigned", "assign", "R2", "junior")
    expect(store, "assigned", "status", "R2")
    expect(store, "unavailable", "assign", "R2", "junior")
    expect(store, "unavailable", "assign", "R2", "senior")
    expect(store, "unavailable", "close", "R2", "senior")

    expect(store, "registered", "register", "R3")
    expect(store, "assigned", "assign", "R3", "senior")
    expect(store, "closed", "close", "R3", "senior")
    expect(store, "closed", "status", "R3")
    expect(store, "unavailable", "close", "R3", "senior")
    expect(store, "unavailable", "assign", "R3", "junior")
    expect(store, "exists", "register", "R3")

    expect(store, "initialized", "init")
    for state in ("pending", "assigned", "closed"):
        expect(store, 1, "count", state)


def race(store):
    global checks
    expect(store, "initialized", "init")
    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(lambda _: call(store, "register", "R6"), range(2)))
        assert sorted(results) == ['{"result":"exists"}\n', '{"result":"registered"}\n']
        checks += 1
        results = list(pool.map(lambda who: call(store, "assign", "R6", who),
                                ("junior", "senior")))
        assert sorted(results) == ['{"result":"assigned"}\n', '{"result":"unavailable"}\n']
        checks += 1
    expect(store, 1, "count", "assigned")

def snapshot(store):
    with sqlite3.connect(store) as db:
        version = db.execute("PRAGMA user_version").fetchone()[0]
        rootpage = db.execute(
            "SELECT rootpage FROM sqlite_schema WHERE name='tickets'"
        ).fetchone()[0]
        columns = [row[1] for row in db.execute("PRAGMA table_info(tickets)")]
        rows = list(db.execute("SELECT rowid,id,status,assignee FROM tickets ORDER BY id"))
    return version, store.stat().st_ino, rootpage, columns, rows


def v2(store):
    global checks
    before = snapshot(store)
    assert before[0] == 1 and before[3] == ["id", "status", "assignee"]
    checks += 1
    expect(store, "evolved", "upgrade")
    after = snapshot(store)
    assert after == (2, before[1], before[2], before[3] + ["priority"], before[4])
    checks += 1
    expect(store, "already-evolved", "upgrade")
    expect(store, "initialized", "init")
    assert snapshot(store) == after
    checks += 1
    for state in ("pending", "assigned", "closed"):
        expect(store, 1, "count", state)
    expect(store, "pending", "status", "R1")
    expect(store, "assigned", "status", "R2")
    expect(store, "closed", "status", "R3")
    expect(store, 3, "count-priority", "normal")
    expect(store, 0, "count-priority", "urgent")
    expect(store, "missing", "priority", "R4", "urgent")
    expect(store, "unavailable", "priority", "R2", "urgent")
    expect(store, "unavailable", "priority", "R3", "urgent")
    expect(store, "unavailable", "close", "R2", "senior")
    expect(store, "closed", "close", "R2", "junior")
    expect(store, "updated", "priority", "R1", "urgent")
    expect(store, 1, "count-priority", "urgent")
    expect(store, 2, "count-priority", "normal")
    expect(store, "unavailable", "assign", "R1", "junior")
    expect(store, "pending", "status", "R1")
    expect(store, "assigned", "assign", "R1", "senior")
    expect(store, "unavailable", "priority", "R1", "normal")
    expect(store, "unavailable", "close", "R1", "junior")
    expect(store, "closed", "close", "R1", "senior")
    expect(store, "unavailable", "close", "R1", "senior")
    expect(store, "unavailable", "priority", "R1", "normal")
    expect(store, "registered", "register", "R4")
    expect(store, 3, "count-priority", "normal")
    expect(store, "updated", "priority", "R4", "urgent")
    expect(store, 2, "count-priority", "urgent")
    expect(store, "updated", "priority", "R4", "normal")
    expect(store, 1, "count-priority", "urgent")
    expect(store, "assigned", "assign", "R4", "junior")
    expect(store, "registered", "register", "R5")
    expect(store, "registered", "register", "R6")
    expect(store, 5, "count-priority", "normal")
    expect(store, 1, "count-priority", "urgent")
    expect(store, 2, "count", "pending")
    expect(store, 1, "count", "assigned")
    expect(store, 3, "count", "closed")

    # Storage-level constraints are enforced even outside the CLI.
    with sqlite3.connect(store) as db:
        for sql in (
            "UPDATE tickets SET priority='critical' WHERE id='R5'",
            "UPDATE tickets SET priority=NULL WHERE id='R5'",
            "UPDATE tickets SET priority='urgent' WHERE id='R4'",
            "UPDATE tickets SET assignee='senior' WHERE id='R5'",
            "INSERT INTO tickets(id,status) VALUES ('R7','pending')",
        ):
            try:
                db.execute(sql)
            except sqlite3.IntegrityError:
                checks += 1
            else:
                raise AssertionError(f"Constraint failed: {sql}")
        assert db.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
        checks += 1


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="ab-repair-sqlite-") as folder:
        store = pathlib.Path(folder) / "repair.db"
        v1(store)
        v2(store)
        race(pathlib.Path(folder) / "race.db")
    print(f"PASS: {checks} checks")
