//! Local, invocation-owned standard containers. Handles exist only in this
//! instance; no graph authority, persistent representation, or I/O.
use crate::compiler::{self, HostImports, Import, Program, Ty, Val};
use binary_core::NodeId;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

mod text;
mod typed_bytes;

const MAX_CONTAINERS: usize = 64;
const MAX_ELEMENTS: usize = 65_536; // combined live entries, one per collection item
type R<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Vec,
    VecBytes,
    HashMapBytesInt,
    Array,
    HashMap,
    TreeMap,
    HashSet,
    TreeSet,
    Deque,
    Queue,
}
impl Kind {
    fn alias(a: &str) -> Option<Self> {
        Some(match a {
            "vec" => Self::Vec,
            "vec_bytes" => Self::VecBytes,
            "hashmap_bytes_int" => Self::HashMapBytesInt,
            "array" => Self::Array,
            "hashmap" => Self::HashMap,
            "treemap" => Self::TreeMap,
            "hashset" => Self::HashSet,
            "treeset" => Self::TreeSet,
            "deque" => Self::Deque,
            "queue" => Self::Queue,
            _ => return None,
        })
    }
    fn new(self, args: &[Val], remaining: usize) -> R<Container> {
        if self == Self::Array {
            let [Val::Int(length), Val::Int(initial)] = args else {
                return Err("array.new requires Int length and initial value".into());
            };
            if *length < 0 {
                return Err("array length must be nonnegative".into());
            }
            let n = usize::try_from(*length)
                .map_err(|_| "array length exceeds local container element limit")?;
            if n > remaining {
                return Err("array length exceeds local container element limit".into());
            }
            let mut cells = Vec::new();
            cells
                .try_reserve_exact(n)
                .map_err(|_| "array allocation failed")?;
            cells.resize(n, *initial);
            return Ok(Container::Array(cells.into_boxed_slice()));
        }
        if !args.is_empty() {
            return Err("invalid local container constructor".into());
        }
        Ok(match self {
            Self::Array => return Err("invalid array constructor".into()),
            Self::Vec => Container::Vec(Vec::new()),
            Self::VecBytes => Container::VecBytes(Vec::new()),
            Self::HashMapBytesInt => Container::HashMapBytesInt(typed_bytes::Map::default()),
            Self::HashMap => Container::HashMap(HashMap::new()),
            Self::TreeMap => Container::TreeMap(BTreeMap::new()),
            Self::HashSet => Container::HashSet(HashSet::new()),
            Self::TreeSet => Container::TreeSet(BTreeSet::new()),
            Self::Deque => Container::Deque(VecDeque::new()),
            Self::Queue => Container::Queue(VecDeque::new()),
        })
    }
    // Single exact signature source for both the source-language standard
    // prelude and this capability's runtime whitelist.
    fn signature(self, name: &str) -> Option<(&'static [Ty], Ty)> {
        use Ty::{Bool, Int, Ref};
        let signature = match (self, name) {
            (_, "len") => (&[Ref][..], Int),
            (Self::Array, "new") => (&[Int, Int][..], Ref),
            (_, "new") => (&[][..], Ref),
            (Self::Array | Self::Vec, "get") => (&[Ref, Int][..], Int),
            (Self::Array | Self::Vec, "set") => (&[Ref, Int, Int][..], Bool),
            (Self::VecBytes, "get") => (&[Ref, Int][..], Ty::Bytes),
            (Self::VecBytes, "set") => (&[Ref, Int, Ty::Bytes][..], Bool),
            (Self::VecBytes, "push") => (&[Ref, Ty::Bytes][..], Bool),
            (Self::VecBytes, "pop") => (&[Ref][..], Ty::Bytes),
            (Self::HashMapBytesInt, "contains" | "remove") => (&[Ref, Ty::Bytes][..], Bool),
            (Self::HashMapBytesInt, "get") => (&[Ref, Ty::Bytes][..], Int),
            (Self::HashMapBytesInt, "set") => (&[Ref, Ty::Bytes, Int][..], Bool),
            (Self::Vec, "push") => (&[Ref, Int][..], Bool),
            (Self::Vec, "pop") => (&[Ref][..], Int),
            (Self::HashMap | Self::TreeMap, "contains" | "remove") => (&[Ref, Int][..], Bool),
            (Self::HashMap | Self::TreeMap, "get") => (&[Ref, Int][..], Int),
            (Self::HashMap | Self::TreeMap, "set") => (&[Ref, Int, Int][..], Bool),
            (Self::HashSet | Self::TreeSet, "contains" | "insert" | "remove") => (&[Ref, Int][..], Bool),
            (Self::TreeMap | Self::TreeSet, "lower_bound") => (&[Ref, Int][..], Int),
            (Self::TreeMap | Self::TreeSet, "has_lower_bound") => (&[Ref, Int][..], Bool),
            (Self::Deque, "push_front" | "push_back") => (&[Ref, Int][..], Bool),
            (Self::Deque, "pop_front" | "pop_back" | "front" | "back") => (&[Ref][..], Int),
            (Self::Queue, "push") => (&[Ref, Int][..], Bool),
            (Self::Queue, "pop" | "peek") => (&[Ref][..], Int),
            _ => return None,
        };
        Some(signature)
    }
    fn supports(self, import: &Import) -> bool {
        self.signature(&import.name).is_some_and(|(parameters, returns)| {
            import.parameters == parameters && import.returns == returns
        })
    }

}
/// The two precisely supported index traversal kinds. All signatures
/// still come from standard_import, never a duplicate whitelist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IterationKind { Array, Vec }
impl IterationKind {
    pub(crate) const ALL: [Self;2] = [Self::Array,Self::Vec];
    pub(crate) fn constructor(self)->&'static str { match self { Self::Array=>"array.new",Self::Vec=>"vec.new" } }
    pub(crate) fn len(self)->&'static str { match self { Self::Array=>"array.len",Self::Vec=>"vec.len" } }
    pub(crate) fn get(self)->&'static str { match self { Self::Array=>"array.get",Self::Vec=>"vec.get" } }
    pub(crate) fn from_imports(len:Option<&Import>,get:Option<&Import>)->Option<Self>{
        Self::ALL.into_iter().find(|k|len==standard_import(k.len()).as_ref() && get==standard_import(k.get()).as_ref())
    }
}
/// Resolve only an exact, invocation-local standard collection operation.
/// No arbitrary module loading or new host capability is implied.
pub(crate) fn standard_import(qualified: &str) -> Option<Import> {
    let (alias, name) = qualified.split_once('.')?;
    let (parameters, returns) = Kind::alias(alias).and_then(|kind|kind.signature(name)).or_else(||text::signature(alias,name))?;
    Some(Import {
        alias: alias.to_owned(),
        name: name.to_owned(),
        parameters: parameters.to_vec(),
        returns,
    })
}

enum Container {
    Vec(Vec<i64>),
    VecBytes(Vec<crate::compiler::Bytes>),
    HashMapBytesInt(typed_bytes::Map),
    Array(Box<[i64]>),
    HashMap(HashMap<i64, i64>),
    TreeMap(BTreeMap<i64, i64>),
    HashSet(HashSet<i64>),
    TreeSet(BTreeSet<i64>),
    Deque(VecDeque<i64>),
    Queue(VecDeque<i64>),
}
impl Container {
    fn kind(&self) -> Kind {
        match self {
            Self::Vec(_) => Kind::Vec,
            Self::VecBytes(_) => Kind::VecBytes,
            Self::HashMapBytesInt(_) => Kind::HashMapBytesInt,
            Self::Array(_) => Kind::Array,
            Self::HashMap(_) => Kind::HashMap,
            Self::TreeMap(_) => Kind::TreeMap,
            Self::HashSet(_) => Kind::HashSet,
            Self::TreeSet(_) => Kind::TreeSet,
            Self::Deque(_) => Kind::Deque,
            Self::Queue(_) => Kind::Queue,
        }
    }
    fn len(&self) -> usize {
        match self {
            Self::Vec(v) => v.len(),
            Self::VecBytes(v) => v.len(),
            Self::HashMapBytesInt(v) => v.len(),
            Self::Array(v) => v.len(),
            Self::HashMap(v) => v.len(),
            Self::TreeMap(v) => v.len(),
            Self::HashSet(v) => v.len(),
            Self::TreeSet(v) => v.len(),
            Self::Deque(v) | Self::Queue(v) => v.len(),
        }
    }
    fn position(n: i64) -> R<usize> {
        usize::try_from(n).map_err(|_| "vector index out of bounds".into())
    }
    fn grow(available: bool) -> R<()> {
        if available {
            Ok(())
        } else {
            Err("local container element limit exceeded".into())
        }
    }
    fn invoke(&mut self, name: &str, args: &[Val], available: bool) -> R<Val> {
        if name == "len" && args.is_empty() {
            return Ok(Val::Int(self.len() as i64));
        }
        // Hash and ordered implementations share exactly the same map/set API.
        // No iteration order is exposed for a hash container.
        macro_rules! map_ops {
            ($m:expr) => {{
                match (name, args) {
                    ("contains", [Val::Int(k)]) => Ok(Val::Bool($m.contains_key(k))),
                    ("get", [Val::Int(k)]) => $m
                        .get(k)
                        .copied()
                        .map(Val::Int)
                        .ok_or("map key not found".into()),
                    ("set", [Val::Int(k), Val::Int(v)]) => {
                        if !$m.contains_key(k) {
                            Self::grow(available)?;
                        }
                        $m.insert(*k, *v);
                        Ok(Val::Bool(true))
                    }
                    ("remove", [Val::Int(k)]) => Ok(Val::Bool($m.remove(k).is_some())),
                    _ => Err("invalid map operation".into()),
                }
            }};
        }
        macro_rules! set_ops {
            ($m:expr) => {{
                match (name, args) {
                    ("contains", [Val::Int(k)]) => Ok(Val::Bool($m.contains(k))),
                    ("insert", [Val::Int(k)]) => {
                        if !$m.contains(k) {
                            Self::grow(available)?;
                        }
                        Ok(Val::Bool($m.insert(*k)))
                    }
                    ("remove", [Val::Int(k)]) => Ok(Val::Bool($m.remove(k))),
                    _ => Err("invalid set operation".into()),
                }
            }};
        }
        match self {
            Self::Array(v) => match (name, args) {
                ("get", [Val::Int(n)]) => {
                    let i = usize::try_from(*n).map_err(|_| "array index out of bounds")?;
                    v.get(i)
                        .copied()
                        .map(Val::Int)
                        .ok_or("array index out of bounds".into())
                }
                ("set", [Val::Int(n), Val::Int(x)]) => {
                    let i = usize::try_from(*n).map_err(|_| "array index out of bounds")?;
                    *v.get_mut(i).ok_or("array index out of bounds")? = *x;
                    Ok(Val::Bool(true))
                }
                _ => Err("invalid array operation".into()),
            },
            Self::VecBytes(_) | Self::HashMapBytesInt(_) => Err("Bytes containers require local budget".into()),
            Self::Vec(v) => match (name, args) {
                ("get", [Val::Int(n)]) => v
                    .get(Self::position(*n)?)
                    .copied()
                    .map(Val::Int)
                    .ok_or("vector index out of bounds".into()),
                ("set", [Val::Int(n), Val::Int(x)]) => {
                    *v.get_mut(Self::position(*n)?)
                        .ok_or("vector index out of bounds")? = *x;
                    Ok(Val::Bool(true))
                }
                ("push", [Val::Int(x)]) => {
                    Self::grow(available)?;
                    v.push(*x);
                    Ok(Val::Bool(true))
                }
                ("pop", []) => v.pop().map(Val::Int).ok_or("pop from empty vector".into()),
                _ => Err("invalid vector operation".into()),
            },
            Self::HashMap(v) => map_ops!(v),
            Self::TreeMap(v) => match (name, args) {
                ("has_lower_bound", [Val::Int(k)]) => Ok(Val::Bool(v.range(*k..).next().is_some())),
                ("lower_bound", [Val::Int(k)]) => v
                    .range(*k..)
                    .next()
                    .map(|(k, _)| Val::Int(*k))
                    .ok_or("tree map lower bound not found".into()),
                _ => map_ops!(v),
            },
            Self::HashSet(v) => set_ops!(v),
            Self::TreeSet(v) => match (name, args) {
                ("has_lower_bound", [Val::Int(k)]) => Ok(Val::Bool(v.range(*k..).next().is_some())),
                ("lower_bound", [Val::Int(k)]) => v
                    .range(*k..)
                    .next()
                    .copied()
                    .map(Val::Int)
                    .ok_or("tree set lower bound not found".into()),
                _ => set_ops!(v),
            },
            Self::Deque(v) => match (name, args) {
                ("push_front", [Val::Int(x)]) => {
                    Self::grow(available)?;
                    v.push_front(*x);
                    Ok(Val::Bool(true))
                }
                ("push_back", [Val::Int(x)]) => {
                    Self::grow(available)?;
                    v.push_back(*x);
                    Ok(Val::Bool(true))
                }
                ("pop_front", []) => v
                    .pop_front()
                    .map(Val::Int)
                    .ok_or("pop from empty deque".into()),
                ("pop_back", []) => v
                    .pop_back()
                    .map(Val::Int)
                    .ok_or("pop from empty deque".into()),
                ("front", []) => v.front().copied().map(Val::Int).ok_or("empty deque".into()),
                ("back", []) => v.back().copied().map(Val::Int).ok_or("empty deque".into()),
                _ => Err("invalid deque operation".into()),
            },
            Self::Queue(v) => match (name, args) {
                ("push", [Val::Int(x)]) => {
                    Self::grow(available)?;
                    v.push_back(*x);
                    Ok(Val::Bool(true))
                }
                ("pop", []) => v
                    .pop_front()
                    .map(Val::Int)
                    .ok_or("pop from empty queue".into()),
                ("peek", []) => v.front().copied().map(Val::Int).ok_or("empty queue".into()),
                _ => Err("invalid queue operation".into()),
            },
        }
    }
}

#[derive(Default)]
pub(crate) struct Arena {
    byte_budget: typed_bytes::Budget,
    text: text::TextWork,
    containers: Vec<Container>,
    elements: usize,
    // One counter per actively traversed Vec handle. Nested traversal
    // of the same Vec is legal; resize is denied through every alias.
    iterating_vecs: std::collections::BTreeMap<usize,usize>,
}
impl Arena {
    fn index(&self, handle: NodeId) -> R<usize> {
        let n = usize::try_from(handle.0).map_err(|_| "invalid local container handle")?;
        let i = n.checked_sub(1).ok_or("invalid local container handle")?;
        if i >= self.containers.len() {
            return Err("invalid local container handle".into());
        }
        Ok(i)
    }
}
impl HostImports for Arena {
    fn supports(&self, import: &Import) -> bool {
        text::supports(import) || Kind::alias(&import.alias).is_some_and(|kind| kind.supports(import))
    }
    fn begin_vec_iteration(&mut self, value:&Val)->R<()> {
        let Val::Ref(handle)=value else {return Err("invalid local container handle".into());};
        let index=self.index(*handle)?;
        if self.containers[index].kind()!=Kind::Vec {return Err("local container handle type mismatch".into());}
        *self.iterating_vecs.entry(index).or_default()+=1;
        Ok(())
    }
    fn end_vec_iteration(&mut self, value:&Val)->R<()> {
        let Val::Ref(handle)=value else {return Err("invalid local container handle".into());};
        let index=self.index(*handle)?;
        let depth=self.iterating_vecs.get_mut(&index).ok_or("unbalanced vector iteration")?;
        *depth-=1;
        if *depth==0 {self.iterating_vecs.remove(&index);}
        Ok(())
    }
    fn invoke(&mut self, import: &Import, args: &[Val]) -> R<Val> {
        if text::supports(import) { return self.text.invoke(import,args); }
        let kind = Kind::alias(&import.alias)
            .filter(|kind| kind.supports(import))
            .ok_or("ungranted local container import")?;
        if import.name == "new" {
            if self.containers.len() >= MAX_CONTAINERS {
                return Err("local container count limit exceeded".into());
            }
            let container = kind.new(args, MAX_ELEMENTS - self.elements)?;
            self.elements += container.len();
            self.containers.push(container);
            return Ok(Val::Ref(NodeId(self.containers.len() as u64)));
        }
        let Some((Val::Ref(handle), rest)) = args.split_first() else {
            return Err("invalid local container handle".into());
        };
        let index = self.index(*handle)?;
        let c = &mut self.containers[index];
        if c.kind() != kind {
            return Err("local container handle type mismatch".into());
        }
        if kind==Kind::Vec && matches!(import.name.as_str(),"push"|"pop") &&
            self.iterating_vecs.contains_key(&index) {
            return Err("cannot resize Vec during iteration".into());
        }
        let before = c.len();
        let available=self.elements < MAX_ELEMENTS;
        let result=match c {
            Container::VecBytes(v)=>typed_bytes::vec_invoke(v,&import.name,rest,available,&mut self.byte_budget),
            Container::HashMapBytesInt(v)=>v.invoke(&import.name,rest,available,&mut self.byte_budget),
            _=>c.invoke(&import.name,rest,available),
        }?;
        self.elements = self.elements - before + c.len();
        Ok(result)
    }
}

/// Reuse the checked evaluator with a new arena for every invocation.
/// It verifies every declared import before executing anything. Ref handles
/// cannot be supplied by callers, persisted or returned as a result.
fn run_checked(program: &Program) -> R<Val> {
    if program.ty() == Ty::Ref {
        return Err("local container handles cannot escape invocation".into());
    }
    let value = program.run_with_host(&mut Arena::default())?;
    if matches!(value, Val::Ref(_)) {
        return Err("local container handles cannot escape invocation".into());
    }
    Ok(value)
}

fn only_collections(program: &Program) -> bool {
    let imports = program.imports();
    !imports.is_empty()
        && imports
            .iter()
            .all(|import| Arena::default().supports(import))
}

pub fn run_source(source: &str, file: &str) -> R<Val> {
    let program = compiler::check_host_source(source, file).map_err(|diag| match diag.span {
        Some(span) => format!(
            "{file}:{}:{}: {}: {}",
            span.start_line, span.start_column, diag.phase, diag.message
        ),
        None => format!("{file}: {}: {}", diag.phase, diag.message),
    })?;
    run_checked(&program)
}

/// Ordinary *source* run preserves pure execution unless every declared
/// import exactly matches this local host. No fallback chains or graph/IO
/// authority are introduced. Stored graphs and dependency-linked packages
/// cannot enter this mode.
pub fn run_source_auto(source: &str, file: &str) -> R<Val> {
    let program = compiler::check_source(source)?;
    if only_collections(&program) {
        // Reuse the opt-in executor (which retains the actual source map).
        // Only compilation is repeated; guest effects execute exactly once.
        run_source(source, file)
    } else if program.imports().is_empty() && program.contains_assertion() {
        // Preserve ordinary pure grants; retain source locations for
        // explicit assertion faults. Compilation is repeated, not effects.
        let located=compiler::check_host_source(source,file).map_err(|diag|diag.message)?;
        located.run()
    } else {
        program.run()
    }
}

/// Only a directly loaded, validated BINAIR01 checked IR package is accepted,
/// not a linked package-store program, saved graph, or machine-code image.
/// The decoder refuses reference literals, and this entry accepts no args.
pub fn run_compiled(bytes: &[u8], explicit: bool) -> R<Val> {
    let program = compiler::load_compiled_package(bytes)?;
    if explicit || only_collections(&program) {
        run_checked(&program)
    } else {
        program.run()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn array_fold_reads_every_item_once_even_with_false_bool_accumulator() {
        #[derive(Default)]
        struct Counted { arena:Arena, counts:std::collections::BTreeMap<String,usize> }
        impl HostImports for Counted {
            fn supports(&self,i:&Import)->bool{self.arena.supports(i)}
            fn invoke(&mut self,i:&Import,args:&[Val])->R<Val>{
                *self.counts.entry(format!("{}.{}",i.alias,i.name)).or_default()+=1;
                self.arena.invoke(i,args)
            }
        }
        for (source,expect) in [
            ("fn main()->Bool{let a=array.new(5,2);for item in a with value:Bool=false{next:false}}",Val::Bool(false)),
            ("fn main()->Int{let a=array.new(5,2);for item in a{false}}",Val::Int(5)),
        ]{
            let p=crate::compiler::check_source(source).unwrap();
            let mut h=Counted::default();
            assert_eq!(p.run_with_host(&mut h).unwrap(),expect);
            assert_eq!(h.counts,[
                ("array.new".into(),1),("array.len".into(),1),("array.get".into(),5)
            ].into_iter().collect());
            let bytes=crate::compiler::compile_package(&p).unwrap();
            let q=crate::compiler::load_compiled_package(&bytes).unwrap();
            let mut h2=Counted::default();
            assert_eq!(q.run_with_host(&mut h2).unwrap(),expect);
            assert_eq!(h.counts,h2.counts);
        }
    }
    #[test]
    fn vec_iteration_counts_reads_and_releases_guard_after_error() {
        #[derive(Default)]
        struct Counted { arena:Arena, counts:std::collections::BTreeMap<String,usize>, begin:usize, end:usize }
        impl HostImports for Counted {
            fn supports(&self,i:&Import)->bool{self.arena.supports(i)}
            fn invoke(&mut self,i:&Import,args:&[Val])->R<Val>{
                *self.counts.entry(format!("{}.{}",i.alias,i.name)).or_default()+=1;
                self.arena.invoke(i,args)
            }
            fn begin_vec_iteration(&mut self,value:&Val)->R<()>{self.begin+=1;self.arena.begin_vec_iteration(value)}
            fn end_vec_iteration(&mut self,value:&Val)->R<()>{self.end+=1;self.arena.end_vec_iteration(value)}
        }
        let src="fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,3);let q:Bool=vec.push(v,5);for x in v{false}}";
        let p=crate::compiler::check_source(src).unwrap();
        let bytes=crate::compiler::compile_package(&p).unwrap();
        for p in [p,crate::compiler::load_compiled_package(&bytes).unwrap()]{
            let mut h=Counted::default();
            assert_eq!(p.run_with_host(&mut h).unwrap(),Val::Int(2));
            assert_eq!(h.counts,[("vec.new".into(),1),("vec.push".into(),2),("vec.len".into(),1),("vec.get".into(),2)].into_iter().collect());
            assert_eq!((h.begin,h.end),(1,1));
            assert!(h.arena.iterating_vecs.is_empty());
        }
        let invalid="fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,3);let q:Bool=vec.push(v,5);let alias:Ref=v;for x in v{let old:Int=vec.pop(alias);vec.push(alias,old)}}";
        let p=crate::compiler::check_source(invalid).unwrap();
        let mut h=Counted::default();
        assert!(p.run_with_host(&mut h).unwrap_err().contains("cannot resize Vec"));
        assert_eq!((h.begin,h.end),(1,1));
        assert!(h.arena.iterating_vecs.is_empty());
        // The denied pop did not mutate the container, even before unwind.
        let handle=Val::Ref(NodeId(1));
        let len=standard_import("vec.len").unwrap();
        let get=standard_import("vec.get").unwrap();
        let push=standard_import("vec.push").unwrap();
        assert_eq!(h.invoke(&len,&[handle.clone()]).unwrap(),Val::Int(2));
        assert_eq!(h.invoke(&get,&[handle.clone(),Val::Int(1)]).unwrap(),Val::Int(5));
        assert_eq!(h.invoke(&push,&[handle,Val::Int(9)]).unwrap(),Val::Bool(true));
        let fuel="fn main()->Int{let v=vec.new();let i:Int=while n:Int=0;n<1200{let p:Bool=vec.push(v,1);n+1};for x in v{x}}";
        let mut h=Counted::default();
        assert!(crate::compiler::check_source(fuel).unwrap().run_with_host(&mut h).unwrap_err().contains("budget exceeded"));
        assert_eq!((h.begin,h.end),(1,1));
        assert!(h.arena.iterating_vecs.is_empty());
        // A host that supports the old imports but has no protection
        // capability must not attempt traversal at all.
        #[derive(Default)]
        struct Unguarded(Arena);
        impl HostImports for Unguarded {
            fn supports(&self,i:&Import)->bool{self.0.supports(i)}
            fn invoke(&mut self,i:&Import,args:&[Val])->R<Val>{self.0.invoke(i,args)}
        }
        let mut h=Unguarded::default();
        assert!(crate::compiler::check_source(src).unwrap().run_with_host(&mut h).unwrap_err().contains("host lacks protected Vec traversal"));
    }
    fn import(name: &str, parameters: Vec<Ty>, returns: Ty) -> Import {
        Import {
            alias: "vec".into(),
            name: name.into(),
            parameters,
            returns,
        }
    }
    #[test]
    fn local_storage_bounds_and_no_invalid_handle_mutation() {
        let mut h = Arena::default();
        let new = import("new", vec![], Ty::Ref);
        let push = import("push", vec![Ty::Ref, Ty::Int], Ty::Bool);
        let pop = import("pop", vec![Ty::Ref], Ty::Int);
        let get = import("get", vec![Ty::Ref, Ty::Int], Ty::Int);
        let set = import("set", vec![Ty::Ref, Ty::Int, Ty::Int], Ty::Bool);
        let a = h.invoke(&new, &[]).unwrap();
        let b = h.invoke(&new, &[]).unwrap();
        assert_ne!(a, b);
        for _ in 2..MAX_CONTAINERS {
            h.invoke(&new, &[]).unwrap();
        }
        assert!(h.invoke(&new, &[]).unwrap_err().contains("count limit"));
        for i in 0..MAX_ELEMENTS {
            h.invoke(&push, &[a.clone(), Val::Int(i as i64)]).unwrap();
        }
        assert!(h
            .invoke(&push, &[b.clone(), Val::Int(0)])
            .unwrap_err()
            .contains("element limit"));
        assert!(h
            .invoke(&set, &[a.clone(), Val::Int(-1), Val::Int(99)])
            .is_err());
        assert!(h
            .invoke(&get, &[a.clone(), Val::Int(MAX_ELEMENTS as i64)])
            .is_err());
        assert!(h
            .invoke(&push, &[Val::Ref(NodeId(0)), Val::Int(9)])
            .is_err());
        assert!(h
            .invoke(&push, &[Val::Ref(NodeId(999)), Val::Int(9)])
            .is_err());
        assert!(h.invoke(&pop, &[b.clone()]).is_err());
        assert_eq!(
            h.invoke(&get, &[a.clone(), Val::Int(0)]).unwrap(),
            Val::Int(0)
        );
        h.invoke(&set, &[a.clone(), Val::Int(0), Val::Int(-42)])
            .unwrap();
        assert_eq!(
            h.invoke(&get, &[a.clone(), Val::Int(0)]).unwrap(),
            Val::Int(-42)
        );
        assert_eq!(
            h.invoke(&pop, &[a]).unwrap(),
            Val::Int(MAX_ELEMENTS as i64 - 1)
        );
        h.invoke(&push, &[b.clone(), Val::Int(7)]).unwrap();
        assert_eq!(h.invoke(&pop, &[b]).unwrap(), Val::Int(7));
    }
    #[test]
    fn mixed_arena_budget_is_shared_and_releases_entries() {
        let mut h = Arena::default();
        let imp = |alias: &str, name: &str, parameters: Vec<Ty>, returns: Ty| Import {
            alias: alias.into(),
            name: name.into(),
            parameters,
            returns,
        };
        let new =
            |h: &mut Arena, alias| h.invoke(&imp(alias, "new", vec![], Ty::Ref), &[]).unwrap();
        let q = new(&mut h, "queue");
        let m = new(&mut h, "hashmap");
        let s = new(&mut h, "treeset");
        let push = imp("queue", "push", vec![Ty::Ref, Ty::Int], Ty::Bool);
        let pop = imp("queue", "pop", vec![Ty::Ref], Ty::Int);
        let set = imp("hashmap", "set", vec![Ty::Ref, Ty::Int, Ty::Int], Ty::Bool);
        let get = imp("hashmap", "get", vec![Ty::Ref, Ty::Int], Ty::Int);
        let insert = imp("treeset", "insert", vec![Ty::Ref, Ty::Int], Ty::Bool);
        let remove = imp("treeset", "remove", vec![Ty::Ref, Ty::Int], Ty::Bool);
        let lower = imp("treeset", "lower_bound", vec![Ty::Ref, Ty::Int], Ty::Int);
        for n in 0..MAX_ELEMENTS - 2 {
            h.invoke(&push, &[q.clone(), Val::Int(n as i64)]).unwrap();
        }
        h.invoke(&set, &[m.clone(), Val::Int(i64::MIN), Val::Int(1)])
            .unwrap();
        h.invoke(&insert, &[s.clone(), Val::Int(i64::MAX)]).unwrap();
        assert_eq!(h.elements, MAX_ELEMENTS);
        // At full capacity, replacement and duplicate insertion still work
        // without growing; a new entry in any other container must fail.
        h.invoke(&set, &[m.clone(), Val::Int(i64::MIN), Val::Int(2)])
            .unwrap();
        assert_eq!(
            h.invoke(&insert, &[s.clone(), Val::Int(i64::MAX)]).unwrap(),
            Val::Bool(false)
        );
        assert!(h
            .invoke(&push, &[q.clone(), Val::Int(9)])
            .unwrap_err()
            .contains("element limit"));
        assert!(h
            .invoke(&set, &[m.clone(), Val::Int(5), Val::Int(9)])
            .unwrap_err()
            .contains("element limit"));
        assert!(h
            .invoke(&insert, &[s.clone(), Val::Int(0)])
            .unwrap_err()
            .contains("element limit"));
        assert_eq!(
            h.invoke(&get, &[m.clone(), Val::Int(i64::MIN)]).unwrap(),
            Val::Int(2)
        );
        assert_eq!(
            h.invoke(&lower, &[s.clone(), Val::Int(i64::MAX)]).unwrap(),
            Val::Int(i64::MAX)
        );
        assert_eq!(h.elements, MAX_ELEMENTS);
        assert!(h
            .invoke(&get, &[q.clone(), Val::Int(0)])
            .unwrap_err()
            .contains("type mismatch"));
        assert_eq!(h.invoke(&pop, &[q.clone()]).unwrap(), Val::Int(0));
        assert_eq!(h.elements, MAX_ELEMENTS - 1);
        h.invoke(&set, &[m.clone(), Val::Int(5), Val::Int(9)])
            .unwrap();
        assert_eq!(h.elements, MAX_ELEMENTS);
        assert_eq!(
            h.invoke(&remove, &[s.clone(), Val::Int(i64::MAX)]).unwrap(),
            Val::Bool(true)
        );
        assert_eq!(
            h.invoke(&remove, &[s, Val::Int(i64::MAX)]).unwrap(),
            Val::Bool(false)
        );
        h.invoke(&push, &[q, Val::Int(-1)]).unwrap();
        assert_eq!(h.elements, MAX_ELEMENTS);
        // Count budget is also shared across kinds even for empty containers.
        for n in 3..MAX_CONTAINERS {
            new(&mut h, if n % 2 == 0 { "treemap" } else { "hashset" });
        }
        assert!(h
            .invoke(&imp("deque", "new", vec![], Ty::Ref), &[])
            .unwrap_err()
            .contains("count limit"));
        assert_eq!(h.elements, MAX_ELEMENTS);
    }
    #[test]
    fn fixed_array_capacity_initialization_and_kind_guards() {
        let mut h = Arena::default();
        let imp = |alias: &str, name: &str, parameters: Vec<Ty>, returns: Ty| Import {
            alias: alias.into(),
            name: name.into(),
            parameters,
            returns,
        };
        let new = imp("array", "new", vec![Ty::Int, Ty::Int], Ty::Ref);
        let len = imp("array", "len", vec![Ty::Ref], Ty::Int);
        let get = imp("array", "get", vec![Ty::Ref, Ty::Int], Ty::Int);
        let set = imp("array", "set", vec![Ty::Ref, Ty::Int, Ty::Int], Ty::Bool);
        assert!(h
            .invoke(&new, &[Val::Int(-1), Val::Int(0)])
            .unwrap_err()
            .contains("nonnegative"));
        assert!(h
            .invoke(&new, &[Val::Int(i64::MAX), Val::Int(0)])
            .unwrap_err()
            .contains("element limit"));
        assert!(h.invoke(&new, &[Val::Bool(true), Val::Int(0)]).is_err());
        assert!(h.containers.is_empty());
        let a = h
            .invoke(&new, &[Val::Int(MAX_ELEMENTS as i64 - 1), Val::Int(-42)])
            .unwrap();
        let q = h
            .invoke(&imp("queue", "new", vec![], Ty::Ref), &[])
            .unwrap();
        let push = imp("queue", "push", vec![Ty::Ref, Ty::Int], Ty::Bool);
        let pop = imp("queue", "pop", vec![Ty::Ref], Ty::Int);
        h.invoke(&push, &[q.clone(), Val::Int(7)]).unwrap();
        assert_eq!(h.elements, MAX_ELEMENTS);
        let last = Val::Int(MAX_ELEMENTS as i64 - 2);
        assert_eq!(
            h.invoke(&get, &[a.clone(), last.clone()]).unwrap(),
            Val::Int(-42)
        );
        assert!(h
            .invoke(&new, &[Val::Int(1), Val::Int(0)])
            .unwrap_err()
            .contains("element limit"));
        assert_eq!(h.containers.len(), 2);
        assert!(h
            .invoke(&set, &[a.clone(), Val::Int(-1), Val::Int(17)])
            .unwrap_err()
            .contains("out of bounds"));
        assert_eq!(
            h.invoke(&get, &[a.clone(), Val::Int(0)]).unwrap(),
            Val::Int(-42)
        );
        h.invoke(&set, &[a.clone(), last.clone(), Val::Int(99)])
            .unwrap();
        assert_eq!(h.invoke(&get, &[a.clone(), last]).unwrap(), Val::Int(99));
        assert_eq!(
            h.invoke(&len, &[a.clone()]).unwrap(),
            Val::Int(MAX_ELEMENTS as i64 - 1)
        );
        let vec_push = imp("vec", "push", vec![Ty::Ref, Ty::Int], Ty::Bool);
        assert!(h
            .invoke(&vec_push, &[a, Val::Int(0)])
            .unwrap_err()
            .contains("type mismatch"));
        let empty = h.invoke(&new, &[Val::Int(0), Val::Int(17)]).unwrap();
        assert_eq!(h.invoke(&len, &[empty]).unwrap(), Val::Int(0));
        assert_eq!(h.elements, MAX_ELEMENTS);
        h.invoke(&pop, &[q]).unwrap();
        let one = h.invoke(&new, &[Val::Int(1), Val::Int(17)]).unwrap();
        assert_eq!(h.invoke(&get, &[one, Val::Int(0)]).unwrap(), Val::Int(17));
        assert_eq!(h.elements, MAX_ELEMENTS);
    }
}

#[cfg(test)]
mod hash_bench;

#[cfg(test)]
mod native_hash_bench;
