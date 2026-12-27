//! Local transactional publication of existing checked native interface methods.
//! This never migrates an App declaration, modifies business data, or expands
//! its operation grants. Publication roots are independent of App fingerprint.
use super::*;
const MAX_METHODS: usize = 64;
const MAX_EPOCH: u64 = 4096;
#[derive(Clone, Debug)]
pub(super) struct Publication {
    pub(super) epoch: u64,
    pub(super) methods: BTreeSet<String>,
}
fn root_label(service: &str) -> String {
    format!("biface-publication-root-{service}")
}
fn version_label(service: &str, epoch: u64) -> String {
    format!("biface-publication-{service}-{epoch}")
}
fn read_only(op: &Operation) -> bool {
    op.create.is_none() && op.writes == 0 && op.scopes.iter().all(|(_, w)| !*w)
}
fn identity(app: &App, store: &Store) -> R<(String, NodeId)> {
    App::id(store, &app.fingerprint).map_err(|_| "store is not bound to this app declaration")?;
    let service = app.interface.clone().ok_or("no native interface")?;
    let label = super::interface::root(&service);
    let root = App::id(store, &label)?;
    if store.symbols().label_of(root) != Some(label.as_str()) {
        return Err("interface graph service identity mismatch".into());
    }
    Ok((service, root))
}
/// None denotes the pre-publication, explicit runtime allowlist only mode. A
/// managed root is never implicitly reset when current is corrupt or empty.
pub(super) fn current(app: &App, store: &Store) -> R<Option<Publication>> {
    if app.interface.is_none() {
        return Ok(None);
    }
    let (service, service_root) = identity(app, store)?;
    let root_name = root_label(&service);
    let root = store.symbols().resolve(&root_name);
    let declared = if app.interface_text_reads.is_empty() {
        app.operations.len()
    } else {
        // Text-only publication is the explicit graph subset, not every local
        // constructor/read. Validate every declared member before publishing.
        for name in &app.interface_text_reads { app.checked_public_method(store,name)?; }
        app.interface_text_reads.len()
    };
    let expected = declared + usize::from(root.is_some());
    if store.graph().degree(service_root).0 != expected {
        return Err("interface publication service graph mismatch".into());
    }
    let Some(root) = root else {
        return Ok(None);
    };
    if store.symbols().label_of(root) != Some(root_name.as_str())
        || !store.graph().exists(service_root, root)
        || store.graph().degree(root).0 != 1
    {
        return Err("interface publication root invalid".into());
    }
    let node = store.graph().outgoing(root)[0];
    let prefix = format!("biface-publication-{service}-");
    let label = store
        .symbols()
        .label_of(node)
        .ok_or("publication version label missing")?;
    let epoch = label
        .strip_prefix(&prefix)
        .and_then(|n| n.parse::<u64>().ok())
        .filter(|&n| n > 0 && n <= MAX_EPOCH)
        .ok_or("invalid publication epoch")?;
    if label != version_label(&service, epoch) || store.graph().degree(node).0 > MAX_METHODS + 1 {
        return Err("invalid publication shape".into());
    }
    let mut targets: BTreeSet<_> = store.graph().outgoing(node).into_iter().collect();
    if epoch > 1 {
        let previous = App::id(store, &version_label(&service, epoch - 1))?;
        if !targets.remove(&previous) {
            return Err("publication previous version missing".into());
        }
    }
    let mut methods = BTreeSet::new();
    for method in app.interface_methods()? {
        let id = App::id(store, method.graph_identity())?;
        if targets.remove(&id) {
            if !app.operations.get(&method.name).is_some_and(read_only) {
                return Err("published operation is not read-only".into());
            }
            app.checked_public_method(store, &method.name)?;
            methods.insert(method.name);
        }
    }
    if !targets.is_empty() {
        return Err("unknown publication member".into());
    }
    Ok(Some(Publication { epoch, methods }))
}
fn json(p: Option<&Publication>, changed: bool) -> String {
    match p {
        None => format!("{{\"managed\":false,\"epoch\":0,\"changed\":{changed},\"methods\":[]}}"),
        Some(p) => format!(
            "{{\"managed\":true,\"epoch\":{},\"changed\":{changed},\"methods\":[{}]}}",
            p.epoch,
            p.methods
                .iter()
                .map(|m| format!("\"{m}\""))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}
fn app_and_store(declaration: &Path, dir: &Path) -> R<(App, Store)> {
    let app = App::parse(&read_bounded(declaration, MAX_DECLARATION)?)?;
    let store = Store::open(dir).map_err(|e| e.to_string())?;
    identity(&app, &store)?;
    Ok((app, store))
}
/// Local operator inspection. This is not remote discovery; no secrets or raw
/// graph IDs. The same exclusive Store lock prevents concurrent live updates.
pub fn status(declaration: &Path, dir: &Path) -> R<String> {
    let (app, store) = app_and_store(declaration, dir)?;
    Ok(json(current(&app, &store)?.as_ref(), false))
}
/// Compare-and-swap, explicit local publication of an entire read-only set.
/// Zero methods means managed deny-all, not unmanaged/legacy. Epoch strictly
/// increases on changes, preventing stale ABA requests after revocation.
pub fn publish(declaration: &Path, dir: &Path, expected: u64, ops: &[String]) -> R<String> {
    let (app, mut store) = app_and_store(declaration, dir)?;
    let (service, service_root) = identity(&app, &store)?;
    let previous = current(&app, &store)?;
    let epoch = previous.as_ref().map_or(0, |p| p.epoch);
    if expected != epoch {
        return Err("publication epoch mismatch".into());
    }
    if ops.len() > MAX_METHODS {
        return Err("publication operation budget".into());
    }
    let mut methods = BTreeSet::new();
    let mut members = vec![];
    for op in ops {
        if ["status", "init", "quit"].contains(&op.as_str())
            || !app.operations.get(op).is_some_and(read_only)
            || !methods.insert(op.clone())
        {
            return Err("publication must contain unique declared read-only operations".into());
        }
        let m = app.checked_public_method(&store, op)?;
        members.push(App::id(&store, m.graph_identity())?);
    }
    if previous.as_ref().is_some_and(|p| p.methods == methods) {
        return Ok(json(previous.as_ref(), false));
    }
    let next = epoch
        .checked_add(1)
        .filter(|n| *n <= MAX_EPOCH)
        .ok_or("publication history budget")?;
    let root_name = root_label(&service);
    let version_name = version_label(&service, next);
    if store.symbols().resolve(&version_name).is_some() {
        return Err("publication version identity collision".into());
    }
    let old_root = store.symbols().resolve(&root_name);
    let old_node = if epoch == 0 {
        None
    } else {
        Some(App::id(&store, &version_label(&service, epoch))?)
    };
    let mut delta = store.builder();
    let root = if let Some(root) = old_root {
        root
    } else {
        let root = delta.create_node();
        delta.bind_symbol(&root_name, root);
        delta.connect(service_root, root);
        root
    };
    let node = delta.create_node();
    delta.bind_symbol(&version_name, node);
    if let Some(old) = old_node {
        delta.disconnect(root, old);
        delta.connect(node, old);
    }
    for member in members {
        delta.connect(node, member);
    }
    delta.connect(root, node);
    // One Store transaction publishes the complete new immutable version and
    // swaps current, preserving every business row and prior publication.
    store.commit(&delta.build()).map_err(|e| e.to_string())?;
    Ok(json(
        Some(&Publication {
            epoch: next,
            methods,
        }),
        true,
    ))
}
