use binary_grammar_exp::{compiler::{self, Val},host_io::{run_stdio,StreamEffects},compiler::HostImports};
use std::{fs,io::{self,Cursor,Read,Write},path::PathBuf,process::{Command,Output,Stdio}};

const ADD:&str=include_str!("../../../examples/io/a-plus-b.bina");
fn checked(source:&str)->compiler::Program {
    let p=compiler::check_source(source).unwrap_or_else(|e|panic!("{source}: {e}"));
    compiler::load_compiled_package(&compiler::compile_package(&p).unwrap()).unwrap()
}
struct Temp(PathBuf);
impl Temp{
    fn new()->Self{
        let p=std::env::temp_dir().join(format!("bina-stdio-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&p).unwrap();Self(p)
    }
}
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn cli(args:&[&str])->Output{Command::new(env!("CARGO_BIN_EXE_bina")).args(args).output().unwrap()}
fn pipe(args:&[&str],input:&[u8])->Output{
    let mut child=Command::new(env!("CARGO_BIN_EXE_bina")).args(args)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut writer=child.stdin.take().unwrap();
    // For preflight-denied programs the pipe may be closed without reading.
    let _=writer.write_all(input);
    drop(writer);
    child.wait_with_output().unwrap()
}
fn failed(out:Output,reason:&str){
    assert!(!out.status.success(),"{out:?}");
    assert!(out.stdout.is_empty(),"unexpected normal stdout: {:?}",out.stdout);
    assert!(String::from_utf8_lossy(&out.stderr).contains(reason),"{out:?}");
}

#[test]
fn actual_source_graph_checked_program_and_pipe_addition(){
    let t=Temp::new();let src=t.0.join("add.bina");let net=t.0.join("add.bnet");let pkg=t.0.join("add.bpk");
    fs::write(&src,ADD).unwrap();
    assert!(cli(&["store-file",src.to_str().unwrap(),net.to_str().unwrap()]).status.success());
    assert!(cli(&["package-compile-ir",net.to_str().unwrap(),pkg.to_str().unwrap()]).status.success());
    let file=pkg.to_str().unwrap();
    for (input,expected) in [
        (b"3 5\n".as_slice(),b"8\n".as_slice()),
        (b"  -3\t+5",b"2\n"),
        (b"\x0b-9223372036854775808\x0c0\r\n",b"-9223372036854775808\n"),
        (b"0 -0",b"0\n"),
    ]{
        let out=pipe(&["run-stdio",file],input);
        assert!(out.status.success(),"{out:?}");assert_eq!(out.stdout,expected);assert!(out.stderr.is_empty());
    }
    for (input,reason) in [
        (b"".as_slice(),"integer missing"),
        (b"3\n","integer missing"),
        (b"3 nope\n","invalid decimal integer text"),
        (b"3 5\x00\n","invalid decimal integer text"),
        (b"9223372036854775808 1\n","decimal integer overflow"),
        (b"9223372036854775807 1\n","integer overflow"),
        (b"-9223372036854775809 1\n","decimal integer overflow"),
    ]{
        failed(pipe(&["run-stdio",file],input),reason);
    }
    failed(pipe(&["run",file],b"3 5\n"),"unresolved package imports");
    let input=t.0.join("input");let out=t.0.join("file-output");
    fs::write(&input,b"3 5\n").unwrap();
    let legacy=cli(&["run-io",file,input.to_str().unwrap(),out.to_str().unwrap()]);
    assert!(!legacy.status.success());assert!(!out.exists());
    assert!(String::from_utf8_lossy(&legacy.stderr).contains("ungranted host import io.read_int"));
    let raw="import io.read(n:Int)->Bytes;import io.write(b:Bytes)->Int;fn main()->Int{io.write(io.read(32))}";
    let pkg=t.0.join("raw.bpk");
    fs::write(&pkg,compiler::compile_package(&compiler::check_source(raw).unwrap()).unwrap()).unwrap();
    let data=[0u8,255,1,10];
    let out=pipe(&["run-stdio",pkg.to_str().unwrap()],&data);
    assert!(out.status.success(),"{out:?}");assert_eq!(out.stdout,data);assert!(out.stderr.is_empty());
    let pure=t.0.join("pure.bpk");
    fs::write(&pure,compiler::compile_package(&compiler::check_source("fn main()->Int{42}").unwrap()).unwrap()).unwrap();
    let out=pipe(&["run-stdio",pure.to_str().unwrap()],b"ignored");
    assert!(out.status.success());assert!(out.stdout.is_empty());
    assert_eq!(cli(&["run",pure.to_str().unwrap()]).stdout,b"42\n");
    let abort=t.0.join("abort.bpk");
    let source="import io.write(b:Bytes)->Int;fn main()->Int{let n:Int=io.write(\"staged\");let valid:Bool=assert(false,\"abort\");n}";
    fs::write(&abort,compiler::compile_package(&compiler::check_source(source).unwrap()).unwrap()).unwrap();
    failed(pipe(&["run-stdio",abort.to_str().unwrap()],b""),"USER_ASSERT: abort");
}

#[test]
fn short_read_raw_mix_and_local_arena_share_one_invocation(){
    struct OneByte<R>(R);
    impl<R:Read> Read for OneByte<R>{
        fn read(&mut self,b:&mut [u8])->io::Result<usize>{
            let n=b.len().min(1);self.0.read(&mut b[..n])
        }
    }
    let mut input=OneByte(Cursor::new(b"-3 +5\n"));let mut out=Vec::new();
    assert_eq!(run_stdio(&checked(ADD),Some(&mut input),&mut out).unwrap(),Val::Int(2));
    assert_eq!(out,b"2\n");
    let src=r#"import io.read_int()->Int; import io.read(n:Int)->Bytes; import io.write(data:Bytes)->Int;
fn main()->Int{let first:Int=io.read_int();let left:Bytes=io.read(1);let second:Int=io.read_int();let tail:Bytes=io.read(2);io.write(byte_concat(byte_concat(int.format(first+second),left),tail))}"#;
    let mut input=Cursor::new(b"3  5\r\nX");let mut out=Vec::new();
    assert_eq!(run_stdio(&checked(src),Some(&mut input),&mut out).unwrap(),Val::Int(4));
    assert_eq!(out,b"8 \nX");
    // Vec protected foreach still uses the same Arena and TextWork.
    let src=r#"import io.read_int()->Int; import io.write(b:Bytes)->Int;
fn main()->Int{let v=vec.new();let a:Int=io.read_int();let b:Int=io.read_int();let x:Bool=vec.push(v,a);let y:Bool=vec.push(v,b);for item in v{io.write(byte_push(int.format(item),10))}}"#;
    let mut input=Cursor::new(b"3 5");let mut out=Vec::new();
    assert_eq!(run_stdio(&checked(src),Some(&mut input),&mut out).unwrap(),Val::Int(2));
    assert_eq!(out,b"3\n5\n");
    // Raw binary output is exact; main return is not automatically emitted.
    let src="import io.read(n:Int)->Bytes;import io.write(b:Bytes)->Int;fn main()->Int{io.write(io.read(16))}";
    let data=[0u8,255,1,10];let mut input=Cursor::new(data);let mut out=Vec::new();
    assert_eq!(run_stdio(&checked(src),Some(&mut input),&mut out).unwrap(),Val::Int(4));
    assert_eq!(out,data);
}

#[test]
fn bounded_int_token_and_shared_stream_budgets(){
    let mut good=vec![b'0';255];good.extend(b"3 5\n");
    let mut input=Cursor::new(good);let mut out=Vec::new();
    assert!(run_stdio(&checked(ADD),Some(&mut input),&mut out).is_ok());assert_eq!(out,b"8\n");
    let mut bad=vec![b'0';256];bad.extend(b"3 5\n");
    let mut input=Cursor::new(bad);let mut out=Vec::new();
    assert!(run_stdio(&checked(ADD),Some(&mut input),&mut out).unwrap_err().contains("256-byte limit"));
    assert!(out.is_empty());
    let mut data=vec![b' ';1024];data.extend(b"3 5");
    let mut input=Cursor::new(data);let mut out=Vec::new();
    assert!(run_stdio(&checked(ADD),Some(&mut input),&mut out).unwrap_err().contains("stream call budget exceeded"));
    assert_eq!(input.position(),1024);assert!(out.is_empty());
    let src="import io.read(n:Int)->Bytes;import io.write(b:Bytes)->Int;fn main()->Int{let a:Bytes=io.read(65536);let b:Bytes=io.read(65536);io.write(bytes(0x61))}";
    let mut input=Cursor::new(vec![0;128*1024]);let mut out=Vec::new();
    assert!(run_stdio(&checked(src),Some(&mut input),&mut out).unwrap_err().contains("byte budget"));
    assert_eq!(input.position(),128*1024);assert!(out.is_empty());
}
#[test]
fn preflight_denies_unknown_unused_wrong_signature_no_input_and_ref_escape(){
    for (src,reason) in [
        ("import evil.read()->Int;import io.read_int()->Int;fn main()->Int{if false{evil.read()}else{io.read_int()}}","ungranted host import evil.read"),
        ("import io.read_int()->Bool;fn main()->Bool{io.read_int()}","ungranted host import io.read_int"),
        ("import io.read_int()->Int;import graph.open()->Int;fn main()->Int{if true{io.read_int()}else{graph.open()}}","ungranted host import graph.open"),
        ("import io.read_int()->Int;fn main()->Ref{let n:Int=io.read_int();vec.new()}","handles cannot escape"),
    ]{
        let mut input=Cursor::new(b"3 5");let mut out=Vec::new();
        let e=run_stdio(&checked(src),Some(&mut input),&mut out).unwrap_err();
        assert!(e.contains(reason),"{e}");assert_eq!(input.position(),0);assert!(out.is_empty());
    }
    let mut out=Vec::new();
    assert!(run_stdio(&checked(ADD),None,&mut out).unwrap_err().contains("ungranted host import io.read_int"));
    // Old StreamEffects alone must not gain read_int.
    let mut input=Cursor::new(b"3 5");let mut legacy=Vec::new();
    let host=StreamEffects::new(Some(&mut input),Some(&mut legacy),128*1024,1024);
    let import=compiler::Import{alias:"io".into(),name:"read_int".into(),parameters:vec![],returns:compiler::Ty::Int};
    assert!(!host.supports(&import));
    assert!(compiler::check_source("fn main()->Int{io.read_int()}").is_err());
}
#[test]
fn staged_output_is_discarded_on_failure_and_publication_may_be_partial(){
    let src="import io.write(b:Bytes)->Int;fn main()->Int{let n:Int=io.write(\"partial\");let ok:Bool=assert(false,\"cancel output\");n}";
    let mut out=Vec::new();
    assert!(run_stdio(&checked(src),None,&mut out).unwrap_err().contains("USER_ASSERT: cancel output"));
    assert!(out.is_empty());
    struct BrokenReader;
    impl Read for BrokenReader{fn read(&mut self,_b:&mut[u8])->io::Result<usize>{Err(io::Error::new(io::ErrorKind::Other,"read failed"))}}
    let src="import io.write(b:Bytes)->Int;import io.read_int()->Int;fn main()->Int{let n:Int=io.write(\"partial\");io.read_int()}";
    let mut input=BrokenReader;let mut out=Vec::new();
    assert!(run_stdio(&checked(src),Some(&mut input),&mut out).unwrap_err().contains("read failed"));
    assert!(out.is_empty());
    struct BrokenWriter(Vec<u8>);
    impl Write for BrokenWriter{
        fn write(&mut self,b:&[u8])->io::Result<usize>{
            if self.0.is_empty(){self.0.push(b[0]);Ok(1)}else{Err(io::Error::new(io::ErrorKind::BrokenPipe,"broken"))}
        }
        fn flush(&mut self)->io::Result<()>{Ok(())}
    }
    let src="import io.write(b:Bytes)->Int;fn main()->Int{io.write(\"abc\")}";
    let mut output=BrokenWriter(Vec::new());
    assert!(run_stdio(&checked(src),None,&mut output).unwrap_err().contains("output may be partial"));
    assert_eq!(output.0,b"a");
}

#[test]
fn typed_bytes_collections_do_not_grant_implicit_io() {
    let t=Temp::new();
    let source=t.0.join("pipe-words.bina");let net=t.0.join("pipe-words.bnet");let pkg=t.0.join("pipe-words.bpk");
    let code=r#"import io.read(n:Int)->Bytes;import io.write(b:Bytes)->Int;
fn main()->Int{
  let words=vec_bytes.new(); let counts=hashmap_bytes_int.new();
  let input:Bytes=io.read(16);let p:Bool=vec_bytes.push(words,input);
  let w:Bytes=vec_bytes.get(words,0);
  let inserted:Bool=hashmap_bytes_int.set(counts,w,1);
  io.write(byte_concat(vec_bytes.pop(words),int.format(hashmap_bytes_int.get(counts,input))))
}"#;
    fs::write(&source,code).unwrap();
    assert!(cli(&["store-file",source.to_str().unwrap(),net.to_str().unwrap()]).status.success());
    assert!(cli(&["package-compile-ir",net.to_str().unwrap(),pkg.to_str().unwrap()]).status.success());
    let file=pkg.to_str().unwrap();
    failed(cli(&["run",file]),"unresolved package imports");
    let output=pipe(&["run-stdio",file],"中文🙂".as_bytes());
    assert!(output.status.success(),"{output:?}");
    assert_eq!(output.stdout,"中文🙂1".as_bytes());
}
