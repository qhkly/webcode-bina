use binary_grammar_exp::compiler::{self, Program, Val};
const PRIOR: &str = include_str!("../../../examples/bootstrap/parser_expression.bina");
const RULES: &str = include_str!("../../../examples/order-system/order.bina");
const HTTP: &str = include_str!("../../../examples/mall/http.bina");
const EVAL: &str = include_str!("../../../examples/bootstrap/network_eval.bina");

fn scanner_source() -> String {
    let defs = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    format!(
        "{}\n{}\n{}",
        defs(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        defs(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens()
    )
}

const STREAM: &str = include_str!("../../../examples/bootstrap/parser_stream.bina");

fn strict(src: &str, scanner: &Program, parser: &Program) -> Result<Program, String> {
    let (wml, report) = compiler::source_to_graph_with_bina_audit(src, scanner, parser, true)?;
    assert!(report.no_reference_fallback());
    assert!(report.fallbacks.is_empty());
    assert!(report.bina_signatures > 0);
    assert_eq!(report.bina_signatures, report.bina_expressions);
    eprintln!(
        "  strict signatures={} bodies={} reference=0",
        report.bina_signatures, report.bina_expressions
    );
    let oracle = compiler::source_to_graph(src)?;
    assert!(
        wml == oracle,
        "graph differs near line {:?}",
        wml.lines().zip(oracle.lines()).position(|(a, b)| a != b)
    );
    compiler::check_world(&compiler::parse_graph(&wml)?)
}

#[test]
fn stream_reads_complete_programs() -> Result<(), String> {
    let scanner = compiler::check_source(&scanner_source())?;
    let parser = compiler::check_source(STREAM)?;
    for (name, src) in [
        ("rules", RULES),
        ("http", HTTP),
        ("evaluator", EVAL),
        (
            "emitter",
            include_str!("../../../examples/bootstrap/graph_emit.bina"),
        ),
        ("parser_v5", PRIOR),
        ("parser_v6", STREAM),
        ("scanner", &scanner_source()),
    ] {
        eprintln!("checking {name}");
        let p = strict(src, &scanner, &parser)?;
        let reference = compiler::check_source(src)?;
        assert_eq!(
            compiler::compile_package(&p)?,
            compiler::compile_package(&reference)?
        );
        assert_eq!(p.run(), reference.run());
    }
    Ok(())
}

// Each round feeds the previous checked packages back into the Bina grammar.
// Only the scanner and parser are rebuilt. Validation and package emission
// continue to be hosted, even when every production is handled by Bina.
#[test]
fn rebuilt_frontends_reparse_themselves_and_the_storefront() -> Result<(), String> {
    let scan = scanner_source();
    let mut lexer = compiler::check_source(&scan)?;
    let mut parser = compiler::check_source(STREAM)?;
    let mut previous = None;
    for generation in 1..=3 {
        let rebuild = |src: &str| -> Result<Vec<u8>, String> {
            let (wml, report) =
                compiler::source_to_graph_with_bina_audit(src, &lexer, &parser, true)?;
            assert!(report.no_reference_fallback());
            assert_eq!(report.bina_signatures, report.bina_expressions);
            compiler::compile_package(&compiler::check_world(&compiler::parse_graph(&wml)?)?)
        };
        let packages = (rebuild(&scan)?, rebuild(STREAM)?);
        if let Some(ref old) = previous {
            assert!(
                old == &packages,
                "frontend package drift in round {generation}"
            );
        }
        eprintln!(
            "round {generation}: scanner={} parser={} reference=0",
            packages.0.len(),
            packages.1.len()
        );
        lexer = compiler::load_compiled_package(&packages.0)?;
        parser = compiler::load_compiled_package(&packages.1)?;
        previous = Some(packages);
    }
    for (source, expected) in [(RULES, 5997), (HTTP, 1)] {
        assert_eq!(strict(source, &lexer, &parser)?.run()?, Val::Int(expected));
    }
    Ok(())
}

#[test]
fn boundaries_names_and_nested_scopes() -> Result<(), String> {
    let lexer = compiler::check_source(&scanner_source())?;
    let parser = compiler::check_source(STREAM)?;
    for (body, n) in [
        ("let x:Int=4; pick(let x:Int=x+1; x*2,x)", 104),
        (
            "pick(while i:Int=0; i<3 {i+1},if true {let x:Int=4; x} else {9})",
            34,
        ),
        ("pick((let i:Int=1; let j:Int=i; i+j),1,)", 21),
        ("let x:Int=1;1+if x>0 {x} else {0}*3", 4),
        ("let x:Int=2; let x:Int=while i:Int=x; i<4 {i+1};x", 4),
        ("byte_at(byte_slice(bytes(0xff0102),0,2),1)", 1),
        ("let while:Int=2; while+1", 3),
    ] {
        let source = format!("fn pick(a:Int,b:Int)->Int{{a*10+b}} fn main()->Int{{{body}}}");
        assert_eq!(
            strict(&source, &lexer, &parser)?.run()?,
            Val::Int(n),
            "{body}"
        );
    }
    for count in [12, 13, 32, 33, 128, 129, 166] {
        let chain = vec!["1"; count].join("+");
        let src = format!("fn main()->Int{{{chain}}}");
        let (wml, report) = compiler::source_to_graph_with_bina_audit(&src, &lexer, &parser, true)?;
        assert!(report.no_reference_fallback());
        assert!(
            wml == compiler::source_to_graph(&src)?,
            "chain length {count}"
        );
    }
    for depth in [98, 99, 100] {
        let text = format!(
            "fn main()->Int{{{}3{}}}",
            "(".repeat(depth),
            ")".repeat(depth)
        );
        let result = compiler::source_to_graph_with_bina_audit(&text, &lexer, &parser, true);
        assert_eq!(result.is_ok(), depth < 100, "nesting {depth}");
        assert_eq!(result.is_ok(), compiler::source_to_graph(&text).is_ok());
    }
    Ok(())
}

#[test]
fn malformed_input_and_invalid_continuations_are_rejected() -> Result<(), String> {
    let scan = compiler::check_source(&scanner_source())?;
    let parser = compiler::check_source(STREAM)?;
    for body in [
        "1+",
        "1(2)",
        "if true {1}",
        "if true {} else {0}",
        "while a:Int=0; a<1 {a+1",
        "let x:Int=1;x+; 3",
        "let x:Int=3; (let y:Int=x; y)+y",
        "byte_at(bytes(0x00),)",
        "byte_slice(bytes(0x01),0,1,)",
        "byte_push(bytes(0x00),1,2)",
        "let if:Int=2;if",
        "x",
        "(1+2))",
        "1 2",
        "let x:Int=x;x",
        "1+*2",
    ] {
        let source = format!("fn main()->Int{{{body}}}");
        assert!(
            compiler::check_source(&source).is_err(),
            "invalid reference fixture {body}"
        );
        assert!(
            compiler::check_source_with_bina_strict(&source, &scan, &parser).is_err(),
            "{body}"
        );
    }
    for bytes in [
        "00",
        "03000000",
        "01000000",
        "00000003",
        "00640001",
        "0100000100",
        "020001",
        "02000003",
        "02000000000000",
    ] {
        let p=compiler::check_source(&format!("pub fn parse_expression_v6(t:Bytes,s:Bytes)->Bytes{{bytes(0x{bytes})}} fn main()->Int{{0}}"))?;
        assert!(
            compiler::source_to_graph_with_bina_expression("fn main()->Int{1}", &scan, &p).is_err(),
            "bad continuation {bytes}"
        );
    }
    Ok(())
}

#[path = "support/lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;
