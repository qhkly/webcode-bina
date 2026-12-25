"""Probe real declaration/authorization limits without raising any budget."""
from pathlib import Path
import tempfile, subprocess, shutil, time, sys
root=Path(__file__).resolve().parent.parent/"examples/order-system"
exe=Path(sys.argv[1] if len(sys.argv)>1 else "target/debug/bina").resolve()
with tempfile.TemporaryDirectory() as d:
    for n,p in [(100,1),(100,10),(1000,1),(1000,10),(1000,100),(10000,100)]:
        f=Path(d)/f"{n}-{p}"; f.mkdir()
        src=(root/"mall-session.bapp").read_text().splitlines()
        src=[x for x in src if not x.startswith("object StockUnit ") and not x.startswith("objects Product ")]
        at=next(i for i,x in enumerate(src) if x.startswith("objects RequestIdentity "))
        products=[f"p{i}" for i in range(p)]
        src.insert(at,"objects Product "+" ".join(products))
        at=next(i for i,x in enumerate(src) if x.startswith("collection stock "))
        names=[f"s{i}" for i in range(n)]
        src[at]="collection stock StockUnit "+" ".join(names)
        src[at:at]=[f"object StockUnit {name} stock-product={products[i%p]} stock-status=available" for i,name in enumerate(names)]
        app=f/"mall.bapp"; text="\n".join(src)+"\n"
        if n==1000: text=text.replace("StockUnit","S") # same schema, shorter nominal name
        app.write_text(text)
        for file in root.glob("reference-mall-*.bina"): shutil.copy(file,f/file.name)
        start=time.perf_counter()
        r=subprocess.run([exe,"app-session",app,f/"store"],input="init\nstock p0\nstock p0\nquit\n",capture_output=True,text=True)
        print(n,p,"bytes",app.stat().st_size,"ms",round(1000*(time.perf_counter()-start),2),"exit",r.returncode,
              "output",r.stdout.strip().replace("\n",";"),"err",r.stderr.strip()[:150],flush=True)
