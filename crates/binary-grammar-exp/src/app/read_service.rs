//! A single read-only operation and Store ownership boundary for transports.
use super::*;
pub(super) struct ReadService {
    app: App,
    store: Store,
    root: PathBuf,
    allowed: BTreeSet<String>,
    publication_epoch: Option<u64>,
    // Absent in all ordinary HTTP and Unix read services.
    pilot: Option<CommandPilot>,
}
use std::path::PathBuf;
struct CommandPilot {
    name: String,
    program: compiler::Program,
}
impl ReadService {
    pub(super) fn open(declaration: &Path, dir: &Path, operations: &[String]) -> R<Self> {
        Self::open_inner(declaration, dir, operations, false, false)
    }
    pub(super) fn open_http(declaration: &Path, dir: &Path, operations: &[String]) -> R<Self> {
        Self::open_inner(declaration, dir, operations, false, true)
    }
    fn open_inner(
        declaration: &Path,
        dir: &Path,
        operations: &[String],
        command_pilot: bool,
        text_http: bool,
    ) -> R<Self> {
        let app = App::parse(&read_bounded(declaration, MAX_DECLARATION)?)?;
        let text_read = text_http && !command_pilot && !app.interface_text_reads.is_empty();
        if !app.value_domains.is_empty() && !text_read
            && (!command_pilot || app.interface_command.is_none() || app.interface.is_none())
        {
            return Err(
                "value-domain pilot is local application only unless explicitly command-bound"
                    .into(),
            );
        }
        if operations.is_empty() || operations.len() > 64 {
            return Err("read operation allowlist required (1..64)".into());
        }
        let mut allowed = BTreeSet::new();
        for name in operations {
            if (text_read && !app.interface_text_reads.contains(name)) || ["status", "init", "quit"].contains(&name.as_str())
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
                if text_read {
                    let usage=app.value_uses.get(method).ok_or("missing text read grant")?;
                    crate::value_domain::ValueOverlay::prepare(&store, app.resolve_value_grant(&store, usage)?)?;
                }
            }
        }
        Ok(Self {
            app,
            store,
            root,
            allowed,
            publication_epoch,
            pilot: None,
        })
    }
    /// Explicit local-only pilot. Read publication management remains
    /// read-only: a managed Store cannot bypass it via this experimental mode.
    pub(super) fn open_pilot(
        declaration: &Path,
        dir: &Path,
        command: &str,
        reads: &[String],
    ) -> R<Self> {
        let mut service = Self::open_inner(declaration, dir, reads, true, false)?;
        if service.publication_epoch.is_some() {
            return Err("command pilot disabled for managed publication".into());
        }
        let (declared, digest) = service
            .app
            .interface_command
            .as_ref()
            .ok_or("no declared local command")?;
        if command != declared {
            return Err("command pilot must select the declared command".into());
        }
        if !service.app.value_domains.is_empty() {
            let chosen = service
                .app
                .value_uses
                .get(declared)
                .ok_or("command has no value domain grant")?;
            if chosen.quota == 0
                || service.allowed.iter().any(|name| {
                    service
                        .app
                        .value_uses
                        .get(name)
                        .is_some_and(|u| u.domain != chosen.domain)
                })
            {
                return Err("command pilot read domain must match its declared command".into());
            }
            // Validate the actual bounded graph domain, not just the method
            // signature metadata, before opening the listener.
            crate::value_domain::ValueOverlay::prepare(
                &service.store,
                service.app.resolve_value_grant(&service.store, chosen)?,
            )?;
        }
        service
            .app
            .checked_public_method(&service.store, declared)?;
        let root = service
            .root
            .canonicalize()
            .map_err(|_| "command source directory")?;
        let path = root
            .join(&service.app.operations[declared].source)
            .canonicalize()
            .map_err(|_| "command source missing")?;
        if path.parent() != Some(root.as_path()) {
            return Err("command source outside declaration directory".into());
        }
        let source = read_bounded(&path, compiler::MAX_SOURCE_BYTES)?;
        if format!("{:x}", Sha256::digest(source.as_bytes())) != *digest {
            return Err("command source digest mismatch".into());
        }
        let program = checked_app_program(&source, &path.to_string_lossy())?;
        service.pilot = Some(CommandPilot {
            name: declared.clone(),
            program,
        });
        Ok(service)
    }
    pub(super) fn len(&self) -> usize {
        self.allowed.len()
    }
    pub(super) fn allows_text_wire(&self) -> bool { !self.app.interface_text_reads.is_empty() }
    pub(super) fn has_interface(&self) -> bool {
        self.app.interface.is_some()
    }
    pub(super) fn describe(&self) -> R<String> {
        let service = self.app.interface.as_deref().ok_or("no native interface")?;
        let mut visible = self.allowed.clone();
        if let Some(pilot) = &self.pilot {
            visible.insert(pilot.name.clone());
        }
        let methods = visible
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
        let command = self
            .pilot
            .as_ref()
            .is_some_and(|pilot| pilot.name == operation);
        if self.app.interface.as_deref() != Some(service)
            || (!self.allowed.contains(operation) && !command)
        {
            return Ok(("denied", Err("operation not authorized".into())));
        }
        let method = self.app.checked_public_method(&self.store, operation)?;
        if method.version != version {
            return Ok(("version", Err("version mismatch".into())));
        }
        if command {
            let pilot = self.pilot.as_ref().expect("command pilot");
            let before = self.store.commits();
            let result = self
                .app
                .execute_inner(
                    &mut self.store,
                    &self.root,
                    operation,
                    args,
                    None,
                    Some(&pilot.program),
                    None,
                )
                .map_err(|_| "command rejected; check batch status".into());
            // One root command: either no change (including a replay), or exactly
            // one commit. A reported execution failure must never mask a commit.
            let after = self.store.commits();
            if after < before || after - before > 1 || (result.is_err() && after != before) {
                return Err("command commit invariant violated".into());
            }
            return Ok((pilot.name.as_str(), result));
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
