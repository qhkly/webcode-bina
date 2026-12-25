use binary_grammar_exp::compiler::{self, Bytes, Program, Val};

const TYPES: &str = include_str!("../../../examples/bootstrap/type_rules.bina");
const STREAM: &str = include_str!("../../../examples/bootstrap/parser_stream.bina");
fn scanner_source() -> String {
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    format!("{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens())
}
fn bytes(v: &[u8]) -> Val { Val::Bytes(Bytes::new(v).unwrap()) }
fn test_binary_matrix(policy: &Program) -> Result<(), String> {
    for op in 5..=18 {
        for a in 0..4 {
            for b in 0..4 {
                let expected = match op {
                    8 | 9 => a == b,
                    14 | 15 => a == 1 && b == 1,
                    16 | 18 => a == 2 && b == 0,
                    17 => a == 2 && b == 2,
                    _ => a == 0 && b == 0,
                };
                assert_eq!(policy.call_export("type_rule", &[Val::Int(op), bytes(&[a,b]), bytes(&[])])?, Val::Bool(expected), "rule={op} a={a} b={b}");
                let result = if !expected { -1 } else if (8..=15).contains(&op) { 1 } else if op == 17 || op == 18 { 2 } else { 0 };
                assert_eq!(policy.call_export("result_type", &[Val::Int(op), bytes(&[a,b]), bytes(&[])])?, Val::Int(result), "result rule={op} a={a} b={b}");
            }
        }
    }
    for (rule, actual, expected, result) in [
        (1, &[1,0,0][..], &[][..], 0), (1, &[1,2,2], &[], 2),
        (1, &[1,1,1], &[], 1), (1, &[1,0,2], &[], -1),
        (2, &[1,0], &[0], 0), (2, &[1,2], &[2], 2), (2, &[0,1], &[1], -1),
        (3, &[2], &[], 0), (4, &[2,0,0], &[], 2),
        (20, &[], &[], 0), (21, &[], &[], 1), (22, &[], &[], 2),
        (23, &[], &[2], 2), (24, &[1], &[], 1), (25, &[], &[0], 0),
        (23, &[], &[], -1), (24, &[3], &[], 3), (23, &[], &[3], 3), (1, &[1,3,3], &[], 3), (2, &[1,3], &[3], 3), (24, &[4], &[], -1), (25, &[], &[0,1], -1),
        (26, &[], &[], -1),
    ] {
        assert_eq!(policy.call_export("result_type", &[Val::Int(rule), bytes(actual), bytes(expected)])?, Val::Int(result));
    }
    for rule in -1..=20 {
        for invalid in [&[4][..], &[255][..]] {
            assert_eq!(policy.call_export("type_rule", &[Val::Int(rule), bytes(invalid), bytes(invalid)])?, Val::Bool(false));
        }
    }
    Ok(())
}

#[test]
fn bina_type_policy_checks_real_source_and_roundtrips() -> Result<(), String> {
    let scanner = compiler::check_source(&scanner_source())?;
    let parser = compiler::check_source(STREAM)?;
    let types = compiler::check_source(TYPES)?;
    let restored = compiler::load_compiled_package(&compiler::compile_package(&types)?)?;
    for policy in [&types,&restored] {
        test_binary_matrix(policy)?;
        for source in [
            "fn main()->Int{let x:Int=5; while i:Int=x;i<8{i+1}}",
            "fn same(a:Ref,b:Ref)->Bool{a==b} fn identity(a:Ref)->Ref{let b:Ref=a;b} fn main()->Int{42}",
            "fn f(x:Int,y:Bool)->Int{if y{x}else{0}} fn main()->Int{f(4,true)}",
            "fn main()->Bool{bytes(0x01)==byte_push(bytes(0x),1)}",
            "fn main()->Int{byte_at(byte_slice(byte_concat(bytes(0x01),bytes(0x0203)),1,3),0)+byte_len(bytes(0x01))}",
            TYPES, STREAM, &scanner_source(),
            include_str!("../../../examples/order-system/order.bina"),
            include_str!("../../../examples/mall/http.bina"),
            include_str!("../../../examples/bootstrap/graph_emit.bina"),
            include_str!("../../../examples/bootstrap/network_eval.bina"),
        ] {
            let (checked, report, checks) = compiler::check_source_with_bina_types_strict(source,&scanner,&parser,policy)?;
            assert!(report.no_reference_fallback());
            assert!(report.no_reference_name_lookup());
            assert!(checks > 0);
            assert!(report.bina_result_types > 0);
            let reference = compiler::check_source(source)?;
            assert_eq!(compiler::compile_package(&checked)?, compiler::compile_package(&reference)?);
        }
        for source in [
            "fn bad(x:Ref)->Int{x+1} fn main()->Int{0}",
            "fn bad(x:Ref)->Bool{x==1} fn main()->Int{0}",
            "fn main()->Ref{1}",
            "fn main()->Int{true}", "fn main()->Int{true+1}",
            "fn main()->Bool{1&&2}", "fn main()->Bool{1==true}",
            "fn main()->Bool{true<false}", "fn main()->Int{if 1{1}else{2}}",
            "fn main()->Int{if true{1}else{false}}",
            "fn main()->Int{let x:Int=true;x}", "fn main()->Int{while i:Int=true;false{i}}",
            "fn main()->Int{while i:Int=0;1{i}}", "fn main()->Int{while i:Int=0;false{true}}",
            "fn main()->Int{byte_len(1)}", "fn main()->Int{byte_at(bytes(0x),false)}",
            "fn main()->Bytes{byte_push(bytes(0x),false)}",
            "fn main()->Bytes{byte_concat(bytes(0x),1)}",
            "fn main()->Bytes{byte_slice(bytes(0x),true,1)}",
            "fn f(x:Int)->Int{x} fn main()->Int{f()}",
            "fn f(x:Int)->Int{x} fn main()->Int{f(false)}",
        ] {
            let a = compiler::check_source(source).err().expect("reference rejects");
            let b = compiler::check_source_with_bina_types_strict(source,&scanner,&parser,policy).err().expect("Bina rejects");
            assert_eq!(a,b,"{source}");
        }
    }
    let rejecting = TYPES.replace("actual == bytes(0x0000)", "false");
    assert_ne!(rejecting,TYPES);
    let changed = compiler::check_source(&rejecting)?;
    let source = "fn main()->Int{40+2}";
    assert!(compiler::check_source(source).is_ok());
    assert!(compiler::check_source_with_bina_types_strict(source,&scanner,&parser,&changed).is_err());
    assert!(compiler::check_source_with_bina_types_strict(source,&scanner,&parser,&parser).is_err());
    let prefix = TYPES.split("pub fn result_type(").next().unwrap();
    let legacy = compiler::check_source(prefix)?;
    assert_eq!(compiler::check_source_with_bina_types_strict(source,&scanner,&parser,&legacy).err().unwrap(), "Bina result type unavailable");
    let altered = format!("{prefix}pub fn result_type(rule:Int,actual:Bytes,expected:Bytes)->Int{{if rule == 5 {{1}} else {{if rule == 20 {{0}} else {{0-1}}}}}}");
    let changed = compiler::check_source(&altered)?;
    let source = "fn main()->Int{let x:Int=40+2;x}";
    assert_eq!(compiler::check_source_with_bina_types_strict(source,&scanner,&parser,&changed).err().unwrap(), "type error: variable initializer");
    let malformed = format!("{prefix}pub fn result_type(rule:Int,actual:Bytes,expected:Bytes)->Int{{255}}");
    let malformed = compiler::check_source(&malformed)?;
    assert_eq!(compiler::check_source_with_bina_types_strict(source,&scanner,&parser,&malformed).err().unwrap(), "invalid Bina result type");
    Ok(())
}

#[test]
fn three_generations_with_type_policy() -> Result<(), String> {
    let scan = scanner_source();
    let mut scanner = compiler::check_source(&scan)?;
    let mut parser = compiler::check_source(STREAM)?;
    let mut policy = compiler::check_source(TYPES)?;
    let ids_source = include_str!("../../../examples/bootstrap/canonical_ids.bina");
    let mut ids = compiler::check_source(ids_source)?;
    let writer_source = include_str!("../../../examples/bootstrap/package_writer.bina");
    let mut writer = compiler::check_source(writer_source)?;
    let mut previous = None;
    for generation in 1..=3 {
        let rebuild = |source: &str| -> Result<Vec<u8>, String> {
            let (checked, report, checks) = compiler::check_source_with_bina_types_strict(source, &scanner, &parser, &policy)?;
            assert!(report.no_reference_fallback() && report.no_reference_name_lookup());
            assert!(checks > 0);
            assert!(report.bina_result_types > 0);
            let actual = compiler::compile_package_with_bina_writer(&checked, &ids, &writer)?;
            assert_eq!(actual, compiler::compile_package(&checked)?);
            Ok(actual)
        };
        let next = (rebuild(&scan)?, rebuild(STREAM)?, rebuild(TYPES)?, rebuild(ids_source)?, rebuild(writer_source)?);
        if let Some(ref old) = previous { assert_eq!(old, &next, "generation {generation}"); }
        scanner = compiler::load_compiled_package(&next.0)?;
        parser = compiler::load_compiled_package(&next.1)?;
        policy = compiler::load_compiled_package(&next.2)?;
        ids = compiler::load_compiled_package(&next.3)?;
        writer = compiler::load_compiled_package(&next.4)?;
        previous = Some(next);
    }
    for (source, expected) in [
        (include_str!("../../../examples/order-system/order.bina"), Val::Int(5997)),
        (include_str!("../../../examples/mall/http.bina"), Val::Int(1)),
        ("fn main()->Int{40+2}", Val::Int(42)),
    ] {
        let (program, report, checks) = compiler::check_source_with_bina_types_strict(source, &scanner, &parser, &policy)?;
        assert!(report.no_reference_fallback() && report.no_reference_name_lookup());
        assert!(checks > 0);
            assert!(report.bina_result_types > 0);
        let package = compiler::compile_package_with_bina_writer(&program, &ids, &writer)?;
        assert_eq!(package, compiler::compile_package(&program)?);
        assert_eq!(compiler::load_compiled_package(&package)?.run()?, expected);
    }
    Ok(())
}

#[path = "support/lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;
