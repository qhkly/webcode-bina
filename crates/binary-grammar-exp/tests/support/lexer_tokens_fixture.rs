// Some frontend fixtures deliberately compile a single lexical scope.
pub fn unlinked_tokens() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| {
        let source = include_str!("../../../../examples/bootstrap/lexer_tokens.bina");
        let (_, body) = source.split_once("\n\n").expect("lexer imports and body");
        body.replace("chars.", "").replace("utf8.", "")
    })
}
