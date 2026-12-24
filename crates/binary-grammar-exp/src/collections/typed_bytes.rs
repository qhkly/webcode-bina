//! Typed local collections. Bytes are immutable shared payloads, not String,
//! graph cells, or addresses. Budgets count logical retained bytes, not heap.
use crate::compiler::{Bytes, Val};
use std::{
    borrow::Borrow,
    collections::HashMap,
    hash::{Hash, Hasher},
};
type R<T> = Result<T, String>;
const LIVE_BYTES: usize = Bytes::MAX_LEN * 64;
const HASH_WORK: usize = LIVE_BYTES * 4;
pub(super) struct Budget {
    live: usize,
    work: usize,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            live: 0,
            work: HASH_WORK,
        }
    }
}
impl Budget {
    fn replacement(&self, old: usize, new: usize) -> R<usize> {
        let n = self
            .live
            .checked_sub(old)
            .and_then(|x| x.checked_add(new))
            .ok_or("local retained Bytes limit exceeded")?;
        if n > LIVE_BYTES {
            return Err("local retained Bytes limit exceeded".into());
        }
        Ok(n)
    }
    fn hash_work(&mut self, n: usize) -> R<()> {
        self.work = self
            .work
            .checked_sub(n)
            .ok_or("local Bytes hash work limit exceeded")?;
        Ok(())
    }
}
fn index(n: i64) -> R<usize> {
    usize::try_from(n).map_err(|_| "Bytes vector index out of bounds".into())
}
fn growth(available: bool) -> R<()> {
    if available {
        Ok(())
    } else {
        Err("local container element limit exceeded".into())
    }
}
fn length(b: &Bytes) -> usize {
    b.as_slice().len()
}

pub(super) fn vec_invoke(
    v: &mut Vec<Bytes>,
    name: &str,
    args: &[Val],
    available: bool,
    budget: &mut Budget,
) -> R<Val> {
    match (name, args) {
        ("len", []) => Ok(Val::Int(v.len() as i64)),
        ("get", [Val::Int(i)]) => v
            .get(index(*i)?)
            .cloned()
            .map(Val::Bytes)
            .ok_or("Bytes vector index out of bounds".into()),
        ("set", [Val::Int(i), Val::Bytes(b)]) => {
            let slot = v
                .get_mut(index(*i)?)
                .ok_or("Bytes vector index out of bounds")?;
            let next = budget.replacement(length(slot), length(b))?;
            *slot = b.clone();
            budget.live = next;
            Ok(Val::Bool(true))
        }
        ("push", [Val::Bytes(b)]) => {
            growth(available)?;
            let next = budget.replacement(0, length(b))?;
            v.try_reserve(1)
                .map_err(|_| "Bytes vector allocation failed")?;
            v.push(b.clone());
            budget.live = next;
            Ok(Val::Bool(true))
        }
        ("pop", []) => {
            let b = v.last().ok_or("pop from empty Bytes vector")?;
            let next = budget.replacement(length(b), 0)?;
            let b = v.pop().ok_or("pop from empty Bytes vector")?;
            budget.live = next;
            Ok(Val::Bytes(b))
        }
        _ => Err("invalid Bytes vector arguments".into()),
    }
}

#[derive(PartialEq, Eq)]
struct Key(Bytes);
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.as_slice().hash(state);
    }
}
impl Borrow<[u8]> for Key {
    fn borrow(&self) -> &[u8] {
        self.0.as_slice()
    }
}

#[derive(Default)]
pub(super) struct Map {
    keys: HashMap<Key, i64>,
    key_bytes: usize,
}
impl Map {
    pub(super) fn len(&self) -> usize {
        self.keys.len()
    }
    pub(super) fn invoke(
        &mut self,
        name: &str,
        args: &[Val],
        available: bool,
        budget: &mut Budget,
    ) -> R<Val> {
        if name == "len" && args.is_empty() {
            return Ok(Val::Int(self.len() as i64));
        }
        let Some(Val::Bytes(key)) = args.first() else {
            return Err("invalid Bytes map arguments".into());
        };
        let k = key.as_slice();
        let n = k.len();
        // Charge key input for each requested hash. Before known table growth
        // reserve all retained key bytes for rehash as well; no exact CPU or
        // collision-count guarantees beyond existing entry/key/call ceilings.
        match (name, args) {
            ("contains", [Val::Bytes(_)]) => {
                budget.hash_work(n + 1)?;
                Ok(Val::Bool(self.keys.contains_key(k)))
            }
            ("get", [Val::Bytes(_)]) => {
                budget.hash_work(n + 1)?;
                self.keys
                    .get(k)
                    .copied()
                    .map(Val::Int)
                    .ok_or("map key not found".into())
            }
            ("set", [Val::Bytes(_), Val::Int(value)]) => {
                budget.hash_work(n + 1)?;
                if let Some(slot) = self.keys.get_mut(k) {
                    *slot = *value;
                    return Ok(Val::Bool(true));
                }
                growth(available)?;
                let next = budget.replacement(0, n)?;
                budget.hash_work(
                    n + 1
                        + if self.keys.len() == self.keys.capacity() {
                            self.key_bytes + self.keys.len()
                        } else {
                            0
                        },
                )?;
                self.keys
                    .try_reserve(1)
                    .map_err(|_| "Bytes map allocation failed")?;
                self.keys.insert(Key(key.clone()), *value);
                self.key_bytes += n;
                budget.live = next;
                Ok(Val::Bool(true))
            }
            ("remove", [Val::Bytes(_)]) => {
                budget.hash_work(n + 1)?;
                if self.keys.remove(k).is_some() {
                    self.key_bytes -= n;
                    budget.live -= n;
                    Ok(Val::Bool(true))
                } else {
                    Ok(Val::Bool(false))
                }
            }
            _ => Err("invalid Bytes map arguments".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_logical_budget_content_keys_and_failure_atomicity() {
        let mut b = Budget::default();
        let mut v = Vec::new();
        let mut m = Map::default();
        let max = Bytes::new(&vec![b'a'; Bytes::MAX_LEN]).unwrap();
        let other = Bytes::new(&vec![b'a'; Bytes::MAX_LEN]).unwrap();
        let one = Bytes::new(b"x").unwrap();
        let empty = Bytes::new(b"").unwrap();
        // Same Arc cloned 63 times still charges every logical slot.
        for _ in 0..63 {
            vec_invoke(&mut v, "push", &[Val::Bytes(max.clone())], true, &mut b).unwrap();
        }
        m.invoke("set", &[Val::Bytes(max.clone()), Val::Int(1)], true, &mut b)
            .unwrap();
        assert_eq!(b.live, LIVE_BYTES);
        m.invoke(
            "set",
            &[Val::Bytes(other.clone()), Val::Int(9)],
            false,
            &mut b,
        )
        .unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(b.live, LIVE_BYTES);
        assert!(m
            .invoke("set", &[Val::Bytes(one.clone()), Val::Int(2)], true, &mut b)
            .unwrap_err()
            .contains("retained"));
        assert!(
            vec_invoke(&mut v, "push", &[Val::Bytes(one.clone())], true, &mut b)
                .unwrap_err()
                .contains("retained")
        );
        assert_eq!(
            m.invoke("get", &[Val::Bytes(other.clone())], true, &mut b)
                .unwrap(),
            Val::Int(9)
        );
        assert_eq!(v.len(), 63);
        assert_eq!(m.len(), 1);
        vec_invoke(
            &mut v,
            "set",
            &[Val::Int(0), Val::Bytes(empty.clone())],
            false,
            &mut b,
        )
        .unwrap();
        m.invoke("set", &[Val::Bytes(one.clone()), Val::Int(3)], true, &mut b)
            .unwrap();
        assert!(vec_invoke(
            &mut v,
            "set",
            &[Val::Int(0), Val::Bytes(max.clone())],
            false,
            &mut b
        )
        .is_err());
        assert_eq!(v[0], empty);
        m.invoke("remove", &[Val::Bytes(other)], true, &mut b)
            .unwrap();
        vec_invoke(
            &mut v,
            "set",
            &[Val::Int(0), Val::Bytes(max.clone())],
            false,
            &mut b,
        )
        .unwrap();
        vec_invoke(&mut v, "pop", &[], false, &mut b).unwrap();
        assert_eq!(b.live, 62 * Bytes::MAX_LEN + 1);
        assert!(vec_invoke(&mut v, "push", &[Val::Bytes(empty)], false, &mut b).is_err());
        assert_eq!(b.live, 62 * Bytes::MAX_LEN + 1);
        // Exhausted work rejects even duplicate updates without altering values.
        b.work = 0;
        assert!(m
            .invoke(
                "set",
                &[Val::Bytes(one.clone()), Val::Int(100)],
                true,
                &mut b
            )
            .unwrap_err()
            .contains("hash work"));
        assert_eq!(m.keys.get(one.as_slice()), Some(&3));
    }
}
