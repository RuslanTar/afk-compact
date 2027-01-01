"""Tests of tools/vectors-gen and tools/lib/vectors_check.py (the vectors): the branch passes, two
runs write the same bytes, a planted fault in a temp copy fails with its line, and the ten
hand-written spec files agree with an independent reading of their rules (W-PROC-1 through
Perl's POSIX and identity.pm; W-PATH-1, W-FS-5, w_path_3's W-PATH-2/3/5 checks, w_root_check's
W-PATH-3 root check, W-PROC-4's executable rule, W-PROC-2's parent walk with E-5 and W-ENC's
command-line reading through reference readings written here;
w_enc_paths through this host's real path and, on this Mac's XS Cwd, Perl's
skills::util::abs_path)."""
import importlib.machinery, importlib.util, io, json, os, re, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
GEN = os.path.join(REPO, "tools", "vectors-gen")
VDIR = os.path.join(REPO, "tests", "vectors")
PERL = "/usr/bin/perl"


def load_check():
    path = os.path.join(REPO, "tools", "lib", "vectors_check.py")
    loader = importlib.machinery.SourceFileLoader("vectors_check", path)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("vectors_check", loader))
    loader.exec_module(mod)
    return mod


VC = load_check()


def check_dir(vdir):
    out = io.StringIO()
    code = VC.main(["--dir", vdir], root=REPO, out=out)
    return code, out.getvalue()


def lines_of(stem):
    with open(os.path.join(VDIR, stem + ".jsonl"), encoding="utf-8") as f:
        return [json.loads(l) for l in f]


def tracked_files():
    """The checkout's tracked files (git ls-files), or, without git, every file under REPO but
    .git, tmp and node_modules, and Python's __pycache__ folders (ignored, so never tracked)."""
    try:
        r = subprocess.run(["git", "-C", REPO, "ls-files", "-z"], capture_output=True)
        if r.returncode == 0 and r.stdout:
            return [os.fsdecode(p) for p in r.stdout.split(b"\0") if p]
    except OSError:
        pass
    out = []
    for d, subs, files in os.walk(REPO):
        subs[:] = [s for s in subs if s != "__pycache__"
                   and not (d == REPO and s in (".git", "tmp", "node_modules"))]
        out += [os.path.relpath(os.path.join(d, f), REPO).replace(os.sep, "/") for f in files]
    return out


class Branch(unittest.TestCase):
    def test_gen_check_passes(self):
        r = subprocess.run([GEN, "--check"], cwd=REPO, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertRegex(r.stdout, r"(?m)^VECTORS-CHECK: PASS \(23 files, \d+ lines\)$")
        self.assertRegex(r.stdout, r"(?m)^VECTORS: PASS \(13 files from Perl, \d+ cases; 10 spec files, \d+ cases\)$")

    def test_shapes_pass(self):
        code, out = check_dir(VDIR)
        self.assertEqual(code, 0, out)

    def test_twice_same_bytes(self):
        """acceptance 1: two runs of the generator give no diff, and equal what is committed"""
        with tempfile.TemporaryDirectory() as t:
            outs = []
            for k in ("a", "b"):
                d = os.path.join(t, k)
                r = subprocess.run([GEN, "--write", "--out", d], cwd=REPO, capture_output=True, text=True)
                self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
                outs.append(d)
            names = sorted(os.listdir(outs[0]))
            self.assertEqual(names, sorted(os.listdir(outs[1])))
            self.assertEqual(len(names), 14)   # 13 Perl files and INDEX.tsv
            for n in names:
                with open(os.path.join(outs[0], n), "rb") as a, open(os.path.join(outs[1], n), "rb") as b, \
                        open(os.path.join(VDIR, n), "rb") as c:
                    x = a.read()
                    self.assertEqual(x, b.read(), n)
                    self.assertEqual(x, c.read(), n)

    def test_counts(self):
        """acceptance 2: every Perl file has at least as many cases as its builtin checks"""
        rows = VC.read_index(os.path.join(VDIR, "INDEX.tsv"))
        self.assertEqual(sorted(rows), sorted(f + ".jsonl" for f in VC.BUILTINS + VC.SPEC))
        for f, row in rows.items():
            with open(os.path.join(VDIR, f), encoding="utf-8") as fh:
                n = sum(1 for _ in fh)
            self.assertEqual(int(row["cases"]), n, f)
            if row["source"] == "perl":
                self.assertGreaterEqual(n, int(row["checks"]), f)
                self.assertGreater(int(row["checks"]), 0, f)
        # the counts the builtins make today, all 12 (recounted by hand from run.pl's loops:
        # json_roundtrip the *.json files under tests/ (774 since the 24 tests/scenarios files, 775 with
        # tests/contract/files.json, 777 with platform.json and platform.schema.json, 817 with
        # the 40 tests/launcher/cases files, 820 with 3 more cases, 821 with
        # tests/windows/kit/steps.json, 822 with R-1-json-codec's lone-surrogates.json, 826 with the
        # R-4 start-time cases' 3 case.json files and stat-lines.json, 827 with tests/scenarios/wait-hup.json,
        # 828 with tests/scenarios/skills-run-int.json, 829 with T02-prev-copy's case.json, 830 with
        # tests/scenarios/drawn-values.json, 842 with the 12 port-fix scenarios tests/scenarios/pf-*.json,
        # 843 with pf-cw1-skills-no-sid.json, 844 with the targets-windows-rows case, 851 with the
        # probe kit: allow.json and three plugin.json and hooks.json, 852 with
        # tests/scenarios/pf-watch-roots-guard.json, 855 with its -logdir, -no-fallback and -cli
        # twins, 856 with -unchecked, 857 with H-1-roots-guard's case.json, 858 with R-1-json-codec's
        # non-ascii-escapes.json, 863 with AT-RN-06's five _rn06 runner fixtures, 865 with its f and g, 866 with
        # the kit's tests/windows/kit/x-steps.json, 867 with the launcher case root-link-arrow, 869 with
        # AT-RN-07's two _rn07 runner fixtures, 870 with AT-RN-06's h, the symptom past the cut, 872
        # with AT-RN-08's two _rn08 runner fixtures, 875 with its c, d/1 and d/2, 876 with AT-RN-09's
        # _rn09/a, 880 with AT-RN-10's _rn10/a, b, c/1 and c/2, 884 with the scenarios follow-up's w-proc-5-host,
        # w-path-6-long-path, w-fs-7-devices and w-fs-7-child-null, 885 with w-proc-5-host-written, 886
        # with report-name-concurrent, 1137 since the 0.1.11 merge: the release's own case.json and
        # fixture files, and the port's restart-claim-race, keep-warm-state-writers and report-name-clash);
        # jsonc_bytes 6 object comparisons and the
        # 5 %want keys; sha 2 known vectors and 13 lengths; stamp 1 zone x 6 epochs; secret_corpus
        # 44 scans + 30 classed redactions + 18 HARD redactions + 19 names; detect 70 table rows (88 since
        # the 0.1.11 merge);
        # settings_prod 4 prod() + 14 matches; repo_check 6 roots; roots_guard 55 cases (13 forms,
        # 30 check, 12 refused); bd2 44 entries; assemble 226 (338 since the 0.1.11 merge)
        # goldens; handoff_turn_api 6 + 1 + 1 + 1 calls; runtime_fill 3 want keys)
        # since the 0.1.17 merge: json_roundtrip 1179 (the release's new case.json files and the launcher's
        # seams-need-test-stage case; 1180 with the launcher case cmd-cache-bar; 1181 with AT-RN-11's
        # lstart1-met inner case; 1184 with the launcher cases seams-need-test-stage-routes,
        # seams-need-test-stage-routed and record-needs-test-stage; 1186 with AT-RN-11's two
        # needs-die inner cases; 1192 with AT-RN-12's case and its five inner cases; 1196 with its lint, near
        # and next inner cases and the lint case's fixture setup; 1198 with its starts and date inner cases;
        # 1199 with AT-RN-10's _rn10/d; 1230 with AT-RN-13's case, its 27 inner cases and their three setups
        # files), secret_corpus 127 and
        # bd2 56 (0.1.12's path-shaped corpus entries, their fragments that name a local folder split off)
        # since the merge of 0.1.22: json_roundtrip 8834 (0.1.19 to 0.1.22's case.json files, the rulings
        # suites most of them, and AT-RN-14's case and its six inner cases), detect_tsv 121 (MK-01's
        # summaries/scopeless table, read once for its two cases); json_roundtrip 8835 with the launcher
        # case hook-rulings-off
        # since the merge of 0.1.23: json_roundtrip 9070 (its case.json files, the rulings suites most of
        # them, a tempfiles fixture, and AT-RN-15's case and its five inner cases); 9072 with the case.json
        # files of WIN-LK-01 and WIN-LK-05; 9082 with those of the ten NF cases
        # since the merge of 0.1.25: json_roundtrip 9086 (the case.json files of CC346-01, CC346-02, RP-197a
        # and RP-197b), detect_tsv 141 (CC346-01's summaries/cc346 table, 20 rows);
        # 9087 with the case.json file of SL-01; 9123 with native-record's 36 new case.json files,
        # 9133 with OV-01 to OV-10; 9140 with auto-resume's seven new case.json files, 9142 with
        # tests/scenarios/auto-interrupt-race.json and auto-reserve-race.json; 9150 with AT-AP-34 and AT-AP-36 to AT-AP-42;
        # 9158 since AT-AP-42 is split by topic into AT-AP-42 to AT-AP-50; 9166 with LG-17 to LG-24;
        # 9168 with LG-25 and LG-26, 9170 with LG-27 and LG-28, 9171 with AT-AP-51, 9179 with LG-29 to LG-36,
        # 9180 with AT-AP-52, 9183 with LG-37 to LG-39, 9190 with LG-40 to LG-46, 9194 with LG-47 to LG-50,
        # 9202 with LG-51 to LG-58, 9205 with LG-59 to LG-61,
        # 9210 with LG-62 to LG-65 and AT-AP-53, 9213 with LG-66 to LG-68, 9214 with NF-35,
        # 9215 with tests/windows/kit/p-steps.json, 9216 with HT-TG-03
        want = {"json_roundtrip": 9216, "jsonc_bytes": 11, "sha_vectors": 15, "stamp_spec": 6, "secret_corpus": 127,
                "detect_tsv": 141, "settings_prod": 18, "repo_check": 6, "roots_guard": 55, "bd2_pins": 56, "assemble_goldens": 338,
                "handoff_turn_api": 9, "assembly_runtime_fill": 3}
        self.assertEqual(sorted(want), sorted(VC.BUILTINS))
        for b, n in want.items():
            self.assertEqual(rows[b + ".jsonl"]["checks"], str(n), b)
        # json_roundtrip's count is the *.json files under tests/, walked here on its own
        n_json = sum(1 for top, _, fs in os.walk(os.path.join(REPO, "tests"), followlinks=True) for f in fs if f.endswith(".json"))
        self.assertEqual(rows["json_roundtrip.jsonl"]["checks"], str(n_json))

    def test_twin(self):
        """assembly_runtime_fill tests run.pl's assembly_runtime(), not the helper: no __test twin;
        w_enc is checked by starting a process with the line's command line, not through __test"""
        rows = VC.read_index(os.path.join(VDIR, "INDEX.tsv"))
        self.assertEqual(sorted(f for f, r in rows.items() if r["twin"] == "no"), ["assembly_runtime_fill.jsonl"])
        self.assertEqual(sorted(f for f, r in rows.items() if r["twin"] == "process"), ["w_enc.jsonl"])
        self.assertTrue(all(r["twin"] in ("yes", "no", "process") for r in rows.values()))

    def test_ruling_marks(self):
        """the Perl lines that pin an open question carry its id; none is open now: T11-Q1
        and T11-Q2 are settled as copy and T11-Q3 as U+FFFD, so their lines
        carry no mark and bind the native helper"""
        marked = {l["id"]: l["ruling"] for f in VC.BUILTINS for l in lines_of(f) if "ruling" in l}
        self.assertEqual(marked, {})
        with open(os.path.join(VDIR, "README.md"), encoding="utf-8") as f:
            readme = f.read()
        open_part, _, settled = readme.partition("## Settled rulings")
        for q in set(marked.values()):
            self.assertRegex(open_part, r"(?m)^\| %s \| " % q)
        for q in ("T11-Q1", "T11-Q2", "T11-Q3"):
            self.assertRegex(settled, r"(?m)^\| %s \| " % q)
            self.assertNotRegex(open_part, r"(?m)^\| %s \| " % q)
        ids = {l["id"] for l in lines_of("json_roundtrip")}
        self.assertTrue({"edge:cesu_surrogate", "edge:inf", "edge:neg_inf"} <= ids)

    # ROOT 40's guard. Every tracked file that holds surrogate escape text is named here, so a new
    # one fails test_escape_text_stays_ascii until it is sorted into one of the two lists.
    # Escape-text data (the text pins what a reader does): each line with any \uXXXX escape stays
    # ASCII; True means the whole file is ASCII.
    ESCAPE_DATA = {"tests/helper/cases/core/R-1-json-codec/lone-surrogates.json": True,
                   "tests/helper/cases/core/R-1-json-codec/non-ascii-escapes.json": True,
                   "tests/launcher/cases/argv-non-ascii.json": False,
                   "tests/scenarios/pf-lone-surrogate-readers.json": False,
                   "tests/vectors/w_enc.jsonl": False,
                   "tools/vectors-gen": False}
    # Escape text in prose or code beside characters outside ASCII on the same line, or generated
    # output that its generator's --check holds: the per-line rule cannot apply there.
    ESCAPE_PROSE = {"PORT-DEBT.md": "ledger prose",
                    "native/src/jsonc.rs": "code: the decoder's doc and its unit tests' byte literals",
                    "native/src/testkit.rs": "code: the __test harness's JSON reader and its tests",
                    "native/tests/cmd_queue.rs": "code: a question record's JSON as a byte literal",
                    "native/tests/cmd_trial.rs": "code: trial records as byte literals",
                    "native/tests/corelib.rs": "code: JSON inputs as raw and byte literals",
                    "native/tests/export_rows.pl": "code: rows as JSON text",
                    "native/tests/jsonc.rs": "code: inputs beside jsonc.pm's twin",
                    "tests/contract/cli.json": "port_fixes prose (PF-12, PF-13); their pins are vectors",
                    "tests/helper/run.pl": "a comment",
                    "tests/launcher/SPEC.md": "prose",
                    "tests/vectors/README.md": "prose",
                    "tests/vectors/json_roundtrip.jsonl": "generated: tools/vectors-gen --check",
                    "tools/lib/launcher_cases.py": "code: a U+FFFD literal beside the range",
                    "tools/lib/test_launcher_cases.py": "code",
                    "tools/lib/isolate.py": "code: the settings read as jsonc reads it (a lone surrogate as U+FFFD)",
                    "tools/lib/test_isolate.py": "code: its twin tests",
                    "plugin/tests/unit/question.test.ts": "code: the release's mod unit test (0.1.11 merge)",
                    "plugin/tests/unit/_gen/corpus.gen.ts": "generated: tools/fixtures-gen --check (0.1.19's scopeless "
                                                            "summaries: an s= value as an escaped surrogate pair)"}

    def test_escape_text_stays_ascii(self):
        """ROOT 40's guard: escape text (lone surrogates above all) stays ASCII escape text. A tool
        that turns valid \\uXXXX text into the characters (lone ones pass through, or come out as
        U+FFFD or as encoded surrogate bytes) would change what the lines pin. Over every tracked
        file: no encoded surrogate (bytes ED A0-BF xx, which no UTF-8 text holds); each file with
        surrogate escape text is listed as data or prose; a data file keeps such text, and each of its
        lines with escape text is ASCII."""
        sur = re.compile(rb"\\u[dD][89a-fA-F][0-9a-fA-F]{2}")
        esc = re.compile(r"\\u[0-9A-Fa-f]{4}")
        found = set()
        for rel in tracked_files():
            try:
                with open(os.path.join(REPO, rel), "rb") as f:
                    data = f.read()
            except OSError:
                continue
            self.assertIsNone(re.search(rb"\xed[\xa0-\xbf][\x80-\xbf]", data), rel + " holds an encoded surrogate")
            if sur.search(data):
                found.add(rel)
        unsorted = sorted(found - set(self.ESCAPE_DATA) - set(self.ESCAPE_PROSE))
        self.assertEqual(unsorted, [], "files with surrogate escape text that ESCAPE_DATA or ESCAPE_PROSE do not name")
        for rel, whole in sorted(self.ESCAPE_DATA.items()):
            self.assertIn(rel, found, rel + ": no surrogate escape text left")
            with open(os.path.join(REPO, rel), "rb") as f:
                data = f.read()
            if whole:
                self.assertTrue(data.isascii(), rel + " holds a byte outside ASCII")
            for n, ln in enumerate(data.decode("utf-8").splitlines(), 1):
                if esc.search(ln):
                    self.assertTrue(ln.isascii(), "{}:{}: a line with escape text holds a character outside ASCII".format(rel, n))

    def test_t11_q3_settled(self):
        """T11-Q3 is settled (U+FFFD in every reader): its lines are unmarked, pin U+FFFD, and the README
        lists it under Settled rulings, not Open rulings"""
        by_id = {l["id"]: l for l in lines_of("json_roundtrip")}
        q3 = ["edge:lone_high", "edge:lone_low", "edge:lone_low_max", "edge:high_then_a", "edge:lone_keys_merge",
              "file:tests/helper/cases/core/R-1-json-codec/lone-surrogates.json"]
        for i in q3:
            self.assertNotIn("ruling", by_id[i], i)
        self.assertEqual(by_id["edge:lone_high"]["out"], {"encoded": "\"\ufffd\""})
        self.assertEqual(by_id["edge:lone_keys_merge"]["out"], {"encoded": "{\"\ufffd\":2}"})
        with open(os.path.join(VDIR, "README.md"), encoding="utf-8") as f:
            readme = f.read()
        open_part, _, settled = readme.partition("## Settled rulings")
        self.assertNotRegex(open_part, r"(?m)^\| T11-Q3 \| ")
        self.assertRegex(settled, r"(?m)^\| T11-Q3 \| ")

    def test_mixed_validity_edges(self):
        """each string of a document that is not UTF-8 is read on its own (keys too)"""
        enc = {l["id"]: l["out"].get("encoded") for l in lines_of("json_roundtrip") if l["id"].startswith("edge:")}
        self.assertEqual(enc["edge:mixed_values"], '["\u00e9","\u00e9"]')
        self.assertEqual(enc["edge:latin1_key_utf8_value"], '{"\u00e9":"\u00e9"}')
        self.assertEqual(enc["edge:utf8_key_latin1_value"], '{"\u00e9":"\u00e9"}')
        self.assertEqual(enc["edge:i64min_m1"], "-9.22337203685478e+18")

    def test_port_fix_lines(self):
        """the lines where a port fix has the native helper differ from Perl (PF-13): `out` is the
        native per-string reading, `perl_out` Perl's (the raw UTF-8 bytes read as Latin-1)"""
        by_id = {l["id"]: l for l in lines_of("json_roundtrip")}
        marked = sorted(i for i, l in by_id.items() if "port_fix" in l)
        self.assertEqual(marked, ["edge:escape_keeps_utf8", "edge:escape_keeps_utf8_e9", "edge:wide_beside_raw_valid_escape"])
        l = by_id["edge:escape_keeps_utf8"]
        self.assertEqual(l["port_fix"], "PF-13")
        self.assertEqual(l["out"], {"encoded": '["\u00e9","\u00e9\ufffd"]'})
        self.assertEqual(l["perl_out"], {"encoded": '["\u00e9","\u00c3\u00a9\ufffd"]'})
        # a valid escape past U+00FF (the R0b jsonc lane's case): the raw bytes C3 A9 stay U+00E9 natively
        l = by_id["edge:wide_beside_raw_valid_escape"]
        self.assertEqual(l["port_fix"], "PF-13")
        self.assertEqual(l["in"], {"input": {"$b64": "WyL/IiwiXHUyNjAzXG7DqXgiXQ=="}})
        self.assertEqual(l["out"], {"encoded": '["\u00ff","\u2603\\n\u00e9x"]'})
        self.assertEqual(l["perl_out"], {"encoded": '["\u00ff","\u2603\\n\u00c3\u00a9x"]'})
        self.assertNotIn("port_fix", by_id["edge:mixed_values_rev"])

    def test_depth_offsets(self):
        """the depth refusal names the byte offset where the 514th value is read, not the depth"""
        enc = {l["id"]: l["out"] for l in lines_of("json_roundtrip") if l["id"].startswith("edge:depth_514")}
        self.assertEqual(enc["edge:depth_514"], {"error": "json: nesting too deep at 513"})
        self.assertEqual(enc["edge:depth_514_spaced"], {"error": "json: nesting too deep at 1026"})
        self.assertEqual(enc["edge:depth_514_objects"], {"error": "json: nesting too deep at 2565"})

    def test_no_joined_secret(self):
        """the corpus rule: no vector holds a joined secret value, nor a fragment of 8+ characters
        outside `in.parts`"""
        with open(os.path.join(REPO, "tests", "fixtures", "secrets", "corpus.json"), encoding="utf-8") as f:
            corpus = json.load(f)
        frags = {p for e in corpus["entries"] for p in e.get("fragments", []) if len(p) >= 8}
        joined = {"".join(e.get("fragments", [])) for e in corpus["entries"]}
        for stem in ("secret_corpus", "bd2_pins"):
            for l in lines_of(stem):
                out = json.dumps(l["out"], ensure_ascii=False)
                for j in joined:
                    self.assertNotIn(json.dumps(j, ensure_ascii=False)[1:-1], out, l["id"])
                for p in frags:
                    self.assertNotIn(json.dumps(p, ensure_ascii=False)[1:-1], out, l["id"])

    def test_brand_written_as_placeholder(self):
        """the files whose outputs spell the brand (fill = yes) write it as {{plugin}}, never as the
        name. Only these: other files may hold any text the fixtures hold, the drill name of BT-02
        (14 x's) among it."""
        with open(os.path.join(REPO, "brand.json"), encoding="utf-8") as f:
            name = json.load(f)["name"]
        rows = VC.read_index(os.path.join(VDIR, "INDEX.tsv"))
        filled = sorted(f for f, r in rows.items() if r["fill"] == "yes")
        self.assertEqual(filled, ["assemble_goldens.jsonl", "assembly_runtime_fill.jsonl", "detect_tsv.jsonl"])
        for f in filled:
            with open(os.path.join(VDIR, f), encoding="utf-8") as fh:
                self.assertNotIn(name, fh.read(), f)
        self.assertTrue(any("{{plugin}}" in json.dumps(l["out"]) for l in lines_of("detect_tsv")))

    def test_case_values_are_answered(self):
        """spot checks against the case expectations the builtins compare"""
        hts = {l["id"]: l["out"]["ht"] for l in lines_of("handoff_turn_api") if l["in"]["op"] == "open_for_begin"}
        # step numbers count from 1, as run.pl numbers them: D-18's lib steps are its steps
        # 16, 22, 24 and 30 (array indexes 15, 21, 23, 29)
        with open(os.path.join(REPO, "tests", "helper", "cases", "core", "D-18-handoff-turn-store", "case.json"), encoding="utf-8") as f:
            d18 = json.load(f)
        self.assertEqual([i + 1 for i, s in enumerate(d18["steps"]) if s.get("lib") == "handoff_turn_api"], [16, 22, 24, 30])
        step = "tests/helper/cases/core/D-18-handoff-turn-store step "
        self.assertEqual([hts[step + s + " call 1"] for s in ("16", "22", "24", "30")], ["f1f2f3f4", "c1c2c3c4", "0b0c0d0e", "c1c2c3c4"])
        self.assertEqual(hts[step + "16 call 6"], "c1c2c3c4")
        rc = {l["id"]: l["out"]["result"] for l in lines_of("repo_check")}
        self.assertEqual(rc["tests/helper/cases/core/AT-RM-04-mode-reasons step 20 r14 .claude/handoffs"], "ok")
        self.assertEqual(rc["tests/helper/cases/core/AT-RM-04-mode-reasons step 20 r14 .Git"], "repo-root-in-git-dir")
        st = {l["id"]: l["out"]["stamp"] for l in lines_of("stamp_spec")}
        self.assertEqual(st["America/New_York:1772951400"], "2026-03-08 01:30 -0500")
        self.assertEqual(st["edge:America/New_York:1772953200"], "2026-03-08 03:00 -0400")


class Planted(unittest.TestCase):
    """faults in a temp copy of tests/vectors, read by the shape check"""

    def setUp(self):
        self.t = tempfile.mkdtemp()
        self.v = os.path.join(self.t, "vectors")
        shutil.copytree(VDIR, self.v)

    def tearDown(self):
        shutil.rmtree(self.t)

    def edit_line(self, stem, n, fn):
        p = os.path.join(self.v, stem + ".jsonl")
        with open(p, "rb") as f:
            lines = f.read().split(b"\n")
        lines[n - 1] = fn(lines[n - 1])
        with open(p, "wb") as f:
            f.write(b"\n".join(lines))

    def edit_json(self, stem, n, fn):
        def go(raw):
            o = json.loads(raw.decode("utf-8"))
            fn(o)
            return json.dumps(o, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        self.edit_line(stem, n, go)

    def fails(self, *patterns):
        code, out = check_dir(self.v)
        self.assertEqual(code, 1, out)
        for p in patterns:
            self.assertRegex(out, "(?m)" + p)
        self.assertRegex(out, r"(?m)^VECTORS-CHECK: FAIL \(")

    def test_port_fix_needs_perl_out(self):
        n = [i for i, l in enumerate(lines_of("json_roundtrip"), 1) if l.get("port_fix")][0]
        self.edit_json("json_roundtrip", n, lambda o: o.pop("perl_out"))
        self.fails(r"^SHAPE json_roundtrip\.jsonl:%d: port_fix and perl_out come together$" % n)

    def test_port_fix_same_answer(self):
        n = [i for i, l in enumerate(lines_of("json_roundtrip"), 1) if l.get("port_fix")][0]
        self.edit_json("json_roundtrip", n, lambda o: o.__setitem__("perl_out", o["out"]))
        self.fails(r"^SHAPE json_roundtrip\.jsonl:%d: perl_out equals out" % n)

    def test_missing_out(self):
        self.edit_json("stamp_spec", 2, lambda o: o.pop("out"))
        self.fails(r"^SHAPE stamp_spec\.jsonl:2: keys \['from', 'id', 'in', 'source'\], want")

    def test_wrong_type(self):
        self.edit_json("stamp_spec", 3, lambda o: o["in"].__setitem__("epoch", "1772951400"))
        self.fails(r"^SHAPE stamp_spec\.jsonl:3 in\.epoch: \"1772951400\" is not int$")

    def test_unknown_out_key(self):
        self.edit_json("sha_vectors", 1, lambda o: o["out"].__setitem__("extra", 1))
        self.fails(r"^SHAPE sha_vectors\.jsonl:1 out: unknown keys \['extra'\]$")

    def test_file_sha(self):
        self.edit_json("json_roundtrip", 1, lambda o: o["in"]["input"].__setitem__("sha256", "0" * 64))
        self.fails(r"^SHAPE json_roundtrip\.jsonl:1 in\.input: \$file \S+ has sha256 [0-9a-f]{64}, the line says 0{64}$")

    def test_file_escapes(self):
        self.edit_json("json_roundtrip", 2, lambda o: o["in"]["input"].__setitem__("$file", "../x.json"))
        self.fails(r"^SHAPE json_roundtrip\.jsonl:2 in\.input: \$file '\.\./x\.json' is not a relative repo path")

    def test_bad_digest(self):
        self.edit_json("json_roundtrip", 1, lambda o: o["out"]["encoded"].__setitem__("$sha256", "XYZ"))
        self.fails(r"^SHAPE json_roundtrip\.jsonl:1 out\.encoded: \$sha256 is not 64 lower-case hex$")

    def test_bad_b64(self):
        n = next(i for i, l in enumerate(lines_of("json_roundtrip"), 1) if l["id"] == "edge:latin1")
        self.edit_json("json_roundtrip", n, lambda o: o["in"]["input"].__setitem__("$b64", "***"))
        self.fails(r"^SHAPE json_roundtrip\.jsonl:%d in\.input: \$b64 is not base64$" % n)

    def test_local_path(self):
        self.edit_json("w_path_1", 1, lambda o: o["in"].__setitem__("path", "/Users/someone/x"))
        self.fails(r"^SHAPE w_path_1\.jsonl:1: names a local folder \(/Users/\)$")

    def test_windows_users_allowed(self):
        code, out = check_dir(self.v)
        self.assertEqual(code, 0, out)
        self.assertTrue(any("C:/Users/" in l["out"]["path"] for l in lines_of("w_path_1")))

    def test_not_utf8(self):
        self.edit_line("bd2_pins", 1, lambda raw: raw[:-2] + b"\xed\xa0\x80" + raw[-2:])
        self.fails(r"^SHAPE bd2_pins\.jsonl:1: not well-formed UTF-8")

    def test_not_json(self):
        with open(os.path.join(self.v, "w_fs_5.jsonl"), "ab") as f:
            f.write(b"{not json\n")
        self.fails(r"^SHAPE w_fs_5\.jsonl:\d+: not JSON", r"^SHAPE INDEX\.tsv: w_fs_5\.jsonl has \d+ lines, the row says \d+$")

    def test_duplicate_id(self):
        first = lines_of("repo_check")[0]["id"]
        self.edit_json("repo_check", 2, lambda o: o.__setitem__("id", first))
        self.fails(r"^SHAPE repo_check\.jsonl:2: id .* twice$")

    def test_source_mismatch(self):
        self.edit_json("w_proc_1", 1, lambda o: o.__setitem__("source", "perl"))
        self.fails(r"^SHAPE w_proc_1\.jsonl:1: keys .*|^SHAPE w_proc_1\.jsonl:1: source 'perl', the file's is 'spec'$")

    def test_note_only_on_spec(self):
        self.edit_json("detect_tsv", 1, lambda o: o.__setitem__("note", "x"))
        self.fails(r"^SHAPE detect_tsv\.jsonl:1: keys \['from', 'id', 'in', 'note', 'out', 'source'\]")

    def test_ruling_on_perl_line(self):
        n = next(i for i, l in enumerate(lines_of("json_roundtrip"), 1) if l["id"] == "edge:latin1")
        self.edit_json("json_roundtrip", n, lambda o: o.__setitem__("ruling", "T11-Q9"))
        code, out = check_dir(self.v)
        self.assertEqual(code, 0, out)

    def test_bad_ruling(self):
        n = next(i for i, l in enumerate(lines_of("json_roundtrip"), 1) if l["id"] == "edge:inf")
        self.edit_json("json_roundtrip", n, lambda o: o.__setitem__("ruling", "copy it"))
        self.fails(r"^SHAPE json_roundtrip\.jsonl:%d: ruling 'copy it' is not a question id" % n)

    def test_ruling_not_on_spec(self):
        self.edit_json("w_fs_5", 1, lambda o: o.__setitem__("ruling", "T11-Q1"))
        self.fails(r"^SHAPE w_fs_5\.jsonl:1: keys \[.*'ruling'.*\], want")

    def test_twin_column(self):
        p = os.path.join(self.v, "INDEX.tsv")
        with open(p, encoding="utf-8") as f:
            t = f.read()
        t = re.sub(r"(?m)^(assembly_runtime_fill\.jsonl(?:\t[^\t]*){5})\tno\t", r"\g<1>\tyes\t", t)
        with open(p, "w", encoding="utf-8") as f:
            f.write(t)
        self.fails(r"^SHAPE INDEX\.tsv: assembly_runtime_fill\.jsonl twin 'yes', want 'no'$")

    def test_too_few_cases(self):
        p = os.path.join(self.v, "INDEX.tsv")
        with open(p, encoding="utf-8") as f:
            t = f.read()
        t = re.sub(r"(?m)^(stamp_spec\.jsonl\tstamp_spec\tperl\t\d+\t)\d+", r"\g<1>999", t)
        with open(p, "w", encoding="utf-8") as f:
            f.write(t)
        self.fails(r"^SHAPE INDEX\.tsv: stamp_spec\.jsonl has \d+ cases, fewer than the 999 checks of its builtin$")

    def test_missing_and_extra_file(self):
        os.remove(os.path.join(self.v, "w_fs_5.jsonl"))
        with open(os.path.join(self.v, "other.jsonl"), "w") as f:
            f.write("")
        self.fails(r"^SHAPE w_fs_5\.jsonl: missing$", r"^SHAPE other\.jsonl: not a vector file this check knows$",
                   r"^SHAPE INDEX\.tsv: row for w_fs_5\.jsonl, which does not exist$")


class PlantedGen(unittest.TestCase):
    """faults in a temp copy of the tree, read by tools/vectors-gen --check"""

    @classmethod
    def setUpClass(cls):
        cls.t = tempfile.mkdtemp()
        cls.base = os.path.join(cls.t, "base")
        os.makedirs(os.path.join(cls.base, "tools", "lib"))
        for top in ("plugin", "tests"):
            shutil.copytree(os.path.join(REPO, top), os.path.join(cls.base, top), symlinks=True,
                            ignore=shutil.ignore_patterns("__pycache__", ".DS_Store"))
        for rel in ("brand.json", "tools/vectors-gen", "tools/lib/vectors_check.py"):
            shutil.copy2(os.path.join(REPO, rel), os.path.join(cls.base, rel))

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.t)

    def copy(self, name):
        d = os.path.join(self.t, name)
        shutil.copytree(self.base, d, symlinks=True)
        return d

    def run_check(self, d):
        r = subprocess.run([os.path.join(d, "tools", "vectors-gen"), "--check"], cwd=d, capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    def edit(self, d, rel, old, new):
        p = os.path.join(d, rel)
        with open(p, encoding="utf-8") as f:
            t = f.read()
        self.assertIn(old, t, rel)
        with open(p, "w", encoding="utf-8") as f:
            f.write(t.replace(old, new, 1))

    def test_clean_copy_passes(self):
        code, out = self.run_check(self.copy("clean"))
        self.assertEqual(code, 0, out)

    def test_codec_change_is_caught(self):
        d = self.copy("codec")
        self.edit(d, "plugin/helper/lib/jsonc.pm", "sprintf('\\\\u%04x', ord $1)", "sprintf('\\\\u%04X', ord $1)")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        # since the 0.1.17 merge a release case file with a control character (CACHE-15) is the first line
        self.assertRegex(out, r"(?m)^STALE tests/vectors/json_roundtrip\.jsonl: not what --write makes \(first difference at line \d+ \(id (?:edge:ctl|file:tests/\S+\.json)\)\)")
        self.assertRegex(out, r"(?m)^STALE tests/vectors/jsonc_bytes\.jsonl: ")
        self.assertRegex(out, r"(?m)^VECTORS: FAIL \(")

    def test_new_json_file_is_caught(self):
        """json_roundtrip covers every *.json under tests/: a new one makes the file stale"""
        d = self.copy("newjson")
        with open(os.path.join(d, "tests", "fixtures", "zz-new.json"), "w") as f:
            f.write('{"a": 1}\n')
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^STALE tests/vectors/json_roundtrip\.jsonl: ")
        self.assertRegex(out, r"(?m)^STALE tests/vectors/INDEX\.tsv: ")

    def test_case_change_is_caught(self):
        d = self.copy("case")
        self.edit(d, "tests/helper/cases/core/AT-TS-03-core-stamp/case.json", '"epochs": [1772951400, 1789286400]',
                  '"epochs": [1772951400, 1789286400, 1700000000]')
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^STALE tests/vectors/stamp_spec\.jsonl: ")

    def test_missing_spec_file(self):
        d = self.copy("nospec")
        os.remove(os.path.join(d, "tests", "vectors", "w_path_1.jsonl"))
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^MISSING tests/vectors/w_path_1\.jsonl: the hand-written W-PATH-1")

    def test_extra_file(self):
        d = self.copy("extra")
        with open(os.path.join(d, "tests", "vectors", "zz.jsonl"), "w") as f:
            f.write("")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^EXTRA tests/vectors/zz\.jsonl: neither generated nor a listed spec file$")

    def test_dropped_cases_are_counted(self):
        """acceptance 2: the generator drops cases (the review's three edits); the checks are counted
        apart, so each drop is a COUNT line"""
        d = self.copy("drop")
        g = "tools/vectors-gen"
        self.edit(d, g, "classes => ['HARD'] }]\n                if $cls eq 'HARD';", "classes => ['HARD'] }]\n                if 0;")
        self.edit(d, g, "{ parts => local_split(@{ $_->{fragments} || [] }) }] } @{ $c->{entries} || [] };",
                  "{ parts => local_split(@{ $_->{fragments} || [] }) }] } (@{ $c->{entries} || [] })[0 .. 9];")
        self.edit(d, g, "push @files, $d if $d =~ /\\.json$/;", "push @files, $d if $d =~ /\\.json$/ && $d !~ m{/tests/contract/};")
        code, out = self.run_check(d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^COUNT secret_corpus: 109 cases, fewer than the 127 checks of the builtin$")
        self.assertRegex(out, r"(?m)^COUNT secret_corpus: no line redact-hard:\S+ for the check redact HARD \S+$")
        self.assertEqual(len(re.findall(r"(?m)^COUNT secret_corpus: no line redact-hard:", out)), 18)
        self.assertRegex(out, r"(?m)^COUNT bd2_pins: 10 cases, fewer than the 56 checks of the builtin$")
        self.assertEqual(len(re.findall(r"(?m)^COUNT bd2_pins: no line entry:", out)), 46)
        # json_roundtrip keeps more lines than checks (its edges), so only the per-check lines catch it
        self.assertNotRegex(out, r"(?m)^COUNT json_roundtrip: \d+ cases, fewer")
        self.assertRegex(out, r"(?m)^COUNT json_roundtrip: no line file:tests/contract/\S+\.json for the check decode tests/contract/")
        self.assertRegex(out, r"(?m)^VECTORS: FAIL \(")
        r = subprocess.run([os.path.join(d, g), "--write", "--out", os.path.join(self.t, "drop-out")], cwd=d, capture_output=True, text=True)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertRegex(r.stdout, r"(?m)^COUNT bd2_pins: 10 cases, fewer than the 56 checks")

    def test_repo_key_refused(self):
        """a repo_check case whose repo setup uses a key the rebuilt tree would drop"""
        d = self.copy("repokey")
        self.edit(d, "tests/helper/cases/core/AT-RM-04-mode-reasons/case.json", '{"repo": "$TMP/r14", "files"',
                  '{"repo": "$TMP/r14", "branch": "dev", "files"')
        code, out = self.run_check(d)
        self.assertEqual(code, 2, out)
        self.assertRegex(out, r"(?m)^vectors-gen: tests/helper/cases/core/AT-RM-04-mode-reasons/case\.json: repo setup key\(s\) branch "
                              r"in a repo_check case")

    def test_repo_tree_must_give_the_case_answer(self):
        d = self.copy("repoanswer")
        self.edit(d, "tests/helper/cases/core/AT-RM-04-mode-reasons/case.json", '".Git": "repo-root-in-git-dir"', '".Git": "ok"')
        code, out = self.run_check(d)
        self.assertEqual(code, 2, out)
        self.assertRegex(out, r"(?m)^vectors-gen: tests/helper/cases/core/AT-RM-04-mode-reasons step 20 r14 \.Git: the rebuilt tree gives "
                              r"repo-root-in-git-dir, the case expects ok$")

    def test_golden_mismatch_refused(self):
        """Perl's assemble output must equal the golden the vector names"""
        d = self.copy("golden")
        p = os.path.join(d, "tests", "fixtures", "assembly", "expected", "checkpoint-nudge__base.txt")
        with open(p, "a", encoding="utf-8") as f:
            f.write("planted\n")
        code, out = self.run_check(d)
        self.assertEqual(code, 2, out)
        self.assertRegex(out, r"(?m)^vectors-gen: assemble_goldens golden:checkpoint-nudge__base\.txt: Perl's text differs from "
                              r"tests/fixtures/assembly/expected/checkpoint-nudge__base\.txt$")


# ---------------------------------------------------------------- the spec files

DEVICES = {"CON", "PRN", "AUX", "NUL"} | {p + s for p in ("COM", "LPT") for s in "0123456789\u00b9\u00b2\u00b3"}
FORBIDDEN = set('<>:"/\\|?*%') | {chr(c) for c in range(1, 32)}


def fs5_encode(name):
    """an independent reading of the W-FS-5 rule (tests/vectors/README.md)"""
    out = "".join("".join("%{:02X}".format(b) for b in c.encode("utf-8")) if c in FORBIDDEN else c for c in name)
    if out and out[-1] in ". ":
        out = out[:-1] + "%{:02X}".format(ord(out[-1]))
    if name.split(".")[0].upper() in DEVICES:
        out = "%{:02X}".format(ord(out[0])) + out[1:]
    return out


def fs5_decode(name):
    return re.sub(r"%([0-9A-F]{2})", lambda m: chr(int(m.group(1), 16)), name)


def path1_form(p, os_):
    """an independent reading of the W-PATH-1 rule"""
    if os_ == "unix":
        return p
    if p.startswith("\\\\?\\UNC\\"):
        p = "\\\\" + p[len("\\\\?\\UNC\\"):]
    elif p.startswith("\\\\?\\"):
        p = p[len("\\\\?\\"):]
    p = p.replace("\\", "/")
    # an MSYS /c/x is never read (decided): kept as given
    if re.match(r"\A[a-zA-Z]:", p):
        p = p[0].upper() + p[1:]
    return p


def path3_fold(root, rest):
    """util::clean_path's folding (util.pm:161-176): empty and `.` parts dropped, `..` takes the
    part before it and never goes above the root"""
    parts = []
    for x in rest.split("/"):
        if x in ("", "."):
            continue
        if x == "..":
            if parts:
                parts.pop()
            continue
        parts.append(x)
    return parts


def path3_form(p, os_):
    """W-PATH-1's form for w_path_3: as path1_form, but no MSYS /c/ spelling (decided);
    an absolute path is then folded as util::clean_path folds it (never above /, a
    drive's X:/ or a UNC path's //server/share), so a trailing separator goes too; a relative one
    only loses a trailing separator"""
    if os_ == "unix":
        if p.startswith("/"):
            return "/" + "/".join(path3_fold("/", p[1:]))
        return p[:-1] if len(p) > 1 and p.endswith("/") else p
    if p.startswith("\\\\?\\UNC\\"):
        p = "\\\\" + p[len("\\\\?\\UNC\\"):]
    elif p.startswith("\\\\?\\"):
        p = p[len("\\\\?\\"):]
    p = p.replace("\\", "/")
    if re.match(r"\A[a-zA-Z]:", p):
        p = p[0].upper() + p[1:]
    m = re.match(r"\A([A-Z]:)/(.*)\Z", p, re.S)
    if m:
        return m.group(1) + "/" + "/".join(path3_fold("/", m.group(2)))
    m = re.match(r"\A//([^/]+)/([^/]+)(?:/(.*))?\Z", p, re.S)
    if m:
        parts = path3_fold("/", m.group(3) or "")
        return "//" + m.group(1) + "/" + m.group(2) + ("/" + "/".join(parts) if parts else "")
    if p.endswith("/") and p != "/":
        p = p[:-1]
    return p


def path3_abs(p, os_):
    q = path3_form(p, os_)
    return q.startswith("/") if os_ == "unix" else bool(re.match(r"\A(?:[A-Z]:/|//)", q))


def path3_key(p, os_):
    """unix: the bytes; Windows: each character by its one-to-one upper-case form (a character whose
    upper case is one character takes it, any other is kept: `ß` stays `ß`, as NTFS's one-to-one
    upcase table keeps it), never Python's full mapping (`ß` -> `SS`)"""
    q = path3_form(p, os_)
    return q if os_ == "unix" else "".join(c.upper() if len(c.upper()) == 1 else c for c in q)


def path3_resolve(cwd, p, os_):
    """W-PATH-2's resolve: an absolute path as is, a relative one joined to the cwd, then folded; on
    Windows a rooted path with no drive (`\\x`, `/x`, the MSYS `/c/x` among them) and a
    drive-relative one (`C:x`) are refused (None): neither is a W-PATH-1 form nor a path relative
    to the cwd"""
    if os_ == "windows":
        q = p
        if q.startswith("\\\\?\\"):
            q = q[4:]
        q = q.replace("\\", "/")
        if (q.startswith("/") and not q.startswith("//")) or re.match(r"\A[A-Za-z]:(?!/)", q):
            return None
    q = p if path3_abs(p, os_) else path3_form(cwd, os_) + "/" + p
    return path3_form(q, os_)


def path3_inside(root, p, os_):
    r, q = path3_key(root, os_), path3_key(p, os_)
    return q == r or q.startswith(r if r.endswith("/") else r + "/")


ROOT_UNREADABLE = ("msys", "rooted", "drive-relative")


ROOT_CALL = lambda rel: {"args": ["check-ignore", "-q", "--no-index", "<wt>/" + rel], "cwd": "<wt>", "stdin": None}


def root_check(i):
    """W-PATH-3's root check, as roots.pm check_path answers for a folder that exists
    (made 1) under a work tree with git's answer canned: a spelling W-PATH-2 cannot read refuses as
    root-invalid and asks no git; any other asks git once, about the root in its W-PATH-1 form below the
    work tree (roots_guard's check-made-* call), and reads exit 0 as ignored (ok), a timeout as
    root-unchecked and anything else as root-in-git; on unix only the slash spelling"""
    if i["os"] == "unix" and i["form"] != "slash":
        raise AssertionError("unix w_root_check lines are slash only")
    if i["made"] != 1:
        raise AssertionError("w_root_check lines name a folder that exists (made 1)")
    if i["form"] in ROOT_UNREADABLE:
        return "root-invalid", []
    if i["git"].get("timed_out"):
        return "root-unchecked", [ROOT_CALL(i["rel"])]
    return ("ok" if i["git"]["exit"] == 0 else "root-in-git"), [ROOT_CALL(i["rel"])]


def enc_argv(cmd):
    """an independent reading of the MSVC (2008 and later) command-line rules, as Rust's std reads
    GetCommandLineW: argv[0] ends at a space or tab outside quotes, a quote there only toggles and
    a backslash is kept; after it, 2n backslashes before a quote give n and the quote toggles,
    2n+1 give n and a literal quote, other backslashes are kept, `""` inside quotes is one literal
    quote, a line that ends inside quotes keeps its argument"""
    i, n, argv, cur, q = 0, len(cmd), [], "", False
    while i < n and (q or cmd[i] not in " \t"):
        if cmd[i] == '"':
            q = not q
        else:
            cur += cmd[i]
        i += 1
    argv.append(cur)
    while i < n and cmd[i] in " \t":
        i += 1
    cur, q = "", False
    while i < n:
        c = cmd[i]
        if c in " \t" and not q:
            argv.append(cur)
            cur = ""
            while i < n and cmd[i] in " \t":
                i += 1
            continue
        if c == "\\":
            k = len(cmd[i:]) - len(cmd[i:].lstrip("\\"))
            if i + k < n and cmd[i + k] == '"':
                cur += "\\" * (k // 2) + ('"' if k % 2 else "")
                i += k + (k % 2)
            else:
                cur += "\\" * k
                i += k
        elif c == '"' and q and i + 1 == n:
            break
        elif c == '"' and q and cmd[i + 1] == '"':
            cur += '"'
            i += 2
        elif c == '"':
            q = not q
            i += 1
        else:
            cur += c
            i += 1
    if cur or q:
        argv.append(cur)
    return [a if not any(0xD800 <= ord(ch) <= 0xDFFF for ch in a)
            else "".join("\ufffd" if 0xD800 <= ord(ch) <= 0xDFFF else ch for ch in a) for a in argv]


def proc4_exec(i):
    """an independent reading of W-PROC-4's executable clause: (executable, start, runs), where runs
    is the configured path read as given (on unix a relative one against the cwd), in W-PATH-1
    form; on Windows only an absolute path counts (W-PATH-3); `beside` and `on_path` files never
    count"""
    if i["kind"] != "file":
        return False, "none", None
    p = i["path"]
    if i["os"] == "windows" and not path3_abs(p, "windows"):
        return False, "none", None
    if not path3_abs(p, i["os"]):
        p = path3_form(i["cwd"], i["os"]) + "/" + p
    runs = path3_form(p, i["os"])
    if i["os"] == "unix":
        return (True, "direct", runs) if int(i["mode"], 8) & 0o100 else (False, "none", None)
    name = re.split(r"[/\\]", i["path"])[-1]
    ext = name.rsplit(".", 1)[1].lower() if "." in name else ""
    start = {"exe": "direct", "com": "direct", "bat": "batch", "cmd": "batch"}.get(ext)
    return (True, start, runs) if start else (False, "none", None)


def proc2_walk(i):
    """an independent reading of W-PROC-2's walk (identity.pm claude_pid) on a w_proc_2 table, with
    E-5 (the release's 0.1.11 _walk): (pid, found)"""
    win = i["os"] == "windows"
    rows = {p["pid"]: p for p in i["procs"]}

    def created(pid):
        r = rows.get(pid)
        return int(r["created"]) if r is not None and "created" in r else None

    def parent(pid):
        ppid = rows[pid]["ppid"]
        if not win:
            return ppid
        c, pc = created(pid), created(ppid)
        return ppid if c is not None and pc is not None and pc <= c else 0

    def claude(comm):
        c = comm.rstrip(" \t\n\r\x0b\x0c")
        sep = r"[/\\]" if win else "/"
        base = re.split(sep, re.sub(sep + "+$", "", c).split("\n")[0])[-1]
        if base in ("claude", "claude.exe"):
            return True
        tail = r"(/claude/versions/|\\claude\\versions\\)[^/\\]+$" if win else r"/claude/versions/[^/]+$"
        return re.search(tail, c) is not None

    first = parent(i["self"])
    util_os = i.get("util_os", "MSWin32" if win else "linux")
    cp = i.get("claude_pid")
    if first <= 1 and util_os in ("msys", "cygwin") and cp is not None and re.fullmatch(r"[1-9][0-9]*\n?", cp):
        return int(cp), True
    pid = first
    for _ in range(12):
        if pid <= 1 or pid not in rows:
            break
        if claude(rows[pid]["image"]):
            return pid, True
        pid = parent(pid)
    return first, False


class Spec(unittest.TestCase):
    def test_w_proc_2(self):
        """every line against the reading above; the P-W6 chains, the stale-parent and unreadable-time
        ends, and both sides of E-5's OS test are there"""
        ids, e5 = set(), set()
        for l in lines_of("w_proc_2"):
            i, o = l["in"], l["out"]
            self.assertEqual((o["pid"], o["found"]), proc2_walk(i), l["id"])
            self.assertIn(i["self"], [p["pid"] for p in i["procs"]], l["id"])
            if i["os"] == "windows" and l["id"] != "parent-time-unreadable":
                self.assertTrue(all("created" in p for p in i["procs"]), l["id"])
            if "claude_pid" in i:
                e5.add((i.get("util_os", "MSWin32" if i["os"] == "windows" else "linux") in ("msys", "cygwin"),
                        o["found"]))
                # no line names CLAUDE_PID's pid inside a chain (the release's T-14 anchor is port debt)
                self.assertNotIn(int(i["claude_pid"]), [p["pid"] for p in i["procs"]], l["id"])
            ids.add(l["id"])
        self.assertTrue({"exec-claude-1-up", "psn-claude-2-up", "shps-claude-3-up", "versions-path-backslash",
                         "versions-path-slash", "stale-parent-created-after-child", "parent-time-unreadable",
                         "msys-logger-parent-not-in-table", "claude-12-up-found", "claude-13-up-not-found"} <= ids)
        self.assertEqual(e5, {(True, True), (True, False), (False, False)})

    def test_w_path_3(self):
        fns = set()
        for l in lines_of("w_path_3"):
            i, o, os_ = l["in"], l["out"], l["in"]["os"]
            fns.add(i["fn"])
            if i["fn"] == "absolute":
                self.assertEqual(o["absolute"], path3_abs(i["path"], os_), l["id"])
            elif i["fn"] == "same":
                self.assertEqual(o["same"], path3_key(i["a"], os_) == path3_key(i["b"], os_), l["id"])
            elif i["fn"] == "inside":
                self.assertEqual(o["inside"], path3_inside(i["root"], i["path"], os_), l["id"])
            else:
                self.assertEqual(o["path"], path3_resolve(i["cwd"], i["path"], os_), l["id"])
                self.assertTrue(o["path"] is None or path3_abs(o["path"], os_), l["id"])
            self.assertIn(l["from"], ("W-PATH-2", "W-PATH-3", "W-PATH-5"), l["id"])
            # the Windows temp base is P-W8's answer; unix keeps today's /tmp base
            self.assertEqual(l["from"] == "W-PATH-5" and os_ == "windows", l.get("pending") == "P-W8", l["id"])
        # w_path_3 holds the pure path checks only: the guard-level root check is w_root_check's
        self.assertEqual(fns, {"absolute", "same", "inside", "resolve"})
        plan = [l for l in lines_of("w_path_3") if l["id"] == "inside-base-test"]
        self.assertEqual([(l["in"]["root"], l["in"]["path"], l["out"]["inside"]) for l in plan],
                         [("C:/Users/X/.claude", "c:/users/x/.CLAUDE/x", True)])

    def test_w_root_check(self):
        """D-17 at the guard: both drive spellings refused under a work tree that git does not ignore,
        git asked about the root in W-PATH-1 form, and every spelling W-PATH-2 cannot read refused with
        no git call"""
        rc = set()
        for l in lines_of("w_root_check"):
            i, o = l["in"], l["out"]
            self.assertEqual((o["result"], o["git"]), root_check(i), l["id"])
            self.assertEqual(l["from"], "W-PATH-3", l["id"])
            self.assertTrue(l["id"].startswith("root-check-"), l["id"])
            rc.add((i["os"], i["form"], o["result"]))
        self.assertTrue({("windows", "backslash", "root-in-git"), ("windows", "slash", "root-in-git"),
                         ("windows", "backslash", "ok"), ("windows", "backslash", "root-unchecked"),
                         ("unix", "slash", "root-in-git")} <= rc, rc)
        self.assertTrue({("windows", f, "root-invalid") for f in ROOT_UNREADABLE} <= rc, rc)

    def test_w_proc_4(self):
        seen, traps = set(), set()
        for l in lines_of("w_proc_4"):
            i, o = l["in"], l["out"]
            got = proc4_exec(i)
            self.assertEqual((o["executable"], o["start"], o["runs"]), got, l["id"])
            seen.add((i["os"], got[:2]))
            # a relative path names its cwd; a trap file (beside it, on PATH) is never what runs
            self.assertEqual("cwd" in i, not path3_abs(i["path"], i["os"]), l["id"])
            for k in ("beside", "on_path"):
                if k in i:
                    traps.add((k, o["executable"]))
                    names = i[k] if k == "on_path" else [path3_form(i["path"], i["os"]).rsplit("/", 1)[0] + "/" + b for b in i[k]]
                    self.assertNotIn(o["runs"], [path3_form(n, i["os"]) for n in names], l["id"])
            self.assertEqual(l["from"], "platform.json W-PROC-4", l["id"])
        for os_, start in (("windows", "direct"), ("windows", "batch"), ("windows", "none"), ("unix", "direct"), ("unix", "none")):
            self.assertIn((os_, (start != "none", start)), seen)
        # the read-as-given clause has lines that a lookup adding .exe or searching PATH fails
        self.assertEqual(traps, {("beside", True), ("beside", False), ("on_path", True), ("on_path", False)})
        # on Windows a relative path or bare name naming a real file (one a repository could plant
        # in the project folder) is not executable
        planted = {l["id"] for l in lines_of("w_proc_4")
                   if l["in"]["os"] == "windows" and "cwd" in l["in"] and l["in"]["kind"] == "file"}
        self.assertTrue({"win-relative-cmd", "win-bare-name-cwd", "win-drive-relative", "win-rooted-no-drive"} <= planted)

    def test_w_fs_2(self):
        """an independent reading of the rows.jsonl save (watch/cache.pm save; D-16): the first
        len bytes, then new, in the same file; the mtime is the file system's only when the save
        changes nothing (a cut to the file's own size and no append)"""
        ids = set()
        for l in lines_of("w_fs_2"):
            i, o = l["in"], l["out"]
            before = i["before"].encode("utf-8")
            self.assertLessEqual(i["len"], len(before), l["id"])
            self.assertEqual(o["after"].encode("utf-8"), before[:i["len"]] + i["new"].encode("utf-8"), l["id"])
            self.assertIs(o["same_file"], True, l["id"])
            noop = i["len"] == len(before) and i["new"] == ""
            self.assertEqual(o["mtime"], "either" if noop else "moves", l["id"])
            ids.add(l["id"])
        # the no-op save's own shape, and a save whose bytes end as they were but whose size moved on the way
        self.assertTrue({"noop-same-size", "rebuilt-same-bytes"} <= ids)

    def test_w_enc(self):
        """W-ENC's command-line reading: every line against the reading above; Microsoft's table rows
        as remembered (argv[1..]); the lines whose argv[0] needs no quoting also round-trip through
        Python's subprocess.list2cmdline, which quotes for the same rules"""
        doc = {"ms-table-quoted": ["a b c", "d", "e"], "ms-table-escaped-quote": ['ab"c', "\\", "d"],
               "ms-table-backslashes-kept": ["a\\\\\\b", "de fg", "h"], "ms-table-odd-backslashes": ['a\\"b', "c", "d"],
               "ms-table-even-backslashes": ["a\\\\b c", "d", "e"], "ms-table-doubled-quote": ['ab" c d']}
        seen = set()
        for l in lines_of("w_enc"):
            argv = l["out"]["argv"]
            self.assertEqual(argv, enc_argv(l["in"]["cmdline"]), l["id"])
            self.assertEqual(l["from"], "W-ENC", l["id"])
            if l["id"] in doc:
                self.assertEqual(argv[1:], doc[l["id"]], l["id"])
                seen.add(l["id"])
            if not any(c in argv[0] for c in ' \t"') and "\ufffd" not in "".join(argv):
                self.assertEqual(enc_argv(subprocess.list2cmdline(argv)), argv, l["id"])
        self.assertEqual(seen, set(doc))

    def test_w_fs_5(self):
        for l in lines_of("w_fs_5"):
            name, win = l["in"]["name"], l["out"]["windows"]
            self.assertEqual(l["out"]["unix"], name, l["id"])
            self.assertEqual(win, fs5_encode(name), l["id"])
            self.assertEqual(fs5_decode(win), name, l["id"])
            self.assertFalse(set(win) & (FORBIDDEN - {"%"}), l["id"])
            self.assertNotIn(win[-1], ". ", l["id"])
            self.assertNotIn(win.split(".")[0].upper(), DEVICES, l["id"])

    def test_w_path_1(self):
        for l in lines_of("w_path_1"):
            got = path1_form(l["in"]["path"], l["in"]["os"])
            self.assertEqual(got, l["out"]["path"], l["id"])
            if l["in"]["os"] == "windows":
                self.assertNotIn("\\", got, l["id"])
                self.assertFalse(got.startswith("//?/"), l["id"])

    def test_w_proc_1_against_perl(self):
        """epoch from the creation time; lstart as identity.pm's /proc branch formats a start
        time; lstart_epoch (identity.pm) gives the epoch back, or one of the two in a repeated hour"""
        rows = lines_of("w_proc_1")
        for l in rows:
            ft = int(l["in"]["filetime"])
            self.assertEqual((ft - 116444736000000000) // 10 ** 7, l["out"]["epoch"], l["id"])
        prog = r'''
use strict; use warnings; use POSIX ();
use lib "%s/plugin/helper/lib"; require "util.pm"; require "identity.pm";
while (my $l = <STDIN>) {
    chomp $l; my ($tz, $e) = split / /, $l;
    $ENV{TZ} = $tz; POSIX::tzset();
    (my $s = POSIX::strftime('%%a %%b %%e %%H:%%M:%%S %%Y', localtime $e)) =~ s/  / /g;
    print "$s\t" . (0 + identity::lstart_epoch($s)) . "\n";   # epoch 0 comes back as "0 but true"
}
''' % REPO
        stdin = "".join("{} {}\n".format(l["in"]["tz"], l["out"]["epoch"]) for l in rows)
        r = subprocess.run([PERL, "-e", prog], input=stdin, capture_output=True, text=True, env=dict(os.environ, LC_ALL="C"))
        self.assertEqual(r.returncode, 0, r.stderr)
        for l, got in zip(rows, r.stdout.splitlines()):
            s, back = got.split("\t")
            self.assertEqual(s, l["out"]["lstart"], l["id"])
            rt = l["out"]["roundtrip"]
            want = rt["one_of"] if isinstance(rt, dict) else [rt]
            self.assertIn(int(back), want, l["id"])
            self.assertIn(l["out"]["epoch"], want, l["id"])

    def test_w_enc_paths(self):
        """each line's tree made for real: this host's real path (os.path.realpath) of the line's
        path, and Perl's skills::util::abs_path (inventory's resolution; correct with the XS Cwd
        of this Mac, not with Cwd's pure-Perl fast_abs_path, which MSYS Perl likely uses: seen on Windows), give the
        line's out, with every name's bytes as given"""
        prog = r'''
use strict; use warnings;
use lib "%s/plugin/helper/lib"; require "util.pm"; require "skills/util.pm";
binmode STDOUT, ':encoding(UTF-8)';
my ($cwd, $p) = @ARGV;
utf8::decode($_) for $cwd, $p;
chdir(util::to_bytes($cwd)) or die "chdir: $!";
print skills::util::abs_path($p), "\n";
''' % REPO
        for l in lines_of("w_enc_paths"):
            i = l["in"]
            w = tempfile.mkdtemp(prefix="w-enc-")
            try:
                real = os.path.realpath(w)
                for a in i["tree"]:
                    if "mkdir" in a:
                        os.makedirs(os.path.join(w, a["mkdir"]), exist_ok=True)
                    else:
                        f = os.path.join(w, a["file"])
                        os.makedirs(os.path.dirname(f), exist_ok=True)
                        open(f, "w").close()
                home = os.path.join(real, i["home"]) if "home" in i else os.path.join(real, "no-home")
                cwd = os.path.join(real, i["cwd"]) if i["cwd"] else real
                p = i["path"].replace("<w>", real)
                p = home + p[1:] if p.startswith("~/") else p
                p = p if p.startswith("/") else os.path.join(cwd, p)
                got = os.path.realpath(p)
                self.assertTrue(got.startswith(real + "/"), l["id"])
                self.assertEqual("<w>" + got[len(real):], l["out"]["path"], l["id"])
                self.assertNotIn("\u00c3", l["out"]["path"].replace("r\u00c3\u00a4ume", ""), l["id"])
                r = subprocess.run([PERL, "-e", prog, cwd, i["path"].replace("<w>", real)], capture_output=True,
                                   env=dict(os.environ, HOME=home))
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertEqual("<w>" + r.stdout.decode("utf-8").rstrip("\n")[len(real):], l["out"]["path"],
                                 l["id"] + " (Perl)")
            finally:
                shutil.rmtree(w)


if __name__ == "__main__":
    unittest.main()
