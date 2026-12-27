import argparse
import json
import sqlite3
from contextlib import closing

TICKETS = tuple(f"R{i}" for i in range(1, 7))
TECHNICIANS = ("junior", "senior")
STATUSES = ("pending", "assigned", "closed")
PRIORITIES = ("normal", "urgent")


def parser():
    p = argparse.ArgumentParser(description="Repair ticket service")
    p.add_argument("store")
    commands = p.add_subparsers(dest="command", required=True)
    commands.add_parser("init")
    for name in ("register", "assign", "close", "status"):
        cmd = commands.add_parser(name)
        cmd.add_argument("ticket", choices=TICKETS)
        if name in ("assign", "close"):
            cmd.add_argument("technician", choices=TECHNICIANS)
    commands.add_parser("count").add_argument("status", choices=STATUSES)
    commands.add_parser("upgrade")
    priority = commands.add_parser("priority")
    priority.add_argument("ticket", choices=TICKETS)
    priority.add_argument("priority", choices=PRIORITIES)
    commands.add_parser("count-priority").add_argument("priority", choices=PRIORITIES)
    return p


def initialize(db):
    db.execute("""
        CREATE TABLE IF NOT EXISTS tickets (
            id TEXT PRIMARY KEY NOT NULL CHECK(id IN ('R1','R2','R3','R4','R5','R6')),
            status TEXT NOT NULL CHECK(status IN ('pending','assigned','closed')),
            assignee TEXT CHECK(assignee IN ('junior','senior')),
            CHECK ((status = 'pending' AND assignee IS NULL) OR
                   (status <> 'pending' AND assignee IS NOT NULL))
        )
    """)
    if db.execute("PRAGMA user_version").fetchone()[0] == 0:
        db.execute("PRAGMA user_version = 1")
    return "initialized"


def upgrade(db, version):
    if version == 2:
        return "already-evolved"
    if version != 1:
        return "missing"
    db.execute("""
        ALTER TABLE tickets ADD COLUMN priority TEXT NOT NULL DEFAULT 'normal'
            CHECK(priority IN ('normal','urgent') AND
                  (priority = 'normal' OR assignee IS NULL OR assignee = 'senior'))
    """)
    db.execute("PRAGMA user_version = 2")
    return "evolved"


def perform(db, args):
    if args.command == "init":
        return initialize(db)
    version = db.execute("PRAGMA user_version").fetchone()[0]
    if args.command == "upgrade":
        return upgrade(db, version)
    if args.command == "count-priority":
        if version == 1:  # Before evolution, all tickets have implicit normal priority.
            return (db.execute("SELECT COUNT(*) FROM tickets").fetchone()[0]
                    if args.priority == "normal" else 0)
        return db.execute(
            "SELECT COUNT(*) FROM tickets WHERE priority = ?", (args.priority,)
        ).fetchone()[0]
    if args.command == "count":
        return db.execute(
            "SELECT COUNT(*) FROM tickets WHERE status = ?", (args.status,)
        ).fetchone()[0]
    if args.command == "register":
        changed = db.execute(
            "INSERT INTO tickets (id, status) VALUES (?, 'pending') "
            "ON CONFLICT(id) DO NOTHING", (args.ticket,)
        ).rowcount
        return "registered" if changed else "exists"

    # The V1 table deliberately has no priority column.
    fields = "status, assignee, priority" if version == 2 else "status, assignee, 'normal'"
    ticket = db.execute(
        f"SELECT {fields} FROM tickets WHERE id = ?", (args.ticket,)
    ).fetchone()
    if ticket is None:
        return "missing"
    status, assignee, priority = ticket

    if args.command == "status":
        return status
    if args.command == "assign":
        if status != "pending" or (priority == "urgent" and args.technician == "junior"):
            return "unavailable"
        db.execute("UPDATE tickets SET status = 'assigned', assignee = ? WHERE id = ?",
                   (args.technician, args.ticket))
        return "assigned"
    if args.command == "priority":
        if version != 2 or status != "pending":
            return "unavailable"
        db.execute("UPDATE tickets SET priority = ? WHERE id = ?",
                   (args.priority, args.ticket))
        return "updated"
    if args.command == "close":
        if status != "assigned" or assignee != args.technician:
            return "unavailable"
        db.execute("UPDATE tickets SET status = 'closed' WHERE id = ?", (args.ticket,))
        return "closed"
    raise AssertionError("Unhandled command")


def main():
    args = parser().parse_args()
    with closing(sqlite3.connect(args.store, timeout=10)) as db, db:
        # Serialize check-and-update operations and DDL with other writers.
        db.execute("BEGIN IMMEDIATE")
        result = perform(db, args)
    key = "count" if isinstance(result, int) else "result"
    print(json.dumps({key: result}, separators=(",", ":")))


if __name__ == "__main__":
    main()
