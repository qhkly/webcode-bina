//! Benchmark-only trusted host retains one invocation-owned collection between
//! phases; no public import, language feature or product behavior is added.
use super::*;
use std::time::{Duration, Instant};

#[derive(Default)]
struct BenchHost { arena: Arena, handle: Option<Val>, offset:i64, version:i64 }
impl HostImports for BenchHost {
    fn supports(&self, i: &Import) -> bool {
        self.arena.supports(i) || (i.alias == "bench" && match i.name.as_str() {
            "save" => i.parameters == vec![Ty::Ref] && i.returns == Ty::Bool,
            "handle" => i.parameters.is_empty() && i.returns == Ty::Ref,
            "offset" | "version" => i.parameters.is_empty() && i.returns == Ty::Int,
            _ => false,
        })
    }
    fn invoke(&mut self, i: &Import, args: &[Val]) -> R<Val> {
        if i.alias != "bench" { return self.arena.invoke(i,args); }
        match (i.name.as_str(),args) {
            ("save",[value @ Val::Ref(_)]) if self.handle.is_none() => {
                self.handle=Some(value.clone()); Ok(Val::Bool(true))
            }
            ("handle",[]) => self.handle.clone().ok_or("benchmark handle not initialized".into()),
            ("offset",[]) => Ok(Val::Int(self.offset)),
            ("version",[]) => Ok(Val::Int(self.version)),
            _ => Err("invalid benchmark-only operation".into()),
        }
    }
}
const COMMON:&str=r#"
import array.new(n:Int,v:Int)->Ref;
import array.get(m:Ref,i:Int)->Int;
import array.set(m:Ref,i:Int,v:Int)->Bool;
import bench.save(m:Ref)->Bool;
import bench.handle()->Ref;
import bench.offset()->Int;
import bench.version()->Int;
fn key(i:Int)->Int { ((i*104729+12345)%1000003)+1 }
"#;
const RUST_MAP:&str=r#"
import hashmap.new()->Ref;
import hashmap.get(m:Ref,k:Int)->Int;
import hashmap.set(m:Ref,k:Int,v:Int)->Bool;
fn new(n:Int)->Ref { hashmap.new() }
fn put(m:Ref,k:Int,v:Int,n:Int)->Bool { hashmap.set(m,k,v) }
fn get(m:Ref,k:Int,n:Int)->Int { hashmap.get(m,k) }
"#;
const BINA_MAP:&str=r#"
fn new(n:Int)->Ref { array.new(2*(2*n+1),0) }
fn probe(m:Ref,k:Int,n:Int)->Int {
    let cap:Int=2*n+1;
    let start:Int=k%cap;
    let offset:Int=while (i:Int=0; i<cap) {
        next: let at:Int=2*((start+i)%cap);
        let old:Int=array.get(m,at);
        if old==0 {2*cap+i} else {if old==k {2*cap+i} else {i+1}}
    };
    let valid:Bool=assert(offset>=2*cap,"probe exhaustion");
    2*((start+offset-2*cap)%cap)
}
fn put(m:Ref,k:Int,v:Int,n:Int)->Bool {
    let at:Int=probe(m,k,n);
    let a:Bool=if array.get(m,at)==0 {array.set(m,at,k)} else {true};
    array.set(m,at+1,v)
}
fn get(m:Ref,k:Int,n:Int)->Int {
    let at:Int=probe(m,k,n);
    let valid:Bool=assert(array.get(m,at)==k,"missing key");
    array.get(m,at+1)
}
"#;
struct Phases { alloc:Program, build:Program, lookup:Program, update:Program }
const CHUNK:usize=50;
fn programs(n:usize,variant:&str)->Phases {
    let body=match variant {"rust"=>RUST_MAP.to_owned(),"bina"=>BINA_MAP.to_owned(),"mixed"=>BINA_MAP.replace("k%cap","((k*2654435761)%2147483647)%cap"),_=>unreachable!()};
    let pre=format!("{}\n{}",COMMON,body);
    let checked=|src:String|compiler::check_source(&format!("{pre}\n{src}")).unwrap();
    let limit=CHUNK.min(n);
    let base=limit+1;
    Phases {
        alloc:checked(format!("fn main()->Int {{let m:Ref=new({n});let saved:Bool=bench.save(m);0}}")),
        build:checked(format!("fn main()->Int {{let m:Ref=bench.handle();let off:Int=bench.offset();while(i:Int=0;i<{limit}){{next:let ok:Bool=put(m,key(off+i),off+i+1,{n});i+1}}}}")),
        lookup:checked(format!("fn main()->Int {{let m:Ref=bench.handle();let off:Int=bench.offset();let version:Int=bench.version();let end:Int=while(s:Int=0;s%{base}<{limit}){{next:let i:Int=s%{base};let v:Int=get(m,key({n}-1-off-i),{n});let valid:Bool=assert(v=={n}-off-i+version,\"incorrect key value\");s+v*{base}+1}};end/{base}}}")),
        update:checked(format!("fn main()->Int {{let m:Ref=bench.handle();let off:Int=bench.offset();while(i:Int=0;i<{limit}){{next:let ok:Bool=put(m,key(off+i),off+i+2,{n});i+1}}}}")),
    }
}
fn run(p:&Program,host:&mut BenchHost,expected:i64)->R<Duration> {
    let begin=Instant::now();
    let observed=p.run_with_host(host)?;
    let time=begin.elapsed();
    if observed!=Val::Int(expected) {return Err(format!("expected {expected}, got {observed:?}"));}
    Ok(time)
}
fn one(p:&Phases,n:usize)->R<[f64;4]> {
    let mut host=BenchHost::default(); let limit=CHUNK.min(n);
    assert_eq!(n%limit,0);
    let mut build=run(&p.alloc,&mut host,0)?;
    for off in (0..n).step_by(limit) {host.offset=off as i64;build+=run(&p.build,&mut host,limit as i64)?;}
    let lookup=|host:&mut BenchHost,version:i64|->R<Duration>{
        let mut elapsed=Duration::ZERO;
        host.version=version;
        for off in (0..n).step_by(limit) {
            host.offset=off as i64;
            let expected=(0..limit).map(|i|(n-off-i) as i64+version).sum();
            elapsed+=run(&p.lookup,host,expected)?;
        }
        Ok(elapsed)
    };
    let read=lookup(&mut host,0)?;
    let mut update=Duration::ZERO;
    for off in (0..n).step_by(limit) {host.offset=off as i64;update+=run(&p.update,&mut host,limit as i64)?;}
    let after=lookup(&mut host,1)?;
    Ok([build,read,update,after].map(|x|x.as_secs_f64()*1000.0))
}
#[test]
#[ignore="explicit performance experiment; not part of default regression"]
fn compare_bina_defined_hash_and_rust_native_hashmap() {
    for n in [10,100,300,500,1000,10000] {
        let variants=[("rust",programs(n,"rust")),("bina",programs(n,"bina")),("mixed",programs(n,"mixed"))];
        for round in 0..7 {
            for offset in 0..3 {
                let (variant,p)=&variants[(round+offset)%3];
                match one(p,n) {
                    Ok(t)=>println!("HASH_BENCH {n} {variant} {round} {:.6} {:.6} {:.6} {:.6}",t[0],t[1],t[2],t[3]),
                    Err(e)=>panic!("HASH_BLOCKED {n} {variant} {round} {e}"),
                }
            }
        }
    }
}
