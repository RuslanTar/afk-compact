//! Step 6's own check (native/README.md "Each step's check"): lock::with,
//! util::append and util::write_excl through `store __test lock_with` (line format in
//! src/lock.rs) and through Perl's lock.pm and util.pm, driven by the same lines (a `perl -e`
//! driver over plugin/helper/lib), side by side as the portable lock scenarios of tests/scenarios run
//! whole subcommands: native only, Perl only and mixed (even callers Perl, odd ones native, as
//! `--helper-b`). The scenarios themselves drive save-copy, log and claim, which no R0b step
//! ports; they run against the native helper when their slices land (R1).
//!
//! - lock-contention-2 and -8: 2 and 8 callers at once, 3 calls each, every call a
//!   read-modify-write of a counter inside the lock (the save's seq): seqs 1..n once each, no
//!   lock_stale, the lock released (an empty record).
//! - lock-held-no-record: a holder with the OS lock and no record keeps a caller out
//!   (lock-timeout, no stale), for each pair of Perl and native holder and caller: a pair
//!   whose locks did not see each other would take it.
//! - lock-holder-live: a holder inside lock::with keeps its lock and its record, which a peek
//!   reads while it is held (W-LOCK-1); the record's pid_lstart is the holder's start time.
//!   The OS lock is
//!   probed from the other side (`trylock`, each pair): busy while the holder is inside `f`,
//!   free once it is killed and reaped. Without the probe a with() that let go of the flock
//!   after writing its record passed every test on macOS (the record alone kept the caller
//!   out there).
//! - lock-record-live: a live holder's record without the OS lock is never broken (each
//!   pair); and the record of a `sleep`, read once both sides agree on its start time (two
//!   reads 100 ms apart).
//! - Records only: a record holder (no OS lock) that ends while a caller waits: the caller,
//!   re-judging the record, takes over with stale [dead]; and a live record (a settled
//!   `sleep`'s) cleared while a caller waits: the caller reads the file again and goes in with no lock_stale. In both the caller is seen
//!   holding the flock (so inside lock::with, judging the record) before the holder ends or the
//!   record is cleared, and its acquired_after_ms covers that wait: a caller that came late
//!   fails the test instead of passing it untested. A file system without flock (records only
//!   for every caller) has no test: it needs a seam on both sides.
//! - lock-holder-killed: a holder killed (KILL) the moment its record names it, or 400 ms later,
//!   while a caller waits, and reaped at once: the caller takes over with stale [dead]. The
//!   kernel lets go of the flock at exit, before the reap, so a waiting caller can get in while
//!   the holder is a zombie. That window is then held on purpose (the holder killed and left
//!   unreaped for 1.5 s): a zombie keeps its pid and start time (macOS; Linux's /proc field
//!   22), so it counts as live in both helpers and the caller waits until the reap, then takes
//!   over with stale [dead]. lock-helper-killed has
//!   no such window: its next caller starts once the killed helper is reaped (the scenario's
//!   `after: holder`), so it meets a dead pid.
//! - lock-stale-start-time: a live pid's record with another start time: stale [start-time].
//! - Record forms: planted records (corrupt forms, Perl's truth, numbers and strings as pids,
//!   other hosts, this pid, duplicate keys, a native Windows helper's) give the same answer on both
//!   sides. Records cut short after each of their bytes are read alike too, with the same whole
//!   fields.
//! - A record that cannot be written whole (a file size limit): `lock write`, `f` not run, the file
//!   left empty.
//! - The record's bytes equal Perl's but for pid and pid_lstart (same STORE_TEST_NOW and TZ).
//! - append-interleave: 8 writers, 12 rows of about 3.8 KB each: 96 whole lines, each (writer,
//!   row) once, mode 0600. It shows the single O_APPEND write per row; it cannot show the
//!   flock around it, since one O_APPEND write of 4 KB is not torn on a local file system.
//!   The flock (W-LOCK-2) is shown apart: a holder with flock on the log keeps an append from
//!   the other side (each pair) waiting, and the row lands once the holder lets go; the
//!   append's own elapsed time shows it began before the holder let go.
//!
//! The lock primitive: on macOS flock and fcntl locks see each other, so the mixed pairs here
//! cannot tell a native fcntl lock from Perl's flock (a planted fcntl passed every test here on
//! macOS; only lock.rs's own unit test with two handles in one process caught it). On Linux they
//! are separate locks and the mixed pairs fail on such a fault: the mixed-primitive check of
//! W-LOCK-1 is proven by the Linux container run only (tools/native-linux, the step's gate:
//! `tools/check native --linux`).
//! - claim-race: 2 and 8 callers on one claim file: one creates it, the others read its
//!   channel; mode 0600.
//! - Errors: Perl's die texts for a lock file under a file and for a folder as the lock file.
//!
//! Load: the timeouts asserted are lock-timeouts against holders that hold for a minute (the
//! test kills them), so a busy machine slows these tests but does not fail them.
//!
//! Linux, in a container (the musl build of this test binary; it needs perl): node:20 (Perl
//! 5.36 with Time::HiRes) and debian:bookworm-slim (perl-base, no Time::HiRes: util::clock_ms
//! counts whole seconds there, so a Perl caller's wait ends at the next second; the wait's
//! lower bound is checked for the native caller only there).
//!
//! STORE_GUARD_BIN runs these against another build of the same source (as tests/guard.rs): a
//! shipped-profile binary, or a musl one with this test binary in a Linux container.
#![cfg(unix)]

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod common;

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

/// The Perl side: lock::with, util::append and util::write_excl per line, answered as the
/// native builtin answers (src/lock.rs's line format).
const DRIVER: &str = r##"
# this driver loads the helper's libraries into its own process, with no staged plugin root: it
# stands in for the test-stage marker itself (lib/testgate.pm, 0.1.17), so STORE_TEST_MODE=1 still
# turns the seams on; no environment value can set it
BEGIN { no warnings 'once'; $testgate::IN_PROCESS = 1 }
use strict; use warnings; use util; use jsonc; use identity; use lock;
# The process state main.pl sets up before any subcommand (main.pl: umask 077).
umask 077;
# lock.pm's lock_stale row goes through rc::emit (rc.pm, not loaded here): collect the reasons.
my @STALE;
{ no warnings 'once'; *rc::emit = sub { my ($ev, $kv) = @_; my %h = @$kv; push @STALE, $h{reason} if $ev eq 'lock_stale' }; }
# Base64 by hand: perl-base (a slim image's only Perl) has no MIME::Base64.
my @B64 = ('A' .. 'Z', 'a' .. 'z', 0 .. 9, '+', '/');
my %B64 = map { $B64[$_] => $_ } 0 .. 63;
sub b64e {
    my ($b) = @_;
    my $o = '';
    for (my $i = 0; $i < length $b; $i += 3) {
        my $c = substr($b, $i, 3);
        my $n = length $c;
        my $v = unpack('N', $c . ("\0" x (4 - $n)));
        $o .= join '', map { $B64[($v >> (26 - 6 * $_)) & 63] } 0 .. $n;
        $o .= '=' x (3 - $n);
    }
    return $o;
}
sub b64d {
    my ($s) = @_;
    $s =~ s/=+$//;
    my $bits = join '', map { sprintf('%06b', $B64{$_}) } split //, $s;
    $bits = substr($bits, 0, length($bits) - length($bits) % 8);
    return pack('B*', $bits);
}
sub bytes_of {
    my ($v) = @_;
    return util::to_bytes($v) unless ref $v;
    return b64d($v->{'$b64'});
}
sub jstr {
    my ($b) = @_;
    my $c = $b;
    if (!utf8::decode($c)) { return '{"$b64":"' . b64e($b) . '"}' }
    my $o = '"';
    for my $ch (split //, $c) {
        my $n = ord $ch;
        if ($ch eq '"') { $o .= '\\"' }
        elsif ($ch eq "\\") { $o .= '\\\\' }
        elsif ($ch eq "\n") { $o .= '\\n' }
        elsif ($ch eq "\r") { $o .= '\\r' }
        elsif ($ch eq "\t") { $o .= '\\t' }
        elsif ($n < 0x20 || $n == 0x7f || $n == 0x2028 || $n == 0x2029) { $o .= sprintf('\\u%04x', $n) }
        else { my $e = $ch; utf8::encode($e); $o .= $e }
    }
    return $o . '"';
}
sub ready {
    my ($p) = @_;
    open(my $fh, '>', "$p.tmp") or die "ready: $!\n";
    print $fh "$$\n";
    close $fh;
    rename("$p.tmp", $p) or die "ready: $!\n";
}
sub run_op {
    my ($in) = @_;
    if (defined $in->{at_ms}) { while (util::clock_ms() < $in->{at_ms}) { util::sleep_ms(5) } }
    my $op = $in->{op} // 'with';
    my $path = bytes_of($in->{path});
    my $owner = { sid => (defined $in->{sid} ? bytes_of($in->{sid}) : '11111111-2222-4333-8444-555555555555'),
                  actor => (defined $in->{actor} ? bytes_of($in->{actor}) : undef) };
    my $hold = $in->{hold_ms} // 0;
    if ($op eq 'with') {
        if (defined $in->{preset}) {
            my $t = bytes_of($in->{preset});
            $t =~ s/\$SELF/$$/g;
            util::mkdir_p(util::dirname($path));
            open(my $fh, '>:raw', $path) or die "preset: $!\n";
            print $fh $t;
            close $fh;
        }
        @STALE = ();
        my $t0 = util::clock_ms();
        my %o;
        $o{wait_ms} = $in->{wait_ms} if defined $in->{wait_ms};
        my ($after, $rec, $seq) = lock::with($path, $owner, sub {
            my $a = util::clock_ms() - $t0;
            ready(bytes_of($in->{ready})) if defined $in->{ready};
            my $r = $in->{peek} ? (util::read_file($path) // '') : undef;
            my $n;
            if (defined $in->{seq}) {
                my $s = bytes_of($in->{seq});
                my ($c) = (util::read_file($s) // '') =~ /^(\d+)/;
                $n = ($c // 0) + 1;
                util::sleep_ms($hold) if $hold;
                open(my $fh, '>', $s) or die "seq: $!\n";
                print $fh "$n\n";
                close $fh;
            } else {
                util::sleep_ms($hold) if $hold;
            }
            return ($a, $r, $n);
        }, %o);
        my $out = '{"acquired_after_ms":' . $after . ',"stale":[' . join(',', map { jstr($_) } @STALE) . ']';
        $out .= ',"record":' . jstr($rec) if defined $rec;
        $out .= ',"seq":' . $seq if defined $seq;
        return $out . '}';
    }
    if ($op eq 'record') {
        # lock.pm's record, written without the lock: a holder that let go of flock.
        my $me = { sid => $owner->{sid}, actor => $owner->{actor} // 'unknown', pid => $$,
                   pid_lstart => identity::start_time($$), host => identity::host(), ts => util::iso(util::now()) };
        my $line = jsonc::encode_bytes($me) . "\n";
        util::mkdir_p(util::dirname($path));
        sysopen(my $fh, $path, Fcntl::O_RDWR() | Fcntl::O_CREAT(), 0600) or die "record: $!\n";
        truncate($fh, 0);
        syswrite($fh, $line);
        ready(bytes_of($in->{ready})) if defined $in->{ready};
        util::sleep_ms($hold) if $hold;
        close $fh;
        return '{"record":' . jstr($line) . '}';
    }
    if ($op eq 'flock') {
        util::mkdir_p(util::dirname($path));
        sysopen(my $fh, $path, Fcntl::O_RDWR() | Fcntl::O_CREAT(), 0600) or die "flock: $!\n";
        my $locked = flock($fh, Fcntl::LOCK_EX()) ? 1 : 0;
        ready(bytes_of($in->{ready})) if defined $in->{ready};
        util::sleep_ms($hold) if $hold;
        flock($fh, Fcntl::LOCK_UN()) if $locked;
        close $fh;
        return '{"locked":' . ($locked ? 'true' : 'false') . '}';
    }
    if ($op eq 'trylock') {
        util::mkdir_p(util::dirname($path));
        sysopen(my $fh, $path, Fcntl::O_RDWR() | Fcntl::O_CREAT(), 0600) or die "trylock: $!\n";
        if (flock($fh, Fcntl::LOCK_EX() | Fcntl::LOCK_NB())) {
            flock($fh, Fcntl::LOCK_UN());
            close $fh;
            return '{"busy":false}';
        }
        my $busy = $!{EWOULDBLOCK} || $!{EAGAIN};
        close $fh;
        die "trylock: no OS lock\n" unless $busy;
        return '{"busy":true}';
    }
    if ($op eq 'append') {
        my $n = 0;
        my $t0 = util::clock_ms();
        for my $row (@{ $in->{rows} }) { util::append($path, bytes_of($row)); $n++ }
        return '{"rows":' . $n . ',"elapsed_ms":' . (util::clock_ms() - $t0) . '}';
    }
    if ($op eq 'claim') {
        my $mode = $in->{mode} // 0600;
        return '{"created":true}' if util::write_excl($path, bytes_of($in->{data}), $mode);
        # resumeblock::claim's loser: the winner's first word, waited for 500 ms.
        my $read = sub { (util::read_file($path) // '') =~ /^(\S+)/ ? [$1] : undef };
        my $who = util::poll(500, 10, $read) || $read->();
        return '{"created":false,"who":' . ($who ? jstr($who->[0]) : 'null') . '}';
    }
    if ($op eq 'parse') {
        my $p = lock::_parse(bytes_of($in->{data}));
        my $kind = !$p ? 'empty' : !$p->{corrupt} ? 'record' : $p->{native} ? 'cut' : 'corrupt';
        my $f = $kind eq 'cut' ? ',"fields":' . jstr(jsonc::encode_bytes($p->{rec})) : '';
        return '{"kind":"' . $kind . '"' . $f . '}';
    }
    if ($op eq 'start_time') { my $s = identity::start_time($in->{pid}); return '{"v":' . (defined $s ? jstr($s) : 'null') . '}' }
    if ($op eq 'host') { return '{"v":' . do { my $h = identity::host(); utf8::encode($h); jstr($h) } . '}' }
    die "in.op: unknown op $op\n";
}
$| = 1;
while (my $line = <STDIN>) {
    next unless $line =~ /\S/;
    my $d = jsonc::decode($line);
    my $id = jstr(util::to_bytes($d->{id}));
    my $out;
    if (eval { $out = run_op($d->{in}); 1 }) {
        print '{"id":', $id, ',"out":', $out, "}\n";
    } else {
        my $e = $@;
        $e =~ s/\n\z//;
        print '{"id":', $id, ',"error":', jstr(util::to_bytes($e)), "}\n";
    }
}
"##;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Native,
    Perl,
}
use Side::{Native, Perl};

/// Which side caller `k` (from 0) runs on: `mix` None alternates (even Perl, odd native).
fn side_of(mix: Option<Side>, k: usize) -> Side {
    mix.unwrap_or(if k.is_multiple_of(2) { Perl } else { Native })
}

fn mix_name(mix: Option<Side>) -> &'static str {
    match mix {
        Some(Native) => "native",
        Some(Perl) => "perl",
        None => "mixed",
    }
}

// ------------------------------------------------------------------------ the harness's JSON

#[derive(Clone, Debug, PartialEq)]
enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(kv) => kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v),
            _ => None,
        }
    }
    fn s(&self) -> Option<&str> {
        match self {
            J::Str(s) => Some(s),
            _ => None,
        }
    }
    fn n(&self) -> Option<f64> {
        match self {
            J::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn strs(&self) -> Vec<String> {
        match self {
            J::Arr(a) => a.iter().filter_map(|x| x.s().map(str::to_string)).collect(),
            _ => vec!["(not a list)".into()],
        }
    }
}

fn parse(text: &str) -> Result<J, String> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
                self.i += 1;
            }
        }
        fn hex4(&mut self) -> Result<u32, String> {
            let h = self.s.get(self.i..self.i + 4).ok_or("short \\u")?;
            self.i += 4;
            u32::from_str_radix(std::str::from_utf8(h).map_err(|e| e.to_string())?, 16)
                .map_err(|e| e.to_string())
        }
        fn string(&mut self) -> Result<String, String> {
            self.i += 1;
            let mut out = Vec::new();
            loop {
                let c = *self.s.get(self.i).ok_or("open string")?;
                self.i += 1;
                match c {
                    b'"' => return String::from_utf8(out).map_err(|e| e.to_string()),
                    b'\\' => {
                        let e = *self.s.get(self.i).ok_or("open escape")?;
                        self.i += 1;
                        let ch = match e {
                            b'"' => '"',
                            b'\\' => '\\',
                            b'/' => '/',
                            b'b' => '\u{8}',
                            b'f' => '\u{c}',
                            b'n' => '\n',
                            b'r' => '\r',
                            b't' => '\t',
                            b'u' => {
                                let mut u = self.hex4()?;
                                if (0xd800..0xdc00).contains(&u)
                                    && self.s[self.i..].starts_with(b"\\u")
                                {
                                    self.i += 2;
                                    let lo = self.hex4()?;
                                    u = 0x10000 + ((u - 0xd800) << 10) + (lo - 0xdc00);
                                }
                                char::from_u32(u).unwrap_or('\u{fffd}')
                            }
                            _ => return Err("bad escape".into()),
                        };
                        let mut b = [0; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                    }
                    _ => out.push(c),
                }
            }
        }
        fn value(&mut self) -> Result<J, String> {
            self.ws();
            match self.s.get(self.i).ok_or("end of text")? {
                b'{' => {
                    self.i += 1;
                    let mut kv = Vec::new();
                    self.ws();
                    if self.s.get(self.i) == Some(&b'}') {
                        self.i += 1;
                        return Ok(J::Obj(kv));
                    }
                    loop {
                        self.ws();
                        let k = self.string()?;
                        self.ws();
                        if self.s.get(self.i) != Some(&b':') {
                            return Err(format!("no colon at {}", self.i));
                        }
                        self.i += 1;
                        kv.push((k, self.value()?));
                        self.ws();
                        match self.s.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                return Ok(J::Obj(kv));
                            }
                            _ => return Err(format!("bad object at {}", self.i)),
                        }
                    }
                }
                b'[' => {
                    self.i += 1;
                    let mut a = Vec::new();
                    self.ws();
                    if self.s.get(self.i) == Some(&b']') {
                        self.i += 1;
                        return Ok(J::Arr(a));
                    }
                    loop {
                        a.push(self.value()?);
                        self.ws();
                        match self.s.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                return Ok(J::Arr(a));
                            }
                            _ => return Err(format!("bad list at {}", self.i)),
                        }
                    }
                }
                b'"' => self.string().map(J::Str),
                b't' if self.s[self.i..].starts_with(b"true") => {
                    self.i += 4;
                    Ok(J::Bool(true))
                }
                b'f' if self.s[self.i..].starts_with(b"false") => {
                    self.i += 5;
                    Ok(J::Bool(false))
                }
                b'n' if self.s[self.i..].starts_with(b"null") => {
                    self.i += 4;
                    Ok(J::Null)
                }
                _ => {
                    let n = self.s[self.i..]
                        .iter()
                        .take_while(|c| matches!(c, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'))
                        .count();
                    let t = std::str::from_utf8(&self.s[self.i..self.i + n])
                        .map_err(|e| e.to_string())?;
                    self.i += n;
                    t.parse()
                        .map(J::Num)
                        .map_err(|_| format!("bad number {t:?}"))
                }
            }
        }
    }
    let mut p = P {
        s: text.as_bytes(),
        i: 0,
    };
    let v = p.value()?;
    p.ws();
    if p.i != p.s.len() {
        return Err(format!("trailing text at {}", p.i));
    }
    Ok(v)
}

/// A JSON string literal.
fn q(s: &str) -> String {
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

fn qp(p: &Path) -> String {
    q(p.to_str().expect("a UTF-8 temp path"))
}

// ------------------------------------------------------------------------ processes

struct Call {
    side: Side,
    child: Child,
    /// Writes the lines; it ends with them, or with the child.
    feeder: std::thread::JoinHandle<()>,
}

struct Done {
    side: Side,
    /// Per line: Ok(out) or Err(error text).
    answers: Vec<Result<J, String>>,
    stderr: String,
}

fn start_env(side: Side, ins: &[String], env: &[(&str, &str)]) -> Call {
    start_by(&[], side, ins, env)
}

/// `start_env` through the program and arguments of `by`, when there are any.
fn start_by(by: &[&str], side: Side, ins: &[String], env: &[(&str, &str)]) -> Call {
    let mut argv: Vec<std::ffi::OsString> = by.iter().map(Into::into).collect();
    match side {
        Native => {
            argv.extend([bin().into(), "__test".into(), "lock_with".into()]);
            argv.extend(["--root".into(), repo().into()]);
        }
        Perl => {
            let lib = repo().join("plugin/helper/lib");
            argv.extend(["perl".into(), "-I".into(), lib.into()]);
            argv.extend(["-e".into(), DRIVER.into()]);
        }
    }
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..]);
    // LC_ALL=C: on Linux Perl's lstart takes the inherited locale's day and month names where
    // the native one writes C names (src/proc/ident.rs, Day and month names; tests/timefmt.rs
    // checks that difference), so a localized host would fail the start time checks here.
    c.env("STORE_TEST_MODE", "1")
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .env_remove("STORE_TEST_NOW")
        .env_remove("STORE_TEST_CLAUDE_PID")
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().expect("spawn");
    let mut text = String::new();
    for (k, i) in ins.iter().enumerate() {
        text.push_str(&format!("{{\"id\":{},\"in\":{i}}}\n", k + 1));
    }
    // beside the reading in `finish`: the child answers while it reads, so with both pipes full
    // each side would wait for the other
    let mut stdin = child.stdin.take().unwrap();
    let feeder = std::thread::spawn(move || {
        let _ = stdin.write_all(text.as_bytes());
    });
    Call {
        side,
        child,
        feeder,
    }
}

fn start(side: Side, ins: &[String]) -> Call {
    start_env(side, ins, &[])
}

fn finish(c: Call) -> Done {
    let out = c.child.wait_with_output().unwrap();
    c.feeder.join().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let mut answers = Vec::new();
    for line in stdout.lines().filter(|l| !l.trim().is_empty()) {
        let j = parse(line).unwrap_or_else(|e| panic!("{:?}: bad answer {line:?}: {e}", c.side));
        answers.push(match (j.get("out"), j.get("error")) {
            (Some(o), _) => Ok(o.clone()),
            (None, Some(e)) => Err(e.s().unwrap_or("?").to_string()),
            _ => panic!("{:?}: answer without out or error: {line}", c.side),
        });
    }
    Done {
        side: c.side,
        answers,
        stderr,
    }
}

/// One line on one side, waited for.
fn one(side: Side, i: String) -> Result<J, String> {
    let d = finish(start(side, &[i]));
    assert_eq!(d.answers.len(), 1, "{side:?}: {:?} {}", d.answers, d.stderr);
    d.answers.into_iter().next().unwrap()
}

fn kill(mut c: Call) {
    let _ = c.child.kill();
    let _ = c.child.wait();
    let _ = c.feeder.join();
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn wait_for(p: &Path, within: Duration) -> bool {
    let t = Instant::now();
    while t.elapsed() < within {
        if p.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Tmp {
        Tmp(common::fresh_dir(&format!("lock-{name}")))
    }
    fn p(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(p: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).into_owned()
}

fn mode_of(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn linux() -> bool {
    cfg!(target_os = "linux")
}

/// Whether this Perl has Time::HiRes (util.pm's clock_ms counts milliseconds only with it).
fn perl_hires() -> bool {
    static HIRES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HIRES.get_or_init(|| {
        Command::new("perl")
            .args(["-e", "exit(eval { require Time::HiRes; 1 } ? 0 : 1)"])
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// A process that runs for a minute, and a pid that ran and has ended.
fn sleeper() -> Child {
    Command::new("sleep").arg("60").spawn().expect("sleep")
}

/// A sleeper whose pid holds an 8 or a 9, so that pid written with leading zeros (`0189`) is
/// no octal number: procps's `ps -p` reads a leading-zero pid as octal and refuses this one,
/// and macOS's reads it as decimal, the same process. Perl's start time for such a record is
/// then the same on every host, with or without ps (record_forms, the leading-zero forms).
fn sleeper_not_octal() -> Child {
    let mut spare = Vec::new();
    let mut found = None;
    for _ in 0..400 {
        let c = sleeper();
        if c.id().to_string().contains(['8', '9']) {
            found = Some(c);
            break;
        }
        spare.push(c); // kept running until the end, so its pid is not handed out again
    }
    for mut c in spare {
        let _ = c.kill();
        let _ = c.wait();
    }
    found.expect("no sleeper pid with an 8 or a 9 in 400 starts")
}

fn dead_pid() -> u32 {
    let mut c = Command::new("true").spawn().expect("true");
    let pid = c.id();
    c.wait().unwrap();
    pid
}

/// The start time of `pid` from both sides (native proc::ident, Perl identity.pm); they agree.
fn start_time_of(pid: u32) -> String {
    let (native, perl) = start_times(pid);
    assert_eq!(native, perl, "start time of {pid}");
    native.unwrap_or_else(|| panic!("no start time for {pid}"))
}

/// The start time of a process just spawned, once both sides agree on it in two reads 100 ms
/// apart (a guard against a read racing the spawn; /proc field 22 does not move).
fn settled_start_time(pid: u32) -> String {
    let mut last = start_times(pid);
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(100));
        let now = start_times(pid);
        if let (Some(n), Some(p)) = &now
            && n == p
            && now == last
        {
            return n.clone();
        }
        last = now;
    }
    panic!("the start time of {pid} never settled: {last:?}")
}

/// (native, Perl) start time of `pid`.
fn start_times(pid: u32) -> (Option<String>, Option<String>) {
    let n = Command::new(bin())
        .args(["__test", "proc_ident", "--root"])
        .arg(repo())
        .env("STORE_TEST_MODE", "1")
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            let mut i = c.stdin.take().unwrap();
            i.write_all(
                format!("{{\"id\":1,\"in\":{{\"fn\":\"start_time\",\"pid\":{pid}}}}}\n").as_bytes(),
            )?;
            drop(i);
            c.wait_with_output()
        })
        .unwrap();
    let n = parse(String::from_utf8_lossy(&n.stdout).trim()).unwrap();
    let native = n
        .get("out")
        .and_then(|o| o.get("v"))
        .and_then(J::s)
        .map(str::to_string);
    let perl = one(
        Perl,
        format!("{{\"op\":\"start_time\",\"path\":\"-\",\"pid\":{pid}}}"),
    )
    .unwrap();
    let perl = perl.get("v").and_then(J::s).map(str::to_string);
    (native, perl)
}

fn host() -> String {
    one(Perl, "{\"op\":\"host\",\"path\":\"-\"}".into())
        .unwrap()
        .get("v")
        .and_then(J::s)
        .unwrap()
        .to_string()
}

/// An answer of a `with` line as text: `stale=[...]` or `error: ...`.
fn verdict(a: &Result<J, String>) -> String {
    match a {
        Ok(o) => format!(
            "stale={:?}",
            o.get("stale").map(J::strs).unwrap_or_default()
        ),
        Err(e) => format!("error: {e}"),
    }
}

/// Whether another open file holds the OS lock on `lock`, probed from `side` (`trylock`).
fn busy(side: Side, lock: &Path) -> bool {
    let a = one(
        side,
        format!("{{\"op\":\"trylock\",\"path\":{}}}", qp(lock)),
    )
    .unwrap_or_else(|e| panic!("{side:?} trylock: {e}"));
    match a.get("busy") {
        Some(J::Bool(b)) => *b,
        other => panic!("{side:?} trylock: {other:?}"),
    }
}

/// Records only (no holder has the OS lock): waits until `c` holds the flock on `lock`, which
/// it takes before its record loop, so it is inside lock::with and judging the record. False
/// when `c` ended first.
fn seen_in_with(c: &mut Call, lock: &Path, what: &str) -> bool {
    let t = Instant::now();
    loop {
        if c.child.try_wait().unwrap().is_some() {
            return false;
        }
        if busy(Native, lock) {
            return true;
        }
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "{what}: the caller never took the OS lock"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A `with` answer's acquired_after_ms (from just before lock::with, on both sides).
fn acquired_after(o: &J) -> f64 {
    o.get("acquired_after_ms")
        .and_then(J::n)
        .expect("acquired_after_ms")
}

// ------------------------------------------------------------------------ the scenarios

#[test]
fn contention_2_and_8_callers() {
    for (n, rounds) in [(2usize, 3usize), (8, 2)] {
        for mix in [Some(Native), Some(Perl), None] {
            for round in 0..rounds {
                let t = Tmp::new(&format!("cont-{n}-{}-{round}", mix_name(mix)));
                let lock = t.p("w/sid/seq.lock");
                let counter = t.p("seq");
                let at = now_ms() + 1500;
                let calls: Vec<Call> =
                    (0..n)
                        .map(|k| {
                            let ins: Vec<String> = (0..3)
                            .map(|i| {
                                format!(
                                    "{{\"path\":{},\"seq\":{},\"hold_ms\":5,\"wait_ms\":120000{}}}",
                                    qp(&lock),
                                    qp(&counter),
                                    if i == 0 { format!(",\"at_ms\":{at}") } else { String::new() }
                                )
                            })
                            .collect();
                            start(side_of(mix, k), &ins)
                        })
                        .collect();
                let mut seqs = Vec::new();
                for d in calls.into_iter().map(finish) {
                    assert_eq!(d.answers.len(), 3, "{:?}: {}", d.side, d.stderr);
                    for a in &d.answers {
                        let o = a.as_ref().unwrap_or_else(|e| panic!("{:?}: {e}", d.side));
                        assert_eq!(
                            o.get("stale").map(J::strs),
                            Some(vec![]),
                            "{:?} {o:?}",
                            d.side
                        );
                        seqs.push(o.get("seq").and_then(J::n).unwrap() as u64);
                    }
                }
                seqs.sort();
                let want: Vec<u64> = (1..=3 * n as u64).collect();
                assert_eq!(seqs, want, "{n} callers, {}, round {round}", mix_name(mix));
                assert_eq!(read(&lock), "", "the lock is released");
                assert_eq!(read(&counter), format!("{}\n", 3 * n));
            }
        }
    }
}

#[test]
fn the_os_lock_alone_keeps_callers_out() {
    for holder in [Native, Perl] {
        for caller in [Native, Perl] {
            let t = Tmp::new(&format!("norec-{holder:?}-{caller:?}"));
            let lock = t.p("seq.lock");
            let ready = t.p("ready");
            let h = start(
                holder,
                &[format!(
                    "{{\"op\":\"flock\",\"path\":{},\"ready\":{},\"hold_ms\":60000}}",
                    qp(&lock),
                    qp(&ready)
                )],
            );
            assert!(
                wait_for(&ready, Duration::from_secs(60)),
                "{holder:?} holder never locked"
            );
            // On the wall clock, which the helpers' waits read (util::clock_ms).
            let t0 = now_ms();
            let a = one(
                caller,
                format!("{{\"path\":{},\"wait_ms\":600}}", qp(&lock)),
            );
            assert_eq!(
                a,
                Err("lock-timeout".into()),
                "holder {holder:?}, caller {caller:?}"
            );
            let took = now_ms() - t0;
            if caller == Perl && !perl_hires() {
                // perl-base (debian:bookworm-slim) has no Time::HiRes: util::clock_ms counts
                // whole seconds there, so Perl's wait ends at the next second (0-1000 ms here).
                eprintln!("Perl without Time::HiRes: holder {holder:?}, its wait took {took} ms");
            } else {
                assert!(
                    took >= 600,
                    "holder {holder:?}, caller {caller:?}: {took} ms"
                );
            }
            assert_eq!(read(&lock), "", "the caller wrote no record");
            kill(h);
        }
    }
}

#[test]
fn a_live_holder_keeps_its_lock_and_record() {
    for holder in [Native, Perl] {
        for caller in [Native, Perl] {
            let t = Tmp::new(&format!("live-{holder:?}-{caller:?}"));
            let lock = t.p("seq.lock");
            let ready = t.p("ready");
            let h = start(
                holder,
                &[format!(
                    "{{\"path\":{},\"ready\":{},\"hold_ms\":60000,\"actor\":\"main\"}}",
                    qp(&lock),
                    qp(&ready)
                )],
            );
            assert!(
                wait_for(&ready, Duration::from_secs(60)),
                "{holder:?} holder never got in"
            );
            // W-LOCK-1's test: another process reads the record while the lock is held.
            let peek = read(&lock);
            let rec = parse(peek.trim_end()).unwrap_or_else(|e| panic!("{peek:?}: {e}"));
            assert_eq!(rec.get("pid").and_then(J::n), Some(f64::from(h.child.id())));
            assert_eq!(rec.get("actor").and_then(J::s), Some("main"));
            // W-LOCK-3: the record carries the holder's start time, so a reused pid is told
            // apart.
            let lstart = rec.get("pid_lstart").and_then(J::s).map(str::to_string);
            assert_eq!(
                lstart,
                Some(start_time_of(h.child.id())),
                "holder {holder:?}: pid_lstart"
            );

            // The OS lock itself is held while f runs, seen from the other side: a with() that
            // let go of it after writing its record would still keep this caller out by the
            // record alone wherever the liveness check works (a caller whose check fails, as
            // Perl with no ps, would then take over a live holder).
            assert!(
                busy(caller, &lock),
                "holder {holder:?}, prober {caller:?}: the OS lock is free inside f"
            );
            let a = one(
                caller,
                format!("{{\"path\":{},\"wait_ms\":600}}", qp(&lock)),
            );
            assert_eq!(
                a,
                Err("lock-timeout".into()),
                "holder {holder:?}, caller {caller:?}"
            );
            assert_eq!(read(&lock), peek, "the holder's record stays");
            assert!(
                busy(caller, &lock),
                "holder {holder:?}, prober {caller:?}: the OS lock is free inside f"
            );
            kill(h);
            assert!(
                !busy(caller, &lock),
                "holder {holder:?}, prober {caller:?}: the OS lock held after the kill"
            );
        }
    }
}

#[test]
fn a_live_record_is_never_broken() {
    // The holder of lock-record-live: its true record, no OS lock, still running.
    for holder in [Native, Perl] {
        for caller in [Native, Perl] {
            let t = Tmp::new(&format!("rec-{holder:?}-{caller:?}"));
            let lock = t.p("seq.lock");
            let ready = t.p("ready");
            let h = start(
                holder,
                &[format!(
                    "{{\"op\":\"record\",\"path\":{},\"ready\":{},\"hold_ms\":60000,\"actor\":\"main\"}}",
                    qp(&lock),
                    qp(&ready)
                )],
            );
            assert!(
                wait_for(&ready, Duration::from_secs(60)),
                "{holder:?} holder never wrote"
            );
            let before = read(&lock);
            let a = one(
                caller,
                format!("{{\"path\":{},\"wait_ms\":800}}", qp(&lock)),
            );
            assert_eq!(
                a,
                Err("lock-timeout".into()),
                "holder {holder:?}, caller {caller:?}"
            );
            assert_eq!(read(&lock), before, "the record stays the holder's");

            kill(h);
        }
    }
    // A `sleep`'s record, its start time read once both sides agree.
    let mut s = sleeper();
    let lstart = settled_start_time(s.id());
    let host = host();
    let rec = format!(
        "{{\"actor\":\"main\",\"host\":{},\"pid\":{},\"pid_lstart\":{},\"sid\":\"s\",\"ts\":\"2026-10-21T14:05:12Z\"}}\n",
        q(&host),
        s.id(),
        q(&lstart)
    );
    for caller in [Native, Perl] {
        let t = Tmp::new(&format!("sleeper-{caller:?}"));
        let lock = t.p("seq.lock");
        let a = one(
            caller,
            format!(
                "{{\"path\":{},\"preset\":{},\"wait_ms\":600}}",
                qp(&lock),
                q(&rec)
            ),
        );
        assert_eq!(a, Err("lock-timeout".into()), "{caller:?}");
        assert_eq!(read(&lock), rec);
    }
    let _ = s.kill();
    let _ = s.wait();
}

/// W-LOCK-4 rule (c), the check R0b's Windows run does through `__test lock_with`
/// (platform.json W-LOCK-4 `also`), here under Windows rules (`"os":"windows"`) on unix:
/// a Perl holder's fixture record (no impl, no start time, an ended pid, a fresh ts) is
/// cannot-check, so the caller waits, then lock-timeout, no stale, the record kept. The same
/// record under unix rules is stale [dead]; a native Windows record (`impl` native-win) with
/// that pid is stale [dead] under Windows rules too (rule (b)); the record a native caller
/// writes under Windows rules carries it. Native only (Perl has no Windows rules).
#[test]
fn w_lock_4_windows_rules_wait_on_a_foreign_record() {
    let mut c = Command::new("true").spawn().unwrap();
    let ended = c.id();
    c.wait().unwrap();
    let host = host();
    // a fresh ts: the one a native record written now carries
    let ts = {
        let t = Tmp::new("w-lock-4-ts");
        let a = one(
            Native,
            format!("{{\"op\":\"record\",\"path\":{}}}", qp(&t.p("r"))),
        );
        let line = a.unwrap().get("record").and_then(J::s).unwrap().to_string();
        let at = line.find("\"ts\":\"").unwrap() + 6;
        let end = line[at..].find('"').unwrap() + at;
        line[at..end].to_string()
    };
    let fixture = format!(
        "{{\"actor\":\"unknown\",\"host\":{},\"pid\":{ended},\"pid_lstart\":null,\"sid\":\"perl-holder\",\"ts\":\"{ts}\"}}\n",
        q(&host)
    );
    let native = fixture.replace("\"host\"", "\"impl\":\"native-win\",\"host\"");
    for (rec, os, want) in [
        (&fixture, "windows", Err("lock-timeout".to_string())),
        (&fixture, "unix", Ok(vec!["dead".to_string()])),
        (&native, "windows", Ok(vec!["dead".to_string()])),
    ] {
        let t = Tmp::new(&format!("w-lock-4-{os}-{}", rec.len()));
        let lock = t.p("seq.lock");
        let a = one(
            Native,
            format!(
                "{{\"path\":{},\"preset\":{},\"wait_ms\":300,\"os\":\"{os}\",\"peek\":true}}",
                qp(&lock),
                q(rec)
            ),
        );
        match want {
            Err(e) => {
                assert_eq!(a, Err(e), "{os}");
                assert_eq!(read(&lock), *rec, "{os}: the record kept");
            }
            Ok(stale) => {
                let o = a.unwrap_or_else(|e| panic!("{os}: {e}"));
                assert_eq!(o.get("stale").map(J::strs), Some(stale), "{os}");
                let mine = o.get("record").and_then(J::s).unwrap();
                assert_eq!(
                    mine.contains("\"impl\":\"native-win\""),
                    os == "windows",
                    "{mine}"
                );
            }
        }
    }
}

#[test]
fn a_killed_holder_is_taken_over_as_dead() {
    for holder in [Native, Perl] {
        for caller in [Native, Perl] {
            for delay in [0u64, 400] {
                let t = Tmp::new(&format!("killed-{holder:?}-{caller:?}-{delay}"));
                let lock = t.p("seq.lock");
                let ready = t.p("ready");
                let h = start(
                    holder,
                    &[format!(
                        "{{\"path\":{},\"ready\":{},\"hold_ms\":60000}}",
                        qp(&lock),
                        qp(&ready)
                    )],
                );
                assert!(
                    wait_for(&ready, Duration::from_secs(60)),
                    "{holder:?} holder never got in"
                );
                let hpid = h.child.id();
                let c = start(
                    caller,
                    &[format!("{{\"path\":{},\"wait_ms\":60000}}", qp(&lock))],
                );
                std::thread::sleep(Duration::from_millis(delay));
                let killed = Instant::now();
                kill(h);
                let d = finish(c);
                let took = killed.elapsed();
                let o = d.answers[0]
                    .as_ref()
                    .unwrap_or_else(|e| panic!("holder {holder:?} caller {caller:?}: {e}"));
                let stale = o.get("stale").map(J::strs);
                let what =
                    format!("holder {holder:?} (pid {hpid}) caller {caller:?} delay {delay}");
                assert_eq!(stale, Some(vec!["dead".to_string()]), "{what}");

                assert_eq!(read(&lock), "", "released");
                eprintln!(
                    "killed holder {holder:?} caller {caller:?} delay {delay} ms: the caller ended {} ms after the kill",
                    took.as_millis()
                );
            }
        }
    }
}

/// A Perl helper that finds no `ps` (and on Linux no /proc) writes no start time, where the native
/// one always has it (README, accepted differences). Neither way round does a running holder look
/// ended: a record with no start time rests on the pid alone, and a start time that the reader
/// cannot check is no difference.
#[test]
fn a_start_time_one_helper_cannot_read_leaves_the_holder_live() {
    let t = Tmp::new("no-ps");
    let perl = Command::new("perl")
        .args(["-MConfig", "-e", "print $Config{perlpath}"])
        .output()
        .unwrap();
    std::fs::create_dir(t.p("bin")).unwrap();
    std::fs::create_dir(t.p("proc")).unwrap();
    let perl = String::from_utf8(perl.stdout).unwrap();
    std::os::unix::fs::symlink(perl, t.p("bin/perl")).unwrap();
    let (bin, proc) = (t.p("bin"), t.p("proc"));
    let blind = [
        ("PATH", bin.to_str().unwrap()),
        ("STORE_TEST_PROC_ROOT", proc.to_str().unwrap()),
    ];
    // (the holder and whether it writes a start time, the caller): `blind` is the Perl side
    for (holder, caller) in [
        ((Perl, false), (Native, true)),
        ((Perl, false), (Perl, true)),
        ((Perl, false), (Perl, false)),
        ((Native, true), (Perl, false)),
        ((Perl, true), (Perl, false)),
    ] {
        let what = format!("holder {holder:?}, caller {caller:?}");
        let env = |sees: bool| if sees { &[][..] } else { &blind[..] };
        let name = format!("{holder:?}-{caller:?}").replace(['(', ')', ',', ' '], "");
        let (lock, ready) = (t.p(&name), t.p(&format!("{name}.ready")));
        // the record without the OS lock, so it alone keeps the caller out
        let hold = format!(
            "{{\"op\":\"record\",\"path\":{},\"ready\":{},\"hold_ms\":60000}}",
            qp(&lock),
            qp(&ready)
        );
        let h = start_env(holder.0, &[hold], env(holder.1));
        assert!(
            wait_for(&ready, Duration::from_secs(60)),
            "{what}: no record"
        );
        let record = read(&lock);
        assert_eq!(
            record.contains("\"pid_lstart\":null"),
            !holder.1,
            "{what}: {record}"
        );
        let call = format!("{{\"path\":{},\"wait_ms\":100}}", qp(&lock));
        let d = finish(start_env(caller.0, &[call], env(caller.1)));
        assert_eq!(verdict(&d.answers[0]), "error: lock-timeout", "{what}");
        assert_eq!(read(&lock), record, "{what}: the holder's record stays");
        kill(h);
    }
}

#[test]
fn a_zombie_holder_answers_per_os() {
    // The window a_killed_holder_is_taken_over_as_dead races through, held open: the holder
    // killed and left unreaped (a zombie: its flock let go, its pid still there) for 1.5 s.
    for holder in [Native, Perl] {
        for caller in [Native, Perl] {
            let t = Tmp::new(&format!("zombie-{holder:?}-{caller:?}"));
            let lock = t.p("seq.lock");
            let ready = t.p("ready");
            let mut h = start(
                holder,
                &[format!(
                    "{{\"path\":{},\"ready\":{},\"hold_ms\":60000}}",
                    qp(&lock),
                    qp(&ready)
                )],
            );
            assert!(
                wait_for(&ready, Duration::from_secs(60)),
                "{holder:?} holder never got in"
            );
            let rec = read(&lock);
            let mut c = start(
                caller,
                &[format!("{{\"path\":{},\"wait_ms\":60000}}", qp(&lock))],
            );
            std::thread::sleep(Duration::from_millis(300));
            let what = format!("holder {holder:?} caller {caller:?}");
            assert!(
                c.child.try_wait().unwrap().is_none(),
                "{what}: the caller ended while the holder ran"
            );
            h.child.kill().unwrap();
            // The zombie still has its pid and its start time, in both helpers: alive, so
            // the caller waits until the reap, then takes over as dead.
            std::thread::sleep(Duration::from_millis(1500));
            assert!(
                c.child.try_wait().unwrap().is_none(),
                "{what}: the caller took over a zombie"
            );
            assert_eq!(read(&lock), rec, "{what}: the zombie's record stays");
            let _ = h.child.wait();
            let reaped = Instant::now();
            let d = finish(c);
            let stale = d.answers[0]
                .as_ref()
                .ok()
                .and_then(|o| o.get("stale"))
                .map(J::strs);
            assert_eq!(
                stale,
                Some(vec!["dead".to_string()]),
                "{what}: {:?}",
                d.answers
            );
            eprintln!(
                "zombie {what}: the caller ended {} ms after the reap",
                reaped.elapsed().as_millis()
            );

            assert_eq!(read(&lock), "", "{what}: released");
        }
    }
}

#[test]
fn a_record_holder_that_ends_is_taken_over() {
    // Records only (no OS lock on either side: the holder wrote its record and let go of the
    // flock): the caller re-reads the record while it waits, and takes over once the holder
    // is gone.
    for holder in [Native, Perl] {
        for caller in [Native, Perl] {
            let t = Tmp::new(&format!("recgone-{holder:?}-{caller:?}"));
            let lock = t.p("seq.lock");
            let ready = t.p("ready");
            let h = start(
                holder,
                &[format!(
                    "{{\"op\":\"record\",\"path\":{},\"ready\":{},\"hold_ms\":60000}}",
                    qp(&lock),
                    qp(&ready)
                )],
            );
            assert!(
                wait_for(&ready, Duration::from_secs(60)),
                "{holder:?} holder never wrote"
            );
            let what = format!("holder {holder:?} caller {caller:?}");
            let mut c = start(
                caller,
                &[format!("{{\"path\":{},\"wait_ms\":10000}}", qp(&lock))],
            );
            // The caller must meet the live record before the holder ends, or this checks
            // nothing (a caller that read the record once would pass): it is seen holding the
            // flock, so inside lock::with, then has 400 ms for its owner record and first read.
            let waiting = seen_in_with(&mut c, &lock, &what);
            assert!(waiting, "{what}: the caller ended before the holder did");
            std::thread::sleep(Duration::from_millis(400));
            kill(h);
            let d = finish(c);
            let o = d.answers[0]
                .as_ref()
                .unwrap_or_else(|e| panic!("{what}: {e}"));
            let stale = o.get("stale").map(J::strs);
            if stale == Some(vec!["dead".to_string()]) && (caller == Native || perl_hires()) {
                assert!(
                    acquired_after(o) >= 400.0,
                    "{what}: got in {} ms after it started, before the holder ended",
                    acquired_after(o)
                );
            }
            assert_eq!(stale, Some(vec!["dead".to_string()]), "{what}");

            assert_eq!(read(&lock), "", "{what}: released");
        }
    }
    // A live record (a settled `sleep`'s) cleared while the caller waits: the caller reads the
    // file again and goes in, no lock_stale.
    let mut s = sleeper();
    let rec = format!(
        "{{\"actor\":\"main\",\"host\":{},\"pid\":{},\"pid_lstart\":{},\"sid\":\"s\",\"ts\":\"2026-10-21T14:05:12Z\"}}\n",
        q(&host()),
        s.id(),
        q(&settled_start_time(s.id()))
    );
    for caller in [Native, Perl] {
        let t = Tmp::new(&format!("recclear-{caller:?}"));
        let lock = t.p("seq.lock");
        std::fs::write(&lock, &rec).unwrap();
        let what = format!("cleared record, caller {caller:?}");
        let mut c = start(
            caller,
            &[format!("{{\"path\":{},\"wait_ms\":10000}}", qp(&lock))],
        );
        // As above: seen inside lock::with first, so it met the record (a read-once caller
        // would time out here; one that came late would pass without testing the re-read).
        assert!(
            seen_in_with(&mut c, &lock, &what),
            "{what}: the caller ended before the record was cleared"
        );
        std::thread::sleep(Duration::from_millis(400));
        std::fs::write(&lock, "").unwrap();
        let d = finish(c);
        let o = d.answers[0]
            .as_ref()
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        let stale = o.get("stale").map(J::strs);
        assert_eq!(stale, Some(vec![]), "{what}");
        if caller == Native || perl_hires() {
            assert!(
                acquired_after(o) >= 400.0,
                "{what}: got in {} ms after it started, before the record was cleared",
                acquired_after(o)
            );
        }
        assert_eq!(read(&lock), "", "{caller:?}: released");
    }
    let _ = s.kill();
    let _ = s.wait();
}

#[test]
fn a_reused_pid_is_stale_start_time() {
    let mut s = sleeper();
    let host = host();
    let rec = format!(
        "{{\"actor\":\"main\",\"host\":{},\"pid\":{},\"pid_lstart\":\"Tue Oct 21 08:00:00 2026\",\"sid\":\"s\",\"ts\":\"2026-10-21T14:05:12Z\"}}\n",
        q(&host),
        s.id()
    );
    for caller in [Native, Perl] {
        let t = Tmp::new(&format!("reused-{caller:?}"));
        let lock = t.p("seq.lock");
        let t0 = Instant::now();
        let a = one(
            caller,
            format!(
                "{{\"path\":{},\"preset\":{},\"wait_ms\":60000}}",
                qp(&lock),
                q(&rec)
            ),
        );
        assert_eq!(verdict(&a), "stale=[\"start-time\"]", "{caller:?}");
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "taken over at once, not after a wait"
        );
        assert_eq!(read(&lock), "");
    }
    let _ = s.kill();
    let _ = s.wait();
}

/// Planted records and the answer of both helpers.
fn record_forms() -> Vec<(&'static str, &'static str, &'static str)> {
    let none = "stale=[]";
    let corrupt = "stale=[\"corrupt\"]";
    let dead = "stale=[\"dead\"]";
    let start = "stale=[\"start-time\"]";
    let wait = "error: lock-timeout";
    vec![
        ("empty", "", none),
        ("white space", " \t\n\r\u{b}\u{c}", none),
        ("a high byte", "$B64:oA==", corrupt),
        ("not JSON", "{oops", corrupt),
        ("a list", "[1]", corrupt),
        ("a string", "\"s\"", corrupt),
        ("a number", "1", corrupt),
        ("null", "null", corrupt),
        ("an empty object", "{}", dead),
        ("corrupt 1", r#"{"corrupt":1,"pid":$LIVE}"#, wait),
        ("corrupt 0", r#"{"corrupt":0,"pid":$DEAD}"#, dead),
        ("corrupt \"0\"", r#"{"corrupt":"0","pid":$LIVE}"#, wait),
        ("corrupt \"0.0\"", r#"{"corrupt":"0.0","pid":$LIVE}"#, wait),
        ("corrupt \"\"", r#"{"corrupt":"","pid":$DEAD}"#, dead),
        ("corrupt false", r#"{"corrupt":false,"pid":$LIVE}"#, wait),
        ("corrupt true", r#"{"corrupt":true}"#, dead),
        ("corrupt []", r#"{"corrupt":[]}"#, dead),
        ("corrupt null", r#"{"corrupt":null,"pid":$DEAD}"#, dead),
        ("corrupt 0.0", r#"{"corrupt":0.0,"pid":$DEAD}"#, dead),
        ("dead", r#"{"pid":$DEAD,"host":"$HOST"}"#, dead),
        ("dead, as a string", r#"{"pid":"$DEAD"}"#, dead),
        ("live", r#"{"pid":$LIVE}"#, wait),
        ("live, as a string", r#"{"pid":"$LIVE"}"#, wait),
        (
            "live, its start",
            r#"{"pid":$LIVE,"pid_lstart":"$LSTART","host":"$HOST"}"#,
            wait,
        ),
        (
            "live, empty start",
            r#"{"pid":$LIVE,"pid_lstart":""}"#,
            wait,
        ),
        (
            "live, null start",
            r#"{"pid":$LIVE,"pid_lstart":null}"#,
            wait,
        ),
        (
            "live, another start",
            r#"{"pid":$LIVE,"pid_lstart":"Tue Oct 21 08:00:00 2026"}"#,
            start,
        ),
        (
            "live, a number as start",
            r#"{"pid":$LIVE,"pid_lstart":5}"#,
            start,
        ),
        (
            "live, true as start",
            r#"{"pid":$LIVE,"pid_lstart":true}"#,
            start,
        ),
        (
            "live, a list as start",
            r#"{"pid":$LIVE,"pid_lstart":[]}"#,
            start,
        ),
        (
            // 0.1.17's identity::liveness reads `\A\d+\z`: `123\n` is gone, so the
            // record is stale (its pid runs: start-time)
            "live, a newline after",
            r#"{"pid":"$LIVE\n"}"#,
            dead,
        ),
        (
            // the same with a start time: liveness decides first (0.1.11's alive-unknown,
            // an undef start time for `123\n`, no longer counts)
            "live, a newline after, its start",
            r#"{"pid":"$LIVE\n","pid_lstart":"$LSTART"}"#,
            dead,
        ),
        // A leading zero: native reads /proc/123. Linux's procfs has no /proc/0123, so Perl's
        // identity::start_time asks `ps -o lstart= -p 0123`, and procps reads that pid list as
        // octal (0123 is pid 83). $LIVE holds an 8 or a 9 (sleeper_not_octal), so no octal
        // reading exists: ps refuses the list, or there is no ps, the start is unknown and
        // counts as live: wait, as native. Where 0$LIVE is octal and names another running
        // process, Perl takes that process's start (src/lock.rs, accepted differences;
        // a_leading_zero_pid_gives_perl_what_ps_names).
        (
            "live, a leading zero, its start",
            r#"{"pid":"0$LIVE","pid_lstart":"$LSTART"}"#,
            wait,
        ),
        (
            "live, two leading zeros, its start",
            r#"{"pid":"00$LIVE","pid_lstart":"$LSTART"}"#,
            wait,
        ),
        ("live, a leading zero", r#"{"pid":"0$LIVE"}"#, wait),
        ("live, a space before", r#"{"pid":" $LIVE"}"#, dead),
        ("live, a plus before", r#"{"pid":"+$LIVE"}"#, dead),
        ("live, .0", r#"{"pid":$LIVE.0}"#, wait),
        ("live, .5", r#"{"pid":$LIVE.5}"#, dead),
        ("pid 0", r#"{"pid":0}"#, start),
        ("pid \"0\"", r#"{"pid":"0"}"#, start),
        ("pid -1", r#"{"pid":-1}"#, dead),
        ("pid -99999999", r#"{"pid":-99999999}"#, dead),
        ("pid 1e20", r#"{"pid":1e20}"#, dead),
        ("pid 99999999999", r#"{"pid":99999999999}"#, dead),
        ("pid 2^32+1", r#"{"pid":4294967297}"#, wait),
        (
            // kill(0) on pid 1 (Perl's IV cut to a pid_t), then an undef start time: alive
            "pid 2^32+1, a start",
            r#"{"pid":4294967297,"pid_lstart":"x"}"#,
            wait,
        ),
        ("pid past i64", r#"{"pid":"99999999999999999999"}"#, wait),
        (
            // kill(0, -1), then an undef start time: alive (alive-unknown)
            "pid past i64, a start",
            r#"{"pid":"99999999999999999999","pid_lstart":"x"}"#,
            wait,
        ),
        (
            "another host, dead",
            r#"{"pid":$DEAD,"host":"elsewhere.invalid"}"#,
            wait,
        ),
        (
            "another host, live",
            r#"{"pid":$LIVE,"host":"elsewhere.invalid"}"#,
            wait,
        ),
        ("a number as host", r#"{"pid":$DEAD,"host":5}"#, wait),
        ("an empty host", r#"{"pid":$DEAD,"host":""}"#, wait),
        ("true as host", r#"{"pid":$DEAD,"host":true}"#, wait),
        ("a null host", r#"{"pid":$DEAD,"host":null}"#, dead),
        ("a non-ASCII host", r#"{"pid":$DEAD,"host":"hé"}"#, wait),
        ("this pid", r#"{"pid":$SELF}"#, wait),
        ("this pid, as a string", r#"{"pid":"$SELF"}"#, wait),
        (
            "this pid, another start",
            r#"{"pid":$SELF,"pid_lstart":"x"}"#,
            start,
        ),
        (
            "this pid, another host",
            r#"{"pid":$SELF,"host":"elsewhere.invalid"}"#,
            wait,
        ),
        (
            "this pid and text, another host",
            r#"{"pid":"$SELFabc","host":"elsewhere.invalid"}"#,
            wait,
        ),
        (
            "true, another host",
            r#"{"pid":true,"host":"elsewhere.invalid"}"#,
            wait,
        ),
        (
            "false, another host",
            r#"{"pid":false,"host":"elsewhere.invalid"}"#,
            wait,
        ),
        (
            "a list, another host",
            r#"{"pid":[1],"host":"elsewhere.invalid"}"#,
            wait,
        ),
        (
            "two pids, the dead last",
            r#"{"pid":$LIVE,"pid":$DEAD}"#,
            dead,
        ),
        (
            "two pids, the live last",
            r#"{"pid":$DEAD,"pid":$LIVE}"#,
            wait,
        ),
        (
            "this pid, this host",
            r#"{"pid":$SELF,"host":"$HOST"}"#,
            none,
        ),
        (
            "this pid as a string, this host",
            r#"{"pid":"$SELF","host":"$HOST"}"#,
            none,
        ),
        (
            "this pid and host, null start",
            r#"{"pid":$SELF,"pid_lstart":null,"host":"$HOST"}"#,
            none,
        ),
        (
            "this pid and host, empty start",
            r#"{"pid":$SELF,"pid_lstart":"","host":"$HOST"}"#,
            wait,
        ),
        (
            "this pid and host, another start",
            r#"{"pid":$SELF,"pid_lstart":"x","host":"$HOST"}"#,
            start,
        ),
        (
            "native, dead",
            r#"{"pid":$DEAD,"host":"$HOST","impl":"native-win"}"#,
            wait,
        ),
        (
            "native, another start",
            r#"{"pid":$LIVE,"pid_lstart":"x","impl":"native-win"}"#,
            wait,
        ),
        ("native, no pid", r#"{"impl":"native-win"}"#, wait),
        (
            "native, corrupt",
            r#"{"impl":"native-win","corrupt":true}"#,
            wait,
        ),
        (
            "native by its start",
            r#"{"pid":$DEAD,"impl":"native-win-2"}"#,
            wait,
        ),
        ("impl native", r#"{"pid":$DEAD,"impl":"native"}"#, dead),
        ("impl null", r#"{"pid":$DEAD,"impl":null}"#, dead),
        (
            "impl a list",
            r#"{"pid":$DEAD,"impl":["native-win"]}"#,
            dead,
        ),
        ("native, cut", r#"{"impl":"native-win","pid":$DEAD"#, wait),
        ("native, impl cut", r#"{"actor":"a","impl":"nat"#, wait),
        (
            "ours, cut",
            r#"{"actor":"a","host":"$HOST","pid":$DEAD,"pid_lst"#,
            corrupt,
        ),
        (
            "pid null, cut",
            r#"{"actor":"a","host":"$HOST","pid":null,"#,
            wait,
        ),
        ("pid abc", r#"{"pid":"abc"}"#, dead),
        ("pid \"\"", r#"{"pid":""}"#, dead),
        ("pid 12abc", r#"{"pid":"12abc"}"#, dead),
        ("pid 0x10", r#"{"pid":"0x10"}"#, dead),
        ("pid true", r#"{"pid":true}"#, dead),
        ("pid false", r#"{"pid":false}"#, dead),
        ("pid a list", r#"{"pid":[1]}"#, dead),
        ("pid an object", r#"{"pid":{"a":1}}"#, dead),
    ]
}

#[test]
fn record_forms_answer_as_perl() {
    let mut live = sleeper_not_octal();
    let lstart = settled_start_time(live.id());
    let host = host();
    let dead = dead_pid();
    let t = Tmp::new("forms");
    let forms = record_forms();
    let ins = |side: Side| -> Vec<String> {
        forms
            .iter()
            .enumerate()
            .map(|(k, (_, tmpl, _))| {
                let text = tmpl
                    .replace("$DEAD", &dead.to_string())
                    .replace("$LIVE", &live.id().to_string())
                    .replace("$LSTART", &lstart)
                    .replace("$HOST", &host);
                let preset = match text.strip_prefix("$B64:") {
                    Some(b) => format!("{{\"$b64\":{}}}", q(b)),
                    None => q(&text),
                };
                let lock = t.p(&format!("{side:?}/{k}/seq.lock"));
                format!(
                    "{{\"path\":{},\"preset\":{preset},\"wait_ms\":80}}",
                    qp(&lock)
                )
            })
            .collect()
    };
    let (n, p) = (start(Native, &ins(Native)), start(Perl, &ins(Perl)));
    let (n, p) = (finish(n), finish(p));
    assert_eq!(n.answers.len(), forms.len(), "native: {}", n.stderr);
    assert_eq!(p.answers.len(), forms.len(), "perl: {}", p.stderr);
    assert_eq!(n.stderr, "", "native stderr");
    let mut bad = Vec::new();
    for (k, (name, _, want)) in forms.iter().enumerate() {
        let (nv, pv) = (verdict(&n.answers[k]), verdict(&p.answers[k]));
        if nv != *want || pv != *want {
            bad.push(format!("{name}: native {nv}, perl {pv} (want {want})"));
        }
    }
    let _ = live.kill();
    let _ = live.wait();
    assert!(
        bad.is_empty(),
        "{} of {} forms differ:\n{}",
        bad.len(),
        forms.len(),
        bad.join("\n")
    );
}

/// What each side makes of a text cut short: a native Windows helper's record or not, with the
/// fields that are whole. Records of both helpers' forms, cut after each byte.
#[test]
fn records_cut_short_are_read_alike() {
    let whole = [
        r#"{"actor":"main","host":"h.lan","impl":"native-win","pid":4242,"pid_lstart":null,"sid":"s","ts":"t"}"#,
        r#"{"actor":"main","host":"h.lan","pid":4242,"pid_lstart":"Wed Oct 21 08:00:00 2026","sid":"s","ts":"t"}"#,
        r#"{"pid":4242,"impl":"native-win","extra":{"a":[1,"}\"]"]},"host":"h","b":[],"n":-1.5e3,"z":null,"pid":"77","#,
        "{ \"actor\" : \"m\" , \"host\":\"h\",\t\"impl\" :\n\"native-win-2\" , \"pid\" : 5 ,",
        r#"{"actor":"a","host":"h","pid":4242,"pid_lstart":"x","sid":"s","ts":"t","impl":"native-win","#,
        r#"{"\u0069mpl":"nat\u0069ve-win","p\u00e9":"\u00e9\n\\","sid":"caf\u00e9","pid":4"#,
        r#"{"actor":"a","host":"h","pid":false,"impl":native-win,"#,
        r#"{"actor":"a","impl":["native-win"],"pid":4,"#,
        r#"{"actor":"a","impl":"native","pid":4,"#,
        "{\"actor\":\"caf\u{e9}\",\"host\":\"a\tb\",\"pid\":\"4\",\"x\":true,",
        r#"{"a":1]"#,
        r#"{"a" 1,"#,
        r#"{,"#,
        r#"["impl","native-win"#,
        r#"x{"impl":"native-win""#,
    ];
    let mut texts: Vec<Vec<u8>> = Vec::new();
    for w in whole {
        texts.extend((1..=w.len()).map(|n| w.as_bytes()[..n].to_vec()));
    }
    let b64 = |b: &[u8]| {
        const C: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut o = String::new();
        for c in b.chunks(3) {
            let v = (0..3).fold(0u32, |v, k| v << 8 | u32::from(*c.get(k).unwrap_or(&0)));
            for k in 0..4 {
                let at = (v >> (18 - 6 * k)) & 63;
                o.push(if k <= c.len() {
                    C[at as usize] as char
                } else {
                    '='
                });
            }
        }
        o
    };
    let ins: Vec<String> = texts
        .iter()
        .map(|t| {
            format!(
                r#"{{"op":"parse","path":"-","data":{{"$b64":"{}"}}}}"#,
                b64(t)
            )
        })
        .collect();
    let (n, p) = (finish(start(Native, &ins)), finish(start(Perl, &ins)));
    assert_eq!(n.answers.len(), texts.len(), "native: {}", n.stderr);
    assert_eq!(p.answers.len(), texts.len(), "perl: {}", p.stderr);
    let mut bad = Vec::new();
    let mut cut = 0;
    for (t, (a, b)) in texts.iter().zip(n.answers.iter().zip(&p.answers)) {
        if a != b {
            let t = String::from_utf8_lossy(t);
            bad.push(format!("{t}\n  native {a:?}\n  perl   {b:?}"));
        }
        cut += usize::from(format!("{a:?}").contains("\"cut\""));
    }
    let first = bad[..bad.len().min(20)].join("\n");
    assert!(bad.is_empty(), "{} of {}:\n{first}", bad.len(), texts.len());
    assert!(
        cut > 300,
        "only {cut} texts were read as native records cut short"
    );
    // one whole answer, so a shared mistake does not pass
    let fields = n.answers[whole[0].len() + whole[1].len() + whole[2].len() - 1]
        .as_ref()
        .unwrap();
    assert_eq!(
        fields.get("fields").and_then(J::s),
        Some(r#"{"host":"h","impl":"native-win","n":"-1.5e3","pid":"77","z":null}"#)
    );
}

/// A file size limit stops the write of a record longer than it: the first bytes are in the file,
/// and are taken out again.
#[test]
fn a_record_that_cannot_be_written_is_an_error() {
    let t = Tmp::new("limit");
    // `ulimit -f` counts blocks of 512 or 1,024 bytes
    let by = [
        "/bin/sh",
        "-c",
        "trap '' XFSZ; ulimit -f 1; exec \"$@\"",
        "sh",
    ];
    let says: Vec<String> = [Native, Perl]
        .map(|side| {
            let lock = t.p(&format!("{side:?}.lock"));
            let ran = t.p(&format!("{side:?}.ran"));
            let i = format!(
                r#"{{"path":{},"sid":{},"ready":{},"wait_ms":60000}}"#,
                qp(&lock),
                q(&"s".repeat(5000)),
                qp(&ran)
            );
            let d = finish(start_by(&by, side, &[i], &[]));
            let e = d.answers[0].clone().expect_err("an error");
            let at = format!("lock write {}: ", lock.display());
            assert!(e.starts_with(&at), "{side:?}: {e} {}", d.stderr);
            // the file is there and can be read (`read` gives "" for one that is not)
            let left = std::fs::read(&lock).unwrap_or_else(|e| panic!("{side:?}: {e}"));
            assert_eq!(String::from_utf8_lossy(&left), "", "{side:?}");
            assert!(!ran.exists(), "{side:?}: the callback ran");
            e[at.len()..].to_string()
        })
        .into();
    assert_eq!(says[0], says[1]);
    assert!(!says[0].is_empty());
}

/// Linux: a pid written with leading zeros (`0123`) has no /proc entry (procfs refuses the
/// form), so Perl's identity::start_time asks `ps -o lstart= -p 0123` with the pid as written,
/// and procps reads that list as octal (pid 83): where it names another running process, Perl
/// takes that process's start, and the record is stale (`start-time`) when that start is not
/// the record's pid_lstart (a process started in the same second gives wait), where native
/// reads /proc/123 and waits (src/lock.rs, accepted differences). A stand-in ps answers here, so
/// the verdict does not hang on which pids the host runs: another start gives `start-time`, no
/// answer (no such process, or a list ps refuses) is an unknown start, which counts as live.
#[test]
fn a_leading_zero_pid_gives_perl_what_ps_names() {
    use std::os::unix::fs::PermissionsExt;
    if !linux() {
        return; // macOS has no /proc: every start time there comes from ps, which reads 0123 as 123
    }
    let mut live = sleeper();
    let pid = live.id();
    let lstart = settled_start_time(pid);
    let t = Tmp::new("lead-zero-ps");
    let bin = t.p("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let args = t.p("ps-args"); // beside the folder of the stand-in, which finds it from its own name
    let ps = bin.join("ps");
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut bad = Vec::new();
    for (n, (answer, perl_want)) in [
        ("echo 'Tue Oct 21 08:00:00 2026'", "stale=[\"start-time\"]"),
        ("exit 1", "error: lock-timeout"),
    ]
    .iter()
    .enumerate()
    {
        std::fs::write(
            &ps,
            format!("#!/bin/sh\necho \"$*\" >> \"${{0%/*}}/../ps-args\"\n{answer}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&ps, std::fs::Permissions::from_mode(0o755)).unwrap();
        for lead in ["0", "00"] {
            let rec = format!(r#"{{"pid":"{lead}{pid}","pid_lstart":"{lstart}"}}"#);
            for (side, want) in [(Native, "error: lock-timeout"), (Perl, *perl_want)] {
                let lock = t.p(&format!("{n}/{lead}/{side:?}/seq.lock"));
                let i = format!(
                    "{{\"path\":{},\"preset\":{},\"wait_ms\":80}}",
                    qp(&lock),
                    q(&rec)
                );
                let d = finish(start_env(side, &[i], &[("PATH", path.as_str())]));
                let got = d.answers.first().map(verdict).unwrap_or_default();
                if got != want {
                    bad.push(format!(
                        "ps `{answer}`, pid {lead}{pid}: {side:?} {got} (want {want}) {}",
                        d.stderr
                    ));
                }
            }
        }
    }
    let _ = live.kill();
    let _ = live.wait();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // Perl passed the pid to ps as written (native never asks ps on Linux)
    let asked = read(&args);
    for lead in ["0", "00"] {
        let want = format!("-o lstart= -p {lead}{pid}");
        assert!(
            asked.lines().filter(|l| *l == want).count() == 2,
            "ps calls {asked:?}, want two of {want:?}"
        );
    }
}

#[test]
fn the_record_is_perls_but_pid_and_start_time() {
    let env = [
        ("STORE_TEST_NOW", "2026-10-21T14:05:12+03:00"),
        // A POSIX TZ string, not a zone name: an image without tzdata (ubuntu:24.04) reads
        // Etc/GMT-3 as UTC on both sides.
        ("TZ", "UTC-3"),
    ];
    let t = Tmp::new("bytes");
    let mut texts = Vec::new();
    for side in [Native, Perl] {
        for (op, actor) in [
            ("with", ",\"actor\":\"main\""),
            ("with", ""),
            ("record", ",\"actor\":\"main\""),
        ] {
            let lock = t.p(&format!("{side:?}-{op}-{}.lock", actor.len()));
            let peek = if op == "with" { ",\"peek\":true" } else { "" };
            let c = start_env(
                side,
                &[format!(
                    "{{\"op\":\"{op}\",\"path\":{},\"sid\":\"S1\"{actor}{peek}}}",
                    qp(&lock)
                )],
                &env,
            );
            let pid = c.child.id();
            let d = finish(c);
            let o = d.answers[0]
                .as_ref()
                .unwrap_or_else(|e| panic!("{side:?} {op}: {e}"));
            let rec = o.get("record").and_then(J::s).unwrap().to_string();
            let lstart = start_time_text(&rec);
            let want_pid = format!("\"pid\":{pid},");
            assert!(rec.contains(&want_pid), "{side:?} {op}: {rec}");
            let norm = rec
                .replace(&want_pid, "\"pid\":PID,")
                .replace(&lstart, "LSTART");
            texts.push((format!("{side:?} {op}{actor}"), norm));
        }
    }
    let host = host();
    for (k, (what, norm)) in texts.iter().enumerate() {
        let actor = if k % 3 == 1 { "unknown" } else { "main" };
        let want = format!(
            "{{\"actor\":\"{actor}\",\"host\":{},\"pid\":PID,\"pid_lstart\":LSTART,\"sid\":\"S1\",\"ts\":\"2026-10-21T14:05:12+03:00\"}}\n",
            q(&host)
        );
        assert_eq!(norm, &want, "{what}");
    }
}

/// The `"pid_lstart":...` value's JSON text in a record.
fn start_time_text(rec: &str) -> String {
    let at = rec.find("\"pid_lstart\":").expect("pid_lstart") + "\"pid_lstart\":".len();
    let rest = &rec[at..];
    let end = rest.find(",\"sid\"").expect("sid after pid_lstart");
    rest[..end].to_string()
}

#[test]
fn appends_stay_whole_rows() {
    let pad = "p".repeat(3700);
    for mix in [Some(Native), Some(Perl), None] {
        for round in 0..2 {
            let t = Tmp::new(&format!("append-{}-{round}", mix_name(mix)));
            let log = t.p("watch/sid.jsonl");
            let at = now_ms() + 1500;
            let calls: Vec<Call> = (1..=8)
                .map(|w| {
                    let rows: Vec<String> = (1..=12)
                        .map(|i| q(&format!("{{\"ev\":\"nudge\",\"writer\":{w},\"row\":{i},\"pad\":\"{pad}\"}}\n")))
                        .collect();
                    start(
                        side_of(mix, w - 1),
                        &[format!(
                            "{{\"op\":\"append\",\"path\":{},\"rows\":[{}],\"at_ms\":{at}}}",
                            qp(&log),
                            rows.join(",")
                        )],
                    )
                })
                .collect();
            for d in calls.into_iter().map(finish) {
                let o = d.answers[0]
                    .as_ref()
                    .unwrap_or_else(|e| panic!("{:?}: {e}", d.side));
                assert_eq!(o.get("rows").and_then(J::n), Some(12.0));
            }
            let text = std::fs::read(&log).unwrap();
            assert!(text.ends_with(b"\n"));
            let text = String::from_utf8(text).unwrap();
            let mut seen = BTreeSet::new();
            for line in text.lines() {
                let r = parse(line)
                    .unwrap_or_else(|e| panic!("{}: a torn or merged row: {e}", mix_name(mix)));
                let w = r.get("writer").and_then(J::n).unwrap() as u32;
                let i = r.get("row").and_then(J::n).unwrap() as u32;
                assert!(seen.insert((w, i)), "({w}, {i}) twice");
                assert_eq!(r.get("pad").and_then(J::s).map(str::len), Some(3700));
            }
            assert_eq!(seen.len(), 96, "{}", mix_name(mix));
            assert_eq!(text.lines().count(), 96);
            assert_eq!(mode_of(&log), 0o600);
        }
    }
}

#[test]
fn an_append_waits_for_the_log_lock() {
    // W-LOCK-2: util::append takes the OS lock on the log, so a holder of it keeps an append
    // from the other side out until it lets go.
    for holder in [Native, Perl] {
        for writer in [Native, Perl] {
            let t = Tmp::new(&format!("applock-{holder:?}-{writer:?}"));
            let log = t.p("watch/sid.jsonl");
            let ready = t.p("ready");
            let h = start(
                holder,
                &[format!(
                    "{{\"op\":\"flock\",\"path\":{},\"ready\":{},\"hold_ms\":60000}}",
                    qp(&log),
                    qp(&ready)
                )],
            );
            assert!(
                wait_for(&ready, Duration::from_secs(60)),
                "{holder:?} holder never locked"
            );
            let row = "{\"ev\":\"nudge\"}\n";
            let mut w = start(
                writer,
                &[format!(
                    "{{\"op\":\"append\",\"path\":{},\"rows\":[{}]}}",
                    qp(&log),
                    q(row)
                )],
            );
            std::thread::sleep(Duration::from_millis(1000));
            let what = format!("holder {holder:?} writer {writer:?}");
            assert!(
                w.child.try_wait().unwrap().is_none(),
                "{what}: the append ended under the holder's lock"
            );
            assert_eq!(read(&log), "", "{what}: nothing written under the lock");
            let killed = Instant::now();
            kill(h);
            let d = finish(w);
            let since_kill = killed.elapsed().as_millis() as f64;
            let o = d.answers[0]
                .as_ref()
                .unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(o.get("rows").and_then(J::n), Some(1.0), "{what}");
            // The append began before the holder let go (or a writer still starting at the
            // kill would pass without meeting the lock): it took longer than the time from the
            // kill to its end, by 2 ms more so the ms floors of both clocks cannot let a late
            // writer pass.
            let elapsed = o.get("elapsed_ms").and_then(J::n).expect("elapsed_ms");
            if writer == Perl && !perl_hires() {
                eprintln!(
                    "Perl without Time::HiRes: {what}, append {elapsed} ms, {since_kill} ms after the kill"
                );
            } else {
                assert!(
                    elapsed >= since_kill + 2.0,
                    "{what}: the append took {elapsed} ms, ending {since_kill} ms after the kill: it began after the holder let go"
                );
            }
            assert_eq!(read(&log), row, "{what}");
        }
    }
}

#[test]
fn a_claim_has_one_winner() {
    for n in [2usize, 8] {
        for mix in [Some(Native), Some(Perl), None] {
            for round in 0..5 {
                let t = Tmp::new(&format!("claim-{n}-{}-{round}", mix_name(mix)));
                let claim = t.p("watch/sid/resume-claimed/1a2b3c4d");
                let at = now_ms() + 1200;
                let calls: Vec<Call> = (0..n)
                    .map(|k| {
                        start(
                            side_of(mix, k),
                            &[format!(
                                "{{\"op\":\"claim\",\"path\":{},\"data\":\"chan-{k}\\n\",\"at_ms\":{at}}}",
                                qp(&claim)
                            )],
                        )
                    })
                    .collect();
                let answers: Vec<J> = calls
                    .into_iter()
                    .map(finish)
                    .map(|d| {
                        d.answers[0]
                            .clone()
                            .unwrap_or_else(|e| panic!("{:?}: {e}", d.side))
                    })
                    .collect();
                let winners: Vec<usize> = (0..n)
                    .filter(|&k| answers[k].get("created") == Some(&J::Bool(true)))
                    .collect();
                assert_eq!(
                    winners.len(),
                    1,
                    "{n} callers, {}: {answers:?}",
                    mix_name(mix)
                );
                let won = format!("chan-{}", winners[0]);
                for (k, a) in answers.iter().enumerate() {
                    if k != winners[0] {
                        assert_eq!(a.get("who").and_then(J::s), Some(won.as_str()), "{a:?}");
                    }
                }
                assert_eq!(read(&claim), format!("{won}\n"));
                assert_eq!(mode_of(&claim), 0o600);
            }
        }
    }
}

#[test]
fn errors_are_perls() {
    let t = Tmp::new("errors");
    std::fs::write(t.p("file"), b"x").unwrap();
    std::fs::create_dir_all(t.p("dir")).unwrap();
    let base = t.0.to_str().unwrap().to_string();
    let lines = [
        (
            format!("{{\"path\":{}}}", qp(&t.p("file/x/seq.lock"))),
            format!("mkdir {base}/file: "),
        ),
        (
            format!("{{\"path\":{}}}", qp(&t.p("dir"))),
            format!("lock open {base}/dir: "),
        ),
        (
            format!(
                "{{\"op\":\"append\",\"path\":{},\"rows\":[\"r\\n\"]}}",
                qp(&t.p("dir"))
            ),
            format!("open {base}/dir: "),
        ),
        (
            format!(
                "{{\"op\":\"claim\",\"path\":{},\"data\":\"c\\n\"}}",
                qp(&t.p("file/y"))
            ),
            format!("mkdir {base}/file: "),
        ),
    ];
    let ins: Vec<String> = lines.iter().map(|(i, _)| i.clone()).collect();
    let (n, p) = (finish(start(Native, &ins)), finish(start(Perl, &ins)));
    for (k, (_, prefix)) in lines.iter().enumerate() {
        let ne = n.answers[k].clone().expect_err("native: an error");
        let pe = p.answers[k].clone().expect_err("perl: an error");
        assert!(ne.starts_with(prefix), "native {ne:?}");
        assert_eq!(ne, pe, "line {}", k + 1);
    }
}
