//! nonce: per-compaction nonces (plugin/helper/lib/nonce.pm), 8 lowercase hex digits.

use super::util;
use crate::plat::fs;

/// `valid`: 8 lowercase hex digits. Perl's `$` also takes one newline after them.
pub fn valid(nonce: &[u8]) -> bool {
    let nonce = nonce.strip_suffix(b"\n").unwrap_or(nonce);
    nonce.len() == 8 && nonce.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `draw`: a new nonce, drawn again while `<watch>/<sid>/dispatch/<nonce>.json` is there. Perl's
/// watch folder is rc::watch when none is given: pass `rc.watch()`. Err: the die text.
pub fn draw(sid: Option<&[u8]>, watch: Option<&[u8]>) -> Result<String, String> {
    for _ in 0..64 {
        let n = crate::sha::rand_hex(8);
        let taken = watch.zip(sid).is_some_and(|(w, s)| {
            let f = util::join(&[w, b"/", s, b"/dispatch/", n.as_bytes(), b".json"]);
            fs::path(&f).exists()
        });
        if !taken {
            return Ok(n);
        }
    }
    Err("nonce: no free draw".to_string())
}
