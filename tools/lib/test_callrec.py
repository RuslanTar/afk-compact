"""Unit tests for tools/lib/callrec.py. Run: python3 -m unittest discover -s tools/lib -p 'test_*.py'

Writing then reading round-trips byte for byte, invalid UTF-8 in stdin and
stdout included. Acceptance 2: a record naming an absolute user path is refused by the writer.
"""
import os, random, shutil, sys, tempfile, time, unittest

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import callrec  # noqa: E402


def sample(blobs, stdin=b"", stdout=b"", argv=("ident", "--sid", "$SID")):
    return {
        "format": callrec.FORMAT, "id": "case#1/1/1", "case": "case", "tag": "1/1/1", "source": "golden",
        "launcher": "$PLUGIN/scripts/x-store", "call": [callrec.bs_encode(a) for a in argv], "hook": False,
        "cwd": "$TMP", "env": {"HOME": "$HOME", "ODD": callrec.bs_encode(b"\xff\xfe-not-utf8")},
        "seams": {}, "clock": {"elapsed_ms": 5, "now": None, "tz": "UTC"},
        "stdin": {"sha": blobs.put(stdin), "size": len(stdin)},
        "stdout": {"sha": blobs.put(stdout), "size": len(stdout)},
        "stderr": {"sha": blobs.put(b""), "size": 0},
        "exit": 0, "signal": None, "helper": {"selected": "perl", "reason": "", "target": ""},
        "vars": {"TMP": None, "HOME": "$TMP/home", "SID": {"value": "s-1"}}, "lens": {"TMP": 10},
        "roots": ["$TMP"], "pre": [{"path": "$HOME", "kind": "dir", "mode": "0700", "mtime_rel": 0}],
        "post": {"changed": [], "removed": []}, "flags": {"concurrent": False, "partial": False},
    }


class RoundTrip(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp()
        self.blobs = callrec.BlobStore(os.path.join(self.d, "blobs"))

    def tearDown(self):
        shutil.rmtree(self.d)

    def test_bytes_round_trip(self):
        stdin = b"{\"session_id\":\"s\"}\n\xff\xfe\x80 invalid utf-8 \xc3\x28\x00 nul"
        stdout = b"\xe2\x82\xac ok \xed\xa0\x80 (a lone surrogate, invalid UTF-8)\r\n\xff"
        rec = sample(self.blobs, stdin, stdout, argv=("log", b"--x=\xff\xfe".decode("latin-1").encode("latin-1"), "été"))
        p = callrec.write_record(os.path.join(self.d, "records", "a", "1.json"), rec, self.blobs)
        back = callrec.read_record(p)
        self.assertEqual(back, rec)
        self.assertEqual(self.blobs.get(back["stdin"]["sha"]), stdin)
        self.assertEqual(self.blobs.get(back["stdout"]["sha"]), stdout)
        self.assertEqual(callrec.bs_decode(back["env"]["ODD"]), b"\xff\xfe-not-utf8")
        self.assertEqual(callrec.bs_decode(back["call"][1]), b"--x=\xff\xfe")
        # the same record is the same bytes
        with open(p, "rb") as f:
            first = f.read()
        callrec.write_record(p, back, self.blobs)
        with open(p, "rb") as f:
            self.assertEqual(f.read(), first)

    def test_bs_forms(self):
        for b in (b"", b"plain", b"\x00\x01", "  \U0001F600".encode(), b"\xff", b"\xc0\xaf"):
            v = callrec.bs_encode(b)
            self.assertEqual(callrec.bs_decode(v), b)
        self.assertEqual(callrec.bs_encode(b"\xff"), {"hex": "ff"})
        self.assertIsInstance(callrec.bs_encode("é".encode()), str)

    def test_user_paths_refused(self):
        # a folder named `d -> <absolute path>` (AT-RN-01..05's self-test calls, which
        # run.pl lists not recorded: runner-self-test) stays refused, and so does
        # an absolute path after any byte that ends a path part (`:`, `=`, a blank, `/`)
        for bad in ("/Users/alice/x", "/home/bob/.claude", "/var/folders/ab/T/x", "/private/tmp/claude-1000/x",
                    "/private/var/folders/x/T", "$TMP/hs/d -> /private/var/folders/4f", "X=/home/bob/x",
                    "file:///Users/alice/x", "C:/Users/alice/x"):
            for where in ("argv", "env", "stdout", "pre"):
                rec = sample(self.blobs)
                if where == "argv":
                    rec["call"].append(bad)
                elif where == "env":
                    rec["env"]["X"] = "a:" + bad
                elif where == "stdout":
                    out = ("path " + bad + "\n").encode()
                    rec["stdout"] = {"sha": self.blobs.put(out), "size": len(out)}
                else:
                    rec["pre"].append({"path": "$TMP/x", "kind": "link", "mode": "0755", "mtime_rel": 0, "target": bad})
                with self.assertRaises(callrec.RecordError, msg="{} in {}".format(bad, where)):
                    callrec.write_record(os.path.join(self.d, "r.json"), rec, self.blobs)
        self.assertFalse(os.path.exists(os.path.join(self.d, "r.json")))

    def test_home_folder_inside_a_path_passes(self):
        # a folder named home (or Users) inside another path is no absolute user path:
        # the fake homes of CACHE-05/08/09 (a plugin copy at $TMP/home/.claude/plugins/cache/...),
        # HOOK-LAZY-01 ($TMP/lazy/home) and AT-RN-10's work folder
        for ok in ("$TMP/home/.claude/plugins/cache/m/p/9.0.0", "$TMP/lazy/home/.local/state", "lazy/home/.local",
                   "$TMP/rn10/home/.claude/sub", "$TMP/w/Users/alice", "$TMP/x/private/tmp/y"):
            for where in ("argv", "env", "stdout"):
                rec = sample(self.blobs)
                if where == "argv":
                    rec["call"].append(ok)
                elif where == "env":
                    rec["env"]["X"] = "a:" + ok
                else:
                    out = ("path " + ok + "\n").encode()
                    rec["stdout"] = {"sha": self.blobs.put(out), "size": len(out)}
                callrec.write_record(os.path.join(self.d, "r.json"), rec, self.blobs)

    def test_patterns_and_known_blobs_pass(self):
        rec = sample(self.blobs)
        # a regex alternation names no folder; a blob the repo itself holds is no leak
        rec["env"]["RX"] = "(/private/tmp/claude-|/tmp/claude-)"
        asset = b"\"(/private/tmp/claude-[0-9]+/x/|...)\"\n"
        rec["stdout"] = {"sha": self.blobs.put(asset), "size": len(asset)}
        callrec.write_record(os.path.join(self.d, "r.json"), rec, self.blobs)
        leak = b"see /Users/alice/notes\n"
        rec["stdout"] = {"sha": self.blobs.put(leak), "size": len(leak)}
        with self.assertRaises(callrec.RecordError):
            callrec.write_record(os.path.join(self.d, "r.json"), rec, self.blobs)
        callrec.write_record(os.path.join(self.d, "r.json"), rec, self.blobs, known={callrec.sha256(leak)})

    def test_blob_integrity(self):
        sha = self.blobs.put(b"abc")
        with open(self.blobs.path(sha), "wb") as f:
            f.write(b"abd")
        with self.assertRaises(callrec.RecordError):
            self.blobs.get(sha)


class PlaceholderCodec(unittest.TestCase):
    VALUES = {"TMP": b"/r/t/c1", "HOME": b"/r/t/c1/home", "ROOT": b"/r/t/c1/home/.claude/handoffs",
              "WATCH": b"/r/t/c1/home/.claude/handoffs/.watch", "SID": b"11111111-2222"}

    def codec(self):
        return callrec.Placeholders(self.VALUES, {"TMP": [b"/s/t/c1"]}, callrec.TOKEN_NAMES)

    def test_longest_first_and_boundaries(self):
        ph = self.codec()
        self.assertEqual(ph.encode(b"/r/t/c1/home/.claude/handoffs/.watch/x"), b"$WATCH/x")
        self.assertEqual(ph.encode(b"/r/t/c10/x"), b"/r/t/c10/x")
        self.assertEqual(ph.encode(b"/r/t/c1.bak"), b"/r/t/c1.bak")
        self.assertEqual(ph.encode(b"sid=11111111-2222."), b"sid=$SID.")
        self.assertEqual(ph.encode(b"x11111111-2222"), b"x11111111-2222")
        self.assertEqual(ph.encode(b"/s/t/c1/y"), b"$TMP/y")
        self.assertEqual(ph.decode(b"$TMP/y"), b"/r/t/c1/y")

    def test_literal_dollars_survive(self):
        ph = self.codec()
        for t in (b"$HOME", b"$$HOME", b"$$$TMP", b"$TMPDIR", b"cost $5", b"$/r/t/c1", b"$$/r/t/c1/home",
                  b"echo \"$HOME/.claude\" > /r/t/c1/x", b"${HOME}", b"$"):
            self.assertEqual(ph.decode(ph.encode(t)), t, t)

    def test_random_round_trip(self):
        ph = self.codec()
        rnd = random.Random(7)
        atoms = [b"$", b"$$", b"HOME", b"TMP", b"SID", b"/r/t/c1", b"/r/t/c1/home", b"11111111-2222", b"x", b"/",
                 b".", b"-", b"\xff", b"\n", b"WATCH", b"$W", b"ROOT"]
        for _ in range(3000):
            t = b"".join(rnd.choice(atoms) for _ in range(rnd.randint(0, 12)))
            self.assertEqual(ph.decode(ph.encode(t)), t, t)

    def test_resolve_vars(self):
        v = callrec.resolve_vars({"TMP": None, "HOME": "$TMP/home", "ROOT": "$HOME/.claude/handoffs",
                                  "WATCH": "$ROOT/.watch", "SID": {"value": "s1"}, "PLUGIN": "external"},
                                 {"TMP": b"/n/t", "PLUGIN": b"/p"})
        self.assertEqual(v["WATCH"], b"/n/t/home/.claude/handoffs/.watch")
        self.assertEqual(v["SID"], b"s1")
        self.assertEqual(v["PLUGIN"], b"/p")


class RestoreConfined(unittest.TestCase):
    """A record's pre-state never writes outside the replay folder."""

    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp())
        self.root = os.path.join(self.d, "replay")
        self.outside = os.path.join(self.d, "outside")
        os.makedirs(self.root)
        os.makedirs(self.outside)
        self.blobs = callrec.BlobStore(os.path.join(self.d, "blobs"))

    def tearDown(self):
        shutil.rmtree(self.d)

    def rec(self, *entries):
        r = sample(self.blobs)
        r["pre"] = list(entries)
        return r

    def file(self, path, data=b"x"):
        return {"path": path, "kind": "file", "mode": "0600", "mtime_rel": 0, "sha": self.blobs.put(data), "size": len(data)}

    def restore(self, rec):
        return callrec.restore(rec, self.blobs, {"TMP": self.root.encode(), "HOME": (self.root + "/home").encode()}, self.root)

    def test_dot_dot_refused(self):
        with self.assertRaises(callrec.RecordError):
            self.restore(self.rec(self.file("$TMP/../outside/x")))
        self.assertEqual(os.listdir(self.outside), [])

    def test_sibling_prefix_is_not_inside(self):
        # `<root>-evil/x` shares the root's string prefix but is not under it: skipped, not written
        self.restore(self.rec(self.file(self.root + "-evil/x")))
        self.assertFalse(os.path.exists(self.root + "-evil"))

    def test_link_leaving_the_root_refused(self):
        link = {"path": "$TMP/a", "kind": "link", "mode": "0755", "mtime_rel": 0, "target": self.outside}
        with self.assertRaises(callrec.RecordError):
            self.restore(self.rec(link, self.file("$TMP/a/.zshrc")))
        self.assertEqual(os.listdir(self.outside), [])

    def test_no_write_through_a_planted_link(self):
        os.symlink(self.outside, os.path.join(self.root, "b"))
        with self.assertRaises(callrec.RecordError):
            self.restore(self.rec(self.file("$TMP/b/.zshrc")))
        self.assertEqual(os.listdir(self.outside), [])

    def test_link_inside_and_file_restore(self):
        link = {"path": "$TMP/home/l", "kind": "link", "mode": "0755", "mtime_rel": 0, "target": "$TMP/home/f"}
        self.restore(self.rec({"path": "$HOME", "kind": "dir", "mode": "0700", "mtime_rel": 0},
                              self.file("$TMP/home/f", b"data"), link))
        with open(os.path.join(self.root, "home", "l"), "rb") as f:
            self.assertEqual(f.read(), b"data")

    # a link target is resolved from its folder's real path
    def link(self, path, target):
        return {"path": path, "kind": "link", "mode": "0755", "mtime_rel": 0, "target": target}

    def dir(self, path):
        return {"path": path, "kind": "dir", "mode": "0700", "mtime_rel": 0}

    def test_link_through_a_link_folder_refused(self):
        # a/b/c -> ../.. is the root itself, so c/t -> ../../outside climbs out of it
        rel_out = os.path.relpath(self.outside, os.path.dirname(self.root))
        with self.assertRaises(callrec.RecordError):
            self.restore(self.rec(self.dir("$TMP/a"), self.dir("$TMP/a/b"), self.link("$TMP/a/b/c", "../.."),
                                  self.link("$TMP/a/b/c/t", "../" + rel_out)))
        self.assertFalse(os.path.lexists(os.path.join(self.root, "t")))
        self.assertEqual(os.listdir(self.outside), [])

    def test_no_folder_made_under_an_escaping_link(self):
        os.symlink(self.outside, os.path.join(self.root, "t"))
        with self.assertRaises(callrec.RecordError):
            self.restore(self.rec(self.dir("$TMP/t/newdir")))
        self.assertEqual(os.listdir(self.outside), [])

    def test_a_later_link_cannot_turn_an_earlier_one_out(self):
        # x -> L/../y is inside while L does not exist; L -> . makes it <parent of root>/y
        with self.assertRaises(callrec.RecordError):
            self.restore(self.rec(self.link("$TMP/x", "L/../y"), self.link("$TMP/L", ".")))

    @unittest.skipUnless(os.path.isfile("/bin/sh"), "no /bin/sh")
    def test_a_system_program_link_restores(self):
        # (d7) AT-RM-15/16's PATH of links to system programs ($TMP/nogit/sh -> /bin/sh)
        self.restore(self.rec(self.dir("$TMP/nogit"), self.link("$TMP/nogit/sh", "/bin/sh")))
        self.assertEqual(os.readlink(os.path.join(self.root, "nogit", "sh")), "/bin/sh")

    @unittest.skipUnless(os.path.isdir("/bin") and os.path.isfile("/bin/sh"), "no /bin")
    def test_an_outside_link_still_refused(self):
        # a folder, a missing target, a target named through a placeholder, or a link with an
        # entry below it is still refused
        for entries in ([self.link("$TMP/b", "/bin")], [self.link("$TMP/m", "/no/such/program")],
                        [self.link("$TMP/h", "$HOME/../../outside")],
                        [self.link("$TMP/s", "/bin/sh"), self.file("$TMP/s/x")]):
            with self.assertRaises(callrec.RecordError):
                self.restore(self.rec(*entries))
        self.assertEqual(os.listdir(self.outside), [])

    def test_hard_links_restore_as_hard_links(self):
        # (d7) AT-SW-02 and AT-VD-03 give settings.json a second name
        a = dict(self.file("$TMP/home/.claude/settings.json", b"{}"), dev=7, ino=99)
        b = dict(self.file("$TMP/second-name.json", b"{}"), dev=7, ino=99)
        c = dict(self.file("$TMP/other.json", b"{}"), dev=7, ino=100)
        self.restore(self.rec(a, b, c))
        st = [os.stat(os.path.join(self.root, *p)) for p in (("home", ".claude", "settings.json"), ("second-name.json",),
                                                             ("other.json",))]
        self.assertEqual(st[0].st_ino, st[1].st_ino)
        self.assertNotEqual(st[0].st_ino, st[2].st_ino)
        self.assertEqual(st[0].st_nlink, 2)

    def test_links_inside_still_restore(self):
        self.restore(self.rec(self.dir("$TMP/a"), self.link("$TMP/a/up", ".."), self.link("$TMP/a/up/z", "a")))
        self.assertEqual(os.readlink(os.path.join(self.root, "z")), "a")

    # review of e4a68d1: `other` entries
    @unittest.skipUnless(hasattr(os, "mkfifo"), "no FIFOs on this OS")
    def test_fifo_restored(self):
        import stat
        for sub in (None, "fifo"):    # None: a record made before the recorder named the kind
            e = {"path": "$TMP/fifo-{}".format(sub), "kind": "other", "mode": "0640", "mtime_rel": -100}
            if sub:
                e["other"] = sub
            self.restore(self.rec(e))
            st = os.lstat(os.path.join(self.root, "fifo-{}".format(sub)))
            self.assertTrue(stat.S_ISFIFO(st.st_mode), sub)
            self.assertEqual(stat.S_IMODE(st.st_mode), 0o640, sub)
            self.assertLess(st.st_mtime, time.time() - 50, sub)

    def test_socket_or_device_refused(self):
        for sub in ("socket", "char", "block", "unknown"):
            with self.assertRaises(callrec.RecordError):
                self.restore(self.rec({"path": "$TMP/o-" + sub, "kind": "other", "other": sub, "mode": "0600",
                                       "mtime_rel": 0}))
            self.assertFalse(os.path.lexists(os.path.join(self.root, "o-" + sub)))


class ConvertIdentity(unittest.TestCase):
    """A golden record keeps each entry's device and inode, the raw sha256 of each
    file, the call's start, the runner, and whether $TMP lay under the repo (tmp_base repo)."""

    def setUp(self):
        import json
        self.d = tempfile.mkdtemp()
        raw = os.path.join(self.d, "raw")
        os.makedirs(os.path.join(raw, "raw"))
        os.makedirs(os.path.join(raw, "map"))
        self.rb = callrec.BlobStore(os.path.join(raw, "blobs"))
        self.repo = "/x/repo"
        tmp = self.repo + "/tmp/store-h-6837-abc/c1"
        data = ("cwd " + tmp + "/w\n").encode()
        h = self.rb.put(data)
        with open(os.path.join(raw, "map", "1.json"), "w") as f:
            json.dump({"TMP": tmp, "REPO": self.repo, "RUNNER_PID": 6837, "RUNNER_LSTART": "Sat Oct 24 01:10:00 2026",
                       "case": "c"}, f)
        cap = {"format": callrec.RAW_FORMAT, "tag": "1/1/1", "t0": "1792793725.291", "t1": "1792793725.400",
               "launcher": tmp + "/l", "call": ["x"], "cwd": tmp, "env": {}, "exit": 0,
               "stdin": None, "stdout": {"sha": self.rb.put(b""), "size": 0}, "stderr": {"sha": self.rb.put(b""), "size": 0},
               "roots": [{"path": tmp, "pre": [{"p": "f", "k": "f", "m": 384, "mt": 1792793717, "dv": 7, "i": 4242, "s": len(data), "h": h}],
                          "post": [{"p": "f", "k": "f", "m": 384, "mt": 1792793717, "dv": 7, "i": 4243, "s": len(data), "h": h}]}]}
        with open(os.path.join(raw, "raw", "1-1.json"), "w") as f:
            json.dump(cap, f)
        self.raw = raw
        self.data = data

    def tearDown(self):
        shutil.rmtree(self.d)

    def test_fields(self):
        conv = callrec.Converter(self.raw, os.path.join(self.d, "out"))
        rec = conv.convert(os.path.join(self.raw, "raw", "1-1.json"))
        self.assertEqual(rec["clock"]["t0"], 1792793725)
        self.assertEqual(rec["runner"], {"pid": 6837, "lstart": "Sat Oct 24 01:10:00 2026",
                                         "start": callrec.lstart_epoch("Sat Oct 24 01:10:00 2026")})
        self.assertTrue(rec["flags"]["tmp_in_repo"])
        e = rec["pre"][0]
        self.assertEqual((e["dev"], e["ino"], e["mtime_rel"]), (7, 4242, -8))
        self.assertEqual(e["raw256"], callrec.sha256(self.data))
        self.assertEqual(conv.blobs.get(e["sha"]), b"cwd $TMP/w\n")
        # the same bytes under a new inode: a change
        self.assertEqual([x["ino"] for x in rec["post"]["changed"]], [4243])
        self.assertEqual(callrec.schema_errors(rec), [])

    def rewrite(self, edit):
        import json
        p = os.path.join(self.raw, "raw", "1-1.json")
        with open(p) as f:
            cap = json.load(f)
        edit(cap)
        with open(p, "w") as f:
            json.dump(cap, f)
        return callrec.Converter(self.raw, os.path.join(self.d, "out")).convert(p)

    def test_mtime_fractions_and_mtime_only_changes(self):
        # review of c8bd426: the recorder keeps each mtime's fraction (recorder.hires); a file whose
        # mtime alone moved (written in place with the same bytes) is a change
        def edit(cap):
            cap["recorder"] = {"digest": True, "perl": "5.34.1", "session": False, "hires": True}
            r = cap["roots"][0]
            r["pre"][0]["mt"] = 1792793725.250131
            r["post"][0].update(mt=1792793725.390002, i=4242)
            r["pre"].append({"p": "d", "k": "d", "m": 448, "mt": 1792793717.5, "dv": 7, "i": 9})
            r["post"].append({"p": "d", "k": "d", "m": 448, "mt": 1792793725.3, "dv": 7, "i": 9})
        rec = self.rewrite(edit)
        self.assertTrue(rec["flags"]["mtime_exact"])
        self.assertEqual(rec["pre"][0]["mtime_rel"], 0.250131)
        self.assertEqual([(x["ino"], x["mtime_rel"]) for x in rec["post"]["changed"]], [(4242, 0.390002)])
        self.assertEqual(callrec.schema_errors(rec), [])
        # a folder's mtime alone is no change (any new name in it moves it); whole seconds stay integers
        def whole(cap):
            cap["recorder"]["hires"] = False
            r = cap["roots"][0]
            r["pre"][0]["mt"] = 1792793717
            r["post"][0].update(mt=1792793717, i=4242)
        rec = self.rewrite(whole)
        self.assertEqual(rec["post"]["changed"], [])
        self.assertNotIn("mtime_exact", rec["flags"])
        self.assertIsInstance(rec["pre"][0]["mtime_rel"], int)

    def test_runner_start_from_the_recordings_runner_json(self):
        # review of 9150b0b: the lstart text is local time on the recording machine; read in
        # another zone it gives another start. golden-record's runner.json (taken under TZ=UTC
        # while run.pl ran) is used whatever zone converts
        old_tz = os.environ.get("TZ")
        try:
            for tz in ("UTC", "America/New_York", "Etc/GMT-3"):
                os.environ["TZ"] = tz
                time.tzset()
                conv = callrec.Converter(self.raw, os.path.join(self.d, "out"),
                                         runner={"pid": 6837, "lstart": "Sat Oct 24 01:10:00 2026", "start": 1792793400})
                rec = conv.convert(os.path.join(self.raw, "raw", "1-1.json"))
                self.assertEqual(rec["runner"]["start"], 1792793400, tz)
                self.assertEqual(conv.lstart_zone_guessed, 0)
                # another runner's file (or none): the local reading, counted
                conv = callrec.Converter(self.raw, os.path.join(self.d, "out"), runner={"pid": 1, "lstart": "x", "start": 5})
                rec = conv.convert(os.path.join(self.raw, "raw", "1-1.json"))
                self.assertEqual(rec["runner"]["start"], callrec.lstart_epoch("Sat Oct 24 01:10:00 2026"))
                self.assertEqual(conv.lstart_zone_guessed, 1)
        finally:
            if old_tz is None:
                os.environ.pop("TZ", None)
            else:
                os.environ["TZ"] = old_tz
            time.tzset()

    def test_runner_start_read_in_the_maps_zone(self):
        # run.pl makes $RUNNER_LSTART in the case's zone (UTC for a case with none) and
        # names it in its map (LSTART_TZ); golden-record's runner.json takes the text under its
        # own TZ (Etc/GMT-3), so for a case in another zone the two texts differ. The text read in
        # the map's zone is the same instant in any converting zone, with runner.json or without
        import json
        start = 1792804200    # Sat Oct 24 01:10:00 2026 UTC
        texts = {"UTC": "Sat Oct 24 01:10:00 2026", "Etc/GMT-3": "Sat Oct 24 04:10:00 2026",
                 "America/New_York": "Fri Oct 23 21:10:00 2026", "Asia/Kolkata": "Sat Oct 24 06:40:00 2026"}
        mp = os.path.join(self.raw, "map", "1.json")
        with open(mp) as f:
            m0 = json.load(f)
        old_tz = os.environ.get("TZ")
        try:
            for host in ("Asia/Tokyo", "America/Los_Angeles", "Etc/GMT-2"):
                os.environ["TZ"] = host
                time.tzset()
                for zone, text in sorted(texts.items()):
                    with open(mp, "w") as f:
                        json.dump(dict(m0, RUNNER_LSTART=text, LSTART_TZ=zone), f)
                    for ri in (None, {"pid": 6837, "lstart": texts["Etc/GMT-3"], "start": start},
                               {"pid": 6837, "lstart": "x", "start": start + 7200}):
                        conv = callrec.Converter(self.raw, os.path.join(self.d, "out"), runner=ri)
                        rec = conv.convert(os.path.join(self.raw, "raw", "1-1.json"))
                        self.assertEqual(rec["runner"]["start"], start, (host, zone, ri))
                        self.assertEqual(rec["runner"]["lstart"], text)
                        self.assertEqual(conv.lstart_zone_guessed, 0, (host, zone, ri))
                # a map from before LSTART_TZ: the host's zone, counted (as before)
                with open(mp, "w") as f:
                    json.dump(dict(m0, RUNNER_LSTART=texts["UTC"]), f)
                conv = callrec.Converter(self.raw, os.path.join(self.d, "out"))
                rec = conv.convert(os.path.join(self.raw, "raw", "1-1.json"))
                self.assertEqual(rec["runner"]["start"], callrec.lstart_epoch(texts["UTC"]))
                self.assertNotEqual(rec["runner"]["start"], start, host)
                self.assertEqual(conv.lstart_zone_guessed, 1)
        finally:
            with open(mp, "w") as f:
                json.dump(m0, f)
            if old_tz is None:
                os.environ.pop("TZ", None)
            else:
                os.environ["TZ"] = old_tz
            time.tzset()

    def test_lstart_in_a_zone(self):
        self.assertEqual(callrec.lstart_epoch("Sat Oct 24 01:10:00 2026", tz="UTC"), 1792804200)
        self.assertEqual(callrec.lstart_epoch("Sat Oct 24 04:10:00 2026", tz="Etc/GMT-3"), 1792804200)
        self.assertEqual(callrec.lstart_epoch("Fri Oct 23 21:10:00 2026", tz="America/New_York"), 1792804200)
        self.assertIsNone(callrec.lstart_epoch("Sat Oct 24 01:10:00 2026", tz="No/Such_Zone"))
        self.assertIsNone(callrec.lstart_epoch("not a time", tz="UTC"))

    def test_lstart_in_utc(self):
        self.assertEqual(callrec.lstart_epoch("Sat Oct 24 01:10:00 2026", utc=True), 1792804200)
        self.assertEqual(callrec.lstart_epoch("Sun Oct 25 03:30:00 2026", utc=True), 1792899000)

    @unittest.skipIf(os.name == "nt" or not shutil.which("ps"), "needs ps")
    def test_start_utc_is_the_same_instant_in_any_zone(self):
        st = callrec.start_utc(os.getpid())
        self.assertIsInstance(st, int)
        # this process started before now, and under another TZ the answer is the same instant
        self.assertTrue(time.time() - 7 * 86400 < st <= time.time() + 1)
        old_tz = os.environ.get("TZ")
        try:
            os.environ["TZ"] = "America/New_York"
            self.assertEqual(callrec.start_utc(os.getpid()), st)
        finally:
            if old_tz is None:
                os.environ.pop("TZ", None)
            else:
                os.environ["TZ"] = old_tz

    def test_mtime_base(self):
        self.assertEqual(callrec.restore_mtime_base({"clock": {"now": "2026-10-21T14:05:12+03:00", "t0": 5}}), 5)
        self.assertIsNone(callrec.restore_mtime_base({"clock": {"now": None, "t0": 5}}))
        self.assertIsNone(callrec.restore_mtime_base({"clock": {"now": "x"}}))

    def test_tmpenc_continues_with_a_dash(self):
        ph = callrec.Placeholders({"TMPENC": b"-x-tmp-c1"})
        self.assertEqual(ph.encode(b"/cc/-x-tmp-c1-work/a"), b"/cc/$TMPENC-work/a")
        self.assertEqual(ph.encode(b"/cc/-x-tmp-c12/a"), b"/cc/-x-tmp-c12/a")
        self.assertEqual(ph.decode(b"/cc/$TMPENC-work/a"), b"/cc/-x-tmp-c1-work/a")


class ScopeTags(unittest.TestCase):
    """(d7) A load record's scope tag (lib/plugver.pm scope) that hashes the call's own
    paths becomes $SCOPE<n> with a {"sha8": ...} var, which a replay computes from its own
    paths; a tag no formula gives stays as it is."""

    def setUp(self):
        import json
        self.d = os.path.realpath(tempfile.mkdtemp())
        raw = os.path.join(self.d, "raw")
        os.makedirs(os.path.join(raw, "raw"))
        os.makedirs(os.path.join(raw, "map"))
        self.rb = callrec.BlobStore(os.path.join(raw, "blobs"))
        tmp = self.d + "/t/c1"
        self.tmp = tmp
        self.plugin = tmp + "/home/.claude/plugins/cache/m/afk-compact/0.1.0"
        with open(os.path.join(raw, "map", "1.json"), "w") as f:
            json.dump({"TMP": tmp, "HOME": tmp + "/home", "PLUGIN": self.plugin, "case": "c"}, f)
        self.user = callrec.sha256(("user\n" + os.path.dirname(self.plugin)).encode())[:8]
        self.dir = callrec.sha256(("dir\n" + self.plugin).encode())[:8]
        ip = json.dumps({"plugins": {"afk-compact@m": [{"scope": "project", "projectPath": tmp + "/work"}]}}).encode()
        self.proj = callrec.sha256(("project\n" + os.path.dirname(self.plugin) + "\n" + tmp + "/work").encode())[:8]
        names = ["1792580712_424242-1792562400_0.1.0_{}.json".format(t) for t in (self.user, self.proj, "deadbeef")]
        self.names = names
        body = ("seen " + self.user + " and " + self.user + "x\n").encode()
        pre = [{"p": "home/.claude/plugins/installed_plugins.json", "k": "f", "m": 384, "mt": 1792793717, "s": len(ip),
                "h": self.rb.put(ip)},
               {"p": "home/.claude/plugins/cache/m/afk-compact/0.1.0", "k": "d", "m": 448, "mt": 1792793717}]
        pre += [{"p": "r/.sessions/loads/" + n, "k": "f", "m": 384, "mt": 1792793717, "s": len(body), "h": self.rb.put(body)}
                for n in names]
        cap = {"format": callrec.RAW_FORMAT, "tag": "1/1/1", "t0": "1792793725.291", "t1": "1792793725.400",
               "launcher": self.plugin + "/scripts/x-store", "call": ["x"], "cwd": tmp, "env": {}, "exit": 0,
               "stdin": None, "stdout": {"sha": self.rb.put(self.dir.encode() + b"\n"), "size": 9},
               "stderr": {"sha": self.rb.put(b""), "size": 0},
               "roots": [{"path": tmp, "pre": pre, "post": pre}]}
        with open(os.path.join(raw, "raw", "1-1.json"), "w") as f:
            json.dump(cap, f)
        self.raw = raw

    def tearDown(self):
        shutil.rmtree(self.d)

    def test_tags_become_scope_placeholders(self):
        conv = callrec.Converter(self.raw, os.path.join(self.d, "out"))
        rec = conv.convert(os.path.join(self.raw, "raw", "1-1.json"))
        v = rec["vars"]
        self.assertEqual(v["SCOPE1"], {"sha8": ["project", "$HOME/.claude/plugins/cache/m/afk-compact", "$TMP/work"],
                                       "real": [1]})
        self.assertEqual(v["SCOPE2"], {"sha8": ["user", "$HOME/.claude/plugins/cache/m/afk-compact"], "real": [1]})
        paths = sorted(x["path"] for x in rec["pre"] if "/loads/" in x["path"])
        self.assertEqual(paths, ["$TMP/r/.sessions/loads/1792580712_424242-1792562400_0.1.0_$SCOPE1.json",
                                 "$TMP/r/.sessions/loads/1792580712_424242-1792562400_0.1.0_$SCOPE2.json",
                                 "$TMP/r/.sessions/loads/1792580712_424242-1792562400_0.1.0_deadbeef.json"])
        # a whole hex word in a blob too; a longer word that holds the tag is left alone
        e = [x for x in rec["pre"] if x["path"].endswith("$SCOPE2.json")][0]
        self.assertEqual(conv.blobs.get(e["sha"]), b"seen $SCOPE2 and " + self.user.encode() + b"x\n")
        # the dir tag names no load record of this call: it stays a hex word in stdout
        self.assertEqual(conv.blobs.get(rec["stdout"]["sha"]), self.dir.encode() + b"\n")
        self.assertEqual(callrec.schema_errors(rec), [])
        self.assertEqual(rec["lens"]["SCOPE1"], 8)

    def test_a_replay_computes_its_own_tags(self):
        conv = callrec.Converter(self.raw, os.path.join(self.d, "out"))
        rec = conv.convert(os.path.join(self.raw, "raw", "1-1.json"))
        other = os.path.join(self.d, "replay", "c1")
        vals = callrec.resolve_vars(rec["vars"], {"TMP": other.encode()})
        parent = os.path.join(other, "home", ".claude", "plugins", "cache", "m", "afk-compact")
        self.assertEqual(vals["SCOPE2"], callrec.sha256(("user\n" + parent).encode())[:8].encode())
        self.assertEqual(vals["SCOPE1"], callrec.sha256(("project\n" + parent + "\n" + other + "/work").encode())[:8].encode())
        # the recorded values back, under the recording's own paths
        back = callrec.resolve_vars(rec["vars"], {"TMP": self.tmp.encode()})
        self.assertEqual((back["SCOPE1"], back["SCOPE2"]), (self.proj.encode(), self.user.encode()))

    def test_a_cache_mark_over_a_pre_state_transcript_is_derived(self):
        import json
        tr = ('{"x":"' + "y" * 300 + '","cwd":"' + self.tmp + '/w"}\n').encode()
        good = callrec.sha256(tr[320 - 256:320])
        caps = {"good": good, "stale": "a" * 64}
        for name, mark in caps.items():
            scan = json.dumps({"v": 1, "path": self.tmp + "/t.jsonl", "offset": 320, "mark": mark}).encode()
            pre = [{"p": "t.jsonl", "k": "f", "m": 384, "mt": 1792793717, "s": len(tr), "h": self.rb.put(tr)},
                   {"p": "w/gsd-scan.json", "k": "f", "m": 384, "mt": 1792793717, "s": len(scan), "h": self.rb.put(scan)}]
            cap = {"format": callrec.RAW_FORMAT, "tag": "1/2/1", "t0": "1792793725.291", "t1": "1792793725.400",
                   "launcher": self.plugin + "/scripts/x-store", "call": ["x"], "cwd": self.tmp, "env": {}, "exit": 0,
                   "stdin": None, "stdout": {"sha": self.rb.put(b""), "size": 0}, "stderr": {"sha": self.rb.put(b""), "size": 0},
                   "roots": [{"path": self.tmp, "pre": pre, "post": pre}]}
            with open(os.path.join(self.raw, "raw", name + ".json"), "w") as f:
                json.dump(cap, f)
        conv = callrec.Converter(self.raw, os.path.join(self.d, "out"))
        rec = conv.convert(os.path.join(self.raw, "raw", "good.json"))
        self.assertEqual(rec["vars"]["MARK1"], {"window_sha256": {"file": "$TMP/t.jsonl", "offset": 320, "max": 256}})
        e = [x for x in rec["pre"] if x["path"].endswith("gsd-scan.json")][0]
        self.assertIn(b'"mark": "$MARK1"', conv.blobs.get(e["sha"]))
        self.assertEqual(callrec.schema_errors(rec), [])
        # a stale mark (no window gives it) stays as it is
        rec = conv.convert(os.path.join(self.raw, "raw", "stale.json"))
        self.assertNotIn("MARK1", rec["vars"])
        # a replay elsewhere: the mark over its own transcript
        other = os.path.join(self.d, "replay", "c1")
        rec = conv.convert(os.path.join(self.raw, "raw", "good.json"))
        vals = callrec.resolve_vars(rec["vars"], {"TMP": other.encode()})
        got = callrec.window_vars(rec, conv.blobs, vals)
        mine = tr.replace(self.tmp.encode(), other.encode())
        self.assertEqual(got, {"MARK1": callrec.sha256(mine[320 - 256:320]).encode()})

    def test_a_tag_after_an_underscore_is_a_word(self):
        ph = callrec.Placeholders({"SCOPE1": b"0a1b2c3d"})
        self.assertEqual(ph.encode(b"x_0.1.0_0a1b2c3d.json 0a1b2c3d9 g0a1b2c3d"), b"x_0.1.0_$SCOPE1.json 0a1b2c3d9 g0a1b2c3d")
        self.assertEqual(ph.decode(b"x_$SCOPE1.json"), b"x_0a1b2c3d.json")


class RestoreIdentity(unittest.TestCase):
    """What a pre-state stores about its own files and the runner follows them."""

    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp())
        self.blobs = callrec.BlobStore(os.path.join(self.d, "blobs"))
        self.root = os.path.join(self.d, "r")

    def tearDown(self):
        shutil.rmtree(self.d)

    def entry(self, path, data, raw=None):
        e = {"path": path, "kind": "file", "mode": "0600", "mtime_rel": 0, "sha": self.blobs.put(data), "size": len(data)}
        if raw is not None:
            e["raw256"] = callrec.sha256(raw)
        return e

    def test_digests_follow_the_restored_bytes(self):
        recorded = b"cwd /rec/tmp/w\n"                      # the bytes the call saw
        a = self.entry("$TMP/a.txt", b"cwd $TMP/w\n", recorded)
        m = self.entry("$TMP/MANIFEST.tsv", ("a.txt\t" + callrec.sha256(recorded) + "\n").encode(), b"x")
        rec = dict(sample(self.blobs), pre=[a, m])
        callrec.restore(rec, self.blobs, {"TMP": self.root.encode()}, self.root)
        with open(os.path.join(self.root, "a.txt"), "rb") as f:
            got = f.read()
        self.assertEqual(got, ("cwd " + self.root + "/w\n").encode())
        with open(os.path.join(self.root, "MANIFEST.tsv"), "rb") as f:
            self.assertEqual(f.read(), ("a.txt\t" + callrec.sha256(got) + "\n").encode())

    def test_runner_takes_the_recorded_ones_place(self):
        lst = "Sat Oct 24 01:10:00 2026"
        s0 = callrec.lstart_epoch(lst)
        alive = self.entry("$TMP/alive.json", b'{"pid":6837,"cc_pid":6837,"other_pid":12}')
        byp = self.entry("$TMP/by-pid/6837-{}.live-11111111.json".format(s0), b"{}")
        rec = dict(sample(self.blobs), pre=[alive, byp], runner={"pid": 6837, "lstart": lst})
        callrec.restore(rec, self.blobs, {"TMP": self.root.encode()}, self.root, runner={"pid": 4242, "start": 1792800000})
        with open(os.path.join(self.root, "alive.json"), "rb") as f:
            self.assertEqual(f.read(), b'{"pid":4242,"cc_pid":4242,"other_pid":12}')
        self.assertEqual(os.listdir(os.path.join(self.root, "by-pid")), ["4242-1792800000.live-11111111.json"])

    def test_runner_pid_as_a_word_in_a_path(self):
        # (d7) HT-WA-03's $TMP/proc/$RUNNER_PID/stat, E-5's by-pid/$RUNNER_PID-0.live and
        # a load record named after the runner with another start take the replaying runner's pid;
        # a longer number that holds the pid, and a pid of 3 digits, do not
        pre = [self.entry("$TMP/proc/6837/stat", b"6837 (perl) S 1\n"),
               self.entry("$TMP/by-pid/6837-0.live-11111111.json", b"{}"),
               self.entry("$TMP/loads/1792500000_6837-1792499990_0.1.3_36aa3f00.json", b"{}"),
               self.entry("$TMP/keep/168371/x", b""), self.entry("$TMP/keep/a6837/x", b"")]
        rec = dict(sample(self.blobs), pre=pre, runner={"pid": 6837, "lstart": "Sat Oct 24 01:10:00 2026"})
        callrec.restore(rec, self.blobs, {"TMP": self.root.encode()}, self.root, runner={"pid": 4242, "start": 1792800000})
        self.assertEqual(os.listdir(os.path.join(self.root, "proc")), ["4242"])
        self.assertEqual(os.listdir(os.path.join(self.root, "by-pid")), ["4242-0.live-11111111.json"])
        self.assertEqual(os.listdir(os.path.join(self.root, "loads")), ["1792500000_4242-1792499990_0.1.3_36aa3f00.json"])
        self.assertEqual(sorted(os.listdir(os.path.join(self.root, "keep"))), ["168371", "a6837"])
        r2 = os.path.join(self.d, "r2")
        rec = dict(sample(self.blobs), pre=[self.entry("$TMP/proc/683/stat", b"")], runner={"pid": 683})
        callrec.restore(rec, self.blobs, {"TMP": r2.encode()}, r2, runner={"pid": 4242, "start": 1792800000})
        self.assertEqual(os.listdir(os.path.join(r2, "proc")), ["683"])

    def test_runner_pid_only_where_a_case_names_its_runner(self):
        # a year or a UUID group equal to the pid is no pid; the case's process table
        # (STORE_TEST_PROC_STARTS) lists the runner with its load record's start: swapped too
        pre = [self.entry("$TMP/disp/4945/x.md", b""), self.entry("$TMP/u/0b1e7c2a-91d3-4945-8a1f-0c2b3d4e5f60.json", b"{}"),
               self.entry("$TMP/loads/1789988712_4945-1789988702_0.1.0_d487ccbd.json", b"{}"),
               self.entry("$TMP/procs", b"4945 1789988702\n12 ?\n49450 17\n")]
        rec = dict(sample(self.blobs), pre=pre, runner={"pid": 4945, "lstart": "Sat Oct 24 01:10:00 2026"},
                   env={"STORE_TEST_PROC_STARTS": "$TMP/procs"})
        callrec.restore(rec, self.blobs, {"TMP": self.root.encode()}, self.root, runner={"pid": 4242, "start": 1792800000})
        self.assertEqual(os.listdir(os.path.join(self.root, "disp")), ["4945"])
        self.assertEqual(os.listdir(os.path.join(self.root, "u")), ["0b1e7c2a-91d3-4945-8a1f-0c2b3d4e5f60.json"])
        self.assertEqual(os.listdir(os.path.join(self.root, "loads")), ["1789988712_4242-1789988702_0.1.0_d487ccbd.json"])
        with open(os.path.join(self.root, "procs"), "rb") as f:
            self.assertEqual(f.read(), b"4242 1789988702\n12 ?\n49450 17\n")

    def restore_runner(self, pre, env=None):
        rec = dict(sample(self.blobs), pre=pre, runner={"pid": 6837, "lstart": "Sat Oct 24 01:10:00 2026"})
        if env is not None:
            rec["env"] = env
        callrec.restore(rec, self.blobs, {"TMP": self.root.encode()}, self.root, runner={"pid": 4242, "start": 1792800000})

    def read(self, rel):
        with open(os.path.join(self.root, rel), "rb") as f:
            return f.read()

    def test_runner_pid_in_the_windows_seams(self):
        # 0.1.17's WIN-ID cases: the winpid map (STORE_TEST_WINPIDS) maps a Claude Code winpid to
        # the runner's MSYS pid and the stand-in /proc's <pid>/stat starts with it: swapped there
        # only (a winpid equal to the pid, a longer number, another stat file, another file with
        # the same text, and both files when no seam names them, stay as they are)
        text = b"12044 6837\n6837 5\n999 68371\n"
        pre = [self.entry("$TMP/proc/6837/stat", b"6837 (claude) S 1 0 0\n"),
               self.entry("$TMP/proc/self/stat", b"6837 (perl) S 1\n"),
               self.entry("$TMP/winpids", text), self.entry("$TMP/other", text)]
        self.restore_runner(pre, {"STORE_TEST_WINPIDS": "$TMP/winpids", "STORE_TEST_PROC_ROOT": "$TMP/proc"})
        self.assertEqual(self.read("proc/4242/stat"), b"4242 (claude) S 1 0 0\n")
        self.assertEqual(self.read("proc/self/stat"), b"6837 (perl) S 1\n")
        self.assertEqual(self.read("winpids"), b"12044 4242\n6837 5\n999 68371\n")
        self.assertEqual(self.read("other"), text)
        shutil.rmtree(self.root)
        self.restore_runner(pre)
        self.assertEqual(self.read("proc/4242/stat"), b"6837 (claude) S 1 0 0\n")
        self.assertEqual(self.read("winpids"), text)

    def test_a_stand_in_stat_that_starts_with_another_pid(self):
        # the stat file is picked by its path (<proc root>/<recorded pid>/stat), and its first
        # word is swapped only when it is the recorded runner's pid: another pid, a longer number
        # and a word after leading text stay as they are
        env = {"STORE_TEST_WINPIDS": "$TMP/winpids", "STORE_TEST_PROC_ROOT": "$TMP/proc"}
        for body in (b"1234 (claude) S 1 0 0\n", b"68371 (claude) S 1\n", b"x 6837 (claude) S 1\n"):
            if os.path.exists(self.root):
                shutil.rmtree(self.root)
            self.restore_runner([self.entry("$TMP/proc/6837/stat", body), self.entry("$TMP/winpids", b"12044 6837\n")], env)
            self.assertEqual(self.read("proc/4242/stat"), body)
            self.assertEqual(self.read("winpids"), b"12044 4242\n")

    def test_runner_pid_as_a_json_string_and_a_handoff_key(self):
        # WIN-ID-10's lock owner record holds "pid": "$RUNNER_PID" (a string of digits), WIN-ID-13's
        # handoff a `claude_pid: $RUNNER_PID` front-matter line: both take the replaying runner's
        # pid; another key, a longer number, a word that only starts with digits and a key that
        # does not start its line stay
        pre = [self.entry("$TMP/seq.lock", b'{"pid":"6837","x_pid":"68371","pid2":"6837","y_pid":"6837x"}\n'),
               self.entry("$TMP/h.md", b"---\nclaude_pid: 6837\nmy_claude_pid: 6837\nclaude_pid: 68371\n---\n")]
        self.restore_runner(pre)
        self.assertEqual(self.read("seq.lock"), b'{"pid":"4242","x_pid":"68371","pid2":"6837","y_pid":"6837x"}\n')
        self.assertEqual(self.read("h.md"), b"---\nclaude_pid: 4242\nmy_claude_pid: 6837\nclaude_pid: 68371\n---\n")

    def test_a_kept_cache_mark_follows_the_restored_transcript(self):
        # gsd.pm _mark: the sha256 of the 256 bytes before the offset; the record holds $MARK1
        tr = b'{"x":"' + b"y" * 300 + b'","cwd":"$TMP/w"}\n'
        scan = b'{"v":1,"path":"$TMP/t.jsonl","offset":320,"mark":"$MARK1"}\n'
        rec = dict(sample(self.blobs), pre=[self.entry("$TMP/t.jsonl", tr), self.entry("$TMP/gsd-scan.json", scan)],
                   vars={"TMP": None, "MARK1": {"window_sha256": {"file": "$TMP/t.jsonl", "offset": 320, "max": 256}}})
        vals = {"TMP": self.root.encode()}
        marks = callrec.window_vars(rec, self.blobs, vals)
        raw = tr.replace(b"$TMP", self.root.encode())
        self.assertEqual(marks, {"MARK1": callrec.sha256(raw[320 - 256:320]).encode()})
        callrec.restore(rec, self.blobs, dict(vals, **marks), self.root)
        with open(os.path.join(self.root, "gsd-scan.json"), "rb") as f:
            self.assertIn(b'"mark":"' + marks["MARK1"] + b'"', f.read())
        # an offset past the file's end, or no such file: no value
        bad = dict(rec, vars={"MARK1": {"window_sha256": {"file": "$TMP/t.jsonl", "offset": 4000, "max": 256}},
                              "MARK2": {"window_sha256": {"file": "$TMP/none", "offset": 3, "max": 256}}})
        self.assertEqual(callrec.window_vars(bad, self.blobs, vals), {})
        # the encoder writes a mark back as $MARK1 (a whole hex word)
        ph = callrec.Placeholders(dict(vals, **marks))
        self.assertEqual(ph.encode(b'"mark":"' + marks["MARK1"] + b'"'), b'"mark":"$MARK1"')
        self.assertEqual(ph.encode(b"x" + marks["MARK1"]), b"x" + marks["MARK1"])
        # a literal `$` run before it stays exact
        for t in (b"$" + marks["MARK1"], b"a $$" + marks["MARK1"] + b" $MARK1", b"$TMP/" + marks["MARK1"][:8]):
            self.assertEqual(ph.decode(ph.encode(t)), t, t)
        self.assertEqual(ph.encode(b"$" + marks["MARK1"]), b"$$$MARK1")

    def test_an_unreadable_file_over_the_limit_is_not_filled(self):
        small = {"path": "$TMP/s.json", "kind": "file", "mode": "0000", "mtime_rel": 0, "size": 9, "unreadable": True}
        big = dict(small, path="$TMP/b.bin", size=callrec.UNREADABLE_FILL_MAX + 1)
        rec = dict(sample(self.blobs), pre=[small, big])
        callrec.restore(rec, self.blobs, {"TMP": self.root.encode()}, self.root)
        self.assertEqual(os.stat(os.path.join(self.root, "s.json")).st_size, 9)
        self.assertEqual(os.stat(os.path.join(self.root, "b.bin")).st_size, 0)

    def test_a_system_link_only_to_what_the_user_cannot_write(self):
        own = os.path.join(self.d, "mytool")
        with open(own, "w") as f:
            f.write("#!/bin/sh\n")
        e = {"path": "$TMP/nogit/tool", "kind": "link", "target": own}
        self.assertFalse(callrec.system_link(e, own, None, set()))
        sysf = "/bin/sh"
        e = {"path": "$TMP/nogit/sh", "kind": "link", "target": sysf}
        self.assertEqual(callrec.system_link(e, sysf, None, set()), not os.access(sysf, os.W_OK))
        # a target with a placeholder, a folder: never
        self.assertFalse(callrec.system_link(dict(e, target="$TMP/x"), sysf, None, set()))
        self.assertFalse(callrec.system_link(dict(e, target="/bin"), "/bin", None, set()))


REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))


def load_golden_record():
    import importlib.machinery, importlib.util
    loader = importlib.machinery.SourceFileLoader("golden_record", os.path.join(REPO, "tools", "golden-record"))
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("golden_record", loader))
    loader.exec_module(mod)
    return mod


class WindowsNames(unittest.TestCase):
    """Record folders are Windows paths (review: case ids with ':' and '/' could not reach
    a Windows runner as an artifact, nor be copied to a Windows file system)."""

    def test_unsafe_characters_encoded(self):
        self.assertEqual(callrec.record_dir("102", "AT-ST-09 c, d (fill: a; b)"), "102-AT-ST-09 c, d (fill%3A a; b)")
        self.assertEqual(callrec.record_dir("7", "x/y\\z"), "007-x%2Fy%5Cz")
        self.assertEqual(callrec.windows_safe('a"*<>?|b'), "a%22%2A%3C%3E%3F%7Cb")
        self.assertEqual(callrec.windows_safe("50%"), "50%25")
        self.assertEqual(callrec.windows_safe("tab\there\x01"), "tab%09here%01")
        # a trailing dot or space is dropped by Win32: encoded
        self.assertEqual(callrec.windows_safe("end. "), "end%2E%20")
        self.assertEqual(callrec.windows_safe("a.b c"), "a.b c")

    def test_encoding_reads_back(self):
        import urllib.parse
        for s in ("AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)", "100% sure.", "plain"):
            self.assertEqual(urllib.parse.unquote(callrec.windows_safe(s)), s)

    def test_path_problems(self):
        ok = "083-AT-QA-02, AT-QA-03 (core part%3A queue mode)/001-1.json"
        self.assertIsNone(callrec.windows_path_problem(ok))
        for rel, want in (("083-a: b/001-1.json", "holds ':'"), ("x/a|b.json", "holds '|'"),
                          ("dot./1.json", "ends in '.'"), ("sp /1.json", "ends in ' '"),
                          ("a//b.json", "an empty part"), ("nul.json", "reserved device name"),
                          ("COM1/x.json", "reserved device name"), ("t\x05/x.json", "holds")):
            self.assertIn(want, callrec.windows_path_problem(rel) or "", rel)

    def test_every_case_id_at_head_gives_a_windows_path(self):
        import json as _json
        ids, bad = [], []
        for d, _dirs, files in os.walk(os.path.join(REPO, "tests", "helper", "cases")):
            if "case.json" in files:
                with open(os.path.join(d, "case.json"), encoding="utf-8") as f:
                    c = _json.load(f)
                ids.append(c.get("id") or os.path.basename(d))
        self.assertGreater(len(ids), 100)
        # the ids this was found with still exist (else the test proves less than it says)
        self.assertTrue(any(":" in i for i in ids) and any("/" in i for i in ids))
        for n, i in enumerate(ids, 1):
            rel = "{}/001-1.json".format(callrec.record_dir(n, i))
            if callrec.windows_path_problem(rel):
                bad.append(rel)
        self.assertEqual(bad, [])

    def test_compare_keys_old_and_new_folder_names_alike(self):
        gr = load_golden_record()
        rec = {"tag": "168/2/1", "case": "AT-PR-RA (fix 2: settings/prod-cases.json)"}
        old = "/r/records/168-AT-PR-RA (fix 2: settings/prod-cases.json)/002-1.json"
        new = "/r/records/168-AT-PR-RA (fix 2%3A settings%2Fprod-cases.json)/002-1.json"
        self.assertEqual(gr.record_key(old, rec), gr.record_key(new, rec))
        self.assertEqual(gr.record_key(new, rec), "168-AT-PR-RA (fix 2%3A settings%2Fprod-cases.json)/002-1.json")


class SuiteVerdict(unittest.TestCase):
    """GOLDEN RECORD's verdict holds the suite's result: a failing case's records would be
    stored as golden data (review of c8bd426)."""

    def run_convert(self, suite):
        import contextlib, io, shutil, tempfile
        gr = load_golden_record()
        d = tempfile.mkdtemp(prefix="gr-verdict-")
        try:
            os.makedirs(os.path.join(d, "raw"))
            with open(os.path.join(d, "raw", "calls.tsv"), "w", encoding="utf-8") as f:
                f.write("tag\tstate\n")
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = gr.convert(d, os.path.join(d, "out"), suite=suite)
            return rc, buf.getvalue()
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_failing_suite_fails(self):
        self.assertEqual(self.run_convert(None)[0], 0)
        self.assertEqual(self.run_convert({"exit": 0, "not_ok": 0, "allow": False})[0], 0)
        for suite in ({"exit": 1, "not_ok": 2, "allow": False}, {"exit": 0, "not_ok": 1, "allow": False},
                      {"exit": 3, "not_ok": 0, "allow": False}):
            rc, out = self.run_convert(suite)
            self.assertEqual(rc, 1, suite)
            self.assertRegex(out, r"GOLDEN RECORD: FAIL \(0 records; the suite failed: run.pl exit")
        rc, out = self.run_convert({"exit": 1, "not_ok": 2, "allow": True})
        self.assertEqual(rc, 0)
        self.assertRegex(out, r"GOLDEN RECORD: PASS \(0 records; the suite failed: run.pl exit 1, 2 not ok lines")
        self.assertEqual(self.run_convert({"exit": 1, "not_ok": 2, "allow": True, "ended": True})[0], 0)

    def test_unfinished_run_fails_with_allow(self):
        # --allow-failing-cases keeps failed cases, not a run that died (review):
        # no `# passed` line, or a non-zero exit with no `not ok` line to name why
        for suite, why in (({"exit": 130, "not_ok": 0, "allow": True, "ended": True}, r"exited 130 with no `not ok` line"),
                           ({"exit": 1, "not_ok": 3, "allow": True, "ended": False}, r"did not reach its end"),
                           ({"exit": 0, "not_ok": 0, "allow": True, "ended": False}, r"did not reach its end")):
            rc, out = self.run_convert(suite)
            self.assertEqual(rc, 1, (suite, out))
            self.assertRegex(out, r"GOLDEN RECORD: FAIL \(0 records; .*the runner " + why)

    def test_convert_takes_the_kept_suite_result(self):
        # --record-only stops before the conversion; a later --convert of the kept folder judges
        # the suite from suite.json as the recording would have: a failing suite is no PASS there
        import contextlib, io, json as _json, shutil, tempfile
        gr = load_golden_record()
        for suite, rc_want, verdict in (
                # no suite.json (raw captures kept before it existed): judged by the records, and
                # a NOTE says the suite's result is not part of it
                (None, 0, r"(?s)NOTE: no suite.json in .*judged by the records only.*GOLDEN RECORD: PASS \(0 records\)"),
                # one that cannot be read, or holds no object: the suite's result is lost, a FAIL
                ("{not json", 1, r"GOLDEN RECORD: FAIL \(.*suite.json cannot be read .*the suite's result is lost\)"),
                ([0, 0], 1, r"GOLDEN RECORD: FAIL \(.*suite.json holds no JSON object: the suite's result is lost\)"),
                # what a recording writes before the suite starts, left by a run that died
                ({"exit": None, "not_ok": 0, "allow": True, "ended": False}, 1, r"GOLDEN RECORD: FAIL .*did not reach its end"),
                ({"exit": 0, "not_ok": 0, "allow": False, "ended": True}, 0, r"GOLDEN RECORD: PASS \(0 records\)"),
                ({"exit": 1, "not_ok": 2, "allow": False, "ended": True}, 1,
                 r"GOLDEN RECORD: FAIL \(0 records; the suite failed: run.pl exit 1, 2 not ok lines"),
                ({"exit": 1, "not_ok": 2, "allow": True, "ended": True}, 0, r"GOLDEN RECORD: PASS \(0 records; the suite"),
                ({"exit": 0, "not_ok": 0, "allow": True, "ended": False}, 1, r"did not reach its end")):
            d = tempfile.mkdtemp(prefix="gr-kept-")
            try:
                os.makedirs(os.path.join(d, "raw"))
                with open(os.path.join(d, "raw", "calls.tsv"), "w", encoding="utf-8") as f:
                    f.write("tag\tstate\n")
                if suite is not None:
                    with open(os.path.join(d, gr.SUITE_FILE), "w", encoding="utf-8") as f:
                        f.write(suite if isinstance(suite, str) else _json.dumps(suite))
                buf = io.StringIO()
                with contextlib.redirect_stdout(buf):
                    rc = gr.main(["--convert", d, "--out", os.path.join(d, "out")])
                self.assertEqual(rc, rc_want, (suite, buf.getvalue()))
                self.assertRegex(buf.getvalue(), verdict)
                if suite is not None:
                    self.assertNotIn("NOTE: no suite.json", buf.getvalue())
            finally:
                shutil.rmtree(d, ignore_errors=True)

    def test_record_only_verdict(self):
        import contextlib, io
        gr = load_golden_record()
        for suite, rc_want, line in (
                ({"exit": 0, "not_ok": 0, "allow": False, "ended": True}, 0, r"^SUITE: PASS \(run.pl exit 0, 0 not ok lines\)"),
                ({"exit": 1, "not_ok": 1, "allow": False, "ended": True}, 1, r"^SUITE: FAIL \(run.pl exit 1, 1 not ok line\)"),
                ({"exit": 1, "not_ok": 1, "allow": True, "ended": True}, 0, r"^SUITE: PASS \(run.pl exit 1, 1 not ok line\)"),
                ({"exit": 3, "not_ok": 0, "allow": True, "ended": True}, 1, r"^SUITE: FAIL \(run.pl exit 3"),
                ({"exit": 0, "not_ok": 0, "allow": False, "ended": False}, 1, r"^SUITE: FAIL .*did not reach its end")):
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = gr.suite_verdict(suite, "/w", "/o")
            self.assertEqual(rc, rc_want, suite)
            self.assertRegex(buf.getvalue(), line)
            self.assertIn("tools/golden-record --convert /w --out /o", buf.getvalue())

    def test_no_calls_file_fails(self):
        # run.pl writes calls.tsv at its normal end: a run that died before it gives no records
        import contextlib, io, shutil, tempfile
        gr = load_golden_record()
        d = tempfile.mkdtemp(prefix="gr-verdict-")
        try:
            os.makedirs(os.path.join(d, "raw"))
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = gr.convert(d, os.path.join(d, "out"), suite={"exit": 1, "not_ok": 1, "allow": True, "ended": False})
            self.assertEqual(rc, 1)
            self.assertRegex(buf.getvalue(), r"GOLDEN RECORD: FAIL \(no \S+calls\.tsv: the runner did not reach its end")
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_lstart_cases_are_recorded_in_their_own_zone(self):
        # A case that reads $LSTART1 or $RUNNER_LSTART may run in any zone (0.1.11 adds cases in
        # UTC, Etc/GMT-2 and none): run.pl makes both texts in the case's zone (UTC for a case with
        # none) and names that zone in each call's map (LSTART_TZ), which the converter reads them
        # back in (test_runner_start_read_in_the_maps_zone), so golden-record's RUNNER_TZ is the
        # run's zone, not a zone those cases must share. Held here: run.pl's map line, and that
        # every such case names a zone run.pl can fill (a zone this host lacks only in a _notrun
        # fixture, which no run reaches)
        import json as _json
        gr = load_golden_record()
        with open(os.path.join(REPO, "tests", "helper", "run.pl"), encoding="utf-8") as f:
            runpl = f.read()
        self.assertIn("$m{LSTART_TZ} = $ctz // 'UTC';", runpl)
        self.assertIn("lstart_in($p->[1], $ctz)", runpl)
        self.assertEqual(gr.RUNNER_TZ, "Etc/GMT-3")
        zones = {}
        for d, _dirs, files in os.walk(os.path.join(REPO, "tests", "helper", "cases")):
            if "case.json" in files:
                with open(os.path.join(d, "case.json"), encoding="utf-8") as f:
                    t = f.read()
                if "LSTART1" in t or "RUNNER_LSTART" in t:
                    zones[os.path.relpath(d, REPO)] = _json.loads(t).get("tz")
        self.assertGreater(len(zones), 20)
        for case, tz in sorted(zones.items()):
            if "/_notrun/" in case.replace(os.sep, "/") + "/":
                continue
            self.assertTrue(tz is None or tz == "UTC" or tz.startswith("Etc/GMT"), (case, tz))


if __name__ == "__main__":
    unittest.main()
