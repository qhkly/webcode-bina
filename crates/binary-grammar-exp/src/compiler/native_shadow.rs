//! Explicit opt-in AOT diagnostics and checked read-only hot execution.
//! Shadow mode replays already-authorized integer reads and never supplies
//! application results. Hot mode uses actual compiled results only after
//! verification on a stable committed, scoped cache generation and arguments.
//! Neither child receives graph handles or mutable cache, nor can it commit.
use super::ir::{Executable,Expr,HostImports,Op,Ty,Val};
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
    hot:bool,
    worker:Option<Worker>,
    artifact:Option<Vec<u8>>,
    used:u64,
    verified:u64,
    since_check:u64,
}
struct Trace {args:Vec<i64>,reads:Vec<(i64,i64)>,result:Option<i64>,valid:bool,
    generation:Option<u64>,snapshot:Option<Vec<i64>>,fuel_before:usize,fuel_after:usize}
impl Drop for NativeShadow{fn drop(&mut self){
    if self.hot&&(self.used>0||self.verified>0){eprintln!("BINA_NATIVE_HOT summary used={} verified={}",self.used,self.verified);}
}}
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
fn expression_count(e:&Expr)->usize{
    1+match e{Expr::Located(_,a)=>expression_count(a),Expr::Call(_,_,a)=>a.iter().map(expression_count).sum(),
    Expr::Let(_,a,b)|Expr::Bin(_,a,b)=>expression_count(a)+expression_count(b),
    Expr::While(_,a,b,c)|Expr::If(a,b,c)=>expression_count(a)+expression_count(b)+expression_count(c),
    _=>0}
}
impl NativeShadow {
    pub(super) fn from_executable(p:&Executable,remaining:Arc<AtomicUsize>,hot:bool)->Option<Self>{
        let (&read,import)=p.imports.iter().find(|(_,i)|i.alias=="cache"&&i.name=="read"&&i.parameters==[Ty::Int]&&i.returns==Ty::Int)?;
        let (&target,f)=p.functions.iter().filter(|(_,f)|{
            let mut uses=false;
            !f.params.is_empty()&&f.params.len()<=8&&f.params.iter().all(|(_,t)|*t==Ty::Int)&&f.body.ty()==Ty::Int&&eligible(&f.body,read,&mut uses)&&uses
        }).max_by_key(|(_,f)|expression_count(&f.body))?;
        let unit=Executable{main:Expr::Lit(Val::Int(0)),functions:BTreeMap::from([(target,f.clone())]),exports:BTreeMap::from([("shadow".into(),target)]),imports:BTreeMap::from([(read,import.clone())])};
        Some(Self{target,unit,active:None,latest:None,attempted:false,remaining,hot,worker:None,artifact:None,used:0,verified:0,since_check:0})
    }
    pub(super) fn prepare_artifact(&mut self,store:&mut binary_storage::Store,context:super::native_bopt::Context<'_>){
        if !self.hot{return;}
        if self.remaining.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|n|n.checked_sub(1)).is_err(){
            self.attempted=true;eprintln!("BINA_BOPT fallback reason=session-budget");return;
        }
        let generated=self.unit.emit_native_unit(&"a".repeat(64)).map(|code|format!("{code}\n{HOT_CHILD}"));
        match generated.and_then(|text|super::native_bopt::prepare(&self.unit,&text,context,store)){
            Ok(bytes)=>self.artifact=Some(bytes),
            Err(reason)=>{self.attempted=true;eprintln!("BINA_BOPT fallback reason={reason}");}
        }
    }
    pub(super) fn pending(&self)->bool{!self.attempted||self.worker.is_some()}
    pub(super) fn try_native(&mut self,id:NodeId,values:&[Val],fuel:&mut usize,host:&mut dyn HostImports)->Option<i64>{
        if !self.hot||id!=self.target||self.since_check>=16{return None;}
        let (generation,_)=host.native_cache_view()?;
        let worker=self.worker.as_mut()?;
        if worker.version!=Some(generation){return None;}
        let args:Option<Vec<_>>=values.iter().map(|v|if let Val::Int(n)=v{Some(*n)}else{None}).collect();
        let args=args?;
        let evidence=*worker.verified.get(&args)?;
        let result=worker.evaluate(generation,&args,*fuel);
        match result {
            Ok((value,left,reads)) if value==evidence.value && left<=*fuel && *fuel-left==evidence.fuel && reads==evidence.reads && host.native_cache_charge(reads)=>{
                *fuel=left;
                self.used+=1;self.since_check+=1;
                Some(value)
            }
            _=>{self.worker=None;self.attempted=true;eprintln!("BINA_NATIVE_HOT fallback reason=execution-or-budget");None}
        }
    }
    pub(super) fn enter(&mut self,id:NodeId,args:impl Iterator<Item=Val>,fuel:usize,view:Option<(u64,&[i64])>){
        if !self.pending()||id!=self.target{return;}
        let args:Option<Vec<_>>=args.map(|v|if let Val::Int(n)=v{Some(n)}else{None}).collect();
        let (generation,snapshot)=if self.hot{
            let Some((generation,cells))=view else{return;};
            if cells.len()>65_536{return;}
            (Some(generation),if self.worker.as_ref().is_some_and(|w|w.version==Some(generation)){None}else{Some(cells.to_vec())})
        }else{(None,None)};
        self.active=args.map(|args|Trace{args,reads:vec![],result:None,valid:true,generation,snapshot,fuel_before:fuel,fuel_after:fuel});
    }
    pub(super) fn read(&mut self,args:&[Val],value:&Val){
        if let Some(trace)=&mut self.active {
            if let ([Val::Int(i)],Val::Int(v))=(args,value){
                if trace.reads.len()<MAX_TRACE{trace.reads.push((*i,*v));}else{trace.valid=false;}
            }else{trace.valid=false;}
        }
    }
    pub(super) fn leave(&mut self,id:NodeId,result:&R<Val>,fuel:usize){
        if id!=self.target{return;}
        if let Some(mut trace)=self.active.take(){
            if let Ok(Val::Int(n))=result {trace.result=Some(*n);trace.fuel_after=fuel;if trace.valid&&!trace.reads.is_empty(){self.latest=Some(trace);}}
        }
    }
    pub(super) fn finish(&mut self,success:bool){
        self.active=None;
        if !success{self.latest=None;return;}
        let Some(trace)=self.latest.take()else{return;};
        if self.hot{
            let outcome=self.verify_hot(&trace);
            match outcome{
                Ok(())=>{self.attempted=true;self.verified+=1;self.since_check=0;eprintln!("BINA_NATIVE_HOT verified reads={}",trace.reads.len());},
                Err(reason)=>{self.attempted=true;self.worker=None;eprintln!("BINA_NATIVE_HOT fallback reason={reason}");}
            }
            return;
        }
        self.attempted=true;
        if self.remaining.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|n|n.checked_sub(1)).is_err(){
            eprintln!("BINA_NATIVE_SHADOW fallback reason=session-budget");return;
        }
        match run(&self.unit,&trace){
            Ok((build,elapsed))=>eprintln!("BINA_NATIVE_SHADOW matched reads={} compile_ms={:.3} child_ms={:.3}",trace.reads.len(),build,elapsed),
            Err(reason)=>eprintln!("BINA_NATIVE_SHADOW fallback reason={reason}"),
        }
    }
    fn verify_hot(&mut self,trace:&Trace)->R<()>{
        let generation=trace.generation.ok_or("missing-generation")?;
        let expected=trace.result.ok_or("missing-result")?;
        if self.worker.is_none(){
            if let Some(bytes)=self.artifact.take(){
                self.worker=Some(Worker::launch_with_artifact(&self.unit,Some(&bytes))?);
            }else{
                if self.remaining.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|n|n.checked_sub(1)).is_err(){return Err("session-budget".into());}
                self.worker=Some(Worker::launch_with_artifact(&self.unit,None)?);
            }
        }
        let worker=self.worker.as_mut().unwrap();
        if worker.version!=Some(generation){worker.snapshot(generation,trace.snapshot.as_deref().ok_or("missing-snapshot")?)?;}
        let (value,left,reads)=worker.evaluate(generation,&trace.args,trace.fuel_before)?;
        if value!=expected||left!=trace.fuel_after||reads!=trace.reads.len(){return Err("result-or-budget-mismatch".into());}
        if worker.verified.len()<64||worker.verified.contains_key(&trace.args){
            worker.verified.insert(trace.args.clone(),Verified{value,fuel:trace.fuel_before-left,reads});
        }
        Ok(())
    }
}
struct Temp(PathBuf);
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
pub(super) fn bounded(mut command:Command,ms:u64)->R<()> {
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
    // This one-shot child includes OS loader/codesigning startup. The
    // computation itself retains the checked 4096-fuel bound; allow a
    // bounded startup delay under concurrent builds.
    let start=Instant::now();bounded(child,3000)?;let elapsed=start.elapsed().as_secs_f64()*1000.;
    let mut out=String::new();fs::File::open(&output).map_err(|_|"read-output")?.take(128).read_to_string(&mut out).map_err(|_|"read-output")?;
    if out.trim()!=format!("{expected} {}",trace.reads.len()){return Err("result-mismatch".into());}
    Ok((build,elapsed))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn select(source:&str)->Option<NativeShadow>{
        let p=super::super::check_source(source).unwrap();
        NativeShadow::from_executable(&p.0,Arc::new(AtomicUsize::new(2)),false)
    }
    #[test]
    fn shadow_eligibility_rejects_writes_reference_bytes_and_unapproved_calls(){
        assert!(select("import cache.read(i:Int)->Int;fn hot(i:Int)->Int{cache.read(i)+1}fn main()->Int{hot(0)}").is_some());
        assert!(select("import cache.read(i:Int)->Int;import cache.write(i:Int,v:Int)->Bool;fn hot(i:Int)->Int{let ok:Bool=cache.write(i,1);cache.read(i)}fn main()->Int{hot(0)}").is_none());
        assert!(select("import cache.read(i:Int)->Int;import refs.input(i:Int)->Ref;fn hot(i:Int)->Int{let r:Ref=refs.input(i);cache.read(i)}fn main()->Int{hot(0)}").is_none());
        assert!(select(r#"import cache.read(i:Int)->Int;fn hot(i:Int)->Int{let x:Bytes="secret";cache.read(i)}fn main()->Int{hot(0)}"#).is_none());
        assert!(select("import cache.read(i:Int)->Int;fn helper(i:Int)->Int{i+1}fn hot(i:Int)->Int{cache.read(helper(i))}fn main()->Int{hot(0)}").is_none());
    }
    struct TestHost{generation:u64,cells:[i64;1],charged:usize}
    impl HostImports for TestHost{
        fn supports(&self,_:&super::super::ir::Import)->bool{false}
        fn invoke(&mut self,_:&super::super::ir::Import,_:&[Val])->R<Val>{panic!("native must not invoke ordinary host effects")}
        fn native_cache_view(&self)->Option<(u64,&[i64])>{Some((self.generation,&self.cells))}
        fn native_cache_charge(&mut self,count:usize)->bool{self.charged+=count;true}
    }
    fn ready()->NativeShadow{
        let p=super::super::check_source("import cache.read(i:Int)->Int;fn hot(i:Int)->Int{cache.read(i)+1}fn main()->Int{hot(0)}").unwrap();
        let mut hot=NativeShadow::from_executable(&p.0,Arc::new(AtomicUsize::new(2)),true).unwrap();
        let trace=Trace{args:vec![0],reads:vec![(0,9)],result:Some(10),valid:true,generation:Some(1),snapshot:Some(vec![9]),fuel_before:10,fuel_after:9};
        hot.verify_hot(&trace).unwrap();
        hot.attempted=true;hot
    }
    #[test]
    fn native_hot_checks_version_exact_evidence_and_fallback_without_charging(){
        let mut hot=ready();let id=hot.target;let mut host=TestHost{generation:1,cells:[9],charged:0};let mut fuel=10;
        assert_eq!(hot.try_native(id,&[Val::Int(0)],&mut fuel,&mut host),Some(10));
        assert_eq!((fuel,host.charged),(9,1));
        host.generation=2;fuel=10;
        assert_eq!(hot.try_native(id,&[Val::Int(0)],&mut fuel,&mut host),None);
        assert_eq!((fuel,host.charged),(10,1));
        host.generation=1;
        assert_eq!(hot.try_native(id,&[Val::Int(1)],&mut fuel,&mut host),None);
        assert_eq!((fuel,host.charged),(10,1));
        hot.worker.as_mut().unwrap().verified.get_mut(&vec![0]).unwrap().value=11;
        assert_eq!(hot.try_native(id,&[Val::Int(0)],&mut fuel,&mut host),None);
        assert!(hot.worker.is_none());assert_eq!((fuel,host.charged),(10,1));
        let mut hot=ready();hot.worker.as_mut().unwrap().child.kill().unwrap();
        assert_eq!(hot.try_native(hot.target,&[Val::Int(0)],&mut fuel,&mut host),None);
        assert!(hot.worker.is_none());assert_eq!((fuel,host.charged),(10,1));
    }

}

// Long-lived, checked generated child. No shared process pointers or graph
// objects cross IPC; a snapshot belongs to exactly one committed bank version.
#[derive(Clone,Copy)]
struct Verified{value:i64,fuel:usize,reads:usize}
struct Worker{
    child:std::process::Child,
    tx:std::sync::mpsc::SyncSender<String>,
    rx:std::sync::mpsc::Receiver<R<String>>,
    _temp:Temp,
    version:Option<u64>,
    verified:BTreeMap<Vec<i64>,Verified>,
}
impl Drop for Worker{
    fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();}
}
impl Worker{
    fn launch_with_artifact(unit:&Executable,artifact:Option<&[u8]>)->R<Self>{
        use std::io::{BufRead,BufReader,Write};
        let source=unit.emit_native_unit(&"a".repeat(64)).map_err(|_|"emit")?;
        let temp=std::env::temp_dir().join(format!("bina-native-hot-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"clock")?.as_nanos()));
        fs::create_dir(&temp).map_err(|_|"mkdir")?;let temp=Temp(temp);
        #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(&temp.0,fs::Permissions::from_mode(0o700)).map_err(|_|"permissions")?;}
        let src=temp.0.join("hot.rs");let exe=temp.0.join(if cfg!(windows){"hot.exe"}else{"hot"});
        if let Some(bytes)=artifact{
            fs::write(&exe,bytes).map_err(|_|"write-native-artifact")?;
            #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(&exe,fs::Permissions::from_mode(0o700)).map_err(|_|"permissions")?;}
            eprintln!("BINA_NATIVE_HOT compiled_artifact_loaded bytes={}",bytes.len());
        }else{
            fs::write(&src,format!("{source}\n{HOT_CHILD}")).map_err(|_|"write-source")?;
            let start=Instant::now();
            let mut compile=Command::new("rustc");compile.args(["--edition=2021","-C","opt-level=3","-C","overflow-checks=yes","-C","panic=abort"]).arg(&src).arg("-o").arg(&exe).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            bounded(compile,5000)?;
            eprintln!("BINA_NATIVE_HOT compile_ms={:.3}",start.elapsed().as_secs_f64()*1000.);
        }
        let mut child=Command::new(&exe).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_|"spawn-native")?;
        let mut input=child.stdin.take().ok_or("stdin")?;
        let output=child.stdout.take().ok_or("stdout")?;
        let (tx,from_parent)=std::sync::mpsc::sync_channel::<String>(1);
        let (to_parent,rx)=std::sync::mpsc::sync_channel::<R<String>>(1);
        std::thread::spawn(move||{while let Ok(msg)=from_parent.recv(){if input.write_all(msg.as_bytes()).and_then(|_|input.flush()).is_err(){break;}}});
        std::thread::spawn(move||{let mut reader=BufReader::new(output);loop{
            let mut line=String::new();
            match (&mut reader).take(257).read_line(&mut line){
                Ok(n)if n>0&&n<=256&&line.ends_with('\n')=>{if to_parent.send(Ok(line)).is_err(){break;}},
                _=>{let _=to_parent.send(Err("native-protocol-read".into()));break;}
            }
        }});
        Ok(Self{child,tx,rx,_temp:temp,version:None,verified:BTreeMap::new()})
    }
    fn request(&mut self,msg:String,timeout_ms:u64)->R<String>{
        self.tx.try_send(msg).map_err(|_|"native-protocol-write")?;
        self.rx.recv_timeout(Duration::from_millis(timeout_ms)).map_err(|_|"native-protocol-timeout")?
    }
    fn snapshot(&mut self,version:u64,cells:&[i64])->R<()>{
        if version==0||cells.len()>65_536{return Err("snapshot-budget".into());}
        let mut frame=format!("S {version} {}",cells.len());for cell in cells{frame.push_str(&format!(" {cell}"));}
        frame.push('\n');if frame.len()>1_500_000{return Err("snapshot-bytes".into());}
        // First snapshot includes OS process startup; subsequent snapshots
        // retain the normal shorter budget, and evaluation remains 250ms.
        let result=self.request(frame,if self.version.is_none(){5000}else{1500})?;
        if result.trim()!=format!("S {version}"){return Err("snapshot-ack".into());}
        self.version=Some(version);self.verified.clear();Ok(())
    }
    fn evaluate(&mut self,version:u64,args:&[i64],fuel:usize)->R<(i64,usize,usize)>{
        if self.version!=Some(version)||args.len()>8||fuel>=4096{return Err("native-argument-budget".into());}
        let initial=fuel.checked_add(1).ok_or("fuel-overflow")?;
        let mut frame=format!("R {version} {initial} {}",args.len());for arg in args{frame.push_str(&format!(" {arg}"));}frame.push('\n');
        let out=self.request(frame,250)?;
        let mut fields=out.split_whitespace();
        if fields.next()!=Some("R")||fields.next().and_then(|x|x.parse::<u64>().ok())!=Some(version){return Err("native-version".into());}
        let value=fields.next().ok_or("native-value")?.parse::<i64>().map_err(|_|"native-value")?;
        let left=fields.next().ok_or("native-fuel")?.parse::<usize>().map_err(|_|"native-fuel")?;
        let reads=fields.next().ok_or("native-reads")?.parse::<usize>().map_err(|_|"native-reads")?;
        if fields.next().is_some()||left>fuel||reads>fuel-left{return Err("native-budget".into());}
        Ok((value,left,reads))
    }
}
const HOT_CHILD:&str=r#"
use std::io::{Read,BufRead,Write};
struct State{cells:Vec<i64>,reads:usize}
unsafe extern "C" fn read(ctx:*const Binding,depth:usize,fuel:*mut usize,slots:*const i64,len:usize)->i64{
    assert!(depth<=32&&len==1&&!ctx.is_null()&&!fuel.is_null());
    let fuel=unsafe{&mut *fuel};assert!(*fuel>0);*fuel-=1;
    let state=unsafe{&mut *ctx.cast_mut().cast::<State>()};
    let index=usize::try_from(unsafe{*slots}).unwrap();
    state.reads+=1;state.cells[index]
}
fn main(){
    let mut input=std::io::BufReader::new(std::io::stdin().lock());let mut output=std::io::stdout().lock();
    let mut state=State{cells:vec![],reads:0};let mut version=0u64;
    for _ in 0..4096{
        let mut line=String::new();let size=(&mut input).take(1500001).read_line(&mut line).unwrap();
        if size==0{return;}assert!(size<=1500000&&line.ends_with('\n'));
        let mut fields=line.split_whitespace();let op=fields.next().unwrap();
        let requested=fields.next().unwrap().parse::<u64>().unwrap();assert!(requested>0);
        if op=="S"{
            let n=fields.next().unwrap().parse::<usize>().unwrap();assert!(n<=65536);
            let cells:Vec<i64>=fields.by_ref().take(n).map(|v|v.parse().unwrap()).collect();
            assert_eq!(cells.len(),n);assert!(fields.next().is_none());
            state.cells=cells;version=requested;writeln!(output,"S {version}").unwrap();output.flush().unwrap();
        }else{
            assert_eq!(op,"R");assert_eq!(version,requested);
            let mut fuel=fields.next().unwrap().parse::<usize>().unwrap();assert!(fuel>0&&fuel<=4096);
            let n=fields.next().unwrap().parse::<usize>().unwrap();assert!(n<=8);
            let args:Vec<i64>=fields.by_ref().take(n).map(|v|v.parse().unwrap()).collect();assert_eq!(args.len(),n);assert!(fields.next().is_none());
            state.reads=0;let binding=[Binding{call:read,context:(&mut state as *mut State).cast::<Binding>()}];
            let value=unsafe{bina2_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa_0(binding.as_ptr(),1,&mut fuel,args.as_ptr(),args.len())};
            writeln!(output,"R {version} {value} {fuel} {}",state.reads).unwrap();output.flush().unwrap();
        }
    }
}
"#;
