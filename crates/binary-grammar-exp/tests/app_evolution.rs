#[path = "support/unique_temp_dir.rs"]
mod unique_temp_dir;

#[test]
fn concurrent_fixtures_with_identical_timestamps_own_distinct_directories() {
    unique_temp_dir::concurrent_fixtures_with_identical_timestamps_own_distinct_directories();
}
use binary_storage::Store;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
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
        let root = unique_temp_dir::create("bina-app-evolution");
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

fn dynamic_batch_program(count: usize) -> String {
    let mut source = "import refs.input(index:Int)->Ref; import refs.create(field:Bytes,value:Ref)->Ref; fn main()->Int {let value:Ref=refs.input(1);".to_owned();
    for n in 0..count {
        source.push_str(&format!("let item{n}:Ref=refs.create(\"condition\",value);"));
    }
    source.push_str(&format!("{count}}}"));
    source
}

const DYNAMIC_DATA: &str = "bapp 1\nclass DeviceCondition\nclass Device condition:DeviceCondition\nobjects DeviceCondition good bad\ncollection equipment Device\nop append append.bina DeviceCondition - equipment:r equipment:64 0 created\npoint append\nop count count-dynamic.bina DeviceCondition - equipment:r - 0 matching\n";

#[test]
fn dynamic_point_constructor_grows_data_without_source_declarations() {
    let f = Fixture::new();
    fs::create_dir(f.0.join("dynamic-store")).unwrap();
    fs::write(f.0.join("dynamic.bapp"), DYNAMIC_DATA).unwrap();
    fs::write(f.0.join("append.bina"), dynamic_batch_program(64)).unwrap();
    fs::write(f.0.join("count-dynamic.bina"), SCALE_COUNT.replace("held-by","condition")).unwrap();
    f.expect(&["app","dynamic.bapp","dynamic-store","init"],r#"{"result":"initialized"}"#);
    let started=std::time::Instant::now();
    for _ in 0..16 {
        f.expect(&["app","dynamic.bapp","dynamic-store","append","good"],r#"{"created":64}"#);
    }
    eprintln!("1024 dynamic devices through point constructor: {:?}",started.elapsed());
    let wal=f.0.join("dynamic-store/wal/current.log");
    let before=fs::read(&wal).unwrap();
    let (root, first);
    {
        let store=Store::open(&f.0.join("dynamic-store")).unwrap();
        root=store.symbols().resolve("equipment").unwrap();
        assert_eq!(store.graph().out_degree(root),1024);
        first=store.graph().outgoing(root)[0];
        assert_eq!(store.commits(),17);
    }
    assert_eq!(fs::read_to_string(f.0.join("dynamic.bapp")).unwrap(),DYNAMIC_DATA);
    fs::write(f.0.join("append.bina"), dynamic_batch_program(65)).unwrap();
    f.reject(&["app","dynamic.bapp","dynamic-store","append","good"]);
    assert_eq!(fs::read(&wal).unwrap(),before);
    {
        let store=Store::open(&f.0.join("dynamic-store")).unwrap();
        assert_eq!(store.graph().outgoing(root)[0],first);
        assert_eq!(store.graph().out_degree(root),1024);
    }
}

fn dynamic_evolution_sources(f:&Fixture){
    fs::write(f.0.join("dynamic-v1.bapp"),DYNAMIC_DATA).unwrap();
    let v2=DYNAMIC_DATA.replace("class Device condition:DeviceCondition",
        "class DepotLocation\nclass Device condition:DeviceCondition location:DepotLocation")
        .replace("objects DeviceCondition good bad","objects DeviceCondition good bad\nobjects DepotLocation home remote\ndefault Device location home")
        .replace("append append.bina DeviceCondition -","append append-v2.bina DeviceCondition home")
        +"op location-count location-count.bina DepotLocation - equipment:r - 0 matching\n";
    fs::write(f.0.join("dynamic-v2.bapp"),v2).unwrap();
    fs::write(f.0.join("append.bina"),dynamic_batch_program(64)).unwrap();
    let new_program=dynamic_batch_program(64)
        .replace("import refs.create(field:Bytes,value:Ref)->Ref;","import refs.create(field:Bytes,value:Ref,field2:Bytes,value2:Ref)->Ref;")
        .replace("refs.create(\"condition\",value)","refs.create(\"condition\",value,\"location\",refs.input(2))");
    fs::write(f.0.join("append-v2.bina"),new_program).unwrap();
    fs::write(f.0.join("count-dynamic.bina"),SCALE_COUNT.replace("held-by","condition")).unwrap();
    fs::write(f.0.join("location-count.bina"),SCALE_COUNT.replace("held-by","location")).unwrap();
}

fn dynamic_seed_session(f:&Fixture,dir:&str,batches:usize){
    use std::io::Write;
    use std::process::Stdio;
    fs::create_dir(f.0.join(dir)).unwrap();
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).current_dir(&f.0)
        .args(["app-session","dynamic-v1.bapp",dir])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let script="init\n".to_owned()+&"append good\n".repeat(batches-1)+"append bad\nquit\n";
    child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    let output=child.wait_with_output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8(output.stdout).unwrap().lines().filter(|l|*l==r#"{"created":64}"#).count(),batches);
}

#[test]
fn evolve_live_dynamic_instances_not_source_seeds_and_keep_atomic_budget(){
    let f=Fixture::new();
    dynamic_evolution_sources(&f);
    dynamic_seed_session(&f,"dynamic-evolve",16);
    let (ids,edges,revision);
    {
        let store=Store::open(&f.0.join("dynamic-evolve")).unwrap();
        ids=store.graph().outgoing(store.symbols().resolve("equipment").unwrap());
        edges=store.graph().links().collect::<std::collections::BTreeSet<_>>();
        revision=store.commits();
        assert_eq!(ids.len(),1024);
    }
    let started=std::time::Instant::now();
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","dynamic-evolve"],r#"{"result":"evolved"}"#);
    eprintln!("1024 live instances additive field: {:?}",started.elapsed());
    {
        let store=Store::open(&f.0.join("dynamic-evolve")).unwrap();
        assert_eq!(store.graph().outgoing(store.symbols().resolve("equipment").unwrap()),ids);
        let new_edges=store.graph().links().collect::<std::collections::BTreeSet<_>>();
        assert!(edges.is_subset(&new_edges));
        assert_eq!(store.commits(),revision+1);
    }
    for (op,arg,expected) in [
        ("count","good",r#"{"matching":960}"#),
        ("count","bad",r#"{"matching":64}"#),
        ("location-count","home",r#"{"matching":1024}"#),
        ("location-count","remote",r#"{"matching":0}"#),
    ]{f.expect(&["app","dynamic-v2.bapp","dynamic-evolve",op,arg],expected);}
    let wal=f.0.join("dynamic-evolve/wal/current.log");
    let upgraded=fs::read(&wal).unwrap();
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","dynamic-evolve"],r#"{"result":"already-evolved"}"#);
    assert_eq!(fs::read(&wal).unwrap(),upgraded);
    f.reject(&["app","dynamic-v1.bapp","dynamic-evolve","count","good"]);
    f.expect(&["app","dynamic-v2.bapp","dynamic-evolve","append","bad"],r#"{"created":64}"#);
    f.expect(&["app","dynamic-v2.bapp","dynamic-evolve","location-count","home"],r#"{"matching":1088}"#);
    f.expect(&["app","dynamic-v2.bapp","dynamic-evolve","count","bad"],r#"{"matching":128}"#);

    // Actual dynamic cardinality, not source seed count, controls the
    // original bounded atomic default-materialization budget.
    dynamic_seed_session(&f,"dynamic-over-budget",17);
    let wal=f.0.join("dynamic-over-budget/wal/current.log");
    let before=fs::read(&wal).unwrap();
    let fail=f.run(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","dynamic-over-budget"]);
    assert!(!fail.status.success());
    assert!(String::from_utf8_lossy(&fail.stderr).contains("evolution live default budget"));
    assert_eq!(fs::read(&wal).unwrap(),before);
    f.expect(&["app","dynamic-v1.bapp","dynamic-over-budget","count","good"],r#"{"matching":1024}"#);
}

#[test]
fn torn_dynamic_upgrade_recovers_live_instances_and_old_declaration(){
    let f=Fixture::new();
    dynamic_evolution_sources(&f);
    dynamic_seed_session(&f,"dynamic-torn",2);
    let wal=f.0.join("dynamic-torn/wal/current.log");
    let before=fs::read(&wal).unwrap();
    let members={
        let store=Store::open(&f.0.join("dynamic-torn")).unwrap();
        store.graph().outgoing(store.symbols().resolve("equipment").unwrap())
    };
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","dynamic-torn"],r#"{"result":"evolved"}"#);
    let after=fs::read(&wal).unwrap();
    fs::OpenOptions::new().write(true).open(&wal).unwrap()
        .set_len((before.len()+(after.len()-before.len())/2) as u64).unwrap();
    f.expect(&["app","dynamic-v1.bapp","dynamic-torn","count","good"],r#"{"matching":64}"#);
    f.expect(&["app","dynamic-v1.bapp","dynamic-torn","count","bad"],r#"{"matching":64}"#);
    f.reject(&["app","dynamic-v2.bapp","dynamic-torn","location-count","home"]);
    assert_eq!(fs::read(&wal).unwrap(),before);
    {
        let store=Store::open(&f.0.join("dynamic-torn")).unwrap();
        assert_eq!(store.graph().outgoing(store.symbols().resolve("equipment").unwrap()),members);
        assert!(store.symbols().resolve("location").is_none());
    }
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","dynamic-torn"],r#"{"result":"evolved"}"#);
    f.expect(&["app","dynamic-v2.bapp","dynamic-torn","location-count","home"],r#"{"matching":128}"#);
}

#[test]
fn evolution_rejects_ambiguous_live_nominal_relation(){
    use binary_grammar_exp::{grammar::FactSpec,persist};
    let f=Fixture::new();
    dynamic_evolution_sources(&f);
    dynamic_seed_session(&f,"dynamic-invalid",1);
    let wal=f.0.join("dynamic-invalid/wal/current.log");
    {
        let mut store=Store::open(&f.0.join("dynamic-invalid")).unwrap();
        let id=|s:&str|store.symbols().resolve(s).unwrap();
        let root=id("equipment");
        let owner=store.graph().outgoing(root)[0];
        let mut world=persist::load(&store).unwrap();
        // Duplicate nominal fact on a runtime-created object.
        world.assert_fact_raw(FactSpec::new(owner,id("instance-of"),id("Device")));
        persist::sync(&mut store,&world).unwrap();
    }
    let before=fs::read(&wal).unwrap();
    let failed=f.run(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","dynamic-invalid"]);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("ambiguous live instance class"));
    assert_eq!(fs::read(&wal).unwrap(),before);
}

#[test]
fn shared_default_evolution_upgrades_ten_thousand_without_per_row_facts(){
    use binary_grammar_exp::{persist,grammar::decode_fact,typed_reference_io::{inspect_property,Vocabulary}};
    use binary_pattern::kernel::{ROLE_SUBJECT,ROLE_PREDICATE};
    let f=Fixture::new();
    dynamic_evolution_sources(&f);
    let v1=fs::read_to_string(f.0.join("dynamic-v1.bapp")).unwrap()
        .replace("collection equipment Device\n","object Device camera condition=good\ncollection equipment Device camera\n")
        +"op append15 append15.bina DeviceCondition - equipment:r equipment:15 0 created\npoint append15\n";
    let v2=fs::read_to_string(f.0.join("dynamic-v2.bapp")).unwrap()
        .replace("collection equipment Device\n","object Device camera condition=good location=home\ncollection equipment Device camera\n")
        +"op append15 append15-v2.bina DeviceCondition home equipment:r equipment:15 0 created\npoint append15\nop inspect-location inspect-location.bina Device,DepotLocation - equipment:r - 0 matches\npoint inspect-location\nop move move-location.bina Device,DepotLocation - equipment:w - 1 changed\npoint move\nop create-reset create-reset.bina DeviceCondition home,remote equipment:r equipment 1 created\npoint create-reset\n";
    fs::write(f.0.join("dynamic-v1.bapp"),v1).unwrap();
    fs::write(f.0.join("dynamic-v2.bapp"),v2).unwrap();
    fs::write(f.0.join("append15.bina"),dynamic_batch_program(15)).unwrap();
    fs::write(f.0.join("append15-v2.bina"),dynamic_batch_program(15)
        .replace("import refs.create(field:Bytes,value:Ref)->Ref;","import refs.create(field:Bytes,value:Ref,field2:Bytes,value2:Ref)->Ref;")
        .replace("refs.create(\"condition\",value)","refs.create(\"condition\",value,\"location\",refs.input(2))")).unwrap();
    fs::write(f.0.join("inspect-location.bina"),HELD.replace("held-by","location")).unwrap();
    fs::write(f.0.join("move-location.bina"),MARK.replace("condition","location")).unwrap();
    fs::write(f.0.join("create-reset.bina"),r#"import refs.input(index:Int)->Ref;
import refs.create(field:Bytes,value:Ref,field2:Bytes,value2:Ref)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Int {let item:Ref=refs.create("condition",refs.input(1),"location",refs.input(3));if refs.set(item,"location",refs.input(2)){1}else{0}}"#).unwrap();

    // Same schema, same field default, small physical control and shared control.
    dynamic_seed_session(&f,"physical-control",2);
    dynamic_seed_session(&f,"shared-control",2);
    let physical_wal=f.0.join("physical-control/wal/current.log");
    let shared_wal=f.0.join("shared-control/wal/current.log");
    let physical_before=fs::metadata(&physical_wal).unwrap().len();
    let shared_before=fs::metadata(&shared_wal).unwrap().len();
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","physical-control"],r#"{"result":"evolved"}"#);
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","shared-control","--shared-defaults"],r#"{"result":"evolved"}"#);
    let physical_bytes=fs::metadata(&physical_wal).unwrap().len()-physical_before;
    let shared_bytes=fs::metadata(&shared_wal).unwrap().len()-shared_before;
    eprintln!("129 members identical schema: materialized WAL {physical_bytes} B, shared WAL {shared_bytes} B");
    assert!(shared_bytes<physical_bytes/4);
    f.expect(&["app","dynamic-v2.bapp","shared-control","location-count","home"],r#"{"matching":129}"#);
    f.expect(&["app","dynamic-v2.bapp","physical-control","location-count","home"],r#"{"matching":129}"#);
    f.expect(&["app","dynamic-v2.bapp","shared-control","create-reset","good"],r#"{"created":1}"#);
    f.expect(&["app","dynamic-v2.bapp","shared-control","location-count","home"],r#"{"matching":130}"#);
    {
        let store=Store::open(&f.0.join("shared-control")).unwrap();
        let world=persist::load(&store).unwrap();
        assert!(world.statements_with_role(store.symbols().resolve("location").unwrap(),ROLE_PREDICATE).is_empty());
    }

    dynamic_seed_session(&f,"shared-large",156);
    f.expect(&["app","dynamic-v1.bapp","shared-large","append15","good"],r#"{"created":15}"#);
    let wal=f.0.join("shared-large/wal/current.log");
    let before=fs::read(&wal).unwrap();
    let (members,old_edges,old_nodes,revision)={
        let store=Store::open(&f.0.join("shared-large")).unwrap();
        let root=store.symbols().resolve("equipment").unwrap();
        (store.graph().outgoing(root),store.graph().links().collect::<std::collections::BTreeSet<_>>(),store.graph().node_count(),store.commits())
    };
    assert_eq!(members.len(),10000);
    f.reject(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","shared-large"]);
    assert_eq!(fs::read(&wal).unwrap(),before);
    let start=std::time::Instant::now();
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","shared-large","--shared-defaults"],r#"{"result":"evolved"}"#);
    let shared_large_bytes=fs::metadata(&wal).unwrap().len()-before.len() as u64;
    eprintln!("10000 members shared default: {:?}, WAL {shared_large_bytes} B",start.elapsed());
    assert!(shared_large_bytes<shared_bytes+128);
    {
        let store=Store::open(&f.0.join("shared-large")).unwrap();
        let id=|s:&str|store.symbols().resolve(s).unwrap();
        assert_eq!(store.commits(),revision+1);
        assert_eq!(store.graph().outgoing(id("equipment")),members);
        assert!(old_edges.is_subset(&store.graph().links().collect()));
        assert!(store.graph().node_count()-old_nodes<64);
        let world=persist::load(&store).unwrap();
        let field=id("location");
        assert!(world.statements_with_role(field,ROLE_PREDICATE).is_empty());
        let defaults=world.statements_with_role(field,ROLE_SUBJECT).into_iter()
            .map(|s|decode_fact(&world.graph,s).unwrap())
            .filter(|f|f.predicate==id("bapp-field-default-v1")).collect::<Vec<_>>();
        assert_eq!(defaults.len(),1);
        assert_eq!(defaults[0].object,id("home"));
        let vocab=Vocabulary{instance_of:id("instance-of"),has_field:id("has-field"),value_type:id("value-type")};
        for owner in [members[0],members[4999],members[9999]]{
            assert_eq!(inspect_property(&store,store.commits(),vocab,owner,field,262144).unwrap().value,id("home"));
        }
    }
    let evolved=fs::read(&wal).unwrap();
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","shared-large","--shared-defaults"],r#"{"result":"already-evolved"}"#);
    f.reject(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","shared-large"]);
    f.expect(&["app","dynamic-v2.bapp","shared-large","inspect-location","camera","home"],r#"{"matches":1}"#);
    let start=std::time::Instant::now();
    f.expect(&["app","dynamic-v2.bapp","shared-large","location-count","home"],r#"{"matching":10000}"#);
    eprintln!("10000 members shared-default count: {:?}",start.elapsed());
    f.expect(&["app","dynamic-v2.bapp","shared-large","location-count","remote"],r#"{"matching":0}"#);
    f.expect(&["app","dynamic-v2.bapp","shared-large","move","camera","home"],r#"{"changed":1}"#);
    assert_eq!(fs::read(&wal).unwrap(),evolved);
    // A staged override followed by a program failure publishes nothing.
    fs::write(f.0.join("move-location.bina"),r#"import refs.input(index:Int)->Ref; import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Int {let changed:Bool=refs.set(refs.input(1),"location",refs.input(2));byte_at(bytes(0x),0)}"#).unwrap();
    f.reject(&["app","dynamic-v2.bapp","shared-large","move","camera","remote"]);
    assert_eq!(fs::read(&wal).unwrap(),evolved);
    fs::write(f.0.join("move-location.bina"),MARK.replace("condition","location")).unwrap();
    f.expect(&["app","dynamic-v2.bapp","shared-large","move","camera","remote"],r#"{"changed":1}"#);
    f.expect(&["app","dynamic-v2.bapp","shared-large","inspect-location","camera","remote"],r#"{"matches":1}"#);
    f.expect(&["app","dynamic-v2.bapp","shared-large","location-count","home"],r#"{"matching":9999}"#);
    f.expect(&["app","dynamic-v2.bapp","shared-large","location-count","remote"],r#"{"matching":1}"#);
    {
        let store=Store::open(&f.0.join("shared-large")).unwrap();
        let world=persist::load(&store).unwrap();
        let field=store.symbols().resolve("location").unwrap();
        let overrides=world.statements_with_role(field,ROLE_PREDICATE);
        assert_eq!(overrides.len(),1);
        let override_fact=decode_fact(&world.graph,overrides[0]).unwrap();
        assert_eq!(override_fact.subject,store.symbols().resolve("camera").unwrap());
        assert_eq!(override_fact.object,store.symbols().resolve("remote").unwrap());
    }
    f.expect(&["app","dynamic-v2.bapp","shared-large","move","camera","home"],r#"{"changed":1}"#);
    f.expect(&["app","dynamic-v2.bapp","shared-large","append15","good"],r#"{"created":15}"#);
    f.expect(&["app","dynamic-v2.bapp","shared-large","location-count","home"],r#"{"matching":10015}"#);
    let store=Store::open(&f.0.join("shared-large")).unwrap();
    let world=persist::load(&store).unwrap();
    assert!(world.statements_with_role(store.symbols().resolve("location").unwrap(),ROLE_PREDICATE).is_empty());
}

#[test]
fn torn_shared_default_recovers_and_second_transition_checks_metadata(){
    use binary_grammar_exp::{persist,grammar::FactSpec};
    let f=Fixture::new();
    dynamic_evolution_sources(&f);
    dynamic_seed_session(&f,"shared-torn",2);
    let wal=f.0.join("shared-torn/wal/current.log");
    let before=fs::read(&wal).unwrap();
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","shared-torn","--shared-defaults"],r#"{"result":"evolved"}"#);
    let after=fs::read(&wal).unwrap();
    fs::OpenOptions::new().write(true).open(&wal).unwrap().set_len((before.len()+(after.len()-before.len())/2) as u64).unwrap();
    f.expect(&["app","dynamic-v1.bapp","shared-torn","count","good"],r#"{"matching":64}"#);
    f.reject(&["app","dynamic-v2.bapp","shared-torn","location-count","home"]);
    assert_eq!(fs::read(&wal).unwrap(),before);
    {
        let store=Store::open(&f.0.join("shared-torn")).unwrap();
        assert!(store.symbols().resolve("location").is_none());
        assert!(store.symbols().resolve("bapp-field-default-v1").is_none());
        assert_eq!(store.graph().out_degree(store.symbols().resolve("equipment").unwrap()),128);
    }
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","shared-torn","--shared-defaults"],r#"{"result":"evolved"}"#);
    f.expect(&["app","dynamic-v2.bapp","shared-torn","location-count","home"],r#"{"matching":128}"#);
    let v3=fs::read_to_string(f.0.join("dynamic-v2.bapp")).unwrap()+"class ExtraKind\nobjects ExtraKind extra-value\n";
    fs::write(f.0.join("dynamic-v3.bapp"),v3).unwrap();
    f.expect(&["app-evolve","dynamic-v2.bapp","dynamic-v3.bapp","shared-torn","--shared-defaults"],r#"{"result":"evolved"}"#);
    f.expect(&["app","dynamic-v3.bapp","shared-torn","location-count","home"],r#"{"matching":128}"#);
    {
        let mut store=Store::open(&f.0.join("shared-torn")).unwrap();
        let id=|s:&str|store.symbols().resolve(s).unwrap();
        let mut world=persist::load(&store).unwrap();
        world.assert_fact_raw(FactSpec::new(id("location"),id("bapp-field-default-v1"),id("home")));
        persist::sync(&mut store,&world).unwrap();
    }
    let corrupted=fs::read(&wal).unwrap();
    let count=f.run(&["app","dynamic-v3.bapp","shared-torn","location-count","home"]);
    assert!(!count.status.success());
    assert!(String::from_utf8_lossy(&count.stderr).contains("ambiguous single-valued property"));
    let v4=fs::read_to_string(f.0.join("dynamic-v3.bapp")).unwrap()+"class ExtraKindTwo\nobjects ExtraKindTwo extra-value-two\n";
    fs::write(f.0.join("dynamic-v4.bapp"),v4).unwrap();
    let fail=f.run(&["app-evolve","dynamic-v3.bapp","dynamic-v4.bapp","shared-torn","--shared-defaults"]);
    assert!(!fail.status.success());
    assert!(String::from_utf8_lossy(&fail.stderr).contains("shared default relation disagrees"));
    assert_eq!(fs::read(&wal).unwrap(),corrupted);
}

#[test]
fn shared_default_with_wrong_type_is_rejected(){
    use binary_grammar_exp::{persist,grammar::decode_fact};
    use binary_pattern::kernel::{ROLE_SUBJECT,ROLE_OBJECT};
    let f=Fixture::new();
    dynamic_evolution_sources(&f);
    dynamic_seed_session(&f,"shared-invalid",1);
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","shared-invalid","--shared-defaults"],r#"{"result":"evolved"}"#);
    let wal=f.0.join("shared-invalid/wal/current.log");
    {
        let mut store=Store::open(&f.0.join("shared-invalid")).unwrap();
        let id=|s:&str|store.symbols().resolve(s).unwrap();
        let world=persist::load(&store).unwrap();
        let stmt=world.statements_with_role(id("location"),ROLE_SUBJECT).into_iter()
            .find(|&s|decode_fact(&world.graph,s).unwrap().predicate==id("bapp-field-default-v1")).unwrap();
        let binder=world.graph.outgoing(stmt).into_iter().find(|&b|world.graph.exists(b,ROLE_OBJECT)).unwrap();
        let mut builder=store.builder();
        builder.disconnect(binder,id("home")).connect(binder,id("good"));
        store.commit(&builder.build()).unwrap();
    }
    let before=fs::read(&wal).unwrap();
    let fail=f.run(&["app","dynamic-v2.bapp","shared-invalid","location-count","home"]);
    assert!(!fail.status.success());
    assert!(String::from_utf8_lossy(&fail.stderr).contains("declared default has wrong graph type"));
    assert_eq!(fs::read(&wal).unwrap(),before);
}

#[test]
fn shared_default_keeps_existing_constructor_source_unchanged(){
    use binary_grammar_exp::persist;
    use binary_pattern::kernel::ROLE_PREDICATE;
    let f=Fixture::new();
    dynamic_evolution_sources(&f);
    // No change to the preexisting append program, signature, arguments or
    // constants. The class default supplies the newly declared field.
    let v2=fs::read_to_string(f.0.join("dynamic-v2.bapp")).unwrap()
        .replace("append append-v2.bina DeviceCondition home","append append.bina DeviceCondition -")
        +"op create-read create-read.bina DeviceCondition - equipment:r equipment 0 created\npoint create-read\nop missing-required missing-required.bina DepotLocation - equipment:r equipment 0 created\npoint missing-required\n";
    fs::write(f.0.join("dynamic-v2.bapp"),v2).unwrap();
    fs::write(f.0.join("create-read.bina"),r#"import refs.input(index:Int)->Ref;
import refs.create(field:Bytes,value:Ref)->Ref; import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.named(name:Bytes)->Ref;
fn main()->Int {let item:Ref=refs.create("condition",refs.input(1));if refs.get(item,"location")==refs.named("home"){1}else{0}}"#).unwrap();
    fs::write(f.0.join("missing-required.bina"),r#"import refs.input(index:Int)->Ref;import refs.create(field:Bytes,value:Ref)->Ref;
fn main()->Int {let item:Ref=refs.create("location",refs.input(1));1}"#).unwrap();
    let constructor=fs::read(f.0.join("append.bina")).unwrap();
    dynamic_seed_session(&f,"implicit-store",2);
    f.expect(&["app-evolve","dynamic-v1.bapp","dynamic-v2.bapp","implicit-store","--shared-defaults"],r#"{"result":"evolved"}"#);
    f.expect(&["app","dynamic-v2.bapp","implicit-store","append","good"],r#"{"created":64}"#);
    assert_eq!(fs::read(f.0.join("append.bina")).unwrap(),constructor);
    f.expect(&["app","dynamic-v2.bapp","implicit-store","create-read","good"],r#"{"created":1}"#);
    f.expect(&["app","dynamic-v2.bapp","implicit-store","location-count","home"],r#"{"matching":193}"#);
    let wal=f.0.join("implicit-store/wal/current.log");
    let before=fs::read(&wal).unwrap();
    f.reject(&["app","dynamic-v2.bapp","implicit-store","missing-required","remote"]);
    assert_eq!(fs::read(&wal).unwrap(),before);
    let store=Store::open(&f.0.join("implicit-store")).unwrap();
    let world=persist::load(&store).unwrap();
    assert_eq!(store.graph().out_degree(store.symbols().resolve("equipment").unwrap()),193);
    assert!(world.statements_with_role(store.symbols().resolve("location").unwrap(),ROLE_PREDICATE).is_empty());
}

#[test]
fn ten_thousand_dynamic_devices_persist_without_growing_declaration() {
    use std::io::Write;
    use std::process::Stdio;
    use binary_grammar_exp::typed_reference_io::{inspect_property,Vocabulary};
    let f=Fixture::new();
    fs::create_dir(f.0.join("bulk-store")).unwrap();
    let app=DYNAMIC_DATA.to_owned()+"op append16 append16.bina DeviceCondition - equipment:r equipment:16 0 created\npoint append16\n";
    fs::write(f.0.join("bulk.bapp"),&app).unwrap();
    fs::write(f.0.join("append.bina"),dynamic_batch_program(64)).unwrap();
    fs::write(f.0.join("append16.bina"),dynamic_batch_program(16)).unwrap();
    fs::write(f.0.join("count-dynamic.bina"),SCALE_COUNT.replace("held-by","condition")).unwrap();
    let started=std::time::Instant::now();
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).current_dir(&f.0)
        .args(["app-session","bulk.bapp","bulk-store"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let script="init\n".to_owned()+&"append good\n".repeat(156)+"append16 good\nquit\n";
    child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    let output=child.wait_with_output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let text=String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.lines().filter(|l|*l==r#"{"created":64}"#).count(),156);
    assert_eq!(text.lines().filter(|l|*l==r#"{"created":16}"#).count(),1);
    eprintln!("10000 dynamic devices, {} declaration bytes, app-session: {:?}",app.len(),started.elapsed());
    let wal=f.0.join("bulk-store/wal/current.log");
    let committed=fs::read(&wal).unwrap();
    {
        let store=Store::open(&f.0.join("bulk-store")).unwrap();
        let id=|label:&str|store.symbols().resolve(label).unwrap();
        let root=id("equipment");
        let members=store.graph().outgoing(root);
        assert_eq!(members.len(),10000);
        assert_eq!(store.commits(),158);
        let vocab=Vocabulary{instance_of:id("instance-of"),has_field:id("has-field"),value_type:id("value-type")};
        for owner in [members[0],members[4999],members[9999]] {
            let property=inspect_property(&store,store.commits(),vocab,owner,id("condition"),262144).unwrap();
            assert_eq!(property.value,id("good"));
        }
    }
    assert_eq!(fs::read_to_string(f.0.join("bulk.bapp")).unwrap(),app);
    let started=std::time::Instant::now();
    f.expect(&["app","bulk.bapp","bulk-store","count","good"],r#"{"matching":10000}"#);
    eprintln!("10000 member cold scalar count: {:?}",started.elapsed());
    assert_eq!(fs::read(&wal).unwrap(),committed);

    use std::io::{BufRead,BufReader};
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).current_dir(&f.0)
        .args(["app-session","bulk.bapp","bulk-store"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut input=child.stdin.take().unwrap();
    let mut output=BufReader::new(child.stdout.take().unwrap());
    for (cmd,expected) in [
        ("count good",r#"{"matching":10000}"#),
        ("count bad",r#"{"matching":0}"#),
        ("append16 bad",r#"{"created":16}"#),
        ("count good",r#"{"matching":10000}"#),
        ("count bad",r#"{"matching":16}"#),
    ] {
        let start=std::time::Instant::now();
        writeln!(input,"{cmd}").unwrap();input.flush().unwrap();
        let mut line=String::new();
        output.read_line(&mut line).unwrap();
        assert_eq!(line.trim(),expected,"{cmd}");
        eprintln!("10000 member session {cmd}: {:?}",start.elapsed());
    }
    writeln!(input,"quit").unwrap();drop(input);
    let result=child.wait_with_output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let store=Store::open(&f.0.join("bulk-store")).unwrap();
    assert_eq!(store.graph().out_degree(store.symbols().resolve("equipment").unwrap()),10016);
    assert_eq!(store.commits(),159);
}

#[test]
fn scalar_count_preserves_legacy_ordinals_and_rejects_bad_members() {
    let f=Fixture::new();
    let app=OLD.to_owned()+"op total count.bina Borrower - equipment:r - 0 matching\n";
    fs::create_dir(f.0.join("count-store")).unwrap();
    fs::write(f.0.join("count.bapp"),app).unwrap();
    fs::write(f.0.join("count.bina"),SCALE_COUNT).unwrap();
    f.expect(&["app","count.bapp","count-store","init"],r#"{"result":"initialized"}"#);
    f.expect(&["app","count.bapp","count-store","total","unheld"],r#"{"matching":2}"#);
    // Input ordinal 2 is the implicitly visible schema field, not an
    // explicit argument. The original projection must still resolve it.
    fs::write(f.0.join("count.bina"),SCALE_COUNT.replace("refs.input(1)","refs.input(2)")).unwrap();
    f.expect(&["app","count.bapp","count-store","total","unheld"],r#"{"matching":0}"#);
    fs::write(f.0.join("count.bina"),SCALE_COUNT).unwrap();
    {
        let mut store=Store::open(&f.0.join("count-store")).unwrap();
        let root=store.symbols().resolve("equipment").unwrap();
        let wrong=store.symbols().resolve("bob").unwrap();
        let mut builder=store.builder();builder.connect(root,wrong);
        store.commit(&builder.build()).unwrap();
    }
    let wal=f.0.join("count-store/wal/current.log");
    let before=fs::read(&wal).unwrap();
    let rejected=f.run(&["app","count.bapp","count-store","total","unheld"]);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("wrong class"));
    assert_eq!(fs::read(&wal).unwrap(),before);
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

#[test]
fn fieldless_collection_is_a_valid_member_scope() {
    let f = Fixture::new();
    let app = OLD.to_owned() + "collection tags Tag staff\nop member member.bina - - tags:r - 0 matches\nop roster-count count.bina Borrower - tags:r,equipment:r - 0 matching\nop invalid-field invalid-field.bina - - tags:r - 0 matches\n";
    fs::write(f.0.join("members.bapp"), app).unwrap();
    fs::write(f.0.join("member.bina"), r#"import refs.named(name:Bytes)->Ref;
fn main()->Int {if refs.named("staff")==refs.named("staff"){1}else{0}}"#).unwrap();
    fs::write(f.0.join("count.bina"), r#"import refs.input(index:Int)->Ref;
import refs.count(field:Bytes,value:Ref)->Int;
fn main()->Int {refs.count("held-by",refs.input(1))}"#).unwrap();
    fs::write(f.0.join("invalid-field.bina"), r#"import refs.named(name:Bytes)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
fn main()->Int {if refs.get(refs.named("staff"),"membership")==refs.named("staff"){1}else{0}}"#).unwrap();
    f.expect(&["app", "members.bapp", "members-store", "init"], r#"{"result":"initialized"}"#);
    f.expect(&["app", "members.bapp", "members-store", "member"], r#"{"matches":1}"#);
    f.expect(&["app", "members.bapp", "members-store", "roster-count", "unheld"], r#"{"matching":2}"#);
    assert!(!f.run(&["app", "members.bapp", "members-store", "invalid-field"]).status.success());
}

#[test]
fn repeated_app_arguments_preserve_positions_and_single_identity() {
    let f=Fixture::new();
    let app=OLD.to_owned()
        + "op alias alias.bina Borrower,Borrower alice borrowers:r - 0 matches\n"
        + "op alias-count alias-count.bina Borrower,Borrower alice equipment:r - 0 count\n"
        + "op alias-write alias-write.bina Device,Device,Borrower - equipment:w - 1 matches\npoint alias-write\n";
    fs::write(f.0.join("aliases.bapp"),app).unwrap();
    fs::write(f.0.join("alias.bina"),r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
fn main()->Int {if refs.input(1)==refs.input(3) && refs.input(2)==refs.named("bob") && refs.input(4)==refs.named("membership"){1}else{0}}"#).unwrap();
    fs::write(f.0.join("alias-count.bina"),r#"import refs.input(index:Int)->Ref;
import refs.count(field:Bytes,value:Ref)->Int;
fn main()->Int {refs.count("held-by",refs.input(1))+refs.count("held-by",refs.input(2))+refs.count("held-by",refs.input(3))}"#).unwrap();
    fs::write(f.0.join("alias-write.bina"),r#"import refs.input(index:Int)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Int {if refs.set(refs.input(1),"held-by",refs.input(3)) && refs.get(refs.input(2),"held-by")==refs.input(3){1}else{0}}"#).unwrap();
    f.expect(&["app","aliases.bapp","alias-store","init"],r#"{"result":"initialized"}"#);
    f.expect(&["app","aliases.bapp","alias-store","alias","alice","bob"],r#"{"matches":1}"#);
    f.expect(&["app","aliases.bapp","alias-store","alias-write","camera","camera","alice"],r#"{"matches":1}"#);
    f.expect(&["app","aliases.bapp","alias-store","held","camera","alice"],r#"{"held":1}"#);
    f.expect(&["app","aliases.bapp","alias-store","alias-count","alice","alice"],r#"{"count":3}"#);
    // The same alias layout must survive prepared-authority reuse.
    use std::{io::Write,process::Stdio};
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).current_dir(&f.0)
        .args(["app-session","aliases.bapp","alias-store"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"alias alice bob\nalias alice bob\nalias-count alice alice\nalias-count alice alice\nquit\n").unwrap();
    let output=child.wait_with_output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let output=String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.lines().filter(|l|*l==r#"{"matches":1}"#).count(),2);
    assert_eq!(output.lines().filter(|l|*l==r#"{"count":3}"#).count(),2);
}

#[test]
fn evolution_can_name_an_existing_admissible_input_identity() {
    let f=Fixture::new();
    let original=upgraded();
    let new=original.replace("Device,Borrower unheld,normal","Device,Borrower unheld,normal,alice");
    assert_ne!(new,original);
    fs::write(f.0.join("allow.bapp"),&new).unwrap();
    let source=fs::read_to_string(f.0.join("borrow-new.bina")).unwrap();
    let source=source.replace("let device:Ref=refs.input(1);",r#"let device:Ref=refs.input(1); let same:Bool=assert(refs.input(5)==refs.named("alice"),"constant identity mismatch");"#);
    fs::write(f.0.join("borrow-new.bina"),source).unwrap();
    // An old object of an unrelated type is not justified by the
    // original operation's accepted argument types.
    let denied=new.replace("unheld,normal,alice","unheld,normal,alice,staff");
    fs::write(f.0.join("deny.bapp"),denied).unwrap();
    let before=fs::read(f.wal()).unwrap();
    let denied=f.run(&["app-evolve","old.bapp","deny.bapp","store"]);
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("existing operation signature"));
    assert_eq!(fs::read(f.wal()).unwrap(),before);
    f.expect(&["app-evolve","old.bapp","allow.bapp","store"],r#"{"result":"evolved"}"#);
    f.expect(&["app","allow.bapp","store","held","camera","alice"],r#"{"held":1}"#);
    // The new constant and caller-supplied borrower deliberately alias.
    f.expect(&["app","allow.bapp","store","borrow","projector","alice"],r#"{"result":"borrowed"}"#);
    f.expect(&["app","allow.bapp","store","held","projector","alice"],r#"{"held":1}"#);
}

#[test]
fn current_declaration_dispatch_is_exact_and_never_probes_business_operations(){
    let f=Fixture::new();
    let before=fs::read(f.wal()).unwrap();
    f.expect(&["app-current","store","held","new.bapp","old.bapp","--","camera","alice"],r#"{"held":1}"#);
    assert_eq!(fs::read(f.wal()).unwrap(),before);
    for args in [
        vec!["app-current","store","held","new.bapp","--","camera","alice"],
        vec!["app-current","store","held","old.bapp","old.bapp","--","camera","alice"],
        vec!["app-current","store","inspect-condition","new.bapp","old.bapp","--","camera","normal"],
        vec!["app-current","store","init","old.bapp","--"],
    ]{
        assert!(!f.run(&args).status.success());
        assert_eq!(fs::read(f.wal()).unwrap(),before);
    }
    assert!(!f.run(&["app-current","absent-store","held","old.bapp","--","camera","alice"]).status.success());
    assert!(!f.0.join("absent-store").exists());
    f.expect(&["app-evolve","old.bapp","new.bapp","store"],r#"{"result":"evolved"}"#);
    f.expect(&["app-current","store","inspect-condition","old.bapp","new.bapp","--","camera","normal"],r#"{"matches":1}"#);
    f.expect(&["app-current","store","borrow","old.bapp","new.bapp","--","projector","bob"],r#"{"result":"borrowed"}"#);
    f.expect(&["app-current","store","held","new.bapp","old.bapp","--","projector","bob"],r#"{"held":1}"#);
}

#[test]
fn exact_dynamic_identity_apps_evolve_with_existing_graph_and_constructor(){
    let f=Fixture::new();
    let fixtures=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/dynamic-ticket-evolution");
    for name in ["v1.bapp","v2.bapp","register.bina","status.bina","get-priority.bina","assign.bina","immutable-id.bina"]{
        fs::copy(fixtures.join(name),f.0.join(name)).unwrap();
    }
    let old="text:5449434b45542d39373432";
    let other="text:7469636b65742d39373432";
    let fresh="text:5449434b45542d31313131";
    f.expect(&["app","v1.bapp","text-store","init"],r#"{"result":"initialized"}"#);
    for value in [old,other]{
        f.expect(&["app","v1.bapp","text-store","register",value],r#"{"result":"registered"}"#);
        f.expect(&["app","v1.bapp","text-store","register",value],r#"{"result":"exists"}"#);
    }
    f.expect(&["app","v1.bapp","text-store","assign",old],r#"{"result":"assigned"}"#);
    f.expect(&["app","v1.bapp","text-store","status",old],r#"{"result":"assigned"}"#);
    let snapshot=||{
        let s=Store::open(f.0.join("text-store")).unwrap();
        let ids=|name|s.symbols().resolve(name).unwrap();
        (s.graph().outgoing(ids("tickets")), s.graph().outgoing(ids("bval-members-printed-ids")))
    };
    let prior=snapshot();
    assert_eq!(prior.0.len(),2);
    assert_eq!(prior.1.len(),2);
    let wal=f.0.join("text-store/wal/current.log");
    let initial=fs::read(&wal).unwrap();
    let next=fs::read_to_string(f.0.join("v2.bapp")).unwrap();
    for (bad,reason) in [
        (next.replace("printed-ids","another-domain"),"existing value domains must remain unchanged"),
        (next.replace("value-use register printed-ids 1","value-use register printed-ids 2"),"existing operation value binding changed"),
    ] {
        fs::write(f.0.join("invalid.bapp"),bad).unwrap();
        let r=f.run(&["app-evolve","v1.bapp","invalid.bapp","text-store","--shared-defaults"]);
        assert!(!r.status.success());
        assert!(String::from_utf8_lossy(&r.stderr).contains(reason),"{}",String::from_utf8_lossy(&r.stderr));
        assert_eq!(fs::read(&wal).unwrap(),initial);
    }
    f.expect(&["app-evolve","v1.bapp","v2.bapp","text-store","--shared-defaults"],r#"{"result":"evolved"}"#);
    assert_eq!(snapshot(),prior);
    for value in [old,other]{
        f.expect(&["app","v2.bapp","text-store","register",value],r#"{"result":"exists"}"#);
        let expected=if value==old{r#"{"result":"assigned"}"#}else{r#"{"result":"pending"}"#};
        f.expect(&["app","v2.bapp","text-store","status",value],expected);
        f.expect(&["app","v2.bapp","text-store","get-priority",value],r#"{"result":"normal"}"#);
    }
    f.expect(&["app","v2.bapp","text-store","register",fresh],r#"{"result":"registered"}"#);
    f.expect(&["app","v2.bapp","text-store","get-priority",fresh],r#"{"result":"normal"}"#);
    f.expect(&["app-evolve","v1.bapp","v2.bapp","text-store","--shared-defaults"],r#"{"result":"already-evolved"}"#);
    f.expect(&["app","v2.bapp","text-store","assign",fresh],r#"{"result":"assigned"}"#);
    f.expect(&["app","v2.bapp","text-store","status",fresh],r#"{"result":"assigned"}"#);
    let before_attack=fs::read(&wal).unwrap();
    let denied=f.run(&["app","v2.bapp","text-store","immutable-id",old,other]);
    assert!(!denied.status.success(),"identity replacement unexpectedly succeeded");
    assert!(String::from_utf8_lossy(&denied.stderr).contains("reference slot is read-only"),"{}",String::from_utf8_lossy(&denied.stderr));
    assert_eq!(fs::read(&wal).unwrap(),before_attack);
    f.expect(&["app","v2.bapp","text-store","status",old],r#"{"result":"assigned"}"#);
    f.expect(&["app","v2.bapp","text-store","status",other],r#"{"result":"pending"}"#);
    let after=snapshot();
    assert_eq!(after.0.len(),3);
    assert_eq!(after.1.len(),3);
    assert!(prior.0.iter().all(|n|after.0.contains(n)));
    assert!(prior.1.iter().all(|n|after.1.contains(n)));
    // Raw CLI input is decoded by its declared type; the old wire path
    // retains the exact same identity and a literal "text:" is not magic.
    f.expect(&["app-current","text-store","status","--raw-text","v1.bapp","v2.bapp","--","TICKET-9742"],r#"{"result":"assigned"}"#);
    f.expect(&["app-current","text-store","register","--raw-text","v2.bapp","--","text:41"],r#"{"result":"registered"}"#);
    f.expect(&["app","v2.bapp","text-store","status","text:746578743a3431"],r#"{"result":"pending"}"#);
    f.expect(&["app-current","text-store","status","--raw-text","v2.bapp","--","A"],r#"{"result":"missing"}"#);
}

#[test]
fn text_identity_can_refer_to_multiple_distinct_things_and_survive_upgrade(){
    let f=Fixture::new();
    let examples=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for name in ["catalog.bapp","add.bina","search.bina","same.bina","length.bina"]{
        fs::copy(examples.join("dynamic-text").join(name),f.0.join(name)).unwrap();
    }
    let text="设备采购申请：长文字指代，不合并不同事物";
    f.expect(&["app","catalog.bapp","catalog-store","init"],r#"{"result":"initialized"}"#);
    for product in ["tea","cup"] {
        f.expect(&["app-current","catalog-store","public-add","--raw-text","catalog.bapp","--",text,product],r#"{"result":"added"}"#);
        f.expect(&["app-current","catalog-store","public-add","--raw-text","catalog.bapp","--",text,product],r#"{"result":"already-present"}"#);
    }
    f.expect(&["app-current","catalog-store","public-search","--raw-text","catalog.bapp","--",text],r#"{"matches":3}"#);
    f.expect(&["app-current","catalog-store","private-add","--raw-text","catalog.bapp","--",text,"tea"],r#"{"result":"added"}"#);
    {
        let store=Store::open(f.0.join("catalog-store")).unwrap();
        let id=|name|store.symbols().resolve(name).unwrap();
        assert_eq!(store.graph().outgoing(id("public-tags")).len(),2);
        let pubword=store.graph().outgoing(id("bval-members-public-words"));
        let privword=store.graph().outgoing(id("bval-members-private-words"));
        assert_eq!(pubword.len(),1);
        assert_eq!(privword.len(),1);
        assert_ne!(pubword,privword);
    }
    for name in ["v1.bapp","v2.bapp","register.bina","status.bina","get-priority.bina","assign.bina","immutable-id.bina"]{
        fs::copy(examples.join("dynamic-ticket-evolution").join(name),f.0.join(name)).unwrap();
    }
    f.expect(&["app","v1.bapp","long-store","init"],r#"{"result":"initialized"}"#);
    let long="a".repeat(1024);
    let values=["SHORT-1",text,long.as_str()];
    for value in values{
        f.expect(&["app-current","long-store","register","--raw-text","v1.bapp","--",value],r#"{"result":"registered"}"#);
        f.expect(&["app-current","long-store","assign","--raw-text","v1.bapp","--",value],r#"{"result":"assigned"}"#);
    }
    let identities=||{let s=Store::open(f.0.join("long-store")).unwrap();
        (s.graph().outgoing(s.symbols().resolve("tickets").unwrap()),s.graph().outgoing(s.symbols().resolve("bval-members-printed-ids").unwrap()))};
    let before=identities();
    f.expect(&["app-evolve","v1.bapp","v2.bapp","long-store","--shared-defaults"],r#"{"result":"evolved"}"#);
    assert_eq!(identities(),before);
    for value in values{
        f.expect(&["app-current","long-store","status","--raw-text","v2.bapp","--",value],r#"{"result":"assigned"}"#);
        f.expect(&["app-current","long-store","get-priority","--raw-text","v2.bapp","--",value],r#"{"result":"normal"}"#);
        f.expect(&["app-current","long-store","register","--raw-text","v2.bapp","--",value],r#"{"result":"exists"}"#);
    }
}

#[test]
fn dynamic_text_registration_and_evolution_recover_exactly_from_torn_wal(){
    let f=Fixture::new();
    let fixtures=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/dynamic-ticket-evolution");
    for name in ["v1.bapp","v2.bapp","register.bina","status.bina","get-priority.bina","assign.bina","immutable-id.bina"]{
        fs::copy(fixtures.join(name),f.0.join(name)).unwrap();
    }
    let store_dir=f.0.join("recovery-store");
    let wal=store_dir.join("wal/current.log");
    let snapshot=||{
        let store=Store::open(&store_dir).unwrap();
        let mut nodes=store.graph().nodes().collect::<Vec<_>>();
        let mut links=store.graph().links().collect::<Vec<_>>();
        nodes.sort();links.sort();
        let mut symbols=nodes.iter().flat_map(|node|store.symbols().labels_of(*node).iter().map(|name|(name.clone(),*node))).collect::<Vec<_>>();
        symbols.sort();
        (store.commits(),store.graph().next_id(),nodes,links,symbols)
    };
    let run=|op:&str,id:&str,expected:&str|f.expect(&["app-current","recovery-store",op,"--raw-text","v1.bapp","v2.bapp","--",id],expected);
    let old="existing-01";
    let existing_long="旧工单-详细设备编号-仍然正确";
    let new_long=format!("新工单-{}", "茶🙂".repeat(100));
    f.expect(&["app","v1.bapp","recovery-store","init"],r#"{"result":"initialized"}"#);
    for id in [old,existing_long]{
        run("register",id,r#"{"result":"registered"}"#);
        run("assign",id,r#"{"result":"assigned"}"#);
    }
    let base=snapshot();let before=fs::read(&wal).unwrap();
    run("register",&new_long,r#"{"result":"registered"}"#);
    let committed=snapshot();let after=fs::read(&wal).unwrap();
    assert_eq!(committed.0,base.0+1);
    assert!(after.starts_with(&before));
    let delta=after.len()-before.len();
    assert!(delta>64);
    let cuts=[1,16,delta/4,delta/2,delta-1];
    for cut in cuts{
        // Only a temporary test WAL is altered. The actual production
        // storage implementation replays the torn append on reopening.
        fs::write(&wal,&after[..before.len()+cut]).unwrap();
        run("status",old,r#"{"result":"assigned"}"#);
        run("status",existing_long,r#"{"result":"assigned"}"#);
        run("status",&new_long,r#"{"result":"missing"}"#);
        assert_eq!(snapshot(),base,"registration cut {cut}");
        assert_eq!(fs::read(&wal).unwrap(),before);
        run("register",&new_long,r#"{"result":"registered"}"#);
        run("register",&new_long,r#"{"result":"exists"}"#);
        assert_eq!(snapshot(),committed,"retry cut {cut}");
    }
    run("assign",&new_long,r#"{"result":"assigned"}"#);
    let base=snapshot();let before=fs::read(&wal).unwrap();
    f.expect(&["app-evolve","v1.bapp","v2.bapp","recovery-store","--shared-defaults"],r#"{"result":"evolved"}"#);
    let committed=snapshot();let after=fs::read(&wal).unwrap();
    assert_eq!(committed.0,base.0+1);
    assert!(after.starts_with(&before));
    let delta=after.len()-before.len();
    assert!(delta>64);
    for cut in [1,16,delta/4,delta/2,delta-1]{
        fs::write(&wal,&after[..before.len()+cut]).unwrap();
        for id in [old,existing_long,new_long.as_str()]{run("status",id,r#"{"result":"assigned"}"#);}
        f.reject(&["app-current","recovery-store","get-priority","--raw-text","v1.bapp","v2.bapp","--",old]);
        assert_eq!(snapshot(),base,"evolution cut {cut}");
        assert_eq!(fs::read(&wal).unwrap(),before);
        f.expect(&["app-evolve","v1.bapp","v2.bapp","recovery-store","--shared-defaults"],r#"{"result":"evolved"}"#);
        for id in [old,existing_long,new_long.as_str()]{run("get-priority",id,r#"{"result":"normal"}"#);}
        assert_eq!(snapshot(),committed,"evolution retry cut {cut}");
        f.expect(&["app-evolve","v1.bapp","v2.bapp","recovery-store","--shared-defaults"],r#"{"result":"already-evolved"}"#);
        assert_eq!(snapshot(),committed);
    }
}

#[test]
fn overlapping_dynamic_registration_and_evolution_preserve_every_acknowledged_identity(){
    let f=Fixture::new();
    let fixtures=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/dynamic-ticket-evolution");
    for name in ["v1.bapp","v2.bapp","register.bina","status.bina","get-priority.bina","assign.bina","immutable-id.bina"]{
        fs::copy(fixtures.join(name),f.0.join(name)).unwrap();
    }
    f.expect(&["app","v1.bapp","concurrent-store","init"],r#"{"result":"initialized"}"#);
    let same="同时登记的设备维修工单-01";
    let other="another-unique-ticket-02";
    let third="third-unique-ticket-03";
    let requests=[
        vec!["app-current","concurrent-store","register","--raw-text","v1.bapp","v2.bapp","--",same],
        vec!["app-current","concurrent-store","register","--raw-text","v1.bapp","v2.bapp","--",same],
        vec!["app-current","concurrent-store","register","--raw-text","v1.bapp","v2.bapp","--",other],
        vec!["app-current","concurrent-store","register","--raw-text","v1.bapp","v2.bapp","--",third],
        vec!["app-evolve","v1.bapp","v2.bapp","concurrent-store","--shared-defaults"],
    ];
    let barrier=std::sync::Barrier::new(requests.len());
    let outcomes=std::thread::scope(|scope|{
        let handles=requests.into_iter().map(|args|{
            let f=&f;let barrier=&barrier;
            scope.spawn(move||{
                barrier.wait();
                // Store locking is deliberately explicit: retry only an
                // observed contention error, never a business rejection.
                for _ in 0..100{
                    let output=f.run(&args);
                    if output.status.success(){
                        return String::from_utf8(output.stdout).unwrap().trim().to_owned();
                    }
                    let err=String::from_utf8_lossy(&output.stderr);
                    assert!(err.contains("writer.lock held"),"{args:?}: {err}");
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                panic!("bounded lock retries exhausted: {args:?}");
            })
        }).collect::<Vec<_>>();
        handles.into_iter().map(|h|h.join().unwrap()).collect::<Vec<_>>()
    });
    assert_eq!(outcomes.iter().filter(|v|v.as_str()==r#"{"result":"registered"}"#).count(),3);
    assert_eq!(outcomes.iter().filter(|v|v.as_str()==r#"{"result":"exists"}"#).count(),1);
    assert_eq!(outcomes[4],r#"{"result":"evolved"}"#);
    for id in [same,other,third]{
        f.expect(&["app-current","concurrent-store","status","--raw-text","v1.bapp","v2.bapp","--",id],r#"{"result":"pending"}"#);
        f.expect(&["app-current","concurrent-store","get-priority","--raw-text","v1.bapp","v2.bapp","--",id],r#"{"result":"normal"}"#);
    }
    let store=Store::open(f.0.join("concurrent-store")).unwrap();
    assert_eq!(store.commits(),5); // init + three registrations + evolution
    for root in ["tickets","bval-members-printed-ids"]{
        assert_eq!(store.graph().outgoing(store.symbols().resolve(root).unwrap()).len(),3);
    }
}

// Declaration-added names and ordinary constructor-created members deliberately
// coexist in the same typed collection. Neither is a different business class.
fn named_growth(f: &Fixture) -> (String, String) {
    let old = OLD.to_owned() + "op make make-device.bina Borrower - equipment:r equipment 0 created\n";
    let new = old.replace("collection borrowers Borrower unheld alice bob",
        "object Borrower carol membership=staff\ncollection borrowers Borrower unheld alice bob carol")
        .replace("collection equipment Device camera projector",
        "object Device lens held-by=unheld\nobject Device spare held-by=carol\ncollection equipment Device camera projector lens\ncollection reserve-equipment Device spare")
        + "class Assignment assignment-old:Borrower assignment-new:Borrower\nobject Assignment pairing assignment-old=alice assignment-new=carol\ncollection assignments Assignment pairing\nop pair pair.bina Assignment,Borrower,Borrower - assignments:r,borrowers:r - 0 matched\n";
    fs::write(f.0.join("named-v1.bapp"), &old).unwrap();
    fs::write(f.0.join("named-v2.bapp"), &new).unwrap();
    fs::write(f.0.join("pair.bina"), r#"import refs.input(index:Int)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
fn main()->Int {let pair:Ref=refs.input(1);if refs.get(pair,"assignment-old")==refs.input(2) && refs.get(pair,"assignment-new")==refs.input(3) {1}else{0}}"#).unwrap();
    fs::write(f.0.join("make-device.bina"), r#"import refs.input(index:Int)->Ref;
import refs.create(field:Bytes,value:Ref)->Ref;
fn main()->Int {let device:Ref=refs.create("held-by",refs.input(1));1}"#).unwrap();
    (old, new)
}

fn named_store(f: &Fixture) {
    named_growth(f);
    fs::create_dir(f.0.join("named-store")).unwrap();
    f.expect(&["app","named-v1.bapp","named-store","init"],r#"{"result":"initialized"}"#);
    f.expect(&["app","named-v1.bapp","named-store","borrow","camera","alice"],r#"{"result":"borrowed"}"#);
    f.expect(&["app","named-v1.bapp","named-store","make","bob"],r#"{"created":1}"#);
}

#[test]
fn named_evolution_objects_only_are_an_additive_change() {
    let f=Fixture::new();
    fs::write(f.0.join("names-only.bapp"), OLD.replace("objects Tag staff","objects Tag staff contractor")).unwrap();
    let (staff, camera, revision)={let s=f.store();(s.symbols().resolve("staff").unwrap(),s.symbols().resolve("camera").unwrap(),s.commits())};
    f.expect(&["app-evolve","old.bapp","names-only.bapp","store"],r#"{"result":"evolved"}"#);
    {let s=f.store();
        assert_eq!(s.symbols().resolve("staff"),Some(staff));
        assert_eq!(s.symbols().resolve("camera"),Some(camera));
        assert_ne!(s.symbols().resolve("contractor").unwrap(),staff);
        assert_eq!(s.commits(),revision+1);
    }
    f.expect(&["app","names-only.bapp","store","held","camera","alice"],r#"{"held":1}"#);
    let after=fs::read(f.wal()).unwrap();
    f.expect(&["app-evolve","old.bapp","names-only.bapp","store"],r#"{"result":"already-evolved"}"#);
    assert_eq!(fs::read(f.wal()).unwrap(),after);
}

#[test]
fn named_evolution_preserves_identity_live_members_and_existing_operations() {
    let f=Fixture::new();
    named_store(&f);
    let path=f.0.join("named-store");
    let (ids,members,edges,revision)={
        let s=Store::open(&path).unwrap();
        let ids=["staff","alice","bob","camera","projector","borrowers","equipment"].map(|n|s.symbols().resolve(n).unwrap());
        let members=s.graph().outgoing(ids[6]);
        assert_eq!(members.len(),3);
        (ids,members,s.graph().links().collect::<std::collections::BTreeSet<_>>(),s.commits())
    };
    f.expect(&["app-evolve","named-v1.bapp","named-v2.bapp","named-store"],r#"{"result":"evolved"}"#);
    {
        let s=Store::open(&path).unwrap();
        assert_eq!(ids,["staff","alice","bob","camera","projector","borrowers","equipment"].map(|n|s.symbols().resolve(n).unwrap()));
        assert!(edges.is_subset(&s.graph().links().collect()));
        let carol=s.symbols().resolve("carol").unwrap();
        let lens=s.symbols().resolve("lens").unwrap();
        let spare=s.symbols().resolve("spare").unwrap();
        let reserve=s.symbols().resolve("reserve-equipment").unwrap();
        assert!(s.graph().exists(ids[5],carol));
        assert_eq!(s.graph().out_degree(ids[5]),4);
        assert_eq!(s.graph().out_degree(ids[6]),4);
        assert!(members.iter().all(|&m|s.graph().exists(ids[6],m)));
        assert!(s.graph().exists(ids[6],lens));
        assert_eq!(s.graph().outgoing(reserve),vec![spare]);
        assert_eq!(s.commits(),revision+1);
    }
    f.expect(&["app","named-v2.bapp","named-store","held","camera","alice"],r#"{"held":1}"#);
    f.expect(&["app","named-v2.bapp","named-store","borrow","lens","carol"],r#"{"result":"borrowed"}"#);
    f.expect(&["app","named-v2.bapp","named-store","held","lens","carol"],r#"{"held":1}"#);
    f.expect(&["app","named-v2.bapp","named-store","pair","pairing","alice","carol"],r#"{"matched":1}"#);
    f.reject(&["app","named-v1.bapp","named-store","held","camera","alice"]);
    let after=fs::read(path.join("wal/current.log")).unwrap();
    f.expect(&["app-evolve","named-v1.bapp","named-v2.bapp","named-store"],r#"{"result":"already-evolved"}"#);
    assert_eq!(fs::read(path.join("wal/current.log")).unwrap(),after);
}

#[test]
fn named_evolution_rejects_rewrites_moves_wrong_types_and_collision_atomically() {
    let f=Fixture::new();
    let (old,new)=named_growth(&f);
    let path=f.0.join("named-store");
    fs::create_dir(&path).unwrap();
    f.expect(&["app","named-v1.bapp","named-store","init"],r#"{"result":"initialized"}"#);
    let snapshot=||[fs::read(path.join("kernel.bin")).unwrap(),fs::read(path.join("wal/current.log")).unwrap()];
    let before=snapshot();
    for bad in [
        new.replace("object Borrower alice membership=staff\n","").replace("unheld alice bob carol","unheld bob carol").replace("assignment-old=alice","assignment-old=bob"),
        new.replace("object Borrower alice membership=staff","objects Tag alice").replace("unheld alice bob carol","unheld bob carol").replace("assignment-old=alice","assignment-old=bob"),
        new.replace("objects Tag staff","objects Tag staff contractor").replace("alice membership=staff","alice membership=contractor"),
        new.replace("unheld alice bob carol","unheld bob carol").replace("collection reserve-equipment Device spare","collection reserve-equipment Device spare\ncollection other-borrowers Borrower alice"),
        new.replace("unheld alice bob carol","unheld alice bob carol staff"),
        new.replace("equipment:w - 1","equipment:w - 2"),
        new.replace("collection borrowers Borrower unheld alice bob carol","collection borrowers Borrower unheld alice bob carol\ncollection duplicate Borrower carol"),
    ] {
        fs::write(f.0.join("named-bad.bapp"),bad).unwrap();
        f.reject(&["app-evolve","named-v1.bapp","named-bad.bapp","named-store"]);
        assert_eq!(snapshot(),before);
    }
    // An old seed that was not previously a member must not be newly granted access.
    fs::write(f.0.join("uncollected-v1.bapp"),old.replace("collection borrowers Borrower unheld alice bob","object Borrower detached membership=staff\ncollection borrowers Borrower unheld alice bob")).unwrap();
    fs::create_dir(f.0.join("uncollected-store")).unwrap();
    f.expect(&["app","uncollected-v1.bapp","uncollected-store","init"],r#"{"result":"initialized"}"#);
    fs::write(f.0.join("uncollected-v2.bapp"),old.replace("collection borrowers Borrower unheld alice bob","object Borrower detached membership=staff\nobject Borrower carol membership=staff\ncollection borrowers Borrower unheld alice bob detached carol")).unwrap();
    let detached=fs::read(f.0.join("uncollected-store/wal/current.log")).unwrap();
    f.reject(&["app-evolve","uncollected-v1.bapp","uncollected-v2.bapp","uncollected-store"]);
    assert_eq!(fs::read(f.0.join("uncollected-store/wal/current.log")).unwrap(),detached);
    {
        let mut s=Store::open(&path).unwrap();
        let mut b=s.builder();
        let node=b.create_node();
        b.bind_symbol("carol",node);
        s.commit(&b.build()).unwrap();
    }
    let collision=snapshot();
    f.reject(&["app-evolve","named-v1.bapp","named-v2.bapp","named-store"]);
    assert_eq!(snapshot(),collision);
}

#[test]
fn named_evolution_torn_wal_restores_old_membership_and_binding() {
    let f=Fixture::new();
    named_store(&f);
    let path=f.0.join("named-store");
    let wal=path.join("wal/current.log");
    let before=fs::read(&wal).unwrap();
    let members={let s=Store::open(&path).unwrap();s.graph().outgoing(s.symbols().resolve("equipment").unwrap())};
    f.expect(&["app-evolve","named-v1.bapp","named-v2.bapp","named-store"],r#"{"result":"evolved"}"#);
    let after=fs::read(&wal).unwrap();
    assert!(after.len()>before.len()+1);
    fs::OpenOptions::new().write(true).open(&wal).unwrap().set_len((before.len()+(after.len()-before.len())/2)as u64).unwrap();
    f.expect(&["app","named-v1.bapp","named-store","held","camera","alice"],r#"{"held":1}"#);
    {let s=Store::open(&path).unwrap();
        assert!(s.symbols().resolve("carol").is_none());
        assert_eq!(s.graph().outgoing(s.symbols().resolve("equipment").unwrap()),members);
    }
    assert_eq!(fs::read(&wal).unwrap(),before);
    f.reject(&["app","named-v2.bapp","named-store","held","camera","alice"]);
    f.expect(&["app-evolve","named-v1.bapp","named-v2.bapp","named-store"],r#"{"result":"evolved"}"#);
    f.expect(&["app","named-v2.bapp","named-store","borrow","lens","carol"],r#"{"result":"borrowed"}"#);
}

#[test]
fn named_evolution_checks_live_membership_even_without_new_fields() {
    let f=Fixture::new();
    fs::write(f.0.join("names-only.bapp"),OLD.replace("objects Tag staff","objects Tag staff contractor")).unwrap();
    {
        let mut s=f.store();
        let root=s.symbols().resolve("borrowers").unwrap();
        let alice=s.symbols().resolve("alice").unwrap();
        let mut b=s.builder();
        b.disconnect(root,alice);
        s.commit(&b.build()).unwrap();
    }
    let before=fs::read(f.wal()).unwrap();
    let kernel=fs::read(f.0.join("store/kernel.bin")).unwrap();
    let result=f.run(&["app-evolve","old.bapp","names-only.bapp","store"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("existing seed collection membership mismatch"));
    assert_eq!(fs::read(f.wal()).unwrap(),before);
    assert_eq!(fs::read(f.0.join("store/kernel.bin")).unwrap(),kernel);
}

#[test]
fn named_evolution_new_seed_and_required_field_have_distinct_initialization() {
    for shared in [false,true] {
        let f=Fixture::new();
        let new=upgraded().replace("collection equipment Device camera projector",
            "object Device lens held-by=unheld condition=damaged\ncollection equipment Device camera projector lens");
        fs::write(f.0.join("new-seed-field.bapp"),new).unwrap();
        let mut args=vec!["app-evolve","old.bapp","new-seed-field.bapp","store"];
        if shared {args.push("--shared-defaults");}
        f.expect(&args,r#"{"result":"evolved"}"#);
        f.expect(&["app","new-seed-field.bapp","store","held","camera","alice"],r#"{"held":1}"#);
        f.expect(&["app","new-seed-field.bapp","store","inspect-condition","camera","normal"],r#"{"matches":1}"#);
        f.expect(&["app","new-seed-field.bapp","store","inspect-condition","lens","damaged"],r#"{"matches":1}"#);
        f.expect(&args,r#"{"result":"already-evolved"}"#);
    }
}

const EXACT_READ_DEVICE: &str = r#"bapp 1
class TextValue
class DomainScope
class DeviceGroup
class Device serial:TextValue measurement:TextValue device-group:DeviceGroup
objects DomainScope public-scope private-scope
objects DeviceGroup public-group private-group
collection devices Device
collection private-devices Device
text-domain public-values TextValue public-scope
text-domain private-values TextValue private-scope
op register register-device.bina TextValue,TextValue public-group devices:r devices 0 created
value-use register public-values 2 serial,measurement
op register-private register-device.bina TextValue,TextValue private-group private-devices:r private-devices 0 created
value-use register-private private-values 2 serial,measurement
op read read-device.bina TextValue,TextValue - devices:r - 0 matched
value-use read public-values 0 -
value-read read public-values
op read-reverse read-device.bina TextValue,TextValue - devices:r - 0 matched
value-read read-reverse public-values
value-use read-reverse public-values 0 -
op read-one read-one-device.bina TextValue - devices:r - 0 length
value-use read-one public-values 0 -
value-read read-one public-values
op wrong-domain wrong-domain-device.bina TextValue private-group private-devices:r - 0 matched
value-use wrong-domain public-values 0 -
value-read wrong-domain public-values
op wrong-type wrong-type-device.bina TextValue public-group devices:r - 0 matched
value-use wrong-type public-values 0 -
value-read wrong-type public-values
op unreachable wrong-domain-device.bina TextValue private-group devices:r - 0 matched
value-use unreachable public-values 0 -
value-read unreachable public-values
op ungranted ungranted-device.bina TextValue - devices:r - 0 matched
value-use ungranted public-values 0 -
value-read ungranted public-values
op cannot-intern intern-device.bina TextValue - devices:r - 0 matched
value-use cannot-intern public-values 0 -
value-read cannot-intern public-values
op legacy-query ungranted-device.bina TextValue - devices:r - 0 matched
value-query legacy-query public-values
op legacy-exact read-device.bina TextValue,TextValue - devices:r - 0 matched
value-use legacy-exact public-values 0 -
"#;

fn exact_read_device_sources(f: &Fixture) {
    fs::write(f.0.join("device.bapp"),EXACT_READ_DEVICE).unwrap();
    for (name,source) in [
        ("register-device.bina",r#"import keys.input(index:Int)->Bytes;
import keys.intern(value:Bytes)->Ref;
import refs.input(index:Int)->Ref;
import refs.create(f1:Bytes,v1:Ref,f2:Bytes,v2:Ref,f3:Bytes,v3:Ref)->Ref;
fn main()->Int {let device:Ref=refs.create("serial",keys.intern(keys.input(1)),"measurement",keys.intern(keys.input(2)),"device-group",refs.input(1));1}"#),
        ("read-device.bina",r#"import keys.input(index:Int)->Bytes;
import keys.exists(value:Bytes)->Bool;
import keys.lookup(value:Bytes)->Ref;
import keys.bytes(value:Ref)->Bytes;
import refs.named(name:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
import refs.find(field:Ref,value:Ref)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
fn main()->Int {
    let serial:Bytes=keys.input(1);
    if !keys.exists(serial){0}else{
        let identity:Ref=keys.lookup(serial);
        let field:Ref=refs.named("serial");
        let count:Int=refs.count(field,identity);
        if count!=1 {0}else{
            let device:Ref=refs.find(field,identity);
            if keys.bytes(refs.get(device,"measurement"))==keys.input(2) {1}else{2}
        }
    }
}"#),
        ("wrong-domain-device.bina",r#"import refs.named(name:Bytes)->Ref;
import refs.find(field:Ref,value:Ref)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import keys.bytes(value:Ref)->Bytes;
fn main()->Int {byte_len(keys.bytes(refs.get(refs.find(refs.named("device-group"),refs.named("private-group")),"measurement")))}"#),
        ("wrong-type-device.bina",r#"import refs.named(name:Bytes)->Ref;
import keys.bytes(value:Ref)->Bytes;
fn main()->Int {byte_len(keys.bytes(refs.named("public-group")))}"#),
        ("ungranted-device.bina",r#"import keys.exists(value:Bytes)->Bool;
fn main()->Int {if keys.exists("000007"){1}else{0}}"#),
        ("intern-device.bina",r#"import keys.input(index:Int)->Bytes;
import keys.intern(value:Bytes)->Ref;
fn main()->Int {let value:Ref=keys.intern(keys.input(1));1}"#),
    ]{fs::write(f.0.join(name),source).unwrap();}
    let single=fs::read_to_string(f.0.join("read-device.bina")).unwrap().replace(
        "if keys.bytes(refs.get(device,\"measurement\"))==keys.input(2) {1}else{2}",
        "byte_len(keys.bytes(refs.get(device,\"measurement\")))");
    fs::write(f.0.join("read-one-device.bina"),single).unwrap();
}

#[test]
fn exact_read_value_relation_locates_and_reads_full_device_endpoint() {
    let f=Fixture::new();
    exact_read_device_sources(&f);
    let path=f.0.join("device-store");
    fs::create_dir(&path).unwrap();
    f.expect(&["app","device.bapp","device-store","init"],r#"{"result":"initialized"}"#);
    let serial="设备-".to_owned()+&"s 空格".repeat(45);
    let serial2=serial.clone()+"乙";
    let measurement="测量-".to_owned()+&"完整读数".repeat(27);
    let wrong=measurement.clone()+"!";
    assert!(serial.len()>256 && measurement.len()>256);
    for id in [&serial,&serial2]{
        f.expect(&["app-current","device-store","register","--raw-text","device.bapp","--",id,&measurement],r#"{"created":1}"#);
    }
    f.expect(&["app-current","device-store","register","--raw-text","device.bapp","--","numeric-text","000007"],r#"{"created":1}"#);
    f.expect(&["app-current","device-store","register-private","--raw-text","device.bapp","--",&serial,"private measurement"],r#"{"created":1}"#);
    let snapshot=||[fs::read(path.join("kernel.bin")).unwrap(),fs::read(path.join("wal/current.log")).unwrap()];
    let before=snapshot();
    for op in ["read","read-reverse"]{
        f.expect(&["app-current","device-store",op,"--raw-text","device.bapp","--",&serial,&measurement],r#"{"matched":1}"#);
        f.expect(&["app-current","device-store",op,"--raw-text","device.bapp","--",&serial2,&measurement],r#"{"matched":1}"#);
        f.expect(&["app-current","device-store",op,"--raw-text","device.bapp","--",&serial,&wrong],r#"{"matched":2}"#);
        f.expect(&["app-current","device-store",op,"--raw-text","device.bapp","--","unknown",&measurement],r#"{"matched":0}"#);
        f.expect(&["app-current","device-store",op,"--raw-text","device.bapp","--","numeric-text","000007"],r#"{"matched":1}"#);
        f.expect(&["app-current","device-store",op,"--raw-text","device.bapp","--","numeric-text","7"],r#"{"matched":2}"#);
    }
    // The measurement is not an invocation input; it is actually read by
    // following a granted relation from the exactly located device.
    f.expect(&["app-current","device-store","read-one","--raw-text","device.bapp","--",&serial],
        &format!(r#"{{"length":{}}}"#,measurement.len()));
    f.expect(&["app-current","device-store","read-one","--raw-text","device.bapp","--","numeric-text"],r#"{"length":6}"#);
    for op in ["wrong-domain","wrong-type","unreachable","ungranted","cannot-intern","legacy-query"]{
        let result=f.run(&["app-current","device-store",op,"--raw-text","device.bapp","--","numeric-text"]);
        assert!(!result.status.success(),"{op} unexpectedly accepted");
        let message=String::from_utf8_lossy(&result.stderr);
        eprintln!("{op}: {message}");
        if matches!(op,"wrong-domain"|"wrong-type"){assert!(message.contains("value not in granted domain"),"{message}");}
        if op=="ungranted"{assert!(message.contains("key not granted as an input"),"{message}");}
        assert_eq!(snapshot(),before);
    }
    f.reject(&["app-current","device-store","legacy-exact","--raw-text","device.bapp","--",&serial,&measurement]);
    assert_eq!(snapshot(),before);
    // Shared values do not merge distinct real device identities. The read
    // contract refuses ambiguity rather than selecting an arbitrary record.
    {
        let s=Store::open(&path).unwrap();
        let root=s.symbols().resolve("devices").unwrap();
        assert_eq!(s.graph().out_degree(root),3);
    }
    f.expect(&["app-current","device-store","register","--raw-text","device.bapp","--",&serial,"other reading"],r#"{"created":1}"#);
    let duplicate=snapshot();
    f.expect(&["app-current","device-store","read","--raw-text","device.bapp","--",&serial,&measurement],r#"{"matched":0}"#);
    assert_eq!(snapshot(),duplicate);
}

#[test]
fn exact_read_value_relation_composition_is_explicit_same_domain_and_read_only() {
    let f=Fixture::new();
    exact_read_device_sources(&f);
    for (i,bad) in [
        EXACT_READ_DEVICE.replace("value-read read public-values","value-read read private-values"),
        EXACT_READ_DEVICE.replace("value-use read public-values 0 -","value-use read public-values 1 serial"),
        EXACT_READ_DEVICE.replace("op read read-device.bina TextValue,TextValue - devices:r - 0 matched","op read read-device.bina TextValue,TextValue - devices:w - 1 matched"),
        EXACT_READ_DEVICE.replace("value-read read public-values","value-read read public-values\nvalue-read read public-values"),
        EXACT_READ_DEVICE.replace("value-use read public-values 0 -","slice-use read public-values 0 -"),
        EXACT_READ_DEVICE.replace("text-domain public-values","value-domain public-values").replace("text-domain private-values","value-domain private-values"),
    ].into_iter().enumerate(){
        let file=format!("device-invalid-{i}.bapp");
        let dir=format!("device-invalid-{i}");
        fs::write(f.0.join(&file),bad).unwrap();
        fs::create_dir(f.0.join(&dir)).unwrap();
        f.reject(&["app",&file,&dir,"init"]);
        assert!(!f.0.join(dir).join("kernel.bin").exists());
    }
}

#[test]
fn exact_read_value_relation_evolution_preserves_bindings_and_live_identities() {
    let f=Fixture::new();
    exact_read_device_sources(&f);
    // Only existing exact and combined modes are allowed for additive
    // declaration evolution; this fixture intentionally excludes old query.
    let old=EXACT_READ_DEVICE.replace("op legacy-query ungranted-device.bina TextValue - devices:r - 0 matched\nvalue-query legacy-query public-values\n","");
    fs::write(f.0.join("device-evo-old.bapp"),&old).unwrap();
    let path=f.0.join("device-evo-store");
    fs::create_dir(&path).unwrap();
    f.expect(&["app","device-evo-old.bapp","device-evo-store","init"],r#"{"result":"initialized"}"#);
    let serial="设备".repeat(70);
    let reading="完整值".repeat(45);
    f.expect(&["app-current","device-evo-store","register","--raw-text","device-evo-old.bapp","--",&serial,&reading],r#"{"created":1}"#);
    let ids={let s=Store::open(&path).unwrap();(s.graph().outgoing(s.symbols().resolve("devices").unwrap()),s.graph().outgoing(s.symbols().resolve("bval-members-public-values").unwrap()))};
    let new=old.replace("objects DeviceGroup public-group private-group","objects DeviceGroup public-group private-group new-group");
    fs::write(f.0.join("device-evo-new.bapp"),&new).unwrap();
    fs::write(f.0.join("device-evo-widen.bapp"),new.replace("value-use legacy-exact public-values 0 -","value-use legacy-exact public-values 0 -\nvalue-read legacy-exact public-values")).unwrap();
    let before=fs::read(path.join("wal/current.log")).unwrap();
    f.reject(&["app-evolve","device-evo-old.bapp","device-evo-widen.bapp","device-evo-store"]);
    assert_eq!(fs::read(path.join("wal/current.log")).unwrap(),before);
    f.expect(&["app-evolve","device-evo-old.bapp","device-evo-new.bapp","device-evo-store"],r#"{"result":"evolved"}"#);
    f.expect(&["app-current","device-evo-store","read","--raw-text","device-evo-new.bapp","--",&serial,&reading],r#"{"matched":1}"#);
    {let s=Store::open(&path).unwrap();
        assert_eq!(s.graph().outgoing(s.symbols().resolve("devices").unwrap()),ids.0);
        assert_eq!(s.graph().outgoing(s.symbols().resolve("bval-members-public-values").unwrap()),ids.1);
    }
    f.expect(&["app-evolve","device-evo-old.bapp","device-evo-new.bapp","device-evo-store"],r#"{"result":"already-evolved"}"#);
}

#[test]
fn integrated_named_growth_relations_and_exact_readback_share_one_store() {
    let f=Fixture::new();
    exact_read_device_sources(&f);
    let old=EXACT_READ_DEVICE.replace(
        "op legacy-query ungranted-device.bina TextValue - devices:r - 0 matched\nvalue-query legacy-query public-values\n","")
        +"class GroupRole\nobjects GroupRole active\ncollection groups DeviceGroup public-group private-group\n";
    let new=old.replace("objects DeviceGroup public-group private-group","objects DeviceGroup public-group private-group added-group")
        .replace("collection groups DeviceGroup public-group private-group","collection groups DeviceGroup public-group private-group added-group")
        +"relation has-role DeviceGroup GroupRole\nop activate activate.bina DeviceGroup active,has-role groups:w - 1 changed\nop eligible eligible.bina DeviceGroup active,has-role groups:r - 0 matched\n";
    fs::write(f.0.join("cross-v1.bapp"),&old).unwrap();
    fs::write(f.0.join("cross-v2.bapp"),&new).unwrap();
    fs::write(f.0.join("activate.bina"),r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.link(owner:Ref,predicate:Ref,target:Ref)->Bool;
fn main()->Int {let linked:Bool=assert(refs.link(refs.input(1),refs.named("has-role"),refs.named("active")),"link failed");1}"#).unwrap();
    fs::write(f.0.join("eligible.bina"),r#"import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.related(owner:Ref,predicate:Ref,target:Ref)->Bool;
fn main()->Int {if refs.related(refs.input(1),refs.named("has-role"),refs.named("active")){1}else{0}}"#).unwrap();
    let path=f.0.join("cross-store");
    fs::create_dir(&path).unwrap();
    f.expect(&["app","cross-v1.bapp","cross-store","init"],r#"{"result":"initialized"}"#);
    let serial="设备编号".repeat(30);
    let reading="完整读数".repeat(30);
    f.expect(&["app-current","cross-store","register","--raw-text","cross-v1.bapp","--",&serial,&reading],r#"{"created":1}"#);
    f.expect(&["app-current","cross-store","read-one","--raw-text","cross-v1.bapp","--",&serial],&format!(r#"{{"length":{}}}"#,reading.len()));
    let ids={
        let s=Store::open(&path).unwrap();
        (s.symbols().resolve("public-group").unwrap(),
         s.graph().outgoing(s.symbols().resolve("devices").unwrap()),
         s.graph().outgoing(s.symbols().resolve("bval-members-public-values").unwrap()))
    };
    // Every individual candidate retains its grant boundary. The merged
    // declaration must not dispatch a mixed relation/value operation down
    // only one route and silently discard the other grant.
    fs::write(f.0.join("cross-invalid.bapp"),new.replace(
        "op read-one read-one-device.bina TextValue - devices:r - 0 length",
        "op read-one read-one-device.bina TextValue has-role devices:r - 0 length")).unwrap();
    let before=fs::read(path.join("wal/current.log")).unwrap();
    f.reject(&["app-evolve","cross-v1.bapp","cross-invalid.bapp","cross-store"]);
    assert_eq!(fs::read(path.join("wal/current.log")).unwrap(),before);
    f.expect(&["app-evolve","cross-v1.bapp","cross-v2.bapp","cross-store"],r#"{"result":"evolved"}"#);
    f.expect(&["app","cross-v2.bapp","cross-store","eligible","public-group"],r#"{"matched":0}"#);
    f.expect(&["app","cross-v2.bapp","cross-store","eligible","added-group"],r#"{"matched":0}"#);
    f.expect(&["app","cross-v2.bapp","cross-store","activate","public-group"],r#"{"changed":1}"#);
    f.expect(&["app","cross-v2.bapp","cross-store","activate","added-group"],r#"{"changed":1}"#);
    for group in ["public-group","added-group"]{
        f.expect(&["app","cross-v2.bapp","cross-store","eligible",group],r#"{"matched":1}"#);
    }
    f.expect(&["app-current","cross-store","read-one","--raw-text","cross-v2.bapp","--",&serial],&format!(r#"{{"length":{}}}"#,reading.len()));
    f.expect(&["app-current","cross-store","read","--raw-text","cross-v2.bapp","--",&serial,&reading],r#"{"matched":1}"#);
    {let s=Store::open(&path).unwrap();
        assert_eq!(s.symbols().resolve("public-group"),Some(ids.0));
        assert_eq!(s.graph().outgoing(s.symbols().resolve("devices").unwrap()),ids.1);
        assert_eq!(s.graph().outgoing(s.symbols().resolve("bval-members-public-values").unwrap()),ids.2);
    }
    let recheck=fs::read(path.join("wal/current.log")).unwrap();
    f.expect(&["app-evolve","cross-v1.bapp","cross-v2.bapp","cross-store"],r#"{"result":"already-evolved"}"#);
    assert_eq!(fs::read(path.join("wal/current.log")).unwrap(),recheck);
}

#[test]
fn app_text_output_returns_complete_value_and_validates_before_commit() {
    let f=Fixture::new();
    exact_read_device_sources(&f);
    let declaration=EXACT_READ_DEVICE.to_owned()+r#"op read-text read-text.bina TextValue - devices:r - 0 text=value
value-use read-text public-values 0 -
value-read read-text public-values
op register-text register-text.bina TextValue,TextValue public-group devices:r devices 0 text=value
value-use register-text public-values 2 serial,measurement
op register-bad-text register-bad-text.bina TextValue,TextValue public-group devices:r devices 0 text=value
value-use register-bad-text public-values 2 serial,measurement
op empty-text empty-text.bina - - devices:r - 0 text=value
op wrong-type-text constant-int.bina - - devices:r - 0 text=value
op legacy-int empty-text.bina - - devices:r - 0 value
op forbidden-ref ref-result.bina TextValue - devices:r - 0 text=value
value-use forbidden-ref public-values 0 -
"#;
    fs::write(f.0.join("text-output.bapp"),declaration).unwrap();
    fs::write(f.0.join("read-text.bina"),r#"import keys.input(index:Int)->Bytes;
import keys.lookup(value:Bytes)->Ref;
import keys.bytes(value:Ref)->Bytes;
import refs.named(name:Bytes)->Ref;
import refs.find(field:Ref,value:Ref)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
fn main()->Bytes {keys.bytes(refs.get(refs.find(refs.named("serial"),keys.lookup(keys.input(1))),"measurement"))}"#).unwrap();
    let register=r#"import keys.input(index:Int)->Bytes;
import keys.intern(value:Bytes)->Ref;
import refs.input(index:Int)->Ref;
import refs.create(f1:Bytes,v1:Ref,f2:Bytes,v2:Ref,f3:Bytes,v3:Ref)->Ref;
fn main()->Bytes {let device:Ref=refs.create("serial",keys.intern(keys.input(1)),"measurement",keys.intern(keys.input(2)),"device-group",refs.input(1));keys.input(2)}"#;
    fs::write(f.0.join("register-text.bina"),register).unwrap();
    fs::write(f.0.join("register-bad-text.bina"),register.replace(";keys.input(2)}",";bytes(0xff)}")).unwrap();
    fs::write(f.0.join("empty-text.bina"),r#"fn main()->Bytes {""}"#).unwrap();
    fs::write(f.0.join("constant-int.bina"),"fn main()->Int {1}").unwrap();
    fs::write(f.0.join("ref-result.bina"),"import keys.input(i:Int)->Bytes; import keys.lookup(value:Bytes)->Ref; fn main()->Ref {keys.lookup(keys.input(1))}").unwrap();
    let path=f.0.join("text-output-store");
    f.expect(&["app","text-output.bapp","text-output-store","init"],r#"{"result":"initialized"}"#);
    let serial="设备编号".repeat(31);
    let suffix="海".repeat(120);
    let label=format!("设备\"\\\n\r\t\u{1}{suffix}");
    let expected=format!(r#"{{"value":"设备\"\\\n\r\t\u0001{suffix}"}}"#);
    assert!(serial.len()>256&&label.len()>256);
    f.expect(&["app-current","text-output-store","register-text","--raw-text","text-output.bapp","--",&serial,&label],&expected);
    let snapshot=||[fs::read(path.join("kernel.bin")).unwrap(),fs::read(path.join("wal/current.log")).unwrap()];
    let before=snapshot();
    f.expect(&["app-current","text-output-store","read-text","--raw-text","text-output.bapp","--",&serial],&expected);
    f.expect(&["app","text-output.bapp","text-output-store","empty-text"],r#"{"value":""}"#);
    let invalid=f.run(&["app-current","text-output-store","register-bad-text","--raw-text","text-output.bapp","--","bad-serial","payload"]);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("text output must be valid UTF-8"));
    assert_eq!(snapshot(),before,"invalid text must roll back constructor and value interning");
    f.reject(&["app-current","text-output-store","read-text","--raw-text","text-output.bapp","--","bad-serial"]);
    f.reject(&["app","text-output.bapp","text-output-store","wrong-type-text"]);
    f.reject(&["app","text-output.bapp","text-output-store","legacy-int"]);
    f.reject(&["app-current","text-output-store","forbidden-ref","--raw-text","text-output.bapp","--",&serial]);
    assert_eq!(snapshot(),before);
}

#[test]
fn app_text_output_preserves_existing_contract_and_ordinary_atomic_writes() {
    let f=Fixture::new();
    let old=OLD.to_owned()+r#"op write-text write-text.bina Device,Borrower - equipment:w - 1 text=value
op write-invalid write-invalid.bina Device,Borrower - equipment:w - 1 text=value
"#;
    let write=r#"import refs.input(index:Int)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Bytes {let updated:Bool=assert(refs.set(refs.input(1),"held-by",refs.input(2)),"write failed");"updated"}"#;
    fs::write(f.0.join("text-old.bapp"),&old).unwrap();
    fs::write(f.0.join("write-text.bina"),write).unwrap();
    fs::write(f.0.join("write-invalid.bina"),write.replace(";\"updated\"}",";bytes(0xff)}")).unwrap();
    let path=f.0.join("text-write-store");
    f.expect(&["app","text-old.bapp","text-write-store","init"],r#"{"result":"initialized"}"#);
    f.expect(&["app","text-old.bapp","text-write-store","write-text","camera","alice"],r#"{"value":"updated"}"#);
    f.expect(&["app","text-old.bapp","text-write-store","held","camera","alice"],r#"{"held":1}"#);
    let before=fs::read(path.join("wal/current.log")).unwrap();
    let invalid=f.run(&["app","text-old.bapp","text-write-store","write-invalid","camera","bob"]);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("text output must be valid UTF-8"));
    assert_eq!(fs::read(path.join("wal/current.log")).unwrap(),before);
    f.expect(&["app","text-old.bapp","text-write-store","held","camera","alice"],r#"{"held":1}"#);
    let new=old.replace("objects Tag staff","objects Tag staff contractor");
    fs::write(f.0.join("text-new.bapp"),&new).unwrap();
    fs::write(f.0.join("text-invalid-evolution.bapp"),new.replace("equipment:r - 0 held","equipment:r - 0 text=held")).unwrap();
    f.reject(&["app-evolve","text-old.bapp","text-invalid-evolution.bapp","text-write-store"]);
    assert_eq!(fs::read(path.join("wal/current.log")).unwrap(),before);
    f.expect(&["app-evolve","text-old.bapp","text-new.bapp","text-write-store"],r#"{"result":"evolved"}"#);
    f.expect(&["app","text-new.bapp","text-write-store","held","camera","alice"],r#"{"held":1}"#);
    f.expect(&["app","text-new.bapp","text-write-store","write-text","camera","bob"],r#"{"value":"updated"}"#);
    f.expect(&["app","text-new.bapp","text-write-store","held","camera","bob"],r#"{"held":1}"#);
}

#[test]
fn app_record_return_is_typed_and_atomic() {
    let f=Fixture::new();
    let app=OLD.to_owned()+r#"op missing-record missing-record.bina Device,Borrower - equipment:w - 1 record=value
op duplicate-record duplicate-record.bina Device,Borrower - equipment:w - 1 record=value
op double-record double-record.bina Device,Borrower - equipment:w - 1 record=value
op false-record false-record.bina Device,Borrower - equipment:w - 1 record=value
op record record.bina Device,Borrower - equipment:w - 1 record=value
op invalid-record invalid-record.bina Device,Borrower - equipment:w - 1 record=value
"#;
    let program=r#"import refs.input(index:Int)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
import result.record(k:Bytes,v:Bytes,k2:Bytes,v2:Int,k3:Bytes,v3:Bool)->Bool;
fn main()->Bool {let changed:Bool=assert(refs.set(refs.input(1),"held-by",refs.input(2)),"write failed");result.record("name","完整中文文本","count",42,"ok",true)}"#;
    fs::write(f.0.join("record.bapp"),&app).unwrap();
    fs::write(f.0.join("record.bina"),program).unwrap();
    fs::write(f.0.join("invalid-record.bina"),program.replace("\"完整中文文本\"","bytes(0xff)")).unwrap();
    fs::write(f.0.join("duplicate-record.bina"),program.replace("\"count\"","\"name\"")).unwrap();
    let start=program.find("result.record(").unwrap();
    let call=&program[start..program.len()-1];
    fs::write(f.0.join("double-record.bina"),format!("{}let sent:Bool={};{}}}",&program[..start],call,call)).unwrap();
    fs::write(f.0.join("missing-record.bina"),format!("{}true}}",&program[..start])).unwrap();
    fs::write(f.0.join("false-record.bina"),format!("{}let sent:Bool={};false}}",&program[..start],call)).unwrap();
    f.expect(&["app","record.bapp","record-store","init"],r#"{"result":"initialized"}"#);
    f.expect(&["app","record.bapp","record-store","record","camera","alice"],r#"{"value":{"name":"完整中文文本","count":42,"ok":true}}"#);
    let before=fs::read(f.0.join("record-store/wal/current.log")).unwrap();
    for op in ["invalid-record","duplicate-record","double-record","missing-record","false-record"] {
        f.reject(&["app","record.bapp","record-store",op,"camera","bob"]);
        assert_eq!(fs::read(f.0.join("record-store/wal/current.log")).unwrap(),before);
    }
    assert_eq!(fs::read(f.0.join("record-store/wal/current.log")).unwrap(),before);
    f.expect(&["app","record.bapp","record-store","held","camera","alice"],r#"{"held":1}"#);
}

#[test]
fn compatible_operation_only_upgrade_preserves_existing_graph_and_grants() {
    let f=Fixture::new();
    let next=OLD.to_owned()+"op held-again held.bina Device,Borrower - borrowers:r,equipment:r - 0 held\n";
    fs::write(f.0.join("ops-next.bapp"),&next).unwrap();
    fs::write(f.0.join("ops-invalid.bapp"),next.replace("borrowers:r,equipment:r - 0 held","borrowers:r,equipment:w - 0 held")).unwrap();
    f.expect(&["app","old.bapp","ops-store","init"],r#"{"result":"initialized"}"#);
    f.expect(&["app","old.bapp","ops-store","borrow","camera","alice"],r#"{"result":"borrowed"}"#);
    let path=f.0.join("ops-store");
    let before=fs::read(path.join("wal/current.log")).unwrap();
    let (ids,links,nodes)={let s=Store::open(&path).unwrap();(["camera","alice","equipment","held-by"].map(|name|s.symbols().resolve(name).unwrap()),s.graph().links().collect::<std::collections::BTreeSet<_>>(),s.graph().node_count())};
    f.reject(&["app-evolve","old.bapp","ops-invalid.bapp","ops-store"]);
    assert_eq!(fs::read(path.join("wal/current.log")).unwrap(),before);
    f.expect(&["app-evolve","old.bapp","ops-next.bapp","ops-store"],r#"{"result":"evolved"}"#);
    assert!(fs::read(path.join("wal/current.log")).unwrap().starts_with(&before));
    let s=Store::open(&path).unwrap();
    assert_eq!(["camera","alice","equipment","held-by"].map(|name|s.symbols().resolve(name).unwrap()),ids);
    assert_eq!(s.graph().links().collect::<std::collections::BTreeSet<_>>(),links);
    assert_eq!(s.graph().node_count(),nodes);
    drop(s);
    f.expect(&["app","ops-next.bapp","ops-store","held","camera","alice"],r#"{"held":1}"#);
    f.expect(&["app","ops-next.bapp","ops-store","held-again","camera","alice"],r#"{"held":1}"#);
    f.expect(&["app-evolve","old.bapp","ops-next.bapp","ops-store"],r#"{"result":"already-evolved"}"#);
}

#[test]
fn independent_text_domain_and_read_projection_can_extend_live_app() {
    let f=Fixture::new();
    let next=OLD.to_owned()+r#"class NoteValue
class NoteScope
class Note subject:Device content:NoteValue
objects NoteScope notes-scope
collection notes Note
text-domain note-domain NoteValue notes-scope
op attach attach.bina Device,NoteValue - notes:r notes 0 result=1:recorded
value-use attach note-domain 1 content
op read-note read-note.bina Device - notes:r - 0 record=value
value-read read-note note-domain
"#;
    fs::write(f.0.join("note-next.bapp"),&next).unwrap();
    fs::write(f.0.join("attach.bina"),r#"import refs.input(i:Int)->Ref;
import keys.input(i:Int)->Bytes;
import keys.intern(b:Bytes)->Ref;
import refs.create(k:Bytes,v:Ref,k2:Bytes,v2:Ref)->Ref;
fn main()->Int {let note:Ref=refs.create("subject",refs.input(1),"content",keys.intern(keys.input(1)));1}"#).unwrap();
    fs::write(f.0.join("read-note.bina"),r#"import refs.input(i:Int)->Ref;
import refs.named(n:Bytes)->Ref;
import refs.find(field:Ref,value:Ref)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
import keys.bytes(v:Ref)->Bytes;
import result.record(k:Bytes,v:Bytes)->Bool;
fn main()->Bool {let note:Ref=refs.find(refs.named("subject"),refs.input(1));result.record("text",keys.bytes(refs.get(note,"content")))}"#).unwrap();
    f.expect(&["app","old.bapp","note-store","init"],r#"{"result":"initialized"}"#);
    f.expect(&["app","old.bapp","note-store","borrow","camera","alice"],r#"{"result":"borrowed"}"#);
    let path=f.0.join("note-store");
    let before=fs::read(path.join("wal/current.log")).unwrap();
    let (ids,links)={let s=Store::open(&path).unwrap();(["camera","alice","equipment","held-by"].map(|name|s.symbols().resolve(name).unwrap()),s.graph().links().collect::<std::collections::BTreeSet<_>>())};
    f.expect(&["app-evolve","old.bapp","note-next.bapp","note-store"],r#"{"result":"evolved"}"#);
    assert!(fs::read(path.join("wal/current.log")).unwrap().starts_with(&before));
    let s=Store::open(&path).unwrap();
    assert_eq!(["camera","alice","equipment","held-by"].map(|name|s.symbols().resolve(name).unwrap()),ids);
    assert!(links.is_subset(&s.graph().links().collect()));
    drop(s);
    f.expect(&["app","note-next.bapp","note-store","held","camera","alice"],r#"{"held":1}"#);
    f.expect(&["app","note-next.bapp","note-store","attach","camera","text:e4b8ade69687"],r#"{"result":"recorded"}"#);
    f.expect(&["app","note-next.bapp","note-store","read-note","camera"],r#"{"value":{"text":"中文"}}"#);
    let after=fs::read(path.join("wal/current.log")).unwrap();
    let invalid=next.replace("text-domain note-domain NoteValue notes-scope","value-domain note-domain NoteValue notes-scope");
    fs::write(f.0.join("note-invalid.bapp"),invalid).unwrap();
    f.reject(&["app-evolve","note-next.bapp","note-invalid.bapp","note-store"]);
    assert_eq!(fs::read(path.join("wal/current.log")).unwrap(),after);
    f.expect(&["app","note-next.bapp","note-store","read-note","camera"],r#"{"value":{"text":"中文"}}"#);
}
