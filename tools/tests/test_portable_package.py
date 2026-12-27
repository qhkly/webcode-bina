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
        for target, data in zip(packager.TARGETS, (elf, macho, pe)):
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
