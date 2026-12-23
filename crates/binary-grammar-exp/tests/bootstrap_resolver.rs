use binary_grammar_exp::compiler::{self, Bytes, Program, Val};

const STREAM: &str = include_str!("../../../examples/bootstrap/parser_stream.bina");
fn scanner_source() -> String {
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    format!("{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens())
}
fn bytes(s: &[u8]) -> Val { Val::Bytes(Bytes::new(s).unwrap()) }
fn table(names: &[&[u8]]) -> Vec<u8> {
    let mut result = Vec::new();
    for name in names {
        result.extend_from_slice(name);
        result.extend_from_slice(&(name.len() as u16).to_be_bytes());
    }
    result
}
fn assert_resolved(parser: &Program) -> Result<(), String> {
    let long = vec![b'a'; 300];
    let names = table(&[b"x", b"y", b"x", &long, b"xyz"]);
    for (name, expected) in [
        (b"x".as_slice(), 6), (b"y", 3), (long.as_slice(), 9),
        (b"xyz", 311), (b"xy", -1), (b"", -1),
    ] {
        assert_eq!(parser.call_export("resolve_binding", &[bytes(name), bytes(&names)])?, Val::Int(expected));
    }
    for malformed in [b"".as_slice(), b"a", b"a\x00\x02", b"\x00\x00"] {
        assert_eq!(parser.call_export("resolve_binding", &[bytes(b"x"), bytes(malformed)])?, Val::Int(-1));
    }
    Ok(())
}

#[test]
fn lexical_lookup_uses_bina_and_survives_package_roundtrip() -> Result<(), String> {
    let scanner = compiler::check_source(&scanner_source())?;
    let parser = compiler::check_source(STREAM)?;
    let restored = compiler::load_compiled_package(&compiler::compile_package(&parser)?)?;
    for p in [&parser, &restored] {
        assert_resolved(p)?;
        for (source, expected) in [
            ("fn main()->Int{let x:Int=4;let x:Int=x+1;x}", 5),
            ("fn f(x:Int,y:Int)->Int{x*10+y} fn main()->Int{f(3,4)}", 34),
            ("fn f(x:Int)->Int{g(x)} fn g(x:Int)->Int{x+1} fn main()->Int{f(3)}", 4),
            ("fn main()->Int{let x:Int=7;while x:Int=x;x<9{x+1}}", 9),
            ("fn pick(a:Int,b:Int)->Int{a*10+b} fn main()->Int{let x:Int=4;pick(let x:Int=x+1;x,x)}", 54),
        ] {
            let (graph, report) = compiler::source_to_graph_with_bina_names_strict(source, &scanner, p)?;
            assert!(report.no_reference_fallback());
            assert!(report.bina_binding_lookups > 0);
            assert!(report.no_reference_name_lookup());
            assert!(report.bina_function_lookups > 0);
            assert_eq!(graph, compiler::source_to_graph(source)?);
            let a = compiler::check_source(source)?;
            let b = compiler::check_source_with_bina_strict(source, &scanner, p)?;
            assert_eq!(compiler::compile_package(&a)?, compiler::compile_package(&b)?);
            assert_eq!(b.run()?, Val::Int(expected));
        }
        for source in [
            "fn main()->Int{let x:Int=x;x}",
            "fn f(x:Int,x:Int)->Int{x} fn main()->Int{0}",
            "fn main()->Int{(let x:Int=3;x)+x}",
            "fn f()->Int{0} fn f()->Int{1} fn main()->Int{0}",
            "fn main()->Int{unknown()}",
            "fn main()->Int{z()+a()}",
            "fn f()->Int{0}",
        ] {
            assert_eq!(compiler::source_to_graph(source), compiler::source_to_graph_with_bina_audit(source, &scanner, p, true).map(|r|r.0));
        }
        for source in [STREAM, &scanner_source(),
            include_str!("../../../examples/order-system/order.bina"),
            include_str!("../../../examples/mall/http.bina")] {
            let (graph, report) = compiler::source_to_graph_with_bina_names_strict(source, &scanner, p)?;
            assert!(report.no_reference_name_lookup());
            assert!(report.bina_function_lookups > 0);
            assert!(report.bina_binding_lookups > 0);
            assert_eq!(graph, compiler::source_to_graph(source)?);
        }
    }
    let legacy = compiler::check_source(&STREAM[..STREAM.find("pub fn resolve_binding(").unwrap()])?;
    let source = "fn main()->Int{let x:Int=3;x}";
    let (_, report) = compiler::source_to_graph_with_bina_audit(source, &scanner, &legacy, true)?;
    assert!(report.no_reference_fallback());
    assert!(!report.no_reference_name_lookup());
    assert_eq!(compiler::source_to_graph_with_bina_names_strict(source, &scanner, &legacy).unwrap_err(), "Bina name resolver unavailable");
    // Alter the Bina resolver only: choose the first lexical entry
    // whenever there is a match. The strict compiler must use that choice.
    let altered = STREAM.replace("0-start-2", "0-2");
    assert_ne!(altered, STREAM);
    let altered = compiler::check_source(&altered)?;
    let source = "fn main()->Int{let x:Int=1;let x:Int=2;x}";
    assert_eq!(compiler::check_source_with_bina_strict(source, &scanner, &parser)?.run()?, Val::Int(2));
    assert_eq!(compiler::check_source_with_bina_strict(source, &scanner, &altered)?.run()?, Val::Int(1));
    // Change only the selected global target for b, not the source call.
    let global_altered = STREAM.replace("0-start-2", "if name == bytes(0x62) { 0-2 } else { 0-start-2 }");
    let global_altered = compiler::check_source(&global_altered)?;
    let global = "fn a()->Int{1} fn b()->Int{2} fn main()->Int{b()}";
    assert_eq!(compiler::check_source_with_bina_strict(global, &scanner, &parser)?.run()?, Val::Int(2));
    assert_eq!(compiler::check_source_with_bina_strict(global, &scanner, &global_altered)?.run()?, Val::Int(1));
    // Reject a resolver that returns an offset not in the serialized table.
    let invalid = STREAM.replace("0-cursor-2", "1");
    let invalid = compiler::check_source(&invalid)?;
    assert!(compiler::source_to_graph_with_bina_audit(source, &scanner, &invalid, true).is_err());
    Ok(())
}

#[path = "support/lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;
