//! Bounded driver for the resumable expression parser. A round trip passes
//! immutable tokens and the previous continuation. Only Bina consumes syntax,
//! selects precedence and emits records. The host checks lengths and progress.
use super::{Bytes, Program, Val, R};

pub(super) fn parse(program: &Program, encoded: &[u8]) -> R<Vec<(u8, usize)>> {
    let input = Val::Bytes(Bytes::new(encoded)?);
    let mut state = Bytes::new(&[])?;
    let mut previous = 0;
    // Each unfinished round must consume at least one new token. One final
    // round is allowed to reduce remaining frames at the end of input.
    for _ in 0..=encoded.len() {
        let next =
            program.call_export("parse_expression_v6", &[input.clone(), Val::Bytes(state)])?;
        let Val::Bytes(buf) = next else {
            return Err("stream parser must return Bytes".into());
        };
        let data = buf.as_slice();
        match data.first() {
            None => return Ok(vec![]),
            Some(2) => {
                let records = &data[1..];
                if records.len() % 3 != 0 || records.len() > 6 * encoded.len() {
                    return Err("invalid stream AST size".into());
                }
                return Ok(records
                    .chunks_exact(3)
                    .map(|r| (r[0], usize::from(u16::from_be_bytes([r[1], r[2]]))))
                    .collect());
            }
            Some(0 | 1) if data.len() >= 4 => {
                let depth = usize::from(data[1]);
                let pos = usize::from(u16::from_be_bytes([data[2], data[3]]));
                let start = 4 + depth * 5;
                if pos <= previous || pos > encoded.len() {
                    return Err("invalid stream parser progress".into());
                }
                if depth >= 100
                    || depth > pos
                    || data.len() < start
                    || (data.len() - start) % 3 != 0
                    || data.len() - start > 6 * pos
                {
                    return Err("invalid stream parser state".into());
                }
                previous = pos;
                state = buf;
            }
            _ => return Err("invalid stream parser reply".into()),
        }
    }
    Err("stream parser failed to terminate".into())
}
