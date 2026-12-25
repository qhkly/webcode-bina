//! Explicit opt-in AOT shadow verification. It never supplies application
//! results, never receives a graph handle or mutable cache, and cannot commit.
//! A child replays only already-authorized integer cache.read observations.
use super::ir::{Executable,Expr,Op,Ty,Val};
use binary_core::NodeId;
use std::{collections::BTreeMap,fs,io::Read,path::PathBuf,process::{Command,Stdio},sync::{Arc,atomic::{AtomicUsize,Ordering}},time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
type R<T>=Result<T,String>;
const MAX_TRACE:usize=4096;
pub(super) struct NativeShadow {
    target:NodeId,
    unit:Executable,
    active:Option<Trace>,
    latest:Option<Trace>,
    attempted:bool,
    remaining:Arc<AtomicUsize>,
}
struct Trace {args:Vec<i64>,reads:Vec<(i64,i64)>,result:Option<i64>,valid:bool}
fn eligible(e:&Expr,read:NodeId,uses:&mut bool)->bool{
    match e {
        Expr::Located(_,x)=>eligible(x,read,uses),
        Expr::Lit(Val::Int(_)|Val::Bool(_))=>true,
        Expr::Ref(_,Ty::Int|Ty::Bool)=>true,
        Expr::Call(id,Ty::Int,args) if *id==read&&args.len()==1=>{*uses=true;eligible(&args[0],read,uses)},
        Expr::Let(_,a,b)=>eligible(a,read,uses)&&eligible(b,read,uses),
        Expr::While(_,a,b,c)|Expr::If(a,b,c)=>eligible(a,read,uses)&&eligible(b,read,uses)&&eligible(c,read,uses),
        Expr::Bin(op,a,b) if matches!(op,Op::Add|Op::Sub|Op::Mul|Op::Div|Op::Rem|Op::Eq|Op::Ne|Op::Lt|Op::Le|Op::Gt|Op::Ge|Op::And|Op::Or|Op::BitAnd|Op::BitOr|Op::BitXor|Op::Shl|Op::Shr)=>eligible(a,read,uses)&&eligible(b,read,uses),
        _=>false,
    }
}
impl NativeShadow {
    pub(super) fn from_executable(p:&Executable,remaining:Arc<AtomicUsize>)->Option<Self>{
        let (&read,import)=p.imports.iter().find(|(_,i)|i.alias=="cache"&&i.name=="read"&&i.parameters==[Ty::Int]&&i.returns==Ty::Int)?;
        let (&target,f)=p.functions.iter().find(|(_,f)|{
            let mut uses=false;
            !f.params.is_empty()&&f.params.len()<=8&&f.params.iter().all(|(_,t)|*t==Ty::Int)&&f.body.ty()==Ty::Int&&eligible(&f.body,read,&mut uses)&&uses
        })?;
        let unit=Executable{main:Expr::Lit(Val::Int(0)),functions:BTreeMap::from([(target,f.clone())]),exports:BTreeMap::from([("shadow".into(),target)]),imports:BTreeMap::from([(read,import.clone())])};
        Some(Self{target,unit,active:None,latest:None,attempted:false,remaining})
    }
    pub(super) fn pending(&self)->bool{!self.attempted}
    pub(super) fn enter(&mut self,id:NodeId,args:impl Iterator<Item=Val>){
        if self.attempted||id!=self.target{return;}
        let args:Option<Vec<_>>=args.map(|v|if let Val::Int(n)=v{Some(n)}else{None}).collect();
        self.active=args.map(|args|Trace{args,reads:vec![],result:None,valid:true});
    }
    pub(super) fn read(&mut self,args:&[Val],value:&Val){
        if let Some(trace)=&mut self.active {
            if let ([Val::Int(i)],Val::Int(v))=(args,value){
                if trace.reads.len()<MAX_TRACE{trace.reads.push((*i,*v));}else{trace.valid=false;}
            }else{trace.valid=false;}
        }
    }
    pub(super) fn leave(&mut self,id:NodeId,result:&R<Val>){
        if id!=self.target{return;}
        if let Some(mut trace)=self.active.take(){
            if let Ok(Val::Int(n))=result {trace.result=Some(*n);if trace.valid&&!trace.reads.is_empty(){self.latest=Some(trace);}}
        }
    }
    pub(super) fn finish(&mut self,success:bool){
        self.active=None;
        if !success{self.latest=None;return;}
        let Some(trace)=self.latest.take()else{return;};
        self.attempted=true;
        if self.remaining.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|n|n.checked_sub(1)).is_err(){
            eprintln!("BINA_NATIVE_SHADOW fallback reason=session-budget");return;
        }
        match run(&self.unit,&trace){
            Ok((build,elapsed))=>eprintln!("BINA_NATIVE_SHADOW matched reads={} compile_ms={:.3} child_ms={:.3}",trace.reads.len(),build,elapsed),
            Err(reason)=>eprintln!("BINA_NATIVE_SHADOW fallback reason={reason}"),
        }
    }
}
struct Temp(PathBuf);
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn bounded(mut command:Command,ms:u64)->R<()> {
    let mut child=command.spawn().map_err(|_|"spawn")?;
    let start=Instant::now();
    loop{
        match child.try_wait(){
            Ok(Some(status))=>return if status.success(){Ok(())}else{Err("child-failed".into())},
            Ok(None) if start.elapsed()<Duration::from_millis(ms)=>std::thread::sleep(Duration::from_millis(2)),
            _=>{let _=child.kill();let _=child.wait();return Err("child-timeout".into());}
        }
    }
}
const CHILD:&str=r#"
use std::io::Read;
struct Trace{rows:Vec<(i64,i64)>,at:usize}
unsafe extern "C" fn read(ctx:*const Binding,depth:usize,fuel:*mut usize,slots:*const i64,len:usize)->i64{
    assert!(depth<=32 && len==1 && !ctx.is_null() && !fuel.is_null());
    let fuel=unsafe{&mut *fuel};assert!(*fuel>0);*fuel-=1;
    let trace=unsafe{&mut *ctx.cast_mut().cast::<Trace>()};
    let (expected,value)=trace.rows[trace.at];
    assert_eq!(unsafe{*slots},expected);
    trace.at+=1;value
}
fn main(){
    let mut input=String::new();std::io::stdin().take(262145).read_to_string(&mut input).unwrap();
    assert!(input.len()<=262144);let mut it=input.split_whitespace().map(|s|s.parse::<i64>().unwrap());
    let n=usize::try_from(it.next().unwrap()).unwrap();assert!(n<=8);
    let args:Vec<_>=it.by_ref().take(n).collect();assert_eq!(args.len(),n);
    let count=usize::try_from(it.next().unwrap()).unwrap();assert!(count<=4096);
    let mut rows=Vec::new();for _ in 0..count{rows.push((it.next().unwrap(),it.next().unwrap()));}assert!(it.next().is_none());
    let mut trace=Trace{rows,at:0};let binding=[Binding{call:read,context:(&mut trace as *mut Trace).cast::<Binding>()}];
    let mut fuel=4096usize;
    let result=unsafe{bina2_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa_0(binding.as_ptr(),1,&mut fuel,args.as_ptr(),args.len())};
    assert_eq!(trace.at,count);println!("{result} {count}");
}
"#;
fn run(unit:&Executable,trace:&Trace)->R<(f64,f64)>{
    let expected=trace.result.ok_or("missing-result")?;
    let source=unit.emit_native_unit(&"a".repeat(64)).map_err(|_|"emit")?;
    let temp=std::env::temp_dir().join(format!("bina-native-shadow-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"clock")?.as_nanos()));
    fs::create_dir(&temp).map_err(|_|"mkdir")?;let temp=Temp(temp);
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(&temp.0,fs::Permissions::from_mode(0o700)).map_err(|_|"permissions")?;}
    let src=temp.0.join("shadow.rs");let exe=temp.0.join(if cfg!(windows){"shadow.exe"}else{"shadow"});
    fs::write(&src,format!("{source}\n{CHILD}")).map_err(|_|"write-source")?;
    let start=Instant::now();
    let mut compile=Command::new("rustc");compile.args(["--edition=2021","-C","opt-level=3","-C","overflow-checks=yes","-C","panic=abort"]).arg(&src).arg("-o").arg(&exe).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    bounded(compile,5000)?;let build=start.elapsed().as_secs_f64()*1000.;
    let input=temp.0.join("input");let output=temp.0.join("output");
    let mut frame=format!("{}",trace.args.len());for arg in &trace.args{frame.push_str(&format!(" {arg}"));}
    frame.push_str(&format!(" {}",trace.reads.len()));for (i,v) in &trace.reads{frame.push_str(&format!(" {i} {v}"));}
    if frame.len()>262144{return Err("trace-budget".into());}
    fs::write(&input,frame).map_err(|_|"write-input")?;
    let mut child=Command::new(&exe);child.stdin(fs::File::open(&input).map_err(|_|"open-input")?).stdout(fs::File::create(&output).map_err(|_|"open-output")?).stderr(Stdio::null());
    let start=Instant::now();bounded(child,1000)?;let elapsed=start.elapsed().as_secs_f64()*1000.;
    let mut out=String::new();fs::File::open(&output).map_err(|_|"read-output")?.take(128).read_to_string(&mut out).map_err(|_|"read-output")?;
    if out.trim()!=format!("{expected} {}",trace.reads.len()){return Err("result-mismatch".into());}
    Ok((build,elapsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn select(source:&str)->Option<NativeShadow>{
        let p=super::super::check_source(source).unwrap();
        NativeShadow::from_executable(&p.0,Arc::new(AtomicUsize::new(2)))
    }
    #[test]
    fn shadow_eligibility_rejects_writes_reference_bytes_and_unapproved_calls(){
        assert!(select("import cache.read(i:Int)->Int;fn hot(i:Int)->Int{cache.read(i)+1}fn main()->Int{hot(0)}").is_some());
        assert!(select("import cache.read(i:Int)->Int;import cache.write(i:Int,v:Int)->Bool;fn hot(i:Int)->Int{let ok:Bool=cache.write(i,1);cache.read(i)}fn main()->Int{hot(0)}").is_none());
        assert!(select("import cache.read(i:Int)->Int;import refs.input(i:Int)->Ref;fn hot(i:Int)->Int{let r:Ref=refs.input(i);cache.read(i)}fn main()->Int{hot(0)}").is_none());
        assert!(select(r#"import cache.read(i:Int)->Int;fn hot(i:Int)->Int{let x:Bytes="secret";cache.read(i)}fn main()->Int{hot(0)}"#).is_none());
        assert!(select("import cache.read(i:Int)->Int;fn helper(i:Int)->Int{i+1}fn hot(i:Int)->Int{cache.read(helper(i))}fn main()->Int{hot(0)}").is_none());
    }
}
