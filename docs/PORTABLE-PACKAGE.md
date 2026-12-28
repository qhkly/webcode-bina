# Bina SDK (portable candidate)

No system installer is needed. Unpack the archive on the matching OS/CPU.
Bina SDK is the standalone Bina developer toolkit, including compiler and runtime tooling.
Existing archive names and installation paths are unchanged.
The two binaries must stay together in the `bin` directory. From the
unpacked root, run:

- macOS/Linux: `./bin/bina check examples/variables.bina` then
  `./bin/bina run examples/variables.bina`
- Windows PowerShell: `.\bin\bina.exe check examples/variables.bina`
  then `.\bin\bina.exe run examples/variables.bina`

The sample returns 42. You may add the absolute path of `bin` to your
user PATH. Verify the archive against the separate SHA256SUMS.txt before
unpacking. The package uses the repository's included license, not standard
MIT. This is a research preview; signatures/notarization are not provided.

The CLI check/run operations do not need Rust on PATH. The separate
`bina build` command needs the host Rust toolchain and linker. The included
bina-native-runner is an adjacent trusted-image helper; execution of its
ARM64 native image is supported on macOS/Linux ARM64 only. On the x64
Linux/Windows and Intel macOS packages it is a compatibility stub, not
native-image support. The ordinary CLI check/run and host-toolchain build
remain available for those platforms.

## Candidate packaging (developer)

The Portable CLI packages workflow creates artifacts for
Linux x86_64 GNU, Linux ARM64 GNU (aarch64-unknown-linux-gnu), macOS ARM64,
macOS Intel x86_64 (x86_64-apple-darwin), and Windows x86_64 MSVC on matching
CI hosts. Intel macOS uses the native macOS 15 Intel runner. Select the
macOS archive matching `uname -m`: x86_64 for Intel, arm64 for Apple silicon. Linux ARM64 is built on a native
Ubuntu 24.04 ARM64 runner and validated by the Language CI matrix, as well as
archive and unpacked CLI smoke tests. Choose the Linux archive matching
`uname -m` (x86_64 or aarch64); the GNU builds require a compatible glibc
Linux userspace. Older distribution compatibility is not promised.
It builds both locked release binaries and calls the Python 3.11+ standard
library packager; no GitHub release, tag, publication or deployment is made.
It runs for packaging-path changes on candidate PRs and by explicit manual
dispatch once the workflow exists on the default branch. Ordinary source-only
PRs use Language CI, not an additional packaging build. A candidate PR package
can be generated before Language CI completes; require that matrix to pass
before promoting or publishing it. See [GitHub manual workflow
requirements](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow).

Local dev example for an already-built, tested macOS ARM64 pair:

```sh
python3 tools/package-cli.py --target aarch64-apple-darwin \
  --bin-dir target/debug --out-dir target/package-smoke \
  --revision <binary-source-commit> --mode local-smoke
```

Use the SHA of the commit actually used to compile those binaries. The
archive name and BUILD-INFO distinguish local-smoke from release-optimized
CI candidates; no binaries are built by the packager. It only includes
the explicit binaries, README files, LICENSE, third-party notices, the Rust
standard library copyright report, this install note, a sample
and build info. It checks binary format/architecture, exact archive
readback, and check/run from the unpacked tree without Rust on PATH.
Linux/macOS archives are tar.gz; Windows archives are zip. A formal
version/tag and any OS-specific installer or signing are separate decisions.

Keep the included LICENSE, THIRD-PARTY-NOTICES.txt and
RUST-STANDARD-LIBRARY-COPYRIGHT.html with redistributed copies. The project
license remains MITNC-1.0, with its stated exclusions; these third-party notices
identify separate upstream licenses and do not alter the project license or
provide additional commercial-use authorization. The alpha.2 standard-library
notice corresponds to Rust 1.101.0.
