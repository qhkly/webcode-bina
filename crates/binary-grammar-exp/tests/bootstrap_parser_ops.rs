use binary_grammar_exp::compiler::{check_source, compile_package, load_compiled_package, Bytes, Val};

#[test]
fn precedence_matches_stage_zero_table() {
    let p = check_source(include_str!("../../../examples/bootstrap/parser_ops.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&p).unwrap()).unwrap();
    for program in [&p, &restored] {
        let check = |s: &[u8]| {
            let expected = match s {
                b"||" => 1, b"&&" => 2, b"==" | b"!=" => 3,
                b"<" | b"<=" | b">" | b">=" => 4,
                b"+" | b"-" => 5, b"*" => 6, _ => 0,
            };
            assert_eq!(program.call_export("precedence", &[Val::Bytes(Bytes::new(s).unwrap())]).unwrap(), Val::Int(expected), "{s:?}");
        };
        check(b"");
        check(b"===");
        check(b"\xff");
        for a in 0..=127 {
            check(&[a]);
            for b in 0..=127 { check(&[a,b]); }
        }
    }
}
