//! Part of plugin/helper/lib/nonce.pm: `valid`. `draw` is not in slice A.

/// `valid`: 8 lowercase hex digits. Perl's `$` also takes one newline after them.
pub fn valid(nonce: &[u8]) -> bool {
    let nonce = nonce.strip_suffix(b"\n").unwrap_or(nonce);
    nonce.len() == 8 && nonce.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
