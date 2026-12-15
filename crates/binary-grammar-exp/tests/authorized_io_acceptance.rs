use binary_grammar_exp::{
    compiler::{self, Bytes, HostImports, Import, Val},
    host_io::{run_io_file, StreamEffects},
};
use std::{
    fs,
    io::{self, Cursor, Read, Write},
    path::PathBuf,
};

type R<T> = Result<T, String>;

#[test]
fn no_ambient_permission_or_signature_coercion() -> R<()> {
    for source in [
        "import io.read(n:Int)->Bytes; import io.write(d:Bytes)->Int; fn main()->Int{let x:Bytes=io.read(1);0}",
        "import io.read(n:Bool)->Bytes; fn main()->Int{0}",
        "import other.read(n:Int)->Bytes; fn main()->Int{0}",
        "import io.read(n:Int)->Int; fn main()->Int{0}",
    ] {
        let p=compiler::check_source(source)?;
        let mut reader=Cursor::new(vec![42]);
        assert!(p.run().is_err());
        assert!(p.run_with_host(&mut StreamEffects::new(Some(&mut reader),None,8,8)).is_err());
        assert_eq!(reader.position(),0);
    }
    struct WrongResult;
    impl HostImports for WrongResult {
        fn supports(&self, _: &Import) -> bool {
            true
        }
        fn invoke(&mut self, _: &Import, _: &[Val]) -> R<Val> {
            Ok(Val::Int(5))
        }
    }
    let p = compiler::check_source("import io.read(n:Int)->Bytes; fn main()->Bytes{io.read(1)}")?;
    assert!(p.run_with_host(&mut WrongResult).is_err());
    Ok(())
}

struct ShortReader(Cursor<Vec<u8>>);
impl Read for ShortReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(7);
        self.0.read(&mut buf[..n])
    }
}
#[derive(Default)]
struct ShortWriter(Vec<u8>);
impl Write for ShortWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = buf.len().min(3);
        self.0.extend_from_slice(&buf[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn checked_guest_handles_short_io_and_budgets() -> R<()> {
    let seed = compiler::check_source(include_str!("../../../examples/io/copy.bina"))?;
    let checked = compiler::load_compiled_package(&compiler::compile_package(&seed)?)?;
    let data = (0..119).map(|v| v as u8).collect::<Vec<_>>();
    let mut input = ShortReader(Cursor::new(data.clone()));
    let mut output = ShortWriter::default();
    assert_eq!(
        checked.run_with_host(&mut StreamEffects::new(
            Some(&mut input),
            Some(&mut output),
            4096,
            256
        ))?,
        Val::Int(119)
    );
    assert_eq!(output.0, data);
    for (source, bytes, calls) in [
        (
            "import io.read(n:Int)->Bytes; fn main()->Bytes{io.read(65537)}",
            100000,
            10,
        ),
        (
            "import io.read(n:Int)->Bytes; fn main()->Bytes{io.read(-1)}",
            100000,
            10,
        ),
        (
            "import io.read(n:Int)->Bytes; fn main()->Bytes{io.read(0)}",
            100000,
            10,
        ),
        (
            "import io.read(n:Int)->Bytes; fn main()->Bytes{io.read(5)}",
            4,
            10,
        ),
        (
            "import io.write(d:Bytes)->Int; fn main()->Int{io.write(bytes(0x01))}",
            8,
            0,
        ),
    ] {
        let p = compiler::check_source(source)?;
        let mut reader = Cursor::new(vec![0; 16]);
        let mut writer = Vec::new();
        assert!(
            p.run_with_host(&mut StreamEffects::new(
                Some(&mut reader),
                Some(&mut writer),
                bytes,
                calls
            ))
            .is_err(),
            "{source}"
        );
        assert_eq!(reader.position(), 0);
        assert!(writer.is_empty());
    }
    Ok(())
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "bina-io-acceptance-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn file_publication_is_all_or_nothing() -> R<()> {
    let dir = Temp::new();
    let input = dir.0.join("input");
    let output = dir.0.join("output");
    fs::write(&input, [0, 255, 1, 2]).unwrap();
    for src in [
        "import io.write(d:Bytes)->Int; fn main()->Int{let n:Int=io.write(bytes(0x4142));byte_at(bytes(0x),0)}",
        "import io.write(d:Bytes)->Int; import io.read(n:Int)->Bytes; fn main()->Int{let n:Int=io.write(bytes(0x4142));byte_len(io.read(65537))}",
        "import io.write(d:Bytes)->Int; import disk.open(n:Int)->Int; fn main()->Int{io.write(bytes(0x4142))}",
    ] {
        let p=compiler::check_source(src)?;
        assert!(run_io_file(&p,&input,&output).is_err(),"{src}");
        assert!(!output.exists());
        assert_eq!(fs::read(&input).unwrap(),[0,255,1,2]);
    }
    let p=compiler::check_source("import io.read(n:Int)->Bytes; import io.write(d:Bytes)->Int; fn main()->Int{io.write(io.read(4))}")?;
    assert_eq!(run_io_file(&p, &input, &output)?, Val::Int(4));
    assert_eq!(fs::read(&output).unwrap(), [0, 255, 1, 2]);
    assert!(run_io_file(&p, &input, &output).is_err());
    assert_eq!(fs::read(&output).unwrap(), [0, 255, 1, 2]);
    assert!(run_io_file(&p, &input, &input).is_err());
    assert_eq!(fs::read(&input).unwrap(), [0, 255, 1, 2]);
    Ok(())
}

#[test]
fn guest_effect_calls_share_runtime_fuel() -> R<()> {
    let p=compiler::check_source("import io.write(d:Bytes)->Int; fn main()->Int{while n:Int=0;n<4096{n+io.write(bytes(0x01))}}")?;
    let mut output = Vec::new();
    assert!(p
        .run_with_host(&mut StreamEffects::new(
            None,
            Some(&mut output),
            65536,
            10000
        ))
        .is_err());
    assert!(output.len() > 0 && output.len() < 4096);
    let p = compiler::check_source("import io.read(n:Int)->Bytes; fn main()->Bytes{io.read(1)}")?;
    let mut input = Cursor::new(vec![42]);
    assert_eq!(
        p.run_with_host(&mut StreamEffects::new(Some(&mut input), None, 1, 1))?,
        Val::Bytes(Bytes::new(&[42])?)
    );
    Ok(())
}

#[test]
fn third_generation_compiles_and_executes_authorized_file_copy() -> R<()> {
    let dir = Temp::new();
    let cli = env!("CARGO_BIN_EXE_bina");
    let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bootstrap");
    let run = |args: &[&std::ffi::OsStr]| -> R<std::process::Output> {
        std::process::Command::new(cli)
            .args(args)
            .output()
            .map_err(|e| e.to_string())
    };
    let expect = |args: &[&std::ffi::OsStr]| -> R<std::process::Output> {
        let result = run(args)?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).into_owned());
        }
        Ok(result)
    };
    let arg = std::ffi::OsStr::new;
    let mut prev = dir.0.join("stage-0");
    expect(&[arg("bootstrap-seed"), sources.as_os_str(), prev.as_os_str()])?;
    for generation in 1..=3 {
        let next = dir.0.join(format!("stage-{generation}"));
        expect(&[
            arg("bootstrap-rebuild"),
            sources.as_os_str(),
            prev.as_os_str(),
            next.as_os_str(),
        ])?;
        assert_eq!(
            fs::read(next.join("bina.lock")).unwrap(),
            fs::read(prev.join("bina.lock")).unwrap()
        );
        fs::remove_dir_all(&prev).unwrap();
        prev = next;
    }
    let source = sources.join("../io/copy.bina");
    let package = dir.0.join("copy.bpk");
    expect(&[
        arg("package-compile-direct"),
        prev.join("cache").as_os_str(),
        prev.join("bina.lock").as_os_str(),
        arg("app"),
        source.as_os_str(),
        package.as_os_str(),
    ])?;
    let bytes = fs::read(&package).unwrap();
    let program = compiler::load_compiled_package(&bytes)?;
    assert_eq!(program.imports().len(), 2);
    assert!(program.run().is_err());
    fs::remove_dir_all(&prev).unwrap();
    let input = dir.0.join("input.bin");
    let output = dir.0.join("output.bin");
    let data = (0..48 * 1024 + 17)
        .map(|i| (i % 256) as u8)
        .collect::<Vec<_>>();
    fs::write(&input, &data).unwrap();
    let result = expect(&[
        arg("run-io"),
        package.as_os_str(),
        input.as_os_str(),
        output.as_os_str(),
    ])?;
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).trim(),
        data.len().to_string()
    );
    assert_eq!(fs::read(&output).unwrap(), data);
    assert!(!run(&[
        arg("run-io"),
        package.as_os_str(),
        input.as_os_str(),
        output.as_os_str()
    ])?
    .status
    .success());
    assert_eq!(fs::read(&output).unwrap(), data);
    fs::write(&input, vec![7; 70 * 1024]).unwrap();
    let failed = dir.0.join("failed.bin");
    assert!(!run(&[
        arg("run-io"),
        package.as_os_str(),
        input.as_os_str(),
        failed.as_os_str()
    ])?
    .status
    .success());
    assert!(
        !failed.exists(),
        "partial output published after budget exhaustion"
    );
    eprintln!("Third-generation checked package {} bytes copied {} binary bytes without compiler cache; over-budget output rejected.",bytes.len(),data.len());
    Ok(())
}
