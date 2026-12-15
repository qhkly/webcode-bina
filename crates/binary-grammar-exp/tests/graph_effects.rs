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
