//! userre against plugin/helper/lib/userre.pm. `run`'s decisions are compared over canned children
//! (both sides get the same answers, costs and stops), so no test depends on how fast the machine
//! is; the real thread is tested on what holds at any speed.

use super::*;
use crate::rx::Flags;
use std::path::PathBuf;

fn lib() -> PathBuf {
    crate::testkit::repo_dir().join("plugin/helper/lib")
}

/// A temp folder, removed at the end.
struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        Tmp(crate::testkit::fresh_dir(&format!("userre-{tag}")).unwrap())
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hex(b: &[u8]) -> String {
    crate::sha::hex(b)
}

/// A string's kind and bytes, as the Perl side reads it.
fn tagged(p: &PStr) -> String {
    format!("{}{}", if p.utf8 { 'c' } else { 'b' }, hex(&p.b))
}

/// `unhex` for the Perl scripts: the reverse of `tagged`.
const UNHEX: &str = r#"sub unhex { my $s = pack('H*', substr($_[0], 1)); if ($_[0] =~ /^c/) { utf8::decode($s); utf8::upgrade($s) } return $s }"#;

/// More backtracks than a machine counts within the largest limit (20 s): it ends only an abandoned
/// attempt.
const BACKTRACKS: usize = 1 << 32;

/// Any pattern rx.rs can match: the module does not ask where one is from ([`compile`] does).
fn entry(src: &PStr, at: usize) -> Entry {
    let rx = Rx::with_limit(src, Flags::default(), BACKTRACKS).expect("rx.rs takes it");
    Entry {
        re: Pattern::Re(Arc::new(rx)),
        at,
    }
}

// ------------------------------------------------------------------ run over canned children

/// A canned child: how many patterns answered, then what stopped the next one.
#[derive(Clone, Copy)]
struct Canned {
    got: usize,
    why: Why,
    mid: bool,
    cpu: f64,
    cost: f64,
}

/// Hands out canned children in turn, and notes what it was asked.
struct Script<'a> {
    from: &'a [Canned],
    at: usize,
    trace: String,
}

impl Children for Script<'_> {
    fn run(&mut self, b: &Batch) -> Child {
        let c = self.from[self.at % self.from.len()];
        self.at += 1;
        let n = b.res.len();
        self.trace
            .push_str(&format!(" {n}:{:.9}:{:.9}", b.limit, b.cap));
        let got = c.got.min(n);
        Child {
            got: (0..got)
                .map(|k| vec![Some(k), None, Some(self.at)])
                .collect(),
            cost: c.cost,
            stop: (got < n).then_some(Stop {
                why: c.why,
                mid: c.mid,
                cpu: c.cpu,
            }),
        }
    }
}

/// A session that keeps the rows it is asked for.
struct Rows {
    dir: Option<Vec<u8>>,
    rows: String,
}

impl Session for Rows {
    fn dir(&self) -> Option<Vec<u8>> {
        self.dir.clone()
    }
    fn stopped(&mut self, s: &Stopped) {
        self.rows
            .push_str(&format!(" {}.{}.{}", s.key, s.at, s.why.text()));
    }
}

/// The Perl half: the same script lines, over a `_child` that hands out the same canned children.
const RUN: &str = r#"
use strict; use warnings; no warnings qw(redefine once);
my ($lib, $base) = splice @ARGV, 0, 2;
unshift @INC, $lib;
require "$_.pm" for qw(util sha userre);
our ($DIR, @C, $AT, $TRACE, $ROWS);
sub rc::sid_dir { return $DIR }
sub rc::once { return 1 }
sub rc::emit { my %r = @{ $_[1] }; $ROWS .= " $r{key}.$r{index}.$r{why}" }
*userre::_child = sub {
    my ($e, $from, $to, $job, $until, $limit, $cap) = @_;
    my ($g, $why, $mid, $cpu, $cost) = @{ $C[$AT++ % @C] };
    my $n = $to - $from + 1;
    $TRACE .= sprintf ' %d:%.9f:%.9f', $n, $limit, $cap;
    $g = $n if $g > $n;
    my $r = { got => { map { ($from + $_ => [$_, undef, $AT]) } 0 .. $g - 1 }, ended => 0, cost => $cost };
    return $g == $n ? $r : { %$r, miss => $from + $g, why => $why, mid => $mid, cpu => $cpu };
};
while (my $l = <STDIN>) {
    chomp $l;
    my ($what, @a) = split / /, $l, -1;
    if ($what eq 'new') {    # a new process
        userre::clear();
        ($userre::LIMIT_S, $userre::BUDGET_S, $userre::CEIL_S) = (1, 3, 20);
        userre::limits(map { $_ eq '-' ? undef : $_ } @a) if @a;
    }
    elsif ($what eq 'dir') { $DIR = $a[0] eq '-' ? undef : "$base/$a[0]" }
    elsif ($what eq 'run') {
        my ($key, $tag, $text, $n, $halt, $pats, $kids) = @a;
        my $s = unhex($text) x $n;
        my $at = 0;
        my @e = map { my $p = unhex($_); $at += 2; { re => qr/$p/, at => $at } } split /,/, $pats;
        @C = map { [split /:/, $_] } split /,/, $kids;
        ($AT, $TRACE, $ROWS) = (0, '', '');
        my ($res, $st) = userre::run($key, \@e, sub { }, halt => sub { $_[0] >= $halt }, memo => "$tag\0$s", size => length $s);
        print join(' ', 'V', map { my $v = $res->[$_]; $v ? join(':', map { $_ // '-' } @$v) : '-' } 0 .. $#e), "\n";
        print join(' ', 'S', @$st), "\n", "T$TRACE\n", "R$ROWS\n";
        printf "P %.9f %.9f %.9f", $userre::SPENT, $userre::RSPENT{ticket_pattern} // 0, $userre::GRANT;
        print map({ ' ' . join('.', @$_) } @userre::STOPPED), "\n";
    }
}
"#;

/// The files under `dir`, as `<path> <text>` lines.
fn tree(dir: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else {
                out.push(format!(
                    "{} {:?}",
                    p.strip_prefix(dir).unwrap().display(),
                    String::from_utf8_lossy(&std::fs::read(&p).unwrap())
                ));
            }
        }
    }
    out.sort();
    out
}

/// A fixed sequence of numbers (a linear congruential generator).
struct Seq(u64);

impl Seq {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }
    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

/// One call's script line, and the same call here.
struct Line {
    key: &'static str,
    tag: &'static str,
    text: (PStr, usize),
    halt: usize,
    pats: Vec<PStr>,
    kids: Vec<Canned>,
}

#[test]
fn runs_decisions_match_perl_over_canned_children() {
    enum Step {
        New(Option<(f64, f64, Option<f64>)>),
        Dir(Option<String>),
        Run(Line),
    }
    let mut q = Seq(20_261_224);
    let pats = [
        PStr::ascii("a"),
        PStr::ascii("(b)+$"),
        PStr::ascii(r"\x{100}"),
        PStr::bytes(b"\xe9"),
        PStr::chars("\u{e9}"),
        PStr::ascii("(?x)a #c"),
        PStr::ascii("[x]"),
    ];
    let mut steps = Vec::new();
    for n in 0..260 {
        let l = q.pick(&[
            None,
            sub_limits("log"),
            sub_limits("measure"),
            sub_limits("sweep"),
        ]);
        steps.push(Step::New(l));
        for _ in 0..1 + q.below(6) {
            match q.below(8) {
                0 => steps.push(Step::Dir(None)),
                // few sessions, so a later one finds markers
                1..=3 => steps.push(Step::Dir(Some(format!("s{}", q.below(24))))),
                4 => steps.push(Step::New(l)),
                _ => {}
            }
            let big = n % 10 == 0;
            let text = if big {
                let one = [PStr::ascii("x"), PStr::chars("\u{e9}")][q.below(2)].clone();
                (one, q.pick(&[1 << 20, (1 << 20) - 1, 2_500_000]))
            } else {
                (PStr::ascii("x"), q.pick(&[0, 1, 5, 300, 5000]))
            };
            let kids = (0..1 + q.below(5))
                .map(|_| Canned {
                    got: q.pick(&[0, 0, 1, 2, 9]),
                    why: q.pick(&[
                        Why::Timeout,
                        Why::Timeout,
                        Why::Load,
                        Why::Load,
                        Why::Budget,
                        Why::Error,
                    ]),
                    mid: q.below(5) > 0,
                    cpu: q.pick(&[-0.001, 0.0, 0.0004, 0.03, 0.12, 0.3]),
                    cost: q.pick(&[0.0, 0.001, 0.05, 0.25, 0.39, 1.0, 1.1]),
                })
                .collect();
            steps.push(Step::Run(Line {
                key: q.pick(&["secret_extra_rules", "prod_patterns", TICKET]),
                tag: q.pick(&["spans", "first.1"]),
                text,
                halt: q.pick(&[0, 1, 2, 99, 99]),
                pats: (0..q.below(5))
                    .map(|_| pats[q.below(pats.len())].clone())
                    .collect(),
                kids,
            }));
        }
    }

    let t = Tmp::new("run");
    let base = |side: &str| {
        let d = t.0.join(side);
        std::fs::create_dir_all(d.join("s0/once")).unwrap();
        // a marker with lines that are none, and one of a pattern that never runs
        let m = marker("prod_patterns", &PStr::ascii("(?^:a)"));
        let lines = "4 900\nx\n5 1000000000\n 3 4\n2 90 \n0 101";
        std::fs::write(d.join("s0/once").join(m), lines).unwrap();
        std::fs::write(d.join("s0/once/regex_timeout.x"), "").unwrap();
        d
    };
    let (pb, nb) = (base("perl"), base("native"));
    let num = |v: f64| format!("{v}");
    let mut feed = String::new();
    for s in &steps {
        feed.push_str(&match s {
            Step::New(None) => "new\n".to_string(),
            Step::New(Some((l, b, c))) => {
                format!("new {l} {b} {}\n", c.map_or("-".into(), num))
            }
            Step::Dir(d) => format!("dir {}\n", d.as_deref().unwrap_or("-")),
            Step::Run(r) => {
                let pats: Vec<String> = r.pats.iter().map(tagged).collect();
                let kids: Vec<String> = r
                    .kids
                    .iter()
                    .map(|k| {
                        let mid = u8::from(k.mid);
                        format!("{}:{}:{mid}:{}:{}", k.got, k.why.text(), k.cpu, k.cost)
                    })
                    .collect();
                format!(
                    "run {} {} {} {} {} {} {}\n",
                    r.key,
                    r.tag,
                    tagged(&r.text.0),
                    r.text.1,
                    r.halt,
                    pats.join(","),
                    kids.join(",")
                )
            }
        });
    }
    let script = format!("{UNHEX}{RUN}");
    let args = [lib(), pb.clone()];
    let args = [args[0].as_os_str(), args[1].as_os_str()];
    let Some(out) = crate::rx::perl_run(&script, &args, feed.into_bytes()) else {
        return;
    };
    let perl = String::from_utf8(out).unwrap();

    let mut u = UserRe::default();
    let mut ses = Rows {
        dir: None,
        rows: String::new(),
    };
    let mut native = String::new();
    let mut whys = HashSet::new();
    for s in &steps {
        let r = match s {
            Step::New(l) => {
                u = UserRe::default();
                if let Some((l, b, c)) = *l {
                    u.limits(l, b, c);
                }
                continue;
            }
            Step::Dir(d) => {
                ses.dir = d
                    .as_ref()
                    .map(|d| crate::plat::fs::os_text(nb.join(d).as_os_str()));
                continue;
            }
            Step::Run(r) => r,
        };
        let entries: Vec<Entry> = r
            .pats
            .iter()
            .enumerate()
            .map(|(i, p)| entry(p, 2 * (i + 1)))
            .collect();
        let mut kids = Script {
            from: &r.kids,
            at: 0,
            trace: String::new(),
        };
        ses.rows.clear();
        let call = Call {
            key: r.key,
            entries: &entries,
            job: |_, _, _| unreachable!("canned"),
            tag: r.tag,
            text: &Arc::new(PStr {
                b: r.text.0.b.repeat(r.text.1),
                utf8: r.text.0.utf8,
            }),
            halt: &|i| i >= r.halt,
        };
        let a = u.run_with(&mut ses, &call, &mut kids).unwrap();
        native.push('V');
        for v in &a.values {
            let v = v.as_ref().map_or("-".to_string(), |v| {
                let v: Vec<String> = v
                    .iter()
                    .map(|x| x.map_or("-".into(), |x| x.to_string()))
                    .collect();
                v.join(":")
            });
            native.push_str(&format!(" {v}"));
        }
        native.push_str("\nS");
        for i in &a.stopped {
            native.push_str(&format!(" {i}"));
        }
        native.push_str(&format!("\nT{}\nR{}\n", kids.trace, ses.rows));
        native.push_str(&format!(
            "P {:.9} {:.9} {:.9}",
            u.spent, u.ticket_spent, u.grant
        ));
        for s in &u.stopped {
            native.push_str(&format!(" {}.{}.{}", s.key, s.at, s.why.text()));
            whys.insert(s.why.text());
        }
        native.push('\n');
    }
    for (n, (a, b)) in native.lines().zip(perl.lines()).enumerate() {
        assert_eq!(a, b, "call {}", n / 5);
    }
    assert_eq!(native.lines().count(), perl.lines().count());
    assert_eq!(whys.len(), 4, "every reason was reached: {whys:?}");
    let markers = tree(&nb);
    assert_eq!(markers, tree(&pb));
    assert!(markers.len() > 20, "{} markers", markers.len());
}

#[test]
fn the_numbers_are_userre_pms() {
    let script = r#"
use strict; use warnings; no warnings 'once';
unshift @INC, shift;
require "$_.pm" for qw(util userre);
print join(' ', $userre::LIMIT_S, $userre::BUDGET_S, $userre::CEIL_S, $userre::START_S, $userre::FREE_S, $userre::CPU_SHARE,
    $userre::PER_MB_S, $userre::KEY_LIMIT_S{ticket_pattern}, $userre::RESERVE_S{ticket_pattern}, scalar(keys %userre::KEY_LIMIT_S),
    $userre::MEMO_MAX, $userre::MEMO_KEY_MAX, $userre::MEMO_VALUES_MAX), "\n";
print join(' ', $_, @{ $userre::SUB_S{$_} }), "\n" for sort keys %userre::SUB_S;
"#;
    let Some(out) = crate::rx::perl_run(script, &[lib().as_os_str()], Vec::new()) else {
        return;
    };
    let out = String::from_utf8(out).unwrap();
    let mut lines = out.lines();
    let consts = format!(
        "{LIMIT_S} {BUDGET_S} {CEIL_S} {START_S} {FREE_S} {CPU_SHARE} {PER_MB_S} {TICKET_LIMIT_S} \
         {TICKET_RESERVE_S} 1 {MEMO_MAX} {MEMO_KEY_MAX} {MEMO_VALUES_MAX}"
    );
    assert_eq!(lines.next(), Some(consts.as_str()));
    let mut n = 0;
    for l in lines {
        let sub = l.split(' ').next().unwrap();
        let (a, b, c) = sub_limits(sub).unwrap_or_else(|| panic!("{sub}: no limits here"));
        let c = c.map_or(String::new(), |c| format!(" {c}"));
        assert_eq!(l, format!("{sub} {a} {b}{c}"));
        n += 1;
    }
    assert_eq!(n, 12);
    assert!(sub_limits("status").is_none());
}

// ------------------------------------------------------------------ the real thread

/// Time enough on any machine.
fn patient() -> UserRe {
    let mut u = UserRe::default();
    u.limits(3600.0, 7200.0, None);
    u.start = 3600.0;
    u
}

#[test]
fn capture_matches_perl() {
    let pats = [
        "",
        "a",
        "(a)",
        "(a)|b",
        "b|(a)",
        "(?:x(y))?z",
        "[A-Z]+-[0-9]+",
        "^feature/([^/]+)",
        "()",
        "(b)?a",
        "\\w+",
        "(\\w+)-\\d",
        "(?i)\u{c9}",
        "\u{e9}",
        "(\u{e9}|z)",
        "\\x{20ac}",
        "$",
        "(?<=/)([A-Z]+-\\d+)(?!\\d)",
        "(.)\\1",
        "\\bfix\\b",
        "\\s",
        "(a+)+b",
        "(?x) ( z ) # c",
    ];
    let texts = [
        "",
        "a",
        "ba",
        "xyz",
        "z",
        "feature/ABC-123-fix",
        "fix\n",
        "\u{e9}a",
        "caf\u{e9}-1 \u{20ac}z",
        "\u{c9}\u{e9}zz",
        "aaab",
        "\u{a0}x",
    ];
    // a byte string (the text's UTF-8 bytes), and the text as characters
    let forms = |s: &str| [PStr::bytes(s.as_bytes()), PStr::chars(s)];
    let mut cases = Vec::new();
    for p in pats.iter().flat_map(|p| forms(p)) {
        for t in texts.iter().flat_map(|t| forms(t)) {
            cases.push((p.clone(), t));
        }
    }
    let script = r#"
use strict; use warnings; no warnings 'once';
unshift @INC, shift;
require "$_.pm" for qw(util sha userre);
# macOS refuses a select of more than 1e8 seconds
$userre::START_S = 3600; userre::limits(3600, 1e6);
while (my $l = <STDIN>) {
    chomp $l;
    my ($p, $s) = map { unhex($_) } split / /, $l, -1;
    my ($st, $pos) = userre::capture('k', { re => qr/$p/, at => 1 }, $s);
    # the offsets in bytes
    my $at = sub { return '-' unless defined $_[0]; my $h = substr($s, 0, $_[0]); utf8::encode($h) if utf8::is_utf8($h); return length $h };
    print join(' ', $st, $pos ? map({ $at->($_) } @$pos) : 'none'), "\n";
}"#;
    let feed: String = cases
        .iter()
        .map(|(p, t)| format!("{} {}\n", tagged(p), tagged(t)))
        .collect();
    let script = format!("{UNHEX}{script}");
    let Some(out) = crate::rx::perl_run(&script, &[lib().as_os_str()], feed.into_bytes()) else {
        return;
    };
    let out = String::from_utf8(out).unwrap();
    assert_eq!(out.lines().count(), cases.len());
    let mut u = patient();
    let mut matched = 0;
    for ((p, t), want) in cases.iter().zip(out.lines()) {
        let got = match u.capture(&mut (), "k", &entry(p, 1), t) {
            Capture::Match { whole, first } => {
                matched += 1;
                let first = first.map_or("- -".to_string(), |(a, b)| format!("{a} {b}"));
                format!("ok {} {} {first}", whole.0, whole.1)
            }
            Capture::NoMatch => "ok none".to_string(),
            other => format!("{other:?}"),
        };
        assert_eq!(got, want, "{p:?} on {t:?}");
    }
    assert!(matched > 200, "{matched}");
    assert!(u.stopped.is_empty());
}

#[test]
fn a_pattern_without_an_end_is_stopped_as_in_perl() {
    // hours on both engines
    let p = PStr::ascii(r"^(?:(a)|a)+\1?$");
    let s = PStr::ascii(&format!("{}\nb", "a".repeat(60)));
    // hours in Perl, linear time here (accepted)
    let q = PStr::ascii(&format!(r"\A{}[bc]\z", "[^/]*a".repeat(10)));
    let t = PStr::ascii(&"a".repeat(200));
    let script = r#"
use strict; use warnings; no warnings 'once';
unshift @INC, shift;
require "$_.pm" for qw(util sha userre);
userre::limits(1, 60);
while (my $l = <STDIN>) {
    chomp $l;
    my ($k, $p, $s) = split / /, $l;
    ($p, $s) = map { unhex($_) } $p, $s;
    print join(' ', userre::capture($k, { re => qr/$p/, at => 1 }, $s)), "\n";
}"#;
    let feed: String = [("k", &p, &s), (TICKET, &p, &s), ("k", &q, &t)]
        .iter()
        .map(|(k, p, s)| format!("{k} {} {}\n", tagged(p), tagged(s)))
        .collect();
    let script = format!("{UNHEX}{script}");
    if let Some(out) = crate::rx::perl_run(&script, &[lib().as_os_str()], feed.into_bytes()) {
        assert_eq!(String::from_utf8(out).unwrap(), "stopped\n".repeat(3));
    }
    // fewer backtracks than BACKTRACKS, so the abandoned threads leave the other tests alone
    // soon, and more than any machine counts within the limit
    let rx = Rx::with_limit(&p, Flags::default(), 300_000_000).unwrap();
    let e = Entry {
        re: Pattern::Re(Arc::new(rx)),
        at: 3,
    };
    let mut u = UserRe::for_sub("log");
    for key in ["k", TICKET] {
        assert_eq!(u.capture(&mut (), key, &e, &s), Capture::Stopped);
        // from memory: no second run, no second row
        let spent = (u.spent, u.ticket_spent);
        assert_eq!(u.capture(&mut (), key, &e, &s), Capture::Stopped);
        assert_eq!((u.spent, u.ticket_spent), spent);
    }
    assert_eq!(u.stopped.len(), 2);
    // which of the reasons is the machine's to say, but never an error
    assert!(
        u.stopped.iter().all(|s| s.at == 3 && s.why != Why::Error),
        "{:?}",
        u.stopped
    );
    let e = entry(&q, 1);
    assert_eq!(patient().capture(&mut (), "k", &e, &t), Capture::NoMatch);
}

#[test]
fn a_pattern_only_perl_takes_is_unsupported() {
    let compile = |p: &str| compile(&PStr::ascii(p), Reads::Span);
    // the first the engines cannot match, the second they can: neither is on the list
    let bad = compile("(?<=a)b").expect("Perl takes it");
    assert!(matches!(bad, Pattern::Unsupported(_)));
    let bad = compile("(?|(a)|(b))").expect("Perl takes it");
    assert!(matches!(bad, Pattern::Unsupported(_)));
    assert!(compile("(").is_none());
    let bad = Entry { re: bad, at: 2 };
    let text = PStr::ascii("a");
    let mut u = patient();
    assert_eq!(u.capture(&mut (), "k", &bad, &text), Capture::Unsupported);
    // one of several: nothing runs, nothing is spent or noted
    let entries = [entry(&PStr::ascii("a"), 1), bad];
    let call = Call {
        key: "k",
        entries: &entries,
        job: |_, _, _| unreachable!("nothing runs"),
        tag: "t",
        text: &Arc::new(text),
        halt: &|_| true,
    };
    assert_eq!(u.run(&mut (), &call), Err(Unsupported(vec![1])));
    assert!(u.stopped.is_empty() && u.spent == 0.0);
}

/// A job that waits for its deadline without using the CPU.
fn idle(_: &Rx, _: &Hay, by: Instant) -> Result<Values, RxErr> {
    while Instant::now() < by {
        std::thread::sleep(Duration::from_millis(5));
    }
    Err(RxErr::Limit("idle".into()))
}

fn answers(_: &Rx, _: &Hay, _: Instant) -> Result<Values, RxErr> {
    Ok(vec![Some(7)])
}

fn gives_up(_: &Rx, _: &Hay, _: Instant) -> Result<Values, RxErr> {
    Err(RxErr::Limit("the stack is full".into()))
}

fn run_job(u: &mut UserRe, ses: &mut dyn Session, job: Job, tag: &str) -> Arc<Answer> {
    let entries = [entry(&PStr::ascii("a"), 1)];
    let call = Call {
        key: "k",
        entries: &entries,
        job,
        tag,
        text: &Arc::new(PStr::ascii("x")),
        halt: &|_| false,
    };
    u.run(ses, &call).unwrap()
}

#[test]
fn a_stop_with_no_cpu_time_is_the_machines() {
    let t = Tmp::new("idle");
    let mut ses = Rows {
        dir: Some(crate::plat::fs::os_text(t.0.as_os_str())),
        rows: String::new(),
    };
    let mut u = patient();
    u.limits(0.05, 3600.0, None);
    assert_eq!(run_job(&mut u, &mut ses, idle, "idle").stopped, [0]);
    assert_eq!(ses.rows, " k.1.load");
    // twice its limit was spent, and the next pattern still has its turn
    assert!(u.spent >= 0.1, "{}", u.spent);
    // an engine that gives up before the limit is an error, tried once
    u.limits(3600.0, 7200.0, None);
    assert_eq!(run_job(&mut u, &mut ses, gives_up, "gives").stopped, [0]);
    assert_eq!(ses.rows, " k.1.load k.1.error");
    let a = run_job(&mut u, &mut ses, answers, "answers");
    assert_eq!(a.values, [Some(vec![Some(7)])]);
    // no budget: not run
    u.limits(1.0, 0.0, None);
    assert_eq!(run_job(&mut u, &mut ses, answers, "none").stopped, [0]);
    assert_eq!(ses.rows, " k.1.load k.1.error k.1.budget");
}

#[test]
fn the_threads_are_bounded_and_give_their_places_back() {
    let mut u = patient();
    let seats: Vec<Seat> = (0..MAX_THREADS)
        .map(|_| Seat::take(&u.live).expect("a place"))
        .collect();
    assert!(Seat::take(&u.live).is_none());
    // no thread, as Perl with no fork
    assert_eq!(run_job(&mut u, &mut (), answers, "full").stopped, [0]);
    assert_eq!(u.stopped[0].why, Why::Error);
    drop(seats);
    assert_eq!(u.live.load(Ordering::Relaxed), 0);
    // a thread that answered has ended when its answer is back
    let a = run_job(&mut u, &mut (), answers, "free");
    assert_eq!(a.values, [Some(vec![Some(7)])]);
    assert_eq!(u.live.load(Ordering::Relaxed), 0);
    // an abandoned one ends by itself at its own deadline
    u.limits(0.05, 3600.0, None);
    run_job(&mut u, &mut (), idle, "idle");
    while u.live.load(Ordering::Relaxed) > 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_threads_cpu_time_is_its_own() {
    use std::sync::atomic::AtomicBool;
    let run = |spin: bool| {
        let end = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let stop = Arc::clone(&end);
        let t = std::thread::spawn(move || {
            tx.send(sys::clock()).unwrap();
            while !stop.load(Ordering::Relaxed) {
                if spin {
                    std::hint::spin_loop();
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });
        (t, rx.recv().unwrap(), end)
    };
    let (busy, busy_clock, busy_end) = run(true);
    let (idle, idle_clock, idle_end) = run(false);
    // however slow the machine, the busy thread gets there
    while sys::cpu(&busy, busy_clock) < 0.3 {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(sys::cpu(&idle, idle_clock) < 0.3);
    busy_end.store(true, Ordering::Relaxed);
    idle_end.store(true, Ordering::Relaxed);
    busy.join().unwrap();
    idle.join().unwrap();
    // half the limit in CPU time makes a stop the pattern's
    assert_eq!(blame(Why::Timeout, 0.125, 0.25), Why::Timeout);
    assert_eq!(blame(Why::Timeout, 0.124, 0.25), Why::Load);
    assert_eq!(blame(Why::Budget, 0.0, 0.25), Why::Budget);
}

#[test]
fn a_marker_line_is_read_as_perl_reads_it() {
    for (l, want) in [
        ("4 900", Some((4, 900))),
        ("004 0", Some((4, 0))),
        (
            "123456789012 123456789",
            Some((123_456_789_012, 123_456_789)),
        ),
        ("1234567890123 1", None),
        ("1 1234567890", None),
        ("4 900 ", None),
        ("4  900", None),
        (" 4 900", None),
        ("4", None),
        ("-4 1", None),
        ("+4 1", None),
        ("", None),
    ] {
        assert_eq!(marker_line(l.as_bytes()), want, "{l:?}");
    }
}
