//! Bounded native runner image. Instructions are trusted code, not verified.
const MAGIC: &[u8; 8] = b"BNIMG001";
pub const MAX_IMAGE: usize = 64 * 1024 * 1024;
const MAX_UNIT: usize = 512 * 1024;
const MAX_ENTRIES: usize = 4096;

#[derive(Debug)]
pub struct Entry {
    pub arity: u8,
    pub types: [u8; 8],
    pub result: u8,
    pub code: Vec<u8>,
}
impl Entry {
    fn validate(&self) -> Result<(), String> {
        if self.arity > 8
            || self.result > 2
            || self.types.iter().any(|&t| t > 2)
            || self.types[self.arity as usize..].iter().any(|&t| t != 0)
            || self.code.is_empty()
            || self.code.len() > MAX_UNIT
            || self.code.len() % 4 != 0
        {
            return Err("invalid native image entry".into());
        }
        Ok(())
    }
}

pub fn encode(entries: &[Entry]) -> Result<Vec<u8>, String> {
    if entries.is_empty() || entries.len() > MAX_ENTRIES {
        return Err("invalid native image entry count".into());
    }
    let mut bytes = Vec::from(MAGIC.as_slice());
    bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for entry in entries {
        entry.validate()?;
        if bytes.len() + 14 + entry.code.len() > MAX_IMAGE {
            return Err("native image exceeds limit".into());
        }
        bytes.push(entry.arity);
        bytes.extend_from_slice(&entry.types);
        bytes.push(entry.result);
        bytes.extend_from_slice(&(entry.code.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&entry.code);
    }
    Ok(bytes)
}

pub fn decode(mut bytes: &[u8]) -> Result<Vec<Entry>, String> {
    fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
        if bytes.len() < n {
            return Err("truncated native image".into());
        }
        let (head, tail) = bytes.split_at(n);
        *bytes = tail;
        Ok(head)
    }
    fn word(bytes: &mut &[u8]) -> Result<usize, String> {
        Ok(u32::from_le_bytes(take(bytes, 4)?.try_into().unwrap()) as usize)
    }
    if bytes.len() > MAX_IMAGE || take(&mut bytes, 8)? != MAGIC {
        return Err("invalid native image".into());
    }
    let count = word(&mut bytes)?;
    if count == 0 || count > MAX_ENTRIES {
        return Err("invalid native image entry count".into());
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let arity = take(&mut bytes, 1)?[0];
        let types = take(&mut bytes, 8)?.try_into().unwrap();
        let result = take(&mut bytes, 1)?[0];
        let len = word(&mut bytes)?;
        if len == 0 || len > MAX_UNIT || len % 4 != 0 {
            return Err("invalid native image code size".into());
        }
        let entry = Entry {
            arity,
            types,
            result,
            code: take(&mut bytes, len)?.to_vec(),
        };
        entry.validate()?;
        entries.push(entry);
    }
    if !bytes.is_empty() {
        return Err("trailing native image bytes".into());
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_image_roundtrip() {
        let entry = Entry {
            arity: 1,
            types: [2, 0, 0, 0, 0, 0, 0, 0],
            result: 2,
            code: vec![1, 2, 3, 4],
        };
        let bytes = encode(&[entry]).unwrap();
        assert_eq!(decode(&bytes).unwrap()[0].code, [1, 2, 3, 4]);
        for i in 0..bytes.len() {
            assert!(decode(&bytes[..i]).is_err());
        }
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode(&trailing).is_err());
    }
}
