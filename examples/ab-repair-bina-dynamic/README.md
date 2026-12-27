# Dynamic repair-ticket comparison

The same repair contract as the original comparison, but printed IDs
are runtime inputs rather than six declared identities. Text is exact nonempty UTF-8, bounded by resource budgets; case and spaces
are preserved. Short values keep their historical identities. The runtime accepts plain text via `app-current --raw-text`, without a
launcher-side wire encoder. Exact lookup permits status,
assignee, and priority updates but never replacement of the identity.

```sh
python3 examples/ab-repair-acceptance.py examples/ab-repair-bina-dynamic/run.sh
python3 examples/ab-repair-bina-dynamic/test_dynamic.py
```

56/56 common acceptance and 72/72 arbitrary-ID checks passed. Effective
application lines including launcher: v1 115, v2 149 (static candidate
98/125; original ORM 120/181). The current domain work budget is not equivalent to general SQL string
capacity. This is a refactoring, not an independent
timed AI-authoring trial.
