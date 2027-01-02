"""Unit tests for the rules of tests/golden/NORMALIZE.json, one class
per rule: each shows the volatile value set aside and a real difference still caught.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import hashlib, json, os, struct, sys, time, unittest, zlib

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import callrec  # noqa: E402
import normalize  # noqa: E402

RULES = normalize.load(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tests", "golden", "NORMALIZE.json"))
T0 = 1792793725           # a made-up call start: 01:15:25 at +03:00
SEAM = "2026-10-21T14:05:12+03:00"


class Mem:
    def __init__(self):
        self.d = {}

    def put(self, b):
        sha = callrec.sha256(b)
        self.d[sha] = b
        return sha

    def has(self, sha):
        return sha in self.d

    def get(self, sha):
        return self.d[sha]


def fentry(store, path, data, mode="0600", ino=None, dev=1):
    e = {"path": path, "kind": "file", "mode": mode, "mtime_rel": 0, "sha": store.put(data), "size": len(data)}
    if ino is not None:
        e["ino"], e["dev"] = ino, dev
    return e


def rec(store, post=(), pre=(), stdout=b"", stdin=b"", t0=T0, now=None, runner=None, tmp_len=60, call=("x",), env=None):
    r = {"exit": 0, "call": list(call), "cwd": "$TMP", "hook": False, "env": env or {},
         "clock": {"now": now, "t0": t0, "elapsed_ms": 200, "tz": None},
         "stdin": {"sha": store.put(stdin)}, "stdout": {"sha": store.put(stdout)}, "stderr": {"sha": store.put(b"")},
         "lens": {"TMP": tmp_len}, "pre": list(pre), "post": {"changed": list(post), "removed": []}}
    if runner:
        r["runner"] = runner
    return r


def diff(a, sa, b, sb, mode="replay", pre=True):
    return normalize.diff_records(a, sa, b, sb, RULES, {}, pre=pre, mode=mode)


def act(store, post=(), restored=(), stdout=b"", t0=T0 + 5 * 86400, raw_stdout=None, tmp_real=None, tmp_name=None, **kw):
    """A replay's actual side as tools/helper-replay builds it: no pre-state, the whole tree
    after the call in post.changed, what the restore wrote in `restored`, the stdout's raw256,
    the replay's own $TMP real path."""
    r = rec(store, post=post, stdout=stdout, t0=t0, **kw)
    r["restored"] = list(restored)
    r["stdout"]["raw256"] = callrec.sha256(stdout if raw_stdout is None else raw_stdout)
    if tmp_real:
        r["tmp_real"] = tmp_real
    if tmp_name:
        r["tmp_name"] = tmp_name
    return r


def rdiff(a, sa, b, sb):
    """A replay comparison (pre=False, as tools/helper-replay runs it)."""
    return normalize.diff_records(a, sa, b, sb, RULES, {}, pre=False, mode="replay")


# ---------------------------------------------------------------- git

def gitobj(kind, body):
    raw = kind + b" " + str(len(body)).encode() + b"\0" + body
    return hashlib.sha1(raw).hexdigest(), zlib.compress(raw)


def repo(store, when, msg=b"seed\n", content=b"hello\n"):
    """A one-commit repo's loose objects and refs, committed at `when`: (entries, commit id)."""
    bid, bz = gitobj(b"blob", content)
    tid, tz = gitobj(b"tree", b"100644 README.md\0" + bytes.fromhex(bid))
    who = b"Test <test@example.invalid> %d +0300" % when
    cid, cz = gitobj(b"commit", b"tree " + tid.encode() + b"\nauthor " + who + b"\ncommitter " + who + b"\n\n" + msg)
    ents = []
    for oid, z in ((bid, bz), (tid, tz), (cid, cz)):
        ents.append({"path": "$TMP/repo/.git/objects/{}".format(oid[:2]), "kind": "dir", "mode": "0755", "mtime_rel": 0})
        ents.append(fentry(store, "$TMP/repo/.git/objects/{}/{}".format(oid[:2], oid[2:]), z, "0444"))
    ents.append(fentry(store, "$TMP/repo/.git/refs/heads/main", cid.encode() + b"\n", "0644"))
    log = b"0" * 40 + b" " + cid.encode() + b" " + who + b"\tcommit (initial): seed\n"
    ents.append(fentry(store, "$TMP/repo/.git/logs/HEAD", log, "0644"))
    # dedupe the fan-out folders
    seen, out = set(), []
    for e in ents:
        if e["path"] not in seen:
            seen.add(e["path"])
            out.append(e)
    return out, cid


class GitHistory(unittest.TestCase):
    def two(self, msg_b=b"seed\n", head_b=None):
        sa, sb = Mem(), Mem()
        ea, ca = repo(sa, 1792794000)
        eb, cb = repo(sb, 1792794400, msg_b)
        a = rec(sa, pre=ea, stdout=json.dumps({"head": ca[:7], "commit": ca}).encode())
        b = rec(sb, pre=eb, stdout=json.dumps({"head": (head_b or cb)[:7], "commit": head_b or cb}).encode())
        return a, sa, b, sb

    def test_same_history_other_times(self):
        a, sa, b, sb = self.two()
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])

    def test_other_message_is_a_difference(self):
        a, sa, b, sb = self.two(msg_b=b"other\n")
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])

    def test_unknown_id_in_output_is_a_difference(self):
        a, sa, b, sb = self.two(head_b="0123456789abcdef0123456789abcdef01234567")
        d = diff(a, sa, b, sb, "compare")
        self.assertTrue(any("stdout" in x for x in d), d)

    def test_replay_compares_ids_as_they_are(self):
        a, sa, b, sb = self.two()
        self.assertNotEqual(diff(a, sa, b, sb, "replay"), [])

    def test_short_id_after_a_json_escape(self):
        # AT-DH-22's facts text: `git rev-parse --short HEAD\n<id>` inside a JSON string, whose
        # bytes hold the id right after the `\n` escape
        sa, sb = Mem(), Mem()
        ea, ca = repo(sa, 1792794000)
        eb, cb = repo(sb, 1792794400)
        a = rec(sa, pre=ea, stdout=json.dumps({"facts": "$ git rev-parse --short HEAD\n" + ca[:7] + "\n"}).encode())
        b = rec(sb, pre=eb, stdout=json.dumps({"facts": "$ git rev-parse --short HEAD\n" + cb[:7] + "\n"}).encode())
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])

    def test_a_bare_repository_too(self):
        # AD-07's $TMP/remote.git: the pushed objects of a bare repository
        def bare(store, when, msg=b"seed\n"):
            ents, cid = repo(store, when, msg)
            for e in ents:
                e["path"] = e["path"].replace("$TMP/repo/.git/", "$TMP/remote.git/")
            return ents, cid
        sa, sb = Mem(), Mem()
        ea, _ = bare(sa, 1792794000)
        eb, _ = bare(sb, 1792794400)
        self.assertEqual(diff(rec(sa, post=ea), sa, rec(sb, post=eb), sb, "compare"), [])
        eb, _ = bare(sb, 1792794400, b"other\n")
        self.assertNotEqual(diff(rec(sa, post=ea), sa, rec(sb, post=eb), sb, "compare"), [])



class LoadScopeTag(unittest.TestCase):
    """A load record's scope tag that hashes the call's own paths is $SCOPE<n> in a
    record (callrec scope_values), compared as written; the compare-only rename is gone, so a
    literal tag that differs between two recordings is a difference."""

    def two(self, tag_a, tag_b, other_b=None):
        sa, sb = Mem(), Mem()
        name = "$ROOT/.sessions/loads/1792580712_424242-1792562400_0.1.11_{}.json"
        a = rec(sa, post=[fentry(sa, name.format(tag_a), b"{}\n")])
        b = rec(sb, post=[fentry(sb, name.format(tag_b), b"{}\n")] +
                ([fentry(sb, name.format(other_b), b"{}\n")] if other_b else []))
        return a, sa, b, sb

    def test_the_same_placeholder_in_two_recordings(self):
        a, sa, b, sb = self.two("$SCOPE1", "$SCOPE1")
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])

    def test_another_tag_is_a_difference(self):
        for mode in ("compare", "replay"):
            a, sa, b, sb = self.two("0a1b2c3d", "9f8e7d6c")
            self.assertNotEqual(diff(a, sa, b, sb, mode), [])
            a, sa, b, sb = self.two("$SCOPE1", "9f8e7d6c")
            self.assertNotEqual(diff(a, sa, b, sb, mode), [])

    def test_a_second_load_record_is_a_difference(self):
        a, sa, b, sb = self.two("$SCOPE1", "$SCOPE1", other_b="$SCOPE2")
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])


class DerivedDigest(unittest.TestCase):
    """digest-of. trial-measure's old.filled_sha256 (the old skill and its template
    joined by a NUL) and gsd-scan.json's mark (the 256 transcript bytes before the offset) hash
    texts that hold the call's own paths; the replay's own value must be the digest of its own
    text, a recording's (whose paths are not kept) counts as its own."""

    SKILL, TPL = "Save to $HOME/.cache/x-trial/old/<repo>/.\n", "T $HOME\n"

    def filled(self, a_sum, b_sum, b_skill=None, decode=True, a_skill=None):
        sa, sb = Mem(), Mem()
        home_b = b"/r/home"
        dec = (lambda x: x.replace(b"$HOME", home_b)) if decode else None
        a = rec(sa, stdout=json.dumps({"old": {"filled_sha256": a_sum, "skill": a_skill or self.SKILL,
                                                "template": self.TPL}}).encode())
        out = json.dumps({"old": {"filled_sha256": b_sum, "skill": b_skill or self.SKILL, "template": self.TPL}}).encode()
        b = act(sb, stdout=out)
        if dec:
            b["_decode"] = dec
        return rdiff(a, sa, b, sb)

    def raw_b(self, skill=None, sep=b"\0"):
        return hashlib.sha256((skill or self.SKILL).encode().replace(b"$HOME", b"/r/home") + sep +
                              self.TPL.encode().replace(b"$HOME", b"/r/home")).hexdigest()

    def test_each_side_its_own_digest(self):
        rec_sum = hashlib.sha256(b"what the recording hashed").hexdigest()
        self.assertEqual(self.filled(rec_sum, self.raw_b()), [])

    def test_a_wrong_digest_is_a_difference(self):
        rec_sum = hashlib.sha256(b"what the recording hashed").hexdigest()
        # no NUL between the two, the placeholder form hashed, a digest of nothing
        for wrong in (self.raw_b(sep=b""), hashlib.sha256((self.SKILL + "\0" + self.TPL).encode()).hexdigest(),
                      hashlib.sha256(b"").hexdigest()):
            self.assertNotEqual(self.filled(rec_sum, wrong), [], wrong)

    def test_another_text_is_still_a_difference(self):
        rec_sum = hashlib.sha256(b"x").hexdigest()
        other = "Save elsewhere\n"
        self.assertNotEqual(self.filled(rec_sum, self.raw_b(other), b_skill=other), [])

    def test_a_text_without_placeholders_is_checked_on_the_recording_too(self):
        skill = "no paths\n"
        good = hashlib.sha256(skill.encode() + b"\0" + self.TPL.encode().replace(b"$HOME", b"/r/home")).hexdigest()
        sa, sb = Mem(), Mem()
        a = rec(sa, stdout=json.dumps({"old": {"filled_sha256": "0" * 64, "skill": skill, "template": "t\n"}}).encode())
        b = act(sb, stdout=json.dumps({"old": {"filled_sha256": hashlib.sha256(b"no paths\n\0t\n").hexdigest(),
                                               "skill": skill, "template": "t\n"}}).encode())
        b["_decode"] = lambda x: x
        self.assertNotEqual(rdiff(a, sa, b, sb), [])
        self.assertTrue(good)

    def mark(self, b_mark, b_off=320, a_off=320):
        sa, sb = Mem(), Mem()
        tr = b'{"x":"' + b"y" * 300 + b'","cwd":"$TMP/w"}\n'      # 329 raw bytes, $TMP inside the window
        raw = tr.replace(b"$TMP", b"/r/tmp/c1")
        scan_a = json.dumps({"v": 1, "path": "$HOME/t.jsonl", "offset": a_off, "mark": "e" * 64}).encode()
        scan_b = json.dumps({"v": 1, "path": "$HOME/t.jsonl", "offset": b_off, "mark": b_mark}).encode()
        a = rec(sa, post=[fentry(sa, "$HOME/t.jsonl", tr), fentry(sa, "$WATCH/$SID/gsd-scan.json", scan_a)])
        b = act(sb, post=[fentry(sb, "$HOME/t.jsonl", tr), fentry(sb, "$WATCH/$SID/gsd-scan.json", scan_b)])
        b["_decode"] = lambda x: x.replace(b"$TMP", b"/r/tmp/c1")
        return rdiff(a, sa, b, sb), raw

    def test_mark_is_the_window_before_the_offset(self):
        _, raw = self.mark("0" * 64)
        self.assertEqual(self.mark(hashlib.sha256(raw[320 - 256:320]).hexdigest())[0], [])
        # 255 bytes, the window from one byte later, the placeholder form, an offset past the
        # file's end: differences
        tr = raw.replace(b"/r/tmp/c1", b"$TMP")
        for wrong in (raw[320 - 255:320], raw[321 - 256:321], tr[320 - 256:320]):
            self.assertNotEqual(self.mark(hashlib.sha256(wrong).hexdigest())[0], [])
        self.assertNotEqual(self.mark(hashlib.sha256(raw[-256:]).hexdigest(), b_off=400, a_off=400)[0], [])

    def given(self, b_mark, tmp=b"$TMP", stale_given=False):
        """A replay of a call given a scan cache (GB-05#250/7/1): the given cache names another
        transcript (step 6's, under -x) than the one the call scans (C--w-repo, a new file with
        the same bytes), so the helper cannot reuse it (gsd.pm scan: path, dev and ino must match),
        reads its transcript from the start and writes the cache anew with the digest of its own
        window. The record's pre holds the given mark (G, the digest of the recording's window
        over those same bytes, or a stale one with stale_given) and its post the digest of the
        window it read, which equals G by chance; the replay's post holds b_mark(given, the
        replay's raw text)."""
        sa, sb = Mem(), Mem()
        tr = b'{"x":"' + b"y" * 100 + b'","cwd":"' + tmp + b'/w","z":"' + b"y" * 200 + b'"}\n'   # the path inside the window
        raw_a, raw_b = tr.replace(b"$TMP", b"/r/tmp/ca"), tr.replace(b"$TMP", b"/r/tmp/cb")
        g = hashlib.sha256(raw_a[320 - 256:320]).hexdigest()
        given = "e" * 64 if stale_given else g
        old, new = "$HOME/.claude/projects/-x/t.jsonl", "$HOME/.claude/projects/C--w-repo/t.jsonl"
        scan = lambda m, p, ino: json.dumps({"v": 1, "path": p, "ino": ino, "offset": 320, "mark": m}).encode()
        # the replay's files have other inode numbers, as in any replay
        files = lambda s, i: [fentry(s, old, tr, ino=i + 7), fentry(s, new, tr, ino=i + 8)]
        a = rec(sa, pre=files(sa, 0) + [fentry(sa, "$WATCH/$SID/gsd-scan.json", scan(given, old, 7))],
                post=[fentry(sa, "$WATCH/$SID/gsd-scan.json", scan(g, new, 8))])
        b = act(sb, post=files(sb, 100) + [fentry(sb, "$WATCH/$SID/gsd-scan.json", scan(b_mark(given, raw_b), new, 108))],
                restored=files(sb, 100) + [fentry(sb, "$WATCH/$SID/gsd-scan.json", scan(given, old, 107))])
        b["_decode"] = lambda x: x.replace(b"$TMP", b"/r/tmp/cb")
        return rdiff(a, sa, b, sb)

    def test_a_fresh_mark_that_equals_the_given_one_by_chance(self):
        # the recorded helper's fresh digest of its window equals the given literal (the same
        # bytes); the replay's window holds the replay's own path, so its fresh digest is another
        # value: each side's own window's digest passes
        own = lambda given, raw: hashlib.sha256(raw[320 - 256:320]).hexdigest()
        self.assertEqual(self.given(own), [])
        # keeping the given mark (the recording's window, not the one it read), a digest of
        # another window or of nothing: differences
        for wrong in (lambda given, raw: given,
                      lambda given, raw: hashlib.sha256(raw[321 - 256:321]).hexdigest(),
                      lambda given, raw: hashlib.sha256(b"").hexdigest()):
            self.assertNotEqual(self.given(wrong), [])

    def test_only_a_window_mark_written_anew_is_checked(self):
        # a given filled_sha256 (an `of` member, not a window mark) that the call copies into a
        # file it writes anew keeps its literal, as before: the recording and a replay that copy
        # it pass, and another value is a difference
        sa, sb = Mem(), Mem()
        given = hashlib.sha256(b"the recording's skill and template").hexdigest()
        # the file names a skill file by its inode, another number in the replay, so the two
        # files' bytes differ and their values are compared one by one
        body = lambda s, seq, ino: json.dumps({"old": {"filled_sha256": s, "skill": self.SKILL, "template": self.TPL},
                                               "seq": seq, "ino": ino}).encode()
        sk = lambda s, i: fentry(s, "$HOME/s.md", self.SKILL.encode(), ino=i)
        def two(b_sum):
            a = rec(sa, pre=[sk(sa, 9), fentry(sa, "$HOME/t.json", body(given, 1, 9))],
                    post=[fentry(sa, "$HOME/t.json", body(given, 2, 9))])
            b = act(sb, post=[sk(sb, 109), fentry(sb, "$HOME/t.json", body(b_sum, 2, 109))],
                    restored=[sk(sb, 109), fentry(sb, "$HOME/t.json", body(given, 1, 109))])
            b["_decode"] = lambda x: x.replace(b"$HOME", b"/r/home")
            return rdiff(a, sa, b, sb)
        self.assertEqual(two(given), [])
        self.assertNotEqual(two(self.raw_b()), [])

    def test_a_stale_given_mark_must_not_be_copied(self):
        # the given mark hashes no window either run read, and the recorded helper wrote its
        # window's digest: copying the given one is a difference, the replay's own window's
        # digest is not
        self.assertNotEqual(self.given(lambda given, raw: given, stale_given=True), [])
        self.assertEqual(self.given(lambda given, raw: hashlib.sha256(raw[320 - 256:320]).hexdigest(), stale_given=True), [])

    def test_a_given_mark_over_a_window_without_paths_must_be_kept(self):
        # no placeholder in the file: the window's digest is the same in both runs and equals the
        # given mark, and both sides check their value, so writing it passes and any other value
        # differs
        self.assertEqual(self.given(lambda given, raw: given, tmp=b"/fixed"), [])
        self.assertNotEqual(self.given(lambda given, raw: hashlib.sha256(raw[:256]).hexdigest(), tmp=b"/fixed"), [])


class StopBudgetLeft(unittest.TestCase):
    """The Stop budget's watcher window and reconcile budget (hook.pl _stop_left)."""

    def two(self, va, vb, env=None, trace=False):
        sa, sb = Mem(), Mem()
        if trace:
            pa = [fentry(sa, "$TMP/trace-2.log", "stop-watch-window {}\n".format(va).encode())]
            pb = [fentry(sb, "$TMP/trace-2.log", "stop-watch-window {}\n".format(vb).encode())]
        else:
            row = lambda v: json.dumps({"ev": "stop_timing", "watch_window_ms": v, "reconcile_budget_ms": 2000}).encode() + b"\n"
            pa, pb = [fentry(sa, "$WATCH/$SID.classic.jsonl", row(va))], [fentry(sb, "$WATCH/$SID.classic.jsonl", row(vb))]
        a = rec(sa, post=pa, env=env)
        b = act(sb, post=pb, env=env)
        return rdiff(a, sa, b, sb)

    def test_what_the_call_left(self):
        self.assertEqual(self.two(3000, 2978), [])
        self.assertEqual(self.two(3000, 2978, trace=True), [])

    def test_out_of_range_is_a_difference(self):
        # over the cap, under what the call's own run could leave (200 ms run + 100 slack)
        for v in (3001, 2500, -1):
            self.assertNotEqual(self.two(3000, v), [], v)
            self.assertNotEqual(self.two(3000, v, trace=True), [], v)

    def test_the_start_seam_moves_the_top(self):
        # 3500 - 300 reserve - 2350 since the start: at most 850 left
        env = {"STORE_TEST_MODE": "1", "STORE_TEST_HOOK_START_AGO_MS": "2350"}
        self.assertEqual(self.two(849, 700, env), [])
        # more than the budget leaves, or a port that does not count the time since the start
        for v in (851, 3000):
            self.assertNotEqual(self.two(849, v, env), [], v)

    def trace(self, a, b, path="$TMP/trace-2.log", mode="replay"):
        env = {"STORE_TEST_TRACE": "$TMP/trace-2.log"}
        sa, sb = Mem(), Mem()
        return diff(rec(sa, post=[fentry(sa, path, a)], env=env), sa, act(sb, post=[fentry(sb, path, b)], env=env), sb, mode)

    def test_reconciles_line_only_under_the_cap(self):
        # hook.pl names the budget in the trace only under 2,000 ms: either answer stands, the rest in full
        rest, said = b"sweep\nstop-watch-window 3000\n", b"sweep\nstop-reconcile-budget %d\nstop-watch-window 3000\n"
        for v in (1899, 1950, 1999):
            self.assertEqual(self.trace(rest, said % v), [], v)
            self.assertEqual(self.trace(said % v, rest), [], v)
        # a value the call's run time does not explain, the cap itself, two lines, another line, another file
        for v in (0, 1700, 2000, 2001):
            self.assertNotEqual(self.trace(rest, said % v), [], v)
        line = b"stop-reconcile-budget 1950\n"
        for b in (line + said % 1950, said % 1950 + b"x\n", line, b"sweep\nstop-reconcile-budget 1950 \nstop-watch-window 3000\n"):
            self.assertNotEqual(self.trace(rest, b), [], b)
        self.assertNotEqual(self.trace(rest, said % 1950, path="$TMP/other.log"), [])
        self.assertNotEqual(self.trace(rest, said % 1950, mode="compare"), [])


class QueueListTime(unittest.TestCase):
    def test_list_time_within_the_run(self):
        sa, sb = Mem(), Mem()
        out = "queue check\nok cmd\nok list-time ({} ms, limit 1500 ms)\n"
        a = rec(sa, stdout=out.format(188).encode())
        for v, ok in ((183, True), (250, True), (301, False)):
            b = act(sb, stdout=out.format(v).encode())
            self.assertEqual(rdiff(a, sa, b, sb) == [], ok, v)
        b = act(sb, stdout=out.replace("1500", "1400").format(183).encode())
        self.assertNotEqual(rdiff(a, sa, b, sb), [])


class ShellKillReport(unittest.TestCase):
    def two(self, b_err):
        sa, sb = Mem(), Mem()
        a = rec(sa)
        a["stderr"] = {"sha": sa.put(b"/p/scripts/x-store: line 87: 44031 Killed: 9  \"$perl\" -e x\n")}
        b = rec(sb)
        b["stderr"] = {"sha": sb.put(b_err)}
        return a, sa, b, sb

    def test_line_and_pid_set_aside(self):
        a, sa, b, sb = self.two(b"/p/scripts/x-store: line 79:  8675 Killed: 9  \"$perl\" -e x\n")
        self.assertEqual(diff(a, sa, b, sb), [])

    def test_another_signal_is_a_difference(self):
        a, sa, b, sb = self.two(b"/p/scripts/x-store: line 79:  8675 Terminated: 15  \"$perl\" -e x\n")
        self.assertNotEqual(diff(a, sa, b, sb), [])


def index(entries, ver=2, stat=0):
    out = [struct.pack(">4sII", b"DIRC", ver, len(entries))]
    for mode, oid, path in entries:
        e = struct.pack(">IIIIIIIIII20sH", stat, stat, stat, stat, 1, stat + 7, mode, 501, 20, stat % 50,
                        bytes.fromhex(oid), len(path))
        e += path + b"\0"
        e += b"\0" * ((8 - len(e) % 8) % 8)
        out.append(e)
    body = b"".join(out)
    return body + hashlib.sha1(body).digest()


class GitIndex(unittest.TestCase):
    OID = "9659bc38a196d9c80bb2c3f7ea348b0afc6de83b"

    def test_stat_cache_set_aside(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$TMP/repo/.git/index", index([(0o100644, self.OID, b"README.md")], stat=111), "0644")])
        b = rec(sb, post=[fentry(sb, "$TMP/repo/.git/index", index([(0o100644, self.OID, b"README.md")], stat=999), "0644")])
        self.assertEqual(diff(a, sa, b, sb), [])

    def test_a_rewritten_index_is_a_difference(self):
        # review of ef1baef: lib/git.pm runs git with GIT_OPTIONAL_LOCKS=0, so a hook or a
        # checkpoint keeps the user's index; a port that drops it makes git replace the index
        # (index.lock, a new file under the helper's umask: 0600)
        path = "$TMP/repo/.git/index"
        sa, sb = Mem(), Mem()
        pre = index([(0o100644, self.OID, b"README.md")], stat=111)
        a = rec(sa, pre=[fentry(sa, path, pre, "0644", ino=500)])
        restored = [fentry(sb, path, pre, "0644", ino=900)]
        kept = act(sb, post=[fentry(sb, path, pre, "0644", ino=900)], restored=restored)
        self.assertEqual(rdiff(a, sa, kept, sb), [])
        new = index([(0o100644, self.OID, b"README.md")], stat=999)
        replaced = act(sb, post=[fentry(sb, path, new, "0600", ino=901)], restored=restored)
        self.assertTrue(any("kind/mode" in d or "replaced" in d for d in rdiff(a, sa, replaced, sb)), rdiff(a, sa, replaced, sb))
        replaced_same_mode = act(sb, post=[fentry(sb, path, new, "0644", ino=901)], restored=restored)
        self.assertTrue(any("replaced by a new file" in d for d in rdiff(a, sa, replaced_same_mode, sb)))

    def refresh_pair(self, call, recorded_replaced, replay_replaced, mode="replay", stock=None, native=False):
        path = "$TMP/repo/.git/index"
        sa, sb = Mem(), Mem()
        old = index([(0o100644, self.OID, b"README.md")], stat=111)
        new = index([(0o100644, self.OID, b"README.md")], stat=999)
        a = rec(sa, call=call, pre=[fentry(sa, path, old, "0644", ino=500)],
                post=[fentry(sa, path, new, "0600", ino=501)] if recorded_replaced else ())
        if mode == "compare":
            b = rec(sb, call=call, pre=[fentry(sb, path, old, "0644", ino=600)],
                    post=[fentry(sb, path, new, "0600", ino=601)] if replay_replaced else ())
            return diff(a, sa, b, sb, mode="compare")
        restored = [fentry(sb, path, old, "0644", ino=900)]
        b = act(sb, call=call, post=[fentry(sb, path, new, "0600", ino=901) if replay_replaced
                                     else fentry(sb, path, old, "0644", ino=900)], restored=restored)
        if stock is not None:
            return normalize.diff_records(a, sa, b, sb, RULES, {}, pre=False, mode="replay", stock_refresh=stock, native=native)
        return rdiff(a, sa, b, sb)

    def test_a_native_helper_leaves_a_stale_index(self):
        # PF-1: its git never takes the index lock; any other helper that stops refreshing is a difference
        never = lambda key: self.fail("asked")    # noqa: E731
        self.assertEqual(self.refresh_pair(("begin", "--sid"), True, False, stock=never, native=True), [])
        self.assertNotEqual(self.refresh_pair(("begin", "--sid"), True, False, stock=never), [])
        # a call that never refreshes, and an index it replaces itself, are judged as ever
        self.assertNotEqual(self.refresh_pair(("checkpoint", "--sid"), True, False, stock=never, native=True), [])
        self.assertNotEqual(self.refresh_pair(("begin", "--sid"), False, True, stock=lambda key: False, native=True), [])

    def test_a_port_refreshes_only_where_stock_perl_does(self):
        # replaying another helper: the exemption holds only where a stock Perl replay of the same
        # record replaced that index too (review of c8bd426: a port taking the optional lock in a
        # repo Perl's git status never reads passed)
        asked = []

        def stock(replaced):
            def f(key):
                asked.append(key)
                return replaced
            f.why = "the stock replay did not run: skip:x"
            return f
        self.assertEqual(self.refresh_pair(("begin", "--sid"), False, True, stock=stock(True)), [])
        self.assertEqual(asked, ['"$TMP/repo/.git/index"'])
        d = self.refresh_pair(("begin", "--sid"), False, True, stock=stock(False))
        self.assertTrue(any("(a stock Perl replay of this call kept it)" in x for x in d), d)
        d = self.refresh_pair(("begin", "--sid"), False, True, stock=stock(None))
        self.assertTrue(any("no stock Perl replay to check the refresh against: the stock replay did not run" in x for x in d), d)
        # the oracle is asked only for a refresh call's kept -> replaced index
        del asked[:]
        self.assertEqual(self.refresh_pair(("begin", "--sid"), False, False, stock=stock(False)), [])
        self.assertNotEqual(self.refresh_pair(("checkpoint", "--sid"), False, True, stock=stock(True)), [])
        self.assertEqual(asked, [])

    def test_a_refresh_call_may_refresh_a_restored_stale_cache(self):
        # begin/publish/locate/measure/evidence run git status without GIT_OPTIONAL_LOCKS=0:
        # a restored cache is always stale, so the replayed Perl refreshes where the recording
        # found the cache fresh
        self.assertEqual(self.refresh_pair(("begin", "--sid"), False, True), [])
        self.assertEqual(self.refresh_pair(("publish", "--stage"), True, True), [])
        # where the recording refreshed, the replay must too (a port that never takes the lock)
        self.assertNotEqual(self.refresh_pair(("begin", "--sid"), True, False), [])
        # any other call keeps the index (lib/git.pm): a refresh there is a difference
        self.assertNotEqual(self.refresh_pair(("checkpoint", "--sid"), False, True), [])
        self.assertNotEqual(self.refresh_pair(("hook", "SessionStart"), False, True), [])

    def test_between_two_recordings_a_refresh_is_timing(self):
        self.assertEqual(self.refresh_pair(("begin", "--sid"), False, True, mode="compare"), [])
        self.assertEqual(self.refresh_pair(("begin", "--sid"), True, False, mode="compare"), [])
        self.assertNotEqual(self.refresh_pair(("status",), False, True, mode="compare"), [])

    def test_staged_entry_is_a_difference(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$TMP/repo/.git/index", index([(0o100644, self.OID, b"README.md")]))])
        b = rec(sb, post=[fentry(sb, "$TMP/repo/.git/index", index([(0o100644, self.OID, b"README.md"),
                                                                     (0o100644, self.OID, b"new.md")]))])
        self.assertNotEqual(diff(a, sa, b, sb), [])


# ---------------------------------------------------------------- processes and files

class Runner(unittest.TestCase):
    def test_runner_pid_and_start(self):
        sa, sb = Mem(), Mem()
        ra, rb = {"pid": 6837, "lstart": "Sat Oct 24 01:10:00 2026"}, {"pid": 72910, "lstart": "Sat Oct 24 01:20:00 2026"}
        ea = normalize._lstart_epoch(ra["lstart"])
        eb = normalize._lstart_epoch(rb["lstart"])
        a = rec(sa, runner=ra, post=[fentry(sa, "$ROOT/.sessions/by-pid/6837-{}.live-11111111.json".format(ea), b'{"cc_pid":6837}')])
        b = rec(sb, runner=rb, post=[fentry(sb, "$ROOT/.sessions/by-pid/72910-{}.live-11111111.json".format(eb), b'{"cc_pid":72910}')])
        self.assertEqual(diff(a, sa, b, sb), [])

    def test_another_pid_is_a_difference(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, runner={"pid": 6837}, stdout=b"parent 6837\n")
        b = rec(sb, runner={"pid": 72910}, stdout=b"parent 4242\n")
        self.assertNotEqual(diff(a, sa, b, sb), [])


class FileIdentity(unittest.TestCase):
    def offs(self, store, ino_log, ino_named):
        log = fentry(store, "$WATCH/$SID.jsonl", b"{}\n", ino=ino_log)
        other = fentry(store, "$WATCH/other.jsonl", b"{}\n", ino=ino_log + 5)
        off = fentry(store, "$WATCH/$SID/offsets/$SID.jsonl.off",
                     json.dumps({"path": "$WATCH/$SID.jsonl", "inode": ino_named, "offset": 3}).encode(), ino=ino_log + 9)
        state = fentry(store, "$WATCH/$SID/reconcile.json", json.dumps({"classic": {"ino": "1:{}".format(ino_named), "off": 3}}).encode(),
                       ino=ino_log + 11)
        return [log, other, off, state]

    def test_same_file_other_numbers(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=self.offs(sa, 1271802641, 1271802641))
        b = rec(sb, post=self.offs(sb, 1279372407, 1279372407))
        self.assertEqual(diff(a, sa, b, sb), [])

    def test_another_file_is_a_difference(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=self.offs(sa, 1271802641, 1271802641))
        b = rec(sb, post=self.offs(sb, 1279372407, 1279372407 + 5))    # names other.jsonl
        self.assertNotEqual(diff(a, sa, b, sb), [])

    def test_restore_rewrites_stored_inodes(self):
        import tempfile
        store = Mem()
        log = fentry(store, "$TMP/w/s.jsonl", b"{}\n", ino=11111, dev=7)
        off = fentry(store, "$TMP/w/s.off", b'{"inode":11111,"x":{"ino":"7:11111"},"other":11111}\n', ino=22222, dev=7)
        r = rec(store, pre=[log, off])
        with tempfile.TemporaryDirectory() as d:
            d = os.path.realpath(d)
            callrec.restore(r, store, {"TMP": d.encode()}, d)
            st = os.lstat(os.path.join(d, "w", "s.jsonl"))
            with open(os.path.join(d, "w", "s.off"), encoding="utf-8") as f:
                got = json.loads(f.read())
            self.assertEqual(got["inode"], st.st_ino)
            self.assertEqual(got["x"]["ino"], "{}:{}".format(st.st_dev, st.st_ino))
            self.assertEqual(got["other"], 11111)     # not an inode member: left alone


class WallClock(unittest.TestCase):
    # T0 is 2026-10-24T01:15:25+03:00; the second side ran 50,000 s (about 14 hours) later
    def test_real_times_set_aside(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, t0=T0, post=[fentry(sa, "$DISP/MANIFEST.tsv", b"x\t2026-10-24T01:15:25+03:00\t" + SEAM.encode() + b"\n")])
        b = rec(sb, t0=T0 + 50000, post=[fentry(sb, "$DISP/MANIFEST.tsv", b"x\t2026-10-24T15:08:45+03:00\t" + SEAM.encode() + b"\n")])
        self.assertEqual(diff(a, sa, b, sb), [])

    def test_same_age_relative_to_the_call(self):
        # a fixture file aged 60 minutes on the real clock: its mtime moves with the run
        sa, sb = Mem(), Mem()
        a = rec(sa, t0=T0, stdout=b"set since 2026-10-24 00:15 +0300\n")
        b = rec(sb, t0=T0 + 50000, stdout=b"set since 2026-10-24 14:08 +0300\n")
        self.assertEqual(diff(a, sa, b, sb), [])
        b = rec(sb, t0=T0 + 50000, stdout=b"set since 2026-10-24 13:08 +0300\n")     # 2 hours: another age
        self.assertNotEqual(diff(a, sa, b, sb), [])

    def test_test_clock_times_compared(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, t0=T0, stdout=json.dumps({"ts": SEAM}).encode())
        b = rec(sb, t0=T0 + 50000, stdout=json.dumps({"ts": "2026-10-21T14:05:13+03:00"}).encode())
        self.assertNotEqual(diff(a, sa, b, sb), [])
        self.assertEqual(diff(a, sa, rec(sb, t0=T0 + 50000, stdout=json.dumps({"ts": SEAM}).encode()), sb), [])

    def test_real_time_where_the_test_clock_was_due(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, t0=T0, stdout=json.dumps({"ts": SEAM}).encode())
        b = rec(sb, t0=T0 + 50000, stdout=json.dumps({"ts": "2026-10-24T15:08:45+03:00"}).encode())
        self.assertNotEqual(diff(a, sa, b, sb), [])

    def test_close_runs_compare_exactly(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, t0=T0, stdout=json.dumps({"ts": "2026-10-24T01:15:25+03:00"}).encode())
        b = rec(sb, t0=T0 + 60, stdout=json.dumps({"ts": "2026-10-24T01:16:25+03:00"}).encode())
        self.assertNotEqual(diff(a, sa, b, sb), [])


class Pid(unittest.TestCase):
    def test_own_pid_set_aside(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, stdout=b'{"ev":"x","pid":34324}\n')
        b = rec(sb, stdout=b'{"ev":"x","pid":36527}\n')
        self.assertEqual(diff(a, sa, b, sb), [])

    def test_given_pid_must_be_copied(self):
        sa, sb = Mem(), Mem()
        pre = [fentry(sa, "$WATCH/alive.json", b'{"pid":424242}')]
        a = rec(sa, pre=pre, stdout=b'{"owner":{"pid":424242}}')
        b = rec(sb, pre=[fentry(sb, "$WATCH/alive.json", b'{"pid":424242}')], stdout=b'{"owner":{"pid":555}}')
        self.assertNotEqual(diff(a, sa, b, sb, pre=False), [])

    def test_type_still_checked(self):
        sa, sb = Mem(), Mem()
        self.assertNotEqual(diff(rec(sa, stdout=b'{"pid":34324}'), sa, rec(sb, stdout=b'{"pid":"34324"}'), sb), [])

    def test_no_process_init_and_negative_keep_their_literal(self):
        # identity::alive reads pid 0 as not alive; a port writing 0 or 1 where Perl wrote its
        # parent (the identity fallback getppid) or itself (a lock owner $$) is a difference
        for mode in ("replay", "compare"):
            for k in ("pid", "owner_pid"):
                for v in (0, 1, -1):
                    sa, sb = Mem(), Mem()
                    a = rec(sa, stdout=json.dumps({"ev": "project_init", k: 98078}).encode() + b"\n")
                    b = rec(sb, stdout=json.dumps({"ev": "project_init", k: v}).encode() + b"\n")
                    self.assertNotEqual(diff(a, sa, b, sb, mode, pre=False), [], (mode, k, v))
            sa, sb = Mem(), Mem()
            self.assertEqual(diff(rec(sa, stdout=b'{"pid":0}'), sa, rec(sb, stdout=b'{"pid":0}'), sb, mode), [])
            self.assertEqual(diff(rec(sa, stdout=b'{"pid":2}'), sa, rec(sb, stdout=b'{"pid":98078}'), sb, mode), [])


class PidFile(unittest.TestCase):
    def pair(self, a, b, name="$TMP/slowq.pid"):
        sa, sb = Mem(), Mem()
        return diff(rec(sa, post=[fentry(sa, name, a)]), sa, rec(sb, post=[fentry(sb, name, b)]), sb)

    def test_number_set_aside(self):
        self.assertEqual(self.pair(b"50821\n", b"27183\n", "$TMP/w/pid"), [])
        self.assertEqual(self.pair(b"50821\n", b"2718\n"), [])

    def test_other_content_compared(self):
        self.assertNotEqual(self.pair(b"50821\n", b"gone\n"), [])

    def test_whitespace_and_no_process_compared(self):
        for b in (b"93548", b"93548\n\n", b" 93548\n", b" 0 \n\n", b"0\n", b"1\n"):
            self.assertNotEqual(self.pair(b"93548\n", b), [], b)


# ---------------------------------------------------------------- drawn ids

def stage(store, nonce, sid8="11111111"):
    d = "$ROOT/repo/LAB-7/.staging/{}-{}".format(sid8, nonce)
    return [{"path": d, "kind": "dir", "mode": "0700", "mtime_rel": 0},
            fentry(store, d + "/settings.json", json.dumps({"nonce": nonce, "stem": "x"}).encode()),
            fentry(store, "$ROOT/repo/LAB-7/compact/2026-10-21_14-05-12_{}_c1-{}.md".format(sid8, nonce[:6]), b"copy\n"),
            fentry(store, "$WATCH/$SID/reconcile.json", json.dumps({"copied": {nonce[:6]: "a", "n:" + nonce: "a"}}).encode())]


class Nonce(unittest.TestCase):
    def test_stage_copy_and_keys(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=stage(sa, "5e55a001"), stdout=json.dumps({"stage": "$ROOT/repo/LAB-7/.staging/11111111-5e55a001"}).encode())
        b = rec(sb, post=stage(sb, "3402b574"), stdout=json.dumps({"stage": "$ROOT/repo/LAB-7/.staging/11111111-3402b574"}).encode())
        self.assertEqual(diff(a, sa, b, sb), [])

    def test_two_nonces_where_one_was_due(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=stage(sa, "5e55a001"), stdout=json.dumps({"stage": "$ROOT/repo/LAB-7/.staging/11111111-5e55a001"}).encode())
        b = rec(sb, post=stage(sb, "3402b574"), stdout=json.dumps({"stage": "$ROOT/repo/LAB-7/.staging/11111111-77777777"}).encode())
        self.assertNotEqual(diff(a, sa, b, sb), [])

    def test_a_given_nonce_keeps_its_literal_in_a_replay(self):
        sa, sb = Mem(), Mem()
        pre_a = [fentry(sa, "$WATCH/$SID/dispatch/aaaaaaaa.json", b'{"nonce":"aaaaaaaa"}')]
        pre_b = [fentry(sb, "$WATCH/$SID/dispatch/aaaaaaaa.json", b'{"nonce":"aaaaaaaa"}')]
        a = rec(sa, pre=pre_a, stdout=b"n=aaaaaaaa\n")
        b = rec(sb, pre=pre_b, stdout=b"n=bbbbbbbb\n")     # a fresh nonce where the given one was due
        self.assertNotEqual(diff(a, sa, b, sb, "replay", pre=False), [])
        self.assertEqual(diff(a, sa, rec(sb, pre=pre_b, stdout=b"n=aaaaaaaa\n"), sb, "replay", pre=False), [])


class AnonSid(unittest.TestCase):
    def test_renamed(self):
        sa, sb = Mem(), Mem()
        self.assertEqual(diff(rec(sa, post=[fentry(sa, "$WATCH/anon-5c39ae156d550472.classic.jsonl", b'{"sid":"anon-5c39ae156d550472"}\n')]), sa,
                              rec(sb, post=[fentry(sb, "$WATCH/anon-a405634e61575267.classic.jsonl", b'{"sid":"anon-a405634e61575267"}\n')]), sb), [])

    def test_two_ids_where_one_was_due(self):
        sa, sb = Mem(), Mem()
        self.assertNotEqual(diff(rec(sa, post=[fentry(sa, "$WATCH/anon-5c39ae156d550472.classic.jsonl", b'{"sid":"anon-5c39ae156d550472"}\n')]), sa,
                                 rec(sb, post=[fentry(sb, "$WATCH/anon-a405634e61575267.classic.jsonl", b'{"sid":"anon-0000000000000001"}\n')]), sb), [])

    def begin(self, sid, sid8, stage8=None):
        s = Mem()
        out = json.dumps({"session": {"sid": sid, "sid8": sid8}}).encode()
        return rec(s, stdout=out, post=[fentry(s, "$ROOT/r/t/.staging/{}-1a2b3c4d/settings.json".format(stage8 or sid8), b"{}")]), s

    def test_the_short_form_is_renamed_as_its_ids(self):
        # (CW-1) begin prints the anon id's sid8 (anon5c39) and names its stage after it
        a, sa = self.begin("anon-5c39ae156d550472", "anon5c39")
        b, sb = self.begin("anon-a405634e61575267", "anona405")
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])

    def test_a_short_form_of_another_id_is_a_difference(self):
        a, sa = self.begin("anon-5c39ae156d550472", "anon5c39")
        for sid8, st in (("anon5c39", "anona405"), ("anona405", "anon5c39"), ("anona406", "anona406")):
            b, sb = self.begin("anon-a405634e61575267", sid8, st)
            self.assertNotEqual(diff(a, sa, b, sb, "compare"), [], (sid8, st))


class Durations(unittest.TestCase):
    """Durations the call measured, by structure (a row's ev, a checkpoint_ms object), bounded
    by the calls' run times in a replay (the test records ran 200 ms; slack 100 ms)."""

    def pair(self, a_out, b_out, path=None, mode="replay", el_a=200, el_b=200):
        sa, sb = Mem(), Mem()
        if path:
            a, b = rec(sa, post=[fentry(sa, path, a_out)]), rec(sb, post=[fentry(sb, path, b_out)])
        else:
            a, b = rec(sa, stdout=a_out), rec(sb, stdout=b_out)
        a["clock"]["elapsed_ms"], b["clock"]["elapsed_ms"] = el_a, el_b
        return diff(a, sa, b, sb, mode)

    def test_measured_set_aside_type_kept(self):
        for mode in ("replay", "compare"):
            self.assertEqual(self.pair(b'{"ev":"measure","ms":30}\n{"ev":"queue_add","ms":120}\n', b'{"ev":"measure","ms":33}\n{"ev":"queue_add","ms":7}\n',
                                       "$WATCH/$SID.classic.jsonl", mode), [], mode)
            self.assertEqual(self.pair(b'{"checkpoint_ms":{"git":28,"evidence":203}}', b'{"checkpoint_ms":{"git":30,"evidence":0}}', mode=mode), [], mode)
            self.assertEqual(self.pair(b'{"ev":"checkpoint","checkpoint_ms":{"git":28}}\n', b'{"ev":"checkpoint","checkpoint_ms":{"git":3}}\n',
                                       "$WATCH/$SID.classic.jsonl", mode), [], mode)
            self.assertNotEqual(self.pair(b'{"ev":"measure","ms":30}\n', b'{"ev":"measure","ms":"30"}\n', mode=mode), [], mode)

    def test_fixture_duration_under_the_name_ms_is_compared(self):
        # reconcile.json's boundary list holds the transcript fixture's durationMs as `ms`
        for mode in ("replay", "compare"):
            self.assertNotEqual(self.pair(b'{"bounds":[{"e":1792794000,"ms":55960,"pre":1000}]}\n', b'{"bounds":[{"e":1792794000,"ms":0,"pre":1000}]}\n',
                                          "$WATCH/$SID/reconcile.json", mode), [], mode)
            self.assertNotEqual(self.pair(b'{"bounds":[{"ms":120}]}\n', b'{"bounds":[{"ms":90}]}\n', "$WATCH/$SID/reconcile.json", mode), [], mode)
            # a fixture row of another event (run.pl's `sweep` rows) and an ms in no row
            self.assertNotEqual(self.pair(b'{"ev":"sweep","ms":10}\n', b'{"ev":"sweep","ms":11}\n', "$WATCH/$SID.classic.jsonl", mode), [], mode)
            self.assertNotEqual(self.pair(b'{"ms":1234}\n', b'{"ms":0}\n', mode=mode), [], mode)

    def test_only_the_rows_own_ms(self):
        # the `ms` of a listed row is its own member; one inside an object nested in the row is
        # compared exactly (no helper row nests one today)
        rows = "$WATCH/$SID.classic.jsonl"
        for mode in ("replay", "compare"):
            self.assertNotEqual(self.pair(b'{"ev":"measure","x":{"ms":5}}\n', b'{"ev":"measure","x":{"ms":40}}\n', rows, mode), [], mode)
            self.assertNotEqual(self.pair(b'{"ev":"measure","x":[{"ms":5}]}\n', b'{"ev":"measure","x":[{"ms":40}]}\n', rows, mode), [], mode)
            self.assertNotEqual(self.pair(b'{"ev":"measure","x":{"ms":5}}', b'{"ev":"measure","x":{"ms":40}}', mode=mode), [], mode)
            self.assertEqual(self.pair(b'{"ev":"measure","ms":5,"x":{"y":1}}\n', b'{"ev":"measure","ms":40,"x":{"y":1}}\n', rows, mode), [], mode)
            # a checkpoint_ms object nested in a listed row is still set aside (the `under` part)
            self.assertEqual(self.pair(b'{"ev":"checkpoint","checkpoint_ms":{"git":28}}\n', b'{"ev":"checkpoint","checkpoint_ms":{"git":3}}\n',
                                       rows, mode), [], mode)

    def test_longer_than_the_call_is_compared_in_a_replay(self):
        rows = "$WATCH/$SID.classic.jsonl"
        self.assertNotEqual(self.pair(b'{"ev":"measure","ms":12}\n', b'{"ev":"measure","ms":9999999}\n', rows), [])
        self.assertNotEqual(self.pair(b'{"ev":"measure","ms":12}\n', b'{"ev":"measure","ms":-1}\n', rows), [])
        self.assertNotEqual(self.pair(b'{"checkpoint_ms":{"git":28}}', b'{"checkpoint_ms":{"git":"28"}}'), [])
        self.assertNotEqual(self.pair(b'{"checkpoint_ms":{"git":28}}', b'{"checkpoint_ms":{"git":5000}}'), [])
        # the bound is the longer call's: a row from before the call that both sides hold, with
        # an ms between the two calls' run times, is set aside on both
        self.assertEqual(self.pair(b'{"ev":"measure","ms":450}\n', b'{"ev":"measure","ms":450}\n', rows, el_a=200, el_b=600), [])
        self.assertEqual(self.pair(b'{"ev":"measure","ms":450}\n', b'{"ev":"measure","ms":610}\n', rows, el_a=200, el_b=600), [])
        # between two recordings there is no bound
        self.assertEqual(self.pair(b'{"ev":"measure","ms":12}\n', b'{"ev":"measure","ms":9999999}\n', rows, "compare"), [])

    def test_a_copied_duration_is_compared_in_a_replay(self):
        rows = "$WATCH/$SID/compactions.jsonl"
        a, b = b'{"ev":"compaction","checkpoint_ms":{"git":28}}\n', b'{"ev":"compaction","checkpoint_ms":{"git":3}}\n'
        self.assertNotEqual(self.pair(a, b, rows), [])
        self.assertEqual(self.pair(a, b, rows, "compare"), [])

    def test_budget_compared(self):
        self.assertNotEqual(self.pair(b'{"budget_ms":2000}', b'{"budget_ms":2500}'), [])


class FixtureUuid(unittest.TestCase):
    def two(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, pre=[fentry(sa, "$TMP/proj/$SID.jsonl", b'{"uuid":"u-95a662bd9c16","logicalParentUuid":"p-180acd9c"}\n')],
                stdout=b'{"u":"u-95a662bd9c16"}')
        b = rec(sb, pre=[fentry(sb, "$TMP/proj/$SID.jsonl", b'{"uuid":"u-00b5f00b0f49","logicalParentUuid":"p-3876cb64"}\n')],
                stdout=b'{"u":"u-00b5f00b0f49"}')
        return a, sa, b, sb

    def test_between_recordings(self):
        self.assertEqual(diff(*self.two(), mode="compare"), [])

    def test_exact_in_a_replay(self):
        self.assertNotEqual(diff(*self.two(), mode="replay"), [])


class AlertId(unittest.TestCase):
    def test_between_recordings_only(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$WATCH/$SID.alerts.jsonl", b'{"alert_id":"a01-c4ebe3bf"}\n'),
                          fentry(sa, "$WATCH/$SID/alerts/a01-c4ebe3bf", b"")])
        b = rec(sb, post=[fentry(sb, "$WATCH/$SID.alerts.jsonl", b'{"alert_id":"a01-39da34d0"}\n'),
                          fentry(sb, "$WATCH/$SID/alerts/a01-39da34d0", b"")])
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])
        self.assertNotEqual(diff(a, sa, b, sb, "replay"), [])


class RedactedTemp(unittest.TestCase):
    """The redaction marker plus the rest of this side's own $TMP (up to tmp_name) is masked;
    the path after it, an empty tail and any other text after a marker are compared."""
    REAL_B = "/private/var/folders/zz/x/T/replay-ab12cd34/ppppp/c24"

    def two(self, out_a, out_b, real_b=REAL_B):
        sa, sb = Mem(), Mem()
        a = rec(sa, stdout=out_a)
        a["tmp_name"] = "c24"
        a["lens"]["TMP"] = 96
        b = act(sb, stdout=out_b, tmp_real=real_b, tmp_name="c24")
        return diff(a, sa, b, sb)

    def test_own_temp_paths_set_aside(self):
        self.assertEqual(self.two(b'{"cwd":"[redacted:high-entropy].Ab3dE5gH7j/store-h-6837-c0ffee/c24/example-repo"}',
                                  b'{"cwd":"[redacted:high-entropy]-ab12cd34/ppppp/c24/example-repo"}'), [])

    def test_the_path_after_the_temp_folder_is_compared(self):
        self.assertNotEqual(self.two(b'{"p":"[redacted:high-entropy].Ab3dE5gH7j/store-h-1-7f/c24/right.md"}',
                                     b'{"p":"[redacted:high-entropy]-ab12cd34/ppppp/c24/WRONG.md"}'), [])

    def test_under_redaction_is_caught(self):
        # a span that ended too early leaves secret bytes after the marker (PRIV-08, AT-E-04)
        self.assertNotEqual(self.two(b"line1\n[redacted:high-entropy]\nline3\n",
                                     b"line1\n[redacted:high-entropy]Qx7Lp2Vb9Zr4\nline3\n"), [])
        self.assertNotEqual(self.two(b"tok [redacted:high-entropy] end\n", b"tok [redacted:high-entropy]ghp_x1y2z3 end\n"), [])

    def test_over_redaction_is_caught(self):
        self.assertNotEqual(self.two(b'{"p":"[redacted:high-entropy].Ab3dE5gH7j/store-h-1-7f/c24/x.md"}',
                                     b'{"p":"[redacted:high-entropy]"}'), [])

    def test_a_tail_that_is_not_the_replays_temp_path_is_caught(self):
        self.assertNotEqual(self.two(b'{"p":"[redacted:high-entropy].Ab3dE5gH7j/store-h-1-7f/c24/x.md"}',
                                     b'{"p":"[redacted:high-entropy]SECRETSECRET/c24/x.md"}'), [])

    def test_between_two_recordings(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, stdout=b'{"cwd":"[redacted:high-entropy].Kl9mN0pQ1r/store-h-68274-decade/c26/example-repo"}')
        b = rec(sb, stdout=b'{"cwd":"[redacted:high-entropy].St2uV4wX6y/store-h-7012-1b2c3d/c26/example-repo"}')
        for r in (a, b):
            r["tmp_name"], r["lens"]["TMP"] = "c26", 96
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])


class Masks(unittest.TestCase):
    def test_temp_names(self):
        sa, sb = Mem(), Mem()
        a = rec(sa)
        a["stderr"] = {"sha": sa.put(b"open x_retry.md.publish-45866-756933: Permission denied\n")}
        b = rec(sb)
        b["stderr"] = {"sha": sb.put(b"open x_retry.md.publish-21539-110584: Permission denied\n")}
        self.assertEqual(diff(a, sa, b, sb), [])
        b["stderr"] = {"sha": sb.put(b"open y_retry.md.publish-21539-110584: Permission denied\n")}
        self.assertNotEqual(diff(a, sa, b, sb), [])
        # which kind of temporary file (another write path) is still compared
        b["stderr"] = {"sha": sb.put(b"open x_retry.md.tmp-21539-110584: Permission denied\n")}
        self.assertNotEqual(diff(a, sa, b, sb), [])
        a["stderr"] = {"sha": sa.put(b"open x_retry.md.tmp-45866-756933: Permission denied\n")}
        self.assertEqual(diff(a, sa, b, sb), [])


def classic_end(ends):
    """A reconcile.json whose classic log offset is past the log's last row (a side's own)."""
    return b'{"classic":{"off":%d}}' % ends[-1]


class NumberGivenAgain(unittest.TestCase):
    """file-identity: ext4 gives a removed file's number to the next new one, NTFS never does."""

    def side(self, store, new, named, gone=700001):
        r = rec(store, pre=[fentry(store, "$TMP/w/gone.md", b"g", ino=gone, dev=1)],
                post=[fentry(store, "$TMP/w/new.jsonl", b"n", ino=new, dev=1),
                      fentry(store, "$TMP/w/state.json", b'{"ino":%d}' % named, ino=700009, dev=1)])
        r["post"]["removed"] = ["$TMP/w/gone.md"]
        return r

    def test_the_file_that_is_there_is_meant(self):
        for new, named, same in ((700002, 700002, True), (700003, 700003, True), (700002, 700003, False)):
            sa, sb = Mem(), Mem()
            d = diff(self.side(sa, 700001, 700001), sa, self.side(sb, new, named, 700003), sb)
            self.assertEqual(not d, same, d)


class MaskedWidth(unittest.TestCase):
    """masked-width: the log folder's size (watch_mb.mb, in MB) moves with the widths of the pids
    and inodes its files hold, which the pid and file-identity rules mask in each file."""
    MB = 1048576.0

    def side(self, store, pid, ino, total):
        rows = fentry(store, "$WATCH/$SID.classic.jsonl", b'{"ev":"x","pid":%d}\n{"ev":"y","pid":%d}\n' % (pid, pid))
        scan = fentry(store, "$WATCH/$SID/gsd-scan.json", b'{"ino":%d,"dev":16777229,"offset":116}' % ino)
        off = fentry(store, "$WATCH/$SID/offsets/$SID.t.jsonl.off",
                     b'{"session":{"watch_mb":{"mb":%r,"quota_mb":50}}}' % (total / self.MB))
        # the transcript the scan names by inode (the file-identity rule masks a listed inode)
        tr = fentry(store, "$WATCH/$SID.t.jsonl", b"{}\n", ino=ino, dev=16777229)
        return [rows, scan, off, tr]

    def test_widths_explain_the_total(self):
        sa, sb = Mem(), Mem()
        # two pid members one digit wider and an inode two digits narrower: |+2 - 2| = 0 .. 4 bytes
        a = rec(sa, post=self.side(sa, 7779, 2266375675, 2805))
        b = rec(sb, post=self.side(sb, 42374, 22663756, 2807))
        used = {}
        self.assertEqual(normalize.diff_records(a, sa, b, sb, RULES, used, mode="compare"), [])
        self.assertTrue(used.get("masked-width"))
        b = rec(sb, post=self.side(sb, 42374, 22663756, 2805 + 5))     # 5 bytes: more than 2*1 + 1*2
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])

    def test_equal_widths_leave_no_room(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=self.side(sa, 4242, 123456789, 2805))
        b = rec(sb, post=self.side(sb, 4343, 987654321, 2806))
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])
        b = rec(sb, post=self.side(sb, 4343, 987654321, 2805))
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])

    def test_a_durations_width_explains_the_total(self):
        # AT-C-08: a stop_timing row's ms of 99 in one run and 106 in the other moves the log's
        # size by a byte; two bytes more than that do not pass
        def side(store, ms, total):
            out = self.side(store, 4242, 123456789, total)
            out[0] = fentry(store, "$WATCH/$SID.classic.jsonl",
                            b'{"ev":"stop_timing","pid":4242,"ms":%d,"start_ms":42}\n' % ms)
            return out
        sa, sb = Mem(), Mem()
        a = rec(sa, post=side(sa, 99, 2805))
        self.assertEqual(diff(a, sa, rec(sb, post=side(sb, 106, 2806)), sb, "compare"), [])
        # 2809: its mb text has the 21 characters 2805's has, so only the duration's byte counts
        self.assertNotEqual(diff(a, sa, rec(sb, post=side(sb, 106, 2809)), sb, "compare"), [])

    def test_checkpoint_durations_and_the_earlier_total_explain_the_total(self):
        # AT-P5-05: a checkpoint writes checkpoint_ms into the classic log and the
        # checkpoint file, total 115 in one run and 87 in the other (a byte in each file); the
        # earlier total's own text (watch_mb.mb) is 21 characters in one and 19 in the other
        def side(store, total_ms, total, earlier):
            out = self.side(store, 4242, 123456789, total)
            ck = b'"checkpoint_ms":{"git":46,"total":%d}' % total_ms
            out[0] = fentry(store, "$WATCH/$SID.classic.jsonl", b'{"ev":"checkpoint",%s}\n' % ck)
            out.append(fentry(store, "$WATCH/$SID/checkpoint/1a2b3c4d.json", b'{%s}' % ck))
            out.append(fentry(store, "$WATCH/$SID/offsets/$SID.u.jsonl.off",
                              b'{"session":{"watch_mb":{"mb":%r}}}' % (earlier / self.MB)))
            return out
        sa, sb = Mem(), Mem()
        a = rec(sa, post=side(sa, 115, 2805, 2805))
        used = {}
        self.assertEqual(normalize.diff_records(a, sa, rec(sb, post=side(sb, 87, 2807, 2805)), sb, RULES, used,
                                                mode="compare"), [])
        self.assertTrue(used.get("masked-width"))
        # the same durations' widths: 2 bytes more is a difference
        self.assertNotEqual(diff(a, sa, rec(sb, post=side(sb, 115, 2807, 2805)), sb, "compare"), [])
        # an earlier total of 19 characters (2808) against 21, in one file: 2 bytes, not 4 (the
        # count-times-spread bound, two mb texts on the wider side 2 apart, allowed 4)
        a = rec(sa, post=side(sa, 115, 2805, 2806))
        self.assertEqual(diff(a, sa, rec(sb, post=side(sb, 115, 2807, 2808)), sb, "compare"), [])
        self.assertNotEqual(diff(a, sa, rec(sb, post=side(sb, 115, 2809, 2808)), sb, "compare"), [])
        self.assertNotEqual(diff(a, sa, rec(sb, post=side(sb, 115, 2810, 2808)), sb, "compare"), [])

    def test_many_duration_rows_allow_only_their_own_width_difference(self):
        # AT-M5-08#103/55: 55 stop_timing rows whose ms and start_ms are 2 or 3
        # digits; count times spread allowed 110 bytes, so a total off by 64 passed. The bound
        # is the widths each side's files hold: here one row's ms is a digit wider on side b
        def side(store, wide, total):
            out = self.side(store, 4242, 123456789, total)
            rows = b"".join(b'{"ev":"stop_timing","pid":4242,"ms":%d,"start_ms":%d}\n'
                            % (99 if i % 2 else 42, 12 if i % 3 else 345) for i in range(55))
            if wide:
                rows += b'{"ev":"stop_timing","pid":4242,"ms":100,"start_ms":12}\n'
            else:
                rows += b'{"ev":"stop_timing","pid":4242,"ms":99,"start_ms":12}\n'
            out[0] = fentry(store, "$WATCH/$SID.classic.jsonl", rows)
            return out
        sa, sb = Mem(), Mem()
        a = rec(sa, post=side(sa, False, 2805))
        used = {}
        self.assertEqual(normalize.diff_records(a, sa, rec(sb, post=side(sb, True, 2806)), sb, RULES, used,
                                                mode="compare"), [])
        self.assertTrue(used.get("masked-width"))
        # planted: the folder's total 64 bytes off (2869: its mb text has 21 characters too)
        self.assertNotEqual(diff(a, sa, rec(sb, post=side(sb, True, 2805 + 64)), sb, "compare"), [])
        self.assertNotEqual(diff(a, sa, rec(sb, post=side(sb, True, 2809)), sb, "compare"), [])

    def test_widths_in_two_files_do_not_cancel(self):
        # a pid a digit wider in one file and a digit narrower in another: each file's
        # difference counts (2 bytes), not their sum (0)
        def side(store, p1, p2, total):
            out = self.side(store, p1, 123456789, total)
            out.append(fentry(store, "$WATCH/$SID/lock.json", b'{"pid":%d}' % p2))
            return out
        sa, sb = Mem(), Mem()
        a = rec(sa, post=side(sa, 4242, 42424, 2805))
        self.assertEqual(diff(a, sa, rec(sb, post=side(sb, 42424, 4242, 2807)), sb, "compare"), [])


class LenShift(unittest.TestCase):
    def counted(self, store, n):
        # a file whose text holds n $TMP paths: its byte count shifts by n * the length difference
        return fentry(store, "$TMP/w/text.md", b"".join(b"see $TMP/x%d\n" % i for i in range(n)))

    def test_between_recordings_with_other_tmp_lengths(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, tmp_len=94, stdout=b'{"bytes":2496}', post=[self.counted(sa, 1)])
        b = rec(sb, tmp_len=95, stdout=b'{"bytes":2497}', post=[self.counted(sb, 1)])
        used = {}
        self.assertEqual(normalize.diff_records(a, sa, b, sb, RULES, used, mode="compare"), [])
        self.assertEqual(used.get("len-shift"), 1)     # counted when it decided
        b = rec(sb, tmp_len=95, stdout=b'{"bytes":2495}', post=[self.counted(sb, 1)])
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])

    def test_a_shift_no_text_explains_is_caught(self):
        # tmp lengths 1 apart: 64 bytes more is not 64 temp paths when no text holds 64
        sa, sb = Mem(), Mem()
        a = rec(sa, tmp_len=94, stdout=b'{"bytes":2496,"offset":100}', post=[self.counted(sa, 3)])
        b = rec(sb, tmp_len=95, stdout=b'{"bytes":2560,"offset":100}', post=[self.counted(sb, 3)])
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])
        b = rec(sb, tmp_len=95, stdout=b'{"bytes":2496,"offset":130}', post=[self.counted(sb, 3)])
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])
        b = rec(sb, tmp_len=95, stdout=b'{"bytes":2499,"offset":102}', post=[self.counted(sb, 3)])
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])

    def test_offset_past_durations_of_other_widths(self):
        # two recordings with equal $TMP lengths: a measure row's "ms":42 against "ms":4 moves
        # an offset into that log (reconcile.json's classic.off) by one byte (AT-IC-02, AT-M5-10)
        def log(store, ms):
            rows = b'{"ev":"session","sid":"s"}\n{"ev":"measure","ms":%d,"pre":10}\n' % ms
            return fentry(store, "$WATCH/$SID.classic.jsonl", rows), len(rows)

        def side(store, ms, off=None):
            e, n = log(store, ms)
            return rec(store, post=[e, fentry(store, "$WATCH/$SID/reconcile.json", b'{"classic":{"off":%d}}' % (n if off is None else off))])
        sa, sb = Mem(), Mem()
        used = {}
        self.assertEqual(normalize.diff_records(side(sa, 42), sa, side(sb, 4), sb, RULES, used, mode="compare"), [])
        self.assertEqual(used.get("len-shift"), 1)
        # a move longer than the widths explain is caught
        self.assertNotEqual(diff(side(sa, 42), sa, side(sb, 4, off=58), sb, "compare"), [])
        self.assertNotEqual(diff(side(sa, 42), sa, side(sb, 42, off=60), sb, "compare"), [])
        # in a replay too: the call wrote the row, under load with another width (AT-M3-15)
        self.assertEqual(diff(side(sa, 9), sa, side(sb, 10), sb, "replay"), [])
        self.assertNotEqual(diff(side(sa, 9), sa, side(sb, 10, off=62), sb, "replay"), [])
        # a byte count (an `exact` key) gets no such slack
        a = rec(sa, post=[log(sa, 42)[0]], stdout=b'{"bytes":66}')
        b = rec(sb, post=[log(sb, 4)[0]], stdout=b'{"bytes":65}')
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])

    # the classic log of the next tests: a session row (27 bytes, or with `head` in it), then a
    # measure row per entry of ms (each 32 bytes plus the width of its ms)
    SESSION = b'{"ev":"session","sid":"s"}\n'

    def offsets(self, store, ms, recon, head=None, stdout=b"", wcache=None, **kw):
        """A record whose classic log holds measure rows with these ms, and a reconcile.json made
        by recon(ends), ends the raw byte position past each row (ends[0]: past the session row);
        wcache likewise for the watch cache's state.json."""
        rows = [self.SESSION if head is None else head] + [b'{"ev":"measure","ms":%d,"n":1}\n' % m for m in ms]
        raw = lambda r: len(r.replace(b"$TMP", b"x" * kw.get("tmp_len", 60)))     # noqa: E731
        ends = [sum(raw(r) for r in rows[:i + 1]) for i in range(len(rows))]
        post = [fentry(store, "$WATCH/$SID.classic.jsonl", b"".join(rows)),
                fentry(store, "$WATCH/$SID/reconcile.json", recon(ends))]
        if wcache:
            post.append(fentry(store, "$WATCH/$SID/watch-cache/state.json", wcache(ends)))
        return rec(store, post=post, stdout=stdout, **kw)

    def caught(self, ms_a, ms_b, recon_a, recon_b, mode="replay", **kw):
        sa, sb = Mem(), Mem()
        return diff(self.offsets(sa, ms_a, recon_a, **kw), sa, self.offsets(sb, ms_b, recon_b, **kw), sb, mode)

    def test_offset_moves_by_the_signed_widths_before_it(self):
        classic = lambda d=0: lambda e: b'{"classic":{"off":%d}}' % (e[-1] + d)     # noqa: E731
        for mode in ("replay", "compare"):
            # a fast side (ms 4 against 42): the offset past the row is one less, nothing else
            self.assertEqual(self.caught([42], [4], classic(), classic(), mode), [])
            # the right size of move in the wrong direction (+1 where -1 is right)
            self.assertNotEqual(self.caught([42], [4], classic(), classic(2), mode), [])
            # a stale offset: the recorded one, though the row before it got narrower; the
            # reconcile.json bytes are then the recorded ones, and are still compared
            self.assertNotEqual(self.caught([42], [4], classic(), classic(1), mode), [])
            # widths that cancel out (42, 4 against 4, 42) allow no move past both rows
            self.assertEqual(self.caught([42, 4], [4, 42], classic(), classic(), mode), [])
            self.assertNotEqual(self.caught([42, 4], [4, 42], classic(), classic(2), mode), [])
            self.assertNotEqual(self.caught([42, 4], [4, 42], classic(), classic(-2), mode), [])
            # between the two rows: moved by the first row's difference only
            mid = lambda d=0: lambda e: b'{"classic":{"off":%d}}' % (e[1] + d)     # noqa: E731
            self.assertEqual(self.caught([42, 4], [4, 42], mid(), mid(), mode), [])
            self.assertNotEqual(self.caught([42, 4], [4, 42], mid(), mid(1), mode), [])

    def test_offset_before_the_changed_row_stays(self):
        # the call read the log, then wrote a row with another width (AT-M3-15's sweep_evidence
        # after reconcile read the classic log): the offset does not move
        before = lambda d=0: lambda e: b'{"classic":{"off":%d}}' % (e[0] + d)     # noqa: E731
        for mode in ("replay", "compare"):
            self.assertEqual(self.caught([42], [132], before(), before(), mode), [])
            self.assertNotEqual(self.caught([42], [132], before(), before(1), mode), [])
            self.assertNotEqual(self.caught([42], [4], before(), before(-1), mode), [])

    def test_offset_into_a_text_without_durations_gets_no_move(self):
        # a transcript offset (reconcile.json's main.off, the offsets file, a sweep row's
        # to_off) or one on stdout: the classic log's widths do not move it
        both = lambda d=0: lambda e: b'{"classic":{"off":%d},"main":{"off":611}}' % (e[-1] + d)     # noqa: E731
        main = lambda d: lambda e: b'{"classic":{"off":%d},"main":{"off":%d}}' % (e[-1], 611 + d)     # noqa: E731
        for mode in ("replay", "compare"):
            self.assertEqual(self.caught([42], [4], both(), both(), mode), [])
            self.assertNotEqual(self.caught([42], [43], both(), main(1), mode), [])
            self.assertNotEqual(self.caught([42], [4], both(), main(1), mode), [])
            self.assertNotEqual(self.caught([42] * 7, [4] * 7, both(), main(7), mode), [])
            self.assertNotEqual(self.caught([42], [4], both(), main(-1), mode), [])
            off = lambda n: lambda e: b'{"classic":{"off":%d},"offset":%d}' % (e[-1], n)     # noqa: E731
            self.assertNotEqual(self.caught([42], [4], off(611), off(610), mode), [])
            sa, sb = Mem(), Mem()
            a = self.offsets(sa, [42], classic_end, stdout=b'{"offset":611}')
            b = self.offsets(sb, [4], classic_end, stdout=b'{"offset":612}')
            self.assertNotEqual(diff(a, sa, b, sb, mode), [])
            b = self.offsets(sb, [4], classic_end, stdout=b'{"offset":611}')
            self.assertEqual(diff(a, sa, b, sb, mode), [])

    def test_watch_cache_offset_into_the_classic_log(self):
        src = lambda d=0: lambda e: b'{"src":{"classic":{"off":%d},"alerts":{"off":5}}}' % (e[-1] + d)     # noqa: E731
        sa, sb = Mem(), Mem()
        a = self.offsets(sa, [42], classic_end, wcache=src())
        self.assertEqual(diff(a, sa, self.offsets(sb, [4], classic_end, wcache=src()), sb), [])
        self.assertNotEqual(diff(a, sa, self.offsets(sb, [4], classic_end, wcache=src(1)), sb), [])
        self.assertNotEqual(diff(a, sa, self.offsets(sb, [4], classic_end, wcache=src(-1)), sb), [])
        # the alerts log holds no duration: its offset gets no move
        alerts = lambda e: b'{"src":{"classic":{"off":%d},"alerts":{"off":4}}}' % e[-1]     # noqa: E731
        self.assertNotEqual(diff(a, sa, self.offsets(sb, [4], classic_end, wcache=alerts), sb), [])

    def test_positions_count_placeholders_as_their_values(self):
        # $TMP in the session row stands for 60 bytes (lens): the offset past the row is a raw
        # position, and the measure row's change of width moves it
        head = b'{"ev":"session","cwd":"$TMP/w"}\n'
        self.assertEqual(self.caught([42], [4], classic_end, classic_end, head=head), [])
        self.assertNotEqual(self.caught([42], [4], classic_end, lambda e: b'{"classic":{"off":%d}}' % (e[-1] + 1), head=head), [])
        # a placeholder of unknown length before the changed row: its position is not known, so
        # the offset gets no move, and a moved one is a difference (never a wrong pass)
        head = b'{"ev":"session","host":"$HOST"}\n'
        self.assertNotEqual(self.caught([42], [4], classic_end, classic_end, head=head), [])
        self.assertEqual(self.caught([42], [4], classic_end, lambda e: b'{"classic":{"off":%d}}' % (e[-1] + 1), head=head), [])

    def test_offset_with_a_tmp_part_and_a_duration_move(self):
        # two recordings whose $TMP lengths differ by 1, with one $TMP path in the log before the
        # offset: the offset moves by that and by the measure row's width difference
        head = b'{"ev":"session","cwd":"$TMP/w"}\n'
        sa, sb = Mem(), Mem()
        a = self.offsets(sa, [42], classic_end, head=head, tmp_len=60)
        b = self.offsets(sb, [4], classic_end, head=head, tmp_len=61)
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])
        b = self.offsets(sb, [4], lambda e: b'{"classic":{"off":%d}}' % (e[-1] + 1), head=head, tmp_len=61)
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])

    def test_exact_with_equal_lengths_and_in_a_replay(self):
        sa, sb = Mem(), Mem()
        self.assertNotEqual(diff(rec(sa, tmp_len=94, stdout=b'{"bytes":2496}'), sa, rec(sb, tmp_len=94, stdout=b'{"bytes":2497}'), sb, "compare"), [])
        self.assertNotEqual(diff(rec(sa, tmp_len=94, stdout=b'{"bytes":2496}'), sa, rec(sb, tmp_len=95, stdout=b'{"bytes":2497}'), sb, "replay"), [])


class TypedCheckAfterKeys(unittest.TestCase):
    def test_nonce_in_a_key_is_no_type_difference(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$WATCH/$SID/dispatch/7402c467.json", b'{"nonce":"7402c467"}'),
                          fentry(sa, "$WATCH/$SID/watch-cache/state.json", b'{"dir":{"dispatch":{"7402c467.json":1}}}')])
        b = rec(sb, post=[fentry(sb, "$WATCH/$SID/dispatch/96ae084f.json", b'{"nonce":"96ae084f"}'),
                          fentry(sb, "$WATCH/$SID/watch-cache/state.json", b'{"dir":{"dispatch":{"96ae084f.json":1}}}')])
        self.assertEqual(diff(a, sa, b, sb), [])
        b = rec(sb, post=[fentry(sb, "$WATCH/$SID/dispatch/96ae084f.json", b'{"nonce":"96ae084f"}'),
                          fentry(sb, "$WATCH/$SID/watch-cache/state.json", b'{"dir":{"dispatch":{"96ae084f.json":"1"}}}')])
        self.assertTrue(any("JSON type" in x for x in diff(a, sa, b, sb)))


class ContentHash(unittest.TestCase):
    def two(self, named_b=None):
        sa, sb = Mem(), Mem()
        raw_a, raw_b = b"cwd /rec-a/tmp/w\n", b"cwd /rec-bb/tmp/w\n"     # the bytes the call saw
        ea = fentry(sa, "$TMP/a.txt", b"cwd $TMP/w\n")
        ea["raw256"] = callrec.sha256(raw_a)
        eb = fentry(sb, "$TMP/a.txt", b"cwd $TMP/w\n")
        eb["raw256"] = callrec.sha256(raw_b)
        other = fentry(sb, "$TMP/b.txt", b"other\n")
        other["raw256"] = callrec.sha256(b"other\n")
        ma = fentry(sa, "$TMP/MANIFEST.tsv", "a.txt\t{}\t{}\n".format(ea["raw256"], ea["raw256"][:8]).encode())
        d = named_b or eb["raw256"]
        mb = fentry(sb, "$TMP/MANIFEST.tsv", "a.txt\t{}\t{}\n".format(d, d[:8]).encode())
        return rec(sa, post=[ea, ma]), sa, rec(sb, post=[eb, other, mb]), sb

    def test_digest_of_the_same_file(self):
        a, sa, b, sb = self.two()
        self.assertEqual([x for x in diff(a, sa, b, sb) if "MANIFEST" in x], [])

    def test_digest_of_another_file_is_a_difference(self):
        a, sa, b, sb = self.two(named_b=callrec.sha256(b"other\n"))
        self.assertTrue(any("MANIFEST" in x for x in diff(a, sa, b, sb)))


class CallArgs(unittest.TestCase):
    def test_stage_folder_in_the_arguments(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=stage(sa, "5e55a001"), call=("publish", "--stage", "$ROOT/repo/LAB-7/.staging/11111111-5e55a001"))
        b = rec(sb, post=stage(sb, "3402b574"), call=("publish", "--stage", "$ROOT/repo/LAB-7/.staging/11111111-3402b574"))
        self.assertEqual(diff(a, sa, b, sb, "compare"), [])
        b = rec(sb, post=stage(sb, "3402b574"), call=("stamp", "--stage", "$ROOT/repo/LAB-7/.staging/11111111-3402b574"))
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])


class PathsKeepTestClockStamps(unittest.TestCase):
    def test_two_handoffs_stay_two(self):
        # file names stamped on the test clock are not real-clock times: they stay, and two
        # files never pair up wrongly
        sa, sb = Mem(), Mem()
        files = [("$ROOT/repo/LAB-7/2026-10-21_09-00-00_11111111_retry.md", b"nonce: 0a0a0a0a\n"),
                 ("$ROOT/repo/LAB-7/2026-10-21_10-00-00_11111111_retry.md", b"nonce: 0b0b0b0b\n")]
        a = rec(sa, post=[fentry(sa, p, d) for p, d in files])
        b = rec(sb, t0=T0 + 50000, post=[fentry(sb, p, d) for p, d in files])
        self.assertEqual(diff(a, sa, b, sb), [])
        b = rec(sb, t0=T0 + 50000, post=[fentry(sb, files[0][0], files[1][1]), fentry(sb, files[1][0], files[0][1])])
        self.assertNotEqual(diff(a, sa, b, sb), [])

    def test_real_clock_stamp_in_a_name(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, t0=T0, post=[fentry(sa, "$ROOT/c73/general/compact/2026-10-23_22-15-25_11111111_c1-aa0000.md", b"x\n")])
        b = rec(sb, t0=T0 + 50000, post=[fentry(sb, "$ROOT/c73/general/compact/2026-10-24_12-08-45_11111111_c1-aa0000.md", b"x\n")])
        self.assertEqual(diff(a, sa, b, sb), [])


class RealClockAge(unittest.TestCase):
    """locate's age line in a no-clock call: the age _age prints for the date line and each
    side's own clock, number, unit and tier."""
    DATE = T0 - int(2.997 * 86400)        # AT-RM-14 #176/8/1: recorded at 2.997 days

    def out(self, age, date=None):
        d = iso_at(self.DATE if date is None else date)
        return ("relation: other\nage: " + age + "\nintegrity: ok\ndate: " + d + "\n").encode()

    def pair(self, a_out, b_out, tb=T0 + 5 * 86400, now=None):
        sa, sb = Mem(), Mem()
        return rdiff(rec(sa, stdout=a_out, now=now), sa, act(sb, stdout=b_out, t0=tb, now=now), sb)

    def test_the_age_due_on_each_sides_clock(self):
        self.assertEqual(normalize.locate_age(int(2.997 * 86400)), "2d T2")
        # replayed 5 days later: 7.997 days, past T2's 7 days
        self.assertEqual(self.pair(self.out("2d T2"), self.out("7d T3")), [])
        self.assertEqual(self.pair(self.out("2d T2"), self.out("2d T2"), tb=T0), [])
        sa, sb = Mem(), Mem()
        self.assertEqual(diff(rec(sa, stdout=self.out("2d T2")), sa, rec(sb, stdout=self.out("3d T2"), t0=T0 + 86400), sb, "compare"), [])

    def test_a_wrong_number_unit_or_tier_is_caught(self):
        for wrong in ("48h T2", "9d T2", "7d T2", "8d T3", "191h T1"):
            self.assertNotEqual(self.pair(self.out("2d T2"), self.out(wrong)), [], wrong)
        # replayed the same day: the recording's own value, in the other unit
        self.assertNotEqual(self.pair(self.out("2d T2"), self.out("71h T2"), tb=T0), [])
        # a recording whose line does not fit its own clock is no longer set aside either
        self.assertNotEqual(self.pair(self.out("3d T2"), self.out("7d T3")), [])

    def test_no_date_line_and_test_clock_compared_exactly(self):
        self.assertNotEqual(self.pair(b"age: 2d T2\n", b"age: 7d T3\n"), [])
        self.assertNotEqual(self.pair(self.out("2d T2"), self.out("3d T2"), now=SEAM), [])


class CompareOnly(unittest.TestCase):
    """Rules for the fixture's own randomness: between two recordings, never in a replay."""

    def both(self, a, sa, b, sb):
        return diff(a, sa, b, sb, "compare"), diff(a, sa, b, sb, "replay")

    def test_drawn_digest(self):
        sa, sb = Mem(), Mem()
        da, db = "d2441b3b" + "1" * 56, "9c56ed61" + "2" * 56
        a = rec(sa, stdout="withheld - 627 {}\n".format(da[:8]).encode(), post=[fentry(sa, "$TMP/e.jsonl", json.dumps({"sha256": da}).encode())])
        b = rec(sb, stdout="withheld - 627 {}\n".format(db[:8]).encode(), post=[fentry(sb, "$TMP/e.jsonl", json.dumps({"sha256": db}).encode())])
        c, r = self.both(a, sa, b, sb)
        self.assertEqual(c, [])
        self.assertNotEqual(r, [])

    def test_work_hash(self):
        sa, sb = Mem(), Mem()
        a, b = rec(sa, stdout=b'{"work_hash":"aaaa"}'), rec(sb, stdout=b'{"work_hash":"bbbb"}')
        c, r = self.both(a, sa, b, sb)
        self.assertEqual(c, [])
        self.assertNotEqual(r, [])

    def test_body_hash_id(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$WATCH/$SID/pending/h8f2b3.post.json", b'{"id6":"h8f2b3"}')])
        b = rec(sb, post=[fentry(sb, "$WATCH/$SID/pending/hdab90.post.json", b'{"id6":"hdab90"}')])
        c, r = self.both(a, sa, b, sb)
        self.assertEqual(c, [])
        self.assertNotEqual(r, [])

    def test_snapshot_sum(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$TMP/t0", b"$ROOT/x.md sum 137735\n")])
        b = rec(sb, post=[fentry(sb, "$TMP/t0", b"$ROOT/x.md sum 137849\n")])
        c, r = self.both(a, sa, b, sb)
        self.assertEqual(c, [])
        self.assertNotEqual(r, [])

    def test_name_order(self):
        sa, sb = Mem(), Mem()

        def rows(store, first, second):
            body = b"".join(json.dumps(x).encode() + b"\n" for x in (
                {"s": "classic", "r": {"nonce": first[0]}}, {"s": "classic", "r": {"nonce": second[0]}},
                {"f": min(first, second)[0] + ".json", "r": {"nonce": min(first, second)[0], "tags": min(first, second)[1]}},
                {"f": max(first, second)[0] + ".json", "r": {"nonce": max(first, second)[0], "tags": max(first, second)[1]}}))
            made = b"".join(json.dumps({"ev": "dispatch", "nonce": x[0]}).encode() + b"\n" for x in (first, second))
            return [fentry(store, "$WATCH/$SID.classic.jsonl", made),
                    fentry(store, "$WATCH/$SID/watch-cache/rows.jsonl", body),
                    fentry(store, "$WATCH/$SID/offsets/$SID.jsonl.off", json.dumps({"session": {"jd": sorted([first[0], second[0]])}}).encode())]
        # the same dispatches made in the same order; each recording drew other nonces, which sort the other way
        a = rec(sa, post=rows(sa, ("7bdd72da", []), ("45ce1dd4", ["auto"])))
        b = rec(sb, post=rows(sb, ("0939fdbe", []), ("8b33b01d", ["auto"])))
        c, r = self.both(a, sa, b, sb)
        self.assertEqual(c, [])
        self.assertNotEqual(r, [])


class AlikePaths(unittest.TestCase):
    def test_two_paths_alike_after_the_rules_are_reported(self):
        sa, sb = Mem(), Mem()
        # two files whose names differ only in a real-clock stamp
        a = rec(sa, t0=T0, post=[fentry(sa, "$TMP/2026-10-24_01-15-25.log", b"a\n"), fentry(sa, "$TMP/2026-10-24_01-15-26.log", b"b\n")])
        b = rec(sb, t0=T0, post=[fentry(sb, "$TMP/2026-10-24_01-15-25.log", b"a\n"), fentry(sb, "$TMP/2026-10-24_01-15-26.log", b"b\n")])
        self.assertTrue(any("alike after the rules" in x for x in diff(a, sa, b, sb)))


class LinkMode(unittest.TestCase):
    def test_link_mode_set_aside_target_compared(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[{"path": "$TMP/r4/docs", "kind": "link", "mode": "0755", "mtime_rel": 0, "target": "../d"}])
        b = rec(sb, post=[{"path": "$TMP/r4/docs", "kind": "link", "mode": "0777", "mtime_rel": 0, "target": "../d"}])
        self.assertEqual(diff(a, sa, b, sb), [])
        b = rec(sb, post=[{"path": "$TMP/r4/docs", "kind": "link", "mode": "0777", "mtime_rel": 0, "target": "../e"}])
        self.assertNotEqual(diff(a, sa, b, sb), [])


# ---------------------------------------------------------------- review of the normalizer rules
# Each test below is a real behaviour difference a port could make that an earlier version of
# the rules hid (probes of that review), plus the volatile value still set aside.

def iso_at(e, off=10800, frac=""):
    return time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(e + off)) + frac + ("+03:00" if off == 10800 else "Z")


class WallClockShape(unittest.TestCase):
    """The format of a real-clock time is compared; only its instant gets the tolerance."""
    TB = T0 + 50000

    def pair(self, a_text, b_text, now=None, tb=None):
        sa, sb = Mem(), Mem()
        return diff(rec(sa, t0=T0, now=now, stdout=a_text), sa, rec(sb, t0=tb or self.TB, now=now, stdout=b_text), sb)

    def test_same_format_other_run_set_aside(self):
        self.assertEqual(self.pair(("at " + iso_at(T0 + 1) + "\n").encode(), ("at " + iso_at(self.TB + 1) + "\n").encode()), [])
        self.assertEqual(self.pair(json.dumps({"ts": iso_at(T0, frac=".123")}).encode(),
                                   json.dumps({"ts": iso_at(self.TB, frac=".456")}).encode()), [])

    def test_zone_written_otherwise_is_caught(self):
        self.assertNotEqual(self.pair(json.dumps({"ts": iso_at(T0)}).encode(), json.dumps({"ts": iso_at(self.TB, 0)}).encode()), [])
        b = ("at " + iso_at(self.TB)).replace("+03:00", "+0300").encode()
        self.assertNotEqual(self.pair(("at " + iso_at(T0)).encode(), b), [])

    def test_fraction_is_caught(self):
        self.assertNotEqual(self.pair(("at " + iso_at(T0, frac=".123")).encode(), ("at " + iso_at(self.TB)).encode()), [])
        self.assertNotEqual(self.pair(("at " + iso_at(T0, frac=".123")).encode(), ("at " + iso_at(self.TB, frac=".1234")).encode()), [])

    def test_other_formats_are_caught(self):
        a = ("at " + iso_at(T0)).encode()
        self.assertNotEqual(self.pair(a, b"at %d" % self.TB), [])                                       # epoch
        rfc = time.strftime("%a, %d %b %Y %H:%M:%S +0300", time.gmtime(self.TB + 10800)).encode()
        self.assertNotEqual(self.pair(a, b"at " + rfc), [])                                             # RFC 2822
        m_a = time.strftime("%Y-%m-%d %H:%M +0300", time.gmtime(T0 + 10800)).encode()
        s_b = time.strftime("%Y-%m-%d %H:%M:%S +0300", time.gmtime(self.TB + 10800)).encode()
        self.assertNotEqual(self.pair(b"since " + m_a, b"since " + s_b), [])                            # seconds added

    def test_rfc2822_day_width_is_no_difference(self):
        # day 24 recorded, day 2 replayed: `Xxx, DD Xxx` vs `Xxx, D Xxx` is the date, not the format
        tb = T0 + 9 * 86400
        while time.gmtime(tb + 10800).tm_mday >= 10:
            tb += 86400
        ta = T0
        while time.gmtime(ta + 10800).tm_mday < 10:
            ta += 86400
        f = lambda e: time.strftime("%a, {} %b %Y %H:%M:%S +0300", time.gmtime(e + 10800)).format(time.gmtime(e + 10800).tm_mday).encode()   # noqa: E731
        self.assertEqual(self.pair(b"Date: " + f(ta) + b"\n", b"Date: " + f(tb) + b"\n", tb=tb), [])
        # the zone and the rest of the shape are still compared
        self.assertNotEqual(self.pair(b"Date: " + f(ta) + b"\n", b"Date: " + f(tb).replace(b"+0300", b"+03:00") + b"\n", tb=tb), [])
        self.assertNotEqual(self.pair(b"Date: " + f(ta) + b"\n", b"Date: 0" + f(tb)[len(b"Mon, "):] + b"\n", tb=tb), [])

    def test_test_clock_call_zone_is_caught(self):
        self.assertNotEqual(self.pair(json.dumps({"ts": SEAM}).encode(), json.dumps({"ts": "2026-10-21T11:05:12Z"}).encode(), now=SEAM), [])

    def test_a_real_time_30_s_off_is_caught(self):
        # the calls took 200 ms each: a lease written 30 s later relative to the call is another value
        self.assertNotEqual(self.pair(json.dumps({"until": iso_at(T0 + 10)}).encode(), json.dumps({"until": iso_at(self.TB + 40)}).encode()), [])
        self.assertNotEqual(self.pair(b"expires %d\n" % (T0 + 60), b"expires %d\n" % self.TB), [])
        self.assertEqual(self.pair(b"expires %d\n" % (T0 + 60), b"expires %d\n" % (self.TB + 61)), [])

    def test_a_given_time_must_be_copied(self):
        # a no-clock call given a handoff dated 20 s before it: copying the date is not writing now
        d = iso_at(T0 - 20)
        fixture = ("---\ndate: " + d + "\n---\n").encode()

        def side(s, t0, printed):
            return rec(s, t0=t0, pre=[fentry(s, "$TMP/h/handoff.md", fixture)], stdout=json.dumps({"date": printed}).encode())
        sa, sb = Mem(), Mem()
        self.assertEqual(rdiff(side(sa, T0, d), sa, side(sb, self.TB, d), sb), [])
        self.assertNotEqual(rdiff(side(sa, T0, d), sa, side(sb, self.TB, iso_at(self.TB - 20)), sb), [])

    def rows_pair(self, given, printed_b, form=iso_at):
        """A replay: an earlier step's row (in the pre-state) holds `given`; the recorded helper
        printed it, the replayed one prints printed_b (both appended to the same rows file)."""
        sa, sb = Mem(), Mem()
        row = b'{"ev":"heal","ts":"' + form(given).encode() + b'"}\n'
        a = rec(sa, pre=[fentry(sa, "$WATCH/rows.jsonl", row)], stdout=b'{"since":"' + form(given).encode() + b'"}\n')
        b = act(sb, t0=self.TB, post=[fentry(sb, "$WATCH/rows.jsonl", row)], stdout=b'{"since":"' + form(printed_b).encode() + b'"}\n')
        return rdiff(a, sa, b, sb)

    def test_a_given_time_before_the_call_must_be_copied(self):
        # review of 762cf78: the exception for HT-HC-01/HT-PB-03 reached 6 s before the call
        for k in (1, 2, 6):
            self.assertNotEqual(self.rows_pair(T0 - k, self.TB), [], k)
            self.assertEqual(self.rows_pair(T0 - k, T0 - k), [], k)

    def test_a_given_time_in_the_calls_own_second_may_be_a_fresh_reading(self):
        # the recording's row and its output fall in the call's own run: the replayed helper's
        # own now is the same reading relative to its call
        self.assertEqual(self.rows_pair(T0, self.TB), [])
        self.assertNotEqual(self.rows_pair(T0, self.TB + 30), [])

    def test_a_given_minute_time_from_the_start_of_the_calls_minute(self):
        def minute(e):
            return time.strftime("%Y-%m-%d %H:%M +0300", time.gmtime(e + 10800))
        m0 = T0 - T0 % 60
        self.assertEqual(self.rows_pair(m0, self.TB, minute), [])
        self.assertNotEqual(self.rows_pair(m0 - 60, self.TB, minute), [])


class JsonBytes(unittest.TestCase):
    """JSON is compared as bytes too, after the value check: what the rules cover is replaced,
    everything else stays as written."""

    def pair(self, a_out, b_out, path=None):
        sa, sb = Mem(), Mem()
        if path:
            return diff(rec(sa, post=[fentry(sa, path, a_out)]), sa, rec(sb, post=[fentry(sb, path, b_out)]), sb)
        return diff(rec(sa, stdout=a_out), sa, rec(sb, stdout=b_out), sb)

    def test_each_byte_property_is_caught(self):
        rows = "$TMP/w/rows.jsonl"
        for a, b, path in ((b'{"a":1}\n{"b":2}\n', b'{"a":1}\n{"b":2}', rows),                 # final newline
                           (b'{"a":1}\n{"b":2}\n', b'{"a":1}\n\n{"b":2}\n', rows),             # a blank line
                           (b'{"a":1,"b":"x"}\n', b'{"b":"x","a":1}\n', None),                 # key order
                           (b'{"a":1,"b":"x"}\n', b'{"a": 1, "b": "x"}\n', None),              # spacing
                           (b'{"a":1}\n', b'{"a":1.0}\n', None),                               # number form
                           (b'{"a":100000000000000000000}\n', b'{"a":1e+20}\n', None),
                           ('{"a":"\u00e9"}\n'.encode(), b'{"a":"\\u00e9"}\n', None),           # escape
                           (b'{"a":"x/y"}\n', b'{"a":"x\\/y"}\n', None),
                           (b'{"actor":"a","actor":"b"}\n', b'{"actor":"b"}\n', None),         # duplicate keys
                           (b'{"continue":true}\n', b'{\n "continue": true\n}', None)):        # pretty, no newline
            self.assertNotEqual(self.pair(a, b, path), [], (a, b))

    def test_rule_values_still_set_aside(self):
        self.assertEqual(self.pair(b'{"ev":"measure","ms":30,"pid":34324,"ts":"x"}\n', b'{"ev":"measure","ms":45,"pid":36527,"ts":"x"}\n'), [])
        # an ms in no measured row is compared (review of 762cf78: reconcile.json's fixture ms)
        self.assertNotEqual(self.pair(b'{"ms":1234}\n', b'{"ms":0}\n'), [])
        self.assertNotEqual(self.pair(b'{"ev":"measure","ms":123}\n', b'{"ev":"measure","ms":123.0}\n'), [])     # number form (bytes)
        sa, sb = Mem(), Mem()
        a = rec(sa, stdout=b'{"nonce":"5e55a001","stage":"$ROOT/.staging/11111111-5e55a001"}\n')
        b = rec(sb, stdout=b'{"nonce":"3402b574","stage":"$ROOT/.staging/11111111-3402b574"}\n')
        self.assertEqual(diff(a, sa, b, sb), [])

    def test_object_keyed_by_drawn_values_sorted_by_key(self):
        # a helper that sorts keys writes two drawn nonces in the order the values happen to have
        sa, sb = Mem(), Mem()
        a = rec(sa, post=stage(sa, "5e55a001") + [fentry(sa, "$TMP/k.json", b'{"n:1aaaaaaa":1,"n:5e55a001":2}\n')],
                stdin=b'{"n":"1aaaaaaa"}')
        b = rec(sb, post=stage(sb, "0002b574") + [fentry(sb, "$TMP/k.json", b'{"n:0002b574":2,"n:1aaaaaaa":1}\n')],
                stdin=b'{"n":"1aaaaaaa"}')
        self.assertEqual(diff(a, sa, b, sb), [])


class InstructionsSha8(unittest.TestCase):
    TXT = b"instructions text n=1a2b3c4d\n"

    def two(self, val_a, val_b, call=("x",), out_b=TXT):
        sa, sb = Mem(), Mem()
        a = rec(sa, call=call, stdout=self.TXT, post=[fentry(sa, "$WATCH/$SID/d.json",
                                                             json.dumps({"instructions_sha8": val_a}).encode())])
        b = act(sb, call=call, stdout=out_b, post=[fentry(sb, "$WATCH/$SID/d.json",
                                                         json.dumps({"instructions_sha8": val_b}).encode())])
        return rdiff(a, sa, b, sb)

    def test_given_value_must_be_copied(self):
        call = ("dispatch", "--nonce", "1a2b3c4d", "--instr-sha8", "9f2c01ab")
        self.assertEqual(self.two("9f2c01ab", "9f2c01ab", call), [])
        self.assertNotEqual(self.two("9f2c01ab", "00000000", call), [])

    def test_computed_value_must_be_the_stdouts(self):
        mine = hashlib.sha256(self.TXT).hexdigest()[:8]
        self.assertNotEqual(self.two(mine, "deadbeef"), [])
        other = b"instructions text n=99998888\n"     # another drawn nonce: another sha8, both right
        self.assertEqual(self.two(mine, hashlib.sha256(other).hexdigest()[:8], out_b=other), [])

    def test_type_is_checked(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, stdout=b'{"instructions_sha8":"9f2c01ab"}')
        b = rec(sb, stdout=b'{"instructions_sha8":12345678}')
        self.assertNotEqual(diff(a, sa, b, sb), [])


class KeptOrReplaced(unittest.TestCase):
    A, AB = b'{"r":1}\n', b'{"r":1}\n{"r":2}\n'

    def test_append_in_place_vs_replace(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, pre=[fentry(sa, "$TMP/w/rows.jsonl", self.A, ino=100001)], post=[fentry(sa, "$TMP/w/rows.jsonl", self.AB, ino=100001)])
        restored = [{"path": "$TMP/w/rows.jsonl", "kind": "file", "dev": 1, "ino": 700001}]
        same = act(sb, post=[fentry(sb, "$TMP/w/rows.jsonl", self.AB, ino=700001)], restored=restored)
        self.assertEqual(rdiff(a, sa, same, sb), [])
        renamed = act(sb, post=[fentry(sb, "$TMP/w/rows.jsonl", self.AB, ino=700050)], restored=restored)
        self.assertTrue(any("replaced by a new file" in x for x in rdiff(a, sa, renamed, sb)))

    def test_untouched_vs_rewritten_with_the_same_bytes(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, pre=[fentry(sa, "$TMP/w/state.json", self.A, ino=100002)])
        restored = [{"path": "$TMP/w/state.json", "kind": "file", "dev": 1, "ino": 700002}]
        b = act(sb, post=[fentry(sb, "$TMP/w/state.json", self.A, ino=700077)], restored=restored)
        self.assertNotEqual(rdiff(a, sa, b, sb), [])

    def test_between_recordings(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, pre=[fentry(sa, "$TMP/w/r.jsonl", self.A, ino=100001)], post=[fentry(sa, "$TMP/w/r.jsonl", self.AB, ino=100001)])
        b = rec(sb, pre=[fentry(sb, "$TMP/w/r.jsonl", self.A, ino=200001)], post=[fentry(sb, "$TMP/w/r.jsonl", self.AB, ino=200009)])
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])


class Mtimes(unittest.TestCase):
    """Each file's mtime after the call by class: written in the call's own run, kept from
    before it, or set from elsewhere (review of 762cf78: never compared before)."""
    TB = T0 + 5 * 86400

    def pair(self, rec_post_rel, act_mtime, pre_rel=-3600, restored_mtime=None, changed=True, frac=None):
        sa, sb = Mem(), Mem()
        pre = fentry(sa, "$TMP/w/copy.md", b"old\n", ino=100001)
        pre["mtime_rel"] = pre_rel
        post = []
        if changed:
            post = [fentry(sa, "$TMP/w/copy.md", b"new\n", ino=100001)]
            post[0]["mtime_rel"] = rec_post_rel
        a = rec(sa, pre=[pre], post=post)
        rm = self.TB + pre_rel if restored_mtime is None else restored_mtime
        restored = [{"path": "$TMP/w/copy.md", "kind": "file", "dev": 1, "ino": 700001, "mtime": rm}]
        e = fentry(sb, "$TMP/w/copy.md", b"new\n" if changed else b"old\n", ino=700001)
        e["mtime"] = act_mtime
        b = act(sb, post=[e], restored=restored, t0=self.TB)
        if frac is not None:
            b["clock"]["t0_frac"] = frac
        return rdiff(a, sa, b, sb)

    def test_written_or_kept_on_both_sides(self):
        self.assertEqual(self.pair(0, self.TB + 0.05), [])
        self.assertEqual(self.pair(None, self.TB - 3600, changed=False), [])

    def test_the_window_counts_from_the_real_start(self):
        # started at .995 of a second, 40 ms on a clock of 15.6 ms steps: the file is 1.05 s past the
        # whole second t0 names (HOOK and begin records on GitHub's Windows machines, now and then)
        late = self.TB + 1.0 + 0.2 + 0.03       # the fixture call takes 200 ms
        self.assertTrue(any("vs set from elsewhere" in x for x in self.pair(0, late)))
        self.assertEqual(self.pair(0, late, frac=0.995), [])
        self.assertTrue(any("vs set from elsewhere" in x for x in self.pair(0, late + 1, frac=0.995)))

    def test_a_copy_that_keeps_its_sources_mtime_is_caught(self):
        d = self.pair(0, self.TB - 86400)
        self.assertTrue(any("mtime written during the call vs set from elsewhere" in x for x in d), d)

    def test_a_file_rewritten_where_perl_left_it_alone_is_caught(self):
        sa, sb = Mem(), Mem()
        pre = fentry(sa, "$TMP/w/state.json", b"{}\n", ino=100002)
        pre["mtime_rel"] = -3600
        a = rec(sa, pre=[pre])
        restored = [{"path": "$TMP/w/state.json", "kind": "file", "dev": 1, "ino": 700002, "mtime": self.TB - 3600}]
        e = fentry(sb, "$TMP/w/state.json", b"{}\n", ino=700002)
        e["mtime"] = self.TB + 0.1
        d = rdiff(a, sa, act(sb, post=[e], restored=restored, t0=self.TB), sb)
        self.assertTrue(any("mtime kept from before the call vs written during the call" in x for x in d), d)

    def exact_pair(self, pre_rel, post_rel, restored_mtime, act_mtime, exact=True):
        """A file the runner wrote in the call's own second: recorded with fractions
        (flags.mtime_exact) unless exact is false; post_rel None: the call left it alone."""
        sa, sb = Mem(), Mem()
        pre = fentry(sa, "$TMP/w/settings.json", b"{}\n", ino=100003)
        pre["mtime_rel"] = pre_rel
        post = []
        if post_rel is not None:
            post = [fentry(sa, "$TMP/w/settings.json", b"{}\n", ino=100003)]
            post[0]["mtime_rel"] = post_rel
        a = rec(sa, pre=[pre], post=post)
        if exact:
            a.setdefault("flags", {})["mtime_exact"] = True
        restored = [{"path": "$TMP/w/settings.json", "kind": "file", "dev": 1, "ino": 700003, "mtime": restored_mtime}]
        e = fentry(sb, "$TMP/w/settings.json", b"{}\n", ino=700003)
        e["mtime"] = act_mtime
        return rdiff(a, sa, act(sb, post=[e], restored=restored, t0=self.TB), sb)

    def test_exact_mtimes_tell_kept_from_written_in_the_calls_second(self):
        # review of c8bd426: a port re-saving the user's settings.json in place (same bytes), or
        # skipping a lock file's rewrite Perl makes, in the second the call started
        r = self.TB + 0.25
        d = self.exact_pair(0.25, None, r, self.TB + 0.4)
        self.assertTrue(any("mtime kept from before the call vs written during the call" in x for x in d), d)
        self.assertEqual(self.exact_pair(0.25, None, r, r), [])
        d = self.exact_pair(0.25, 0.4, r, r)
        self.assertTrue(any("mtime written during the call vs kept from before the call" in x for x in d), d)
        self.assertEqual(self.exact_pair(0.25, 0.4, r, self.TB + 0.5), [])
        # whole seconds (a recording before the recorder kept fractions): both classes fit, as before
        self.assertEqual(self.exact_pair(0, None, self.TB, self.TB + 0.4, exact=False), [])

    def test_a_time_that_fits_both_classes(self):
        # a file the runner wrote just before the call and the call rewrote in its first second
        self.assertEqual(self.pair(0, self.TB + 0.05, pre_rel=0, restored_mtime=self.TB - 0.2), [])

    def test_between_recordings(self):
        sa, sb = Mem(), Mem()

        def side(s, rel):
            pre = fentry(s, "$TMP/w/c.md", b"a\n", ino=1)
            pre["mtime_rel"] = -50
            post = fentry(s, "$TMP/w/c.md", b"b\n", ino=1)
            post["mtime_rel"] = rel
            return rec(s, pre=[pre], post=[post])
        self.assertEqual(diff(side(sa, 0), sa, side(sb, 0), sb, "compare"), [])
        self.assertNotEqual(diff(side(sa, 0), sa, side(sb, -50000), sb, "compare"), [])


class NoopTruncateMtime(unittest.TestCase):
    """noop-truncate-mtime: the watch cache's save truncates
    rows.jsonl to its own size when nothing changed; macOS moves the mtime, NTFS keeps it. Set
    aside only for the listed records' rows.jsonl, between written and kept, when on both sides
    the file stayed the same file with its bytes unchanged."""
    TB = T0 + 5 * 86400
    ROWS = "$WATCH/$SID/watch-cache/rows.jsonl"
    REC = "F2-4-reconcile-state#137/2/1"
    DATA = b'{"f":"dispatch/2b3c4d5e.json","r":{"ev":"x"},"s":"dispatch"}\n'

    def pair(self, rid=REC, path=ROWS, rec_written=True, act_ino=700004, act_data=None, rec_post=None):
        sa, sb = Mem(), Mem()
        pre = fentry(sa, path, self.DATA, ino=100004)
        pre["mtime_rel"] = -3600
        post = fentry(sa, path, self.DATA if rec_post is None else rec_post, ino=100004)
        post["mtime_rel"] = 0.1 if rec_written else -3600
        a = rec(sa, pre=[pre], post=[post])
        a["id"] = rid
        a.setdefault("flags", {})["mtime_exact"] = True
        restored = [{"path": path, "kind": "file", "dev": 1, "ino": 700004, "mtime": self.TB - 3600,
                     "raw256": callrec.sha256(self.DATA)}]
        data = self.DATA if act_data is None else act_data
        e = fentry(sb, path, data, ino=act_ino)
        e["raw256"] = callrec.sha256(data)
        e["mtime"] = self.TB - 3600 if rec_written else self.TB + 0.1
        return rdiff(a, sa, act(sb, post=[e], restored=restored, t0=self.TB), sb)

    def test_the_listed_records_rows_file_either_way(self):
        self.assertEqual(self.pair(), [])
        self.assertEqual(self.pair(rid="AT-ST-09 b (no fill when two agents are near, fill-joins)#99/4/1"), [])
        self.assertEqual(self.pair(rid="AT-ST-09 c (fill: a failed verification keeps the old copy, fill-joins)#101/4/1"), [])
        # a host that moves it where the recording's kept it (the other direction)
        self.assertEqual(self.pair(rec_written=False), [])

    def test_another_record_or_file_is_compared(self):
        d = self.pair(rid="AT-ST-09 c, d (fill: a failed verification keeps the old copy)#102/4/1")
        self.assertTrue(any("mtime written during the call vs kept from before the call" in x for x in d), d)
        d = self.pair(path="$WATCH/$SID/watch-cache/state.json")
        self.assertTrue(any("mtime written during the call vs kept from before the call" in x for x in d), d)

    def test_changed_bytes_or_a_replaced_file_is_compared(self):
        # both sides wrote the same new bytes: no longer a no-op save, so the mtime counts
        new = self.DATA + b'{"f":"dispatch/3c4d5e6f.json","r":{"ev":"y"},"s":"dispatch"}\n'
        d = self.pair(rec_post=new, act_data=new)
        self.assertTrue(any("mtime written during the call vs kept from before the call" in x for x in d), d)
        # the replay replaced the file (a write and rename): both the identity and the mtime show
        d = self.pair(act_ino=700099)
        self.assertTrue(any("kept as the same file (inode) vs replaced by a new file" in x for x in d), d)


class Versions(unittest.TestCase):
    """The version before the call and the one after it have different tokens."""
    OLD, NEW = b"old body\n", b"new body\n"

    def recorded(self, s, printed, stored=None):
        pre = fentry(s, "$TMP/w/note.md", self.OLD, ino=500001)
        pre["raw256"] = callrec.sha256(self.OLD)
        post = fentry(s, "$TMP/w/note.md", self.NEW, ino=500002)
        post["raw256"] = callrec.sha256(self.NEW)
        ch = [post] + ([fentry(s, "$TMP/w/off.json", json.dumps({"ino": stored}).encode())] if stored else [])
        return rec(s, pre=[pre], post=ch, stdout=json.dumps({"sha256": printed}).encode())

    def actual(self, s, printed, stored=None):
        post = fentry(s, "$TMP/w/note.md", self.NEW, ino=700002)
        post["raw256"] = callrec.sha256(self.NEW)
        ch = [post] + ([fentry(s, "$TMP/w/off.json", json.dumps({"ino": stored}).encode())] if stored else [])
        restored = [{"path": "$TMP/w/note.md", "kind": "file", "dev": 1, "ino": 700001, "raw256": callrec.sha256(self.OLD)}]
        return act(s, post=ch, restored=restored, stdout=json.dumps({"sha256": printed}).encode())

    def go(self, pa, pb, ia=None, ib=None):
        sa, sb = Mem(), Mem()
        return rdiff(self.recorded(sa, pa, ia), sa, self.actual(sb, pb, ib), sb)

    def test_digest_versions(self):
        old, new = callrec.sha256(self.OLD), callrec.sha256(self.NEW)
        self.assertEqual(self.go(new, new), [])
        self.assertEqual(self.go(old, old), [])
        self.assertNotEqual(self.go(old, new), [])
        self.assertNotEqual(self.go(new, old), [])

    def test_inode_versions(self):
        new = callrec.sha256(self.NEW)
        self.assertEqual([x for x in self.go(new, new, 500002, 700002) if "off.json" in x], [])
        self.assertEqual([x for x in self.go(new, new, 500001, 700001) if "off.json" in x], [])
        self.assertNotEqual([x for x in self.go(new, new, 500001, 700002) if "off.json" in x], [])
        self.assertNotEqual([x for x in self.go(new, new, 500002, 700001) if "off.json" in x], [])


class DevIno(unittest.TestCase):
    def test_wrong_device_is_caught(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$WATCH/s.jsonl", b"{}\n", ino=1271802641, dev=16777230)], stdout=b'{"ino":"16777230:1271802641"}')
        b = rec(sb, post=[fentry(sb, "$WATCH/s.jsonl", b"{}\n", ino=1279372407, dev=16777230)], stdout=b'{"ino":"99:1279372407"}')
        self.assertNotEqual(diff(a, sa, b, sb), [])
        b = rec(sb, post=[fentry(sb, "$WATCH/s.jsonl", b"{}\n", ino=1279372407, dev=16777230)], stdout=b'{"ino":"16777230:1279372407"}')
        self.assertEqual(diff(a, sa, b, sb), [])


def index_v3(xflags, extra=b""):
    oid = bytes.fromhex(GitIndex.OID)
    path = b"README.md"
    e = struct.pack(">IIIIIIIIII20sH", 0, 0, 0, 0, 1, 7, 0o100644, 501, 20, 6, oid, 0x4000 | len(path))
    e += struct.pack(">H", xflags) + path + b"\0"
    e += b"\0" * ((8 - len(e) % 8) % 8)
    body = struct.pack(">4sII", b"DIRC", 3, 1) + e + extra
    return body + hashlib.sha1(body).digest()


class GitIndexFlags(unittest.TestCase):
    def ext(self, sig, body):
        return sig + struct.pack(">I", len(body)) + body

    def test_extended_flags_and_extensions(self):
        g = normalize.git_index
        self.assertNotEqual(g(index_v3(0)), g(index_v3(0x2000)))     # intent-to-add
        self.assertNotEqual(g(index_v3(0)), g(index_v3(0x4000)))     # skip-worktree
        self.assertNotEqual(g(index_v3(0, self.ext(b"REUC", b"README.md\0"))), g(index_v3(0, self.ext(b"REUC", b"OTHERS.md\0"))))
        self.assertEqual(g(index_v3(0, self.ext(b"UNTR", b"\1" * 12))), g(index_v3(0, self.ext(b"UNTR", b"\2" * 16))))


# ---------------------------------------------------------------- review of 5d9db81 / ef1baef

def local_at(e, tz, fmt="%Y-%m-%dT%H:%M:%S", colon=True):
    """The time e written in the zone tz as the helper writes it (strftime %z, with or
    without the colon)."""
    import datetime, zoneinfo
    d = datetime.datetime.fromtimestamp(e, zoneinfo.ZoneInfo(tz))
    z = d.strftime("%z")
    return d.strftime(fmt) + (z[:3] + ":" + z[3:] if colon else z)


class WallClockZone(unittest.TestCase):
    """A real-clock time's zone is compared against the record's own TZ at that instant: a DST
    zone moves between a recording and its replay (AT-TS-03 #109/5/1, Europe/Berlin), a zone
    that is not the record's stays a difference."""
    REC = 1792846800            # 2026-10-24T15:00:00+02:00 in Europe/Berlin (CEST)
    REP = 1792890000 + 12 * 3600  # 2026-10-25T14:00:00+01:00 (CET, after the change)

    def pair(self, tz, a_text, b_text, tb=None):
        sa, sb = Mem(), Mem()
        a = rec(sa, t0=self.REC, stdout=a_text, env={"TZ": tz})
        b = act(sb, t0=tb or self.REP, stdout=b_text, env={"TZ": tz})
        return rdiff(a, sa, b, sb)

    def test_a_dst_change_between_recording_and_replay_is_not_a_difference(self):
        a = json.dumps({"ts": local_at(self.REC, "Europe/Berlin")}).encode()
        self.assertIn("+02:00", a.decode())
        b = json.dumps({"ts": local_at(self.REP, "Europe/Berlin")}).encode()
        self.assertIn("+01:00", b.decode())
        self.assertEqual(self.pair("Europe/Berlin", a, b), [])
        # the same across the spring change, and for New York's -04:00 to -05:00
        self.assertEqual(self.pair("America/New_York", json.dumps({"ts": local_at(self.REC, "America/New_York")}).encode(),
                                   json.dumps({"ts": local_at(self.REP + 7 * 86400, "America/New_York")}).encode(),
                                   self.REP + 7 * 86400), [])

    def test_a_zone_that_is_not_the_records_is_caught(self):
        a = json.dumps({"ts": local_at(self.REC, "Europe/Berlin")}).encode()
        # the recorded offset kept after the change, a fixed Z, UTC written as +00:00
        stale = json.dumps({"ts": local_at(self.REP, "Europe/Berlin")[:-6] + "+02:00"}).encode()
        self.assertNotEqual(self.pair("Europe/Berlin", a, stale), [])
        self.assertNotEqual(self.pair("Europe/Berlin", a, json.dumps({"ts": iso_at(self.REP, 0)}).encode()), [])
        self.assertNotEqual(self.pair("Etc/GMT-3", json.dumps({"ts": iso_at(self.REC)}).encode(),
                                      json.dumps({"ts": iso_at(self.REP, 0)}).encode()), [])

    def test_the_zones_form_is_still_compared(self):
        a = ("at " + local_at(self.REC, "Europe/Berlin")).encode()
        b = ("at " + local_at(self.REP, "Europe/Berlin", colon=False)).encode()
        self.assertNotEqual(self.pair("Europe/Berlin", a, b), [])
        self.assertEqual(self.pair("Etc/GMT-3", ("at " + iso_at(self.REC)).encode(), ("at " + iso_at(self.REP)).encode()), [])


class GivenTimeRun(unittest.TestCase):
    """The run a given time may be a fresh reading in: from t0 (the start of t0's minute for a
    form without seconds) to 1 s after the end; a zoneless form in the record's own zone."""
    TB = T0 + 50000

    def rows_pair(self, t0, given, printed_b, form, tz=None):
        sa, sb = Mem(), Mem()
        env = {"TZ": tz} if tz else None
        row = b'{"ev":"heal","ts":"' + form(given).encode() + b'"}\n'
        a = rec(sa, t0=t0, env=env, pre=[fentry(sa, "$WATCH/rows.jsonl", row)], stdout=b'{"since":"' + form(given).encode() + b'"}\n')
        b = act(sb, t0=self.TB, env=env, post=[fentry(sb, "$WATCH/rows.jsonl", row)],
                stdout=b'{"since":"' + form(printed_b).encode() + b'"}\n')
        return rdiff(a, sa, b, sb)

    def test_the_minute_before_a_call_on_a_whole_minute_must_be_copied(self):
        def minute(e):
            return time.strftime("%Y-%m-%d %H:%M +0300", time.gmtime(e + 10800))
        t0 = T0 - T0 % 60
        self.assertNotEqual(self.rows_pair(t0, t0 - 60, self.TB, minute), [])
        self.assertEqual(self.rows_pair(t0, t0 - 60, t0 - 60, minute), [])
        self.assertEqual(self.rows_pair(t0, t0, self.TB, minute), [])

    def test_a_zoneless_stamp_in_the_calls_own_second_in_its_zone(self):
        def stamp(off):
            return lambda e: "copy-" + time.strftime("%Y-%m-%d_%H-%M-%S", time.gmtime(e + off)) + ".md"
        for tz, off in (("Etc/GMT-3", 10800), ("UTC", 0), ("America/New_York", -4 * 3600)):
            self.assertEqual(self.rows_pair(T0, T0, self.TB, stamp(off), tz), [], tz)
            # a stamp from before the call stays a given time to copy
            self.assertNotEqual(self.rows_pair(T0, T0 - 5, self.TB, stamp(off), tz), [], tz)


# ---------------------------------------------------------------- review of fa96057

class RestoredMtimeExact(unittest.TestCase):
    """In a replay of a test-clock call the restore writes every pre-state file back at its
    recorded mtime, so a printed time equal to one is that exact instant: a helper that prints
    now in an evidence MANIFEST's mtime column (SystemTime::now() for metadata().modified())
    is a difference even when the fixture was written in the second its call started."""
    TB = T0 + 5 * 86400

    def pair(self, rel, printed_b, now=SEAM, row_rel=None):
        sa, sb = Mem(), Mem()
        src = fentry(sa, "$TMP/repo/notes.md", b"n\n")
        src["mtime_rel"] = rel
        row = lambda e: b"copy\t$TMP/repo/notes.md\t2\tsha\t" + iso_at(e).encode() + b"\t" + SEAM.encode() + b"\n"  # noqa: E731
        shown = T0 + (rel if row_rel is None else row_rel)
        a = rec(sa, t0=T0, now=now, pre=[src], post=[fentry(sa, "$DISP/MANIFEST.tsv", row(shown))],
                stdout=b"mtime: " + iso_at(shown).encode() + b"\n")
        restored = [{"path": "$TMP/repo/notes.md", "kind": "file", "dev": 1,
                     "mtime": (T0 + rel) if now is not None else self.TB + rel}]
        b = act(sb, t0=self.TB, now=now, restored=restored,
                post=[fentry(sb, "$TMP/repo/notes.md", b"n\n"), fentry(sb, "$DISP/MANIFEST.tsv", row(printed_b))],
                stdout=b"mtime: " + iso_at(printed_b).encode() + b"\n")
        return rdiff(a, sa, b, sb)

    def test_the_restored_mtime_passes(self):
        for rel in (0, -1, -3600):
            self.assertEqual(self.pair(rel, T0 + rel), [], rel)

    def test_now_where_the_mtime_was_due_is_caught(self):
        # the review's mutant: now, in the second after the fixture's mtime (it was written in
        # the second before the call started)
        for rel in (-1, -3):
            d = self.pair(rel, self.TB)
            self.assertTrue(any("real-clock times" in x for x in d), (rel, d))
        # the file's mtime where the recorded helper printed a fresh reading
        d = self.pair(-1, T0 - 1, row_rel=0)
        self.assertTrue(any("real-clock times" in x for x in d), d)

    def test_an_mtime_in_the_second_the_call_wrote_files_keeps_the_tolerance(self):
        # the fixture's mtime is also the mtime of a file the call wrote (here MANIFEST.tsv, at
        # mtime_rel 0): a time printed there may be that new file's (publish's MANIFEST mtime
        # column is the copy's, HT-JV-05 #192/4/1), so now passes there (the residual)
        self.assertEqual(self.pair(0, self.TB), [])

    def test_a_fresh_reading_that_is_no_restored_mtime_keeps_the_tolerance(self):
        # a real-clock time of the call's own run (a copy written now) in the second after it
        self.assertEqual(self.pair(-5, self.TB + 1, row_rel=1), [])

    def test_a_call_without_the_test_clock_is_not_pinned(self):
        # its restore sets mtimes relative to now: the same offset from the call's start
        # passes (the residual: now printed for a fresh fixture's mtime is not caught there)
        self.assertEqual(self.pair(-1, self.TB - 1, now=None), [])
        self.assertEqual(self.pair(-1, self.TB, now=None), [])

    def test_restored_instants(self):
        r = {"clock": {"now": SEAM, "t0": 100}, "pre": [{"mtime_rel": -1}, {"mtime_rel": 0}, {"kind": "dir"}]}
        self.assertEqual(normalize.restored_instants(r, "replay"), {99, 100})
        self.assertEqual(normalize.restored_instants(r, "compare"), frozenset())
        # an instant a file the call wrote also has is left out
        r["post"] = {"changed": [{"mtime_rel": 0}, {"mtime_rel": -1}]}
        self.assertEqual(normalize.restored_instants(r, "replay"), {99})
        r["clock"]["now"] = None
        self.assertEqual(normalize.restored_instants(r, "replay"), frozenset())


class RefreshCallByPath(unittest.TestCase):
    """`measure --compact` runs lib/measure.pm (git::measure, lib/git.pm, GIT_OPTIONAL_LOCKS=0)
    and keeps the index; `measure <handoff>` runs the skills' runner and may refresh it."""
    RC = next(r for r in RULES if r["kind"] == "git-index")["refresh_calls"]

    def test_entries(self):
        f = normalize.is_refresh_call
        self.assertTrue(f(self.RC, ["measure", "/tmp/h.md"]))
        self.assertTrue(f(self.RC, ["measure", "--sid", "s1", "/tmp/h.md"]))
        self.assertFalse(f(self.RC, ["measure", "--sid", "s1", "--compact"]))
        self.assertFalse(f(self.RC, ["measure", "--compact=1", "--sid", "s1"]))
        # as lib/args.pm reads them: --compact=0 or empty is false, a flag's value is consumed,
        # nothing after `--` is a flag
        self.assertTrue(f(self.RC, ["measure", "--compact=0", "/tmp/h.md"]))
        self.assertTrue(f(self.RC, ["measure", "--compact=", "/tmp/h.md"]))
        self.assertTrue(f(self.RC, ["measure", "--sid", "--compact", "/tmp/h.md"]))
        self.assertTrue(f(self.RC, ["measure", "--", "--compact"]))
        self.assertTrue(f(self.RC, ["begin", "--sid", "s1"]))
        self.assertFalse(f(self.RC, ["status"]))
        self.assertFalse(f(self.RC, []))

    def test_compact_measure_must_keep_the_index(self):
        g = GitIndex()
        # the review's probe (AT-QA-02/03 #83/6/1, #83/16/1): recorded kept, replayed replaced
        self.assertNotEqual(g.refresh_pair(("measure", "--sid", "s1", "--compact"), False, True), [])
        self.assertEqual(g.refresh_pair(("measure", "--sid", "s1", "--compact"), False, False), [])
        self.assertEqual(g.refresh_pair(("measure", "/tmp/h.md"), False, True), [])


class ZonelessStampDst(unittest.TestCase):
    """A zoneless YYYY-MM-DD_HH-MM-SS real-clock stamp's instant is read in the record's TZ, so a
    DST change between the recording and the replay moves no stamp."""
    REC = 1792850400            # 2026-10-24T12:00:00Z (14:00 CEST)
    REP = 1792936800            # 2026-10-25T12:00:00Z (13:00 CET, after the change)

    def pair(self, tz, a_e, b_e):
        sa, sb = Mem(), Mem()
        env = {"TZ": tz} if tz else None
        a = rec(sa, t0=self.REC, env=env, stdout=("copy " + local_at(a_e + 1, tz, "%Y-%m-%d_%H-%M-%S", colon=False)[:-5] + ".md\n").encode())
        b = act(sb, t0=self.REP, env=env, stdout=("copy " + local_at(b_e + 1, tz, "%Y-%m-%d_%H-%M-%S", colon=False)[:-5] + ".md\n").encode())
        return rdiff(a, sa, b, sb)

    def test_a_dst_change_is_not_a_difference(self):
        self.assertEqual(self.pair("Europe/Berlin", self.REC, self.REP), [])
        self.assertEqual(self.pair("Etc/GMT-3", self.REC, self.REP), [])

    def test_another_offset_from_the_call_is_still_caught(self):
        d = self.pair("Europe/Berlin", self.REC, self.REP - 3600)
        self.assertTrue(any("real-clock times" in x for x in d), d)


class GivenAndWrongDigests(unittest.TestCase):
    """Review of the digest-of rule: a cache the call kept from its pre-state holds the
    recording's own mark (given), and a value that is not the digest stays a literal."""

    TR = b'{"x":"' + b"y" * 300 + b'","cwd":"$TMP/w"}\n'

    def pair(self, rec_mark, act_mark, keep=True, rec_off=320, act_off=320, act_decode=True, mode="replay"):
        sa, sb = Mem(), Mem()
        scan = lambda s, m, o: json.dumps({"v": 1, "path": "$HOME/t.jsonl", "offset": o, "mark": m}).encode()
        tr_a, tr_b = fentry(sa, "$HOME/t.jsonl", self.TR), fentry(sb, "$HOME/t.jsonl", self.TR)
        if keep:
            # the pre-state cache, kept by the call: it is in pre, not in post.changed
            a = rec(sa, pre=[tr_a, fentry(sa, "$WATCH/$SID/gsd-scan.json", scan(sa, rec_mark, rec_off))])
        else:
            a = rec(sa, pre=[tr_a], post=[fentry(sa, "$WATCH/$SID/gsd-scan.json", scan(sa, rec_mark, rec_off))])
        if mode == "compare":
            if keep:
                b = rec(sb, pre=[tr_b, fentry(sb, "$WATCH/$SID/gsd-scan.json", scan(sb, act_mark, act_off))])
            else:
                b = rec(sb, pre=[tr_b], post=[fentry(sb, "$WATCH/$SID/gsd-scan.json", scan(sb, act_mark, act_off))])
            return diff(a, sa, b, sb, "compare")
        b = act(sb, post=[tr_b, fentry(sb, "$WATCH/$SID/gsd-scan.json", scan(sb, act_mark, act_off))])
        if act_decode is True:
            b["_decode"] = lambda x: x.replace(b"$TMP", b"/r/tmp/c1")
        elif act_decode == "raises":
            def bad(x):
                raise ValueError("no value")
            b["_decode"] = bad
        return rdiff(a, sa, b, sb)

    def raw_mark(self, off=320):
        raw = self.TR.replace(b"$TMP", b"/r/tmp/c1")
        return hashlib.sha256(raw[off - 256:off]).hexdigest()

    def test_a_kept_cache_keeps_the_mark_it_was_given(self):
        given = hashlib.sha256(b"the recording's own window").hexdigest()
        self.assertEqual(self.pair(given, given), [])
        # a port that rewrote the kept cache with another stale value, or with its own digest
        # where the call kept the given one: differences
        self.assertNotEqual(self.pair(given, "b" * 64), [])
        self.assertNotEqual(self.pair(given, self.raw_mark()), [])
        # between two recordings each side's given value
        self.assertEqual(self.pair(given, hashlib.sha256(b"other run").hexdigest(), mode="compare"), [])

    def test_two_wrong_values_still_differ(self):
        # a stale recorded mark against another wrong one (both sides can check)
        self.assertNotEqual(self.pair("a" * 64, "b" * 64, keep=False), [])
        # an offset past the file's end on both sides, different marks
        self.assertNotEqual(self.pair("a" * 64, "b" * 64, keep=False, rec_off=4000, act_off=4000), [])
        # the replay's decoder raises: its value is compared as it is
        self.assertNotEqual(self.pair(self.raw_mark(), "b" * 64, keep=False, act_decode="raises"), [])
        # the same wrong value on both sides is no difference (it is compared exactly)
        self.assertEqual(self.pair("a" * 64, "a" * 64, keep=False, rec_off=4000, act_off=4000), [])

    def test_filled_digest_off_formula_on_both_sides(self):
        # filled_sha256 off the formula on both sides, different values
        sa, sb = Mem(), Mem()
        a = rec(sa, stdout=json.dumps({"old": {"filled_sha256": "c" * 64, "skill": "s\n", "template": "t\n"}}).encode())
        b = act(sb, stdout=json.dumps({"old": {"filled_sha256": "d" * 64, "skill": "s\n", "template": "t\n"}}).encode())
        b["_decode"] = lambda x: x
        self.assertNotEqual(rdiff(a, sa, b, sb), [])


class DerivedVarsCompared(unittest.TestCase):
    """Two recordings whose $SCOPE1 comes from different derivations differ."""

    def two(self, va, vb):
        sa, sb = Mem(), Mem()
        name = "$ROOT/.sessions/loads/1789988712_424242-1789988702_0.1.11_$SCOPE1.json"
        a = rec(sa, post=[fentry(sa, name, b"{}\n")])
        b = rec(sb, post=[fentry(sb, name, b"{}\n")])
        a["vars"], b["vars"] = {"SCOPE1": va}, {"SCOPE1": vb}
        return diff(a, sa, b, sb, "compare")

    def test_same_derivation(self):
        self.assertEqual(self.two({"sha8": ["dir", "$PLUGIN"], "real": [1]}, {"sha8": ["dir", "$PLUGIN"], "real": [1]}), [])

    def test_another_derivation_is_a_difference(self):
        d = self.two({"sha8": ["dir", "$PLUGIN"]}, {"sha8": ["user", "$HOME/.claude/plugins/cache/m/afk-compact"]})
        self.assertTrue(any(x.startswith("vars $SCOPE1") for x in d), d)
        d = self.two({"window_sha256": {"file": "$HOME/t.jsonl", "offset": 320, "max": 256}},
                     {"window_sha256": {"file": "$HOME/t.jsonl", "offset": 321, "max": 256}})
        self.assertTrue(d, d)


class StopTimingFromTheMovedStart(unittest.TestCase):
    """A stop_timing row's ms and start_ms count from main.pl's mark, which the start seam
    moves back (hook.pl _start_ms): the duration bound adds the record's own seam value."""

    def two(self, va, vb, env):
        sa, sb = Mem(), Mem()
        row = lambda v: json.dumps({"ev": "stop_timing", "ms": v, "start_ms": 2}).encode() + b"\n"
        a = rec(sa, post=[fentry(sa, "$WATCH/$SID.classic.jsonl", row(va))], env=env)
        b = act(sb, post=[fentry(sb, "$WATCH/$SID.classic.jsonl", row(vb))], env=env)
        return rdiff(a, sa, b, sb)

    def test_seam_moves_the_bound(self):
        env = {"STORE_TEST_MODE": "1", "STORE_TEST_HOOK_START_AGO_MS": "3400"}
        self.assertEqual(self.two(3466, 3470, env), [])
        # longer than the run (200 ms + 100 slack) plus the seam: a difference
        self.assertNotEqual(self.two(3466, 3701, env), [])
        # without test mode the seam moves nothing
        self.assertNotEqual(self.two(3466, 3470, {"STORE_TEST_HOOK_START_AGO_MS": "3400"}), [])


class CopiedMtime(unittest.TestCase):
    """migrate's copies keep their source's whole-second mtime (util.pm copy_new's utime of
    CORE stat's seconds): the copied class holds only that floor."""
    TB = T0 + 5 * 86400

    def pair(self, act_mtime, src_rel=-30.25, copy_rel=-31, other_src=False):
        sa, sb = Mem(), Mem()
        data = b'{"k":1}\n'
        src = fentry(sa, "$TMP/old/s.json", data, ino=100010)
        src["mtime_rel"], src["raw256"] = src_rel, callrec.sha256(data)
        cp = fentry(sa, "$TMP/new/s.json", data, ino=100011)
        cp["mtime_rel"], cp["raw256"] = copy_rel, callrec.sha256(data)
        a = rec(sa, pre=[src], post=[cp])
        a.setdefault("flags", {})["mtime_exact"] = True
        restored = [{"path": "$TMP/old/s.json", "kind": "file", "dev": 1, "ino": 700010, "mtime": self.TB + src_rel,
                     "raw256": callrec.sha256(data)}]
        es = fentry(sb, "$TMP/old/s.json", data, ino=700010)
        es["mtime"], es["raw256"] = self.TB + src_rel, callrec.sha256(data)
        ec = fentry(sb, "$TMP/new/s.json", data, ino=700011)
        ec["mtime"], ec["raw256"] = act_mtime, callrec.sha256(data)
        return rdiff(a, sa, act(sb, post=[es, ec], restored=restored, t0=self.TB), sb)

    def test_the_floored_source_mtime_is_a_copy(self):
        self.assertEqual(self.pair(self.TB - 31), [])

    def test_a_copy_written_now_or_keeping_the_fraction_differs(self):
        self.assertNotEqual(self.pair(self.TB + 0.1), [])
        # the source's exact mtime (no floor, as CORE stat gives it)
        self.assertNotEqual(self.pair(self.TB - 30.25), [])



class UnknownFlagNotSetAside(unittest.TestCase):
    """AT-ON-01 step 18 gives one unknown flag since 872d4682, so no rule sets aside which of two
    flags args.pm names (the unknown-flag-hash-order mask is gone): another flag is a difference."""
    RID = "AT-ON-01 (settings show: the data of the onboarding settings flow)#108/18/1"

    def two(self, ea, eb, call=("settings", "set", "--key", "watcher", "--value", "off")):
        sa, sb = Mem(), Mem()
        a, b = rec(sa, call=call), act(sb, call=call)
        a["id"] = self.RID
        a["stderr"], b["stderr"] = {"sha": sa.put(ea)}, {"sha": sb.put(eb)}
        return rdiff(a, sa, b, sb)

    def test_another_flag_differs(self):
        self.assertEqual(self.two(b"usage: unknown flag --key\n", b"usage: unknown flag --key\n"), [])
        self.assertNotEqual(self.two(b"usage: unknown flag --key\n", b"usage: unknown flag --value\n"), [])
        self.assertFalse(any(r["id"] == "unknown-flag-hash-order" for r in RULES))


class MovedMtime(unittest.TestCase):
    """The moved mtime class: a rename keeps its source's exact mtime (a load record moved to
    loads-drop/ and back): a file of the pre-state's bytes and exact mtime whose source is gone."""
    TB = T0 + 5 * 86400

    def pair(self, act_mtime, keep_source=False, rec_rel=-30.25, src_rel=-30.25, act_ino=None, act_dev=1):
        sa, sb = Mem(), Mem()
        data = b'{"v":1}\n'
        src = fentry(sa, "$ROOT/.sessions/loads/1_2-3_0.1.0_t.json", data, ino=100020)
        src["mtime_rel"], src["raw256"] = src_rel, callrec.sha256(data)
        mv = fentry(sa, "$ROOT/.sessions/loads-drop/9-1/1_2-3_0.1.0_t.json", data, ino=100020)
        mv["mtime_rel"], mv["raw256"] = rec_rel, callrec.sha256(data)
        a = rec(sa, pre=[src], post=[mv])
        a["post"]["removed"] = [src["path"]]
        a.setdefault("flags", {})["mtime_exact"] = True
        restored = [{"path": src["path"], "kind": "file", "dev": 1, "ino": 700020, "mtime": self.TB + src_rel,
                     "raw256": callrec.sha256(data)}]
        post = []
        if keep_source:
            es = fentry(sb, src["path"], data, ino=700020)
            es["mtime"], es["raw256"] = self.TB + src_rel, callrec.sha256(data)
            post.append(es)
        em = fentry(sb, mv["path"], data, ino=act_ino or (700021 if keep_source else 700020), dev=act_dev)
        em["mtime"], em["raw256"] = act_mtime, callrec.sha256(data)
        post.append(em)
        return rdiff(a, sa, act(sb, post=post, restored=restored, t0=self.TB), sb)

    def compare_pair(self, b_ino, b_dev=1):
        """compare mode: side a renamed the record (same inode), side b gives the moved file the
        inode b_ino (the source's 100020 for a rename)."""
        out = []
        for ino, dev in ((100020, 1), (b_ino, b_dev)):
            st = Mem()
            data = b'{"v":1}\n'
            src = fentry(st, "$ROOT/.sessions/loads/1_2-3_0.1.0_t.json", data, ino=100020)
            src["mtime_rel"], src["raw256"] = -30.25, callrec.sha256(data)
            mv = fentry(st, "$ROOT/.sessions/loads-drop/9-1/1_2-3_0.1.0_t.json", data, ino=ino, dev=dev)
            mv["mtime_rel"], mv["raw256"] = -30.25, callrec.sha256(data)
            r = rec(st, pre=[src], post=[mv])
            r["post"]["removed"] = [src["path"]]
            r.setdefault("flags", {})["mtime_exact"] = True
            out += [r, st]
        return diff(*out, mode="compare")

    def test_a_rename_keeps_the_exact_mtime(self):
        self.assertEqual(self.pair(self.TB - 30.25), [])

    def test_a_fresh_write_of_the_same_bytes_is_written(self):
        d = self.pair(self.TB + 0.1)
        self.assertTrue(any("mtime" in x for x in d), d)

    def test_a_copy_that_leaves_its_source_is_no_move(self):
        self.assertNotEqual(self.pair(self.TB - 30.25, keep_source=True), [])

    def test_the_floored_mtime_is_no_move(self):
        self.assertNotEqual(self.pair(self.TB - 31), [])

    def test_a_copy_that_set_the_mtime_and_unlinked_its_source_is_no_move(self):
        # review of a41f1c70 (probe_moved_ino): copy, utime to the source's exact time, unlink
        # the source. The bytes and mtime match, but the file has a new inode: no rename (0.1.11
        # claims restart.json and moves load records by one rename)
        d = self.pair(self.TB - 30.25, act_ino=700099)
        self.assertTrue(any("mtime" in x for x in d), d)
        d = self.pair(self.TB - 30.25, act_dev=2)
        self.assertTrue(any("mtime" in x for x in d), d)

    def test_compare_a_rename_and_a_copy_differ(self):
        self.assertEqual(self.compare_pair(100020), [])
        d = self.compare_pair(100099)
        self.assertTrue(any("mtime" in x for x in d), d)


class PidWidthsInOffsets(unittest.TestCase):
    """len-shift `widths`: a pid, inode or device number the pid and file-identity rules mask in
    each row still moves an offset past that row by its width difference (Dev-1-jobs-stream:
    the runner's pid of 5 digits in one recording, 4 in the other)."""
    lens = LenShift.offsets

    def case(self, head_a, head_b, d=0, mode="compare"):
        classic = lambda d=0: lambda e: b'{"classic":{"off":%d}}' % (e[-1] + d)     # noqa: E731
        sa, sb = Mem(), Mem()
        a = LenShift.offsets(self, sa, [42], classic(), head=head_a)
        b = LenShift.offsets(self, sb, [42], classic(d), head=head_b)
        return diff(a, sa, b, sb, mode)

    SESSION = LenShift.SESSION

    def test_a_pid_width_moves_the_offset(self):
        ha, hb = b'{"ev":"session","sid":"s","pid":42374}\n', b'{"ev":"session","sid":"s","pid":7779}\n'
        for mode in ("compare", "replay"):
            self.assertEqual(self.case(ha, hb, 0, mode), [], mode)
            # planted: the stale offset (the other side's) and a move the wrong way
            self.assertNotEqual(self.case(ha, hb, 1, mode), [], mode)
            self.assertNotEqual(self.case(ha, hb, -1, mode), [], mode)

    def test_a_key_written_twice_in_a_row_counts_twice(self):
        ha = b'{"ev":"session","pid":42374,"owner":{"pid":42374}}\n'
        hb = b'{"ev":"session","pid":7779,"owner":{"pid":7779}}\n'
        self.assertEqual(self.case(ha, hb), [])
        self.assertNotEqual(self.case(ha, hb, 1), [])

    def test_equal_widths_allow_no_move(self):
        ha, hb = b'{"ev":"session","sid":"s","pid":42374}\n', b'{"ev":"session","sid":"s","pid":42375}\n'
        self.assertEqual(self.case(ha, hb), [])
        self.assertNotEqual(self.case(ha, hb, 1), [])


class LstartShape(unittest.TestCase):
    """The wall-clock rule's process start time (restart-respawn.pid `lstart`): the helper keeps
    `ps -o lstart` with every run of spaces made one (identity.pm _read_start), so the day of
    month follows one space; a padded or wider-spaced text is a difference (the helper compares
    these texts with eq)."""
    import calendar as _c
    TA = _c.timegm((2026, 11, 4, 10, 0, 0, 0, 0, 0))       # a one-digit day
    TB = _c.timegm((2026, 11, 14, 10, 0, 0, 0, 0, 0))      # a two-digit day

    def pair(self, la, lb, mode="compare"):
        sa, sb = Mem(), Mem()

        def one(store, text, t0):
            body = json.dumps({"pid": 4242, "lstart": text}).encode()
            return rec(store, t0=t0, env={"TZ": "UTC"}, call=("restart",),
                       post=[fentry(store, "$WATCH/s1/restart-respawn.pid", body)])
        return diff(one(sa, la, self.TA), sa, one(sb, lb, self.TB), sb, mode)

    def test_one_space_on_any_day(self):
        self.assertEqual(self.pair("Wed Nov 4 10:00:01 2026", "Sat Nov 14 10:00:01 2026"), [])

    def test_padding_is_caught(self):
        for b in ("Sat Nov  14 10:00:01 2026", "Sat Nov   14 10:00:01 2026"):
            self.assertNotEqual(self.pair("Wed Nov 4 10:00:01 2026", b), [], b)
        self.assertNotEqual(self.pair("Wed Nov 4 10:00:01 2026", "Sat Nov 14  10:00:01 2026"), [])
        # ps's own padding of a one-digit day, which the helper never keeps
        self.assertNotEqual(self.pair("Sat Nov 14 10:00:01 2026", "Wed Nov  4 10:00:01 2026"), [])

    def test_another_instant_is_caught(self):
        self.assertNotEqual(self.pair("Wed Nov 4 10:00:01 2026", "Sat Nov 14 13:00:01 2026"), [])

    def test_a_wrong_weekday_is_caught(self):
        # planted: 4 Nov 2026 is a Wednesday, 14 Nov a Saturday; strptime and the shape pass
        # over the name
        for mode in ("compare", "replay"):
            self.assertNotEqual(self.pair("Wed Nov 4 10:00:01 2026", "Thu Nov 14 10:00:01 2026", mode), [], mode)
            self.assertNotEqual(self.pair("Thu Nov 4 10:00:01 2026", "Sat Nov 14 10:00:01 2026", mode), [], mode)
        self.assertIsNone(callrec.lstart_epoch("Thu Nov 4 10:00:01 2026", utc=True))
        self.assertEqual(callrec.lstart_epoch("Wed Nov 4 10:00:01 2026", utc=True), self.TA + 1)


class PlanDerived(unittest.TestCase):
    """prune-plan: a plan the converter derived ($PLAN1: an --apply's, or the dry run's before
    it) is compared as it is; elsewhere a dry run's plan is set aside only as the same word twice,
    and a refused apply's `was X` only where X is the call's own --plan."""
    H, G = b"0a1b2c3d4e5f", b"9f8e7d6c5b4a"

    def dry(self, store, h, h2=None, derived=False):
        out = b"total: 1 folder\nplan: %s (apply: prune --apply --plan %s, with the same --days)\n" % (h, h2 or h)
        r = rec(store, call=("prune",), stdout=out)
        if derived:
            r["vars"] = {"PLAN1": {"plan_of": ["$TMP/h/a.md"]}}
        return r

    def test_a_dry_runs_plan_is_set_aside_as_one_word_twice(self):
        sa, sb = Mem(), Mem()
        used = {}
        self.assertEqual(normalize.diff_records(self.dry(sa, self.H), sa, self.dry(sb, self.G), sb, RULES, used,
                                                pre=False, mode="replay"), [])
        self.assertTrue(used.get("prune-plan"))
        self.assertNotEqual(rdiff(self.dry(sa, self.H), sa, self.dry(sb, self.G, self.H), sb), [])

    def test_a_derived_dry_run_plan_is_compared(self):
        sa, sb = Mem(), Mem()
        a = self.dry(sa, self.H, derived=True)
        b = self.dry(sb, self.G, derived=True)
        self.assertNotEqual(rdiff(a, sa, b, sb), [])
        self.assertEqual(rdiff(a, sa, self.dry(sb, self.H, derived=True), sb), [])

    def test_was_must_be_the_calls_own_plan(self):
        def refused(store, was, now, given):
            r = rec(store, call=("prune", "--apply", "--plan", given))
            r["exit"] = 3
            r["stdout"] = {"sha": store.put(b"REFUSED: plan-changed: the dry run's plan was %s, now %s: run the dry run "
                                            b"again\n" % (was, now))}
            return r
        sa, sb = Mem(), Mem()
        x = b"1234567890ab"
        # the given (stale) plan is the case's own word on both sides; `now` is this run's
        self.assertEqual(diff(refused(sa, self.H, self.G, self.H), sa, refused(sb, self.H, x, self.H), sb, "compare"), [])
        # planted: a `was` that is not the call's --plan
        self.assertNotEqual(diff(refused(sa, self.H, self.G, self.H), sa, refused(sb, self.G, x, self.H), sb, "compare"), [])


class ReportZip(unittest.TestCase):
    """report-zip-duration (zip-members): a report zip is compared member by member; only the
    manifest's top-level `ms` (how long the export took, on the real clock) may differ."""
    PATH = "$TMP/out/afk-compact-report-2026-10-21_14-05-12-0a1b2c3d.zip"

    def zipped(self, members, level=9, header=None):
        import io, zipfile
        b = io.BytesIO()
        with zipfile.ZipFile(b, "w", zipfile.ZIP_DEFLATED) as z:
            for name, data in members:
                i = zipfile.ZipInfo(name, (2026, 10, 21, 14, 5, 12))
                i.compress_type = zipfile.ZIP_DEFLATED
                i.external_attr = 0o100600 << 16
                for k, v in ((header or {}).get(name) or {}).items():
                    setattr(i, k, v)
                z.writestr(i, data, compresslevel=level)
        return b.getvalue()

    def members(self, ms=22, readme=b"read me\n", extra=b"", more=()):
        man = b'{"created":"2026-10-21 14:05 +0300","files":[{"bytes":8,"name":"README.txt"}],%s"ms":%d,"schema":1}' % (
            extra, ms)
        return [("README.txt", readme), ("manifest.json", man)] + list(more)

    def pair(self, ma, mb, mode="compare"):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, self.PATH, self.zipped(ma))])
        b = rec(sb, post=[fentry(sb, self.PATH, self.zipped(mb))])
        used = {}
        d = normalize.diff_records(a, sa, b, sb, RULES, used, mode=mode)
        return d, used

    def test_the_duration_alone_differs(self):
        d, used = self.pair(self.members(22), self.members(1234))
        self.assertEqual(d, [])
        self.assertTrue(used.get("report-zip-duration"))

    def test_a_planted_member_difference_is_caught(self):
        for mb in (self.members(23, readme=b"read me!\n"), self.members(23, extra=b'"os":"x",'),
                   self.members(23, more=[("x.json", b"{}")]), self.members(23, extra=b'"t":{"ms":1},'),
                   self.members(-1)):
            self.assertNotEqual(self.pair(self.members(22), mb)[0], [], mb)
        # the same bytes in another member order
        self.assertNotEqual(self.pair(self.members(22), list(reversed(self.members(22))))[0], [])

    def test_header_fields_and_stored_streams_are_compared(self):
        # review of a41f1c70: the version fields, internal_attr, volume and each member's stored
        # (compressed) stream were left out, which the byte-for-byte comparison before held
        big = b"read me, read me, read me again " * 64
        ma = self.members(22, readme=big)

        def pairz(za, zb, mode="compare"):
            sa, sb = Mem(), Mem()
            a = rec(sa, post=[fentry(sa, self.PATH, za)])
            b = rec(sb, post=[fentry(sb, self.PATH, zb)])
            return normalize.diff_records(a, sa, b, sb, RULES, {}, mode=mode)
        self.assertEqual(pairz(self.zipped(ma), self.zipped(self.members(23, readme=big))), [])
        for f, v in (("create_version", 63), ("extract_version", 45), ("internal_attr", 1)):
            d = pairz(self.zipped(ma), self.zipped(ma, header={"README.txt": {f: v}}))
            self.assertTrue(any(f in x for x in d), (f, d))
        # volume (the central directory's disk number start; zipfile always writes 0): patched
        zv = bytearray(self.zipped(ma))
        cd = bytes(zv).index(b"PK\x01\x02")
        zv[cd + 34:cd + 36] = b"\x01\x00"
        d = pairz(self.zipped(ma), bytes(zv))
        self.assertTrue(any("volume" in x for x in d), d)
        # the same README bytes in another deflate stream (level 1 vs 9)
        za, zb = self.zipped(ma), self.zipped(ma, level=1)
        self.assertNotEqual(za, zb)
        for mode in ("compare", "replay"):
            d = pairz(za, zb, mode)
            self.assertTrue(any("README.txt: stored bytes" in x for x in d), (mode, d))
        # the manifest's own stream may change with its duration: only its text is compared
        d = pairz(self.zipped(ma), self.zipped(self.members(1234567, readme=big)))
        self.assertEqual(d, [])

    def test_in_a_replay_at_most_the_calls_run_time(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, self.PATH, self.zipped(self.members(22)))])
        ok = act(sb, post=[fentry(sb, self.PATH, self.zipped(self.members(150)))])
        self.assertEqual(rdiff(a, sa, ok, sb), [])
        far = act(sb, post=[fentry(sb, self.PATH, self.zipped(self.members(99999)))])
        self.assertNotEqual(rdiff(a, sa, far, sb), [])

    def test_another_zip_is_compared_byte_for_byte(self):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$TMP/out/other.zip", self.zipped(self.members(22)))])
        b = rec(sb, post=[fentry(sb, "$TMP/out/other.zip", self.zipped(self.members(23)))])
        self.assertNotEqual(diff(a, sa, b, sb, "compare"), [])


class LoadDrainBatch(unittest.TestCase):
    """load-drain-batch (drain-subset): a drain takes any batch of a moved folder (readdir
    order); both sides must take as many, put back as many, and give an entry both took the
    same fate."""
    D = "$ROOT/.sessions/loads-drop/1700000100-2"
    NAMES = ["169900000{}_5000004{}-169899999{}_0.1.0_t.json".format(i, i, i) for i in range(1, 6)]

    def side(self, store, left, back=(), tag=0):
        pre = [fentry(store, "{}/{}".format(self.D, n), b'{"v":1,"n":"%s"}\n' % n.encode(), ino=100100 + i)
               for i, n in enumerate(self.NAMES)]
        r = rec(store, pre=pre, call=("hook", "SessionStart"))
        r["post"]["removed"] = ["{}/{}".format(self.D, n) for n in self.NAMES if n not in left]
        # put back by a rename: the same file (inode) as the drained entry of that name
        r["post"]["changed"] = [fentry(store, "$ROOT/.sessions/loads/" + n, b'{"v":1,"n":"%s"}\n' % n.encode(),
                                       ino=100100 + self.NAMES.index(n))
                                for n in back]
        return r

    def pair(self, a, b):
        sa, sb = Mem(), Mem()
        used = {}
        d = normalize.diff_records(a(sa), sa, b(sb), sb, RULES, used, mode="compare")
        return d, used

    def test_another_batch_of_the_same_size(self):
        N = self.NAMES
        d, used = self.pair(lambda s: self.side(s, N[3:]), lambda s: self.side(s, N[:2]))
        self.assertEqual(d, [])
        self.assertTrue(used.get("load-drain-batch"))

    def test_a_drain_past_the_batch_is_caught(self):
        N = self.NAMES
        d, _ = self.pair(lambda s: self.side(s, N[3:]), lambda s: self.side(s, []))
        self.assertTrue(any("took 3 vs 5" in x for x in d), d)
        d, _ = self.pair(lambda s: self.side(s, N[3:]), lambda s: self.side(s, N))
        self.assertNotEqual(d, [])

    def test_another_fate_is_caught(self):
        N = self.NAMES
        d, _ = self.pair(lambda s: self.side(s, N[3:]), lambda s: self.side(s, N[:2], back=[N[2]]))
        self.assertTrue(any("put back 0 vs 1" in x for x in d), d)
        # one put back on each side, but an entry both took went back on one side only
        d, _ = self.pair(lambda s: self.side(s, N[3:], back=[N[0]]), lambda s: self.side(s, N[:2], back=[N[2]]))
        self.assertTrue(any("put back vs gone" in x or "gone vs put back" in x for x in d), d)

    def test_a_kept_entrys_content_is_still_compared(self):
        N = self.NAMES

        def changed(s):
            r = self.side(s, N[3:])
            r["post"]["changed"].append(fentry(s, "{}/{}".format(self.D, N[4]), b"{}\n", ino=100104))
            return r
        d, _ = self.pair(lambda s: self.side(s, N[3:]), changed)
        self.assertNotEqual(d, [])

    def test_an_entry_put_back_on_one_side_only_is_its_own_record(self):
        # side a takes N0-N2 and puts N0 back; side b takes N1-N3 and puts N3 back
        N = self.NAMES
        a = lambda s: self.side(s, N[3:], back=[N[0]])  # noqa: E731
        d, used = self.pair(a, lambda s: self.side(s, [N[0], N[4]], back=[N[3]]))
        self.assertEqual(d, [])
        self.assertTrue(used.get("load-drain-batch"))

        def put(s, data=None, mode="0600", mtime=0, ino=100103):
            r = self.side(s, [N[0], N[4]])
            e = fentry(s, "$ROOT/.sessions/loads/" + N[3], data or b'{"v":1,"n":"%s"}\n' % N[3].encode(), mode=mode, ino=ino)
            e["mtime_rel"] = mtime
            r["post"]["changed"] = [e]
            return r
        # planted: other bytes, another mode, a new mtime (written, not renamed), a new inode
        # with the source's bytes, mode and exact mtime (a copy, utime and unlink: no rename)
        for plant, why in ((dict(data=b'{"v":1,"n":"WRONG","extra":1}\n'), "other bytes"),
                           (dict(mode="0644"), "mode 0644"), (dict(mtime=1), "mtime 1"),
                           (dict(ino=399), "inode 399 vs 100103")):
            for mode in ("compare", "replay"):
                sa, sb = Mem(), Mem()
                d = normalize.diff_records(a(sa), sa, put(sb, **plant), sb, RULES, {}, mode=mode)
                self.assertTrue(any("put back on the actual side only" in x and why in x for x in d), (plant, mode, d))
        # control: the same name put back with wrong bytes on both sides is compared as it is
        d, _ = self.pair(lambda s: put(s, data=b'{"v":1,"n":"WRONG"}\n'), lambda s: put(s))
        self.assertTrue(any("WRONG" in x for x in d), d)

    def test_an_entry_left_on_one_side_only_is_as_it_was(self):
        N = self.NAMES

        def left_changed(s):
            r = self.side(s, [N[0], N[4]])
            r["post"]["changed"].append(fentry(s, "{}/{}".format(self.D, N[0]), b'{"v":1,"n":"x"}\n', ino=100100))
            return r
        d, _ = self.pair(lambda s: self.side(s, N[3:]), left_changed)
        self.assertTrue(any("left on the actual side only" in x for x in d), d)

    # A replay's actual side as tools/helper-replay builds it: callrec.restore writes the
    # record's pre-state into a real folder and its `info` becomes the side's `restored` list
    # (kind, dev, ino, mode, mtime, raw256; no mtime_rel, no sha); post.changed is the whole tree
    # after the call. The review of a41f1c70 found the one-sided checks read a mode that list did
    # not hold ('mode 0644 vs None before'), so every other subset than the recorded one failed.
    TB = T0 + 5 * 86400

    def replay_side(self, store, left, back=(), plant=None):
        import shutil, tempfile
        d = os.path.realpath(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, d)
        root = os.path.join(d, "root")
        r = self.side(store, list(self.NAMES))
        info = {}
        callrec.restore(r, store, {"TMP": d.encode(), "ROOT": root.encode()}, d, mtime_base=self.TB, info=info)
        restored, walked = [], {}
        for real, x in sorted(info.items()):
            rel = os.fsdecode(real)
            if not rel.startswith(root + "/"):
                continue
            restored.append(dict(x, path="$ROOT" + rel[len(root):]))
            if x["kind"] == "file":   # the walk reads the mode itself, as helper-replay's walk does
                walked[rel.rpartition("/")[2]] = "{:04o}".format(os.lstat(real).st_mode & 0o7777)
        byname = {x["path"].rpartition("/")[2]: x for x in restored if x["kind"] == "file"}
        post = []
        for n in left:
            x = byname[n]
            e = fentry(store, "{}/{}".format(self.D, n), b'{"v":1,"n":"%s"}\n' % n.encode(), mode=walked[n], ino=x["ino"], dev=x["dev"])
            e.pop("mtime_rel")
            e["mtime"], e["raw256"] = x["mtime"], x["raw256"]
            post.append(e)
        for n in back:
            x = byname[n]
            data = b'{"v":1,"n":"%s"}\n' % n.encode()
            e = fentry(store, "$ROOT/.sessions/loads/" + n, data, mode=walked[n], ino=x["ino"], dev=x["dev"])
            e.pop("mtime_rel")
            e["mtime"], e["raw256"] = x["mtime"], x["raw256"]
            if plant and plant[0] == n:
                kind, v = plant[1], plant[2]
                if kind == "data":
                    e["sha"], e["raw256"], e["size"] = store.put(v), callrec.sha256(v), len(v)
                elif kind == "ino":
                    e["ino"] = v
                else:
                    e[kind] = v
            post.append(e)
        for e in post:
            if plant and plant[0] == e["path"].rpartition("/")[2] and e["path"].startswith(self.D) and plant[1] != "data":
                e[plant[1]] = plant[2]
            elif plant and plant[0] == e["path"].rpartition("/")[2] and e["path"].startswith(self.D):
                v = plant[2]
                e["sha"], e["raw256"], e["size"] = store.put(v), callrec.sha256(v), len(v)
        return act(store, post=post, restored=restored, t0=self.TB, call=("hook", "SessionStart"))

    def rpair(self, exp_left, exp_back, left, back=(), plant=None):
        sa, sb = Mem(), Mem()
        used = {}
        a = self.side(sa, exp_left, back=exp_back)
        b = self.replay_side(sb, left, back=back, plant=plant)
        d = normalize.diff_records(a, sa, b, sb, RULES, used, pre=False, mode="replay")
        return d, used

    def test_restore_info_holds_the_mode(self):
        sb = Mem()
        b = self.replay_side(sb, list(self.NAMES))
        self.assertTrue(b["restored"])
        self.assertTrue(all(x.get("mode") == "0600" for x in b["restored"] if x["kind"] == "file"), b["restored"])

    def test_replay_the_recorded_subset_passes(self):
        N = self.NAMES
        d, _ = self.rpair(N[3:], (), N[3:])
        self.assertEqual(d, [])

    def test_replay_another_subset_of_the_same_size_passes(self):
        # positive control: the replay's readdir took N2-N4 and left N0, N1 (the recording left N3, N4)
        N = self.NAMES
        for left in (N[:2], [N[0], N[4]], [N[1], N[3]]):
            d, used = self.rpair(N[3:], (), left)
            self.assertEqual(d, [], left)
            self.assertTrue(used.get("load-drain-batch"), left)

    def test_replay_another_subset_put_back_passes(self):
        N = self.NAMES
        d, used = self.rpair(N[3:], [N[0]], [N[0], N[4]], back=[N[3]])
        self.assertEqual(d, [])
        self.assertTrue(used.get("load-drain-batch"))

    def test_replay_a_drain_past_the_batch_is_caught(self):
        N = self.NAMES
        d, _ = self.rpair(N[3:], (), [])
        self.assertTrue(any("took 3 vs 5" in x for x in d), d)

    def test_replay_planted_left_and_put_back_entries_are_caught(self):
        N = self.NAMES
        wrong = b'{"v":1,"n":"WRONG","extra":1}\n'
        # an entry left on the replay's side only (N0) that is not as it was
        for plant, why in (((N[0], "data", wrong), "other bytes"), ((N[0], "mode", "0644"), "mode 0644 vs 0600"),
                           ((N[0], "mtime", self.TB + 7), "mtime"), ((N[0], "ino", 7), "inode 7 vs")):
            d, _ = self.rpair(N[3:], (), [N[0], N[4]], plant=plant)
            self.assertTrue(any("left on the actual side only" in x and why in x for x in d), (plant, d))
        # an entry put back on the replay's side only (N3) that is not its record moved
        for plant, why in (((N[3], "data", wrong), "other bytes"), ((N[3], "mode", "0644"), "mode 0644 vs 0600"),
                           ((N[3], "mtime", self.TB + 7), "mtime"), ((N[3], "ino", 7), "inode 7 vs")):
            d, _ = self.rpair(N[3:], [N[0]], [N[0], N[4]], back=[N[3]], plant=plant)
            self.assertTrue(any("put back on the actual side only" in x and why in x for x in d), (plant, d))



class RegexBudgetCut(unittest.TestCase):
    """regex-budget-cut (budget-cut): where a process's real-clock pattern budget runs out is
    the clock's; each side's markers must run from its cut to the same last position, and only
    the positions one side cut may differ, each with one row in that side's log."""
    W = "$ROOT/.watch"
    RID = "U-06#285/37/1"

    def row(self, i, why="budget", key="deny_class_patterns"):
        return ('{"v":1,"ev":"regex_timeout","sid":"$SID","key":"%s","index":%d,"why":"%s"}\n' % (key, i, why)).encode()

    def side(self, store, cut, last=20, rows=None, marker=b"", extra=b""):
        log = b'{"v":1,"ev":"permission_denied","sid":"$SID"}\n'
        log += b"".join(self.row(i) for i in (range(cut, last + 1) if rows is None else rows)) + extra
        post = [fentry(store, self.W + "/$SID.classic.jsonl", log, ino=500)]
        post += [fentry(store, "{}/$SID/once/regex_timeout.deny_class_patterns.{}.budget".format(self.W, i),
                        marker if i == cut else b"", ino=600 + i) for i in range(cut, last + 1)]
        r = rec(store, post=post, call=("hook", "PermissionDenied"))
        r["id"] = self.RID
        return r

    def pair(self, a, b):
        sa, sb = Mem(), Mem()
        used = {}
        d = normalize.diff_records(a(sa), sa, b(sb), sb, RULES, used, mode="compare")
        return d, used

    def test_another_cut_is_set_aside(self):
        d, used = self.pair(lambda s: self.side(s, 4), lambda s: self.side(s, 3))
        self.assertEqual(d, [])
        self.assertTrue(used.get("regex-budget-cut"))

    def test_the_same_cut_needs_no_rule(self):
        d, used = self.pair(lambda s: self.side(s, 4), lambda s: self.side(s, 4))
        self.assertEqual(d, [])
        self.assertFalse(used.get("regex-budget-cut"))

    def test_a_gap_or_another_last_position_is_caught(self):
        def gap(s):
            r = self.side(s, 3)
            r["post"]["changed"] = [e for e in r["post"]["changed"] if not e["path"].endswith(".7.budget")]
            return r
        d, _ = self.pair(lambda s: self.side(s, 4), gap)
        self.assertTrue(any("have a gap" in x for x in d), d)
        d, _ = self.pair(lambda s: self.side(s, 4), lambda s: self.side(s, 3, last=19))
        self.assertTrue(any("last position 20 vs 19" in x for x in d), d)

    def test_a_cut_on_one_side_only_is_caught(self):
        def none(s):
            r = self.side(s, 3)
            r["post"]["changed"] = r["post"]["changed"][:1]
            return r
        d, _ = self.pair(lambda s: self.side(s, 4), none)
        self.assertNotEqual(d, [])

    def test_a_marker_with_bytes_is_caught(self):
        d, _ = self.pair(lambda s: self.side(s, 4), lambda s: self.side(s, 3, marker=b"x"))
        self.assertTrue(any("no empty file" in x for x in d), d)

    def test_a_missing_doubled_or_wrong_row_is_caught(self):
        # the extra marker with no row of its own
        d, _ = self.pair(lambda s: self.side(s, 4), lambda s: self.side(s, 3, rows=range(4, 21)))
        self.assertTrue(any("holds 0 rows of position 3" in x for x in d), d)
        # its row twice
        d, _ = self.pair(lambda s: self.side(s, 4), lambda s: self.side(s, 3, extra=self.row(3)))
        self.assertTrue(any("holds 2 rows of position 3" in x for x in d), d)
        # the position the other side cut, written as a timeout row: not the cut's row
        d, _ = self.pair(lambda s: self.side(s, 4), lambda s: self.side(s, 3, rows=range(4, 21), extra=self.row(3, why="timeout")))
        self.assertNotEqual(d, [])
        # a row of a position the side ran
        d, _ = self.pair(lambda s: self.side(s, 4, extra=self.row(3)), lambda s: self.side(s, 3))
        self.assertTrue(any("which it ran" in x for x in d), d)

    def test_the_rest_of_the_log_is_still_compared(self):
        d, _ = self.pair(lambda s: self.side(s, 4),
                         lambda s: self.side(s, 3, extra=b'{"v":1,"ev":"permission_denied","sid":"$SID"}\n'))
        self.assertNotEqual(d, [])

    def test_a_cut_at_the_first_position_on_one_side_is_caught(self):
        # planted: a helper that ran no pattern (a budget of nothing) cuts at 1; the first
        # pattern runs while more than 10 ms of the budget is left (userre.pm run)
        for mode in ("compare", "replay"):
            sa, sb = Mem(), Mem()
            d = normalize.diff_records(self.side(sa, 4), sa, self.side(sb, 1), sb, RULES, {}, mode=mode)
            self.assertTrue(any("position 1 or before on one side only" in x for x in d), (mode, d))
        # a cut at 2 still differs only by the clock
        d, used = self.pair(lambda s: self.side(s, 4), lambda s: self.side(s, 2))
        self.assertEqual(d, [])
        self.assertTrue(used.get("regex-budget-cut"))
        # both at 1: no difference to set aside
        d, used = self.pair(lambda s: self.side(s, 1), lambda s: self.side(s, 1))
        self.assertEqual(d, [])

    def test_another_record_is_not_set_aside(self):
        # `records`: U-06 from step 37 on; the same markers in another record are compared as
        # they are
        def other(cut):
            def f(s):
                r = self.side(s, cut)
                r["id"] = "U-06#285/36/1"
                return r
            return f
        d, used = self.pair(other(4), other(3))
        self.assertTrue(any("regex_timeout.deny_class_patterns.3.budget" in x for x in d), d)
        self.assertFalse(used.get("regex-budget-cut"))


class RegexSlowNote(unittest.TestCase):
    """regex-slow-note: the note of a pattern that a busy machine stopped once and that then matched."""
    P = "$ROOT/.watch/$SID/once/regex_slow.deny_class_patterns.d2d11e39d9f0e8e1"

    def two(self, a=None, b=None, rid="U-06#285/37/1", path=P, mode="replay"):
        sa, sb = Mem(), Mem()
        x, y = (r(s, post=[] if v is None else [fentry(s, path, v)], stdin=b"x" * 300) for r, s, v in ((rec, sa, a), (act, sb, b)))
        x["id"] = rid
        return diff(x, sa, y, sb, mode)

    def test_on_one_side(self):
        self.assertEqual(self.two(b=b"40 15\n"), [])
        self.assertEqual(self.two(a=b"300 124\n"), [])

    def test_what_a_busy_machine_does_not_explain(self):
        # the pattern's own time, a longer text than the hook got, two stops, no such line; both sides, and unlike
        for v in (b"40 125\n", b"40 0\n", b"301 15\n", b"40 15\n40 15\n", b"40 15", b"", b"x\n"):
            self.assertNotEqual(self.two(b=v), [], v)
        self.assertNotEqual(self.two(a=b"40 15\n", b=b"40 200\n"), [])
        self.assertNotEqual(self.two(b=b"40 15\n", rid="U-06#285/36/1"), [])
        self.assertNotEqual(self.two(b=b"40 15\n", path=self.P + "0"), [])
        self.assertNotEqual(self.two(b=b"40 15\n", mode="compare"), [])
        # a note that stays is told with what it holds
        self.assertIn("unexpected (b'40 250\\n', and the hook's input has 300 bytes)", self.two(b=b"40 250\n")[0])


class AlikeRootsByKnownNumbers(unittest.TestCase):
    """prime: two volatile roots alike in all they hold but values (two approval files that
    differ in their nonce and a drawn digest) are numbered in the order of the numbers an
    earlier text gave their names' values, not in their name order (AT-AP-25#331/24)."""
    SID = "11111111-2222-4333-8444-555555555555"
    DA, DB = "a0" * 32, "bb" * 32

    def side(self, store, n_old, n_new, swap=False):
        def appr(n, dg):
            return ('{"lines":{"U-14":"%s"},"nonce":"%s","origins":{"U-14":"human"},"session_id":"$SID","v":1}\n'
                    % (dg, n)).encode()
        da, db = (self.DB, self.DA) if swap else (self.DA, self.DB)
        # the stage folders' published files name the nonces in the order they were made
        # (the plain rows file numbers them first)
        rows = ('{"nonce":"%s"}\n{"nonce":"%s"}\n' % (n_old, n_new)).encode()
        pre = [fentry(store, "$ROOT/.sessions/rows.jsonl", rows, ino=10),
               fentry(store, "$ROOT/.sessions/approvals/$SID.{}.json".format(n_old), appr(n_old, da), ino=11),
               fentry(store, "$ROOT/.sessions/approvals/$SID.{}.json".format(n_new), appr(n_new, db), ino=12)]
        return rec(store, pre=pre, call=("handoff-state", "--sid", "$SID"))

    def pair(self, a, b):
        sa, sb = Mem(), Mem()
        return normalize.diff_records(a(sa), sa, b(sb), sb, RULES, {}, mode="compare")

    def test_names_in_another_order_compare_equal(self):
        # the old file's nonce sorts first in one recording and last in the other
        self.assertEqual(self.pair(lambda s: self.side(s, "3afac563", "7f707c2e"),
                                   lambda s: self.side(s, "d3cd2eef", "23e08008")), [])

    def test_swapped_digests_are_caught(self):
        # a digest another file names first (the plain rows file) has its number before the
        # approval files are read: the old file holding the new one's digest is a difference
        def named(s, n_old, n_new, swap):
            r = self.side(s, n_old, n_new, swap)
            rows = ('{"nonce":"%s"}\n{"nonce":"%s"}\n{"U-14":"%s"}\n' % (n_old, n_new, self.DA)).encode()
            r["pre"][0] = fentry(s, "$ROOT/.sessions/rows.jsonl", rows, ino=10)
            return r
        self.assertEqual(self.pair(lambda s: named(s, "3afac563", "7f707c2e", False),
                                   lambda s: named(s, "d3cd2eef", "23e08008", False)), [])
        self.assertNotEqual(self.pair(lambda s: named(s, "3afac563", "7f707c2e", False),
                                      lambda s: named(s, "d3cd2eef", "23e08008", True)), [])


if __name__ == "__main__":
    unittest.main()
