"""Tests of tools/regex-spans-gen (the span goldens): the branch passes, two runs write the same bytes, an
independent reading of the files (shapes, inputs rebuilt from their byte values, every pattern
against every input of its class, the coverage of acceptance 2, no secret-shaped value or local
path written), Python's `re` agrees with Perl's spans on the ASCII lines, and planted faults in a
temp copy fail with their lines (a 64th pattern, an edited pattern, a pattern nothing matches, a
stray file), while a rename changes no file."""
import base64, glob, hashlib, json, os, re, shutil, subprocess, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
GEN = os.path.join(REPO, "tools", "regex-spans-gen")
SDIR = os.path.join(REPO, "tests", "vectors", "regex-spans")
CLASSES = ["secret", "marker", "class", "time", "ledger", "risk"]
SPAN_FILES = [c + ".jsonl" for c in CLASSES]
GENERATED = sorted(["patterns.jsonl", "inputs.jsonl"] + SPAN_FILES)
LOCAL = re.compile(rb"(?<![A-Za-z]:)/Users/|/home/|/var/folders/|/private/tmp/|~/\.claude")
SPEC = os.path.join("plugin", "assets", "handoff-spec.json")
with open(os.path.join(REPO, "brand.json"), encoding="utf-8") as _f:
    # the store script's path is made from the plugin's name (brand.json), which BT-02 renames
    STORE = "plugin/scripts/" + json.load(_f)["name"] + "-store"
with open(os.path.join(REPO, "plugin", ".claude-plugin", "plugin.json"), encoding="utf-8") as _f:
    OWN_VERSION = json.load(_f)["version"]   # the plugin's own version: a citation of it is no past version's


def jsonl(path):
    with open(path, encoding="utf-8") as f:
        return [json.loads(l) for l in f]


def build(v):
    """bytes of a byte value (README "inputs.jsonl")"""
    if isinstance(v, str):
        return v.encode("utf-8")
    if isinstance(v, dict) and set(v) == {"$hex"}:
        return bytes.fromhex(v["$hex"])
    if isinstance(v, dict) and set(v) == {"$cat"}:
        return b"".join(build(x) for x in v["$cat"])
    if isinstance(v, dict) and set(v) == {"$rep", "n"}:
        return build(v["$rep"]) * v["n"]
    raise AssertionError("not a byte value: {!r}".format(v)[:200])


# Perl's extended UTF-8 (perl 5.34 utf8::decode): sequence length by lead byte, and the least
# value each length may hold (a smaller one is an overlong form, refused).
PERL_LEADS = [(0xc0, 0xdf, 2, 0x80), (0xe0, 0xef, 3, 0x800), (0xf0, 0xf7, 4, 0x10000), (0xf8, 0xfb, 5, 0x200000),
              (0xfc, 0xfd, 6, 0x4000000), (0xfe, 0xfe, 7, 0x80000000), (0xff, 0xff, 13, 1 << 36)]
PERL_MAX = (1 << 63) - 1   # IV_MAX: a larger code point is refused


def lax_utf8(b):
    """Perl's utf8::decode, which util::text uses. It is laxer than RFC 3629 (and than Python's
    surrogatepass, which still stops at U+10FFFF and 4 bytes): it takes surrogates and
    noncharacters, code points past U+10FFFF, and Perl's 5- to 13-byte forms up to IV_MAX. It
    refuses overlong forms, stray continuation bytes and truncated sequences."""
    i = 0
    while i < len(b):
        c = b[i]
        if c < 0x80:
            i += 1
            continue
        lead = next((x for x in PERL_LEADS if x[0] <= c <= x[1]), None)
        if lead is None:
            return False
        n, least = lead[2], lead[3]
        tail = b[i + 1:i + n]
        if len(tail) != n - 1 or any(not 0x80 <= t <= 0xbf for t in tail):
            return False
        v = c & (0x7f >> n) if n < 7 else 0
        for t in tail:
            v = (v << 6) | (t & 0x3f)
        if v < least or v > PERL_MAX:
            return False
        i += n
    return True


class Data:
    loaded = None

    @classmethod
    def get(cls):
        if cls.loaded is None:
            pats = jsonl(os.path.join(SDIR, "patterns.jsonl"))
            ins = jsonl(os.path.join(SDIR, "inputs.jsonl"))
            spans = {c: jsonl(os.path.join(SDIR, c + ".jsonl")) for c in CLASSES}
            cls.loaded = (pats, ins, spans)
        return cls.loaded


class Branch(unittest.TestCase):
    def test_check_passes(self):
        r = subprocess.run([GEN, "--check"], cwd=REPO, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertRegex(r.stdout, r"(?m)^REGEX-SPANS: PASS \(75 patterns: secret 18, marker 8, class 23, time 6, ledger 11, risk 9; "
                                   r"\d+ inputs; \d+ span lines, \d+ with a match, 0 empty matches; lookahead 7, backref 1, lookbehind 0\)$")

    def test_twice_same_bytes(self):
        """acceptance 3: two runs of the generator give no diff, and equal what is committed"""
        with tempfile.TemporaryDirectory() as t:
            outs = []
            for k in ("a", "b"):
                d = os.path.join(t, k)
                r = subprocess.run([GEN, "--write", "--out", d], cwd=REPO, capture_output=True, text=True)
                self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
                outs.append(d)
            self.assertEqual(sorted(os.listdir(outs[0])), GENERATED)
            self.assertEqual(sorted(os.listdir(outs[1])), GENERATED)
            for n in GENERATED:
                with open(os.path.join(outs[0], n), "rb") as a, open(os.path.join(outs[1], n), "rb") as b, \
                        open(os.path.join(SDIR, n), "rb") as c:
                    x = a.read()
                    self.assertEqual(x, b.read(), n)
                    self.assertEqual(x, c.read(), n + " differs from the committed file")

    def test_folder_holds_only_generated_files_and_readme(self):
        self.assertEqual(sorted(os.listdir(SDIR)), sorted(GENERATED + ["README.md"]))


class Reading(unittest.TestCase):
    """an independent reading of the committed files"""

    def test_patterns(self):
        pats, _, _ = Data.get()
        self.assertEqual(len(pats), 75)   # acceptance 1 (63 first; 0.1.11 adds 10; 0.1.16 adds standing_words_re; 0.1.19 adds marker_scopeless_re)
        ids = [p["id"] for p in pats]
        self.assertEqual(len(set(ids)), 75)
        for p in pats:
            self.assertEqual(set(p) - {"name"}, {"id", "path", "class", "re", "chars", "features"}, p["id"])
            self.assertIn(p["class"], CLASSES)
            self.assertEqual(p["chars"], any(ord(ch) > 0x7f for ch in p["re"]), p["id"])
        per = {c: sum(1 for p in pats if p["class"] == c) for c in CLASSES}
        self.assertEqual(per, {"secret": 18, "marker": 8, "class": 23, "time": 6, "ledger": 11, "risk": 9})
        feats = {p["id"]: p["features"] for p in pats if p["features"]}
        self.assertEqual(feats, {"secret_rules.pem": ["lookahead", "backref"], "secret_rules.cloud-key-bare": ["lookahead"],
                                 "secret_rules.high-entropy": ["lookahead"], "readonly_cmd_re": ["lookahead"],
                                 "risk_classes.credential-read": ["lookahead"], "test_build_re": ["lookahead"],
                                 "standing_words_re": ["lookahead"]})

    def test_patterns_are_the_specs(self):
        """every pattern is the spec's text with the brand written as `plugin`, and the key rule
        (re, *_re, *regex) finds exactly these in the spec"""
        pats, _, _ = Data.get()
        with open(os.path.join(REPO, "plugin", ".claude-plugin", "plugin.json"), encoding="utf-8") as f:
            brand = json.load(f)["name"]
        with open(os.path.join(REPO, SPEC), encoding="utf-8") as f:
            spec = json.load(f)
        found = {}

        def walk(v, path, inre):
            if isinstance(v, dict):
                for k in v:
                    walk(v[k], path + [k], inre or bool(re.fullmatch(r"re|.*_re|.*regex", k)))
            elif isinstance(v, list):
                for i, x in enumerate(v):
                    walk(x, path + [str(i)], inre)
            elif isinstance(v, str) and inre:
                found[".".join(path)] = v
        walk(spec, [], False)
        self.assertEqual(sorted(found), sorted(p["path"] for p in pats))
        for p in pats:
            self.assertEqual(p["re"], found[p["path"]].replace(brand, "plugin"), p["id"])
            self.assertNotIn(brand, p["re"])

    def test_readers_table(self):
        """README "Readers": each of the 75 patterns has one row; a site outside brackets is a
        line that compiles (`qr/` or `compile(`), a caller in brackets a line that reads the spec"""
        pats, _, _ = Data.get()
        ids = [p["id"] for p in pats]
        with open(os.path.join(SDIR, "README.md"), encoding="utf-8") as f:
            readme = f.read()
        at = readme.index("Each pattern's compile sites")
        rows = []
        for l in readme[at:].splitlines()[1:]:
            if l.startswith("| Patterns") or l.startswith("|---"):
                continue
            if not l.startswith("|"):
                if rows:
                    break
                continue
            rows.append([c.strip() for c in l.strip("|").split("|")])
        seen = []
        lib = os.path.join(REPO, "plugin", "helper", "lib")
        for cells in rows:
            self.assertEqual(len(cells), 4, cells)
            for name in re.findall(r"`([^`]+)`", cells[0]):
                if name.endswith(".*"):
                    got = [i for i in ids if i.startswith(name[:-1])]
                    self.assertTrue(got, name)
                    seen += got
                else:
                    self.assertIn(name, ids)
                    seen.append(name)
            for cell in cells[1:]:
                outside = re.sub(r"\([^)]*\)", "", cell)
                for m in re.finditer(r"`([a-z_/]+\.pm):([0-9,-]+)`", cell):
                    path = os.path.join(lib, m.group(1))
                    with open(path, encoding="utf-8") as f:
                        src = f.read().splitlines()
                    nums = [int(x) for x in re.split(r"[,-]", m.group(2))]
                    is_site = m.group(0) in outside
                    for n in nums:
                        self.assertLessEqual(n, len(src), m.group(0))
                        line = src[n - 1]
                        if is_site:
                            self.assertRegex(line, r"qr/|compile\(", m.group(0))
                        else:
                            self.assertIn("spec", line, m.group(0))
        self.assertEqual(sorted(seen), sorted(ids))

    def test_inputs(self):
        _, ins, _ = Data.get()
        ids = [x["id"] for x in ins]
        self.assertEqual(len(ids), len(set(ids)))
        for x in ins:
            self.assertEqual(set(x), {"id", "class", "from", "decoded", "length", "sha256", "text"}, x["id"])
            self.assertIn(x["class"], CLASSES + ["edge"])
            self.assertTrue(x["id"].startswith(x["class"] + "/"), x["id"])
            b = build(x["text"])
            self.assertEqual(len(b), x["length"], x["id"])
            self.assertEqual(hashlib.sha256(b).hexdigest(), x["sha256"], x["id"])
            self.assertEqual(x["decoded"], any(c >= 0x80 for c in b) and lax_utf8(b), x["id"])
        edges = {x["id"] for x in ins if x["class"] == "edge"}
        for e in ("empty", "nl", "crlf", "vt", "hibytes", "allbytes", "utf8", "invalid", "surrogate", "long-a", "long-b64", "long-lines"):
            self.assertIn("edge/" + e, edges)
        by = {x["id"]: build(x["text"]) for x in ins}
        self.assertEqual(by["edge/hibytes"], bytes(range(0x80, 0x100)))
        self.assertEqual(by["edge/allbytes"], bytes(range(256)))
        self.assertGreaterEqual(len(by["edge/long-a"]), 65536)
        edits = {x["id"].rsplit("~", 1)[1] for x in ins if "~" in x["id"]}
        self.assertEqual(edits, {"nl", "nl2", "crlf", "vt", "letter", "digit", "latin1", "invalid", "hibytes", "glued", "long"})

    def test_lax_only_inputs(self):
        """the inputs Perl decodes and RFC 3629 does not: a surrogate, a code point past U+10FFFF,
        Perl's 5- and 6-byte forms (README "inputs.jsonl", the T11-Q1 question)"""
        _, ins, _ = Data.get()
        lax = []
        for x in ins:
            b = build(x["text"])
            try:
                b.decode("utf-8")
                strict = True
            except UnicodeDecodeError:
                strict = False
            if x["decoded"] and not strict:
                lax.append(x["id"])
        self.assertEqual(lax, ["edge/surrogate", "edge/above-unicode", "edge/perl-5byte", "edge/perl-6byte"])

    def test_lax_utf8_is_perls(self):
        """lax_utf8 gives perl's own utf8::decode answer on probe forms and on every input"""
        _, ins, _ = Data.get()
        probes = ["f4908080", "f7bfbfbf", "f888808080", "fbbfbfbfbf", "fc8480808080", "fdbfbfbfbfbf", "fe828080808080",
                  "fe808080808080", "ff808080808081808080808080", "ff808080808080808080808080", "ff8087bfbfbfbfbfbfbfbfbfbf",
                  "ff808880808080808080808080", "ff818080808080808080808080", "ff8088808080808080808080",
                  "f0808080", "e08080", "f08f8080", "f880808080", "fc8080808080", "c0af", "c180", "eda080", "edbfbf",
                  "efbfbe", "f4908080e9", "80", "bf", "c2", "e2", "f4", "c3a9", "e29faa"]
        probes += [build(x["text"]).hex() for x in ins if any(c >= 0x80 for c in build(x["text"]))]
        r = subprocess.run(["perl", "-ne", "chomp; my $b = pack('H*', $_); print utf8::decode($b) ? 1 : 0, qq(\\n)"],
                           input="\n".join(probes) + "\n", capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        perl = [l == "1" for l in r.stdout.splitlines()]
        self.assertEqual(len(perl), len(probes))
        diff = [(h[:40], p) for h, p in zip(probes, perl) if lax_utf8(bytes.fromhex(h)) != p]
        self.assertEqual(diff, [])

    def test_span_lines(self):
        """every pattern against every input of its class and every edge, in each mode the input
        has; spans in bounds, in order, not overlapping; text-mode offsets on character starts"""
        pats, ins, spans = Data.get()
        inputs = {x["id"]: x for x in ins}
        data = {x["id"]: build(x["text"]) for x in ins}
        for c in CLASSES:
            want = []
            mine = [x["id"] for x in ins if x["class"] == c] + [x["id"] for x in ins if x["class"] == "edge"]
            for p in (p for p in pats if p["class"] == c):
                for i in mine:
                    for m in (("bytes", "text") if inputs[i]["decoded"] else ("both",)):
                        want.append((p["id"], i, m))
            got = [(l["pattern"], l["input"], l["mode"]) for l in spans[c]]
            self.assertEqual(got, want, c)
            for l in spans[c]:
                self.assertEqual(set(l), {"pattern", "input", "mode", "spans"})
                b = data[l["input"]]
                last = 0
                for m in l["spans"]:
                    s, e = m[0]
                    self.assertTrue(last <= s <= e <= len(b), l)
                    last = e
                    for g in m[1:]:
                        if g is not None:
                            self.assertTrue(s <= g[0] <= g[1] <= e, l)
                    if l["mode"] == "text":
                        for o in [s, e] + [x for g in m[1:] if g for x in g]:
                            self.assertFalse(o < len(b) and 0x80 <= b[o] < 0xc0, ("offset inside a character", l))

    def test_cover(self):
        """acceptance 2: each pattern has an input it matches and one it does not"""
        pats, _, spans = Data.get()
        hit, miss = set(), set()
        for c in CLASSES:
            for l in spans[c]:
                (hit if l["spans"] else miss).add(l["pattern"])
        ids = {p["id"] for p in pats}
        self.assertEqual(ids - hit, set())
        self.assertEqual(ids - miss, set())

    def test_nothing_secret_or_local_written(self):
        """no file holds a hit of the rules Python reads as Perl does (the ASCII rules without
        lookahead), nor a home or temp folder path (patterns.jsonl, the spec's own text, aside)"""
        pats, _, _ = Data.get()
        rules = [re.compile(p["re"].encode()) for p in pats
                 if p["class"] == "secret" and not p["chars"] and not p["features"]]
        self.assertEqual(len(rules), 15)
        for n in GENERATED:
            with open(os.path.join(SDIR, n), "rb") as f:
                t = f.read()
            for r in rules:
                h = r.search(t)
                self.assertIsNone(h, (n, h and h.group(0)[:12]))
            if n != "patterns.jsonl":
                self.assertIsNone(LOCAL.search(t), n)

    def test_python_re_agrees_on_ascii(self):
        """On inputs without a byte >= 0x80 and patterns without non-ASCII text, Python's bytes
        `re` reads these patterns as Perl does (ASCII \\s with VT, `$` before a final newline), so
        its finditer spans must be the generator's: a check of how the spans were taken."""
        pats, ins, spans = Data.get()
        data = {x["id"]: build(x["text"]) for x in ins}
        rx = {p["id"]: re.compile(p["re"].encode()) for p in pats if not p["chars"]}
        n = 0
        for c in CLASSES:
            for l in spans[c]:
                b = data[l["input"]]
                if l["pattern"] not in rx or any(x >= 0x80 for x in b):
                    continue
                got = [[list(m.span())] + [list(m.span(g)) if m.span(g) != (-1, -1) else None for g in range(1, m.re.groups + 1)]
                       for m in rx[l["pattern"]].finditer(b)]
                self.assertEqual(got, l["spans"], (l["pattern"], l["input"]))
                n += 1
        self.assertGreater(n, 5000)


class PlantedGen(unittest.TestCase):
    """faults in a temp copy of the tree, read by tools/regex-spans-gen --check"""

    @classmethod
    def setUpClass(cls):
        cls.t = tempfile.mkdtemp(prefix="regex-spans-")
        cls.base = os.path.join(cls.t, "base")
        for top in ("plugin/helper/lib", "plugin/hooks/lib", "plugin/assets", "plugin/.claude-plugin", "plugin/scripts",
                    "tests/fixtures/secrets", "tests/vectors/regex-spans"):
            shutil.copytree(os.path.join(REPO, top), os.path.join(cls.base, top), symlinks=True,
                            ignore=shutil.ignore_patterns("__pycache__", ".DS_Store"))
        os.makedirs(os.path.join(cls.base, "tools"))
        shutil.copy2(GEN, os.path.join(cls.base, "tools", "regex-spans-gen"))

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.t)

    def copy(self, name):
        d = os.path.join(self.t, name)
        shutil.copytree(self.base, d, symlinks=True)
        return d

    def run_check(self, d):
        r = subprocess.run([os.path.join(d, "tools", "regex-spans-gen"), "--check"], cwd=d, capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    def edit(self, d, rel, old, new):
        p = os.path.join(d, rel)
        with open(p, encoding="utf-8") as f:
            t = f.read()
        self.assertIn(old, t)
        with open(p, "w", encoding="utf-8") as f:
            f.write(t.replace(old, new, 1))

    def test_unplanted_copy_passes(self):
        code, out = self.run_check(self.copy("clean"))
        self.assertEqual(code, 0, out)

    README = "tests/vectors/regex-spans/README.md"

    def test_readme_citations_are_held(self):
        """The README's helper line citations are held by its Line anchors list (CITE)"""
        d = self.copy("cite-moved")
        self.edit(d, self.README, "may not hold (`skills/wait.pm:170`)", "may not hold (`skills/wait.pm:171`)")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^CITE tests/vectors/regex-spans/README\.md:\d+: skills/wait\.pm:171 is in no line of its "
                              r"\"Line anchors\" list ")
        self.assertRegex(out, r"(?m)^CITE UNUSED tests/vectors/regex-spans/README\.md: the anchor "
                              r"plugin/helper/lib/skills/wait\.pm:170-170 is cited nowhere above it$")
        d = self.copy("cite-drift")
        self.edit(d, "plugin/helper/lib/skills/wait.pm", "sub _parse_cond {", "# planted\nsub _parse_cond {")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^CITE ANCHOR tests/vectors/regex-spans/README\.md: skills/wait\.pm:152 does not hold ")
        for name, text, want in (
                ("cite-full", "plugin/helper/lib/lock.pm:47", r"plugin/helper/lib/lock\.pm:47 is in no line"),
                ("cite-own", OWN_VERSION + "'s lock.pm:47", r"lock\.pm:47 is in no line"),
                ("cite-amb", "export.pm:1", r"export\.pm is the name of several helper files"),
                # a name that resolves to no file, another spelling of a line citation, the mod's code
                ("cite-nofile", "utils.pm:1", r"utils\.pm:1 names no file of the checkout"),
                ("cite-form", "util.pm line 1", r"`util\.pm line 1` is a line citation in a form that is not read"),
                ("cite-ts", "plugin/hooks/lib/detect.ts:180", r"plugin/hooks/lib/detect\.ts:180 is in no line"),
                # Review: a file with no extension, written with its folder; the other spellings
                ("cite-store", STORE + ":9999", re.escape(STORE) + r":9999 is in no line"),
                ("cite-form-of", "line 1 of util.pm", r"`line 1 of util\.pm` is a line citation in a form that is not read"),
                ("cite-form-hash", "util.pm#L1", r"`util\.pm#L1` is a line citation in a form that is not read"),
                ("cite-form-comma", "util.pm, line 1", r"`util\.pm, line 1` is a line citation in a form that is not read")):
            d = self.copy(name)
            self.edit(d, self.README, "matched with `index`, not compiled.", "matched with `index`, not compiled (" + text + ").")
            code, out = self.run_check(d)
            self.assertEqual(code, 1, out)
            self.assertRegex(out, r"(?m)^CITE (?:NOFILE |FORM )?tests/vectors/regex-spans/README\.md(:\d+)?: " + want)
        d = self.copy("cite-past")
        self.edit(d, self.README, "matched with `index`, not compiled.", "matched with `index`, not compiled (0.1.11's lock.pm:47).")
        code, out = self.run_check(d)
        self.assertEqual(code, 0, out)

    def test_readme_citation_holes_are_closed(self):
        """Review: a range's end, a `./` path, a commit's possessive and a version after a
        citation list (read as line 0)"""
        for name, new in (("cite-end-long", "12-25"), ("cite-end-short", "12-15")):
            d = self.copy(name)
            self.edit(d, self.README, "(`skills/spec.pm:12-21`,", "(`skills/spec.pm:" + new + "`,")
            self.edit(d, self.README, "skills/spec.pm:12-21 sub load {", "skills/spec.pm:" + new + " sub load {")
            code, out = self.run_check(d)
            self.assertEqual(code, 1, out)
            self.assertRegex(out, r"(?m)^CITE ANCHOR tests/vectors/regex-spans/README\.md: skills/spec\.pm:" + new +
                             r" does not hold `return \$SPEC;\\n\}` once, ending on line ")
        d = self.copy("cite-end-one")
        self.edit(d, self.README, "skills/spec.pm:12-21 sub load { ... return $SPEC;\\n}", "skills/spec.pm:12-21 sub load {")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^CITE ANCHOR tests/vectors/regex-spans/README\.md: skills/spec\.pm:12-21 is a range: ")
        for name, text in (("cite-dot", "./plugin/helper/lib/lock.pm:47"), ("cite-commit", "651c10b1's lock.pm:47")):
            d = self.copy(name)
            self.edit(d, self.README, "matched with `index`, not compiled.", "matched with `index`, not compiled (" + text + ").")
            code, out = self.run_check(d)
            self.assertEqual(code, 1, out)
            self.assertRegex(out, r"(?m)^CITE tests/vectors/regex-spans/README\.md:\d+: (plugin/helper/lib/)?lock\.pm:47 "
                                  r"is in no line")
        # a bare `:N` is read against the file citation before it in its paragraph, and one with
        # no file citation before it is reported (CITE BARE)
        d = self.copy("cite-bare")
        self.edit(d, self.README, "may not hold (`skills/wait.pm:170`)", "may not hold (`skills/wait.pm:170`, then :999)")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^CITE tests/vectors/regex-spans/README\.md:\d+: skills/wait\.pm:999 is in no line")
        d = self.copy("cite-bare-none")
        self.edit(d, self.README, "does not cover them.\n", "does not cover them (:47).\n")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^CITE BARE tests/vectors/regex-spans/README\.md:\d+: :47 follows no file citation")
        d = self.copy("cite-list-version")
        self.edit(d, self.README, "(`skills/spec.pm:12-21`,", "(`skills/spec.pm:12-21, 0.1.11's lock.pm:47`,")
        code, out = self.run_check(d)
        self.assertEqual(code, 0, out)
        d = self.copy("cite-none")
        self.edit(d, self.README, "\n## Line anchors\n", "\n## Anchors\n")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^CITE tests/vectors/regex-spans/README\.md: no \"Line anchors\" section")

    def test_a_64th_pattern(self):
        d = self.copy("p64")
        self.edit(d, SPEC, '"lane_re": "', '"planted_re": "^planted$",\n  "lane_re": "')
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^COUNT patterns: 76, want 75$")
        self.assertRegex(out, r"(?m)^PATTERN planted_re: no class in tools/regex-spans-gen @CLASSES$")
        self.assertRegex(out, r"(?m)^STALE tests/vectors/regex-spans/patterns\.jsonl: not what --write makes")
        self.assertRegex(out, r"(?m)^REGEX-SPANS: FAIL \(76 patterns")

    def test_an_edited_pattern(self):
        d = self.copy("edit")
        self.edit(d, SPEC, '[0-9]{2}:[0-9]{2} [+-][0-9]{4}"', '[0-9]{2}:[0-9]{2} [+-][0-9]{2}:?[0-9]{2}"')
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^STALE tests/vectors/regex-spans/patterns\.jsonl: not what --write makes \(first difference at line \d+ \(id time_re\)\)")
        self.assertRegex(out, r"(?m)^STALE tests/vectors/regex-spans/time\.jsonl: not what --write makes \(first difference at line \d+ \(time_re time/\S+ \w+\)\)")

    def test_a_pattern_nothing_matches(self):
        d = self.copy("cover")
        self.edit(d, SPEC, '"lane_adopt_re": "^lane:[A-Za-z0-9._/-]+$"', '"lane_adopt_re": "^lane:[A-Za-z0-9._/-]+$planted"')
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^COVER lane_adopt_re: no input matches it")

    def test_a_stray_file(self):
        d = self.copy("extra")
        with open(os.path.join(d, "tests", "vectors", "regex-spans", "zz.jsonl"), "w") as f:
            f.write("{}\n")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^EXTRA tests/vectors/regex-spans/zz\.jsonl: not a file the generator writes$")

    def test_a_rename_changes_no_file(self):
        """BT-02: under another brand the goldens are the same bytes"""
        d = self.copy("rename")
        mf = os.path.join(d, "plugin", ".claude-plugin", "plugin.json")
        with open(mf, encoding="utf-8") as f:
            m = json.load(f)
        old = m["name"]
        m["name"] = "x" * 14
        with open(mf, "w", encoding="utf-8") as f:
            json.dump(m, f)
        p = os.path.join(d, SPEC)
        with open(p, encoding="utf-8") as f:
            t = f.read()
        self.assertIn(old, t)
        with open(p, "w", encoding="utf-8") as f:
            f.write(t.replace(old, "x" * 14))
        code, out = self.run_check(d)
        self.assertEqual(code, 0, out)


if __name__ == "__main__":
    unittest.main()
