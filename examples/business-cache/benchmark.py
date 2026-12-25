"""Same workload and scope: Bina session result cache vs fresh graph aggregate."""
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
calls = 500
times = {"cached-total": [], "scan-total": []}
with tempfile.TemporaryDirectory(prefix="bina-cache-bench-") as d:
    store = str(pathlib.Path(d) / "store")
    subprocess.run([cli, "app", declaration, store, "init"], check=True,
                   capture_output=True, timeout=15)
    for round_number in range(7):
        order = ["cached-total", "scan-total"] if round_number % 2 == 0 else ["scan-total", "cached-total"]
        for operation in order:
            request = (operation + "\n") * calls + "hits\nquit\n"
            start = time.perf_counter()
            response = subprocess.run([cli, "app-session", declaration, store],
                                      input=request, capture_output=True, text=True,
                                      check=True, timeout=30)
            elapsed = time.perf_counter() - start
            actual = [json.loads(line) for line in response.stdout.splitlines()]
            assert actual[:-1] == [{"total": 80}] * calls
            assert actual[-1] == {"hits": calls-1 if operation=="cached-total" else -1}
            times[operation].append(elapsed)
for operation, elapsed in times.items():
    median = statistics.median(elapsed)
    print(f"{operation}: {len(elapsed)}x{calls} calls; median {median*1000:.2f} ms; "
          f"{calls/median:.1f} calls/s; range {min(elapsed)*1000:.2f}-{max(elapsed)*1000:.2f} ms")
