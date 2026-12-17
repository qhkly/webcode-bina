use binary_grammar_exp::compiler::{check_source, Bytes, Val};
use sha2::{Digest, Sha256};

#[test]
fn compression_matches_sha256() {
    let program = check_source(include_str!("../../../examples/bootstrap/sha256.bina")).unwrap();
    let initial: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    for len in [0usize, 3, 55, 56, 64, 129, 4096] {
        let data: Vec<u8> = (0..len).map(|i| (i * 137) as u8).collect();
        let mut padded = data.clone();
        padded.push(128);
        while padded.len() % 64 != 56 {
            padded.push(0);
        }
        padded.extend_from_slice(&((len as u64) * 8).to_be_bytes());
        let mut state: Vec<u8> = initial.iter().flat_map(|x| x.to_be_bytes()).collect();
        for block in padded.chunks_exact(64) {
            let bytes = |data: &[u8]| Val::Bytes(Bytes::new(data).unwrap());
            let call = |name: &str, args: &[Val]| match program.call_export(name, args).unwrap() {
                Val::Bytes(b) => b.as_slice().to_vec(),
                _ => panic!("expected bytes"),
            };
            let mut schedule = block.to_vec();
            for _ in 0..6 {
                schedule = call("schedule_chunk", &[bytes(&schedule)]);
            }
            let mut work = state.clone();
            for start in (0..64).step_by(8) {
                work = call(
                    "rounds_chunk",
                    &[bytes(&work), bytes(&schedule), Val::Int(start)],
                );
            }
            state = call("finish", &[bytes(&state), bytes(&work)]);
        }
        assert_eq!(state.as_slice(), &Sha256::digest(&data)[..], "length {len}");
    }
}

#[test]
fn rejects_invalid_chunk_boundaries() {
    let program = check_source(include_str!("../../../examples/bootstrap/sha256.bina")).unwrap();
    let bytes = |len| Val::Bytes(Bytes::new(&vec![0; len]).unwrap());
    let empty = bytes(0);
    for len in [0, 63, 65, 256] {
        assert_eq!(
            program
                .call_export("schedule_chunk", &[bytes(len)])
                .unwrap(),
            empty
        );
    }
    for start in [-1, 1, 63, 64] {
        assert_eq!(
            program
                .call_export("rounds_chunk", &[bytes(32), bytes(256), Val::Int(start)])
                .unwrap(),
            empty
        );
    }
    assert_eq!(
        program
            .call_export("finish", &[bytes(31), bytes(32)])
            .unwrap(),
        empty
    );
}
