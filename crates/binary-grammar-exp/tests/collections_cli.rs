use binary_grammar_exp::compiler::{
    check_source, check_source_diagnostic, compile_package, load_compiled_package, source_to_graph,
    Val,
};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
static SERIAL: AtomicUsize = AtomicUsize::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "bina-collections-test-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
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
fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bina"))
        .args(args)
        .output()
        .unwrap()
}
fn ok(o: Output, expected: &str) {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), expected);
}
fn err(o: Output, expected: &str) {
    assert!(!o.status.success());
    assert!(o.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&o.stderr).contains(expected),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}
#[test]
fn explicit_next_is_identical_graph_package_and_native_execution() {
    let old = "fn main()->Int{while i:Int=0;i<42{i+1}}";
    let sugar = "fn main()->Int{while (i:Int=0;i<42){next: i+1}}";
    assert_eq!(
        source_to_graph(old).unwrap(),
        source_to_graph(sugar).unwrap()
    );
    let old = check_source(old).unwrap();
    let new = check_source(sugar).unwrap();
    assert_eq!(old.run().unwrap(), Val::Int(42));
    let package = compile_package(&new).unwrap();
    assert_eq!(compile_package(&old).unwrap(), package);
    assert_eq!(
        load_compiled_package(&package).unwrap().run().unwrap(),
        Val::Int(42)
    );
    assert_eq!(
        check_source_diagnostic(sugar).unwrap().run().unwrap(),
        Val::Int(42)
    );
    assert_eq!(
        check_source("fn next(x:Int)->Int{x+1} fn main()->Int{while i:Int=0;i<42{next(i)}}")
            .unwrap()
            .run()
            .unwrap(),
        Val::Int(42)
    );
    let malformed = "fn main()->Int{while (i:Int=0;i<42){next: true}}";
    let d = check_source_diagnostic(malformed).err().unwrap();
    let span = d.span.unwrap();
    assert_eq!(&malformed[span.start_byte..span.end_byte], "true");
    let t = Temp::new();
    let p = t.0.join("sugar.bina");
    fs::write(&p, sugar).unwrap();
    ok(cli(&["run", p.to_str().unwrap()]), "42");
    let exe = t.0.join(if cfg!(windows) { "sugar.exe" } else { "sugar" });
    let built = cli(&["build", p.to_str().unwrap(), exe.to_str().unwrap()]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    ok(Command::new(exe).output().unwrap(), "42");
}
#[test]
fn local_vector_examples_and_host_boundary() {
    let t = Temp::new();
    let p = t.0.join("vec.bina");
    let file = p.to_str().unwrap();
    fs::write(
        &p,
        include_str!("../../../examples/collections/brackets.bina"),
    )
    .unwrap();
    ok(cli(&["run-collections", file]), "true");
    ok(cli(&["run", file]), "true");
    fs::write(
        &p,
        include_str!("../../../examples/collections/primes.bina"),
    )
    .unwrap();
    ok(cli(&["run", file]), "true");
    let imports="import vec.new()->Ref; import vec.push(v:Ref,x:Int)->Bool; import vec.pop(v:Ref)->Int; import vec.len(v:Ref)->Int; import vec.get(v:Ref,i:Int)->Int; import vec.set(v:Ref,i:Int,x:Int)->Bool;";
    for (body,expected) in [
        ("fn main()->Int{let v:Ref=vec.new();let x:Bool=vec.push(v,7);let y:Bool=vec.push(v,9);let z:Bool=vec.set(v,0,42);let a:Int=vec.pop(v);vec.get(v,0)+a}","51"),
        ("fn main()->Int{let a:Ref=vec.new();let b:Ref=vec.new();let x:Bool=vec.push(a,1);vec.len(b)}","0"),
        ("fn main()->Int{let a:Ref=vec.new();let alias:Ref=a;let x:Bool=vec.push(alias,8);vec.get(a,0)}","8"),
    ] {fs::write(&p,format!("{imports}{body}")).unwrap();ok(cli(&["run-collections",file]),expected);}
    for (body, expected) in [
        (
            "fn main()->Int{vec.pop(vec.new())}",
            "pop from empty vector",
        ),
        (
            "fn main()->Int{vec.get(vec.new(),0-1)}",
            "vector index out of bounds",
        ),
        (
            "fn main()->Bool{vec.set(vec.new(),0,1)}",
            "vector index out of bounds",
        ),
        ("fn main()->Ref{vec.new()}", "handles cannot escape"),
        ("fn main()->Int{vec.get(1,0)}", "type error"),
    ] {
        fs::write(&p, format!("{imports}{body}")).unwrap();
        err(cli(&["run-collections", file]), expected);
    }
    fs::write(
        &p,
        "import refs.input(i:Int)->Ref;fn main()->Int{let x:Ref=refs.input(1);0}",
    )
    .unwrap();
    err(
        cli(&["run-collections", file]),
        "ungranted host import refs.input",
    );
    fs::write(&p, "import vec.new()->Int;fn main()->Int{vec.new()}").unwrap();
    err(
        cli(&["run-collections", file]),
        "ungranted host import vec.new",
    );
    err(cli(&["run", file]), "unresolved package imports");
    fs::write(&p, "import vec.new()->Ref; import refs.input(i:Int)->Ref; fn main()->Int{let v:Ref=vec.new();0}").unwrap();
    err(cli(&["run", file]), "unresolved package imports");
    fs::write(
        &p,
        "import refs.input(i:Int)->Ref;fn main()->Int{let x:Ref=refs.input(1);0}",
    )
    .unwrap();
    err(cli(&["run", file]), "unresolved package imports");
    fs::write(&p, "import vec.new()->Ref;fn main()->Ref{vec.new()}").unwrap();
    err(cli(&["run", file]), "handles cannot escape");
    fs::write(
        &p,
        "import vec.new()->Ref;import vec.len(v:Ref)->Int;fn main()->Int{vec.len(vec.new())}",
    )
    .unwrap();
    ok(cli(&["run", file]), "0");
    let w = t.0.join("vec.wml");
    let graph = cli(&["graph", file]);
    assert!(graph.status.success());
    fs::write(&w, graph.stdout).unwrap();
    err(
        cli(&["run", w.to_str().unwrap()]),
        "unresolved package imports",
    );
    let exe = t.0.join("unsupported-native");
    let output = cli(&["build", file, exe.to_str().unwrap()]);
    assert!(
        !output.status.success(),
        "native build must not pretend it supports vec imports"
    );
    assert!(!exe.exists());
}

#[test]
fn checked_package_vectors_match_source_and_never_grant_other_hosts() {
    let t = Temp::new();
    // Real CLI path: source -> stored graph -> existing checked IR compiler.
    let compile = |name: &str, source: &str| {
        let src = t.0.join(format!("{name}.bina"));
        let net = t.0.join(format!("{name}.bnet"));
        let pkg = t.0.join(format!("{name}.bpk"));
        fs::write(&src, source).unwrap();
        for args in [
            ["store-file", src.to_str().unwrap(), net.to_str().unwrap()],
            [
                "package-compile-ir",
                net.to_str().unwrap(),
                pkg.to_str().unwrap(),
            ],
        ] {
            let output = cli(&args);
            assert!(
                output.status.success(),
                "{}: {}",
                args[0],
                String::from_utf8_lossy(&output.stderr)
            );
        }
        assert!(fs::read(&pkg).unwrap().starts_with(b"BINAIR01"));
        (src, pkg)
    };
    for (name, code, expected) in [
        (
            "vector",
            include_str!("../../../examples/collections/vector.bina"),
            "51",
        ),
        (
            "brackets",
            include_str!("../../../examples/collections/brackets.bina"),
            "true",
        ),
        ("pure", "fn main()->Int{40+2}", "42"),
        (
            "array",
            include_str!("../../../examples/collections/array.bina"),
            "true",
        ),
        (
            "frequency",
            include_str!("../../../examples/collections/frequency.bina"),
            "true",
        ),
        (
            "ordered",
            include_str!("../../../examples/collections/ordered.bina"),
            "true",
        ),
        (
            "queue",
            include_str!("../../../examples/collections/queue.bina"),
            "true",
        ),
    ] {
        let (src, pkg) = compile(name, code);
        ok(cli(&["run", src.to_str().unwrap()]), expected);
        ok(cli(&["run", pkg.to_str().unwrap()]), expected);
        ok(cli(&["run-collections", pkg.to_str().unwrap()]), expected);
        // Repeated in the same Rust process, not merely separate CLI processes.
        let bytes = fs::read(&pkg).unwrap();
        let a = binary_grammar_exp::collections::run_compiled(&bytes, false).unwrap();
        let b = binary_grammar_exp::collections::run_compiled(&bytes, false).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.to_string(), expected);
    }
    let imports =
        "import vec.new()->Ref;import vec.get(v:Ref,i:Int)->Int;import vec.pop(v:Ref)->Int;";
    for (name, body, expected) in [
        (
            "bounds",
            "fn main()->Int{vec.get(vec.new(),0-1)}",
            "vector index out of bounds",
        ),
        (
            "empty",
            "fn main()->Int{vec.pop(vec.new())}",
            "empty vector",
        ),
        (
            "escape",
            "fn main()->Ref{vec.new()}",
            "handles cannot escape",
        ),
    ] {
        let (src, pkg) = compile(name, &format!("{imports}{body}"));
        err(cli(&["run", src.to_str().unwrap()]), expected);
        err(cli(&["run", pkg.to_str().unwrap()]), expected);
    }
    for (name,source,denied) in [
        ("wrong","import vec.new()->Int;fn main()->Int{vec.new()}","ungranted host import vec.new"),
        ("other","import refs.input(i:Int)->Ref;fn main()->Int{0}","ungranted host import refs.input"),
        ("mixed","import vec.new()->Ref;import refs.input(i:Int)->Ref;fn main()->Int{let a:Ref=vec.new();0}","ungranted host import refs.input"),
    ] {
        let (_,pkg)=compile(name,source);
        err(cli(&["run",pkg.to_str().unwrap()]),"unresolved package imports");
        err(cli(&["run-collections",pkg.to_str().unwrap()]),denied);
    }
    for (name,source,expected) in [
        ("map-missing","import hashmap.new()->Ref;import hashmap.get(m:Ref,k:Int)->Int;fn main()->Int{hashmap.get(hashmap.new(),10)}","map key not found"),
        ("tree-missing","import treemap.new()->Ref;import treemap.lower_bound(m:Ref,k:Int)->Int;fn main()->Int{treemap.lower_bound(treemap.new(),42)}","tree map lower bound not found"),
        ("set-missing","import treeset.new()->Ref;import treeset.lower_bound(s:Ref,k:Int)->Int;fn main()->Int{treeset.lower_bound(treeset.new(),42)}","tree set lower bound not found"),
        ("empty-queue","import queue.new()->Ref;import queue.pop(q:Ref)->Int;fn main()->Int{queue.pop(queue.new())}","pop from empty queue"),
        ("empty-deque","import deque.new()->Ref;import deque.front(d:Ref)->Int;fn main()->Int{deque.front(deque.new())}","empty deque"),
        ("wrong-kind","import vec.new()->Ref;import hashmap.len(m:Ref)->Int;fn main()->Int{hashmap.len(vec.new())}","local container handle type mismatch"),
    ] {
        let (src,pkg)=compile(name,source);
        err(cli(&["run",src.to_str().unwrap()]),expected);
        err(cli(&["run",pkg.to_str().unwrap()]),expected);
    }
    let array_imports="import array.new(n:Int,initial:Int)->Ref;import array.get(a:Ref,i:Int)->Int;import array.set(a:Ref,i:Int,x:Int)->Bool;";
    for (name, body, expected) in [
        (
            "array-negative-length",
            "fn main()->Int{let a:Ref=array.new(-1,0);0}",
            "array length must be nonnegative",
        ),
        (
            "array-length-over-limit",
            "fn main()->Int{let a:Ref=array.new(65537,0);0}",
            "array length exceeds local container element limit",
        ),
        (
            "array-negative-index",
            "fn main()->Int{array.get(array.new(2,0),-1)}",
            "array index out of bounds",
        ),
        (
            "array-empty-index",
            "fn main()->Int{array.get(array.new(0,0),0)}",
            "array index out of bounds",
        ),
        (
            "array-high-index",
            "fn main()->Bool{array.set(array.new(2,0),2,99)}",
            "array index out of bounds",
        ),
        (
            "array-shared-budget",
            "fn main()->Int{let a:Ref=array.new(65536,0);let b:Ref=array.new(1,0);0}",
            "array length exceeds local container element limit",
        ),
        (
            "array-handle-escape",
            "fn main()->Ref{array.new(1,0)}",
            "handles cannot escape",
        ),
    ] {
        let (src, pkg) = compile(name, &format!("{array_imports}{body}"));
        err(cli(&["run", src.to_str().unwrap()]), expected);
        err(cli(&["run", pkg.to_str().unwrap()]), expected);
    }
    let (src,pkg)=compile("array-as-vec","import array.new(n:Int,x:Int)->Ref;import vec.push(v:Ref,x:Int)->Bool;fn main()->Bool{vec.push(array.new(1,0),9)}");
    err(
        cli(&["run", src.to_str().unwrap()]),
        "local container handle type mismatch",
    );
    err(
        cli(&["run", pkg.to_str().unwrap()]),
        "local container handle type mismatch",
    );
    let (_, pkg) = compile(
        "array-bad-signature",
        "import array.new(n:Bool,x:Int)->Ref;fn main()->Int{0}",
    );
    err(
        cli(&["run", pkg.to_str().unwrap()]),
        "unresolved package imports",
    );
    err(
        cli(&["run-collections", pkg.to_str().unwrap()]),
        "ungranted host import array.new",
    );
    let (_, pkg) = compile(
        "array-push",
        "import array.push(a:Ref,x:Int)->Bool;fn main()->Int{0}",
    );
    err(
        cli(&["run", pkg.to_str().unwrap()]),
        "unresolved package imports",
    );
    let exe = t.0.join("no-native-array");
    let native = cli(&[
        "build",
        t.0.join("array.bina").to_str().unwrap(),
        exe.to_str().unwrap(),
    ]);
    assert!(!native.status.success() && !exe.exists());
    let exe = t.0.join("no-native-hash");
    let source = t.0.join("frequency.bina");
    let built = cli(&["build", source.to_str().unwrap(), exe.to_str().unwrap()]);
    assert!(!built.status.success());
    assert!(!exe.exists());
    let (_, malicious) = compile(
        "hash-order",
        "import hashmap.lower_bound(m:Ref,k:Int)->Int;fn main()->Int{0}",
    );
    err(
        cli(&["run", malicious.to_str().unwrap()]),
        "unresolved package imports",
    );
    err(
        cli(&["run-collections", malicious.to_str().unwrap()]),
        "ungranted host import hashmap.lower_bound",
    );
    let (_, pure) = compile("malformed-fixture", "fn main()->Int{42}");
    let bytes = fs::read(pure).unwrap();
    for (name, input) in [
        ("header", b"BINAPK01".to_vec()),
        ("truncated", bytes[..bytes.len() - 1].to_vec()),
        ("trailing", [bytes.as_slice(), &[0]].concat()),
    ] {
        let file = t.0.join(format!("{name}.bpk"));
        fs::write(&file, input).unwrap();
        let result = cli(&["run", file.to_str().unwrap()]);
        assert!(!result.status.success(), "{name} malformed accepted");
        assert!(result.stdout.is_empty());
    }
    #[cfg(unix)]
    {
        // User-selected file only; link/nonregular paths rejected at loader.
        let link = t.0.join("symlink.bpk");
        std::os::unix::fs::symlink(t.0.join("pure.bpk"), &link).unwrap();
        err(
            cli(&["run", link.to_str().unwrap()]),
            "invalid or oversized local checked package",
        );
    }
}

#[test]
fn standard_prelude_resolves_only_used_exact_imports_and_preserves_source_checked_ir() {
    use binary_grammar_exp::compiler::Ty;
    let implicit="fn main()->Int{let v=vec.new();let x:Bool=vec.push(v,9);vec.pop(v)}";
    let explicit="import vec.new()->Ref; import vec.push(v:Ref,x:Int)->Bool; import vec.pop(v:Ref)->Int; fn main()->Int{let v:Ref=vec.new();let x:Bool=vec.push(v,9);vec.pop(v)}";
    let a=check_source(implicit).unwrap();
    let b=check_source(explicit).unwrap();
    let imports=|program:&binary_grammar_exp::compiler::Program| {
        let mut imports=program.imports();
        imports.sort_by_key(|i|format!("{}.{}",i.alias,i.name));imports
    };
    assert_eq!(imports(&a),imports(&b));
    assert_eq!(imports(&a).len(),3);
    assert_eq!(a.ty(),Ty::Int);
    assert!(check_source("fn main()->Int{42}").unwrap().imports().is_empty());
    assert!(check_source("fn main()->Bytes{\"vec.new()\"}").unwrap().imports().is_empty());
    let t=Temp::new();
    let source=t.0.join("prelude.bina");let file=source.to_str().unwrap();
    fs::write(&source,implicit).unwrap();
    ok(cli(&["run",file]),"9");
    let pkg=t.0.join("prelude.bpk");
    let bytes=compile_package(&a).unwrap();fs::write(&pkg,&bytes).unwrap();
    ok(cli(&["run",pkg.to_str().unwrap()]),"9");
    let net=t.0.join("prelude.bnet");
    let from_graph=t.0.join("prelude-graph.bpk");
    assert!(cli(&["store-file",file,net.to_str().unwrap()]).status.success());
    assert!(cli(&["package-compile-ir",net.to_str().unwrap(),from_graph.to_str().unwrap()]).status.success());
    ok(cli(&["run",from_graph.to_str().unwrap()]),"9");
    assert_eq!(binary_grammar_exp::collections::run_compiled(&bytes,false).unwrap(), binary_grammar_exp::compiler::Val::Int(9));
    let explicit_bytes=compile_package(&b).unwrap();
    assert_eq!(binary_grammar_exp::collections::run_compiled(&explicit_bytes,false).unwrap(),binary_grammar_exp::compiler::Val::Int(9));
    fs::write(&source,include_str!("../../../examples/collections/prelude.bina")).unwrap();
    ok(cli(&["run",file]),"12");
    // Every existing container example is also usable without its repetitive
    // declarations; this exercises the shared whitelist across all eight kinds.
    for (code, expected) in [
        (include_str!("../../../examples/collections/array.bina"),"true"),
        (include_str!("../../../examples/collections/vector.bina"),"51"),
        (include_str!("../../../examples/collections/frequency.bina"),"true"),
        (include_str!("../../../examples/collections/ordered.bina"),"true"),
        (include_str!("../../../examples/collections/queue.bina"),"true"),
        (include_str!("../../../examples/collections/brackets.bina"),"true"),
    ] {
        let sugar=code.lines().filter(|line|!line.trim_start().starts_with("import ")).collect::<Vec<_>>().join("\n");
        fs::write(&source,sugar).unwrap();ok(cli(&["run",file]),expected);
    }
    let exe=t.0.join("no-native-prelude");
    let built=cli(&["build",file,exe.to_str().unwrap()]);
    assert!(!built.status.success()&&!exe.exists());
}

#[test]
fn prelude_never_overrides_explicit_contract_or_grants_other_hosts() {
    let t=Temp::new();let source=t.0.join("prelude-cases.bina");let file=source.to_str().unwrap();
    // An explicit declaration after the call wins, without duplicating it.
    let after="fn main()->Int{let v=vec.new();vec.len(v)} import vec.new()->Ref;";
    let program=check_source(after).unwrap();
    assert_eq!(program.imports().len(),2);
    fs::write(&source,after).unwrap();ok(cli(&["run",file]),"0");
    let wrong="import vec.new(x:Int)->Ref;fn main()->Int{let v=vec.new(1);vec.len(v)}";
    fs::write(&source,wrong).unwrap();err(cli(&["run",file]),"unresolved package imports");
    let mixed="import external.read()->Int;fn main()->Int{let v=vec.new();vec.len(v)}";
    fs::write(&source,mixed).unwrap();err(cli(&["run",file]),"unresolved package imports");
    let escaped="fn main()->Ref{vec.new()}";
    fs::write(&source,escaped).unwrap();err(cli(&["run",file]),"cannot escape invocation");
    let scope="fn f(v:Ref)->Int{vec.len(v)}fn main()->Int{let v=vec.new();f(v)}";
    fs::write(&source,scope).unwrap();ok(cli(&["run",file]),"0");
    let unknown="fn main()->Int{vec.made_up()}";
    let d=check_source_diagnostic(unknown).err().unwrap();
    assert!(d.message.contains("unknown function vec.made_up"));
    let span=d.span.unwrap();assert_eq!(&unknown[span.start_byte..span.end_byte],"vec.made_up()");
    for bad in [
        "fn main()->Int{let v=vec.new(1);vec.len(v)}",
        "fn main()->Int{let v:Int=vec.new();v}",
        "fn main()->Int{let v=1;v}",
        "fn main()->Int{let v=other.new();1}",
        "import vec.new()->Int;fn main()->Int{let v=vec.new();1}",
    ] { assert!(check_source_diagnostic(bad).is_err(),"{bad}"); }
}

#[test]
fn fixed_array_fold_source_graph_and_checked_packages() {
    let cases=[
        (include_str!("../../../examples/collections/array-fold.bina"),"13"),
        ("fn main()->Int{let a=array.new(0,7);for x in a with sum:Int=19{next:sum+x}}","19"),
        ("fn main()->Bool{let a=array.new(3,7);for x in a with ok:Bool=true{next:false}}","false"),
        ("fn main()->Int{let a=array.new(3,2);let alias:Ref=a;for x in alias with sum:Int=0{next:let changed:Bool=array.set(a,2,9);sum+x}}","13"),
        ("fn main()->Int{let a=array.new(3,2);let b=array.new(2,5);for x in a with sum:Int=0{next:sum+(for y in b with subtotal:Int=0{next:subtotal+x+y})}}","42"),
        ("fn main()->Int{let a=array.new(2,4);let x:Int=100;let sum:Int=20;let result:Int=for x in a with sum:Int=sum{next:sum+x};x+sum+result}","148"),
        ("fn main()->Bytes{let a=array.new(2,65);for x in a with bytes:Bytes=\"\"{next:byte_push(bytes,x)}}","0x4141"),
    ];
    for (code,expected) in cases {
        let checked=check_source(code).unwrap_or_else(|e|panic!("{code}: {e}"));
        let t=Temp::new();
        let src=t.0.join("fold.bina");let graph=t.0.join("fold.bnet");
        let package=t.0.join("fold.bpk");let direct=t.0.join("direct.bpk");
        fs::write(&src,code).unwrap();
        let file=src.to_str().unwrap();
        ok(cli(&["run",file]),expected);
        let bytes=compile_package(&checked).unwrap();
        assert!(load_compiled_package(&bytes).is_ok());
        fs::write(&direct,bytes).unwrap();
        ok(cli(&["run",direct.to_str().unwrap()]),expected);
        assert!(cli(&["store-file",file,graph.to_str().unwrap()]).status.success());
        assert!(cli(&["package-compile-ir",graph.to_str().unwrap(),package.to_str().unwrap()]).status.success());
        ok(cli(&["run",package.to_str().unwrap()]),expected);
    }
}
#[test]
fn fixed_array_fold_rejects_unknown_kind_step_binding_and_budget() {
    fn fails(o:Output,expected:&str){let error=String::from_utf8_lossy(&o.stderr);assert!(!o.status.success() && error.contains(expected),"{error}");}
    for (code,reason) in [
        ("fn main()->Int{let a=queue.new();for x in a with sum:Int=0{next:sum+x}}","local fixed Array"),
        ("fn go(a:Ref)->Int{for x in a with sum:Int=0{next:sum+x}} fn main()->Int{go(array.new(2,3))}","local fixed Array"),
        ("fn main()->Int{let a=array.new(3,4);for x in a with sum:Int=0{next:true}}","step must return"),
        ("fn main()->Int{let a=array.new(3,4);for x in a with x:Int=0{next:x}}","duplicate array fold"),
        ("fn main()->Int{let a=array.new(3,4);for x in a with sum:Int=x{next:sum+x}}","unknown variable"),
        ("import array.len(a:Ref)->Bool; fn main()->Int{let a=array.new(3,4);for x in a with sum:Int=0{next:x+sum}}","exact standard array or Vec imports"),
    ] {
        let e=check_source(code).err().expect("expected rejection");
        assert!(e.contains(reason),"{reason}: {e}");
    }
    let wrong="fn main()->Int{let a=array.new(3,4);for x in a with sum:Int=0{next:true}}";
    let diagnostic=check_source_diagnostic(wrong).err().unwrap();
    let span=diagnostic.span.unwrap();
    assert_eq!(&wrong[span.start_byte..span.end_byte],"true");
    let t=Temp::new();
    let p=t.0.join("limit.bina");
    let code="fn main()->Int{let a=array.new(3000,1);for x in a with sum:Int=0{next:sum+x}}";
    fs::write(&p,code).unwrap();
    fails(cli(&["run",p.to_str().unwrap()]),"budget exceeded");
    let bytes=compile_package(&check_source(code).unwrap()).unwrap();
    let error=binary_grammar_exp::collections::run_compiled(&bytes,false).unwrap_err();
    assert!(error.contains("budget exceeded"),"{error}");
    let p2=t.0.join("native");
    fails(cli(&["build",p.to_str().unwrap(),p2.to_str().unwrap()]),"unresolved package imports");
}

#[test]
fn fixed_array_foreach_source_graph_checked_and_no_implicit_break() {
    let cases=[
        (include_str!("../../../examples/collections/array-foreach.bina"),"45"),
        ("fn main()->Int{let a=array.new(4,7);let count:Int=for x in a{let changed:Bool=array.set(a,3,x+1);false};count*10+array.get(a,3)}","49"),
        ("fn main()->Int{let a=array.new(0,7);for x in a{array.set(a,0,x)}}","0"),
        ("fn main()->Int{let a=array.new(3,4);for x in a{false}}","3"),
        ("fn main()->Int{let a=array.new(2,4);for x in a{byte_push(\"\",x)}}","2"),
        ("fn main()->Int{let a=array.new(2,4);let b=array.new(3,2);for x in a{for y in b{x+y}}}","2"),
        ("fn main()->Int{let a=array.new(3,4);let x:Int=10;let c:Int=for x in a{x+1};x+c}","13"),
        ("fn main()->Int{let a=array.new(2,4);for x in a with sum:Int=0{next:sum+(for y in a{x+y})}}","4"),
    ];
    for (code,expected) in cases {
        let checked=check_source(code).unwrap_or_else(|e|panic!("{code}: {e}"));
        let t=Temp::new();let src=t.0.join("foreach.bina");let graph=t.0.join("foreach.bnet");
        let package=t.0.join("foreach.bpk");let direct=t.0.join("direct.bpk");
        fs::write(&src,code).unwrap();
        let file=src.to_str().unwrap();
        ok(cli(&["run",file]),expected);
        fs::write(&direct,compile_package(&checked).unwrap()).unwrap();
        ok(cli(&["run",direct.to_str().unwrap()]),expected);
        assert!(cli(&["store-file",file,graph.to_str().unwrap()]).status.success());
        assert!(cli(&["package-compile-ir",graph.to_str().unwrap(),package.to_str().unwrap()]).status.success());
        ok(cli(&["run",package.to_str().unwrap()]),expected);
    }
    for (code,reason) in [
        ("fn main()->Int{let a=queue.new();for x in a{x}}","local fixed Array"),
        ("fn f(a:Ref)->Int{for x in a{x}}fn main()->Int{f(array.new(3,4))}","local fixed Array"),
        ("fn main()->Int{let a=array.new(3,4);for x in a{a}}","body must return a scalar"),
        ("fn main()->Int{let a=array.new(3,4);let c:Int=for x in a{x};x}","unknown variable"),
        ("import array.get(a:Ref,i:Int)->Bool;fn main()->Int{let a=array.new(3,4);for x in a{x}}","exact standard array or Vec imports"),
    ] {
        let e=check_source(code).err().expect("expected rejection");assert!(e.contains(reason),"{reason}: {e}");
    }
    let wrong="fn main()->Int{let a=array.new(3,4);for x in a{a}}";
    let span=check_source_diagnostic(wrong).err().unwrap().span.unwrap();
    assert_eq!(&wrong[span.start_byte..span.end_byte],"a");
}

#[test]
fn dynamic_vec_iteration_protected_source_graph_and_checked_packages() {
    let cases=[
        (include_str!("../../../examples/collections/vec-fold.bina"),"8"),
        (include_str!("../../../examples/collections/vec-foreach.bina"),"25"),
        ("fn main()->Int{let v=vec.new();for x in v{false}}","0"),
        ("fn main()->Int{let v=vec.new();for x in v with sum:Int=17{next:sum+x}}","17"),
        ("fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,7);let q:Bool=vec.push(v,8);for x in v{false}}","2"),
        ("fn main()->Bool{let v=vec.new();let p:Bool=vec.push(v,7);for x in v with b:Bool=true{next:false}}","false"),
        ("fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,7);let q:Bool=vec.push(v,8);for x in v with sum:Int=0{next:sum+(for y in v with inner:Int=0{next:inner+x+y})}}","60"),
        ("fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,7);let q:Bool=vec.push(v,8);let other=vec.new();let n:Int=for x in v{vec.push(other,x)};n*10+vec.len(other)}","22"),
        ("fn main()->Int{let v:Ref=vec.new();let p:Bool=vec.push(v,1);let count:Int=for x in v{x};let q:Bool=vec.push(v,2);count*10+vec.len(v)}","12"),
        ("fn main()->Int{let a=array.new(2,4);let v=vec.new();let p:Bool=vec.push(v,1);for x in a with sum:Int=0{next:sum+(for y in v{x+y})}}","2"),
    ];
    for (code,expected) in cases {
        let checked=check_source(code).unwrap_or_else(|e|panic!("{code}: {e}"));
        let t=Temp::new();let src=t.0.join("vec.bina");let graph=t.0.join("vec.bnet");
        let package=t.0.join("vec.bpk");let direct=t.0.join("direct.bpk");
        fs::write(&src,code).unwrap();let file=src.to_str().unwrap();
        ok(cli(&["run",file]),expected);
        fs::write(&direct,compile_package(&checked).unwrap()).unwrap();
        ok(cli(&["run",direct.to_str().unwrap()]),expected);
        assert!(cli(&["store-file",file,graph.to_str().unwrap()]).status.success());
        assert!(cli(&["package-compile-ir",graph.to_str().unwrap(),package.to_str().unwrap()]).status.success());
        ok(cli(&["run",package.to_str().unwrap()]),expected);
    }
}
#[test]
fn dynamic_vec_iteration_denies_resize_through_every_alias_and_rejects_unknown_hosts() {
    let cases=[
        ("fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,3);for x in v{vec.push(v,x)}}","cannot resize Vec during iteration"),
        ("fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,3);let alias:Ref=v;for x in v{vec.pop(alias)}}","cannot resize Vec during iteration"),
        ("fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,3);let alias:Ref=v;for x in v{let old:Int=vec.pop(alias);vec.push(alias,old)}}","cannot resize Vec during iteration"),
        ("fn mutate(v:Ref)->Bool{vec.push(v,1)}fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,3);for x in v{mutate(v)}}","cannot resize Vec during iteration"),
        ("fn main()->Int{let v=vec.new();let p:Bool=vec.push(v,3);for x in v{for y in v{vec.pop(v)}}}","cannot resize Vec during iteration"),
        ("fn main()->Int{let v=vec.new();let i:Int=while n:Int=0;n<1200{let p:Bool=vec.push(v,1);n+1};for x in v{x}}","budget exceeded"),
    ];
    for (code,reason) in cases {
        let t=Temp::new();let src=t.0.join("vec.bina");let package=t.0.join("vec.bpk");
        fs::write(&src,code).unwrap();
        let checked=check_source(code).unwrap_or_else(|e|panic!("{code}: {e}"));
        fs::write(&package,compile_package(&checked).unwrap()).unwrap();
        for file in [&src,&package]{
            let out=cli(&["run",file.to_str().unwrap()]);
            let err=String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success()&&err.contains(reason),"{code}: {err}");
        }
    }
    for (code,reason) in [
        ("fn f(v:Ref)->Int{for x in v{x}}fn main()->Int{f(vec.new())}","unknown Ref"),
        ("fn main()->Int{let v=hashset.new();for x in v{x}}","local fixed Array or Vec"),
        ("import vec.get(v:Ref,i:Int)->Bool;fn main()->Int{let v=vec.new();for x in v{x}}","exact standard array or Vec imports"),
    ] {
        let err=check_source(code).err().expect("invalid source accepted");assert!(err.contains(reason),"{err}");
    }
    let t=Temp::new();let src=t.0.join("vec.bina");
    fs::write(&src,include_str!("../../../examples/collections/vec-fold.bina")).unwrap();
    let out=cli(&["build",src.to_str().unwrap(),t.0.join("native").to_str().unwrap()]);
    assert!(!out.status.success()&&String::from_utf8_lossy(&out.stderr).contains("unresolved package imports"));
}

#[test]
fn local_text_prelude_and_checked_package_equivalence() {
    let t=Temp::new();
    let compile=|name:&str,code:&str| {
        let src=t.0.join(format!("{name}.bina"));
        let net=t.0.join(format!("{name}.bnet"));
        let pkg=t.0.join(format!("{name}.bpk"));
        fs::write(&src,code).unwrap();
        for args in [["store-file",src.to_str().unwrap(),net.to_str().unwrap()],
          ["package-compile-ir",net.to_str().unwrap(),pkg.to_str().unwrap()]] {
            let o=cli(&args); assert!(o.status.success(),"{}",String::from_utf8_lossy(&o.stderr));
        }
        (src,pkg)
    };
    let code=include_str!("../../../examples/collections/text.bina");
    let (s,p)=compile("text",code);
    ok(cli(&["run",s.to_str().unwrap()]),"true");
    ok(cli(&["run",p.to_str().unwrap()]),"true");
    assert_eq!(check_source("fn main()->Int{utf8.len(bytes(0x6162))}").unwrap().imports().len(),1);
    let native=t.0.join("no-native-text");
    assert!(!cli(&["build",s.to_str().unwrap(),native.to_str().unwrap()]).status.success());
    assert!(!native.exists());
    for (n,code,error) in [
        ("empty","fn main()->Int{int.parse(bytes(0x))}","invalid decimal integer text"),
        ("white","fn main()->Int{int.parse(\" 1\")}","invalid decimal integer text"),
        ("plus","fn main()->Int{int.parse(\"+\")}","invalid decimal integer text"),
        ("not-ascii","fn main()->Int{int.parse(\"１\")}","invalid decimal integer text"),
        ("fraction","fn main()->Int{int.parse(\"1.0\")}","invalid decimal integer text"),
        ("max","fn main()->Int{int.parse(\"9223372036854775808\")}","decimal integer overflow"),
        ("min","fn main()->Int{int.parse(\"-9223372036854775809\")}","decimal integer overflow"),
        ("bad-basic","fn main()->Int{utf8.len(bytes(0xff))}","invalid UTF-8 text"),
        ("bad-overlong","fn main()->Int{utf8.len(bytes(0xc0af))}","invalid UTF-8 text"),
        ("bad-surrogate","fn main()->Int{utf8.len(bytes(0xeda080))}","invalid UTF-8 text"),
        ("bad-truncated","fn main()->Int{utf8.len(bytes(0xf09f99))}","invalid UTF-8 text"),
        ("at-negative","fn main()->Int{utf8.at(\"中文\",-1)}","UTF-8 scalar index out of bounds"),
        ("at-end","fn main()->Int{utf8.at(\"中文\",2)}","UTF-8 scalar index out of bounds"),
        ("slice-reverse","fn main()->Bytes{utf8.slice(\"中文\",2,1)}","UTF-8 scalar slice out of bounds"),
        ("slice-end","fn main()->Bytes{utf8.slice(\"中文\",0,3)}","UTF-8 scalar slice out of bounds"),
        ("scalar-surrogate","fn main()->Bytes{utf8.from_codepoint(55296)}","invalid Unicode scalar value"),
        ("scalar-high","fn main()->Bytes{utf8.from_codepoint(1114112)}","invalid Unicode scalar value"),
        ("scalar-negative","fn main()->Bytes{utf8.from_codepoint(-1)}","invalid Unicode scalar value"),
        ("mixed","import refs.input(i:Int)->Ref;fn main()->Int{int.parse(\"2\")}","unresolved package imports"),
        ("signature","import int.parse(x:Int)->Int;fn main()->Int{int.parse(2)}","unresolved package imports"),
    ] {
        let (s,p)=compile(n,code);
        err(cli(&["run",s.to_str().unwrap()]),error);
        err(cli(&["run",p.to_str().unwrap()]),error);
    }
    let guard=include_str!("../../../examples/collections/guards.bina");
    let (s,p)=compile("guards",guard);
    ok(cli(&["run",s.to_str().unwrap()]),"true");
    ok(cli(&["run",p.to_str().unwrap()]),"true");
    for (n,code,error) in [
        ("guard-kind","fn main()->Bool{treeset.has_lower_bound(treemap.new(),1)}","local container handle type mismatch"),
        ("guard-forged","import int.valid(x:Int)->Bool;fn main()->Bool{int.valid(1)}","unresolved package imports"),
    ] {
        let (s,p)=compile(n,code);
        err(cli(&["run",s.to_str().unwrap()]),error);
        err(cli(&["run",p.to_str().unwrap()]),error);
    }
    assert!(check_source("fn main()->Bool{hashmap.has_lower_bound(hashmap.new(),0)}").is_err());
    // Actual prelude references preserve explicit wrong signatures and deny unknown host methods.
    assert!(check_source("fn main()->Int{utf8.read_file()}").is_err());
    assert!(check_source("fn main()->Int{int.parse(2)}").is_err());
}

#[test]
fn typed_bytes_containers_source_and_checked_package() {
    let t=Temp::new();
    let compile=|name:&str,code:&str| {
        let src=t.0.join(format!("{name}.bina"));
        let net=t.0.join(format!("{name}.bnet"));
        let pkg=t.0.join(format!("{name}.bpk"));
        fs::write(&src,code).unwrap();
        for args in [["store-file",src.to_str().unwrap(),net.to_str().unwrap()],
          ["package-compile-ir",net.to_str().unwrap(),pkg.to_str().unwrap()]] {
            let out=cli(&args);assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
        }
        (src,pkg)
    };
    let (s,p)=compile("words",include_str!("../../../examples/collections/bytes_containers.bina"));
    ok(cli(&["run",s.to_str().unwrap()]),"true");
    ok(cli(&["run",p.to_str().unwrap()]),"true");
    let pkg=fs::read(&p).unwrap();
    for _ in 0..2 {assert_eq!(binary_grammar_exp::collections::run_compiled(&pkg,false).unwrap(),Val::Bool(true));}
    let exe=t.0.join("not-native-bytes-container");
    assert!(!cli(&["build",s.to_str().unwrap(),exe.to_str().unwrap()]).status.success()&&!exe.exists());
    for (n,code,expected) in [
        ("empty-pop","fn main()->Bytes{vec_bytes.pop(vec_bytes.new())}","pop from empty Bytes vector"),
        ("missing-key","fn main()->Int{hashmap_bytes_int.get(hashmap_bytes_int.new(),\"x\")}","map key not found"),
        ("index","fn main()->Bytes{vec_bytes.get(vec_bytes.new(),-1)}","Bytes vector index out of bounds"),
        ("wrong-kind","fn main()->Int{vec.len(vec_bytes.new())}","local container handle type mismatch"),
        ("mixed","import io.read(n:Int)->Bytes;fn main()->Int{vec_bytes.len(vec_bytes.new())}","unresolved package imports"),
        ("wrong-signature","import vec_bytes.push(v:Ref,x:Int)->Bool;fn main()->Bool{vec_bytes.push(vec_bytes.new(),1)}","unresolved package imports"),
        ("ref-escape","fn main()->Ref{hashmap_bytes_int.new()}","handles cannot escape"),
        ("retained","fn expand(b:Bytes,n:Int)->Bytes{if n==0{b}else{expand(byte_concat(b,b),n-1)}} fn main()->Bool{let v=vec_bytes.new();let b:Bytes=expand(\"a\",16);let n:Int=while i:Int=0;i<64{let ok:Bool=vec_bytes.push(v,b);i+1};hashmap_bytes_int.set(hashmap_bytes_int.new(),\"b\",n)}","local retained Bytes limit exceeded"),
    ]{
        let (s,p)=compile(n,code);
        err(cli(&["run",s.to_str().unwrap()]),expected);err(cli(&["run",p.to_str().unwrap()]),expected);
    }
    assert!(check_source("fn main()->Bool{vec_bytes.push(vec_bytes.new(),1)}").is_err());
}
