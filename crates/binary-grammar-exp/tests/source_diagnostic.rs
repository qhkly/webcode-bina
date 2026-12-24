use binary_grammar_exp::compiler::{check_source, check_source_diagnostic, Ty, Val};

fn error(source: &str, phase: &str, text: Option<&str>) {
    let ordinary = check_source(source).err().expect("source must fail");
    let diag = check_source_diagnostic(source)
        .err()
        .expect("source must fail");
    assert_eq!(ordinary, diag.message);
    assert_eq!(phase, diag.phase);
    match text {
        Some(expected) => {
            let span = diag.span.expect("proven source range");
            assert_eq!(&source[span.start_byte..span.end_byte], expected);
        }
        None => assert!(diag.span.is_none()),
    }
}

#[test]
fn lexical_spans_are_utf8_bytes_and_unicode_scalar_columns() {
    let source = "fn main()->Int {\r\n  let name:Bytes=\"茶😀\"; @\r\n}";
    error(source, "lexical", Some("@"));
    let span = check_source_diagnostic(source).err().unwrap().span.unwrap();
    let offset = source.find('@').unwrap();
    assert_eq!((span.start_byte, span.end_byte), (offset, offset + 1));
    assert_eq!((span.start_line, span.end_line), (2, 2));
    let column = source
        .split('\n')
        .nth(1)
        .unwrap()
        .split('@')
        .next()
        .unwrap()
        .chars()
        .count()
        + 1;
    assert_eq!((span.start_column, span.end_column), (column, column + 1));
    error("fn main()->Int { 雪 }", "lexical", Some("雪"));
    error("fn main()->Bytes { \"broken", "lexical", Some("\"broken"));
}

#[test]
fn syntax_spans_are_actual_tokens_or_consumed_expressions() {
    error("fn main()->Int { let n:Int=; n }", "syntax", Some(";"));
    error("fn main()->Int { let n:Int=1 n }", "syntax", Some("n"));
    error(
        "fn main()->Int { 1+nonexistent(2) }",
        "syntax",
        Some("nonexistent(2)"),
    );
    error("fn helper()->Int { 42 }", "syntax", None);
    let source = "fn main()->Int { 42\n";
    error(source, "syntax", Some(""));
    let span = check_source_diagnostic(source).err().unwrap().span.unwrap();
    assert_eq!(
        (span.start_byte, span.end_byte),
        (source.len(), source.len())
    );
    assert_eq!((span.start_line, span.start_column), (2, 1));
}

#[test]
fn type_spans_come_from_lowered_expression_identity() {
    let source = "fn main()->Int {\n    let n:Int=true;\n    n\n}";
    error(source, "type", Some("true"));
    let span = check_source_diagnostic(source).err().unwrap().span.unwrap();
    assert_eq!((span.start_byte, span.end_byte), (31, 35));
    assert_eq!(
        (
            span.start_line,
            span.start_column,
            span.end_line,
            span.end_column
        ),
        (2, 15, 2, 19)
    );
    error("fn main()->Int { true }", "type", Some("true"));
    error("fn main()->Int { true+1+2 }", "type", Some("true+1"));
}

#[test]
fn diagnostic_check_matches_checked_program_and_locally_typed_imports() {
    let source = "fn main()->Int { let n:Int=6; twice(n)*7 } fn twice(x:Int)->Int { x+x }";
    let a = check_source(source).unwrap();
    let b = check_source_diagnostic(source).unwrap();
    assert_eq!(a.ty(), b.ty());
    assert_eq!(a.run().unwrap(), b.run().unwrap());
    assert_eq!(b.run().unwrap(), Val::Int(84));
    let host = check_source_diagnostic(include_str!(
        "../../../examples/order-system/reference-mall-reserve.bina"
    ))
    .unwrap();
    assert_eq!(host.ty(), Ty::Int);
    assert_eq!(host.imports().len(), 8);
    assert!(host.run().is_err());
}
