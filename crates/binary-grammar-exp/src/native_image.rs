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
            || self.result > 3
            || self.types.iter().any(|&t| t > 3)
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

pub fn decode(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    decode_with_metadata(bytes, |kind, header| match kind {
        MetadataKind::Image if &header[..8] == MAGIC => {
            Ok(u32::from_le_bytes(header[8..12].try_into().unwrap()) as i64)
        }
        MetadataKind::Image => Err("invalid native image".into()),
        MetadataKind::Entry => Ok(u32::from_le_bytes(header[10..14].try_into().unwrap()) as i64),
    })
}

#[derive(Clone, Copy)]
pub enum MetadataKind {
    Image,
    Entry,
}

/// A trusted metadata policy determines the entry count and code lengths.
/// Physical slice bounds and safe ABI limits remain enforced by the loader.
pub fn decode_with_metadata(
    mut bytes: &[u8],
    mut metadata: impl FnMut(MetadataKind, &[u8]) -> Result<i64, String>,
) -> Result<Vec<Entry>, String> {
    fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
        if bytes.len() < n {
            return Err("truncated native image".into());
        }
        let (head, tail) = bytes.split_at(n);
        *bytes = tail;
        Ok(head)
    }
    if bytes.len() > MAX_IMAGE {
        return Err("invalid native image".into());
    }
    let header = take(&mut bytes, 12)?;
    let count = metadata(MetadataKind::Image, header)?;
    if count <= 0 || count > MAX_ENTRIES as i64 {
        return Err("invalid native image entry count".into());
    }
    let mut entries = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let header = take(&mut bytes, 14)?;
        let len = metadata(MetadataKind::Entry, header)?;
        if len <= 0 || len > MAX_UNIT as i64 || len % 4 != 0 {
            return Err("invalid native image code size".into());
        }
        let entry = Entry {
            arity: header[0],
            types: header[1..9].try_into().unwrap(),
            result: header[9],
            code: take(&mut bytes, len as usize)?.to_vec(),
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
    fn metadata_policy_cannot_exceed_loader_bounds() {
        let bytes = encode(&[Entry {
            arity: 0,
            types: [0; 8],
            result: 0,
            code: vec![0; 4],
        }])
        .unwrap();
        for count in [-1, 0, 4097, i64::MAX] {
            assert!(decode_with_metadata(&bytes, |_, _| Ok(count)).is_err());
        }
        for size in [-1, 0, 1, 8, 524289, i64::MAX] {
            assert!(decode_with_metadata(&bytes, |kind, _| Ok(match kind {
                MetadataKind::Image => 1,
                MetadataKind::Entry => size,
            }))
            .is_err());
        }
    }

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
