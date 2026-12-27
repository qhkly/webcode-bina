# Repair tickets after application usability fixes

Same business contract and independent acceptance suite as
`../ab-repair-bina`; the original measured implementation remains unchanged.
This variant removes the synthetic technician-grade class and roster used
to work around old argument/constant restrictions. The v2 assignment rule
directly references the already admissible junior technician identity.

Run `python3 examples/ab-repair-acceptance.py examples/ab-repair-bina-simple/run.sh`
from the repository root with the candidate Bina executable.
56/56 cases pass, including upgrade and preserved data. Effective application
lines including launcher: v1 106, v2 133 (previously 112 and 139).
This is a small refactoring of an existing implementation, not another
independent timed AI-authoring trial.
