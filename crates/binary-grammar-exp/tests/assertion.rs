use binary_grammar_exp::compiler::{self,Val};
use std::{fs,path::PathBuf,process::{Command,Output}};
struct Temp(PathBuf);
impl Temp {
    fn new()->Self {
        let p=std::env::temp_dir().join(format!("bina-assert-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&p).unwrap(); Self(p)
    }
}
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn cli(a:&[&str])->Output{Command::new(env!("CARGO_BIN_EXE_bina")).args(a).output().unwrap()}
fn failure(r:Output,expected:&str){
    let e=String::from_utf8_lossy(&r.stderr);
    assert!(!r.status.success() && e.contains(expected),"{expected}: {e}");
    assert!(r.stdout.is_empty(),"unexpected success output");
}
#[test]
fn assert_source_graph_checked_rust_aot_and_eager_errors_agree(){
    let long="fn main()->Bool{let b:Bytes=while b:Bytes=\"\";byte_len(b)<257{byte_push(b,97)};assert(true,b)}";
    let valid_long="fn main()->Bool{let b:Bytes=while b:Bytes=\"\";byte_len(b)<256{byte_push(b,97)};assert(true,b)}";
    let cases=[
        ("fn main()->Bool{assert(true,\"ready\")}",Ok(Val::Bool(true))),
        ("fn main()->Bool{assert(false,\"库存不足\")}",Err("USER_ASSERT: 库存不足")),
        ("fn main()->Bool{if false{assert(false,\"not reached\")}else{true}}",Ok(Val::Bool(true))),
        ("fn main()->Bool{assert(true,bytes(0xff))}",Err("invalid assertion message: expected valid UTF-8")),
        ("fn main()->Bool{assert(false,bytes(0x610a62))}",Err("invalid assertion message: control or direction characters")),
        ("fn main()->Bool{assert(true,bytes(0xe280ae))}",Err("invalid assertion message: control or direction characters")),
        ("fn main()->Bool{assert(false,bytes(0x))}",Err("invalid assertion message: expected 1..=256 UTF-8 bytes")),
        (long,Err("invalid assertion message: expected 1..=256 UTF-8 bytes")),
        (valid_long,Ok(Val::Bool(true))),
        ("fn main()->Bool{assert(true,let x:Int=byte_at(bytes(0x),0);\"message\")}",Err("byte index out of bounds")),
        ("fn main()->Bool{assert(1/0==0,let x:Int=byte_at(bytes(0x),0);\"message\")}",Err("integer division by zero")),
    ];
    let t=Temp::new();
    for (i,(src,expected)) in cases.into_iter().enumerate(){
        let checked=compiler::check_source(src).unwrap_or_else(|e|panic!("{src}: {e}"));
        let code=compiler::compile_package(&checked).unwrap();
        let decoded=compiler::load_compiled_package(&code).unwrap();
        for program in [&checked,&decoded] {
            match &expected{
                Ok(v)=>assert_eq!(&program.run().unwrap(),v),
                Err(e)=>assert!(program.run().unwrap_err().contains(e),"{src}"),
            }
        }
        let file=t.0.join(format!("{i}.bina"));let net=t.0.join(format!("{i}.bnet"));
        let pkg=t.0.join(format!("{i}.bpk"));let exe=t.0.join(format!("{i}{}",if cfg!(windows){".exe"}else{""}));
        fs::write(&file,src).unwrap();
        let f=file.to_str().unwrap();
        assert!(cli(&["store-file",f,net.to_str().unwrap()]).status.success());
        assert!(cli(&["package-compile-ir",net.to_str().unwrap(),pkg.to_str().unwrap()]).status.success());
        let built=cli(&["build",f,exe.to_str().unwrap()]);
        assert!(built.status.success(),"{src}: {}",String::from_utf8_lossy(&built.stderr));
        for out in [cli(&["run",f]),cli(&["run",pkg.to_str().unwrap()]),Command::new(&exe).output().unwrap()]{
            match &expected{
                Ok(v)=>{assert!(out.status.success(),"{src}: {}",String::from_utf8_lossy(&out.stderr));assert_eq!(String::from_utf8_lossy(&out.stdout).trim(),v.to_string());}
                Err(e)=>failure(out,e),
            }
        }
    }
}
#[test]
fn assert_type_spans_runtime_location_and_unsupported_profiles(){
    for src in ["fn main()->Bool{assert(1,\"no\")}","fn main()->Bool{assert(true,7)}"]{
        let diag=compiler::check_source_diagnostic(src).err().unwrap();
        assert!(diag.message.contains("Bool and Bytes"),"{}",diag.message);
        let span=diag.span.unwrap();
        assert_eq!(&src[span.start_byte..span.end_byte],src.split_once('{').unwrap().1.trim_end_matches('}'));
    }
    for src in ["fn main()->Bool{assert(true)}","fn main()->Bool{assert(true,\"a\",\"b\")}"]{
        assert!(compiler::check_source(src).is_err());
    }
    let t=Temp::new();let file=t.0.join("fault.bina");
    fs::write(&file,"fn fail()->Bool{\n  assert(false,\"denied\")\n}\nfn main()->Bool{fail()}").unwrap();
    let out=cli(&["run",file.to_str().unwrap()]);
    let e=String::from_utf8_lossy(&out.stderr);
    assert!(e.contains(":2:3: runtime: USER_ASSERT: denied"),"{e}");
    assert!(e.contains("call chain:"),"{e}");
    let p=compiler::check_source("pub fn test()->Bool{assert(true,\"yes\")}fn main()->Bool{test()}").unwrap();
    let bytes=compiler::compile_package(&p).unwrap();
    let dummy=compiler::check_source("fn main()->Int{0}").unwrap();
    assert!(compiler::emit_arm64_subset(&dummy,&bytes).unwrap_err().contains("does not support assert"));
    assert!(compiler::emit_arm64_export(&dummy,&bytes,"test").unwrap_err().contains("does not support assert"));
}
#[test]
fn assertion_checked_io_cli_preserves_staged_publication(){
    let t=Temp::new();let input=t.0.join("in");let output=t.0.join("out");
    let copy=include_str!("../../../examples/io/copy-checked.bina");
    let data:Vec<u8>=(0..40000).map(|i|(i%256)as u8).collect();
    fs::write(&input,&data).unwrap();
    let bytes=compiler::compile_package(&compiler::check_source(copy).unwrap()).unwrap();
    let pkg=t.0.join("copy.bpk");fs::write(&pkg,bytes).unwrap();
    let args=["run-io",pkg.to_str().unwrap(),input.to_str().unwrap(),output.to_str().unwrap()];
    let result=cli(&args);assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(),"40000");
    assert_eq!(fs::read(&output).unwrap(),data);
    assert!(!cli(&args).status.success());
    // Preserve legacy self-hosted fixture and run-io package protocol.
    let legacy=include_str!("../../../examples/io/copy.bina");
    let legacy_pkg=t.0.join("legacy.bpk");let legacy_out=t.0.join("legacy-out");
    fs::write(&legacy_pkg,compiler::compile_package(&compiler::check_source(legacy).unwrap()).unwrap()).unwrap();
    let result=cli(&["run-io",legacy_pkg.to_str().unwrap(),input.to_str().unwrap(),legacy_out.to_str().unwrap()]);
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    assert_eq!(fs::read(legacy_out).unwrap(),data);
    let failed=t.0.join("failed");
    let bad="import io.write(data:Bytes)->Int;fn main()->Int{let n:Int=io.write(\"partial\");let ok:Bool=assert(false,\"cancel output\");n}";
    let pkg=t.0.join("bad.bpk");fs::write(&pkg,compiler::compile_package(&compiler::check_source(bad).unwrap()).unwrap()).unwrap();
    failure(cli(&["run-io",pkg.to_str().unwrap(),input.to_str().unwrap(),failed.to_str().unwrap()]),"USER_ASSERT: cancel output");
    assert!(!failed.exists());
}

#[path="support/lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;

#[test]
fn assertion_strict_frontend_and_writer_fail_closed(){
    let src="fn main()->Bool{assert(true,bytes(0x61))}";
    let without_main=|s:&'static str|s.rsplit_once("\nfn main(").unwrap().0;
    let scanner=compiler::check_source(&format!("{}\n{}\n{}",
        without_main(include_str!("../../../examples/bootstrap/lexer_chars.bina")),
        without_main(include_str!("../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens())).unwrap();
    let parser=compiler::check_source(include_str!("../../../examples/bootstrap/parser_expression.bina")).unwrap();
    let err=compiler::check_source_with_bina_strict(src,&scanner,&parser).err().expect("strict assert unexpectedly accepted");
    assert!(err.contains("assert")||err.contains("strict Bina"),"{err}");
    let p=compiler::check_source(src).unwrap();
    let ids=compiler::check_source(include_str!("../../../examples/bootstrap/canonical_ids.bina")).unwrap();
    let writer=compiler::check_source(include_str!("../../../examples/bootstrap/package_writer.bina")).unwrap();
    let err=compiler::compile_package_with_bina_writer(&p,&ids,&writer).unwrap_err();
    assert!(err.contains("does not support assert"),"{err}");
    assert!(p.emit_native_library_rust("assert_test").is_err());
}
