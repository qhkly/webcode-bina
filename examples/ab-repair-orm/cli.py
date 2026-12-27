import argparse
import json

from sqlalchemy import create_engine
from sqlalchemy.engine import URL

from migration import initialize, upgrade
from models import Priority, Status, Technician
from service import RepairService


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("store")
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("init")
    sub.add_parser("upgrade")
    for name in ("register", "status"):
        sub.add_parser(name).add_argument("ticket")
    for name in ("assign", "close"):
        command = sub.add_parser(name)
        command.add_argument("ticket")
        command.add_argument("technician", type=Technician, choices=list(Technician))
    sub.add_parser("count").add_argument("status", type=Status, choices=list(Status))
    priority = sub.add_parser("priority")
    priority.add_argument("ticket")
    priority.add_argument("priority", type=Priority, choices=list(Priority))
    sub.add_parser("count-priority").add_argument("priority", type=Priority, choices=list(Priority))
    args = parser.parse_args()

    engine = create_engine(URL.create("sqlite", database=args.store))
    command = args.command
    if command == "init":
        payload = {"result": initialize(engine)}
    elif command == "upgrade":
        payload = {"result": upgrade(engine)}
    else:
        service = RepairService(engine)
        if command in ("register", "status"):
            payload = {"result": getattr(service, command)(args.ticket)}
        elif command in ("assign", "close"):
            payload = {"result": getattr(service, command)(args.ticket, args.technician)}
        elif command == "priority":
            payload = {"result": service.priority(args.ticket, args.priority)}
        elif command == "count":
            payload = {"count": service.count(args.status)}
        else:
            payload = {"count": service.count_priority(args.priority)}
    print(json.dumps(payload, separators=(",", ":")))


if __name__ == "__main__":
    main()
