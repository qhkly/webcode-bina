use binary_grammar_exp::{
    compiler::{self, Val},
    graph_io::run_graph,
};
use binary_storage::Store;

const IMPORTS: &str = "import graph.read()->Bytes; import graph.apply(p:Bytes)->Bytes;";
fn checked(body: &str) -> Result<compiler::Program, String> {
    let source = format!("{IMPORTS} fn main()->Int{{{body}}}");
    compiler::load_compiled_package(&compiler::compile_package(&compiler::check_source(
        &source,
    )?)?)
}

#[test]
fn scoped_language_graph_commit_and_rollback() -> Result<(), String> {
    let mut store = Store::in_memory();
    let mut b = store.builder();
    let a = b.create_node();
    let b1 = b.create_node();
    let c = b.create_node();
    b.connect(a, b1);
    store.commit(&b.build()).map_err(|e| e.to_string())?;
    let rev = store.commits();
    let scope = [(a, b1), (a, c)];
    let before = store.export_checkpoint().map_err(|e| e.to_string())?;
    let read = checked("byte_at(graph.read(),0)")?;
    assert!(read.run().is_err());
    let (value, commit) = run_graph(&read, &mut store, rev, &scope, 2, 1)?;
    assert_eq!(value, Val::Int(1));
    assert!(commit.is_none());
    for (body, ops, calls) in [
        ("byte_len(graph.apply(bytes(0x0102)))", 2, 2),
        ("byte_len(graph.apply(bytes(0x02000101)))", 1, 2),
        ("let p:Bytes=graph.apply(bytes(0x0200));byte_at(p,9)", 2, 2),
        (
            "let p:Bytes=graph.apply(bytes(0x0200));byte_len(graph.read())",
            2,
            1,
        ),
        (
            "let p:Bytes=graph.apply(bytes(0x0200));byte_len(graph.apply(bytes(0x0101)))",
            2,
            2,
        ),
    ] {
        assert!(
            run_graph(&checked(body)?, &mut store, rev, &scope, ops, calls).is_err(),
            "{body}"
        );
        assert_eq!(
            store.export_checkpoint().map_err(|e| e.to_string())?,
            before
        );
    }
    let p = checked("let p:Bytes=graph.apply(bytes(0x02000101));byte_at(graph.read(),1)")?;
    assert!(run_graph(&p, &mut store, rev - 1, &scope, 2, 2).is_err());
    let (value, commit) = run_graph(&p, &mut store, rev, &scope, 2, 2)?;
    assert_eq!(value, Val::Int(1));
    assert!(commit.is_some());
    assert!(!store.graph().exists(a, b1));
    assert!(store.graph().exists(a, c));
    assert_eq!(store.commits(), rev + 1);
    Ok(())
}

#[test]
fn mixed_stream_and_graph_authority() -> Result<(), String> {
    use binary_grammar_exp::{graph_io::run_graph_with_streams, host_io::StreamEffects};
    use std::io::Cursor;
    let mut store = Store::in_memory();
    let mut b = store.builder();
    let a = b.create_node();
    let b1 = b.create_node();
    store.commit(&b.build()).map_err(|e| e.to_string())?;
    let rev = store.commits();
    let scope = [(a, b1)];
    let before = store.export_checkpoint().map_err(|e| e.to_string())?;
    let compile = |body: &str| -> Result<compiler::Program, String> {
        let src = format!("{IMPORTS} import io.read(n:Int)->Bytes; import io.write(b:Bytes)->Int; fn main()->Int{{{body}}}");
        compiler::load_compiled_package(&compiler::compile_package(&compiler::check_source(&src)?)?)
    };
    let program = compile("let p:Bytes=graph.apply(io.read(2));io.write(graph.read())")?;
    assert!(run_graph(&program, &mut store, rev, &scope, 1, 4).is_err());
    for (bytes, calls, has_writer) in [(8, 4, false), (2, 4, true), (8, 3, true)] {
        let mut input = Cursor::new(vec![1, 0]);
        let mut output = Vec::new();
        let writer = if has_writer {
            Some(&mut output as &mut dyn std::io::Write)
        } else {
            None
        };
        let mut streams = StreamEffects::new(Some(&mut input), writer, bytes, 8);
        assert!(run_graph_with_streams(
            &program,
            &mut store,
            rev,
            &scope,
            1,
            calls,
            Some(&mut streams)
        )
        .is_err());
        assert!(output.is_empty());
        if !has_writer {
            assert_eq!(input.position(), 0);
        }
        assert_eq!(
            store.export_checkpoint().map_err(|e| e.to_string())?,
            before
        );
    }
    let failed = compile("let p:Bytes=graph.apply(io.read(2));let n:Int=io.write(p);byte_at(p,9)")?;
    let mut input = Cursor::new(vec![1, 0]);
    let mut output = Vec::new();
    let mut streams = StreamEffects::new(Some(&mut input), Some(&mut output), 8, 8);
    assert!(
        run_graph_with_streams(&failed, &mut store, rev, &scope, 1, 4, Some(&mut streams)).is_err()
    );
    assert_eq!(output, vec![1]); // external writes cannot be rolled back
    assert_eq!(
        store.export_checkpoint().map_err(|e| e.to_string())?,
        before
    );
    let mut input = Cursor::new(vec![1, 0]);
    let mut output = Vec::new();
    let mut streams = StreamEffects::new(Some(&mut input), Some(&mut output), 8, 8);
    let (value, commit) =
        run_graph_with_streams(&program, &mut store, rev, &scope, 1, 4, Some(&mut streams))?;
    assert_eq!(value, Val::Int(1));
    assert!(commit.is_some() && store.graph().exists(a, b1));
    assert_eq!(output, vec![1]);
    Ok(())
}
