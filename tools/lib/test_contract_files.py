"""Tests of tools/contract-files (the files contract): the branch passes, --write is a no-op on it, the
written-path check over call records finds what it must (unmatched paths, kinds, modes, writers,
removers, rows without the envelope) and finds each call's roots from its argv, environment,
settings file and repository declaration, fixture entries and deviations hold only in their own
cases, the WARN lines name what did not run, and each planted fault in a temp copy of the parts
the tool reads makes --check exit 1 with its line."""
import importlib.machinery, importlib.util, io, json, os, re, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "contract-files")


def load_tool():
    loader = importlib.machinery.SourceFileLoader("contract_files", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("contract_files", loader))
    loader.exec_module(mod)
    return mod


CF = load_tool()
# the plugin's name (brand.json): BT-02 runs these tests in a copy renamed to another one
BRAND = CF.contract_cite.brand_name(REPO)
SID = "11111111-2222-4333-8444-555555555555"
VARS = {"HOME": "$TMP/home", "ROOT": "$HOME/.local/state/" + BRAND + "/handoffs", "WATCH": "$ROOT/.watch",
        "DISP": "$HOME/.local/state/" + BRAND + "/disposable",
        "SID": {"value": SID}, "TMP": None}


def run(argv, root):
    out = io.StringIO()
    code = CF.main(argv, root=root, out=out)
    return code, out.getvalue()


def contract():
    with open(os.path.join(REPO, *CF.CONTRACT.split("/")), encoding="utf-8") as f:
        return json.load(f)


def read(d, rel):
    with open(os.path.join(d, *rel.split("/")), encoding="utf-8", newline="") as f:
        return f.read()


def write(d, rel, text):
    p = os.path.join(d, *rel.split("/"))
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8", newline="") as f:
        f.write(text)


def edit(d, rel, old, new):
    t = read(d, rel)
    if old not in t:
        raise AssertionError("{!r} not in {}".format(old, rel))
    write(d, rel, t.replace(old, new, 1))


def copy_parts(tmp):
    """A copy of what the tool reads: every file a src names, the envelope and lock-record
    sources, plugin.json, the contracts and tools/lib (callrec)."""
    d = os.path.join(tmp, "repo")
    # the src paths as the tool reads them: the brand tokens filled (`plugin/scripts/{{brand}}-claude`)
    doc = json.loads(CF.contract_cite.expand_brand(REPO, read(REPO, CF.CONTRACT)))
    rels = {CF.CONTRACT, CF.CLI, "brand.json", "plugin/.claude-plugin/plugin.json", "plugin/helper/lib/log.pm",
            "plugin/helper/lib/watch/ctx.pm", "plugin/hooks/lib/log.ts", "plugin/helper/lib/watch/export_schema.pm",
            "plugin/helper/lib/lock.pm", "tools/contract-files"}

    def srcs(x):
        if isinstance(x, dict):
            # a src, and a `cites` entry's at (the prose citations' anchors, CITE)
            for k in ("src", "at"):
                if isinstance(x.get(k), str) and ":" in x[k]:
                    rels.add(x[k].rsplit(":", 1)[0])
            for v in x.values():
                srcs(v)
        elif isinstance(x, list):
            for v in x:
                srcs(v)
    srcs(doc)
    # the whole helper: a remover's removal is held to the code its cmd file runs (code_reach)
    shutil.copytree(os.path.join(REPO, "plugin", "helper"), os.path.join(d, "plugin", "helper"),
                    ignore=shutil.ignore_patterns("__pycache__"))
    for rel in sorted(rels):
        dst = os.path.join(d, *rel.split("/"))
        if os.path.exists(dst):
            continue
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy2(os.path.join(REPO, *rel.split("/")), dst)
    shutil.copytree(os.path.join(REPO, "tools", "lib"), os.path.join(d, "tools", "lib"),
                    ignore=shutil.ignore_patterns("__pycache__"))
    return d


def entry(path, kind="file", mode="0600", sha=None, ino=1):
    e = {"path": path, "kind": kind, "mode": mode, "mtime_rel": 0, "dev": 1, "ino": ino}
    if kind == "file":
        e.update(size=0, sha=sha or "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
    return e


class Records:
    """A records folder of hand-made call records (only the fields the tool reads)."""

    def __init__(self, root):
        self.root = root
        self.n = 0
        os.makedirs(os.path.join(root, "records", "case"), exist_ok=True)
        os.makedirs(os.path.join(root, "blobs"), exist_ok=True)

    def blob(self, data):
        import hashlib
        sha = hashlib.sha256(data).hexdigest()
        with open(os.path.join(self.root, "blobs", sha), "wb") as f:
            f.write(data)
        return sha

    def add(self, call, changed=(), removed=(), pre=(), env=None, case="T-01"):
        self.n += 1
        rec = {"format": "store-call-record/1", "id": "{}#1/{}/1".format(case, self.n), "case": case, "call": list(call),
               "env": env or {}, "cwd": "$TMP", "vars": VARS, "pre": list(pre),
               "post": {"changed": list(changed), "removed": list(removed)}}
        with open(os.path.join(self.root, "records", "case", "{:03d}-1.json".format(self.n)), "w", encoding="utf-8") as f:
            f.write(json.dumps(rec, sort_keys=True) + "\n")


def row(**over):
    r = {"v": 1, "ts": "2026-10-21T14:05:12.000+03:00", "ev": "dispatch", "sid": SID, "actor": "main", "writer": "helper",
         "pid": 4242, "plugin_version": "0.1.0", "cc_version": "2.1.306", "turn_seq": None}
    r.update(over)
    return json.dumps(r)


DISPATCH = ["dispatch", "--sid", "$SID", "--nonce", "1a2b3c4d"]


def good_dispatch(recs, call=DISPATCH):
    """What a first dispatch writes: the folders down from $HOME/.local (the 0.1.2 state root), the classic stream with
    one row, the once marker and the dispatch record."""
    cl = recs.blob((row() + "\n").encode())
    recs.add(call, changed=[entry("$HOME/.local", "dir", "0700"), entry("$HOME/.local/state", "dir", "0700"),
                            entry("$HOME/.local/state/" + BRAND, "dir", "0700"), entry("$ROOT", "dir", "0700"),
                            entry("$WATCH", "dir", "0700"), entry("$WATCH/$SID", "dir", "0700"),
                            entry("$WATCH/$SID.classic.jsonl", sha=cl), entry("$WATCH/$SID/once", "dir", "0700"),
                            entry("$WATCH/$SID/once/test_mode"), entry("$WATCH/$SID/dispatch", "dir", "0700"),
                            entry("$WATCH/$SID/dispatch/1a2b3c4d.json")])


class Branch(unittest.TestCase):
    def test_check_passes(self):
        code, out = run(["--check"], REPO)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^CONTRACT-FILES: PASS \(\d+ entries: \d+ helper, 2 git, \d+ fixture, \d+ mod, 3 launcher; "
                              r"\d+ locks; \d+ read without their lock; records: ")

    def test_cli_exit_codes(self):
        r = subprocess.run([sys.executable, "-B", TOOL, "--bogus"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)
        r = subprocess.run([sys.executable, "-B", TOOL, "--check", "--records"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)

    def test_write_is_a_no_op(self):
        tmp = tempfile.mkdtemp(prefix="contract-files-")
        self.addCleanup(shutil.rmtree, tmp)
        d = copy_parts(tmp)
        before = read(d, CF.CONTRACT)
        code, out = run(["--write"], d)
        self.assertEqual(code, 0, out)
        self.assertIn("UNCHANGED", out)
        self.assertEqual(read(d, CF.CONTRACT), before)
        code, out = run(["--check"], d)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^WARN no records under tmp/golden and no --records: the written-path check "
                              r"\(acceptance 1\) did not run$")

    def test_acceptance_2_every_entry_has_a_src(self):
        doc = contract()
        for e in doc["entries"]:
            self.assertRegex(e["src"], r"\A[^:]+:\d+\Z", e["id"])
            self.assertTrue(e["anchor"], e["id"])

    def test_acceptance_3_summary_lists_every_unlocked_read(self):
        doc = contract()
        want = [e["id"] for e in doc["entries"] if e["read_unlocked"]]
        self.assertEqual([x["id"] for x in doc["summary"]["read_unlocked"]], want)
        self.assertGreater(len(want), 10)
        for i in ("watch.classic", "watch.evidence_index", "root.sessions.pin_lock", "watch.sid.cache.state",
                  "watch.orphans.fullscan", "disp.evidence.manifest"):
            self.assertIn(i, want)
        for x in doc["summary"]["read_unlocked"]:
            self.assertTrue(x["readers"], x["id"])

    def test_locked_entries_read_only_under_their_lock(self):
        """The summary can only be as right as the read_unlocked flags. These are the entries with
        a lock that a pass over every read_file and open site of their paths found read only under
        it (lock files read by lock.pm itself, reconcile.json read inside reconcile.lock, the
        sweeper's offsets under its own flock, the test trace that no helper code reads); a new
        one needs that pass again before it joins the list."""
        doc = contract()
        got = [e["id"] for e in doc["entries"] if e["lock"] is not None and not e["read_unlocked"]]
        # 0.1.26: auto.lock is opened for its flock alone (autorec.pm locked, prune.pm _hold; by lock.pm
        # on a file system without flock), and auto.json.bad, which run() renames auto.json to, is read by no code
        self.assertEqual(got, ["watch.sid.auto_bad", "watch.sid.auto_lock",
                               "watch.sid.seq_lock", "watch.sid.reconcile_lock", "watch.sid.restart_lock", "watch.sid.reconcile",
                               "watch.sid.bg.slot_lock",
                               "watch.sid.offsets", "watch.orphans.lock", "watch.heal.count_lock", "trace",
                               # 0.1.11: the superseded mark is read only by watch/supersede.pm _mark,
                               # which run() calls under .supersede.lock's flock
                               "watch.supersede_lock", "watch.sid.superseded"])
        pin = next(e for e in doc["entries"] if e["id"] == "root.sessions.pin")
        srcs = [r["src"] for r in pin["unlocked_readers"]]
        for s in ("plugin/helper/lib/bucket.pm:", "plugin/helper/lib/skills/begin.pm:", "plugin/helper/lib/skills/heal.pm:",
                  "plugin/helper/lib/skills/locate.pm:"):
            self.assertTrue(any(x.startswith(s) for x in srcs), s)

    def test_lock_record_and_envelope(self):
        doc = contract()
        # jsonc::encode_bytes writes the owner record hash with its keys sorted
        self.assertEqual([k["key"] for k in doc["lock_record"]["keys"]], ["actor", "host", "pid", "pid_lstart", "sid", "ts"])
        rx = doc["lock_record"]["pid_lstart"]["re"]
        for ok in ("Tue Oct 21 14:05:12 2026", "Sat Nov 1 09:03:07 2026"):
            self.assertRegex(ok, r"\A(?:" + rx + r")\Z")
        self.assertNotRegex("Sat Nov  1 09:03:07 2026", r"\A(?:" + rx + r")\Z")
        # the Linux /proc branch's localized text is a deviation, not the form
        self.assertNotRegex("Di. Okt. 21 16:05:12 2025", r"\A(?:" + rx + r")\Z")
        devs = {x["id"]: x for x in doc["lock_record"]["pid_lstart"]["deviations"]}
        self.assertIn("locale", devs["strftime-locale"]["what"])
        # the /proc pattern reads field 22 since bfaccb3: no field-23 deviation is left
        self.assertNotIn("proc-field-23", devs)
        for dv in devs.values():
            self.assertIn("do not copy", dv["port"])
        rp = next(r for r in doc["reads"] if r["id"] == "read.proc")
        self.assertIn("field 22", rp["form"])
        also = {a["src"]: a["anchor"] for a in rp["also"]}
        self.assertIn("{17}", also["plugin/helper/lib/identity.pm:38"])
        for k in ("corrupt", "own", "20 ms"):
            self.assertIn(k, doc["lock_record"]["about"])

    def test_mod_files_and_co_writers(self):
        doc = contract()
        ent = {e["id"]: e for e in doc["entries"]}
        for i, p in (("watch.sid.mod_alive", "<sid>/mod-alive.json"), ("watch.sid.events", "<sid>/events/<n>-<hex>.json"),
                     ("watch.sid.halt", "<sid>/halt.json")):
            self.assertEqual((ent[i]["process"], ent[i]["path"]), ("mod", p))
            self.assertTrue(ent[i]["readers"], i)
        self.assertIn("lastVersion", ent["watch.version"]["form"])
        self.assertEqual([x["id"] for x in doc["summary"]["co_written"]],
                         ["watch.sid.dispatch", "watch.orphans.mark", "watch.version", "watch.sid.resume_armed"])
        # report and watch: recorded since the d7 pair; handoff, ledger and rulings (0.1.20) and
        # auto (0.1.26) after the d8 pair
        self.assertEqual(doc["coverage"]["source_only"], ["auto", "handoff", "ledger", "rulings"])
        for i in ("watch.classic", "watch.mod", "watch.alerts", "watch.sid", "watch.sid.dispatch", "watch.sid.mod_alive"):
            self.assertIn("watch", ent[i]["removers"], i)
        self.assertNotIn("removers", ent["watch.sid.pending.post_json"])   # prune never removes a stash
        self.assertGreaterEqual(len(doc["reads"]), 10)
        self.assertEqual([k["key"] for k in doc["row_envelope"]["keys"]],
                         ["v", "ts", "ev", "sid", "actor", "writer", "pid", "plugin_version", "cc_version", "turn_seq"])

    def test_once_missing_entries(self):
        """Entries once missing: the report destination, the
        source-only writers, the watcher marker, the attribute pass, the full key lists, the
        lock staleness branches and the git index's real writer line."""
        doc = contract()
        ent = {e["id"]: e for e in doc["entries"]}
        self.assertIn("report_out", doc["roots"])
        self.assertEqual({ent[i]["root"] for i in ("report_out.zip", "report_out.file", "report_out.tmp")}, {"report_out"})
        for s in ("watch", "report", "prev-copy"):
            self.assertIn(s, ent["watch.classic"]["writers"], s)
        self.assertIn("prev-copy", ent["watch.sid.once"]["writers"])
        self.assertIn("save-copy", ent["watch.tmp"]["writers"])
        self.assertEqual(ent["watch.sid.config_note_watcher"]["path"], "<sid>/config-note-watcher")
        for s in ("reconcile", "hook SessionEnd", "hook SessionStart"):
            self.assertIn(s, ent["root.compact.subagents"]["writers"], s)
            self.assertIn(s, ent["root.compact.subagents"]["removers"], s)
        for i in ("watch.sid.dispatch", "watch.sid.reconcile", "watch.orphans.fullscan", "watch.heal.count",
                  "root.sessions.pin", "root.stage.settings"):
            self.assertNotIn("...", ent[i]["form"], i)
            self.assertTrue(ent[i]["keys"]["list"], i)
        self.assertTrue(ent["repo.git_index"]["src"].startswith("plugin/helper/lib/skills/gitfacts.pm:"))
        for k in ("null or empty", "cannot be read now", "STORE_TEST_CLAUDE_PID"):
            self.assertIn(k, doc["lock_record"]["about"])
        self.assertIn("delivered/<alert_id>", doc["coverage"]["dormant"])
        # 0.1.20: the A-30/A-31 notices are delivered in status-only mode too (production markers), and the next
        # prompt rewrites an `away` marker `again` (rulingshealth::again)
        self.assertNotIn("test_only", ent["watch.sid.delivered"])
        self.assertEqual((ent["watch.sid.delivered"]["writers"], ent["watch.sid.delivered"]["removers"]),
                         (["hook Stop", "hook UserPromptSubmit"], ["watch"]))
        self.assertEqual([(x["writer"], x["write"]) for x in ent["watch.sid.delivered"]["writes_by"]],
                         [("hook UserPromptSubmit", "atomic")])
        self.assertIn("publish", ent["watch.sid.once"]["writers"])
        self.assertTrue(ent["watch.sid.reconcile"]["keys"]["open"])
        self.assertEqual(next(k for k in ent["root.sessions.pin"]["keys"]["list"] if k["key"] == "worktree")["types"],
                         ["string", "null"])
        for i in ("repo.git_index", "repo.git_wt_index"):
            self.assertIn("umask 077", ent[i]["note"], i)
        self.assertIn("umask 077", doc["about"])
        self.assertIn("launcher shell's own pid", ent["watch.classic"]["note"])
        self.assertEqual(ent["watch.sid.dispatch"]["keys"]["mod"]["src"], "plugin/hooks/lib/compact.ts:174")
        rids = [r["id"] for r in doc["reads"]]
        for i in ("read.queue_add_file", "read.wait_files", "read.report_zip", "read.watch_input", "read.downloads", "read.urandom",
                  "read.statusline_settings", "read.test_stage", "read.claude_bin"):
            self.assertIn(i, rids)
        # 0.1.13's Windows pid map and its two test seams are read.proc's
        rp = next(r for r in doc["reads"] if r["id"] == "read.proc")
        self.assertEqual({a["src"] for a in rp["also"]} >= {"plugin/helper/lib/identity.pm:143", "plugin/helper/lib/identity.pm:132",
                                                             "plugin/helper/lib/identity.pm:165"}, True)

    def test_folder_writers_hold_everything_below(self):
        doc = contract()
        need = CF.folder_writers(doc["entries"])
        ent = {e["id"]: e for e in doc["entries"]}
        self.assertTrue(need["watch.sid"] <= set(ent["watch.sid"]["writers"]))
        # the handoff root holds the default log folder; ancestor holds every root's writers
        self.assertTrue(set(ent["watch"]["writers"]) <= need["root"])
        self.assertIn("restore-evidence", need["ancestor"])
        self.assertNotIn("restore-evidence", need["root"])
        for i in ("pin", "publish", "evidence", "reconcile"):
            self.assertIn(i, ent["root"]["writers"], i)
        # a writer whose own write makes no folder adds nothing above it: stamp appends to its
        # stage's stamps.log only (skills::util::append_line), prune rewrites a MANIFEST by
        # write_replace (writes_by), and evidence, publish and stamp write in an existing stage
        self.assertNotIn("stamp", ent["root"]["writers"])
        for i in ("root", "root.bucket", "root.bucket.ticket", "root.evidence.dir", "disp", "disp.day", "ancestor"):
            self.assertNotIn("prune", need[i], i)
            self.assertNotIn("prune", ent[i]["writers"], i)
        for i in ("root.stage", "root.staging.dir"):
            self.assertEqual(ent[i]["writers"], ["begin"], i)
        # the test trace lies in the case's temp folder: no ancestor writer comes from it alone
        for i in ("queue", "verify", "inventory", "lane"):
            self.assertNotIn(i, ent["ancestor"]["writers"], i)
        for i in ("heal-check", "publish", "smoke", "sweep", "hook SubagentStop"):
            self.assertIn(i, ent["watch"]["writers"], i)


class Patterns(unittest.TestCase):
    def test_double_star_is_zero_or_more_parts(self):
        p = CF.Pattern("a/**/<name>", {"name": "[^/]+"})
        self.assertTrue(p.match(["a", "x"]))
        self.assertTrue(p.match(["a", "b", "c", "x"]))
        self.assertFalse(p.match(["a"]))
        self.assertFalse(p.match(["b", "x"]))

    def test_root_pattern(self):
        p = CF.Pattern(".", {})
        self.assertTrue(p.match([]))
        self.assertFalse(p.match(["x"]))

    def test_unknown_token(self):
        with self.assertRaises(CF.Fail):
            CF.Pattern("<nope>.json", {})

    def test_the_most_specific_entry_wins(self):
        doc = contract()
        c = CF.Checker(REPO, io.StringIO())
        rc = CF.RecordCheck(c, doc, CF.check_shape(c, doc, CF.cli_writers(REPO)))
        rec = {"call": DISPATCH, "env": {}, "pre": [], "post": {}, "vars": VARS}
        roots = CF.record_roots(rec, CF.Blobs("/nonexistent"))
        tv = CF.token_values(rec)
        self.assertEqual(rc.match(roots, "$WATCH/$SID.alerts.jsonl", "file", tv)[0]["id"], "watch.alerts")
        self.assertEqual(rc.match(roots, "$WATCH/$SID.jsonl", "file", tv)[0]["id"], "watch.mod")
        self.assertEqual(rc.match(roots, "$WATCH/fingerprints", "dir", tv)[0]["id"], "watch.fingerprints.dir")
        self.assertEqual(rc.match(roots, "$ROOT/.sessions/$SID.lineage.json", "file", tv)[0]["id"], "root.sessions.lineage")
        # the state root (0.1.2) is reached through $HOME: its folders are ancestors in their expanded form; the
        # legacy root ~/.claude/handoffs is a root of its own, so $HOME/.claude is one as written
        self.assertEqual(rc.match(roots, "$TMP/home/.local/state", "dir", tv)[0]["id"], "ancestor")
        self.assertEqual(rc.match(roots, "$HOME/.claude", "dir", tv)[0]["id"], "ancestor")

    def test_settings_values(self):
        recs_dir = tempfile.mkdtemp(prefix="contract-files-")
        self.addCleanup(shutil.rmtree, recs_dir)
        r = Records(recs_dir)
        sha = r.blob(b'{"pluginConfigs":{"x@inline":{"options":{"handoff_root":"~/from-file/","log_dir":"$TMP/w1"}}}}\n')
        rec = {"call": ["status", "--sid", "$SID", "--root", "$TMP/flag-root"],
               "env": {"CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT": "$TMP/env-root", "CLAUDE_PLUGIN_OPTION_DISPOSABLE_ROOT": ""},
               "pre": [entry("$HOME/.claude/settings.json", sha=sha)], "post": {}, "vars": VARS}
        roots = CF.record_roots(rec, CF.Blobs(recs_dir))
        self.assertEqual(roots["handoff_root"], ["$TMP/flag-root", "$TMP/env-root", "$HOME/from-file", "$ROOT"])
        self.assertEqual(roots["watch"][0], "$TMP/w1")
        self.assertIn("$HOME/from-file/.watch", roots["watch"])
        self.assertIn("$ROOT/.watch", roots["watch"])
        self.assertIn("$HOME/.claude/handoffs/.watch", roots["watch"])   # the legacy root (pre-0.1.2 default)
        self.assertEqual(roots["disposable_root"], ["$DISP"])
        self.assertIn("$HOME/.claude", roots["ancestor"])
        self.assertIn("$TMP/home/.local/state", roots["ancestor"])
        # a malformed settings file (pluginConfigs a list, AT-ON-01's step 9) names no value
        bad = r.blob(b'{"pluginConfigs":[{"options":{"handoff_root":"$TMP/list-root"}}]}\n')
        rec2 = dict(rec, call=["status"], env={}, pre=[entry("$HOME/.claude/settings.json", sha=bad)])
        self.assertEqual(CF.record_roots(rec2, CF.Blobs(recs_dir))["handoff_root"], ["$ROOT"])


class RecordChecks(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="contract-files-")
        self.addCleanup(shutil.rmtree, self.tmp)
        self.recs = Records(os.path.join(self.tmp, "golden"))

    def check(self):
        return run(["--check", "--records", self.recs.root], REPO)

    def test_matched_writes_pass(self):
        good_dispatch(self.recs)
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^RECORDS \S+: 1 records, 11 written paths, 1 appended rows, 0 JSON objects; 0 problems;")

    def test_unmatched_path(self):
        good_dispatch(self.recs)
        self.recs.add(DISPATCH, changed=[entry("$WATCH/$SID/planted.bin")])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^UNMATCHED file \$WATCH/\$SID/planted\.bin: wrote by dispatch \(T-01#1/2/1\)$")

    def test_kind_mode_writer(self):
        self.recs.add(DISPATCH, changed=[entry("$WATCH/$SID/dispatch/1a2b3c4d.json", "dir", "0700")])
        self.recs.add(DISPATCH, changed=[entry("$WATCH/$SID/dispatch/2b3c4d5e.json", mode="0644")])
        self.recs.add(["status", "--sid", "$SID"], changed=[entry("$WATCH/$SID/dispatch/3c4d5e6f.json")])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^KIND watch\.sid\.dispatch: dispatch wrote \$WATCH/\$SID/dispatch/1a2b3c4d\.json \(dir\)")
        self.assertRegex(out, r"(?m)^MODE watch\.sid\.dispatch: dispatch wrote \S+ with mode 0644 \(T-01#1/2/1\), the entry says 0600$")
        self.assertRegex(out, r"(?m)^WRITER watch\.sid\.dispatch: status wrote \S+3c4d5e6f\.json \(T-01#1/3/1\), not in its writers$")

    def test_mode_of_a_kept_file_is_not_compared(self):
        """An append to a file that was there before keeps its mode (same inode)."""
        cl = self.recs.blob((row() + "\n").encode())
        self.recs.add(DISPATCH, pre=[entry("$WATCH/$SID.classic.jsonl", mode="0644", ino=7)],
                      changed=[entry("$WATCH/$SID.classic.jsonl", mode="0644", sha=cl, ino=7)])
        code, out = self.check()
        self.assertEqual(code, 0, out)

    def test_mode_without_inodes(self):
        """A recorder that kept no inode (an older recording): a file that kept its kind and mode may
        be the same file, so its mode is not compared (AT-ST-09 d's 0644 fixture the call appended
        to); a new file, or one whose mode changed, is compared."""
        def bare(e):
            return {k: v for k, v in e.items() if k not in ("dev", "ino")}
        cl = self.recs.blob((row() + "\n").encode())
        p = "$WATCH/$SID.classic.jsonl"
        self.recs.add(DISPATCH, pre=[bare(entry(p, mode="0644"))], changed=[bare(entry(p, mode="0644", sha=cl))])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.recs.add(DISPATCH, pre=[bare(entry(p, mode="0600"))], changed=[bare(entry(p, mode="0644", sha=cl))])
        self.recs.add(DISPATCH, changed=[bare(entry("$WATCH/$SID/dispatch/1a2b3c4d.json", mode="0644"))])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^MODE watch\.classic: dispatch wrote \S+ with mode 0644 \(T-01#1/2/1\), the entry says 0600$")
        self.assertRegex(out, r"(?m)^MODE watch\.sid\.dispatch: dispatch wrote \S+ with mode 0644 \(T-01#1/3/1\), the entry says 0600$")

    def test_remover(self):
        self.recs.add(["hook", "Stop"], removed=["$WATCH/.orphans/$SID"], pre=[entry("$WATCH/.orphans/$SID")])
        self.recs.add(DISPATCH, removed=["$WATCH/.orphans/$SID"], pre=[entry("$WATCH/.orphans/$SID")])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^REMOVER watch\.orphans\.mark: dispatch removed \$WATCH/\.orphans/\$SID \(T-01#1/2/1\)")
        self.assertNotIn("hook Stop removed", out)

    def test_rows_carry_the_envelope(self):
        old = row() + "\n"
        pre = self.recs.blob(old.encode())
        bad = old + json.dumps({"v": 1, "ev": "x"}) + "\n" + row(pid="4242") + "\n"
        post = self.recs.blob(bad.encode())
        self.recs.add(DISPATCH, pre=[entry("$WATCH/$SID.classic.jsonl", sha=pre, ino=7)],
                      changed=[entry("$WATCH/$SID.classic.jsonl", sha=post, ino=7)])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^ROW watch\.classic: dispatch appended a row without ts to ")
        self.assertRegex(out, r'(?m)^ROW watch\.classic: dispatch appended a row whose pid is "4242" to .*the envelope says int\|null$')
        self.assertRegex(out, r"(?m)^RECORDS \S+: 1 records, 1 written paths, 2 appended rows,")

    def test_mod_rows_are_kept_as_given(self):
        """`log` keeps the caller's rows: the mod stream is not held to the envelope."""
        post = self.recs.blob(b'{"x": 1}\n')
        self.recs.add(["log", "--sid", "$SID", "--json", "{}"], changed=[entry("$WATCH/$SID.jsonl", sha=post)])
        code, out = self.check()
        self.assertEqual(code, 0, out)

    def test_roots_from_the_settings_file_flags_and_env(self):
        sha = self.recs.blob(b'{"pluginConfigs":{"x@inline":{"options":{"handoff_root":"$HOME/from-settings"}}}}\n')
        self.recs.add(DISPATCH, pre=[entry("$HOME/.claude/settings.json", sha=sha)],
                      changed=[entry("$HOME/from-settings", "dir", "0700"), entry("$HOME/from-settings/.watch", "dir", "0700"),
                               entry("$HOME/from-settings/.watch/$SID/dispatch/1a2b3c4d.json")])
        self.recs.add(DISPATCH + ["--root", "$TMP/flag-root"], changed=[entry("$TMP/flag-root/.watch/$SID/dispatch/1a2b3c4d.json")])
        self.recs.add(DISPATCH, env={"CLAUDE_PLUGIN_OPTION_LOG_DIR": "$TMP/w1"},
                      changed=[entry("$TMP/w1/$SID/dispatch/1a2b3c4d.json")])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        # the same writes with no source for those roots
        self.recs = Records(os.path.join(self.tmp, "golden2"))
        self.recs.add(DISPATCH, changed=[entry("$HOME/from-settings/.watch/$SID/dispatch/1a2b3c4d.json")])
        self.recs.add(DISPATCH, changed=[entry("$TMP/w1/$SID/dispatch/1a2b3c4d.json")])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^UNMATCHED file \$HOME/from-settings/\.watch/\$SID/dispatch/1a2b3c4d\.json: ")
        self.assertRegex(out, r"(?m)^UNMATCHED file \$TMP/w1/\$SID/dispatch/1a2b3c4d\.json: ")

    def test_repo_and_fixture_roots(self):
        self.recs.add(["pin", "--sid", "$SID"], pre=[entry("$TMP/repo/.git", "dir", "0755")], case="AT-Q-01..07",
                      changed=[entry("$TMP/repo/.git/index", mode="0644"), entry("$TMP/bin/ok.calls", mode="0644")])
        code, out = self.check()
        self.assertEqual(code, 1, out)     # pin is not a writer of the stub's call log
        self.assertNotIn("UNMATCHED", out)
        self.assertNotIn("MODE", out)      # another process's files: their mode is not the helper's
        self.assertRegex(out, r"(?m)^WRITER fixture\.stub_calls: pin wrote \$TMP/bin/ok\.calls ")

    # RF-4's double-encoded publish root, files.json's one deviation until 0.1.11 fixed it in Perl
    # (325caa5e; the d6 pair still shows it): the deviation tests plant it in a copy
    DEVIATION = {"id": "publish-watch-double-encoded", "what": "publish writes its rows under the handoff root's UTF-8 "
                 "bytes encoded a second time", "form": "utf8-as-latin1", "case": "AT-P5-05 skills (SKL-06)",
                 "roots": ["watch"], "writers": ["publish"], "evidence": "planted by the test",
                 "port": "do not copy: the native helper writes the one log folder"}

    def deviation_copy(self):
        """A copy of what the tool reads whose files.json holds DEVIATION; check() then reads it."""
        d = copy_parts(self.tmp)
        doc = json.loads(read(d, CF.CONTRACT))
        doc["deviations"] = [dict(self.DEVIATION)]
        write(d, CF.CONTRACT, CF.write_form(doc))
        self.check = lambda: run(["--check", "--records", self.recs.root], d)
        return self.DEVIATION

    def test_no_deviation_left(self):
        """0.1.11 fixed RF-4 in Perl (325caa5e): files.json lists no deviation, so a record made
        on the merged Perl that shows the double-encoded root fails as UNMATCHED."""
        self.assertEqual(contract()["deviations"], [])

    def test_deviation(self):
        """A write in a deviation's form is printed, not failed; the deviation's own case without it fails."""
        dev = self.deviation_copy()
        sha = self.recs.blob('{"pluginConfigs":{"x@inline":{"options":{"handoff_root":"$TMP/räume/h"}}}}\n'.encode())
        self.recs.add(["publish", "--stage", "$TMP/räume/h/r/t/.staging/11111111-1a2b3c4d"], case=dev["case"],
                      pre=[entry("$HOME/.claude/settings.json", sha=sha)],
                      changed=[entry("$TMP/rÃ¤ume", "dir", "0700"), entry("$TMP/rÃ¤ume/h/.watch/$SID.classic.jsonl")])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^DEVIATION {} \(golden\): 2 written paths match it only".format(re.escape(dev["id"])))
        self.recs = Records(os.path.join(self.tmp, "golden2"))
        self.recs.add(["publish"], case=dev["case"], changed=[entry("$WATCH/$SID.classic.jsonl")])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^DEVIATION UNSEEN {}: ".format(re.escape(dev["id"])))

    def test_deviation_only_in_its_case(self):
        """The same double-encoded write in another case is UNMATCHED, not a known deviation."""
        self.deviation_copy()
        sha = self.recs.blob('{"pluginConfigs":{"x@inline":{"options":{"handoff_root":"$TMP/räume/h"}}}}\n'.encode())
        self.recs.add(["publish"], case="T-02", pre=[entry("$HOME/.claude/settings.json", sha=sha)],
                      changed=[entry("$TMP/rÃ¤ume/h/.watch/$SID.classic.jsonl")])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^UNMATCHED file \$TMP/rÃ¤ume/h/\.watch/\$SID\.classic\.jsonl: wrote by publish \(T-02#1/1/1\)$")
        self.assertNotRegex(out, r"(?m)^DEVIATION ")

    def repo(self, decl=None):
        pre = [entry("$TMP/repo/.git", "dir", "0755")]
        if decl is not None:
            pre.append(entry("$TMP/repo/.claude/handoffs.json", sha=self.recs.blob(decl.encode())))
        return pre

    def test_repo_root_from_the_declaration(self):
        stem = "2026-10-21_14-05-12_11111111_fix-auth"
        self.recs.add(["publish", "--stage", "$ROOT/r/lab-7/.staging/11111111-1a2b3c4d"],
                      pre=self.repo('{"version": 1, "mode": "repo", "root": "docs/handoffs"}\n'),
                      changed=[entry("$TMP/repo/docs", "dir", "0700"), entry("$TMP/repo/docs/handoffs", "dir", "0700"),
                               entry("$TMP/repo/docs/handoffs/lab-7", "dir", "0700"),
                               entry("$TMP/repo/docs/handoffs/lab-7/{}.md".format(stem))])
        self.recs.add(["publish"], pre=self.repo('{"version": 1, "mode": "repo"}\n'),
                      changed=[entry("$TMP/repo/.claude/handoffs/lab-7/{}.md".format(stem)),
                               entry("$TMP/repo/.claude/handoffs/lab-7/.{}.md.tmp-123".format(stem))])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        # the default root when the declaration names another, and a publish temp name in a repository
        self.recs = Records(os.path.join(self.tmp, "golden2"))
        self.recs.add(["publish"], pre=self.repo('{"version": 1, "mode": "repo", "root": "docs/handoffs"}\n'),
                      changed=[entry("$TMP/repo/.claude/handoffs/lab-7/{}.md".format(stem)),
                               entry("$TMP/repo/docs/handoffs/lab-7/.{}.md.publish-123-1".format(stem))])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^UNMATCHED file \$TMP/repo/\.claude/handoffs/lab-7/\S+\.md: wrote by publish ")
        self.assertRegex(out, r"(?m)^UNMATCHED file \$TMP/repo/docs/handoffs/lab-7/\S+\.publish-123-1: wrote by publish ")

    def test_project_init_root_from_the_post_state(self):
        decl = self.recs.blob(b'{"version": 1, "mode": "repo", "root": "docs/h"}\n')
        self.recs.add(["project", "init"], pre=[entry("$TMP/repo/.git", "dir", "0755")],
                      changed=[entry("$TMP/repo/.claude", "dir", "0700"), entry("$TMP/repo/.claude/handoffs.json", sha=decl),
                               entry("$TMP/repo/docs", "dir", "0700"), entry("$TMP/repo/docs/h", "dir", "0700"),
                               entry("$TMP/repo/docs/h/README.md"), entry("$TMP/repo/docs/h/.gitignore")])
        code, out = self.check()
        self.assertEqual(code, 0, out)

    def test_fixture_entries_hold_in_their_cases_only(self):
        self.recs.add(["queue-add", "--sid", "$SID"], case="AT-Q-01..07", changed=[entry("$TMP/bin/ok.calls", mode="0644")])
        self.recs.add(["checkpoint", "--sid", "$SID"], env={"QUEUE_STUB_LOG": "$TMP/queue.log"},
                      changed=[entry("$TMP/queue.log", mode="0644")])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.recs = Records(os.path.join(self.tmp, "golden2"))
        self.recs.add(["queue-add", "--sid", "$SID"], changed=[entry("$TMP/bin/ok.calls", mode="0644")])
        self.recs.add(["checkpoint", "--sid", "$SID"], changed=[entry("$TMP/queue.log", mode="0644")])
        self.recs.add(["checkpoint", "--sid", "$SID"], env={"QUEUE_STUB_LOG": "$TMP/queue.log"},
                      changed=[entry("$TMP/other.log", mode="0644")])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        for p in (r"\$TMP/bin/ok\.calls", r"\$TMP/queue\.log", r"\$TMP/other\.log"):
            self.assertRegex(out, r"(?m)^UNMATCHED file {}: ".format(p))

    def test_watch_prune_removes_session_files_never_a_stash(self):
        prune = ["watch", "prune", "--days", "30"]
        files = ["$WATCH/$SID.classic.jsonl", "$WATCH/$SID/dispatch/1a2b3c4d.json", "$WATCH/$SID/mod-alive.json"]
        self.recs.add(prune, removed=files, pre=[entry(p) for p in files])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        stash = "$WATCH/$SID/pending/1a2b3c.post.md"
        self.recs.add(prune, removed=[stash], pre=[entry(stash)])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^REMOVER watch\.sid\.pending\.post_md: watch removed ")

    def test_warn_names_the_subcommands_no_record_calls(self):
        good_dispatch(self.recs)
        code, out = self.check()
        self.assertEqual(code, 0, out)
        m = re.search(r"(?m)^WARN RECORDS \S+: no record calls (.*): what files\.json says they write", out)
        self.assertTrue(m, out)
        # every cli.json subcommand the records do not call, named by an entry or not
        self.assertEqual(sorted(m.group(1).split(", ")), sorted(CF.cli_writers(REPO) - {"dispatch"}))

    def test_report_destinations(self):
        zipn = BRAND + "-report-2026-10-21_14-05-12-0123abcd.zip"
        self.recs.add(["report"], changed=[entry("$HOME/Downloads/" + zipn)])
        self.recs.add(["report", "--out", "$TMP/out"], changed=[entry("$TMP/out/" + zipn)])
        self.recs.add(["report", "--out=rel"], changed=[entry("$TMP/rel/" + zipn + ".tmp-77")])
        self.recs.add(["report"], changed=[entry("$WATCH/reports", "dir", "0700"), entry("$WATCH/reports/" + zipn)])
        self.recs.add(["watch", "report", "--out", "$TMP/r/week.md"], changed=[entry("$TMP/r/week.md")])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.recs = Records(os.path.join(self.tmp, "golden2"))
        self.recs.add(["report", "--out", "$TMP/out"], changed=[entry("$TMP/elsewhere/" + zipn)])
        self.recs.add(["report", "verify", "--zip", "$TMP/out/" + zipn], changed=[entry("$TMP/out/" + zipn)])
        self.recs.add(["report"], changed=[entry("$HOME/Downloads/week.md")])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^UNMATCHED file \$TMP/elsewhere/\S+\.zip: wrote by report ")
        self.assertRegex(out, r"(?m)^UNMATCHED file \$TMP/out/\S+\.zip: wrote by report \(T-01#1/2/1\)$")
        self.assertRegex(out, r"(?m)^WRITER report_out\.file: report wrote \$HOME/Downloads/week\.md ")

    def test_prev_copy_and_the_watcher_marker(self):
        cl = self.recs.blob((row(ev="test_mode") + "\n").encode())
        self.recs.add(["prev-copy", "--sid", "$SID", "--actor", "main"],
                      changed=[entry("$ROOT", "dir", "0700"), entry("$WATCH", "dir", "0700"), entry("$WATCH/$SID", "dir", "0700"),
                               entry("$WATCH/$SID.classic.jsonl", sha=cl), entry("$WATCH/$SID/once", "dir", "0700"),
                               entry("$WATCH/$SID/once/test_mode")])
        self.recs.add(["hook", "Stop"], changed=[entry("$WATCH/$SID/config-note-watcher")])
        # prev-copy runs git::where, whose util::trace('git') appends the test trace (seen in a
        # recording of T02-prev-copy)
        self.recs.add(["prev-copy", "--sid", "$SID"], env={"STORE_TEST_MODE": "1", "STORE_TEST_TRACE": "$TMP/trace-1.log"},
                      changed=[entry("$TMP/trace-1.log")])
        code, out = self.check()
        self.assertEqual(code, 0, out)

    def test_all_recordings(self):
        """--all-recordings checks every tmp/golden* folder tools/golden-record made that holds
        records/ (not a --keep-raw work folder or another tmp/ folder), and tmp/golden as plain
        --check reads it; a tmp/golden* folder made by hand is named in a NOTE, not checked.
        COVERAGE is judged over the marked recordings together."""
        d = copy_parts(self.tmp)
        code, out = run(["--check", "--all-recordings"], d)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^WARN no records under tmp/golden and no --records, and --all-recordings found no "
                              r"tmp/golden\* recording \(its \.golden-record-out mark and records/\): the written-path check")
        made = []
        for name, mark in (("golden-a", True), ("golden-b", True), ("golden-hand", False), ("other", True)):
            r = Records(os.path.join(d, "tmp", name))
            good_dispatch(r)
            if mark:
                write(r.root, CF.GOLDEN_MARK, "written by tools/golden-record\n")
            made.append(r.root)
        raw = os.path.join(d, "tmp", "golden-a.raw")
        write(raw, CF.GOLDEN_MARK, "written by tools/golden-record (its work folder)\n")
        os.makedirs(os.path.join(raw, "raw"))
        self.assertEqual(CF.golden_recordings(d), made[:2])
        self.assertEqual(CF.golden_recordings(d, marked=False), made[2:3])
        code, out = run(["--check", "--all-recordings", "--records", made[0]], d)
        self.assertEqual(code, 1, out)
        self.assertEqual(re.findall(r"(?m)^RECORDS (\S+): 1 records", out), ["tmp/golden-a", "tmp/golden-b"])
        self.assertEqual(re.findall(r"(?m)^COVERAGE ([^:]*):", out), ["golden-a, golden-b"])
        self.assertRegex(out, r"(?m)^NOTE tmp/golden-hand: holds records/ but no \.golden-record-out mark \(not made by "
                              r"tools/golden-record\), so --all-recordings skipped it; check it with --records$")
        self.assertNotRegex(out, r"(?m)^RECORDS tmp/golden-hand")
        self.assertNotIn("golden-a.raw", out)
        code, out = run(["--check", "--records", made[2]], d)
        self.assertEqual(code, 0, out)
        # an unmarked tmp/golden, which plain --check reads, is not dropped by --all-recordings
        bad = Records(os.path.join(d, "tmp", "golden"))
        bad.add(DISPATCH, changed=[entry("$WATCH/$SID/planted.bin")])
        for argv in (["--check"], ["--check", "--all-recordings"]):
            code, out = run(argv, d)
            self.assertEqual(code, 1, (argv, out))
            self.assertRegex(out, r"(?m)^UNMATCHED file \$WATCH/\$SID/planted\.bin: ", argv)

    def test_coverage_over_recordings_together(self):
        """An older full recording that lacks a newer case (here: no prev-copy call) passes COVERAGE
        beside a newer one that has it, once source_only drops what the newer one calls; checked
        alone, the older one fails it."""
        d = copy_parts(self.tmp)
        doc = json.loads(read(d, CF.CONTRACT))
        allw = sorted(CF.cli_writers(d))
        doc["coverage"]["source_only"] = [w for w in allw if w not in ("dispatch", "prev-copy")]
        write(d, CF.CONTRACT, CF.write_form(doc))
        old, new = Records(os.path.join(d, "tmp", "golden-old")), Records(os.path.join(d, "tmp", "golden-new"))
        good_dispatch(old)
        good_dispatch(new)
        cl = new.blob((row(ev="test_mode") + "\n").encode())
        new.add(["prev-copy", "--sid", "$SID", "--actor", "main"], changed=[entry("$WATCH/$SID.classic.jsonl", sha=cl, ino=1)],
                pre=[entry("$WATCH/$SID.classic.jsonl", ino=1)])
        for r in (old, new):
            write(r.root, CF.GOLDEN_MARK, "written by tools/golden-record\n")
        code, out = run(["--check", "--all-recordings"], d)
        self.assertEqual(code, 0, out)
        self.assertNotIn("COVERAGE", out)
        code, out = run(["--check", "--records", old.root], d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^COVERAGE golden-old: coverage\.source_only is \[.*\], the subcommands no record "
                              r"calls are \[.*'prev-copy'.*\]$")

    def test_x_port_runs_contract_files_over_every_recording(self):
        """tools/check X-port's command for contract-files checks a marked tmp/golden* recording (a
        planted unmatched path fails it), and its contract-cli command runs the vectors (ROOT 51;
        README OCG-14): dropping either argument from PORT_CHECK_ARGS fails here."""
        loader = importlib.machinery.SourceFileLoader("tools_check", os.path.join(REPO, "tools", "check"))
        chk = importlib.util.module_from_spec(importlib.util.spec_from_loader("tools_check", loader))
        loader.exec_module(chk)
        argv = chk.port_check_argv("contract-files")
        self.assertEqual(argv[:2], [os.path.join(REPO, "tools", "contract-files"), "--check"])
        self.assertIn("--vectors", chk.port_check_argv("contract-cli"))
        d = copy_parts(self.tmp)
        r = Records(os.path.join(d, "tmp", "golden-x"))
        r.add(DISPATCH, changed=[entry("$WATCH/$SID/planted.bin")])
        write(r.root, CF.GOLDEN_MARK, "written by tools/golden-record\n")
        code, out = run(argv[1:], d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^UNMATCHED file \$WATCH/\$SID/planted\.bin: wrote by dispatch ")

    def test_json_object_keys(self):
        good = {"v": 1, "nonce": "1a2b3c4d", "session_id": SID, "actor": "main", "agent_id": None, "trigger": "auto",
                "channel": "classic", "resume_pref": "none", "midturn": False, "idle": None, "idle_gap_s": None, "tags": [],
                "instructions_sha8": None, "instructions_bytes": None, "cc_version": None, "cc_version_src": None,
                "load_id": None, "pid": 4242, "pid_lstart": "Tue Oct 21 14:05:12 2026", "ts": "2026-10-21T14:05:12+03:00"}
        p = "$WATCH/$SID/dispatch/1a2b3c4d.json"
        self.recs.add(DISPATCH, changed=[entry(p, sha=self.recs.blob(json.dumps(good).encode()))])
        self.recs.add(DISPATCH, changed=[entry(p, sha=self.recs.blob(json.dumps(dict(good, handoff_ht="0a0b0c0d")).encode()))])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^RECORDS \S+: 2 records, 2 written paths, 0 appended rows, 2 JSON objects; 0 problems;")
        bad = dict(good, planted=1, midturn="no")
        del bad["ts"]
        self.recs.add(DISPATCH, changed=[entry(p, sha=self.recs.blob(json.dumps(bad).encode()))])
        self.recs.add(DISPATCH, changed=[entry(p, sha=self.recs.blob(b"[1]\n"))])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^KEYS watch\.sid\.dispatch: dispatch wrote \S+ without ts \(T-01#1/3/1\)$")
        self.assertRegex(out, r'(?m)^KEYS watch\.sid\.dispatch: dispatch wrote \S+ whose midturn is "no" .*files\.json says bool$')
        self.assertRegex(out, r"(?m)^KEYS watch\.sid\.dispatch: dispatch wrote \S+ with key planted, which files\.json does not list ")
        self.assertRegex(out, r"(?m)^KEYS watch\.sid\.dispatch: dispatch wrote \S+, not a JSON object \(T-01#1/4/1\)$")

    def test_row_layouts_and_repeats(self):
        """Rows are read as key/value pairs: a key twice passes only where row_envelope.repeats
        lists the event and the key; a row is in the envelope layout or all sorted."""
        env = row(ev="copy", writer="classic")
        listed = env[:-1] + ', "nonce": "n1", "writer": "postcompact-fallback"}'
        unlisted = env[:-1] + ', "writer": "x"}'
        unlisted = unlisted.replace('"ev": "copy"', '"ev": "verdict"')
        watch_row = json.dumps(dict(json.loads(row(ev="sweep")), file="f"), sort_keys=True)
        neither = json.dumps({"ts": "2026-10-21T14:05:12.000+03:00", "v": 1, "ev": "x", "sid": SID, "actor": "main",
                              "writer": "helper", "pid": 1, "plugin_version": "0.1.0", "cc_version": None, "turn_seq": None})
        post = self.recs.blob((listed + "\n" + watch_row + "\n").encode())
        self.recs.add(["hook", "PostCompact"], changed=[entry("$WATCH/$SID.classic.jsonl", sha=post)])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^NOTE ROW \S+: row_envelope\.repeats no record shows: compaction actor, ")
        self.assertNotIn("copy writer", out.split("NOTE ROW", 1)[1].split("\n", 1)[0])
        post = self.recs.blob((unlisted + "\n" + neither + "\n").encode())
        self.recs.add(["hook", "PostCompact"], changed=[entry("$WATCH/$SID.classic.jsonl", sha=post)])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^ROW watch\.classic: hook PostCompact appended a verdict row holding writer 2 times to "
                              r"\S+, which row_envelope\.repeats does not list \(T-01#1/2/1\)$")
        self.assertRegex(out, r"(?m)^ROW watch\.classic: hook PostCompact appended a row \(x\) to \S+ whose keys \['ts', 'v', "
                              r".* are in neither layout ")

    def test_seam_writer(self):
        """SessionEnd writes a by-pid live record only through STORE_TEST_FINISH_GOLIVE in test
        mode (a copy of the case's file, not held to the form)."""
        p = "$ROOT/.sessions/by-pid/1-2.live-f5f5f5f5.json"
        case_file = self.recs.blob(b'{"cwd":"$TMP","host":"h","pid":1,"pid_lstart":"$LSTART1","session_id":"x","source":"startup","ts":"t"}\n')
        self.recs.add(["hook", "SessionEnd"], changed=[entry(p, sha=case_file)],
                      env={"STORE_TEST_MODE": "1", "STORE_TEST_FINISH_GOLIVE": "x=$TMP/a=" + p})
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.recs.add(["hook", "SessionEnd"], changed=[entry(p, sha=case_file)], env={"STORE_TEST_MODE": "1"})
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^WRITER root\.sessions\.live: hook SessionEnd wrote \S+ \(T-01#1/2/1\), not in its writers$")

    def test_a_moved_or_copied_file_is_its_sources(self):
        """A file the call moved or copied from another pre-state path (a load prune's rename
        back, migrate's copies) has that file's bytes and mode: not held to the entry's form; a
        file with another mode, or an empty one, is."""
        body = json.dumps({"planted": 1}).encode()
        sha = self.recs.blob(body)
        src = dict(entry("$WATCH/$SID/dispatch/0a0b0c0d.json", sha=sha, mode="0644", ino=7), size=len(body))
        dst = dict(entry("$WATCH/$SID/dispatch/1a2b3c4d.json", sha=sha, mode="0644", ino=7), size=len(body))
        self.recs.add(DISPATCH, changed=[dst], pre=[src])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.recs.add(DISPATCH, changed=[dict(dst, mode="0600")], pre=[src])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^KEYS watch\.sid\.dispatch: dispatch wrote \S+ with key planted, ")

    def test_key_order_and_pid_lstart(self):
        """A `listed` object keeps keys.list's order, a `sorted` one sorted keys; a pid_lstart
        value is in the lock record's form (placeholders pass)."""
        good = {"pid": 4242, "pid_lstart": "Tue Oct 21 14:05:12 2026", "source": "startup", "ts": "2026-10-21T14:05:12+03:00"}
        p = "$WATCH/$SID/classic-alive.json"
        self.recs.add(["hook", "SessionStart"], changed=[entry(p, sha=self.recs.blob(json.dumps(good).encode()))])
        self.recs.add(["hook", "SessionStart"], changed=[entry(p, sha=self.recs.blob(json.dumps(dict(good, pid_lstart="$LSTART1")).encode()))])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        swapped = {"pid_lstart": "1761051912", "pid": 4242, "source": "startup", "ts": "2026-10-21T14:05:12+03:00"}
        self.recs.add(["hook", "SessionStart"], changed=[entry(p, sha=self.recs.blob(json.dumps(swapped).encode()))])
        self.recs.add(["hook", "SessionStart"], changed=[entry("$WATCH/$SID/scratchpad.json",
                                                               sha=self.recs.blob(b'{"source":"startup","scratchpad_dir":"/x","ts":"t"}\n'))])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^ORDER watch\.sid\.alive: hook SessionStart wrote \S+ with keys in the order \['pid_lstart', 'pid', ")
        self.assertRegex(out, r"(?m)^KEYS watch\.sid\.alive: hook SessionStart wrote \S+ whose pid_lstart '1761051912' is not in "
                              r"the lock_record pid_lstart form ")
        self.assertRegex(out, r"(?m)^ORDER watch\.sid\.scratchpad: hook SessionStart wrote \S+ with keys \['source', "
                              r"'scratchpad_dir', 'ts'\], files\.json says sorted ")

    def test_json_lines_keys(self):
        """Each line a call appends to a JSON lines file with `keys` is held to them."""
        line = {"client_id": "c1", "result": "queued", "id": "q1", "ts": "2026-10-21T14:05:12+03:00"}
        p = "$WATCH/$SID/queue-adds.jsonl"
        post = self.recs.blob((json.dumps(line) + "\n" + json.dumps(dict(line, extra=1)) + "\n").encode())
        self.recs.add(["queue-add"], changed=[entry(p, sha=post)])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^KEYS watch\.sid\.queue_adds: queue-add wrote \$WATCH/\$SID/queue-adds\.jsonl line 2 with "
                              r"key extra, which files\.json does not list ")

    def test_write_methods_against_inodes(self):
        """append keeps its inode, an atomic rewrite gets a new one, excl never rewrites."""
        old = self.recs.blob((row() + "\n").encode())
        new = self.recs.blob((row() + "\n" + row() + "\n").encode())
        self.recs.add(DISPATCH, pre=[entry("$WATCH/$SID.classic.jsonl", sha=old, ino=7)],
                      changed=[entry("$WATCH/$SID.classic.jsonl", sha=new, ino=8)])
        b1, b2 = self.recs.blob(b"3\n"), self.recs.blob(b"4\n")
        self.recs.add(["reconcile"], pre=[entry("$WATCH/$SID/boundaries.count", sha=b1, ino=5)],
                      changed=[entry("$WATCH/$SID/boundaries.count", sha=b2, ino=5)])
        self.recs.add(DISPATCH, pre=[entry("$WATCH/$SID/dispatch/1a2b3c4d.json", ino=9)],
                      changed=[entry("$WATCH/$SID/dispatch/1a2b3c4d.json", ino=10)])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^WRITE watch\.classic: dispatch wrote \S+ \(new inode\): a new inode; an append file keeps")
        self.assertRegex(out, r"(?m)^WRITE watch\.sid\.boundaries: reconcile wrote \S+ \(same inode\): new content in the same inode")
        self.assertRegex(out, r"(?m)^WRITE watch\.sid\.dispatch: dispatch wrote \S+ \(new inode\): a file that was there; an excl")

    def test_optional_key_every_object_holds(self):
        """An optional key every recorded object holds is a NOTE (required, or a writer no record
        shows leaves it out)."""
        good = {"v": 1, "nonce": "1a2b3c4d", "session_id": SID, "actor": "main", "agent_id": None, "trigger": "auto",
                "channel": "classic", "resume_pref": "none", "midturn": False, "idle": None, "idle_gap_s": None, "tags": [],
                "instructions_sha8": None, "instructions_bytes": None, "cc_version": None, "cc_version_src": None,
                "load_id": None, "pid": 4242, "pid_lstart": "Tue Oct 21 14:05:12 2026", "ts": "2026-10-21T14:05:12+03:00",
                "handoff_ht": "0a0b0c0d"}
        self.recs.add(DISPATCH, changed=[entry("$WATCH/$SID/dispatch/1a2b3c4d.json", sha=self.recs.blob(json.dumps(good).encode()))])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^NOTE KEYS \S+: optional keys every recorded object holds .*: watch\.sid\.dispatch "
                              r"handoff_ht \(1 objects\)$")

    def test_open_keys_allow_kept_keys_only(self):
        """An open list allows an unlisted key only when the pre-state object held it (kept by
        the read-modify-write); a key the call added must be listed."""
        p = "$ROOT/.sessions/$SID.json"
        pin = {"session_id": SID, "updated": "2026-10-21T14:05:12+03:00", "bucket": "r/t", "bucket_path": "$ROOT/r/t",
               "bucket_source": "pin"}
        # the pin is written sorted (skills::util::json_encode)
        old = self.recs.blob(json.dumps(dict(pin, kept_by_rmw=1), sort_keys=True).encode())
        self.recs.add(["pin", "--sid", "$SID"], pre=[entry(p, sha=old, ino=3)],
                      changed=[entry(p, sha=self.recs.blob(json.dumps(dict(pin, kept_by_rmw=1), sort_keys=True).encode()), ino=4)])
        # publish outside a git work tree writes worktree null
        self.recs.add(["publish"], pre=[entry(p, sha=old, ino=4)],
                      changed=[entry(p, sha=self.recs.blob(json.dumps(dict(pin, worktree=None, kept_by_rmw=1), sort_keys=True).encode()), ino=5)])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.recs.add(["pin", "--sid", "$SID"], changed=[entry(p, sha=self.recs.blob(json.dumps(dict(pin, added_now=1), sort_keys=True).encode()))])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^KEYS root\.sessions\.pin: pin wrote \S+ with key added_now, which files\.json does not list "
                              r"and the pre-state object did not hold \(T-01#1/3/1\)$")

    def test_open_list_missing_a_key(self):
        """A key dropped from an open list is caught by the first write of the object."""
        tmp = tempfile.mkdtemp(prefix="contract-files-")
        self.addCleanup(shutil.rmtree, tmp)
        d = copy_parts(tmp)
        doc = json.loads(read(d, CF.CONTRACT))
        for e in doc["entries"]:
            if e["id"] in ("root.sessions.pin", "watch.heal.count"):
                e["keys"]["list"] = [k for k in e["keys"]["list"] if k["key"] not in ("bucket_path", "by_resume")]
        write(d, CF.CONTRACT, CF.write_form(doc))
        pin = {"session_id": SID, "updated": "2026-10-21T14:05:12+03:00", "bucket": "r/t", "bucket_path": "$ROOT/r/t",
               "bucket_source": "pin"}
        self.recs.add(["pin", "--sid", "$SID"], changed=[entry("$ROOT/.sessions/$SID.json", sha=self.recs.blob(json.dumps(pin).encode()))])
        self.recs.add(["heal-check"], changed=[entry("$WATCH/heal/$SID/x.count", sha=self.recs.blob(b'{"chain":0,"by_resume":{}}'))])
        code, out = run(["--check", "--records", self.recs.root], d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^KEYS root\.sessions\.pin: pin wrote \S+ with key bucket_path, which files\.json does not list")
        self.assertRegex(out, r"(?m)^KEYS watch\.heal\.count: heal-check wrote \S+ with key by_resume, which files\.json does not list")
        # the static part names the key no anchor holds any more
        self.assertNotIn("KEYS root.sessions.pin: key", out)

    def test_publish_once_marker_and_delivered(self):
        cl = self.recs.blob((row(ev="handoff_mode") + "\n").encode())
        self.recs.add(["publish"], changed=[entry("$WATCH/$SID.classic.jsonl", sha=cl), entry("$WATCH/$SID/once", "dir", "0700"),
                                            entry("$WATCH/$SID/once/handoff_mode.private.not-declared")])
        self.recs.add(["hook", "Stop"], changed=[entry("$WATCH/$SID/delivered", "dir", "0700"),
                                                 entry("$WATCH/$SID/delivered/stopfail-0a1b2c3d")])
        code, out = self.check()
        self.assertEqual(code, 0, out)

    def test_watch_report_out_file_only(self):
        self.recs.add(["watch", "report", "--out", "$TMP/r/week.md"],
                      changed=[entry("$TMP/r/week.md"), entry("$TMP/r/week.md.tmp-77")])
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.recs.add(["watch", "report", "--out", "$TMP/r/week.md"],
                      changed=[entry("$TMP/r/other.md"), entry("$TMP/r/other.md.tmp-77")])
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^UNMATCHED file \$TMP/r/other\.md: wrote by watch \(T-01#1/2/1\)$")
        self.assertRegex(out, r"(?m)^UNMATCHED file \$TMP/r/other\.md\.tmp-77: wrote by watch ")

    def test_coverage_in_a_golden_recording(self):
        """In a folder tools/golden-record made (its mark), coverage.source_only must be the
        uncalled subcommands; the NOTE SOURCE ONLY line names unseen writer claims."""
        good_dispatch(self.recs)
        code, out = self.check()
        self.assertEqual(code, 0, out)
        self.assertNotIn("COVERAGE", out)
        self.assertRegex(out, r"(?m)^NOTE SOURCE ONLY \S+: \d+ writer and remover claims no record shows .*"
                              r"watch\.sid\.dispatch: hook PreCompact, -watch;")
        write(self.recs.root, CF.GOLDEN_MARK, "written by tools/golden-record\n")
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^COVERAGE golden: coverage\.source_only is \['auto', 'handoff', 'ledger', 'rulings'\], the "
                              r"subcommands no record calls are \[.*'begin'.*\]$")

    def test_no_records_folder(self):
        code, out = run(["--check", "--records", os.path.join(self.tmp, "none")], REPO)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^RECORDS \S+none: no records/ folder$")


class Planted(unittest.TestCase):
    """Faults planted in a temp copy of the parts the tool reads."""

    def setUp(self):
        tmp = tempfile.mkdtemp(prefix="contract-files-")
        self.addCleanup(shutil.rmtree, tmp)
        self.d = copy_parts(tmp)

    def fails(self, *want):
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 1, out)
        for w in want:
            self.assertRegex(out, w)
        return out

    def doc(self):
        return json.loads(read(self.d, CF.CONTRACT))

    def put(self, doc, write_form=True):
        write(self.d, CF.CONTRACT, CF.write_form(doc) if write_form else json.dumps(doc))

    def test_prose_citations_are_held(self):
        """CITE over files.json's prose: a stale citation, an ambiguous bare name and a cites
        entry that drifts off its text each fail"""
        d = self.doc()
        e = [x for x in d["entries"] if x["id"] == "disp.day"][0]
        e["note"] = e["note"].replace("(sweep.pm:131)", "(sweep.pm:120)")
        self.put(d)
        self.fails(r"(?m)^CITE entries\[disp\.day\] note: sweep\.pm:120 is held by no \{src, anchor\} pair, ")
        # the copy holds only the files a src names: watch/prune.pm too, so `prune.pm` names two
        os.makedirs(os.path.join(self.d, "plugin", "helper", "lib", "watch"), exist_ok=True)
        shutil.copy2(os.path.join(REPO, "plugin", "helper", "lib", "watch", "prune.pm"),
                     os.path.join(self.d, "plugin", "helper", "lib", "watch", "prune.pm"))
        d = self.doc()
        e = [x for x in d["entries"] if x["id"] == "root.evidence.manifest.tmp"][0]
        e["note"] = e["note"].replace("(skills/prune.pm:353,", "(prune.pm:353,")
        self.put(d)
        self.fails(r"(?m)^CITE entries\[root\.evidence\.manifest\.tmp\] note: prune\.pm is the name of 2 helper files ")
        d = self.doc()
        wb = [x for x in d["entries"] if x["id"] == "disp.evidence.file"][0]["writes_by"][0]
        for c in wb["cites"]:
            if c["at"] == "plugin/helper/lib/util.pm:507-556":
                c["has"] = ["sub copy_old {", c["has"][-1]]
        self.put(d)
        self.fails(r"(?m)^CITE entries\[disp\.evidence\.file\] writes_by\[0\] cites plugin/helper/lib/util\.pm:507-556: "
                   r"line 507 does not hold its first text 'sub copy_old \{'")

    def test_a_citation_is_held_by_its_own_entry(self):
        """Review: a citation held only by another entry's pin (or a file-wide list) passed;
        disp.day's note citing util::copy_new, whose lines only writes_by entries elsewhere pin,
        now fails, and so does a range end moved in both the prose and its cites entry"""
        d = json.loads(read(REPO, CF.CONTRACT))
        e = [x for x in d["entries"] if x["id"] == "disp.day"][0]
        e["note"] = e["note"].replace("(sweep.pm:131)", "(sweep.pm:131, util.pm:507-556)")
        self.put(d)
        self.fails(r"(?m)^CITE entries\[disp\.day\] note: util\.pm:507-556 is held by no \{src, anchor\} pair, "
                   r"checked citation or `cites` entry of entries\[disp\.day\] ")
        for new in ("507-568", "507-511"):
            d = json.loads(read(REPO, CF.CONTRACT))
            wb = [x for x in d["entries"] if x["id"] == "disp.evidence.file"][0]["writes_by"][0]
            wb["why"] = wb["why"].replace("util.pm:507-556", "util.pm:" + new)
            for c in wb["cites"]:
                if c["at"] == "plugin/helper/lib/util.pm:507-556":
                    c["at"] = "plugin/helper/lib/util.pm:" + new
            self.put(d)
            self.fails(r"(?m)^CITE entries\[disp\.evidence\.file\] writes_by\[0\] cites plugin/helper/lib/util\.pm:"
                       + new + r": its last text .* is not on line ")
        # a `./` path is read
        d = json.loads(read(REPO, CF.CONTRACT))
        e = [x for x in d["entries"] if x["id"] == "disp.day"][0]
        e["note"] += " (./plugin/helper/lib/util.pm:999)"
        self.put(d)
        self.fails(r"(?m)^CITE entries\[disp\.day\] note: plugin/helper/lib/util\.pm:999 is held by no ")

    def test_manifest_temp_entries(self):
        """the MANIFEST rewrite's temp file takes the MANIFEST's mode (keep) and a later prune
        deletes one left behind; prune rmdirs each unit folder (a review)"""
        d = self.doc()
        by = {x["id"]: x for x in d["entries"]}
        for i in ("root.evidence.manifest.tmp", "disp.evidence.manifest.tmp"):
            self.assertEqual((by[i]["mode"], by[i]["removers"]), ("keep", ["prune"]), i)
        self.assertEqual(by["root.evidence.handoff"]["removers"], ["prune"])
        self.assertEqual(by["disp.evidence.dir"]["removers"], ["prune"])

    def test_modes_and_removers_are_held_without_a_recording(self):
        """Review: a mode or remover changed by a text edit passed the static --check; each of
        the review's seven plants now fails at the entry's mode_src or removers_src pin"""
        plants = [("root.evidence.manifest.tmp", "mode", "0644", r"mode 0644, but mode_src .* gives no 0644"),
                  ("root.evidence.manifest.tmp", "mode", "0600", r"mode 0600, but mode_src .* gives no 0600"),
                  ("root.evidence.manifest.tmp", "removers", ["sweep"], r"removers_src is "),
                  ("root.evidence.handoff", "removers", ["sweep"], r"removers_src is "),
                  ("disp.day", "removers", ["sweep"], r"removers_src is "),
                  ("disp.stash", "removers", ["sweep"], r"removers_src is "),
                  ("disp.day", "mode", "0755", r"mode 0755, but mode_src .* gives no 0755")]
        for eid, key, value, want in plants:
            with self.subTest(entry=eid, key=key, value=value):
                d = json.loads(read(REPO, CF.CONTRACT))
                [x for x in d["entries"] if x["id"] == eid][0][key] = value
                self.put(d)
                self.fails(r"(?m)^ENTRY entry " + re.escape(eid) + ": " + want)
        # a keep entry with writers needs mode_src, and a removers_src line must remove something
        d = json.loads(read(REPO, CF.CONTRACT))
        del [x for x in d["entries"] if x["id"] == "config.settings"][0]["mode_src"]
        e = [x for x in d["entries"] if x["id"] == "disp.stash"][0]
        e["removers_src"]["prune"] = {"src": "plugin/helper/lib/skills/prune.pm:353", "anchor": "lstat $m"}
        self.put(d)
        self.fails(r"(?m)^ENTRY entry config\.settings: mode keep needs mode_src",
                   r"(?m)^ENTRY entry disp\.stash: removers_src prune at plugin/helper/lib/skills/prune\.pm:353 removes no file")

    def test_code_reach_counts_a_sub_at_its_shortest_way(self):
        """a sub that a long way (one -> two -> near) and a short one (near) lead to is followed from
        the short one: depth 3 reaches far whichever call the line names last"""
        for call in ("near(); one();", "one(); near();"):
            text = ["sub start {", "    " + call, "}", "sub one {", "    two();", "}", "sub two {", "    near();", "}",
                    "sub near {", "    mid();", "}", "sub mid {", "    far();", "}", "sub far {", "    1;", "}"]
            with tempfile.TemporaryDirectory() as root:
                with open(os.path.join(root, "x.pm"), "w", encoding="utf-8") as f:
                    f.write("\n".join(text) + "\n")
                c = CF.Checker(root, [])
                reach = CF.code_reach(c, [("x.pm", 2, 2)], depth=3)
            self.assertIn((16, 18), reach["x.pm"], call)

    def test_every_mode_and_remover_is_held(self):
        """Review: every helper entry with a mode has mode_src (or mode_from) and every remover
        a removers_src; a mode_src line is tied to the entry's own code (its pinned lines, their
        subs, the subs they call or that call them) and a removal to the code its remover runs, so
        a remover renamed in both places, a mode_src moved to another write, a dropped pin and a
        changed mode each fail"""
        WF81 = {"src": "plugin/helper/lib/watch/prune.pm:101", "anchor": "rmdir $d;"}
        opens = "sysopen(my $fh, $path, O_RDWR | O_CREAT, 0600)"
        lock_at = [i for i, l in enumerate(read(REPO, "plugin/helper/lib/lock.pm").splitlines(), 1) if opens in l][0]
        LOCK = {"src": "plugin/helper/lib/lock.pm:%d" % lock_at, "anchor": opens}

        def rename_remover(e):
            e["removers"] = ["sweep"]
            e["removers_src"] = {"sweep": e["removers_src"]["prune"]}

        plants = [
            ("disp.day", rename_remover, r"removers_src sweep at plugin/helper/lib/skills/prune\.pm:752 is not in the code sweep runs"),
            ("disp.evidence.dir", lambda e: e["removers_src"].update(prune=WF81), r"removers_src prune at .*watch/prune\.pm:101 is not in the code prune runs"),
            ("watch.classic", lambda e: e["removers_src"].update(watch=WF81), r"removers_src watch at .*:101 removes no file"),
            ("watch.classic", lambda e: e.pop("removers_src"), r"removers \['watch'\] need removers_src"),
            ("disp.stash", lambda e: e.update(mode_src=LOCK), r"mode_src plugin/helper/lib/lock\.pm:%d is none of the entry's pinned lines" % lock_at),
            ("disp.stash", lambda e: e.pop("mode_src"), r"mode 0600 needs mode_src"),
            ("disp.stash", lambda e: e.update(mode="0644"), r"mode 0644, but mode_src .* gives no 0644"),
            ("disp.evidence.dir", lambda e: e.update(mode="0755"), r"mode 0755, but mode_src .* gives no 0755"),
            ("watch.sid.restart_claimed", lambda e: e.update(mode_from="watch.sid"), r"mode_from watch\.sid has 0700"),
            ("watch.sid.restart_claimed", lambda e: e.pop("mode_from"), r"mode 0600 needs mode_src"),
            ("inc_out", lambda e: e.update(mode="0644"), r"mode 0644, but mode_src plugin/helper/main\.pl:63 sets a umask that gives a file 0600"),
        ]
        for eid, fn, want in plants:
            with self.subTest(entry=eid, want=want):
                d = json.loads(read(REPO, CF.CONTRACT))
                fn([x for x in d["entries"] if x["id"] == eid][0])
                self.put(d)
                self.fails(r"(?m)^ENTRY entry " + re.escape(eid) + ": " + want)

    def test_every_removal_is_classified_and_claimed(self):
        """Review: dropping both removers and removers_src passed for 85 of 88 entries; the
        `removals` rows classify every removal line of the helper, each entry a reach row holds
        cites its line, and each removers_src line is a reach row that holds its entry"""
        rows = "plugin/helper/lib/"
        for eid, line in (("disp.stash", "skills/prune.pm:735"), ("disp.day", "skills/prune.pm:752"),
                          ("disp.evidence.dir", "skills/prune.pm:752"), ("root.evidence.handoff", "skills/prune.pm:752"),
                          ("watch.classic", "watch/prune.pm:97"), ("root.sessions.loads", "plugver.pm:284")):
            with self.subTest(entry=eid):
                d = json.loads(read(REPO, CF.CONTRACT))
                e = [x for x in d["entries"] if x["id"] == eid][0]
                e.pop("removers")
                e.pop("removers_src")
                self.put(d)
                self.fails(r"(?m)^REMOVAL " + re.escape(rows + line) + ": reaches entry " + re.escape(eid) +
                           r" \(.*\), whose removers_src does not cite it")
        plants = [
            (lambda d: d["removals"].pop(rows + "skills/prune.pm:735"),
             r"(?m)^REMOVAL plugin/helper/lib/skills/prune\.pm:735: the helper's line .* holds a removal \(unlink\) no `removals` row"),
            # Review: `none` classified a real removal away (`unlink @stale`); no row has that kind
            (lambda d: d["removals"].update({rows + "orphans.pm:45": {"anchor": "unlink", "why": "x", "none": True}}),
             r"(?m)^REMOVAL plugin/helper/lib/orphans\.pm:45: unknown key none$"),
            (lambda d: d["removals"][rows + "watch/prune.pm:101"].update({"except": {"watch.classic": "x"}}),
             r"(?m)^REMOVAL plugin/helper/lib/watch/prune\.pm:101: except watch\.classic is an entry its reach does not hold"),
            (lambda d: [x for x in d["entries"] if x["id"] == "root.sessions.loads_drop.lock"][0]["removers_src"].update(
                {"hook SessionStart": {"src": rows + "plugver.pm:261", "anchor": "unlink $lock;"}}),
             r"(?m)^ENTRY entry root\.sessions\.loads_drop\.lock: removers_src hook SessionStart cites "
             r"plugin/helper/lib/plugver\.pm:261, whose `removals` row reaches no such entry \(own\)"),
            (lambda d: [x for x in d["entries"] if x["id"] == "launch_runtime.refusal"][0]["removers_src"].update(
                {"restart": [x for x in d["entries"] if x["id"] == "launch_runtime.refusal"][0]["removers_src"]["restart"][::-1]}),
             r"(?m)^ENTRY entry launch_runtime\.refusal: removers_src is "),
            (lambda d: d["removals"][rows + "util.pm:483"].update(own=["watch.sid.halt"]),
             r"(?m)^REMOVAL plugin/helper/lib/util\.pm:483: own watch\.sid\.halt, but none of its writers"),
        ]
        for fn, want in plants:
            with self.subTest(want=want):
                d = json.loads(read(REPO, CF.CONTRACT))
                fn(d)
                self.put(d)
                self.fails(want)
        # a removal line the helper gains and no row classifies
        d = json.loads(read(REPO, CF.CONTRACT))
        self.put(d)
        edit(self.d, "plugin/helper/lib/watch/prune.pm", "        $res{bytes} += $bytes;\n",
             "        unlink \"$watch/$sid.extra\";\n        $res{bytes} += $bytes;\n")
        self.fails(r"(?m)^REMOVAL plugin/helper/lib/watch/prune\.pm:103: the helper's line 'unlink \"\$watch/\$sid\.extra\";' "
                   r"holds a removal \(unlink\) no `removals` row classifies")

    def test_an_own_row_or_an_except_cannot_classify_a_removal_away(self):
        """Review: `own: []`, an own entry the line's sub never made, an own folder on an
        unlink line, and a bare-reason except of an entry that is no call's own passed; an own row
        names an entry whose pinned line sits above the removal in its sub, and an except of
        another entry pins the helper line that keeps it, run by the removal's subcommands"""
        rows = "plugin/helper/lib/"

        def ent(d, i):
            return [x for x in d["entries"] if x["id"] == i][0]

        def drop(d, *eids):
            for i in eids:
                ent(d, i).pop("removers")
                ent(d, i).pop("removers_src")

        r752 = rows + "skills/prune.pm:752"
        plants = [
            (lambda d: (d["removals"][r752].pop("reach"), d["removals"][r752].update(own=[]),
                        drop(d, "disp.day", "disp.evidence.dir", "root.evidence.handoff", "disp.stash.dir")),
             r"(?m)^REMOVAL plugin/helper/lib/skills/prune\.pm:752: own is a list of one or more entry ids"),
            (lambda d: (d["removals"][r752].pop("reach"), d["removals"][r752].update(own=["root.evidence.manifest"])),
             r"(?m)^REMOVAL plugin/helper/lib/skills/prune\.pm:752: own root\.evidence\.manifest, a file, but the line "
             r"removes no file"),
            (lambda d: (d["removals"][r752].pop("reach"), d["removals"][r752].update(own=["disp.day"])),
             r"(?m)^REMOVAL plugin/helper/lib/skills/prune\.pm:752: own disp\.day, but none of its pinned lines"),
            (lambda d: (d["removals"][rows + "restart.pm:834"].pop("reach"),
                        d["removals"][rows + "restart.pm:834"].update(own=["watch.sid.restart_note"])),
             r"(?m)^REMOVAL plugin/helper/lib/restart\.pm:834: own watch\.sid\.restart_note, but none of its pinned lines"),
            (lambda d: (d["removals"][rows + "skills/prune.pm:735"]["except"].update({"disp.stash": "kept"}),
                        drop(d, "disp.stash")),
             r"(?m)^REMOVAL plugin/helper/lib/skills/prune\.pm:735: except disp\.stash: a reason alone is for a path"),
            (lambda d: d["removals"][rows + "skills/prune.pm:735"]["except"].update({"disp.stash": {
                "why": "kept", "keep": {"src": rows + "watch/prune.pm:90", "anchor": "$ok = 0"}}}),
             r"(?m)^REMOVAL plugin/helper/lib/skills/prune\.pm:735: except disp\.stash: keep plugin/helper/lib/watch/"
             r"prune\.pm:90 is not run by prune"),
        ]
        for fn, want in plants:
            with self.subTest(want=want):
                d = json.loads(read(REPO, CF.CONTRACT))
                fn(d)
                self.put(d)
                self.fails(want)

    def test_an_except_keep_line_keeps_that_entry(self):
        """Review: a keep line was checked for its anchor and its subcommands only, so
        the MANIFEST keep (prune.pm:233) kept disp.stash, disp.day, disp.evidence.dir and
        root.evidence.handoff, the removal's own line kept disp.stash, and the pending/ keep
        (watch/prune.pm:90) kept watch.sid.respawn_out; a keep line is another line than the
        removal, no removal itself, and names the deepest literal part of the entry's path"""
        rows = "plugin/helper/lib/"
        r735, r752, r77 = rows + "skills/prune.pm:735", rows + "skills/prune.pm:752", rows + "watch/prune.pm:97"
        k233 = {"src": rows + "skills/prune.pm:233", "anchor": "if ($f->{rel} eq 'MANIFEST.tsv') { $f->{keep} = 'manifest' }"}
        k72 = {"src": rows + "watch/prune.pm:90",
               "anchor": "$ok = 0 if $ok && grep { m{\\A\\Q$watch\\E/[^/]+/pending/} } @files;"}

        def ent(d, i):
            return [x for x in d["entries"] if x["id"] == i][0]

        def plant(d, src, eid, keep, remover=None):
            d["removals"][src]["except"] = dict(d["removals"][src].get("except", {}), **{eid: {"why": "kept", "keep": keep}})
            e = ent(d, eid)
            if remover is None:
                e.pop("removers")
                e.pop("removers_src")
            else:
                e["removers"] = [w for w in e["removers"] if w != remover]
                e["removers_src"].pop(remover)

        cases = [
            (r735, "disp.stash", k233, None, r"keep plugin/helper/lib/skills/prune\.pm:233 does not name 'stash', the "
                                             r"deepest literal part of the entry's path"),
            (r735, "disp.stash", {"src": r735, "anchor": "unlink $f->{path}"}, None,
             r"keep plugin/helper/lib/skills/prune\.pm:735 is the removal's own line"),
            (r735, "disp.stash", {"src": r752, "anchor": "rmdir $d"}, None,
             r"keep plugin/helper/lib/skills/prune\.pm:752 is itself a removal \(rmdir\)"),
            (r752, "disp.day", k233, None, r"the entry's path '<day>' has no part without a placeholder"),
            (r752, "disp.evidence.dir", k233, None, r"the entry's path '<day>/<name>-evidence' has no part without a "
                                                    r"placeholder"),
            (r752, "root.evidence.handoff", k233, None, r"keep plugin/helper/lib/skills/prune\.pm:233 does not name "
                                                        r"'evidence'"),
            (r77, "watch.sid.respawn_out", k72, "watch", r"keep plugin/helper/lib/watch/prune\.pm:90 does not name "
                                                         r"'restart-respawn\.out'"),
            # Review: a line that names the part as a word, not where a path holds it
            (r752, "root.evidence.handoff", {"src": rows + "skills/prune.pm:234", "anchor": "$f->{keep} = 'ledger'"}, None,
             r"keep plugin/helper/lib/skills/prune\.pm:234 does not name 'evidence', the deepest literal part of the "
             r"entry's path '[^']+', where a path holds it \(beside a `/`\)"),
            (r735, "disp.stash", {"src": rows + "skills/prune.pm:285", "anchor": "return 'stash copies' if $u->{stash};"},
             None, r"keep plugin/helper/lib/skills/prune\.pm:285 does not name 'stash'.*where a path holds it"),
            (r735, "disp.stash", {"src": rows + "skills/prune.pm:271", "anchor": "my $owner = $name eq 'stash' ? undef"},
             None, r"keep plugin/helper/lib/skills/prune\.pm:271 does not name 'stash'.*where a path holds it"),
            # Review: the quoted-string form is a file's name, not a
            # folder's; prune's rmdir at :752 removes the stash folder, so the owner lines keep nothing
            (r752, "disp.stash.dir", {"src": rows + "skills/prune.pm:271", "anchor": "my $owner = $name eq 'stash' ? undef"},
             None, r"keep plugin/helper/lib/skills/prune\.pm:271 does not name 'stash', the deepest literal part of the "
                   r"entry's path '<day>/stash', where a path holds it \(beside a `/`\)"),
            (r752, "disp.stash.dir", {"src": rows + "skills/prune.pm:277", "anchor": "stash => ($name eq 'stash' ? 1 : 0)"},
             None, r"keep plugin/helper/lib/skills/prune\.pm:277 does not name 'stash'.*where a path holds it \(beside a `/`\)"),
        ]
        for src, eid, keep, remover, want in cases:
            with self.subTest(src=src, entry=eid, keep=keep["src"]):
                d = json.loads(read(REPO, CF.CONTRACT))
                plant(d, src, eid, keep, remover)
                self.put(d)
                self.fails(r"(?m)^REMOVAL " + re.escape(src) + ": except " + re.escape(eid) + ": " + want)
        # the real keeps pass: MANIFEST.tsv at prune.pm:233, <sid>/pending/ at watch/prune.pm:90
        d = json.loads(read(REPO, CF.CONTRACT))
        self.assertEqual(d["removals"][r735]["except"]["root.evidence.manifest"]["keep"], k233)
        self.assertEqual(d["removals"][r735]["except"]["disp.evidence.manifest"]["keep"], k233)
        for i in ("watch.sid.pending.post_md", "watch.sid.pending.post_json", "watch.sid.pending.mod_md",
                  "watch.sid.pending.mismatch"):
            self.assertEqual(d["removals"][r77]["except"][i]["keep"], k72)
        self.put(d)
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 0, out)
        self.assertNotIn("REMOVAL", out)

    def test_a_keep_src_is_spelled_one_way(self):
        """Review: the own-line and is-a-removal rules compare src strings, and a
        src line accepted any digits and path, so `prune.pm:0735` (the removal's own line) and
        `resumeblock.pm:0179` (a removal) skipped both; a src with a leading zero, an empty, `.` or
        `..` part or a `\\` is no <path>:<line>, so each fails as BAD SRC"""
        rows = "plugin/helper/lib/"
        r735, r77 = rows + "skills/prune.pm:735", rows + "watch/prune.pm:97"
        cases = [
            (r735, "disp.stash", {"src": rows + "skills/prune.pm:0735", "anchor": "unlink $f->{path}"}),
            (r735, "disp.stash", {"src": rows + "skills/./prune.pm:735", "anchor": "unlink $f->{path}"}),
            (r735, "disp.stash", {"src": rows + "skills//prune.pm:735", "anchor": "unlink $f->{path}"}),
            (r735, "disp.stash", {"src": rows + "watch/../skills/prune.pm:735", "anchor": "unlink $f->{path}"}),
            (r77, "watch.sid.resume_armed", {"src": rows + "resumeblock.pm:0179", "anchor": "rename($f"}),
            (r735, "root.evidence.manifest", {"src": rows + "skills/prune.pm:0233", "anchor": "'MANIFEST.tsv'"}),
        ]
        for src, eid, keep in cases:
            with self.subTest(keep=keep["src"]):
                d = json.loads(read(REPO, CF.CONTRACT))
                d["removals"][src]["except"] = dict(d["removals"][src].get("except", {}),
                                                    **{eid: {"why": "kept", "keep": keep}})
                self.put(d)
                self.fails(r"(?m)^BAD SRC REMOVAL " + re.escape(src) + ": except " + re.escape(eid) + " keep: "
                           + re.escape(repr(keep["src"])) + r" is not <path>:<line> \(")
        # Review: on a file system that ignores letter case (macOS,
        # Windows) `Resumeblock.pm` opens as resumeblock.pm, so the removal line resumeblock.pm:179
        # cited so skipped the is-a-removal compare; a path not spelled as the file is fails (where
        # case counts, it does not exist)
        cases = [
            (r77, "watch.sid.resume_armed", {"src": rows + "Resumeblock.pm:148", "anchor": "rename($f"}, "Resumeblock.pm"),
            (r735, "disp.stash", {"src": rows + "Skills/prune.pm:735", "anchor": "unlink $f->{path}"}, "Skills"),
        ]
        for src, eid, keep, part in cases:
            with self.subTest(keep=keep["src"]):
                d = json.loads(read(REPO, CF.CONTRACT))
                d["removals"][src]["except"] = dict(d["removals"][src].get("except", {}),
                                                    **{eid: {"why": "kept", "keep": keep}})
                self.put(d)
                path = re.escape(keep["src"].rpartition(":")[0])
                self.fails(r"(?m)^BAD SRC REMOVAL " + re.escape(src) + ": except " + re.escape(eid) + " keep: " + path
                           + r" (?:does not exist|is not spelled as the file is \(" + re.escape(repr(part))
                           + r" is no name in its folder, letter case included\))$")

    def test_no_row_classifies_a_removal_as_none(self):
        """Review: a `none` row classified a real removal the call pattern did not list
        (`unlink @stale`, `rmdir for @_`, `unlink keys %h`) away; the kind is gone, so each fails"""
        for line in ("unlink @stale;", "rmdir for @_;", "unlink keys %h;"):
            with self.subTest(line=line):
                d = json.loads(read(REPO, CF.CONTRACT))
                src = "plugin/helper/lib/orphans.pm:{}".format(len(read(REPO, "plugin/helper/lib/orphans.pm").splitlines()) + 1)
                d["removals"][src] = {"anchor": line, "why": "planted", "none": True}
                self.put(d)
                edit(self.d, "plugin/helper/lib/orphans.pm", "\n1;\n",
                     "\n1;\nsub _zz_planted { my (@stale, %h) = @_; " + line + " return 1 }\n")
                self.fails(r"(?m)^REMOVAL " + re.escape(src) + r": unknown key none$",
                           r"(?m)^REMOVAL " + re.escape(src) + r": the row says none of reach, own or replaces")
                edit(self.d, "plugin/helper/lib/orphans.pm",
                     "\n1;\nsub _zz_planted { my (@stale, %h) = @_; " + line + " return 1 }\n", "\n1;\n")

    def test_the_removal_scan_reads_the_code_as_perl(self):
        """Review: a `#` in `$#a` cut the line as a comment, and rmtree, a File::Copy move
        and a shell rm were no removal words, so each passed with no row"""
        new = "sub _zz_planted {\n    my @a = @_;\n    for (0 .. $#a) { unlink $a[$_] }\n}\n"
        for body, op in ((new, "unlink"), ("sub _zz_planted { File::Path::rmtree($_[0]) }\n", "rmtree"),
                         ("sub _zz_planted { system('rm', '-f', $_[0]) }\n", "shell"),
                         ("sub _zz_planted { my $o = `rm -rf $_[0]` }\n", "shell"),
                         ("sub _zz_planted { File::Copy::move($_[0], $_[1]) }\n", "move")):
            with self.subTest(op=op):
                self.put(json.loads(read(REPO, CF.CONTRACT)))
                edit(self.d, "plugin/helper/lib/orphans.pm", "\n1;\n", "\n" + body + "\n1;\n")
                self.fails(r"(?m)^REMOVAL plugin/helper/lib/orphans\.pm:\d+: the helper's line .* holds a removal \(" + op +
                           r"\) no `removals` row classifies")
                edit(self.d, "plugin/helper/lib/orphans.pm", "\n" + body + "\n1;\n", "\n1;\n")
        # a removal word in a comment, a string or a regex is no removal
        self.put(json.loads(read(REPO, CF.CONTRACT)))
        edit(self.d, "plugin/helper/lib/orphans.pm", "\n1;\n",
             "\nsub _zz_planted { my $s = 'unlink it'; return $s =~ /rmdir/ }  # rename\n\n1;\n")
        code, out = run(["--check"], self.d)
        self.assertNotIn("orphans.pm", out)

    def test_a_citation_that_names_no_file_fails(self):
        """Review: a .pm/.pl (or other code) citation whose name resolves to no file fails (CITE
        NOFILE), `file line N` and `file: N` fail (CITE FORM), the mod's code is read, and an
        outside document's citation is not"""
        for text, want in ((" (utils.pm:999)", r"CITE NOFILE entries\[disp\.day\] note: utils\.pm:999 names no file"),
                           (" (skill/prune.pm:999)", r"CITE NOFILE entries\[disp\.day\] note: skill/prune\.pm:999 names no file"),
                           (" (restarts.ts:12)", r"CITE NOFILE entries\[disp\.day\] note: restarts\.ts:12 names no file"),
                           (" (util.pm line 999)", r"CITE FORM entries\[disp\.day\] note: 'util\.pm line 999' is a line citation"),
                           (" (util.pm: 999)", r"CITE FORM entries\[disp\.day\] note: 'util\.pm: 999' is a line citation"),
                           # Review: the other spellings
                           (" (util.pm, line 999)", r"CITE FORM entries\[disp\.day\] note: 'util\.pm, line 999' is a line"),
                           (" (util.pm (line 999))", r"CITE FORM entries\[disp\.day\] note: 'util\.pm \(line 999' is a line"),
                           (" (line 999 of util.pm)", r"CITE FORM entries\[disp\.day\] note: 'line 999 of util\.pm' is a line"),
                           (" (util.pm#L999)", r"CITE FORM entries\[disp\.day\] note: 'util\.pm#L999' is a line"),
                           (" (util.pm:L999)", r"CITE FORM entries\[disp\.day\] note: 'util\.pm:L999' is a line")):
            with self.subTest(text=text):
                d = json.loads(read(REPO, CF.CONTRACT))
                e = [x for x in d["entries"] if x["id"] == "disp.day"][0]
                e["note"] += text
                self.put(d)
                self.fails(r"(?m)^" + want)
        d = json.loads(read(REPO, CF.CONTRACT))
        e = [x for x in d["entries"] if x["id"] == "watch.version"][0]
        e["form"] = e["form"].replace("(canary.ts:82 and :85:", "(canary.ts:38 and :85:")
        self.put(d)
        self.fails(r"(?m)^CITE entries\[watch\.version\] form: canary\.ts:38 is held by no ")
        d = json.loads(read(REPO, CF.CONTRACT))
        e = [x for x in d["entries"] if x["id"] == "disp.day"][0]
        e["note"] += " (go.md:69, git-bash/facts.txt:51-56)"
        self.put(d)
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 0, out)
        # Review: a file of the checkout with no extension, written with its folder, is read
        store = "plugin/scripts/" + BRAND + "-store"
        write(self.d, store, read(REPO, store))
        d = json.loads(read(REPO, CF.CONTRACT))
        e = [x for x in d["entries"] if x["id"] == "watch.classic"][0]
        e["note"] += " (" + store + ":9999)"
        self.put(d)
        self.fails(r"(?m)^CITE entries\[watch\.classic\] note: " + re.escape(store) + r":9999 is held by no ")

    def test_dropped_also_fails_at_its_citation(self):
        """Review: the two dropped-also plants of an earlier review (the transcript reader's measure.pl:79,
        :59 before the merge of 0.1.22; the MANIFEST's prune.pm:743) fail, as their holders' prose cites those lines"""
        for sec, eid, src, want in (("reads", "read.cc_project_transcript", "plugin/helper/cmd/measure.pl:79",
                                     r"CITE reads\[read\.cc_project_transcript\] who: measure\.pl:79 is held by no"),
                                    ("entries", "root.evidence.manifest", "plugin/helper/lib/skills/prune.pm:743",
                                     r"CITE entries\[root\.evidence\.manifest\] note: skills/prune\.pm:743 is held by no")):
            with self.subTest(entry=eid):
                d = json.loads(read(REPO, CF.CONTRACT))
                e = [x for x in d[sec] if x["id"] == eid][0]
                e["also"] = [a for a in e["also"] if a["src"] != src]
                if not e["also"]:
                    del e["also"]
                self.put(d)
                self.fails(r"(?m)^" + want)

    def test_stray_top_level_key(self):
        """TOP (the shared rule): a top-level key files.json has none of, written last, fails"""
        d = self.doc()
        d["entries.planted"] = {"note": "x"}
        self.put(d)
        self.fails(r"(?m)^TOP entries\.planted: no top-level key of files\.json")

    def test_moved_line(self):
        edit(self.d, "plugin/helper/lib/rc.pm", "package rc;\n", "package rc;\n# a planted line\n")
        self.fails(r"(?m)^STALE SRC entry watch\.classic: plugin/helper/lib/rc\.pm:\d+ does not hold ")

    def test_lock_record_key(self):
        edit(self.d, "plugin/helper/lib/lock.pm", "host => identity::host(),", "host => identity::host(), impl => 'native',")
        self.fails(r"(?m)^LOCK RECORD: lock\.pm's owner record is \[.*'impl'.*\], files\.json says ")

    def test_envelope_key(self):
        edit(self.d, "plugin/helper/lib/log.pm", "        turn_seq       => $c->{turn_seq},\n",
             "        turn_seq       => $c->{turn_seq},\n        planted        => 1,\n")
        self.fails(r"(?m)^ENVELOPE helper: log::row writes \[.*'planted'\], files\.json says ")

    def test_export_class_missing(self):
        edit(self.d, "plugin/helper/lib/watch/export_schema.pm", "turn_seq => 'int',", "")
        self.fails(r"(?m)^ENVELOPE export_schema: turn_seq has no export class in %ENVELOPE$")

    def test_unlocked_read_without_readers(self):
        doc = self.doc()
        e = next(x for x in doc["entries"] if x["id"] == "watch.sid.reconcile")
        e["read_unlocked"] = True
        self.put(doc)
        self.fails(r"(?m)^ENTRY entry watch\.sid\.reconcile: read_unlocked without unlocked_readers$")

    def test_summary_and_write_form(self):
        doc = self.doc()
        e = next(x for x in doc["entries"] if x["id"] == "watch.sid.boundaries")
        e["read_unlocked"] = False
        del e["unlocked_readers"]
        self.put(doc, write_form=False)
        self.fails(r"(?m)^SUMMARY tests/contract/files\.json: not what --write makes",
                   r"(?m)^STALE tests/contract/files\.json: not in --write form")

    def test_bad_writer_lock_and_token(self):
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["watch.version"]["writers"].append("planted-sub")
        ent["watch.sid.reconcile"]["lock"] = "watch.sid.dispatch"
        ent["watch.sid.swept"]["path"] = "<sid>/swept/<planted>"
        ent["watch.sid.scratchpad"]["lock"] = "self"
        self.put(doc)
        self.fails(r"(?m)^ENTRY entry watch\.version: writers 'planted-sub' is not a subcommand of tests/contract/cli\.json$",
                   r"(?m)^ENTRY watch\.sid\.reconcile: lock 'watch\.sid\.dispatch' is not a lock entry",
                   r"(?m)^ENTRY entry watch\.sid\.swept: pattern '<sid>/swept/<planted>': unknown token <planted>$",
                   r"(?m)^ENTRY entry watch\.sid\.scratchpad: lock self is for an append")

    def test_co_writer_cases_and_reads(self):
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["watch.version"]["co_writers"][0]["process"] = "helper"
        ent["fixture.slowq_pid"]["cases"][0]["id"] = "M1-planted"
        ent["watch.sid.mod_alive"]["readers"][0]["anchor"] = "planted anchor"
        del doc["reads"][0]["who"]
        self.put(doc)
        self.fails(r"(?m)^ENTRY entry watch\.version: co_writers\[0\] process 'helper' is not another known process$",
                   r"(?m)^ENTRY entry fixture\.slowq_pid: cases\[0\] anchor must be the case\.json line ",
                   r"(?m)^STALE SRC entry watch\.sid\.mod_alive read by 1: plugin/helper/lib/postcompact\.pm:\d+ does not hold ",
                   r"(?m)^read read\.settings: needs id, what, form, who, src, anchor$")

    def test_new_reads_are_tied_to_their_lines(self):
        """The reads 0.1.13 to 0.1.18 brought (the status line's settings scopes, the test-stage marker, the
        installed Claude Code smoke counts c8 in) name the lines that read them."""
        doc = self.doc()
        rd = {x["id"]: x for x in doc["reads"]}
        rd["read.test_stage"]["src"] = "plugin/helper/lib/testgate.pm:42"
        rd["read.statusline_settings"]["also"][1]["anchor"] = "\"$proj/.claude/settings.planted.json\""
        rd["read.claude_bin"]["anchor"] = "open(my $fh, '<', $path)"
        self.put(doc)
        self.fails(r"(?m)^STALE SRC read read\.test_stage: plugin/helper/lib/testgate\.pm:42 does not hold ",
                   r"(?m)^STALE SRC read read\.statusline_settings also 2: plugin/helper/lib/statusline\.pm:36 does not hold ",
                   r"(?m)^STALE SRC read read\.claude_bin: plugin/helper/cmd/smoke\.pl:104 does not hold ")

    def test_reader_line_moved(self):
        edit(self.d, "plugin/helper/lib/scope.pm", "package scope;\n", "package scope;\n# planted\n")
        self.fails(r"(?m)^STALE SRC entry watch\.sid\.boundaries reader 1: plugin/helper/lib/scope\.pm:\d+ does not hold ")


    def test_folder_writers(self):
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["watch.sid"]["writers"].remove("publish")
        self.put(doc, write_form=False)
        self.fails(r"(?m)^FOLDER WRITERS watch\.sid: publish write below it, not in its writers ")
        code, out = run(["--write"], self.d)
        self.assertEqual(code, 0, out)
        self.assertIn("publish", {x["id"]: x for x in self.doc()["entries"]}["watch.sid"]["writers"])
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 0, out)

    def test_keys_extract(self):
        edit(self.d, "plugin/helper/lib/dispatch.pm", "        ts                 =>",
             "        planted            => 1,\n        ts                 =>")
        edit(self.d, "plugin/helper/lib/dispatch.pm", "(handoff_ht => $f{handoff_ht})", "(handoff => $f{handoff_ht})")
        self.fails(r"(?m)^KEYS watch\.sid\.dispatch: plugin/helper/lib/dispatch\.pm:29 builds \[.*'planted'.*\], files\.json lists ",
                   r"(?m)^KEYS watch\.sid\.dispatch: plugin/helper/lib/dispatch\.pm:29 builds optional keys \['handoff', 'model'\] "
                   r"\(conditional items\), files\.json lists \['handoff_ht', 'model'\]$")

    def test_keys_quoted_upper_and_comma_form(self):
        """A key added in quoted form, with capitals or in comma form is a KEYS difference."""
        for planted, shown in (("'planted' => 1, ts =>", "'planted'"), ("Planted => 1, ts =>", "'Planted'"),
                               ("'planted', 1, ts =>", "\"?'planted'\"")):
            edit(self.d, "plugin/helper/lib/dispatch.pm", "        ts                 =>", "        " + planted)
            self.fails(r"(?m)^KEYS watch\.sid\.dispatch: plugin/helper/lib/dispatch\.pm:29 builds \[.*" + re.escape(shown))
            edit(self.d, "plugin/helper/lib/dispatch.pm", "        " + planted, "        ts                 =>")
        edit(self.d, "plugin/helper/lib/lock.pm", "host => identity::host(),", "host => identity::host(), 'impl' => 1,")
        self.fails(r"(?m)^LOCK RECORD: lock\.pm's owner record is \[.*'impl'.*\], files\.json says ")

    def test_mod_dispatch_keys(self):
        edit(self.d, "plugin/hooks/lib/compact.ts", "v: 1, nonce: r.nonce,", "v: 1, planted: true, nonce: r.nonce,")
        edit(self.d, "plugin/hooks/lib/compact.ts", "{ handoff_ht: r.handoffHt }", "{ handoff: r.handoffHt }")
        self.fails(r"(?m)^KEYS watch\.sid\.dispatch: the mod's object at plugin/hooks/lib/compact\.ts:174 has \['v', 'planted', ",
                   r"(?m)^KEYS watch\.sid\.dispatch: the mod's object at plugin/hooks/lib/compact\.ts:174 spreads optional keys "
                   r"\['handoff', 'model'\], files\.json lists \['handoff_ht', 'model'\]$")

    def test_proc_field_regression_moves_the_anchor(self):
        """identity.pm:37 reads field 22 (bfaccb3); a return to the field-23 pattern ({18})
        makes read.proc's also anchor stale, so the contract text is revisited."""
        edit(self.d, "plugin/helper/lib/identity.pm", "(?: \\S+){17} (\\d+)/s", "(?: \\S+){18} (\\d+)/s")
        self.fails(r"(?m)^STALE SRC read read\.proc also 2: plugin/helper/lib/identity\.pm:38 ")

    def test_conditional_and_flattened_keys(self):
        """A key added in a conditional item must be listed as optional; a flattened hash or
        array is a difference; both in the Perl lists the tool reads."""
        cond = "        (defined $f{planted} ? (planted => $f{planted}) : ()),\n        (defined $f{handoff_ht}"
        edit(self.d, "plugin/helper/lib/dispatch.pm", "        (defined $f{handoff_ht}", cond)
        self.fails(r"(?m)^KEYS watch\.sid\.dispatch: plugin/helper/lib/dispatch\.pm:29 builds optional keys "
                   r"\['handoff_ht', 'model', 'planted'\] \(conditional items\), files\.json lists \['handoff_ht', 'model'\]$")
        edit(self.d, "plugin/helper/lib/dispatch.pm", cond, "        %planted,\n        (defined $f{handoff_ht}")
        self.fails(r"(?m)^KEYS watch\.sid\.dispatch: plugin/helper/lib/dispatch\.pm:29 builds \[.*'\?%planted'.*\]")
        edit(self.d, "plugin/helper/lib/orphans.pm", "done => jsonc::bool($done), after => $after",
             "done => jsonc::bool($done), after => $after, ($x ? (planted => 1) : ())")
        self.fails(r"(?m)^KEYS watch\.orphans\.fullscan: plugin/helper/lib/orphans\.pm:204 builds optional keys \['planted'\]")
        edit(self.d, "plugin/helper/lib/lock.pm", "host => identity::host(),", "host => identity::host(), ($x ? (impl => 1) : ()),")
        self.fails(r"(?m)^LOCK RECORD: lock\.pm's owner record is \[.*'\?\(impl\)'.*\]")

    def test_keys_spread_allows_a_named_item(self):
        edit(self.d, "plugin/helper/lib/dispatch.pm", "        (defined $f{handoff_ht}", "        %planted,\n        (defined $f{handoff_ht}")
        doc = self.doc()
        {x["id"]: x for x in doc["entries"]}["watch.sid.dispatch"]["keys"]["spread"] = ["%planted"]
        self.put(doc)
        code, out = run(["--check"], self.d)
        self.assertNotIn("KEYS watch.sid.dispatch", out)

    def test_keys_of_the_native_helper(self):
        """A key with `native` is the native helper's alone: its line there is checked, and it is optional."""
        doc = self.doc()
        live = {x["id"]: x for x in doc["entries"]}["root.sessions.live"]["keys"]["list"]
        own = next(k for k in live if k["key"] == "impl")
        self.assertIn("native", own)
        own["native"]["anchor"] = "no such line"
        live.append({"key": "x", "types": ["string"], "native": {"src": "native/src/lock.rs:1", "anchor": "//!"}})
        self.put(doc)
        self.fails(r"(?m)root\.sessions\.live.* keys impl native", r"(?m)^KEYS root\.sessions\.live: key x: `native` is ")

    def test_keys_building_form_and_open(self):
        """Without extract a listed key must be built in an anchor (not a nested key or a
        variable); `open` names the line that reads the old object back; a mod co-writer needs
        keys.mod."""
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["root.sessions.pin"]["keys"]["list"] += [{"key": "path", "types": ["string"], "optional": True},
                                                    {"key": "sid", "types": ["int"], "optional": True}]
        ent["watch.heal.count"]["keys"]["open"] = True
        ent["watch.sid.reconcile"]["keys"]["open"] = {"src": "plugin/helper/lib/reconcile.pm:65", "anchor": "$j->{v} = 1;"}
        del ent["watch.sid.dispatch"]["keys"]["mod"]
        self.put(doc)
        self.fails(r"(?m)^KEYS root\.sessions\.pin: key path is built in no keys anchor ",
                   r"(?m)^KEYS root\.sessions\.pin: key sid is built in no keys anchor ",
                   r"(?m)^ENTRY entry watch\.heal\.count: keys open is \{src, anchor\}",
                   r"(?m)^KEYS watch\.sid\.reconcile: keys open anchor '\$j->\{v\} = 1;' reads no old object ",
                   r"(?m)^KEYS watch\.sid\.dispatch: the mod co-writes this object \(co_writers\), so keys needs `mod`")

    def test_lock_sites_lock_src_and_write(self):
        """Each lock call is a lock entry's lock site with its wait and log; an entry under a
        lock entry names the line that takes it; a write method its anchor contradicts."""
        edit(self.d, "plugin/helper/lib/reconcile.pm", "sub { _run(\\%a, $n, $sid_dir) }, wait_ms => 300);",
             "sub { _run(\\%a, $n, $sid_dir) }, wait_ms => 900);")
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["watch.sid.boundaries"]["lock"] = "watch.sid.reconcile_lock"
        ent["watch.sid.reconcile"]["lock"] = None
        ent["watch.sid.dispatch"]["write"] = "atomic"
        self.put(doc)
        self.fails(r"(?m)^LOCK SITE watch\.sid\.reconcile_lock: plugin/helper/lib/reconcile\.pm:318 waits 900 ms with log True, "
                   r"files\.json says 300 ms with log True$",
                   r"(?m)^ENTRY watch\.sid\.boundaries: lock_src plugin/helper/lib/scope\.pm:48 is not one of "
                   r"watch\.sid\.reconcile_lock's lock_sites$",
                   r"(?m)^ENTRY watch\.sid\.reconcile: lock_src on an entry whose lock is not a lock entry$",
                   r"(?m)^WRITE watch\.sid\.dispatch: write 'atomic', but its anchors hold a excl call$")

    def test_write_src(self):
        """Every helper entry names a line that makes its write: a src or also anchor with a
        call of its write method, else write_src; a folder's is a call that makes it."""
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["watch.classic"]["write"] = "rdwr"
        del ent["watch.sid.queue_state"]["write_src"]
        ent["watch"]["write_src"] = {"src": "plugin/helper/lib/paths.pm:50", "anchor": '"$root/.watch"'}
        ent["repo.git_index"]["write_src"] = {"src": "plugin/helper/lib/skills/gitfacts.pm:63", "anchor": "git($top"}
        ent["watch.version"]["write_src"]["anchor"] = "planted anchor"
        ent["watch.mod"]["write_src"] = {"src": "plugin/helper/lib/rc.pm:148"}
        self.put(doc)
        self.fails(r"(?m)^WRITE watch\.classic: write_src anchor 'log::append\(\$path, \$row\)' holds no call of its write "
                   r"method$",
                   r"(?m)^WRITE watch\.sid\.queue_state: write 'atomic', but no src or also anchor holds a call of its write "
                   r"method: add write_src \{src, anchor\}, the line that makes the write$",
                   r"(?m)^WRITE watch: write_src anchor '\"\$root/\.watch\"' holds no call that makes the folder ",
                   r"(?m)^ENTRY entry repo\.git_index: write_src on an entry the helper does not write itself \(process "
                   r"'git', write 'foreign'\)$",
                   r"(?m)^STALE SRC entry watch\.version write_src: plugin/helper/cmd/smoke\.pl:\d+ does not hold "
                   r"'planted anchor'$",
                   r"(?m)^ENTRY entry watch\.mod: write_src is \{src, anchor\}$")

    def test_lock_record_types_and_mod_co_writer(self):
        """The lock record's key types are held to an object the same calls write; keys.mod
        needs a mod co-writer, and a mod co-writer needs keys.mod."""
        doc = self.doc()
        next(k for k in doc["lock_record"]["keys"] if k["key"] == "pid")["types"] = ["string"]
        next(k for k in doc["lock_record"]["keys"] if k["key"] == "ts")["types_as"] = "watch.sid.reconcile"
        del {x["id"]: x for x in doc["entries"]}["watch.sid.dispatch"]["co_writers"]
        self.put(doc)
        self.fails(r"(?m)^LOCK RECORD pid: types \['string'\], but root\.sessions\.live types it \['int'\]$",
                   r"(?m)^LOCK RECORD ts: types_as 'watch\.sid\.reconcile' is not row_envelope or an entry whose keys list ts$",
                   r"(?m)^KEYS watch\.sid\.dispatch: keys has `mod` but no co_writers item of process mod$")

    def test_unlisted_lock_call(self):
        t = read(self.d, "plugin/helper/lib/scope.pm")
        n = t.count("\n") + 1
        write(self.d, "plugin/helper/lib/scope.pm", t + "sub planted { lock::with(\"x.lock\", {}, sub { 1 }) }\n")
        self.fails(r"(?m)^LOCK SITE plugin/helper/lib/scope\.pm:{}: a lock call no lock entry's lock_sites lists: ".format(n))

    def test_pid_lstart_re_against_the_form(self):
        doc = self.doc()
        doc["lock_record"]["pid_lstart"]["re"] = "\\d+"
        doc["lock_record"]["pid_lstart"]["examples"] = ["1761051912"]
        self.put(doc)
        self.fails(r"(?m)^LOCK RECORD pid_lstart: re does not match 'Thu Jan 1 09:03:07 2026' \(the C-locale form\)$")
        doc["lock_record"]["pid_lstart"]["re"] = "[A-Z][a-z]{2} [A-Z][a-z]{2} \\d{1,2} \\d\\d:\\d\\d:\\d\\d \\d{4}|x"
        doc["lock_record"]["pid_lstart"]["examples"] = ["x"]
        self.put(doc)
        self.fails(r"(?m)^LOCK RECORD pid_lstart: identity::lstart_epoch does not read 'x', which re takes$")

    def test_repeats_and_layouts_need_their_lines(self):
        doc = self.doc()
        doc["row_envelope"]["repeats"][0]["anchor"] = "planted anchor"
        doc["row_envelope"]["repeats"].append(dict(doc["row_envelope"]["repeats"][1], key="planted"))
        doc["row_envelope"]["layouts"] = doc["row_envelope"]["layouts"][:1]
        self.put(doc)
        self.fails(r"(?m)^STALE SRC row_envelope repeat copy writer: ",
                   r"(?m)^ENVELOPE repeats \{.*'key': 'planted'.*\}: needs ev, an envelope key, ",
                   r"(?m)^ENVELOPE layouts: needs the two layouts log-row and watch-row$")

    def test_seam_writer_shape(self):
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["root.sessions.live"]["seam_writers"][0]["env"] = "STORE_TEST_PLANTED"
        ent["root.sessions.live"]["seam_writers"][0]["write"] = "excl"
        ent["root.sessions.live"]["writers"].append("hook SessionEnd")
        self.put(doc)
        self.fails(r"(?m)^ENTRY entry root\.sessions\.live: seam writer hook SessionEnd is a production writer with the "
                   r"entry's own write excl ",
                   r"(?m)^ENTRY entry root\.sessions\.live: seam writer hook SessionEnd: STORE_TEST_PLANTED is not named "
                   r"within 30 lines above plugin/helper/lib/orphans\.pm:57$")

    def test_keys_need_an_anchor(self):
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["root.sessions.pin"]["keys"]["also"] = [a for a in ent["root.sessions.pin"]["keys"]["also"]
                                                    if "worktree" not in a["anchor"]]
        self.put(doc)
        self.fails(r"(?m)^KEYS root\.sessions\.pin: key worktree is built in no keys anchor \(src or also: ")

    def test_keys_shape_and_also(self):
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["watch.heal.count"]["keys"]["list"][0]["types"] = ["integer"]
        ent["watch.sid.reconcile"]["keys"]["also"][0]["anchor"] = "planted anchor"
        ent["watch.sid"]["also"][0]["anchor"] = "planted anchor"
        self.put(doc)
        self.fails(r"(?m)^ENTRY entry watch\.heal\.count: keys item .*'integer'.* needs key and types ",
                   r"(?m)^STALE SRC entry watch\.sid\.reconcile keys also 1: plugin/helper/lib/reconcile\.pm:\d+ does not hold ",
                   r"(?m)^STALE SRC entry watch\.sid also 1: plugin/helper/lib/dispatch\.pm:\d+ does not hold ")


MANIFEST = "$ROOT/repo/LAB-1/evidence/2026-10-01_10-00-00_11111111_old/MANIFEST.tsv"
LINEAGE = "$ROOT/.sessions/$SID.lineage.json"
STAGE = "$HOME/.claude/handoffs/repo/w/.staging/70707070-ce6e4757"
LAUNCH = "$TMP/rt/L-0123456789abcdef"
C_NOTE = {"v": 1, "route": "bg", "state": "armed", "sid": SID, "nonce": "aabbccddeeff0011", "from": "2.1.311",
          "to": "2.1.312", "at": 1, "exiting_at": None, "continue": True, "launch_token": None, "job_short": "job1",
          "load_id": None}


class WritersRootsAndSeams(unittest.TestCase):
    """0.1.11's own write methods per writer (writes_by), the roots a flag or the environment
    gives (config folder and a linked settings file, stage, launch and runtime folder, the
    plugin's own data folder, a drive-form root under MSYS, the library list, the legacy roots),
    the seams, and the restart and resume files: what the Perl writes passes, and a stray
    write a port could make fails."""

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="contract-files-")
        self.addCleanup(shutil.rmtree, self.tmp)
        self.recs = Records(os.path.join(self.tmp, "golden"))

    def check(self):
        return run(["--check", "--records", self.recs.root], REPO)

    def passes(self):
        code, out = self.check()
        self.assertEqual(code, 0, out)

    def fails(self, *want):
        code, out = self.check()
        self.assertEqual(code, 1, out)
        for w in want:
            self.assertRegex(out, w)
        return out

    def obj(self, path, o, **kw):
        return dict(entry(path, sha=self.recs.blob(json.dumps(o).encode()), **kw))

    def test_prune_rewrites_a_manifest_its_own_way(self):
        """prune.pm:353 rewrites MANIFEST.tsv by write_replace (a new inode) with the old file's
        mode; publish never rewrites it (excl); prune writing in place or changing its mode fails."""
        a, b = self.recs.blob(b"h\n"), self.recs.blob(b"h\npruned\n")
        self.recs.add(["prune", "--apply"], pre=[entry(MANIFEST, sha=a, ino=4, mode="0640")],
                      changed=[entry(MANIFEST, sha=b, ino=5, mode="0640")])
        self.passes()
        self.recs.add(["publish"], pre=[entry(MANIFEST, sha=a, ino=4)], changed=[entry(MANIFEST, sha=b, ino=5)])
        self.recs.add(["prune", "--apply"], pre=[entry(MANIFEST, sha=a, ino=4)], changed=[entry(MANIFEST, sha=b, ino=4)])
        self.recs.add(["prune", "--apply"], pre=[entry(MANIFEST, sha=a, ino=4, mode="0640")],
                      changed=[entry(MANIFEST, sha=b, ino=6, mode="0600")])
        self.fails(r"(?m)^WRITE root\.evidence\.manifest: publish wrote \S+ \(new inode\): a file that was there; an excl ",
                   r"(?m)^WRITE root\.evidence\.manifest: prune wrote \S+ \(same inode\): new content in the same inode",
                   r"(?m)^MODE root\.evidence\.manifest: prune wrote \S+ with mode 0600 \(T-01#1/4/1\); it keeps the old "
                   r"file's 0640$")

    def test_prune_makes_no_folder(self):
        """prune's only write is that rewrite, which makes no folder: a prune that makes a
        bucket or a disposable day folder fails."""
        self.recs.add(["prune", "--apply"], changed=[entry("$ROOT/repo", "dir", "0700"), entry("$DISP/2026-10-01", "dir", "0700")])
        self.fails(r"(?m)^WRITER root\.bucket: prune wrote \$ROOT/repo \(T-01#1/1/1\), not in its writers$",
                   r"(?m)^WRITER disp\.day: prune wrote \$DISP/2026-10-01 ")

    def test_writer_order_pin_sorted_session_start_listed(self):
        """pin's lineage file is a sorted hash (session_cmds.pm:200), SessionStart's a listed
        jsonc::obj: each is held to its own order."""
        srt = {"lineage_reason": "handoff-resume", "previous_session_id": "x"}
        lst = {"previous_session_id": "x", "lineage_reason": "fork"}
        self.recs.add(["pin", "--sid", "$SID"], changed=[self.obj(LINEAGE, srt)])
        self.recs.add(["hook", "SessionStart"], changed=[self.obj(LINEAGE, lst)])
        self.passes()
        self.recs.add(["pin", "--sid", "$SID"], changed=[self.obj(LINEAGE, lst)])
        self.recs.add(["hook", "SessionStart"], changed=[self.obj(LINEAGE, srt)])
        self.fails(r"(?m)^ORDER root\.sessions\.lineage: pin wrote \S+ with keys \['previous_session_id', 'lineage_reason'\], "
                   r"files\.json says sorted ",
                   r"(?m)^ORDER root\.sessions\.lineage: hook SessionStart wrote \S+ with keys in the order "
                   r"\['lineage_reason', 'previous_session_id'\], files\.json lists ")

    def test_writer_order_stop_v_first_sorted_post_compact_listed(self):
        """The rulings health state: PostCompact writes keys.list's order (rulingshealth.pm:808,
        listed); a Stop's rewrite (rulingshealth.pm:1081) writes v first, then the other keys
        sorted (v-first-sorted): each is held to its own order, and plain sorted keys (v not
        first) fail the Stop's."""
        health = "$WATCH/$SID/rulings/health.json"
        lst = {"v": 1, "sid": SID, "gen": "g1", "at": "2026-10-21T14:05:12+03:00", "retired": 0, "risk": ["L-1"],
               "risk_full": [], "a30_done": False, "a30_stops": 0, "offset": 120, "scanned_ino": "16777220:42",
               "last_person_at": None, "restated": []}
        vfs = {"v": 1}
        vfs.update((k, dict(lst, a30_done=1, a30_stops=1)[k]) for k in sorted(lst) if k != "v")
        self.assertNotEqual(list(vfs), list(lst))
        self.recs.add(["hook", "PostCompact"], changed=[self.obj(health, lst)])
        self.recs.add(["hook", "Stop"], changed=[self.obj(health, vfs)])
        self.passes()
        self.recs.add(["hook", "Stop"], changed=[self.obj(health, lst)])
        self.recs.add(["hook", "PostCompact"], changed=[self.obj(health, vfs)])
        self.fails(r"(?m)^ORDER watch\.sid\.rulings\.health: hook Stop wrote \S+ with keys \['v', 'sid', 'gen', "
                   r".*\], files\.json says v first, then the other keys sorted ",
                   r"(?m)^ORDER watch\.sid\.rulings\.health: hook PostCompact wrote \S+ with keys in the order "
                   r"\['v', 'a30_done', .*\], files\.json lists ")

    def test_writer_order_v_first_sorted_is_not_sorted(self):
        """A Stop's rewrite with every key sorted (v among them, not first) fails v-first-sorted,
        as does one with v first and the rest out of order."""
        health = "$WATCH/$SID/rulings/health.json"
        rest = {"a30_done": 1, "a30_stops": 1, "at": "2026-10-21T14:05:12+03:00", "gen": "g1", "last_person_at": None,
                "offset": 120, "restated": [], "retired": 0, "risk": [], "risk_full": [], "scanned_ino": None, "sid": SID}
        srt = dict(rest, v=1)
        srt = {k: srt[k] for k in sorted(srt)}
        self.assertNotEqual(list(srt)[0], "v")
        self.recs.add(["hook", "Stop"], changed=[self.obj(health, srt)])
        self.fails(r"(?m)^ORDER watch\.sid\.rulings\.health: hook Stop wrote \S+ with keys \['a30_done', 'a30_stops', "
                   r".*\], files\.json says v first, then the other keys sorted ")
        self.setUp()
        swapped = {"v": 1, "a30_stops": 1, "a30_done": 1}
        swapped.update((k, rest[k]) for k in rest if k not in swapped)
        self.recs.add(["hook", "Stop"], changed=[self.obj(health, swapped)])
        self.fails(r"(?m)^ORDER watch\.sid\.rulings\.health: hook Stop wrote \S+ with keys \['v', 'a30_stops', 'a30_done', "
                   r".*\], files\.json says v first, then the other keys sorted ")

    LOAD = "$ROOT/.sessions/loads/1790420712_4242-1790420702_0.1.0_0a1b2c3d.json"
    DROP = "$ROOT/.sessions/loads-drop/1792580712-38073"

    def moved_aside(self, rec_ino=11, dir_ino=10):
        """plugver.pm:287 renames loads/ aside (the folder and its records keep their inodes),
        then makes a new loads/; rec_ino and dir_ino are what the record and folder have after."""
        b = self.recs.blob(b'{"v":1,"n":"a"}\n')
        rec = dict(entry(self.LOAD, sha=b, ino=11), size=16)
        name = self.LOAD.rpartition("/")[2]
        self.recs.add(["hook", "SessionStart"],
                      pre=[entry("$ROOT/.sessions/loads", "dir", "0700", ino=10), rec],
                      changed=[entry("$ROOT/.sessions/loads", "dir", "0700", ino=20),
                               entry("$ROOT/.sessions/loads-drop", "dir", "0700", ino=21),
                               entry(self.DROP, "dir", "0700", ino=dir_ino),
                               dict(entry(self.DROP + "/" + name, sha=b, ino=rec_ino), size=16)],
                      removed=[self.LOAD])

    def test_a_move_keeps_its_sources_inode(self):
        """`move` (plugver.pm:287, :289, :337; restart.pm:834; resumeblock.pm:179): 0.1.11 moves
        a load record, the loads folder, the claimed carry note and the armed resume record by
        one rename. The rename keeps the inode; a port that copies the file, sets its source's
        mtime and unlinks the source (a new inode) fails, as does a new folder in place of the
        renamed one."""
        self.moved_aside()
        self.passes()
        self.moved_aside(rec_ino=99)
        self.fails(r"(?m)^WRITE root\.sessions\.loads_drop\.record: hook SessionStart wrote \$ROOT/\.sessions/loads-drop/"
                   r"1792580712-38073/\S+ \(T-01#1/2/1\): a new inode with the bytes and mode of another pre-state file; "
                   r"its `move` is one rename")

    def test_a_moved_folder_keeps_its_inode(self):
        self.moved_aside(dir_ino=98)
        self.fails(r"(?m)^WRITE root\.sessions\.loads_drop\.move: hook SessionStart wrote \$ROOT/\.sessions/loads-drop/"
                   r"1792580712-38073 \(T-01#1/1/1\): a new inode with no pre-state folder's inode")

    def test_a_drain_moves_a_record_back_by_one_rename(self):
        """plugver.pm:337: a drained record goes back to loads/ by one rename; a copy fails."""
        b = self.recs.blob(b'{"v":1,"n":"b"}\n')
        src = self.DROP + "/" + self.LOAD.rpartition("/")[2]
        for ino in (31, 32):
            self.recs.add(["hook", "SessionStart"], pre=[dict(entry(src, sha=b, ino=31), size=16)],
                          changed=[dict(entry(self.LOAD, sha=b, ino=ino), size=16)], removed=[src])
        self.fails(r"(?m)^WRITE root\.sessions\.loads: hook SessionStart wrote \S+ \(T-01#1/2/1\): a new inode")

    def test_the_same_bytes_beside_a_source_that_stays_is_no_move(self):
        """A fresh load record whose bytes another record keeps (one process start written under
        a second handoff root, CACHE-05-shim#208/9) is an excl write, not a move."""
        o = {"v": 1, "plugin_version": "0.1.0", "plugin_root": "/p", "scope": "x", "host": "h", "session_id": SID,
             "source": "startup", "ts": "2026-10-21T14:05:12+03:00"}
        b = self.recs.blob(json.dumps(o).encode())
        other = self.LOAD.replace("0a1b2c3d", "0a1b2c3e")
        self.recs.add(["hook", "SessionStart"], pre=[dict(entry(other, sha=b, ino=41), size=40)],
                      changed=[dict(entry(self.LOAD, sha=b, ino=42), size=40)])
        self.passes()

    def test_migrate_links_never_over_a_path(self):
        """migrate's copies are linked into place (util::copy_new): one over an existing pin fails."""
        a = self.recs.blob(b'{"a":1}')
        self.recs.add(["migrate", "--apply"], pre=[entry("$ROOT/.sessions/$SID.json", ino=3)],
                      changed=[entry("$ROOT/.sessions/$SID.json", sha=a, ino=9)])
        self.fails(r"(?m)^WRITE root\.sessions\.pin: migrate wrote \S+ \(new inode\): new content at a path that was there; "
                   r"a link write never replaces ")

    def test_config_folder_and_linked_settings(self):
        """settings rewrites <config folder>/settings.json (CLAUDE_CONFIG_DIR, else
        <home>/.claude) or a link's target, keeping its mode, with backups beside it; a write to
        another folder, a new settings file or a changed mode fails."""
        old, new = self.recs.blob(b"{}"), self.recs.blob(b'{"a":1}')
        cfg = "$HOME/.claude/settings.json"
        self.recs.add(["settings", "set", "a=1", "--apply"], pre=[entry(cfg, sha=old, ino=2, mode="0644")],
                      changed=[entry(cfg, sha=new, ino=3, mode="0644"),
                               entry("$HOME/.claude/settings.json." + BRAND + "-2026-11-08_12-00-00-2.bak")])
        link = {"path": cfg, "kind": "link", "mode": "0755", "target": "$TMP/real/settings.json", "ino": 7, "dev": 1}
        self.recs.add(["settings", "set", "a=1", "--apply"],
                      pre=[link, entry("$TMP/real/settings.json", sha=old, ino=4, mode="0640")],
                      changed=[entry("$TMP/real/settings.json", sha=new, ino=5, mode="0640")])
        self.recs.add(["settings", "set", "a=1", "--apply"], env={"CLAUDE_CONFIG_DIR": "$TMP/cfg"},
                      pre=[entry("$TMP/cfg/settings.json", sha=old, ino=2)],
                      changed=[entry("$TMP/cfg/settings.json", sha=new, ino=3)])
        self.passes()
        self.recs.add(["settings", "set", "a=1", "--apply"], env={"CLAUDE_CONFIG_DIR": "$TMP/cfg"},
                      pre=[entry(cfg, sha=old, ino=2)], changed=[entry(cfg, sha=new, ino=3)])
        self.recs.add(["settings", "set", "a=1", "--apply"], changed=[entry("$TMP/real/settings.json", sha=new, ino=5)])
        self.recs.add(["settings", "set", "a=1", "--apply"], changed=[entry(cfg, sha=new, ino=5)])
        self.recs.add(["settings", "set", "a=1", "--apply"], pre=[entry(cfg, sha=old, ino=2, mode="0644")],
                      changed=[entry(cfg, sha=new, ino=3, mode="0600"), entry("$HOME/.claude/settings.json.bak")])
        self.fails(r"(?m)^UNMATCHED file \$HOME/\.claude/settings\.json: wrote by settings \(T-01#1/4/1\)$",
                   r"(?m)^UNMATCHED file \$TMP/real/settings\.json: wrote by settings \(T-01#1/5/1\)$",
                   r"(?m)^MODE config\.settings: settings wrote \S+, a path it only rewrites and never makes \(T-01#1/6/1\)$",
                   r"(?m)^MODE config\.settings: settings wrote \S+ with mode 0600 \(T-01#1/7/1\); it keeps the old file's 0644$",
                   r"(?m)^UNMATCHED file \$HOME/\.claude/settings\.json\.bak: ")

    def test_settings_race_seam_writes_in_place(self):
        """STORE_TEST_SETTINGS_RACE writes over the file in place (the same inode) in test mode;
        the same write without the seam is no atomic rewrite."""
        old, new = self.recs.blob(b"{}"), self.recs.blob(b"x")
        cfg = "$HOME/.claude/settings.json"
        self.recs.add(["settings", "set", "a=1", "--apply"], env={"STORE_TEST_MODE": "1", "STORE_TEST_SETTINGS_RACE": "x"},
                      pre=[entry(cfg, sha=old, ino=2)], changed=[entry(cfg, sha=new, ino=2)])
        self.passes()
        self.recs.add(["settings", "set", "a=1", "--apply"], pre=[entry(cfg, sha=old, ino=2)],
                      changed=[entry(cfg, sha=new, ino=2)])
        self.fails(r"(?m)^WRITE config\.settings: settings wrote \S+ \(same inode\): new content in the same inode")

    def test_stage_files_under_the_stage_flag_only(self):
        """evidence, publish and stamp write their stage's own files under --stage (a stage
        begun in the legacy root stays there); the legacy root is no handoff root for anything
        else, and only stamp writes stamps.log there."""
        att, st = self.recs.blob(b"2026-10-21T14:05:12+0300\n"), self.recs.blob(b"t\ts\n")
        self.recs.add(["publish", "--stage", STAGE, "--slug", "w"],
                      changed=[entry(STAGE + "/attempts.log", sha=att), entry(STAGE + "/published")])
        self.recs.add(["stamp", "--stage", STAGE], changed=[entry(STAGE + "/stamps.log", sha=st)])
        self.passes()
        self.recs.add(["publish", "--stage", STAGE, "--slug", "w"],
                      changed=[entry("$HOME/.claude/handoffs/repo/w/2026-10-21_14-05-12_11111111_w.md"),
                               entry(STAGE + "/stamps.log", sha=st)])
        self.recs.add(["publish", "--slug", "w"], changed=[entry("$TMP/st/repo/w/.staging/70707070-ce6e4757/published")])
        # the legacy root holds only the files migrate copies (a seam may append to one)
        self.fails(r"(?m)^WRITER legacy\.copy_source: publish wrote \$HOME/\.claude/handoffs/repo/w/2026-10-21_14-05-12_11111111_w"
                   r"\.md \(T-01#1/3/1\), not in its writers",
                   r"(?m)^WRITER stage\.stamps: publish wrote \S+stamps\.log \(T-01#1/3/1\), not in its writers$",
                   r"(?m)^UNMATCHED file \$TMP/st/repo/w/\.staging/70707070-ce6e4757/published: wrote by publish "
                   r"\(T-01#1/4/1\)$")

    def test_launch_folder_and_refusals(self):
        """restart binds --launch (sid, restart.note) and removes the launcher's last-refusal
        files in its parent; another file there, a removal without --launch or by another
        subcommand fails."""
        self.recs.add(["restart", "arm", "--launch", LAUNCH], changed=[entry(LAUNCH + "/sid"), entry(LAUNCH + "/restart.note")])
        self.recs.add(["restart", "claim", "--launch", LAUNCH], pre=[entry("$TMP/rt/last-refusal-0123456789abcdef")],
                      removed=["$TMP/rt/last-refusal-0123456789abcdef"])
        self.passes()
        self.recs.add(["restart", "arm", "--launch", LAUNCH], changed=[entry(LAUNCH + "/launcher.json")])
        self.recs.add(["restart", "claim"], pre=[entry("$TMP/rt/last-refusal-0123456789abcdef")],
                      removed=["$TMP/rt/last-refusal-0123456789abcdef"])
        self.recs.add(["status", "--launch", LAUNCH], pre=[entry("$TMP/rt/last-refusal-0123456789abcdef")],
                      removed=["$TMP/rt/last-refusal-0123456789abcdef"])
        self.fails(r"(?m)^UNMATCHED file \S+/launcher\.json: wrote by restart ",
                   r"(?m)^UNMATCHED file \$TMP/rt/last-refusal-0123456789abcdef: removed by restart \(T-01#1/4/1\)$",
                   r"(?m)^REMOVER launch_runtime\.refusal: status removed \S+ \(T-01#1/5/1\), not in its removers$")

    def test_restart_and_resume_files(self):
        """The carry note (restart, ident), the respawn's files, a resume arm's rename and
        Stop's settle pass; an unlisted key, or a helper writing the mod's pending record, fails."""
        rp, ra = "$WATCH/$SID/resume-pending.json", "$WATCH/$SID/resume-armed.json"
        mod = self.recs.blob(b'{"nonce":"n","session_id":"s","state":"pending","v":1}\n')
        settled = {"v": 1, "state": "settled", "session_id": SID, "nonce": "ab0c0004", "resume": "undelivered",
                   "ts": "2026-10-21T14:05:12+03:00"}
        self.recs.add(["restart", "arm", "--sid", "$SID"], changed=[self.obj("$WATCH/$SID/restart.json", C_NOTE)])
        self.recs.add(["ident", "--sid", "$SID"], changed=[self.obj("$WATCH/$SID/restart.json", dict(C_NOTE, state="reported"))])
        self.recs.add(["restart", "respawn"], changed=[
            self.obj("$WATCH/$SID/restart-respawn.pid", {"nonce": "n", "pid": 12, "lstart": "Tue Oct 21 14:05:12 2026"}),
            self.obj("$WATCH/$SID/restart-respawn.json", {"nonce": "n", "rc": 0, "code": "ok", "at": 1}),
            entry("$WATCH/$SID/restart-respawn.out")])
        self.recs.add(["hook", "SessionStart"], pre=[dict(entry(rp, sha=mod, ino=5, mode="0644"), size=56),
                                                     dict(entry(ra, sha=mod, ino=4, mode="0644"), size=56)],
                      changed=[dict(entry(ra, sha=mod, ino=5, mode="0644"), size=56)], removed=[rp])
        self.recs.add(["hook", "Stop"], changed=[self.obj(ra, settled)])
        self.passes()
        self.recs.add(["restart", "arm", "--sid", "$SID"], changed=[self.obj("$WATCH/$SID/restart.json", dict(C_NOTE, pid=1))])
        self.recs.add(["hook", "Stop"], changed=[entry(rp)])
        self.recs.add(["hook", "SessionStart"], pre=[dict(entry(ra, sha=mod, ino=4, mode="0644"), size=56)],
                      changed=[dict(entry(ra, sha=mod, ino=6, mode="0644"), size=56)])
        self.fails(r"(?m)^KEYS watch\.sid\.restart_note: restart wrote \S+ with key pid, which files\.json does not list ",
                   r"(?m)^WRITER watch\.sid\.resume_pending: hook Stop wrote \S+ \(T-01#1/7/1\), not in its writers$",
                   r"(?m)^MODE watch\.sid\.resume_armed: hook SessionStart wrote \S+ with mode 0644 \(T-01#1/8/1\), the entry says "
                   r"0600$")

    def test_own_plugin_data_folder_only(self):
        """last-version goes to this plugin's own folder in plugins/data (own_data_dir), never
        into another plugin's CLAUDE_PLUGIN_DATA, and nowhere for another shape of it."""
        env = {"CLAUDE_PLUGIN_DATA": "$TMP/cfg/plugins/data/codex-openai"}
        self.recs.add(["hook", "SessionStart"], env=env, changed=[
            entry("$TMP/cfg/plugins/data/" + BRAND + "-inline", "dir", "0700"),
            entry("$TMP/cfg/plugins/data/" + BRAND + "-inline/last-version")])
        self.passes()
        self.recs.add(["hook", "SessionStart"], env=env, changed=[entry("$TMP/cfg/plugins/data/codex-openai/last-version")])
        self.recs.add(["hook", "SessionStart"], env={"CLAUDE_PLUGIN_DATA": "$TMP/pd/" + BRAND + "-inline"},
                      changed=[entry("$TMP/pd/" + BRAND + "-inline/last-version")])
        self.fails(r"(?m)^UNMATCHED file \$TMP/cfg/plugins/data/codex-openai/last-version: ",
                   r"(?m)^UNMATCHED file \$TMP/pd/" + re.escape(BRAND) + r"-inline/last-version: ")

    def test_drive_form_root_under_msys(self):
        """A drive-form handoff root (C:\\h) is a root under MSYS perl only: at
        <cygdrive prefix>/c/h through Cygwin::win_to_posix_path, at <STORE_TEST_CYGDRIVE>/c/h
        with that stand-in, none with STORE_TEST_NO_CYGWIN; elsewhere it is refused."""
        once = "/.watch/$SID/once/test_mode"
        base = {"STORE_TEST_MODE": "1", "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT": "C:\\h"}
        self.recs.add(["status", "--sid", "$SID"], env=dict(base, STORE_TEST_OS="msys"),
                      changed=[entry("$TMP/cyg/c/h", "dir", "0700"), entry("$TMP/cyg/c/h" + once)])
        self.recs.add(["status", "--sid", "$SID"], env=dict(base, STORE_TEST_OS="msys", STORE_TEST_NO_CYGWIN="1",
                                                             STORE_TEST_CYGDRIVE="$TMP/cyg2"),
                      changed=[entry("$TMP/cyg2/c/h" + once)])
        self.passes()
        self.recs.add(["status", "--sid", "$SID"], env=dict(base, STORE_TEST_OS="linux"), changed=[entry("$TMP/cyg/c/h" + once)])
        self.recs.add(["status", "--sid", "$SID"], env=dict(base, STORE_TEST_OS="msys", STORE_TEST_NO_CYGWIN="1"),
                      changed=[entry("$TMP/cyg/c/h" + once)])
        self.recs.add(["status", "--sid", "$SID"], env=dict(base, STORE_TEST_OS="msys", STORE_TEST_CYGDRIVE="$TMP/cyg2"),
                      changed=[entry("$TMP/cyg/c/h" + once)])
        self.recs.add(["status", "--sid", "$SID"], env=dict(base, STORE_TEST_OS="msys"), changed=[entry("$TMP/cyg/c/x" + once)])
        # linux, no sub, and another stand-in: the same path unmatched three times
        self.fails(r"(?m)^UNMATCHED file \$TMP/cyg/c/h/\.watch/\$SID/once/test_mode: wrote by status \(T-01#1/3/1\) \[x3\]$",
                   r"(?m)^UNMATCHED file \$TMP/cyg/c/x/\.watch/\$SID/once/test_mode: ")

    def test_pid_lstart_of_the_seam_is_the_cases(self):
        """A pid_lstart that is the call's STORE_TEST_CLAUDE_PID text (with its pid) is the
        case's own text; any other off-form text fails."""
        p, txt = "$WATCH/$SID/classic-alive.json", "Thu Jan  1 00:00:00 2004"
        env = {"STORE_TEST_MODE": "1", "STORE_TEST_CLAUDE_PID": "4194410:" + txt}
        good = {"pid": 4194410, "pid_lstart": txt, "source": "startup", "ts": "2026-10-21T14:05:12+03:00"}
        self.recs.add(["hook", "SessionStart"], env=env, changed=[self.obj(p, good)])
        self.passes()
        self.recs.add(["hook", "SessionStart"], env=env, changed=[self.obj(p, dict(good, pid=1))])
        self.recs.add(["hook", "SessionStart"], changed=[self.obj(p, good)])
        out = self.fails(r"(?m)^KEYS watch\.sid\.alive: hook SessionStart wrote \S+ whose pid_lstart 'Thu Jan  1 00:00:00 2004' "
                         r"is not in the lock_record pid_lstart form \(T-01#1/2/1\) \[x2\]$")
        self.assertNotIn("(T-01#1/1/1)", out)

    def test_library_list_and_legacy_copy_seam(self):
        """STORE_TEST_INC_OUT's file in test mode, and migrate's STORE_TEST_COPY_GROW_AFTER append
        to a legacy file it copies (its mode kept); without test mode or the seam they fail."""
        inc = {"STORE_TEST_MODE": "1", "STORE_TEST_INC_OUT": "$TMP/inc.txt"}
        src = "$HOME/.claude/trash-staging/2026-10-04/c-evidence/grow.bin"
        grow = {"STORE_TEST_MODE": "1", "STORE_TEST_COPY_GROW_AFTER": "0"}
        a, b = self.recs.blob(b"x"), self.recs.blob(b"xmore\n")
        self.recs.add(["usage", "--sid", "$SID"], env=inc, changed=[entry("$TMP/inc.txt")])
        self.recs.add(["migrate", "--apply"], env=grow, pre=[entry(src, sha=a, ino=3, mode="0640")],
                      changed=[entry(src, sha=b, ino=3, mode="0640")])
        self.passes()
        self.recs.add(["usage", "--sid", "$SID"], env={"STORE_TEST_INC_OUT": "$TMP/inc.txt"}, changed=[entry("$TMP/inc.txt")])
        self.recs.add(["migrate", "--apply"], pre=[entry(src, sha=a, ino=3, mode="0640")],
                      changed=[entry(src, sha=b, ino=3, mode="0640")])
        self.fails(r"(?m)^UNMATCHED file \$TMP/inc\.txt: wrote by usage \(T-01#1/3/1\)$",
                   r"(?m)^WRITER legacy\.copy_source: migrate wrote \S+grow\.bin \(T-01#1/4/1\), not in its writers$")

    def test_perl_module_list(self):
        """STORE_TEST_PERL_INC_OUT's file (main.pl's END, HOOK-LAZY-02) in test mode, by a hook,
        the meter and a hook call with an event cmd/hook.pl does not handle (`hook <other
        event>`); without test mode, from a relative value, with another mode or by a writer
        the entry does not list, it fails."""
        env = {"STORE_TEST_MODE": "1", "STORE_TEST_PERL_INC_OUT": "$TMP/perl-inc/A-Stop.txt"}
        line = self.recs.blob(b"Carp.pm Config.pm Cwd.pm POSIX.pm strict.pm warnings.pm\n")
        f = entry("$TMP/perl-inc/A-Stop.txt", sha=line)
        self.recs.add(["hook", "Stop"], env=env, changed=[f])
        self.recs.add(["hook", "UserPromptSubmit"], env=env, changed=[f])   # a hook verb since 0.1.20
        self.recs.add(["hook", "Notification"], env=env, changed=[f])
        self.recs.add(["cache", "--stdin", "--bar"], env=env, changed=[f])
        self.passes()
        self.recs.add(["hook", "Stop"], env={"STORE_TEST_PERL_INC_OUT": "$TMP/perl-inc/A-Stop.txt"}, changed=[f])
        self.recs.add(["hook", "Stop"], env={"STORE_TEST_MODE": "1", "STORE_TEST_PERL_INC_OUT": "perl-inc/B-Stop.txt"},
                      changed=[entry("$TMP/perl-inc/B-Stop.txt", sha=line)])
        self.recs.add(["hook", "Stop"], env=env, changed=[entry("$TMP/perl-inc/A-Stop.txt", sha=line, mode="0644")])
        self.recs.add(["usage", "--sid", "$SID"], env=env, changed=[f])
        self.fails(r"(?m)^UNMATCHED file \$TMP/perl-inc/A-Stop\.txt: wrote by hook Stop \(T-01#1/5/1\)$",
                   r"(?m)^UNMATCHED file \$TMP/perl-inc/B-Stop\.txt: wrote by hook Stop \(T-01#1/6/1\)$",
                   r"(?m)^MODE perl_inc_out: hook Stop wrote \$TMP/perl-inc/A-Stop\.txt with mode 0644 \(T-01#1/7/1\), the entry "
                   r"says 0600$",
                   r"(?m)^WRITER perl_inc_out: usage wrote \$TMP/perl-inc/A-Stop\.txt \(T-01#1/8/1\), not in its writers$")

    def test_trial_shadows_and_example_queue(self):
        """trial-save's shadow copies under the trial folder, and the example queue program's
        files in AT-QK-01 only; another writer or another case fails."""
        old = "$HOME/.cache/" + BRAND + "-trial/old/work/LAB-42/2026-10-27_10-00-00_11111111_handoff.old-handoff.txt"
        qk = "AT-QK-01 (0.1.6 queue contract: queue check, the example program, the reason cap)"
        self.recs.add(["trial-save", "--sid", "$SID"], changed=[
            entry("$HOME/.cache/" + BRAND + "-trial/old", "dir", "0700"),
            entry("$HOME/.cache/" + BRAND + "-trial/old/work", "dir", "0700"),
            entry("$HOME/.cache/" + BRAND + "-trial/old/work/LAB-42", "dir", "0700"), entry(old)])
        self.recs.add(["queue-add", "--sid", "$SID"], case=qk, changed=[
            entry("$TMP/qd", "dir", "0700"), entry("$TMP/qd/$SID", "dir", "0700"), entry("$TMP/qd/$SID/ck-6191eb88aa73.json")])
        self.passes()
        self.recs.add(["trial-measure", "--sid", "$SID"], changed=[entry(old)])
        self.recs.add(["queue-add", "--sid", "$SID"], changed=[entry("$TMP/qd/$SID/ck-6191eb88aa73.json")])
        self.fails(r"(?m)^WRITER trial\.old: trial-measure wrote \S+ \(T-01#1/3/1\), not in its writers$",
                   r"(?m)^UNMATCHED file \$TMP/qd/\$SID/ck-6191eb88aa73\.json: wrote by queue-add \(T-01#1/4/1\)$")


class PlantedWritersRoots(unittest.TestCase):
    """Faults planted in writes_by, the brand token, a seam item and the folder writers."""

    def setUp(self):
        tmp = tempfile.mkdtemp(prefix="contract-files-")
        self.addCleanup(shutil.rmtree, tmp)
        self.d = copy_parts(tmp)

    def fails(self, *want):
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 1, out)
        for w in want:
            self.assertRegex(out, w)
        return out

    def doc(self):
        return json.loads(read(self.d, CF.CONTRACT))

    def put(self, doc):
        write(self.d, CF.CONTRACT, CF.write_form(doc))

    def test_move_shape_and_source(self):
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["watch.sid.restart_claimed"]["move"] = [{"src": "plugin/helper/lib/restart.pm:834",
                                                    "anchor": "if (rename(carry_path($d), \"$d/restart.claimed-$id.json\")) {",
                                                    "why": "x"}]
        ent["root.sessions.loads_drop.record"]["move"] = [{"src": "plugin/helper/lib/plugver.pm:286",
                                                          "anchor": "my $aside = drop_dir() . '/' . int($now) . \"-$$\";"}]
        ent["watch.sid.resume_armed"]["move"] = []
        self.put(doc)
        self.fails(r"(?m)^ENTRY entry watch\.sid\.restart_claimed: move\[0\] is \{src, anchor\}$",
                   r"(?m)^ENTRY entry root\.sessions\.loads_drop\.record: move\[0\] anchor .* holds no rename\( call$",
                   r"(?m)^ENTRY entry watch\.sid\.resume_armed: move must be a non-empty list")

    def test_writes_by_shape_and_source(self):
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["root.evidence.manifest"]["writes_by"][0]["write"] = "append"
        ent["disp.evidence.manifest"]["writes_by"][0]["writer"] = "verify"
        lin = [x for x in ent["root.sessions.lineage"]["writes_by"] if x["writer"] == "pin"][0]
        lin["order_src"] = {"src": "plugin/helper/lib/sessions.pm:149", "anchor": "my $rec = jsonc::obj("}
        ent["root.sessions.pin"]["writes_by"][0]["planted"] = 1
        ent["disp.evidence.file"]["writes_by"].append(dict(ent["disp.evidence.file"]["writes_by"][0]))
        self.put(doc)
        self.fails(r"(?m)^WRITE root\.evidence\.manifest: writes_by prune anchor .* holds no append call$",
                   r"(?m)^ENTRY entry disp\.evidence\.manifest: writes_by writer verify is not one of its writers$",
                   r"(?m)^ORDER root\.sessions\.lineage: writes_by pin order sorted but order_src 'my \$rec = jsonc::obj\(' is "
                   r"not an encoder that sorts$",
                   r"(?m)^ENTRY entry root\.sessions\.pin: writes_by\[0\] has an unknown key planted$",
                   r"(?m)^ENTRY entry disp\.evidence\.file: writes_by lists migrate twice$")

    def test_writes_by_v_first_sorted_source(self):
        """v-first-sorted's order_src sorts the keys with v left out, and v is first in a
        jsonc::obj(v => ...) list on that line or on the item's write line: the health rewrite's
        order_src moved to PostCompact's listed write, pin's sorted encoder called v-first-sorted,
        the write line cut before its jsonc::obj, and an unknown order each fail."""
        orig = read(self.d, CF.CONTRACT)
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        stop = [x for x in ent["watch.sid.rulings.health"]["writes_by"] if x["writer"] == "hook Stop"][0]
        self.assertEqual(stop["order"], "v-first-sorted")
        stop["order_src"] = {"src": ent["watch.sid.rulings.health"]["src"], "anchor": ent["watch.sid.rulings.health"]["anchor"]}
        lin = [x for x in ent["root.sessions.lineage"]["writes_by"] if x["writer"] == "pin"][0]
        lin["order"] = "v-first-sorted"
        self.put(doc)
        self.fails(r"(?m)^ORDER watch\.sid\.rulings\.health: writes_by hook Stop order v-first-sorted but order_src "
                   r"[\"']_write_json\('health\.json', sid => .* is not a line that sorts the keys with v left out ",
                   r"(?m)^ORDER root\.sessions\.lineage: writes_by pin order v-first-sorted but order_src "
                   r"[\"']skills::util::json_encode\(.* is not a line that sorts the keys with v left out ")
        write(self.d, CF.CONTRACT, orig)
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        stop = [x for x in ent["watch.sid.rulings.health"]["writes_by"] if x["writer"] == "hook Stop"][0]
        stop["anchor"] = "util::write_atomic(\"$d/$name\""
        ent["watch.sid.rulings.health"]["order"] = "v-first"
        self.put(doc)
        self.fails(r"(?m)^ORDER watch\.sid\.rulings\.health: writes_by hook Stop order v-first-sorted but order_src "
                   r"[\"']_write_json\('health\.json', map .* is not a line that sorts the keys with v left out \(sort keys, "
                   r"ne 'v'\), with v first in a jsonc::obj\(v => \.\.\.\) list on it or on the item's write line$",
                   r"(?m)^ENTRY entry watch\.sid\.rulings\.health: order 'v-first' not in \('sorted', 'listed', "
                   r"'v-first-sorted'\)$")

    def test_a_writes_by_that_makes_no_folder_is_needed(self):
        """Without prune's writes_by, its MANIFEST write would make the folders above it, so
        each would need prune among its writers (FOLDER WRITERS)."""
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        del ent["root.evidence.manifest"]["writes_by"]
        # written as it is: --write form would add the writers back
        write(self.d, CF.CONTRACT, CF.dump(dict(doc, summary=CF.summary_of(doc))) + "\n")
        self.fails(r"(?m)^FOLDER WRITERS root\.bucket: prune write below it, ",
                   r"(?m)^FOLDER WRITERS ancestor: prune write below it, ")

    def test_brand_token_is_the_plugin_name(self):
        doc = self.doc()
        doc["tokens"]["brand"]["re"] = "[a-z-]+"
        self.put(doc)
        self.fails(r"(?m)^TOKEN brand: re '\[a-z-\]\+' is not plugin\.json's name '" + re.escape(BRAND) + r"' \(escaped\)$")

    def test_brand_tokens_are_filled_and_held(self):
        # the contract as written names the brand by its tokens only (contract_cite BRAND), and the
        # tool fills them from brand.json: the tree passes
        text = read(self.d, CF.CONTRACT)
        self.assertIn('"re": "{{brand_re}}"', text)
        self.assertIn('"src": "plugin/scripts/{{brand}}-claude:', text)
        self.assertNotRegex(text, "(?i)(?<![A-Za-z0-9])" + re.escape(BRAND) + "(?![A-Za-z0-9])")
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 0, out)
        # the name written literally (as a src and as the token's re) is reported where it is written
        doc = self.doc()
        doc["tokens"]["brand"]["re"] = re.escape(BRAND)
        self.put(doc)
        self.fails(r"(?m)^BRAND tests/contract/files\.json:\d+: `" + re.escape(re.escape(BRAND).replace("\\", "\\\\")) +
                   r"` names the plugin \(brand\.json's name\) literally: ")
        # a wrong name made from the brand still fails at its own rule: a launcher path the
        # checkout does not hold, and a token re that fills to another name than plugin.json's
        doc = self.doc()
        doc["tokens"]["brand"]["re"] = "{{brand_re}}"
        ent = [x for x in doc["entries"] if x["src"].startswith("plugin/scripts/{{brand}}-claude:")][0]
        ent["src"] = ent["src"].replace("{{brand}}-claude", "{{brand}}-launcher")
        self.put(doc)
        self.fails(r"(?m)^BAD SRC entry " + re.escape(ent["id"]) + r": plugin/scripts/" + re.escape(BRAND) +
                   r"-launcher does not exist$")
        doc["tokens"]["brand"]["re"] = "{{brand_re}}-x"
        ent["src"] = ent["src"].replace("{{brand}}-launcher", "{{brand}}-claude")
        self.put(doc)
        self.fails(r"(?m)^TOKEN brand: re " + re.escape(repr(re.escape(BRAND) + "-x")) + r" is not plugin\.json's name ")
        # brand.json renamed with no build: the filled names are not the built plugin's
        doc["tokens"]["brand"]["re"] = "{{brand_re}}"
        self.put(doc)
        bj = json.loads(read(self.d, "brand.json"))
        bj["name"] = "other-name"
        write(self.d, "brand.json", json.dumps(bj))
        self.fails(r"(?m)^TOKEN brand: re 'other\\\\-name' is not plugin\.json's name '" + re.escape(BRAND) + "'",
                   r"(?m)^BAD SRC entry " + re.escape(ent["id"]) + r": plugin/scripts/other-name-claude does not exist$")

    def test_perl_module_list_root_and_entry(self):
        """The perl_inc_out root and entry: no root, a wrong source line, a writer name that is no
        subcommand (an unhandled event by its own name), and without `hook <other event>` a
        Notification call's write fails (UserPromptSubmit is a hook verb since 0.1.20, its own writer)."""
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        good = json.loads(json.dumps(doc))
        del doc["roots"]["perl_inc_out"]
        ent["perl_inc_out"]["src"] = "plugin/helper/main.pl:178"
        ent["perl_inc_out"]["writers"] = ["hook Notification" if w == "hook <other event>" else w
                                          for w in ent["perl_inc_out"]["writers"]]
        self.put(doc)
        self.fails(r"(?m)^ROOT MISSING perl_inc_out: this tool finds it, tests/contract/files\.json does not describe it$",
                   r"(?m)^STALE SRC entry perl_inc_out: plugin/helper/main\.pl:178 does not hold \"open\(my \$fh, '>>', \$g\)\"$",
                   r"(?m)^ENTRY entry perl_inc_out: writers 'hook Notification' is not a subcommand of ")
        g = {x["id"]: x for x in good["entries"]}
        g["perl_inc_out"]["writers"].remove(CF.OTHER_EVENT)
        self.put(good)
        recs = Records(os.path.join(os.path.dirname(self.d), "golden"))
        recs.add(["hook", "Notification"], env={"STORE_TEST_MODE": "1", "STORE_TEST_PERL_INC_OUT": "$TMP/u.txt"},
                 changed=[entry("$TMP/u.txt")])
        code, out = run(["--check", "--records", recs.root], self.d)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^WRITER perl_inc_out: hook <other event> wrote \$TMP/u\.txt \(T-01#1/1/1\), not in "
                              r"its writers$")
        self.assertEqual(CF.writer_of({"call": ["hook", "Notification"]}, {"Stop"}), CF.OTHER_EVENT)
        self.assertEqual(CF.writer_of({"call": ["hook", "Stop"]}, {"Stop"}), "hook Stop")
        verbs = CF.hook_verbs(REPO)
        self.assertEqual(CF.writer_of({"call": ["hook", "UserPromptSubmit"]}, verbs), "hook UserPromptSubmit")
        self.assertEqual(CF.writer_of({"call": ["hook", "Notification"]}, verbs), CF.OTHER_EVENT)

    def test_mode_keep_and_launcher_writers(self):
        doc = self.doc()
        ent = {x["id"]: x for x in doc["entries"]}
        ent["config.settings"]["mode"] = "kept"
        ent["launch_runtime.refusal"]["process"] = "fixture"
        self.put(doc)
        self.fails(r"(?m)^ENTRY entry config\.settings: mode 'kept' is not 0NNN, keep or null$",
                   r"(?m)^ENTRY entry launch_runtime\.refusal: writers must be a list of subcommands$")

if __name__ == "__main__":
    unittest.main()
