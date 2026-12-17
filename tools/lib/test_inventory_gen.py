"""Tests of tools/inventory-gen and tools/lib/perllex.py.

- the lexer on the Perl forms that look alike (division and regex, `$s` and s///, defined-or and
  an empty pattern, file tests, hash keys, here-documents, nested delimiters);
- the lexer against perl itself, per helper file, through tools/lib/B/InvOps.pm (it walks main,
  every named sub and every anonymous sub): its regex literals plus its dynamic `=~` operands
  equal the match/subst/qr/trans/split ops perl compiles, the constant pattern texts are the
  same multiset, and its file tests and stat calls equal perl's ft*/stat/lstat/readlink/symlink
  ops, which also equal the code entries of stat.tsv;
- the regex audit columns, the stat buffer rule, the caps sizes and the JSON type sources,
  printers and hand-written JSON on small inputs;
- the branch: --check passes, --write is a no-op and twice gives no diff (acceptance 1), every
  header count equals its printed scan command run through sh, and the rows are the lines rg
  finds (acceptance 2), every link() row names its fallback (acceptance 3);
- planted faults in a temp copy: a new regex site, a regex literal no list holds, a file test no
  scan finds, a link() with no fallback, a header count that rg does not give, a lexer error,
  hand cells kept across a line shift, dropped when their line changes, and MOVED when a line
  with the same text is added; new rows for a pos() line, a string-held pattern, a hand-built
  JSON line, a pipe-open fork and a user-data hash field.
"""
import collections, concurrent.futures, importlib.machinery, importlib.util, io, json, os, re, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "inventory-gen")
sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
import perllex  # noqa: E402

LISTS = ["regex", "regex-other", "json-emit", "stat", "caps", "paths", "names", "modes", "process", "devices", "links",
         "listing"]


def load_tool():
    loader = importlib.machinery.SourceFileLoader("inventory_gen", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("inventory_gen", loader))
    loader.exec_module(mod)
    return mod


IG = load_tool()


def run(argv, root):
    out = io.StringIO()
    code = IG.main(argv, root=root, out=out)
    return code, out.getvalue()


def lits(text):
    L = perllex.lex(text)
    return [(x.op, x.pattern, x.replacement, x.flags) for x in L.literals]


def have_b():
    if not shutil.which("perl"):
        return False
    return subprocess.run(["perl", "-MB", "-e", "require O"], capture_output=True).returncode == 0


def perl_ops(rel):
    """(exit code, [(op, line, pattern)], [(op, line)], stderr) from tools/lib/B/InvOps.pm."""
    r = subprocess.run(["perl", "-I" + os.path.join(REPO, "plugin", "helper", "lib"), "-I" + os.path.join(REPO, "tools", "lib"),
                        "-MO=InvOps", os.path.join(REPO, rel)], capture_output=True)
    rx, st = [], []
    for ln in r.stdout.decode("ascii").splitlines():
        c = ln.split("\t")
        if c[0] == "rx":
            rx.append((c[1], int(c[2]), c[3]))
        elif c[0] == "st":
            st.append((c[1], int(c[2])))
    return r.returncode, rx, st, r.stderr.decode("utf-8", "replace")


def perl_pattern(lit, utf8):
    r"""A lexer literal's pattern as InvOps prints perl's precomp: the escaped delimiter of a
    non-bracket delimiter unescaped, \\ \t \n escaped, each character above 127 as \x{..}
    (its code point under `use utf8`, else its UTF-8 bytes)."""
    p = lit.pattern
    if lit.open not in "([{<":
        p = p.replace("\\" + lit.open, lit.open)
    p = p.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")
    out = []
    for ch in p:
        if ord(ch) <= 127:
            out.append(ch)
        elif utf8:
            out.append("\\x{%x}" % ord(ch))
        else:
            out.extend("\\x{%x}" % b for b in ch.encode("utf-8", "surrogateescape"))
    return "".join(out)


class Lexer(unittest.TestCase):
    def test_division_and_defined_or_are_not_regexes(self):
        self.assertEqual(lits("my $x = $a / 2 / $b; my $y = $h{k} / 3; my $z = $v // 'd'; $n //= 0;\n"), [])
        self.assertEqual(lits("my $w = eval { f() } // {};\nmy $t = time / 60;\n"), [])
        self.assertEqual(lits("my $r = @{$x} / 2; my $q = $a->[0] / $b->{c};\n"), [])

    def test_bare_regexes_where_a_term_is_expected(self):
        self.assertEqual(lits("my @p = split //, $s;\n"), [("", "", None, "")])
        self.assertEqual(lits("my @p = split /,/, $s;\n"), [("", ",", None, "")])
        self.assertEqual(lits("grep { defined && !ref && /\\Ax\\z/ } @a;\n"), [("", "\\Ax\\z", None, "")])
        self.assertEqual(lits("return 1 if $a && /b/i;\n"), [("", "b", None, "i")])

    def test_variables_and_keys_that_look_like_operators(self):
        src = ("my ($s, $m, $y, $q) = @_; local $/; my $n = $#a + $#{$r} + $#$r;\n"
               "my %h = (s => 1, y => 2, m => 3, q => 4); $h{s} = $h{y}; $r->{tr} = 1;\n"
               "my $size = -s _; my $d = -d $p; if (-e \"$p/x\" && -f _) { }\n")
        self.assertEqual(lits(src), [])

    def test_quote_like_operators(self):
        self.assertEqual(lits("$x =~ s{a}{b}g;"), [("s", "a", "b", "g")])
        self.assertEqual(lits("$x =~ s{a} # c\n {b}e;"), [("s", "a", "b", "e")])
        self.assertEqual(lits("$x =~ s(\\s+)( )g;"), [("s", "\\s+", " ", "g")])
        self.assertEqual(lits("$x =~ tr/a-z/A-Z/; $y =~ y/a/b/;"), [("tr", "a-z", "A-Z", ""), ("y", "a", "b", "")])
        self.assertEqual(lits("my $r = qr{x{2}(?:a|b)}i; $s =~ m[a]x;"), [("qr", "x{2}(?:a|b)", None, "i"), ("m", "a", None, "x")])
        self.assertEqual(lits("my @w = qw(s m y); my $t = q{a /b/ c}; my $u = qq(s/x/y/);"), [])

    def test_strings_comments_heredocs_and_pod_hold_no_regex(self):
        src = ("my $a = \"x =~ /y/\"; # $b =~ /z/\nmy $h = <<'EOT';\n$c =~ s/a/b/;\n/q/\nEOT\n"
               "=pod\n\n$d =~ /p/;\n\n=cut\nmy $e = 'f' =~ /g/;\n")
        L = perllex.lex(src)
        self.assertEqual([(x.op, x.pattern) for x in L.literals], [("", "g")])
        self.assertEqual(L.where(src.index("$c")), "string")
        self.assertEqual(L.where(src.index("$d")), "pod")
        self.assertEqual(L.where(src.index("$b")), "comment")
        self.assertEqual([op for op, _ in L.binds], ["=~"])

    def test_binds_and_subs(self):
        src = "sub one {\n  my $f = sub { $_[0] =~ /in/ };\n  return $x =~ $re;\n}\nsub two { $y !~ m{t} }\n"
        L = perllex.lex(src)
        self.assertEqual([(x.op, x.bind[0] if x.bind else None) for x in L.literals], [("", "=~"), ("m", "!~")])
        self.assertEqual([op for op, _ in L.binds], ["=~", "=~", "!~"])
        self.assertEqual(L.sub_at(src.index("$re")), "one")
        self.assertEqual(L.sub_at(src.index("$y")), "two")
        self.assertEqual(len(L.anon_subs), 1)

    def test_calls(self):
        src = "rc::emit('a', [x => 1]);\n$o->emit('b');\nsub emit { }\nemit ('c', {});\n"
        L = perllex.lex(src)
        got = [(n, L.text[po:pc] if po is not None else None) for n, _, po, pc in perllex.calls(L, ["rc::emit", "emit"])]
        self.assertEqual(got, [("rc::emit", "('a', [x => 1])"), ("emit", "('c', {})")])

    def test_unterminated_literal_is_an_error(self):
        with self.assertRaises(perllex.LexError):
            perllex.lex("my $x = 'open;\n")

    def test_file_tests(self):
        L = perllex.lex("if (-e $p && -f _) { } my $n = -s marker($x); my $d = $a -$b; my %h = (-e => 1);\n")
        self.assertEqual([c for _, c in L.filetests], ["e", "f", "s"])


@unittest.skipUnless(have_b(), "perl with B and O not found")
def _special(L, off):
    """True when off sits in a BEGIN, END, INIT, CHECK or UNITCHECK block: perl frees a BEGIN
    block's ops once it has run and B::InvOps walks no END block, so perl_ops never sees them
    (main.pl's version check, its --fallback-hook re-run and its STORE_TEST_INC_OUT dump)."""
    return any(a <= off < b for a, b, _ in L.special_blocks)


class PerlOps(unittest.TestCase):
    """The lexer and stat.tsv against the ops perl compiles, file by file, anonymous subs included,
    BEGIN and END blocks aside (_special)."""

    @classmethod
    def setUpClass(cls):
        cls.src = IG.Source(REPO)
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
            cls.ops = dict(zip(cls.src.files, ex.map(perl_ops, cls.src.files)))

    def test_every_file_compiles(self):
        self.assertGreater(len(self.src.files), 100)
        bad = [(rel, o[3].strip()[-200:]) for rel, o in self.ops.items() if o[0] != 0]
        self.assertEqual(bad, [])

    def test_regex_ops_match_the_lexer(self):
        bad = []
        total = anon = 0
        for rel in self.src.files:
            L = self.src.lexed(rel)
            rx = self.ops[rel][1]
            bound = {x.bind[1] for x in L.literals if x.bind}
            # a split whose pattern is no // or m literal gets a match op of its own (split $re)
            lex_n = (sum(1 for x in L.literals if not _special(L, x.start))
                     + sum(1 for _, off in L.binds if off not in bound and not _special(L, off))
                     + sum(1 for off in L.split_ops if not _special(L, off)))
            anon += sum(1 for x in L.literals if any(a <= x.start < b for a, b in L.anon_subs))
            total += len(rx)
            if len(rx) != lex_n:
                bad.append((rel, len(rx), lex_n))
        self.assertEqual(bad, [], "files where perl's regex ops differ from the lexer's (rel, perl, lexer)")
        self.assertGreater(total, 1000)
        self.assertGreater(anon, 0)       # anonymous sub bodies are covered

    def test_constant_patterns_match_the_lexer(self):
        kind = {"match": "match", "split": "match", "subst": "subst", "qr": "qr"}
        bad = []
        n = 0
        for rel in self.src.files:
            L = self.src.lexed(rel)
            utf8 = bool(re.search(r"(?m)^\s*use utf8\b", self.src.text[rel]))
            perl = collections.Counter((kind[o], p) for o, _, p in self.ops[rel][1] if p != "-" and o in kind)
            lex = collections.Counter()
            for lit in L.literals:
                if lit.op in ("tr", "y") or IG.pattern_features(lit)["interp"] or _special(L, lit.start):
                    continue
                pp = perl_pattern(lit, utf8)
                if pp == "-":
                    continue    # perl_ops writes `-` for a pattern it has no constant for (restart.pm's s/-/_/g)
                lex[("match" if lit.kind() == "split" else lit.kind(), pp)] += 1
            for off in L.split_ops:
                # `split ' '` and other constant strings: the string is the pattern
                m = re.match(r"split\s*\(?\s*'([^'\\]*)'", self.src.text[rel][off:])
                if m and not _special(L, off):
                    lex[("match", m.group(1))] += 1
            n += sum(lex.values())
            if perl != lex:
                bad.append((rel, dict(perl - lex), dict(lex - perl)))
        self.assertEqual(bad, [], "constant patterns only perl has, only the lexer has")
        self.assertGreater(n, 500)

    def test_stat_ops_match_the_lexer_and_stat_tsv(self):
        with open(os.path.join(REPO, IG.OUT, "stat.tsv"), encoding="utf-8") as f:
            _h, _c, rows = IG.parse_tsv(f.read())
        listed = collections.Counter()
        for r in rows:
            rel, _, no = r["site"].rpartition(":")
            if rel in self.src.files:
                L = self.src.lexed(rel)
                if any(L.line_of(a) <= int(no) <= L.line_of(b - 1) for a, b, _ in L.special_blocks):
                    continue
            listed[rel] += sum(1 for k in r["kind"].split(",") if re.match(r"^(?:-[A-Za-z]|stat|lstat|readlink|symlink)$", k))
        bad = []
        total = 0
        for rel in self.src.files:
            n = len(self.ops[rel][2])
            total += n
            L = self.src.lexed(rel)
            lex = sum(1 for ev in IG.stat_events(L) if not _special(L, ev[0] if isinstance(ev, (tuple, list)) else ev))
            if not (n == lex == listed.get(rel, 0)):
                bad.append((rel, n, lex, listed.get(rel, 0)))
        self.assertEqual(bad, [], "files where perl's stat ops, the lexer's and stat.tsv's differ (rel, perl, lexer, tsv)")
        self.assertGreater(total, 300)


class Audit(unittest.TestCase):
    def cells(self, src):
        L = perllex.lex(src)
        self.assertEqual(len(L.literals), 1, src)
        return IG.regex_cells(L.literals[0], L, src)

    def test_dollar(self):
        self.assertEqual(self.cells("$x =~ /^\\d+$/;")["dollar"], "$")
        self.assertEqual(self.cells("$x =~ /a$/m;")["dollar"], "/m")
        self.assertEqual(self.cells("$x =~ /a\\Z/;")["dollar"], "\\Z")
        self.assertEqual(self.cells("$x =~ /a(?:b|$)/;")["dollar"], "$")
        self.assertEqual(self.cells("$x =~ /[$]\\$/;")["dollar"], "-")
        self.assertEqual(self.cells("$x =~ /a\\z/;")["dollar"], "-")

    def test_space_g_unicode_case(self):
        c = self.cells("$x =~ /\\s+[[:space:]]\\S/;")
        self.assertEqual(c["space"], "\\s,[:space:],\\S")
        c = self.cells("$t =~ /\\Gfoo/gc;")
        self.assertEqual((c["g"], c["engine"]), ("\\G,/gc", "fancy:\\G"))
        self.assertEqual(self.cells("$x =~ /\\d\\w\\b[\\b]/;")["unicode"], "\\d,\\w,\\b")
        self.assertEqual(self.cells("$x =~ /\\d/a;")["unicode"], "\\d /a")
        self.assertEqual(self.cells("$x =~ /\\p{L}/;")["unicode"], "\\p{L}")
        self.assertEqual(self.cells("$x =~ /a/i;")["case"], "/i")
        self.assertEqual(self.cells("$x =~ /(?i)a/;")["case"], "(?i)")

    def test_ge_and_engine(self):
        self.assertEqual(self.cells("$x =~ s/a/f($1)/ge;")["ge"], "ge")
        self.assertEqual(self.cells("$x =~ s/a/b/r;")["ge"], "/r")
        self.assertEqual(self.cells("$x =~ s/a/b/g;")["ge"], "-")
        self.assertEqual(self.cells("$x =~ /(?<=a)b(?!c)/;")["engine"], "fancy:lookbehind,lookahead")
        self.assertEqual(self.cells("$x =~ /(a)\\1/;")["engine"], "fancy:backref")
        self.assertEqual(self.cells("$x =~ /a++(?>b)/;")["engine"], "fancy:possessive,atomic")
        c = self.cells("$x =~ /\\Q$top\\E\\//;")
        self.assertEqual((c["engine"], c["interp"]), ("linear", "\\Q$top"))
        c = self.cells("$x =~ /^$re{word}/;")
        self.assertEqual((c["engine"], c["interp"]), ("dynamic", "$re{word}"))
        # the process id is interpolated (rulingspages.pm's temp-file sweep), and so is a dereference
        c = self.cells("grep { /\\.tmp-\\Q$$\\E-[0-9a-f]{4}\\z/ } @n;")
        self.assertEqual((c["engine"], c["interp"]), ("linear", "\\Q$$"))
        self.assertEqual(self.cells("$x =~ /^$$ref/;")["interp"], "$$ref")
        self.assertEqual(self.cells("$x =~ /a$/;")["interp"], "-")
        self.assertEqual(self.cells("my $r = qr{(?<![\\w/])tasks/$P+\\.output\\b};")["engine"], "dynamic+fancy:lookbehind")
        self.assertEqual(self.cells("$x =~ /\\G($full)/gc;")["engine"], "dynamic+fancy:\\G")
        self.assertEqual(self.cells("$x =~ tr/a/b/;")["engine"], "tr")
        self.assertEqual(self.cells("my @a = split /,/, $s;")["kind"], "split")


class SmallSource:
    """IG.Source over one in-memory file."""

    def __init__(self, text, rel="plugin/helper/lib/x.pm"):
        self.root = "/nonexistent"
        self.files = [rel]
        self.text = {rel: text}
        ls = text.split("\n")
        if ls and ls[-1] == "":
            ls.pop()
        self.lines = {rel: ls}
        self._lexed = {}

    lexed = IG.Source.lexed
    offset = IG.Source.offset


def rows_of(src, spec_name):
    spec = IG.lists()[spec_name]
    kind = spec["row"]
    out = []
    for sc in spec["scans"]:
        for rel, no, text in sc.hits(src):
            if kind == "stat":
                r = IG.stat_row(src, rel, no, text)
            elif kind == "caps":
                r = IG.caps_row(src, rel, no, text)
            elif kind == "json":
                r = IG.json_row(src, rel, no, text, {}, {})
            elif kind == "regex":
                r = IG.regex_row(src, rel, no, text, IG.regex_sites(src))
            elif kind == "names":
                r = IG.names_row(src, rel, no, text)
            elif kind == "proc":
                r = IG.proc_row(src, rel, no, text)
            elif kind == "dev":
                r = IG.dev_row(src, rel, no, text)
            elif kind == "paths":
                r = IG.paths_row(src, rel, no, text)
            elif kind == "modes":
                r = IG.modes_row(src, rel, no, text)
            else:
                raise AssertionError(kind)
            out.append((sc.id, rel, no, r))
    out.sort(key=lambda x: (x[1], x[2]))
    return out


class StatBuffer(unittest.TestCase):
    SRC = ("sub walk {\n"
           "    my @st = lstat $path or return;\n"
           "    return 0 unless -f _;\n"
           "    if (-l $p) { next } elsif (-d _) { }\n"
           "    my @s2 = stat $q; my $sz = -s _;\n"
           "    return -e $x && -x _;\n"
           "}\n"
           "sub other { return -d _ }\n"
           "sub calls { return -e marker($w, $id) || -f pkg::path($x) }\n")

    def by_line(self):
        return {no: r for _sid, _rel, no, r in rows_of(SmallSource(self.SRC), "stat")}

    def test_the_call_that_filled_the_buffer_decides(self):
        rows = self.by_line()
        self.assertEqual((rows[3]["follows"], rows[3]["operand"]), ("no", "_ (from lstat)"))
        self.assertEqual((rows[4]["follows"], rows[4]["operand"]), ("no,no", "expr,_ (from -l)"))
        self.assertEqual((rows[5]["follows"], rows[5]["operand"]), ("yes,yes", "-,_ (from stat)"))
        self.assertEqual((rows[6]["follows"], rows[6]["operand"]), ("yes,yes", "expr,_ (from -e)"))
        self.assertEqual((rows[8]["follows"], rows[8]["operand"]), ("?", "_ (no stat before it in the sub)"))

    def test_function_call_operands_are_listed(self):
        rows = self.by_line()
        self.assertEqual((rows[9]["kind"], rows[9]["operand"]), ("-e,-f", "expr,expr"))
        self.assertNotIn(10, rows)
        r = rows_of(SmallSource("my $t = substr($s, -length($n));\n"), "stat")
        self.assertEqual(r, [])


class StatHandles(unittest.TestCase):
    def test_a_stat_on_an_open_handle_is_an_fstat(self):
        src = SmallSource("sub f {\n"
                          "    open(my $fh, '<', $p) or return;\n"
                          "    my @mine = (stat $fh)[0, 1];\n"
                          "    my $size = -s $fh;\n"
                          "    my @st = stat($fh);\n"
                          "    my @other = stat $path;\n"
                          "    return -t STDIN;\n"
                          "}\n"
                          "sub g { my $n = -s _ if lstat($p); return $n }\n")
        rows = {no: r for _sid, _rel, no, r in rows_of(src, "stat")}
        self.assertEqual((rows[3]["follows"], rows[3]["operand"]), ("n/a (fstat)", "fh"))
        self.assertEqual((rows[4]["follows"], rows[4]["operand"]), ("n/a (fstat)", "fh"))
        self.assertEqual((rows[5]["follows"], rows[5]["operand"]), ("n/a (fstat)", "fh"))
        self.assertEqual((rows[6]["follows"], rows[6]["operand"]), ("yes", "-"))
        self.assertEqual((rows[7]["follows"], rows[7]["operand"]), ("n/a (fstat)", "fh"))
        # a statement modifier runs first: the buffer is the lstat's
        self.assertEqual((rows[9]["follows"], rows[9]["operand"]), ("no,no", "_ (from lstat),-"))


class PlantedForms(unittest.TestCase):
    """Planted forms: each is listed (or reported UNLISTED)."""

    def test_caps_forms(self):
        src = SmallSource("our $RUN_BYTES = 5 << 20;\n"
                          "my @c = @{ _summary_texts($tp, 5 << 20) };\n"
                          "my $b = measure::cap([$x], 3000);\n"
                          "my ($r) = _excerpt($raw, 40);\n"
                          "my $m = 1_048_576;\n"
                          "my $p = 2**20;\n"
                          "my $t = 64 * 1000;\n"
                          "last if $read > (256 << 20);\n")
        rows = {no: r for _sid, _rel, no, r in rows_of(src, "caps")}
        self.assertEqual(sorted(rows), [1, 2, 3, 4, 5, 6, 7, 8])
        self.assertEqual(rows[1]["size"], "5 << 20")
        self.assertEqual(rows[2]["size"], "5 << 20, _summary_texts:5 << 20")
        self.assertEqual(rows[3]["size"], "measure::cap:3000")
        self.assertEqual(rows[4]["size"], "_excerpt:40")
        self.assertEqual((rows[5]["size"], rows[6]["size"], rows[7]["size"], rows[8]["size"]),
                         ("1_048_576", "2**20", "64 * 1000", "256 << 20"))

    def test_process_forms(self):
        src = SmallSource("sub f {\n"
                          "    my $pp = getppid();\n"
                          "    POSIX::kill('TERM', $p);\n"
                          "    CORE::kill(0, $p);\n"
                          "    Time::HiRes::ualarm(10);\n"
                          "    POSIX::sigaction(15, $act);\n"
                          "    POSIX::setpgid(0, 0);\n"
                          "    my $o = qx{ls};\n"
                          "    my $b = `ls`;\n"
                          "}\n")
        rows = {no: r for _sid, _rel, no, r in rows_of(src, "process")}
        self.assertEqual(sorted(rows), [2, 3, 4, 5, 6, 7, 8])
        self.assertEqual((rows[2]["kind"], rows[2]["windows"]), ("getppid", "W-PROC-2"))
        self.assertEqual(rows[4]["kind"], "kill 0")
        self.assertEqual(rows[8]["kind"], "qx (fork+exec)")
        # backticks are a string to the scan; the lexer cross-check reports the line
        self.assertIn((9, "backticks"), IG.proc_unlisted(src.lexed("plugin/helper/lib/x.pm")))
        self.assertNotIn(9, rows)

    def test_device_json_path_mode_forms(self):
        src = SmallSource("my $raw = util::read_file('/proc/self/status');\n"
                          "my $e = $>;\n"
                          "my $os = $Config{osname};\n")
        rows = {no: r for _sid, _rel, no, r in rows_of(src, "devices")}
        self.assertEqual(sorted(rows), [1, 2, 3])
        self.assertEqual((rows[1]["kind"], rows[1]["windows"]), ("/proc/self/status", "W-PROC-1, W-PROC-2"))
        src = SmallSource("my $j = sprintf('{\"%s\":%d}', $k, $v);\n"
                          "my $a = '[' . join(',', @x) . ']';\n"
                          "my $t = JSON::PP->new->encode($v);\n")
        rows = {no: r for _sid, _rel, no, r in rows_of(src, "json-emit")}
        self.assertEqual(sorted(rows), [1, 2])
        self.assertEqual([no for no, _w in IG.json_unlisted(src.lexed("plugin/helper/lib/x.pm"))], [3])
        src = SmallSource("my $p = qq{$dir/x};\n"
                          "my $q = join \"/\", @_;\n"
                          "my $r = Cwd::fast_abs_path($p);\n")
        rows = {no: r for _sid, _rel, no, r in rows_of(src, "paths")}
        self.assertEqual([(no, rows[no]["form"]) for no in sorted(rows)], [(1, "interp"), (2, "join")])
        rows = {no: r for _sid, _rel, no, r in rows_of(src, "stat")}
        self.assertEqual((rows[3]["kind"], rows[3]["follows"]), ("fast_abs_path", "resolves"))
        src = SmallSource("mkdir($d, 0o700);\n"
                          "sysopen(my $fh, $f, O_CREAT, S_IRWXU);\n"
                          "utime($t, $t, $f);\n"
                          "chown($u, $g, $f);\n")
        rows = {no: r for _sid, _rel, no, r in rows_of(src, "modes")}
        self.assertEqual(sorted(rows), [1, 2, 3, 4])
        self.assertEqual((rows[1]["modes"], rows[2]["modes"], rows[3]["kind"], rows[4]["kind"]),
                         ("0o700", "S_IRWXU", "utime", "chown"))
        self.assertEqual(rows[2]["kind"], "sysopen")


class Caps(unittest.TestCase):
    def test_inline_sizes_and_reader_arguments(self):
        src = SmallSource("my $h = util::read_tail($p, 64 * 1024);\n"
                          "my $b = rollup::stream_rows($f, evs => ['a'], tail => 256 * 1024);\n"
                          "return 0 if $size > 8 * 1024 * 1024;\n"
                          "my $j = _shrink_json($obj, $n);\n"
                          "my $r = util::read_file($p);\n"
                          "my $big = 1 << 20;\n")
        rows = {no: (sid, r) for sid, _rel, no, r in rows_of(src, "caps")}
        self.assertEqual(sorted(rows), [1, 2, 3, 4, 5, 6])
        self.assertEqual((rows[1][1]["kind"], rows[1][1]["size"]), ("size,reader", "64 * 1024, read_tail:64 * 1024"))
        self.assertEqual(rows[2][1]["size"], "256 * 1024, tail=>:256 * 1024")
        self.assertEqual((rows[3][0], rows[3][1]["size"]), ("S2", "8 * 1024 * 1024"))
        self.assertEqual((rows[4][0], rows[4][1]["size"]), ("S3", "_shrink_json:$n"))
        self.assertEqual(rows[5][1]["size"], "read_file:(none)")
        self.assertEqual(rows[6][1]["size"], "1 << 20")

    def test_more_cap_spellings(self):
        """S1 takes the builtins without parentheses and truncate; S4 the literal on either side,
        $#a, hex and exponent literals, and repetition, splice and slice bounds."""
        lines = ["return substr $x, 0, 3000;", "return 1000 < @a;", "return $#a > 999;", "return 0x1000 > $x;",
                 "return 4e3 < $x;", "return 'x' x 4096;", "return splice(@a, 2000);", "return @a[0 .. 999];",
                 "return truncate($fh, 1024);", "die \"read $src: $!\\n\";"]
        src = SmallSource("".join(x + "\n" for x in lines))
        rows = {no for _sid, _rel, no, _r in rows_of(src, "caps")}
        self.assertEqual(sorted(rows), list(range(1, 10)))


class JsonTypes(unittest.TestCase):
    SRC = ("rc::emit('ev', [a => 1, b => 'x', c => $v, d => jsonc::true, e => undef, f => $x == 1, g => \"$a/$b\",\n"
           "    h => $n + 1, i => $v // 0, j => [1], k => {}, l => (defined $p ? 1 : 'no'), m => !$z, # note\n"
           "    n => 0 + $s, o => sprintf('%d', $q), p => $q->{r}{s} * 2, %$extra]);\n")

    def fields(self, src):
        L = perllex.lex(src)
        (_name, _off, po, pc), = perllex.calls(L, ["rc::emit"])
        items = IG.split_items(L, po + 1, pc - 1)
        a, b, _ = items[1]
        inner = IG.container(L, a, b)
        return IG.field_list(L, inner[0], inner[1], None, {})

    def test_type_sources(self):
        self.assertEqual(self.fields(self.SRC),
                         ["a:num", "b:str", "c:flow", "d:bool", "e:null", "f:dual", "g:str", "h:num", "i:flow|num",
                          "j:arr", "k:obj", "l:num|str", "m:dual", "n:num", "o:str", "p:num", "+%$extra"])

    def test_hand_written_json_and_printers(self):
        src = SmallSource("sub w {\n"
                          "    my $rec = jsonc::obj(a => 1,\n"
                          "                         b => jsonc::obj(c => 2));\n"
                          "    util::write_atomic($f, jsonc::encode_bytes($rec));\n"
                          "    $out .= '{\"s\":\"' . $n . '\",\"r\":' . $raw . \"}\\n\";\n"
                          "}\n"
                          "sub r { return jsonc::obj(x => 1) }\n"
                          "sub l { my @o; push @o, jsonc::obj(y => 2) for 1; return (k => \\@o) }\n"
                          "sub n { my $z = jsonc::obj(q => 1); return 0 }\n")
        rows = rows_of(src, "json-emit")
        IG.json_printers(src, rows)
        by = {no: r for _sid, _rel, no, r in rows}
        self.assertEqual((by[5]["calls"], by[5]["mode"], by[5]["fields"]), ("hand", "hand", "hand(s, r)"))
        self.assertEqual(by[2]["printer"], "jsonc::encode_bytes at :4 (via $rec)")
        self.assertEqual(by[3]["printer"], "jsonc::encode_bytes at :4 (via $rec)")
        self.assertEqual(by[4]["printer"], "-")
        self.assertEqual(by[7]["printer"], "returned by r")
        self.assertEqual(by[8]["printer"], "unresolved (@o is not printed or returned later in l)")
        self.assertEqual(by[9]["printer"], "unresolved ($z is not printed or returned later in n)")

    def test_cli_reply_types_are_joined(self):
        src = IG.Source(REPO)
        _src, _sites, built = IG.build(REPO)
        rows = {r["site"]: r for _sid, _rel, _no, r in built["json-emit"][1]}
        self.assertEqual(built["json-emit"][0].get("notes"), [])
        self.assertIn("pid:number|null", rows["plugin/helper/cmd/ident.pl:22"]["cli"])
        # every JSON reply is joined to a row; several replies may print through one row (restart.pl's
        # verbs build $o in their branches and print it at one line)
        cells = " ; ".join(r["cli"] for r in rows.values() if r["cli"] != "-")
        for label, site, _anchor, _fields in IG.cli_replies(REPO):
            self.assertIn("{} ({}, ".format(label, site.rsplit("/", 1)[-1]), cells, site)
        self.assertGreater(len(src.files), 0)

    def test_schema_classes_from_the_helper(self):
        src = IG.Source(REPO)
        schema, env = IG.schema_classes(src)
        self.assertGreater(len(schema), 50)
        self.assertEqual(schema["dispatch"]["nonce"], "nonce")
        self.assertEqual(schema["compaction"]["trigger"], "enum")
        self.assertEqual(env["pid"], "drop")


class Branch(unittest.TestCase):
    def test_check_passes(self):
        code, out = run(["--check"], REPO)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^INVENTORY: PASS \(12 lists, \d+ rows: regex \d+, regex-other \d+, json-emit \d+, "
                              r"stat \d+, caps \d+, paths \d+, names \d+, modes \d+, process \d+, devices \d+, links \d+, "
                              r"listing \d+; \d+ regex sites; (?:23 scan commands run|scan commands not run: rg or sh not on PATH)\)$")

    def test_every_list_has_a_file_and_a_decision_column(self):
        for name in LISTS:
            with open(os.path.join(REPO, IG.OUT, name + ".tsv"), encoding="utf-8") as f:
                _h, cols, rows = IG.parse_tsv(f.read())
            self.assertIn("decision", cols, name)
            self.assertEqual(cols[-1], "code", name)
            self.assertGreater(len(rows), 0, name)

    def test_write_twice_gives_no_diff(self):
        root = tempfile.mkdtemp(prefix="inventory-gen-test-")
        try:
            copy_parts(root)
            before = snapshot(root)
            for _ in range(2):
                code, out = run(["--write"], root)
                self.assertEqual(code, 0, out)
                self.assertEqual([ln.split(" ")[0] for ln in out.strip().split("\n")], ["UNCHANGED"] * len(LISTS), out)
                self.assertEqual(snapshot(root), before)
        finally:
            shutil.rmtree(root)

    @unittest.skipUnless(shutil.which("rg") and shutil.which("sh"), "rg or sh not on PATH")
    def test_header_counts_equal_the_printed_commands(self):
        n = 0
        for name in LISTS:
            with open(os.path.join(REPO, IG.OUT, name + ".tsv"), encoding="utf-8") as f:
                head, _cols, rows = IG.parse_tsv(f.read())
            scans = []
            for i, ln in enumerate(head):
                m = re.match(r"^#   (S\d) .*: (\d+)$", ln)
                if m:
                    cmd = head[i + 1]
                    self.assertTrue(cmd.startswith("#     rg "), cmd)
                    scans.append((m.group(1), int(m.group(2)), cmd[len("#     "):]))
            self.assertTrue(scans, name)
            total = 0
            for sid, want, cmd in scans:
                r = subprocess.run(["sh", "-c", cmd], cwd=REPO, capture_output=True, text=True)
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertEqual(int(r.stdout.strip()), want, "{} {}: {}".format(name, sid, cmd))
                total += want
                n += 1
            self.assertEqual(total, len(rows), name)
            self.assertIn("# Rows: {}".format(len(rows)), head, name)
        self.assertEqual(n, 23)

    @unittest.skipUnless(shutil.which("rg"), "rg not on PATH")
    def test_rows_are_the_lines_rg_finds(self):
        for name, spec in IG.lists().items():
            with open(os.path.join(REPO, IG.OUT, name + ".tsv"), encoding="utf-8") as f:
                _h, _c, rows = IG.parse_tsv(f.read())
            want = set()
            for sc in spec["scans"]:
                r = subprocess.run(["rg", "--no-config", "-n", "-H", "--no-heading", "-g", "*.pm", "-g", "*.pl", "-e",
                                    sc.pattern] + sc.files, cwd=REPO, capture_output=True, text=True)
                for ln in r.stdout.splitlines():
                    path, no, text = ln.split(":", 2)
                    if re.match(IG.COMMENT, text) or not all(re.search(p, text) for p in sc.also):
                        continue
                    if any(re.search(p, text) for p in sc.without):
                        continue
                    want.add("{}:{}".format(path, no))
            self.assertEqual(set(r["site"] for r in rows), want, name)

    def test_every_link_call_names_its_fallback(self):
        with open(os.path.join(REPO, IG.OUT, "links.tsv"), encoding="utf-8") as f:
            _h, _c, rows = IG.parse_tsv(f.read())
        calls = [r for r in rows if r["kind"] == "call"]
        self.assertEqual(sorted(r["site"].rsplit(":", 1)[0] for r in calls),
                         ["plugin/helper/lib/copies.pm", "plugin/helper/lib/skills/export.pm",
                          "plugin/helper/lib/skills/publish.pm", "plugin/helper/lib/util.pm"])
        for r in calls:
            self.assertRegex(r["fallback"], r"^(?:none\b|\w)", r["site"])

    def test_cli_runs(self):
        r = subprocess.run([sys.executable, "-B", TOOL, "--check"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        r = subprocess.run([sys.executable, "-B", TOOL], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)


def copy_parts(root):
    for rel in ("tools/inventory-gen", "tools/lib/perllex.py", "tests/contract/cli.json"):
        dst = os.path.join(root, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy2(os.path.join(REPO, rel), dst)
    for rel in ("plugin/helper", IG.OUT):
        shutil.copytree(os.path.join(REPO, rel), os.path.join(root, rel))


def snapshot(root):
    out = {}
    d = os.path.join(root, IG.OUT)
    for f in sorted(os.listdir(d)):
        with open(os.path.join(d, f), "rb") as fh:
            out[f] = fh.read()
    return out


class Planted(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="inventory-gen-test-")
        copy_parts(self.root)

    def tearDown(self):
        shutil.rmtree(self.root)

    def path(self, rel):
        return os.path.join(self.root, rel)

    def edit(self, rel, old, new):
        with open(self.path(rel), encoding="utf-8", newline="") as f:
            t = f.read()
        self.assertIn(old, t, "test bug: {!r} not in {}".format(old[:60], rel))
        with open(self.path(rel), "w", encoding="utf-8", newline="") as f:
            f.write(t.replace(old, new, 1))

    def append(self, rel, text):
        with open(self.path(rel), "a", encoding="utf-8") as f:
            f.write(text)

    def fails(self, *patterns):
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 1, out)
        for p in patterns:
            self.assertRegex(out, "(?m)" + p)
        self.assertRegex(out, r"(?m)^INVENTORY: FAIL \(")
        return out

    def rows(self, name):
        with open(self.path(os.path.join(IG.OUT, name + ".tsv")), encoding="utf-8") as f:
            return IG.parse_tsv(f.read())[2]

    def test_copy_passes(self):
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_new_regex_site(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _planted_rx { return $_[0] =~ /\\Aplanted$/ }\n")
        out = self.fails(r"^STALE tests/contract/inventory/regex\.tsv: not what --write makes$",
                         r"^SITE NEW regex plugin/helper/lib/util\.pm:\d+: sub _planted_rx")
        self.assertNotIn("REGEX UNLISTED", out)
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        row = [r for r in self.rows("regex") if "_planted_rx" in r["code"]][0]
        self.assertEqual((row["sub"], row["kind"], row["dollar"], row["engine"], row["decision"]),
                         ("_planted_rx", "match", "$", "linear", ""))
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_regex_literal_no_list_holds(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _planted_bare { for (@_) { return 1 if /\\Aplanted\\z/ } return 0 }\n")
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        out = self.fails(r"^REGEX UNLISTED plugin/helper/lib/util\.pm:\d+: sub _planted_bare")
        self.assertNotIn("STALE", out)

    def test_file_test_no_scan_finds(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _planted_ft { return -e planted_path($_[0]) ? 1 : 0 }\n")
        orig = IG.STAT_PAT
        try:
            # the scan as it was before function-call operands: the lexer still sees the test
            IG.STAT_PAT = (r"\b(?:lstat|stat|abs_path|realpath|real_path|readlink|symlink)\b"
                           r"|(?:^|[\s(!,;{=&|?:])-[rwxoRWXOezsfdlpSbcugktTBAMC]\s*(?:\$|_\b|\(|\x22|\x27)")
            code, out = run(["--write"], self.root)
            self.assertEqual(code, 0, out)
            out = self.fails(r"^STAT UNLISTED plugin/helper/lib/util\.pm:\d+: -e in sub _planted_ft")
        finally:
            IG.STAT_PAT = orig
        self.assertNotIn("STALE", out)

    def test_json_reply_keys_against_the_printing_row(self):
        p = self.path("tests/contract/cli.json")
        with open(p, encoding="utf-8") as f:
            doc = json.load(f)
        rep = next(r for r in doc["subcommands"]["ident"]["replies"] if r["form"] == "json")
        rep["json"]["planted_key"] = "string"
        rep["json"].pop("watch")
        prj = next(r for r in doc["subcommands"]["project"]["replies"] if r["form"] == "json")
        prj["json"]["exports"] = "string"
        with open(p, "w", encoding="utf-8") as f:
            json.dump(doc, f)
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.fails(r"^JSON CLI DIFFERS ident plugin/helper/cmd/ident\.pl:22: cli\.json lists key planted_key, the printed "
                   r"value has no such key$",
                   r"^JSON CLI DIFFERS ident plugin/helper/cmd/ident\.pl:22: the printed value has key watch, cli\.json "
                   r"does not list it$",
                   r"^JSON CLI DIFFERS project plugin/helper/lib/skills/project_cmd\.pm:\d+: key exports is number in the "
                   r"source \(num\), cli\.json says string$")

    def test_process_call_no_scan_finds(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _planted_proc { my $o = `ls`; return CORE::GLOBAL::exit(0) }\n")
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        out = self.fails(r"^PROC UNLISTED plugin/helper/lib/util\.pm:\d+: backticks in sub _planted_proc")
        self.assertNotIn("STALE", out)

    def test_new_rows_for_the_widened_scans(self):
        self.append("plugin/helper/lib/util.pm",
                    "\nsub _planted_pos { pos($_[0]) = $_[1]; return $-[0] }\n"
                    "our @PLANTED = ({ id => 'p', re => '(^|x)y$' });\n"
                    "sub _planted_hand { return '{\"planted\":' . $_[0] . \"}\\n\" }\n"
                    "sub _planted_fork { my $pid = open(my $fh, '-|'); return $pid }\n"
                    "sub _planted_name { return \"$_[0]/$_[1]->{stem}.md\" }\n")
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        got = {}
        for name in ("regex-other", "json-emit", "process", "names"):
            for r in self.rows(name):
                if "_planted" in r["code"] or "PLANTED" in r["code"]:
                    got.setdefault(name, []).append(r)
        kinds = {r["code"][:20]: (r["kind"], r["g"], r["dollar"]) for r in got["regex-other"]}
        self.assertEqual(kinds["sub _planted_pos { p"], ("pos", "pos(),$-[..]", "-"))
        self.assertEqual(kinds["our @PLANTED = ({ id"], ("string", "-", "$"))
        self.assertEqual([(r["calls"], r["fields"]) for r in got["json-emit"]], [("hand", "hand(planted)")])
        self.assertEqual([r["kind"] for r in got["process"]], ["fork (pipe open)"])
        self.assertEqual([r["user_data"] for r in got["names"]], ["$_[1]->{stem}"])
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_moved_when_a_line_with_the_same_text_is_added(self):
        rel = "plugin/helper/lib/watch/export.pm"
        alarms = [r for r in self.rows("process") if r["site"].startswith(rel + ":") and r["code"] == "alarm 0;"]
        self.assertGreaterEqual(len(alarms), 2)
        p = self.path(os.path.join(IG.OUT, "process.tsv"))
        with open(p, encoding="utf-8") as f:
            lines = f.read().split("\n")
        cols = next(ln for ln in lines if ln.startswith("site\t")).split("\t")
        for i, ln in enumerate(lines):
            if ln.startswith(alarms[0]["site"] + "\t"):
                cells = ln.split("\t")
                cells[cols.index("decision")] = "first alarm 0"
                lines[i] = "\t".join(cells)
        with open(p, "w", encoding="utf-8") as f:
            f.write("\n".join(lines))
        self.edit(rel, "my ($argv, $secs) = @_;", "my ($argv, $secs) = @_;\n    alarm 0;")
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^MOVED hand cells process plugin/helper/lib/watch/export\.pm: \d+ rows had this code, "
                              r"now \d+ \(lines [\d,]+\): check which row each cell belongs to: alarm 0;$")

    def test_listing_sites_name_their_order(self):
        """ROOT 45: a new readdir site gets a row (plant V20 of tests/contract/README.md) and fails until
        its order cell says sort, set or ordered"""
        self.append("plugin/helper/lib/nonce.pm",
                    "\nsub _planted_ls { opendir(my $dh, $_[0]) or return (); return readdir $dh }\n")
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^SITE NEW listing plugin/helper/lib/nonce\.pm:\d+: ")
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.fails(r"^LISTING NO ORDER plugin/helper/lib/nonce\.pm:\d+: sub _planted_ls")

    def test_every_listing_site_names_its_order(self):
        with open(os.path.join(REPO, IG.OUT, "listing.tsv"), encoding="utf-8") as f:
            _h, _c, rows = IG.parse_tsv(f.read())
        calls = [r for r in rows if r["kind"] in ("readdir", "list_dir_max")]
        self.assertGreaterEqual(len(calls), 8)
        for r in calls:
            self.assertRegex(r["order"], r"^(sort|set|ordered): ", r["site"])

    def test_link_without_fallback(self):
        self.append("plugin/helper/lib/copies.pm", "\nsub _planted_link { return link($_[0], $_[1]) ? 1 : 0 }\n")
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.fails(r"^LINK NO FALLBACK plugin/helper/lib/copies\.pm:\d+: sub _planted_link")

    def test_header_count_rg_does_not_give(self):
        orig = IG.Scan.command
        try:
            IG.Scan.command = lambda sc: "echo 999" if sc.id == "S1" and "qr" in sc.pattern and "split" not in sc.pattern else orig(sc)
            if not (shutil.which("rg") and shutil.which("sh")):
                self.skipTest("rg or sh not on PATH")
            code, out = run(["--check"], self.root)
        finally:
            IG.Scan.command = orig
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^SCAN regex S1: rg counts 999, the header says \d+$")

    def test_hand_edited_count(self):
        p = self.path(os.path.join(IG.OUT, "devices.tsv"))
        with open(p, encoding="utf-8") as f:
            t = f.read()
        t2 = re.sub(r"(?m)^(#   S1 [^\n]*: )(\d+)$", lambda m: m.group(1) + str(int(m.group(2)) + 1), t)
        self.assertNotEqual(t, t2)
        with open(p, "w", encoding="utf-8") as f:
            f.write(t2)
        self.fails(r"^STALE tests/contract/inventory/devices\.tsv: not what --write makes$")

    def test_lexer_error(self):
        self.append("plugin/helper/lib/util.pm", "\nmy $planted = 'never closed;\n")
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"^INVENTORY: FAIL \(plugin/helper/lib/util\.pm: unterminated")

    def test_hand_cells_follow_their_line_and_drop_when_it_changes(self):
        rel = "plugin/helper/cmd/checkpoint.pl"
        target = [r for r in self.rows("regex") if r["site"].startswith(rel + ":")][0]
        p = self.path(os.path.join(IG.OUT, "regex.tsv"))
        with open(p, encoding="utf-8") as f:
            lines = f.read().split("\n")
        cols = next(ln for ln in lines if ln.startswith("site\t")).split("\t")
        for i, ln in enumerate(lines):
            if ln.startswith(target["site"] + "\t"):
                cells = ln.split("\t")
                cells[cols.index("decision")] = "Rust regex, $ as \\z"
                lines[i] = "\t".join(cells)
        with open(p, "w", encoding="utf-8") as f:
            f.write("\n".join(lines))
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)          # a decision is a hand cell: the file is still in --write form
        # a line inserted above: the site moves down one line and keeps its decision
        self.edit(rel, "use strict;", "use strict;\n# planted line")
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.assertNotIn("DROPPED", out)
        no = int(target["site"].rsplit(":", 1)[1])
        moved = [r for r in self.rows("regex") if r["site"] == "{}:{}".format(rel, no + 1)][0]
        self.assertEqual(moved["decision"], "Rust regex, $ as \\z")
        # the line itself changes: its decision is dropped, and --write says so
        self.edit(rel, target["code"], target["code"].replace("=~", "=~ ", 1))
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^DROPPED hand cell regex plugin/helper/cmd/checkpoint\.pl: ")
        self.assertFalse(any(r["decision"] for r in self.rows("regex")))


    # ---- new forms, today's caps, length wrappers, nested and joined JSON keys

    ARGS_RET = "    return $opt->{sid};\n"

    def in_args(self, code):
        self.edit("plugin/helper/lib/args.pm", self.ARGS_RET, "    " + code + " return $opt->{sid};\n")

    def test_new_forms_are_rows(self):
        """Each form is a row of its list: a site the source gains shows as SITE NEW."""
        for code, name in (("my $p1 = qq($opt->{root}/x);", "paths"),
                           ("syswrite(STDOUT, $writer, 4096);", "caps"),
                           ("seek(STDIN, -65536, 2);", "caps"),
                           ("my $cut = sprintf('%.200s', $writer);", "caps"),
                           ("my $big = 1 if $size > 65536;", "caps"),
                           ("use sigtrap qw(die normal-signals);", "process"),
                           ("my $js = '{' . join(',', map { \"\\\"$_\\\":1\" } sort keys %$opt) . '}';", "json-emit"),
                           ("my $cw = Cwd::getcwd();", "stat")):
            with self.subTest(code=code):
                self.tearDown()
                self.setUp()
                self.in_args(code)
                self.fails(r"^SITE NEW {} plugin/helper/lib/args\.pm:\d+: ".format(re.escape(name)))

    def test_today_caps_rows(self):
        rows = {r["site"]: r for r in self.rows("caps")}
        for site, kind in (("plugin/helper/lib/watch/status.pm:241", "measure,compare"),
                           ("plugin/helper/lib/skills/lint.pm:414", "measure"),
                           ("plugin/helper/lib/skills/lint.pm:415", "compare"),
                           ("plugin/helper/lib/skills/publish.pm:214", "measure"),
                           ("plugin/helper/lib/skills/export.pm:135", "measure")):
            self.assertEqual(rows[site]["kind"], kind, site)
        stat = {r["site"] for r in self.rows("stat")}
        self.assertIn("plugin/helper/lib/repomode.pm:168", stat)

    def test_length_wrapper_must_be_listed(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _planted_len { my ($s) = @_; return length $s }\n")
        self.fails(r"^CAPS WRAPPER UNLISTED plugin/helper/lib/util\.pm:\d+: sub _planted_len returns a length")

    def test_nested_and_joined_json_keys(self):
        self.edit("plugin/helper/lib/skills/project_cmd.pm", "valid => $b->($d->{valid})", "ok => $b->($d->{valid})")
        self.edit("plugin/helper/lib/checkpoint.pm", "measured_block => $block", "measured => $block")
        self.fails(r"^JSON CLI DIFFERS project plugin/helper/lib/skills/project_cmd\.pm:\d+: cli\.json lists key decl\.valid, "
                   r"the printed value has no such key$",
                   r"^JSON CLI DIFFERS project \S+: the printed value has key decl\.ok, cli\.json does not list it$",
                   r"^JSON CLI DIFFERS checkpoint plugin/helper/lib/checkpoint\.pm:97: cli\.json lists key measured_block, ")


    # ---- other spellings of each list's class get a row (or an UNLISTED line)

    GF = "plugin/helper/lib/skills/gitfacts.pm"
    GF_LINE = "    return $USABLE = 1;\n"

    def test_other_spellings_get_rows(self):
        cases = (
            ("open(my $planted_fh, \"ps -p $$ |\") if $ENV{X_PLANTED};", "process"),
            ("my $planted = readpipe('ps') if $ENV{X_PLANTED};", "process"),
            ("my $planted = bytes::length($git);", "caps"),
            ("local $/ = \\65536 if $ENV{X_PLANTED};", "caps"),
            ("my $planted = pack('A200', $git);", "caps"),
            ("my $planted = @ARGV > 5000;", "caps"),
            ("my $planted = $git >= 4096;", "caps"),
            ("my $planted = Cwd::cwd();", "stat"),
            ("my $planted = sprintf('%04d/%02d', 1, 2);", "paths"),
            ("my $planted = POSIX::getuid();", "devices"),
            ("my $planted = $);", "devices"),
            ("my $planted = '{' . '\"ok\":' . 1 . '}';", "json-emit"),
            ("my $planted = $obj->{max} // 0; my %o = (max => 3000 - 40);", "caps"),
        )
        for code, name in cases:
            with self.subTest(code=code):
                self.tearDown()
                self.setUp()
                self.edit(self.GF, self.GF_LINE, "    " + code + "\n" + self.GF_LINE)
                self.fails(r"^SITE NEW {} plugin/helper/lib/skills/gitfacts\.pm:\d+: ".format(re.escape(name)))

    def test_unknown_jsonc_function_and_stat_wrapper(self):
        self.edit(self.GF, self.GF_LINE, "    my $planted = jsonc::encode_line({ a => 1 });\n" + self.GF_LINE)
        self.fails(r"^JSON UNLISTED plugin/helper/lib/skills/gitfacts\.pm:\d+: jsonc::encode_line in ")
        self.tearDown()
        self.setUp()
        self.append(self.GF, "\nsub _planted_where { return Cwd::abs_path($_[0]) }\n")
        self.fails(r"^STAT WRAPPER UNLISTED plugin/helper/lib/skills/gitfacts\.pm:\d+: sub _planted_where returns a resolved path")

    def test_stat_buffer_reads(self):
        """`stat _` and `stat(_)` after lstat or -l reuse the lstat buffer; File::stat::lstat is one lstat."""
        for code, kind, fol, op in (("lstat($git); my @planted = stat _;", "lstat,stat", "no,no", "-,_ (from lstat)"),
                                    ("my $planted = -l $git; my @s = stat(_);", "-l,stat", "no,no", "expr,_ (from -l)"),
                                    ("File::stat::lstat($git); my $planted = -f _;", "lstat,-f", "no,no", "-,_ (from lstat)")):
            with self.subTest(code=code):
                self.tearDown()
                self.setUp()
                self.edit(self.GF, self.GF_LINE, "    " + code + "\n" + self.GF_LINE)
                code_, out = run(["--write"], self.root)
                self.assertEqual(code_, 0, out)
                row = [r for r in self.rows("stat") if "planted" in r["code"]][0]
                self.assertEqual((row["kind"], row["follows"], row["operand"]), (kind, fol, op), row)

class SizeAndSlashSpellings(unittest.TestCase):
    """Planted forms: a size compared through a reference or a hash's keys, a slash as
    chr(47) or a sprintf argument, syscall and Sys::Hostname each get a row."""

    setUp, tearDown, path, edit, append, fails = (Planted.setUp, Planted.tearDown, Planted.path, Planted.edit,
                                                  Planted.append, Planted.fails)

    def test_new_spellings_get_rows(self):
        for code, lst in (("return $#{$h} > 999;", "caps"), ("return scalar(@{$h}) > 1000;", "caps"),
                          ("return keys(%$h) > 5000;", "caps"), ("return $x . chr(47) . 'a';", "paths"),
                          ("return sprintf('%s%s%s', $x, '/', 'a');", "paths"), ("return syscall(39);", "process"),
                          ("require Sys::Hostname; return Sys::Hostname::hostname();", "devices")):
            with self.subTest(code=code):
                self.tearDown()
                self.setUp()
                self.edit("plugin/helper/lib/nonce.pm", "\n1;\n",
                          "\n1; sub _planted { my ($x, $fh, $h, @a) = @_; " + code + " }\n")
                self.fails(r"^SITE NEW {} plugin/helper/lib/nonce\.pm:\d+".format(lst))


if __name__ == "__main__":
    unittest.main()
