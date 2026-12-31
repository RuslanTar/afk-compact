"""The neutral test names of the plugin options (plugin/helper/lib/testgate.pm opt_env): in test mode the
helper takes STORE_TEST_OPTION_<KEY> for an option whose CLAUDE_PLUGIN_OPTION_<KEY> is not set. An installed
plugin must ignore them, so every form of "no test stage" is held to the answer it gives without them.
Run: python3 -B tools/lib/test_option_names.py"""
import json, os, shutil, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import isolate  # noqa: E402

REAL, NEUTRAL = "CLAUDE_PLUGIN_OPTION_", "STORE_TEST_OPTION_"
MARK = ".store-test-stage"
PERL = shutil.which("perl") or "/usr/bin/perl"
# watch/ctx.pm reads the environment itself for a key the settings it was given leave out
WATCH = r"""
use strict; use warnings;
my ($root) = @ARGV;
unshift @INC, "$root/helper/lib";
require jsonc; require watch::ctx;
my $s = watch::ctx::_settings({ settings => {} });
binmode STDOUT;
print jsonc::encode_bytes({ map { $_ => "$s->{$_}" } grep { defined $s->{$_} } keys %$s });
"""


def value(key, uc):
    """A value of the option that is not its default."""
    t, d = uc.get("type"), uc.get("default")
    if t == "boolean" or d in (True, False, "true", "false"):
        return "false" if str(d).lower() == "true" else "true"
    if t == "number":
        lo, hi = uc.get("min", 0), uc.get("max", 10 ** 6)
        return str(next(n for n in (lo, lo + 1, hi) if n != d))
    words = [w for w in uc.get("options") or [] if w != d]
    return str(words[0]) if words else "/nowhere/" + key


class Names(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.d = os.path.realpath(tempfile.mkdtemp(prefix="option-names-"))
        cls.addClassCleanup(shutil.rmtree, cls.d, True)
        cls.root = os.path.join(cls.d, "plugin")
        shutil.copytree(os.path.join(REPO, "plugin"), cls.root, ignore=shutil.ignore_patterns("node_modules", "tests"))
        with open(os.path.join(cls.root, ".claude-plugin", "plugin.json"), encoding="utf-8") as f:
            cls.config = json.load(f)["userConfig"]
        cls.options = {k: value(k, uc) for k, uc in cls.config.items()}
        cls.script = os.path.join(cls.d, "watch.pl")
        with open(cls.script, "w", encoding="utf-8") as f:
            f.write(WATCH)

    def setUp(self):
        self.unmark()

    def unmark(self):
        p = os.path.join(self.root, MARK)
        if os.path.isdir(p) and not os.path.islink(p):
            os.rmdir(p)
        elif os.path.lexists(p):
            os.unlink(p)

    def mark(self):
        with open(os.path.join(self.root, MARK), "w", encoding="utf-8") as f:
            f.write("test stage\n")

    def call(self, argv, mode, **options):
        env = {k: v for k, v in isolate.env(self.d).items() if not k.startswith("STORE_")}
        if mode is not None:
            env["STORE_TEST_MODE"] = mode
        env.update(options)
        r = subprocess.run(argv, capture_output=True, env=env, cwd=self.d, timeout=120)
        self.assertEqual(r.returncode, 0, r.stderr.decode("utf-8", "replace"))
        return r.stdout, r.stderr.decode("utf-8", "replace")

    def show(self, mode, **options):
        store = next(n for n in os.listdir(os.path.join(self.root, "scripts")) if n.endswith("-store"))
        return self.call([os.path.join(self.root, "scripts", store), "settings", "show", "--json"], mode, **options)

    def watch(self, mode, **options):
        return self.call([PERL, self.script, self.root], mode, **options)

    def named(self, prefix):
        return {prefix + k.upper(): v for k, v in self.options.items()}

    def test_ignored_without_a_test_stage(self):
        neutral = self.named(NEUTRAL)
        plain = {f.__name__: f(None)[0] for f in (self.show, self.watch)}
        target = os.path.join(self.d, "a-file")
        with open(target, "w", encoding="utf-8") as f:
            f.write("test stage\n")
        p = os.path.join(self.root, MARK)
        forms = [("no marker, test mode asked for", "1", None), ("no marker", None, None),
                 ("the marker is a link", "1", lambda: os.symlink(target, p)), ("the marker is a folder", "1", lambda: os.mkdir(p)),
                 ("the marker alone, no STORE_TEST_MODE", None, self.mark), ("the marker with another STORE_TEST_MODE", "true", self.mark)]
        for what, mode, make in forms:
            self.unmark()
            if make:
                make()
            for f in (self.show, self.watch):
                with self.subTest(what, read=f.__name__):
                    out, err = f(mode, **neutral)
                    self.assertEqual(out, plain[f.__name__])
                    if mode == "1" and f == self.show:
                        self.assertRegex(err, r"test switches ignored \(not a test stage\): .*" + NEUTRAL + "WATCHER")

    def test_a_test_stage_reads_them_as_the_real_names(self):
        self.mark()
        plain = self.show("1")[0]
        for f in (self.show, self.watch):
            real, neutral = f("1", **self.named(REAL)), f("1", **self.named(NEUTRAL))
            self.assertEqual(neutral, real)
            self.assertNotEqual(neutral[0], f("1")[0])
        # and by the real names' rules: an option read from the settings file only stays so
        shown = self.show("1", **self.named(NEUTRAL))[0]
        self.assertIn(b'"env"', shown)
        self.assertNotIn(b'"env"', plain)
        self.assertNotIn(b"/nowhere/queue_cmd", shown)

    def test_the_real_name_wins(self):
        self.mark()
        real = {REAL + "STALL_MIN": "71", REAL + "WATCHER": "off"}
        both = dict({NEUTRAL + "STALL_MIN": "72", NEUTRAL + "WATCHER": "shadow"}, **real)
        for f in (self.show, self.watch):
            self.assertEqual(f("1", **both), f("1", **real))
            self.assertIn(b"71", f("1", **both)[0])
        # set to nothing is set too: the option is then unset, whatever the other name says
        self.assertEqual(self.show("1", **{REAL + "STALL_MIN": "", NEUTRAL + "STALL_MIN": "72"})[0], self.show("1")[0])

    def test_the_plugin_holds_no_marker_and_names_it_only_to_read_it(self):
        found, names = [], []
        for base, _, files in os.walk(os.path.join(REPO, "plugin")):
            for n in files:
                if n in (MARK, ".test-consent-home"):
                    found.append(os.path.join(base, n))
                with open(os.path.join(base, n), "rb") as f:
                    if MARK.encode() in f.read():
                        names.append(os.path.relpath(os.path.join(base, n), os.path.join(REPO, "plugin")))
        self.assertEqual(found, [])
        # the gate, the mod's twin of it, the launcher's, and a unit test of the mod; none writes the file
        names = sorted(n for n in names if not n.startswith("tests" + os.sep) and "node_modules" not in n)
        self.assertEqual([n for n in names if not n.endswith("-store")], ["helper/lib/testgate.pm", "hooks/lib/deps.ts"])


if __name__ == "__main__":
    unittest.main()
