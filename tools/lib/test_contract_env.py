"""Tests of tools/contract-env (the environment contract): the branch passes, --write is a no-op on it, the scan finds
what the acceptance names, and each planted fault in a temp copy of the parts the tool reads makes
--check exit 1 with its line."""
import importlib.machinery, importlib.util, io, json, os, re, shutil, subprocess, sys, tempfile, unittest
from unittest import mock

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "contract-env")
# what the tool reads: the helper, the mod, the hooks and skills, plugin.json, the shim (its template
# and the built launcher) and the recorder, the cases, the contract, itself
PARTS = ("plugin/helper", "plugin/hooks", "plugin/skills", "plugin/.claude-plugin/plugin.json", "plugin/scripts",
         "src/launcher.tmpl", "src/recorder.pl", "tests/helper", "tests/fixtures", "tests/launcher", "tests/contract",
         "tools/contract-env", "brand.json")
LINKED = ("tests/helper", "tests/fixtures", "tests/launcher")


def load_tool():
    loader = importlib.machinery.SourceFileLoader("contract_env", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("contract_env", loader))
    loader.exec_module(mod)
    return mod


CE = load_tool()
# the plugin's name (brand.json): BT-02 runs these tests in a copy renamed to another one; the
# restart launcher's variable is made from it (tools/build launch_env)
BRAND = CE.contract_cite.brand_name(REPO)
LAUNCH_ENV = BRAND.upper().replace("-", "_") + "_LAUNCH"


def run(argv, root):
    out = io.StringIO()
    code = CE.main(argv, root=root, out=out)
    return code, out.getvalue()


def contract():
    """env.json as the tool reads it: its brand tokens filled from brand.json."""
    return CE.load(CE.Tree(REPO))[1]



def line_of(rel, needle):
    """The line number in the checkout's rel of the one line that holds needle (the launcher's
    sites move with every edit above them: a test names its site by content, not by number)."""
    with open(os.path.join(REPO, rel), encoding="utf-8") as f:
        hits = [i for i, ln in enumerate(f.read().split("\n"), 1) if needle in ln]
    if len(hits) != 1:
        raise AssertionError("{} holds {!r} on {} lines".format(rel, needle, len(hits)))
    return hits[0]

class Branch(unittest.TestCase):
    def test_check_passes(self):
        code, out = run(["--check"], REPO)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^CONTRACT-ENV: PASS \(\d+ variables, \d+ families, \d+ sites; seams: \d+ test-only, ")

    def test_cli_exit_codes(self):
        r = subprocess.run([sys.executable, "-B", TOOL, "--check"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        r = subprocess.run([sys.executable, "-B", TOOL, "--bogus"], capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)

    def test_write_is_a_no_op(self):
        tmp = tempfile.mkdtemp(prefix="contract-env-")
        self.addCleanup(shutil.rmtree, tmp)
        d = copy_parts(tmp)
        before = read(d, CE.CONTRACT)
        code, out = run(["--write"], d)
        self.assertEqual(code, 0, out)
        self.assertIn("is current", out)
        self.assertEqual(read(d, CE.CONTRACT), before)

    def test_header_holds_the_scan_patterns(self):
        doc = contract()
        self.assertEqual(doc["scan"], CE.SCAN)
        for s in CE.SCAN:
            for v in s["patterns"].values():
                re.compile(v)

    def test_acceptance_names_are_found(self):
        """The three acceptance patterns ($ENV{} in Perl, $.env.get() in the mod, ${VAR in the
        launcher) find these, and env.json lists each one."""
        st = CE.extract(CE.Tree(REPO))
        names = {s["name"] for s in st["sites"] if "name" in s}
        for want in ("HOME", "TMPDIR", "PATH", "USER", "LOGNAME", "CLAUDE_PLUGIN_ROOT", "CLAUDE_CONFIG_DIR",
                     "CLAUDE_PLUGIN_DATA", "CLAUDE_CODE_EXECPATH", "STORE_TEST_MODE", "STORE_TEST_NOW",
                     "STORE_TEST_CLAUDE_PID", "STORE_HELPER", "STORE_NATIVE_SUBS", "STORE_TEST_UNAME",
                     "PROCESSOR_ARCHITECTURE", "PROCESSOR_ARCHITEW6432", "PERL5LIB", "PERLLIB", "STORE_RECORD_DIR",
                     "CLAUDE_PLUGIN_OPTION_LOG_DIR", "CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", "LC_ALL"):
            self.assertIn(want, names)
        mod = {s["name"] for s in st["sites"] if s["part"] == "mod" and "name" in s}
        # HOME, and the Windows reads of the mod's platform code (W-MOD-1, W-MOD-3; dormant until RW); since the 0.1.11 merge
        # also the idle hint's, the restart route's and the state root's reads; since the 0.1.17 merge
        # STORE_TEST_MODE too (deps.ts's test stage)
        self.assertEqual(mod, {"HOME", "OS", "CLAUDE_CODE_GIT_BASH_PATH", "USERPROFILE", LAUNCH_ENV,
                               "CLAUDE_BG_BACKEND", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS",
                               "CLAUDE_CODE_MESSAGES_PROMPT_CACHE_TTL", "CLAUDE_CODE_PROMPT_CACHE_TTL",
                               "CLAUDE_CODE_RATE_LIMIT_TIER", "CLAUDE_CODE_SESSION_KIND", "CLAUDE_CODE_SUBSCRIPTION_TYPE",
                               "CLAUDE_CONFIG_DIR", "CLAUDE_JOB_DIR", "DISABLE_AUTO_COMPACT", "DISABLE_COMPACT",
                               "DISABLE_PROMPT_CACHING", "DISABLE_PROMPT_CACHING_FABLE", "DISABLE_PROMPT_CACHING_HAIKU",
                               "DISABLE_PROMPT_CACHING_MYTHOS", "DISABLE_PROMPT_CACHING_OPUS",
                               "DISABLE_PROMPT_CACHING_SONNET", "ENABLE_PROMPT_CACHING_1H", "FORCE_PROMPT_CACHING_5M",
                               "STORE_TEST_IDLE_CACHE_S", "STORE_TEST_MODE", "TZ", "XDG_STATE_HOME"})
        fams = {s["family"] for s in st["sites"] if "family" in s}
        self.assertEqual(fams, {"CLAUDE_PLUGIN_OPTION_", "STORE_TEST_OPTION_"})
        vs = contract()["vars"]
        self.assertEqual(sorted(n for n in names if n not in vs), [])
        for n in ("TZ", "LC_ALL", "PERL5OPT", "PERL_UNICODE", "PERLIO", "PERL5DB"):
            self.assertIn(n, vs)

    def test_seams_list(self):
        doc = contract()
        seams = doc["seams"]
        self.assertEqual(seams["switch"], "STORE_TEST_MODE")
        for n in ("STORE_TEST_NOW", "STORE_TEST_CLAUDE_PID", "STORE_TEST_TRACE", "STORE_TEST_UNAME", "STORE_NATIVE_SUBS",
                  "STORE_RECORD_DIR"):
            self.assertIn(n, seams["test_only"])
            self.assertTrue(doc["vars"][n]["seam"]["form"])
        self.assertIn("STORE_HELPER", seams["partly"])
        # STORE_TEST_RACE_TMP (0.1.17): HT-PR-04's own race helper reads it, no part of the plugin
        self.assertEqual(seams["unread"], ["STORE_TEST_ANSWER_OUT", "STORE_TEST_HOSTNAME", "STORE_TEST_NATIVE_DO", "STORE_TEST_NO_FLOCK",
                                           "STORE_TEST_RACE_TMP", "STORE_TEST_SIG"])
        # 0.1.11 read STORE_TEST_IDLE_CACHE_S outside test mode (the mod and status); 0.1.17 gates both
        # reads on the test stage, so it is test-only and nothing is ungated
        self.assertEqual(seams["ungated"], [])
        for n, e in doc["vars"].items():
            if n.startswith("STORE_TEST_") and n != "STORE_TEST_MODE":
                self.assertIs(e["test_only"], n not in seams["ungated"], n)

    def test_sh_blank(self):
        got = CE.sh_blank(["a='${HOME}' b=$X # ${PATH}", "c=${#} d=${1#x} e=\"#$Y\"", "f='x", "${Z}' g=$W"])
        self.assertNotIn("HOME", got[0])
        self.assertIn("$X", got[0])
        self.assertNotIn("PATH", got[0])
        self.assertIn("${1#x}", got[1])
        self.assertIn("$Y", got[1])
        self.assertNotIn("Z", got[3])
        self.assertIn("$W", got[3])


def read(d, rel):
    with open(os.path.join(d, *rel.split("/")), encoding="utf-8", newline="") as f:
        return f.read()


def write(d, rel, text):
    p = os.path.join(d, *rel.split("/"))
    if os.path.islink(p):    # a file copy_parts linked: never through the link into the checkout
        os.remove(p)
    with open(p, "w", encoding="utf-8", newline="") as f:
        f.write(text)


def link(s, t):
    os.symlink(s, t)


def copy_parts(tmp):
    """The parts, copied; the files of LINKED (over 150 MB, which the tool only reads) as links to the checkout's."""
    d = os.path.join(tmp, "repo")
    for rel in PARTS:
        s = os.path.join(REPO, *rel.split("/"))
        t = os.path.join(d, *rel.split("/"))
        os.makedirs(os.path.dirname(t), exist_ok=True)
        if os.path.isdir(s):
            shutil.copytree(s, t, symlinks=True, ignore=shutil.ignore_patterns("__pycache__"),
                            copy_function=link if rel in LINKED else shutil.copy2)
        else:
            shutil.copy2(s, t)
    return d


class Planted(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="contract-env-")
        self.addCleanup(shutil.rmtree, self.tmp)
        self.d = copy_parts(self.tmp)

    def edit(self, rel, old, new):
        t = read(self.d, rel)
        self.assertIn(old, t, "probe text not in " + rel)
        write(self.d, rel, t.replace(old, new, 1))

    def append(self, rel, text):
        write(self.d, rel, read(self.d, rel) + text)

    def edit_doc(self, fn):
        doc = json.loads(read(self.d, CE.CONTRACT))
        fn(doc)
        write(self.d, CE.CONTRACT, CE.dump(doc) + "\n")

    def fails_with(self, *patterns):
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 1, out)
        for p in patterns:
            self.assertRegex(out, "(?m)" + p, out)
        self.assertRegex(out, r"(?m)^CONTRACT-ENV: FAIL \(")
        return out

    def test_clean_copy_passes(self):
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 0, out)

    def test_brand_tokens(self):
        """BT-02's renamed copy: env.json names the launcher's variable by the brand token
        (contract_cite BRAND), the tool fills it from brand.json, and the --write form writes the
        scan's name as the token; a literal name fails, and so does a name made from the brand that
        the code does not read"""
        text = read(self.d, CE.CONTRACT)
        self.assertIn('    "{{BRAND}}_LAUNCH": {\n', text)
        self.assertIn("\"anchor\": \"$.env.get('{{BRAND}}_LAUNCH')\"", text)
        self.assertNotRegex(text, "(?i)(?<![A-Za-z0-9])" + re.escape(BRAND) + "(?![A-Za-z0-9])")
        code, out = run(["--write"], self.d)
        self.assertEqual((code, out.strip()), (0, "CONTRACT-ENV: {} is current".format(CE.CONTRACT)))
        # a hand-written field (a dynamic site's names) and a scanned one (a site's anchor)
        self.edit(CE.CONTRACT, '"names": ["{{BRAND}}_LAUNCH"]', '"names": ["' + LAUNCH_ENV + '"]')
        self.fails_with(r"^BRAND tests/contract/env\.json:\d+: `" + re.escape(LAUNCH_ENV.rsplit("_", 1)[0]) +
                        r"` names the plugin \(brand\.json's name\) literally: ")
        self.setUp()
        self.edit(CE.CONTRACT, "$.env.get('{{BRAND}}_LAUNCH')", "$.env.get('" + LAUNCH_ENV + "')")
        self.fails_with(r"^BRAND tests/contract/env\.json:\d+: ", r"^STALE tests/contract/env\.json: not in --write form")
        code, out = run(["--write"], self.d)
        self.assertEqual(code, 0, out)
        self.assertEqual(read(self.d, CE.CONTRACT), text)
        self.edit(CE.CONTRACT, '    "{{BRAND}}_LAUNCH": {\n', '    "{{BRAND}}_LAUNCHED": {\n')
        self.fails_with(r"^VAR MISSING " + re.escape(LAUNCH_ENV) + r": read at plugin/hooks/lib/launch\.gen\.ts:9, ",
                        r"^VAR UNUSED " + re.escape(LAUNCH_ENV) + r"ED: ")
        # brand.json renamed with no build: the code reads the built name, not the filled one
        self.setUp()
        bj = json.loads(read(self.d, "brand.json"))
        bj["name"] = "other-name"
        write(self.d, "brand.json", json.dumps(bj))
        self.fails_with(r"^VAR MISSING " + re.escape(LAUNCH_ENV) + r": ", r"^VAR UNUSED OTHER_NAME_LAUNCH: ")

    def test_prose_citations_are_held(self):
        """CITE over env.json's prose: a stale citation fails, and so does a cites entry whose
        line moved"""
        def stale(doc):
            v = doc["vars"]["LC_ALL"]
            v["meaning"] = v["meaning"].replace("skills/core.pm:178", "skills/core.pm:166")
        self.edit_doc(stale)
        self.fails_with(r"^CITE vars\.LC_ALL meaning: skills/core\.pm:166 is held by no \{src, anchor\} pair, "
                        r"checked citation or `cites` entry of vars\.LC_ALL ",
                        r"^CITE UNUSED vars\.LC_ALL cites plugin/helper/lib/skills/core\.pm:178: ")
        self.setUp()
        self.edit("plugin/helper/lib/skills/core.pm", "sub lstart {\n", "# planted\nsub lstart {\n")
        self.fails_with(r"^CITE vars\.LC_ALL cites plugin/helper/lib/skills/core\.pm:178: lines 178 hold none of ")

    def test_a_stray_top_level_key_fails(self):
        """Review: a stray top-level key (`seams.switch`, a map unit's text written back under
        its unit name) passed every check"""
        self.edit_doc(lambda doc: doc.update({"seams.switch": "STORE_TEST_MODE"}))
        self.fails_with(r"^TOP seams\.switch: no top-level key of env\.json ")

    def test_new_perl_read(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _p { return $ENV{'PLANTED_VAR'} }\n")
        self.fails_with(r"^VAR MISSING PLANTED_VAR: read at plugin/helper/lib/util\.pm:\d+, not in env\.json$",
                        r"^STALE tests/contract/env\.json")

    def test_new_slice_and_accessor_reads(self):
        self.append("plugin/helper/lib/skills/export.pm", "\nsub _p { return (@ENV{qw(PLANTED_A)}, skills::util::env('PLANTED_B')) }\n")
        self.fails_with(r"^VAR MISSING PLANTED_A: ", r"^VAR MISSING PLANTED_B: ")

    def test_main_env_and_length_forms(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _p { return ($::ENV{PLANTED_COLON}, $main::ENV {PLANTED_MAIN}) }\n")
        self.edit("src/launcher.tmpl", "store_sel=perl\n", "store_sel=perl\n[ ${#PLANTED_LEN} -gt 0 ] || :\n")
        self.edit("plugin/hooks/hooks.json", "${CLAUDE_PLUGIN_ROOT}", "$PLANTED_HOOK${CLAUDE_PLUGIN_ROOT}")
        self.fails_with(r"^VAR MISSING PLANTED_COLON: ", r"^VAR MISSING PLANTED_MAIN: ", r"^VAR MISSING PLANTED_LEN: ",
                        r"^VAR MISSING PLANTED_HOOK: read at plugin/hooks/hooks\.json:\d+")

    def test_new_launcher_read(self):
        self.edit("src/launcher.tmpl", "store_sel=perl\n", "store_sel=perl\n[ -z \"${PLANTED_SHIM-}\" ] || :\n")
        self.fails_with(r"^VAR MISSING PLANTED_SHIM: read at src/launcher\.tmpl:\d+, not in env\.json$")

    def test_new_mod_read(self):
        self.edit("plugin/hooks/lib/deps.ts", "return await $.env.get('HOME')",
                  "return (await $.env.get('PLANTED_MOD')) ?? (await $.env.get('HOME'))")
        self.fails_with(r"^VAR MISSING PLANTED_MOD: read at plugin/hooks/lib/deps\.ts:\d+, not in env\.json$")

    def test_mod_dynamic_read(self):
        self.edit("plugin/hooks/lib/deps.ts", "return await $.env.get('HOME')", "return await $.env.get(name)")
        self.fails_with(r"^DYNAMIC UNRESOLVED plugin/hooks/lib/deps\.ts:\d+: ")

    def test_new_child_env(self):
        self.edit("plugin/helper/lib/git.pm", "GIT_TERMINAL_PROMPT => \"0\"", "GIT_TERMINAL_PROMPT => \"0\", GIT_PLANTED => \"1\"")
        self.fails_with(r"^VAR MISSING GIT_PLANTED: read at plugin/helper/lib/git\.pm:\d+")

    def test_new_hook_or_skill_substitution(self):
        self.append("plugin/skills/status/SKILL.md", "\nRun it in ${CLAUDE_PLANTED_DIR}.\n")
        self.fails_with(r"^VAR MISSING CLAUDE_PLANTED_DIR: read at plugin/skills/status/SKILL\.md:\d+")

    def test_case_sets_an_unknown_seam(self):
        self.append("tests/helper/run.pl", "\n# STORE_TEST_PLANTED_SEAM\n")
        self.fails_with(r"^VAR MISSING STORE_TEST_PLANTED_SEAM: read at the cases \(1 files\), not in env\.json$")

    def test_computed_key(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _p { my ($n) = @_; return $ENV{$n} }\n")
        self.fails_with(r"^DYNAMIC UNRESOLVED plugin/helper/lib/util\.pm:\d+: '\$ENV\{\$n\}")

    def test_family_prefix(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _p { return $ENV{'PLANTED_FAM_' . $_[0]} }\n")
        self.fails_with(r"^FAMILY MISSING PLANTED_FAM_\*: at plugin/helper/lib/util\.pm:\d+")

    def test_whole_env(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _p { return scalar keys %ENV }\n")
        self.fails_with(r"^WHOLE-ENV UNRESOLVED plugin/helper/lib/util\.pm:\d+: ")

    def test_unguarded_seam_read(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _p { return $ENV{STORE_TEST_NOW} }\n")
        self.fails_with(r"^UNGUARDED STORE_TEST_NOW: the test-only read at plugin/helper/lib/util\.pm:\d+ has no test-mode")

    def test_inverted_same_line_guards_are_not_guards(self):
        # planted guards: each test on the read's line does not keep the read out of
        # non-test runs
        forms = ["my $p1 = $ENV{STORE_TEST_NOW} unless util::test_mode();",
                 "my $p2 = util::test_mode() ? undef : $ENV{STORE_TEST_NOW};",
                 "my $p3 = (util::test_mode() || 1) && $ENV{STORE_TEST_NOW};",
                 "if (util::test_mode() == 0) { my $p4 = $ENV{STORE_TEST_NOW} }",
                 "if (($ENV{STORE_TEST_MODE} // '') eq '') { my $p5 = $ENV{STORE_TEST_NOW} }",
                 "if (!util::test_mode()) { my $p6 = $ENV{STORE_TEST_NOW} }",
                 "unless (util::test_mode()) { my $p7 = $ENV{STORE_TEST_NOW} }",
                 "if (util::test_mode()) { 1 } else { my $p8 = $ENV{STORE_TEST_NOW} }",
                 "my $p9 = util::test_mode(); my $q9 = $ENV{STORE_TEST_NOW};",
                 "my $p10 = util::test_mode() or $ENV{STORE_TEST_NOW};"]
        self.append("plugin/helper/lib/util.pm", "\n" + "".join("sub _p%d { %s }\n" % (i, f) for i, f in enumerate(forms)))
        self.edit("src/launcher.tmpl", "store_sel=perl\n",
                  "store_sel=perl\n[ \"${STORE_TEST_MODE-}\" != 1 ] && store_p1=${STORE_TEST_UNAME-}\n"
                  "[ \"${STORE_TEST_MODE-}\" = 1 ] || store_p2=${STORE_TEST_UNAME-}\n"
                  "[ \"${STORE_TEST_MODE-}\" = 1 ]; store_p3=${STORE_TEST_UNAME-}\n"
                  "if [ \"${STORE_TEST_MODE-}\" = 1 ]; then :; else store_p4=${STORE_TEST_UNAME-}; fi\n")
        out = self.fails_with(r"^UNGUARDED STORE_TEST_NOW: the test-only read at plugin/helper/lib/util\.pm:\d+ ",
                              r"^UNGUARDED STORE_TEST_UNAME: the test-only read at src/launcher\.tmpl:\d+ ")
        self.assertEqual(len(re.findall(r"(?m)^UNGUARDED STORE_TEST_NOW: ", out)), len(forms), out)
        self.assertEqual(len(re.findall(r"(?m)^UNGUARDED STORE_TEST_UNAME: ", out)), 4, out)

    def test_positive_same_line_guards_pass(self):
        forms = ["my $p1 = $ENV{STORE_TEST_NOW} if util::test_mode();",
                 "my $p2 = util::test_mode() ? $ENV{STORE_TEST_NOW} : undef;",
                 "my $p3 = util::test_mode() && defined $ENV{STORE_TEST_NOW} && $ENV{STORE_TEST_NOW} ne '';",
                 "if ((util::test_mode()) && 1) { my $p4 = $ENV{STORE_TEST_NOW} }",
                 "return unless util::test_mode() && ($ENV{STORE_TEST_NOW} // '') ne '';",
                 "my $p6 = (($ENV{STORE_TEST_MODE} || '') eq '1' && $ENV{STORE_TEST_NOW});"]
        self.append("plugin/helper/lib/util.pm", "\n" + "".join("sub _q%d { %s }\n" % (i, f) for i, f in enumerate(forms)))
        self.edit("src/launcher.tmpl", "store_sel=perl\n",
                  "store_sel=perl\n[ \"${STORE_TEST_MODE-}\" = 1 ] && store_p1=${STORE_TEST_UNAME-}\n")
        code, out = run(["--check"], self.d)
        self.assertNotIn("UNGUARDED", out)

    def test_guard_line_moved(self):
        # a line inserted above orphans.pm:54 moves both the guard and the read it covers
        self.edit("plugin/helper/lib/orphans.pm", "sub _test_gap {", "# planted\nsub _test_gap {")
        self.fails_with(r"^GUARD STALE STORE_TEST_FINISH_GOLIVE guard for plugin/helper/lib/orphans\.pm:54: ",
                        r"^UNGUARDED STORE_TEST_FINISH_GOLIVE: the test-only read at plugin/helper/lib/orphans\.pm:55 ")

    def test_new_test_mode_effect(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _p { print \"x\\n\" if util::test_mode() }\n")
        self.fails_with(r"^TEST-MODE UNLISTED plugin/helper/lib/util\.pm:\d+: tests test mode \('test_mode\(\)'\)")

    def test_test_mode_alias_use(self):
        self.edit("plugin/helper/lib/skills/publish.pm", "    return 1 if !$nolink && link($tmp, $path);",
                  "    return 1 if !$nolink && link($tmp, $path);\n    print \"t\\n\" if $tm;")
        self.fails_with(r"^TEST-MODE UNLISTED plugin/helper/lib/skills/publish\.pm:\d+: tests test mode \('\$tm'\)")

    def test_scrub_list_changed(self):
        self.edit("src/launcher.tmpl", "unset PERL5OPT PERL5LIB PERLLIB PERL5DB PERL_UNICODE PERLIO",
                  "unset PERL5OPT PERL5LIB PERLLIB PERL5DB PERL_UNICODE")
        self.fails_with(r"^SCRUB DIFFERS src/launcher\.tmpl:\d+: the shim unsets PERL5DB PERL5LIB PERL5OPT PERLLIB "
                        r"PERL_UNICODE, env\.json marks",
                        r"^SCRUB DIFFERS src/launcher\.tmpl:\d+: the recorder's stash loop moves ")

    def test_lower_case_env_in_shim(self):
        self.edit("src/launcher.tmpl", "store_sel=perl\n", "store_sel=perl\n[ -z \"${planted_lower-}\" ] || :\n")
        self.fails_with(r"^SH NAME src/launcher\.tmpl:\d+: the template reads \$planted_lower and never assigns it")

    def test_single_quotes_and_comments_are_not_reads(self):
        self.edit("src/launcher.tmpl", "store_sel=perl\n",
                  "store_sel=perl\n# ${PLANTED_COMMENT}\nstore_x='${PLANTED_QUOTED}' # $PLANTED_TAIL\n")
        code, out = run(["--check"], self.d)
        self.assertNotIn("PLANTED_", out)

    def test_hand_fields(self):
        def f(doc):
            doc["vars"]["HOME"]["meaning"] = ""
            doc["vars"]["TMPDIR"]["from"] = ["somebody"]
            doc["vars"]["STORE_TEST_NOW"]["test_only"] = False
            del doc["vars"]["STORE_TEST_TRACE"]["seam"]
            doc["vars"]["PERLIO"]["scrubbed"] = None
        self.edit_doc(f)
        self.fails_with(r"^VAR FIELD HOME: no meaning$", r"^VAR FIELD TMPDIR: from \['somebody'\]",
                        r"^SEAM NOT TEST-ONLY STORE_TEST_NOW: ", r"^SEAM FIELD STORE_TEST_TRACE: ",
                        r"^VAR FIELD PERLIO: a perl variable says whether")

    def test_unused_var(self):
        self.edit_doc(lambda doc: doc["vars"].__setitem__("PLANTED_UNUSED", {
            "group": "system", "meaning": "m", "from": ["os"], "test_only": False}))
        self.fails_with(r"^VAR UNUSED PLANTED_UNUSED: ")

    def test_site_less_variables_cannot_be_deleted(self):
        # LC_TIME, POSIXLY_CORRECT and GIT_DIR were once deletable with --check passing
        def f(doc):
            for n in ("LC_TIME", "POSIXLY_CORRECT", "GIT_DIR", "PERL_HASH_SEED"):
                del doc["vars"][n]
        self.edit_doc(f)
        out = self.fails_with(r"^VAR GONE LC_TIME: in the implicit list \(IMPLICIT_VARS\), not in env\.json$",
                              r"^VAR GONE POSIXLY_CORRECT: ", r"^VAR GONE GIT_DIR: ", r"^VAR GONE PERL_HASH_SEED: ",
                              r"^VAR GONE LC_TIME: plugin/helper/lib/identity\.pm:202 is strftime with a locale name",
                              r"^VAR GONE POSIXLY_CORRECT: plugin/helper/lib/skills/cli\.pm:25 is a Getopt::Long parser, which reads it$",
                              r"^VAR GONE GIT_DIR: plugin/helper/lib/skills/gitfacts\.pm:27 is a git child")

    def test_implicit_readers_derived_from_call_sites(self):
        def f(doc):
            doc["vars"]["LC_ALL"]["implicit"] = []
            doc["vars"]["TZ"]["implicit"] = doc["vars"]["TZ"]["implicit"][:1]
            doc["vars"]["CDPATH"]["implicit"] = []
        self.edit_doc(f)
        self.fails_with(r"^IMPLICIT MISSING LC_ALL: plugin/helper/lib/identity\.pm:202 is strftime with a locale name",
                        r"^IMPLICIT MISSING TZ: plugin/helper/lib/util\.pm:99 is a local-time conversion",
                        r"^IMPLICIT MISSING TZ: src/launcher\.tmpl:%d is the shim's date; "
                        % line_of("src/launcher.tmpl", "ts=$(date '+%Y-%m-%dT%H:%M:%S%z'"),
                        r"^IMPLICIT MISSING CDPATH: in the implicit list",
                        r"^IMPLICIT MISSING CDPATH: src/launcher\.tmpl:%d is the shim's cd; "
                        % line_of("src/launcher.tmpl", 'root=$(cd -P "$here/.."'))

    def test_new_implicit_reader_sites(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _p1 { return scalar localtime(0) }\n"
                    "sub _p2 { return skills::util::run(['git', 'status'], 10) }\n"
                    "sub _p3 { return POSIX::strftime('%b %d', gmtime(0)) }\n")
        self.fails_with(r"^IMPLICIT MISSING TZ: plugin/helper/lib/util\.pm:\d+ is a local-time conversion",
                        r"^IMPLICIT MISSING GIT_WORK_TREE: plugin/helper/lib/util\.pm:\d+ is a git child",
                        r"^IMPLICIT MISSING LC_TIME: plugin/helper/lib/util\.pm:\d+ is strftime with a locale name")

    def test_helper_home_read_needs_a_reader(self):
        self.edit_doc(lambda doc: doc["vars"]["HOME"].__setitem__("readers", [
            r for r in doc["vars"]["HOME"]["readers"] if r["src"] != "plugin/helper/lib/skills/export.pm:51"]))
        self.fails_with(r"^READER MISSING HOME: the helper reads it at plugin/helper/lib/skills/export\.pm:51 ")

    def test_more_read_spellings(self):
        self.append("plugin/helper/lib/util.pm",
                    "\nsub _p1 { return POSIX::getenv('PLANTED_GETENV') }\n"
                    "sub _p2 { return ${ENV}{PLANTED_BRACED} }\n"
                    "sub _p3 { return system('sh', '-c', 'test -n \"$PLANTED_SHC\"') }\n"
                    "sub _p4 { return getenv($_[0]) }\n")
        self.edit("src/launcher.tmpl", "store_sel=perl\n",
                  "store_sel=perl\ntrap 'printf %s \"$PLANTED_TRAP\"' 0\n")
        self.edit("plugin/hooks/lib/deps.ts", "return await $.env.get('HOME')",
                  "const { env } = $; return (await env.get('PLANTED_DESTRUCT')) ?? (await Deno.env.get('PLANTED_DENO'))")
        self.fails_with(r"^VAR MISSING PLANTED_GETENV: ", r"^VAR MISSING PLANTED_BRACED: ", r"^VAR MISSING PLANTED_SHC: ",
                        r"^DYNAMIC UNRESOLVED plugin/helper/lib/util\.pm:\d+: 'getenv\(",
                        r"^VAR MISSING PLANTED_TRAP: read at src/launcher\.tmpl:\d+",
                        r"^VAR MISSING PLANTED_DESTRUCT: ", r"^VAR MISSING PLANTED_DENO: ",
                        r"^DYNAMIC UNRESOLVED plugin/hooks/lib/deps\.ts:\d+: ")

    def test_mod_test_mode_branch(self):
        self.edit("plugin/hooks/lib/deps.ts", "return await $.env.get('HOME')",
                  "if (await $.env.get('STORE_TEST_MODE') === '1') { return '/x' }\n        return await $.env.get('HOME')")
        self.fails_with(r"^TEST-MODE UNLISTED plugin/hooks/lib/deps\.ts:\d+: tests test mode \('STORE_TEST_MODE'\)")

    def test_anchor_moved(self):
        self.edit_doc(lambda doc: doc["vars"]["TZ"]["implicit"][0].__setitem__("anchor", "no such text"))
        self.fails_with(r"^ANCHOR MOVED TZ implicit #1: plugin/helper/lib/\S+\.pm:\d+ does not hold 'no such text'$")

    def test_stale_dynamic_entry(self):
        self.edit_doc(lambda doc: doc["dynamic"].append({"src": "plugin/helper/lib/util.pm:1", "anchor": "package",
                                                         "what": "x", "none": True}))
        self.fails_with(r"^DYNAMIC STALE plugin/helper/lib/util\.pm:1: ")

    def test_option_key_not_in_userconfig(self):
        self.edit_doc(lambda doc: doc["families"]["CLAUDE_PLUGIN_OPTION_"]["keys"].remove(
            "CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES"))
        self.fails_with(r"^FAMILY KEY CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES: not a key of CLAUDE_PLUGIN_OPTION_\*")
        self.setUp()
        self.edit_doc(lambda doc: doc["families"]["CLAUDE_PLUGIN_OPTION_"].update(
            extra={"CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES": "planted"}))
        self.fails_with(r"^FAMILY FIELD CLAUDE_PLUGIN_OPTION_\*: extra CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES is a key already")

    def test_scan_header_edited(self):
        self.edit_doc(lambda doc: doc["scan"][0]["patterns"].__setitem__("env_key", "x"))
        self.fails_with(r"^STALE tests/contract/env\.json: not in --write form")

    # ---- guard scope

    def plant_seam(self, body, guard_text):
        """Appends body to util.pm and lists STORE_TEST_PLANTED with a guard on the first line that
        holds guard_text; returns (guard line, read line)."""
        rel = "plugin/helper/lib/util.pm"
        n0 = len(read(self.d, rel).split("\n"))
        self.append(rel, "\n" + body)
        lines = read(self.d, rel).split("\n")
        g = next(i for i in range(n0, len(lines) + 1) if guard_text in lines[i - 1])
        r = next(i for i in range(n0, len(lines) + 1) if "$ENV{STORE_TEST_PLANTED}" in lines[i - 1])
        self.edit_doc(lambda doc: doc["vars"].__setitem__("STORE_TEST_PLANTED", {
            "group": "store-seam", "meaning": "m", "from": ["tests"], "test_only": True,
            "seam": {"kind": "text", "form": "f", "effect": "e"},
            "guards": [{"site": "{}:{}".format(rel, r), "src": "{}:{}".format(rel, g), "anchor": guard_text}]}))
        code, out = run(["--write"], self.d)
        self.assertEqual(code, 0, out)
        return g, r

    def test_guard_block_holds_the_read(self):
        self.plant_seam("sub _p {\n    if (util::test_mode()) {\n        return $ENV{STORE_TEST_PLANTED};\n    }\n"
                        "    return;\n}\n", "test_mode()")
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 0, out)

    def test_guard_read_after_its_if_block(self):
        g, r = self.plant_seam("sub _p {\n    if (util::test_mode()) {\n        print \"x\\n\";\n    }\n"
                               "    return $ENV{STORE_TEST_PLANTED};\n}\n", "test_mode()")
        self.fails_with(r"^GUARD BAD STORE_TEST_PLANTED guard for plugin/helper/lib/util\.pm:{}: the read is outside the "
                        r"`if` block that line {} opens$".format(r, g),
                        r"^UNGUARDED STORE_TEST_PLANTED: the test-only read at plugin/helper/lib/util\.pm:{} ".format(r))

    def test_guard_read_in_the_else_branch(self):
        g, r = self.plant_seam("sub _p {\n    if (util::test_mode()) {\n        print \"x\\n\";\n    } else {\n"
                               "        return $ENV{STORE_TEST_PLANTED};\n    }\n}\n", "test_mode()")
        self.fails_with(r"^GUARD BAD STORE_TEST_PLANTED guard for \S+:{}: the read is outside the `if` block".format(r))

    def test_guard_negated(self):
        self.plant_seam("sub _p {\n    if (!util::test_mode()) {\n        return $ENV{STORE_TEST_PLANTED};\n    }\n}\n",
                        "test_mode()")
        self.fails_with(r"^GUARD BAD STORE_TEST_PLANTED guard for \S+: line \d+ has no positive test-mode test that holds "
                        r"alone \(outside quoted text, not negated, ")

    def test_guard_in_another_sub(self):
        self.plant_seam("sub _q {\n    return unless util::test_mode();\n}\nsub _p {\n"
                        "    return $ENV{STORE_TEST_PLANTED};\n}\n", "test_mode()")
        self.fails_with(r"^GUARD BAD STORE_TEST_PLANTED guard for \S+: the guard and the read are in different subs$")

    def test_guard_early_exit_in_a_closed_block(self):
        self.plant_seam("sub _p {\n    {\n        return unless util::test_mode();\n    }\n"
                        "    return $ENV{STORE_TEST_PLANTED};\n}\n", "test_mode()")
        self.fails_with(r"^GUARD BAD STORE_TEST_PLANTED guard for \S+: the read is outside the block where line \d+ "
                        r"leaves unless test mode$")

    def test_guard_test_only_in_a_string(self):
        # recorder.pl's die message names STORE_TEST_MODE=1; the test itself is `unless $TEST` (lines
        # matched as numbers, not pinned: the recorder grows)
        self.edit("src/recorder.pl", 'die "STORE_RECORD_DIR needs STORE_TEST_MODE=1 and a test stage (.store-test-stage)\\n" unless $TEST;',
                  'die "STORE_RECORD_DIR needs STORE_TEST_MODE=1 and a test stage (.store-test-stage)\\n" unless $WHERE;')
        self.fails_with(r"^GUARD BAD STORE_RECORD_BASE guard for src/recorder\.pl:\d+: line \d+ has no positive test-mode test",
                        r"^UNGUARDED STORE_RECORD_SKIP: the test-only read at src/recorder\.pl:\d+ ")

    def test_guard_on_an_alias_definition(self):
        self.edit_doc(lambda doc: doc["vars"]["STORE_TEST_PUBLISH_NOLINK"].__setitem__("guards", [
            {"site": "plugin/helper/lib/skills/publish.pm:657", "src": "plugin/helper/lib/skills/publish.pm:656",
             "anchor": "test_mode()"}]))
        self.fails_with(r"^GUARD BAD STORE_TEST_PUBLISH_NOLINK guard for plugin/helper/lib/skills/publish\.pm:657: line 656 "
                        r"defines a test-mode alias; use the alias on the read's line instead$")

    def test_alias_dropped_from_the_read_line(self):
        self.edit("plugin/helper/lib/skills/publish.pm", "if $tm && ($ENV{STORE_TEST_PUBLISH_FAIL}",
                  "if ($ENV{STORE_TEST_PUBLISH_FAIL}")
        self.fails_with(r"^UNGUARDED STORE_TEST_PUBLISH_FAIL: the test-only read at plugin/helper/lib/skills/publish\.pm:673 ")

    def test_perl_read_moved_out_of_its_if_block(self):
        # same line numbers: skills/util.pm:276 now closes its block, so the read on 277 is outside
        self.edit("plugin/helper/lib/skills/util.pm",
                  "    if (test_mode() && defined $ENV{STORE_TEST_NOW} && $ENV{STORE_TEST_NOW} ne '') {\n"
                  "        my $e = iso_to_epoch($ENV{STORE_TEST_NOW});\n        return $e if defined $e;\n    }\n",
                  "    if (test_mode() && defined $ENV{STORE_TEST_NOW} && $ENV{STORE_TEST_NOW} ne '') { }\n"
                  "        my $e = iso_to_epoch($ENV{STORE_TEST_NOW});\n        return $e if defined $e;\n    {\n")
        self.fails_with(r"^GUARD BAD STORE_TEST_NOW guard for plugin/helper/lib/skills/util\.pm:278: line 277 neither opens",
                        r"^UNGUARDED STORE_TEST_NOW: the test-only read at plugin/helper/lib/skills/util\.pm:278 ")

    def test_sh_read_moved_out_of_its_if(self):
        self.edit("src/launcher.tmpl", "  if [ \"$store_test\" = 1 ]; then\n    case ${STORE_RECORD_DIR-}",
                  "  if [ \"$store_test\" = 1 ]; then :; fi; if true; then\n    case ${STORE_RECORD_DIR-}")
        n = line_of("src/launcher.tmpl", "    case ${STORE_RECORD_DIR-} in /*)")
        self.fails_with(r"^GUARD BAD STORE_RECORD_DIR guard for src/launcher\.tmpl:%d: line %d closes the block it opens" % (n, n - 1),
                        r"^UNGUARDED STORE_RECORD_DIR: ")

    def test_sh_read_in_the_else_branch(self):
        self.edit("src/launcher.tmpl", "[ \"${STORE_TEST_UNAME+set}\" = set ]; then\n",
                  "[ \"${STORE_TEST_UNAME+set}\" = set ]; then :; else\n")
        n = line_of("src/launcher.tmpl", "store_u=$STORE_TEST_UNAME")
        self.fails_with(r"^GUARD BAD STORE_TEST_UNAME guard for src/launcher\.tmpl:%d: line %d's `if` reaches its "
                        r"`else`/`elif` on the same line$" % (n, n - 1))

    def test_sh_case_arm_not_test_mode(self):
        self.edit("src/launcher.tmpl", "      1:*) store_nf=$store_rec/raw/", "      *) store_nf=$store_rec/raw/")
        tag = line_of("src/launcher.tmpl", '"$STORE_RECORD_TAG" >"$store_nf"')
        fault = line_of("src/launcher.tmpl", "case ${STORE_RECORD_FAULT-} in")
        self.fails_with(r"^GUARD BAD STORE_RECORD_TAG guard for src/launcher\.tmpl:%d: the read's `case` arm \(\*\) is not a "
                        r"test-mode arm" % tag,
                        r"^GUARD BAD STORE_RECORD_FAULT guard for src/launcher\.tmpl:%d: the read's `case` arm \(\*\) is not a "
                        r"test-mode arm" % fault)

    # ---- the shim's test flag (PR #2 review finding 8: the guard trusts $store_test, so its setting is checked)

    TF_MARKER = ("store_test=\nif [ \"${STORE_TEST_MODE-}\" = 1 ] && [ -f \"$root/.store-test-stage\" ] &&\n"
                 "  [ ! -h \"$root/.store-test-stage\" ] && [ -O \"$root/.store-test-stage\" ] 2>/dev/null; then\n"
                 "  store_test=1\nfi\n")

    def line_in(self, needle):
        """line_of in the planted copy"""
        hits = [i for i, ln in enumerate(read(self.d, "src/launcher.tmpl").split("\n"), 1) if needle in ln]
        self.assertEqual(len(hits), 1, needle)
        return hits[0]

    def test_test_flag_block_is_as_pinned(self):
        """The planted cases below edit this text: the launcher must hold it as written"""
        self.assertIn(self.TF_MARKER, read(self.d, "src/launcher.tmpl"))

    def test_test_flag_unconditional_init(self):
        """The review's mutation: the first `store_test=` becomes `store_test=1`"""
        self.edit("src/launcher.tmpl", "store_test=\n", "store_test=1\n")
        n = self.line_in("  store_test=1")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl: 0 `store_test=` lines at column 1 ",
                        r"^TESTFLAG src/launcher\.tmpl: 2 `store_test=1` lines \(want one, under the marker check\): "
                        r"%d, %d$" % (n - 3, n))

    def test_test_flag_init_removed(self):
        self.edit("src/launcher.tmpl", "store_test=\nif [", "if [")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl: 0 `store_test=` lines at column 1 ")

    def test_test_flag_init_in_a_test_build_block(self):
        self.edit("src/launcher.tmpl", "store_test=\nif [", "# @test-build-begin\nstore_test=\n# @test-build-end\nif [")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:\d+: `store_test=` is inside a test-build block ")

    def test_test_flag_each_marker_check_removed(self):
        cuts = (
            ("if [ \"${STORE_TEST_MODE-}\" = 1 ] && [ -f", "if [ -f", "STORE_TEST_MODE is 1"),
            ("&& [ -f \"$root/.store-test-stage\" ] &&\n", "&&\n", "the marker is a regular file"),
            ("  [ ! -h \"$root/.store-test-stage\" ] && [ -O", "  [ -O", "the marker is not a link"),
            (" && [ -O \"$root/.store-test-stage\" ] 2>/dev/null; then", "; then", "this user owns the marker"),
        )
        for old, new, what in cuts:
            with self.subTest(what):
                self.setUp()
                self.edit("src/launcher.tmpl", old, new)
                g = self.line_in("  store_test=1") - 2
                self.fails_with(r"^TESTFLAG src/launcher\.tmpl:%d: the marker check lacks `.*` \(%s\)$" % (g, re.escape(what)))

    def test_test_flag_predicate_with_an_alternative(self):
        self.edit("src/launcher.tmpl", "2>/dev/null; then\n  store_test=1", "2>/dev/null || true; then\n  store_test=1")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:\d+: the marker check holds `\|\|`")

    def test_test_flag_predicate_negated_or_weakened(self):
        self.edit("src/launcher.tmpl", "[ -f \"$root/.store-test-stage\" ] &&\n", "! [ -f \"$root/.store-test-stage\" ] &&\n")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:\d+: the marker check holds `\|\|`, `\|`, `;`, a command "
                        r"substitution or a negation")
        self.setUp()
        self.edit("src/launcher.tmpl", "[ -f \"$root/.store-test-stage\" ]", "[ -e \"$root/.store-test-stage\" ]")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:\d+: the marker check lacks `.*` \(the marker is a regular file\)$",
                        r"^TESTFLAG src/launcher\.tmpl:\d+: the marker check holds `\[ -e .*`, which is none of its four tests$")

    def test_test_flag_predicate_quoted_command(self):
        """The second review's mutation: a quoted command word before a test (`'true' [ -f ... ]`
        runs true with the test as its arguments, so /bin/sh sets the flag with no marker). The
        tests are read with their quoted words kept, so such a part is none of the four tests."""
        for q in ("'true'", '"true"', "t'ru'e", "'tr''ue'"):
            with self.subTest(q):
                self.setUp()
                self.edit("src/launcher.tmpl", "[ -f \"$root/.store-test-stage\" ] &&\n",
                          q + " [ -f \"$root/.store-test-stage\" ] &&\n")
                self.edit("src/launcher.tmpl", "&& [ -O \"$root/.store-test-stage\" ] 2>/dev/null; then",
                          "&& " + q + " [ -O \"$root/.store-test-stage\" ] 2>/dev/null; then")
                g = self.line_in("  store_test=1") - 2
                self.fails_with(
                    r"^TESTFLAG src/launcher\.tmpl:%d: the marker check lacks `.*` \(the marker is a regular file\)$" % g,
                    r"^TESTFLAG src/launcher\.tmpl:%d: the marker check lacks `.*` \(this user owns the marker\)$" % g,
                    r"^TESTFLAG src/launcher\.tmpl:%d: the marker check holds `%s \[ -f .*`, which is none of its four "
                    r"tests$" % (g, re.escape(q)),
                    r"^TESTFLAG src/launcher\.tmpl:%d: the marker check holds `%s \[ -O .*`, which is none of its four "
                    r"tests$" % (g, re.escape(q)))

    def test_test_flag_predicate_quoted_word_inside_a_test(self):
        """Quoted words inside a test change what it tests: `[ -f "$root/..." '-o' 'x' ]` is the file
        test or a non-empty string, true without a marker. The test is compared as written, so it no
        longer matches its pattern."""
        self.edit("src/launcher.tmpl", "[ -f \"$root/.store-test-stage\" ] &&\n",
                  "[ -f \"$root/.store-test-stage\" '-o' 'x' ] &&\n")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:\d+: the marker check lacks `.*` \(the marker is a regular file\)$",
                        r"^TESTFLAG src/launcher\.tmpl:\d+: the marker check holds `\[ -f \"\$root/\.store-test-stage\" "
                        r"'-o' 'x' \]`, which is none of its four tests$")

    def test_test_flag_set_elsewhere(self):
        """A second way to set the flag: another assignment, an unset-and-import, a := default"""
        for old, new, rx in (
                ("store_sel=perl\n", "store_sel=perl\nstore_test=1\n", r"2 `store_test=1` lines"),
                ("store_sel=perl\n", "store_sel=perl\nstore_test=${STORE_TEST_MODE-}\n",
                 r"`store_test=\$\{STORE_TEST_MODE-\}` names store_test bare"),
                ("store_sel=perl\n", "store_sel=perl\nunset store_test\n", r"`unset store_test` names store_test bare"),
                ("store_sel=perl\n", "store_sel=perl\n: \"${store_test:=1}\"\n", r"`\$\{store_test:=1\}` can set or default"),
                ("[ \"$store_test\" = 1 ] || unset STORE_TEST_MODE", "[ \"${store_test:-1}\" = 1 ] || unset STORE_TEST_MODE",
                 r"`\$\{store_test:-1\}` can set or default")):
            with self.subTest(new):
                self.setUp()
                self.edit("src/launcher.tmpl", old, new)
                self.fails_with(r"^TESTFLAG src/launcher\.tmpl(?::\d+)?: " + rx)

    def test_test_flag_enabled_outside_its_block(self):
        """store_test=1 after the fi, or in a block that holds more"""
        self.edit("src/launcher.tmpl", "2>/dev/null; then\n  store_test=1\nfi\n", "2>/dev/null; then\n  :\nfi\nstore_test=1\n")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:\d+: `store_test=1` is not the then-part of a top-level `if`")
        self.setUp()
        self.edit("src/launcher.tmpl", "  store_test=1\nfi\n", "  store_test=1\n  :\nfi\n")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:\d+: `store_test=1` is not the last line of its `if` block")

    def test_test_flag_read_before_init(self):
        self.edit("src/launcher.tmpl", "store_test=\nif [", "[ \"$store_test\" = 1 ] && :\nstore_test=\nif [")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:\d+: store_test is read before it is set empty$")

    # the comment line just above `store_test=`, the blank line after the marker check's `fi` and
    # the comment line after that: the cases below put shell text there (no line moves)
    TF_ABOVE = ("# it can already set PATH; `set +x` closes PS4 after it, not its expansion for `set +x` itself.\n"
                "store_test=\n")
    TF_BELOW = "  store_test=1\nfi\n\n# store_bar <arg>...: status 0 for the status-line meter, `cache` with --bar\n"

    def init_line(self):
        lines = read(self.d, "src/launcher.tmpl").split("\n")
        self.assertEqual(lines.count("store_test="), 1)
        return lines.index("store_test=") + 1

    def test_test_flag_init_must_run_on_its_own(self):
        """The second review's mutation (a): the comment line above `store_test=` becomes `true ||`,
        so the reset never runs and an inherited store_test=1 stays (the check passed it). So does a
        line that makes the reset a part of another command or puts it out of the top level: `&&`, a
        pipe (a subshell runs it), a backslash, a `{ }` group, a `( )` subshell, a double-quoted
        string, a here-document, an `if`, a loop, a function body; and an `||` above a test-build
        block, which the shipped launcher leaves out (there the reset follows the `||`)"""
        n = self.init_line()
        cont = r"it continues the command on the line before \(an `&&`, `\|\|`, `\|` or `!` ends that line, or a " \
               r"backslash\)"
        cases = (
            ("true ||", None, cont),
            ("false &&", None, cont),
            (": |", None, cont),
            (": \\", None, cont),
            ("false && {", "}", r"it is inside a `\{ \}` group"),
            ("(", ")", r"it is inside a `\( \)` subshell"),
            # closed right after the reset: closed after the marker check, the quotes would hold its
            # `[ ! -h`, where ShLex refuses a `!` and ends the reading (round 6)
            (': "', '"', r"it starts inside a double-quoted string"),
            (": <<'X'", "X", r"it starts inside a here-document"),
            ("if false; then", "fi", r"it is inside an `if`"),
            ("while false; do", "done", r"it is inside a loop"),
            ("f() {", "}", r"it is inside a `\{ \}` group"),
        )
        for above, below, why in cases:
            with self.subTest(above):
                self.setUp()
                self.edit("src/launcher.tmpl", self.TF_ABOVE, above + "\nstore_test=\n")
                if above == ': "':
                    self.edit("src/launcher.tmpl", "store_test=\nif [", "store_test=\n" + below + "\nif [")
                elif below is not None:
                    self.edit("src/launcher.tmpl", self.TF_BELOW, "  store_test=1\nfi\n" + below + "\n# store_bar\n")
                self.fails_with(r"^TESTFLAG src/launcher\.tmpl:%d: `store_test=` is not a command of its own at the "
                                r"top level: %s$" % (n, why))
        self.setUp()
        self.edit("src/launcher.tmpl", self.TF_ABOVE, "true ||\n# @test-build-begin\n:\n# @test-build-end\nstore_test=\n")
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:%d: `store_test=` is not a command of its own at the top level "
                        r"in the shipped launcher: %s$" % (n + 3, cont))

    def test_test_flag_named_in_quoted_text(self):
        """The second review's mutation (b): a comment line becomes `readonly 'store_test=1'`, which
        sets the flag for good, while the text the check read had its single-quoted part blanked. So
        do an export, a declare and an eval of a quoted assignment (the first review's `eval`), a name
        split by quotes or a backslash, a `${store_test:=1}` in single quotes and a here-document's
        text (a here-document can be run)"""
        n = self.init_line() + 6
        for new, rx in (
                ("readonly 'store_test=1'", r"`readonly 'store_test=1'` names store_test in single quotes"),
                ("export 'store_test=1'", r"`export 'store_test=1'` names store_test in single quotes"),
                ("declare \"store_test=1\"", r"`declare \"store_test=1\"` names store_test in double quotes"),
                ("eval 'store_test=1'", r"`eval 'store_test=1'` names store_test in single quotes"),
                ("eval s'tore_test'=1", r"`eval s'tore_test'=1` names store_test in single quotes"),
                ("eval store\\_test=1", r"`eval store\\_test=1` names store_test bare"),
                ("eval ': ${store_test:=1}'", r"`\$\{store_test:=1\}` can set or default store_test"),
                (". /dev/stdin <<'X'\n: ; store_test=1\nX", r"`: ; store_test=1` names store_test in a here-document")):
            with self.subTest(new):
                self.setUp()
                self.edit("src/launcher.tmpl", self.TF_BELOW, "  store_test=1\nfi\n\n" + new + "\n")
                at = n + 1 if "\n" in new else n
                self.fails_with(r"^TESTFLAG src/launcher\.tmpl:%d: %s" % (at, rx))

    def test_test_flag_text_the_lexer_cannot_follow(self):
        """Shell text ShLex cannot follow (a `fi` with no `if`, a quote, `$(` or here-document left
        open): the check cannot tell where the flag's lines stand, so it fails (closed) at that line;
        a `$(` left open, at the first comment inside it (ShLex takes none there, round 5)"""
        n = self.init_line()
        for above, what in (("fi", r"`fi` with no `if` open"),
                            (": $(", r"a comment inside a `\$\(\.\.\.\)` \(bash 3\.2, .*\)"),
                            ("cat <<'X' &&", r"a here-document with no `X` line to end it")):
            with self.subTest(above):
                self.setUp()
                self.edit("src/launcher.tmpl", self.TF_ABOVE, above + "\nstore_test=\n")
                lines = read(self.d, "src/launcher.tmpl").split("\n")
                at = n - 1 if above != ": $(" else next(i for i in range(n, len(lines)) if lines[i].startswith("#")) + 1
                self.fails_with(r"^TESTFLAG src/launcher\.tmpl:%d: the shell text cannot be followed from here \(%s\), "
                                r"so the flag cannot be checked \(the shipped launcher\)$" % (at, what))

    def test_shlex_forms(self):
        """ShLex on small texts: a case item's `)` and a subshell's, a function, `$(( ))`, a quoted
        `#`, a backslash-newline between words, a <<- here-document, a `${` holding quotes"""
        lx = CE.ShLex(["f() {", "  case $1 in", "    a|'#'*) ( : ) ;;", "    (b) x=$((1 + (2)))", "    ;;",
                       "  esac", "}", "echo \"a #", "b\" x \\", "y", "cat <<-'E'", "\tbody", "\tE",
                       "z=${1#\"}\"}"])
        self.assertEqual(lx.errors, [])
        self.assertEqual([lx.starts[i] for i in range(1, 15)],
                         [("code", (), False), ("code", ("{",), False), ("code", ("{", "case"), False),
                          ("code", ("{", "case"), False), ("code", ("{", "case"), False), ("code", ("{", "case"), False),
                          ("code", ("{",), False), ("code", (), False), ('"', (), False), ("code", (), True),
                          ("code", (), False), ("heredoc", (), False), ("heredoc", (), False), ("code", (), False)])
        self.assertEqual(lx.comments, [])
        for text, what in ((["if x; then", "fi", "fi"], "`fi` with no `if` open"), (["a )"], "a `)` with nothing open to close"),
                           (["echo ${x"], "a `${` that is not closed"), (["case x y"], "a `case` with no `in`"),
                           (["do"], "`do` outside a loop"), (["echo a (x)"], "a `(` inside a command"),
                           ([": $(", ":"], "a `$(` that is not closed")):
            with self.subTest(text):
                self.assertEqual([w for _, w in CE.ShLex(text).errors], [what])

    def test_test_flag_lexer_reads_the_template(self):
        """ShLex on the launcher as it is: no error; the reset at the top level on its own, the
        marker check's second line continuing its first, the flag set in the `if`, a function's
        body in its `{`, a line in a `case` arm in a loop, a continued pipe in a command
        substitution, a single-quoted line, the recorder's here-document; each `store_test`
        outside the comments is the reset, the setting or a read"""
        with open(os.path.join(REPO, "src", "launcher.tmpl"), encoding="utf-8") as f:
            raw = f.read().split("\n")
        lx = CE.ShLex(raw)
        self.assertEqual(lx.errors, [])
        at = lambda needle: line_of("src/launcher.tmpl", needle)  # noqa: E731
        n = raw.index("store_test=") + 1
        self.assertEqual(lx.starts[n], ("code", (), False))
        self.assertEqual(lx.starts[n + 2], ("code", ("if",), True))
        self.assertEqual(lx.starts[n + 3], ("code", ("if",), False))
        self.assertEqual(lx.starts[at("[ \"${1-}\" = cache ] || return 1")], ("code", ("{",), False))
        self.assertEqual(lx.starts[at("    '') break ;;")], ("code", ("loop", "case"), False))
        self.assertEqual(lx.starts[at("LC_ALL=C sed -n 's/.*\"session_id\"")], ("$(", (), True))
        self.assertEqual(lx.starts[at("\"$root/helper/main.pl\" \"$root/scripts/${self##*/}\"")],
                         ("code", ("{", "if"), True))
        self.assertEqual(lx.starts[at("{{recorder}}")], ("heredoc", (), False))
        self.assertEqual(lx.starts[at("{{recorder}}") + 1], ("heredoc", (), False))
        self.assertEqual(lx.starts[at("{{recorder}}") + 2], ("code", (), False))
        self.assertEqual(CE.sh_test_flag(raw), [])

    def test_test_flag_constructs_in_both_launchers(self):
        """--check reads the template and the built launcher (plugin/scripts/<name>-store): the
        review's alias of `[` around the marker check fails in the template, its `printf -vstore_test
        1` in the built launcher (ShimConstructs has every construct)"""
        built = CE.built_launcher(self.d)
        self.edit("src/launcher.tmpl", "store_test=\nif [", "store_test=\nalias '['=true\nif [")
        self.edit(built, "  store_test=1\nfi\n", "  store_test=1\nfi\nprintf -vstore_test 1\n")
        n = self.line_in("alias '['=true")
        m = read(self.d, built).split("\n").index("printf -vstore_test 1") + 1
        self.fails_with(r"^TESTFLAG src/launcher\.tmpl:%d: `alias '\['=true`: `alias` defines an alias" % n,
                        r"^TESTFLAG %s:%d: `printf -vstore_test 1`: `printf` with an option" % (re.escape(built), m))
        self.setUp()
        os.remove(os.path.join(self.d, *built.split("/")))
        self.fails_with(r"^TESTFLAG %s: no built launcher \(tools/build makes it\)$" % re.escape(built))

    def test_arithmetic_names_are_reads(self):
        """A review: the scan did not see a bare name inside `$((...))`, so an environment variable read
        there was in no list. An upper-case one is now a read env.json must list (VAR MISSING), a
        lower-case one must be assigned (SH NAME), as for `$NAME`"""
        for text, rx in (("store_x=$((STORE_HOP_STEP + 0))", r"^VAR MISSING STORE_HOP_STEP: read at src/launcher\.tmpl:%d"),
                         ('[ "$((STORE_HOP_STEP))" = 0 ] || :', r"^VAR MISSING STORE_HOP_STEP: read at src/launcher\.tmpl:%d"),
                         ("store_x=$((store_y + 0))", r"^SH NAME src/launcher\.tmpl:%d: the template reads \$store_y and "
                                                      r"never assigns it")):
            with self.subTest(text):
                self.setUp()
                self.edit("src/launcher.tmpl", "store_sel=perl\n", "store_sel=perl\n" + text + "\n")
                self.fails_with(rx % self.line_in(text),
                                r"^TESTFLAG src/launcher\.tmpl:%d: `.*`: an arithmetic expansion that reads " % self.line_in(text))

    # ---- option keys whose env value is ignored

    def test_file_only_list_changed(self):
        self.edit("plugin/helper/lib/settings.pm", "relaunch_allow unattended_prod_reads queue_cmd restart_on_update);",
                  "relaunch_allow unattended_prod_reads queue_cmd restart_on_update stall_min);")
        self.fails_with(r"^OPTION ENV-IGNORED DIFFERS plugin/helper/lib/settings\.pm:200: %FILE_ONLY holds .*"
                        r"CLAUDE_PLUGIN_OPTION_STALL_MIN",
                        r"^OPTION ENV-FALLBACK CLAUDE_PLUGIN_OPTION_STALL_MIN: watch/ctx\.pm \(plugin/helper/lib/watch/ctx\.pm:51\) "
                        r"reads it from the environment",
                        r"^STALE tests/contract/env\.json")

    def test_fallback_list_changed(self):
        self.edit("plugin/helper/lib/watch/ctx.pm", "    log_dir                     => '',\n",
                  "    log_dir                     => '',\n    queue_cmd => '',\n")
        self.fails_with(r"^OPTION ENV-FALLBACK DIFFERS plugin/helper/lib/watch/ctx\.pm:51: %DEFAULTS holds ",
                        r"^OPTION ENV-FALLBACK CLAUDE_PLUGIN_OPTION_QUEUE_CMD: ")

    def test_file_only_list_gone(self):
        self.edit("plugin/helper/lib/settings.pm",
                  "our %NO_FLAG = map { $_ => 1 } qw(prod_patterns secret_extra_rules protected_branches prune_protected_roots);",
                  "our %NO_FLAG = (prod_patterns => 1, secret_extra_rules => 1, protected_branches => 1, prune_protected_roots => 1);")
        self.fails_with(r"^OPTION SOURCE GONE plugin/helper/lib/settings\.pm: no %NO_FLAG list found$")

    def test_direct_read_of_an_ignored_key(self):
        self.append("plugin/helper/lib/util.pm", "\nsub _p { return $ENV{CLAUDE_PLUGIN_OPTION_QUEUE_CMD} }\n")
        self.fails_with(r"^OPTION ENV-IGNORED READ CLAUDE_PLUGIN_OPTION_QUEUE_CMD: read at plugin/helper/lib/util\.pm:\d+, "
                        r"but settings\.pm takes it from the settings file only$")

    # ---- whole-environment filter names, readers

    def test_recorder_filter_gains_a_name(self):
        self.edit("src/recorder.pl", "|PATH|SHELL|USER|", "|PATH|SHELL|EDITOR|USER|")
        self.fails_with(r"^WHOLE-ENV FILTER src/recorder\.pl:\d+: the filter at src/recorder\.pl:\d+ names .*EDITOR")

    def test_filter_names_must_be_vars(self):
        self.edit_doc(lambda doc: doc["vars"].pop("CLAUDECODE"))
        self.fails_with(r"^WHOLE-ENV BAD src/recorder\.pl:\d+: names CLAUDECODE which is not in vars$")

    def test_reader_anchor_moved(self):
        self.edit_doc(lambda doc: doc["vars"]["HOME"]["readers"][0].__setitem__("anchor", "no such text"))
        self.fails_with(r"^ANCHOR MOVED HOME reader #1: \S+ does not hold 'no such text'$")


    # ---- planted guards, seams and implicit readers

    ARGS_RET = "    return $opt->{sid};\n"

    def in_args(self, code):
        """code on args.pm's `return $opt->{sid};` line (inside init_sid), no line moves."""
        self.edit("plugin/helper/lib/args.pm", self.ARGS_RET, "    " + code + " return $opt->{sid};\n")

    def test_guards_that_hold_outside_test_mode(self):
        """A guard with `||` beside the test, or a test compared with 0, lets the read run in production."""
        for rel, old, new, want in (
                ("plugin/helper/lib/util.pm", "    return unless test_mode();\n    my $f = $ENV{STORE_TEST_TRACE};",
                 "    return unless test_mode() || $step eq 'x';\n    my $f = $ENV{STORE_TEST_TRACE};",
                 r"^GUARD BAD STORE_TEST_TRACE guard for plugin/helper/lib/util\.pm:\d+: line \d+ has no positive test-mode test"),
                ("plugin/helper/lib/skills/jobs.pm",
                 "        if skills::util::test_mode() && ($ENV{STORE_TEST_TRANSCRIPT_MAX} // '') =~ /\\A[1-9][0-9]{0,9}\\z/;",
                 "        if skills::util::test_mode() || $max < 0;",
                 r"^UNGUARDED STORE_TEST_TRANSCRIPT_MAX: the test-only read at plugin/helper/lib/skills/jobs\.pm:\d+ "),
                ("plugin/helper/lib/util.pm",
                 "    if (test_mode() && defined $ENV{STORE_TEST_NOW} && $ENV{STORE_TEST_NOW} ne '') {\n        my $t = parse_iso",
                 "    if (test_mode() == 0) {\n        my $t = parse_iso",
                 r"^UNGUARDED STORE_TEST_NOW: the test-only read at plugin/helper/lib/util\.pm:\d+ "),
                ("plugin/helper/lib/identity.pm",
                 "    if (util::test_mode() && defined $ENV{STORE_TEST_CLAUDE_PID} && $ENV{STORE_TEST_CLAUDE_PID} =~ /^(\\d+):(.*)$/) {",
                 "    my $cp = $ENV{STORE_TEST_CLAUDE_PID} if util::test_mode() || $pid; if (defined $cp && $cp =~ /^(\\d+):(.*)$/) {",
                 r"^UNGUARDED STORE_TEST_CLAUDE_PID: the test-only read at plugin/helper/lib/identity\.pm:\d+ ")):
            with self.subTest(new=new):
                self.setUp()
                self.edit(rel, old, new)
                self.fails_with(want)

    def test_test_only_false_is_checked_too(self):
        self.edit_doc(lambda doc: doc["vars"]["STORE_RECORD_DIR"].update(test_only=False))
        self.fails_with(r"^TEST ONLY STORE_RECORD_DIR: test_only is false, but it has a seam; mark it test_only ")

    def test_seam_kind(self):
        self.edit_doc(lambda doc: doc["vars"]["STORE_TEST_NOW"]["seam"].update(kind="digits"))
        self.fails_with(r"^SEAM KIND STORE_TEST_NOW: seam kind is 'digits'; its reads take 'iso-time' ")

    def test_implicit_readers_in_other_spellings(self):
        for code, want in (("open(my $gfh, '-|', 'git', 'rev-parse', 'HEAD');", r"^IMPLICIT MISSING GIT_DIR: plugin/helper/lib/args\.pm:\d+ is a git child"),
                           ("system('git', 'status');", r"^IMPLICIT MISSING GIT_WORK_TREE: "),
                           ("my $gq = qx(git rev-parse HEAD);", r"^IMPLICIT MISSING GIT_CEILING_DIRECTORIES: "),
                           ("my $gitbin = util::which('git'); util::run([$gitbin, 'status'], timeout_ms => 1);",
                            r"^IMPLICIT MISSING GIT_DIR: "),
                           ("my $ta = POSIX::strftime(\"%a %d\", gmtime);", r"^IMPLICIT MISSING LC_TIME: "),
                           ("my $fmt = '%a %d'; my $ta = POSIX::strftime($fmt, gmtime);", r"^IMPLICIT MISSING LC_ALL: "),
                           ("my $tl = Time::Local::timelocal(0, 0, 0, 1, 0, 100);", r"^IMPLICIT MISSING TZ: "),
                           ("my @hh = glob('~/.config');", r"^READER MISSING HOME: the helper reads it at plugin/helper/lib/args\.pm:\d+"),
                           ("use Env qw(PLANTED_ENV); my $fv = $PLANTED_ENV;", r"^VAR MISSING PLANTED_ENV: ")):
            with self.subTest(code=code):
                self.setUp()
                self.in_args(code)
                self.fails_with(want)
        self.setUp()
        self.edit("plugin/hooks/lib/deps.ts", "        return await $.env.get('HOME')\n",
                  "        void $['env'].get('PLANTED_MOD'); return await $.env.get('HOME')\n")
        self.fails_with(r"^VAR MISSING PLANTED_MOD: read at plugin/hooks/lib/deps\.ts:\d+")

    def test_claude_pid_readers(self):
        self.edit_doc(lambda doc: doc["vars"]["STORE_TEST_CLAUDE_PID"].update(
            readers=[r for r in doc["vars"]["STORE_TEST_CLAUDE_PID"]["readers"] if "watch/ctx.pm" not in r["src"]]))
        self.fails_with(r"^READER MISSING STORE_TEST_CLAUDE_PID: the helper reads it at plugin/helper/lib/watch/ctx\.pm:267 ")


    # ---- implicit readers through children and locale calls, partly, dynamic names, printenv

    GITFACTS_TAIL = "    return $USABLE = 1;\n"

    def test_child_starts_read_path_and_the_locale(self):
        """A new runner call with a bare name in the caller's locale, use locale, setlocale and system of a bare
        name are derived; a deleted PATH entry is missed."""
        gf = "plugin/helper/lib/skills/gitfacts.pm"
        for code, want in (
                ("    my $planted = skills::util::run(['ps', '-o', 'lstart=', '-p', $$], 2000);\n",
                 (r"^IMPLICIT MISSING PATH: plugin/helper/lib/skills/gitfacts\.pm:\d+ is a child started by a name PATH",
                  r"^IMPLICIT MISSING LC_TIME: plugin/helper/lib/skills/gitfacts\.pm:\d+ is a child run in the caller's locale")),
                ("    use locale;\n", (r"^IMPLICIT MISSING LC_ALL: plugin/helper/lib/skills/gitfacts\.pm:\d+ ",)),
                ("    POSIX::setlocale(POSIX::LC_ALL(), '');\n", (r"^IMPLICIT MISSING LANG: plugin/helper/lib/skills/gitfacts\.pm:\d+ ",)),
                ("    system('hostname');\n", (r"^IMPLICIT MISSING PATH: plugin/helper/lib/skills/gitfacts\.pm:\d+ ",))):
            with self.subTest(code=code):
                self.setUp()
                self.edit(gf, self.GITFACTS_TAIL, code + self.GITFACTS_TAIL)
                self.fails_with(*want)
        self.setUp()
        self.edit_doc(lambda d: d["vars"]["PATH"].update(implicit=[x for x in d["vars"]["PATH"]["implicit"]
                                                                   if x.get("src") != "plugin/helper/lib/util.pm:657"]))
        self.fails_with(r"^IMPLICIT MISSING PATH: plugin/helper/lib/util\.pm:657 ")
        self.setUp()
        self.edit_doc(lambda d: d["vars"].pop("PERL_BADLANG"))
        self.fails_with(r"^VAR GONE PERL_BADLANG: in the implicit list")

    def test_partly_needs_a_read_outside_test_mode(self):
        """A "partly" variable whose every read test mode guards is test-only."""
        self.edit_doc(lambda d: d["vars"]["STORE_RECORD_DIR"].update(test_only="partly", test_mode="planted"))
        self.fails_with(r"^TEST ONLY STORE_RECORD_DIR: test_only is \"partly\", but every read ")

    def test_dynamic_names_against_the_loop(self):
        """A dynamic entry's names are the loop list its line sits in."""
        def drop(d):
            # the launcher's dynamic site whose loop names PERLIO (found by its names, not a pinned line)
            e = next(x for x in d["dynamic"] if x.get("src", "").startswith("src/launcher.tmpl:")
                     and "PERLIO" in (x.get("names") or []))
            e["names"] = [n for n in e["names"] if n != "PERLIO"]
        self.edit_doc(drop)
        self.fails_with(r"^DYNAMIC NAMES src/launcher\.tmpl:\d+: names .*, the loop it sits in \(src/launcher\.tmpl:\d+\) takes ")

    def test_shim_printenv_and_whole_environment(self):
        """A `printenv NAME` is a read; env, printenv, export -p and set alone are whole-environment sites."""
        self.edit("src/launcher.tmpl", "store_sel=perl\n", "store_sel=perl\nstore_x=$(printenv FOO_NEW_VAR)\n")
        self.fails_with(r"^VAR MISSING FOO_NEW_VAR: read at src/launcher\.tmpl:\d+")
        self.setUp()
        self.edit("src/launcher.tmpl", "store_sel=perl\n", "store_sel=perl\nstore_x=$(env | grep '^STORE_')\n")
        self.fails_with(r"^WHOLE-ENV UNRESOLVED src/launcher\.tmpl:\d+: ")

    # ---- one child-start matcher for PATH, GIT_* and the locale

    def test_every_child_start_is_a_locale_path_and_git_site(self):
        cl = "plugin/helper/cmd/claim.pl"
        anchor = "    my $sid = args::init_sid($opt);\n"
        cases = (("system('ls');", ("PATH", "LC_ALL")),
                 ("open(my $p, 'ls |');", ("PATH", "LC_ALL")),
                 ("my $x = readpipe('ls');", ("PATH", "LANG")),
                 ("exec { 'ls' } 'ls';", ("PATH", "LC_TIME")),
                 ("IPC::Open3::open3(my $i, my $o, undef, 'git', 'status');", ("GIT_DIR", "PATH", "LC_ALL")),
                 ("my $x = util::run(['/usr/bin/env', 'git', 'status'], timeout_ms => 10);", ("GIT_DIR", "PATH", "LC_ALL")))
        for code, names in cases:
            with self.subTest(code=code):
                self.setUp()
                self.edit(cl, anchor, anchor + "    " + code + "\n")
                self.fails_with(*[r"^IMPLICIT MISSING {}: plugin/helper/cmd/claim\.pl:\d+ ".format(n) for n in names])

    def test_time_zone_and_temp_folder_reads(self):
        cl = "plugin/helper/cmd/claim.pl"
        anchor = "    my $sid = args::init_sid($opt);\n"
        for code, name in (("POSIX::tzset();", "TZ"), ("my @z = POSIX::tzname();", "TZ"),
                           ("my $d = File::Temp::tempdir();", "TMPDIR"), ("my $t = File::Spec->tmpdir;", "TMPDIR")):
            with self.subTest(code=code):
                self.setUp()
                self.edit(cl, anchor, anchor + "    " + code + "\n")
                self.fails_with(r"^IMPLICIT MISSING {}: plugin/helper/cmd/claim\.pl:\d+ ".format(name))

    def test_shim_perl_e_awk_and_mod_runtime_forms(self):
        self.edit("src/launcher.tmpl", "store_sel=perl\n", "store_sel=perl\nstore_x=$(perl -e 'print $ENV{FOO_NEW_VAR}')\n")
        self.fails_with(r"^VAR MISSING FOO_NEW_VAR: read at src/launcher\.tmpl:\d+")
        self.setUp()
        self.edit("src/launcher.tmpl", "store_sel=perl\n", "store_sel=perl\nstore_x=$(awk 'BEGIN { print ENVIRON[\"FOO_NEW_VAR\"] }')\n")
        self.fails_with(r"^VAR MISSING FOO_NEW_VAR: read at src/launcher\.tmpl:\d+")
        for code in ("const v = Bun.env.FOO;", "const v = Deno['env'].get('FOO');", "const v = Reflect.get(Deno, 'env');"):
            with self.subTest(code=code):
                self.setUp()
                self.append("plugin/hooks/lib/nonce.ts", "\n" + code + "\n")
                self.fails_with(r"^DYNAMIC UNRESOLVED plugin/hooks/lib/nonce\.ts:\d+")

class ShimConstructs(unittest.TestCase):
    """PR #2 review finding 8, round 4: the shim's test flag holds only when nothing else in the
    launcher can assign it or redefine what its marker check runs. The review's mutations (an alias
    of `[` around the marker check, then unaliased; bash's `printf -vstore_test 1`) passed the check.
    Now every construct that can assign or redefine without a plain `name=` is refused wherever it
    stands, unless an allowed line (SH_ALLOWED) holds it as written; and every line that names
    store_test is one of the known ones (TEST_FLAG_LINES). Each mutation below is read by
    sh_test_flag as the check reads the template (both build forms), and fails."""

    FI = "  store_test=1\nfi\n"

    @classmethod
    def setUpClass(cls):
        with open(os.path.join(REPO, "src", "launcher.tmpl"), encoding="utf-8") as f:
            cls.raw = f.read()
        cls.fi = cls.raw.split("\n").index("  store_test=1") + 2

    def problems(self, *edits):
        t = self.raw
        for old, new in edits:
            self.assertIn(old, t)
            t = t.replace(old, new, 1)
        return CE.sh_test_flag(t.split("\n"))

    def refused(self, edits, *rxs):
        out = self.problems(*edits)
        for rx in rxs:
            self.assertTrue(any(re.search(rx, p) for p in out), "{!r} not in {}".format(rx, "\n".join(out)))
        return out

    def after_fi(self, text, *rxs):
        """`text` on the lines after the marker check's `fi`; each rx is looked for in a TESTFLAG
        line at the first of them"""
        at = r"^TESTFLAG src/launcher\.tmpl:%d: " % (self.fi + 1)
        return self.refused([(self.FI, self.FI + text + "\n")], *[at + rx for rx in rxs])

    def test_the_launcher_passes(self):
        self.assertEqual(CE.sh_test_flag(self.raw.split("\n")), [])

    def test_alias_around_the_marker_check(self):
        """The review's mutation: `alias '['=true` before the marker check makes each of its tests
        `true` (dash and /bin/sh expand aliases in a script), and `unalias '['` after it hides that"""
        out = self.refused([("store_test=\nif [", "store_test=\nalias '['=true\nif ["),
                            (self.FI, self.FI + "unalias '['\n")],
                           r"^TESTFLAG src/launcher\.tmpl:%d: `alias '\['=true`: `alias` defines an alias" % (self.fi - 3),
                           r"^TESTFLAG src/launcher\.tmpl:%d: `unalias '\['`: `unalias` removes an alias" % (self.fi + 2))
        self.assertTrue(out)
        for text in ("\\alias x=y", "command alias x=y", "builtin alias x=y", "unalias -a", "a''lias x=y"):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: `(?:un)?alias` (?:defines|removes) an alias")

    def test_printf_v_in_any_spacing(self):
        """The review's mutation `printf -vstore_test 1` (bash's printf -v assigns; /bin/sh on macOS is
        bash): the name glued to the option hid it from the name check. Any option word of printf,
        and a first word the shell builds (an option could come out of it), is refused"""
        self.after_fi("printf -vstore_test 1", r"`printf -vstore_test 1`: `printf` with an option",
                      r"`printf -vstore_test 1` names store_test and is none of the known store_test lines")
        for text in ("printf -v store_x 1", "printf  -v   store_x  1", "printf '-v' store_x 1", 'printf -"v"store_x 1',
                     "printf -- -v x", "builtin printf -vstore_x 1", "command printf -v store_x 1",
                     'printf "$store_f" store_x 1', "store_x= printf -vstore_x 1"):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: `printf` with an option or a first word the shell builds")

    def test_eval_source_enable_let(self):
        for text, what in (('eval "$store_x"', r"`eval` runs text as code"), ("\\eval :", r"`eval` runs text as code"),
                           ("e''val :", r"`eval` runs text as code"), ("command eval :", r"`eval` runs text as code"),
                           ('. "$root/x.sh"', r"`\.` runs a file's text"), (". ./x", r"`\.` runs a file's text"),
                           ("source /dev/stdin </dev/null", r"`source` runs a file's text"),
                           ("enable -n test", r"`enable` turns a builtin off or on"),
                           ("let store_x=1", r"`let` assigns by arithmetic"),
                           ("[[ $store_x -eq 1 ]]", r"`\[\[` evaluates arithmetic")):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: " + what)

    def test_read_and_getopts_into_store_names(self):
        for text in ("read -r store_x </dev/null", 'read -r "$store_v" </dev/null', "getopts ab store_o",
                     'getopts ab "$store_v"', "IFS= read -r -a store_a </dev/null"):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: `(?:read|getopts)` into a store_\* name, a name the shell builds or an "
                                    r"arithmetic name")

    def test_declarations(self):
        for text, cmd in (("declare -i store_x", "declare"), ("typeset -n store_r=store_x", "typeset"),
                          ("local -n store_r", "local"), ('export "$store_v=1"', "export"),
                          ('readonly "$store_v"', "readonly"), ("export store_test", "export"),
                          ("declare store_test=1", "declare"), ("local store_test", "local")):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: `%s` with an option, a name the shell builds or store_test" % cmd)

    def test_functions_that_stand_in_for_builtins(self):
        for text, name in (("test() { return 0; }", "test"), ("true() { :; }", "true"), ("store() { :; }", "store")):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: defines the function `%s`; the launcher's own are store_\*" % name)
        # `[()` and the `function` keyword: the lexer cannot follow them (fails closed)
        for text in ("[() { return 0; }", "function test { return 0; }", "function test() { return 0; }"):
            with self.subTest(text):
                self.refused([(self.FI, self.FI + text + "\n")], r"^TESTFLAG src/launcher\.tmpl:\d+: ")

    def test_command_names_built_at_run_time(self):
        for text in ('store_x=eval; "$store_x" :', "$(printf eval) :", "`printf eval` :", "$store_x :"):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: a command name the shell builds at run time")
        self.after_fi("[e]val :", r"`\[e\]val :`: a command name with a glob pattern")

    def test_arrays_and_arithmetic(self):
        for text, what in (("BASH_ALIASES[x]=true", r"assigns an array element"),
                           (": $((store_x = 1))", r"an arithmetic expansion that assigns"),
                           (": $((store_x += 1))", r"an arithmetic expansion that assigns"),
                           (": $((store_x++))", r"an arithmetic expansion that assigns"),
                           ("((store_x = 1))", r"`\(\(` assigns by arithmetic"),
                           (": $[store_x=1]", r"`\$\[` arithmetic"),
                           (": $(( $1 + 1 ))", r"an arithmetic expansion that reads text other than names, numbers"),
                           (": ${store_x[0]}", r"an array element"),
                           (": ${store_x:1}", r"a substring \(its offset is arithmetic\)"),
                           ("n=$store_x", r"`n` is read in arithmetic \(bash evaluates its value, which can assign\) "
                                          r"and gets a value that is not a number"),
                           (": ${n:=$store_x}", r"`n` is read in arithmetic"),
                           ("for n in $store_x; do :; done", r"`n` is read in arithmetic"),
                           (": <<X\n${store_x=1}\nX", r"a here-document whose delimiter is not quoted")):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: " + what)

    def test_other_builtins_that_assign_or_run_text(self):
        """The rest of the class: bash builtins that assign the name they are given, and values the
        shell expands as code later"""
        for text, what in (("mapfile -t store_x </dev/null", r"`mapfile` assigns the array it names"),
                           ('readarray "$store_v" </dev/null', r"`readarray` assigns the array it names"),
                           ("compgen -V store_x -W x", r"`compgen` assigns the array -V names"),
                           ("coproc cat </dev/null", r"`coproc` assigns the array it names"),
                           ("select store_x in a b", r"`select` assigns the name it loops over"),
                           ("bind -x x", r"`bind` runs text as code"), ("fc -s", r"`fc` runs history text as code"),
                           ('wait -p "$store_v" "$store_s"', r"`wait` with an option"),
                           ("PS4='$(( $store_v = 1 ))'", r"assigns PS4, whose value the shell expands as code"),
                           ("export PS4=x", r"assigns PS4, whose value the shell expands as code"),
                           (': "${store_x@P}"', r"a `\$\{x@\.\.\.\}` transformation")):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: " + what)
        # the compound forms ShLex cannot follow fail closed
        for text, what in (("coproc store_x { :; }", r"`\}` with no `\{` open"),
                           ("select store_x in a; do break; done", r"`do` outside a loop")):
            with self.subTest(text):
                self.after_fi(text, r"the shell text cannot be followed from here \(%s\)" % what)

    def test_a_backslash_newline_stands_between_words_after_a_blank(self):
        """sh joins the lines at a backslash-newline before it reads the text (outside single
        quotes), so `ali\\` and `as` on the next line are `alias`, and round 5's `$\\`, newline,
        `{x:n}` is `${x:n}` (a substring, whose offset is arithmetic) and `"$\\`, newline, `((n))"`
        an arithmetic expansion, where ShLex read on from the backslash and saw neither. ShLex takes
        a backslash-newline only between words after a blank (the launcher's three); elsewhere, in a
        word, quotes, `${...}`, `$((...))` or backquotes, after an operator or at a line's start, the
        reading ends there"""
        what = r"a backslash-newline that does not stand between words after a blank"
        for text in ("ali\\\nas x=y", "e\\\nval :", "n\\\n=$store_x", "BASH_ALI\\\nASES[x]=true",
                     ': "$\\\n((store_c))"', ": $\\\n{store_x:store_c}", ': "$\\\n{store_x:store_c}"',
                     ": $\\\n{!store_r}", ": $(\\\n(store_c))", ': "$\\\n(alias x=y)"', ": $\\\n'\\''",
                     ': "a \\\nb"', ": ${store_x#a \\\nb}", ": $((1 +\\\n2))", ": `a \\\nb`", ":;\\\n:", ": &&\\\n:",
                     "\\\n:", ": <\\\n<x"):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1, what)
        for text in (": \\\nx", ":  a\t\\\n  b", ": 'a\\\nb'", ": && \\\n:"):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])

    def test_inside_a_command_substitution(self):
        """bash 3.2 (/bin/sh on macOS) finds the end of a `$(...)` by counting parentheses: a `)` in
        a here-document's body or a `case` pattern ends it there, and so does one in a comment whose
        `#` follows an operator (`$(:;# )`: bash 3.2 takes `#` for a comment only after a blank); what
        follows is read as commands of this shell, where ShLex and dash read the body, pattern or
        comment. bash 3.2 prints the substitution's text as written, so a text laid out as it prints
        reads the same twice. Inside a `$(...)` a here-document, a comment and a `case` are refused"""
        self.cannot_follow([("store_test=\nif [", "store_x=$(cat <<'E'\n) && alias '['=true && ( cat  <<'E'\nE\n )\n"
                                                  "store_test=\nif [")], self.fi - 4,
                           r"a here-document inside a `\$\(\.\.\.\)`")
        for text, what in (("store_x=$(cat <<'E'\n)\nE\n)", r"a here-document inside a `\$\(\.\.\.\)`"),
                           ("store_x=$(: <<-'E'\nE\n)", r"a here-document inside a `\$\(\.\.\.\)`"),
                           ("store_x=$(: # )\n)", r"a comment inside a `\$\(\.\.\.\)`"),
                           ("store_x=$(:;# )\n)", r"a comment inside a `\$\(\.\.\.\)`"),
                           ('store_x="$(: # )\n)"', r"a comment inside a `\$\(\.\.\.\)`"),
                           ("store_x=${store_y-$(: # x\n)}", r"a comment inside a `\$\(\.\.\.\)`"),
                           ("store_x=$(case a in a) : ;; esac)", r"a `case` inside a `\$\(\.\.\.\)`"),
                           ("store_x=$(case a in (a) : ;; esac)", r"a `case` inside a `\$\(\.\.\.\)`")):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1, what)
        for text in ("store_x=$(echo a#b)", "store_x=$(echo $#)", "store_x=$(echo 'case' \"#\")",
                     "store_x=$( (cd /) )", ": <<'E'\n$(\nE"):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])

    def test_here_document_delimiters(self):
        """The shells take a here-document's delimiter after their quote removal (`\\\\E` is `\\E`,
        `'E\\'` is `E\\`), where ShLex took every quote character and backslash out (`E`), so the
        lines up to an `E` line were a body to ShLex and commands to sh. A delimiter is one
        single-quoted name (the launcher's `'STORE_RECORDER'`) or a plain word (refused below as not
        quoted: its body is expanded)"""
        what = r"a here-document's delimiter spelled otherwise than one single-quoted name"
        self.cannot_follow([("store_test=\nif [", "cat <<\\\\E >/dev/null\n\\E\nalias '['=true\nE\nstore_test=\nif [")],
                           self.fi - 4, what)
        for text in ("cat <<'\\E'\n\\E", "cat <<\\E\nE", 'cat <<"E"\nE', "cat <<E''\nE", "cat <<'E'x\nEx",
                     "cat <<'E F'\nE F", "cat <<-''\n"):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1, what)
        for text in ("cat <<'E'\nE", "cat <<-'E_1'\n\tx\n\tE_1"):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])
        self.after_fi("cat <<E\nE", r"`.*`: a here-document whose delimiter is not quoted")

    def test_a_descriptor_redirection_assigns(self):
        """bash's `{name}>file` puts the new descriptor's number in name"""
        for text in ("exec {store_x}>/dev/null", "{store_x}</dev/null :", ": {n}>&2"):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: a `\{name\}` redirection \(bash assigns the descriptor's number to the name\)")

    def test_trap_actions_are_read_as_code(self):
        self.after_fi("trap 'eval \"$store_x\"' EXIT", r"`.*`: in its trap action: `eval` runs text as code")
        self.after_fi("trap 'alias x=y' EXIT", r"`.*`: in its trap action: `alias` defines an alias")
        self.after_fi('trap "$store_x" EXIT', r"`.*`: a trap action that is not one single-quoted text")

    def test_every_store_test_line_is_a_known_one(self):
        for text in (": store_test", "store_tests=1", '[ "$store_test" = 1 ] || store_x=1', ": s'tore_te'st"):
            with self.subTest(text):
                self.after_fi(text, r"`.*` names store_test and is none of the known store_test lines")

    def test_allowed_lines_stand_once_and_in_their_place(self):
        line = '  [ $# -lt 3 ] || eval "store_arch=\\${$#}"\n'
        self.assertIn(line, self.raw)
        out = self.after_fi(line.strip(), r"`.*` is an allowed line \(SH_ALLOWED\) that stands more than once")
        self.assertTrue(out)
        # the recorder's stash loop with another word: its evals are no longer the allowed ones
        loop = "for store_v in PERL5OPT PERL5LIB PERLLIB PERL5DB PERL_UNICODE PERLIO; do"
        self.refused([(loop, loop.replace("PERLIO;", "PERLIO \"$store_x\";"))],
                     r"^TESTFLAG src/launcher\.tmpl:\d+: `eval \"store_set=.*`: `eval` runs text as code",
                     r"^TESTFLAG src/launcher\.tmpl:\d+: `eval \"STORE_RECORD_KEEP_.*`: `eval` runs text as code")

    def test_the_built_launcher_is_read_too(self):
        """plugin/scripts/<name>-store, as tools/build made it, passes; the review's mutations planted in
        it fail with its own path"""
        rel = CE.built_launcher(REPO)
        self.assertEqual(rel, "plugin/scripts/{}-store".format(BRAND))
        with open(os.path.join(REPO, *rel.split("/")), encoding="utf-8") as f:
            built = f.read()
        self.assertEqual(CE.sh_test_flag(built.split("\n"), rel), [])
        fi = built.split("\n").index("  store_test=1") + 2
        for text in ("printf -vstore_test 1", "alias '['=true", "{alias,} [=true", '{export,} "$store_a$store_b=1"',
                     "time ! alias [=true", "read -astore_x", "getopts -- ab store_o -a",
                     "store_x=$((STORE_HOP_STEP + 0))", '[ -v "root[$store_x]" ]'):
            with self.subTest(text):
                out = CE.sh_test_flag(built.replace(self.FI, self.FI + text + "\n", 1).split("\n"), rel)
                self.assertTrue(any(p.startswith("TESTFLAG {}:{}: ".format(rel, fi + 1)) for p in out), out)

    # The reviews of the fix above: five more ways in, each a class the check now refuses as a class
    # (only the launcher's own commands, each in the forms its rule takes; no brace expansion; no
    # arithmetic that reads a name but SH_ALLOWED's), not as a spelling.

    def test_brace_expansion_makes_a_command(self):
        """bash's brace expansion makes `{export,}` the command export and `{alias,}` alias (macOS
        /bin/sh is bash: store_test=1 with no marker); the check read them as unknown words"""
        self.after_fi('store_a=store_ store_b=test; {export,} "$store_a$store_b=1"',
                      r"`.*`: a word with a brace expansion \(bash makes several words of it",
                      r"`.*`: `\{export,\}` is none of the commands the launcher runs")
        self.refused([("store_test=\nif [", "store_test=\n{alias,} [=true\nif ["), (self.FI, self.FI + "{unalias,} [\n")],
                     r"^TESTFLAG src/launcher\.tmpl:%d: `\{alias,\} \[=true`: a word with a brace expansion" % (self.fi - 3),
                     r"^TESTFLAG src/launcher\.tmpl:%d: `\{unalias,\} \[`: a word with a brace expansion" % (self.fi + 2))
        for text in ("{printf,} -v x 1", "{read,} store_x", "set -- {1..3}", "echo x{a,b}", "store_x={a,b} :",
                     '[ "$store_x" = {a,b} ]'):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: a word with a brace expansion")

    def test_brace_expansion_reading(self):
        """sh_brace: an unquoted `{` with an unquoted `,` or `..` before its `}`; quoted text,
        `${...}`, `$(...)` and a backslash are skipped, and the template's `{{plugin}}` is none"""
        for w in ("{a,b}", "{export,}", "x{1..3}", "{a,{b,c}}", "'q'{a,b}", "{,}"):
            with self.subTest(w):
                self.assertTrue(CE.sh_brace(w))
        for w in ("{{plugin}}", "$root/{{native_manifest}}", "'{a,b}'", '"{a,b}"', "\\{a,b}", "${x:-a,b}", "${x%%,*}",
                  "$(printf '%s,%s' a b)", "{name}", "a,b", "{", "}", "x..y"):
            with self.subTest(w):
                self.assertFalse(CE.sh_brace(w))

    def test_arithmetic_reads_only_allowed_names(self):
        """A name read in arithmetic is evaluated by bash (STORE_HOP_STEP='store_test=1' assigns),
        and one the launcher never set comes from the environment: arithmetic that reads a name is
        refused but SH_ALLOWED's three, each right after the lines that give its name a number, as
        commands of their own"""
        for text, names in (("store_x=$((STORE_HOP_STEP + 0))", "`STORE_HOP_STEP`"),
                            ("store_x=$((store_y + 0))", "`store_y`"),
                            ('[ "$((STORE_HOP_STEP))" = 0 ] || :', "`STORE_HOP_STEP`"),
                            ("store_x=$(( $store_y + ${store_z} ))", "`store_y`, `store_z`"),
                            ("store_hops=$((store_hops + 1))", "`store_hops`")):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: an arithmetic expansion that reads %s \(bash evaluates" % re.escape(names))
        self.assertEqual(self.problems((self.FI, self.FI + "store_x=$((1 + 2 * $#))\n")), [])
        # the allowed ones lose their place: a line before them changed, or made conditional
        for edits in ([("store_hops=0\n", "store_hops=00\n")],
                      [("store_hops=0\n", "false && \\\nstore_hops=0\n")],
                      [("store_hops=0\n", ": <<'X'\nstore_hops=0\nX\n")],
                      [("      e=$t n=0\n", "      e=$t n=0 store_y=1\n")],
                      [("              n=0\n", "              [ -n \"$d\" ] ||\n              n=0\n")]):
            with self.subTest(edits):
                self.refused(edits, r"^TESTFLAG src/launcher\.tmpl:\d+: `.*`: an arithmetic expansion that reads "
                                    r"`(?:store_hops|n)`")

    def test_test_v_and_operators_the_shell_builds(self):
        """bash's `test -v 'a[sub]'` evaluates the subscript (it can assign), and a word the shell
        builds can carry `-v` into an operator's place; a built word stands only beside an operator
        that takes it"""
        for text in ('store_x=store_; store_y=test=1; [ -v "root[$store_x$store_y]" ]', "test -v x", "[ '-v' x ]",
                     "[ -R x ]"):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: `-[vR]` in a test \(bash evaluates the array subscript")
        for text in ('[ "$store_x" "$store_y" ]', '[ "$store_x" ]', '[ ! "$store_x" "$store_y" ]',
                     '[ -n x -a "$store_x" "$store_y" = y ]', '[ "$store_x" -a "$store_y" ]',
                     '[ \\( "$store_x" \\) ]'):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: a test word the shell builds where an operator can stand")
        for text in ('[ "$store_x" = "$store_y" ]', '[ -n "$store_x" ]', '[ $# -lt 3 ]', '[ ! -f "$store_x" ]',
                     '[ "$store_x" -eq 1 ] && [ "${store_y%%+*}" != "$store_x" ]'):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])

    def test_prefixes_and_commands_the_launcher_does_not_run(self):
        """The second review's mutations: `time ! alias` (time took as a prefix, then `!` read as the
        command name), `getopts -- ab store_o -a` and `read -astore_x` (options the name checks did not
        follow). A command is one of SH_COMMANDS in the forms its rule takes, or the launcher's own
        store_* function, or SH_ALLOWED holds it; of the prefixes only `command -v <name>`"""
        self.refused([("store_test=\nif [", "store_test=\ntime ! alias [=true\nif ["),
                      (self.FI, self.FI + "time ! unalias [\n")],
                     r"^TESTFLAG src/launcher\.tmpl:%d: `time ! alias \[=true`: a command run through `time`, `!`" % (self.fi - 3),
                     r"^TESTFLAG src/launcher\.tmpl:%d: `time ! alias \[=true`: `alias` defines an alias" % (self.fi - 3),
                     r"^TESTFLAG src/launcher\.tmpl:%d: `time ! unalias \[`: `unalias` removes an alias" % (self.fi + 2))
        for text, name in (("getopts -- ab store_o -a", "getopts"), ("read -astore_x", "read"), ("read -r x", "read"),
                           ("declare x=1", "declare"), ("local x", "local"), ("readonly x", "readonly"),
                           ("typeset x", "typeset"), ("hash -p /bin/true x", "hash"), ("type x", "type"),
                           ("ulimit -n 1", "ulimit"), ("env x=1 true", "env"), ("true", "true")):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: `%s` is none of the commands the launcher runs \(SH_COMMANDS" % name)
        for text, pre in (("time -p echo x", r"`time -p`"), ("builtin echo x", r"`builtin`"),
                          ("command echo x", r"`command`"), ("command -v x y", r"`command -v`"),
                          ("command -V x", r"`command -V`"), ("command -p -v x", r"`command -p -v`")):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: a command run through %s \(of these forms only `command -v <name>`" % pre)
        for text, what in (("set -k", r"`set` with `-k`"), ("set -o posix", r"`set` with `-o`"),
                           ("set '-f'", r"`set` with `-f`"), ("set -x", r"`set` with `-x`"),
                           ("unset -f store_bar", r"`unset` with an option"),
                           ('unset "$store_v"', r"`unset` with an option")):
            with self.subTest(text):
                self.after_fi(text, r"`.*`: " + what)
        for text in ("command -v perl >/dev/null", 'command -v "$store_x" >/dev/null', "store_bar x", "set -- a b",
                     "set -f", "set +x", "unset STORE_X", "echo x", ": x"):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])

    def test_tracing_goes_off_first(self):
        """Round 4: with SHELLOPTS=xtrace and PS4='$((store_test=1))' in the environment, /bin/sh and
        bash expanded PS4 before each traced command, after `store_test=` too, and turned test mode on
        with no marker. The launcher's first command is `set +x`, a line of its own at the top level;
        without it, after another command, or not on a line of its own, the check fails"""
        first = "\nset +x\n"
        self.assertIn(first, self.raw)
        at = r"^TESTFLAG src/launcher\.tmpl:%d: the launcher's first command is `%s`, not `set \+x`"
        k = self.raw.split("\n").index("set +x") + 1
        nxt = self.raw.split("\n")[k]
        self.assertTrue(nxt.startswith("# "), nxt)
        # Without `set +x`, the first command is the next line that is neither blank nor a comment
        # (the rulings-off switch's `if` since the merge of main's rulings, before that the
        # routing table); the edit keeps the line count, so its number is the same.
        lines = self.raw.split("\n")
        then = next(i for i in range(k, len(lines)) if lines[i].strip() and not lines[i].lstrip().startswith("#"))
        for edits, line, text in (([(first, "\n\n")], then + 1, re.escape(lines[then])),
                                  ([(first, "\n:\nset +x\n")], k, ":"),
                                  ([(first, "\nset +x; :\n")], k, "set \\+x; :"),
                                  ([(first, "\nif :; then set +x; fi\n")], k, "if :; then set \\+x; fi"),
                                  ([(first, "\n: && set +x\n")], k, ": && set \\+x")):
            with self.subTest(edits):
                self.refused(edits, at % (line, text))

    # Round 4: four places where ShLex read the text otherwise than sh and bash do, so an alias of
    # `[` around the marker check passed the whole --check; each now fails closed where it starts.
    # The same four through main --check, and the shell cross-check that ends the class: ShellXcheck.

    def cannot_follow(self, edits, line, what):
        return self.refused(edits, r"^TESTFLAG src/launcher\.tmpl:%d: the shell text cannot be followed from here \(%s"
                            % (line, what))

    def test_here_string(self):
        """bash's here-string `<<<`: ShLex read `<<` and `<`, took the next word for a here-document's
        delimiter, and a `>file` after it cleared the pending redirection, so the lines up to `X`
        were a body to ShLex and commands to bash. `<<<` is refused (the launcher uses none), and so
        is an operator right after a here-document's or a redirection's operator, before its word"""
        init = self.fi - 4
        self.cannot_follow([("store_test=\nif [", "cat<<<'X' >/dev/null\nalias '['=true\nX\nstore_test=\nif ["),
                            (self.FI, self.FI + "cat<<<'Y' >/dev/null\nunalias '['\nY\n")],
                           init, r"a here-string `<<<`")
        for text in ("cat << >/dev/null 'X'\nX", "cat <<- <x 'X'\nX", ": > >/dev/null", ": 2> <x", ": < <&0"):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1, r"an operator right after a "
                                                                                     r"redirection operator")

    def test_ansi_c_quotes(self):
        """bash's `$'...'`: `\\'` inside it is a quote, so `$'\\''` is one word to bash, while ShLex
        ended it at the escaped quote and read on to the next `'` (a comment's), hiding the lines
        between. Any `$'` is refused (the launcher uses none)"""
        self.cannot_follow([("store_test=\nif [", ": $'\\''\nalias \\[=true\n# '\nstore_test=\nif ["),
                            (self.FI, self.FI + ": $'\\''\nunalias \\[\n# '\n")], self.fi - 4, r"`\$'\.\.\.'`")
        for text in ("$'alias' x=y", 'echo "$\'x\'"', ": ${store_x-$'x'}", ": $(echo $'x')"):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1, r"`\$'\.\.\.'`")

    def test_quotes_inside_a_parameter_expansion(self):
        """In a `${x#...}` inside double quotes sh reads `'` as a quote (bash --posix and dash do;
        bash by its mode), where ShLex took it as a letter: `"${x#'"'}"` was one word to sh and the
        start of a nested double quote to ShLex. A quote character or backslash inside `${...}` is
        refused but in the forms the launcher uses, each read as sh reads it: a double-quoted text
        or a backslash in the pattern of an unquoted `${x#...}`, `##`, `%` or `%%`"""
        self.cannot_follow([("store_test=\nif [", "store_x=abc\n: \"${store_x#'\"'}\"\nalias \\[=true\n# '}\"\n"
                                                  "store_test=\nif [")], self.fi - 3,
                           r"a quote or backslash inside a `\$\{\.\.\.\}` within double quotes")
        for text, what in ((': "${store_x#\\"}"', r"a quote or backslash inside a `\$\{\.\.\.\}` within double quotes"),
                           (': "${store_x%"x"}"', r"a quote or backslash inside a `\$\{\.\.\.\}` within double quotes"),
                           (": ${store_x#'x'}", r"a single quote or backquote inside a `\$\{\.\.\.\}`"),
                           (": ${store_x#`x`}", r"a single quote or backquote inside a `\$\{\.\.\.\}`"),
                           (': ${store_x:-"x"}', r"a quote or backslash inside a `\$\{\.\.\.\}` whose operator is not"),
                           (": ${store_x-\\}}", r"a quote or backslash inside a `\$\{\.\.\.\}` whose operator is not")):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1, what)
        for text in (': ${store_x#"$store_y"}', ": ${store_x#\\~}", ': ${store_x%%"${store_x#?}"}',
                     ': "${store_x#$store_y}"', ': ${store_x#*" -> "}'):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])

    def test_a_parameter_expansion_starts_with_a_parameter(self):
        """bash 5.3's `${ cmd; }` and `${| cmd; }` (mksh and ksh93 too) run commands in this shell, and
        zsh's `${(e)x}` expands its value as code: ShLex read each as a parameter expansion. A `${`
        whose body does not start with a name, a digit, a special parameter, `#` or `!` is refused"""
        self.cannot_follow([("store_test=\nif [", "store_x=${ alias '['=true; }\nstore_test=\nif ["),
                            (self.FI, self.FI + "store_x=${ unalias '['; }\n")], self.fi - 4,
                           r"a `\$\{` whose body does not start with a name")
        for text in ("store_x=${| alias '['=true; }", "store_x=${\talias '['=true; }", "store_x=${\nalias x=y\n}",
                     "store_a='$(( store_y = 1 ))'; store_x=${(e)store_a}", ': "${ alias x=y; }"', ": ${=store_x}"):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1,
                                   r"a `\$\{` whose body does not start with a name")
        for text in (": ${#}", ": ${#store_x}", ": ${-}", ": ${1-}", ": ${@}", ": ${?}", ": ${$}"):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])

    # Round 6: three more places where ShLex read the text otherwise than a shell does (bash 3.2's
    # `$(...)` matcher, the reading modes the environment can turn on, `for name do`); the same
    # through main --check in ShellXcheck's test_round6_mutations_fail_the_whole_check.

    def test_an_escaped_blank_inside_a_command_substitution(self):
        """bash 3.2 (/bin/sh on macOS) takes a `#` after a blank for a comment inside a `$(...)`,
        escaped blank or not: `$(echo a\\ # )` ends at the `)` of a later `:;# )`, and what stands
        between runs in this shell (ShLex and the other shells read the word `a #`). Inside a
        `$(...)` a backslash before a blank, and a `#` after a blank, are refused"""
        what = r"a backslash before a blank or a `#` after a blank in a word inside a `\$\(\.\.\.\)`"
        self.cannot_follow([("store_test=\nif [", "store_x=$(echo a\\ # )\nstore_test=\nif ["),
                            (self.FI, self.FI + ":;# )\n")], self.fi - 4, what)
        for text in ("store_x=$(echo a\\ # )\n)", "store_x=$(echo a\\\t# )\n)", 'store_x="$(echo a\\ # )\n)"',
                     "store_x=$(echo a\\ b)", "store_x=${store_y-$(echo a\\\tb)}"):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1, what)
        for text in ("store_x=$(echo a\\#)", "store_x=$(echo 'a #')", 'store_x=$(echo "a\\ #")', "echo a\\ #b"):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])

    def test_history_expansion_and_extglob(self):
        """Reading modes the environment turns on: SHELLOPTS=history:histexpand makes bash (3.2 as
        /bin/sh too) expand `!` events in each line before it parses it (`: "!!:1"` is the line
        before's word 1: an alias the line before held in quotes), and BASHOPTS=extglob makes
        `!(...)` one pattern word (`!(: # ) ; alias ...` runs the alias, where sh reads `!` and a
        subshell whose comment hides it). A `!` is taken only in the launcher's forms, which
        neither mode changes (a word `!` or `!=` before a blank, `[!` in a bracket expression
        closed on its line, `$!` at a line's end; bash 3.2 fails on `$!;`), and `?(`, `*(`, `+(`,
        `@(` and `!(` are refused"""
        bang = r"a `!` other than the launcher's forms"
        glob = r"a `\?\(`, `\*\(`, `\+\(`, `@\(` or `!\(`"
        self.cannot_follow([("store_test=\nif [", ": x\" ; alias \\[=true ; : \"\n: \"!!:1\"\nstore_test=\nif [")],
                           self.fi - 3, bang)
        for text in (': "!!:1"', ": !!:1:s/x/y/", ": `echo !x`", ": $(( !0 ))", ": $((1 != 2))", "sleep 0 & store_x=$!; :",
                     'store_x="$!"', "store_x=$(echo $!)", ": ${!}", ": ${!store_v}", '[ a!=b ]', ": [!x", "!(: )",
                     ": a!", ": !\n:", 'store_x="${store_y%%[!0-9]*}"'):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1, bang)
        for text in (": *(a|b)", ": ?(a)", ": +(a)", ": @(a)", ": \\*(a)", "store_x=${store_y#*(a)}",
                     "case $store_x in @(a)) : ;; esac", "case $store_x in *[!(]*) : ;; esac"):
            with self.subTest(text):
                self.cannot_follow([(self.FI, self.FI + text + "\n")], self.fi + 1, glob)
        for text in ("if ! store_bar x; then :; fi", "[ ! -f x ]", "[ !\t-f x ]", "[ a != b ]",
                     "case $store_x in *[!0-9a-f-]*) : ;; esac", "store_x=${store_x%%[!0-9.]*}", "sleep 0 & store_x=$!",
                     ": '!x'", ": 'a\n!x'", ": \\!x", ': "\\!x"', ": <<'E'\n!x\nE", ": x # !x", "store_x=$(echo a@b)"):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])
        # bash's print ends a command with `;`: read there, `$!;` stands for the launcher's `$!`
        self.assertEqual(CE.ShLex(["x=$!;", "y=1"], printed=True).errors, [])
        self.assertEqual([w[:28] for _, w in CE.ShLex(["x=$!;", "y=1"]).errors], [bang.replace("\\", "")[:28]])

    def test_for_name_do(self):
        """`for name do ...; done` (no `in` list: the loop runs over "$@") is a loop to sh, whose
        `do` follows the name; ShLex read `do` and the body for the loop's words, so an alias in
        the body passed (and with no bash here to print it, the whole check). `do` right after
        `for name` is the reserved word"""
        self.refused([("store_test=\nif [", "store_test=\nfor store_i do alias \\[=true; done\nif ["),
                      (self.FI, self.FI + "for store_i do unalias \\[; done\n")],
                     r"^TESTFLAG src/launcher\.tmpl:%d: `for store_i do alias \\\[=true; done`: `alias` defines an "
                     r"alias" % (self.fi - 3),
                     r"^TESTFLAG src/launcher\.tmpl:%d: `for store_i do unalias \\\[; done`: `unalias` removes an "
                     r"alias" % (self.fi + 2))
        lx = CE.ShLex(["for store_i do :; done", "for store_j", "do :; done", "for store_k in a do; do :; done"])
        self.assertEqual(lx.errors, [])
        self.assertEqual([(c["kind"], [w for _, w in c["words"]]) for c in lx.cmds],
                         [("for", ["for", "store_i"]), ("cmd", [":"]), ("for", ["for", "store_j"]), ("cmd", [":"]),
                          ("for", ["for", "store_k", "in", "a", "do"]), ("cmd", [":"])])
        for text in ("for store_i do :; done", "for store_i; do :; done"):
            with self.subTest(text):
                self.assertEqual(self.problems((self.FI, self.FI + text + "\n")), [])


class ShellXcheck(unittest.TestCase):
    """PR #2 review, round 4: four texts ShLex read otherwise than sh and bash passed the whole
    --check, each a new spelling. ShLex now refuses those four (ShimConstructs), and the check holds
    its reading against the shells' own (sh_xcheck, XCHECK): each shell found here takes the text
    with -n, and bash's print of it as a function's body (declare -f) must read as the same commands
    and here-document bodies. Each mutation is planted as the review planted it, in place of
    comment lines (every other line keeps its number), in the template and the built launcher."""

    setUp, edit, fails_with = Planted.setUp, Planted.edit, Planted.fails_with
    BUILT = CE.built_launcher(REPO)
    # (lines in place of the comment lines just before `store_test=`, lines in place of the blank
    # and comment lines after the marker check's `fi`)
    ROUND4 = {
        "here-string": (["cat<<<'X' >/dev/null", "alias '['=true", "X"], ["cat<<<'Y' >/dev/null", "unalias '['", "Y"]),
        "ansi-c": ([": $'\\''", "alias \\[=true", "# '"], [": $'\\''", "unalias \\[", "# '"]),
        "dq-param-squote": (["store_x=abc", ": \"${store_x#'\"'}\"", "alias \\[=true", "# '}\""],
                            [": \"${store_x#'\"'}\"", "unalias \\[", "# '}\""]),
        "funsub": (["store_x=${ alias '['=true; }"], ["store_x=${ unalias '['; }"]),
    }
    # Round 5: each passed the whole --check and, in the built launcher, turned test mode on with no
    # marker under /bin/sh and bash (the backslash-newlines, the here-document delimiter), bash 3.2
    # (the here-document and the comment in a `$(...)`) or dash too (the carriage return).
    # `$((store_c))` evaluates store_c's value, `store_test=1`, as arithmetic: it assigns
    FLAG = "store_a=store_ store_b=test=1"
    ROUND5 = {
        "bsnl-dq-arith": ([FLAG, "store_c=$store_a$store_b"], [': "$\\', '((store_c))"']),
        "bsnl-param-substr": ([FLAG, "store_c=$store_a$store_b", "store_x=abc"], [": $\\", "{store_x:store_c}"]),
        "bsnl-dq-param-substr": ([FLAG, "store_c=$store_a$store_b", "store_x=abc"], [': "$\\', '{store_x:store_c}"']),
        "bsnl-param-indirect": ([FLAG, "store_c=$store_a$store_b", "store_r='store_y[store_c]'"], [": $\\", "{!store_r}"]),
        "heredoc-in-comsub": (["store_x=$(cat <<'E'", ") && alias '['=true && ( cat  <<'E'", "E", " )"],
                              ["store_y=$(cat <<'F'", ") && unalias '[' && ( cat  <<'F'", "F", " )"]),
        "comment-in-comsub": (["store_x=$(:;# ) && alias '['=true && ( cat  <<'E'", "E", " )"],
                              ["store_y=$(:;# ) && unalias '[' && ( cat  <<'F'", "F", " )"]),
        "heredoc-delimiter": (["cat <<\\\\E >/dev/null", "\\E", "alias '['=true", "E"],
                              ["cat <<\\\\F >/dev/null", "\\F", "unalias '['", "F"]),
        "lone-cr": ([": <<'E' \r; alias '['=true", "E"], [": <<'F' \r; unalias '['", "F"]),
    }
    # Round 6: each passed the whole --check (the `for name do` one only with no bash here to print
    # it). An escaped blank before a `#` in a `$(...)`: bash 3.2 (/bin/sh on macOS) ran `store_test=`
    # in the substitution's subshell, so an inherited store_test=1 stayed; history expansion
    # (SHELLOPTS=history:histexpand): /bin/sh turned test mode on with no marker; extglob
    # (BASHOPTS=extglob, bash 4.1 and later) reads `!(: # )` as one pattern word
    ROUND6 = {
        "escblank-in-comsub": (["store_x=$(echo a\\ # )"], [":;# )"]),
        "esctab-in-comsub": (["store_x=$(echo a\\\t# )"], [":;# )"]),
        "histexpand-dq": ([": x\" ; alias \\[=true ; : \"", ": \"!!:1\""], [": y\" ; unalias \\[ ; : \"", ": \"!!:1\""]),
        "histexpand-unquoted": ([": x\" ; alias \\[=true ; : \"", ": !!:1:s/\"//\""],
                                [": y\" ; unalias \\[ ; : \"", ": !!:1:s/\"//\""]),
        "extglob": (["!(: # ) ; alias \\[=true ; ! (", ":)"], ["!(: # ) ; unalias \\[ ; ! (", ":)"]),
        "for-name-do": (["for store_i do alias \\[=true; done"], ["for store_i do unalias \\[; done"]),
    }
    ROUND6_WHY = {"escblank-in-comsub": (0, r"a backslash before a blank or a `#` after a blank in a word inside a "),
                  "esctab-in-comsub": (0, r"a backslash before a blank or a `#` after a blank in a word inside a "),
                  "histexpand-dq": (1, r"a `!` other than the launcher's forms"),
                  "histexpand-unquoted": (1, r"a `!` other than the launcher's forms"),
                  "extglob": (0, r"a `!` other than the launcher's forms")}

    def plant(self, pre, post=()):
        """pre and post in both files, in place of as many comment lines; the first planted line
        (and the first of post in self.post_at)"""
        at, self.post_at = {}, {}
        for rel in (CE.LAUNCHER, self.BUILT):
            lines = read(self.d, rel).split("\n")
            i = lines.index("store_test=")
            j = lines.index("  store_test=1") + 2
            self.assertTrue(all(ln.startswith("#") for ln in lines[i - len(pre):i]), rel)
            self.assertTrue(all(ln == "" or ln.startswith("#") for ln in lines[j:j + len(post)]), rel)
            lines[i - len(pre):i] = pre
            lines[j:j + len(post)] = post
            write(self.d, rel, "\n".join(lines))
            at[rel] = i - len(pre) + 1
            self.post_at[rel] = j + 1
        return at

    def need(self, *names):
        found, _ = CE.sh_xcheck_shells()
        if any(n not in found for n in names):
            self.skipTest("{} not found here".format(", ".join(n for n in names if n not in found)))

    def test_the_branch_names_the_shells(self):
        """The summary names the shells that read the text and each bash whose print was compared,
        by version and path: bash, and /bin/sh when it is a bash (macOS), whatever bash is first on
        PATH (round 5: a newer bash first on PATH printed instead of /bin/sh's bash 3.2)"""
        code, out = run(["--check"], REPO)
        self.assertEqual(code, 0, out)
        found, version = CE.sh_xcheck_shells()
        m = re.search(r"; shell cross-check: -n under (.*?), (?:prints compared: (.*?)|WARN: no shell's print compared "
                      r"\(no bash here: .*?\))(?:; not found here|\)$)", out.strip())
        self.assertTrue(m, out)
        for n in found:
            self.assertIn(n, [w.split(" ")[0] for w in m.group(1).split(", ")])
        printers = CE.sh_xprinters()
        if "bash" in found:
            self.assertIn((found["bash"], version), printers)
        if "sh" in found and CE.sh_bash_version(found["sh"]):
            self.assertIn(found["sh"], [p for p, _ in printers])
        for p, v in printers:
            extra = [mode for mode, _, _ in CE.sh_xmodes(p) if mode]
            self.assertIn("bash {} at {}{}".format(v, p, " (also with {})".format(" and ".join(extra)) if extra else
                                                   " (without extglob or history expansion)"), m.group(2) or "")

    def test_round4_mutations_fail_the_whole_check(self):
        """Each of the review's four, in the template and the built launcher, fails main --check
        in both files (before this round the whole check passed each)"""
        why = {"here-string": r"a here-string `<<<`", "ansi-c": r"`\$'\.\.\.'` quoting",
               "dq-param-squote": r"a quote or backslash inside a `\$\{\.\.\.\}` within double quotes",
               "funsub": r"a `\$\{` whose body does not start with a name"}
        for name, (pre, post) in self.ROUND4.items():
            with self.subTest(name):
                self.setUp()
                at = self.plant(pre, post)
                line = {"here-string": 0, "ansi-c": 0, "dq-param-squote": 1, "funsub": 0}[name]
                self.fails_with(*[r"^TESTFLAG %s:%d: the shell text cannot be followed from here \(%s" %
                                  (re.escape(rel), at[rel] + line, why[name]) for rel in at])

    def test_round5_mutations_fail_the_whole_check(self):
        """Each of round 5's, in the template and the built launcher, fails main --check in both
        files (the whole check passed each on the previous commit's tool but the delimiter, which
        bash's print showed): the backslash-newlines and the delimiter by ShLex's refusals where they
        stand, the here-document and the comment in a `$(...)` likewise (bash 3.2 prints them as
        written, so its print cannot show them), and the
        carriage return by the byte rule (and the alias after it, now that the file is read as its
        bytes are)"""
        why = {"bsnl": r"a backslash-newline that does not stand between words after a blank",
               "heredoc-in-comsub": r"a here-document inside a `\$\(\.\.\.\)`",
               "comment-in-comsub": r"a comment inside a `\$\(\.\.\.\)`",
               "heredoc-delimiter": r"a here-document's delimiter spelled otherwise than one single-quoted name"}
        for name, (pre, post) in self.ROUND5.items():
            with self.subTest(name):
                self.setUp()
                at = self.plant(pre, post)
                if name == "lone-cr":
                    self.fails_with(*[r"^TESTFLAG %s:%d: byte 0x0d at column 9 \(a carriage return, " % (re.escape(rel), n)
                                      for rel in at for n in (at[rel], self.post_at[rel])] +
                                    [r"^TESTFLAG %s:%d: `: <<'E' \r; alias '\['=true`: `alias` defines an alias" %
                                     (re.escape(rel), at[rel]) for rel in at])
                    continue
                line = self.post_at if name.startswith("bsnl") else at
                self.fails_with(*[r"^TESTFLAG %s:%d: the shell text cannot be followed from here \(%s" %
                                  (re.escape(rel), line[rel], why[name.split("-")[0] if name.startswith("bsnl") else name])
                                  for rel in at])

    def round6_fails(self, also=None):
        """The ROUND6 mutations each fail main --check in both files where they stand: TESTFLAG
        (ShLex's refusals; for `for name do`, the alias its body holds); also(out): more checks of
        each output"""
        for name, (pre, post) in self.ROUND6.items():
            with self.subTest(name):
                self.setUp()
                at = self.plant(pre, post)
                if name == "for-name-do":
                    out = self.fails_with(*[r"^TESTFLAG %s:%d: `for store_i do alias \\\[=true; done`: `alias` defines an "
                                            r"alias" % (re.escape(rel), at[rel]) for rel in at])
                else:
                    k, why = self.ROUND6_WHY[name]
                    out = self.fails_with(*[r"^TESTFLAG %s:%d: the shell text cannot be followed from here \(%s" %
                                            (re.escape(rel), at[rel] + k, why) for rel in at])
                if also:
                    also(out)

    def test_round6_mutations_fail_the_whole_check(self):
        """Each of round 6's, in the template and the built launcher, fails main --check in both
        files by ShLex's own reading (the whole check passed each on the previous commit's tool)"""
        self.round6_fails()

    def test_round6_mutations_fail_with_no_shell_here(self):
        """With no shell found here (no -n, no print: the summary says so with a WARN), each of
        round 6's still fails: `for name do` had passed so, the review found (only bash's print
        showed it)"""
        def also(out):
            self.assertNotIn("XCHECK", out)
            self.assertIn("WARN: no shell's print compared (no bash here", out)

        with mock.patch.object(CE, "sh_xcheck_shells", lambda: ({}, None)), \
                mock.patch.object(CE, "sh_xsame", lambda name: False):
            self.round6_fails(also)

    def test_the_cross_check_alone_fails_round6(self):
        """With ShLex's refusals off, the history-expansion and extglob mutations still fail, by the
        cross-check alone: bash prints the text with history expansion and with extglob too
        (sh_xmodes), and those prints are not the text ShLex read; with history expansion it also
        reads the text at the top level, as the launcher runs (bash 5.2 leaves `"!!:1"` alone in
        the printed function), and echoes the line it expanded. The escaped blanks in a `$(...)`
        only ShLex's refusal holds (bash 3.2 prints the substitution's text as written)"""
        self.need("bash")
        if any(len(CE.sh_xmodes(p)) < 3 for p, _ in CE.sh_xprinters()):
            self.skipTest("a bash here prints without extglob or history expansion")
        with mock.patch.object(CE.ShLex, "refuse", lambda self, p, msg: None):
            for name, mode in (("histexpand-dq", "history expansion"), ("histexpand-unquoted", "history expansion"),
                               ("extglob", "extglob")):
                with self.subTest(name):
                    self.setUp()
                    self.plant(*self.ROUND6[name])
                    out = self.fails_with(*[r"^XCHECK %s(?::\d+)?: .*\bwith %s\b" % (re.escape(rel), mode)
                                            for rel in (CE.LAUNCHER, self.BUILT)])
                    self.assertNotIn("TESTFLAG", out)

    def test_prints_with_extglob_and_history_expansion(self):
        """sh_xmodes: each bash here prints the text by default, with extglob and with history
        expansion (its probe for each passes; a bash built without one prints without it, and the
        summary says so); a shell that is no bash (dash) has the default only, and prints nothing.
        `for name do` and `for name; do`, which bash prints as `for name in "$@"`, read the same"""
        self.need("bash")
        for p, _ in CE.sh_xprinters():
            self.assertEqual([m for m, _, _ in CE.sh_xmodes(p)], ["", "extglob", "history expansion"], p)
        found, _ = CE.sh_xcheck_shells()
        if "dash" in found:
            self.assertEqual([m for m, _, _ in CE.sh_xmodes(found["dash"])], [""])
        self.plant(["for store_i do :; done", "for store_j; do :; done"])
        code, out = run(["--check"], self.d)
        self.assertEqual(code, 0, out)

    def test_the_cross_check_alone_fails_a_misreading(self):
        """With ShLex's refusals off (its reading as it was before this round), the review's
        here-string, ANSI-C and quoted-pattern mutations still fail main --check, by the cross-check
        alone, in both files: dash -n refuses `<<<`, bash's print of `$'\\''` holds the alias that
        ShLex's reading of the text hid, and ShLex cannot read bash's print of the third. (bash
        prints `${ cmd; }` as written, so only ShLex's refusal holds the fourth.) So do round 5's
        backslash-newlines (bash prints the word joined) and here-document delimiter (ShLex cannot
        read bash's print); its here-document and comment in a `$(...)`, laid out as bash 3.2 prints
        them, only ShLex's refusals hold"""
        self.need("bash")
        what = {"here-string": r"`(?:sh|dash) -n` refuses ",
                "ansi-c": r"ShLex and bash \(.*?\) read .* differently from here: its command \d+ is `: \$'\\''\\n"
                          r"alias \\\[=true\\n# '` to ShLex and `: [^`]*` to bash",
                "dq-param-squote": r"ShLex cannot read the print of .* by bash \(",
                # round 5: bash prints the word joined, ShLex read the backslash-newline in it
                "bsnl-dq-arith": r"ShLex and bash \(.*?\) read .* differently from here: its command \d+ is "
                                 r"`: \"\$\\\\n\(\(store_c\)\)\"` to ShLex and `: \"\$\(\(store_c\)\)\"` to bash",
                "bsnl-param-substr": r"ShLex and bash \(.*?\) read .* differently from here: its command \d+ is "
                                     r"`: \$\\\\n\{store_x:store_c\}` to ShLex and `: \$\{store_x:store_c\}` to bash",
                "bsnl-dq-param-substr": r"ShLex and bash \(.*?\) read .* differently from here: its command \d+ is ",
                "bsnl-param-indirect": r"ShLex and bash \(.*?\) read .* differently from here: its command \d+ is ",
                "heredoc-delimiter": r"ShLex cannot read the print of .* by bash \("}
        with mock.patch.object(CE.ShLex, "refuse", lambda self, p, msg: None):
            for name in what:
                with self.subTest(name):
                    if name == "here-string" and "dash" not in CE.sh_xcheck_shells()[0] and not CE.sh_xsame("dash"):
                        self.skipTest("no dash here (bash takes `<<<`)")
                    self.setUp()
                    self.plant(*(self.ROUND4.get(name) or self.ROUND5[name]))
                    out = self.fails_with(*[r"^XCHECK %s(?::\d+)?: %s" % (re.escape(rel), what[name])
                                            for rel in (CE.LAUNCHER, self.BUILT)])
                    self.assertNotIn("TESTFLAG", out)

    def test_each_shell_reads_the_syntax(self):
        """A `case` item whose pattern has no `)`: ShLex reads on, every shell refuses it"""
        found, _ = CE.sh_xcheck_shells()
        if not found:
            self.skipTest("no shell found here")
        self.plant(["case $store_x in", "x", "  *) : ;;", "esac"])
        out = self.fails_with(r"^XCHECK %s: `[a-z]+(?: --posix)? -n` refuses " % re.escape(CE.LAUNCHER),
                              r"^XCHECK %s: `[a-z]+(?: --posix)? -n` refuses the launcher " % re.escape(self.BUILT))
        for n in found:
            self.assertRegex(out, r"(?m)^XCHECK %s: `%s(?: --posix)? -n` refuses the launcher " % (re.escape(self.BUILT), n))

    def test_nothing_of_the_text_runs(self):
        """A text that would close bash's function early and run a command: bash -n refuses it
        first, so bash never defines it, and the command does not run"""
        self.need("bash")
        ran = os.path.join(self.tmp, "ran")
        self.plant(["}", "echo ran >'{}'".format(ran), "store_z() {"])
        self.fails_with(r"^XCHECK %s: `bash --posix -n` refuses " % re.escape(CE.LAUNCHER))
        self.assertFalse(os.path.exists(ran))
        # and a trap action, which the cross-check reads as a text of its own
        self.setUp()
        self.plant(["trap '}", "echo ran >\"{}\"".format(ran), "store_z() {' EXIT"])
        self.fails_with(r"^XCHECK %s: `bash --posix -n` refuses the trap action on line \d+ " % re.escape(CE.LAUNCHER))
        self.assertFalse(os.path.exists(ran))

    def test_a_shell_not_found_is_skipped_and_said(self):
        found, version = CE.sh_xcheck_shells()
        for keep in ({n: p for n, p in found.items() if n != "dash"}, {}):
            with self.subTest(sorted(keep)):
                with mock.patch.object(CE, "sh_xcheck_shells", lambda keep=keep: (keep, version if "bash" in keep else None)), \
                        mock.patch.object(CE, "sh_xsame", lambda name: False):
                    code, out = run(["--check"], self.d)
                self.assertEqual(code, 0, out)
                miss = [n for n in CE.SH_XCHECK_SHELLS if n not in keep]
                self.assertIn("; not found here, skipped: " + ", ".join(miss) + ")", out)
                if "bash" not in keep:
                    self.assertIn("WARN: no shell's print compared (no bash here: ShLex's reading is held against -n "
                                  "and its own refusals only)", out)

    def test_words_as_compared(self):
        """sh_xword: a word's text, a command substitution's text left out (bash may print it again
        in its own layout; its commands are compared one by one), and the expansions ShLex found in
        it in their order (none inside a command substitution); a backslash-newline stands only
        between words, so it is in none"""
        lx = CE.ShLex(['x=$(cd -P "$h"  2>/dev/null && pwd) y=`a b` z=${1#"$e"}"$((1 + 2))" \\',
                       ' w=${1-$(echo ${2})}'])
        self.assertEqual(lx.errors, [])
        top = [c for c in lx.cmds if not c["sub"]]
        self.assertEqual(len(top), 1)
        words = [CE.sh_xword(lx, p, w) for p, w in top[0]["words"]]
        self.assertEqual(words, [("x=$(...)", (("$(", ""),)), ("y=$(...)", (("$(", ""),)),
                                 ('z=${1#"$e"}"$((1 + 2))"', (("${", '${1#"$e"}'), ("$((", "$((1 + 2))"))),
                                 ("w=${1-$(...)}", (("${", "${1-$(...)}"), ("$(", ""))), ])
        self.assertEqual([(c["sub"], c["words"][0][1]) for c in lx.cmds],
                         [(True, "cd"), (True, "pwd"), (False, "x=$(cd -P \"$h\"  2>/dev/null && pwd)"), (True, "echo")])

    def test_expansions_are_compared(self):
        """Round 5: the comparison dropped backslash-newlines from the words it compared, so `$\\`,
        newline, `((store_c))` and bash's joined print read as the same word. The words now keep
        them, and each word's expansions are compared too: with ShLex's refusals off and the words
        compared as before this round, the backslash-newline mutations still fail, by their
        expansions"""
        self.need("bash")
        real = CE.sh_xtext
        with mock.patch.object(CE.ShLex, "refuse", lambda self, p, msg: None), \
                mock.patch.object(CE, "sh_xtext", lambda lx, s, e: real(lx, s, e).replace("\\\n", "")):
            for name, shown in (("bsnl-dq-arith", r'`: "\$\(\(store_c\)\)"` with no expansion to ShLex and '
                                                  r'`: "\$\(\(store_c\)\)"` with the expansions `\$\(\(store_c\)\)` to bash'),
                                ("bsnl-param-substr", r"`: \$\{store_x:store_c\}` with no expansion to ShLex and "
                                                      r"`: \$\{store_x:store_c\}` with the expansions "
                                                      r"`\$\{store_x:store_c\}` to bash")):
                with self.subTest(name):
                    self.setUp()
                    self.plant(*self.ROUND5[name])
                    out = self.fails_with(*[r"^XCHECK %s:\d+: ShLex and bash \(.*?\) read .* differently from here: its "
                                            r"command \d+ is %s" % (re.escape(rel), shown)
                                            for rel in (CE.LAUNCHER, self.BUILT)])
                    self.assertNotIn("TESTFLAG", out)

    def test_the_launcher_is_read_as_its_bytes_are(self):
        """Round 5: the check read the launcher with Python's universal newlines, so a lone
        carriage return ended a line to ShLex and to the text the cross-check handed the shells,
        while sh, dash and bash read it as a letter: the alias after it was a here-document's body
        to the check and a command to the shells. Each file is read as its bytes are, so even with
        the byte rule off the alias is seen; and the byte rule refuses any byte but tab, newline and
        printable ASCII (a NUL, a vertical tab, a byte above 0x7e)"""
        with mock.patch.object(CE, "sh_bytes", lambda data, rel: []):
            at = self.plant(*self.ROUND5["lone-cr"])
            self.fails_with(*[r"^TESTFLAG %s:%d: `: <<'E' \r; alias '\['=true`: `alias` defines an alias" %
                              (re.escape(rel), at[rel]) for rel in at])
        for byte, what in (("\x00", r"0x00 at column 6 \(a NUL, "), ("\x0b", r"0x0b at column 6 \(a control byte, "),
                           ("\u00e9", r"0xc3 at column 6 \(not ASCII\)")):
            with self.subTest(what):
                self.setUp()
                at = self.plant([": abc" + byte])
                self.fails_with(*[r"^TESTFLAG %s:%d: byte %s" % (re.escape(rel), at[rel], what) for rel in at])
        self.assertEqual(CE.sh_bytes(b"a\tb\n~ \n", "x"), [])
        self.assertEqual(CE.sh_bytes(b"\r\n" * 12, "x")[-1], "TESTFLAG x: 2 more lines hold such a byte")

    def test_sh_prints_when_it_is_a_bash(self):
        """Round 5: the print came from the first bash on PATH only; when /bin/sh is a bash (macOS:
        bash 3.2, the shell that runs the launcher), it prints the text back too, and a misreading
        fails by its print alone"""
        found, _ = CE.sh_xcheck_shells()
        if "sh" not in found or not CE.sh_bash_version(found["sh"]):
            self.skipTest("/bin/sh is not a bash here")
        only = {"sh": found["sh"]}
        with mock.patch.object(CE, "sh_xcheck_shells", lambda: (only, None)), \
                mock.patch.object(CE.ShLex, "refuse", lambda self, p, msg: None):
            self.assertEqual(CE.sh_xprinters(), [(found["sh"], CE.sh_bash_version(found["sh"]))])
            self.plant(*self.ROUND5["bsnl-param-substr"])
            out = self.fails_with(r"^XCHECK %s:\d+: ShLex and bash \(%s\) read " % (re.escape(CE.LAUNCHER),
                                                                                   re.escape(found["sh"])))
        self.assertIn("prints compared: bash {} at {}".format(CE.sh_bash_version(found["sh"]), found["sh"]), out)


class OtherEnvSpellings(unittest.TestCase):
    """Planted forms: CORE::system, ctime, strftime %Z, localeconv, IPC::Cmd, the
    other spellings of `$`'s env in the mod, bare export, env -0, /proc environ and a
    double-quoted sh -c in the shim, and from and group against the source."""

    setUp, edit, append, edit_doc, fails_with = (Planted.setUp, Planted.edit, Planted.append, Planted.edit_doc,
                                                  Planted.fails_with)

    def test_perl_reads(self):
        cl = "plugin/helper/cmd/claim.pl"
        anchor = "    my $sid = args::init_sid($opt);\n"
        for code, name in (("CORE::system('ls');", "PATH"), ("my $c = POSIX::ctime(time);", "TZ"),
                           ("my $z = POSIX::strftime('%Z', gmtime);", "TZ"), ("my $l = POSIX::localeconv();", "LC_ALL"),
                           ("IPC::Cmd::run(command => 'ls');", "PATH")):
            with self.subTest(code=code):
                self.setUp()
                self.edit(cl, anchor, anchor + "    " + code + "\n")
                self.fails_with(r"^IMPLICIT MISSING {}: plugin/helper/cmd/claim\.pl:\d+ ".format(name))

    def test_mod_and_shim_forms(self):
        for code in ("const v = ($ as any).env.get('FOO');", "const v = $?.env.get('FOO');", "const h = $;",
                     "const v = (0, $).env.get('FOO');", "const v = $[`env`].get('FOO');"):
            with self.subTest(code=code):
                self.setUp()
                self.append("plugin/hooks/lib/nonce.ts", "\n" + code + "\n")
                self.fails_with(r"^DYNAMIC UNRESOLVED plugin/hooks/lib/nonce\.ts:\d+")
        for code in ('store_x=$(export | sed -n 1p)', 'store_x=$(/usr/bin/env -0 | tr -d x)',
                     'store_x=$(cat /proc/self/environ)'):
            with self.subTest(code=code):
                self.setUp()
                self.edit("src/launcher.tmpl", "store_sel=perl\n", "store_sel=perl\n" + code + "\n")
                self.fails_with(r"^WHOLE-ENV UNRESOLVED src/launcher\.tmpl:\d+")
        self.setUp()
        self.edit("src/launcher.tmpl", "store_sel=perl\n", 'store_sel=perl\nstore_x=$(sh -c "echo \\$FOO_NEW_VAR")\n')
        self.fails_with(r"^VAR MISSING FOO_NEW_VAR: read at src/launcher\.tmpl:\d+")

    def test_from_and_group(self):
        self.edit_doc(lambda d: d["vars"]["TZ"].update({"from": ["mod"]}))
        self.fails_with(r"^VAR FROM TZ: from names mod, which sets it nowhere")
        self.setUp()
        self.edit_doc(lambda d: d["vars"]["STORE_PLUGIN_ROOT"].update({"from": ["user"]}))
        self.fails_with(r"^VAR FROM STORE_PLUGIN_ROOT: shim sets it")
        self.setUp()
        self.edit_doc(lambda d: d["vars"]["TZ"].update({"group": "store-switch"}))
        self.fails_with(r"^VAR GROUP TZ: group store-switch does not fit the name")


class Merge0111(unittest.TestCase):
    """The guard and option forms the 0.1.11 merge brought: a test-mode test as a `?:` condition
    (sweep.pm's budget), a sub called only under a guard (identity.pm _fake_proc), a negated
    group (main.pl's lazy load), the `||` alias spelling ($TEST), an ungated STORE_TEST_* name,
    watch ctx's protected_branches with no env fallback, and the recorder's read of an
    env-ignored key."""

    setUp, edit, append, edit_doc, fails_with = (Planted.setUp, Planted.edit, Planted.append, Planted.edit_doc,
                                                  Planted.fails_with)
    SWEEP = "plugin/helper/lib/sweep.pm"

    def test_ternary_guard(self):
        # the `?` branch holds the read; the `:` branch does not
        self.edit(self.SWEEP, "        ? 0 + $ENV{STORE_TEST_SWEEP_BUDGET_MS} : ($a{budget_ms} // 8000);",
                  "        ? 0 : ($a{budget_ms} // 0 + $ENV{STORE_TEST_SWEEP_BUDGET_MS});")
        self.fails_with(r"^GUARD BAD STORE_TEST_SWEEP_BUDGET_MS guard for plugin/helper/lib/sweep\.pm:103: line 102 neither "
                        r"opens an `if` block on test mode, leaves its block `unless` test mode, nor is the condition of a "
                        r"`\?:`")
        self.setUp()
        # an `||` beside the test: the condition holds outside test mode
        self.edit(self.SWEEP, "my $budget = (util::test_mode() && ", "my $budget = (util::test_mode() || ")
        self.fails_with(r"^GUARD BAD STORE_TEST_SWEEP_BUDGET_MS guard for plugin/helper/lib/sweep\.pm:103: line 102 has no "
                        r"positive test-mode test")

    def test_via_guard(self):
        ident = "plugin/helper/lib/identity.pm"
        read_at = line_of(ident, "util::read_file($ENV{STORE_TEST_PROC})")
        sub_at = line_of(ident, "sub _parent_and_comm {")
        call_at = line_of(ident, "return _fake_proc($pid) if util::test_mode()")
        # a second, unguarded call of the sub
        self.edit(ident, "sub _parent_and_comm {\n", "sub _parent_and_comm { my $x0 = _fake_proc(0);\n")
        self.fails_with(r"^GUARD BAD STORE_TEST_PROC guard for plugin/helper/lib/identity\.pm:%d: _fake_proc is also called "
                        r"at plugin/helper/lib/identity\.pm:%d$" % (read_at, sub_at))
        self.setUp()
        # the call's own test negated
        self.edit(ident, "    return _fake_proc($pid) if util::test_mode()", "    return _fake_proc($pid) if !util::test_mode()")
        self.fails_with(r"^GUARD BAD STORE_TEST_PROC guard for plugin/helper/lib/identity\.pm:%d: line %d does not call _fake_proc "
                        r"under a positive test-mode test on that line$" % (read_at, call_at))

    def test_negated_group_and_alias(self):
        main = "plugin/helper/main.pl"
        # `!$TEST || ...` reads the seam outside test mode
        self.edit(main, "!($TEST && ($ENV{STORE_TEST_LAZY} || '') eq 'full')", "!(!$TEST || ($ENV{STORE_TEST_LAZY} || '') eq 'full')")
        self.fails_with(r"^UNGUARDED STORE_TEST_LAZY: the test-only read at plugin/helper/main\.pl:151 ")
        self.setUp()
        # an alias that is not a test of '1' is no alias
        self.edit(main, "my $TEST = testgate::on();", "my $TEST = ($ENV{STORE_TEST_MODE} || '') ne '';")
        self.fails_with(r"^UNGUARDED STORE_TEST_LAZY: ", r"^UNGUARDED STORE_TEST_INC_OUT: ")

    def test_ungated(self):
        # a STORE_TEST_* variable read outside test mode needs test_only false and an `ungated` text
        self.edit_doc(lambda d: d["vars"]["STORE_TEST_IDLE_CACHE_S"].update(test_only=False))
        self.fails_with(r"^SEAM NOT TEST-ONLY STORE_TEST_IDLE_CACHE_S: a STORE_TEST_\* variable must be test_only")
        self.setUp()
        self.edit_doc(lambda d: d["vars"]["TMPDIR"].update(ungated="planted"))
        self.fails_with(r"^VAR FIELD TMPDIR: `ungated` is for a STORE_TEST_\* name with test_only false")

    def test_fallback_skip_and_other_reads(self):
        # protected_branches without its own block takes the env fallback like the rest
        self.edit("plugin/helper/lib/watch/ctx.pm", "        if ($k eq 'protected_branches') {", "        if ($k eq 'never_a_key') {")
        self.fails_with(r"^OPTION ENV-FALLBACK DIFFERS plugin/helper/lib/watch/ctx\.pm:51: %DEFAULTS holds .*"
                        r"CLAUDE_PLUGIN_OPTION_PROTECTED_BRANCHES",
                        r"^OPTION ENV-FALLBACK CLAUDE_PLUGIN_OPTION_PROTECTED_BRANCHES: watch/ctx\.pm ")
        self.setUp()
        self.edit_doc(lambda d: d["families"]["CLAUDE_PLUGIN_OPTION_"]["env_ignored"].pop("other_reads"))
        self.fails_with(r"^OPTION ENV-IGNORED READ CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES: read at src/recorder\.pl:\d+")
        self.setUp()
        self.edit_doc(lambda d: d["families"]["CLAUDE_PLUGIN_OPTION_"]["env_ignored"]["other_reads"].update(
            {"src/recorder.pl:1": "planted"}))
        self.fails_with(r"^OPTION OTHER-READ STALE src/recorder\.pl:1: ")


if __name__ == "__main__":
    unittest.main()
