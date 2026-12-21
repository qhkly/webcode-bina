use binary_grammar_exp::compiler::{self, Bytes, Program, Val};
const WRITER: &str = include_str!("../../../examples/bootstrap/package_writer.bina");
const IDS: &str = include_str!("../../../examples/bootstrap/canonical_ids.bina");
fn record(p: &Program, kind: i64, data: &[u8]) -> Result<Vec<u8>, String> {
    match p.call_export("package_record", &[Val::Int(kind),Val::Bytes(Bytes::new(data)?)])? {
        Val::Bytes(v) => Ok(v.as_slice().to_vec()),
        _ => Err("expected Bytes".into()),
    }
}

#[test]
fn package_record_layout_and_boundaries() -> Result<(), String> {
    let p = compiler::check_source(WRITER)?;
    let restored = compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        assert_eq!(record(policy,0,&[0,0,0,1,0,0,0,2,0,0,0,3])?,b"BINAIR01\x01\x00\x00\x00\x02\x00\x00\x00\x03\x00\x00\x00");
        assert_eq!(record(policy,1,&u64::MAX.to_be_bytes())?,u64::MAX.to_le_bytes());
        assert_eq!(record(policy,2,b"a_1")?,b"\x03a_1");
        assert_eq!(record(policy,3,&[0,1,2])?,[2,0,1,2]);
        assert_eq!(record(policy,3,&[2])?,[0,2]);
        assert_eq!(record(policy,3,&[3,3])?,[1,3,3]);
        assert_eq!(record(policy,8,&[0,0,0,0,0,0,0,1,3])?,[2,1,0,0,0,0,0,0,0,3]);
        assert_eq!(record(policy,9,&[0,0,0,0,0,0,0,1,3,1])?,[3,1,0,0,0,0,0,0,0,3,1]);
        for n in [i64::MIN,-1,0,42,i64::MAX] {
            let mut expected = vec![0];
            expected.extend_from_slice(&n.to_le_bytes());
            assert_eq!(record(policy,4,&n.to_be_bytes())?,expected);
        }
        assert_eq!(record(policy,5,&[1])?,[1,1]);
        assert_eq!(record(policy,6,&65536u32.to_be_bytes())?,[7,0,0,1,0]);
        let large = vec![255;65536];
        assert_eq!(record(policy,7,&large)?,large);
        assert_eq!(record(policy,8,&[0,0,0,0,0,0,0,1,2])?,[2,1,0,0,0,0,0,0,0,2]);
        assert_eq!(record(policy,9,&[0,0,0,0,0,0,0,1,2,32])?,[3,1,0,0,0,0,0,0,0,2,32]);
        assert_eq!(record(policy,10,&1u64.to_be_bytes())?,[4,1,0,0,0,0,0,0,0]);
        assert_eq!(record(policy,14,&1u64.to_be_bytes())?,[9,1,0,0,0,0,0,0,0]);
        for op in 5..=18 { assert_eq!(record(policy,11,&[op])?,[5,op-5]); }
        for (k,tag) in [(12,6),(13,8),(15,10)] { assert_eq!(record(policy,k,&[])?,[tag]); }
        for (k,d) in [(0,&[0;11][..]),(1,&[0;8]),(2,b"0bad"),(2,b"a!"),(2,b""),(3,&[4]),(3,&[0;34]),(4,&[0;7]),(5,&[2]),(6,&[0;3]),(8,&[0;9]),(9,&[0,0,0,0,0,0,0,1,2,33]),(10,&[0;8]),(11,&[4]),(11,&[19]),(12,&[0]),(16,&[])] {
            assert!(record(policy,k,d)?.is_empty(),"kind {k}");
        }
        assert_eq!(record(policy,2,&vec![b'a';128])?.len(),129);
        assert!(record(policy,2,&vec![b'a';129])?.is_empty());
    }
    Ok(())
}

#[test]
fn bina_writer_generates_actual_executable_packages() -> Result<(), String> {
    let ids = compiler::check_source(IDS)?;
    let writer = compiler::check_source(WRITER)?;
    let restored = compiler::load_compiled_package(&compiler::compile_package(&writer)?)?;
    for policy in [&writer,&restored] {
        for source in [
            "fn main()->Int{-9223372036854775808}",
            "fn main()->Bool{true}",
            "fn main()->Bytes{bytes(0x)}",
            "fn main()->Int{let x:Int=4;let x:Int=x+1;x}",
            "fn f(x:Int)->Int{g(x)+1} fn g(y:Int)->Int{if y==0{0}else{f(y-1)}} fn main()->Int{f(4)}",
            "fn main()->Int{let x:Int=7;while x:Int=x;x<9{x+1}}",
            "fn main()->Bytes{byte_slice(byte_concat(bytes(0x01),bytes(0x0203)),1,3)}",
            IDS, WRITER,
            include_str!("../../../examples/order-system/reference-typed.bina"),
            include_str!("../../../examples/bootstrap/type_rules.bina"),
            include_str!("../../../examples/bootstrap/parser_stream.bina"),
            include_str!("../../../examples/bootstrap/graph_emit.bina"),
            include_str!("../../../examples/bootstrap/network_eval.bina"),
            include_str!("../../../examples/order-system/order.bina"),
            include_str!("../../../examples/mall/http.bina"),
            include_str!("../../../examples/bootstrap/graph_compile.bina"),
        ] {
            let program = compiler::check_source(source)?;
            let reference = compiler::compile_package(&program)?;
            let actual = compiler::compile_package_with_bina_writer(&program,&ids,policy)?;
            assert_eq!(actual,reference,"source {}", &source[..source.len().min(70)]);
            let reloaded = compiler::load_compiled_package(&actual)?;
            assert_eq!(compiler::compile_package_with_bina_writer(&reloaded,&ids,policy)?,reference);
        }
    }
    let altered = WRITER.replace("byte_concat(bytes(0x00),reverse(data))","if data == bytes(0x000000000000002a) { bytes(0x002b00000000000000) } else { byte_concat(bytes(0x00),reverse(data)) }");
    assert_ne!(altered,WRITER);
    let altered = compiler::check_source(&altered)?;
    let source = compiler::check_source("fn main()->Int{42}")?;
    let actual = compiler::compile_package_with_bina_writer(&source,&ids,&altered)?;
    assert_ne!(actual,compiler::compile_package(&source)?);
    assert_eq!(compiler::load_compiled_package(&actual)?.run()?,Val::Int(43));
    let malformed = compiler::check_source("pub fn package_record(k:Int,data:Bytes)->Bytes{bytes(0xff)} fn main()->Int{0}")?;
    assert!(compiler::compile_package_with_bina_writer(&source,&ids,&malformed).is_err());
    assert!(compiler::compile_package_with_bina_writer(&source,&ids,&ids).is_err());
    Ok(())
}

#[test]
fn bina_walk_controls_expression_order() -> Result<(), String> {
    let ids = compiler::check_source(IDS)?;
    let writer = compiler::check_source(WRITER)?;
    let original = compiler::check_source("fn main()->Int{40-2}")?;
    let reference = compiler::compile_package(&original)?;
    assert_eq!(compiler::compile_package_with_bina_writer(&original,&ids,&writer)?,reference);
    // Reverse the two immediate child handles, without changing any
    // instruction/operand encoding or the input program.
    let changed = WRITER.replace(
        "byte_concat(children,byte_slice(pending,4,byte_len(pending)))",
        "let next: Bytes = if byte_len(children) == 8 { byte_concat(byte_slice(children,4,8),byte_slice(children,0,4)) } else { children }; byte_concat(next,byte_slice(pending,4,byte_len(pending)))"
    );
    assert_ne!(changed,WRITER);
    let changed = compiler::check_source(&changed)?;
    let actual = compiler::compile_package_with_bina_writer(&original,&ids,&changed)?;
    assert_ne!(actual,reference);
    assert_eq!(compiler::load_compiled_package(&actual)?.run()?,Val::Int(-38));
    let missing = compiler::check_source(WRITER.split("pub fn package_walk(").next().unwrap())?;
    assert_eq!(compiler::compile_package_with_bina_writer(&original,&ids,&missing).unwrap_err(),"Bina package traversal unavailable");
    let invalid = WRITER.replace(
        "byte_concat(children,byte_slice(pending,4,byte_len(pending)))",
        "if byte_len(children) == 8 { byte_concat(byte_slice(children,0,4),byte_slice(children,0,4)) } else { byte_concat(children,byte_slice(pending,4,byte_len(pending))) }"
    );
    let invalid = compiler::check_source(&invalid)?;
    assert_eq!(compiler::compile_package_with_bina_writer(&original,&ids,&invalid).unwrap_err(),"invalid or repeated Bina traversal identity");
    let truncated = compiler::check_source(&WRITER.replace("byte_concat(children,byte_slice(pending,4,byte_len(pending)))","bytes(0x)"))?;
    assert_eq!(compiler::compile_package_with_bina_writer(&original,&ids,&truncated).unwrap_err(),"invalid Bina traversal state");
    let deep = format!("fn main()->Int{{{}}}",vec!["1";100].join("+"));
    let deep = compiler::check_source(&deep)?;
    assert_eq!(compiler::compile_package_with_bina_writer(&deep,&ids,&writer)?,compiler::compile_package(&deep)?);
    Ok(())
}

#[test]
fn package_batch_matches_records_and_rejects_malformed_frames() -> Result<(), String> {
    let policy = compiler::check_source(WRITER)?;
    let batch = |data: &[u8]| -> Result<Vec<u8>, String> {
        match policy.call_export("package_batch", &[Val::Bytes(Bytes::new(data)?)])? {
            Val::Bytes(v) => Ok(v.as_slice().to_vec()),
            _ => Err("expected Bytes".into()),
        }
    };
    assert_eq!(batch(&[])?, vec![1]);
    let mut input = Vec::new();
    let mut expected = vec![1];
    for (kind, payload) in [(0, vec![0;12]), (2, b"answer".to_vec()), (4, 42i64.to_be_bytes().to_vec()), (7, vec![]), (12, vec![])] {
        input.push(kind as u8);
        input.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        input.extend_from_slice(&payload);
        expected.extend(record(&policy, kind, &payload)?);
    }
    assert_eq!(batch(&input)?, expected);
    for invalid in [vec![7], vec![7,0,1], vec![16,0,0], vec![1,0,0], vec![7;257]] {
        assert!(batch(&invalid)?.is_empty());
    }
    let mut boundary = vec![7,0,253];
    boundary.extend(vec![0x5a;253]);
    let mut expected = vec![1];
    expected.extend(vec![0x5a;253]);
    assert_eq!(batch(&boundary)?, expected);
    boundary.push(0);
    assert!(batch(&boundary)?.is_empty());

    let ids = compiler::check_source(IDS)?;
    let legacy = compiler::check_source(WRITER.split("pub fn package_batch(").next().unwrap())?;
    // Construct a valid large literal through the checked binary decoder:
    // the source lexer limits identifier-like hex tokens to 64 characters.
    let small = compiler::check_source("fn main()->Bytes{bytes(0xab)}")?;
    let mut reference = compiler::compile_package(&small)?;
    assert!(reference.ends_with(&[7,1,0,0,0,0xab]));
    reference.truncate(reference.len()-5);
    reference.extend_from_slice(&1024u32.to_le_bytes());
    reference.extend(vec![0xab;1024]);
    let program = compiler::load_compiled_package(&reference)?;
    assert_eq!(compiler::compile_package(&program)?,reference);
    assert_eq!(compiler::compile_package_with_bina_writer(&program,&ids,&policy)?,reference);
    assert_eq!(compiler::compile_package_with_bina_writer(&program,&ids,&legacy)?,reference);
    Ok(())
}
