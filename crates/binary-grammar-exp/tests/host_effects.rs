use binary_grammar_exp::{
    compiler::{self, HostImports, Import, Val},
    host_io::{run_io_file, StreamEffects},
};
use std::io::{Cursor, Read, Write};
const COPY: &str = include_str!("../../../examples/io/copy-checked.bina");

fn checked(src: &str) -> Result<compiler::Program, String> {
    compiler::load_compiled_package(&compiler::compile_package(&compiler::check_source(src)?)?)
}
#[test]
fn explicit_stream_imports_and_partial_transfers() -> Result<(), String> {
    struct ShortWriter(Vec<u8>);
    impl Write for ShortWriter {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            let n = data.len().min(17);
            self.0.extend_from_slice(&data[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let program = checked(COPY)?;
    assert!(program.run().is_err());
    assert!(program.require_linked().is_err());
    let data: Vec<u8> = (0..4097).map(|i| (i % 256) as u8).collect();
    let mut input = Cursor::new(data.clone());
    let mut output = ShortWriter(Vec::new());
    let mut grant = StreamEffects::new(Some(&mut input), Some(&mut output), 16384, 1024);
    assert_eq!(
        program.run_with_host(&mut grant)?,
        Val::Int(data.len() as i64)
    );
    assert_eq!(grant.remaining_bytes(), 16384 - 2 * data.len());
    assert_eq!(output.0, data);
    Ok(())
}

#[test]
fn capability_validation_precedes_effects() -> Result<(), String> {
    let mut input = Cursor::new(vec![1, 2, 3]);
    let mut output = Vec::new();
    for src in [
        "import io.read(n:Int)->Bytes; import io.open(n:Int)->Int; fn main()->Int{byte_len(io.read(1))}",
        "import io.read(n:Int)->Int; fn main()->Int{io.read(1)}",
        "import other.read(n:Int)->Bytes; fn main()->Int{byte_len(other.read(1))}",
    ] {
        let p=checked(src)?;
        assert!(p.run_with_host(&mut StreamEffects::new(Some(&mut input),Some(&mut output),64,4)).is_err());
        assert_eq!(input.position(),0);
        assert!(output.is_empty());
    }
    assert!(checked(COPY)?
        .run_with_host(&mut StreamEffects::new(Some(&mut input), None, 64, 4))
        .is_err());
    assert_eq!(input.position(), 0);
    for src in [
        "import io.read(n:Int)->Bytes; fn main()->Int{byte_len(io.read(0))}",
        "import io.read(n:Int)->Bytes; fn main()->Int{byte_len(io.read(65537))}",
        "import io.read(n:Int)->Bytes; fn main()->Int{byte_len(io.read(0-1))}",
        "import io.read(n:Int)->Bytes; fn main()->Int{byte_len(io.read(5))}",
    ] {
        assert!(checked(src)?
            .run_with_host(&mut StreamEffects::new(Some(&mut input), None, 4, 1))
            .is_err());
        assert_eq!(input.position(), 0);
    }
    let p = checked(
        "import io.read(n:Int)->Bytes; fn main()->Int{byte_len(io.read(1))+byte_len(io.read(1))}",
    )?;
    assert!(p
        .run_with_host(&mut StreamEffects::new(Some(&mut input), None, 64, 1))
        .is_err());
    assert_eq!(input.position(), 1);
    struct Wrong;
    impl HostImports for Wrong {
        fn supports(&self, _: &Import) -> bool {
            true
        }
        fn invoke(&mut self, _: &Import, _: &[Val]) -> Result<Val, String> {
            Ok(Val::Bool(true))
        }
    }
    assert!(p
        .run_with_host(&mut Wrong)
        .unwrap_err()
        .contains("result type"));
    Ok(())
}

#[test]
fn actual_file_atomic_publication() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "bina-io-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&root)?;
    let input = root.join("input");
    let out = root.join("output");
    let data: Vec<u8> = (0..40000).map(|i| (i % 256) as u8).collect();
    std::fs::write(&input, &data)?;
    let program = checked(COPY)?;
    assert_eq!(run_io_file(&program, &input, &out)?, Val::Int(40000));
    assert_eq!(std::fs::read(&out)?, data);
    assert!(run_io_file(&program, &input, &out).is_err());
    let failed = root.join("failed");
    let bad=checked("import io.write(b:Bytes)->Int; fn main()->Int{let n:Int=io.write(bytes(0x6162));let ok:Bool=assert(false,\"cancel output\");n}")?;
    let error=run_io_file(&bad,&input,&failed).unwrap_err();
    assert!(error.contains("USER_ASSERT: cancel output"),"{error}");
    assert!(!failed.exists());
    std::fs::write(&input, vec![1; 70000])?;
    assert!(run_io_file(&program, &input, &failed).is_err());
    assert!(!failed.exists());
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn real_loopback_stream() -> Result<(), Box<dyn std::error::Error>> {
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::time::Duration;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let mut client = TcpStream::connect(listener.local_addr()?)?;
    let (mut server, _) = listener.accept()?;
    client.set_read_timeout(Some(Duration::from_secs(2)))?;
    server.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut tx = server.try_clone()?;
    let data = b"\x00Bina\xff";
    client.write_all(data)?;
    client.shutdown(Shutdown::Write)?;
    let program = checked(COPY)?;
    assert_eq!(
        program.run_with_host(&mut StreamEffects::new(
            Some(&mut server),
            Some(&mut tx),
            4096,
            32
        ))?,
        Val::Int(data.len() as i64)
    );
    tx.shutdown(Shutdown::Write)?;
    let mut response = Vec::new();
    client.read_to_end(&mut response)?;
    assert_eq!(response, data);
    Ok(())
}


#[test]
fn checked_copy_stalled_writer_reports_real_assertion() -> Result<(),String> {
    struct Stalled;
    impl Write for Stalled {
        fn write(&mut self,_data:&[u8])->std::io::Result<usize>{Ok(0)}
        fn flush(&mut self)->std::io::Result<()>{Ok(())}
    }
    let mut input=Cursor::new(b"abc");
    let mut writer=Stalled;
    let p=checked(COPY)?;
    let error=p.run_with_host(&mut StreamEffects::new(Some(&mut input),Some(&mut writer),4096,20)).unwrap_err();
    assert!(error.contains("USER_ASSERT: write made no progress"),"{error}");
    Ok(())
}
