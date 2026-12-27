use binary_grammar_exp::compiler::{check_source, source_to_graph, Val};

fn sequential_bindings(count: usize) -> String {
    let mut source = String::from("fn main()->Int{let v0:Int=1;");
    for i in 1..count {
        source.push_str(&format!("let v{i}:Int=v{}+1;", i - 1));
    }
    source.push_str(&format!("v{}}}", count - 1));
    source
}

#[test]
fn sequential_lexical_graph_compiles_and_runs_with_one_mib_stack() {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let source = sequential_bindings(64);
            assert_eq!(check_source(&source).unwrap().run().unwrap(), Val::Int(64));
            assert_eq!(
                check_source("fn main()->Int{let v:Int=1;let v:Int=v+1;v}")
                    .unwrap().run().unwrap(),
                Val::Int(2)
            );
            assert!(check_source("fn main()->Int{let a:Int=b;let b:Int=1;a}").is_err());
            assert!(check_source("fn main()->Int{let a:Int=true;a}").is_err());
            assert!(source_to_graph(&sequential_bindings(101)).is_err());
        })
        .unwrap()
        .join()
        .unwrap();
}
