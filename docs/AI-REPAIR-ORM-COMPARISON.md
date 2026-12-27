# Third arm: ORM / DAO / Service — 2026-12-27

User correctly distinguished direct SQL from a normal layered application.
The earlier Python+SQLite arm is retained as the minimal implementation
lower bound, not the sole conventional architecture. A third fresh,
independent inherited-model agent implements the same contract on SQLite
through actual SQLAlchemy 2.1.10. Its source did not read either prior arm or
the common acceptance runner.

The independent arm has mapped ORM entities/enums (`models.py`), session
repository/DAO (`repository.py`, session.get/add/select/count), business
service/transactions (`service.py`), schema migration (`migration.py`),
and CLI/launcher. CRUD goes through ORM; raw SQL only for additive DDL.
No artificial generic abstractions; actual V1 data retained after in-place
ALTER TABLE. V1 and V2 mapper classes share unchanged fields and allow queries
before/after migration. This is a conventional compact layered application,
not a claim that every framework requires these exact layers.

## Measured comparison

| Metric | Bina | Python+SQLite direct | SQLAlchemy + DAO + Service |
|---|---:|---:|---:|
| Common independent CLI sequence | 56/56 | 56/56 | 56/56 |
| V2 nonblank/noncomment application + launcher lines | 139 | 111 | 181 |
| V1 same line metric where known | 112 | not measured uniformly | 120 |
| V1→V2 added net same-metric lines | 27 | not measured uniformly | 61 |
| Implementer approximate elapsed | ~148s after first file, docs discovery before | ~93s | ~113s excluding dependency setup |
| Public CLI median across common sequence | 28.845 ms | 41.891 ms | 218.469 ms |

One sample per arm; elapsed measurements have different start/reporting
boundaries and do not measure inherent language speed. Each CLI call opens
a new process; import/startup/probe costs dominate. Do not use these medians
as a database throughput claim. Dependencies were installed in an isolated
ignored virtualenv; initial Alembic resolution and alternative offline Prisma
attempt were not counted in authoring time. Only SQLAlchemy pinned version
2.1.10 was ultimately needed. No global installation.

ORM arm V1 22 CLI checks, V2 same actual V1 DB 37 checks, independent own
full 56 checks passed, then root common 56 checks passed. Original inode,
old states and technician assignments retained; new and old records
default normal. No concurrency/power-loss/other RDBMS claims for this arm.
Bina agent hit real authoring friction while ORM agent reported no failed
own test attempts; direct SQL agent additionally verified concurrency
and SQL integrity, unlike the other two arms.

## What this changes

Comparing language-as-ORM against a minimal raw SQL script was too narrow.
Against the layered ORM implementation, Bina's final application is **42
effective lines fewer (23.2%)**. Upgrade net added lines are **27 instead
of 61**, or about 56% less by this limited metric. The Bina engine provides
typed relations, persistence, graph defaults and transaction effects, so
application author does not separately design an ORM model, DAO, or SQL
schema migration. The ORM arm introduced a V2 mapper, new enum attribute,
DAO count method, service rule, CLI options and migration DDL, whereas Bina
changes the declaration and business methods without rewriting constructor.
Line metrics are style dependent; compact SQL can be entirely reasonable
for a small CLI.

However this one AI authoring trial still shows the mature ORM written
faster than Bina in elapsed time. Bina has credible architectural compression
but must reduce actual authoring friction (duplicate-identity arguments,
membership-only collections and value visibility) before claiming overall AI
productivity superiority. Next test a more realistic related-entity evolution
and repeat with clean agents after simplification; do not overfit a single
small enum-field exercise or add unnecessary layers to inflate the comparison.

Reproduce from authorized project root with the isolated interpreter:
```sh
python3 examples/ab-repair-acceptance.py examples/ab-repair-orm/run.sh
target/ab-repair-orm-venv/bin/python examples/ab-repair-orm/test_cli.py
```
By default the launcher locates the existing isolated venv relative to its
location; alternatively create one and install `requirements.txt`. No real
business data, production action, mainline change or push.
