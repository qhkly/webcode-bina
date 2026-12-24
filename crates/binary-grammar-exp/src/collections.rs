//! Local, invocation-owned standard container experiment. Handles exist only
//! inside this host; no graph authority, persistent representation, or I/O.
use crate::compiler::{self, HostImports, Import, Program, Ty, Val};
use binary_core::NodeId;

const MAX_VECTORS: usize = 64;
const MAX_ELEMENTS: usize = 65_536;
type R<T> = Result<T, String>;

#[derive(Default)]
struct Vectors {
    vectors: Vec<Vec<i64>>,
    elements: usize,
}

impl Vectors {
    fn index(&self, handle: NodeId) -> R<usize> {
        let n = usize::try_from(handle.0).map_err(|_| "invalid local vector handle")?;
        let i = n.checked_sub(1).ok_or("invalid local vector handle")?;
        if i >= self.vectors.len() {
            return Err("invalid local vector handle".into());
        }
        Ok(i)
    }
    fn position(n: i64) -> R<usize> {
        usize::try_from(n).map_err(|_| "vector index out of bounds".into())
    }
}
impl HostImports for Vectors {
    fn supports(&self, import: &Import) -> bool {
        import.alias == "vec"
            && matches!(
                (
                    import.name.as_str(),
                    import.parameters.as_slice(),
                    import.returns
                ),
                ("new", [], Ty::Ref)
                    | ("len", [Ty::Ref], Ty::Int)
                    | ("get", [Ty::Ref, Ty::Int], Ty::Int)
                    | ("set", [Ty::Ref, Ty::Int, Ty::Int], Ty::Bool)
                    | ("push", [Ty::Ref, Ty::Int], Ty::Bool)
                    | ("pop", [Ty::Ref], Ty::Int)
            )
    }
    fn invoke(&mut self, import: &Import, args: &[Val]) -> R<Val> {
        if !self.supports(import) {
            return Err("ungranted local vector import".into());
        }
        match (import.name.as_str(), args) {
            ("new", []) => {
                if self.vectors.len() >= MAX_VECTORS {
                    return Err("vector count limit exceeded".into());
                }
                self.vectors.push(Vec::new());
                Ok(Val::Ref(NodeId(self.vectors.len() as u64)))
            }
            ("len", [Val::Ref(h)]) => Ok(Val::Int(self.vectors[self.index(*h)?].len() as i64)),
            ("get", [Val::Ref(h), Val::Int(n)]) => {
                let v = &self.vectors[self.index(*h)?];
                v.get(Self::position(*n)?)
                    .copied()
                    .map(Val::Int)
                    .ok_or("vector index out of bounds".into())
            }
            ("set", [Val::Ref(h), Val::Int(n), Val::Int(value)]) => {
                let i = self.index(*h)?;
                *self.vectors[i]
                    .get_mut(Self::position(*n)?)
                    .ok_or("vector index out of bounds")? = *value;
                Ok(Val::Bool(true))
            }
            ("push", [Val::Ref(h), Val::Int(value)]) => {
                let i = self.index(*h)?;
                if self.elements >= MAX_ELEMENTS {
                    return Err("vector element limit exceeded".into());
                }
                self.vectors[i].push(*value);
                self.elements += 1;
                Ok(Val::Bool(true))
            }
            ("pop", [Val::Ref(h)]) => {
                let i = self.index(*h)?;
                let value = self.vectors[i].pop().ok_or("pop from empty vector")?;
                self.elements -= 1;
                Ok(Val::Int(value))
            }
            _ => Err("invalid local vector invocation".into()),
        }
    }
}

/// Reuse the checked evaluator with a new arena for every invocation.
/// It verifies every declared import before executing anything. Ref handles
/// cannot be supplied by callers, persisted or returned as a result.
fn run_checked(program: &Program) -> R<Val> {
    if program.ty() == Ty::Ref {
        return Err("local vector handles cannot escape invocation".into());
    }
    let value = program.run_with_host(&mut Vectors::default())?;
    if matches!(value, Val::Ref(_)) {
        return Err("local vector handles cannot escape invocation".into());
    }
    Ok(value)
}

fn only_vectors(program: &Program) -> bool {
    let imports = program.imports();
    !imports.is_empty() && imports.iter().all(|import| Vectors::default().supports(import))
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
    if only_vectors(&program) {
        // Reuse the opt-in executor (which retains the actual source map).
        // Only compilation is repeated; guest effects execute exactly once.
        run_source(source, file)
    } else {
        program.run()
    }
}

/// Only a directly loaded, validated BINAIR01 checked IR package is accepted,
/// not a linked package-store program, saved graph, or machine-code image.
/// The decoder refuses reference literals, and this entry accepts no args.
pub fn run_compiled(bytes: &[u8], explicit: bool) -> R<Val> {
    let program = compiler::load_compiled_package(bytes)?;
    if explicit || only_vectors(&program) {
        run_checked(&program)
    } else {
        program.run()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let mut h = Vectors::default();
        let new = import("new", vec![], Ty::Ref);
        let push = import("push", vec![Ty::Ref, Ty::Int], Ty::Bool);
        let pop = import("pop", vec![Ty::Ref], Ty::Int);
        let get = import("get", vec![Ty::Ref, Ty::Int], Ty::Int);
        let set = import("set", vec![Ty::Ref, Ty::Int, Ty::Int], Ty::Bool);
        let a = h.invoke(&new, &[]).unwrap();
        let b = h.invoke(&new, &[]).unwrap();
        assert_ne!(a, b);
        for _ in 2..MAX_VECTORS {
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
}
