//! jsonc's character mode against jsonc.pm (R0b step 2). No vector file pins `jsonc::encode`
//! (tests/vectors/README.md, "Not pinned"): every json_roundtrip input, and the edges below,
//! go through `store __test jsonc_encode` and through Perl's jsonc::decode, jsonc::encode and
//! jsonc::encode_bytes, which prints the line the binary should print; the lines must match
//! byte for byte (the result's UTF-8 flag and Perl's internal buffer, the encode_bytes line,
//! or the decoder's message). Each input is decoded twice: as the byte string it is, and as a
//! character string (after `utf8::decode` and `utf8::upgrade`, as frontmatter.pm passes text).
//!
//! The twin encodes one NV before the first input: perl prints the first NV of a process in
//! [2**53, 2**62) as a number and every later one as a string, and the native copies the later
//! state (jsonc.rs `nv_output`).
//!
//! The ruled lines differ from jsonc.pm on purpose, by port fix PF-13 (T11-Q3 option (A),
//! tests/contract/cli.json port_fixes): in a byte text, raw UTF-8 beside an escape at U+0080 or
//! above reads as UTF-8, where jsonc.pm reads it as Latin-1. `RULED` has inputs beside a lone
//! surrogate escape and beside valid ones, each with a twin input that spells that UTF-8 as
//! escapes, which jsonc.pm reads the ruled way: the ruled line's byte-string answer must equal
//! the twin's (both sides), its character-string answer jsonc.pm's for the line itself, and
//! the line itself must differ from jsonc.pm's, so the fix is seen to take effect. The
//! json_roundtrip lines tagged `port_fix` (their `out` is the native answer, which
//! tools/vectors-check compares) are held the same way, without a twin: the character-string
//! answer jsonc.pm's, the byte-string answer not.
//!
//! STORE_GUARD_BIN runs it against another build of the same source (as tests/guard.rs).
#![cfg(unix)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin() -> String {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let over = std::env::var("STORE_GUARD_BIN").ok();
    over.unwrap_or_else(|| env!("CARGO_BIN_EXE_store").to_string())
}

/// The repo folder above native/, read at run time: cargo test sets CARGO_MANIFEST_DIR when it
/// runs this binary (tools/native-linux sets it in its container), so a binary reused from
/// another checkout that shares the target folder still reads this checkout's files.
fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// Perl's twin of the builtin: one `{"id", "in": {"input": <byte value>}}` line in, the
/// answer line `__test jsonc_encode` must print out (jsonc.rs's module doc, `jsonc_encode`).
/// Base64 through `unpack 'u'` (as MIME::Base64::Perl), so perl-base alone runs it (a slim
/// Debian image has no MIME::Base64).
const PERL_TWIN: &str = r#"
use strict; use warnings;
require jsonc;
sub b64d {
    my $s = shift;
    $s =~ tr|A-Za-z0-9+=/||cd; $s =~ s/=+$//; $s =~ tr|A-Za-z0-9+/| -_|;
    my $uu = '';
    my $i = 0;
    for (; $i <= length($s) - 60; $i += 60) { $uu .= 'M' . substr($s, $i, 60) }
    $s = substr($s, $i);
    $uu .= chr(32 + length($s) * 3 / 4) . $s if $s ne '';
    return unpack('u', $uu) // '';
}
my $root = shift;
binmode STDIN; binmode STDOUT;
jsonc::encode(0.5);    # past the first NV of the process (the module doc)
sub answer {
    my ($text) = @_;
    my $v;
    if (eval { $v = jsonc::decode($text); 1 }) {
        my $e = jsonc::encode($v);
        my $flag = utf8::is_utf8($e) ? 1 : 0;
        utf8::encode($e) if $flag;
        return jsonc::obj(utf8 => jsonc::bool($flag), hex => unpack('H*', $e),
            line => unpack('H*', jsonc::encode_bytes($v)));
    }
    (my $m = $@) =~ s/\n\z//;
    return jsonc::obj(error => $m);
}
while (my $line = <STDIN>) {
    next unless $line =~ /\S/;
    my $l = jsonc::decode($line);
    my $in = $l->{in}{input};
    my $raw;
    if (!ref $in) { $raw = $in; utf8::encode($raw) if utf8::is_utf8($raw) }
    elsif (defined $in->{'$b64'}) { $raw = b64d($in->{'$b64'}) }
    else {
        open my $f, '<:raw', "$root/$in->{'$file'}" or die "$in->{'$file'}: $!";
        local $/; $raw = <$f>;
    }
    my $chars = $raw;
    utf8::decode($chars);
    utf8::upgrade($chars);
    my $out = jsonc::obj(bytes => answer($raw), chars => answer($chars));
    print jsonc::encode_bytes(jsonc::obj(id => $l->{id}, out => $out)), "\n";
}
"#;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64(data: &[u8]) -> String {
    let mut o = String::new();
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16
            | (*ch.get(1).unwrap_or(&0) as u32) << 8
            | *ch.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            o.push(if k <= ch.len() {
                B64[(n >> (18 - 6 * k)) as usize & 63] as char
            } else {
                '='
            });
        }
    }
    o
}

/// Inputs beyond the vectors: Perl's lax UTF-8 forms (T11-Q1) in a document and next to byte
/// strings, escapes that make byte or character strings, and one input per edge that a
/// planted fault in jsonc.rs got past the other checks with (repeated keys, key order, the
/// number bounds, the surrogate and flag bounds, %g's exponent cut, an overlong 7-byte form).
/// The ruled inputs (module text, PF-13): (id, input, twin). The twin spells the raw UTF-8 as
/// `\u00XX` escapes, which jsonc.pm reads as the fix reads the input (module doc).
const RULED: &[(&str, &[u8], &[u8])] = &[
    (
        "ruled-accent-lone-escape",
        b"[\"\xe9\",\"\xc3\xa9\\udcff\"]",
        b"[\"\xe9\",\"\\u00e9\\udcff\"]",
    ),
    (
        "ruled-escape-then-accent",
        b"[\"\xff\",\"\\u2603\\n\xc3\xa9x\"]",
        b"[\"\xff\",\"\\u2603\\n\\u00e9x\"]",
    ),
    (
        "ruled-accent-key-then-escape",
        b"{\"\xc3\xa9\\u20ac\":1,\"x\":\"\xff\"}",
        b"{\"\\u00e9\\u20ac\":1,\"x\":\"\xff\"}",
    ),
];

fn extra_lines() -> String {
    let mut inputs: Vec<(String, &[u8])> = Vec::new();
    for (id, raw, twin) in RULED {
        inputs.push((id.to_string(), raw));
        inputs.push((format!("{id}-twin"), twin));
    }
    let fixed: &[(&str, &[u8])] = &[
        ("above-unicode", b"[\"\xf4\x90\x80\x80\",\"a\"]"),
        ("perl-5byte", b"\"\xf8\x88\x80\x80\x80\""),
        ("perl-6byte", b"\"\xfd\xbf\xbf\xbf\xbf\xbf\""),
        ("perl-7byte", b"\"\xfe\x82\x80\x80\x80\x80\x80\""),
        (
            "perl-13byte",
            b"\"\xff\x80\x87\xbf\xbf\xbf\xbf\xbf\xbf\xbf\xbf\xbf\xbf\"",
        ),
        (
            "past-iv-max",
            b"\"\xff\x80\x88\x80\x80\x80\x80\x80\x80\x80\x80\x80\x80\"",
        ),
        (
            "surrogate-key",
            b"{\"\xed\xa0\x80\":1,\"\xc3\xa9\":2,\"z\":3}",
        ),
        ("escape-byte", b"\"\\u00e9\""),
        (
            "escape-byte-then-char",
            b"[\"\\u00e9\",\"\\u0414\",\"\\u00e9\\u0414\"]",
        ),
        ("escape-in-utf8-doc", "[\"\\u00e9\",\"\u{414}\"]".as_bytes()),
        ("latin1-and-ls", b"[\"\xe9\",\"\xe2\x80\xa8\"]"),
        ("ls-char", "[\"\u{2028}\",\"\u{e9}\"]".as_bytes()),
        ("ctl-char-doc", "[\"\u{e9}\\u0001\u{7f}\"]".as_bytes()),
        (
            "numbers",
            b"[1e16,9007199254740993,1e15,0.1,-0,1e400,123456789012345678901234567890]",
        ),
        ("err-char-offset", "[\"\u{414}\u{414}\",]".as_bytes()),
        ("empty", b""),
        ("ascii-doc", b"{\"a\":[\"b\",1.5,true]}"),
        ("dupkey-utf8-then-escape", b"{\"\xc3\xa9\":1,\"\\u00e9\":2}"),
        ("dupkey-escape-then-utf8", b"{\"\\u00e9\":1,\"\xc3\xa9\":2}"),
        (
            "dupkey-latin1-forms",
            b"{\"\xe9\":1,\"\\u00e9\":2,\"\xe9\xff\":3}",
        ),
        ("keysort-byte-doc", b"{\"\xe9\":1,\"\\u0414\":2}"),
        (
            "keysort-past-bmp",
            "{\"\u{10000}\":1,\"\u{ffff}\":2,\"\u{e9}\":3,\"z\":4}".as_bytes(),
        ),
        ("ascii-escape-e9", b"\"a\\u00e9\""),
        ("nv-p62", b"4611686018427387904.0"),
        ("nv-neg-p53", b"-9007199254740992.0"),
        (
            "nv-p53-twice",
            b"[9007199254740992.0,9007199254740992.0,-4611686018427387904.0]",
        ),
        ("lit-uv-edge", b"1.8446744073709551616e19"),
        ("lit-iv-edge", b"9.223372036854775808e18"),
        ("high-surrogate-dbff", b"\"\\udbff\\udfff\""),
        ("flag-at-ff", b"\"\\u00ff\""),
        // PF-13's bound from below: raw UTF-8 beside escapes under U+0080 only (here none,
        // and `\u003c`) keeps jsonc.pm's Latin-1 reading; a fault that applied the PF-13
        // reading beside any `\u` escape passed every other check
        ("pf13-below-none", b"[\"\xff\",\"\xc3\xa9A\"]"),
        ("pf13-below-ascii-escape", b"[\"\xff\",\"\xc3\xa9\\u003c\"]"),
        ("pf13-below-lt", b"[\"\xff\",\"\xc3\xa9<\"]"),
        (
            "g-exponent-cut",
            b"[1234567890123456.5,123456789012345.6,0.0001,0.00001]",
        ),
        ("overlong-fe", b"\"\xfe\x80\x84\x80\x80\x80\x80\""),
        ("surrogate-bytes-byte-doc", b"[\"\xe9\",\"\xed\xa0\x80\"]"),
        (
            "escaped-utf8-bytes",
            b"[\"\\u00c3\\u00a9\",\"\\u00ed\\u00a0\\u0080\"]",
        ),
        (
            "byte-doc-char-then-bytes",
            b"[\"\\u0414\xe9\xc3\xa9\",\"\xe9\"]",
        ),
        ("stray-continuation", b"[\"a\x80\",\"\xc3\xa9\"]"),
    ];
    inputs.extend(fixed.iter().map(|(id, raw)| (id.to_string(), *raw)));
    let mut s = String::new();
    for (id, raw) in &inputs {
        s.push_str(&format!(
            "{{\"id\":\"extra:{id}\",\"in\":{{\"input\":{{\"$b64\":\"{}\"}}}}}}\n",
            b64(raw)
        ));
    }
    s
}

fn run(mut c: Command, stdin: &[u8]) -> (bool, Vec<u8>, String) {
    let mut child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut w = child.stdin.take().expect("stdin");
    let data = stdin.to_vec();
    let feeder = std::thread::spawn(move || {
        let _ = w.write_all(&data);
    });
    let out = child.wait_with_output().expect("wait");
    feeder.join().expect("feeder");
    (
        out.status.success(),
        out.stdout,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn character_mode_matches_jsonc_pm() {
    let root = repo();
    let mut lines = std::fs::read(root.join("tests/vectors/json_roundtrip.jsonl")).unwrap();
    lines.extend_from_slice(extra_lines().as_bytes());
    let n = lines
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .count();
    assert!(n > 850, "{n} lines");

    let mut native = Command::new(bin());
    native
        .args(["__test", "jsonc_encode", "--root"])
        .arg(&root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("STORE_TEST_MODE", "1");
    let (ok, got, err) = run(native, &lines);
    assert!(ok, "store __test jsonc_encode failed: {err}");

    let mut perl = Command::new("perl");
    perl.arg("-I")
        .arg(root.join("plugin/helper/lib"))
        .args(["-e", PERL_TWIN])
        .arg(&root);
    let (ok, want, err) = run(perl, &lines);
    assert!(ok, "perl twin failed: {err}");

    let got: Vec<&[u8]> = got
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .collect();
    let want: Vec<&[u8]> = want
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(want.len(), n);
    assert_eq!(got.len(), n);
    // the ruled lines: checked against their twins, then left out of the line-for-line compare
    let find = |lines: &[&[u8]], id: &str| -> Vec<u8> {
        let key = format!("{{\"id\":\"extra:{id}\",");
        lines
            .iter()
            .find(|l| l.starts_with(key.as_bytes()))
            .unwrap_or_else(|| panic!("no line {id}"))
            .to_vec()
    };
    let parts = |l: &[u8]| -> (String, String) {
        let t = String::from_utf8_lossy(l).into_owned();
        let (bk, ck) = ("\"out\":{\"bytes\":", ",\"chars\":");
        let b = t.find(bk).expect("bytes part") + bk.len();
        let c = t.find(ck).expect("chars part");
        (t[b..c].to_string(), t[c + ck.len()..].to_string())
    };
    for (id, _, _) in RULED {
        let (g, w) = (find(&got, id), find(&want, id));
        let twin = format!("{id}-twin");
        let (gt, wt) = (find(&got, &twin), find(&want, &twin));
        assert_eq!(gt, wt, "{twin}");
        assert_ne!(g, w, "{id}: the ruling made no difference");
        assert_eq!(
            parts(&g).0,
            parts(&wt).0,
            "{id}: byte string against the twin"
        );
        assert_eq!(
            parts(&g).1,
            parts(&w).1,
            "{id}: character string against jsonc.pm"
        );
    }
    // the json_roundtrip lines a port fix tags: jsonc.pm's character string, not its bytes
    let tagged: Vec<String> = lines
        .split(|&b| b == b'\n')
        .filter(|l| l.windows(12).any(|w| w == b"\"port_fix\":\""))
        .map(|l| {
            let t = String::from_utf8_lossy(l);
            let a = t.find("{\"id\":\"").expect("id") + 7;
            let z = a + t[a..].find('"').expect("id end");
            format!("{{\"id\":\"{}\",", &t[a..z])
        })
        .collect();
    assert!(tagged.len() >= 2, "{tagged:?}");
    for key in &tagged {
        let pick = |ls: &[&[u8]]| {
            ls.iter()
                .find(|l| l.starts_with(key.as_bytes()))
                .unwrap_or_else(|| panic!("no line {key}"))
                .to_vec()
        };
        let (g, w) = (pick(&got), pick(&want));
        assert_ne!(
            parts(&g).0,
            parts(&w).0,
            "{key}: the port fix made no difference"
        );
        assert_eq!(
            parts(&g).1,
            parts(&w).1,
            "{key}: character string against jsonc.pm"
        );
    }
    let ruled = |l: &[u8]| {
        RULED
            .iter()
            .any(|(id, _, _)| l.starts_with(format!("{{\"id\":\"extra:{id}\",").as_bytes()))
            || tagged.iter().any(|k| l.starts_with(k.as_bytes()))
    };
    let differ: Vec<String> = got
        .iter()
        .zip(&want)
        .filter(|(g, w)| g != w && !ruled(g))
        .take(5)
        .map(|(g, w)| {
            format!(
                "native {}\n  perl {}",
                String::from_utf8_lossy(g),
                String::from_utf8_lossy(w)
            )
        })
        .collect();
    assert!(differ.is_empty(), "differ:\n{}", differ.join("\n"));
    // the byte strings that make character mode differ from encode_bytes are in the run
    let flags_off = want
        .iter()
        .filter(|l| l.windows(13).any(|w| w == b"\"utf8\":false,"))
        .count();
    let flags_on = want
        .iter()
        .filter(|l| l.windows(12).any(|w| w == b"\"utf8\":true,"))
        .count();
    assert!(
        flags_on > 0 && flags_off > 0,
        "{flags_on} on, {flags_off} off"
    );
}
