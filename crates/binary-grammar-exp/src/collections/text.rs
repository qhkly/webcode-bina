//! Bounded, deterministic local text operations on immutable Bytes, not a
//! String type or a permission to read external text.
use crate::compiler::{Bytes, Import, Ty, Val};
type R<T> = Result<T, String>;

// Independent per-invocation accounting: permit 64 maximum-sized input scans.
// Slice additionally reserves its worst-case output copy before doing work.
// The ordinary evaluator call/fuel and Bytes length limits remain unchanged.
const WORK_BYTES: usize = Bytes::MAX_LEN * 64;
pub(super) struct TextWork {
    remaining: usize,
}
impl Default for TextWork {
    fn default() -> Self {
        Self {
            remaining: WORK_BYTES,
        }
    }
}
pub(super) fn signature(alias: &str, name: &str) -> Option<(&'static [Ty], Ty)> {
    use Ty::{Bool, Bytes, Int};
    Some(match (alias, name) {
        ("int", "parse") => (&[Bytes], Int),
        ("int", "valid") => (&[Bytes], Bool),
        ("int", "format") => (&[Int], Bytes),
        ("utf8", "valid") => (&[Bytes], Bool),
        ("utf8", "len") => (&[Bytes], Int),
        ("utf8", "at") => (&[Bytes, Int], Int),
        ("utf8", "slice") => (&[Bytes, Int, Int], Bytes),
        ("utf8", "from_codepoint") => (&[Int], Bytes),
        _ => return None,
    })
}
pub(super) fn supports(i: &Import) -> bool {
    signature(&i.alias, &i.name).is_some_and(|(p, r)| i.parameters == p && i.returns == r)
}
// Only these two expected data failures are converted into validation false.
enum DecimalError {
    Syntax,
    Overflow,
}
fn decimal(raw: &[u8]) -> Result<i64, DecimalError> {
    let digits = if matches!(raw.first(), Some(b'+' | b'-')) {
        &raw[1..]
    } else {
        raw
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return Err(DecimalError::Syntax);
    }
    let s = std::str::from_utf8(raw).map_err(|_| DecimalError::Syntax)?;
    s.parse::<i64>().map_err(|_| DecimalError::Overflow)
}
fn utf8(bytes: &Bytes) -> R<&str> {
    std::str::from_utf8(bytes.as_slice()).map_err(|_| "invalid UTF-8 text".into())
}
fn position(n: i64) -> R<usize> {
    usize::try_from(n).map_err(|_| "UTF-8 scalar index out of bounds".into())
}
impl TextWork {
    fn reserve(&mut self, n: usize) -> R<()> {
        self.remaining = self
            .remaining
            .checked_sub(n)
            .ok_or("local text work byte limit exceeded")?;
        Ok(())
    }
    pub(super) fn invoke(&mut self, i: &Import, args: &[Val]) -> R<Val> {
        if !supports(i) {
            return Err("ungranted local text import".into());
        }
        match (i.alias.as_str(), i.name.as_str(), args) {
            ("int", "parse" | "valid", [Val::Bytes(b)]) => {
                self.reserve(b.as_slice().len() * 3)?;
                let result = decimal(b.as_slice());
                if i.name == "valid" {
                    return Ok(Val::Bool(result.is_ok()));
                }
                result.map(Val::Int).map_err(|e| match e {
                    DecimalError::Syntax => "invalid decimal integer text".into(),
                    DecimalError::Overflow => "decimal integer overflow".into(),
                })
            }
            ("int", "format", [Val::Int(n)]) => {
                self.reserve(20)?;
                Ok(Val::Bytes(Bytes::new(n.to_string().as_bytes())?))
            }
            ("utf8", "valid", [Val::Bytes(b)]) => {
                self.reserve(b.as_slice().len())?;
                Ok(Val::Bool(utf8(b).is_ok()))
            }
            ("utf8", "len", [Val::Bytes(b)]) => {
                self.reserve(b.as_slice().len() * 2)?;
                Ok(Val::Int(utf8(b)?.chars().count() as i64))
            }
            ("utf8", "at", [Val::Bytes(b), Val::Int(n)]) => {
                self.reserve(b.as_slice().len() * 2)?;
                utf8(b)?
                    .chars()
                    .nth(position(*n)?)
                    .map(|c| Val::Int(c as i64))
                    .ok_or("UTF-8 scalar index out of bounds".into())
            }
            ("utf8", "slice", [Val::Bytes(b), Val::Int(start), Val::Int(end)]) => {
                self.reserve(b.as_slice().len() * 3)?;
                let (start, end) = (position(*start)?, position(*end)?);
                if start > end {
                    return Err("UTF-8 scalar slice out of bounds".into());
                }
                let s = utf8(b)?;
                let (mut a, mut z) = (None, None);
                for (n, offset) in s
                    .char_indices()
                    .map(|(i, _)| i)
                    .chain(std::iter::once(s.len()))
                    .enumerate()
                {
                    if n == start {
                        a = Some(offset);
                    }
                    if n == end {
                        z = Some(offset);
                        break;
                    }
                }
                let (Some(a), Some(z)) = (a, z) else {
                    return Err("UTF-8 scalar slice out of bounds".into());
                };
                Ok(Val::Bytes(Bytes::new(&s.as_bytes()[a..z])?))
            }
            ("utf8", "from_codepoint", [Val::Int(n)]) => {
                self.reserve(4)?;
                let c = u32::try_from(*n)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or("invalid Unicode scalar value")?;
                let mut bytes = [0; 4];
                Ok(Val::Bytes(Bytes::new(
                    c.encode_utf8(&mut bytes).as_bytes(),
                )?))
            }
            _ => Err("invalid local text arguments".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn import(alias: &str, name: &str) -> Import {
        let (p, r) = signature(alias, name).unwrap();
        Import {
            alias: alias.into(),
            name: name.into(),
            parameters: p.to_vec(),
            returns: r,
        }
    }
    #[test]
    fn bounded_scans_and_output_reservations() {
        let mut host = TextWork::default();
        let b = Bytes::new(&vec![b'a'; Bytes::MAX_LEN]).unwrap();
        let args = [Val::Bytes(b.clone())];
        for _ in 0..64 {
            assert_eq!(
                host.invoke(&import("utf8", "valid"), &args).unwrap(),
                Val::Bool(true)
            );
        }
        assert!(host
            .invoke(&import("utf8", "valid"), &args)
            .unwrap_err()
            .contains("work byte limit"));
        assert!(host
            .invoke(&import("int", "valid"), &args)
            .unwrap_err()
            .contains("work byte limit"));
        assert!(Bytes::new(&vec![0; Bytes::MAX_LEN + 1]).is_err());
        let mut host = TextWork::default();
        let sliced = host
            .invoke(
                &import("utf8", "slice"),
                &[Val::Bytes(b.clone()), Val::Int(0), Val::Int(65536)],
            )
            .unwrap();
        assert_eq!(sliced, Val::Bytes(b));
        assert_eq!(host.remaining, WORK_BYTES - 3 * Bytes::MAX_LEN);
    }
}
