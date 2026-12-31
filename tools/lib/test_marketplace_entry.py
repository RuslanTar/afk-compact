"""Tests of the marketplace entry (tools/build marketplace_text): ./plugin while src/native/release.json
names no release and in every local (--out) build, the release's zip once it names one, and no build at
all from a file filled by half."""
import contextlib, importlib.machinery, importlib.util, io, json, os, shutil, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
_loader = importlib.machinery.SourceFileLoader("tools_build_entry", os.path.join(REPO, "tools", "build"))
B = importlib.util.module_from_spec(importlib.util.spec_from_loader("tools_build_entry", _loader))
_loader.exec_module(B)
SHA = "0123456789abcdef" * 4
GOOD = {"version": "9.8.7", "url": "https://github.com/{{repo}}/releases/download/v9.8.7/{{plugin}}-9.8.7.zip", "sha256": SHA}


class Entry(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="marketplace-entry-")
        self.addCleanup(shutil.rmtree, self.d)
        os.makedirs(os.path.join(self.d, "src", "native"))
        shutil.copy(os.path.join(REPO, "src", "marketplace.json"), os.path.join(self.d, "src"))
        with open(os.path.join(REPO, "brand.json"), encoding="utf-8") as f:
            self.brand = json.load(f)
        self.addCleanup(setattr, B, "REPO", B.REPO)
        B.REPO = self.d

    def release(self, doc):
        with open(os.path.join(self.d, *B.RELEASE_SRC.split("/")), "w", encoding="utf-8") as f:
            f.write(doc if isinstance(doc, str) else json.dumps(doc))
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            try:
                return B.release_entry()
            except SystemExit:
                return err.getvalue()

    def text(self, release):
        return B.marketplace_text(self.brand, release)

    def test_no_release_changes_nothing(self):
        """A missing file and an empty one: the template as it is, only its placeholders filled."""
        self.assertIsNone(B.release_entry())
        self.assertIsNone(self.release(dict.fromkeys(GOOD, "")))
        with open(os.path.join(self.d, "src", "marketplace.json"), encoding="utf-8") as f:
            template = f.read()
        self.assertEqual(self.text(None), B.render_manifest(template, self.brand))
        self.assertEqual(json.loads(self.text(None))["plugins"][0]["source"], "./plugin")

    def test_a_release_names_its_zip_and_its_version(self):
        """The next version may be in brand.json already: the entry keeps the published zip's."""
        got = json.loads(self.text(self.release(GOOD)))["plugins"][0]
        name, repo = self.brand["name"], self.brand["repo"]
        self.assertEqual(got["source"], {"source": "archive", "sha256": SHA,
                                         "url": "https://github.com/{}/releases/download/v9.8.7/{}-9.8.7.zip".format(repo, name)})
        self.assertEqual(got["version"], "9.8.7")
        plain = json.loads(self.text(None))["plugins"][0]
        self.assertNotEqual(plain["version"], "9.8.7")
        self.assertEqual({k for k in got if got[k] != plain[k]}, {"source", "version"})

    def test_a_half_filled_file_fails_the_build(self):
        for doc, want in ((dict(GOOD, sha256=""), "is not 64 lower-case hex digits"),
                          (dict(GOOD, sha256=SHA.upper()), "is not 64 lower-case hex digits"),
                          (dict(GOOD, url=GOOD["url"].replace("https", "http")), "is not an https:// address"),
                          (dict(GOOD, version="9.8.8"), "names version 9.8.8"),
                          (dict(GOOD, version=""), "is not a version"),
                          (dict(GOOD, extra="x"), "keys are version, url and sha256"),
                          ({"url": GOOD["url"]}, "keys are version, url and sha256"),
                          ("{", "is not valid JSON")):
            with self.subTest(doc=doc):
                self.assertIn(want, self.release(doc))


class Committed(unittest.TestCase):
    def test_a_local_build_keeps_the_folder(self):
        """plan() as main calls it for the repo and for --out, with a release named."""
        old = B.release_entry
        self.addCleanup(setattr, B, "release_entry", old)
        B.release_entry = lambda: dict(GOOD)
        with open(os.path.join(REPO, "brand.json"), encoding="utf-8") as f:
            brand = json.load(f)
        source = lambda local: json.loads(B.plan(brand, local=local)[0][".claude-plugin/marketplace.json"][0])["plugins"][0]["source"]
        self.assertEqual(source(True), "./plugin")
        self.assertEqual(source(False)["source"], "archive")


if __name__ == "__main__":
    unittest.main()
