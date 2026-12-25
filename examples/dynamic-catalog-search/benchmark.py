"""Small end-to-end Bina substring query comparison, no external dependencies."""
import argparse
import json
import pathlib
import statistics
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("cli", type=pathlib.Path)
args = parser.parse_args()
cli = str(args.cli.resolve())
declaration = str(pathlib.Path(__file__).with_name("catalog.bapp").resolve())
docs = {
    "tea-v1": "China green tea 茶礼盒 jasmine",
    "mug-v1": "Tea Mug Café ceramic",
    "gift-v1": "abcdefghijklmn🙂礼盒 Gift",
    "book-v1": "Hidden Tea handbook",
}
words = ["China", "tea", "Tea", "茶", "礼盒", "Café", "n🙂礼", " Gift", "staff-secret", "absent"] * 30
expected = [sum(1 << i for i, value in enumerate(docs.values()) if i != 3 and word in value) for word in words]
times = {"contains": [], "scan": []}


def wire(text):
    return "text:" + text.encode("utf8").hex()


with tempfile.TemporaryDirectory(prefix="bina-catalog-bench-") as d:
    store = str(pathlib.Path(d) / "store")
    def app(*arguments):
        return json.loads(subprocess.run([cli, "app", declaration, store, *arguments],
                                         capture_output=True, check=True, text=True, timeout=15).stdout)
    assert app("init") == {"result": "initialized"}
    for anchor, text in docs.items():
        assert app("doc-add", wire(text), anchor) == {"result": "created"}
    assert app("private-doc-add", wire("staff-secret Tea 礼盒"), "staff-v1") == {"result": "created"}
    for round_number in range(7):
        order = ["contains", "scan"] if round_number % 2 == 0 else ["scan", "contains"]
        for operation in order:
            request = "".join(f"{operation} {wire(word)}\n" for word in words) + "quit\n"
            start = time.perf_counter()
            response = subprocess.run([cli, "app-session", declaration, store],
                                      input=request, capture_output=True, text=True,
                                      check=True, timeout=30)
            elapsed = time.perf_counter() - start
            assert [json.loads(line)["matches"] for line in response.stdout.splitlines()] == expected
            times[operation].append(elapsed)
for operation, elapsed in times.items():
    middle = statistics.median(elapsed)
    print(f"{operation}: {len(elapsed)}x{len(words)} calls; median {middle*1000:.2f} ms; "
          f"{len(words)/middle:.1f} calls/s; range {min(elapsed)*1000:.2f}-{max(elapsed)*1000:.2f} ms")
