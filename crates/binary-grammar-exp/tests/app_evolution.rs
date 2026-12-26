use binary_storage::Store;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

const OLD: &str = r#"bapp 1
class Tag
class Borrower membership:Tag
class Device held-by:Borrower
objects Tag staff
object Borrower unheld membership=staff
object Borrower alice membership=staff
object Borrower bob membership=staff
object Device camera held-by=unheld
object Device projector held-by=unheld
collection borrowers Borrower unheld alice bob
collection equipment Device camera projector
op borrow borrow.bina Device,Borrower unheld borrowers:r,equipment:w - 1 result=0:unavailable,1:borrowed,2:already-held
op held held.bina Device,Borrower - borrowers:r,equipment:r - 0 held
"#;
const BORROW: &str = r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Int {
    let device:Ref=refs.input(1);
    let borrower:Ref=refs.input(2);
    let empty:Ref=refs.named("unheld");
    let holder:Ref=refs.get(device,"held-by");
    if borrower==empty {0} else {
        if holder==borrower {2} else {
            if holder==empty {
                if refs.set(device,"held-by",borrower) {1} else {0}
            } else {0}
        }
    }
}
"#;
const HELD: &str = r#"import refs.input(index:Int)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
fn main()->Int {if refs.get(refs.input(1),"held-by")==refs.input(2) {1}else{0}}
"#;
const CONDITION: &str = r#"import refs.input(index:Int)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
fn main()->Int {if refs.get(refs.input(1),"condition")==refs.input(2) {1}else{0}}
"#;
const MARK: &str = r#"import refs.input(index:Int)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Int {if refs.set(refs.input(1),"condition",refs.input(2)) {1}else{0}}
"#;

fn upgraded() -> String {
    OLD.replace("class Device held-by:Borrower", "class DeviceCondition\nclass Device held-by:Borrower condition:DeviceCondition")
        .replace("objects Tag staff", "objects Tag staff\nobjects DeviceCondition normal damaged\ndefault Device condition normal")
        .replace("borrow borrow.bina Device,Borrower unheld", "borrow borrow-new.bina Device,Borrower unheld,normal")
        .replace("2:already-held\n","2:already-held,4:damaged\n")
        + "op inspect-condition condition.bina Device,DeviceCondition - equipment:r - 0 matches\nop mark-condition mark.bina Device,DeviceCondition - equipment:w - 1 updated\n"
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("bina-app-evolution-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("store")).unwrap();
        for (file, source) in [
            ("old.bapp", OLD),
            ("borrow.bina", BORROW),
            ("held.bina", HELD),
            ("condition.bina", CONDITION),
            ("mark.bina", MARK),
        ] {
            fs::write(root.join(file), source).unwrap();
        }
        fs::write(root.join("new.bapp"), upgraded()).unwrap();
        let new_source = BORROW.replace("if borrower==empty {0}", "if refs.get(device,\"condition\")!=refs.named(\"normal\") {4} else { if borrower==empty {0}").replace("\n}\n","\n} }\n");
        fs::write(root.join("borrow-new.bina"), new_source).unwrap();
        let f = Self(root);
        f.expect(
            &["app", "old.bapp", "store", "init"],
            r#"{"result":"initialized"}"#,
        );
        f.expect(
            &["app", "old.bapp", "store", "borrow", "camera", "alice"],
            r#"{"result":"borrowed"}"#,
        );
        f
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_bina"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
    fn expect(&self, args: &[&str], expected: &str) {
        let result = self.run(args);
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }
    fn reject(&self, args: &[&str]) {
        let result = self.run(args);
        assert!(!result.status.success(), "{args:?} unexpectedly accepted");
    }
    fn wal(&self) -> PathBuf {
        self.0.join("store/wal/current.log")
    }
    fn store(&self) -> Store {
        Store::open(&self.0.join("store")).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn additive_field_preserves_real_existing_object_and_store() {
    let f = Fixture::new();
    let (camera, alice, links, commits) = {
        let store = f.store();
        (
            store.symbols().resolve("camera").unwrap(),
            store.symbols().resolve("alice").unwrap(),
            store.graph().links().collect::<Vec<_>>(),
            store.commits(),
        )
    };
    let original_wal = fs::read(f.wal()).unwrap();
    fs::write(
        f.0.join("missing-default.bapp"),
        upgraded().replace("default Device condition normal\n", ""),
    )
    .unwrap();
    f.reject(&["app-evolve", "old.bapp", "missing-default.bapp", "store"]);
    fs::write(
        f.0.join("changed-scope.bapp"),
        upgraded().replace("equipment:w - 1 result=", "equipment:w - 2 result="),
    )
    .unwrap();
    f.reject(&["app-evolve", "old.bapp", "changed-scope.bapp", "store"]);
    fs::write(
        f.0.join("wrong-old.bapp"),
        format!("{OLD}\n# another identity"),
    )
    .unwrap();
    f.reject(&["app-evolve", "wrong-old.bapp", "new.bapp", "store"]);
    assert_eq!(fs::read(f.wal()).unwrap(), original_wal);

    f.expect(
        &["app-evolve", "old.bapp", "new.bapp", "store"],
        r#"{"result":"evolved"}"#,
    );
    {
        let store = f.store();
        assert_eq!(store.symbols().resolve("camera"), Some(camera));
        assert_eq!(store.symbols().resolve("alice"), Some(alice));
        assert!(
            links
                .iter()
                .all(|edge| store.graph().links().any(|x| x == *edge))
        );
        assert_eq!(store.commits(), commits + 1);
    }
    let upgraded_wal = fs::read(f.wal()).unwrap();
    f.expect(
        &["app-evolve", "old.bapp", "new.bapp", "store"],
        r#"{"result":"already-evolved"}"#,
    );
    f.reject(&["app", "old.bapp", "store", "held", "camera", "alice"]);
    f.reject(&["app-evolve", "new.bapp", "old.bapp", "store"]);
    assert_eq!(fs::read(f.wal()).unwrap(), upgraded_wal);
    f.expect(
        &["app", "new.bapp", "store", "held", "camera", "alice"],
        r#"{"held":1}"#,
    );
    f.expect(
        &[
            "app",
            "new.bapp",
            "store",
            "inspect-condition",
            "camera",
            "normal",
        ],
        r#"{"matches":1}"#,
    );
    f.expect(
        &[
            "app",
            "new.bapp",
            "store",
            "inspect-condition",
            "projector",
            "normal",
        ],
        r#"{"matches":1}"#,
    );
    f.expect(
        &[
            "app",
            "new.bapp",
            "store",
            "mark-condition",
            "projector",
            "damaged",
        ],
        r#"{"updated":1}"#,
    );
    f.expect(
        &["app", "new.bapp", "store", "borrow", "projector", "bob"],
        r#"{"result":"damaged"}"#,
    );
    f.expect(
        &[
            "app",
            "new.bapp",
            "store",
            "inspect-condition",
            "projector",
            "damaged",
        ],
        r#"{"matches":1}"#,
    );
    f.expect(
        &["app", "new.bapp", "store", "held", "camera", "alice"],
        r#"{"held":1}"#,
    );
    f.reject(&["app", "old.bapp", "store", "held", "camera", "alice"]);
}

#[test]
fn torn_evolution_record_recovers_old_binding_and_facts() {
    let f = Fixture::new();
    let before = fs::read(f.wal()).unwrap();
    f.expect(
        &["app-evolve", "old.bapp", "new.bapp", "store"],
        r#"{"result":"evolved"}"#,
    );
    let after = fs::read(f.wal()).unwrap();
    assert!(after.len() > before.len() + 1);
    // Simulated torn WAL record, not a physical power-loss claim.
    fs::OpenOptions::new()
        .write(true)
        .open(f.wal())
        .unwrap()
        .set_len((before.len() + (after.len() - before.len()) / 2) as u64)
        .unwrap();
    f.expect(
        &["app", "old.bapp", "store", "held", "camera", "alice"],
        r#"{"held":1}"#,
    );
    f.reject(&[
        "app",
        "new.bapp",
        "store",
        "inspect-condition",
        "camera",
        "normal",
    ]);
    assert_eq!(fs::read(f.wal()).unwrap(), before);
    f.expect(
        &["app-evolve", "old.bapp", "new.bapp", "store"],
        r#"{"result":"evolved"}"#,
    );
    f.expect(
        &["app", "new.bapp", "store", "held", "camera", "alice"],
        r#"{"held":1}"#,
    );
}
