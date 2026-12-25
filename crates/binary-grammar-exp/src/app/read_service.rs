//! A single read-only operation and Store ownership boundary for transports.
use super::*;
pub(super) struct ReadService {
    app: App,
    store: Store,
    root: PathBuf,
    allowed: BTreeSet<String>,
}
use std::path::PathBuf;
impl ReadService {
    pub(super) fn open(declaration: &Path, dir: &Path, operations: &[String]) -> R<Self> {
        let app = App::parse(&read_bounded(declaration, MAX_DECLARATION)?)?;
        if operations.is_empty() || operations.len() > 64 {
            return Err("read operation allowlist required (1..64)".into());
        }
        let mut allowed = BTreeSet::new();
        for name in operations {
            if ["status", "init", "quit"].contains(&name.as_str())
                || !app.operations.get(name).is_some_and(|op| {
                    op.create.is_none() && op.writes == 0 && op.scopes.iter().all(|(_, w)| !*w)
                })
                || !allowed.insert(name.clone())
            {
                return Err("allowlist must contain unique read-only operations".into());
            }
        }
        let root = declaration
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_owned();
        let store = Store::open(dir).map_err(|e| e.to_string())?;
        App::id(&store, &app.fingerprint)
            .map_err(|_| "store is not bound to this app declaration")?;
        Ok(Self {
            app,
            store,
            root,
            allowed,
        })
    }
    pub(super) fn len(&self) -> usize {
        self.allowed.len()
    }
    pub(super) fn invoke(&mut self, op: &str, args: &[String]) -> R<(&str, R<String>)> {
        if op == "status" && args.is_empty() {
            return Ok((
                "status",
                Ok(format!(
                    "{{\"status\":\"ready\",\"revision\":{}}}",
                    self.store.commits()
                )),
            ));
        }
        let Some(name) = self.allowed.get(op) else {
            return Ok(("denied", Err("operation not authorized".into())));
        };
        let before = self.store.commits();
        let result = self
            .app
            .execute(&mut self.store, &self.root, op, args)
            .map_err(|_| "query rejected".into());
        if before != self.store.commits() {
            return Err("read-only invariant violated".into());
        }
        Ok((name.as_str(), result))
    }
}
