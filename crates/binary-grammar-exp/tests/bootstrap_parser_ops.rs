use binary_grammar_exp::compiler::{
    check_source, compile_package, load_compiled_package, Bytes, Val,
};

#[test]
fn precedence_matches_stage_zero_table() {
    let p = check_source(include_str!("../../../examples/bootstrap/parser_ops.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&p).unwrap()).unwrap();
    for program in [&p, &restored] {
        let check = |s: &[u8]| {
            let expected = match s {
                b"||" => 1,
                b"&&" => 2,
                b"==" | b"!=" => 3,
                b"<" | b"<=" | b">" | b">=" => 4,
                b"+" | b"-" => 5,
                b"*" => 6,
                _ => 0,
            };
            assert_eq!(
                program
                    .call_export("precedence", &[Val::Bytes(Bytes::new(s).unwrap())])
                    .unwrap(),
                Val::Int(expected),
                "{s:?}"
            );
        };
        check(b"");
        check(b"===");
        check(b"\xff");
        for a in 0..=127 {
            check(&[a]);
            for b in 0..=127 {
                check(&[a, b]);
            }
        }
    }
}

#[test]
fn bina_frontend_reproduces_three_generations() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_frontend, source_to_graph, source_to_graph_with_bina_frontend,
    };
    let rules = include_str!("../../../examples/bootstrap/lexer_chars.bina")
        .rsplit_once("\nfn main(")
        .unwrap()
        .0;
    let utf8 = include_str!("../../../examples/bootstrap/utf8.bina")
        .rsplit_once("\nfn main(")
        .unwrap()
        .0;
    let tokens = lexer_tokens_fixture::unlinked_tokens()
        .rsplit_once("\nfn main(")
        .unwrap()
        .0;
    let ops = include_str!("../../../examples/bootstrap/parser_ops.bina");
    let source = format!("{rules}\n{utf8}\n{tokens}\n{ops}");
    let first = compile_package(&check_source(&source).unwrap()).unwrap();
    let mut program = load_compiled_package(&first).unwrap();
    for _ in 0..2 {
        let rebuilt = check_source_with_bina_frontend(&source, &program, &program).unwrap();
        let bytes = compile_package(&rebuilt).unwrap();
        assert_eq!(bytes, first);
        program = load_compiled_package(&bytes).unwrap();
    }
    for text in [
        source.as_str(),
        include_str!("../../../examples/tools/shipping-quote/seed.bina"),
        include_str!("../../../examples/binary-programming/recursion.bina"),
        "fn main() -> Int { 10 - 3 - 2 + 2 * 3 }",
        "fn main() -> Bool { 2 + 3 * 4 == 14 && 3 >= 3 || false }",
        "fn main() -> Bool { 3 != 2 && 1 < 2 && 3 > 2 && 1 <= 1 }",
        "fn main() -> Int { (2 + 3) * 4 }",
        "fn main() -> Int { byte_at(bytes(0x00ff), 1) }",
        "fn main() -> Int { 1 + }",
        "fn main() -> Int { true + 2 }",
        "fn main() -> Int { 1 @ 2 }",
        "fn main() -> Int { 1 2 }",
    ] {
        assert_eq!(
            source_to_graph(text),
            source_to_graph_with_bina_frontend(text, &program, &program)
        );
        match (
            check_source(text),
            check_source_with_bina_frontend(text, &program, &program),
        ) {
            (Ok(a), Ok(b)) => {
                assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap());
                assert_eq!(a.run(), b.run());
            }
            (Err(a), Err(b)) => assert_eq!(a, b),
            _ => panic!("frontends disagree: {text}"),
        }
    }
    let altered=check_source("pub fn operator_rule(token: Bytes) -> Int { if byte_len(token) == 1 { if byte_at(token, 0) == 43 { 105 } else { if byte_at(token, 0) == 42 { 91 } else { 0 } } } else { 0 } } fn main() -> Int { 0 }").unwrap();
    let text = "fn main() -> Int { 2 + 3 * 4 }";
    assert_eq!(check_source(text).unwrap().run().unwrap(), Val::Int(14));
    assert_eq!(
        check_source_with_bina_frontend(text, &program, &altered)
            .unwrap()
            .run()
            .unwrap(),
        Val::Int(20)
    );
    let invalid =
        check_source("pub fn operator_rule(token: Bytes) -> Int { 108 } fn main() -> Int { 0 }")
            .unwrap();
    assert!(check_source_with_bina_frontend(text, &program, &invalid).is_err());
    let wrong =
        check_source("pub fn operator_rule(token: Bytes) -> Bool { false } fn main() -> Int { 0 }")
            .unwrap();
    assert!(check_source_with_bina_frontend(text, &program, &wrong).is_err());
}

#[path = "support/lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;
