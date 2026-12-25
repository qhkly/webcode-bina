use binary_core::NodeId;
use binary_grammar_exp::typed_reference_io::{inspect_property,Vocabulary};
use binary_storage::Store;
use sha2::{Digest,Sha256};
use std::{fs,io::{BufRead,BufReader,Write},path::{Path,PathBuf},process::{Command,Stdio},sync::atomic::{AtomicUsize,Ordering}};
static SERIAL:AtomicUsize=AtomicUsize::new(0);
struct Fixture{root:PathBuf,app:PathBuf,store:PathBuf}
impl Fixture{
    fn new()->Self{
        let root=std::env::temp_dir().join(format!("bina-bou-{}-{}",std::process::id(),SERIAL.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();
        let examples=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/order-system");
        for file in fs::read_dir(examples).unwrap(){
            let file=file.unwrap();let name=file.file_name();let name_str=name.to_string_lossy();
            if name_str=="mall-bou.bapp"||name_str.starts_with("reference-bou-")||name_str.starts_with("reference-mall-"){
                fs::copy(file.path(),root.join(name)).unwrap();
            }
        }
        Self{app:root.join("mall-bou.bapp"),store:root.join("store"),root}
    }
    fn command(&self,args:&[&str])->std::process::Output{
        Command::new(env!("CARGO_BIN_EXE_bina")).arg("app").arg(&self.app).arg(&self.store).args(args).output().unwrap()
    }
    fn ok(&self,args:&[&str],expected:&str){
        let o=self.command(args);assert!(o.status.success(),"{args:?}: {}",String::from_utf8_lossy(&o.stderr));
        assert_eq!(String::from_utf8(o.stdout).unwrap().trim(),expected,"{args:?}");
    }
    fn open(&self)->Store{Store::open(&self.store).unwrap()}
    fn source_digest(&self)->String{
        let mut h=Sha256::new();
        for file in ["reference-mall-stock-session.bina","reference-mall-reserve-session.bina"]{
            let bytes=fs::read(self.root.join(file)).unwrap();
            h.update((bytes.len() as u64).to_le_bytes());h.update(bytes);
        }
        format!("bou-digest-{:x}",h.finalize())
    }
    fn current(&self,key:&str)->(NodeId,NodeId){
        let store=self.open();let unit=property(&store,id(&store,key),"bou-key-unit");
        (unit,property(&store,unit,"bou-unit-current"))
    }
    fn verify_digest(&self,definition:&str){
        let store=self.open();
        assert_eq!(property(&store,id(&store,definition),"bou-definition-digest"),id(&store,&self.source_digest()));
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.root);}}
fn id(store:&Store,label:&str)->NodeId{store.symbols().resolve(label).unwrap()}
fn property(store:&Store,owner:NodeId,field:&str)->NodeId{
    let vocab=Vocabulary{instance_of:id(store,"instance-of"),has_field:id(store,"has-field"),value_type:id(store,"value-type")};
    inspect_property(store,store.commits(),vocab,owner,id(store,field),16384).unwrap().value
}
fn snapshot(f:&Fixture)->(u64,usize,NodeId){let s=f.open();(s.commits(),s.graph().node_count(),property(&s,id(&s,"bou-key-tea"),"bou-key-unit"))}
#[test]
fn real_mall_bou_identity_version_dependency_withdraw_and_restart() {
    let f=Fixture::new();
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-session").arg(&f.app).arg(&f.store)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut input=child.stdin.take().unwrap();let mut output=BufReader::new(child.stdout.take().unwrap());
    let mut invoke=|cmd:&str,expected:&str|{
        writeln!(input,"{cmd}").unwrap();input.flush().unwrap();let mut line=String::new();output.read_line(&mut line).unwrap();assert_eq!(line.trim(),expected,"{cmd}");
    };
    invoke("init",r#"{"result":"initialized"}"#);
    invoke("bou-tea-status bou-key-tea",r#"{"result":"missing"}"#);
    invoke("bou-tea-register bou-key-tea bou-index",r#"{"result":"registered"}"#);
    invoke("bou-tea-register bou-key-tea bou-index",r#"{"result":"exists"}"#);
    invoke("bou-tea-status bou-key-tea",r#"{"result":"registered"}"#);
    invoke("bou-tea-revise bou-key-tea bou-def-none bou-def-stock-v1 bou-dep-tea",r#"{"result":"revised"}"#);
    invoke("bou-tea-revise bou-key-tea bou-def-none bou-def-stock-v1 bou-dep-tea",r#"{"result":"already-current"}"#);
    invoke("bou-tea-status bou-key-tea",r#"{"result":"versioned"}"#);
    invoke("bou-tea-matches bou-key-tea bou-def-stock-v1",r#"{"matches":1}"#);
    invoke("bou-tea-reverse bou-dep-tea",r#"{"affected":1}"#);
    invoke("stock tea",r#"{"stock":2}"#);invoke("reserve tea req-a",r#"{"result":"created"}"#);invoke("stock tea",r#"{"stock":1}"#);
    drop(invoke);writeln!(input,"quit").unwrap();drop(input);let result=child.wait_with_output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    f.verify_digest("bou-def-stock-v1");
    let (unit,v1)=f.current("bou-key-tea");
    {
        let store=f.open();
        assert_ne!(unit,id(&store,"bou-no-unit"));assert_ne!(v1,id(&store,"bou-no-version"));
        assert_eq!(property(&store,unit,"bou-unit-key"),id(&store,"bou-key-tea"));
        let scope=property(&store,unit,"bou-unit-scope");
        assert_eq!(property(&store,scope,"bou-scope-product"),id(&store,"tea"));
        assert_eq!(property(&store,v1,"bou-ver-unit"),unit);
        assert_eq!(property(&store,v1,"bou-ver-previous"),id(&store,"bou-no-version"));
        assert_eq!(property(&store,v1,"bou-ver-dependency"),id(&store,"bou-dep-tea"));
        assert_eq!(property(&store,id(&store,"bou-dep-tea"),"bou-dep-sample"),id(&store,"tea-one"));
        assert_eq!(property(&store,v1,"bou-ver-validation"),id(&store,"bou-unverified"));
    }
    // A new Bina definition is loaded by the same host executable, without
    // changing the declaration or graph. The registry records it; BOU-3 will
    // later bind validation/activation, not assert this metadata activates it.
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-session").arg(&f.app).arg(&f.store)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut input=child.stdin.take().unwrap();let mut output=BufReader::new(child.stdout.take().unwrap());
    let mut invoke=|cmd:&str,expected:&str|{
        writeln!(input,"{cmd}").unwrap();input.flush().unwrap();let mut line=String::new();output.read_line(&mut line).unwrap();assert_eq!(line.trim(),expected,"{cmd}");
    };
    invoke("bou-tea-matches bou-key-tea bou-def-stock-v1",r#"{"matches":1}"#);
    for name in ["reference-mall-stock-session.bina","reference-mall-reserve-session.bina"]{
        let path=f.root.join(name);let old=fs::read_to_string(&path).unwrap();let new=old.replace("key%cap","((key*2654435761)%2147483647)%cap");
        assert_ne!(old,new);fs::write(path,new).unwrap();
    }
    invoke("bou-tea-revise bou-key-tea bou-def-stock-v1 bou-def-stock-v2 bou-dep-tea",r#"{"result":"revised"}"#);
    invoke("bou-tea-revise bou-key-tea bou-def-none bou-def-stock-v1 bou-dep-tea",r#"{"result":"stale-definition"}"#);
    invoke("bou-tea-withdraw bou-key-tea",r#"{"result":"changed"}"#);
    invoke("bou-tea-withdraw bou-key-tea",r#"{"result":"unchanged"}"#);
    invoke("bou-tea-status bou-key-tea",r#"{"result":"withdrawn"}"#);
    invoke("bou-tea-reverse bou-dep-tea",r#"{"affected":0}"#);
    invoke("bou-tea-revise bou-key-tea bou-def-stock-v2 bou-def-stock-v1 bou-dep-tea",r#"{"result":"withdrawn"}"#);
    // Withdrawal never destroys inventory, orders, or original version records.
    invoke("stock tea",r#"{"stock":1}"#);invoke("orders",r#"{"orders":1}"#);
    invoke("bou-tea-restore bou-key-tea",r#"{"result":"changed"}"#);
    invoke("bou-tea-reverse bou-dep-tea",r#"{"affected":1}"#);
    invoke("bou-tea-matches bou-key-tea bou-def-stock-v2",r#"{"matches":1}"#);
    invoke("reserve tea req-b",r#"{"result":"created"}"#);invoke("stock tea",r#"{"stock":0}"#);
    drop(invoke);writeln!(input,"quit").unwrap();drop(input);let result=child.wait_with_output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    f.verify_digest("bou-def-stock-v2");
    let (unit2,v2)=f.current("bou-key-tea");assert_eq!(unit2,unit);assert_ne!(v2,v1);
    {
        let store=f.open();
        assert_eq!(property(&store,v2,"bou-ver-previous"),v1);
        assert_eq!(property(&store,v1,"bou-ver-definition"),id(&store,"bou-def-stock-v1"));
        assert_eq!(property(&store,v2,"bou-ver-definition"),id(&store,"bou-def-stock-v2"));
        assert_eq!(property(&store,unit,"bou-unit-state"),id(&store,"bou-registered"));
        assert!(store.graph().nodes().any(|n|n==id(&store,"tea-one")));
    }
    f.ok(&["bou-cup-register","bou-key-cup","bou-index"],r#"{"result":"registered"}"#);
    f.ok(&["bou-cup-revise","bou-key-cup","bou-def-none","bou-def-stock-v1","bou-dep-cup"],r#"{"result":"revised"}"#);
    f.ok(&["bou-cup-reverse","bou-dep-cup"],r#"{"affected":1}"#);
    assert_ne!(f.current("bou-key-cup").0,unit);
}
#[test]
fn bou_registration_and_version_linking_fail_atomically_under_scope_type_and_write_denial(){
    let f=Fixture::new();f.ok(&["init"],r#"{"result":"initialized"}"#);
    let base=snapshot(&f);
    // Even a caller supplying a valid but foreign key from another scope cannot access it.
    let denied=f.command(&["bou-tea-register","bou-key-cup","bou-index"]);assert!(!denied.status.success());
    assert_eq!(snapshot(&f),base);
    let path=f.root.join("reference-bou-register.bina");let src=fs::read_to_string(&path).unwrap();
    // A newly constructed BOUUnit cannot be assigned to a BOUScope slot,
    // even though both the key and new unit are otherwise granted.
    fs::write(&path,src.replace("refs.set(key,\"bou-key-unit\",unit)","refs.set(key,\"bou-key-scope\",unit)")).unwrap();
    let denied=f.command(&["bou-tea-register","bou-key-tea","bou-index"]);assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("outside slot contract"));
    assert_eq!(snapshot(&f),base);
    fs::write(&path,src).unwrap();
    f.ok(&["bou-tea-register","bou-key-tea","bou-index"],r#"{"result":"registered"}"#);
    f.ok(&["bou-tea-revise","bou-key-tea","bou-def-none","bou-def-stock-v1","bou-dep-tea"],r#"{"result":"revised"}"#);
    let before=snapshot(&f);let stable=f.current("bou-key-tea");
    let denied=f.command(&["bou-tea-revise","bou-key-tea","bou-def-stock-v1","bou-def-stock-v2","bou-dep-cup"]);
    assert!(!denied.status.success());assert_eq!(snapshot(&f),before);
    let path=f.root.join("reference-bou-revise.bina");let src=fs::read_to_string(&path).unwrap();
    // Stage a fresh version and link it, then attempt to mutate an immutable
    // existing version. The create and pointer replacement must both roll back.
    fs::write(&path,src.replace("if linked{1}else{0}","let tamper:Bool=refs.set(prior,\"bou-ver-definition\",definition);if linked{1}else{0}")).unwrap();
    let denied=f.command(&["bou-tea-revise","bou-key-tea","bou-def-stock-v1","bou-def-stock-v2","bou-dep-tea"]);
    assert!(!denied.status.success());assert!(String::from_utf8_lossy(&denied.stderr).contains("read-only"));
    assert_eq!(snapshot(&f),before);assert_eq!(f.current("bou-key-tea"),stable);
    fs::write(&path,src.replace("if linked{1}else{0}","let late:Bool=assert(false,\"BOU rollback\");if linked{1}else{0}")).unwrap();
    let denied=f.command(&["bou-tea-revise","bou-key-tea","bou-def-stock-v1","bou-def-stock-v2","bou-dep-tea"]);
    assert!(!denied.status.success());assert!(String::from_utf8_lossy(&denied.stderr).contains("BOU rollback"));
    assert_eq!(snapshot(&f),before);assert_eq!(f.current("bou-key-tea"),stable);
    fs::write(&path,src).unwrap();
    f.ok(&["bou-tea-revise","bou-key-tea","bou-def-stock-v1","bou-def-stock-v2","bou-dep-tea"],r#"{"result":"revised"}"#);
}

#[test]
fn duplicate_concurrent_registration_and_revision_create_one_unit_and_version(){
    let f=Fixture::new();f.ok(&["init"],r#"{"result":"initialized"}"#);
    let race=|args:&[&str],created:&str,duplicate:&str|{
        let jobs=(0..4).map(|_|Command::new(env!("CARGO_BIN_EXE_bina")).arg("app").arg(&f.app).arg(&f.store).args(args)
            .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()).collect::<Vec<_>>();
        let mut successes=0;
        for child in jobs{
            let r=child.wait_with_output().unwrap();
            if r.status.success(){
                let result=String::from_utf8(r.stdout).unwrap();
                if result.trim()==created{successes+=1;}else{assert_eq!(result.trim(),duplicate);}
            }else{let diagnostic=String::from_utf8(r.stderr).unwrap();assert!(diagnostic.to_lowercase().contains("lock"),"{diagnostic}");}
        }
        assert_eq!(successes,1);
    };
    race(&["bou-tea-register","bou-key-tea","bou-index"],r#"{"result":"registered"}"#,r#"{"result":"exists"}"#);
    race(&["bou-tea-revise","bou-key-tea","bou-def-none","bou-def-stock-v1","bou-dep-tea"],r#"{"result":"revised"}"#,r#"{"result":"already-current"}"#);
    let store=f.open();
    let unit=property(&store,id(&store,"bou-key-tea"),"bou-key-unit");
    let version=property(&store,unit,"bou-unit-current");
    assert_eq!(store.graph().outgoing(id(&store,"bou-tea-units")).len(),1);
    assert_eq!(store.graph().outgoing(id(&store,"bou-tea-versions")).len(),1);
    assert_eq!(property(&store,version,"bou-ver-previous"),id(&store,"bou-no-version"));
    assert_eq!(property(&store,version,"bou-ver-cost"),id(&store,"bou-unmeasured"));
}
