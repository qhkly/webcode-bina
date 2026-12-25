//! A single read-only operation and Store ownership boundary for transports.
use super::*;
pub(super) struct ReadService {
    app: App,
    store: Store,
    root: PathBuf,
    allowed: BTreeSet<String>,
    publication_epoch: Option<u64>,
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
        let publication = super::publication::current(&app, &store)?;
        let publication_epoch = publication.as_ref().map(|p| p.epoch);
        if let Some(p) = &publication {
            allowed.retain(|name| p.methods.contains(name));
        }
        if app.interface.is_some() {
            for method in &allowed {
                app.checked_public_method(&store, method)?;
            }
        }
        Ok(Self {
            app,
            store,
            root,
            allowed,
            publication_epoch,
        })
    }
    pub(super) fn len(&self) -> usize {
        self.allowed.len()
    }
    pub(super) fn has_interface(&self) -> bool {
        self.app.interface.is_some()
    }
    pub(super) fn describe(&self) -> R<String> {
        let service = self.app.interface.as_deref().ok_or("no native interface")?;
        let methods = self
            .allowed
            .iter()
            .map(|name| self.app.checked_public_method(&self.store, name))
            .collect::<R<Vec<_>>>()?;
        let view = super::interface::view_version(service, &methods);
        let epoch = self
            .publication_epoch
            .map(|n| format!(",\"publication_epoch\":{n}"))
            .unwrap_or_default();
        Ok(format!(
            "{{\"service\":\"{service}\",\"view_version\":\"{view}\"{epoch},\"methods\":[{}]}}",
            methods
                .iter()
                .map(|m| m.json())
                .collect::<Vec<_>>()
                .join(",")
        ))
    }
    pub(super) fn invoke_versioned(
        &mut self,
        service: &str,
        operation: &str,
        version: &str,
        args: &[String],
    ) -> R<(&str, R<String>)> {
        if self.app.interface.as_deref() != Some(service) || !self.allowed.contains(operation) {
            return Ok(("denied", Err("operation not authorized".into())));
        }
        let method = self.app.checked_public_method(&self.store, operation)?;
        if method.version != version {
            return Ok(("version", Err("version mismatch".into())));
        }
        self.invoke(operation, args)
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
