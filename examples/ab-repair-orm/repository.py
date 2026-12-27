from sqlalchemy import func, select

from models import Priority, Status


class TicketRepository:
    def __init__(self, session, model):
        self.session = session
        self.model = model

    def get(self, ticket_id):
        return self.session.get(self.model, ticket_id)

    def add(self, ticket_id):
        self.session.add(self.model(id=ticket_id))

    def count(self, status: Status):
        return self.session.scalar(
            select(func.count()).select_from(self.model).where(self.model.status == status)
        )

    def count_priority(self, priority: Priority):
        return self.session.scalar(
            select(func.count()).select_from(self.model).where(self.model.priority == priority)
        )
