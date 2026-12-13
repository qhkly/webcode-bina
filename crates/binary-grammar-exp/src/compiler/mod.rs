//! Compiler API shared by the CLI and future IDE/MCP integrations.
//! All functions are pure with respect to files, subprocesses and network.
mod ir;
mod lower;
mod surface;
use crate::{grammar::World, wml};
pub use ir::{FunctionSignature, Ty, Val};
type R<T> = Result<T, String>;

/// Opaque checked program: only the validator can construct it.
pub struct Program(ir::Executable);
impl Program {
    pub fn ty(&self) -> Ty {
        self.0.ty()
    }
    pub fn run(&self) -> R<Val> {
        self.0.run()
    }
    pub fn exports(&self) -> Vec<FunctionSignature> {
        self.0.exports()
    }
    pub fn call_export(&self, name: &str, args: &[Val]) -> R<Val> {
        self.0.call_export(name, args)
    }
    /// Transitional AOT backend. No graph-provided text is interpolated as Rust code.
    pub fn emit_rust(&self) -> String {
        self.0.emit_rust()
    }
}
pub fn source_to_graph(source: &str) -> R<String> {
    surface::graph(source)
}
pub fn parse_graph(source: &str) -> R<World> {
    Ok(wml::compile(source).map_err(|e| format!("{e:?}"))?.world)
}
pub fn check_world(world: &World) -> R<Program> {
    Ok(Program(lower::Lower::new(world)?.program()?))
}
pub fn check_source(source: &str) -> R<Program> {
    check_world(&parse_graph(&source_to_graph(source)?)?)
}
