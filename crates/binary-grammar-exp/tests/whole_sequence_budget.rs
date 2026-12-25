use binary_storage::Store;
use std::{fs, path::{Path, PathBuf}, process::Command, time::{SystemTime, UNIX_EPOCH}};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) { let _=fs::remove_dir_all(&self.0); }
}
fn call(store:&Path,args:&[&str],expected:&str){
    let decl=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/whole-text/text.bapp");
    let output=Command::new(env!("CARGO_BIN_EXE_bina")).arg("app").arg(decl).arg(store).args(args).output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(),expected);
}
fn counts(store:&Path)->(u64,usize,usize){
    let s=Store::open(store).unwrap();
    (s.commits(),s.graph().nodes().count(),s.graph().links().count())
}
fn wire(text:&str)->String{
    format!("text:{}",text.as_bytes().iter().map(|b|format!("{b:02x}")).collect::<String>())
}

#[test]
fn maximum_sequence_graph_write_bound_and_reused_chunk_effects_are_exact(){
    let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let tmp=Temp(std::env::temp_dir().join(format!("bina-sequence-budget-{}-{stamp}",std::process::id())));
    fs::create_dir(&tmp.0).unwrap();
    let store=tmp.0.join("store");
    call(&store,&["init"],r#"{"result":"initialized"}"#);
    let before=counts(&store);
    let first=(0..64).map(|i|char::from_u32(0x1f300+i).unwrap()).collect::<String>();
    assert_eq!(first.len(),256);
    let a=wire(&first);
    call(&store,&["add",&a],r#"{"result":"created"}"#);
    let after=counts(&store);
    assert_eq!(after.0-before.0,1);
    // 22 unique values: (5 nodes+45 edges) each;
    // one 23-field record: 97 nodes+241 edges.
    assert_eq!((after.1-before.1,after.2-before.2),(207,1231));
    assert_eq!((after.1+after.2)-(before.1+before.2),1438);
    call(&store,&["add",&a],r#"{"result":"already-present"}"#);
    assert_eq!(counts(&store),after);
    let mut second=first;
    second.pop();
    second.push(char::from_u32(0x1f340).unwrap());
    assert_eq!(second.len(),256);
    let b=wire(&second);
    call(&store,&["add",&b],r#"{"result":"created"}"#);
    let reuse=counts(&store);
    assert_eq!(reuse.0-after.0,1);
    assert_eq!((reuse.1-after.1,reuse.2-after.2),(102,286));
    assert_eq!((reuse.1+reuse.2)-(after.1+after.2),388);
    call(&store,&["add",&b],r#"{"result":"already-present"}"#);
    assert_eq!(counts(&store),reuse);
    call(&store,&["count","count-22"],r#"{"count":2}"#);
}
