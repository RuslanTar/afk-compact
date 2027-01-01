"""Tests of tools/contract-cli (the CLI contract): the branch passes, --write is a no-op on it, and each
planted fault in a temp copy of the parts the tool reads makes --check exit 1 with its line."""
import importlib.machinery, importlib.util, io, json, os, re, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "contract-cli")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import contract_cite  # noqa: E402
# the plugin's name (brand.json): BT-02 runs these tests in a copy renamed to another one
BRAND = contract_cite.brand_name(REPO)
STORE = "plugin/scripts/" + BRAND + "-store"
# what the tool reads: the helper, the mod, the wait spec asset, the cases, the contract, itself
# (and, for port_fixes, the scenarios, the port-debt ledger, the launcher template and the store
# script PF-10 cites; brand.json, whose name fills the contract's brand tokens)
PARTS = ("plugin/helper", "plugin/hooks", "plugin/assets/handoff-spec.json", "tests/helper/cases", "tests/contract",
         "tools/contract-cli", "tools/lib/perllex.py", "tools/lib/cli-vectors.pl", "tests/scenarios", "PORT-DEBT.md",
         "src/launcher.tmpl", "tests/vectors/json_roundtrip.jsonl", "tools/lib/contract_cite.py",
         "plugin/.claude-plugin/plugin.json", STORE, "brand.json")


def load_tool():
    loader = importlib.machinery.SourceFileLoader("contract_cli", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("contract_cli", loader))
    loader.exec_module(mod)
    return mod


CC = load_tool()


def run(argv, root):
    out = io.StringIO()
    code = CC.main(argv, root=root, out=out)
    return code, out.getvalue()


class Branch(unittest.TestCase):
    def test_check_passes(self):
        code, out = run(["--check"], REPO)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^CONTRACT-CLI: PASS \(48 subcommands, 9 hook events, \d+ flags, \d+ mod call sites, ")

    def test_counts_are_asserted(self):
        self.assertEqual(CC.SUBCOMMAND_COUNT, 48)
        self.assertEqual(CC.HOOK_EVENT_COUNT, 9)
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        self.assertEqual(doc["subcommand_count"], 48)
        self.assertEqual(len(doc["subcommands"]), 48)
        self.assertEqual(sorted(doc["subcommands"]["hook"]["verbs"]),
                         sorted(["PreCompact", "PostCompact", "SessionStart", "SessionEnd", "Stop", "SubagentStop",
                                 "StopFailure", "PermissionDenied", "UserPromptSubmit"]))

    def test_args_on_missing_pins_args_pm(self):
        """ARGS_ON_MISSING is what lib/args.pm's session-id tests return for a value not given: a sub
        whose return starts `!defined $s ||` gives 1, one that starts `defined $s &&` gives 0."""
        with open(os.path.join(REPO, "plugin/helper/lib/args.pm"), encoding="utf-8") as f:
            text = f.read()
        for name, want in CC.ARGS_ON_MISSING.items():
            m = re.search(r"(?ms)^sub " + name + r" \{.*?^\s*return (!?)defined \$s (\|\||&&)", text)
            self.assertIsNotNone(m, name)
            self.assertEqual((m.group(1), m.group(2)), ("!", "||") if want else ("", "&&"), name)

    def test_delegated_parsers_are_read(self):
        """handoff, ledger and rulings hand argv to a lib sub (`args::main(\\&pkg::fn, @ARGV)`): the args
        parse is read there, and rulings' pages verb, a parse of its own, gives every flag static verbs."""
        st = CC.extract(CC.Tree(REPO))
        for name in ("handoff", "ledger", "rulings"):
            self.assertEqual(st["subcommands"][name]["parser"], "args", name)
            self.assertEqual(st["subcommands"][name]["problems"], [], name)
        ru = st["subcommands"]["rulings"]
        self.assertTrue(ru["static_verbs"])
        self.assertEqual({f["name"] for f in ru["flags"] if f.get("verbs") == ["pages"]},
                         {"sid", "cwd", "root", "log-dir", "source", "transcript", "page", "page-max", "max-pages"})
        self.assertIn("bucket", {f["name"] for f in ru["flags"] if "show" in (f.get("verbs") or [])})
        self.assertFalse(st["subcommands"]["ledger"]["static_verbs"])
        self.assertEqual([f["name"] for f in st["subcommands"]["hook"]["flags"]], ["page"])

    def test_every_mod_call_is_read(self):
        sites = CC.mod_sites(CC.Tree(REPO))
        self.assertGreaterEqual(len(sites), 16)
        # the calls the scan cannot read are the ones cli.json's mod_by_hand names (restart.ts's
        # spreads of rt.flags and setNotes' extra), each with the scan's own reason
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            hand = {(h["src"], r) for e in json.load(f)["subcommands"].values() for h in e.get("mod_by_hand") or []
                    for r in h["unread"]}
        self.assertEqual([s for s in sites if s[4] and (s[0], s[4]) not in hand], [])
        subs = {s[1] for s in sites}
        for want in ("log", "ident", "dispatch", "handoff-turn", "handoff-state", "prev-copy", "checkpoint", "save-copy",
                     "sweep", "claim", "measure", "notice"):
            self.assertIn(want, subs)
        # the `args` array and its pushes are read too
        cp = [s for s in sites if s[1] == "checkpoint"][0]
        self.assertIn("measured", cp[3])
        sc = [s for s in sites if s[1] == "save-copy"][0]
        self.assertTrue({"agent", "tokens", "writer", "scope"} <= set(sc[3]), sc)
        dp = [s for s in sites if s[1] == "dispatch"][0]
        self.assertTrue({"idle", "idle-gap-s", "handoff-ht"} <= set(dp[3]), dp)

    def test_every_exit_is_tested_or_says_why(self):
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        found = CC.case_exits(CC.Tree(REPO))
        for name, e in doc["subcommands"].items():
            hit = {str(c) for (s, _v), byc in found.items() if s == name for c in byc}
            for code, x in e["exits"].items():
                self.assertTrue(code in hit or x.get("untested") or x.get("tested_in"), (name, code))

    def test_smoke_lines_admit_the_c8_info_line(self):
        """smoke's check lines admit the `info c8` line smoke.pl:183 prints for a changed count that fails
        nothing (a common word's, or a rare string's still there: AT-M3-14c), and nothing else of that shape."""
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        pat = re.compile(doc["subcommands"]["smoke"]["replies"][0]["pattern"])
        for line in ("ok c8 (12 rare strings)", "FAIL c9 (changed: Hooks)", "skip c8 (skipped by flag)",
                     "info c8 \"session\" 14 -> 15 (a common word: information only)",
                     "info c8 \"CLAUDE_CODE_EXECPATH\" 5 -> 1 (still there: information only)"):
            self.assertRegex(line, pat)
        for line in ("info c8 session 14 -> 15 (a common word: information only)",
                     "info c9 \"session\" 14 -> 15 (a common word: information only)",
                     "info c8 \"session\" 14 -> 15", "info c8 \"session\" 14 -> 15 (gone: information only)", "note c8 (12 rare strings)"):
            self.assertNotRegex(line, pat)


class Planted(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="contract-cli-test-")
        for rel in PARTS:
            src, dst = os.path.join(REPO, rel), os.path.join(self.root, rel)
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            if os.path.isdir(src):
                shutil.copytree(src, dst, symlinks=True, ignore=shutil.ignore_patterns("node_modules", "__pycache__"))
            else:
                shutil.copy2(src, dst)

    def tearDown(self):
        shutil.rmtree(self.root)

    def edit(self, rel, old, new):
        p = os.path.join(self.root, rel)
        with open(p, encoding="utf-8", newline="") as f:
            t = f.read()
        self.assertIn(old, t, "probe text missing in " + rel)
        with open(p, "w", encoding="utf-8", newline="") as f:
            f.write(t.replace(old, new, 1))

    def contract(self, change):
        p = os.path.join(self.root, CC.CONTRACT)
        with open(p, encoding="utf-8") as f:
            doc = json.load(f)
        change(doc)
        with open(p, "w", encoding="utf-8", newline="") as f:
            f.write(CC.dump(doc) + "\n")

    @staticmethod
    def flag(doc, sub, name):
        return [f for f in doc["subcommands"][sub]["flags"] if f["name"] == name][0]

    def fails(self, *want):
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^CONTRACT-CLI: FAIL \(")
        for w in want:
            self.assertRegex(out, "(?m)" + w)
        return out

    def test_brand_tokens(self):
        """BT-02's renamed copy: cli.json names the store PF-10 cites by the brand token
        (contract_cite BRAND), the tool fills it from brand.json, and --write writes it back; a
        literal name fails, and so does a name made from the brand that names no file"""
        p = os.path.join(self.root, CC.CONTRACT)
        with open(p, encoding="utf-8", newline="") as f:
            text = f.read()
        self.assertRegex(text, r'"at": "plugin/scripts/\{\{brand\}\}-store:\d+-\d+"')    # the lines move with the launcher
        self.assertNotRegex(text, "(?i)(?<![A-Za-z0-9])" + re.escape(BRAND) + "(?![A-Za-z0-9])")
        self.edit(CC.CONTRACT, '"at": "plugin/scripts/{{brand}}-store:', '"at": "' + STORE + ':')
        self.fails(r"^BRAND tests/contract/cli\.json:\d+: `" + re.escape(BRAND) + r"` names the plugin \(brand\.json's name\) ",
                   r"^STALE tests/contract/cli\.json: not in --write form")
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        with open(p, encoding="utf-8", newline="") as f:
            self.assertEqual(f.read(), text)
        self.edit(CC.CONTRACT, '"at": "plugin/scripts/{{brand}}-store:', '"at": "plugin/scripts/{{brand}}-stor:')
        self.fails(r"^CITE port_fixes\[PF-10\] cites plugin/scripts/" + re.escape(BRAND) + r"-stor:\d+-\d+: no file ")
        # brand.json renamed with no build: the store the filled name gives is no file
        self.edit(CC.CONTRACT, '"at": "plugin/scripts/{{brand}}-stor:', '"at": "plugin/scripts/{{brand}}-store:')
        self.edit("brand.json", '"name": "' + BRAND + '"', '"name": "other-name"')
        self.fails(r"^CITE port_fixes\[PF-10\] cites plugin/scripts/other-name-store:\d+-\d+: no file ")

    def test_copy_passes_and_write_is_a_no_op(self):
        p = os.path.join(self.root, CC.CONTRACT)
        with open(p, "rb") as f:
            before = f.read()
        code, out = run(["--write"], self.root)
        self.assertEqual((code, out.strip()), (0, "CONTRACT-CLI: {} is current".format(CC.CONTRACT)))
        with open(p, "rb") as f:
            self.assertEqual(f.read(), before)
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_flag_added_to_a_cmd_file(self):
        """Acceptance 2, as the tool runs from the shell in the temp tree."""
        self.edit("plugin/helper/cmd/claim.pl", "known => [qw(sid nonce channel root log-dir)]",
                  "known => [qw(sid nonce channel root log-dir planted-flag)]")
        r = subprocess.run([sys.executable, "-B", os.path.join(self.root, "tools", "contract-cli"), "--check"],
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertRegex(r.stdout, r"(?m)^FLAG NEW claim --planted-flag: value flag at plugin/helper/cmd/claim\.pl:11, not in cli\.json$")
        self.assertRegex(r.stdout, r"(?m)^STALE tests/contract/cli\.json: not in --write form")
        # --write adds it with "required": null, which --check then asks to be filled in
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.fails(r"^REQUIRED claim --planted-flag: true, false")

    def test_bool_added(self):
        self.edit("plugin/helper/cmd/dispatch.pl", "bools => ['idle']", "bools => ['idle', 'planted']")
        self.fails(r"^FLAG NEW dispatch --planted: bool flag at plugin/helper/cmd/dispatch\.pl:18")

    def test_getopt_flag_added(self):
        self.edit("plugin/helper/lib/skills/stamp.pm", "opts($argv, 'stage=s')", "opts($argv, 'stage=s', 'planted=s@')")
        self.fails(r"^FLAG NEW stamp --planted: value flag at plugin/helper/lib/skills/stamp\.pm:\d+")

    def test_getopt_flag_changes_kind(self):
        self.edit("plugin/helper/lib/skills/heal.pm", "'origin=s', 'item=s', 'bump'", "'origin=s', 'item=s', 'bump=s'")
        self.fails(r"^FLAG DIFFERS heal-check --bump: source value")

    def test_manual_flag_added(self):
        self.edit("plugin/helper/lib/watch/export.pm", "if ($x eq '--dry-run') { $o{dry} = 1 }",
                  "if ($x eq '--dry-run') { $o{dry} = 1 }\n        elsif ($x eq '--planted') { $o{p} = shift @a }")
        self.fails(r"^FLAG NEW report --planted: value flag")

    def test_flag_removed(self):
        self.edit("plugin/helper/cmd/sweep.pl", "transcript cwd root log-dir disposable-root quota-mb",
                  "transcript cwd root log-dir disposable-root")
        self.fails(r"^FLAG GONE sweep --quota-mb")

    def test_required_drift(self):
        self.edit("plugin/helper/cmd/dispatch.pl", "args::need($opt, qw(nonce actor trigger channel));",
                  "args::need($opt, qw(nonce actor channel));")
        self.fails(r"^STALE SRC dispatch --trigger required: plugin/helper/cmd/dispatch\.pl:22 does not hold ")

    def test_args_need_not_marked(self):
        self.contract(lambda d: self.flag(d, "dispatch", "trigger").update(required=False))
        self.fails(r"^REQUIRED dispatch --trigger: the source requires it \(plugin/helper/cmd/dispatch\.pl:22\), "
                   r"cli\.json does not$",
                   r"^REQUIRED dispatch --trigger: required_src, required_anchor, missing or required_by_hand on a flag that "
                   r"is not required$")

    def test_getopt_required_not_marked(self):
        """A getopt usage die (`for my $k (qw(calls questions))`) makes --calls required."""
        def drop(d):
            f = self.flag(d, "receipt", "calls")
            f["required"] = False
            for k in ("required_src", "required_anchor"):
                f.pop(k)
        self.contract(drop)
        out = self.fails(r"^REQUIRED receipt --calls: the source requires it "
                         r"\(plugin/helper/lib/skills/session_cmds\.pm:247\), cli\.json does not$")
        self.assertNotRegex(out, r"(?m)^REQUIRED receipt --questions")

    def test_required_in_a_callee(self):
        """--stage is required in skills::stage::open_stage, which publish calls with $o->{stage}."""
        def drop(d):
            f = self.flag(d, "publish", "stage")
            f["required"] = False
            for k in ("required_src", "required_anchor"):
                f.pop(k)
        self.contract(drop)
        self.fails(r"^REQUIRED publish --stage: the source requires it \(plugin/helper/lib/skills/stage\.pm:15\)")

    def test_getopt_required_added_in_source(self):
        self.edit("plugin/helper/lib/skills/session_cmds.pm",
                  "    die skills::cli::usage('--cmds-asked N') if defined $o->{'cmds-asked'}",
                  "    die skills::cli::usage('--adopt X') unless defined $o->{adopt}; die skills::cli::usage('--cmds-asked N') if defined $o->{'cmds-asked'}")
        self.fails(r"^REQUIRED receipt --adopt: the source requires it \(plugin/helper/lib/skills/session_cmds\.pm:250\)")

    def test_manual_required_for_a_verb(self):
        self.contract(lambda d: self.flag(d, "report", "zip").update(required=False) or
                      [self.flag(d, "report", "zip").pop(k) for k in ("required_src", "required_anchor")])
        self.fails(r"^REQUIRED report --zip: the source requires it for verify \(plugin/helper/lib/watch/export\.pm:1494\)")

    def test_a_validation_inside_its_own_if_is_not_a_requirement(self):
        # save-copy.pl: `if (defined $opt->{tokens}) { die "usage: --tokens B,A\n" unless ... }`
        st = CC.extract(CC.Tree(REPO))
        self.assertNotIn("tokens", st["subcommands"]["save-copy"]["required_by"])
        # args::need inside `if ($verb eq 'close') {` is the close verb's
        self.assertEqual(sorted(str(v) for v, _ in st["subcommands"]["handoff-turn"]["required_by"]["why"]), ["close", "close"])

    def test_required_needs_its_own_src(self):
        self.contract(lambda d: self.flag(d, "queue-add", "nonce").pop("required_src"))
        self.fails(r"^REQUIRED queue-add --nonce: a required flag needs required_src and required_anchor")

    def test_required_src_names_the_flag(self):
        self.contract(lambda d: self.flag(d, "lane", "lane").update(
            required_src="plugin/helper/lib/skills/session_cmds.pm:31", required_anchor="queue: off"))
        self.fails(r"^REQUIRED lane --lane: required_src plugin/helper/lib/skills/session_cmds\.pm:31 does not name the flag$")

    # ---- planted reply patterns and exits

    def write_then(self, change):
        code, out = run(["--write"], self.root)
        self.assertEqual(code, 0, out)
        self.contract(change)

    def test_reply_pattern_against_the_mod(self):
        def bad(d):
            reps = d["subcommands"]["save-copy"]["replies"]
            lit = next(r for r in reps if r.get("mod_anchor", "").startswith("/^Saved copy"))
            lit["pattern"] = "^PLANTED-WRONG$"
            cl = next(r for r in d["subcommands"]["claim"]["replies"] if r.get("mod_anchor") == "s === 'CLAIMED'")
            cl["pattern"] = "^PLANTED-WRONG$"
            tk = next(r for r in d["subcommands"]["claim"]["replies"] if "startsWith" in r.get("mod_anchor", ""))
            tk["pattern"] = "^PLANTED (\\S+)$"
            ident = next(r for r in d["subcommands"]["ident"]["replies"] if r["form"] == "json")
            ident["json"].pop("watch")
        self.contract(bad)
        self.fails(r"^REPLY save-copy reply #\d+: the mod's regex is /\^Saved copy: \(\.\+\)\$/, the reply's pattern ",
                   r"^REPLY claim reply #\d+: the mod compares with \['CLAIMED'\], which no pattern ",
                   r"^REPLY claim reply #\d+: the mod checks startsWith\('TAKEN'\)",
                   r"^REPLY ident reply #\d+: the mod's type reads key watch, which the reply does not list")

    def test_exit_the_source_gives_but_cli_json_lacks(self):
        self.edit("plugin/helper/cmd/claim.pl", "    my $sid = args::init_sid($opt);\n",
                  "    my $sid = args::init_sid($opt);\n    return 5 if $ENV{PLANTED};\n")
        self.edit("plugin/helper/lib/skills/stamp.pm", "    my ($dir) = skills::stage::open_stage($o->{stage});\n",
                  "    return 6 if $ENV{PLANTED};\n    my ($dir) = skills::stage::open_stage($o->{stage});\n")
        self.edit("plugin/helper/cmd/watch.pl", "    if ($a eq '--days') {", "    exit 9 if $ENV{PLANTED};\n    if ($a eq '--days') {")
        self.contract(lambda d: d["subcommands"]["watch"]["exits"].pop("73"))
        self.fails(r"^EXIT MISSING claim 5: the source can exit with it \(plugin/helper/cmd/claim\.pl:\d+\)",
                   r"^EXIT MISSING stamp 6: the source can exit with it \(plugin/helper/lib/skills/stamp\.pm:\d+\)",
                   r"^EXIT MISSING watch 9: ", r"^EXIT MISSING watch 73: ")

    def test_an_untested_exit_cannot_be_deleted(self):
        self.contract(lambda d: [d["subcommands"][s]["exits"].pop("70") for s in ("inventory", "notice", "receipt")])
        self.fails(r"^EXIT MISSING inventory 70: ", r"^EXIT MISSING notice 70: ", r"^EXIT MISSING receipt 70: ")

    def test_sid_form_tied_to_its_line(self):
        def bad(d):
            fm = self.flag(d, "begin", "sid")["form"]
            fm["pattern"] = "^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$"
            fm["pattern_src"] = "plugin/helper/lib/args.pm:71"
            self.flag(d, "watch", "sid")["form"]["end"] = "dollar-before-final-newline"
            ff = self.flag(d, "locate", "sid")["form"]
            ff["src"], ff["anchor"] = "plugin/helper/lib/skills/begin.pm:77", "skills::ctx::resolve_sid($ctx, $o->{sid})"
        self.contract(bad)
        self.fails(r"^FORM begin --sid: the line applies \\A\[0-9A-Za-z\]\[0-9A-Za-z_-\]\{7,63\}\\z \(plugin/helper/lib/skills/ctx\.pm:85\)",
                   r"^FORM begin --sid: pattern_src is plugin/helper/lib/args\.pm:71, the pattern applied there is at "
                   r"plugin/helper/lib/skills/ctx\.pm:85$",
                   r"^FORM watch --sid: end is 'dollar-before-final-newline', the Perl pattern ends with \\z",
                   r"^FORM locate --sid: src plugin/helper/lib/skills/begin\.pm:77 is not in locate's code")

    def test_writes_before_is_required_after_init_sid(self):
        self.contract(lambda d: d["subcommands"]["log"]["exits"]["64"].pop("writes_before"))
        self.fails(r"^WRITES BEFORE log exit 64: .* come after args::init_sid \(plugin/helper/cmd/log\.pl:\d+\)")

    def test_positionals_stdin_and_constraints_are_derived(self):
        def bad(d):
            d["subcommands"]["begin"]["positionals_extra"] = "ignored"
            d["subcommands"]["ident"]["positionals_extra"] = "usage"
            d["subcommands"]["measure"]["positionals"] = []
            d["subcommands"]["hook"]["stdin"] = {"read": False}
            d["subcommands"]["log"]["constraints"].pop(0)
        self.contract(bad)
        self.fails(r"^POSITIONALS EXTRA begin: cli\.json says 'ignored'; the source refuses them ",
                   r"^POSITIONALS EXTRA ident: cli\.json says 'usage'; the source never checks them",
                   r"^POSITIONAL MISSING measure: plugin/helper/cmd/measure\.pl:\d+ checks how many positionals",
                   r"^STDIN hook: the source reads STDIN \(plugin/helper/cmd/hook\.pl:\d+\), cli\.json says it does not$",
                   r"^CONSTRAINT MISSING log: the usage die at plugin/helper/cmd/log\.pl:\d+ reads --stdin, --json together")

    def test_required_forms_the_unless_scan_missed(self):
        forms = ["if (!defined $o->{planted}) { die skills::cli::usage('--planted P') }",
                 "defined $o->{planted} or die skills::cli::usage('--planted P');",
                 "die skills::cli::refuse('no-planted') unless defined $o->{planted};",
                 "_p($o->{planted});"]
        for i, f in enumerate(forms):
            with self.subTest(form=f):
                self.tearDown()
                self.setUp()
                self.edit("plugin/helper/lib/skills/stamp.pm", "skills::cli::opts($argv, 'stage=s');",
                          "skills::cli::opts($argv, 'stage=s', 'planted=s');\n    " + f)
                if f.startswith("_p("):
                    self.edit("plugin/helper/lib/skills/stamp.pm", "sub run {",
                              "sub _p { my ($v) = @_; die skills::cli::usage('--planted P') unless defined $v }\n\nsub run {")
                self.write_then(lambda d: self.flag(d, "stamp", "planted").update(required=False))
                self.fails(r"^REQUIRED stamp --planted: the source requires it \(plugin/helper/lib/skills/stamp\.pm:\d+\), "
                           r"cli\.json does not$")

    def test_required_negated_in_another_form_fails_closed(self):
        self.edit("plugin/helper/lib/skills/stamp.pm", "skills::cli::opts($argv, 'stage=s');",
                  "skills::cli::opts($argv, 'stage=s', 'planted=s');\n"
                  "    die skills::cli::usage('--planted P') if (!skills::util::planted($o->{planted}) and 1);")
        self.write_then(lambda d: self.flag(d, "stamp", "planted").update(required=False))
        self.fails(r"^REQUIRED UNREADABLE stamp --planted: plugin/helper/lib/skills/stamp\.pm:\d+ refuses argv on a condition "
                   r"the scan cannot evaluate")

    def test_extraction_fails_closed(self):
        self.edit("plugin/helper/lib/skills/stamp.pm", "skills::cli::opts($argv, 'stage=s');",
                  "skills::cli::opts($argv, 'stage=s', 'planted|p=s');")
        self.edit("plugin/helper/lib/skills/locate.pm", "skills::cli::opts($argv, ", "skills::cli::opts($argv, @PLANTED, ")
        self.edit("plugin/helper/cmd/log.pl", "sub run {", "push @STREAM_FLAGS, 'planted';\n\nsub run {")
        self.edit("plugin/helper/lib/skills/project_cmd.pm", "    return status($argv) if $sub eq 'status';",
                  "    if ($sub eq 'planted') { return status($argv) }\n    return status($argv) if $sub eq 'status';")
        self.edit("plugin/helper/cmd/watch.pl", "    if ($a eq '--days') {", "    if ($a eq \"--planted\") { }\n    if ($a eq '--days') {")
        self.fails(r"^UNREADABLE plugin/helper/cmd/stamp\.pl: line \d+: the opts spec 'planted\|p=s' is not one the scan reads",
                   r"^UNREADABLE plugin/helper/cmd/locate\.pl: line \d+: skills::cli::opts takes '@PLANTED'",
                   r"^UNREADABLE plugin/helper/cmd/log\.pl: @STREAM_FLAGS is changed at line \d+",
                   r"^UNREADABLE plugin/helper/cmd/project\.pl: line \d+: `\$sub eq 'planted'` dispatches in a form",
                   r"^UNREADABLE plugin/helper/cmd/watch\.pl: plugin/helper/cmd/watch\.pl:\d+: \"--planted\" names a flag")

    def test_mod_argv_blind_spots(self):
        self.edit("plugin/hooks/lib/notice.ts", "  const r = await call(d, ['notice', 'claim', '--id', n.id])",
                  "  const r = await call(d, ['notice', 'claim', '--id', n.id, n.x ? '--planted' : '--other'])\n"
                  "  const PLANTED_FLAG = '--planted-const'\n"
                  "  const r2 = await call(d, ['notice', 'claim', PLANTED_FLAG])\n"
                  "  const args = ['notice', 'claim']\n  const more = args\n  more.push('--planted-alias')\n"
                  "  const r3 = await call(d, args)\n  const c2 = call\n")
        with open(os.path.join(self.root, "plugin/hooks/lib/extra.js"), "w", encoding="utf-8") as f:
            f.write("import * as H from './helper'\nexport const x = (d) => H.call(d, ['notice', 'claim', '--planted-ns'])\n"
                    "export const y = (d) => call(d, ['notice', 'claim', '--planted-js'])\n")
        self.fails(r"^MOD UNREADABLE plugin/hooks/lib/notice\.ts:\d+: `n\.x \? '--planted' : '--other'` picks a flag at run time",
                   r"^MOD UNKNOWN plugin/hooks/lib/notice\.ts:\d+: `notice claim` flag --planted-const$",
                   r"^MOD UNREADABLE plugin/hooks/lib/notice\.ts:\d+: `args` is (?:aliased or changed through |used other than by \.push)",
                   r"^MOD UNSCANNED plugin/hooks/lib/notice\.ts:\d+: ",
                   r"^MOD UNSCANNED plugin/hooks/lib/extra\.js:2: ",
                   r"^MOD UNKNOWN plugin/hooks/lib/extra\.js:3: `notice claim` flag --planted-js$")

    def test_sid_form(self):
        self.contract(lambda d: self.flag(d, "begin", "sid").pop("form"))
        self.fails(r"^FORM begin --sid: a session-id flag needs its form ")

    def test_sid_form_pattern_moves(self):
        self.edit("plugin/helper/lib/skills/ctx.pm", "[0-9A-Za-z][0-9A-Za-z_-]{7,63}", "[0-9A-Za-z][0-9A-Za-z._-]{7,63}")
        self.fails(r"^STALE SRC (begin|locate|pin) --sid form: plugin/helper/lib/skills/ctx\.pm:85 does not hold the pattern ",
                   r"^STALE SRC heal-check --origin form: ")

    def test_constraint(self):
        def bad(d):
            d["subcommands"]["evidence"]["constraints"][0]["flags"] = ["keep", "planted"]
            d["subcommands"]["project"]["constraints"][0]["anchor"] = "planted"
        self.contract(bad)
        self.fails(r"^CONSTRAINT evidence constraint #1: flags \['keep', 'planted'\] are not flags of evidence",
                   r"^STALE SRC project constraint #1: plugin/helper/lib/skills/project_cmd\.pm:149 does not hold 'planted'$")

    def test_manual_eq_form(self):
        self.edit("plugin/helper/lib/watch/export.pm", "elsif ($x =~ /\\A--out=(.+)\\z/) { $o{out} = $1 }",
                  "elsif ($x eq '--planted-out=') { $o{out} = $1 }")
        # a form the manual scan does not read fails closed
        self.fails(r"^UNREADABLE plugin/helper/cmd/report\.pl: plugin/helper/lib/watch/export\.pm:\d+: '--planted-out=' names "
                   r"a flag in a form the scan does not read")

    def test_subcommand_added(self):
        self.edit("plugin/helper/main.pl", "watch report notice", "watch report notice planted")
        self.fails(r"^COUNT plugin/helper/main\.pl: %KNOWN has 49 subcommands, want 48",
                   r"^NO FILE plugin/helper/cmd/planted\.pl", r"^SUBCOMMAND MISSING planted")

    def test_hook_event_removed(self):
        self.edit("plugin/helper/cmd/hook.pl", "PermissionDenied UserPromptSubmit);", "PermissionDenied);")
        self.fails(r"^COUNT plugin/helper/cmd/hook\.pl: %EVENTS has 8 events, want 9", r"^VERBS hook: ")

    def test_moved_line_is_stale(self):
        self.edit("plugin/helper/cmd/claim.pl", "use strict;", "use strict;\n# a planted line")
        out = self.fails(r"^FLAG DIFFERS claim --sid: ", r"^STALE SRC claim reply #1: plugin/helper/cmd/claim\.pl:18 ")
        self.assertNotRegex(out, r"(?m)^FLAG NEW ")

    def test_mod_unknown_flag(self):
        self.edit("plugin/hooks/lib/helper.ts", "call(d, ['ident', '--sid', sid])", "call(d, ['ident', '--sid', sid, '--planted'])")
        self.fails(r"^MOD UNKNOWN plugin/hooks/lib/helper\.ts:\d+: `ident` flag --planted$")

    def test_mod_unknown_flag_in_a_push(self):
        self.edit("plugin/hooks/lib/helper.ts", "if (measured) args.push('--measured')",
                  "if (measured) args.push('--measured', '--planted=1')")
        self.fails(r"^MOD UNKNOWN plugin/hooks/lib/helper\.ts:\d+: `checkpoint` flag --planted$")

    def test_mod_flag_of_another_verb(self):
        self.edit("plugin/hooks/lib/notice.ts", "['notice', 'claim', '--id', n.id]", "['notice', 'planted', '--id', n.id]")
        self.fails(r"^MOD UNKNOWN plugin/hooks/lib/notice\.ts:\d+: `notice planted` \(verbs: claim, text\)$")

    def test_mod_unknown_subcommand(self):
        self.edit("plugin/hooks/lib/log.ts", "call(d, ['log', '--sid', sid, '--json', line])",
                  "call(d, ['planted-sub', '--sid', sid, '--json', line])")
        self.fails(r"^MOD UNKNOWN plugin/hooks/lib/log\.ts:\d+: subcommand `planted-sub`$")

    def test_mod_call_with_another_deps_name(self):
        self.edit("plugin/hooks/lib/notice.ts", "  const r = await call(d, ['notice', 'claim', '--id', n.id])",
                  "  const deps = d; await call(deps, ['planted-sub', '--planted']); const r = await call(d, ['notice', 'claim', '--id', n.id])")
        self.fails(r"^MOD UNKNOWN plugin/hooks/lib/notice\.ts:44: subcommand `planted-sub`$")

    def test_mod_spread_of_a_variable(self):
        self.edit("plugin/hooks/lib/helper.ts", "  const r = await call(d, ['ident', '--sid', sid])",
                  "  const extra = ['--planted']; const r = await call(d, ['ident', '--sid', sid, ...extra])")
        self.fails(r"^MOD UNREADABLE plugin/hooks/lib/helper\.ts:68: a spread of `extra`$")

    def test_mod_built_flag(self):
        self.edit("plugin/hooks/lib/helper.ts", "call(d, ['ident', '--sid', sid])", "call(d, ['ident', '--sid', sid, '--' + 'planted'])")
        self.fails(r"^MOD UNREADABLE plugin/hooks/lib/helper\.ts:68: `'--' \+ 'planted'` builds a flag the scan cannot read$")

    def test_mod_conditional_spread_is_read(self):
        self.edit("plugin/hooks/lib/helper.ts", "...(nonce ? ['--nonce', nonce] : [])", "...(nonce ? ['--nonce', nonce, '--planted'] : [])")
        self.fails(r"^MOD UNKNOWN plugin/hooks/lib/helper\.ts:\d+: `measure` flag --planted$")

    def test_mod_args_array_changed(self):
        self.edit("plugin/hooks/lib/helper.ts", "if (measured) args.push('--measured')", "if (measured) args.unshift('--measured')")
        self.fails(r"^MOD UNREADABLE plugin/hooks/lib/helper\.ts:\d+: `args` is changed other than by \.push")

    def test_mod_helper_property_elsewhere(self):
        self.edit("plugin/hooks/lib/log.ts", "  const r = await call(d, ['log',", "  const h = deps.helper; const r = await call(d, ['log',")
        self.fails(r"^MOD UNSCANNED plugin/hooks/lib/log\.ts:\d+: runs the helper outside helper\.ts's call\(\)$")

    def test_hooks_json_event(self):
        self.edit("plugin/hooks/hooks.json", "hook PermissionDenied", "hook PlantedEvent")
        self.fails(r"^HOOKS UNKNOWN plugin/hooks/hooks\.json:\d+: `hook PlantedEvent` ")

    def test_hooks_json_flags(self):
        """A hooks.json flag is one of hook's flags that event reads, with a value when it takes one."""
        self.edit("plugin/hooks/hooks.json", "hook SessionStart --page 2", "hook SessionStart --planted 2")
        self.edit("plugin/hooks/hooks.json", "hook SessionStart --page 3", "hook SessionStart --page")
        self.edit("plugin/hooks/hooks.json", "hook UserPromptSubmit", "hook UserPromptSubmit --page 1")
        self.fails(r"^HOOKS UNKNOWN plugin/hooks/hooks\.json:\d+: `hook SessionStart` flag --planted ",
                   r"^HOOKS UNKNOWN plugin/hooks/hooks\.json:\d+: `hook SessionStart` gives --page no value, which takes a value$",
                   r"^HOOKS UNKNOWN plugin/hooks/hooks\.json:\d+: `hook UserPromptSubmit` flag --page ")

    def test_delegated_parse_is_read(self):
        """A flag added to the parse of a sub a cmd file hands argv to (rulings pages) is a new flag of
        that verb, and a sub with no parse fails closed."""
        self.edit("plugin/helper/lib/rulingspages.pm", "known => [qw(sid cwd root log-dir source transcript page",
                  "known => [qw(sid planted cwd root log-dir source transcript page")
        self.edit("plugin/helper/cmd/handoff.pl", "exit(args::main(\\&handoffread::cli, @ARGV));",
                  "exit(args::main(\\&handoffread::part, @ARGV));")
        self.fails(r"^FLAG NEW rulings --planted: value flag at plugin/helper/lib/rulingspages\.pm:\d+, not in cli\.json$",
                   r"^UNREADABLE plugin/helper/cmd/handoff\.pl: plugin/helper/cmd/handoff\.pl: the sub it hands argv to "
                   r"\(plugin/helper/lib/handoffread\.pm:\d+\) calls args::parse nowhere$")

    def test_verb_guarded_requirement(self):
        """`die ... if $verb eq 'check' && !defined $opt->{transcript}` is check's requirement: cli.json
        marking --transcript not required fails."""
        def change(doc):
            for f in doc["subcommands"]["ledger"]["flags"]:
                if f["name"] == "transcript":
                    f["required"] = False
                    for k in ("required_src", "required_anchor"):
                        f.pop(k, None)
        self.contract(change)
        self.fails(r"^REQUIRED ledger --transcript: the source requires it for check \(plugin/helper/lib/rulings\.pm:\d+\)")

    def test_defaulted_value_needs_missing(self):
        """handoff --part's form at handoffread.pm's part check says what a run without the flag does
        there (its value then is the default 1): dropping `missing` fails (REQUIRED DEFAULT)."""
        def change(doc):
            for f in doc["subcommands"]["handoff"]["flags"]:
                for x in f["form"]:
                    x.pop("missing", None)
        self.contract(change)
        self.fails(r"^REQUIRED DEFAULT handoff --part: plugin/helper/lib/handoffread\.pm:\d+ refuses on a condition the "
                   r"scan cannot evaluate, and a run without the flag reads its default 1 there")

    def test_mod_runs_the_helper_elsewhere(self):
        self.edit("plugin/hooks/lib/log.ts", "  const r = await call(d, ['log',",
                  "  await d.run([d.helper, 'planted'], 100)\n  const r = await call(d, ['log',")
        self.fails(r"^MOD UNSCANNED plugin/hooks/lib/log\.ts:\d+: runs the helper outside helper\.ts's call\(\)$")

    def test_exit_without_case_or_reason(self):
        self.contract(lambda d: d["subcommands"]["ident"]["exits"]["70"].pop("untested"))
        self.fails(r"^UNTESTED ident exit 70: no case expects it")

    def test_exit_marked_untested_but_tested(self):
        self.contract(lambda d: d["subcommands"]["wait"]["exits"]["13"].update(untested="planted"))
        self.fails(r"^EXIT wait exit 13: marked untested, but tests/helper/cases/")

    def test_case_pl_step_with_keys_between(self):
        """report exit 73 is expected by a case.pl step whose argv and exit have env between them
        (since 0.1.11 the RF-10 case.json is the first case that expects it, so the case.pl step is
        read on its own too)."""
        self.contract(lambda d: d["subcommands"]["report"]["exits"]["73"].update(untested="planted"))
        self.fails(r"^EXIT report exit 73: marked untested, but tests/helper/cases/core/RF-10-report-name-clash/case\.json expects it$")
        with open(os.path.join(self.root, "tests/helper/cases/watch/AT-WB-06-no-change/case.pl"), encoding="utf-8") as f:
            self.assertIn(("report", None, 73), CC.pl_steps(f.read()))

    def test_pl_steps_any_key_order(self):
        text = ("[ { exit => 3, call => 'cli', env => { A => { exit => 9 } }, argv => [ 'stamp', '--stage', 'x' ] },\n"
                "  { call => 'code', code => sub { my $x = { argv => ['ident'], exit => 64 } } },\n"
                "  { argv => [ 'notice', 'claim' ], call => 'cli' } ]")
        self.assertEqual(CC.pl_steps(text), [("stamp", None, 3)])

    @staticmethod
    def _tested_in_only(d, ti):
        # report exit 70: no case expects it (since 0.1.11 cases expect report exits 0 and 1), so a
        # tested_in in place of its untested mark is what proves it
        x = d["subcommands"]["report"]["exits"]["70"]
        x.pop("untested", None)
        x["tested_in"] = ti

    def test_tested_in_points_at_an_assertion(self):
        self.contract(lambda d: self._tested_in_only(
            d, {"src": "tests/helper/cases/watch/AT-WB-02-leak/case.pl:96", "anchor": "$E->is($got{verify_exit}, 0,"}))
        self.fails(r"^EXIT report exit 70: tested_in tests/helper/cases/watch/AT-WB-02-leak/case\.pl:96 does not assert exit 70$")

    def test_tested_in_a_file_is_refused(self):
        self.contract(lambda d: self._tested_in_only(d, "tests/helper/cases/watch/AT-WB-02-leak/case.pl"))
        self.fails(r"^EXIT report exit 70: tested_in is \{\"src\": ")

    def test_util_run_143_is_a_rule(self):
        self.contract(lambda d: d["subcommands"]["ident"]["exits"].update(
            {"143": {"meaning": "TERM in util::run", "src": "plugin/helper/lib/util.pm:664", "anchor": "128 + 15"}}))
        self.fails(r"^EXIT ident exit 143: the 143 of util::run is process-wide ")

    def test_exit_a_case_expects_is_listed(self):
        def drop(d):
            del d["subcommands"]["stamp"]["exits"]["3"]
            d["subcommands"]["stamp"]["replies"] = [r for r in d["subcommands"]["stamp"]["replies"] if r["exit"] != 3]
        self.contract(drop)
        self.fails(r"^EXIT stamp 3: tests/helper/cases/\S+ expects it, cli\.json does not list it$")

    def test_reply_pattern_and_types(self):
        def bad(d):
            d["subcommands"]["claim"]["replies"][0]["pattern"] = "^(CLAIMED$"
            d["subcommands"]["ident"]["replies"][0]["json"]["pid"] = ["integer"]
        self.contract(bad)
        self.fails(r"^BAD claim reply #1: pattern '\^\(CLAIMED\$' does not compile$", r"^BAD ident reply #1: key pid has types ")

    def test_mod_anchor_must_match(self):
        self.edit("plugin/hooks/lib/helper.ts", "/^superseded ([0-9a-f]{8})$/", "/^superseded ([0-9a-f]{6,8})$/")
        self.fails(r"^STALE SRC handoff-state reply #5 \(mod\): plugin/hooks/lib/helper\.ts:\d+ does not hold ")


    # ---- planted required-flag forms (getopt specs, helpers given the opts hash)

    def fresh(self):
        self.tearDown()
        self.setUp()

    def test_getopt_spec_keeps_the_values_per_use(self):
        """`keep=s{1,}` takes one or more values per use; `keep=s@` one: the static fact tells them apart."""
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            self.assertEqual(self.flag(json.load(f), "evidence", "keep")["getopt_spec"], "keep=s{1,}")
        self.edit("plugin/helper/lib/skills/evidence_cmd.pm", "'keep=s{1,}' => \\my @keep", "'keep=s@' => \\my @keep")
        self.fails(r"^FLAG DIFFERS evidence --keep: source value  repeatable=True getopt_spec=keep=s@ at "
                   r"plugin/helper/lib/skills/evidence_cmd\.pm:\d+; cli\.json value repeatable=True getopt_spec=keep=s\{1,\} ")
        self.fresh()
        self.edit("plugin/helper/lib/skills/wait.pm", "'max=s'", "'max=i'")
        self.fails(r"^FLAG DIFFERS wait --max: .* getopt_spec=max=i at ")

    LOCATE = "    die skills::cli::usage('unexpected argument ' . $argv->[0]) if @$argv;\n"
    PREV = "    my $sid = args::init_sid($opt);\n"
    WAIT_OPTS = "    my $o = skills::cli::opts($argv, 'for=s@', 'while=s@', 'max=s', 'stall=s', 'deadline=s');\n"

    def plant_line(self, rel, anchor, code):
        """code on the anchor line itself, so no line moves."""
        self.edit(rel, anchor, anchor.rstrip("\n") + " " + code + "\n")

    def test_required_forms_are_read(self):
        """Each form requires the flag: the scan reads it (planted forms, kept as tests)."""
        loc, prev = "plugin/helper/lib/skills/locate.pm", "plugin/helper/cmd/prev-copy.pl"
        forms = [
            (loc, "die skills::cli::usage('--cwd DIR') unless length($o->{cwd} // '');", "locate", "cwd"),
            (loc, "die skills::cli::usage('--cwd DIR') if !length($o->{cwd} // '');", "locate", "cwd"),
            (loc, "my $cw = $o->{cwd} // die skills::cli::usage('--cwd DIR');", "locate", "cwd"),
            (loc, "length($o->{cwd} // '') or die skills::cli::usage('--cwd DIR');", "locate", "cwd"),
            (loc, "die skills::cli::usage('--cwd DIR') unless exists $o->{cwd};", "locate", "cwd"),
            (loc, "my $cwv = $o->{cwd}; die skills::cli::usage('--cwd DIR') unless defined $cwv;", "locate", "cwd"),
            (loc, "die skills::cli::usage('--cwd DIR') if not defined $o->{cwd};", "locate", "cwd"),
            (loc, "if (!length($o->{cwd} // '')) { die skills::cli::usage('--cwd DIR') }", "locate", "cwd"),
            (loc, "defined $o->{cwd} or die \"cwd\\n\";", "locate", "cwd"),
            (loc, "die skills::cli::usage('--cwd DIR')\n        unless defined $o->{cwd};", "locate", "cwd"),
            (prev, "die \"usage: --actor is required\\n\" unless length($opt->{actor} // '');", "prev-copy", "actor"),
            (prev, "my $act = $opt->{actor} // die \"usage: --actor is required\\n\";", "prev-copy", "actor"),
            (prev, "my $act = $opt->{actor}; die \"usage: --actor is required\\n\" unless defined $act;", "prev-copy", "actor"),
            (prev, "args::need($opt, $_) for qw(actor);", "prev-copy", "actor"),
            (prev, "die \"usage: --actor is required\\n\"\n        unless defined $opt->{actor};", "prev-copy", "actor"),
        ]
        for rel, code, sub, fl in forms:
            with self.subTest(code=code):
                self.fresh()
                self.plant_line(rel, self.LOCATE if rel == loc else self.PREV, code)
                self.fails(r"^REQUIRED {} --{}: the source requires it \({}:\d+\), cli\.json does not$".format(
                    sub, fl, re.escape(rel)))

    def test_required_in_a_helper_given_the_opts_hash(self):
        """_need($o, 'deadline') in the same file, and a lib/skills sub given $o, are read with their parameters."""
        self.edit("plugin/helper/lib/skills/wait.pm", self.WAIT_OPTS, self.WAIT_OPTS.rstrip("\n") + " _need($o, 'deadline');\n")
        self.edit("plugin/helper/lib/skills/wait.pm", "\nsub _int_in {",
                  "\nsub _need { my ($o, $k) = @_; die skills::cli::usage(\"--$k is required\") unless defined $o->{$k} }\nsub _int_in {")
        self.fails(r"^REQUIRED wait --deadline: the source requires it \(plugin/helper/lib/skills/wait\.pm:\d+\), cli\.json does not$")
        self.fresh()
        self.edit("plugin/helper/lib/skills/wait.pm", self.WAIT_OPTS,
                  self.WAIT_OPTS.rstrip("\n") + " skills::util::need_planted($o);\n")
        self.edit("plugin/helper/lib/skills/util.pm", "\nsub test_mode {",
                  "\nsub need_planted { my ($h) = @_; die skills::cli::usage('give a deadline') unless defined $h->{deadline} }\n"
                  "sub test_mode {")
        self.fails(r"^REQUIRED wait --deadline: the source requires it \(plugin/helper/lib/skills/util\.pm:\d+\), cli\.json does not$")

    def test_required_scan_fails_closed(self):
        loc = "plugin/helper/lib/skills/locate.pm"
        for code, want in (
                ("my $kk = 'cwd'; die skills::cli::usage('--cwd DIR') unless defined $o->{$kk};",
                 r"^REQUIRED UNREADABLE locate --\{\$o->\{\$kk\}\}: "),
                ("die skills::cli::usage('--cwd DIR') if !skills::util::is_dir($o->{cwd});",
                 r"^REQUIRED UNREADABLE locate --cwd: plugin/helper/lib/skills/locate\.pm:29 "),
                ("if (skills::util::is_dir($o->{cwd})) { die skills::cli::usage('--cwd DIR') unless -r $o->{cwd} }",
                 r"^REQUIRED UNREADABLE locate --cwd: ")):
            with self.subTest(code=code):
                self.fresh()
                self.plant_line(loc, self.LOCATE, code)
                self.fails(want)
        self.fresh()
        self.plant_line("plugin/helper/cmd/prev-copy.pl", self.PREV, "my @nn = ('actor'); args::need($opt, @nn);")
        self.fails(r"^REQUIRED UNREADABLE prev-copy --args::need: plugin/helper/cmd/prev-copy\.pl:12 ")
        # a two-flag condition through a hash slice is a constraint, which must be cited
        self.fresh()
        self.plant_line("plugin/helper/cmd/prev-copy.pl", self.PREV,
                        "my ($act, $cw) = @$opt{qw(actor cwd)}; die \"usage: --actor or --cwd\\n\" unless defined $act || defined $cw;")
        self.fails(r"^CONSTRAINT MISSING prev-copy: the usage die at plugin/helper/cmd/prev-copy\.pl:12 reads --actor, --cwd together")

    def test_value_checks_are_not_requirements(self):
        loc = "plugin/helper/lib/skills/locate.pm"
        # a check of whether the value is empty is no value form; the others check a given value, which is
        # no requirement either, but needs the flag's form at that line
        for code, form in (("die skills::cli::usage('--cwd DIR') if defined $o->{cwd} && $o->{cwd} eq '';", False),
                           ("if (defined $o->{cwd}) { die skills::cli::usage('--cwd DIR') unless -d $o->{cwd} }", True),
                           ("die skills::cli::usage('--cwd DIR') if ($o->{cwd} // '') eq 'x';", True)):
            with self.subTest(code=code):
                self.fresh()
                self.plant_line(loc, self.LOCATE, code)
                code_, out = run(["--check"], self.root)
                self.assertNotRegex(out, r"(?m)^REQUIRED")
                if form:
                    self.assertRegex(out, r"(?m)^FORM MISSING locate --cwd: plugin/helper/lib/skills/locate\.pm:\d+ checks a "
                                          r"given value")
                else:
                    self.assertEqual(code_, 0, out)

    def test_required_facts_are_two_way(self):
        def bad(d):
            f = self.flag(d, "ident", "root")
            f.update(required=True, required_src="plugin/helper/cmd/ident.pl:13", required_anchor="known => [qw(sid root log-dir)]")
            self.flag(d, "dispatch", "trigger")["required_by_hand"] = "planted"
            self.flag(d, "queue-add", "nonce").pop("required_by_hand")
        self.contract(bad)
        self.fails(r"^REQUIRED ident --root: cli\.json marks it required, but the source requires it nowhere the scan reads",
                   r"^REQUIRED dispatch --trigger: required_by_hand, but the scan reads the requirement ",
                   r"^REQUIRED queue-add --nonce: cli\.json marks it required, but ")

    def test_reply_content_against_the_cases(self):
        def bad(d):
            next(r for r in d["subcommands"]["log"]["replies"] if r.get("exit") == 3)["pattern"] = "^REJECTED: \\S+$"
            d["subcommands"]["ident"]["replies"][0]["json"]["watch"] = ["string"]
            d["subcommands"]["project"]["replies"] = [r for r in d["subcommands"]["project"]["replies"]
                                                      if not r.get("pattern", "").startswith("^nothing is committed")]
        self.contract(bad)
        self.fails(r"^REPLY CASE log: tests/helper/cases/\S+ log --sid \(exit 3\) prints 'REFUSED: row-too-large', which no reply ",
                   r"^REPLY CASE ident: tests/helper/cases/core/ident-watch/case\.json ident --sid \(exit 0\) gives watch the type null; "
                   r"the reply says \['string'\]$",
                   r"^REPLY CASE project: tests/helper/cases/skills/AT-RM-03-project-init/case\.json project init \(exit 0\) prints "
                   r"'nothing is committed: ")

    def test_pid_tokens_are_numbers(self):
        # WIN-ID-01 wants ident's pid as "$FOREIGN_PID{12044}": run.pl writes a token alone as a number
        self.contract(lambda d: d["subcommands"]["ident"]["replies"][0]["json"].update(pid=["string"]))
        self.fails(r"^REPLY CASE ident: tests/helper/cases/core/WIN-ID-01-records/case\.json ident --sid \(exit 0\) gives pid "
                   r"the type number; the reply says \['string'\]$")

    def test_phantom_exit(self):
        self.contract(lambda d: d["subcommands"]["ident"]["exits"].update(
            {"11": {"meaning": "stalled", "src": "plugin/assets/handoff-spec.json:538", "anchor": "\"stalled\": 11",
                    "untested": "never"}}))
        self.fails(r"^EXIT PHANTOM ident 11: the scan does not derive it, no case expects it, and its src "
                   r"plugin/assets/handoff-spec\.json:538 is not in ident's code")

    IDENT_LINE = "    my $c = rc::claude();\n"

    def test_exit_and_stdin_forms(self):
        for code, want in (("POSIX::_exit(5) if $ENV{PLANTED};", r"^EXIT MISSING ident 5: "),
                           ("my $in = readline(STDIN);", r"^STDIN ident: the source reads STDIN \(plugin/helper/cmd/ident\.pl:19\)"),
                           ("my @in = <>;", r"^STDIN ident: the source reads STDIN "),
                           ("open(my $in, '<&', \\*STDIN) or die; my $x = <$in>;", r"^STDIN ident: the source reads STDIN "),
                           ("die 'usage: --log-dir must be absolute' . \"\\n\" if defined $opt->{'log-dir'} && $opt->{'log-dir'} !~ m{^/};",
                            r"^WRITES BEFORE ident exit 64: plugin/helper/cmd/ident\.pl:19 come after args::init_sid")):
            with self.subTest(code=code):
                self.fresh()
                self.plant_line("plugin/helper/cmd/ident.pl", self.IDENT_LINE, code)
                self.fails(want)
        self.fresh()
        self.edit("plugin/helper/cmd/log.pl", "my @STREAM_FLAGS",
                  "    die \"usage: --root or --log-dir\\n\"\n        if $opt->{root} && $opt->{'log-dir'};\nmy @STREAM_FLAGS")
        self.fails(r"^CONSTRAINT MISSING log: the usage die at plugin/helper/cmd/log\.pl:\d+ reads --root, --log-dir together")

    def test_getopt_refusal_that_logs_first(self):
        self.contract(lambda d: d["subcommands"]["heal-check"]["exits"]["3"].pop("writes_before"))
        self.fails(r"^WRITES BEFORE heal-check exit 3: the refusal at plugin/helper/lib/skills/heal\.pm:\d+ logs a row first ")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["project"]["exits"]["3"]["writes_before"].update(verbs=["copy"]))
        self.fails(r"^WRITES BEFORE project exit 3: .* for verb init$")

    def test_verbs_are_derived(self):
        self.edit("plugin/helper/cmd/handoff-turn.pl", "$verb =~ /^(open|supersede|close)$/", "$verb =~ /^(open|supersede|close|reopen)$/")
        self.contract(lambda d: d["subcommands"]["notice"]["verbs"].update(
            planted={"src": "plugin/helper/cmd/notice.pl:19", "anchor": "claim"}))
        self.fails(r"^VERB NEW handoff-turn reopen: the source dispatches it \(plugin/helper/cmd/handoff-turn\.pl:23\)",
                   r"^VERB GONE notice planted: ")

    def test_manual_flag_in_a_regex_fails_closed(self):
        for code in ("    } elsif ($a =~ /^--keep$/) { $days = 0;\n", "    } elsif ($a =~ /\\A--(\\w+)\\z/ && $1 eq 'keep') { $days = 0;\n"):
            with self.subTest(code=code):
                self.fresh()
                self.edit("plugin/helper/cmd/watch.pl", "    } else {\n        _usage();\n    }\n}\n",
                          code + "    } else {\n        _usage();\n    }\n}\n")
                self.fails(r"^UNREADABLE plugin/helper/cmd/watch\.pl: plugin/helper/cmd/watch\.pl:\d+: the regex /.*--.*/ names a flag ")

    def test_mod_flag_through_a_parameter(self):
        with open(os.path.join(self.root, "plugin/hooks/lib/helper.ts"), "a", encoding="utf-8") as f:
            f.write("\nexport async function probe(d: Deps, flag: string): Promise<RunResult> {\n"
                    "  return call(d, ['ident', flag, 'x'])\n}\n")
        self.fails(r"^MOD UNREADABLE plugin/hooks/lib/helper\.ts:\d+: `flag` sits where a flag may be")

    def test_sid_invalid_exit(self):
        self.contract(lambda d: self.flag(d, "begin", "sid")["form"].update(invalid_exit=64))
        self.fails(r"^FORM begin --sid: invalid_exit is 64; plugin/helper/lib/skills/begin\.pm:77 gives 'ignored'$")


    # ---- planted requirement scopes: shift words, verb scopes, constraint rules

    WAIT_DEADLINE = "    die skills::cli::usage('--deadline must be an epoch in seconds') if defined $deadline && $deadline !~ /\\A[0-9]{1,12}\\z/;\n"
    DEADLINE_REQ = "die skills::cli::usage('--deadline is required') unless defined $o->{deadline};"

    def test_a_shift_word_does_not_hide_a_requirement(self):
        """Only a manual parser's `$v = shift @ARGV` just before the check skips it, not the word anywhere."""
        wait = "plugin/helper/lib/skills/wait.pm"
        for before, code in (("    # the clock may shift\n", self.DEADLINE_REQ),
                             ("", "die skills::cli::usage('--deadline is required (no shift)') unless defined $o->{deadline};")):
            with self.subTest(code=code):
                self.fresh()
                self.edit(wait, self.WAIT_DEADLINE, before + self.WAIT_DEADLINE.rstrip("\n") + " " + code + "\n")
                self.fails(r"^REQUIRED wait --deadline: the source requires it \(plugin/helper/lib/skills/wait\.pm:\d+\)")

    def test_required_scope_is_checked(self):
        """Each of true, a verb list and {when} must be the scope the source requires the flag in."""
        cases = [
            (lambda d: self.flag(d, "notice", "id").update(required=True), r"^REQUIRED notice --id: cli\.json marks it required for text"),
            (lambda d: self.flag(d, "notice", "id").update(required=["text"]), r"^REQUIRED notice --id: cli\.json marks it required for text"),
            (lambda d: self.flag(d, "handoff-turn", "reason").update(required=["close"]),
             r"^REQUIRED handoff-turn --reason: cli\.json marks it required for close"),
            (lambda d: self.flag(d, "handoff-turn", "ht").update(required=["open"]),
             r"^REQUIRED handoff-turn --ht: the source requires it \(plugin/helper/cmd/handoff-turn\.pl:26\), cli\.json does not for every form"),
            (lambda d: self.flag(d, "dispatch", "nonce").update(required={"when": "with --idle only"}),
             r"^REQUIRED dispatch --nonce: cli\.json says \{\"when\": \.\.\.\}, but plugin/helper/cmd/dispatch\.pl:22 requires it for every form"),
            (lambda d: self.flag(d, "wait", "for").update(required={"when": "never"}),
             r"^REQUIRED wait --for: cli\.json says \{\"when\": \.\.\.\}, but plugin/helper/lib/skills/wait\.pm:55 requires it"),
            (lambda d: self.flag(d, "log", "json").update(required=True),
             r"^REQUIRED log --json: cli\.json marks it required, but the source requires it only under a condition"),
        ]
        for change, want in cases:
            with self.subTest(want=want):
                self.fresh()
                self.contract(change)
                self.fails(want)

    def test_constraint_rule_is_checked(self):
        """A constraint's rule is evaluated against its die's condition over the flags given or not."""
        def k(d, sub, rule):
            next(x for x in d["subcommands"][sub]["constraints"] if x["rule"] in ("one_of", "not_together"))["rule"] = rule
        for sub, rule, want in (("evidence", "exactly_one", r"^CONSTRAINT evidence constraint #1: with --\w+, --\w+ given the source takes argv, the rule exactly_one says it refuses"),
                                ("log", "one_of", r"^CONSTRAINT log constraint #1: with none of them given the source takes argv, the rule one_of says it refuses")):
            with self.subTest(sub=sub):
                self.fresh()
                self.contract(lambda d: k(d, sub, rule))
                self.fails(want)

    def test_unread_flag_reads_fail_closed(self):
        """A refusal that names a flag its condition does not read the way the scan does is reported;
        `$$o{x}`, `$o -> {x}`, `my $p = $o` and `my %h = %$o` are read."""
        wait = "plugin/helper/lib/skills/wait.pm"
        req = r"^REQUIRED wait --deadline: the source requires it \(plugin/helper/lib/skills/wait\.pm:\d+\)"
        unread = r"^REQUIRED UNREADABLE wait --deadline: plugin/helper/lib/skills/wait\.pm:\d+ names the flag in its message"
        for code, want in (("die skills::cli::usage('--deadline is required') unless defined $$o{deadline};", req),
                           ("my $p = $o; die skills::cli::usage('--deadline is required') unless defined $p->{deadline};", req),
                           ("my %h = %$o; die skills::cli::usage('--deadline is required') unless $h{deadline};", req),
                           ("die skills::cli::usage('--deadline is required') unless defined $o -> {deadline};", req),
                           ("defined $o->{deadline} ? 1 : die skills::cli::usage('--deadline is required');", unread),
                           ("die skills::cli::usage('--deadline is required') unless grep { $_ eq 'deadline' } keys %$o;", unread),
                           ("die \"--deadline is required\\n\" unless grep { $_ eq 'deadline' } keys %$o;", unread)):
            with self.subTest(code=code):
                self.fresh()
                # a line of its own (the deadline line has the flag's form)
                self.edit(wait, self.WAIT_DEADLINE, self.WAIT_DEADLINE + "    " + code + "\n")
                self.fails(want)

    def test_a_name_after_a_qw_group_is_read(self):
        """Every qw group and quoted word of a parse list is read; anything else fails closed."""
        ident = "plugin/helper/cmd/ident.pl"
        for lst, want in (("[qw(sid root log-dir), 'extra']", r"^FLAG NEW ident --extra: value flag"),
                          ("[qw(sid root log-dir), qw(extra)]", r"^FLAG NEW ident --extra: value flag"),
                          ("[qw(sid root log-dir), @more]", r"^UNREADABLE plugin/helper/cmd/ident\.pl: a name list holds '@more'")):
            with self.subTest(lst=lst):
                self.fresh()
                self.edit(ident, "known => [qw(sid root log-dir)]", "known => " + lst)
                self.fails(want)

    def test_repeatable_needs_an_array_destination(self):
        """A `=s{1,}` stored in the opts hash keeps only the last value."""
        self.edit("plugin/helper/lib/skills/wait.pm", "'deadline=s');", "'deadline=s', 'tag=s{1,}');")
        out = self.fails(r"^FLAG NEW wait --tag: value flag at plugin/helper/lib/skills/wait\.pm:\d+")
        st = CC.extract(CC.Tree(self.root))
        self.assertFalse(self.flag(st, "wait", "tag")["repeatable"], out)

    def test_required_by_hand_needs_a_refusal(self):
        """The src of required_by_hand holds a refusal that reads the flag, not just the flag's name."""
        self.contract(lambda d: self.flag(d, "queue-add", "file").update(
            required=True, required_src="plugin/helper/cmd/queue-add.pl:171", required_anchor="file",
            required_by_hand="planted"))
        self.fails(r"^REQUIRED queue-add --file: required_by_hand, but required_src plugin/helper/cmd/queue-add\.pl:171 holds no refusal")

    def test_a_requirement_after_a_refusal_says_so(self):
        """The verb flags of handoff-turn come after its no-log-folder refusal (exit 3 first)."""
        self.contract(lambda d: self.flag(d, "handoff-turn", "nonce").pop("missing"))
        self.fails(r"^REQUIRED handoff-turn --nonce: plugin/helper/cmd/handoff-turn\.pl:31 comes after the refusal at "
                   r"plugin/helper/cmd/handoff-turn\.pl:29 \(exit 3 first\); give `missing` naming handoff-turn\.pl:29$")

    def test_value_forms(self):
        """Every check of a given value has its form, and the form is the one the line applies."""
        self.contract(lambda d: self.flag(d, "dispatch", "nonce").pop("form"))
        self.fails(r"^FORM MISSING dispatch --nonce: plugin/helper/cmd/dispatch\.pl:23 checks a given value")
        for change, want in (
                (lambda d: self.flag(d, "dispatch", "nonce")["form"].update(end="\\z"),
                 r"^FORM dispatch --nonce: end is '\\\\z', the Perl pattern ends with \$"),
                (lambda d: self.flag(d, "dispatch", "channel")["form"].update(values=["mod-hook", "classic"]),
                 r"^FORM dispatch --channel: values \['mod-hook', 'classic'\] at plugin/helper/lib/dispatch\.pm:16; the line takes"),
                (lambda d: self.flag(d, "handoff-turn", "ht")["form"].update(pattern="^[0-9a-f]{6}$"),
                 r"^FORM handoff-turn --ht: the line applies"),
                (lambda d: self.flag(d, "handoff-turn", "reason")["form"].update(invalid="usage error, exit 64"),
                 r"^FORM handoff-turn --reason: plugin/helper/cmd/handoff-turn\.pl:45 comes after the refusal at "),
                (lambda d: self.flag(d, "dispatch", "actor").update(form={"src": "plugin/helper/cmd/dispatch.pl:25", "anchor": "actor",
                                                                          "test": "anything", "invalid": "x", "invalid_exit": 64}),
                 r"^FORM dispatch --actor: test, but src plugin/helper/cmd/dispatch\.pl:25 applies a pattern")):
            with self.subTest(want=want):
                self.fresh()
                self.contract(change)
                self.fails(want)
        # a new value check in the source
        self.fresh()
        self.plant_line("plugin/helper/lib/skills/locate.pm", self.LOCATE,
                        "die skills::cli::usage('--cwd DIR') if defined $o->{cwd} && $o->{cwd} !~ m{^/};")
        self.fails(r"^FORM MISSING locate --cwd: plugin/helper/lib/skills/locate\.pm:\d+ checks a given value")

    CACHE_IF = "    if (!$opt || @$rest || (defined $opt->{color} && $opt->{color} !~ /\\A(?:auto|always|never)\\z/)) {\n"

    def test_a_printed_usage_block_is_a_refusal(self):
        """A usage line printed to stderr in an `if (...) {` block that returns (cache.pl, usage.pl) refuses
        argv like a usage die: its condition's value checks need forms, cited at the block's header, with the
        code the block returns; a flag whose absence alone never refuses there (never_alone) is no
        requirement, a conditional one stays REQUIRED UNREADABLE."""
        cache = "plugin/helper/cmd/cache.pl"
        self.contract(lambda d: self.flag(d, "cache", "color").pop("form"))
        self.fails(r"^FORM MISSING cache --color: plugin/helper/cmd/cache\.pl:23 checks a given value")
        for change, want in (
                (lambda d: self.flag(d, "cache", "color")["form"].update(invalid_exit=64),
                 r"^FORM cache --color: invalid_exit is 64; plugin/helper/cmd/cache\.pl:23 gives 0$"),
                (lambda d: self.flag(d, "cache", "color")["form"].update(pattern="^(?:auto|always)$"),
                 r"^FORM cache --color: the line applies"),
                (lambda d: self.flag(d, "cache", "color")["form"].update(src="plugin/helper/cmd/cache.pl:25"),
                 r"^FORM MISSING cache --color: plugin/helper/cmd/cache\.pl:23 checks a given value")):
            with self.subTest(want=want):
                self.fresh()
                self.contract(change)
                self.fails(want)
        # the flag's absence refuses: a requirement, which cli.json does not give
        self.fresh()
        self.edit(cache, self.CACHE_IF, "    if (!$opt || @$rest || !defined $opt->{color}) {\n")
        self.fails(r"^REQUIRED cache --color: the source requires it \(plugin/helper/cmd/cache\.pl:23\)")
        # its absence refuses only with positionals given: a conditional requirement the scan cannot state
        self.fresh()
        self.edit(cache, self.CACHE_IF, "    if (!$opt || (@$rest && !defined $opt->{color})) {\n")
        self.fails(r"^REQUIRED UNREADABLE cache --color: plugin/helper/cmd/cache\.pl:23 refuses argv on a condition")
        # a printed usage line outside an `if (...) {` block is no refusal of a value
        st = CC.extract(CC.Tree(REPO))
        self.assertNotIn("color", st["subcommands"]["cache"]["required_by"])

    USAGE_IF = "    if (!$opt || @$rest) {\n"
    USAGE_PRINT = "        print STDERR \"usage: usage [--sid <id>] [--stdin]\\n\";\n"

    def test_every_stderr_print_spelling_is_a_refusal(self):
        """The printed usage refusal reads every spelling of a print to stderr (print or printf with
        STDERR, in parentheses or not, a {*STDERR} block, warn): a planted `!defined $opt->{sid}`
        in usage's block is a requirement in each; in an elsif block it is a conditional one."""
        usage = "plugin/helper/cmd/usage.pl"
        msg = "\"usage: usage [--sid <id>] [--stdin]\\n\""
        for spelling in ("print STDERR " + msg, "print(STDERR " + msg + ")", "printf STDERR " + msg,
                         "printf(STDERR " + msg + ")", "print {*STDERR} " + msg, "print {\\*STDERR} " + msg,
                         "warn " + msg, "warn(" + msg + ")"):
            with self.subTest(spelling=spelling):
                self.fresh()
                self.edit(usage, self.USAGE_IF + self.USAGE_PRINT,
                          "    if (!$opt || @$rest || !defined $opt->{sid}) {\n        " + spelling + ";\n")
                self.fails(r"^REQUIRED usage --sid: the source requires it \(plugin/helper/cmd/usage\.pl:18\)")
        # an elsif block: its refusal runs only when the branches before it did not: conditional
        self.fresh()
        self.edit(usage, self.USAGE_IF, "    if (!@argv) {\n        return 0;\n"
                                        "    } elsif (!$opt || @$rest || !defined $opt->{sid}) {\n")
        self.fails(r"^REQUIRED usage --sid: the source requires it under a condition \(plugin/helper/cmd/usage\.pl:20\), "
                   r"cli\.json does not$")

    def test_a_printed_usage_block_is_cited_at_its_header(self):
        """One citation for a printed usage block: its `if` header (cache.pl:23), for forms, requirements,
        CONSTRAINT MISSING and a constraint's src alike; a constraint citing the print line holds no
        refusal the check can read, and a wrong rule at the header fails."""
        cache = "plugin/helper/cmd/cache.pl"
        self.edit(cache, self.CACHE_IF, self.CACHE_IF.replace("@$rest || ", "@$rest || ($opt->{json} && !defined $opt->{sid}) || "))
        self.fails(r"^CONSTRAINT MISSING cache: the usage die at plugin/helper/cmd/cache\.pl:23 reads --json, --sid, --color together; no constraint cites it$")
        good = {"rule": "needs", "flags": ["json", "sid"], "src": "plugin/helper/cmd/cache.pl:23", "anchor": "$opt->{json}"}
        self.contract(lambda d: d["subcommands"]["cache"].__setitem__("constraints", [dict(good)]))
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)
        for change, want in ((dict(good, src="plugin/helper/cmd/cache.pl:25", anchor="usage: cache"),
                              r"^CONSTRAINT cache constraint #1: plugin/helper/cmd/cache\.pl:25 holds no refusal the check can read$"),
                             (dict(good, rule="not_together"),
                              r"^CONSTRAINT cache constraint #1: with --json, --sid given the source refuses argv, the rule "
                              r"not_together says it refuses$|^CONSTRAINT cache constraint #1: with --json given the source "
                              r"refuses argv, the rule not_together says it takes$")):
            with self.subTest(change=change):
                self.contract(lambda d, c=change: d["subcommands"]["cache"].__setitem__("constraints", [c]))
                self.fails(want)

    def test_never_alone(self):
        """never_alone: True only when every assignment that refuses with the flag missing refuses with it given."""
        def na(cond):
            # the condition's mask as masked() makes it: every string or regex literal's characters `_`
            mask = list(cond)
            for a, b, kind in CC.perllex.lex(cond).regions:
                for i in range(a, b):
                    mask[i] = " " if kind in ("comment", "pod") else "_"
            mask = "".join(mask)
            return CC.never_alone(cond, mask, CC.Reader(["color", "sid"]).reads(cond, mask, {}), "color")
        self.assertTrue(na("!$opt || @$rest || (defined $opt->{color} && $opt->{color} !~ /\\A(?:auto)\\z/)"))
        self.assertFalse(na("!$opt || (@$rest && !defined $opt->{color})"))
        self.assertFalse(na("@$rest || !defined $opt->{color}"))
        # a check of the value alone: its absence never refuses
        self.assertTrue(na("@$rest && $opt->{color} =~ /x/"))

    def test_empty_stderr_vector_wants_no_stderr(self):
        """A vector's `"stderr": ""` means no stderr line at all: the meter's path stays silent."""
        self.contract(lambda d: self.flag(d, "cache", "color")["form"]["vectors"][0].update(stderr=""))
        code, out = run(["--check", "--vectors"], self.root)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^VECTOR cache --color form 1 vector 1: stderr 'usage: cache \[--sid <id>\].*' \(want none\)")
        self.fresh()
        # the meter's path loses main.pl's quiet stderr and cache.pl's own guard
        self.edit("plugin/helper/main.pl", "my $QUIET = $sub eq 'cache' && grep { $_ eq '--bar' } @ARGV;", "my $QUIET = 0;")
        self.edit("plugin/helper/cmd/cache.pl", "            unless grep { $_ eq '--bar' } @argv;\n", "            ;\n")
        code, out = run(["--check", "--vectors"], self.root)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^VECTOR cache --color form 1 vector 2: stderr 'usage: cache .*' \(want none\)")

    def test_mod_argv_changed_out_of_sight(self):
        """An argv array given to a function, aliased by a cast, pushed through Array.prototype or
        Object.assign before the call is MOD UNREADABLE; `call (` and `call?.(` are calls too."""
        head = "\nexport async function probe(d: Deps): Promise<RunResult> {\n  const args = ['ident', '--sid', 'x']\n"
        for body, want in (
                ("  addExtra(args)\n  return call(d, args)\n}\nfunction addExtra(a: string[]): void { a.push('--bogus') }\n",
                 r"`args` is used other than by \.push\(\.\.\.\) before the call"),
                ("  const b = args as string[]\n  b.push('--bogus')\n  return call(d, args)\n}\n",
                 r"`args` is used other than by \.push\(\.\.\.\) before the call"),
                ("  Array.prototype.push.call(args, '--bogus')\n  return call(d, args)\n}\n",
                 r"`args` is used other than by \.push\(\.\.\.\) before the call"),
                ("  Object.assign(args, { 3: '--bogus' })\n  return call(d, args)\n}\n",
                 r"`args` is used other than by \.push\(\.\.\.\) before the call"),
                ("  return call (d, ['ident', '--bogus'])\n}\n", r"^MOD UNKNOWN plugin/hooks/lib/helper\.ts:\d+: `ident` flag --bogus"),
                ("  return call?.(d, ['ident', '--bogus'])\n}\n", r"^MOD UNKNOWN plugin/hooks/lib/helper\.ts:\d+: `ident` flag --bogus")):
            with self.subTest(body=body):
                self.fresh()
                with open(os.path.join(self.root, "plugin/hooks/lib/helper.ts"), "a", encoding="utf-8") as f:
                    f.write(head + body)
                self.fails(want)

    CLAIM_REFUSED = "    if ($r eq 'REFUSED') { args::out(\"REFUSED: $who\"); return 3 }\n"

    def test_replies_against_the_print_sites(self):
        """Every stdout print of a subcommand is some reply's src or sites, and a reply's pattern begins
        the way its line's literal does."""
        claim = "plugin/helper/cmd/claim.pl"
        self.plant_line(claim, "    my ($r, $who) = resumeblock::claim($sid, $opt->{nonce}, $opt->{channel});\n",
                        "args::out('BUSY') if $ENV{X_PLANTED};")
        self.fails(r"^REPLY MISSING claim: plugin/helper/cmd/claim\.pl:16 prints to stdout; no reply cites it")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["claim"]["replies"].pop(2))
        self.fails(r"^REPLY MISSING claim: plugin/helper/cmd/claim\.pl:17 prints to stdout")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["claim"]["replies"][2].update(pattern="^DENIED$"))
        self.fails(r"^REPLY claim reply #3: plugin/helper/cmd/claim\.pl:17 prints 'REFUSED: '\.\.\., which no pattern of the reply "
                   r"begins with \(\^DENIED\$\)$")

    def test_latent_stdin_positional_and_exit_forms(self):
        """STDIN->getline, a dup of fd 0, a two-argument open of `-`, a STDIN read in a lib callee, `@{$rest}`, a
        ternary exit code and an `exit N` in a lib callee are derived."""
        ident = "plugin/helper/cmd/ident.pl"
        anchor = "    my $sid = args::init_sid($opt);\n"
        for code in ("my $x = STDIN->getline if $ENV{X_PLANTED};", "open(my $in, '<&', 0) if $ENV{X_PLANTED};",
                     "open(my $in, '-') if $ENV{X_PLANTED};"):
            with self.subTest(code=code):
                self.fresh()
                self.plant_line(ident, anchor, code)
                self.fails(r"^STDIN ident: the source reads STDIN \(plugin/helper/cmd/ident\.pl:\d+\)")
        self.fresh()
        self.edit("plugin/helper/lib/rc.pm", "sub claude {\n", "sub claude {\n    my $planted = <STDIN> if $ENV{X_PLANTED};\n")
        self.fails(r"^STDIN ident: the source reads STDIN \(plugin/helper/lib/rc\.pm:\d+\)")
        self.fresh()
        self.edit("plugin/helper/lib/rc.pm", "sub claude {\n", "sub claude {\n    exit 9 if $ENV{X_PLANTED};\n")
        self.fails(r"^EXIT MISSING ident 9: the source can exit with it \(plugin/helper/lib/rc\.pm:\d+\)")
        self.fresh()
        self.plant_line(ident, anchor, "return $ENV{X_PLANTED} ? 0 : 5 if $ENV{X_OTHER};")
        self.fails(r"^EXIT MISSING ident 5: the source can exit with it \(plugin/helper/cmd/ident\.pl:\d+\)")
        self.fresh()
        self.edit("plugin/helper/cmd/measure.pl", "die \"usage: measure --sid S --compact | measure <handoff>\\n\" unless @$rest == 1;",
                  "die \"usage: measure --sid S --compact | measure <handoff>\\n\" unless @{$rest} == 1;")
        code, out = run(["--check"], self.root)
        self.assertNotRegex(out, r"(?m)^POSITIONAL")

    def test_a_second_sid_check_and_more_row_writers(self):
        """A sid check on another line needs its own form; skills::ctx::log and watch::ctx::log_row are row writers."""
        sc = "plugin/helper/lib/skills/session_cmds.pm"
        anchor = "    my $ctx = skills::ctx::new({});\n    my $id = skills::ctx::resolve_sid($ctx, $o->{sid});\n"
        self.edit(sc, anchor, "    die skills::cli::usage('--sid is not a session id') if defined $o->{sid} && "
                              "!skills::ctx::valid_sid($o->{sid});\n" + anchor)
        self.fails(r"^FORM MISSING pin --sid: plugin/helper/lib/skills/session_cmds\.pm:\d+ checks a given value")
        for w in ("skills::ctx::log($ctx, 'planted', {});", "watch::ctx::log_row($ctx, 'planted', {});"):
            with self.subTest(w=w):
                self.fresh()
                self.edit(sc, "    die skills::cli::refuse('no-session') if ($id->{degraded} // '') eq 'no-session-id';\n",
                          "    " + w + "\n    die skills::cli::refuse('no-session') if ($id->{degraded} // '') eq 'no-session-id';\n")
                self.fails(r"^WRITES BEFORE pin exit 3: the refusal at plugin/helper/lib/skills/session_cmds\.pm:\d+ logs a row first")


class FollowedValuesAndReplies(unittest.TestCase):
    """Planted forms: values followed into callees, derived steps, whole patterns,
    reply formats and exits, print spellings, rule ids, flag verbs, mod values, vectors."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)
    flag = staticmethod(Planted.flag)

    SC = "plugin/helper/lib/skills/session_cmds.pm"
    DISP = "plugin/helper/cmd/dispatch.pl"
    WAIT = "plugin/helper/lib/skills/wait.pm"

    @staticmethod
    def reply(doc, sub, code):
        return [r for r in doc["subcommands"][sub]["replies"] if r.get("exit") == code][0]

    def test_token_check_in_a_callee(self):
        """Receipt's --drift/--adopt are checked in _tokens, after a split and a trim."""
        self.edit(self.SC, "/\\A[a-z0-9][a-z0-9_:-]{0,31}\\z/i", "/\\A[a-z][a-z0-9_:-]{0,31}\\z/i")
        self.fails(r"^STALE SRC receipt --drift form: plugin/helper/lib/skills/session_cmds\.pm:\d+ does not hold")

    def test_a_dropped_callee_form(self):
        """The `bad condition` die of wait --for, in _parse_cond, reached through map over @{ $o->{for} }."""
        def ch(d):
            f = self.flag(d, "wait", "for")
            f["form"] = [x for x in f["form"] if not x["src"].endswith(":145")]
        self.contract(ch)
        self.fails(r"^FORM MISSING wait --for: plugin/helper/lib/skills/wait\.pm:145 checks a given value")

    def test_stage_and_log_checks(self):
        self.edit("plugin/helper/lib/skills/stage.pm", "[0-9a-f]{8}\\z}", "[0-9a-f]{6}\\z}")
        self.fails(r"^STALE SRC stamp --stage form: plugin/helper/lib/skills/stage\.pm:18 does not hold the pattern ")
        self.fresh()
        self.edit("plugin/helper/cmd/log.pl", "$line =~ s/\\r?\\n+\\z//;", "$line =~ s/\\n+\\z//;")
        self.fails(r"^STALE SRC log --json form derived: plugin/helper/cmd/log\.pl:27 reads")

    def test_stall_needs_for(self):
        # since 0.1.11 wait's `--stall needs a marker: or exit: condition` die sits inside
        # `my $parsed = eval { ... };` and reads $stall and @watched, not the two flags: the
        # refusal names --stall, so with no constraint citing it the flag is unreadable there
        self.contract(lambda d: d["subcommands"]["wait"].update(constraints=None))
        self.fails(r"^REQUIRED UNREADABLE wait --stall: plugin/helper/lib/skills/wait\.pm:72 names the flag in its message")

    def test_a_changed_derived_step(self):
        self.edit(self.DISP, "$idle = $idle eq '1' ? 'true'", "$idle = $idle eq '1' || $idle eq 'yes' ? 'true'")
        self.fails(r"^STALE SRC dispatch --idle form derived: plugin/helper/cmd/dispatch\.pl:36 reads")

    def test_whole_patterns(self):
        self.edit(self.DISP, "$opt->{'instr-sha8'} !~ /^[0-9a-f]{8}$/;", "$opt->{'instr-sha8'} !~ /^[0-9a-f]{8}$/i;")
        self.fails(r"^FORM dispatch --instr-sha8: flags is '', the Perl pattern's modifiers are 'i'")
        self.fresh()
        self.edit(self.DISP, "$opt->{'instr-sha8'} !~ /^[0-9a-f]{8}$/;", "$opt->{'instr-sha8'} !~ /[0-9a-f]{8}$/;")
        self.contract(lambda d: [x for x in [self.flag(d, "dispatch", "instr-sha8")["form"]]
                                 if x.update(anchor="!~ /[0-9a-f]{8}$/") or True])
        self.fails(r"^FORM dispatch --instr-sha8: the Perl pattern \[0-9a-f\]\{8\}\$ has no start anchor")
        self.fresh()
        self.contract(lambda d: self.flag(d, "dispatch", "nonce")["form"].update(pattern="[0-9a-f]{8}"))
        self.fails(r"^FORM dispatch --nonce: the Perl pattern \^\[0-9a-f\]\{8\}\$ starts with \^")
        self.fresh()
        self.contract(lambda d: self.flag(d, "receipt", "calls")["form"].pop("classes"))
        self.fails(r"^FORM receipt --calls: classes is None; the pattern's .* say 'unicode'")

    def test_validator_and_values_hash(self):
        self.edit("plugin/helper/lib/nonce.pm", "$_[0] =~ /^[0-9a-f]{8}$/ ? 1 : 0 }",
                  "$_[0] =~ /^[0-9a-f]{8}$/ && $_[0] ne '00000000' ? 1 : 0 }")
        self.fails(r"^FORM dispatch --nonce: the validator nonce::valid \(plugin/helper/lib/nonce\.pm:\d+\) checks more than one regex")
        self.fresh()
        self.edit("plugin/helper/lib/dispatch.pm", "our %TAGS = map { $_ => 1 } qw(midturn auto chain measured handoff queue native native-plus);",
                  "our %TAGS = map { $_ => 1 } qw(midturn auto chain measured handoff queue native native-plus);\n$CHANNELS{extra} = 1;")
        self.fails(r"^FORM dispatch --channel: %CHANNELS \(plugin/helper/lib/dispatch\.pm:\d+\) is changed after its definition")

    def test_reply_formats(self):
        self.contract(lambda d: self.reply(d, "wait", 12).update(pattern="^wait: ended .+ \\((gone|reused)\\) before .+$"))
        self.fails(r"^REPLY wait reply #\d+: plugin/helper/lib/skills/wait\.pm:104 prints 'wait: ended ab \(deleted\) before ab'")
        self.fresh()
        self.contract(lambda d: self.reply(d, "wait", 0).update(pattern="^wait: done .*$"))
        self.fails(r"^REPLY wait reply #\d+: plugin/helper/lib/skills/wait\.pm:100 prints the fixed text 'wait: done' \.\.\. 'after'")
        self.fresh()
        self.contract(lambda d: self.reply(d, "wait", 3).update(pattern="^REFUSED: .+$"))
        self.fails(r"^REPLY wait exit 3: plugin/helper/lib/skills/wait\.pm:\d+ prints the fixed text 'REFUSED:' \.\.\. 'not-regular'")
        self.fresh()
        self.contract(lambda d: self.reply(d, "wait", 0).update(loose="x"))
        self.fails(r"^REPLY wait reply #\d+: loose, but every print's fixed text is in its patterns")

    def test_reply_exits(self):
        self.contract(lambda d: self.reply(d, "wait", 10).update(exit=11))
        self.fails(r"^REPLY wait reply #\d+: plugin/helper/lib/skills/wait\.pm:115 prints it and then gives exit 10; the reply says 11",
                   r"^REPLY CASE wait: \S+ wait --for \(exit 10\) prints 'wait: pending .*'; no reply with exit 10")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["wait"].update(
            replies=[r for r in d["subcommands"]["wait"]["replies"] if r.get("exit") != 13]))
        self.fails(r"^REPLY CASE wait: \S+ wait --for \(exit 13\) prints 'wait: overdue .*'; no reply with exit 13")
        self.fresh()
        self.contract(lambda d: [r for r in d["subcommands"]["claim"]["replies"] if r.get("pattern") == "^CLAIMED$"][0].update(exit=3))
        self.fails(r"^REPLY claim reply #\d+: plugin/helper/cmd/claim\.pl:18 prints it and then gives exit 0; the reply says 3")

    def test_print_spellings(self):
        for new in ("syswrite(STDOUT, \"NOTE: hello\\n\");", "print {*STDOUT} \"x\\n\";", "STDOUT->print(\"x\\n\");"):
            with self.subTest(new=new):
                self.fresh()
                self.edit("plugin/helper/cmd/claim.pl", "my $sid = args::init_sid($opt);", "my $sid = args::init_sid($opt); " + new)
                self.fails(r"^REPLY MISSING claim: plugin/helper/cmd/claim\.pl:12 prints to stdout")
        self.fresh()
        self.edit("plugin/helper/lib/resumeblock.pm", "        return ('CLAIMED');", "        args::out('CLAIMED early');\n        return ('CLAIMED');")
        self.fails(r"^REPLY MISSING claim: plugin/helper/lib/resumeblock\.pm:\d+ prints to stdout")

    def test_rule_ids_flag_verbs_and_mod_values(self):
        self.contract(lambda d: d["rules"].pop(2))
        self.fails(r"^RULES cli\.json: the rule ids are ")
        self.fresh()
        self.contract(lambda d: self.flag(d, "handoff-turn", "why").update(verbs=["close", "open"]))
        self.fails(r"^FLAG VERBS handoff-turn --why: verbs lists open, whose code never reads the flag")
        self.fresh()
        self.edit("plugin/hooks/lib/helper.ts", "'--stream', 'paths', '--stdin']", "'--stream', 'pathz', '--stdin']")
        self.fails(r"^MOD VALUE plugin/hooks/lib/helper\.ts:\d+: `log` passes --stream 'pathz'")

    def test_vectors_are_rerun(self):
        self.contract(lambda d: d["rules"][5]["vectors"][0]["opt"].update(sid="X"))
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)
        code, out = run(["--check", "--vectors"], self.root)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^VECTOR rule args-forms vector 1: the helper gives ")
        self.fresh()
        self.contract(lambda d: [r for r in d["subcommands"]["ident"]["replies"] if r.get("form") == "json"][0]["json"]
                      .update(pid="string"))
        code, out = run(["--check", "--vectors"], self.root)
        self.assertRegex(out, r"(?m)^VECTOR ident reply #1 vector 1: prints pid as number; the reply says string")



class PortFixes(unittest.TestCase):
    """cli.json port_fixes (the three fixes, the six small flaws, CW-1, T11-Q3, H-1): what the native helper
    does where it does not copy Perl."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)

    def test_port_fixes(self):
        """cli.json port_fixes: ids, anchors, scenarios that name the fix and a ledger row per fix"""
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        self.assertEqual([e["id"] for e in doc["port_fixes"]], list(CC.PORT_FIX_IDS))
        self.contract(lambda d: d["port_fixes"].pop(3))
        self.fails(r"^PORT FIXES cli\.json: the port fix ids are ")
        self.fresh()
        self.contract(lambda d: d["port_fixes"][0].update(anchor="GIT_OPTIONAL_LOCKS => 0"))
        self.fails(r"^STALE SRC port_fixes PF-1: plugin/helper/lib/skills/gitfacts\.pm:27 does not hold")
        self.fresh()
        self.contract(lambda d: d["port_fixes"][1].update(scenarios=["pf-nonexistent"]))
        self.fails(r"^PORT FIX port_fixes PF-2: scenario tests/scenarios/pf-nonexistent\.json does not exist")
        self.fresh()
        self.contract(lambda d: d["port_fixes"][2].update(subcommands=["bogus"], extra=1))
        self.fails(r"^BAD port_fixes PF-3: subcommand 'bogus' is not in cli\.json", r"^BAD port_fixes PF-3: unknown keys extra")
        self.fresh()
        # a scenario whose known_red no longer names its fix (or is dropped) no longer counts
        self.edit("tests/scenarios/pf-ascii-digits.json", '"why": "port fix PF-4 (cli.json', '"why": "port fix PF-40 (cli.json')
        self.fails(r"^PORT FIX port_fixes PF-4: scenario tests/scenarios/pf-ascii-digits\.json neither marks Perl known red")
        self.fresh()
        # a fix Perl has: its scenario names it in the note
        self.edit("tests/scenarios/pf-save-copy-folder.json", "port fix PF-5 (", "port fix PF-50 (")
        self.fails(r"^PORT FIX port_fixes PF-5: scenario tests/scenarios/pf-save-copy-folder\.json does not name PF-5 in its note")
        self.fresh()
        # the native-only scenario counts through needs native and its note
        self.edit("tests/scenarios/pf-run-ms-deadline.json", '"native"', '"msys-perl"')
        self.fails(r"^PORT FIX port_fixes PF-7: scenario tests/scenarios/pf-run-ms-deadline\.json neither")
        self.fresh()
        self.edit("PORT-DEBT.md", "pending: PF-4 (", "pending: (")
        self.fails(r"^PORT FIX port_fixes PF-4: no PORT-DEBT\.md row names PF-4 in its Native twin cell")
        self.fresh()
        # PF-1 in another column, or PF-10 for PF-1, does not count
        self.edit("PORT-DEBT.md", "pending: PF-1 (fix 1)", "pending: (fix 1, PF-10x)")
        self.fails(r"^PORT FIX port_fixes PF-1: no PORT-DEBT\.md row names PF-1 ")


class ContractGaps(unittest.TestCase):
    """CG-1 (heal-check's exit-3 after-lines) and CG-2 (log --stream jobs stdin), both closed."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)
    HEAL = "plugin/helper/lib/skills/heal.pm"

    def test_refuse_after_lines_need_replies(self):
        """every quoted line of a refusal's after list matches an exit-3 reply (REFUSE AFTER)"""
        self.edit(self.HEAL, "'ask-source: recorded') }\n    elsif (defined", "'ask-source: logged') }\n    elsif (defined")
        self.fails(r"^REFUSE AFTER heal-check: plugin/helper/lib/skills/heal\.pm:151 prints 'ask-source: logged' \(holes "
                   r"filled .*\), which no pattern of the reply matches .* \(the replies that cite plugin/helper/lib/"
                   r"skills/heal\.pm:151\)$")
        self.fresh()
        self.edit(self.HEAL, 'push @after, "collect: $v->{output}"', 'push @after, "gather: $v->{output}"')
        self.fails(r"^REFUSE AFTER heal-check: plugin/helper/lib/skills/heal\.pm:164 prints 'gather: ")
        self.fresh()
        # dropping the collect reply leaves its after-line without a form
        self.contract(lambda d: d["subcommands"]["heal-check"]["replies"].remove(
            [r for r in d["subcommands"]["heal-check"]["replies"] if r.get("pattern") == "^collect: .+$"][0]))
        self.fails(r"^REFUSE AFTER SITE heal-check: plugin/helper/lib/skills/heal\.pm:164 gives a line after REFUSED")

    PRUNE = "plugin/helper/lib/skills/prune.pm"

    def drop_prune_reply(self, line):
        self.contract(lambda d: d["subcommands"]["prune"]["replies"].remove(
            [r for r in d["subcommands"]["prune"]["replies"] if r.get("src") == "{}:{}".format(self.PRUNE, line)][0]))

    def test_refuse_after_lines_have_a_reply_site(self):
        """each line that gives lines after REFUSED is an exit-3 reply's src or site (REFUSE AFTER SITE):
        a quoted refuse argument (plan-changed), the list a sub returns for `@$pr` (protected-root) and
        an array a closure passes (heal-check's handoff form)"""
        for line in (720, 554, 565, 569):
            self.drop_prune_reply(line)
            self.fails(r"^REFUSE AFTER SITE prune: plugin/helper/lib/skills/prune\.pm:{} gives a line after REFUSED, "
                       r"and it is no exit-3 reply's src or site$".format(line))
            self.fresh()
        # a new after-line pushed in _protected_refusal (on an existing line, so no line moves)
        self.edit(self.PRUNE, "    my (@lines, @res);\n", "    my (@lines, @res); push @lines, 'planted';\n")
        self.fails(r"^REFUSE AFTER SITE prune: plugin/helper/lib/skills/prune\.pm:551 gives a line after REFUSED")
        self.fresh()
        def unsite(d):
            for r in d["subcommands"]["heal-check"]["replies"]:
                if "plugin/helper/lib/skills/heal.pm:152" in r.get("sites", []):
                    r["sites"].remove("plugin/helper/lib/skills/heal.pm:152")
                    if not r["sites"]:
                        r.pop("sites")
        self.contract(unsite)
        self.fails(r"^REFUSE AFTER SITE heal-check: plugin/helper/lib/skills/heal\.pm:152 gives a line after REFUSED")
        self.fresh()
        # an after-line site is allowed on an exit-3 reply only
        def plant(d):
            r = [r for r in d["subcommands"]["prune"]["replies"] if r.get("exit") == 0][0]
            r["sites"] = ["{}:720".format(self.PRUNE)]
        self.contract(plant)
        self.fails(r"^BAD prune reply #1: sites plugin/helper/lib/skills/prune\.pm:720 is not a stdout print or, for an "
                   r"exit-3 reply, a line that gives lines after REFUSED in prune's code$")

    def test_after_gives_reads_the_returned_list(self):
        t = CC.Tree(REPO)
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            e = json.load(f)["subcommands"]["prune"]
        got = {(r, i) for r, i, _x in CC.after_gives(t, e)}
        self.assertEqual({i for r, i in got if r == self.PRUNE}, {554, 565, 569, 720})

    def test_after_texts(self):
        self.assertEqual(CC._after_texts("'ask-command: ' . ($v->{run_line} // $x), 'ask-source: recorded'"),
                         ["ask-command: x", "ask-source: recorded"])
        self.assertEqual(CC._after_texts('"collect: $v->{output}", @more'), ["collect: x", None])

    def test_jobs_stdin_vectors(self):
        """the jobs stream's vectors run with the runner standing in for Claude Code; a wrong text fails"""
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        vs = doc["subcommands"]["log"]["stdin"]["vectors"]
        jobs = [v for v in vs if "jobs" in v["argv"]]
        self.assertEqual(len(jobs), 6)
        t = CC.Tree(REPO)
        for v in jobs:
            self.assertEqual(CC._run_vector(t, v), [], v.get("note"))
        bad = dict(jobs[1], stderr="usage: kind job|stop (stdin line 9)")
        self.assertEqual(CC._run_vector(t, bad), ["stderr 'usage: kind job|stop (stdin line 1)' (want 'usage: kind job|stop (stdin line 9)')"])
        bad = dict(jobs[5], files_has={"<root>/.watch/jobs0001/jobs.jsonl": ['"command":"echo'.encode().hex()]})
        self.assertRegex(" ".join(CC._run_vector(t, bad)), r"jobs\.jsonl \(has\) lacks the bytes")
        # a line without `kind` is checked as a job (jobrec.pm:172)
        self.assertEqual(jobs[4]["stdin"], "{\"task_id\":\"b1\"}\n")
        self.assertEqual(jobs[4]["stderr"], "usage: command missing (stdin line 1)")
        # the caller check's 'parent' branch (jobrec::caller_ok): SessionStart records a stand-in
        # Claude Code process that is not the helper's parent, so even a good batch is refused and
        # the refusal row names 'parent' (jobs[0] covers 'no-record'). The stand-in pid is this
        # process's parent: never this process (the helper's parent), whatever runs the suite (pid 1
        # is this process itself in a container run without an init). Its start time is a fixed one
        # well after the epoch: at the epoch lstart_epoch gives '0 but true', the record's name does
        # not match jobrec::owner's pattern and the check refuses with 'no-record' instead. Not a
        # run with no stand-in at all: SessionStart's record then names what identity::claude_pid's
        # ancestor walk finds, which depends on what runs the suite (a flake).
        other = dict(jobs[5], env={"STORE_TEST_MODE": "1", "TZ": "UTC",
                                   "STORE_TEST_CLAUDE_PID": "{}:Fri Jan  2 00:00:00 2026".format(os.getppid())},
                     files_has={"<root>/.watch/jobs0001.classic.jsonl": ['"reason":"parent"'.encode().hex()]})
        got = CC._run_vector(t, other)
        self.assertIn("exit 3 (want 0)", got)
        self.assertIn("stdout b'REFUSED: jobs-caller\\n' (want '')", got)
        self.assertFalse([p for p in got if "classic.jsonl" in p], got)
        # without SessionStart's record the check refuses with 'no-record': the row check tells the
        # two branches apart
        unrecorded = dict(other, before=[])
        self.assertRegex(" ".join(CC._run_vector(t, unrecorded)), r"jobs0001\.classic\.jsonl \(has\) lacks the bytes")


class ExactPatterns(unittest.TestCase):
    """ROOT 42, first step: the single-print fixed lines lost `loose`, so a change to their fixed text,
    in Perl or in the pattern, fails (plants L01-L03, R40, R41 of tests/contract/README.md)."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)
    EXPORT = "plugin/helper/lib/watch/export.pm"

    def test_fixed_text_changes_fail(self):
        self.edit(self.EXPORT, "the newest rows are kept", "the oldest rows are kept")
        self.fails(r"^REPLY report reply #3: ")
        self.fresh()
        self.edit(self.EXPORT, "Nothing was uploaded.", "Nothing was sent.")
        self.fails(r"^REPLY report reply #9: ")
        self.fresh()
        self.edit(self.EXPORT, "repo and branch names, settings paths", "repo and branch names")
        self.fails(r"^REPLY report reply #8: ")
        self.fresh()
        self.contract(lambda d: [r for r in d["subcommands"]["report"]["replies"] if str(r.get("pattern", "")).startswith("^SEND:")][0]
                      .update(pattern="^SEND.*$"))
        self.fails(r"^REPLY report reply #9: ")
        self.fresh()
        self.contract(lambda d: [r for r in d["subcommands"]["evidence"]["replies"] if str(r.get("pattern", "")).startswith("^Evidence:")][0]
                      .update(pattern="^Evidence.*$"))
        self.fails(r"^REPLY evidence reply #2: ")


class NestedKeysAndDialect(unittest.TestCase):
    """Planted forms: nested JSON keys both ways, the unset-values rule, the synopsis
    test, exits after an if/elsif chain and in result hashes, reply and exit verbs, more print
    spellings, wider patterns, the regex dialect, the mod's argv, positionals and holes."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)
    flag = staticmethod(Planted.flag)

    @staticmethod
    def rep(doc, sub, i):
        return doc["subcommands"][sub]["replies"][i - 1]

    def vectors_fail(self, *want):
        code, out = run(["--check", "--vectors"], self.root)
        self.assertEqual(code, 1, out)
        for w in want:
            self.assertRegex(out, "(?m)" + w)
        return out

    def test_nested_json_keys_are_listed(self):
        self.contract(lambda d: self.rep(d, "checkpoint", 1)["json"].pop("consent.unattended_prod_reads"))
        self.fails(r"^REPLY CASE checkpoint: \S+ checkpoint --sid \(exit 0\) prints key consent\.unattended_prod_reads, "
                   r"which no json reply lists")
        self.vectors_fail(r"^VECTOR checkpoint reply #1 vector 1: prints key consent\.unattended_prod_reads, which the "
                          r"reply does not list")

    def test_listed_json_key_is_printed(self):
        self.contract(lambda d: self.rep(d, "ident", 1)["json"].update(bogus="string"))
        self.vectors_fail(r"^JSON KEY UNPRINTED ident reply #1: lists bogus, which no vector")

    def test_json_enum_and_literal(self):
        self.contract(lambda d: self.rep(d, "begin", 1)["enums"]["ownership.repin.result"]["values"].append("maybe"))
        self.fails(r"^BAD begin reply #1: enums ownership\.repin\.result value 'maybe' is on none of its values_src lines")
        self.fresh()
        self.edit("plugin/helper/cmd/hook.pl", "additionalContext => $_[0])", "additional_context => $_[0])")
        self.fails(r"^JSON KEY MISSING hook reply #2: the jsonc::obj literal at plugin/helper/cmd/hook\.pl:\d+ prints "
                   r"hookSpecificOutput\.additional_context")

    def test_args_and_die_names_a_flag(self):
        self.edit("plugin/helper/cmd/dispatch.pl", "    my $trigger = $opt->{trigger};",
                  "    my $trigger = $opt->{trigger}; !defined $opt->{'load-id'} and die \"usage: --load-id is required\\n\";")
        self.fails(r"^REQUIRED dispatch --load-id: the source requires it \(plugin/helper/cmd/dispatch\.pl:\d+\)")

    def test_reply_exit_after_a_chain_and_verbs(self):
        self.contract(lambda d: self.rep(d, "handoff-state", 2).update(exit=3))
        self.fails(r"^REPLY handoff-state reply #2: plugin/helper/cmd/handoff-state\.pl:\d+ prints it and then gives exit 0")
        self.fresh()
        self.contract(lambda d: self.rep(d, "watch", 2).update(verbs=["prune"]))
        self.fails(r"^REPLY VERBS watch reply #2: \S+ is in the code of verb report; the reply says \['prune'\]")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["report"]["exits"]["1"].pop("verbs"))
        self.fails(r"^EXIT VERBS report 1: only verb verify's code gives it")

    def test_exit_in_a_result_hash(self):
        self.edit("plugin/helper/lib/sweep.pm", "return { exit => 3, lines => ['REFUSED: no-watch']",
                  "return { exit => 5, lines => ['REFUSED: no-watch']")
        self.fails(r"^EXIT MISSING sweep 5: the source can exit with it \(plugin/helper/lib/sweep\.pm:\d+\)")

    def test_print_spellings(self):
        for i, extra in enumerate(("CORE::print \"EXTRA\\n\";", "my $so = \\*STDOUT; print $so \"EXTRA\\n\";",
                                   "STDOUT->printflush(\"EXTRA\\n\");", "POSIX::write(1, \"EXTRA\\n\", 6);")):
            if i:
                self.fresh()
            self.edit("plugin/helper/cmd/ident.pl", "    my $c = rc::claude();", "    my $c = rc::claude(); " + extra)
            self.fails(r"^REPLY MISSING ident: plugin/helper/cmd/ident\.pl:\d+ prints to stdout")

    def test_pattern_wider_dialect_and_lines(self):
        self.contract(lambda d: self.rep(d, "queue-add", 1).update(pattern="^(QUEUED|DEFERRED) \\S+$"))
        self.fails(r"^REPLY queue-add reply #1: PATTERN WIDER: 'DEFERRED' of the pattern")
        self.fresh()
        self.contract(lambda d: self.rep(d, "inventory", 2).update(pattern="^REFUSED: (not-found|gone)$"))
        self.fails(r"^REPLY inventory exit 3: PATTERN WIDER: 'gone'")
        self.fresh()
        self.contract(lambda d: self.rep(d, "hook", 1).update(pattern="(?s)\\A.+\\Z"))
        self.fails(r"^BAD hook reply #1: pattern .* uses \\A, \\Z")
        self.fresh()
        self.contract(lambda d: self.rep(d, "queue-add", 1).update(form="lines"))
        self.fails(r"^REPLY queue-add reply #1: form lines, but its one print \(\S+\) writes one line")
        self.fresh()
        self.contract(lambda d: self.rep(d, "status", 1).pop("loose"))
        self.fails(r"^REPLY status reply #1: plugin/helper/cmd/status\.pl:\d+ prints the array @out")

    def test_mod_argv_concat_and_escapes(self):
        self.edit("plugin/hooks/lib/log.ts", "['log', '--sid', sid, '--json', line])",
                  "['log', '--sid', sid, '--json', line].concat(['--bogus']))")
        self.fails(r"^MOD UNREADABLE plugin/hooks/lib/log\.ts:\d+: argv is an array literal followed by more")
        self.fresh()
        self.edit("plugin/hooks/lib/log.ts", "['log', '--sid', sid, '--json', line])",
                  "['log', '--sid', sid, '--json', line, '\\x2d-bogus'])")
        self.fails(r"^MOD UNKNOWN plugin/hooks/lib/log\.ts:\d+: `log` flag --bogus")

    def test_unset_positional_holes_and_reach(self):
        self.contract(lambda d: self.flag(d, "begin", "root").pop("unset"))
        self.fails(r"^UNSET begin --root: plugin/helper/lib/skills/begin\.pm:\d+ counts '' or")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["inventory"]["positionals"][0].update(required=False))
        self.fails(r"^POSITIONAL REQUIRED inventory <handoff>: cli\.json says required false")
        self.fresh()
        self.contract(lambda d: self.rep(d, "stash", 1)["holes"][0]["values"].remove("warn"))
        self.fails(r"^REPLY stash reply #1: holes: \S+ also gives 'warn'")
        self.fresh()
        self.contract(lambda d: self.rep(d, "stash", 3).update(src="plugin/helper/lib/skills/restore.pm:19",
                                                              anchor="die skills::cli::refuse('not-found')"))
        self.fails(r"^REPLY stash reply #3: plugin/helper/lib/skills/restore\.pm:19 is outside the code stash reaches")

    def test_rule_vectors_with_setup(self):
        def change(d):
            r = [x for x in d["rules"] if x["id"] == "unset-values"][0]
            r["vectors"][0]["json_has"]["watch"] = "<cwd>/x"
        self.contract(change)
        self.vectors_fail(r"^VECTOR rule unset-values vector 1: json watch is ")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["log"]["stdin"]["vectors"][0].update(
            files_after={"<root>/.watch/crlf0001.jsonl": "{\"a\":1}\n{\"b\":2}\n".encode().hex()}))
        self.vectors_fail(r"^VECTOR log stdin vector 1: file <root>/\.watch/crlf0001\.jsonl holds ")


class PortFixTags(unittest.TestCase):
    """The `port_fix` tags: an entry a fix overrides names it, a tag names a fix that covers its
    subcommand, a fix gives scenarios or vectors, and `perl_has` retires a fix Perl gained."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)
    flag = staticmethod(Planted.flag)

    def forms(self, doc, sub, name, verbs=None):
        f = [x for x in doc["subcommands"][sub]["flags"] if x["name"] == name and (verbs is None or x.get("verbs") == verbs)][0]
        return f["form"] if isinstance(f["form"], list) else [f["form"]]

    def rule(self, doc, rid):
        return [r for r in doc["rules"] if r["id"] == rid][0]

    def test_branch_tags(self):
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        # Perl has PF-5, PF-6 and PF-11 since the 0.1.11 merge (perl_has): no entry names them any more
        self.assertNotIn("port_fix", self.flag(doc, "status", "sid"))
        self.assertEqual(self.forms(doc, "ident", "sid")[0]["port_fix"], "PF-2")
        self.assertEqual([v.get("port_fix") for v in self.forms(doc, "save-copy", "from")[0]["vectors"]], [None, None])
        self.assertEqual(doc["subcommands"]["handoff-turn"]["verbs_vectors"][0]["port_fix"], "PF-2")
        self.assertEqual([v.get("port_fix") for v in self.forms(doc, "report", "since")[0]["vectors"]], [None] * 6)
        self.assertEqual([v.get("port_fix") for v in self.rule(doc, "digit-classes")["vectors"][:2]], ["PF-4", "PF-4"])
        self.assertEqual(CC.port_fix_tag_problems(doc), [])

    def test_missing_tags_fail(self):
        self.contract(lambda d: self.forms(d, "ident", "sid")[0].pop("port_fix"))
        self.fails(r"^PORT FIX TAG ident --sid form 1: PF-2 overrides this \(it pins Perl's answer\), but it does not "
                   r"name the fix")
        self.fresh()
        self.contract(lambda d: self.rule(d, "digit-classes")["vectors"][0].pop("port_fix"))
        self.fails(r"^PORT FIX TAG rule digit-classes vector 1: PF-4 overrides")
        self.fresh()
        self.contract(lambda d: self.rule(d, "unset-values")["vectors"][1].pop("port_fix"))
        self.fails(r"^PORT FIX TAG rule unset-values vector 2: PF-8 overrides")
        self.fresh()
        self.contract(lambda d: self.rule(d, "args-forms")["vectors"][1].pop("port_fix"))
        self.fails(r"^PORT FIX TAG rule args-forms vector 2: PF-3 overrides")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["handoff-turn"]["verbs_vectors"][0].pop("port_fix"))
        self.fails(r"^PORT FIX TAG handoff-turn verbs vector 1: PF-2 overrides")
        self.fresh()
        # a new vector a fix contradicts needs the tag too (a non-ASCII digit taken: PF-4)
        self.contract(lambda d: self.rule(d, "digit-classes")["vectors"].append(
            {"argv": ["receipt", "--relation", "other", "--tier", "T1", "--calls", "\\xef\\xbc\\x91", "--questions", "1"],
             "exit": 0}))
        self.fails(r"^PORT FIX TAG rule digit-classes vector \d+: PF-4 overrides")
        self.fresh()
        # handoff-turn's verbs end with `$`: PF-2 names each
        self.contract(lambda d: d["subcommands"]["handoff-turn"]["verbs"]["supersede"].pop("port_fix"))
        self.fails(r"^PORT FIX TAG handoff-turn verb supersede: PF-2 overrides")
        self.fresh()
        # a rule at a fix's src names the fix in its fact
        self.contract(lambda d: self.rule(d, "unset-values").update(
            fact=self.rule(d, "unset-values")["fact"].replace("PF-8", "PF-x")))
        self.fails(r"^PORT FIX TAG rule unset-values: PF-8 overrides")

    def test_wrong_tags_fail(self):
        self.contract(lambda d: self.rule(d, "digit-classes")["vectors"][0].update(port_fix=["PF-4", "PF-99"]))
        self.fails(r"^PORT FIX TAG rule digit-classes vector 1: PF-99 is not a port fix of cli\.json")
        self.fresh()
        self.contract(lambda d: self.forms(d, "receipt", "calls")[0].update(port_fix=["PF-4", "PF-1"]))
        self.fails(r"^PORT FIX TAG receipt --calls form 1: PF-1 does not list the subcommand receipt")
        self.fresh()
        self.contract(lambda d: self.forms(d, "receipt", "calls")[0].update(port_fix=4))
        self.fails(r"^PORT FIX TAG receipt --calls form 1: port_fix is \"PF-n\" or a list of them")

    def test_spurious_tags_and_native_answers(self):
        """A tag is a waiver of the vector's own answer, so it works both ways: a detectable fix's tag on a
        vector the fix does not change fails, PF-12 and PF-13 tag no cli.json entry, and every tagged
        vector gives a `native` answer (keys of its kind, not Perl's answer again) while an untagged one
        gives none."""
        self.contract(lambda d: self.rule(d, "args-forms")["vectors"][0].update(
            port_fix="PF-3", native={"error": "usage: --sid needs a value", "exit": 64}))
        self.fails(r"^PORT FIX TAG rule args-forms vector 1: PF-3 is named, but this vector's input is not one "
                   r"PF-3 changes")
        self.fresh()
        self.contract(lambda d: self.rule(d, "check-order")["vectors"][0].update(
            port_fix="PF-12", native={"exit": 64}))
        self.fails(r"^PORT FIX TAG rule check-order vector 1: PF-12 is tested by its tests/vectors lines")
        self.fresh()
        self.contract(lambda d: self.forms(d, "receipt", "calls")[0].update(port_fix=["PF-4", "PF-13"]))
        self.fails(r"^PORT FIX TAG receipt --calls form 1: PF-13 is tested by its tests/vectors lines")
        self.fresh()
        self.contract(lambda d: self.rule(d, "digit-classes")["vectors"][1].pop("native"))
        self.fails(r"^PORT FIX NATIVE rule digit-classes vector 2: a tagged vector gives `native`")
        self.fresh()
        self.contract(lambda d: self.forms(d, "save-copy", "from")[0]["vectors"][0].update(native={"exit": 0}))
        self.fails(r"^PORT FIX NATIVE save-copy --from form 1 vector 1: `native` without a port_fix tag")
        self.fresh()
        self.contract(lambda d: self.rule(d, "args-forms")["vectors"][1].update(native={"exit": 64, "stderr": "x"}))
        self.fails(r"^PORT FIX NATIVE rule args-forms vector 2: `native` is an object with keys from "
                   r"\['error', 'exit', 'keep', 'opt', 'rest'\]")
        self.fresh()
        self.contract(lambda d: self.rule(d, "args-forms")["vectors"][1].update(native={"opt": {"k": ""}}))
        self.fails(r"^PORT FIX NATIVE rule args-forms vector 2: `native` gives the same answer as the vector's own")

    def test_tags_of_a_fix_perl_has(self):
        """perl_has: Perl answers as the native helper does, so a tag of that fix is stale (and its
        `native` too), and an entry that fix would change needs no tag (since 0.1.11: PF-5, PF-6, PF-11)."""
        self.contract(lambda d: self.forms(d, "save-copy", "from")[0]["vectors"][1].update(
            port_fix="PF-5", native={"exit": 0, "stdout": ""}))
        self.fails(r"^PORT FIX TAG save-copy --from form 1 vector 2: Perl has PF-5 since 640644a4, so this entry's "
                   r"answer is the native one: drop the tag and `native`")
        self.fresh()
        self.contract(lambda d: self.flag(d, "status", "sid").update(port_fix="PF-11"))
        self.fails(r"^PORT FIX TAG status --sid: Perl has PF-11 since 2150935b, so this entry's answer is the native "
                   r"one: drop the tag$")
        self.fresh()
        # PF-6's own input (an impossible date) and PF-11's (a placeholder id) with no tag: nothing to say
        self.contract(lambda d: self.forms(d, "report", "since")[0]["vectors"].append({"since": "2026-02-31", "taken": False}))
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_native_view(self):
        v = {"argv": ["a"], "files": {"<root>/x": "y"}, "exit": 0, "stdout_first": "ok", "port_fix": "PF-2",
             "native": {"exit": 64, "stderr": "usage: an argument ends with a newline"}}
        self.assertEqual(CC._native_view(v), {"argv": ["a"], "files": {"<root>/x": "y"}, "port_fix": "PF-2",
                                              "exit": 64, "stderr": "usage: an argument ends with a newline"})
        plain = {"argv": ["a"], "exit": 0}
        self.assertIs(CC._native_view(plain), plain)
        code, out = run(["--check", "--vectors", "--helper", "store"], self.root)
        self.assertEqual(code, 2, out)

    def test_vectors_and_perl_has(self):
        self.edit("tests/vectors/json_roundtrip.jsonl", '"port_fix":"PF-13","in":{"input":{"$b64":"WyLpIiwiw6lcdWRjZmYiXQ=="}}',
                  '"in":{"input":{"$b64":"WyLpIiwiw6lcdWRjZmYiXQ=="}}')
        self.fails(r"^PORT FIX port_fixes PF-13: vector json_roundtrip:edge:escape_keeps_utf8 is not tagged port_fix PF-13")
        self.fresh()
        self.contract(lambda d: [e for e in d["port_fixes"] if e["id"] == "PF-13"][0].pop("vectors"))
        self.fails(r"^BAD port_fixes PF-13: gives neither scenarios nor vectors")
        self.fresh()
        # Perl gains PF-4: perl_has, and the known_red mark must go (a mark left for Windows' MSYS
        # Perl alone still fails)
        def gain(d):
            [e for e in d["port_fixes"] if e["id"] == "PF-4"][0]["perl_has"] = "8b32ef2"
        self.contract(gain)
        self.fails(r"^PORT FIX port_fixes PF-4: Perl has the fix \(perl_has 8b32ef2\), but scenario "
                   r"tests/scenarios/pf-ascii-digits\.json still marks Perl known red")
        p = os.path.join(self.root, "tests/scenarios/pf-ascii-digits.json")
        with open(p, encoding="utf-8") as f:
            sc = json.load(f)
        sc["known_red"] = {k: v for k, v in sc["known_red"].items() if k == "windows"}
        with open(p, "w", encoding="utf-8") as f:
            json.dump(sc, f, indent=1)
        self.fails(r"^PORT FIX port_fixes PF-4: Perl has the fix \(perl_has 8b32ef2\), but scenario "
                   r"tests/scenarios/pf-ascii-digits\.json still marks Perl known red")
        self.fresh()
        self.contract(lambda d: [e for e in d["port_fixes"] if e["id"] == "PF-11"][0].update(perl_has="main"))
        self.fails(r"^BAD port_fixes PF-11: perl_has is the commit")


class OrderFromCaseRegexes(unittest.TestCase):
    """ROOT 43: a subcommand's `order` is checked against the case steps' multi-line stdout_re and
    stdout_has, which is how the cases assert their lines (save-copy, heal-check, publish)."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)

    def test_regex_lines(self):
        self.assertEqual(CC._regex_lines("^A \\d\\nB: .*\\n$"), ["^A \\d", "B: .*", "$"])
        self.assertEqual(CC._regex_lines("a\\\\nb"), ["a\\\\nb"])
        self.assertEqual(CC._regex_lines("x[^\\n]*\\ny"), ["x[^\\n]*", "y"])
        self.assertFalse(CC._balanced_piece("(a"))
        self.assertTrue(CC._balanced_piece("ok (\\S+)"))

    def test_reversed_contract_order_fails(self):
        def swap(d):
            o = d["subcommands"]["save-copy"]["order"]["0"]
            o.reverse()
        self.contract(swap)
        self.fails(r"^ORDER CASE save-copy: tests/helper/cases/core/AT-M3-15/case\.json \(exit 0\) asserts \(stdout_re\) "
                   r"'Saved copy: \.\*/compact/\S+' after '\^VERDICT unshaped")

    def test_reversed_case_regex_fails(self):
        self.edit("tests/helper/cases/core/AT-M3-15/case.json",
                  '"^VERDICT unshaped marker_line=- sentinel_from_end=-\\\\nSaved copy: .*/compact/2026-10-21_14-05-12_${SID8}_c1-1a2b3c\\\\.md\\\\nSummary text: not saved; transcript .+\\\\n$"',
                  '"^Saved copy: .*/compact/2026-10-21_14-05-12_${SID8}_c1-1a2b3c\\\\.md\\\\nVERDICT unshaped marker_line=- sentinel_from_end=-\\\\nSummary text: not saved; transcript .+\\\\n$"')
        self.fails(r"^ORDER CASE save-copy: tests/helper/cases/core/AT-M3-15/case\.json \(exit 0\) asserts \(stdout_re\) "
                   r"'VERDICT unshaped marker_line=- sentinel_from_end=-' after '\^Saved copy: ")
        self.fresh()
        self.edit("tests/helper/cases/skills/AT-PR-01-04-prod-effects/case.json",
                  '"\\\\nok job:p2\\\\nrun: ls -la product-build; echo \\"__exit \\\\$\\\\?\\"\\\\n\\\\z"',
                  '"\\\\nrun: ls -la product-build; echo \\"__exit \\\\$\\\\?\\"\\\\nok job:p2\\\\n\\\\z"')
        self.fails(r"^ORDER CASE heal-check: tests/helper/cases/skills/AT-PR-01-04-prod-effects/case\.json \(exit 0\) "
                   r"asserts \(stdout_has\) 'ok job:p2' after 'run: ")


class DigitLint(unittest.TestCase):
    """ROOT 44 (b), first lint: a reply pattern writes [0-9], not the digit escape, which Python and
    Rust read as any Unicode digit and JavaScript as 0-9."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)

    def test_digit_class_refused(self):
        def change(d):
            rp = [r for r in d["subcommands"]["watch"]["replies"] if r.get("pattern") == "^pruned files=[0-9]+ bytes=[0-9]+$"][0]
            rp["pattern"] = "^pruned files=\\d+ bytes=[\\d]+$"
        self.contract(change)
        self.fails(r"^BAD watch reply #\d+: pattern .* uses \\d \(Python and Rust read it as any Unicode decimal digit")


class Merge0111Rules(unittest.TestCase):
    """The scan rules the 0.1.11 merge added, each with a planted drift: mod_by_hand, a by_hand
    session-id form with `via`, `k.*` map values, an eval-wrapped args::parse, args::main's codes
    only where the cmd file calls it, a constraint after a returning block, a refusal cited by a
    constraint, `---` fences, and print lines that go on over the next lines."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit,
                                                     Planted.contract, Planted.fails, Planted.fresh)
    flag = staticmethod(Planted.flag)

    RESTART_GATE = "plugin/hooks/lib/restart.ts:357"

    def test_mod_by_hand_covers_the_spread(self):
        def drop(d):
            d["subcommands"]["restart"]["mod_by_hand"] = [h for h in d["subcommands"]["restart"]["mod_by_hand"]
                                                          if h["src"] != self.RESTART_GATE]
        self.contract(drop)
        self.fails(r"^MOD UNREADABLE plugin/hooks/lib/restart\.ts:357: a spread of `rt\.flags`$")

    def test_mod_by_hand_flags_and_reasons_are_checked(self):
        def plant(d):
            h = [h for h in d["subcommands"]["restart"]["mod_by_hand"] if h["src"] == self.RESTART_GATE][0]
            h["flags"].append("planted")
            h["unread"] = ["a spread of `planted`"]
        self.contract(plant)
        self.fails(r"^MOD BY HAND restart mod_by_hand #1: --planted is not a flag of restart$",
                   r"^MOD BY HAND restart mod_by_hand #1: no mod call at plugin/hooks/lib/restart\.ts:357 is unreadable "
                   r"for 'a spread of `planted`': drop it$",
                   r"^MOD UNREADABLE plugin/hooks/lib/restart\.ts:357: a spread of `rt\.flags`$")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["restart"]["mod_by_hand"][0].pop("note"))
        self.fails(r"^MOD BY HAND restart mod_by_hand #1: wants src, anchor, unread \(the scan's reasons\), flags and note$")

    def test_by_hand_sid_form_names_its_hand_over(self):
        def move(d):
            self.flag(d, "cache", "sid")["form"]["via"] = {"src": "plugin/helper/cmd/cache.pl:40",
                                                           "anchor": "my $l = eval { cachestate::bar($r, $opt->{bar} ? bar_opts($opt) : (plain => 1)) } // '';"}
        self.contract(move)
        self.fails(r"^FORM .*: via plugin/helper/cmd/cache\.pl:40 hands no --sid to plugin/helper/lib/cachestate\.pm's subs$")
        self.fresh()
        self.contract(lambda d: self.flag(d, "cache", "sid")["form"].pop("via"))
        self.fails(r"^FORM .*: by_hand \(the reason\) goes with via \{src, anchor\} \(or a list of them, one per hand-over\), on a session-id flag only$")
        self.fresh()
        self.contract(lambda d: self.flag(d, "cache", "sid")["form"].update(pattern="^[A-Za-z0-9._-]{1,128}$"))
        self.fails(r"^FORM .*: a by_hand session-id form gives args\.pm's valid_sid pattern$")

    def test_map_values_by_star(self):
        want = {"settings": "object", "settings.*": "object", "settings.*.key": "string"}
        maps = {"settings": "object"}
        self.assertEqual(CC.json_shape_problems({"settings": {"a": {"key": "a"}}}, want, maps=maps), [])
        # a listed `k.*` reads every value of the map as one: a wrong type or an unlisted key shows
        self.assertNotEqual(CC.json_shape_problems({"settings": {"a": {"key": 1}}}, want, maps=maps), [])
        self.assertTrue(any("zz" in p for p in CC.json_shape_problems({"settings": {"a": {"key": "a", "zz": 1}}},
                                                                       want, maps=maps)))
        # without `k.*` the values are free-form
        self.assertEqual(CC.json_shape_problems({"settings": {"a": {"key": 1}}}, {"settings": "object"}, maps=maps), [])

        # a free-form map still lists no key under it but `k.*`
        def plant(d):
            rp = [r for r in d["subcommands"]["settings"]["replies"] if r.get("maps")][0]
            rp["json"]["settings.planted"] = "string"
        self.contract(plant)
        self.fails(r"maps settings: a free-form map lists no keys under it \(but `settings\.\*`, its values\)")

    def test_eval_wrapped_parse_reads_its_rest(self):
        t = CC.Tree(REPO)
        st = CC.extract(t)
        for name, line in (("cache", 23), ("usage", 18)):
            rel = st["subcommands"][name]["file"]
            self.assertRegex(t.text(rel), r"my \(\$opt, \$rest\) = eval \{ args::parse\(")
            self.assertEqual(CC.derived_positionals(t, name, st["subcommands"][name]),
                             ("reads", ["{}:{}".format(rel, line)]))

    def test_args_main_codes_only_where_the_file_calls_it(self):
        t = CC.Tree(REPO)
        st = CC.extract(t)
        self.assertEqual(sorted(CC.derived_exits(t, "cache", st["subcommands"]["cache"])), ["0"])
        self.assertEqual(sorted(CC.derived_exits(t, "queue-add", st["subcommands"]["queue-add"])), ["0", "64", "70"])
        self.edit("plugin/helper/cmd/cache.pl", "eval { run(@ARGV) };\nexit 0;", "exit(args::main(\\&run, @ARGV));")
        pt = CC.Tree(self.root)
        self.assertEqual(sorted(CC.derived_exits(pt, "cache", CC.extract(pt)["subcommands"]["cache"])), ["0", "64", "70"])
        self.fails(r"^EXIT[^\n]*cache[^\n]*64")

    def test_constraint_after_a_returning_block(self):
        # measure's `die "usage: --copy, --brief, --facts and --all need --compact"` follows `if ($opt->{compact}) { ...
        # return 0; }`: it runs only without --compact, so the needs rules hold; without the return
        # the die would refuse --compact --copy too (`0;` keeps the line numbers)
        self.edit("plugin/helper/cmd/measure.pl",
                  "        return 0;\n    }\n    die \"usage: --copy, --brief, --facts and --all need --compact\\n\"",
                  "        0;\n    }\n    die \"usage: --copy, --brief, --facts and --all need --compact\\n\"")
        self.fails(r"^CONSTRAINT measure constraint #3: with --compact, --copy given the source refuses argv, the rule "
                   r"needs says it takes")

    def test_refusal_cited_by_a_constraint(self):
        # `--brief takes no --copy` inside `if ($opt->{brief}) {` names --brief but reads only --copy:
        # the not_together constraint at that line cites it
        self.contract(lambda d: d["subcommands"]["measure"].update(
            constraints=[k for k in d["subcommands"]["measure"]["constraints"] if k["rule"] != "not_together"]))
        self.fails(r"^REQUIRED UNREADABLE measure --brief: plugin/helper/cmd/measure\.pl:35 names the flag in its message")

    def test_frontmatter_fence_names_no_flag(self):
        fence = "/\\A---\\r?\\n(.*?)\\r?\\n---\\r?\\n/s"
        with open(os.path.join(REPO, "plugin/helper/lib/watch/export.pm"), encoding="utf-8") as f:
            self.assertIn(fence, f.read())
        self.edit("plugin/helper/lib/watch/export.pm", fence, "/\\A--\\r?\\n(.*?)\\r?\\n---\\r?\\n/s")
        # `--` (not a `---` fence) reads as a flag in a form the scan does not read: report's flags go
        self.fails(r"^UNREADABLE plugin/helper/cmd/report\.pl: plugin/helper/lib/watch/export\.pm:\d+: the regex "
                   r"/\\A--\\r\?\\n.*/ names a flag in a form the scan does not read",
                   r"^FLAG GONE report --since: in cli\.json")

    def test_continued_print_is_read_whole(self):
        at = "plugin/helper/lib/watch/export.pm:1321"
        fm = CC._print_formats(CC.Tree(REPO), at)
        self.assertEqual(fm[0][-1], ("lit", " also conversation text, commands, file paths, repo and branch names\n"))
        self.edit("plugin/helper/lib/watch/export.pm", "            . \" also conversation text, commands",
                  "            . \" plus conversation text, commands")
        self.fails(r"export\.pm:1321")


class AfterLinesOwnReply(unittest.TestCase):
    """Review: an exit-3 after-line's text is held by the reply that cites its line, not by any
    exit-3 pattern of the subcommand (prune's `^.+$` catch-all held :569's and :720's); sites are
    per line; `return [ @lines, '...' ]` and `die refuse(..., "...")` are read as print formats; a
    list another sub hands back (smoke's c8 info lines) is followed into its push lines."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)
    PRUNE = "plugin/helper/lib/skills/prune.pm"
    SMOKE = "plugin/helper/cmd/smoke.pl"

    def prune_pattern(self, line, pattern):
        def plant(d):
            r = [r for r in d["subcommands"]["prune"]["replies"] if r.get("src") == "{}:{}".format(self.PRUNE, line)][0]
            r["pattern"] = pattern
        self.contract(plant)

    def test_prune_after_line_patterns_are_held(self):
        held = r"^REFUSE AFTER prune: plugin/helper/lib/skills/prune\.pm:{} prints .* \(the replies that cite " \
               r"plugin/helper/lib/skills/prune\.pm:{}\)$"
        for line, pattern in (
                (720, "^the dry run's plan was .*, now [0-9a-f]{12}: run the dry run once more$"),
                (720, "^the last plan was .*, now [0-9a-f]{12}: run the dry run again$"),
                (720, "^.+$"),
                (569, "^nothing listed, nothing deleted$"),
                (569, "^nothing kept, nothing deleted: change the root or the protected list$"),
                (569, "^.+$")):
            with self.subTest(line=line, pattern=pattern):
                self.prune_pattern(line, pattern)
                self.fails(held.format(line, line))
                self.fresh()

    def test_a_dropped_site_of_a_two_reply_line_fails(self):
        """heal.pm:152 gives two after-lines, each held by its own reply: dropping one reply's site
        leaves that line's text with the other reply's pattern only"""
        def plant(d):
            r = [r for r in d["subcommands"]["heal-check"]["replies"] if r.get("pattern", "").startswith("^ask-source")][0]
            r["sites"].remove("plugin/helper/lib/skills/heal.pm:152")
        self.contract(plant)
        self.fails(r"^REFUSE AFTER heal-check: plugin/helper/lib/skills/heal\.pm:152 prints 'ask-source: handoff \(written")

    def test_smoke_c8_info_lines_are_held(self):
        def drop_alt(d):
            r = d["subcommands"]["smoke"]["replies"][0]
            r["pattern"] = "^(?:(ok|FAIL|skip) \\S+( \\(.*\\))?)$"
        self.contract(drop_alt)
        self.fails(r"^REPLY smoke reply #1: plugin/helper/cmd/smoke\.pl:183 prints 'info c8 ")
        self.fresh()
        self.contract(lambda d: d["subcommands"]["smoke"]["replies"][0].update(
            pattern=d["subcommands"]["smoke"]["replies"][0]["pattern"].replace("a common word", "a rare word")))
        self.fails(r"^REPLY smoke reply #1: plugin/helper/cmd/smoke\.pl:183 prints ")
        self.fresh()
        # the info line's push site is required: a reply that does not cite it is told to
        self.contract(lambda d: d["subcommands"]["smoke"]["replies"][0]["sites"].remove(self.SMOKE + ":183"))
        self.fails(r"^REPLY smoke reply #1: plugin/helper/cmd/smoke\.pl:292 prints the array @lines \(pushed at "
                   r"plugin/helper/cmd/smoke\.pl:183, not cited\)")

    def test_empty_values_are_taken(self):
        """prune shows an empty --protect entry and an empty --plan as they are: the patterns take
        them (`.*`), and the vectors that print them hold the patterns to Perl's output"""
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            reps = json.load(f)["subcommands"]["prune"]["replies"]
        by = {r["src"].rsplit(":", 1)[1]: r for r in reps if r.get("src", "").startswith(self.PRUNE + ":")}
        self.assertTrue(re.search(by["554"]["pattern"], "--protect entry : not an absolute path (nothing deleted; fix the entry)"))
        self.assertTrue(re.search(by["720"]["pattern"], "the dry run's plan was , now e3b0c44298fc: run the dry run again"))
        self.assertTrue(any(v.get("argv") == ["prune", "--protect", ""] for v in by["554"].get("vectors") or []))
        self.assertTrue(any(v.get("argv") == ["prune", "--apply", "--plan", ""] for v in by["720"].get("vectors") or []))

    def test_a_vector_holds_its_reply_pattern(self):
        """Review: a run vector's stdout was compared with Perl's output, never with the pattern
        of the reply it sits under, so `.*` put back to `.+` (or :720's hex narrowed) passed
        --vectors. Each planted pattern now fails at the reply's own vector; the real ones pass."""
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        reps = doc["subcommands"]["prune"]["replies"]
        by = {r["src"].rsplit(":", 1)[1]: r for r in reps if r.get("src", "").startswith(self.PRUNE + ":")}
        t = CC.Tree(REPO)

        def runs(line):
            reqs = [v for w, k, v in CC._vector_requests(doc) if k == "run" and w.startswith("prune reply #{} ".format(
                reps.index(by[line]) + 1))]
            self.assertTrue(reqs, line)
            return [why for v in reqs for why in CC._run_vector(t, v)]

        for line in ("554", "720"):
            self.assertEqual(runs(line), [], line)
        for line, old, new in (("554", " entry .*: ", " entry .+: "), ("720", "was .*, now", "was .+, now"),
                               ("720", "[0-9a-f]{12}", "[0-9a-f]{8}")):
            with self.subTest(line=line, new=new):
                keep = by[line]["pattern"]
                self.assertIn(old, keep)
                by[line]["pattern"] = keep.replace(old, new)
                try:
                    self.assertRegex("\n".join(runs(line)), r"stdout prints no line its reply's pattern ")
                finally:
                    by[line]["pattern"] = keep

    def test_format_reading_helpers(self):
        lines = ['sub f {', '    my $d = "\\"$k\\" $v";', '    push @info, "info $d (x)";', '}']
        self.assertEqual(CC._inline_dq_vars(lines, 3, '"info $d (x)"'), '"info \\"$k\\" $v (x)"')
        self.assertEqual(CC._inline_dq_vars(lines, 3, '"info $dd (x)"'), '"info $dd (x)"')
        views = CC._pattern_views(r"^ask-source: (recorded|handoff \(written\))$")
        self.assertIn("ask-source: recorded", views)
        self.assertIn("ask-source: handoff (written)", views)


class ProseCitations(unittest.TestCase):
    """CITE over cli.json's prose (tools/lib/contract_cite.py): a citation is held by the object
    whose text it is in (the nearest one that pins lines itself or is a list element: a flag's
    form, a reply, a rule), by its own pins or its own `cites`, never by a neighbour's; every
    `cites` entry pins both ends of its ranges and is needed."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)

    def rule(self, d, rid):
        return [r for r in d["rules"] if r["id"] == rid][0]

    def fact(self, d, old, new):
        r = self.rule(d, "unset-values")
        self.assertIn(old, r["fact"])
        r["fact"] = r["fact"].replace(old, new, 1)

    def form(self, d, sub, flag):
        return Planted.flag(d, sub, flag)["form"]

    def test_unheld_and_stale_citations_fail(self):
        # a moved line: the unset-values rule cites skills::util::unset_value at its 0.1.11 lines
        self.contract(lambda d: self.fact(d, "skills/util.pm:515-520", "skills/util.pm:511-515"))
        self.fails(r"^CITE rules\[unset-values\] fact: skills/util\.pm:511-515 is held by no \{src, anchor\} pair, "
                   r"checked citation or `cites` entry of rules\[unset-values\] ",
                   r"^CITE UNUSED rules\[unset-values\] cites plugin/helper/lib/skills/util\.pm:515-520: no citation")
        self.fresh()
        # a cited line that drifts off its text: a line added above skills::ctx::resolve_sid, and one
        # added inside the range skills::util::unset_value is cited by (its start slides)
        self.edit("plugin/helper/lib/skills/ctx.pm", "sub resolve_sid {\n", "# planted\nsub resolve_sid {\n")
        self.fails(r"^CITE rules\[unset-values\] cites plugin/helper/lib/skills/ctx\.pm:209: lines 209 hold none of "
                   r"\['sub resolve_sid \{'\]")
        self.fresh()
        self.edit("plugin/helper/lib/skills/util.pm", "# A setting or flag value that counts as unset.\n",
                  "# A setting or flag value that counts as unset.\n# planted\n")
        self.fails(r"^CITE rules\[unset-values\] cites plugin/helper/lib/skills/util\.pm:515-520: line 515 does not "
                   r"hold its first text 'sub unset_value \{'")
        self.fresh()
        # a full repo path (also after ./), the plugin's own version and a commit's possessive are read
        for text in ("plugin/helper/lib/lock.pm:999", "./plugin/helper/lib/lock.pm:999", "lock.pm:999",
                     contract_cite.own_version(REPO) + "'s lock.pm:999", "v" + contract_cite.own_version(REPO) + "'s lock.pm:999",
                     "651c10b1's lock.pm:999"):
            with self.subTest(text=text):
                self.contract(lambda d: self.fact(d, "(skills::ctx::resolve_sid,", "(" + text + ", "
                                                  "skills::ctx::resolve_sid,"))
                self.fails(r"^CITE rules\[unset-values\] fact: (plugin/helper/lib/)?lock\.pm:999 is held by no ")
                self.fresh()
        # another version's lines are not read, and a version after a list is no line of it
        self.contract(lambda d: self.fact(d, "(skills::ctx::resolve_sid,", "(0.1.11's lock.pm:999; "
                                          "skills/ctx.pm:209, 0.1.11's lock.pm:44; skills::ctx::resolve_sid,"))
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_a_citation_is_held_by_its_own_object_not_a_neighbour(self):
        """Review: a citation that only a neighbour's pin held passed; the four stale ones of
        dispatch and log survived that way. Each plant cites a line another flag, rule or reply of
        the same subcommand (or the file) pins, and fails."""
        plants = [
            # the stale citations, put back
            ("dispatch", "resume-pref", "note", "(dispatch.pl:26)", "(dispatch.pl:24)", r"dispatch\.pl:24"),
            ("dispatch", "midturn", "note", "(dispatch.pl:31)", "(dispatch.pl:29)", r"dispatch\.pl:29"),
            ("dispatch", "idle", "note", "(dispatch.pl:36)", "(dispatch.pl:34)", r"dispatch\.pl:34"),
            ("watch", "days", "note", "(watch.pl:63)", "(watch.pl:61)", r"watch\.pl:61"),
            # midturn's pattern line, and a line the unset-values rule pins
            ("dispatch", "resume-pref", "note", "(dispatch.pl:26)", "(dispatch.pl:32)", r"dispatch\.pl:32"),
            ("dispatch", "resume-pref", "note", "(dispatch.pl:26)", "(skills/ctx.pm:209)", r"skills/ctx\.pm:209"),
        ]
        for sub, flag, key, old, new, want in plants:
            with self.subTest(sub=sub, flag=flag, new=new):
                def plant(d):
                    fm = self.form(d, sub, flag)
                    self.assertIn(old, fm[key])
                    fm[key] = fm[key].replace(old, new, 1)
                self.contract(plant)
                self.fails(r"^CITE subcommands\.{} flags\[\d+\]\.form\.{}: {} is held by no ".format(sub, key, want))
                self.fresh()

        def log_plant(d):
            fm = self.form(d, "log", "json")[0]
            fm["invalid"] = fm["invalid"].replace("log.pl:92", "log.pl:66")
        self.contract(log_plant)
        self.fails(r"^CITE subcommands\.log flags\[2\]\.form\[0\]\.invalid: log\.pl:66 is held by no ")

    def test_cites_entries_are_checked(self):
        def plant(d):
            c = self.rule(d, "unset-values")["cites"]
            c.append({"at": "plugin/helper/lib/lock.pm:1", "has": ["nothing like this"]})
            c.sort(key=lambda e: e["at"])
        self.contract(plant)
        self.fails(r"^CITE rules\[unset-values\] cites plugin/helper/lib/lock\.pm:1: lines 1 hold none of ",
                   r"^CITE UNUSED rules\[unset-values\] cites plugin/helper/lib/lock\.pm:1: ")
        self.fresh()
        self.contract(lambda d: self.rule(d, "unset-values")["cites"].reverse())
        self.fails(r"^CITE rules\[unset-values\]: `cites` entries are sorted by at$")
        self.fresh()
        # a file-wide list holds no unit's citation: moved there, the rule's entries are unused
        def hoist(d):
            d["cites"] = self.rule(d, "unset-values").pop("cites")
        self.contract(hoist)
        self.fails(r"^CITE rules\[unset-values\] fact: skills/util\.pm:515-520 is held by no ",
                   r"^CITE UNUSED the contract cites plugin/helper/lib/skills/util\.pm:515-520: ")

    def test_a_range_pins_both_its_ends(self):
        """Only a range's first line was pinned, so a wrong range end passed."""
        for new in ("515-560", "515-517"):
            with self.subTest(new=new):
                def plant(d):
                    self.fact(d, "skills/util.pm:515-520", "skills/util.pm:" + new)
                    for e in self.rule(d, "unset-values")["cites"]:
                        if e["at"].endswith("skills/util.pm:515-520"):
                            e["at"] = e["at"].replace("515-520", new)
                self.contract(plant)
                self.fails(r"^CITE rules\[unset-values\] cites plugin/helper/lib/skills/util\.pm:{}: its last text "
                           r"'return 0;\\n\}}' is not on line ".format(new))
                self.fresh()
        # a range with one text pins no end
        def one(d):
            for e in self.rule(d, "unset-values")["cites"]:
                if e["at"].endswith("skills/util.pm:515-520"):
                    e["has"] = e["has"][:1]
        self.contract(one)
        self.fails(r"^CITE rules\[unset-values\] cites plugin/helper/lib/skills/util\.pm:515-520: a range holds a "
                   r"second text")


if __name__ == "__main__":
    unittest.main()


class LooseAndShapeFixes(unittest.TestCase):
    """Review fixes: `loose` no longer lets an after-line's text through, prune's plan hole
    keeps its shape, a bare `:N` is read (or reported), each object of a map of units holds its
    own texts, and a stray top-level key fails (TOP)."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)
    PRUNE = "plugin/helper/lib/skills/prune.pm"
    LOOSE = "one pattern for several prints: the exact text is at its src"

    def reply(self, d, sub, src):
        return [r for r in d["subcommands"][sub]["replies"] if r.get("src") == src][0]

    def test_a_loose_after_line_reply_fails(self):
        for line, pattern in ((720, "^.+$"), (720, "^the dry run's plan was .*$"), (569, "^.+$"), (554, "^.+$")):
            with self.subTest(line=line, pattern=pattern):
                at = "{}:{}".format(self.PRUNE, line)
                self.contract(lambda d: self.reply(d, "prune", at).update(pattern=pattern, loose=self.LOOSE))
                self.fails(r"^REFUSE AFTER LOOSE prune: the reply at " + re.escape(at) + " is loose",
                           r"^REFUSE AFTER prune: " + re.escape(at) + " prints the fixed text ")
                self.fresh()

    def test_the_plan_hole_keeps_its_shape(self):
        at = "{}:720".format(self.PRUNE)
        p720 = "^the dry run's plan was .*, now [0-9a-f]{12}: run the dry run again$"
        for wide in ("\\S+", ".*", "[0-9a-z]{12}"):
            with self.subTest(slot=wide):
                self.contract(lambda d: self.reply(d, "prune", at).update(pattern=p720.replace("[0-9a-f]{12}", wide)))
                self.fails(r"^HOLE SHAPE prune reply #\d+ hole 1: no pattern of the reply reads hole 1 of "
                           + re.escape(at) + r" as \[0-9a-f\]\{12\}")
                self.fresh()

        def widen_both(d):
            r = self.reply(d, "prune", at)
            r["pattern"] = p720.replace("[0-9a-f]{12}", "\\S+")
            r["holes"][0]["shape"] = "\\S+"
        self.contract(widen_both)
        self.fails(r"^HOLE SHAPE prune reply #\d+ hole 1: the reject 'e3b0c44298f' matches the shape \\S\+")
        self.fresh()
        self.contract(lambda d: self.reply(d, "prune", at)["holes"][0]["shape_src"].update(src=self.PRUNE + ":711"))
        self.fails(r"^HOLE SHAPE prune reply #\d+ hole 1: shape_src " + re.escape(self.PRUNE) + r":711 does not hold")
        self.fresh()
        self.contract(lambda d: self.reply(d, "prune", at)["holes"][0].update(rejects=[]))
        self.fails(r"^HOLE SHAPE prune reply #\d+ hole 1: a shaped hole is ")

    def test_bare_citations_are_read(self):
        def derived(d):
            return Planted.flag(d, "receipt", "approvals")["form"]["derived"][0]
        old = "taken as not given, session_cmds.pm:256)"
        for new, want in (("taken as not given, session_cmds.pm:256, then :999)",
                           r"^CITE subcommands\.receipt flags\[\d+\]\.form\.derived\[0\]\.what: :999 \(read as "
                           r"session_cmds\.pm:999, after session_cmds\.pm:256\) is held by no"),
                          ("taken as not given, :252)",
                           r"^CITE BARE subcommands\.receipt flags\[\d+\]\.form\.derived\[0\]\.what: :252 follows no file "
                           r"citation")):
            with self.subTest(new=new):
                self.contract(lambda d: derived(d).update(what=derived(d)["what"].replace(old, new)))
                self.fails(want)
                self.fresh()
        # the mod's code is read too, so `restart.ts:1 and :999` names restart.ts:1 and :999,
        # which nothing holds; an outside document's citation (`go.md:69`) is still not read
        self.contract(lambda d: derived(d).update(what=derived(d)["what"].replace(old, old[:-1] + ", restart.ts:1 and :999)")))
        self.fails(r"^CITE subcommands\.receipt flags\[\d+\]\.form\.derived\[0\]\.what: restart\.ts:1 is held by no ",
                   r"^CITE subcommands\.receipt flags\[\d+\]\.form\.derived\[0\]\.what: restart\.ts:999 is held by no ")
        self.fresh()
        self.contract(lambda d: derived(d).update(what=derived(d)["what"].replace(old, old[:-1] + ", go.md:1 and :999)")))
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_a_map_unit_holds_its_own_texts(self):
        """cache's exit 3 citing the exit-0 text's line cache.pl:61 (which exit 0's own `cites`
        holds) fails: each exit code is a holder of its own"""
        def plant(d):
            x = d["subcommands"]["cache"]["exits"]["3"]
            x["meaning"] = x["meaning"].replace("without --bar:", "without --bar (cache.pl:61):", 1)
        self.contract(plant)
        self.fails(r"^CITE subcommands\.cache exits\.3\.meaning: cache\.pl:61 is held by no \{src, anchor\} pair, "
                   r"checked citation or `cites` entry of subcommands\.cache exits\.3 ")

    def test_a_stray_top_level_key_fails(self):
        self.contract(lambda d: d.update({"subcommands.planted": {"note": "x"}}))
        self.fails(r"^TOP subcommands\.planted: no top-level key of cli\.json")


class AnchoredFixedShapes(unittest.TestCase):
    """Review: a line or lines pattern is anchored at both ends, a print that cuts a value to a
    width keeps it in a shaped hole (prune's plan, evidence's sha8 twice), every shape is a fixed
    width, handoff-state's superseded nonce has its shape, and a mod call site's line is a checked
    citation."""

    setUp, tearDown, edit, contract, fails, fresh = (Planted.setUp, Planted.tearDown, Planted.edit, Planted.contract,
                                                     Planted.fails, Planted.fresh)
    PRUNE = "plugin/helper/lib/skills/prune.pm"
    P720 = "^the dry run's plan was .*, now [0-9a-f]{12}: run the dry run again$"

    def reply(self, d, sub, src):
        return [r for r in d["subcommands"][sub]["replies"] if r.get("src") == src][0]

    def test_line_anchored(self):
        for p in ("^a$", "^(a|b)$", "^[|]$", "^a\\|b$", "^(?:x|y) z$"):
            self.assertTrue(CC.line_anchored(p), p)
        for p in ("a$", "^a", "^a|b$", "^a\\$", "", None, "^(a)|b$"):
            self.assertFalse(CC.line_anchored(p), p)

    def test_a_line_pattern_without_an_anchor_fails(self):
        at = self.PRUNE + ":720"
        for pat in (self.P720[:-1], self.P720[1:]):
            with self.subTest(pattern=pat):
                self.contract(lambda d: self.reply(d, "prune", at).update(pattern=pat))
                self.fails(r"^BAD prune reply #7: pattern .* is a line or lines pattern, so it starts with \^ and ends with \$")
                self.fresh()

    def test_a_top_level_alternation_fails(self):
        at = self.PRUNE + ":569"
        self.contract(lambda d: self.reply(d, "prune", at).update(pattern=self.reply(d, "prune", at)["pattern"] + "|^x$"))
        self.fails(r"^BAD prune reply #6: pattern .* is a line or lines pattern, so it starts with \^ and ends with \$")

    def test_a_cut_width_keeps_its_shaped_hole(self):
        at = self.PRUNE + ":720"
        self.contract(lambda d: self.reply(d, "prune", at).pop("holes"))
        self.fails(r"^HOLE SHAPE prune reply #7: the print at plugin/helper/lib/skills/prune\.pm:720 cuts a value to 12 "
                   r"characters at plugin/helper/lib/skills/prune\.pm:710 ")
        self.fresh()

        def widen(d):
            r = self.reply(d, "prune", at)
            r["pattern"] = self.P720.replace("[0-9a-f]{12}", "\\S+")
            r["holes"][0].update(shape="\\S+", rejects=["e3b0 c44298fc"])
        self.contract(widen)
        self.fails(r"^HOLE SHAPE prune reply #7 hole 1: plugin/helper/lib/skills/prune\.pm:710 cuts the value to 12 "
                   r"characters .* but the shape '\\\\S\+' holds no \{12\}",
                   r"^HOLE SHAPE prune reply #7 hole 1: its width runs from 1 to no end, so the shape fixes no width")
        self.fresh()
        # a widening that stays bounded, or a second alternative, fails too (the regex parser's width)
        for shape in ("(?:[0-9a-f]{12}|\\S{20,})", "[0-9a-f]{12}(?:[0-9a-f]{2})*", "(?:[0-9a-f]{12}|[0-9a-f]{14})",
                      "[0-9a-f]{12}(?:[0-9a-f]{2}){0,2}", "[0-9a-f]{12}|x"):
            with self.subTest(shape=shape):
                def bounded(d, shape=shape):
                    r = self.reply(d, "prune", at)
                    r["pattern"] = self.P720.replace("[0-9a-f]{12}", shape if shape.startswith("(") else "(?:" + shape + ")")
                    r["holes"][0].update(shape=shape)
                self.contract(bounded)
                self.fails(r"^HOLE SHAPE prune reply #7 hole 1: (it has 2 alternatives that are no fixed text|its width "
                           r"runs from 12 to (no end|16)|its fallback 'x' is no text its shape_src line writes)")
                self.fresh()
        ev = "plugin/helper/lib/skills/evidence_cmd.pm"
        self.contract(lambda d: self.reply(d, "evidence", ev + ":79").pop("holes"))
        self.fails(r"^HOLE SHAPE evidence reply #1: the print at plugin/helper/lib/skills/evidence_cmd\.pm:79 cuts a value to "
                   r"8 characters at plugin/helper/lib/skills/evidence_cmd\.pm:80 ")
        self.fresh()
        self.contract(lambda d: self.reply(d, "evidence", ev + ":97").update(
            pattern="^Ref-only: .+ \u2014 [0-9]+ B, sha256 [0-9a-f]{0,8}$"))
        self.fails(r"^HOLE SHAPE evidence reply #4 hole 2: the line 'Ref-only: ab \u2014 12 B, sha256 e3b0c44' \(the reject "
                   r"'e3b0c44' at the hole\) matches a pattern of the reply")

    def test_handoff_state_superseded_keeps_its_shape(self):
        hs = "plugin/helper/cmd/handoff-state.pl:31"
        self.contract(lambda d: self.reply(d, "handoff-state", hs)["holes"][0].update(shape="[0-9a-f]{8,}"))
        self.fails(r"^HOLE SHAPE handoff-state reply #5 hole 0: its width runs from 8 to no end, so the shape fixes no "
                   r"width")

    def test_a_mod_call_site_is_a_checked_citation(self):
        self.contract(lambda d: self.reply(d, "handoff-state", "plugin/helper/cmd/handoff-state.pl:31").update(
            mod="plugin/hooks/lib/helper.ts:181"))
        self.fails(r"^STALE SRC handoff-state reply #5 \(mod\): plugin/hooks/lib/helper\.ts:181 does not hold ")



class JsonHasTypes(unittest.TestCase):
    """PR #2 review finding 9: json_has compared with Python's ==, where False == 0 and True == 1, so a
    reply holding `false` passed a vector that wants the number 0 (unset-values vector 4,
    config.disposable_keep_days.value)."""

    def test_json_same(self):
        same = ((0, 0), (0, 0.0), (1.5, 1.5), (False, False), (True, True), ("0", "0"), (None, None),
                ([0, [True]], [0, [True]]), ({"a": 0, "b": [False]}, {"b": [False], "a": 0}))
        for a, b in same:
            with self.subTest(a=a, b=b):
                self.assertTrue(CC.json_same(a, b))
                self.assertTrue(CC.json_same(b, a))
        differ = ((False, 0), (True, 1), (0, "0"), (None, 0), (None, False), ([0], [False]), ([1], [1, 1]),
                  ({"a": 1}, {"a": True}), ({"a": 0}, {"a": 0, "b": 0}), ("", None), ([], {}))
        for a, b in differ:
            with self.subTest(a=a, b=b):
                self.assertFalse(CC.json_same(a, b))
                self.assertFalse(CC.json_same(b, a))

    def stub(self, reply):
        """A helper argv prefix that prints reply, whatever the vector's argv"""
        return [b"/bin/sh", b"-c", b"printf '%s\\n' '" + json.dumps(reply).encode() + b"'", b"stub"]

    def test_a_vector_wants_the_type(self):
        with open(os.path.join(REPO, CC.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        rule = next(r for r in doc["rules"] if r.get("id") == "unset-values")
        v = next(x for x in rule["vectors"] if x.get("argv", [])[-2:] == ["--keep-days", "${X}"])
        self.assertEqual(v["json_has"]["config.disposable_keep_days.value"], 0)
        want = {"bucket": {"source": "topic"},
                "config": {"disposable_keep_days": {"value": 0, "note": "unsubstituted; default used"}}}
        t = CC.Tree(REPO)
        self.assertEqual(CC._run_vector(t, v, helper=self.stub(want)), [])
        want["config"]["disposable_keep_days"]["value"] = False
        self.assertEqual(CC._run_vector(t, v, helper=self.stub(want)),
                         ["json config.disposable_keep_days.value is false (want 0)"])
        v = dict(v, json_has={"bucket.source": "topic", "config.disposable_keep_days.value": False})
        want["config"]["disposable_keep_days"]["value"] = 0
        self.assertEqual(CC._run_vector(t, v, helper=self.stub(want)),
                         ["json config.disposable_keep_days.value is 0 (want false)"])
