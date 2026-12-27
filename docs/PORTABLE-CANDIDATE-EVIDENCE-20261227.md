# Bina local candidate evidence — 2026-12-27

- Functional base: `2a0192e` (325 Rust, 61 Node, 73 agent checks verified).
  First-class category implementation `52d563a`, followed by evidence
  `db90610`: 2 new Rust tests normal/1 MiB, 112 focused Rust regression
  passes (one existing ignored helper), 72 arbitrary-ID CLI checks.
- Cherry-picked `39527a3` as `ed64812`: only two Node test assertions.
  Extended 16-byte exact text is valid; oversize sliced chunks still reject.
  The two selected Node cases both pass against the unchanged candidate
  binary SHA-256 `e491c21be82493d76b2602428293086e808d272f1b1d3af0c16e3a82fffd0637`.
  No ORM/other experiments or new Rust source entered this round.
- The existing Language CI builds/tests on three OSes but has no artifact
  step. Prior real run 52065353327 logs confirm Linux x86_64 GNU, macOS
  ARM64, Windows x86_64 MSVC host triples. Historical GitHub prerelease
  v0.1.0-alpha.1 has one macOS ARM64 tar.gz (335,192 bytes) and SHA256SUMS;
  inspection of its internal entries was blocked by a TLS timeout.
- New Portable CLI packages workflow packages on packaging-specific PRs or
  explicit dispatch, uploads artifacts only, has read-only repository
  permissions and no tag/release/deployment steps. It builds the locked
  release pair with an explicit host target. Both executables stay adjacent;
  README (two languages), repository LICENSE, INSTALL, sample and BUILD-INFO
  are the only other archive entries. Target/header, archive integrity and
  unpacked check/run smoke are enforced. No installation of Rust is needed
  for the ordinary prebuilt CLI check/run; `bina build` uses host rustc/linker.
  The native image runner has an ARM64 Unix-only backend.
- Local packaging verification: Python helper tests 3/3; actual macOS ARM64
  local-smoke archive in `target/portable-candidate-local-smoke/` is 3,819,146
  bytes; SHA-256
  `e7e9a73996ed4e0eb9d200bcbcfb6e8bc374f3ee34f1a6ae46b98f64f834f482`.
  Exact whitelist/readback, checksum, extraction, and empty-PATH sample
  check/run (42) passed. This uses previously verified development binaries,
  **not** a newly optimized release or proof of Linux/Windows packaging.
- Next gate: after explicit push/PR approval, require three-platform
  Language CI plus packaging artifact smoke on the same tested revision.
  Review real Linux/macOS/Windows archives before any separate promotion,
  version change, signing or release. No formal publication has occurred.
