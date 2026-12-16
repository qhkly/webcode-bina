//! Isolated trusted-code ABI runner. No compiler, interpreter or linker.
//! The only unsafe boundary is mapping and calling trusted ARM64 code.
#[cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]
mod native {
    use binary_grammar_exp::native_image::{self, Entry, MAX_IMAGE};
    use std::{
        fs::File,
        io::{self, Read, Write},
        path::Path,
        ptr::NonNull,
    };

    type Call = unsafe extern "C" fn(*mut u64, u64, *const u64) -> i32;
    struct Executable {
        ptr: NonNull<libc::c_void>,
        len: usize,
    }
    impl Drop for Executable {
        fn drop(&mut self) {
            unsafe {
                libc::munmap(self.ptr.as_ptr(), self.len);
            }
        }
    }
    #[cfg(target_os = "macos")]
    extern "C" {
        fn sys_icache_invalidate(start: *const libc::c_void, len: usize);
    }
    #[cfg(target_os = "linux")]
    extern "C" {
        fn __clear_cache(begin: *mut u8, end: *mut u8);
    }
    impl Executable {
        fn new(code: &[u8]) -> io::Result<Self> {
            // SAFETY: fresh private mapping, bounded nonempty image, written
            // before execution; no writable+executable mapping is requested.
            unsafe {
                let raw = libc::mmap(
                    std::ptr::null_mut(),
                    code.len(),
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANON,
                    -1,
                    0,
                );
                if raw == libc::MAP_FAILED {
                    return Err(io::Error::last_os_error());
                }
                let ptr = NonNull::new(raw).ok_or_else(|| io::Error::other("null code mapping"))?;
                let mapping = Self {
                    ptr,
                    len: code.len(),
                };
                std::ptr::copy_nonoverlapping(code.as_ptr(), raw.cast::<u8>(), code.len());
                #[cfg(target_os = "macos")]
                sys_icache_invalidate(raw, code.len());
                #[cfg(target_os = "linux")]
                __clear_cache(raw.cast::<u8>(), raw.cast::<u8>().add(code.len()));
                if libc::mprotect(raw, code.len(), libc::PROT_READ | libc::PROT_EXEC) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(mapping)
            }
        }
        fn call(&self, out: &mut [u64], args: &[u64; 8]) -> i32 {
            // SAFETY: only trusted native compiler units are admitted by the
            // parent. The mapping is RX and all ABI buffers stay alive.
            // The child is not a sandbox for hostile instructions.
            unsafe {
                let f: Call = std::mem::transmute(self.ptr.as_ptr());
                f(out.as_mut_ptr(), (out.len() * 8) as u64, args.as_ptr())
            }
        }
    }

    fn read_word(r: &mut impl Read) -> io::Result<u64> {
        let mut b = [0; 8];
        r.read_exact(&mut b)?;
        Ok(u64::from_le_bytes(b))
    }
    fn write_word(w: &mut impl Write, n: u64) -> io::Result<()> {
        w.write_all(&n.to_le_bytes())
    }
    fn byte_buffer(words: &mut [u64]) -> &mut [u8] {
        // SAFETY: u64 storage is initialized, its full byte range is valid.
        unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast(), words.len() * 8) }
    }
    fn serve(entries: &[Entry], code: &[Executable]) -> io::Result<()> {
        let mut input = io::stdin().lock();
        let mut output = io::stdout().lock();
        let mut buffers = (0..8).map(|_| vec![0u64; 8193]).collect::<Vec<_>>();
        let mut out = vec![0u64; 8193];
        loop {
            let mut first = [0; 1];
            if input.read(&mut first)? == 0 {
                return Ok(());
            }
            let mut id = [0; 8];
            id[0] = first[0];
            input.read_exact(&mut id[1..])?;
            let id = usize::try_from(u64::from_le_bytes(id)).map_err(io::Error::other)?;
            let entry = entries
                .get(id)
                .ok_or_else(|| io::Error::other("unknown entry"))?;
            let mut args = [0; 8];
            for i in 0..entry.arity as usize {
                let val = read_word(&mut input)?;
                match entry.types[i] {
                    2 if val <= 65536 => {
                        buffers[i][0] = val;
                        input.read_exact(&mut byte_buffer(&mut buffers[i][1..])[..val as usize])?;
                        args[i] = buffers[i].as_ptr() as u64;
                    }
                    0 => args[i] = val,
                    1 if val <= 1 => args[i] = val,
                    _ => return Err(io::Error::other("invalid argument")),
                }
            }
            let status = code[id].call(&mut out, &args);
            write_word(&mut output, status as i64 as u64)?;
            if status != 0 {
                output.flush()?;
                return Err(io::Error::other("native failure"));
            }
            let value = out[0];
            if entry.result == 2 && value > 65536 {
                return Err(io::Error::other("native result exceeds limit"));
            }
            write_word(&mut output, value)?;
            if entry.result == 2 {
                output.write_all(&byte_buffer(&mut out[1..])[..value as usize])?;
            }
            output.flush()?;
        }
    }
    pub fn run(path: &Path) -> Result<(), String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > MAX_IMAGE as u64 {
            return Err("invalid image file".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_IMAGE as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let entries = native_image::decode(&bytes)?;
        let code = entries
            .iter()
            .map(|e| Executable::new(&e.code))
            .collect::<io::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        serve(&entries, &code).map_err(|e| e.to_string())
    }
}
fn main() -> std::process::ExitCode {
    #[cfg(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux")))]
    {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        if let [trust, path] = args.as_slice() {
            if trust == "--trusted-image" {
                return match native::run(std::path::Path::new(path)) {
                    Ok(()) => std::process::ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!("native runner: {e}");
                        std::process::ExitCode::FAILURE
                    }
                };
            }
        }
    }
    eprintln!("native runner requires trusted ARM64 image");
    std::process::ExitCode::FAILURE
}
