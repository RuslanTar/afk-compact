"""Tests of tools/contract-gates (the gate plan): the branch passes, --write is a no-op on it, and each
planted fault in a temp copy of tools/gates or tests/contract/gates.md makes --check exit 1 with
its line."""
import importlib.machinery, importlib.util, io, os, re, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "contract-gates")
PARTS = ("tools/gates", "tools/contract-gates", "tests/contract/gates.md")
PER_LINE_GATES = ["names", "user-path", "markers", "attribution", "stale-name"]
EVERY_FILE_GATES = PER_LINE_GATES + ["launcher", "store-flags", "readme-pins", "test-stage"]   # each walks the target's files itself
PERL_GATES = PER_LINE_GATES + ["config-defaults", "launcher", "export-classes", "settings-sections", "no-network",
                               "export-schema", "no-age-rule", "perl-utf8", "one-sub", "store-flags", "readme-pins", "test-stage"]
R0B = ["no-network", "names", "user-path", "attribution", "stale-name", "launcher", "store-flags", "readme-pins",
       "test-stage"]
NETWORK_SRC = 'NETWORK = re.compile(r"\\b(?:IO::Socket|LWP|HTTP::Tiny|Net::)")'


def load_tool():
    loader = importlib.machinery.SourceFileLoader("contract_gates", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("contract_gates", loader))
    loader.exec_module(mod)
    return mod


CG = load_tool()
# the markers check of the per-line walk in tools/gates' main(), which two probes below edit
MARKERS_LOOP = '                for m in BYTE_MARKERS.finditer(line) if binary else [m for m in [MARKERS.search(line)] if m]:'


def run(argv, root):
    out = io.StringIO()
    code = CG.main(argv, root=root, out=out)
    return code, out.getvalue()


class Branch(unittest.TestCase):
    def test_check_passes(self):
        code, out = run(["--check"], REPO)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^CONTRACT-GATES: PASS \(43 gates, 16 read Perl source: "
                              r"names, user-path, markers, attribution, stale-name, "
                              r"config-defaults, launcher, export-classes, settings-sections, no-network, export-schema, "
                              r"no-age-rule, perl-utf8, one-sub, store-flags, readme-pins, test-stage; R0b: no-network, names, user-path, "
                              r"attribution, stale-name, launcher, store-flags, readme-pins, test-stage\)$")

    def test_table_equals_the_only_list(self):
        info = CG.read_gates(REPO)
        self.assertEqual(len(info["only"]), 43)
        with open(os.path.join(REPO, CG.CONTRACT), encoding="utf-8") as f:
            _prefix, rows, _suffix = CG.read_plan(f.read())
        self.assertEqual([CG.gate_of(c[0]) for c, _ in rows], info["only"])
        # the implemented gates are the same set
        self.assertEqual(set(info["text_gates"]) | set(info["inline"]), set(info["only"]))

    def test_perl_source_gates(self):
        info = CG.read_gates(REPO)
        self.assertEqual([g["name"] for g in info["gates"] if g["perl_source"]], PERL_GATES)
        by = {g["name"]: g for g in info["gates"]}
        nn = by["no-network"]
        self.assertEqual(nn["paths"], ["helper/cmd/report.pl"])
        self.assertEqual(nn["ids"], ["AT-WB-11"])
        self.assertEqual([p[0] for p in nn["patterns"]], ["NETWORK", "USE_MOD"])
        # the per-line gates read every file of the plugin folder, plugin/helper/ included, and so
        # do launcher's three text rules (its own files_of(target) walk)
        self.assertEqual([g["name"] for g in info["gates"] if g["every_file"]], EVERY_FILE_GATES)
        self.assertFalse(by["launcher"]["names_helper_path"])
        # the per-line gates and launcher's text rules carry no pattern of their own but stale-name's
        # (since 0.1.11 it reads ATTRIBUTION and the @FORMER_NAMES line; the BYTE_ ones are its scan of
        # the binaries under scripts/); store-flags and readme-pins, which also walk the files, carry theirs
        self.assertEqual([g for g in PER_LINE_GATES + ["launcher"] if by[g]["patterns"]], ["stale-name"])
        self.assertEqual([p[0] for p in by["stale-name"]["patterns"]][:5],
                         ["ATTRIBUTION", "BYTE_TEXT", "BYTE_WIDE", "BYTE_ATTRIBUTION", "FORMER_NAME_DECL"])
        self.assertEqual(by["npm"]["functions"], ["npm_paths"])
        self.assertEqual(by["skill-desc"]["functions"], ["skill_desc_hits"])
        self.assertFalse(by["npm"]["perl_source"])

    def test_header_ids(self):
        info = CG.read_gates(REPO)
        self.assertEqual(info["header_ids"], ["AT-P-05", "BT-01", "BT-08"])
        by = {g["name"]: g["ids"] for g in info["gates"]}
        self.assertEqual((by["names"], by["user-path"], by["markers"]), (["AT-P-05"],) * 3)
        self.assertEqual(by["attribution"], ["BT-08"])
        self.assertEqual(by["stale-name"], ["BT-01", "BT-02"])

    def test_cli_runs(self):
        r = subprocess.run([sys.executable, "-B", TOOL, "--check"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        r = subprocess.run([sys.executable, "-B", TOOL], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)


class Planted(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="contract-gates-test-")
        for rel in PARTS:
            dst = os.path.join(self.root, rel)
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            shutil.copy2(os.path.join(REPO, rel), dst)

    def tearDown(self):
        shutil.rmtree(self.root)

    def edit(self, rel, old, new):
        p = os.path.join(self.root, rel)
        with open(p, encoding="utf-8", newline="") as f:
            t = f.read()
        self.assertIn(old, t, "test bug: {!r} not in {}".format(old[:60], rel))
        with open(p, "w", encoding="utf-8", newline="") as f:
            f.write(t.replace(old, new, 1))

    def plan(self):
        with open(os.path.join(self.root, CG.CONTRACT), encoding="utf-8", newline="") as f:
            return f.read()

    def row(self, gate):
        return next(ln for ln in self.plan().split("\n") if ln.startswith("| `{}` |".format(gate)))

    def set_cell(self, gate, col, value):
        line = self.row(gate)
        cells = CG.split_row(line)
        cells[CG.COLUMNS.index(col)] = value
        self.edit(CG.CONTRACT, line, "| " + " | ".join(cells) + " |")

    def fails(self, *patterns):
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 1, out)
        for p in patterns:
            self.assertRegex(out, "(?m)" + p)
        self.assertRegex(out, r"(?m)^CONTRACT-GATES: FAIL \(")
        return out

    def new_gate(self, name="selftest-gate"):
        self.edit("tools/gates", "store-flags, readme-pins, test-stage, planning, changelog)", "store-flags, readme-pins, test-stage, planning, changelog, {})".format(name))
        self.edit("tools/gates", "  perl-utf8    AT-P5-06:", "  {} AT-ZZ-99: planted\n  perl-utf8    AT-P5-06:".format(name))
        self.edit("tools/gates", '("test-stage", test_stage_hits)]', '("test-stage", test_stage_hits), ("{}", perl_utf8_hits)]'.format(name))

    def test_copy_passes(self):
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_write_is_a_noop(self):
        before = self.plan()
        code, out = run(["--write"], self.root)
        self.assertEqual((code, out.strip()), (0, "UNCHANGED " + CG.CONTRACT))
        self.assertEqual(self.plan(), before)

    def test_new_gate_has_no_row(self):
        self.new_gate()
        self.fails(r"^GATE MISSING selftest-gate: in tools/gates --only, no row in tests/contract/gates\.md$",
                   r"^CONTRACT-GATES: FAIL \(44 gates")

    def test_write_adds_todo_row_that_check_refuses(self):
        self.new_gate()
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.assertIn("| `selftest-gate` | AT-ZZ-99 | TODO | yes | TODO | TODO | TODO | TODO | TODO |", self.plan())
        self.assertIn("Gates: 44, in", self.plan())
        out = self.fails(r"^CELL selftest-gate Reads: TODO$", r"^CELL selftest-gate Rust: TODO$",
                         r"^ROUND selftest-gate: 'TODO'")
        self.assertNotIn("GATE MISSING", out)
        self.assertNotIn("COUNT", out)

    def test_only_list_names_a_gate_nobody_runs(self):
        self.edit("tools/gates", "store-flags, readme-pins, test-stage, planning, changelog)", "store-flags, readme-pins, test-stage, planning, changelog, ghost-gate)")
        self.fails(r"^GATES DOC ghost-gate: in the --only list, but tools/gates runs no such gate$",
                   r"^GATES DOC ghost-gate: no entry in tools/gates' gate list$",
                   r"^GATE MISSING ghost-gate")

    def test_a_gate_run_but_not_in_the_only_list(self):
        self.edit("tools/gates", '("test-stage", test_stage_hits)]', '("test-stage", test_stage_hits), ("hidden-gate", perl_utf8_hits)]')
        self.fails(r"^GATES DOC hidden-gate: tools/gates runs it, but the --only list does not name it$")

    def test_inline_gate_not_listed(self):
        self.edit("tools/gates", '            hit("npm", shown,', '            hit("planted-inline", shown, "x")\n            hit("npm", shown,')
        self.fails(r"^GATES DOC planted-inline: tools/gates runs it, but the --only list does not name it$")
        g = [g for g in CG.read_gates(self.root)["gates"] if g["name"] == "npm"][0]
        self.assertEqual(g["functions"], ["npm_paths"])

    def test_inline_gate_in_the_file_walk_reads_helper_source(self):
        # a gate main() runs inside the files_of() walk reads every file, plugin/helper/ included
        self.edit("tools/gates", "store-flags, readme-pins, test-stage, planning, changelog)", "store-flags, readme-pins, test-stage, planning, changelog, planted-line)")
        self.edit("tools/gates", "  perl-utf8    AT-P5-06:", "  planted-line AT-ZZ-98: planted\n  perl-utf8    AT-P5-06:")
        self.edit("tools/gates", MARKERS_LOOP,
                  '                if "planted" in line:\n                    hit("planted-line", where, "x")\n'
                  + MARKERS_LOOP)
        g = [g for g in CG.read_gates(self.root)["gates"] if g["name"] == "planted-line"][0]
        self.assertEqual((g["perl_source"], g["every_file"]), (True, True))
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.assertIn("| `planted-line` | AT-ZZ-98 | TODO | yes |", self.plan())

    def text_gate_reading(self, body):
        """nudge-folder's function replaced by one that runs body (the review's probes of a gate
        that walks the target itself)."""
        self.edit("tools/gates", "def nudge_folder_hits(target, brand):",
                  "def nudge_folder_hits(target, brand):\n" + body + "\n\n\ndef _old_nudge_folder_hits(target, brand):")

    def test_text_gate_walking_files_of_reads_helper_source(self):
        self.text_gate_reading("    out = []\n    for path in files_of(target):\n        if path.endswith('.pm'):\n"
                               "            out += [(path, None, 'x', 'x', t) for t in [text_of(path)] if t]\n    return out")
        self.fails(r"^PERL SOURCE nudge-folder: the table says 'no', tools/gates reads helper source$")
        g = [g for g in CG.read_gates(self.root)["gates"] if g["name"] == "nudge-folder"][0]
        self.assertEqual((g["every_file"], g["names_helper_path"]), (True, False))

    def test_text_gate_walking_os_walk_reads_helper_source(self):
        self.text_gate_reading("    out = []\n    for d, _, fs in os.walk(target):\n        for f in fs:\n"
                               "            if f.endswith('.pl'):\n                with open(os.path.join(d, f)) as fh:\n"
                               "                    out.append((f, None, 'x', 'x', fh.read()))\n    return out")
        self.fails(r"^PERL SOURCE nudge-folder: the table says 'no', tools/gates reads helper source$")

    def test_whole_target_walks_in_other_spellings(self):
        """A walk of an expression holding target, or of a local assigned from it, and a
        process run on target read every file; a named subfolder does not."""
        bodies = (
            "    out = []\n    for d, _, fs in os.walk(os.path.abspath(target)):\n        for f in fs:\n"
            "            with open(os.path.join(d, f)) as fh:\n                out.append((f, None, 'x', 'x', fh.read()))\n    return out",
            "    out = []\n    root = target\n    for d, _, fs in os.walk(root):\n        for f in fs:\n"
            "            with open(os.path.join(d, f)) as fh:\n                out.append((f, None, 'x', 'x', fh.read()))\n    return out",
            "    import pathlib\n    out = []\n    for d, _, fs in os.walk(str(target)):\n        for f in fs:\n"
            "            out.append((f, None, 'x', 'x', pathlib.Path(d, f).read_text()))\n    return out",
            "    import subprocess\n    r = subprocess.run(['grep', '-rlI', 'node_modules', target], capture_output=True, text=True)\n"
            "    return [(p, None, 'x', 'x', '') for p in r.stdout.split()]",
        )
        for body in bodies:
            with self.subTest(body=body):
                self.tearDown()
                self.setUp()
                self.text_gate_reading(body)
                self.fails(r"^PERL SOURCE nudge-folder: the table says 'no', tools/gates reads helper source$")
        self.tearDown()
        self.setUp()
        self.text_gate_reading("    out = []\n    for d, _, fs in os.walk(os.path.join(target, 'assets')):\n        for f in fs:\n"
                               "            with open(os.path.join(d, f)) as fh:\n                out.append((f, None, 'x', 'x', fh.read()))\n"
                               "    return out")
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_text_gate_walking_names_only_reads_no_source(self):
        # a walk that opens nothing reads names only, as npm_paths does
        self.text_gate_reading("    return [(os.path.join(d, f), None, 'x', 'x', '') for d, _, fs in os.walk(target) "
                               "for f in fs if f == 'package.json']")
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_text_gate_naming_a_plugin_helper_path(self):
        self.edit("tools/gates", 'NUDGE_REL = "assets/checkpoint-nudge.txt"', 'NUDGE_REL = "plugin/helper/lib"')
        self.fails(r"^PERL SOURCE nudge-folder: the table says 'no', tools/gates reads helper source$",
                   r"^READS nudge-folder: tools/gates reads plugin/helper/lib, the Reads cell does not name it$")

    def test_launcher_said_not_to_read_perl(self):
        self.set_cell("launcher", "Perl source", "no")
        self.fails(r"^PERL SOURCE launcher: the table says 'no', tools/gates reads helper source$")

    def test_per_line_gate_narrowed_to_a_helper_file(self):
        # the review's probe: the markers check in main() restricted to one helper file
        self.edit("tools/gates", MARKERS_LOOP, MARKERS_LOOP.replace("if m]:", 'if m and rel.endswith("helper/lib/secrets.pm")]:'))
        self.fails(r"^READS markers: tools/gates reads helper/lib/secrets\.pm, the Reads cell does not name it$")

    def test_per_line_gate_said_not_to_read_perl(self):
        self.set_cell("markers", "Perl source", "no")
        self.fails(r"^PERL SOURCE markers: the table says 'no', tools/gates reads helper source$")

    def test_per_line_gate_with_no_successor(self):
        self.set_cell("attribution", "Round", "none")
        self.set_cell("attribution", "Rust", "unchanged")
        self.fails(r"^ROUND attribution: it reads Perl source, so it needs a round or `retired`, not `none`$",
                   r"^NATIVE attribution Rust: it reads Perl source, so `unchanged` is no successor$")

    def test_header_id_added(self):
        self.edit("tools/gates", "(AT-P-05, BT-01, BT-08;", "(AT-P-05, BT-01, BT-08, BT-99;")
        self.fails(r"^IDS HEADER BT-99: on tools/gates' first usage line; map it to its gates in HEADER_IDS")

    def test_header_id_dropped(self):
        self.edit("tools/gates", "(AT-P-05, BT-01, BT-08;", "(AT-P-05, BT-01;")
        self.fails(r"^IDS HEADER BT-08: in HEADER_IDS, but not on tools/gates' first usage line$",
                   r"^IDS attribution: the table says \['BT-08'\], tools/gates' gate list —$")

    def test_header_id_on_the_table_edited(self):
        self.set_cell("names", "Test ids", "—")
        self.fails(r"^IDS names: the table says —, tools/gates' gate list \['AT-P-05'\]$")

    def test_pattern_widened_in_tools_gates(self):
        # a probe: a pattern widened in tools/gates must show up in gates.md
        self.edit("tools/gates", NETWORK_SRC, NETWORK_SRC.replace("|Net::)", "|Net::|Socket\\b)"))
        self.fails(r"^PATTERN no-network NETWORK: tools/gates has `r\"\\b\(\?:IO::Socket\|LWP\|HTTP::Tiny\|Net::\|Socket\\b\)\"`, "
                   r"tests/contract/gates\.md has `r\"\\b\(\?:IO::Socket\|LWP\|HTTP::Tiny\|Net::\)\"`$")
        code, out = run(["--write"], self.root)
        self.assertEqual((code, out.strip()), (0, "WROTE " + CG.CONTRACT))
        self.assertIn('- `no-network` `NETWORK`: `r"\\b(?:IO::Socket|LWP|HTTP::Tiny|Net::|Socket\\b)"`', self.plan())
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_pattern_added_to_a_perl_gate(self):
        self.edit("tools/gates", "USE_MOD = re.compile(", 'NETWORK_CALLS = re.compile(r"\\bsocket\\(")\nUSE_MOD = re.compile(')
        self.edit("tools/gates", "            m = NETWORK.search(ln)\n", "            m = NETWORK.search(ln) or NETWORK_CALLS.search(ln)\n")
        self.fails(r"^PATTERN MISSING no-network NETWORK_CALLS: tools/gates has `r\"\\bsocket\\\(\"`$")

    def test_pattern_line_removed_and_extra(self):
        line = next(ln for ln in self.plan().split("\n") if ln.startswith("- `no-network` `USE_MOD`:"))
        self.edit(CG.CONTRACT, line, line.replace("`no-network`", "`no-age-rule`"))
        self.fails(r"^PATTERN MISSING no-network USE_MOD: tools/gates has ",
                   r"^PATTERN EXTRA no-age-rule USE_MOD: not a pattern of that gate in tools/gates$")

    def test_patterns_section_gone(self):
        self.edit(CG.CONTRACT, "## Patterns (derived from tools/gates)", "## Pattern notes")
        self.fails(r"^PATTERNS tests/contract/gates\.md: no `## Patterns` section$")

    def test_write_fills_an_empty_patterns_section(self):
        text = self.plan()
        kept = "\n".join(ln for ln in text.split("\n") if not ln.startswith("- `") or "` `" not in ln)
        with open(os.path.join(self.root, CG.CONTRACT), "w", encoding="utf-8", newline="") as f:
            f.write(kept)
        self.fails(r"^PATTERN MISSING no-network NETWORK: ")
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.plan(), text)

    def test_row_removed_and_extra_row(self):
        line = self.row("readback")
        self.edit(CG.CONTRACT, line + "\n", "")
        self.edit(CG.CONTRACT, "| `perl-utf8` |", line.replace("`readback`", "`made-up`") + "\n| `perl-utf8` |")
        self.fails(r"^GATE MISSING readback:", r"^GATE EXTRA made-up: a row in tests/contract/gates\.md, not in tools/gates --only$")

    def test_rows_out_of_order(self):
        a, b = self.row("markers"), self.row("attribution")
        self.edit(CG.CONTRACT, a + "\n" + b, b + "\n" + a)
        self.fails(r"^GATE ORDER: the rows are not in tools/gates --only order$")

    def test_count_line(self):
        self.edit(CG.CONTRACT, "Gates: 43,", "Gates: 42,")
        self.fails(r"^COUNT tests/contract/gates\.md: says Gates: 42, .* tools/gates --only has 43$")

    def test_text_gate_starts_reading_helper_source(self):
        self.edit("tools/gates", 'NUDGE_REL = "assets/checkpoint-nudge.txt"', 'NUDGE_REL = "helper/lib/notice.pm"')
        self.fails(r"^PERL SOURCE nudge-folder: the table says 'no', tools/gates reads helper source$",
                   r"^READS nudge-folder: tools/gates reads helper/lib/notice\.pm, the Reads cell does not name it$",
                   # call-form names NUDGE_REL too
                   r"^PERL SOURCE call-form:")

    def test_gate_reads_a_new_path(self):
        self.edit("tools/gates", '"helper/lib/postcompact.pm")', '"helper/lib/postcompact.pm", "helper/lib/sweep.pm")')
        self.fails(r"^READS no-age-rule: tools/gates reads helper/lib/sweep\.pm, the Reads cell does not name it$")

    def test_perl_source_cell_flipped(self):
        self.set_cell("export-schema", "Perl source", "no")
        self.fails(r"^PERL SOURCE export-schema: the table says 'no', tools/gates reads helper source$")

    def test_test_ids_edited(self):
        self.set_cell("no-network", "Test ids", "AT-WB-12")
        self.fails(r"^IDS no-network: the table says \['AT-WB-12'\], tools/gates' gate list \['AT-WB-11'\]$")

    def test_ids_added_to_the_usage_text(self):
        self.edit("tools/gates", "  no-age-rule  AT-ST-06:", "  no-age-rule  AT-ST-06, AT-ST-07:")
        self.fails(r"^IDS no-age-rule: the table says \['AT-ST-06'\], tools/gates' gate list \['AT-ST-06', 'AT-ST-07'\]$")

    def test_unknown_round(self):
        self.set_cell("markers", "Round", "R7")
        self.fails(r"^ROUND markers: 'R7' \(want tokens of ")

    def test_perl_gate_with_no_round(self):
        self.set_cell("no-age-rule", "Round", "none")
        self.fails(r"^ROUND no-age-rule: it reads Perl source, so it needs a round or `retired`, not `none`$")

    def test_perl_gate_unchanged_native(self):
        self.set_cell("export-classes", "Rust", "unchanged")
        self.fails(r"^NATIVE export-classes Rust: it reads Perl source, so `unchanged` is no successor$")

    def test_empty_cell(self):
        self.set_cell("launcher", "Windows", "")
        self.fails(r"^CELL launcher Windows: empty$")

    def test_r0b_round_moved(self):
        self.set_cell("no-network", "Round", "R1")
        self.fails(r"^R0B the `## R0b` list \['no-network', 'names', 'user-path', 'attribution', 'stale-name', 'launcher', 'store-flags', 'readme-pins', 'test-stage'\] "
                   r"differs from the rows whose Round holds R0b \['names', 'user-path', 'attribution', 'stale-name', "
                   r"'launcher', 'store-flags', 'readme-pins', 'test-stage'\]$")

    def test_r0b_unlisted_gate(self):
        self.set_cell("no-age-rule", "Round", "R0b, R2")
        self.fails(r"^R0B the `## R0b` list \['no-network', 'names', 'user-path', 'attribution', 'stale-name', 'launcher', 'store-flags', 'readme-pins', 'test-stage'\] "
                   r"differs from the rows whose Round holds R0b "
                   r"\['names', 'user-path', 'attribution', 'stale-name', 'launcher', 'no-network', 'no-age-rule', "
                   r"'store-flags', 'readme-pins', 'test-stage'\]$")

    def test_r0b_not_first(self):
        self.set_cell("no-age-rule", "Round", "R0b, R2")
        self.edit(CG.CONTRACT, "\n1. `no-network` (AT-WB-11;", "\n1. `no-age-rule` first.\n2. `no-network` (AT-WB-11;")
        out = self.fails(r"^R0B the `## R0b` list does not start with `no-network`$")
        self.assertNotIn("differs from the rows", out)

    def test_r0b_section_gone(self):
        self.edit(CG.CONTRACT, "## R0b: the gates to re-create", "## Later: the gates to re-create")
        self.fails(r"^R0B tests/contract/gates\.md: no `## R0b` section$")

    def test_round_note_in_parentheses_is_not_a_token(self):
        self.set_cell("npm", "Round", "none (an R9 note)")
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_hand_cell_edit_is_kept(self):
        self.set_cell("names", "Windows", "same, and a new note")
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)
        code, out = run(["--write"], self.root)
        self.assertEqual((code, out.strip()), (0, "UNCHANGED " + CG.CONTRACT))

    def test_row_with_a_pipe(self):
        self.set_cell("markers", "Reads", "a | b")
        self.fails(r"^ROW '\| `markers`")

    def test_stale_derived_spacing(self):
        line = self.row("npm")
        self.edit(CG.CONTRACT, line, line.replace("| `npm` | BT-06 |", "|  `npm` | BT-06 |"))
        self.fails(r"^STALE tests/contract/gates\.md: not in --write form")

    def test_no_only_list(self):
        self.edit("tools/gates", "--only GATE   report only one gate", "--one GATE   report only one gate")
        out = self.fails()
        self.assertIn("no `--only GATE ... (names)` list", out)


    # ---- text gates that walk with glob or pathlib, main loops over a local list

    def test_text_gate_walking_with_glob_or_pathlib_reads_helper_source(self):
        for body in ("    out = []\n    for path in glob.glob(os.path.join(target, '**', '*.pm'), recursive=True):\n"
                     "        out += [(path, None, 'x', 'x', t) for t in [text_of(path)] if t]\n    return out",
                     "    return [(str(p), None, 'x', 'x', p.read_text(errors='replace')) for p in pathlib.Path(target).rglob('*') "
                     "if p.is_file()]"):
            with self.subTest(body=body):
                self.tearDown()
                self.setUp()
                self.text_gate_reading(body)
                self.fails(r"^PERL SOURCE nudge-folder: the table says 'no', tools/gates reads helper source$")

    def test_main_loop_over_a_local_list(self):
        """npm's loop iterates a local assigned from npm_paths: the gate still runs npm_paths."""
        self.edit("tools/gates", "        for f in sorted(files):\n            if f in NPM_FILES:\n",
                  "        for f in sorted(files):\n            if f in NPM_FILES or open(os.path.join(d, f), 'rb').read(1):\n")
        self.edit("tools/gates", "        for path in npm_paths(target):\n            shown = os.path.relpath(path)",
                  "        found = list(npm_paths(target))\n        for path in found:\n            shown = os.path.relpath(path)")
        self.fails(r"^ROUND npm: it reads Perl source, so it needs a round or `retired`, not `none`$")


    # ---- targets through parameters, concatenations and copies; joined assets

    def test_target_through_a_parameter_a_concatenation_and_a_copy(self):
        anchor = "def readback_hits("
        for helper, call in (("def _walk_all(d):\n    for r, _ds, fs in os.walk(d):\n        for x in fs:\n"
                              "            open(os.path.join(r, x)).read()\n\n\n", "_walk_all(target)"),
                             ("", "open(os.path.join(target, 'help' + 'er', 'main.pl')).read()"),
                             ("", "__import__('shutil').copytree(target, '/tmp/x-never', dirs_exist_ok=True)")):
            with self.subTest(call=call):
                self.tearDown()
                self.setUp()
                self.edit("tools/gates", anchor, helper + anchor)
                body = self.body_line("readback_hits")
                self.edit("tools/gates", body, body + "    _planted = " + call + "\n")
                self.fails(r"^PERL SOURCE readback: the table says 'no', tools/gates reads helper source")

    def body_line(self, fn):
        with open(os.path.join(self.root, "tools/gates"), encoding="utf-8") as f:
            t = f.read()
        m = re.search(r"(?m)^def " + fn + r"\(.*\n(?:    \"\"\"[^\n]*\"\"\"\n)?", t)
        return m.group(0)

    def test_reads_names_each_joined_asset(self):
        self.set_cell("asset-bytes", "Reads", "assets/resume-context.txt, its size as shipped")
        self.fails(r"^READS asset-bytes: tools/gates reads assets/subagent-instructions\.txt, the Reads cell does not name it")

class WholeTargetAliases(unittest.TestCase):
    """Planted forms: a whole-target read through an import alias, a keyword argument,
    os.fwalk or an archive's add gives the gate `yes` in the Perl source column."""

    setUp, tearDown, edit, fails = Planted.setUp, Planted.tearDown, Planted.edit, Planted.fails
    HOST = "    out = []\n    for sub in (\"skills\", \"assets\"):\n"

    def test_whole_target_spellings(self):
        for code in ("    for d0, _dn, fs, _fd in os.fwalk(target):\n        open(os.path.join(d0, fs[0]))\n",
                     "    for d0, _dn, fs in os.walk(top=target):\n        open(os.path.join(d0, fs[0]))\n",
                     "    import glob as _g\n    for f0 in _g.glob('**/*', root_dir=target, recursive=True):\n        open(f0)\n",
                     "    import subprocess as sp\n    sp.run(['grep', '-r', 'x', target])\n",
                     "    from os import walk as _w\n    for d0, _dn, fs in _w(target):\n        open(os.path.join(d0, fs[0]))\n",
                     "    import tarfile, io\n    tarfile.open(fileobj=io.BytesIO(), mode='w').add(target)\n"):
            with self.subTest(code=code):
                self.tearDown()
                self.setUp()
                self.edit("tools/gates", self.HOST, "    out = []\n" + code + "    for sub in (\"skills\", \"assets\"):\n")
                self.fails(r"^PERL SOURCE \S+: the table says 'no', tools/gates reads helper source")


if __name__ == "__main__":
    unittest.main()
