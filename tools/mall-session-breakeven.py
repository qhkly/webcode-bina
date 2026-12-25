"""Same-host paired measurements; report negative/noisy break-even honestly."""
from pathlib import Path
import tempfile, subprocess, shutil, time, sys, statistics, hashlib, json
root=Path(__file__).resolve().parent.parent/"examples/order-system"
exe=Path(sys.argv[1] if len(sys.argv)>1 and not sys.argv[1].startswith("--") else "target/debug/bina").resolve()
sha=hashlib.sha256(exe.read_bytes()).hexdigest()
projection="--projection" in sys.argv
print("baseline", "iterative authorized projection" if projection else "original recursive scan",flush=True)
def measure(n,p,indexed,roundno):
    with tempfile.TemporaryDirectory() as d:
        f=Path(d)
        src=(root/"mall-session.bapp").read_text().splitlines()
        src=[x for x in src if not x.startswith("object StockUnit ") and not x.startswith("objects Product ")]
        at=next(i for i,x in enumerate(src) if x.startswith("objects RequestIdentity "))
        products=[f"p{i}" for i in range(p)]
        src.insert(at,"objects Product "+" ".join(products))
        at=next(i for i,x in enumerate(src) if x.startswith("collection stock "))
        names=[f"s{i}" for i in range(n)]
        src[at]="collection stock StockUnit "+" ".join(names)
        src[at:at]=[f"object StockUnit {name} stock-product={products[i%p]} stock-status=available" for i,name in enumerate(names)]
        app=f/"mall.bapp"; declaration="\n".join(src)+"\n"
        if not indexed:
            suffix="-index.bina" if projection else ".bina"
            declaration=declaration.replace("reference-mall-stock-session.bina","reference-mall-stock"+suffix).replace("reference-mall-reserve-session.bina","reference-mall-reserve"+suffix)
        app.write_text(declaration)
        for file in root.glob("reference-mall-*.bina"): shutil.copy(file,f/file.name)
        with subprocess.Popen([exe,"app-session",app,f/"store"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,bufsize=1) as child:
            def run(cmd,expected):
                start=time.perf_counter();child.stdin.write(cmd+"\n");child.stdin.flush()
                out=child.stdout.readline().strip()
                elapsed=(time.perf_counter()-start)*1000
                if out!=expected: raise ValueError((cmd,out,child.stderr.read()[:300] if not out else ""))
                return elapsed
            count=(n+p-1)//p
            expected=lambda x:'{"stock":'+str(x)+'}'
            try:
                run("init",'{"result":"initialized"}')
                first=run("stock p0",expected(count))
                reads=[run("stock p0",expected(count)) for _ in range(40)]
                writes=[];post=[]
                for i,req in enumerate(["req-a","req-b","req-c","req-d"]):
                    writes.append(run("reserve p0 "+req,'{"result":"created"}'))
                    post.append(run("stock p0",expected(count-i-1)))
                    reads.extend(run("stock p0",expected(count-i-1)) for _ in range(15))
                child.stdin.write("quit\n");child.stdin.flush()
                assert child.wait()==0,child.stderr.read()
                return dict(n=n,p=p,indexed=indexed,round=roundno,first=first,reads=reads,first_write=writes[0],warm_writes=writes[1:],post=post)
            except ValueError as err:
                child.kill();child.wait()
                return dict(n=n,p=p,indexed=indexed,round=roundno,blocked=str(err))
def median(v):return statistics.median(v)
def dist(v):return [round(min(v),4),round(median(v),4),round(max(v),4)]
for n,p in ([(10,1),(20,1),(30,1),(32,1),(100,1),(100,10),(100,5),(120,4),(128,4)] if projection else [(10,1),(20,1),(30,1),(32,1),(100,10),(100,5),(120,4),(128,4)]):
    runs=[]
    for r in range(3):
        for indexed in ([False,True] if r%2==0 else [True,False]):
            result=measure(n,p,indexed,r);runs.append(result)
            print(json.dumps(result,separators=(",",":")),flush=True)
    if any("blocked" in x for x in runs): continue
    a={x["round"]:x for x in runs if not x["indexed"]};b={x["round"]:x for x in runs if x["indexed"]}
    cost=[b[r]["first"]-a[r]["first"] for r in a]
    wcost=[b[r]["first_write"]-a[r]["first_write"] for r in a]
    saving=[median(a[r]["reads"])-median(b[r]["reads"]) for r in a]
    wsaving=[median(a[r]["warm_writes"])-median(b[r]["warm_writes"]) for r in a]
    print("SUMMARY",n,p,"first_extra",dist(cost),"first_write_extra",dist(wcost),"warm_read_saving",dist(saving),"warm_write_saving",dist(wsaving),flush=True)
    for reads_per_write in (None,100,10,1):
        post_saving=[median(a[r]["post"][1:])-median(b[r]["post"][1:]) for r in range(3)]
        savings=[((reads_per_write-1)*saving[r]+wsaving[r]+post_saving[r])/reads_per_write if reads_per_write else saving[r] for r in range(3)]
        initial=[cost[r]+(wcost[r]+b[r]["post"][0]-a[r]["post"][0] if reads_per_write else 0) for r in range(3)]
        # At most approximate steady-state amortization; require consistent sign across independent pairs.
        threshold=round(max(0,median(initial))/median(savings),1) if min(savings)>0 else None
        print("BREAK_EVEN",n,p,reads_per_write,"steady_saving",dist(savings),"warm_reads",threshold,flush=True)
assert sha==hashlib.sha256(exe.read_bytes()).hexdigest()
print("fixed_host_sha256",sha,flush=True)
