"""Black-box tests: every command runs in a fresh OS process."""

import json
from pathlib import Path
import sqlite3
import subprocess
import tempfile


V1_CASES = [
    ("initialized", "init"), ("missing", "status R6"),
    ("missing", "assign R6 junior"), ("missing", "close R6 senior"),
    ("registered", "register R1"), ("exists", "register R1"),
    ("pending", "status R1"), ("unavailable", "close R1 senior"),
    ("registered", "register R2"), ("assigned", "assign R2 junior"),
    ("unavailable", "assign R2 senior"), ("unavailable", "close R2 senior"),
    ("assigned", "status R2"), ("registered", "register R3"),
    ("assigned", "assign R3 senior"), ("closed", "close R3 senior"),
    ("unavailable", "close R3 senior"), ("unavailable", "assign R3 junior"),
    ("closed", "status R3"), (1, "count pending"), (1, "count assigned"),
    (1, "count closed"),
]
V2_CASES = [
    ("already-evolved", "upgrade"), (3, "count-priority normal"),
    (0, "count-priority urgent"), ("pending", "status R1"),
    ("assigned", "status R2"), ("closed", "status R3"),
    ("missing", "priority R6 urgent"), ("unavailable", "priority R2 urgent"),
    ("unavailable", "priority R3 urgent"), ("updated", "priority R1 urgent"),
    ("unavailable", "assign R1 junior"), ("pending", "status R1"),
    (2, "count-priority normal"), (1, "count-priority urgent"),
    ("assigned", "assign R1 senior"), ("unavailable", "priority R1 normal"),
    ("unavailable", "close R1 junior"), ("closed", "close R1 senior"),
    ("registered", "register R4"), ("registered", "register R5"),
    ("registered", "register R6"), (5, "count-priority normal"),
    (1, "count-priority urgent"), ("assigned", "assign R4 junior"),
    ("updated", "priority R5 urgent"), ("updated", "priority R5 normal"),
    ("assigned", "assign R5 junior"), (1, "count pending"),
    (3, "count assigned"), (2, "count closed"), ("initialized", "init"),
    ("already-evolved", "upgrade"), (1, "count-priority urgent"),
]


def check(store, cases):
    for expected, command in cases:
        key = "count" if isinstance(expected, int) else "result"
        want = json.dumps({key: expected}, separators=(",", ":")) + "\n"
        out = subprocess.check_output(
            ["sh", str(Path(__file__).with_name("run.sh")), str(store), *command.split()],
            text=True,
        )
        assert out == want, (command, out, want)


def rows(store):
    with sqlite3.connect(store) as connection:
        return connection.execute(
            "select id,status,technician from tickets order by id"
        ).fetchall()


def main():
    with tempfile.TemporaryDirectory() as temp:
        store = Path(temp) / "repair.db"
        check(store, V1_CASES)
        before = rows(store)
        inode = store.stat().st_ino
        assert before == [
            ("R1", "pending", None), ("R2", "assigned", "junior"),
            ("R3", "closed", "senior"),
        ]
        with sqlite3.connect(store) as connection:
            assert "priority" not in {
                row[1] for row in connection.execute("PRAGMA table_info(tickets)")
            }
        check(store, [("evolved", "upgrade")])
        assert store.stat().st_ino == inode
        assert rows(store) == before
        with sqlite3.connect(store) as connection:
            assert connection.execute(
                "select priority from tickets order by id"
            ).fetchall() == [("normal",)] * 3
        check(store, V2_CASES)
    print(f"PASS: {len(V1_CASES) + 1 + len(V2_CASES)} CLI cases; in-place schema and rows verified")


if __name__ == "__main__":
    main()
