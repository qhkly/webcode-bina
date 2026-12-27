# Dynamic repair-ticket comparison

The same repair contract as the original comparison, but printed IDs
are runtime inputs rather than six declared identities. Text must fit
1–15 UTF-8 bytes; case and spaces are preserved. The runtime accepts plain text via `app-current --raw-text`, without a
launcher-side wire encoder. Exact lookup permits status,
assignee, and priority updates but never replacement of the identity.

```sh
python3 examples/ab-repair-acceptance.py examples/ab-repair-bina-dynamic/run.sh
python3 examples/ab-repair-bina-dynamic/test_dynamic.py
```

56/56 common acceptance and 72/72 arbitrary-ID checks passed. Effective
application lines including launcher: v1 115, v2 149 (static candidate
98/125; original ORM 120/181). The shorter text limit is not equivalent
to general SQL string support. This is a refactoring, not an independent
timed AI-authoring trial.
