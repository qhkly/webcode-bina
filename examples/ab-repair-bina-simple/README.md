# Repair tickets after application usability fixes

Same business contract and independent acceptance suite as
`../ab-repair-bina`; the original measured implementation remains unchanged.
This variant removes the synthetic technician-grade class and roster used
to work around old argument/constant restrictions. The v2 assignment rule
directly references the already admissible junior technician identity.

Run `python3 examples/ab-repair-acceptance.py examples/ab-repair-bina-simple/run.sh`
from the repository root with the candidate Bina executable.
56/56 cases pass, including upgrade and preserved data. Effective application
lines including launcher: v1 98, v2 125 (originally 112 and 139).
The launcher uses `app-current`, eliminating the extra business-query
probe and selecting the active declaration under a single store lock.
This is a small refactoring of an existing implementation, not another
independent timed AI-authoring trial.
