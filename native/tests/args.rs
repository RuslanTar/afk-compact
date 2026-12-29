//! Step 4's check (native/README.md "Each step's check"): both parsers of src/args.rs against the
//! helper's own, through the binary. Generated argv corpora go to `store __test args_parse` and
//! to Perl's args::parse and skills::cli::opts (perl -I plugin/helper/lib, the REF script
//! below), with POSIXLY_CORRECT unset and set; per subcommand of tests/contract/cli.json, argv
//! built from its flags goes to the native table (`{"sub"}`) and to Perl with cli.json's lists.
//! Both answers are made canonical by the same Perl code (every text as its bytes, keys sorted;
//! args.pm names one unknown flag in hash order, so only `usage: unknown flag --` is compared)
//! and must be equal line for line.
//!
//! The strict parse of PF-2 and PF-3 (`"strict": true`, src/args.rs `SubSpec::parse_args_strict`,
//! `SubSpec::getopt_strict`) runs on the same per-subcommand corpus (each verb of handoff-turn
//! and notice too) with newline and `--k=` words added: an argv with a word ending in a
//! newline must get PF-2's one text (tests/contract/cli.json port_fixes); elsewhere, where the
//! argv holds nothing those fixes name (a getopt option with the `-` or `+`
//! prefix, an args `--k=`, a positional an args subcommand leaves unread) its answer must be
//! Perl's, and where it differs it must be one of their refusals.
//!
//! The usage-error exit 64 of a subcommand goes through main.rs only once a slice sets that
//! subcommand's `run`; until then this file checks the parsers' usage texts (the 64 cases'
//! stderr lines) and the unit tests in src/args.rs check need, sid_arg and the sid forms.
#![cfg(unix)]

use std::io::Write;
use std::process::{Command, Stdio};

/// The repo folder above native/, read at run time: cargo test sets CARGO_MANIFEST_DIR when it
/// runs this binary (tools/native-linux sets it in its container), so a binary reused from
/// another checkout that shares the target folder still reads this checkout's files.
fn repo() -> String {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var("CARGO_MANIFEST_DIR");
    dir.unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()) + "/.."
}

/// The Perl side. `ref`: answer `{"id","in"}` lines with the helper's parsers, in the native
/// builtin's answer format. `canon`: rewrite answer lines canonically. `flags`: cli.json's
/// args and getopt flags as TSV (sub, parser, verb, name, takes, getopt_spec). `pf3`: cli.json's
/// PF-3 subcommands, one a line.
const REF: &str = r#"
use strict; use warnings;
use JSON::PP (); use MIME::Base64 (); use B ();
my $js = JSON::PP->new->utf8->canonical;
my $mode = shift @ARGV;
if ($mode eq 'flags') {
    local $/; open my $fh, '<', $ARGV[0] or die; my $c = $js->decode(<$fh>);
    for my $n (sort keys %{ $c->{subcommands} }) {
        my $s = $c->{subcommands}{$n};
        next unless $s->{parser} eq 'args' || $s->{parser} eq 'getopt';
        my $args = $s->{parser} eq 'args';
        my @verbs = ref $s->{verbs} eq 'HASH' && ($n eq 'project' || $args) ? sort keys %{ $s->{verbs} } : ('-');
        # an args verb with a parse of its own (own_parse: settings statusline): its word (empty
        # when it has none: rulings pages), and its flags (own_parse's list); the main parse has every other flag, and a listed flag
        # whose verbs name a main verb too
        my %own = map { ($_ => $s->{verbs}{$_}{own_parse}) }
            grep { $args && ref $s->{verbs}{$_} eq 'HASH' && ref $s->{verbs}{$_}{own_parse} eq 'HASH' } @verbs;
        my %owned = map { ($_ => 1) } map { @{ $_->{flags} || [] } } values %own;
        for my $v (@verbs) {
            print join("\t", $n, $s->{parser}, $v, '-', exists $own{$v} ? ($own{$v}{word} // '') : '-', '-'), "\n";
            for my $f (@{ $s->{flags} }) {
                next if $v ne '-' && !$args && !grep { $_ eq $v } @{ $f->{verbs} || [] };
                my @fv = @{ $f->{verbs} || [] };
                next if $args && exists $own{$v} && !grep { $_ eq $f->{name} } @{ $own{$v}{flags} || [] };
                next if $args && !exists $own{$v} && $owned{ $f->{name} } && !grep { !exists $own{$_} } @fv;
                print join("\t", $n, $s->{parser}, $v, $f->{name}, $f->{takes}, $f->{getopt_spec} // '-'), "\n";
            }
        }
    }
    exit 0;
}
if ($mode eq 'pf3') {
    local $/; open my $fh, '<', $ARGV[0] or die; my $c = $js->decode(<$fh>);
    my ($p) = grep { $_->{id} eq 'PF-3' } @{ $c->{port_fixes} };
    print "$_\n" for @{ $p->{subcommands} };
    exit 0;
}
sub b64 { return { '$b64' => MIME::Base64::encode_base64($_[0], '') } }
if ($mode eq 'canon') {
    my $walk; $walk = sub {
        my ($v) = @_;
        return [ map { $walk->($_) } @$v ] if ref $v eq 'ARRAY';
        if (ref $v eq 'HASH') {
            return b64(MIME::Base64::decode_base64($v->{'$b64'})) if exists $v->{'$b64'};
            return { map { $_ => $walk->($v->{$_}) } keys %$v };
        }
        return $v if ref $v || !defined $v;
        my $f = B::svref_2object(\$v)->FLAGS;
        return 0 + $v if ($f & (B::SVf_IOK | B::SVf_NOK)) && !($f & B::SVf_POK);
        utf8::encode($v);
        return b64($v);
    };
    while (my $l = <STDIN>) {
        next unless $l =~ /\S/;
        my $q = $js->decode($l);
        my $o = $walk->($q->{out} // { error => $q->{error} });
        if (ref $o eq 'HASH' && $o->{usage}) {
            my $u = MIME::Base64::decode_base64($o->{usage}{'$b64'});
            $o->{usage} = b64('usage: unknown flag --*') if $u =~ /\Ausage: unknown flag --/;
        }
        print $js->encode({ id => $q->{id}, out => $o }), "\n";
    }
    exit 0;
}
require args; require settings; require skills::cli; require skills::util;
sub val { my ($v) = @_; return MIME::Base64::decode_base64($v->{'$b64'}) if ref $v; utf8::encode($v); return $v }
sub out {
    my ($v) = @_;
    return [ map { out($_) } @$v ] if ref $v eq 'ARRAY';
    my $f = B::svref_2object(\$v)->FLAGS;
    return $v if ($f & (B::SVf_IOK | B::SVf_NOK)) && !($f & B::SVf_POK);
    return b64(skills::util::bytes($v));
}
while (my $line = <STDIN>) {
    next unless $line =~ /\S/;
    my $q = $js->decode($line);
    my $in = $q->{in};
    my @argv = map { val($_) } @{ $in->{argv} };
    my $r;
    if ($in->{parser} eq 'args') {
        my %o = (bools => $in->{bools} || [], multi => $in->{multi} || []);
        $o{known} = $in->{known} if $in->{known};
        my ($opt, $rest) = eval { args::parse(\@argv, %o) };
        if ($@) { my $e = $@; $e =~ s/\n.*//s; $r = { usage => out($e) } }
        else { $r = { opt => { map { $_ => out($opt->{$_}) } keys %$opt }, rest => out($rest) } }
    } else {
        my (@spec, %arrays);
        for my $s (@{ $in->{spec} }) {
            if ($s =~ /\A(.*) => \\\@(\w+)\z/) { $arrays{$2} = []; push @spec, $1, $arrays{$2} }
            else { push @spec, $s }
        }
        @argv = map { skills::util::text($_) } @argv;
        my $o = eval { skills::cli::opts(\@argv, @spec) };
        if (!$o) { $r = { usage => out($@->{why}) } }
        else {
            $r = { opt => { map { $_ => out($o->{$_}) } keys %$o }, rest => out(\@argv),
                   arrays => { map { $_ => out($arrays{$_}) } keys %arrays } };
        }
    }
    print $js->encode({ id => $q->{id}, out => $r }), "\n";
}
"#;

fn perl(mode: &str, args: &[&str], stdin: &[u8], posix: bool) -> Vec<u8> {
    let lib = format!("{}/plugin/helper/lib", repo());
    let mut c = Command::new("perl");
    c.arg("-I")
        .arg(&lib)
        .arg("-e")
        .arg(REF)
        .arg(mode)
        .args(args);
    c.env_remove("POSIXLY_CORRECT");
    if posix {
        c.env("POSIXLY_CORRECT", "1");
    }
    pipe(c, stdin, &format!("perl {mode}"))
}

fn native(stdin: &[u8], posix: bool) -> Vec<u8> {
    let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
    c.args(["__test", "args_parse", "--root", &repo()])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("STORE_TEST_MODE", "1");
    if posix {
        c.env("POSIXLY_CORRECT", "1");
    }
    pipe(c, stdin, "store __test args_parse")
}

fn pipe(mut c: Command, stdin: &[u8], what: &str) -> Vec<u8> {
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap_or_else(|e| panic!("{what}: {e}"));
    let mut sin = child.stdin.take().unwrap();
    let data = stdin.to_vec();
    let feeder = std::thread::spawn(move || {
        let _ = sin.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    feeder.join().unwrap();
    assert!(
        out.status.success(),
        "{what}: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16
            | (*ch.get(1).unwrap_or(&0) as u32) << 8
            | *ch.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= ch.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

fn jstr(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// An argv word: a string when it is UTF-8, else `{"$b64"}`.
fn word(w: &[u8]) -> String {
    match std::str::from_utf8(w) {
        Ok(s) => jstr(s),
        Err(_) => format!("{{\"$b64\":\"{}\"}}", b64(w)),
    }
}

fn list(xs: &[&str]) -> String {
    let v: Vec<String> = xs.iter().map(|x| jstr(x)).collect();
    format!("[{}]", v.join(","))
}

fn argv_json(argv: &[Vec<u8>]) -> String {
    let v: Vec<String> = argv.iter().map(|w| word(w)).collect();
    format!("[{}]", v.join(","))
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn corpus(tokens: &[&[u8]], n: usize, seed: u64) -> Vec<Vec<Vec<u8>>> {
    let mut r = Rng(seed);
    let mut out: Vec<Vec<Vec<u8>>> = tokens.iter().map(|t| vec![t.to_vec()]).collect();
    for _ in 0..n {
        let len = r.below(7);
        out.push(
            (0..len)
                .map(|_| tokens[r.below(tokens.len())].to_vec())
                .collect(),
        );
    }
    out
}

/// Sends the native lines and the Perl lines (same ids), both ways for POSIXLY_CORRECT, and
/// compares the canonical answers. Returns the number of lines compared per run.
fn compare(native_in: &[String], perl_in: &[String], what: &str) -> usize {
    assert_eq!(native_in.len(), perl_in.len());
    let n_text = native_in.join("\n") + "\n";
    let p_text = perl_in.join("\n") + "\n";
    let mut failures = Vec::new();
    for posix in [false, true] {
        let n_out = perl("canon", &[], &native(n_text.as_bytes(), posix), false);
        let p_out = perl(
            "canon",
            &[],
            &perl("ref", &[], p_text.as_bytes(), posix),
            false,
        );
        let n_lines: Vec<&[u8]> = n_out
            .split(|c| *c == b'\n')
            .filter(|l| !l.is_empty())
            .collect();
        let p_lines: Vec<&[u8]> = p_out
            .split(|c| *c == b'\n')
            .filter(|l| !l.is_empty())
            .collect();
        assert_eq!(
            n_lines.len(),
            native_in.len(),
            "{what}: native answered every line"
        );
        assert_eq!(
            p_lines.len(),
            perl_in.len(),
            "{what}: perl answered every line"
        );
        for (i, (a, b)) in n_lines.iter().zip(&p_lines).enumerate() {
            if a != b {
                failures.push(format!(
                    "{what} POSIXLY_CORRECT={posix}\n  in:     {}\n  native: {}\n  perl:   {}",
                    native_in[i],
                    String::from_utf8_lossy(a),
                    String::from_utf8_lossy(b)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} differences, first ones:\n{}",
        failures.len(),
        failures[..failures.len().min(15)].join("\n")
    );
    native_in.len()
}

const ARGS_TOKENS: &[&[u8]] = &[
    b"--sid",
    b"--root",
    b"--k",
    b"--b",
    b"--stdin",
    b"--m",
    b"--zz",
    b"--K",
    b"--sid=",
    b"--sid=x",
    b"--b=0",
    b"--b=false",
    b"--b=",
    b"--m=1",
    b"--",
    b"-k",
    b"-",
    b"x",
    b"y",
    b"abc12345",
    b"--sid\n",
    b"--sid\nx",
    b"--log_dir",
    b"---x",
    b"--=x",
    b"--k=a=b",
    b"--keep-days",
    b"--queue-cmd=q",
    b"--prod-patterns",
    b"\xc3\xa9",
    b"\xff",
    b"--b=\xff",
    b"",
    b"--9",
    b"--a-",
    b"--1a",
    b"--k=\n",
    b"--\n",
    b"--sid=a\n",
    b"--m\n",
];

#[test]
fn args_parser_matches_perl() {
    let specs = [
        r#""known":["sid","root","k"],"bools":["b","stdin"],"multi":["m"]"#,
        r#""bools":["b"],"multi":["m","k"]"#,
        r#""known":[],"bools":[]"#,
    ];
    let mut lines = Vec::new();
    let mut id = 0;
    for (si, spec) in specs.iter().enumerate() {
        for argv in corpus(ARGS_TOKENS, 1500, 0x9e37_79b9_7f4a_7c15 ^ si as u64) {
            id += 1;
            lines.push(format!(
                r#"{{"id":{id},"in":{{"parser":"args","argv":{},{spec}}}}}"#,
                argv_json(&argv)
            ));
        }
    }
    let n = compare(&lines, &lines, "args");
    assert!(n > 4000, "{n}");
}

const GETOPT_TOKENS: &[&[u8]] = &[
    b"--stage",
    b"-stage",
    b"+stage",
    b"--stage=",
    b"--stage=a",
    b"-stage=b",
    b"+stage=c",
    b"--slug",
    b"--keep",
    b"-keep",
    b"--bump",
    b"--bump=1",
    b"+bump",
    b"--n",
    b"--n=5",
    b"-n",
    b"--n=x",
    b"x",
    b"5",
    b"-3",
    b"1_0",
    b"+7",
    b"--tag",
    b"--tag=t",
    b"--f",
    b"--no-f",
    b"--nof",
    b"--no-f=1",
    b"--v",
    b"--o",
    b"--o=",
    b"--",
    b"-",
    b"+",
    b"---a",
    b"--zz",
    b"-zz",
    b"+zz",
    b"a",
    b"b",
    b"pos",
    b"\xc3\xa9",
    b"\xff",
    b"--\xc3\xa9",
    b"--zz\xc2\xa0",
    b"\xc2\xa0",
    b"-\n",
    b"--\nx",
    b"",
    b"=",
    b"--=",
    b"-=x",
    b"--stage\n",
    b"--n=3\n",
    b"--zz\xff",
    b"\xed\xa0\x80",
    b"--keep=k",
    b"-x\n",
    b"--p",
    b"--p=1",
    // Perl's extended UTF-8: above U+10FFFF up to IV_MAX is a character, past it bytes.
    b"--\xff\x80\x88\x80\x80\x80\x80\x80\x80\x80\x80\x80\x80",
    b"\xff\x80\x87\xbf\xbf\xbf\xbf\xbf\xbf\xbf\xbf\xbf\xbf",
    b"--\xf8\x88\x80\x80\x80",
    b"\xc0\xaf",
    b"--zz\xc0\xaf",
    b"--\xf4\x90\x80\x80",
];

#[test]
fn getopt_parser_matches_perl() {
    let specs: [&[&str]; 3] = [
        &[
            "stage=s",
            "slug=s",
            "keep=s{1,} => \\@keep",
            "bump",
            "n=i",
            "tag=s@",
            "f!",
            "v+",
            "o:s",
        ],
        &["stage=s", "keep=s{1,}", "p=i{2} => \\@p", "n:i", "x|zz"],
        &["stage=s", "keep=s{,2}", "tag=s{2,3}"],
    ];
    let mut lines = Vec::new();
    let mut id = 0;
    for (si, spec) in specs.iter().enumerate() {
        for argv in corpus(GETOPT_TOKENS, 1500, 0x2545_f491_4f6c_dd1d ^ si as u64) {
            id += 1;
            lines.push(format!(
                r#"{{"id":{id},"in":{{"parser":"getopt","argv":{},"spec":{}}}}}"#,
                argv_json(&argv),
                list(spec)
            ));
        }
    }
    let n = compare(&lines, &lines, "getopt");
    assert!(n > 4000, "{n}");
}

/// cli.json's flags of one subcommand form (verb `-` when it has none).
struct Form {
    sub: String,
    parser: String,
    verb: String,
    /// An args verb with a parse of its own (cli.json own_parse).
    own: bool,
    /// The word it shifts first (None: it has none, `rulings pages`).
    word: Option<String>,
    flags: Vec<(String, String, String)>,
}

fn forms() -> Vec<Form> {
    let cli = format!("{}/tests/contract/cli.json", repo());
    let tsv = perl("flags", &[&cli], b"", false);
    let mut out: Vec<Form> = Vec::new();
    for line in String::from_utf8(tsv).unwrap().lines() {
        let c: Vec<&str> = line.split('\t').collect();
        if c[3] == "-" {
            out.push(Form {
                sub: c[0].into(),
                parser: c[1].into(),
                verb: c[2].into(),
                own: c[4] != "-",
                word: (c[4] != "-" && !c[4].is_empty()).then(|| c[4].to_string()),
                flags: Vec::new(),
            });
        } else {
            let f = out.last_mut().unwrap();
            f.flags.push((c[3].into(), c[4].into(), c[5].into()));
        }
    }
    out
}

#[test]
fn every_subcommand_flag_matches_perl() {
    let forms = forms();
    assert_eq!(
        forms.len(),
        77,
        "28 args + 17 getopt subcommands, project's 3 verbs, handoff-turn's 3, notice's 2, \
         settings' 5, queue's 1, handoff's 1, ledger's 4, rulings' 5, auto's 17"
    );
    let mut native_in = Vec::new();
    let mut perl_in = Vec::new();
    let mut id = 0;
    let mut flags = 0;
    for (fi, f) in forms.iter().enumerate() {
        let mut tokens: Vec<Vec<u8>> = vec![
            b"--".to_vec(),
            b"-".to_vec(),
            b"x".to_vec(),
            b"abc12345".to_vec(),
            b"--zz".to_vec(),
            b"\xc3\xa9".to_vec(),
            b"".to_vec(),
        ];
        if f.parser == "args" {
            tokens.push(b"--keep-days".to_vec());
            tokens.push(b"--relaunch-auto=1".to_vec());
        }
        for (name, takes, _) in &f.flags {
            flags += 1;
            let n = name.as_bytes();
            for t in [&b"--"[..], b"-", b"+"] {
                tokens.push([t, n].concat());
            }
            tokens.push([b"--", n, b"="].concat());
            tokens.push([b"--", n, b"=v"].concat());
            if takes == "bool" {
                tokens.push([b"--", n, b"=0"].concat());
            }
        }
        let refs: Vec<&[u8]> = tokens.iter().map(Vec::as_slice).collect();
        let (perl_spec, verb) = if f.parser == "args" {
            let known: Vec<&str> = f
                .flags
                .iter()
                .filter(|x| x.1 == "value")
                .map(|x| x.0.as_str())
                .collect();
            let bools: Vec<&str> = f
                .flags
                .iter()
                .filter(|x| x.1 == "bool")
                .map(|x| x.0.as_str())
                .collect();
            (
                format!(
                    r#""parser":"args","known":{},"bools":{}"#,
                    list(&known),
                    list(&bools)
                ),
                // a verb with a parse of its own: the native table's lists for that verb
                if f.own {
                    format!(r#","verb":{}"#, jstr(&f.verb))
                } else {
                    String::new()
                },
            )
        } else {
            // evidence links its `=s{1,}` specs to arrays (lib/skills/evidence_cmd.pm; the
            // unit test linked_specs_are_the_perl_sources reads the source).
            let spec: Vec<String> = f
                .flags
                .iter()
                .map(|x| {
                    if x.2.ends_with("{1,}") {
                        format!("{} => \\@{}", x.2, x.0)
                    } else {
                        x.2.clone()
                    }
                })
                .collect();
            let spec_r: Vec<&str> = spec.iter().map(String::as_str).collect();
            let verb = if f.verb == "-" {
                String::new()
            } else {
                format!(r#","verb":{}"#, jstr(&f.verb))
            };
            (
                format!(r#""parser":"getopt","spec":{}"#, list(&spec_r)),
                verb,
            )
        };
        for argv in corpus(&refs, 300, 0x51_7cc1_b727_220a ^ fi as u64) {
            id += 1;
            let a = argv_json(&argv);
            native_in.push(format!(
                r#"{{"id":{id},"in":{{"sub":{}{verb},"argv":{a}}}}}"#,
                jstr(&f.sub)
            ));
            perl_in.push(format!(r#"{{"id":{id},"in":{{{perl_spec},"argv":{a}}}}}"#));
        }
    }
    assert!(flags >= 160, "{flags} flags");
    compare(&native_in, &perl_in, "subcommands");
}

fn b64_decode(s: &str) -> Vec<u8> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in s.bytes().filter(|c| *c != b'=') {
        acc = acc << 6 | T.iter().position(|t| *t == c).expect("base64") as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// The usage text of a canonical answer line (`"usage":{"$b64":...}`), if it is one.
fn canon_usage(line: &[u8]) -> Option<Vec<u8>> {
    let t = String::from_utf8_lossy(line);
    let at = t.find(r#""usage":{"$b64":""#)? + 17;
    let end = t[at..].find('"')? + at;
    Some(b64_decode(&t[at..end]))
}

#[test]
fn strict_parse_differs_from_perl_only_by_pf2_pf3() {
    let forms = forms();
    // PF-3's subcommands refuse a positional they do not read; the others (0.1.11's args
    // subcommands) keep Perl's rest list
    let cli = format!("{}/tests/contract/cli.json", repo());
    let pf3_out = perl("pf3", &[&cli], b"", false);
    let pf3: Vec<&str> = std::str::from_utf8(&pf3_out).unwrap().lines().collect();
    assert!(pf3.len() >= 16, "{pf3:?}");
    let mut native_in = Vec::new();
    let mut perl_in = Vec::new();
    // (args parser, subcommand, verb, argv)
    type Line<'a> = (bool, &'a str, &'a str, Vec<Vec<u8>>);
    let mut argvs: Vec<Line> = Vec::new();
    let mut id = 0;
    for (fi, f) in forms.iter().enumerate() {
        let mut tokens: Vec<Vec<u8>> = vec![
            b"--".to_vec(),
            b"-".to_vec(),
            b"x".to_vec(),
            b"x\n".to_vec(),
            b"abc12345".to_vec(),
            b"abc12345\n".to_vec(),
            b"-v\n".to_vec(),
            b"\xc3\xa9".to_vec(),
            b"\xff\n".to_vec(),
        ];
        for (name, _, _) in &f.flags {
            let n = name.as_bytes();
            for t in [&b"--"[..], b"-", b"+"] {
                tokens.push([t, n].concat());
            }
            tokens.push([b"--", n, b"=v"].concat());
            tokens.push([b"--", n, b"="].concat());
            tokens.push([b"-", n, b"=v"].concat());
            tokens.push([b"--", n, b"=v\n"].concat());
            tokens.push([b"--", n, b"\n"].concat());
        }
        let refs: Vec<&[u8]> = tokens.iter().map(Vec::as_slice).collect();
        let args = f.parser == "args";
        let perl_spec = if args {
            let pick = |t: &str| -> Vec<&str> {
                f.flags
                    .iter()
                    .filter(|x| x.1 == t)
                    .map(|x| x.0.as_str())
                    .collect()
            };
            format!(
                r#""parser":"args","known":{},"bools":{}"#,
                list(&pick("value")),
                list(&pick("bool"))
            )
        } else {
            let spec: Vec<String> = f
                .flags
                .iter()
                .map(|x| {
                    if x.2.ends_with("{1,}") {
                        format!("{} => \\@{}", x.2, x.0)
                    } else {
                        x.2.clone()
                    }
                })
                .collect();
            let spec_r: Vec<&str> = spec.iter().map(String::as_str).collect();
            format!(r#""parser":"getopt","spec":{}"#, list(&spec_r))
        };
        let verb = if f.verb == "-" {
            String::new()
        } else {
            format!(r#","verb":{}"#, jstr(&f.verb))
        };
        for argv in corpus(&refs, 200, 0x7a3d_19c4_e851_6b0f ^ fi as u64) {
            id += 1;
            let a = argv_json(&argv);
            // the strict parse of a verb with a parse of its own takes its word first
            let na = match &f.word {
                Some(w) => argv_json(&[&[w.as_bytes().to_vec()][..], &argv[..]].concat()),
                None => a.clone(),
            };
            native_in.push(format!(
                r#"{{"id":{id},"in":{{"sub":{}{verb},"argv":{na},"strict":true}}}}"#,
                jstr(&f.sub)
            ));
            perl_in.push(format!(r#"{{"id":{id},"in":{{{perl_spec},"argv":{a}}}}}"#));
            argvs.push((args, f.sub.as_str(), f.verb.as_str(), argv));
        }
    }
    let n_text = native_in.join("\n") + "\n";
    let p_text = perl_in.join("\n") + "\n";
    let mut differ = [0usize; 4];
    let mut bad = Vec::new();
    for posix in [false, true] {
        let n_out = perl("canon", &[], &native(n_text.as_bytes(), posix), false);
        let p_out = perl(
            "canon",
            &[],
            &perl("ref", &[], p_text.as_bytes(), posix),
            false,
        );
        let split = |o: &[u8]| -> Vec<Vec<u8>> {
            o.split(|c| *c == b'\n')
                .filter(|l| !l.is_empty())
                .map(<[u8]>::to_vec)
                .collect()
        };
        let (n_lines, p_lines) = (split(&n_out), split(&p_out));
        assert_eq!(n_lines.len(), argvs.len());
        assert_eq!(p_lines.len(), argvs.len());
        for (i, (args, sub, verb, argv)) in argvs.iter().enumerate() {
            let (g, w) = (&n_lines[i], &p_lines[i]);
            let why = canon_usage(g).unwrap_or_default();
            // PF-2: a word ending in a newline is refused before anything else, one text
            if verb.ends_with('\n') || argv.iter().any(|x| x.ends_with(b"\n")) {
                let want: &[u8] = if *args {
                    b"usage: an argument ends with a newline"
                } else {
                    b"an argument ends with a newline"
                };
                if why == want {
                    differ[0] += 1;
                } else {
                    bad.push(format!(
                        "POSIXLY_CORRECT={posix} a newline word not refused with PF-2's text\n  \
                         in:     {}\n  strict: {}",
                        native_in[i],
                        String::from_utf8_lossy(g)
                    ));
                }
                continue;
            }
            let perl_usage = canon_usage(w).is_some();
            // an option word with the `-` or `+` prefix, with or without `=` (a superset: such
            // a word may also be a value); `--name=value` is taken as Perl takes it, so a
            // strict answer that differs on it alone is a failure
            let other_form = !args
                && argv.iter().any(|x| {
                    (x.starts_with(b"-") && !x.starts_with(b"--") && x.len() > 1)
                        || (x.starts_with(b"+") && x.len() > 1)
                });
            // an args `--k=` with nothing after `=` (a superset: such a word may be a value)
            let empty_eq = *args
                && argv
                    .iter()
                    .any(|x| x.starts_with(b"--") && x.ends_with(b"="));
            let stray = *args
                && pf3.contains(sub)
                && !perl_usage
                && !w.windows(9).any(|x| x == br#""rest":[]"#);
            // where the strict rules surely apply, the answer must differ: a PF-3 subcommand left
            // a positional unread (measure reads them without --compact)
            let must = !perl_usage && stray && *sub != "measure";
            if g == w {
                if must {
                    bad.push(format!(
                        "POSIXLY_CORRECT={posix} not refused\n  in:     {}\n  perl:   {}",
                        native_in[i],
                        String::from_utf8_lossy(w)
                    ));
                }
                continue;
            }
            let kind = [
                &b"unexpected argument "[..],
                b"takes the form --",
                b" needs a value",
            ]
            .iter()
            .position(|k| why.windows(k.len()).any(|x| x == *k));
            let allowed = !perl_usage
                && match kind {
                    Some(0) => stray,
                    Some(1) => other_form,
                    Some(2) => empty_eq,
                    _ => false,
                };
            match (allowed, kind) {
                (true, Some(k)) => differ[k + 1] += 1,
                _ => bad.push(format!(
                    "POSIXLY_CORRECT={posix}\n  in:     {}\n  strict: {}\n  perl:   {}",
                    native_in[i],
                    String::from_utf8_lossy(g),
                    String::from_utf8_lossy(w)
                )),
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} lines differ from Perl outside PF-2 and PF-3, first ones:\n{}",
        bad.len(),
        bad[..bad.len().min(10)].join("\n")
    );
    // each refusal is exercised
    assert!(differ.iter().all(|n| *n > 50), "{differ:?}");
}

#[test]
fn args_parse_builtin_refuses_bad_lines() {
    let lines = concat!(
        r#"{"id":1,"in":{"sub":"watch","argv":[]}}"#,
        "\n",
        r#"{"id":2,"in":{"sub":"nope","argv":[]}}"#,
        "\n",
        r#"{"id":3,"in":{"parser":"getopt","spec":["a=f"],"argv":[]}}"#,
        "\n",
    );
    let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
    c.args(["__test", "args_parse", "--root", &repo()])
        .env_clear()
        .env("STORE_TEST_MODE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut child = c.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(lines.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.lines().count(), 3);
    assert!(text.lines().all(|l| l.contains(r#""error":"#)), "{text}");
}
