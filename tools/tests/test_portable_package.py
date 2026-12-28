import importlib.util
from pathlib import Path
import struct
import tempfile
import unittest
import zipfile

spec = importlib.util.spec_from_file_location("packager", Path(__file__).resolve().parents[1] / "package-cli.py")
packager = importlib.util.module_from_spec(spec)
spec.loader.exec_module(packager)


class PortablePackageTests(unittest.TestCase):
    def test_third_party_notice_members_cover_lockfile(self):
        import tomllib
        self.assertEqual(packager.DOCS["THIRD-PARTY-NOTICES.txt"], "THIRD-PARTY-NOTICES.txt")
        self.assertEqual(packager.DOCS["docs/RUST-STANDARD-LIBRARY-COPYRIGHT.html"],
                         "RUST-STANDARD-LIBRARY-COPYRIGHT.html")
        notice_bytes = (packager.ROOT / "THIRD-PARTY-NOTICES.txt").read_bytes()
        notice = notice_bytes.decode("utf-8")
        lock = tomllib.loads((packager.ROOT / "Cargo.lock").read_text(encoding="utf-8"))
        for crate in lock["package"]:
            if "source" in crate:
                self.assertIn(f'=== {crate["name"]} {crate["version"]} ===', notice)
                self.assertIn(f'Archive SHA256: {crate["checksum"]}', notice)
        rust_bytes = (packager.ROOT / "docs/RUST-STANDARD-LIBRARY-COPYRIGHT.html").read_bytes()
        rust = rust_bytes.decode("utf-8")
        self.assertIn("Copyright notices for The Rust Standard Library", rust)
        # Release notice originals must survive checkout on every OS, including CRLF defaults.
        self.assertEqual(packager.sha(notice_bytes),
                         "b2bb72ad5d26a6b6eabefa95349b9335f9f021c39fc9640c84e3953ec6de0e41")
        self.assertEqual(packager.sha(rust_bytes),
                         "6ff267b906703be75054cd9148037ad347f3afa78f189108e60bd9933a0e3766")

    def test_target_headers(self):
        elf, macho, pe = bytearray(128), bytearray(128), bytearray(128)
        elf[:6] = b"\x7fELF\x02\x01"
        struct.pack_into("<H", elf, 16, 3)
        struct.pack_into("<H", elf, 18, 62)
        macho[:4] = b"\xcf\xfa\xed\xfe"
        struct.pack_into("<I", macho, 4, 0x0100000C)
        struct.pack_into("<I", macho, 12, 2)
        pe[:2] = b"MZ"
        struct.pack_into("<I", pe, 0x3C, 64)
        pe[64:68] = b"PE\0\0"
        struct.pack_into("<H", pe, 68, 0x8664)
        struct.pack_into("<H", pe, 86, 0x0002)
        struct.pack_into("<H", pe, 88, 0x20B)
        arm_elf = bytearray(elf)
        struct.pack_into("<H", arm_elf, 18, 183)
        packager.verify_binary(arm_elf, "aarch64-unknown-linux-gnu")
        intel_macho = bytearray(macho)
        struct.pack_into("<I", intel_macho, 4, 0x01000007)
        packager.verify_binary(intel_macho, "x86_64-apple-darwin")
        fixtures = {
            "x86_64-unknown-linux-gnu": elf,
            "aarch64-unknown-linux-gnu": arm_elf,
            "aarch64-apple-darwin": macho,
            "x86_64-apple-darwin": intel_macho,
            "x86_64-pc-windows-msvc": pe,
        }
        self.assertEqual(set(packager.TARGETS), set(fixtures))
        self.assertEqual(packager.TARGETS["aarch64-unknown-linux-gnu"], ("Linux", {"aarch64", "arm64"}, ".tar.gz"))
        self.assertEqual(packager.TARGETS["x86_64-apple-darwin"], ("Darwin", {"x86_64", "amd64"}, ".tar.gz"))
        for target, data in fixtures.items():
            packager.verify_binary(data, target)
            with self.assertRaises(ValueError):
                packager.verify_binary(data[:10], target)
            for other in packager.TARGETS:
                if other != target:
                    with self.assertRaises(ValueError):
                        packager.verify_binary(data, other)

    def test_archive_roundtrip_and_repeatability(self):
        entries = {"demo/bin/bina": (b"binary", 0o755), "demo/LICENSE": (b"license", 0o644)}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for extension in (".tar.gz", ".zip"):
                first, second = root / ("a" + extension), root / ("b" + extension)
                packager.write_archive(first, entries)
                packager.write_archive(second, entries)
                self.assertEqual(first.read_bytes(), second.read_bytes())
                unpacked = root / extension.lstrip(".")
                packager.unpack_verified(first, entries, unpacked)
                self.assertEqual((unpacked / "demo/bin/bina").read_bytes(), b"binary")
                with self.assertRaises(ValueError):
                    packager.unpack_verified(first, {"demo/LICENSE": entries["demo/LICENSE"]}, root / "extra")
                with self.assertRaises(ValueError):
                    packager.unpack_verified(first, {**entries, "demo/LICENSE": (b"changed", 0o644)}, root / "mismatch")

    def test_zip_nonregular_entry_and_nonempty_output_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / "bad.zip"
            with zipfile.ZipFile(archive, "w") as output:
                output.writestr("demo/", b"")
            with self.assertRaises(ValueError):
                packager.unpack_verified(archive, {"demo/": (b"", 0o644)}, root / "out")
            with self.assertRaises(ValueError):
                packager.empty_output_dir(root)
            with self.assertRaises(ValueError):
                packager.regular_bytes(root)
            packager.empty_output_dir(root / "new")


if __name__ == "__main__":
    unittest.main()
