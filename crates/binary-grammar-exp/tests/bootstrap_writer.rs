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
        for (k,d) in [(0,&[0;11][..]),(1,&[0;8]),(2,b"0bad"),(2,b"a!"),(2,b""),(3,&[3]),(3,&[0;34]),(4,&[0;7]),(5,&[2]),(6,&[0;3]),(8,&[0;9]),(9,&[0,0,0,0,0,0,0,1,2,33]),(10,&[0;8]),(11,&[4]),(11,&[19]),(12,&[0]),(16,&[])] {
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
