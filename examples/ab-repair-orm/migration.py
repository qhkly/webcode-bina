from sqlalchemy import inspect

from models import Base


def initialize(engine):
    Base.metadata.create_all(engine)
    return "initialized"


def has_priority(bind):
    inspector = inspect(bind)
    return inspector.has_table("tickets") and any(
        column["name"] == "priority" for column in inspector.get_columns("tickets")
    )


def upgrade(engine):
    initialize(engine)
    with engine.begin() as connection:
        if has_priority(connection):
            return "already-evolved"
        connection.exec_driver_sql(
            "ALTER TABLE tickets ADD COLUMN priority VARCHAR(6) "
            "NOT NULL DEFAULT 'normal' CHECK (priority IN ('normal', 'urgent'))"
        )
    return "evolved"
