"""Real persistent mall single/batch/total/max queries; native-hot is opt-in."""
from pathlib import Path
import tempfile, subprocess, shutil, time, sys, statistics, hashlib
examples=Path(__file__).resolve().parent.parent/"examples/order-system"
exe=Path(sys.argv[1] if len(sys.argv)>1 and not sys.argv[1].startswith("--") else "target/debug/bina").resolve()
total_only="--total" in sys.argv
max_only="--max" in sys.argv
sha=hashlib.sha256(exe.read_bytes()).hexdigest()
# Same Bina cache layout, a genuinely larger, read-only batch computation.
BATCH=r'''
fn batch_count(k0:Int,k1:Int,k2:Int,k3:Int,k4:Int,k5:Int,cap:Int)->Int {
    let end:Int=while (s:Int=0; s%7<6) {
        next: let i:Int=s%7;
        let key:Int=if i==0 {k0}else{if i==1 {k1}else{if i==2{k2}else{if i==3{k3}else{if i==4{k4}else{k5}}}}};
        let bucket:Int=while (j:Int=key%cap; cache.read(1+3*j)!=0 && cache.read(1+3*j)!=key) {next:(j+1)%cap};
        let count:Int=cache.read(1+3*bucket+2);
        s+7*count+1
    };
    end/7
}
fn main()->Int {
    let cap:Int=ensure_index();
    batch_count(cache.token(refs.input(1)),cache.token(refs.input(2)),cache.token(refs.input(3)),cache.token(refs.input(4)),cache.token(refs.input(5)),cache.token(refs.input(6)),cap)
}
'''
PROJECTION=r'''
import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.ordinal(r:Ref)->Int;
import refs.rows(field:Ref)->Int;
import refs.snapshot(field:Ref,start:Int,capacity:Int)->Int;
import scratch.alloc(n:Int)->Bool;
import scratch.read(i:Int)->Int;
fn main()->Int {
    let field:Ref=refs.named("stock-product");
    let n:Int=refs.rows(field);
    let ok:Bool=scratch.alloc(2*n);
    let copied:Int=refs.snapshot(field,0,n);
    let same:Bool=assert(copied==n,"projection count changed");
    let k0:Int=refs.ordinal(refs.input(1));let k1:Int=refs.ordinal(refs.input(2));let k2:Int=refs.ordinal(refs.input(3));
    let k3:Int=refs.ordinal(refs.input(4));let k4:Int=refs.ordinal(refs.input(5));let k5:Int=refs.ordinal(refs.input(6));
    let available:Ref=refs.named("available");
    let base:Int=n+1;
    let end:Int=while (s:Int=0;s%base<n) {
        next:let i:Int=s%base;
        let k:Int=scratch.read(2*i+1);
        if k==k0||k==k1||k==k2||k==k3||k==k4||k==k5{
            if refs.get(refs.input(scratch.read(2*i)),"stock-status")==available{s+base+1}else{s+1}
        }else{s+1}
    };end/base
}
'''
TOTAL=r"""
fn total_count(cap:Int)->Int {
    let base:Int=cap+1;
    let end:Int=while(s:Int=0;s%base<cap) {
        next: let i:Int=s%base;
        let count:Int=cache.read(1+3*i+2);
        s+count*base+1
    };end/base
}
fn main()->Int{total_count(ensure_index())}
"""
TOTAL_SCAN=r"""
import refs.named(name:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
fn main()->Int {refs.count(refs.named("stock-status"),refs.named("available"))}
"""
MAXIMUM=r"""
fn max_count(cap:Int)->Int {
    let base:Int=cap+1;
    let end:Int=while(s:Int=0;s%base<cap) {
        next:let i:Int=s%base;
        let old:Int=s/base;
        let count:Int=cache.read(1+3*i+2);
        if count>old {count*base+i+1}else{s+1}
    };end/base
}
fn main()->Int {max_count(ensure_index())}
"""
MAX_SCAN=r"""
import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.rows(field:Ref)->Int;
import refs.snapshot(field:Ref,start:Int,capacity:Int)->Int;
import scratch.alloc(n:Int)->Bool;
import scratch.read(i:Int)->Int;
import scratch.write(i:Int,value:Int)->Bool;
fn main()->Int{
    let field:Ref=refs.named("stock-product");
    let n:Int=refs.rows(field);let cap:Int=2*n+1;let start:Int=2*n;let last:Int=start+2*cap;
    let ok:Bool=scratch.alloc(last+1);
    let copied:Int=refs.snapshot(field,0,n);let same:Bool=assert(copied==n,"projection count changed");
    let available:Ref=refs.named("available");
    let end:Int=while(i:Int=0;i<n){
        next:if refs.get(refs.input(scratch.read(2*i)),"stock-status")==available{
            let key:Int=scratch.read(2*i+1);
            let bucket:Int=while(j:Int=key%cap;scratch.read(start+2*j)!=0&&scratch.read(start+2*j)!=key){next:(j+1)%cap};
            let at:Int=start+2*bucket;
            let count:Int=scratch.read(at+1)+1;
            let k:Bool=scratch.write(at,key);let v:Bool=scratch.write(at+1,count);
            let old:Int=scratch.read(last);let maximum:Bool=if count>old{scratch.write(last,count)}else{true};
            i+1
        }else{i+1}
    };scratch.read(last)
}
"""
def fixture(root,n,p,mode):
    for file in examples.glob("reference-mall-*.bina"):shutil.copy(file,root/file.name)
    src=(examples/"mall-session.bapp").read_text().splitlines()
    src=[x for x in src if not x.startswith("object StockUnit ") and not x.startswith("objects Product ")]
    at=next(i for i,x in enumerate(src) if x.startswith("objects RequestIdentity "))
    products=[f"p{i}" for i in range(p)];src.insert(at,"objects Product "+" ".join(products))
    at=next(i for i,x in enumerate(src) if x.startswith("collection stock "))
    names=[f"s{i}" for i in range(n)]
    src[at:at+1]=[f"collection {'stock' if g==0 else 's'+str(g)+'c'} StockUnit "+" ".join(names[i] for i in range(n) if (i%p)//10==g) for g in range(p//10)]
    src[at:at]=[f"object StockUnit {name} stock-product={products[0 if max_only and i==1 else i%p]} stock-status=available" for i,name in enumerate(names)]
    text="\n".join(src)+"\n"
    if n==1000:text=text.replace("StockUnit","S")
    if mode=="scan":
        text=text.replace("reference-mall-stock-session.bina","reference-mall-stock.bina").replace("reference-mall-reserve-session.bina","reference-mall-reserve.bina")
        batch=PROJECTION
    else:
        batch=(examples/"reference-mall-stock-session.bina").read_text().rsplit("fn main()->Int",1)[0]+BATCH
    (root/"batch.bina").write_text(batch)
    total=TOTAL_SCAN if mode=="scan" else (examples/"reference-mall-stock-session.bina").read_text().rsplit("fn main()->Int",1)[0]+TOTAL
    (root/"total.bina").write_text(total)
    maximum=MAX_SCAN if mode=="scan" else (examples/"reference-mall-stock-session.bina").read_text().rsplit("fn main()->Int",1)[0]+MAXIMUM
    (root/"max.bina").write_text(maximum)
    text+="op maxstock max.bina - available stock:r,orders:r - 0 stock\n"
    text+="op total total.bina - available stock:r,orders:r - 0 stock\n"
    text+="op batch batch.bina Product,Product,Product,Product,Product,Product available stock:r,orders:r - 0 stock\n"
    app=root/"mall.bapp";app.write_text(text);assert app.stat().st_size<=65536
    return app
def run_case(n,p,mode,roundno):
    with tempfile.TemporaryDirectory() as d:
        root=Path(d);app=fixture(root,n,p,mode)
        args=[str(exe),"app-session",str(app),str(root/"store")]+(["--native-hot"] if mode=="hot" else [])
        with subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,bufsize=1) as child:
            def run(c,v):
                begin=time.perf_counter();child.stdin.write(c+"\n");child.stdin.flush()
                out=child.stdout.readline().strip();elapsed=(time.perf_counter()-begin)*1000
                if out!=v:raise ValueError((c,out,child.stderr.read() if not out else ""))
                return elapsed
            try:
                run("init",'{"result":"initialized"}')
                stock=lambda x:'{"stock":'+str(x)+'}'
                per=n//p;single_count=per+int(max_only);b="maxstock" if max_only else ("total" if total_only else "batch p0 p1 p2 p3 p4 p5")
                total=per+1 if max_only else (10*per if total_only else 6*per)
                cold=run("stock p0",stock(single_count));second=run("stock p0",stock(single_count))
                single=statistics.median(run("stock p0",stock(single_count)) for _ in range(50))
                bfirst=run(b,stock(total));bsecond=run(b,stock(total))
                batch=statistics.median(run(b,stock(total)) for _ in range(50))
                update=run("reserve p0 req-a",'{"result":"created"}')
                post=run(b,stock(total-1))
                after=statistics.median(run(b,stock(total-1)) for _ in range(50))
                child.stdin.write("quit\n");child.stdin.flush();assert child.wait()==0
                print(n,p,mode,roundno,"cold/second/single/bfirst/bsecond/batch/update/post/after",*(round(x,5) for x in (cold,second,single,bfirst,bsecond,batch,update,post,after)),flush=True)
                print(child.stderr.read().strip(),flush=True)
            except ValueError as e:
                print(n,p,mode,roundno,"BLOCKED",e,flush=True);child.kill();child.wait()
for n,p in [(100,10),(1000,100)]:
 for roundno in range(3):
    modes=["scan","resident","hot"]
    for offset in range(3):run_case(n,p,modes[(roundno+offset)%3],roundno)
assert hashlib.sha256(exe.read_bytes()).hexdigest()==sha
print("fixed_host_sha256",sha)
