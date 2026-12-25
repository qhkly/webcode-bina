//! Compiler API shared by the CLI and future IDE/MCP integrations.
//! All functions are pure with respect to files, subprocesses and network.
mod assertion;
mod bootstrap_lexer;
mod diagnostic;
pub use diagnostic::{check_source_diagnostic, SourceDiagnostic, SourceSpan};
pub(crate) use diagnostic::check_host_source;
mod compiled;
mod direct;
#[cfg(all(target_arch="aarch64",any(target_os="macos",target_os="linux")))]
pub(crate) use direct::compile_source_with_dispatch;
pub use direct::{compile_source_direct, compile_source_direct_with_host, MAX_SOURCE_BYTES};
mod ir;
mod native_shadow;
mod native_bopt;
mod lower;
mod surface;
mod stream;
use crate::{grammar::World, wml};
pub use bootstrap_lexer::source_tokens_with_bina_lexer;
pub use ir::{
    Bytes, DebugEvent, DebugFault, DebugFrame, DebugHook, ExecutionStats, FunctionSignature,
    HostImports, Import, Ty, Val,
};
type R<T> = Result<T, String>;

/// Opaque checked program: only the validator can construct it.
#[derive(Clone)]
pub struct Program(ir::Executable, Option<std::sync::Arc<diagnostic::HostSource>>, Option<std::sync::Arc<std::sync::Mutex<native_shadow::NativeShadow>>>);
impl Program {
    pub fn ty(&self) -> Ty {
        self.0.ty()
    }
    pub fn run(&self) -> R<Val> {
        if let Some(source)=&self.1 {
            let (result,fault)=self.0.run_with_fault();
            result.map_err(|message|source.format_runtime(&message,fault.as_ref()))
        } else { self.0.run() }
    }
    pub(crate) fn contains_assertion(&self)->bool { self.0.contains_assertion() }
    /// Execute with explicitly granted host imports. Ordinary run() remains pure.
    pub(crate) fn enable_native_shadow(&mut self,remaining:std::sync::Arc<std::sync::atomic::AtomicUsize>,hot:bool) {
        self.2=native_shadow::NativeShadow::from_executable(&self.0,remaining,hot).map(|s|std::sync::Arc::new(std::sync::Mutex::new(s)));
    }
    pub(crate) fn prepare_native_artifact(&mut self,store:&mut binary_storage::Store,dir:&std::path::Path,anchor:binary_core::NodeId,receipt_anchor:binary_core::NodeId,unit_identity:&str,declaration:&str,operation:&str,source:&str,bundle:&[u8],allow_compile:bool){
        if let Some(shadow)=&self.2{
            if let Ok(mut s)=shadow.lock(){
                s.prepare_artifact(store,native_bopt::Context{dir,anchor,receipt_anchor,unit_identity,declaration,operation,source,bundle,allow_compile});
            }
        }
    }
    pub fn run_with_host(&self, capabilities: &mut dyn HostImports) -> R<Val> {
        if let Some(shadow)=&self.2 {
            if let Ok(mut shadow)=shadow.lock() {
                if shadow.pending(){
                    let (result,fault)=self.0.run_with_host_fault_shadow(capabilities,Some(&mut shadow));
                    shadow.finish(result.is_ok());
                    return if let Some(source)=&self.1{result.map_err(|message|source.format_runtime(&message,fault.as_ref()))}else{result};
                }
            }
        }
        if let Some(source) = &self.1 {
            let (result, fault) = self.0.run_with_host_fault(capabilities);
            result.map_err(|message| source.format_runtime(&message, fault.as_ref()))
        } else {
            self.0.run_with_host(capabilities)
        }
    }
    /// Measure the interpreter directly, without debugger snapshots or pauses.
    /// The instrumented run has its own one-million-expression budget.
    pub fn profile_run(&self) -> (R<Val>, ExecutionStats) {
        self.0.profile_run()
    }
    /// Invoke the same interpreter as run(), with a synchronous observation
    /// hook. Returning Err from the hook aborts execution; no speculative replay.
    pub fn debug_run<'a>(&self, hook: &'a mut DebugHook<'a>) -> R<Val> {
        self.0.debug_run(hook)
    }
    pub fn debug_run_with_fault<'a>(
        &self,
        hook: &'a mut DebugHook<'a>,
    ) -> (R<Val>, Option<DebugFault>) {
        self.0.debug_run_with_fault(hook)
    }
    pub fn debug_nodes(&self) -> Vec<(binary_core::NodeId, &'static str)> {
        self.0.debug_nodes()
    }
    pub fn debug_functions(&self) -> Vec<binary_core::NodeId> {
        self.0.debug_functions()
    }
    pub fn exports(&self) -> Vec<FunctionSignature> {
        self.0.exports()
    }
    pub fn call_export(&self, name: &str, args: &[Val]) -> R<Val> {
        self.0.call_export(name, args)
    }
    /// Explicit host grants for an exported invocation, checked before evaluation.
    pub fn call_export_with_host(&self,name:&str,args:&[Val],host:&mut dyn HostImports)->R<Val>{
        self.0.call_export_with_host(name,args,host)
    }

    /// Transitional AOT backend. No graph-provided text is interpolated as Rust code.
    pub fn emit_rust(&self) -> String {
        if !self.0.imports.is_empty() {
            return "compile_error!(\"unresolved package imports\");".into();
        }
        self.0.emit_rust()
    }
    pub fn emit_native_library_rust(&self, namespace: &str) -> R<String> {
        self.require_linked()?;
        self.0.emit_native_library_rust(namespace)
    }
    pub(crate) fn emit_native_unit(&self, namespace: &str) -> R<String> {
        self.0.emit_native_unit(namespace)
    }
    pub(crate) fn emit_native_entry(&self, setup: &str, root_context: &str) -> String {
        self.0.emit_native_entry(setup, root_context)
    }
    pub fn imports(&self) -> Vec<Import> {
        self.0.imports.values().cloned().collect()
    }
    pub fn require_linked(&self) -> R<()> {
        if self.0.imports.is_empty() {
            Ok(())
        } else {
            Err("program has unresolved package imports".into())
        }
    }
}
pub fn source_to_graph(source: &str) -> R<String> {
    surface::graph(source)
}
/// Experimental stage-1 lexer path: Bina owns the four character rules;
/// Rust still assembles tokens and parses them. The caller supplies a checked
/// predicate program; no filesystem or network effects are available.
pub fn source_to_graph_with_bina_lexer(source: &str, lexer: &Program) -> R<String> {
    surface::graph_with_predicates(source, |name, a, b| {
        let args = [Val::Int(a as i64), Val::Int(b.unwrap_or('\0') as i64)];
        let n = if b.is_some() { 2 } else { 1 };
        match lexer.call_export(name, &args[..n])? {
            Val::Bool(value) => Ok(value),
            _ => Err("lexer predicate must return Bool".into()),
        }
    })
}
/// Compile through the Bina-authored UTF-8 scanner. Token boundaries and
/// lexical rules are computed by Bina; the host validates/slices spans and
/// the shared stage-0 parser still constructs the graph.
pub fn source_to_graph_with_bina_scanner(source: &str, scanner: &Program) -> R<String> {
    surface::graph_from_tokens(source_tokens_with_bina_lexer(source, scanner)?)
}
/// The same graph validation and lowering used by the stage-0 compiler.
pub fn check_source_with_bina_scanner(source: &str, scanner: &Program) -> R<Program> {
    check_world(&parse_graph(&source_to_graph_with_bina_scanner(
        source, scanner,
    )?)?)
}
/// Partial bootstrap: the trusted Bina scanner selects token spans,
/// and the trusted Bina operator production selects precedence/graph op.
/// The host still owns parser recursion, graph construction and checking.
pub fn source_to_graph_with_bina_frontend(
    source: &str,
    scanner: &Program,
    operators: &Program,
) -> R<String> {
    surface::graph_from_tokens_with_operators(
        source_tokens_with_bina_lexer(source, scanner)?,
        Some(operators),
    )
}
pub fn check_source_with_bina_frontend(
    source: &str,
    scanner: &Program,
    operators: &Program,
) -> R<Program> {
    check_world(&parse_graph(&source_to_graph_with_bina_frontend(
        source, scanner, operators,
    )?)?)
}
/// Opt-in bootstrap of complete bounded arithmetic productions. Bina
/// selects AST shape; the host emits graph nodes directly from postfix.
pub fn source_to_graph_with_bina_arithmetic(
    source: &str,
    scanner: &Program,
    arithmetic: &Program,
) -> R<String> {
    surface::graph_from_tokens_with_productions(
        source_tokens_with_bina_lexer(source, scanner)?,
        None,
        Some((arithmetic, false)),
    )
}
pub fn check_source_with_bina_arithmetic(
    source: &str,
    scanner: &Program,
    arithmetic: &Program,
) -> R<Program> {
    check_world(&parse_graph(&source_to_graph_with_bina_arithmetic(
        source, scanner, arithmetic,
    )?)?)
}
/// Opt-in bounded expression production including booleans, comparisons,
/// signed integer literals and lexical binding references.
pub fn source_to_graph_with_bina_expression(
    source: &str, scanner: &Program, expression: &Program,
) -> R<String> {
    surface::graph_from_tokens_with_productions(
        source_tokens_with_bina_lexer(source, scanner)?,
        None,
        Some((expression, true)),
    )
}
pub fn check_source_with_bina_expression(
    source: &str, scanner: &Program, expression: &Program,
) -> R<Program> {
    check_world(&parse_graph(&source_to_graph_with_bina_expression(
        source, scanner, expression,
    )?)?)
}
/// A reference-parser invocation observed at a production boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootstrapFallback {
    pub production: &'static str,
    pub token_index: usize,
    pub token: String,
    pub reason: String,
}

/// Counts production invocations, not tokens or percentages of source code.
/// Host graph emission, header identity checks and semantic checking remain.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct BootstrapFrontendReport {
    pub bina_signatures: usize,
    pub bina_expressions: usize,
    pub reference_signatures: usize,
    pub reference_expressions: usize,
    pub bina_binding_lookups: usize,
    pub reference_binding_lookups: usize,
    pub bina_function_lookups: usize,
    pub reference_function_lookups: usize,
    /// Populated by strict type lowering, not grammar-only audits.
    pub bina_result_types: usize,
    pub fallbacks: Vec<BootstrapFallback>,
}

impl BootstrapFrontendReport {
    pub fn no_reference_fallback(&self) -> bool {
        self.reference_signatures == 0 && self.reference_expressions == 0
    }
    /// Separate from grammar audit for compatibility with older parsers.
    pub fn no_reference_name_lookup(&self) -> bool {
        self.reference_binding_lookups == 0 && self.reference_function_lookups == 0
    }
}

/// Audited mixed frontend. Records every reference signature/expression
/// invocation; strict mode rejects the first such invocation before parsing.
pub fn source_to_graph_with_bina_audit(
    source: &str, scanner: &Program, expression: &Program, strict: bool,
) -> R<(String, BootstrapFrontendReport)> {
    surface::graph_from_tokens_audited(
        source_tokens_with_bina_lexer(source, scanner)?,
        None,
        Some((expression, true)),
        Some(strict),
    )
}

/// Strict grammar and name-resolution gate. Legacy grammar-only callers
/// retain their previous contract; this path refuses a missing resolver.
pub fn source_to_graph_with_bina_names_strict(
    source: &str, scanner: &Program, expression: &Program,
) -> R<(String, BootstrapFrontendReport)> {
    if !expression.exports().iter().any(|f| f.name == "resolve_binding") {
        return Err("Bina name resolver unavailable".into());
    }
    let (graph, report) = source_to_graph_with_bina_audit(source, scanner, expression, true)?;
    if !report.no_reference_name_lookup() {
        return Err("reference name resolution invoked".into());
    }
    Ok((graph, report))
}

/// Checked graph using the strict frontend. This is a production fallback
/// gate, not a claim that lowering or type checking is self-hosted.
pub fn check_source_with_bina_strict(
    source: &str, scanner: &Program, expression: &Program,
) -> R<Program> {
    let (graph, _) = source_to_graph_with_bina_audit(source, scanner, expression, true)?;
    check_world(&parse_graph(&graph)?)
}

pub fn parse_graph(source: &str) -> R<World> {
    Ok(wml::compile(source).map_err(|e| format!("{e:?}"))?.world)
}
/// Trusted Bina policy supplies semantic type predicates on the strict source
/// path. Graph traversal, type representation and IR construction remain host
/// responsibilities. The supplied policy must be a trusted compiler component.
pub fn check_source_with_bina_types_strict(
    source: &str, scanner: &Program, expression: &Program, types: &Program,
) -> R<(Program, BootstrapFrontendReport, usize)> {
    let (graph, mut report) = source_to_graph_with_bina_names_strict(source, scanner, expression)?;
    let world = parse_graph(&graph)?;
    let mut lower = lower::Lower::new(&world)?;
    lower.use_type_policy(types)?;
    let program = Program(lower.program()?, None, None);
    report.bina_result_types = lower.result_types;
    Ok((program, report, lower.type_checks))
}

pub fn check_world(world: &World) -> R<Program> {
    Ok(Program(lower::Lower::new(world)?.program()?, None, None))
}
pub fn check_source(source: &str) -> R<Program> {
    check_world(&parse_graph(&source_to_graph(source)?)?)
}

/// Link checked instances without merging or mutating their source graphs.
/// Function IDs are private to the resulting executable; lexical IDs remain
/// local to each call frame. Every import must match a locked public signature.
pub(crate) fn link(
    root: &str,
    programs: std::collections::BTreeMap<String, Program>,
    edges: &std::collections::BTreeMap<(String, String), String>,
) -> R<Program> {
    link_with_leaves(root,programs,edges,&std::collections::BTreeSet::new())
}
pub(crate) fn link_with_leaves(
    root:&str,
    programs:std::collections::BTreeMap<String,Program>,
    edges:&std::collections::BTreeMap<(String,String),String>,
    leaves:&std::collections::BTreeSet<String>,
)->R<Program>{
    link_impl(root,programs,edges,leaves,None,None)
}
pub(crate) type LinkPolicy<'a> = dyn FnMut(u8, &[u8], &[u8])->R<Option<Vec<u8>>> + 'a;
pub(crate) fn link_relocated(
    root:&str,
    programs:std::collections::BTreeMap<String,Program>,
    edges:&std::collections::BTreeMap<(String,String),String>,
    relocate:&mut LinkPolicy<'_>,
)->R<Program>{
    link_impl(root,programs,edges,&std::collections::BTreeSet::new(),Some(relocate),None)
}
pub(crate) fn link_relocated_with_symbols(
    root:&str,
    programs:std::collections::BTreeMap<String,Program>,
    edges:&std::collections::BTreeMap<(String,String),String>,
    relocate:&mut LinkPolicy<'_>,
    symbols:&std::collections::BTreeMap<String,Vec<u8>>,
)->R<Program>{
    link_impl(root,programs,edges,&std::collections::BTreeSet::new(),Some(relocate),Some(symbols))
}
pub(crate) fn checked_symbol_table(p:&Program)->Vec<u8>{
    let mut table=Vec::new();
    for (name,id) in &p.0.exports {
        let f=&p.0.functions[id];
        table.extend(native_symbol_key(name,f.params.iter().map(|(_,t)|*t),f.body.ty()));
        table.extend_from_slice(&id.0.to_le_bytes());
    }
    table
}
/// Select an exported entry directly from the encoded symbol table.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn raw_entry_identity(mut table:&[u8],entry:&str)->R<u64>{
    let mut found=None;
    while !table.is_empty(){
        let n=table[0] as usize;
        if n==0 || n>128 || table.len()<n+2 {return Err("invalid raw entry name".into());}
        let sig=table[n+1] as usize;
        let end=n+2+sig;
        if sig==0 || sig>33 || table.len()<end+8 {return Err("invalid raw entry signature".into());}
        let id=u64::from_le_bytes(table[end..end+8].try_into().unwrap());
        if id==0 || table[n+2..end].iter().any(|&t|t>3){return Err("invalid raw entry record".into());}
        if &table[1..n+1]==entry.as_bytes(){
            if found.replace(id).is_some(){return Err("duplicate raw entry".into());}
        }
        table=&table[end+8..];
    }
    found.ok_or_else(||"missing raw entry".into())
}

#[cfg(all(test,target_arch = "aarch64", target_os = "macos"))]
#[test]
fn encoded_entry_identity_checks_records(){
    let mut table=vec![1,b'x',1,0];
    table.extend_from_slice(&42u64.to_le_bytes());
    assert_eq!(raw_entry_identity(&table,"x").unwrap(),42);
    assert!(raw_entry_identity(&table,"y").is_err());
    assert!(raw_entry_identity(&table[..table.len()-1],"x").is_err());
    let duplicate=[table.clone(),table].concat();
    assert!(raw_entry_identity(&duplicate,"x").is_err());
}

#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn raw_import_records(mut frame:&[u8])->R<Vec<(u64,String,Vec<u8>)>> {
    fn take<'a>(p:&mut &'a [u8],n:usize)->R<&'a [u8]> {
        if n>p.len(){return Err("truncated raw import record".into());}
        let (head,tail)=p.split_at(n); *p=tail; Ok(head)
    }
    if take(&mut frame,1)?!=[1] {return Err("native import records rejected".into());}
    let mut out=Vec::new();
    while !frame.is_empty(){
        let id=u64::from_le_bytes(take(&mut frame,8)?.try_into().unwrap());
        let n=take(&mut frame,1)?[0] as usize;
        let alias=std::str::from_utf8(take(&mut frame,n)?).map_err(|_|"invalid raw import alias")?.to_owned();
        let n=take(&mut frame,1)?[0] as usize;
        let name=take(&mut frame,n)?;
        let arity=take(&mut frame,1)?[0] as usize;
        if id==0 || alias.is_empty() || name.is_empty() || n>128 || arity>32 {return Err("invalid raw import metadata".into());}
        let sig=take(&mut frame,arity+1)?;
        if sig.iter().any(|&t|t>3){return Err("invalid raw import signature".into());}
        let mut key=vec![n as u8];key.extend_from_slice(name);key.push(sig.len() as u8);key.extend_from_slice(sig);
        out.push((id,alias,key));
    }
    Ok(out)
}

/// The two rebuilt executables have fixed, checked Bytes ABIs. Reuse
/// the same typed native lookup used for imports; no extra emitter code.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn encoded_entry_from_linker(
    table: &[u8],
    entry: &str,
    policy: &mut LinkPolicy<'_>,
    require_native: bool,
) -> R<u64> {
    let arity = match entry {
        "compile_pipeline" => 1,
        "emit_stage" => 5,
        _ if !require_native => return raw_entry_identity(table, entry),
        _ => return Err("native-link acceptance has no ABI for the requested entry".into()),
    };
    let key = native_symbol_key(entry, (0..arity).map(|_| Ty::Bytes), Ty::Bytes);
    let id = policy(10, table, &key)?.ok_or("native entry lookup unavailable")?;
    let id = id.as_slice().try_into().map_err(|_| "missing, ambiguous, or incompatible native entry")?;
    let id = u64::from_le_bytes(id);
    if id == 0 { return Err("invalid native entry identity".into()); }
    Ok(id)
}

#[cfg(all(test, target_arch = "aarch64", target_os = "macos"))]
#[test]
fn native_entry_lookup_uses_the_checked_bytes_abi_and_never_falls_back_on_failure() {
    let mut old_table = vec![1, b'y', 1, 0];
    old_table.extend_from_slice(&123u64.to_le_bytes());
    let mut absent = |_: u8, _: &[u8], _: &[u8]| Ok(Some(Vec::new()));
    assert_eq!(encoded_entry_from_linker(&old_table, "y", &mut absent, false).unwrap(), 123);
    assert!(encoded_entry_from_linker(&old_table, "y", &mut absent, true).is_err());
    assert!(encoded_entry_from_linker(&old_table, "compile_pipeline", &mut absent, false).is_err());

    for (name, arity) in [("compile_pipeline", 1), ("emit_stage", 5)] {
        let mut lookup = |op: u8, _: &[u8], key: &[u8]| {
            assert_eq!(op, 10);
            assert_eq!(key[0] as usize, name.len());
            assert_eq!(&key[1..1 + name.len()], name.as_bytes());
            assert_eq!(key[1 + name.len()] as usize, arity + 1);
            assert_eq!(&key[2 + name.len()..], vec![2; arity + 1]);
            Ok(Some(42u64.to_le_bytes().to_vec()))
        };
        assert_eq!(encoded_entry_from_linker(&old_table, name, &mut lookup, true).unwrap(), 42);
    }
}
/// Link canonical encoded modules without reconstructing or rewriting AST bodies.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
pub(crate) fn link_encoded_unit(
    root:&str, entry:&str,
    programs:&std::collections::BTreeMap<String,Program>,
    edges:&std::collections::BTreeMap<(String,String),String>,
    packages:&std::collections::BTreeMap<String,Vec<u8>>,
    symbols:&std::collections::BTreeMap<String,Vec<u8>>,
    policy:&mut LinkPolicy<'_>,
    require_native_entry: bool,
    plan_targets: Option<&dyn Fn(&[u8])->R<Vec<u8>>>,
    plan_modules: Option<&dyn Fn(&[u8])->R<Vec<u8>>>,
    bind_modules: Option<&dyn Fn(&[u8])->R<Vec<u8>>>,
    whole_link: Option<&dyn Fn(&[u8])->R<Vec<u8>>>,
)->R<Vec<u8>> {
    use std::collections::BTreeMap;
    type Key = (String,u64);
    let op = |policy:&mut LinkPolicy<'_>,n,a:&[u8],b:&[u8]| -> R<Vec<u8>> {
        policy(n,a,b)?.ok_or("missing native raw linker operation".into())
    };
    let mut functions = BTreeMap::<Key,(&[u8],&[u8])>::new();
    let mut materials=BTreeMap::new();
    for (module,program) in programs {
        let p=packages.get(module).ok_or("missing raw module")?;
        let count=program.0.functions.len();
        let (ranges,width)=if let Some(collect)=plan_modules.filter(|_| p.len()+16*count<65_534) {
            let reply=collect(p).map_err(|e|format!("{module}: native module material: {e}"))?;
            let stop=1+16*count;
            if reply.first()!=Some(&9) || reply.get(stop)!=Some(&1) {
                return Err(format!("{module}: invalid native module material"));
            }
            materials.insert(module.clone(),reply[stop..].to_vec());
            (reply[..stop].to_vec(),16)
        }else{
            let ranges=op(policy,22,p,&[])?;
            if ranges.first()!=Some(&1) || ranges.len()!=1+8*count {
                return Err("invalid native function ranges".into());
            }
            (ranges,8)
        };
        for row in ranges[1..].chunks_exact(width) {
            let r=&row[width-8..];
            let at=|i|u16::from_be_bytes([r[i],r[i+1]]) as usize;
            let (h,e,b,z)=(at(0),at(2),at(4),at(6));
            if h<20 || h+10>e || e>b || b>=z || z>p.len() {
                return Err("invalid native function range".into());
            }
            let id=u64::from_le_bytes(p[h..h+8].try_into().unwrap());
            if width==16 && row[..8]!=id.to_le_bytes() {return Err("native material identity mismatch".into());}
            if !program.0.functions.contains_key(&binary_core::NodeId(id)) ||
                functions.insert((module.clone(),id),(&p[h..e],&p[b..z])).is_some() {
                return Err("invalid native function identity".into());
            }
        }
    }
    if functions.is_empty() || functions.len()>4096 { return Err("raw linker function budget".into()); }
    // IDs are local to modules. Preserve their opaque identities and table
    // order, but let the same native allocator used for final numbering
    // produce the initial graph ordinals. Bound each reply to 32 KiB.
    let keys:Vec<_>=functions.keys().collect();
    let mut ids=BTreeMap::new();
    for (batch,chunk) in keys.chunks(2048).enumerate() {
        let start=(batch*2048+1) as u32;
        let input:Vec<_>=chunk.iter().flat_map(|key|key.1.to_le_bytes()).collect();
        let allocated=op(policy,8,&input,&start.to_le_bytes())?;
        if allocated.len()!=16*chunk.len() {return Err("invalid native initial identity allocation length".into());}
        for (index,(key,record)) in chunk.iter().zip(allocated.chunks_exact(16)).enumerate() {
            let old=u64::from_le_bytes(record[..8].try_into().unwrap());
            let new=u64::from_le_bytes(record[8..].try_into().unwrap());
            if old!=key.1 || new!=u64::from(start)+index as u64 {
                return Err("invalid native initial identity allocation".into());
            }
            ids.insert((**key).clone(),new as u16);
        }
    }
    let module_names:Vec<_>=programs.keys().collect();
    let module_ids:BTreeMap<_,_>=module_names.iter().enumerate()
        .map(|(index,module)|(module.as_str(),(index+1) as u16)).collect();
    let mut imports=BTreeMap::<Key,Key>::new();
    let mut requests=BTreeMap::<&String,Vec<(Key,Vec<u8>)>>::new();
    // The native linker can consume all selected modules in a single
    // bounded frame, sharing the export table instead of copying it per
    // importer. Keep the checked per-module path for larger requests.
    let mut whole_bound=false;
    if let Some(bind)=bind_modules {
        let mut tables=Vec::new();
        let mut rows=Vec::new();
        let mut fits=programs.len()<=128 && materials.len()==programs.len();
        if fits {
            for name in &module_names {
                let table=symbols.get(*name).ok_or("missing shared export table")?;
                let Ok(n)=u16::try_from(table.len()) else {fits=false;break;};
                if tables.len()+4+table.len()>65_534 {fits=false;break;}
                tables.extend_from_slice(&module_ids[name.as_str()].to_be_bytes());
                tables.extend_from_slice(&n.to_be_bytes());
                tables.extend_from_slice(table);
            }
        }
        if fits {
            for name in &module_names {
                let raw=&materials[*name];
                let mut deps=Vec::new();
                for ((from,alias),target) in edges {
                    if from!=*name {continue;}
                    let n=u8::try_from(alias.len()).map_err(|_|"module alias too long")?;
                    deps.push(n);
                    deps.extend_from_slice(alias.as_bytes());
                    deps.extend_from_slice(&module_ids[target.as_str()].to_be_bytes());
                }
                if raw.len()>65_534 || deps.len()>65_534 ||
                    6+tables.len()+rows.len()+4+raw.len()+deps.len()>65_534 {fits=false;break;}
                rows.extend_from_slice(&(raw.len() as u16).to_be_bytes());
                rows.extend_from_slice(&(deps.len() as u16).to_be_bytes());
                rows.extend_from_slice(raw);
                rows.extend_from_slice(&deps);
            }
        }
        let expected=1+18*programs.values().map(|p|p.0.imports.len()).sum::<usize>();
        if fits && expected<=65_530 {
            let mut frame=vec![255,255];
            frame.extend_from_slice(&(tables.len() as u16).to_be_bytes());
            frame.extend_from_slice(&(programs.len() as u16).to_be_bytes());
            frame.extend_from_slice(&tables);
            frame.extend_from_slice(&rows);
            let reply=bind(&frame).map_err(|e|format!("native batch module bindings: {e}"))?;
            if reply.first()!=Some(&9) || reply.len()!=expected {
                return Err("invalid native batch module bindings".into());
            }
            let mut records=reply[1..].chunks_exact(18);
            for (module,program) in programs {
                for record in records.by_ref().take(program.0.imports.len()) {
                    let from=u64::from_le_bytes(record[..8].try_into().unwrap());
                    let import=program.0.imports.get(&binary_core::NodeId(from)).ok_or("unknown native batch import")?;
                    let ordinal=u16::from_be_bytes(record[8..10].try_into().unwrap());
                    let target=module_names.get(usize::from(ordinal).wrapping_sub(1)).ok_or("invalid native batch module")?;
                    if edges.get(&(module.clone(),import.alias.clone()))!=Some(*target) {
                        return Err("native batch binding disagrees with declared dependency".into());
                    }
                    let to=((**target).clone(),u64::from_le_bytes(record[10..18].try_into().unwrap()));
                    if !ids.contains_key(&to) || imports.insert((module.clone(),from),to).is_some() {
                        return Err("invalid native batch binding identity".into());
                    }
                }
            }
            whole_bound=true;
        }
    }
    for (module,program) in programs {
        if whole_bound {break;}
        let native_records=match materials.remove(module) {
            Some(frame)=>Some(frame),
            None=>policy(22,&packages[module],&[1])?,
        };
        if let (Some(bind),Some(raw))=(bind_modules,native_records.as_deref()) {
            // Supply declarations and checked export tables, not resolved
            // symbols. The independent native binder follows each alias
            // and checks every requested signature itself.
            let mut deps=Vec::new();
            let mut used=std::collections::BTreeSet::new();
            for ((from,alias),target) in edges {
                if from!=module {continue;}
                let n=u8::try_from(alias.len()).map_err(|_|"module alias too long")?;
                let id=*module_ids.get(target.as_str()).ok_or("missing declared target module")?;
                deps.push(n);
                deps.extend_from_slice(alias.as_bytes());
                deps.extend_from_slice(&id.to_be_bytes());
                used.insert(id);
            }
            let mut tables=Vec::new();
            let mut fits=true;
            for id in used {
                let name=module_names[usize::from(id)-1];
                let table=symbols.get(name).ok_or("missing native binding export table")?;
                let Ok(n)=u16::try_from(table.len()) else {fits=false;break;};
                if tables.len()+4+table.len()>65_534 {fits=false;break;}
                tables.extend_from_slice(&id.to_be_bytes());
                tables.extend_from_slice(&n.to_be_bytes());
                tables.extend_from_slice(table);
            }
            if fits && 4+raw.len()+deps.len()+tables.len()<=65_534 {
                let mut frame=Vec::new();
                frame.extend_from_slice(&(raw.len() as u16).to_be_bytes());
                frame.extend_from_slice(&(deps.len() as u16).to_be_bytes());
                frame.extend_from_slice(raw);
                frame.extend_from_slice(&deps);
                frame.extend_from_slice(&tables);
                let reply=bind(&frame).map_err(|e|format!("{module}: native module bindings: {e}"))?;
                if reply.first()!=Some(&9) || reply.len()!=1+18*program.0.imports.len() {
                    return Err(format!("{module}: invalid native module bindings"));
                }
                for record in reply[1..].chunks_exact(18) {
                    let from=u64::from_le_bytes(record[..8].try_into().unwrap());
                    let import=program.0.imports.get(&binary_core::NodeId(from)).ok_or("unknown native binding import")?;
                    let ordinal=u16::from_be_bytes(record[8..10].try_into().unwrap());
                    let target=module_names.get(usize::from(ordinal).wrapping_sub(1)).ok_or("invalid native binding module")?;
                    if edges.get(&(module.clone(),import.alias.clone()))!=Some(*target) {
                        return Err("native binding disagrees with declared dependency".into());
                    }
                    let to=(**target).clone();
                    let to=(to,u64::from_le_bytes(record[10..18].try_into().unwrap()));
                    if !ids.contains_key(&to) || imports.insert((module.clone(),from),to).is_some() {
                        return Err("invalid native binding identity".into());
                    }
                }
                continue;
            }
        }
        let records=if let Some(frame)=native_records {
            let raw=raw_import_records(&frame)?;
            if raw.len()!=program.0.imports.len() {return Err("raw import record count mismatch".into());}
            raw
        }else{
            program.0.imports.iter().map(|(id,i)|(id.0,i.alias.clone(),native_symbol_key(&i.name,i.parameters.iter().copied(),i.returns))).collect()
        };
        for (id,alias,key) in records {
            let target=edges.get(&(module.clone(),alias)).ok_or("missing raw dependency")?;
            requests.entry(target).or_default().push(((module.clone(),id),key));
        }
    }
    let batch = !requests.is_empty() && op(policy,10,&[],&[0])? == [1];
    for (target, records) in requests {
        let table=symbols.get(target).ok_or("missing raw symbol table")?;
        // A name plus its signature is at most 163 bytes. Keep both inputs and replies bounded.
        for chunk in records.chunks(256) {
            let resolved=if batch {
                let mut keys=vec![0];
                for (_,key) in chunk {
                    keys.push(u8::try_from(key.len()).map_err(|_|"raw symbol key too long")?);
                    keys.extend_from_slice(key);
                }
                let result=op(policy,10,table,&keys)?;
                if result.first()!=Some(&1) || result.len()!=1+8*chunk.len() {
                    return Err("native raw batch symbol resolution failed".into());
                }
                result[1..].to_vec()
            }else{
                let mut out=Vec::with_capacity(8*chunk.len());
                for (_,key) in chunk {
                    let result=op(policy,10,table,key)?;
                    if result.len()!=8 {return Err("native raw symbol resolution failed".into());}
                    out.extend(result);
                }
                out
            };
            for ((from,_),id) in chunk.iter().zip(resolved.chunks_exact(8)) {
                let to=(target.clone(),u64::from_le_bytes(id.try_into().unwrap()));
                if !ids.contains_key(&to) {return Err("missing raw export function".into());}
                imports.insert(from.clone(),to);
            }
        }
    }
    let table=symbols.get(root).ok_or("missing raw root symbol table")?;
    let root_id=encoded_entry_from_linker(table, entry, policy, require_native_entry)?;
    let root_key=(root.to_owned(),root_id);
    if !ids.contains_key(&root_key) {return Err("missing raw entry function".into());}
    let mut calls=Vec::<Vec<(u64,u16)>>::with_capacity(functions.len());
    let native_calls=op(policy,20,&[],&[0])?==[2];
    let mut module_targets=BTreeMap::<&str,(u16,Vec<u8>)>::new();
    if native_calls {
        for (key,id) in &ids {
            if imports.contains_key(key) {continue;}
            let (count,table)=module_targets.entry(&key.0).or_default();
            *count+=1;
            table.extend_from_slice(&key.1.to_le_bytes());
            table.extend_from_slice(&id.to_be_bytes());
        }
        for (from,to) in &imports {
            let (_,table)=module_targets.entry(&from.0).or_default();
            table.extend_from_slice(&from.1.to_le_bytes());
            table.extend_from_slice(&ids[to].to_be_bytes());
        }
        if let Some(plan)=plan_targets {
            let mut frame=vec![255,254];
            let mut pending=Vec::new();
            let flush=|frame:&mut Vec<u8>, pending:&mut Vec<&mut Vec<u8>>| -> R<()> {
                if pending.is_empty() {return Ok(());}
                let expected=1+pending.iter().map(|table|table.len()).sum::<usize>();
                let result=plan(frame).map_err(|e|format!("native link target batch: {e}"))?;
                if result.first()!=Some(&3) || result.len()!=expected {
                    return Err("native link target planner rejected a module batch".into());
                }
                let mut rest=&result[1..];
                for table in pending.drain(..) {
                    let (rows,next)=rest.split_at(table.len());
                    table.copy_from_slice(rows);
                    rest=next;
                }
                frame.truncate(2);
                Ok(())
            };
            for (count,table) in module_targets.values_mut() {
                // Preserve legacy support beyond the helper's per-module window.
                if table.len()>2540 {continue;}
                if frame.len()+4+table.len()>65_534 {
                    flush(&mut frame,&mut pending)?;
                }
                frame.extend_from_slice(&((table.len()+2) as u16).to_be_bytes());
                frame.extend_from_slice(&count.to_be_bytes());
                frame.extend_from_slice(table);
                pending.push(table);
            }
            flush(&mut frame,&mut pending)?;
        }
    }
    for (key,(_,body)) in &functions {
        let table=module_targets.get(key.0.as_str()).map(|(_,table)|table).filter(|t|t.len()<=65535);
        if let Some(table)=table {
            let frame=op(policy,20,body,table)?;
            if frame.first()!=Some(&2) || (frame.len()-1)%10!=0 {return Err("invalid native bound call graph".into());}
            let mut targets=Vec::new();
            for record in frame[1..].chunks_exact(10) {
                let old=u64::from_le_bytes(record[..8].try_into().unwrap());
                let id=u16::from_be_bytes(record[8..].try_into().unwrap());
                if id==0 || usize::from(id)>functions.len() {return Err("missing native bound call target".into());}
                targets.push((old,id));
            }
            targets.sort_unstable_by_key(|(id,_)|*id);
            calls.push(targets);
        }else{
            let frame=op(policy,20,body,&[])?;
            if frame.first()!=Some(&1) || (frame.len()-1)%8!=0 {return Err("invalid raw call graph".into());}
            let mut targets=BTreeMap::new();
            for raw in frame[1..].chunks_exact(8) {
                let id=u64::from_le_bytes(raw.try_into().unwrap());
                let local=(key.0.clone(),id);
                let to=imports.get(&local).unwrap_or(&local);
                let &target=ids.get(to).ok_or("missing raw call target")?;
                targets.insert(id,target);
            }
            calls.push(targets.into_iter().collect());
        }
    }
    let request=[(functions.len() as u16).to_be_bytes(),ids[&root_key].to_be_bytes()].concat();
    let native_renumber=native_calls && op(policy,20,&[],&[0,0])?==[3];
    // Give the ordinary native linker all functions and bound call records.
    // It owns graph construction, closure, numbering, relocation and
    // package assembly as a single job, including discarding unreachable rows.
    let whole_len=7+entry.len()+functions.values().zip(&calls).map(|(&(row,body),targets)|
        6+row.len()-8+body.len()+10*targets.len()).sum::<usize>();
    let edges_len=4*calls.iter().map(Vec::len).sum::<usize>();
    if let Some(plan)=whole_link.filter(|_| native_renumber
        && whole_len+functions.len()+64<=65_534 && edges_len<=65_526
        && (1..=128).contains(&entry.len())) {
        let mut frame=vec![255,248];
        frame.extend_from_slice(&request);
        frame.push(entry.len() as u8);
        frame.extend_from_slice(entry.as_bytes());
        for ((row,body),targets) in functions.values().zip(&calls) {
            let tail=&row[8..];
            frame.extend_from_slice(&(tail.len() as u16).to_be_bytes());
            frame.extend_from_slice(&(body.len() as u16).to_be_bytes());
            frame.extend_from_slice(&((10*targets.len()) as u16).to_be_bytes());
            frame.extend_from_slice(tail);
            frame.extend_from_slice(body);
            for (old,to) in targets {
                frame.extend_from_slice(&old.to_le_bytes());
                frame.extend_from_slice(&to.to_be_bytes());
            }
        }
        let reply=plan(&frame).map_err(|e|format!("independent whole native link job: {e}"))?;
        if reply.first()!=Some(&7) || reply.len()>65_534 {
            return Err("independent native linker rejected whole link job".into());
        }
        let out=reply[1..].to_vec();
        load_compiled_package(&out)?.require_linked()?;
        return Ok(out);
    }
    let mut graph=Vec::with_capacity(edges_len);
    for (key,targets) in functions.keys().zip(&calls) {
        for (_,id) in targets {
            graph.extend_from_slice(&ids[key].to_be_bytes());
            graph.extend_from_slice(&id.to_be_bytes());
        }
    }
    let (reachable,final_ids)=if let Some(plan)=plan_targets.filter(|_| graph.len()<=65_528) {
        let frame=[&[255,255][..],&request,&graph].concat();
        let reply=plan(&frame).map_err(|e|format!("native dense link plan: {e}"))?;
        if reply.first()!=Some(&4) || reply.len()!=1+functions.len() {
            return Err("invalid independent dense link plan".into());
        }
        let map=&reply[1..];
        let mut next=1u16;
        for &id in map {
            if id==0 {continue;}
            if u16::from(id)!=next || id>254 {return Err("invalid independent dense ordinal".into());}
            next+=1;
        }
        if map[usize::from(ids[&root_key])-1]==0 {
            return Err("independent link plan omitted entry".into());
        }
        for edge in graph.chunks_exact(4) {
            let from=usize::from(u16::from_be_bytes([edge[0],edge[1]]))-1;
            let to=usize::from(u16::from_be_bytes([edge[2],edge[3]]))-1;
            if map[from]!=0 && map[to]==0 {return Err("independent link plan omitted called function".into());}
        }
        (usize::from(next-1),map.to_vec())
    }else{
        let flags=op(policy,9,&graph,&request)?;
        if flags.len()!=functions.len() || flags[ids[&root_key] as usize-1]!=1 || flags.iter().any(|&f|f>1) {
            return Err("invalid raw reachability".into());
        }
        let reachable=flags.iter().filter(|&&flag|flag==1).count();
        if reachable>254 {return Err("raw executable function budget".into());}
        // Both allocation protocols produce one array indexed by the original
        // function ordinal. The native call records already use that ordinal.
        let final_ids=if native_renumber && op(policy,20,&[],&[0,0,0])?==[4] {
            let frame=op(policy,20,&flags,&[0,0,0])?;
            if frame.len()!=flags.len()+1 || frame[0]!=4 {
                return Err("invalid native dense function table".into());
            }
            let map=&frame[1..];
            let mut ordinal=0;
            for (&flag,&id) in flags.iter().zip(map) {
                ordinal+=flag;
                if id!=if flag==0 {0}else{ordinal} {
                    return Err("invalid native dense function ordinal".into());
                }
            }
            map.to_vec()
        }else{
            let indices=||flags.iter().enumerate().filter(|(_,flag)|**flag==1).map(|(i,_)|i);
            let input:Vec<u8>=indices().flat_map(|i|(i as u64+1).to_le_bytes()).collect();
            let allocated=op(policy,8,&input,&1u32.to_le_bytes())?;
            if allocated.len()!=16*reachable {return Err("invalid native raw identity allocation length".into());}
            let mut map=vec![0u8;ids.len()];
            for (i,(index,record)) in indices().zip(allocated.chunks_exact(16)).enumerate() {
                let old=u64::from_le_bytes(record[..8].try_into().unwrap());
                let new=u64::from_le_bytes(record[8..].try_into().unwrap());
                if old!=index as u64+1 || new!=i as u64+1 {
                    return Err("invalid native raw identity allocation".into());
                }
                map[index]=new as u8;
            }
            map
        };
        (reachable,final_ids)
    };
    let jobs:Vec<_>=functions.values().zip(&calls).zip(&final_ids)
        .filter_map(|((&(_,body),targets),&id)|(id!=0).then_some((body,targets)))
        .collect();
    let build_map=|targets:&[(u64,u16)]| -> R<Vec<u8>> {
        let mut map=Vec::new();
        if native_renumber && targets.len()<=4096 {
            map.push(183);
            map.extend_from_slice(&((10*targets.len()) as u16).to_be_bytes());
            for (old,to) in targets {
                map.extend_from_slice(&old.to_le_bytes());
                map.extend_from_slice(&to.to_be_bytes());
            }
            map.extend_from_slice(&final_ids);
            // Legacy relocation pairs are always a multiple of sixteen bytes.
            // Pad the dense table by one unused slot if the new frame would collide.
            if map.len()%16==0 {map.push(0);}
        }else{
            for (old,to) in targets {
                let new=u64::from(final_ids[usize::from(*to)-1]);
                if new==0 {return Err("raw closure incomplete".into());}
                map.extend_from_slice(&old.to_le_bytes());
                map.extend_from_slice(&new.to_le_bytes());
            }
        }
        Ok(map)
    };
    let entry_id=final_ids[usize::from(ids[&root_key])-1];
    let rows=functions.values().zip(&final_ids).filter_map(|(&(row,_),&id)|
        (id!=0).then_some((u64::from(id),&row[8..])));
    let tails_len=rows.clone().map(|(_,tail)|tail.len()).sum::<usize>();
    let framing_len=38+entry.len()+8*reachable+tails_len;
    let body_len=jobs.iter().map(|(body,_)|body.len()).sum::<usize>();
    let expected=framing_len+body_len;
    let job_len=9+entry.len()+tails_len+final_ids.len()
        +jobs.iter().map(|(body,targets)|4+body.len()+10*targets.len()).sum::<usize>();
    let header=|mode:u8| {
        let mut frame=vec![255,mode,reachable as u8,entry_id,entry.len() as u8];
        frame.extend_from_slice(&(tails_len as u16).to_be_bytes());
        frame.extend_from_slice(entry.as_bytes());
        for (_,tail) in rows.clone() {frame.extend_from_slice(tail);}
        frame
    };
    if let Some(plan)=plan_targets.filter(|_| native_renumber && expected<65_534
        && job_len<=65_534 && (1..=128).contains(&entry.len())) {
        let mut frame=header(249);
        frame.extend_from_slice(&(final_ids.len() as u16).to_be_bytes());
        frame.extend_from_slice(&final_ids);
        for (body,targets) in &jobs {
            frame.extend_from_slice(&(body.len() as u16).to_be_bytes());
            frame.extend_from_slice(&((10*targets.len()) as u16).to_be_bytes());
            frame.extend_from_slice(body);
            for (old,to) in *targets {
                frame.extend_from_slice(&old.to_le_bytes());
                frame.extend_from_slice(&to.to_be_bytes());
            }
        }
        let reply=plan(&frame).map_err(|e|format!("independent native link job: {e}"))?;
        if reply.first()!=Some(&7) || reply.len()!=expected+1 {
            return Err("independent native linker rejected link job".into());
        }
        let out=reply[1..].to_vec();
        load_compiled_package(&out)?.require_linked()?;
        return Ok(out);
    }
    let mut bodies=Vec::with_capacity(body_len);
    for (body,targets) in jobs {
        let map=build_map(targets)?;
        let relocated=if let Some(plan)=plan_targets.filter(|_| body.len()+map.len()<=65_530) {
            let frame=[&[255,253][..],&(body.len() as u16).to_be_bytes(),body,&map].concat();
            let reply=plan(&frame).map_err(|e|format!("independent function relocation: {e}"))?;
            if reply.first()!=Some(&6) || reply.len()!=body.len()+1 {
                return Err("independent native linker rejected function relocation".into());
            }
            reply.into_iter().skip(1).collect()
        }else{
            op(policy,7,body,&map)?
        };
        if relocated.len()!=body.len() {return Err("raw body relocation failed".into());}
        bodies.extend(relocated);
    }
    let out=if let Some(plan)=plan_targets.filter(|_| framing_len<65_534 && (1..=128).contains(&entry.len())) {
        let parts=expected>=65_534;
        let mut frame=header(if parts {251}else{252});
        if !parts {frame.extend_from_slice(&bodies);}
        let reply=plan(&frame).map_err(|e|format!("independent linked package assembly: {e}"))?;
        let marker=if parts {8}else{7};
        let output_len=if parts {framing_len}else{expected};
        if reply.first()!=Some(&marker) || reply.len()!=output_len+1 {
            return Err("independent native linker rejected package assembly".into());
        }
        if parts {
            let split=reply.len()-9;
            [&reply[1..split],&bodies[..],&reply[split..]].concat()
        }else{
            reply.into_iter().skip(1).collect()
        }
    }else{
        compiled::write_raw_native_link(reachable,rows,entry,u64::from(entry_id),&bodies,policy)?
    };
    load_compiled_package(&out)?.require_linked()?;
    Ok(out)
}
fn native_symbol_key(name:&str, params:impl Iterator<Item=Ty>, returns:Ty)->Vec<u8>{
    let tag=|ty|match ty{Ty::Int=>0,Ty::Bool=>1,Ty::Bytes=>2,Ty::Ref=>3};
    let sig:Vec<u8>=params.chain(std::iter::once(returns)).map(tag).collect();
    let mut key=vec![name.len() as u8];
    key.extend_from_slice(name.as_bytes());
    key.push(sig.len() as u8);
    key.extend(sig);
    key
}
fn link_impl(
    root:&str,
    programs:std::collections::BTreeMap<String,Program>,
    edges:&std::collections::BTreeMap<(String,String),String>,
    leaves:&std::collections::BTreeSet<String>,
    mut relocate:Option<&mut LinkPolicy<'_>>,
    symbols:Option<&std::collections::BTreeMap<String,Vec<u8>>>,
)->R<Program>{
    use binary_core::NodeId;
    use std::collections::BTreeMap;
    if !programs.contains_key(root) {
        return Err("missing link root".into());
    }
    let mut ids = BTreeMap::<String, BTreeMap<NodeId, NodeId>>::new();
    let mut next = 1u64;
    for (instance, p) in &programs {
        let mut map = BTreeMap::new();
        if next + p.0.functions.len() as u64 > 65537 {
            return Err("linked function budget exceeded".into());
        }
        let allocation=if let Some(policy)=relocate.as_deref_mut() {
            let input:Vec<u8>=p.0.functions.keys().flat_map(|id|id.0.to_le_bytes()).collect();
            policy(8,&input,&(next as u32).to_le_bytes())?
        }else{None};
        if let Some(bytes)=allocation {
            if bytes.len()!=16*p.0.functions.len(){return Err("invalid native ID allocation length".into());}
            for (id,record) in p.0.functions.keys().zip(bytes.chunks_exact(16)) {
                let old=u64::from_le_bytes(record[..8].try_into().unwrap());
                let new=u64::from_le_bytes(record[8..].try_into().unwrap());
                if old!=id.0 || new!=next {return Err("invalid native ID allocation".into());}
                map.insert(*id,NodeId(new));
                next+=1;
            }
        }else{
            for id in p.0.functions.keys(){
                map.insert(*id,NodeId(next));
                next+=1;
            }
        }
        ids.insert(instance.clone(), map);
    }
    for leaf in leaves {
        if leaf==root || !programs.contains_key(leaf){
            return Err(format!("native module must be a reachable non-root module: {leaf}"));
        }
        for import in programs[leaf].0.imports.values(){
            let target=edges.get(&(leaf.clone(),import.alias.clone())).ok_or("missing native dependency")?;
            if !leaves.contains(target){
                return Err(format!("native dependency must also be selected: {leaf} -> {target}"));
            }
        }
    }
    // Resolve imports against the original local export tables. Native leaf
    // targets retain their checked signatures but have no interpreted body.
    let mut native_imports=BTreeMap::new();
    let mut imports = BTreeMap::new();
    for (instance, p) in &programs {
        let mut map = BTreeMap::new();
        for (id, import) in &p.0.imports {
            let target = edges
                .get(&(instance.clone(), import.alias.clone()))
                .ok_or("undeclared package alias")?;
            let dep = programs.get(target).ok_or("missing linked dependency")?;
            let resolved=if let Some(policy)=relocate.as_deref_mut(){
                let table=if let Some(tables)=symbols {
                    tables.get(target).ok_or("missing native export table")?.clone()
                }else{checked_symbol_table(dep)};
                let key=native_symbol_key(&import.name,import.parameters.iter().copied(),import.returns);
                policy(10,&table,&key)?
            }else{None};
            let export = dep
                .0
                .exports
                .get(&import.name)
                .ok_or_else(|| format!("{} is not exported by {}", import.name, target))?;
            if let Some(bytes)=resolved {
                if bytes.as_slice()!=export.0.to_le_bytes(){return Err("native symbol resolution rejected import".into());}
            }
            let f = &dep.0.functions[export];
            if f.params.iter().map(|(_, t)| *t).collect::<Vec<_>>() != import.parameters
                || f.body.ty() != import.returns
            {
                return Err(format!(
                    "signature mismatch: {}.{}",
                    import.alias, import.name
                ));
            }
            let linked_id=ids[target][export];
            if leaves.contains(target) && !leaves.contains(instance){
                native_imports.insert(linked_id,Import{
                    alias:target.clone(),name:import.name.clone(),
                    parameters:import.parameters.clone(),returns:import.returns,
                });
            }
            map.insert(*id, linked_id);
        }
        imports.insert(instance.clone(), map);
    }
    let mut sigs = BTreeMap::new();
    if relocate.is_some() {
        for (instance,p) in &programs {
            for (id,f) in &p.0.functions {
                sigs.insert(ids[instance][id],(f.params.iter().map(|(_,t)|*t).collect(),f.body.ty()));
            }
        }
    }
    let mut functions = BTreeMap::new();
    let mut main = None;
    let mut exports = BTreeMap::new();
    for (instance, Program(mut p, _, _)) in programs {
        if leaves.contains(&instance){continue;}
        let mut map = ids.remove(&instance).ok_or("missing instance mapping")?;
        let local = map.clone();
        map.extend(imports.remove(&instance).ok_or("missing imports mapping")?);
        for (id, mut f) in p.functions {
            if let Some(policy)=relocate.as_deref_mut() {
                f.body=compiled::relocate_expression(&f.body,&f.params,&map,&sigs,&mut |body,map|policy(7,body,map)?.ok_or("missing native relocation".into()))?;
            }else{f.body.remap_calls(&map)?;}
            functions.insert(local[&id], f);
        }
        if instance == root {
            if let Some(policy)=relocate.as_deref_mut() {
                p.main=compiled::relocate_expression(&p.main,&[],&map,&sigs,&mut |body,map|policy(7,body,map)?.ok_or("missing native relocation".into()))?;
            }else{p.main.remap_calls(&map)?;}
            main = Some(p.main);
            exports = p
                .exports
                .into_iter()
                .map(|(name, id)| (name, local[&id]))
                .collect();
        }
    }
    Ok(Program(ir::Executable {
        main: main.ok_or("missing linked main")?,
        functions,
        exports,
        imports: native_imports,
    }, None, None))
}

/// Construct a closed checked unit containing only the functions reachable
/// from one exported entry. Linking resolves exact package instances first;
/// this is call-graph slicing, not a source compiler or machine-code backend.
pub(crate) fn native_export_unit(program:Program,name:&str)->R<Vec<u8>>{
    native_export_unit_with_policy(program,name,None)
}
pub(crate) fn native_export_unit_with_policy(mut program:Program,name:&str,mut policy:Option<&mut LinkPolicy<'_>>)->R<Vec<u8>>{
    use std::collections::BTreeSet;
    program.require_linked()?;
    let id=*program.0.exports.get(name).ok_or("missing native unit export")?;
    let count=program.0.functions.len();
    let flags=if let Some(policy)=policy.as_deref_mut(){
        if count>4096 || count==0 || program.0.functions.keys().enumerate().any(|(i,id)|id.0!=i as u64+1){
            return Err("native reachability graph budget".into());
        }
        let mut edges=Vec::new();
        for (from,f) in &program.0.functions{
            let mut targets=Vec::new();
            f.body.call_targets(&mut targets);
            targets.sort_unstable();
            targets.dedup();
            if let Some(result) = policy(20, &compiled::expression_bytes(&f.body)?, &[])? {
                if result.first() != Some(&1) || (result.len()-1)%8 != 0 {
                    return Err("invalid native call target frame".into());
                }
                let mut native: Vec<_> = result[1..].chunks_exact(8)
                    .map(|b| binary_core::NodeId(u64::from_le_bytes(b.try_into().unwrap()))).collect();
                native.sort_unstable();
                native.dedup();
                if native != targets { return Err("native call targets differ from checked IR".into()); }
                targets = native;
            }
            for to in targets {
                if to.0==0 || to.0>count as u64 {return Err("missing native unit call target".into());}
                edges.extend_from_slice(&(from.0 as u16).to_be_bytes());
                edges.extend_from_slice(&(to.0 as u16).to_be_bytes());
                if edges.len()>65536{return Err("native reachability edge budget".into());}
            }
        }
        let mut request=(count as u16).to_be_bytes().to_vec();
        request.extend_from_slice(&(id.0 as u16).to_be_bytes());
        policy(9,&edges,&request)?
    }else{None};
    let reachable=if let Some(flags)=flags {
        if flags.len()!=count || flags.iter().any(|&b|b>1) || flags[id.0 as usize-1]!=1 {
            return Err("invalid native reachability result".into());
        }
        // Check closure before trusting the native selection.
        let selected:BTreeSet<_>=program.0.functions.keys().filter(|id|flags[id.0 as usize-1]==1).copied().collect();
        for id in &selected {
            let mut targets=Vec::new();
            program.0.functions[id].body.call_targets(&mut targets);
            if targets.iter().any(|t|!selected.contains(t)){return Err("native reachability result is not closed".into());}
        }
        selected
    }else{
        let mut pending=vec![id];
        let mut reachable=BTreeSet::new();
        while let Some(id)=pending.pop(){
            if reachable.insert(id){
                let f=program.0.functions.get(&id).ok_or("missing native unit call target")?;
                f.body.call_targets(&mut pending);
            }
        }
        reachable
    };
    program.0.functions.retain(|id,_|reachable.contains(id));
    program.0.exports.retain(|export,_|export==name);
    // The original sample main is not part of this external entry.
    program.0.main=ir::Expr::Lit(Val::Int(0));
    let bytes=if let Some(policy)=policy {
        compiled::encode_with_link_ids(&program.0,policy)?
    }else{
        compile_package(&program)?
    };
    load_compiled_package(&bytes)?;
    Ok(bytes)
}

pub(crate) const DIRECT_STAGES: &[(&str,usize)] = &[
    ("scan_resume",2),("qualify_resume",2),("index_resume",2),
    ("globals_resume",4),("function_resume",5),("assemble_step",5),
    ("assemble_result",2),
];

pub const COMPILED_MAGIC: &[u8; 8] = b"BINAIR01";
/// Versioned binary checked IR, not a source graph or a native Rust ABI.
pub fn compile_package(program: &Program) -> R<Vec<u8>> {
    compiled::encode(&program.0)
}
/// Use a trusted Bina identity allocator/resolver during actual checked
/// package generation. Graph traversal and byte serialization remain host.
pub fn compile_package_with_bina_ids(program: &Program, policy: &Program) -> R<Vec<u8>> {
    compiled::encode_with_ids(&program.0, Some(policy))
}
/// Checked package generation using Bina-owned identities and record layout.
/// The host still traverses the typed IR and validates the resulting package.
pub fn compile_package_with_bina_writer(program: &Program, ids: &Program, writer: &Program) -> R<Vec<u8>> {
    compiled::encode_with_policies(&program.0, Some(ids), Some(writer))
}
/// Experimental ARM64 leaf-function backend. The trusted Bina policy emits
/// raw instructions, not an executable container. Input is independently
/// checked IR; a bounded closed Int/Bool expression subset with an Int result is accepted.
pub fn emit_arm64_subset(policy: &Program, package: &[u8]) -> R<Vec<u8>> {
    if package.len() > 2048 { return Err("ARM64 subset input budget".into()); }
    let program=load_compiled_package(package)?;
    if program.0.contains_assertion(){return Err("experimental ARM64 emitter does not support assert yet".into());}
    if program.0.contains_bitwise(){return Err("experimental ARM64 emitter does not support bitwise operations yet".into());}
    if program.0.contains_division(){return Err("experimental ARM64 emitter does not support integer division/remainder yet".into());}
    if program.ty()!=Ty::Int || program.0.contains_type(Ty::Ref) || !program.imports().is_empty() || program.0.functions.values().any(|f| f.params.len()>4) {
        return Err("ARM64 subset requires a closed Int-result expression".into());
    }
    match policy.call_export("emit_arm64", &[Val::Bytes(Bytes::new(package)?)])? {
        Val::Bytes(code) if !code.as_slice().is_empty() && code.as_slice().len()<=4096 && code.as_slice().len()%4==0 => Ok(code.as_slice().to_vec()),
        _ => Err("unsupported ARM64 subset or invalid emitter output".into()),
    }
}

/// Emit a callable ARM64 export with signature (Bytes, Int) -> Int.
/// ABI: int fn(int64_t *out, const uint64_t *bytes, int64_t offset).
/// The aligned, immutable borrowed buffer contains an eight-byte length then
/// that many bytes, and must remain readable for the complete invocation.
/// Only trusted generated code may be executed; this is not a sandbox.
pub fn emit_arm64_bytes_int_export(policy: &Program, package: &[u8], name: &str) -> R<Vec<u8>> {
    emit_arm64_export_impl(policy,package,name,false,false)
}

/// Generate a closed module export with up to eight Int, Bool or Bytes arguments.
/// ABI: int fn(uint64_t *out, uint64_t capacity, const uint64_t *args).
/// Each argument slot contains an Int bit pattern, canonical Bool (0 or 1),
/// or pointer to aligned immutable [u64 length, bytes]. Capacity is in bytes.
/// Output is an eight-byte Int/Bool or a length-prefixed Bytes copy. All
/// buffers must be valid, aligned, and out must not overlap inputs or args.
/// Failure returns 1 without writing output. Trusted code only, not a sandbox.
pub fn emit_arm64_export(policy: &Program, package: &[u8], name: &str) -> R<Vec<u8>> {
    emit_arm64_export_impl(policy,package,name,true,false)
}
#[cfg(all(target_arch="aarch64",any(target_os="macos",target_os="linux")))]
pub(crate) fn emit_arm64_compiler_export(policy:&Program,package:&[u8],name:&str)->R<Vec<u8>>{
    emit_arm64_export_impl(policy,package,name,true,true)
}
fn emit_arm64_export_impl(policy:&Program,package:&[u8],name:&str,general:bool,compiler_arena:bool)->R<Vec<u8>> {
    emit_arm64_export_dispatch(package,name,general,compiler_arena,&mut |stage,args|policy.call_export(stage,args))
}
pub(crate) fn arm64_export_request(package:&[u8],name:&str,general:bool)->R<(i64,Vec<u8>,usize)> {
    if package.len() > 65_534 {
        return Err(format!("ARM64 export input budget: linked package has {} bytes, limit is 65534", package.len()));
    }
    arm64_export_profile(&load_compiled_package(package)?, name, general)
}

pub(crate) fn arm64_export_profile(program: &Program, name: &str, general: bool) -> R<(i64, Vec<u8>, usize)> {
    if program.0.contains_assertion(){return Err("experimental ARM64 emitter does not support assert yet".into());}
    if program.0.contains_bitwise(){return Err("experimental ARM64 emitter does not support bitwise operations yet".into());}
    if program.0.contains_division(){return Err("experimental ARM64 emitter does not support integer division/remainder yet".into());}
    if !program.0.imports.is_empty(){return Err("ARM64 export requires a closed module".into());}
    let id=program.0.exports.get(name).ok_or("unknown ARM64 export")?;
    let f=&program.0.functions[id];
    let params:Vec<_>=f.params.iter().map(|(_,ty)|*ty).collect();
    if params.len()>8 || (!general && (params!=[Ty::Bytes,Ty::Int] || f.body.ty()!=Ty::Int)){
        return Err("unsupported ARM64 export signature".into());
    }
    let tag=|t:Ty|match t{Ty::Int=>0,Ty::Bool=>1,Ty::Bytes=>2,Ty::Ref=>3};
    let signature:Vec<u8>=params.into_iter().chain(std::iter::once(f.body.ty())).map(tag).collect();
    let id=i64::try_from(id.0).map_err(|_| "ARM64 export ID overflow")?;
    if program.0.functions.len()>254 {return Err("unsupported ARM64 export header".into());}
    Ok((id,signature,program.0.functions.len()))
}

/// Serialize a checked package as a single native-emission request. For
/// oversized IR, the host indexes the original bodies once, then the
/// emitter owns the scan/lower/emit loop over the bounded stream.
fn native_body_windows(
    package: &[u8], start: usize, expected: usize, scan: &dyn Fn(&[u8]) -> R<Vec<u8>>,
) -> R<Vec<std::ops::Range<usize>>> {
    let mut cursor=start;
    let mut ranges=Vec::with_capacity(expected);
    while cursor<package.len() {
        let mut end=cursor.saturating_add(16_384).min(package.len());
        let limit=cursor.saturating_add(65_533).min(package.len());
        let mut out=scan(&package[cursor..end])?;
        if out==[2] && end<limit {
            end=limit;
            out=scan(&package[cursor..end])?;
        }
        if out.first()!=Some(&2) || out.len()<3 || out.len()%2!=1 {
            return Err("native body scan made no progress".into());
        }
        let mut last=cursor;
        for offset in out[1..].chunks_exact(2) {
            let next=cursor+usize::from(u16::from_be_bytes(offset.try_into().unwrap()));
            if next<=last || next>end || ranges.len()==expected {
                return Err("invalid native body range".into());
            }
            ranges.push(last..next);
            last=next;
        }
        cursor=last;
    }
    if ranges.len()!=expected {return Err("native body range count mismatch".into());}
    Ok(ranges)
}

pub(crate) struct Arm64EmissionFrame<'a> {
    header: [u8; 8],
    name: &'a str,
    package: &'a [u8],
    header_end: usize,
    root: std::ops::Range<usize>,
    bodies: Vec<std::ops::Range<usize>>,
}

impl Arm64EmissionFrame<'_> {
    pub(crate) fn write_to(&self, pipe: impl std::io::Write) -> std::io::Result<()> {
        self.write_request(pipe, 0)
    }

    pub(crate) fn write_disk_request(&self, abi: u8, pipe: impl std::io::Write) -> std::io::Result<()> {
        self.write_request(pipe, abi)
    }

    fn write_request(&self, mut pipe: impl std::io::Write, disk_abi: u8) -> std::io::Result<()> {
        let disk = disk_abi >= 13;
        if disk && self.bodies.is_empty() {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "no disk body windows"));
        }
        pipe.write_all(&self.header)?;
        pipe.write_all(self.name.as_bytes())?;
        if disk_abi >= 14 {
            pipe.write_all(&(self.header_end as u32).to_le_bytes())?;
        } else {
            pipe.write_all(&self.package[..self.header_end])?;
        }
        if disk_abi >= 15 {
            pipe.write_all(&(self.root.start as u32).to_le_bytes())?;
        } else {
            pipe.write_all(&self.package[self.root.clone()])?;
        }
        if disk_abi == 13 {
            pipe.write_all(&(self.header_end as u32).to_le_bytes())?;
        }
        for body in &self.bodies {
            pipe.write_all(&(body.len() as u32).to_le_bytes())?;
            if !disk { pipe.write_all(&self.package[body.clone()])?; }
        }
        Ok(())
    }
}

pub(crate) fn arm64_emission_frame<'a>(
    package: &'a [u8], name: &'a str, arena: bool,
    scanner: Option<&dyn Fn(&[u8],u8,&[u8]) -> R<Vec<u8>>>,
) -> R<Arm64EmissionFrame<'a>> {
    if name.is_empty() || name.len() > 128 { return Err("invalid native export name".into()); }
    let mut header=[0;8];
    header[4]=name.len() as u8;
    header[5]=u8::from(arena);
    if package.len() <= 65_534 {
        header[..4].copy_from_slice(&(package.len() as u32).to_le_bytes());
        Ok(Arm64EmissionFrame { header, name, package, header_end: package.len(),
            root: 0..0, bodies: Vec::new() })
    } else {
        let (count,ranges,returns)=if let Some(scan)=scanner {
            let profile=scan(&package[..65_534],3,&[])?;
            let (program,start)=if profile.is_empty() {
                compiled::decode_with_body_start(package)?
            }else{
                if profile.len()!=3 || profile[0]!=3 {return Err("invalid native package header response".into());}
                let start=usize::from(u16::from_be_bytes([profile[1],profile[2]]));
                if !(20..65_534).contains(&start) {return Err("invalid native package header boundary".into());}
                (compiled::decode(package)?,start)
            };
            let returns: Vec<_>=program.functions.values().map(|f| compiled::ty(f.body.ty())).collect();
            let (_,_,count)=arm64_export_profile(&Program(program, None, None),name,true)?;
            (count,native_body_windows(package,start,count+1,&|window|scan(window,2,&[]))?,returns)
        }else{
            let (program,ranges)=compiled::decode_with_body_ranges(package)?;
            let (_,_,count)=arm64_export_profile(&Program(program, None, None),name,true)?;
            (count,ranges,Vec::new())
        };
        let main = ranges.last().ok_or("missing ARM64 root body")?.clone();
        let header_end = ranges[0].start;
        let root_len = header_end + main.len();
        if count == 0 || count > 254 || ranges.len() != count + 1 ||
            root_len > 65_534 || ranges[..count].iter().any(|r| r.is_empty() || r.len() > 65_533)
        {
            return Err("ARM64 body window exceeds its input budget".into());
        }
        if let Some(scan)=scanner {
            // [2] means a scope exceeded the bounded native diagnostic; Rust's
            // full lexical validation above continues to own those cases.
            let checked=scan(&package[main.clone()],8,&[])?;
            if checked!=[1] && checked!=[2] {
                return Err("native emitter rejected top-level variable scope".into());
            }
            for (range,tag) in ranges[..count].iter().zip(returns) {
                let checked=scan(&package[range.clone()],13,&[tag])?;
                if checked!=[1] && checked!=[2] {
                    return Err("native emitter rejected function return type".into());
                }
            }
            let seeds=scan(&package[..header_end],10,&[])?;
            if !seeds.is_empty() {
                let (stride,scope_mode)=match seeds[0] {
                    10 => (8,9),
                    11 => (9,12),
                    _ => return Err("invalid native parameter table".into()),
                };
                let mut left=&seeds[1..];
                for range in &ranges[..count] {
                    let (&arity,ids)=left.split_first().ok_or("missing native parameters")?;
                    let n=usize::from(arity)*stride;
                    let row=ids.get(..n).ok_or("truncated native parameter table")?;
                    let checked=scan(&package[range.clone()],scope_mode,row)?;
                    if checked!=[1] && checked!=[2] {
                        return Err("native emitter rejected function variable scope".into());
                    }
                    left=&ids[n..];
                }
                if !left.is_empty() {return Err("trailing native parameter table".into());}
            }
        }
        header[..4].copy_from_slice(&(root_len as u32).to_le_bytes());
        header[6..].copy_from_slice(&(count as u16).to_le_bytes());
        let mut bodies=ranges;
        bodies.pop();
        Ok(Arm64EmissionFrame { header, name, package, header_end, root: main, bodies })
    }
}

pub(crate) fn emit_arm64_export_dispatch(package:&[u8],name:&str,general:bool,compiler_arena:bool,invoke:&mut dyn FnMut(&str,&[Val])->R<Val>)->R<Vec<u8>> {
    let (profile, windows, input) = if package.len() > 65_534 {
        let (program, ranges) = compiled::decode_with_body_ranges(package)?;
        let profile = arm64_export_profile(&Program(program, None, None), name, general)?;
        let main = ranges.last().ok_or("missing ARM64 root body")?.clone();
        let header_end = ranges[0].start;
        let mut root = package[..header_end].to_vec();
        root.extend_from_slice(&package[main]);
        if root.len() > 65_534 || ranges[..ranges.len() - 1].iter().any(|r| r.len() >= 65_534) {
            return Err("ARM64 body window exceeds its input budget".into());
        }
        (profile, Some((ranges, header_end)), Val::Bytes(Bytes::new(&root)?))
    } else {
        (arm64_export_request(package, name, general)?, None, Val::Bytes(Bytes::new(package)?))
    };
    let (id, signature, function_count) = profile;
    let header=invoke("emit_export_begin",&[input.clone(),Val::Int(id)])?;
    let Val::Bytes(h)=&header else {return Err("invalid ARM64 export header".into())};
    if h.as_slice().len()!=function_count+2 || function_count>254{
        return Err("unsupported ARM64 export header".into());
    }
    let mut state=Val::Bytes(Bytes::new(&[])?);
    let mut lengths=Vec::new();
    let mut fragments=Vec::new();
    const MAX_NATIVE_UNIT:usize=512*1024;

    // Each scan and lowering call advances at most sixteen records. The
    // scheduler has an independent total bound (512 records per body).
    for k in 0..function_count{
        let (function_input, function_state, expected_end) = if let Some((ranges, _)) = &windows {
            let range = ranges[k].clone();
            let mut body = Vec::with_capacity(1 + range.len());
            body.push(0);
            body.extend_from_slice(&package[range]);
            let end = body.len();
            (Val::Bytes(Bytes::new(&body)?), Val::Bytes(Bytes::new(&[0, 1, k as u8])?), Some(end))
        } else { (input.clone(), state.clone(), None) };
        let mut scan=Val::Bytes(Bytes::new(&[])?);
        let mut scan_done=false;
        for _ in 0..32 {
            scan=invoke("emit_export_scan",&[function_input.clone(),header.clone(),function_state.clone(),scan])
                .map_err(|e|format!("ARM64 export scan {k}: {e}"))?;
            let Val::Bytes(s)=&scan else{return Err("invalid ARM64 scan state".into())};
            if s.as_slice().len()<12 || s.as_slice().len()>4611{return Err(format!("unsupported ARM64 scan {k}"));}
            if s.as_slice()[0]==0{scan_done=true;break;}
        }
        if !scan_done{return Err("ARM64 scan stage budget".into());}
        let mut lower=Val::Bytes(Bytes::new(&[])?);
        let mut lower_done=false;
        for _ in 0..32 {
            lower=invoke("emit_export_lower",&[function_input.clone(),scan.clone(),lower])
                .map_err(|e|format!("ARM64 export lower {k}: {e}"))?;
            let Val::Bytes(s)=&lower else{return Err("invalid ARM64 lower state".into())};
            if s.as_slice().len()<4 || s.as_slice().len()>16386{return Err(format!("unsupported ARM64 lower {k}"));}
            if s.as_slice()[..2]==[0,0]{lower_done=true;break;}
        }
        if !lower_done{return Err("ARM64 lower stage budget".into());}
        let fragment=invoke("emit_export_fragment",&[header.clone(),function_state,scan,lower])?;
        let Val::Bytes(s)=fragment else{return Err("invalid ARM64 export fragment".into())};
        let data=s.as_slice();
        if data.len()<7 || data.len()>16451 || (data.len()-3)%4!=0 || data[2]!=k as u8+1{
            return Err(format!("unsupported ARM64 export function {k}"));
        }
        if expected_end.is_some_and(|end| usize::from(u16::from_be_bytes([data[0], data[1]])) != end) {
            return Err(format!("ARM64 export function {k} did not consume its body window"));
        }
        state=Val::Bytes(Bytes::new(&data[..3])?);
        lengths.extend_from_slice(&((data.len()-3) as u16).to_be_bytes());
        if fragments.len()+data.len()-3>MAX_NATIVE_UNIT{return Err("ARM64 machine code budget".into());}
        fragments.extend_from_slice(&data[3..]);
    }
    let Val::Bytes(s)=state else{return Err("invalid ARM64 final state".into())};
    let mut layout = if let Some((_, header_end)) = windows {
        let mut layout = (header_end as u16).to_be_bytes().to_vec();
        layout.push(function_count as u8);
        layout
    } else { s.as_slice().to_vec() };
    layout.extend(lengths);
    let sig=if general{signature}else{Vec::new()};
    let result=invoke("emit_export_prefix",&[input,Val::Bytes(Bytes::new(&layout)?),Val::Int(id),Val::Bytes(Bytes::new(&sig)?),Val::Bool(compiler_arena)])?;
    match result{
        Val::Bytes(code) if !code.as_slice().is_empty() && code.as_slice().len()%4==0 && fragments.len()+code.as_slice().len()<=MAX_NATIVE_UNIT=>{
            let mut output=code.as_slice().to_vec();
            output.extend(fragments);
            Ok(output)
        }
        Val::Bytes(code)=>Err(format!("unsupported ARM64 export prefix: prefix={}, fragments={}, limit={MAX_NATIVE_UNIT}",code.as_slice().len(),fragments.len())),
        _=>Err("unsupported ARM64 export or invalid emitter output".into())
    }
}

pub fn load_compiled_package(bytes: &[u8]) -> R<Program> {
    Ok(Program(compiled::decode(bytes)?, None, None))
}

#[cfg(test)]
#[test]
fn oversized_native_frame_requires_return_check_for_every_function() {
    use std::cell::Cell;
    let mut program=check_source(
        "pub fn first()->Bytes{bytes(0xab)} pub fn second()->Bytes{bytes(0xab)} fn main()->Int{0}"
    ).unwrap();
    // Keep the same typed functions while constructing payloads over the
    // frame threshold without hitting the unrelated source text budget.
    for function in program.0.functions.values_mut() {
        function.body=ir::Expr::Lit(Val::Bytes(Bytes::new(&vec![0xab;33_000]).unwrap()));
    }
    let package=compile_package(&program).unwrap();
    assert!(package.len() > 65_534);
    let (_, bodies) = compiled::decode_with_body_ranges(&package).unwrap();
    for reject_second in [false,true] {
        let seen=Cell::new(0);
        let scan=|window:&[u8],mode:u8,extra:&[u8]| -> R<Vec<u8>> {
            match mode {
                3|10 => Ok(Vec::new()),
                8 => Ok(vec![1]),
                2 => {
                    let start=window.as_ptr() as usize-package.as_ptr() as usize;
                    let end=start+window.len();
                    let mut out=vec![2];
                    for body in bodies.iter().filter(|body| body.end>start && body.end<=end) {
                        out.extend_from_slice(&((body.end-start) as u16).to_be_bytes());
                    }
                    Ok(out)
                }
                13 => {
                    assert_eq!(extra,[2]);
                    seen.set(seen.get()+1);
                    Ok(if reject_second && seen.get()==2 {Vec::new()} else {vec![2]})
                }
                _ => panic!("unexpected native scan mode {mode}"),
            }
        };
        let frame=arm64_emission_frame(&package,"first",true,Some(&scan));
        assert_eq!(seen.get(),2);
        if reject_second {
            assert_eq!(frame.err().as_deref(),Some("native emitter rejected function return type"));
        }else{
            let mut streamed=Vec::new();
            let frame=frame.unwrap();
            frame.write_to(&mut streamed).unwrap();
            let root=bodies.last().unwrap().clone();
            let header_end=bodies[0].start;
            let mut legacy=((header_end+root.len()) as u32).to_le_bytes().to_vec();
            legacy.extend_from_slice(&[5,1,2,0]);
            legacy.extend_from_slice(b"first");
            legacy.extend_from_slice(&package[..header_end]);
            legacy.extend_from_slice(&package[root]);
            for body in &bodies[..2] {
                legacy.extend_from_slice(&(body.len() as u32).to_le_bytes());
                legacy.extend_from_slice(&package[body.clone()]);
            }
            assert_eq!(streamed,legacy);
            for abi in [13,14,15] {
                let mut disk=Vec::new();
                frame.write_disk_request(abi,&mut disk).unwrap();
                let mut expected=legacy[..13].to_vec();
                if abi>=14 {expected.extend_from_slice(&(header_end as u32).to_le_bytes());}
                else {expected.extend_from_slice(&package[..header_end]);}
                if abi==15 {expected.extend_from_slice(&(frame.root.start as u32).to_le_bytes());}
                else {expected.extend_from_slice(&package[frame.root.clone()]);}
                if abi==13 {expected.extend_from_slice(&(header_end as u32).to_le_bytes());}
                for body in &bodies[..2] {
                    expected.extend_from_slice(&(body.len() as u32).to_le_bytes());
                }
                assert_eq!(disk,expected);
            }
        }
    }
}

#[cfg(test)]
#[test]
fn ordinary_native_frame_preserves_wire_bytes() {
    let package=compile_package(&check_source("pub fn go()->Int{0} fn main()->Int{0}").unwrap()).unwrap();
    let frame=arm64_emission_frame(&package,"go",false,None).unwrap();
    let mut actual=Vec::new();
    frame.write_to(&mut actual).unwrap();
    let mut expected=(package.len() as u32).to_le_bytes().to_vec();
    expected.extend_from_slice(&[2,0,0,0]);
    expected.extend_from_slice(b"go");
    expected.extend(package);
    assert_eq!(actual,expected);
}
