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
in the chosen context and executes the selected standalone program. Checkout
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

The first implementation deliberately uses exact locks and local source
program artifacts. It does not yet resolve version ranges, fetch registries,
link Bina-language calls across package graphs, expose compiled-package ABI metadata, implement
cache disk garbage collection or authenticate publishers. The CLI runs a
single selected checked program, not a linked dependency graph. In-memory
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
These are host-mediated calls into independently checked source packages,
not Bina source-level imports or linked native binaries yet. Class/property
interfaces require those language constructs to be implemented first.
