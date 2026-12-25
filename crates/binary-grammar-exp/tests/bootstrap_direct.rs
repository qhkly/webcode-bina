#[path="support/native_arm64.rs"]
mod native_arm64_acceptance;
use binary_grammar_exp::{
    compiler::{self, Bytes, Program, Val},
    packages::{PackageLock, PackageStore},
    persist,
};
use binary_storage::Store;
use std::path::PathBuf;
fn scanner_source() -> String {
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    format!("{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens())
}
const COMPILER_DEPS: &str = "root app driver\ndep driver lexer lexer\ndep driver assemble assemble\ndep assemble output output\ndep driver functions functions\ndep functions syntax syntax\ndep functions lowering lowering\ndep driver globals globals\ndep driver index index\ndep index syntax syntax\ndep driver syntax syntax\ndep driver lowering lowering\ndep driver module module\ndep module syntax syntax\ndep module declarations declarations\ndep declarations syntax syntax\ndep module lowering lowering\ndep module output output\ndep module exports exports\ndep exports output output\ndep lowering types types\ndep lowering output output\ndep lowering calls calls\ndep calls output output\n";
fn compiler_sources() -> Vec<(&'static str,String)> {
    vec![
        ("lexer", scanner_source()),
        ("syntax",include_str!("../../../examples/bootstrap/parser_stream.bina").to_owned()),
        ("types",include_str!("../../../examples/bootstrap/type_rules.bina").to_owned()),
        ("output",include_str!("../../../examples/bootstrap/package_writer.bina").to_owned()),
        ("calls",include_str!("../../../examples/bootstrap/compile_calls.bina").to_owned()),
        ("lowering",include_str!("../../../examples/bootstrap/compile_lower.bina").to_owned()),
        ("exports",include_str!("../../../examples/bootstrap/compile_exports.bina").to_owned()),
        ("declarations",include_str!("../../../examples/bootstrap/compile_declarations.bina").to_owned()),
        ("module",include_str!("../../../examples/bootstrap/compile_module.bina").to_owned()),
        ("index",include_str!("../../../examples/bootstrap/compile_index.bina").to_owned()),
        ("globals",include_str!("../../../examples/bootstrap/compile_globals.bina").to_owned()),
        ("functions",include_str!("../../../examples/bootstrap/compile_function.bina").to_owned()),
        ("assemble",include_str!("../../../examples/bootstrap/compile_assemble.bina").to_owned()),
        ("driver",include_str!("../../../examples/bootstrap/compile_body.bina").to_owned()),
    ]
}
fn linked() -> (Program, PathBuf) {
    let dir=std::env::temp_dir().join(format!("bina-direct-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut store=PackageStore::open(&dir.join("cache")).unwrap();
    let mut spec=String::from("BINA-LOCK 1\n");
    for (name,src) in compiler_sources() {
        let path=dir.join(format!("{name}.bnet"));
        let graph=compiler::source_to_graph(&src).unwrap_or_else(|e|panic!("{name}: {e}"));
        let w=compiler::parse_graph(&graph).unwrap();
        let mut s=Store::in_memory();
        persist::install(&mut s,&w).unwrap();
        s.save_final_state(&path).unwrap();
        let hash=store.publish(&path).unwrap();
        spec.push_str(&format!("package {name} {name} 1.0.0 {hash}\n"));
    }
    spec.push_str(COMPILER_DEPS);
    let lock=PackageLock::parse(&spec).unwrap();
    std::fs::write(dir.join("bina.lock"),lock.encode().unwrap()).unwrap();
    let program=store.link(&lock,None,"app").unwrap();
    (program,dir)
}
fn direct(p:&Program,src:&str,ty:i64)->Result<Vec<u8>,String> {
    match p.call_export("compile_body",&[Val::Bytes(Bytes::new(src.as_bytes())?),Val::Int(ty)])? {
        Val::Bytes(v)=>Ok(v.as_slice().to_vec()),
        _=>Err("expected Bytes".into()),
    }
}
fn direct_source(p:&Program,src:&str)->Result<Vec<u8>,String> {
    match p.call_export("compile_source",&[Val::Bytes(Bytes::new(src.as_bytes())?)])? {
        Val::Bytes(v)=>Ok(v.as_slice().to_vec()),
        _=>Err("expected Bytes".into()),
    }
}
#[test]
fn direct_bina_compiler_emits_executable_checked_bodies() -> Result<(),String> {
    let (p,dir)=linked();
    let restored=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        for (body,ty,expected) in [
            ("40+2",0,Val::Int(42)),
            ("2+3*4",0,Val::Int(14)),
            ("(2+3)*4",0,Val::Int(20)),
            ("-2*-3+4",0,Val::Int(10)),
            (" 40 - 2\n",0,Val::Int(38)),
            ("if true { 1 } else { 2 }",0,Val::Int(1)),
            ("1<2 && 3>=2 || false",1,Val::Bool(true)),
            ("if 1==2 {false}else{true}",1,Val::Bool(true)),
            ("9223372036854775807",0,Val::Int(i64::MAX)),
            ("-9223372036854775808",0,Val::Int(i64::MIN)),
        ] {
            let a=direct(policy,body,ty).map_err(|e|format!("{body}: {e}"))?;
            assert!(!a.is_empty(),"{body}");
            let source=format!("fn main()->{}{{{body}}}",if ty==0{"Int"}else{"Bool"});
            let reference=compiler::check_source(&source)?;
            assert_eq!(a,compiler::compile_package(&reference)?,"{body}");
            assert_eq!(direct_source(policy,&source)?,a,"complete source: {source}");
            assert_eq!(compiler::load_compiled_package(&a)?.run()?,expected,"{body}");
        }
        for op in ["+", "-", "*"] {
            let source = format!("fn main()->Int{{7{op}3}}");
            assert_eq!(direct_source(policy,&source)?,compiler::compile_package(&compiler::check_source(&source)?)?);
        }
        for op in ["==", "!=", "<", "<=", ">", ">="] {
            let source = format!("fn main()->Bool{{7{op}3}}");
            assert_eq!(direct_source(policy,&source)?,compiler::compile_package(&compiler::check_source(&source)?)?);
        }
        for op in ["==", "!=", "&&", "||"] {
            let source = format!("fn main()->Bool{{true{op}false}}");
            assert_eq!(direct_source(policy,&source)?,compiler::compile_package(&compiler::check_source(&source)?)?);
        }
        for source in [
            "fn main()->Int{if true{if false{1}else{2}}else{3}}",
            "fn main()->Bool{false&&(9223372036854775807+1==0)}",
            "fn main()->Int{-0}",
        ] {
            let package=direct_source(policy,source)?;
            let reference=compiler::check_source(source)?;
            assert_eq!(package,compiler::compile_package(&reference)?);
            assert_eq!(compiler::load_compiled_package(&package)?.run(),reference.run());
        }
        for (body,ty) in [
            ("",0),("1+",0),("true+1",0),("true",0),("1",1),("1&&2",1),
            ("if 1{1}else{2}",0),("if true{1}else{false}",0),("1 2",0),
            ("9223372036854775808",0),("-9223372036854775809",0),
            ("18446744073709551616",0),("let x:Int=x;x",0),
        ] {
            assert!(direct(policy,body,ty).map_err(|e|format!("{body}: {e}"))?.is_empty(),"{body}");
        }
        let source = "  fn main ( ) -> Int { if false { 5 } else { 40 + 2 } } \n";
        let package = direct_source(policy,source)?;
        assert_eq!(package,compiler::compile_package(&compiler::check_source(source)?)?);
        assert_eq!(compiler::load_compiled_package(&package)?.run()?,Val::Int(42));
        for bad in ["fn x()->Int{1}", "fn main()->Bytes{1}", "fn main(x:Int)->Int{1}",
            "fn main()->Int{1} 2", "fn main()->Int{1", "fn main()->Int{}",
            "fn main()->Bool{1}", "fn main()->Int{let x:Int=true;x}", "fn main()->Int{1}}"] {
            assert!(direct_source(policy,bad)?.is_empty(),"{bad}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn native_direct_compiler_runs_without_source_or_package_store() -> Result<(),String> {
    use std::process::Command;
    let (p,dir)=linked();
    let expected=compiler::compile_package(&compiler::check_source("import lib.get()->Bytes; pub fn grow(b:Bytes)->Bytes{while n:Bytes=b;byte_len(n)<4{byte_push(n,255)}} fn main()->Bytes{grow(lib.get())}")?)?;
    let exe=dir.join(format!("compiler{}",std::env::consts::EXE_SUFFIX));
    let cache=dir.join("cache");
    let lock=dir.join("bina.lock");
    let build=Command::new(env!("CARGO_BIN_EXE_bina"))
        .arg("package-build-linked").arg(&cache).arg(&lock).arg("app").arg(&exe)
        .output().unwrap();
    assert!(build.status.success(),"{}",String::from_utf8_lossy(&build.stderr));
    drop(p);
    std::fs::remove_dir_all(cache).unwrap();
    std::fs::remove_file(lock).unwrap();
    for name in ["lexer","syntax","types","output","calls","lowering","exports","declarations","module","index","globals","functions","assemble","driver"] {
        std::fs::remove_file(dir.join(format!("{name}.bnet"))).unwrap();
    }
    let run=Command::new(&exe).current_dir(&dir).output().unwrap();
    assert!(run.status.success(),"{}",String::from_utf8_lossy(&run.stderr));
    let expected_display=Val::Bytes(Bytes::new(&expected)?).to_string();
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(),expected_display);
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn direct_lexical_scope_and_loops() -> Result<(),String> {
    let (p,dir)=linked();
    let restored=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        for (source,expected) in [
            ("fn main()->Int{let x:Int=1;x}",Val::Int(1)),
            ("fn main()->Int{let x:Int=4;let x:Int=x+1;x}",Val::Int(5)),
            ("fn main()->Int{let x:Int=3;(let x:Int=x+1;x)+x}",Val::Int(7)),
            ("fn main()->Int{let left:Int=3;let right:Int=8;left-right}",Val::Int(-5)),
            ("fn main()->Bool{let b:Bool=true;b&&false}",Val::Bool(false)),
            ("fn main()->Int{while x:Int=0;x<10{x+1}}",Val::Int(10)),
            ("fn main()->Int{let x:Int=7;while x:Int=x;x<9{x+1}}",Val::Int(9)),
            ("fn main()->Int{let x:Int=1;let y:Int=while i:Int=x;i<4{i+1};x+y}",Val::Int(5)),
            ("fn main()->Int{while x:Int=0;x<3{let y:Int=x+1;y}}",Val::Int(3)),
            ("fn main()->Int{if true{let x:Int=2;x}else{let x:Int=3;x}}",Val::Int(2)),
            ("fn main()->Bool{while x:Bool=true;x{false}}",Val::Bool(false)),
            ("fn main()->Int{while x:Int=4;false{x+1}}",Val::Int(4)),
            ("fn main()->Int{let x:Int=let y:Int=2;y+1;x}",Val::Int(3)),
            ("fn main()->Int{let x:Int=3;(let y:Int=x;y)+(let z:Int=x;z)}",Val::Int(6)),
            ("fn main()->Int{while i:Int=0;i<2{while j:Int=i;j<2{j+1}}}",Val::Int(2)),

        ] {
            let actual=direct_source(policy,source).map_err(|e|format!("{source}: {e}"))?;
            let reference=compiler::check_source(source)?;
            assert_eq!(actual,compiler::compile_package(&reference)?,"{source}");
            assert_eq!(compiler::load_compiled_package(&actual)?.run()?,expected);
        }
        for source in [
            "fn main()->Int{let x:Int=x;x}", "fn main()->Int{let x:Int=true;x}",
            "fn main()->Int{(let x:Int=1;x)+x}", "fn main()->Int{let x:Int=1;xx}",
            "fn main()->Int{while x:Int=0;1{x+1}}",
            "fn main()->Int{while x:Int=0;false{true}}",
            "fn main()->Int{while x:Int=true;false{x}}",
        ] {
            assert!(direct_source(policy,source)?.is_empty(),"{source}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn direct_bytes_and_intrinsics() -> Result<(),String> {
    let (p,dir)=linked();
    let restored=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        for source in [
            "fn main()->Bytes{bytes(0x)}",
            "fn main()->Bytes{bytes(0x00ff7f)}",
            "fn main()->Bytes{bytes(0xe4b8ade69687)}",
            "fn main()->Int{byte_len(bytes(0x00ff))}",
            "fn main()->Int{byte_at(bytes(0x00ff),1)}",
            "fn main()->Bytes{byte_concat(bytes(0x01),bytes(0x02))}",
            "fn main()->Bytes{byte_push(bytes(0x00),255)}",
            "fn main()->Bytes{byte_slice(bytes(0x00010203),1,3)}",
            "fn main()->Bytes{byte_slice(bytes(0x00),1,1)}",
            "fn main()->Bool{bytes(0x00)==bytes(0x00)}",
            "fn main()->Bool{bytes(0x00)!=bytes(0x01)}",
            "fn main()->Bytes{let b:Bytes=bytes(0x01);byte_push(b,2)}",
            "fn main()->Bytes{while b:Bytes=bytes(0x);byte_len(b)<4{byte_push(b,255)}}",
            "fn main()->Bytes{if false{bytes(0x01)}else{bytes(0x02)}}",
            "fn main()->Bytes{byte_slice(byte_concat(bytes(0x01),bytes(0x02)),0,1)}",
            "fn main()->Int{byte_at(byte_slice(bytes(0x0102),1,2),0)}",
            "fn main()->Bytes{byte_concat(bytes(0x01),byte_slice(bytes(0x0203),0,1))}",
            "fn main()->Bytes{byte_slice(bytes(0x0102),0,byte_len(bytes(0x01)))}",
            "fn main()->Bytes{byte_slice(bytes(0x01),0,2)}",
            "fn main()->Int{byte_at(bytes(0x),0)}",
            "fn main()->Bytes{byte_push(bytes(0x),256)}",
            "fn main()->Bool{false&&byte_at(bytes(0x),0)==0}",
        ] {
            let actual=direct_source(policy,source).map_err(|e|format!("{source}: {e}"))?;
            let reference=compiler::check_source(source).map_err(|e|format!("{source}: seed: {e}"))?;
            assert_eq!(actual,compiler::compile_package(&reference)?,"{source}");
            assert_eq!(compiler::load_compiled_package(&actual)?.run(),reference.run(),"{source}");
        }
        for source in [
            "fn main()->Bytes{bytes(0x0)}",
            "fn main()->Bytes{bytes(0xGG)}",
            "fn main()->Bytes{bytes(0xFF)}",
            "fn main()->Bytes{bytes(123)}",
            "fn main()->Int{byte_len(1)}",
            "fn main()->Int{byte_at(bytes(0x01),true)}",
            "fn main()->Bytes{byte_concat(bytes(0x),1)}",
            "fn main()->Bytes{byte_push(bytes(0x),false)}",
            "fn main()->Bytes{byte_slice(bytes(0x),0)}",
            "fn main()->Bytes{byte_slice(bytes(0x),0,0,0)}",
            "fn main()->Bytes{byte_slice(bytes(0x0102),0,1,)}",
            "fn main()->Bytes{byte_slice(bytes(0x),true,0)}",
            "fn main()->Bytes{byte_slice()}",
            "fn main()->Bytes{let b:Bytes=1;b}",
            "fn main()->Bytes{while b:Bytes=bytes(0x);true{1}}",
            "fn main()->Int{bytes(0x)}",
        ] {
            assert!(compiler::check_source(source).is_err(), "seed accepted {source}");
            assert!(direct_source(policy,source)?.is_empty(),"{source}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn direct_module_functions_and_calls() -> Result<(),String> {
    let (p,dir)=linked();
    let restored=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        for source in [
            "fn f()->Int{42} fn main()->Int{f()}",
            "fn main()->Int{f(40,2)} fn f(x:Int,y:Int)->Int{x+y}",
            "fn z()->Int{1} fn a()->Int{2} fn main()->Int{z()-a()}",
            "fn f(x:Int)->Int{x+1} fn main()->Int{f(f(40))}",
            "fn f(x:Bytes)->Int{byte_len(x)} fn main()->Int{f(bytes(0x0102))}",
            "fn f(x:Bool)->Bool{x==false} fn main()->Bool{f(false)}",
            "fn f(x:Int)->Int{let x:Int=x+1;x} fn main()->Int{f(41)}",
            "fn f(x:Int)->Int{if x==0{1}else{x*f(x-1)}} fn main()->Int{f(5)}",
            "fn f(x:Int)->Int{g(x)} fn g(x:Int)->Int{x+1} fn main()->Int{f(41)}",
            "fn f(x:Int,y:Int)->Int{x-y} fn main()->Int{f(40,2)}",
            "fn f(x:Int,)->Int{x} fn main()->Int{f(2,)}",
            "fn f(x:Int)->Int{x} fn main()->Int{f(let a:Int=2;a)}",
        ] {
            let actual=direct_source(policy,source).map_err(|e|format!("{source}: {e}"))?;
            let reference=compiler::check_source(source).map_err(|e|format!("{source}: seed: {e}"))?;
            assert_eq!(actual,compiler::compile_package(&reference)?,"{source}");
            assert_eq!(compiler::load_compiled_package(&actual)?.run(),reference.run(),"{source}");
        }
        for source in [
            "fn f()->Int{1}",
            "fn main()->Int{1} fn main()->Int{2}",
            "fn f()->Int{1} fn f()->Int{2} fn main()->Int{f()}",
            "fn f(x:Int,x:Int)->Int{x} fn main()->Int{f(1,2)}",
            "fn f(x:Int)->Int{x} fn main()->Int{f()}",
            "fn f(x:Int)->Int{x} fn main()->Int{f(1,2)}",
            "fn f(x:Int)->Int{x} fn main()->Int{f(false)}",
            "fn f()->Int{true} fn main()->Int{1}",
            "fn main()->Int{unknown()}",
            "fn main()->Int{main()}",
            "fn f()->Int{x} fn main()->Int{1}",
        ] {
            assert!(compiler::check_source(source).is_err(),"seed accepted {source}");
            assert!(direct_source(policy,source)?.is_empty(),"{source}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn direct_exports_match_seed_and_execute() -> Result<(),String> {
    let (p,dir)=linked();
    let restored=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        for source in [
            "pub fn add(x:Int,y:Int)->Int{x+y} fn main()->Int{add(40,2)}",
            "pub fn z()->Int{2} pub fn a()->Int{z()+40} fn main()->Int{a()}",
            "pub fn ab()->Int{2} pub fn a()->Int{1} fn main()->Int{ab()+a()}",
            "pub fn _z()->Int{2} pub fn B()->Int{1} pub fn a()->Int{3} fn main()->Int{0}",
            "fn hidden(x:Bytes)->Int{byte_len(x)} pub fn size(x:Bytes)->Int{hidden(x)} fn main()->Int{0}",
            "fn main()->Int{42} pub fn ok()->Bool{true}",
        ] {
            let actual=direct_source(policy,source).map_err(|e|format!("{source}: {e}"))?;
            let reference=compiler::check_source(source).map_err(|e|format!("{source}: seed: {e}"))?;
            assert_eq!(actual,compiler::compile_package(&reference)?,"{source}");
            let decoded=compiler::load_compiled_package(&actual)?;
            assert_eq!(decoded.exports(),reference.exports());
            assert_eq!(decoded.run(),reference.run());
        }
        let source="pub fn add(x:Int,y:Int)->Int{x+y} fn main()->Int{0}";
        let program=compiler::load_compiled_package(&direct_source(policy,source)?)?;
        assert_eq!(program.call_export("add",&[Val::Int(40),Val::Int(2)])?,Val::Int(42));
        for source in [
            "pub fn main()->Int{0}",
            "pub fn f()->Int{1} fn f()->Int{2} fn main()->Int{0}",
            "pub fn f()->Int{1}",
            "pub pub fn f()->Int{1} fn main()->Int{0}",
        ] {
            assert!(compiler::check_source(source).is_err(),"{source}");
            assert!(direct_source(policy,source)?.is_empty(),"{source}");
        }
    }
    // Publish the exact artifact produced by Bina, not a reference
    // source graph. Link a consumer using the existing lock protocol.
    let lib=dir.join("library.bpk");
    std::fs::write(&lib,direct_source(&p,"fn hidden(x:Int)->Int{x+1} pub fn inc(x:Int)->Int{hidden(x)} fn main()->Int{0}")?).unwrap();
    let app=dir.join("consumer.bpk");
    std::fs::write(&app,compiler::compile_package(&compiler::check_source("import lib.inc(x:Int)->Int; fn main()->Int{lib.inc(41)}")?)?).unwrap();
    let mut store=PackageStore::open(&dir.join("consumer-cache"))?;
    let lib_hash=store.publish(&lib)?;
    let app_hash=store.publish(&app)?;
    std::fs::remove_file(lib).unwrap();
    std::fs::remove_file(app).unwrap();
    let lock=PackageLock::parse(&format!("BINA-LOCK 1\npackage consumer consumer 1.0.0 {app_hash}\npackage lib lib 1.0.0 {lib_hash}\nroot app consumer\ndep consumer lib lib\n"))?;
    assert_eq!(store.link(&lock,None,"app")?.run()?,Val::Int(42));
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn direct_imports_match_seed_and_link() -> Result<(),String> {
    let (p,dir)=linked();
    let restored=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        for source in [
            "import lib.inc(x:Int)->Int; fn main()->Int{lib.inc(41)}",
            "fn main()->Int{lib . inc(41)} import lib.inc(x:Int)->Int;",
            "import lib.inc(x:Int)->Int; fn f(x:Int)->Int{lib.inc(x)} fn main()->Int{f(41)}",
            "fn f(x:Int)->Int{lib.inc(x)} import lib.inc(x:Int)->Int; fn main()->Int{f(41)}",
            "import a.f()->Int; import b.f()->Int; fn main()->Int{a.f()+b.f()}",
            "import a.f(x:Bytes,y:Bool)->Bytes; pub fn get(x:Bytes)->Bytes{a.f(x,true)} fn main()->Bytes{get(bytes(0x01))}",
            "import a.f(x:Int)->Int; fn f(x:Int)->Int{x+1} fn main()->Int{f(a.f(1))}",
            "import a.f(x:Int,)->Int; fn main()->Int{a.f(1,)}",
            "import a.f()->Int; fn main()->Int{0}",
        ] {
            let actual=direct_source(policy,source).map_err(|e|format!("{source}: direct: {e}"))?;
            let reference=compiler::check_source(source).map_err(|e|format!("{source}: seed: {e}"))?;
            assert_eq!(actual,compiler::compile_package(&reference)?,"{source}");
            let decoded=compiler::load_compiled_package(&actual)?;
            assert_eq!(decoded.imports(),reference.imports());
            assert_eq!(decoded.exports(),reference.exports());
        }
        for source in [
            "import a.f(x:Int)->Int; fn main()->Int{a.f(true)}",
            "import a.f(x:Int)->Int; fn main()->Int{a.f()}",
            "import a.f(x:Int,x:Int)->Int; fn main()->Int{0}",
            "import a.f()->Int; import a.f()->Int; fn main()->Int{0}",
            "pub import a.f()->Int; fn main()->Int{0}",
            "import f()->Int; fn main()->Int{0}",
            "fn main()->Int{a.f()}",
            "import a.f()->Int; fn main()->Int{b.f()}",
        ] {
            assert!(compiler::check_source(source).is_err(),"seed accepted {source}");
            assert!(direct_source(policy,source)?.is_empty(),"{source}");
        }
    }
    let lib=dir.join("direct-lib.bpk");
    let app=dir.join("direct-app.bpk");
    let library="pub fn inc(x:Int)->Int{x+1} fn main()->Int{0}";
    let consumer="import lib.inc(x:Int)->Int; fn main()->Int{lib.inc(41)}";
    std::fs::write(&lib,direct_source(&p,library)?).unwrap();
    std::fs::write(&app,direct_source(&restored,consumer)?).unwrap();
    let mut store=PackageStore::open(&dir.join("direct-link-cache"))?;
    let lib_hash=store.publish(&lib)?;
    let app_hash=store.publish(&app)?;
    std::fs::remove_file(lib).unwrap();
    std::fs::remove_file(app).unwrap();
    let lock=PackageLock::parse(&format!("BINA-LOCK 1\npackage consumer consumer 1.0.0 {app_hash}\npackage lib lib 1.0.0 {lib_hash}\nroot app consumer\ndep consumer lib lib\n"))?;
    assert_eq!(store.link(&lock,None,"app")?.run()?,Val::Int(42));
    // Wrong typed import and inaccessible symbol must fail linking, even
    // though the direct compiler can emit a structurally valid package.
    for (source,label) in [
        ("import lib.inc(x:Bool)->Int; fn main()->Int{lib.inc(true)}","type"),
        ("import lib.missing(x:Int)->Int; fn main()->Int{lib.missing(1)}","missing"),
    ] {
        let file=dir.join("direct-bad.bpk");
        std::fs::write(&file,direct_source(&p,source)?).unwrap();
        let hash=store.publish(&file)?;
        std::fs::remove_file(file).unwrap();
        let bad=PackageLock::parse(&format!("BINA-LOCK 1\npackage consumer consumer 1.0.0 {hash}\npackage lib lib 1.0.0 {lib_hash}\nroot app consumer\ndep consumer lib lib\n"))?;
        assert!(store.link(&bad,None,"app").is_err(),"{label}");
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn resumable_scan_accepts_real_compiler_sources() -> Result<(),String> {
    let (p,dir)=linked();
    let seed_scanner=compiler::check_source(&scanner_source())?;
    let restored=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    let word=|v:&[u8],i:usize|u16::from_be_bytes([v[i],v[i+1]]) as usize;
    for policy in [&p,&restored] {
        for src in [
            "fn main()->Int{let this_is_a_long_identifier_that_spans_chunks:Int=42;this_is_a_long_identifier_that_spans_chunks}",
            "import lib . inc(x:Int)->Int; fn main()->Int{lib . inc(41)}",
            include_str!("../../../examples/bootstrap/type_rules.bina"),
            include_str!("../../../examples/bootstrap/parser_stream.bina"),
            include_str!("../../../examples/bootstrap/compile_lower.bina"),
            include_str!("../../../examples/bootstrap/compile_body.bina"),
        ] {
            let input=Val::Bytes(Bytes::new(src.as_bytes())?);
            let tokens=compiler::source_tokens_with_bina_lexer(src,&seed_scanner)?;
            let mut state=Bytes::new(&[])?;
            let mut pos=0;
            let mut rounds=0;
            loop {
                let Val::Bytes(next)=policy.call_export("scan_resume",&[input.clone(),Val::Bytes(state)])? else { return Err("expected Bytes".into()); };
                let data=next.as_slice();
                assert!(data.len()>=4,"scan rejected source at {pos}, length {}",src.len());
                let end=word(data,0);
                assert!(end>pos && end<=src.len() && end-pos<=31,"scan progress {pos}->{end}");
                assert_eq!((data.len()-4)%9,0);
                pos=end;
                rounds+=1;
                state=next;
                if end==src.len() { break; }
            }
            assert_eq!(word(state.as_slice(),2),65535);
            let table=&state.as_slice()[4..];
            assert_eq!(table.len(),9*tokens.len(),"source length {}",src.len());
            for (rec,tok) in table.chunks_exact(9).zip(&tokens) {
                if rec[0]==86 || rec[0]==72 {
                    assert_eq!(&src.as_bytes()[word(rec,1)..word(rec,3)],tok.as_bytes());
                }
            }
            if src.len()>512 { assert!(rounds>16); }
            if src.len()<=512 {
                let Val::Bytes(old)=policy.call_export("scan_body",&[input.clone()])? else { return Err("expected Bytes".into()); };
                assert_eq!(table,old.as_slice());
            }
            let raw=Val::Bytes(Bytes::new(table)?);
            let mut q=Bytes::new(&[])?;
            let mut cursor=0;
            loop {
                let Val::Bytes(next)=policy.call_export("qualify_resume",&[raw.clone(),Val::Bytes(q)])? else { return Err("expected Bytes".into()); };
                let data=next.as_slice();
                assert!(data.len()>=2,"qualify rejected at {cursor}");
                let end=word(data,0);
                assert!(end>cursor && end<=table.len() && end-cursor<=162);
                cursor=end;
                q=next;
                if end==table.len() { break; }
            }
            let expected=tokens.iter().filter(|t|t.as_str()==".").count();
            let qualified=&q.as_slice()[2..];
            assert_eq!(qualified.len(),table.len()-expected*18);
            assert_eq!(qualified.chunks_exact(9).filter(|r|r[0]==81).count(),expected);
            for r in qualified.chunks_exact(9).filter(|r|r[0]==81) {
                let a=&src[word(r,1)..word(r,3)];
                let b=&src[word(r,5)..word(r,7)];
                assert!(!a.is_empty() && !b.is_empty());
                assert!(src[word(r,3)..word(r,5)].contains('.'));
            }
            verify_declaration_index(policy,src,qualified,&tokens)?;
            eprintln!("resumable source {} bytes, {} tokens, {} scan steps",src.len(),tokens.len(),rounds);
        }
        for bad in ["fn main()->Int{1@2}","fn main()->Int{a..b()}"] {
            let input=Val::Bytes(Bytes::new(bad.as_bytes())?);
            let mut s=Bytes::new(&[])?;
            loop {
                let Val::Bytes(next)=policy.call_export("scan_resume",&[input.clone(),Val::Bytes(s)])? else { return Err("expected Bytes".into()); };
                if next.as_slice().is_empty() { assert!(bad.contains('@')); break; }
                if word(next.as_slice(),0)==bad.len() {
                    let Val::Bytes(q)=policy.call_export("qualify_resume",&[Val::Bytes(Bytes::new(&next.as_slice()[4..])?),Val::Bytes(Bytes::new(&[])?)] )? else { return Err("expected Bytes".into()); };
                    assert!(q.as_slice().is_empty());
                    break;
                }
                s=next;
            }
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

fn verify_declaration_index(policy:&Program,src:&str,qualified:&[u8],raw:&[String])->Result<(),String> {
    let word=|v:&[u8],i:usize|u16::from_be_bytes([v[i],v[i+1]]) as usize;
    let mut tokens=Vec::new();
    let mut i=0;
    while i<raw.len() {
        if i+2<raw.len() && raw[i+1]=="." {
            tokens.push(format!("{}.{}",raw[i],raw[i+2]));
            i+=3;
        } else {
            tokens.push(raw[i].clone());
            i+=1;
        }
    }
    assert_eq!(tokens.len()*9,qualified.len());
    let input=Val::Bytes(Bytes::new(qualified)?);
    let mut state=Bytes::new(&[])?;
    let mut cursor=0;
    let mut rounds=0;
    loop {
        let Val::Bytes(next)=policy.call_export("index_resume",&[input.clone(),Val::Bytes(state)])? else {
            return Err("expected declaration continuation".into());
        };
        let data=next.as_slice();
        assert!(data.len()>=13,"index rejected at {cursor}/{}",tokens.len());
        let end=word(data,0);
        assert!(end>cursor && end<=tokens.len() && end-cursor<=16);
        cursor=end;
        state=next;
        rounds+=1;
        if cursor==tokens.len() { break; }
    }
    let data=state.as_slice();
    assert_eq!(word(data,2),tokens.len());
    assert_eq!(word(data,4),65535);
    assert_eq!(word(data,6),0);
    assert_eq!(data[12],1);
    assert_eq!((data.len()-13)%11,0);
    // Independent reference: walk the seed lexer token list and compare
    // every signature/body boundary, rather than running the Bina indexer
    // a second time as its own oracle.
    let (mut pos,mut local,mut external)=(0,0,0);
    let mut records=0;
    for d in data[13..].chunks_exact(11) {
        let public=tokens[pos]=="pub";
        let head=pos+usize::from(public);
        let imported=tokens[head]=="import";
        assert!(imported || tokens[head]=="fn");
        let name=head+1;
        assert_eq!(word(d,0),name);
        let close_paren=(name+2..tokens.len()).find(|&j|tokens[j]==")").unwrap();
        let param_count=tokens[name+2..close_paren].iter().filter(|t|t.as_str()==":").count();
        assert_eq!(d[6] as usize,param_count);
        assert_eq!(tokens[close_paren+1],"->");
        let ret=match tokens[close_paren+2].as_str() { "Int"=>0,"Bool"=>1,"Bytes"=>2,_=>panic!("unknown return type") };
        assert_eq!(d[7],ret);
        let open=close_paren+3;
        assert_eq!(word(d,2),open+1);
        let end=if imported {
            assert_eq!(tokens[open],";");
            open
        } else {
            assert_eq!(tokens[open],"{");
            let mut depth=1;
            let mut j=open+1;
            while depth>0 {
                if tokens[j]=="{" { depth+=1; }
                if tokens[j]=="}" { depth-=1; }
                j+=1;
            }
            j-1
        };
        assert_eq!(word(d,4),end);
        assert_eq!(d[8],if imported{2}else if public{1}else{0});
        let id=if imported { external+=1; external } else if tokens[name]=="main" { 0 } else { local+=1; local };
        assert_eq!(word(d,9),id);
        pos=end+1;
        records+=1;
    }
    assert_eq!(pos,tokens.len());
    assert_eq!(word(data,8),local);
    assert_eq!(word(data,10),external);
    if tokens.len()>256 {
        assert!(data[13..].chunks_exact(11).any(|d|word(d,0)>255));
        assert!(rounds>16);
    }
    verify_global_table(policy,src,qualified,&state)?;
    eprintln!("indexed {} tokens, {} declarations in {} bounded steps",tokens.len(),records,rounds);
    Ok(())
}

#[test]
fn resumable_index_rejects_incomplete_declarations() -> Result<(),String> {
    let (p,dir)=linked();
    let restored=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        for source in [
            "fn main()->Int{1",
            "fn f()->Int{1}",
            "fn main()->Int{1} fn main()->Int{2}",
            "pub fn main()->Int{0}",
            "fn main(x:Int)->Int{x}",
            "fn main()->Int{}",
            "fn main()->Int{1} fn f(x:Int)->Int{",
            "fn main()->Int{1} import a.f()->Int",
            "pub import a.f()->Int; fn main()->Int{0}",
            "fn f(a.b:Int)->Int{0} fn main()->Int{1}",
            "fn main()->Int; ",
        ] {
            let Val::Bytes(raw)=policy.call_export("scan_body",&[Val::Bytes(Bytes::new(source.as_bytes())?)])? else { return Err("expected token table".into()); };
            assert!(!raw.as_slice().is_empty(),"{source}: lexer rejected");
            let mut q=Bytes::new(&[])?;
            loop {
                let Val::Bytes(next)=policy.call_export("qualify_resume",&[Val::Bytes(raw.clone()),Val::Bytes(q)])? else { return Err("expected qualification".into()); };
                assert!(!next.as_slice().is_empty(),"{source}: qualification rejected");
                let end=u16::from_be_bytes([next.as_slice()[0],next.as_slice()[1]]) as usize;
                q=next;
                if end==raw.as_slice().len() { break; }
            }
            let input=Val::Bytes(Bytes::new(&q.as_slice()[2..])?);
            let mut state=Bytes::new(&[])?;
            let mut rejected=false;
            for _ in 0..64 {
                let Val::Bytes(next)=policy.call_export("index_resume",&[input.clone(),Val::Bytes(state)])? else { return Err("expected index".into()); };
                if next.as_slice().is_empty() { rejected=true; break; }
                state=next;
            }
            assert!(rejected,"accepted {source}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

fn verify_global_table(policy:&Program,src:&str,table:&[u8],index:&Bytes)->Result<(),String> {
    let word=|v:&[u8],i:usize|u16::from_be_bytes([v[i],v[i+1]]) as usize;
    let input=Val::Bytes(Bytes::new(src.as_bytes())?);
    let tokens=Val::Bytes(Bytes::new(table)?);
    let idx=Val::Bytes(index.clone());
    let mut state=Bytes::new(&[])?;
    let mut rounds=0;
    let mut cursor=13;
    let mut previous_compare=0;
    loop {
        let Val::Bytes(next)=policy.call_export("globals_resume",&[input.clone(),tokens.clone(),idx.clone(),Val::Bytes(state)])? else { return Err("expected global continuation".into()); };
        let data=next.as_slice();
        assert!(data.len()>=4,"global stage rejected {cursor}");
        let c=word(data,0);
        let compare=word(data,2);
        assert!(c>cursor || (c==cursor && compare>previous_compare));
        assert!(c<=index.as_slice().len());
        cursor=c;
        previous_compare=compare;
        rounds+=1;
        assert!(rounds<10000);
        state=next;
        if c==index.as_slice().len() { break; }
    }
    let data=state.as_slice();
    let mut pos=4;
    let local=word(index.as_slice(),8);
    for d in index.as_slice()[13..].chunks_exact(11) {
        let id=word(d,9);
        if id==0 { continue; }
        let n=word(d,0)*9;
        let count=d[6] as usize;
        let record=&data[pos..pos+12+count];
        assert_eq!(&record[..8],&table[n+1..n+9]);
        assert_eq!(word(record,8),id+if d[8]==2{local}else{0});
        assert_eq!(record[10],d[6]);
        assert_eq!(record[11],d[7]);
        for j in 0..count {
            assert_eq!(record[12+j],table[(word(d,0)+4+4*j)*9]-88);
        }
        pos+=12+count;
    }
    assert_eq!(pos,data.len());
    if src==include_str!("../../../examples/bootstrap/type_rules.bina") || src==include_str!("../../../examples/bootstrap/parser_stream.bina") || src==include_str!("../../../examples/bootstrap/compile_lower.bina") || src==include_str!("../../../examples/bootstrap/compile_body.bina") {
        let package=compile_wide_functions(policy,src,table,index,&data[4..])?;
        let reference=compiler::check_source(src)?;
        assert_eq!(package.as_slice(),compiler::compile_package(&reference)?.as_slice());
        let actual=compiler::load_compiled_package(package.as_slice())?;
        assert_eq!(actual.run(),reference.run());
        assert_eq!(actual.exports(),reference.exports());
    }
    eprintln!("resolved {} global signatures in {} bounded steps",local+word(index.as_slice(),10),rounds);
    Ok(())
}

#[test]
fn resumable_globals_reject_duplicate_symbols() -> Result<(),String> {
    let (p,dir)=linked();
    for source in [
        "fn f()->Int{1} fn f()->Int{2} fn main()->Int{0}",
        "import a.f()->Int; import a . f()->Int; fn main()->Int{0}",
    ] {
        let src=Val::Bytes(Bytes::new(source.as_bytes())?);
        let Val::Bytes(raw)=p.call_export("scan_body",&[src.clone()])? else {return Err("expected scan".into())};
        let mut q=Bytes::new(&[])?;
        loop {
            let Val::Bytes(next)=p.call_export("qualify_resume",&[Val::Bytes(raw.clone()),Val::Bytes(q)])? else {return Err("expected qualify".into())};
            let end=u16::from_be_bytes([next.as_slice()[0],next.as_slice()[1]]) as usize;
            q=next;
            if end==raw.as_slice().len(){break;}
        }
        let table=Val::Bytes(Bytes::new(&q.as_slice()[2..])?);
        let mut index=Bytes::new(&[])?;
        loop {
            let Val::Bytes(next)=p.call_export("index_resume",&[table.clone(),Val::Bytes(index)])? else {return Err("expected index".into())};
            let end=u16::from_be_bytes([next.as_slice()[0],next.as_slice()[1]]) as usize;
            index=next;
            if end*9==q.as_slice().len()-2 {break;}
        }
        let Val::Bytes(result)=p.call_export("globals_resume",&[src,table,Val::Bytes(index),Val::Bytes(Bytes::new(&[])?)] )? else {return Err("expected globals".into())};
        assert!(result.as_slice().is_empty(),"{source}");
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}


fn compile_wide_functions(policy:&Program,src:&str,table:&[u8],index:&Bytes,globals:&[u8])->Result<Bytes,String> {
    let input=Val::Bytes(Bytes::new(src.as_bytes())?);
    let tokens=Val::Bytes(Bytes::new(table)?);
    let globals=Val::Bytes(Bytes::new(globals)?);
    let mut assembly=Bytes::new(&[])?;
    for d in index.as_slice()[13..].chunks_exact(11) {
        let desc=Val::Bytes(Bytes::new(d)?);
        let mut state=Bytes::new(&[])?;
        let mut steps=0;
        let ir=if d[8]==2 { Bytes::new(&[])? } else {
            loop {
                let Val::Bytes(next)=policy.call_export("function_resume",&[input.clone(),tokens.clone(),desc.clone(),globals.clone(),Val::Bytes(state)])? else {return Err("expected function state".into())};
                let data=next.as_slice();
                if data.is_empty() { return Err(format!("function {:?} rejected at step {steps}",d)); }
                steps+=1;
                if steps>=2000 { return Err("function continuation budget exceeded".into()); }
                if data[0]==3 { if data.len()<=1 { return Err("empty function result".into()); } break Bytes::new(&data[1..])?; }
                state=next;
            }
        };
        let Val::Bytes(next)=policy.call_export("assemble_step",&[input.clone(),tokens.clone(),Val::Bytes(index.clone()),Val::Bytes(ir),Val::Bytes(assembly)])? else { return Err("expected assembly state".into()) };
        if next.as_slice().is_empty() { return Err(format!("assembly rejected {:?}",d)); }
        assembly=next;
        eprintln!("compiled descriptor {:?} in {} steps",d,steps);
    }
    let Val::Bytes(package)=policy.call_export("assemble_result",&[Val::Bytes(index.clone()),Val::Bytes(assembly)])? else { return Err("expected complete package".into()) };
    eprintln!("directly compiled actual module {} bytes to {} checked package bytes",src.len(),package.as_slice().len());
    Ok(package)
}

fn wide_compile(policy:&Program,src:&str)->Result<Bytes,String> {
    Bytes::new(&compiler::compile_source_direct(policy,src)?)
}

#[test]
fn direct_compiler_three_generations() -> Result<(),String> {
    let dir=std::env::temp_dir().join(format!("bina-cli-bootstrap-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&dir).unwrap();
    let sources=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    let mut previous=dir.join("stage-0");
    let cli=env!("CARGO_BIN_EXE_bina");
    let seed=std::process::Command::new(cli).arg("bootstrap-seed").arg(&sources).arg(&previous).output().unwrap();
    assert!(seed.status.success(),"seed: {}",String::from_utf8_lossy(&seed.stderr));
    let seed_lock=PackageLock::read(&previous.join("bina.lock"))?;
    let bootstrap_sources=binary_grammar_exp::bootstrap::compiler_sources(&sources)?;
    let source_names=bootstrap_sources.iter().map(|(name,_)|*name).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(seed_lock.packages.keys().map(String::as_str).collect::<std::collections::BTreeSet<_>>(),source_names);
    // Compare all emitted bytes, not merely package filenames.
    let expected=bootstrap_sources.iter().map(|(name,src)| {
        Ok((*name,compiler::compile_package(&compiler::check_source(src)?)?))
    }).collect::<Result<std::collections::BTreeMap<_,_>,String>>()?;
    for generation in 1..=3 {
        let root=dir.join(format!("stage-{generation}"));
        let rebuild=std::process::Command::new(cli).arg("bootstrap-rebuild")
            .arg(&sources).arg(&previous).arg(&root).output().unwrap();
        assert!(rebuild.status.success(),"generation {generation}: {}",String::from_utf8_lossy(&rebuild.stderr));
        let lock=PackageLock::read(&root.join("bina.lock"))?;
        assert_eq!(lock.encode()?,seed_lock.encode()?);
        for (name,bytes) in &expected {
            let package=&lock.packages[*name];
            let actual=std::fs::read(root.join("cache").join(format!("{}.bpk",package.sha256))).unwrap();
            assert_eq!(&actual,bytes,"generation {generation}: {name}");
        }
        let mut store=PackageStore::open(&root.join("cache"))?;
        let current=store.link(&lock,None,"app")?;
        // The next generation cannot consult its predecessor's cache.
        std::fs::remove_dir_all(&previous).unwrap();
        for (sample,expected) in [
            ("fn main()->Int{let x:Int=40;x+2}",Val::Int(42)),
            ("fn f(n:Int)->Int{if n==0{1}else{n*f(n-1)}} fn main()->Int{f(5)}",Val::Int(120)),
            ("fn main()->Bytes{while b:Bytes=bytes(0x);byte_len(b)<4{byte_push(b,255)}}",Val::Bytes(Bytes::new(&[255;4])?)),
            ("fn main()->Bool{false&&byte_at(bytes(0x),0)==0}",Val::Bool(false)),
        ] {
            let compiled=wide_compile(&current,sample)?;
            assert_eq!(compiler::load_compiled_package(compiled.as_slice())?.run()?,expected);
        }
        for invalid in [
            "fn main()->Int{let x:Int=true;x}",
            "fn main()->Int{missing()}",
            "fn f(x:Int)->Int{x} fn main()->Int{f(false)}",
            "fn f()->Int{1} fn f()->Int{2} fn main()->Int{0}",
            "fn main()->Int{1",
        ] {
            assert!(wide_compile(&current,invalid).is_err(),"generation {generation} accepted {invalid}");
        }
        // Exercise the public CLI using only the Bina-produced compiler
        // packages, without any seed graph or reference compiler call.
        if generation == 3 {
            // Compile the machine-code emitter with the third-generation Bina
            // compiler, then let that emitter generate real ARM64 instructions.
            let native_policy=native_arm64_acceptance::build_policy(|src|Ok(wide_compile(&current,src)?.as_slice().to_vec()),&root)?;
            native_arm64_acceptance::verify_arm64(&native_policy,|src|Ok(wide_compile(&current,src)?.as_slice().to_vec()),&root)?;
            #[cfg(all(target_arch="aarch64",any(target_os="macos",target_os="linux")))]
            {
                use binary_grammar_exp::native_compiler::NativeCompiler;
                use std::collections::BTreeSet;
                let leaves=source_names.iter().map(|name|(*name).to_owned()).collect::<BTreeSet<_>>();
                let mut emitter=binary_grammar_exp::native_compiler::NativeEmitter::build(&native_policy,&root)?;
                let sample=compiler::compile_source_direct(&current,"pub fn f(x:Int)->Int{x+42} fn main()->Int{0}")?;
                assert_eq!(emitter.emit(&sample,"f",false)?,compiler::emit_arm64_export(&native_policy,&sample,"f")?);
                let first=emitter.own_code()?;
                let mut second=emitter.rebuild(&root)?;
                drop(emitter);
                assert_eq!(first,second.own_code()?,"native emitter second generation changed instructions");
                let mut third=second.rebuild(&root)?;
                drop(second);
                assert_eq!(first,third.own_code()?,"native emitter third generation changed instructions");
                println!("native emitter self-rebuild: {} byte-identical machine-code entries across three generations ({} bytes)",first.len(),first.values().map(Vec::len).sum::<usize>());
                let mut emitter=third;
                let mut native=NativeCompiler::build_with_native_emitter(&mut emitter,&mut store,&lock,"app",&leaves,&root)?;
                println!("native emitter calls: {:?}",emitter.calls());
                assert_eq!(emitter.calls().len(),5);
                assert!(emitter.calls().values().all(|n|*n>0));

                let mut partial=leaves.clone();
                partial.remove("driver");
                partial.remove("module");
                let mut mixed=NativeCompiler::build(&native_policy,&mut store,&lock,"app",&partial,&root)?;
                let small="fn main()->Int{let x:Int=40;x+2}";
                assert_eq!(mixed.compile(small)?,compiler::compile_source_direct(&current,small)?);
                assert!(mixed.calls().get(&("lexer".to_owned(),"scan".to_owned())).copied().unwrap_or(0)>0);
                assert!(mixed.calls().get(&("functions".to_owned(),"function_resume".to_owned())).copied().unwrap_or(0)>0);
                assert!(mixed.calls().keys().all(|(instance,_)|instance!="driver"));
                drop(mixed);
                let only_root=BTreeSet::from(["driver".to_owned()]);
                let error=NativeCompiler::build(&native_policy,&mut store,&lock,"app",&only_root,&root).err().expect("incomplete native root accepted");
                assert!(error.contains("native root requires every reachable dependency selected"),"{error}");

                let mut source_count=0;
                let mut scan_calls=0u64;

                let mut stage_calls=std::collections::BTreeMap::new();
                let mut sources=vec![
                    ("int".to_owned(),"fn main()->Int{let x:Int=40;x+2}".to_owned()),
                    ("bytes".to_owned(),"fn main()->Bytes{while b:Bytes=bytes(0x);byte_len(b)<4{byte_push(b,255)}}".to_owned()),
                    ("recursive".to_owned(),"fn f(n:Int)->Int{if n==0{1}else{n*f(n-1)}} fn main()->Int{f(5)}".to_owned()),
                    ("imports".to_owned(),"import ext.f(x:Bytes)->Int; pub fn run(x:Bytes)->Int{ext.f(x)} fn main()->Int{run(bytes(0x2a))}".to_owned()),
                ];
                // Compile every actual bootstrap source, not only small samples.
                sources.extend(bootstrap_sources.iter().map(|(name,src)|((*name).to_owned(),src.clone())));
                for (name,source) in sources {
                    let expected=compiler::compile_source_direct(&current,&source)?;
                    let actual=native.compile(&source).map_err(|e|format!("native pipeline {name}: {e}"))?;
                    assert_eq!(actual,expected,"native pipeline {name}");
                    let lex=native.calls().get(&("driver".to_owned(),"scan_resume".to_owned())).copied().unwrap_or(0);
                    assert!(lex>0 && native.calls().get(&("driver".to_owned(),"function_resume".to_owned())).copied().unwrap_or(0)>0,"native pipeline {name} did not execute lexer and function compiler");
                    scan_calls+=lex;source_count+=1;
                    for (key,count) in native.calls(){*stage_calls.entry(key.clone()).or_insert(0u64)+=count;}
                }
                for source in ["fn main()->Int{true}","fn main()->Int{@}","fn main()->Int{missing}"] {
                    assert!(native.compile(source).is_err(),"native pipeline accepted {source}");
                }
                assert_eq!(native.compile("fn main()->Int{42}")?,compiler::compile_source_direct(&current,"fn main()->Int{42}")?);
                println!("native compiler pipeline: {source_count} byte-identical packages, {scan_calls} native scan continuation calls");
                println!("native compiler pipeline calls: {stage_calls:?}");
                assert_eq!(stage_calls.len(),7);
                assert!(stage_calls.keys().all(|(instance,_)|instance=="driver"));
                // Rebuild all five emitter modules from source using the
                // compiler produced by the third native emitter generation.
                let fresh=root.join("native-source-rebuild");
                std::fs::create_dir(&fresh).map_err(|e|e.to_string())?;
                let new_policy=native_arm64_acceptance::build_policy(|src|native.compile(src),&fresh)?;
                for name in ["mem","scan","body","abi","driver"]{
                    let file=format!("{name}.bpk");
                    assert_eq!(
                        std::fs::read(root.join("native-policy").join(&file)).map_err(|e|e.to_string())?,
                        std::fs::read(fresh.join("native-policy").join(&file)).map_err(|e|e.to_string())?,
                        "native source emitter rebuild {name}"
                    );
                }
                let mut fresh_emitter=emitter.rebuild_policy(&new_policy,&fresh)?;
                drop(emitter);
                drop(new_policy);
                assert_eq!(first,fresh_emitter.own_code()?,"source-rebuilt native emitter machine-code mismatch");
                let mut fresh_compiler=NativeCompiler::build_with_native_emitter(&mut fresh_emitter,&mut store,&lock,"app",&leaves,&fresh)?;
                let source="fn main()->Int{let x:Int=40;x+2}";
                let actual=fresh_compiler.compile(source)?;
                assert_eq!(actual,compiler::compile_source_direct(&current,source)?);
                assert_eq!(compiler::load_compiled_package(&actual)?.run()?,Val::Int(42));
                println!("native source closure: five emitter BPKs and their machine code identical; rebuilt compiler returns 42");
                drop(fresh_compiler);
                let counters=fresh_emitter.calls().clone();
                assert!(fresh_emitter.emit(&sample,"missing",false).is_err());
                assert!(fresh_emitter.emit(b"invalid","f",false).is_err());
                assert_eq!(&counters,fresh_emitter.calls(),"invalid input reached native emitter");
                // A trusted but deliberately faulty native emitter must trap
                // and become unusable; it has no reference interpreter.
                let faulty_source=concat!(
                    "pub fn emit_export_begin(p:Bytes,id:Int)->Bytes{let x:Int=byte_at(bytes(0x),0);bytes(0x)} ",
                    "pub fn emit_export_scan(p:Bytes,h:Bytes,s:Bytes,v:Bytes)->Bytes{bytes(0x)} ",
                    "pub fn emit_export_lower(p:Bytes,s:Bytes,v:Bytes)->Bytes{bytes(0x)} ",
                    "pub fn emit_export_fragment(h:Bytes,s:Bytes,c:Bytes,l:Bytes)->Bytes{bytes(0x)} ",
                    "pub fn emit_export_prefix(p:Bytes,s:Bytes,id:Int,sig:Bytes,a:Bool)->Bytes{bytes(0x)} ",
                    "fn main()->Int{0}"
                );
                let faulty=compiler::load_compiled_package(&native.compile(faulty_source)?)?;
                let mut faulty_emitter=fresh_emitter.rebuild_policy(&faulty,&fresh)?;
                let error=faulty_emitter.emit(&sample,"f",false).unwrap_err();
                assert!(error.contains("native leaf emitter.emit_export_begin trapped"),"{error}");
                assert!(faulty_emitter.emit(&sample,"f",false).unwrap_err().contains("native emitter unavailable"));
                println!("native emitter malformed-input and trap rejection passed; no interpreter fallback");
                drop(faulty_emitter);
                drop(fresh_emitter);


                for (leaf,export) in [("driver","globals_resume"),("driver","function_resume"),("driver","index_resume"),("driver","qualify_resume"),("driver","assemble_step"),("driver","assemble_result")] { assert!(stage_calls.get(&(leaf.to_owned(),export.to_owned())).copied().unwrap_or(0)>0,"native export not exercised: {leaf}.{export}"); }
                // Replace the exact locked lexer package with a compatible
                // signature that traps natively. The native path must fail,
                // kill that runner and refuse a second invocation.
                // Keep the split lexer's imports reachable; inject the trap
                // inside the real function rather than replacing the module.
                let lexer_source=include_str!("../../../examples/bootstrap/lexer_tokens.bina");
                let bad_source=lexer_source.replace("pub fn scan(data: Bytes, offset: Int, continued: Bool) -> Int {",
                    "pub fn scan(data: Bytes, offset: Int, continued: Bool) -> Int { let trap:Int=byte_at(bytes(0x),0);");
                assert_ne!(bad_source,lexer_source);
                let bad=compiler::compile_source_direct(&current,&bad_source)?;
                let bad_path=root.join("trapping-lexer.bpk");
                std::fs::write(&bad_path,&bad).map_err(|e|e.to_string())?;
                let digest=store.publish(&bad_path)?;
                let mut broken=lock.clone();
                broken.packages.get_mut("lexer").unwrap().sha256=digest;
                let mut bad_native=NativeCompiler::build(&native_policy,&mut store,&broken,"app",&leaves,&root)?;
                let error=bad_native.compile("fn main()->Int{42}").unwrap_err();
                assert!(error.contains("native leaf driver.scan_resume trapped"),"{error}");
                assert!(bad_native.compile("fn main()->Int{42}").unwrap_err().contains("runner unavailable"));
                assert!(NativeCompiler::build(&native_policy,&mut store,&lock,"app",&BTreeSet::from(["unreachable".to_owned()]),&root).is_err());
                let incomplete=BTreeSet::from(["index".to_owned()]);
                let err=NativeCompiler::build(&native_policy,&mut store,&lock,"app",&incomplete,&root).err().expect("unselected dependency accepted");
                assert!(err.contains("native dependency must also be selected"),"{err}");
                // parse_signature is now an internal native dependency of
                // index_resume, not a host callback. Trap in the locked
                // dependency itself to establish which execution path ran.
                assert!(!stage_calls.contains_key(&("syntax".to_owned(),"parse_signature".to_owned())));
                let syntax_source=include_str!("../../../examples/bootstrap/parser_stream.bina");
                let trap_syntax=syntax_source.replace("pub fn parse_signature(tokens: Bytes) -> Bytes {",
                    "pub fn parse_signature(tokens: Bytes) -> Bytes { let trap:Int=byte_at(bytes(0x),0);");
                assert_ne!(trap_syntax,syntax_source);
                let trap_pkg=compiler::compile_source_direct(&current,&trap_syntax)?;
                let trap_path=root.join("trapping-syntax.bpk");
                std::fs::write(&trap_path,&trap_pkg).map_err(|e|e.to_string())?;
                let digest=store.publish(&trap_path)?;
                let mut broken_dep=lock.clone();
                broken_dep.packages.get_mut("syntax").unwrap().sha256=digest;
                let mut dep_native=NativeCompiler::build(&native_policy,&mut store,&broken_dep,"app",&leaves,&root)?;
                let error=dep_native.compile("fn main()->Int{42}").unwrap_err();
                assert!(error.contains("native leaf driver.index_resume trapped"),"{error}");
                assert!(dep_native.compile("fn main()->Int{42}").unwrap_err().contains("runner unavailable"));
                println!("native dependency trap propagated through index_resume; no host callback or interpreter fallback");
                // Lowering includes the original type checker in its
                // native unit. No separate type-result host call remains.
                assert!(!stage_calls.contains_key(&("types".to_owned(),"result_type".to_owned())));
                assert!(!stage_calls.contains_key(&("output".to_owned(),"package_record".to_owned())));
                let types_source=include_str!("../../../examples/bootstrap/type_rules.bina");
                let trap_types=types_source.replace("pub fn result_type(rule: Int, actual: Bytes, expected: Bytes) -> Int {",
                    "pub fn result_type(rule: Int, actual: Bytes, expected: Bytes) -> Int { let trap:Int=byte_at(bytes(0x),0);");
                assert_ne!(trap_types,types_source);
                let trap_pkg=compiler::compile_source_direct(&current,&trap_types)?;
                let trap_path=root.join("trapping-types.bpk");
                std::fs::write(&trap_path,&trap_pkg).map_err(|e|e.to_string())?;
                let digest=store.publish(&trap_path)?;
                let mut broken_types=lock.clone();
                broken_types.packages.get_mut("types").unwrap().sha256=digest;
                let mut type_native=NativeCompiler::build(&native_policy,&mut store,&broken_types,"app",&leaves,&root)?;
                let error=type_native.compile("fn main()->Int{40+2}").unwrap_err();
                assert!(error.contains("native leaf driver.function_resume trapped"),"{error}");
                assert!(type_native.compile("fn main()->Int{42}").unwrap_err().contains("runner unavailable"));
                println!("native dependency trap propagated from type checker through function compiler");

                println!("native compiler pipeline: trap and missing-leaf rejection passed; no interpreter fallback");
            }

            // The third-generation compiler emits the guest graph program.
            let graph_src="import graph.read()->Bytes; import graph.apply(p:Bytes)->Bytes; fn main()->Int{let p:Bytes=graph.apply(bytes(0x0100));byte_at(graph.read(),0)}";
            let graph_pkg=wide_compile(&current,graph_src)?;
            let graph_program=compiler::load_compiled_package(graph_pkg.as_slice())?;
            let mut graph_store=Store::in_memory();
            let mut builder=graph_store.builder();
            let a=builder.create_node();
            let b=builder.create_node();
            graph_store.commit(&builder.build()).map_err(|e|e.to_string())?;
            let rev=graph_store.commits();
            let (result,commit)=binary_grammar_exp::graph_io::run_graph(&graph_program,&mut graph_store,rev,&[(a,b)],1,2)?;
            assert_eq!(result,Val::Int(1));
            assert!(commit.is_some() && graph_store.graph().exists(a,b));
            // A single self-hosted guest consumes an authorized stream and
            // updates the graph, sharing the execution call budget.
            let mixed_src="import graph.apply(p:Bytes)->Bytes; import io.read(n:Int)->Bytes; import io.write(b:Bytes)->Int; fn main()->Int{let p:Bytes=graph.apply(io.read(2));io.write(p)}";
            let mixed_pkg=wide_compile(&current,mixed_src)?;
            let mixed=compiler::load_compiled_package(mixed_pkg.as_slice())?;
            let mut input=std::io::Cursor::new(vec![2,0]);
            let mut output=Vec::new();
            let mut streams=binary_grammar_exp::host_io::StreamEffects::new(Some(&mut input),Some(&mut output),8,8);
            let rev=graph_store.commits();
            let (result,commit)=binary_grammar_exp::graph_io::run_graph_with_streams(&mixed,&mut graph_store,rev,&[(a,b)],1,3,Some(&mut streams))?;
            assert_eq!(result,Val::Int(1));
            assert_eq!(output,vec![0]);
            assert!(commit.is_some() && !graph_store.graph().exists(a,b));
            let lock_path=root.join("bina.lock");
            std::fs::write(&lock_path,lock.encode().unwrap()).unwrap();
            let source=root.join("source.bina");
            let output=root.join("result.bpk");
            let code=include_str!("../../../examples/bootstrap/type_rules.bina");
            std::fs::write(&source,code).unwrap();
            let run=|source:&std::path::Path,output:&std::path::Path| {
                std::process::Command::new(env!("CARGO_BIN_EXE_bina"))
                    .arg("package-compile-direct").arg(root.join("cache"))
                    .arg(&lock_path).arg("app").arg(source).arg(output)
                    .output().unwrap()
            };
            let actual=run(&source,&output);
            assert!(actual.status.success(),"{}",String::from_utf8_lossy(&actual.stderr));
            let compiled=std::fs::read(&output).unwrap();
            assert_eq!(&compiled,&expected["types"],"CLI output differs from self-hosted types package");
            assert!(!run(&source,&output).status.success(),"overwrote existing package");
            assert_eq!(std::fs::read(&output).unwrap(),compiled);
            let rejected=root.join("rejected.bpk");
            std::fs::write(&source,"fn main()->Int{true}").unwrap();
            assert!(!run(&source,&rejected).status.success());
            assert!(!rejected.exists());
            std::fs::write(&source,vec![b' ';65_535]).unwrap();
            assert!(!run(&source,&rejected).status.success());
            assert!(!rejected.exists());
            std::fs::write(&source,[255]).unwrap();
            assert!(!run(&source,&rejected).status.success());
            assert!(!rejected.exists());
            assert!(!run(&root,&rejected).status.success());
            assert!(!rejected.exists());
            // The self-hosted compiler emits real effectful code, not a
            // seed-compiled substitute. The CLI grants only these two files.
            let io_source=root.join("copy.bina");
            let io_package=root.join("copy.bpk");
            let input=root.join("io-input");
            let output=root.join("io-output");
            let data=(0..40000).map(|i|(i%256)as u8).collect::<Vec<_>>();
            std::fs::write(&io_source,include_str!("../../../examples/io/copy.bina")).unwrap();
            std::fs::write(&input,&data).unwrap();
            let compiled=run(&io_source,&io_package);
            assert!(compiled.status.success(),"{}",String::from_utf8_lossy(&compiled.stderr));
            let io_run=std::process::Command::new(cli).arg("run-io").arg(&io_package)
                .arg(&input).arg(&output).output().unwrap();
            assert!(io_run.status.success(),"{}",String::from_utf8_lossy(&io_run.stderr));
            assert_eq!(std::fs::read(&output).unwrap(),data);
            assert_eq!(String::from_utf8_lossy(&io_run.stdout).trim(),"40000");
            let repeated=std::process::Command::new(cli).arg("run-io").arg(&io_package)
                .arg(&input).arg(&output).output().unwrap();
            assert!(!repeated.status.success());
            assert_eq!(std::fs::read(&output).unwrap(),data);
        }
        let before=std::fs::read(root.join("bina.lock")).unwrap();
        let collision=std::process::Command::new(cli).arg("bootstrap-seed").arg(&sources).arg(&root).output().unwrap();
        assert!(!collision.status.success(),"replaced an existing compiler directory");
        assert_eq!(std::fs::read(root.join("bina.lock")).unwrap(),before);
        if generation == 3 {
            let bad_sources=dir.join("bad-sources");
            std::fs::create_dir(&bad_sources).unwrap();
            for file in std::fs::read_dir(&sources).unwrap() {
                let file=file.unwrap();
                if file.path().extension().and_then(|e|e.to_str())==Some("bina") {
                    std::fs::copy(file.path(),bad_sources.join(file.file_name())).unwrap();
                }
            }
            std::fs::write(bad_sources.join("type_rules.bina"),"fn main()->Int{true}").unwrap();
            let failed=dir.join("failed-rebuild");
            let failure=std::process::Command::new(cli).arg("bootstrap-rebuild")
                .arg(&bad_sources).arg(&root).arg(&failed).output().unwrap();
            assert!(!failure.status.success(),"accepted invalid compiler module");
            assert!(!failed.join("bina.lock").exists(),"published failed compiler lock");
            assert_eq!(std::fs::read(root.join("bina.lock")).unwrap(),before);
            assert_eq!(wide_compile(&current,"fn main()->Int{42}")?,
                Bytes::new(&compiler::compile_package(&compiler::check_source("fn main()->Int{42}")?)?)?);
        }
        previous=root;
        eprintln!("generation {generation}: public rebuild command, {} identical packages, sample=42",expected.len());
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn direct_reference_types_match_seed_packages() -> Result<(),String> {
    let (p,dir)=linked();
    let restored=compiler::load_compiled_package(&compiler::compile_package(&p)?)?;
    for policy in [&p,&restored] {
        for source in [
            include_str!("../../../examples/order-system/reference-typed.bina"),
            "pub fn same(a:Ref,b:Ref)->Bool{a==b} fn main()->Int{42}",
            "import env.get()->Ref; fn id(x:Ref)->Ref{let y:Ref=x;y} fn main()->Bool{id(env.get())==env.get()}",
            "import env.get()->Ref; fn main()->Ref{while x:Ref=env.get();false{x}}",
            "import env.get()->Ref; fn main()->Ref{if true{env.get()}else{env.get()}}",
        ] {
            let expected=compiler::compile_package(&compiler::check_source(source)?)?;
            let actual=compiler::compile_source_direct(policy,source)?;
            assert_eq!(actual,expected,"{source}");
            assert_eq!(compiler::compile_package(&compiler::load_compiled_package(&actual)?)?,actual);
        }
        for source in [
            "fn main()->Ref{1}",
            "import env.get()->Ref; fn main()->Int{env.get()+1}",
            "import env.get()->Ref; fn main()->Bool{env.get()==1}",
            "import env.get()->Ref; fn main()->Bool{env.get()<env.get()}",
            "import env.get()->Ref; fn main()->Ref{let x:Ref=1;env.get()}",
            "import env.get()->Ref; fn f(x:Ref)->Ref{x} fn main()->Ref{f(1)}",
        ] {
            assert!(compiler::check_source(source).is_err(),"{source}");
            assert!(compiler::compile_source_direct(policy,source).is_err(),"{source}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[path = "support/lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;
