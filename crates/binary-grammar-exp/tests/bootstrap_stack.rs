use binary_grammar_exp::compiler::{
    check_source, compile_package, load_compiled_package, source_to_graph,
    source_to_graph_with_bina_audit, check_source_with_bina_strict, Bytes, Val,
};

fn bytes(v: &[u8]) -> Val { Val::Bytes(Bytes::new(v).unwrap()) }
fn stack_parser() -> binary_grammar_exp::compiler::Program {
    let source = include_str!("../../../examples/bootstrap/parser_stack.bina");
    let signatures = include_str!("../../../examples/bootstrap/parser_expression.bina");
    let offset = signatures.find("fn signature_params(").unwrap();
    check_source(&format!("{source}\n{}", &signatures[offset..])).unwrap()
}

#[test]
fn byte_slice_roundtrip_and_bounds() {
    let p = check_source("pub fn slice(b:Bytes,s:Int,e:Int)->Bytes{byte_slice(b,s,e)} fn main()->Int{byte_len(byte_slice(bytes(0x010203),1,3))}").unwrap();
    let restored = load_compiled_package(&compile_package(&p).unwrap()).unwrap();
    for p in [&p,&restored] {
        for (s,e,v) in [(0,4,&[1,2,3,4][..]),(1,3,&[2,3][..]),(4,4,&[][..]),(0,0,&[][..])] {
            assert_eq!(p.call_export("slice",&[bytes(&[1,2,3,4]),Val::Int(s),Val::Int(e)]).unwrap(),bytes(v));
        }
        for (s,e) in [(-1,1),(0,5),(3,2),(0,i64::MAX)] {
            assert_eq!(p.call_export("slice",&[bytes(&[1,2,3,4]),Val::Int(s),Val::Int(e)]).unwrap_err(),"byte slice out of bounds");
        }
        assert_eq!(p.run().unwrap(),Val::Int(2));
    }
    for src in ["fn main()->Bytes{byte_slice(1,0,0)}","fn main()->Bytes{byte_slice(bytes(0x),false,0)}","fn main()->Bytes{byte_slice(bytes(0x),0,true)}"] {
        assert!(check_source(src).is_err(),"{src}");
    }
}

#[test]
fn explicit_stack_emits_real_postfix_without_recursive_traversal() {
    let p = stack_parser();
    let restored = load_compiled_package(&compile_package(&p).unwrap()).unwrap();
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!("{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let chain = (1..=32).map(|i|i.to_string()).collect::<Vec<_>>().join("+");
    let nested = format!("{}1{}", "(".repeat(31), ")".repeat(31));
    let mut expect = vec![0,0];
    for i in 1..32u8 { expect.extend([0,2*i,0,2*i-1]); }
    let tokens = std::iter::repeat("L").take(32).collect::<Vec<_>>().join("+");
    for parser in [&p,&restored] {
        assert_eq!(parser.call_export("parse_expression_v5",&[bytes(tokens.as_bytes())]).unwrap(),bytes(&expect));
        for input in [b"L+".as_slice(),b"LL",b"()",b"(L",b"L)",b"L(L)",b"L+*L"] {
            assert_eq!(parser.call_export("parse_expression_v5",&[bytes(input)]).unwrap(),bytes(&[]),"{input:?}");
        }
        for expr in [&chain,&nested,&"2+3*4-5".to_owned(),&"-(1)".to_owned(),&"-2*-3+4".to_owned()] {
            let text=format!("fn main()->Int{{{expr}}}");
            if expr.as_str()=="-(1)" {
                assert!(source_to_graph_with_bina_audit(&text,&scanner,parser,true).is_err());
                continue;
            }
            let (graph,report)=source_to_graph_with_bina_audit(&text,&scanner,parser,true).unwrap();
            assert!(report.no_reference_fallback(),"{text}");
            assert_eq!(graph,source_to_graph(&text).unwrap(),"{text}");
            let a=check_source(&text).unwrap();
            let b=check_source_with_bina_strict(&text,&scanner,parser).unwrap();
            assert_eq!(compile_package(&a).unwrap(),compile_package(&b).unwrap());
            assert_eq!(a.run(),b.run());
        }
        for text in ["fn main()->Bool{1+2*3==7 && true || false}","fn f(x:Int)->Int{x*3+1} fn main()->Int{0}"] {
            let (graph,report)=source_to_graph_with_bina_audit(text,&scanner,parser,true).unwrap();
            assert!(report.no_reference_fallback());
            assert_eq!(graph,source_to_graph(text).unwrap());
        }
    }
}

#[test]
fn bina_reads_stack_parser_source_without_reference_fallback() {
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let scanner = check_source(&format!("{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens(),
    )).unwrap();
    let parser = check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let source = include_str!("../../../examples/bootstrap/parser_stack.bina");
    for text in ["fn main()->Bytes{byte_slice(bytes(0x010203),1,3)}", source] {
        let (graph, report) = source_to_graph_with_bina_audit(text, &scanner, &parser, true).unwrap();
        assert!(report.no_reference_fallback());
        assert_eq!(graph, source_to_graph(text).unwrap());
        let checked = check_source_with_bina_strict(text, &scanner, &parser).unwrap();
        let package = compile_package(&checked).unwrap();
        assert_eq!(package, compile_package(&check_source(text).unwrap()).unwrap());
        let restored = load_compiled_package(&package).unwrap();
        if text == source {
            assert_eq!(restored.call_export("parse_expression_v5", &[bytes(b"L+L*L")]).unwrap(),
                       bytes(&[0,0,0,2,0,4,0,3,0,1]));
        }
    }
    for bad in ["byte_slice(bytes(0x),0)", "byte_slice(bytes(0x),0,0,0)"] {
        let text = format!("fn main()->Bytes{{{bad}}}");
        assert!(source_to_graph_with_bina_audit(&text, &scanner, &parser, true).is_err());
    }
}

#[path = "support/lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;
