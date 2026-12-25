# Local cold-start evidence (Bina f541a65)

These are two bounded independent agent exercises on a frozen compiler, not a
standardized benchmark or a claim of broad language mastery. No model was
trained, no third-party service was called to distribute these materials,
and neither evaluation changes the source under test. The project and
evaluation materials are subject to [LICENSE](../LICENSE); the license is
source-available and is not an unrestricted MIT license.

## Exercise 1: public teaching profile

The evaluator supplied an independent agent with a clean local bundle:
LICENSE, AGENT-QUICKSTART, machine-readable profile, public task manifest,
diagnostic/fixture guides, checker, and the locked Bina compiler plus three
compiled fixture runners. Reference solutions and Git history were omitted.
The agent wrote only three solve programs and did not use the original
checkout. The inputs and expected outputs for these teaching exercises are
public; they must not be described as held-out generalization tests.

Reported actual independent first-submission score: 15/15 output cases,
30/30 candidate compile/run checks, and 73/73 total checker steps. The
remaining 43 checks validate profile examples, guide examples and built-in
hosted fixtures, not agent-written business programs. The three submitted
solutions occupied 9 lines, 275 bytes; no subsequent source change was
needed. These totals are evidence for the workflow, not a standardized score.

Reproduce the public workflow using
[AGENT-QUICKSTART](AGENT-QUICKSTART.md) and `tools/agent-check.mjs --bundle`.
The binary revision was f541a65880dcb263ba9e83dda7c984933c0d2030.

## Exercise 2: private-case business tasks

A new isolated bundle provided the same revision's compiler and a temporary
local read-only audit host, a task contract, a few examples and the same
learning materials. The host adapter accepts actual agent-written Bina source
and uses the runtime's typed collection/reference API. No expected hidden
outputs, reference answers, checker source or repository history were
provided to the solver. The verifier and fixture preparation remained in a
separate local directory, with checksums recorded before grading. This was
a tool-scope separation on a personal machine, **not** an adversarial
OS-enforced sandbox. No external account information is needed.

The two tasks were:
- Read-only audit of related orders and stock objects, including durable
  graph state; the runtime host receives the candidate source instead of
  merely running a pre-written fixture.
- Largest affordable fulfillment quantity with a conditional voucher and
  nonmonotonic cost, invalid inputs and integer edge cases.

Reported actual independent first-submission results:

| Task | Correct outcomes | Wrong result | Compile/runtime errors | Mutation |
| --- | ---: | ---: | ---: | ---: |
| Hosted graph audit | 17/17 | 0 | 0 | 0 |
| Integer fulfillment | 61/61 | 0 | 0 | 0 |

No candidate changes were needed after first submission. The 17 hosted
queries ran across separate process invocations on fixture stores; file
digests checked that the read-only audit did not modify durable data.
The integer tests include deterministic randomized and boundary inputs.

Before this evaluation, the verifier accepted the correct internal
references on all 78 outcomes and rejected plausible incorrect programs.
The incomplete graph audit scored 15/17; another checking only stock status
rather than its relationship scored 16/17. A premature monotonic cost
search scored 47/61. The actual hidden cases and solution sources are
intentionally not reproduced here: keep them separate for future tests.
The hidden verifier returns only grouped scores/failure classes.

## Interpretation and next work

One independent session per exercise is a small sample. Model/version,
token use and comparable development-time measurements were not established
in this document; do not draw model rankings from it. The hosted audit proves
a read-only graph traversal was newly implemented and executed, not that an
agent can implement arbitrary schema design, concurrent transactions, full
ORM APIs or production services. Fixed hosted fixture checks in exercise 1
are distinct from candidate-written host source in exercise 2. Neither
exercise establishes runtime speed or that a model has incorporated Bina
into training data.

The next practical question is whether actual application work is easier
with fewer separate storage representations. See
[MALL-COMPARISON](MALL-COMPARISON.md) for the same durable reservation
contract in Bina and Node/SQLite.
