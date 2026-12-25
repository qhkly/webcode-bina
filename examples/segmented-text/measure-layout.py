"""Measure durable WAL allocation when a second text reuses three chunks."""
import argparse
import json
import pathlib
import subprocess
import tempfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("cli", type=pathlib.Path)
args = parser.parse_args()
cli = args.cli.resolve()
app = pathlib.Path(__file__).with_name("text.bapp").resolve()


def wire(text):
    return "text:" + text.encode("utf8").hex()


def run(store, *arguments):
    result = subprocess.run([str(cli), "app", str(app), str(store), *arguments],
                            capture_output=True, text=True, check=True, timeout=15)
    return json.loads(result.stdout)


for mode in ["shared", "distinct"]:
    with tempfile.TemporaryDirectory(prefix="bina-text-layout-") as tmp:
        store = pathlib.Path(tmp) / "store"
        assert run(store, "init") == {"result": "initialized"}
        first = [c * 15 for c in "ABCD"]
        second = [c * 15 for c in ("ABCE" if mode == "shared" else "EFGH")]
        wal = store / "wal/current.log"
        before = wal.stat().st_size
        assert run(store, "add", "four", *map(wire, first)) == {"result": "created"}
        middle = wal.stat().st_size
        assert run(store, "add", "four", *map(wire, second)) == {"result": "created"}
        after = wal.stat().st_size
        references = run(store, "prefix-count", wire(first[0]))["count"]
        assert references == (2 if mode == "shared" else 1)
        print(mode, "first WAL delta", middle-before, "second", after-middle,
              "first chunk references", references)
