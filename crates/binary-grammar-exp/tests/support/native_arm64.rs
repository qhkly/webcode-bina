use binary_grammar_exp::compiler::{self, Program, Val};

pub fn build_policy(
    mut compile: impl FnMut(&str) -> Result<Vec<u8>, String>,
    dir: &std::path::Path,
) -> Result<Program, String> {
    use binary_grammar_exp::packages::{PackageLock, PackageStore};
    let root = dir.join("native-policy");
    std::fs::create_dir(&root).map_err(|e| e.to_string())?;
    let mut store = PackageStore::open(&root.join("cache"))?;
    let mut lock = String::from("BINA-LOCK 1\n");
    for (name, src) in [
        (
            "mem",
            include_str!("../../../../examples/bootstrap/native_arm64_bytes.bina"),
        ),
        (
            "scan",
            include_str!("../../../../examples/bootstrap/native_arm64_scan.bina"),
        ),
        (
            "body",
            include_str!("../../../../examples/bootstrap/native_arm64_body.bina"),
        ),
        (
            "abi",
            include_str!("../../../../examples/bootstrap/native_arm64_abi.bina"),
        ),
        (
            "driver",
            include_str!("../../../../examples/bootstrap/native_arm64.bina"),
        ),
    ] {
        let bytes = compile(src)?;
        let path = root.join(format!("{name}.bpk"));
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        let hash = store.publish(&path)?;
        lock.push_str(&format!("package {name} {name} 1.0.0 {hash}\n"));
    }
    lock.push_str("root app driver\ndep driver body body\ndep driver mem mem\ndep driver abi abi\ndep abi body body\ndep body scan scan\ndep body mem mem\n");
    store.link(&PackageLock::parse(&lock)?, None, "app")
}

pub fn verify_arm64(
    policy: &Program,
    compile: impl Fn(&str) -> Result<Vec<u8>, String>,
    dir: &std::path::Path,
) -> Result<(), String> {
    let examples = [
        ("fn main()->Int{42}", Some(42)),
        ("fn main()->Int{(40+2)*3-4}", Some(122)),
        ("fn main()->Int{100-(30-7)}", Some(77)),
        ("fn main()->Int{0-9223372036854775807-1}", Some(i64::MIN)),
        ("fn main()->Int{(0-7)*9}", Some(-63)),
        ("fn main()->Int{9223372036854775807+1}", None),
        ("fn main()->Int{(0-9223372036854775807-1)-1}", None),
        ("fn main()->Int{9223372036854775807*2}", None),
        ("fn main()->Int{(0-9223372036854775807-1)*(0-1)}", None),
        ("fn main()->Int{9223372036854775807}", Some(i64::MAX)),
        ("fn main()->Int{81985529216486895}", Some(81985529216486895)),
        ("fn main()->Int{let x:Int=40;x+2}", Some(42)),
        ("fn main()->Int{let x:Int=2;let y:Int=x+3;x*y}", Some(10)),
        (
            "fn main()->Int{let x:Int=9;let y:Int=let x:Int=2;x+1;x-y}",
            Some(6),
        ),
        (
            "fn main()->Int{if true{42}else{9223372036854775807+1}}",
            Some(42),
        ),
        (
            "fn main()->Int{if false{9223372036854775807+1}else{42}}",
            Some(42),
        ),
        (
            "fn main()->Int{let x:Int=0-3;if x<0{if x<=0{42}else{0}}else{0}}",
            Some(42),
        ),
        (
            "fn main()->Int{if 4==4&&5!=3&&5>4&&5>=5{42}else{0}}",
            Some(42),
        ),
        (
            "fn main()->Int{if false&&(9223372036854775807+1==0){0}else{42}}",
            Some(42),
        ),
        (
            "fn main()->Int{if true||(9223372036854775807+1==0){42}else{0}}",
            Some(42),
        ),
        ("fn main()->Int{let b:Bool=3<4;if b{42}else{0}}", Some(42)),
        (
            "fn main()->Int{if true{9223372036854775807+1}else{42}}",
            None,
        ),
        (
            "fn main()->Int{let x:Int=7;(if false{2}else{x})-3}",
            Some(4),
        ),
        ("fn main()->Int{while i:Int=0;i<42{i+1}}", Some(42)),
        (
            "fn main()->Int{while i:Int=42;false{9223372036854775807+1}}",
            Some(42),
        ),
        ("fn main()->Int{while i:Int=0;i<4096{i+1}}", Some(4096)),
        ("fn main()->Int{while i:Int=0;i<4097{i+1}}", None),
        ("fn main()->Int{while i:Int=0;true{i}}", None),
        (
            "fn main()->Int{while i:Int=0;i<4{let j:Int=while j:Int=0;j<3{j+1};i+j}}",
            Some(6),
        ),
        (
            "fn main()->Int{let a:Int=while i:Int=0;i<2048{i+1};while j:Int=a;j<4096{j+1}}",
            Some(4096),
        ),
        (
            "fn main()->Int{let a:Int=while i:Int=0;i<2048{i+1};while j:Int=a;j<4097{j+1}}",
            None,
        ),
        (
            "fn main()->Int{while i:Int=9223372036854775807;true{i+1}}",
            None,
        ),
        (
            "fn main()->Int{while i:Int=0;9223372036854775807+1==0{i+1}}",
            None,
        ),
        (
            "fn main()->Int{if while b:Bool=true;b{false}{0}else{42}}",
            Some(42),
        ),
        ("fn f()->Int{42} fn main()->Int{f()}",Some(42)),
        ("fn f(a:Int,b:Int)->Int{a-b} fn main()->Int{f(50,8)}",Some(42)),
        ("fn f(a:Int,b:Int,c:Int,d:Int)->Int{a+b*c-d} fn main()->Int{f(4,8,5,2)}",Some(42)),
        ("fn f(n:Int)->Int{if n==0{1}else{n*f(n-1)}} fn main()->Int{f(5)}",Some(120)),
        ("fn a(x:Int)->Int{b(x)+1} fn b(x:Int)->Int{x*2} fn main()->Int{a(20)}",Some(41)),
        ("fn f(n:Int)->Int{if n==0{42}else{f(n-1)}} fn main()->Int{f(31)}",Some(42)),
        ("fn f(n:Int)->Int{if n==0{42}else{f(n-1)}} fn main()->Int{f(32)}",None),
        ("fn f()->Int{9223372036854775807+1} fn main()->Int{f()}",None),
        ("fn f(x:Bool)->Bool{x==false} fn main()->Int{if f(false){42}else{0}}",Some(42)),
        ("fn f(n:Int)->Int{while i:Int=0;i<n{i+1}} fn main()->Int{f(4095)}",Some(4095)),
        ("fn f(n:Int)->Int{while i:Int=0;i<n{i+1}} fn main()->Int{f(4096)}",None),
        ("fn f(x:Int)->Int{let z:Int=x+2;z} fn main()->Int{let z:Int=5;f(z)+z}",Some(12)),
        ("fn a(n:Int)->Bool{if n==0{true}else{b(n-1)}} fn b(n:Int)->Bool{if n==0{false}else{a(n-1)}} fn main()->Int{if a(10){42}else{0}}",Some(42)),
        ("fn f(a:Int,b:Int)->Int{a-b} fn g(x:Int)->Int{x*2} fn main()->Int{f(g(25),g(4))}",Some(42)),
        ("fn f(n:Int)->Int{if n==0{1}else{f(n-1)+f(n-1)}} fn main()->Int{f(12)}",None),
        ("fn f()->Int{42} fn g()->Int{9223372036854775807+1} fn main()->Int{if true{f()}else{g()}}",Some(42)),
        ("fn main()->Int{byte_len(bytes(0x))}",Some(0)),
        ("fn main()->Int{byte_at(bytes(0x002aff00),1)}",Some(42)),
        ("fn main()->Int{byte_at(bytes(0x002aff00),2)}",Some(255)),
        ("fn main()->Int{byte_at(bytes(0x01),1)}",None),
        ("fn main()->Int{byte_at(bytes(0x01),0-1)}",None),
        ("fn main()->Int{let b:Bytes=byte_concat(bytes(0x0102),bytes(0x2a));byte_at(b,2)}",Some(42)),
        ("fn main()->Int{byte_at(byte_push(bytes(0x01),42),1)}",Some(42)),
        ("fn main()->Int{byte_len(byte_push(bytes(0x),256))}",None),
        ("fn main()->Int{byte_len(byte_push(bytes(0x),0-1))}",None),
        ("fn main()->Int{byte_at(byte_slice(bytes(0x01022a04),1,4),1)}",Some(42)),
        ("fn main()->Int{byte_len(byte_slice(bytes(0x0102),2,2))}",Some(0)),
        ("fn main()->Int{byte_len(byte_slice(bytes(0x0102),2,1))}",None),
        ("fn main()->Int{byte_len(byte_slice(bytes(0x0102),0,3))}",None),
        ("fn main()->Int{if bytes(0x012a)==byte_push(bytes(0x01),42){42}else{0}}",Some(42)),
        ("fn main()->Int{if bytes(0x0102)!=bytes(0x0103)&&bytes(0x)!=bytes(0x00){42}else{0}}",Some(42)),
        ("fn main()->Int{if bytes(0x)==byte_slice(bytes(0x01),0,0){42}else{0}}",Some(42)),
        ("fn f(a:Bytes)->Bytes{byte_push(a,42)} fn main()->Int{byte_at(f(bytes(0x01)),1)}",Some(42)),
        ("fn f(a:Bytes,n:Int)->Bytes{if n==0{a}else{f(byte_push(a,42),n-1)}} fn main()->Int{byte_len(f(bytes(0x),10))}",Some(10)),
        ("fn main()->Int{let a:Bytes=bytes(0x01);let b:Bytes=byte_push(a,42);byte_at(a,0)+byte_at(b,1)}",Some(43)),
        ("fn main()->Int{let b:Bytes=while a:Bytes=bytes(0x);byte_len(a)<100{byte_push(a,42)};byte_at(b,99)}",Some(42)),
        ("fn main()->Int{if false{byte_at(bytes(0x),0)}else{42}}",Some(42)),
        ("fn main()->Int{let a:Bytes=if true{bytes(0x000102030405062a0809)}else{bytes(0x)};byte_at(a,7)}",Some(42)),
        ("fn main()->Int{if (if true{bytes(0x01)}else{bytes(0x02)})==bytes(0x01){42}else{0}}",Some(42)),
        ("fn f()->Bytes{bytes(0x002a)} fn main()->Int{if f()!=byte_slice(bytes(0x012a),1,2){42}else{0}}",Some(42)),
        ("fn main()->Int{if (while b:Bytes=bytes(0x);byte_len(b)<2{byte_push(b,42)})==bytes(0x2a2a){42}else{0}}",Some(42)),
        ("fn main()->Int{byte_len(byte_slice(bytes(0x01),0-1,1))}",None),
        ("fn main()->Int{byte_len(byte_slice(bytes(0x01),0,0-1))}",None),
        ("fn f(a:Bytes)->Int{byte_at(a,1)} fn main()->Int{f(bytes(0x01))}",None),
        ("fn main()->Int{while i:Int=0;i<4096{let b:Bytes=byte_push(bytes(0x),1);i+byte_len(b)}}",Some(4096)),

        ("fn main()->Int{byte_len(while a:Bytes=bytes(0x);byte_len(a)<400{byte_push(a,42)})}",Some(400)),
        ("fn main()->Int{let n:Int=while i:Int=0;i<4096{let b:Bytes=byte_push(bytes(0x),1);i+byte_len(b)};n+byte_len(byte_push(bytes(0x),1))}",Some(4097)),
        ("fn main()->Int{let a:Bytes=byte_push(bytes(0x01),42);let b:Bytes=while c:Bytes=a;byte_len(c)<1000{byte_push(c,0)};byte_at(a,1)+byte_at(b,1)}",Some(84)),
        ("fn f(a:Bytes)->Bytes{let b:Bytes=byte_push(a,0);a} fn main()->Int{byte_at(f(byte_push(bytes(0x),42)),0)}",Some(42)),
        ("fn f(a:Bytes,n:Int)->Bytes{if n==0{a}else{f(byte_push(a,42),n-1)}} fn main()->Int{let b:Bytes=while a:Bytes=bytes(0x);byte_len(a)<600{f(a,10)};byte_at(b,599)}",Some(42)),
        ("fn main()->Int{let a:Bytes=byte_push(bytes(0x),42);let b:Bytes=byte_slice(byte_concat(a,bytes(0x01)),0,1);byte_len(a)}",Some(1)),
        ("fn main()->Int{let a:Bytes=byte_push(bytes(0x),42);let b:Bytes=byte_slice(byte_concat(a,bytes(0x01)),0,1);byte_len(b)}",Some(1)),
        ("fn main()->Int{let a:Bytes=byte_push(bytes(0x),42);let b:Bytes=byte_slice(byte_concat(a,bytes(0x01)),0,1);byte_at(a,0)}",Some(42)),
        ("fn main()->Int{let a:Bytes=byte_push(bytes(0x),42);let b:Bytes=byte_slice(byte_concat(a,bytes(0x01)),0,1);byte_at(b,0)}",Some(42)),
        ("fn main()->Int{let a:Bytes=byte_push(bytes(0x),42);let b:Bytes=byte_slice(byte_concat(a,bytes(0x01)),0,1);if a==b{42}else{0}}",Some(42)),
        ("fn main()->Int{let a:Bytes=byte_push(bytes(0x),42);let n:Int=while i:Int=0;i<4096{let b:Bytes=byte_slice(a,0,1);i+byte_len(b)};byte_at(a,0)}",Some(42)),
        ("fn main()->Int{let a:Bytes=byte_push(bytes(0x),42);byte_at(while b:Bytes=a;false{byte_push(b,0)},0)}",Some(42)),
        ("fn main()->Int{let a:Bytes=byte_push(bytes(0x),42);let b:Bytes=if true{let c:Bytes=byte_push(a,0);a}else{bytes(0x)};if a==b{42}else{0}}",Some(42)),
        ("fn f(a:Bytes,b:Bytes)->Bool{a==b} fn main()->Int{if f(byte_push(bytes(0x),42),bytes(0x2a)){42}else{0}}",Some(42)),
        ("fn main()->Int{let a:Bytes=bytes(0x2a);let b:Bytes=while s:Bytes=byte_push(bytes(0x),1);s!=a{a};byte_at(b,0)}",Some(42)),
        ("fn f(n:Int)->Int{let b:Bytes=byte_push(bytes(0x),42);n+byte_at(b,0)} fn main()->Int{while i:Int=0;i<86016{f(i)}}",Some(86016)),

    ];
    let mut asm = String::from(".text\n");
    let mut c = String::from("#include <stdint.h>\n#include <stdio.h>\n");
    let mut checks = String::new();
    let arena_cases = [(
        "fn main()->Int{byte_len(while a:Bytes=bytes(0x01);byte_len(a)<65536{byte_concat(a,a)})}",
        None,
    )];
    for (i, (src, expected)) in examples.iter().chain(arena_cases.iter()).enumerate() {
        let bpk = compile(src)?;
        let checked = compiler::load_compiled_package(&bpk)?;
        if i >= examples.len() {
            assert_eq!(checked.run()?, Val::Int(65536));
        } else {
            match expected {
                Some(n) => assert_eq!(checked.run()?, Val::Int(*n)),
                None => assert!(checked.run().is_err()),
            }
        }
        let code = compiler::emit_arm64_subset(policy, &bpk)?;
        assert_eq!(&code[..8], &[0xe8, 3, 0, 0xaa, 0xe9, 3, 0, 0x91]);
        if i == 0 {
            assert_eq!(
                code,
                vec![
                    0xe8, 3, 0, 0xaa, 0xe9, 3, 0, 0x91, 0xf1, 3, 0, 0x91, 3, 2, 0x80, 0xd2, 0xff,
                    7, 0x40, 0xd1, 0xff, 3, 0, 0xf9, 0x63, 4, 0, 0xf1, 0xa1, 0xff, 0xff, 0x54,
                    0xf0, 3, 0, 0x91, 0xff, 3, 8, 0xd1, 0xea, 3, 0, 0x91, 0x0b, 0, 0x82, 0xd2,
                    0xef, 3, 0x1e, 0xaa, 0x0e, 0, 0x80, 0xd2, 0x4c, 0, 0, 0x10, 1, 0, 0, 0x14,
                    0x40, 5, 0x80, 0xd2, 0, 0, 0xa0, 0xf2, 0, 0, 0xc0, 0xf2, 0, 0, 0xe0, 0xf2,
                    0xe0, 0x0f, 0x1f, 0xf8, 0xe0, 7, 0x41, 0xf8, 0x3f, 1, 0, 0x91, 0, 1, 0, 0xf9,
                    0, 0, 0x80, 0x52, 0xe0, 1, 0x1f, 0xd6
                ]
            );
        }
        let symbol = if cfg!(target_os = "macos") {
            format!("_bina_case_{i}")
        } else {
            format!("bina_case_{i}")
        };
        asm.push_str(&format!(
            ".p2align 2\n.globl {symbol}\n{symbol}:\n.byte {}\n",
            code.iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
        // AAPCS64: verify stack restoration and nonvolatile registers on both exits.
        let wrapper = if cfg!(target_os = "macos") {
            format!("_bina_abi_{i}")
        } else {
            format!("bina_abi_{i}")
        };
        asm.push_str(&format!(".p2align 2\n.globl {wrapper}\n{wrapper}:\nstp x29,x30,[sp,#-32]!\nstp x19,x20,[sp,#16]\nmov x29,sp\nmov x19,#123\nmov x20,#456\nbl {symbol}\nmov x9,sp\ncmp x9,x29\nb.ne 1f\ncmp x19,#123\nb.ne 1f\ncmp x20,#456\nb.eq 2f\n1: mov w0,#99\n2: mov sp,x29\nldp x19,x20,[sp,#16]\nldp x29,x30,[sp],#32\nret\n"));
        c.push_str(&format!("extern int bina_abi_{i}(int64_t*);\n"));
        let expected_bits = expected.unwrap_or(777) as u64;
        let status = if expected.is_some() { 0 } else { 1 };
        checks.push_str(&format!("v=777; int status_{i}=bina_abi_{i}(&v); if(status_{i}!={status} || (uint64_t)v!=UINT64_C({expected_bits})) {{fprintf(stderr,\"case {i} failed status=%d value=%lld\\n\", status_{i}, (long long)v); return 1;}}\n"));
    }
    for src in [
        "fn main()->Bool{true}",
        "fn f(a:Int,b:Int,c:Int,d:Int,e:Int)->Int{a} fn main()->Int{f(1,2,3,4,5)}",
        "pub fn f()->Int{42} fn main()->Int{f()}",
        "import io.read(n:Int)->Int; fn main()->Int{io.read(1)}",
    ] {
        let bpk = compile(src)?;
        assert!(compiler::emit_arm64_subset(policy, &bpk).is_err(), "{src}");
    }
    assert!(compiler::emit_arm64_subset(policy, b"BINAIR01").is_err());
    // Native execution only on the matching CPU; no executable memory or JIT.
    if cfg!(all(
        target_arch = "aarch64",
        any(target_os = "macos", target_os = "linux")
    )) {
        let asm_path = dir.join("bina-arm64.s");
        let c_path = dir.join("bina-arm64.c");
        let executable = dir.join("bina-arm64-native");
        c.push_str(&format!("int main(void){{int64_t v; {checks} puts(\"Bina ARM64 native cases passed\"); return 0;}}\n"));
        std::fs::write(&asm_path, asm).map_err(|e| e.to_string())?;
        std::fs::write(&c_path, c).map_err(|e| e.to_string())?;
        let built = std::process::Command::new("clang")
            .arg(&asm_path)
            .arg(&c_path)
            .arg("-o")
            .arg(&executable)
            .output()
            .map_err(|e| e.to_string())?;
        if !built.status.success() {
            return Err(String::from_utf8_lossy(&built.stderr).into_owned());
        }
        let ran = std::process::Command::new(&executable)
            .output()
            .map_err(|e| e.to_string())?;
        assert!(
            ran.status.success(),
            "native execution: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&ran.stdout).trim(),
            "Bina ARM64 native cases passed"
        );
        println!(
            "ARM64: {} emitted machine-code cases executed on CPU",
            examples.len() + arena_cases.len()
        );
    }
    verify_native_utf8(policy, &compile, dir)?;
    verify_native_compiler_exports(policy, &compile, dir)?;
    Ok(())
}

/// The unchanged real bootstrap UTF-8 module, compiled once, then called with
/// runtime inputs from C. The interpreter is used only to establish expected
/// results, never by the generated executable.
pub fn verify_native_utf8(
    policy: &Program,
    compile: impl Fn(&str) -> Result<Vec<u8>, String>,
    dir: &std::path::Path,
) -> Result<(), String> {
    let src = include_str!("../../../../examples/bootstrap/utf8.bina");
    let pkg = compile(src)?;
    let checked = compiler::load_compiled_package(&pkg)?;
    println!("native UTF-8 module: {} checked bytes", pkg.len());
    let mut asm = String::from(".text\n");
    let mut c = String::from("#include <stdint.h>\n#include <stdio.h>\n#include <string.h>\n");
    let mut checks = String::new();
    let inputs: &[&[u8]] = &[
        b"",
        b"hello",
        b"fn main()",
        "中".as_bytes(),
        "é".as_bytes(),
        "🦀".as_bytes(),
        "Bina语言🦀".as_bytes(),
        &[0, 127, 128, 255],
        &[0xc0, 0x80],
        &[0xc2],
        &[0xe0, 0x80, 0x80],
        &[0xed, 0xa0, 0x80],
        &[0xe2, 0x82],
        &[0xf0, 0x80, 0x80, 0x80],
        &[0xf4, 0x90, 0x80, 0x80],
        &[0xf4, 0x8f, 0xbf, 0xbf],
        &[0xf5, 0x80, 0x80, 0x80],
        &[0xf0, 0x9f, 0x92],
        &[0xe4, 0xb8, 0xad, 0x41],
    ];
    let mut cases = 0;
    for name in ["scalar", "width"] {
        let code = compiler::emit_arm64_bytes_int_export(policy, &pkg, name)
            .map_err(|e| format!("UTF-8 export {name}: {e}"))?;
        println!(
            "native UTF-8 export {name}: {} instruction/data bytes",
            code.len()
        );
        let symbol = if cfg!(target_os = "macos") {
            format!("_utf8_{name}")
        } else {
            format!("utf8_{name}")
        };
        asm.push_str(&format!(
            ".p2align 2\n.globl {symbol}\n{symbol}:\n.byte {}\n",
            code.iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
        c.push_str(&format!(
            "extern int utf8_{name}(int64_t*,const uint64_t*,int64_t);\n"
        ));
        for data in inputs {
            let bytes = binary_grammar_exp::compiler::Bytes::new(data)?;
            for offset in -1..=(data.len() as i64 + 1) {
                let Val::Int(expected) =
                    checked.call_export(name, &[Val::Bytes(bytes.clone()), Val::Int(offset)])?
                else {
                    return Err("unexpected UTF-8 result".into());
                };
                // The native call receives runtime data through the borrowed
                // buffer ABI, not data baked into the emitted instructions.
                checks.push_str(&format!("{{ struct {{uint64_t n; unsigned char b[32];}} in = {{{},{{{}}}}}; int64_t out=777; if(utf8_{name}(&out,&in.n,{offset})!=0 || out!={expected}){{fprintf(stderr,\"UTF-8 {name} case {cases} failed: %lld\\n\",(long long)out);return 1;}} }}\n",data.len(),if data.is_empty(){"0".to_owned()}else{data.iter().map(|b|b.to_string()).collect::<Vec<_>>().join(",")}));
                cases += 1;
            }
        }
        checks.push_str(&format!("{{ int64_t out=777; uint64_t bad=65537; if(utf8_{name}(&out,0,0)!=1 || out!=777 || utf8_{name}(&out,&bad,0)!=1 || out!=777) return 2; }}\n"));
    }
    assert!(compiler::emit_arm64_bytes_int_export(policy, &pkg, "missing").is_err());
    let wrong = compile("pub fn f(x:Int)->Int{x} fn main()->Int{0}")?;
    assert!(compiler::emit_arm64_bytes_int_export(policy, &wrong, "f").is_err());
    if cfg!(all(
        target_arch = "aarch64",
        any(target_os = "macos", target_os = "linux")
    )) {
        let asm_path = dir.join("bina-utf8.s");
        let c_path = dir.join("bina-utf8.c");
        let exe = dir.join("bina-utf8");
        c.push_str(&format!(
            "int main(void){{{checks} puts(\"Native UTF-8 passed\");return 0;}}\n"
        ));
        std::fs::write(&asm_path, asm).map_err(|e| e.to_string())?;
        std::fs::write(&c_path, c).map_err(|e| e.to_string())?;
        let build = std::process::Command::new("clang")
            .arg(&asm_path)
            .arg(&c_path)
            .arg("-o")
            .arg(&exe)
            .output()
            .map_err(|e| e.to_string())?;
        if !build.status.success() {
            return Err(String::from_utf8_lossy(&build.stderr).into_owned());
        }
        let run = std::process::Command::new(&exe)
            .output()
            .map_err(|e| e.to_string())?;
        assert!(
            run.status.success(),
            "native UTF-8: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&run.stdout).trim(),
            "Native UTF-8 passed"
        );
        println!("ARM64: {cases} real compiler UTF-8 calls with runtime inputs passed");
    }
    Ok(())
}

fn append_native_export(
    asm: &mut String,
    c: &mut String,
    policy: &Program,
    pkg: &[u8],
    name: &str,
    symbol: &str,
) -> Result<(), String> {
    let code = compiler::emit_arm64_export(policy, pkg, name)
        .map_err(|e| format!("native {symbol}: {e}"))?;
    println!(
        "native {symbol}: {} checked bytes -> {} machine bytes",
        pkg.len(),
        code.len()
    );
    let asm_symbol = if cfg!(target_os = "macos") {
        format!("_{symbol}")
    } else {
        symbol.to_owned()
    };
    asm.push_str(&format!(
        ".p2align 2\n.globl {asm_symbol}\n{asm_symbol}:\n.byte {}\n",
        code.iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(",")
    ));
    c.push_str(&format!(
        "extern int {symbol}(uint64_t*,uint64_t,const uint64_t*);\n"
    ));
    Ok(())
}
fn c_bytes(data: &[u8]) -> String {
    if data.is_empty() {
        "0".into()
    } else {
        data.iter()
            .map(|b| b.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }
}
fn abi_case(
    checks: &mut String,
    program: &Program,
    name: &str,
    symbol: &str,
    args: &[Val],
    case: usize,
) -> Result<(), String> {
    let mut declarations = String::new();
    let mut slots = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        match arg {
            Val::Ref(n) => slots.push(format!("UINT64_C({})", n.0)),
            Val::Int(n) => slots.push(format!("UINT64_C({})", *n as u64)),
            Val::Bool(b) => slots.push(u8::from(*b).to_string()),
            Val::Bytes(b) => {
                declarations.push_str(&format!(
                    "struct {{uint64_t n; unsigned char b[{}];}} in{i}={{{},{{{}}}}};",
                    b.as_slice().len().max(1),
                    b.as_slice().len(),
                    c_bytes(b.as_slice())
                ));
                slots.push(format!("(uint64_t)(uintptr_t)&in{i}"));
            }
        }
    }
    let expected = match program.call_export(name, args)? {
        Val::Ref(n) => n.0.to_le_bytes().to_vec(),
        Val::Int(n) => n.to_le_bytes().to_vec(),
        Val::Bool(b) => u64::from(b).to_le_bytes().to_vec(),
        Val::Bytes(b) => [
            (b.as_slice().len() as u64).to_le_bytes().as_slice(),
            b.as_slice(),
        ]
        .concat(),
    };
    let size = expected.len();
    let words = (size + 15) / 8;
    let arglist = if slots.is_empty() {
        "0".into()
    } else {
        slots.join(",")
    };
    checks.push_str(&format!("{{{declarations} uint64_t args[{}]={{{arglist}}}; uint64_t out[{words}]; unsigned char want[{size}]={{{}}}; memset(out,0xa5,sizeof(out)); if({symbol}(out,{size},args)!=0 || memcmp(out,want,{size}) || !tail_ok((unsigned char*)out,{size},sizeof(out))){{fprintf(stderr,\"native {symbol} case {case} result failed\\n\");return 1;}} memset(out,0xa5,sizeof(out)); if({symbol}(out,{},args)!=1 || !tail_ok((unsigned char*)out,0,sizeof(out))){{fprintf(stderr,\"native {symbol} case {case} capacity failed\\n\");return 1;}}}}\n",slots.len().max(1),c_bytes(&expected),size-1));
    Ok(())
}
pub fn verify_native_compiler_exports(
    policy: &Program,
    compile: impl Fn(&str) -> Result<Vec<u8>, String>,
    dir: &std::path::Path,
) -> Result<(), String> {
    use binary_grammar_exp::compiler::Bytes;
    let mut asm = String::from(".text\n");
    let mut c=String::from("#include <stdint.h>\n#include <stdio.h>\n#include <string.h>\nstatic int tail_ok(const unsigned char *p,size_t a,size_t b){for(;a<b;a++)if(p[a]!=0xa5)return 0;return 1;}\n");
    let mut checks = String::new();
    // Exactly the composition used by bootstrap.rs (no rewritten lexer rules).
    let without_main = |s: &'static str| s.rsplit_once("\nfn main(").unwrap().0;
    let src = format!(
        "{}\n{}\n{}",
        without_main(include_str!(
            "../../../../examples/bootstrap/lexer_chars.bina"
        )),
        without_main(include_str!("../../../../examples/bootstrap/utf8.bina")),
        lexer_tokens_fixture::unlinked_tokens()
    );
    let pkg = compile(&src)?;
    let lexer = compiler::load_compiled_package(&pkg)?;
    append_native_export(&mut asm, &mut c, policy, &pkg, "scan", "lexer_scan")?;
    let inputs: &[&[u8]] = &[
        b"",
        b"fn main()->Int{42}",
        b"let abc_123:Int=7; abc_123+1",
        b"abcdefghijklmnopqrstuvwxyz0123456789_abcdefgh",
        b"a==b && c!=d || x<=y -> z >= 2",
        b"\t\r\n foo.bar:Bytes,",
        "fn\u{2003}main\u{3000}()".as_bytes(),
        "中".as_bytes(),
        b"@",
        &[0xc0, 0x80],
        &[0xf0, 0x9f, 0x92],
        b"bytes(0x012a)",
    ];
    let mut lexer_cases = 0;
    for data in inputs {
        let input = Val::Bytes(Bytes::new(data)?);
        for offset in -1..=(data.len() as i64 + 1) {
            for continued in [false, true] {
                abi_case(
                    &mut checks,
                    &lexer,
                    "scan",
                    "lexer_scan",
                    &[input.clone(), Val::Int(offset), Val::Bool(continued)],
                    lexer_cases,
                )?;
                lexer_cases += 1;
            }
        }
    }
    checks.push_str("{uint64_t in[2]={1,42}, a[3]={(uint64_t)(uintptr_t)in,0,2},out=777; if(lexer_scan(&out,8,a)!=1||out!=777)return 2; a[2]=0;a[0]=0;if(lexer_scan(&out,8,a)!=1||out!=777)return 3; a[0]=(uint64_t)(uintptr_t)in;in[0]=65537;if(lexer_scan(&out,8,a)!=1||out!=777)return 4;if(lexer_scan(&out,8,0)!=1||out!=777)return 5;}\n");
    let writer_pkg = compile(include_str!(
        "../../../../examples/bootstrap/package_writer.bina"
    ))?;
    let writer = compiler::load_compiled_package(&writer_pkg)?;
    append_native_export(
        &mut asm,
        &mut c,
        policy,
        &writer_pkg,
        "package_record",
        "writer_record",
    )?;
    append_native_export(
        &mut asm,
        &mut c,
        policy,
        &writer_pkg,
        "package_walk",
        "writer_walk",
    )?;
    let mut writer_cases = 0;
    for kind in 0..=21 {
        for data in [
            &[][..],
            &[0][..],
            &[1][..],
            &[2][..],
            &[0, 0, 0, 0, 0, 0, 0, 42][..],
            &[0, 0, 0, 0, 0, 0, 0, 42, 2][..],
            &[0, 0, 0, 0, 0, 0, 0, 42, 2, 1][..],
            &[1, 2, 3, 4, 5][..],
            b"alpha_7",
        ] {
            abi_case(
                &mut checks,
                &writer,
                "package_record",
                "writer_record",
                &[Val::Int(kind), Val::Bytes(Bytes::new(data)?)],
                writer_cases,
            )?;
            writer_cases += 1;
        }
    }
    for pending in [
        &[][..],
        &[1, 2, 3][..],
        &[1, 2, 3, 4][..],
        &[1, 2, 3, 4, 5, 6, 7, 8][..],
    ] {
        for children in [&[][..], &[42, 0, 255][..], &[5; 128][..], &[5; 129][..]] {
            abi_case(
                &mut checks,
                &writer,
                "package_walk",
                "writer_walk",
                &[
                    Val::Bytes(Bytes::new(pending)?),
                    Val::Bytes(Bytes::new(children)?),
                ],
                writer_cases,
            )?;
            writer_cases += 1;
        }
    }
    let sample=compile("pub fn f(a:Bytes,b:Int,c:Bool,d:Bytes)->Bytes{if c{byte_push(byte_concat(a,d),b)}else{a}} pub fn z()->Bool{true} fn main()->Int{0}")?;
    let sample_checked = compiler::load_compiled_package(&sample)?;
    append_native_export(&mut asm, &mut c, policy, &sample, "f", "four_args")?;
    append_native_export(&mut asm, &mut c, policy, &sample, "z", "no_args")?;
    for b in [true, false] {
        abi_case(
            &mut checks,
            &sample_checked,
            "f",
            "four_args",
            &[
                Val::Bytes(Bytes::new(&[1, 2])?),
                Val::Int(42),
                Val::Bool(b),
                Val::Bytes(Bytes::new(&[3, 4])?),
            ],
            usize::from(b),
        )?;
    }
    abi_case(&mut checks, &sample_checked, "z", "no_args", &[], 0)?;
    let wide=compile("fn sum(a:Int,b:Int,c:Int,d:Int,e:Int,f:Int,g:Int,h:Int)->Int{a+2*b+3*c+4*d+5*e+6*f+7*g+8*h} pub fn ordered(a:Int,b:Int,c:Int,d:Int,e:Int,f:Int,g:Int,h:Int)->Int{sum(h,g,f,e,d,c,b,a)} fn main()->Int{0}")?;
    let wide_checked = compiler::load_compiled_package(&wide)?;
    append_native_export(&mut asm, &mut c, policy, &wide, "ordered", "eight_args")?;
    abi_case(
        &mut checks,
        &wide_checked,
        "ordered",
        "eight_args",
        &(1..=8).map(Val::Int).collect::<Vec<_>>(),
        0,
    )?;
    // Opaque identities use scalar slots, never machine pointers. A closed
    // checked module can only return a reference it received from its caller.
    let refs=compile("fn id(x:Ref)->Ref{let y:Ref=x;y} pub fn pick(a:Ref,b:Ref,choose:Bool)->Ref{if choose{id(a)}else{id(b)}} pub fn same(a:Ref,b:Ref)->Bool{id(a)==id(b)} pub fn keep(a:Ref)->Ref{while x:Ref=a;false{x}} fn main()->Int{0}")?;
    let checked=compiler::load_compiled_package(&refs)?;
    for (export,symbol) in [("pick","ref_pick"),("same","ref_same"),("keep","ref_keep")] {
        append_native_export(&mut asm,&mut c,policy,&refs,export,symbol)?;
    }
    use binary_core::NodeId;
    for (i,(a,b)) in [(1u64,1u64),(1,2),(u64::MAX,42),(1<<63,u64::MAX)].into_iter().enumerate(){
        let a=Val::Ref(NodeId(a));let b=Val::Ref(NodeId(b));
        for choose in [true,false]{
            abi_case(&mut checks,&checked,"pick","ref_pick",&[a.clone(),b.clone(),Val::Bool(choose)],i*2+usize::from(choose))?;
        }
        abi_case(&mut checks,&checked,"same","ref_same",&[a.clone(),b],i)?;
        abi_case(&mut checks,&checked,"keep","ref_keep",&[a],i)?;
    }
    // Exercise the isolated runner using actual emitted code and the
    // persisted typed ABI. A scalar result must not mint an opaque identity.
    use binary_grammar_exp::native_image::{self,Entry};
    use std::io::Write;
    use std::process::Stdio;
    let image_path=dir.join("ref-abi.image");
    let good=Entry{arity:3,types:[3,3,1,0,0,0,0,0],result:3,code:compiler::emit_arm64_export(policy,&refs,"pick")?};
    let forged=compile("pub fn f(a:Ref,n:Int)->Int{n} fn main()->Int{0}")?;
    let bad=Entry{arity:2,types:[3,0,0,0,0,0,0,0],result:3,code:compiler::emit_arm64_export(policy,&forged,"f")?};
    std::fs::write(&image_path,native_image::encode(&[good,bad])?).map_err(|e|e.to_string())?;
    if cfg!(all(target_arch = "aarch64", any(target_os = "macos", target_os = "linux"))) {
        for (words,expected) in [
            (vec![0,u64::MAX,42,1],Some(u64::MAX)),
            (vec![0,u64::MAX,42,0],Some(42)),
            (vec![0,0,42,1],None),
            (vec![1,42,43],None),
        ] {
            let mut child=std::process::Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
                .arg("--trusted-image").arg(&image_path).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e|e.to_string())?;
            {
                let mut input=child.stdin.take().ok_or("runner stdin unavailable")?;
                for word in words {input.write_all(&word.to_le_bytes()).map_err(|e|e.to_string())?;}
            }
            let result=child.wait_with_output().map_err(|e|e.to_string())?;
            if let Some(value)=expected {
                assert!(result.status.success(),"{:?}",result.stderr);
                assert_eq!(result.stdout,[0u64.to_le_bytes(),value.to_le_bytes()].concat());
            }else {
                assert!(!result.status.success());
                assert!(result.stdout.is_empty(),"invalid reference returned");
            }
        }
    } else {
        // Non-ARM64 hosts can validate the image but must reject native execution.
        let result=std::process::Command::new(env!("CARGO_BIN_EXE_bina-native-runner"))
            .arg("--trusted-image").arg(&image_path).env_clear()
            .stdin(Stdio::null()).output().map_err(|e|e.to_string())?;
        assert!(!result.status.success(),"unsupported host executed ARM64 code");
        assert!(result.stdout.is_empty(),"unsupported host returned native data");
    }
    std::fs::remove_file(image_path).map_err(|e|e.to_string())?;
    let too_wide=compile("pub fn f(a:Int,b:Int,c:Int,d:Int,e:Int,f:Int,g:Int,h:Int,i:Int)->Int{a+i} fn main()->Int{0}")?;
    assert!(compiler::emit_arm64_export(policy, &too_wide, "f").is_err());
    // The branch encoding must carry into the third instruction byte
    // when the encoded displacement is above 65535.
    let mut tree = "byte_push(bytes(0x),42)".to_owned();
    for _ in 0..5 {
        tree = format!("byte_concat({tree},{tree})");
    }
    let long = compile(&format!(
        "pub fn choose(b:Bool)->Bytes{{if b{{{tree}}}else{{bytes(0x07)}}}} fn main()->Int{{0}}"
    ))?;
    let long_checked = compiler::load_compiled_package(&long)?;
    let long_code = compiler::emit_arm64_export(policy, &long, "choose")?;
    assert!(
        long_code.len() > 10000,
        "long branch code only {} bytes",
        long_code.len()
    );
    append_native_export(&mut asm, &mut c, policy, &long, "choose", "long_branch")?;
    for b in [true, false] {
        abi_case(
            &mut checks,
            &long_checked,
            "choose",
            "long_branch",
            &[Val::Bool(b)],
            usize::from(b),
        )?;
    }
    // 24 real local functions (including the export), all reachable.
    let mut chain = "fn f1(x:Int)->Int{x+1}\n".to_owned();
    for i in 2..24 {
        chain.push_str(&format!("fn f{i}(x:Int)->Int{{f{}(x)+1}}\n", i - 1));
    }
    chain.push_str("pub fn top(x:Int)->Int{f23(x)+1} fn main()->Int{0}");
    let chain_pkg = compile(&chain)?;
    let chain_checked = compiler::load_compiled_package(&chain_pkg)?;
    append_native_export(
        &mut asm,
        &mut c,
        policy,
        &chain_pkg,
        "top",
        "twenty_four_functions",
    )?;
    abi_case(
        &mut checks,
        &chain_checked,
        "top",
        "twenty_four_functions",
        &[Val::Int(18)],
        0,
    )?;
    // Multiple sizeable function bodies make the native unit larger
    // than a Bina Bytes value. Call both sides of the 64 KiB boundary.
    let mut large = String::new();
    for i in 1..=6 {
        large.push_str(&format!(
            "fn f{i}(b:Bool)->Bytes{{if b{{{tree}}}else{{bytes(0x07)}}}} "
        ));
    }
    large.push_str("pub fn across(b:Bool)->Bytes{byte_concat(f1(b),f6(b))} fn main()->Int{0}");
    let large_pkg = compile(&large)?;
    let large_checked = compiler::load_compiled_package(&large_pkg)?;
    let large_code = compiler::emit_arm64_export(policy, &large_pkg, "across")?;
    assert!(
        large_code.len() > 65536,
        "streamed native code only {} bytes",
        large_code.len()
    );
    append_native_export(&mut asm, &mut c, policy, &large_pkg, "across", "large_unit")?;
    for b in [true, false] {
        abi_case(
            &mut checks,
            &large_checked,
            "across",
            "large_unit",
            &[Val::Bool(b)],
            usize::from(b),
        )?;
    }
    let mut many = (1..=63)
        .map(|i| format!("fn f{i}(x:Int)->Int{{x+{i}}} "))
        .collect::<String>();
    many.push_str("pub fn edge(x:Int)->Int{f1(x)+f63(x)} fn main()->Int{0}");
    let many_pkg = compile(&many)?;
    let many_checked = compiler::load_compiled_package(&many_pkg)?;
    append_native_export(
        &mut asm,
        &mut c,
        policy,
        &many_pkg,
        "edge",
        "sixty_four_functions",
    )?;
    abi_case(
        &mut checks,
        &many_checked,
        "edge",
        "sixty_four_functions",
        &[Val::Int(21)],
        0,
    )?;
    // The indexed LDR instruction must carry the function-slot offset
    // into the third byte after slot 64, including the last slot.
    let mut wide_table = (1..=127)
        .map(|i| format!("fn f{i}(x:Int)->Int{{x+{i}}} "))
        .collect::<String>();
    wide_table.push_str("pub fn edge(x:Int)->Int{f1(x)+f64(x)+f65(x)+f127(x)} fn main()->Int{0}");
    let wide_pkg = compile(&wide_table)?;
    let wide_checked = compiler::load_compiled_package(&wide_pkg)?;
    append_native_export(
        &mut asm,
        &mut c,
        policy,
        &wide_pkg,
        "edge",
        "one_hundred_twenty_eight_functions",
    )?;
    abi_case(
        &mut checks,
        &wide_checked,
        "edge",
        "one_hundred_twenty_eight_functions",
        &[Val::Int(21)],
        0,
    )?;
    let mut widest = (1..=253)
        .map(|i| format!("fn f{i}(x:Int)->Int{{x+{i}}} "))
        .collect::<String>();
    widest.push_str("pub fn edge(x:Int)->Int{f1(x)+f128(x)+f129(x)+f253(x)} fn main()->Int{0}");
    let widest_pkg = compile(&widest)?;
    let widest_checked = compiler::load_compiled_package(&widest_pkg)?;
    append_native_export(
        &mut asm, &mut c, policy, &widest_pkg, "edge", "two_hundred_fifty_four_functions",
    )?;
    abi_case(
        &mut checks, &widest_checked, "edge", "two_hundred_fifty_four_functions", &[Val::Int(21)], 0,
    )?;
    let over = compile(&format!("fn extra()->Int{{0}} {widest}"))?;
    assert!(compiler::emit_arm64_export(policy, &over, "edge").is_err());

    checks.push_str("{uint64_t out=777;if(no_args(&out,8,0)!=0||out!=1)return 6; if(no_args(0,8,0)!=1)return 7;}\n");
    if cfg!(all(
        target_arch = "aarch64",
        any(target_os = "macos", target_os = "linux")
    )) {
        let asm_path = dir.join("bina-compiler-exports.s");
        let c_path = dir.join("bina-compiler-exports.c");
        let exe = dir.join("bina-compiler-exports");
        c.push_str(&format!(
            "int main(void){{{checks} puts(\"Native compiler exports passed\");return 0;}}\n"
        ));
        std::fs::write(&asm_path, asm).map_err(|e| e.to_string())?;
        std::fs::write(&c_path, c).map_err(|e| e.to_string())?;
        let build = std::process::Command::new("clang")
            .arg(&asm_path)
            .arg(&c_path)
            .arg("-o")
            .arg(&exe)
            .output()
            .map_err(|e| e.to_string())?;
        if !build.status.success() {
            return Err(String::from_utf8_lossy(&build.stderr).into_owned());
        }
        let run = std::process::Command::new(&exe)
            .output()
            .map_err(|e| e.to_string())?;
        assert!(
            run.status.success(),
            "native compiler exports: {:?}: {}",
            run.status,
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&run.stdout).trim(),
            "Native compiler exports passed"
        );
        println!("ARM64: {lexer_cases} lexer and {writer_cases} package-writer runtime calls plus ABI checks passed");
    }
    Ok(())
}

#[path = "lexer_tokens_fixture.rs"]
mod lexer_tokens_fixture;
