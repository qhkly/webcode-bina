#[path = "support/unique_temp_dir.rs"]
mod unique_temp_dir;

use binary_storage::Store;
use std::{fs, path::PathBuf, process::{Command, Output}};

const V1: &str = r#"bapp 1
class Department
class DutyKind
class Employee dept:Department
objects Department research operations
objects DutyKind approve audit
object Employee alice dept=research
object Employee bob dept=research
object Employee carol dept=operations
collection employees Employee alice bob carol
op probe probe.bina Employee research employees:r - 0 result=0:no,1:yes
op old-probe query.bina Employee research,approve employees:r - 0 result=0:no,1:yes
"#;

const V2_ADD: &str = r#"relation holds-duty Employee DutyKind
op is-approver query.bina Employee research,approve,holds-duty employees:r - 0 result=0:no,1:yes
op has-duty related.bina Employee,DutyKind holds-duty employees:r - 0 result=0:no,1:yes
op give give.bina Employee,DutyKind holds-duty employees:w - 1 result=1:changed
op revoke revoke.bina Employee,DutyKind holds-duty employees:w - 1 result=1:changed
op fail fail.bina Employee,DutyKind holds-duty employees:w - 1 result=1:changed
op read-only give.bina Employee,DutyKind holds-duty employees:r - 0 result=1:changed
op bad-target give.bina Employee,Department holds-duty employees:w - 1 result=1:changed
op bad-owner give.bina Department,DutyKind holds-duty employees:w - 1 result=1:changed
op bad-field bypass.bina Employee,DutyKind holds-duty employees:w - 1 result=1:changed
"#;

const PROBE: &str = r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
fn main()->Int {if refs.get(refs.input(1),"dept")==refs.named("research"){1}else{0}}
"#;
const QUERY: &str = r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.related(owner:Ref,predicate:Ref,target:Ref)->Bool;
fn main()->Int {
  let person:Ref=refs.input(1);
  if refs.get(person,"dept")==refs.named("research") && refs.related(person,refs.named("holds-duty"),refs.named("approve")){1}else{0}
}
"#;
const RELATED: &str = r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.related(owner:Ref,predicate:Ref,target:Ref)->Bool;
fn main()->Int {if refs.related(refs.input(1),refs.named("holds-duty"),refs.input(2)){1}else{0}}
"#;
const GIVE: &str = r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.link(owner:Ref,predicate:Ref,target:Ref)->Bool;
import refs.related(owner:Ref,predicate:Ref,target:Ref)->Bool;
fn main()->Int {
  let changed:Bool=assert(refs.link(refs.input(1),refs.named("holds-duty"),refs.input(2)),"link failed");
  let visible:Bool=assert(refs.related(refs.input(1),refs.named("holds-duty"),refs.input(2)),"staged relation not visible");
  1
}
"#;
const REVOKE: &str = r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.unlink(owner:Ref,predicate:Ref,target:Ref)->Bool;
import refs.related(owner:Ref,predicate:Ref,target:Ref)->Bool;
fn main()->Int {
  let changed:Bool=assert(refs.unlink(refs.input(1),refs.named("holds-duty"),refs.input(2)),"unlink failed");
  let absent:Bool=assert(!refs.related(refs.input(1),refs.named("holds-duty"),refs.input(2)),"staged removal not visible");
  1
}
"#;
const FAIL: &str = r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.link(owner:Ref,predicate:Ref,target:Ref)->Bool;
fn main()->Int {
  let changed:Bool=assert(refs.link(refs.input(1),refs.named("holds-duty"),refs.input(2)),"link failed");
  let aborted:Bool=assert(false,"intentional rollback");
  1
}
"#;
const BYPASS: &str = r#"import refs.input(index:Int)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Int {let ok:Bool=assert(refs.set(refs.input(1),"holds-duty",refs.input(2)),"not a field");1}
"#;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = unique_temp_dir::create("bina-dynamic-category");
        for (name, source) in [
            ("v1.bapp", V1), ("probe.bina", PROBE), ("query.bina", QUERY),
            ("give.bina", GIVE), ("revoke.bina", REVOKE), ("fail.bina", FAIL),
            ("bypass.bina", BYPASS), ("related.bina", RELATED),
        ] {
            fs::write(root.join(name), source).unwrap();
        }
        fs::write(root.join("v2.bapp"), format!("{V1}{V2_ADD}")).unwrap();
        Self(root)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_bina")).current_dir(&self.0)
            .args(args).output().unwrap()
    }
    fn expect(&self, args: &[&str], result: &str) {
        let o = self.run(args);
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), result);
    }
    fn reject(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(!o.status.success(), "{args:?} accepted");
        String::from_utf8_lossy(&o.stderr).into_owned()
    }
    fn wal(&self) -> Vec<u8> {fs::read(self.0.join("store/wal/current.log")).unwrap()}
    fn store(&self) -> Store {Store::open(self.0.join("store")).unwrap()}
    fn classify(&self, expected: [&str; 3]) {
        for (person, value) in ["alice", "bob", "carol"].into_iter().zip(expected) {
            self.expect(&["app", "v2.bapp", "store", "is-approver", person],
                &format!(r#"{{"result":"{value}"}}"#));
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {let _ = fs::remove_dir_all(&self.0);}
}

#[test]
fn dynamic_category_follows_standalone_relations_across_evolution_and_reopen() {
    let f = Fixture::new();
    f.expect(&["app", "v1.bapp", "store", "init"], r#"{"result":"initialized"}"#);
    f.expect(&["app", "v1.bapp", "store", "probe", "alice"], r#"{"result":"yes"}"#);
    let (ids, links) = {
        let s = f.store();
        let labels = ["alice", "bob", "carol", "research", "operations", "approve", "Employee", "employees", "dept"];
        (labels.map(|name| s.symbols().resolve(name).unwrap()), s.graph().links().collect::<Vec<_>>())
    };
    let before_upgrade=f.wal();
    fs::write(f.0.join("collision.bapp"), format!("{V1}{}",V2_ADD.replace("relation holds-duty","relation dept"))).unwrap();
    f.reject(&["app-evolve","v1.bapp","collision.bapp","store"]);
    assert_eq!(f.wal(),before_upgrade);
    f.expect(&["app-evolve", "v1.bapp", "v2.bapp", "store"], r#"{"result":"evolved"}"#);
    let evolved=f.wal();
    fs::write(f.0.join("changed-type.bapp"), format!("{V1}{}",V2_ADD.replace("relation holds-duty Employee DutyKind","relation holds-duty Employee Department"))).unwrap();
    f.reject(&["app-evolve","v2.bapp","changed-type.bapp","store"]);
    f.reject(&["app-evolve","v2.bapp","v1.bapp","store"]);
    f.expect(&["app-evolve","v1.bapp","v2.bapp","store"],r#"{"result":"already-evolved"}"#);
    assert_eq!(f.wal(),evolved);
    // No approved-class declaration or copied category membership; existing
    // Employee schema and all identities/relations remain as they were.
    {
        let s = f.store();
        assert!(ids.iter().all(|&id| s.graph().node_exists(id)));
        assert!(links.iter().all(|&(a,b)| s.graph().exists(a,b)));
    }
    let predicate = f.store().symbols().resolve("holds-duty").unwrap();
    f.classify(["no","no","no"]);
    f.expect(&["app", "v2.bapp", "store", "give", "alice", "approve"], r#"{"result":"changed"}"#);
    f.classify(["yes","no","no"]);
    let gave = f.wal();
    f.expect(&["app", "v2.bapp", "store", "give", "alice", "approve"], r#"{"result":"changed"}"#);
    assert_eq!(f.wal(), gave, "repeated link is a successful no-op");
    f.expect(&["app", "v2.bapp", "store", "give", "bob", "approve"], r#"{"result":"changed"}"#);
    f.classify(["yes","yes","no"]);
    f.expect(&["app", "v2.bapp", "store", "give", "carol", "approve"], r#"{"result":"changed"}"#);
    f.classify(["yes","yes","no"]);
    // A standalone relation is a set of independent pairs, not a nullable
    // single-value property: withdrawing approval must not withdraw audit.
    f.expect(&["app", "v2.bapp", "store", "give", "alice", "audit"], r#"{"result":"changed"}"#);
    f.expect(&["app", "v2.bapp", "store", "has-duty", "alice", "audit"], r#"{"result":"yes"}"#);
    f.expect(&["app", "v2.bapp", "store", "revoke", "alice", "approve"], r#"{"result":"changed"}"#);
    f.expect(&["app", "v2.bapp", "store", "has-duty", "alice", "audit"], r#"{"result":"yes"}"#);
    f.classify(["no","yes","no"]);
    let before = f.wal();
    f.expect(&["app", "v2.bapp", "store", "revoke", "alice", "approve"], r#"{"result":"changed"}"#);
    assert_eq!(f.wal(), before, "unlink of absent relation is a successful no-op");
    assert!(f.reject(&["app", "v2.bapp", "store", "fail", "alice", "approve"]).contains("intentional rollback"));
    for args in [
        ["app", "v2.bapp", "store", "read-only", "alice", "approve"],
        ["app", "v2.bapp", "store", "bad-target", "alice", "research"],
        ["app", "v2.bapp", "store", "bad-owner", "research", "approve"],
        ["app", "v2.bapp", "store", "bad-field", "alice", "approve"],
    ] {f.reject(&args);}
    f.reject(&["app", "v2.bapp", "store", "old-probe", "alice"]);
    assert_eq!(f.wal(), before);
    f.classify(["no","yes","no"]);
    f.expect(&["app", "v2.bapp", "store", "probe", "alice"], r#"{"result":"yes"}"#);
    {
        let s = f.store();
        let labels = ["alice", "bob", "carol", "research", "operations", "approve", "Employee", "employees", "dept"];
        assert_eq!(labels.map(|name| s.symbols().resolve(name).unwrap()), ids);
        assert_eq!(s.symbols().resolve("holds-duty"), Some(predicate));
        assert!(links.iter().all(|&(a,b)| s.graph().exists(a,b)));
    }
}

#[test]
fn standalone_relations_also_work_in_a_fresh_application() {
    let f = Fixture::new();
    f.expect(&["app", "v2.bapp", "store", "init"], r#"{"result":"initialized"}"#);
    let predicate=f.store().symbols().resolve("holds-duty").unwrap();
    f.classify(["no","no","no"]);
    f.expect(&["app", "v2.bapp", "store", "give", "bob", "approve"], r#"{"result":"changed"}"#);
    f.classify(["no","yes","no"]);
    assert_eq!(f.store().symbols().resolve("holds-duty"), Some(predicate));
}
