use binary_grammar_exp::compiler::{
    check_source, compile_package, load_compiled_package, Bytes, Program, Val,
};

const SOURCE: &str = include_str!("../../../examples/bootstrap/utf8.bina");

fn reference(bytes: &[u8], offset: i64) -> (i64, i64) {
    let Ok(offset) = usize::try_from(offset) else {
        return (-1, -1);
    };
    let Some(tail) = bytes.get(offset..) else {
        return (-1, -1);
    };
    if tail.is_empty() {
        return (-2, 0);
    }
    let valid = match std::str::from_utf8(tail) {
        Ok(s) => s,
        Err(e) => std::str::from_utf8(&tail[..e.valid_up_to()]).unwrap(),
    };
    valid
        .chars()
        .next()
        .map(|c| (c as i64, c.len_utf8() as i64))
        .unwrap_or((-1, -1))
}

fn verify(p: &Program, bytes: &[u8], offset: i64) {
    let args = [Val::Bytes(Bytes::new(bytes).unwrap()), Val::Int(offset)];
    let (scalar, width) = reference(bytes, offset);
    assert_eq!(
        p.call_export("scalar", &args).unwrap(),
        Val::Int(scalar),
        "{bytes:x?} offset={offset}"
    );
    assert_eq!(
        p.call_export("width", &args).unwrap(),
        Val::Int(width),
        "{bytes:x?} offset={offset}"
    );
}

#[test]
fn bina_utf8_decoder_matches_reference_and_reloaded_ir() {
    let source = check_source(SOURCE).unwrap();
    let restored = load_compiled_package(&compile_package(&source).unwrap()).unwrap();
    for p in [&source, &restored] {
        assert_eq!(p.run().unwrap(), Val::Int(20013));
        for a in 0..=255u8 {
            verify(p, &[a], 0);
            for b in 0..=255u8 {
                verify(p, &[a, b], 0);
            }
        }
        for scalar in [
            0, 0x7f, 0x80, 0x7ff, 0x800, 0xd7ff, 0xe000, 0xffff, 0x10000, 0x10ffff,
        ] {
            let mut storage = [0; 4];
            let encoded = char::from_u32(scalar)
                .unwrap()
                .encode_utf8(&mut storage)
                .as_bytes();
            for end in 0..=encoded.len() {
                verify(p, &encoded[..end], 0);
            }
        }
        for bytes in [
            &[0xe0, 0x80, 0x80][..],
            &[0xed, 0xa0, 0x80],
            &[0xf0, 0x80, 0x80, 0x80],
            &[0xf4, 0x90, 0x80, 0x80],
            &[0xf5, 0x80, 0x80, 0x80],
            &[0xe4, 0x41, 0xad],
            &[0xe4, 0xb8, 0xff],
            &[0xf0, 0x90, 0x41, 0x80],
            "a中文😀\u{3000}".as_bytes(),
            &[0x41, 0xff],
            &[0, 255],
        ] {
            for offset in -1..=bytes.len() as i64 + 1 {
                verify(p, bytes, offset);
            }
        }
        verify(p, b"", i64::MIN);
        verify(p, b"", i64::MAX);
    }
}
