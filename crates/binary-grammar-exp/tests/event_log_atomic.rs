use binary_storage::Store;
use std::{fs, path::{Path,PathBuf}, process::{Command,Output}, time::{SystemTime,UNIX_EPOCH}};

struct Temp(PathBuf);
impl Drop for Temp {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn call(decl:&Path,store:&Path,args:&[&str])->Output{
    Command::new(env!("CARGO_BIN_EXE_bina")).arg("app").arg(decl).arg(store).args(args).output().unwrap()
}
fn ok(decl:&Path,store:&Path,args:&[&str],expected:&str){
    let r=call(decl,store,args);assert!(r.status.success(),"{}",String::from_utf8_lossy(&r.stderr));
    assert_eq!(String::from_utf8_lossy(&r.stdout).trim(),expected);
}
fn state(store:&Path)->(u64,usize,usize){
    let s=Store::open(store).unwrap();
    (s.commits(),s.graph().nodes().count(),s.graph().links().count())
}
#[test]
fn stock_and_event_commit_once_and_replay_never_advances_revision(){
    let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let tmp=Temp(std::env::temp_dir().join(format!("bina-log-atomic-{}-{stamp}",std::process::id())));
    fs::create_dir(&tmp.0).unwrap();
    let fixture=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/event-log");
    for entry in fs::read_dir(fixture).unwrap(){
        let entry=entry.unwrap();
        if entry.file_type().unwrap().is_file(){fs::copy(entry.path(),tmp.0.join(entry.file_name())).unwrap();}
    }
    let decl=tmp.0.join("mall-log.bapp");let store=tmp.0.join("store");
    let request="00000000000000000000000000000001";
    ok(&decl,&store,&["init"],r#"{"result":"initialized"}"#);
    let before=state(&store);
    let path=tmp.0.join("reserve.bina");let original=fs::read_to_string(&path).unwrap();
    let needle="            1\n";assert_eq!(original.matches(needle).count(),1);
    fs::write(&path,original.replace(needle,"            let late:Bool=assert(false,\"late log failure\");\n            1\n")).unwrap();
    let denied=call(&decl,&store,&["reserve",request,"tea"]);
    assert!(!denied.status.success());assert!(String::from_utf8_lossy(&denied.stderr).contains("late log failure"));
    assert_eq!(state(&store),before);
    fs::write(&path,original).unwrap();
    ok(&decl,&store,&["reserve",request,"tea"],r#"{"result":"reserved"}"#);
    let committed=state(&store);assert_eq!(committed.0,before.0+1);assert!(committed.1>before.1&&committed.2>before.2);
    ok(&decl,&store,&["stock","tea"],r#"{"available":1}"#);
    ok(&decl,&store,&["replay","tea"],r#"{"available":1}"#);
    ok(&decl,&store,&["status",request],r#"{"sequence":1}"#);
    for _ in 0..2{
        ok(&decl,&store,&["next","zero"],r#"{"sequence":1}"#);
        ok(&decl,&store,&["read","one"],r#"{"result":"tea-reserved"}"#);
    }
    ok(&decl,&store,&["reserve",request,"tea"],r#"{"result":"already-reserved"}"#);
    ok(&decl,&store,&["reserve",request,"cup"],r#"{"result":"request-conflict"}"#);
    assert_eq!(state(&store),committed);
}
