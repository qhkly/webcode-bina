from sqlalchemy.orm import Session

from migration import has_priority
from models import Priority, Status, Technician, Ticket, TicketV2
from repository import TicketRepository


class RepairService:
    def __init__(self, engine):
        self.engine = engine
        self.model = TicketV2 if has_priority(engine) else Ticket

    def register(self, ticket_id):
        if ticket_id not in {f"R{i}" for i in range(1, 7)}:
            return "missing"
        with Session(self.engine) as session, session.begin():
            repo = TicketRepository(session, self.model)
            if repo.get(ticket_id):
                return "exists"
            repo.add(ticket_id)
            return "registered"

    def assign(self, ticket_id, technician):
        with Session(self.engine) as session, session.begin():
            ticket = TicketRepository(session, self.model).get(ticket_id)
            if ticket is None:
                return "missing"
            if ticket.status != Status.PENDING:
                return "unavailable"
            if self.model is TicketV2 and ticket.priority == Priority.URGENT and technician == Technician.JUNIOR:
                return "unavailable"
            ticket.status = Status.ASSIGNED
            ticket.technician = technician
            return "assigned"

    def close(self, ticket_id, technician):
        with Session(self.engine) as session, session.begin():
            ticket = TicketRepository(session, self.model).get(ticket_id)
            if ticket is None:
                return "missing"
            if ticket.status != Status.ASSIGNED or ticket.technician != technician:
                return "unavailable"
            ticket.status = Status.CLOSED
            return "closed"

    def status(self, ticket_id):
        with Session(self.engine) as session:
            ticket = TicketRepository(session, self.model).get(ticket_id)
            return ticket.status.value if ticket else "missing"

    def count(self, status):
        with Session(self.engine) as session:
            return TicketRepository(session, self.model).count(status)

    def priority(self, ticket_id, priority):
        with Session(self.engine) as session, session.begin():
            ticket = TicketRepository(session, self.model).get(ticket_id)
            if ticket is None:
                return "missing"
            if self.model is Ticket or ticket.status != Status.PENDING:
                return "unavailable"
            ticket.priority = priority
            return "updated"

    def count_priority(self, priority):
        if self.model is Ticket:
            return 0
        with Session(self.engine) as session:
            return TicketRepository(session, self.model).count_priority(priority)
