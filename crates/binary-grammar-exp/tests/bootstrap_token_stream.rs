use binary_grammar_exp::compiler::{
    check_source, compile_package, load_compiled_package, source_tokens_with_bina_lexer, Bytes,
    Program, Val,
};

fn scanner() -> Program {
    let rules = include_str!("../../../examples/bootstrap/lexer_chars.bina");
    let utf8 = include_str!("../../../examples/bootstrap/utf8.bina");
    let tokens = lexer_tokens_fixture::unlinked_tokens();
    let rules = rules.rsplit_once("\nfn main(").unwrap().0;
    let utf8 = utf8.rsplit_once("\nfn main(").unwrap().0;
    check_source(&format!("{rules}\n{utf8}\n{tokens}")).unwrap()
}

fn reference(source: &str) -> Result<Vec<String>, String> {
    if source.len() > 65536 {
        return Err("source too large".into());
    }
    let mut tokens = Vec::new();
    let mut it = source.chars().peekable();
    while let Some(c) = it.next() {
        if c.is_whitespace() {
            continue;
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            let mut word = String::from(c);
            while it
                .peek()
                .is_some_and(|x| x.is_ascii_alphanumeric() || *x == '_')
            {
                word.push(it.next().unwrap());
            }
            tokens.push(word);
        } else if (matches!(c, '=' | '!' | '<' | '>') && it.peek() == Some(&'='))
            || (c == '-' && it.peek() == Some(&'>'))
            || (matches!(c, '&' | '|') && it.peek() == Some(&c))
        {
            tokens.push(format!("{c}{}", it.next().unwrap()));
        } else if "(){}+-*:=;,<>.".contains(c) {
            tokens.push(c.to_string());
        } else {
            return Err(format!("invalid character {c}"));
        }
        if tokens.len() > 4096 {
            return Err("token budget exceeded".into());
        }
    }
    Ok(tokens)
}

#[test]
fn bina_scanner_matches_complete_reference_token_streams() {
    let original = scanner();
    let restored = load_compiled_package(&compile_package(&original).unwrap()).unwrap();
    for p in [&original, &restored] {
        assert_eq!(p.run().unwrap(), Val::Int(14));
        for source in [
            "",
            " ",
            "fn main() -> Int { 42 }",
            "let a_1: Int = 12345;",
            "fn main() -> Bool { 1 <= 2 && 3 != 4 || false }",
            "bytes(0x00ff) byte_at(data, 0)",
            "a\u{3000}b\u{85}c",
            "abcdefghijklmnopqrstuvwxyz0123456789_ABCDEFGHIJKLMNOPQRSTUVWXYZ",
            "@",
            "!",
            "foo未",
            "a😀",
            "a&b",
            "a||b",
            "a\0b",
            include_str!("../../../examples/bootstrap/lexer_chars.bina"),
            include_str!("../../../examples/bootstrap/utf8.bina"),
            lexer_tokens_fixture::unlinked_tokens(),
            include_str!("../../../examples/tools/shipping-quote/seed.bina"),
        ] {
            assert_eq!(
                source_tokens_with_bina_lexer(source, p),
                reference(source),
                "{source}"
            );
        }
        for length in [15, 16, 17, 31, 32, 33, 65536, 65537] {
            let source = "a".repeat(length);
            assert_eq!(
                source_tokens_with_bina_lexer(&source, p),
                reference(&source)
            );
        }
        let limit = "+ ".repeat(4096);
        assert_eq!(source_tokens_with_bina_lexer(&limit, p), reference(&limit));
        let over = "+ ".repeat(4097);
        assert_eq!(source_tokens_with_bina_lexer(&over, p), reference(&over));
        for (data, offset, continued, expected) in [
            (&[0xff][..], 0, false, -2),
            (&[0xe4, 0xb8][..], 0, false, -2),
            (&[b'a'][..], -1, false, -2),
            (&[b'a'][..], 2, false, -2),
            (&[b'a'][..], 1, false, 0),
            (&[b'a'][..], 1, true, -2),
        ] {
            assert_eq!(
                p.call_export(
                    "scan",
                    &[
                        Val::Bytes(Bytes::new(data).unwrap()),
                        Val::Int(offset),
                        Val::Bool(continued)
                    ]
                )
                .unwrap(),
                Val::Int(expected)
            );
        }
    }
}
#[test]
fn malformed_scanner_transitions_fail_closed() {
    for body in ["0", "1", "4000002", "6", "7"] {
        let p=check_source(&format!("pub fn scan(data: Bytes, offset: Int, continued: Bool) -> Int {{ {body} }} fn main() -> Int {{ 0 }}")).unwrap();
        assert!(source_tokens_with_bina_lexer("中", &p).is_err());
    }
}

#[test]
fn bina_scanner_compiles_real_graphs_and_reproduces_its_own_artifact() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_scanner, source_to_graph, source_to_graph_with_bina_scanner,
    };
    let rules = include_str!("../../../examples/bootstrap/lexer_chars.bina")
        .rsplit_once("\nfn main(")
        .unwrap()
        .0;
    let utf8 = include_str!("../../../examples/bootstrap/utf8.bina")
        .rsplit_once("\nfn main(")
        .unwrap()
        .0;
    let tokens = lexer_tokens_fixture::unlinked_tokens();
    let combined = format!("{rules}\n{utf8}\n{tokens}");
    let stage0 = scanner();
    let a = compile_package(&stage0).unwrap();
    let loaded = load_compiled_package(&a).unwrap();
    let rebuilt = check_source_with_bina_scanner(&combined, &loaded).unwrap();
    let b = compile_package(&rebuilt).unwrap();
    assert_eq!(a, b);
    let reloaded = load_compiled_package(&b).unwrap();
    assert_eq!(
        b,
        compile_package(&check_source_with_bina_scanner(&combined, &reloaded).unwrap()).unwrap()
    );
    for source in [
        combined.as_str(),
        include_str!("../../../examples/binary-programming/hello.bina"),
        include_str!("../../../examples/binary-programming/condition.bina"),
        include_str!("../../../examples/binary-programming/functions.bina"),
        include_str!("../../../examples/binary-programming/recursion.bina"),
        include_str!("../../../examples/binary-programming/variables.bina"),
        include_str!("../../../examples/tools/shipping-quote/seed.bina"),
        "fn main() -> Int { byte_at(bytes(0x00ff), 1) }",
        "fn main() -> Int { 42 } extra",
        "fn main() -> Int { true }",
        "fn main() -> Int { @ }",
        "fn main() -> Int { 未 }",
        "fn main() -> Int { 42",
        "fn main() -> Int {\u{3000}42 }",
        "",
    ] {
        assert_eq!(
            source_to_graph(source),
            source_to_graph_with_bina_scanner(source, &reloaded),
            "{source}"
        );
        match (
            check_source(source),
            check_source_with_bina_scanner(source, &reloaded),
        ) {
            (Ok(a), Ok(b)) => {
                assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap());
                assert_eq!(a.run(), b.run());
            }
            (Err(a), Err(b)) => assert_eq!(a, b),
            _ => panic!("compiler paths disagree: {source}"),
        }
    }
}

#[path = "support/lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;
