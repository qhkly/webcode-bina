from enum import StrEnum

from sqlalchemy import Enum, String, text
from sqlalchemy.orm import DeclarativeBase, Mapped, mapped_column


class Status(StrEnum):
    PENDING = "pending"
    ASSIGNED = "assigned"
    CLOSED = "closed"


class Technician(StrEnum):
    JUNIOR = "junior"
    SENIOR = "senior"


class Priority(StrEnum):
    NORMAL = "normal"
    URGENT = "urgent"


def db_enum(enum_type):
    return Enum(enum_type, native_enum=False, create_constraint=True,
                validate_strings=True, values_callable=lambda e: [v.value for v in e])


class Base(DeclarativeBase):
    pass


class TicketFields:
    id: Mapped[str] = mapped_column(String(2), primary_key=True)
    status: Mapped[Status] = mapped_column(db_enum(Status), default=Status.PENDING)
    technician: Mapped[Technician | None] = mapped_column(db_enum(Technician))

class Ticket(TicketFields, Base):
    __tablename__ = "tickets"


class BaseV2(DeclarativeBase):
    pass


class TicketV2(TicketFields, BaseV2):
    __tablename__ = "tickets"

    priority: Mapped[Priority] = mapped_column(
        db_enum(Priority), server_default=text("'normal'")
    )
