"""Compare the two Bina search paths in the same integrated CLI (stdlib only)."""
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
words = ["tea", "cup", "organic", "gift", "herbal"]
expected = [11, 36, 33, 6, 8] * 100
times = {"search": [], "scan": []}
with tempfile.TemporaryDirectory(prefix="bina-search-bench-") as d:
    store = str(pathlib.Path(d) / "store")
    subprocess.run([cli, "app", declaration, store, "init"], check=True,
                   capture_output=True, timeout=15)
    for round_number in range(7):
        for operation in (["search", "scan"] if round_number % 2 == 0 else ["scan", "search"]):
            request = "".join(f"{operation} {word}\n" for word in words * 100) + "quit\n"
            start = time.perf_counter()
            response = subprocess.run([cli, "app-session", declaration, store],
                                      input=request, capture_output=True, text=True,
                                      check=True, timeout=15)
            elapsed = time.perf_counter() - start
            assert [json.loads(line)["matches"] for line in response.stdout.splitlines()] == expected
            times[operation].append(elapsed)
for operation, elapsed in times.items():
    median = statistics.median(elapsed)
    print(f"{operation}: {len(elapsed)}x500 calls; total median {median*1000:.2f}ms; "
          f"median {500/median:.1f} calls/s; range {min(elapsed)*1000:.2f}-{max(elapsed)*1000:.2f}ms")
