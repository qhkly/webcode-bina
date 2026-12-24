use binary_grammar_exp::compiler::{
    check_source, compile_package, load_compiled_package, Program, Val,
};

const SOURCE: &str = include_str!("../../../examples/bootstrap/lexer_chars.bina");

fn call(program: &Program, name: &str, args: &[i64]) -> bool {
    let args: Vec<_> = args.iter().copied().map(Val::Int).collect();
    match program.call_export(name, &args).unwrap() {
        Val::Bool(value) => value,
        other => panic!("unexpected result: {other:?}"),
    }
}

#[test]
fn bina_lexer_character_rules_match_stage_zero() {
    let program = check_source(SOURCE).unwrap();
    let package = compile_package(&program).unwrap();
    let restored = load_compiled_package(&package).unwrap();
    for program in [&program, &restored] {
        assert_eq!(program.run().unwrap(), Val::Bool(true));
        for n in (0..=255)
            .chain(0x1600..=0x1700)
            .chain(0x1ff0..=0x2070)
            .chain(0x2ff0..=0x3010)
        {
            let c = char::from_u32(n).unwrap();
            assert_eq!(
                call(program, "word", &[n as i64]),
                c.is_ascii_alphanumeric() || c == '_',
                "{n}"
            );
            assert_eq!(
                call(program, "whitespace", &[n as i64]),
                c.is_whitespace(),
                "{n}"
            );
            assert_eq!(
                call(program, "single", &[n as i64]),
                "(){}+-*:=;,<>.".contains(c),
                "{n}"
            );
        }
        for a in 0u8..=127 {
            for b in 0u8..=127 {
                let (x, y) = (a as char, b as char);
                let expected = (matches!(x, '=' | '!' | '<' | '>') && y == '=')
                    || (x == '-' && y == '>')
                    || (matches!(x, '&' | '|') && x == y);
                assert_eq!(
                    call(program, "pair", &[a.into(), b.into()]),
                    expected,
                    "{a}, {b}"
                );
            }
        }
    }
}

#[test]
fn complete_graphs_and_diagnostics_match_with_bina_predicates() {
    use binary_grammar_exp::compiler::{source_to_graph, source_to_graph_with_bina_lexer};
    let lexer =
        load_compiled_package(&compile_package(&check_source(SOURCE).unwrap()).unwrap()).unwrap();
    for source in [
        SOURCE,
        include_str!("../../../examples/binary-programming/hello.bina"),
        include_str!("../../../examples/binary-programming/condition.bina"),
        include_str!("../../../examples/binary-programming/functions.bina"),
        include_str!("../../../examples/binary-programming/recursion.bina"),
        include_str!("../../../examples/binary-programming/variables.bina"),
        "fn main() -> Bool { 1 <= 2 && 3 != 4 || false }",
        "fn main() -> Int { 42 } extra",
        "fn main() -> Int { @ }",
        "fn main() -> Int { @ }",
        "fn main() -> Int { 42",
        "fn main() -> Int { 未 }",
        "fn main() -> Int {\u{3000}42 }",
        "",
    ] {
        assert_eq!(
            source_to_graph_with_bina_lexer(source, &lexer),
            source_to_graph(source),
            "{source}"
        );
    }
    // Ordinary prefix ! is new; the historical bootstrap lexer is unchanged.
    let unary = "fn main() -> Bool { !true }";
    assert!(source_to_graph(unary).is_ok());
    assert!(source_to_graph_with_bina_lexer(unary, &lexer).unwrap_err().contains("invalid character !"));
    let malformed = "fn main() -> Bool { ! }";
    assert!(source_to_graph(malformed).unwrap_err().contains("expected operand after !"));
    assert!(source_to_graph_with_bina_lexer(malformed, &lexer).unwrap_err().contains("invalid character !"));
    let over_budget = "+ ".repeat(4097);
    assert_eq!(
        source_to_graph_with_bina_lexer(&over_budget, &lexer),
        source_to_graph(&over_budget)
    );
}
