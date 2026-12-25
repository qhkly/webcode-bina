"""Compare the Bina compact layout and legacy scan, without rebuilding host."""
from pathlib import Path
import hashlib
import shutil
import subprocess
import tempfile
import time
import sys

EXE = Path(sys.argv[1] if len(sys.argv)>1 else "target/debug/bina").resolve()
EXAMPLES = Path(__file__).resolve().parent.parent / "examples/order-system"
before = hashlib.sha256(EXE.read_bytes()).hexdigest()
with tempfile.TemporaryDirectory(prefix="bina-mall-bench-") as t:
    for n in [3, 10, 30, 60]:
        work = Path(t) / str(n)
        work.mkdir()
        app = [x for x in (EXAMPLES/"mall.bapp").read_text().splitlines()
               if not x.startswith("object StockUnit ")]
        pos = next(i for i,x in enumerate(app) if x.startswith("collection stock "))
        names = [f"tea-{i}" for i in range(n)]
        app[pos] = "collection stock StockUnit " + " ".join(names)
        app[pos:pos] = [f"object StockUnit {name} stock-product=tea stock-status=available"
                        for name in names]
        (work/"mall.bapp").write_text("\n".join(app)+"\n")
        for name in ["reference-mall-stock.bina","reference-mall-reserve.bina","reference-mall-orders.bina"]:
            shutil.copy(EXAMPLES/name, work/name)
        def run(*args):
            start = time.perf_counter()
            out = subprocess.run([EXE,"app",work/"mall.bapp",work/"store",*args],
                                 capture_output=True,text=True)
            return (round((time.perf_counter()-start)*1000,2),
                    out.returncode,out.stdout.strip(),out.stderr.strip()[-100:])
        init = run("init")
        assert init[1] == 0, init
        old = run("stock","tea")
        shutil.copy(EXAMPLES/"reference-mall-stock-index.bina",work/"reference-mall-stock.bina")
        new = run("stock","tea")
        print(n,"scan",old,"compact",new)
        # Distinguish pre-invocation capacity failure from result mismatch.
        if old[1]==0:
            assert old[2] == new[2] == '{"stock":'+str(n)+'}', (old,new)
        else:
            assert "property query edge budget" in old[3], old
            assert new[1] != 0 and "property query edge budget" in new[3], new
assert before == hashlib.sha256(EXE.read_bytes()).hexdigest()
print("fixed_host_sha256",before)
