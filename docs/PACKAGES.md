# Bina package foundation (experimental)

A project locks an exact dependency **graph**, not a copied directory tree.
A package has a name, a SemVer version and a SHA-256 of its checked .bnet
payload. Every dependency instance additionally has an importing context.
The same payload can appear in different contexts without duplicating its
graph; different versions can coexist. The project lock, not global names,
chooses which instance an import alias resolves to.

## Lock format 1

A UTF-8 text file (convention: bina.lock), with this record syntax:

    BINA-LOCK 1
    package <instance-id> <package-name> <exact-semver> <sha256>
    root <alias> <instance-id>
    dep <owner-instance-id> <alias> <target-instance-id>

Identifiers start with an ASCII alphanumeric character and contain only
ASCII letters, digits, dot, hyphen or underscore. SHA-256 is 64 lowercase
hex characters. Exact versions are validated by SemVer. The canonical
encoder sorts records. Duplicate aliases, missing references, unreachable
instances, cycles and conflicting payloads for the same name/version in
one lock are rejected. Instance IDs are local to the lock; never use a
bare node ID or package name as a global identity.

For example, order and goods can share a wrapper's payload, while
`dep order util util1` and `dep goods util util2` resolve to versions 1
and 2 respectively. A second project's lock can reuse util1 without
copying its payload.

## Local CLI

    bina store-file example.bina example.bnet
    bina package-publish cache example.bnet
    bina package-check bina.lock
    bina package-run cache bina.lock util
    bina package-run cache bina.lock util order
    bina package-checkout cache bina.lock util dev.bnet order

Publish returns the actual hash to put in the lock; it validates the
program before installing a checksummed content-addressed file. Publishing
the same bytes again does not create another blob. Run resolves the alias
in the chosen context, links its imports, and executes the selected program. Checkout
creates a separate editable .bnet and refuses an existing destination.
The shared package is not edited. Lock validation does not eagerly open
every package; absent or corrupted content fails on first load.

## IDE/SDK contract

The Rust PackageStore is intended to be shared by the host across projects.
It keeps weak references to immutable graph payloads, keyed by SHA-256;
loaded handles hold the strong references. Opening a lock alone loads no
payload. Requesting an alias loads only that artifact. Releasing all handles
releases the corresponding graph from memory. load_dependency checks the
parent handle belongs to the supplied lock graph. The same package loaded
under two distinct dependency contexts retains separate metadata and
shares only the immutable payload. It does not share mutable runtime state.

The content store assumes a trusted local filesystem and cooperating
writers. It verifies SHA-256 before loading, uses no-clobber publication
and treats cached payloads as read-only through the SDK, not as an OS
security boundary. Already-loaded payloads are immutable in memory;
disk corruption is detected when opening the blob again. A content hash
proves byte identity, not publisher authenticity.

## Scope of this preview

The implementation deliberately uses exact locks and local source or native compiled program artifacts (with legacy IR compatibility). It does not yet resolve version ranges, fetch registries,
implement
cache disk garbage collection or authenticate publishers. The CLI links the selected source program and its declared imports. In-memory
sharing is within one PackageStore host, not across separate CLI processes.
AS99 must supply project authorization, per-project handles, package views,
lock updates and lifecycle management. The format is experimental.
Uses sha2 and semver instead of implementing cryptography or version
parsing from scratch. Cross-platform durability and CI must be verified
before release.


## Public function interfaces

A source package declares public functions with `pub fn`. Ordinary functions
remain private to the package's external interface. For example:

    fn hidden(x: Int) -> Int { x + 1 }
    pub fn increment(x: Int) -> Int { hidden(x) }
    fn main() -> Int { 0 }

The public marker and signature are encoded as graph facts; the interface is
derived by the checked compiler, not an independent hand-maintained declaration.
The current language requires a main entry point, which cannot be exported.
The initial public API supports Int and Bool, typed arguments and return values,
and the existing bounded interpreter.

    bina package-interface cache bina.lock - util
    bina package-call cache bina.lock - util increment 41

Use an importing instance ID instead of `-` to resolve a transitive dependency
in that instance's lock context. The Rust LoadedPackage interface/call methods
expose the same capabilities to a host IDE. Private names, incorrect argument
counts/types and invalid graph signatures are rejected. Two contexts can call
different versions of the same named function with the same signature.
The host can also use the linked program API described below. Class/property
interfaces require those language constructs to be implemented first.

## Source imports and static linking

A program declares the interface it expects from a locked dependency:

    import util.add(x: Int) -> Int;
    fn main() -> Int { util.add(40) }

Import declarations and call targets are stored as ordinary graph facts.
The local checker validates the declared parameter and return types.
A local check is not a completed link; standalone execution and native
build refuse unresolved imports, even when a declaration is unused.
The package linker resolves each alias in the importing instance's lock,
matches the declared signature against a verified public export, and
rejects missing, private or incompatible functions. Source graphs remain
independent; only the derived executable function IDs are remapped.
Identical graph payloads in different dependency contexts are shared,
but their derived functions are linked separately when needed.

    bina package-run cache bina.lock app
    bina package-build cache bina.lock app app-executable

The interpreter and native backend share the linked function table and
call budget. The executable does not need the original network or lock
at runtime. The tests link two versions through the same wrapper graph
and verify execution after the cache and lock have been removed.
The linker follows declared imports rather than eagerly loading unrelated
locked packages. Preview limits: 128 linked instances, one million nodes,
two million links and 65,536 derived functions, with existing per-program
compiler limits. These are not a full resource sandbox.

The same linker now supports independently distributed compiled IR packages as described below. The
language currently has only Int/Bool function signatures; class and
property metadata, automatic version resolution and actual AS99 integration
remain outstanding. Local editor checks may accept an unlinked declaration;
the full package link is required to validate compatibility.

## Legacy compiled IR packages (migration compatibility)

    bina package-compile-ir util.bnet util.bpk
    bina package-publish cache util.bpk
    bina package-interface cache bina.lock - util
    bina package-call cache bina.lock - util add 40

A legacy IR .bpk starts with BINAIR01 and contains bounded, typed binary executable
IR, public function signatures and declared imports. It does not contain
the original graph, source text, private function names or original
lexical/function node identities. The compiler normalizes executable
identities and validates the generated artifact again before publishing.
The loader independently checks expression types, call signatures,
lexical references, table bounds and return values/types before execution.
The cache uses the same SHA-256 addressing and lock syntax as source
packages; source blobs use .bnet and compiled blobs use .bpk. Source
and legacy IR packages share the same interpreter and native linker.
The SDK exposes is_compiled() and graph() (None for compiled artifacts).
A compiled package cannot be checked out as an editable source network.
The original source is not required for distribution or linking.

The compiled representation is portable IR, not a platform-specific
machine-code dynamic library or stable native ABI. It is not encryption
or protection against reverse engineering. An updated implementation
requires publishing a new artifact and updating the lock. The format
is experimental; it is versioned, not yet promised stable across releases.
Individual files are limited to 64 MiB; compiled IR additionally limits
functions/imports to 65,536, expressions to 100,000, nesting to 128 and
arity to 32. The mixed linker has an aggregate 128 MiB payload budget
(counted per instance), in addition to existing graph/function limits.
These limits do not bound all host memory or constitute a sandbox.
Cross-platform behavior and AS99 integration still require acceptance.

## Native BPK (default compiled distribution)

The default package compiler produces target-specific relocatable machine
code, not portable IR. Native .bpk uses BINANAT2, a versioned envelope
with typed public exports and imports, target triple, experimental ABI 2,
compiler fingerprint, symbol namespace, object payload and SHA-256 checksum.
The same content-addressed cache and exact dependency locks manage source
and native packages.

    bina package-compile util.bnet util.bpk
    bina package-publish cache util.bpk
    bina package-interface cache bina.lock - util
    bina package-build cache bina.lock app app-executable
    bina package-run cache bina.lock app

A native package can be compiled independently of its declared dependencies.
At consumer build time, each import is resolved through the importing
instance's exact lock and checked against the selected public signature.
BNET and BPK may depend on either format, with the same import declarations.
There is no separate header, and a native dependency does not need its
original source. For an optional embedded source/legacy-IR closure:

    bina package-compile-linked cache bina.lock util util.bpk

The ordinary native package does not embed the dependencies. Each native
artifact is linked once; each lock instance has its own immutable import
table. Calls carry the callee's context and shared depth/fuel budget.
The table is initialized dependency-first and lives for the synchronous
entry execution. The ABI uses a uniform native C-call boundary with
Int/Bool scalar slots; no bytecode interpreter, tracing GC or VM is needed.
The source-only run path retains interpretation; a source entry with a
native dependency builds and executes a temporary native executable.
Library-only BPK entry execution and direct host calls still need work.

Native output is optimized and omits debug information, but is not
encrypted or reverse-engineering-proof. The old experimental BINANAT1
objects have a different ABI and must be rebuilt from source. Legacy
BINAIR01 stays readable for migration through package-compile-ir, not
as the default distribution. The ABI is not yet stable between releases.

Acceptance on macOS arm64: one native wrapper payload linked once in two
contexts, importing a BNET version in one context and a native BPK version
in the other. The consumer produces 11012; deleting all source/cache/lock
files leaves the executable functional. The tests also reject missing
aliases, signature mismatches, checksum corruption and incompatible
target/compiler identity. The existing linked-closure test yields 1112.
Linking allows at most 8192 total import slots in addition to existing
instance and payload budgets.

Native objects are trusted executable code; checksums and object-header
checks do not establish authenticity or sandbox safety. ABI 2 still
requires the exact compiler fingerprint and target, can use Rust
standard-library symbols, and aborts on native execution failures.
Linux/Windows, asynchronous context lifetimes, larger types/ownership,
direct native host calls, registry, source override/PR workflow and
actual AS99 integration remain separate acceptance milestones.

## IDE read-only inspection

`package-check <lock>` emits the validated canonical lock. An IDE can
page its package instances and edges without loading any payload.
`package-info <cache> <lock> <owner-or-> <alias> <offset> <limit>`
opens an existing cache only, validates the selected artifact, and emits
BINA-PACKAGE-INFO 1 with the canonical lock SHA-256 revision, resolved
instance, kind (bnet / bpk-native / legacy-ir), native target or "-",
total public exports, and up to 32 typed function signatures.
No program runs, cache directory is created, or private functions are
listed. The lock revision lets a caller detect changes between pages.
Package-info is an inspection protocol, not an editable cache handle.

## Local development copies and explicit upgrades

The existing checkout command creates a standalone editable BNET from
a locked source package. Native BPK has no editable source graph.
Never edit a content-addressed cache entry in place. For example, with
a project-local cache and a locked dependency named util in instance app:

    bina package-checkout .bina/packages bina.lock util util-dev.bnet app
    bina package-revision bina.lock

Edit and save util-dev.bnet using the graph editor. To test it in the
consumer, stage a separate candidate lock using the exact revision
returned by package-revision:

    bina package-stage-development .bina/packages bina.lock app util 1.0.1-dev.1 REVISION util-dev.bnet development.lock
    bina package-run .bina/packages development.lock app

Only the selected resolved instance changes version and digest. Other
instances of the same package keep their original identities and
dependency contexts. The edited snapshot is added as immutable content
to the project's cache, not written over the original. Additional saved
edits require explicit restaging to a new candidate lock. This is not
yet automatic live override. Use "-" instead of an owner for a root alias.

To stage an upgrade, first obtain the exact newer artifact through a
trusted source and publish it to the project-local cache. The digest
returned by publication identifies the bytes to use:

    bina package-stage-upgrade .bina/packages bina.lock app util 2.0.0 REVISION DIGEST upgrade.lock
    bina package-build .bina/packages upgrade.lock app app-upgraded

Both commands keep the active lock unchanged, reject stale expected
revisions and existing candidate destinations, preserve dependency
edges, and verify every declared program import against its selected
dependency's public interface, including native imports. Validation
is bounded (128 instances, 128 MiB aggregate payload, 65536 signatures).
They do not execute the candidate or guarantee behavioral compatibility
or target compatibility; run the consumer's actual tests and native
build separately. Upgrade version must be newer by SemVer precedence;
development requires a distinct prerelease version and a BNET input.
The name/version association is explicitly supplied by the caller,
not authenticated by the content hash. Registry resolution, dependency
edge changes, automatic live overrides, atomic promotion of a tested
candidate, upstream PR workflow and shared cross-project cache are
separate work. Keeping the original lock permits immediate selection
of the old dependencies, without modifying original package bytes.
A failed output write after caching a valid development snapshot can
leave unused immutable content; no active dependency is changed.

## Explicit lock promotion and rollback

After separately testing a candidate with the consumer, switch the
active lock only with an explicit expected active revision, candidate
revision and new backup destination:

    bina package-switch .bina/packages bina.lock upgrade.lock ACTIVE_REV CANDIDATE_REV previous.lock

The operation takes the active lock's persistent .writer.lock sidecar,
checks both canonical revisions, preserves the package names, instance
IDs, roots and dependency edges, and revalidates all selected artifacts
and typed imports from disk. It publishes an exact backup of the old
lock without overwriting an existing backup, then syncs a temporary
file and atomically replaces the active lock. Concurrent cooperating
writers cannot both switch from the same revision. It does not run
consumer code or authenticate a claim that the candidate was tested.

To roll back, explicitly switch to the backup with the revisions reversed:

    bina package-switch .bina/packages bina.lock previous.lock CANDIDATE_REV ACTIVE_REV redo.lock

The old dependency content must still be present and valid. The backup
retains the original bytes, while active locks are written in canonical
form. A failed operation before replacement leaves the active lock
unchanged; a backup may remain. A directory-sync error after replacement
is an uncertain durability outcome: reopen the active lock to reconcile.
The lock protocol assumes cooperating writers and a trusted local
filesystem; it does not protect against hostile external file changes.
Windows/Linux and power-loss recovery have not been independently tested.
No automated behavioral-test attestation, release registry, or UI
activation is implied by this command.

Acceptance: two concurrent CLI promotions from one revision result
in exactly one success. Mixed BNET/BPK consumer output changes from
1111 to 1911 on promotion and returns to 1111 after explicit rollback.
Stale active/candidate revisions, existing backup, topology changes
and incompatible imports are rejected without replacing the active lock.

For an IDE checkout bound to a known lock revision, use
`package-checkout-checked <cache> <lock> <owner-or-> <alias> <revision> <new.bnet>`.
It resolves the exact checked lock snapshot and refuses stale revisions,
compiled packages or an existing destination. The legacy checkout command
is unchanged. The checked command prints the snapshot revision; it does
not change the active lock or package cache.

## Revision-bound behavioral assertion

    bina package-test .bina/packages candidate.lock CANDIDATE_REV - util increment 42 41

The command runs the selected export with explicit Int/Bool arguments and
compares the actual result with the expected value (42 above). Use a
function name of "-" with no arguments to run main. It loads the exact
revision before executing, reports expected/actual/status, and exits
nonzero on assertion failure or execution error. It does not activate
the lock or prove full test coverage. Automated package-test now uses
the checked interpreter for both main and exports, rejecting native
artifacts in the actual linked dependency closure. Explicit package-run
and package-build still support native execution/building for trusted
packages; neither is a native-code sandbox.

Acceptance: workspace Rust tests 65/65 passed, including correct and
incorrect assertions, stale revision rejection and unchanged lock bytes.


## Revision-bound reusable tool invocation

    bina package-invoke CACHE LOCK REVISION OWNER_OR_DASH ALIAS EXPORT [ARGS...]

The lock is loaded once, and its exact canonical revision must match
before linking. Invoke a public export with up to 32 canonical Int/Bool
arguments. The checked interpreter runs the selected dependency closure;
native artifacts are rejected (no native fallback). Private exports,
incorrect types/counts, stale revisions and runtime errors fail before
a successful result is reported. Successful response:

    BINA-PACKAGE-INVOKE 1
    revision SHA256
    result VALUE

The tool does not require a caller to know the expected answer, unlike
package-test. It does not edit the source graph or lock. This is a narrow
typed interpreter interface, not arbitrary native execution or a
general OS sandbox. The host must enforce authorization, time and
output limits and trusted file-system assumptions. See the reusable
example in examples/tools/shipping-quote.
