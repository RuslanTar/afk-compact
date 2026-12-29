//! A text's number against Perl's own answers: `perl_numify`, and the texts that look like a number
//! (`grok_iv`).

use super::*;

/// The text, `0 + $text` as Perl 5.34 prints it, and Scalar::Util's looks_like_number.
const PERLS: &[(&str, &str, bool)] = &[
    ("inf", "Inf", true),
    ("INF", "Inf", true),
    ("Inf", "Inf", true),
    ("iNfInItY", "Inf", true),
    ("infinity", "Inf", true),
    ("+inf", "Inf", true),
    ("-inf", "-Inf", true),
    ("-Infinity", "-Inf", true),
    (" inf", "Inf", true),
    (" \t-inf", "-Inf", true),
    ("inf ", "Inf", true),
    ("inf\n", "Inf", true),
    ("infi", "Inf", false),
    ("infinit", "Inf", false),
    ("infinityx", "Inf", false),
    ("infx", "Inf", false),
    ("inf0", "Inf", false),
    ("inf 0", "Inf", false),
    ("inf1", "Inf", false),
    ("in", "0", false),
    ("i", "0", false),
    ("xinf", "0", false),
    ("sinf", "0", false),
    ("qinf", "0", false),
    ("#inf", "0", false),
    (".inf", "0", false),
    ("nan", "NaN", true),
    ("NaN", "NaN", true),
    ("NAN", "NaN", true),
    ("+nan", "NaN", true),
    ("-nan", "NaN", true),
    (" nan ", "NaN", true),
    ("nanx", "NaN", false),
    ("nan0", "NaN", false),
    ("nan 1", "NaN", false),
    ("nan%", "NaN", false),
    ("na", "0", false),
    ("n", "0", false),
    ("xnan", "0", false),
    ("nanq", "NaN", true),
    ("nans", "NaN", true),
    ("NaNQ", "NaN", true),
    ("NaNS", "NaN", true),
    ("qnan", "NaN", true),
    ("snan", "NaN", true),
    ("qNaN", "NaN", true),
    ("sNaN", "NaN", true),
    ("-qNaN", "NaN", true),
    ("+sNaN", "NaN", true),
    ("qnanq", "NaN", true),
    ("snans", "NaN", true),
    ("qqnan", "0", false),
    ("nanqs", "NaN", false),
    ("q", "0", false),
    ("s", "0", false),
    ("nan(1)", "NaN", true),
    ("nan(123)", "NaN", true),
    ("nan(0x7f)", "NaN", true),
    ("NaN(0X7F)", "NaN", true),
    ("nan(0b11)", "NaN", true),
    ("nan(1)x", "NaN", true),
    ("nan(1) ", "NaN", true),
    ("nanq(1)", "NaN", true),
    ("qnan(7)", "NaN", true),
    ("nan()", "NaN", false),
    ("nan())", "NaN", false),
    ("nan(", "NaN", false),
    ("nan(1", "NaN", false),
    ("nan(abc)", "NaN", false),
    ("nan(\"a\")", "NaN", false),
    ("nan(-1)", "NaN", false),
    ("nan(1x)", "NaN", false),
    ("nan( 1)", "NaN", false),
    ("nan(1.5)", "NaN", false),
    ("nan(1e5)", "NaN", false),
    ("nan(s)", "NaN", false),
    ("qnan(1.5)", "0", false),
    ("snan(1e5)", "0", false),
    ("qnan(1e)", "NaN", false),
    ("qnan(-)", "0", false),
    ("qnan(+)", "0", false),
    ("qnan( )", "0", false),
    ("qnan(.5)", "0", false),
    ("qnan(abc)", "NaN", false),
    ("qnan(-1)", "NaN", false),
    ("qnan(inf)", "0", false),
    ("qnan(1nan)", "0", false),
    ("qnan(#)", "NaN", false),
    ("qnan(#ab)", "0", false),
    ("qnan(0xffffffffffffffff)", "NaN", true),
    ("qnan(0xfffffffffffffffff)", "0", false),
    ("qnan(18446744073709551616)", "NaN", true),
    ("1.#INF", "Inf", true),
    ("1.#inf", "Inf", true),
    ("1#INF", "Inf", true),
    ("-1.#INF", "-Inf", true),
    ("+1.#INF", "Inf", true),
    (" 1.#INF", "Inf", true),
    ("1.#INF ", "Inf", true),
    ("1.#INF00", "Inf", true),
    ("1.#INF1", "Inf", false),
    ("1.#INFx", "Inf", false),
    ("1.#INFINITY", "Inf", true),
    ("1.#INFI", "Inf", false),
    ("1.#INFINITY0", "Inf", false),
    ("1.#IN", "1", false),
    ("1.#IND", "NaN", true),
    ("1.#ind", "NaN", true),
    ("1#IND", "NaN", true),
    ("-1.#IND", "NaN", true),
    ("1.#IND00", "NaN", true),
    ("1.#IND0x", "NaN", false),
    ("1.#IND ", "NaN", false),
    ("1.#INDx", "NaN", false),
    ("1.#QNAN", "NaN", true),
    ("1.#qnan", "NaN", true),
    ("1#QNAN", "NaN", true),
    ("-1.#QNAN", "NaN", true),
    ("+1.#QNAN", "NaN", true),
    ("1.#SNAN", "NaN", true),
    ("1.#NAN", "NaN", true),
    ("1.#NANQ", "NaN", true),
    ("1.#QNAN0", "NaN", false),
    ("1.#QNANx", "NaN", false),
    ("1.#NAN(7)", "NaN", true),
    ("1.#NAN(x)", "NaN", false),
    ("1.#NAN(1.5)", "1", false),
    ("1.#NAN()", "NaN", false),
    ("1.#", "1", false),
    ("1.#Q", "1", false),
    ("1.#X", "1", false),
    ("1.##INF", "1", false),
    ("1..#INF", "1", false),
    ("1.0#INF", "1", false),
    ("01.#INF", "1", false),
    ("2.#INF", "2", false),
    ("11.#INF", "11", false),
    ("1. #INF", "1", false),
    ("1.#-INF", "1", false),
    ("1.5#INF", "1.5", false),
    ("--5", "5", false),
    ("-+5", "-5", false),
    ("+-5", "-5", false),
    ("++5", "5", false),
    ("+ 5", "5", false),
    ("- 5", "-5", false),
    ("- -5", "5", false),
    ("---5", "0", false),
    ("++-5", "0", false),
    ("- .5e1x", "-5", false),
    ("--inf", "Inf", false),
    ("+-inf", "-Inf", false),
    ("++inf", "Inf", false),
    ("-+infinity", "-Inf", false),
    ("- inf", "-Inf", false),
    ("+ nan", "NaN", false),
    ("--nan", "NaN", false),
    ("--qnan", "0", false),
    ("++qnan", "0", false),
    ("++qnanx", "NaN", false),
    ("- qnan", "0", false),
    ("++1.#INF", "Inf", false),
    ("+-1.#INF", "-Inf", false),
    ("--1.#INF", "1", false),
    ("-+1.#INF", "-1", false),
    ("- 1.#INF", "-1", false),
    ("++1.#IND", "NaN", false),
    ("--1.#IND", "1", false),
    ("++1.#QNAN", "1", false),
    ("++1.#QNAN0", "NaN", false),
    ("++1.#INFI", "1", false),
    ("+-nan(1.5)", "NaN", false),
    ("--x", "0", false),
    ("-", "0", false),
    ("+", "0", false),
    ("--", "0", false),
    ("1.#QNAN(1.5\0)", "NaN", false),
    ("1.#QNAN(7\0)", "NaN", false),
    ("qnan(1.5\0", "NaN", false),
    ("nan\0x", "NaN", true),
    ("inf\0x", "Inf", true),
    ("1.#IND\0x", "NaN", true),
    ("1.#INF 0\0", "Inf", false),
    ("++1.#QNAN\0x", "1", false),
    ("1.#\0INF", "1", false),
    ("qnan\0", "NaN", true),
    ("qnan(0x1_234567890abcdef0)", "0", false),
    ("qnan(0x1_2)", "NaN", true),
    ("qnan(0x1__234567890abcdef0)", "NaN", false),
    ("qnan(0x_1)", "NaN", false),
    ("qnan(0x1_)", "NaN", false),
    ("qnan(0b1_1)", "NaN", true),
    ("qnan(0x0_0000000000000001)", "NaN", true),
    ("5\0", "5", false),
    ("1.5\0x", "1.5", false),
];

fn ours(t: &[u8]) -> (String, bool) {
    let n = crate::jsonc::nv_add_zero(perl_numify(t));
    (crate::jsonc::fmt_num(n), grok_iv(t).is_some())
}

#[test]
fn special_numbers_are_perls() {
    let bad: Vec<String> = PERLS
        .iter()
        .map(|(t, v, looks)| (t, (v.to_string(), *looks), ours(t.as_bytes())))
        .filter(|(_, perl, own)| perl != own)
        .map(|(t, perl, own)| format!("{t:?}: Perl {perl:?}, here {own:?}"))
        .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every mix of a few signs, marks and words, against the perl of this machine.
#[test]
fn mixed_forms_are_this_perls() {
    let signs = [
        "", "+", "-", " ", "++", "--", "+-", "-+", " -", "- ", "+ ", "- -", "\t+",
    ];
    let marks = [
        "", "1", "1.", "1#", "1.#", "1.0#", "1..#", "1.##", "#", "1.# ",
    ];
    let words = "inf INF in infi infinity Infinityx infx inf0 ind IND ind0 indx nan NaN na nanq \
                 NANS qnan sNaN QNANq qqnan xnan nanx nan1 nan( nan() nan(1) nan(0x1f) nan(0b2) \
                 nan(abc) nan(1.5) nan(1e5) nan(1e) nan(s) nan(sss) nan(-) nan(+) nan(1x nan(1)x \
                 nan% nan(0x1_0) qnan(0x1_234567890abcdef0) qnan(0x1__0) qnan( qnan(.) qnan(#ab) 1 5 .5 1e2x";
    let mut all = Vec::new();
    for sign in signs {
        for mark in marks {
            for word in words.split_whitespace().chain([""]) {
                all.extend(["", " ", "\n", " 0"].map(|end| format!("{sign}{mark}{word}{end}")));
            }
        }
    }
    // a sign with nothing but white space behind it looks like a number to Perl alone
    all.retain(|t| !matches!(t.trim(), "-" | "+"));
    let script = "no warnings; use Scalar::Util 'looks_like_number'; local $/ = \"\\0\"; \
                  while (my $l = <STDIN>) { chomp $l; my $n = $l; \
                  print 0 + $n, '|', (looks_like_number($l) ? 1 : 0), \"\\n\" }";
    let feed: String = all.iter().map(|t| format!("{t}\0")).collect();
    let Some(out) = crate::rx::perl_run(script, &[], feed.into_bytes()) else {
        return;
    };
    let out = String::from_utf8(out).unwrap();
    let perls: Vec<&str> = out.lines().collect();
    assert_eq!(perls.len(), all.len());
    let bad: Vec<String> = all
        .iter()
        .zip(perls)
        .map(|(t, perl)| {
            let (v, looks) = ours(t.as_bytes());
            (t, perl, format!("{v}|{}", u8::from(looks)))
        })
        .filter(|(_, perl, own)| perl != own)
        .map(|(t, perl, own)| format!("{t:?}: Perl {perl}, here {own}"))
        .collect();
    let first = bad[..bad.len().min(40)].join("\n");
    assert!(bad.is_empty(), "{} of {}\n{first}", bad.len(), all.len());
}
