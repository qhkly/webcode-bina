use binary_grammar_exp::compiler::{
    check_source, compile_package, load_compiled_package, source_to_graph, Bytes, Program, Val,
};

const SOURCE: &str = include_str!("../../../examples/bootstrap/parser_arithmetic.bina");

fn parse(program: &Program, tokens: &[u8]) -> Vec<u8> {
    match program
        .call_export(
            "parse_arithmetic",
            &[Val::Bytes(Bytes::new(tokens).unwrap())],
        )
        .unwrap()
    {
        Val::Bytes(bytes) => bytes.as_slice().to_vec(),
        other => panic!("unexpected parser result {other:?}"),
    }
}

// Host adapter for this intentionally small token grammar. The Bina
// production, not this adapter, chooses precedence and associativity.
fn encode(tokens: &[&str]) -> Vec<u8> {
    tokens
        .iter()
        .map(|token| {
            if token.bytes().all(|b| b.is_ascii_digit()) && token.parse::<i64>().is_ok() {
                b'L'
            } else if matches!(*token, "+" | "-" | "*" | "(" | ")") {
                token.as_bytes()[0]
            } else {
                b'?'
            }
        })
        .collect()
}

fn rebuild(tokens: &[&str], postfix: &[u8]) -> String {
    let mut stack = Vec::new();
    for &index in postfix {
        let token = tokens[usize::from(index)];
        if matches!(token, "+" | "-" | "*") {
            let right = stack.pop().unwrap();
            let left = stack.pop().unwrap();
            stack.push(format!("({left} {token} {right})"));
        } else {
            assert!(token.parse::<i64>().is_ok());
            stack.push(token.to_string());
        }
    }
    assert_eq!(stack.len(), 1);
    stack.pop().unwrap()
}

fn source(expr: &str) -> String {
    format!("fn main() -> Int {{ {expr} }}")
}

#[test]
fn bina_arithmetic_production_matches_canonical_graph_and_execution() {
    let program = check_source(SOURCE).unwrap();
    let package = compile_package(&program).unwrap();
    let restored = load_compiled_package(&package).unwrap();
    for program in [&program, &restored] {
        assert_eq!(parse(program, b"L+L*L"), [0, 2, 4, 3, 1]);
        assert_eq!(parse(program, b"L-L-L"), [0, 2, 1, 4, 3]);
        assert_eq!(parse(program, b"(L+L)*L"), [1, 3, 2, 6, 5]);
        let mut cases = vec![
            "42".to_owned(),
            "( 2 + 3 ) * 4".to_owned(),
            "10 - 3 - 2".to_owned(),
            "2 + 3 * 4".to_owned(),
            "1 + 2 * ( 3 - 4 ) + 5".to_owned(),
            "( ( ( 1 + 2 ) ) ) * 3".to_owned(),
            "1 + 2 + 3 + 4 + 5 + 6 + 7 + 8".to_owned(),
            "9223372036854775807 + 1".to_owned(),
        ];
        for a in ["+", "-", "*"] {
            for b in ["+", "-", "*"] {
                cases.push(format!("2 {a} 3 {b} 4"));
                cases.push(format!("( 2 {a} 3 ) {b} 4"));
                cases.push(format!("2 {a} ( 3 {b} 4 )"));
            }
        }
        for expression in cases {
            let tokens: Vec<_> = expression.split_whitespace().collect();
            let ast = parse(program, &encode(&tokens));
            assert!(!ast.is_empty(), "{expression}");
            let original = source(&expression);
            let rewritten = source(&rebuild(&tokens, &ast));
            assert_eq!(
                source_to_graph(&original),
                source_to_graph(&rewritten),
                "{expression}"
            );
            assert_eq!(
                check_source(&original).unwrap().run(),
                check_source(&rewritten).unwrap().run(),
                "{expression}"
            );
        }
        for invalid in [
            b"".as_slice(),
            b"L+",
            b"*L",
            b"L L",
            b"LL",
            b"(L",
            b"L)",
            b"()",
            b"(L)(L)",
            b"L++L",
            b"L/L",
            b"L+()",
            b"((((((((L))))))))",
            b"L+L+L+L+L+L+L+L+L",
        ] {
            assert!(parse(program, invalid).is_empty(), "{invalid:?}");
        }
    }
}

#[test]
fn bina_postfix_drives_real_graph_emission() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_arithmetic, source_to_graph_with_bina_arithmetic,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let program = check_source(SOURCE).unwrap();
    let package = compile_package(&program).unwrap();
    let restored = load_compiled_package(&package).unwrap();
    let mut cases = vec![
        source("42"), source("2+3*4"), source("10-3-2"),
        source("(2+3)*4"), source("1+2+3+4+5+6+7+8"),
        source("1+2+3+4+5+6+7+8+9"),
        source("9223372036854775807+1"), source("1+-2"),
        source("1+"), source("1 2"), source("()"), source("(1+2"),
        source("true+2"), source("1@2"),
        "fn main() -> Int { let x: Int = 1+2*3; x+4 }".into(),
        "fn main() -> Int { if 1+2==3 { 4*5 } else { 6-1 } }".into(),
        "fn f(x: Int) -> Int { x } fn main() -> Int { f(2+3*4) }".into(),
        "fn main() -> Bool { (1+2)*3==9 && true }".into(),
    ];
    for a in ["+", "-", "*"] {
        for b in ["+", "-", "*"] {
            cases.push(source(&format!("2{a}3{b}4")));
            cases.push(source(&format!("(2{a}3){b}4")));
            cases.push(source(&format!("2{a}(3{b}4)")));
        }
    }
    for parser in [&program, &restored] {
        for expr in ["7/2", "7%2", "7^2", "7&2", "7|2", "7<<2", "7>>2", "~7"] {
            let text = source(expr);
            assert!(check_source(&text).is_ok());
            assert!(source_to_graph_with_bina_arithmetic(&text, &scanner, parser).is_err());
        }
        for text in &cases {
            assert_eq!(source_to_graph(text), source_to_graph_with_bina_arithmetic(text, &scanner, parser), "{text}");
            match (check_source(text), check_source_with_bina_arithmetic(text, &scanner, parser)) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
                    assert_eq!(a.run(), b.run(), "{text}");
                }
                (Err(a), Err(b)) => assert_eq!(a, b, "{text}"),
                _ => panic!("compiler disagreement: {text}"),
            }
        }
    }
    // The alternative production returns a different structurally valid
    // postfix for 2+3*4. If the host re-parsed the original, it would be 14.
    let alternative = check_source("pub fn parse_arithmetic(t: Bytes) -> Bytes { bytes(0x0002010403) } fn main() -> Int { 0 }").unwrap();
    assert_eq!(check_source_with_bina_arithmetic(&source("2+3*4"), &scanner, &alternative).unwrap().run().unwrap(), Val::Int(20));
    for bad in ["0x0002010404", "0x0002010409", "0x00", "0x0100020403"] {
        let malformed = check_source(&format!("pub fn parse_arithmetic(t: Bytes) -> Bytes {{ bytes({bad}) }} fn main() -> Int {{ 0 }}")).unwrap();
        assert!(source_to_graph_with_bina_arithmetic(&source("2+3*4"), &scanner, &malformed).is_err(), "{bad}");
    }
}

#[test]
fn bina_expression_production_handles_typed_atoms_and_all_binary_operators() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_expression, source_to_graph_with_bina_expression,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    let mut cases = vec![
        source("-9223372036854775808"), source("-9223372036854775809"),
        source("9223372036854775808"), source("1--2"), source("-2*-3"),
        source("(-2+3)*4"), source("-0"), source("-(1+2)"), source("--2"),
        source("1+"), source("1 2"), source("1+(2)(3)"), source("()"),
        source("1+missing"), source("1+true"), source("1@2"),
        "fn main() -> Bool { true||false&&false }".into(),
        "fn main() -> Bool { 1+2*3==7 && 2<=3 || false }".into(),
        "fn main() -> Bool { 1<2 && 3>2 && 3>=3 }".into(),
        "fn main() -> Bool { 2!=3 && false==false }".into(),
        "fn main() -> Bool { false && 9223372036854775807+1==0 }".into(),
        "fn main() -> Bool { true || 9223372036854775807+1==0 }".into(),
        "fn main() -> Int { let x: Int = -3; x*x+2 }".into(),
        "fn main() -> Int { let x: Int = 2; let x: Int = x+1; x*x }".into(),
        "fn f(x: Int) -> Bool { x>=-1 } fn main() -> Bool { f(-1) }".into(),
        "fn main() -> Int { if 1+2==3 { 4*5 } else { 6-1 } }".into(),
        "fn main() -> Bool { true < 1 }".into(),
    ];
    for a in ["+", "-", "*", "<", "<=", ">", ">=", "==", "!=", "&&", "||"] {
        for b in ["+", "-", "*", "<", "<=", ">", ">=", "==", "!=", "&&", "||"] {
            cases.push(format!("fn main() -> Bool {{ 2 {a} 3 {b} 4 }}"));
        }
    }
    for p in [&parser, &restored] {
        for expr in ["7/2", "7%2", "7^2", "7&2", "7|2", "7<<2", "7>>2", "~7"] {
            let text = source(expr);
            assert!(check_source(&text).is_ok());
            assert!(source_to_graph_with_bina_expression(&text, &scanner, p).is_err());
        }
        for text in &cases {
            assert_eq!(source_to_graph(text), source_to_graph_with_bina_expression(text, &scanner, p), "{text}");
            match (check_source(text), check_source_with_bina_expression(text, &scanner, p)) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
                    assert_eq!(a.run(), b.run(), "{text}");
                }
                (Err(a), Err(b)) => assert_eq!(a, b, "{text}"),
                _ => panic!("compiler disagreement: {text}"),
            }
        }
        for (tokens, expected) in [
            (b"L--L".as_slice(), &[0, 130, 1][..]),
            (b"ToFaF".as_slice(), &[0, 2, 4, 3, 1][..]),
            (b"V*V+L".as_slice(), &[0, 2, 1, 4, 3][..]),
            (b"L+L*LeL".as_slice(), &[0, 2, 4, 3, 1, 6, 5][..]),
            (b"(-L)".as_slice(), &[129][..]),
            (b"-V".as_slice(), &[][..]),
            (b"L+()".as_slice(), &[][..]),
            (b"LL".as_slice(), &[][..]),
        ] {
            let actual = p.call_export("parse_expression", &[Val::Bytes(Bytes::new(tokens).unwrap())]).unwrap();
            assert_eq!(actual, Val::Bytes(Bytes::new(expected).unwrap()), "{tokens:?}");
        }
    }
    // True||false&&false becomes (true||false)&&false if the
    // alternative trusted production changes the tree.
    let alternative = check_source("pub fn parse_expression(t: Bytes) -> Bytes { bytes(0x0002010403) } fn main() -> Int { 0 }").unwrap();
    assert_eq!(check_source_with_bina_expression("fn main() -> Bool { true||false&&false }", &scanner, &alternative).unwrap().run().unwrap(), Val::Bool(false));
    for bad in ["0x80", "0x81", "0x8001", "0x01", "0xff"] {
        let malformed = check_source(&format!("pub fn parse_expression(t: Bytes) -> Bytes {{ bytes({bad}) }} fn main() -> Int {{ 0 }}")).unwrap();
        if bad == "0x80" {
            assert_eq!(check_source_with_bina_expression(&source("-2"), &scanner, &malformed).unwrap().run().unwrap(), Val::Int(-2));
        } else {
            assert!(source_to_graph_with_bina_expression(&source("-2"), &scanner, &malformed).is_err(), "{bad}");
        }
    }
}

#[test]
fn bina_call_production_drives_argument_order() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_expression, source_to_graph_with_bina_expression,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    let prefix = "fn f(x: Int, y: Int) -> Int { x-y } fn g(x: Int) -> Int { x*2 } fn z() -> Int { 5 } ";
    for parser in [&parser, &restored] {
        for (tokens, expected) in [
            (b"C()".as_slice(), &[16,64][..]),
            (b"C(L,L)".as_slice(), &[16,2,35,4,64][..]),
            (b"C(C(L),L)".as_slice(), &[16,18,4,66,38,7,64][..]),
            (b"C(L,)".as_slice(), &[16,2,35,64][..]),
            (b"C(,L)".as_slice(), &[][..]),
            (b"C(L,,L)".as_slice(), &[][..]),
            (b"C(L)(L)".as_slice(), &[][..]),
            (b"C(L".as_slice(), &[][..]),
            (b"C".as_slice(), &[][..]),
        ] {
            let actual = parser.call_export("parse_expression", &[Val::Bytes(Bytes::new(tokens).unwrap())]).unwrap();
            assert_eq!(actual, Val::Bytes(Bytes::new(expected).unwrap()), "{tokens:?}");
        }
        for expr in [
            "z()", "f(10,3)", "f(10,3,)", "f(g(3),z())", "f(-2,g(3))",
            "f(g(z()),2)", "f(1+2,3*4)", "g(1)+z()*2", "(g(2)+z())*3",
            "f(1,f(2,3))", "f(1,2,3)", "f()", "g(1,)",
            "f(1,,2)", "f(,2)", "f(1 2)", "f(1,2", "f(1)(2)",
            "missing(1)", "main()", "f(true,2)", "f(1+2+3+4+5+6+7,8)",
            "byte_len(bytes(0x0102))", "f(1,byte_at(bytes(0x03),0))",
        ] {
            let text = format!("{prefix}fn main() -> Int {{ {expr} }}");
            assert_eq!(source_to_graph(&text), source_to_graph_with_bina_expression(&text, &scanner, parser), "{text}");
            match (check_source(&text), check_source_with_bina_expression(&text, &scanner, parser)) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
                    assert_eq!(a.run(), b.run(), "{text}");
                }
                (Err(a), Err(b)) => assert_eq!(a, b, "{text}"),
                _ => panic!("compiler disagreement: {text}"),
            }
        }
    }
    // Bina controls argument order: the trusted alternate production
    // deliberately reverses f(10,3), yielding -7 rather than 7.
    let alternate = check_source("pub fn parse_expression(t: Bytes) -> Bytes { if byte_len(t)==6 && byte_at(t,0)==67 { bytes(0x1004230240) } else { bytes(0x) } } fn main() -> Int { 0 }").unwrap();
    let text = format!("{prefix}fn main() -> Int {{ f(10,3) }}");
    assert_eq!(check_source(&text).unwrap().run().unwrap(), Val::Int(7));
    assert_eq!(check_source_with_bina_expression(&text, &scanner, &alternate).unwrap().run().unwrap(), Val::Int(-7));
    for bad in ["0x40", "0x10022304", "0x1002230340", "0x1002230441", "0x1002232340", "0x10020440", "0x100223044010"] {
        let malformed = check_source(&format!("pub fn parse_expression(t: Bytes) -> Bytes {{ if byte_len(t)==6 && byte_at(t,0)==67 {{ bytes({bad}) }} else {{ bytes(0x) }} }} fn main() -> Int {{ 0 }}")).unwrap();
        assert!(source_to_graph_with_bina_expression(&text, &scanner, &malformed).is_err(), "{bad}");
    }
}

#[test]
fn bina_if_production_controls_branch_selection() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_expression, source_to_graph_with_bina_expression,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    let prefix = "fn f(x: Int) -> Int { x*2 } ";
    for parser in [&parser, &restored] {
        for (tokens, expected) in [
            (b"IT{L}E{L}".as_slice(), &[1,3,5,7,0][..]),
            (b"ILlL{L}E{L}".as_slice(), &[1,3,2,5,7,9,0][..]),
            (b"IT{L}E{L+L}".as_slice(), &[1,3,5,7,9,8,0][..]),
            (b"I{L}E{L}".as_slice(), &[][..]),
            (b"IT{}E{L}".as_slice(), &[][..]),
            (b"IT{L}E{}".as_slice(), &[][..]),
            (b"IT{L}{L}".as_slice(), &[][..]),
            (b"IT{L}E{L".as_slice(), &[][..]),
            (b"IT{L}E{L}+L".as_slice(), &[][..]),
        ] {
            let actual = parser.call_export("parse_expression", &[Val::Bytes(Bytes::new(tokens).unwrap())]).unwrap();
            assert_eq!(actual, Val::Bytes(Bytes::new(expected).unwrap()), "{tokens:?}");
        }
        for expr in [
            "if true { 7 } else { 3 }",
            "if false { 7 } else { 3 }",
            "if 1<2 { 7 } else { 3 }",
            "if (1<2) { 7 } else { 3 }",
            "if true { -2 } else { 3+4 }",
            "if false { 9223372036854775807+1 } else { 3 }",
            "if true { f(7) } else { f(3) }",
            "if true { if false { 1 } else { 2 } } else { 3 }",
            "(if true { 7 } else { 3 })+2",
            "if true { 7 } else { 3 }+2",
            "let x: Int = 1; if x<2 { x } else { 3 }",
            "if 1 { 7 } else { 3 }",
            "if true { true } else { 3 }",
            "if true { 7 }",
            "if true { } else { 3 }",
            "if true { 7 } else { }",
            "if { 7 } else { 3 }",
            "if true { 7 } else { 3",
        ] {
            let text = format!("{prefix}fn main() -> Int {{ {expr} }}");
            assert_eq!(source_to_graph(&text), source_to_graph_with_bina_expression(&text, &scanner, parser), "{text}");
            match (check_source(&text), check_source_with_bina_expression(&text, &scanner, parser)) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
                    assert_eq!(a.run(), b.run(), "{text}");
                }
                (Err(a), Err(b)) => assert_eq!(a, b, "{text}"),
                _ => panic!("compiler disagreement: {text}"),
            }
        }
    }
    let text = format!("{prefix}fn main() -> Int {{ if true {{ 7 }} else {{ 3 }} }}");
    let alternate = check_source("pub fn parse_expression(t: Bytes) -> Bytes { if byte_len(t)==9 && byte_at(t,0)==73 { bytes(0x0107050300) } else { bytes(0x) } } fn main() -> Int { 0 }").unwrap();
    assert_eq!(check_source(&text).unwrap().run().unwrap(), Val::Int(7));
    assert_eq!(check_source_with_bina_expression(&text, &scanner, &alternate).unwrap().run().unwrap(), Val::Int(3));
    for bad in ["0x00", "0x0103050707", "0x0103050007", "0x0103050800", "0x01030700"] {
        let malformed = check_source(&format!("pub fn parse_expression(t: Bytes) -> Bytes {{ if byte_len(t)==9 && byte_at(t,0)==73 {{ bytes({bad}) }} else {{ bytes(0x) }} }} fn main() -> Int {{ 0 }}")).unwrap();
        assert!(source_to_graph_with_bina_expression(&text, &scanner, &malformed).is_err(), "{bad}");
    }
}

#[test]
fn bina_let_production_preserves_lexical_scope() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_expression, source_to_graph_with_bina_expression,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    for parser in [&parser, &restored] {
        for (tokens, expected) in [
            (b"DV:Y=L;V".as_slice(), &[5,6,48,7,0][..]),
            (b"DV:Y=L;DV:Y=V;V".as_slice(), &[5,6,48,12,13,55,14,7,0][..]),
            (b"DV:Y=L;V-L".as_slice(), &[5,6,48,7,9,8,0][..]),
            (b"DV:Y=;V".as_slice(), &[][..]),
            (b"DV:Y=L;".as_slice(), &[][..]),
            (b"DV:Y=L".as_slice(), &[][..]),
            (b"DV:L=L;V".as_slice(), &[][..]),
            (b"DV:Y=L;;V".as_slice(), &[][..]),
        ] {
            let actual = parser.call_export("parse_expression", &[Val::Bytes(Bytes::new(tokens).unwrap())]).unwrap();
            assert_eq!(actual, Val::Bytes(Bytes::new(expected).unwrap()), "{tokens:?}");
        }
        for expr in [
            "let x: Int = 2; x", "let x: Int = 2; x-3",
            "let x: Int = 2; let x: Int = x; x",
            "let x: Int = 2; let y: Int = x; y",
            "let x: Int = 2; let y: Int = x; x+y",
            "let x: Int = 2; let x: Int = x+1; x",
            "let x: Int = -2; x*x", "let x: Int = f(3); x+1",
            "let x: Bool = true; if x { 7 } else { 3 }",
            "let x: Int = if true { 7 } else { 3 }; x",
            "let x: Int = x; x", "let x: Int = 2; y",
            "let x: Int = true; x", "let x: Bool = 2; 1",
            "let x: Int = ; x", "let x: Int = 2;",
            "let x: Int = 2 x", "let x: Nope = 2; x",
            "let main: Int = 2; 1", "let 1: Int = 2; 1",
            "let x: Bytes = bytes(0x01); byte_len(x)",
            "(let x: Int = 2; x)+3", "let x: Int = 2; (let x: Int = 3; x)+x",
        ] {
            let text = format!("fn f(x: Int) -> Int {{ x*2 }} fn main() -> Int {{ {expr} }}");
            assert_eq!(source_to_graph(&text), source_to_graph_with_bina_expression(&text, &scanner, parser), "{text}");
            match (check_source(&text), check_source_with_bina_expression(&text, &scanner, parser)) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
                    assert_eq!(a.run(), b.run(), "{text}");
                }
                (Err(a), Err(b)) => assert_eq!(a, b, "{text}"),
                _ => panic!("compiler disagreement: {text}"),
            }
        }
        let text = "fn f(x: Int) -> Int { let x: Int = x; x } fn main() -> Int { f(7) }";
        assert_eq!(source_to_graph(text), source_to_graph_with_bina_expression(text, &scanner, parser));
        assert_eq!(check_source_with_bina_expression(text, &scanner, parser).unwrap().run().unwrap(), Val::Int(7));
    }
    let text = source("let x: Int = 2; x-3");
    let alternate = check_source("pub fn parse_expression(t: Bytes) -> Bytes { if byte_len(t)==10 && byte_at(t,0)==68 { bytes(0x05063009070800) } else { bytes(0x) } } fn main() -> Int { 0 }").unwrap();
    assert_eq!(check_source(&text).unwrap().run().unwrap(), Val::Int(-1));
    assert_eq!(check_source_with_bina_expression(&text, &scanner, &alternate).unwrap().run().unwrap(), Val::Int(1));
    for bad in ["0x00", "0x053007090800", "0x050630070908", "0x05063107090800", "0x05063007090900", "0x0506300709083000"] {
        let malformed = check_source(&format!("pub fn parse_expression(t: Bytes) -> Bytes {{ if byte_len(t)==10 && byte_at(t,0)==68 {{ bytes({bad}) }} else {{ bytes(0x) }} }} fn main() -> Int {{ 0 }}")).unwrap();
        assert!(source_to_graph_with_bina_expression(&text, &scanner, &malformed).is_err(), "{bad}");
    }
}

#[test]
fn bina_signature_production_preserves_parameter_types_and_order() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_expression, source_to_graph_with_bina_expression,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    for parser in [&parser, &restored] {
        for (tokens, expected) in [
            (b"NV()RY".as_slice(), &[1,5][..]),
            (b"PNV(V:Y)RY".as_slice(), &[2,4,6,9][..]),
            (b"NV(V:Y,V:Y,)RY".as_slice(), &[1,3,5,7,9,13][..]),
            (b"NV(V:Y V:Y)RY".as_slice(), &[][..]),
            (b"NV(,)RY".as_slice(), &[][..]),
            (b"NV(V:)RY".as_slice(), &[][..]),
            (b"NV()R".as_slice(), &[][..]),
            (b"NV()RYV".as_slice(), &[][..]),
        ] {
            let actual = parser.call_export("parse_signature", &[Val::Bytes(Bytes::new(tokens).unwrap())]).unwrap();
            assert_eq!(actual, Val::Bytes(Bytes::new(expected).unwrap()), "{tokens:?}");
        }
        for text in [
            "fn main() -> Int { 7 }",
            "fn f(a: Int, b: Int) -> Int { a-b } fn main() -> Int { f(10,3) }",
            "pub fn f(a: Bool, b: Int,) -> Int { if a { b } else { 0 } } fn main() -> Int { f(true,7) }",
            "pub fn f(a: Bytes) -> Bytes { a } fn main() -> Int { byte_len(f(bytes(0x0102))) }",
            "fn f(a:Int,b:Bool,c:Int,d:Int,e:Int,f:Int,g:Int,h:Int)->Int { a+h } fn main()->Int { f(1,true,3,4,5,6,7,8) }",
            "fn f(a:Int,b:Int,c:Int,d:Int,e:Int,f:Int,g:Int,h:Int,i:Int)->Int { i } fn main()->Int { f(1,2,3,4,5,6,7,8,9) }",
            "fn f(a: Int, a: Int) -> Int { a } fn main() -> Int { 0 }",
            "fn main(a: Int) -> Int { a }",
            "pub fn main() -> Int { 0 }",
            "fn f(a: Nope) -> Int { 0 } fn main() -> Int { 0 }",
            "fn f(a Int) -> Int { 0 } fn main() -> Int { 0 }",
            "fn f(a: Int b: Int) -> Int { 0 } fn main() -> Int { 0 }",
            "fn f(a: Int) -> Nope { 0 } fn main() -> Int { 0 }",
            "fn f(a: Int) Int { 0 } fn main() -> Int { 0 }",
            "fn f(a: Int) -> Int { a } fn f() -> Int { 0 } fn main() -> Int { 0 }",
            "fn byte_len() -> Int { 0 } fn main() -> Int { 0 }",
            "fn f() -> Bool { 0 } fn main() -> Int { 0 }",
            "import math.f(a: Int) -> Int; fn main() -> Int { 0 }",
        ] {
            assert_eq!(source_to_graph(text), source_to_graph_with_bina_expression(text, &scanner, parser), "{text}");
            match (check_source(text), check_source_with_bina_expression(text, &scanner, parser)) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
                    assert_eq!(a.run(), b.run(), "{text}");
                }
                (Err(a), Err(b)) => assert_eq!(a, b, "{text}"),
                _ => panic!("compiler disagreement: {text}"),
            }
        }
    }
    let text = "fn f(a: Int, b: Int) -> Int { a-b } fn main() -> Int { f(10,3) }";
    let alternate = check_source("pub fn parse_signature(t: Bytes) -> Bytes { if byte_len(t)==13 { bytes(0x01070903050c) } else { bytes(0x) } } pub fn parse_expression(t: Bytes) -> Bytes { bytes(0x) } fn main() -> Int { 0 }").unwrap();
    assert_eq!(check_source(text).unwrap().run().unwrap(), Val::Int(7));
    assert_eq!(check_source_with_bina_expression(text, &scanner, &alternate).unwrap().run().unwrap(), Val::Int(-7));
    for bad in ["0x01", "0x01030503050c", "0x01030907050c", "0x01030507090b", "0x02030507090c"] {
        let malformed = check_source(&format!("pub fn parse_signature(t: Bytes) -> Bytes {{ if byte_len(t)==13 {{ bytes({bad}) }} else {{ bytes(0x) }} }} pub fn parse_expression(t: Bytes) -> Bytes {{ bytes(0x) }} fn main() -> Int {{ 0 }}")).unwrap();
        assert!(source_to_graph_with_bina_expression(text, &scanner, &malformed).is_err(), "{bad}");
    }
}

#[test]
fn bina_wide_ast_and_signature_exceed_legacy_limits() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_expression, source_to_graph_with_bina_expression,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    let long_expr = (1..=16).map(|i| i.to_string()).collect::<Vec<_>>().join("+");
    let long_tokens = std::iter::repeat("L").take(16).collect::<Vec<_>>().join("+");
    let mut postfix = vec![0,0];
    for i in 1..=15u8 {
        postfix.extend([0,2*i,0,2*i-1]);
    }
    let long_source = source(&long_expr);
    let params = (0..24).map(|i| format!("p{i}: Int")).collect::<Vec<_>>().join(",");
    let signature = format!("NV({})RY", std::iter::repeat("V:Y").take(24).collect::<Vec<_>>().join(","));
    let mut expected_signature = vec![1];
    for i in 0..24u8 { expected_signature.extend([3+4*i,5+4*i]); }
    expected_signature.push((signature.len()-1) as u8);
    let arguments = (0..24).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    let long_function = format!("fn f({params}) -> Int {{ p0+p23 }} fn main() -> Int {{ f({arguments}) }}");
    let nested = "fn f(x: Int) -> Int { x*2 } fn main() -> Int { f(1+2+3+4+5+6+7+8)+9 }";
    for p in [&parser, &restored] {
        let call = |name: &str, tokens: &[u8]| p.call_export(name, &[Val::Bytes(Bytes::new(tokens).unwrap())]).unwrap();
        assert_eq!(call("parse_expression_v2", long_tokens.as_bytes()), Val::Bytes(Bytes::new(&postfix).unwrap()));
        assert_eq!(call("parse_expression", long_tokens.as_bytes()), Val::Bytes(Bytes::new(&[]).unwrap()));
        assert_eq!(call("parse_expression_v2", b"L+L+L+L+L+L+L+L+L+L+L+L+L+L+L+L+L"), Val::Bytes(Bytes::new(&[]).unwrap()));
        assert_eq!(call("parse_signature", signature.as_bytes()), Val::Bytes(Bytes::new(&expected_signature).unwrap()));
        assert_eq!(call("parse_expression_v2", b"C(L,L)"), Val::Bytes(Bytes::new(&[1,0,0,2,2,3,0,4,4,0]).unwrap()));
        assert_eq!(call("parse_expression_v2", b"DV:Y=L;V"), Val::Bytes(Bytes::new(&[0,5,0,6,3,0,0,7,0,0]).unwrap()));
        for text in [long_source.as_str(), long_function.as_str(), nested, "fn main()->Int{1+2+3+4+5+6+7+8+9+10+11+12+13+14+15+16+17}"] {
            assert_eq!(source_to_graph(text), source_to_graph_with_bina_expression(text, &scanner, p), "{text}");
            let a = check_source(text).unwrap();
            let b = check_source_with_bina_expression(text, &scanner, p).unwrap();
            assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
            assert_eq!(a.run(), b.run(), "{text}");
        }
    }
    // Recompile the actual Bina parser source through the extended
    // frontend twice; this is a mixed frontend, not full self-hosting.
    let parser_source = include_str!("../../../examples/bootstrap/parser_expression.bina");
    let baseline = compile_package(&parser).unwrap();
    let mut generation = restored;
    for _ in 0..2 {
        assert_eq!(source_to_graph(parser_source), source_to_graph_with_bina_expression(parser_source, &scanner, &generation));
        let rebuilt = check_source_with_bina_expression(parser_source, &scanner, &generation).unwrap();
        let bytes = compile_package(&rebuilt).unwrap();
        assert_eq!(bytes, baseline);
        generation = load_compiled_package(&bytes).unwrap();
    }
    // An actual long input must use the wide export, not the legacy
    // parser or a silent stage-zero fallback: reverse the first subtraction.
    let mut changed = postfix.clone();
    changed.swap(1,3);
    let literal = changed.chunks(24).map(|chunk| {
        let hex = chunk.iter().map(|b| format!("{b:02x}")).collect::<String>();
        format!("bytes(0x{hex})")
    }).reduce(|a,b| format!("byte_concat({a},{b})")).unwrap();
    let alt = check_source(&format!("pub fn parse_expression_v2(t: Bytes)->Bytes{{ if byte_len(t)==31 {{ {literal} }} else {{bytes(0x)}} }} pub fn parse_expression(t: Bytes)->Bytes{{bytes(0x)}} fn main()->Int{{0}}")).unwrap();
    let subtraction = source(&format!("1-2+{}", (3..=16).map(|i| i.to_string()).collect::<Vec<_>>().join("+")));
    assert_eq!(check_source(&subtraction).unwrap().run().unwrap(), Val::Int(132));
    assert_eq!(check_source_with_bina_expression(&subtraction, &scanner, &alt).unwrap().run().unwrap(), Val::Int(134));
    for bad in ["00", "ff00", "0020", "00000000", "0500"] {
        let malformed = check_source(&format!("pub fn parse_expression_v2(t: Bytes)->Bytes{{ if byte_len(t)==31 {{bytes(0x{bad})}} else {{bytes(0x)}} }} pub fn parse_expression(t: Bytes)->Bytes{{bytes(0x)}} fn main()->Int{{0}}")).unwrap();
        assert!(source_to_graph_with_bina_expression(&long_source, &scanner, &malformed).is_err(), "{bad}");
    }
}

#[test]
fn strict_bootstrap_audits_real_parser_source() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_strict, source_to_graph_with_bina_audit,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser_source = include_str!("../../../examples/bootstrap/parser_expression.bina");
    let parser = check_source(parser_source).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    for p in [&parser, &restored] {
        for text in [
            "fn main() -> Int { 1+2*3 }",
            "fn main() -> Int { let x: Int = 2; x+3 }",
            "fn main() -> Int { if true { 7 } else { 3 } }",
            "fn f(x: Int) -> Int { x+1 } fn main() -> Int { f(6) }",
            "fn main() -> Int { byte_len(bytes(0x01)) }",
        ] {
            let (graph, report) = source_to_graph_with_bina_audit(text, &scanner, p, true).unwrap();
            assert_eq!(graph, source_to_graph(text).unwrap());
            assert!(report.no_reference_fallback());
            assert!(report.fallbacks.is_empty());
            assert!(report.bina_signatures > 0 && report.bina_expressions > 0);
            assert_eq!(check_source_with_bina_strict(text, &scanner, p).unwrap().run(), check_source(text).unwrap().run());
        }
        // The normal frontend has prefix sugar; strict bootstrap has no such
        // source grammar. Never silently fallback in a strict run.
        for text in ["fn main()->Int{let x:Int=2; -x}", "fn main()->Bool{!true}"] {
            assert!(check_source(text).is_ok());
            assert!(check_source_with_bina_strict(text, &scanner, p).is_err());
        }
        for (text, production, reason) in [
            ("import math.f(a: Int) -> Int; fn main() -> Int { 0 }", "signature", "unsupported signature token: import"),
            ("fn main()->Int{1+2+3+4+5+6+7+8+9+10+11+12+13+14+15+16+17+18+19+20+21+22+23+24+25+26+27+28+29+30+31+32+33}", "expression", "expression token budget"),
        ] {
            let (graph, report) = source_to_graph_with_bina_audit(text, &scanner, p, false).unwrap();
            assert_eq!(graph, source_to_graph(text).unwrap());
            assert!(!report.no_reference_fallback());
            assert_eq!(report.fallbacks.len(), report.reference_signatures + report.reference_expressions);
            assert_eq!(report.fallbacks[0].production, production);
            assert_eq!(report.fallbacks[0].reason, reason);
            let err = source_to_graph_with_bina_audit(text, &scanner, p, true).unwrap_err();
            assert!(err.contains("strict bootstrap: reference") && err.contains(reason), "{err}");
        }
    }
    let (graph, report) = source_to_graph_with_bina_audit(parser_source, &scanner, &restored, false).unwrap();
    assert_eq!(graph, source_to_graph(parser_source).unwrap());
    assert_eq!(report.fallbacks.len(), report.reference_signatures + report.reference_expressions);
    assert!(report.bina_signatures > 0 && report.bina_expressions > 0);
    assert!(!report.no_reference_fallback());
    let mut reasons = std::collections::BTreeMap::new();
    for event in &report.fallbacks {
        *reasons.entry(event.reason.as_str()).or_insert(0usize) += 1;
    }
    println!("PARSER AUDIT: bina_signatures={}, bina_expressions={}, reference_signatures={}, reference_expressions={}, reasons={reasons:?}", report.bina_signatures, report.bina_expressions, report.reference_signatures, report.reference_expressions);
    let strict = source_to_graph_with_bina_audit(parser_source, &scanner, &restored, true).unwrap_err();
    println!("PARSER STRICT FIRST: {strict}");
    assert!(strict.contains(&report.fallbacks[0].reason));
}

#[test]
fn bina_byte_production_strictly_parses_literals_and_intrinsics() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_strict, source_to_graph_with_bina_audit,
        check_source_with_bina_expression, source_to_graph_with_bina_expression,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    for p in [&parser, &restored] {
        for (tokens, expected) in [
            (b"B(H)".as_slice(), &[6,0][..]),
            (b"U(B(H))".as_slice(), &[6,2,0,0][..]),
            (b"W(B(H),L)".as_slice(), &[6,2,0,7,0,6,0,0][..]),
            (b"B()".as_slice(), &[][..]),
            (b"B(L)".as_slice(), &[][..]),
            (b"B(H,H)".as_slice(), &[][..]),
            (b"U()".as_slice(), &[][..]),
            (b"U(L,)".as_slice(), &[][..]),
            (b"U(L,L)".as_slice(), &[][..]),
            (b"W(L)".as_slice(), &[][..]),
            (b"W(L,L,)".as_slice(), &[][..]),
            (b"W(L,L,L)".as_slice(), &[][..]),
        ] {
            let actual = p.call_export("parse_expression_v3", &[Val::Bytes(Bytes::new(tokens).unwrap())]).unwrap();
            assert_eq!(actual, Val::Bytes(Bytes::new(expected).unwrap()), "{tokens:?}");
        }
        for text in [
            "fn main()->Bytes{bytes(0x)}",
            "fn main()->Bytes{bytes(0x00ff)}",
            "fn main()->Int{byte_len(bytes(0x0102))}",
            "fn main()->Int{byte_at(bytes(0xff00),0)}",
            "fn main()->Bytes{byte_concat(bytes(0x01),bytes(0x02))}",
            "fn main()->Bytes{byte_push(bytes(0x00),255)}",
            "fn main()->Int{byte_at(byte_push(bytes(0x01),7),1)}",
            "fn main()->Int{let b: Bytes=bytes(0x0102); byte_at(b,0)+byte_len(b)}",
            "fn main()->Bytes{if true { bytes(0x01) } else { bytes(0x02) }}",
            "fn f(x:Bytes)->Int{byte_len(x)} fn main()->Int{f(bytes(0x01))}",
            "fn main()->Int{byte_len(bytes(0x01))+byte_at(bytes(0x02),0)}",
            "fn main()->Int{byte_at(bytes(0x),0)}",
            "fn main()->Bytes{byte_push(bytes(0x),256)}",
        ] {
            let (graph, report) = source_to_graph_with_bina_audit(text, &scanner, p, true).unwrap();
            assert!(report.no_reference_fallback(), "{text}");
            assert_eq!(graph, source_to_graph(text).unwrap(), "{text}");
            let a = check_source(text).unwrap();
            let b = check_source_with_bina_strict(text, &scanner, p).unwrap();
            assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
            assert_eq!(a.run(), b.run(), "{text}");
        }
        for text in [
            "fn main()->Bytes{bytes(0x0)}",
            "fn main()->Bytes{bytes(0xgg)}",
            "fn main()->Bytes{bytes(1)}",
            "fn main()->Int{byte_len()}",
            "fn main()->Int{byte_len(bytes(0x),)}",
            "fn main()->Int{byte_at(bytes(0x),0,1)}",
            "fn main()->Int{byte_len(1)}",
        ] {
            assert_eq!(source_to_graph(text), source_to_graph_with_bina_expression(text, &scanner, p), "{text}");
            match (check_source(text), check_source_with_bina_expression(text, &scanner, p)) {
                (Err(a), Err(b)) => assert_eq!(a,b,"{text}"),
                _ => panic!("expected both compilers to reject {text}"),
            }
        }
    }
    let text = "fn main()->Bytes{byte_concat(bytes(0x01),bytes(0x02))}";
    let changed = check_source("pub fn parse_signature(t:Bytes)->Bytes{bytes(0x0105)} pub fn parse_expression_v3(t:Bytes)->Bytes{bytes(0x0607060200060000)} fn main()->Int{0}").unwrap();
    let a = check_source(text).unwrap().run().unwrap();
    let b = check_source_with_bina_strict(text, &scanner, &changed).unwrap().run().unwrap();
    assert_eq!(a, Val::Bytes(Bytes::new(&[1,2]).unwrap()));
    assert_eq!(b, Val::Bytes(Bytes::new(&[2,1]).unwrap()));
    for bad in ["0603", "0602060200060000", "060206070000", "060206070006", "0700"] {
        let malformed = check_source(&format!("pub fn parse_signature(t:Bytes)->Bytes{{bytes(0x0105)}} pub fn parse_expression_v3(t:Bytes)->Bytes{{bytes(0x{bad})}} fn main()->Int{{0}}")).unwrap();
        assert!(source_to_graph_with_bina_audit(text, &scanner, &malformed, true).is_err(), "{bad}");
    }
}

#[test]
fn bina_long_production_strictly_parses_balanced_windows() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_strict, source_to_graph_with_bina_audit,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();

    // Construct a known balanced tree and its expected postfix indices.
    fn tree(n: usize, tokens: &mut Vec<u8>, ast: &mut Vec<u8>) -> String {
        if n == 1 {
            ast.extend([0, tokens.len() as u8]);
            tokens.push(b'L');
            "1".into()
        } else {
            tokens.push(b'(');
            let left = tree(n/2, tokens, ast);
            let op = tokens.len() as u8;
            tokens.push(b'+');
            let right = tree(n/2, tokens, ast);
            tokens.push(b')');
            ast.extend([0, op]);
            format!("({left}+{right})")
        }
    }
    let mut tokens = vec![b'('];
    let mut expected = Vec::new();
    let expr = format!("({})", tree(16, &mut tokens, &mut expected));
    tokens.push(b')');
    assert_eq!(tokens.len(), 63);
    let smaller = tree(8, &mut Vec::new(), &mut Vec::new());
    let tail = tree(4, &mut Vec::new(), &mut Vec::new());
    let branch = format!("if true {{ {smaller} }} else {{ {tail} }}");
    let binding = format!("let x: Int = {smaller}; x+{tail}");
    for p in [&parser, &restored] {
        let direct = |name: &str, input: &[u8]| p.call_export(name, &[Val::Bytes(Bytes::new(input).unwrap())]);
        assert_eq!(direct("parse_expression_v4", &tokens).unwrap(), Val::Bytes(Bytes::new(&expected).unwrap()));
        assert_eq!(direct("parse_expression_v3", &tokens).unwrap(), Val::Bytes(Bytes::new(&[]).unwrap()));
        let mut over = tokens.clone();
        over.push(b'L');
        assert_eq!(direct("parse_expression_v4", &over).unwrap(), Val::Bytes(Bytes::new(&[]).unwrap()));
        for (input, expected) in [(&expr, 16), (&branch, 8), (&binding, 12)] {
            let text = source(input);
            let (graph, report) = source_to_graph_with_bina_audit(&text, &scanner, p, true).unwrap();
            assert!(report.no_reference_fallback(), "{text}");
            assert_eq!(graph, source_to_graph(&text).unwrap(), "{text}");
            let compiled = check_source_with_bina_strict(&text, &scanner, p).unwrap();
            assert_eq!(compiled.run().unwrap(), Val::Int(expected), "{text}");
            assert_eq!(compile_package(&compiled).unwrap(), compile_package(&check_source(&text).unwrap()).unwrap());
        }
    }
}

#[test]
fn bina_while_production_strictly_parses_local_state() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_strict, source_to_graph_with_bina_audit,
        check_source_with_bina_expression, source_to_graph_with_bina_expression,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    for p in [&parser, &restored] {
        for (tokens, expected) in [
            (b"JV:Y=L;T{V}".as_slice(), &[0,5,0,6,3,0,0,7,0,9,0,0][..]),
            (b"JV:Y=L;VlL{V+L}".as_slice(), &[0,5,0,6,3,0,0,7,0,9,0,8,0,11,0,13,0,12,0,0][..]),
            (b"JV:Y=;T{V}".as_slice(), &[][..]),
            (b"JV:Y=L;{V}".as_slice(), &[][..]),
            (b"JV:Y=L;T{}".as_slice(), &[][..]),
            (b"JV:Y=L;T{V".as_slice(), &[][..]),
        ] {
            let actual = p.call_export("parse_expression_v5", &[Val::Bytes(Bytes::new(tokens).unwrap())]).unwrap();
            assert_eq!(actual, Val::Bytes(Bytes::new(expected).unwrap()), "{tokens:?}");
        }
        for text in [
            "fn main()->Int{while x:Int=0;x<1000{x+1}}",
            "fn main()->Int{while x:Int=7;false{x+1}}",
            "fn main()->Bool{while x:Bool=false;x==false{true}}",
            "fn main()->Bytes{while b:Bytes=bytes(0x);byte_len(b)<3{byte_push(b,255)}}",
            "fn main()->Int{let x:Int=5;while x:Int=x;x<8{x+1}}",
            "fn main()->Int{let result:Int=while x:Int=0;x<3{x+1};result+2}",
            "fn main()->Int{while x:Int=0;x<3{while y:Int=x;y<x+1{y+1}}}",
            "fn main()->Int{while x:Int=0;x<3{let y:Int=x+1;y}}",
            "fn main()->Int{while x:Int=0;x<3{if true{x+1}else{x}}}",
            "fn main()->Int{while x:Int=0;true{x}}",
            "fn while(x:Int)->Int{x+1} fn main()->Int{while(5)}",
            "fn main()->Int{let while:Int=3;while+1}",
        ] {
            let (graph, report) = source_to_graph_with_bina_audit(text, &scanner, p, true).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert!(report.no_reference_fallback(), "{text}");
            assert_eq!(graph, source_to_graph(text).unwrap(), "{text}");
            let a = check_source(text).unwrap();
            let b = check_source_with_bina_strict(text, &scanner, p).unwrap();
            assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
            assert_eq!(a.run(), b.run(), "{text}");
        }
        for text in [
            "fn main()->Int{while x:Int=x;x<3{x+1}}",
            "fn main()->Int{while x:Int=true;x<3{x+1}}",
            "fn main()->Int{while x:Int=0;1{x+1}}",
            "fn main()->Int{while x:Int=0;x<3{false}}",
            "fn main()->Int{while x:Int=0;false{}}",
        ] {
            assert_eq!(source_to_graph(text), source_to_graph_with_bina_expression(text, &scanner, p), "{text}");
            match (check_source(text), check_source_with_bina_expression(text, &scanner, p)) {
                (Err(a), Err(b)) => assert_eq!(a,b,"{text}"),
                _ => panic!("expected both compilers to reject {text}"),
            }
        }
    }
    // Deliberately reverse a condition's operands, proving the AST is
    // consumed by the actual compiler rather than reparsed by stage zero.
    let alt = check_source("pub fn parse_signature(t:Bytes)->Bytes{bytes(0x0105)} pub fn parse_expression_v5(t:Bytes)->Bytes{bytes(0x000500060300000900070008000b000d000c0000)} fn main()->Int{0}").unwrap();
    let text = "fn main()->Int{while x:Int=0;x<3{x+1}}";
    assert_eq!(check_source(text).unwrap().run().unwrap(), Val::Int(3));
    assert_eq!(check_source_with_bina_strict(text, &scanner, &alt).unwrap().run().unwrap(), Val::Int(0));
    for bad in ["0000", "00050006030000070000", "000500060300000700090008000b000d000c", "000500060300000700090008000b000d000c00000000"] {
        let malformed = check_source(&format!("pub fn parse_signature(t:Bytes)->Bytes{{bytes(0x0105)}} pub fn parse_expression_v5(t:Bytes)->Bytes{{bytes(0x{bad})}} fn main()->Int{{0}}")).unwrap();
        assert!(source_to_graph_with_bina_audit(text, &scanner, &malformed, true).is_err(), "{bad}");
    }
}

#[test]
fn bina_while_production_strictly_compiles_state_loops() {
    use binary_grammar_exp::compiler::{
        check_source_with_bina_strict, source_to_graph_with_bina_audit,
        source_to_graph_with_bina_expression,
    };
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!(
        "{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let restored = load_compiled_package(&compile_package(&parser).unwrap()).unwrap();
    for p in [&parser, &restored] {
        for (tokens, expected) in [
            (b"JV:Y=L;VlL{V+L}".as_slice(), &[0,5,0,6,3,0,0,7,0,9,0,8,0,11,0,13,0,12,0,0][..]),
            (b"JV:Y=L;F{V}".as_slice(), &[0,5,0,6,3,0,0,7,0,9,0,0][..]),
            (b"JV:Y=;F{V}".as_slice(), &[][..]),
            (b"JV:Y=L;{V}".as_slice(), &[][..]),
            (b"JV:Y=L;F{}".as_slice(), &[][..]),
            (b"JV:Y=L;F{V".as_slice(), &[][..]),
        ] {
            let actual = p.call_export("parse_expression_v5", &[Val::Bytes(Bytes::new(tokens).unwrap())]).unwrap();
            assert_eq!(actual, Val::Bytes(Bytes::new(expected).unwrap()), "{tokens:?}");
        }
        for text in [
            "fn main()->Int{while n:Int=0;n<1000{n+1}}",
            "fn main()->Int{while n:Int=7;false{n+1}}",
            "fn main()->Int{let n:Int=2;while n:Int=n;n<5{n+1}}",
            "fn main()->Bool{while b:Bool=true;b{false}}",
            "fn main()->Bytes{while b:Bytes=bytes(0x);byte_len(b)<8{byte_push(b,1)}}",
            "fn main()->Int{while n:Int=0;true{n}}",
            "fn main()->Int{while n:Int=0;n<5{let x:Int=n+1;x}}",
        ] {
            let (graph, report) = source_to_graph_with_bina_audit(text, &scanner, p, true).unwrap();
            assert!(report.no_reference_fallback(), "{text}");
            assert_eq!(graph, source_to_graph(text).unwrap(), "{text}");
            let a = check_source(text).unwrap();
            let b = check_source_with_bina_strict(text, &scanner, p).unwrap();
            assert_eq!(compile_package(&a).unwrap(), compile_package(&b).unwrap(), "{text}");
            assert_eq!(a.run(), b.run(), "{text}");
        }
        for text in [
            "fn main()->Int{while n:Int=0;1{n+1}}",
            "fn main()->Int{while n:Int=0;true{false}}",
            "fn main()->Int{while n:Int=n;false{n}}",
            "fn main()->Int{while n:Int=0;true{}}",
            "fn main()->Int{while n:Int=0;{n}}",
        ] {
            assert_eq!(source_to_graph(text), source_to_graph_with_bina_expression(text, &scanner, p), "{text}");
        }
    }
    let text = "fn main()->Int{while n:Int=0;n<5{n+1}}";
    let changed = check_source("pub fn parse_signature(t:Bytes)->Bytes{bytes(0x0105)} pub fn parse_expression_v5(t:Bytes)->Bytes{bytes(0x000500060300000900070008000b000d000c0000)} fn main()->Int{0}").unwrap();
    assert_eq!(check_source(text).unwrap().run().unwrap(), Val::Int(5));
    assert_eq!(check_source_with_bina_strict(text, &scanner, &changed).unwrap().run().unwrap(), Val::Int(0));
    for bad in ["0000", "0005000603000007000900080000", "000500060304000700090008000b000d000c0000", "000500060300000700090008000b000d000c00000000"] {
        let malformed = check_source(&format!("pub fn parse_signature(t:Bytes)->Bytes{{bytes(0x0105)}} pub fn parse_expression_v5(t:Bytes)->Bytes{{bytes(0x{bad})}} fn main()->Int{{0}}")).unwrap();
        assert!(source_to_graph_with_bina_audit(text, &scanner, &malformed, true).is_err(), "{bad}");
    }
}

#[path = "support/lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;
