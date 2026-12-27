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
        assert!(links
            .iter()
            .all(|edge| store.graph().links().any(|x| x == *edge)));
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

fn third_version(f: &Fixture) -> String {
    let source = upgraded()
        .replace("class Device held-by:Borrower condition:DeviceCondition",
            "class Region\nclass Depot area:Region\nclass Device held-by:Borrower condition:DeviceCondition location:Depot")
        .replace("objects Tag staff",
            "objects Tag staff\nobjects Region central east\nobject Depot home area=central\nobject Depot remote area=east\ndefault Device location home\ncollection depots Depot home remote")
        + "op inspect-location location.bina Device,Depot - equipment:r,depots:r - 0 matches\nop inspect-area area.bina Depot,Region - depots:r - 0 matches\nop move move.bina Device,Depot - equipment:w,depots:r - 1 updated\n";
    for (file, code) in [
        ("location.bina", CONDITION.replace("condition", "location")),
        ("area.bina", CONDITION.replace("condition", "area")),
        ("move.bina", MARK.replace("condition", "location")),
    ] {
        fs::write(f.0.join(file), code).unwrap();
    }
    fs::write(f.0.join("v3.bapp"), &source).unwrap();
    source
}
fn enter_second_version(f: &Fixture) {
    f.expect(
        &["app-evolve", "old.bapp", "new.bapp", "store"],
        r#"{"result":"evolved"}"#,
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
}
#[test]
fn consecutive_evolution_adds_related_entities_and_collections_without_replacing_data() {
    let f = Fixture::new();
    enter_second_version(&f);
    let source = third_version(&f);
    let (ids, links, commits) = {
        let store = f.store();
        let ids = ["camera", "projector", "alice", "damaged", "equipment"]
            .map(|label| store.symbols().resolve(label).unwrap());
        (
            ids,
            store.graph().links().collect::<Vec<_>>(),
            store.commits(),
        )
    };
    let before = fs::read(f.wal()).unwrap();
    let invalid = source.clone() + "collection old-tags Tag staff\n";
    fs::write(f.0.join("invalid-v3.bapp"), invalid).unwrap();
    f.reject(&["app-evolve", "new.bapp", "invalid-v3.bapp", "store"]);
    assert_eq!(fs::read(f.wal()).unwrap(), before);

    f.expect(
        &["app-evolve", "new.bapp", "v3.bapp", "store"],
        r#"{"result":"evolved"}"#,
    );
    {
        let store = f.store();
        assert_eq!(store.commits(), commits + 1);
        assert_eq!(
            ["camera", "projector", "alice", "damaged", "equipment"]
                .map(|label| store.symbols().resolve(label).unwrap()),
            ids
        );
        assert!(links
            .iter()
            .all(|edge| store.graph().links().any(|x| x == *edge)));
        for name in [
            "Depot", "Region", "depots", "home", "remote", "central", "east",
        ] {
            assert!(store.symbols().resolve(name).is_some(), "missing {name}");
        }
    }
    let after = fs::read(f.wal()).unwrap();
    f.expect(
        &["app-evolve", "new.bapp", "v3.bapp", "store"],
        r#"{"result":"already-evolved"}"#,
    );
    f.reject(&["app-evolve", "v3.bapp", "new.bapp", "store"]);
    assert_eq!(fs::read(f.wal()).unwrap(), after);
    f.expect(
        &["app", "v3.bapp", "store", "held", "camera", "alice"],
        r#"{"held":1}"#,
    );
    f.expect(
        &[
            "app",
            "v3.bapp",
            "store",
            "inspect-condition",
            "projector",
            "damaged",
        ],
        r#"{"matches":1}"#,
    );
    f.expect(
        &[
            "app",
            "v3.bapp",
            "store",
            "inspect-location",
            "camera",
            "home",
        ],
        r#"{"matches":1}"#,
    );
    f.expect(
        &["app", "v3.bapp", "store", "inspect-area", "remote", "east"],
        r#"{"matches":1}"#,
    );
    f.expect(
        &["app", "v3.bapp", "store", "move", "camera", "remote"],
        r#"{"updated":1}"#,
    );
    f.expect(
        &[
            "app",
            "v3.bapp",
            "store",
            "inspect-location",
            "camera",
            "remote",
        ],
        r#"{"matches":1}"#,
    );
    f.expect(
        &["app", "v3.bapp", "store", "held", "camera", "alice"],
        r#"{"held":1}"#,
    );
    f.reject(&["app", "new.bapp", "store", "held", "camera", "alice"]);
}

#[test]
fn torn_related_entity_evolution_restores_second_version_and_hides_new_graph() {
    let f = Fixture::new();
    enter_second_version(&f);
    third_version(&f);
    let before = fs::read(f.wal()).unwrap();
    f.expect(
        &["app-evolve", "new.bapp", "v3.bapp", "store"],
        r#"{"result":"evolved"}"#,
    );
    let after = fs::read(f.wal()).unwrap();
    assert!(after.len() > before.len() + 1);
    fs::OpenOptions::new()
        .write(true)
        .open(f.wal())
        .unwrap()
        .set_len((before.len() + (after.len() - before.len()) / 2) as u64)
        .unwrap();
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
            "projector",
            "damaged",
        ],
        r#"{"matches":1}"#,
    );
    assert_eq!(fs::read(f.wal()).unwrap(), before);
    {
        let store = f.store();
        for name in [
            "Depot", "Region", "depots", "home", "remote", "central", "east", "area", "location",
        ] {
            assert!(store.symbols().resolve(name).is_none(), "leaked {name}");
        }
    }
    f.reject(&[
        "app",
        "v3.bapp",
        "store",
        "inspect-location",
        "camera",
        "home",
    ]);
    f.expect(
        &["app-evolve", "new.bapp", "v3.bapp", "store"],
        r#"{"result":"evolved"}"#,
    );
    f.expect(
        &["app", "v3.bapp", "store", "inspect-area", "home", "central"],
        r#"{"matches":1}"#,
    );
}

#[test]
fn new_subgraph_can_reference_existing_values_without_new_fields_on_existing_classes() {
    let f = Fixture::new();
    let old_id = f.store().symbols().resolve("staff").unwrap();
    let next = OLD.to_owned() + "class Depot registered:Tag\nobject Depot home registered=staff\ncollection depots Depot home\nop inspect-registration registration.bina Depot,Tag - depots:r - 0 matches\n";
    fs::write(f.0.join("side.bapp"), next).unwrap();
    fs::write(
        f.0.join("registration.bina"),
        CONDITION.replace("condition", "registered"),
    )
    .unwrap();
    f.expect(
        &["app-evolve", "old.bapp", "side.bapp", "store"],
        r#"{"result":"evolved"}"#,
    );
    assert_eq!(f.store().symbols().resolve("staff"), Some(old_id));
    f.expect(
        &[
            "app",
            "side.bapp",
            "store",
            "inspect-registration",
            "home",
            "staff",
        ],
        r#"{"matches":1}"#,
    );
    f.expect(
        &["app", "side.bapp", "store", "held", "camera", "alice"],
        r#"{"held":1}"#,
    );
}

fn large_equipment(source: &str) -> String {
    equipment_at_scale(source, 500)
}
fn equipment_at_scale(source: &str, members: usize) -> String {
    let names: Vec<_> = (0..members-2).map(|i| format!("asset-{i:04}")).collect();
    let declarations: String = names
        .iter()
        .map(|n| format!("object Device {n} held-by=unheld\n"))
        .collect();
    source.replace(
        "collection equipment Device camera projector",
        &format!(
            "{declarations}collection equipment Device camera projector {}",
            names.join(" ")
        ),
    ) + "op count count.bina Borrower - equipment:r - 0 matching\n"
}

const SCALE_COUNT: &str = r#"import refs.input(index:Int)->Ref;
import refs.count(field:Bytes,value:Ref)->Int;
fn main()->Int {refs.count("held-by",refs.input(1))}"#;

#[test]
fn five_hundred_devices_activate_point_operations_and_evolve_through_three_versions() {
    let f = Fixture::new();
    fs::create_dir(f.0.join("large-store")).unwrap();
    let old = large_equipment(OLD);
    fs::write(f.0.join("count.bina"), SCALE_COUNT).unwrap();
    let points = "point borrow\npoint held\n";
    let second_points = "point inspect-condition\npoint mark-condition\n";
    let third_points = "point inspect-location\npoint inspect-area\npoint move\n";
    let third = third_version(&f);
    for (name, source) in [
        ("large-old.bapp", old.clone()),
        ("large-point.bapp", old + points),
        (
            "large-v2.bapp",
            large_equipment(&upgraded()) + points + second_points,
        ),
        (
            "large-v3.bapp",
            large_equipment(&third) + points + second_points + third_points,
        ),
    ] {
        fs::write(f.0.join(name), source).unwrap();
    }
    f.expect(
        &["app", "large-old.bapp", "large-store", "init"],
        r#"{"result":"initialized"}"#,
    );
    let wal = f.0.join("large-store/wal/current.log");
    // The old implementation exhausted the graph edge budget at this
    // scale. Full scope now succeeds without increasing any budgets.
    let start = std::time::Instant::now();
    f.expect(
        &["app", "large-old.bapp", "large-store", "borrow", "projector", "bob"],
        r#"{"result":"borrowed"}"#,
    );
    eprintln!("500 members, full-scope borrow: {:?}", start.elapsed());
    let start = std::time::Instant::now();
    f.expect(
        &["app", "large-old.bapp", "large-store", "count", "unheld"],
        r#"{"matching":499}"#,
    );
    eprintln!("500 members, full-scope count: {:?}", start.elapsed());
    f.expect(
        &["app", "large-old.bapp", "large-store", "count", "bob"],
        r#"{"matching":1}"#,
    );
    f.expect(
        &["app", "large-old.bapp", "large-store", "held", "projector", "bob"],
        r#"{"held":1}"#,
    );

    f.expect(
        &[
            "app-evolve",
            "large-old.bapp",
            "large-point.bapp",
            "large-store",
        ],
        r#"{"result":"evolved"}"#,
    );
    let after_point = fs::read(&wal).unwrap();
    f.reject(&[
        "app-evolve",
        "large-point.bapp",
        "large-old.bapp",
        "large-store",
    ]);
    assert_eq!(fs::read(&wal).unwrap(), after_point);
    f.expect(
        &[
            "app",
            "large-point.bapp",
            "large-store",
            "borrow",
            "camera",
            "alice",
        ],
        r#"{"result":"borrowed"}"#,
    );
    f.expect(
        &[
            "app-evolve",
            "large-point.bapp",
            "large-v2.bapp",
            "large-store",
        ],
        r#"{"result":"evolved"}"#,
    );
    f.expect(
        &[
            "app",
            "large-v2.bapp",
            "large-store",
            "mark-condition",
            "projector",
            "damaged",
        ],
        r#"{"updated":1}"#,
    );
    let before = fs::read(&wal).unwrap();
    f.expect(
        &[
            "app-evolve",
            "large-v2.bapp",
            "large-v3.bapp",
            "large-store",
        ],
        r#"{"result":"evolved"}"#,
    );
    assert!(fs::read(&wal).unwrap().starts_with(&before));
    f.expect(
        &[
            "app",
            "large-v3.bapp",
            "large-store",
            "held",
            "camera",
            "alice",
        ],
        r#"{"held":1}"#,
    );
    f.expect(
        &[
            "app",
            "large-v3.bapp",
            "large-store",
            "inspect-condition",
            "projector",
            "damaged",
        ],
        r#"{"matches":1}"#,
    );
    for device in ["camera", "projector", "asset-0249", "asset-0497"] {
        f.expect(
            &[
                "app",
                "large-v3.bapp",
                "large-store",
                "inspect-location",
                device,
                "home",
            ],
            r#"{"matches":1}"#,
        );
    }
    f.expect(
        &[
            "app",
            "large-v3.bapp",
            "large-store",
            "inspect-area",
            "remote",
            "east",
        ],
        r#"{"matches":1}"#,
    );
    f.expect(
        &[
            "app",
            "large-v3.bapp",
            "large-store",
            "move",
            "camera",
            "remote",
        ],
        r#"{"updated":1}"#,
    );
    f.expect(
        &[
            "app",
            "large-v3.bapp",
            "large-store",
            "inspect-location",
            "camera",
            "remote",
        ],
        r#"{"matches":1}"#,
    );
    let after = fs::read(&wal).unwrap();
    f.expect(
        &[
            "app-evolve",
            "large-v2.bapp",
            "large-v3.bapp",
            "large-store",
        ],
        r#"{"result":"already-evolved"}"#,
    );
    assert_eq!(fs::read(&wal).unwrap(), after);
}

#[test]
fn point_scope_preserves_full_queries_and_rejects_unselected_owners() {
    let f = Fixture::new();
    let app = OLD.to_owned() + "point held\nop peek peek.bina Device - equipment:r - 0 matches\npoint peek\nop count count.bina Borrower - equipment:r - 0 matching\nop point-count count.bina Borrower - equipment:r - 0 matching\npoint point-count\n";
    fs::write(f.0.join("point.bapp"), &app).unwrap();
    fs::write(
        f.0.join("peek.bina"),
        r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
fn main()->Int {if refs.named("projector")==refs.input(1){1}else{0}}"#,
    )
    .unwrap();
    fs::write(
        f.0.join("count.bina"),
        r#"import refs.input(index:Int)->Ref;
import refs.count(field:Bytes,value:Ref)->Int;
fn main()->Int {refs.count("held-by",refs.input(1))}"#,
    )
    .unwrap();
    f.expect(
        &["app-evolve", "old.bapp", "point.bapp", "store"],
        r#"{"result":"evolved"}"#,
    );
    f.expect(
        &["app", "point.bapp", "store", "count", "alice"],
        r#"{"matching":1}"#,
    );
    f.expect(
        &["app", "point.bapp", "store", "held", "camera", "alice"],
        r#"{"held":1}"#,
    );
    let before = fs::read(f.wal()).unwrap();
    let named = f.run(&["app", "point.bapp", "store", "peek", "camera"]);
    assert!(!named.status.success());
    assert!(String::from_utf8_lossy(&named.stderr).contains("ungranted semantic name"));
    let enumeration = f.run(&["app", "point.bapp", "store", "point-count", "alice"]);
    assert!(!enumeration.status.success());
    assert!(
        String::from_utf8_lossy(&enumeration.stderr).contains("point operation requires direct")
    );
    fs::write(f.0.join("held.bina"), MARK.replace("condition", "held-by")).unwrap();
    f.reject(&["app", "point.bapp", "store", "held", "camera", "bob"]);
    assert_eq!(fs::read(f.wal()).unwrap(), before);
    fs::write(f.0.join("held.bina"), HELD).unwrap();

    let outside = OLD.replace(
        "collection equipment Device camera projector",
        "object Device spare held-by=unheld\ncollection equipment Device camera projector",
    ) + "point held\n";
    fs::write(f.0.join("outside.bapp"), outside).unwrap();
    fs::create_dir(f.0.join("outside-store")).unwrap();
    f.expect(
        &["app", "outside.bapp", "outside-store", "init"],
        r#"{"result":"initialized"}"#,
    );
    let outside_wal = f.0.join("outside-store/wal/current.log");
    let before_outside = fs::read(&outside_wal).unwrap();
    f.reject(&[
        "app",
        "outside.bapp",
        "outside-store",
        "held",
        "spare",
        "alice",
    ]);
    assert_eq!(fs::read(outside_wal).unwrap(), before_outside);
}
