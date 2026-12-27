# First-class category pilot — bounded candidate

A category is an ordinary named identity with attached conditions, not a class
whose instances or members are copied. This is an additive application
experiment, not a new rule engine.

- Use the existing app-current raw-text wire, keys.input/intern/lookup, ordinary
  refs.create/find/named and the same current declaration, collection scope,
  creation grant, write budget and atomic builder. Generic Bina code resolves
  runtime predicate=target text arguments to granted Refs; only the actual name
  is interned. A class name is never hardcoded in the operator.
- Guest imports: refs.define_category(category, predicate, target, ...)
  attaches a bounded nonempty conjunction to the newly created ordinary Ref in
  the same transaction. The data shape is independent of the number of terms:
  category -> role-condition binding -> condition descriptor, then predicate
  and target role bindings; no MARKER_STATEMENT or materialized group members.
  Use binary-pattern bind/decode_binding; no extra index/database.
- refs.category_matches(category, subject) accepts an ordinary identity;
  it checks all terms against the invocation's authoritative typed field view
  (including logical defaults) or standalone relation view at the same revision.
  Conditions are descriptors, not facts about any existing subject. A definition
  grants no additional visibility. Missing/invalid/ambiguous definitions,
  incompatible types and unreachable terms reject. Definition write/creation
  failure aborts the whole transaction; category query never commits.
- The CLI fixture exercises one and two terms, four dynamic names, overlapping
  categories, logical shared-default field evolution and update, independent reopen, grant/type rejection, late rollback, absence
  of a wildcard for an ordinary undecorated object, and stable graph IDs.
- d3dd864 currently rejects combining a standalone relation constant with
  value-use or create. The existing name/constructor/typed read, fact relation
  and shared atomic builder are proven individually. Joining their existing
  authority and budgets and attaching/reading condition descriptors is the
  actual language/runtime gap. Do not bypass it with a separate command.
- No recursive rules, OR/NOT, inheritance, auto-membership facts or arbitrary
  execution. Existing specialized point/artifact/cache/native modes remain
  separate until independently justified. This is the deliberately bounded pilot contract.

Composition constraints:
- Keep existing text input/encoding limits (fixture uses at most three text
  args), name interning quota, constructor authority and immutable identity
  fields. Charge each condition against the existing effect budget, and
  validate bounded shape/handles/graph reads. No condition creates a new grant.
- Validate terms from the operation's declared scope/type contracts, not from
  whether a current object matches. A valid empty result is still a category.
  The API supports a bounded list independent of fixture arity; existing
  import/handle/call limits apply.
- The ordinary plain-relation wrapper currently passes no ValueBinding or
  CreateGrant, despite the common typed runner having both kinds of inputs.
  This is an implementation composition gap, not evidence that text naming
  or constructor identity is fundamentally incompatible with relation queries.
  Integrate only in that existing shared runner; the existing restrictions
  that protect exact-value identity, invisible subjects, structural nodes,
  and atomic commit are essential. Do not allow an untyped newly allocated
  object to become an arbitrary fact endpoint.
- No raw physical NodeId is accepted from an untrusted caller. The wire name
  is resolved by the current app's existing keys.lookup/refs.find; the new
  match import takes the ordinary Ref identity. The test independently
  decodes its stored conditions by graph ID after every mutation/reopen.

Candidate implementation:
the shared typed collection runner now accepts explicit standalone predicates
alongside the existing exact ValueBinding/CreateGrant. It prepares condition
contracts from the granted schema independently of live matches, decodes only
scoped descriptors using the bounded Reader and the existing role binding
decoder, and passes this invocation-local view into ReferenceEffects.
Definitions are permitted only on a newly durable constructor result, cost
one write budget per term and use that same private ChangeSetBuilder. Matching
revalidates every term against current grants and reads existing Slot.current
or RelationSlot.current; no cached result grants new authority. The red
fixture also rejects an existing-object redefinition, inadequate term write
budget, and reading a stored standalone condition from an operation that did
not explicitly receive its predicate. The corresponding Rust fixture exercises the same shared runtime.

Local verified evidence:
- Integrated baseline (functional parent 2a0192e) accepted ordinary named
  objects and standalone relationship updates; combined app-evolve failed at
  the old composition guard without modifying the WAL.
- Implementation 52d563a: warmed offline single-job Rust build succeeded;
  first_class_category passed 2/2 at normal stack and again with 1 MiB
  stack. Existing dynamic-name application CLI passed 72/72.
- Candidate Bina binary SHA-256:
  e491c21be82493d76b2602428293086e808d272f1b1d3af0c16e3a82fffd0637.
  The targeted old-behavior Rust regression also passed 112 tests, with one
  existing ignored subprocess helper (app/concurrency 2, app evolution 36,
  standalone relation 2, graph effects 2, local data service 17, mall
  transactions 14, reference IO 6, typed reference IO 33). No failure.
  Cross-platform release/CI remains a separate gate.
