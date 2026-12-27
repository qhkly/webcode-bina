//! Small local application declaration adapter. The existing graph is the only
//! persisted schema/data representation; this is a checked bootstrap and grant
//! configuration, not a second ORM or an authorization service.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod local_service;
pub mod http_service;
mod read_service;
mod evolution;
pub use evolution::{evolve_cli,evolve_cli_with_defaults};
mod interface;
pub mod publication;
use crate::reference_io::{SessionMemory,ResultContract};
use crate::typed_reference_io::{run_typed_collection_impl,run_typed_point_collection,run_scalar_count,scalar_count_program,AuthorityCache};
use crate::value_domain::{ValueBinding,ValueGrant,ValueEncoding,SequenceBinding,MAX_SEQUENCE_RANGES,install_layout};
use crate::{
    compiler::{self, Ty, Val},
    grammar::{FactSpec, World},
    persist,
    typed_reference_io::{
        CollectionGrant,
        CreateGrant, Vocabulary,
    },
};
use binary_core::NodeId;
use binary_storage::Store;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

type R<T> = Result<T, String>;
const MAX_DECLARATION: usize = 64 * 1024;
const MAX_APP_EFFECTS:usize=64;
const VOCAB: [&str; 3] = ["instance-of", "has-field", "value-type"];
type Fields = BTreeMap<String, String>;
#[derive(Debug)]
struct Object {
    class: String,
    values: Fields,
}
#[derive(Debug)]
struct Collection {
    class: String,
    members: Vec<String>,
}
#[derive(Debug,PartialEq,Eq)]
struct Operation {
    source: String,
    args: Vec<String>,
    constants: Vec<String>,
    scopes: Vec<(String, bool)>,
    create: Option<String>,
    create_limit:usize,
    writes: usize,
    output: Output,
}
#[derive(Debug,PartialEq,Eq)]
enum Output {
    Int(String),
    Enum(BTreeMap<i64, String>),
    Text(String),
    Record(String),
}
#[derive(Debug)]
struct ArtifactBinding{
    anchor:String,unit_field:String,unit_key_field:String,state_field:String,enabled_state:String,version_field:String,version_owner_field:String,
    definition_field:String,digest_field:String,dependency_field:String,dependency_anchor_field:String,dependency_target_field:String,scope_field:String,
    target_field:String,target:String,digest_prefix:String,sources:Vec<String>,
}
#[derive(Clone)]
struct ArtifactIdentity{receipt_anchor:NodeId,key:String,dependency_hash:Vec<u8>}
#[derive(Debug,PartialEq,Eq)]
struct ValueDomainDecl{kind:String,scope:String,encoding:ValueEncoding}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum ValueUseMode{Exact,Slice,Read,Sequence,Query,ExactRead}
#[derive(Debug,PartialEq,Eq)]
struct SequenceDecl{ordered_fields:Vec<String>,extent_field:String,extents:Vec<String>}
#[derive(Debug,PartialEq,Eq)]
struct ValueUseDecl{domain:String,quota:usize,fields:BTreeSet<String>,mode:ValueUseMode,sequence:Option<SequenceDecl>}
// An explicit read-only exact grant and a readback grant may compose for
// the same domain. Other duplicates remain invalid; old grants are unchanged.
fn put_value_binding(uses:&mut BTreeMap<String,ValueUseDecl>,operation:String,next:ValueUseDecl)->R<()>{
    if let Some(previous)=uses.get_mut(&operation){
        if !matches!((previous.mode,next.mode),(ValueUseMode::Exact,ValueUseMode::Read)|(ValueUseMode::Read,ValueUseMode::Exact))
            || previous.domain!=next.domain || previous.quota!=0 || next.quota!=0
            || !previous.fields.is_empty() || !next.fields.is_empty(){
            return Err("duplicate or incompatible value declaration".into());
        }
        previous.mode=ValueUseMode::ExactRead;
        Ok(())
    }else{
        put(uses,operation,next)
    }
}
fn value_members(root:&str)->String{format!("bval-members-{root}")}
#[derive(Debug)]
pub struct App {
    fingerprint: String,
    interface:Option<String>,
    interface_versions:BTreeMap<String,String>,
    interface_command:Option<(String,String)>,
    interface_text_reads:BTreeSet<String>,
    value_domains:BTreeMap<String,ValueDomainDecl>,
    value_uses:BTreeMap<String,ValueUseDecl>,
    classes: BTreeMap<String, Fields>,
    relations: BTreeMap<String, (String,String)>,
    objects: BTreeMap<String, Object>,
    collections: BTreeMap<String, Collection>,
    operations: BTreeMap<String, Operation>,
    point_operations: BTreeSet<String>,
    artifacts:BTreeMap<String,ArtifactBinding>,
    defaults: BTreeMap<(String, String), String>,
}
fn name(s: &str) -> R<String> {
    if s.is_empty()
        || s.len() > 80
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(format!("invalid declaration name {s}"));
    }
    if ["bapp-v1-","bapp-app-identity","bapp-evo-","bopt-receipt-","bopt-payload-","bopt-compiler-","biface-"].iter().any(|prefix|binary_symbol::normalize(s).starts_with(prefix)) {
        return Err("reserved application or artifact namespace".into());
    }
    Ok(s.into())
}
fn read_bounded(path: &Path, max: usize) -> R<String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    file.take((max + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > max {
        return Err("app input file too large".into());
    }
    String::from_utf8(data).map_err(|_| "app input must be UTF-8".into())
}
fn pair(s: &str, separator: char) -> R<(String, String)> {
    let (key, value) = s
        .split_once(separator)
        .ok_or_else(|| format!("expected key{separator}value"))?;
    Ok((name(key)?, name(value)?))
}
fn put<K: Ord, V>(map: &mut BTreeMap<K, V>, key: K, val: V) -> R<()> {
    if map.insert(key, val).is_some() {
        return Err("duplicate declaration".into());
    }
    Ok(())
}
fn list(s: &str) -> R<Vec<String>> {
    if s == "-" {
        return Ok(Vec::new());
    }
    s.split(',').map(name).collect()
}
fn fields(tokens: &[&str], separator: char) -> R<Fields> {
    let mut result = BTreeMap::new();
    for token in tokens {
        let (key, value) = pair(token, separator)?;
        put(&mut result, key, value)?;
    }
    Ok(result)
}
fn output(s: &str) -> R<Output> {
    if let Some(mapping) = s.strip_prefix("result=") {
        let mut result = BTreeMap::new();
        for entry in mapping.split(',') {
            let (key, value) = entry.split_once(':').ok_or("invalid result mapping")?;
            put(
                &mut result,
                key.parse::<i64>().map_err(|_| "invalid result code")?,
                name(value)?,
            )?;
        }
        Ok(Output::Enum(result))
    } else if let Some(key)=s.strip_prefix("record=") {
        Ok(Output::Record(name(key)?))
    } else if let Some(key)=s.strip_prefix("text=") {
        Ok(Output::Text(name(key)?))
    } else {
        Ok(Output::Int(name(s)?))
    }
}
// JSON string encoding is independent of graph identities. Text is validated
// as UTF-8 by the invocation result contract before its transaction commits.
fn json_text(value:&str)->String {
    use std::fmt::Write;
    let mut out=String::from("\"");
    for c in value.chars(){match c{
        '\"'=>out.push_str("\\\""),
        '\\'=>out.push_str("\\\\"),
        '\n'=>out.push_str("\\n"),
        '\r'=>out.push_str("\\r"),
        '\t'=>out.push_str("\\t"),
        c if c<'\u{20}'=>{let _=write!(out,"\\u{:04x}",c as u32);},
        c=>out.push(c),
    }}
    out.push('\"');
    out
}
impl App {
    pub fn parse(text: &str) -> R<Self> {
        if text.len() > MAX_DECLARATION {
            return Err("app declaration too large".into());
        }
        let mut app = Self {
            fingerprint: format!("bapp-v1-{:x}", Sha256::digest(text.as_bytes())),
            interface:None,
            interface_versions:BTreeMap::new(),
            interface_command:None,
            interface_text_reads:BTreeSet::new(),
            value_domains:BTreeMap::new(),
            value_uses:BTreeMap::new(),
            classes: BTreeMap::new(),
            relations: BTreeMap::new(),
            objects: BTreeMap::new(),
            collections: BTreeMap::new(),
            operations: BTreeMap::new(),
            point_operations: BTreeSet::new(),
            artifacts:BTreeMap::new(),
            defaults:BTreeMap::new(),
        };
        let mut lines = text
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty() && !line.trim_start().starts_with('#'));
        if lines.next().map(|(_, l)| l.trim()) != Some("bapp 1") {
            return Err("expected bapp 1".into());
        }
        for (index, line) in lines {
            let tokens: Vec<_> = line.split_whitespace().collect();
            let parsed = (|| -> R<()> {
                match tokens.as_slice() {
                    ["default",class,field,value] => put(&mut app.defaults,(name(class)?,name(field)?),name(value)?),
                    ["point", operation] => {
                        if !app.point_operations.insert(name(operation)?) {
                            return Err("duplicate point operation".into());
                        }
                        Ok(())
                    },
                    ["interface",label] => {if app.interface.is_some(){return Err("duplicate interface identity".into());}app.interface=Some(name(label)?);Ok(())},
                    ["interface-version",operation,version] => put(&mut app.interface_versions,name(operation)?,name(version)?),
                    ["interface-text-read",operation] => {if !app.interface_text_reads.insert(name(operation)?){return Err("duplicate interface text read".into());}Ok(())},
                    ["interface-command",operation,digest] => {
                        if app.interface_command.is_some() || digest.len()!=64 || !digest.bytes().all(|b|b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
                            return Err("one local command and lowercase sha256 source digest required".into());
                        }
                        app.interface_command=Some((name(operation)?,digest.to_string()));
                        Ok(())
                    },
                    ["value-domain",root,kind,scope] => put(&mut app.value_domains,name(root)?,ValueDomainDecl{kind:name(kind)?,scope:name(scope)?,encoding:ValueEncoding::Key128}),
                    ["text-domain",root,kind,scope] => put(&mut app.value_domains,name(root)?,ValueDomainDecl{kind:name(kind)?,scope:name(scope)?,encoding:ValueEncoding::Text}),
                    [mode @ ("value-use"|"slice-use"),operation,domain,quota,targets] => {
                        let quota=quota.parse::<usize>().map_err(|_|"invalid value quota")?;
                        let listed=list(targets)?;
                        let fields=listed.iter().cloned().collect::<BTreeSet<_>>();
                        if fields.len()!=listed.len()||quota>4{return Err("invalid value quota or duplicate field".into());}
                        put_value_binding(&mut app.value_uses,name(operation)?,ValueUseDecl{domain:name(domain)?,quota,fields,mode:if *mode=="slice-use"{ValueUseMode::Slice}else{ValueUseMode::Exact},sequence:None})
                    },
                    ["value-read",operation,domain] => put_value_binding(&mut app.value_uses,name(operation)?,ValueUseDecl{domain:name(domain)?,quota:0,fields:BTreeSet::new(),mode:ValueUseMode::Read,sequence:None}),
                    ["value-query",operation,domain] => put(&mut app.value_uses,name(operation)?,ValueUseDecl{domain:name(domain)?,quota:0,fields:BTreeSet::new(),mode:ValueUseMode::Query,sequence:None}),
                    ["sequence-use",operation,domain,ordered,extent_field,extents] => {
                        let ordered_fields=list(ordered)?;
                        let extents=list(extents)?;
                        let fields=ordered_fields.iter().cloned().collect::<BTreeSet<_>>();
                        if fields.len()!=MAX_SEQUENCE_RANGES || ordered_fields.len()!=MAX_SEQUENCE_RANGES || extents.len()!=MAX_SEQUENCE_RANGES || extents.iter().collect::<BTreeSet<_>>().len()!=MAX_SEQUENCE_RANGES{
                            return Err("invalid whole sequence descriptor".into());
                        }
                        put(&mut app.value_uses,name(operation)?,ValueUseDecl{domain:name(domain)?,quota:MAX_SEQUENCE_RANGES,fields,mode:ValueUseMode::Sequence,sequence:Some(SequenceDecl{ordered_fields,extent_field:name(extent_field)?,extents})})
                    },
                    ["class", label, rest @ ..] => {
                        put(&mut app.classes, name(label)?, fields(rest, ':')?)
                    }
                    ["object", class, label, rest @ ..] => put(
                        &mut app.objects,
                        name(label)?,
                        Object {
                            class: name(class)?,
                            values: fields(rest, '=')?,
                        },
                    ),
                    ["objects", class, labels @ ..] if !labels.is_empty() => {
                        for label in labels {
                            put(
                                &mut app.objects,
                                name(label)?,
                                Object {
                                    class: name(class)?,
                                    values: BTreeMap::new(),
                                },
                            )?;
                        }
                        Ok(())
                    }
                    ["relation", label, subject, target] => put(&mut app.relations,name(label)?,(name(subject)?,name(target)?)),
                    ["collection", label, class, members @ ..] => put(
                        &mut app.collections,
                        name(label)?,
                        Collection {
                            class: name(class)?,
                            members: members.iter().map(|x| name(x)).collect::<R<_>>()?,
                        },
                    ),
                    ["artifact",op,anchor,unit,unit_key,state,version,version_owner,definition,digest,dependency,dep_anchor,dep_target,scope,target_field,target,prefix,sources]=>{
                        let (state_field,enabled_state)=pair(state,':')?;
                        let sources=list(sources)?;
                        if sources.is_empty()||sources.len()>8||sources.iter().collect::<BTreeSet<_>>().len()!=sources.len(){return Err("artifact dependency budget or duplicate".into());}
                        put(&mut app.artifacts,name(op)?,ArtifactBinding{
                            anchor:name(anchor)?,unit_field:name(unit)?,unit_key_field:name(unit_key)?,state_field,enabled_state,
                            version_field:name(version)?,version_owner_field:name(version_owner)?,definition_field:name(definition)?,digest_field:name(digest)?,
                            dependency_field:name(dependency)?,dependency_anchor_field:name(dep_anchor)?,dependency_target_field:name(dep_target)?,scope_field:name(scope)?,target_field:name(target_field)?,
                            target:name(target)?,digest_prefix:name(prefix)?,sources,
                        })
                    }
                    ["op", label, source, args, constants, grants, create, writes, result] => {
                        let stem = source
                            .strip_suffix(".bina")
                            .ok_or("expected local .bina source")?;
                        name(stem)?;
                        let mut scopes = Vec::new();
                        for grant in grants.split(',') {
                            let (root, mode) = pair(grant, ':')?;
                            let writable = match mode.as_str() {
                                "r" => false,
                                "w" => true,
                                _ => return Err("expected r or w grant".into()),
                            };
                            scopes.push((root, writable));
                        }
                        let writes = writes
                            .parse::<usize>()
                            .map_err(|_| "invalid write budget")?;
                        if writes > MAX_APP_EFFECTS {
                            return Err("write budget exceeds app limit".into());
                        }
                        let (create,create_limit)=if *create=="-"{(None,0)}else if let Some((root,quota))=create.split_once(':'){
                            let quota=quota.parse::<usize>().map_err(|_|"invalid creation budget")?;
                            if quota==0||quota>MAX_APP_EFFECTS||quota>1&&writes+quota>MAX_APP_EFFECTS{return Err("creation budget exceeds app effect limit".into());}
                            (Some(name(root)?),quota)
                        }else{(Some(name(create)?),1)};
                        put(
                            &mut app.operations,
                            name(label)?,
                            Operation {
                                source: source.to_string(),
                                args: list(args)?,
                                constants: list(constants)?,
                                scopes,
                                create,
                                create_limit,
                                writes,
                                output: output(result)?,
                            },
                        )
                    }
                    _ => Err("invalid app declaration record".into()),
                }
            })();
            parsed.map_err(|e| format!("app line {}: {e}", index + 1))?;
        }
        // Explicit defaults fill omitted seed relations; no default is inferred.
        for object in app.objects.values_mut() {
            for ((class, field), value) in &app.defaults {
                if &object.class == class {
                    object.values.entry(field.clone()).or_insert_with(|| value.clone());
                }
            }
        }
        app.validate()?;
        Ok(app)
    }
    fn validate(&self) -> R<()> {
        let mut names = BTreeSet::new();
        let mut unique = |label: &str| -> R<()> {
            if !names.insert(binary_symbol::normalize(label)) {
                return Err(format!("duplicate graph name {label}"));
            }
            Ok(())
        };
        for label in VOCAB {
            unique(label)?;
        }
        unique(&self.fingerprint)?;
        unique(crate::typed_reference_io::APP_DEFAULT_RELATION)?;
        if !self.relations.is_empty(){unique(crate::typed_reference_io::APP_RELATION_SOURCE)?;}
        for (class, fields) in &self.classes {
            unique(class)?;
            for (field, ty) in fields {
                unique(field)?;
                if !self.classes.contains_key(ty) {
                    return Err(format!("unknown field type {ty}"));
                }
            }
        }
        for (predicate,(source,target)) in &self.relations {
            unique(predicate)?;
            if !self.classes.contains_key(source)||!self.classes.contains_key(target){
                return Err("unknown standalone relation endpoint type".into());
            }
        }
        for (label, obj) in &self.objects {
            unique(label)?;
            let fields = self.classes.get(&obj.class).ok_or("unknown object class")?;
            if !fields.keys().eq(obj.values.keys()) {
                return Err(format!("incomplete or unknown fields on {label}"));
            }
            for (field, target) in &obj.values {
                if self.objects.get(target).map(|x| &x.class) != fields.get(field) {
                    return Err(format!("wrong field value type on {label}.{field}"));
                }
            }
        }
        for ((class, field), value) in &self.defaults {
            let ty = self.classes.get(class).and_then(|fields| fields.get(field))
                .ok_or("default must designate a declared field")?;
            if self.objects.get(value).map(|obj| &obj.class) != Some(ty) {
                return Err("default has wrong field value type".into());
            }
        }
        let mut members = BTreeSet::new();
        for (label, collection) in &self.collections {
            unique(label)?;
            if !self.classes.contains_key(&collection.class) {
                return Err("unknown collection class".into());
            }
            for member in &collection.members {
                if !members.insert(member) {
                    return Err("overlapping collection members".into());
                }
                if self.objects.get(member).map(|x| &x.class) != Some(&collection.class) {
                    return Err(format!("wrong collection member type {member}"));
                }
            }
        }
        let value_kinds=self.value_domains.values().map(|d|d.kind.as_str()).collect::<BTreeSet<_>>();
        // Explicitly marked exact-text methods form a separate read-only HTTP
        // interface. All other value-domain methods remain local, including
        // constructors and Key128 commands. Old command pilots are unchanged.
        if !self.interface_text_reads.is_empty() {
            if self.interface.is_none() || self.interface_command.is_some(){
                return Err("text read interface requires an interface without a command".into());
            }
            for method in &self.interface_text_reads {
                let op=self.operations.get(method).ok_or("unknown interface text read")?;
                let u=self.value_uses.get(method).ok_or("text read requires explicit value use")?;
                let d=self.value_domains.get(&u.domain).ok_or("unknown text read domain")?;
                if !self.interface_versions.contains_key(method) || ["status","init","quit"].contains(&method.as_str())
                    || d.encoding!=ValueEncoding::Text || !matches!(u.mode,ValueUseMode::Exact)
                    || u.quota!=0 || !u.fields.is_empty() || op.create.is_some() || op.writes!=0 || op.scopes.iter().any(|(_,w)|*w){
                    return Err("interface text read requires explicit version, exact text domain and zero write authority".into());
                }
            }
        } else if self.interface.is_some() && self.value_domains.values().any(|d|d.encoding==ValueEncoding::Text){
            return Err("text domains are local only; no remote interface without explicit text read".into());
        }
        if !self.value_domains.is_empty(){
            if !self.artifacts.is_empty(){return Err("value-domain native artifacts are not supported".into());}
            if self.interface.is_some() && self.interface_text_reads.is_empty() {
                let command=self.interface_command.as_ref().ok_or("dynamic interface requires explicit command pilot")?;
                if !self.value_uses.get(&command.0).is_some_and(|u|u.quota>0) ||
                    self.value_uses.keys().any(|n|!self.interface_versions.contains_key(n)){
                    return Err("dynamic command pilot requires a value-bound command and explicit versions".into());
                }
            }
        }
        let mut kind_encodings=BTreeMap::new();
        for (root,d) in &self.value_domains {
            if kind_encodings.insert(&d.kind,d.encoding).is_some_and(|previous|previous!=d.encoding){
                return Err("value kind cannot mix key and text encodings".into());
            }
            unique(root)?;
            unique(&value_members(root))?;
            if !self.classes.get(&d.kind).is_some_and(|fields|fields.is_empty())||
                !self.objects.contains_key(&d.scope)||
                self.objects.values().any(|o|o.class==d.kind)||
                self.collections.values().any(|c|c.class==d.kind){
                return Err("value domain requires empty nominal kind, fixed scope and no ordinary objects or collection".into());
            }
        }
        for (operation,u) in &self.value_uses {
            let op=self.operations.get(operation).ok_or("unknown value operation")?;
            let domain=self.value_domains.get(&u.domain).ok_or("unknown value domain")?;
            let dynamic=op.args.iter().filter(|c|value_kinds.contains(c.as_str())).collect::<Vec<_>>();
            let valid_mode=match u.mode{
                ValueUseMode::Exact=>!dynamic.is_empty()&&dynamic.len()<=4,
                ValueUseMode::ExactRead=>!dynamic.is_empty()&&dynamic.len()<=4&&domain.encoding==ValueEncoding::Text&&u.quota==0&&self.interface.is_none(),
                ValueUseMode::Slice|ValueUseMode::Sequence=>dynamic.len()==1&&domain.encoding==ValueEncoding::Text,
                ValueUseMode::Read=>dynamic.is_empty()&&domain.encoding==ValueEncoding::Text&&u.quota==0,
                ValueUseMode::Query=>dynamic.len()==1&&domain.encoding==ValueEncoding::Text&&u.quota==0,
            };
            if !valid_mode||dynamic.iter().any(|c|c.as_str()!=domain.kind)||
                op.writes+op.create_limit+u.quota>MAX_APP_EFFECTS {
                return Err("invalid value input or root effect budget".into());
            }
            if let Some(sequence)=&u.sequence{
                let create=op.create.as_ref().and_then(|root|self.collections.get(root)).ok_or("whole sequence needs one constructor")?;
                let class=self.classes.get(&create.class).ok_or("unknown whole sequence constructor")?;
                let extent_kind=class.get(&sequence.extent_field).ok_or("whole sequence extent field absent")?;
                if op.create_limit!=1 || op.writes!=0 || op.scopes.iter().any(|(_,w)|*w)
                    || class.len()!=MAX_SEQUENCE_RANGES+1 || u.fields.contains(&sequence.extent_field)
                    || sequence.extents.iter().any(|value|self.objects.get(value).map(|o|&o.class)!=Some(extent_kind)||!op.constants.contains(value)){
                    return Err("whole sequence requires one exact constructor and no ordinary writes".into());
                }
            }
            if u.quota==0 {
                if !u.fields.is_empty()||op.create.is_some()
                    ||(u.mode!=ValueUseMode::Exact&&(op.writes>0||op.scopes.iter().any(|(_,w)|*w))){
                    return Err("read-only value use must not write".into());
                }
            }else{
                let create=op.create.as_ref().and_then(|root|self.collections.get(root)).ok_or("value write requires explicit durable constructor")?;
                let class=self.classes.get(&create.class).ok_or("unknown value constructor class")?;
                let targets=class.iter().filter(|(_,ty)|value_kinds.contains(ty.as_str())).map(|(f,_)|f.clone()).collect::<BTreeSet<_>>();
                if targets.is_empty()||targets!=u.fields||u.fields.iter().any(|f|class.get(f)!=Some(&domain.kind)){
                    return Err("value use must name exactly the constructor key fields of its domain".into());
                }
            }
        }
        for (label, op) in &self.operations {
            if label == "init" {
                return Err("reserved operation init".into());
            }
            if op.args.iter().any(|c|value_kinds.contains(c.as_str()))&&!self.value_uses.contains_key(label){
                return Err("dynamic input requires explicit value use".into());
            }
            // An exact lookup may edit other properties of the selected
            // record. Its identity field remains read-only in the host.
            let lookup_kind=self.value_uses.get(label).filter(|u|u.quota==0&&u.mode==ValueUseMode::Exact)
                .and_then(|u|self.value_domains.get(&u.domain)).map(|d|d.kind.as_str());
            if op.scopes.iter().any(|(root,w)|*w&&self.collections.get(root).and_then(|c|self.classes.get(&c.class)).is_some_and(|fields|fields.values().any(|t|value_kinds.contains(t.as_str())&&lookup_kind!=Some(t.as_str())))){
                return Err("value identity fields cannot be granted ordinary writes".into());
            }
            if op.create.as_ref().and_then(|r|self.collections.get(r)).and_then(|c|self.classes.get(&c.class)).is_some_and(|fields|fields.values().any(|t|value_kinds.contains(t.as_str())))&&!self.value_uses.contains_key(label){
                return Err("value constructor fields require explicit value use".into());
            }
            if op.args.iter().any(|a| !self.classes.contains_key(a)) {
                return Err("unknown input class".into());
            }
            if op.constants.iter().any(|a| !self.objects.contains_key(a) && !self.relations.contains_key(a)) {
                return Err("unknown constant object".into());
            }
            if op.constants.iter().any(|a|self.relations.contains_key(a)) &&
                (self.point_operations.contains(label)||self.artifacts.contains_key(label)
                    ||self.value_uses.get(label).is_some_and(|u|u.mode!=ValueUseMode::Exact)) {
                return Err("standalone relation operations require ordinary collection scope".into());
            }
            let mut roots = BTreeSet::new();
            for (root, _) in &op.scopes {
                if !roots.insert(root) || !self.collections.contains_key(root) {
                    return Err("unknown or duplicate collection scope".into());
                }
            }
            if op.create.as_ref().is_some_and(|root| !roots.contains(root)) {
                return Err("create outside operation scope".into());
            }
        }
        if !self.point_operations.is_empty() && (self.interface.is_some()
            || !self.artifacts.is_empty() || !self.value_domains.is_empty()
            || !self.value_uses.is_empty()) {
            return Err("point operations are limited to plain local apps".into());
        }
        for name in &self.point_operations {
            let op = self.operations.get(name).ok_or("unknown point operation")?;
            if op.scopes.is_empty() {
                return Err("point operation needs an existing collection scope".into());
            }
        }
        for (name,b) in &self.artifacts{
            let op=self.operations.get(name).ok_or("unknown artifact operation")?;
            if op.writes!=0||op.create.is_some()||op.scopes.iter().any(|(_,w)|*w)||!op.args.is_empty()
                ||!op.constants.contains(&b.target)||!self.objects.contains_key(&b.anchor)
                ||!self.objects.contains_key(&b.enabled_state)
                ||!b.sources.iter().all(|n|self.operations.contains_key(n))
                ||!b.sources.iter().any(|n|self.operations[n].source==op.source){
                return Err("invalid read-only artifact binding".into());
            }
        }
        if !self.interface_versions.is_empty()&&(self.interface.is_none()||self.interface_versions.keys().any(|name|!self.operations.contains_key(name))){return Err("interface version requires declared interface and operation".into());}
        if let Some((command,_))=&self.interface_command {
            let op=self.operations.get(command).ok_or("undeclared interface command")?;
            if self.interface.is_none() || !self.interface_versions.contains_key(command)
                || ["status","init","quit"].contains(&command.as_str())
                || op.writes==0 || !op.scopes.iter().any(|(_,w)|*w) {
                return Err("interface command requires explicit version and bounded write grant".into());
            }
        }
        self.interface_methods()?;
        if self.operations.is_empty() {
            return Err("app has no operations".into());
        }
        Ok(())
    }
    pub fn initialize(&self, store: &mut Store) -> R<()> {
        if store.commits() != 0 {
            return Err("store already initialized".into());
        }
        let mut world = World::new();
        let [instance, has_field, value_type] = VOCAB.map(|s| world.intern(s));
        world.intern(&self.fingerprint);
        for (class, fields) in &self.classes {
            world.intern(class);
            for field in fields.keys() {
                world.intern(field);
            }
        }
        for label in self.objects.keys().chain(self.collections.keys()) {
            world.intern(label);
        }
        for (class, fields) in &self.classes {
            let c = world.intern(class);
            for (field, ty) in fields {
                let f = world.intern(field);
                let t = world.intern(ty);
                world.assert_fact_raw(FactSpec::new(c, has_field, f));
                world.assert_fact_raw(FactSpec::new(f, value_type, t));
            }
        }
        if !self.relations.is_empty(){
            let source=world.intern(crate::typed_reference_io::APP_RELATION_SOURCE);
            for (predicate,(owner,target)) in &self.relations {
                let p=world.intern(predicate);
                let a=world.intern(owner);
                let b=world.intern(target);
                world.assert_fact_raw(FactSpec::new(p,source,a));
                world.assert_fact_raw(FactSpec::new(p,value_type,b));
            }
        }
        for (label, obj) in &self.objects {
            let o = world.intern(label);
            let c = world.intern(&obj.class);
            world.assert_fact_raw(FactSpec::new(o, instance, c));
            for (field, value) in &obj.values {
                let f = world.intern(field);
                let v = world.intern(value);
                world.assert_fact_raw(FactSpec::new(o, f, v));
            }
        }
        for (root, collection) in &self.collections {
            let r = world.intern(root);
            for member in &collection.members {
                let m = world.intern(member);
                world.graph.connect(r, m).map_err(|e| e.to_string())?;
            }
        }
        let mut layouts=BTreeSet::new();
        for (name,d) in &self.value_domains{
            let kind=world.intern(&d.kind);
            let scope=world.intern(&d.scope);
            let root=world.intern(name);
            let members=world.intern(&value_members(name));
            if layouts.insert(kind){install_layout(&mut world.graph,kind)?;}
            for child in [kind,scope,members]{
                world.graph.connect(root,child).map_err(|e|e.to_string())?;
            }
        }
        self.install_interface(&mut world)?;
        // The graph facts and membership edges share one installation commit.
        persist::install(store, &world).map_err(|e| e.to_string())
    }
    fn id(store: &Store, label: &str) -> R<NodeId> {
        store
            .symbols()
            .resolve(label)
            .ok_or_else(|| format!("unknown graph symbol {label}"))
    }
    // The declared paths are checked graph relations; the host does not
    // know business or registry class names. Only exact identity/scope/state
    // and source digest matches can mint a persistent executable receipt.
    fn artifact_identity(&self,store:&Store,operation:&str,sources:&BTreeMap<String,String>)->R<ArtifactIdentity>{
        let b=self.artifacts.get(operation).ok_or("no-artifact-binding")?;
        let vocab=Vocabulary{instance_of:Self::id(store,VOCAB[0])?,has_field:Self::id(store,VOCAB[1])?,value_type:Self::id(store,VOCAB[2])?};
        let get=|owner,field:&str|->R<NodeId>{
            crate::typed_reference_io::inspect_property(store,store.commits(),vocab,owner,Self::id(store,field)?,512).map(|v|v.value)
        };
        let anchor=Self::id(store,&b.anchor)?;
        let unit=get(anchor,&b.unit_field)?;
        if get(unit,&b.unit_key_field)?!=anchor{return Err("unit-anchor-mismatch".into());}
        if get(unit,&b.state_field)?!=Self::id(store,&b.enabled_state)?{return Err("unit-inactive".into());}
        let scope=get(unit,&b.scope_field)?;
        let target=get(scope,&b.target_field)?;
        if target!=Self::id(store,&b.target)?{return Err("unit-scope-mismatch".into());}
        let version=get(unit,&b.version_field)?;
        let definition=get(version,&b.definition_field)?;
        let dependency=get(version,&b.dependency_field)?;
        if get(version,&b.version_owner_field)?!=unit||get(dependency,&b.dependency_anchor_field)?!=anchor||get(dependency,&b.dependency_target_field)?!=target{return Err("unit-dependency-mismatch".into());}
        let digest=get(definition,&b.digest_field)?;
        let mut hash=Sha256::new();
        for name in &b.sources{let source=sources.get(name).ok_or("missing-artifact-source")?;
            hash.update((source.len()as u64).to_le_bytes());hash.update(source.as_bytes());}
        let dependency_hash=hash.finalize();
        let exact=format!("{}{:x}",b.digest_prefix,dependency_hash);
        if store.symbols().resolve(&exact)!=Some(digest){return Err("unit-source-mismatch".into());}
        Ok(ArtifactIdentity{receipt_anchor:version,dependency_hash:dependency_hash.to_vec(),key:format!("{}:{}:{}:{}:{}:{}:{}:{}",
            anchor.0,unit.0,scope.0,target.0,version.0,definition.0,dependency.0,digest.0)})
    }
    fn resolve_value_grant(&self,store:&Store,usage:&ValueUseDecl)->R<ValueGrant>{
        let domain=self.value_domains.get(&usage.domain).ok_or("unknown value domain")?;
        Ok(ValueGrant{root:Self::id(store,&usage.domain)?,kind:Self::id(store,&domain.kind)?,
            scope:Self::id(store,&domain.scope)?,members:Self::id(store,&value_members(&usage.domain))?,quota:usage.quota})
    }
    pub fn execute(
        &self,
        store: &mut Store,
        root: &Path,
        operation: &str,
        args: &[String],
    ) -> R<String> {
        self.execute_inner(store, root, operation, args, None, None, None)
    }

    fn execute_inner(
        &self,
        store: &mut Store,
        root: &Path,
        operation: &str,
        args: &[String],
        mut session: Option<&mut SessionBanks>,
        program_override: Option<&compiler::Program>,
        mut authority: Option<&mut AuthorityCache>,
    ) -> R<String> {
        Self::id(store, &self.fingerprint)
            .map_err(|_| "store is not bound to this app declaration")?;
        let op = self
            .operations
            .get(operation)
            .ok_or("unknown app operation")?;
        if args.len() != op.args.len() {
            return Err("wrong app input count".into());
        }
        let mut extra = Vec::new();
        let use_values=self.value_uses.get(operation);
        let domain=use_values.map(|v|&self.value_domains[&v.domain]);
        let mut key_inputs=Vec::new();
        let mut slice_input=None;
        for (arg, class) in args.iter().zip(&op.args) {
            if domain.is_some_and(|d|d.kind==*class){
                let encoding=domain.ok_or("missing value domain")?.encoding;
                if use_values.is_some_and(|u|matches!(u.mode,ValueUseMode::Slice|ValueUseMode::Sequence|ValueUseMode::Query)){
                    if slice_input.is_some(){return Err("only one slice input is permitted".into());}
                    slice_input=Some(encoding.parse_slice_input(arg)?);
                }else{
                    if self.interface_text_reads.contains(operation) && encoding==ValueEncoding::Text {
                        crate::value_domain::validate_short_text_wire(arg)?;
                    }
                    key_inputs.push(encoding.parse_input(arg)?);
                }
                continue;
            }
            if self.objects.get(arg).map(|o| &o.class) != Some(class) {
                return Err("wrong or unknown app input type".into());
            }
            extra.push(Self::id(store, arg)?);
        }
        for constant in &op.constants {
            extra.push(Self::id(store, constant)?);
        }
        let [instance_of, has_field, value_type] = VOCAB.map(|n| Self::id(store, n));
        let vocabulary = Vocabulary {
            instance_of: instance_of?,
            has_field: has_field?,
            value_type: value_type?,
        };
        let scopes = op
            .scopes
            .iter()
            .map(|(root, writable)| {
                Ok(CollectionGrant {
                    root: Self::id(store, root)?,
                    class: Self::id(store, &self.collections[root].class)?,
                    writable: *writable,
                })
            })
            .collect::<R<Vec<_>>>()?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let file = root
            .join(&op.source)
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if file.parent() != Some(root.as_path()) {
            return Err("app source outside declaration directory".into());
        }
        let owned;
        let program=match program_override{
            Some(program)=>program,
            None=>{
                let source=read_bounded(&file,compiler::MAX_SOURCE_BYTES)?;
                owned=checked_app_program(&source,&file.to_string_lossy())?;
                &owned
            }
        };
        let result_contract=if matches!(op.output,Output::Record(_)){
            if program.ty()!=Ty::Bool{return Err("app record operation must return Bool".into());}
            ResultContract::Record
        }else if matches!(op.output,Output::Text(_)){
            if program.ty()!=Ty::Bytes{return Err("app text operation must return Bytes".into());}
            ResultContract::Utf8Text
        }else{
            if program.ty()!=Ty::Int{return Err("app operation must return Int".into());}
            ResultContract::Legacy
        };
        let revision = store.commits();
        // This is an automatic execution optimization, not a new language
        // declaration. Only a pure scalar count can avoid object projection.
        let scalar=if result_contract==ResultContract::Legacy && !op.constants.iter().any(|a|self.relations.contains_key(a))
            && !self.point_operations.contains(operation)&&op.writes==0&&op.create.is_none()
            && scopes.iter().all(|s|!s.writable)&&!scopes.is_empty()
            && self.interface.is_none()&&self.value_domains.is_empty()&&self.artifacts.is_empty()
            && scalar_count_program(program){
            run_scalar_count(program,store,revision,vocabulary,&extra,&scopes,4096,authority.as_deref_mut())
                .map_err(|message|format!("app {operation}: {message}"))?
        }else{None};
        let relations=op.constants.iter().filter_map(|name|self.relations.get(name).map(|(source,target)|
            Ok(crate::typed_reference_io::RelationSpec{predicate:Self::id(store,name)?,
                subject:Self::id(store,source)?,target:Self::id(store,target)?}))).collect::<R<Vec<_>>>()?;
        let mut projected=None;
        let mut take=|r:crate::reference_io::ReferenceRun| {projected=r.record;r.value};
        let value = if let Some(value)=scalar { value } else if self.point_operations.contains(operation) {
            let create=op.create.as_ref().map(|root| -> R<CreateGrant>{Ok(CreateGrant{root:Self::id(store,root)?,class:Self::id(store,&self.collections[root].class)?})}).transpose()?;
            let result = run_typed_point_collection(program, store, revision, vocabulary,
                &extra, &scopes, create,op.create_limit,16384,4096,op.writes,result_contract)
                .map_err(|message|format!("app {operation}: {message}"))?;
            if result.commit.is_some(){if let Some(banks)=session.as_deref_mut(){banks.clear();}}
            take(result)
        } else if let Some(u)=use_values {
            let binding=ValueBinding{grant:self.resolve_value_grant(store,u)?,encoding:domain.ok_or("missing value domain")?.encoding,
                inputs:key_inputs,slice_input,readback:matches!(u.mode,ValueUseMode::Read|ValueUseMode::Query|ValueUseMode::ExactRead),
                sequence:u.sequence.as_ref().map(|s|->R<SequenceBinding>{Ok(SequenceBinding{
                    ordered_fields:s.ordered_fields.iter().map(|f|Self::id(store,f)).collect::<R<_>>()?,
                    extent_field:Self::id(store,&s.extent_field)?,
                    extents:s.extents.iter().map(|e|Self::id(store,e)).collect::<R<_>>()?,
                })}).transpose()?,fields:u.fields.iter().map(|f|Self::id(store,f)).collect::<R<_>>()?};
            let create=op.create.as_ref().map(|root| -> R<CreateGrant>{Ok(CreateGrant{root:Self::id(store,root)?,class:Self::id(store,&self.collections[root].class)?})}).transpose()?;
            let result=crate::typed_reference_io::run_typed_collection_with_relations(&program,store,revision,vocabulary,&extra,&scopes,create,op.create_limit,
                16384,4096,op.writes,None,None,Some(binding),false,true,&relations,result_contract).map_err(|message|format!("app {operation}: {message}"))?;
            if result.commit.is_some(){if let Some(banks)=session.as_deref_mut(){banks.clear();}}
            take(result)
        } else if !relations.is_empty() || crate::reference_io::uses_categories(program) {
            let create=op.create.as_ref().map(|root| -> R<CreateGrant>{Ok(CreateGrant{root:Self::id(store,root)?,class:Self::id(store,&self.collections[root].class)?})}).transpose()?;
            let result=crate::typed_reference_io::run_typed_collection_with_relations(program,store,revision,vocabulary,
                &extra,&scopes,create,op.create_limit,16384,4096,op.writes,None,None,None,false,true,&relations,result_contract)
                .map_err(|message|format!("app {operation}: {message}"))?;
            if result.commit.is_some(){if let Some(banks)=session.as_deref_mut(){banks.clear();}}
            take(result)
        } else if let Some(banks)=session.as_deref_mut() {
            let create=if let Some(root)=&op.create {
                Some(CreateGrant{root: Self::id(store,root)?, class: Self::id(store,&self.collections[root].class)?})
            } else {None};
            let use_cache=program.imports().iter().any(|i|i.alias=="cache");
            let domain=scopes.iter().map(|s|(s.root,s.class)).collect();
            let memory=if use_cache {Some(banks.get(&domain))} else {None};
            let result=run_typed_collection_impl(&program,store,revision,vocabulary,&extra,&scopes,create,op.create_limit,
                16384,4096,op.writes,memory,authority,true,result_contract)
                .map_err(|message|format!("app {operation}: {message}"))?;
            // A graph-writing operation outside the cache-aware code path
            // invalidates every derived cell before another operation can read it.
            if result.commit.is_some(){if use_cache{banks.retain(&domain)}else{banks.clear()}}
            take(result)
        } else if let Some(root) = &op.create {
            let create = CreateGrant {
                root: Self::id(store, root)?,
                class: Self::id(store, &self.collections[root].class)?,
            };
            take(run_typed_collection_impl(
                &program, store, revision, vocabulary, &extra, &scopes, Some(create),op.create_limit,16384,4096,
                op.writes,None,None,true,result_contract,
            )
            .map_err(|message| format!("app {operation}: {message}"))?
            )
        } else {
            take(run_typed_collection_impl(
                &program, store, revision, vocabulary, &extra, &scopes,None,0,16384,4096,op.writes,None,None,true,result_contract,
            )
            .map_err(|message| format!("app {operation}: {message}"))?
            )
        };
        match (&op.output,value) {
            (Output::Record(key), Val::Bool(true)) => {
                let pairs=projected.ok_or("app record invariant violated")?;
                let fields=pairs.into_iter().map(|(name,value)|{
                    let encoded=match value {
                        Val::Int(n)=>n.to_string(),Val::Bool(b)=>b.to_string(),
                        Val::Bytes(bytes)=>json_text(std::str::from_utf8(bytes.as_slice()).expect("validated UTF-8")),
                        Val::Ref(_)=>unreachable!("validated scalar"),
                    };
                    format!("{}:{}",json_text(&name),encoded)
                }).collect::<Vec<_>>().join(",");
                Ok(format!(r#"{{"{key}":{{{fields}}}}}"#))
            }
            (Output::Text(key), Val::Bytes(bytes)) => {
                let text=std::str::from_utf8(bytes.as_slice()).map_err(|_|"app text invariant violated")?;
                Ok(format!(r#"{{"{key}":{}}}"#,json_text(text)))
            }
            (Output::Int(key), Val::Int(n)) => Ok(format!(r#"{{"{key}":{n}}}"#)),
            (Output::Enum(values), Val::Int(n)) => Ok(match values.get(&n) {
                Some(label) => format!(r#"{{"result":"{label}"}}"#),
                // Never report a post-commit output mapping miss as a failed transaction.
                None => format!(r#"{{"result_code":{n}}}"#),
            }),
            _=>Err("app output invariant violated".into()),
        }
    }
}
type CacheDomain=BTreeSet<(NodeId,NodeId)>;
// At most eight independent domains per exclusive session. A graph commit
// invalidates other domains because their dependencies may overlap.
#[derive(Default)]
struct SessionBanks{entries:Vec<(CacheDomain,SessionMemory)>}
impl SessionBanks{
    fn clear(&mut self){self.entries.clear();}
    fn get(&mut self,domain:&CacheDomain)->&mut SessionMemory{
        if let Some(i)=self.entries.iter().position(|(key,_)|key==domain){
            return &mut self.entries[i].1;
        }
        if self.entries.len()>=8{self.entries.remove(0);}
        self.entries.push((domain.clone(),SessionMemory::default()));
        &mut self.entries.last_mut().unwrap().1
    }
    fn retain(&mut self,domain:&CacheDomain){self.entries.retain(|(key,_)|key==domain);}
}

fn checked_app_program(source:&str,file_label:&str)->R<compiler::Program>{
    compiler::check_host_source(source,file_label).map_err(|diag|match diag.span{
        Some(span)=>format!("{file_label}:{}:{}: {}: {}",span.start_line,span.start_column,diag.phase,diag.message),
        None=>format!("{file_label}: {}: {} (source span unavailable)",diag.phase,diag.message),
    })
}

pub fn run_cli(declaration: &Path, dir: &Path, operation: &str, args: &[String]) -> R<String> {
    let app = App::parse(&read_bounded(declaration, MAX_DECLARATION)?)?;
    let mut store = Store::open(dir).map_err(|e| e.to_string())?;
    if operation == "init" {
        if !args.is_empty() {
            return Err("init takes no inputs".into());
        }
        app.initialize(&mut store)?;
        return Ok(r#"{"result":"initialized"}"#.into());
    }
    app.execute(
        &mut store,
        declaration
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new(".")),
        operation,
        args,
    )
}

/// Select the declaration already bound to this store and execute once,
/// under the same store lock. Never run a business operation as a probe.
pub fn run_current_cli(declarations:&[std::path::PathBuf],dir:&Path,operation:&str,args:&[String],raw_text:bool)->R<String>{
    if declarations.is_empty()||declarations.len()>16||operation=="init"{
        return Err("app-current requires 1..16 declarations and an existing application operation".into());
    }
    if !dir.join("wal/current.log").is_file(){
        return Err("app-current requires an existing store".into());
    }
    let mut store=Store::open(dir).map_err(|e|e.to_string())?;
    let mut selected=None;
    for declaration in declarations{
        let app=App::parse(&read_bounded(declaration,MAX_DECLARATION)?)?;
        if App::id(&store,&app.fingerprint).is_ok(){
            if selected.is_some(){return Err("multiple current declaration matches".into());}
            selected=Some((declaration,app));
        }
    }
    let (declaration,app)=selected.ok_or("no current declaration match")?;
    let mut inputs=args.to_vec();
    // The active declaration already knows which argument positions contain
    // text. Keep the legacy hex wire path unchanged for existing callers.
    if raw_text {
        if let Some(domain)=app.value_uses.get(operation).and_then(|usage|app.value_domains.get(&usage.domain)).filter(|d|d.encoding==ValueEncoding::Text){
            let op=app.operations.get(operation).ok_or("unknown app operation")?;
            if inputs.len()!=op.args.len(){return Err("wrong app input count".into());}
            for (input,kind) in inputs.iter_mut().zip(&op.args){
                if *kind==domain.kind{
                    if input.len()>crate::compiler::Bytes::MAX_LEN{return Err("text input exceeds bounded byte limit".into());}
                    let mut wire=String::with_capacity(5+input.len()*2);
                    wire.push_str("text:");
                    for byte in input.bytes(){use std::fmt::Write;write!(&mut wire,"{byte:02x}").map_err(|e|e.to_string())?;}
                    *input=wire;
                }
            }
        }
    }
    app.execute(&mut store,declaration.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or_else(||Path::new(".")),operation,&inputs)
}

/// One exclusive store session with bounded commands. Source changes discard
/// derived memory before any new operation; persistent graph is authoritative.
pub fn run_session(declaration:&Path,dir:&Path,input:impl std::io::Read,output:impl std::io::Write)->R<()>{
    run_session_with_native_shadow(declaration,dir,input,output,false)
}
pub fn run_session_with_native_shadow(declaration:&Path,dir:&Path,input:impl std::io::Read,output:impl std::io::Write,native_shadow:bool)->R<()>{
    run_session_with_native_mode(declaration,dir,input,output,native_shadow,false)
}
pub fn run_session_with_native_mode(declaration:&Path,dir:&Path,input:impl std::io::Read,output:impl std::io::Write,native_shadow:bool,native_hot:bool)->R<()>{
    run_session_with_native_cache(declaration,dir,input,output,native_shadow,native_hot,false,false)
}
pub fn run_session_with_native_cache(declaration: &Path, dir: &Path, input: impl std::io::Read, mut output: impl std::io::Write,native_shadow:bool,native_hot:bool,native_cache:bool,allow_native_compile:bool) -> R<()> {
    use std::io::{BufRead, BufReader};
    let app=App::parse(&read_bounded(declaration,MAX_DECLARATION)?)?;
    if !app.value_domains.is_empty()&&(native_shadow||native_hot||native_cache){return Err("value-domain pilot does not permit native session shortcuts".into());}
    let root=declaration.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or_else(||Path::new(".")).canonicalize().map_err(|e|e.to_string())?;
    let bundle=||->R<(Vec<u8>,BTreeMap<String,String>)>{
        let mut digest=Sha256::new();
        let mut sources=BTreeMap::new();
        for (name,op) in &app.operations {
            let path=root.join(&op.source).canonicalize().map_err(|e|e.to_string())?;
            if path.parent()!=Some(root.as_path()){return Err("app source outside declaration directory".into());}
            let text=read_bounded(&path,compiler::MAX_SOURCE_BYTES)?;
            digest.update((text.len() as u64).to_le_bytes());
            digest.update(text.as_bytes());
            sources.insert(name.clone(),text);
        }
        Ok((digest.finalize().to_vec(),sources))
    };
    let mut last=bundle()?.0;
    let mut programs:BTreeMap<String,compiler::Program>=BTreeMap::new();
    let mut artifact_bindings:BTreeMap<String,(u64,Option<ArtifactIdentity>)>=BTreeMap::new();
    let mut artifact_keys:BTreeMap<String,Option<String>>=BTreeMap::new();
    let mut store=Store::open(dir).map_err(|e|e.to_string())?;
    let mut memory=SessionBanks::default();
    let shadow_budget=std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(8));
    let mut authority=AuthorityCache::default();
    let mut source=BufReader::new(input.take(131_073));
    let mut total=0usize;
    for _ in 0..1024{
        let mut line=String::new();
        let n=source.read_line(&mut line).map_err(|e|e.to_string())?;
        if n==0{return Ok(());}
        total+=n;
        if total>131_072 || n>4096{return Err("app session input budget".into());}
        let words:Vec<_>=line.split_whitespace().map(str::to_owned).collect();
        let Some((operation,args))=words.split_first() else{continue;};
        if operation=="quit" {
            if !args.is_empty(){return Err("quit takes no inputs".into());}
            return Ok(());
        }
        let (now,sources)=bundle()?;
        if now!=last {memory.clear(); authority.clear(); programs.clear(); artifact_bindings.clear(); artifact_keys.clear(); last=now;}
        let result=if operation=="init" {
            if !args.is_empty(){return Err("init takes no inputs".into());}
            memory.clear(); authority.clear();
            app.initialize(&mut store).map(|_|r#"{"result":"initialized"}"#.to_owned())
        } else {
            let artifact_identity=if native_cache&&app.artifacts.contains_key(operation){
                let rev=store.commits();
                if artifact_bindings.get(operation).is_none_or(|(old,_)|*old!=rev){
                    let identity=app.artifact_identity(&store,operation,&sources).ok();
                    artifact_bindings.insert(operation.to_owned(),(rev,identity));
                }
                let identity=artifact_bindings.get(operation).and_then(|(_,v)|v.clone());
                let k=identity.as_ref().map(|v|v.key.clone());
                if artifact_keys.get(operation)!=Some(&k){
                    artifact_keys.insert(operation.to_owned(),k);
                    programs.remove(operation);
                    if identity.is_none(){eprintln!("BINA_BOPT fallback reason=inactive-or-mismatched-unit");}
                }
                identity
            }else{None};
            if !programs.contains_key(operation){
                let op=app.operations.get(operation).ok_or("unknown app operation")?;
                let text=sources.get(operation).ok_or("missing app source")?;
                let mut p=checked_app_program(text,&root.join(&op.source).to_string_lossy())?;
                let eligible=native_hot&&op.writes==0&&op.create.is_none()&&op.scopes.iter().all(|(_,w)|!*w);
                if native_shadow||eligible&&(!native_cache||artifact_identity.is_some()){p.enable_native_shadow(shadow_budget.clone(),native_hot);}
                if native_cache&&eligible&&args.is_empty(){
                    if let Some(identity)=artifact_identity{
                        // Receipt creation is explicit derived metadata, before
                        // the business invocation opens its transactional builder.
                        let anchor=App::id(&store,&app.fingerprint).map_err(|_|"store is not bound to this app declaration")?;
                        p.prepare_native_artifact(&mut store,dir,anchor,identity.receipt_anchor,&identity.key,&app.fingerprint,operation,text,&identity.dependency_hash,allow_native_compile);
                    }
                }
                programs.insert(operation.to_owned(),p);
            }
            app.execute_inner(&mut store,&root,operation,args,Some(&mut memory),programs.get(operation),Some(&mut authority))
        };
        match result{
            Ok(result)=>writeln!(output,"{result}").map_err(|e|e.to_string())?,
            Err(e)=>{memory.clear();return Err(e);}
        }
        output.flush().map_err(|e|e.to_string())?;
    }
    Err("app session command budget".into())
}
