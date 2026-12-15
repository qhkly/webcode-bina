use binary_grammar_exp::compiler::{self, Program, Val};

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
    ];
    let mut asm = String::from(".text\n");
    let mut c = String::from("#include <stdint.h>\n#include <stdio.h>\n");
    let mut checks = String::new();
    for (i, (src, expected)) in examples.iter().enumerate() {
        let bpk = compile(src)?;
        let checked = compiler::load_compiled_package(&bpk)?;
        match expected {
            Some(n) => assert_eq!(checked.run()?, Val::Int(*n)),
            None => assert!(checked.run().is_err()),
        }
        let code = compiler::emit_arm64_subset(policy, &bpk)?;
        assert_eq!(&code[..8], &[0xe8, 3, 0, 0xaa, 0xe9, 3, 0, 0x91]);
        if i == 0 {
            assert_eq!(
                code,
                vec![
                    0xe8, 3, 0, 0xaa, 0xe9, 3, 0, 0x91, 0xff, 3, 8, 0xd1, 0xea, 3, 0, 0x91, 0x0b,
                    0, 0x82, 0xd2, 0x40, 5, 0x80, 0xd2, 0, 0, 0xa0, 0xf2, 0, 0, 0xc0, 0xf2, 0, 0,
                    0xe0, 0xf2, 0xe0, 0x0f, 0x1f, 0xf8, 0xe0, 7, 0x41, 0xf8, 0x3f, 1, 0, 0x91, 0,
                    1, 0, 0xf9, 0, 0, 0x80, 0x52, 0xc0, 3, 0x5f, 0xd6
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
        let wrapper = if cfg!(target_os = "macos") { format!("_bina_abi_{i}") } else { format!("bina_abi_{i}") };
        asm.push_str(&format!(".p2align 2\n.globl {wrapper}\n{wrapper}:\nstp x29,x30,[sp,#-32]!\nstp x19,x20,[sp,#16]\nmov x29,sp\nmov x19,#123\nmov x20,#456\nbl {symbol}\nmov x9,sp\ncmp x9,x29\nb.ne 1f\ncmp x19,#123\nb.ne 1f\ncmp x20,#456\nb.eq 2f\n1: mov w0,#99\n2: mov sp,x29\nldp x19,x20,[sp,#16]\nldp x29,x30,[sp],#32\nret\n"));
        c.push_str(&format!("extern int bina_abi_{i}(int64_t*);\n"));
        let expected_bits = expected.unwrap_or(777) as u64;
        let status = if expected.is_some() { 0 } else { 1 };
        checks.push_str(&format!("v=777; if(bina_abi_{i}(&v)!={status} || (uint64_t)v!=UINT64_C({expected_bits})) {{fprintf(stderr,\"case {i} failed\\n\"); return 1;}}\n"));
    }
    for src in [
        "fn main()->Bool{true}",
        "fn main()->Int{byte_len(bytes(0x01))}",
        "fn f()->Int{1} fn main()->Int{f()}",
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
            examples.len()
        );
    }
    Ok(())
}
