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

The default package compiler now produces native relocatable machine code,
not portable IR. A native .bpk uses BINANAT1, a versioned envelope with
an embedded typed public interface, target triple, ABI 1, compiler
fingerprint, symbol namespace, object payload and SHA-256 checksum.
The same content-addressed cache and exact dependency locks manage both
source and native packages.

    bina package-compile util.bnet util.bpk
    bina package-publish cache util.bpk
    bina package-interface cache bina.lock - util
    bina package-build cache bina.lock app app-executable
    bina package-run cache bina.lock app

For a source package that imports other source or legacy IR packages,
compile the exact locked closure into a native library:

    bina package-compile-linked cache bina.lock util util.bpk

The dependency closure is statically embedded at library compilation.
Consumers use the ordinary import declaration and exact lock, without
a separate header. A source entry may import native libraries and other
source packages together. Source instances are separately compiled using
lock-context-derived symbols; native objects are linked directly.
All generated calls share the existing depth and fuel budget.
The source-only run path retains interpretation for development; a mixed
source/native entry builds and executes a temporary native executable.

Native output is optimized, has no debug information, and requires no
Bina VM or tracing garbage collector. Native library packages expose
public signatures but no editable source graph. Reverse engineering is
not prevented. Legacy BINAIR01 remains readable and is available only
through the explicit package-compile-ir migration command.

Current acceptance: macOS arm64, two versions of a native library
called by one BNET entry, a BPK compiled from a locked source dependency
closure, independent executable after deleting the original source and
cache, corruption and incompatible-signature rejection. Native target
and exact compiler fingerprint must match. ABI 1 is experimental and
may depend on Rust standard-library symbols; runtime failures abort
rather than propagate a cross-package exception. Native objects are
trusted executable code, not sandboxed or authenticated by a checksum.
Object-header checks are not a full machine-code verifier.

Remaining work: native packages with separately resolved external
dependencies (including native-to-source and native-to-native linking
at consumer build time), native library host calls and entry points,
portable ABI evolution, Linux/Windows build acceptance, package registry,
source override/PR lifecycle, and actual AS99 integration.
