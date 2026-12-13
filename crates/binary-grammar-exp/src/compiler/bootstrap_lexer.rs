//! Host transport for the Bina-owned lexical state transitions.
use super::{Bytes, Program, Val, R};

/// The Bina scanner determines all token boundaries, whitespace and errors.
/// Rust only carries the cursor, joins continuation spans and materializes
/// tokens for the existing parser. No host character classification occurs.
pub fn source_tokens_with_bina_lexer(source: &str, lexer: &Program) -> R<Vec<String>> {
    if source.len() > 65536 {
        return Err("source too large".into());
    }
    let data = Val::Bytes(Bytes::new(source.as_bytes())?);
    let mut offset = 0usize;
    let mut pending = None;
    let mut tokens = Vec::new();
    loop {
        let args = [
            data.clone(),
            Val::Int(offset as i64),
            Val::Bool(pending.is_some()),
        ];
        let Val::Int(step) = lexer.call_export("scan", &args)? else {
            return Err("lexer scan must return Int".into());
        };
        match step {
            0 if offset == source.len() && pending.is_none() => return Ok(tokens),
            -1 if pending.is_none() && offset < source.len() => {
                return Err(format!(
                    "invalid character {}",
                    source[offset..].chars().next().unwrap()
                ));
            }
            n if n > 0 => {
                let end = usize::try_from(n / 4).map_err(|_| "invalid lexer offset")?;
                if end <= offset || end > source.len() || !source.is_char_boundary(end) {
                    return Err("invalid lexer span".into());
                }
                match n % 4 {
                    1 if pending.is_none() => {}
                    2 => {
                        let start = pending.take().unwrap_or(offset);
                        tokens.push(source[start..end].to_owned());
                        if tokens.len() > 4096 {
                            return Err("token budget exceeded".into());
                        }
                    }
                    3 => {
                        pending.get_or_insert(offset);
                    }
                    _ => return Err("invalid lexer transition".into()),
                }
                offset = end;
            }
            _ => return Err("invalid lexer transition or UTF-8 input".into()),
        }
    }
}
