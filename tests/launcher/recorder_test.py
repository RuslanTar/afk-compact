#!/usr/bin/python3
"""tests/launcher/recorder_test.py: the session recorder, in a temp HOME,
through a test build's launcher.

Usage: python3 -B tests/launcher/recorder_test.py [-v] [-k PATTERN]
Needs perl (the recorder is Perl) and python3. Builds a test build (tools/build --test-build:
only its launcher carries the recorder) in a new temp folder, removed at the end.

Covers the recorder's acceptance 1-4 and the review's test gaps:
  1  a scripted sequence (SessionStart, PreCompact, PostCompact, Stop, plus the mod calls ident,
     log and prev-copy), with the transcript inside the session's scope, is recorded and replays
     against Perl with no difference (tools/helper-replay --session): SessionStart, ident, log,
     PreCompact and PostCompact pass; prev-copy and Stop, whose pre-state holds a stash the
     recorder keeps without its bytes, are skipped with that reason, never failed. The
     same sequence with the transcript outside the recorded folders skips the four hooks
     (transcript-not-recorded);
  2  with no switch file nothing is written;
  3  the overhead per hook call, median and p95 over 50 calls, with recording off and on (a
     fresh session, and one whose log holds about 1 MiB of rows); printed as RECORDER-OVERHEAD lines;
  4  a report bundle and a watch report made in the recorded HOME hold no recording file;
and: a stash is never blobbed and a secret in stdin is withheld, a password, a session
cookie and a bare cloud key (WARN rules) too, each named by an HMAC under the session's key and
never by a plain sha256; the cap stops recording, logs one row and deletes nothing, `dir=` is
ignored; a recordings folder the recorder did not make, a session folder without its
marker, a recordings folder inside a git work tree or overlapping the handoff root are never
written to; STORE_RECORD_DIR never takes over (or chmods) a folder that is not already
marked; a golden call it cannot record (a read-only raw/ or record folder, no perl) leaves a
recorder-failed or no-perl note at STORE_RECORD_FAULT. Review of 430540c and 953f08b:
first calls of a session truly at once all record (cold and warm HOME); a file left unchanged under changed rules is withheld in pre and post and
reaches no converted record; the passed verdicts are keyed; a token in a folder name or link target
records nothing of the call; a stale raw/.note-<pid> is neither read nor deleted; the user's
secret_extra_rules on a plugin that cannot read them record nothing. Review of 430540c..242ad0c:
a passed verdict holds only for the rules and masked folders it was made under (a value stored
under narrower rules or another TMPDIR is scanned again); JSON escaping is undone up to eight
levels; no link in the recorder's folders is written through; STORE_RECORD_DIR takes only a
marked folder; an old session folder without its mark is refused without the wait; a plugin
that reads secret_extra_rules (main's helper lib from a git archive) applies a user HARD or WARN
rule and a NAME rule; a session replay stopped by a signal exits 128+signal and leaves no temp
folder. Review of 3867ef7: a non-UUID --sid gets no session folder and no log-folder scope; a
deny-listed name (.netrc, *.key, .env*) is kept without its bytes; a passed verdict covers the
scan's code (an in-place edit of secrets.pm scans again); calls at once at or just under the cap
log one row and store no blob past it; a planted .lock records nothing; a folder swapped for a
link while the call runs is not written through; a value stored under narrower rules and now
withheld gets one recorder.log row. 0.1.17: in a copy without the test-stage marker,
STORE_TEST_MODE=1 is no test mode: a golden call records and notes nothing (no perl to record with
included), the status-line meter stays silent, and the helper names the switches it ignores.
"""
import json, os, re, shutil, statistics, subprocess, sys, tempfile, time, unittest, uuid, zipfile

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
import isolate as ISO  # noqa: E402  (the fake home a helper-replay run gets)
SID ="7a1b2c3d-1111-4222-8333-444455556666"
CLAUDE_PID = "424242:Tue Oct 21 09:00:00 2026"
NOW = "2026-10-21T14:05:12+03:00"
# A fake token the plugin's HARD rule github-token matches, built here so this file holds none.
TOKEN = "gh" + "p_" + "Zq8" * 12
BUILD = None
NAME = None


def setUpModule():
    global BUILD, NAME
    with open(os.path.join(REPO, "brand.json"), encoding="utf-8") as f:
        NAME = json.load(f)["name"]
    BUILD = os.path.realpath(tempfile.mkdtemp(prefix="recorder-test-"))
    r = subprocess.run([sys.executable, "-B", os.path.join(REPO, "tools", "build"), "--test-build", "--out",
                        os.path.join(BUILD, "tb")], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError("tools/build --test-build: " + r.stdout + r.stderr)
    # the consent keys come from the case's HOME, and the test switches count (STORE_TEST_MODE=1 needs
    # the test-stage marker in the plugin root: helper/lib/testgate.pm, the launcher and the recorder,
    # 0.1.17), as tests/helper/run.pl stages a plugin
    for mark in (".test-consent-home", ".store-test-stage"):
        with open(os.path.join(BUILD, "tb", "plugin", mark), "w", encoding="utf-8") as f:
            f.write("helper test stage\n")


def tearDownModule():
    if BUILD:
        shutil.rmtree(BUILD, ignore_errors=True)


def launcher():
    return os.path.join(BUILD, "tb", "plugin", "scripts", NAME + "-store")


def tree(root):
    """{relative path: bytes or None (a folder)} of everything under root."""
    out = {}
    for d, dirs, files in os.walk(root):
        for x in dirs:
            out[os.path.relpath(os.path.join(d, x), root)] = None
        for x in files:
            p = os.path.join(d, x)
            with open(p, "rb") as f:
                out[os.path.relpath(p, root)] = f.read()
    return out


class Home:
    """A temp HOME with a handoff root, a project transcript and, when asked, the switch."""

    def __init__(self, switch=True, switch_text="", handoff_root=None):
        self.t = os.path.realpath(tempfile.mkdtemp(prefix="rec-home-"))
        self.home = os.path.join(self.t, "home")
        self.root = handoff_root(self.home) if handoff_root else os.path.join(self.home, ".local", "state", NAME, "handoffs")
        self.watch = os.path.join(self.root, ".watch")
        self.cwd = os.path.join(self.t, "work")
        self.tmpdir = os.path.join(self.t, "tmp")
        self.transcript = os.path.join(self.home, ".claude", "projects", "p", SID + ".jsonl")
        for d in (self.watch, self.cwd, self.tmpdir, os.path.dirname(self.transcript)):
            os.makedirs(d, exist_ok=True)
        with open(self.transcript, "w", encoding="utf-8") as f:
            f.write(json.dumps({"type": "user", "message": {"role": "user", "content": "hi"}, "sessionId": SID}) + "\n")
        self.extra = {}
        self.launcher = None    # a launcher of another plugin copy (default: the test build's)
        if handoff_root:
            self.extra["CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT"] = self.root
        if switch:
            self.switch(switch_text)

    def switch(self, text=""):
        with open(os.path.join(self.watch, "record-calls"), "w", encoding="utf-8") as f:
            f.write(text)

    def close(self):
        shutil.rmtree(self.t, ignore_errors=True)

    @property
    def recordings(self):
        return os.path.join(self.home, ".cache", NAME + "-recordings")

    @property
    def keys(self):
        return os.path.join(self.home, ".cache", NAME + "-recorder-keys")

    def env(self):
        e = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": self.home, "TMPDIR": self.tmpdir, "LANG": "C",
             "STORE_TEST_MODE": "1", "STORE_TEST_CLAUDE_PID": CLAUDE_PID, "STORE_TEST_NOW": NOW,
             # whatever the launcher's table routes: with no native build its fallback leaves a row
             "STORE_HELPER": "perl"}
        e.update(self.extra)
        return e

    def call(self, argv, stdin=b""):
        r = subprocess.run([self.launcher or launcher()] + argv, input=stdin, cwd=self.cwd, env=self.env(),
                           capture_output=True, timeout=120)
        return r

    def hook(self, event, **fields):
        payload = dict({"session_id": SID, "transcript_path": self.transcript, "cwd": self.cwd,
                        "hook_event_name": event}, **fields)
        r = self.call(["hook", event], json.dumps(payload).encode())
        assert r.returncode == 0 and r.stderr == b"", (event, r.returncode, r.stderr)
        return r

    def dispatch(self, nonce):
        """The record a compaction request in the plugin's own form leaves, with this nonce."""
        d = os.path.join(self.watch, SID, "dispatch")
        os.makedirs(d, 0o700, exist_ok=True)
        with open(os.path.join(d, nonce + ".json"), "w", encoding="utf-8") as f:
            json.dump({"v": 1, "nonce": nonce, "session_id": SID, "actor": "unknown", "agent_id": None, "trigger": "manual",
                       "channel": "classic", "resume_pref": "sessionstart", "midturn": False, "tags": [],
                       "instructions_sha8": "00000000", "instructions_bytes": 4000, "cc_version": None, "load_id": None,
                       "pid": None, "pid_lstart": None, "ts": NOW}, f)

    def sequence(self, summary="<summary>\n# work\n## Resume here\nStatus: active\n</summary>"):
        """SessionStart, the mod's ident and log, PreCompact, PostCompact, prev-copy, Stop."""
        out = [self.hook("SessionStart", source="startup")]
        out.append(self.call(["ident", "--sid", SID]))
        row = {"v": 1, "ts": NOW, "ev": "turn_end", "sid": SID, "actor": "main", "writer": "mod", "pid": None,
               "plugin_version": "0.1.0", "cc_version": None, "turn_seq": 1}
        out.append(self.call(["log", "--sid", SID, "--json", json.dumps(row)]))
        out.append(self.hook("PreCompact", trigger="manual", custom_instructions=""))
        out.append(self.hook("PostCompact", trigger="manual", compact_summary=summary))
        out.append(self.call(["prev-copy", "--sid", SID, "--actor", "main"]))
        out.append(self.hook("Stop", stop_hook_active=False))
        return out

    def session_dir(self):
        return os.path.join(self.recordings, SID)

    def raws(self):
        d = os.path.join(self.session_dir(), "raw")
        out = []
        for f in sorted(os.listdir(d)) if os.path.isdir(d) else []:
            if f.endswith(".json"):
                with open(os.path.join(d, f), "rb") as fh:
                    out.append(json.loads(fh.read().decode("utf-8")))
        return out


def replay(session_dir):
    r = subprocess.run([sys.executable, "-B", os.path.join(REPO, "tools", "helper-replay"), "--session", session_dir, "-v"],
                       capture_output=True, text=True, timeout=600)
    return r


def replay_counts(r):
    """(total, pass, fail, skipped) from a replay's REPLAY: line; None when it printed none."""
    last = [ln for ln in r.stdout.splitlines() if ln.startswith("REPLAY:")]
    m = re.search(r"\((\d+) records: (\d+) pass, (\d+) fail, (\d+) skipped", last[0]) if last else None
    return tuple(map(int, m.groups())) if m else None


def plugin_copy(dest):
    """A copy of the test build's plugin folder at dest; its launcher."""
    shutil.copytree(os.path.join(BUILD, "tb", "plugin"), dest, symlinks=True)
    return os.path.join(dest, "scripts", NAME + "-store")


class Recorder(unittest.TestCase):
    def setUp(self):
        self.homes = []

    def tearDown(self):
        for h in self.homes:
            h.close()

    def mk(self, **kw):
        h = Home(**kw)
        self.homes.append(h)
        return h

    # acceptance 2
    def test_no_switch_writes_nothing(self):
        h = self.mk(switch=False)
        h.sequence()
        self.assertFalse(os.path.exists(os.path.join(h.home, ".cache")), "a .cache folder appeared")
        names = [p for p in tree(h.t) if re.search(r"recording|/raw/|/blobs/", p)]
        self.assertEqual(names, [])

    def replay_by_call(self, h):
        """Replay h's session: (counts, {call name: PASS|FAIL|SKIP <reason>}, stdout). The replay
        prints a line for each failure and skip (-v); every other record passed."""
        names = {}
        for f in sorted(os.listdir(os.path.join(h.session_dir(), "raw"))):
            if f.endswith(".json"):
                with open(os.path.join(h.session_dir(), "raw", f), "rb") as fh:
                    call = json.loads(fh.read().decode("utf-8"))["call"]
                names["session#" + f[:-5]] = " ".join(call[:2]) if call[0] == "hook" else call[0]
        r = replay(h.session_dir())
        counts = replay_counts(r)
        self.assertIsNotNone(counts, r.stdout[-3000:] + r.stderr[-2000:])
        seen = {}
        for ln in r.stdout.splitlines():
            m = re.match(r"(FAIL|SKIP|TIMING) (session#[0-9]+-[0-9]+)(?::? ?([a-z-]+))?", ln)
            if m and m.group(2) in names:
                seen[m.group(2)] = m.group(1) + (" " + m.group(3) if m.group(1) == "SKIP" and m.group(3) else "")
        out = {}
        for rid, call in names.items():
            self.assertNotIn(call, out, "one call of each kind in the sequence")
            out[call] = seen.get(rid, "PASS")
        return counts, out, r.stdout

    # acceptance 1: the scripted sequence with the transcript inside the session's scope (as
    # the recording must hold it for a hook to replay), so the four hooks are compared too
    # (review of 3867ef7: with the transcript outside, only the mod's two calls were)
    def test_sequence_records_and_replays(self):
        h = self.mk()
        h.transcript = os.path.join(h.watch, SID + ".t.jsonl")
        shutil.copy(os.path.join(h.home, ".claude", "projects", "p", SID + ".jsonl"), h.transcript)
        h.sequence()
        raws = h.raws()
        self.assertEqual(len(raws), 7, "one raw capture per call")
        self.assertTrue(os.path.isfile(os.path.join(h.recordings, ".store-recordings")))
        self.assertTrue(os.path.isfile(os.path.join(h.session_dir(), ".store-recording")))
        for d in (h.recordings, h.session_dir(), os.path.join(h.session_dir(), "raw"), os.path.join(h.session_dir(), "blobs")):
            self.assertEqual(os.stat(d).st_mode & 0o777, 0o700, d)
        for raw in raws:
            self.assertEqual(raw["map"]["SID"], SID)
            self.assertEqual(raw["roots"][0]["scope"], {"sid": SID})
        # the helper writes no file whose name the plugin's deny list names
        self.assertEqual([e["p"] for raw in raws for root in raw["roots"] for e in root["pre"] + root["post"]
                          if e.get("withheld") == "deny-name"], [])
        (total, passed, failed, skipped), by_call, out = self.replay_by_call(h)
        self.assertTrue("REPLAY: PASS" in out, out[-3000:])
        self.assertEqual((total, passed, failed, skipped), (7, 5, 0, 2), out[-3000:])
        # prev-copy and the Stop after it see the stash PostCompact made (kept without its bytes)
        self.assertEqual(by_call, {"hook SessionStart": "PASS", "ident": "PASS", "log": "PASS",
                                   "hook PreCompact": "PASS", "hook PostCompact": "PASS",
                                   "prev-copy": "SKIP pre-state-without-bytes",
                                   "hook Stop": "SKIP pre-state-without-bytes"}, out[-3000:])
        print("\nT20-REPLAY: {} calls recorded; replayed against Perl: {} pass (SessionStart, ident, log, "
              "PreCompact, PostCompact), {} fail, {} skipped (prev-copy and Stop: their pre-state holds a "
              "withheld stash)".format(total, passed, failed, skipped), file=sys.stderr)

    # the same sequence with the transcript where Claude Code writes it (the config folder's
    # projects/, outside the recording): the four hooks are skipped, never failed
    def test_sequence_transcript_outside_skipped(self):
        h = self.mk()
        h.sequence()
        (total, passed, failed, skipped), by_call, out = self.replay_by_call(h)
        self.assertTrue("REPLAY: PASS" in out, out[-3000:])
        self.assertEqual((total, passed, failed, skipped), (7, 2, 0, 5), out[-3000:])
        self.assertEqual(by_call, {"hook SessionStart": "SKIP transcript-not-recorded", "ident": "PASS",
                                   "log": "PASS", "hook PreCompact": "SKIP transcript-not-recorded",
                                   "hook PostCompact": "SKIP transcript-not-recorded",
                                   "prev-copy": "SKIP pre-state-without-bytes",
                                   "hook Stop": "SKIP transcript-not-recorded"}, out[-3000:])

    # review of 430540c..242ad0c (major): a hook reads the transcript its input names. One outside
    # the recorded folders makes the replay skip the call (never fail it); one inside the session's
    # own scope is recorded, so its Stop hooks replay and compare.
    def test_hook_replay_needs_transcript(self):
        row = {"v": 1, "ts": NOW, "ev": "turn_end", "sid": SID, "actor": "main", "writer": "mod", "pid": None,
               "plugin_version": "0.1.0", "cc_version": None, "turn_seq": 1}
        for inside in (False, True):
            h = self.mk()
            if inside:
                h.transcript = os.path.join(h.watch, SID + ".t.jsonl")
                shutil.copy(os.path.join(h.home, ".claude", "projects", "p", SID + ".jsonl"), h.transcript)
            h.hook("SessionStart", source="startup")
            for i in range(3):
                h.call(["log", "--sid", SID, "--json", json.dumps(dict(row, turn_seq=i + 1))])
                h.hook("Stop", stop_hook_active=False)
            stops = [raw for raw in h.raws() if raw["call"][:2] == ["hook", "Stop"]]
            self.assertTrue(stops and all(raw["stdin"].get("withheld") is None for raw in stops))
            self.assertFalse([e for raw in stops for root in raw["roots"] for e in root["pre"]
                              if e["k"] == "f" and e.get("blob") is False], "a Stop pre-state lost bytes")
            r = replay(h.session_dir())
            counts = replay_counts(r)
            self.assertIsNotNone(counts, r.stdout[-3000:] + r.stderr[-2000:])
            total, passed, failed, skipped = counts
            self.assertEqual((total, failed), (7, 0), r.stdout[-3000:])
            skips = [ln for ln in r.stdout.splitlines() if ln.startswith("SKIP")]
            if inside:
                self.assertEqual((passed, skipped), (7, 0), r.stdout[-3000:])
            else:
                self.assertEqual((passed, skipped), (3, 4), r.stdout[-3000:])
                self.assertTrue(all("transcript-not-recorded" in ln for ln in skips), skips)

    # a stash is never blobbed, a secret in stdin is withheld
    def test_stash_never_blobbed_and_secret_withheld(self):
        h = self.mk()
        # the helper keeps a summary's text only when its marker names a dispatch record of this session
        h.dispatch("c1000001")
        h.sequence(summary="<summary>\n\u27ea" + NAME + " v1 n=c1000001 s=main\u27eb\n# work\n## Resume here\nStatus: active\ntoken "
                           + TOKEN + "\n\u27ea/" + NAME + " n=c1000001\u27eb\n</summary>")
        stash = [p for p, b in tree(os.path.join(h.watch, SID)).items() if b and TOKEN.encode() in b]
        self.assertTrue(any("pending/" in p for p in stash), "the helper stashed the summary: {}".format(stash))
        leaks = [p for p, b in tree(h.recordings).items() if b and TOKEN.encode() in b]
        self.assertEqual(leaks, [], "the token reached the recordings")
        pending = [e for raw in h.raws() for root in raw["roots"] for e in root["pre"] + root["post"]
                   if "/pending/" in "/" + e["p"] + "/" and e["k"] == "f"]
        self.assertTrue(pending)
        self.assertTrue(all(e.get("withheld") == "stash" and e.get("blob") is False for e in pending), pending)
        post = [raw for raw in h.raws() if raw["call"][:2] == ["hook", "PostCompact"]][0]
        self.assertEqual(post["stdin"].get("withheld"), "secret")

    # WARN-class secrets are withheld too, and named by an HMAC
    def test_warn_secrets_withheld_and_keyed(self):
        import hashlib, hmac
        # built here so this file holds none: a password pair, a cookie header, a bare cloud key
        pw = "pass" + "word=" + "Hunt3r" + "Tw0Secret"
        cookie = "Coo" + "kie: session=" + "abcdef0123456789" * 2
        cloud = "wJalr" + "XUtnFEMI/K7MDENG/bPxRfi" + "CYEXAMPLEKEY"
        h = self.mk()
        h.hook("SessionStart", source="startup")
        r = h.call(["hook", "Stop"], json.dumps({"session_id": SID, "transcript_path": h.transcript, "cwd": h.cwd,
                                                 "hook_event_name": "Stop", "stop_hook_active": False,
                                                 "last_assistant_message": "\n".join([pw, cookie, cloud])}).encode())
        self.assertEqual(r.returncode, 0)
        row = {"v": 1, "ts": NOW, "ev": "turn_end", "sid": SID, "actor": "main", "writer": "mod", "pid": None,
               "plugin_version": "0.1.0", "cc_version": None, "turn_seq": 1, "note": pw}
        h.call(["log", "--sid", SID, "--json", json.dumps(row)])
        files = tree(h.recordings)
        for s in (pw, cookie, cloud, "Hunt3rTw0Secret"):
            leaks = [p for p, b in files.items() if b and s.encode() in b]
            self.assertEqual(leaks, [], "{!r} reached the recordings".format(s[:12]))
        raws = h.raws()
        stop = [raw for raw in raws if raw["call"][:2] == ["hook", "Stop"]][0]
        self.assertEqual(stop["stdin"].get("withheld"), "secret")
        log = [raw for raw in raws if raw["call"][:1] == ["log"]][0]
        held = [a for a in log["call"] if isinstance(a, dict)]
        self.assertEqual([a.get("withheld") for a in held], ["secret"], log["call"])
        # the withheld names are keyed: no plain sha256 of a withheld value appears anywhere, and
        # the key sits outside the recordings folder (a copy of it carries no key)
        key_file = os.path.join(h.keys, SID + ".key")
        with open(key_file, encoding="utf-8") as f:
            key = bytes.fromhex(f.read().strip())
        self.assertEqual(os.stat(key_file).st_mode & 0o777, 0o600)
        self.assertEqual(os.stat(h.keys).st_mode & 0o777, 0o700)
        arg = json.dumps(row).encode()
        plain = hashlib.sha256(arg).hexdigest()
        self.assertEqual(held[0]["sha"], hmac.new(key, plain.encode(), hashlib.sha256).hexdigest())
        blob_text = b"".join(b for b in tree(h.recordings).values() if b)
        self.assertNotIn(plain.encode(), blob_text)
        self.assertEqual([p for p in tree(h.recordings) if p.endswith(".key") or "/.key" in "/" + p], [])
        self.assertNotIn(key.hex().encode(), blob_text)
        # each of the three alone is enough
        for s in (pw, cookie, cloud):
            n = len(h.raws())
            h.call(["hook", "Stop"], json.dumps({"session_id": SID, "transcript_path": h.transcript, "cwd": h.cwd,
                                                 "hook_event_name": "Stop", "stop_hook_active": False,
                                                 "last_assistant_message": "see " + s + " here"}).encode())
            raws = h.raws()
            self.assertEqual(len(raws), n + 1)
            new = [raw for raw in raws if raw["call"][:2] == ["hook", "Stop"]][-1]
            self.assertEqual(new["stdin"].get("withheld"), "secret", s[:12])

    def stop(self, h, message, env=None):
        payload = {"session_id": SID, "transcript_path": h.transcript, "cwd": h.cwd, "hook_event_name": "Stop",
                   "stop_hook_active": False, "last_assistant_message": message}
        if env:
            h.extra = dict(h.extra, **env)
        try:
            r = h.call(["hook", "Stop"], json.dumps(payload).encode())
        finally:
            for k in env or {}:
                h.extra.pop(k, None)
        self.assertEqual(r.returncode, 0)
        return [raw for raw in h.raws() if raw["call"][:2] == ["hook", "Stop"]][-1]

    def assert_nowhere(self, h, *secrets):
        files = tree(h.recordings)
        for s in secrets:
            leaks = [p for p, b in files.items() if b and s.encode() in b]
            self.assertEqual(leaks, [], "{!r}... reached the recordings".format(s[:6]))

    # review of 1f0fad2: a secret inside a JSON string (one level of escaping in hook stdin and in
    # a --json argument) is withheld too
    def test_json_quoted_secrets_withheld(self):
        pw = "Hunt3r" + "Tw0Secret"
        h = self.mk()
        h.hook("SessionStart", source="startup")
        stop = self.stop(h, 'Use this config: {"pass' + 'word": "' + pw + '", "user": "admin"}')
        self.assertEqual(stop["stdin"].get("withheld"), "secret")
        # PermissionDenied: the tool input is a JSON object, its command a JSON body in a string
        r = h.call(["hook", "PermissionDenied"], json.dumps({
            "session_id": SID, "transcript_path": h.transcript, "cwd": h.cwd, "hook_event_name": "PermissionDenied",
            "tool_name": "Bash", "tool_input": {"command": "curl -d '{\"api_" + "key\":\"" + pw + "\"}' https://x.invalid"}}).encode())
        self.assertEqual(r.returncode, 0)
        denied = [raw for raw in h.raws() if raw["call"][:2] == ["hook", "PermissionDenied"]][-1]
        self.assertEqual(denied["stdin"].get("withheld"), "secret")
        # a mod `log` call whose --json row holds a JSON text in a string member
        row = {"v": 1, "ts": NOW, "ev": "turn_end", "sid": SID, "actor": "main", "writer": "mod", "pid": None,
               "plugin_version": "0.1.0", "cc_version": None, "turn_seq": 1,
               "note": json.dumps({"pass" + "word": pw})}
        h.call(["log", "--sid", SID, "--json", json.dumps(row)])
        log = [raw for raw in h.raws() if raw["call"][:1] == ["log"]][-1]
        self.assertEqual([a.get("withheld") for a in log["call"] if isinstance(a, dict)], ["secret"], log["call"])
        self.assert_nowhere(h, pw)

    # review of 1f0fad2: high-entropy is no longer exempt; the call's own folders are masked first
    def test_high_entropy_secrets_withheld(self):
        bare = "Zq8fK2mX9pL4" + "vN7wR1tY6bU3eH5jW0sA" + "Qm4Rt8Lp2Xc6Vb9N"
        azure = "Eby8vdM02xNOcqFlqUwJPLlmEtlCDXJ1OUzFT50uSRZ6IFsuFq2UVErCz4I6tq" + "/K1SZFPTOtr/KBHBeksoGMGw=="
        h = self.mk()
        h.hook("SessionStart", source="startup")
        for s in (bare, azure):
            stop = self.stop(h, "the api tok" + "en is " + s)
            self.assertEqual(stop["stdin"].get("withheld"), "secret", s[:6])
        # an allowed environment name with a token in its value
        stop = self.stop(h, "done", env={"CLAUDE_PLUGIN_OPTION_WEBHOOK_URL": "https://hooks.invalid/" + bare})
        self.assertEqual(stop["env"]["CLAUDE_PLUGIN_OPTION_WEBHOOK_URL"].get("withheld"), "secret")
        self.assertIsNone(stop["stdin"].get("withheld"), "a plain Stop was withheld: the temp paths are not masked")
        self.assert_nowhere(h, bare, azure)

    # review of 1f0fad2: calls without a session id share a folder, not a key
    def test_sidless_calls_unlinkable(self):
        pw = "pass" + "word=" + "Hunt3r" + "Tw0Secret"
        h = self.mk()
        for _ in range(2):
            r = h.call(["hook", "Stop"], json.dumps({"hook_event_name": "Stop", "cwd": h.cwd,
                                                     "last_assistant_message": pw}).encode())
            self.assertEqual(r.returncode, 0)
        d = os.path.join(h.recordings, "unknown", "raw")
        raws = []
        for f in sorted(os.listdir(d)):
            if f.endswith(".json"):
                with open(os.path.join(d, f), "rb") as fh:
                    raws.append(json.loads(fh.read().decode("utf-8")))
        self.assertEqual(len(raws), 2)
        self.assertEqual([x["stdin"].get("withheld") for x in raws], ["secret", "secret"])
        self.assertNotEqual(raws[0]["stdin"]["sha"], raws[1]["stdin"]["sha"])
        self.assertFalse(os.path.exists(os.path.join(h.keys, "unknown.key")))

    # review of 1f0fad2 and 430540c: first calls of a session at once all record, in a fresh HOME
    # (the recordings and key folders are made by them too) and beside an earlier session (warm).
    # Each call reads its stdin from a file, so all of them start before any is waited on.
    def parallel_round(self, warm, n=8):
        h = self.mk()
        if warm:
            other = dict(session_id="0" + SID[1:], transcript_path=h.transcript, cwd=h.cwd, hook_event_name="Stop",
                         stop_hook_active=False)
            h.call(["hook", "Stop"], json.dumps(other).encode())
        pf = os.path.join(h.t, "payload.json")
        with open(pf, "wb") as f:
            f.write(json.dumps({"session_id": SID, "transcript_path": h.transcript, "cwd": h.cwd,
                                "hook_event_name": "Stop", "stop_hook_active": False}).encode())
        fhs = [open(pf, "rb") for _ in range(n)]
        try:
            procs = [subprocess.Popen([launcher(), "hook", "Stop"], stdin=fh, stdout=subprocess.PIPE,
                                      stderr=subprocess.PIPE, cwd=h.cwd, env=h.env()) for fh in fhs]
            outs = [p.communicate(timeout=120) for p in procs]
        finally:
            for fh in fhs:
                fh.close()
        self.assertEqual([p.returncode for p in procs], [0] * n)
        self.assertEqual([e for _, e in outs if e], [])
        return h

    def test_parallel_first_calls(self):
        lost = []
        for rnd in range(6):
            for warm in (False, True):
                h = self.parallel_round(warm)
                if len(h.raws()) != 8:
                    lost.append("round {} {}: {} of 8 recorded".format(rnd, "warm" if warm else "cold", len(h.raws())))
                with open(os.path.join(h.keys, SID + ".key"), encoding="utf-8") as f:
                    self.assertRegex(f.read(), r"\A[0-9a-f]{64}\n\Z")
                self.assertEqual([p for p in os.listdir(h.keys) if p.endswith(".tmp")], [])
                h.close()
                self.homes.remove(h)
        self.assertEqual(lost, [], "a first call of the session went unrecorded")

    # review of 1f0fad2: a stored blob passes unscanned only with a verdict of its own (passed/)
    def test_rule_change_rescans_stored_blobs(self):
        import hashlib
        pw = "pass" + "word=" + "Hunt3r" + "Tw0Secret"
        h = self.mk()
        h.hook("SessionStart", source="startup")
        payload = json.dumps({"session_id": SID, "transcript_path": h.transcript, "cwd": h.cwd,
                              "hook_event_name": "Stop", "stop_hook_active": False,
                              "last_assistant_message": pw}).encode()
        # as if stored by a recorder whose rules did not find it: the blob is there, with no
        # verdict for the rules in force now
        with open(os.path.join(h.session_dir(), "blobs", hashlib.sha256(payload).hexdigest()), "wb") as f:
            f.write(payload)
        h.call(["hook", "Stop"], payload)
        stop = [raw for raw in h.raws() if raw["call"][:2] == ["hook", "Stop"]][-1]
        self.assertEqual(stop["stdin"].get("withheld"), "secret")

    # review of 430540c: a file the call leaves unchanged, blobbed under older rules, is withheld
    # in post as in pre, and a converted record holds none of its bytes
    def test_rule_change_unchanged_file_withheld(self):
        import hashlib
        sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
        import callrec
        h = self.mk()
        h.hook("SessionStart", source="startup")
        secret = "Zq8fK2mX9pL4" + "vN7wR1tY6bU3eH5jW0sA" + "Qm4Rt8Lp2Xc6Vb9N"
        content = ("the api tok" + "en is " + secret + "\n").encode()
        fdir = os.path.join(h.watch, SID)
        os.makedirs(fdir, exist_ok=True)
        with open(os.path.join(fdir, "probe-note.txt"), "wb") as f:
            f.write(content)
        sha = hashlib.sha256(content).hexdigest()
        with open(os.path.join(h.session_dir(), "blobs", sha), "wb") as f:
            f.write(content)
        h.hook("Stop", stop_hook_active=False)
        raw = h.raws()[-1]
        seen = {}
        for root in raw["roots"]:
            for side in ("pre", "post"):
                for e in root[side]:
                    if isinstance(e["p"], str) and e["p"].endswith("probe-note.txt"):
                        seen[side] = e
        self.assertEqual(sorted(seen), ["post", "pre"])
        for side, e in seen.items():
            self.assertEqual((e.get("withheld"), e.get("blob")), ("secret", False), side)
            self.assertNotEqual(e.get("h"), sha, side)
        out = os.path.join(h.t, "converted")
        conv = callrec.Converter(h.session_dir(), out)
        name = sorted(f for f in os.listdir(os.path.join(h.session_dir(), "raw")) if f.endswith(".json"))[-1]
        rec = conv.convert(os.path.join(h.session_dir(), "raw", name))
        self.assertEqual([e for e in rec["post"]["changed"] if "probe-note" in json.dumps(e["path"])], [])
        for p, b in tree(out).items():
            self.assertFalse(b and secret.encode() in b, p)

    # review of 430540c and 430540c..242ad0c: the passed verdicts are named under the session's key
    # (two sessions storing the same bytes share no name, and no name is a plain sha256), and the
    # sid-less folder keeps none
    def test_passed_verdicts_keyed(self):
        h = self.mk()
        h.hook("SessionStart", source="startup")
        other = "0" + SID[1:]
        for sid in (SID, other):
            h.call(["log", "--sid", sid, "--json", json.dumps({"v": 1, "ts": NOW, "ev": "turn_end", "sid": "x", "actor": "main",
                                                               "writer": "mod", "pid": None, "turn_seq": 1})])
        h.call(["hook", "Stop"], json.dumps({"hook_event_name": "Stop", "cwd": h.cwd}).encode())
        names = []
        for sid in (SID, other):
            d = os.path.join(h.recordings, sid)
            names.append(set(os.listdir(os.path.join(d, "passed"))))
            self.assertTrue(names[-1])
            self.assertTrue(all(re.fullmatch(r"[0-9a-f]{64}", n) for n in names[-1]), names[-1])
            self.assertFalse(names[-1] & set(os.listdir(os.path.join(d, "blobs"))), "a verdict is named by a plain sha256")
            self.assertEqual(os.listdir(os.path.join(d, "passed")) and
                             {os.path.getsize(os.path.join(d, "passed", n)) for n in names[-1]}, {0})
        # the same `log` argument bytes in both sessions: no shared verdict name
        self.assertFalse(names[0] & names[1])
        self.assertFalse(os.path.exists(os.path.join(h.recordings, "unknown", "passed")))
        self.assertFalse(os.path.exists(os.path.join(h.session_dir(), ".scan-rules")))

    # review of 430540c..242ad0c: a value that passed under narrower rules is scanned again when the
    # rules come back to the session's first set (one folder-wide fingerprint let it through), and
    # one that passed with other folders masked (another TMPDIR) is scanned again too
    def test_verdict_per_rules_and_masked_folders(self):
        sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
        import callrec
        h = self.mk()
        h.launcher = plugin_copy(os.path.join(h.t, "plugin"))
        spec = os.path.join(h.t, "plugin", "assets", "handoff-spec.json")
        with open(spec, "rb") as f:
            narrow = f.read()
        d = json.loads(narrow.decode("utf-8"))
        d["secret_rules"].append({"id": "probe-zebra", "class": "HARD", "re": "zebra[0-9]{4}"})
        wide = json.dumps(d, indent=2).encode()

        def rules(text):
            with open(spec, "wb") as f:
                f.write(text)

        def probe_entries(name):
            raw = h.raws()[-1]
            return [(e.get("withheld"), e.get("blob")) for root in raw["roots"] for side in ("pre", "post")
                    for e in root[side] if isinstance(e["p"], str) and e["p"].endswith(name)]

        secret = "zebra" + "1234"
        fdir = os.path.join(h.watch, SID)
        os.makedirs(fdir, exist_ok=True)
        rules(wide)
        h.hook("SessionStart", source="startup")
        with open(os.path.join(fdir, "probe.txt"), "w", encoding="utf-8") as f:
            f.write("id " + secret + " here\n")
        rules(narrow)
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(probe_entries("probe.txt"), [(None, True), (None, True)], "the narrower rules store it")
        rules(wide)
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(probe_entries("probe.txt"), [("secret", False), ("secret", False)])
        # the blob stored under the narrower rules stays, and the recordings' log says so once
        # (review of 3867ef7)
        log = os.path.join(h.recordings, "recorder.log")

        def now_withheld():
            with open(log, encoding="utf-8") as f:
                return [r for r in map(json.loads, f) if r["ev"] == "recorder_blob_now_withheld"]
        rows = now_withheld()
        self.assertEqual([r["sid"] for r in rows], [SID], rows)
        self.assertRegex(rows[0]["mac"], r"\A[0-9a-f]{64}\Z")
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(len(now_withheld()), 1, "a second row for the same value")
        out = os.path.join(h.t, "converted")
        name = sorted(f for f in os.listdir(os.path.join(h.session_dir(), "raw")) if f.endswith(".json"))[-1]
        callrec.Converter(h.session_dir(), out).convert(os.path.join(h.session_dir(), "raw", name))
        self.assertEqual([p for p, b in tree(out).items() if b and secret.encode() in b], [])
        # masked folders: a bare high-entropy token that is part of TMPDIR is masked away with it, so a
        # file naming that path passes; under another TMPDIR the same bytes are scanned again
        token = "Zq8fK2mX9pL4" + "vN7wR1tY6bU3eH5jW0sA" + "Qm4Rt8Lp2Xc6Vb9N"
        odd = os.path.join(h.t, "tmp-" + token)
        os.makedirs(odd)
        with open(os.path.join(fdir, "paths.txt"), "w", encoding="utf-8") as f:
            f.write("scratch at " + odd + "/x\n")
        n = len(h.raws())
        h.extra["TMPDIR"] = odd
        try:
            h.hook("Stop", stop_hook_active=False)
        finally:
            del h.extra["TMPDIR"]
        self.assertEqual(len(h.raws()), n + 1)
        self.assertEqual(probe_entries("paths.txt"), [(None, True), (None, True)], "masked with its TMPDIR")
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(probe_entries("paths.txt"), [("secret", False), ("secret", False)], "another TMPDIR")

    # review of 430540c: a token in a folder name is not hidden by the folder's placeholder: the
    # hook input naming it is withheld, and a call whose own paths (cwd, a link target) hold it is
    # not recorded at all
    def test_secret_in_paths_not_recorded(self):
        h = self.mk()
        h.hook("SessionStart", source="startup")
        n = len(h.raws())
        good_cwd = h.cwd
        h.cwd = os.path.join(h.t, "proj-" + TOKEN)
        os.makedirs(h.cwd)
        r = h.call(["hook", "Stop"], json.dumps({"session_id": SID, "transcript_path": h.transcript, "cwd": h.cwd,
                                                 "hook_event_name": "Stop", "stop_hook_active": False}).encode())
        self.assertEqual(r.returncode, 0)
        self.assertEqual(len(h.raws()), n, "a call whose cwd holds a token was recorded")
        # the same text as hook input of a call from a clean cwd: withheld
        h.cwd = good_cwd
        stop = self.stop(h, "worked in " + os.path.join(h.t, "proj-" + TOKEN))
        self.assertEqual(stop["stdin"].get("withheld"), "secret")
        n = len(h.raws())
        os.symlink("/nonexistent/" + TOKEN, os.path.join(h.watch, SID + ".lnk"))
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(len(h.raws()), n, "a call whose log folder holds a link to a token was recorded")
        self.assert_nowhere(h, TOKEN)

    # review of 953f08b: a note left by a killed recorder is never read as a later call's helper,
    # and never deleted
    def test_stale_note_ignored(self):
        h = self.mk()
        h.hook("SessionStart", source="startup")
        raw_dir = os.path.join(h.session_dir(), "raw")
        p = subprocess.run(["/bin/sh", "-c", "echo $$"], capture_output=True, text=True)
        base = int(p.stdout.strip())
        planted = [os.path.join(raw_dir, ".note-{}".format(n)) for n in range(base + 1, base + 400)]
        for x in planted:
            with open(x, "w") as f:
                f.write("helper=STALE reason=planted\n")
        h.hook("Stop", stop_hook_active=False)
        raw = h.raws()[-1]
        self.assertNotIn("STALE", raw["helper"])
        self.assertTrue(raw["helper"].startswith("helper="), raw["helper"])
        self.assertEqual([x for x in planted if not os.path.exists(x)], [])
        self.assertEqual([f for f in os.listdir(raw_dir) if f.startswith(".note-") and "-" in f[6:]], [])

    # review of 430540c: a plugin without secret_extra_rules support cannot scan while the user has
    # set such rules, so nothing of the call is recorded. Since 0.1.x the helper reads the rules
    # (secrets::rules), so the plugin here is a copy of the test build whose secrets.pm has no
    # secrets::rules (the scan of a plugin from before that support)
    def test_user_rules_without_support_record_nothing(self):
        h = self.mk()
        h.launcher = plugin_copy(os.path.join(h.t, "plugin"))
        sp = os.path.join(h.t, "plugin", "helper", "lib", "secrets.pm")
        with open(sp, encoding="utf-8") as f:
            text = f.read()
        self.assertIn("\nsub rules {", text)
        text = re.sub(r"\brules\(\)", "_rules_unread()", text.replace("\nsub rules {", "\nsub _rules_unread {"))
        with open(sp, "w", encoding="utf-8") as f:
            f.write(text)
        cfg = os.path.join(h.home, ".claude", "settings.json")
        for i, (opts, env, recorded) in enumerate((({"secret_extra_rules": "HARD:zebra[0-9]{4}"}, {}, False),
                                    ({"secret_extra_rules": ""}, {}, True),
                                    ({}, {"CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES": "WARN:okapi[0-9]{4}"}, False),
                                    ({}, {"CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES": "${user_config.secret_extra_rules}"}, True))):
            with open(cfg, "w", encoding="utf-8") as f:
                json.dump({"pluginConfigs": {NAME + "@inline": {"options": opts}}}, f)
            n = len(h.raws())
            h.extra = dict(h.extra, **env)
            try:
                r = h.call(["hook", "Stop"], json.dumps({
                    "session_id": SID, "transcript_path": h.transcript, "cwd": h.cwd, "hook_event_name": "Stop",
                    "stop_hook_active": False, "last_assistant_message": "id zebra{} here".format(1000 + i)}).encode())
            finally:
                for k in env:
                    h.extra.pop(k, None)
            self.assertEqual(r.returncode, 0)
            self.assertEqual(len(h.raws()), n + (1 if recorded else 0), (opts, env))
            if not recorded:
                self.assert_nowhere(h, "zebra{}".format(1000 + i))
        # a settings file that cannot be parsed counts as setting them
        with open(cfg, "w", encoding="utf-8") as f:
            f.write('{"pluginConfigs": {"secret_extra_rules": ')
        n = len(h.raws())
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(len(h.raws()), n)

    # what a withheld session log costs a replay (review of 1f0fad2): after one mod row holding a
    # password, every later call sees <sid>.jsonl without its bytes and is skipped
    def test_withheld_session_log_coverage(self):
        h = self.mk()
        h.sequence()
        row = {"v": 1, "ts": NOW, "ev": "turn_end", "sid": SID, "actor": "main", "writer": "mod", "pid": None,
               "plugin_version": "0.1.0", "cc_version": None, "turn_seq": 2, "note": "pass" + "word=" + "Hunt3r" + "Tw0Secret"}
        h.call(["log", "--sid", SID, "--json", json.dumps(row)])
        for _ in range(3):
            h.hook("Stop", stop_hook_active=False)
        r = replay(h.session_dir())
        last = [ln for ln in r.stdout.splitlines() if ln.startswith("REPLAY:")]
        self.assertTrue(last and last[0].startswith("REPLAY: PASS"), r.stdout[-3000:] + r.stderr[-2000:])
        m = re.search(r"\((\d+) records: (\d+) pass, (\d+) fail, (\d+) skipped", last[0])
        total, passed, failed, skipped = map(int, m.groups())
        self.assertEqual((total, failed), (11, 0))
        print("\nT20-WITHHELD-LOG: 7 calls, then a mod row holding a password and 3 Stop hooks: {} records, "
              "{} pass, {} skipped (the session log is withheld from then on)".format(total, passed, skipped),
              file=sys.stderr)
        self.assertGreaterEqual(skipped, 4)

    # review of 430540c..242ad0c: STORE_RECORD_DIR takes only a folder that already
    # carries .store-record-dir (run.pl --record writes it first). A foreign, an empty or a new one
    # is left as it was (a stray STORE_TEST_MODE=1 and STORE_RECORD_DIR in a hook's environment
    # record nothing, and no secret of the environment or stdin is written).
    def test_record_dir_foreign_folder_left_alone(self):
        h = self.mk(switch=False)
        foreign = os.path.join(h.t, "foreign")
        os.makedirs(foreign)
        os.chmod(foreign, 0o755)
        with open(os.path.join(foreign, "b.txt"), "w") as f:
            f.write("not the recorder's\n")
        empty = os.path.join(h.t, "empty")
        os.makedirs(empty)
        os.chmod(empty, 0o755)
        new = os.path.join(h.t, "new", "rec")
        marked = os.path.join(h.t, "marked")
        os.makedirs(marked)
        os.chmod(marked, 0o755)
        with open(os.path.join(marked, ".store-record-dir"), "w") as f:
            f.write("raw captures\n")
        for d in (foreign, empty, new, marked):
            h.extra = {"STORE_RECORD_DIR": d, "GITHUB_TOKEN": TOKEN}
            h.hook("Stop", stop_hook_active=False)
        h.extra = {}
        self.assertEqual(os.stat(foreign).st_mode & 0o777, 0o755)
        self.assertEqual(sorted(os.listdir(foreign)), ["b.txt"])
        self.assertEqual((os.listdir(empty), os.stat(empty).st_mode & 0o777), ([], 0o755))
        self.assertFalse(os.path.exists(os.path.join(h.t, "new")), "a new record folder was made")
        # a marked folder is taken: its mode left as it was, one raw capture
        self.assertEqual(os.stat(marked).st_mode & 0o777, 0o755)
        self.assertEqual(len([f for f in os.listdir(os.path.join(marked, "raw")) if f.endswith(".json")]), 1)

    # AT-WF-01: a golden call the recorder cannot record (here its raw/ folder is
    # read-only, as the --record folder was to a launcher in the OS sandbox) runs as it would,
    # and leaves a recorder-failed note naming the call and the cause at STORE_RECORD_FAULT (a
    # new file); without that variable nothing is noted.
    def golden(self, h, tag, fault=None, base=None):
        d = os.path.join(h.t, "rec-" + tag.replace("/", "-"))
        os.makedirs(d)
        with open(os.path.join(d, ".store-record-dir"), "w") as f:
            f.write("raw captures\n")
        h.extra = {"STORE_RECORD_DIR": d, "STORE_RECORD_TAG": tag, "STORE_RECORD_BASE": base or h.cwd}
        if fault:
            h.extra["STORE_RECORD_FAULT"] = fault
        return d

    def test_golden_call_not_recorded_leaves_a_note(self):
        h = self.mk(switch=False)
        fault = os.path.join(h.cwd, "err-1-1.unrecorded")
        d = self.golden(h, "7/1/1", fault=fault)
        os.makedirs(os.path.join(d, "raw"))
        os.makedirs(os.path.join(d, "blobs"))
        os.chmod(os.path.join(d, "raw"), 0o500)
        try:
            r = h.hook("Stop", stop_hook_active=False)
        finally:
            os.chmod(os.path.join(d, "raw"), 0o700)
            h.extra = {}
        self.assertEqual((r.returncode, r.stderr), (0, b""))
        self.assertEqual(os.listdir(os.path.join(d, "raw")), [], "a capture or note in a read-only raw/")
        with open(fault, encoding="utf-8") as f:
            note = json.loads(f.read())
        self.assertEqual({k: note[k] for k in ("format", "unrecorded", "tag")},
                         {"format": "store-raw-capture/1", "unrecorded": "recorder-failed", "tag": "7/1/1"})
        self.assertRegex(note["why"], r"\A(?:set-up|the capture): .*(?:raw|Permission denied)", note["why"])
        # the note is a new file: one already there is left as it was
        with open(fault, "w") as f:
            f.write("kept\n")
        self.golden(h, "7/2/1", fault=fault)
        os.chmod(os.path.join(h.t, "rec-7-2-1"), 0o500)
        try:
            h.hook("Stop", stop_hook_active=False)
        finally:
            os.chmod(os.path.join(h.t, "rec-7-2-1"), 0o700)
            h.extra = {}
        with open(fault) as f:
            self.assertEqual(f.read(), "kept\n")
        # without STORE_RECORD_FAULT the call runs as it would and nothing is noted anywhere
        d = self.golden(h, "8/1/1")
        os.makedirs(os.path.join(d, "raw"))
        os.chmod(os.path.join(d, "raw"), 0o500)
        before = tree(h.t)
        try:
            r = h.hook("Stop", stop_hook_active=False)
        finally:
            os.chmod(os.path.join(d, "raw"), 0o700)
            h.extra = {}
        self.assertEqual((r.returncode, r.stderr), (0, b""))
        self.assertEqual(sorted(p for p in tree(h.t) if p not in before and "/blobs/" not in p and not p.endswith("/blobs")), [])
        # a session recording leaves no such note anywhere (its rows go to recorder.log)
        self.assertFalse(os.path.exists(os.path.join(h.home, ".cache")))

    # the launcher with no perl to record with (a perl first on PATH that fails the version
    # check): its no-perl note goes to STORE_RECORD_FAULT when that is set
    def test_golden_no_perl_note_at_the_fault_path(self):
        h = self.mk(switch=False)
        bad = os.path.join(h.t, "badperl")
        os.makedirs(bad)
        with open(os.path.join(bad, "perl"), "w") as f:
            f.write("#!/bin/sh\nexit 1\n")
        os.chmod(os.path.join(bad, "perl"), 0o755)
        fault = os.path.join(h.cwd, "err-2-1.unrecorded")
        d = self.golden(h, "9/2/1", fault=fault)
        h.extra["PATH"] = bad + ":/usr/bin:/bin:/usr/sbin:/sbin"
        try:
            r = h.call(["hook", "Stop"], json.dumps({"session_id": SID, "hook_event_name": "Stop"}).encode())
        finally:
            h.extra = {}
        self.assertEqual(r.returncode, 0, r.stderr)
        with open(fault, encoding="utf-8") as f:
            self.assertEqual(json.loads(f.read()), {"format": "store-raw-capture/1", "unrecorded": "no-perl", "tag": "9/2/1"})
        self.assertFalse(os.path.exists(os.path.join(d, "raw")), "a raw/ folder with no perl to record")

    # 0.1.17: a copy of the test build without the test-stage marker (.store-test-stage) is no test
    # stage, so STORE_TEST_MODE=1 turns no switch on: a golden STORE_RECORD_DIR records nothing and
    # notes nothing (also with no perl to record with, where the launcher alone decides), the
    # launcher starts no recorder (no `perl -x`), the status-line meter stays silent, and the real
    # helper names the STORE_TEST_* switches it ignores
    def test_no_test_stage_no_test_switches(self):
        h = self.mk(switch=False)
        h.launcher = plugin_copy(os.path.join(h.t, "plugin"))
        os.remove(os.path.join(h.t, "plugin", ".store-test-stage"))
        fault = os.path.join(h.cwd, "err-3-1.unrecorded")
        d = self.golden(h, "3/1/1", fault=fault)
        golden = dict(h.extra)
        before = tree(h.t)
        r = h.hook("Stop", stop_hook_active=False)
        self.assertEqual((r.returncode, r.stderr), (0, b""))
        bar = h.call(["cache", "--bar"])
        self.assertEqual((bar.returncode, bar.stderr), (0, b""))
        ident = h.call(["ident", "--sid", SID])
        self.assertIn(b"ident: test switches ignored (not a test stage): STORE_TEST_CLAUDE_PID, STORE_TEST_MODE, "
                      b"STORE_TEST_NOW\n", ident.stderr)
        # the launcher's own STORE_RECORD_DIR line: a perl first on PATH that logs how it is started
        # and runs the real one. A launcher that took the folder would start it as the recorder
        # (`perl -x`), whose own gate refuses the folder, so nothing else would show it
        logp = os.path.join(h.t, "logperl")
        os.makedirs(logp)
        log = os.path.join(h.t, "logperl.log")
        with open(os.path.join(logp, "perl"), "w") as f:
            f.write("#!/bin/sh\nprintf '%s\\n' \"${{1-}}\" >>'{}'\nexec /usr/bin/perl \"$@\"\n".format(log))
        os.chmod(os.path.join(logp, "perl"), 0o755)
        h.extra = dict(golden, PATH=logp + ":/usr/bin:/bin:/usr/sbin:/sbin")
        try:
            r = h.call(["ident", "--sid", SID])
        finally:
            h.extra = dict(golden)
        self.assertEqual(r.returncode, 0, r.stderr)
        with open(log, encoding="utf-8") as f:
            starts = f.read().splitlines()
        self.assertTrue(starts, "the PATH's perl never ran")
        self.assertNotIn("-x", starts, "the launcher started the recorder outside a test stage: {}".format(starts))
        bad = os.path.join(h.t, "badperl")
        os.makedirs(bad)
        with open(os.path.join(bad, "perl"), "w") as f:
            f.write("#!/bin/sh\nexit 1\n")
        os.chmod(os.path.join(bad, "perl"), 0o755)
        h.extra = dict(golden, PATH=bad + ":/usr/bin:/bin:/usr/sbin:/sbin")
        try:
            r = h.call(["hook", "Stop"], json.dumps({"session_id": SID, "hook_event_name": "Stop"}).encode())
        finally:
            h.extra = {}
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertFalse(os.path.exists(fault), "a note at the fault path outside a test stage")
        self.assertFalse(os.path.exists(os.path.join(d, "raw")), "a raw/ folder outside a test stage")
        made = sorted(p for p in tree(h.t) if p not in before and not p.startswith(("badperl", "logperl")))
        self.assertEqual([p for p in made if p.startswith(os.path.relpath(d, h.t))], [], made)
        self.assertFalse(os.path.exists(h.recordings), "a session recording without the switch")

    # the cap: never delete; stop at the cap with one row; dir= ignored
    def test_cap_stops_and_deletes_nothing(self):
        elsewhere = os.path.join(tempfile.gettempdir(), "never-" + uuid.uuid4().hex)
        h = self.mk(switch_text="cap_mb=1\ndir={}\n".format(elsewhere))
        os.makedirs(os.path.join(h.recordings, "zz-other"))
        with open(os.path.join(h.recordings, ".store-recordings"), "w") as f:
            f.write("x\n")
        big = os.path.join(h.recordings, "zz-other", "big.bin")
        with open(big, "wb") as f:
            f.write(b"\1" * (2 << 20))
        before = tree(h.recordings)
        h.hook("SessionStart", source="startup")
        h.hook("Stop", stop_hook_active=False)
        after = tree(h.recordings)
        for p, b in before.items():
            self.assertIn(p, after)
            self.assertEqual(after[p], b, p)
        self.assertFalse(os.path.exists(h.session_dir()), "recorded past the cap")
        with open(os.path.join(h.recordings, "recorder.log"), encoding="utf-8") as f:
            rows = [json.loads(ln) for ln in f if ln.strip()]
        self.assertEqual([r["ev"] for r in rows], ["recorder_capped"])
        self.assertFalse(os.path.exists(elsewhere), "dir= was honoured")
        h.switch("cap_mb=64\n")
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(len(h.raws()), 1, "a raised cap records again")
        self.assertEqual(tree(h.recordings)["zz-other/big.bin"], before["zz-other/big.bin"])

    def test_foreign_recordings_folder_left_alone(self):
        h = self.mk()
        os.makedirs(h.recordings)
        with open(os.path.join(h.recordings, "mine.txt"), "w") as f:
            f.write("not the recorder's\n")
        before = tree(h.recordings)
        h.sequence()
        self.assertEqual(tree(h.recordings), before)

    def test_session_folder_without_marker_left_alone(self):
        h = self.mk()
        h.hook("SessionStart", source="startup")
        os.remove(os.path.join(h.session_dir(), ".store-recording"))
        before = tree(h.session_dir())
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(tree(h.session_dir()), before)

    def test_work_tree_refused(self):
        h = self.mk()
        os.makedirs(os.path.join(h.home, ".git"))
        h.sequence()
        self.assertFalse(os.path.exists(h.recordings))

    def test_overlap_with_handoff_root_refused(self):
        h = self.mk(handoff_root=lambda home: home)
        h.sequence()
        self.assertFalse(os.path.exists(h.recordings))

    # acceptance 4
    def test_report_and_watch_report_hold_no_recording(self):
        h = self.mk()
        h.sequence()
        self.assertTrue(h.raws())
        out = os.path.join(h.t, "report-out")
        os.makedirs(out)
        r = h.call(["report", "--out", out])
        self.assertIn(r.returncode, (0,), r.stdout + r.stderr)
        zips = [os.path.join(out, f) for f in os.listdir(out) if f.endswith(".zip")]
        self.assertEqual(len(zips), 1, os.listdir(out))
        with zipfile.ZipFile(zips[0]) as z:
            for n in z.namelist():
                self.assertNotRegex(n, r"recording|record-calls|/raw/|/blobs/")
                self.assertNotIn(b"store-raw-capture", z.read(n), n)
        wr = os.path.join(h.t, "watch-report.md")
        r = h.call(["watch", "report", "--since", "all", "--out", wr])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        with open(wr, "rb") as f:
            text = f.read()
        self.assertNotIn(b"store-raw-capture", text)
        self.assertNotIn((NAME + "-recordings").encode(), text)

    # review of 430540c..242ad0c: JSON escaping is undone until nothing changes (up to 8 levels)
    def test_deeply_quoted_secret_withheld(self):
        h = self.mk()
        h.hook("SessionStart", source="startup")
        v = '{"pass' + 'word": "' + "Hunt3r" + 'Tw0Secret"}'
        for level in range(1, 9):    # JSON string levels around the pair in the hook's stdin
            stop = self.stop(h, v)
            self.assertEqual(stop["stdin"].get("withheld"), "secret", "{} levels".format(level))
            v = json.dumps(v)
        self.assert_nowhere(h, "Hunt3r" + "Tw0Secret")

    # review of 430540c..242ad0c: nothing is written through a link planted in the recorder's
    # folders (recorder.log, the lock, the counter); review of 3867ef7: a lock that cannot be
    # opened records nothing (it no longer counts without the lock)
    def test_links_in_own_folders_not_followed(self):
        h = self.mk()
        h.hook("SessionStart", source="startup")
        victim = os.path.join(h.t, "victim.txt")
        with open(victim, "w") as f:
            f.write("precious\n")
        gone = os.path.join(h.t, "never-made")
        os.symlink(victim, os.path.join(h.recordings, "recorder.log"))
        h.switch("cap_mb=0\n")
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(len(h.raws()), 1, "recorded at the cap")
        h.switch("")
        lock = os.path.join(h.recordings, ".lock")
        os.remove(lock)
        os.symlink(gone, lock)
        h.hook("Stop", stop_hook_active=False)
        self.assertEqual(len(h.raws()), 1, "recorded without the lock")
        self.assertFalse(os.path.lexists(gone), "a dangling link's target was created")
        os.remove(lock)    # the link this test planted
        h.hook("Stop", stop_hook_active=False)
        with open(victim) as f:
            self.assertEqual(f.read(), "precious\n")
        self.assertEqual(len(h.raws()), 2, "a call with the lock back and under the raised cap records")
        left = [x for _, _, files in os.walk(h.recordings) for x in files if x.endswith(".tmp")]
        self.assertEqual(left, [])

    # review of 430540c..242ad0c: a session folder whose mark is missing for good (a first call
    # killed before writing it) is refused at once, not after the half-second wait for a parallel
    # first call's mark. A call that waits sleeps for half a second, so on any host it takes longer
    # than that: one unmarked call that is faster, or near the fastest marked one, shows that there
    # is no wait. A loaded host may slow some of the calls, so up to ten are tried.
    def test_old_folder_without_mark_refused_at_once(self):
        h = self.mk()
        h.hook("SessionStart", source="startup")

        def stop():
            t0 = time.monotonic()
            h.hook("Stop", stop_hook_active=False)
            return time.monotonic() - t0
        marked = min(stop() for _ in range(3))
        os.remove(os.path.join(h.session_dir(), ".store-recording"))
        n = len(h.raws())
        time.sleep(2.3)
        limit = max(0.5, marked + 0.35)
        unmarked = []
        while len(unmarked) < 10 and (not unmarked or unmarked[-1] >= limit):
            unmarked.append(stop())
        self.assertEqual(len(h.raws()), n)
        self.assertLess(min(unmarked), limit, "fastest marked {:.3f} s, unmarked {}".format(
            marked, " ".join("{:.3f}".format(x) for x in unmarked)))

    # review of 430540c..242ad0c and of 3867ef7: the branch for a plugin that reads the user's
    # secret_extra_rules (secrets::rules; main's helper lib, staged from a git archive): a user
    # HARD or WARN rule withholds a value; a NAME rule withholds the files it names (deny-name)
    def test_user_rules_with_plugin_support(self):
        h = self.mk()
        ref = os.environ.get("RECORDER_TEST_MAIN_REF", "main")
        arch = os.path.join(h.t, "main-helper")
        os.makedirs(arch)
        git = subprocess.run(["git", "-C", REPO, "archive", ref, "plugin/helper"], capture_output=True, timeout=120)
        if git.returncode != 0:
            self.skipTest("no {} to stage a helper lib with secrets::rules from".format(ref))
        subprocess.run(["tar", "-x", "-C", arch], input=git.stdout, check=True, timeout=120)
        with open(os.path.join(arch, "plugin", "helper", "lib", "secrets.pm"), encoding="utf-8") as f:
            if not re.search(r"^sub rules\b", f.read(), re.M):
                self.skipTest("{}'s secrets.pm has no sub rules".format(ref))
        plugin = os.path.join(h.t, "plugin")
        h.launcher = plugin_copy(plugin)
        shutil.rmtree(os.path.join(plugin, "helper"))
        shutil.copytree(os.path.join(arch, "plugin", "helper"), os.path.join(plugin, "helper"))
        cfg = os.path.join(h.home, ".claude", "settings.json")
        # a file only a user NAME rule names (the shipped deny list has no *.plan): its bytes are
        # kept until the rule names it, then withheld as deny-name (review of 3867ef7: the
        # recorder applies NAME rules instead of recording nothing)
        fdir = os.path.join(h.watch, SID)
        os.makedirs(fdir, exist_ok=True)
        with open(os.path.join(fdir, "probe.plan"), "w", encoding="utf-8") as f:
            f.write("launch at dawn, code word marmot\n")
        for rules, text, want, plan in (("", "plain words", None, (None, True)),
                                        ("HARD:zebra[0-9]{4}", "id zebra1234 here", "secret", (None, True)),
                                        ("WARN:okapi[0-9]{4}", "id okapi5678 here", "secret", (None, True)),
                                        ("NAME:*.plan", "plain words", None, ("deny-name", False)),
                                        ("HARD:zebra[0-9]{4};NAME:*.plan", "id zebra1234 here", "secret",
                                         ("deny-name", False))):
            with open(cfg, "w", encoding="utf-8") as f:
                json.dump({"pluginConfigs": {NAME + "@inline": {"options": {"secret_extra_rules": rules}}}}, f)
            n = len(h.raws())
            stop = self.stop(h, text)
            self.assertEqual(len(h.raws()), n + 1, rules)
            self.assertEqual(stop["stdin"].get("withheld"), want, rules)
            seen = [(e.get("withheld"), e.get("blob")) for root in stop["roots"] for side in ("pre", "post")
                    for e in root[side] if isinstance(e["p"], str) and e["p"].endswith("probe.plan")]
            self.assertEqual(seen, [plan, plan], rules)
        self.assert_nowhere(h, "zebra" + "1234", "okapi" + "5678")

    # review of 430540c..242ad0c: a session replay stopped by SIGTERM, SIGINT or SIGHUP exits
    # 128+signal and leaves no replay-* folder in its TMPDIR
    def test_replay_signal_cleanup(self):
        import signal
        h = self.mk()
        h.hook("SessionStart", source="startup")
        row = {"v": 1, "ts": NOW, "ev": "turn_end", "sid": SID, "actor": "main", "writer": "mod", "pid": None,
               "plugin_version": "0.1.0", "cc_version": None, "turn_seq": 1}
        for i in range(24):
            h.call(["log", "--sid", SID, "--json", json.dumps(dict(row, turn_seq=i + 1))])
        for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            tmp = os.path.join(h.t, "replay-tmp-" + sig.name)
            os.makedirs(tmp)
            # helper-replay with the fake home too (tools/lib/isolate.py), as tools/check starts it
            p = subprocess.Popen([sys.executable, "-B", os.path.join(REPO, "tools", "helper-replay"), "--session",
                                  h.session_dir(), "--jobs", "4"], stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                 env=ISO.env(os.path.join(h.t, "iso-" + sig.name), TMPDIR=tmp))
            try:
                deadline = time.monotonic() + 60
                # wait until replays run (a replay-<x> folder beside the converted records)
                while time.monotonic() < deadline and p.poll() is None:
                    if [x for x in os.listdir(tmp) if x.startswith("replay-") and not x.startswith("replay-session-")]:
                        break
                    time.sleep(0.02)
                self.assertIsNone(p.poll(), "the replay ended before it could be signalled")
                p.send_signal(sig)
                p.communicate(timeout=60)
            finally:
                if p.poll() is None:
                    p.kill()
                    p.communicate()
            self.assertEqual(p.returncode, 128 + sig, sig.name)
            self.assertEqual([x for x in os.listdir(tmp) if x.startswith("replay-")], [], sig.name)

    # review of 3867ef7: only a Claude Code session id (a UUID) gets a session folder and the
    # log folder's <sid> entries; a --sid naming a global log-folder entry, or one the helper
    # refuses, is recorded under unknown/ with no log folder listed
    def test_non_uuid_sid_no_scope(self):
        h = self.mk()
        with open(os.path.join(h.watch, "evidence-index.tsv"), "w", encoding="utf-8") as f:
            f.write("0" * 64 + "\t/elsewhere/secret-plans.txt\n")
        os.makedirs(os.path.join(h.watch, ".orphans"))
        with open(os.path.join(h.watch, ".orphans", "0" + SID[1:]), "w", encoding="utf-8") as f:
            f.write("another session's stash marker\n")
        for sid in ("evidence-index.tsv", ".orphans", "-x", "_x"):
            h.call(["ident", "--sid", sid])
        h.call(["ident", "--sid", SID])
        self.assertEqual(sorted(os.listdir(h.recordings)), sorted([".lock", ".store-recordings", ".usage", "unknown", SID]))
        d = os.path.join(h.recordings, "unknown", "raw")
        raws = []
        for f in sorted(os.listdir(d)):
            if f.endswith(".json"):
                with open(os.path.join(d, f), "rb") as fh:
                    raws.append(json.loads(fh.read().decode("utf-8")))
        self.assertEqual(len(raws), 4)
        self.assertEqual([raw["roots"] for raw in raws], [[]] * 4)
        for p, b in tree(h.recordings).items():
            self.assertFalse(b and (b"secret-plans" in b or b"another session" in b), p)
        self.assertEqual(h.raws()[-1]["roots"][0]["scope"], {"sid": SID})

    # review of 3867ef7: a file the plugin's deny list names (.netrc, *.key, .env, ...) is kept
    # without its bytes whatever its content (no text rule matches this .netrc)
    def test_deny_listed_names_withheld(self):
        pw = "Pl41n" + "W0rdz"
        h = self.mk()
        fdir = os.path.join(h.watch, SID)
        os.makedirs(fdir)
        files = {".netrc": "machine api.example.com login bot password " + pw + "\n",
                 "deploy.key": "not a pem block " + pw + "\n", ".env.local": "DB=" + pw + "\n",
                 ".env.example": "DB=changeme\n", "notes.txt": "plain words\n"}
        for n, text in files.items():
            with open(os.path.join(fdir, n), "w", encoding="utf-8") as f:
                f.write(text)
        stop = self.stop(h, "done")
        seen = {}
        for root in stop["roots"]:
            for side in ("pre", "post"):
                for e in root[side]:
                    n = e["p"].rsplit("/", 1)[-1] if isinstance(e["p"], str) else None
                    if n in files:
                        seen.setdefault(n, set()).add((e.get("withheld"), e.get("blob")))
        self.assertEqual(seen, {".netrc": {("deny-name", False)}, "deploy.key": {("deny-name", False)},
                                ".env.local": {("deny-name", False)}, ".env.example": {(None, True)},
                                "notes.txt": {(None, True)}})
        self.assert_nowhere(h, pw)

    # review of 3867ef7: a passed verdict covers the scan's code, not only its rule data: after
    # secrets.pm is narrowed in place and put back (same rules, same plugin folder), a value the
    # narrowed code passed is scanned again
    def test_scan_code_change_rescans(self):
        h = self.mk()
        h.launcher = plugin_copy(os.path.join(h.t, "plugin"))
        sp = os.path.join(h.t, "plugin", "helper", "lib", "secrets.pm")
        with open(sp, encoding="utf-8") as f:
            orig = f.read()
        old = "next if defined $r->{min_entropy} && _entropy($m) < $r->{min_entropy};"
        self.assertEqual(orig.count(old), 1)
        token = "Zq8fK2mX9pL4" + "vN7wR1tY6bU3eH5jW0sA" + "Qm4Rt8Lp2Xc6Vb9N"
        h.hook("SessionStart", source="startup")
        self.assertEqual(self.stop(h, "the value is " + token)["stdin"].get("withheld"), "secret")
        with open(sp, "w", encoding="utf-8") as f:
            f.write(orig.replace(old, old[:-1] + " + 100;"))
        stop = self.stop(h, "the value was " + token)
        self.assertEqual((stop["stdin"].get("withheld"), stop["stdin"].get("stored")), (None, True), "narrowed code")
        with open(sp, "w", encoding="utf-8") as f:
            f.write(orig)
        stop = self.stop(h, "the value was " + token)
        self.assertEqual(stop["stdin"].get("withheld"), "secret", "the code put back reused the narrowed verdict")

    # review of 3867ef7: the cap under calls at once: one recorder_capped row however many start
    # at the cap, and calls just under it store no blob past it (each blob is counted before it
    # is written); what they add past the cap is their raw captures
    def test_cap_under_concurrency(self):
        n = 12

        def burst(h, payloads):
            procs = [subprocess.Popen([launcher(), "hook", "Stop"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=subprocess.PIPE, cwd=h.cwd, env=h.env()) for _ in payloads]
            time.sleep(0.8)    # all started and blocked on stdin, then released together
            for p, b in zip(procs, payloads):
                p.stdin.write(b)
            for p in procs:
                p.stdin.close()
                p.stdin = None
            for p in procs:
                p.communicate(timeout=120)
            self.assertEqual([p.returncode for p in procs], [0] * n)

        def foreign(h, size):
            os.makedirs(os.path.join(h.recordings, "zz-other"))
            with open(os.path.join(h.recordings, ".store-recordings"), "w") as f:
                f.write("x\n")
            with open(os.path.join(h.recordings, "zz-other", "pad.bin"), "wb") as f:
                f.write(b"\1" * size)

        h = self.mk(switch_text="cap_mb=1\n")
        foreign(h, 2 << 20)
        burst(h, [json.dumps({"session_id": SID, "cwd": h.cwd, "hook_event_name": "Stop"}).encode()] * n)
        with open(os.path.join(h.recordings, "recorder.log"), encoding="utf-8") as f:
            self.assertEqual([json.loads(ln)["ev"] for ln in f], ["recorder_capped"])
        self.assertFalse(os.path.exists(h.session_dir()))
        h = self.mk(switch_text="cap_mb=1\n")
        foreign(h, (1 << 20) - 4096)
        burst(h, [json.dumps({"session_id": SID, "cwd": h.cwd, "hook_event_name": "Stop", "stop_hook_active": False,
                              "last_assistant_message": "w{:02d} ".format(i) + "lorem ipsum " * 21000}).encode()
                  for i in range(n)])
        raws = h.raws()
        self.assertTrue(raws, "no call recorded")
        self.assertEqual({raw["stdin"].get("withheld") for raw in raws}, {"budget"})
        used = sum(os.lstat(os.path.join(d, x)).st_size for d, _, files in os.walk(h.recordings) for x in files)
        captures = sum(os.lstat(os.path.join(h.session_dir(), "raw", x)).st_size
                       for x in os.listdir(os.path.join(h.session_dir(), "raw")))
        self.assertLess(used - (1 << 20), captures + 4096, "past the cap by more than the raw captures")

    # review of 3867ef7: a recorder folder swapped for a link while the call runs (here raw/,
    # once the call's helper note is there) is caught before the capture is renamed into it:
    # nothing lands in the folder the link points to. (The comparison narrows the race; it does
    # not close it. The helper of this plugin copy sleeps 0.6 s, so the swap is well before.)
    def test_folder_swap_not_written_through(self):
        import threading
        h = self.mk()
        h.launcher = plugin_copy(os.path.join(h.t, "plugin"))
        main = os.path.join(h.t, "plugin", "helper", "main.pl")
        with open(main, encoding="utf-8") as f:
            first, rest = f.read().split("\n", 1)
        with open(main, "w", encoding="utf-8") as f:
            f.write(first + "\nselect(undef, undef, undef, 0.6);\n" + rest)
        h.hook("SessionStart", source="startup")
        outside = os.path.join(h.t, "outside")
        os.makedirs(outside)
        raw = os.path.join(h.session_dir(), "raw")
        swapped = []

        def watch():
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                if any(x.startswith(".note-") for x in os.listdir(raw)):
                    os.rename(raw, raw + ".real")
                    os.symlink(outside, raw)
                    swapped.append(1)
                    return
                time.sleep(0.002)
        th = threading.Thread(target=watch)
        th.start()
        h.hook("Stop", stop_hook_active=False)
        th.join()
        self.assertTrue(swapped, "the note never appeared")
        self.assertEqual(os.listdir(outside), [])


class RunPlRecord(unittest.TestCase):
    """tests/helper/run.pl --record (review of 4ac60f1): a folder holding an earlier run, or one
    neither empty nor marked, is refused with exit 2 and left as it was."""

    def run_pl(self, d):
        return subprocess.run(["perl", os.path.join(REPO, "tests", "helper", "run.pl"), "--plugin",
                               os.path.join(BUILD, "tb", "plugin"), "--record", d, "--filter", "^AT-E-05$"],
                              capture_output=True, text=True, timeout=300)

    def test_refused_folders_exit_2(self):
        t = os.path.realpath(tempfile.mkdtemp(prefix="runpl-record-"))
        try:
            rec = os.path.join(t, "rec")
            r = self.run_pl(rec)
            self.assertEqual(r.returncode, 0, r.stdout[-2000:] + r.stderr[-2000:])
            before = tree(rec)
            self.assertTrue([p for p in before if p.startswith("raw" + os.sep) and p.endswith(".json")])
            r = self.run_pl(rec)
            self.assertEqual(r.returncode, 2, r.stderr[-2000:])
            self.assertIn("already holds an earlier run", r.stderr)
            self.assertEqual(tree(rec), before)
            foreign = os.path.join(t, "foreign")
            os.makedirs(foreign)
            with open(os.path.join(foreign, "b.txt"), "w") as f:
                f.write("not the runner's\n")
            r = self.run_pl(foreign)
            self.assertEqual(r.returncode, 2, r.stderr[-2000:])
            self.assertEqual(sorted(os.listdir(foreign)), ["b.txt"])
        finally:
            shutil.rmtree(t, ignore_errors=True)


class Overhead(unittest.TestCase):
    """Acceptance 3: time per hook call with recording off and on."""

    N = 50

    def timed(self, h, n, call="stop"):
        payload = json.dumps({"session_id": SID, "transcript_path": h.transcript, "cwd": h.cwd,
                              "hook_event_name": "Stop", "stop_hook_active": False}).encode()
        row = json.dumps({"v": 1, "ts": NOW, "ev": "turn_end", "sid": SID, "actor": "main", "writer": "mod",
                          "pid": None, "plugin_version": "0.1.0", "cc_version": None, "turn_seq": 1})
        out = []
        for _ in range(n):
            t0 = time.monotonic()
            if call == "stop":
                r = h.call(["hook", "Stop"], payload)
            else:
                r = h.call(["log", "--sid", SID, "--json", row])
            out.append((time.monotonic() - t0) * 1000)
            self.assertEqual(r.returncode, 0)
        return out

    @staticmethod
    def stats(ms):
        s = sorted(ms)
        return statistics.median(s), s[min(len(s) - 1, int(round(0.95 * (len(s) - 1))))]

    def test_overhead(self):
        lines = []
        # The worst case is a big file that changes on every call: the mod's `log` appends a row
        # to <sid>.jsonl, so each recorded call stores and scans a new copy of it.
        for label, grow, call in (("Stop hook, fresh session", 0, "stop"),
                                  ("Stop hook, session log of about 1 MiB", 1 << 20, "stop"),
                                  ("mod `log` call appending to a 1 MiB session log", 1 << 20, "log")):
            h = Home(switch=False)
            try:
                h.hook("SessionStart", source="startup")
                if grow:
                    row = json.dumps({"v": 1, "ts": NOW, "ev": "turn_end", "sid": SID, "actor": "main",
                                      "writer": "mod", "pid": None, "turn_seq": 1, "pad": "x" * 200}) + "\n"
                    with open(os.path.join(h.watch, SID + ".jsonl"), "a", encoding="utf-8") as f:
                        f.write(row * (grow // len(row)))
                self.timed(h, 3, call)
                off = self.timed(h, self.N, call)
                h.switch()
                self.timed(h, 1, call)
                on = self.timed(h, self.N, call)
                (m0, p0), (m1, p1) = self.stats(off), self.stats(on)
                lines.append("RECORDER-OVERHEAD {}: {} calls each; off median {:.0f} ms p95 {:.0f} ms; on median "
                             "{:.0f} ms p95 {:.0f} ms; overhead median {:+.0f} ms p95 {:+.0f} ms".format(
                                 label, self.N, m0, p0, m1, p1, m1 - m0, p1 - p0))
                self.assertLess(p1, 5000, lines[-1])
            finally:
                h.close()
        print("\n" + "\n".join(lines), file=sys.stderr)


if __name__ == "__main__":
    unittest.main()
