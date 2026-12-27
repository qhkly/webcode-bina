//! Native public interface graph generated from Bina app operation declarations.
//! This initial bridge verifies the persisted graph against executable source;
//! it is not a second hand-written schema or an arbitrary live source migrator.
use super::*;
const MAX_METHODS: usize = 64;
const MAX_PARAMS: usize = 32;
const MAX_ENUM: usize = 32;
#[derive(Clone)]
pub(super) struct Method {
    pub(super) name: String,
    pub(super) version: String,
    params: Vec<String>,
    revision: String,
    output: String,
    edges: BTreeMap<String, BTreeSet<String>>,
    member: String,
    local_command: bool,
    key_slots: BTreeSet<usize>,
    key_domain: Option<String>,
    value_encoding: Option<ValueEncoding>,
}
const KEY_ENCODING: &str = "key128-lower-hex";
const KEY_ENCODING_NODE: &str = "biface-encoding-key128-lower-hex";
const TEXT_ENCODING: &str = "text15-utf8-lower-hex";
const TEXT_ENCODING_NODE: &str = "biface-encoding-text15-utf8-lower-hex";
fn wire_encoding(encoding: ValueEncoding) -> (&'static str, &'static str) {
    match encoding { ValueEncoding::Key128 => (KEY_ENCODING, KEY_ENCODING_NODE), ValueEncoding::Text => (TEXT_ENCODING, TEXT_ENCODING_NODE) }
}
struct ValueWire<'a> {
    domain: &'a str,
    encoding: ValueEncoding,
    kind: &'a str,
    scope: &'a str,
    quota: usize,
    fields: &'a BTreeSet<String>,
}
impl App {
    fn method_value_wire(&self, operation: &str) -> Option<ValueWire<'_>> {
        let usage = self.value_uses.get(operation)?;
        let domain = self.value_domains.get(&usage.domain)?;
        Some(ValueWire {
            domain: &usage.domain,
            encoding: domain.encoding,
            kind: &domain.kind,
            scope: &domain.scope,
            quota: usage.quota,
            fields: &usage.fields,
        })
    }
}
pub(super) fn root(service: &str) -> String {
    format!("biface-service-{service}")
}
fn hash_parts(parts: impl IntoIterator<Item = String>) -> String {
    let mut h = Sha256::new();
    for part in parts {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part.as_bytes());
    }
    format!("{:x}", h.finalize())
}
fn add(edges: &mut BTreeMap<String, BTreeSet<String>>, a: String, b: String) {
    edges.entry(a).or_default().insert(b);
}
impl Method {
    fn make(
        service: &str,
        name: &str,
        revision: &str,
        op: &Operation,
        command_digest: Option<&str>,
        value_wire: Option<ValueWire<'_>>,
    ) -> R<Self> {
        if op.scopes.len() > 64 || op.constants.len() > 64 {
            return Err("public interface authority budget".into());
        }
        if op.args.len() > MAX_PARAMS {
            return Err("public interface parameter budget".into());
        }
        let mut parts = vec![
            "biface-v1".into(),
            service.into(),
            name.into(),
            revision.into(),
            op.args.len().to_string(),
        ];
        parts.extend(op.args.iter().cloned());
        let output = match &op.output {
            Output::Text(_) => return Err("text output is not a published interface contract".into()),
            Output::Record(_) => return Err("record output is not a published interface contract".into()),
            Output::Int(key) => {
                parts.extend(["int".into(), key.clone()]);
                format!("{{\"kind\":\"Int\",\"field\":\"{key}\"}}")
            }
            Output::Enum(values) => {
                if values.len() > MAX_ENUM {
                    return Err("public interface enum budget".into());
                }
                parts.extend(["enum".into(), values.len().to_string()]);
                let mut cases = vec![];
                for (code, label) in values {
                    parts.extend([code.to_string(), label.clone()]);
                    cases.push(format!("{{\"code\":{code},\"label\":\"{label}\"}}"));
                }
                format!(
                    "{{\"kind\":\"Enum\",\"field\":\"result\",\"fallback_field\":\"result_code\",\"cases\":[{}]}}",
                    cases.join(",")
                )
            }
        };
        // Grants and constants influence observable behavior; bind version to them
        // without exporting raw collection/constant names to dynamic discovery.
        parts.push("authority".into());
        parts.push(op.scopes.len().to_string());
        for (scope, write) in &op.scopes {
            parts.extend([scope.clone(), write.to_string()]);
        }
        parts.push(op.constants.len().to_string());
        parts.extend(op.constants.iter().cloned());
        parts.push(op.create.clone().unwrap_or_default());
        parts.push(op.writes.to_string());
        if op.create_limit > 1 {
            parts.extend(["create-quota".into(), op.create_limit.to_string()]);
        }
        if let Some(digest) = command_digest {
            parts.extend(["local-command-pilot".into(), digest.into()]);
        }
        let key_slots: BTreeSet<usize> = op
            .args
            .iter()
            .enumerate()
            .filter_map(|(i, t)| value_wire.as_ref().filter(|v| v.kind == t).map(|_| i))
            .collect();
        let key_domain = value_wire.as_ref().map(|v| {
            let mut parts = vec![
                "biface-value-domain-v1".to_owned(), service.to_owned(),
                v.domain.to_owned(), v.kind.to_owned(), v.scope.to_owned(),
            ];
            // Preserve all existing Key128 public identities; a text domain
            // must not be confused with another encoding of the same names.
            if v.encoding == ValueEncoding::Text { parts.push(TEXT_ENCODING.into()); }
            hash_parts(parts)
        });
        if let Some(v) = &value_wire {
            if key_slots.is_empty() {
                return Err("value interface has no key slots".into());
            }
            parts.extend([
                "value-wire-v1".into(),
                wire_encoding(v.encoding).0.into(),
                key_domain.clone().expect("value domain"),
                v.domain.into(),
                v.kind.into(),
                v.scope.into(),
                value_members(v.domain),
                v.quota.to_string(),
                v.fields.len().to_string(),
            ]);
            parts.extend(v.fields.iter().cloned());
            parts.push(key_slots.len().to_string());
            parts.extend(key_slots.iter().map(|i| i.to_string()));
        }
        let version = hash_parts(parts);
        let member = format!(
            "biface-method-{}",
            hash_parts([service.to_owned(), name.to_owned()])
        );
        let signature = format!("biface-signature-{version}");
        let mut edges = BTreeMap::new();
        add(&mut edges, member.clone(), signature.clone());
        add(&mut edges, member.clone(), format!("biface-name-{name}"));
        for (i, ty) in op.args.iter().enumerate() {
            let param = format!("biface-param-{version}-{i}");
            add(&mut edges, signature.clone(), param.clone());
            add(&mut edges, param.clone(), ty.clone());
            if key_slots.contains(&i) {
                add(&mut edges, param.clone(), wire_encoding(value_wire.as_ref().expect("value wire").encoding).1.into());
                add(
                    &mut edges,
                    param,
                    format!(
                        "biface-value-domain-id-{}",
                        key_domain.as_deref().expect("key domain")
                    ),
                );
            }
        }
        let authority = format!("biface-authority-{version}");
        add(&mut edges, signature.clone(), authority.clone());
        if let Some(digest) = command_digest {
            add(
                &mut edges,
                authority.clone(),
                "biface-local-command-pilot".into(),
            );
            add(
                &mut edges,
                authority.clone(),
                format!("biface-command-source-{digest}"),
            );
        }
        if let Some(v) = &value_wire {
            let use_node = format!("biface-value-use-{version}");
            add(&mut edges, authority.clone(), use_node.clone());
            add(&mut edges, use_node.clone(), wire_encoding(v.encoding).1.into());
            add(
                &mut edges,
                use_node.clone(),
                format!(
                    "biface-value-domain-id-{}",
                    key_domain.as_deref().expect("value domain")
                ),
            );
            for (role, target) in [
                ("domain", v.domain.to_owned()),
                ("kind", v.kind.to_owned()),
                ("scope", v.scope.to_owned()),
                ("members", value_members(v.domain)),
            ] {
                let binding = format!("biface-value-{role}-{version}");
                add(&mut edges, use_node.clone(), binding.clone());
                add(&mut edges, binding, target);
            }
            add(
                &mut edges,
                use_node.clone(),
                format!("biface-value-quota-{}", v.quota),
            );
            for (i, field) in v.fields.iter().enumerate() {
                let binding = format!("biface-value-field-{version}-{i}");
                add(&mut edges, use_node.clone(), binding.clone());
                add(&mut edges, binding, field.clone());
            }
        }
        for (i, (scope, write)) in op.scopes.iter().enumerate() {
            let grant = format!("biface-grant-{version}-{i}");
            add(&mut edges, authority.clone(), grant.clone());
            add(&mut edges, grant.clone(), scope.clone());
            add(
                &mut edges,
                grant,
                if *write {
                    "biface-write".into()
                } else {
                    "biface-read".into()
                },
            );
        }
        for (i, value) in op.constants.iter().enumerate() {
            let constant = format!("biface-constant-{version}-{i}");
            add(&mut edges, authority.clone(), constant.clone());
            add(&mut edges, constant, value.clone());
        }
        add(
            &mut edges,
            authority.clone(),
            format!("biface-writes-{}", op.writes),
        );
        if op.create_limit > 1 {
            add(
                &mut edges,
                authority.clone(),
                format!("biface-create-quota-{}", op.create_limit),
            );
        }
        if let Some(create) = &op.create {
            let node = format!("biface-create-{version}");
            add(&mut edges, authority, node.clone());
            add(&mut edges, node, create.clone());
        }
        add(
            &mut edges,
            signature.clone(),
            format!("biface-revision-{revision}"),
        );
        let ret = format!("biface-return-{version}");
        add(&mut edges, signature.clone(), ret.clone());
        match &op.output {
            Output::Text(_) => return Err("text output is not a published interface contract".into()),
            Output::Record(_) => return Err("record output is not a published interface contract".into()),
            Output::Int(key) => add(&mut edges, ret, format!("biface-int-{key}")),
            Output::Enum(values) => {
                add(&mut edges, ret.clone(), "biface-enum-result".into());
                for (code, label) in values {
                    let case = format!("biface-case-{version}-{code}");
                    add(&mut edges, ret.clone(), case.clone());
                    add(&mut edges, case, format!("biface-label-{label}"));
                }
            }
        }
        Ok(Self {
            name: name.into(),
            version,
            params: op.args.clone(),
            revision: revision.into(),
            output,
            edges,
            member,
            local_command: command_digest.is_some(),
            key_slots,
            key_domain,
            value_encoding: value_wire.as_ref().map(|v|v.encoding),
        })
    }
    pub(super) fn graph_identity(&self) -> &str {
        &self.member
    }
    pub(super) fn json(&self) -> String {
        let params = self
            .params
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if self.key_slots.contains(&i) {
                    let encoding = wire_encoding(self.value_encoding.expect("value encoding")).0;
                    format!("{{\"position\":{i},\"type\":\"{t}\",\"encoding\":\"{encoding}\",\"value_domain\":\"{}\"}}",self.key_domain.as_deref().expect("key domain"))
                } else {
                    format!("{{\"position\":{i},\"type\":\"{t}\"}}")
                }
            })
            .collect::<Vec<_>>()
            .join(",");
        let command = if self.local_command {
            ",\"local_command_pilot\":true"
        } else {
            ""
        };
        format!(
            "{{\"method\":\"{}\",\"version\":\"{}\",\"revision\":\"{}\",\"params\":[{params}],\"return\":{}{command}}}",
            self.name, self.version, self.revision, self.output
        )
    }
    // Read the public projection from actual, bounded graph edges only after
    // matching the exact executable declaration; aliases cannot be exfiltrated.
    fn decode_public(mut self, store: &Store) -> R<Self> {
        let label = |id| {
            store
                .symbols()
                .label_of(id)
                .ok_or_else(|| "interface graph label missing".to_owned())
        };
        let member = App::id(store, &self.member)?;
        let mut public_name = None;
        let mut public_version = None;
        for child in store.graph().outgoing(member) {
            let value = label(child)?;
            if let Some(n) = value.strip_prefix("biface-name-") {
                public_name = Some(name(n)?);
            } else if let Some(v) = value.strip_prefix("biface-signature-") {
                public_version = Some(v.to_owned());
            } else {
                return Err("unexpected public method relation".into());
            }
        }
        if public_name.as_deref() != Some(self.name.as_str())
            || public_version.as_deref() != Some(self.version.as_str())
        {
            return Err("interface graph method identity mismatch".into());
        }
        let signature = App::id(store, &format!("biface-signature-{}", self.version))?;
        let revision = store
            .graph()
            .outgoing(signature)
            .into_iter()
            .filter_map(|id| {
                store
                    .symbols()
                    .label_of(id)
                    .and_then(|v| v.strip_prefix("biface-revision-"))
            })
            .collect::<Vec<_>>();
        if revision.as_slice() != [self.revision.as_str()] {
            return Err("interface graph revision mismatch".into());
        }
        self.name = public_name.unwrap();
        self.version = public_version.unwrap();
        let mut params = vec![];
        for i in 0..self.params.len() {
            let slot = App::id(store, &format!("biface-param-{}-{i}", self.version))?;
            let targets = store.graph().outgoing(slot);
            let mut ty = None;
            let mut encoded = None;
            let mut domain = None;
            for target in targets {
                let text = label(target)?;
                if text == KEY_ENCODING_NODE || text == TEXT_ENCODING_NODE {
                    if encoded.replace(text).is_some(){return Err("interface graph ambiguous parameter encoding".into());}
                } else if let Some(id) = text.strip_prefix("biface-value-domain-id-") {
                    if domain.replace(id).is_some() {
                        return Err("interface graph ambiguous value domain".into());
                    }
                } else if ty.replace(text).is_some() {
                    return Err("interface graph ambiguous parameter type".into());
                }
            }
            let expected_domain = if self.key_slots.contains(&i) {
                self.key_domain.as_deref()
            } else {
                None
            };
            if ty != Some(self.params[i].as_str())
                || encoded != if self.key_slots.contains(&i) { self.value_encoding.map(|e|wire_encoding(e).1) } else { None }
                || domain != expected_domain
            {
                return Err("interface graph parameter type, encoding or domain mismatch".into());
            }
            params.push(name(ty.unwrap())?);
        }
        let ret = App::id(store, &format!("biface-return-{}", self.version))?;
        let targets = store.graph().outgoing(ret);
        let mut int = None;
        let mut enum_marker = false;
        let mut cases = BTreeMap::new();
        for target in targets {
            let value = label(target)?;
            if let Some(key) = value.strip_prefix("biface-int-") {
                if int.replace(name(key)?).is_some() {
                    return Err("duplicate return field".into());
                }
            } else if value == "biface-enum-result" {
                enum_marker = true;
            } else if let Some(code) = value.strip_prefix(&format!("biface-case-{}-", self.version))
            {
                let code = code.parse::<i64>().map_err(|_| "invalid enum code")?;
                let ts = store.graph().outgoing(target);
                let text = label(ts[0])?
                    .strip_prefix("biface-label-")
                    .ok_or("missing enum label")?;
                cases.insert(code, name(text)?);
            } else {
                return Err("unexpected interface return relation".into());
            }
        }
        let output = if let Some(key) = int {
            if enum_marker || !cases.is_empty() {
                return Err("ambiguous return kind".into());
            }
            format!("{{\"kind\":\"Int\",\"field\":\"{key}\"}}")
        } else if enum_marker {
            let cases = cases
                .iter()
                .map(|(c, l)| format!("{{\"code\":{c},\"label\":\"{l}\"}}"))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                "{{\"kind\":\"Enum\",\"field\":\"result\",\"fallback_field\":\"result_code\",\"cases\":[{cases}]}}"
            )
        } else {
            return Err("missing return kind".into());
        };
        if output != self.output {
            return Err("interface graph return label mismatch".into());
        }
        self.params = params;
        self.output = output;
        Ok(self)
    }
    fn validate_graph(&self, store: &Store, service: &str) -> R<()> {
        let root_label = root(service);
        let root = App::id(store, &root_label)?;
        if store.symbols().label_of(root) != Some(root_label.as_str()) {
            return Err("interface graph service identity mismatch".into());
        }
        let method = App::id(store, &self.member)?;
        if !store.graph().exists(root, method) {
            return Err("interface graph missing method".into());
        }
        for (a, bs) in &self.edges {
            let node = App::id(store, a)?;
            if store.graph().degree(node).0 != bs.len() {
                return Err("interface graph shape mismatch".into());
            }
            for b in bs {
                let target = App::id(store, b)?;
                if !store.graph().exists(node, target) {
                    return Err("interface graph edge mismatch".into());
                }
            }
        }
        Ok(())
    }
}
impl App {
    pub(super) fn interface_methods(&self) -> R<Vec<Method>> {
        let Some(service) = &self.interface else {
            return Ok(vec![]);
        };
        if self.operations.len() > MAX_METHODS {
            return Err("public interface method budget".into());
        }
        let mut method_names = BTreeSet::new();
        let mut public_labels = BTreeMap::new();
        for (method, op) in &self.operations {
            if !self.interface_text_reads.is_empty()&&!self.interface_text_reads.contains(method){continue;}
            if !method_names.insert(binary_symbol::normalize(method)) {
                return Err("ambiguous public method names".into());
            }
            let labels = match &op.output {
                Output::Text(_) => return Err("text output is not a published interface contract".into()),
            Output::Record(_) => return Err("record output is not a published interface contract".into()),
                Output::Int(key) => vec![format!("biface-int-{key}")],
                Output::Enum(cases) => cases
                    .values()
                    .map(|v| format!("biface-label-{v}"))
                    .collect(),
            };
            for label in labels.into_iter().chain(std::iter::once(format!(
                "biface-revision-{}",
                self.interface_versions
                    .get(method)
                    .map(String::as_str)
                    .unwrap_or("1")
            ))) {
                if let Some(old) =
                    public_labels.insert(binary_symbol::normalize(&label), label.clone())
                {
                    if old != label {
                        return Err("ambiguous public interface labels".into());
                    }
                }
            }
        }
        self.operations
            .iter()
            .filter(|(n,_)|self.interface_text_reads.is_empty()||self.interface_text_reads.contains(*n))
            .map(|(n, o)| {
                Method::make(
                    service,
                    n,
                    self.interface_versions
                        .get(n)
                        .map(String::as_str)
                        .unwrap_or("1"),
                    o,
                    self.interface_command
                        .as_ref()
                        .filter(|(command, _)| command == n)
                        .map(|(_, digest)| digest.as_str()),
                    self.method_value_wire(n),
                )
            })
            .collect()
    }
    pub(super) fn install_interface(&self, world: &mut World) -> R<()> {
        let Some(service) = &self.interface else {
            return Ok(());
        };
        let root = world.intern(&root(service));
        for m in self.interface_methods()? {
            let member = world.intern(&m.member);
            world
                .graph
                .connect(root, member)
                .map_err(|e| e.to_string())?;
            for (a, bs) in m.edges {
                let src = world.intern(&a);
                for b in bs {
                    let target = world.intern(&b);
                    world
                        .graph
                        .connect(src, target)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(())
    }
    pub(super) fn checked_public_method(&self, store: &Store, name: &str) -> R<Method> {
        if !self.interface_text_reads.is_empty()&&!self.interface_text_reads.contains(name){return Err("method not declared for text read interface".into());}
        let service = self.interface.as_deref().ok_or("no native interface")?;
        let op = self.operations.get(name).ok_or("unknown method")?;
        let m = Method::make(
            service,
            name,
            self.interface_versions
                .get(name)
                .map(String::as_str)
                .unwrap_or("1"),
            op,
            self.interface_command
                .as_ref()
                .filter(|(command, _)| command == name)
                .map(|(_, digest)| digest.as_str()),
            self.method_value_wire(name),
        )?;
        m.validate_graph(store, service)?;
        m.decode_public(store)
    }
}
pub(super) fn view_version(service: &str, methods: &[Method]) -> String {
    let mut parts = vec!["biface-view-v1".into(), service.into()];
    for m in methods {
        parts.extend([m.name.clone(), m.version.clone()]);
    }
    hash_parts(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_is_method_semantics_not_source_file_or_view() {
        let raw = include_str!("../../../../examples/order-system/mall.bapp");
        let base = format!("{raw}\ninterface mall-public\n");
        let version = |text: &str| {
            App::parse(text)
                .unwrap()
                .interface_methods()
                .unwrap()
                .into_iter()
                .find(|m| m.name == "stock")
                .unwrap()
                .version
        };
        let reserve_version = |text: &str| {
            App::parse(text)
                .unwrap()
                .interface_methods()
                .unwrap()
                .into_iter()
                .find(|m| m.name == "reserve")
                .unwrap()
                .version
        };
        let legacy = reserve_version(&base);
        assert_eq!(
            legacy,
            reserve_version(&base.replace("orders 1 result=", "orders:1 1 result="))
        );
        assert_ne!(
            legacy,
            reserve_version(&base.replace("orders 1 result=", "orders:2 1 result="))
        );
        let a = version(&base);
        assert_eq!(
            a,
            version(&base.replace("reference-mall-stock.bina", "renamed.bina"))
        );
        assert_ne!(a, version(&format!("{base}\ninterface-version stock 2\n")));
        assert_ne!(
            a,
            version(&base.replace(
                "Product available stock:r,orders:r - 0 stock",
                "Product available stock:r - 0 stock"
            ))
        );
        assert!(App::parse(&format!("{base}\ninterface-version unknown 2\n")).is_err());
        assert!(
            App::parse(&base.replace("interface mall-public", "interface biface-internal"))
                .is_err()
        );
    }
    #[test]
    fn pilot_command_marker_and_source_are_part_of_version() {
        let sample = include_str!("../../../../examples/order-system/mall-command-pilot.bapp");
        let get = |raw: &str, name: &str| {
            App::parse(raw)
                .unwrap()
                .interface_methods()
                .unwrap()
                .into_iter()
                .find(|m| m.name == name)
                .unwrap()
        };
        let actual = get(sample, "purchase");
        let marker = sample
            .lines()
            .find(|l| l.starts_with("interface-command "))
            .unwrap();
        let ordinary = sample.replace(marker, "");
        assert_ne!(actual.version, get(&ordinary, "purchase").version);
        assert!(!get(&ordinary, "purchase").local_command);
        assert!(actual.local_command);
        let altered = sample.replace(
            marker,
            &format!("interface-command purchase {}", "1".repeat(64)),
        );
        assert_ne!(actual.version, get(&altered, "purchase").version);
        assert_eq!(
            get(sample, "stock").version,
            get(&ordinary, "stock").version
        );
        for invalid in [
            sample.replace("interface-version purchase 1", ""),
            sample.replace(
                marker,
                &format!("interface-command stock {}", "1".repeat(64)),
            ),
            format!("{sample}\n{marker}\n"),
            sample.replace(marker, "interface-command purchase invalid"),
        ] {
            assert!(App::parse(&invalid).is_err());
        }
    }
    #[test]
    fn dynamic_wire_version_binds_canonical_slots_domain_and_grants() {
        let raw = include_str!("../../../../examples/order-system/mall-dynamic-command-pilot.bapp");
        let get = |text: &str, method: &str| {
            App::parse(text)
                .unwrap()
                .interface_methods()
                .unwrap()
                .into_iter()
                .find(|m| m.name == method)
                .unwrap()
        };
        let purchase = get(raw, "purchase");
        let status = get(raw, "batch-status");
        let stock = get(raw, "stock");
        assert_eq!(purchase.key_slots, BTreeSet::from([0, 2, 4]));
        assert_eq!(status.key_slots, BTreeSet::from([0]));
        assert_eq!(purchase.key_domain, status.key_domain);
        assert!(stock.key_domain.is_none());
        let smaller = raw.replace(
            "value-use purchase mall-keys 3 ",
            "value-use purchase mall-keys 2 ",
        );
        assert_ne!(purchase.version, get(&smaller, "purchase").version);
        assert_eq!(purchase.key_domain, get(&smaller, "purchase").key_domain);
        assert_eq!(stock.version, get(&smaller, "stock").version);
        assert_eq!(status.version, get(&smaller, "batch-status").version);
        let scope = raw.replace(
            "value-domain mall-keys KeyIdentity mall-key-scope",
            "value-domain mall-keys KeyIdentity buyer-b",
        );
        assert_ne!(purchase.version, get(&scope, "purchase").version);
        assert_ne!(purchase.key_domain, get(&scope, "purchase").key_domain);
        assert_ne!(status.version, get(&scope, "batch-status").version);
        assert_eq!(stock.version, get(&scope, "stock").version);
        let reordered = raw.replace(
            "KeyIdentity,Product,KeyIdentity,Product,KeyIdentity",
            "Product,KeyIdentity,KeyIdentity,Product,KeyIdentity",
        );
        assert_ne!(purchase.version, get(&reordered, "purchase").version);
        assert_eq!(purchase.key_domain, get(&reordered, "purchase").key_domain);
        let marker = raw
            .lines()
            .find(|l| l.starts_with("interface-command "))
            .unwrap();
        assert!(App::parse(&raw.replace(marker, "")).is_err());
        assert!(App::parse(&raw.replace("interface-version batch-status 1", "")).is_err());
        assert!(
            App::parse(&raw.replace("order-batch,request", "order-batch,order-product")).is_err()
        );
    }
}
