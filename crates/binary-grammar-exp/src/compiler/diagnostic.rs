//! Ephemeral source diagnostics. Byte ranges are never encoded into the graph.
use super::{lower::Lower, surface, Program};

/// Zero-based half-open UTF-8 bytes; one-based Unicode scalar line/columns.
/// A zero-length range is a point such as the end of the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceSpan {
    pub start_byte: usize,
    pub end_byte: usize,
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}
impl SourceSpan {
    pub(super) fn from_bytes(source: &str, start: usize, end: usize) -> Option<Self> {
        if start > end || !source.is_char_boundary(start) || !source.is_char_boundary(end) {
            return None;
        }
        fn position(source: &str, at: usize) -> (usize, usize) {
            let prefix = &source[..at];
            let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
            let column = prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1;
            (line, column)
        }
        let (start_line, start_column) = position(source, start);
        let (end_line, end_column) = position(source, end);
        Some(Self {
            start_byte: start,
            end_byte: end,
            start_line,
            start_column,
            end_line,
            end_column,
        })
    }
}

/// A single checked compiler failure. Missing positions are represented as None,
/// never by fabricated line 1 or a search for matching error text in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceDiagnostic {
    pub phase: &'static str,
    pub message: String,
    pub span: Option<SourceSpan>,
}

impl SourceDiagnostic {
    pub(super) fn new(
        phase: &'static str,
        message: impl Into<String>,
        span: Option<SourceSpan>,
    ) -> Self {
        Self {
            phase,
            message: message.into(),
            span,
        }
    }
}

/// Run the normal reference frontend and lowerer with a transient mapping from
/// source tokens to the actual file-local WML identities. The compiler and its
/// checked graph are unchanged; no alternate type checker or persisted format.
pub fn check_source_diagnostic(source: &str) -> Result<Program, SourceDiagnostic> {
    let (graph, locations) = surface::graph_diagnostic(source)?;
    let compiled = crate::wml::compile(&graph)
        .map_err(|e| SourceDiagnostic::new("graph", format!("{e:?}"), None))?;
    let mut lower = Lower::new(&compiled.world)
        .map_err(|message| SourceDiagnostic::new("graph", message, None))?;
    match lower.program() {
        Ok(program) => Ok(Program(program)),
        Err(message) => {
            let by_node: std::collections::BTreeMap<_, _> = locations
                .into_iter()
                .filter_map(|(id, range)| compiled.node(&id).map(|node| (node, range)))
                .collect();
            let span = lower.error_nodes.iter().find_map(|node| {
                let &(start, end) = by_node.get(node)?;
                SourceSpan::from_bytes(source, start, end)
            });
            let phase = if message.starts_with("type error:") {
                "type"
            } else {
                "graph"
            };
            Err(SourceDiagnostic::new(phase, message, span))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_trace_does_not_change_canonical_graph() {
        for source in [
            "fn main()->Int{40+2}",
            "fn main()->Int{while i:Int=0;i<7{i+1}}",
            "fn main()->Int{let n:Int=2;other(n)} fn other(x:Int)->Int{x*21}",
            "fn main()->Bytes{\"茶😀\"}",
            include_str!("../../../../examples/order-system/reference-mall-reserve.bina"),
        ] {
            let expected = surface::graph(source).unwrap();
            let (actual, _) = surface::graph_diagnostic(source).unwrap();
            assert_eq!(expected, actual);
        }
    }
}
