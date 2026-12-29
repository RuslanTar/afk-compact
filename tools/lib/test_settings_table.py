"""Tests of the native helper's settings table (tools/build SETTINGS_RS, made from the Perl helper's
settings.pm by tools/lib/settings-table.pl):
- the committed file is what tools/build renders, and a changed settings.pm changes it;
- the dump refuses a new or lost `our` table, and a table that names no key;
- the sources and their order (tools/build SETTINGS_SOURCES), which settings.pm holds as code, are
  what its resolve() does, for every key over every set of sources given a value.
The Perl runs in a staged copy of the helper with a home of its own and the consent-home marker, so
the account's settings are never read."""
import importlib.machinery, importlib.util, itertools, json, os, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
import isolate  # noqa: E402

_loader = importlib.machinery.SourceFileLoader("tools_build_settings", os.path.join(REPO, "tools", "build"))
B = importlib.util.module_from_spec(importlib.util.spec_from_loader("tools_build_settings", _loader))
_loader.exec_module(B)

# stdin: [{"key", "flag"?, "env"?, "settings"?}, ...]; stdout: [[value as text, source], ...]
RESOLVE = r"""
use strict; use warnings; use utf8;
my $root = shift @ARGV;
unshift @INC, "$root/helper/lib";
require "$_.pm" for qw(util jsonc ctx spec settings paths);
ctx::init("$root/helper");
my $brand = ctx::brand();
local $/;
my $file = "$ENV{HOME}/.claude/settings.json";
my @out;
for my $q (@{ jsonc::decode(scalar <STDIN>) }) {
    my $k = $q->{key};
    my $name = 'CLAUDE_PLUGIN_OPTION_' . uc $k;
    delete $ENV{$name};
    $ENV{$name} = $q->{env} if exists $q->{env};
    open(my $fh, '>', $file) or die "$file: $!";
    print $fh jsonc::encode_bytes({ pluginConfigs => { "$brand\@m" => { options => exists $q->{settings} ? { $k => $q->{settings} } : {} } } });
    close $fh;
    my $r = settings::resolve(exists $q->{flag} ? { $k => $q->{flag} } : {});
    push @out, ["$r->{values}{$k}", $r->{source}{$k}];
    delete $ENV{$name};
}
binmode STDOUT;
print jsonc::encode_bytes(\@out);
"""


class Table(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.doc = B.settings_table()

    def lib(self, edit):
        """A copy of helper/lib whose settings.pm is edit(text)."""
        d = tempfile.mkdtemp(prefix="settings-table-")
        self.addCleanup(shutil.rmtree, d)
        lib = os.path.join(d, "lib")
        shutil.copytree(os.path.join(REPO, B.SETTINGS_LIB), lib)
        p = os.path.join(lib, "settings.pm")
        with open(p, encoding="utf-8") as f:
            old = f.read()
        new = edit(old)
        self.assertNotEqual(new, old, "the plant changed nothing")
        with open(p, "w", encoding="utf-8") as f:
            f.write(new)
        return lib

    def dump(self, lib):
        """(exit, stderr) of the dump over lib."""
        r = subprocess.run([shutil.which("perl") or "/usr/bin/perl", os.path.join(REPO, B.SETTINGS_DUMP), lib],
                           capture_output=True, text=True, env={"PATH": os.environ["PATH"], "LC_ALL": "C"})
        return r.returncode, r.stderr

    def test_committed_file_is_the_render(self):
        with open(os.path.join(REPO, B.SETTINGS_RS), encoding="utf-8") as f:
            self.assertEqual(f.read(), B.settings_rs(self.doc))

    def test_a_changed_default_or_class_changes_the_render(self):
        for a, b in (("'num',  600000, ", "'num',  600001, "), ("'path'],    # state folder", "'drop'],    # state folder")):
            doc = B.settings_table(self.lib(lambda s, a=a, b=b: s.replace(a, b)))
            self.assertNotEqual(B.settings_rs(doc), B.settings_rs(self.doc))

    def test_the_dump_refuses_a_table_it_does_not_know(self):
        for edit, want in (
                (lambda s: s.replace("our %ONOFF =", "our %NEWRULE = (stall_min => 1);\nour %ONOFF ="), "does not know: %NEWRULE"),
                (lambda s: s.replace("our %ONOFF =", "my %ONOFF ="), "no longer has %ONOFF"),
                (lambda s: s.replace("our %ONOFF = (rulings_pages", "our %ONOFF = (rulings_page"), "%ONOFF names no key"),
                (lambda s: s.replace("'root' => 'handoff_root'", "'root' => 'handof_root'"), "%FLAG_ALIAS: root name no key")):
            code, err = self.dump(self.lib(edit))
            self.assertNotEqual(code, 0)
            self.assertIn(want, err)

    def test_sources_are_what_resolve_does(self):
        d = os.path.realpath(tempfile.mkdtemp(prefix="settings-resolve-"))
        self.addCleanup(shutil.rmtree, d)
        root = os.path.join(d, "plugin")
        for part in ("helper", ".claude-plugin", "assets"):
            shutil.copytree(os.path.join(REPO, "plugin", part), os.path.join(root, part))
        for mark in (".store-test-stage", ".test-consent-home"):
            with open(os.path.join(root, mark), "w", encoding="utf-8") as f:
                f.write("test stage\n")
        env = isolate.env(d)
        env["STORE_TEST_MODE"] = "1"
        os.makedirs(os.path.join(env["HOME"], ".claude"), exist_ok=True)
        with open(os.path.join(d, "resolve.pl"), "w", encoding="utf-8") as f:
            f.write(RESOLVE)
        ask, want = [], []
        for k in self.doc["keys"]:
            order = [s.lower() for s in B.SETTINGS_SOURCES[k["rule"]]]
            value = {"num": "7", "bool": "true", "dir": "/x", "file": "/x"}.get(k["type"]) or (k["options"] or ["x"])[0]
            for n in range(4):
                for given in itertools.combinations(("flag", "env", "settings"), n):
                    if k["rule"] == "tighten":
                        # one source strict and the others loose: the strict one wins, whichever it is
                        for strict in given:
                            ask.append(dict({s: k["tighten"][0] for s in given}, key=k["key"], **{strict: k["tighten"][-1]}))
                            want.append([k["tighten"][-1], strict])
                        continue
                    ask.append(dict({s: value for s in given}, key=k["key"]))
                    want.append(next(s for s in order if s in given or s == "default"))
        r = subprocess.run([shutil.which("perl") or "/usr/bin/perl", os.path.join(d, "resolve.pl"), root],
                           input=json.dumps(ask).encode(), capture_output=True, env=env, cwd=d, timeout=80)
        self.assertEqual(r.returncode, 0, r.stderr.decode("utf-8", "replace"))
        got = json.loads(r.stdout)
        self.assertEqual(len(got), len(want))
        for q, g, w in zip(ask, got, want):
            self.assertEqual(g if isinstance(w, list) else g[1], w, q)


if __name__ == "__main__":
    unittest.main()
