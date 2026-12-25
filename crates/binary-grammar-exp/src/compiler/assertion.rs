// Shared verbatim with the transitional Rust AOT backend. The caller
// evaluates both typed arguments in order; this helper never grants IO.
pub fn bina_check_assert(condition: bool, message: &[u8]) -> Result<bool, String> {
    const MAX_MESSAGE_BYTES: usize = 256;
    if message.is_empty() || message.len() > MAX_MESSAGE_BYTES {
        return Err("invalid assertion message: expected 1..=256 UTF-8 bytes".into());
    }
    let text = std::str::from_utf8(message)
        .map_err(|_| "invalid assertion message: expected valid UTF-8")?;
    if text.chars().any(|c| {
        c.is_control()
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' |
                '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        return Err("invalid assertion message: control or direction characters".into());
    }
    if condition {
        Ok(true)
    } else {
        Err(format!("USER_ASSERT: {text}"))
    }
}
