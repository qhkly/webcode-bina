# Bina-hosted UTF-8 scalar decoding

The `utf8.bina` module implements decoding in Bina itself using the
existing immutable Bytes type, byte_len, byte_at, integer arithmetic and
checked control flow. It does not call Rust's UTF-8 decoder.

- scalar(data, offset): Unicode scalar value, -1 for malformed or
  out-of-range input, -2 for exact end of input.
- width(data, offset): bytes consumed (1..4), -1 for malformed or
  out-of-range input, 0 for exact end of input.

Offsets are zero-based byte offsets, not character indices. The decoder
validates one character, not the entire buffer. It rejects overlong
encodings, surrogate values, values above U+10FFFF, bad continuation
bytes and truncated characters. It checks remaining length before
reading and rejects negative or oversized offsets before arithmetic.
No mutable string or new host intrinsic is required.

The actual Rust test oracle compares both exports with Rust's UTF-8
validation on every single byte and every two-byte combination,
selected scalar boundaries, malformed three-/four-byte sequences,
mixed text, and invalid offsets. Run both the checked Bina program and
its reloaded checked IR:

    cargo test --offline --locked -p binary-grammar-exp --test bootstrap_utf8

The next bootstrap gate is token assembly over Bytes using these
decoding rules and the earlier Bina character predicates. This is not
a complete lexer, a distinct String type, language-level I/O or a
self-hosted compiler.
