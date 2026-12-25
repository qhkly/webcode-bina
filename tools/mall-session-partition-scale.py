"""1,000-unit real bounded scopes; compare two active products, no limit changes."""
from pathlib import Path
import hashlib, statistics, tempfile, subprocess, shutil, time, sys
root=Path(__file__).resolve().parent.parent/"examples/order-system"
exe=Path(sys.argv[1] if len(sys.argv)>1 else "target/debug/bina").resolve()
fingerprint=hashlib.sha256(exe.read_bytes()).hexdigest()
with tempfile.TemporaryDirectory() as d:
    for n,p in [(1000,10),(1000,100)]:
        for indexed in [False,True]:
            f=Path(d)/f"{n}-{p}-{indexed}"; f.mkdir()
            src=(root/"mall-session.bapp").read_text().splitlines()
            src=[x for x in src if not x.startswith(("object StockUnit ","objects Product ","op ","collection stock "))]
            at=next(i for i,x in enumerate(src) if x.startswith("objects RequestIdentity "))
            products=[f"p{i}" for i in range(p)];src.insert(at,"objects Product "+" ".join(products))
            at=next(i for i,x in enumerate(src) if x.startswith("collection orders "))
            names=[f"s{i}" for i in range(n)]
            src[at:at]=[f"object S {name} stock-product={products[i%p]} stock-status=available" for i,name in enumerate(names)]
            for i in range(p):src += [f"collection s{i}c S "+" ".join(names[i::p])]
            # Only two products are active in the workload, all 1,000 units
            # are present. Other collections are still persistent graph facts.
            suffix="-session" if indexed else ""
            for i,product in enumerate(products[:2]):
                src += [f"op stock-{product} reference-mall-stock{suffix}.bina Product available s{i}c:r,orders:r - 0 stock",
                        f"op reserve-{product} reference-mall-reserve{suffix}.bina Product,RequestIdentity available,reserved,open s{i}c:w,orders:r orders 1 result=0:sold-out,1:created,2:already-created,3:request-conflict"]
            text="\n".join(src).replace("StockUnit","S")+"\n"
            app=f/"mall.bapp";app.write_text(text)
            for file in root.glob("reference-mall-*.bina"):shutil.copy(file,f/file.name)
            label=f"{n} units/{p} products, {'resident' if indexed else 'scan'} ({app.stat().st_size} bytes)"
            print(label,flush=True)
            with subprocess.Popen([exe,"app-session",app,f/"store"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,bufsize=1) as child:
                def run(cmd,expected):
                    start=time.perf_counter()
                    child.stdin.write(cmd+"\n");child.stdin.flush()
                    out=child.stdout.readline().strip()
                    ms=(time.perf_counter()-start)*1000
                    assert out==expected,(cmd,out,child.stderr.read() if not out else "")
                    return ms
                count=n//p
                expected=lambda x:'{"stock":'+str(x)+'}'
                try:
                    init=run("init",'{"result":"initialized"}')
                    first=run("stock-p0 p0",expected(count))
                    warm=statistics.median(run("stock-p0 p0",expected(count)) for _ in range(5))
                    update=run("reserve-p0 p0 req-a",'{"result":"created"}')
                    after=statistics.median(run("stock-p0 p0",expected(count-1)) for _ in range(5))
                    update2=run("reserve-p0 p0 req-b",'{"result":"created"}')
                    other=run("stock-p1 p1",expected(count))
                    other_warm=statistics.median(run("stock-p1 p1",expected(count)) for _ in range(5))
                    back=run("stock-p0 p0",expected(count-2))
                    child.stdin.write("quit\n");child.stdin.flush();assert child.wait()==0,child.stderr.read()
                    print("init/first/warm/update/after/update_warm/other/other_warm/back ms",
                          *(round(v,3) for v in (init,first,warm,update,after,update2,other,other_warm,back)),flush=True)
                except AssertionError as e:print("BLOCKED",e,flush=True)
assert fingerprint==hashlib.sha256(exe.read_bytes()).hexdigest()
print("fixed_host_sha256",fingerprint)
