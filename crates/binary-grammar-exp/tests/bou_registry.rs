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

fn native_session(f:&Fixture,mode:&str,commands:&str,empty_path:bool)->(String,String){
    let mut command=Command::new(env!("CARGO_BIN_EXE_bina"));
    command.arg("app-session").arg(&f.app).arg(&f.store).arg(mode);
    if empty_path{command.env("PATH","");}
    let mut child=command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(commands.as_bytes()).unwrap();
    let result=child.wait_with_output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    (String::from_utf8(result.stdout).unwrap(),String::from_utf8(result.stderr).unwrap())
}
fn packages(f:&Fixture)->Vec<PathBuf>{
    let path=f.store.join("bopt-cache");
    if !path.exists(){return vec![];}
    let mut files=fs::read_dir(path).unwrap().map(|r|r.unwrap().path()).filter(|p|p.extension().is_some_and(|s|s=="bopt")).collect::<Vec<_>>();
    files.sort();files
}
fn assert_stock_queries(out:&str,n:usize,count:usize){assert_eq!(out.lines().collect::<Vec<_>>(),vec![format!("{{\"stock\":{count}}}");n]);}
#[test]
fn bopt_native_machine_code_reuses_across_restart_without_toolchain_and_rejects_tampering(){
    let f=Fixture::new();
    f.ok(&["init"],r#"{"result":"initialized"}"#);
    f.ok(&["bou-tea-register","bou-key-tea","bou-index"],r#"{"result":"registered"}"#);
    f.ok(&["bou-tea-revise","bou-key-tea","bou-def-none","bou-def-stock-v1","bou-dep-tea"],r#"{"result":"revised"}"#);
    let (_,version)=f.current("bou-key-tea");
    let commands="bou-tea-stock\nbou-tea-stock\nbou-tea-stock\nquit\n";
    let before=f.open().commits();
    let (out,diag)=native_session(&f,"--native-hot-cache-load",commands,true);
    assert_stock_queries(&out,3,2);assert!(diag.contains("no-receipt")&&diag.contains("load-only-cache-unavailable"),"{diag}");
    assert!(packages(&f).is_empty());assert_eq!(f.open().commits(),before);
    let (out,diag)=native_session(&f,"--native-hot-cache",commands,false);
    assert_stock_queries(&out,3,2);
    assert!(diag.contains("BINA_BOPT compiled bytes=")&&diag.contains("BINA_NATIVE_HOT summary used=1"),"{diag}");
    let files=packages(&f);assert_eq!(files.len(),1);
    let path=&files[0];let original=fs::read(path).unwrap();
    assert_eq!(&original[..8],b"BOPT0001");
    let key=path.file_stem().unwrap().to_str().unwrap();
    {
        let s=f.open();let node=id(&s,&format!("bopt-receipt-v1-{key}"));
        assert_eq!(s.graph().outgoing(node),vec![version]);
        assert_eq!(s.symbols().labels_of(node).len(),3);
    }
    eprintln!("{diag}package_bytes={}",original.len());
    let revision=f.open().commits();
    let (out,diag)=native_session(&f,"--native-hot-cache-load",commands,true);
    assert_stock_queries(&out,3,2);
    assert!(diag.contains("BINA_BOPT hit bytes=")&&diag.contains("load_only=true")&&diag.contains("summary used=1"),"{diag}");
    assert!(!diag.contains("compiled bytes=")&&!diag.contains("compile_ms="),"{diag}");
    assert_eq!(f.open().commits(),revision);
    eprintln!("{diag}");
    // Even an intact package copied from an equivalent but independent Store
    // cannot bring its trust receipt with it. No remote artifact-import path.
    let other=Fixture::new();
    other.ok(&["init"],r#"{"result":"initialized"}"#);
    other.ok(&["bou-tea-register","bou-key-tea","bou-index"],r#"{"result":"registered"}"#);
    other.ok(&["bou-tea-revise","bou-key-tea","bou-def-none","bou-def-stock-v1","bou-dep-tea"],r#"{"result":"revised"}"#);
    let directory=other.store.join("bopt-cache");fs::create_dir(&directory).unwrap();
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(&directory,fs::Permissions::from_mode(0o700)).unwrap();}
    fs::copy(path,directory.join(path.file_name().unwrap())).unwrap();
    let other_revision=other.open().commits();
    let (out,diag)=native_session(&other,"--native-hot-cache-load",commands,true);
    assert_stock_queries(&out,3,2);assert!(diag.contains("no-receipt")&&!diag.contains("compiled_artifact_loaded"),"{diag}");
    assert_eq!(other.open().commits(),other_revision);
    // Unrelated operation source changes invalidate the checked session
    // bundle but not this artifact's exact declared source dependencies.
    let unrelated=f.root.join("reference-bou-status.bina");
    let mut other=fs::read_to_string(&unrelated).unwrap();other.push('\n');fs::write(unrelated,other).unwrap();
    let (out,diag)=native_session(&f,"--native-hot-cache-load",commands,true);
    assert_stock_queries(&out,3,2);assert!(diag.contains("BINA_BOPT hit")&&diag.contains("load_only=true"),"{diag}");
    assert_eq!(packages(&f),files);assert_eq!(f.open().commits(),revision);
    // Tamper both payload and the digest claimed by its manifest. A loader
    // which trusts only the portable file would accept this. The separate
    // graph receipt must prevent execution even though the package agrees
    // with its own malicious new hash.
    let n=u32::from_le_bytes(original[8..12].try_into().unwrap()) as usize;
    let mut payload=original[12+n..].to_vec();let last=payload.len()-1;payload[last]^=1;
    let manifest=String::from_utf8(original[12..12+n].to_vec()).unwrap();
    let old_digest=format!("{:x}",Sha256::digest(&original[12+n..]));let new_digest=format!("{:x}",Sha256::digest(&payload));
    let new_manifest=manifest.replace(&format!("payload-sha256={old_digest}"),&format!("payload-sha256={new_digest}"));
    assert_ne!(manifest,new_manifest);
    let mut altered=original[..12].to_vec();altered.extend(new_manifest.as_bytes());altered.extend(payload);fs::write(path,altered).unwrap();
    let (out,diag)=native_session(&f,"--native-hot-cache-load",commands,true);
    assert_stock_queries(&out,3,2);
    assert!(diag.contains("cache-manifest-mismatch")&&diag.contains("fallback reason=load-only-cache-unavailable"),"{diag}");
    assert!(!diag.contains("compiled_artifact_loaded"),"{diag}");
    assert_eq!(f.open().commits(),revision);
    let (out,diag)=native_session(&f,"--native-hot-cache",commands,false);
    assert_stock_queries(&out,3,2);assert!(diag.contains("BINA_BOPT compiled bytes=")&&diag.contains("summary used=1"),"{diag}");
    fs::remove_file(path).unwrap();
    let (out,diag)=native_session(&f,"--native-hot-cache-load",commands,true);
    assert_stock_queries(&out,3,2);
    assert!(diag.contains("cache-missing")&&diag.contains("load-only-cache-unavailable"),"{diag}");
    let (out,diag)=native_session(&f,"--native-hot-cache",commands,false);
    assert_stock_queries(&out,3,2);assert!(diag.contains("BINA_BOPT compiled bytes="),"{diag}");
    // Corrupt the receipt through the trusted raw Store test interface; it
    // must fail closed rather than bless an arbitrary label or overwrite it.
    {let mut store=f.open();let receipt=id(&store,&format!("bopt-receipt-v1-{key}"));
     let label=store.symbols().labels_of(receipt).iter().find(|x|x.starts_with("bopt-compiler-")).unwrap().clone();
     let mut builder=store.builder();builder.unbind_symbol(&label);store.commit(&builder.build()).unwrap();}
    let broken_revision=f.open().commits();
    let (out,diag)=native_session(&f,"--native-hot-cache-load",commands,true);
    assert_stock_queries(&out,3,2);assert!(diag.contains("receipt-malformed")&&!diag.contains("compiled_artifact_loaded"),"{diag}");
    assert_eq!(f.open().commits(),broken_revision);
    // The optional portable package cannot be promoted by declaring its
    // reserved receipt symbols as normal application identities.
    let declaration=fs::read_to_string(&f.app).unwrap();
    assert!(binary_grammar_exp::app::App::parse(&format!("{declaration}\nobjects BOUDigest bopt-receipt-v1-forged\n")).is_err());
    assert!(binary_grammar_exp::app::App::parse(&format!("{declaration}\nobjects BOUDigest bopt-compiler-v1-forged\n")).is_err());
}
#[test]
fn bopt_invalidates_on_source_revision_and_withdrawal_and_pins_scope(){
    let f=Fixture::new();f.ok(&["init"],r#"{"result":"initialized"}"#);
    // No registered version, no receipt or compiler.
    let (out,diag)=native_session(&f,"--native-hot-cache","bou-tea-stock\nbou-tea-stock\nquit\n",false);
    assert_stock_queries(&out,2,2);assert!(diag.contains("inactive-or-mismatched-unit")&&!diag.contains("compiled bytes="),"{diag}");
    assert!(packages(&f).is_empty());
    f.ok(&["bou-tea-register","bou-key-tea","bou-index"],r#"{"result":"registered"}"#);
    f.ok(&["bou-tea-revise","bou-key-tea","bou-def-none","bou-def-stock-v1","bou-dep-tea"],r#"{"result":"revised"}"#);
    let (_,v1)=f.current("bou-key-tea");
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-session").arg(&f.app).arg(&f.store).arg("--native-hot-cache")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut input=child.stdin.take().unwrap();let mut output=BufReader::new(child.stdout.take().unwrap());
    let mut invoke=|cmd:&str,expected:&str|{
        writeln!(input,"{cmd}").unwrap();input.flush().unwrap();let mut line=String::new();output.read_line(&mut line).unwrap();assert_eq!(line.trim(),expected,"{cmd}");
    };
    for _ in 0..3{invoke("bou-tea-stock",r#"{"stock":2}"#);}
    // Change both exact source dependencies before registering version v2;
    // old registered digest cannot authorize the new compiled child.
    for name in ["reference-mall-stock-session.bina","reference-mall-reserve-session.bina"]{
        let path=f.root.join(name);let old=fs::read_to_string(&path).unwrap();let new=old.replace("key%cap","((key*2654435761)%2147483647)%cap");assert_ne!(old,new);fs::write(path,new).unwrap();
    }
    invoke("bou-tea-stock",r#"{"stock":2}"#);
    invoke("bou-tea-revise bou-key-tea bou-def-stock-v1 bou-def-stock-v2 bou-dep-tea",r#"{"result":"revised"}"#);
    for _ in 0..3{invoke("bou-tea-stock",r#"{"stock":2}"#);}
    invoke("bou-tea-withdraw bou-key-tea",r#"{"result":"changed"}"#);
    invoke("bou-tea-stock",r#"{"stock":2}"#);
    invoke("bou-tea-restore bou-key-tea",r#"{"result":"changed"}"#);
    for _ in 0..3{invoke("bou-tea-stock",r#"{"stock":2}"#);}
    invoke("reserve tea req-a",r#"{"result":"created"}"#);
    for _ in 0..3{invoke("bou-tea-stock",r#"{"stock":1}"#);}
    // Cup's registry unit is absent; no reuse of tea's artifact authorization.
    invoke("bou-cup-stock",r#"{"stock":1}"#);
    drop(invoke);writeln!(input,"quit").unwrap();drop(input);
    let result=child.wait_with_output().unwrap();assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let diag=String::from_utf8(result.stderr).unwrap();eprintln!("{diag}");
    assert_eq!(diag.matches("BINA_BOPT compiled bytes=").count(),2,"{diag}");
    assert_eq!(diag.matches("BINA_BOPT hit bytes=").count(),1,"{diag}");
    assert!(diag.matches("inactive-or-mismatched-unit").count()>=3,"{diag}");
    assert!(diag.matches("summary used=").count()>=3,"{diag}");
    assert_eq!(packages(&f).len(),2);
    let (_,v2)=f.current("bou-key-tea");assert_ne!(v1,v2);
    let s=f.open();let mut anchors=Vec::new();
    for p in packages(&f){let key=p.file_stem().unwrap().to_str().unwrap();let node=id(&s,&format!("bopt-receipt-v1-{key}"));anchors.extend(s.graph().outgoing(node));}
    assert!(anchors.contains(&v1)&&anchors.contains(&v2));
    assert_eq!(property(&s,v2,"bou-ver-previous"),v1);
    drop(s);
    let (out,diag)=native_session(&f,"--native-hot-cache-load","bou-tea-stock\nbou-tea-stock\nbou-tea-stock\nquit\n",true);
    assert_stock_queries(&out,3,1);assert!(diag.contains("load_only=true")&&diag.contains("summary used=1"),"{diag}");
}

#[test]
fn publication_epochs_do_not_change_bou_identity_or_native_artifact_provenance(){
    let f=Fixture::new();let mut app=fs::read_to_string(&f.app).unwrap();app.push_str("\ninterface mall-bou-public\n");fs::write(&f.app,app).unwrap();
    f.ok(&["init"],r#"{"result":"initialized"}"#);
    f.ok(&["bou-tea-register","bou-key-tea","bou-index"],r#"{"result":"registered"}"#);
    f.ok(&["bou-tea-revise","bou-key-tea","bou-def-none","bou-def-stock-v1","bou-dep-tea"],r#"{"result":"revised"}"#);
    let (unit,version)=f.current("bou-key-tea");let reads="bou-tea-stock\nbou-tea-stock\nbou-tea-stock\nquit\n";
    let(out,diag)=native_session(&f,"--native-hot-cache",reads,false);assert_stock_queries(&out,3,2);assert!(diag.contains("BINA_BOPT compiled bytes=")&&diag.contains("summary used=1"),"{diag}");
    let package=packages(&f);assert_eq!(package.len(),1);let bytes=fs::read(&package[0]).unwrap();let before=f.open().commits();
    let publish=|epoch:&str,ops:&[&str]|Command::new(env!("CARGO_BIN_EXE_bina")).arg("app-interface-publish").arg(&f.app).arg(&f.store).arg(epoch).args(ops).output().unwrap();
    let res=publish("0",&["orders"]);assert!(res.status.success(),"{}",String::from_utf8_lossy(&res.stderr));assert!(String::from_utf8_lossy(&res.stdout).contains("\"epoch\":1"));assert_eq!(f.open().commits(),before+1);
    let denied=publish("1",&["orders","reserve"]);assert!(!denied.status.success());assert_eq!(f.open().commits(),before+1);
    let res=publish("1",&["orders","bou-tea-status"]);assert!(res.status.success(),"{}",String::from_utf8_lossy(&res.stderr));assert_eq!(f.open().commits(),before+2);
    assert_eq!(f.current("bou-key-tea"),(unit,version));assert_eq!(packages(&f),package);assert_eq!(fs::read(&package[0]).unwrap(),bytes);
    let(out,diag)=native_session(&f,"--native-hot-cache-load",reads,true);assert_stock_queries(&out,3,2);assert!(diag.contains("load_only=true")&&diag.contains("compiled_artifact_loaded")&&diag.contains("summary used=1"),"{diag}");assert_eq!(f.open().commits(),before+2);assert_eq!(f.current("bou-key-tea"),(unit,version));
}
