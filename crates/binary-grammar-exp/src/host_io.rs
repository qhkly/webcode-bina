//! Stage-0 byte I/O for the trusted host. The caller supplies already-opened
//! streams; this module cannot resolve paths, open files or make connections.
//! This is a host primitive, not yet a callable Bina-language effect.
use std::io::{self, Read, Write};

/// A per-operation allocation limit, independent of the execution budget.
pub const MAX_CHUNK: usize = 64 * 1024;

/// Bounded transfer budget, shared across reads and writes by the host.
#[derive(Debug)]
pub struct ByteBudget {
    remaining: usize,
}
impl ByteBudget {
    pub fn new(bytes: usize) -> Self {
        Self { remaining: bytes }
    }
    pub fn remaining(&self) -> usize {
        self.remaining
    }
    fn reserve(&mut self, len: usize) -> io::Result<()> {
        if len == 0 || len > MAX_CHUNK || len > self.remaining {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid or exhausted byte budget",
            ));
        }
        self.remaining -= len;
        Ok(())
    }
    /// An empty successful result denotes EOF. Errors conservatively consume
    /// the reservation; no claim is made about external side effects.
    pub fn read_chunk(&mut self, stream: &mut (impl Read + ?Sized), len: usize) -> io::Result<Vec<u8>> {
        self.reserve(len)?;
        let mut bytes = vec![0; len];
        let n = stream.read(&mut bytes)?;
        if n > len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid read count",
            ));
        }
        self.remaining += len - n;
        bytes.truncate(n);
        Ok(bytes)
    }
    /// Returns actual written bytes; callers explicitly handle short writes.
    pub fn write_chunk(&mut self, stream: &mut (impl Write + ?Sized), bytes: &[u8]) -> io::Result<usize> {
        self.reserve(bytes.len())?;
        let n = stream.write(bytes)?;
        if n > bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid write count",
            ));
        }
        self.remaining += bytes.len() - n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn binary_round_trip_and_eof() {
        let original = [0, 255, 128, 10];
        let mut input = Cursor::new(original);
        let mut output = Vec::new();
        let mut budget = ByteBudget::new(16);
        let bytes = budget.read_chunk(&mut input, 8).unwrap();
        assert_eq!(bytes, original);
        assert_eq!(budget.write_chunk(&mut output, &bytes).unwrap(), 4);
        assert!(budget.read_chunk(&mut input, 8).unwrap().is_empty());
        assert_eq!(output, original);
        assert_eq!(budget.remaining(), 8);
    }
    #[test]
    fn reject_before_touching_stream() {
        let mut input = Cursor::new([1, 2, 3]);
        let mut output = Vec::new();
        let mut budget = ByteBudget::new(2);
        assert!(budget.read_chunk(&mut input, 3).is_err());
        assert!(budget.read_chunk(&mut input, 0).is_err());
        assert!(budget.read_chunk(&mut input, MAX_CHUNK + 1).is_err());
        assert!(budget.write_chunk(&mut output, &[1, 2, 3]).is_err());
        assert_eq!(input.position(), 0);
        assert!(output.is_empty());
        assert_eq!(budget.remaining(), 2);
    }
    #[test]
    fn short_write_charges_actual_count() {
        let mut storage = [0u8; 2];
        let mut output = &mut storage[..];
        let mut budget = ByteBudget::new(4);
        assert_eq!(budget.write_chunk(&mut output, &[1, 2, 3, 4]).unwrap(), 2);
        assert_eq!(budget.remaining(), 2);
        assert_eq!(storage, [1, 2]);
    }
    #[test]
    fn actual_file_round_trip() -> io::Result<()> {
        use std::fs::OpenOptions;
        use std::io::{Seek, SeekFrom};
        let path = std::env::temp_dir().join(format!(
            "bina-io-{}-{:?}.bin",
            std::process::id(),
            std::thread::current().id()
        ));
        let mut file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)?;
        let result = (|| {
            let mut budget = ByteBudget::new(16);
            assert_eq!(budget.write_chunk(&mut file, &[0, 255, 42])?, 3);
            file.seek(SeekFrom::Start(0))?;
            assert_eq!(budget.read_chunk(&mut file, 8)?, [0, 255, 42]);
            assert_eq!(budget.remaining(), 10);
            Ok(())
        })();
        drop(file);
        std::fs::remove_file(path)?;
        result
    }
    #[test]
    fn actual_loopback_tcp_round_trip() -> io::Result<()> {
        use std::net::{TcpListener, TcpStream};
        use std::time::Duration;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let mut client =
            TcpStream::connect_timeout(&listener.local_addr()?, Duration::from_secs(2))?;
        let (mut server, _) = listener.accept()?;
        server.set_read_timeout(Some(Duration::from_secs(2)))?;
        client.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut budget = ByteBudget::new(8);
        assert_eq!(budget.write_chunk(&mut client, &[42])?, 1);
        assert_eq!(budget.read_chunk(&mut server, 1)?, [42]);
        assert_eq!(budget.remaining(), 6);
        Ok(())
    }
    #[test]
    fn stream_failure_charges_reservation() {
        struct Failed;
        impl Read for Failed {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::Other, "failed"))
            }
        }
        let mut budget = ByteBudget::new(8);
        assert!(budget.read_chunk(&mut Failed, 3).is_err());
        assert_eq!(budget.remaining(), 5);
    }
}

/// Explicit host file access for the trusted direct compiler, not a Bina IO
/// primitive. Read one bounded regular file and atomically create a new
/// checked package; never overwrite an existing output.
pub fn compile_direct_file(
    compiler: &crate::compiler::Program,
    source: &std::path::Path,
    output: &std::path::Path,
) -> Result<(), String> {
    use std::fs::{self, File};
    if !fs::metadata(source).map_err(|e| e.to_string())?.is_file() {
        return Err("direct compiler requires a regular source file".into());
    }
    let file = File::open(source).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("direct compiler requires a regular source file".into());
    }
    let mut bytes = Vec::new();
    file.take(crate::compiler::MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > crate::compiler::MAX_SOURCE_BYTES {
        return Err("direct compiler source size out of bounds".into());
    }
    let source = std::str::from_utf8(&bytes).map_err(|_| "source is not UTF-8")?;
    let package = crate::compiler::compile_source_direct(compiler, source)?;
    crate::packages::write_new(output, &package).map_err(|e| e.to_string())?;
    Ok(())
}

/// The guest may use only these already-opened streams. There is no path,
/// address, descriptor number, open, seek, or ambient network capability.
/// A failed transfer aborts guest execution; it cannot roll back an external
/// stream. Use a staged writer when all-or-nothing publication is required.
pub struct StreamEffects<'a> {
    reader: Option<&'a mut dyn Read>,
    writer: Option<&'a mut dyn Write>,
    budget: ByteBudget,
    calls: usize,
}
impl<'a> StreamEffects<'a> {
    pub fn new(reader: Option<&'a mut dyn Read>, writer: Option<&'a mut dyn Write>, bytes: usize, calls: usize) -> Self {
        Self { reader, writer, budget: ByteBudget::new(bytes), calls }
    }
    pub fn remaining_bytes(&self) -> usize { self.budget.remaining() }
}
impl crate::compiler::HostImports for StreamEffects<'_> {
    fn supports(&self, import: &crate::compiler::Import) -> bool {
        use crate::compiler::Ty;
        import.alias == "io" && match import.name.as_str() {
            "read" => self.reader.is_some() && import.parameters == [Ty::Int] && import.returns == Ty::Bytes,
            "write" => self.writer.is_some() && import.parameters == [Ty::Bytes] && import.returns == Ty::Int,
            _ => false,
        }
    }
    fn invoke(&mut self, import: &crate::compiler::Import, args: &[crate::compiler::Val]) -> Result<crate::compiler::Val, String> {
        use crate::compiler::{Bytes, Val};
        if !self.supports(import) { return Err("ungranted stream capability".into()); }
        self.calls = self.calls.checked_sub(1).ok_or("stream call budget exceeded")?;
        match (import.name.as_str(), args) {
            ("read", [Val::Int(n)]) => {
                let n = usize::try_from(*n).map_err(|_| "invalid read size")?;
                let reader = self.reader.as_deref_mut().ok_or("read capability absent")?;
                let data = self.budget.read_chunk(reader,n).map_err(|e| e.to_string())?;
                Ok(Val::Bytes(Bytes::new(&data)?))
            }
            ("write", [Val::Bytes(data)]) => {
                let writer = self.writer.as_deref_mut().ok_or("write capability absent")?;
                let n = self.budget.write_chunk(writer,data.as_slice()).map_err(|e|e.to_string())?;
                Ok(Val::Int(n as i64))
            }
            _ => Err("invalid stream arguments".into()),
        }
    }
}

/// A bounded file invocation. Guest output is staged until a successful
/// return, then published with the same no-overwrite operation as packages.
pub fn run_io_file(program: &crate::compiler::Program, input: &std::path::Path, output: &std::path::Path) -> Result<crate::compiler::Val,String> {
    use std::fs::{self,File};
    const BUDGET: usize = 128*1024;
    if !fs::metadata(input).map_err(|e|e.to_string())?.is_file() {
        return Err("expected regular input file".into());
    }
    if output.symlink_metadata().is_ok() { return Err("output already exists".into()); }
    let mut file = File::open(input).map_err(|e|e.to_string())?;
    if !file.metadata().map_err(|e|e.to_string())?.is_file() {
        return Err("expected regular input file".into());
    }
    let mut staged=Vec::new();
    let result=program.run_with_host(&mut StreamEffects::new(Some(&mut file),Some(&mut staged),BUDGET,1024))?;
    crate::packages::write_new(output,&staged).map_err(|e|e.to_string())?;
    Ok(result)
}
