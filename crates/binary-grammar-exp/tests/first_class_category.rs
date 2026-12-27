// Red contract: category definitions are ordinary persistent identities
// created by the guest; no CLI-only operation or membership table.
#[path = "support/unique_temp_dir.rs"]
mod unique_temp_dir;
use binary_core::NodeId;
use binary_pattern::{
    kernel::{ROLE_CONDITION, ROLE_OBJECT, ROLE_PREDICATE, MARKER_STATEMENT},
    statement::decode_binding,
    visit::VisitLog,
};
use binary_storage::Store;
use std::{fs, path::PathBuf, process::{Command,Output}};

const BASE: &str = r#"bapp 1
class Department
class DutyKind
class Employee dept:Department
class InputText
class NameScope
class NamedThing category-name:InputText
objects Department research operations
objects DutyKind approve audit withheld
objects NameScope name-scope
object Employee alice dept=research
object Employee bob dept=research
object Employee carol dept=operations
object Employee private-person dept=research
collection employees Employee alice bob carol
collection private-employees Employee private-person
collection named NamedThing
text-domain names InputText name-scope
relation holds-duty Employee DutyKind
relation secret-duty Employee DutyKind
op register register.bina InputText - named:r named 0 result=1:created,2:exists
value-use register names 1 category-name
op name-probe name-probe.bina InputText - named:r - 0 result=0:no,1:yes
value-use name-probe names 0 -
op give give.bina Employee,DutyKind holds-duty employees:w - 1 result=1:changed
op revoke revoke.bina Employee,DutyKind holds-duty employees:w - 1 result=1:changed
"#;

const CATEGORY_OPS: &str = r#"op set-coverage coverage.bina Employee,Department - employees:w - 1 result=1:changed
op define-one define-one.bina InputText,InputText research,operations,approve,audit,holds-duty named:r,employees:r named 1 result=1:created,2:exists
value-use define-one names 1 category-name
op define-two define-two.bina InputText,InputText,InputText research,operations,approve,audit,holds-duty named:r,employees:r named 2 result=1:created,2:exists
value-use define-two names 1 category-name
op fail fail.bina InputText,InputText,InputText research,operations,approve,audit,holds-duty named:r,employees:r named 2 result=1:created,2:exists
value-use fail names 1 category-name
op matches matches.bina InputText,Employee research,operations,approve,audit,holds-duty named:r,employees:r - 0 result=0:no,1:yes
value-use matches names 0 -
op matches-without-duty matches.bina InputText,Employee research,operations,approve,audit named:r,employees:r - 0 result=0:no,1:yes
value-use matches-without-duty names 0 -
op short-budget define-two.bina InputText,InputText,InputText research,operations,approve,audit,holds-duty named:r,employees:r named 1 result=1:created,2:exists
value-use short-budget names 1 category-name
op redefine redefine.bina InputText,InputText research,operations,approve,audit,holds-duty named:r,employees:r - 1 result=1:created
value-use redefine names 0 -
"#;

const REGISTER: &str = r#"import keys.input(index:Int)->Bytes;
import keys.exists(value:Bytes)->Bool;
import keys.intern(value:Bytes)->Ref;
import refs.create(field:Bytes,value:Ref)->Ref;
fn main()->Int {
    let name:Bytes=keys.input(1);
    if keys.exists(name){2}else{
        let thing:Ref=refs.create("category-name",keys.intern(name));1
    }
}
"#;
const NAME_PROBE: &str = r#"import keys.input(index:Int)->Bytes;
import keys.exists(value:Bytes)->Bool;
import keys.lookup(value:Bytes)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
fn main()->Int {
    let name:Bytes=keys.input(1);
    if keys.exists(name){
        if refs.count(refs.named("category-name"),keys.lookup(name))==1{1}else{0}
    }else{0}
}
"#;
const GIVE: &str = r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.link(owner:Ref,predicate:Ref,target:Ref)->Bool;
fn main()->Int {
    let changed:Bool=assert(refs.link(refs.input(1),refs.named("holds-duty"),refs.input(2)),"link failed");1
}
"#;
const COVERAGE: &str = r#"import refs.input(index:Int)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Int {let ok:Bool=assert(refs.set(refs.input(1),"coverage",refs.input(2)),"coverage failed");1}
"#;
const REVOKE: &str = r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.unlink(owner:Ref,predicate:Ref,target:Ref)->Bool;
fn main()->Int {
    let changed:Bool=assert(refs.unlink(refs.input(1),refs.named("holds-duty"),refs.input(2)),"unlink failed");1
}
"#;

// The candidate API accepts an ordinary object reference plus a bounded,
// nonempty list of (predicate,visible target) Ref pairs. One/two are examples,
// not a fixed-size storage format. The generic wire parsing is ordinary Bina.
// No business predicate, target, or category name is selected in these files.
const DEFINE_COMMON: &str = r#"import keys.input(index:Int)->Bytes;
import keys.exists(value:Bytes)->Bool;
import keys.intern(value:Bytes)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.create(field:Bytes,value:Ref)->Ref;
fn separator(condition:Bytes)->Int {
    let at:Int=while i:Int=0; i<byte_len(condition) && byte_at(condition,i)!=61 {i+1};
    let valid:Bool=assert(at>0 && at+1<byte_len(condition),"expected predicate=target");
    at
}
fn predicate(condition:Bytes)->Ref {refs.named(byte_slice(condition,0,separator(condition)))}
fn target(condition:Bytes)->Ref {refs.named(byte_slice(condition,separator(condition)+1,byte_len(condition)))}
"#;
const DEFINE_ONE: &str = r#"import refs.define_category(category:Ref,p:Ref,t:Ref)->Bool;
fn main()->Int {
    let name:Bytes=keys.input(1);
    if keys.exists(name){2}else{
        let thing:Ref=refs.create("category-name",keys.intern(name));
        let condition:Bytes=keys.input(2);
        let ok:Bool=assert(refs.define_category(thing,predicate(condition),target(condition)),"define failed");
        1
    }
}
"#;
const DEFINE_TWO: &str = r#"import refs.define_category(category:Ref,p1:Ref,t1:Ref,p2:Ref,t2:Ref)->Bool;
fn main()->Int {
    let name:Bytes=keys.input(1);
    if keys.exists(name){2}else{
        let thing:Ref=refs.create("category-name",keys.intern(name));
        let a:Bytes=keys.input(2);
        let b:Bytes=keys.input(3);
        let ok:Bool=assert(refs.define_category(thing,predicate(a),target(a),predicate(b),target(b)),"define failed");
        1
    }
}
"#;
const REDEFINE: &str = r#"import keys.input(index:Int)->Bytes;
import keys.lookup(value:Bytes)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.find(field:Ref,value:Ref)->Ref;
import refs.define_category(category:Ref,p:Ref,t:Ref)->Bool;
fn main()->Int {
    let owner:Ref=refs.find(refs.named("category-name"),keys.lookup(keys.input(1)));
    let changed:Bool=assert(refs.define_category(owner,refs.named("holds-duty"),refs.named(keys.input(2))),"redefine failed");
    1
}
"#;
const MATCHES: &str = r#"import keys.input(index:Int)->Bytes;
import keys.lookup(value:Bytes)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.find(field:Ref,value:Ref)->Ref;
import refs.input(index:Int)->Ref;
import refs.category_matches(category:Ref,subject:Ref)->Bool;
fn main()->Int {
    let category:Ref=refs.find(refs.named("category-name"),keys.lookup(keys.input(1)));
    if refs.category_matches(category,refs.input(1)){1}else{0}
}
"#;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p=unique_temp_dir::create("bina-first-class-category");
        for (file,content) in [
            ("baseline.bapp",BASE),("register.bina",REGISTER),("name-probe.bina",NAME_PROBE),
            ("give.bina",GIVE),("revoke.bina",REVOKE),("matches.bina",MATCHES),("coverage.bina",COVERAGE),("redefine.bina",REDEFINE),
        ] {fs::write(p.join(file),content).unwrap();}
        // Existing employees acquire the logical shared default during evolution;
        // the category reader must not treat an absent physical field as absent.
        let evolved=BASE.replace("class Employee dept:Department",
            "class Employee dept:Department coverage:Department\ndefault Employee coverage research");
        fs::write(p.join("category.bapp"),format!("{evolved}{CATEGORY_OPS}")).unwrap();
        // Keep imports before functions. The generic function bodies are identical
        // for every name and pair supplied in a real app-current invocation.
        let source=|tail:&str| {
            let at=tail.find('\n').unwrap()+1;
            format!("{}{DEFINE_COMMON}{}",&tail[..at],&tail[at..])
        };
        fs::write(p.join("define-one.bina"),source(DEFINE_ONE)).unwrap();
        fs::write(p.join("define-two.bina"),source(DEFINE_TWO)).unwrap();
        fs::write(p.join("fail.bina"),source(&DEFINE_TWO.replace("        1\n","        let abort:Bool=assert(false,\"intentional rollback\");\n        1\n"))).unwrap();
        Self(p)
    }
    fn run(&self,args:&[&str])->Output {
        Command::new(env!("CARGO_BIN_EXE_bina")).current_dir(&self.0).args(args).output().unwrap()
    }
    fn expect(&self,args:&[&str],result:&str) {
        let o=self.run(args);assert!(o.status.success(),"{args:?}: {}",String::from_utf8_lossy(&o.stderr));
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(),result);
    }
    fn reject(&self,args:&[&str])->String {
        let o=self.run(args);assert!(!o.status.success(),"{args:?} accepted");
        String::from_utf8_lossy(&o.stderr).into_owned()
    }
    fn raw(&self,op:&str,args:&[&str],expected:&str) {
        let mut cmd=vec!["app-current","store",op,"--raw-text","category.bapp","--"];
        cmd.extend_from_slice(args);
        self.expect(&cmd,expected);
    }
    fn reject_raw(&self,op:&str,args:&[&str])->String {
        let mut cmd=vec!["app-current","store",op,"--raw-text","category.bapp","--"];
        cmd.extend_from_slice(args);
        self.reject(&cmd)
    }
    fn members(&self)->Vec<NodeId> {
        let s=Store::open(self.0.join("store")).unwrap();
        s.graph().outgoing(s.symbols().resolve("named").unwrap())
    }
    fn wal(&self)->Vec<u8>{fs::read(self.0.join("store/wal/current.log")).unwrap()}
    fn expect_category(&self,name:&str,expected:[&str;3]){
        let before=self.wal();
        for (person,result) in ["alice","bob","carol"].into_iter().zip(expected){
            self.raw("matches",&[name,person],&format!(r#"{{"result":"{result}"}}"#));
        }
        assert_eq!(self.wal(),before,"query must not materialize memberships");
    }
    fn definition(&self,id:NodeId)->Vec<(NodeId,NodeId)> {
        let s=Store::open(self.0.join("store")).unwrap();
        let graph=s.graph();
        let mut visit=VisitLog::new();
        let mut terms=Vec::new();
        // Ordinary app object facts point TO the object via subject bindings.
        // Its only direct outward structure here is category-condition binding.
        // A descriptor is not a statement about an actual member.
        for binding in graph.outgoing(id) {
            let condition=decode_binding(graph,binding,&mut visit).expect("condition binding");
            assert_eq!(condition.role,ROLE_CONDITION);
            assert!(!graph.exists(condition.value,MARKER_STATEMENT));
            let mut predicate=None;let mut target=None;
            for term in graph.outgoing(condition.value){
                let part=decode_binding(graph,term,&mut visit).expect("condition pattern binding");
                match part.role {
                    ROLE_PREDICATE=>assert!(predicate.replace(part.value).is_none()),
                    ROLE_OBJECT=>assert!(target.replace(part.value).is_none()),
                    _=>panic!("unexpected condition role"),
                }
            }
            terms.push((predicate.unwrap(),target.unwrap()));
        }
        terms.sort_unstable();terms
    }
}
impl Drop for Fixture {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}

#[test]
fn existing_named_identity_and_standalone_relationship_are_real_primitives() {
    let f=Fixture::new();
    f.expect(&["app","baseline.bapp","store","init"], r#"{"result":"initialized"}"#);
    f.expect(&["app-current","store","register","--raw-text","baseline.bapp","--","任意名称"],r#"{"result":"created"}"#);
    let before=f.members();
    f.expect(&["app-current","store","name-probe","--raw-text","baseline.bapp","--","任意名称"],r#"{"result":"yes"}"#);
    f.expect(&["app-current","store","register","--raw-text","baseline.bapp","--","任意名称"],r#"{"result":"exists"}"#);
    f.expect(&["app","baseline.bapp","store","give","alice","approve"],r#"{"result":"changed"}"#);
    assert_eq!(f.members(),before);
}

#[test]
fn create_named_condition_categories_and_query_by_identity_after_reopen() {
    let f=Fixture::new();
    f.expect(&["app","baseline.bapp","store","init"],r#"{"result":"initialized"}"#);
    let employee_ids={
        let s=Store::open(f.0.join("store")).unwrap();
        ["alice","bob","carol","private-person"].map(|n|s.symbols().resolve(n).unwrap())
    };
    f.expect(&["app-evolve","baseline.bapp","category.bapp","store","--shared-defaults"],r#"{"result":"evolved"}"#);
    for (person,duty) in [("alice","approve"),("alice","audit"),("bob","approve"),("carol","audit")]{
        f.expect(&["app","category.bapp","store","give",person,duty],r#"{"result":"changed"}"#);
    }
    f.raw("define-two",&["研发审批","dept=research","holds-duty=approve"],r#"{"result":"created"}"#);
    let a=f.members()[0];
    f.raw("define-one",&["审计职责","holds-duty=audit"],r#"{"result":"created"}"#);
    let b=*f.members().iter().find(|&&id|id!=a).unwrap();
    f.raw("define-two",&["运营审计","dept=operations","holds-duty=audit"],r#"{"result":"created"}"#);
    let c=*f.members().iter().find(|&&id|id!=a&&id!=b).unwrap();
    f.raw("define-one",&["覆盖范围","coverage=research"],r#"{"result":"created"}"#);
    let d=*f.members().iter().find(|&&id|id!=a&&id!=b&&id!=c).unwrap();
    let initial_members=f.members();
    let initial_wal=f.wal();
    f.raw("define-one",&["研发审批","holds-duty=audit"],r#"{"result":"exists"}"#);
    assert_eq!(f.wal(),initial_wal,"same name must not silently redefine a category");
    let initial_defs=[a,b,c,d].map(|id|f.definition(id));
    assert_eq!(initial_defs.iter().map(Vec::len).collect::<Vec<_>>(),vec![2,1,2,1]);
    {
        let s=Store::open(f.0.join("store")).unwrap();
        let sym=|n|s.symbols().resolve(n).unwrap();
        let mut a_expected=vec![(sym("dept"),sym("research")),(sym("holds-duty"),sym("approve"))];a_expected.sort_unstable();
        assert_eq!(initial_defs[0],a_expected);
        assert_eq!(initial_defs[1],vec![(sym("holds-duty"),sym("audit"))]);
    }
    // The generic Bina match operation resolves a category name to the
    // existing ordinary Ref; the runtime receives that identity, not its name.
    f.expect_category("研发审批",["yes","yes","no"]);
    f.expect_category("审计职责",["yes","no","yes"]);
    f.expect_category("运营审计",["no","no","yes"]);
    f.expect_category("覆盖范围",["yes","yes","yes"]);
    f.expect(&["app","category.bapp","store","set-coverage","bob","operations"],r#"{"result":"changed"}"#);
    f.expect_category("覆盖范围",["yes","no","yes"]);
    f.expect(&["app","category.bapp","store","revoke","alice","approve"],r#"{"result":"changed"}"#);
    f.expect_category("研发审批",["no","yes","no"]);
    f.expect_category("审计职责",["yes","no","yes"]);
    f.expect_category("运营审计",["no","no","yes"]);
    // A name without a definition is not a wildcard category.
    f.raw("register",&["普通事物"],r#"{"result":"created"}"#);
    let registered=f.members();
    let before=f.wal();
    f.reject_raw("matches",&["普通事物","alice"]);
    f.reject_raw("matches",&["研发审批","private-person"]);
    // Conditions do not grant authority to read their predicate from a new
    // operation, but a field-only category still works in that same scope.
    f.reject_raw("matches-without-duty",&["研发审批","bob"]);
    f.raw("matches-without-duty",&["覆盖范围","alice"],r#"{"result":"yes"}"#);
    assert!(f.reject_raw("short-budget",&["预算不足","dept=research","holds-duty=approve"]).contains("reference write budget"));
    assert!(f.reject_raw("redefine",&["研发审批","audit"]).contains("newly created durable object"));
    f.reject_raw("define-one",&["错类型","dept=approve"]);
    f.reject_raw("define-one",&["未获授权","secret-duty=approve"]);
    f.reject_raw("define-one",&["不可达目标","holds-duty=withheld"]);
    f.reject_raw("define-one",&["错误格式","dept"]);
    assert!(f.reject_raw("fail",&["失败回滚","dept=research","holds-duty=approve"]).contains("intentional rollback"));
    assert_eq!(f.wal(),before);
    assert_eq!(f.members(),registered);
    assert!(initial_members.iter().all(|id|registered.contains(id)));
    assert_eq!([a,b,c,d].map(|id|f.definition(id)),initial_defs);
    {
        let s=Store::open(f.0.join("store")).unwrap();
        assert_eq!(["alice","bob","carol","private-person"].map(|n|s.symbols().resolve(n).unwrap()),employee_ids);
    }
    f.expect_category("研发审批",["no","yes","no"]);
    f.expect_category("审计职责",["yes","no","yes"]);
    f.expect_category("覆盖范围",["yes","no","yes"]);
}
