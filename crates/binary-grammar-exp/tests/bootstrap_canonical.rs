use binary_grammar_exp::compiler::{self, Bytes, Program, Val};

const IDS: &str = include_str!("../../../examples/bootstrap/canonical_ids.bina");
fn bytes(data: &[u8]) -> Val { Val::Bytes(Bytes::new(data).unwrap()) }
fn step(p: &Program, kind: i64, old: u64, state: &[u8]) -> Result<Vec<u8>, String> {
    match p.call_export("canonical_step", &[Val::Int(kind), bytes(&old.to_le_bytes()), bytes(state)])? {
        Val::Bytes(v) => Ok(v.as_slice().to_vec()),
        _ => Err("expected Bytes".into()),
    }
}
fn mapped(reply: &[u8]) -> u64 { u64::from_le_bytes(reply[..8].try_into().unwrap()) }

#[test]
fn identity_scope_state_and_carry() -> Result<(), String> {
    let p = compiler::check_source(IDS)?;
    let restored = compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        let initial = 1u64.to_le_bytes();
        let outer = step(policy,0,u64::MAX,&initial)?;
        assert_eq!(mapped(&outer),1);
        let inner = step(policy,0,3,&outer[8..])?;
        assert_eq!(mapped(&inner),2);
        assert_eq!(mapped(&step(policy,1,u64::MAX,&inner[8..])?),1);
        assert_eq!(mapped(&step(policy,1,3,&inner[8..])?),2);
        assert!(step(policy,0,3,&inner[8..])?.is_empty());
        assert!(step(policy,2,u64::MAX,&inner[8..])?.is_empty());
        let pop = step(policy,2,3,&inner[8..])?;
        assert_eq!(mapped(&pop),2);
        assert!(step(policy,1,3,&pop[8..])?.is_empty());
        let next = step(policy,0,3,&pop[8..])?;
        assert_eq!(mapped(&next),3);
        let carry = step(policy,0,9,&65535u64.to_le_bytes())?;
        assert_eq!(mapped(&carry),65535);
        assert_eq!(mapped(&step(policy,0,10,&carry[8..])?),65536);
        for bad in [&[][..], &[0;8], &[1;9], &[1;23]] {
            assert!(step(policy,0,1,bad)?.is_empty());
        }
        assert!(step(policy,0,0,&initial)?.is_empty());
        assert!(step(policy,0,1,&u64::MAX.to_le_bytes())?.is_empty());
        assert!(step(policy,99,1,&initial)?.is_empty());
    }
    Ok(())
}

#[test]
fn canonical_identity_policy_controls_real_packages() -> Result<(), String> {
    let p = compiler::check_source(IDS)?;
    let restored = compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        for source in [
            "fn main()->Int{let x:Int=4;let x:Int=x+1;x}",
            "fn f(x:Int)->Int{g(x)+1} fn g(y:Int)->Int{if y==0{0}else{f(y-1)}} fn main()->Int{f(4)}",
            "fn main()->Int{let x:Int=7;while x:Int=x;x<9{x+1}}",
            "fn main()->Bytes{byte_slice(byte_concat(bytes(0x01),bytes(0x0203)),1,3)}",
            IDS,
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
            let actual = compiler::compile_package_with_bina_ids(&program,policy)?;
            assert_eq!(actual,reference,"package differs for source {}", &source[..source.len().min(80)]);
            let reloaded = compiler::load_compiled_package(&actual)?;
            assert_eq!(compiler::compile_package_with_bina_ids(&reloaded,policy)?,reference);
        }
    }
    // A different allocator changes real private identities rather than
    // merely returning bytes subsequently discarded by the host.
    let changed = compiler::check_source(&IDS.replace("byte_at(id,pos)+1", "byte_at(id,pos)+2"))?;
    let source = "fn f(x:Int)->Int{let y:Int=x+1;y} fn g(x:Int)->Int{f(x)} fn main()->Int{let a:Int=40;let b:Int=2;g(a+b)}";
    let program = compiler::check_source(source)?;
    let reference = compiler::compile_package(&program)?;
    let actual = compiler::compile_package_with_bina_ids(&program,&changed)?;
    assert_ne!(reference,actual);
    assert_eq!(compiler::load_compiled_package(&actual)?.run()?,Val::Int(43));
    let missing = compiler::check_source("fn main()->Int{0}")?;
    assert!(compiler::compile_package_with_bina_ids(&program,&missing).is_err());
    let malformed = compiler::check_source("pub fn canonical_step(k:Int,o:Bytes,s:Bytes)->Bytes{bytes(0x01)} fn main()->Int{0}")?;
    assert!(compiler::compile_package_with_bina_ids(&program,&malformed).is_err());
    Ok(())
}
