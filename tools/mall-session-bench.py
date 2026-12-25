"""Time build, warm queries and update with a single running Bina host."""
from pathlib import Path
import hashlib, statistics, subprocess, tempfile, time, shutil, sys

exe=Path(sys.argv[1] if len(sys.argv)>1 else "target/debug/bina").resolve()
examples=Path(__file__).resolve().parent.parent/"examples/order-system"
fingerprint=hashlib.sha256(exe.read_bytes()).hexdigest()
with tempfile.TemporaryDirectory(prefix="bina-resident-") as directory:
    for n in [3,10,20]:
        for indexed in [False,True]:
            root=Path(directory)/f"{n}-{indexed}";root.mkdir()
            app=[x for x in (examples/("mall-session.bapp" if indexed else "mall.bapp")).read_text().splitlines() if not x.startswith("object StockUnit ")]
            pos=next(i for i,x in enumerate(app) if x.startswith("collection stock "))
            names=[f"tea-{i}" for i in range(n)]
            app[pos]="collection stock StockUnit "+" ".join(names)
            app[pos:pos]=[f"object StockUnit {name} stock-product=tea stock-status=available" for name in names]
            decl=root/"mall.bapp";decl.write_text("\n".join(app)+"\n")
            for file in examples.glob("reference-mall-*.bina"):shutil.copy(file,root/file.name)
            with subprocess.Popen([exe,"app-session",decl,root/"store"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,bufsize=1) as child:
                def run(cmd,expect):
                    now=time.perf_counter()
                    child.stdin.write(cmd+"\n");child.stdin.flush()
                    out=child.stdout.readline().strip()
                    elapsed=(time.perf_counter()-now)*1000
                    assert out==expect,(cmd,out,child.stderr.read() if not out else "")
                    return elapsed
                run("init",'{"result":"initialized"}')
                first=run("stock tea",'{"stock":'+str(n)+'}')
                warm=[run("stock tea",'{"stock":'+str(n)+'}') for _ in range(10)]
                update=run("reserve tea req-a",'{"result":"created"}')
                after=[run("stock tea",'{"stock":'+str(n-1)+'}') for _ in range(10)]
                update2=run("reserve tea req-b",'{"result":"created"}')
                run("stock tea",'{"stock":'+str(n-2)+'}')
                child.stdin.write("quit\n");child.stdin.flush();assert child.wait()==0, child.stderr.read()
                print(n,"resident" if indexed else "scan","first/update_first/warm/after/update_warm_ms",
                   *(round(v,3) for v in (first,update,statistics.median(warm),statistics.median(after),update2)),flush=True)
assert fingerprint==hashlib.sha256(exe.read_bytes()).hexdigest()
print("fixed_host_sha256",fingerprint)
