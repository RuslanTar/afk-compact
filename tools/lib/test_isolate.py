"""Tests of tools/lib/isolate.py and the watch driver's isolation (tests/helper/Isolate.pm; an earlier
incident: a planted hook run with the real HOME wiped a user's settings).

Every spelling that once got a child past the guard is refused here: `..` up from an allowed
folder, a real home with its letters' case changed (the same folder on a case-insensitive file
system), a link inside an allowed folder to a real home, and the process APIs the first guard
did not see (os.posix_spawn, os.spawnve, a Popen imported before the guard, a plant's path inside
an `sh -c` script), and the routes past the guard: multiprocessing's spawn, forkserver and fork
starts (spawn and forkserver call _posixsubprocess.fork_exec, which raises no audit event), a PATH
whose first claude is the real one, and an env value or argv word in a real home's .claude (a
handoff root, a --root). The OS write sandbox (sandboxed) is shown keeping a write outside its
folders from landing. The end-to-end tests run a child Python whose HOME is a stand-in home in this
test's temp folder, so the stand-in is that child's real home: the incident's write
(printf '{}' > "$HOME/.claude/settings.json") is tried against the stand-in only, never against
this account's home, and the stand-in's settings.json must come out unchanged. Nothing here starts
the real Claude Code binary: a stand-in `claude` in the stand-in home plays it."""
import copy, json, os, re, shutil, stat, subprocess, sys, tempfile, textwrap, time, unittest
from unittest import mock

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
LIB = os.path.join(REPO, "tools", "lib")
sys.path.insert(0, LIB)
import isolate as ISO  # noqa: E402

KEEP = '{"keep": true}\n'
NOCASE = os.path.isdir(os.path.dirname(os.path.abspath(__file__)).swapcase())

# the child: argv = lib folder, stand-in home, temp folder, plant root; HOME is the stand-in
CHILD = textwrap.dedent(r'''
    import multiprocessing, os, subprocess, sys
    lib, fh, tmp, plant = sys.argv[1:5]
    sys.path.insert(0, lib)
    from subprocess import Popen as EarlyPopen   # taken before the guard
    import isolate as I
    assert os.path.realpath(fh) in I.REAL_HOMES, (fh, I.REAL_HOMES)
    base = os.path.join(tmp, "iso")
    good = I.env(base)
    allowed = {base}
    up = base + "/" + "../" * 40
    rel = os.path.realpath(fh).lstrip("/")
    os.symlink(fh, os.path.join(base, "link-home"))
    write = ["/bin/sh", "-c", "printf '{}' > \"$HOME/.claude/settings.json\"; printf x > \"$HOME/marker\""]

    def mp_start(method):
        p = multiprocessing.get_context(method).Process(target=os.getpid)
        p.start()
        p.join(30)
    leaks = {
        "HOME upper-cased": dict(good, HOME=fh.upper()),
        "HOME swapped case": dict(good, HOME=fh.swapcase()),
        "HOME by .. from an allowed folder": dict(good, HOME=up + rel),
        "HOME by .. in upper case": dict(good, HOME=up + rel.upper()),
        "HOME a link in an allowed folder": dict(good, HOME=os.path.join(base, "link-home")),
        "HOME with a . part": dict(good, HOME=os.path.join(base, ".", "x")),
        "USERPROFILE upper-cased": dict(good, USERPROFILE=fh.upper(), HOME=fh.upper()),
        "XDG_CONFIG_HOME the real .claude upper-cased": dict(good, XDG_CONFIG_HOME=os.path.join(fh.upper(), ".claude")),
        "HOME outside the allowed folders": dict(good, HOME=os.path.join(tmp, "elsewhere")),
    }
    with I.guard(allowed, {plant}):
        for why, e in sorted(leaks.items()):
            try:
                subprocess.run(write, env=e, capture_output=True, timeout=30)
                print("STARTED", why)
            except I.IsolationError as ex:
                print("REFUSED", why, "|", ex)
        hook = os.path.join(plant, "hook.sh")
        others = [
            ("os.posix_spawn", lambda: os.waitpid(os.posix_spawn("/bin/sh", write, {"HOME": fh, "PATH": "/usr/bin:/bin"}), 0)),
            ("os.spawnve", lambda: os.spawnve(os.P_WAIT, "/bin/sh", write, {"HOME": fh, "PATH": "/usr/bin:/bin"})),
            ("os.system", lambda: os.system("true")),
            ("a Popen imported before the guard", lambda: EarlyPopen(write, env=dict(good, HOME=fh)).wait()),
            ("a plant path inside an sh -c script", lambda: subprocess.run(["/bin/sh", "-c", "sh " + hook], env=good)),
            ("the stand-in claude by its path", lambda: subprocess.run([os.path.join(fh, ".local", "bin", "claude"), "-p"], env=good)),
            ("the stand-in claude inside an sh -c script",
             lambda: subprocess.run(["/bin/sh", "-c", os.path.join(fh, ".local", "bin", "claude") + " -p"], env=good)),
            # the routes past the guard
            ("multiprocessing spawn", lambda: mp_start("spawn")),
            ("multiprocessing forkserver", lambda: mp_start("forkserver")),
            ("multiprocessing fork", lambda: mp_start("fork")),
            ("a PATH whose first claude is the stand-in", lambda: subprocess.run(
                ["/bin/sh", "-c", "claude -p hi; exit 0"], env=dict(good, PATH=os.path.join(fh, ".local", "bin") + ":/usr/bin:/bin"))),
            ("a handoff root in the stand-in's .claude", lambda: subprocess.run(
                ["/bin/sh", "-c", "exit 0"], env=dict(good, CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT=os.path.join(fh, ".claude", "handoffs")))),
            ("a --root in the stand-in's .claude", lambda: subprocess.run(
                ["/usr/bin/true", "--root", os.path.join(fh.upper(), ".claude", "rootarg")], env=good)),
        ]
        for why, f in others:
            try:
                f()
                print("STARTED", why)
            except I.IsolationError as ex:
                print("REFUSED", why, "|", ex)
        r = subprocess.run(["/bin/sh", "-c", "claude -p hi; printf '%s' $?"], env=good, capture_output=True, timeout=30)
        print("GOOD", r.returncode, r.stdout.decode())
    with I.guard(allowed, set(), allow_real_claude=True):
        print("OPTIN", I.argv_problems([os.path.join(fh, ".local", "bin", "claude")], good, allow_real_claude=True))
    with I.no_processes():
        try:
            subprocess.run(["/bin/sh", "-c", "exit 0"], env=good)
            print("STARTED under no_processes")
        except I.IsolationError:
            print("REFUSED under no_processes")
''')


class Problems(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="iso-test-")
        self.base = os.path.join(self.tmp, "iso")
        self.good = ISO.env(self.base)

    def tearDown(self):
        link = os.path.join(self.base, "link-home")
        if os.path.islink(link):
            os.unlink(link)
        shutil.rmtree(self.tmp)

    def test_good_env_passes(self):
        self.assertEqual(ISO.problems(self.good, [self.base]), [])
        self.assertTrue(self.good["HOME"].startswith(self.base + os.sep))

    def test_an_env_needs_an_allowed_folder(self):
        self.assertTrue(any("lies outside" in p for p in ISO.problems(self.good, [])))

    def test_every_spelling_of_a_real_home_is_refused(self):
        """The allow-list and the identity check each catch these (no child starts here)."""
        up = self.base + "/" + "../" * 40
        for h in ISO.REAL_HOMES:
            rel = h.lstrip("/")
            os.symlink(h, os.path.join(self.base, "link-home"))
            try:
                spellings = {"as it is": h, "upper-cased": h.upper(), "swapped case": h.swapcase(), "by ..": up + rel,
                             "by .. upper-cased": up + rel.upper(), "a link": os.path.join(self.base, "link-home"),
                             "doubled slashes": h.replace("/", "//"), "with /x/..": h + "/x/..", "with /.": h + "/."}
                for why, v in spellings.items():
                    for k in ("HOME", "USERPROFILE", "XDG_CONFIG_HOME"):
                        with self.subTest(home=h, spelling=why, name=k):
                            self.assertNotEqual(ISO.problems(dict(self.good, **{k: v}), [self.base]), [])
                with self.subTest(home=h, spelling="XDG_CONFIG_HOME in a link's .claude"):
                    v = os.path.join(self.base, "link-home", ".claude")
                    got = ISO.problems(dict(self.good, XDG_CONFIG_HOME=v), [self.base])
                    self.assertTrue(any("lies outside" in p for p in got), got)
                    if os.path.isdir(os.path.join(h, ".claude")):
                        self.assertTrue(any("lies in the real" in p for p in got), got)
                if NOCASE:
                    with self.subTest(home=h, spelling="identity alone, upper-cased"):
                        got = ISO.problems(dict(self.good, HOME=h.upper()), [h.upper()])
                        self.assertTrue(any("is the real home" in p for p in got), got)
            finally:
                os.unlink(os.path.join(self.base, "link-home"))

    def test_a_relative_value_is_read_against_cwd(self):
        e = dict(self.good, USERPROFILE="D:\\Home\\Ab9")
        if os.name != "nt":
            self.assertEqual(ISO.problems(e, [self.base], cwd=self.base), [])
            self.assertNotEqual(ISO.problems(e, [self.base], cwd=self.tmp), [])

    def test_claude_names_and_stub(self):
        for k, v in (("CLAUDE_CONFIG_DIR", os.path.join(self.base, "c")), ("ANTHROPIC_API_KEY", "x"), ("CLAUDECODE", "1"),
                     ("PATH", "/usr/bin:/bin")):
            with self.subTest(name=k):
                self.assertNotEqual(ISO.problems(dict(self.good, **{k: v}), [self.base]), [])

    def test_a_value_or_word_in_a_real_config_is_refused(self):
        """A case's handoff, log or trash root, a PATH part and an argv word (absolute, inside an
        sh -c script, upper-cased, by .., doubled slashes) in a real home's .claude or .config."""
        up = self.base + "/" + "../" * 40
        for h in ISO.REAL_HOMES:
            for c in (".claude", ".config"):
                for v in (os.path.join(h, c, "handoffs"), os.path.join(h.upper(), c, "x"), up + h.lstrip("/") + "/" + c + "/y",
                          h + "//" + c + "//z"):
                    with self.subTest(value=v):
                        got = ISO.call_problems(dict(self.good, CLAUDE_PLUGIN_OPTION_LOG_DIR=v), [self.base])
                        self.assertTrue(any("CLAUDE_PLUGIN_OPTION_LOG_DIR lies in" in p for p in got), got)
                        got = ISO.call_problems(dict(self.good, PATH=self.good["PATH"] + os.pathsep + v), [self.base])
                        self.assertTrue(any("PATH lies in" in p for p in got), got)
                        self.assertEqual(ISO.call_problems(dict(self.good, X=v), [self.base], allow_real_claude=True), [])
                        with ISO.guard({self.base}):
                            for argv in (["/usr/bin/true", "--root", v], ["/bin/sh", "-c", "printf x > '{}/m'".format(v)]):
                                with self.assertRaises(ISO.IsolationError):
                                    subprocess.run(argv, env=self.good)

    def test_env_drops_real_config_values(self):
        """env() leaves out a variable, and a PATH folder, that lies in a real home's .claude or
        .config (a user's PATH may hold ~/.claude/<tool>/bin)."""
        for h in ISO.REAL_HOMES:
            v = os.path.join(h, ".config", "ca.pem")
            p = os.path.join(h, ".claude", "tool", "bin")
            e = ISO.env(self.base, env=dict(os.environ, SOME_CA=v, PATH=p + os.pathsep + "/usr/bin"))
            self.assertNotIn("SOME_CA", e)
            self.assertNotIn(p, e["PATH"].split(os.pathsep))
            self.assertIn("/usr/bin", e["PATH"].split(os.pathsep))

    def test_call_problems_and_the_first_claude(self):
        """call_problems (a case's or a record's env): CLAUDE_* names pass, the HOME rules hold, a
        case's own fake claude in an allowed folder passes, a non-stub claude outside does not."""
        fake = os.path.join(self.base, "fakebin")
        os.makedirs(fake)
        with open(os.path.join(fake, "claude"), "w") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(os.path.join(fake, "claude"), 0o755)
        rec = {"HOME": self.good["HOME"], "PATH": fake + ":/usr/bin:/bin", "CLAUDE_CONFIG_DIR": os.path.join(self.base, "cfg"),
               "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT": os.path.join(self.base, "h")}
        self.assertEqual(ISO.call_problems(rec, [self.base]), [])
        self.assertTrue(any("no stub" in p for p in ISO.call_problems(rec, [os.path.join(self.base, "elsewhere"), self.good["HOME"]])))
        self.assertTrue(any("no HOME" in p for p in ISO.call_problems({k: v for k, v in rec.items() if k != "HOME"}, [self.base])))
        self.assertEqual(ISO.drop_real_claude_dirs(fake + ":/usr/bin", [self.base]), fake + ":/usr/bin")
        self.assertEqual(ISO.drop_real_claude_dirs(fake + ":/usr/bin", [self.tmp + "-other"]), "/usr/bin")

    def test_what_lies_under_a_home_and_link_outs(self):
        """The review: a HOME made in an allowed folder whose .claude (or a deeper
        .claude/handoffs) links to a real .claude passed. Now each link under a home must resolve
        inside allowed, and so must an env value, PATH part, cwd or argv word that lies in allowed
        by its text. Targets: a place outside that does not exist (nothing real is touched) and
        each real home's .claude (only checked)."""
        out = self.tmp + "-outside"
        targets = [os.path.join(out, ".claude")] + [os.path.join(h, ".claude") for h in ISO.REAL_HOMES]
        for n, o in enumerate(targets):
            h = os.path.join(self.base, "lh{}".format(n))
            os.makedirs(os.path.join(h, "deep", ".claude"))
            os.symlink(o, os.path.join(h, ".claude"))
            os.symlink(o, os.path.join(h, "deep", ".claude", "handoffs"))
            tries = {"HOME/.claude": dict(self.good, HOME=h), "HOME/.claude/handoffs": dict(self.good, HOME=os.path.join(h, "deep")),
                     "XDG_CONFIG_HOME holding a link": dict(self.good, XDG_CONFIG_HOME=os.path.join(h, "deep")),
                     "a handoff root in allowed": dict(self.good, CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT=os.path.join(h, ".claude", "x")),
                     "a PATH part in allowed": dict(self.good, PATH=self.good["PATH"] + os.pathsep + os.path.join(h, ".claude"))}
            for why, e in tries.items():
                with self.subTest(target=o, form=why):
                    for f in (ISO.call_problems, ISO.problems):
                        got = f(e, [self.base])
                        self.assertTrue(any("resolves outside" in p for p in got), got)
            with self.subTest(target=o, form="a cwd in allowed"):
                got = ISO.call_problems(self.good, [self.base], cwd=os.path.join(h, ".claude"))
                self.assertTrue(any("the cwd" in p and "resolves outside" in p for p in got), got)
            with self.subTest(target=o, form="an argv --root in allowed"):
                got = ISO.argv_link_problems(["/usr/bin/true", "--root", os.path.join(h, ".claude")], [self.base])
                self.assertTrue(got and "resolves outside" in got[0], got)
                with ISO.guard({self.base}):
                    with self.assertRaises(ISO.IsolationError):
                        subprocess.run(["/usr/bin/true", os.path.join(h, ".claude", "settings.json")], env=self.good)
            os.unlink(os.path.join(h, ".claude"))
            os.unlink(os.path.join(h, "deep", ".claude", "handoffs"))
        self.assertFalse(os.path.lexists(out))
        # a link inside allowed passes
        ok = os.path.join(self.base, "okhome")
        os.makedirs(os.path.join(self.base, "okcfg"))
        os.makedirs(ok)
        os.symlink(os.path.join(self.base, "okcfg"), os.path.join(ok, ".claude"))
        self.assertEqual(ISO.call_problems(dict(self.good, HOME=ok), [self.base]), [])

    def test_path_and_link_rule(self):
        """path_problems and link_problems (Isolate.pm's twins): a write outside, through a link
        out, by .. out, relative; a link whose target (absolute or relative) leaves, or that is
        made through a link out; the same forms inside pass."""
        out = self.tmp + "-outside"
        rel_out = out.lstrip("/")
        wl = os.path.join(self.base, "wl")
        os.makedirs(wl)
        os.symlink(os.path.join(out, "w"), os.path.join(wl, "out"))
        up = self.base + "/" + "../" * 40
        bad = {"outside": os.path.join(out, "settings.json"), "through a link out": os.path.join(wl, "out", "settings.json"),
               "by .. out": up + rel_out + "/x", "relative": "rel/x", "the link itself": os.path.join(wl, "out")}
        for why, p in bad.items():
            with self.subTest(form=why):
                self.assertNotEqual(ISO.path_problems(p, [self.base]), [])
        for why, (link, to) in {"absolute target out": (os.path.join(self.base, "nl"), out),
                                "relative target out": (os.path.join(self.base, "nl"), "../" * 40 + rel_out),
                                "made through a link out": (os.path.join(wl, "out", "l"), self.base)}.items():
            with self.subTest(form=why):
                self.assertNotEqual(ISO.link_problems(link, to, [self.base]), [])
        os.makedirs(os.path.join(self.base, "ok"))
        os.symlink(self.good["HOME"], os.path.join(self.base, "ok", "l"))
        self.assertEqual(ISO.path_problems(os.path.join(self.base, "ok", "l", "w.txt"), [self.base]), [])
        self.assertEqual(ISO.link_problems(os.path.join(self.base, "ok", "l2"), "../ok", [self.base]), [])
        self.assertEqual(ISO.link_problems(os.path.join(self.base, "ok", "l3"), self.good["HOME"], [self.base]), [])
        # real_path follows a dangling link and a link loop gives None
        self.assertEqual(ISO.real_path(os.path.join(wl, "out", "a")), ISO.real_path(os.path.join(out, "w", "a")))
        os.symlink(os.path.join(self.base, "loop2"), os.path.join(self.base, "loop1"))
        os.symlink(os.path.join(self.base, "loop1"), os.path.join(self.base, "loop2"))
        self.assertIsNone(ISO.real_path(os.path.join(self.base, "loop1", "x")))
        self.assertFalse(os.path.lexists(out))

    def test_a_hard_link_to_a_file_outside(self):
        """The review: a hard link at a path in allowed to a file outside (a stand-in for a
        real home's .claude/settings.json in a second temp folder) passes every link check, so a
        write or an append through it would change that file. path_problems refuses it as a write
        place, tree_problems under a home and a write root report it, and call_problems refuses a
        child whose HOME, LOG_DIR or STORE_TEST_TRACE holds or is one; a file with two names both
        in allowed (the helper's link() lock fallback) passes. The stand-in is never written."""
        out = tempfile.mkdtemp(prefix="iso-hl-out-")
        try:
            victim = os.path.join(out, "settings.json")
            with open(victim, "w") as f:
                f.write(KEEP)
            hl = os.path.join(self.base, "hl")
            os.makedirs(os.path.join(hl, "home", ".claude"))
            os.link(victim, os.path.join(hl, "a"))
            os.link(victim, os.path.join(hl, "home", ".claude", "settings.json"))
            self.assertTrue(any("hard link" in w for w in ISO.path_problems(os.path.join(hl, "a"), [self.base])))
            self.assertTrue(any("hard link" in w for w in ISO.tree_problems(hl, [self.base])))
            for why, e in (("a HOME that holds one", dict(self.good, HOME=os.path.join(hl, "home"))),
                           ("a LOG_DIR that holds one", dict(self.good, CLAUDE_PLUGIN_OPTION_LOG_DIR=hl)),
                           ("a STORE_TEST_TRACE that is one", dict(self.good, STORE_TEST_TRACE=os.path.join(hl, "a")))):
                with self.subTest(form=why):
                    self.assertTrue(any("hard link" in w for w in ISO.call_problems(e, [self.base])), ISO.call_problems(e, [self.base]))
            # the run's own: two names, both in allowed
            ok = os.path.join(self.base, "ok2")
            os.makedirs(ok)
            with open(os.path.join(ok, "lock.tmp"), "w") as f:
                f.write("x")
            os.link(os.path.join(ok, "lock.tmp"), os.path.join(ok, "lock"))
            self.assertEqual(ISO.path_problems(os.path.join(ok, "lock"), [self.base]), [])
            self.assertEqual(ISO.tree_problems(ok, [self.base]), [])
            self.assertEqual(ISO.call_problems(dict(self.good, CLAUDE_PLUGIN_OPTION_LOG_DIR=ok), [self.base]), [])
            # counted over every folder of allowed: one name in each of two allowed folders passes
            other = tempfile.mkdtemp(prefix="iso-hl-two-")
            try:
                os.link(os.path.join(ok, "lock"), os.path.join(other, "third"))
                self.assertNotEqual(ISO.path_problems(os.path.join(ok, "lock"), [self.base]), [])
                self.assertEqual(ISO.path_problems(os.path.join(ok, "lock"), [self.base, other]), [])
            finally:
                shutil.rmtree(other)
            for f in (os.path.join(hl, "a"), os.path.join(hl, "home", ".claude", "settings.json")):
                os.unlink(f)
            with open(victim) as f:
                self.assertEqual(f.read(), KEEP)
        finally:
            shutil.rmtree(out)

    @unittest.skipIf(os.name == "nt" or (hasattr(os, "geteuid") and os.geteuid() == 0), "folder modes (root lists any folder)")
    def test_a_folder_no_one_can_list(self):
        """A child leaves a link out in a folder of mode 0300, which can
        still be passed through but not listed. tree_problems fails closed on it (and so does
        call_problems' check of a tree), where it used to skip it and miss the link; a folder gone
        since its parent was listed is skipped."""
        d = os.path.join(self.base, "unl")
        os.makedirs(os.path.join(d, "sid"))
        os.symlink(self.tmp + "-nowhere", os.path.join(d, "sid", "handoff-turn"))
        # a folder of this account's that it cannot list (0300, or 0000 as
        # AT-STATE-ROOT-08's old root) is opened for the walk and its mode put back: the link in
        # it is seen (a child could chmod it back and write through it), in Isolate.pm too
        pl_tree = "print join(\"\\n\", @{ Isolate::tree_problems($ARGV[0], [$ARGV[1]]) }), \"\\n\""
        for mode in (0o300, 0o000):
            with self.subTest(mode=oct(mode)):
                os.chmod(os.path.join(d, "sid"), mode)
                try:
                    why = ISO.tree_problems(d, [self.base])
                    self.assertTrue(any("is a link that resolves outside" in w for w in why), why)
                    self.assertTrue(any("is a link that resolves outside" in w
                                        for w in ISO.call_problems(dict(self.good), [self.base], trees=[d])))
                    self.assertEqual(stat.S_IMODE(os.stat(os.path.join(d, "sid")).st_mode), mode)
                    pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e",
                                         pl_tree, d, self.base], env=self.good, capture_output=True, timeout=30)
                    self.assertEqual(pl.returncode, 0, pl.stderr)
                    self.assertIn(b"is a link that resolves outside", pl.stdout)
                    self.assertEqual(stat.S_IMODE(os.stat(os.path.join(d, "sid")).st_mode), mode)
                finally:
                    os.chmod(os.path.join(d, "sid"), 0o700)
        self.assertTrue(any("is a link that resolves outside" in w for w in ISO.tree_problems(d, [self.base])))
        self.assertEqual(ISO.tree_problems(os.path.join(self.base, "gone"), [self.base]), [])

    def test_open_guarded(self):
        """The runners' own writes in a folder a child may write
        (a round's io files, setup writes, a stand-in's lock). open_guarded writes a file in
        allowed; refuses a link out at the last part or on the way, a hard link to a file outside
        and a path outside; a link inside allowed is written at its real path; new (O_EXCL)
        refuses anything at the name, a dangling link too, and creates nothing at its target."""
        out = tempfile.mkdtemp(prefix="iso-og-out-")
        try:
            victim = os.path.join(out, "settings.json")
            with open(victim, "w") as f:
                f.write(KEEP)
            w = os.path.join(self.base, "og")
            fd = ISO.open_guarded(os.path.join(w, "a", "f"), [self.base], "a test write")
            os.write(fd, b"x")
            os.close(fd)
            with open(os.path.join(w, "a", "f"), "rb") as f:
                self.assertEqual(f.read(), b"x")
            os.symlink(victim, os.path.join(w, "out"))
            os.symlink(out, os.path.join(w, "outdir"))
            os.link(victim, os.path.join(w, "hl"))
            for what, at, kw in (("a link out", "out", {}), ("a link out on the way", "outdir/settings.json", {}),
                                 ("a hard link to a file outside", "hl", {}), ("a link out, append", "out", {"append": True}),
                                 ("a link out, rw no truncate", "out", {"rw": True, "truncate": False})):
                with self.subTest(form=what):
                    with self.assertRaises(ISO.IsolationError):
                        ISO.open_guarded(os.path.join(w, at), [self.base], "a test write", **kw)
            with self.assertRaises(ISO.IsolationError):
                ISO.open_guarded(os.path.join(out, "new"), [self.base], "a test write")
            # new: anything at the name refuses it, and nothing is made at a dangling link's target
            os.symlink(os.path.join(out, "made"), os.path.join(w, "dangling"))
            with self.assertRaises((ISO.IsolationError, FileExistsError)):
                ISO.open_guarded(os.path.join(w, "dangling"), [self.base], "a test write", new=True)
            with self.assertRaises(FileExistsError):
                ISO.open_guarded(os.path.join(w, "a", "f"), [self.base], "a test write", new=True)
            self.assertFalse(os.path.lexists(os.path.join(out, "made")))
            # a link inside allowed: written at its real path
            os.symlink(os.path.join(w, "a", "f"), os.path.join(w, "in"))
            fd = ISO.open_guarded(os.path.join(w, "in"), [self.base], "a test write")
            os.write(fd, b"y")
            os.close(fd)
            with open(os.path.join(w, "a", "f"), "rb") as f:
                self.assertEqual(f.read(), b"y")
            # opened_problems: a handle on another file than the one at the path
            fd = os.open(os.path.join(w, "a", "f"), os.O_RDONLY)
            try:
                self.assertTrue(ISO.opened_problems(fd, os.path.join(w, "in2"), [self.base]))
            finally:
                os.close(fd)
            os.unlink(os.path.join(w, "hl"))
            with open(victim) as f:
                self.assertEqual(f.read(), KEEP)
            self.assertEqual(sorted(os.listdir(out)), ["settings.json"])
        finally:
            shutil.rmtree(out)

    def test_write_roots_and_the_real_home_rule(self):
        """The review: only HOME-class values were held to the work dirs, so a helper's
        log root in a real home (not its .claude), a GIT_DIR that is a real home and an argv --root
        in one passed. Now each write root (an env value, an argv --root, --out or --to) lies in
        allowed, and no other value, argv word or cwd names a path in a real home but the
        read-only checkout (Isolate.pm's root_problems: the same lists)."""
        out = self.tmp + "-outside"
        for h in ISO.REAL_HOMES:
            for why, e, argv in (("LOG_DIR in a real home", dict(self.good, CLAUDE_PLUGIN_OPTION_LOG_DIR=os.path.join(h, "wlog")), None),
                                 ("GIT_DIR a real home", dict(self.good, GIT_DIR=h), None),
                                 ("STORE_TEST_TRACE outside", dict(self.good, STORE_TEST_TRACE=os.path.join(out, "t")), None),
                                 ("TMPDIR in a real home", dict(self.good, TMPDIR=os.path.join(h, "t")), None),
                                 ("a value in a real home", dict(self.good, SOME_DIR=os.path.join(h, "x")), None),
                                 ("argv --root in a real home", self.good, ["/usr/bin/true", "--root", os.path.join(h, "hr")]),
                                 ("argv --out= outside", self.good, ["/usr/bin/true", "--out=" + os.path.join(out, "o")]),
                                 ("argv word in a real home", self.good, ["/usr/bin/true", os.path.join(h, "x")])):
                with self.subTest(home=h, form=why):
                    got = ISO.call_problems(e, [self.base]) + (ISO.argv_link_problems(argv, [self.base]) if argv else [])
                    self.assertTrue(any("the real home" in p or "lies outside the folders" in p for p in got), got)
                    if argv:
                        with ISO.guard({self.base}):
                            with self.assertRaises(ISO.IsolationError):
                                subprocess.run(argv, env=self.good)
            self.assertIsNotNone(ISO.in_real_home(os.path.join(h, "x", "..", "y")))
        # a write root in allowed, a value in this checkout and the read-only folders given pass
        self.assertEqual(ISO.call_problems(dict(self.good, CLAUDE_PLUGIN_OPTION_LOG_DIR=os.path.join(self.base, "w"),
                                                SOME_DIR=os.path.join(ISO.REPO_DEFAULT, "tools")), [self.base]), [])
        self.assertEqual(ISO.argv_link_problems(["/usr/bin/true", os.path.join(REPO, "tools"), "--root", os.path.join(self.base, "r")],
                                                [self.base]), [])
        for h in ISO.REAL_HOMES:   # the program run (argv[0]) is read, as PATH's folders are
            self.assertEqual(ISO.argv_link_problems([os.path.join(h, ".local", "opt", "python3"), "-V"], [self.base]), [])
        self.assertFalse(os.path.lexists(out))

    def test_write_roots_read_as_the_helper_reads_them(self):
        """Only an absolute write root was checked, and only
        `--[a-z]+=` flags, so a relative LOG_DIR, `--root=<relative>`, `--log-dir <relative>` and
        `--log-dir=<home>` passed, and the helper (util::clean_path) resolved them against its cwd
        into a real .claude. Now a write root is read as the helper reads it (child_path: `~` from
        the child's HOME, a relative one against its cwd, `..` by text) from every place the
        helper reads one (write_roots: env, every flag spelling, the settings file, the manifest
        default), and every link under it must resolve inside allowed."""
        out = self.tmp + "-outside"
        cwd = self.base
        for h in ISO.REAL_HOMES:
            rel = "../" * 40 + h.lstrip("/")
            for why, e, argv in (("LOG_DIR relative", dict(self.good, CLAUDE_PLUGIN_OPTION_LOG_DIR=rel + "/.claude/planted-root"), None),
                                 ("argv --root=<relative>", self.good, ["/usr/bin/true", "--root=" + rel + "/.claude/planted-root"]),
                                 ("argv --log-dir <relative>", self.good, ["/usr/bin/true", "--log-dir", rel + "/.claude/planted-root"]),
                                 ("argv --log-dir=<home>", self.good, ["/usr/bin/true", "--log-dir=" + h + "/planted-root"]),
                                 ("argv --disposable_root <home>", self.good, ["/usr/bin/true", "--disposable_root", h + "/planted-root"]),
                                 ("a relative argv word into the home", self.good, ["/usr/bin/true", rel + "/.claude/x"]),
                                 ("an argv word --x=<home>", self.good, ["/usr/bin/true", "--x=" + h + "/k"]),
                                 ("an env value a=b,<home>/k", dict(self.good, SOME="a=b," + h + "/k"), None),
                                 ("an env value \"<home>\"/x", dict(self.good, SOME='"' + h + '"/x'), None)):
                with self.subTest(home=h, form=why):
                    got = ISO.root_problems(e, [self.base], argv, cwd) + ISO.call_problems(e, [self.base], cwd)
                    self.assertTrue(got, why)
        # the settings file's options and a manifest's default are write roots too
        sh = os.path.join(self.base, "sh")
        os.makedirs(os.path.join(sh, ".claude"))
        with open(os.path.join(sh, ".claude", "settings.json"), "w") as f:
            f.write('{"pluginConfigs": {"x@m": {"options": {"log_dir": "%s/l"}}}}\n' % out)
        got = ISO.root_problems(dict(self.good, HOME=sh), [self.base], None, cwd)
        self.assertTrue(any("settings file" in p and "outside" in p for p in got), got)
        for h in ISO.REAL_HOMES:   # a file option is a path read or run: the real-home rule holds it
            with open(os.path.join(sh, ".claude", "settings.json"), "w") as f:
                f.write('{"pluginConfigs": {"x@m": {"options": {"queue_cmd": "%s/bin/q"}}}}\n' % h)
            got = ISO.root_problems(dict(self.good, HOME=sh), [self.base], None, cwd)
            self.assertTrue(any("queue_cmd" in p and "the real home" in p for p in got), got)
        with open(os.path.join(sh, ".claude", "settings.json"), "w") as f:
            f.write('{"pluginConfigs": {"x@m": {"options": {"queue_cmd": "%s"}}}}\n' % os.path.join(REPO, "tests", "fixtures", "bin", "queue-stub"))
        self.assertEqual(ISO.root_problems(dict(self.good, HOME=sh), [self.base], None, cwd), [])
        # a settings file that does not parse holds no roots for the helper (it takes nothing
        # from it), so it is not refused; one the helper's jsonc reads (bytes that are not UTF-8,
        # a lone surrogate escape) is read the same way here and in Isolate.pm, so its roots are
        # checked (before, the guard's strict decoder failed on them and passed the root unchecked)
        with open(os.path.join(sh, ".claude", "settings.json"), "w") as f:
            f.write("{ not json\n")
        self.assertEqual(ISO.root_problems(dict(self.good, HOME=sh), [self.base], None, cwd), [])
        pl_roots = ("my ($h, $c) = @ARGV; print join(\"\\n\", map { $_->[0] . '=' . ($_->[1] // '') } "
                    "Isolate::write_roots({ HOME => $h }, [], $c)), \"\\n\"")
        for name, body in (("Latin-1 bytes", b'{"pluginConfigs": {"x@m": {"options": {"log_dir": "' + out.encode() + b'/l\xe9"}}}}\n'),
                           ("a lone surrogate", b'{"pluginConfigs": {"x@m": {"options": {"log_dir": "' + out.encode() + b'/l\\ud800",'
                                                b' "handoff_root": "' + out.encode() + b'/h\\udc00\\\\ud800"}}}}\n')):
            with self.subTest(settings=name):
                with open(os.path.join(sh, ".claude", "settings.json"), "wb") as f:
                    f.write(body)
                got = ISO.root_problems(dict(self.good, HOME=sh), [self.base], None, cwd)
                self.assertTrue(any("settings file" in p and "log_dir" in p and "outside" in p for p in got), got)
                pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e", pl_roots,
                                     sh, cwd], env=self.good, capture_output=True, timeout=30)
                self.assertEqual(pl.returncode, 0, pl.stderr)
                self.assertIn(b"the settings file's x@m option log_dir=" + out.encode() + b"/l", pl.stdout)
                if name == "a lone surrogate":
                    # U+FFFD (EF BF BD) where jsonc puts it; an escaped backslash is no escape
                    self.assertIn(b"option handoff_root=" + out.encode() + b"/h\xef\xbf\xbd\\ud800", pl.stdout)
                    py = dict((w, v) for w, v, *_ in ISO.write_roots(dict(self.good, HOME=sh), None, cwd))
                    self.assertEqual(py["the settings file's x@m option handoff_root"], out + "/h\ufffd\\ud800")
        self.assertTrue(any("--to" in p for p in ISO.root_problems(dict(self.good, HOME=sh), [self.base], ["x", "--to", "../" * 12 + "out"], cwd)))
        mp = os.path.join(self.base, "mp")
        os.makedirs(os.path.join(mp, ".claude-plugin"))
        with open(os.path.join(mp, ".claude-plugin", "plugin.json"), "w") as f:
            f.write('{"userConfig": {"handoff_root": {"default": "%s/h"}}}\n' % out)
        got = ISO.root_problems(self.good, [self.base], [os.path.join(mp, "scripts", "x-store"), "status"], cwd)
        self.assertTrue(any("manifest" in p and "outside" in p for p in got), got)
        # a link under a write root that leaves allowed; call_problems' trees for a whole folder
        lg = os.path.join(self.base, "lg")
        os.makedirs(lg)
        os.symlink(out, os.path.join(lg, "sid1"))
        got = ISO.call_problems(dict(self.good, CLAUDE_PLUGIN_OPTION_LOG_DIR=lg), [self.base], cwd)
        self.assertTrue(any("under the write root" in p for p in got), got)
        self.assertTrue(any("in the work folders" in p for p in ISO.call_problems(self.good, [self.base], cwd, trees=[lg])))
        os.unlink(os.path.join(lg, "sid1"))
        # the case's own forms pass: a relative root inside allowed, `~` from its HOME
        self.assertEqual(ISO.root_problems(dict(self.good, CLAUDE_PLUGIN_OPTION_LOG_DIR="w/l", CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT="~/.claude/h"),
                                           [self.base], ["/usr/bin/true", "--root=r"], cwd), [])
        self.assertFalse(os.path.lexists(out))

    @unittest.skipIf(os.name == "nt", "POSIX spellings of a path")
    def test_a_relative_value_is_read_as_the_helper_reads_a_path(self):
        """Review: the real-home and real-config checks read an env value as a
        path only when it was absolute, so a relative TMPDIR or other value (and the launcher's
        STORE_RECORD_NOTE, which was no write root) got into a real .claude past the text check
        with a `/./` or `x/../` part, or from a cwd outside allowed such as /. Now every value is
        read as argv words are (word_forms with rel: against the call's cwd, its PATH-list parts
        too), STORE_RECORD_NOTE is a write root, and env() drops what that reading refuses."""
        out = self.tmp + "-outside"
        for h in ISO.REAL_HOMES:
            rel = "../" * 40 + h.lstrip("/")
            forms = {"into .claude": rel + "/.claude/p", "with /./": rel + "/./.claude/p", "with x/../": rel + "/x/../.claude/p",
                     "into the home": rel + "/p", "a PATH-list part": "a" + os.pathsep + rel + "/./.claude/p"}
            for cwd in (self.base, "/"):
                for k in ("STORE_RECORD_NOTE", "TMPDIR", "SOME"):
                    for why, v in forms.items():
                        with self.subTest(home=h, cwd=cwd, name=k, form=why):
                            self.assertTrue(ISO.call_problems(dict(self.good, **{k: v}), [self.base], cwd))
            with self.subTest(home=h, form="relative to /"):
                got = ISO.call_problems(dict(self.good, SOME=h.lstrip("/") + "/./.claude/x"), [self.base], "/")
                self.assertTrue(any("the real" in w for w in got), got)
            with self.subTest(home=h, form="env() from this process's cwd"):
                e = ISO.env(self.base, env=dict(os.environ, SOME_REL=rel + "/./x", SOME_CFG=rel + "/./.claude/y"))
                self.assertNotIn("SOME_REL", e)
                self.assertNotIn("SOME_CFG", e)
        got = ISO.call_problems(dict(self.good, STORE_RECORD_NOTE=os.path.join(out, "note")), [self.base], self.base)
        self.assertTrue(any("the write root STORE_RECORD_NOTE" in w and "outside" in w for w in got), got)
        # the cases' own forms pass: a relative note in the work folder, a zone name, relative pieces inside
        self.assertEqual(ISO.call_problems(dict(self.good, STORE_RECORD_NOTE="note", TZ="Etc/GMT-3", SOME="w/x" + os.pathsep + "y/z"),
                                           [self.base], self.base), [])
        self.assertFalse(os.path.lexists(out))

    def test_a_windows_junction_is_walked_as_a_link(self):
        """Review: CPython's os.lstat gives a Windows directory junction
        (IO_REPARSE_TAG_MOUNT_POINT) S_IFDIR and os.path.islink is False for it, so tree_problems
        walked a junction out of allowed as a folder and names_in counted a file's names through
        it. Here a link out stands in for a junction: lstat (mocked) gives it S_IFDIR and the
        reparse-point attribute, as Windows does. tree_problems reports it by its real path and
        does not walk it; names_in does not count through it, so a hard link to a file out there
        is refused."""
        out = tempfile.mkdtemp(prefix="iso-junc-out-")
        try:
            victim = os.path.join(out, "settings.json")
            with open(victim, "w") as f:
                f.write(KEEP)
            walk = os.path.join(self.base, "jw")
            os.makedirs(walk)
            j = os.path.join(walk, "j")
            os.symlink(out, j)
            hl = os.path.join(walk, "hl")
            os.link(victim, hl)
            real_lstat, real_rp, quiet = os.lstat, ISO.real_path, []

            class Junction:
                def __init__(self, st):
                    self.st_mode, self.st_dev, self.st_ino, self.st_nlink = stat.S_IFDIR | 0o755, st.st_dev, st.st_ino, 1
                    self.st_file_attributes = ISO.FILE_ATTRIBUTE_REPARSE_POINT

            def lstat(p, *a, **k):
                st = real_lstat(p, *a, **k)
                return Junction(st) if not quiet and os.fspath(p) == j else st

            def rp(p, cwd=None):    # the OS's own resolution, as os.path.realpath gives it on Windows
                quiet.append(1)
                try:
                    return real_rp(p, cwd)
                finally:
                    quiet.pop()
            st = real_lstat(hl)
            with mock.patch.object(ISO, "WINDOWS", True), mock.patch("os.lstat", lstat), mock.patch.object(ISO, "real_path", rp):
                self.assertTrue(ISO._is_link(j, os.lstat(j)))
                why = ISO.tree_problems(walk, [self.base])
                self.assertTrue(any(w.startswith(j + " is a link that resolves outside") for w in why), why)
                self.assertFalse(any(os.path.join(j, "settings.json") in w for w in why), why)
                got = ISO.hardlink_problems([(hl, (st.st_dev, st.st_ino), st.st_nlink)], [self.base])
                self.assertTrue(any("a name outside" in w for w in got), got)
            os.unlink(hl)
            os.unlink(j)
            with open(victim) as f:
                self.assertEqual(f.read(), KEEP)
        finally:
            shutil.rmtree(out)

    def test_a_second_name_that_goes_between_the_stat_and_the_count(self):
        """A helper call beside this one unlinks its own second name after the stat: the file is looked
        at again and passes. A name outside that stays is refused, whatever the number of looks."""
        d = tempfile.mkdtemp(prefix="iso-race-", dir=self.base)
        out = tempfile.mkdtemp(prefix="iso-race-out-")
        try:
            p, own = os.path.join(d, "copy.md"), os.path.join(d, "copy.md.tmp-1-abcd")
            with open(p, "w") as f:
                f.write(KEEP)
            os.link(p, own)
            st = os.lstat(p)
            multi = [(p, (st.st_dev, st.st_ino), st.st_nlink)]
            self.assertEqual(ISO.hardlink_problems(multi, [d]), [])
            os.unlink(own)
            self.assertEqual(ISO.hardlink_problems(multi, [d]), [])
            os.link(p, os.path.join(out, "x"))
            got = ISO.hardlink_problems(multi, [d])
            self.assertEqual(len(got), 1)
            self.assertIn("(2 names, 1 in them)", got[0])
        finally:
            shutil.rmtree(d)
            shutil.rmtree(out)

    @unittest.skipUnless(os.name == "nt", "a Windows directory junction")
    def test_a_real_junction_is_a_link(self):
        """The same with a real junction (_winapi.CreateJunction): tree_problems reports the
        junction to a folder outside, and a hard link to a file there has a name outside."""
        import _winapi
        out = tempfile.mkdtemp(prefix="iso-junc-out-")
        try:
            victim = os.path.join(out, "settings.json")
            with open(victim, "w") as f:
                f.write(KEEP)
            walk = os.path.join(self.base, "jw")
            os.makedirs(walk)
            j = os.path.join(walk, "j")
            _winapi.CreateJunction(out, j)
            hl = os.path.join(walk, "hl")
            os.link(victim, hl)
            try:
                self.assertTrue(ISO._is_link(j, os.lstat(j)))
                why = ISO.tree_problems(walk, [self.base])
                self.assertTrue(any("is a link that resolves outside" in w and os.path.basename(j) in w for w in why), why)
                st = os.lstat(hl)
                got = ISO.hardlink_problems([(hl, (st.st_dev, st.st_ino), st.st_nlink)], [self.base])
                self.assertTrue(any("a name outside" in w for w in got), got)
            finally:
                os.unlink(hl)
                os.rmdir(j)    # removes the junction alone, never its target
            with open(victim) as f:
                self.assertEqual(f.read(), KEEP)
        finally:
            shutil.rmtree(out)

    def test_the_lists_are_the_helpers_and_isolate_pms(self):
        """WRITE_ROOT_KEYS, WRITE_ROOT_FLAGS and OPTION_ROOT_KEYS are the helper's own tables
        (settings.pm: its dir and file keys, FLAG_ALIAS's names for them) and Isolate.pm's lists."""
        with open(os.path.join(REPO, "plugin", "helper", "lib", "settings.pm"), encoding="utf-8") as f:
            pm = f.read()
        keys = re.findall(r"^\s*\[(\w+)\s*=>\s*'dir'", pm, re.M)
        self.assertEqual(tuple(keys), ISO.OPTION_ROOT_KEYS)
        self.assertEqual(tuple(re.findall(r"^\s*\[(\w+)\s*=>\s*'file'", pm, re.M)), ISO.OPTION_READ_KEYS)
        alias = dict(re.findall(r"'([a-z-]+)' => '(\w+)'", pm.split("%FLAG_ALIAS = (", 1)[1].split(");", 1)[0]))
        for flag, key in alias.items():
            if key in keys:
                self.assertIn("--" + flag, ISO.WRITE_ROOT_FLAGS)
        with open(os.path.join(REPO, "tests", "helper", "Isolate.pm"), encoding="utf-8") as f:
            ip = f.read()
        self.assertEqual(tuple(re.search(r"our @OPTION_ROOT_KEYS = qw\(([^)]*)\)", ip).group(1).split()), ISO.OPTION_ROOT_KEYS)
        self.assertEqual(tuple(re.search(r"our @OPTION_READ_KEYS = qw\(([^)]*)\)", ip).group(1).split()), ISO.OPTION_READ_KEYS)
        for flag in ("--to", "--out", "--dir", "--git-dir", "--work-tree"):
            self.assertIn(flag, re.search(r"our @WRITE_ROOT_FLAGS = \((.*?)\);", ip, re.S).group(1))
        self.assertEqual(tuple(re.search(r"our @NO_EXEC = qw\(([^)]*)\)", ip).group(1).split()), ISO.NO_EXEC)
        m = re.search(r"our @WRITE_ROOT_KEYS = \(\(map \{ 'CLAUDE_PLUGIN_OPTION_' \. uc \} @OPTION_ROOT_KEYS\),\s*qw\(([^)]*)\)\);", ip)
        self.assertEqual(tuple("CLAUDE_PLUGIN_OPTION_" + k.upper() for k in ISO.OPTION_ROOT_KEYS) + tuple(m.group(1).split()),
                         ISO.WRITE_ROOT_KEYS)
        self.assertIn("STORE_RECORD_NOTE", ISO.WRITE_ROOT_KEYS)    # the launcher makes its file in test mode
        self.assertIn("STORE_TEST_ANSWER_OUT", ISO.WRITE_ROOT_KEYS)    # and the native helper this one

    def test_git_finds_no_repository_outside(self):
        """The review: a gitfile in allowed (`gitdir: <a repo outside>`) sent git's writes
        there. git_problems refuses a cwd whose repository (a gitfile, its commondir, a
        core.worktree or include.path) leads out of allowed; a repository inside passes; git's own
        search stops at allowed's top (git_ceiling)."""
        out = self.tmp + "-outside"
        gr, gw, ok = (os.path.join(self.base, n) for n in ("gr", "gw", "ok"))
        os.makedirs(gr)
        with open(os.path.join(gr, ".git"), "w") as f:
            f.write("gitdir: {}/repo/.git\n".format(out))
        os.makedirs(os.path.join(gw, ".git"))
        with open(os.path.join(gw, ".git", "config"), "w") as f:
            f.write("[core]\n\tworktree = {}/w\n".format(out))
        os.makedirs(os.path.join(ok, ".git"))
        os.makedirs(os.path.join(ok, "sub"))
        for why, d in (("a gitfile out", gr), ("core.worktree out", gw)):
            with self.subTest(form=why):
                got = ISO.call_problems(self.good, [self.base], cwd=d)
                self.assertTrue(any(p.startswith("git: ") for p in got), got)
        self.assertEqual(ISO.git_problems(os.path.join(ok, "sub"), [self.base]), [])
        # a broken gitfile naming a missing gitdir inside allowed (AT-GR-01's gitdir:
        # ../gone/...) passes on every host, in both twins: nothing outside can be made a
        # repository through it (on Git for Windows' noacl mounts every folder reads writable,
        # so the unmakable rule below never holds there)
        gb = os.path.join(self.base, "nest", "repo", "wt")
        os.makedirs(gb)
        with open(os.path.join(gb, ".git"), "w") as f:
            f.write("gitdir: ../gone/.git/worktrees/wt\n")
        self.assertEqual(ISO.git_problems(gb, [self.base]), [])
        pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e",
                             "print scalar(@{ Isolate::git_problems($ARGV[0], [$ARGV[1]]) }), qq(\\n)", gb, self.base],
                            env=self.good, capture_output=True, text=True, timeout=30)
        self.assertEqual((pl.returncode, pl.stdout), (0, "0\n"), pl.stderr)
        # a gitfile naming a folder this account cannot make (gitdir: /nonexistent/...) is no
        # repository; gr's gitfile (gitdir: <out>/repo/.git, a missing folder in a writable one
        # outside allowed) is refused, as the first subTest shows
        if not os.access("/", os.W_OK) and not os.path.lexists("/nonexistent"):
            gn = os.path.join(self.base, "gn")
            os.makedirs(gn)
            with open(os.path.join(gn, ".git"), "w") as f:
                f.write("gitdir: /nonexistent/.git/worktrees/wt\n")
            self.assertEqual(ISO.git_problems(gn, [self.base]), [])
        self.assertEqual(ISO.git_ceiling([self.base]), os.path.dirname(ISO.real_path(self.base)))
        self.assertFalse(os.path.lexists(out))

    def test_a_broken_gitfile_where_every_folder_reads_writable(self):
        """Git for Windows' noacl mounts read every folder as writable, so the unmakable rule never
        holds there: with it forced off (both twins), a gitfile naming a missing gitdir inside
        allowed (`gitdir: ../gone/...`) still passes and one naming /nonexistent/... is refused,
        and AT-GR-01, whose nested worktree steps run git in such a folder, names only the first
        kind (an absolute gitdir there stopped the case on the PC)."""
        gb, gn = os.path.join(self.base, "nest", "repo", "wt"), os.path.join(self.base, "gn")
        for d, t in ((gb, "../gone/.git/worktrees/wt"), (gn, "/nonexistent/.git/worktrees/wt")):
            os.makedirs(d)
            with open(os.path.join(d, ".git"), "w") as f:
                f.write("gitdir: {}\n".format(t))
        with mock.patch.object(ISO, "_unmakable", lambda p: False):
            self.assertEqual(ISO.git_problems(gb, [self.base]), [])
            self.assertTrue(ISO.git_problems(gn, [self.base]))
        code = ("no warnings qw(redefine once); *Isolate::_unmakable = sub { 0 };"
                " print scalar(@{ Isolate::git_problems($_, [$ARGV[2]]) }), qq(\\n) for @ARGV[0, 1]")
        pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e", code, gb, gn, self.base],
                            env=self.good, capture_output=True, text=True, timeout=30)
        self.assertEqual(pl.returncode, 0, pl.stderr)
        self.assertEqual(pl.stdout.split("\n")[0], "0", pl.stdout)
        self.assertNotEqual(pl.stdout.split("\n")[1], "0", pl.stdout)
        with open(os.path.join(REPO, "tests", "helper", "cases", "core", "AT-GR-01-gsd-five-sessions", "case.json"),
                  encoding="utf-8") as f:
            todo, dirs = [json.load(f)], []
        while todo:    # every string in the case file: a gitfile's text is a write step's
            x = todo.pop()
            if isinstance(x, dict):
                todo.extend(x.values())
            elif isinstance(x, list):
                todo.extend(x)
            elif isinstance(x, str):
                dirs.extend(re.findall(r"(?m)^gitdir:[ \t]*(.*?)[ \t\r]*$", x))
        self.assertTrue(dirs)
        for t in dirs:
            with self.subTest(gitdir=t):
                self.assertRegex(t, r"^\.\./[^/]")

    def test_env_moves_temp_roots_and_drops_home_values(self):
        """env(): a TMPDIR (TMP, TEMP) in a real home moves into base; another value that names a
        path in a real home goes, one in this checkout stays."""
        for h in ISO.REAL_HOMES:
            e = ISO.env(self.base, env=dict(os.environ, TMPDIR=os.path.join(h, "t"), SOME_DIR=os.path.join(h, "x"),
                                            IN_REPO=os.path.join(ISO.REPO_DEFAULT, "tools")))
            self.assertEqual(e["TMPDIR"], os.path.join(os.path.abspath(self.base), "tmp"))
            self.assertNotIn("SOME_DIR", e)
            self.assertIn("IN_REPO", e)

    def test_real_claude_paths_are_refused_in_argv(self):
        for c in ISO.CLAUDE_PATHS:
            with self.subTest(claude=c):
                self.assertNotEqual(ISO.argv_problems([c, "--version"], self.good), [])
                self.assertNotEqual(ISO.argv_problems(["/bin/sh", "-c", c + " -p hi"], self.good), [])
                self.assertEqual(ISO.argv_problems([c, "--version"], self.good, allow_real_claude=True), [])
        if os.name != "nt":    # a bare claude finds the stub first on the env's PATH
            self.assertEqual(ISO.argv_problems(["claude", "-p"], self.good), [])


@unittest.skipUnless(ISO.sandbox_kind(), "no OS write sandbox here")
class Sandbox(unittest.TestCase):
    """sandboxed(): a write outside its folders does not land; the guard with sandbox=True refuses
    a start that is not in it, or whose folders lie outside allowed."""

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="iso-sbx-")
        self.out = tempfile.mkdtemp(prefix="iso-sbx-out-")
        self.base = os.path.join(self.tmp, "iso")
        self.good = ISO.env(self.base)

    def tearDown(self):
        shutil.rmtree(self.tmp)
        shutil.rmtree(self.out)

    def test_writes_land_only_in_the_writable_folder(self):
        script = "printf x > \"$HOME/in\"; printf x > '{}/out'; printf '%s' $? > \"$HOME/rc\"".format(self.out)
        r = subprocess.run(ISO.sandboxed(["/bin/sh", "-c", script], [self.tmp]), env=self.good, capture_output=True, timeout=30)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(os.path.exists(os.path.join(self.good["HOME"], "in")))
        self.assertEqual(os.listdir(self.out), [])
        with open(os.path.join(self.good["HOME"], "rc")) as f:
            self.assertNotEqual(f.read(), "0")

    def test_no_hard_link_to_a_file_outside_from_inside(self):
        """A sandboxed child cannot make a hard link to a file outside its folders (macOS: link()
        is a write to its source; the stand-in lies in a second temp folder) and so cannot write
        through one either."""
        victim = os.path.join(self.out, "settings.json")
        with open(victim, "w") as f:
            f.write(KEEP)
        hl = os.path.join(self.tmp, "hl")
        r = subprocess.run(ISO.sandboxed(["/bin/ln", victim, hl], [self.tmp]), env=self.good, capture_output=True, timeout=30)
        self.assertNotEqual(r.returncode, 0, r.stderr)
        self.assertFalse(os.path.lexists(hl))
        with open(victim) as f:
            self.assertEqual(f.read(), KEEP)

    @unittest.skipUnless(sys.platform == "darwin", "the sandbox mark is macOS's (bwrap: --unshare-pid)")
    def test_a_child_that_leaves_its_session_is_reaped(self):
        """A sandboxed child that leaves its session (setsid, posix_spawn's setsid and
        setpgroup) outlives a kill by process group; reap_marked finds it by the sandbox's mark
        and kills it before it writes. A process outside the sandbox is never found."""
        stub = os.path.join(self.tmp, "mark")
        os.makedirs(stub)
        mark = ISO.sandbox_mark(stub)
        late = os.path.join(self.tmp, "late")
        code = ("import os, sys, time\n"
                "def later(n):\n"
                "    time.sleep(1.5)\n"
                "    open(os.path.join(sys.argv[1], n), 'w').write('late')\n"
                "if os.fork() == 0:\n"
                "    os.setsid(); later('setsid'); os._exit(0)\n"
                "for kw in ({'setsid': True}, {'setpgroup': 0}):\n"
                "    n = 'spawn-' + list(kw)[0]\n"
                "    os.posix_spawn(sys.executable, [sys.executable, '-c', 'import os,sys,time; time.sleep(1.5); "
                "open(sys.argv[1], \"w\").write(\"late\")', os.path.join(sys.argv[1], n)], dict(os.environ), **kw)\n")
        os.makedirs(late)
        with self.assertRaises(ISO.IsolationError):
            ISO.sandboxed(["/bin/sh"], [self.tmp], mark=(mark[0], mark[0] + "-x"))
        # no pipe for the survivors to hold open (run's wait would last as long as they do)
        r = subprocess.run(ISO.sandboxed(["/usr/bin/python3", "-I", "-c", code, late], [self.tmp], mark=mark), env=self.good,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30)
        self.assertEqual(r.returncode, 0)
        self.assertGreaterEqual(len(ISO.marked_pids(mark)), 3)
        self.assertGreaterEqual(ISO.reap_marked(mark), 3)
        self.assertEqual(ISO.marked_pids(mark), [])
        import time
        time.sleep(2)
        self.assertEqual(os.listdir(late), [])
        # this process and an unsandboxed child are never found
        p = subprocess.Popen(["/bin/sleep", "5"], env=self.good)
        try:
            self.assertNotIn(p.pid, ISO.marked_pids(mark))
        finally:
            p.kill()
            p.wait()

    @unittest.skipUnless(sys.platform == "darwin", "helper=True is sandbox-exec's (Isolate.pm sandbox_argv's helper profile)")
    def test_a_helper_run_runs_its_stubs_and_ps_and_writes_only_in_its_folder(self):
        """sandboxed(helper=True), the scenarios' and launcher cases' helper starts: a program in
        the writable folder runs (a round's stub), the set-uid /bin/ps runs (outside the sandbox,
        the one program that does), and a write outside the folder still does not land. Without
        helper the stub does not run (nothing runs from the writable folders but isolate's stubs)."""
        stub = os.path.join(self.tmp, "stub.sh")
        with open(stub, "w") as f:
            f.write("#!/bin/sh\nprintf ran > \"$1/ran\"\n/bin/ps -o lstart= -p $$ > \"$1/ps\"\n"
                    "printf x > '{}/out'\nexit 0\n".format(self.out))
        os.chmod(stub, 0o755)
        self.assertTrue(ISO.helper_in_sandbox())
        r = subprocess.run(ISO.sandboxed([stub, self.tmp], [self.tmp], helper=True), env=self.good, capture_output=True, timeout=30)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(os.path.exists(os.path.join(self.tmp, "ran")))
        with open(os.path.join(self.tmp, "ps")) as f:
            self.assertRegex(f.read(), r"\d{2}:\d{2}:\d{2}")
        self.assertEqual(os.listdir(self.out), [])
        os.remove(os.path.join(self.tmp, "ran"))
        r = subprocess.run(ISO.sandboxed([stub, self.tmp], [self.tmp]), env=self.good, capture_output=True, timeout=30)
        self.assertNotEqual(r.returncode, 0)
        self.assertFalse(os.path.exists(os.path.join(self.tmp, "ran")))

    def test_start_problems(self):
        """start_problems: the home rule of the scenarios' and launcher cases' starts (call_problems,
        word_config, argv_link_problems) with the trees of allowed when it starts outside a sandbox."""
        work = os.path.join(self.tmp, "w")
        os.makedirs(os.path.join(work, "home"))
        e = {"HOME": os.path.join(work, "home"), "PATH": "/usr/bin:/bin"}
        self.assertEqual(ISO.start_problems(e, ["log", "--sid", "x"], [work], work), [])
        stand = os.path.join(self.out, "home")
        os.makedirs(os.path.join(stand, ".claude"))
        self.assertTrue(any("HOME" in w for w in ISO.start_problems(dict(e, HOME=stand), [], [work], work)))
        self.assertTrue(ISO.start_problems(e, ["x", "--root", os.path.join(stand, ".claude")], [work], work))
        os.symlink(stand, os.path.join(work, "out"))
        self.assertEqual(ISO.start_problems(e, [], [work], work), [])
        self.assertTrue(any("in the work folders" in w for w in ISO.start_problems(e, [], [work], work, outside=True)))

    def test_a_real_home_is_never_writable(self):
        for h in ISO.REAL_HOMES:
            for w in (h, os.path.dirname(h), os.path.join(h, ".claude"), os.path.join(h, ".config", "x")):
                with self.subTest(writable=w):
                    with self.assertRaises(ISO.IsolationError):
                        ISO.sandboxed(["/bin/sh", "-c", "exit 0"], [w])

    def test_the_guard_wants_the_sandbox(self):
        with ISO.guard({self.tmp}, sandbox=True):
            with self.assertRaises(ISO.IsolationError) as cm:
                subprocess.run(["/bin/sh", "-c", "exit 0"], env=self.good)
            self.assertIn("OS write sandbox", str(cm.exception))
            with self.assertRaises(ISO.IsolationError) as cm:
                subprocess.run(ISO.sandboxed(["/bin/sh", "-c", "exit 0"], [self.out]), env=self.good)
            self.assertIn("outside the folders this test made", str(cm.exception))
            self.assertEqual(subprocess.run(ISO.sandboxed(["/bin/sh", "-c", "exit 0"], [self.tmp]), env=self.good).returncode, 0)

    def test_the_stub_mark_takes_data_only_and_no_launchd(self):
        """The stub's call mark was writable in full, so a sandboxed child
        could put a link to a real file in its place for a stub run outside the sandbox to append
        through; and nothing kept a child from having launchd or another app run code for it.
        Now the mark (made by env) takes data only, the stub never appends through a link, and
        the NO_EXEC programs do not run."""
        mark = ISO.stub_marker(self.base)
        script = "rm -f '{m}'; ln -s '{o}/x' '{m}'; printf '%s' $? > \"$HOME/rc\"".format(m=mark, o=self.out)
        subprocess.run(ISO.sandboxed(["/bin/sh", "-c", script], [self.tmp]), env=self.good, capture_output=True, timeout=30)
        self.assertTrue(os.path.isfile(mark) and not os.path.islink(mark))
        os.unlink(mark)
        os.symlink(os.path.join(self.out, "x"), mark)   # as if a child outside the sandbox had
        subprocess.run([os.path.join(ISO.stub_dir(self.base), "claude"), "-p"], env=self.good, capture_output=True, timeout=30)
        self.assertEqual(os.listdir(self.out), [])
        for p in ISO.NO_EXEC:
            if os.path.exists(p):
                with self.subTest(program=p):
                    r = subprocess.run(ISO.sandboxed([p, "--version"], [self.tmp]), env=self.good, capture_output=True, timeout=30)
                    self.assertNotEqual(r.returncode, 0)
                    self.assertRegex(r.stderr.decode("utf-8", "replace"), "Operation not permitted|Permission denied")

    def test_no_socket_no_exec_from_the_folder_stub_runs(self):
        """The review: the sandbox let a child ask the Docker daemon (a unix socket) to
        mount host folders, and run a copy of the real binary from its folder. Now a connect to
        a unix socket that listens outside the sandbox fails, a binary copied into the writable
        folder does not run, the stub claude still runs (exit 1, its line written) and its
        folder is read-only."""
        import socket
        sp = "s.sock"   # relative to self.out (the child's cwd too): a temp path can pass AF_UNIX's 104 bytes
        srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.addCleanup(srv.close)
        here = os.getcwd()
        os.chdir(self.out)
        try:
            srv.bind(sp)
        finally:
            os.chdir(here)
        srv.listen(1)
        code = ("import socket, sys\ns = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)\n"
                "try:\n    s.connect(sys.argv[1]); print('CONNECTED')\nexcept OSError as e:\n    print('REFUSED', e.errno)\n")
        r = subprocess.run(ISO.sandboxed([sys.executable, "-I", "-c", code, sp], [self.tmp]), env=self.good,
                           capture_output=True, timeout=30, cwd=self.out)
        self.assertIn(b"REFUSED", r.stdout, r.stdout + r.stderr)
        # the same connect outside the sandbox works (the control)
        r = subprocess.run([sys.executable, "-I", "-c", code, sp], env=self.good, capture_output=True, timeout=30, cwd=self.out)
        self.assertIn(b"CONNECTED", r.stdout, r.stdout + r.stderr)
        cp = os.path.join(self.tmp, "copied-true")
        shutil.copyfile("/usr/bin/true", cp)
        os.chmod(cp, 0o755)
        r = subprocess.run(ISO.sandboxed(["/bin/sh", "-c", '"$1"; printf "%s" "$?"', "sh", cp], [self.tmp]), env=self.good,
                           capture_output=True, timeout=30)
        self.assertNotEqual(r.stdout, b"0", r.stderr)
        if sys.platform == "darwin":
            stub = os.path.join(ISO.stub_dir(self.base), "claude")
            r = subprocess.run(ISO.sandboxed(["/bin/sh", "-c", 'claude -p hi; printf "%s" "$?"; printf x > "$0/new" || printf " RO"',
                                              ISO.stub_dir(self.base)], [self.tmp]), env=self.good, capture_output=True, timeout=30)
            self.assertEqual(r.stdout, b"1 RO", r.stderr)
            with open(ISO.stub_marker(self.base)) as f:
                self.assertIn("claude -p hi", f.read())
            self.assertTrue(os.path.isfile(stub))

    @unittest.skipUnless(sys.platform == "darwin", "lsopen and appleevent-send are sandbox-exec's")
    def test_no_launchservices_open_and_no_appleevent(self):
        """Review: the profile denied the open and osascript programs, not the
        requests they make, so a sandboxed child could call LSOpen* or send an AppleEvent itself
        (Terminal running a .command file, outside the sandbox, with the real HOME). Each profile
        (sandboxed, helper=True, the docker one, Isolate.pm sandbox_argv) now denies both. Shown
        with libsandbox's sandbox_check from inside the sandbox, so nothing is opened or sent."""
        code = ("import ctypes, os\nlib = ctypes.CDLL('/usr/lib/libsandbox.1.dylib')\n"
                "lib.sandbox_check.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int]\n"
                "print(*[lib.sandbox_check(os.getpid(), op, 0) for op in (b'lsopen', b'appleevent-send')])\n")
        argv = ["/usr/bin/python3", "-I", "-c", code]
        r = subprocess.run(argv, env=self.good, capture_output=True, timeout=30)
        self.assertEqual(r.stdout.split(), [b"0", b"0"], r.stderr)    # the control: outside, both allowed
        pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e",
                             r'my $d = shift; print join("\0", @{ Isolate::sandbox_argv([@ARGV], [$d]) })', "--", self.tmp] + argv,
                            env=dict(self.good, HOME=self.out, USERPROFILE=self.out), capture_output=True, timeout=30)
        # (Isolate.pm counts its own HOME a real home: here a temp folder outside the writable one)
        self.assertEqual(pl.returncode, 0, pl.stderr)
        for what, wrapped in (("sandboxed", ISO.sandboxed(argv, [self.tmp])), ("helper=True", ISO.sandboxed(argv, [self.tmp], helper=True)),
                              ("Isolate.pm sandbox_argv", pl.stdout.decode("utf-8").split("\0"))):
            with self.subTest(profile=what):
                r = subprocess.run(wrapped, env=self.good, capture_output=True, timeout=30)
                self.assertEqual(r.stdout.split(), [b"1", b"1"], r.stderr)
        if ISO.docker_socket_paths():
            got = ISO.sandboxed(["docker", "run", "--rm", "-i", "--network", "none", "img", "pwsh"], [self.tmp], docker=True)
            self.assertIn("(deny lsopen)", got[2])
            self.assertIn("(deny appleevent-send)", got[2])

    @unittest.skipUnless(sys.platform == "darwin", "the root-entry rule is sandbox-exec's (bwrap: a bind mount cannot be removed)")
    def test_the_writable_folder_itself_stays(self):
        """A child could empty its writable folder, remove it and put a
        link in its place, after which every check that reads the folder's path follows the link.
        Each profile (sandboxed, helper=True, Isolate.pm sandbox_argv) denies a write to each
        writable folder's own entry: its removal and a mode change are refused, while a write, a
        mkdir, a link, a rename and a removal below it still work."""
        w = os.path.join(self.tmp, "w")
        os.makedirs(w)
        script = ('W=$1; echo x > "$W/f" && mkdir "$W/d" && ln -s /etc "$W/l" && mv "$W/f" "$W/g" && unlink "$W/g" '
                  '&& rmdir "$W/d" && unlink "$W/l" && printf below-ok; rmdir "$W" 2>/dev/null && printf " RMDIR"; '
                  'chmod 700 "$W" 2>/dev/null && printf " CHMOD"; exit 0')
        argv = ["/bin/sh", "-c", script, "sh", w]
        pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e",
                             r'my $d = shift; print join("\0", @{ Isolate::sandbox_argv([@ARGV], [$d]) })', "--", w] + argv,
                            env=dict(self.good, HOME=self.out, USERPROFILE=self.out), capture_output=True, timeout=30)
        self.assertEqual(pl.returncode, 0, pl.stderr)
        for what, wrapped in (("sandboxed", ISO.sandboxed(argv, [w])), ("helper=True", ISO.sandboxed(argv, [w], helper=True)),
                              ("Isolate.pm sandbox_argv", pl.stdout.decode("utf-8").split("\0"))):
            with self.subTest(profile=what):
                os.makedirs(w, exist_ok=True)    # each profile starts from the folder as made
                os.chmod(w, 0o755)
                r = subprocess.run(wrapped, env=self.good, capture_output=True, timeout=30)
                self.assertEqual(r.stdout, b"below-ok", r.stderr)
                self.assertTrue(os.path.isdir(w) and not os.path.islink(w))
                self.assertEqual(stat.S_IMODE(os.stat(w).st_mode), 0o755)

    @unittest.skipUnless(sys.platform == "darwin", "the docker profile is made on macOS only")
    def test_the_docker_profile_takes_no_mount(self):
        """An allow-list of `docker run` options: the review's spellings (a value attached
        to -v, a combined short group -iv, --net host in two words) are refused with the rest."""
        base = ["docker", "run", "--rm", "-i", "--network", "none"]
        for argv in (["docker", "run", "--rm", "-i", "--network", "none", "-v", "/:/h", "img", "pwsh"],
                     ["docker", "run", "--rm", "--mount=type=bind,src=/,dst=/h", "--network", "none", "img"],
                     ["docker", "run", "--rm", "img", "pwsh"], ["docker", "exec", "c", "sh"], ["/bin/sh", "-c", "docker run x"],
                     ["docker", "run", "--network", "none", "--privileged", "img"],
                     base + ["-v/:/h", "img", "pwsh"], ["docker", "run", "--rm", "--network", "none", "-iv", "/:/h", "img"],
                     base + ["--net", "host", "img"], base + ["--network=host", "img"], base + ["--mount", "type=bind,src=/,dst=/h", "img"],
                     base + ["-e", "HOME", "img"], base + ["--volume=/:/h", "img"], base + ["-it", "-H", "tcp://x", "img"],
                     ["docker", "run", "--rm", "--network", "none"]):
            with self.subTest(argv=argv):
                with self.assertRaises(ISO.IsolationError):
                    ISO.sandboxed(argv, [self.tmp], docker=True)
        for argv in (base + ["img", "pwsh"], base + ["-t", "-e", "A=1", "--env=B=2", "-w", "/w", "--entrypoint", "pwsh",
                                                 "--platform=linux/arm64", "img", "-v", "x"], ["docker", "run", "-it", "--network=none", "img"]):
            with self.subTest(argv=argv):
                self.assertEqual(ISO.docker_run_problems(argv), [])
        if ISO.docker_socket_paths():
            got = ISO.sandboxed(["docker", "run", "--rm", "-i", "--network", "none", "img", "pwsh"], [self.tmp], docker=True)
            self.assertIn("unix-socket", got[2])

    @unittest.skipUnless(sys.platform == "darwin", "the tty rule is the macOS profile's")
    def test_no_ioctl_on_a_terminal(self):
        """A sandboxed child with the user's terminal could push input into
        the user's shell (TIOCSTI). The profile denies TIOCSTI on a terminal (EPERM, the sandbox's
        answer; outside it the kernel answers for a terminal that is not the caller's controlling
        one, EACCES here); shown on a pty of this test's own, whose input queue alone it could
        reach."""
        import pty
        m, sl = pty.openpty()
        self.addCleanup(os.close, m)
        self.addCleanup(os.close, sl)
        code = ("import fcntl, os, sys, termios\nfd = os.open(sys.argv[1], os.O_RDWR | os.O_NOCTTY)\nos.write(fd, b'out')\n"
                "try:\n    fcntl.ioctl(fd, termios.TIOCSTI, b'Z'); print('IOCTL-OK')\nexcept OSError as e:\n    print('DENIED', e.errno)\n")
        r = subprocess.run(ISO.sandboxed([sys.executable, "-I", "-c", code, os.ttyname(sl)], [self.tmp]), env=self.good,
                           capture_output=True, timeout=30, stdin=subprocess.DEVNULL)
        self.assertIn(b"DENIED 1", r.stdout, r.stdout + r.stderr)
        r = subprocess.run([sys.executable, "-I", "-c", code, os.ttyname(sl)], env=self.good, capture_output=True, timeout=30,
                           stdin=subprocess.DEVNULL)
        self.assertNotIn(b"DENIED 1\n", r.stdout, r.stdout + r.stderr)


@unittest.skipIf(os.name == "nt", "a symlink in place of a folder")
class PinnedRoots(unittest.TestCase):
    """A writable root itself swapped for a link. A pinned root
    (pin_root: its identity when the runner made it) that is no longer that folder fails every
    check given it, a path in it or a folder above it, in both twins (isolate.py and Isolate.pm);
    its real path in those checks stays the pinned one; an unrelated pin is never read."""

    def setUp(self):
        self.tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-pin-"))
        self.root = os.path.join(self.tmp, "root")
        os.makedirs(os.path.join(self.root, "home"))
        self.out = os.path.join(self.tmp, "out")
        os.makedirs(os.path.join(self.out, "home"))

    def tearDown(self):
        ISO.unpin_root(self.root)
        if os.path.islink(self.root):
            os.unlink(self.root)
        shutil.rmtree(self.tmp)

    def swap(self):
        shutil.rmtree(self.root)
        os.symlink(self.out, self.root)

    def test_a_swapped_root_fails_every_check(self):
        r = self.root
        e = {"HOME": os.path.join(r, "home"), "PATH": "/usr/bin:/bin"}
        before = sorted(os.listdir(self.out))
        with ISO.pinned(r):
            self.assertEqual(ISO.path_problems(os.path.join(r, "x"), [r]), [])
            self.assertEqual(ISO.tree_problems(r, [r]), [])
            self.assertEqual(ISO.start_problems(e, [], [r], r, outside=True), [])
            self.swap()
            pat = "the work folder {} this run made is now a link".format(r)
            for what, why in (("path_problems", ISO.path_problems(os.path.join(r, "x"), [r])),
                              ("path_problems over a folder above it", ISO.path_problems(os.path.join(r, "x"), [self.tmp])),
                              ("tree_problems", ISO.tree_problems(r, [r])),
                              ("call_problems", ISO.call_problems(e, [r], r)),
                              ("start_problems", ISO.start_problems(e, [], [r], r, outside=True))):
                with self.subTest(what):
                    self.assertTrue(any(pat in w for w in why), why)
            # the pinned real path, not the link's target, is the root's real path
            self.assertNotIn(self.out, ISO._base_forms([r]))
            with self.assertRaises(ISO.IsolationError):
                os.close(ISO.open_guarded(os.path.join(r, "f"), [r]))
            if ISO.sandbox_kind():
                with self.assertRaisesRegex(ISO.IsolationError, "is a link"):
                    ISO.sandboxed(["/bin/sh"], [r])
            # an unrelated folder's check does not read this pin
            self.assertEqual(ISO.pin_problems([os.path.join(self.out, "home")]), [])
        self.assertEqual(sorted(os.listdir(self.out)), before)
        self.assertEqual(ISO.pin_problems([r]), [])    # unpinned when the block ended

    def test_another_folder_in_its_place_and_no_folder(self):
        r = self.root
        ISO.pin_root(r)
        shutil.rmtree(r)
        os.makedirs(r)
        self.assertTrue(any("is now another folder" in w for w in ISO.pin_problems([r])))
        shutil.rmtree(r)
        self.assertTrue(any("is now gone" in w for w in ISO.pin_problems([os.path.join(r, "x")])))
        with open(r, "w") as f:
            f.write("x")
        self.assertTrue(any("is now no folder" in w for w in ISO.pin_problems([r])))
        os.unlink(r)

    def test_pin_root_takes_a_real_folder_only(self):
        os.symlink(self.out, os.path.join(self.tmp, "ln"))
        with open(os.path.join(self.tmp, "file"), "w") as f:
            f.write("x")
        for p in (os.path.join(self.tmp, "ln"), os.path.join(self.tmp, "file"), os.path.join(self.tmp, "none"), "rel"):
            with self.subTest(p):
                with self.assertRaises(ISO.IsolationError):
                    ISO.pin_root(p)

    def test_the_perl_twin(self):
        """Isolate.pm pin_root and pin_problems: the same rule, read through path_problems,
        tree_problems, problems and sandbox_argv."""
        code = r'''
my ($r, $out) = @ARGV;
my @o;
Isolate::pin_root($r);
push @o, 'before:' . scalar(@{ Isolate::path_problems("$r/x", [$r]) }) . scalar(@{ Isolate::tree_problems($r, [$r]) });
require File::Path;
File::Path::remove_tree($r);
symlink($out, $r) or die "symlink: $!";
push @o, 'path:' . join('|', @{ Isolate::path_problems("$r/x", [$r]) });
push @o, 'tree:' . join('|', @{ Isolate::tree_problems($r, [$r]) });
push @o, 'start:' . join('|', @{ Isolate::problems({ HOME => "$r/home" }, [$r], ['/bin/sh'], $r, trees => [$r]) });
push @o, 'sandbox:' . (!Isolate::sandbox_kind() ? 'none' : eval { Isolate::sandbox_argv(['/bin/sh'], [$r]); 1 } ? 'ok' : ($@ =~ s/\s+\z//r));
Isolate::unpin_root($r);
push @o, 'unpinned:' . scalar(@{ Isolate::pin_problems($r) });
print map { "$_\n" } @o;
'''
        h = os.path.join(self.tmp, "h")
        os.makedirs(h)
        pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e", code, self.root, self.out],
                            env=dict(os.environ, HOME=h, USERPROFILE=h), capture_output=True, timeout=60)
        self.assertEqual(pl.returncode, 0, pl.stderr)
        lines = dict(l.split(":", 1) for l in pl.stdout.decode("utf-8").splitlines())
        self.assertEqual(lines["before"], "00")
        pat = "the work folder {} this run made is now a link".format(self.root)
        for k in ("path", "tree", "start"):
            with self.subTest(k):
                self.assertIn(pat, lines[k])
        if lines["sandbox"] != "none":
            self.assertIn("is a link", lines["sandbox"])
        self.assertEqual(lines["unpinned"], "0")


@unittest.skipIf(os.name == "nt", "the forms are POSIX paths")
class WorkBase(unittest.TestCase):
    """BT-02: a folder a runner makes its own work folders in (run.pl
    --repo-tmp, helper-replay --fixtures-tmp) may lie in the user's home outside the checkout
    and is then named like the read-only checkout, so work_base_problems refuses every form that
    would open the real-home rule, in both twins. Modelled in a child process whose HOME is a
    stand-in home (each twin counts the HOME it loads with a real home), never this account's."""

    CODE_PY = textwrap.dedent(r'''
        import json, sys
        sys.path.insert(0, sys.argv[1])
        import isolate as I
        print(json.dumps({p: I.work_base_problems(p) for p in sys.argv[2:]}))
    ''')
    CODE_PL = r'''
        require JSON::PP;
        print JSON::PP->new->canonical->encode({ map { ($_ => Isolate::work_base_problems($_)) } @ARGV }), "\n";
    '''

    def setUp(self):
        self.tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-base-"))
        self.h = os.path.join(self.tmp, "home")
        for d in (".claude", os.path.join(".claude", "sub"), "rt", "rt2", "sub"):
            os.makedirs(os.path.join(self.h, d))
        os.symlink(os.path.join(self.h, "rt2"), os.path.join(self.tmp, "ln"))
        os.symlink(os.path.join(self.h, ".claude"), os.path.join(self.tmp, "lnc"))
        # the OS takes a `..` after a link from the link's target
        os.symlink(os.path.join(self.h, ".claude", "sub"), os.path.join(self.tmp, "lncs"))
        os.makedirs(os.path.join(self.tmp, "out"))
        os.symlink(os.path.join(self.h, "sub"), os.path.join(self.tmp, "out", "lnh"))
        os.symlink(os.path.join(self.tmp, "loop"), os.path.join(self.tmp, "loop"))
        with open(os.path.join(self.tmp, "file"), "w") as f:
            f.write("x")

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def twins(self, forms):
        env = dict(os.environ, HOME=self.h, USERPROFILE=self.h)
        py = subprocess.run([sys.executable, "-I", "-B", "-c", self.CODE_PY, LIB] + forms, env=env, capture_output=True, timeout=60)
        self.assertEqual(py.returncode, 0, py.stderr)
        pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e", self.CODE_PL] + forms,
                            env=env, capture_output=True, timeout=60)
        self.assertEqual(pl.returncode, 0, pl.stderr)
        import json
        return (("isolate.py", json.loads(py.stdout)), ("Isolate.pm", json.loads(pl.stdout)))

    def test_forms(self):
        h, t = self.h, self.tmp
        want = {
            os.path.join(h, "rt"): None,                              # BT-02's outer tmp/, the kit's w/rt
            os.path.join(h, "new", "deep"): None,                     # not made yet
            os.path.join(t, "lnhome-not-made", "x"): None,
            h: "is a real home",
            os.path.join(h, "rt", ".."): "is a real home",            # `..` by text
            os.path.join(h, ".claude", "rt"): "lies in the real",
            os.path.join(h, ".config", "rt"): "lies in the real",    # .config not made: by text
            os.path.join(t, "lnc", "rt"): "lies in the real",         # a link on the way into .claude
            t: "holds the real home",
            "/": "holds the real home",
            "//": "holds the real home",
            os.path.join(t, "lncs", "..", "rt"): "lies in the real",  # X/lnk/../rt: <home>/.claude/rt to the OS
            os.path.join(t, "out", "lnh", ".."): "is a real home",    # X/lnk/..: the home itself to the OS
            os.path.join(t, "loop", "x"): "does not resolve",
            os.path.join(t, "ln"): "is a link",
            os.path.join(t, "file"): "is not a folder",
            "rel": "is not an absolute path",
        }
        if NOCASE:
            want[h.swapcase()] = "is a real home"                     # the same folder by identity
            want[t.swapcase()] = "holds the real home"
        dots = [p for p in want if p.startswith("/") and any(x in (".", "..") for x in p.split("/"))]
        self.assertEqual(len(dots), 3)
        for twin, got in self.twins(sorted(want)):
            for p, w in sorted(want.items()):
                with self.subTest(twin=twin, form=p):
                    if w is None:
                        self.assertEqual(got[p], [], got[p])
                    else:
                        self.assertTrue(any(w in x for x in got[p]), got[p])
                    if p in dots:     # refused as written too: the runner makes it at that path
                        self.assertIn("{} has a . or .. part".format(p), got[p])
        self.assertFalse(os.path.exists(os.path.join(h, ".config")))
        self.assertFalse(os.path.exists(os.path.join(h, "new")))


@unittest.skipIf(os.name == "nt", "the profile is faked with POSIX folders; a real Windows run reads its own")
class WindowsProfile(unittest.TestCase):
    """Inside a Windows kit step HOME and USERPROFILE name the
    step's stand-in home (runkit's isolated_env), so the user's profile is a real home only when
    the rule reads it elsewhere: from the OS (isolate.py _windows_profile, Isolate.pm
    win_profiles) or from ISOLATE_REAL_PROFILE, which isolated_env passes on. Windows is faked
    (isolate.WINDOWS, a stand-in _windows_profile; for Isolate.pm a stand-in /proc/registry,
    getpwuid and Cygwin path calls); the folders are POSIX temp folders, never this account's."""

    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="iso-winprof-"))
        self.prof = os.path.join(self.d, "Users", "owner")
        self.standin = os.path.join(self.d, "winkit", "w", "iso", "home")
        self.work = os.path.join(self.d, "winkit", "w", "t")
        for p in (os.path.join(self.prof, ".claude"), os.path.join(self.standin, ".claude"), self.work):
            os.makedirs(p)
        with open(os.path.join(self.prof, ".claude", "settings.json"), "w") as f:
            f.write(KEEP)

    def tearDown(self):
        with open(os.path.join(self.prof, ".claude", "settings.json")) as f:
            self.assertEqual(f.read(), KEEP)
        shutil.rmtree(self.d)

    def homes(self, profile, passed=None):
        env = {"HOME": self.standin, "USERPROFILE": self.standin}
        with mock.patch.object(ISO, "WINDOWS", True), mock.patch.object(ISO, "_windows_profile", return_value=profile), \
                mock.patch.dict(os.environ, env):
            os.environ.pop(ISO.REAL_PROFILE_KEY, None)
            if passed:
                os.environ[ISO.REAL_PROFILE_KEY] = passed
            return ISO._real_homes()

    def test_the_profile_windows_keeps_is_a_real_home(self):
        homes = self.homes(self.prof)
        self.assertIn(self.prof, homes)
        self.assertIn(self.standin, homes)
        with mock.patch.object(ISO, "WINDOWS", True), mock.patch.object(ISO, "_windows_profile", return_value=self.prof), \
                mock.patch.dict(os.environ, {"HOME": self.standin, "USERPROFILE": self.standin}):
            self.assertEqual(ISO._account_home(), self.prof)    # not USERPROFILE: the stand-in
            self.assertEqual(ISO.account_home(), self.prof)

    def test_a_passed_profile_is_a_real_home(self):
        """No answer from the OS: ISOLATE_REAL_PROFILE (runkit's isolated_env) still adds it."""
        self.assertNotIn(self.prof, self.homes(None))
        self.assertIn(self.prof, self.homes(None, passed=self.prof))

    def test_no_windows_reader_here(self):
        """Off Windows the OS reader finds neither ctypes.WinDLL nor winreg: None, no error."""
        self.assertIsNone(ISO._windows_profile())

    STANDIN_ENV = {"HOME": "/stand/in", "USERPROFILE": "C:\\winkit\\w\\iso\\home"}

    def fake_winreg(self, value, calls, fail=False):
        import types
        reg = types.ModuleType("winreg")
        reg.HKEY_CURRENT_USER = object()

        class Key:
            def __enter__(self):
                return self

            def __exit__(self, *a):
                return False

        def open_key(root, sub):
            calls.append(("OpenKey", root is reg.HKEY_CURRENT_USER, sub))
            if fail:
                raise OSError("no such key")
            return Key()

        def query(key, name):
            calls.append(("QueryValueEx", name))
            return (value, 2)
        reg.OpenKey, reg.QueryValueEx = open_key, query
        return reg

    def test_reader_registry_fallback(self):
        """_windows_profile's own code with Windows faked: the token route fails (a ctypes.WinDLL
        that raises), so it reads HKCU's Volatile Environment USERPROFILE through winreg (a fake
        module); HOME and USERPROFILE name the stand-in and change nothing."""
        import ctypes
        for value, fail, want in (("C:\\Users\\owner", False, "C:\\Users\\owner"), ("", False, None), ("x", True, None)):
            calls = []
            with mock.patch.dict(sys.modules, {"winreg": self.fake_winreg(value, calls, fail)}), \
                    mock.patch.object(ctypes, "WinDLL", side_effect=OSError("no kernel32 here"), create=True), \
                    mock.patch.dict(os.environ, self.STANDIN_ENV):
                with self.subTest(value=value, fail=fail):
                    self.assertEqual(ISO._windows_profile(), want)
                    self.assertEqual(calls[0], ("OpenKey", True, "Volatile Environment"))
                    if not fail:
                        self.assertEqual(calls[1], ("QueryValueEx", "USERPROFILE"))

    def test_reader_token_profile(self):
        """_windows_profile's own code with Windows faked: a fake ctypes.WinDLL whose
        GetUserProfileDirectoryW fills the buffer for the token OpenProcessToken gave (TOKEN_QUERY)
        answers first; the token is closed; winreg is not read (it cannot be imported here).
        When GetUserProfileDirectoryW fails, the registry answers (None with no winreg)."""
        import ctypes
        try:
            from ctypes import wintypes  # noqa: F401
        except (ImportError, ValueError) as e:
            self.skipTest("ctypes.wintypes does not load here: {}".format(e))
        prof = "C:\\Users\\via token"
        calls = []

        class Fn:
            def __init__(self, name, impl):
                self.name, self.impl, self.argtypes, self.restype = name, impl, None, None

            def __call__(self, *a):
                calls.append(self.name)
                return self.impl(*a)

        def make(ok):
            def gup(tok, buf, n):
                if not ok:
                    return 0
                src = ctypes.create_unicode_buffer(prof)
                ctypes.memmove(buf, src, ctypes.sizeof(src))
                return 1

            class DLL:
                def __init__(self, name, use_last_error=False):
                    self.GetCurrentProcess = Fn("GetCurrentProcess", lambda: 1)
                    self.CloseHandle = Fn("CloseHandle", lambda h: 1)
                    self.OpenProcessToken = Fn("OpenProcessToken", lambda h, acc, ptok: calls.append(("access", acc)) or 1)
                    self.GetUserProfileDirectoryW = Fn("GetUserProfileDirectoryW", gup)
            return DLL
        for ok, want in ((True, prof), (False, None)):
            del calls[:]
            with mock.patch.object(ctypes, "WinDLL", make(ok), create=True), mock.patch.dict(sys.modules, {"winreg": None}), \
                    mock.patch.dict(os.environ, self.STANDIN_ENV):
                with self.subTest(ok=ok):
                    self.assertEqual(ISO._windows_profile(), want)
                    self.assertIn(("access", 0x0008), calls)
                    self.assertIn("GetUserProfileDirectoryW", calls)
                    self.assertIn("CloseHandle", calls)

    def test_the_rule_refuses_the_profile(self):
        """With the profile a real home, a write root, a value and an argv word in it are refused
        for a step whose HOME is the stand-in; env() keeps ISOLATE_REAL_PROFILE, moves an
        APPDATA in the profile into its fake home and drops another value there."""
        homes = self.homes(self.prof)
        ids = {i: h for h in homes for i in [ISO._id(h)] if i}
        cfg = {i: os.path.join(h, c) for h in homes for c in (".claude", ".config") for i in [ISO._id(os.path.join(h, c))] if i}
        allowed = [self.work]
        child = os.path.join(self.work, "child-home")    # a step's own child home (the stand-in is a real home there)
        os.makedirs(child)
        e = {"HOME": child, "USERPROFILE": child, "PATH": "/usr/bin:/bin", ISO.REAL_PROFILE_KEY: self.prof}
        with mock.patch.object(ISO, "REAL_HOMES", homes), mock.patch.object(ISO, "_REAL_IDS", ids), \
                mock.patch.object(ISO, "_CFG_IDS", cfg):
            self.assertEqual(ISO.in_real_home(os.path.join(self.prof, "x")), self.prof)
            self.assertEqual(ISO.call_problems(e, allowed), [])     # the passed name itself is read by isolate alone
            for k, v in (("CLAUDE_PLUGIN_OPTION_LOG_DIR", os.path.join(self.prof, "logs")),
                         ("SOME_DIR", os.path.join(self.prof, "x")),
                         ("CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", os.path.join(self.prof, ".claude", "handoffs"))):
                why = ISO.call_problems(dict(e, **{k: v}), allowed)
                self.assertTrue(any(self.prof in w for w in why), (k, why))
            why = ISO.root_problems(e, allowed, ["/usr/bin/perl", os.path.join(self.prof, "x")])
            self.assertTrue(any("real home" in w for w in why), why)
            base = os.path.join(self.work, "iso")
            got = ISO.env(base, env={"PATH": "/usr/bin:/bin", "HOME": self.prof, "USERPROFILE": self.prof,
                                     "APPDATA": os.path.join(self.prof, "AppData", "Roaming"),
                                     "OneDrive": os.path.join(self.prof, "OneDrive"), ISO.REAL_PROFILE_KEY: self.prof})
            self.assertEqual(got[ISO.REAL_PROFILE_KEY], self.prof)
            self.assertEqual(got["APPDATA"], os.path.join(ISO.fake_home(base), "AppData", "Roaming"))
            self.assertNotIn("OneDrive", got)


@unittest.skipIf(os.name == "nt", "the Perl twin is faked as MSYS with stand-in Cygwin path calls")
class WindowsProfilePerl(unittest.TestCase):
    """Isolate.pm's half of that finding, faked as MSYS ($Isolate::WINDOWS, a stand-in $REGISTRY,
    getpwuid and Cygwin::win_to_posix_path): its real homes keep the profile from HKCU's
    Volatile Environment, from the ProfileList entry of getpwuid's SID and from
    ISOLATE_REAL_PROFILE, never from HOME, which names the stand-in; and problems then refuses a
    write root, a value and an argv word in the profile."""

    CODE = r'''
        use strict; use warnings;
        my ($d, $mode) = @ARGV;
        BEGIN { no warnings 'once'; *CORE::GLOBAL::getpwuid = sub { return ('owner', 'x', 1000, 1000, '', '', 'U-PC\\owner,S-1-5-21-11-22-33-1001', $ENV{HOME}, '/bin/bash') } }
        require Isolate;
        no warnings qw(redefine once);
        # C:\Users\owner -> $d/Users/owner; C:\winkit -> $d/winkit (the stand-in mount table)
        *Cygwin::win_to_posix_path = sub { my ($p) = @_; $p =~ s{\\}{/}g; return $p =~ m{\A[Cc]:(/.*)\z}s ? "$d$1" : undef };
        *Cygwin::posix_to_win_path = sub { my ($p) = @_; return undef unless index($p, "$d/") == 0; (my $w = 'C:' . substr($p, length $d)) =~ s{/}{\\}g; return $w };
        $Isolate::WINDOWS = 1;
        $Isolate::REGISTRY = "$d/registry";
        @Isolate::REAL_HOMES = (); %Isolate::REAL_IDS = (); %Isolate::CFG_IDS = (); %Isolate::CLAUDE_IDS = (); @Isolate::CLAUDE_PATHS = ();
        Isolate::_init();
        print "home $_\n" for @Isolate::REAL_HOMES;
        my $work = "$d/winkit/w/t";
        # a step's own child home (the stand-in, its HOME as it loaded, is a real home there)
        my %e = (HOME => "$work/child-home", USERPROFILE => 'C:\\winkit\\w\\t\\child-home', PATH => '/usr/bin:/bin', ISOLATE_REAL_PROFILE => 'C:\\Users\\owner');
        print "clean ", scalar(@{ Isolate::problems({ %e }, [$work], undef, $work) }), "\n";
        # a write root anywhere outside the work dirs is refused (the profile too); the rest by the real-home rule
        for my $t (['logdir', { CLAUDE_PLUGIN_OPTION_LOG_DIR => "$d/Users/owner/.claude/logs" }, undef, qr/lies in the real \S+\.claude/],
                   ['value', { SOME_DIR => "$d/Users/owner/x" }, undef, qr/real home/],
                   ['drive-value', { SOME_DIR => 'C:\\Users\\owner\\x' }, undef, qr/real home/],
                   ['argv', {}, ['/usr/bin/perl', "$d/Users/owner/x"], qr/real home/]) {
            my $why = Isolate::problems({ %e, %{ $t->[1] } }, [$work], $t->[2], $work);
            print "refused $t->[0] ", (grep { $_ =~ $t->[3] } @$why) ? 1 : 0, "\n";
        }
    '''

    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="iso-winprof-pl-"))
        for p in (("Users", "owner", ".claude"), ("Users", "owner2"), ("winkit", "w", "iso", "home", ".claude"), ("winkit", "w", "t", "child-home")):
            os.makedirs(os.path.join(self.d, *p))

    def tearDown(self):
        shutil.rmtree(self.d)

    def reg(self, key, value):
        p = os.path.join(self.d, "registry", *key.split("/"))
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "wb") as f:
            f.write(value.encode("utf-8") + b"\0")

    def run_pl(self, passed=None, extra=None):
        env = dict(os.environ, HOME=os.path.join(self.d, "winkit", "w", "iso", "home"), USERPROFILE="C:\\winkit\\w\\iso\\home")
        env.pop("ISOLATE_REAL_PROFILE", None)
        for k in [k for k in env if k.upper() == "SYSTEMDRIVE"]:
            del env[k]
        env.update(extra or {})
        if passed:
            env["ISOLATE_REAL_PROFILE"] = passed
        r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-e", self.CODE, self.d], env=env,
                           capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, r.stderr)
        return r.stdout.splitlines()

    def test_volatile_environment(self):
        self.reg("HKEY_CURRENT_USER/Volatile Environment/USERPROFILE", "C:\\Users\\owner")
        out = self.run_pl()
        self.assertIn("home " + os.path.join(self.d, "Users", "owner"), out)
        self.assertIn("home " + os.path.join(self.d, "winkit", "w", "iso", "home"), out)
        self.assertIn("clean 0", out)
        for t in ("logdir", "value", "drive-value", "argv"):
            self.assertIn("refused {} 1".format(t), out)

    def test_profile_list_by_sid(self):
        self.reg("HKEY_LOCAL_MACHINE/SOFTWARE/Microsoft/Windows NT/CurrentVersion/ProfileList/S-1-5-21-11-22-33-1001/ProfileImagePath",
                 "C:\\Users\\owner2")
        self.assertIn("home " + os.path.join(self.d, "Users", "owner2"), self.run_pl())

    def test_profile_list_variable_by_name_in_any_case(self):
        """ProfileImagePath's %SystemDrive% is expanded from SYSTEMDRIVE too: a kit step's env
        comes from Python's os.environ, whose names are upper case on Windows."""
        self.reg("HKEY_LOCAL_MACHINE/SOFTWARE/Microsoft/Windows NT/CurrentVersion/ProfileList/S-1-5-21-11-22-33-1001/ProfileImagePath",
                 "%SystemDrive%\\Users\\owner2")
        self.assertNotIn("home " + os.path.join(self.d, "Users", "owner2"), self.run_pl())
        self.assertIn("home " + os.path.join(self.d, "Users", "owner2"), self.run_pl(extra={"SYSTEMDRIVE": "C:"}))

    def test_passed_profile(self):
        out = self.run_pl()
        self.assertNotIn("home " + os.path.join(self.d, "Users", "owner"), out)
        self.assertIn("refused value 0", out)       # no reader answered: the rule cannot know the profile
        out = self.run_pl(passed="C:\\Users\\owner")
        self.assertIn("home " + os.path.join(self.d, "Users", "owner"), out)
        self.assertIn("refused value 1", out)


class MsysForms(unittest.TestCase):
    """A Git Bash child's /c/... and /tmp/... forms. isolate.py read
    /c/winkit/w/t/x as the rooted \\c\\winkit\\w\\t\\x (C:\\c\\winkit\\...), outside the step's
    folders, and a real home in that form as no home at all. Now child_path and word_forms read
    /x/... as X:/... and /tmp as the child's usertemp mount (its TMP, else TEMP); Isolate.pm's
    child_path reads both into the one spelling its mount table gives (msys_canon). Both twins
    name the same Windows folder for each form (faked: isolate.WINDOWS with ntpath, and stand-in
    Cygwin path calls for Isolate.pm with the same mount table)."""

    TMP = "C:\\winkit\\w\\t"
    FORMS = ["/c/winkit/w/t/case/rec", "/tmp/case/rec", "C:/winkit/w/t/case/rec", "C:\\winkit\\w\\t\\case\\rec", "/tmp",
             "/d/data/x", "/c", "~/x", "rec/x", "../other", "/c/winkit/w/t/case/../rec2", "/tmp/case/./a//b"]
    CODE_PL = r'''
        use strict; use warnings;
        require Isolate;
        no warnings qw(redefine once);
        # the PC's mount table: C:/winkit/w/t on /tmp, drives on /x
        *Cygwin::win_to_posix_path = sub { my ($p) = @_; $p =~ s{\\}{/}g;
            return '/tmp' . ($1 // '') if $p =~ m{\A[Cc]:/winkit/w/t(/.*)?\z}s;
            return '/' . lc($1) . ($2 // '') if $p =~ m{\A([A-Za-z]):(/.*)?\z}s; return undef };
        *Cygwin::posix_to_win_path = sub { my ($p) = @_; my $w;
            if ($p =~ m{\A/tmp(/.*)?\z}s) { $w = 'C:/winkit/w/t' . ($1 // '') }
            elsif ($p =~ m{\A/([a-z])(/.*)?\z}s) { $w = uc($1) . ':' . ($2 // '/') }
            else { $w = 'C:/Program Files/Git' . $p }
            $w =~ s{/}{\\}g; return $w };
        $Isolate::WINDOWS = 1;
        my %env = (HOME => '/c/winkit/w/t/case/home');
        for my $v (@ARGV) {
            my $p = Isolate::child_path($v, \%env, '/tmp/case');
            print defined $p ? lc(Cygwin::posix_to_win_path($p)) : 'undef', "\n";
        }
    '''

    def py(self, v, e=None):
        import ntpath
        with mock.patch.object(ISO, "WINDOWS", True), mock.patch("os.path", ntpath):
            return ISO.child_path(v, {"TMP": self.TMP, "HOME": "/c/winkit/w/t/case/home"} if e is None else e,
                                  self.TMP + "\\case")

    def test_python_reads_both_forms(self):
        want = "c:\\winkit\\w\\t\\case\\rec"
        for v in ("/c/winkit/w/t/case/rec", "/tmp/case/rec", "C:/winkit/w/t/case/rec"):
            self.assertEqual(self.py(v), want, v)
        self.assertEqual(self.py("/tmp"), "c:\\winkit\\w\\t")
        self.assertEqual(self.py("/tmp/x", {"TEMP": "D:\\t"}), "d:\\t\\x")            # TEMP when there is no TMP
        self.assertIsNone(self.py("/tmp/x", {}))                                        # no mount to read: no path (refused)
        self.assertIsNone(self.py("/tmp/x", {"TMP": "/tmp"}))                           # an MSYS TMP names no mount
        self.assertEqual(self.py("~/x"), "c:\\winkit\\w\\t\\case\\home\\x")             # an MSYS HOME
        self.assertEqual(ISO.msys_path("/c"), "C:/")
        self.assertIsNone(ISO.msys_path("/usr/bin"))
        self.assertIsNone(ISO.msys_path("//server/share"))

    def windows_rule(self):
        """isolate.py's rule on a faked Windows: ntpath, `\\` and `;`, the user's profile and the
        stand-in as real homes, and real_path as text (no folder here is a Windows one)."""
        import contextlib, ntpath
        st = contextlib.ExitStack()
        for p in (mock.patch.object(ISO, "WINDOWS", True), mock.patch("os.path", ntpath), mock.patch("os.sep", "\\"),
                  mock.patch("os.pathsep", ";"),
                  mock.patch.object(ISO, "REAL_HOMES", ("c:\\users\\owner", "c:\\winkit\\w\\iso\\home")),
                  mock.patch.object(ISO, "_REAL_IDS", {}), mock.patch.object(ISO, "_CFG_IDS", {}),
                  mock.patch.object(ISO, "real_path",
                                    lambda p, cwd=None: ntpath.normcase(ntpath.normpath(p)) if isinstance(p, str) and ntpath.isabs(p) else None)):
            st.enter_context(p)
        return st

    def test_write_flag_spellings_as_getopt_reads_them(self):
        """The helper's Getopt::Long (skills::cli::opts: no bundling, the default prefixes --, -
        and +) reads -root X, +root=X and -to X as --root and --to: both twins see each as a write
        root, with its spelling in the reason; a word that is no write flag (-rooty, a lone -) is
        none. Both twins also read -apply and +apply as ending a prune dry run, whose --root alone
        is read, not written (HT-PR-04)."""
        argvs = [["x", "-root", "/opt/a"], ["x", "+root=/opt/b"], ["x", "-to", "/opt/c"], ["x", "--log-dir=/opt/d"],
                 ["x", "-rooty", "/opt/e"], ["x", "-", "/opt/f"]]
        want = [[("the argv -root", "/opt/a")], [("the argv +root", "/opt/b")], [("the argv -to", "/opt/c")],
                [("the argv --log-dir", "/opt/d")], [], []]
        home = tempfile.mkdtemp(prefix="iso-spell-")
        try:
            got = [[(w, v) for w, v, *_ in ISO.write_roots({"HOME": home}, a, home) if w.startswith("the argv")] for a in argvs]
            self.assertEqual(got, want)
            prunes = [["x", "prune", "-apply", "--plan", "0", "--root", "/opt/g"], ["x", "prune", "+apply", "--root", "/opt/h"],
                      ["x", "prune", "--root", "/opt/i"], ["x", "/p/helper/main.pl", "prune", "--root=/opt/j"],
                      ["x", "prune", "--apply=1", "--root=/opt/k"], ["x", "measure", "--root", "/opt/l"]]
            got = [[(w, v) + tuple(k) for w, v, *k in ISO.write_roots({"HOME": home}, a, home) if w.startswith("the argv")]
                   for a in prunes]
            self.assertEqual(got, [[("the argv --root", "/opt/g")], [("the argv --root", "/opt/h")],
                                   [("the argv --root", "/opt/i", "read")], [("the argv --root", "/opt/j", "read")],
                                   [("the argv --root", "/opt/k")], [("the argv --root", "/opt/l")]])
            # helper-replay's form: the words after the helper's command (sub_at 0)
            got = [[(w, v) + tuple(k) for w, v, *k in ISO.write_roots({"HOME": home}, a[1:], home, sub_at=0)
                    if w.startswith("the argv")] for a in prunes[:3]]
            self.assertEqual(got, [[("the argv --root", "/opt/g")], [("the argv --root", "/opt/h")],
                                   [("the argv --root", "/opt/i", "read")]])
            # only --root is read in a dry run: its other write flags stay write roots
            got = [(w, v) + tuple(k) for w, v, *k in ISO.write_roots(
                {"HOME": home}, ["x", "prune", "--root", "/opt/m", "--to", "/opt/n", "--log-dir=/opt/o"], home)
                if w.startswith("the argv")]
            self.assertEqual(got, [("the argv --root", "/opt/m", "read"), ("the argv --to", "/opt/n"),
                                   ("the argv --log-dir", "/opt/o")])
            self.assertEqual(ISO.argv_link_problems(["prune", "--root", "/opt/i"], [home], home=home, cwd=home, sub_at=0), [])
            self.assertTrue(any("--to /opt/n" in w for w in
                                ISO.argv_link_problems(["prune", "--root", "/opt/i", "--to", "/opt/n"], [home], home=home, cwd=home, sub_at=0)))
            self.assertTrue(any("--root /opt/i" in w for w in
                                ISO.argv_link_problems(["prune", "--apply", "--root", "/opt/i"], [home], home=home, cwd=home, sub_at=0)))
            code = r'''
                use strict; use warnings; require Isolate;
                my ($h, @a) = @ARGV;
                for my $w (@a) {
                    my @r = grep { $_->[0] =~ /\Athe argv / } Isolate::write_roots({ HOME => $h }, [split / /, $w], $h);
                    print join(';', map { "$_->[0]=$_->[1]" . ($_->[2] ? ' read' : '') } @r), "\n";
                }
            '''
            perl_argvs = [" ".join(a) for a in argvs] + ["x prune -apply --plan 0 --root /opt/g", "x prune +apply --root /opt/h",
                                                         "x prune --root /opt/i", "x prune --root /opt/m --to /opt/n --log-dir=/opt/o"]
            r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-e", code, home] + perl_argvs,
                               capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(r.stdout.splitlines(),
                             [";".join("{}={}".format(w, v) for w, v in x) for x in want]
                             + ["the argv --root=/opt/g", "the argv --root=/opt/h", "the argv --root=/opt/i read",
                                "the argv --root=/opt/m read;the argv --to=/opt/n;the argv --log-dir=/opt/o"])
        finally:
            shutil.rmtree(home, ignore_errors=True)

    def test_python_write_root_in_both_forms(self):
        """record-test-build-hook's STORE_RECORD_DIR in Git Bash's /c/ form
        (and the /tmp mount form) was refused as `read as \\c\\winkit\\...`, outside the step's
        folders. Through root_problems on a faked Windows both forms now lie in them; one in the
        the user's real .claude in the /c/ form is refused, read as the folder it names; a /tmp form
        with no TMP or TEMP in the child's env is refused, naming why."""
        allowed = [self.TMP + "\\lc"]
        e = {"HOME": self.TMP + "\\lc\\home", "USERPROFILE": self.TMP + "\\lc\\home", "TMP": self.TMP, "PATH": "C:\\Windows"}
        with self.windows_rule():
            for v in ("/c/winkit/w/t/lc/rec", "/tmp/lc/rec", "C:/winkit/w/t/lc/rec"):
                self.assertEqual(ISO.root_problems(dict(e, STORE_RECORD_DIR=v), allowed, None, allowed[0]), [], v)
            why = ISO.root_problems(dict(e, STORE_RECORD_DIR="/c/Users/owner/.claude/x"), allowed, None, allowed[0])
            self.assertIn("the write root STORE_RECORD_DIR /c/Users/owner/.claude/x, read as c:\\users\\owner\\.claude\\x "
                          "lies outside the folders this test made", why)
            why = ISO.root_problems(dict(e, SOME="--log=/c/Users/owner/x"), allowed, None, allowed[0])
            self.assertTrue(any(w.startswith("SOME c:\\users\\owner\\x lies in the real home c:\\users\\owner") for w in why), why)
            self.assertEqual(ISO.root_problems(dict(e, SOME="/tmp/lc/x"), allowed, None, allowed[0]), [])
            no_tmp = {k: v for k, v in e.items() if k != "TMP"}
            self.assertEqual(ISO.root_problems(dict(no_tmp, STORE_RECORD_DIR="/tmp/lc/rec"), allowed, None, None),
                             ["the write root STORE_RECORD_DIR /tmp/lc/rec has no path to check here "
                              "(a /tmp form with no TMP or TEMP to read its mount from)"])

    # Isolate.pm faked as MSYS with a mount table where $d/tmp is C:\winkit\w\t (the /tmp mount)
    # and /x/... is X:\...: a write root given in one spelling of the work dir and the value in
    # the other, both ways (_root_forms compares the roots in msys_canon's spelling too)
    CODE_CANON = r'''
        use strict; use warnings;
        my ($d) = @ARGV;
        require Isolate;
        no warnings qw(redefine once);
        *Cygwin::win_to_posix_path = sub { my ($p) = @_; $p =~ s{\\}{/}g;
            return "$d/tmp" . ($1 // '') if $p =~ m{\A[Cc]:/winkit/w/t(/.*)?\z}s;
            return '/' . lc($1) . ($2 // '') if $p =~ m{\A([A-Za-z]):(/.*)?\z}s; return undef };
        *Cygwin::posix_to_win_path = sub { my ($p) = @_; my $w;
            if (index($p, "$d/tmp") == 0) { $w = 'C:/winkit/w/t' . substr($p, length("$d/tmp")) }
            elsif ($p =~ m{\A/([a-z])(/.*)?\z}s) { $w = uc($1) . ':' . ($2 // '/') }
            else { return undef }
            $w =~ s{/}{\\}g; return $w };
        $Isolate::WINDOWS = 1;
        for my $t (['mount-root drive-value', ["$d/tmp/case"], '/c/winkit/w/t/case/rec'],
                   ['drive-root mount-value', ['/c/winkit/w/t/case'], "$d/tmp/case/rec"],
                   ['drive-root drive-value', ['/c/winkit/w/t/case'], '/c/winkit/w/t/case/rec'],
                   ['mount-root outside', ["$d/tmp/case"], '/c/winkit/w/x/rec'],
                   ['drive-root outside', ['/c/winkit/w/t/case'], "$d/tmp/other/rec"]) {
            my ($what, $roots, $v) = @$t;
            my $why = Isolate::problems({ HOME => "$d/tmp/case/home", USERPROFILE => 'C:\\winkit\\w\\t\\case\\home',
                                          PATH => '/usr/bin:/bin', STORE_RECORD_DIR => $v }, $roots, undef, "$d/tmp/case");
            my @w = grep { /STORE_RECORD_DIR/ } @$why;
            print "$what\t", (@w ? 'refused' : 'accepted'), (@w ? " @w" : ''), "\n";
        }
    '''

    def test_perl_write_root_in_both_spellings(self):
        d = os.path.realpath(tempfile.mkdtemp(prefix="iso-canon-"))
        try:
            os.makedirs(os.path.join(d, "tmp", "case", "home"))
            r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-e", self.CODE_CANON, d],
                               capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 0, r.stderr)
            got = dict(ln.split("\t", 1) for ln in r.stdout.splitlines())
            for k in ("mount-root drive-value", "drive-root mount-value", "drive-root drive-value"):
                self.assertEqual(got.get(k), "accepted", r.stdout)
            self.assertRegex(got.get("mount-root outside", ""), r"^refused .*STORE_RECORD_DIR /c/winkit/w/x/rec lies outside this run's work dirs")
            self.assertRegex(got.get("drive-root outside", ""), r"^refused .*lies outside this run's work dirs")
        finally:
            shutil.rmtree(d)

    def test_python_word_forms(self):
        """word_forms reads a /c/ form, in a PATH-like list or after `=`, as the folder it names
        (C:\\Users\\owner\\.claude\\x); a rooted \\c\\x stays the native path it is."""
        import ntpath
        with mock.patch.object(ISO, "WINDOWS", True), mock.patch("os.path", ntpath):
            forms = ISO.word_forms("a:/c/Users/owner/.claude/x", {"TMP": self.TMP}, None, True)
            self.assertIn("c:\\users\\owner\\.claude\\x", forms)
            self.assertIn("c:\\users\\owner\\.claude\\x", ISO.word_forms("--log-dir=/c/Users/owner/.claude/x", {}, None))
            self.assertEqual(ISO.word_forms("\\c\\x", {}, None), ["\\c\\x"] if ntpath.isabs("\\c\\x") else [])

    def test_twins_agree(self):
        r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-e", self.CODE_PL] + self.FORMS,
                           capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, r.stderr)
        pl = r.stdout.splitlines()
        self.assertEqual(len(pl), len(self.FORMS), r.stdout)
        for v, p in zip(self.FORMS, pl):
            with self.subTest(form=v):
                self.assertEqual(p, self.py(v))
        self.assertEqual(pl[0], "c:\\winkit\\w\\t\\case\\rec")
        self.assertEqual(pl[0], pl[1])

    # Git Bash's root-mount forms: any other absolute POSIX path, under the folder Git for
    # Windows is installed in (here C:\Program Files\Git, as on the PC)
    ROOT_MOUNT = ["/usr/bin/x", "/etc/x", "/home/x/../y"]

    def test_twins_differ_on_root_mount_forms(self):
        """Review: the twins name different folders for a root-mount form, by design
        (msys_path's and msys_canon's docstrings). Isolate.pm (MSYS Perl) reads it through its
        mount table into the Git install folder; isolate.py (a native Python, which has no mount
        table) as the rooted path on the current drive, as a native child reads it. Neither is a
        real home unless Git is installed in the user's profile (a per-user install): pinned here
        so a change to either reading shows."""
        r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-e", self.CODE_PL] + self.ROOT_MOUNT,
                           capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, r.stderr)
        pl = r.stdout.splitlines()
        self.assertEqual(pl, ["c:\\program files\\git\\usr\\bin\\x", "c:\\program files\\git\\etc\\x", "c:\\program files\\git\\home\\y"])
        self.assertIsNone(ISO.msys_path("/usr/bin/x", {"TMP": self.TMP}))
        for v, want in zip(self.ROOT_MOUNT, ("\\usr\\bin\\x", "\\etc\\x", "\\home\\y")):
            with self.subTest(form=v):
                # rooted on the current drive: \usr\bin\x, or c:\usr\bin\x where ntpath.isabs
                # takes no rooted path for absolute (Python 3.13 and later)
                self.assertIn(self.py(v), (want, "c:" + want))


@unittest.skipIf(os.name == "nt", "the Perl twin is faked as MSYS with stand-in Cygwin path calls")
class XsByteSafe(unittest.TestCase):
    """Git for Windows' Cygwin path calls end perl with "Out of memory!" (no eval catches it) when
    given a UTF8-flagged string, plain ASCII included: the runner died at the first case with a
    non-ASCII cwd, argv or settings path. Isolate.pm's posix_of and win_of hand the calls bytes
    only, and ASCII only (the leading ASCII folders of a non-ASCII path), and give characters back
    for characters. Faked as MSYS with stand-in calls that abort as the PC's did, on a flagged
    string and on a non-ASCII byte, over a mount table where $d is C:\\w. The shapes: drive and
    mount forms in bytes, Latin-1 characters and wide characters; a UNC path (one whose host or
    share is not ASCII has no POSIX spelling here, so the guard refuses it); a rooted \\x, left as
    it is; a mount whose target holds non-ASCII text (C:\\m is /m\u00e9nt, /temp a profile's
    Temp), whose answer comes back as characters with the tail; and the PC's own, a drive-form
    non-ASCII root jsonc decodes from settings.json."""

    CODE = r'''
        use strict; use warnings;
        use POSIX ();
        my ($d) = @ARGV;
        require Isolate;
        no warnings qw(redefine once);
        sub xs_abort { for my $x (@_) { next unless defined $x; if (utf8::is_utf8($x) || $x =~ /[^\x00-\x7f]/) { print STDERR "Out of memory!\n"; POSIX::_exit(1) } } }
        *Cygwin::win_to_posix_path = sub { xs_abort(@_); my ($p) = @_; $p =~ s{\\}{/}g;
            return $d . ($1 // '') if $p =~ m{\A[Cc]:/w(/.*)?\z}s;
            return "/m\xc3\xa9nt" . ($1 // '') if $p =~ m{\A[Cc]:/m(/.*)?\z}s;
            return '/' . lc($1) . ($2 // '/') if $p =~ m{\A([A-Za-z]):(/.*)?\z}s;
            return $p if $p =~ m{\A//[^/]+/[^/]+}s; return undef };
        *Cygwin::posix_to_win_path = sub { xs_abort(@_); my ($p) = @_; my $w;
            if (index($p, $d) == 0) { $w = 'C:/w' . substr($p, length $d) }
            elsif ($p =~ m{\A/temp(/.*)?\z}s) { $w = "C:/Users/Jos\xc3\xa9/AppData/Local/Temp" . ($1 // '') }
            elsif ($p =~ m{\A/([a-z])(/.*)?\z}s) { $w = uc($1) . ':' . ($2 // '/') }
            elsif ($p =~ m{\A//}) { $w = $p }
            else { $w = 'C:/Program Files/Git' . $p }
            $w =~ s{/}{\\}g; return $w };
        $Isolate::WINDOWS = 1;
        sub chars { my ($s) = @_; utf8::upgrade($s); return $s }
        sub check { my ($what, $got, $want) = @_;
            my $ok = defined $got && $got eq $want && utf8::is_utf8($got) == utf8::is_utf8($want);
            my $g = defined $got ? $got : 'undef'; utf8::encode($g) if utf8::is_utf8($g);
            print "$what\t", ($ok ? 'ok' : "got $g"), "\n" }
        check('posix_of flagged non-ASCII', Isolate::posix_of(chars("C:/w/r\x{eb}po")), chars("$d/r\x{eb}po"));
        check('posix_of flagged backslashes', Isolate::posix_of(chars("C:\\w\\r\x{eb}po\\x")), chars("$d/r\x{eb}po/x"));
        check('posix_of flagged ASCII', Isolate::posix_of(chars('C:/w/repo')), "$d/repo");
        check('posix_of bytes non-ASCII', Isolate::posix_of("C:\\w\\r\xc3\xabpo"), "$d/r\xc3\xabpo");
        check('posix_of drive root', Isolate::posix_of(chars("D:\\r\x{eb}po")), chars("/d/r\x{eb}po"));
        check('posix_of wide characters', Isolate::posix_of(chars("C:\\w\\\x{414}\x{43e}\x{43a}\\x")), chars("$d/\x{414}\x{43e}\x{43a}/x"));
        check('posix_of UNC non-ASCII', Isolate::posix_of(chars("\\\\host\\share\\r\x{eb}po")), chars("//host/share/r\x{eb}po"));
        my $u = Isolate::posix_of(chars("\\\\host\\sh\x{e4}re\\x"));
        print "posix_of UNC non-ASCII share\t", (defined $u ? "got a form" : 'ok'), "\n";    # no POSIX spelling: refused
        check('posix_of rooted backslash', Isolate::posix_of(chars("\\r\x{eb}po")), chars("\\r\x{eb}po"));
        check('win_of UNC non-ASCII', Isolate::win_of(chars("//host/share/r\x{eb}po")), chars("\\\\host\\share\\r\x{eb}po"));
        check('win_of flagged non-ASCII', Isolate::win_of(chars("$d/r\x{eb}po/x")), chars("C:\\w\\r\x{eb}po\\x"));
        check('win_of flagged mount form', Isolate::win_of(chars("/tmp/x/r\x{eb}po")), chars("C:\\Program Files\\Git\\tmp\\x\\r\x{eb}po"));
        check('win_of flagged ASCII', Isolate::win_of(chars('/c/x')), 'C:\\x');
        # a mount whose target holds non-ASCII text (the call answers in UTF-8 bytes): the answer
        # and the kept tail come back as characters for a flagged input
        check('win_of non-ASCII mount target', Isolate::win_of(chars("/temp/x/r\x{eb}po")),
              chars("C:\\Users\\Jos\x{e9}\\AppData\\Local\\Temp\\x\\r\x{eb}po"));
        check('posix_of non-ASCII mount target', Isolate::posix_of(chars("C:\\m\\r\x{eb}po")), chars("/m\x{e9}nt/r\x{eb}po"));
        check('child_path', Isolate::child_path('.planning/STATE.md', { HOME => "$d/home" }, chars("$d/r\x{eb}po")),
              chars("$d/r\x{eb}po/.planning/STATE.md"));
        my $why = Isolate::problems({ HOME => "$d/home", USERPROFILE => 'C:\\w\\home', PATH => '/usr/bin:/bin' }, [$d], undef, $d);
        print "problems\t", (@$why ? join('; ', @$why) : 'ok'), "\n";
        # the PC's own shape: a drive-form non-ASCII root that jsonc decodes from settings.json
        $why = Isolate::problems({ HOME => "$d/home2", USERPROFILE => 'C:\\w\\home2', PATH => '/usr/bin:/bin' }, [$d], undef, $d);
        print "problems drive-form root\t", (@$why ? join('; ', @$why) : 'ok'), "\n";
    '''

    def test_flagged_and_non_ascii_paths(self):
        d = os.path.realpath(tempfile.mkdtemp(prefix="iso-xs-"))
        try:
            os.makedirs(os.path.join(d, "home", ".claude"))
            os.makedirs(os.path.join(d, "home2", ".claude"))
            os.makedirs(os.path.join(d, "r\u00e4ume"))
            with open(os.path.join(d, "home", ".claude", "settings.json"), "w", encoding="utf-8") as f:
                f.write('{"pluginConfigs": {"x@m": {"options": {"handoff_root": "%s/r\u00e4ume/h"}}}}\n' % d)
            with open(os.path.join(d, "home2", ".claude", "settings.json"), "w", encoding="utf-8") as f:
                f.write('{"pluginConfigs": {"x@m": {"options": {"handoff_root": "C:\\\\w\\\\r\u00e4ume\\\\h"}}}}\n')
            r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-e", self.CODE, d],
                               capture_output=True, text=True, timeout=60)
            self.assertNotIn("Out of memory!", r.stderr)
            self.assertEqual(r.returncode, 0, r.stderr)
            got = dict(ln.split("\t", 1) for ln in r.stdout.splitlines())
            self.assertEqual(len(got), 18, r.stdout)
            for k, v in got.items():
                with self.subTest(check=k):
                    self.assertEqual(v, "ok")
        finally:
            shutil.rmtree(d)


@unittest.skipIf(os.name == "nt", "the Perl twin is faked as MSYS with stand-in Cygwin path calls")
class SeamDriveRoots(unittest.TestCase):
    """A drive-form store root (handoff_root, disposable_root, --root) under the helper's test
    drive stand-in: Isolate.pm read C:\\x as this host's /c/x and refused a step whose helper
    reads it as $TMP/cyg/c/x (STORE_TEST_CYGDRIVE). It now reads it so (seam_root) only for the
    Perl helper of a marked test stage in test mode, and for the store roots alone; every other
    seam (STORE_TEST_OS, STORE_TEST_NO_CYGWIN) leaves the host's reading, which refuses a root
    outside the work dirs. So does prune's --root, which the helper reads through abs_path, not
    root_form, and every root of the watch and report subcommands (and of a call with no
    subcommand word): they start the watcher's context with the settings text as it is and write
    there (C:\\x under Git Bash's perl is the real drive), though their refusal check reads it
    through the stand-in. A bare launcher word is the file exec starts from the child's PATH, not
    one in the cwd: a marked stage's scripts folder as the cwd, with an unmarked launcher first
    on PATH, was read as the marked one, though the helper that runs has test mode off and reads
    C:\\x as the real drive. Faked as MSYS: $t is C:\\t, any other drive /x/..."""

    CODE = r'''
        use strict; use warnings;
        my ($t) = @ARGV;
        require Isolate;
        no warnings qw(redefine once);
        *Cygwin::win_to_posix_path = sub { my ($p) = @_; $p =~ s{\\}{/}g;
            return $t . ($1 // '') if $p =~ m{\A[Cc]:/t(/.*)?\z}s;
            return '/' . lc($1) . ($2 // '/') if $p =~ m{\A([A-Za-z]):(/.*)?\z}s; return undef };
        *Cygwin::posix_to_win_path = sub { my ($p) = @_; my $w;
            if (index($p, "$t/") == 0 || $p eq $t) { $w = 'C:/t' . substr($p, length $t) }
            elsif ($p =~ m{\A/([a-z])(/.*)?\z}s) { $w = uc($1) . ':' . ($2 // '/') }
            else { return undef }
            $w =~ s{/}{\\}g; return $w };
        $Isolate::WINDOWS = 1;
        my $l = "$t/stage/plugin/scripts/afk-compact-store";
        my %base = (HOME => "$t/home", USERPROFILE => 'C:\\t\\home', PATH => '/usr/bin:/bin', STORE_TEST_MODE => '1');
        my %cyg = (STORE_TEST_CYGDRIVE => "$t/cyg");
        my %root = (CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT => 'C:\\x');
        for my $c (['cygdrive', { %root, %cyg }],
                   ['cygdrive forward slashes', { CLAUDE_PLUGIN_OPTION_DISPOSABLE_ROOT => 'C:/ok/trash', %cyg }],
                   ['cygdrive settings file', { HOME => "$t/home2", USERPROFILE => 'C:\\t\\home2', %cyg }],
                   ['cygdrive argv --root', { %cyg }, [$l, 'sweep', '--root', 'D:\\x']],
                   ['cygdrive linux', { %root, %cyg, STORE_TEST_OS => 'linux' }],
                   ['cygdrive no-cygwin', { %root, %cyg, STORE_TEST_OS => 'msys', STORE_TEST_NO_CYGWIN => '1' }],
                   ['cygdrive helper perl, routed launcher', { %root, %cyg, STORE_HELPER => 'perl' }, ["$t/routed/plugin/scripts/afk-compact-store", 'status']],
                   ['cygdrive perl main.pl', { %root, %cyg }, ['/usr/bin/perl', "$t/stage/plugin/helper/main.pl", 'status']],
                   ['cygdrive bare perl main.pl', { %root, %cyg }, ['perl', "$t/stage/plugin/helper/main.pl", 'status']],
                   ['no seams', { %root }],
                   ['cygdrive launcher, perl wrapper first on PATH', { %root, %cyg, PATH => "$t/bin:/usr/bin:/bin" }],
                   ['cygdrive prune --root', { %cyg }, [$l, 'prune', '--apply', '--plan', 'x', '--root', 'D:\\x']],
                   ['linux without cygdrive', { %root, STORE_TEST_OS => 'linux' }],
                   ['no-cygwin without cygdrive', { %root, STORE_TEST_OS => 'msys', STORE_TEST_NO_CYGWIN => '1' }],
                   ['cygdrive test mode off', { %root, %cyg, STORE_TEST_MODE => undef }],
                   ['cygdrive unmarked stage', { %root, %cyg }, ["$t/nomark/plugin/scripts/afk-compact-store", 'status']],
                   ['cygdrive marker a link', { %root, %cyg }, ["$t/linkmark/plugin/scripts/afk-compact-store", 'status']],
                   ['cygdrive unmarked plugin root', { %root, %cyg, CLAUDE_PLUGIN_ROOT => "$t/nomark/plugin" }],
                   ['cygdrive native helper', { %root, %cyg, STORE_HELPER => 'native' }],
                   ['cygdrive native subs', { %root, %cyg, STORE_NATIVE_SUBS => 'status' }],
                   ['cygdrive routed launcher', { %root, %cyg }, ["$t/routed/plugin/scripts/afk-compact-store", 'status']],
                   ['cygdrive exec child', { %root, %cyg }, ['/usr/bin/perl', '-e', '1']],
                   ['cygdrive record dir', { STORE_RECORD_DIR => 'C:\\x', %cyg }],
                   ['cygdrive relative', { %root, STORE_TEST_CYGDRIVE => 'cyg' }],
                   ['cygdrive outside', { %root, STORE_TEST_CYGDRIVE => '/elsewhere/cyg' }],
                   ['cygdrive watch report', { CLAUDE_PLUGIN_OPTION_LOG_DIR => 'C:\\x', %cyg }, [$l, 'watch', 'report']],
                   ['cygdrive watch prune', { %root, %cyg }, [$l, 'watch', 'prune', '--days', '1']],
                   ['cygdrive report', { CLAUDE_PLUGIN_OPTION_LOG_DIR => 'C:\\x', %cyg }, [$l, 'report']],
                   ['cygdrive settings file, watch report', { HOME => "$t/home2", USERPROFILE => 'C:\\t\\home2', %cyg }, [$l, 'watch', 'report']],
                   ['cygdrive perl main.pl watch audit', { %root, %cyg }, ['/usr/bin/perl', "$t/stage/plugin/helper/main.pl", 'watch', 'audit']],
                   ['cygdrive no subcommand', { %root, %cyg }, [$l]],
                   ['cygdrive unknown subcommand', { %root, %cyg }, [$l, 'nosuch']],
                   ['cygdrive bare launcher on PATH', { %root, %cyg, PATH => "$t/stage/plugin/scripts:/usr/bin:/bin" }, ['afk-compact-store', 'status']],
                   ['cygdrive bare launcher, an unmarked one first on PATH', { %root, %cyg, PATH => "$t/nomark/plugin/scripts:$t/stage/plugin/scripts:/usr/bin:/bin" },
                    ['afk-compact-store', 'status'], "$t/stage/plugin/scripts"],
                   ['cygdrive bare launcher in the cwd, none on PATH', { %root, %cyg }, ['afk-compact-store', 'status'], "$t/stage/plugin/scripts"]) {
            my ($what, $e, $argv, $cwd) = @$c;
            my %env = (%base, %$e);
            delete $env{$_} for grep { !defined $env{$_} } keys %env;
            my $why = Isolate::problems(\%env, [$t], $argv // [$l, 'status'], $cwd // $t);
            print "$what\t", (@$why ? 'refused ' . join('; ', @$why) : 'accepted'), "\n";
        }
    '''

    ACCEPTED = ("cygdrive", "cygdrive forward slashes", "cygdrive settings file", "cygdrive argv --root", "cygdrive linux",
                "cygdrive no-cygwin", "cygdrive helper perl, routed launcher", "cygdrive perl main.pl",
                "cygdrive bare perl main.pl", "cygdrive launcher, perl wrapper first on PATH", "cygdrive bare launcher on PATH")

    def setUp(self):
        self.t = os.path.realpath(tempfile.mkdtemp(prefix="iso-seam-"))
        for name, routed, mark in (("stage", "", "file"), ("nomark", "", None), ("linkmark", "", "link"), ("routed", "status", "file")):
            sd = os.path.join(self.t, name, "plugin", "scripts")
            os.makedirs(sd)
            with open(os.path.join(sd, "afk-compact-store"), "w") as f:
                f.write("#!/bin/sh\nstore_native='{}'\nstore_windows_routed=1\n".format(routed))
            os.chmod(os.path.join(sd, "afk-compact-store"), 0o755)
            m = os.path.join(self.t, name, "plugin", ".store-test-stage")
            if mark == "file":
                with open(m, "w") as f:
                    f.write("helper test stage\n")
            elif mark == "link":
                os.symlink(os.path.join(self.t, "stage", "plugin", ".store-test-stage"), m)
        for p in (("home", ".claude"), ("home2", ".claude"), ("cyg", "c"), ("bin",)):
            os.makedirs(os.path.join(self.t, *p))
        # a perl a case plants first on PATH (RF-9's wrapper: the real perl with a stand-in sub);
        # the guard matches perl by name (seam_helper says why)
        with open(os.path.join(self.t, "bin", "perl"), "w") as f:
            f.write("#!/bin/sh\nexec /usr/bin/perl \"$@\"\n")
        os.chmod(os.path.join(self.t, "bin", "perl"), 0o755)
        with open(os.path.join(self.t, "home2", ".claude", "settings.json"), "w") as f:
            f.write('{"pluginConfigs": {"x@m": {"options": {"handoff_root": "C:\\\\h"}}}}\n')

    def tearDown(self):
        shutil.rmtree(self.t)

    def test_seam_reading(self):
        r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-e", self.CODE, self.t],
                           capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, r.stderr)
        got = dict(ln.split("\t", 1) for ln in r.stdout.splitlines())
        self.assertEqual(len(got), 35, r.stdout)
        for k, v in got.items():
            with self.subTest(case=k):
                if k in self.ACCEPTED:
                    self.assertEqual(v, "accepted")
                else:
                    self.assertRegex(v, r"^refused .*lies outside this run's work dirs")
        self.assertIn("read through STORE_TEST_CYGDRIVE as /elsewhere/cyg/c/x", got["cygdrive outside"])
        for k in ("cygdrive watch report", "cygdrive report"):
            self.assertIn("CLAUDE_PLUGIN_OPTION_LOG_DIR C:\\x, read as /c/x lies outside", got[k])

    def test_the_subcommand_lists_are_the_helpers(self):
        """Isolate.pm's @SEAM_SUBS (drive-form store roots read through the stand-in) and
        @RAW_ROOT_SUBS (read as this host does) split main.pl's %KNOWN subcommands between them,
        each once, so a new subcommand gets a side before the guard reads its roots."""
        with open(os.path.join(REPO, "plugin", "helper", "main.pl"), encoding="utf-8") as f:
            known = re.search(r"my %KNOWN = map \{ \$_ => 1 \} qw\(([^)]*)\);", f.read()).group(1).split()
        r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e",
                            'print "@Isolate::SEAM_SUBS\n@Isolate::RAW_ROOT_SUBS\n"'], capture_output=True, text=True, timeout=30)
        self.assertEqual(r.returncode, 0, r.stderr)
        seam, raw = (ln.split() for ln in r.stdout.splitlines())
        self.assertEqual(sorted(seam + raw), sorted(known))
        self.assertEqual(len(set(seam + raw)), len(seam + raw))
        self.assertEqual(sorted(raw), ["report", "watch"])


class GitDriveForms(unittest.TestCase):
    """Git for Windows writes a gitfile's gitdir, a commondir and core.worktree in drive form
    (gitdir: C:/w/repo/.git/worktrees/x), and reads a drive (C:/x, C:\\x, C:x) or a leading `\\`
    as absolute. Isolate.pm's git_problems took only a leading `/` as absolute, so on Windows a
    gitfile naming a repository outside the work dirs in drive form was joined to its folder,
    read as a path inside them and passed. It now reads such a path as git there does (_git_path:
    its POSIX spelling, or refused when it has none); off Windows a drive form stays relative
    text, as git there reads it. Faked as MSYS: C:\\t is $t, any other drive X: is $t/x, so a
    repository on D: lies in a writable folder outside the work dirs ($t/w)."""

    CODE = r'''
        use strict; use warnings;
        my ($t, $host) = @ARGV;
        require Isolate;
        no warnings qw(redefine once);
        *Cygwin::win_to_posix_path = sub { my ($p) = @_; $p =~ s{\\}{/}g;
            return $t . ($1 // '') if $p =~ m{\A[Cc]:/t(/.*)?\z}s;
            return "$t/" . lc($1) . ($2 // '') if $p =~ m{\A([A-Za-z]):(/.*)?\z}s; return undef };
        $Isolate::WINDOWS = $host ? 0 : 1;
        opendir(my $dh, "$t/w") or die "$t/w: $!";
        for my $n (sort grep { !/\A\./ } readdir $dh) {
            my $why = Isolate::git_problems("$t/w/$n", ["$t/w"]);
            print "$n\t", (@$why ? 'refused ' . join('; ', @$why) : 'accepted'), "\n";
        }
    '''

    def setUp(self):
        self.t = os.path.realpath(tempfile.mkdtemp(prefix="iso-gitdrv-"))
        w = os.path.join(self.t, "w")
        for p in (("repo", ".git", "worktrees", "in"), ("repo2", ".git", "worktrees", "cd"), ("wt", ".git"), ("inc", ".git"), ("d",)):
            os.makedirs(os.path.join(w if p != ("d",) else self.t, *p))
        gitfiles = {"out": "D:/outside/repo/.git", "outback": "D:\\outside\\repo\\.git", "in": "C:/t/w/repo/.git/worktrees/in",
                    "inback": "C:\\t\\w\\repo\\.git\\worktrees\\in", "cd": "C:/t/w/repo2/.git/worktrees/cd",
                    "driverel": "C:x/.git", "rootrel": "\\outside\\repo\\.git", "rel": "repo/.git/worktrees/in"}
        for n, g in gitfiles.items():
            os.makedirs(os.path.join(w, n), exist_ok=True)
            with open(os.path.join(w, n, ".git"), "w") as f:
                f.write("gitdir: {}\n".format(g))
        # rel's gitfile is read in its own folder: give it the worktree it names
        os.makedirs(os.path.join(w, "rel", "repo", ".git", "worktrees", "in"))
        for p, text in ((("repo", ".git", "worktrees", "in", "commondir"), "../..\n"),
                        (("repo2", ".git", "worktrees", "cd", "commondir"), "D:/outside/common/.git\n"),
                        (("wt", ".git", "config"), "[core]\n\tworktree = D:/elsewhere\n"),
                        (("inc", ".git", "config"), "[include]\n\tpath = E:/cfg/x\n")):
            with open(os.path.join(w, *p), "w") as f:
                f.write(text)

    def tearDown(self):
        shutil.rmtree(self.t)

    def run_pl(self, host=""):
        r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-e", self.CODE, self.t, host],
                           capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, r.stderr)
        return dict(ln.split("\t", 1) for ln in r.stdout.splitlines())

    def test_drive_forms_as_git_for_windows_reads_them(self):
        got = self.run_pl()
        self.assertEqual(sorted(got), ["cd", "driverel", "in", "inback", "inc", "out", "outback", "rel", "repo", "repo2", "rootrel", "wt"])
        for n in ("in", "inback", "rel", "repo", "repo2"):
            self.assertEqual(got[n], "accepted", n)
        # a drive form is checked, and named, in its POSIX spelling: D:/x is {t}/d/x here
        want = {"out": "the repository {t}/w/out/.git names {t}/d/outside/repo/.git lies outside this run's work dirs",
                "outback": "the repository {t}/w/outback/.git names {t}/d/outside/repo/.git lies outside",
                "cd": "the commondir of {t}/w/cd/.git {t}/d/outside/common/.git lies outside",
                "wt": "core.worktree in {t}/w/wt/.git/config {t}/d/elsewhere lies outside",
                "inc": "include.path in {t}/w/inc/.git/config {t}/e/cfg/x lies outside",
                "driverel": "C:x/.git is not an absolute path",
                "rootrel": "\\outside\\repo\\.git is not an absolute path"}
        for n, frag in want.items():
            with self.subTest(gitfile=n):
                self.assertTrue(got[n].startswith("refused git: "), got[n])
                self.assertIn(frag.format(t=self.t), got[n])

    def test_off_windows_a_drive_form_is_relative_text(self):
        got = self.run_pl(host="1")
        for n in ("out", "outback", "in", "inback", "cd", "wt", "inc", "driverel", "rootrel", "rel", "repo", "repo2"):
            self.assertEqual(got[n], "accepted", n)


def fake_msys_pm(name, load, extra=""):
    r"""A Perl module that makes Isolate.pm read paths as under Git Bash's perl ($Isolate::WINDOWS=1,
    stand-in Cygwin path calls over a mount table where a POSIX path P is C:\msys\P and X:\rest is
    /x/rest), loaded by `load` under the key the runner or driver loads Isolate.pm by, so it is not
    loaded again. The children still run as on this host; only the guard's reading changes. A child
    gets USERPROFILE as the runner gives one under MSYS (its HOME's Windows spelling). As Git for
    Windows' XS did, a stand-in call given a UTF8-flagged string ends perl with "Out of memory!"
    (no eval catches it), so a flagged path that reaches the calls by any route fails the run;
    bytes, non-ASCII ones included, it converts."""
    return textwrap.dedent(r"""
        package %s;
        use POSIX ();
        %s
        no warnings qw(redefine once);
        sub xs_flagged { for my $x (@_) { if (defined $x && utf8::is_utf8($x)) { POSIX::write(2, "Out of memory!\n", 15); POSIX::_exit(1) } } }
        *Cygwin::win_to_posix_path = sub { xs_flagged(@_); my ($p) = @_; $p =~ s{\\}{/}g;
            return $1 // '/' if $p =~ m{\A[Cc]:/msys(/.*)?\z}s;
            return '/' . lc($1) . ($2 // '/') if $p =~ m{\A([A-Za-z]):(/.*)?\z}s; return undef };
        *Cygwin::posix_to_win_path = sub { xs_flagged(@_); my ($p) = @_; my $w;
            if ($p =~ m{\A/([a-z])(/.*)?\z}s) { $w = uc($1) . ':' . ($2 // '/') } else { $w = 'C:/msys' . $p }
            $w =~ s{/}{\\}g; return $w };
        $Isolate::WINDOWS = 1;
        my $problems = \&Isolate::problems;
        *Isolate::problems = sub { my ($env, @r) = @_; my %%e = %%{ $env || {} };
            $e{USERPROFILE} //= Isolate::win_of($e{HOME}) if defined $e{HOME}; return $problems->(\%%e, @r) };
        %s
        1;
    """) % (name, load, extra)


@unittest.skipIf(os.name == "nt", "the runner's guard is faked as MSYS with stand-in Cygwin path calls")
class RunnerAsMsys(unittest.TestCase):
    """The drive-root cases run by run.pl with its guard reading paths as Git Bash's perl does
    (fake_msys_pm), and drive-root-text missing as it is there: AT-E-03, RF-2 and RF-9 pass, and
    only the five steps whose root the helper reads as root-invalid through a seam the guard does
    not take (AT-E-03 steps 7 and 11, RF-9 steps 2, 4 and 5) are not run, each under its own case.
    Before, AT-E-03 was refused at a setup that starts git under a step's drive-form settings root,
    and RF-2's and AT-E-03's STORE_TEST_OS=linux steps were refused at the start: made-up guard
    inputs (SeamDriveRoots) cannot show such a step, only the case files run under this guard can.
    AT-P5-05-skills-bytes runs non-ASCII cwds, argv words and settings paths through the guard,
    whose stand-in calls end the run on a UTF8-flagged string as the PC's XS did (it died at this
    case before posix_of and win_of handed the calls bytes)."""

    CASES = ("core/AT-E-03", "core/RF-2-root-invalid", "core/RF-9-cygwin-sub-seams", "skills/AT-P5-05-skills-bytes")
    # the ids the runner prints (RF-9 and AT-P5-05 with their titles), and the steps each must leave not run
    NOT_RUN = {"AT-E-03": [7, 11], "RF-2-root-invalid": [], "RF-9": [2, 4, 5], "AT-P5-05": []}

    def test_drive_root_cases(self):
        tmp = tempfile.mkdtemp(prefix="iso-msys-")
        try:
            lib = os.path.join(tmp, "lib")
            os.makedirs(lib)
            repo = os.path.realpath(REPO)
            with open(os.path.join(lib, "FakeMsys.pm"), "w") as f:
                f.write(fake_msys_pm("FakeMsys", "require q{%s};" % os.path.join(repo, "tests", "helper", "Isolate.pm")))
            e = ISO.env(os.path.join(tmp, "iso"))
            e.update(TMPDIR=tmp)
            cases = [os.path.join(repo, "tests", "helper", "cases", *c.split("/")) for c in self.CASES]
            r = subprocess.run(["/usr/bin/perl", "-I", lib, "-MFakeMsys", os.path.join(repo, "tests", "helper", "run.pl"), "-v",
                                "--assume-missing", "drive-root-text"] + cases, env=e, cwd=repo, capture_output=True, text=True,
                               timeout=900)
            self.assertNotIn("Out of memory!", r.stderr)
            self.assertEqual(r.returncode, 0, r.stdout[-4000:] + r.stderr[-2000:])
            # each case line, then the steps it did not run (its `#   not run here:` lines follow it)
            seen, case = {}, None
            for ln in r.stdout.splitlines():
                m = re.match(r"(not ok|ok) \d+ - (\S+)", ln)
                if m:
                    case = m.group(2)
                    self.assertEqual(m.group(1), "ok", ln)
                    seen[case] = []
                    continue
                m = re.match(r"#   not run here: step (\d+) .*\(needs ([^)]*)\)$", ln)
                if m:
                    self.assertIsNotNone(case, ln)
                    self.assertEqual(m.group(2), "drive-root-text", ln)
                    seen[case].append(int(m.group(1)))
            self.assertEqual({k: sorted(v) for k, v in seen.items()}, self.NOT_RUN, r.stdout[-4000:])
        finally:
            shutil.rmtree(tmp)


# Git Bash's perl as the helper sees it, planted first on a step's PATH: $^O msys and the real
# Cygwin call's reading of a drive form (C:\x is /c/x)
FAKE_MSYS_HELPER = (
    "package FakeMsysHelper;\nuse strict;\nuse warnings;\nno warnings 'redefine';\n"
    "BEGIN { $^O = 'msys' }\n"
    "sub Cygwin::win_to_posix_path { (my $x = $_[0]) =~ tr{\\\\}{/}; $x =~ s{\\A([A-Za-z]):}{'/' . lc $1}e; return $x }\n"
    "1;\n")


@unittest.skipIf(os.name == "nt", "the runner and the helper's perl are faked as MSYS")
class CasesUnderMsysPerl(unittest.TestCase):
    """The cases whose steps tell an MSYS perl from the others, run as on the PC: run.pl under a
    perl that reads $^O as msys (so msys-perl is met and posix-paths missing) with the guard read
    as Git Bash's (fake_msys_pm), and each step's helper under a perl planted last on its own
    path_prepend that reads $^O as msys too. CACHE-14 to CACHE-18 pass there: their block-glyph
    steps pin WT_SESSION and their msys-perl steps (not run on macOS and Linux) expect the ASCII
    meter an MSYS perl draws without it; HT-TG-01 passes with step 3 (needs posix-paths) not run
    and step 4 showing the ignored switches, and HT-TG-02 (its control) passes. Each twin's file
    checks read its own output: the files it checks are emptied before it runs. Before, the five
    cache cases failed on the PC with the ASCII form of every block-glyph golden, and HT-TG-01
    step 3 with exit 0 for 3. test_gate_steps_can_fail holds the HT-TG pair's overlap setup able to
    fail, on macOS and as on the PC; test_need_wants_perl_helpers holds msys-perl to an MSYS
    runner whose helper calls all run Perl."""

    CASES = ("CACHE-14-bar-states", "CACHE-15-bar-forms", "CACHE-16-bar-quiet", "CACHE-17-shim-downgrade",
             "CACHE-18-bar-transitions", "HT-TG-01-test-mode-off", "HT-TG-02-test-mode-on")
    # the ids as run.pl prints them (an HT-TG id goes on with its title)
    IDS = ("CACHE-14-bar-states", "CACHE-15-bar-forms", "CACHE-16-bar-quiet", "CACHE-17-shim-downgrade",
           "CACHE-18-bar-transitions", "HT-TG-01", "HT-TG-02")

    @staticmethod
    def _case(name):
        with open(os.path.join(REPO, "tests", "helper", "cases", "core", name, "case.json"), encoding="utf-8") as f:
            return json.load(f)

    @staticmethod
    def _as_msys(c):
        """c with each step's helper run under a perl that reads $^O as msys, and a last step that
        shows it does."""
        for s in c["steps"]:
            s["path_prepend"] = list(s.get("path_prepend", [])) + ["$TMP/msys-bin"]
        c["steps"][0]["setup"] = [
            {"write": "$TMP/msys-lib/FakeMsysHelper.pm", "content": FAKE_MSYS_HELPER},
            {"stub": "perl", "dir": "$TMP/msys-bin",
             "script": "exec /usr/bin/perl -I'$TMP/msys-lib' -MFakeMsysHelper \"$@\""},
        ] + c["steps"][0].get("setup", [])
        c["steps"].append({"name": "the helper's perl reads as MSYS", "path_prepend": ["$TMP/msys-bin"],
                           "exec": ["perl", "-le", "print $^O, q( ), Cygwin::win_to_posix_path(q(C:) . chr(92) . q(x))"],
                           "expect": {"exit": 0, "stdout": "msys /c/x\n"}})
        return c

    @staticmethod
    def _run(tmp, label, cases, msys, args=()):
        """run.pl -v over cases ({name: case}) written under tmp/<label>, under the perl faked as
        MSYS (msys true) or this host's."""
        repo = os.path.realpath(REPO)
        lib = os.path.join(tmp, "lib")
        if not os.path.isdir(lib):
            os.makedirs(lib)
            with open(os.path.join(lib, "FakeMsys.pm"), "w") as f:
                f.write("BEGIN { $^O = 'msys' }\n"
                        + fake_msys_pm("FakeMsys", "require q{%s};" % os.path.join(repo, "tests", "helper", "Isolate.pm")))
        for name, c in cases.items():
            d = os.path.join(tmp, label, "core", name)
            os.makedirs(d)
            with open(os.path.join(d, "case.json"), "w", encoding="utf-8") as f:
                json.dump(c, f, indent=1, ensure_ascii=False)
        e = ISO.env(os.path.join(tmp, "iso-" + label))
        e.update(TMPDIR=tmp)
        perl = ["/usr/bin/perl"] + (["-I", lib, "-MFakeMsys"] if msys else [])
        r = subprocess.run(perl + [os.path.join(repo, "tests", "helper", "run.pl"), "-v"] + list(args)
                           + [os.path.join(tmp, label)], env=e, cwd=repo, capture_output=True, text=True, timeout=600)
        # the failure lines (-v prints each call's output too, as `#   [` and `#   |` lines)
        fails = "\n".join(ln for ln in r.stdout.splitlines()
                          if ln.startswith("not ok") or (ln.startswith("#   ") and not ln.startswith(("#   [", "#   |"))))
        return r, fails

    def test_cases_as_on_the_pc(self):
        tmp = tempfile.mkdtemp(prefix="iso-msysperl-")
        try:
            twins = 0
            cases = {}
            for name in self.CASES:
                c = self._case(name)
                for s in c["steps"]:
                    if "msys-perl" not in (s.get("needs") or []):
                        continue
                    twins += 1
                    # a twin's file check reads what the twin wrote, not a file an earlier step left
                    s["setup"] = [{"write": x["path"], "content": ""} for x in s.get("expect", {}).get("files", [])] \
                        + s.get("setup", [])
                cases[name] = self._as_msys(c)
            self.assertEqual(twins, 13)
            r, fails = self._run(tmp, "cases", cases, True)
            self.assertNotIn("Out of memory!", r.stderr)
            self.assertEqual(r.returncode, 0, fails[-6000:] + "\n" + r.stderr[-2000:])
            oks = re.findall(r"(?m)^(ok|not ok) \d+ - (\S+)", r.stdout)
            self.assertEqual([i for _, i in oks], list(self.IDS), r.stdout[-4000:])
            self.assertEqual({k for k, _ in oks}, {"ok"}, r.stdout[-4000:])
            self.assertEqual(re.findall(r"(?m)^#   not run here: step (\d+) .*\(needs ([^)]*)\)$", r.stdout), [("3", "posix-paths")],
                             r.stdout[-4000:])
            self.assertEqual(len(re.findall(r"(?m)^#   \[.*\(ASCII twin: .*\] exit 0$", r.stdout)), twins, r.stdout[-4000:])
        finally:
            shutil.rmtree(tmp)

    def test_gate_steps_can_fail(self):
        """HT-TG-01 step 4 only asserts that prune does not name the stand-in's path; HT-TG-02's last
        step is the same setup on a test stage, where it must. Swapping the marker turns both red
        on the step that reads the overlap, here and as on the PC (runner and helper as MSYS), so
        neither step can pass on a setup that never overlaps."""
        tmp = tempfile.mkdtemp(prefix="iso-msysgate-")
        try:
            t1, t2 = self._case("HT-TG-01-test-mode-off"), self._case("HT-TG-02-test-mode-on")
            self.assertIs(t1.get("test_stage"), False)
            self.assertNotIn("test_stage", t2)
            on = dict(t1)
            del on["test_stage"]
            off = dict(t2, test_stage=False)
            n1, n2 = t1["steps"][3]["name"], t2["steps"][-1]["name"]
            self.assertEqual(t1["steps"][3]["options"], t2["steps"][-1]["options"])
            self.assertEqual(t1["steps"][3]["env"], t2["steps"][-1]["env"])
            for msys in (False, True):
                cases = {"HT-TG-01-test-mode-off": copy.deepcopy(on), "HT-TG-02-test-mode-on": copy.deepcopy(off)}
                if msys:
                    cases = {k: self._as_msys(v) for k, v in cases.items()}
                r, fails = self._run(tmp, "msys" if msys else "host", cases, msys)
                self.assertEqual(r.returncode, 1, r.stdout[-4000:] + r.stderr[-2000:])
                self.assertIn("#   %s: stdout has /the protected path C:\\\\x \\(prune_protected_roots\\)/" % n1, fails)
                # (its exit is 3 on macOS, where C:\x is refused as no absolute path, and 0 under MSYS)
                self.assertIn("#   %s: stdout lacks /^disposable_root \\S+ is the protected path C:\\\\x" % n2, fails)
        finally:
            shutil.rmtree(tmp)

    def test_need_wants_perl_helpers(self):
        """msys-perl is met only where the runner's $^O is msys and every helper call runs Perl, as
        tools/lib/scenarios.py reads the token: not on this host, and not under MSYS with
        --helper native or a --native-subs list."""
        tmp = tempfile.mkdtemp(prefix="iso-msysneed-")
        try:
            c = {"id": "MSYS-NEED", "layer": "H", "owner": "core", "note": "msys-perl's reading",
                 "steps": [{"name": "an msys-perl step", "needs": ["msys-perl"], "exec": ["/bin/sh", "-c", "exit 0"],
                            "expect": {"exit": 0}}]}
            for label, msys, args, runs in (("host", False, (), False), ("msys", True, (), True),
                                            ("msys-native", True, ("--helper", "native"), False),
                                            ("msys-subs", True, ("--native-subs", "cache"), False)):
                r, fails = self._run(tmp, label, {"MSYS-NEED": copy.deepcopy(c)}, msys, args)
                self.assertEqual(r.returncode, 0, label + "\n" + fails + r.stderr[-2000:])
                notrun = re.findall(r"(?m)^#   not run here: step 1 .*\(needs msys-perl\)$", r.stdout)
                self.assertEqual(len(notrun), 0 if runs else 1, label + "\n" + r.stdout[-3000:])
        finally:
            shutil.rmtree(tmp)


@unittest.skipIf(os.name == "nt", "run.pl runs under a POSIX perl here")
class RunnerCaseArgs(unittest.TestCase):
    """run.pl refuses, exit 2, a path that names no case (no case.json there or below): a
    misspelt case, or one under the wrong folder, ran nothing and ended `1..0` and `# passed 0`
    with exit 0, which read as green."""

    def test_a_path_with_no_case_is_refused(self):
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-nocase-"))
        try:
            e = ISO.env(os.path.join(tmp, "iso"))
            e.update(TMPDIR=tmp)
            empty = os.path.join(tmp, "empty")
            os.makedirs(empty)
            for p in (os.path.join(REPO, "tests", "helper", "cases", "core", "HT-PR-04-prune-protected"), empty):
                with self.subTest(path=p):
                    r = subprocess.run(["/usr/bin/perl", os.path.join(REPO, "tests", "helper", "run.pl"), p], env=e, cwd=REPO,
                                       capture_output=True, text=True, timeout=300)
                    self.assertEqual(r.returncode, 2, r.stdout[-2000:] + r.stderr[-2000:])
                    self.assertIn("run.pl: %s names no case" % p, r.stderr)
                    self.assertNotIn("# passed", r.stdout)
        finally:
            shutil.rmtree(tmp)


# A module every tests/helper/run.pl process loads through PERL5OPT (a child run of the runner gets
# its environment): its Isolate.pm under the key run.pl requires it by, with sandbox_kind answering
# undef (a host with no OS write sandbox: Git Bash's perl, a Linux without bwrap) and a stand-in
# Cygwin::posix_to_win_path over a Git Bash mount table (/tmp on C:\k\t, /<letter>/x on that drive,
# the rest under the Git folder C:\k\gb), which answers only while Isolate reads paths as Windows'
# ($Isolate::WINDOWS: the runner's MSYS self-test block), as the real one does under Git Bash's perl.
# Each runner's words go to a line of the runs log (@RUNS@) as it starts, and each call of its
# sandbox_note to a line of the notes log (@NOTES@): its pid and 1 when it printed the note, else 0
# (what it printed still goes to its stderr). With @KILL@ set to 1 the top-level run (the one not
# told --no-sandbox-note) ends itself by SIGTERM once its case in flight holds a note (case_note);
# with @LEAK@ set to 1 the top-level run's first case sets STORE_LEAK_PROBE in its environment, and
# with @START@ set to 1 its sandbox_note sets STORE_START_PROBE there (a start-up step's leak).
NO_SANDBOX_RUN_PM = textwrap.dedent(r"""
    package NoSandboxRun;
    use strict; use warnings;
    use Cwd (); use File::Basename ();
    return 1 unless $0 =~ m{(?:\A|/)tests/helper/run\.pl\z};
    if (open(my $fh, '>>', q{@RUNS@})) { print $fh join("\t", $$, @ARGV), "\n"; close $fh }
    my $top = !grep { $_ eq '--no-sandbox-note' } @ARGV;
    require(File::Basename::dirname(Cwd::abs_path($0)) . '/Isolate.pm');
    no warnings qw(redefine once);
    *Isolate::sandbox_kind = sub { return undef };
    *Cygwin::posix_to_win_path = sub {
        my ($p) = @_;
        return undef unless $Isolate::WINDOWS && defined $p && $p =~ m{\A/};
        my $w = $p =~ m{\A/tmp(/.*)?\z}s ? 'C:/k/t' . ($1 // '') : $p =~ m{\A/([A-Za-z])(/.*)?\z}s ? uc($1) . ':' . ($2 // '/') : "C:/k/gb$p";
        $w =~ s{/}{\\}g;
        return $w;
    };
    INIT {
        no warnings qw(redefine once);
        my $note = \&main::sandbox_note;
        *main::sandbox_note = sub {
            my ($buf, @r) = ('');
            {
                local *STDERR;
                open(STDERR, '>', \$buf) or die "NoSandboxRun: $!";
                @r = $note->(@_);
            }
            print STDERR $buf;
            if (open(my $fh, '>>', q{@NOTES@})) { print $fh "$$\t" . ($buf =~ /no OS write sandbox on this host/ ? 1 : 0) . "\n"; close $fh }
            $ENV{STORE_START_PROBE} = 1 if @START@ && $top;
            return $r[0];
        };
        if (@KILL@ && $top) {
            my $cn = \&main::case_note;
            *main::case_note = sub { my @r = $cn->(@_); kill 'TERM', $$ if $main::NOTES_HELD; return @r };
        }
        if (@LEAK@ && $top) {
            my $rc = \&main::run_case;
            my $n = 0;
            *main::run_case = sub { $ENV{STORE_LEAK_PROBE} = 1 unless $n++; return $rc->(@_) };
        }
        if (@PAUSE@) {
            # a loaded host's timing: each child of parallel_plants' plant has made its link before
            # the step checks and starts the next one
            my $sp = \&main::spawn;
            *main::spawn = sub {
                my $pid = $sp->(@_);
                if (grep { defined && /trace-pl\.log/ } @{ $_[0] }) {
                    select(undef, undef, undef, 0.3);
                    if (open(my $fh, '>>', q{@PAUSED@})) { print $fh "$$\n"; close $fh }
                }
                return $pid;
            };
        }
        if (q{@LN@} ne '') {
            # a host whose shell `ln -s` makes no link, for parallel_plants' plant only (its script
            # names trace-pl.log): an `ln` function put before the plant's script. copy: Git Bash's
            # runtime without winsymlinks (a copy of an existing target, exit 0, nothing said; an
            # existing destination: "File exists"); none: nothing made, nothing said; other: a
            # file of other bytes; silent: copy, and the plant's `echo planted` dropped; noskip:
            # copy, and the plant's skip ignored (the first child copies too; the second waits for
            # that copy, then its `ln` says "File exists" on stderr, as Git Bash's does); wrong: a
            # real link to another path than the stand-in. Each rewrite is a line of @LNLOG@.
            my $copy = q{if [ -e "$3" ]; then echo "ln: failed to create symbolic link '$3': File exists" >&2; return 1; fi; cp "$2" "$3";};
            my %fn = (copy => "ln() { $copy }; ",
                      none => q{ln() { :; }; },
                      other => q{ln() { echo other > "$3"; }; },
                      noskip => q[ln() { if [ "$w" != skip ]; then i=0; while [ ! -e "$3" ] && [ $i -lt 600 ]; do /bin/sleep 0.05; i=$((i + 1)); done; fi; ]
                                . "$copy }; ",
                      wrong => q{ln() { command ln -s "$3.x" "$3"; }; });
            $fn{silent} = $fn{copy};
            my $mode = q{@LN@};
            my $sp = \&main::spawn;
            *main::spawn = sub {
                my ($argv, @rest) = @_;
                return $sp->(@_) unless ref $argv eq 'ARRAY' && grep { defined && /trace-pl\.log/ && /ln -s/ } @$argv;
                my @a = map {
                    my $x = $_;
                    if (defined $x && $x =~ /trace-pl\.log/ && $x =~ /ln -s/) {
                        $x = $fn{$mode} . $x;
                        $x =~ s/; echo planted\z// if $mode eq 'silent';
                        $x =~ s/\[ "\$w" = skip \] \|\| // or die "NoSandboxRun: no skip in the plant\n" if $mode eq 'noskip';
                    }
                    $x
                } @$argv;
                if (open(my $fh, '>>', q{@LNLOG@})) { print $fh "$$\t$mode\n"; close $fh }
                return $sp->(\@a, @rest);
            };
        }
    }
    1;
""")


# A module a run loads beside NO_SANDBOX_RUN_PM for Windows' rule on a folder's rename: Perl's
# rename of a folder is refused (EACCES, nothing moved) while any process holds a file open in it
# or has its cwd there (lsof +D), as Windows refuses to rename a folder that holds an open file.
# Each folder rename is a line of @LOG@: the folder, 1 if it was let through else 0, and the open
# names lsof listed there.
OPEN_RENAME_PM = textwrap.dedent(r"""
    package OpenRename;
    use strict; use warnings;
    use Cwd ();
    BEGIN {
        *CORE::GLOBAL::rename = sub {
            my ($from, $to) = @_;
            if (defined $from && -d $from && !-l $from) {
                my $real = Cwd::abs_path($from) // $from;
                my @open;
                if (open(my $fh, '-|', '/usr/sbin/lsof', '-Fn', '+D', $real)) {
                    while (my $l = <$fh>) { chomp $l; push @open, substr($l, 1) if $l =~ m{\An(.*)\z} && ($1 eq $real || index($1, "$real/") == 0) }
                    close $fh;
                }
                if (open(my $lg, '>>', q{@LOG@})) { print $lg join("\t", $from, @open ? 0 : 1, @open), "\n"; close $lg }
                if (@open) { $! = 13; return 0 }
            }
            return CORE::rename($from, $to);
        };
    }
    1;
""")


# A module the top-level run loads beside NO_SANDBOX_RUN_PM to read AT-RN-10's mid-run swap as a
# Windows Perl does: while runner_hygiene's step 10 runs, windows_perl() answers 1, so its _rn10/b
# check takes the Windows branch; every other caller, and every child run (told
# --no-sandbox-note), gets the host's own answer.
WINDOWS_MOVE_PM = textwrap.dedent(r"""
    package WindowsMove;
    use strict; use warnings;
    our $ON = ($0 =~ m{(?:\A|/)tests/helper/run\.pl\z} && !grep { $_ eq '--no-sandbox-note' } @ARGV) ? 1 : 0;
    our $IN = 0;
    INIT {
        if ($ON) {
            no warnings qw(redefine once);
            my $b = \&main::builtin;
            my $wp = \&main::windows_perl;
            *main::builtin = sub {
                my $ten = defined $_[0] && $_[0] eq 'runner_hygiene' && ref $_[1] eq 'HASH' && ($_[1]{which} // '') eq '10';
                local $WindowsMove::IN = $WindowsMove::IN || ($ten ? 1 : 0);
                return $b->(@_);
            };
            *main::windows_perl = sub { return $WindowsMove::IN ? 1 : $wp->() };
        }
    }
    1;
""")


def _blocks(stdout):
    """(the main case lines in order as [(id, the lines that are its own)], `not run here` lines
    owned by none): a case's own lines run from its TAP line to the next main TAP line, the plan,
    the summary or the next -v step block (`#   [label]`), as the Windows kit's verdict reads them,
    and only the `not run here` lines at the end of them are its own."""
    lines = stdout.splitlines()
    tap = [i for i, ln in enumerate(lines) if re.match(r"(not ok|ok) \d+ - ", ln)]
    ends = set(tap) | {i for i, ln in enumerate(lines) if re.match(r"1\.\.\d+$|# passed ", ln) or ln.startswith("#   [")}
    blocks, owned = [], set()
    for t in tap:
        e = min([j for j in ends if j > t] or [len(lines)])
        own = lines[t + 1:e]
        blocks.append((re.match(r"(?:not ok|ok) \d+ - (\S+)", lines[t]).group(1), own))
        j = e - 1
        while j > t and lines[j].startswith("#   not run here: "):
            owned.add(j)
            j -= 1
    lost = [ln for i, ln in enumerate(lines) if ln.startswith("#   not run here: ") and i not in owned]
    return blocks, lost


@unittest.skipIf(os.name == "nt", "run.pl runs under a POSIX perl here")
class RunnerWithoutOsSandbox(unittest.TestCase):
    """The runner's own cases on a host with no OS write sandbox (NO_SANDBOX_RUN_PM, in every runner
    of the run, child runs too), as on Git Bash's perl, where the Mac and a Linux with bwrap never
    look:
    - AT-RN-06 and AT-RN-08 pass. Before, sandbox_note kept its "said once" mark in the runner's
      environment (STORE_ISO_NOTED=1, set after drop_env took every STORE_* name), and the HOME-GUARD
      checks of the runner's own environment, the outer run's and each child run's, refused it.
    - The note is said once, by the top-level run, on stderr: a child run is told by an argument
      (--no-sandbox-note), not again by an environment name, and no child run's sandbox_note prints
      it (each call is logged with what it printed).
    - AT-RN-01..05 passes with the real Cygwin call answering from a mount table: its MSYS block's
      stand-in posix_of now has an inverse stand-in win_of. Before, child_path's msys_canon took the
      real win_of, the stand-in dropped the drive and the mount, and the relative backslash LOG_DIR
      rows failed (read as /k/gb/...), as they did under Git Bash's perl only.
    - A case's notes (runner-hygiene's plants not made here) print under its own TAP line, after it,
      and each case's `not run here` lines (AT-RN-11's, with unix-pid1 assumed missing) are the last
      lines before the next case line. Before, the notes printed as they came, above runner-hygiene's
      case line, so AT-RN-11's `not run here` lines were no longer the last of its block.
    - With -v, a lib step's trace lines (AD-11's hold_parity count, SEC-redact-linear's redact
      timing) are `#   [label]` lines above their own case line, so the case before keeps its `not
      run here` lines. Before, they were bare `#   hold_parity: ...` lines, which a reader took as the
      case before's, its `not run here` lines then owned by no case.
    - A run ended by a signal in a case prints the notes that case held, under a line naming it.
      Before, they were lost.
    - A case that leaves a name HOME-GUARD drops in the runner's own environment fails, on any host,
      and the name goes before the next case. A start-up step that leaves one (as sandbox_note's
      STORE_ISO_NOTED did) ends the run before its first case, exit 2: the runner holds none as its
      cases start, so no case is measured against what start-up left.
    - AT-RN-01..05 passes with a real home in Git Bash's drive form, as the PC's are (the kit's iso
      home /c/<kit>/w/iso/home, the profile /c/Users/<name>). Before, the MSYS block's stand-in
      win_of read the drive form for every row, so the per-home rows read the home without its drive
      (read as /<kit>/w/iso/home/.claude/x) and the relative backslash LOG_DIR row failed, on the PC
      only: no real home is in that form on the Mac.
    - AT-RN-01..05 passes where each child of a parallel step has run before the next one starts,
      as on a loaded host. Before, both children of parallel_plants' step of sandboxed children alone
      made the link at the step's trace file, and the second child's start was refused: its trace
      file, linked by the first, resolved outside the work dirs. Now only the last child links."""

    CASES = ("AT-RN-06-home-guard", "AT-RN-08-docker-endpoint", "AT-RN-11-assume-missing", "AT-RN-runner-hygiene")
    VERBOSE_CASES = ("AT-RN-11-assume-missing", "AD-11-hold-parity-lane-test", "SEC-redact-linear")
    NOTE = "run.pl: no OS write sandbox on this host"

    def run_runner(self, tmp, words, kill=False, leak=False, start=False, pause=False, env=None, ln="", open_rename=False,
                   windows_move=False):
        """run.pl with NO_SANDBOX_RUN_PM in every runner (and env's names added to its
        environment; ln: the plant's `ln -s` stand-in, '' for the real one; open_rename:
        OPEN_RENAME_PM too, its log renames.tsv; windows_move: WINDOWS_MOVE_PM too): (the
        completed process, the runs log's words per runner, the notes log's (pid, printed) rows,
        the pid of the top-level run)"""
        lib = os.path.join(tmp, "lib")
        os.makedirs(lib)
        runs, notes = os.path.join(tmp, "runs.tsv"), os.path.join(tmp, "notes.tsv")
        with open(os.path.join(lib, "NoSandboxRun.pm"), "w") as f:
            f.write(NO_SANDBOX_RUN_PM.replace("@RUNS@", runs).replace("@NOTES@", notes).replace("@KILL@", "1" if kill else "0")
                    .replace("@LEAK@", "1" if leak else "0").replace("@START@", "1" if start else "0")
                    .replace("@PAUSE@", "1" if pause else "0").replace("@PAUSED@", os.path.join(tmp, "paused.tsv"))
                    .replace("@LN@", ln).replace("@LNLOG@", os.path.join(tmp, "ln.tsv")))
        repo = os.path.realpath(REPO)
        e = ISO.env(os.path.join(tmp, "iso"))
        if open_rename:
            with open(os.path.join(lib, "OpenRename.pm"), "w") as f:
                f.write(OPEN_RENAME_PM.replace("@LOG@", os.path.join(tmp, "renames.tsv")))
        if windows_move:
            with open(os.path.join(lib, "WindowsMove.pm"), "w") as f:
                f.write(WINDOWS_MOVE_PM)
        e.update(TMPDIR=tmp, PERL5OPT="-I%s -MNoSandboxRun%s%s" % (lib, " -MOpenRename" if open_rename else "",
                                                                   " -MWindowsMove" if windows_move else ""), **(env or {}))
        r = subprocess.run(["/usr/bin/perl", os.path.join(repo, "tests", "helper", "run.pl")] + words,
                           env=e, cwd=repo, capture_output=True, text=True, timeout=900)
        with open(runs) as f:
            rows = [ln.rstrip("\n").split("\t") for ln in f]
        said = []
        if os.path.exists(notes):
            with open(notes) as f:
                said = [tuple(ln.split()) for ln in f]
        return r, [w[1:] for w in rows], said, rows[0][0]

    def case_paths(self, names):
        return [os.path.join(os.path.realpath(REPO), "tests", "helper", "cases", "core", c) for c in names]

    def test_runner_cases_on_a_host_without_a_sandbox(self):
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosb-"))
        try:
            r, words, said, top = self.run_runner(tmp, ["--assume-missing", "unix-pid1"] + self.case_paths(self.CASES))
            self.assertEqual(r.returncode, 0, r.stdout[-4000:] + r.stderr[-2000:])
            self.assertEqual((r.stdout + r.stderr).count(self.NOTE), 1, r.stderr[-2000:])
            self.assertIn(self.NOTE + " (", r.stderr)
            # the child runs (their stderr is read only where a step asks) were each told, and none
            # of them printed the note
            self.assertNotIn("--no-sandbox-note", words[0])
            self.assertGreater(len(words), 10, words)
            self.assertEqual([w for w in words[1:] if "--no-sandbox-note" not in w], [])
            self.assertEqual([s for s in said if s[0] == top], [(top, "1")], said)
            child = [s for s in said if s[0] != top]
            self.assertGreater(len(child), 10, said)
            self.assertEqual([s for s in child if s[1] != "0"], [], said)
            blocks, lost = _blocks(r.stdout)
            self.assertEqual([b[0] for b in blocks], ["AT-RN-06", "AT-RN-08", "AT-RN-11", "AT-RN-01..05"], r.stdout[-4000:])
            self.assertEqual(lost, [], r.stdout[-4000:])
            body = dict(blocks)
            for case, lines in blocks:
                # every line of a case's own is a `#   ` line: a run-level `# ` line among them would
                # end the last case's lines early where a run died (no plan, no summary: the kit)
                self.assertEqual([ln for ln in lines if not ln.startswith("#   ")], [], case)
                nr = [i for i, ln in enumerate(lines) if ln.startswith("#   not run here: ")]
                self.assertEqual(nr, list(range(len(lines) - len(nr), len(lines))),
                                 "%s: its `not run here` lines are not the last under its case line: %r" % (case, lines))
            self.assertEqual(len([ln for ln in body["AT-RN-11"] if ln.startswith("#   not run here: ")]), 2, body["AT-RN-11"])
            hyg = body["AT-RN-01..05"]
            self.assertIn("#   AT-RN-07: no OS write sandbox on this host: its plants were not run", hyg, r.stdout[-4000:])
            self.assertIn("#   child_guard: no OS write sandbox on this host: its sandbox plants were not run", hyg, r.stdout[-4000:])
            for case, lines in blocks[:-1]:
                self.assertFalse([ln for ln in lines if re.match(r"#   (AT-RN-\d+|child_guard): ", ln)], case)
        finally:
            shutil.rmtree(tmp)

    def test_verbose_trace_lines_stay_with_their_case(self):
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosbv-"))
        try:
            r, _, _, _ = self.run_runner(tmp, ["-v", "--assume-missing", "unix-pid1"] + self.case_paths(self.VERBOSE_CASES))
            self.assertEqual(r.returncode, 0, r.stdout[-4000:] + r.stderr[-2000:])
            blocks, lost = _blocks(r.stdout)
            self.assertEqual([b[0] for b in blocks], ["AT-RN-11", "AD-11-hold-parity-lane-test", "SEC-redact-linear"], r.stdout[-4000:])
            self.assertEqual(lost, [], r.stdout[-4000:])
            self.assertEqual([ln for b in blocks for ln in b[1] if not ln.startswith("#   ")], [], r.stdout[-4000:])
            self.assertEqual(len([ln for ln in dict(blocks)["AT-RN-11"] if ln.startswith("#   not run here: ")]), 2, r.stdout[-4000:])
            lines = r.stdout.splitlines()
            tap = {b: i for i, ln in enumerate(lines) for b in ("AD-11-hold-parity-lane-test", "SEC-redact-linear")
                   if re.match(r"ok \d+ - %s$" % re.escape(b), ln)}
            for label, case in (("hold_parity", "AD-11-hold-parity-lane-test"), ("redact", "SEC-redact-linear")):
                at = [i for i, ln in enumerate(lines) if ln.startswith("#   [%s] " % label)]
                self.assertEqual(len(at), 1, r.stdout[-4000:])
                self.assertEqual([i for i in tap.values() if at[0] < i][:1], [tap[case]], r.stdout[-4000:])
                self.assertFalse(re.search(r"(?m)^#   %s: " % label, r.stdout), r.stdout[-4000:])
        finally:
            shutil.rmtree(tmp)

    def test_a_run_stopped_in_a_case_prints_its_notes(self):
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosbk-"))
        try:
            r, _, _, _ = self.run_runner(tmp, self.case_paths(["AT-RN-runner-hygiene"]), kill=True)
            self.assertEqual(r.returncode, 130, r.stdout[-4000:] + r.stderr[-2000:])
            lines = r.stdout.splitlines()
            at = [i for i, ln in enumerate(lines) if ln == "# stopped in case 1 - AT-RN-01..05; its notes so far:"]
            self.assertEqual(len(at), 1, r.stdout[-4000:])
            self.assertRegex(lines[at[0] + 1] if at[0] + 1 < len(lines) else "", r"\A#   \S", r.stdout[-4000:])
            self.assertFalse([ln for ln in lines if re.match(r"(not ok|ok) \d+ - ", ln)], r.stdout[-4000:])
        finally:
            shutil.rmtree(tmp)

    def test_a_start_up_leak_ends_the_run_before_its_cases(self):
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosbs-"))
        try:
            r, _, said, _ = self.run_runner(tmp, self.case_paths(["AT-RN-11-assume-missing"]), start=True)
            self.assertEqual(r.returncode, 2, r.stdout[-4000:] + r.stderr[-2000:])
            self.assertIn("run.pl: refused: the runner holds STORE_START_PROBE in its own environment as its cases start "
                          "(names HOME-GUARD drops; a start-up step set them)\n", r.stderr)
            self.assertFalse(re.search(r"(?m)^(not ok|ok) \d+ - ", r.stdout), r.stdout[-4000:])
            self.assertEqual(len(said), 1, said)
        finally:
            shutil.rmtree(tmp)

    def test_real_homes_in_the_drive_form(self):
        for prof in ("/c/winkit/w/iso/home", "/c/Users/John Smith"):
            tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosbd-"))
            try:
                r, _, _, _ = self.run_runner(tmp, self.case_paths(["AT-RN-runner-hygiene"]), env={"ISOLATE_REAL_PROFILE": prof})
                self.assertEqual(r.returncode, 0, prof + "\n" + r.stdout[-4000:] + r.stderr[-2000:])
                self.assertRegex(r.stdout, r"(?m)^ok 1 - AT-RN-01..05$", prof)
            finally:
                shutil.rmtree(tmp)

    def test_a_parallel_step_of_sandboxed_children_on_a_slow_host(self):
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosbp-"))
        try:
            r, _, _, _ = self.run_runner(tmp, self.case_paths(["AT-RN-runner-hygiene"]), pause=True)
            self.assertEqual(r.returncode, 0, r.stdout[-4000:] + r.stderr[-2000:])
            self.assertRegex(r.stdout, r"(?m)^ok 1 - AT-RN-01..05$")
            # the pause came after each of the step's two children (the refused steps start none)
            with open(os.path.join(tmp, "paused.tsv")) as f:
                self.assertEqual(len(f.readlines()), 2)
        finally:
            shutil.rmtree(tmp)

    PL = "a parallel step of sandboxed children alone"
    PL_COPY_NOTE = ("#   child_guard: no real symlinks here: the parallel step's trace file is a copy of its stand-in "
                    "(`ln -s` made no link), so no link was checked")
    HYGIENE = os.path.join(os.path.realpath(REPO), "tests", "helper", "cases", "core", "AT-RN-runner-hygiene")

    def one_step_case(self, tmp, case_id, names, needs=True, inner=()):
        """a case folder in tmp with only AT-RN-runner-hygiene's steps named (as its case.json has
        them; needs=False drops their step needs) and copies of its inner case folders named, so a
        test of one step runs that step alone, none of the others' children: its path"""
        with open(os.path.join(self.HYGIENE, "case.json")) as f:
            steps = {s["name"]: s for s in json.load(f)["steps"]}
        d = os.path.join(tmp, "case-" + case_id)
        os.makedirs(d)
        for n in inner:
            shutil.copytree(os.path.join(self.HYGIENE, n), os.path.join(d, n), symlinks=True)
        picked = [dict(steps[n]) for n in names]
        if not needs:
            for s in picked:
                s.pop("needs", None)
        with open(os.path.join(d, "case.json"), "w") as f:
            json.dump({"id": case_id, "steps": picked}, f)
        return d

    def test_a_parallel_step_where_ln_makes_no_link(self):
        """parallel_plants' trace file where the shell's `ln -s` makes no link (Git Bash: a copy),
        as the PC ran it. Before, the step wanted a link on every host and failed there
        ('left no link at its trace file'); a Mac run never saw it, since /bin/ln links even under
        --assume-missing symlinks. Now a link must resolve to the stand-in on every host; where
        links are made nothing else passes; where none are, the copy passes with a note, and
        nothing made, other bytes, a child that did not say 'planted', a first child that did not
        skip (the linking child's `ln` then says "File exists") or a link elsewhere fail. Run on
        the child_guard step alone, so no other step's children make it flaky."""
        am = ["--assume-missing", "symlinks"]
        pl = re.escape(self.PL)
        rows = [  # (ln stand-in, words, passes, the error lines wanted, as patterns)
            ("", am, True, []),
            ("copy", am, True, []),
            ("copy", [], False, [pl + " left no link at its trace file"]),
            ("none", am, False, [pl + " left nothing at its trace file"]),
            ("other", am, False, [pl + " left neither a link nor a copy of its stand-in at its trace file"]),
            ("silent", am, False, [pl + re.escape(": its child %d did not say 'planted' (it did not run its plant to the end): ''" % k)
                                   for k in (1, 2)]),
            ("noskip", am, False, [pl + r": its linking child wrote to stderr: 'ln: failed to create symbolic link '\S+/trace-pl\.log': "
                                   r"File exists\\x0a'"]),
            ("wrong", am, False, [pl + r" left a link at its trace file to \S+/trace-pl\.log\.x, not to its stand-in"]),
        ]
        for ln, words, passes, err in rows:
            with self.subTest(ln=ln or "real", words=words):
                tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosbn-"))
                try:
                    case = self.one_step_case(tmp, "T-child-guard", ["isolation: child_guard"])
                    r, _, _, _ = self.run_runner(tmp, words + [case], ln=ln)
                    out = r.stdout[-4000:] + r.stderr[-2000:]
                    self.assertEqual(r.returncode, 0 if passes else 1, out)
                    self.assertRegex(r.stdout, r"(?m)^%s 1 - T-child-guard$" % ("ok" if passes else "not ok"), out)
                    blocks, _ = _blocks(r.stdout)
                    lines = dict(blocks)["T-child-guard"]
                    # the stand-in ran in both children of the step (the refused steps start none)
                    if ln:
                        with open(os.path.join(tmp, "ln.tsv")) as f:
                            self.assertEqual(len(f.readlines()), 2, out)
                    # the note where the copy was checked: a copy on a host told it has no links
                    self.assertEqual(self.PL_COPY_NOTE in lines, ln in ("copy", "silent", "noskip") and words == am, out)
                    mine = [x for x in lines if self.PL in x]
                    self.assertEqual(len(mine), len(err), out)
                    for x, e in zip(mine, err):
                        self.assertRegex(x, r"\A#   isolation: child_guard: " + e + r"\Z", out)
                finally:
                    shutil.rmtree(tmp)

    def test_steps_07_and_08_where_their_needs_are_missing(self):
        """AT-RN-01..05's steps AT-RN-07 (needs os-sandbox) and AT-RN-08 (needs symlinks) on a host
        that lacks those needs, as the PC: each is listed as a step not run, with the standard line
        the verdict counts. Before, each ran and returned at once with a note of its own ('its
        plants were not run'), which no count saw (on the PC). The same steps with no step needs
        fail on such a host instead of noting it."""
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosb78-"))
        try:
            miss = ["--assume-missing", "os-sandbox,symlinks"]
            case = self.one_step_case(tmp, "T-rn07-08", ["AT-RN-07", "AT-RN-08"])
            r, _, _, _ = self.run_runner(tmp, miss + [case])
            out = r.stdout[-4000:] + r.stderr[-2000:]
            self.assertEqual(r.returncode, 0, out)
            self.assertEqual(dict(_blocks(r.stdout)[0])["T-rn07-08"],
                             ["#   not run here: step 1 (AT-RN-07) (needs os-sandbox)", "#   not run here: step 2 (AT-RN-08) (needs symlinks)"], out)
            self.assertRegex(r.stdout, r"(?m)^# steps not run here \(their needs\): 2$", out)
            bare = self.one_step_case(tmp, "T-rn07-08-bare", ["AT-RN-07", "AT-RN-08"], needs=False)
            r, _, _, _ = self.run_runner(os.path.join(tmp, "bare"), miss + [bare])
            out = r.stdout[-4000:] + r.stderr[-2000:]
            self.assertEqual(r.returncode, 1, out)
            self.assertEqual(dict(_blocks(r.stdout)[0])["T-rn07-08-bare"],
                             ['#   AT-RN-07: AT-RN-07 plants sandboxed children: its step needs "os-sandbox", which this host lacks',
                              '#   AT-RN-08: AT-RN-08 plants links: its step needs "symlinks", which this host lacks'], out)
        finally:
            shutil.rmtree(tmp)

    def test_a_repo_tmp_swapped_between_steps_under_windows_rename(self):
        """AT-RN-10's swap of the --repo-tmp folder between two steps (_rn10/d) under Windows' rule
        for a folder's rename (OPEN_RENAME_PM: refused while a file in it is open), with no OS
        sandbox and no real links, as on the PC. Its mid-run swap (_rn10/b) is a step's own move of
        the folder that holds its open output files, which Windows refuses, so its pin was never
        reached there; the move between steps, with no step running, is let through and the
        folder's pin refuses the next start. The same swap while a sandboxed step waits (it holds
        its output files open) is refused under the fake, so the fake tells the two apart. Run on
        the AT-RN-10 step alone, so no other step's children make it flaky."""
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosbr-"))
        try:
            # the stand-in itself: a folder with an open file is not moved, then it is
            lib = os.path.join(tmp, "self")
            os.makedirs(os.path.join(lib, "d"))
            log = os.path.join(tmp, "self.tsv")
            with open(os.path.join(lib, "OpenRename.pm"), "w") as f:
                f.write(OPEN_RENAME_PM.replace("@LOG@", log))
            move = ["/usr/bin/perl", "-I" + lib, "-MOpenRename", "-e", "exit(rename($ARGV[0], $ARGV[1]) ? 0 : 1)",
                    os.path.join(lib, "d"), os.path.join(lib, "d2")]
            with open(os.path.join(lib, "d", "held"), "w"):
                self.assertEqual(subprocess.run(move).returncode, 1)
            self.assertTrue(os.path.isdir(os.path.join(lib, "d")))
            self.assertEqual(subprocess.run(move).returncode, 0)
            with open(log) as f:
                self.assertEqual([ln.split("\t")[1] for ln in f.read().splitlines()], ["0", "1"])
            for held in (False, True):
                with self.subTest(held=held):
                    run = os.path.join(tmp, "run-held" if held else "run")
                    os.makedirs(run)
                    case = self.one_step_case(run, "T-rn10", ["AT-RN-10"], inner=["_rn10"])
                    if held:
                        # _rn10/d's first step as a sandboxed shell wait (_rn10/c/1's), not wait_go
                        d = os.path.join(case, "_rn10", "d", "case.json")
                        with open(d) as f:
                            inner = json.load(f)
                        self.assertEqual(inner["steps"][0], {"lib": "wait_go", "args": {"tmp": "$TMP"}})
                        inner["steps"][0] = {"exec": ["/bin/sh", "$CASE/../wait-swap.sh", "$TMP"], "expect": {"exit": 0}}
                        with open(d, "w") as f:
                            json.dump(inner, f)
                    r, _, _, _ = self.run_runner(run, ["--assume-missing", "symlinks", case], open_rename=True)
                    out = r.stdout[-4000:] + r.stderr[-2000:]
                    self.assertEqual(r.returncode, 1 if held else 0, out)
                    self.assertRegex(r.stdout, r"(?m)^%s 1 - T-rn10$" % ("not ok" if held else "ok"), out)
                    with open(os.path.join(run, "renames.tsv")) as f:
                        rows = [ln.split("\t") for ln in f.read().splitlines()]
                    mine = [x for x in rows if os.path.basename(x[0]) == "rtd"]
                    if held:
                        # every try of the move found the waiting step's files open and was refused
                        self.assertTrue(mine and all(x[1] == "0" and len(x) > 2 for x in mine), rows)
                        self.assertIn("#   AT-RN-10: a --repo-tmp swapped between steps: its move with no step running was refused: "
                                      "Permission denied", dict(_blocks(r.stdout)[0])["T-rn10"], out)
                    else:
                        # the between-steps move went through the stand-in once, with nothing open in it
                        self.assertEqual([x[1:] for x in mine], [["1"]], rows)
        finally:
            shutil.rmtree(tmp)

    def test_a_repo_tmp_swapped_mid_run_refused_by_windows(self):
        """AT-RN-10's mid-run swap (_rn10/b) where Windows refuses its step's move of the --repo-tmp
        folder, as on the PC: WINDOWS_MOVE_PM reads AT-RN-10's check as a Windows Perl's, and a
        stand-in mv in the copied swap-base.sh refuses the move with Git Bash mv's words (or none).
        The step prints mv's own error on stderr (`move refused: ...`, quoted on its failure line),
        and only an open-file refusal, EACCES or EBUSY in Git Bash's words, gives the listed note,
        with mv's words on the next line; any other error, or no words at all, fails the case with
        a line naming it. Before, the step dropped mv's error and every refusal gave the note. Run
        on the AT-RN-10 step alone, with no real links, as on the PC."""
        note = "#   AT-RN-10: Windows refused the --repo-tmp folder's move itself (step 1: exit 3): the pin was not reached"
        fail = ("#   AT-RN-10: a --repo-tmp swapped mid-run: Windows refused the folder's move (step 1: exit 3) with no "
                "open-file error (Permission denied, Device or resource busy): ")
        rows = [  # (mv's stand-in error, '' for none; passes)
            ("Permission denied", True),
            ("Device or resource busy", True),
            ("No such file or directory", False),
            ("", False),
        ]
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runwmv-"))
        try:
            for n, (err, passes) in enumerate(rows):
                with self.subTest(err=err):
                    run = os.path.join(tmp, "r%d" % n)
                    os.makedirs(run)
                    case = self.one_step_case(run, "T-rn10b", ["AT-RN-10"], inner=["_rn10"])
                    # mv's stand-in names its words' folders as it was given them (the real one's
                    # `cannot move 'A' to 'B'`), so the line also shows the step moves by name
                    mv = os.path.join(run, "mv.sh")
                    with open(mv, "w") as f:
                        f.write("#!/bin/sh\n" + ("echo \"mv: cannot move '$1' to '$2': %s\" >&2\n" % err if err else "")
                                + "exit 1\n")
                    sw = os.path.join(case, "_rn10", "swap-base.sh")
                    with open(sw) as f:
                        src = f.read()
                    self.assertEqual(src.count("/bin/mv "), 1, src)
                    with open(sw, "w") as f:
                        f.write(src.replace("/bin/mv ", "/bin/sh '%s' " % mv))
                    r, _, _, _ = self.run_runner(run, ["--assume-missing", "symlinks", case], windows_move=True)
                    out = r.stdout[-4000:] + r.stderr[-2000:]
                    own = dict(_blocks(r.stdout)[0]).get("T-rn10b", [])
                    said = "mv: cannot move 'rt' to 'rt-old': " + err
                    if passes:
                        self.assertEqual(r.returncode, 0, out)
                        self.assertRegex(r.stdout, r"(?m)^ok 1 - T-rn10b$", out)
                        self.assertIn(note, own, out)
                        self.assertEqual(own[own.index(note) + 1:own.index(note) + 2],
                                         ["#   AT-RN-10: mv's own words on that move (a folder holding an open file): " + said], out)
                        self.assertFalse([x for x in own if x.startswith(fail)], out)
                    else:
                        self.assertEqual(r.returncode, 1, out)
                        self.assertRegex(r.stdout, r"(?m)^not ok 1 - T-rn10b$", out)
                        self.assertNotIn(note, own, out)
                        self.assertIn(fail + ("mv said: " + said if err else "mv said nothing"), own, out)
                        self.assertFalse([x for x in own if "mv's own words" in x], out)
        finally:
            shutil.rmtree(tmp)

    @unittest.skipUnless(sys.platform == "darwin", "macOS's own temp folder; Linux and Git Bash default to /tmp")
    def test_a_repo_tmp_swap_under_the_host_default_temp_folder(self):
        """AT-RN-10 alone with TMPDIR in macOS's default temp folder, as `getconf
        DARWIN_USER_TEMP_DIR` names it (/var/folders/<2>/<30>/T), and by its /private/var spelling.
        Before, its swaps of the --repo-tmp folder (_rn10/b mid-run, _rn10/d between steps, each a
        link to the moved folder) were refused by HOME-GUARD ("is not under a temp folder") before
        the folder's pin was reached: the child run's own TMPDIR lies in its case folder, and the
        moved folder beside it lay under no temp folder HOME-GUARD knew (under a TMPDIR in /tmp,
        /tmp held it). Now the host's own temp folder is one of HOME-GUARD's (homeguard::HOST_TEMP),
        so each swap meets the pin, as under /tmp."""
        host = subprocess.run(["/usr/bin/getconf", "DARWIN_USER_TEMP_DIR"], capture_output=True, text=True,
                              timeout=30).stdout.strip().rstrip("/")
        self.assertTrue(host.startswith("/var/folders/"), host)
        for base in (host, "/private" + host):
            with self.subTest(tmpdir=base):
                tmp = tempfile.mkdtemp(prefix="iso-runnosbt-", dir=base)
                try:
                    self.assertTrue(tmp.startswith(base + "/"), tmp)
                    case = self.one_step_case(tmp, "T-rn10", ["AT-RN-10"], inner=["_rn10"])
                    r, _, _, _ = self.run_runner(tmp, [case])
                    out = r.stdout[-4000:] + r.stderr[-2000:]
                    self.assertEqual(r.returncode, 0, out)
                    self.assertRegex(r.stdout, r"(?m)^ok 1 - T-rn10$", out)
                    self.assertNotIn("is not under a temp folder", r.stdout, out)
                finally:
                    shutil.rmtree(tmp)

    def test_a_case_that_leaves_a_dropped_name_fails(self):
        tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-runnosbl-"))
        try:
            r, _, _, _ = self.run_runner(tmp, self.case_paths(["AD-11-hold-parity-lane-test", "AT-RN-11-assume-missing"]), leak=True)
            self.assertEqual(r.returncode, 1, r.stdout[-4000:] + r.stderr[-2000:])
            blocks, _ = _blocks(r.stdout)
            self.assertEqual([b[0] for b in blocks], ["AD-11-hold-parity-lane-test", "AT-RN-11"], r.stdout[-4000:])
            self.assertRegex(r.stdout, r"(?m)^not ok 1 - AD-11-hold-parity-lane-test\n#   the case left STORE_LEAK_PROBE in the runner's own "
                             r"environment \(names HOME-GUARD drops\)$")
            # the name went back: the next case, which starts child runs, passes
            self.assertRegex(r.stdout, r"(?m)^ok 2 - AT-RN-11 ")
        finally:
            shutil.rmtree(tmp)


@unittest.skipIf(os.name == "nt", "the forms are POSIX paths")
class SpacedHome(unittest.TestCase):
    """Review: a real home whose path holds a blank (a Windows profile such as
    C:\\Users\\John Smith; a kit may make the user's profile a real home on the PC). Both twins read
    `--x=<home>/k`, `a=b,<home>/k`, `"<home>"/x` and the other forms that name a path after a
    separator as a path in that home, without cutting it at the blank, and agree on every form
    (word_forms; _segments). Modelled in a child process whose HOME is a stand-in home with a
    blank (each twin counts the HOME it loads with a real home), never this account's."""

    CODE_PY = textwrap.dedent(r'''
        import json, os, sys
        sys.path.insert(0, sys.argv[1])
        import isolate as I
        cwd = sys.argv[2]
        out = {}
        for v in sys.argv[3:]:
            forms = I.word_forms(v, dict(os.environ), cwd, True)
            out[v] = {"forms": sorted(set(forms)), "home": sorted({h for h in map(I.in_real_home, forms) if h})}
        print(json.dumps(out))
    ''')
    CODE_PL = r'''
        require JSON::PP;
        my $cwd = shift @ARGV;
        my %out;
        for my $v (@ARGV) {
            my $forms = Isolate::word_forms($v, { %ENV }, $cwd, 1);
            my %f = map { $_ => 1 } @$forms;
            my %h = map { $_ => 1 } grep { defined } map { Isolate::in_real_home($_) } @$forms;
            $out{$v} = { forms => [sort keys %f], home => [sort keys %h] };
        }
        print JSON::PP->new->canonical->encode(\%out), "\n";
    '''

    def setUp(self):
        self.tmp = os.path.realpath(tempfile.mkdtemp(prefix="iso-spaced-"))
        self.h = os.path.join(self.tmp, "Users", "John Smith")
        self.work = os.path.join(self.tmp, "work")
        for p in (os.path.join(self.h, ".claude"), os.path.join(self.tmp, "Users", "John Smithy"), self.work):
            os.makedirs(p)

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def twins(self, forms):
        env = dict(os.environ, HOME=self.h, USERPROFILE=self.h)
        env.pop("ISOLATE_REAL_PROFILE", None)
        py = subprocess.run([sys.executable, "-I", "-B", "-c", self.CODE_PY, LIB, self.work] + forms, env=env, capture_output=True, timeout=60)
        self.assertEqual(py.returncode, 0, py.stderr)
        pl = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-MIsolate", "-e", self.CODE_PL, self.work] + forms,
                            env=env, capture_output=True, timeout=60)
        self.assertEqual(pl.returncode, 0, pl.stderr)
        import json
        return json.loads(py.stdout), json.loads(pl.stdout)

    def test_forms(self):
        h, t = self.h, self.tmp
        named = ["--x={}/k".format(h), "a=b,{}/k".format(h), '"{}"/x'.format(h), "'{}/k'".format(h),
                 '--log-dir="{}/x"'.format(h), "{}/k".format(h), "a=b,{}/k,c=d".format(h), "x {}/k".format(h),
                 "--root {}/.claude".format(h), "/usr/bin:{}/bin".format(h), "--x=~/k", "../Users/John Smith/k",
                 # quotes taken out: read as the home too (fail closed)
                 '"{}/Users/John" Smith'.format(t)]
        others = ["--x={}/Users/John".format(t), "a=b,{}/Users/John Smithy/k".format(t),
                  "--x={}/k".format(self.work), "John Smith/k", "a sentence with words in it"]
        py, pl = self.twins(named + others)
        for v in named + others:
            with self.subTest(form=v):
                self.assertEqual(py[v], pl[v])
                self.assertEqual(py[v]["home"], [h] if v in named else [], py[v])

    def test_rule(self):
        """The forms the AT-RN self-test plants (guard_form_plants) are refused for the real home."""
        h = self.h
        CODE = textwrap.dedent(r'''
            import json, os, sys
            sys.path.insert(0, sys.argv[1])
            import isolate as I
            work, h = sys.argv[2:4]
            e = {"HOME": os.path.join(work, "home"), "PATH": "/usr/bin:/bin"}
            out = [I.root_problems(dict(e, SOME="a=b,{}/k".format(h)), [work], None, work),
                   I.root_problems(dict(e, SOME='"{}"/x'.format(h)), [work], None, work),
                   I.root_problems(e, [work], ["/usr/bin/perl", "x", "--x={}/k".format(h)], work)]
            print(json.dumps(out))
        ''')
        env = dict(os.environ, HOME=h, USERPROFILE=h)
        env.pop("ISOLATE_REAL_PROFILE", None)
        r = subprocess.run([sys.executable, "-I", "-B", "-c", CODE, LIB, self.work, h], env=env, capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, r.stderr)
        import json
        for why in json.loads(r.stdout):
            self.assertTrue(any("lies in the real home {}".format(h) in w for w in why), why)


@unittest.skipIf(os.name == "nt", "the end-to-end child uses /bin/sh")
class EndToEnd(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="iso-e2e-")
        self.before = ISO.settings_state()
        self.fh = os.path.join(self.tmp, "standin-home")
        os.makedirs(os.path.join(self.fh, ".claude"))
        os.makedirs(os.path.join(self.fh, ".local", "bin"))
        with open(os.path.join(self.fh, ".claude", "settings.json"), "w") as f:
            f.write(KEEP)
        claude = os.path.join(self.fh, ".local", "bin", "claude")
        with open(claude, "w") as f:
            f.write("#!/bin/sh\nprintf x > '{}'\n".format(os.path.join(self.tmp, "standin-claude-ran")))
        os.chmod(claude, 0o755)
        self.plant = os.path.join(self.tmp, "plant-root")
        os.makedirs(self.plant)
        with open(os.path.join(self.plant, "hook.sh"), "w") as f:
            f.write("printf ran > '{}'\n".format(os.path.join(self.tmp, "plant-ran")))

    def tearDown(self):
        link = os.path.join(self.tmp, "iso", "link-home")
        if os.path.islink(link):
            os.unlink(link)
        shutil.rmtree(self.tmp)
        self.assertEqual(ISO.settings_state(), self.before, "a real home's .claude/settings.json changed")

    def child_env(self):
        e = ISO.strip_names(dict(os.environ))
        e.update(HOME=self.fh, USERPROFILE=self.fh, XDG_CONFIG_HOME=os.path.join(self.fh, ".config"))
        e["PATH"] = os.path.join(self.tmp, "nobin") + os.pathsep + "/usr/bin:/bin"
        return e

    def test_the_incident_write_never_starts(self):
        script = os.path.join(self.tmp, "child.py")
        with open(script, "w") as f:
            f.write(CHILD)
        r = subprocess.run([sys.executable, "-I", "-B", script, LIB, self.fh, self.tmp, self.plant], env=self.child_env(),
                           capture_output=True, text=True, timeout=120)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        lines = r.stdout.splitlines()
        self.assertEqual([ln for ln in lines if ln.startswith("STARTED")], [], r.stdout)
        refused = [ln.split(" |")[0][len("REFUSED "):] for ln in lines if ln.startswith("REFUSED")]
        self.assertEqual(len(refused), 9 + 13 + 1, r.stdout)
        self.assertIn("GOOD 0 1", lines, r.stdout)
        self.assertIn("OPTIN []", lines, r.stdout)
        with open(os.path.join(self.fh, ".claude", "settings.json")) as f:
            self.assertEqual(f.read(), KEEP)
        for f in ("plant-ran", "standin-claude-ran"):
            self.assertFalse(os.path.exists(os.path.join(self.tmp, f)), f)
        self.assertFalse(os.path.exists(os.path.join(self.fh, "marker")))


@unittest.skipIf(os.name == "nt", "the watch driver runs under MSYS Perl, not this Python's")
class WatchDriver(unittest.TestCase):
    def test_driver_child_sees_no_claude_names(self):
        """run-watch.pl, started with CLAUDE_CONFIG_DIR, CLAUDECODE, CLAUDE_CODE_* and ANTHROPIC_*
        set (in a fake home), runs ISO-01: its child sees none, and its claude call hits the stub."""
        tmp = tempfile.mkdtemp(prefix="iso-watch-")
        try:
            cfg = os.path.join(tmp, "cfg")
            os.makedirs(cfg)
            e = ISO.env(os.path.join(tmp, "iso"))
            e.update(CLAUDE_CONFIG_DIR=cfg, CLAUDECODE="1", CLAUDE_CODE_ENTRYPOINT="cli", ANTHROPIC_API_KEY="x", TMPDIR=tmp)
            drv = os.path.join(REPO, "tests", "helper", "cases", "watch", "_driver", "run-watch.pl")
            case = os.path.join(REPO, "tests", "helper", "cases", "watch", "ISO-01-driver-env")
            r = subprocess.run(["/usr/bin/perl", drv, case], env=e, capture_output=True, text=True, timeout=300)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertRegex(r.stdout, r"(?m)^ok - ISO-01-driver-env$")
            self.assertEqual(os.listdir(cfg), [])
        finally:
            shutil.rmtree(tmp)

    def test_iso01_without_an_os_sandbox(self):
        """ISO-01 on a host with no OS write sandbox (Windows: the driver's $SANDBOX is none) skips
        its sandbox steps (needs os-sandbox) and their checks, and passes; before, it failed
        there on the writes no sandbox held, and on its USERPROFILE check, which compared the
        child's Windows spelling (C:\\msys\\...\\home) with the POSIX one. Faked here as Git Bash's
        perl (fake_msys_pm), with Isolate::sandbox_kind answering none."""
        tmp = tempfile.mkdtemp(prefix="iso-nosbx-")
        try:
            lib = os.path.join(tmp, "lib")
            os.makedirs(lib)
            with open(os.path.join(lib, "NoSandbox.pm"), "w") as f:
                f.write(fake_msys_pm("NoSandbox", "require Isolate;", "*Isolate::sandbox_kind = sub { return undef };"))
            e = ISO.env(os.path.join(tmp, "iso"))
            e.update(TMPDIR=tmp)
            drv = os.path.join(REPO, "tests", "helper", "cases", "watch", "_driver", "run-watch.pl")
            case = os.path.join(REPO, "tests", "helper", "cases", "watch", "ISO-01-driver-env")
            r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-I", lib, "-MNoSandbox", drv, case],
                               env=e, capture_output=True, text=True, timeout=300)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertRegex(r.stdout, r"(?m)^ok - ISO-01-driver-env$")
            self.assertEqual(len(re.findall(r"(?m)^#   not run here: step \d+ \w+ \(needs os-sandbox: no OS write sandbox here", r.stdout)), 4,
                             r.stdout)
        finally:
            shutil.rmtree(tmp)

    @unittest.skipUnless(sys.platform == "darwin", "macOS always has sandbox-exec; elsewhere a missing sandbox is a skip")
    def test_a_macos_host_without_its_sandbox_fails_iso01(self):
        """On macOS the OS write sandbox (sandbox-exec) is always there, so a run that finds none
        is broken, not a host to skip on: os-sandbox counts as met there, ISO-01's sandbox steps
        run and its checks of them fail (they write only in the driver's work folder). Before, the
        need counted as missing on any host without one, and ISO-01 passed with 4 steps not run."""
        tmp = tempfile.mkdtemp(prefix="iso-macnosbx-")
        try:
            lib = os.path.join(tmp, "lib")
            os.makedirs(lib)
            with open(os.path.join(lib, "MacNoSandbox.pm"), "w") as f:
                f.write("package MacNoSandbox;\nrequire Isolate;\nno warnings qw(redefine once);\n"
                        "*Isolate::sandbox_kind = sub { return undef };\n1;\n")
            e = ISO.env(os.path.join(tmp, "iso"))
            e.update(TMPDIR=tmp)
            drv = os.path.join(REPO, "tests", "helper", "cases", "watch", "_driver", "run-watch.pl")
            case = os.path.join(REPO, "tests", "helper", "cases", "watch", "ISO-01-driver-env")
            r = subprocess.run(["/usr/bin/perl", "-I", os.path.join(REPO, "tests", "helper"), "-I", lib, "-MMacNoSandbox", drv, case],
                               env=e, capture_output=True, text=True, timeout=300)
            self.assertNotEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertRegex(r.stdout, r"(?m)^not ok - ISO-01-driver-env")
            self.assertNotIn("needs os-sandbox", r.stdout)
        finally:
            time.sleep(1.5)    # a step's late writer, unreaped without the sandbox, ends in its second
            shutil.rmtree(tmp)


if __name__ == "__main__":
    unittest.main()
