"""Tests of tools/port-debt: the ledger check on this branch, then planted faults in a small
git repo of its own (the tool copied in, so its REPO is that repo):

- commit rows: a commit under plugin/helper with no row (MISSING), a row whose commit is gone (STRAY);
- ruling rows: a port fix of cli.json with no row, a row for an id cli.json lacks, two rows for one
  id, a Native twin that does not name its id, a Files path that is not there, a ROOT row whose files
  do not say its id, a `PORT-DEBT.md row keyed` text with no row, `ported in` a hash that is no
  commit, `ported in` a commit that touches nothing under native/, `ported in` a commit of another
  branch;
- Test cells: a scenario file or an `edge:` vector id that does not exist (a wildcard must match);
- pre-import rows (a side branch stands in for the local archive): a missing, reworded or stale row
  against the archive, cells only when the archive is not here, no `Archive:` line, and
  `ported in pre-import:` a commit outside the archive or one that touches nothing under native/;
- reworded pre-import subjects (the ledger's `| Archive commit |` table): an entry whose hash names
  no archive commit, whose subject no row has or is the commit's own, two entries for one commit,
  an entry of the wrong form, and a row left under the archive's own subject; one wording, one
  commit (two entries carrying one subject, an entry carrying the subject of an archive commit
  the table leaves as it is, each of which could let a row pass for a commit it is not for); a
  reworded row without its commit's hash, and two entries swapped;
- the port commit (a `Port commit:` line and its `| Port item |` table): items with no line, a line
  whose subject no commit since the snapshot has, or two, two lines, a line with no items, a Commit
  row (by subject or hash) for the port commit, two items of one name, an empty cell, a twin that is
  no value of the list, `ported in` a hash that is no commit, an item naming a path the port commit
  does not change, a missing scenario file in an item's Test cell, `ported in the port commit` with
  no port commit or one that touches nothing under native/, and a commit after it with no row;
- the port commit found from the history (the first commit whose own copy names it): the line
  dropped (in the working tree or by a later commit) or naming another subject, the line, items
  and twins rewritten to stand for it by its hash, a line added after the commit (its own copy does
  not name it); a later commit with the port commit's subject needs a hashed row of its own;
- the port commit's own copy of the ledger (HELD): a dropped, renamed or added item (one naming a
  file or folder the port commit changes too), an item's Files or Test cell changed, a dropped row
  (one for a commit that touches neither helper path too), `ported in the port commit` that the
  copy does not give, or the port commit's hash in place of that wording, at the port commit
  itself, after it and in a clone, a `Snapshot:` or `Archive:` line changed; an item's twin changed
  to another value of the list and an unhashed row replaced by hashed rows of its subject pass;
- every row's Native twin: a Commit or pre-import row's twin that is no value of the list, and its
  `ported in` a hash that is no commit or a commit that touches nothing under native/.
"""
import os, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "port-debt")

CLI = '{"port_fixes": [{"id": "PF-1"}, {"id": "PF-2"}]}\n'
# The keyed text the check scans tracked files for, split so this file does not say it itself.
KEYED = "PORT-DEBT.md row " + "keyed"
LEDGER = """# Port-debt ledger

Snapshot: `{snap}`

| Commit | Files | Native twin | Test |
|---|---|---|---|
| helper: one change | plugin/helper/x.pm | pending: the native x | `tests/scenarios/s-one.json` passes |
| Ruling PF-1: first fix | tests/contract/cli.json (port_fixes PF-1), tests/scenarios/s-one.json | pending: PF-1, native only | `tools/helper-replay --scenarios tests/scenarios/s-one.json --helper native`; edge:alpha and edge:be* |
| Ruling PF-2: second fix | tests/contract/cli.json | not needed: PF-2 is Perl's already | edge:beta |
| Root decision ROOT 7: a copy | tests/notes.md (says ROOT 7) | pending: ROOT 7 | edge:alpha |
"""


def git(cwd, *args):
    r = subprocess.run(["git", "-C", cwd] + list(args), capture_output=True, text=True,
                       env=dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid",
                                GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.invalid", HOME=cwd))
    if r.returncode:
        raise AssertionError("git {}: {}".format(" ".join(args), r.stderr))
    return r.stdout.strip()


class Branch(unittest.TestCase):
    def test_branch_ledger_passes(self):
        r = subprocess.run([sys.executable, "-B", TOOL], capture_output=True, text=True, cwd=REPO)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertRegex(r.stdout, r"^PORT-DEBT: (PASS|SKIP)", r.stdout)


class Planted(unittest.TestCase):
    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="test-port-debt-"))
        r = self.d
        with open(TOOL, encoding="utf-8") as f:
            tool = f.read()
        with open(os.path.join(REPO, "tools", "lib", "checkout.py"), encoding="utf-8") as f:
            lib = f.read()   # the tool's "checkout of its own" test
        for rel, body in (("tools/port-debt", tool), ("tools/lib/checkout.py", lib), ("tests/contract/cli.json", CLI),
                          ("tests/scenarios/s-one.json", "{}\n"), ("tests/notes.md", "ROOT 7: copied. " + KEYED + " ROOT 7\n"),
                          ("tests/vectors/v.jsonl", '{"id":"edge:alpha"}\n{"id":"edge:beta"}\n'), ("README", "x\n")):
            os.makedirs(os.path.dirname(os.path.join(r, rel)) or r, exist_ok=True)
            with open(os.path.join(r, rel), "w", encoding="utf-8") as f:
                f.write(body)
        git(r, "init", "-q", "-b", "main")
        git(r, "add", "-A")
        git(r, "commit", "-q", "-m", "snapshot")
        self.snap = git(r, "rev-parse", "--short=7", "HEAD")
        self.write("plugin/helper/x.pm", "1;\n")
        self.write("native/src/x.rs", "fn main() {}\n")
        git(r, "add", "-A")
        git(r, "commit", "-q", "-m", "helper: one change")
        self.both = git(r, "rev-parse", "--short=7", "HEAD")
        self.write("README", "y\n")
        git(r, "add", "-A")
        git(r, "commit", "-q", "-m", "docs only")
        self.docs = git(r, "rev-parse", "--short=7", "HEAD")
        self.ledger(LEDGER.format(snap=self.snap))

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def fresh(self):
        self.tearDown()
        self.setUp()

    def write(self, rel, body):
        p = os.path.join(self.d, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w", encoding="utf-8") as f:
            f.write(body)

    def ledger(self, text):
        self.write("PORT-DEBT.md", text)

    def change(self, old, new):
        with open(os.path.join(self.d, "PORT-DEBT.md"), encoding="utf-8") as f:
            text = f.read()
        self.assertIn(old, text)
        self.ledger(text.replace(old, new, 1))

    def run_tool(self):
        r = subprocess.run([sys.executable, "-B", os.path.join(self.d, "tools", "port-debt")], capture_output=True,
                           text=True, cwd=self.d)
        return r.returncode, r.stdout

    def fails(self, want):
        code, out = self.run_tool()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, "(?m)" + want)

    def test_clean_passes(self):
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn("PORT-DEBT: PASS (1 commits since", out)

    def test_a_copy_inside_the_work_tree_skips(self):
        # the rename drill's copy under tmp/ (no .git): git there answers for the outer repo
        copy = os.path.join(self.d, "tmp", "rename")
        shutil.copytree(self.d, copy, ignore=shutil.ignore_patterns(".git", "tmp"))
        r = subprocess.run([sys.executable, "-B", os.path.join(copy, "tools", "port-debt")], capture_output=True,
                           text=True, cwd=copy)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(r.stdout, "PORT-DEBT: SKIP (not a git checkout of its own: no history to compare)\n")

    def test_no_git_on_path_fails(self):
        # fail closed: with no git, X-ledger must not pass without a look at the history
        env = dict(os.environ, PATH=os.path.join(self.d, "no-such-bin"))
        r = subprocess.run([sys.executable, "-B", os.path.join(self.d, "tools", "port-debt")], capture_output=True,
                           text=True, cwd=self.d, env=env)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertEqual(r.stdout, "PORT-DEBT: FAIL (no git on PATH: no history to compare)\n")
        self.assertEqual(r.stderr, "")

    def test_commit_rows(self):
        self.change("| helper: one change |", "| helper: reworded |")
        code, out = self.run_tool()
        self.assertEqual(code, 1, out)
        self.assertIn("MISSING row for {} 'helper: one change'".format(self.both), out)
        self.assertIn("STRAY row 'helper: reworded'", out)

    def test_port_fix_rows(self):
        self.change("| Ruling PF-2: second fix | tests/contract/cli.json | not needed: PF-2 is Perl's already | edge:beta |\n", "")
        self.fails(r"^RULING ROWS: no row keyed PF-2 \(a port fix of tests/contract/cli\.json\)")
        self.fresh()
        self.change("Ruling PF-2: second fix", "Ruling PF-9: second fix")
        self.fails(r"^RULING ROWS: a row keyed PF-9, which is no port fix")
        self.fresh()
        self.change("| Root decision ROOT 7", "| Ruling PF-2: again | tests/contract/cli.json | pending: PF-2 | edge:beta |\n"
                    "| Root decision ROOT 7")
        self.fails(r"^RULING ROW PF-2: 2 rows; keep one")
        self.fresh()
        self.change("pending: PF-1, native only", "pending: native only")
        self.fails(r"^RULING ROW PF-1: the Native twin must start with pending, ported in, not needed: or n/a: and name PF-1")

    def test_perl_has_rows(self):
        """A fix Perl gained (cli.json perl_has) is `not needed: Perl has it since <commit>`; a pending row
        or "Perl here unchanged" for it fails, and so does a row that says Perl has a fix cli.json does not."""
        self.write("tests/contract/cli.json", '{"port_fixes": [{"id": "PF-1", "perl_has": "abc1234"}, {"id": "PF-2"}]}\n')
        self.fails(r"^RULING ROW PF-1: tests/contract/cli\.json gives perl_has abc1234, so the Native twin is "
                   r"`not needed: Perl has it since abc1234`$")
        self.change("pending: PF-1, native only", "not needed: PF-1: Perl has it since abc1234; Perl here unchanged")
        self.fails(r'^RULING ROW PF-1: Perl has the fix \(perl_has abc1234\), but the Native twin says "Perl here unchanged"$')
        self.change("; Perl here unchanged", "")
        code, out = self.run_tool()
        self.assertNotIn("RULING ROW PF-1", out)
        self.change("not needed: PF-2 is Perl's already", "not needed: PF-2: Perl has it since abc1234")
        self.fails(r"^RULING ROW PF-2: the Native twin says Perl has it since abc1234, but tests/contract/cli\.json "
                   r"gives PF-2 no perl_has$")

    def test_files_and_keyed_texts(self):
        self.change("tests/scenarios/s-one.json | pending: PF-1", "tests/scenarios/s-gone.json | pending: PF-1")
        self.fails(r"^RULING ROW PF-1: the Files cell names 'tests/scenarios/s-gone\.json', which is not a file here")
        self.fresh()
        self.change("| tests/notes.md (says ROOT 7) |", "| tests/scenarios/s-one.json |")
        self.fails(r"^RULING ROW ROOT 7: none of its files says ROOT 7")
        self.fresh()
        self.write("tests/more.md", "see " + KEYED + " ROOT 8\n")
        git(self.d, "add", "tests/more.md")    # the scan reads tracked files
        self.fails(r"^RULING ROWS: tests/more\.md says a PORT-DEBT\.md row is keyed ROOT 8, but none is")
        self.fresh()
        self.write("tests/notes.md", "ROOT 7: copied.\n")
        self.fails(r"^RULING ROW ROOT 7: no tracked text under tests/ or tools/ says `PORT-DEBT\.md row " + "keyed ROOT 7`")

    def test_ported_in(self):
        self.change("pending: PF-1, native only", "ported in 0000000 (PF-1)")
        self.fails(r"^RULING ROW PF-1: ported in 0000000, which is not a commit here")
        self.fresh()
        self.change("pending: PF-1, native only", "ported in {} (PF-1)".format(self.docs))
        self.fails(r"^RULING ROW PF-1: ported in {}, which touches no file under native/".format(self.docs))
        self.fresh()
        self.change("pending: PF-1, native only", "ported in {} (PF-1)".format(self.both))
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        # a commit of another branch (here the archive's, named without `pre-import: `) is no commit of
        # this line, though it is here and touches native/
        self.fresh()
        self.archive()
        self.change("pending: PF-1, native only", "ported in {} (PF-1)".format(self.arch_native))
        self.fails(r"^RULING ROW PF-1: ported in {}, which is no commit of this line \(not an ancestor of HEAD\)$".format(
            self.arch_native))

    def archive(self):
        """A side branch from the snapshot stands in for the pre-import archive: a helper commit that
        touches native/ too, then one that touches neither. Only its own files are added, so the
        untracked ledger stays as it is when main is checked out again."""
        r = self.d
        git(r, "checkout", "-q", "-b", "archive", self.snap)
        self.write("plugin/helper/y.pm", "1;\n")
        self.write("native/src/y.rs", "fn y() {}\n")
        git(r, "add", "plugin/helper/y.pm", "native/src/y.rs")
        git(r, "commit", "-q", "-m", "port: archived change")
        self.arch_native = git(r, "rev-parse", "--short=7", "HEAD")
        self.write("NOTES", "x\n")
        git(r, "add", "NOTES")
        git(r, "commit", "-q", "-m", "port: archived notes")
        self.arch_tip = git(r, "rev-parse", "--short=7", "HEAD")
        git(r, "checkout", "-q", "main")
        self.change("|---|---|---|---|\n", "|---|---|---|---|\n| pre-import: port: archived change | plugin/helper/y.pm | "
                    "pending: the native y | selftest |\n")
        self.arch_line = "Archive: `{}` from `{}` (the pre-import port history)\n".format(self.arch_tip, self.snap)
        self.change("Snapshot: `{}`\n".format(self.snap), "Snapshot: `{}`\n\n{}".format(self.snap, self.arch_line))

    def test_pre_import_rows(self):
        """Rows for the commits of the local archive the import came from (`pre-import: ` rows): held to
        the archive where it is in the repository, their cells only where it is not, and an `Archive:`
        line needed for either."""
        self.archive()
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn("5 rows, 1 of them pre-import, ", out)
        self.change("| pre-import: port: archived change |", "| pre-import: port: reworded |")
        self.fails(r"^PRE-IMPORT MISSING row for {} 'port: archived change' \(it touches ".format(self.arch_native))
        self.fails(r"^PRE-IMPORT STRAY row 'port: reworded': no commit of the archive \({}\.\.{}\) has this subject".format(
            self.snap, self.arch_tip))
        self.change("| pre-import: port: reworded |", "| pre-import: `0000000` port: archived change |")
        self.fails(r"^PRE-IMPORT STALE row `0000000` 'port: archived change': no commit of the archive ")
        self.change("`0000000` port: archived change", "`{}` port: archived change".format(self.arch_native))
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        # where the archive is not in the repository (a clone of the published line): the cells only
        self.change("Archive: `{}`".format(self.arch_tip), "Archive: `1234567`")
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn("1 of them pre-import (the archive is not here: cells only)", out)
        self.change("| pending: the native y | selftest |", "| pending: the native y | |")
        self.fails(r"^PRE-IMPORT INCOMPLETE row '`{}` port: archived change': empty Test".format(self.arch_native))
        self.change("| pending: the native y | |", "| pending: the native y | selftest |")
        self.change(self.arch_line.replace(self.arch_tip, "1234567"), "")
        self.fails(r"^PRE-IMPORT: 1 rows start `pre-import: `, but PORT-DEBT\.md names no `Archive: <tip> from <base>` line")

    def reword(self, entries):
        """The archive (archive()), its helper commit's row under the published wording `port: published
        wording` (the row starting with the commit's hash), and the ledger's table of reworded
        pre-import subjects holding entries [(key cell, subject cell)] (table())."""
        self.archive()
        self.change("| pre-import: port: archived change |", "| pre-import: `{}` port: published wording |".format(
            self.arch_native))
        self.table(entries)

    def table(self, entries):
        """The ledger's table of reworded pre-import subjects holding entries [(key cell, subject cell)],
        after the `Archive:` line; {n} in a key cell is the archive's helper commit (7 hex), {n9} the
        same in 9, {t} its tip (a commit that touches neither helper path)."""
        n9 = git(self.d, "rev-parse", "--short=9", self.arch_native)
        self.change(self.arch_line, self.arch_line + "\n| Archive commit | Subject here |\n|---|---|\n" + "".join(
            "| {} | {} |\n".format(k.format(n=self.arch_native, n9=n9, t=self.arch_tip), s) for k, s in entries))

    def test_reworded_pre_import_subjects(self):
        """A pre-import row may carry a published wording of its archive commit's subject: the ledger's
        `| Archive commit |` table maps the commit to it. Where the archive is here the entry is held to
        it (a hash of one archive commit, another subject than the commit's own, one entry a commit)
        and the row under the archive's own subject is stray; where it is not, the entries are held to
        the rows only."""
        pub = "port: published wording"
        self.reword([("`0000000`", pub)])
        self.fails(r"^PRE-IMPORT REWORDED `0000000`: no commit of the archive \({}\.\.{}\) has that hash".format(
            self.snap, self.arch_tip))
        self.fails(r"^PRE-IMPORT WRONG row `{}`: the commit's subject is 'port: archived change', the row says "
                   r"'port: published wording'$".format(self.arch_native))
        self.fails(r"^PRE-IMPORT REWORDED `0000000`: the row `{}` 'port: published wording' names another commit"
                   .format(self.arch_native))
        self.fresh()
        self.reword([("`{n}`", pub)])
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn("5 rows, 1 of them pre-import (1 under a reworded subject), ", out)
        # a row kept under the archive's own subject is stray once the entry rewords it
        self.change("|---|---|---|---|\n", "|---|---|---|---|\n| pre-import: port: archived change | plugin/helper/y.pm | "
                    "pending: the native y | selftest |\n")
        self.fails(r"^PRE-IMPORT STRAY row 'port: archived change': no commit of the archive ")
        self.fresh()
        self.reword([("`{n}`", "port: other wording")])
        self.fails(r"^PRE-IMPORT REWORDED `{}`: no pre-import row has the subject 'port: other wording'$".format(
            self.arch_native))
        self.fresh()
        self.reword([("`{n}`", pub), ("`{n9}`", pub)])
        self.fails(r"^PRE-IMPORT REWORDED `{}`: 2 entries name this commit; keep one$".format(self.arch_native))
        self.fresh()
        self.reword([("{n}", pub)])
        self.fails(r"^PRE-IMPORT REWORDED entry '\| {} \| port: published wording \|': give the archive commit as a "
                   r"short hash in backticks".format(self.arch_native))
        self.fresh()
        self.reword([("`{n}`", "port: archived change")])
        self.change("| pre-import: `{}` port: published wording |".format(self.arch_native),
                    "| pre-import: `{}` port: archived change |".format(self.arch_native))
        self.fails(r"^PRE-IMPORT REWORDED `{}`: 'port: archived change' is the commit's own subject; drop the "
                   r"entry$".format(self.arch_native))
        # where the archive is not in the repository: the entries are held to the rows only
        self.fresh()
        self.reword([("`{n}`", pub)])
        self.change("Archive: `{}`".format(self.arch_tip), "Archive: `1234567`")
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn("1 of them pre-import (the archive is not here: cells only; 1 under a reworded subject)", out)
        self.change("| port: published wording |\n\n", "| port: other wording |\n\n")
        self.fails(r"^PRE-IMPORT REWORDED `{}`: no pre-import row has the subject 'port: other wording'$".format(
            self.arch_native))

    def test_reworded_one_wording_one_commit(self):
        """A reworded row starts with its commit's hash, and one wording names one commit: two entries
        carrying one subject, or an entry carrying the subject of an archive commit the table leaves as
        it is, would let one row pass for a commit it is not for (a missing row hidden); swapped
        entries fail on the rows' hashes, here and where the archive is not."""
        notes = "| pre-import: `{}` port: notes wording | NOTES | n/a: notes only | none |\n"
        # the helper commit's row gone and its entry carrying the tip's wording: the missing row shows
        self.archive()
        self.change("| pre-import: port: archived change | plugin/helper/y.pm | pending: the native y | selftest |\n",
                    notes.format(self.arch_tip))
        self.table([("`{n}`", "port: notes wording"), ("`{t}`", "port: notes wording")])
        self.fails(r"^PRE-IMPORT REWORDED `{}`, `{}`: 2 entries carry the subject 'port: notes wording'; give each "
                   r"commit a wording of its own$".format(self.arch_native, self.arch_tip))
        self.fails(r"^PRE-IMPORT MISSING row for {} 'port: archived change'".format(self.arch_native))
        # an entry (for a commit that touches neither helper path) carrying the helper commit's own subject
        self.fresh()
        self.archive()
        self.table([("`{t}`", "port: archived change")])
        self.fails(r"^PRE-IMPORT REWORDED `{}`: 'port: archived change' is also the subject of {}[0-9a-f]? \(an "
                   r"archive commit the table does not reword\); give the entry a wording of its own$".format(
                       self.arch_tip, self.arch_native))
        # a reworded commit's own subject is free for another entry; both rows hashed: clean
        self.fresh()
        self.archive()
        self.change("| pre-import: port: archived change |", "| pre-import: `{}` port: change wording |".format(
            self.arch_native))
        self.change("|---|---|---|---|\n", "|---|---|---|---|\n" + notes.replace("notes wording", "archived change")
                    .format(self.arch_tip))
        self.table([("`{n}`", "port: change wording"), ("`{t}`", "port: archived change")])
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        # two entries swapped: each row's hash names the other commit
        self.fresh()
        self.archive()
        self.change("| pre-import: port: archived change |", "| pre-import: `{}` port: change wording |".format(
            self.arch_native))
        self.change("|---|---|---|---|\n", "|---|---|---|---|\n" + notes.format(self.arch_tip))
        self.table([("`{n}`", "port: change wording"), ("`{t}`", "port: notes wording")])
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn("2 under a reworded subject", out)
        self.change("| `{}` | port: change wording |".format(self.arch_native),
                    "| `{}` | port: notes wording |".format(self.arch_native))
        self.change("| `{}` | port: notes wording |".format(self.arch_tip),
                    "| `{}` | port: change wording |".format(self.arch_tip))
        self.fails(r"^PRE-IMPORT REWORDED `{}`: the row `{}` 'port: notes wording' names another commit; the row and "
                   r"the table must name one$".format(self.arch_native, self.arch_tip))
        self.fails(r"^PRE-IMPORT WRONG row `{}`: the commit's subject is 'port: notes wording', the row says "
                   r"'port: change wording'$".format(self.arch_native))
        # where the archive is not here, the swap fails on the hashes alone, and so do a shared wording
        # and a reworded row without its hash
        self.change("Archive: `{}`".format(self.arch_tip), "Archive: `1234567`")
        self.fails(r"^PRE-IMPORT REWORDED `{}`: the row `{}` 'port: change wording' names another commit".format(
            self.arch_tip, self.arch_native))
        self.change("| `{}` | port: change wording |".format(self.arch_tip),
                    "| `{}` | port: notes wording |".format(self.arch_tip))
        self.fails(r"^PRE-IMPORT REWORDED `{}`, `{}`: 2 entries carry the subject 'port: notes wording'".format(
            self.arch_native, self.arch_tip))
        self.fresh()
        self.reword([("`{n}`", "port: published wording")])
        self.change("| pre-import: `{}` port: published wording |".format(self.arch_native),
                    "| pre-import: port: published wording |")
        self.fails(r"^PRE-IMPORT REWORDED `{0}`: the row 'port: published wording' gives no hash; start its Commit "
                   r"cell pre-import: `{0}` so the row and the table name one commit$".format(self.arch_native))
        self.change("Archive: `{}`".format(self.arch_tip), "Archive: `1234567`")
        self.fails(r"^PRE-IMPORT REWORDED `{}`: the row 'port: published wording' gives no hash".format(
            self.arch_native))

    def test_ported_in_pre_import(self):
        self.archive()
        self.change("pending: PF-1, native only", "ported in pre-import: {} (PF-1)".format(self.arch_native))
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.change("ported in pre-import: {}".format(self.arch_native), "ported in pre-import: {}".format(self.arch_tip))
        self.fails(r"^RULING ROW PF-1: ported in pre-import: {}, which touches no file under native/".format(self.arch_tip))
        self.change("ported in pre-import: {}".format(self.arch_tip), "ported in pre-import: {}".format(self.both))
        self.fails(r"^RULING ROW PF-1: ported in pre-import: {}, which is no commit of the archive \({}\.\.{}\)".format(
            self.both, self.snap, self.arch_tip))
        self.change("Archive: `{}`".format(self.arch_tip), "Archive: `1234567`")
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)    # the archive is not here: unchecked
        self.fresh()
        self.change("pending: PF-1, native only", "ported in pre-import: {} (PF-1)".format(self.both))
        self.fails(r"^RULING ROW PF-1: ported in pre-import: {}, but PORT-DEBT\.md names no `Archive: <tip> from "
                   r"<base>` line".format(self.both))

    PORT_SUBJECT = "port: the one port commit"
    PORT_HEAD = "\nPort commit: port: the one port commit\n\n| Port item | Files | Native twin | Test |\n|---|---|---|---|\n"
    FIRST = "| runner: a first part | tests/helper/run.pl | n/a: runner only | selftest |\n"
    PORT_ITEMS = FIRST + "| native: a second part | (a note) native/src | pending: the native p | edge:alpha |\n"

    def port(self, native=True, entry=True, items=None):
        """The port commit: one commit since the snapshot that touches tests/helper/ (and native/ when
        native) and carries the ledger with its entry, the `Port commit:` line and its items (PORT_ITEMS,
        or items), as the port commit's own copy (HELD)."""
        self.write("tests/helper/run.pl", "1;\n")
        add = ["tests/helper/run.pl"]
        if native:
            self.write("native/src/p.rs", "fn p() {}\n")
            add.append("native/src/p.rs")
        if entry:
            with open(os.path.join(self.d, "PORT-DEBT.md"), encoding="utf-8") as f:
                self.ledger(f.read() + self.PORT_HEAD + (self.PORT_ITEMS if items is None else items))
            add.append("PORT-DEBT.md")
        git(self.d, "add", *add)
        git(self.d, "commit", "-q", "-m", self.PORT_SUBJECT)
        self.port_hash = git(self.d, "rev-parse", "--short=7", "HEAD")

    def test_port_commit(self):
        """The port commit's row is its item table under a `Port commit: <subject>` line: the subject one
        commit's since the snapshot, no Commit row for that commit, items under the line and a line over
        the items, each item filled, its own, with a twin of the list and a Files cell naming a file or
        folder the commit changes. Once the commit names itself so, the line stays as its copy gives it."""
        self.port()
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn("PORT-DEBT: PASS (2 commits since {}, 4 rows, the port commit {} with 2 items, 4 pending)".format(
            self.snap, self.port_hash), out)
        self.change("Port commit: port: the one port commit\n", "")
        self.fails(r"^PORT COMMIT 'port: the one port commit': PORT-DEBT\.md has no `Port commit:` line, but the port "
                   r"commit {} names itself on that line in its own copy of the ledger; the line stays$".format(
                       self.port_hash))
        self.change("| Port item |", "Port commit: port: an earlier subject\n\n| Port item |")
        self.fails(r"^PORT COMMIT 'port: an earlier subject': the `Port commit:` line names this, but the port commit is "
                   r"{} 'port: the one port commit' \(the first commit whose own copy of the ledger names it there\); the "
                   r"line stays as that copy gives it$".format(self.port_hash))
        self.change("Port commit: port: an earlier subject", "Port commit: port: the one port commit\nPort commit: x")
        self.fails(r"^PORT COMMIT: 2 `Port commit:` lines; keep one$")
        # before the port commit (no commit names itself): items need the line, the line one commit's subject
        self.fresh()
        self.ledger(LEDGER.format(snap=self.snap) + self.PORT_HEAD.replace("Port commit: port: the one port commit\n", "")
                    + self.PORT_ITEMS)
        self.fails(r"^PORT COMMIT: 2 rows under `\| Port item \|`, but PORT-DEBT\.md names no `Port commit: <subject>` "
                   r"line$")
        self.ledger(LEDGER.format(snap=self.snap) + self.PORT_HEAD + self.PORT_ITEMS)
        self.fails(r"^PORT COMMIT STALE 'port: the one port commit': no commit since the snapshot has this subject$")
        self.fresh()
        self.port()
        self.change("| runner: a first part | tests/helper/run.pl | n/a: runner only | selftest |\n"
                    "| native: a second part | (a note) native/src | pending: the native p | edge:alpha |\n", "")
        self.fails(r"^PORT COMMIT 'port: the one port commit': no rows under `\| Port item \|`; an entry with no items "
                   r"is unused")
        self.fresh()
        self.port()
        self.change("| Ruling PF-1:", "| port: the one port commit | tests/helper/run.pl | n/a: x | y |\n| Ruling PF-1:")
        self.fails(r"^PORT COMMIT 'port: the one port commit': the Commit row 'port: the one port commit' names it too")
        self.change("| port: the one port commit | tests", "| `{}` port: the one port commit | tests".format(self.port_hash))
        self.fails(r"^PORT COMMIT 'port: the one port commit': the Commit row '`{}` port: the one port commit' names it "
                   r"too".format(self.port_hash))

    def test_port_items(self):
        self.port()
        self.change("| native: a second part |", "| runner: a first part |")
        self.fails(r"^PORT ITEM 'runner: a first part': 2 items have this name; keep one$")
        self.change("| runner: a first part | (a note)", "| native: a second part | (a note)")
        self.change("| n/a: runner only | selftest |", "| n/a: runner only | |")
        self.fails(r"^PORT ITEM 'runner: a first part': empty Test$")
        self.change("| n/a: runner only | |", "| runner only | selftest |")
        self.fails(r"^PORT ITEM 'runner: a first part': the Native twin must start with pending, ported in, not needed: "
                   r"or n/a:$")
        self.change("| runner only | selftest |", "| ported in 0000000: never | selftest |")
        self.fails(r"^PORT ITEM 'runner: a first part': ported in 0000000, which is not a commit here$")
        self.change("| ported in 0000000: never | selftest |", "| n/a: runner only | selftest |")
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.change("| pending: the native p | edge:alpha |", "| pending: the native p | `tests/scenarios/s-none.json` |")
        self.fails(r"^TEST CELL 'native: a second part': names tests/scenarios/s-none\.json, which is not a file here$")
        # each path of an item's Files cell names a file or folder the port commit changes (a folder, a
        # leading or trailing note and a glob are read), in the port commit's own copy; else it is stale
        self.fresh()
        self.port(items=self.FIRST.replace("| tests/helper/run.pl |", "| README, plugin/helper |"))
        for p in ("README", "plugin/helper"):
            self.fails(r"^PORT ITEM 'runner: a first part': STALE, its Files cell names '{}', which the port commit {} "
                       r"does not change \(no file or folder of it\)$".format(p, self.port_hash))
        self.fresh()
        self.port(items=self.FIRST.replace("| tests/helper/run.pl |",
                                           "| tests/helper/run.pl, (a merge) README (left as it was) |"))
        self.fails(r"^PORT ITEM 'runner: a first part': STALE, its Files cell names 'README', which the port commit ")
        self.fresh()
        self.port(items=self.FIRST.replace("| tests/helper/run.pl |", "| (a note) tests/helper (the runner), native/src/*.rs |"))
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)

    def test_port_items_held(self):
        """The items are held to the port commit's own copy of the ledger (`git show <port>:PORT-DEBT.md`),
        here a working-tree edit at the port commit itself: a dropped, renamed or added item, or one whose
        Files or Test cell changed, fails, even where the edit names a file or folder the port commit
        changes; only the Native twin may change, to a value of the list, and only that copy may say
        `ported in the port commit`."""
        def held():
            return r"the port commit's own ledger \({}:PORT-DEBT\.md\)".format(self.port_hash)
        self.port()
        self.change(self.FIRST, "")
        self.fails(r"^PORT ITEM MISSING 'runner: a first part': {} has this item; an item stays under its name$".format(
            held()))
        self.change("| native: a second part |", "| native: a second part, renamed |")
        self.fails(r"^PORT ITEM MISSING 'native: a second part': ")
        self.fails(r"^PORT ITEM STRAY 'native: a second part, renamed': {} has no such item; a change after the port "
                   r"commit gets a row of its own commit$".format(held()))
        self.fresh()
        self.port()
        self.change(self.FIRST, self.FIRST + "| runner: a change never made | tests/helper/run.pl | n/a: runner only | "
                    "selftest |\n")
        self.fails(r"^PORT ITEM STRAY 'runner: a change never made': ")
        self.change("| runner: a change never made | tests/helper/run.pl | n/a: runner only |",
                    "| native: a debt never owed | native/src | pending: none |")
        self.fails(r"^PORT ITEM STRAY 'native: a debt never owed': ")
        self.fresh()
        self.port()
        self.change("| runner: a first part | tests/helper/run.pl |", "| runner: a first part | native/src/p.rs |")
        self.fails(r"^PORT ITEM CHANGED 'runner: a first part': its Files cell is not {}; only the Native twin may "
                   r"change$".format(held().replace(r" ledger \(", r" \(")))
        self.change("| n/a: runner only | selftest |", "| n/a: runner only | another test |")
        self.fails(r"^PORT ITEM CHANGED 'runner: a first part': its Files and Test cells are not ")
        # the twin may change, to a value of the list, but not newly to `ported in the port commit`
        self.fresh()
        self.port()
        self.change("| n/a: runner only | selftest |", "| pending: the native runner | selftest |")
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn(", 5 pending)", out)
        self.change("| pending: the native runner |", "| ported in the port commit: run.pl |")
        self.fails(r"^PORT ITEM 'runner: a first part': the Native twin says ported in the port commit, but {} does not "
                   r"say so for this item".format(held()))
        # nor to the port commit's hash, in any form: that would pass for the wording without its hold
        prev = "ported in the port commit: run.pl"
        for form in ("{}", "`{}`", "pre-import: {}"):
            now = "ported in {}: run.pl".format(form.format(self.port_hash))
            self.change("| {} |".format(prev), "| {} |".format(now))
            prev = now
            self.fails(r"^'runner: a first part': the Native twin says ported in {}{}, the port commit's hash; the port "
                       r"commit's work is `ported in the port commit`, which only the port commit's own ledger may "
                       r"say$".format("pre-import: " if "pre" in form else "", self.port_hash))
        # a clone of the line (no archive, no working tree of the port's own) holds the items too
        self.fresh()
        self.port()
        clone = os.path.join(self.d, "tmp", "clone")
        git(self.d, "clone", "-q", self.d, clone)
        tool = os.path.join(clone, "tools", "port-debt")
        r = subprocess.run([sys.executable, "-B", tool], capture_output=True, text=True, cwd=clone)
        self.assertEqual(r.returncode, 0, r.stdout)
        ledger = os.path.join(clone, "PORT-DEBT.md")
        with open(ledger, encoding="utf-8") as f:
            text = f.read()
        with open(ledger, "w", encoding="utf-8") as f:
            f.write(text.replace(self.FIRST, ""))
        r = subprocess.run([sys.executable, "-B", tool], capture_output=True, text=True, cwd=clone)
        self.assertEqual(r.returncode, 1, r.stdout)
        self.assertRegex(r.stdout, r"(?m)^PORT ITEM MISSING 'runner: a first part': ")
        with open(ledger, "w", encoding="utf-8") as f:
            f.write(text.replace("| pending: the native p |", "| ported in `{}`: p |".format(self.port_hash)))
        r = subprocess.run([sys.executable, "-B", tool], capture_output=True, text=True, cwd=clone)
        self.assertEqual(r.returncode, 1, r.stdout)
        self.assertRegex(r.stdout, r"(?m)^'native: a second part': the Native twin says ported in {}, the port commit's "
                         r"hash".format(self.port_hash))

    def test_held_rows(self):
        """The port commit's own copy holds its rows too, ruling rows aside (cli.json holds those): a dropped
        row fails, one for a commit that touches neither helper path too; an unhashed row may give way to
        hashed rows of its subject once a later commit shares it; a row's twin may not newly say `ported
        in the port commit`."""
        docs_row = "| docs only | README | pending: the native docs | selftest |\n"
        self.change("| Ruling PF-1:", docs_row + "| Ruling PF-1:")
        self.port()
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.change(docs_row, "")
        self.fails(r"^HELD ROW 'docs only': the port commit's own ledger \({}:PORT-DEBT\.md\) has this row; a row stays "
                   r"once the port commit carries it$".format(self.port_hash))
        self.change("| Ruling PF-1:", docs_row + "| Ruling PF-1:")
        self.write("plugin/helper/x.pm", "2;\n")
        git(self.d, "add", "plugin/helper/x.pm")
        git(self.d, "commit", "-q", "-m", "helper: one change")
        again = git(self.d, "rev-parse", "--short=7", "HEAD")
        self.fails(r"^AMBIGUOUS row 'helper: one change': 2 commits have this subject")
        self.change("| helper: one change |", "| `{}` helper: one change | plugin/helper/x.pm | pending: the native x | "
                    "selftest |\n| `{}` helper: one change |".format(again, self.both))
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.change("| `{}` helper: one change | plugin/helper/x.pm | pending: the native x | `tests".format(self.both),
                    "| `{}` helper: one change | plugin/helper/x.pm | ported in the port commit: x | `tests".format(self.both))
        self.fails(r"^'`{}` helper: one change': the Native twin says ported in the port commit, but the port commit's "
                   r"own ledger \({}:PORT-DEBT\.md\) does not say so for this row".format(self.both, self.port_hash))
        # the port commit's hash in place of that wording fails too (the port commit touches native/, so
        # it would pass as any `ported in <commit>`), on a pending row and on the docs row
        self.change("| ported in the port commit: x | `tests", "| ported in `{}`: x | `tests".format(self.port_hash))
        self.fails(r"^'`{}` helper: one change': the Native twin says ported in {}, the port commit's hash".format(
            self.both, self.port_hash))
        self.change("| ported in `{}`: x | `tests".format(self.port_hash), "| pending: the native x | `tests")
        self.change("| pending: the native docs |", "| ported in {}: docs |".format(self.port_hash))
        self.fails(r"^'docs only': the Native twin says ported in {}, the port commit's hash".format(self.port_hash))
        self.change("| ported in {}: docs |".format(self.port_hash), "| pending: the native docs |")
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)

    def test_held_lines(self):
        """The port commit's own copy holds the `Snapshot:` and `Archive:` lines: a changed archive tip (which
        would make the archive's rows cells only) or snapshot fails, in place or dropped."""
        self.archive()
        self.port()
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.change("Archive: `{}`".format(self.arch_tip), "Archive: `1234567`")
        self.fails(r"^HELD LINE Archive: the ledger gives `1234567` from `{0}`, the port commit's own ledger "
                   r"\({1}:PORT-DEBT\.md\) `{2}` from `{0}`; the `Archive:` line stays as that copy gives it$".format(
                       self.snap, self.port_hash, self.arch_tip))
        self.change(self.arch_line.replace(self.arch_tip, "1234567"), "")
        self.fails(r"^HELD LINE Archive: the ledger gives none, the port commit's own ledger ")
        self.fresh()
        self.port()
        self.change("Snapshot: `{}`".format(self.snap), "Snapshot: `{}`".format(self.both))
        self.fails(r"^HELD LINE Snapshot: the ledger gives `{}`, the port commit's own ledger \({}:PORT-DEBT\.md\) "
                   r"`{}`; the `Snapshot:` line stays as that copy gives it$".format(self.both, self.port_hash, self.snap))

    def test_row_twins(self):
        """A Commit row's and a pre-import row's Native twin is a value of the list, and its `ported in
        <commit>` names a commit here that touches native/ (an archive commit for `ported in pre-import:`)."""
        self.change("| pending: the native x |", "| done |")
        self.fails(r"^ROW 'helper: one change': the Native twin must start with pending, ported in, not needed: or "
                   r"n/a:$")
        self.change("| done |", "| ported in 0000000: x |")
        self.fails(r"^ROW 'helper: one change': ported in 0000000, which is not a commit here$")
        self.change("ported in 0000000", "ported in {}".format(self.docs))
        self.fails(r"^ROW 'helper: one change': ported in {}, which touches no file under native/".format(self.docs))
        self.change("ported in {}".format(self.docs), "ported in {}".format(self.both))
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.fresh()
        self.archive()
        self.change("| pending: the native y | selftest |", "| done | selftest |")
        self.fails(r"^ROW 'pre-import: port: archived change': the Native twin must start with pending, ")
        self.change("| done | selftest |", "| ported in pre-import: {} | selftest |".format(self.arch_tip))
        self.fails(r"^ROW 'pre-import: port: archived change': ported in pre-import: {}, which touches no file under "
                   r"native/".format(self.arch_tip))
        self.change("ported in pre-import: {}".format(self.arch_tip), "ported in pre-import: {}".format(self.arch_native))
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)

    def test_port_commit_twin(self):
        """`ported in the port commit` needs the port commit, and that commit must touch native/."""
        self.change("pending: PF-1, native only", "ported in the port commit (PF-1)")
        self.port()
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn(", 3 pending)", out)
        self.change("Port commit: port: the one port commit\n", "")
        # the line dropped: the port commit is found in the history all the same
        self.fails(r"^PORT COMMIT 'port: the one port commit': PORT-DEBT\.md has no `Port commit:` line")
        code, out = self.run_tool()
        self.assertNotIn("names no port commit", out)
        # no port commit at all
        self.fresh()
        self.change("pending: PF-1, native only", "ported in the port commit (PF-1)")
        self.fails(r"^'Ruling PF-1: first fix': the Native twin says ported in the port commit, but PORT-DEBT\.md names "
                   r"no port commit")
        self.fresh()
        self.change("pending: PF-1, native only", "ported in the port commit (PF-1)")
        self.port(native=False, items=self.PORT_ITEMS.replace("| (a note) native/src |", "| (a note) tests/helper/run.pl |"))
        self.fails(r"^'Ruling PF-1: first fix': the Native twin says ported in the port commit, but the port commit {} "
                   r"touches no file under native/".format(self.port_hash))

    def commit_helper(self, body, subject):
        """A commit that changes plugin/helper/x.pm only; its short hash."""
        self.write("plugin/helper/x.pm", body)
        git(self.d, "add", "plugin/helper/x.pm")
        git(self.d, "commit", "-q", "-m", subject)
        return git(self.d, "rev-parse", "--short=7", "HEAD")

    def test_port_commit_on_the_line(self):
        """A commit after the port commit needs a row of its own; one with the port commit's subject leaves the
        port commit as it is (the first commit whose own copy names it) and needs a row with its own hash, as
        an unhashed row of that subject names the port commit. Before any commit names itself, a line whose
        subject two commits share is ambiguous."""
        self.port()
        after = self.commit_helper("2;\n", "helper: after the port")
        self.fails(r"^MISSING row for {} 'helper: after the port'".format(after))
        again = self.commit_helper("3;\n", self.PORT_SUBJECT)
        self.fails(r"^MISSING row for {} 'port: the one port commit'".format(again))
        code, out = self.run_tool()
        self.assertNotIn("AMBIGUOUS", out)
        row = "| {} | plugin/helper/x.pm | pending: the native x | selftest |\n"
        self.change("| Ruling PF-1:", row.format("helper: after the port") + row.format(self.PORT_SUBJECT) + "| Ruling PF-1:")
        self.fails(r"^PORT COMMIT 'port: the one port commit': the Commit row 'port: the one port commit' names it too")
        self.change(row.format(self.PORT_SUBJECT), row.format("`{}` {}".format(again, self.PORT_SUBJECT)))
        code, out = self.run_tool()
        self.assertEqual(code, 0, out)
        self.assertIn(", the port commit {} with 2 items, ".format(self.port_hash), out)
        # no commit names itself: a line added after two commits share its subject
        self.fresh()
        self.commit_helper("2;\n", self.PORT_SUBJECT)
        self.commit_helper("3;\n", self.PORT_SUBJECT)
        self.ledger(LEDGER.format(snap=self.snap) + self.PORT_HEAD + self.PORT_ITEMS)
        self.fails(r"^PORT COMMIT AMBIGUOUS 'port: the one port commit': 2 commits since the snapshot have this "
                   r"subject")

    def test_port_commit_from_history(self):
        """The port commit is found in the history, not from the line alone: with the line and items gone, a
        Commit row for its subject and a twin naming its hash, it is held all the same, here and after a later
        commit that drops the line; a line added after the commit cannot stand for it, as its own copy does
        not name it."""
        self.port()
        self.change(self.PORT_HEAD + self.PORT_ITEMS, "\n")
        self.change("| Ruling PF-1:", "| port: the one port commit | tests/helper/run.pl | n/a: x | y |\n| Ruling PF-1:")
        self.change("pending: PF-1, native only", "ported in `{}` (PF-1)".format(self.port_hash))
        self.fails(r"^PORT COMMIT 'port: the one port commit': PORT-DEBT\.md has no `Port commit:` line, but the port "
                   r"commit {} names itself".format(self.port_hash))
        self.fails(r"^PORT COMMIT 'port: the one port commit': the Commit row 'port: the one port commit' names it too")
        self.fails(r"^PORT ITEM MISSING 'runner: a first part': ")
        self.fails(r"^'Ruling PF-1: first fix': the Native twin says ported in {}, the port commit's hash".format(
            self.port_hash))
        self.fresh()
        self.port()
        self.change("Port commit: port: the one port commit\n", "")
        git(self.d, "add", "PORT-DEBT.md")
        git(self.d, "commit", "-q", "-m", "ledger: the port line dropped")
        self.fails(r"^PORT COMMIT 'port: the one port commit': PORT-DEBT\.md has no `Port commit:` line, but the port "
                   r"commit {} names itself".format(self.port_hash))
        # the port commit's own copy without the line: a line added later does not stand for it
        self.fresh()
        self.write("tests/helper/run.pl", "1;\n")
        self.write("native/src/p.rs", "fn p() {}\n")
        git(self.d, "add", "tests/helper/run.pl", "native/src/p.rs", "PORT-DEBT.md")
        git(self.d, "commit", "-q", "-m", self.PORT_SUBJECT)
        port_hash = git(self.d, "rev-parse", "--short=7", "HEAD")
        self.change("| Root decision ROOT 7: a copy | tests/notes.md (says ROOT 7) | pending: ROOT 7 | edge:alpha |\n",
                    "| Root decision ROOT 7: a copy | tests/notes.md (says ROOT 7) | pending: ROOT 7 | edge:alpha |\n"
                    + self.PORT_HEAD + self.PORT_ITEMS)
        self.fails(r"^PORT COMMIT 'port: the one port commit': its own copy of the ledger \({}:PORT-DEBT\.md\) does not "
                   r"name it on one `Port commit:` line; the items and rows are held to that copy$".format(port_hash))

    def test_test_cells(self):
        self.change("`tests/scenarios/s-one.json` passes", "`tests/scenarios/s-none.json` passes")
        self.fails(r"^TEST CELL 'helper: one change': names tests/scenarios/s-none\.json, which is not a file here")
        self.fresh()
        self.change("| edge:alpha |", "| edge:depth_999 |")
        self.fails(r"^TEST CELL 'Root decision ROOT 7: a copy': names edge:depth_999, which is no line id")
        self.fresh()
        self.change("edge:be*", "edge:gamma*")
        self.fails(r"^TEST CELL 'Ruling PF-1: first fix': names edge:gamma\*, which is no line id")


if __name__ == "__main__":
    unittest.main()
