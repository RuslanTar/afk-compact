//! sha: sha256, HMAC, CRC and rand (step 3).
//!
//! Hand-written, not the `sha2` crate. The vectors decide it: a hand-written SHA-256 (FIPS
//! 180-4, the Perl fallback's algorithm) gives Perl's answer on all 22 lines of
//! tests/vectors/sha_vectors.jsonl, on the FIPS and RFC 4231 known answers below, and on the
//! same inputs through Perl's three SHA-256 routes and two HMAC routes (the unit test
//! `matches_perl`). The crate would add `sha2` and its `digest`, `block-buffer`,
//! `crypto-common`, `hybrid-array`/`generic-array`, `typenum` and `cpufeatures` to the no-network
//! gate's crate list and the lock, for no answer the vectors can tell apart. Speed is no reason
//! either: the release build hashes 64 MiB in 0.18 s of CPU on the arm64 Mac (`__test
//! sha_vectors` with a `fill` line, fill included), Digest::SHA's answer for the same bytes.
//!
//! What it ports (plugin/helper/lib):
//! - `hex256`: sha.pm `hex256`, skills/util.pm `sha256_hex`, watch/io.pm `sha256_hex`. The
//!   native helper has bytes only, so the Perl callers' UTF-8 encoding of a character string
//!   (DP-12) is the caller's: hash `s.as_bytes()`.
//! - `hex256_file`: sha.pm `hex256_file`. None unless the path is a plain file (after symbolic
//!   links, Perl's `-f`) that opens for reading (`-r`), so a folder, /dev/null, /dev/zero or a
//!   FIFO is None without a read. Differences from Perl: Perl's main route (Digest::SHA, core
//!   since 5.10) has no size limit and neither does this; the 8 MiB limit of Perl's last route
//!   (no Digest::SHA, no `sha256sum` or `shasum`) is not copied. A path of `-` is read as the
//!   file named `-`, where Perl's Digest::SHA `addfile` (and both commands) read stdin; today's
//!   callers pass absolute paths (skills/evidence_cmd.pm), so no caller sees it. A read error
//!   after the open gives None, not a hash of the bytes read so far; no test covers that (it
//!   needs fault injection).
//! - `hex256_read`: skills/util.pm `sha256_file` (`read_file`, then `sha256_hex`), which is not
//!   `hex256_file`: it has no `-f` check, so a folder (or a link to one) hashes as empty bytes
//!   (e3b0c442...) where `hex256_file` is None, and a FIFO blocks as in Perl. Its callers
//!   (skills restore, heal, export, publish, project_cmd) are the skills lane's to map onto it.
//! - `hmac_sha256_hex`: watch/bundle.pm `hmac_sha256_hex(key, msg)` (RFC 2104; a key over 64
//!   bytes is hashed first).
//! - `crc32`: watch/bundle.pm `crc32` (the zip CRC: reflected 0xEDB88320, from a 256-entry
//!   table).
//! - `os_random`: watch/export.pm `_random_bytes` (the report salt): the OS source or None (Perl
//!   dies `report: no random source`). Unix: /dev/urandom, as Perl reads it. Windows: the
//!   plugin's Windows Perl is Git for Windows' MSYS perl, whose runtime has /dev/urandom, and
//!   W-FS-7 makes the four /dev/urandom sites the OS random source there:
//!   `ProcessPrng` (bcryptprimitives.dll, windows-sys `Win32_Security_Cryptography`), the
//!   source Rust's std and the getrandom crate use on Windows 10 and later. It takes no handle
//!   and Microsoft documents it as always succeeding, so a draw is never short; returning None
//!   there would be a regression from Git Bash's Perl, not parity. Built only; its run waits on
//!   a Windows run.
//! - `rand_hex`: util.pm `rand_hex(n)`, n hex digits (nonce.pm's dispatch nonce); `rand_hex_bytes`:
//!   skills/util.pm `rand_hex(n)`, n bytes as 2n hex digits (ctx.pm's `anon-` id). Both take
//!   the OS source, and when it gives too few bytes, Perl's `rand()` fallback; here that is
//!   SipHash, keyed by std's per-process random keys, over a counter (`weak_random`), which
//!   needs no new import and is not weaker than Perl's `drand48`.
//!
//! `__test sha_vectors` (tests/vectors/README.md): `in` is `{"input": <byte value>}` or
//! `{"fill": {"len", "mul", "add"}}` (byte i = (i × mul + add) mod 256); `out` is
//! `{"hex": <SHA-256, lower-case hex>}`.

use crate::testkit::{Builtin, Ctx, Tv};
use std::io::Read;
use std::path::Path;

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// SHA-256 (FIPS 180-4), fed in pieces.
#[derive(Clone)]
pub struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    n: usize,
    len: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Sha256 {
        Sha256 {
            h: H0,
            buf: [0; 64],
            n: 0,
            len: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);
        if self.n > 0 {
            let take = (64 - self.n).min(data.len());
            self.buf[self.n..self.n + take].copy_from_slice(&data[..take]);
            self.n += take;
            data = &data[take..];
            if self.n < 64 {
                return;
            }
            let block = self.buf;
            compress(&mut self.h, &block);
            self.n = 0;
        }
        let (blocks, rest) = data.as_chunks::<64>();
        for b in blocks {
            compress(&mut self.h, b);
        }
        self.buf[..rest.len()].copy_from_slice(rest);
        self.n = rest.len();
    }

    pub fn finish(mut self) -> [u8; 32] {
        let bits = self.len.wrapping_mul(8);
        let mut pad = [0u8; 72];
        pad[0] = 0x80;
        // 0x80, then zeros up to 56 mod 64, then the length in bits, big-endian.
        let zeros = (119 - self.n) % 64;
        pad[1 + zeros..9 + zeros].copy_from_slice(&bits.to_be_bytes());
        self.update(&pad[..9 + zeros]);
        debug_assert_eq!(self.n, 0);
        let mut out = [0u8; 32];
        for (i, w) in self.h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }
}

fn compress(h: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for (x, c) in w.iter_mut().zip(block.as_chunks::<4>().0) {
        *x = u32::from_be_bytes(*c);
    }
    for t in 16..64 {
        let s0 = w[t - 15].rotate_right(7) ^ w[t - 15].rotate_right(18) ^ (w[t - 15] >> 3);
        let s1 = w[t - 2].rotate_right(17) ^ w[t - 2].rotate_right(19) ^ (w[t - 2] >> 10);
        w[t] = w[t - 16]
            .wrapping_add(s0)
            .wrapping_add(w[t - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
    for t in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ (!e & g);
        let t1 = hh
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(K[t])
            .wrapping_add(w[t]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        hh = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    for (x, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
        *x = x.wrapping_add(v);
    }
}

/// SHA-256 of bytes.
pub fn digest(data: &[u8]) -> [u8; 32] {
    let mut s = Sha256::new();
    s.update(data);
    s.finish()
}

/// Lower-case hex of bytes (Perl's `unpack('H*', ...)`).
pub fn hex(bytes: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(D[(b >> 4) as usize] as char);
        s.push(D[(b & 15) as usize] as char);
    }
    s
}

/// sha::hex256: SHA-256 of bytes, 64 lower-case hex digits.
pub fn hex256(data: &[u8]) -> String {
    hex(&digest(data))
}

/// sha::hex256_file: SHA-256 of a file's bytes, or None when the path is not a plain file
/// (symbolic links followed) or does not open or read.
pub fn hex256_file(path: &Path) -> Option<String> {
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut f = std::fs::File::open(path).ok()?;
    let mut s = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => s.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    Some(hex(&s.finish()))
}

/// skills::util::sha256_file: SHA-256 of what skills::util::read_file gives
/// (plat::fs::read_file_skills: a folder that opens is empty bytes), or None when the path does
/// not open.
pub fn hex256_read(path: &[u8]) -> Option<String> {
    crate::plat::fs::read_file_skills(path, None).map(|d| hex256(&d))
}

/// HMAC-SHA256 (RFC 2104).
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(&k.map(|b| b ^ 0x36));
    inner.update(msg);
    let inner = inner.finish();
    let mut outer = Sha256::new();
    outer.update(&k.map(|b| b ^ 0x5c));
    outer.update(&inner);
    outer.finish()
}

/// watch::bundle::hmac_sha256_hex(key, msg).
pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    hex(&hmac_sha256(key, msg))
}

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        t[n] = c;
        n += 1;
    }
    t
}

static CRC: [u32; 256] = crc_table();

/// watch::bundle::crc32: the zip CRC-32 of bytes.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = CRC[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// watch::export::_random_bytes: n bytes from the OS source, or None when it gives fewer (Perl
/// dies there). Unix: /dev/urandom. Windows: ProcessPrng, the OS random source (W-FS-7).
pub fn os_random(n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; n];
    if os_fill(&mut b) { Some(b) } else { None }
}

#[cfg(unix)]
fn os_fill(b: &mut [u8]) -> bool {
    match std::fs::File::open("/dev/urandom") {
        Ok(mut f) => f.read_exact(b).is_ok(),
        Err(_) => false,
    }
}

#[cfg(windows)]
fn os_fill(b: &mut [u8]) -> bool {
    use windows_sys::Win32::Security::Cryptography::ProcessPrng;
    // SAFETY: the pointer and length are b's own; ProcessPrng writes exactly that many bytes.
    unsafe { ProcessPrng(b.as_mut_ptr(), b.len()) != 0 }
}

/// The key source of the `rand()` fallback: std's per-process random keys, each RandomState
/// its own.
fn weak_key() -> impl std::hash::BuildHasher {
    std::collections::hash_map::RandomState::new()
}

/// One 8-byte block of the fallback: the keyed SipHash of a counter and a time.
fn weak_block(key: &impl std::hash::BuildHasher, i: u64, nanos: u128) -> [u8; 8] {
    use std::hash::Hasher;
    let mut h = key.build_hasher();
    h.write_u64(i);
    h.write_u128(nanos);
    h.finish().to_le_bytes()
}

/// n bytes for Perl's `rand()` fallback: `weak_block` over a counter and the clock.
fn weak_random(n: usize) -> Vec<u8> {
    let key = weak_key();
    let mut out = Vec::with_capacity(n + 8);
    let mut i: u64 = 0;
    while out.len() < n {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        out.extend_from_slice(&weak_block(&key, i, nanos));
        i += 1;
    }
    out.truncate(n);
    out
}

/// n random bytes: the OS source, else the `rand()` fallback (util.pm and skills/util.pm).
pub fn rand_bytes(n: usize) -> Vec<u8> {
    os_random(n).unwrap_or_else(|| weak_random(n))
}

/// util::rand_hex(n): n hex digits, from (n + 1) / 2 random bytes.
pub fn rand_hex(n: usize) -> String {
    let mut s = hex(&rand_bytes(n.div_ceil(2)));
    s.truncate(n);
    s
}

/// skills::util::rand_hex(n): n random bytes as 2n hex digits.
pub fn rand_hex_bytes(n: usize) -> String {
    hex(&rand_bytes(n))
}

/// This module's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[Builtin {
        name: "sha_vectors",
        run: sha_vectors,
    }]
}

/// The largest `fill` length a vector line may ask for (the file's largest is 70,000).
const FILL_MAX: u64 = 64 * 1024 * 1024;

fn sha_vectors(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let data = match (input.get("input"), input.get("fill")) {
        (Some(v), None) => ctx.bytes(v)?,
        (None, Some(f)) => {
            let num = |k: &str| -> Result<u64, String> {
                f.get(k)
                    .and_then(Tv::as_i64)
                    .and_then(|x| u64::try_from(x).ok())
                    .ok_or_else(|| format!("fill.{k}: not a whole number >= 0"))
            };
            let (len, mul, add) = (num("len")?, num("mul")?, num("add")?);
            if len > FILL_MAX {
                return Err(format!("fill.len {len} over {FILL_MAX}"));
            }
            let (mul, add) = (mul % 256, add % 256);
            (0..len)
                .map(|i| ((i % 256 * mul + add) % 256) as u8)
                .collect()
        }
        _ => return Err("in: one of \"input\" or \"fill\"".into()),
    };
    Ok(Tv::Obj(vec![("hex".into(), Tv::Str(hex256(&data)))]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn fips_known_answers() {
        assert_eq!(
            hex256(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            hex256(&vec![b'a'; 1_000_000]),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn pieces_give_the_whole_answer() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 + 3) as u8).collect();
        let whole = digest(&data);
        for step in [1, 3, 55, 56, 63, 64, 65, 127, 999] {
            let mut s = Sha256::new();
            for c in data.chunks(step) {
                s.update(c);
            }
            assert_eq!(s.finish(), whole, "step {step}");
        }
    }

    /// RFC 4231 test cases 1-7 (case 5 truncated to 128 bits).
    #[test]
    fn hmac_rfc4231() {
        let k131 = vec![0xaa; 131];
        let cases: [(&[u8], &[u8], &str); 7] = [
            (&[0x0b; 20], b"Hi There", "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"),
            (b"Jefe", b"what do ya want for nothing?", "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"),
            (&[0xaa; 20], &[0xdd; 50], "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"),
            (
                &unhex("0102030405060708090a0b0c0d0e0f10111213141516171819"),
                &[0xcd; 50],
                "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b",
            ),
            (&[0x0c; 20], b"Test With Truncation", "a3b6167473100ee06e0c796c2955552b"),
            (&k131, b"Test Using Larger Than Block-Size Key - Hash Key First", "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"),
            (
                &k131,
                b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm.",
                "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
            ),
        ];
        for (i, (k, m, want)) in cases.iter().enumerate() {
            let got = hmac_sha256_hex(k, m);
            assert_eq!(&got[..want.len()], *want, "case {}", i + 1);
        }
        // The block-size edge (RFC 4231's keys are 4 to 131 bytes, none 64 or 65): Digest::SHA's
        // hmac_sha256_hex("Block edge", "\x42" x n), the same from openssl.
        for (n, want) in [
            (
                63,
                "de50cfa516b33bd11f02fdde9950216c182d8781621707d4e6d6d15f1457c8d9",
            ),
            (
                64,
                "5b34de0d1e9912f55171efd559c7b020b53f531624c73ddb07b7340f1e647feb",
            ),
            (
                65,
                "950ba3838e79e097875f25c631ae5f7c34484c4d2a84d9174c45f2005f09508f",
            ),
        ] {
            assert_eq!(
                hmac_sha256_hex(&vec![0x42; n], b"Block edge"),
                want,
                "key {n}"
            );
        }
    }

    #[test]
    fn crc32_check_values() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
    }

    #[test]
    fn rand_shapes() {
        for n in [0, 1, 2, 7, 8, 16, 33] {
            let s = rand_hex(n);
            assert_eq!(s.len(), n);
            assert!(
                s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            );
            assert_eq!(rand_hex_bytes(n).len(), 2 * n);
            assert_eq!(weak_random(n).len(), n);
        }
        assert_ne!(rand_hex(32), rand_hex(32));
        assert_ne!(weak_random(16), weak_random(16));
        assert_eq!(os_random(32).map(|b| b.len()), Some(32));
    }

    /// Each draw uses all its bytes: of 64 random bytes, about 57 distinct values are expected
    /// and fewer than 24 is next to impossible; two draws agree at about 0.25 positions. A
    /// source that fills only some bytes fails both.
    #[test]
    fn rand_bytes_look_random() {
        fn check(what: &str, a: &[u8], b: &[u8]) {
            for d in [a, b] {
                let mut seen = [false; 256];
                d.iter().for_each(|&x| seen[x as usize] = true);
                let distinct = seen.iter().filter(|&&s| s).count();
                assert!(
                    distinct >= 24,
                    "{what}: {distinct} distinct of 64: {}",
                    hex(d)
                );
            }
            let differ = a.iter().zip(b).filter(|(x, y)| x != y).count();
            assert!(differ >= 56, "{what}: draws differ at {differ} of 64");
        }
        let (a, b) = (os_random(64).unwrap(), os_random(64).unwrap());
        check("os_random", &a, &b);
        check("weak_random", &weak_random(64), &weak_random(64));
        // Two keys disagree on the same counter and time (a fixed key would not).
        let (k1, k2) = (weak_key(), weak_key());
        for i in 0..4 {
            assert_ne!(weak_block(&k1, i, 7), weak_block(&k2, i, 7), "block {i}");
        }
    }

    #[test]
    fn hex256_read_answers() {
        let base = std::env::temp_dir().join(format!("store-sha-read-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let f = base.join("f");
        std::fs::write(&f, b"abc").unwrap();
        let p = |q: &Path| q.display().to_string().into_bytes();
        assert_eq!(hex256_read(&p(&f)), Some(hex256(b"abc")));
        assert_eq!(hex256_read(&p(&base.join("missing"))), None);
        #[cfg(unix)]
        {
            // A folder, and a link to one, hash as empty bytes (Perl's read_file gives '').
            let l = base.join("l");
            std::os::unix::fs::symlink(&base, &l).unwrap();
            assert_eq!(hex256_read(&p(&base)), Some(hex256(b"")));
            assert_eq!(hex256_read(&p(&l)), Some(hex256(b"")));
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn fill_over_the_limit_is_refused() {
        let ctx = Ctx {
            root: std::path::PathBuf::from("."),
        };
        let line = |len: u64| {
            Tv::parse(format!(r#"{{"fill":{{"len":{len},"mul":1,"add":0}}}}"#).as_bytes()).unwrap()
        };
        let err = sha_vectors(&ctx, &line(FILL_MAX + 1)).unwrap_err();
        assert!(err.contains("over"), "{err}");
        assert!(sha_vectors(&ctx, &line(3)).is_ok());
    }

    #[test]
    fn hex256_file_answers() {
        let base = std::env::temp_dir().join(format!("store-sha-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let f = base.join("f");
        let data: Vec<u8> = (0..200_000u32).map(|i| (i * 31 + 5) as u8).collect();
        std::fs::write(&f, &data).unwrap();
        assert_eq!(hex256_file(&f), Some(hex256(&data)));
        assert_eq!(hex256_file(&base), None);
        assert_eq!(hex256_file(&base.join("missing")), None);
        #[cfg(unix)]
        {
            let l = base.join("l");
            std::os::unix::fs::symlink(&f, &l).unwrap();
            assert_eq!(hex256_file(&l), Some(hex256(&data)));
            // Not plain files: None without a read (a read of /dev/zero would not end, of a
            // FIFO with no writer would block).
            for dev in ["/dev/null", "/dev/zero"] {
                assert_eq!(hex256_file(Path::new(dev)), None, "{dev}");
            }
            let fifo = base.join("fifo");
            let made = std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap();
            assert!(made.success(), "mkfifo");
            assert_eq!(hex256_file(&fifo), None, "fifo");
            // A file that does not open (Perl's -r): skipped when the open works anyway (root).
            use std::os::unix::fs::PermissionsExt;
            let locked = base.join("locked");
            std::fs::write(&locked, b"x").unwrap();
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
            if std::fs::File::open(&locked).is_err() {
                assert_eq!(hex256_file(&locked), None, "mode 000");
            }
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    fn fill(len: usize, mul: usize, add: usize) -> Vec<u8> {
        (0..len).map(|i| ((i * mul + add) % 256) as u8).collect()
    }

    /// The inputs `matches_perl` sends: around each padding edge, a key on each side of the
    /// block size, and bytes that are not UTF-8.
    fn perl_cases() -> Vec<(Vec<u8>, Vec<u8>)> {
        let mut c = Vec::new();
        for len in [0, 1, 55, 56, 57, 63, 64, 65, 119, 120, 128, 1000, 70_000] {
            c.push((fill(len % 97, 13, 1), fill(len, 31, len)));
        }
        for klen in [0, 1, 32, 63, 64, 65, 200] {
            c.push((fill(klen, 7, 3), b"message".to_vec()));
        }
        c.push((vec![0xff, 0x00, 0x80], vec![0x00, 0xff, 0x80, 0xc3]));
        c
    }

    #[cfg(unix)]
    fn run_with_stdin(mut c: std::process::Command, input: &[u8]) -> std::process::Output {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let input = input.to_vec();
        let feeder = std::thread::spawn(move || stdin.write_all(&input));
        let o = child.wait_with_output().unwrap();
        // A perl that dies at start-up closes its stdin early: the caller's status check then
        // shows perl's stderr, which an unwrap of the BrokenPipe here would hide.
        match feeder.join().unwrap() {
            Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => panic!("stdin: {e}"),
            _ => {}
        }
        o
    }

    /// perl the way the launcher finds it: the first on PATH, else /usr/bin/perl.
    #[cfg(unix)]
    fn find_perl() -> Option<std::path::PathBuf> {
        let path = crate::seams::env("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .map(|d| d.join("perl"))
            .chain([std::path::PathBuf::from("/usr/bin/perl")])
            .find(|p| p.is_file())
    }

    /// The same inputs through Perl, twice: as it loads, and with Digest::SHA refused (an @INC
    /// hook), so both of Perl's routes run where Digest::SHA is installed. Per input: sha.pm's
    /// hex256 and its embedded pure_hex256, skills/util.pm's sha256_hex and _sha256_pp,
    /// watch/bundle.pm's hmac_sha256_hex (the embedded fallback takes sha::pure_hex256) and
    /// crc32. No perl or no sha.pm fails rather than passing unchecked; a run without perl
    /// opts out with `cargo test -- --skip matches_perl`, which the test summary shows.
    #[cfg(unix)]
    #[test]
    fn matches_perl() {
        let lib = crate::testkit::repo_dir().join("plugin/helper/lib");
        let perl = find_perl().unwrap_or_else(|| {
            panic!("no perl on PATH or at /usr/bin/perl (opt out: -- --skip matches_perl)")
        });
        assert!(
            lib.join("sha.pm").is_file(),
            "no {} (opt out: -- --skip matches_perl)",
            lib.join("sha.pm").display()
        );
        let perl = perl.as_path();
        let block = "BEGIN { unshift @INC, sub { die \"refused\\n\" if $_[1] eq 'Digest/SHA.pm'; \
            return } }";
        let script = "use strict; require 'sha.pm'; require 'skills/util.pm'; \
            require 'watch/bundle.pm'; \
            print 'digest=', (eval { require Digest::SHA; 1 } ? 1 : 0), \"\\n\"; \
            while (my $a = <STDIN>) { chomp $a; \
            my ($k, $m) = map { pack('H*', $_) } split /,/, $a, -1; \
            print join(' ', sha::hex256($m), sha::pure_hex256($m), \
            skills::util::sha256_hex($m), skills::util::_sha256_pp($m), \
            watch::bundle::hmac_sha256_hex($k, $m, \\&sha::pure_hex256), \
            sprintf('%08x', watch::bundle::crc32($m))), \"\\n\" }";
        let cases = perl_cases();
        // On stdin, one `<key hex>,<msg hex>` line each (Linux caps one argument at 128 KiB).
        let input: String = cases
            .iter()
            .map(|(k, m)| format!("{},{}\n", hex(k), hex(m)))
            .collect();
        let mut digest_seen = Vec::new();
        for refuse in [false, true] {
            let mut c = std::process::Command::new(perl);
            c.arg("-I").arg(&lib);
            if refuse {
                c.arg("-e").arg(block);
            }
            c.arg("-e").arg(script);
            let o = run_with_stdin(c, input.as_bytes());
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            let text = String::from_utf8(o.stdout).unwrap();
            let mut lines = text.lines();
            let head = lines.next().unwrap();
            digest_seen.push(head.to_string());
            if refuse {
                assert_eq!(head, "digest=0");
            }
            let mut n = 0;
            for ((k, m), line) in cases.iter().zip(lines) {
                let h = hex256(m);
                let mac = hmac_sha256_hex(k, m);
                let crc = format!("{:08x}", crc32(m));
                let ours = [&h, &h, &h, &h, &mac, &crc].map(|s| s.as_str());
                let theirs: Vec<&str> = line.split(' ').collect();
                assert_eq!(theirs, ours, "{head}: key {} msg len {}", hex(k), m.len());
                n += 1;
            }
            assert_eq!(n, cases.len(), "{head}: perl gave {n} lines");
        }
        eprintln!("perl routes: {digest_seen:?}");
    }
}
