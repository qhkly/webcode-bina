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
    pub fn read_chunk(&mut self, stream: &mut impl Read, len: usize) -> io::Result<Vec<u8>> {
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
    pub fn write_chunk(&mut self, stream: &mut impl Write, bytes: &[u8]) -> io::Result<usize> {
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
