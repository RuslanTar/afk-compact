"""Tests of the native helper's allow list of `report` (tools/build SCHEMA_RS, made from the Perl helper's
watch/export_schema.pm by tools/lib/export-schema.pl):
- the committed file is what tools/build renders, and a changed export_schema.pm changes it;
- the dump refuses a class, a form or an `our` table it does not know;
- the export-schema gate over the crate folder finds a row that differs and an `ev` with no row."""
import importlib.machinery, importlib.util, os, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
sys.dont_write_bytecode = True


def tool(name):
    loader = importlib.machinery.SourceFileLoader("tools_" + name, os.path.join(REPO, "tools", name))
    m = importlib.util.module_from_spec(importlib.util.spec_from_loader("tools_" + name, loader))
    loader.exec_module(m)
    return m


B, G = tool("build"), tool("gates")


class Table(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.text = B.schema_rs(B.export_schema())

    def lib(self, a, b):
        """A copy of helper/lib with a replaced by b in export_schema.pm."""
        d = tempfile.mkdtemp(prefix="export-schema-")
        self.addCleanup(shutil.rmtree, d)
        lib = os.path.join(d, "plugin", "helper", "lib")
        os.makedirs(os.path.join(lib, "watch"))
        for rel in ("jsonc.pm", "watch/export_schema.pm"):
            shutil.copy(os.path.join(REPO, B.SETTINGS_LIB, rel), os.path.join(lib, rel))
        p = os.path.join(lib, "watch", "export_schema.pm")
        with open(p, encoding="utf-8") as f:
            old = f.read()
        self.assertIn(a, old)
        with open(p, "w", encoding="utf-8") as f:
            f.write(old.replace(a, b, 1))
        return lib

    def test_committed_file_is_the_render(self):
        with open(os.path.join(REPO, B.SCHEMA_RS), encoding="utf-8") as f:
            self.assertEqual(f.read(), self.text)

    def test_a_changed_class_or_word_changes_the_render(self):
        for a, b in (("finished_by => 'hash'", "finished_by => 'word'"), ("qw(near spent imminent)", "qw(near spent)"),
                     ("thrash => { compactions => 'int' }", "thrash => {}")):
            self.assertNotEqual(B.schema_rs(B.export_schema(self.lib(a, b))), self.text)

    def test_the_dump_refuses_what_it_does_not_know(self):
        for a, b, want in (("finished_by => 'hash'", "finished_by => 'raw'", "envelope.finished_by: no class `raw`"),
                           ("finished_by => 'hash'", "finished_by => ['some', 'hash']", "no class [some ...]"),
                           ("our $VERSION = 1;", "our $VERSION = 1;\nour @NEW = ();", "does not know: @NEW"),
                           ("our @MISS_REASON", "my @MISS_REASON", "no longer has @MISS_REASON"),
                           (r"\Ahandoffs/[0-9a-f]{12}\.md\z", r"\Ahandoffs/.*\z", "another file name")):
            r = subprocess.run([shutil.which("perl") or "/usr/bin/perl", os.path.join(REPO, B.SCHEMA_DUMP), self.lib(a, b)],
                               capture_output=True, text=True, env={"PATH": os.environ["PATH"], "LC_ALL": "C"})
            self.assertNotEqual(r.returncode, 0)
            self.assertIn(want, r.stderr)

    def gate(self, lib, plant=""):
        """The gate's lines over a crate folder beside the plugin of lib."""
        top = lib[:-len("/plugin/helper/lib")]
        for rel, text in ((G.SCHEMA_RS_REL, self.text), ("Cargo.toml", ""), ("src/corelib/x.rs", plant)):
            p = os.path.join(top, "native", rel)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w", encoding="utf-8") as f:
                f.write(text)
        return [h[3] for h in G.export_schema_hits(os.path.join(top, "native"), "brand")]

    def test_the_gate_reads_both(self):
        same = ("finished_by => 'hash'", "finished_by => 'hash'")
        self.assertEqual(self.gate(self.lib(*same), 'fn f() { rc.emit("thrash", vec![]); }\n'), [])
        hits = self.gate(self.lib("finished_by => 'hash'", "finished_by => 'drop'"))
        self.assertEqual(len(hits), 1)
        self.assertIn('it gives ("finished_by", Class::Drop),', hits[0])
        test = '#[cfg(test)]\nmod tests {\n    fn t() { rc.emit("a_test_row", vec![]); }\n}\n'
        self.assertEqual(self.gate(self.lib(*same), test + 'fn f() {\n    ctx.log_row(\n        "new_row",\n'),
                         ["AT-WB-01 ev: new_row has no export-schema entry"])


if __name__ == "__main__":
    unittest.main()
