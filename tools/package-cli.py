#!/usr/bin/env python3
"""Package only already-built Bina CLI binaries and a fixed documentation/sample list."""
import argparse
import gzip
import hashlib
import io
import os
from pathlib import Path
import platform
import re
import shutil
import stat
import struct
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parent.parent
TARGETS = {
    "x86_64-unknown-linux-gnu": ("Linux", {"x86_64", "amd64"}, ".tar.gz"),
    "aarch64-unknown-linux-gnu": ("Linux", {"aarch64", "arm64"}, ".tar.gz"),
    "aarch64-apple-darwin": ("Darwin", {"arm64", "aarch64"}, ".tar.gz"),
    "x86_64-apple-darwin": ("Darwin", {"x86_64", "amd64"}, ".tar.gz"),
    "x86_64-pc-windows-msvc": ("Windows", {"amd64", "x86_64"}, ".zip"),
}
DOCS = {
    "README.md": "README.md",
    "README.zh-CN.md": "README.zh-CN.md",
    "LICENSE": "LICENSE",
    "THIRD-PARTY-NOTICES.txt": "THIRD-PARTY-NOTICES.txt",
    "docs/RUST-STANDARD-LIBRARY-COPYRIGHT.html": "RUST-STANDARD-LIBRARY-COPYRIGHT.html",
    "docs/PORTABLE-PACKAGE.md": "INSTALL.md",
    "examples/binary-programming/variables.bina": "examples/variables.bina",
}


def regular_bytes(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected regular file, not link: {path}")
    return path.read_bytes()


def verify_binary(data, target):
    """Do not label binaries from another CPU/OS as the requested target."""
    if len(data) < 64:
        raise ValueError("truncated executable header")
    if target in ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"):
        # ELF e_machine: EM_X86_64=62, EM_AARCH64=183.
        machine = 183 if target.startswith("aarch64") else 62
        valid = (data[:6] == b"\x7fELF\x02\x01"
                 and struct.unpack_from("<H", data, 16)[0] in (2, 3)
                 and struct.unpack_from("<H", data, 18)[0] == machine)
    elif target in ("aarch64-apple-darwin", "x86_64-apple-darwin"):
        # Mach-O CPU_TYPE_ARM64=0x0100000C, CPU_TYPE_X86_64=0x01000007.
        cpu_type = 0x0100000C if target.startswith("aarch64") else 0x01000007
        valid = (data[:4] == b"\xcf\xfa\xed\xfe"
                 and struct.unpack_from("<I", data, 4)[0] == cpu_type
                 and struct.unpack_from("<I", data, 12)[0] == 2)
    elif target == "x86_64-pc-windows-msvc":
        offset = struct.unpack_from("<I", data, 0x3C)[0]
        valid = (data[:2] == b"MZ" and offset <= len(data) - 26
                 and data[offset:offset + 4] == b"PE\0\0"
                 and struct.unpack_from("<H", data, offset + 4)[0] == 0x8664
                 and struct.unpack_from("<H", data, offset + 24)[0] == 0x20B
                 and (struct.unpack_from("<H", data, offset + 22)[0] & 0x2002) == 0x0002)
    else:
        raise ValueError(f"unsupported target: {target}")
    if not valid:
        raise ValueError(f"executable does not match {target}")


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def payload(args):
    if not re.fullmatch(r"[0-9a-fA-F]{7,40}", args.revision):
        raise ValueError("revision must be a Git commit SHA")
    revision = git("rev-parse", "--verify", f"{args.revision}^{{commit}}")
    if args.mode == "candidate":
        if (revision != git("rev-parse", "HEAD") or
                git("status", "--porcelain", "--untracked-files=no")):
            raise ValueError("candidate packaging requires exact clean tracked checkout")
        expected = ROOT / "target" / args.target / "release"
        if args.bin_dir.resolve() != expected.resolve():
            raise ValueError(f"candidate binaries must be the explicit target release build: {expected}")
    version = tomllib.loads(regular_bytes(ROOT / "Cargo.toml").decode())["workspace"]["package"]["version"]
    if not re.fullmatch(r"[0-9A-Za-z.-]+", version):
        raise ValueError("unsupported package version")
    name = f"webcode-bina-{version}-{revision[:12]}-{args.target}-{args.mode}"
    files = {}
    suffix = ".exe" if args.target == "x86_64-pc-windows-msvc" else ""
    for binary in ("bina", "bina-native-runner"):
        filename = binary + suffix
        data = regular_bytes(args.bin_dir / filename)
        verify_binary(data, args.target)
        files[f"bin/{filename}"] = (data, 0o755)
    for source, destination in DOCS.items():
        files[destination] = (regular_bytes(ROOT / source), 0o644)
    info = [f"mode={args.mode}", f"version={version}", f"binary-source-revision={revision}", f"target={args.target}"]
    info.extend(f"sha256 {sha(data)}  {filename}" for filename, (data, _) in files.items() if filename.startswith("bin/"))
    files["BUILD-INFO.txt"] = (("\n".join(info) + "\n").encode(), 0o644)
    return name, files


def write_archive(path, entries):
    if path.suffix == ".zip":
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            for name, (data, mode) in sorted(entries.items()):
                entry = zipfile.ZipInfo(name)
                entry.create_system = 3
                entry.external_attr = (stat.S_IFREG | mode) << 16
                archive.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED)
    else:
        with path.open("wb") as raw, gzip.GzipFile(filename="", fileobj=raw, mode="wb", mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w:") as archive:
                for name, (data, mode) in sorted(entries.items()):
                    entry = tarfile.TarInfo(name)
                    entry.size, entry.mode, entry.mtime = len(data), mode, 0
                    archive.addfile(entry, io.BytesIO(data))


def unpack_verified(path, entries, destination):
    """Read back an exact whitelist; never use unrestricted extractall()."""
    def write(name, data, mode):
        if (data, mode) != entries[name]:
            raise ValueError(f"archive readback mismatch: {name}")
        output = destination / name
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(data)
        if os.name != "nt":
            output.chmod(mode)

    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            members = archive.infolist()
            if sorted(m.filename for m in members) != sorted(entries):
                raise ValueError("archive has missing, extra or duplicate entries")
            for member in members:
                attributes = member.external_attr >> 16
                if not stat.S_ISREG(attributes):
                    raise ValueError("archive contains nonregular entry")
                write(member.filename, archive.read(member), stat.S_IMODE(attributes))
    else:
        with tarfile.open(path, "r:gz") as archive:
            members = archive.getmembers()
            if sorted(m.name for m in members) != sorted(entries):
                raise ValueError("archive has missing, extra or duplicate entries")
            for member in members:
                if not member.isfile():
                    raise ValueError("archive contains nonregular entry")
                with archive.extractfile(member) as data:
                    write(member.name, data.read(), member.mode)


def smoke(directory, target):
    cli = directory / "bin" / ("bina.exe" if target == "x86_64-pc-windows-msvc" else "bina")
    # Both operations must work without Rust installed on PATH. 'build'
    # deliberately remains outside this smoke: it requires the host rustc/linker.
    env = dict(os.environ, PATH="")
    for operation in ("check", "run"):
        result = subprocess.run(
            [str(cli), operation, "examples/variables.bina"], cwd=directory,
            env=env, capture_output=True, text=True, timeout=30, check=True,
        )
        expected = "OK: Int" if operation == "check" else "42"
        if result.stdout.strip() != expected:
            raise ValueError(f"{operation} smoke returned {result.stdout!r}")


def empty_output_dir(path):
    if path.is_symlink():
        raise ValueError("output directory cannot be a symlink")
    path.mkdir(parents=True, exist_ok=True)
    if any(path.iterdir()):
        raise ValueError("choose a new empty output directory")


def package(args):
    os_name, architectures, extension = TARGETS[args.target]
    if platform.system() != os_name or platform.machine().lower() not in architectures:
        raise ValueError("package smoke must run on matching target OS and architecture")
    name, files = payload(args)
    entries = {f"{name}/{filename}": content for filename, content in files.items()}
    empty_output_dir(args.out_dir)
    archive = args.out_dir / (name + extension)
    sums = args.out_dir / "SHA256SUMS.txt"
    with tempfile.TemporaryDirectory(prefix="bina-package-") as temporary:
        stage = Path(temporary) / archive.name
        write_archive(stage, entries)
        unpack_verified(stage, entries, Path(temporary) / "unpacked")
        smoke(Path(temporary) / "unpacked" / name, args.target)
        digest = sha(stage.read_bytes())
        # Exclusive creation; never overwrite an existing candidate.
        with archive.open("xb") as destination:
            try:
                with stage.open("rb") as source:
                    shutil.copyfileobj(source, destination)
            except Exception:
                destination.close()
                archive.unlink()
                raise
        try:
            if sha(archive.read_bytes()) != digest:
                raise ValueError("published candidate archive checksum mismatch")
            with sums.open("x", encoding="ascii", newline="\n") as checksum:
                checksum.write(f"{digest}  {archive.name}\n")
        except Exception:
            archive.unlink()
            raise
    print(f"{archive.name}  SHA256={digest}")
    print("archive readback, checksum, unpacked check/run: PASS (42)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--out-dir", type=Path, required=True)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--mode", choices=("candidate", "local-smoke"), required=True)
    package(parser.parse_args())


if __name__ == "__main__":
    main()
