use super::*;
use std::{fs,process::Command,time::{Duration,Instant,SystemTime,UNIX_EPOCH},path::PathBuf};
#[path="native_hash_primitives.rs"]
mod primitive;
const COMMON:&str=r#"
import array.new(n:Int,v:Int)->Int;
import array.get(m:Int,i:Int)->Int;
import array.set(m:Int,i:Int,v:Int)->Bool;
import bench.check(ok:Bool)->Bool;
fn guard(ok:Bool)->Bool {if ok {true}else{bench.check(ok)}}
fn key(i:Int)->Int { ((i*104729+12345)%1000003)+1 }
pub fn allocate(n:Int)->Int {new(n)}
pub fn build(m:Int,n:Int,off:Int,count:Int)->Int {
    while(i:Int=0;i<count){next:let ok:Bool=put(m,key(off+i),off+i+1,n);i+1}
}
pub fn lookup(m:Int,n:Int,off:Int,count:Int,version:Int)->Int {
    let base:Int=count+1;
    let end:Int=while(s:Int=0;s%base<count){
        next:let i:Int=s%base;
        let v:Int=get(m,key(n-1-off-i),n);
        let valid:Bool=guard(v==n-off-i+version);
        s+v*base+1
    };end/base
}
pub fn update(m:Int,n:Int,off:Int,count:Int)->Int {
    while(i:Int=0;i<count){next:let ok:Bool=put(m,key(off+i),off+i+2,n);i+1}
}
fn main()->Int {0}
"#;
fn adapt(variant:&str)->String {
    let body=match variant {
        "rust"=>super::hash_bench::RUST_MAP.to_owned(),
        "reserved"|"reserved_wide"=>super::hash_bench::RUST_MAP
            .replace("import hashmap.new()->Ref;","import hashmap.with_capacity(n:Int)->Ref;")
            .replace("hashmap.new()",if variant=="reserved" {"hashmap.with_capacity(n)"} else {"hashmap.with_capacity(2*n+1)"}),
        "mixed"=>super::hash_bench::BINA_MAP.replace("k%cap","((k*2654435761)%2147483647)%cap"),
        "fast"=>super::hash_bench::LEAN_MAP.replace("probe_slow(m,k,cap,start,0)","let at:Int=2*start;let old:Int=array.get(m,at);if old==0 {0-at-1}else{if old==k {at}else{probe_slow(m,k,cap,start,1)}}"),
        _=>unreachable!(),
    };
    // ABI2 has Int/Bool only. A checked local integer ID replaces the Ref
    // token, and a test Boolean guard replaces the Bytes diagnostic assertion.
    let body=body.replace("Ref","Int").replace("assert(","guard(")
        .replace(",\"probe exhaustion\"","").replace(",\"missing key\"","");
    format!("{COMMON}\n{body}")
}
fn operation(i:&Import)->Option<usize> {
    primitive::OPS.iter().position(|(a,n,p,r)| i.alias==*a&&i.name==*n
        &&i.parameters.iter().copied().eq(p.iter().map(|x|if *x{Ty::Bool}else{Ty::Int}))
        &&i.returns==if *r{Ty::Bool}else{Ty::Int})
}
#[derive(Default)]
struct Interpreted(primitive::State);
impl HostImports for Interpreted {
    fn supports(&self,i:&Import)->bool{operation(i).is_some()}
    fn invoke(&mut self,i:&Import,args:&[Val])->R<Val>{
        let op=operation(i).ok_or("unapproved benchmark primitive")?;
        let slots=args.iter().map(|v|match v{Val::Int(n)=>*n,Val::Bool(v)=>i64::from(*v),_=>panic!("invalid benchmark slot")}).collect::<Vec<_>>();
        let result=self.0.invoke(op,&slots);
        Ok(if i.returns==Ty::Bool{Val::Bool(result!=0)}else{Val::Int(result)})
    }
}
fn elapsed(p:&Program,h:&mut Interpreted,name:&str,a:&[i64],expected:i64)->Duration {
    let args=a.iter().map(|x|Val::Int(*x)).collect::<Vec<_>>();
    let start=Instant::now();
    let result=p.call_export_with_host(name,&args,h).unwrap();
    let t=start.elapsed();
    assert_eq!(result,Val::Int(expected));
    t
}
fn interpreted_run(p:&Program,n:i64,variant:&str)->[f64;4] {
    let mut h=Interpreted::default();let m=if variant=="rust"||variant.starts_with("reserved"){2}else{1};
    let mut build=elapsed(p,&mut h,"allocate",&[n],m);
    let chunk=50.min(n);
    for off in (0..n).step_by(chunk as usize) {build+=elapsed(p,&mut h,"build",&[m,n,off,chunk],chunk);}
    let read=|h:&mut Interpreted,version| {
        let mut t=Duration::ZERO;
        for off in (0..n).step_by(chunk as usize) {let expected=(0..chunk).map(|i|n-off-i+version).sum();
            t+=elapsed(p,h,"lookup",&[m,n,off,chunk,version],expected);}
        t
    };
    let before=read(&mut h,0);let mut update=Duration::ZERO;
    for off in (0..n).step_by(chunk as usize) {update+=elapsed(p,&mut h,"update",&[m,n,off,chunk],chunk);}
    let after=read(&mut h,1);
    [build,before,update,after].map(|x|x.as_secs_f64()*1000.)
}
const GLUE:&str=r#"
use super::primitive::State;
use std::time::{Instant,Duration};
unsafe extern "C" fn callback<const OP:usize>(ctx:*const Binding,depth:usize,fuel:*mut usize,slots:*const i64,len:usize)->i64 {
    assert!(depth<=32 && !fuel.is_null() && !ctx.is_null());
    let fuel=unsafe{&mut *fuel};assert!(*fuel>0);*fuel-=1;
    let state=unsafe{&mut *ctx.cast_mut().cast::<State>()};
    assert_eq!(len,super::primitive::OPS[OP].2.len());
    let args=unsafe{std::slice::from_raw_parts(slots,len)};
    state.invoke(OP,args)
}
type Entry=unsafe extern "C" fn(*const Binding,usize,*mut usize,*const i64,usize)->i64;
fn call(f:Entry,b:&[Binding],a:&[i64],expected:i64)->Duration {
    let mut fuel=4096usize;
    let start=Instant::now();
    let out=unsafe{f(b.as_ptr(),1,&mut fuel,a.as_ptr(),a.len())};
    let elapsed=start.elapsed();assert_eq!(out,expected);elapsed
}
fn run_with(n:i64,m:i64,b:&[Binding],f:[Entry;4])->[f64;4] {
    let chunk=50.min(n);
    let mut build=call(f[0],b,&[n],m);
    for off in (0..n).step_by(chunk as usize){build+=call(f[1],b,&[m,n,off,chunk],chunk);}
    let read=|version| {let mut t=Duration::ZERO;for off in (0..n).step_by(chunk as usize) {
        let expected=(0..chunk).map(|i|n-off-i+version).sum();
        t+=call(f[2],b,&[m,n,off,chunk,version],expected);
    }t};
    let first=read(0);let mut update=Duration::ZERO;
    for off in (0..n).step_by(chunk as usize){update+=call(f[3],b,&[m,n,off,chunk],chunk);}
    let after=read(1);
    [build,first,update,after].map(|x|x.as_secs_f64()*1000.)
}
"#;
struct Temp(PathBuf);
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
#[test]
#[ignore="explicit isolated native benchmark; not a product host ABI"]
fn compare_native_compiled_bina_hash() {
    run_native_hash_benchmark(&["rust","mixed","fast"],&[10,100,300,500,1000,10000]);
}
#[test]
#[ignore="explicit native preallocated HashMap fairness control"]
fn compare_native_preallocated_hashmap() {
    run_native_hash_benchmark(&["rust","reserved","reserved_wide","fast"],&[1000,10000]);
}
fn run_native_hash_benchmark(variants:&[&str],sizes:&[i64]) {
    // Prove actual public path rejects the old hosted algorithm.
    let original=compiler::check_source("import array.new(n:Int,v:Int)->Ref; fn main()->Int{let a:Ref=array.new(1,0);0}").unwrap();
    assert!(original.emit_rust().contains("unresolved package imports"));
    assert!(original.emit_native_unit(&"a".repeat(64)).unwrap_err().contains("Int and Bool only"));
    let path=std::env::temp_dir().join(format!("bina-native-hash-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&path).unwrap();let temp=Temp(path);
    let mut programs=Vec::new();
    let mut generated=String::from("mod primitive {\n");
    generated.push_str(include_str!("native_hash_primitives.rs"));generated.push_str("\n}\n");
    for (idx,variant) in variants.iter().enumerate() {
        let source=adapt(variant);fs::write(temp.0.join(format!("{variant}.bina")),&source).unwrap();
        let start=Instant::now();let p=compiler::check_source(&source).unwrap();
        let check=start.elapsed();
        let ns=char::from(b'a'+idx as u8).to_string().repeat(64);
        let start=Instant::now();let code=p.emit_native_unit(&ns).unwrap();
        let emit=start.elapsed();
        println!("NATIVE_CHECK {variant} {:.4} {:.4}",check.as_secs_f64()*1000.,emit.as_secs_f64()*1000.);
        let imports=p.imports().iter().map(|i|format!("Binding{{call:callback::<{}>,context:ctx}}",operation(i).unwrap())).collect::<Vec<_>>().join(",");
        let ex=p.exports();
        let entries=["allocate","build","lookup","update"].iter().map(|name|format!("bina2_{ns}_{}",ex.iter().position(|x|x.name==*name).unwrap())).collect::<Vec<_>>().join(",");
        let handle=if *variant=="rust"||variant.starts_with("reserved"){2}else{1};
        generated.push_str(&format!("mod v{idx} {{\n{code}\n{GLUE}\n pub fn run(n:i64)->[f64;4] {{let mut state=State::default();let ctx=(&mut state as *mut State).cast::<Binding>();let b=[{imports}];let t=run_with(n,{handle},&b,[{entries}]);println!(\"NATIVE_CAPACITY {{}} {variant} {{}}\",n,state.layout_capacity());t}} }}\n"));
        programs.push(p);
    }
    let names=variants.iter().map(|x|format!("{x:?}")).collect::<Vec<_>>().join(",");
    let functions=(0..variants.len()).map(|i|format!("v{i}::run")).collect::<Vec<_>>().join(",");
    let count=variants.len();
    generated.push_str(&format!(r#"
fn main(){{let names=[{names}];let f:[fn(i64)->[f64;4];{count}]=[{functions}];
for n in {sizes:?}{{for round in 0..7{{for offset in 0..{count}{{let i=(round+offset)%{count};let t=f[i](n);println!("NATIVE_HASH {{n}} {{}} {{round}} {{:.6}} {{:.6}} {{:.6}} {{:.6}}",names[i],t[0],t[1],t[2],t[3]);}}}}}}}}
"#));
    let src=temp.0.join("generated.rs");fs::write(&src,&generated).unwrap();
    for &n in sizes {
        for round in 0..7 {
            for offset in 0..variants.len() {
                let i=(round+offset)%variants.len();let t=interpreted_run(&programs[i],n,variants[i]);
                println!("ADAPTED_IR {n} {} {round} {:.6} {:.6} {:.6} {:.6}",variants[i],t[0],t[1],t[2],t[3]);
            }
        }
    }
    for opt in ["0","3"]{
        let exe=temp.0.join(if cfg!(windows){format!("native-{opt}.exe")}else{format!("native-{opt}")});
        let start=Instant::now();let output=Command::new("rustc").arg("--edition=2021").arg("-C").arg(format!("opt-level={opt}")).args(["-C","overflow-checks=yes","-C","panic=abort"]).arg(&src).arg("-o").arg(&exe).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        println!("NATIVE_COMPILE {opt} {:.3} bytes={}",start.elapsed().as_secs_f64()*1000.,fs::metadata(&exe).unwrap().len());
        let output=Command::new(&exe).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        for line in String::from_utf8(output.stdout).unwrap().lines(){println!("OPT{opt} {line}");}
    }
}
