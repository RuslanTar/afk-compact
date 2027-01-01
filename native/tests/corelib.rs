//! The core layer (src/corelib) against the Perl modules it ports, through the binary: the same
//! calls go to `store __test corelib` and to plugin/helper/lib (the REF script below) under the
//! same environment, each in a temp HOME of its own, and every answer must be the same, a string's
//! kind (bytes or characters) included.
#![cfg(unix)]

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod common;

/// The repo folder above native/, read at run time, as in the other test files.
fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// The Perl side: a line's call, its answer in src/corelib/testcall.rs's form.
const REF: &str = r#"
use strict; use warnings;
use JSON::PP (); use MIME::Base64 ();
require B;
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm git.pm roots.pm settings.pm paths.pm);
umask 077;
$testgate::IN_PROCESS = 1;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical;
sub enc { my ($v) = @_; my $c = utf8::is_utf8($v) ? 'c' : 'b'; utf8::encode($v) if $c eq 'c'; return "$c:" . unpack('H*', $v) }
# a value in testcall.rs's form
sub tv {
    return undef unless defined $_[0];
    my $r = ref $_[0];
    return { bool => ${ $_[0] } ? 1 : 0 } if $r eq 'jsonc::Bool';
    return [map { tv($_) } @{ $_[0] }] if $r eq 'ARRAY';
    if ($r eq 'HASH') { my $h = $_[0]; return { map { $_ => tv($h->{$_}) } keys %$h } }
    my $f = B::svref_2object(\$_[0])->FLAGS;
    my $v = $_[0];    # printing a number makes it a string too
    return "n:$v" if ($f & (B::SVf_IOK() | B::SVf_NOK())) && !($f & B::SVf_POK());
    return enc($_[0]);
}
# a module's file variables as at its start (caches)
sub fresh { do $INC{$_} for @_ }
sub at { ctx::init("$_[0]/helper") }
sub hit { my ($re, $s) = @_; return $s =~ $re ? 1 : 0 }
sub die_or { my ($f) = @_; my $v = eval { [$f->()] }; return $v->[0] if $v; (my $e = $@) =~ s/\n\z//; return { die => $e } }
sub resolved { my ($root, %f) = @_; at($root); return settings::resolve(settings::flags_from(\%f)) }
sub one_check { my ($c) = @_; return { %$c } }
# the modules of the run context, loaded by the calls that need them alone
sub full { require $_ for qw(log.pm identity.pm lock.pm userre.pm secrets.pm rc.pm bucket.pm args.pm) }
sub row_of {
    my ($root, $ev, $f, $c) = @_;
    at($root);
    return log::row($ev, jsonc::decode($f), jsonc::decode($c));
}
# rc::init of (root, sid, the call's own arguments, '--', flags); its own arguments
sub run_ctx {
    my ($root, $sid, @own) = @{ $_[0] };
    full();
    my ($i) = grep { ($own[$_] // '') eq '--' } 0 .. $#own;
    my %f = splice(@own, $i + 1);
    pop @own;
    at($root); fresh(qw(roots.pm spec.pm userre.pm secrets.pm));
    rc::init(sid => $sid, flags => settings::flags_from(\%f));
    return @own;
}
# a rule's id and class are ASCII: a hit here does not keep whether Perl holds them as characters
sub plain { my $x = "$_[0]"; utf8::downgrade($x, 1); return $x }
sub hits { return [map { [plain($_->{rule}), plain($_->{class}), 0 + $_->{count}] } @{ $_[0] }] }
# a character offset as an offset in the string's buffer
sub octets { my ($t, $n) = @_; my $x = substr($t, 0, $n); utf8::encode($x) if utf8::is_utf8($x); return length $x }
sub tree {
    my ($d) = @_;
    return map { my $p = "$d/$_"; -d $p ? tree($p) : [$p, util::read_file($p)] } util::list_dir($d);
}
my %F = (
    store_word => sub { ctx::store_word(util::text($_[0])) },
    trim_end => sub { my $s = util::text($_[0]); $s =~ s/\s+$//; $s },
    keys => sub { [map { "$_->[0] $_->[1]" } @settings::KEYS] },
    ctx => sub {
        at($_[0]);
        my $c = ctx::user_config()->{triggers};
        return { root => ctx::root(), brand => '' . ctx::brand(), version => ctx::version(), launcher => ctx::launcher(), cmd => ctx::store_cmd(),
                 asset => ctx::asset_path('x.md'), default => ref $c eq 'HASH' ? $c->{default} : undef };
    },
    spec => sub {
        my ($root, $key, $s) = @_;
        at($root); fresh('spec.pm');
        my $l = die_or(sub { spec::load() });
        return $l if exists $l->{die};
        my $re = die_or(sub { spec::re($key) });
        return { has => spec::has($key), get => die_or(sub { spec::get($key) }), list => [spec::list($key)],
                 re => ref $re eq 'HASH' ? $re : hit($re, util::text($s // '')) };
    },
    git_available => sub { git::available() },
    git_where => sub { return { (map { $_ => undef } qw(common_dir toplevel head branch)), %{ git::where($_[0], $_[1]) } } },
    git_check_ignore => sub { git::check_ignore(@_) },
    git_forms => sub { my ($wt, $ms, @p) = @_; git::check_ignore_forms($wt, \@p, $ms) },
    check_path => sub {
        fresh('roots.pm');
        local $roots::DEADLINE = defined $_[1] ? util::clock_ms() + $_[1] : undef;
        return one_check(roots::check_path($_[0]));
    },
    account_home => sub { settings::account_home() },
    resolve => sub {
        my $r = resolved(@_);
        my $uc = ctx::user_config();
        my %d = %{ $r->{defaults} };
        # a fallback number that paths::named has looked at is a string to Perl too
        for my $k (keys %d) { $d{$k} = 0 + $d{$k} if $settings::TYPE{$k} =~ /\A(?:num|bool)\z/ && !(ref $uc->{$k} eq 'HASH' && exists $uc->{$k}{default}) }
        my @n = map { my $n = $_; utf8::encode($n) if utf8::is_utf8($n); $n } @{ $r->{notes} };
        return { (map { $_ => $r->{$_} } qw(values source ambiguous config_key legacy)), defaults => \%d, notes => \@n };
    },
    paths => sub {
        my $p = paths::for(resolved(@_));
        return { %$p, map { $_ => $p->{$_} ? 1 : 0 } qw(from_default disposable_from_default) };
    },
    roots => sub { my $r = resolved(@_); fresh('roots.pm'); my $c = roots::check($r); return { map { $_ => one_check($c->{$_}) } keys %$c } },
    consent => sub { at($_[0]); return { config_dir => settings::config_dir(), consent_dir => settings::consent_dir(), foreign => settings::config_dir_foreign() } },
    load_source => sub { at($_[0]); fresh('settings.pm'); return { %{ settings::load_source($_[1]) } } },
    options => sub { at($_[0]); fresh('settings.pm'); my $o = settings::options_source(); return { options => undef, %$o } },
    list => sub { [settings::list(util::text($_[0]))] },
    decimal => sub { settings::_decimal(util::text($_[0])) },
    pattern => sub { settings::pattern_ok(util::text($_[0]), 200) ? 'ok' : 'invalid' },
    glob => sub { my ($g, $f, $s) = @_; $g = util::text($g); [settings::glob_linear($g, $f), hit(settings::glob_re($g, $f), util::text($s))] },
    ticket => sub {
        my $r = { values => { ticket_pattern => util::text($_[0]) } };
        my $t = settings::ticket_re($r);
        return { custom => $t->{custom}, invalid => $t->{invalid}, id => settings::ticket(util::text($_[1]), $r) };
    },
    secret_extra => sub {
        my $x = settings::secret_extra({ values => { secret_extra_rules => util::text($_[0]) } });
        my $s = util::text($_[1]);
        return { rules => [map { [$_->{id}, 0 + $_->{at}, hit($_->{re}, $s)] } @{ $x->{rules} }], names => [map { [$_->{id}, hit($_->{re}, $s)] } @{ $x->{names} }],
                 invalid => [map { 0 + $_ } @{ $x->{invalid} }] };
    },
    prod => sub {
        my ($root, $reads, $pats, $s) = @_;
        at($root); fresh('spec.pm');
        my $p = settings::prod({ values => { unattended_prod_reads => util::text($reads), prod_patterns => util::text($pats) } });
        $s = util::text($s);
        return { reads => $p->{reads}, reads_invalid => (grep { $_->{key} eq 'unattended_prod_reads' } @{ $p->{invalid} }) ? 1 : 0,
                 classes => [map { ['' . $_->{id}, hit($_->{re}, $s)] } @{ $p->{classes} }], user => 0 + $p->{user}, invalid => [map { defined $_->{index} ? 0 + $_->{index} : () } @{ $p->{invalid} }] };
    },
    protected => sub {
        my $p = settings::protected({ values => { protected_branches => util::text($_[0]) } });
        my $s = util::text($_[1]);
        return { globs => [map { [0 + $_->{at}, $_->{linear}, hit($_->{re}, $s)] } @{ $p->{globs} }], invalid => [map { 0 + $_->{index} } @{ $p->{invalid} }] };
    },
    # the run context (testrc.rs)
    log_row => sub { full(); jsonc::encode(row_of(@_)) },
    log_append => sub { full(); my $p = shift; log::append($p, row_of(@_)) },
    log_line => sub { full(); log::append($_[0], $_[1]) },
    read => sub { util::read_file($_[0]) },
    exec_version => sub { full(); rc::exec_version() },
    slug => sub { full(); bucket::slug(util::text($_[0])) },
    args_main => sub {
        my ($kind, $v) = @_;
        full();
        my $err = '';
        my $code = do {
            open(my $fh, '>', \$err) or die;
            local *STDERR = $fh;
            args::main(sub { die $v if $kind eq 'die'; return $v });
        };
        return [$err, 0 + $code];
    },
    init_sid => sub { my ($sid, %f) = @_; full(); at($ENV{STORE_PLUGIN_ROOT}); fresh('roots.pm'); return args::init_sid({ %f, sid => $sid }) },
    user_spans => sub {
        my ($set, $text, $only) = @_;
        full(); fresh('userre.pm');
        my %only = map { $_ => 1 } split /,/, $only // '';
        $text = util::text($text);
        my $x = settings::secret_extra({ values => { secret_extra_rules => util::text($set) } });
        my ($o, $stopped) = secrets::_user_spans($text, [grep { !%only || $only{ $_->{class} } } @{ $x->{rules} }]);
        my %r = map { my $v = $o->{$_}; $_ => [0 + $v->[0], [map { [map { octets($text, $_) } @$_] } @{ $v->[1] }]] } keys %$o;
        return { rules => \%r, stopped => $stopped };
    },
    rc => sub {
        run_ctx(\@_);
        my $c = rc::claude();
        my @k = qw(handoff_root log_dir disposable_root);
        return { sid => rc::sid(), root => rc::root(), watch => rc::watch(), sid_dir => rc::sid_dir(), legacy => rc::legacy(),
                 legacy_refused => rc::legacy_refused(), read_roots => [rc::read_roots()], ok => { map { $_ => rc::root_ok($_) } @k },
                 reason => { map { $_ => scalar rc::root_reason($_) } @k },
                 streams => { map { $_ => scalar rc::stream_path($_) } qw(classic mod compactions paths alerts x a/b) },
                 cc_version => rc::cc_version(), cc_version_src => rc::cc_version_src(), claude => [$c->{pid}, $c->{lstart}, $c->{found}] };
    },
    preamble => sub { run_ctx(\@_); rc::preamble(); rc::preamble(); return [tree(rc::watch() // '')] },
    emit => sub {
        my ($ev, $stream, $actor, $ts, $cc, $f) = run_ctx(\@_);
        my $ok = rc::emit($ev, jsonc::decode($f), (defined $stream ? (stream => $stream) : ()), (defined $actor ? (actor => $actor) : ()),
                          (defined $ts ? (ts => $ts) : ()), (defined $cc ? (cc_version => $cc) : ()));
        return [$ok, [tree(rc::watch() // '')]];
    },
    once => sub { my ($n) = run_ctx(\@_); $n = util::text($n); return [rc::once($n), rc::once($n)] },
    pin_of => sub { my ($s) = run_ctx(\@_); my $b = bucket::_pin_of($s); return defined $b ? "$b" : undef },
    bucket => sub {
        my ($cwd, $topic) = run_ctx(\@_);
        my $b = bucket::resolve(rc::sid(), $cwd, defined $topic ? util::text($topic) : undef);
        # a pin's number is a text here: it is only ever joined and printed
        return { map { $_ => "$b->{$_}" } qw(path rel source repo) };
    },
    scan => sub { my ($t) = run_ctx(\@_); return [hits(secrets::scan(util::text($t))), [tree(rc::watch() // '')]] },
    redact => sub { my ($t, $only) = run_ctx(\@_); my ($r, $h) = secrets::redact(util::text($t), [split /,/, $only // '']); return [$r, hits($h)] },
    batch => sub { return [map { my $t = util::text($_); my $h = hits(secrets::scan($t)); my ($r) = secrets::redact($t); [$h, $r] } run_ctx(\@_)] },
    text => sub { util::text($_[0]) }, abbrev => sub { util::abbrev($_[0]) },
    root_form => sub { util::root_form($_[0]) }, posix_form => sub { util::posix_form($_[0]) },
    list_dir => sub { [util::list_dir($_[0])] }, write_atomic => sub { util::write_atomic($_[0], $_[1]) },
    trim => sub { settings::trim(util::text($_[0])) }, lc => sub { lc util::text($_[0]) },
);
while (my $l = <STDIN>) {
    my $q = $js->decode($l);
    my @a = map { defined $_ ? MIME::Base64::decode_base64($_->{'$b64'}) : undef } @{ $q->{in}{args} };
    my $v = eval { $F{ $q->{in}{fn} }->(@a) };
    my $e = $@;
    my $out;
    if ($e ne '') { $e =~ s/\n\z//; $out = { err => enc($e) } }
    else { $out = { v => tv($v) } }
    print $js->encode({ id => $q->{id}, out => $out }), "\n";
}
"#;

/// A temp folder, removed at the end.
struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = common::fresh_dir(&format!("corelib-{tag}"));
        Tmp(std::fs::canonicalize(&p).unwrap())
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One call: the function and its arguments (None: undef).
type Call = (&'static str, Vec<Option<Vec<u8>>>);

fn call<A: AsRef<[u8]>>(f: &'static str, args: &[A]) -> Call {
    (f, args.iter().map(|a| Some(a.as_ref().to_vec())).collect())
}

fn line(id: usize, f: &str, args: &[Option<Vec<u8>>]) -> String {
    let a: Vec<String> = args
        .iter()
        .map(|a| match a {
            Some(a) => format!("{{\"$b64\":\"{}\"}}", b64(a)),
            None => "null".into(),
        })
        .collect();
    format!(
        "{{\"id\":\"{id}\",\"in\":{{\"fn\":\"{f}\",\"args\":[{}]}}}}\n",
        a.join(",")
    )
}

/// Runs a side with these lines on stdin, an environment of `env` and PATH alone, in `cwd`.
fn side(mut c: Command, lines: &str, env: &[(&str, &OsStr)], cwd: &Path) -> Vec<String> {
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("STORE_TEST_MODE", "1")
        .envs(env.iter().copied())
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let text = lines.to_string();
    let w = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let o = child.wait_with_output().unwrap();
    w.join().unwrap().unwrap();
    // the native side answers a line it cannot take with an error of its own
    let wrong: Vec<String> = String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter(|l| !l.contains("\"out\""))
        .take(3)
        .map(String::from)
        .collect();
    assert!(
        o.status.success(),
        "{:?}: {} {wrong:?}",
        o.status,
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(String::from)
        .collect()
}

fn native(lines: &str, env: &[(&str, &OsStr)], cwd: &Path) -> Vec<String> {
    let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
    c.args(["__test", "corelib", "--root"]).arg(repo());
    side(c, lines, env, cwd)
}

fn perl(lines: &str, env: &[(&str, &OsStr)], cwd: &Path) -> Vec<String> {
    let mut c = Command::new("perl");
    c.arg("-I").arg(repo().join("plugin/helper/lib"));
    c.args(["-e", REF]);
    side(c, lines, env, cwd)
}

/// The temp name of write_atomic holds the process id and a random number.
fn mask(answer: &str) -> String {
    let dot_tmp = "2e746d702d"; // hex of ".tmp-"
    let Some(at) = answer.find(dot_tmp) else {
        return answer.to_string();
    };
    // digits (hex 30-39), "-" (2d), 4 hex digits (30-39, 61-66), as hex pairs
    let mut end = at + dot_tmp.len();
    while answer.get(end..end + 1) == Some("3") {
        end += 2;
    }
    format!("{}TMP{}", &answer[..at], &answer[end + 2 + 8..])
}

/// `same_env` with HOME alone.
fn same(
    calls: &[(&'static str, Vec<&[u8]>)],
    home: &OsStr,
    cwd: &Path,
    tree: &dyn Fn(),
) -> Vec<String> {
    let calls: Vec<Call> = calls.iter().map(|(f, a)| call(f, a)).collect();
    same_env(&calls, &[("HOME", home)], cwd, tree)
}

/// Runs the calls on both sides and compares each answer; `tree` makes the files the calls read and
/// write, anew before each side, so neither sees what the other wrote. The native answers.
fn same_env(calls: &[Call], env: &[(&str, &OsStr)], cwd: &Path, tree: &dyn Fn()) -> Vec<String> {
    let (n, p) = both(calls, env, cwd, tree);
    let mut bad = Vec::new();
    for i in 0..calls.len() {
        let (n, p) = (mask(&n[i]), mask(&p[i]));
        if n != p {
            bad.push(differs(&calls[i], &n, &p));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} answers differ under {env:?}\n{}",
        bad.len(),
        calls.len(),
        bad[..bad.len().min(12)].join("\n")
    );
    n
}

fn both(
    calls: &[Call],
    env: &[(&str, &OsStr)],
    cwd: &Path,
    tree: &dyn Fn(),
) -> (Vec<String>, Vec<String>) {
    let lines: String = calls
        .iter()
        .enumerate()
        .map(|(i, (f, a))| line(i, f, a))
        .collect();
    tree();
    let p = perl(&lines, env, cwd);
    tree();
    let n = native(&lines, env, cwd);
    assert_eq!(n.len(), calls.len(), "native answers");
    assert_eq!(p.len(), calls.len(), "perl answers");
    (n, p)
}

/// The call and both answers around the first difference.
fn differs(c: &Call, n: &str, p: &str) -> String {
    let at = n.bytes().zip(p.bytes()).take_while(|(a, b)| a == b).count();
    let cut = |s: &str| s[at.saturating_sub(90)..(at + 90).min(s.len())].to_string();
    let args: Vec<String> =
        c.1.iter()
            .map(|a| {
                let t = a.as_deref().map_or("undef".into(), String::from_utf8_lossy);
                t.chars().take(300).collect()
            })
            .collect();
    format!(
        "{} {args:?}\n  native ..{}\n  perl   ..{}",
        c.0,
        cut(n),
        cut(p)
    )
}

const TEXTS: &[&[u8]] = &[
    b"",
    b"a",
    b" \t A b\x0b\x0c\r\n ",
    "\u{a0} \u{c9}t\u{c9} \u{3000}".as_bytes(),
    b"\xa0 \xc9 \x85",
    b"\xff\xfe",
    "\u{212a}\u{17f}\u{130}\u{3a3}".as_bytes(),
    b"\xed\xa0\x80 X",
];

const PATHS: &[&[u8]] = &[
    b"",
    b"~",
    b"~/x",
    b"~x/y",
    b"/",
    b"/a//b/",
    b"rel/x",
    b"./x",
    b"C:/x",
    b"C:\\x",
    b"\\x",
    b"/h/caf\xc3\xa9",
    b"/h/\xff",
    b"/h/a",
    b"/h",
    b"/hx",
    b"/h/caf\xc3\xa9/z",
    b"/h/\xff/z",
    b"/h/caf\xe9/z",
];

#[test]
fn strings_and_path_forms_match_perl() {
    let t = Tmp::new("forms");
    for home in [
        &b"/h"[..],
        b"",
        b"/",
        b"/h/caf\xc3\xa9",
        b"/h/\xff",
        b"/h/caf\xe9",
        b"/h/",
    ] {
        let mut calls: Vec<(&'static str, Vec<&[u8]>)> = Vec::new();
        for s in TEXTS.iter().chain(PATHS) {
            for f in ["text", "trim", "trim_end", "lc", "store_word"] {
                calls.push((f, vec![s]));
            }
        }
        for p in PATHS {
            for f in ["abbrev", "root_form", "posix_form"] {
                calls.push((f, vec![p]));
            }
        }
        same(&calls, OsStr::from_bytes(home), &t.0, &|| {});
    }
}

#[test]
fn files_match_perl() {
    let t = Tmp::new("files");
    let at = |rel: &[u8]| {
        let mut p = t.0.clone().into_os_string().into_vec();
        p.push(b'/');
        p.extend_from_slice(rel);
        p
    };
    let os = |rel: &[u8]| PathBuf::from(OsString::from_vec(at(rel)));
    let tree = || {
        for e in std::fs::read_dir(&t.0).unwrap().flatten() {
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                std::fs::remove_dir_all(&p).unwrap();
            } else {
                std::fs::remove_file(&p).unwrap();
            }
        }
        std::fs::create_dir_all(os(b"d/sub")).unwrap();
        for n in [&b"b"[..], b"a", b".x", "\u{e9}".as_bytes(), b"Z z"] {
            std::fs::write(os(&[b"d/", n].concat()), b"1").unwrap();
        }
        std::os::unix::fs::symlink(os(b"d"), os(b"ln")).unwrap();
        std::os::unix::fs::symlink(os(b"none"), os(b"dangling")).unwrap();
        std::fs::create_dir(os(b"full")).unwrap();
        std::fs::write(os(b"full/x"), b"1").unwrap();
        std::fs::create_dir(os(b"locked")).unwrap();
        std::fs::set_permissions(os(b"locked"), std::fs::Permissions::from_mode(0o500)).unwrap();
    };
    let names: Vec<Vec<u8>> = [
        &b"d"[..],
        b"ln",
        b"dangling",
        b"none",
        b"d/a",
        b"new/deep/f",
        b"d/a/f",
        b"full",
        b"locked/f",
        b"caf\xc3\xa9/f",
        b"ln/viaf",
    ]
    .iter()
    .map(|n| at(n))
    .collect();
    let mut calls: Vec<(&'static str, Vec<&[u8]>)> = Vec::new();
    for n in &names[..5] {
        calls.push(("list_dir", vec![n]));
    }
    for n in &names[4..] {
        calls.push(("write_atomic", vec![n, b"data \xff\n"]));
        calls.push(("list_dir", vec![&names[0]]));
    }
    // a link at the path is replaced by the file, never followed
    calls.push(("write_atomic", vec![&names[2], b"x"]));
    let out = same(&calls, t.0.as_os_str(), &t.0, &tree);
    assert!(
        out.iter().any(|l| l.contains("\"err\"")),
        "no error case ran"
    );
    let f = os(b"new/deep/f");
    assert_eq!(std::fs::read(&f).unwrap(), b"data \xff\n");
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&f), mode(&os(b"new"))), (0o600, 0o700));
    assert!(os(b"dangling").symlink_metadata().unwrap().is_file());
    std::fs::set_permissions(os(b"locked"), std::fs::Permissions::from_mode(0o700)).unwrap();
}

// ------------------------------------------------------------------ the plugin and its settings

fn none() {}

fn join(dir: &Path, rel: &[u8]) -> Vec<u8> {
    let mut p = dir.as_os_str().as_bytes().to_vec();
    p.push(b'/');
    p.extend_from_slice(rel);
    p
}

fn put(p: &[u8], data: &[u8]) {
    let p = PathBuf::from(OsString::from_vec(p.to_vec()));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, data).unwrap();
}

fn manifest() -> String {
    std::fs::read_to_string(repo().join("plugin/.claude-plugin/plugin.json")).unwrap()
}

/// The plugin's name, from its manifest.
fn brand() -> String {
    let m = manifest();
    let rest = &m[m.find("\"name\"").unwrap() + 6..];
    rest.split('"').nth(1).unwrap().to_string()
}

/// A plugin copy with what the core layer reads; `mark`: the consent folder is $HOME/.claude.
fn plugin(dir: &Path, mark: bool) -> Vec<u8> {
    put(
        &join(dir, b".claude-plugin/plugin.json"),
        manifest().as_bytes(),
    );
    let spec = std::fs::read(repo().join("plugin/assets/handoff-spec.json")).unwrap();
    put(&join(dir, b"assets/handoff-spec.json"), &spec);
    if mark {
        put(&join(dir, b".test-consent-home"), b"");
    }
    dir.as_os_str().as_bytes().to_vec()
}

#[test]
fn ctx_and_spec_match_perl() {
    let t = Tmp::new("ctx");
    let long = manifest();
    let mut calls = Vec::new();
    for dir in [
        &b"plain"[..],
        b"it's",
        b"a\"b",
        b"$x",
        b"both'\"",
        "caf\u{e9}".as_bytes(),
        b"no\xffutf",
    ] {
        let root = join(&t.0, dir);
        let m = [&root[..], b"/.claude-plugin/plugin.json"].concat();
        let sp = [&root[..], b"/assets/handoff-spec.json"].concat();
        calls.push(call("ctx", &[&root]));
        calls.push(call("spec", &[&root[..], b"marker_re"]));
        for text in [
            long.as_bytes(),
            b"{}",
            b"[]",
            b"{",
            b"",
            br#"{"name":"","version":null}"#,
            br#"{"name":"x y","version":2.50,"userConfig":[]}"#,
            br#"{"name":7,"version":"1.2","userConfig":{"triggers":{"default":null}}}"#,
            br#"{"name":true,"version":{"a":[1]},"userConfig":{"triggers":{"default":["a"]}}}"#,
            "{\"name\":\"caf\u{e9}\",\"version\":\"\\u00e9\"}".as_bytes(),
            br#"{"name":"caf\u00e9"}"#,
        ] {
            calls.push(call("write_atomic", &[&m[..], text]));
            calls.push(call("ctx", &[&root]));
        }
        for text in [
            &br#"{"marker_re":"^a(b|c) ","l":["x",{"y":1},null],"n":5,"o":{},"b":true,"z":null,"bad":"(","s":""}"#[..],
            b"[1]",
            b"{\"a\":",
            b"",
        ] {
            calls.push(call("write_atomic", &[&sp[..], text]));
            // not "z" and "s": a pattern that can match nothing is Perl's
            for key in ["marker_re", "l", "n", "o", "b", "bad", "missing"] {
                calls.push(call("spec", &[&root[..], key.as_bytes(), b"ab 5"]));
            }
        }
    }
    let home = t.0.as_os_str().to_owned();
    let tree = || {
        for e in std::fs::read_dir(&t.0).unwrap().flatten() {
            std::fs::remove_dir_all(e.path()).unwrap();
        }
    };
    same_env(&calls, &[("HOME", &home)], &t.0, &tree);
    // the shipped spec, every key
    let root = plugin(&t.0.join("shipped"), false);
    let calls: Vec<Call> = [
        "marker_re",
        "sentinel_re",
        "instr_marker_re",
        "fold_line_re",
        "prod_classes",
        "secret_rules",
    ]
    .iter()
    .map(|k| call("spec", &[&root[..], k.as_bytes(), b"plain text"]))
    .collect();
    same_env(&calls, &[("HOME", &home)], &t.0, &none);
}

const NUMBERS: &[&[u8]] = &[
    b"0",
    b"1",
    b"30",
    b"200000",
    b"0.5",
    b".5",
    b"5.",
    b".",
    b"-3",
    b"+7",
    b"--1",
    b"1e3",
    b"1E+2",
    b"1e",
    b"0e5",
    b"0x10",
    b"0X1f",
    b"0o17",
    b"0b101",
    b"-0x2",
    b"0b12",
    b"0o8",
    b"0x",
    b"0xg",
    b"0b",
    b"0a1",
    b"abc",
    b" 12 ",
    b"\t7\n",
    b"5\n",
    b"1e999",
    b"-1e999",
    b"007",
    b"1e16",
    b"1e15",
    b"9007199254740993",
    b"9223372036854775807",
    b"9223372036854775808",
    b"18446744073709551616",
    b"99999999999999999999",
    b"0xffffffffffffffff",
    b"0x1ffffffffffffffff",
    b"0x123456789abcdef0123",
    b"0b10101010101010101010101010101010101010101010101010101010101010101011",
    b"0o7777777777777777777777777",
    b"12abc",
    b"1_000",
    b"1,5",
    b"-0",
    b"-0.0",
    b"1e-7",
    b"0.1",
    b"123456789.123456789",
    b"Infinity",
    b"NaN",
    "\u{ff11}".as_bytes(),
    "\u{a0}5\u{a0}".as_bytes(),
    b"\xa05",
];

const WORDS: &[&[u8]] = &[
    b"true",
    b"false",
    b" True ",
    b"FALSE",
    b"TRUE",
    b"on",
    b"On",
    b"on\n",
    b"off",
    b"auto",
    b"halt",
    b"model",
    b"code",
    b"shadow",
    b" Shadow",
    b"allow",
    b"forbid",
    b"confirm",
    b"yes",
    b"Yes\n",
    b"no",
    b"none",
    b"disabled",
    b"1",
    b"0",
    b"weird",
    b"run",
    b"skip",
    b" Skip-Spend ",
    b"submit",
    b"return",
    b" ",
    b"\t\n",
    "caf\u{e9}".as_bytes(),
    "ye\u{17f}".as_bytes(),
    "\u{a0}true\u{a0}".as_bytes(),
    b"tru\xff",
    b"${user_config.x}",
    b"${user_config.",
    b"",
];

const DIRS: &[&[u8]] = &[
    b"~",
    b"~/x",
    b"/abs/p",
    b"/a/../b//c/",
    b"rel/p",
    b"~u/x",
    "/a/caf\u{e9}".as_bytes(),
    b"/a/\xff",
    b" ",
    b"C:/x",
    b"C:\\x",
    b"\\x",
];

const LISTS: &[&[u8]] = &[
    b"a;b; c ;;",
    b";",
    b"HARD:(",
    b"HARD:foo+;WARN:ba[rz];NAME:*.key",
    b"NAME:a/b;NAME:x\\x3by;NAME:\\x3B?;nope;HARD:;WARN: x ;hard:x",
    b"^[A-Z]+-[0-9]+\\z",
    b"([a-z]+)/x",
    b"(?{1})",
    b"(",
    b"[A-Z][A-Z0-9]+-[0-9]+",
    b"feature/*;!x;refs/heads/Rel-*;Main;a**b*;**",
    "NAME:caf\u{e9}*;caf\u{e9}*;HARD:caf".as_bytes(),
    b"HARD:\\p{name=/x/};\\P{gc:/L/}+",
];

/// `n` entries, and one of `len` characters.
fn long_lists() -> Vec<Vec<u8>> {
    let many = |e: &str| vec![e; 34].join(";").into_bytes();
    vec![
        many("HARD:ab"),
        many("NAME:x*"),
        many("main"),
        format!("HARD:{};WARN:{}", "a".repeat(200), "a".repeat(201)).into_bytes(),
        format!("{};{}", "\u{e9}".repeat(200), "\u{e9}".repeat(201)).into_bytes(),
        format!("NAME:{};NAME:{}", "a".repeat(200), "a".repeat(201)).into_bytes(),
    ]
}

const SUBJECTS: &[&[u8]] = &[
    b"",
    b"foo bar 1",
    b"id.key",
    b"x;y",
    b"feature/ab",
    b"feature/a/b",
    b"rel-1",
    b"main",
    b"a/b/cb",
    b"prod",
    b"my-production-db",
    "caf\u{e9}s".as_bytes(),
    b"caf\xe9",
    b"ab\n",
];

#[test]
fn lists_and_patterns_match_perl() {
    let t = Tmp::new("rules");
    let root = plugin(&t.0.join("p"), false);
    let long = long_lists();
    let lists: Vec<&[u8]> = LISTS
        .iter()
        .copied()
        .chain(long.iter().map(|l| &l[..]))
        .chain([&b""[..], b"${user_config.x}"])
        .collect();
    let mut calls = Vec::new();
    for v in NUMBERS.iter().chain(WORDS) {
        calls.push(call("decimal", &[v]));
    }
    for s in SUBJECTS {
        calls.push(call("secret_extra", &[&b"NAME:x\\X3By"[..], s]));
    }
    for v in &lists {
        calls.push(call("list", &[v]));
        for s in SUBJECTS {
            calls.push(call("secret_extra", &[v, s]));
            calls.push(call("protected", &[v, s]));
            // as patterns, a brace that is no count, a `.` and a character beyond ASCII are Perl's
            if !v.starts_with(b"${") && v.is_ascii() && !v.contains(&b'.') {
                calls.push(call("prod", &[&root[..], b"false", v, s]));
            }
        }
    }
    let reads: [Option<&[u8]>; 5] = [None, Some(b"x"), Some(b" Allow "), Some(b"true"), Some(b"")];
    for v in reads {
        let v = v.map(<[u8]>::to_vec);
        let root = Some(root.clone());
        calls.push(("prod", vec![root, v, None, Some(b"a-prod-b".to_vec())]));
    }
    // no spec at all, a spec without prod_classes, and classes of odd shapes
    let odd = t.0.join("odd");
    let sp = join(&odd, b"assets/handoff-spec.json");
    let odd = odd.as_os_str().as_bytes();
    calls.push(call("prod", &[odd, b"true", b"x", b"a prod b"]));
    for spec in [
        &b"{}"[..],
        br#"{"prod_classes":[]}"#,
        br#"{"prod_classes":[{"id":"a","re":"("},{"id":"b","re":"x"},{"re":"x"},3,{"id":5,"re":true}]}"#,
        br#"{"prod_classes":{"id":"a"}}"#,
    ] {
        calls.push(call("write_atomic", &[&sp[..], spec]));
        calls.push(call("prod", &[odd, b"true", b"x", b"a prod x true"]));
    }
    let globs: &[&[u8]] = &[
        b"",
        b"*",
        b"**",
        b"***",
        b"?",
        b"a*b*c",
        b"a**b",
        b"a*b**c",
        b"*?*",
        b"x*?",
        b"f*r/**",
        b"a.b+c",
        "\u{e9}*".as_bytes(),
        b"\xe9*",
        b"*\n",
    ];
    let subjects: &[&[u8]] = &[
        b"",
        b"a",
        b"abc",
        b"aXbYbZc",
        b"a/b/c",
        b"abbcbc",
        b"for/x/y",
        b"a.b+c",
        b"axb+c",
        b"xy",
        b"x/",
        "\u{e9}x".as_bytes(),
        b"\xe9x",
        b"a\n",
    ];
    for g in globs {
        for f in [&b""[..], b"**"] {
            for s in subjects {
                calls.push(call("glob", &[g, f, s]));
            }
        }
    }
    let tickets: [Option<&[u8]>; 9] = [
        None,
        Some(b""),
        Some(b"[a-z]+-([0-9]+)"),
        Some(b"x?(JIRA)"),
        Some(b"^feature/([a-z./]*)"),
        Some(b"[A-Z][A-Z0-9]+-[0-9]+"),
        Some(b"("),
        Some(b"(?{1})"),
        Some(b"[A-Za-z0-9]+"),
    ];
    for p in tickets {
        for s in [
            &b"feature/ABC-12-x"[..],
            b"abc-7",
            b"JIRA",
            b"feature/a..b",
            b"feature/a/b",
            b"-x",
            b"",
            "\u{e9}\u{e9}-AB-1".as_bytes(),
            b"\xe9 AB-1",
            &[b'a'; 300],
        ] {
            calls.push(("ticket", vec![p.map(<[u8]>::to_vec), Some(s.to_vec())]));
        }
    }
    let far = [&b"x".repeat(250)[..], b"ABC-1234567"].concat();
    calls.push(("ticket", vec![None, Some(far)]));
    let home = t.0.as_os_str().to_owned();
    let tree = || {
        let _ = std::fs::remove_dir_all(t.0.join("odd"));
    };
    let out = same_env(&calls, &[("HOME", &home)], &t.0, &tree);
    assert!(!out.iter().any(|l| l.contains("unsupported")));
}

/// Patterns of every kind, one a line: this helper may not support a pattern Perl takes, and must
/// then say so (ruling: never as Perl's refusal, never as an answer).
const PATTERNS: &str = r"a{3,2}
\x{zz}
\x{}
\o{9}
\o{}
\N{U+zz}
\N{U+}
\N{U+41}
\N{}
[\N]
[\N{SPACE}]
\C
\K
\G
\X
\b{wb}
\B{gcb}
\b{foo}
(?|a|b)
(?(1)a|b)
(a)(?1)
(?R)
(?q)
(?n:a)
(?a:a)
(?aa:a)
(?^:a)
(?^-i:a)
(?i-:a)
(?-i-m:a)
(?<1a>x)
(?<a>x)\k<b>
(?<a>x)\k{a}
(?<a>x)\k'a'
\k
\ka
\g{1}
(a)\g1
(a)\g{-1}
(a)\g{-2}
\g
\1
(a)\2
\10
\8
a**
a{,3}
a{1}{2}
a{1}+
a{1}?
a+++
+a
(?=a)*
^*
$*
\b*
(?:)*
()
[a-\d]
[\d-z]
[[:foo:]]
[[.a.]]
[[=a=]]
[[:alpha:]
[]
[]a]
[^]
[z-a]
[\w-a]
\p
\p{
\p{}
\p{Foo}
\p{IsFoo}
\pZ
\p{L}
\p{Script=Greek}
\p{Greek}
\p1
\c
\cA
\c{
(?#abc
(?#abc)x
(?
(?i
(?i)a
(?<n
(?<n>
(?P<n>a)(?P=n)
(?P<n>a)(?P>n)
(?'n'a)
(?<=a+)b
(?<=a|bc)d
(?<=a{1,300})d
(?<!a*)b
\
a{65534}
a{65535}
a{0,65535}
{
{}
{1}
a{1
a{ 1 }
a{1, 2}
a|*
(|a)
(*
(*FAIL)
|
x{0}
[a-z-9]
[a-c-e]
\E
\u
\y
\z
\Z
\A
\h
\R
\v
[\R]
[\X]
[\b]
[\B]
\e
\07
\08
\777
\400
\x
\xg
[\x]
(?:a
a)
((((((((((a))))))))))\10
\p{^L}
\P{^L}
\p{ L }
@foo
a{2}b
[a-c]+x
(a|b)c
$foo
a$b
(?x: a # c)
(?x: a )
(?<=\X)a
(?!)
(?>a|b)
(?{1})
(??{1})
\p{name=/x/}
\P{gc:/L/}
\p{gc=L}
x\\p{a=/b/}";

#[test]
fn a_pattern_is_never_called_invalid_when_perl_takes_it() {
    let t = Tmp::new("patterns");
    let mut calls: Vec<Call> = PATTERNS.lines().map(|p| call("pattern", &[p])).collect();
    calls.push(call("pattern", &["caf\u{e9}\\c\u{e9}"]));
    calls.push(call("pattern", &["x".repeat(201)]));
    calls.push(call("pattern", &["(".repeat(99) + &")".repeat(99)]));
    let home = t.0.as_os_str().to_owned();
    let (n, p) = both(&calls, &[("HOME", &home)], &t.0, &none);
    let says = |l: &str, w: &[u8]| {
        let hex: String = w.iter().map(|b| format!("{b:02x}")).collect();
        l.contains(&format!("\"b:{hex}\""))
    };
    let (mut ok, mut open, mut bad) = (0, 0, Vec::new());
    for i in 0..calls.len() {
        if says(&n[i], b"unsupported") {
            open += 1;
        } else if n[i] != p[i] {
            bad.push(differs(&calls[i], &n[i], &p[i]));
        } else if says(&n[i], b"ok") {
            ok += 1;
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // most lines are here for what the list leaves to Perl (src/rx/listed.rs)
    assert!(ok > 2 && open > 60, "{ok} ok, {open} unsupported");
}

#[test]
fn consent_and_plugin_loads_match_perl() {
    let t = Tmp::new("load");
    let b = brand();
    let at = |rel: &str| join(&t.0, rel.as_bytes());
    let marked = plugin(&t.0.join("marked"), true);
    let shipped = plugin(&t.0.join("shipped"), false);
    // whose settings.json: home/.claude's own, a copy, links to the folder and to the file
    put(&at("home/.claude/settings.json"), b"{}");
    put(&at("copy/settings.json"), b"{}");
    put(&at("hard/x"), b"");
    std::fs::hard_link(
        t.0.join("home/.claude/settings.json"),
        t.0.join("hard/settings.json"),
    )
    .unwrap();
    put(&at("soft/x"), b"");
    let sym = |to: &str, at: &str| std::os::unix::fs::symlink(t.0.join(to), t.0.join(at)).unwrap();
    sym("home/.claude/settings.json", "soft/settings.json");
    sym("home/.claude", "same");
    std::fs::create_dir_all(t.0.join("dirfile/settings.json")).unwrap();
    // marketplaces: a folder one, a file one, one by its install location, two that overlap
    for d in [
        "mk/dir/plug",
        "mk/file/.claude-plugin",
        "mk/loc",
        "mk/two",
        "mk/none",
    ] {
        std::fs::create_dir_all(t.0.join(d)).unwrap();
    }
    let s = |p: &str| String::from_utf8(at(p)).unwrap();
    let known = format!(
        r#"{{"dirm":{{"source":{{"source":"directory","path":"{}"}}}},"filem":{{"source":{{"source":"file","path":"{}/marketplace.json"}}}},
"locm":{{"installLocation":"{}/","source":{{"source":"github"}}}},"twoa":{{"installLocation":"{}"}},"twob":{{"installLocation":"{}"}},
"noinst":{{"installLocation":"{}"}},"bad/name":{{"installLocation":"{}"}},"rel":{{"installLocation":"mk"}},"list":[1],"ref":{{"installLocation":["{}"]}}}}"#,
        s("mk/dir"),
        s("mk/file/.claude-plugin"),
        s("mk/loc"),
        s("mk/two"),
        s("mk/two"),
        s("mk/none"),
        s("mk/none"),
        s("mk/none"),
    );
    let installed = format!(
        "{{\"plugins\":{{\"{b}@dirm\": [ {{\"a\":1}}], \"{b}@filem\":[{{}}],\"{b}@locm\"\n:\t[\n{{}}],\"{b}@twoa\":[{{}}],\"{b}@twob\":[{{}}],\
         \"{b}@old.one\":[{{}}],\"{b}@old.one\":[{{}}],\"{b}@amb-a\":[{{}}],\"{b}@amb.a\":[{{}}],\"{b}@empty\":[],\"x\\\"{b}@quoted\":[{{}}],\"{b}@inline\":[{{}}]}}}}"
    );
    for cfg in ["home/.claude", "copy"] {
        put(
            &at(&format!("{cfg}/plugins/known_marketplaces.json")),
            known.as_bytes(),
        );
        put(
            &at(&format!("{cfg}/plugins/installed_plugins.json")),
            installed.as_bytes(),
        );
    }
    let roots: Vec<Vec<u8>> = vec![
        at(&format!("x/plugins/cache/mkt/{b}/1.0")),
        at(&format!("x/plugins/cache/mkt/{b}/1.0/")),
        at("x/plugins/cache/mkt/other/1.0"),
        format!("/plugins/cache/m/{b}/v").into_bytes(),
        format!("/cache/m/{b}/v").into_bytes(),
        at(&format!("x/plugins/synced/k/{b}")),
        at(&format!("x/plugins/synced/k/{b}~g12")),
        at(&format!("x/plugins/synced/k/{b}~g")),
        at(&format!("x/plugins/synced/k/{b}~g1x")),
        at("mk/dir"),
        at("mk/dir/plug"),
        at("mk/dir/gone/deep"),
        at("mk/dirx"),
        at("mk/file"),
        at("mk/loc"),
        at("mk/two"),
        at("mk/none"),
        at("home/.claude/plugins/data"),
        at("home/.claude/plugins"),
        at("elsewhere"),
        b"rel/path".to_vec(),
        b"".to_vec(),
    ];
    let mut calls = vec![call("account_home", &[""; 0])];
    for root in [&marked, &shipped] {
        calls.push(call("consent", &[root]));
        calls.push(call("options", &[root]));
        calls.push(("load_source", vec![Some(root.clone()), None]));
    }
    for r in &roots {
        calls.push(call("load_source", &[&marked, r]));
    }
    let home = t.0.join("home").into_os_string();
    let dirs: Vec<Option<Vec<u8>>> = [
        "copy",
        "hard",
        "soft",
        "same",
        "dirfile",
        "none",
        "home/.claude",
        "home/.claude/",
    ]
    .iter()
    .map(|d| Some(at(d)))
    .chain([
        None,
        Some(b"".to_vec()),
        Some(b"0".to_vec()),
        Some(b"~/.claude".to_vec()),
    ])
    .collect();
    let mut kinds = String::new();
    for cd in &dirs {
        for data in [
            None,
            Some(format!("/z/data/{b}-inline")),
            Some(format!("/z/data/{b}-old-one//")),
            Some(format!("/z/data/{b}-amb-a")),
            Some(format!("/z/data/{b}-gone")),
            Some("/z/data/".into()),
        ] {
            // the data folder's name matters for the first two settings folders alone
            if data.is_some() && ![Some(at("copy")), None].contains(cd) {
                continue;
            }
            let mut env = vec![("HOME", home.as_os_str())];
            env.extend(
                cd.as_ref()
                    .map(|c| ("CLAUDE_CONFIG_DIR", OsStr::from_bytes(c))),
            );
            env.extend(data.as_ref().map(|d| ("CLAUDE_PLUGIN_DATA", OsStr::new(d))));
            kinds += &same_env(&calls, &env, &t.0, &none).concat();
        }
    }
    for k in ["cache", "synced", "marketplace", "config", "inline"] {
        let hex: String = k.bytes().map(|b| format!("{b:02x}")).collect();
        assert!(kinds.contains(&format!("\"kind\":\"b:{hex}\"")), "no {k}");
    }
    // the root and the plugin's own key in the environment
    for r in roots.iter().step_by(4).chain([&marked]) {
        let env = [
            ("HOME", home.as_os_str()),
            ("CLAUDE_PLUGIN_ROOT", OsStr::from_bytes(r)),
        ];
        same_env(&calls[..7], &env, &t.0, &none);
    }
}

/// known_marketplaces.json that is not UTF-8 as a whole names the folder that Perl reads there: raw bytes
/// beside an escape are characters of their own.
#[test]
fn a_marketplace_file_that_is_not_utf8_reads_as_perls() {
    let t = Tmp::new("mkt-bytes");
    let b = brand();
    let at = |rel: &str| join(&t.0, rel.as_bytes());
    let marked = plugin(&t.0.join("marked"), true);
    // the name as it is written, and as Perl reads it
    let written = "mk/caf\u{e9}\u{2603}";
    let read = "mk/caf\u{c3}\u{a9}\u{2603}";
    for d in [written, read] {
        std::fs::create_dir_all(t.0.join(d)).unwrap();
    }
    let place = at("mk/caf\u{e9}\\u2603");
    for (cfg, more) in [("whole", &b""[..]), ("broken", b"\xff")] {
        let known = [
            &b"{\"x"[..],
            more,
            b"\":1,\"mkt\":{\"installLocation\":\"",
            &place,
            b"\"}}",
        ];
        put(
            &at(&format!("{cfg}/plugins/known_marketplaces.json")),
            &known.concat(),
        );
        put(
            &at(&format!("{cfg}/plugins/installed_plugins.json")),
            format!("{{\"plugins\":{{\"{b}@mkt\":[{{}}]}}}}").as_bytes(),
        );
        let home = t.0.join("home").into_os_string();
        let dir = t.0.join(cfg).into_os_string();
        let env = [
            ("HOME", home.as_os_str()),
            ("CLAUDE_CONFIG_DIR", dir.as_os_str()),
        ];
        let calls = [written, read].map(|d| call("load_source", &[&marked, &at(d)]));
        let out = same_env(&calls, &env, &t.0, &none);
        let hex: String = "marketplace".bytes().map(|b| format!("{b:02x}")).collect();
        let found: Vec<bool> = out.iter().map(|o| o.contains(&hex)).collect();
        assert_eq!(found, [cfg == "whole", cfg == "broken"], "{cfg}: {out:?}");
    }
}

/// xorshift: the same choices on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }

    fn pick<'a>(&mut self, l: &[&'a [u8]]) -> &'a [u8] {
        l[self.next(l.len())]
    }
}

/// A JSON string of these bytes, raw but for what must be escaped.
fn json_str(b: &[u8]) -> Vec<u8> {
    let mut out = vec![b'"'];
    for &c in b {
        match c {
            b'"' | b'\\' => out.extend([b'\\', c]),
            0..=0x1f => out.extend(format!("\\u{c:04x}").bytes()),
            _ => out.push(c),
        }
    }
    out.push(b'"');
    out
}

/// JSON values that are no plain string.
const JSON: &[&[u8]] = &[
    b"true",
    b"false",
    b"null",
    b"0",
    b"1",
    b"30",
    b"3.5",
    b"-2",
    b"1e3",
    b"1e400",
    b"12345678901234567890",
    b"\"\"",
    b"\"\\u0074rue\"",
    b"\"caf\\u00e9\"",
    b"\"\\ud800\"",
    b"\"on\"",
    b"[]",
    b"[\"a\",\"b;c\"]",
    b"[1,2.5]",
    b"[\"HARD:x\",\"caf\\u00e9\",\"caf\xc3\xa9\"]",
    b"[\"a\",null]",
    b"[true]",
    b"[[1]]",
    b"{}",
    b"{\"a\":1}",
];

/// Values of ticket_pattern: patterns that run here, and what Perl refuses or takes for unset.
const TICKETS: &[&[u8]] = &[
    b"[A-Z][A-Z0-9]+-[0-9]+",
    b"^[A-Z]+-[0-9]+\\z",
    b"([a-z]+)/x",
    b"(?:fix|feat)/([A-Z]{2,5}-[0-9]+)",
    b"a;b; c ;;",
    b"12",
    b" ",
    b"",
    b"(",
    b"+7",
    b"a**b*;**",
    b"(?{1})",
    b"HARD:\\p{name=/x/};\\P{gc:/L/}+",
    b"${user_config.x}",
];

struct Keys(Vec<(String, String)>);

impl Keys {
    /// The settings keys and their types, as both sides list them.
    fn load(t: &Tmp) -> Keys {
        let out = same_env(
            &[call("keys", &[""; 0])],
            &[("HOME", t.0.as_os_str())],
            &t.0,
            &none,
        );
        let text = |hex: &str| -> String {
            let b: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            String::from_utf8(b).unwrap()
        };
        let keys: Vec<(String, String)> = out[0]
            .split("\"b:")
            .skip(1)
            .map(|p| {
                let row = text(p.split('"').next().unwrap());
                let (k, kind) = row.split_once(' ').unwrap();
                (k.to_string(), kind.to_string())
            })
            .collect();
        assert!(keys.len() > 40);
        Keys(keys)
    }

    /// A value for a key: mostly of its own kind.
    fn value(&self, rng: &mut Rng, i: usize) -> Vec<u8> {
        let of = if rng.next(5) == 0 {
            [NUMBERS, WORDS, DIRS, LISTS][rng.next(4)]
        } else {
            match self.0[i].1.as_str() {
                "num" => NUMBERS,
                "dir" | "file" => DIRS,
                "bool" => WORDS,
                _ if self.0[i].0.ends_with('s') || self.0[i].0.contains("pattern") => LISTS,
                _ => WORDS,
            }
        };
        // what the list leaves to Perl has tests of its own
        let of = match self.0[i].0.as_str() {
            "ticket_pattern" => TICKETS,
            _ => of,
        };
        rng.pick(of).to_vec()
    }
}

/// settings::resolve over every key and every set of sources at once: each run sets a random part
/// of the environment, each call a random part of the flags and of the settings file.
#[test]
fn resolve_matches_perl_for_every_key_and_source() {
    let t = Tmp::new("resolve");
    let marked = plugin(&t.0.join("marked"), true);
    let shipped = plugin(&t.0.join("shipped"), false);
    let keys = Keys::load(&t);
    let b = brand();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut seen = vec![0u8; keys.0.len()];
    let home = t.0.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::create_dir_all(t.0.join("other")).unwrap();
    for run in 0..20 {
        // no other folder; another one; and the same folder under another name
        let cfg = match run % 4 {
            0 | 1 => None,
            2 => Some(t.0.join("other")),
            _ => Some(home.join(".claude/../.claude")),
        };
        let root = if run % 7 == 6 { &shipped } else { &marked };
        let file = join(
            cfg.as_deref().unwrap_or(&home.join(".claude")),
            b"settings.json",
        );
        let mut env: Vec<(String, OsString)> = vec![("HOME".into(), home.clone().into())];
        env.extend(cfg.map(|c| ("CLAUDE_CONFIG_DIR".to_string(), c.into())));
        let mut in_env = vec![false; keys.0.len()];
        for (i, (k, _)) in keys.0.iter().enumerate() {
            // the first runs have no environment at all
            if run >= 4 && rng.next(2) == 0 {
                in_env[i] = true;
                let v = OsString::from_vec(keys.value(&mut rng, i));
                env.push((format!("CLAUDE_PLUGIN_OPTION_{}", k.to_uppercase()), v));
            }
        }
        let mut calls = Vec::new();
        for n in 0..36 {
            let mut json = format!("{{\"pluginConfigs\":{{\"{b}@m\":{{\"options\":{{").into_bytes();
            let mut args = vec![root.clone()];
            let mut first = true;
            for (i, (k, _)) in keys.0.iter().enumerate() {
                let (flag, saved) = (rng.next(2) == 0, rng.next(2) == 0);
                seen[i] |=
                    1 << (usize::from(flag) * 4 + usize::from(in_env[i]) * 2 + usize::from(saved));
                if flag {
                    args.push(k.replace('_', "-").into_bytes());
                    args.push(keys.value(&mut rng, i));
                }
                if saved {
                    let raw = (rng.next(3) == 0).then(|| rng.pick(JSON).to_vec());
                    // as in Keys::value: a `.`, a byte or a surrogate that JSON's escape gives is Perl's
                    let odd = |v: &Vec<u8>| {
                        k == "ticket_pattern"
                            && [&br#""caf\u"#[..], br#""\ud"#, b"3.5"]
                                .iter()
                                .any(|p| v.starts_with(p))
                    };
                    let v = raw
                        .filter(|v| !odd(v))
                        .unwrap_or_else(|| json_str(&keys.value(&mut rng, i)));
                    if !first {
                        json.push(b',');
                    }
                    first = false;
                    json.extend(format!("\"{k}\":").bytes());
                    json.extend(v);
                }
            }
            json.extend(b"}}");
            if n == 35 {
                // a second key for the plugin: no saved option counts
                json.extend(format!(",\"{b}@n\":{{}}").bytes());
            }
            json.extend(b"}}");
            calls.push(call("write_atomic", &[&file, &json]));
            calls.push(call("resolve", &args));
            calls.push(call("resolve", &[root]));
            // the file alone, and nothing but the environment
            if n % 9 == 8 {
                calls.push(call("write_atomic", &[&file[..], b"{}"]));
                calls.push(call("resolve", &args));
                calls.push(call("resolve", &[root]));
            }
        }
        let env: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (&k[..], &v[..])).collect();
        let out = same_env(&calls, &env, &t.0, &none);
        assert!(!out.iter().any(|l| l.contains("\"unsupported\"")));
    }
    for (i, (k, _)) in keys.0.iter().enumerate() {
        assert_eq!(seen[i], 0xff, "{k}: a set of sources never ran");
    }
}

/// The settings file in every shape, other manifests, and the flags' short forms.
#[test]
fn settings_files_and_manifests_match_perl() {
    let t = Tmp::new("files2");
    let root = plugin(&t.0.join("p"), true);
    let b = brand();
    let home = t.0.join("home");
    let file = join(&home, b".claude/settings.json");
    let mut calls = vec![call("options", &[&root]), call("resolve", &[&root])];
    let shapes = [
        String::new(),
        "{".into(),
        "[]".into(),
        "null".into(),
        "{}".into(),
        r#"{"pluginConfigs":[]}"#.into(),
        r#"{"pluginConfigs":{}}"#.into(),
        format!(r#"{{"pluginConfigs":{{"{b}":{{"options":{{"watcher":"off"}}}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a":{{"options":{{"watcher":"off"}}}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a@b":{{"options":{{"watcher":false}}}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a":{{"options":[1]}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a":{{}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a":3}}}}"#),
        format!(
            r#"{{"pluginConfigs":{{"{b}@b":{{}},"{b}@a":{{"options":{{"watcher":"off"}}}}}}}}"#
        ),
        format!(
            r#"{{"pluginConfigs":{{"{b}@a":{{"options":{{"watcher":"on"}}}},"{b}@a":{{"options":{{"watcher":"off"}}}}}}}}"#
        ),
        format!(
            r#"{{"pluginConfigs":{{"{b}@inline":{{"options":{{"watcher":"off"}}}},"{b}@a":{{"options":{{"watcher":"shadow"}}}}}}}}"#
        ),
        format!(r#"{{"pluginConfigs":{{"{b}x@a":{{}},"@a":{{}},"":{{}},"x@{b}":{{}}}}}}"#),
        format!(
            r#"{{"pluginConfigs":{{"{b}@caf\u00e9":{{"options":{{"log_dir":"/caf\u00e9"}}}}}}}}"#
        ),
    ];
    for s in &shapes {
        calls.push(call("write_atomic", &[&file[..], s.as_bytes()]));
        calls.push(call("options", &[&root]));
        calls.push(call("resolve", &[&root]));
    }
    for (flag, v) in [
        ("root", "/r"),
        ("log-dir", "~/l"),
        ("log_dir", "~/l"),
        ("disposable-root", "/d"),
        ("keep-days", "3"),
        ("quota-mb", "4"),
        ("repo-roots", "/x"),
        ("queue-cmd", "x"),
        ("prod-patterns", "x"),
        ("stage", "x"),
        ("triggers", "${user_config.x}"),
    ] {
        calls.push(call("resolve", &[&root[..], flag.as_bytes(), v.as_bytes()]));
    }
    // a manifest with no default for some keys, and with defaults of other types
    let m = join(&t.0, b"p/.claude-plugin/plugin.json");
    for text in [
        "{}".to_string(),
        r#"{"name":"x","userConfig":{"triggers":{"default":5},"watcher":{"default":true},"idle_compact":{"default":"off"},"resume_proceed":{"default":"false"},"keep_warm_hours":{"default":"x"},"handoff_root":{"default":"~/.local/state"},"idle_handoff_turn":{},"disposable_root":{"default":""}}}"#.into(),
        manifest(),
    ] {
        calls.push(call("write_atomic", &[&m[..], text.as_bytes()]));
        for v in ["", " ", "off", "confirm"] {
            let mut a = vec![&root[..]];
            for k in ["idle-compact", "idle-handoff-turn", "resume-proceed", "restart-on-update", "idle-handoff-near-limit"] {
                a.extend([k.as_bytes(), v.as_bytes()]);
            }
            calls.push(call("resolve", &a));
        }
        calls.push(call("paths", &[&root]));
    }
    let inline = t.0.join("p");
    for pr in [None, Some(inline.as_os_str()), Some(OsStr::new("rel"))] {
        let mut env = vec![("HOME", home.as_os_str())];
        env.extend(pr.map(|p| ("CLAUDE_PLUGIN_ROOT", p)));
        let tree = || {
            let _ = std::fs::remove_dir_all(&home);
            plugin(&t.0.join("p"), true);
        };
        same_env(&calls, &env, &t.0, &tree);
    }
    // a folder where the file should be, and one nobody may read
    let env = [("HOME", home.as_os_str())];
    let few = [call("options", &[&root]), call("resolve", &[&root])];
    let at = home.join(".claude/settings.json");
    let folder = || {
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&at).unwrap();
    };
    same_env(&few, &env, &t.0, &folder);
    let locked = || {
        let _ = std::fs::remove_dir_all(&home);
        put(&file, b"{}");
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o000)).unwrap();
    };
    same_env(&few, &env, &t.0, &locked);
}

/// PF-8: a flag that starts with `${` counts as not given, whatever follows; the environment and
/// the file keep Perl's narrower rule (compared above).
#[test]
fn an_unfilled_flag_is_no_flag() {
    let t = Tmp::new("pf8");
    let root = plugin(&t.0.join("p"), true);
    let home = t.0.as_os_str().to_owned();
    let a: [&[u8]; 5] = [&root, b"log-dir", b"${HOME}", b"queue-cmd", b"${X}"];
    let calls = [call("resolve", &[&root]), call("resolve", &a)];
    let lines: String = calls.iter().map(|(f, a)| line(0, f, a)).collect();
    let n = native(&lines, &[("HOME", &home)], &t.0);
    assert_eq!(n[0], n[1]);
}

// ------------------------------------------------------------------ paths, roots, git

#[test]
fn paths_match_perl() {
    let t = Tmp::new("paths");
    let root = plugin(&t.0.join("p"), true);
    let b = brand();
    let h = |rel: &str| t.0.join(rel);
    // the old folders there; the state folder a link to the old one; nothing
    std::fs::create_dir_all(h("old/.claude/handoffs")).unwrap();
    std::fs::create_dir_all(h("old/.claude/trash-staging")).unwrap();
    std::fs::create_dir_all(h("ln/.claude/handoffs")).unwrap();
    let state = format!("ln/.local/state/{b}");
    std::fs::create_dir_all(h(&state)).unwrap();
    std::os::unix::fs::symlink(h("ln/.claude/handoffs"), h(&state).join("handoffs")).unwrap();
    std::fs::create_dir_all(h("new")).unwrap();
    let def = format!("~/.local/state/{b}/handoffs");
    let disp = format!("~/.local/state/{b}/disposable");
    let own = [
        "~/.claude/handoffs",
        "/tmp/x/../y",
        "rel",
        "C:/x",
        "~",
        "~/.claude/trash-staging",
        &def,
        &disp,
        "/",
    ];
    let mut calls = vec![call("paths", &[&root])];
    for v in own {
        for flags in [
            vec!["root", v],
            vec!["disposable-root", v],
            vec!["log-dir", v],
            vec!["root", v, "log-dir", "/w", "disposable-root", "rel"],
        ] {
            let mut a = vec![&root[..]];
            a.extend(flags.iter().map(|f| f.as_bytes()));
            calls.push(call("paths", &a));
        }
    }
    let homes = [
        h("old").into_os_string(),
        h("ln").into_os_string(),
        h("new").into_os_string(),
        "".into(),
        "/".into(),
        "relhome".into(),
    ];
    let xdg = h("old/.local/state").into_os_string();
    for home in &homes {
        for x in [
            None,
            Some(OsStr::new("")),
            Some(OsStr::new("rel")),
            Some(OsStr::new("/x//y")),
            Some(xdg.as_os_str()),
        ] {
            let mut env = vec![("HOME", home.as_os_str())];
            env.extend(x.map(|x| ("XDG_STATE_HOME", x)));
            same_env(&calls, &env, &t.0, &none);
        }
    }
    let env = [
        ("HOME", homes[0].as_os_str()),
        ("CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", OsStr::new(&def)),
        (
            "CLAUDE_PLUGIN_OPTION_LOG_DIR",
            OsStr::from_bytes(b"/l/\xff"),
        ),
    ];
    same_env(&calls, &env, &t.0, &none);
}

fn git(dir: &Path, args: &[&str]) {
    let o = common::quiet_git()
        .arg("-C")
        .arg(dir)
        .args(["-c", "init.defaultBranch=main", "-c", "user.name=t"])
        .args([
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// Work trees with every kind of ignore rule, and folders beside them; the paths to ask about.
fn trees(t: &Path) -> Vec<Vec<u8>> {
    let mut ask = Vec::new();
    let rules: [&[u8]; 12] = [
        b"",
        b"wlogs/\n",
        b"wlogs\n",
        b"wlogs/*\n!wlogs/*.jsonl\n",
        b"*\n",
        b"*\n!wlogs/\n",
        b"*/\n!wlogs/\n",
        b"!wlogs/\n",
        "caf\u{e9}/\n".as_bytes(),
        "!cafe\u{301}/\n*\n".as_bytes(),
        b"/deep/wlogs/\n",
        b":(top)x\n[ab]*/\n",
    ];
    for (i, r) in rules.iter().enumerate() {
        let wt = t.join(format!("wt{i}"));
        std::fs::create_dir_all(wt.join("made")).unwrap();
        git(&wt, &["init", "-q"]);
        put(&join(&wt, b".gitignore"), r);
        for rel in [
            &b"wlogs"[..],
            b"made",
            b"made/wlogs",
            b"deep/wlogs",
            "caf\u{e9}".as_bytes(),
            "cafe\u{301}".as_bytes(),
            "\u{43f}\u{440}\u{43e}\u{435}\u{43a}\u{442}".as_bytes(),
            "\u{3b1}".as_bytes(),
            b"no\xffutf",
            b":(top)x",
            b"abc",
            b".planning/x",
            b"x/.Planning",
            b".git/x",
            b".planningx",
        ] {
            ask.push(join(&wt, rel));
        }
        ask.push(join(t, format!("wt{i}").as_bytes()));
        ask.push(join(t, format!("wt{i}/").as_bytes()));
    }
    // an existing folder that git ignores, and one it brings back
    for (i, rel) in [(1, "wlogs"), (3, "wlogs"), (5, "wlogs"), (4, "wlogs")] {
        let wt = t.join(format!("wt{i}m"));
        std::fs::create_dir_all(wt.join(rel)).unwrap();
        git(&wt, &["init", "-q"]);
        put(&join(&wt, b".gitignore"), rules[i]);
        ask.push(join(&wt, rel.as_bytes()));
        ask.push(join(&wt, b"wlogs/sub/new"));
    }
    std::os::unix::fs::symlink(t.join("wt1"), t.join("link")).unwrap();
    std::fs::create_dir_all(t.join("fake/.git")).unwrap();
    std::fs::create_dir_all(t.join("plain")).unwrap();
    std::fs::create_dir_all(t.join("dangling")).unwrap();
    std::os::unix::fs::symlink(t.join("nowhere"), t.join("dangling/.git")).unwrap();
    put(&join(t, b"plain/file"), b"");
    for rel in [
        "link/wlogs",
        "fake/x",
        "plain",
        "plain/file/x",
        "plain/new",
        "dangling/x",
        "none",
    ] {
        ask.push(join(t, rel.as_bytes()));
    }
    ask
}

#[test]
fn roots_and_ignore_checks_match_perl() {
    let t = Tmp::new("roots");
    let root = plugin(&t.0.join("p"), true);
    let w = t.0.join("w");
    std::fs::create_dir_all(&w).unwrap();
    let ask = trees(&w);
    let mut calls: Vec<Call> = Vec::new();
    for p in &ask {
        calls.push(call("check_path", &[p]));
        calls.push(call("roots", &[&root[..], b"root", p]));
    }
    for ms in ["-5", "40", "60000"] {
        calls.push(call("check_path", &[&ask[0][..], ms.as_bytes()]));
        calls.push(call(
            "check_path",
            &[&join(&w, b"plain/new")[..], ms.as_bytes()],
        ));
    }
    calls.push(("check_path", vec![None]));
    for p in ["", "/", "rel/x", "~/x", "w/wt1/wlogs"] {
        calls.push(call("check_path", &[p]));
    }
    for (a, b) in [("rel", "/x"), ("~", "rel"), ("/x", "~/w/wt2/wlogs")] {
        let args = ["root", a, "log-dir", b, "disposable-root", b];
        let mut l = vec![&root[..]];
        l.extend(args.iter().map(|a| a.as_bytes()));
        calls.push(call("roots", &l));
    }
    let wt = join(&w, b"wt3");
    for paths in [
        vec![],
        vec!["./wlogs"],
        vec!["./wlogs/", "./made", "./x y"],
        vec!["../out"],
        vec![""],
    ] {
        let mut l = vec![&wt[..], b"2000"];
        l.extend(paths.iter().map(|p| p.as_bytes()));
        calls.push(call("git_forms", &l));
    }
    for (d, p) in [
        ("wt2", "wlogs"),
        ("wt2", "x"),
        ("plain", "x"),
        ("none", "x"),
        ("wt2", "../x"),
    ] {
        let d = join(&w, d.as_bytes());
        calls.push(call("git_check_ignore", &[&d[..], p.as_bytes(), b"2000"]));
    }
    let home = t.0.as_os_str().to_owned();
    let out = same_env(&calls, &[("HOME", &home)], &t.0, &none).concat();
    for r in [
        "root-in-git",
        "root-in-planning",
        "root-unchecked",
        "root-unset",
        "root-invalid",
    ] {
        let hex: String = r.bytes().map(|b| format!("{b:02x}")).collect();
        assert!(out.contains(&hex), "no {r}");
    }
    assert!(out.contains("\"ignored\":\"n:1\""));
    // no git on PATH at all
    let mut few = calls[..40].to_vec();
    few.push(call("git_available", &[""; 0]));
    few.push(call("git_where", &[&wt[..], b"2000"]));
    few.push(call("git_where", &[&b"/none"[..], b"2000"]));
    let perl_dir = perl_only(&t.0);
    let env = [("HOME", home.as_os_str()), ("PATH", perl_dir.as_os_str())];
    same_env(&few, &env, &t.0, &none);
}

/// A PATH folder with perl and no git.
fn perl_only(t: &Path) -> PathBuf {
    let d = t.join("perl-bin");
    std::fs::create_dir_all(&d).unwrap();
    std::os::unix::fs::symlink("/usr/bin/perl", d.join("perl")).unwrap();
    d
}

#[test]
fn git_where_matches_perl() {
    let t = Tmp::new("where");
    let w = &t.0;
    let repo = |name: &str| {
        let d = w.join(name);
        std::fs::create_dir_all(d.join("sub/deep")).unwrap();
        git(&d, &["init", "-q"]);
        d
    };
    let commit = |d: &Path| git(d, &["commit", "-q", "--allow-empty", "-m", "x"]);
    commit(&repo("one"));
    repo("unborn");
    let d = repo("detached");
    commit(&d);
    git(&d, &["checkout", "-q", "--detach"]);
    let d = repo("caf\u{e9} x");
    commit(&d);
    git(&d, &["checkout", "-q", "-b", "feature/\u{e9}-1"]);
    git(
        &w.join("one"),
        &["worktree", "add", "-q", "-b", "side", "../tree"],
    );
    let bare = w.join("bare.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "-q", "--bare"]);
    std::fs::create_dir_all(w.join("plain")).unwrap();
    put(&join(w, b"file"), b"");
    std::os::unix::fs::symlink(w.join("one/sub"), w.join("ln")).unwrap();
    let mut calls: Vec<Call> = [
        "one",
        "one/sub/deep",
        "one/.git",
        "unborn",
        "detached",
        "caf\u{e9} x",
        "caf\u{e9} x/sub",
        "tree",
        "bare.git",
        "plain",
        "file",
        "none",
        "ln",
    ]
    .iter()
    .map(|d| call("git_where", &[&join(w, d.as_bytes())[..], b"5000"]))
    .collect();
    calls.push(("git_where", vec![None, Some(b"5000".to_vec())]));
    calls.push(call("git_where", &["one", "5000"]));
    calls.push(call("git_where", &["", "5000"]));
    let home = w.as_os_str().to_owned();
    let out = same_env(&calls, &[("HOME", &home)], w, &none);
    assert!(out[0].contains("\"in_git\":\"n:1\""), "{}", out[0]);
    // a git that prints odd things: each is a program of its own on PATH
    for (i, script) in [
        "exit 128",
        "echo one; exit 1",
        "printf 'a\\nb\\nABCDEF0\\n'",
        "printf '/r/.git//\\n/r\\n0123456789abcdef\\nx\\n'; [ \"$3\" = symbolic-ref ] && exit 3",
        "case $4 in --path-format*) exit 129;; esac; printf '.git\\n/top\\n'",
        "case $4 in --path-format*) printf 'x\\n'; exit 129;; esac; printf '\\n\\n'",
        "printf 'a \\303\\251 \\n'",
        "printf '%s\\n' \"$GIT_OPTIONAL_LOCKS$LC_ALL\" \"$GIT_TERMINAL_PROMPT\"",
        "printf 'x\\0001\\0p/\\0./a\\0x\\0001\\0p/\\0./a/\\0'",
        "sleep 3",
    ]
    .iter()
    .enumerate()
    {
        let bin = w.join(format!("bin{i}"));
        let f = join(&bin, b"git");
        put(&f, format!("#!/bin/sh\n{script}\n").as_bytes());
        std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut path = bin.into_os_string();
        path.push(":/usr/bin:/bin");
        let one = join(w, b"one");
        let calls = [
            call("git_where", &[&one[..], b"400"]),
            call("git_check_ignore", &[&one[..], b"x", b"400"]),
            call("git_forms", &[&one[..], b"400", b"./a", b"./a/"]),
            call("git_forms", &[&one[..], b"400", b"./a"]),
            call("check_path", &[&join(w, b"one/new")[..], b"400"]),
        ];
        let env = [("HOME", home.as_os_str()), ("PATH", path.as_os_str())];
        same_env(&calls, &env, w, &none);
    }
}

// ------------------------------------------------------------------ the run context

const NOW: &str = "2026-10-21T14:05:12.345+03:00";
const CLAUDE: &str = "4242:Tue Oct 20 14:05:12 2026";
const SID: &[u8] = b"0b5e7a10-1111-4222-8333-444455556666";

/// HOME, a fixed clock and a fixed Claude Code process, then `more`.
fn fixed<'a>(home: &'a OsStr, more: &[(&'a str, &'a OsStr)]) -> Vec<(&'a str, &'a OsStr)> {
    let mut env = vec![
        ("HOME", home),
        ("STORE_TEST_NOW", OsStr::new(NOW)),
        ("STORE_TEST_CLAUDE_PID", OsStr::new(CLAUDE)),
        ("TZ", OsStr::new("Europe/Berlin")),
    ];
    env.extend(more);
    env
}

/// A call that takes a run context: the plugin's root, the session, its own arguments, flags.
fn ctx_call(
    f: &'static str,
    root: &[u8],
    sid: Option<&[u8]>,
    own: &[Option<&[u8]>],
    flags: &[&[u8]],
) -> Call {
    let mut a = vec![Some(root.to_vec()), sid.map(<[u8]>::to_vec)];
    a.extend(own.iter().map(|x| x.map(<[u8]>::to_vec)));
    a.push(Some(b"--".to_vec()));
    a.extend(flags.iter().map(|x| Some(x.to_vec())));
    (f, a)
}

/// `$HOME/.claude/settings.json` with these options of the plugin (JSON values).
fn set_options(home: &Path, options: &[(&str, &str)]) {
    let kv: Vec<String> = options
        .iter()
        .map(|(k, v)| format!("\"{k}\":{v}"))
        .collect();
    let json = format!(
        "{{\"pluginConfigs\":{{\"{}@m\":{{\"options\":{{{}}}}}}}}}",
        brand(),
        kv.join(",")
    );
    put(&join(home, b".claude/settings.json"), json.as_bytes());
}

/// Removes what is at these places under a folder.
fn clear(dir: &Path, names: &[&str]) {
    for n in names {
        let p = dir.join(n);
        if p.is_dir() && !p.is_symlink() {
            std::fs::remove_dir_all(&p).unwrap();
        } else {
            let _ = std::fs::remove_file(&p);
        }
    }
}

#[test]
fn log_rows_and_appends_match_perl() {
    let t = Tmp::new("log");
    let root = plugin(&t.0.join("p"), false);
    let odd = join(&t.0, b"odd");
    let mut calls = vec![call(
        "write_atomic",
        &[
            &[&odd[..], b"/.claude-plugin/plugin.json"].concat()[..],
            br#"{"name":"x","version":[1,"\u00e9"]}"#,
        ],
    )];
    let fields: &[&str] = &[
        "[]",
        "{}",
        r#"["a",1,"b","x","c",null,"d",true,"e",false,"f",1.50,"g","1.50"]"#,
        // the envelope's keys again, and one key twice
        r#"["nonce","n","writer","postcompact-fallback","a",1,"a",2,"sid","other","ts",null]"#,
        r#"["list",[1,"x",{"z":1,"a":[]}],"deep",{"b":1,"a":"caf\u00e9"}]"#,
        r#"{"b":1,"a":2,"writer":"w","é":3,"Z":4,"_":5}"#,
        r#"["text","caf\u00e9 \u4e2d \ud83d\ude00 \u0001 \" \\ / \n tab\t"]"#,
        "[\"raw\",\"\\u00ff\",\"k\u{e9}y\",\"v\u{e9}\"]",
        r#"["big",123456789012345678901234567890,"neg",-0,"exp",1e3]"#,
    ];
    let envelopes = [
        "{}",
        r#"{"sid":"s","actor":"main","writer":"classic","pid":7,"cc_version":"2.1.3","turn_seq":4,"ts":"2026-01-01T00:00:00.000Z"}"#,
        r#"{"sid":"caf\u00e9","actor":"","writer":"","pid":"7","cc_version":null}"#,
    ];
    let file = join(&t.0, b"w/deep/rows.jsonl");
    for f in fields {
        for c in envelopes {
            for r in [&root, &odd] {
                calls.push(call(
                    "log_row",
                    &[&r[..], b"ev_x", f.as_bytes(), c.as_bytes()],
                ));
                calls.push(call(
                    "log_append",
                    &[&file[..], &r[..], b"ev_x", f.as_bytes(), c.as_bytes()],
                ));
            }
        }
    }
    calls.push(call("read", &[&file]));
    // the limit: the row's bytes, its newline included, are at most 4096
    let lines = join(&t.0, b"w/lines.jsonl");
    for n in [0, 1, 4094, 4095, 4096, 5000] {
        calls.push(call("log_line", &[&lines[..], &vec![b'x'; n]]));
        calls.push(call(
            "log_line",
            &[&lines[..], &[&vec![b'y'; n][..], b"\n\n"].concat()],
        ));
        calls.push(call(
            "log_append",
            &[
                &lines[..],
                &root,
                b"e",
                format!("[\"x\",\"{}\"]", "z".repeat(n)).as_bytes(),
                b"{}",
            ],
        ));
    }
    // a row of characters is counted in bytes
    for n in [1950, 1990, 2010, 2100] {
        let f = format!("[\"x\",\"{}\"]", "\u{e9}".repeat(n));
        calls.push(call(
            "log_append",
            &[&lines[..], &root, b"e", f.as_bytes(), b"{}"],
        ));
    }
    for l in [
        &b"a\nb"[..],
        b"\na",
        b"\n",
        b"a\r\n",
        b"\xff\xfe\n",
        b"a\0b",
        b"{\"ev\":1}",
    ] {
        calls.push(call("log_line", &[&lines[..], l]));
    }
    calls.push(call("read", &[&lines]));
    // folders that cannot be written, a folder in the file's place, a file in a folder's place, links
    for p in [
        "closed/x.jsonl",
        "closed/new/x.jsonl",
        "folder",
        "file/x.jsonl",
        "ln-file",
        "ln-dir/x.jsonl",
        "dangling",
        "dangling/x",
        "loop",
    ] {
        calls.push(call("log_line", &[&join(&t.0, p.as_bytes())[..], b"row"]));
    }
    for p in ["real.jsonl", "real-dir/x.jsonl", "nowhere"] {
        calls.push(call("read", &[&join(&t.0, p.as_bytes())]));
    }
    calls.push(call(
        "log_line",
        &[&join(&t.0, b"w/no\xffutf/x\xfe.jsonl")[..], b"row"],
    ));
    calls.push(call("read", &[&join(&t.0, b"w/no\xffutf/x\xfe.jsonl")]));
    let names = [
        "odd",
        "w",
        "closed",
        "folder",
        "file",
        "ln-file",
        "ln-dir",
        "dangling",
        "loop",
        "real.jsonl",
        "real-dir",
        "nowhere",
    ];
    let tree = || {
        let closed = t.0.join("closed");
        let mode = |m: u32| std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(m));
        let _ = mode(0o755);
        clear(&t.0, &names);
        for d in ["odd", "closed", "folder", "real-dir"] {
            std::fs::create_dir_all(t.0.join(d)).unwrap();
        }
        mode(0o555).unwrap();
        put(&join(&t.0, b"file"), b"");
        put(&join(&t.0, b"real.jsonl"), b"first\n");
        let sym = |to: &str, at: &str| std::os::unix::fs::symlink(to, t.0.join(at)).unwrap();
        sym("real.jsonl", "ln-file");
        sym("real-dir", "ln-dir");
        sym("nowhere", "dangling");
        sym("loop", "loop");
    };
    let home = t.0.as_os_str().to_owned();
    same_env(&calls, &fixed(&home, &[]), &t.0, &tree);
    std::fs::set_permissions(t.0.join("closed"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Rows of up to 4 KB from two helpers, a Perl and a native process each twice, at the same time in
/// one file: every line is one whole row and none is lost.
#[test]
fn rows_of_two_helpers_at_once_stay_whole() {
    const ROWS: usize = 150;
    let t = Tmp::new("both");
    let file = join(&t.0, b"w/rows.jsonl");
    let home = t.0.as_os_str().to_owned();
    std::thread::scope(|s| {
        for who in ["n0", "p1", "n2", "p3"] {
            let (file, home, cwd) = (&file, &home, &t.0);
            s.spawn(move || {
                let lines: String = (0..ROWS)
                    .map(|i| {
                        let size = [10, 700, 4000][i % 3];
                        let row = format!("{who} {i} {}.", who[..1].repeat(size));
                        line(i, "log_line", &[Some(file.clone()), Some(row.into_bytes())])
                    })
                    .collect();
                let env = [("HOME", home.as_os_str())];
                let run = if who.starts_with('n') { native } else { perl };
                let out = run(&lines, &env, cwd);
                assert_eq!(out.len(), ROWS);
                assert!(out.iter().all(|o| o.contains("\"v\"")), "{who}: {}", out[0]);
            });
        }
    });
    let text = std::fs::read_to_string(OsString::from_vec(file)).unwrap();
    let mut seen = std::collections::HashMap::new();
    for l in text.lines() {
        let mut f = l.split(' ');
        let (who, i, body) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
        assert!(f.next().is_none(), "{l}");
        let i: usize = i.parse().unwrap();
        assert_eq!(
            body,
            format!("{}.", who[..1].repeat([10, 700, 4000][i % 3]))
        );
        // each writer's rows are in its order
        let next = seen.entry(who.to_string()).or_insert(0);
        assert_eq!(*next, i, "{who}");
        *next += 1;
    }
    assert_eq!(seen.len(), 4);
    assert!(seen.values().all(|&n| n == ROWS), "{seen:?}");
}

#[test]
fn the_run_context_matches_perl() {
    let t = Tmp::new("rc");
    let root = plugin(&t.0.join("p"), true);
    let at = |p: &str| join(&t.0, p.as_bytes());
    let git = |d: &str| {
        let d = t.0.join(d);
        std::fs::create_dir_all(&d).unwrap();
        let st = common::quiet_git()
            .args(["init", "-q"])
            .current_dir(&d)
            .status()
            .unwrap();
        assert!(st.success());
    };
    git("wt");
    git("wt2");
    put(&at("wt2/.gitignore"), b"/ig/\n");
    std::fs::create_dir_all(t.0.join("wt2/ig")).unwrap();
    std::fs::create_dir_all(t.0.join("w1/.watch")).unwrap();
    put(
        &at("w1/.watch/version.json"),
        br#"{"lastVersion":"2.1.300-beta.1"}"#,
    );
    put(&at("w2/.watch/version.json"), br#"{"lastVersion":"2.1"}"#);
    put(
        &at("w3/.watch/version.json"),
        br#"{"lastVersion":["2.1.3"]}"#,
    );
    put(&at("w4/.watch/version.json"), br#"{"lastVersion":2.1}"#);
    put(&at("w5/.watch/version.json"), b"{");
    put(
        &at("w6/.watch/version.json"),
        b"{\"lastVersion\":\"2.1.3\\n\"}",
    );
    put(
        &at("caf\u{e9}/.watch/version.json"),
        br#"{"lastVersion":"10.20.30+x"}"#,
    );
    // the old default root, and the two forms of it that are refused
    for h in ["home-old", "home-git", "home-new"] {
        std::fs::create_dir_all(t.0.join(h).join(".claude")).unwrap();
    }
    put(&at("home-old/.claude/handoffs/x"), b"");
    put(&at("home-git/.claude/handoffs/x"), b"");
    git("home-git/.claude/handoffs");
    let flags: Vec<Vec<Vec<u8>>> = vec![
        vec![],
        vec![b"root".to_vec(), at("w1")],
        vec![b"root".to_vec(), at("w2")],
        vec![b"root".to_vec(), at("w3")],
        vec![b"root".to_vec(), at("w4")],
        vec![b"root".to_vec(), at("w5")],
        vec![b"root".to_vec(), at("w6")],
        vec![b"root".to_vec(), at("caf\u{e9}")],
        vec![b"root".to_vec(), join(&t.0, b"no\xffutf")],
        vec![b"root".to_vec(), at("wt/h")],
        vec![b"root".to_vec(), at("wt2/ig")],
        vec![b"root".to_vec(), at("x/.planning/h")],
        vec![b"root".to_vec(), b"relative".to_vec()],
        vec![b"log-dir".to_vec(), at("wt/l")],
        vec![b"log-dir".to_vec(), b"~/l".to_vec()],
        vec![
            b"root".to_vec(),
            at("w1"),
            b"log-dir".to_vec(),
            b"~".to_vec(),
        ],
        vec![b"disposable-root".to_vec(), at("wt/d")],
        vec![b"root".to_vec(), b"${user_config.handoff_root}".to_vec()],
    ];
    let mut calls = Vec::new();
    for sid in [
        Some(SID),
        None,
        Some(&b""[..]),
        Some("s\u{e9}".as_bytes()),
        Some(&b"\xff"[..]),
    ] {
        for f in &flags {
            let f: Vec<&[u8]> = f.iter().map(Vec::as_slice).collect();
            calls.push(ctx_call("rc", &root, sid, &[], &f));
        }
    }
    calls.push(call("exec_version", &[""; 0]));
    for (home, exec) in [
        ("home-new", None),
        ("home-old", Some("/x/versions/2.1.333")),
        ("home-git", Some("")),
        ("", Some("/x/2.1.3-rc.1/")),
    ] {
        let home = if home.is_empty() {
            OsString::new()
        } else {
            t.0.join(home).into_os_string()
        };
        let exec = exec.map(OsString::from);
        let more: Vec<(&str, &OsStr)> = exec
            .iter()
            .map(|e| ("CLAUDE_CODE_EXECPATH", e.as_os_str()))
            .collect();
        // the old root's git call takes the machine's time
        same_env(&calls, &fixed(&home, &more), &t.0, &none);
    }
    let home = t.0.join("home-new").into_os_string();
    let one = [call("exec_version", &[""; 0])];
    for e in [
        "2.1.3",
        "/a/2.1.3",
        "2.1",
        "2.1.3.4",
        "2.1.3x",
        "2.1.3-",
        "2.1.3-a_b",
        "2.1.3\n",
        "02.1.3",
        ".1.3",
        "2..3",
        "2.1.3+a-b.c",
        "claude",
        "/",
        "\u{661}.1.3",
    ] {
        same_env(
            &one,
            &fixed(&home, &[("CLAUDE_CODE_EXECPATH", OsStr::new(e))]),
            &t.0,
            &none,
        );
    }
}

#[test]
fn the_preambles_rows_match_perl() {
    let t = Tmp::new("preamble");
    let root = plugin(&t.0.join("p"), true);
    let at = |p: &str| join(&t.0, p.as_bytes());
    for d in ["wt", "wt2/ig", "home"] {
        std::fs::create_dir_all(t.0.join(d)).unwrap();
    }
    for d in ["wt", "wt2"] {
        let st = common::quiet_git()
            .args(["init", "-q"])
            .current_dir(t.0.join(d))
            .status()
            .unwrap();
        assert!(st.success());
    }
    put(&at("wt2/.gitignore"), b"/ig/\n");
    let home = t.0.join("home").into_os_string();
    let two = format!(
        r#"{{"pluginConfigs":{{"{0}@a":{{"options":{{}}}},"{0}@b":{{"options":{{}}}}}}}}"#,
        brand()
    );
    let options: &[&[(&str, &str)]] = &[
        &[],
        &[
            ("prod_patterns", r#""prod;(;x{2,3}y;a**;[z-a]""#),
            ("protected_branches", r#""main;a..b;-x;rel/*;@{u}""#),
        ],
        &[("unattended_prod_reads", r#""perhaps""#)],
        &[
            ("unattended_prod_reads", "true"),
            ("restart_on_update", r#""perhaps""#),
        ],
        &[
            ("triggers", r#""on""#),
            ("watcher", r#""on""#),
            ("queue_cmd", r#""/x""#),
        ],
        &[
            ("secret_extra_rules", r#""HARD:(;WARN:x;NAME:a/b""#),
            ("ticket_pattern", r#""(""#),
        ],
        &[("log_dir", r#""relative""#)],
    ];
    let w = at("w");
    let (ig, wt, plan) = (at("wt2/ig"), at("wt/h"), at("x/.planning"));
    let flags: &[&[&[u8]]] = &[
        &[b"root", &w],
        &[b"root", &ig],
        &[b"root", &w, b"disposable-root", &wt],
        &[b"root", &wt, b"log-dir", &w],
        &[b"root", &plan, b"log-dir", &w],
        &[
            b"root",
            &w,
            b"queue-cmd",
            b"/bin/x",
            b"relaunch-auto",
            b"true",
        ],
        &[b"root", &w, b"restart-on-update", b"on", b"triggers", b"on"],
    ];
    let clean = || clear(&t.0, &["w", "wt2/ig", "home/.local", "home/xdg"]);
    let tree = || {
        clean();
        std::fs::create_dir_all(t.0.join("wt2/ig")).unwrap();
    };
    for o in options {
        set_options(&t.0.join("home"), o);
        let mut calls = Vec::new();
        for (i, f) in flags.iter().enumerate() {
            calls.push(ctx_call("preamble", &root, None, &[], f));
            let sid = format!("s-{i}");
            calls.push(ctx_call("preamble", &root, Some(sid.as_bytes()), &[], f));
        }
        let out = same_env(&calls, &fixed(&home, &[]), &t.0, &tree);
        // hex of test_mode: each session has that row at least
        assert!(out[1].contains("746573745f6d6f6465"), "{}", out[1]);
    }
    // two entries for the plugin; a settings folder that is not the account's own
    put(&at("home/.claude/settings.json"), two.as_bytes());
    put(&at("other/settings.json"), b"{}");
    let calls = [ctx_call("preamble", &root, Some(SID), &[], &[b"root", &w])];
    same_env(&calls, &fixed(&home, &[]), &t.0, &clean);
    let other = t.0.join("other").into_os_string();
    let env = fixed(
        &home,
        &[
            ("CLAUDE_CONFIG_DIR", &other),
            ("CLAUDE_PLUGIN_OPTION_RELAUNCH_AUTO", OsStr::new("true")),
        ],
    );
    same_env(&calls, &env, &t.0, &clean);
    // a shipped plugin reads the account's home by the user database
    let shipped = plugin(&t.0.join("q"), false);
    let calls = [ctx_call(
        "preamble",
        &shipped,
        Some(SID),
        &[],
        &[b"root", &w],
    )];
    same_env(&calls, &fixed(&home, &[]), &t.0, &clean);
}

#[test]
fn emitted_rows_and_once_markers_match_perl() {
    let t = Tmp::new("emit");
    let root = plugin(&t.0.join("p"), true);
    let at = |p: &str| join(&t.0, p.as_bytes());
    let (w, wt, cafe) = (at("w"), at("wt/h"), at("caf\u{e9}"));
    std::fs::create_dir_all(t.0.join("wt/.git")).unwrap();
    let to = at("w/.watch/smoke.classic.jsonl");
    let some = |s: &'static str| Some(s.as_bytes());
    let fields = some(r#"["nonce","n","writer","x","n",3,"t",true,"z",null,"s","caf\u00e9"]"#);
    let own: Vec<Vec<Option<&[u8]>>> = vec![
        vec![some("ev"), None, None, None, None, fields],
        vec![some("ev"), some("mod"), some("main"), None, None, fields],
        vec![
            some("ev"),
            some("compactions"),
            some("a.b"),
            some("2026-01-02T03:04:05Z"),
            some("9.9.9"),
            some("[]"),
        ],
        vec![
            some("ev"),
            some("paths"),
            some(""),
            None,
            some(""),
            some("[]"),
        ],
        vec![some("ev"), some("alerts"), None, None, None, some("[]")],
        vec![some("ev"), some("other"), None, None, None, some("[]")],
        vec![some("ev"), Some(&to), None, None, None, some("[]")],
        vec![
            some("ev"),
            None,
            Some("caf\u{e9}".as_bytes()),
            None,
            None,
            some("[]"),
        ],
        vec![some("ev"), None, Some(b"\xff"), None, None, some("[]")],
    ];
    let big = format!("[\"x\",\"{}\"]", "z".repeat(4096));
    let mut calls = Vec::new();
    for sid in [Some(SID), None, Some("s\u{e9}".as_bytes())] {
        for f in [
            &[&b"root"[..], &w][..],
            &[b"root", &wt],
            &[b"root", &cafe],
            &[b"log-dir", &wt],
        ] {
            for o in &own {
                calls.push(ctx_call("emit", &root, sid, o, f));
            }
            let o = [some("ev"), None, None, None, None, Some(big.as_bytes())];
            calls.push(ctx_call("emit", &root, sid, &o, f));
            for name in ["a", "a.b-c_9", "a/../b", "", "a b\n"] {
                calls.push(ctx_call("once", &root, sid, &[Some(name.as_bytes())], f));
            }
        }
    }
    let home = t.0.join("home").into_os_string();
    let clean = || clear(&t.0, &["w", "caf\u{e9}", "home"]);
    same_env(&calls, &fixed(&home, &[]), &t.0, &clean);
    let exec = OsStr::new("/v/2.1.300");
    same_env(
        &calls,
        &fixed(&home, &[("CLAUDE_CODE_EXECPATH", exec)]),
        &t.0,
        &clean,
    );
    // a watch folder that cannot be written: no row, no marker, no error
    let shut = || {
        let d = t.0.join("w/.watch");
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755));
        clean();
        std::fs::create_dir_all(&d).unwrap();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o555)).unwrap();
    };
    let calls: Vec<Call> = calls
        .into_iter()
        .filter(|c| c.1.contains(&Some(w.clone())))
        .collect();
    same_env(&calls, &fixed(&home, &[]), &t.0, &shut);
    let d = t.0.join("w/.watch");
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn buckets_match_perl() {
    let t = Tmp::new("bucket");
    let root = plugin(&t.0.join("p"), true);
    let at = |p: &str| join(&t.0, p.as_bytes());
    // repositories: a ticket branch, one with other characters, no commit, none
    let repo = |name: &str, branch: &str| {
        let d = t.0.join(name);
        std::fs::create_dir_all(&d).unwrap();
        for a in [
            &["init", "-q"][..],
            &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")],
        ] {
            let st = common::quiet_git()
                .args(a)
                .current_dir(&d)
                .status()
                .unwrap();
            assert!(st.success());
        }
        at(name)
    };
    let dirs = [
        repo("one", "fix/ABC-12-x"),
        repo("caf\u{e9}", "feat/ABC-7-\u{e9}t\u{e9}"),
        repo("caf\u{e9}2", "main"),
        repo("low", "abc-12_x.y"),
        at("plain"),
        at("gone"),
        b"/".to_vec(),
        b"rel/dir".to_vec(),
        b"".to_vec(),
    ];
    std::fs::create_dir_all(t.0.join("plain")).unwrap();
    let topics = [
        None,
        Some("My Topic! \u{e9}t\u{e9}"),
        Some("---"),
        Some("\u{212a}x"),
        Some(""),
    ];
    let (w, c) = (at("h"), at("h\u{e9}"));
    let mut calls = Vec::new();
    for r in [&w, &c] {
        for d in dirs.iter().map(|d| Some(d.as_slice())).chain([None]) {
            // every topic once, where the branch gives no ticket
            let all = d.is_some_and(|d| d.ends_with(b"plain"));
            for topic in &topics[..if all { topics.len() } else { 1 }] {
                let own = [d, topic.map(str::as_bytes)];
                calls.push(ctx_call("bucket", &root, Some(SID), &own, &[b"root", r]));
            }
        }
    }
    let home = t.0.join("home").into_os_string();
    std::fs::create_dir_all(&home).unwrap();
    for pattern in [
        None,
        Some(r#""[a-z]+-[0-9]+""#),
        Some(r#""/([A-Z]+-[0-9]+-[!-~]*)""#),
        Some(r#""(ABC)-(?:9)|abc""#),
        Some(r#""(""#),
        Some(r#""(Z)|x""#),
        Some(r#""/(ABC-[0-9])""#),
        Some(r#""[!-~][!-~]""#),
    ] {
        let o: Vec<(&str, &str)> = pattern.iter().map(|p| ("ticket_pattern", *p)).collect();
        set_options(Path::new(&home), &o);
        same_env(&calls, &fixed(&home, &[]), &t.0, &none);
    }

    // pins and lineage files, in the effective root and in the old one
    set_options(Path::new(&home), &[]);
    let new = join(&t.0, b"home/.local/state");
    let new = [&new[..], format!("/{}/handoffs", brand()).as_bytes()].concat();
    let old = join(&t.0, b"home/.claude/handoffs");
    let own = [Some(&dirs[0][..]), None];
    let inside = String::from_utf8(new.clone()).unwrap();
    let pins: Vec<Vec<u8>> = [
        r#"{"bucket":"one/x"}"#.to_string(),
        r#"{"bucket":{"path":"one/y"}}"#.into(),
        r#"{"bucket":{"path":["one"]}}"#.into(),
        r#"{"bucket":{}}"#.into(),
        r#"{"bucket":["a"]}"#.into(),
        r#"{"bucket":true}"#.into(),
        r#"{"bucket":12.50}"#.into(),
        r#"{"bucket":""}"#.into(),
        r#"{"bucket":null}"#.into(),
        r#"{"bucket":"/"}"#.into(),
        r#"{"bucket":"//a//b//"}"#.into(),
        r#"{"bucket":"a/../b"}"#.into(),
        r#"{"bucket":".."}"#.into(),
        r#"{"bucket":"a/..\n"}"#.into(),
        r#"{"bucket":"a/\n"}"#.into(),
        r#"{"bucket":"a..b/..c"}"#.into(),
        r#"{"bucket":"~/x"}"#.into(),
        r#"{"bucket":"caf\u00e9/\u4e2d"}"#.into(),
        "{\"bucket\":\"caf\u{e9}\"}".into(),
        format!("{{\"bucket\":\"{inside}/deep/in\"}}"),
        format!("{{\"bucket\":\"{inside}/./deep/../in/\"}}"),
        format!("{{\"bucket\":\"{inside}\"}}"),
        format!("{{\"bucket\":\"{inside}x/y\"}}"),
        "[1]".into(),
        "{".into(),
        "".into(),
    ]
    .into_iter()
    .map(String::into_bytes)
    .chain([b"{\"bucket\":\"no\xffutf\"}".to_vec()])
    .collect();
    let sid = std::str::from_utf8(SID).unwrap();
    let mut calls = Vec::new();
    let pin = |r: &[u8], name: &str| [r, b"/.sessions/", name.as_bytes(), b".json"].concat();
    let ask = |calls: &mut Vec<Call>| {
        calls.push(ctx_call("bucket", &root, Some(SID), &own, &[]));
        calls.push(ctx_call("pin_of", &root, Some(SID), &[Some(SID)], &[]));
    };
    for p in &pins {
        for r in [&old, &new] {
            calls.push(call("write_atomic", &[&pin(r, sid)[..], p]));
            ask(&mut calls);
        }
    }
    let clean = || {
        clear(&t.0, &["home/.local", "home/.claude/handoffs"]);
        std::fs::create_dir_all(t.0.join("home/.claude/handoffs/.sessions")).unwrap();
    };
    same_env(&calls, &fixed(&home, &[]), &t.0, &clean);
    calls.clear();
    for l in [
        r#"{"previous_session_id":"prev"}"#,
        r#"{"previous_session_id":"unknown"}"#,
        r#"{"previous_session_id":""}"#,
        r#"{"previous_session_id":null}"#,
        r#"{"previous_session_id":7}"#,
        r#"{"previous_session_id":true}"#,
        r#"{"previous_session_id":["prev"]}"#,
        r#"{"previous_session_id":"pr\u00e9v"}"#,
        r#"{"previous_session_id":"none"}"#,
        "[]",
        "{",
    ] {
        for r in [&old, &new] {
            calls.push(call(
                "write_atomic",
                &[&pin(r, &format!("{sid}.lineage"))[..], l.as_bytes()],
            ));
            ask(&mut calls);
        }
        for (r, name) in [
            (&old, "prev"),
            (&old, "7"),
            (&old, "true"),
            (&old, "pr\u{e9}v"),
            (&new, "prev"),
        ] {
            calls.push(call(
                "write_atomic",
                &[
                    &pin(r, name)[..],
                    format!("{{\"bucket\":\"of/{name}\"}}").as_bytes(),
                ],
            ));
        }
    }
    same_env(&calls, &fixed(&home, &[]), &t.0, &clean);
    let slugs = [
        "",
        "a",
        "A B",
        "--a--",
        "\u{e9}",
        "\u{c9}a",
        "a\u{212a}b",
        "1_2.3",
        "a\n",
        "\u{130}x",
    ];
    let mut calls: Vec<Call> = slugs.iter().map(|s| call("slug", &[s])).collect();
    calls.push(call("slug", &["ab-".repeat(20)]));
    calls.push(call("slug", &["x".repeat(60)]));
    calls.push(call("slug", &[&b"a\xff\xc9b"[..]]));
    same_env(&calls, &fixed(&home, &[]), &t.0, &none);
}

/// `sha256` of a text by this machine's perl, 16 digits: the name of userre's marker.
fn sha16(text: &str) -> String {
    let o = Command::new("perl")
        .args([
            "-MDigest::SHA=sha256_hex",
            "-e",
            "print substr(sha256_hex($ARGV[0]), 0, 16)",
            text,
        ])
        .output()
        .unwrap();
    assert!(o.status.success());
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn the_users_secret_rules_match_perl() {
    let t = Tmp::new("user-secrets");
    let settings: &[&str] = &[
        "",
        "HARD:tok-[a-z]+",
        "WARN:tok-[a-z]+;HARD:zz",
        "HARD:[a-z];WARN:a|b;HARD:;x;NAME:*.key;HARD:(",
        "HARD:xy+;WARN:(a)a",
        "HARD:[A-Z]+;WARN:[0-9a-z_]+",
        "WARN:(^|,)k=[0-9a-z]+;HARD:[Ss][Ee][Cc][Rr][Ee][Tt]",
        "HARD:[ -~];WARN:\\n",
    ];
    let texts: &[&[u8]] = &[
        b"",
        b"tok-abc and tok-d,tok-e zz",
        b"aabbaa xy xxyy aa",
        "caf\u{e9}\u{e9} tok-\u{e9} \u{4e2d}\u{4e2d}".as_bytes(),
        b"\xe9\xff tok-a \xc3\xa9",
        b"k=1,k=2,k=3 Secret SECRET\nsecret\n",
        b"\n\n\n",
    ];
    let mut calls = Vec::new();
    for s in settings {
        for x in texts {
            for only in ["", "WARN", "HARD", "HARD,WARN", "x"] {
                calls.push(call("user_spans", &[s.as_bytes(), x, only.as_bytes()]));
            }
        }
    }
    let home = t.0.join("home").into_os_string();
    std::fs::create_dir_all(&home).unwrap();
    same_env(&calls, &fixed(&home, &[]), &t.0, &none);

    // scan and redact: the shipped rules and the user's from the settings file
    let root = plugin(&t.0.join("p"), true);
    let w = join(&t.0, b"w");
    let flags: &[&[u8]] = &[b"root", &w];
    let key = format!("password = \"{}\"", "hunter2hunter2");
    let mut texts: Vec<Vec<u8>> = texts.iter().map(|x| x.to_vec()).collect();
    texts.push(key.clone().into_bytes());
    texts.push(format!("{key} tok-abc caf\u{e9}").into_bytes());
    texts.push([key.as_bytes(), b" \xe9 tok-abc"].concat());
    let ask = |sid: Option<&[u8]>| {
        let mut calls = Vec::new();
        for x in &texts {
            calls.push(ctx_call("scan", &root, sid, &[Some(x)], flags));
            for only in ["", "HARD", "WARN"] {
                let own = [Some(&x[..]), Some(only.as_bytes())];
                calls.push(ctx_call("redact", &root, sid, &own, flags));
            }
        }
        calls
    };
    let clean = || clear(&t.0, &["w"]);
    for s in settings {
        let json = format!("\"{}\"", s.replace('\\', "\\\\"));
        set_options(Path::new(&home), &[("secret_extra_rules", &json)]);
        same_env(&ask(Some(SID)), &fixed(&home, &[]), &t.0, &clean);
    }

    // Rules this session's markers call slow are stopped without a run: the class, the rows, the
    // redaction of the whole text. A HARD one ends the run, a WARN one does not.
    let slow = |re: &str| {
        let name = format!(
            "w/.watch/{}/once/regex_slow.secret_extra_rules.{}",
            std::str::from_utf8(SID).unwrap(),
            sha16(&format!("(?^:{re})"))
        );
        put(&join(&t.0, name.as_bytes()), b"0 999999\n");
    };
    for (s, marked) in [
        ("HARD:tok-[a-z]+;WARN:a", "tok-[a-z]+"),
        ("WARN:tok-[a-z]+;HARD:zz;WARN:a", "tok-[a-z]+"),
        ("WARN:a;WARN:tok-[a-z]+", "tok-[a-z]+"),
        ("WARN:a;HARD:zz;HARD:b", "zz"),
    ] {
        set_options(
            Path::new(&home),
            &[("secret_extra_rules", &format!("\"{s}\""))],
        );
        let tree = || {
            clean();
            slow(marked);
        };
        let out = same_env(&ask(Some(SID)), &fixed(&home, &[]), &t.0, &tree);
        // hex of regex-timeout: every scan of a text names it
        let hit = "72656765782d74696d656f7574";
        for (c, o) in ask(Some(SID)).iter().zip(&out) {
            if c.0 == "scan" && c.1[2].as_ref().is_some_and(|x| !x.is_empty()) {
                assert!(o.contains(hit), "{c:?} {o}");
            }
        }
    }
}

/// The same characters twice in one run, as bytes and as characters: the second gets the first's
/// answer, as Perl's memory of answers compares strings, and its places in its own form. So a
/// command withheld in one form is withheld in the other.
#[test]
fn a_text_in_two_forms_is_scanned_once() {
    let t = Tmp::new("two-forms");
    let root = plugin(&t.0.join("p"), true);
    let w = join(&t.0, b"w");
    let home = t.0.join("home").into_os_string();
    std::fs::create_dir_all(&home).unwrap();
    let rules = r#""HARD:mark-;WARN:k-*""#;
    set_options(Path::new(&home), &[("secret_extra_rules", rules)]);
    let long = "\u{e9}".repeat(5000);
    let texts = ["echo mark-\u{e9}", "\u{e9} k-\u{e9}\u{e9} z", &long];
    let latin = |s: &str| -> Vec<u8> { s.chars().map(|c| c as u8).collect() };
    let mut calls = Vec::new();
    for x in texts {
        let (c, b) = (x.as_bytes().to_vec(), latin(x));
        for l in [[&c, &b, &c], [&b, &c, &b]] {
            let own = l.map(|x| Some(&x[..]));
            calls.push(ctx_call("batch", &root, Some(SID), &own, &[b"root", &w]));
        }
    }
    let clean = || clear(&t.0, &["w"]);
    let out = same_env(&calls, &fixed(&home, &[]), &t.0, &clean);
    // hex of user-hard-1, once in the hits and once in the text left, for each text; of user-warn-2
    // too, whose place is behind a letter that is longer in one form
    for (rule, two) in [
        ("757365722d686172642d31", &out[..2]),
        ("757365722d7761726e2d32", &out[2..4]),
    ] {
        for o in two {
            assert_eq!(o.matches(rule).count(), 6, "{o}");
        }
    }
}

/// A pattern Perl takes and this helper does not: the call is Perl's, found before any file is
/// written.
#[test]
fn a_pattern_only_perl_takes_sends_the_call_to_perl() {
    let t = Tmp::new("needs-perl");
    let root = plugin(&t.0.join("p"), true);
    let w = join(&t.0, b"w");
    let home = t.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    for (key, value, name) in [
        ("ticket_pattern", r"\\GABC-\\d+", "ticket_pattern"),
        (
            "secret_extra_rules",
            r"WARN:x;HARD:a\\Kb",
            "secret_extra_rules:2",
        ),
        (
            "secret_extra_rules",
            r"WARN:(?|a|b)",
            "secret_extra_rules:1",
        ),
        // what the review found: a match that Perl makes and the engines do not
        (
            "secret_extra_rules",
            r"HARD:(?x)PIN [0-9] {4} +",
            "secret_extra_rules:1",
        ),
        (
            "secret_extra_rules",
            r"HARD:(?:(?<x>alpha)|(?<x>beta))-\\k<x>",
            "secret_extra_rules:1",
        ),
        (
            "secret_extra_rules",
            "HARD:(?i)strasse",
            "secret_extra_rules:1",
        ),
        // and the second one: a match cut short, digits and letters of other Unicode versions
        (
            "secret_extra_rules",
            "WARN:(?m)^PIN([0-9]+?)*",
            "secret_extra_rules:1",
        ),
        (
            "secret_extra_rules",
            r"WARN:a+b?a+|aSECRET\\?$",
            "secret_extra_rules:1",
        ),
        (
            "secret_extra_rules",
            r"HARD:PIN\\d{4}",
            "secret_extra_rules:1",
        ),
        (
            "secret_extra_rules",
            r"HARD:\\bPIN[0-9]{4}",
            "secret_extra_rules:1",
        ),
        // a rule that can match nothing: Perl runs it to its limit, tries once more and takes the
        // time from the rules after it, so which of them answers is Perl's to say
        (
            "secret_extra_rules",
            "WARN:a*;HARD:zzz",
            "secret_extra_rules:1",
        ),
        (
            "secret_extra_rules",
            r"HARD:zzz;HARD:[\\x{100}\\x{101}]|(?<=X)\\z",
            "secret_extra_rules:2",
        ),
        ("ticket_pattern", "(?:([A-Z]+)-)+1", "ticket_pattern"),
        // a byte beyond ASCII, as JSON's escape gives one
        ("ticket_pattern", r"\u00e9t", "ticket_pattern"),
        ("prod_patterns", r"x;(a)(?1)", "prod_patterns:2"),
    ] {
        set_options(&home, &[(key, &format!("\"{value}\""))]);
        let lines: String = ["rc", "preamble", "scan", "bucket"]
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let c = ctx_call(f, &root, Some(SID), &[Some(b"x"), None], &[b"root", &w]);
                line(i, c.0, &c.1)
            })
            .collect();
        let hex: String = name.bytes().map(|b| format!("{b:02x}")).collect();
        for o in native(&lines, &fixed(home.as_os_str(), &[]), &t.0) {
            assert!(
                o.contains(&format!("{{\"v\":{{\"needs_perl\":[\"b:{hex}\"]}}}}")),
                "{key} {value}: {o}"
            );
        }
        assert!(!t.0.join("w").exists());
    }
}

#[test]
fn mains_errors_and_init_sid_match_perl() {
    let t = Tmp::new("args-main");
    let mut calls = Vec::new();
    for e in [
        "usage: --x is required\n",
        "usage: two\nlines\n",
        "usage:\n",
        "Usage: x\n",
        " usage: x\n",
        "row-too-large\n",
        "open /x: No such file\nmore",
        "\n",
        "caf\u{e9}\n",
        "a\rb\n",
    ] {
        calls.push(call("args_main", &["die", e]));
    }
    for c in ["0", "1", "2", "3", "64", "70"] {
        calls.push(call("args_main", &["code", c]));
    }
    let w = join(&t.0, b"w");
    let flag: [&[u8]; 2] = [b"root", &w];
    for sid in [
        "",
        " ",
        "s1",
        "a b",
        "$X",
        "${CLAUDE_SESSION_ID}",
        "CLAUDE_SESSION_ID",
        "unknown",
        "smoke",
        "anon-1",
        "-x",
        "a/b",
        "a..b",
        "\u{e9}",
    ] {
        calls.push(call("init_sid", &[sid.as_bytes(), flag[0], flag[1]]));
    }
    calls.push((
        "init_sid",
        vec![None, Some(flag[0].to_vec()), Some(flag[1].to_vec())],
    ));
    calls.push(call("read", &[&join(&t.0, b"w/.watch/s1.classic.jsonl")]));
    let root = plugin(&t.0.join("p"), true);
    let root = OsString::from_vec(root);
    let home = t.0.join("home").into_os_string();
    let clean = || clear(&t.0, &["w"]);
    let out = same_env(
        &calls,
        &fixed(&home, &[("STORE_PLUGIN_ROOT", &root)]),
        &t.0,
        &clean,
    );
    // hex of test_mode: init_sid wrote the preamble
    assert!(out.last().unwrap().contains("746573745f6d6f6465"));
}

// ------------------------------------------------------------------ the hand-over to Perl

/// Runs a program with these arguments, stdin and environment (and no other variable).
fn whole(
    prog: &Path,
    args: &[&[u8]],
    stdin: &[u8],
    env: &[(&str, &OsStr)],
    cwd: &Path,
) -> (i32, Vec<u8>, Vec<u8>) {
    let mut c = Command::new(prog);
    c.args(args.iter().map(|a| OsStr::from_bytes(a)))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .envs(env.iter().copied())
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut pipe = child.stdin.take().unwrap();
    let stdin = stdin.to_vec();
    // a child that ends without reading it closes the pipe
    let w = std::thread::spawn(move || drop(pipe.write_all(&stdin)));
    let o = child.wait_with_output().unwrap();
    w.join().unwrap();
    (o.status.code().unwrap_or(-1), o.stdout, o.stderr)
}

const STORE: &str = env!("CARGO_BIN_EXE_store");

/// A plugin's launcher under its root.
fn launcher_of(root: &Path, name: &str) -> PathBuf {
    root.join("scripts").join([name, "-store"].concat())
}

/// The hand-over with a launcher that shows what it got: every argument and stdin byte for byte,
/// the environment with STORE_HELPER=perl and without STORE_PLUGIN_ROOT, as on the Perl route, and
/// its exit code.
#[test]
fn a_call_handed_to_perl_arrives_unchanged() {
    let t = Tmp::new("handover");
    let root = t.0.join("pl ug'in");
    put(
        &join(&root, b".claude-plugin/plugin.json"),
        br#"{"name":"x y","version":"1"}"#,
    );
    put(
        launcher_of(&root, "x y").as_os_str().as_bytes(),
        b"#!/bin/sh\nprintf '%s\\n' \"$0\" \"$#\"\nfor a in \"$@\"; do printf '<%s>\\n' \"$a\"; done\nenv | LC_ALL=C sort\necho --\ncat\necho err >&2\nexit 7\n",
    );
    let args: [&[u8]; 11] = [
        b"log",
        b"--sid",
        b"",
        b"a b",
        b"*",
        b"$HOME `x` \\",
        b"it's \"q\"",
        b"two\nlines\n",
        b"no\xffutf",
        "caf\u{e9}".as_bytes(),
        b"--",
    ];
    let odd = OsStr::from_bytes(b"\xff\n x");
    let env: Vec<(&str, &OsStr)> = vec![
        ("STORE_PLUGIN_ROOT", root.as_os_str()),
        ("STORE_TEST_MODE", OsStr::new("1")),
        ("STORE_TEST_NATIVE_DO", OsStr::new("perl")),
        ("ODD", odd),
        ("EMPTY", OsStr::new("")),
    ];
    let mut stdin: Vec<u8> = (0..=255u8).collect();
    stdin.extend(vec![b'z'; 300_000]);
    let (code, out, err) = whole(Path::new(STORE), &args, &stdin, &env, &t.0);
    let launcher = launcher_of(&root, "x y");
    let mut env = env;
    env.push(("STORE_HELPER", OsStr::new("perl")));
    std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).unwrap();
    // the first is STORE_PLUGIN_ROOT
    assert_eq!(env[0].0, "STORE_PLUGIN_ROOT");
    let (code2, out2, err2) = whole(&launcher, &args, &stdin, &env[1..], &t.0);
    assert_eq!((code, code2), (7, 7));
    assert_eq!(err, err2);
    // `_` and PWD are the shell's own
    let own = |o: &[u8]| -> Vec<Vec<u8>> {
        o.split(|&b| b == b'\n')
            .filter(|l| !l.starts_with(b"_="))
            .map(<[u8]>::to_vec)
            .collect()
    };
    let (a, b) = (own(&out), own(&out2));
    let first = a.iter().zip(&b).find(|(x, y)| x != y);
    let first = first.map(|(x, y)| (String::from_utf8_lossy(x), String::from_utf8_lossy(y)));
    assert!(a == b, "{} and {} lines, {first:?}", a.len(), b.len());
    assert!(out.ends_with(&stdin));

    // STORE_HELPER=perl already there: no second try, whatever started this helper
    let refused = (3, b"REFUSED: helper-runtime\n".to_vec(), Vec::new());
    assert_eq!(whole(Path::new(STORE), &args, b"", &env, &t.0), refused);
    // no launcher to run
    std::fs::remove_file(&launcher).unwrap();
    env.pop();
    assert_eq!(whole(Path::new(STORE), &args, b"", &env, &t.0), refused);
}

/// STORE_TEST_ANSWER_OUT: who answered, in a new file; its name reaches no child, and a call that
/// cannot say that Perl answers is not handed over.
#[test]
fn the_helper_says_who_answers() {
    let t = Tmp::new("answer");
    let root = t.0.join("p");
    put(
        &join(&root, b".claude-plugin/plugin.json"),
        br#"{"name":"x","version":"1"}"#,
    );
    put(
        launcher_of(&root, "x").as_os_str().as_bytes(),
        b"echo \"note=$STORE_RECORD_NOTE out=${STORE_TEST_ANSWER_OUT-unset}\"\n",
    );
    let out = t.0.join("out");
    let run = |arg: &str, native_do: &str, mode: &str| {
        let env = [
            ("STORE_PLUGIN_ROOT", root.as_os_str()),
            ("STORE_TEST_MODE", OsStr::new(mode)),
            ("STORE_TEST_NATIVE_DO", OsStr::new(native_do)),
            ("STORE_TEST_ANSWER_OUT", out.as_os_str()),
        ];
        let (code, said, _) = whole(Path::new(STORE), &[arg.as_bytes()], b"", &env, &t.0);
        let answer = std::fs::read_to_string(&out).ok();
        let _ = std::fs::remove_file(&out);
        (code, String::from_utf8(said).unwrap(), answer)
    };
    let text = |s: &str| Some(s.to_string());
    assert_eq!(
        run("status", "exit=5", "1"),
        (5, String::new(), text("native\n"))
    );
    assert_eq!(
        run("nosuch", "", "1"),
        (64, String::new(), text("native\n"))
    );
    let handed = format!("note={}.launcher out=unset\n", out.display());
    assert_eq!(
        run("status", "perl", "1"),
        (0, handed, text("native\nto perl\n"))
    );
    // a file that is there is another call's
    std::fs::write(&out, "mine\n").unwrap();
    let refused = "REFUSED: helper-runtime\n".to_string();
    assert_eq!(run("status", "perl", "1"), (3, refused, text("mine\n")));
    // outside test mode: no file
    assert_eq!(run("nosuch", "", "0"), (64, String::new(), None));
}

/// The same with this plugin's launcher and Perl helper: the answer, the files and the exit code
/// are the Perl call's; with no Perl helper to run, the launcher's refusal.
#[test]
fn a_call_handed_to_perl_is_the_perl_call() {
    let t = Tmp::new("handover-perl");
    let home = t.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let plugin = std::fs::canonicalize(repo().join("plugin")).unwrap();
    let launcher = launcher_of(&plugin, &brand());
    let w = join(&t.0, b"w");
    let row = "{\"v\":1,\"ts\":\"2026-10-21T14:05:12.345+03:00\",\"ev\":\"x\",\"t\":\"caf\u{e9}\"}\n\n{\"v\":1}\n";
    let claim: [&[u8]; 9] = [
        b"claim",
        b"--sid",
        SID,
        b"--root",
        &w,
        b"--nonce",
        b"0123abcd",
        b"--channel",
        b"prompt.submit",
    ];
    let runs: Vec<(Vec<&[u8]>, &[u8])> = vec![
        (claim.to_vec(), b""),
        (
            vec![b"log", b"--sid", SID, b"--root", &w, b"--stdin"],
            row.as_bytes(),
        ),
        (
            vec![b"log", b"--sid", SID, b"--root", &w, b"--stdin"],
            b"no json\n",
        ),
        (
            vec![
                b"log",
                b"--sid",
                SID,
                b"--root",
                &w,
                b"--json",
                b"{\"a\":\"\xff \"}",
            ],
            b"",
        ),
        (vec![b"ident", b"--sid", SID, b"--root", &w], b""),
        (vec![b"ident", b"--sid", b"${CLAUDE_SESSION_ID}"], b""),
        (vec![b"dispatch", b"--sid", SID], b""),
    ];
    let mut env = fixed(
        home.as_os_str(),
        &[
            ("STORE_PLUGIN_ROOT", plugin.as_os_str()),
            ("STORE_TEST_NATIVE_DO", OsStr::new("perl")),
            ("STORE_TEST_MODE", OsStr::new("1")),
            ("CLAUDE_PID", OsStr::new("1")),
        ],
    );
    // the files both runs leave: every file's name and bytes under the root
    fn files(d: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let Ok(l) = std::fs::read_dir(d) else { return };
        for p in l.flatten().map(|e| e.path()) {
            if p.is_dir() {
                files(&p, out);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap()));
            }
        }
        out.sort();
    }
    let run = |prog: &Path, a: &[&[u8]], stdin: &[u8], env: &[(&str, &OsStr)]| {
        clear(&t.0, &["w"]);
        let r = whole(prog, a, stdin, env, &t.0);
        let mut left = Vec::new();
        files(&t.0.join("w"), &mut left);
        // a row's time and process are its own run's (outside a test stage no seam sets them)
        let same = |b: &[u8]| -> String {
            let text = String::from_utf8_lossy(b).into_owned();
            text.lines()
                .map(|l| {
                    l.split(',')
                        .filter(|f| !f.starts_with("\"ts\":") && !f.starts_with("\"pid\":"))
                        .collect::<Vec<_>>()
                        .join(",")
                        + "\n"
                })
                .collect()
        };
        let left: Vec<(PathBuf, String)> = left.iter().map(|(p, b)| (p.clone(), same(b))).collect();
        (
            r.0,
            String::from_utf8_lossy(&r.1).into_owned(),
            String::from_utf8_lossy(&r.2).into_owned(),
            left,
        )
    };
    let mut codes = Vec::new();
    for (a, stdin) in &runs {
        let ours = run(Path::new(STORE), a, stdin, &env);
        env.push(("STORE_HELPER", OsStr::new("perl")));
        let perls = run(&launcher, a, stdin, &env);
        env.pop();
        if a[0] == b"ident" && ours.0 == 0 {
            // its answer names its own parent processes
            assert_eq!((ours.0, &ours.2, &ours.3), (perls.0, &perls.2, &perls.3));
        } else {
            assert_eq!(ours, perls, "{}", String::from_utf8_lossy(a[0]));
        }
        codes.push(ours.0);
    }
    assert_eq!(codes[1..6], [0, 64, 0, 0, 64]);

    // the launcher without its Perl helper
    let bare = t.0.join("bare");
    put(
        &join(&bare, b".claude-plugin/plugin.json"),
        manifest().as_bytes(),
    );
    let text = std::fs::read(&launcher).unwrap();
    put(launcher_of(&bare, &brand()).as_os_str().as_bytes(), &text);
    let env = fixed(
        home.as_os_str(),
        &[
            ("STORE_PLUGIN_ROOT", bare.as_os_str()),
            ("STORE_TEST_NATIVE_DO", OsStr::new("perl")),
            ("STORE_TEST_MODE", OsStr::new("1")),
        ],
    );
    let r = run(Path::new(STORE), &runs[1].0, row.as_bytes(), &env);
    assert_eq!(
        (r.0, r.1.as_str(), r.2.as_str()),
        (3, "REFUSED: helper-runtime\n", "")
    );
    assert!(r.3.is_empty(), "{:?}", r.3);
}
