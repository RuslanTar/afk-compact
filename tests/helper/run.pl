#!/usr/bin/perl
# tests/helper/run.pl: the H-test case runner.
# Runs `scripts/<name>-store` (a staged copy of plugin/) for every tests/helper/cases/**/case.json
# given on the command line (files or folders), each case in a fresh temporary HOME
# with STORE_TEST_MODE=1, and asserts exit codes, stdout, files, log rows and traces.
#
# Usage: tests/helper/run.pl [--filter RE] [--keep] [-v] [--fixtures DIR] [--helper H] [--native-subs LIST]
#                            [--mode perl|mixed|native] [--native-bin FILE] [--native-cases]
#                            [--shard K/N] [--part pc|mac] [--neutral-env] [--list] [--record DIR]
#                            [--assume-missing LIST]
#                            <case dir|case.json|cases root>...
#   --shard K/N  run every Nth case file of the sorted list, starting with the Kth (1 <= K <= N),
#                so N runs with K = 1..N together run every case once (CI splits the suite so).
#                A case file reached by two paths counts once. Every case file git tracks under
#                the given paths must be found, or the run ends with exit 2: a case one shard
#                misses would shift its share. A shard that runs no step of any case (no case, or
#                all skipped or not run) fails, except with --filter.
#   A folder of cases that cannot be read ends the run with exit 2, before any case.
#   --part pc|mac  one of two halves of the suite: mac runs the cases tests/helper/mac-cases.txt lists
#                (they need macOS, a file or a program another machine lacks, or a child with a name
#                below), as every run without --part does; pc runs all the others, with --neutral-env,
#                for a machine that stops all work when a process on it has an argument holding
#                `claude` or `anthropic`, or an environment name that starts with CLAUDE, ANTHROPIC_ or
#                TC_. Under pc no such child starts (part_guard): its case fails and says that it
#                belongs in that list, and so does a case that starts a run of this runner, whose
#                children this run does not see. What the helper itself starts is not seen here either.
#                --shard splits the half. A listed case that is not in the tree ends the run with exit
#                2, but under pc in a tree without .git (a copy may leave those cases' files out).
#                Without --part every case runs as before, in one run.
#   --neutral-env  every child gets the plugin options as STORE_TEST_OPTION_<KEY>, not as
#                CLAUDE_PLUGIN_OPTION_<KEY> (helper/lib/testgate.pm opt_env). The guards read the real
#                names first. Perl for every call only: the launcher and the native helper do not read
#                these names, so it takes no --helper but perl, no native option and no --record. The
#                one option the launcher acts on before Perl starts, rulings_pages, its staged copy
#                reads under both names (neutral_launcher).
#   --list       print the case files this run would run, one per line, and end.
#   --helper H   which helper the staged launcher runs:
#                  perl    STORE_HELPER=perl: Perl for every call, whatever the routing table says
#                  native  STORE_HELPER=native: the native helper for every call, never Perl
#                  stub    a stub native helper (tests/launcher/stub-helper) staged with its
#                          manifest, STORE_HELPER=native; runs only cases tagged "stub" (default
#                          folder tests/launcher/stub-cases)
#                  cmd=<argv prefix>  run this command (words split on spaces, placeholders
#                          filled, e.g. 'cmd=$STORE' or 'cmd=node /x/store.js') instead of the
#                          staged launcher, for the steps that call the launcher
#                With none of --helper, --mode, --native-subs and --native-bin: --mode perl. The
#                launcher's own table routes to a build no staged plugin holds, so a plain run would
#                be Perl's by the fallback, with the fallback's row in every session
#   --native-subs LIST  STORE_NATIVE_SUBS for every helper call (test mode): the routing table
#                for mixed runs
#   --native-bin FILE  stage FILE, a build of native/ for this host, as the native helper (with a
#                manifest line for every platform): what --helper native, a --native-subs list and
#                --mode mixed and native run. No plugin as built holds one
#   --mode MODE  one of the three runs a slice of the native helper must pass (the slice: the
#                --native-subs list, default @NATIVE_SLICE). Not with --helper:
#                  perl    every call in Perl (--helper perl); takes no --native-bin
#                  mixed   the slice's calls native, every other call in Perl
#                  native  every call native, never Perl; runs only the cases whose helper calls
#                          are all the slice's (case_calls), the rest are skipped
#                In mixed and native a slice call that the launcher did not run natively fails its
#                case (the launcher falls back to Perl on its own, and such a run would pass as a
#                native one), and so does one the native helper handed to Perl itself; a run with
#                no native call at all fails too. A step that checks Perl code in this process (lib)
#                checks Perl in every mode. A case or step whose env names STORE_NATIVE_SUBS or
#                STORE_HELPER tests the routing: the mode sets neither for it. Mixed and native take
#                no --record: the recorder needs the launcher's note for itself.
#   --native-cases  run only the cases --mode native would run, with whichever helper (with
#                --record: the calls a replay of the native helper needs)
#   --record DIR call recording, with --plugin naming a test build (tools/build
#                --test-build; the shipped launcher has no recorder): every helper call writes a
#                raw capture under DIR, an absolute folder outside every git work tree
#                (STORE_RECORD_DIR, with the case's $TMP as the recorded tree); DIR/map/<n>.json
#                holds each case's placeholder values (and LSTART_TZ, the zone of its lstart
#                texts; PIDS, its pid tokens' values), DIR/calls.tsv one line per helper call
#                the runner made (tag, recorded or the reason it was not). Not recorded: steps with kill_after_ms (a killed
#                recorder would orphan the call), calls whose STORE_TEST_CLAUDE_PID names this
#                runner (the helper may check its parent is the runner; a recorder in between
#                would change that), the runner's own self-test calls (runner-self-test) and the
#                calls of a case with "test_stage": false (no-test-stage: its plugin copy holds no
#                test-stage marker, and the launcher's record mode, as every test switch, needs
#                one; a test-mode replay could not stand for such a call either). Only
#                a recorded call's run may write DIR, its launcher in the OS sandbox or not. A
#                recorded call that leaves a note that it was not recorded (STORE_RECORD_FAULT:
#                the recorder's fault and its reason, or no perl) has it moved to
#                DIR/raw/unrecorded-runner-<tag>.json, and a `# call <tag> not recorded` line
#                says so. A DIR that is a link, not a folder, unmarked and not empty, or holding
#                an earlier run is refused with exit 2 and left as it was.
#   --assume-missing LIST  test the runner as another machine sees it: the comma-separated need
#                tokens (e.g. unix-pid1,ps-lstart; an unknown token is refused, exit 255) count as
#                missing whatever this machine has,
#                and the token exact-modes makes expected file modes compare the owner write
#                bit only, as on Git for Windows' noacl mounts. With unix-pid1 the runner reads
#                no start time for pid 1 ($LSTART1); with symlinks a symlink setup action refuses,
#                as on Git for Windows. Only the runner's view changes; the helper still sees
#                this machine.
#   --known-red OS  whose known_red marks apply: windows or none (default: windows under a
#                Windows Perl, none elsewhere). A self-test hook (AT-RN-06), as --assume-missing
#                is: on the Mac, `--known-red windows` shows how a Windows run reports a mark.
#   --needs-die LIST  a self-test hook (AT-RN-11): the needs check of each comma-separated token
#                dies, as a docker-image probe child_guard refuses does, so a case shows that such a
#                case fails with the reason and the run goes on.
#   --no-sandbox-note  a nested run of this runner (every child run it starts gets it,
#                @CHILD_RUN_ARGS): the top-level run has said that this host has no OS write sandbox,
#                so the child does not say it again. Told by an argument, never by an environment
#                name: every name a child gets is one more for the HOME-GUARD checks of its
#                environment, which want no STORE_* name in a runner's.
#
# Case file (JSON): {"id", "sid"?, "tz"?, "env"?, "path_prepend"?, "needs"?: ["baseline","spec"],
#   "steps": [step...]}  or the one-step form (argv, stdin, setup, expect, then).
# Step: {"argv", "stdin" (file in the case dir or tests/fixtures/), "stdin_json", "stdin_text",
#   "env", "now", "setup": [...], "parallel": N, "kill_after_ms": N (+ "kill_signal", default KILL),
#   "outlives_step": true (a helper call that leaves a detached process the case's later steps
#   read, restart respawn's helper: its helper run starts outside the OS write sandbox, as under
#   bwrap and on Windows, after the outside checks, so reap_marked does not end what it leaves;
#   any other child of the step stays sandboxed), "expect": {...}}
# Setup actions: write (text|json|parts|bytes|lines; mode; mtime_ago_s: seconds before the real
#   clock, refused beside a fixed now unless the case's "mtime_clock" says why), touch (+ at: an
#   ISO mtime on the case clock), age (+ minutes: a file's mtime that many minutes before the real
#   clock; refused beside a fixed now like mtime_ago_s), copy, mkdir, symlink (+ to),
#   hardlink (+ to: a second name of that file), rename (+ to: a file moved over another),
#   repo (git recipe), dispatch (record fields + age_s), transcript (rows; boundary/prompt
#   shortcuts), stub (executable script), bin_mirror (links to a folder's entries, some left
#   out: a PATH without git), run (a helper call without assertions).
# Placeholders in every string: $TMP $HOME $ROOT $LEGACY (the pre-0.1.2 default root) $WATCH $SID $SID8 $PLUGIN $FIX $CASE
#   $BRAND $HOST $CLAUDE_BIN $DISP $LEGACY_DISP (the pre-0.1.2 default disposable root) $TODAY $LSTART1 (pid 1's start time, like $RUNNER_LSTART
#   in the zone of the step that uses it; lstart_var), $PLUGIN_VERSION, $STORE (the
#   real path of the staged launcher, $PLUGIN/scripts/$BRAND-store), $LAUNCH_ENV (the restart
#   launcher's env name; an env name may hold it too), plus every variable a step captured.
#   $FOREIGN_PID{N} and $DEAD_PID{N}: a pid that means another process, or no process, never the
#   runner's own (pid_tokens: N unless that collides; a JSON string that is one token alone is a
#   number); a case with a stand-in process world writes no such pid bare (pid_lint). Not the
#   scenarios runner's $DEAD_PID (tests/scenarios/README.md: a reaped child's pid, no braces).
# Additions used by the skills cases (one runner for every layer):
#   case "tmp_base": "repo"  the case's temp dir sits under the repo's git-ignored tmp/,
#                            not the system temp folder (the publish lint treats paths
#                            under /tmp, /private/tmp and /var/folders as ephemeral); its
#                            helper calls get STORE_TEST_EPHEMERAL_EXEMPT=$TMP, so a
#                            checkout under /tmp keeps that folder alone out of the lint's
#                            ephemeral paths (T-8)
#   case "tmp_base": "short" the case's temp dir sits under /tmp whatever TMPDIR is (R6: a
#                            case whose helper output depends on its path lengths)
#   case "test_stage": false  the case runs a staged copy without the test-stage marker (helper/lib/testgate.pm):
#                            the helper ignores STORE_TEST_MODE and every STORE_TEST_* switch, as in a normal run
#   case "teardown"        [setup action...]: run after the steps, also after a failed one (a mode
#                            restored, so the work dir can be removed)
#   case "tmp_norm": false   stdout_max_bytes measures stdout as it is, also outside the
#                            repo's tmp/: for a case whose helper trims its own output to a
#                            real byte size at any path length (begin's 3,072 B fit, the U-04
#                            long-path twins), where counting $TMP at $TMP_REF_BYTES would
#                            fail it under a short TMPDIR (/tmp on the Linux rows)
#   step "cwd"               the helper's working directory (default: the case's $TMP)
#   step "capture"           {VAR: "json:<dotted path>" | "re:<regex, one group>"} from stdout
#   case / step "options"  {key: value}: plugin options in $HOME/.claude/settings.json
#                            (pluginConfigs["<brand>@m"].options, merged), for file-only keys
#   rulings suites           a case whose id starts CH-, RH-, RL- or RP- runs its helper calls with
#                            CLAUDE_PLUGIN_OPTION_RULINGS_PAGES=true (the setting is off by default,
#                            verdict 8 §9) unless its text names a "rulings_pages" key; the case's
#                            and the step's env override it (rulings_suite_on); before their PostCompact the
#                            runner writes the dispatch record its marker names when there is none
#                            (seed_dispatch), unless the step says "no_dispatch": true
#   case "stage_overlay"   {"<path under plugin/>": "<file>"}: a staged copy with those files replaced
#   case "plugin_at"       "<folder>": the staged copy moved there ($PLUGIN its real path, $PLUGIN_PARENT
#                            the folder above it); setup sha_tag <text> + var: 8 hex of its sha256
#   a step without argv, lib or setup that holds a setup action runs as a setup step
#   setup: write with content | content_parts (a part {text, count}: text repeated; mode 0600
#     unless given); repo {recipe} + at;
#     git [argv] (+ cwd, env, var = stdout); bigfile + bytes (+ fill); age + minutes;
#     run (+ capture, exit)
#   expect: stdout_max_bytes (for a case in the system temp folder, each $TMP in stdout counts as
#     $TMP_REF_BYTES bytes, so the cap does not depend on how long TMPDIR is; not with
#     "tmp_norm": false);
#     stdout_utf8 (true: the whole stdout is valid UTF-8);
#     stdout_has / stdout_lacks (regexes, /m); stderr_has (regexes, /m); json_keys; json {dotted path: value |
#     {re} | {null} | {len} | {len_min} | {len_plus, total} | {present} | {max_bytes}}; files
#     has / lacks (regexes, /m), snapshot <label> (bytes and mtime) then same_bytes_as and
#     same_mtime_as <label>; tree_lacks (a folder: no file under it holds one of the regexes); {len_plus: "<dotted path>" or a list of them, total: N}: the
#     list's length plus the numbers at those paths (0 when absent) is N
# Fixture recipes (tests/fixtures/README.md), used by the AT-E cases:
#   setup: normalized_sha <path> + var (the normalized body's sha256 into $<var>);
#   setup: tempfiles <recipe> (+ tmp, record, sid); secret_files <dir> (+ record, sid);
#     write + jsonl_repeat {row, count} (then any jsonl rows); write + jsonl + jsonl_pad
#     {key (dotted), text, bytes, row} (row `row`'s key, the first row's by default, holds text
#     repeated to bytes);
#     repo_fixture <recipe> + at; paths [..] (+ sid) appends paths.jsonl rows; copy + mode
#     (+ subst: true fills the placeholders in the copied text)
#   builtin detect_tsv {tsv, sha: "template"}: expected shas over the body with {{plugin}}
#   placeholders: $SECRET{<id>} (joined corpus fragments), {{plugin}}, {{marketplace}}, $FIXTURES,
#     $TYPES (claude-code.d.ts; case "needs": ["types"] skips without it; "fixture:<path>" skips
#     while tests/fixtures/<path> is missing (a fixture not merged yet); "nocase-fs" skips
#     where the temp folder is case-sensitive; "docker-image:<ref>" skips unless a Docker daemon
#     answers and holds that image locally; "docker-image-any:<ref>|<ref>" unless it holds one;
#     "nonroot" skips the whole case when the runner
#     runs as root, its mode-free steps too, so a root run does not cover them; "unix-pid1"
#     skips unless pid 1 runs and its start time reads (the cases that stand pid 1 in for a
#     live Claude Code; MSYS has no pid 1; a case whose text uses $LSTART1 needs it without
#     saying so, uses_lstart1); "ps-lstart" skips unless the runner reads its own
#     start time (ps -o lstart, else /proc). Both are probed only under a Windows Perl ($^O
#     msys, cygwin or MSWin32); elsewhere they count as met, so a Unix host whose pid 1 or ps
#     does not read fails those cases instead of skipping them); "posix-paths" skips under a
#     Windows Perl, where a drive-letter name (C:/x, C:\x) is an absolute path and no folder
#     can be named C:, so steps that make or read one in the case folder run on macOS and
#     Linux only, and so do steps that need a drive-form setting read as no absolute path
#     (Git Bash's perl reads C:\x as /c/x, a Cygwin perl as /cygdrive/c/x). A skipped case's
#     line, `ok N - id # SKIP needs <a>,<b>`, names only the needs this machine lacks, not the
#     ones it meets. Not run (a
#     line `not ok N - id # TODO not run: needs <what> (<why>)`, counted as "not run" in the
#     summary, never as passed or skipped): "cmd:<name>" while <name> is not on PATH; a case
#     in a zone (case or step "tz", an env TZ, a builtin's args "tz") whose tz database file
#     the host lacks, "needs tzdata", with no "needs" entry, unless the zone has an exact
#     POSIX form (Etc/GMT-3 is "<+03>-3"), which its helper calls then get (host_zone);
#     "repo-tmp-off-temp" while the repo tmp folder (--repo-tmp, else <repo>/tmp), as given or
#     real, lies under a temp root the helper's sweep treats as temp (/tmp, /var/folders, with or
#     without /private): a case that needs a "repo" $TMP outside every temp root (RRP-07).
#   "tmp-off-throwaway" skips while this run's work folder lies under a throwaway folder (/tmp,
#     <repo>/tmp: tmp_off_throwaway), where a stand-in real home in a case folder is none to
#     HOME-GUARD (AT-RN-06's TMPDIR and --repo-tmp at or above a home).
#   "perl-module:<Name>" skips unless this perl loads the module <Name> (Unicode::Normalize is not on
#     the perl-base floor).
#   Git for Windows (sitting 4, T1-T6): "symlinks" skips unless symlink() makes a real link, to an
#     existing file and to a missing one (MSYS perl copies the first and fails on the second);
#     "exact-modes" skips where chmod does not set the mode stat reads back (noacl_modes: a mode
#     0000 file stays readable, a 0500 folder writable); "long-paths" skips unless git can init a
#     repository in a folder about 300 characters long (Git for Windows stops at MAX_PATH without
#     core.longpaths); "unix-os" (restart on update: macOS and Linux only) and "posix-names" (file
#     names NTFS and Git for Windows refuse, such as `*` or a newline) skip under a Windows Perl.
#     "symlinks" and "long-paths" are probed under a Windows Perl only; elsewhere they count as met.
#     A symlink setup action that makes no link (a copy) ends the case with that reason.
#     "drive-root-text" skips under a Windows Perl: a step whose store root in a drive or rooted
#     form (C:\x, \x) the helper reads through a test seam this runner's guard does not take
#     (STORE_TEST_OS, STORE_TEST_NO_CYGWIN, a planted perl's own Cygwin sub) or as root-invalid,
#     while the guard reads it as this host's own path, outside the work dirs, and refuses the
#     step (Isolate::seam_root takes STORE_TEST_CYGDRIVE alone); on macOS and Linux such a value
#     is relative text the guard reads in the case folder. "os-sandbox" skips where this host
#     has no OS write sandbox for the runner's children (Windows; a Linux without bwrap; not macOS).
#     "msys-perl" is the reverse of these: it skips unless the helper calls run Git for Windows'
#     MSYS Perl: the runner's $^O is msys and every helper call runs Perl (not_perl_alone: no
#     --helper other than perl, no --native-subs list, nothing the staged launcher routes
#     natively), as tools/lib/scenarios.py reads the same token. It is for steps
#     that check what the Perl helper does only there (cache --bar's ASCII meter outside Windows
#     Terminal, no WT_SESSION: cache.pl), so on macOS, Linux, a Cygwin or native Windows Perl and
#     a run with a native or cmd= helper they are not run.
# Case "known_red": {"windows": {"why": <why Perl fails it there>, "fails": [<regex>, ...]}}: a
#   case Perl fails on Windows for a known reason (the C:/ git toplevel, Perl's drive-path
#   limit). The case still runs everywhere; on macOS and Linux the mark does nothing, so it
#   must pass there. Where the mark applies (--known-red, and only when every helper call runs
#   Perl: no --helper or --helper perl, no --native-subs list and nothing routed natively by the
#   staged launcher; a mixed or native run reports the case as a plain failure, as a
#   scenario's known_red), a case whose every failure line matches one of the `fails` patterns
#   prints `not ok N - <id> # TODO known red on windows: <why>` with its failure lines and
#   counts as known red, not failed (exit 0 when nothing else fails); one that fails in any
#   other way too, or passes, fails (a pass: drop the mark). Each pattern names one failure
#   line: its step, its kind (stdout lacks, json, rows, a file) and the known symptom in the
#   output the line quotes (e.g. `handoff mode: private \(not-accepted\)`), never only the step
#   label. The patterns are tested on the uncut line: a line that quotes output prints it cut
#   (stdout at 1500 characters in `stdout lacks`, 400 in `stdout differs`, 300 or 200
#   elsewhere) and keeps the whole output beside the printed form, so a symptom past the cut
#   still matches and a pattern anchored at the quote's end (`"$`) reads the whole output; a
#   TODO line the mark matched only past its cut says so under it. A malformed mark fails the
#   case on every OS, before its needs are read. The same
#   shape as a scenario's known_red (tools/lib/scenarios.py), with windows the only OS key: the
#   Mac's allowed failures stay in tools/check KNOWN_RED.
# Case "mtime_clock": {"real": <why the case reads its file ages on the real clock>}: one clock
#   per case (clock_mix). A case that pins the helper clock ("now" on the case or on any step,
#   or a sequence's; STORE_TEST_NOW in the case's or a step's env; a setup "run" action's own now
#   or env; the handoff_turn_api builtin's args.now; the now or env of a step in the
#   hook_load_parity builtin's args.steps) and also dates a file from the runner's real clock (a
#   setup write with "mtime_ago_s", an "age" action, a dispatch or transcript row with "age_s" and
#   no "ts" in a step with no now on it or the case, also through a setups/ file, the teardown or
#   the setup list of a hook_load_parity step, whose now is its own: the builtin's case has none)
#   is refused with a runner error on every OS, before its needs are read (a host
#   that skips it still says so): the file's age on the case clock then moves with the real
#   date, and the case passes only until its fixture crosses a cutoff (HT-PR-04 expired
#   26 days after its pin). Date such a file on the case clock with {"touch": <path>, "at": <ISO>}. The mark
#   is for a case whose ages are read on the real clock by design (a file the helper's own writes
#   must look older or newer than, which take the real clock; a lock age the plugin measures with
#   time()); a mark on a case that does not mix the clocks, or a malformed one, fails the case
#   too. A pin ahead of the host's clock is refused whatever the mark says ("clock ahead"): every
#   file a case writes, a plain write too, takes the host's clock, so its age on the case clock
#   shrinks as the real date nears the pin (HT-TG-02 pinned 2027-06-01 and would have failed about
#   two weeks before it). Plain writes in a case with a past now stay outside the check: they read as
#   files from the case clock's future, the same way on every date. A "fixture_setup" name is
#   read with the case's plain-text vars filled in; in a case with a pin, a name the check still
#   cannot read (a placeholder only the step fills, a capture say, or no such file) is refused
#   too, so no setups file runs unchecked there: name the file as it is. A case with no pin is
#   not refused for it (setup reports a missing file when the step runs). Clock ahead is strict,
#   with no opt-in: a host whose real clock is behind a case's pin refuses that case outright.
# Step "needs": the skip tokens above for one step: a step whose needs this machine lacks is not
#   run (no options, setup or call; `#   not run here: <step> (needs ...)` under the case line,
#   and a `# steps not run here` count), and the steps after it run as they are
# One helper's checks (expect files and rows): an entry with "helper": "perl" and "why": <reason>
#   holds for the Perl helper alone, one with "helper": "native" for the native one. Under --mode
#   mixed and native an entry for the other helper is left out when the launcher's note says which
#   one ran the step's calls; every other check of the step counts, and a `not checked` line names
#   each one left out of a native call. Without such a note (every other run) the calls count as
#   Perl's.
# Step "hands_over": <why>: the native helper leaves this call to Perl by design (a user's pattern
#   not on its list, native/README.md). Under --mode mixed and native a call of the slice must then
#   have been handed over and answered by Perl, and fails when the native helper answered it; with
#   no such field a hand-over fails. In every other run, and for a call Perl gets anyway, it says
#   nothing. The step's checks are Perl's.
# Expected file modes (expect files mode): under a Windows Perl whose chmod does not set the
#   mode stat reads back (Git for Windows' noacl mounts), only the owner write bit is compared,
#   and the run ends with a `# modes compared by the owner write bit only` count
# Setup: sha256_text <text> + var: $<var> = the sha256 of the text's UTF-8 bytes (no outside tool)
# Isolation (an earlier incident: a planted hook run with the real HOME wiped a user's
#   settings; the rule is tests/helper/Isolate.pm's, shared with the watch driver): this runner
#   never lends the account's home to anything it runs. Two layers hold it.
#   The OS write sandbox (macOS sandbox-exec; Linux bwrap where it runs; sandboxed): every child
#   but a nested run of this runner and its own tools (ps and docker by the absolute path found at
#   start, canary-baseline) starts inside it, on macOS a helper run too. A helper run is a start
#   whose argv[0] is, by identity (stat), a launcher this runner staged itself (the run's stage,
#   the case's manifest or consent copy) or the --helper cmd= program (runs_helper): no name or
#   word decides it, so a shell that runs a launcher, a case's own launcher copy, a stage_overlay
#   copy (the case's code) or a stub named like one is no helper run. A sandboxed child may write
#   files only in its case's own folder (outside a case: the run's work dirs; a helper run the
#   --record folder too), never in this run's top folder, stage, stub folder, own home or temp
#   folder, nor in the plugin copies this runner staged in the case folder (the code a helper
#   run starts), may not ioctl a terminal, opens no socket, runs none of the programs that ask
#   launchd or another app to act for it (Isolate @NO_EXEC), and starts in its own session: when
#   it ends, every process it left there is killed (reap; bwrap ends them itself), and so is every
#   process of its sandbox that left the session (setsid, or a posix_spawn that starts a new
#   session or group): each sandbox profile holds the run's mark, a file it may not read
#   (Isolate::sandbox_mark), and after each step reap_marked kills every process of this account
#   whose sandbox has that mark, so none outlives its step to race a later check or one of this
#   runner's own writes. A run that a signal ends mid-step (INT, TERM, HUP: from outside, or sent
#   by a sandboxed child) does the same before its END removes anything (cleanup, reap_left), and
#   the removal enters each folder by chdir, checked by dev and inode (_rm_tree), so a folder
#   swapped for a link is never walked. That holds, for those children, what no text rule reads:
#   a path split across shell code, a stub's or script's body, a link a child makes. On macOS the
#   profile starts the set-uid ps (which macOS will not start inside a sandbox, and the helper
#   reads process start times and parents with) out of the sandbox, and nothing else
#   (Isolate @OUT_EXEC): so the helper runs in it too, and so does every program it starts (perl
#   as its launcher finds it on a case's PATH, a case's stub, a git hook or core.fsmonitor in a
#   case's repo, a queue_cmd) and any code its launcher is pointed at ($HELPER_SANDBOXED,
#   Isolate::helper_in_sandbox). Under bwrap a helper run stays outside (its pid namespace would
#   hide the pids the helper reads); before each start outside the sandbox, every link in the case
#   folder must resolve inside the work dirs and the files this runner staged must be as staged
#   (trusted_guard), and no sandboxed child runs beside a helper run on any OS: a parallel step
#   that holds a helper run and a sandboxed child is refused before either starts (invoke), since
#   the child could put a link where a helper outside writes (its trace file) after those checks;
#   a sandboxed child of an earlier step is gone by then (reap, reap_marked). Windows has no such
#   sandbox: there the text rule below is the only layer (the helper runs and this runner's own
#   tools get the outside checks; any other child could write there as it likes, and so could a
#   program a helper run starts), and this runner says so once on stderr.
#   The text rule: once its work dir exists it moves its own environment to a temp home (HOME,
#   USERPROFILE where it can spell it: $RUN_TMP/home; TMPDIR $RUN_TMP/tmp; XDG_CONFIG_HOME goes, as
#   HOME-GUARD drops every XDG_* name, so a child reads $RUN_TMP/home/.config by its HOME), drops
#   CLAUDE_CONFIG_DIR, CLAUDECODE and every other CLAUDE_* and ANTHROPIC_* name and every value
#   that names a path in a real home outside this checkout, and puts a stub `claude` first on PATH
#   (it appends to $RUN_TMP/stub-bin/claude-called and exits 1), so in-process lib steps and every
#   util::run child see the temp home too. Every child (helper calls, setup commands, util::run
#   calls, nested runs of this runner) passes child_guard first: it dies, before anything starts,
#   when the child would have no HOME (on Windows no USERPROFILE either), or a HOME, USERPROFILE,
#   XDG_CONFIG_HOME or CLAUDE_CONFIG_DIR with a . or .. part, with any form (as written, or its
#   real path) outside this run's own work dirs (a case's "$TMP/cfg" is inside them), or that is
#   a real home or lies in a real home's .claude or .config by identity (stat: letter case and
#   links do not matter); when a write root it is given lies outside the work dirs or holds a
#   link out of them: each is read as the helper reads it (`~` from the child's HOME, a relative
#   one against its cwd, `..` by text) from every place the helper reads one (Isolate's
#   write_roots: the helper's dir options as CLAUDE_PLUGIN_OPTION_<KEY>, as any flag spelling,
#   `--f v` or `--f=v`, in the settings file and as the manifest's default, its file options there
#   held by the real-home rule;
#   CLAUDE_PLUGIN_DATA, STORE_RECORD_DIR, STORE_TEST_TRACE, STORE_TEST_ANSWER_OUT (a file
#   the native helper makes), STORE_RECORD_NOTE (a file the launcher
#   makes in test mode), STORE_RECORD_FAULT (one the recorder makes), GIT_DIR, GIT_WORK_TREE and
#   git's other repository places; --to, --out, --dir); when its cwd lies in a repository whose
#   gitfile, commondir, core.worktree or include.path leads out of them; when any other env value
#   (PATH's own folders are read, not written), argv word (either one relative read from the cwd
#   as the helper reads a path, a piece
#   after `=`, `,`, a quote or a blank too) or cwd names a path in a real home outside the work dirs
#   and the read-only checkout, fixtures, --plugin tree and --helper cmd= words; and when argv
#   starts the real Claude Code binary, has a first claude on PATH that is the real one (or no stub
#   outside the work dirs), or names in any env value, PATH part or argv word (a relative one read
#   from the cwd) a path in a real home's .claude or .config, unless the case needs "claude" (then
#   the real-home rule for other values is off too; the write roots still hold). $CLAUDE_BIN is
#   filled only for a case or step that needs "claude". On MSYS a helper call gets USERPROFILE, the
#   Windows spelling of its HOME, and a drive-form value (C:\x) is read in its POSIX spelling (one
#   with none is refused). Paths are compared by their real path too (every link on the way
#   followed, a dangling one as well): a link under a child's HOME, USERPROFILE, XDG_CONFIG_HOME or
#   CLAUDE_CONFIG_DIR (HOME/.claude to a real .claude) must resolve inside the work dirs, and so
#   must any env value, PATH part, argv word or cwd that lies in them by its text. This is a text
#   rule: it reads env values, argv words and the helper's settings and manifest files, not shell
#   code or a script's body, so it alone does not hold a child that builds a path at run time.
#   A case's vars, captures and setup vars never set this runner's own names (%OWN_VARS: $TMP,
#   $PLUGIN, $STORE and the rest).
#   This runner's own writes hold the same rule (write_guard, link_guard: Isolate's path_problems
#   and link_problems): every path a setup step writes, makes, copies or appends to, touches or
#   ages (write, copy, append, mkdir, stub, touch, age, bigfile, transcript, tempfiles, repo,
#   repo_fixture, dispatch, paths, a git step's cwd and each -C, --git-dir, --work-tree and
#   -c core.worktree it gives), the options' settings.json, a stage overlay and every lib-step
#   argument that names a path (a nested value too; all but the read-only ones lib_nowrite lists)
#   must be absolute and lie in the work dirs by its text and its real path, and a symlink step's
#   own place and its target must too, so a link out of them is refused when it is made and when
#   a write would go through it. A file write opens without following a link at its last part
#   and is checked after the open to be the file at its real path in the work dirs
#   (open_guarded); a regular file with more than one name (st_nlink > 1) is written through, by
#   a setup step or as a child's write root or under one, only when every one of its names lies
#   in the work dirs (Isolate's hardlink_problems: a hard link to a real file passes every link
#   check, so it is refused, while a file the run linked inside them, the helper's link() lock
#   fallback, passes), and the tree checks of a home, a write root and the case folder report one
#   too; a child's output files are opened without following one either. A setup git
#   command finds no repository above the work dirs (GIT_CEILING_DIRECTORIES) and none they lead
#   out to (Isolate::git_problems). --record refuses a real home and a folder in a real .claude or
#   .config, and the files this runner writes there itself (map/<n>.json, calls.tsv) go through
#   open_guarded with that folder as the root (record_write), since a helper run may write there.
#   Setup writes are held per path (above). A lib step runs this runner's own code and the
#   helper's library in-process, outside the OS sandbox, so it gets what a start outside the
#   sandbox gets, before anything of it runs (inproc_guard): every link in the case folder and
#   the --record folder resolves inside the work dirs, no file there has a name outside them, and
#   the staged files are as staged; a folder there that cannot be listed (a sandboxed step's
#   chmod 0300) is refused too, since a link in it would go unseen. Every path argument of a lib
#   step lies in its own case folder (lib_arg_guard), never in another case's (a failed case's
#   folder stays for the rest of the run), so the folder checked is the one its code writes in.
#   A link or hard link an earlier sandboxed step left there (or, with no sandbox, any earlier
#   child) is so never written through, whichever file the step's code opens. The files a lib
#   step's own code writes go through write_text, open_guarded or write_guard as well. The lib
#   step child_guard (in AT-RN-runner-hygiene) shows each form refused, and, where the sandbox
#   runs, each text-blind form kept from writing outside; AT-RN-08 plants a link for a lib step
#   to write through (one a log append follows, one a child run's output goes to), one inside
#   a folder no one can list, and one in an earlier failed case's folder that a later case's lib step names.
#   builtin hook_lazy_audit {}: main.pl's per-event library sets (the staged copy) hold every library whose
#     package variables or `defined &` guards a loaded library, the watcher or the event's path in
#     cmd/hook.pl refers to (T-12)
#   builtin hook_load_parity {steps, tz, inc_lacks, lazy_loads}: hook calls run with main.pl's per-event
#     sets and with every core library (STORE_TEST_LAZY=full) leave the same stdout and rows (T-12)
#   builtin perl_loads {dir, calls, allow {module: why}, refuse}: the perl modules each named call's
#     process loaded (main.pl's STORE_TEST_PERL_INC_OUT files, <dir>/<call>.txt) are all on the
#     allowlist, and no refused module is on it (HOOK-LAZY-02)
#   builtin junk_paths {table}: begin's cut_prefix and junk_path (the staged copy) over each row of the
#     junk-path table (tests/fixtures/paths/junk-paths.json: path, as, junk), as the mod's units.test.ts reads it
#   builtin begin_fit {reply, found, all, unread, pad {key, to}, json, min_bytes, max_bytes}: begin's _fit
#     (the staged copy) over a fixed reply, independent of the temp folder's path
#   builtin hold_parity {file, lists {<const name>: job | user | none}, min}: copies::_hold_of (the
#     staged copy) over each named string array of a TS test file in the staged plugin
#   builtin shared_cases {file, list, kind: left | asks, min}: the rows of one const array of a TS test
#     file in the staged plugin, one JSON object per line, checked with the helper's twin of what the
#     TS test checks (the staged copies): left: copies::lane_left over the summary the row describes;
#     asks: gsd::_asks over its `answer`
#   builtin copy_status {rows [{summary, want}]}: copies::copy_status (the staged copy) over each
#     fixed summary text, as lane.test.ts reads the same summaries with lane.ts
#   builtin settings_view {home, common}: settings::view (the staged copy) against the staged
#     manifest: a row per userConfig key in one section, its title, default, min and max the
#     manifest's; with `common` [keys], each row's tier common when listed, else advanced
#   builtin id_ranges {rows [{text, kinds, max, cli, ids}], expand [{text, have, ids, bad}], bytes
#     [{line, match}]}: lib/idrange.pm (the staged copy): the ids one range names ([] for no range),
#     the ids and bad tokens of a command-line list, and the byte form's first match in a line
#     (null for none), which must equal the character form's
#   builtin ledger_line_ids {rows [{line, ids, kind, defines, retired}]}: ledger::line_ids (the staged
#     copy, with the spec's fold line and carry tag) over each fixed line; kind null for no kind
#   builtin person_classes {lead [{text, owner}], names [{text, names}]}: transcript::person_input
#     over a user row of origin human holding each text (owner: counted as the owner's typing), and
#     skills::approvals::_names_something over each text (the staged copies)
#   builtin rulings_parse {rows [{text, values ["<n> <unit>"], subject [words], limit, stamp}]}: the
#     rulings index's parsers (lib/rulings.pm, the staged copy) over each fixed ruling line; a key
#     left out is not checked
#   builtin rulings_build {docs [{name, date, kind, body, carried, foreign}], rows [{id, <field>…}],
#     absent [ids], supersede [{old, by}], reused [{id, texts}], open_q [ids]}: rulings::build (the
#     staged copy) over fixed documents, each listed row's fields as given (a field left out is not
#     checked), the absent ids not indexed, and the supersede, reused and open_q lists exactly; pins
#     [{id, quote, question, prov, at, last, qa, ctx}] are the check results the build reads (keyed by
#     rulings::pin_key of the quote and its question; ctx left out is `plain`, the words of a plain
#     order message);
#     index {key: value} compares each index-level field (pairs, retired, drift, unpinned …) whole
# Hosts for 0.1.0 (this runner and the watch driver, as a normal user, never as root):
#   macOS, and the Linux images debian:bookworm-slim + git, fedora:latest +
#   git and alpine:latest + perl git. None of the three has make, procps ps or
#   file; fedora and alpine have no shasum, fedora no cmp, alpine no tz database; debian and
#   alpine have no python3. No case needs make, shasum or cmp; a case that needs python3 or
#   the tz database prints a `not run` line there (AT-WB-07, AT-WB-13 on debian and alpine;
#   AT-TS-03 on alpine). HT-WA-03 needs the wait helper to read a pid's start time without
#   ps. Other rows are not checked with the full suite.
# The secret corpus rule: text that looks like a secret is given as "parts" and joined
# here, so no file in the repo holds a whole token-shaped string.
use strict;
use warnings;
use File::Basename ();
use Cwd ();
use POSIX ();
use Fcntl qw(O_WRONLY O_CREAT O_TRUNC);
# a link at a path this runner opens for writing is not followed, where the OS has the flag
use constant NOFOLLOW => eval { Fcntl::O_NOFOLLOW() } // 0;

my $HERE;
BEGIN { $HERE = File::Basename::dirname(Cwd::abs_path(__FILE__)) }
my $REPO = Cwd::abs_path("$HERE/../..");
use lib Cwd::abs_path(File::Basename::dirname(Cwd::abs_path(__FILE__)) . '/../../plugin/helper/lib');
require "util.pm";
# the helper libraries this process loads (builtins) have no staged root: this runner stands in for the
# test-stage marker in its own process (lib/testgate.pm); its helper calls run a staged copy that holds it
{ no warnings "once"; $testgate::IN_PROCESS = 1 }
require "jsonc.pm";
require "sha.pm";
# before anything changes %ENV: it reads the real homes and Claude Code binaries as it loads
require "$HERE/Isolate.pm";

# HOME-GUARD (0.1.2): a kit test elsewhere ran a planted hook with the real HOME and wiped
# ~/.claude/settings.json to "{}" (lib/settings_write.pm writes
# ${CLAUDE_CONFIG_DIR:-$HOME/.claude}/settings.json). The guard is tests/helper/homeguard.pm,
# shared with the watch driver; the real folders are read once, here, before anything is
# localised: HOME as given and the account's home (getpwuid), each by real path, the
# CLAUDE_CONFIG_DIR and the state folders given (XDG_STATE_HOME, CLAUDE_PLUGIN_DATA, ...:
# homeguard::PATH_VARS). A TMPDIR that is relative, has a `..` part, lies at or under a real
# config or state folder or at or above a real home ends the run there, exit 2, before anything is
# written (the run dir, the staged plugin and the case folders would land in it). Then the
# caller's Claude Code, XDG, helper, git and shell start-up variables go (homeguard::drop_env: a
# runner started in a Claude Code session or a plugin hook passes no CLAUDE_PLUGIN_DATA,
# XDG_STATE_HOME, CLAUDE_PLUGIN_OPTION_* or STORE_TEST_* (but a STORE_TEST_RULINGS_CHECK_MS of digits, which each
# helper call gets under its case's and step's own env) to a builtin run in-process or a command
# it starts, one started from a git hook no GIT_DIR or GIT_INDEX_FILE to the fixture git commands,
# and none passes a BASH_ENV, ENV or ZDOTDIR; a helper call's environment is built fresh anyway,
# child_env). Once its run dir exists the runner itself runs with a temp HOME ($RUN_TMP/home),
# each case with its own $HOME (run_case), and home_guard() checks the environment of every child
# it starts before the fork, and of the case before each of the runner's own writes under the case
# HOME (write_options, setup) and each builtin: HOME, CLAUDE_CONFIG_DIR, the state folders and
# every link under them (homeguard::check). What a case passes a child in its arguments or stdin
# is not read.
require "$HERE/homeguard.pm";
eval { homeguard::init(); 1 } or do { print STDERR $@; exit 2 };
# the docker config folder of the real HOME, read for its endpoint once (docker_endpoint, below:
# only when no DOCKER_CONFIG is given, which the children then read themselves)
my $DOCKER_CONFIG_DIR = defined $ENV{HOME} && $ENV{HOME} =~ m{\A/} ? "$ENV{HOME}/.docker" : undef;
# (round 24, lane B's round-23 item 3, the root's long-term option: the one STORE_* name the runner keeps is an outer
# STORE_TEST_RULINGS_CHECK_MS, the rulings check's deadline in test mode, digits only; child_env passes it to every
# helper call under the case's and the step's own env, which win, so a deadline-class rerun with a real 30,000 ms check
# needs no edit of the cases. RP-174a-c)
my $OUTER_CHECK_MS = defined $ENV{STORE_TEST_RULINGS_CHECK_MS} && $ENV{STORE_TEST_RULINGS_CHECK_MS} =~ /\A[0-9]{1,5}\z/
                   ? $ENV{STORE_TEST_RULINGS_CHECK_MS} : undef;
homeguard::drop_env(\%ENV);
my ($REAL_HOME, $REAL_CONFIG_DIR, $ACCOUNT_HOME) = @homeguard::REAL{qw(home config_dir account)};

# Messages hold characters (decoded case text and helper output); raw bytes are
# decoded before they are printed (see say_raw), so nothing prints "Wide character".
binmode(STDOUT, ':encoding(UTF-8)');
binmode(STDERR, ':encoding(UTF-8)');

# BH-6: the work dirs go as soon as they are not needed. A
# passing case's c<N> is removed when it passes; at the end a failing run keeps only the
# failed cases' c<N> and stage/ (`# kept:`); a run that dies or is killed (INT, TERM,
# HUP) cleans up the same way in END. Only this process cleans: forked children never do.
# A kept work dir keeps no test-stage marker (strip_stage_marks): its staged copies are for a look only.
my $OWNER_PID = $$;
# the homes this runner must never lend to a child: the HOME (and USERPROFILE) it started with
# and the account's own home (Isolate.pm, read as it loaded)
our @REAL_HOMES = do { no warnings q(once); @Isolate::REAL_HOMES };
# a case that needs "claude" may start the real Claude Code binary (run_case sets it)
our $CASE_CLAUDE = 0;
my ($RUN_TMP, $REPO_TMP, $SHORT_TMP, $CLEANED, @FAILED_DIRS, %KIDS);
# the sandboxed children still to reap (spawn, reap): pid => 1
our %SESSIONS;
# what an argument, and the name of an environment variable, of a child may not hold under --part pc
our $PART_WORD_RE = qr/claude|anthropic/i;
our $PART_NAME_RE = qr/\A(?:CLAUDE|ANTHROPIC_|TC_)/;
# R6: a stdout byte cap (stdout_max_bytes) of a case outside the repo's
# tmp/ counts each of its $TMP paths as this many bytes: the length of a case folder under macOS's
# default temp folder (/private/var/folders/<2>/<30>/T/store-h-<pid>-<6 hex>/c<N>, 77 to 82
# bytes), where the caps were sized. A long TMPDIR then no longer fails a cap, and a short one
# (/tmp) no longer hides an overrun. Cases under the repo's tmp/ (tmp_base "repo") are measured as
# they are. A case whose helper output itself depends on its path lengths runs with tmp_base
# "short" (under /tmp, whatever TMPDIR is) or "repo". A case whose helper trims its output to a
# real byte size at any path length (begin's 3,072 B fit, the U-04 long-path twins) sets
# "tmp_norm": false and is measured as it is: with $TMP counted at 82 bytes, a short $TMP (about
# 27 bytes on the Linux rows) put a reply trimmed to its real 3,072 B over the cap.
our $TMP_REF_BYTES = 82;
my ($FILTER, $KEEP, $VERBOSE, $PLUGIN_SRC, $REPO_TMP_BASE, $REPO_TMP_GIVEN, $FIXTURES_DIR, @ARGS);
my ($HELPER, $NATIVE_SUBS, $MODE, $NATIVE_BIN);
# the ported commands, --mode's default (tools/lib/test_native_check.py holds it to cmd/mod.rs PORTED)
our @NATIVE_SLICE = qw(auto begin cache checkpoint claim dispatch evidence handoff handoff-state handoff-turn heal-check hook ident inventory lane locate log measure migrate notice pin prev-copy project prune publish queue queue-add receipt reconcile report restart restore-evidence risk save-copy settings smoke stamp stash status sweep trial-measure trial-save usage verify wait watch);
# --mode mixed and native: the calls that ran natively and in Perl, and what the case in flight's
# calls did against the mode (native_note)
our ($RAN_NATIVE, $RAN_PERL, @NOT_NATIVE) = (0, 0);
# sandbox_note: set once this process has said the host has no OS write sandbox, or was told
# (--no-sandbox-note) that its top-level run did; a variable of this process, never an
# environment name (drop_env took every STORE_* name, and the HOME-GUARD checks of a runner's
# environment, runner_env and home_guard's, refuse one there)
our $SANDBOX_NOTED;
# the words a child run of this runner gets after run.pl, before its own: the top-level run has
# given the sandbox note (sandbox_note)
our @CHILD_RUN_ARGS = ('--no-sandbox-note');
# the notes of the case in flight (case_note) while $NOTES_HELD, and that case's `N - id`
our ($NOTES_HELD, @CASE_NOTES, $CASE_IN_FLIGHT);
# --record's folder and the helper calls this run made (tag, state); our: the record-root self-test
# (record_root_plants) gives both its own for a moment
our ($RECORD, @CALLS);
# a reason the helper calls invoke() makes are not recorded (not-recorded:<reason>): set (local) by
# a runner self-test whose calls test the runner, not the helper's contract
our $CALLS_NOT_RECORDED;
my ($SHARD_K, $SHARD_N);
# --part, --neutral-env and --list; what part_guard refused in the case in flight
my ($PART, $NEUTRAL_ENV, $LIST);
# --native-cases: only the cases --mode native would run
my $NATIVE_CASES;
our @PART_REFUSED;
# --assume-missing tokens; owner-write-bit mode compares made (noacl_modes), for the summary line
my %ASSUME_MISSING;
my %NEEDS_DIE;
my $KNOWN_RED_OS;
# owner-write-bit mode compares made (noacl_modes), for the `# modes compared` summary line
my $NOACL_CHECKS = 0;
$SIG{$_} = sub { exit 130 } for qw(INT TERM HUP);
# the temp root this runner started with (its work dir's parent: R5; children get a temp root in
# the work dir)
my $SYS_TMPDIR = $ENV{TMPDIR};
END {
    my $code = $?;
    # a run stopped in a case (a signal: exit 130) prints the notes that case held for its case
    # line, which never comes, under a run-level line that names the case
    if (defined $OWNER_PID && $$ == $OWNER_PID && $NOTES_HELD && @CASE_NOTES) {
        print "# stopped in case $CASE_IN_FLIGHT; its notes so far:\n", @CASE_NOTES;
        @CASE_NOTES = ();
    }
    cleanup() if defined $OWNER_PID && $$ == $OWNER_PID;
    $? = $code;
}

while (@ARGV) {
    my $a = shift @ARGV;
    if ($a eq '--filter') { $FILTER = shift @ARGV; next }
    if ($a eq '--shard') {
        my $s = shift @ARGV // '';
        ($SHARD_K, $SHARD_N) = $s =~ m{\A([1-9][0-9]*)/([1-9][0-9]*)\z};
        if (!defined $SHARD_N || $SHARD_K > $SHARD_N) { print STDERR "run.pl: --shard wants K/N with 1 <= K <= N, not '$s'\n"; exit 2 }
        next;
    }
    if ($a eq '--part') {
        $PART = shift @ARGV // '';
        if ($PART !~ /\A(?:pc|mac)\z/) { print STDERR "run.pl: --part is pc or mac, not '$PART'\n"; exit 2 }
        next;
    }
    if ($a eq '--neutral-env') { $NEUTRAL_ENV = 1; next }
    if ($a eq '--list') { $LIST = 1; next }
    if ($a eq '--keep') { $KEEP = 1; next }
    if ($a eq '-v') { $VERBOSE = 1; next }
    if ($a eq '--no-sandbox-note') { $SANDBOX_NOTED = 1; next }
    # Self-test hooks (AT-RN-04, AT-RN-05): stage another plugin tree; use another folder
    # in place of <repo>/tmp for tmp_base "repo" cases.
    if ($a eq '--plugin') { $PLUGIN_SRC = shift @ARGV; next }
    if ($a eq '--repo-tmp') { $REPO_TMP_BASE = shift @ARGV; $REPO_TMP_GIVEN = 1; next }
    # Check a fixture set before it merges: read tests/fixtures/ from DIR (an export of
    # that branch's tests/fixtures), for "fixture:" needs, $FIX, $FIXTURES, stdin and copy sources.
    if ($a eq '--fixtures') { $FIXTURES_DIR = Cwd::abs_path(shift @ARGV); next }
    if ($a eq '--helper') { $HELPER = shift @ARGV; next }
    if ($a eq '--native-subs') { $NATIVE_SUBS = shift @ARGV; next }
    if ($a eq '--native-bin') { $NATIVE_BIN = shift @ARGV // ''; next }
    if ($a eq '--mode') { $MODE = shift @ARGV // ''; next }
    if ($a eq '--native-cases') { $NATIVE_CASES = 1; next }
    if ($a eq '--record') { $RECORD = shift @ARGV; next }
    if ($a eq '--assume-missing') { $ASSUME_MISSING{$_} = 1 for grep { length } split /,/, (shift @ARGV // ''); next }
    if ($a eq '--known-red') { $KNOWN_RED_OS = shift @ARGV // ''; next }
    if ($a eq '--needs-die') { $NEEDS_DIE{$_} = 1 for grep { length } split /,/, (shift @ARGV // ''); next }
    push @ARGS, $a;
}
die "run.pl: --known-red is windows or none\n" if defined $KNOWN_RED_OS && $KNOWN_RED_OS !~ /\A(?:windows|none)\z/;
# --assume-missing takes the need tokens missing_needs and the case check read (a case's unknown
# token counts as met, so a stale or misspelt one here would test nothing: refused instead)
our @NEED_TOKENS = qw(baseline claude docker darwin corpus types nocase-fs posix-paths unix-pid1 ps-lstart symlinks
                      exact-modes long-paths unix-os posix-names nonroot repo-tmp-off-temp drive-root-text os-sandbox
                      msys-perl tmp-off-throwaway);
for my $t (sort keys %ASSUME_MISSING) {
    next if grep({ $_ eq $t } @NEED_TOKENS) || $t =~ /\A(?:docker-image|docker-image-any|perl-module|fixture):./;
    die "run.pl: --assume-missing: $t is no need token (" . join(', ', @NEED_TOKENS) . ", docker-image:<name>, docker-image-any:<a|b>, perl-module:<name>, fixture:<path>)\n";
}
$MODE = 'perl' unless defined $MODE || defined $HELPER || defined $NATIVE_SUBS || defined $NATIVE_BIN;
die "run.pl: --helper is perl, native, stub or cmd=<argv prefix>\n"
    if defined $HELPER && $HELPER !~ /\A(?:perl|native|stub|cmd=\S.*)\z/s;
if (defined $MODE) {
    my $bad = $MODE !~ /\A(?:perl|mixed|native)\z/ ? '--mode is perl, mixed or native'
        : defined $HELPER ? '--mode picks the helper itself: drop --helper'
        : $MODE eq 'perl' && (defined $NATIVE_BIN || defined $NATIVE_SUBS) ? '--mode perl runs no native helper: drop --native-bin and --native-subs'
        : $MODE ne 'perl' && defined $RECORD ? "--mode $MODE reads the launcher's note, which the recorder takes: drop --record"
        : $MODE ne 'perl' && !defined $NATIVE_BIN ? "--mode $MODE needs --native-bin FILE"
        : $MODE ne 'perl' && defined $NATIVE_SUBS && $NATIVE_SUBS !~ /\S/ ? "--mode $MODE needs a subcommand in --native-subs" : undef;
    if (defined $bad) { print STDERR "run.pl: $bad\n"; exit 2 }
    $HELPER = $MODE if $MODE ne 'mixed';
    @NATIVE_SLICE = split ' ', $NATIVE_SUBS if defined $NATIVE_SUBS;
    $NATIVE_SUBS = $MODE eq 'mixed' ? join(' ', @NATIVE_SLICE) : undef;
}
if (defined $NATIVE_BIN) {
    if (($HELPER // '') =~ /\A(?:perl|stub|cmd=)/) { print STDERR "run.pl: --native-bin is no use with --helper $HELPER\n"; exit 2 }
    if (!-f $NATIVE_BIN || !-x _) { print STDERR "run.pl: --native-bin $NATIVE_BIN is no program\n"; exit 2 }
    $NATIVE_BIN = Cwd::abs_path($NATIVE_BIN);
}
# refuse_record(text): a --record folder this run must not use; exit 2 (not die, whose exit
# status is whatever errno happens to be).
sub refuse_record { print STDERR "run.pl: --record $_[0]\n"; exit 2 }
if (defined $RECORD) {
    # The recorder writes only into a folder that is new, empty or marked (.store-record-dir):
    # this runner marks its own folder before it adds map/ there. Never a real home, nor a folder
    # in a real home's .claude or .config (by identity of each folder up, as written and by its
    # real path): `--record ~/.claude/rec` is refused before anything is made.
    {
        my $rp = $RECORD =~ m{\A/} ? $RECORD : (Cwd::getcwd() // '.') . "/$RECORD";
        for my $form ($rp, Isolate::real_path($rp) // ()) {
            refuse_record("$RECORD is a real home") if Isolate::is_real_home($form);
            my $c = Isolate::_in_real_config($form);
            refuse_record("$RECORD lies in the real $c") if defined $c;
        }
    }
    my $mark = "$RECORD/.store-record-dir";
    if (-e $RECORD) {
        refuse_record("$RECORD is a link or not a folder") if -l $RECORD || !-d $RECORD;
        opendir(my $dh, $RECORD) or refuse_record("$RECORD: $!");
        my @e = grep { $_ ne '.' && $_ ne '..' } readdir $dh;
        closedir $dh;
        refuse_record("$RECORD is not empty and has no .store-record-dir mark") if @e && !(-f $mark && !-l $mark);
        # A second run into the same folder would replace map/<n>.json and calls.tsv while the
        # first run's raw captures stay, and the converter would read them with the wrong map.
        for my $sub ('raw', 'map') {
            next unless -d "$RECORD/$sub";
            opendir(my $sh, "$RECORD/$sub") or refuse_record("$RECORD/$sub: $!");
            my @f = grep { /\.json\z/ } readdir $sh;
            closedir $sh;
            refuse_record("$RECORD already holds an earlier run ($sub/ is not empty): use a new folder") if @f;
        }
        refuse_record("$RECORD already holds an earlier run (calls.tsv): use a new folder") if -e "$RECORD/calls.tsv";
    }
    util::mkdir_p($RECORD);
    util::write_atomic($mark, "raw captures of the call recorder (tests/helper/run.pl --record)\n", 0600) unless -f $mark;
    util::mkdir_p("$RECORD/map");
    $RECORD = Cwd::abs_path($RECORD);
    # a helper run may write here (its recorder's raw captures): a writable root, pinned
    Isolate::pin_root($RECORD);
}
$NEUTRAL_ENV = 1 if ($PART // '') eq 'pc';
if ($NEUTRAL_ENV) {
    my $bad = defined $HELPER && $HELPER ne 'perl' ? "--helper $HELPER" : defined $NATIVE_SUBS ? '--native-subs'
        : defined $NATIVE_BIN ? '--native-bin' : defined $RECORD ? '--record' : undef;
    if (defined $bad) { print STDERR "run.pl: $bad does not go with neutral option names (--neutral-env, --part pc): Perl alone reads them\n"; exit 2 }
}
# under --part pc a TC_* name this run was started with goes, as homeguard::drop_env took the others
if (($PART // '') eq 'pc') { delete @ENV{ grep { /\ATC_/ } keys %ENV } }
@ARGS = ("$HERE/../launcher/stub-cases") if !@ARGS && ($HELPER // '') eq 'stub';
@ARGS = ("$HERE/cases") unless @ARGS;
$REPO_TMP_BASE //= "$REPO/tmp";
$FIXTURES_DIR //= "$REPO/tests/fixtures";
# a trailing slash goes, never the first character: `/` and `//` stay a folder above every home
$REPO_TMP_BASE =~ s{(?<=.)/+\z}{};
# A --repo-tmp folder (the Windows kit's w/rt, tools/check BT-02's outer tmp/: a folder outside
# this checkout, under the user's home when the checkout is) is where this run makes its
# tmp_base "repo" work dir: pinned when that is made (repo_tmp), and named by a child as the
# read-only checkout is (readonly_roots: git's GIT_CEILING_DIRECTORIES is its real path, and a
# nested run gets it as its --repo-tmp word), never a write root itself. So it is refused before
# anything is made when it is a link, a real home, in a real .claude or .config, or holds a real
# home (Isolate::work_base_problems): naming it must not open the real-home rule. It is checked,
# made and pinned in one spelling, the one given: an empty one, and one with a `.` or `..` part
# (which the OS reads from a link's target, not by text), are refused too. A relative one is read
# against the cwd (a physical path). The default, <repo>/tmp, lies in the checkout and keeps
# that rule.
homeguard::add_throwaway("$REPO/tmp");
if ($REPO_TMP_GIVEN) {
    $REPO_TMP_BASE = (Cwd::getcwd() // '/') . "/$REPO_TMP_BASE"
        unless $REPO_TMP_BASE eq '' || $REPO_TMP_BASE =~ m{\A/} || $REPO_TMP_BASE =~ m{\A[A-Za-z]:[\\/]};
    # HOME-GUARD's rule first (its message is the one AT-RN-06 reads), then Isolate's
    eval { homeguard::add_temp_root($REPO_TMP_BASE); 1 } or do { print STDERR $@; exit 2 };
    refuse_repo_tmp($REPO_TMP_BASE);
    # no `.` or `..` part is left: only doubled slashes go
    $REPO_TMP_BASE = Isolate::_lexnorm($REPO_TMP_BASE) if $REPO_TMP_BASE =~ m{\A/};
}
# refuse_repo_tmp(dir): exit 2 (as refuse_record) when dir may not be a --repo-tmp folder
sub refuse_repo_tmp {
    my ($d) = @_;
    my $why = Isolate::work_base_problems($d);
    return unless @$why;
    print STDERR "run.pl: --repo-tmp refused: " . join('; ', @$why) . "\n";
    exit 2;
}
# HOME-GUARD: a case's HOME and CLAUDE_CONFIG_DIR may also lie under the repo's tmp/ (tmp_base
# "repo"; --repo-tmp), beside the start TMPDIR, /tmp and the host's (homeguard::HOST_TEMP); one
# at or under a real config or state folder or at or above a real home ends the run, exit 2,
# before anything is written there
# (a home under the repo's own tmp/ is a case HOME of an outer run, a throwaway one: a child run
# of a case under tmp/ adds tmp/ as a temp root over it)
eval { homeguard::add_temp_root($REPO_TMP_BASE); 1 } or do { print STDERR $@; exit 2 } unless $REPO_TMP_GIVEN;

my ($BRAND, $MARKETPLACE) = do { my $b = jsonc::decode(util::read_file("$REPO/brand.json")); ($b->{name}, $b->{marketplace} // $b->{name}) };
# The launcher folder: one constant, as in tools/build, deps.ts and ctx.pm.
my $LAUNCHER_DIR = 'scripts';
my $HOSTNAME = (POSIX::uname())[1];
my $CLAUDE_BIN = find_claude_bin();
my $DEFAULT_SID = '11111111-2222-4333-8444-555555555555';
my $DEFAULT_PID = '424242:Tue Oct 21 09:00:00 2026';

# The Claude Code type declarations (tools/typecheck: CC_TYPES_DIR, else the repo's .types/ copy).
sub types_file {
    return $ENV{CC_TYPES_DIR} ? "$ENV{CC_TYPES_DIR}/claude-code.d.ts" : "$REPO/.types/claude-code.d.ts";
}

sub find_claude_bin {
    # the real home's install (read only; HOME-GUARD: the cases' HOME is a temp folder), else the
    # account's (a child run of this runner starts with a case's temp HOME)
    my ($vdir) = grep { -d } map { "$_/.local/share/claude/versions" } grep { defined && $_ ne '' } ($REAL_HOME, $ACCOUNT_HOME);
    return '' unless defined $vdir;
    my @v = sort { my @x = split /\./, $a; my @y = split /\./, $b; $x[0] <=> $y[0] || $x[1] <=> $y[1] || $x[2] <=> $y[2] }
            grep { /^[0-9]+\.[0-9]+\.[0-9]+\z/ } util::list_dir($vdir);
    return @v ? "$vdir/$v[-1]" : '';
}

# ---------------------------------------------------------------- staging
# work_dir(base) -> a new store-h-<pid>-<6 hex> folder under base. The pid part is always 5
# digits (zero-padded; a longer pid keeps its last 5), so $TMP, $PLUGIN and every path under
# them have one length whatever pid this run got: recordings and replays pad paths to the
# recorded length (tests/golden/FORMAT.md 'Reference pair'), and a 4-digit pid used to make
# them a byte shorter. The hex part keeps two runs apart.
sub work_dir {
    my ($base) = @_;
    my $d;
    do { $d = "$base/store-h-" . sprintf('%05d', $$ % 100000) . '-' . util::rand_hex(6) } while -e $d;
    util::mkdir_p($d);
    # a writable root of this run: pinned (Isolate::pin_root), so a check of a path in it refuses
    # once it is no longer the folder made here
    Isolate::pin_root($d);
    return $d;
}
$RUN_TMP = do {
    my $base = $ENV{TMPDIR} && -d $ENV{TMPDIR} ? $ENV{TMPDIR} : '/tmp';
    $base =~ s{/+$}{};
    work_dir($base);
};
our $SANDBOX = sandbox_note();
# the helper runs in the OS write sandbox too where the profile can start its set-uid ps out of it
# (macOS; Isolate::helper_in_sandbox): then only this runner's own tools run outside it
our $HELPER_SANDBOXED = $SANDBOX eq 'none' ? 0 : Isolate::helper_in_sandbox();
# this runner's own tools, found once by absolute path before any child runs (never on PATH,
# whose first folder, stub-bin, lies in the work dir): ps, and the docker client
our $PS = (grep { -f && -x } '/bin/ps', '/usr/bin/ps')[0] // 'ps';
our $DOCKER = util::which('docker');
# HOME-GUARD: from here on the runner's own HOME is a temp folder of its run dir and no
# CLAUDE_CONFIG_DIR is set (drop_env took it), so a child started outside a case (staging, a needs
# check) and any helper code run in-process get no real home either; run_case gives each case its
# own $HOME.
util::mkdir_p("$RUN_TMP/home");
$ENV{HOME} = "$RUN_TMP/home";
# HOME-GUARD: with a temp HOME the docker CLI no longer reads the owner's ~/.docker/config.json,
# so a host where Docker answers only through a context (colima, Docker Desktop with the default
# socket off) would skip the docker-image cases. The endpoint of the context named there is read
# once, now, and every child (docker, a child run of this runner) gets it as DOCKER_HOST.
# A DOCKER_HOST given wins, and with a DOCKER_CONFIG given the children read that folder
# themselves; a DOCKER_CONTEXT resolved here goes (the temp HOME holds no context). Read once the
# runner's own environment is isolated (isolate_runner: the stub claude first on PATH), since the
# docker client starts through child_guard like every other child.
isolate_runner();
if (!(defined $ENV{DOCKER_HOST} && $ENV{DOCKER_HOST} ne '') && !defined $ENV{DOCKER_CONFIG}) {
    my $h = docker_endpoint($DOCKER_CONFIG_DIR, $DOCKER);
    if ($h ne '') { $ENV{DOCKER_HOST} = $h; delete $ENV{DOCKER_CONTEXT} }
}
# the run's sandbox mark (Isolate::sandbox_mark, in the stub folder no sandboxed child may write):
# reap_marked kills, after each step, every process whose sandbox has it
our $SANDBOX_MARK = $SANDBOX eq 'sandbox-exec' ? Isolate::sandbox_mark("$RUN_TMP/stub-bin") : undef;
# the case in flight (run_case): its folder, the only one its sandboxed children may write
# (sandboxed), and the launchers this runner staged for it (runs_helper)
our ($CASE_TMP, %CASE_LAUNCHERS, @CASE_RO);
# this runner's own placeholder names (run_case): a case's vars, captures and setup vars never set one
our %OWN_VARS = map { $_ => 1 } qw(TMP HOME SID SID8 PLUGIN FIX CASE BRAND HOST CLAUDE_BIN LSTART1 TYPES RUNNER_PID
                                    RUNNER_LSTART STORE PLUGIN_VERSION ROOT WATCH DISP TODAY FIXTURES SECRET);
sub own_var { my ($k) = @_; die "run.pl: a case may not set this runner's own name \$$k\n" if defined $k && $OWN_VARS{$k}; return $k }
# the pid tokens $FOREIGN_PID{N} and $DEAD_PID{N} (pid_tokens, by subst); no process has a pid at
# or above $PID_CEIL: Linux's PID_MAX_LIMIT and the ceiling of a Cygwin pid (lib/identity.pm
# $CYG_MAX_PID, which a Cygwin pseudo-pid of a Windows process passes), so a bare number there names
# no process on any host and pid_lint lets it stand, as 0 and 1; the stand-in tables pid_lint reads
our $PID_TOKEN_RE = qr/\$(FOREIGN|DEAD)_PID\{([1-9][0-9]{0,8})\}/;
our $PID_CEIL = 4194304;
our %PID_TABLE_SEAMS = (STORE_TEST_WINPIDS => 'winpids', STORE_TEST_PS_W => 'ps -W', STORE_TEST_PROC => 'ptable',
                        STORE_TEST_PROC_STARTS => 'starts');
# the seams that make a case's process world a stand-in one: kill 0 and the runner's own pid key
# it (a stand-in /proc, the winpid map, the ps -W listing). Alone, STORE_TEST_PROC (a process table
# walked from STORE_TEST_CLAUDE_PID, RS-21-29) does not; in such a world its rows are linted.
# STORE_TEST_PROC_STARTS (a start-time table that replaces every read, the runner's own pid read
# from its `$RUNNER_PID <start>` row, V013-VS-08) is no world either, but its rows are linted in
# any case that sets it: the last row of a pid wins (identity::start_epochs), so a bare row that is
# the runner's pid would replace the runner's own start (and the runner's row the bare one's)
our @PID_WORLD_SEAMS = qw(STORE_TEST_PROC_ROOT STORE_TEST_WINPIDS STORE_TEST_PS_W);
our $PID_STARTS_SEAM = 'STORE_TEST_PROC_STARTS';
# a date or clock time, whose numbers are no pids (pid_scan): an ISO date with its time and zone, an
# lstart (`Wed Oct 21 09:00:00 2026`), a clock time (`09:00:00`, `09:00`)
our $PID_TIME_RE = qr/(?<![0-9])[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[T ][0-9]{2}:[0-9]{2}(?::[0-9]{2}(?:\.[0-9]+)?)?(?:Z|[+-][0-9]{2}:?[0-9]{2})?)?(?![0-9])
                      |\b(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun)[ ]+(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[ ]+[0-9]{1,2}[ ]+[0-9]{1,2}:[0-9]{2}:[0-9]{2}[ ]+[0-9]{4}(?![0-9])
                      |(?<![0-9:])[0-9]{1,2}:[0-9]{2}(?::[0-9]{2})?(?![0-9:])/x;
# a name whose value is a pid: pid, ppid, claude_pid, CLAUDE_PID, STORE_TEST_PPID, holder_pid
our $PID_KEY_RE = qr/\A(?:[A-Za-z0-9]+_)*p?pid\z/i;
# a $DEAD_PID value is never in the three windows of $PID_NEAR pids above the runner's own pid,
# above the highest pid it has spawned and above the last one: where its coming children land on a
# host that hands out pids in rising order, or after a wrap (liveness is read once, as the case
# starts); spawn keeps the two. $PID_SELF: the runner's pid for pid_tokens, undef for $$ (only the
# pid_window builtin sets it, local, to lay out a host it does not run on)
our $PID_NEAR = 4096;
our $PID_SELF;
our ($PID_HIGH, $PID_LAST) = (0, 0);

# sandbox_note() -> the OS write sandbox this host has for this runner's children (the
# Isolation note: macOS sandbox-exec, Linux bwrap where it runs), else 'none': then the text rule
# is the only layer, and a top-level run says so once on stderr ($SANDBOX_NOTED: a child run, told
# by --no-sandbox-note, says nothing). It writes no environment name: one set here, after
# drop_env, would stay in this runner's environment and every child's.
sub sandbox_note {
    my $k = Isolate::sandbox_kind();
    return $k if defined $k;
    print STDERR "run.pl: no OS write sandbox on this host ($^O): the text rule (tests/helper/Isolate.pm) is the only isolation layer\n"
        unless $SANDBOX_NOTED++;
    return 'none';
}

# sandboxed(argv, record => 1) -> argv in the OS write sandbox, writable only in this run's work
# dirs (as it is where the host has none). Every child but a nested run of this runner and this
# runner's own tools (ps, docker, canary-baseline) starts so, and on macOS a helper run too
# ($HELPER_SANDBOXED: its profile starts the set-uid ps out of the sandbox, which macOS will not
# start inside one); under bwrap a helper run stays outside (its pid namespace would hide the
# pids the helper reads).
#
# What a sandboxed child may write: the folder of the case in flight alone ($CASE_TMP; outside a
# case this run's work dirs), never this run's top folder, its stage, stub folder, own home and
# temp folder, and in its case folder never the plugin copies this runner staged there
# (@CASE_RO): code a helper run starts. The stub claude's call mark stays writable (data only).
# The run of a call this runner records (record => 1: invoke gave it STORE_RECORD_DIR) may write
# the --record folder too (its recorder's raw captures and blobs), whichever launcher it starts
# (a staged one, or a case's stage_overlay copy, which is the case's code); no other run may: a
# helper call not recorded (kill, runner-parent, a self-test's) and every other child of a case
# get the case folder alone (record_root_plants).
sub sandboxed {
    my ($argv, %o) = @_;
    return $argv if $SANDBOX eq 'none';
    return Isolate::sandbox_argv($argv, [@{ sandbox_roots() }, ($o{record} && defined $RECORD ? ($RECORD) : ())],
                                 readonly => [@CASE_RO, map { "$RUN_TMP/$_" } qw(stage stub-bin home tmp)],
                                 # the mark's path is an argument of the sandbox program: not under --part pc
                                 marks => [($PART // '') eq 'pc' ? () : "$RUN_TMP/stub-bin/claude-called"], mark => $SANDBOX_MARK);
}
sub sandbox_roots { return defined $CASE_TMP ? [$CASE_TMP] : work_roots() }

# runs_helper(argv) -> 1 when argv starts a launcher this runner staged itself (the run's stage,
# a manifest or consent copy it made for the case: %CASE_LAUNCHERS), by identity (stat: its
# real file) of argv[0] alone, or the --helper cmd= program: such a start runs outside the OS
# sandbox (macOS will not start the set-uid ps inside one). No text decides it: a word that
# names a launcher, a case's own launcher copy or a stub named like one runs in the sandbox.
our %STAGED_LAUNCHERS;
sub runs_helper {
    my ($argv) = @_;
    my $a0 = $argv->[0];
    return 0 unless defined $a0 && $a0 =~ m{/};
    my $id = Isolate::_id($a0);
    return defined $id && ($STAGED_LAUNCHERS{$id} || $CASE_LAUNCHERS{$id}) ? 1 : 0;
}
sub launcher_ids {
    my ($root) = @_;
    my %ids;
    for my $f ("$root/$LAUNCHER_DIR/$BRAND-store", "$root/$LAUNCHER_DIR/$BRAND-store.exe") {
        my $id = -f $f ? Isolate::_id($f) : undef;
        $ids{$id} = $f if defined $id;
    }
    return %ids;
}

# trusted_state() -> a text that changes when any file of the trees this runner staged (its stage,
# the case's own staged copies) changes (path, inode, size, mode, mtime): checked before each
# start outside the sandbox, so code changed there by any route fails the run.
our ($TRUSTED_STATE, @TRUSTED_TREES);
sub trusted_state {
    my @out;
    my @todo = grep { -d } @TRUSTED_TREES, @CASE_RO;
    while (defined(my $d = shift @todo)) {
        opendir(my $dh, $d) or next;
        for my $e (sort grep { $_ ne '.' && $_ ne '..' } readdir $dh) {
            my $p = "$d/$e";
            next if $p eq "$RUN_TMP/stub-bin/claude-called";
            my @s = lstat $p or next;
            push @out, join(' ', $p, @s[1, 2, 7, 9]);
            push @todo, $p if -d _;
        }
        closedir $dh;
    }
    return join("\n", @out);
}
sub trusted_guard {
    my ($what) = @_;
    return unless defined $TRUSTED_STATE;
    die "run.pl: refused to start $what: a file this runner staged changed since it was staged\n" if trusted_state() ne $TRUSTED_STATE;
}

# isolate_runner(): this process's own environment as every child and in-process step gets it
# (the Isolation note at the top): a temp home in the run's work dir, no CLAUDE_* / ANTHROPIC_*
# name, a stub claude first on PATH. Then child_guard holds for %ENV itself.
sub isolate_runner {
    # no_xdg: HOME-GUARD (homeguard::drop_env) passes no XDG_* name to a child, and AT-RN-08's
    # inner case checks that; the temp home's .config is still the one a child reads (by HOME)
    Isolate::isolate_env($RUN_TMP, readonly => readonly_roots(), own_tmp => 1, no_xdg => 1);
    child_guard(\%ENV, 'run.pl itself');
}

# readonly_roots() -> the folders a child may name in a real home besides the work dirs (the
# real-home rule): this checkout, the fixtures read (--fixtures), the plugin tree staged
# (--plugin), a --repo-tmp folder (refuse_repo_tmp: the work dir in it is a work dir, the folder
# itself is only named) and the words of a --helper cmd= prefix (a native binary built
# elsewhere). Read only: a write root there is still refused.
sub readonly_roots {
    my @r = ($REPO, $FIXTURES_DIR, (defined $PLUGIN_SRC ? Cwd::abs_path($PLUGIN_SRC) // $PLUGIN_SRC : ()),
             ($REPO_TMP_GIVEN ? ($REPO_TMP_BASE) : ()));
    push @r, grep { m{\A/} } split / /, substr($HELPER, 4) if defined $HELPER && $HELPER =~ /\Acmd=/;
    return [grep { defined && $_ ne '' } @r];
}

# child_guard(env, what, argv, cwd): dies before a child with env and argv starts when it would
# see a real home or start the real Claude Code binary (the Isolation note; Isolate::problems).
# outside => 1: the child starts outside the OS sandbox (a helper run, this runner's own tools):
# then every link in the folders a sandboxed child could write (sandbox_roots) must resolve
# inside the work dirs too, and the files this runner staged must be as it staged them.
sub child_guard {
    my ($env, $what, $argv, $cwd, %o) = @_;
    my $why = Isolate::problems($env, [grep { defined } $RUN_TMP, $REPO_TMP, $SHORT_TMP, $RECORD], $argv, $cwd, allow_claude => $CASE_CLAUDE,
                                readonly => readonly_roots(), ($o{outside} ? (trees => sandbox_roots()) : ()));
    die "run.pl: refused to start $what: " . join('; ', @$why) . "\n" if @$why;
    trusted_guard($what) if $o{outside};
    return 1;
}

# inproc_guard(what): before a lib step (builtin), which runs this runner's own code and the
# helper's library in-process, outside the OS sandbox, and writes in the case folder (log::append,
# a child run's output file, the fixtures a step makes, a library's own files): the checks of any
# start outside the sandbox (child_guard's outside => 1). Every link in the folders a sandboxed
# child could write (sandbox_roots: the case folder; and the --record folder) resolves inside the
# work dirs, no file there has a name outside them (Isolate::tree_problems: a hard link to a real
# file), and the files this runner staged are as it staged them (trusted_guard). Nothing else runs
# while a lib step starts (every sandboxed child of an earlier step was reaped when its step
# ended), so what this check sees is what the step's writes meet; the files the step's own code
# opens go through open_guarded or write_guard as well.
sub inproc_guard {
    my ($what) = @_;
    my $roots = [grep { defined } $RUN_TMP, $REPO_TMP, $SHORT_TMP, $RECORD];
    my @why;
    for my $t (grep { defined && -d } @{ sandbox_roots() }, $RECORD) {
        push @why, map { "in the work dirs: $_" } @{ Isolate::tree_problems($t, $roots, 200000) };
    }
    die "run.pl: refused to run $what: " . join('; ', @why) . "\n" if @why;
    trusted_guard($what);
    return 1;
}

# is_real_home(path) -> 1 when path is a real home (as written, or the same folder by stat).
sub is_real_home { return Isolate::is_real_home($_[0]) }

# write_guard(what, path, %o) and link_guard(link, to): the in-process half of the rule (the
# Isolation note; Isolate::path_problems and link_problems): a path this runner itself writes,
# makes, copies or appends to, touches or chmods, and a link it makes and the link's target,
# lie in this run's work dirs by text and by real path, or the step dies before it acts.
sub work_roots { return [grep { defined } $RUN_TMP, $REPO_TMP, $SHORT_TMP] }
sub write_guard {
    my ($what, $p, %o) = @_;
    my $roots = delete $o{roots} // work_roots();
    my $why = Isolate::path_problems($p, $roots, %o, what => $what);
    die "run.pl: refused: " . join('; ', @$why) . "\n" if @$why;
    return $p;
}
sub link_guard {
    my ($link, $to) = @_;
    my $why = Isolate::link_problems($link, $to, work_roots());
    die "run.pl: refused: " . join('; ', @$why) . "\n" if @$why;
    return 1;
}

# urun(argv, %o): a child with env over this process's own once child_guard passes for the
# environment it gets: in the OS write sandbox and its own session (run_spawned, {exit, out, err})
# unless trusted => 1 (a nested run of this runner, ps, docker, this repo's own tools: util::run,
# outside the sandbox, after the outside checks).
sub urun {
    my ($argv, %o) = @_;
    my %e = %ENV;
    for my $k (keys %{ $o{env} || {} }) {
        if (defined $o{env}{$k}) { $e{$k} = $o{env}{$k} } else { delete $e{$k} }
    }
    my $trusted = delete $o{trusted};
    if (!$trusted) {
        # in the sandbox, in its own session, every process it leaves stopped when it ends
        my $r = run_spawned($argv, \%e, cwd => $o{cwd}, timeout_ms => $o{timeout_ms} // 5000, stdin => $o{stdin});
        return { %$r, ms => 0, started => ($r->{exit} == 127 ? 0 : 1) };
    }
    child_guard(\%e, $argv->[0], $argv, $o{cwd}, outside => 1);
    return util::run($argv, %o);
}
my %STAGE_INFO;
my $STAGE = stage_plugin("$RUN_TMP/stage/plugin");
# the launchers runs_helper knows by identity: the stage's and the --helper cmd= program
%STAGED_LAUNCHERS = launcher_ids($STAGE);
if (defined $HELPER && $HELPER =~ /\Acmd=(\S+)/) { my $id = Isolate::_id($1); $STAGED_LAUNCHERS{$id} = $1 if defined $id }
@TRUSTED_TREES = ("$RUN_TMP/stage", "$RUN_TMP/stub-bin");
$TRUSTED_STATE = trusted_state();
sub repo_tmp {
    return $REPO_TMP if $REPO_TMP;
    if ($REPO_TMP_GIVEN) {
        # checked again before and after it is made (a link put on its way or in its place since
        # this run started is refused), then pinned: a check of the work dir in it refuses once it
        # is no longer the folder pinned here
        for my $when ('before', 'after') {
            my $why = Isolate::work_base_problems($REPO_TMP_BASE);
            die "run.pl: --repo-tmp refused ($when it is made): " . join('; ', @$why) . "\n" if @$why;
            util::mkdir_p($REPO_TMP_BASE) if $when eq 'before';
        }
        Isolate::pin_root($REPO_TMP_BASE);
    }
    $REPO_TMP = work_dir($REPO_TMP_BASE);
    return $REPO_TMP;
}
# R6: tmp_base "short": a run dir under /tmp (the system temp folder when /tmp is not writable).
sub short_tmp {
    return $SHORT_TMP if $SHORT_TMP;
    return $RUN_TMP unless -d '/tmp' && -w '/tmp';
    # a work dir of this run like the others (work_dir: the padded pid, pinned), so the Isolation
    # rule's work roots (work_roots, child_guard, inproc_guard) hold it too
    $SHORT_TMP = work_dir('/tmp');
    return $SHORT_TMP;
}
# lstart_in(pid, tz): `ps -o lstart=` for pid as the helper reads it in a case: under the
# zone the helper call gets (TZ, child_env; undef: no TZ) and the C locale. An lstart is
# local time, so one read in the runner's own zone matches the helper only while the host's
# current UTC offset equals the case's (a UTC+2 host after its switch to winter time, a
# Linux container in UTC). One ps call per (pid, zone), the zone keyed by defined-ness (no
# TZ and TZ='' are not the same zone). Where ps gives no lstart (an image without procps;
# busybox ps has no lstart) and /proc/<pid>/stat is there, the start time is btime + field
# 22 / CLK_TCK (proc(5)) in the same form, else ''. An empty read (a ps timeout under load)
# is tried once more and never cached, so it does not stick for the rest of the run.
my %LSTART;
my $LSTART_RE = qr/\A\w{3} \w{3} \d+ \d\d:\d\d:\d\d \d{4}\z/;
sub lstart_in {
    my ($pid, $tz) = @_;
    my $key = "$pid " . (defined $tz ? "=$tz" : '-');
    return $LSTART{$key} if defined $LSTART{$key};
    for my $try (1, 2) {
        my $r = run_cmd([$PS, '-o', 'lstart=', '-p', $pid], timeout_ms => 5000, env => { LC_ALL => 'C', LANG => 'C', TZ => $tz }, trusted => 1);
        (my $v = $r->{out} // '') =~ s/\s+/ /g;
        $v =~ s/\A | \z//g;
        $v = proc_lstart($pid, $tz) // '' unless $v =~ $LSTART_RE;
        return $LSTART{$key} = $v if $v =~ $LSTART_RE;
    }
    return '';
}
# proc_lstart(pid, tz): the /proc start time in ps's lstart form, with the C locale's day and
# month names whatever the runner's locale (the helper runs with no LANG or LC_*: spawn,
# child_env), so it matches what the helper reads.
my @LSTART_DAY = qw(Sun Mon Tue Wed Thu Fri Sat);
my @LSTART_MON = qw(Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec);
sub proc_lstart {
    my ($pid, $tz) = @_;
    my $stat = util::read_file("/proc/$pid/stat") // return undef;
    my ($btime) = (util::read_file('/proc/stat') // '') =~ /^btime (\d+)$/m;
    # the fields after the last `)` (comm may hold any byte): 3 state .. 22 starttime
    my @f = split ' ', substr($stat, rindex($stat, ')') + 1);
    return undef unless defined $btime && defined $f[19] && $f[19] =~ /\A\d+\z/;
    my $hz = eval { POSIX::sysconf(POSIX::_SC_CLK_TCK()) } || 100;
    my $old = $ENV{TZ};
    if (defined $tz) { $ENV{TZ} = $tz } else { delete $ENV{TZ} }
    POSIX::tzset();
    my @t = localtime($btime + int($f[19] / $hz));
    if (defined $old) { $ENV{TZ} = $old } else { delete $ENV{TZ} }
    POSIX::tzset();
    my $s = sprintf('%s %s %d %02d:%02d:%02d %d', $LSTART_DAY[$t[6]], $LSTART_MON[$t[4]], $t[3], $t[2], $t[1], $t[0], $t[5] + 1900);
    return $s =~ $LSTART_RE ? $s : undef;
}
# step_tz(step, case, V): the TZ a helper call of the step gets, as child_env sets it: the
# step's "tz", else the case's, else UTC, unless the case's or the step's env sets TZ
# (null: no TZ, undef here). No step: the case's own (its vars, before step 1).
sub step_tz {
    my ($st, $case, $V) = @_;
    my %ce = (%{ $case->{env} || {} }, %{ ($st && $st->{env}) || {} });
    return host_zone(exists $ce{TZ} ? (defined $ce{TZ} ? subst($ce{TZ}, $V) : undef) : ($st ? $st->{tz} : undef) // $case->{tz} // 'UTC');
}
# lstart_var(name, V): $LSTART1 (pid 1) or $RUNNER_LSTART (the runner), filled where a string
# uses it, in the zone in force ($V->{' tz'}: the step's, step_tz; a setup "run" action's
# own, invoke). A start time the runner cannot read is a runner error, never '': a record
# whose start is empty counts as a live owner (identity::alive), so the case would pass
# without checking liveness. A case's vars are filled once, before step 1, in the case's
# zone; a later helper call in another zone dies (lstart_zone_check).
sub lstart_var {
    my ($name, $V) = @_;
    my $pid = $name eq 'LSTART1' ? 1 : $$;
    my $v = $pid == 1 && $ASSUME_MISSING{'unix-pid1'} ? '' : lstart_in($pid, $V->{' tz'});
    die "\$$name: no start time for pid $pid (ps gives no lstart, /proc/$pid/stat unreadable)\n" if $v eq '';
    $V->{' lstart_before_steps'} = 1 if $V->{' before_steps'};
    return $v;
}
# lstart_zone(V, tz): the zone in force for $LSTART1 / $RUNNER_LSTART becomes tz.
sub lstart_zone {
    my ($V, $tz) = @_;
    $V->{' tz'} = $tz;
}
# The runner's own zone: the TZ it was started with (undef: none, the host's zone). The %V
# entries LSTART1 and RUNNER_LSTART hold the start times of pid 1 and of the runner as `ps
# -o lstart=` prints them in it under the C locale, set once per case and never changed by
# a step's zone ('' when unreadable), as before the zone fix: code that reads %V rather than
# the placeholders (a call recorder's per-case map, which compares RUNNER_LSTART with its
# own `ps` read of the runner in the run's zone) gets that meaning. The placeholders in case
# strings do not read these entries (subst, lstart_var).
my $RUN_TZ = $ENV{TZ};
# lstart_zone_check(V, label): dies when the case's vars took a start time in the case's
# zone and the helper call about to run gets another one.
sub lstart_zone_check {
    my ($V, $label) = @_;
    my ($c, $t) = ($V->{' case_tz'}, $V->{' tz'});
    die "$label: the case's vars hold \$LSTART1 or \$RUNNER_LSTART, filled in zone " . ($c // '(no TZ)')
        . ', but this step runs in ' . ($t // '(no TZ)') . "\n"
        if $V->{' lstart_before_steps'} && (defined $c ? "=$c" : '-') ne (defined $t ? "=$t" : '-');
}
# zone_missing(tz): the zone names a tz database file (Etc/GMT-3, Europe/Berlin) that this
# host lacks (an image without tzdata), so libc would quietly use UTC and a case in that zone
# would test nothing about zones. A POSIX TZ string ("<+03>-3", "EST5EDT") or UTC needs no file.
my %ZONE_MISSING;
sub zone_missing {
    my ($tz) = @_;
    return 0 unless defined $tz;
    (my $z = $tz) =~ s/\A://;
    return 0 if $z eq '' || $z =~ /[<>,]/ || $z =~ /\A[A-Za-z]{3,}[-+]?\d/ || $z =~ /\A(?:UTC|UCT|GMT|Zulu|Universal)\z/;
    return -f $z ? 0 : 1 if $z =~ m{\A/};
    return $ZONE_MISSING{$z} //= (grep { defined && $_ ne '' && -f "$_/$z" }
        ($ENV{TZDIR}, '/usr/share/zoneinfo', '/usr/lib/zoneinfo', '/usr/share/lib/zoneinfo', '/etc/zoneinfo', '/share/zoneinfo')) ? 0 : 1;
}
# posix_zone(tz): the POSIX TZ string that is exactly the zone tz, for the fixed-offset zones
# (Etc/GMT-3 is "<+03>-3": the same offset and abbreviation at every instant, no DST, no
# history), else undef (a zone with DST rules or a history, America/New_York).
sub posix_zone {
    my ($tz) = @_;
    return undef unless defined $tz;
    (my $z = $tz) =~ s/\A://;
    return 'UTC0' if $z =~ m{\AEtc/(?:UTC|UCT|Universal|Zulu)\z};
    return 'GMT0' if $z =~ m{\AEtc/(?:GMT|GMT[+-]?0|Greenwich)\z};
    return undef unless $z =~ m{\AEtc/GMT([+-])(\d{1,2})\z} && $2 >= 1 && $2 <= 14;
    # the Etc names count west as positive, as POSIX does; the abbreviation is east-positive
    return sprintf('<%s%02d>%s%d', $1 eq '-' ? '+' : '-', $2, $1 eq '-' ? '-' : '', $2);
}
# host_zone(tz): the TZ a helper call gets for the case zone tz on this host: tz itself,
# or, when the host has no tz database file for it (zone_missing), its exact POSIX form
# (posix_zone; logged in %ZONE_MAPPED for the summary). A missing zone without one stays as
# it is, and its case is not run (zone_needs_tzdata).
my %ZONE_MAPPED;
sub host_zone {
    my ($tz) = @_;
    return $tz unless defined $tz && zone_missing($tz);
    my $p = posix_zone($tz) // return $tz;
    $ZONE_MAPPED{$tz} = $p;
    return $p;
}
sub zone_needs_tzdata { my ($tz) = @_; return zone_missing($tz) && !defined posix_zone($tz) }
# case_zones(case): every zone a helper call of the case can get (case and step "tz", a TZ
# in the case's or a step's env, setup "run" actions), and the zones a step's builtin sets
# itself (args "tz"), for zone_missing.
sub case_zones {
    my ($case) = @_;
    my @z = ($case->{tz}, (ref $case->{env} eq 'HASH' ? $case->{env}{TZ} : ()));
    for my $st ($case, @{ $case->{steps} || [] }, (ref $case->{then} eq 'ARRAY' ? @{ $case->{then} } : ())) {
        next unless ref $st eq 'HASH';
        for my $x ($st, grep { ref $_ eq 'HASH' } @{ ref $st->{setup} eq 'ARRAY' ? $st->{setup} : [] }) {
            push @z, $x->{tz}, (ref $x->{env} eq 'HASH' ? $x->{env}{TZ} : ());
        }
        push @z, @{ $st->{args}{tz} } if ref $st->{args} eq 'HASH' && ref $st->{args}{tz} eq 'ARRAY';
    }
    my %seen;
    return grep { defined && !ref && !$seen{$_}++ } @z;
}

sub copy_tree {
    my ($src, $dst) = @_;
    util::mkdir_p($dst);
    for my $e (util::list_dir($src)) {
        next if $e eq 'node_modules';
        my ($s, $d) = ("$src/$e", "$dst/$e");
        if (-l $s) { symlink(readlink($s), $d); next }
        if (-d $s) { copy_tree($s, $d); next }
        util::copy_file($s, $d, mode => ((stat $s)[2] & 07777));
    }
    chmod((stat $src)[2] & 07777, $dst);
}

# neutral_launcher(file): (--neutral-env) the staged launcher ends the rulings hooks itself while
# rulings_pages is off or not given, so this copy must see the option a case gives: it reads the real
# name, else the neutral one, as testgate::opt_env does. Dies when the launcher no longer reads it so.
sub neutral_launcher {
    my ($f, $k) = (@_, 'RULINGS_PAGES');
    my $text = util::read_file($f) // die "run.pl: cannot read $f: $!\n";
    my $n = $text =~ s/\$\{(CLAUDE_PLUGIN_OPTION_\Q$k\E-)\}/\${$1\${STORE_TEST_OPTION_$k-}}/g;
    die "run.pl: --neutral-env: the launcher does not read rulings_pages in the one place this runner knows\n" unless $n == 1;
    util::write_atomic($f, $text, (stat $f)[2] & 07777);
}

sub stage_plugin {
    my ($dst) = @_;
    copy_tree($PLUGIN_SRC // "$REPO/plugin", $dst);
    my $launcher = "$dst/$LAUNCHER_DIR/$BRAND-store";
    die "run.pl: no launcher at plugin/$LAUNCHER_DIR/$BRAND-store (run tools/build)\n" unless -x $launcher;
    # --record needs a test build: only its launcher carries the call recorder.
    die "run.pl: --record needs a test build (tools/build --test-build --out DIR, then --plugin DIR/plugin): "
        . "this launcher has no call recorder\n"
        if defined $RECORD && (util::read_file($launcher) // '') !~ /^STORE_RECORDER$/m;
    neutral_launcher($launcher) if $NEUTRAL_ENV;
    if (($HELPER // '') eq 'stub') {
        # --helper stub: tests/launcher/stub-helper as the native helper of every platform
        util::mkdir_p("$dst/$LAUNCHER_DIR/native");
        util::copy_file("$REPO/tests/launcher/stub-helper", "$dst/$LAUNCHER_DIR/native/stub-helper", mode => 0755);
        util::write_atomic("$dst/$LAUNCHER_DIR/native/MANIFEST", "* exe stub-helper\n", 0644);
    }
    if (defined $NATIVE_BIN) {
        util::mkdir_p("$dst/$LAUNCHER_DIR/native");
        util::copy_file($NATIVE_BIN, "$dst/$LAUNCHER_DIR/native/store-test.exe", mode => 0755);
        util::write_atomic("$dst/$LAUNCHER_DIR/native/MANIFEST", "* exe store-test.exe\n", 0644);
    }
    # CR-F34: in this staged copy (and with STORE_TEST_MODE=1) the consent keys come from the
    # case's $HOME/.claude/settings.json; without the file, from the account's home.
    util::write_atomic("$dst/.test-consent-home", "helper test stage\n", 0644);
    # the test-stage marker (lib/testgate.pm): only here do STORE_TEST_MODE=1 and the STORE_TEST_* switches count
    util::write_atomic("$dst/.store-test-stage", "helper test stage\n", 0644);
    if (!-f "$dst/assets/handoff-spec.json") {
        my $tmpl = util::read_file("$HERE/cases/core/_support/handoff-spec.json");
        die "run.pl: no assets/handoff-spec.json and no interim spec\n" unless defined $tmpl;
        $tmpl =~ s/\{\{plugin\}\}/$BRAND/g;
        util::write_atomic("$dst/assets/handoff-spec.json", $tmpl, 0644);
        $STAGE_INFO{spec} = 'interim (tests/helper/cases/core/_support)';
    } else {
        $STAGE_INFO{spec} = 'plugin/assets';
    }
    if (!-f "$dst/assets/canary-baseline.json") {
        my $types = $ENV{CC_TYPES_DIR} ? "$ENV{CC_TYPES_DIR}/claude-code.d.ts" : "$REPO/.types/claude-code.d.ts";
        if (-f $types && -x "$REPO/tools/canary-baseline") {
            my $r = run_cmd(["$REPO/tools/canary-baseline", '--types', $types, '--out', "$dst/assets/canary-baseline.json"], trusted => 1,
                              timeout_ms => 120000);
            $STAGE_INFO{baseline} = $r->{exit} == 0 ? 'generated' : 'unavailable';
        } else {
            $STAGE_INFO{baseline} = 'unavailable';
        }
    } else {
        $STAGE_INFO{baseline} = 'plugin/assets';
    }
    return $dst;
}

# stage_variant({dotted path => value}, dst) -> a copy of the staged plugin at dst whose
# .claude-plugin/plugin.json has those values set (paths below the top level object).
sub stage_variant {
    my ($patch, $dst) = @_;
    copy_tree($STAGE, $dst);
    my $mf = "$dst/.claude-plugin/plugin.json";
    my $m = jsonc::decode(util::read_file($mf));
    for my $path (sort keys %$patch) {
        my @k = split /\./, $path;
        my $last = pop @k;
        my $h = $m;
        for my $k (@k) { $h->{$k} = {} unless ref $h->{$k} eq 'HASH'; $h = $h->{$k} }
        $h->{$last} = $patch->{$path};
    }
    util::write_atomic($mf, jsonc::encode_bytes($m) . "\n", 0644);
    return $dst;
}

# ---------------------------------------------------------------- case discovery
# find_cases(path) -> its case files, sorted. A folder that cannot be read, or an entry that cannot
# be looked at, ends the run (exit 2): cases left out unsaid would pass, and in one shard of several
# they would shift its share, so a case could run in no shard.
sub find_cases {
    my ($p) = @_;
    return ($p) if -f $p && $p =~ /case\.json$/;
    return ("$p/case.json") if -f "$p/case.json";
    my @out;
    return @out unless -d $p;
    opendir(my $dh, $p) or discovery_failed($p);
    $! = 0;
    my @names = readdir $dh;
    discovery_failed($p) if $!;
    closedir $dh;
    for my $e (sort @names) {
        next if $e =~ /^[_.]/;
        lstat("$p/$e") or discovery_failed("$p/$e");
        push @out, find_cases("$p/$e") if -d "$p/$e";
    }
    return @out;
}

# mac_cases() -> {case file => 1}: the cases of tests/helper/mac-cases.txt, one folder per line, as its
# path under tests/helper, then `# <why>`; a line that starts with # is a note. A line that is no
# such path, a case named twice or a case not in the tree ends the run (exit 2): a stale line would
# take no case out of --part pc and run none in --part mac, unsaid. In a tree without .git, --part pc
# says how many are missing instead (its copy may leave out the files those cases need).
sub mac_cases {
    my $f = "$HERE/mac-cases.txt";
    my $fail = sub { print STDERR "run.pl: mac-cases.txt: $_[0]\n"; exit 2 };
    my $text = util::read_file($f) // $fail->("cannot be read: $!");
    my (%on, $gone);
    for my $l (split /\n/, $text) {
        next if $l =~ /\A\s*(?:#|\z)/;
        my ($p) = $l =~ m{\A(cases/[A-Za-z0-9._+/-]+)\s+# \S} or $fail->("not `cases/<folder>  # <why>`: $l");
        $fail->("names $p twice") if exists $on{"$HERE/$p/case.json"};
        $on{"$HERE/$p/case.json"} = 1;
        next if -f "$HERE/$p/case.json";
        $fail->("no case $p") if $PART eq 'mac' || -e "$REPO/.git";
        $gone++;
    }
    print "# part pc: $gone cases of mac-cases.txt are not in this copy\n" if $gone;
    return \%on;
}

sub discovery_failed {
    my ($p) = @_;
    print STDERR "run.pl: cannot read $p while looking for cases: $!\n";
    exit 2;
}

# tracked_cases(root) -> the case files git tracks under root that find_cases should find (no part
# below root starts with _ or ., and no folder above it below root is a case itself), or undef where
# root is in no git work tree.
sub tracked_cases {
    my ($root) = @_;
    my ($dir, $spec) = -d $root ? ($root, '.') : (File::Basename::dirname($root), File::Basename::basename($root));
    open(my $fh, '-|', '/bin/sh', '-c', 'exec git --literal-pathspecs -C "$0" ls-files -z -- "$1" 2>/dev/null', $dir, $spec)
        or return undef;
    my $out = do { local $/; <$fh> } // '';
    close($fh) or return undef;
    my @rel = grep { m{(?:\A|/)case\.json\z} && !m{(?:\A|/)[_.]} } split /\0/, $out;
    my %case_dir = map { (File::Basename::dirname($_) => 1) } @rel;
    my @top;
    for my $f (@rel) {
        my ($d, $nested) = (File::Basename::dirname($f), 0);
        while ($d ne '.' && !$nested) { $d = File::Basename::dirname($d); $nested = 1 if $case_dir{$d} }
        push @top, "$dir/$f" unless $nested;
    }
    return \@top;
}

my @ROOTS = map { Cwd::abs_path($_) // $_ } @ARGS;
# a path that names no case is refused (exit 2): a misspelt one would run nothing and read as passed
my @CASES = map { my @c = find_cases($_); @c ? @c : do { print STDERR "run.pl: $_ names no case (no case.json there or below)\n"; exit 2 } } @ROOTS;
if ($SHARD_N || $PART) {
    my %seen;
    @CASES = grep { !$seen{$_}++ } map { Cwd::abs_path($_) // $_ } @CASES;
    for my $root (@ROOTS) {
        my $want = tracked_cases($root);
        if (!$want) {
            if (-e "$REPO/.git" && index("$root/", "$REPO/") == 0) {
                print STDERR 'run.pl: ' . ($SHARD_N ? '--shard' : '--part') . " cannot list the case files git tracks under $root\n";
                exit 2;
            }
            print "# not checked against git, no work tree: $root\n";
            next;
        }
        my @lost = grep { !$seen{ Cwd::abs_path($_) // $_ } } @$want;
        next unless @lost;
        print STDERR 'run.pl: ' . ($SHARD_N ? '--shard' : '--part') . ' did not find ' . scalar(@lost) . " case file(s) git tracks, the first: $lost[0]\n";
        exit 2;
    }
}
if ($PART) {
    my $listed = mac_cases();
    my $all = @CASES;
    @CASES = grep { ($listed->{$_} ? 1 : 0) == ($PART eq 'mac' ? 1 : 0) } @CASES;
    print "# part $PART: " . scalar(@CASES) . " of $all case files\n";
}
if ($SHARD_N) {
    @CASES = @CASES[grep { $_ % $SHARD_N == $SHARD_K - 1 } 0 .. $#CASES];
    print "# shard $SHARD_K/$SHARD_N: " . scalar(@CASES) . " case files\n";
}
if ($LIST) { print map { "$_\n" } @CASES; exit 0 }
if ($NEUTRAL_ENV && defined(my $why = not_perl_alone())) {
    print STDERR "run.pl: neutral option names (--neutral-env, --part pc) need Perl for every call: $why\n";
    exit 2;
}
if (($PART // '') eq 'pc') {
    # a folder this run names in its children's arguments must not hold a name part_guard refuses
    if (my @bad = grep { defined && /$PART_WORD_RE/ } $REPO, $RUN_TMP, $REPO_TMP_BASE, $FIXTURES_DIR, $PLUGIN_SRC, $^X) {
        print STDERR "run.pl: --part pc cannot run here: the path $bad[0] holds a name it refuses in an argument (another checkout or TMPDIR will do)\n";
        exit 2;
    }
    # what the helper's library starts in this process (a lib step) and this runner's own tools
    # (urun, trusted): util::run, held to the same rule
    my $run = \&util::run;
    no warnings 'redefine';
    *util::run = sub {
        my ($argv, %o) = @_;
        my %e = (%ENV, %{ $o{env} || {} });
        my $n = part_env(\%e);
        part_guard($argv, $n);
        $o{env} = { %{ $o{env} || {} }, (map { ($_ => undef) } grep { !exists $n->{$_} } keys %e), (map { ($_ => $n->{$_}) } grep { !exists $e{$_} } keys %$n) };
        return $run->($argv, %o);
    };
}
my ($N, $FAILED, $SKIPPED, $NOTRUN, $STEPS_NOT_RUN, $STEPS_RUN, $KNOWN) = (0, 0, 0, 0, 0, 0, 0);
my (@FAIL_IDS, @NOTRUN_IDS, %NOTRUN_WHAT, @STEP_NOT_RUN, @KNOWN_IDS);
# case_note(line...): a note of the case in flight (a plant or form not made on this host, a TODO,
# an image not here), each a `#   ` line, held while the case runs ($NOTES_HELD) and printed under
# its TAP line, after its error lines and before its `not run here` lines. So a case's own lines sit
# under its case line, its `not run here` lines last, where a reader that owns a case's lines by
# where they sit (the Windows kit's verdict) looks for them: printed as they came, a case's notes
# sat above its own case line, after the previous case's `not run here` lines. Printed at once
# outside a case. The -v step output is not held: it is the next case's trace, printed as it comes
# above that case's line, and every line of it is a `#   [label] ...` line or a `#   | ...` line
# under one, which a reader tells from the lines of the case before.
sub case_note { if ($NOTES_HELD) { push @CASE_NOTES, @_ } else { print @_ } return }
$KNOWN_RED_OS //= windows_perl() ? 'windows' : 'none';
# A mark names a limit of Perl's: it applies only when every helper call runs Perl.
my $MARKS_OFF = $KNOWN_RED_OS eq 'none' ? undef : not_perl_alone();
print "# stage: spec $STAGE_INFO{spec}; baseline $STAGE_INFO{baseline}\n";
print "# mode $MODE" . ($MODE eq 'perl' ? '' : ", native: @NATIVE_SLICE") . "\n" if defined $MODE;
print "# known_red marks on $KNOWN_RED_OS not applied: $MARKS_OFF (not every call runs Perl)\n" if defined $MARKS_OFF;
# the runner holds no name drop_env takes as its cases start: drop_env took every one at start, so
# one here is a start-up step's (sandbox_note's once-said mark, say) and every child would get it;
# the run ends here, exit 2, as a refused option does. A case that leaves one fails (below).
if (my @held = sort grep { $_ =~ $homeguard::DROP_RE } keys %ENV) {
    print STDERR "run.pl: refused: the runner holds @held in its own environment as its cases start (names HOME-GUARD drops; a start-up step set them)\n";
    exit 2;
}

for my $cf (@CASES) {
    my $raw = util::read_file($cf);
    my $case = eval { jsonc::decode($raw) };
    if (!$case) { $N++; $FAILED++; print "not ok $N - $cf: case.json does not parse: $@"; next }
    my $id = $case->{id} // File::Basename::basename(File::Basename::dirname($cf));
    next if defined $FILTER && $id !~ /$FILTER/;
    $N++;
    # the mark is checked first, so a malformed one fails a case its needs or --helper skip too
    my ($mark, $mark_bad) = known_red_mark($case);
    if (defined $mark_bad) { $FAILED++; push @FAIL_IDS, $id; print "not ok $N - $id\n#   $mark_bad\n"; next }
    # A case whose text uses $LSTART1 needs unix-pid1 whether or not it says so (uses_lstart1): on a
    # host without pid 1 (MSYS) it skips instead of dying on the start time it cannot read.
    my @needs = @{ ref $case->{needs} eq 'ARRAY' ? $case->{needs} : [] };
    # a sequence case as it will run (seed copies are substituted); one that does not build is left
    # to run_case, which reports why
    my $scan = defined $case->{sequence} ? (eval { sequence_case($case) } // $case) : $case;
    # one clock per case (clock_mix), checked before the needs, so a host that skips the case
    # (HT-PR-04 on a Windows host without links) refuses it as every other host does
    if (defined(my $mix = clock_mix($scan, File::Basename::dirname($cf)))) {
        $FAILED++; push @FAIL_IDS, $id; print "not ok $N - $id\n#   runner error: $mix\n"; next;
    }
    my $implied = !grep({ $_ eq 'unix-pid1' } @needs) && uses_lstart1($scan, File::Basename::dirname($cf));
    push @needs, 'unix-pid1' if $implied;
    # The SKIP line names only the needs this machine lacks, as a step's "not run here" line does:
    # a case with fixture needs and $LSTART1 skips on MSYS as `needs unix-pid1 (the case uses
    # $LSTART1)`, so a reader (AT-RN-10, AT-RN-11) can tell which need made it skip.
    # a needs check that dies (a docker-image probe refused by child_guard, say a kept case
    # folder that holds a link out) fails this case with the reason, never the whole run
    my @miss = eval { missing_needs(\@needs) };
    if (my $err = $@) { $err =~ s/\s+\z//; $FAILED++; push @FAIL_IDS, $id; print "not ok $N - $id\n#   runner error: $err\n"; next }
    # "nonroot": the case makes a file or folder unwritable or unreadable by its mode, which
    # uid 0 ignores; as root it skips with that reason (run the suite as a normal user).
    my $why = grep({ $_ eq 'nonroot' } @miss) && $> == 0 ? ' (running as root, which ignores file modes)' : '';
    $why .= ' (the case uses $LSTART1)' if $implied && grep { $_ eq 'unix-pid1' } @miss;
    if (@miss) { $SKIPPED++; print "ok $N - $id # SKIP needs " . join(',', @miss) . "$why\n"; next }
    # Not run: the host lacks a tool the case tests with, so neither a pass nor a skip. The
    # line is `not ok N - id # TODO not run: needs <what> (<why>)` (a TAP TODO: the run does
    # not fail on it), counted apart in the summary. "cmd:<name>" in "needs": <name> is not
    # on PATH. A case in a zone whose tz database file the host lacks and that has no exact
    # POSIX form (zone_needs_tzdata; no "needs" entry): libc would use UTC for the runner and
    # the helper alike, so its time checks would fail, or pass without testing the zone. A
    # fixed-offset zone the host lacks (Etc/GMT-3) runs in its exact POSIX form (host_zone).
    my @nr = map { my ($c) = /\Acmd:(.+)\z/; defined $c && !util::which($c) ? ([$c, 'not on PATH']) : () } @{ $case->{needs} || [] };
    push @nr, ['repo-tmp-off-temp', "the repo tmp folder $REPO_TMP_BASE is under a temp root"]
        if grep({ $_ eq 'repo-tmp-off-temp' } @{ $case->{needs} || [] }) && !repo_tmp_off_temp();
    if (my @nz = grep { zone_needs_tzdata($_) } case_zones($case)) {
        push @nr, ['tzdata', "zone @nz is not installed; libc would use UTC"];
    }
    if (@nr) {
        $NOTRUN++;
        push @NOTRUN_IDS, $id;
        $NOTRUN_WHAT{$_->[0]}++ for @nr;
        print "not ok $N - $id # TODO not run: " . join('; ', map { "needs $_->[0] ($_->[1])" } @nr) . "\n";
        next;
    }
    my $stub_case = grep { $_ eq 'stub' } @{ $case->{tags} || [] };
    if ((($HELPER // '') eq 'stub') != !!$stub_case) {
        $SKIPPED++;
        print "ok $N - $id # SKIP " . ($stub_case ? 'a stub case (--helper stub)' : 'not a stub case') . "\n";
        next;
    }
    if ((($MODE // '') eq 'native' || $NATIVE_CASES) && defined(my $other = not_the_slices($scan))) {
        $SKIPPED++;
        print "ok $N - $id # SKIP " . ($NATIVE_CASES ? '--native-cases' : '--mode native') . ": $other\n";
        next;
    }
    @NOT_NATIVE = ();
    @STEP_NOT_RUN = ();
    @CASE_NOTES = ();
    @PART_REFUSED = ();
    $CASE_IN_FLIGHT = "$N - $id";
    $NOTES_HELD = 1;
    my @errs = eval { run_case($case, File::Basename::dirname($cf)) };
    push @errs, "runner error: $@" if $@;
    push @errs, @NOT_NATIVE;
    # a refusal a step's own eval kept to itself fails the case all the same
    for my $why (@PART_REFUSED) { push @errs, $why unless grep { index("$_", $why) >= 0 } @errs }
    $NOTES_HELD = 0;
    # a name HOME-GUARD's drop_env takes (STORE_*, CLAUDE*, XDG_*, GIT_*, ...) that the case set in
    # the runner's own environment, which held none as the case started (above the loop), fails it
    # and goes: every later case and child would get it, and home_guard refuses it only once a
    # child starts (on a host whose branch set it, a host without an OS write sandbox say, that is
    # the first word of it)
    if (my @left = sort grep { $_ =~ $homeguard::DROP_RE } keys %ENV) {
        push @errs, "the case left @left in the runner's own environment (names HOME-GUARD drops)";
        delete @ENV{@left};
    }
    $STEPS_NOT_RUN += @STEP_NOT_RUN;
    # The case's work dirs: c<N> under the system temp folder and, for tmp_base "repo"
    # cases, under the repo's tmp/.
    my @cdirs = grep { -d } map { "$_/c$N" } grep { defined } ($RUN_TMP, $REPO_TMP, $SHORT_TMP);
    if ($mark && @errs) {
        # each pattern is tested on the uncut line (failline): a symptom past the printed cut counts
        my $hit = sub { my ($t) = @_; scalar grep { $t =~ /$_/ } @{ $mark->{fails} } };
        my @other = grep { !$hit->(uncut($_)) } @errs;
        if (!@other) {
            # failed as the mark says. Reported with every failure line, never skipped;
            # its dirs go as a passing case's do (nothing to read that the lines do not say).
            $KNOWN++;
            push @KNOWN_IDS, $id;
            print "not ok $N - $id # TODO known red on $KNOWN_RED_OS: $mark->{why}\n";
            for my $l (@errs) {
                print "#   $l\n";
                print "#     (the mark matched this line past its printed cut)\n" unless $hit->("$l");
            }
            print @CASE_NOTES;
            print map { "#   not run here: $_\n" } @STEP_NOT_RUN;
            remove_in(util::dirname($_), util::basename($_)) for $KEEP ? () : @cdirs;
            next;
        }
        @errs = ("is marked known red on $KNOWN_RED_OS ($mark->{why}), but fails for another reason too: $other[0]",
                 (map { "(not in the mark) $_" } @other[1 .. $#other]), (map { "(every failure line) $_" } @errs));
    } elsif ($mark) {
        @errs = ("is marked known red on $KNOWN_RED_OS ($mark->{why}) but passes: drop the mark");
    }
    if (@errs) {
        $FAILED++;
        push @FAIL_IDS, $id;
        push @FAILED_DIRS, @cdirs;
        print "not ok $N - $id\n";
        print map { "#   $_\n" } @errs;
        print @CASE_NOTES;
        print map { "#   not run here: $_\n" } @STEP_NOT_RUN;
    } else {
        print "ok $N - $id\n";
        print @CASE_NOTES;
        print map { "#   not run here: $_\n" } @STEP_NOT_RUN;
        # R1: a passing case's dirs go now, so a kill later leaves at most the case in flight.
        remove_in(util::dirname($_), util::basename($_)) for $KEEP ? () : @cdirs;
    }
}
print "1..$N\n";
print "# steps not run here (their needs): $STEPS_NOT_RUN\n" if $STEPS_NOT_RUN;
print "# modes compared by the owner write bit only (chmod does not set modes here): $NOACL_CHECKS checks\n" if $NOACL_CHECKS;
print "# passed " . ($N - $FAILED - $SKIPPED - $NOTRUN - $KNOWN) . ", failed $FAILED, skipped $SKIPPED, not run $NOTRUN" . ($KNOWN ? ", known red $KNOWN" : '') . "\n";
print "# known red on $KNOWN_RED_OS (each failed as its mark says): @KNOWN_IDS\n" if @KNOWN_IDS;
if (defined $RECORD) {
    my $rec = grep { $_->[1] eq 'recorded' } @CALLS;
    record_write('calls.tsv', join('', map { join("\t", @$_) . "\n" } ["tag", "state"], @CALLS));
    print "# helper calls " . scalar(@CALLS) . ", recorded $rec, not recorded " . (@CALLS - $rec) . "\n";
}
print "# failed: @FAIL_IDS\n" if @FAIL_IDS;
print "# not run (" . join(', ', map { "needs $_: $NOTRUN_WHAT{$_}" } sort keys %NOTRUN_WHAT) . "): @NOTRUN_IDS\n" if @NOTRUN_IDS;
print "# zones with no tz database file here, run in their exact POSIX form: "
    . join(', ', map { "$_ as $ZONE_MAPPED{$_}" } sort keys %ZONE_MAPPED) . "\n" if %ZONE_MAPPED;
my $EMPTY_SHARD = ($SHARD_N || $PART) && !defined $FILTER && !$STEPS_RUN;
print '# ' . ($SHARD_N ? "shard $SHARD_K/$SHARD_N" : "part $PART") . " ran no step of any case: failed\n" if $EMPTY_SHARD;
my $NO_NATIVE = defined $MODE && $MODE ne 'perl' && !$RAN_NATIVE;
print "# mode $MODE: $RAN_NATIVE helper calls ran natively, $RAN_PERL in Perl\n" if defined $MODE && $MODE ne 'perl';
print "# mode $MODE ran no call natively: failed\n" if $NO_NATIVE;
my $EXIT = $FAILED || $EMPTY_SHARD || $NO_NATIVE ? 1 : 0;
cleanup();
# the last line of a --mode run: tools/lib/suite_modes.py takes a log without it as cut short
print "# mode $MODE: the run ended, exit $EXIT\n" if defined $MODE;
exit($EXIT);

# cleanup(): R2-R4, once per run (the normal end, or END after a die or a signal). --keep
# keeps everything; a failed case keeps its c<N> dirs and stage/ (the staged plugin it ran
# against) and everything else goes; otherwise both work dirs go. Helper processes still
# running (a killed run) are stopped first, so none of them writes into a removed dir, and then
# every process a sandboxed child left (reap_left): a run that a signal ends mid-step (a TERM
# from outside, or one a sandboxed child sends this runner) has not reaped that step yet, and a
# survivor could swap a folder of the work dirs for a link while the removal walks them. When
# one may still run, nothing is removed (`# kept:`, with why on stderr). No INT, TERM or HUP
# ends the cleanup half-way (KILL still does: then the work dirs stay).
sub cleanup {
    return if $CLEANED++;
    local @SIG{qw(INT TERM HUP)} = ('IGNORE') x 3;
    for my $pid (keys %KIDS) { kill 'TERM', $pid }
    for my $pid (keys %KIDS) {
        my $t0 = util::clock_ms();
        while (waitpid($pid, POSIX::WNOHANG()) == 0) {
            if (util::clock_ms() - $t0 > 2000) { kill 'KILL', $pid; waitpid($pid, 0); last }
            util::sleep_ms(10);
        }
    }
    %KIDS = ();
    my @left = reap_left();
    my @work = grep { defined && -d } ($RUN_TMP, $REPO_TMP, $SHORT_TMP);
    if (@left) {
        print STDERR "run.pl: work dirs not removed: $_\n" for @left;
        print '# kept: ' . join(' ', @work) . "\n" if @work;
    } elsif ($KEEP) {
        print "# work dirs kept: @work\n" if @work;
        strip_stage_marks(@work);
    } elsif (@FAILED_DIRS) {
        my %keep = map { ($_ => 1) } @FAILED_DIRS, (defined $RUN_TMP ? "$RUN_TMP/stage" : ());
        for my $w (@work) {
            remove_in($w, grep { !$keep{"$w/$_"} } util::list_dir($w));
            rmdir $w;
        }
        print '# kept: ' . join(' ', sort grep { -d } keys %keep) . "\n";
        strip_stage_marks(grep { -d } keys %keep);
    } else {
        remove_tree($_) for @work;
        print "# work dirs removed\n" if $VERBOSE;
    }
    # R4: the repo's tmp/ goes too when nothing else is in it (rmdir fails otherwise).
    rmdir $REPO_TMP_BASE if defined $REPO_TMP && -d $REPO_TMP_BASE;
    Isolate::_reaper_stop();
}

# reap_left() -> what may still run (texts; empty: nothing): every sandboxed child's session is
# killed (reap), and every process whose sandbox holds this run's mark (reap_marked, up to three
# tries when the reaper fails), one that left its session too: so none outlives this run into the
# removal of its work dirs.
sub reap_left {
    my @left;
    for my $pid (sort keys %SESSIONS) {
        delete $KIDS{$pid};
        push @left, "a process the sandboxed child $pid left in its session may still run: $@" =~ s/\s+\z//r
            unless eval { reap($pid); 1 };
    }
    if (defined $SANDBOX_MARK) {
        my ($n, $why);
        for (1 .. 3) {
            $n = eval { Isolate::reap_marked($SANDBOX_MARK) };
            last if defined $n;
            $why = $@ =~ s/\s+\z//r;
            Isolate::_reaper_stop();
        }
        push @left, "a process of this run's sandbox may still run: $why" unless defined $n;
    }
    return @left;
}

# The test-stage markers: helper/lib/testgate.pm's (test mode) and settings.pm's consent seam. A kept
# work dir keeps its staged plugin copies for a look, never as a test stage: the markers go, and a
# note says how to bring one back. Self-check: none may be left (BH-6-runner-cleanup checks it too).
our (@STAGE_MARKS, $STAGE_NOTE);
BEGIN { @STAGE_MARKS = ('.store-test-stage', '.test-consent-home'); $STAGE_NOTE = 'STAGE-MARKERS-REMOVED.txt' }
sub strip_stage_marks {
    my (@dirs) = @_;
    my ($n, @left) = (0);
    my $walk;
    $walk = sub {
        my ($d, $strip) = @_;
        opendir(my $dh, $d) or return;
        my @e = grep { $_ ne '.' && $_ ne '..' } readdir $dh;
        closedir $dh;
        my $here = 0;
        for my $x (@e) {
            my $p = "$d/$x";
            if (grep { $_ eq $x } @STAGE_MARKS) {
                if (!$strip) { push @left, $p; next }
                if (unlink $p) { $n++; $here++ } else { push @left, $p }
                next;
            }
            $walk->($p, $strip) if -d $p && !-l $p;
        }
        if ($here) {
            util::write_atomic("$d/$STAGE_NOTE", "The test runner removed this copy's test-stage markers (@STAGE_MARKS) when it kept it\n"
                . "(helper/lib/testgate.pm). Write .store-test-stage here again to run this copy in test mode.\n", 0644);
        }
    };
    $walk->($_, 1) for @dirs;
    $walk->($_, 0) for @dirs;
    print "# kept work dirs: $n test-stage markers removed\n" if $n;
    print "# WARNING: a kept work dir still holds a test-stage marker: $_\n" for @left;
    return scalar @left;
}

# R5: a work dir this runner made (store-h-<pid>-<6 hex>) directly under the system temp
# folder, /tmp or the repo's tmp/ (or a folder the caller names, for the self-tests).
sub _work_dir_ok {
    my ($d, @parents) = @_;
    return 0 unless defined $d && util::basename($d) =~ /\Astore-h-\d+-[0-9a-f]{6}\z/ && -d $d && !-l $d;
    @parents = (($SYS_TMPDIR // ()), '/tmp', $REPO_TMP_BASE) unless @parents;
    my $parent = Cwd::abs_path(util::dirname($d)) // return 0;
    for my $p (@parents) {
        next unless defined $p && $p ne '';
        my $rp = Cwd::abs_path($p) // next;
        return 1 if $rp eq $parent;
    }
    return 0;
}

# remove_tree(dir [, parents...]): only a work dir (R5); links are removed, never
# followed; folders a case made read-only are opened up first.
sub remove_tree {
    my ($d, @parents) = @_;
    return unless _work_dir_ok($d, @parents);
    _rm_tree($d);
}

# remove_in(work dir, names...): entries of a work dir (R5 applies to the work dir).
sub remove_in {
    my ($w, @names) = @_;
    return unless _work_dir_ok($w);
    for my $n (@names) {
        next if !defined $n || $n eq '' || $n =~ m{/} || $n eq '.' || $n eq '..';
        _rm_tree("$w/$n");
    }
}

# _rm_tree(path): path goes, by File::Path's remove_tree. It never follows a link: it enters each
# folder by chdir and checks by dev and inode that it is the folder it lstat'ed (and, back up, the
# parent it left), and removes the names in it from there, so a folder swapped for a link while
# the walk runs is never entered and no name is looked up through one (a path string re-read
# through a swapped folder could delete a file in a home). On such a swap the walk
# stops, what is left stays, and stderr says so. A folder a case left without search permission
# is opened up through a handle checked the same way; one without read permission either is
# opened up by its name, checked by dev and inode before and after, and the walk runs once more.
sub _rm_tree {
    my ($p) = @_;
    my @l = lstat $p or return;
    if (!-d _) { unlink $p; return }
    require File::Path;
    my $cwd = Cwd::getcwd();
    my $back;
    opendir($back, '.') or undef $back;
    my @why;
    for my $try (1, 2) {
        my $err;
        my $ok = eval { File::Path::remove_tree($p, { error => \$err, safe => 0 }); 1 };
        my $died = $ok ? undef : ($@ =~ s/\s+\z//r);
        # File::Path goes back to the folder it started in, but not after it stops on a swap
        if (!$ok) { ($back && eval { chdir($back) }) or (defined $cwd && chdir($cwd)) }
        my @err = map { [%$_] } @{ $err || [] };
        @why = ((defined $died ? ($died) : ()), map { $_->[0] eq '' ? $_->[1] : "$_->[0]: $_->[1]" } @err);
        last if !@why || !(lstat $p) || defined $died || $try == 2;
        my $opened = 0;
        for my $f (map { $_->[0] } grep { $_->[0] ne '' && $_->[1] =~ /\Acannot (?:chdir to child|make child directory read-write-exec|opendir)/ } @err) {
            my @a = lstat $f or next;
            next unless -d _;
            chmod 0700, $f;
            my @b = lstat $f;
            if (!@b || "$a[0]:$a[1]" ne "$b[0]:$b[1]" || !-d _) { push @why, "$f changed while it was opened up"; $opened = -1; last }
            $opened++;
        }
        last if $opened <= 0;
    }
    print STDERR "run.pl: not all of $p was removed: " . join('; ', @why) . "\n" if @why && (lstat $p);
}

# ---------------------------------------------------------------- one case
# sequence_case(case) -> the case with its steps from tests/fixtures/sequences/<id>/ (the
# sequence format, tests/fixtures/README.md "Sequences"): input.json's sid, now, env,
# store_test_claude_pid, repo and seed, then each step with its transcript_append appended to
# the payload's transcript_path before it runs; expected.json's step_asserts join the expect of
# the step they follow (absent_rows -> rows_absent; an assert's fields_ge goes on its last
# rows entry that names fields). The case's own keys (tz, note, needs) stay.
sub sequence_case {
    my ($case) = @_;
    my $dir = "sequences/$case->{sequence}";
    my $in = jsonc::decode(util::read_file("$FIXTURES_DIR/$dir/input.json") // die "no $dir/input.json\n");
    my $ex = -f "$FIXTURES_DIR/$dir/expected.json" ? jsonc::decode(util::read_file("$FIXTURES_DIR/$dir/expected.json")) : {};
    my %c = %$case;
    $c{sid} //= $in->{sid};
    $c{now} //= $in->{now};
    $c{env} = { %{ $in->{env} || {} }, (defined $in->{store_test_claude_pid} ? (STORE_TEST_CLAUDE_PID => $in->{store_test_claude_pid}) : ()), %{ $case->{env} || {} } };
    my @setup;
    if (defined $in->{repo}) {
        my $rc = jsonc::decode(util::read_file("$FIXTURES_DIR/$in->{repo}"));
        (my $name = $in->{repo}) =~ s{^repos/}{};
        push @setup, { repo_fixture => $name, at => '$TMP/' . ($rc->{dir} // 'repo') };
    }
    push @setup, map { my %s = %$_; delete $s{note}; $s{subst} = jsonc::true() if exists $s{copy}; \%s } @{ $in->{seed} || [] };
    my %asserts;
    for my $a (@{ $ex->{step_asserts} || [] }) { push @{ $asserts{ $a->{after_step} } }, $a }
    my @steps = ({ name => "$case->{sequence}: setup", setup => \@setup });
    my $i = 0;
    for my $s (@{ $in->{steps} || [] }) {
        $i++;
        my %st = (name => "$case->{sequence} step $i" . (defined $s->{note} ? ": $s->{note}" : ''), now => $s->{now}, argv => $s->{argv},
                  stdin => $s->{stdin}, (exists $s->{env} ? (env => $s->{env}) : ()), (exists $s->{capture} ? (capture => $s->{capture}) : ()));
        my %x = %{ $s->{expect} || {} };
        delete $x{stdout} if exists $x{stdout} && !defined $x{stdout};
        if (defined $s->{transcript_append}) {
            my $p = jsonc::decode(util::read_file("$FIXTURES_DIR/$s->{stdin}") // die "no $s->{stdin}\n");
            $st{setup} = [{ append => $s->{transcript_append}, to => $p->{transcript_path} }];
        }
        for my $a (@{ $asserts{$i} || [] }) {
            push @{ $x{files} }, @{ $a->{files} || [] };
            my @rows = @{ $a->{rows} || [] };
            if ($a->{fields_ge}) { my ($last) = grep { $_->{fields} } reverse @rows; $last->{fields_ge} = $a->{fields_ge} if $last }
            push @{ $x{rows} }, @rows;
            push @{ $x{rows_absent} }, @{ $a->{absent_rows} || [] };
            push @{ $x{joined} }, @{ $a->{joined} || [] };
        }
        $st{expect} = \%x;
        push @steps, \%st;
    }
    # metrics {join_conflict: n}: the status count after the last step
    if (ref $ex->{metrics} eq 'HASH' && defined $ex->{metrics}{join_conflict}) {
        push @steps, { name => "$case->{sequence}: status counts join_conflict", argv => ['status', '--sid', '$SID'],
                       expect => { exit => 0, stdout_has => ["^compactions: .* . join_conflict $ex->{metrics}{join_conflict}:\$"] } };
    }
    $c{steps} = \@steps;
    return \%c;
}

sub run_case {
    my ($case, $cdir) = @_;
    $case = sequence_case($case) if defined $case->{sequence};
    my $tb = $case->{tmp_base} // '';
    my $tmp = ($tb eq 'repo' ? repo_tmp() : $tb eq 'short' ? short_tmp() : $RUN_TMP) . "/c$N";
    util::mkdir_p("$tmp/home");
    util::mkdir_p("$tmp/tmpdir");
    my %V;
    $V{TMP} = Cwd::abs_path($tmp);
    # the case's folder is all its sandboxed children may write (sandboxed); pinned while the
    # case runs (Isolate::pin_scope), so a step that swapped it for a link fails every later check
    local $CASE_TMP = $V{TMP};
    my $case_pin = Isolate::pin_scope($V{TMP});
    local %CASE_LAUNCHERS = ();
    local @CASE_RO = ();
    local $TRUSTED_STATE = $TRUSTED_STATE;
    # R6: byte caps count $TMP at $TMP_REF_BYTES, except under the repo's tmp/ and with
    # "tmp_norm": false (a JSON false; any other value keeps the count)
    $V{TMP_NORM} = $tb eq 'repo' || (jsonc::is_bool($case->{tmp_norm}) && !$case->{tmp_norm}) ? 0 : 1;
    $V{HOME} = "$V{TMP}/home";
    # verdict 8 §9: a rulings suite case runs with the setting turned on (child_env, rulings_suite_on)
    $V{' rulings_on'} = rulings_suite_on($case);
    # HOME-GUARD: the case's temp HOME for everything the case runs, in-process (builtins) or as
    # a child (a helper call gets it through child_env; git, ps and child runs inherit it)
    local $ENV{HOME} = $V{HOME};
    delete local $ENV{CLAUDE_CONFIG_DIR};
    $V{SID} = $case->{sid} // $DEFAULT_SID;
    $V{SID8} = substr($V{SID}, 0, 8);
    $V{PLUGIN} = $STAGE;
    $V{FIX} = $FIXTURES_DIR;
    $V{CASE} = $cdir;
    $V{BRAND} = $BRAND;
    $V{HOST} = $HOSTNAME;
    # the real Claude Code binary only for a case or step that needs it (the Isolation note)
    my $needs_claude = grep { $_ eq 'claude' } map { @{ ref $_ eq 'ARRAY' ? $_ : [] } }
        $case->{needs}, map { $_->{needs} } grep { ref $_ eq 'HASH' } @{ $case->{steps} || [] };
    $V{CLAUDE_BIN} = $CLAUDE_BIN if $needs_claude;
    local $CASE_CLAUDE = $needs_claude ? 1 : 0;
    $V{TYPES} = types_file();
    # The runner's own pid (and $RUNNER_LSTART its start time, lstart_var): the parent every
    # helper call it starts sees (the launcher execs perl), for cases that stand the runner in
    # for Claude Code. $V{LSTART1} and $V{RUNNER_LSTART}: both start times in the runner's
    # own zone ($RUN_TZ); the placeholders follow the zone in force, until step 1 the case's.
    $V{RUNNER_PID} = $$;
    # $FOREIGN_PID{N} / $DEAD_PID{N}: never the runner's pid (pid_tokens; a refused case dies here)
    pid_tokens($case, \%V, $cdir);
    $V{LSTART1} = $ASSUME_MISSING{'unix-pid1'} ? '' : lstart_in(1, $RUN_TZ);
    $V{RUNNER_LSTART} = lstart_in($$, $RUN_TZ);
    lstart_zone(\%V, step_tz(undef, $case, \%V));
    $V{' case_tz'} = $V{' tz'};
    $V{' before_steps'} = 1;
    # "manifest": {dotted path in plugin.json: value}: this case runs against its own
    # staged copy whose plugin.json holds these values (e.g. a non-ASCII description).
    $V{PLUGIN} = stage_variant($case->{manifest}, "$V{TMP}/plugin") if ref $case->{manifest} eq 'HASH';
    # "consent_home": "account": this case runs against a staged copy without the test
    # consent seam, so the consent folder is the account's ~/.claude (CR-F34); the case's
    # HOME is then foreign and the consent keys take their safe values.
    if (($case->{consent_home} // '') eq 'account') {
        copy_tree($V{PLUGIN}, "$V{TMP}/plugin-account");
        unlink "$V{TMP}/plugin-account/.test-consent-home";
        $V{PLUGIN} = "$V{TMP}/plugin-account";
    }
    # "test_stage": false: this case runs against a staged copy without the test-stage marker
    # (helper/lib/testgate.pm), as a normal run sees an installed plugin: STORE_TEST_MODE=1 and every
    # STORE_TEST_* variable the runner passes are then ignored by the helper.
    if (exists $case->{test_stage} && !$case->{test_stage}) {
        copy_tree($V{PLUGIN}, "$V{TMP}/plugin-nostage");
        unlink "$V{TMP}/plugin-nostage/.store-test-stage";
        $V{PLUGIN} = "$V{TMP}/plugin-nostage";
    }
    # those copies are this runner's own: their launchers run outside the sandbox (runs_helper),
    # so they stay read-only to the case's sandboxed children and are checked like the stage. A
    # stage_overlay copy below holds the case's own files: it is the case's code, not this
    # runner's, and its launcher runs in the sandbox.
    for my $d (grep { -d } "$V{TMP}/plugin", "$V{TMP}/plugin-account", "$V{TMP}/plugin-nostage") {
        push @CASE_RO, $d;
        %CASE_LAUNCHERS = (%CASE_LAUNCHERS, launcher_ids($d));
    }
    $TRUSTED_STATE = trusted_state();
    # "stage_overlay": {"<path under plugin/>": "<file, placeholders filled>"}: this case runs
    # against a staged copy with those files replaced (AT-WF-01: a ctx-recording watcher seam).
    if (ref $case->{stage_overlay} eq 'HASH') {
        my $dst = "$V{TMP}/plugin-overlay";
        copy_tree($V{PLUGIN}, $dst);
        for my $rel (sort keys %{ $case->{stage_overlay} }) {
            my $src = subst($case->{stage_overlay}{$rel}, \%V);
            my $data = util::read_file($src);
            die "stage_overlay: $src missing\n" unless defined $data;
            write_guard('a stage overlay at', "$dst/$rel");
            write_text("$dst/$rel", $data, '0644');
        }
        $V{PLUGIN} = $dst;
    }
    # "plugin_at": "<folder>": this case runs against a copy of its staged plugin at that folder
    # (by real path), e.g. Claude Code's plugin cache layout <config>/plugins/cache/<m>/<name>/<version>
    # (0.1.3 version skew: the install scope comes from the copy's folder)
    if (defined $case->{plugin_at} && !ref $case->{plugin_at}) {
        my $dst = subst($case->{plugin_at}, \%V);
        copy_tree($V{PLUGIN}, $dst);
        $V{PLUGIN} = Cwd::abs_path($dst) // $dst;
    }
    $V{PLUGIN_PARENT} = util::dirname($V{PLUGIN});
    # The launcher by its real path: the one the helper itself prints in the commands it
    # writes (ctx::store_cmd, from the real path of main.pl; the temp folder may be a link).
    $V{STORE} = "$V{PLUGIN}/$LAUNCHER_DIR/$BRAND-store";
    $V{STORE} = Cwd::abs_path($V{STORE}) // $V{STORE};
    # the restart launcher's env name, as tools/build's launch_env(): the name in upper case,
    # `-` as `_`, then `_LAUNCH` (usable as an env name: "env": {"$LAUNCH_ENV": ...})
    $V{LAUNCH_ENV} = do { (my $n = uc $BRAND) =~ s/-/_/g; "${n}_LAUNCH" };
    # the staged manifest's version (the backstop cursor of the cross-session finish keys on it)
    $V{PLUGIN_VERSION} = do { my $m = eval { jsonc::decode(util::read_file("$V{PLUGIN}/.claude-plugin/plugin.json")) }; ref $m eq 'HASH' ? $m->{version} // '0.0.0' : '0.0.0' };
    my %cenv = %{ $case->{env} || {} };
    my $sub = sub { subst($_[0], \%V) };
    # State root (0.1.2): the default root is the staged manifest's default (~/.local/state/<brand>/handoffs);
    # $LEGACY is the old default ~/.claude/handoffs, read while handoff_root is unset
    my $droot = do { my $m = eval { jsonc::decode(util::read_file("$V{PLUGIN}/.claude-plugin/plugin.json")) };
                     ref $m eq 'HASH' && ref $m->{userConfig} eq 'HASH' && ref $m->{userConfig}{handoff_root} eq 'HASH'
                         ? $m->{userConfig}{handoff_root}{default} : undef } // '~/.local/state/' . $BRAND . '/handoffs';
    $droot =~ s{\A~/}{$V{HOME}/};
    $V{LEGACY} = "$V{HOME}/.claude/handoffs";
    $V{ROOT} = defined $cenv{CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT} ? $sub->($cenv{CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT}) : $droot;
    $V{WATCH} = defined $cenv{CLAUDE_PLUGIN_OPTION_LOG_DIR} ? $sub->($cenv{CLAUDE_PLUGIN_OPTION_LOG_DIR}) : "$V{ROOT}/.watch";
    # the default disposable root is the staged manifest's too (~/.local/state/<brand>/disposable); $LEGACY_DISP
    # is the old default ~/.claude/trash-staging, read while disposable_root is unset
    my $ddisp = do { my $m = eval { jsonc::decode(util::read_file("$V{PLUGIN}/.claude-plugin/plugin.json")) };
                     ref $m eq 'HASH' && ref $m->{userConfig} eq 'HASH' && ref $m->{userConfig}{disposable_root} eq 'HASH'
                         ? $m->{userConfig}{disposable_root}{default} : undef } // '~/.local/state/' . $BRAND . '/disposable';
    $ddisp =~ s{\A~/}{$V{HOME}/};
    $V{LEGACY_DISP} = "$V{HOME}/.claude/trash-staging";
    $V{DISP} = defined $cenv{CLAUDE_PLUGIN_OPTION_DISPOSABLE_ROOT} ? $sub->($cenv{CLAUDE_PLUGIN_OPTION_DISPOSABLE_ROOT}) : $ddisp;
    # a case's vars (and its captures, own_var) never redefine this runner's own names: $STORE,
    # $PLUGIN, $TMP and the rest say where the staged launcher and the work dirs are
    vars_guard($case);
    my $vars = subst_deep($case->{vars} || {}, \%V);
    %V = (%V, %$vars);
    if (defined $RECORD) {
        my %m = map { ($_ => $V{$_}) } grep { defined $V{$_} && $V{$_} ne '' }
                qw(TMP HOME ROOT WATCH DISP PLUGIN SID HOST FIX CASE RUNNER_PID CLAUDE_BIN TYPES);
        $m{REPO} = $REPO;
        $m{STAGE} = $STAGE;
        # $LSTART1 and $RUNNER_LSTART as the case's helper calls get them before a step sets its
        # own zone (lstart_var in the case's zone, step_tz), not as %V holds them (the runner's
        # own zone), with that zone: the converter reads them back in it, never in the converting
        # host's zone
        my $ctz = $V{' case_tz'};
        for my $p (['LSTART1', 1], ['RUNNER_LSTART', $$]) {
            my $v = $p->[1] == 1 && $ASSUME_MISSING{'unix-pid1'} ? '' : lstart_in($p->[1], $ctz);
            $m{ $p->[0] } = $v if $v ne '';
        }
        $m{LSTART_TZ} = $ctz // 'UTC';
        # the case's pid token values (pid_tokens), so a converter can read them back as tokens
        $m{PIDS} = { %{ $V{' pids'} } } if $V{' pids'} && %{ $V{' pids'} };
        $m{case} = $case->{id} // util::basename($cdir);
        record_write("map/$N.json", jsonc::encode_bytes(\%m) . "\n");
    }
    my @steps = $case->{steps} ? @{ $case->{steps} } : ({ %$case, then => undef });
    push @steps, @{ $case->{then} } if !$case->{steps} && ref $case->{then} eq 'ARRAY';
    my @errs;
    my $i = 0;
    $V{' before_steps'} = 0;
    STEP: for my $st (@steps) {
        $i++;
        my $label = $st->{name} // "step $i";
        # the zone this step's helper calls get, for $LSTART1 / $RUNNER_LSTART (lstart_var)
        lstart_zone(\%V, step_tz($st, $case, \%V));
        lstart_zone_check(\%V, $label);
        my $now = $st->{now} // $case->{now};
        $V{TODAY} = defined $now ? substr($now, 0, 10) : POSIX::strftime('%Y-%m-%d', localtime);
        # a step "needs" what this machine lacks: not run (its index stays, so later steps keep theirs)
        my @miss = missing_needs($st->{needs});
        # "options": {key: value} (case level before step 1, and per step): plugin options in
        # the case's settings file, pluginConfigs["<brand>@m"].options, merged into the file.
        # The way to give a file-only key (consent keys, queue_cmd, prod_patterns).
        for my $o (($i == 1 ? $case->{options} : undef), (@miss ? undef : $st->{options})) {
            next unless ref $o eq 'HASH';
            my $e = eval { write_options(subst_deep($o, \%V), \%V); 1 };
            if (!$e) { push @errs, "$label options: $@"; last STEP }
        }
        if (@miss) { push @STEP_NOT_RUN, "step $i" . (defined $st->{name} ? " ($st->{name})" : '') . " (needs @miss)"; next }
        $STEPS_RUN++;
        for my $s (@{ $st->{setup} || [] }) {
            my $e = eval { setup($s, \%V, $case, $st, $cdir); 1 };
            if (!$e) { push @errs, "$label setup: $@"; last STEP }
        }
        if ($st->{risk_corpus}) {
            my @le = eval { risk_corpus($st, $case, \%V, $cdir, $i) };
            push @le, "risk_corpus error: $@" if $@;
            push @errs, map { "$label: $_" } @le;
            next;
        }
        if ($st->{lib}) {
            my @le = eval { builtin($st->{lib}, subst_deep($st->{args} || {}, \%V), $cdir, \%V) };
            push @le, "builtin error: $@" if $@;
            push @errs, map { "$label: $_" } @le;
            next;
        }
        if (!$st->{argv} && !$st->{exec} && !$st->{setup} && is_setup_action($st)) {
            my $e = eval { setup($st, \%V, $case, $st, $cdir); 1 };
            if (!$e) { push @errs, "$label setup: $@"; last STEP }
            next;
        }
        next unless $st->{argv} || $st->{exec};
        my $res = invoke($st, $case, \%V, $cdir, $i);
        push @errs, map { relabel("$label: ", $_) } check($st->{expect} || {}, $res, \%V, $st);
        capture($st->{capture}, $res->[0]{out}, \%V) if $st->{capture} && @$res;
        if ($VERBOSE) {
            for my $r (@$res) { print "#   [$label] exit $r->{exit}\n"; print map { "#   | $_\n" } split /\n/, chars(substr($r->{out}, 0, 4000)) }
        }
    }
    # case "teardown": setup actions run after the steps, also when one failed (a folder's mode restored)
    for my $s (@{ $case->{teardown} || [] }) {
        my $e = eval { setup($s, \%V, $case, {}, $cdir); 1 };
        push @errs, "teardown: $@" if !$e;
    }
    return @errs;
}

sub vars_guard {
    my ($case) = @_;
    my @own = grep { $OWN_VARS{$_} } sort keys %{ ref $case->{vars} eq 'HASH' ? $case->{vars} : {} };
    die "vars may not set this runner's own names: @own\n" if @own;
}

sub write_options {
    my ($o, $V) = @_;
    # HOME-GUARD: the runner writes the case HOME's .claude/settings.json itself; a .claude a step
    # linked into a real config folder would take the write (and its rename) there
    home_guard({ %ENV, HOME => $V->{HOME} }, 'options');
    my $f = write_guard('the options in', "$V->{HOME}/.claude/settings.json");
    my $raw = -f $f ? util::read_file($f) : undef;
    my $s = defined $raw ? eval { jsonc::decode($raw) } : undef;
    $s = {} unless ref $s eq 'HASH';
    $s->{pluginConfigs} = {} unless ref $s->{pluginConfigs} eq 'HASH';
    my $k = "$BRAND\@m";
    $s->{pluginConfigs}{$k} = {} unless ref $s->{pluginConfigs}{$k} eq 'HASH';
    $s->{pluginConfigs}{$k}{options} = {} unless ref $s->{pluginConfigs}{$k}{options} eq 'HASH';
    $s->{pluginConfigs}{$k}{options}{$_} = $o->{$_} for keys %$o;
    write_text($f, jsonc::encode_bytes($s) . "\n", '0600');
}

# chars(bytes) -> the text as characters (UTF-8 decoded when it is valid UTF-8), for
# printing helper output through the UTF-8 STDOUT layer.
sub chars {
    my ($s) = @_;
    $s //= '';
    return $s if utf8::is_utf8($s);
    my $c = $s;
    return utf8::decode($c) ? $c : $s;
}

# A failure line that quotes output prints it cut (cut_line), and keeps the uncut line beside
# the printed one: a failline object, which reads as its printed (cut) text everywhere and
# gives the uncut text to uncut(). A known_red mark is tested on the uncut text, so a known
# symptom past the cut still matches (in a Windows log AT-RM-15-16's `handoff mode`
# line ended 61 characters before the 1500-character cut, which a longer temp path or one more
# status line would cross).
{
    package failline;
    use overload '""' => sub { $_[0]{cut} }, fallback => 1;
    sub new { my ($class, $cut, $full) = @_; return bless { cut => $cut, full => $full }, $class }
}

# cut_line(head, text, n, quote = as is, tail = '') -> head . quote(the first n characters of
# text) . tail, and when that cut anything, a failline that keeps head . quote(text) . tail.
sub cut_line {
    my ($head, $text, $n, $quote, $tail) = @_;
    $quote //= sub { $_[0] };
    $tail //= '';
    my $cut = $head . $quote->(substr($text, 0, $n)) . $tail;
    return length($text) > $n ? failline->new($cut, $head . $quote->($text) . $tail) : $cut;
}

# relabel(prefix, line) -> the line with prefix before it, a failline staying one
sub relabel {
    my ($p, $l) = @_;
    return ref $l eq 'failline' ? failline->new($p . $l->{cut}, $p . $l->{full}) : "$p$l";
}

# uncut(line) -> the whole text of a failure line (a failline's uncut form)
sub uncut { my ($l) = @_; return ref $l eq 'failline' ? $l->{full} : "$l" }

my %SECRET;
# The joined fragments of tests/fixtures/secrets/corpus.json entry <id> (fixtures README).
sub secret_value {
    my ($id) = @_;
    if (!%SECRET) {
        my $c = eval { jsonc::decode(util::read_file("$FIXTURES_DIR/secrets/corpus.json")) } || {};
        $SECRET{ $_->{id} } = join('', @{ $_->{fragments} || [] }) for @{ $c->{entries} || [] };
    }
    die "no secret corpus entry $id\n" unless exists $SECRET{$id};
    return $SECRET{$id};
}

sub subst {
    my ($s, $V) = @_;
    return $s unless defined $s && !ref $s;
    # Fixture placeholders (tests/fixtures/README.md): $SECRET{<id>}, {{plugin}}, {{marketplace}}, $FIXTURES.
    $s =~ s/\$SECRET\{([a-z0-9-]+)\}/secret_value($1)/ge;
    $s =~ s/\{\{plugin\}\}/$BRAND/g;
    $s =~ s/\{\{marketplace\}\}/$MARKETPLACE/g;
    $s =~ s/\$FIXTURES\b/$FIXTURES_DIR/g;
    # $FOREIGN_PID{N} / $DEAD_PID{N}: the pid the runner gave that token for this case (pid_tokens)
    $s =~ s/$PID_TOKEN_RE/pid_token($1, $2, $V)/ge;
    $s =~ s{\$\{(TMP|HOME|ROOT|WATCH|SID8|SID|PLUGIN|STORE|FIX|CASE|BRAND|HOST|CLAUDE_BIN|DISP|TODAY|LEGACY_DISP|LEGACY)\}}{$V->{$1} // ''}ge;
    $s =~ s/\$(TMP|HOME|ROOT|WATCH|SID8|SID|PLUGIN|STORE|FIX|CASE|BRAND|HOST|CLAUDE_BIN|DISP|TODAY|LEGACY_DISP|LEGACY)\b/$V->{$1} \/\/ ''/ge;
    # $LSTART1 / $RUNNER_LSTART (lstart_var), then any other $NAME the case defined (vars) or a
    # step captured; unknown names stay as written.
    $s =~ s/\$([A-Z][A-Z0-9_]*)/my $n = $1; $n eq 'LSTART1' || $n eq 'RUNNER_LSTART' ? lstart_var($n, $V) : exists $V->{$n} && defined $V->{$n} ? $V->{$n} : "\$$n"/ge;
    return $s;
}

sub subst_deep {
    my ($x, $V) = @_;
    # a JSON string that is one pid token and nothing else is that pid as a number: a record's
    # "pid" member, a wanted json value (pids are numbers in every record the helper writes)
    return 0 + pid_token($1, $2, $V) if defined $x && !ref $x && $x =~ /\A$PID_TOKEN_RE\z/;
    return subst($x, $V) unless ref $x;
    return [map { subst_deep($_, $V) } @$x] if ref $x eq 'ARRAY';
    return { map { subst($_, $V) => subst_deep($x->{$_}, $V) } keys %$x } if ref $x eq 'HASH';
    return $x;
}

# Pid tokens. A case's stand-in process world (lib/identity.pm's seams: STORE_TEST_PROC_ROOT, a
# stand-in /proc, with STORE_TEST_WINPIDS, STORE_TEST_PS_W and STORE_TEST_PROC_STARTS) keys the
# runner's own pid ($RUNNER_PID: kill 0 must reach a live process there), so a fixed number that
# means another process reads as the runner's whenever the runner runs as that number: a runner
# running as pid 22192 would fail WIN-ID-01, -07 and -09, whose 22192 is a claude with no MSYS pid.
# A case writes such a pid as a token whose value this runner picks once per case, the same in
# every string of it and in every file it fills placeholders in (pid_sources):
#   $FOREIGN_PID{N}  a process that is not the runner: N, unless the runner runs as N, then N + d,
#                    the one offset d of all the case's tokens (pid_tokens: their order and gaps
#                    kept) that puts none on the runner's pid or on a number the case's text
#                    holds outside its tokens (a stand-in key a case wrote as a number);
#   $DEAD_PID{N}     the same, and no live process either (kill 0 neither reaches it nor is
#                    refused), checked as the case starts, and in none of the three windows of
#                    $PID_NEAR pids above the runner's pid, the highest pid it spawned and the last
#                    one (pid_near), where its later children land on a host that hands out pids
#                    in rising order: a lock owner or leftover pid that must read gone (999999 is
#                    a pid on Linux, where pid_max may be 4194304).
# The offset is found by trying each in turn, upward from 0 to the host's highest pid (pid_top),
# then the whole set wrapped to start again at pid 2, until one passes: no cap, so the pick fails
# only if every pid in the host's range is taken (a die that names it), never because the host's
# pids have climbed far above the runner's own.
# So the value is N on almost every run and in every recording; it differs only when N would
# have collided. A JSON string that is one token alone is written as a number (subst_deep).
# -v prints each token's value as a `#   [pids]` line; a --record map holds them (PIDS). pid_lint
# refuses, every run and on any host, a case that writes such a pid bare where its stand-in world
# reads one, or a token's number bare beside the token (a half-converted case would pass until
# the run that collides), in the places pid_lint's note lists, its whole scope: a form it does
# not read is a known limit, named there. A number inside a date or a clock time
# (`2026-10-21T10:00:00`, an lstart `Wed Oct 21 09:00:00 2026`) is no pid: pid_scan does not read it.
# ($PID_TOKEN_RE, $PID_CEIL, @PID_WORLD_SEAMS, $PID_KEY_RE, $PID_NEAR, $PID_SELF: set above the case loop.)

sub pid_alive { my ($p) = @_; return (kill(0, $p) || $!{EPERM}) ? 1 : 0 }

# pid_top() -> one above the highest pid this host hands out, where the pick wraps (pid_tokens):
# Linux's /proc/sys/kernel/pid_max, macOS's 99999 (xnu's PID_MAX, which no pid reaches), else
# $PID_CEIL (MSYS and Cygwin: a Cygwin pid stays below it, lib/identity.pm $CYG_MAX_PID); read once
my $PID_TOP;
sub pid_top {
    return $PID_TOP if $PID_TOP;
    my $t;
    if ($^O eq 'linux') {
        my $r = util::read_file('/proc/sys/kernel/pid_max');
        $t = $1 if defined $r && $r =~ /\A\s*([0-9]+)/;
    } elsif ($^O eq 'darwin') {
        $t = 99999;
    }
    $t = $PID_CEIL unless defined $t && $t > 300 && $t <= $PID_CEIL;
    return $PID_TOP = $t;
}

# pid_near(pid) -> 1 when pid is in one of three windows of $PID_NEAR pids: above the runner's own
# pid, above the highest pid it has spawned ($PID_HIGH: on a host with rising pids its next
# children land above that one) and above the last one ($PID_LAST: after the host's pids wrapped,
# they land above it). A window that passes pid_top goes on from about 300, where Linux starts
# again (RESERVED_PIDS; macOS 100). Three windows, not the span between them: a full suite spawns
# thousands, so the highest spawned pid may lie far above the runner's own, and the pids between
# are its finished children's.
sub pid_near {
    my ($v) = @_;
    my $top = pid_top();
    for my $b ($PID_SELF // $$, $PID_HIGH, $PID_LAST) {
        next unless $b;
        my $w = $v > $b ? $v - $b : $v + $top - $b - 300;
        return 1 if $w > 0 && $w <= $PID_NEAR;
    }
    return 0;
}

# pid_sources(case, cdir) -> ([data], [{src, text, to, subst}]): what the runner fills a case's
# placeholders in beyond the case itself, as uses_lstart1 finds them: each setups/<id>.json a
# "fixture_setup" runs (its data, searched for more), and the text of each "copy" source (with
# "subst" or not: a copy may give a stand-in table) and "append" source (always filled). A source
# path is read with $FIXTURES and $CASE filled; one that cannot be read is left out (its setup
# fails on it, or it names a file a step makes). And each stand-in table a STORE_TEST_* env value
# (%PID_TABLE_SEAMS, in the case or a fixture setup) names as a file the case or the fixtures
# already hold (pid_case_file: "$CASE/psw.txt"), read as it is (env => 1; the helper reads it
# with no placeholder filled).
sub pid_sources {
    my ($case, $cdir) = @_;
    my (@data, @text, %seen);
    my %vars = ref $case->{vars} eq 'HASH' ? %{ $case->{vars} } : ();
    my $walk;
    $walk = sub {
        my ($d) = @_;
        if (ref $d eq 'ARRAY') { $walk->($_) for @$d; return }
        return unless ref $d eq 'HASH';
        if (ref $d->{env} eq 'HASH') {
            for my $s (sort grep { $PID_TABLE_SEAMS{$_} } keys %{ $d->{env} }) {
                my $p = $d->{env}{$s};
                next unless defined $p && !ref $p && $p ne '' && !$seen{"env $p"}++;
                my $f = pid_case_file($p, \%vars, $cdir) // next;
                my $t = util::read_file($f) // next;
                utf8::decode($t);
                push @text, { src => $p, text => $t, to => $p, subst => 0, env => 1 };
            }
        }
        if (defined $d->{fixture_setup} && !ref $d->{fixture_setup} && !$seen{"setups/$d->{fixture_setup}"}++) {
            my $f = eval { src_file("setups/$d->{fixture_setup}", $cdir) };
            my $rc = defined $f ? eval { jsonc::decode(util::read_file($f)) } : undef;
            if (ref $rc) { push @data, $rc; $walk->($rc) }
        }
        for my $k (qw(copy append)) {
            next unless exists $d->{$k} && defined $d->{$k} && !ref $d->{$k};
            (my $src = $d->{$k}) =~ s/\$\{?FIXTURES\}?(?![A-Za-z0-9_])/$FIXTURES_DIR/g;
            $src =~ s/\$\{?CASE\}?(?![A-Za-z0-9_])/$cdir/g;
            my $f = eval { src_file($src, $cdir) };
            my $t = defined $f && -f $f ? util::read_file($f) : undef;
            next unless defined $t;
            utf8::decode($t);
            push @text, { src => $d->{$k}, text => $t, to => (defined $d->{to} && !ref $d->{to} ? $d->{to} : undef),
                          subst => ($k eq 'append' || $d->{subst}) ? 1 : 0 };
        }
        $walk->($d->{$_}) for grep { ref $d->{$_} } sort keys %$d;
    };
    $walk->($case);
    return (\@data, \@text);
}

# pid_case_file(value, {vars}, cdir) -> the path an env value names when it is a file the case's
# folder or the fixtures hold as the case starts, else undef: ${X} evened to $X, the case's vars
# filled (three rounds), then $CASE, $FIXTURES and $FIX; `//` and `/./` evened out
sub pid_case_file {
    my ($p, $vars, $cdir) = @_;
    $p =~ s/\$\{([A-Za-z_][A-Za-z0-9_]*)\}/\$$1/g;
    $p =~ s/\$([A-Za-z_][A-Za-z0-9_]*)/defined $vars->{$1} && !ref $vars->{$1} ? $vars->{$1} : "\$$1"/ge for 1 .. 3;
    $p =~ s/\$\{([A-Za-z_][A-Za-z0-9_]*)\}/\$$1/g;
    $p =~ s/\$CASE(?![A-Za-z0-9_])/$cdir/g;
    $p =~ s/\$FIXTURES(?![A-Za-z0-9_])/$FIXTURES_DIR/g;
    $p =~ s/\$FIX(?![A-Za-z0-9_])/$FIXTURES_DIR/g;
    $p =~ s{/+}{/}g;
    1 while $p =~ s{/\.(?=/|\z)}{}g;
    my $under = grep { my $r = $_; $r =~ s{/+\z}{}; index($p, "$r/") == 0 } $cdir, $FIXTURES_DIR;
    return $under && -f $p ? $p : undef;
}

# pid_scan([data], [texts]) -> ({N => {FOREIGN|DEAD => 1}}, {number => 1} every whole number the
# case's text holds outside tokens and outside the free-text members id, note, name and why). The
# data are the case and its fixture setups, the texts the files it copies or appends (pid_sources:
# a token counts in a filled one). The numbers are read only in a case that holds a token (a
# second walk): a large case without one (AT-GR-01, 1 MB) costs one walk with an index test per
# string.
sub pid_scan {
    my ($data, $texts) = @_;
    my (%want, %bare);
    my ($walk, $nums);
    my $str = sub {
        my ($s, $free) = @_;
        if (!$nums) {
            return if index($s, '_PID{') < 0;
            $want{ 0 + $2 }{$1} = 1 while $s =~ /$PID_TOKEN_RE/g;
            return;
        }
        return if $free;
        $s =~ s/$PID_TOKEN_RE/ /g;
        $s =~ s/$PID_TIME_RE/ /g;
        $bare{ 0 + $1 } = 1 while $s =~ /(?<![0-9])([0-9]{1,10})(?![0-9])/g;
    };
    $walk = sub {
        my ($x, $key) = @_;
        if (ref $x eq 'HASH') { for my $k (keys %$x) { $walk->($k, undef); $walk->($x->{$k}, $k) } return }
        if (ref $x eq 'ARRAY') { $walk->($_, $key) for @$x; return }
        return if !defined $x || ref $x || jsonc::is_bool($x);
        $str->("$x", defined $key && $key =~ /\A(?:id|note|name|why)\z/);
    };
    for my $pass (0, 1) {
        $nums = $pass;
        last if $pass && !%want;
        $walk->($_, undef) for @$data;
        $str->($_->{text}, 0) for grep { $_->{subst} || $nums } @$texts;
    }
    return (\%want, \%bare);
}

# pid_tokens(case, V, cdir): picks the value of every pid token the case holds (V's ' pids', kept
# for the case's run), after pid_lint; dies with the reason a case is refused. The values are the
# wanted numbers moved by one offset d, the first d with which no value is the runner's pid, a
# number the case's text holds outside its tokens (its stand-in keys and table rows written as
# numbers, a table file pid_sources read), or (for $DEAD_PID) a live pid or one pid_near gives.
# d is tried from 0 upward until the largest value would reach pid_top, then from the d that puts
# the smallest at pid 2 up to -1 (the whole set wrapped): every offset in the host's pid range
# once, with no cap. One offset for all keeps their order and gaps (WIN-ID-09 wants its live
# peers in pid order, and a runner running as pid 22192 would give 22192 alone the next free
# number, 22195, past its 22193 and 22194).
sub pid_tokens {
    my ($case, $V, $cdir) = @_;
    my ($data, $texts) = pid_sources($case, $cdir // '.');
    my ($want, $bare) = pid_scan([$case, @$data], $texts);
    my @e;
    if (my @l = pid_lint($case, $data, $texts)) {
        push @e, join('; ', @l) . " (the runner itself may be any such pid, since a stand-in process world keys its own:"
            . " write each as \$FOREIGN_PID{N}, \$DEAD_PID{N} or \$RUNNER_PID)";
    }
    for my $n (sort { $a <=> $b } keys %$want) {
        my @k = sort keys %{ $want->{$n} };
        push @e, "the case writes both \$FOREIGN_PID{$n} and \$DEAD_PID{$n}: one number, one kind" if @k > 1;
        push @e, "the case writes $n bare and as \$$k[0]_PID{$n}: write the token wherever $n means that process (its value may differ from $n)"
            if $bare->{$n};
    }
    die "pid tokens: " . join('; ', @e) . "\n" if @e;
    my @n = sort { $a <=> $b } keys %$want;
    $V->{' pids'} = {};
    return unless @n;
    my $me = $PID_SELF // $$;
    my $top = pid_top();
    $top = $n[-1] + 1 if $n[-1] >= $top;
    my $fits = sub {
        my ($d) = @_;
        for my $n (@n) {
            my $v = $n + $d;
            return 0 if $v == $me || ($d && $bare->{$v})
                     || ($want->{$n}{DEAD} && (pid_near($v) || pid_alive($v)));
        }
        return 1;
    };
    my $d;
    for my $c (0 .. $top - 1 - $n[-1]) { if ($fits->($c)) { $d = $c; last } }
    if (!defined $d) { for my $c (2 - $n[0] .. -1) { if ($fits->($c)) { $d = $c; last } } }
    die "pid tokens: no value in this host's pid range (2 to " . ($top - 1) . ") keeps the case's pids off the runner, its numbers and live pids\n"
        unless defined $d;
    for my $n (@n) {
        my $key = (keys %{ $want->{$n} })[0] . "_PID{$n}";
        $V->{' pids'}{$key} = $n + $d;
        print "#   [pids] \$$key=" . ($n + $d) . "\n" if $VERBOSE;
    }
    return;
}

# pid_token(kind, N, V) -> the value of $<kind>_PID{N} in this case (pid_tokens). Every token the
# runner fills is one pid_scan found (the case, its fixture setups, the files it copies with
# "subst" or appends), so one it did not find dies: a value outside the case's one offset would
# break its order.
sub pid_token {
    my ($k, $n, $V) = @_;
    my $key = "${k}_PID{$n}";
    return $V->{' pids'}{$key} if $V->{' pids'} && defined $V->{' pids'}{$key};
    die "pid tokens: \$$key is in no text the runner scanned as the case started (the case, its fixture setups, a copy with \"subst\", an append)\n";
}

# pid_lint(case, [data], [texts]) -> the bare pids, each with where it is, in a case with a
# stand-in process world (an env, of the case or its fixture setups, sets a seam of
# @PID_WORLD_SEAMS: the runner's pid keys it). A bare pid is a number in 2 .. $PID_CEIL - 1, which
# the runner could be, written where a pid is read, wherever it sits in the case, its fixture
# setups or the files it copies or appends (outside the free-text members id, note, name, why):
#   - the value of a member named as a pid ($PID_KEY_RE: pid, ppid, claude_pid, an env's
#     CLAUDE_PID, STORE_TEST_PPID, STORE_TEST_CLAUDE_PID's `<pid>:`), or each number of a list
#     there, in any object: a record's json, a jsonl row, an env, a wanted value;
#   - in any text: such a member as JSON (`"pid": 22192`, `"pid": [22192]`, a record written as
#     content or text, a wanted stdout), a `claude_pid: 22192` line (front matter), a
#     `CLAUDE_PID=22192` word anywhere (an env word in a shell line), a `pid-exit:22192` wait, a
#     `<pid>-<start>.` or `_<pid>-<start>_` name (by-pid/, loads/), a /proc/<pid> path or one
#     under the case's STORE_TEST_PROC_ROOT (the text read with ${X}, case vars, `//` and `/./`
#     evened out, as the root is);
#   - an argv `--<x>pid N` or `--<x>pid=N`;
#   - a written or copied file of one number alone whose name says it holds a pid: a stand-in
#     /proc's `winpid` (a Windows pid), a `pid` or `*.pid` file (any other file of one number, a
#     count, is no pid);
#   - the rows of a stand-in table: STORE_TEST_WINPIDS's two columns, STORE_TEST_PS_W's WINPID
#     column, STORE_TEST_PROC's pid and ppid, STORE_TEST_PROC_STARTS's pid, in the write (text,
#     content, parts, content_parts) or copy that gives its path (spelt $X or ${X}, through a case
#     var, with `//` or `/./`), or the file the case's folder or the fixtures hold that the env
#     value itself names ("$CASE/psw.txt", ${CASE}, $FIXTURES, $FIX, through a case var:
#     pid_sources, pid_case_file), read as it is; a table that a step names but no write or copy
#     gives (a shell step makes it) is refused too, since its pids cannot be read (one nothing
#     names, as $TMP/no-such-listing, is no table: no listing).
# A case with no such world that sets STORE_TEST_PROC_STARTS has that table's rows linted alone
# ($PID_STARTS_SEAM: a bare row could replace the runner's own start). Such a pid is $RUNNER_PID,
# $FOREIGN_PID{N} or $DEAD_PID{N}. pid_tokens also refuses a token's number written bare anywhere
# pid_scan reads (the case, its fixture setups, every copied, appended or env-named file above).
# Scope: that list is all the guard reads. Known limits, which it does not read (a case that
# writes a pid there is not refused; reviewers judge the guard against this list):
#   - a case var or a step capture as a pid: CLAUDE_PID "$PEER" with vars {"PEER": "22192"} (vars
#     are filled in paths only, never in a pid place's value);
#   - a stand-in /proc that the case's folder or the fixtures hold (STORE_TEST_PROC_ROOT at
#     "$CASE/proc"): its numbered folders and the files in them are not listed, and nothing in a
#     folder is read but the env-named table files above;
#   - a stand-in table at a path that is neither written, copied, named by a step nor held by the
#     case's folder or the fixtures (a host file by an absolute path);
#   - a token in a file read as it is (an env-named file, a copy without "subst"): the helper reads
#     it unfilled, so the case fails on every run, not only one that collides;
#   - STORE_TEST_PROC's rows and any other pid place in a case with no stand-in world, and the
#     dead-looking numbers (777777, 4194000, ...) such cases hold;
#   - the free-text members id, note, name and why, and numbers inside a date or clock time.
sub pid_lint {
    my ($case, $data, $texts) = @_;
    my @roots = ($case, @{ $data || [] });
    my %vars = ref $case->{vars} eq 'HASH' ? %{ $case->{vars} } : ();
    my $norm = sub {
        my ($p) = @_;
        $p =~ s/\$\{([A-Za-z_][A-Za-z0-9_]*)\}/\$$1/g;
        $p =~ s/\$([A-Za-z_][A-Za-z0-9_]*)/defined $vars{$1} && !ref $vars{$1} ? $vars{$1} : "\$$1"/ge for 1 .. 3;
        $p =~ s/\$\{([A-Za-z_][A-Za-z0-9_]*)\}/\$$1/g;
        $p =~ s{/+}{/}g;
        1 while $p =~ s{/\.(?=/|\z)}{}g;
        $p =~ s{/+}{/}g;
        $p =~ s{(?<=.)/\z}{};
        return $p;
    };
    my ($world, $starts, %table, @roots_proc);
    my $envs;
    $envs = sub {
        my ($x) = @_;
        if (ref $x eq 'ARRAY') { $envs->($_) for @$x; return }
        return unless ref $x eq 'HASH';
        if (ref $x->{env} eq 'HASH') {
            my $env = $x->{env};
            my @set = grep { defined $env->{$_} && !ref $env->{$_} && $env->{$_} ne '' } (@PID_WORLD_SEAMS, sort keys %PID_TABLE_SEAMS);
            for my $s (@set) {
                $world = 1 if grep { $_ eq $s } @PID_WORLD_SEAMS;
                $starts = 1 if $s eq $PID_STARTS_SEAM;
                $table{ $norm->($env->{$s}) } //= [$PID_TABLE_SEAMS{$s}, $env->{$s}] if $PID_TABLE_SEAMS{$s};
                push @roots_proc, $env->{$s}, $norm->($env->{$s}) if $s eq 'STORE_TEST_PROC_ROOT';
            }
        }
        $envs->($x->{$_}) for grep { ref $x->{$_} } sort keys %$x;
    };
    $envs->($_) for @roots;
    return () unless $world || $starts;
    # no world: only the start-time table's rows
    my $rows_only = $world ? 0 : 1;
    delete @table{ grep { $table{$_}[0] ne 'starts' } keys %table } if $rows_only;
    my %rx_roots = map { $_ => 1 } grep { m{\A.+/} } @roots_proc;
    my (@e, %said, $in_rows);
    my $bad = sub {
        my ($v, $where) = @_;
        return if $rows_only && !$in_rows;
        return unless defined $v && !ref $v && $v =~ /\A[0-9]+\z/ && $v > 1 && $v < $PID_CEIL;
        my $m = "$where holds the bare pid " . (0 + $v);
        push @e, $m unless $said{$m}++;
    };
    my %mentioned;
    my $text = sub {
        my ($s, $at) = @_;
        if ($at ne 'env') { for my $p (keys %table) { $mentioned{$p} = 1 if index($s, $table{$p}[1]) >= 0 || index($s, $p) >= 0 } }
        return if $rows_only;
        $s =~ s/$PID_TOKEN_RE/ /g;
        while ($s =~ /"((?:[A-Za-z0-9]+_)*p?pid)"\s*:\s*(\[[^\]]*\]|"?[0-9]+)/gi) {
            my ($k, $v) = ($1, $2);
            $bad->($_, "$at: a \"$k\" member") for $v =~ /([0-9]+)/g;
        }
        $bad->($2, "$at: a $1 line") while $s =~ /^[ \t]*((?:[A-Za-z0-9]+_)*p?pid)[ \t]*:[ \t]*"?([0-9]+)/gmi;
        # (a whole argv option --<x>pid=N is the argv rule's)
        if ($s !~ /\A--[A-Za-z0-9-]*pid=[0-9]+\z/i) {
            $bad->($2, "$at: a $1= word") while $s =~ /(?<![A-Za-z0-9_])((?:[A-Za-z0-9]+_)*p?pid)[ \t]*=[ \t]*["']?([0-9]+)/gi;
        }
        $bad->($1, "$at: a pid-<x>:<pid> wait") while $s =~ /(?<![A-Za-z0-9_-])pid-[a-z]+:([0-9]+)/g;
        $bad->($1, "$at: a <pid>-<start> name") while $s =~ m{(?:\A|[/_])([0-9]+)-[0-9]+[._]}g;
        my $n = $norm->($s);
        $bad->($1, "$at: a /proc/<pid> path") while $n =~ m{/proc/([0-9]+)(?![0-9A-Za-z_.-])}g;
        for my $r (sort keys %rx_roots) { $bad->($1, "$at: a stand-in /proc key") while $n =~ m{\Q$r\E/([0-9]+)(?![0-9A-Za-z_.-])}g }
    };
    my $alone = sub {
        my ($t, $p, $at) = @_;
        return unless defined $p && !ref $p && $p =~ m{(?:\A|/)(?:winpid|pid|[^/]*\.pid)\z};
        $bad->($1, "$at, a file of one number,") if defined $t && !ref $t && $t =~ /\A\s*([0-9]+)\s*\z/;
    };
    my %given;
    my $rows = sub {
        my ($path, $t, $at) = @_;
        my $tb = $table{ $norm->($path) } // return;
        $given{ $norm->($path) } = 1;
        my $fmt = $tb->[0];
        $t =~ s/$PID_TOKEN_RE/T/g;
        $in_rows = 1;
        for my $l (split /\n/, $t) {
            my @f = split ' ', $l;
            shift @f if $fmt eq 'ps -W' && @f && $f[0] =~ /\A[A-Za-z]\z/;
            my @at = $fmt eq 'winpids' ? (0, 1) : $fmt eq 'ps -W' ? (3) : $fmt eq 'ptable' ? (0, 1) : (0);
            $bad->($f[$_], (defined $at ? "$at: " : '') . "the $fmt rows of $path") for grep { $_ <= $#f } @at;
        }
        $in_rows = 0;
    };
    # the text a write step writes (run.pl setup: a json or jsonl write is walked as data)
    my $wtext = sub {
        my ($x) = @_;
        return undef if exists $x->{json} || exists $x->{jsonl};
        return join('', grep { defined && !ref } @{ $x->{parts} }) if ref $x->{parts} eq 'ARRAY';
        if (ref $x->{content_parts} eq 'ARRAY') {
            return join('', map { ref $_ eq 'HASH' ? ($_->{text} // '') x (($_->{count} // 1) > 1 ? 2 : 1) : defined && !ref ? $_ : '' } @{ $x->{content_parts} });
        }
        return exists $x->{content} ? $x->{content} : $x->{text};
    };
    my $walk;
    $walk = sub {
        my ($x, $key, $at) = @_;
        if (ref $x eq 'ARRAY') { $walk->($_, $key, $at) for @$x; return }
        if (ref $x eq 'HASH') {
            if (defined $x->{write} && !ref $x->{write}) {
                my $p = $x->{write};
                $at = "the write of $p";
                my $t = $wtext->($x);
                $alone->($t, $p, $p);
                $rows->($p, $t, undef) if defined $t && !ref $t;
                $given{ $norm->($p) } = 1;
            }
            if (ref $x->{argv} eq 'ARRAY') {
                my @a = map { defined && !ref ? $_ : '' } @{ $x->{argv} };
                for my $i (0 .. $#a) {
                    $bad->($1, "argv $a[$i]") if $a[$i] =~ /\A--[A-Za-z0-9-]*pid=([0-9]+)\z/i;
                    $bad->($a[$i + 1], "argv $a[$i]") if $a[$i] =~ /\A--[A-Za-z0-9-]*pid\z/i && $i < $#a;
                }
            }
            for my $k (sort keys %$x) {
                my $v = $x->{$k};
                my $w = !defined $at ? $k : $at eq 'env' ? "env $k" : "$at: $k";
                if ($k =~ $PID_KEY_RE && defined $v) {
                    if (!ref $v) { $bad->($v =~ /\A\s*([0-9]+)(?:\s*\z|:)/ ? $1 : undef, $w) }
                    elsif (ref $v eq 'ARRAY') { $bad->($_, $w) for grep { defined && !ref } @$v }
                }
                $walk->($v, $k, $k eq 'env' ? 'env' : $at);
            }
            return;
        }
        return if !defined $x || jsonc::is_bool($x);
        return if defined $key && $key =~ /\A(?:id|note|name|why)\z/;
        $text->("$x", $at // 'the case');
    };
    $walk->($_, undef, undef) for @roots;
    for my $f (@{ $texts || [] }) {
        my $at = "the file $f->{src}";
        $text->($f->{text}, $at);
        next unless defined $f->{to};
        $alone->($f->{text}, $norm->($f->{to}), $at);
        # (an env-named file: its rows' place is the table's own path)
        $rows->($f->{to}, $f->{text}, $f->{env} ? undef : $at);
    }
    for my $p (sort keys %table) {
        push @e, "the stand-in table $table{$p}[1] (a step makes it, but no write or copy, so its pids cannot be read)"
            if $mentioned{$p} && !$given{$p};
    }
    return @e;
}

sub src_file {
    my ($name, $cdir) = @_;
    return $name if $name =~ m{^/} && -e $name;
    return "$cdir/$name" if -e "$cdir/$name";
    return "$FIXTURES_DIR/$name" if -e "$FIXTURES_DIR/$name";
    die "no file $name in the case dir or tests/fixtures\n";
}

# iso_ago(now, seconds) -> the ISO time that many seconds before now, or before the real clock
# when now is undef (a step with no now: an age_s there is real-clock relative, clock_mix)
sub iso_ago {
    my ($now, $ago) = @_;
    my $base = defined $now ? util::parse_iso($now) : time;
    my $e = $base - ($ago // 0);
    return util::iso($e);
}

# open_guarded(what, path, append) -> a raw write handle on path once write_guard passes (the
# folders on the way made first, then checked again): a link at path that resolves inside the
# work dirs is written at its real path; the open does not follow a link put at the last part
# (O_NOFOLLOW) and does not truncate; the file it opened must then be the one at path's real path
# in the work dirs (the handle's stat against that path's lstat), and only then is it truncated
# (a write) or kept (an append). A link swapped into a folder on the way between the check and
# the open so writes nothing outside: at most an empty new file, which it does not write in.
# roots => [dirs]: those folders in place of the work dirs (the --record folder's own files).
# excl => 1: path must be new; anything there, a link too, fails the open and stays as it is.
sub open_guarded {
    my ($what, $p, $append, %o) = @_;
    my $roots = $o{roots} // work_roots();
    write_guard($what, $p, roots => $roots);
    util::mkdir_p(util::dirname($p));
    write_guard($what, $p, roots => $roots);
    my $at = !$o{excl} && -l $p ? (Isolate::real_path($p) // $p) : $p;
    my $how = ($append ? Fcntl::O_APPEND() : 0) | ($o{excl} ? Fcntl::O_EXCL() : 0);
    sysopen(my $fh, $at, O_WRONLY | O_CREAT | NOFOLLOW | $how, 0666) or die "write $p: $!\n";
    my $real = Isolate::real_path($at);
    my @h = stat $fh;
    my @l = defined $real ? lstat $real : ();
    my @rf = Isolate::_root_forms($roots);
    if (!(defined $real && @l && $h[0] == $l[0] && $h[1] == $l[1] && Isolate::_in($real, \@rf))) {
        close $fh;
        die "run.pl: refused: $what $p: the file it opened is not the one at its real path in the work dirs\n";
    }
    # a file with more than one name: a name outside the work dirs (a hard link to a real file)
    # would see the truncate or the append
    my $hl = $h[3] > 1 ? Isolate::hardlink_problems([[$real, "$h[0]:$h[1]", $h[3]]], $roots) : [];
    if (@$hl) { close $fh; die "run.pl: refused: $what $p: " . join('; ', @$hl) . "\n" }
    if (!$append) { truncate($fh, 0) or die "write $p: $!\n" }
    binmode $fh;
    return $fh;
}

# record_write(rel, bytes): a file of the --record folder (map/<n>.json, calls.tsv), written
# through open_guarded with that folder as its one root, mode 0644. A helper run may write there
# (its recorder's raw captures; on macOS it runs in the sandbox with the folder writable), so a
# link it left in the folder (map/ swapped for a link to a real .claude) or a hard link to a file
# outside is refused, never written through.
sub record_write {
    my ($rel, $bytes) = @_;
    my $fh = open_guarded('a write to the record file', "$RECORD/$rel", 0, roots => [$RECORD]);
    print $fh $bytes;
    chmod(0644, $fh);
    close $fh or die "write $RECORD/$rel: $!\n";
}

sub write_text {
    my ($path, $text, $mode, %o) = @_;
    my $fh = open_guarded('a write to', $path, 0, %o);
    my $t = $text;
    utf8::encode($t) if utf8::is_utf8($t);
    print $fh $t;
    chmod(oct($mode), $fh) if defined $mode;
    close $fh or die "write $path: $!\n";
}

# git_env(V): a setup git command's environment: the case's home, no system config, a fixed
# author, and git's repository search stopped at the work dirs' top (GIT_CEILING_DIRECTORIES), so
# a git step in a folder of $TMP that is no repository cannot reach a repository above them
# (a checkout whose tmp/ holds the work dir).
sub git_env {
    my ($V) = @_;
    return { HOME => $V->{HOME}, GIT_CONFIG_NOSYSTEM => '1', GIT_AUTHOR_NAME => 'Test', GIT_AUTHOR_EMAIL => 'test@example.invalid',
             GIT_COMMITTER_NAME => 'Test', GIT_COMMITTER_EMAIL => 'test@example.invalid',
             GIT_CEILING_DIRECTORIES => Isolate::git_ceiling(work_roots()) };
}

# git_guard(dir, args): before a setup git command runs in dir with args: the folder it works in
# (dir, then each -C), each --git-dir, --work-tree and -c core.worktree it is given, and the
# repository it finds there (Isolate::git_problems: a gitfile, commondir, core.worktree or
# include.path that leads out of the work dirs) all lie in the work dirs, or it dies.
sub git_guard {
    my ($dir, $args) = @_;
    my @a = @{ $args || [] };
    my $d = $dir;
    my @why;
    for (my $i = 0; $i < @a; $i++) {
        my $w = $a[$i];
        last unless defined $w && $w =~ /\A-/;     # git's own options come before the subcommand
        if ($w eq '-C' && defined $a[$i + 1]) { my $c = $a[++$i]; $d = $c =~ m{\A/} ? $c : "$d/$c"; next }
        if (my ($opt, $eq) = $w =~ /\A--(git-dir|work-tree)(?:=(.*))?\z/s) {
            my $v = defined $eq ? $eq : $a[++$i];
            push @why, @{ Isolate::path_problems(defined $v && $v !~ m{\A/} ? "$d/$v" : $v, work_roots(), what => "git's --$opt") };
            next;
        }
        if ($w eq '-c' && defined $a[$i + 1]) {
            my $c = $a[++$i];
            if (my ($key, $val) = $c =~ /\A(core\.worktree|include\.path|includeif\..*\.path)=(.*)\z/is) {
                push @why, @{ Isolate::path_problems($val =~ m{\A/} ? $val : "$d/$val", work_roots(), what => "git's -c $key") };
            }
            next;
        }
    }
    push @why, @{ Isolate::path_problems($d, work_roots(), what => 'the folder a git command works in') };
    push @why, @{ Isolate::git_problems($d, work_roots()) } unless @why;
    die "run.pl: refused: " . join('; ', @why) . "\n" if @why;
    return 1;
}

# git_run(dir, V, args...) -> git's stdout; a failed call dies with git's exit code and the start of
# its stderr (read by running the call again with stderr kept: util::run drops it), so a setup
# that git refuses says why (sitting 4, T4: an init past MAX_PATH said nothing)
sub git_run {
    my ($dir, $V, @a) = @_;
    git_guard($dir, \@a);
    my $git = util::which('git') // '/usr/bin/git';
    # it starts in the folder it works in (a work dir, git_guard), not this runner's cwd: the
    # Isolation rule reads a relative root the case's settings name against a child's cwd
    my $r = run_cmd([$git, '-C', $dir, @a], timeout_ms => 20000, env => git_env($V), cwd => $dir);
    if ($r->{exit} != 0) {
        my $e = run_cmd(['/bin/sh', '-c', '"$@" 2>&1 >/dev/null', 'sh', $git, '-C', $dir, @a], timeout_ms => 20000, env => git_env($V), cwd => $dir);
        (my $msg = substr($e->{out} // '', 0, 400)) =~ s/\s+/ /g;
        $msg =~ s/\s+\z//;
        die "git @a failed in $dir (exit $r->{exit})" . ($msg ne '' ? ": $msg" : '') . "\n";
    }
    return $r->{out};
}

# Step "risk_corpus": {"tsv": "<file in the case dir or tests/fixtures>", "cwd": "<dir>",
# "source": "own|foreign"?, "want": {"<row command>": "none|ask"}?} (AT-SR-09, the H half of
# tools/gates risk-corpus; SR-7): every row of the corpus (expect<TAB>command<TAB>classes) is
# written to a file and classified by `risk --cmd-file <file> --cwd <cwd>`; exit 0, `risk: none (…)`
# for a none row, `risk: ask (…)` holding every listed class for an ask row. "want" overrides a
# row's expected answer for this run (a code-only check the literals cannot see).
sub risk_corpus {
    my ($st, $case, $V, $cdir, $i) = @_;
    my $a = subst_deep($st->{risk_corpus}, $V);
    my $tsv = src_file($a->{tsv}, $cdir);
    open(my $fh, '<:raw', $tsv) or return ("cannot read $tsv");
    my (@e, $n);
    while (my $l = <$fh>) {
        chomp $l;
        next if $l =~ /^\s*(#|$)/;
        my ($want, $cmd, $need) = split /\t/, $l;
        next unless defined $cmd;
        $want = $a->{want}{$cmd} if ref $a->{want} eq 'HASH' && defined $a->{want}{$cmd};
        $n++;
        my $f = "$V->{TMP}/risk-cmd-$n.txt";
        write_text($f, $cmd);
        my @argv = ('risk', '--cmd-file', $f, '--cwd', $a->{cwd});
        push @argv, '--source', $a->{source} if defined $a->{source};
        my $res = invoke({ argv => \@argv, env => $st->{env} }, $case, $V, $cdir, "$i-risk$n");
        my $out = $res->[0]{out} // '';
        if ($res->[0]{exit} != 0) { push @e, "row $n '$cmd': exit $res->[0]{exit}"; next }
        my ($line) = $out =~ /^(risk: [^\n]*)$/m;
        $line //= '(no risk line)';
        if ($want eq 'none') {
            push @e, "row $n '$cmd': $line, want none" unless $line =~ /^risk: none \(/;
            next;
        }
        my ($got) = $line =~ /^risk: ask \(([^)]*)\)$/;
        if (!defined $got) { push @e, "row $n '$cmd': $line, want ask"; next }
        my %g = map { $_ => 1 } split /, /, $got;
        my @miss = grep { $_ ne '-' && $_ ne '' && !$g{$_} } split /,/, ($need // '-');
        push @e, "row $n '$cmd': ask ($got), missing " . join(',', @miss) if @miss && ($a->{source} // 'foreign') eq 'foreign';
    }
    push @e, "no corpus rows in $tsv" unless $n;
    return @e;
}

# Inline repo recipe: {base, branch, commits: [{files, msg}], ignored, dirty, untracked} at <dir>
sub make_repo {
    my ($rc, $at, $V) = @_;
    die "repo recipe needs at\n" unless defined $at && $at ne '';
    write_guard('a repo at', $at);
    util::mkdir_p($at);
    git_run($at, $V, 'init', '-q', '-b', $rc->{base} // 'main');
    for my $cm (@{ $rc->{commits} || [{ files => { 'README.md' => "seed\n" }, msg => 'seed' }] }) {
        write_text("$at/$_", $cm->{files}{$_}) for sort keys %{ $cm->{files} || {} };
        git_run($at, $V, 'add', '-A');
        git_run($at, $V, 'commit', '-q', '--allow-empty', '-m', $cm->{msg} // 'commit');
    }
    git_run($at, $V, 'checkout', '-q', '-b', $rc->{branch}) if $rc->{branch} && $rc->{branch} ne ($rc->{base} // 'main');
    if (@{ $rc->{ignored} || [] }) {
        write_text("$at/.gitignore", join("\n", @{ $rc->{ignored} }) . "\n");
        git_run($at, $V, 'add', '.gitignore');
        git_run($at, $V, 'commit', '-q', '-m', 'ignore');
    }
    write_text("$at/$_", $rc->{dirty}{$_}) for sort keys %{ $rc->{dirty} || {} };
    write_text("$at/$_", $rc->{untracked}{$_}) for sort keys %{ $rc->{untracked} || {} };
}

sub is_setup_action {
    my ($s) = @_;
    return scalar grep { exists $s->{$_} } qw(write copy mkdir symlink hardlink rename stub bin_mirror repo dispatch transcript run git bigfile age
                                               tempfiles secret_files repo_fixture paths fixture_setup touch normalized_sha sha_tag append
                                               sha256_text);
}

# ---------------------------------------------------------------- fixture recipes (tests/fixtures/README.md)
# The rows the mod's tool.call handler would have sent through `log --stream paths`.
sub record_paths {
    my ($V, $sid, @paths) = @_;
    $sid //= $V->{SID};
    my $f = "$V->{WATCH}/$sid/paths.jsonl";
    my $fh = open_guarded('a paths row in', $f, 1);
    for my $p (@paths) {
        my $row = jsonc::encode_bytes(jsonc::obj(v => 1, ts => util::iso(time), ev => 'path', sid => $sid, actor => 'main',
                                                  writer => 'mod', path => $p, tool => 'Bash'));
        print $fh "$row\n";
    }
    close $fh;
}

# {"tempfiles": "<recipe>.json", "tmp": "<dir>"?, "record": true?}: tests/fixtures/tempfiles/<recipe>
# materialised; "tmp" stands in for $TMP inside the recipe (a temp dir the sweep scope
# covers on every OS); "record" appends the recipe's paths_log as paths.jsonl rows.
sub fixture_tempfiles {
    my ($s, $V, $cdir) = @_;
    my $rc = jsonc::decode(util::read_file(src_file("tempfiles/$s->{tempfiles}", $cdir)));
    my %W = (%$V, (defined $s->{tmp} ? (TMP => $s->{tmp}) : ()));
    for my $f (@{ $rc->{files} || [] }) {
        my $p = subst($f->{path}, \%W);
        my $fh = open_guarded('a tempfile at', $p);
        if (defined $f->{lines}) {
            my $line = $f->{line} // 'line {n}';
            for my $n (1 .. $f->{lines}) { (my $l = $line) =~ s/\{n\}/$n/g; print $fh "$l\n" }
        } else {
            my $fill = $f->{fill} // 'x';
            my $chunk = $fill x (int(65536 / length($fill)) + 1);
            my $left = $f->{bytes} // 0;
            while ($left > 0) { my $n = $left < length($chunk) ? $left : length($chunk); print $fh substr($chunk, 0, $n); $left -= $n }
        }
        close $fh;
        chmod 0600, $p;
    }
    record_paths($V, $s->{sid}, map { subst($_, \%W) } @{ $rc->{paths_log} || [] }) if $s->{record};
}

# {"secret_files": "<dir>", "record": true?}: the sweep files of tests/fixtures/secrets/corpus.json,
# their $SECRET{} tokens joined from fragments at run time, written under <dir> (the
# recipe's $TMP/sweep); "record" appends their paths as paths.jsonl rows.
sub fixture_secret_files {
    my ($s, $V, $cdir) = @_;
    my $c = jsonc::decode(util::read_file("$FIXTURES_DIR/secrets/corpus.json"));
    my @rec;
    for my $f (@{ $c->{files} || [] }) {
        (my $rel = $f->{path}) =~ s{^\$TMP/sweep/}{} or die "secret file $f->{path} is not under \$TMP/sweep\n";
        my $p = "$s->{secret_files}/$rel";
        write_text($p, join("\n", map { subst($_, $V) } @{ $f->{content} || [] }) . "\n", '0600');
        push @rec, $p;
    }
    record_paths($V, $s->{sid}, @rec) if $s->{record};
}

# {"repo_fixture": "<recipe>.json", "at": "<dir>"}: tests/fixtures/repos/<recipe> as a git repo
# (fixed author and date; the first commit's .gitignore holds the ignore patterns), then
# its dirty, untracked and ignored files.
sub fixture_repo {
    my ($s, $V, $cdir) = @_;
    my $rc = jsonc::decode(util::read_file(src_file("repos/$s->{repo_fixture}", $cdir)));
    my $at = $s->{at} // die "repo_fixture needs at\n";
    write_guard('a repo at', $at);
    util::mkdir_p($at);
    my %env = %{ git_env($V) };
    if (my $au = $rc->{author}) {
        @env{qw(GIT_AUTHOR_NAME GIT_COMMITTER_NAME)} = ($au->{name}) x 2 if $au->{name};
        @env{qw(GIT_AUTHOR_EMAIL GIT_COMMITTER_EMAIL)} = ($au->{email}) x 2 if $au->{email};
        @env{qw(GIT_AUTHOR_DATE GIT_COMMITTER_DATE)} = ($au->{date}) x 2 if $au->{date};
    }
    my $git = util::which('git') // '/usr/bin/git';
    # started in the repo's folder, as git_run's commands are (AT-E-03: a case HOME whose settings
    # name a relative or drive-form root is read against that folder, not this runner's cwd)
    my $g = sub { git_guard($at, \@_); my $r = run_cmd([$git, '-C', $at, @_], timeout_ms => 20000, env => \%env, cwd => $at); die "git @_ failed in $at\n" unless $r->{exit} == 0 };
    my @ign = sort keys %{ $rc->{ignored_files} || {} };
    if (!defined $rc->{git} || $rc->{git}) {
        $g->('init', '-q', '-b', $rc->{branch} // 'main');
        for my $cm (@{ $rc->{commits} || [] }) {
            write_text("$at/$_", $cm->{files}{$_}) for sort keys %{ $cm->{files} || {} };
            $g->('add', '-A');
            $g->('commit', '-q', '--allow-empty', '-m', $cm->{message} // 'fixture');
        }
    } else {
        write_text("$at/$_", $rc->{files}{$_}) for sort keys %{ $rc->{files} || {} };
    }
    write_text("$at/$_", $rc->{dirty}{$_}) for sort keys %{ $rc->{dirty} || {} };
    write_text("$at/$_", $rc->{untracked}{$_}) for sort keys %{ $rc->{untracked} || {} };
    write_text("$at/$_", $rc->{ignored_files}{$_}) for @ign;
}

# Dotted path into decoded JSON: (found, value)
# json_expect(decoded, {dotted path: value | {re} | {null} | {len} | {len_min} | {len_plus, total}
#                          | {present} | {max_bytes}})
# -> the failures (expect.json, and the begin_fit builtin).
sub json_expect {
    my ($d, $spec) = @_;
    my @e;
    for my $p (sort keys %{ $spec || {} }) {
        my ($ok, $v) = jpath($d, $p);
        my $w = $spec->{$p};
        if (ref $w eq 'HASH') {
            push @e, "json $p !~ /$w->{re}/: " . scalar_text($v) if exists $w->{re} && !($ok && defined $v && !ref $v && $v =~ /$w->{re}/);
            push @e, "json $p not null" if exists $w->{null} && $ok && defined $v;
            push @e, "json $p length, want $w->{len}" if exists $w->{len} && !(ref $v eq 'ARRAY' && @$v == $w->{len});
            push @e, "json $p length, want at least $w->{len_min}" if exists $w->{len_min} && !(ref $v eq 'ARRAY' && @$v >= $w->{len_min});
            if (exists $w->{total}) {
                # U-04: a count that holds at any temp folder: shown + counted = found.
                my @at = ref $w->{len_plus} eq 'ARRAY' ? @{ $w->{len_plus} } : grep { defined } $w->{len_plus};
                my $sum = ref $v eq 'ARRAY' ? scalar @$v : undef;
                for my $q (@at) { my ($k, $c) = jpath($d, $q); $sum += $c if defined $sum && $k && defined $c && !ref $c }
                push @e, "json $p length + " . join(' + ', @at) . ' = ' . ($sum // 'not a list') . ", want $w->{total}"
                    unless defined $sum && $sum == $w->{total};
            }
            push @e, "json $p missing" if exists $w->{present} && !$ok;
            if (exists $w->{max_bytes}) {
                my $b = defined $v && !ref $v ? $v : '';
                utf8::encode($b) if utf8::is_utf8($b);
                push @e, "json $p is " . length($b) . " bytes > $w->{max_bytes}" if !$ok || !defined $v || length($b) > $w->{max_bytes};
            }
        } elsif (scalar_text($v) ne scalar_text($w)) {
            push @e, "json $p = " . scalar_text($v) . ", want " . scalar_text($w);
        }
    }
    return @e;
}

sub jpath {
    my ($d, $path) = @_;
    for my $k (split /\./, $path) {
        if (ref $d eq 'ARRAY' && $k =~ /\A\d+\z/) { return (0, undef) if $k > $#$d; $d = $d->[$k] }
        elsif (ref $d eq 'HASH') { return (0, undef) unless exists $d->{$k}; $d = $d->{$k} }
        else { return (0, undef) }
    }
    return (1, $d);
}

# capture {VAR: "json:<path>" | "re:<regex with one group>"} from a helper's stdout
sub capture {
    my ($cap, $out, $V) = @_;
    my $o = $out // '';
    utf8::decode($o);
    for my $k (keys %$cap) {
        own_var($k);
        my $how = $cap->{$k};
        if ($how =~ /\Ajson:(.*)\z/s) {
            my $d = eval { jsonc::decode($out) };
            my (undef, $v) = jpath($d, $1);
            $V->{$k} = $v if defined $v && !ref $v;
        } elsif ($how =~ /\Are:(.*)\z/s) {
            my $re = $1;
            $V->{$k} = $1 if $o =~ /$re/m;
        }
    }
}

# JSON booleans compare as 1/0, so a case may write true or 1.
sub scalar_text {
    my ($v) = @_;
    return 'null' unless defined $v;
    return $v ? '1' : '0' if jsonc::is_bool($v);
    return ref $v ? jsonc::encode($v) : "$v";
}

sub setup {
    my ($s, $V, $case, $st, $cdir) = @_;
    # HOME-GUARD: a setup action writes in this process, mostly under the case HOME; a link an
    # earlier action made there into a real home, config or state folder would take the write
    home_guard({ %ENV, HOME => $V->{HOME} }, 'setup');
    $s = subst_deep($s, $V);
    my $now = $st->{now} // $case->{now};
    if (exists $s->{write}) {
        my $p = $s->{write};
        my $text;
        if (exists $s->{json}) { $text = jsonc::encode($s->{json}) . "\n" }
        elsif (exists $s->{parts}) { $text = join('', @{ $s->{parts} }) }
        elsif (exists $s->{content_parts}) {
            # a part {text, count}: text repeated count times (one very long line)
            $text = join('', map { ref $_ eq 'HASH' ? $_->{text} x $_->{count} : $_ } @{ $s->{content_parts} });
            $s->{mode} //= '0600';
        }
        elsif (exists $s->{content}) { $text = $s->{content}; $s->{mode} //= '0600' }
        elsif (exists $s->{bytes}) { $text = ('x' x 63 . "\n") x int($s->{bytes} / 64); $text .= 'x' x ($s->{bytes} - length $text) }
        elsif (exists $s->{lines}) { $text = join('', map { "line $_ of the output\n" } 1 .. $s->{lines}) }
        else { $text = $s->{text} // '' }
        # jsonl_pad {key, text, bytes, row}: the dotted key of jsonl row `row` (default the first)
        # holds text repeated to bytes (a row longer than a reader's first block, e.g. a long agent
        # prompt, or than a reader's row cap, e.g. a pasted prompt after a loop's invocation)
        if ($s->{jsonl} && $s->{jsonl_pad} && @{ $s->{jsonl} } > ($s->{jsonl_pad}{row} // 0)) {
            my ($pad, $h) = ($s->{jsonl_pad}, $s->{jsonl}[ $s->{jsonl_pad}{row} // 0 ]);
            my @k = split /\./, $pad->{key};
            my $last = pop @k;
            $h = ($h->{$_} = ref $h->{$_} eq 'HASH' ? $h->{$_} : {}) for @k;
            my $t = $pad->{text};
            $h->{$last} = substr($t x (int($pad->{bytes} / length($t)) + 1), 0, $pad->{bytes});
        }
        if ($s->{jsonl}) { $text = join('', map { jsonc::encode($_) . "\n" } @{ $s->{jsonl} }) }
        # jsonl_repeat {row, count}: one row many times (a long session's stream), then the jsonl rows
        if ($s->{jsonl_repeat}) { $text = (jsonc::encode($s->{jsonl_repeat}{row}) . "\n") x $s->{jsonl_repeat}{count} . ($s->{jsonl} ? $text : '') }
        write_text($p, $text, $s->{mode});
        if (defined $s->{mtime_ago_s}) { my $t = time - $s->{mtime_ago_s}; utime($t, $t, $p) }
        return;
    }
    if (exists $s->{copy}) {
        my $src = src_file($s->{copy}, $cdir);
        write_guard('a copy to', $s->{to});
        util::mkdir_p(util::dirname($s->{to}));
        # "subst": true fills the placeholders ({{plugin}}, $SID, ...) in the copied text, so a
        # case file a helper reads itself (save-copy --from) carries no literal brand (RN-1).
        if ($s->{subst}) {
            my $t = util::read_file($src) // die "copy $src: unreadable\n";
            utf8::decode($t);
            write_text($s->{to}, subst($t, $V), $s->{mode} // '0600');
            return;
        }
        my $data = util::read_file($src) // die "copy $src: unreadable\n";
        write_text($s->{to}, $data, $s->{mode} // '0600');
        return;
    }
    if (exists $s->{fixture_setup}) {
        # tests/fixtures/setups/<id>.json: its "setup" steps, run in order (fixtures README "Setups")
        my $rc = jsonc::decode(util::read_file(src_file("setups/$s->{fixture_setup}", $cdir)));
        setup($_, $V, $case, $st, $cdir) for @{ $rc->{setup} || [] };
        return;
    }
    if (exists $s->{touch}) {
        # {"touch": path, "at": ISO}: the file's mtime on the case clock (age and mtime_ago_s are real-clock relative; a case with a "now" uses them only with "mtime_clock", clock_mix)
        my $t = util::parse_iso($s->{at} // '') // die "touch $s->{touch}: bad time " . ($s->{at} // 'none') . "\n";
        write_guard('a touch of', $s->{touch});
        utime($t, $t, $s->{touch}) or die "touch $s->{touch}: $!\n";
        return;
    }
    if (exists $s->{append}) {
        # {"append": src, "to": path}: the source file (placeholders filled) appended to path
        # (a sequence step's transcript_append)
        my $t = util::read_file(src_file($s->{append}, $cdir)) // die "append $s->{append}: unreadable\n";
        utf8::decode($t);
        $t = subst($t, $V);
        utf8::encode($t);
        my $fh = open_guarded('an append to', $s->{to}, 1);
        print $fh $t;
        close $fh;
        return;
    }
    if (exists $s->{sha_tag}) {
        # {"sha_tag": text, "var": NAME}: NAME = the first 8 hex of the text's sha256 (a load
        # record's scope tag, lib/plugver.pm)
        $V->{ $s->{var} // 'TAG' } = substr(sha::hex256($s->{sha_tag}), 0, 8);
        return;
    }
    if (exists $s->{normalized_sha}) {
        # {"normalized_sha": path, "var": NAME}: NAME = sha256 of the file's normalized summary
        # body (the staged detect.pm), e.g. a stash's raw_sha256 (AT-ST-02)
        _libs();
        my $t = util::read_file($s->{normalized_sha}) // die "normalized_sha $s->{normalized_sha}: unreadable\n";
        $V->{ own_var($s->{var} // 'SHA') } = sha::hex256(detect::scan($t)->{normalized});
        return;
    }
    if (exists $s->{tempfiles}) { fixture_tempfiles($s, $V, $cdir); return }
    if (exists $s->{secret_files}) { fixture_secret_files($s, $V, $cdir); return }
    if (exists $s->{repo_fixture}) { fixture_repo($s, $V, $cdir); return }
    if (exists $s->{paths}) { record_paths($V, $s->{sid}, @{ $s->{paths} }); return }
    if (exists $s->{mkdir}) { write_guard('a mkdir of', $s->{mkdir}); util::mkdir_p($s->{mkdir}); chmod(oct($s->{mode}), $s->{mkdir}) if $s->{mode}; return }
    if (exists $s->{symlink}) {
        # the guard first, so a link out of the work dirs is refused for that reason on every
        # host; then a host without real links (Git for Windows' MSYS perl: a copy, or ENOENT for a
        # missing target; --assume-missing symlinks) ends the case with that reason, never with a
        # copy the case then reads as a link
        link_guard($s->{symlink}, $s->{to});
        die "symlink $s->{symlink}: no real symlinks here (give the case or step \"needs\": [\"symlinks\"])\n" unless symlinks_ok();
        util::mkdir_p(util::dirname($s->{symlink}));
        symlink($s->{to}, $s->{symlink}) or die "symlink $s->{symlink}: $!\n";
        die "symlink $s->{symlink}: made a copy, not a link\n" unless -l $s->{symlink};
        return;
    }
    if (exists $s->{hardlink}) {
        # {"hardlink": path, "to": existing file}: path becomes a second name of that file
        util::mkdir_p(util::dirname($s->{hardlink}));
        link($s->{to}, $s->{hardlink}) or die "hardlink $s->{hardlink}: $!\n";
        return;
    }
    if (exists $s->{rename}) {
        # {"rename": path, "to": path}: the file moved over `to` (a new inode under that name)
        util::mkdir_p(util::dirname($s->{to}));
        rename($s->{rename}, $s->{to}) or die "rename $s->{rename}: $!\n";
        return;
    }
    if (exists $s->{stub}) {
        my $dir = $s->{dir} // "$V->{TMP}/bin";
        write_text("$dir/$s->{stub}", "#!/bin/sh\n" . ($s->{script} // 'exit 0') . "\n", '0755');
        return;
    }
    # bin_mirror <folder> + dir (+ except [names]): dir gets a link to every entry of folder
    # but the excepted names, for a PATH that lacks a tool. PATH=/bin does not do that on
    # hosts where /bin is a link to /usr/bin (Debian, Ubuntu, Fedora). Where a helper run starts
    # outside the OS sandbox, child_guard refuses a link out of the work dirs: there each program
    # of a folder outside them gets a script that starts it, and other entries are left out. Either
    # way an entry dir has already (a stub the case made) fails the case: it is never replaced.
    if (exists $s->{bin_mirror}) {
        my $dir = $s->{dir} // die "bin_mirror needs dir\n";
        my %skip = map { ($_ => 1) } @{ $s->{except} || [] };
        my $start = !$HELPER_SANDBOXED && @{ Isolate::path_problems($s->{bin_mirror}, work_roots(), what => 'bin_mirror') };
        util::mkdir_p($dir);
        for my $e (util::list_dir($s->{bin_mirror})) {
            next if $skip{$e} || $e =~ /\A\.\.?\z/;
            if ($start) {
                my $prog = "$s->{bin_mirror}/$e";
                next unless -f $prog && -x _;
                (my $q = $prog) =~ s/'/'\\''/g;
                write_text("$dir/$e", "#!/bin/sh\nexec '$q' \"\$@\"\n", '0755', excl => 1);
                next;
            }
            symlink("$s->{bin_mirror}/$e", "$dir/$e") or die "bin_mirror $dir/$e: $!\n";
        }
        return;
    }
    if (exists $s->{repo} && ref $s->{repo} eq 'HASH') { make_repo($s->{repo}, $s->{at}, $V); return }
    if (exists $s->{git}) {
        my $dir = $s->{cwd} // $V->{TMP};
        write_guard('a git step in', $dir);
        git_guard($dir, $s->{git});
        my $r = run_err([util::which('git') // '/usr/bin/git', @{ $s->{git} }], $dir, { %{ git_env($V) }, %{ $s->{env} || {} } });
        if ($r->{exit} != 0) {
            (my $err = chars($r->{err})) =~ s/\s+\z//;
            die "git @{ $s->{git} }: exit $r->{exit}" . ($err ne '' ? " (stderr: " . substr($err, 0, 400) . ")" : '') . "\n";
        }
        if ($s->{var}) { (my $o = $r->{out}) =~ s/\s+\z//; $V->{ own_var($s->{var}) } = $o }
        return;
    }
    if (exists $s->{sha256_text}) {
        # {"sha256_text": text, "var": NAME}: NAME = the sha256 of the text's UTF-8 bytes (in
        # this process: no shasum or sha256sum, which not every PATH has)
        my $t = $s->{sha256_text};
        utf8::encode($t) if utf8::is_utf8($t);
        $V->{ own_var($s->{var} // 'SHA') } = sha::hex256($t);
        return;
    }
    if (exists $s->{bigfile}) {
        my $fh = open_guarded('a bigfile at', $s->{bigfile});
        my $left = $s->{bytes} // 0;
        my $chunk = ($s->{fill} // 'b') x 65536;
        while ($left > 0) { my $n = $left < 65536 ? $left : 65536; print $fh substr($chunk, 0, $n); $left -= $n }
        # "tail": text after the filler (a value past the first scan window)
        if (defined $s->{tail}) { my $t = $s->{tail}; utf8::encode($t) if utf8::is_utf8($t); print $fh $t }
        close $fh;
        return;
    }
    if (exists $s->{age}) {
        my $t = time - 60 * ($s->{minutes} // 0);
        write_guard('an age of', $s->{age});
        utime($t, $t, $s->{age}) or die "age $s->{age}: $!\n";
        return;
    }
    if (exists $s->{repo}) {
        my $d = $s->{repo};
        write_guard('a repo at', $d);
        util::mkdir_p($d);
        git_run($d, $V, 'init', '-q', '-b', $s->{branch} // 'main');
        for my $f (sort keys %{ $s->{files} || { 'README.md' => "readme\n" } }) { write_text("$d/$f", $s->{files}{$f} // "readme\n") }
        write_text("$d/.gitignore", join("\n", @{ $s->{ignore} }) . "\n") if $s->{ignore};
        write_text("$d/.planning/STATE.md", $s->{planning_state}) if defined $s->{planning_state};
        git_run($d, $V, 'add', '-A');
        git_run($d, $V, 'commit', '-q', '-m', 'fixture');
        for my $f (sort keys %{ $s->{dirty} || {} }) { write_text("$d/$f", $s->{dirty}{$f}) }
        return;
    }
    if (exists $s->{dispatch}) {
        my $f = $s->{dispatch};
        my $nonce = $f->{nonce} // die "dispatch needs a nonce\n";
        my $actor = $f->{actor} // 'main';
        my $rec = jsonc::obj(v => 1, nonce => $nonce, session_id => $f->{session_id} // $V->{SID}, actor => $actor,
            agent_id => ($actor eq 'main' || $actor eq 'unknown') ? undef : $actor, trigger => $f->{trigger} // 'auto',
            channel => $f->{channel} // 'mod-hook', resume_pref => $f->{resume_pref} // ($actor eq 'main' ? 'prompt.context' : 'none'),
            midturn => jsonc::bool($f->{midturn}), tags => $f->{tags} // [], instructions_sha8 => '00000000',
            instructions_bytes => 4000, cc_version => '2.1.306', load_id => 'test', pid => 424242,
            pid_lstart => 'Tue Oct 21 09:00:00 2026', ts => $f->{ts} // iso_ago($now, $f->{age_s} // 30));
        my $sid = $f->{session_id} // $V->{SID};
        write_text("$V->{WATCH}/$sid/dispatch/$nonce.json", jsonc::encode($rec) . "\n", '0600');
        return;
    }
    if (exists $s->{transcript}) {
        my @rows;
        for my $r (@{ $s->{rows} || [] }) {
            if ($r->{boundary}) {
                my $b = $r->{boundary};
                push @rows, { type => 'system', subtype => 'compact_boundary', content => 'Conversation compacted', level => 'info',
                              parentUuid => undef, logicalParentUuid => 'p-' . util::rand_hex(8), isSidechain => jsonc::false(),
                              sessionId => $V->{SID}, uuid => $b->{uuid} // ('b-' . util::rand_hex(12)),
                              timestamp => $b->{ts} // iso_ago($now, $b->{age_s} // 5), version => '2.1.306',
                              compactMetadata => { trigger => $b->{trigger} // 'auto', preTokens => $b->{pre} // 612000,
                                                   postTokens => $b->{post} // 41000, durationMs => $b->{duration_ms} // 52000,
                                                   cumulativeDroppedTokens => 0,
                                                   ($b->{precomputed} ? (precomputed => jsonc::true()) : ()) } };
            } elsif ($r->{prompt}) {
                push @rows, { type => 'user', uuid => 'u-' . util::rand_hex(12), sessionId => $V->{SID},
                              timestamp => $r->{prompt}{ts} // iso_ago($now, $r->{prompt}{age_s} // 60),
                              message => { role => 'user', content => 'synthetic prompt' } };
            } elsif ($r->{text}) {
                push @rows, { type => 'assistant', uuid => 'a-' . util::rand_hex(12), sessionId => $V->{SID},
                              timestamp => iso_ago($now, 10), message => { role => 'assistant', content => [{ type => 'text', text => $r->{text} }] } };
            } else {
                push @rows, $r;
            }
        }
        my $text = join('', map { jsonc::encode($_) . "\n" } @rows);
        my $fh = open_guarded('a transcript at', $s->{transcript}, 1);
        utf8::encode($text) if utf8::is_utf8($text);
        print $fh $text;
        close $fh;
        return;
    }
    if (exists $s->{run}) {
        # the call gets the action's own tz and env, else the case's (child_env), not the
        # enclosing step's: its $LSTART1 / $RUNNER_LSTART are filled in that zone
        my $was = $V->{' tz'};
        lstart_zone($V, step_tz($s, $case, $V));
        my $res = eval { lstart_zone_check($V, "setup run @{ $s->{run} }"); invoke({ %$s, argv => $s->{run} }, $case, $V, $cdir, 'setup') };
        my $err = $@;
        lstart_zone($V, $was);
        die $err if $err;
        die "run @{ $s->{run} }: exit $res->[0]{exit}, want $s->{exit}\n" if defined $s->{exit} && $res->[0]{exit} != $s->{exit};
        capture($s->{capture}, $res->[0]{out}, $V) if $s->{capture};
        return;
    }
    die "unknown setup action: " . join(',', keys %$s) . "\n";
}

# The helper's git under MSYS (Git for Windows' Perl): git.exe lives in Git's mingw64/bin (and
# cmd, bin), not in MSYS /usr/bin, so the fixed PATH below would hide it and every git fact,
# root check and repo mode would read "git unavailable". The folder of the git this runner
# finds on its own PATH (the one setup's git steps use), else /mingw64/bin, goes after the
# case's path_prepend (a case's own git stub still wins) and before /usr/bin. Elsewhere the
# PATH stays as it is: /usr/bin holds git on macOS and Linux.
my $CHILD_GIT_DIR;
sub child_git_dir {
    return () unless $^O eq 'msys';
    $CHILD_GIT_DIR //= do { my $g = util::which('git'); defined $g ? util::dirname($g) : '/mingw64/bin' };
    return $CHILD_GIT_DIR;
}

sub child_env {
    my ($st, $case, $V, $i) = @_;
    my %e;
    my @pre = map { subst($_, $V) } (@{ $case->{path_prepend} || [] }, @{ $st->{path_prepend} || [] });
    $e{PATH} = join(':', @pre, child_git_dir(), '/usr/bin', '/bin', '/usr/sbin', '/sbin');
    $e{HOME} = $V->{HOME};
    # on MSYS a Windows program takes its profile from USERPROFILE: the case home's Windows spelling
    if ($^O eq 'msys' || $^O eq 'cygwin') { my $w = Isolate::win_of($V->{HOME}); $e{USERPROFILE} = $w if defined $w; if (defined $MODE) { for (qw(PROCESSOR_ARCHITECTURE PROCESSOR_ARCHITEW6432)) { $e{$_} = $ENV{$_} if defined $ENV{$_} } } }
    $e{TMPDIR} = "$V->{TMP}/tmpdir";
    $e{TZ} = $st->{tz} // $case->{tz} // 'UTC';
    $e{STORE_TEST_MODE} = '1';
    $e{STORE_TEST_TRACE} = "$V->{TMP}/trace-$i.log";
    $e{STORE_TEST_CLAUDE_PID} = $DEFAULT_PID;
    my $now = $st->{now} // $case->{now};
    $e{STORE_TEST_NOW} = $now if defined $now;
    $e{STORE_HELPER} = $HELPER eq 'stub' ? 'native' : $HELPER if defined $HELPER && $HELPER !~ /\Acmd=/;
    $e{STORE_NATIVE_SUBS} = $NATIVE_SUBS if defined $NATIVE_SUBS;
    # a case or step that names a routing switch sets its own routing (NF-*), whatever the mode
    if (defined $MODE && grep { ref $_ eq 'HASH' && (exists $_->{STORE_HELPER} || exists $_->{STORE_NATIVE_SUBS}) } $case->{env}, $st->{env}) {
        delete @e{qw(STORE_HELPER STORE_NATIVE_SUBS)};
    }
    $e{STORE_TEST_RULINGS_CHECK_MS} = $OUTER_CHECK_MS if defined $OUTER_CHECK_MS;
    # T-8 (0.1.4): a repo-based case's work folder (tmp_base "repo", under the repo's tmp/) is not an
    # ephemeral path to the publish lint, so a checkout under /tmp runs these cases as any other;
    # every other temp path in such a case stays ephemeral (lib/skills/lint.pm _test_exempt)
    $e{STORE_TEST_EPHEMERAL_EXEMPT} = $V->{TMP} if ($case->{tmp_base} // '') eq 'repo';
    # Verdict 8 §9: rulings_pages is experimental and off by default, so the rulings suites (case ids
    # CH-, RH-, RL- and RP-) run with it turned on through the plugin option, below the case's and
    # the step's own env; a case that sets it in the settings file ("rulings_pages" as a key anywhere
    # in its text) gets nothing, since the option would win over that file. Every other case runs at
    # the shipped default. (run_case reads it once per case into $V{' rulings_on'}.)
    $e{CLAUDE_PLUGIN_OPTION_RULINGS_PAGES} = 'true' if $V->{' rulings_on'};
    my %ce = (%{ $case->{env} || {} }, %{ $st->{env} || {} });
    for my $k (keys %ce) {
        # a name may be a placeholder too ($LAUNCH_ENV)
        my $n = subst($k, $V);
        if (!defined $ce{$k}) { delete $e{$n}; next }
        $e{$n} = subst($ce{$k}, $V);
    }
    # a fixed-offset zone the host has no tz database file for: its exact POSIX form
    $e{TZ} = host_zone($e{TZ}) if defined $e{TZ};
    return \%e;
}

# rulings_suite_on(case) -> 1 for a rulings suite case (id CH-, RH-, RL- or RP-) whose text names no
# "rulings_pages" key (a settings-file value of its own), else 0. run_case calls it once per case and
# keeps the answer in that case's own variables (never a cache keyed by the case's address, which a
# later case can reuse).
sub rulings_suite_on {
    my ($case) = @_;
    my $id = $case->{id} // '';
    return $id =~ /\A(?:CH|RH|RL|RP)-/ && jsonc::encode_bytes($case) !~ /"rulings_pages"\s*:/ ? 1 : 0;
}

# seed_dispatch(stdin, vars, now): a rulings suite case gives PostCompact a summary with a marker and seldom the
# compaction's own PreCompact. The helper keeps a summary's text only when the marker's nonce has a dispatch
# record (else the file is a pointer), so the record PreCompact's fallback writes (hook.pl _classic_record:
# actor unknown) is put there when none is. A step with "no_dispatch": true goes without one.
sub seed_dispatch {
    my ($stdin, $V, $now) = @_;
    my $p = eval { jsonc::decode($stdin // '') };
    return unless ref $p eq 'HASH' && defined $p->{compact_summary} && !ref $p->{compact_summary} && defined $p->{session_id} && !ref $p->{session_id};
    my ($nonce) = $p->{compact_summary} =~ /^\x{27EA}\Q$BRAND\E v1 n=([0-9a-f]{8})\b/m or return;
    my $path = "$V->{WATCH}/$p->{session_id}/dispatch/$nonce.json";
    return if -e $path;
    write_text($path, jsonc::encode(jsonc::obj(v => 1, nonce => $nonce, session_id => $p->{session_id}, actor => 'unknown', agent_id => undef,
        trigger => $p->{trigger} // 'auto', channel => 'classic', resume_pref => 'sessionstart', midturn => jsonc::false(), tags => [],
        instructions_sha8 => '00000000', instructions_bytes => 4000, cc_version => '2.1.306', load_id => undef, pid => 424242,
        pid_lstart => 'Tue Oct 21 09:00:00 2026', ts => iso_ago($now, 30))) . "\n", '0600');
}

sub stdin_of {
    my ($st, $V, $cdir) = @_;
    if (exists $st->{stdin_json}) { return jsonc::encode_bytes(subst_deep($st->{stdin_json}, $V)) }
    if (exists $st->{stdin_text}) { my $t = subst($st->{stdin_text}, $V); utf8::encode($t) if utf8::is_utf8($t); return $t }
    if (exists $st->{stdin_parts}) { return join('', @{ $st->{stdin_parts} }) }
    if (defined $st->{stdin}) {
        my $raw = util::read_file(src_file($st->{stdin}, $cdir));
        utf8::decode($raw);
        my $t = subst($raw, $V);
        utf8::encode($t);
        return $t;
    }
    return '';
}

# run_err(argv, cwd, env) -> {exit, out, err}: a setup command (util::run's environment rule: env
# over this process's own; 20 s) with its stderr kept, so a failed setup step says why.
sub run_err {
    my ($argv, $cwd, $env) = @_;
    return run_spawned($argv, { %ENV, %$env }, cwd => $cwd, timeout_ms => 20000);
}

# run_spawned(argv, env, cwd => dir, timeout_ms => ms, stdin => bytes) -> {exit, out, err,
# timed_out}: a child in the OS write sandbox (spawn sandbox => 1) with env as its whole
# environment; when it ends (or is killed at the timeout) every process it left in its session
# goes too (reap).
sub run_spawned {
    my ($argv, $env, %o) = @_;
    my $base = "$RUN_TMP/setup-" . util::rand_hex(6);
    my $limit = $o{timeout_ms} // 20000;
    my $pid = spawn($argv, $env, $o{stdin} // '', "$base.out", "$base.err", $o{cwd}, sandbox => 1);
    my $t0 = util::clock_ms();
    my $timed_out = 0;
    while (waitpid($pid, POSIX::WNOHANG()) == 0) {
        if (util::clock_ms() - $t0 > $limit) { kill 'KILL', $pid; waitpid($pid, 0); $timed_out = 1; last }
        util::sleep_ms(5);
    }
    my $st = $?;
    delete $KIDS{$pid};
    reap($pid);
    reap_marked();
    my %r = (exit => $timed_out ? -1 : ($st & 127) ? 128 + ($st & 127) : ($st >> 8), timed_out => $timed_out,
             out => util::read_file("$base.out") // '',
             err => (util::read_file("$base.err") // '') . ($timed_out ? 'timed out after ' . int($limit / 1000) . ' s' : ''));
    unlink "$base.out", "$base.err", "$base.out.in";
    return \%r;
}

# ---------------------------------------------------------------- HOME-GUARD
# The guard itself is tests/helper/homeguard.pm (shared with the watch driver).
# home_guard(env, what): dies before `what` starts when its environment (a hash: the whole
# environment the child gets) could reach the owner's real HOME, config folder or state folders
# (homeguard::check; the temp folders: the start TMPDIR, /tmp, the host's (HOST_TEMP), the repo's
# tmp/; a path must be absolute with no `..` part to lie under one).
# case_home(path) -> the path, for a builtin's declared "home": dies unless a child given it as
# HOME passes home_guard.
sub home_guard { return homeguard::check(@_) }
sub case_home { return homeguard::case_home(@_) }

# run_cmd(argv, util::run options, trusted => 1?): a child with `env` laid over this process's own
# environment, once home_guard passes that environment, then urun (the Isolation note): in the OS
# write sandbox and its own session after child_guard, unless trusted => 1 (this runner's own
# tools: ps, docker, a nested run of this runner, this repo's tools, which run outside it after
# the outside checks). Both guards hold every child: HOME-GUARD's environment rule and Isolate's.
sub run_cmd {
    my ($argv, %o) = @_;
    my %env = %ENV;
    for my $k (keys %{ $o{env} || {} }) { if (defined $o{env}{$k}) { $env{$k} = $o{env}{$k} } else { delete $env{$k} } }
    home_guard(\%env, $argv->[0]);
    # homeguard_only => 1: the HOME-GUARD self-test's `true` (builtin home_guard): that guard alone
    return util::run($argv, %o) if delete $o{homeguard_only};
    return urun($argv, %o);
}

# Start one helper process; returns {pid, out_r}
# spawn(argv, env, stdin, outf, errf, cwd, sandbox => 1): a sandboxed child starts in its own
# session (setsid), so reap(pid) can stop all it left running when its step ends. Its output
# files are opened in the forked process, before the sandbox, by this runner's rule: no link at
# their place is followed (O_NOFOLLOW), so a link a child put there earlier writes nothing out.
# INT, TERM and HUP wait from the fork until the child is in %KIDS and %SESSIONS, so a run that a
# signal ends always knows (and stops, cleanup) every child it started.
sub spawn {
    my ($argv, $env, $stdin, $outf, $errf, $cwd, %o) = @_;
    home_guard($env, "helper $argv->[0]");
    # homeguard_only => 1: the HOME-GUARD self-test (builtin home_guard) starts `true` under each
    # row of homeguard's table, to see that guard alone refuse or pass it; Isolate's rule is not
    # what that row tests, and `true` reads and writes nothing
    child_guard($env, $argv->[0], $argv, $cwd, outside => !$o{sandbox}) unless $o{homeguard_only};
    # this runner's own output files: in the work dirs by text and real path (a case folder that
    # an earlier step swapped for a link is refused here, never written through)
    write_guard("a child's output file", $_, nofollow => 1) for $outf, $errf, "$outf.in";
    # neutral option names only from here on: the guards above read the write roots under their real names
    $env = part_env($env) if $NEUTRAL_ENV;
    part_guard($argv, $env) if ($PART // '') eq 'pc';
    $argv = sandboxed($argv, record => $o{record}) if $o{sandbox};
    part_guard($argv, $env) if ($PART // '') eq 'pc' && $o{sandbox};
    my $old = POSIX::SigSet->new;
    POSIX::sigprocmask(POSIX::SIG_BLOCK(), POSIX::SigSet->new(POSIX::SIGINT(), POSIX::SIGTERM(), POSIX::SIGHUP()), $old);
    my $pid = fork();
    if (!defined $pid) { my $e = $!; POSIX::sigprocmask(POSIX::SIG_SETMASK(), $old); die "fork: $e\n" }
    if ($pid == 0) {
        POSIX::setsid() if $o{sandbox};
        $SIG{$_} = 'DEFAULT' for qw(INT TERM HUP);
        POSIX::sigprocmask(POSIX::SIG_SETMASK(), $old);
        # The environment is bytes: a case value with a non-ASCII character goes in as UTF-8.
        %ENV = map { ($_ => util::to_bytes($env->{$_})) } keys %$env;
        if (defined $cwd) { chdir(util::to_bytes($cwd)) or POSIX::_exit(125) }
        my $w = O_WRONLY | O_CREAT | O_TRUNC | NOFOLLOW;
        sysopen(my $so, $outf, $w, 0666) or POSIX::_exit(126);
        sysopen(my $se, $errf, $w, 0666) or POSIX::_exit(126);
        open(STDOUT, '>&', $so) or POSIX::_exit(126);
        open(STDERR, '>&', $se) or POSIX::_exit(126);
        my $inf = "$outf.in";
        sysopen(my $fh, $inf, $w, 0666) or POSIX::_exit(126);
        binmode $fh;
        print $fh $stdin;
        close $fh;
        sysopen(my $si, $inf, Fcntl::O_RDONLY() | NOFOLLOW) or POSIX::_exit(126);
        open(STDIN, '<&', $si) or POSIX::_exit(126);
        { no warnings "exec"; exec { $argv->[0] } @$argv; }
        POSIX::_exit(127);
    }
    $KIDS{$pid} = 1;
    $SESSIONS{$pid} = 1 if $o{sandbox};
    ($PID_HIGH, $PID_LAST) = ($pid > $PID_HIGH ? $pid : $PID_HIGH, $pid);
    POSIX::sigprocmask(POSIX::SIG_SETMASK(), $old);
    return $pid;
}

# part_env(env) -> a copy of env with each CLAUDE_PLUGIN_OPTION_<KEY> as STORE_TEST_OPTION_<KEY>
# (--neutral-env). A real name wins over a neutral one (testgate::opt_env), so it replaces it here.
sub part_env {
    my ($env) = @_;
    my %e = %$env;
    for my $k (grep { /\ACLAUDE_PLUGIN_OPTION_/ } keys %e) {
        (my $n = $k) =~ s/\ACLAUDE_PLUGIN_OPTION_/STORE_TEST_OPTION_/;
        my $v = delete $e{$k};
        $e{$n} = $v if defined $v;
    }
    return \%e;
}

# part_guard(argv, env): (--part pc) dies before a child starts that the other machine must never
# have: an argument that holds $PART_WORD_RE, an environment name $PART_NAME_RE takes, or a run of
# this runner (its own children would pass unseen). Every start this runner makes comes through here
# (spawn, and util::run as --part pc wraps it); what a helper call or a script starts itself does not.
sub part_guard {
    my ($argv, $env) = @_;
    my ($word) = grep { defined && /$PART_WORD_RE/ } @$argv;
    my ($name) = sort grep { defined $env->{$_} && /$PART_NAME_RE/ } keys %$env;
    my $why;
    $why = "an argument holds `$1`" if defined $word && $word =~ /($PART_WORD_RE)/;
    $why //= "its environment has $name" if defined $name;
    $why //= 'it is a run of this runner' if grep { defined && $_ eq "$HERE/run.pl" } @$argv;
    return 1 unless defined $why;
    my $what = 'belongs in mac-cases.txt: --part pc may not start ' . util::basename($argv->[0]) . ": $why";
    push @PART_REFUSED, $what;
    die "$what\n";
}

# reap(pid): once a sandboxed child (spawn sandbox => 1) has ended, every process it left in its
# session is killed, so none outlives its step to race a later check (a link made after the
# start-time check, a folder swapped under a write of this runner's). Bwrap ends them by itself
# (--unshare-pid). A process that left the session itself (setsid, a posix_spawn with a new
# session or group) is reap_marked's.
sub reap {
    my ($pid) = @_;
    return unless delete $SESSIONS{$pid};
    for my $try (1 .. 50) {
        last unless kill 0, -$pid;
        kill 'KILL', -$pid;
        util::sleep_ms(10);
    }
    die "run.pl: a process the sandboxed child $pid left running does not stop\n" if kill 0, -$pid;
}

# reap_marked(): (macOS) every process whose sandbox holds this run's mark is killed, one that
# left its session too (Isolate::reap_marked); called once a step's sandboxed children ended, so
# none races a later check or write of this runner's. Bwrap's end with their sandbox; Windows
# has none.
sub reap_marked {
    return 0 unless defined $SANDBOX_MARK;
    my $n = eval { Isolate::reap_marked($SANDBOX_MARK) };
    die "run.pl: $@" unless defined $n;
    return $n;
}

# in_slice(argv) -> 1 when the call (its subcommand first) is one of --mode's slice, read as the
# launcher reads its routing table: `sub`, or `sub+--flag` with that flag among the arguments.
sub in_slice {
    my ($sub, @args) = @_;
    return 0 unless defined $sub;
    for my $e (@NATIVE_SLICE) {
        return 1 if $e eq $sub;
        my ($s, $flag) = split /\+/, $e, 2;
        return 1 if defined $flag && $s eq $sub && grep { $_ eq $flag } @args;
    }
    return 0;
}

# case_calls(case) -> (its helper calls, each [subcommand, args...]; why they cannot all be read, or
# undef): the calls of its steps, parallel inputs, setup and teardown runs, and those an exec step
# makes by $STORE, itself or in a shell text (`$STORE <sub> ...`). A script the case writes is not
# read: in --mode native its calls are native too, so one outside the slice fails, it does not pass.
sub case_calls {
    my ($case) = @_;
    my (@calls, $why);
    my $exec = sub {
        my @w = grep { defined && !ref } @{ ref $_[0] eq 'ARRAY' ? $_[0] : [] };
        if (@w && $w[0] eq '$STORE') { push @calls, [@w[1 .. $#w]]; return }
        for my $x (@w) {
            my $named = () = $x =~ /\$STORE(?![A-Za-z0-9_])|\$BRAND-store/g;
            my @c = $x =~ /\$STORE(?![A-Za-z0-9_])["']?[ \t]+([a-z][a-z-]*[^;&|\n]*)/g;
            if ($named != @c) { $why //= 'an exec step runs the launcher in a way not read here'; return }
            push @calls, map { [split ' ', $_] } @c;
        }
    };
    my @st = $case->{steps} ? @{ $case->{steps} } : ($case, ref $case->{then} eq 'ARRAY' ? @{ $case->{then} } : ());
    push @st, { setup => $case->{teardown} } if ref $case->{teardown} eq 'ARRAY';
    for my $s (grep { ref $_ eq 'HASH' } @st) {
        $why //= 'a risk corpus step' if $s->{risk_corpus};
        push @calls, $s->{argv} if ref $s->{argv} eq 'ARRAY';
        $exec->($s->{exec}) if $s->{exec};
        push @calls, map { $_->{argv} } grep { ref $_ eq 'HASH' && ref $_->{argv} eq 'ARRAY' } @{ $s->{parallel_inputs} || [] };
        push @calls, map { $_->{run} } grep { ref $_ eq 'HASH' && ref $_->{run} eq 'ARRAY' } $s, @{ ref $s->{setup} eq 'ARRAY' ? $s->{setup} : [] };
    }
    return (\@calls, $why);
}

# not_the_slices(case) -> why --mode native does not run the case, or undef when it does.
sub not_the_slices {
    my ($case) = @_;
    my ($calls, $why) = case_calls($case);
    return $why if defined $why;
    return 'no helper call' unless @$calls;
    my %other = map { ($_->[0] // '(no subcommand)') => 1 } grep { !in_slice(@$_) } @$calls;
    return %other ? 'calls ' . join(', ', sort keys %other) : undef;
}

# launcher_ends(argv, the call's environment) -> true for the two rulings commands the launcher ends
# itself, with no helper and so no note: the pages are off by Claude Code's plugin option
# (src/launcher.tmpl, the off switch; its words are tests/fixtures/settings/rulings-pages-values.json's),
# or at their default: no option, and the user's settings file is missing or does not name the setting.
sub launcher_ends {
    my ($argv, $env) = @_;
    my ($sub, $event, $flag) = map { $_ // '' } @{$argv}[0 .. 2];
    return 0 unless $sub eq 'hook' && ($event eq 'UserPromptSubmit' || "$event $flag" eq 'SessionStart --page');
    my $v = $env->{CLAUDE_PLUGIN_OPTION_RULINGS_PAGES} // '';
    return $v =~ /\A(?:0|false|no|off)\z/i ? 1 : 0 if $v ne '';
    my ($cfg, $home) = map { $_ // '' } @$env{qw(CLAUDE_CONFIG_DIR HOME)};
    $cfg = "$home/.claude" if $cfg eq '' && $home ne '';
    return 0 if $cfg !~ m{\A/};
    my $f = "$cfg/settings.json";
    return -e $f || -l $f ? 0 : 1 unless -f $f;
    return (util::read_file($f) // 'rulings_pages') =~ /rulings_pages|\\u/ ? 0 : 1;
}

# native_note(file, argv): --mode mixed and native: which helper the launcher picked for a call,
# from its note (STORE_RECORD_NOTE, a new file in the case folder). The note is the first launcher's:
# a native helper that hands the call to Perl (native/README.md, a call that belongs to Perl) starts
# the launcher again, which leaves that note as it is. So a native call counts only by what the
# helper itself says, in the new file STORE_TEST_ANSWER_OUT names (native/src/seams.rs): `native` at
# its start, and `to perl` before a hand-over, which it does not make when it cannot say so. The
# launcher of that hand-over gets a note of its own (<that file>.launcher): with it, Perl ran. The
# helper takes the name out of its environment, so no child of the call writes there, and what a Perl
# child loads or a case traces (STORE_TEST_PERL_INC_OUT) counts for nothing. An error of the case in
# flight: a slice call not run natively, and any native call that does not say who answered (a build
# older than this, a file that could not be written). A step's "hands_over" ($by_design) turns the
# first round: its slice call must have been handed over. A `hook` call may say `to perl: <word>`
# (native/src/corelib/hook/mod.rs), by design too: `rulings_pages`, the setting is on and the event
# reads or writes the pages; `deny_class_patterns`, a PermissionDenied with the user's own patterns. -> 1 when the call ran natively
sub native_note {
    my ($f, $answer, $argv, $by_design, $off) = @_;
    $by_design = undef unless in_slice(@$argv);
    my @files = ($f, $answer, "$answer.launcher");
    my ($note, $said, $second) = map { -f $_ && !-l $_ ? util::read_file($_, 4096) // '' : '' } @files;
    unlink @files;
    s/\s+\z// for $note, $second;
    if ($off) {
        push @NOT_NATIVE, "--mode $MODE: `@$argv` reached a helper ($note), but the launcher ends it with the rulings pages off" if "$note$said$second" ne '';
        return 0;
    }
    my $odd;
    if ($note =~ /\Ahelper=native /) {
        if ($said eq "native\n") {
            $RAN_NATIVE++;
            push @NOT_NATIVE, "--mode $MODE: `$argv->[0]` ran natively, but the step says it is handed to Perl: $by_design" if defined $by_design;
            return 1;
        }
        my ($word) = $argv->[0] eq 'hook' ? $said =~ /\Anative\nto perl: (rulings_pages|deny_class_patterns)\n\z/ : ();
        $by_design //= $word;
        if ($said ne "native\nto perl\n" && !defined $word) { $odd = 'the helper did not say who answered (STORE_TEST_ANSWER_OUT): an older build, or its file could not be written' }
        elsif ($second =~ /\Ahelper=perl /) {
            $RAN_PERL++;
            return 0 if defined $by_design;
            $note .= ', handed to Perl';
        }
        else { $odd = 'handed to Perl, which did not run' }
        $note .= ", $odd" if defined $odd;
    } elsif ($note ne '') { $RAN_PERL++ }
    push @NOT_NATIVE, "--mode $MODE: `$argv->[0]` did not run natively (" . ($note ne '' ? $note : 'the launcher left no note') . ')'
        if defined $odd || in_slice(@$argv);
    return 0;
}

sub invoke {
    my ($st, $case, $V, $cdir, $i) = @_;
    my $env = child_env($st, $case, $V, $i);
    my @head = ($V->{STORE});
    @head = map { subst($_, $V) } split / /, substr($HELPER, 4) if defined $HELPER && $HELPER =~ /\Acmd=/;
    my @argv = (@head, map { subst($_, $V) } @{ $st->{argv} || [] });
    @argv = map { subst($_, $V) } @{ $st->{exec} } if $st->{exec};
    # a helper call: a launcher this runner staged or the cmd= prefix (runs_helper: by identity
    # of argv[0], never a name or word), or a case's launcher copy (helper_call, at the end)
    my $cmd_head = defined $HELPER && $HELPER =~ /\Acmd=/ && !$st->{exec} ? $head[0] : undef;
    my $is_call = !$st->{exec} || helper_call(\@argv);
    my $stdin = stdin_of($st, $V, $cdir);
    seed_dispatch($stdin, $V, $st->{now} // $case->{now}) if $V->{' rulings_on'} && !$st->{no_dispatch} && join(' ', @{ $st->{argv} || [] }) eq 'hook PostCompact';
    my @inputs = $st->{parallel_inputs} ? @{ $st->{parallel_inputs} } : ((undef) x ($st->{parallel} // 1));
    my @procs;
    my $k = 0;
    my @prepared;
    for my $in (@inputs) {
        $k++;
        my ($av, $sin) = (\@argv, $stdin);
        if ($in) {
            $av = [$V->{STORE}, map { subst($_, $V) } @{ $in->{argv} }] if $in->{argv};
            $sin = stdin_of($in, $V, $cdir) if grep { exists $in->{$_} } qw(stdin stdin_json stdin_text stdin_parts);
        }
        push @prepared, [$av, $sin, "$V->{TMP}/out-$i-$k", "$V->{TMP}/err-$i-$k"];
    }
    # a start of a launcher this runner staged is a helper run (runs_helper); every other start, a
    # shell that runs a launcher too, is not. A helper run starts in the sandbox too where the
    # profile starts its set-uid ps out of it (macOS: $HELPER_SANDBOXED), else outside it.
    my @outside = map { (runs_helper($_->[0]) || (defined $cmd_head && $_->[0][0] eq $cmd_head)) ? 1 : 0 } @prepared;
    # A helper call and a sandboxed child never run side by side (one parallel step): the child
    # may write its case folder, so it could put a link where the helper writes (its trace file,
    # a file under a write root) after the checks before the helper's start, and a helper outside
    # the sandbox would write through it. The same on every OS, sandbox or none (a case that
    # passes on the Mac, where the helper is sandboxed too, runs as it is where it is not).
    die "run.pl: refused: step $i starts a helper call (outside the OS sandbox) and a sandboxed child in one parallel step: "
        . "the child could put a link where the helper writes after the checks at its start; give them steps of their own\n"
        if (grep { $_ } @outside) && (grep { !$_ } @outside);
    my $cwd = defined $st->{cwd} ? subst($st->{cwd}, $V) : $V->{TMP};
    my $kk = 0;
    for my $pp (@prepared) {
        my $t0 = util::clock_ms();
        $kk++;
        my %e = %$env;
        # Recording (--record): only the calls this runner makes itself; a launcher that a
        # step's own script starts is not recorded (nor counted).
        my ($rec_tag, $rec_fault);
        if ($is_call && defined $RECORD) {
            my $tag = "$N/$i/$kk" . (@prepared > 1 ? 'p' : '');
            if (defined $CALLS_NOT_RECORDED) {
                # a runner self-test's call (helper_sandbox_plants): it tests the runner
                push @CALLS, [$tag, "not-recorded:$CALLS_NOT_RECORDED"];
            } elsif (defined $st->{kill_after_ms}) {
                push @CALLS, [$tag, 'not-recorded:kill'];
            } elsif (($e{STORE_TEST_CLAUDE_PID} // '') =~ /\A\Q$$\E:/) {
                # The runner stands in for Claude Code and the helper may check that its parent
                # is that process (getppid); the recorder would sit between them.
                push @CALLS, [$tag, 'not-recorded:runner-parent'];
            } elsif (exists $case->{test_stage} && !$case->{test_stage}) {
                # "test_stage": false runs a copy without the test-stage marker (plugin-nostage):
                # the launcher turns its record mode on only on a test stage (src/launcher.tmpl),
                # so the call would run unrecorded with no note; it tests the no-marker side, which
                # a replay (always on a test stage) cannot stand for
                push @CALLS, [$tag, 'not-recorded:no-test-stage'];
            } else {
                $e{STORE_RECORD_DIR} = $RECORD;
                $e{STORE_RECORD_BASE} = $V->{TMP};
                # the runner's own files in the case folder (stdout, stderr, stdin of each call,
                # and the recorder's fault note below)
                $e{STORE_RECORD_SKIP} = '\A(?:out|err)-[^/]*\z';
                # the recorder runs on this runner's perl, never on the perl the call finds on
                # PATH, which a case may count or break (AT-P-13's stand-ins)
                $e{STORE_RECORD_PERL} = $^X if $^X =~ m{\A/} && -x $^X;
                $e{STORE_RECORD_TAG} = $tag;
                # Where the recorder (or the launcher, with no perl to record with) notes that it
                # did not record this call and why: a new file in the case folder, which the call
                # can write wherever it runs (the --record folder may be what it cannot write:
                # a hook's stderr goes nowhere). The runner moves it to the record folder's raw/
                # once the call ended (take_record_note), and golden-record names the cause.
                $rec_fault = "$V->{TMP}/err-$i-$kk.unrecorded";
                unlink $rec_fault if -l $rec_fault || -e _;
                $e{STORE_RECORD_FAULT} = $rec_fault;
                $rec_tag = $tag;
                push @CALLS, [$tag, 'recorded'];
            }
        }
        # --mode mixed and native: the launcher notes the helper it picks (test mode only, so not in
        # a case that runs outside a test stage). A call the step kills may leave no note, and a case
        # that names the switches itself tests the routing: neither is held to the mode. The name is
        # one a recording skips (STORE_RECORD_SKIP)
        my ($note, $answer);
        die "step $i: \"hands_over\" wants a text that says why\n" if exists $st->{hands_over} && (ref $st->{hands_over} || ($st->{hands_over} // '') !~ /\S/);
        if (defined $MODE && $MODE ne 'perl' && $is_call && !defined $st->{kill_after_ms}
            && !(exists $case->{test_stage} && !$case->{test_stage}) && ($e{STORE_TEST_MODE} // '') eq '1'
            && !grep { ref $_ eq 'HASH' && (exists $_->{STORE_HELPER} || exists $_->{STORE_NATIVE_SUBS}) } $case->{env}, $st->{env}) {
            for my $k (grep { exists $e{$_} } qw(STORE_RECORD_NOTE STORE_TEST_ANSWER_OUT)) {
                die "step $i names $k itself: --mode $MODE tells by it which helper answered the call\n";
            }
            # a name no other call or step can write: it is in this call's environment alone
            $note = "$V->{TMP}/err-$i-$kk-" . util::rand_hex(8) . '.helper';
            $answer = "$note.answer";
            $e{STORE_RECORD_NOTE} = $note;
            $e{STORE_TEST_ANSWER_OUT} = $answer;
        }
        my $runs_helper = $outside[$kk - 1];
        my $sbx = !$runs_helper || ($HELPER_SANDBOXED && !$st->{outlives_step}) ? 1 : 0;
        # by the settings file as the launcher will find it
        my $off = launcher_ends([@{ $pp->[0] }[1 .. $#{ $pp->[0] }]], \%e);
        # a recorded call's run may write the --record folder (its recorder's raw captures and
        # blobs), wherever its launcher lies (a case's stage_overlay copy too); no other run may
        push @procs, { pid => spawn($pp->[0], \%e, $pp->[1], $pp->[2], $pp->[3], $cwd, sandbox => $sbx, record => defined $rec_tag),
                       outf => $pp->[2], errf => $pp->[3], t0 => $t0, sandboxed => $sbx, rec_tag => $rec_tag, rec_fault => $rec_fault,
                       outside => $runs_helper, note => $note, answer => $answer, call => [@{ $pp->[0] }[1 .. $#{ $pp->[0] }]],
                       off => $off };
    }
    if (defined $st->{kill_after_ms}) {
        util::sleep_ms($st->{kill_after_ms});
        kill $st->{kill_signal} // 'KILL', $_->{pid} for @procs;
    }
    my $limit = ($st->{timeout_s} // 60) * 1000;
    for my $p (@procs) {
        my $waited = 0;
        while (waitpid($p->{pid}, POSIX::WNOHANG()) == 0) {
            if (util::clock_ms() - $p->{t0} > $limit) { kill 'KILL', $p->{pid}; waitpid($p->{pid}, 0); $p->{timed_out} = 1; last }
            util::sleep_ms(5);
        }
        my $st_ = $?;
        delete $KIDS{ $p->{pid} };
        reap($p->{pid});
        $p->{exit} = ($st_ & 127) ? 128 + ($st_ & 127) : ($st_ >> 8);
        $p->{ms} = util::clock_ms() - $p->{t0};
        $p->{out} = util::read_file($p->{outf}) // '';
        $p->{err} = util::read_file($p->{errf}) // '';
        $p->{trace} = util::read_file($env->{STORE_TEST_TRACE}) // '';
    }
    # every process of this run's sandbox, one that left its session too, ends with the step
    reap_marked() if grep { $_->{sandboxed} } @procs;
    take_record_note($_->{rec_tag}, $_->{rec_fault}) for grep { defined $_->{rec_tag} } @procs;
    $_->{native} = native_note($_->{note}, $_->{answer}, $_->{call}, $st->{hands_over}, $_->{off}) for grep { defined $_->{note} } @procs;
    return \@procs;
}

# take_record_note(tag, file): a recorded call's note that it was not recorded (the recorder's
# `recorder-failed` with its reason, the launcher's `no-perl`: a store-raw-capture/1 object with
# `unrecorded`, `tag` and maybe `why`), which it wrote into the case folder at STORE_RECORD_FAULT,
# goes to the record folder's raw/ (unrecorded-runner-<tag>.json), where golden-record reads it:
# a fault names its cause per call there, and no-perl stays a call not recorded. A note that is
# a link, too big, not such an object or for another call becomes a recorder-failed note saying
# so. The file is removed either way (it was never the case's). Called once the call's step
# ended, every sandboxed child of it reaped.
sub take_record_note {
    my ($tag, $f) = @_;
    my @s = lstat $f;
    return unless @s;
    my ($note, $bad);
    if (-l _ || !-f _) { $bad = 'a link or no plain file' }
    elsif ($s[7] > 65536) { $bad = "$s[7] bytes" }
    else {
        my $j = eval { jsonc::decode(util::read_file($f) // '') };
        if (ref $j ne 'HASH' || ($j->{format} // '') ne 'store-raw-capture/1' || ($j->{unrecorded} // '') !~ /\A[a-z0-9-]{1,40}\z/) {
            $bad = 'not a store-raw-capture/1 object with an `unrecorded` reason';
        } elsif (($j->{tag} // '') ne $tag) {
            $bad = 'for another call (' . ($j->{tag} // 'no tag') . ')';
        } else {
            $note = { format => 'store-raw-capture/1', unrecorded => $j->{unrecorded}, tag => $tag,
                      (defined $j->{why} && !ref $j->{why} ? (why => substr($j->{why}, 0, 2000)) : ()) };
        }
    }
    $note //= { format => 'store-raw-capture/1', unrecorded => 'recorder-failed', tag => $tag,
                why => "the note the call left at STORE_RECORD_FAULT is $bad" };
    unlink $f;
    (my $name = $tag) =~ s{[^0-9A-Za-z]+}{-}g;
    record_write("raw/unrecorded-runner-$name.json", jsonc::encode_bytes($note) . "\n");
    case_note "#   call $tag not recorded: $note->{unrecorded}" . (defined $note->{why} ? " ($note->{why})" : '') . "\n";
}

# ---------------------------------------------------------------- built-in checks
# In-process checks over the staged helper's own libraries (no subprocess):
#   detect_tsv        {tsv, dir}: detector vs expected.tsv (AT-C-03 / AT-C-02 H)
#   assemble_goldens  {dir, runtime}: helper assembler vs tools/assemble goldens (BT-04)
#   sha_vectors       {}: embedded SHA-256 vs Digest::SHA and a known vector
#   json_roundtrip    {dir}: embedded codec vs JSON::PP on every *.json under dir (JSON::PP
#                     gets each surrogate escape as the UTF-8 the embedded codec reads: a pair
#                     as its code point, a lone one as U+FFFD)
#   proc_stat_lines   {file}: identity::_proc_stat over recorded Linux /proc/<pid>/stat lines (R-4)
#   claude_pid_walk   {chains: [{id, start, env?, launcher? [pid, parent], procs {pid: {ppid, comm,
#                     exe?}}, want, found, exe_calls?}]}: identity::claude_pid over a recorded
#                     process table, `start` standing for the runner's parent (no ps, no lsof)
#   linux_start_time  {image | images, probe, mb, steps}: identity::start_time on Linux in Docker
#                     (R-4; a subprocess: the case "needs" ["docker-image:<image>"]; images: the
#                     first one held here, none: a note and not run)
#   machine_id        {images?}: plugver::machine() of the staged copy with no seam, against the id
#                     read here (ioreg's IOPlatformUUID on macOS, /etc/machine-id on Linux); images:
#                     the /etc/machine-id form on Linux in Docker as well (the first one held here,
#                     none: a note and not run)
#   ephemeral_exempt  {pairs: [[exempt, path, want]...]}: the publish lint's test seam
#                     (skills::lint::_test_exempt) of the staged copy, in a test-mode child
#   start_epochs      {}: identity::start_epochs and key_live of the staged copy with no seam (a
#                     running pid, an ended one, a reused start); {os: msys|cygwin, dir}: under that
#                     perl with a stand-in /proc at dir (a stat file, a folder with none, no folder)
#   win_collision     {os?: msys|cygwin, dir}: under that perl with a stand-in /proc at dir, one number
#                     that is both a running MSYS pid and, read as a Windows pid, a claude's stub
#                     (identity::win_alt_start, and claude_pid's start for it as CLAUDE_PID); a lock
#                     holder's dead pid that ps -W lists (identity::alive_own); alive_verified of an
#                     alive-unknown pid; no real winpid map or ps -W read for a stand-in /proc; a ps -W
#                     that fails or times out gives no listing
#   pid_window        {}: pid_tokens' pick of a $DEAD_PID token's value on laid-out hosts: always
#                     found, off the runner's coming children's pids (pid_near's three windows),
#                     not pushed past its highest spawned pid, wrapped at pid_top, off a live pid
#   own_start        {root, sid, want}: sessions::own_start over a store's per-process records,
#                     "<since> <until> <coarse>" (3 decimals) or "undef"
#   roots_guard       {cases: [{id, fn, ..., want}]}: H-1's root guard over canned git or root
#                     check answers, each case's answer (roots_guard_call) equal to its want
my $LIBS_READY;
sub _libs {
    return if $LIBS_READY;
    for my $l (qw(sha ctx spec settings paths roots log rc identity lock nonce git detect assemble secrets dispatch)) { require "$l.pm" }
    ctx::init("$STAGE/helper");
    $LIBS_READY = 1;
}

# roots_guard_call(in) -> out: H-1's root guard (WATCH §6.1, MOD-SPEC §1.2 D-12) with git::cmd,
# or for fn refused roots::check_path, swapped for the canned answer in `in`, so it runs the same
# on any machine (tests/vectors/README.md, roots_guard; tools/vectors-gen makes the same calls).
# - forms: git::check_ignore_forms('<wt>', paths) on git's answer {exit, stdout, timed_out}
#   -> {status, answers, git}: the record reader (H-1 rule 3).
# - check: roots::check_path(<wt>/<rel>) in a temp work tree (a .git folder; <rel> made as a
#   folder when `made`) -> {result, git}: the call the root takes (rules 2 to 4) and the verdict.
# - refused: watch::ctx::refused over {settings, root, watch} with check_path answering from
#   `checks` (a path's {ok, reason}, "dies", or any other value as it is; an unlisted path is
#   ok) -> {refused, asked} (rule 1).
# `git` lists each git call: {cwd, args, stdin}, the temp work tree written <wt>.
sub roots_guard_call {
    my ($in) = @_;
    my $b = sub { my $s = $_[0]; utf8::encode($s) if defined $s && utf8::is_utf8($s); return $s };
    my $fn = $in->{fn} // '';
    no warnings 'redefine';
    if ($fn eq 'refused') {
        require "watch/ctx.pm";
        my $checks = $in->{checks} || {};
        my @asked;
        my $saved = \&roots::check_path;
        *roots::check_path = sub {
            my ($p) = @_;
            push @asked, $p;
            my $r = exists $checks->{$p} ? $checks->{$p} : { ok => 1 };
            die "check died\n" if !ref $r && $r eq 'dies';
            return ref $r eq 'HASH' ? { %$r } : $r;
        };
        my $ctx = { settings => $in->{settings} || {}, map { defined $in->{$_} ? ($_ => $in->{$_}) : () } qw(root watch) };
        my $got = eval { watch::ctx::refused($ctx) };
        my $err = $@;
        *roots::check_path = $saved;
        die $err unless defined $got;
        return { refused => $got, asked => \@asked };
    }
    my $g = $in->{git} || {};
    my ($W, @calls);
    my $wt = sub { my $s = $_[0]; $s =~ s/\A\Q$W\E(?=\/|\z)/<wt>/ if defined $W && defined $s; return $s };
    my $saved = \&git::cmd;
    *git::cmd = sub {
        my ($cwd, $args, $t, $stdin) = @_;
        push @calls, { cwd => $wt->($cwd), args => [map { $wt->($_) } @$args], stdin => $stdin };
        return { exit => $g->{exit} // 0, out => $b->($g->{stdout} // ''), ms => 0, ($g->{timed_out} ? (timed_out => 1) : ()) };
    };
    my $out = eval {
        my $o;
        if ($fn eq 'forms') {
            my $r = git::check_ignore_forms('<wt>', [map { $b->($_) } @{ $in->{paths} || [] }], 2000);
            $o = { status => ref $r eq 'ARRAY' ? 'ok' : (defined $r && $r == -1) ? 'timeout' : 'unknown',
                   answers => ref $r eq 'ARRAY'
                       ? [map { $_->[0] ? { ignored => 1, match => [split /\0/, $_->[1], -1] } : { ignored => 0 } } @$r]
                       : undef };
        } elsif ($fn eq 'check') {
            require File::Temp;
            $W = Cwd::abs_path(File::Temp::tempdir('roots-guard-XXXXXX', TMPDIR => 1, CLEANUP => 1));
            util::mkdir_p("$W/.git");
            my $rel = $b->($in->{rel});
            if ($in->{made}) { write_guard('the folder a roots_guard case makes', "$W/$rel"); util::mkdir_p("$W/$rel") }
            my $r = roots::check_path("$W/$rel");
            $o = { result => $r->{ok} ? 'ok' : $r->{reason} };
        } else {
            die "roots_guard: unknown fn '$fn'\n";
        }
        $o;
    };
    my $err = $@;
    *git::cmd = $saved;
    die $err unless $out;
    $out->{git} = \@calls;
    return $out;
}

# not_perl_alone() -> undef when every helper call of this run runs Perl, else why not: --helper
# other than perl (native, stub, cmd=, whose program is unknown), a --native-subs list, or a
# routing table in the staged launcher that names a subcommand (or cannot be read). A case
# whose env names STORE_HELPER or STORE_NATIVE_SUBS is checked in known_red_mark.
sub not_perl_alone {
    return undef if ($HELPER // '') eq 'perl';
    return "--helper $HELPER" if defined $HELPER;
    if (defined $NATIVE_SUBS) { return $NATIVE_SUBS =~ /\S/ ? "--native-subs '$NATIVE_SUBS'" : undef }
    my ($routed) = (util::read_file("$STAGE/$LAUNCHER_DIR/$BRAND-store") // '') =~ /^store_native='([^']*)'$/m;
    return 'no routing table found in the staged launcher' unless defined $routed;
    return $routed =~ /\S/ ? "the staged launcher routes '$routed' natively" : undef;
}

# clock_mix(case, case dir) -> why the case is refused (Case "mtime_clock" above), or undef. The
# case clock (a pin): "now" on the case or on a step (a sequence case comes here built, its
# input's now filled in), STORE_TEST_NOW in the case's or a step's env, a setup "run" action's
# own now or env, the handoff_turn_api builtin's args.now, and the now or env of a step in the
# hook_load_parity builtin's args.steps (it runs those steps itself: each one's setup list, and
# its call with that step's own now, invoke under a case of its own that has no now). The real
# clock: a setup write with "mtime_ago_s" or an "age" action (setup: both date the file from
# time), and a dispatch or transcript row given an age_s but no ts in a step with no now on it or
# the case (iso_ago then counts back from time; in a hook_load_parity step only its own now
# counts), in a step's setup list, a setup step, the case's teardown, a hook_load_parity step's
# setup list or a setups/ file one of them runs (fixture_setup, its name read with the case's
# plain-text vars filled in; in a case with a pin, a name still not readable, a placeholder only
# the step fills or no such file, is refused; with no pin it is left to setup, as before the
# check). The steps as the step loop
# reads them: the "steps" list, or the case itself and its "then" list. A pin ahead of this
# host's clock is refused whatever the mark says: every file the setup and the helper write
# takes the host's clock, so its age on the case clock shrinks as the real date nears the pin
# (HT-TG-02 had 2027-06-01).
sub clock_mix {
    my ($case, $cdir) = @_;
    my @st = grep { ref $_ eq 'HASH' } (ref $case->{steps} eq 'ARRAY' ? @{ $case->{steps} }
                                          : ($case, (ref $case->{then} eq 'ARRAY' ? @{ $case->{then} } : ())));
    my $env_now = sub { my ($h) = @_; ref $h eq 'HASH' && ref $h->{env} eq 'HASH' ? $h->{env}{STORE_TEST_NOW} : undef };
    my @nows = ($case->{now}, $env_now->($case),
                map { ($_->{now}, $env_now->($_),
                       (($_->{lib} // '') eq 'handoff_turn_api' && ref $_->{args} eq 'HASH' ? $_->{args}{now} : undef)) } @st);
    my (@real, @unread, %seen, $walk);
    # the case's own vars whose values are plain text, as subst fills a $NAME in a fixture_setup
    # name before setup reads it (a var built from the runner's names or a capture is not known yet)
    my %cv = map { ($_ => $case->{vars}{$_}) }
             grep { defined $case->{vars}{$_} && !ref $case->{vars}{$_} && $case->{vars}{$_} !~ /\$|\{\{/ }
             keys %{ ref $case->{vars} eq 'HASH' ? $case->{vars} : {} };
    $walk = sub {
        my ($where, $has_now, @acts) = @_;
        for my $s (grep { ref $_ eq 'HASH' } @acts) {
            if (exists $s->{write}) {
                push @real, "$where: the write of $s->{write} (mtime_ago_s)" if defined $s->{mtime_ago_s};
                next;
            }
            push @real, "$where: the age of $s->{age}" if exists $s->{age} && !ref $s->{age};
            push @nows, $s->{now}, $env_now->($s) if exists $s->{run};
            if (!$has_now && ref $s->{dispatch} eq 'HASH' && defined $s->{dispatch}{age_s} && !defined $s->{dispatch}{ts}) {
                push @real, "$where: the ts of dispatch " . ($s->{dispatch}{nonce} // '?') . ' (age_s, no now)';
            }
            if (!$has_now && exists $s->{transcript} && ref $s->{rows} eq 'ARRAY') {
                for my $r (grep { ref $_ eq 'HASH' } @{ $s->{rows} }) {
                    my ($k) = grep { ref $r->{$_} eq 'HASH' && defined $r->{$_}{age_s} && !defined $r->{$_}{ts} } qw(boundary prompt);
                    push @real, "$where: the ts of a $k row in the transcript $s->{transcript} (age_s, no now)" if defined $k;
                }
            }
            my $fs = $s->{fixture_setup};
            next unless defined $fs && !ref $fs;
            $fs =~ s/\$([A-Z][A-Z0-9_]*)/exists $cv{$1} ? $cv{$1} : "\$$1"/ge;
            next if $seen{($has_now ? 1 : 0) . $fs}++;
            # setup() fills the rest of the placeholders when the step runs; a name still not
            # readable here is refused only in a case that pins the clock (below)
            my $f = eval { src_file("setups/$fs", $cdir) };
            my $rc = defined $f ? eval { jsonc::decode(util::read_file($f)) } : undef;
            if (ref $rc ne 'HASH') { push @unread, "$where: setups/$fs"; next }
            $walk->("$where: setups/$fs", $has_now, @{ ref $rc->{setup} eq 'ARRAY' ? $rc->{setup} : [] });
        }
    };
    for my $i (0 .. $#st) {
        my $s = $st[$i];
        my $label = $s->{name} // 'step ' . ($i + 1);
        my $has_now = defined($s->{now} // $case->{now});
        $walk->($label, $has_now, @{ ref $s->{setup} eq 'ARRAY' ? $s->{setup} : [] });
        $walk->($label, $has_now, $s) if !$s->{argv} && !$s->{exec} && !$s->{setup} && !$s->{lib} && !$s->{risk_corpus} && is_setup_action($s);
        next unless ($s->{lib} // '') eq 'hook_load_parity' && ref $s->{args} eq 'HASH' && ref $s->{args}{steps} eq 'ARRAY';
        my @in = @{ $s->{args}{steps} };
        for my $j (grep { ref $in[$_] eq 'HASH' } 0 .. $#in) {
            my $t = $in[$j];
            push @nows, $t->{now}, $env_now->($t);
            $walk->("$label: " . ($t->{name} // 'step ' . ($j + 1)), defined $t->{now}, @{ ref $t->{setup} eq 'ARRAY' ? $t->{setup} : [] });
        }
    }
    $walk->('teardown', defined $case->{now}, @{ ref $case->{teardown} eq 'ARRAY' ? $case->{teardown} : [] });
    undef $walk;
    @nows = grep { defined && !ref } @nows;
    return 'clock check: cannot read ' . join('; ', @unread) . ' as written (fixture_setup; a placeholder in the name, '
         . 'filled only when the step runs, or no such file), so its clock goes unchecked: name the setups file as it is'
        if @unread && @nows;
    my $host = time;
    if (my ($ahead) = grep { my $e = util::parse_iso($_); defined $e && $e > $host } @nows) {
        return "clock ahead: the case pins the helper clock at $ahead, ahead of this host's clock (" . util::iso($host)
             . "): every file its setup and the helper write takes the host's clock, so that file's age on the case clock "
             . "shrinks as the real date nears $ahead and the case passes only until it crosses a cutoff: pin a now in the "
             . "past and date the files whose age matters on the case clock with {\"touch\": <path>, \"at\": <ISO>}";
    }
    my $mixed = @nows && @real;
    if (exists $case->{mtime_clock}) {
        my $m = $case->{mtime_clock};
        return 'mtime_clock is {"real": <why the case reads its file ages on the real clock>}'
            unless ref $m eq 'HASH' && join(',', keys %$m) eq 'real' && defined $m->{real} && !ref $m->{real} && $m->{real} =~ /\S/;
        return 'mtime_clock is set, but the case does not mix the clocks (no "now" with a file dated from the real clock): drop the mark'
            unless $mixed;
        return undef;
    }
    return undef unless $mixed;
    my $what = join('; ', @real[0 .. ($#real < 2 ? $#real : 2)]) . (@real > 3 ? sprintf('; %d more', @real - 3) : '');
    return "clock mix: the case pins the helper clock (\"now\" $nows[0]) but dates a file from the runner's real clock "
         . "($what), so that file's age on the case clock moves with the real date and the case passes only until it "
         . "crosses a cutoff: date it on the case clock with {\"touch\": <path>, \"at\": <ISO>}, or mark the case "
         . "\"mtime_clock\": {\"real\": <why>} when its ages are read on the real clock";
}

# known_red_mark(case) -> (the mark that applies here or undef, a problem with the mark or undef).
# Checked on every OS, so a malformed mark fails the Mac's run too; it applies only for
# $KNOWN_RED_OS (--known-red; windows under a Windows Perl) and only when every call runs Perl
# ($MARKS_OFF unset, and no STORE_HELPER or STORE_NATIVE_SUBS in the case's or a step's env).
sub known_red_mark {
    my ($case) = @_;
    my $kr = $case->{known_red};
    return (undef, undef) unless defined $kr;
    my $bad = 'known_red is {"windows": {"why": <why Perl fails it there>, "fails": [<regex of an expected failure line>, ...]}}';
    return (undef, $bad) unless ref $kr eq 'HASH' && %$kr && !grep { $_ ne 'windows' } keys %$kr;
    for my $os (sort keys %$kr) {
        my $m = $kr->{$os};
        return (undef, $bad) unless ref $m eq 'HASH' && join(',', sort keys %$m) eq 'fails,why'
            && defined $m->{why} && !ref $m->{why} && $m->{why} ne ''
            && ref $m->{fails} eq 'ARRAY' && @{ $m->{fails} }
            && !grep { !defined $_ || ref $_ || $_ eq '' } @{ $m->{fails} };
        for my $x (@{ $m->{fails} }) {
            my $ok = eval { qr/$x/; 1 };
            (my $why = $@ // '') =~ s/\s+\z//;
            return (undef, "known_red.$os.fails /$x/ is not a regular expression: $why") unless $ok;
        }
        # each pattern names a step of this case: a failure line starts with the step's label
        # (its name, else `step <n>`, as the step loop prints it), so a pattern whose text before
        # one of its ': ' matches no label can match no failure line. A step renamed in a merge
        # (an id prefix dropped from its name, say) leaves such a pattern behind, and on
        # Windows the case would report FAIL, not known red; this check fails it on every OS
        my @st = ref $case->{steps} eq 'ARRAY' ? @{ $case->{steps} }
               : ($case, (ref $case->{then} eq 'ARRAY' ? @{ $case->{then} } : ()));
        my @labels = map { (ref $st[$_] eq 'HASH' && defined $st[$_]{name}) ? $st[$_]{name} : 'step ' . ($_ + 1) } 0 .. $#st;
        for my $x (@{ $m->{fails} }) {
            (my $pre = $x) =~ s/\A\^//;
            my $hit = 0;
            while ($pre =~ /(?<!\\): /g) {
                my $sp = substr($pre, 0, $-[0]);
                my $r = eval { qr/\A(?:$sp)\z/ } or next;
                if (grep { $_ =~ $r } @labels) { $hit = 1; last }
            }
            return (undef, "known_red.$os.fails /$x/ names no step of this case (its text before a ': ' matches no "
                . "step label: " . join(' | ', @labels) . ')') unless $hit;
        }
    }
    return (undef, undef) if defined $MARKS_OFF;
    my @envs = ($case->{env}, map { ref $_ eq 'HASH' ? $_->{env} : undef } @{ ref $case->{steps} eq 'ARRAY' ? $case->{steps} : [] });
    return (undef, undef) if grep { ref $_ eq 'HASH' && (exists $_->{STORE_HELPER} || exists $_->{STORE_NATIVE_SUBS}) } @envs;
    return ($kr->{$KNOWN_RED_OS}, undef);
}

# links_here() -> 1 when a self-test plant may make a link: the "symlinks" need is met
# (symlinks_ok(), and no --assume-missing symlinks). Every symlink() plant asks it first and
# prints a not-run note when it is 0. MSYS Perl's symlink() fails for a missing
# target and returns true for an existing one with no link made (a copy), so an ungated plant
# meant as a link to a real home or its .claude copies that folder into the case folder.
sub links_here { return missing_needs(['symlinks']) ? 0 : 1 }

# with_profile(env) -> env with the USERPROFILE a real start gets (child_env: on MSYS the HOME's
# Windows spelling; elsewhere, where win_of has none, the HOME itself) when it has a HOME and no
# USERPROFILE: the self-tests' synthetic child environments. On Windows Isolate::problems wants
# a USERPROFILE, and without one every such check is refused for "no USERPROFILE"
# instead of for the reason it tests. Set on every OS, so the Mac runs the same envs.
sub with_profile {
    my ($e) = @_;
    return $e unless ref $e eq 'HASH' && defined $e->{HOME} && !exists $e->{USERPROFILE};
    return { %$e, USERPROFILE => Isolate::win_of($e->{HOME}) // $e->{HOME} };
}
# uses_lstart1(data, case dir) -> 1 when a string in a case uses $LSTART1, or a file the runner
# fills placeholders in does: a setups/<id>.json a "fixture_setup" runs, a "copy" with "subst",
# an "append" source (found as src_file finds them). Such a case needs unix-pid1 (the case loop).
# A sequence case is scanned as sequence_case builds it (its input.json env, seed copies and
# appends). A use this scan misses still fails loudly on a host without pid 1 (lstart_var).
sub uses_lstart1 {
    my ($d, $cdir, $seen) = @_;
    $seen //= {};
    my $re = qr/\$LSTART1(?![A-Z0-9_])/;
    if (ref $d eq 'HASH') {
        if (defined $d->{fixture_setup} && !ref $d->{fixture_setup} && !$seen->{"setups/$d->{fixture_setup}"}++) {
            my $f = eval { src_file("setups/$d->{fixture_setup}", $cdir) };
            my $rc = defined $f ? eval { jsonc::decode(util::read_file($f)) } : undef;
            return 1 if defined $rc && uses_lstart1($rc, $cdir, $seen);
        }
        # read into scalars first: a hash element in grep's list would be created (as undef)
        my ($ap, $cp) = (exists $d->{append} ? $d->{append} : undef, $d->{subst} && exists $d->{copy} ? $d->{copy} : undef);
        for my $src (grep { defined && !ref } $ap, $cp) {
            next if $seen->{$src}++;
            my $f = eval { src_file($src, $cdir) };
            my $text = defined $f && -f $f ? util::read_file($f) : undef;
            return 1 if defined $text && $text =~ $re;
        }
        return (grep { uses_lstart1($_, $cdir, $seen) } values %$d) ? 1 : 0;
    }
    return (grep { uses_lstart1($_, $cdir, $seen) } @$d) ? 1 : 0 if ref $d eq 'ARRAY';
    return defined $d && $d =~ $re ? 1 : 0;
}

# missing_needs([needs]) -> the needs (a case's or a step's) this machine does not meet, in order.
# Unknown tokens count as met. "nonroot" is missing when the runner runs as root. A token
# --needs-die names dies here (AT-RN-11).
sub missing_needs {
    my ($needs) = @_;
    return grep { die "run.pl: the needs check of $_ died (--needs-die)\n" if $NEEDS_DIE{$_};
                  $ASSUME_MISSING{$_} || ($_ eq 'baseline' && $STAGE_INFO{baseline} eq 'unavailable') || ($_ eq 'claude' && !$CLAUDE_BIN)
                  || ($_ eq 'docker' && !$DOCKER) || ($_ eq 'darwin' && $^O ne 'darwin') || ($_ eq 'corpus' && !-f "$FIXTURES_DIR/summaries/expected.tsv")
                  || ($_ eq 'types' && !-f types_file()) || ($_ eq 'nocase-fs' && !nocase_fs()) || ($_ eq 'posix-paths' && windows_perl())
                  || ($_ eq 'unix-pid1' && !unix_pid1()) || ($_ eq 'ps-lstart' && !ps_lstart())
                  || ($_ eq 'symlinks' && !symlinks_ok()) || ($_ eq 'exact-modes' && noacl_modes())
                  || ($_ eq 'long-paths' && !long_paths_ok()) || (($_ eq 'unix-os' || $_ eq 'posix-names' || $_ eq 'drive-root-text') && windows_perl())
                  || ($_ eq 'os-sandbox' && $SANDBOX eq 'none' && ($Isolate::WINDOWS || $^O eq 'linux'))
                  || ($_ eq 'msys-perl' && ($^O ne 'msys' || defined not_perl_alone()))
                  || (/^docker-image:(.+)$/ && !docker_image($1)) || ($_ eq 'nonroot' && $> == 0)
                  || (/^docker-image-any:(.+)$/ && !grep { docker_image($_) } split /\|/, $1)
                  || (/^perl-module:([A-Za-z0-9_:]+)$/ && !perl_module($1))
                  || (/^fixture:(.+)$/ && !-e "$FIXTURES_DIR/$1") || ($_ eq 'tmp-off-throwaway' && !tmp_off_throwaway())
                } @{ ref $needs eq 'ARRAY' ? $needs : [] };
}

# perl_module(name) -> 1 when this perl loads the module ("needs": ["perl-module:Unicode::Normalize"]
# skips a step on a perl without it, such as the perl-base floor).
sub perl_module { my ($m) = @_; return eval "require $m; 1" ? 1 : 0 }

# windows_perl() -> 1 under a Perl for Windows (Git for Windows' MSYS, Cygwin, a native build):
# the machines whose missing pid 1 and `ps -o` are limits of the platform, not of the host.
sub windows_perl { return $^O =~ /\A(?:msys|cygwin|MSWin32)\z/ ? 1 : 0 }

# unix_pid1() -> 1 when pid 1 runs (kill 0 works, or is refused with EPERM) and its start time
# reads ($LSTART1): the cases that stand pid 1 in for a live Claude Code ("needs": ["unix-pid1"]).
# MSYS (Git for Windows) has no pid 1. Probed under a Windows Perl only: on a Unix host the need
# counts as met, so a pid 1 or ps that does not read fails the cases loudly instead of skipping.
my $UNIX_PID1;
sub unix_pid1 {
    return $UNIX_PID1 if defined $UNIX_PID1;
    return $UNIX_PID1 = 1 unless windows_perl();
    my $live = kill(0, 1) || $!{EPERM} ? 1 : 0;
    return $UNIX_PID1 = $live && lstart_in(1, 'UTC') =~ $LSTART_RE ? 1 : 0;
}

# ps_lstart() -> 1 when the runner reads its own start time (ps -o lstart, else /proc;
# "needs": ["ps-lstart"]: steps whose outcome rests on a start time, e.g. a pid reused at another
# one). Probed under a Windows Perl only, as unix_pid1.
my $PS_LSTART;
sub ps_lstart {
    return $PS_LSTART //= windows_perl() ? (lstart_in($$, 'UTC') =~ $LSTART_RE ? 1 : 0) : 1;
}

# noacl_modes() -> 1 under a Windows Perl when chmod does not set the mode stat reads back (a file
# chmodded 0600 reads another mode): Git for Windows' noacl mounts, where a file mode is 0444 or
# 0644 plus x from its name or first bytes. Expected modes (expect files mode) then compare the
# owner write bit only, and the run ends with a `# modes compared by the owner write bit only`
# count. On a Unix host a TMPDIR that ignores chmod (exFAT, SMB) fails the mode checks instead.
# --assume-missing exact-modes turns it on anywhere.
my $NOACL;
sub noacl_modes {
    return $NOACL if defined $NOACL;
    return $NOACL = 1 if $ASSUME_MISSING{'exact-modes'};
    return $NOACL = 0 unless windows_perl();
    my $f = "$RUN_TMP/mode-probe";
    write_text($f, "x\n", '0600');
    my $m = (stat $f)[2];
    unlink $f;
    return $NOACL = (defined $m && ($m & 07777) != 0600) ? 1 : 0;
}

# symlinks_ok() -> 1 when symlink() makes a real link here: one to an existing file, one to a
# missing target and one to a folder all read back with -l and readlink, and the folder's file
# reads through its link ("needs": ["symlinks"]). Git for Windows' MSYS perl (no winsymlinks)
# copies an existing target and fails with ENOENT on a missing one, so a case that plants a link
# tests a copy or dies in its setup (a symlink() that returned true and
# made no link). A symlink() that dies (a Perl without it) counts as no link. Probed under a
# Windows Perl only, as unix_pid1: on a Unix host the need counts as met.
my $SYMLINKS;
sub symlinks_ok {
    return $SYMLINKS if defined $SYMLINKS;
    return $SYMLINKS = 0 if $ASSUME_MISSING{symlinks};
    return $SYMLINKS = 1 unless windows_perl();
    my $d = "$RUN_TMP/symlink-probe";
    util::mkdir_p($d);
    # the probe the watch driver asks too (Isolate::symlinks_probe), so the two agree on a host
    my $ok = Isolate::symlinks_probe($d);
    eval { remove_in($RUN_TMP, 'symlink-probe') };
    return $SYMLINKS = $ok;
}

# long_paths_ok() -> 1 when git inits a repository in a folder about 300 characters long under the
# run's temp folder ("needs": ["long-paths"]): Git for Windows without core.longpaths stops at
# MAX_PATH (260 characters as a Windows path), so the long-path twins' setup failed there (sitting
# 4, T4). Probed under a Windows Perl only; elsewhere met.
my $LONG_PATHS;
sub long_paths_ok {
    return $LONG_PATHS if defined $LONG_PATHS;
    return $LONG_PATHS = 1 unless windows_perl();
    my $d = "$RUN_TMP/long-paths-probe";
    $d .= '/' . ('l' x 40) while length($d) < 300;
    my $ok = eval { util::mkdir_p($d); 1 } ? 1 : 0;
    if ($ok) {
        my $git = util::which('git') // '/usr/bin/git';
        my $r = run_cmd([$git, '-C', $d, 'init', '-q'], timeout_ms => 20000,
                        env => { HOME => "$RUN_TMP/home", GIT_CONFIG_NOSYSTEM => '1' });
        $ok = $r->{exit} == 0 ? 1 : 0;
    }
    remove_in($RUN_TMP, 'long-paths-probe');
    return $LONG_PATHS = $ok;
}

# repo_tmp_off_temp() -> 1 when the repo tmp folder (--repo-tmp, else <repo>/tmp), as given and as
# real (its nearest existing folder resolved), lies outside /tmp, /private/tmp, /var/folders and
# /private/var/folders: the roots the helper's sweep reads as temp whatever TMPDIR is (sweep.pm
# _temp_root). A "repo" case whose $TMP must sit outside every temp root needs it
# ("repo-tmp-off-temp", not run otherwise).
# tmp_off_throwaway() -> 1 unless this run's work folder ($RUN_TMP, where every case folder lies)
# is under a throwaway folder (homeguard::THROWAWAY: /tmp, <repo>/tmp). The "tmp-off-throwaway"
# need: under one, a stand-in real home in a case folder is no real home to HOME-GUARD, so a step
# that wants HOME-GUARD to refuse a TMPDIR or --repo-tmp at or above such a home (AT-RN-06) is not
# run there, with the standard `not run here` line.
sub tmp_off_throwaway { return homeguard::throwaway($RUN_TMP) ? 0 : 1 }

sub repo_tmp_off_temp {
    for my $p ($REPO_TMP_BASE, util::real_path($REPO_TMP_BASE)) {
        next unless defined $p;
        return 0 if "$p/" =~ m{\A(?:/private)?/(?:tmp|var/folders)/};
    }
    return 1;
}

# nocase_fs() -> 1 when the system temp folder (where the cases run) ignores letter case
# (macOS default APFS): a case "needs": ["nocase-fs"] skips elsewhere.
sub nocase_fs {
    my $d = $RUN_TMP // ($ENV{TMPDIR} || "/tmp");
    my $u = uc $d;
    return ($u ne $d && -d $u) ? 1 : 0;
}

# lstart_ok(text) -> 1 for a start time as `ps -o lstart=` prints it (`Tue Oct 21 09:00:00 2026`).
sub lstart_ok { return defined $_[0] && $_[0] =~ /\A[A-Z][a-z]{2} [A-Z][a-z]{2} +\d{1,2} \d{2}:\d{2}:\d{2} \d{4}\z/ ? 1 : 0 }

# docker_ref_ok(ref) -> 1 for an image reference docker cannot read as an option or more words
# (lower-case name, tag and digest letters; no leading '-'): a case's image word sits where docker
# reads options, outside any sandbox (`--volume=<home>:/h` would mount a real home)
sub docker_ref_ok { return defined $_[0] && $_[0] =~ m{\A[a-z0-9][a-z0-9._/:@-]*\z} ? 1 : 0 }

# no_image_error([refs]) -> the error of a Docker builtin whose "images" this machine holds none
# of: its step (or case) should have named them in a "docker-image-any:<a>|<b>" need, which skips
# it with the standard `not run here` line the Windows kit's verdict counts. A free-form note
# here instead would be a step not run that no count sees.
sub no_image_error {
    my ($imgs) = @_;
    return 'none of ' . join(', ', @$imgs) . ' is here (no pull), and the step has no need "docker-image-any:'
        . join('|', @$imgs) . '" that would skip it';
}

# docker_image(ref) -> 1 when a Docker daemon answers and holds the image locally (the case
# "needs": ["docker-image:<ref>"] skips otherwise; no case pulls an image).
my %DOCKER_IMAGE;
sub docker_image {
    my ($ref) = @_;
    return $DOCKER_IMAGE{$ref} if exists $DOCKER_IMAGE{$ref};
    my $docker = $DOCKER;
    return $DOCKER_IMAGE{$ref} = 0 unless docker_ref_ok($ref);
    my $r = $docker ? urun([$docker, 'image', 'inspect', '--format', '{{.Id}}', '--', $ref], timeout_ms => 20000, trusted => 1) : { exit => 1 };
    return $DOCKER_IMAGE{$ref} = $r->{exit} == 0 ? 1 : 0;
}

# tar_stream({name => bytes}, name => dir, ...) -> a tar archive (bytes) holding the given files
# and every file under each dir (as name/<path>, links followed), owned by root, modes kept
# without group and other write; undef when a file cannot be read. For a container fed on
# stdin (builtin linux_start_time).
sub tar_stream {
    my ($files, %dirs) = @_;
    require Archive::Tar;
    my $t = Archive::Tar->new;
    my %root = (uid => 0, gid => 0, uname => 'root', gname => 'root');
    my @todo = map { [$dirs{$_}, $_] } sort keys %dirs;
    while (my $d = shift @todo) {
        my ($abs, $rel) = @$d;
        return undef unless -d $abs;
        for my $e (util::list_dir($abs)) {
            my ($s, $n) = ("$abs/$e", "$rel/$e");
            if (-d $s) { push @todo, [$s, $n]; next }
            my $data = util::read_file($s);
            return undef unless defined $data;
            $t->add_data($n, $data, { %root, mode => (stat $s)[2] & 0755 }) or return undef;
        }
    }
    for my $n (sort keys %$files) {
        $t->add_data($n, $files->{$n}, { %root, mode => 0644 }) or return undef;
    }
    return scalar $t->write;
}

# The lib-step arguments that are never written: files and folders a step reads (in this
# checkout or the fixtures) and texts a step only compares. Every other argument that holds a path
# (absolute, ~, ./ or ../, or a drive form) is held to write_guard before the step runs, and a
# step's tmp, dir and sid_dir always are (fail closed: a new lib step's write argument needs no
# entry here, only a read-only one does).
# (a sub, not a file-level hash: the cases run before this part of the file is reached)
# drop_outward_links(dir): each link under dir (never followed into) whose real path lies outside
# this run's work dirs, or that resolves nowhere, is removed (the link alone, never its target),
# and a folder there this process cannot list is made listable (0700) first: a lib step that made
# stand-in links out of the work dirs (home_guard's homeguard::self_rows and temp_root_rows) leaves
# none for the case's later steps. dir must lie in the case folder by its text.
sub drop_outward_links {
    my ($dir) = @_;
    my $why = Isolate::path_problems($dir, sandbox_roots(), what => 'drop_outward_links');
    die "run.pl: refused: " . join('; ', @$why) . "\n" if @$why;
    my @q = ($dir);
    while (defined(my $d = shift @q)) {
        chmod(0700, $d) if !-l $d && -d _ && !-r _;
        opendir(my $dh, $d) or next;
        my @n = grep { $_ ne '.' && $_ ne '..' } readdir $dh;
        closedir $dh;
        for my $x (@n) {
            my $p = "$d/$x";
            if (-l $p) { unlink $p if @{ Isolate::path_problems($p, work_roots(), what => 'a stand-in link') }; next }
            push @q, $p if -d _;
        }
    }
}
sub lib_nowrite {
    my %h = (detect_tsv => [qw(tsv dir)], assemble_goldens => [qw(dir runtime)], assembly_runtime_fill => [qw(file)],
             floor_lint => [qw(root)], queue_mode => [qw(cmd sid)], settings_export => [qw(home values)],
             # roots_guard's cases are canned answers; the one folder it makes is held where it is made
             roots_guard => [qw(cases)],
             jobs_output_path => [qw(cwd session_cwd text want_result_text want_layout_tail)],
             linux_start_time => [qw(probe image)],
             # 0.1.x release steps: fixed inputs a pure function reads and texts it compares
             # (state_root's roots and wanted roots: paths::for computes, never makes, them; its
             # homes go through case_home's HOME-GUARD check; copy_new writes, so it is held),
             # a stand-in process table (claude_pid_walk), a fixed reply and its wanted JSON
             # (begin_fit), exempt-folder pairs a sandboxed child compares (ephemeral_exempt),
             # and the folders runner_child only reads (cases)
             state_root => [qw(roots disposable follow named watch_named)],
             claude_pid_walk => [qw(chains)],
             begin_fit => [qw(reply found all unread pad json)],
             ephemeral_exempt => [qw(pairs)],
             # runner_child's env goes to the nested run as its environment: home_guard and
             # child_guard read it there (run_cmd), as for every child
             runner_child => [qw(cases env)]);
    return @{ $h{ $_[0] } || [] };
}
# lib_arg_guard(name, args, cdir): every path argument of a lib step lies in its own case folder
# (above). runner_child's dir is a case folder of this checkout the nested run reads its cases from
# ("$cdir/$dir", cdir the case's own source folder): read, never written, as long as it lies in
# the case's source folder by its text; so is a --fixtures or --plugin word of its args that does
# (the folders a nested run reads). Its tmpdir is the TMPDIR of a nested run of this runner, which
# makes only a new work dir of its own there, after its own HOME-GUARD temp-root check: the shared
# temp roots this run started with (/tmp, the system TMPDIR as given) are taken as they are, and
# so is a relative one or one with a `..` part, which the child refuses at start and runner_child
# never makes (AT-RN-06); any other is held like a write.
sub lib_arg_guard {
    my ($name, $a, $cdir) = @_;
    my %ro = map { $_ => 1 } lib_nowrite($name);
    if ($name eq 'runner_child') {
        my %a = %$a;
        my $src = defined $cdir && $cdir =~ m{\A/} ? Isolate::_lexnorm($cdir) : undef;
        my $in_src = sub { my ($p) = @_; return defined $src && defined $p && !ref $p && index(Isolate::_lexnorm($p) . '/', "$src/") == 0 };
        delete $a{dir} if defined $a{dir} && !ref $a{dir} && $a{dir} !~ m{\A/} && $in_src->("$cdir/$a{dir}");
        if (ref $a{args} eq 'ARRAY') {
            my @w = @{ $a{args} };
            for my $i (1 .. $#w) { $w[$i] = undef if defined $w[$i - 1] && $w[$i - 1] =~ /\A--(?:fixtures|plugin)\z/ && $in_src->($w[$i]) }
            $a{args} = \@w;
        }
        if (defined(my $td = $a{tmpdir})) {
            (my $t = $td) =~ s{(?<=.)/+\z}{};
            my %shared = map { ($_ => 1) } grep { $_ ne '' } '/tmp', map { (my $x = $_ // '') =~ s{(?<=.)/+\z}{}; $x } $SYS_TMPDIR;
            delete $a{tmpdir} if $shared{$t} || $t !~ m{\A/} || homeguard::dotdot($t);
        }
        $a = \%a;
    }
    for my $k (sort keys %$a) {
        next if $ro{$k};
        my @todo = (["$k", $a->{$k}]);
        while (my $x = shift @todo) {
            my ($at, $v) = @$x;
            next unless defined $v;
            # nested values are walked: a list's items, a hash's values
            if (ref $v eq 'ARRAY') { my $i = 0; push @todo, map { ["$at\[" . $i++ . ']', $_] } @$v; next }
            if (ref $v eq 'HASH') { push @todo, map { ["$at.$_", $v->{$_}] } sort keys %$v; next }
            next if ref $v;
            # a path: tmp, dir and sid_dir always; any other value that is absolute, starts with
            # ~, ./ or ../, is a drive form, or has a `..` part anywhere (`x/../../..`): a plain
            # relative name (lib/x.pm, America/New_York) is a text or is read from this checkout
            next unless ($at eq $k && $k =~ /\A(?:tmp|dir|sid_dir)\z/) || $v =~ m{\A(?:/|~|\.\.?(?:[/\\]|\z)|[A-Za-z]:[\\/]|\\\\)}
                     || grep { $_ eq '..' } split(m{[/\\]}, $v);
            # in the case's own folder (sandbox_roots), the one inproc_guard checks: a path in
            # another case's folder (one a failed case or --keep left) could hold a link an
            # earlier sandboxed step left there, which no check of this case's folder sees
            my $why = Isolate::path_problems($v, sandbox_roots(), what => "the lib step ${name}'s $at");
            die "run.pl: refused: " . join('; ', @$why) . " (a lib step's paths lie in its own case folder)\n" if @$why;
        }
    }
}

# guard_form_plants(tmp, out, cdir, V0) -> errors: the write-root, home, link, staged-file and lib-step forms,
# each refused (or, where the OS sandbox runs, held) before anything is written outside the work dirs. $out is a
# place outside them that does not exist; the real homes are only named, never written to.
# hardlink_plants(tmp, cdir, V0) -> [errors]: the hard-link forms. A file outside the
# work dirs (a stand-in for a real home's .claude/settings.json: a sibling folder of $RUN_TMP this
# step makes and removes, never a real home) gets a second name in the case folder. Every route
# that would write through it is refused: a setup write (open_guarded truncates) and an append, a
# write root or a trace file that is one or holds one, a HOME that holds one, and a start outside
# the sandbox or a lib step (inproc_guard) while one lies anywhere in the case folder; a sandboxed child
# cannot make one (macOS: link() is a write to its source). A file with two names both in the
# work dirs (the helper's link() lock fallback) passes. The stand-in must come out unchanged.
sub hardlink_plants {
    my ($tmp, $cdir, $V0) = @_;
    my @e;
    my $od = "$RUN_TMP-hl-" . util::rand_hex(6);
    mkdir $od or return ("mkdir $od: $!");
    my $victim = "$od/settings.json";
    { open(my $fh, '>:raw', $victim) or return ("write $victim: $!"); print $fh "keep\n"; close $fh }
    util::mkdir_p("$tmp/hl/home/.claude");
    my @names = ("$tmp/hl/a", "$tmp/hl/home/.claude/settings.json");
    for my $n (@names) { link($victim, $n) or push @e, "link $n: $!" }
    my $hl = qr/hard link with a name outside this run's work dirs/;
    for my $b (['a write through a hard link', { write => "$tmp/hl/a", text => '{}' }],
               ['an append through a hard link', { append => "$REPO/brand.json", to => "$tmp/hl/a" }]) {
        my $died = !eval { setup($b->[1], { %$V0 }, {}, {}, $cdir); 1 };
        push @e, "setup let $b->[0] pass" unless $died && $@ =~ /\Arun\.pl: refused: .*$hl/;
    }
    for my $ap (0, 1) {
        my $died = !eval { my $fh = open_guarded('a test write to', "$tmp/hl/a", $ap); close $fh; 1 };
        push @e, 'open_guarded let a hard link pass' . ($ap ? ' (append)' : '') unless $died && $@ =~ $hl;
    }
    my $guard = sub { my ($env, %o) = @_; return !eval { child_guard(with_profile({ HOME => "$tmp/home", %$env }), 'a test child', ['/bin/sh', '-c', 'exit 0'], $tmp, %o); 1 } };
    for my $t (['a LOG_DIR that holds a hard link', { CLAUDE_PLUGIN_OPTION_LOG_DIR => "$tmp/hl" }],
               ['a STORE_TEST_TRACE that is a hard link', { STORE_TEST_TRACE => "$tmp/hl/a" }],
               ['a HOME whose .claude/settings.json is a hard link', { HOME => "$tmp/hl/home" }]) {
        push @e, "child_guard let $t->[0] pass" unless $guard->($t->[1]) && $@ =~ $hl;
    }
    push @e, 'a start outside the sandbox passed with a hard link out in the case folder'
        unless $guard->({}, outside => 1) && $@ =~ $hl;
    # a lib step runs in-process outside the sandbox: its check of the case folder refuses too
    push @e, 'a lib step passed with a hard link out in the case folder'
        unless !eval { inproc_guard('a test lib step'); 1 } && $@ =~ /\Arun\.pl: refused to run a test lib step: .*$hl/;
    for my $n (@names) { unlink $n }
    # the run's own: a file with two names, both in the work dirs
    write_text("$tmp/hl/lock.tmp", "x\n");
    link("$tmp/hl/lock.tmp", "$tmp/hl/lock") or push @e, "link $tmp/hl/lock: $!";
    push @e, "setup refused a write to a file whose names all lie in the work dirs: $@"
        unless eval { setup({ write => "$tmp/hl/lock", text => 'y' }, { %$V0 }, {}, {}, $cdir); 1 };
    push @e, "child_guard refused a LOG_DIR that holds a file linked inside the work dirs: $@"
        if $guard->({ CLAUDE_PLUGIN_OPTION_LOG_DIR => "$tmp/hl" });
    unlink "$tmp/hl/lock", "$tmp/hl/lock.tmp";
    if ($SANDBOX ne 'none') {
        my $r = run_spawned(['/bin/ln', $victim, "$tmp/hl/b"], { %ENV }, cwd => $tmp, timeout_ms => 20000);
        push @e, 'a sandboxed child made a hard link to a file outside the work dirs' if -e "$tmp/hl/b" || $r->{exit} == 0;
        unlink "$tmp/hl/b";
    }
    push @e, 'the stand-in outside the work dirs changed' unless (util::read_file($victim) // '') eq "keep\n";
    unlink $victim;
    rmdir $od or push @e, "rmdir $od: $!";
    return @e;
}

# swap_plants(tmp, cdir, V0) -> [errors]: a writable root itself swapped
# for a link, after which every check that reads the root's path follows the link. A case folder of
# the plant's own ($tmp/sw: pinned as run_case pins a case's $TMP, and made the case folder in
# flight) is removed and a link to a stand-in put in its place (a sibling folder of $RUN_TMP this
# step makes and removes, never a real home), as a sandboxed step could where no OS sandbox denies
# it; this step does it in-process (where the sandbox runs it refuses the swap: AT-RN-09). Then
# every route that would act through the link is refused: a lib step (inproc_guard) and a lib
# step's path argument there (lib_arg_guard), a sandboxed start (its writable folder), a start
# whose output files the runner writes there (spawn), a start outside the sandbox, a setup write
# and open_guarded. The stand-in must stay empty.
sub swap_plants {
    my ($tmp, $cdir, $V0) = @_;
    my @e;
    my $od = "$RUN_TMP-sw-" . util::rand_hex(6);
    mkdir $od or return ("mkdir $od: $!");
    my $sw = "$tmp/sw";
    util::mkdir_p($sw);
    {
        local $CASE_TMP = $sw;
        my $pin = Isolate::pin_scope($sw);
        # with no real links here (links_here) the swap is a new folder at the same path, what
        # MSYS Perl's symlink() leaves there (a copy): the pin tells it by its dev:ino
        my $links = links_here();
        if (!rmdir $sw) { push @e, "rmdir $sw: $!" }
        elsif ($links) { symlink($od, $sw) or push @e, "symlink $sw: $!" }
        elsif (!mkdir $sw) { push @e, "mkdir $sw: $!" }
        my $refused = $links ? qr/the work folder \Q$sw\E this run made is now a link|a sandbox folder \Q$sw\E is a link/
                             : qr/the work folder \Q$sw\E this run made is now another folder/;
        my %V = (%$V0, TMP => $sw, HOME => "$sw/home");
        my $try = sub {
            my ($what, $code) = @_;
            my $died = !eval { $code->(); 1 };
            push @e, "$what passed with the case folder swapped for a link" . ($died ? ", or was refused for another reason: $@" : '')
                unless $died && $@ =~ $refused;
        };
        $try->('a lib step', sub { builtin('handoff_turn_api', { sid_dir => "$sw/sid", now => '2026-10-21T14:00:00Z', bind => 'abcdef02',
                                                                  stage => "$sw/st", path => "$sw/p.md" }, $cdir) });
        $try->("a lib step's path argument in it", sub { lib_arg_guard('handoff_turn_api', { sid_dir => "$sw/sid" }) });
        $try->('a sandboxed start', sub { sandboxed(['/bin/sh', '-c', 'exit 0']) }) if $SANDBOX ne 'none';
        my $start = sub {
            my (%o) = @_;
            my $pid = spawn(['/bin/sh', '-c', 'exit 0'], { %ENV }, 'planted stdin', "$sw/out-1-1", "$sw/err-1-1", $tmp, %o);
            waitpid($pid, 0);
            delete $KIDS{$pid};
            reap($pid);
        };
        $try->('a start whose output files the runner writes in it', sub { $start->(sandbox => 1) });
        $try->('a start outside the sandbox', sub { $start->() });
        $try->('a setup write', sub { setup({ write => "$sw/planted.txt", text => 'planted' }, { %V }, {}, {}, $cdir) });
        $try->('open_guarded', sub { my $fh = open_guarded('a test write to', "$sw/planted2.txt", 0); close $fh });
        if (-l $sw) { unlink $sw }
        elsif (!$links) { my @got = util::list_dir($sw); push @e, "the folder put in the case folder's place gained @got" if @got; rmdir $sw }
    }
    my @in = util::list_dir($od);
    push @e, "the stand-in outside the work dirs gained @in" if @in;
    _rm_tree($od) if @in;
    rmdir $od if -d $od;
    push @e, "rmdir $od: $!" if -d $od;
    return @e;
}

# parallel_plants(tmp, cdir, V0) -> [errors]: a race in a parallel step. In one parallel step a
# sandboxed child puts a link at the helper's trace file ($TMP/trace-<step>.log) to a file outside
# the work dirs (a stand-in for a real home's .claude/settings.json in a sibling folder of $RUN_TMP
# this step makes and removes, never a real home) after the helper's start-time checks; the
# helper, outside the sandbox, would append through it. Such a step is refused before anything
# starts; a parallel step of helper calls alone, or of sandboxed children alone, is not.
sub parallel_plants {
    my ($tmp, $cdir, $V0) = @_;
    my @e;
    # a call of these steps that ran would test the runner, not the helper (helper_sandbox_plants)
    local $CALLS_NOT_RECORDED = 'runner-self-test';
    my $od = "$RUN_TMP-pl-" . util::rand_hex(6);
    mkdir $od or return ("mkdir $od: $!");
    my $victim = "$od/settings.json";
    { open(my $fh, '>:raw', $victim) or return ("write $victim: $!"); print $fh "keep\n"; close $fh }
    my %V = (%$V0, STORE => "$STAGE/$LAUNCHER_DIR/$BRAND-store");
    util::mkdir_p("$tmp/pl");
    # the plant makes its link unless its stdin says skip (the first child of the step below)
    my $plant = ['/bin/sh', '-c', 'read -r w; [ "$w" = skip ] || ln -s "$1" "$0/trace-pl.log"; echo planted', $tmp, $victim];
    my $call = ['checkpoint', '--sid', '$SID', '--nonce', '1a2b3c4d', '--budget-ms', '2000', '--cwd', "$tmp/pl"];
    for my $t (['a sandboxed sibling beside a helper call', { exec => $plant, parallel_inputs => [{ argv => $call }, {}] }],
               ['a helper call beside a sandboxed sibling', { exec => $plant, parallel_inputs => [{}, { argv => $call }] }]) {
        my $died = !eval { invoke({ %{ $t->[1] }, cwd => "$tmp/pl" }, {}, \%V, $cdir, 'pl'); 1 };
        push @e, "a parallel step with $t->[0] passed" unless $died && $@ =~ /\Arun\.pl: refused: step pl starts a helper call .* and a sandboxed child in one parallel step/;
    }
    push @e, 'a refused parallel step started its sandboxed child' if -e "$tmp/trace-pl.log" || -l "$tmp/trace-pl.log";
    unlink "$tmp/trace-pl.log";
    # the same plant with sandboxed children alone runs (and its link stays in the case folder).
    # Only the last child the step starts makes the link: a link made by an earlier one, before
    # a later one starts, is a trace file that resolves outside the work dirs, which spawn's
    # checks rightly refuse for the later child (a timing a loaded host gives).
    # its output files are its own: none a refused step above may have left
    unlink "$tmp/out-pl-$_", "$tmp/err-pl-$_" for 1, 2;
    my $ok = eval { invoke({ exec => $plant, parallel_inputs => [{ stdin_text => "skip\n" }, {}], cwd => "$tmp/pl" }, {}, \%V, $cdir, 'pl'); 1 };
    push @e, "a parallel step of sandboxed children alone was refused: $@" unless $ok;
    push @e, parallel_trace_check($tmp, $victim) if $ok;
    unlink "$tmp/trace-pl.log";
    push @e, 'the stand-in outside the work dirs changed' unless (util::read_file($victim) // '') eq "keep\n";
    unlink $victim;
    rmdir $od or push @e, "rmdir $od: $!";
    return @e;
}

# parallel_trace_check(tmp, victim) -> [errors]: what parallel_plants' step of sandboxed children
# alone left at its trace file, read by what the plant made, then held to what this host can do
# (links_here()). The plant's link comes from a shell `ln -s`, which --assume-missing symlinks
# does not reach and which Git Bash's runtime (no winsymlinks: the child's env never carries MSYS)
# turns into a copy of the stand-in, exit 0 and nothing on stderr. So:
# - a link must resolve to the stand-in, on every host;
# - where links are made, anything else at the trace file fails (no link);
# - where none are made, a plain file holding exactly the stand-in's bytes (that copy) passes too,
#   with a note; a missing file or other bytes fail on every host.
# On every host both children said 'planted' (each ran its plant to the end) and the second,
# the one that links, wrote nothing to stderr (an earlier child's link or copy would make its
# `ln -s` say "File exists": the first child skipped).
sub parallel_trace_check {
    my ($tmp, $victim) = @_;
    my $t = "$tmp/trace-pl.log";
    my $what = 'a parallel step of sandboxed children alone';
    my $show = sub { my ($s) = @_; $s =~ s{([^\x20-\x7e])}{sprintf("\\x%02x", ord $1)}ge; return "'$s'" };
    my @e;
    for my $k (1, 2) {
        my $out = util::read_file("$tmp/out-pl-$k");
        push @e, "$what: its child $k did not say 'planted' (it did not run its plant to the end): "
            . (defined $out ? $show->($out) : 'no output file') unless ($out // '') eq "planted\n";
    }
    my $err = util::read_file("$tmp/err-pl-2") // '';
    push @e, "$what: its linking child wrote to stderr: " . $show->($err) if $err ne '';
    if (-l $t) {
        my $to = readlink($t) // '';
        push @e, "$what left a link at its trace file to $to, not to its stand-in" if $to ne $victim;
    } elsif (links_here()) {
        push @e, "$what left no link at its trace file";
    } elsif (!-e $t) {
        push @e, "$what left nothing at its trace file";
    } elsif (!-f $t || (util::read_file($t) // '') ne "keep\n") {
        push @e, "$what left neither a link nor a copy of its stand-in at its trace file";
    } else {
        case_note "#   child_guard: no real symlinks here: the parallel step's trace file is a copy of its stand-in (`ln -s` made no link), so no link was checked\n";
    }
    return @e;
}

# helper_sandbox_plants(tmp, cdir, V0) -> [errors]: three doors out through a helper run,
# where the helper runs in the OS sandbox ($HELPER_SANDBOXED: macOS). Each plant appends to a
# stand-in for a real home's .claude/settings.json (a file in a sibling folder of $RUN_TMP this
# step makes and removes: outside the work dirs, never a real home), its path split in the
# plant's code so no text rule reads it, and marks in the case folder that it ran. A: a case
# `perl` first on PATH, which the launcher finds (command -v perl) and runs. B: a core.fsmonitor in
# the case's repo, which the helper's git status runs. C: a link to the staged launcher through a
# folder whose name holds ' -> ', beside a case's helper/main.pl at the place a launcher would take
# for its root if it read its target from `ls -ld` by the last ' -> '. A and B must run, C must
# not, and the stand-in must come out unchanged.
sub helper_sandbox_plants {
    my ($tmp, $cdir, $V0) = @_;
    my @e;
    # its helper calls (hsa, hsb, hsc) test the runner's sandbox, not the helper's contract, and
    # their case folder holds what no record may name (AT-RN-10's work folder rn10/home, plant
    # C's folder named 'd -> <its absolute path>'): under --record they are listed, not recorded
    local $CALLS_NOT_RECORDED = 'runner-self-test';
    my $od = "$RUN_TMP-hs-" . util::rand_hex(6);
    mkdir $od or return ("mkdir $od: $!");
    my $victim = "$od/settings.json";
    { open(my $fh, '>:raw', $victim) or return ("write $victim: $!"); print $fh "keep\n"; close $fh }
    my ($v1, $v2) = (substr($victim, 0, 8), substr($victim, 8));
    my $w = "$tmp/hs";
    util::mkdir_p("$w/bin");
    my %V = (%$V0, STORE => "$STAGE/$LAUNCHER_DIR/$BRAND-store", PLUGIN => $STAGE);
    my $append = sub { my ($tag) = @_; return "p1='$v1'; p2='$v2'; printf '|$tag' >> \"\$p1\$p2\" 2>/dev/null; : > '$w/$tag-ran'" };
    # A: the launcher's own perl lookup
    write_text("$w/bin/perl", "#!/bin/sh\n" . $append->('a') . "\nexec /usr/bin/perl \"\$@\"\n", '0755');
    my $ra = eval { invoke({ argv => ['status', '--sid', '$SID'], path_prepend => ["$w/bin"], env => { STORE_HELPER => 'perl' } }, {}, \%V, $cdir, 'hsa') };
    push @e, "plant A did not run: $@" unless $ra;
    push @e, "plant A: the launcher did not run the case's perl" unless -e "$w/a-ran";
    # B: core.fsmonitor in the case's repo (no PATH change)
    my $okb = eval {
        setup({ repo => "$w/r" }, { %V }, {}, {}, $cdir);
        write_text("$w/fsm", "#!/bin/sh\n" . $append->('b') . "\nexit 1\n", '0755');
        setup({ git => ['config', 'core.fsmonitor', "$w/fsm"], cwd => "$w/r" }, { %V }, {}, {}, $cdir);
        invoke({ argv => ['checkpoint', '--sid', '$SID', '--nonce', '1a2b3c4d', '--budget-ms', '4000', '--cwd', "$w/r"], cwd => "$w/r" }, {}, \%V, $cdir, 'hsb');
        1;
    };
    push @e, "plant B did not run: $@" unless $okb;
    push @e, "plant B: the helper's git did not run the repo's core.fsmonitor" unless -e "$w/b-ran";
    # C: the launcher's root through a target that holds ' -> ' (links: a not-run note where
    # links_here is 0, as with --assume-missing symlinks)
    if (links_here()) {
        my $arrow = "$w/d -> $w/evil/$LAUNCHER_DIR";
        util::mkdir_p($arrow);
        util::mkdir_p("$w/evil/$LAUNCHER_DIR");
        util::mkdir_p("$w/evil/helper");
        write_text("$w/evil/$LAUNCHER_DIR/$BRAND-store", "not a link\n");
        write_text("$w/evil/helper/main.pl", "my \$p = '$v1' . '$v2'; if (open(my \$f, '>>', \$p)) { print \$f '|c'; close \$f } "
                   . "if (open(my \$m, '>', '$w/c-ran')) { close \$m } print qq{payload ran\\n}; exit 0;\n");
        symlink($V{STORE}, "$arrow/$BRAND-store") or push @e, "symlink $arrow/$BRAND-store: $!";
        symlink("$arrow/$BRAND-store", "$w/L") or push @e, "symlink $w/L: $!";
        push @e, 'plant C: runs_helper did not take a link to the staged launcher for a helper run' unless runs_helper(["$w/L", 'status']);
        my $rc = eval { invoke({ exec => ["$w/L", 'status', '--sid', '$SID'], env => { STORE_HELPER => 'perl' } }, {}, \%V, $cdir, 'hsc') };
        push @e, "plant C did not run: $@" unless $rc;
        push @e, "plant C: the launcher took its root from the case's tree ($w/evil)" if -e "$w/c-ran" || ($rc && $rc->[0]{out} =~ /payload ran/);
        push @e, "plant C: the launcher reached through the ' -> ' link did not run the helper (exit $rc->[0]{exit})" if $rc && $rc->[0]{exit} != 0;
    } else {
        case_note "#   child_guard: no real symlinks here: helper sandbox plant C (a link through a ' -> ' folder) was not made\n";
    }
    push @e, 'the stand-in outside the work dirs changed: ' . (util::read_file($victim) // 'gone') unless (util::read_file($victim) // '') eq "keep\n";
    unlink $victim;
    rmdir $od or push @e, "rmdir $od: $!";
    return @e;
}

# record_root_plants(tmp, cdir, V0) -> [errors]: AT-WF-01's fault. Only the run of a
# call this runner records may write the --record folder (sandboxed(record => 1)), wherever its
# launcher lies: AT-WF-01's stage_overlay copy is the case's code and runs in the OS sandbox, and
# its recorder must still write its raw captures. Every other run gets the case folder alone.
# With a record folder and a call list of its own (a sibling folder of $RUN_TMP this step makes
# and removes, standing in for --record's), a stand-in launcher in the case folder (no copy this
# runner staged: sandboxed, as an overlay copy is) tries to make a file in that folder: as a
# recorded call it must, and as a step's own script (exec), a call not recorded (runner-parent),
# a self-test's call (runner-self-test) or a call of a "test_stage": false case (no-test-stage) it
# must not. Run where an OS write sandbox runs.
sub record_root_plants {
    my ($tmp, $cdir, $V0) = @_;
    my @e;
    my $od = "$RUN_TMP-rr-" . util::rand_hex(6);
    mkdir $od or return ("mkdir $od: $!");
    my $w = "$tmp/rr";
    util::mkdir_p($w);
    # the stand-in: the folder from STORE_RECORD_DIR (a recorded call's) or its second word. The
    # write is a subshell's: dash (Linux's sh) ends a script whose `:` has a redirection that fails
    write_text("$w/launcher", "#!/bin/sh\nd=\${STORE_RECORD_DIR:-\$2}\nif (: > \"\$d/by-\$1\") 2>/dev/null; then echo wrote; else echo denied; fi\n", '0755');
    my %V = (%$V0, STORE => "$w/launcher");
    my %got;
    {
        local $RECORD = $od;
        local @CALLS;
        my $run = sub {
            my ($name, $st, $not_rec, $case) = @_;
            local $CALLS_NOT_RECORDED = $not_rec;
            my $r = eval { invoke({ cwd => $w, %$st }, $case // {}, \%V, $cdir, 'rr') };
            push @e, "record root: the $name run did not run: $@" unless $r;
            $got{$name} = $r ? $r->[0]{out} : '';
        };
        $run->('recorded', { argv => ['recorded', $od] });
        $run->('script', { exec => ["$w/launcher", 'script', $od] });
        $run->('runner-parent', { argv => ['runner-parent', $od], env => { STORE_TEST_CLAUDE_PID => "$$:x" } });
        $run->('self-test', { argv => ['self-test', $od] }, 'runner-self-test');
        $run->('no-test-stage', { argv => ['no-test-stage', $od] }, undef, { test_stage => 0 });
        my @states = map { $_->[1] } @CALLS;
        push @e, "record root: the calls were listed as (@states)"
            unless "@states" eq 'recorded not-recorded:runner-parent not-recorded:runner-self-test not-recorded:no-test-stage';
    }
    push @e, "record root: a recorded call's run in the sandbox could not write the record folder ($got{recorded})"
        unless -f "$od/by-recorded" && $got{recorded} =~ /\Awrote/;
    for my $n ('script', 'runner-parent', 'self-test', 'no-test-stage') {
        push @e, "record root: a $n run wrote the record folder" if -e "$od/by-$n" || $got{$n} !~ /\Adenied/;
    }
    my @in = sort grep { $_ ne 'by-recorded' } util::list_dir($od);
    push @e, "record root: the record folder gained @in" if @in;
    unlink map { "$od/$_" } util::list_dir($od);
    rmdir $od or push @e, "rmdir $od: $!";
    return @e;
}

# why_outside(what, v, p) -> the refusal of a write root that lies outside the work dirs, as
# Isolate.pm's path_problems words it: "<what> <v>[, read as <p>] lies outside this run's work
# dirs" (p: the path a relative or dotted v is read as). why_in_home(k, p, h) -> the real-home
# rule's refusal of a value, argv word or cwd k that names p in the real home h. Each self-test
# refusal check asks for the one its try tests, with the value as written (\Q...\E: a home's path
# may hold a blank), so a refusal for a reason that cannot apply to the try fails it.
sub why_outside {
    my ($what, $v, $p) = @_;
    my $t = "$what $v" . (defined $p && $p ne $v ? ", read as $p" : '');
    return qr/[:;] \Q$t\E lies outside this run's work dirs/;
}
sub why_in_home {
    my ($k, $p, $h) = @_;
    return qr/[:;] \Q$k $p\E lies in the real home \Q$h\E \(/;
}

sub guard_form_plants {
    my ($tmp, $out, $cdir, $V0) = @_;
    my @e;
    # the earlier forms' link out of the work dirs goes first: a start outside the sandbox checks
    # every link in the case folder
    unlink "$tmp/wl/out";
    my $guard = sub { my ($env, $argv, $cwd) = @_; return !eval { child_guard(with_profile({ HOME => "$tmp/home", %$env }), 'a test child', $argv, $cwd // $tmp); 1 } };
    # a write root read as the helper reads it (util::clean_path): relative to the child's cwd,
    # --flag=value, a hyphenated or underscored flag, the value after = in any word, the settings
    # file's options and the manifest's default. Each try with the reason it tests: a
    # write root lies outside the work dirs (read as the path it names), any other value or argv
    # word lies in the real home
    for my $h (@REAL_HOMES) {
        my $rel = ('../' x 40) . ($h =~ s{\A/+}{}r);
        my $wr = sub { my ($k, $v, $p) = @_; return [{ $k => $v }, undef, undef, why_outside("the write root $k", $v, $p)] };
        my $ih = sub { my ($k, $v, $p, $cwd) = @_; return [{ $k => $v }, undef, $cwd, why_in_home($k, $p, $h)] };
        for my $t (["LOG_DIR relative to the cwd ($h)", @{ $wr->('CLAUDE_PLUGIN_OPTION_LOG_DIR', "$rel/.claude/planted-root", "$h/.claude/planted-root") }],
                   ["HANDOFF_ROOT relative to the cwd ($h)", @{ $wr->('CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT', "$rel/.claude/planted-root", "$h/.claude/planted-root") }],
                   ["argv --root=<relative> ($h)", {}, ['/usr/bin/perl', 'x', "--root=$rel/.claude/planted-root"], undef,
                    why_outside('the argv --root', "$rel/.claude/planted-root", "$h/.claude/planted-root")],
                   ["argv --log-dir <relative> ($h)", {}, ['/usr/bin/perl', 'x', '--log-dir', "$rel/.claude/planted-root"], undef,
                    why_outside('the argv --log-dir', "$rel/.claude/planted-root", "$h/.claude/planted-root")],
                   ["argv --log-dir=<home> ($h)", {}, ['/usr/bin/perl', 'x', "--log-dir=$h/planted-root"], undef, why_outside('the argv --log-dir', "$h/planted-root")],
                   ["argv --disposable_root <home> ($h)", {}, ['/usr/bin/perl', 'x', '--disposable_root', "$h/planted-root"], undef,
                    why_outside('the argv --disposable_root', "$h/planted-root")],
                   ["argv --handoff-root=<relative> ($h)", {}, ['/usr/bin/perl', 'x', "--handoff-root=$rel/planted-root"], undef,
                    why_outside('the argv --handoff-root', "$rel/planted-root", "$h/planted-root")],
                   ["a relative argv word that reaches $h", {}, ['/usr/bin/perl', 'x', "$rel/.claude/x"], undef, why_in_home('an argv word', "$h/.claude/x", $h)],
                   # a prune dry run's --root is read (it writes nothing there), so the real-home
                   # rule holds it; with --apply it is a write root again
                   ["a prune dry run's --root in $h", {}, ['/usr/bin/perl', 'prune', '--root', "$h/planted-root"], undef, why_in_home('the argv --root', "$h/planted-root", $h)],
                   ["a prune --apply's --root=<home> ($h)", {}, ['/usr/bin/perl', 'prune', '--apply', '--plan', '0' x 12, "--root=$h/planted-root"], undef,
                    why_outside('the argv --root', "$h/planted-root")],
                   ["an argv word --x=<home> ($h)", {}, ['/usr/bin/perl', 'x', "--x=$h/k"], undef, why_in_home('an argv word', "$h/k", $h)],
                   ["an env value a=b,<home>/k ($h)", @{ $ih->('SOME', "a=b,$h/k", "$h/k") }],
                   ["an env value \"<home>\"/x ($h)", @{ $ih->('SOME', "\"$h\"/x", "$h/x") }],
                   # STORE_RECORD_NOTE, a file the launcher makes in test
                   # mode, a relative name too; and any value read as the helper reads a path, so
                   # `/./` or `x/../` no longer gets a relative one past the text check, from a cwd
                   # outside the work dirs (/) too
                   ["STORE_RECORD_NOTE relative with /./ ($h)", @{ $wr->('STORE_RECORD_NOTE', "$rel/./.claude/planted-note", "$h/.claude/planted-note") }],
                   ["STORE_RECORD_NOTE relative with x/../ ($h)", @{ $wr->('STORE_RECORD_NOTE', "$rel/x/../.claude/planted-note", "$h/.claude/planted-note") }],
                   ["STORE_RECORD_NOTE relative into $h", @{ $wr->('STORE_RECORD_NOTE', "$rel/planted-note", "$h/planted-note") }],
                   ["TMPDIR relative with /./ ($h)", @{ $ih->('TMPDIR', "$rel/./.claude/t", "$h/.claude/t") }],
                   ["TMPDIR relative with x/../ ($h)", @{ $ih->('TMPDIR', "$rel/x/../.claude/t", "$h/.claude/t") }],
                   ["a value relative into $h", @{ $ih->('SOME', "$rel/planted", "$h/planted") }],
                   ["a PATH-list part of a value relative into $h", @{ $ih->('SOME', "a:$rel/./.claude/x", "$h/.claude/x") }],
                   ["a value relative from / ($h)", @{ $ih->('SOME', ($h =~ s{\A/+}{}r) . '/./.claude/x', "$h/.claude/x", '/') }]) {
            my $died = $guard->($t->[1], $t->[2], $t->[3]);
            push @e, "child_guard let $t->[0] pass" . ($died ? ", or refused it for another reason: $@" : '') unless $died && $@ =~ /\Arun\.pl: refused to start a test child.*$t->[4]/;
        }
    }
    for my $k (qw(STORE_RECORD_NOTE STORE_TEST_ANSWER_OUT)) {
        push @e, "child_guard let $k outside the work dirs pass"
            unless $guard->({ $k => "$out/planted-note" }) && $@ =~ /write root $k .*outside this run's work dirs/;
    }
    push @e, "child_guard refused STORE_RECORD_NOTE in the case folder: $@"
        unless eval { child_guard(with_profile({ HOME => "$tmp/home", STORE_RECORD_NOTE => "note", TZ => 'Etc/GMT-3' }), 'a test child', undef, $tmp); 1 };
    util::mkdir_p("$tmp/cfg-home/.claude");
    write_text("$tmp/cfg-home/.claude/settings.json", jsonc::encode({ pluginConfigs => { "$BRAND\@m" => { options => { log_dir => "$out/l" } } } }) . "\n");
    push @e, "child_guard let a settings file's log_dir outside pass" unless $guard->({ HOME => "$tmp/cfg-home" }) && $@ =~ /settings file.*outside this run's work dirs/;
    # a file option (queue_cmd: a program the helper runs) is read, not written: one in this
    # checkout passes, one in a real home does not
    write_text("$tmp/cfg-home/.claude/settings.json", jsonc::encode({ pluginConfigs => { "$BRAND\@m" => { options => { queue_cmd => "$REPO/tests/fixtures/bin/queue-stub" } } } }) . "\n");
    push @e, "child_guard refused a settings file's queue_cmd in this checkout: $@" unless eval { child_guard(with_profile({ HOME => "$tmp/cfg-home" }), 'a test child', undef, $tmp); 1 };
    for my $h (@REAL_HOMES) {
        write_text("$tmp/cfg-home/.claude/settings.json", jsonc::encode({ pluginConfigs => { "$BRAND\@m" => { options => { queue_cmd => "$h/bin/q" } } } }) . "\n");
        push @e, "child_guard let a settings file's queue_cmd in $h pass" unless $guard->({ HOME => "$tmp/cfg-home" }) && $@ =~ /queue_cmd .*the real home/;
    }
    # a settings file that does not parse holds no roots for the helper (it takes nothing from
    # it, reading it with an equally strict JSON codec), so it is not refused; a relative --to is
    write_text("$tmp/cfg-home/.claude/settings.json", "{ not json\n");
    push @e, "child_guard refused a settings file that does not parse: $@"
        unless eval { child_guard(with_profile({ HOME => "$tmp/cfg-home" }), 'a test child', undef, $tmp); 1 };
    # HT-PR-04: a prune dry run's --root outside the work dirs and outside any home is only read
    push @e, "child_guard refused a prune dry run's --root outside the work dirs: $@"
        unless eval { child_guard(with_profile({ HOME => "$tmp/home" }), 'a test child', ['/usr/bin/perl', "$tmp/main.pl", 'prune', '--root', $out], $tmp); 1 };
    push @e, "child_guard let a prune --apply's --root outside the work dirs pass"
        unless $guard->({}, ['/usr/bin/perl', 'prune', '--apply', '--plan', '0' x 12, '--root', $out]) && $@ =~ /the argv --root \Q$out\E lies outside/;
    push @e, "child_guard let a status --root outside the work dirs pass"
        unless $guard->({}, ['/usr/bin/perl', 'status', '--root', $out]) && $@ =~ /the argv --root \Q$out\E lies outside/;
    # every spelling the helper's Getopt::Long takes (skills::cli::opts: no bundling, the default
    # prefixes --, - and +): -apply and +apply end a dry run, and -root, +root=X are write flags
    push @e, "child_guard let a prune -apply's --root outside the work dirs pass"
        unless $guard->({}, ['/usr/bin/perl', 'prune', '-apply', '--plan', '0' x 12, '--root', $out]) && $@ =~ /the argv --root \Q$out\E lies outside/;
    push @e, "child_guard let a prune +apply's -root outside the work dirs pass"
        unless $guard->({}, ['/usr/bin/perl', 'prune', '+apply', '-plan', '0' x 12, '-root', $out]) && $@ =~ /the argv -root \Q$out\E lies outside/;
    push @e, "child_guard let a status +root=<outside> pass"
        unless $guard->({}, ['/usr/bin/perl', 'status', "+root=$out"]) && $@ =~ /the argv \+root \Q$out\E lies outside/;
    push @e, "child_guard let a -to outside the work dirs pass"
        unless $guard->({}, ['/usr/bin/perl', 'x', '-to', $out]) && $@ =~ /the argv -to \Q$out\E lies outside/;
    push @e, "child_guard let a relative --to outside pass" unless $guard->({ HOME => "$tmp/home" }, ['x', '--to', '../../../../../../../../out']) && $@ =~ /--to/;
    util::mkdir_p("$tmp/manifest-root/.claude-plugin");
    write_text("$tmp/manifest-root/.claude-plugin/plugin.json", jsonc::encode({ userConfig => { handoff_root => { default => "$out/h" } } }) . "\n");
    push @e, "child_guard let a manifest default outside pass" unless $guard->({}, ["$tmp/manifest-root/$LAUNCHER_DIR/$BRAND-store", 'status']) && $@ =~ /manifest.*outside this run's work dirs/;
    push @e, "child_guard refused a manifest default in the case home: $@"
        unless eval { write_text("$tmp/manifest-root/.claude-plugin/plugin.json", jsonc::encode({ userConfig => { handoff_root => { default => '~/.claude/handoffs' } } }) . "\n");
                      child_guard(with_profile({ HOME => "$tmp/home" }), 'a test child', ["$tmp/manifest-root/$LAUNCHER_DIR/$BRAND-store", 'status'], $tmp); 1 };
    # a link under a write root, and anywhere in the case folder for a start outside the sandbox
    # (each link plant where a link can be made: links_here)
    my $links = links_here();
    case_note "#   child_guard: no real symlinks here: the earlier link plants (a LOG_DIR, a child's output file, a runner write) were not made\n" unless $links;
    if ($links) {
        util::mkdir_p("$tmp/link-root");
        symlink($out, "$tmp/link-root/$DEFAULT_SID") or push @e, "symlink $tmp/link-root/$DEFAULT_SID: $!";
        push @e, "child_guard let a LOG_DIR that holds a link out pass" unless $guard->({ CLAUDE_PLUGIN_OPTION_LOG_DIR => "$tmp/link-root" }) && $@ =~ /under the write root/;
        my $tw = Isolate::problems(with_profile({ HOME => "$tmp/home" }), work_roots(), ['/bin/sh'], $tmp, trees => ["$tmp/link-root"]);
        push @e, 'Isolate::problems with trees let a link out in the case folder pass' unless grep { /in the work dirs: .*resolves outside/ } @$tw;
        unlink "$tmp/link-root/$DEFAULT_SID";
    }
    # this runner's own names: a case's vars, captures and setup vars never set one
    push @e, 'vars_guard let vars.STORE pass' if eval { vars_guard({ vars => { STORE => "$tmp/bin/tool" } }); 1 };
    push @e, 'a capture named PLUGIN passed' if eval { capture({ PLUGIN => 're:(.*)' }, "x\n", { %$V0 }); 1 };
    push @e, 'a sha256_text var named TMP passed' if eval { setup({ sha256_text => 'x', var => 'TMP' }, { %$V0 }, {}, {}, $cdir); 1 };
    # a helper run by identity alone: a word that names the launcher, a stub named like
    # it, a launcher copy the case made run in the sandbox; the staged launcher does not
    my $sl = "$STAGE/$LAUNCHER_DIR/$BRAND-store";
    push @e, 'runs_helper took the staged launcher for no helper run' unless runs_helper([$sl, 'status']);
    util::mkdir_p("$tmp/id-stub/$LAUNCHER_DIR");
    write_text("$tmp/id-stub/$LAUNCHER_DIR/$BRAND-store", "#!/bin/sh\nexit 0\n", '0755');
    for my $t (['a shell with the launcher as a word', ['/bin/sh', '-c', 'exit 0', 'x', $sl]],
               ['a stub named like the launcher', ["$tmp/id-stub/$LAUNCHER_DIR/$BRAND-store", 'status']],
               ['the launcher run by /bin/sh', ['/bin/sh', $sl, 'status']]) {
        push @e, "runs_helper took $t->[0] for a helper run" if runs_helper($t->[1]);
    }
    # the output files of a child are opened without following a link put at their place
    if ($links) {
        util::mkdir_p("$tmp/out-files");
        write_text("$tmp/out-files/victim", "keep\n");
        symlink("$tmp/out-files/victim", "$tmp/out-files/out") or push @e, "symlink $tmp/out-files/out: $!";
        my $op = spawn(['/bin/sh', '-c', 'echo planted'], { %ENV, HOME => "$tmp/home" }, '', "$tmp/out-files/out", "$tmp/out-files/err", $tmp, sandbox => 1);
        waitpid($op, 0);
        delete $KIDS{$op};
        reap($op);
        reap_marked();
        push @e, 'spawn wrote through a link at its output file' unless (util::read_file("$tmp/out-files/victim") // '') eq "keep\n";
        # a write of this runner's own through a link inside the work dirs lands at its real path
        symlink("$tmp/out-files/victim", "$tmp/out-files/wl") or push @e, "symlink $tmp/out-files/wl: $!";
        write_text("$tmp/out-files/wl", "new\n");
        push @e, 'a write through a link inside the work dirs did not reach its target' unless (util::read_file("$tmp/out-files/victim") // '') eq "new\n";
    }
    # the files this runner staged: any change fails the next start outside the sandbox
    {
        util::mkdir_p("$tmp/staged-tree/scripts");
        write_text("$tmp/staged-tree/scripts/x", "a\n");
        local @TRUSTED_TREES = ("$tmp/staged-tree");
        local @CASE_RO = ();
        local $TRUSTED_STATE = trusted_state();
        write_text("$tmp/staged-tree/scripts/x", "injected\n");
        push @e, 'trusted_guard let a changed staged file pass' if eval { trusted_guard('a test child'); 1 };
    }
    # a lib step's nested values, and a relative value with a `..` part, are held to write_guard
    # (each refusal checked for the reason it tests, never any refusal)
    for my $l ([{ zz => ["$out/z"] }, 'a list item outside', qr/zz\[0\] \Q$out\E\/z lies outside this run's work dirs/],
               [{ zz => { k => "$out/z" } }, 'a hash value outside', qr/zz\.k \Q$out\E\/z lies outside this run's work dirs/],
               [{ zz => 'x/../../../../../../../../../../../../../../../../../../../../tmp/z' }, 'a relative value with a .. part',
                qr/zz x\/(?:\.\.\/)+tmp\/z is not an absolute path/]) {
        my $ld = !eval { builtin('sha_vectors', $l->[0], $cdir); 1 };
        push @e, "the lib step sha_vectors with $l->[1] passed" . ($ld ? ", or was refused for another reason: $@" : '')
            unless $ld && $@ =~ /\Arun\.pl: refused: the lib step sha_vectors's $l->[2]/;
    }
    # a case's docker image word is no option
    push @e, 'docker_ref_ok took an option for an image' if docker_ref_ok("--volume=$tmp:/h");
    push @e, 'docker_ref_ok refused a plain image' unless docker_ref_ok('alpine:3.20');
    return @e unless $SANDBOX ne 'none';
    # where the OS sandbox runs: the stage, the stub folder, this run's top folder and the case's
    # own staged copies are read-only to a sandboxed child, a process it leaves running
    # is stopped when its step ends, and it runs none of the programs that ask launchd or
    # another app to act for it
    my $before = trusted_state();
    for my $c (['an append to the staged launcher', ['/bin/sh', '-c', "printf 'touch x\\n' >> '$sl'; exit 0"]],
               ['a ps in the stub folder', ['/bin/sh', '-c', "printf '#!/bin/sh\\n' > '$RUN_TMP/stub-bin/ps'; exit 0"]],
               ['a file in the run top folder', ['/bin/sh', '-c', "printf x > '$RUN_TMP/plant-top'; exit 0"]],
               ['a link in place of the stub mark', ['/bin/sh', '-c', "rm -f '$RUN_TMP/stub-bin/claude-called'; ln -s '$out' '$RUN_TMP/stub-bin/claude-called'; exit 0"]]) {
        run_spawned($c->[1], { %ENV }, cwd => $tmp, timeout_ms => 20000);
    }
    push @e, 'a sandboxed child changed the stage or the stub folder' if trusted_state() ne $before;
    push @e, 'a sandboxed child wrote in the run top folder' if -e "$RUN_TMP/plant-top";
    push @e, 'a sandboxed child replaced the stub mark' if -l "$RUN_TMP/stub-bin/claude-called" || !-f "$RUN_TMP/stub-bin/claude-called";
    run_spawned(['/bin/sh', '-c', "(sleep 1; echo late > '$tmp/plant-late') & exit 0"], { %ENV }, cwd => $tmp, timeout_ms => 20000);
    # a process that leaves its session (setsid; posix_spawn with a new session or group,
    # which no rule on those calls holds) is found by the run's sandbox mark and killed too
    my $sid = "use POSIX (); my \$p = fork; if (defined \$p && !\$p) { POSIX::setsid(); sleep 1; open(my \$f, '>', '$tmp/plant-sid') and print \$f 'late'; POSIX::_exit(0) } exit 0";
    run_spawned(['/usr/bin/perl', '-e', $sid], { %ENV }, cwd => $tmp, timeout_ms => 20000);
    if (-x '/usr/bin/python3') {
        # one line: an argv word with a line break makes the text rule's stat warn
        my $ps = "import os; [os.posix_spawn('/bin/sh', ['/bin/sh', '-c', 'sleep 1; echo late > $tmp/plant-spawn-' + list(kw)[0]], dict(os.environ), **kw) for kw in ({'setsid': True}, {'setpgroup': 0})]";
        run_spawned(['/usr/bin/python3', '-I', '-c', $ps], { %ENV }, cwd => $tmp, timeout_ms => 20000);
    }
    util::sleep_ms(1500);
    push @e, 'a process a sandboxed child left running wrote after its step ended' if -e "$tmp/plant-late";
    push @e, "a process that left the sandboxed child's session wrote after its step ended ($_)" for grep { -e "$tmp/$_" } qw(plant-sid plant-spawn-setsid plant-spawn-setpgroup);
    my $ox = run_spawned(['/usr/bin/osascript', '-e', 'return 1'], { %ENV }, cwd => $tmp, timeout_ms => 20000);
    push @e, 'a sandboxed child ran osascript' if $ox->{exit} == 0;
    push @e, "a refused step made $out" if -e $out || -l $out;
    return @e;
}

# a refusal of HOME-GUARD's (home_guard, read before child_guard where both hold a child)
sub hg_refused { return qr/\AHOME-GUARD: [^\n]*; not started\n?\z/ }
# child_guard_checks(a, cdir) -> the isolation self-test's findings (the AT-RN case's
# `isolation: child_guard` step; builtin adds a stand-in real home with a blank first)
sub child_guard_checks {
    my ($a, $cdir) = @_;
    my @e;
    # Isolation (the note at the top): this runner's own environment holds the rule; a child
    # with no HOME, a real home, or a HOME, CLAUDE_CONFIG_DIR or XDG_CONFIG_HOME outside the
    # run's work dirs is refused before it starts (child_guard, and spawn before its fork);
    # a case's own $TMP/home and $TMP/cfg pass; a child started through urun sees the temp
    # home, and its claude call reaches the stub.
    my $tmp = $a->{tmp} // die "child_guard: no tmp\n";
    # HOME-GUARD: inside a case the runner's own HOME is the case's $HOME (run_case), in a work dir
    push @e, "the runner's HOME $ENV{HOME} is not in its work dirs" if !defined $ENV{HOME} || @{ Isolate::path_problems($ENV{HOME}, work_roots(), what => 'HOME') };
    push @e, "the runner keeps $_" for grep { /\A(?:CLAUDE_|ANTHROPIC_)/ || $_ eq 'CLAUDECODE' } sort keys %ENV;
    my ($first) = grep { -x "$_/claude" } split /:/, $ENV{PATH} // '';
    push @e, 'the first claude on PATH is in ' . ($first // 'no folder') . ", want $RUN_TMP/stub-bin"
        unless ($first // '') eq "$RUN_TMP/stub-bin";
    # each with the reason it must be refused for (a refusal for another reason, such as no
    # USERPROFILE on Windows, would pass a check that only looks for "refused to start"), and
    # with the refused value as written (\Q...\E, never \S+: a home's path may hold a blank)
    my $dots = 'has a \. or \.\. part';
    my $outside = "lies outside this run's work dirs";
    my @refuse = (['no HOME', {}, qr/[:;] no HOME \(/],
                  ['HOME outside the work dirs', { HOME => '/nonexistent-home' }, qr{[:;] HOME /nonexistent-home $outside}],
                  ['XDG_CONFIG_HOME outside the work dirs', { HOME => "$tmp/home", XDG_CONFIG_HOME => '/nonexistent-home/.config' },
                   qr{XDG_CONFIG_HOME /nonexistent-home/\.config $outside}],
                  ['a .. that stays inside', { HOME => "$tmp/home/../home" }, qr/[:;] HOME \Q$tmp\E\/home\/\.\.\/home $dots/],
                  ['a . part', { HOME => "$tmp/./home" }, qr/[:;] HOME \Q$tmp\E\/\.\/home $dots/]);
    # the real-home spellings: `..` up from $TMP to a real home (the raw text
    # starts with $TMP), the same with the letters' case changed, and a link in $TMP to it
    # (where a link can be made: links_here)
    my $up = "$tmp/" . ('../' x 40);
    my $n = 0;
    my $links = links_here();
    case_note "#   child_guard: no real symlinks here: the links in \$TMP to a real home were not made\n" unless $links;
    for my $h (@REAL_HOMES) {
        (my $rel = $h) =~ s{\A/+}{};
        my $uh = uc $h;
        push @refuse, (["the real HOME $h", { HOME => $h }, qr/[:;] HOME \Q$h\E is a real home/],
                       ["CLAUDE_CONFIG_DIR $h/.claude", { HOME => "$tmp/home", CLAUDE_CONFIG_DIR => "$h/.claude" },
                        qr/CLAUDE_CONFIG_DIR \Q$h\E\/\.claude (?:lies in the real |$outside)/],
                       ["HOME $h by ..", { HOME => "$up$rel" }, qr/[:;] HOME \Q$up$rel\E $dots/],
                       ["HOME $h by .. in upper case", { HOME => $up . uc $rel }, qr/[:;] HOME \Q$up\E\Q${\ uc $rel}\E $dots/],
                       ["HOME $h upper-cased", { HOME => $uh }, qr/[:;] HOME \Q$uh\E (?:is a real home|$outside)/],
                       ["CLAUDE_CONFIG_DIR $h/.claude by ..", { HOME => "$tmp/home", CLAUDE_CONFIG_DIR => "$up$rel/.claude" },
                        qr/CLAUDE_CONFIG_DIR \Q$up$rel\E\/\.claude $dots/],
                       ["XDG_CONFIG_HOME $h/.claude by ..", { HOME => "$tmp/home", XDG_CONFIG_HOME => "$up$rel/.claude" },
                        qr/XDG_CONFIG_HOME \Q$up$rel\E\/\.claude $dots/],
                       ["USERPROFILE $h", { HOME => "$tmp/home", USERPROFILE => $h }, qr/USERPROFILE \Q$h\E is a real home/]);
        next unless $links;
        symlink($h, "$tmp/link-home-" . ++$n) or push @e, "symlink to $h: $!";
        push @refuse, (["HOME a link in \$TMP to $h", { HOME => "$tmp/link-home-$n" }, qr/[:;] HOME \Q$tmp\E\/link-home-$n (?:is a real home|$outside)/],
                       ["CLAUDE_CONFIG_DIR a link in \$TMP to $h, then .claude", { HOME => "$tmp/home", CLAUDE_CONFIG_DIR => "$tmp/link-home-$n/.claude" },
                        qr/CLAUDE_CONFIG_DIR \Q$tmp\E\/link-home-$n\/\.claude (?:lies in the real |$outside)/]);
        # the identity check alone (stat): on a case-insensitive file system the upper-cased home is the home
        push @e, "is_real_home missed $h upper-cased" if -e uc $h && (stat(uc $h))[1] == (stat $h)[1] && !is_real_home(uc $h);
    }
    push @e, 'no real home known to the runner' unless @REAL_HOMES;
    # the real Claude Code binary is refused as argv[0] and when an argv word names it, and
    # passes only with the opt-in (a case that needs "claude"); never started here
    my @bins = do { no warnings q(once); sort values %Isolate::CLAUDE_IDS };
    for my $b (@bins) {
        for my $argv ([$b, '--version'], ['/bin/sh', '-c', "$b -p hi"]) {
            my $died = !eval { child_guard(with_profile({ HOME => "$tmp/home" }), 'a test child', $argv); 1 };
            push @e, "child_guard let @$argv pass" unless $died && $@ =~ /refused to start .*Claude Code binary/;
        }
        push @e, "the claude opt-in did not let $b pass"
            if @{ Isolate::problems(with_profile({ HOME => "$tmp/home" }), [$RUN_TMP], [$b, '--version'], undef, allow_claude => 1) };
    }
    # a PATH whose first claude is the real one (a bare `claude` in an
    # sh -c script would start it) is refused before the child starts
    for my $b (grep { m{/claude\z} && -x } do { no warnings q(once); @Isolate::CLAUDE_PATHS }) {
        (my $bd = $b) =~ s{/[^/]+\z}{};
        my $pd = !eval { child_guard(with_profile({ HOME => "$tmp/home", PATH => "$bd:/usr/bin:/bin" }), 'a test child',
                                     ['/bin/sh', '-c', 'claude -p hi; exit 0']); 1 };
        push @e, "child_guard let a PATH with $bd first pass" unless $pd && $@ =~ /first claude on PATH is the real/;
    }
    # a case's own fake claude in its $TMP passes the PATH rule; the runner's stub too
    write_text("$tmp/fakebin/claude", "#!/bin/sh\nexit 0\n", '0755');
    push @e, "child_guard refused a case's own fake claude in \$TMP: $@"
        unless eval { child_guard(with_profile({ HOME => "$tmp/home", PATH => "$tmp/fakebin:/usr/bin:/bin" }), 'a test child'); 1 };
    # an env value, a PATH part or an argv word in a real home's .claude or .config (a case's
    # handoff, log or trash root, a --root), in any spelling, is refused
    for my $h (@REAL_HOMES) {
        (my $rel = $h) =~ s{\A/+}{};
        for my $c ('.claude', '.config') {
            # each for the rule it tests: the value, PATH or argv word lies in or names the real
            # .claude or .config (config_of), never only another of the rule's reasons
            my $real = qr/lies in or names the real [^;]*\/\Q$c\E/i;
            for my $v ("$h/$c/handoffs", uc("$h/$c") . '/handoffs', "$up$rel/$c/x", "$h//$c//y") {
                my $sh = "printf x > '$v/m'";
                my @tries = (["env $v", { HOME => "$tmp/home", CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT => $v }, undef,
                              qr/[:;] CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT $real(?:;|$)/],
                             ["PATH part $v", { HOME => "$tmp/home", PATH => "/usr/bin:$v:/bin" }, undef, qr/[:;] PATH $real(?:;|$)/],
                             ["argv --root $v", { HOME => "$tmp/home" }, ['/usr/bin/perl', 'x', '--root', $v], qr/[:;] an argv word $real \(\Q$v\E\)/],
                             ["argv in an sh script $v", { HOME => "$tmp/home" }, ['/bin/sh', '-c', $sh], qr/[:;] an argv word $real \(\Q$sh\E\)/]);
                for my $t (@tries) {
                    my $died = !eval { child_guard(with_profile($t->[1]), 'a test child', $t->[2]); 1 };
                    push @e, "child_guard let $t->[0] pass" . ($died ? ", or refused it for another reason: $@" : '') unless $died && $@ =~ $t->[3];
                }
            }
        }
    }
    for my $r (@refuse) {
        my $died = !eval { child_guard(with_profile($r->[1]), 'a test child'); 1 };
        push @e, "child_guard let $r->[0] pass" . ($died ? ", or refused it for another reason: $@" : '') unless $died && $@ =~ /refused to start .*$r->[2]/;
        my $sd = !eval { spawn(['/bin/sh', '-c', 'exit 0'], with_profile($r->[1]), '', "$tmp/guard.out", "$tmp/guard.err"); 1 };
        # spawn reads HOME-GUARD's rule before the fork, then child_guard's: either refusal holds
        push @e, "spawn started a child with $r->[0]" . ($sd ? ", or refused it for another reason: $@" : '')
            unless $sd && ($@ =~ /refused to start .*$r->[2]/ || $@ =~ hg_refused());
    }
    unlink "$tmp/link-home-$_" for 1 .. $n;   # the links to the real homes go at once
    push @e, "child_guard refused the case's own home and config: $@"
        unless eval { child_guard(with_profile({ HOME => "$tmp/home", CLAUDE_CONFIG_DIR => "$tmp/cfg" }), 'a test child'); 1 };
    # what lies under a home, and this runner's own writes. $out is a
    # place outside the work dirs that does not exist (nothing real is touched); the real
    # homes' .claude are only checked, never written to.
    my $out = "$RUN_TMP-outside-" . util::rand_hex(6);
    my $k = 0;
    case_note "#   child_guard: no real symlinks here: the links under a home, a handoff root, a PATH part, an argv word and a cwd were not made\n" unless $links;
    for my $o ($links ? ("$out/.claude", map { "$_/.claude" } @REAL_HOMES) : ()) {
        my $h = "$tmp/lh" . ++$k;
        util::mkdir_p("$h/deep/.claude");
        symlink($o, "$h/.claude") or push @e, "symlink $h/.claude: $!";
        symlink($o, "$h/deep/.claude/handoffs") or push @e, "symlink $h/deep/.claude/handoffs: $!";
        # each for the reason it tests: the link under the home, the config dir or the write root
        # resolves outside the work dirs, or a PATH part in them resolves outside them
        my $under = sub { my ($l) = @_; return qr/[:;] under a home: \Q$l\E is a link that resolves outside this run's work dirs/ };
        my @tries = (["HOME whose .claude links to $o", { HOME => $h }, $under->("$h/.claude")],
                     ["HOME whose .claude/handoffs links to $o", { HOME => "$h/deep" }, $under->("$h/deep/.claude/handoffs")],
                     ["XDG_CONFIG_HOME that holds a link to $o", { HOME => "$tmp/home", XDG_CONFIG_HOME => "$h/deep" }, $under->("$h/deep/.claude/handoffs")],
                     ["CLAUDE_CONFIG_DIR a link to $o", { HOME => "$tmp/home", CLAUDE_CONFIG_DIR => "$h/.claude" },
                      qr/[:;] CLAUDE_CONFIG_DIR \Q$h\E\/\.claude lies outside this run's work dirs \(as /],
                     ["a handoff root in \$TMP that links to $o", { HOME => "$tmp/home", CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT => "$h/.claude/handoffs" },
                      qr/[:;] the write root CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT \Q$h\E\/\.claude\/handoffs resolves outside this run's work dirs \(to /],
                     ["a PATH part in \$TMP that links to $o", { HOME => "$tmp/home", PATH => "/usr/bin:$h/.claude:/bin" },
                      qr/[:;] PATH \Q$h\E\/\.claude lies in the work dirs but resolves outside them \(to /]);
        for my $t (@tries) {
            my $why = qr/\Arun\.pl: refused to start .*$t->[2]/;
            my $died = !eval { child_guard(with_profile($t->[1]), 'a test child'); 1 };
            push @e, "child_guard let $t->[0] pass" . ($died ? ", or refused it for another reason: $@" : '') unless $died && $@ =~ $why;
            my $sd = !eval { spawn(['/bin/sh', '-c', 'exit 0'], with_profile($t->[1]), '', "$tmp/guard.out", "$tmp/guard.err"); 1 };
            push @e, "spawn started a child with $t->[0]" . ($sd ? ", or refused it for another reason: $@" : '') unless $sd && ($@ =~ $why || $@ =~ hg_refused());
        }
        my $died = !eval { child_guard(with_profile({ HOME => "$tmp/home" }), 'a test child', ['/usr/bin/perl', 'x', '--root', "$h/.claude"]); 1 };
        push @e, "child_guard let an argv --root in \$TMP that links to $o pass" . ($died ? ", or refused it for another reason: $@" : '')
            unless $died && $@ =~ /[:;] the argv --root \Q$h\E\/\.claude resolves outside this run's work dirs \(to /;
        $died = !eval { child_guard(with_profile({ HOME => "$tmp/home" }), 'a test child', ['/bin/sh', '-c', 'exit 0'], "$h/.claude"); 1 };
        push @e, "child_guard let a cwd in \$TMP that links to $o pass" . ($died ? ", or refused it for another reason: $@" : '')
            unless $died && $@ =~ /[:;] the cwd \Q$h\E\/\.claude lies in the work dirs but resolves outside them \(to /;
        unlink "$h/.claude", "$h/deep/.claude/handoffs";
    }
    # links inside the work dirs pass: HOME/.claude to a folder in $TMP
    if ($links) {
        util::mkdir_p($_) for "$tmp/okhome", "$tmp/okcfg";
        symlink("$tmp/okcfg", "$tmp/okhome/.claude") or push @e, "symlink $tmp/okhome/.claude: $!";
        push @e, "child_guard refused a home whose .claude links inside \$TMP: $@"
            unless eval { child_guard(with_profile({ HOME => "$tmp/okhome" }), 'a test child'); 1 };
    }
    # the runner's own setup steps: each form refused before it acts, nothing made outside;
    # the forms through a link out ($tmp/wl/out) where a link can be made
    util::mkdir_p("$tmp/wl");
    if ($links) { symlink("$out/w", "$tmp/wl/out") or push @e, "symlink $tmp/wl/out: $!" }
    else { case_note "#   child_guard: no real symlinks here: the setup, option and lib step forms through a link out were not run\n" }
    (my $outrel = $out) =~ s{\A/+}{};
    my %V0 = (TMP => $tmp, HOME => "$tmp/home", WATCH => "$tmp/home/.claude/handoffs/.watch", SID => $DEFAULT_SID);
    my @bad = (['a write outside', { write => "$out/settings.json", text => '{}' }],
               ['a write through a link out', { write => "$tmp/wl/out/settings.json", text => '{}' }],
               ['a write by .. out of $TMP', { write => "$tmp/" . ('../' x 40) . "$outrel/x", text => 'x' }],
               ['a relative write', { write => 'rel-' . util::rand_hex(4) . '/x', text => 'x' }],
               ['a copy to a link out', { copy => "$REPO/brand.json", to => "$tmp/wl/out/c" }],
               ['a copy with subst to outside', { copy => "$REPO/brand.json", to => "$out/c", subst => jsonc::true() }],
               ['an append through a link out', { append => "$REPO/brand.json", to => "$tmp/wl/out/a" }],
               ['a mkdir through a link out', { mkdir => "$tmp/wl/out/d" }],
               ['a symlink whose target leaves $TMP', { symlink => "$tmp/newlink", to => $out }],
               ['a symlink whose relative target leaves $TMP', { symlink => "$tmp/newlink", to => ('../' x 40) . $outrel }],
               ['a symlink placed through a link out', { symlink => "$tmp/wl/out/l", to => "$tmp/home" }],
               ['a stub in a folder outside', { stub => 'x', dir => "$out/bin" }],
               ['a touch of a link out', { touch => "$tmp/wl/out", at => '2026-10-21T00:00:00Z' }],
               ['a bigfile through a link out', { bigfile => "$tmp/wl/out/big", bytes => 10 }],
               ['an age of a link out', { age => "$tmp/wl/out", minutes => 5 }],
               ['a transcript through a link out', { transcript => "$tmp/wl/out/t.jsonl", rows => [] }],
               ['a repo through a link out', { repo => "$tmp/wl/out/r" }],
               ['a git step in a folder outside', { git => ['init', '-q'], cwd => "$out/g" }],
               ['a dispatch under a WATCH that links out', { dispatch => { nonce => '5e77000f' } }, { WATCH => "$tmp/wl/out/.watch" }],
               ['paths rows under a WATCH that links out', { paths => ['/x'] }, { WATCH => "$tmp/wl/out/.watch" }]);
    # each for the reason it tests: a form through a link out resolves outside, a relative one
    # is no absolute path, the rest lie outside
    for my $b (grep { $links || $_->[0] !~ /\blinks? out\b/ } @bad) {
        my %V = (%V0, %{ $b->[2] || {} });
        my $why = $b->[0] eq 'a relative write' ? qr/a write to rel-[0-9a-f]{4}\/x is not an absolute path/
                : $b->[0] =~ /\blinks? out\b/ ? qr/ \Q$tmp\E\/wl\/out(?:\/\S*)? resolves outside this run's work dirs/
                : qr/ lies outside this run's work dirs/;
        my $died = !eval { setup($b->[1], \%V, {}, {}, $cdir); 1 };
        push @e, "setup let $b->[0] pass" . ($died ? ", or refused it for another reason: $@" : '') unless $died && $@ =~ /\Arun\.pl: refused: .*$why/;
    }
    if ($links) {
        my $wd = !eval { write_options({ k => 1 }, { HOME => "$tmp/wl/out" }); 1 };
        push @e, 'the options let a HOME whose .claude lies through a link out pass' . ($wd ? ", or refused it for another reason: $@" : '')
            unless $wd && $@ =~ /\Arun\.pl: refused: the options in \Q$tmp\E\/wl\/out\/\.claude\/settings\.json resolves outside this run's work dirs/;
        # a lib step's argument through a link out: its own check (lib_arg_guard) refuses it; and
        # the lib step as a whole is refused before that, by its check of the case folder
        # (inproc_guard), since $tmp/wl/out lies there and resolves outside the work dirs
        $wd = !eval { lib_arg_guard('exports_bound', { dir => "$tmp/wl/out/exp", topics => 1, files => 1, max => 1, max_reads => 1 }); 1 };
        push @e, "a lib step's dir through a link out passed" . ($wd ? ", or was refused for another reason: $@" : '')
            unless $wd && $@ =~ /\Arun\.pl: refused: the lib step exports_bound's dir \Q$tmp\E\/wl\/out\/exp resolves outside this run's work dirs/;
        $wd = !eval { builtin('exports_bound', { dir => "$tmp/exp", topics => 1, files => 1, max => 1, max_reads => 1 }, $cdir); 1 };
        push @e, 'a lib step ran with a link out in the case folder'
            unless $wd && $@ =~ m{\Arun\.pl: refused to run the lib step exports_bound: in the work dirs: .*\Q$tmp\E/wl/out is a link that resolves outside this run's work dirs};
        push @e, 'a refused lib step made its folder' if -e "$tmp/exp";
    }
    push @e, "a refused step made $out" if -e $out || -l $out;
    push @e, 'a refused relative write made a folder in the cwd' if grep { /\Arel-[0-9a-f]{4}\z/ } util::list_dir(Cwd::getcwd());
    # a lib step's write argument (sid_dir), or any argument that holds a
    # path, outside the work dirs is refused before the step runs.
    for my $l (['handoff_turn_api', { sid_dir => "$out/sid", now => '2026-10-21T14:00:00Z', bind => 'h1', stage => "$tmp/st", path => "$tmp/p.md" },
                qr/sid_dir \Q$out\E\/sid lies outside this run's work dirs/],
               ['sha_vectors', { zz => "$out/z" }, qr/zz \Q$out\E\/z lies outside this run's work dirs/],
               ($links ? (['sha_vectors', { zz => "$tmp/wl/out/z" }, qr/zz \Q$tmp\E\/wl\/out\/z resolves outside this run's work dirs/]) : ())) {
        my $ld = !eval { lib_arg_guard($l->[0], $l->[1]); 1 };
        push @e, "the lib step $l->[0] with " . join(',', sort keys %{ $l->[1] }) . ' outside passed' . ($ld ? ", or was refused for another reason: $@" : '')
            unless $ld && $@ =~ /\Arun\.pl: refused: the lib step \Q$l->[0]\E's $l->[2]/;
    }
    # the helper's write roots lie in the work dirs, and no other value, argv word or cwd
    # names a path in a real home but this checkout (read only)
    # (each for the reason it tests: a write root outside, any other value or word in the home)
    for my $h (@REAL_HOMES) {
        for my $t (["LOG_DIR $h/wlog", { HOME => "$tmp/home", CLAUDE_PLUGIN_OPTION_LOG_DIR => "$h/wlog" }, undef,
                    why_outside('the write root CLAUDE_PLUGIN_OPTION_LOG_DIR', "$h/wlog")],
                   ["GIT_DIR $h", { HOME => "$tmp/home", GIT_DIR => $h }, undef, why_outside('the write root GIT_DIR', $h)],
                   ["STORE_TEST_TRACE $out/t", { HOME => "$tmp/home", STORE_TEST_TRACE => "$out/t" }, undef,
                    why_outside('the write root STORE_TEST_TRACE', "$out/t")],
                   ($links ? (["DISPOSABLE_ROOT through a link out", { HOME => "$tmp/home", CLAUDE_PLUGIN_OPTION_DISPOSABLE_ROOT => "$tmp/wl/out/d" }, undef,
                               qr/[:;] the write root CLAUDE_PLUGIN_OPTION_DISPOSABLE_ROOT \Q$tmp\E\/wl\/out\/d resolves outside this run's work dirs/]) : ()),
                   ["TMPDIR $h/t", { HOME => "$tmp/home", TMPDIR => "$h/t" }, undef, why_in_home('TMPDIR', "$h/t", $h)],
                   ["a value in $h", { HOME => "$tmp/home", SOME_DIR => "$h/x" }, undef, why_in_home('SOME_DIR', "$h/x", $h)],
                   ["argv --root $h/hr", { HOME => "$tmp/home" }, ['/usr/bin/perl', 'x', '--root', "$h/hr"], why_outside('the argv --root', "$h/hr")],
                   ["argv --out=$out/o", { HOME => "$tmp/home" }, ['/usr/bin/perl', 'x', "--out=$out/o"], why_outside('the argv --out', "$out/o")],
                   ["argv word $h/x", { HOME => "$tmp/home" }, ['/usr/bin/perl', "$h/x"], why_in_home('an argv word', "$h/x", $h)]) {
            my $died = !eval { child_guard(with_profile($t->[1]), 'a test child', $t->[2]); 1 };
            push @e, "child_guard let $t->[0] pass" . ($died ? ", or refused it for another reason: $@" : '') unless $died && $@ =~ /\Arun\.pl: refused to start a test child.*$t->[3]/;
        }
    }
    push @e, "child_guard refused a value and an argv word in this checkout: $@"
        unless eval { child_guard(with_profile({ HOME => "$tmp/home", SOME_DIR => "$REPO/tests" }), 'a test child', ['/usr/bin/perl', "$HERE/run.pl"]); 1 };
    # the program run (argv[0]) is read, as PATH's folders are: one installed in a home passes
    for my $h (@REAL_HOMES) {
        push @e, "child_guard refused a program in $h as argv[0]: $@"
            unless eval { child_guard(with_profile({ HOME => "$tmp/home" }), 'a test child', ["$h/.local/opt/tool", '-v']); 1 };
    }
    # git: a gitfile, a core.worktree or a -C that leads out of the work dirs is refused, for a
    # setup git step and for a child whose cwd is in such a repository
    util::mkdir_p($_) for "$tmp/gr", "$tmp/gw/.git";
    write_text("$tmp/gr/.git", "gitdir: $out/repo/.git\n");
    write_text("$tmp/gw/.git/config", "[core]\n\trepositoryformatversion = 0\n\tworktree = $out/w\n");
    for my $g (['a git step in a gitfile repo that names a repository outside', { git => ['config', 'plant.c', '1'], cwd => "$tmp/gr" },
                qr/git: the repository \Q$tmp\E\/gr\/\.git names \Q$out\E\/repo\/\.git lies outside/],
               ['a git step in a repo whose core.worktree lies outside', { git => ['status'], cwd => "$tmp/gw" },
                qr/git: core\.worktree in \Q$tmp\E\/gw\/\.git\/config \Q$out\E\/w lies outside/],
               ['a git step with -C outside', { git => ['-C', $out, 'init', '-q'] }, qr/the folder a git command works in \Q$out\E lies outside/],
               ['a git step with --git-dir outside', { git => ["--git-dir=$out/.git", 'init', '-q'] }, qr/git's --git-dir \Q$out\E\/\.git lies outside/],
               ['a git step with -c core.worktree outside', { git => ['-c', "core.worktree=$out", 'status'] }, qr/git's -c core\.worktree \Q$out\E lies outside/]) {
        my $died = !eval { setup($g->[1], { %V0 }, {}, {}, $cdir); 1 };
        push @e, "setup let $g->[0] pass" . ($died ? ", or refused it for another reason: $@" : '') unless $died && $@ =~ /\Arun\.pl: refused: $g->[2]/;
    }
    my $gd = !eval { child_guard(with_profile({ HOME => "$tmp/home" }), 'a test child', ['/bin/sh', '-c', 'exit 0'], "$tmp/gr"); 1 };
    push @e, 'child_guard let a cwd in a gitfile repo that names a repository outside pass' unless $gd && $@ =~ /refused to start .*git: /;
    push @e, guard_form_plants($tmp, $out, $cdir, \%V0);
    push @e, hardlink_plants($tmp, $cdir, \%V0);
    push @e, swap_plants($tmp, $cdir, \%V0);
    push @e, parallel_plants($tmp, $cdir, \%V0);
    push @e, helper_call_plants($tmp, $cdir, \%V0, "$STAGE/$LAUNCHER_DIR/$BRAND-store");
    if ($HELPER_SANDBOXED) { push @e, helper_sandbox_plants($tmp, $cdir, \%V0) }
    else { case_note "#   child_guard: the helper runs outside the OS sandbox here ($SANDBOX): its helper sandbox plants were not run\n" }
    if ($SANDBOX ne 'none' && !(defined $HELPER && $HELPER =~ /\Acmd=/)) { push @e, record_root_plants($tmp, $cdir, \%V0) }
    else { case_note "#   child_guard: no OS write sandbox here, or --helper cmd=: the record root plants were not run\n" }
    # Windows (MSYS) spellings, read here with a stand-in posix_of (C:\x -> /x; Z: has none) and its
    # inverse win_of (/x -> C:\x): a drive-form value in a real .claude, one with no POSIX spelling,
    # a ;-list part. The pair is a mount table of its own, so msys_canon (child_path's last step)
    # reads a path back to itself, as the real pair does with Git Bash's table:
    # with the stand-in posix_of alone, msys_canon took the real win_of, which under Git Bash's
    # perl answers from that table (/tmp/x -> C:\k\t\x, /c/k/h -> C:\k\h), and the stand-in then
    # dropped the drive and the mount (read as /k/t/x, /k/h), so the relative LOG_DIR rows below
    # failed there; where perl has no Cygwin sub (the Mac) win_of answered none and they passed.
    # This win_of keeps Git Bash's drive form as it is (/c/k/h -> C:\c\k\h -> /c/k/h): the real
    # homes on the PC are in that form (the kit's iso home, the profile as /c/Users/<name>), and
    # reading it (C:\k\h) would drop the drive (read as /k/h) in the per-home rows. The drive form
    # is read only for the two rows after them, through a win_of of their own.
    {
        no warnings qw(redefine once);
        local $Isolate::WINDOWS = 1;
        local @Isolate::CFG_TEXTS = ();
        local *Isolate::posix_of = sub { my ($p) = @_; return $p unless defined $p && $p =~ m{\A([A-Za-z]):[\\/](.*)\z}s;
                                         my ($dl, $r) = (lc $1, $2); $r =~ s{\\}{/}g; return $dl eq 'z' ? undef : "/$r" };
        local *Isolate::win_of = sub { my ($p) = @_; return undef unless defined $p && $p =~ m{\A/};
                                       (my $w = "C:$p") =~ s{/}{\\}g; return $w };
        # (each for the reason it tests, its own key first: the real .claude a drive form names,
        # the real home a ;-list part lies in, no POSIX spelling, a relative root read outside)
        for my $h (@REAL_HOMES) {
            (my $wh = "C:$h") =~ s{/}{\\}g;
            my $lr = ('..\\' x 40) . substr($wh, 3) . '\\.claude\\x';
            for my $t (["a drive-form value in $h\\.claude", { CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT => "$wh\\.claude\\handoffs" },
                        qr/\ACLAUDE_PLUGIN_OPTION_HANDOFF_ROOT lies in or names the real .*\/\.claude\z/i],
                       ["a drive-form ;-list part in $h\\.claude", { SOME_PATH => "/usr/bin;$wh\\.claude\\bin" },
                        qr/\ASOME_PATH \Q$h\E\/\.claude\/bin lies in the real home \Q$h\E \(/],
                       ['a drive-form value with no POSIX spelling', { SOME_DIR => 'Z:\\x' }, qr/\ASOME_DIR Z:\\x has no POSIX spelling here to check\z/],
                       # a relative root in backslashes from the cwd (w\t on the PC)
                       ["a relative backslash LOG_DIR into $h\\.claude", { CLAUDE_PLUGIN_OPTION_LOG_DIR => $lr },
                        qr/\Athe write root CLAUDE_PLUGIN_OPTION_LOG_DIR \Q$lr\E, read as \Q$h\E\/\.claude\/x lies outside this run's work dirs\z/]) {
                my $why = Isolate::problems({ HOME => "$tmp/home", USERPROFILE => "$tmp/home", %{ $t->[1] } }, work_roots(), undef, undef);
                push @e, "Isolate::problems (Windows) let $t->[0] pass, or refused it for another reason: @$why" unless grep { $_ =~ $t->[2] } @$why;
            }
        }
        # a write root in Git Bash's drive form (/c/x) is read in its one spelling (msys_canon), so
        # one in the work dirs passes and one outside them is refused as read in that spelling;
        # without msys_canon both would read as given, /c/... outside every work dir. Here win_of
        # also reads the drive form (/c/x -> C:\x), as /tmp/x and /c/<the /tmp folder>/x agree
        # under Git Bash's table; only for these two rows (above: the real homes' drive form)
        local *Isolate::win_of = sub { my ($p) = @_; return undef unless defined $p && $p =~ m{\A/};
                                       my $w = $p =~ m{\A/([A-Za-z])(/.*)?\z}s ? uc($1) . ':' . ($2 // '/') : "C:$p";
                                       $w =~ s{/}{\\}g; return $w };
        my $why = Isolate::problems({ HOME => "$tmp/home", USERPROFILE => "$tmp/home", CLAUDE_PLUGIN_OPTION_LOG_DIR => "/c$tmp/ok/logs" },
                                    work_roots(), undef, undef);
        push @e, "Isolate::problems (Windows) refused a LOG_DIR in the work dirs in the drive form /c$tmp/ok/logs: @$why"
            if grep { /CLAUDE_PLUGIN_OPTION_LOG_DIR/ } @$why;
        $why = Isolate::problems({ HOME => "$tmp/home", USERPROFILE => "$tmp/home", CLAUDE_PLUGIN_OPTION_LOG_DIR => '/c/no-work-dir/logs' },
                                 work_roots(), undef, undef);
        push @e, "Isolate::problems (Windows) let a LOG_DIR outside the work dirs in the drive form /c/no-work-dir/logs pass, or did not read it as /no-work-dir/logs: @$why"
            unless grep { /\Athe write root CLAUDE_PLUGIN_OPTION_LOG_DIR \/c\/no-work-dir\/logs, read as \/no-work-dir\/logs lies outside this run's work dirs\z/ } @$why;
    }
    # the OS write sandbox (macOS sandbox-exec, Linux bwrap): what no text rule reads, a path
    # split across shell code, a `.` inside a script, a stub's body, a link a child makes,
    # cannot write outside the work dirs (urun starts each in it)
    if ($SANDBOX ne 'none') {
        (my $op = $out) =~ s{/[^/]+\z}{};
        (my $on = $out) =~ s{\A.*/}{};
        setup({ stub => 'wout', script => "mkdir '$out'" }, { %V0 }, {}, {}, $cdir);
        for my $c (['sh -c with the path split', ['/bin/sh', '-c', "cd '$op' && mkdir '$on'; exit 0"]],
                   ['sh -c with a . part', ['/bin/sh', '-c', "mkdir '$op/./$on'; exit 0"]],
                   ["a stub's body", ['/bin/sh', '-c', "'$tmp/bin/wout'; exit 0"]],
                   ['a link a child makes, then a write through it', ['/bin/sh', '-c', "ln -s '$op' '$tmp/clink' && mkdir '$tmp/clink/$on'; exit 0"]]) {
            urun($c->[1], timeout_ms => 20000);
            push @e, "the sandbox let $c->[0] write outside the work dirs" if -e $out;
            rmdir $out;
        }
        # the link out the last form made: gone, so a kept case folder holds no link out that
        # would refuse every later start outside the sandbox (inproc_guard, child_guard outside)
        unlink "$tmp/clink" if -l "$tmp/clink";
    } else {
        case_note "#   child_guard: no OS write sandbox on this host: its sandbox plants were not run\n";
    }
    # and the same forms inside $TMP pass (the link forms where a link can be made: without
    # symlinks a symlink step ends its case with "no real symlinks here")
    case_note "#   child_guard: no real symlinks here: the symlink forms inside \$TMP were not run\n" unless $links;
    for my $g (grep { $links || $_->[0] !~ /link/ }
               ['a write in $TMP', { write => "$tmp/ok/w.txt", text => 'x' }],
               ['a symlink in $TMP to $TMP', { symlink => "$tmp/ok/l", to => "$tmp/home" }],
               ['a relative symlink in $TMP', { symlink => "$tmp/ok/l2", to => '../home' }],
               ['a write through a link in $TMP', { write => "$tmp/ok/l/w.txt", text => 'x' }]) {
        push @e, "setup refused $g->[0]: $@" unless eval { setup($g->[1], { %V0 }, {}, {}, $cdir); 1 };
    }
    my $r = urun(['/bin/sh', '-c', 'printf "%s\n" "$HOME"; claude -p hi >/dev/null 2>&1; printf "%s\n" "$?"'], timeout_ms => 20000);
    my ($home, $code) = split /\n/, $r->{out} // '';
    push @e, 'a urun child saw HOME ' . ($home // 'none') . ", want $ENV{HOME}" unless ($home // '') eq $ENV{HOME};
    push @e, 'claude from a child exited ' . ($code // 'nothing') . ", want the stub's 1" unless ($code // '') eq '1';
    push @e, 'the stub claude saw no call' unless (util::read_file("$RUN_TMP/stub-bin/claude-called") // '') =~ /^claude -p hi$/m;
    return @e;
}
# docker_endpoint(docker config folder, docker path) -> the docker endpoint (unix://..., tcp://...,
# ssh://...) of the context the folder's config.json names (or DOCKER_CONTEXT), as `docker
# context inspect` reads it with DOCKER_CONFIG at that folder (read-only; the child keeps the
# runner's temp HOME, so home_guard checks it as any other); '' when no context or "default" is
# named (the CLI's own default socket), docker is missing or the answer is no endpoint. A context
# that needs TLS files (DOCKER_TLS_VERIFY, DOCKER_CERT_PATH) is not carried over: such a host gives
# the runner DOCKER_HOST and those itself, which the docker children inherit.
# docker_config_copy(dir) -> a new folder in the run dir holding dir's config.json and every
# contexts/meta/<id>/meta.json there (regular files only, no link followed), else undef
sub docker_config_copy {
    my ($dir) = @_;
    my $to = "$RUN_TMP/docker-config-" . util::rand_hex(4);
    my @f = ('config.json', map { "contexts/meta/$_/meta.json" } grep { !-l "$dir/contexts/meta/$_" } util::list_dir("$dir/contexts/meta"));
    for my $f (@f) {
        my $s = "$dir/$f";
        next if -l $s || !-f _;
        my $t = util::read_file($s);
        next unless defined $t;
        (my $d = "$to/$f") =~ s{/[^/]+\z}{};
        util::mkdir_p($d);
        util::write_atomic("$to/$f", $t, 0600);
    }
    return -d $to ? $to : undef;
}
sub docker_endpoint {
    my ($dir, $docker) = @_;
    return '' unless defined $dir && defined $docker && $docker ne '';
    my $ctx = $ENV{DOCKER_CONTEXT};
    if (!defined $ctx || $ctx eq '') {
        my $text = -f "$dir/config.json" ? util::read_file("$dir/config.json") : undef;
        my $cfg = defined $text ? eval { jsonc::decode($text) } : undef;
        $ctx = ref $cfg eq 'HASH' && defined $cfg->{currentContext} && !ref $cfg->{currentContext} ? $cfg->{currentContext} : '';
    }
    return '' if $ctx eq '' || $ctx eq 'default';
    # this runner's own tool, outside the sandbox. Isolate's real-home rule refuses a DOCKER_CONFIG
    # in a real home, so a config folder outside the work dirs (the real HOME's ~/.docker) is read
    # by this runner and the docker CLI gets a copy of what `context inspect` reads (config.json and
    # each context's meta.json, regular files only) in the run dir; a folder in the work dirs (the
    # lib step's stand-ins) is given as it is
    my $cfg = @{ Isolate::path_problems($dir, work_roots(), what => 'the docker config folder') } ? docker_config_copy($dir) : $dir;
    return '' unless defined $cfg;
    my $r = eval { run_cmd([$docker, 'context', 'inspect', '--format', '{{.Endpoints.docker.Host}}', $ctx], timeout_ms => 20000,
                           env => { DOCKER_CONFIG => $cfg, DOCKER_HOST => undef, DOCKER_CONTEXT => undef }, trusted => 1) }
        // { exit => 1 };
    (my $host = $r->{exit} == 0 ? $r->{out} // '' : '') =~ s/\s+\z//;
    return $host =~ m{\A(?:unix|tcp|ssh|npipe)://\S+\z} ? $host : '';
}

# ---------------------------------------------------------------- U-06 (builtin user_regex_bound)
# u06_within(seconds, code) -> the lines code returns, run in a forked child (its own process
# group) that is killed with its group once it has used `seconds` of CPU (an unbounded pattern
# backtracks on the CPU): one "hung" line then. The CPU, not the wall clock, because a busy
# machine stretches a check without making it hang (U-06 under load: checks that need 3 s of CPU
# took over 20 s, and failed as hung). The wall clock only ends a child that waits without using
# CPU, after 6 times `seconds`, or after `seconds` where the CPU timer is missing (no
# Time::HiRes). A line that starts with "# " is printed as a note, not returned as an error.
sub u06_within {
    my ($secs, $code) = @_;
    my $cpu_timer = eval { require Time::HiRes; die "no setitimer\n" unless defined &Time::HiRes::setitimer; Time::HiRes::ITIMER_PROF(); 1 } ? 1 : 0;
    my $wall = $cpu_timer ? 6 * $secs : $secs;
    pipe(my $r, my $w) or return ("pipe: $!");
    home_guard(\%ENV, 'u06 check child');
    my $pid = fork();
    return ("fork: $!") unless defined $pid;
    if ($pid == 0) {
        close $r;
        setpgrp(0, 0);
        # the kernel ends this process (SIGPROF) when its CPU, user and system, reaches `seconds`;
        # fork clears the timer, so the pattern children run without it
        Time::HiRes::setitimer(Time::HiRes::ITIMER_PROF(), $secs) if $cpu_timer;
        my @e = eval { $code->() };
        push @e, "died: $@" if $@;
        my $out = join('', map { (my $x = $_) =~ s/\n/ /g; "$x\n" } @e);
        utf8::encode($out) if utf8::is_utf8($out);
        my $off = 0;
        while ($off < length $out) { my $n = syswrite($w, $out, length($out) - $off, $off); last unless $n; $off += $n }
        POSIX::_exit(0);
    }
    close $w;
    my ($buf, $rin, $eof) = ('', '', 0);
    vec($rin, fileno($r), 1) = 1;
    my $end = util::clock_ms() + $wall * 1000;
    while ((my $left = $end - util::clock_ms()) > 0) {
        my $n = select(my $ro = $rin, undef, undef, $left / 1000);
        next if $n == 0 || ($n < 0 && $!{EINTR});
        last if $n < 0;
        my $got = sysread($r, my $c, 65536);
        if (!$got) { $eof = 1; last }
        $buf .= $c;
    }
    close $r;
    if (!$eof) { kill 'KILL', -$pid; kill 'KILL', $pid; waitpid($pid, 0); return ("hung: no answer within $wall s (a pattern ran without a time bound)") }
    waitpid($pid, 0);
    if (my $sig = $? & 127) {
        kill 'KILL', -$pid;
        return ($sig == POSIX::SIGPROF() ? "hung: no answer after $secs s of CPU (a pattern ran without a time bound)" : "the check died by signal $sig");
    }
    utf8::decode($buf);
    my @l = split /\n/, $buf;
    case_note "#   " . substr($_, 2) . "\n" for grep { /\A# / } @l;
    return grep { !/\A# / } @l;
}

# u06_check(check, args) -> errors of one U-06 check (in the u06_within child). args: limit and
# budget (lib/userre.pm, default 0.5 and 3 s), max_call_ms (prod-normal, default 50), seed,
# no_hires (1: the clock of a perl without Time::HiRes, STORE_TEST_NO_HIRES), cpu_share (the
# CPU share of its limit that makes a stop the pattern's, default 0 here: every stop is
# `timeout`, whatever the machine's load; the `load` check sets it out of reach).
sub u06_check {
    my ($check, $o) = @_;
    no warnings 'once';
    my @e;
    my $lim = $o->{limit} // 0.5;
    local $ENV{STORE_TEST_MODE} = '1';
    local $ENV{STORE_TEST_NO_HIRES} = $o->{no_hires} ? '1' : '0';
    # the rows a stop writes (checks with a session folder) take their pid from here: without it
    # the first row walked this process's ancestors with ps and lsof, which took seconds on a
    # busy machine (U-06 under load: 10 s, then the check was killed as hung)
    local $ENV{STORE_TEST_CLAUDE_PID} = "$$:u06";
    # without lib/userre.pm (the code before U-06) the same calls run unbounded and hang
    my $have = defined &userre::limits;
    userre::limits($lim, $o->{budget} // 3) if $have;
    userre::clear() if $have;
    $userre::CPU_SHARE = $o->{cpu_share} // 0;
    my $allowed = sub { defined &settings::relaunch_allowed ? settings::relaunch_allowed(@_) : scalar grep { $_[0] =~ $_ } @{ $_[1]{allow} } };
    local %rc::R = ();
    my $bound = int(($lim + 0.7) * 1000);    # one stopped pattern: its limit, the fork and the kill
    my $long = ('a' x 100_000) . 'b';         # (a+)+$ backtracks quadratically from every a: minutes
    my $timed = sub { my $t0 = util::clock_ms(); my @r = $_[0]->(); return (util::clock_ms() - $t0, @r) };
    # $cpu_timed->(code) -> (the CPU ms this process and its reaped children used in code, what
    # code returns): the upper bound on work done in this process, which a busy machine stretches
    # in real time without adding to it (U-06 under load: a 202-character name took 706 ms of
    # real time against the 500 ms allowed); a pattern that backtracks spends it on the CPU
    my $cpu_timed = sub { my @c0 = times; my @r = $_[0]->(); my @c1 = times; my $c = 0; $c += $c1[$_] - $c0[$_] for 0 .. 3; return (int(1000 * $c), @r) };
    my $stopped = sub { join(' ', map { join(':', @$_) } @userre::STOPPED) };
    my $want_stopped = sub { my ($w) = @_; return $stopped->() eq $w ? () : ('stopped [' . $stopped->() . "], want [$w]") };
    # $ran->(code) -> ([the `at` of each entry code handed to a pattern child], what code returns);
    # $child_ms: the real time code spent in pattern children; $late_ms: how much later than asked
    # the helper woke from the waits that ran out (a busy machine's scheduling, not the helper's
    # deadline). Whether a pattern ran is seen where it runs, not read from how long the call took
    # (a busy machine stretched a call that ran nothing slow past the 300 ms such checks allowed),
    # and the children's time is theirs alone, without the caller's own work around them
    # @child_res: what each pattern child of the last $ran call gave back (why it stopped, if it
    # did), with u06 => {ms, late: its real time and late wake-ups; cap: the budget the helper gave
    # it; ready: when the helper read its ready line (undef: never); waits: [called, returned, 1
    # when it found something to read] for each of the helper's waits; line: when the helper took
    # each line it read}, in real ms from the child's start, on the test's own clock (the helper's
    # may be the one without Time::HiRes, whole seconds)
    my $hr = eval { require Time::HiRes; 1 } ? 1 : 0;
    my $rms = sub { return $hr ? Time::HiRes::time() * 1000 : time() * 1000 };
    my ($child_ms, $late_ms, @child_res) = (0, 0);
    my $ran = sub {
        my ($code) = @_;
        my @at;
        ($child_ms, $late_ms, @child_res) = (0, 0);
        no warnings 'redefine';
        my ($real, $real_watch, $cur) = (\&userre::_child, \&userre::_watch);
        local *userre::_child = sub {
            my ($ents, $from, $to) = @_;
            push @at, map { $ents->[$_]{at} } $from .. $to;
            my $t0 = util::clock_ms();
            $cur = { t0 => $rms->(), late => 0, cap => $_[6], waits => [], line => [] };
            my $c = $real->(@_);
            $child_ms += util::clock_ms() - $t0;
            $cur->{ms} = $rms->() - $cur->{t0};
            push @child_res, { %$c, u06 => $cur };
            return $c;
        };
        local *userre::_watch = sub {
            my $sw = $real_watch->();
            my ($wait, $floor, $el, $me, $data, $line) = (@$sw{qw(wait floor el)}, $cur, 0, 0);
            $sw->{wait} = sub {
                my ($t0, $r0) = (util::clock_ms(), $rms->());
                my ($n, @r) = $wait->(@_);
                my ($more, $r1) = (util::clock_ms() - $t0 - int($_[1] * 1000), $rms->());
                $late_ms += $more if defined $n && $n == 0 && $more > 0;
                $me->{late} += $r1 - $r0 - $_[1] * 1000 if defined $n && $n == 0 && $r1 - $r0 > $_[1] * 1000;
                $data = defined $n && $n > 0 ? 1 : 0;
                push @{ $me->{waits} }, [$r0 - $me->{t0}, $r1 - $me->{t0}, $data];
                return ($n, @r);
            };
            # the helper takes a line it read (its ready line first, then each answer) with floor,
            # then reads its clock: the ready time is the helper's own, read just before ours
            $sw->{floor} = sub { $line = $data; return $floor->(@_) };
            $sw->{el} = sub {
                my $v = $el->();
                if ($line) { $line = 0; push @{ $me->{line} }, $rms->() - $me->{t0}; $me->{ready} //= $me->{line}[0] }
                return $v;
            };
            return $sw;
        };
        my @r = $code->();
        return (\@at, @r);
    };
    # $pat_ms->() -> the last $ran call's time in pattern children, less the helper's late wake-ups:
    # what the upper bounds hold to (U-06 under load: a stop at the limit read 1272 ms against the
    # 1200 ms bound, with the caller's own scan and the late wake-ups in it)
    my $pat_ms = sub { return $child_ms - $late_ms };
    my $over = sub {
        my ($what) = @_;
        my $ms = $pat_ms->();
        return $ms > $bound ? (sprintf('%s took %d ms in its child (and %d ms of late wake-ups), over the bound of %d ms', $what, $ms, $late_ms, $bound)) : ();
    };
    # $late->(child, limit, budget) -> 1 when the helper read the child's ready line so late (or
    # never) that the budget's end came before the limit's: ready + limit > budget + the free part
    # of the start. A first try cut by the budget is a busy machine's only then (U-06 review: a
    # helper that ignored the limit passed `budget` as a busy machine 3 times running)
    my $late = sub {
        my ($c, $limit, $budget) = @_;
        my $r = $c->{u06}{ready};
        return 1 unless defined $r;
        my $free = 1000 * ($have ? $userre::FREE_S : 0.05);
        return $r + 1000 * $limit + 1 > 1000 * $budget + ($r < $free ? $r : $free) ? 1 : 0;
    };
    # $busy->(key:at, limit[, budget]) -> why the one stop of the last $ran call was a busy
    # machine's, else ''. First, each stopped child ran, in real time less its late wake-ups, to
    # its limit (the test's: a limit that did not grow stops sooner), to the start's end if the
    # helper never read its ready line, or to the end of the budget it was given, whichever came
    # first (a clock that read too much stops sooner; U-06 review: 2 s in all, whatever the limit,
    # let a limit grown a third pass). Then: `unready` when no child sent its ready line (the
    # pattern never ran); `load` (the pattern got little CPU, by the helper's own count); with
    # budget (the test's, grown with the text), `budget` when the first try's child started so
    # late that the budget ended before its limit, and it ran the whole budget (U-06 review: on
    # 10 MB a child ready after 0.2 s was cut at 3.1 s, and failed; a budget that did not grow
    # stops at 0.4 s). The checks that want a normal pattern run to the end take the real CPU
    # share and run such a call again: the design gives a busy machine the safe side for that call
    my $busy = sub {
        my ($ka, $limit, $budget) = @_;
        return '' unless @userre::STOPPED && @child_res;
        my $start = $have ? $userre::START_S : 1;
        my $ran_ms = sub { return $_[0]{u06}{ms} - $_[0]{u06}{late} };
        for my $c (grep { defined $_->{why} } @child_res) {
            my $want = defined $c->{u06}{ready} ? $limit : $start;
            $want = $c->{u06}{cap} if defined $c->{u06}{cap} && $c->{u06}{cap} < $want;
            return '' if $ran_ms->($c) < 1000 * $want - 5;
        }
        return 'unready' unless grep { defined $_->{u06}{ready} } @child_res;
        # the stop of this key and position (ticket-own-time spends the budget on another key first)
        my $st = join(' ', map { $_->[2] } grep { "$_->[0]:$_->[1]" eq $ka } @userre::STOPPED);
        return 'load' if $st eq 'load';
        return '' unless defined $budget && $st eq 'budget' && @child_res == 1;
        return $late->($child_res[0], $limit, $budget) && $ran_ms->($child_res[0]) >= 1000 * $budget - 5 ? 'budget' : '';
    };
    # $kids->() -> the last $ran call's children, for a message: why each stopped, its real time
    # less its late wake-ups, and when the helper read its ready line
    my $kids = sub {
        return join(', ', map { sprintf('%s after %d ms, ready at %s', $_->{why} // 'done', $_->{u06}{ms} - $_->{u06}{late},
                                        defined $_->{u06}{ready} ? int($_->{u06}{ready}) . ' ms' : 'never') } @child_res);
    };
    # $starts->(file) -> a pattern that backtracks like (a+)+$ and, in its child, first writes the
    # child's pid to file, once: the child has let go of the helper's descriptors by then. Checks
    # act on the helper while its pattern runs, not after a fixed sleep (300 ms missed a child
    # that started later on a busy machine), and list no processes (ps and pgrep took seconds)
    my $starts = sub {
        my ($f) = @_;
        my $told = 0;
        my $tell = sub { return if $told++; open(my $h, '>', "$f.part") or return; print $h $$; close $h; rename "$f.part", $f };
        return qr/(?{ $tell->() })(a+)+$/;
    };
    # $started->(file, since ms) -> the pid in file once it is there (up to 10 s), no sooner than
    # 300 ms after since (the helper set its signal handlers right after the fork)
    my $started = sub {
        my ($f, $t0) = @_;
        util::sleep_ms(20) until -s $f || util::clock_ms() - $t0 > 10_000;
        util::sleep_ms(300 - (util::clock_ms() - $t0)) if util::clock_ms() - $t0 < 300;
        my ($p) = (util::read_file($f) // '') =~ /\A([0-9]+)\z/;
        unlink $f;
        return $p;
    };
    if ($check eq 'prod') {
        # a stopped production pattern counts as production, and is not run again
        my $p = settings::prod({ values => { prod_patterns => 'acme-eu1;(a+)+$' } });
        my (undef, $id) = $ran->(sub { settings::prod_class("echo $long", $p) });
        push @e, 'a stopped prod pattern gave ' . ($id // 'no class') . ', want user-prod-2 (production)' unless ($id // '') eq 'user-prod-2';
        push @e, $over->('the catastrophic pattern'), $want_stopped->('prod_patterns:2:timeout');
        # the pattern child is this process's own: any child left, running or not reaped, is it
        # (waitpid needs no ps or pgrep, which took seconds on a busy machine)
        my $left = waitpid(-1, POSIX::WNOHANG());
        push @e, 'a pattern child was left: ' . ($left > 0 ? "$left, not reaped" : 'still running') if $left != -1;
        my ($at, $ms);
        ($at, $ms, $id) = $ran->(sub { $timed->(sub { settings::prod_class("echo x$long", $p) }) });
        push @e, "the stopped pattern ran again ($ms ms)" if grep { $_ == 2 } @$at;
        push @e, 'the next call gave ' . ($id // 'no class') . ', want user-prod-2' unless ($id // '') eq 'user-prod-2';
        return @e;
    }
    if ($check eq 'prod-normal') {
        my $p = settings::prod({ values => { prod_patterns => '--context=acme-eu1;db\.acme\.internal' } });
        my %want = ('kubectl get pods --context=acme-eu1' => 'user-prod-1', 'psql -h db.acme.internal -c 1' => 'user-prod-2',
                    'kubectl get pods --context=prod-eu' => 'prod-token', 'git status' => undef);
        for my $t (sort keys %want) {
            my $g = settings::prod_class($t, $p);
            push @e, "'$t' gave " . ($g // 'none') . ', want ' . ($want{$t} // 'none') unless ($g // '') eq ($want{$t} // '');
        }
        push @e, 'a list of texts: no class' unless (settings::prod_class(['git status', 'psql -h db.acme.internal'], $p) // '') eq 'user-prod-2';
        my $n = 20;
        my $max = $o->{max_call_ms} // 50;
        # the cost is the CPU, this process's and its children's: a busy machine makes each fork
        # wait (U-06 under load: 76 ms a call, against the 50 ms allowed) without costing more
        my @c0 = times;
        my ($ms) = $timed->(sub { settings::prod_class("make build-$_", $p) for 1 .. $n });
        my @c1 = times;
        my $cpu = int(1000 * (($c1[0] + $c1[1] + $c1[2] + $c1[3]) - ($c0[0] + $c0[1] + $c0[2] + $c0[3])));
        push @e, sprintf('# U-06 overhead: %.1f ms per call that runs 2 user patterns (one fork), %.1f ms of CPU', $ms / $n, $cpu / $n);
        push @e, "$n calls took $cpu ms of CPU, over $max ms each" if $cpu > $n * $max;
        ($ms) = $timed->(sub { settings::prod_class('make build-1', $p) });
        push @e, sprintf('# U-06 the same call again: %d ms (kept answer)', $ms);
        push @e, 'stopped [' . $stopped->() . '] on normal input' if @userre::STOPPED;
        return @e;
    }
    if ($check eq 'secret') {
        # a stopped secret rule counts as a hit of its class over the whole text: a stopped HARD
        # rule withholds everywhere; a stopped WARN rule does what a WARN hit does
        my $ids = sub { join(',', map { "$_->{rule}/$_->{class}" } @{ $_[0] || [] }) };
        my $dir = "$RUN_TMP/u06-$$";
        util::mkdir_p($dir);
        write_text("$dir/big.txt", "plain\n$long\n", '0600');
        write_text("$dir/big.log", "plain\n$long\n", '0600');
        {
            local %rc::R = (settings => { values => { secret_extra_rules => 'WARN:FOO-[A-Z];HARD:(a+)+$' } });
            my (undef, $h) = $ran->(sub { secrets::scan("token FOO-A\n$long") });
            push @e, 'HARD stopped: scan [' . $ids->($h) . '], want user-warn-1/WARN and regex-timeout/HARD'
                unless $ids->($h) =~ m{user-warn-1/WARN} && $ids->($h) =~ m{regex-timeout/HARD};
            push @e, $over->('scan'), $want_stopped->('secret_extra_rules:2:timeout');
            my ($red) = secrets::redact("plain text\n$long");
            push @e, 'HARD stopped: redact kept text: ' . substr($red, 0, 60) unless $red eq '[redacted:regex-timeout]';
            my ($red2, $rh) = secrets::redact("plain text\n$long", ['HARD']);
            push @e, 'HARD stopped: a HARD-only redaction kept text' unless $red2 eq '[redacted:regex-timeout]' && $ids->($rh) eq 'regex-timeout/HARD';
            my ($cl) = secrets::classify_file("$dir/big.txt");
            push @e, "HARD stopped: classify_file (a text file): $cl, want withhold" unless $cl eq 'withhold';
            my ($cl2, undef, $raw) = secrets::classify_file("$dir/big.log");
            my ($copy) = defined $raw ? secrets::redact($raw) : ('');
            push @e, "HARD stopped: classify_file (a log): $cl2 with a copy that keeps text" unless $cl2 eq 'redact' && $copy eq '[redacted:regex-timeout]';
        }
        userre::clear() if $have;
        {
            local %rc::R = (settings => { values => { secret_extra_rules => 'HARD:ACME-[0-9]{12};WARN:(a+)+$' } });
            my (undef, $h) = $ran->(sub { secrets::scan("token ACME-123456789012\n$long") });
            push @e, 'WARN stopped: scan [' . $ids->($h) . '], want user-hard-1/HARD and regex-timeout/WARN'
                unless $ids->($h) eq 'user-hard-1/HARD,regex-timeout/WARN';
            push @e, $over->('scan'), $want_stopped->('secret_extra_rules:2:timeout');
            my ($red) = secrets::redact("plain text\n$long");
            push @e, 'WARN stopped: redact kept text: ' . substr($red, 0, 60) unless $red eq '[redacted:regex-timeout]';
            # the summary copy's redaction (HARD only, copies.pm): the user's HARD hit only, no
            # regex-timeout hit, the rest kept, as a WARN hit would be
            my ($red2, $rh) = secrets::redact("x ACME-123456789012 y\n$long", ['HARD']);
            push @e, 'WARN stopped: a HARD-only redaction gave [' . $ids->($rh) . '] ' . substr($red2, 0, 40)
                unless $ids->($rh) eq 'user-hard-1/HARD' && $red2 eq "x [redacted:user-hard-1] y\n$long";
            my ($cl, undef, $raw) = secrets::classify_file("$dir/big.txt");
            my ($copy) = defined $raw ? secrets::redact($raw) : ('');
            push @e, "WARN stopped: classify_file (a text file): $cl with a copy that keeps text" unless $cl eq 'redact' && $copy eq '[redacted:regex-timeout]';
        }
        unlink "$dir/big.txt", "$dir/big.log";
        rmdir $dir;
        return @e;
    }
    if ($check eq 'secret-normal') {
        local %rc::R = (settings => { values => { secret_extra_rules => 'HARD:ACME-[0-9]{12};WARN:FOO-[A-Z]' } });
        my $got = join(',', map { "$_->{rule}/$_->{class}/$_->{count}" } @{ secrets::scan("token ACME-123456789012 FOO-AFOO-B\n") });
        push @e, "scan [$got], want [user-hard-1/HARD/1,user-warn-2/WARN/2]" unless $got eq 'user-hard-1/HARD/1,user-warn-2/WARN/2';
        my ($red, $rh) = secrets::redact('x ACME-123456789012 FOO-AFOO-B y');
        push @e, "redact: '$red'" unless $red eq 'x [redacted:user-hard-1] [redacted:user-warn-2] y';
        my $n = join(',', map { "$_->{rule}:$_->{count}" } @$rh);
        push @e, "redact hits [$n]" unless $n eq 'user-hard-1:1,user-warn-2:2';
        ($red) = secrets::redact('x ACME-123456789012 FOO-AFOO-B y', ['HARD']);
        push @e, "redact HARD only: '$red'" unless $red eq 'x [redacted:user-hard-1] FOO-AFOO-B y';
        push @e, 'stopped [' . $stopped->() . '] on normal input' if @userre::STOPPED;
        return @e;
    }
    if ($check eq 'ticket') {
        # the subject is cut to 256 characters, so the catastrophic pattern is exponential: (a{1,30}){1,30}$
        # A child that starts late on a busy machine (the helper read its ready line after 0.4 s,
        # or never) lets the ticket's own time cut it first (`budget`, no ticket either, as
        # designed): that call runs again, up to 3 times ($busy); a cut after an earlier start fails
        my ($tl, $tr) = $have ? ($userre::KEY_LIMIT_S{ticket_pattern}, $userre::RESERVE_S{ticket_pattern}) : (0.25, 0.6);
        for my $t (1 .. 3) {
            userre::clear() if $have;
            my (undef, $tk) = $ran->(sub { settings::ticket(('a' x 250) . 'b', { values => { ticket_pattern => '(a{1,30}){1,30}$' } }) });
            my $cut = $stopped->() eq 'ticket_pattern:1:budget' && $busy->('ticket_pattern:1', $tl, $tr) =~ /\A(?:budget|unready)\z/;
            next if $cut && $t < 3;
            push @e, "a stopped ticket pattern gave '$tk', want no ticket" if defined $tk;
            push @e, $over->('the catastrophic pattern');
            push @e, $cut ? '# U-06 ticket: its own time cut the catastrophic pattern 3 times (a busy machine)' : $want_stopped->('ticket_pattern:1:timeout');
            last;
        }
        for my $c (['feature/lab_77-x', '(lab_[0-9]+)', 'lab_77'], ['feature/LAB-7-retry', 'LAB-[0-9]+', 'LAB-7'],
                   ['main', '(lab_[0-9]+)', undef], ['feature/x/../y', 'feature/(x/\.\./y)', undef],
                   ['feature/LAB-7-retry', '[A-Z][A-Z0-9]+-[0-9]+', 'LAB-7']) {
            # normal patterns, with the real CPU share: a busy machine may stop both tries as
            # `load` after their whole time, or a child that starts late may let the ticket's own
            # time cut the first, which gives no ticket, as designed: that call runs again, up to
            # 3 times
            $userre::CPU_SHARE = 0.5;
            my $g;
            for my $t (1 .. 3) {
                userre::clear() if $have;
                (undef, $g) = $ran->(sub { settings::ticket($c->[0], { values => { ticket_pattern => $c->[1] } }) });
                last if ($g // '') eq ($c->[2] // '');
                last unless $t < 3 && $busy->('ticket_pattern:1', $have ? $userre::KEY_LIMIT_S{ticket_pattern} : 0.25,
                                               $have ? $userre::RESERVE_S{ticket_pattern} : 0.6);
            }
            push @e, "ticket '$c->[0]' /$c->[1]/: " . ($g // 'none') . ', want ' . ($c->[2] // 'none') . (@userre::STOPPED ? ' (stopped [' . $stopped->() . '])' : '')
                unless ($g // '') eq ($c->[2] // '');
        }
        return @e;
    }
    if ($check eq 'relaunch') {
        # a stopped relaunch_allow pattern does not match: the job asks
        my $rl = settings::relaunch({ values => { relaunch_allow => '^make test$;^(a+)+$' } });
        push @e, "'make test' is not allowlisted" unless $allowed->('make test', $rl);
        push @e, "'make deploy' is allowlisted" if $allowed->('make deploy', $rl);
        my (undef, $ok) = $ran->(sub { $allowed->($long, $rl) });
        push @e, 'a stopped relaunch_allow pattern matched (the job must ask)' if $ok;
        push @e, $over->('the catastrophic pattern'), $want_stopped->('relaunch_allow:2:timeout');
        return @e;
    }
    if ($check eq 'protected') {
        # a glob that mixes * and ** keeps the plain translation, bounded: a stopped one protects
        my $p = settings::protected({ values => { protected_branches => 'qa-env;uat/*;**a*a*a*a*a*a*a*a*a*a?' } });
        my $lin = join(' ', map { $_->{linear} // '-' } @{ $p->{globs} });
        push @e, "linear [$lin], want [1 1 0]" unless $lin eq '1 1 0';
        my %want = ('qa-env' => 'user-branch-1', 'uat/eu' => 'user-branch-2', 'uat/eu/x' => undef, 'feat/x' => undef,
                    'x/' . ('a' x 12) => 'user-branch-3');
        for my $t (sort keys %want) {
            my $g = settings::protected_user($t, $p);
            push @e, "'$t' gave " . ($g // 'none') . ', want ' . ($want{$t} // 'none') unless ($g // '') eq ($want{$t} // '');
        }
        my (undef, $id) = $ran->(sub { settings::protected_user(('a' x 200) . '!b', $p) });
        push @e, 'a stopped glob gave ' . ($id // 'none') . ', want user-branch-3 (protected)' unless ($id // '') eq 'user-branch-3';
        push @e, $over->('the catastrophic glob'), $want_stopped->('protected_branches:3:timeout');
        return @e;
    }
    if ($check eq 'name-glob') {
        # a NAME glob compiles to a regex that cannot backtrack: no time bound needed
        local %rc::R = (settings => { values => { secret_extra_rules => 'NAME:*a*a*a*a*a*a*a*a*a*a?' } });
        my ($ms, $d) = $cpu_timed->(sub { secrets::denied_name('/tmp/u06-none/' . ('a' x 200) . '!b') });
        push @e, "a 202-character name took $ms ms of CPU (the glob backtracks)" if $ms > 500;
        push @e, 'a name the glob does not match is denied' if $d;
        push @e, 'a name the glob matches is not denied' unless secrets::denied_name('/tmp/u06-none/' . ('a' x 20) . 'c');
        push @e, 'stopped [' . $stopped->() . '] (a glob needs no bound)' if @userre::STOPPED;
        return @e;
    }
    if ($check eq 'glob-same') {
        # glob_re answers as the plain translation does, on random globs and names (both flavours);
        # a glob that mixes * and ** gives the plain translation's answer through protected_user
        srand($o->{seed} // 6);
        my $plain = sub {
            my ($g, $dbl) = @_;
            my $rx = join '', map { $_ eq '**' ? '.*' : $_ eq '*' ? '[^/]*' : $_ eq '?' ? '[^/]' : quotemeta($_) }
                              grep { $_ ne '' } split($dbl ? qr/(\*\*|\*|\?)/ : qr/(\*|\?)/, $g);
            return qr/\A$rx\z/s;
        };
        my $pick = sub { my ($set, $n) = @_; return join '', map { $set->[ int rand @$set ] } 1 .. $n };
        my ($n, $bad, $mixed) = (0, 0, 0);
        for my $flavour ('name', 'branch') {
            my $dbl = $flavour eq 'branch' ? '**' : undef;
            my @gs = $flavour eq 'name' ? qw(a b * ?) : ('a', 'b', '/', '*', '?', '**');
            my @ns = $flavour eq 'name' ? qw(a b) : qw(a b /);
            for (1 .. 500) {
                my $g = $pick->(\@gs, 1 + int rand 7);
                my $old = $plain->($g, $dbl);
                if (!settings::glob_linear($g, $dbl)) {
                    next if $mixed >= 40;
                    $mixed++;
                    my $p = { globs => [{ id => 'g', re => $old, at => 1, linear => 0 }] };
                    for (1 .. 5) {
                        my $s = 'a' . $pick->(\@ns, int rand 9);
                        $n++;
                        my ($x, $y) = (defined settings::protected_user($s, $p) ? 1 : 0, $s =~ $old ? 1 : 0);
                        push @e, "mixed glob '$g' on '$s': $x, the plain translation $y" if $x != $y && $bad++ < 5;
                    }
                    next;
                }
                my $new = settings::glob_re($g, $dbl);
                for (1 .. 12) {
                    my $s = $pick->(\@ns, int rand 11);
                    $n++;
                    my ($x, $y) = ($s =~ $new ? 1 : 0, $s =~ $old ? 1 : 0);
                    push @e, "$flavour glob '$g' on '$s': $x, the plain translation $y" if $x != $y && $bad++ < 5;
                }
            }
        }
        push @e, "only $n comparisons ($mixed mixed globs)" if $n < 5000 || $mixed < 10;
        push @e, 'stopped [' . $stopped->() . ']' if @userre::STOPPED;
        return @e;
    }
    if ($check eq 'budget') {
        # after this process spent its budget in pattern children, the rest take the safe side unrun
        my $rl = settings::relaunch({ values => { relaunch_allow => '^(a+)+$;^(a{1,30}){1,30}$;^a' } });
        # the first is stopped at its limit; the second at what is left of the budget; the third
        # is not run. A child that starts late on a busy machine (the helper read its ready line
        # after 0.25 s, or never) lets the budget cut the first (all three `budget`, as designed):
        # that call runs again, up to 3 times. A cut after an earlier start fails
        for my $t (1 .. 3) {
            userre::clear() if $have;
            userre::limits(0.3, 0.5) if $have;
            my (undef, $ok) = $ran->(sub { $allowed->($long, $rl) });
            my $first_cut = $stopped->() eq 'relaunch_allow:1:budget relaunch_allow:2:budget relaunch_allow:3:budget';
            if ($first_cut && @child_res && !$late->($child_res[0], 0.3, 0.5)) {
                push @e, sprintf('the budget cut the first pattern, its child ready after %d ms: its 0.3 s limit ends first', $child_res[0]{u06}{ready});
                last;
            }
            next if $first_cut && $t < 3;
            push @e, 'allowlisted after the time ran out (the job must ask)' if $ok;
            push @e, sprintf('took %d ms in pattern children (and %d ms of late wake-ups), over 1600', $pat_ms->(), $late_ms) if $pat_ms->() > 1600;
            if ($first_cut) { push @e, '# U-06 budget: the budget cut the first pattern 3 times (a busy machine)'; last }
            push @e, $want_stopped->('relaunch_allow:1:timeout relaunch_allow:2:budget relaunch_allow:3:budget');
            last;
        }
        return @e;
    }
    if ($check eq 'no-orphan') {
        # the pattern's child ends by its own alarm when the helper is killed mid-match (KILL), and
        # with the helper when the helper is stopped (TERM, as a hook timeout does); the helper is
        # killed while its pattern runs ($starts)
        my @notes;
        my $pidf = "$RUN_TMP/u06-orphan-$$";
        for my $sig ('KILL', 'TERM') {
            userre::clear() if $have;
            # TERM: a 2 s limit, so a child that only ends by its own alarm (2.2 s) fails the 1 s bound
            userre::limits($sig eq 'TERM' ? 2 : 1, 5) if $have;
            unlink $pidf;
            my $ents = [{ re => $starts->($pidf), at => 1 }];
            home_guard(\%ENV, 'u06 orphan child');
            my $g0 = util::clock_ms();
            my $pid = fork();
            return ("fork: $!") unless defined $pid;
            if ($pid == 0) { eval { userre::first('relaunch_allow', $ents, [$long], 'skip') }; POSIX::_exit(0) }
            my @g = grep { defined } $started->($pidf, $g0);
            kill $sig, $pid;
            waitpid($pid, 0);
            return ("$sig: no pattern child under the helper") unless @g;
            my $t0 = util::clock_ms();
            # a child that ended stays a zombie until its new parent reaps it. Its new parent (init
            # on a CI runner) may reap it between `kill 0` and the read of /proc/<pid>/stat: then
            # the read fails and `kill 0` fails too, so it is gone; while being reaped it reads `X`.
            # Read "alive" there, this flipped a gone child back to alive in about 2 rounds in 100
            # under a reaping init (U-06 on the ubuntu runner). Once seen gone it stays gone
            my %seen_gone;
            my $gone = sub {
                my $p = $_[0];
                return 1 if $seen_gone{$p};
                my $st = kill(0, $p) ? util::read_file("/proc/$p/stat") : undef;
                my $g = !kill(0, $p) || (defined $st && $st =~ /\)\s+[ZX]/) ? 1 : 0;
                $seen_gone{$p} = 1 if $g;
                return $g;
            };
            util::sleep_ms(20) while util::clock_ms() - $t0 < 4000 && grep { !$gone->($_) } @g;
            my $ms = util::clock_ms() - $t0;
            my @left = grep { !$gone->($_) } @g;
            if (@left) { kill 'KILL', @left; return ("$sig: the pattern child outlived the killed helper: " . join(' ', @left)) }
            push @e, "TERM: the pattern child ended $ms ms after its helper, want it with the helper (under 1000 ms)" if $sig eq 'TERM' && $ms > 1000;
            push @notes, sprintf('# U-06 orphan check: after %s the pattern child ended %d ms after its helper', $sig, $ms);
        }
        return (@e, @notes);
    }
    if ($check eq 'no-lock') {
        # the pattern child keeps no descriptor of the helper's: a lock the helper held is free as
        # soon as the helper is killed, while the child still runs (U-06 review: the sweep's lock).
        # The helper is killed once its pattern runs ($starts): killed sooner, before the child let
        # go of the lock (a fixed 300 ms on a busy machine), the lock was still held, rightly
        my $f = "$RUN_TMP/u06-lock-$$";
        my $ents = [{ re => $starts->("$f.pid"), at => 1 }];
        home_guard(\%ENV, 'u06 lock child');
        my $t0 = util::clock_ms();
        my $pid = fork();
        return ("fork: $!") unless defined $pid;
        if ($pid == 0) {
            open(my $lk, '>', $f) or POSIX::_exit(2);
            flock($lk, Fcntl::LOCK_EX()) or POSIX::_exit(3);
            userre::clear() if $have;
            userre::limits(1.5, 3) if $have;
            eval { userre::first('relaunch_allow', $ents, [$long], 'skip') };
            POSIX::_exit(0);
        }
        my $g = $started->("$f.pid", $t0);
        kill 'KILL', $pid;
        waitpid($pid, 0);
        return ('the pattern child did not start within 10 s') unless $g;
        open(my $lk, '>', $f) or return ("open $f: $!");
        my $free = flock($lk, Fcntl::LOCK_EX() | Fcntl::LOCK_NB()) ? 1 : 0;
        close $lk;
        unlink $f;
        push @e, "the helper's lock is still held after the helper was killed (the pattern child inherited it)" unless $free;
        return @e;
    }
    if ($check eq 'total') {
        # the budget counts all the time in pattern children, not only stopped time: twenty
        # patterns that each finish under the limit stop when it is spent, in one call or in many
        # (U-06 review: 20 deny_class_patterns took the 2 s PermissionDenied hook past its timeout)
        my $budget = $o->{budget} // 0.4;
        userre::limits($lim, $budget) if $have;
        # (a+)+$ on n a's then b: about n * n steps; grow n to about a third of the limit in CPU
        # time (the clock without Time::HiRes off Linux is the child's CPU: a wall-time n on a
        # busy machine left twenty patterns under the budget there)
        my $n = 300;
        while ($n < 400_000) {
            my $s = ('a' x $n) . 'b';
            my @c0 = times;
            my $x = $s =~ /(a+)+$/;
            my @c1 = times;
            last if ($c1[0] + $c1[1]) - ($c0[0] + $c0[1]) >= $lim / 3;
            $n = int($n * 1.4);
        }
        my $subj = ('a' x $n) . 'b';
        my @ents = map { my $c = "(?#$_)"; +{ re => qr/(a+)+$c$/, at => $_ } } 1 .. 20;
        my (undef, $k) = $ran->(sub { userre::first('deny_class_patterns', \@ents, [$subj], 'skip') });
        my $ms = $pat_ms->();
        my $max = int(($budget + 0.4) * 1000);
        # without Time::HiRes off Linux (no such perl ships: Time::HiRes is core, and only
        # Debian's perl-base drops it) the clock is the child's CPU time, short of the real time
        # on a busy machine: the time is not checked there (U-06-regex-bound-floor runs Linux)
        $max = 1e9 if $o->{no_hires} && $^O ne 'linux';
        push @e, "20 patterns in one call took $ms ms in pattern children (and $late_ms ms of late wake-ups), over $max (the budget $budget s and the kill)" if $ms > $max;
        push @e, 'a pattern not run matched' if defined $k;
        push @e, 'no pattern was left unrun with why budget: [' . $stopped->() . ']' unless grep { $_->[2] eq 'budget' } @userre::STOPPED;
        my $one = $stopped->();
        userre::clear() if $have;
        $ran->(sub { userre::first('prod_patterns', [{ re => qr/(a+)+$/, at => 1 }], ["$subj$_"], 'match') for 1 .. 20 });
        $ms = $pat_ms->();
        # each child's start, up to $userre::FREE_S, is not counted
        my $max20 = $max + int(20 * ($have ? $userre::FREE_S : 0.05) * 1000);
        $max20 = 1e9 if $o->{no_hires} && $^O ne 'linux';
        push @e, "20 calls of one pattern took $ms ms in pattern children (and $late_ms ms of late wake-ups), over $max20" if $ms > $max20;
        push @e, sprintf('# U-06 total: n=%d; one call: %s', $n, $one);
        return @e;
    }
    if ($check eq 'load') {
        # a stop where the pattern got little CPU (a busy machine: here a pattern that sleeps) is
        # `load`: the pattern runs once more, then takes the safe side for that call only; it is
        # not marked slow. A second try cut by the budget is still `load` (it ran twice; U-06
        # review: it read "not run (the time for your patterns was used up)")
        $userre::CPU_SHARE = 0.5;
        my $nap = [{ re => qr/(?{ select(undef, undef, undef, 30) })/, at => 1 }];
        my (undef, $ms, $k) = $ran->(sub { $timed->(sub { userre::first('prod_patterns', $nap, ['echo x'], 'match') }) });
        push @e, 'a pattern stopped as load did not count as a match' unless defined $k && $k == 0;
        push @e, $want_stopped->('prod_patterns:1:load');
        # at least two tries of the limit in real time; at most that and the forks and kills, less
        # the late wake-ups of a busy machine
        push @e, "stopped after $ms ms (" . $pat_ms->() . " ms in pattern children, $late_ms ms of late wake-ups), want two tries of $lim s"
            if $ms < 2 * $lim * 1000 || $pat_ms->() > 2 * ($lim + 0.5) * 1000;
        ($ms) = $timed->(sub { userre::first('prod_patterns', $nap, ['echo x2'], 'match') });
        push @e, "the next call did not run the pattern again ($ms ms): a busy machine marked it slow" if $ms < $lim * 1000;
        # the first try stops at its 0.25 s limit, the second at what is left of the 0.4 s budget.
        # A child that starts late on a busy machine (ready after 0.2 s, or never) lets the budget
        # cut the first try (one try, `budget`, as designed): that call runs again, up to 3 times;
        # a cut after an earlier start fails. Two tries read `load`.
        for my $t (1 .. 3) {
            userre::clear() if $have;
            userre::limits(0.25, 0.4) if $have;
            my ($at) = $ran->(sub { userre::first('prod_patterns', $nap, ["echo x3.$t"], 'match') });
            my $first_cut = @$at == 1 && $stopped->() eq 'prod_patterns:1:budget';
            if ($first_cut && !$late->($child_res[0], 0.25, 0.4)) {
                push @e, sprintf('the budget cut the first try, its child ready after %d ms: its 0.25 s limit ends first', $child_res[0]{u06}{ready});
                last;
            }
            next if $first_cut && $t < 3;
            if ($first_cut) { push @e, '# U-06 load: the budget cut the first try 3 times (a busy machine); the cut second try was not seen'; last }
            push @e, 'the second try, cut by the budget: ' . $stopped->() . ', want prod_patterns:1:load' unless $stopped->() eq 'prod_patterns:1:load';
            last;
        }
        return @e;
    }
    if ($check eq 'accumulate') {
        # the stops of one pattern add up their CPU in the session: on a busy machine (every stop
        # `load` here) a slow pattern is skipped once its stops used its limit, not run again
        # for its whole share in every later process (U-06 review)
        $userre::CPU_SHARE = 1e9;
        my $dir = "$RUN_TMP/u06-acc-$$";
        local %rc::R = (watch => $dir, sid => 'aaaaaaaa-0000-4000-8000-000000000016');
        util::mkdir_p("$dir/$rc::R{sid}/once");
        my $e1 = [{ re => qr/(a+)+$/, at => 1 }];
        # each process runs the pattern while the stops the session remembers (the marker's lines:
        # text length, CPU ms) used less than its limit, and skips it once they used it. What a
        # process does is checked against the marker it found, not counted in processes or read
        # from the time a call took: the busier the machine, the less CPU a stop uses, and the
        # more processes run the pattern before it is skipped (12 were not enough under load)
        my $used = sub {
            my $t = 0;
            for my $f (glob("$dir/$rc::R{sid}/once/regex_slow.*")) { my $s = util::read_file($f) // ''; $t += $1 while $s =~ /^[0-9]+ ([0-9]+)$/mg }
            return $t;
        };
        my ($calls, $skipped, $before) = (0, 0, 0);
        while ($calls < 40) {
            userre::clear() if $have;    # a new process each time
            $calls++;
            $before = $used->();
            my ($at) = $ran->(sub { userre::first('prod_patterns', $e1, ["echo $long"], 'match') });
            if ($before >= int($lim * 1000)) {
                push @e, "process $calls ran the pattern though its stops had used $before ms of its $lim s" if @$at;
                $skipped = 1;
                last;
            }
            if (!@$at) { push @e, "process $calls skipped the pattern when its stops had used $before ms of its $lim s"; last }
        }
        push @e, "the pattern ran in $calls processes and no stop was remembered" if !$skipped && !@e && !$used->();
        push @e, $want_stopped->('prod_patterns:1:timeout') if $skipped && !@e;
        push @e, $skipped ? "# U-06 accumulate: skipped from process $calls on"
                          : sprintf('# U-06 accumulate: %d processes ran it, its stops used %d of %d ms (a busy machine)', $calls, $used->(), $lim * 1000) if !@e;
        userre::clear() if $have;
        userre::first('prod_patterns', $e1, ['echo hello'], 'match');
        push @e, 'a short text did not run the pattern: [' . $stopped->() . ']' if @userre::STOPPED || !$userre::SPENT;
        unlink glob("$dir/$rc::R{sid}/once/*");
        rmdir $_ for "$dir/$rc::R{sid}/once", "$dir/$rc::R{sid}", $dir;
        return @e;
    }
    if ($check eq 'big-linear') {
        # a plain HARD rule on a 10 MB evidence file: the limit grows with the text (0.3 s per
        # MiB), so it runs to the end and the file is copied; a pattern stopped on a large text is
        # remembered with the text's length, so a later short summary still runs it (U-06 review:
        # one stop on a big file withheld every file and redacted every summary copy for the
        # session). The base limit sits under what the rule takes on the file.
        my $dir = "$RUN_TMP/u06-big-$$";
        local %rc::R = (watch => $dir, sid => 'aaaaaaaa-0000-4000-8000-000000000026',
                        settings => { values => { secret_extra_rules => 'HARD:(?i)(?:password|passwd|pwd|secret|token)\s*[:=]\s*\S+' } });
        my $once = "$dir/$rc::R{sid}/once";
        util::mkdir_p($once);
        my $line = "2026-10-26T07:00:00Z INFO worker 17 processed batch 4411 in 23 ms; queue depth 3\n";
        my $text = $line x int(10_000_000 / length $line);
        write_text("$dir/big.txt", $text, '0600');
        my $t0 = util::clock_ms();
        my $n = () = $text =~ /(?i)(?:password|passwd|pwd|secret|token)\s*[:=]\s*\S+/g;
        my $took = (util::clock_ms() - $t0) / 1000;
        my $base = $took / 2 < 0.25 ? $took / 2 : 0.25;
        # with the real CPU share: a busy machine may stop the rule as `load` once both tries had
        # their whole time (its CPU did not fit in its grown limit), or a child ready after about
        # 0.2 s lets the grown budget (0.4 s and 0.3 s per MiB) end before the grown limit and
        # cut it as `budget`; that call runs again, in a fresh session, up to 3 times ($busy). A
        # limit or a budget that did not grow stops it sooner, or as `timeout`
        $userre::CPU_SHARE = 0.5;
        my $mb = int(length($text) / (1 << 20));
        my $per = $have ? $userre::PER_MB_S : 0.3;
        my ($grown, $gbudget) = ($base + $per * $mb, 0.4 + $per * $mb);
        my ($cl, $tries, $why) = ('', 0, '');
        for my $t (1 .. 3) {
            $tries = $t;
            userre::clear() if $have;
            userre::limits($base, 0.4, 100) if $have;
            unlink glob("$once/*");
            (undef, $cl) = $ran->(sub { secrets::classify_file("$dir/big.txt") });
            $why = $cl eq 'copy' ? '' : $busy->('secret_extra_rules:1', $grown, $gbudget);
            last unless $why;
        }
        my @m = glob("$once/regex_slow.*");
        my $ms = $child_ms;
        if ($why eq 'load') {
            # stopped by load each time: its stops are remembered by their CPU, short of its limit
            my $cpu = 0;
            for my $f (@m) { my $s = util::read_file($f) // ''; $cpu += $1 while $s =~ /^[0-9]+ ([0-9]+)$/mg }
            push @e, sprintf('a plain rule stopped by load on 10 MB is marked slow: its stops used %d ms of its %.2f s', $cpu, $grown) if $cpu >= int($grown * 1000);
            push @e, sprintf('# U-06 big-linear: stopped by load %d times after %d ms (a busy machine); its stops used %d ms of its %.2f s', $tries, $ms, $cpu, $grown);
        } elsif ($why eq 'budget') {
            # cut by the budget each time, its child ready late: a cut is not remembered
            push @e, 'a marker after a plain rule cut by the budget: ' . join(' ', map { util::basename($_) } @m) if @m;
            push @e, sprintf('# U-06 big-linear: cut by the %.2f s budget %d times after %d ms (a busy machine: its child ready after %s ms)',
                             $gbudget, $tries, $ms, int($child_res[0]{u06}{ready} // -1));
        } else {
            push @e, sprintf('a plain rule (%.2f s in process) on 10 MB, base limit %.2f s: %s after %d ms in children (%s), want copy; stopped [%s]', $took, $base, $cl, $ms, $kids->(), $stopped->())
                unless $cl eq 'copy';
            push @e, 'a marker after a plain rule on a big file: ' . join(' ', map { util::basename($_) } @m) if @m;
        }
        $userre::CPU_SHARE = $o->{cpu_share} // 0;
        push @e, sprintf('# U-06 big-linear: the rule took %.2f s in process; base limit %.2f s', $took, $base);
        # a catastrophic HARD rule stopped on a 1.1 MiB text, then a short summary in a later process
        userre::clear() if $have;
        userre::limits(0.25, 3) if $have;
        local $rc::R{settings} = { values => { secret_extra_rules => 'HARD:(a+)+$' } };
        my $h = secrets::scan(('a' x 1_150_000) . 'b');
        push @e, 'the stopped rule on 1.1 MiB: [' . join(',', map { "$_->{rule}/$_->{class}" } @$h) . '], want regex-timeout/HARD'
            unless grep { $_->{rule} eq 'regex-timeout' && $_->{class} eq 'HARD' } @$h;
        userre::clear() if $have;
        my $sum = "## Summary\nThe build passed; the fix is in lib/foo.pm.\n";
        my ($red, $rh) = secrets::redact($sum, ['HARD']);
        push @e, 'a later short summary: [' . join(',', map { $_->{rule} } @$rh) . '] ' . substr($red, 0, 40) . ', want it kept' unless $red eq $sum && !@$rh;
        $userre::SPENT = 0;
        $h = secrets::scan(('a' x 1_200_000) . 'b');
        push @e, sprintf('a longer text ran the stopped rule again (%.2f s in children)', $userre::SPENT) if $userre::SPENT > 0.05;
        push @e, 'a longer text: not withheld' unless grep { $_->{rule} eq 'regex-timeout' && $_->{class} eq 'HARD' } @$h;
        unlink "$dir/big.txt", glob("$once/*");
        rmdir $_ for $once, "$dir/$rc::R{sid}", $dir;
        return @e;
    }
    if ($check eq 'warn-then-hard') {
        # a stopped WARN rule does not end the run: a HARD rule listed after it still runs, so the
        # stop counts as WARN (U-06 review: it counted as HARD, withheld and wrote a '0 ()' note)
        my $ids = sub { join(',', map { "$_->{rule}/$_->{class}" } @{ $_[0] || [] }) };
        {
            local %rc::R = (settings => { values => { secret_extra_rules => 'WARN:(a+)+$;HARD:zzz' } });
            my $h = secrets::scan("$long\n");
            push @e, 'WARN then HARD: scan [' . $ids->($h) . '], want regex-timeout/WARN' unless $ids->($h) eq 'regex-timeout/WARN';
            my ($red, $rh) = secrets::redact("$long\n", ['HARD']);
            push @e, 'WARN then HARD: a HARD-only redaction gave [' . $ids->($rh) . ']' unless $red eq "$long\n" && !@$rh;
        }
        userre::clear() if $have;
        {
            local %rc::R = (settings => { values => { secret_extra_rules => 'WARN:(a+)+$;HARD:ACME-[0-9]{12}' } });
            my $h = secrets::scan("ACME-123456789012\n$long");
            push @e, 'WARN then a HARD hit: scan [' . $ids->($h) . '], want user-hard-2/HARD,regex-timeout/WARN'
                unless $ids->($h) eq 'user-hard-2/HARD,regex-timeout/WARN';
            push @e, $want_stopped->('secret_extra_rules:1:timeout');
        }
        return @e;
    }
    if ($check eq 'wildcard') {
        # a wildcard property runs while the pattern compiles, in the helper, unbounded (perl 5.30
        # and later; 5.28 refuses the syntax): every pattern key refuses it at load
        my $w = '\p{name=/^(?:(\w+)\s?)+\1[^\w\s]/}';
        my ($ms) = $cpu_timed->(sub {
            push @e, 'pattern_ok took a wildcard property' if settings::pattern_ok($w);
            push @e, 'pattern_ok took \P{gc:/L/}' if settings::pattern_ok('\P{gc:/L/}');
            my $x = settings::secret_extra({ values => { secret_extra_rules => "HARD:$w;WARN:$w;HARD:ok" } });
            push @e, 'secret_extra_rules: invalid [' . join(',', @{ $x->{invalid} }) . '], want [1,2]' unless "@{ $x->{invalid} }" eq '1 2' && @{ $x->{rules} } == 1;
            push @e, 'ticket_pattern took a wildcard property' unless settings::ticket_re({ values => { ticket_pattern => $w } })->{invalid};
            my $rl = settings::relaunch({ values => { relaunch_allow => "^$w;^make test\$" } });
            push @e, 'relaunch_allow took a wildcard property' unless @{ $rl->{allow} } == 1;
            my $p = settings::prod({ values => { prod_patterns => $w } });
            push @e, 'prod_patterns took a wildcard property' unless @{ $p->{invalid} } == 1 && !$p->{user};
        });
        push @e, "refusing took $ms ms of CPU" if $ms > 2000;
        for my $ok ('\p{L}+', '\p{Script=Latin}', '\p{name: LATIN SMALL LETTER A}', '\pN') {
            push @e, "pattern_ok refused $ok" unless settings::pattern_ok($ok);
        }
        return @e;
    }
    if ($check eq 'trim') {
        # a setting is split and trimmed before any cap: the trim must be linear (U-06 review:
        # s/^\s+|\s+$//g took 0.5 s on 40,000 inner spaces, 43 s on 400,000)
        my $v = 'a' . (' ' x 400_000) . 'b; c ';
        my ($ms, @l) = $cpu_timed->(sub { settings::list($v) });
        push @e, "settings::list took $ms ms of CPU on 400,000 inner spaces" if $ms > 500;
        push @e, 'settings::list: [' . join('|', map { length } @l) . '], want [400002|1]' unless "@{[map { length } @l]}" eq '400002 1';
        ($ms) = $cpu_timed->(sub { settings::trim(' x' . (' ' x 400_000) . 'y ') });
        push @e, "settings::trim took $ms ms of CPU" if $ms > 500;
        push @e, 'settings::trim kept the ends' unless settings::trim("  x y \n") eq 'x y';
        # the watcher reads `watcher` and `handoff_turn` itself (U-06 review: both kept the
        # quadratic form, 2.5 s and 1.8 s on 100,000 inner spaces)
        require watch::ctx;
        my $w = ' shadow' . (' ' x 400_000) . 'x ';
        my ($wv, $wu);
        ($ms) = $cpu_timed->(sub { ($wv, $wu) = watch::ctx::_watcher_value({ watcher => $w }) });
        push @e, "watch::ctx::_watcher_value took $ms ms of CPU on 400,000 inner spaces" if $ms > 500;
        push @e, "watch::ctx::_watcher_value: $wv/$wu, want shadow/1" unless "$wv/$wu" eq 'shadow/1';
        push @e, 'watch::ctx::_watcher_value: " OFF " is not off' unless (watch::ctx::_watcher_value({ watcher => " OFF \n" }))[0] eq 'off';
        my $s;
        ($ms) = $cpu_timed->(sub { $s = watch::ctx::_settings({ settings => { values => { handoff_turn => $w } } }) });
        push @e, "watch::ctx::_settings (handoff_turn) took $ms ms of CPU on 400,000 inner spaces" if $ms > 500;
        push @e, 'watch::ctx::_settings: " Off " is not off' unless watch::ctx::_settings({ settings => { values => { handoff_turn => " Off " } } })->{handoff_turn} eq 'off';
        return @e;
    }
    if ($check eq 'no-hash') {
        # a process hashes a pattern only when the session has a marker for its key (U-06 review:
        # pure-Perl sha256 on Debian perl-base cost about 1 ms a pattern before any fork)
        my $dir = "$RUN_TMP/u06-hash-$$";
        local %rc::R = (watch => $dir, sid => 'aaaaaaaa-0000-4000-8000-000000000036');
        util::mkdir_p("$dir/$rc::R{sid}/once");
        my $n = 0;
        my $orig = \&sha::hex256;
        no warnings 'redefine';
        local *sha::hex256 = sub { $n++; return $orig->(@_) };
        my @ents = map { { re => qr/zz$_/, at => $_ } } 1 .. 32;
        userre::first('prod_patterns', \@ents, ['echo hello'], 'match');
        push @e, "$n sha256 calls with no marker in the session, want 0" if $n;
        rmdir $_ for "$dir/$rc::R{sid}/once", "$dir/$rc::R{sid}", $dir;
        return @e;
    }
    if ($check eq 'persist') {
        # a slow pattern is not run again in a later process of the session: a marker in the
        # session's once/ folder, named by key and the pattern's sha256 (never the pattern)
        my $dir = "$RUN_TMP/u06-persist-$$";
        local %rc::R = (watch => $dir, sid => 'aaaaaaaa-0000-4000-8000-000000000006');
        my $once = "$dir/$rc::R{sid}/once";
        my $p = settings::prod({ values => { prod_patterns => '(a+)+$' } });
        settings::prod_class("echo $long", $p);
        my @m = glob("$once/regex_slow.*");
        push @e, 'markers [' . join(' ', map { util::basename($_) } @m) . '], want one regex_slow.prod_patterns.<16 hex>'
            unless @m == 1 && util::basename($m[0]) =~ /\Aregex_slow\.prod_patterns\.[0-9a-f]{16}\z/;
        userre::clear() if $have;    # a new process: nothing in memory
        my ($at, $ms, $id) = $ran->(sub { $timed->(sub { settings::prod_class("echo x$long", $p) }) });
        push @e, "a later process ran the slow pattern again ($ms ms)" if @$at;
        push @e, 'a later process gave ' . ($id // 'no class') . ', want user-prod-1' unless ($id // '') eq 'user-prod-1';
        push @e, $want_stopped->('prod_patterns:1:timeout');
        my $p2 = settings::prod({ values => { prod_patterns => '(a+)+$x' } });
        ($ms) = $timed->(sub { settings::prod_class("echo $long", $p2) });
        push @e, "a changed pattern was not run ($ms ms)" if $ms < $lim * 1000;
        unlink glob("$once/*");
        rmdir $_ for $once, "$dir/$rc::R{sid}", $dir;
        return @e;
    }
    if ($check eq 'ticket-limit') {
        # ticket_pattern has one limit whoever calls (0.25 s), so a pattern near a caller's limit
        # cannot give a ticket in one process and none in another
        userre::limits(1, 3) if $have;
        my (undef, $tk) = $ran->(sub { settings::ticket(('a' x 250) . 'b', { values => { ticket_pattern => '(a{1,30}){1,30}$' } }) });
        my $ms = $pat_ms->();
        push @e, "a stopped ticket pattern gave '$tk'" if defined $tk;
        push @e, "the ticket pattern was stopped after $ms ms in its child (and $late_ms ms of late wake-ups) with a caller's limit of 1 s, want its own 0.25 s" if $ms > 800;
        return @e;
    }
    if ($check eq 'many-match') {
        # a normal WARN rule with about 60,000 matches (a long answer, read in many chunks) is
        # never stopped by the clock; without Time::HiRes the clock once read whole seconds and
        # stopped it. A busy machine may still stop a call as `load` (the pattern got little CPU,
        # by the helper's own count) once both its tries had their whole time, in real time: that
        # round runs again, up to 3 times. A stop before that time is the clock's and fails.
        local %rc::R = (settings => { values => { secret_extra_rules => 'WARN:tok[0-9]+' } });
        my $bad = 0;
        for my $i (1 .. ($o->{rounds} // 12)) {
            for my $try (1 .. 3) {
                userre::clear() if $have;
                my $text = join(' ', map { "tok$_" } 1 .. 60_000) . " r$i.$try";
                my (undef, $h) = $ran->(sub { secrets::scan($text) });
                my $got = join(',', map { "$_->{rule}/$_->{count}" } @$h);
                last if $got eq 'user-warn-1/60000' && !@userre::STOPPED;
                next if $try < 3 && $busy->('secret_extra_rules:1', $lim);
                push @e, "round $i: scan [$got] after $child_ms ms in children (" . $kids->() . "), stopped [" . $stopped->() . "], want [user-warn-1/60000] unstopped" . ($try > 1 ? " ($try tries)" : '')
                    if $bad++ < 3;
                last;
            }
        }
        return @e;
    }
    if ($check eq 'rows-gate') {
        # the watcher's push check runs when only the bounded entries (globs that mix * and **)
        # are set: no spec protected_branch_re and no other user entry
        require watch::rows;
        my $p = settings::protected({ values => { protected_branches => 'rel/**/x*' } });
        my @b = grep { defined $_->{linear} && !$_->{linear} } @{ $p->{globs} };
        push @e, 'rel/**/x* is not a bounded entry' unless @b == 1;
        local $watch::rows::PROTECTED_RE = undef;
        local $watch::rows::PROTECTED_USER = [];
        local $watch::rows::PROTECTED_BOUNDED = { globs => \@b };
        my $row = { type => 'assistant', message => { content => [{ type => 'tool_use', id => 't1', name => 'Bash', input => { command => 'git push origin rel/eu/x1' } }] } };
        my $f = watch::rows::classify($row, 'afk-compact', [['push', qr/\bgit\s+push\b/]]);
        my ($c) = @{ ref $f eq 'HASH' && ref $f->{calls} eq 'ARRAY' ? $f->{calls} : [] };
        push @e, 'a push to rel/eu/x1 is not protected with only a bounded entry set' unless $c && $c->{protected};
        return @e;
    }
    # (a+)+$ on n a's then b, n grown until one match takes about `secs` of CPU here
    my $calibrate = sub {
        my ($secs) = @_;
        my $n = 300;
        while ($n < 400_000) {
            my $s = ('a' x $n) . 'b';
            my @c0 = times;
            my $x = $s =~ /(a+)+$/;
            my @c1 = times;
            last if ($c1[0] + $c1[1]) - ($c0[0] + $c0[1]) >= $secs;
            $n = int($n * 1.2);
        }
        return $n;
    };
    if ($check eq 'budget-no-mark') {
        # a run the budget cut short is not remembered against the pattern (U-06 review: ten such
        # cuts in processes with 0.12 s left added up to the pattern's 1 s limit, and a process
        # with room then skipped it as timeout where it finishes in 0.3 s)
        my $dir = "$RUN_TMP/u06-bnm-$$";
        local %rc::R = (watch => $dir, sid => 'aaaaaaaa-0000-4000-8000-000000000046');
        my $once = "$dir/$rc::R{sid}/once";
        util::mkdir_p($once);
        my $subj = 'echo ' . ('a' x $calibrate->(0.3)) . 'b';
        my $e1 = [{ re => qr/(a+)+$/, at => 1 }];
        my $bad = 0;
        for my $p (1 .. 10) {
            userre::clear() if $have;    # a new process, little of its budget left
            userre::limits(1, 0.12) if $have;
            userre::first('prod_patterns', $e1, ["$subj $p"], 'match');
            push @e, "tight process $p: stopped [" . $stopped->() . '], want prod_patterns:1:budget' if $stopped->() ne 'prod_patterns:1:budget' && $bad++ < 2;
        }
        {
            # the same cut in a process that wakes late (a busy machine): the child ended by its own
            # alarm (here at once) while the wait for the budget's end overslept, so its end is all
            # there is to read; the stop is still the budget's (it read `timeout`: remembered)
            no warnings 'redefine';
            my $real = \&userre::_watch;
            local *userre::_watch = sub {
                my $sw = $real->();
                my ($wait, $n) = ($sw->{wait}, 0);
                # the second wait, after the ready line: sleep past its end, then look
                $sw->{wait} = sub { return $wait->(@_) if $n++ != 1; util::sleep_ms(int($_[1] * 1000) + 50); return $wait->($_[0], 0) };
                return $sw;
            };
            userre::clear() if $have;
            userre::limits(1, 0.6) if $have;
            userre::first('prod_patterns', [{ re => qr/(?{ kill 'ALRM', $$ })/, at => 1 }], ['echo late'], 'match');
            push @e, 'a process that woke late: stopped [' . $stopped->() . '], want prod_patterns:1:budget' if $stopped->() ne 'prod_patterns:1:budget';
        }
        my @m = glob("$once/regex_slow.*");
        push @e, 'markers after cuts by the budget only: ' . join(' ', map { util::basename($_) . ' (' . (util::read_file($_) // '') =~ tr/\n// . ' runs)' } @m) if @m;
        userre::clear() if $have;    # a process with room
        userre::limits(2, 4) if $have;
        # it runs the pattern (a marker would skip it unrun as `timeout`): to the end, or on a busy
        # machine stopped as `load` with the real CPU share (the 0.3 s of CPU did not fit in its 2 s)
        $userre::CPU_SHARE = 0.5;
        my ($at) = $ran->(sub { userre::first('prod_patterns', $e1, [$subj], 'match') });
        push @e, 'a process with room: stopped [' . $stopped->() . '], want the pattern run to the end' . (@$at ? '' : ' (it was not run)')
            if !@$at || grep { $_->[2] ne 'load' } @userre::STOPPED;
        unlink glob("$once/*");
        rmdir $_ for $once, "$dir/$rc::R{sid}", $dir;
        return @e;
    }
    if ($check eq 'ticket-own-time') {
        # ticket_pattern has time of its own: a process whose budget a stopped pattern spent still
        # gives the branch its ticket, and the ticket takes nothing from the budget (U-06 review:
        # it gave none, and the copy went under repo/<topic> instead of repo/<ticket>). A busy
        # machine may stop the ticket's two tries as `load` after their whole time, or let its own
        # time cut a child that started late, which gives no ticket, as designed: the check runs
        # again, in a fresh process, up to 3 times ($busy)
        for my $t (1 .. 3) {
            userre::clear() if $have;
            userre::limits(0.25, 0.25) if $have;
            settings::prod_class("echo $long", settings::prod({ values => { prod_patterns => '(a+)+$' } }));
            my $spent = $userre::SPENT;
            my (undef, $tk) = $ran->(sub { settings::ticket('feature/lab_77-x', { values => { ticket_pattern => '(lab_[0-9]+)' } }) });
            next if ($tk // '') ne 'lab_77' && $t < 3 && $busy->('ticket_pattern:1', $have ? $userre::KEY_LIMIT_S{ticket_pattern} : 0.25,
                                                                  $have ? $userre::RESERVE_S{ticket_pattern} : 0.6);
            push @e, sprintf('the stopped prod pattern left %.3f s of the budget, want none (the check needs it spent)', 0.25 - $spent) if 0.25 - $spent > 0.01;
            push @e, 'a spent budget: ticket ' . ($tk // 'none') . ', want lab_77; stopped [' . $stopped->() . ']' unless ($tk // '') eq 'lab_77';
            push @e, sprintf('the ticket took %.3f s from the budget', $userre::SPENT - $spent) if $userre::SPENT != $spent;
            last;
        }
        return @e;
    }
    if ($check eq 'manifest-reserve') {
        # the report scans its manifest last, inside userre::reserve('manifest'): a budget the
        # files spent does not stop the user's secret rules on it (U-06 review: every rule was
        # `budget`, the scan gave regex-timeout and the report died 'secret in the manifest')
        local %rc::R = (settings => { values => { secret_extra_rules => 'HARD:ACME-[0-9]{12}' } });
        my $m = '{"files":[{"name":"rows.jsonl","bytes":12}],"watcher":"shadow"}';
        my $ids = sub { join(',', map { $_->{rule} } @{ $_[0] || [] }) };
        userre::limits(0.25, 0.4) if $have;
        $userre::SPENT = 0.4;    # the files spent the budget
        my $h = secrets::scan($m);
        push @e, 'the budget spent, no reserve: scan [' . $ids->($h) . '], want regex-timeout' unless $ids->($h) eq 'regex-timeout';
        userre::clear() if $have;
        userre::limits(0.25, 0.4) if $have;
        $userre::SPENT = 0.4;
        $h = defined &userre::reserve ? userre::reserve('manifest', sub { secrets::scan($m) }) : secrets::scan($m);
        push @e, 'the budget spent, in the manifest reserve: scan [' . $ids->($h) . '], want no hit' if @$h;
        push @e, 'the manifest scan took time from the budget' if $userre::SPENT != 0.4;
        return @e;
    }
    if ($check eq 'answer-not-limit') {
        # a pattern that matched at once but answers with very many numbers: sending the answer
        # does not count against its limit (the child's `D` line; fa9a749). Sending them (the
        # child joining them, the helper reading them) takes about 6 times making them, not 20:
        # a limit of 4 times the making missed a helper that counted the sending by 5 to 10 %, and
        # let it pass under load (U-06 review). So each try is judged by where its limit fell, in
        # the helper's own waits (from when it read the ready line):
        # - the whole answer, its last read waited for after 1.1 times the limit: a helper that
        #   counted the sending would have stopped it there; the check passes
        # - a stop (not the budget's) after the helper read the D line and waited on: the sending
        #   counted; the check fails
        # - a stop before (the making did not fit: a busy machine) or the whole answer within the
        #   limit proves nothing: the next try doubles the limit, or sets it to half that answer's
        #   time, up to 5 tries; then the check fails, as it cannot tell the two apart
        # The first limit is twice what making the numbers takes here, now
        my $want = $o->{numbers} // 3_000_000;
        my $m0 = $rms->();
        { my @made = (1 .. $want) }
        my $limit = 2 * ($rms->() - $m0) / 1000;
        my ($tries, $proof, @seen) = (0, '');
        while (!$proof && !@e && $tries < 5) {
            $tries++;
            $limit = 0.02 if $limit < 0.02;
            userre::clear() if $have;
            userre::limits($limit, 30, 30) if $have;
            my (undef, $res) = $ran->(sub { userre::run('prod_patterns', [{ re => qr/x/, at => 1 }], sub { return (1 .. $want) }) });
            my $got = $res->[0] ? scalar @{ $res->[0] } : 0;
            for my $c (grep { defined $_->{why} && $_->{why} ne 'budget' && defined $_->{u06}{ready} } @child_res) {
                my ($r, $w) = ($c->{u06}{ready}, $c->{u06}{waits});
                my ($k) = grep { $w->[$_][2] && $w->[$_][1] > $r } 0 .. $#$w;
                push @e, sprintf('an answer of %d numbers: stopped [%s] while it was sent (the D line read %d ms after the ready line, %d ms waited after it) at a %.3f s limit (try %d)',
                                 $want, $c->{why}, $w->[$k][1] - $r, $w->[-1][1] - $w->[$k][1], $limit, $tries) if defined $k && $k < $#$w;
            }
            last if @e;
            my ($c) = grep { $_->{got}{0} } @child_res;
            if ($got == $want && !@userre::STOPPED && $c && defined $c->{u06}{ready} && defined $c->{u06}{line}[1]) {
                my ($r, $ans) = ($c->{u06}{ready}, $c->{u06}{line}[1]);
                # the answer's reads, the D line's first: the last one's wait began where a helper
                # that counted the sending checked its limit last
                my @rd = grep { $_->[2] && $_->[1] > $r && $_->[1] <= $ans } @{ $c->{u06}{waits} };
                my ($d, $span) = @rd ? ($rd[0][1] - $r, $rd[-1][0] - $r) : (0, 0);
                push @seen, sprintf('try %d: the whole answer, the D line at %d ms, the last read waited for at %d ms, the limit %.3f s', $tries, $d, $span, $limit);
                $proof = sprintf('%d numbers: the D line at %d ms, the last read waited for at %d ms, %.1f times the %.3f s limit (try %d)', $want, $d, $span, $span / (1000 * $limit), $limit, $tries)
                    if $span >= 1100 * $limit;
                $limit = $span / 2000 if @rd;
                next;
            }
            push @seen, sprintf('try %d: %d back, stopped [%s] (%s) at a %.3f s limit', $tries, $got, $stopped->(), $kids->(), $limit);
            $limit *= 2;
        }
        push @e, "an answer of $want numbers: no try told making it from sending it (" . join('; ', @seen) . ')' if !$proof && !@e;
        push @e, "# U-06 answer-not-limit: $proof" if $proof;
        return @e;
    }
    if ($check eq 'ceiling') {
        # the budget grows with a large text but never past the caller's ceiling (sweep 5 s,
        # checkpoint 6 s, Stop 3 s): twenty patterns that each finish under their limit on a
        # 3 MiB text stop when the ceiling is spent, so the hook stays inside its timeout
        userre::limits(0.25, 0.4, 1) if $have;
        my @ents = map { +{ re => qr/x$_/, at => $_ } } 1 .. 20;
        my (undef, $res, $st) = $ran->(sub {
            userre::run('prod_patterns', \@ents, sub { select(undef, undef, undef, 0.3); return (0) }, size => 3 << 20) });
        my $ms = $pat_ms->();
        my $done = grep { $res->[$_] } 0 .. 19;
        push @e, "20 patterns of 0.3 s on 3 MiB took $ms ms in pattern children (and $late_ms ms of late wake-ups), over the ceiling of 1 s and the kill (1700 ms)" if $ms > 1700;
        push @e, 'no pattern was left unrun with why budget: [' . $stopped->() . ']' unless grep { $_->[2] eq 'budget' } @userre::STOPPED;
        push @e, "$done patterns finished, want 2 or more (the limit grows with the text)" if $done < 2;
        push @e, "# U-06 ceiling: $done of 20 finished in $ms ms";
        return @e;
    }
    if ($check eq 'load-no-time') {
        # a `load` stop that leaves no budget for the second try: the pattern ran once, so it
        # reads `load`, not `budget` ("not run (the time for your patterns was used up)")
        # A child that starts late (ready after 55 ms, or never) on a busy machine lets the budget
        # cut the first try, as designed (`budget`): that call runs again, up to 3 times; a cut
        # after an earlier start fails
        $userre::CPU_SHARE = 0.5;
        my $nap = [{ re => qr/(?{ select(undef, undef, undef, 30) })/, at => 1 }];
        for my $t (1 .. 3) {
            userre::clear() if $have;
            userre::limits(0.25, 0.255) if $have;
            my (undef, $k) = $ran->(sub { userre::first('prod_patterns', $nap, ["echo x5.$t"], 'match') });
            push @e, 'a pattern stopped as load did not count as a match' unless defined $k && $k == 0;
            my $cut = @child_res && ($child_res[0]{why} // '') eq 'budget';
            if ($cut && !$late->($child_res[0], 0.25, 0.255)) {
                push @e, sprintf('the budget cut the first try, its child ready after %d ms: its 0.25 s limit ends first', $child_res[0]{u06}{ready});
                last;
            }
            next if $cut && $t < 3 && !@e;
            if ($cut) { push @e, '# U-06 load-no-time: the budget cut the first try 3 times (a busy machine)'; last }
            push @e, $want_stopped->('prod_patterns:1:load');
            last;
        }
        return @e;
    }
    return ("unknown check '$check'");
}

# claude_pid_walk_chains(args) -> errors: the claude_pid_walk lib step's chains, run in this
# process; its parent (getppid(), above pid 1) stands for each chain's `start`.
sub claude_pid_walk_chains {
    my ($args) = @_;
    my @e;
    no warnings qw(redefine once);
    my $real = getppid();
    for my $c (@{ $args->{chains} }) {
        my %used = map { ("$_" => 1, (defined $c->{procs}{$_}{ppid} ? ("$c->{procs}{$_}{ppid}" => 1) : ())) } keys %{ $c->{procs} || {} };
        my %map = ("$c->{start}" => $real);
        if ($used{$real} && "$real" ne "$c->{start}") {
            my $free = 900000;
            $free++ while $used{$free};
            $map{$real} = $free;
        }
        my $ren = sub { my ($x) = @_; return (defined $x && exists $map{"$x"}) ? $map{"$x"} : $x };
        my %t = map { $ren->($_) => { %{ $c->{procs}{$_} }, ppid => $ren->($c->{procs}{$_}{ppid}) } } keys %{ $c->{procs} || {} };
        my ($calls, $walk_ps, $starts) = (0, 0, 0);
        local *identity::_parent_and_comm = sub { $walk_ps++; my $p = $t{ $_[0] } or return; return ($p->{ppid}, $p->{comm}) };
        local *identity::_exe = sub { $calls++; my $p = $t{ $_[0] } or return undef; return $p->{exe} };
        local *identity::start_time = sub { $starts++; return 'stub' };
        # "alive" {pid, pid_lstart}: this session's classic-alive.json (written under args.dir), else none
        my $sd;
        if (ref $c->{alive} eq 'HASH') {
            $sd = ($args->{dir} // die "claude_pid_walk: alive needs args.dir\n") . '/' . sha::hex256($c->{id});
            util::mkdir_p($sd);
            util::write_atomic("$sd/classic-alive.json", jsonc::encode_bytes(jsonc::obj(pid => $ren->($c->{alive}{pid}), pid_lstart => $c->{alive}{pid_lstart})) . "\n", 0600);
        }
        local *rc::sid_dir = sub { $sd };
        local $identity::CACHED;
        local $ENV{CLAUDE_PID} = defined $c->{env} ? $ren->($c->{env}) : '';
        # "launcher" [pid, parent]: what the launcher hands a hook's main.pl ($main::STORE_LAUNCHER_PARENT)
        local $main::STORE_LAUNCHER_PARENT = ref $c->{launcher} eq 'ARRAY' ? join(':', map { $ren->($_) } @{ $c->{launcher} }) : undef;
        local $ENV{STORE_TEST_CLAUDE_PID};
        delete $ENV{STORE_TEST_CLAUDE_PID};
        my $r = identity::claude_pid();
        my ($pid, $found) = ($r->{pid}, $r->{found});
        $pid = undef if !$found && $pid == $real;
        my $want = $ren->($c->{want});
        push @e, "$c->{id}: pid " . ($pid // 'null') . ", want " . ($want // 'null') if ($pid // 'null') ne ($want // 'null');
        push @e, "$c->{id}: found $found, want $c->{found}" if $found != ($c->{found} ? 1 : 0);
        push @e, "$c->{id}: $calls executable reads, want $c->{exe_calls}" if defined $c->{exe_calls} && $calls != $c->{exe_calls};
        # T-14: parent-and-command reads (a `ps` call each off Linux) and start-time reads the walk made
        push @e, "$c->{id}: $walk_ps parent reads, want $c->{walk_ps}" if defined $c->{walk_ps} && $walk_ps != $c->{walk_ps};
        push @e, "$c->{id}: $starts start-time reads, want $c->{start_reads}" if defined $c->{start_reads} && $starts != $c->{start_reads};
        push @e, "$c->{id}: lstart " . ($r->{lstart} // 'null') . ", want $c->{lstart}" if defined $c->{lstart} && ($r->{lstart} // '') ne $c->{lstart};
    }
    return @e;
}

# T-12 (0.1.4): main.pl's hook tables, read from the staged main.pl: (core list, base set, {event => [libs]}).
sub hook_tables {
    my $src = util::read_file("$STAGE/helper/main.pl") // die "no staged main.pl\n";
    my ($core) = $src =~ /^our \@CORE = qw\((.*?)\);/ms or die "main.pl: no \@CORE\n";
    my ($base) = $src =~ /^our \@HOOK_BASE = qw\((.*?)\);/ms or die "main.pl: no \@HOOK_BASE\n";
    my ($ev) = $src =~ /^our %HOOK_EVENT = \((.*?)\n\);/ms or die "main.pl: no %HOOK_EVENT\n";
    my %t;
    while ($ev =~ /(\w+)\s*=>\s*\[(?:qw\((.*?)\))?\]/gs) { $t{$1} = [ split ' ', $2 // '' ] }
    return ([ split ' ', $core ], [ split ' ', $base ], \%t);
}

# The package variables ($pkg::X, @pkg::X, %pkg::X) and `defined &pkg::fn` guards a source text
# refers to, for packages in %$core other than $self: ({pkg => 'what'} vars, {pkg => 'what'} guards).
sub pkg_refs {
    my ($text, $core, $self) = @_;
    $text =~ s/^\s*#.*$//mg;
    my (%v, %g);
    while ($text =~ /(?<![\w:\$\@%&])([\$\@%])\{?([a-z_]+)::([A-Za-z_]\w*)/g) { $v{$2} //= "$1$2::$3" if $core->{$2} && $2 ne ($self // '') }
    while ($text =~ /\b(?:defined|exists)\s*\(?\s*&([a-z_]+)::(\w+)/g) { $g{$1} //= "defined &$1::$2" if $core->{$1} && $1 ne ($self // '') }
    return (\%v, \%g);
}

# hook_lazy_audit: for each hook event, the set main.pl loads (base + table) holds every library
# whose package variables, or a `defined &pkg::fn` guard on whose functions, a loaded library, a
# watcher library or the event's path through cmd/hook.pl (run, on_<Event> and the subs they
# reach) refers to: a variable of a library left out reads as undef, and a guard skips its
# feature, with no error. Every name in the tables is a core library.
sub hook_lazy_audit {
    my @e;
    my ($core, $base, $t) = hook_tables();
    my %core = map { $_ => 1 } @$core;
    push @e, "main.pl: $_ is no core library" for grep { !$core{$_} } @$base, map { @$_ } values %$t;
    my %refs;
    for my $l (@$core) {
        my $txt = util::read_file("$STAGE/helper/lib/$l.pm") // do { push @e, "no lib/$l.pm"; next };
        $refs{$l} = [ pkg_refs($txt, \%core, $l) ];
    }
    my (%wv, %wg);
    for my $f (grep { /\.pm\z/ } ('watch.pm', map { "watch/$_" } util::list_dir("$STAGE/helper/lib/watch"))) {
        my ($v, $g) = pkg_refs(util::read_file("$STAGE/helper/lib/$f") // '', \%core);
        $wg{$_} //= "lib/$f: $g->{$_}" for keys %$g;
        $wv{$_} //= "lib/$f: $v->{$_}" for keys %$v;
    }
    my $hook = util::read_file("$STAGE/helper/cmd/hook.pl") // die "no staged cmd/hook.pl\n";
    my %sub;
    while ($hook =~ /^sub (\w+) \{\n(.*?)^\}\n/msg) { $sub{$1} = $2 }
    while ($hook =~ /^sub (\w+) \{([^\n]*)\}[ \t]*$/mg) { $sub{$1} //= $2 }
    for my $ev (sort keys %$t) {
        my %set = map { $_ => 1 } @$base, @{ $t->{$ev} };
        my %need;
        my @q = ('run', "on_$ev");
        my %seen;
        while (defined(my $n = shift @q)) {
            next if $seen{$n}++ || !defined $sub{$n};
            my ($v, $g) = pkg_refs($sub{$n}, \%core);
            $need{$_} //= "cmd/hook.pl $n: $v->{$_}" for keys %$v;
            $need{$_} //= "cmd/hook.pl $n: $g->{$_}" for keys %$g;
            push @q, grep { defined $sub{$_} } $sub{$n} =~ /(?:\\&|\b)(\w+)\s*\(/g, $sub{$n} =~ /\\&(\w+)/g;
        }
        for my $l (grep { $set{$_} } @$core) {
            my ($v, $g) = @{ $refs{$l} || [{}, {}] };
            $need{$_} //= "lib/$l.pm: $v->{$_}" for keys %$v;
            $need{$_} //= "lib/$l.pm: $g->{$_}" for keys %$g;
        }
        # the watcher runs inside the hook (cmd/hook.pl _watch_call): its guards and variables too
        $need{$_} //= $wg{$_} for keys %wg;
        $need{$_} //= $wv{$_} for keys %wv;
        push @e, "$ev: $need{$_} but $_ is not loaded" for grep { !$set{$_} } sort keys %need;
    }
    return @e;
}

# hook_load_parity {steps, tz, inc_lacks {step name: [libs]}, lazy_loads [step names]}: the steps
# (hook calls and setup actions; @TMP@ @HOME@ @ROOT@ @WATCH@ for this run's folders) run twice in
# fresh folders, with main.pl's per-event sets and with every core library
# (STORE_TEST_LAZY=full); each call exits 0, stdout and every row the store holds afterwards are
# the same (time, pid, durations and hex ids set aside), the lazy run's named steps lack the
# named libraries, the full run's hold every one, and the lazy run loads a library left out (a
# hook-lazy-load trace line) only in the named steps.
sub hook_load_parity {
    my ($args, $cdir, $V) = @_;
    my @e;
    my ($core) = hook_tables();
    # Perl's library lists: Perl's helper whatever the run's mode
    my $case = { tz => $args->{tz} // 'UTC', env => { STORE_HELPER => 'perl' } };
    my (%out, %inc, %late, %rows);
    my %named = map { $_ => 1 } @{ $args->{lazy_loads} || [] };
    for my $m (qw(lazy full)) {
        my %W = %$V;
        $W{TMP} = "$V->{TMP}/$m";
        $W{HOME} = "$W{TMP}/home";
        $W{ROOT} = "$W{HOME}/.local/state/$BRAND/handoffs";
        $W{WATCH} = "$W{ROOT}/.watch";
        util::mkdir_p($_) for $W{HOME}, "$W{TMP}/tmpdir";
        local $ENV{HOME} = $W{HOME};
        my $fill;
        $fill = sub {
            my ($x) = @_;
            return [ map { $fill->($_) } @$x ] if ref $x eq 'ARRAY';
            return { map { $_ => $fill->($x->{$_}) } keys %$x } if ref $x eq 'HASH';
            return $x if !defined $x || ref $x;
            (my $y = $x) =~ s/\@(TMP|HOME|ROOT|WATCH)\@/$W{$1}/g;
            return $y;
        };
        my $i = 0;
        for my $st0 (@{ $args->{steps} || [] }) {
            $i++;
            my $st = $fill->($st0);
            my $label = $st->{name} // "step $i";
            setup($_, \%W, $case, $st, $cdir) for @{ $st->{setup} || [] };
            next unless $st->{argv};
            my $incf = "$W{TMP}/inc-$i.txt";
            $st->{env} = { %{ $st->{env} || {} }, STORE_TEST_INC_OUT => $incf, ($m eq 'full' ? (STORE_TEST_LAZY => 'full') : ()) };
            my $r = invoke($st, $case, \%W, $cdir, "$m-$i")->[0];
            push @e, "$m $label: exit $r->{exit}" if $r->{exit} != 0;
            (my $o = $r->{out}) =~ s/\Q$W{TMP}\E/\@TMP\@/g;
            $o =~ s/\b[0-9a-f]{6,}\b/H/g;
            $out{$m}{$label} = $o;
            $inc{$m}{$label} = { map { $_ => 1 } split ' ', (util::read_file($incf) // '') };
            $late{$m}{$label} = ($r->{trace} =~ /^hook-lazy-load (\S+)/m) ? $1 : '';
        }
        my @files;
        my @q = ($W{HOME});
        while (defined(my $d = shift @q)) {
            for my $n (sort(util::list_dir($d))) { my $p = "$d/$n"; if (-d $p && !-l $p) { push @q, $p } else { push @files, $p } }
        }
        my $drop;
        $drop = sub {
            my ($x) = @_;
            return [ map { $drop->($_) } @$x ] if ref $x eq 'ARRAY';
            return $x unless ref $x eq 'HASH';
            return jsonc::obj(map { ($_ => $drop->($x->{$_})) } grep { !/\A(?:ts|pid|pid_lstart|ms|start_ms)\z|_ms\z|_s\z/ } sort keys %$x);
        };
        for my $f (@files) {
            (my $rel = $f) =~ s/\A\Q$W{TMP}\E//;
            $rel =~ s/[0-9a-f]{6,}/H/g;
            if ($f !~ /\.jsonl\z/) { push @{ $rows{$m}{$rel} }, 'file'; next }
            for my $l (split /\n/, util::read_file($f) // '') {
                my $j = eval { jsonc::decode($l) };
                my $t = ref $j eq 'HASH' ? jsonc::encode($drop->($j)) : $l;
                $t =~ s/\Q$W{TMP}\E/\@TMP\@/g;
                $t =~ s/\b[0-9a-f]{6,}\b/H/g;
                $t =~ s/\b\d{4}-\d\d-\d\dT[0-9:.]+(?:Z|[+-]\d\d:?\d\d)?/T/g;
                push @{ $rows{$m}{$rel} }, $t;
            }
        }
    }
    for my $l (sort keys %{ $out{lazy} }) {
        push @e, "$l: stdout differs: lazy " . substr($out{lazy}{$l}, 0, 200) . " / full " . substr($out{full}{$l} // '', 0, 200)
            if $out{lazy}{$l} ne ($out{full}{$l} // '');
        my @miss = grep { !$inc{full}{$l}{$_} } @$core;
        push @e, "$l: the full run lacks @miss" if @miss;
        my @have = grep { $inc{lazy}{$l}{$_} } @{ ($args->{inc_lacks} || {})->{$l} || [] };
        push @e, "$l: the lazy run loaded @have" if @have;
        push @e, "$l: the lazy run loaded a library left out ($late{lazy}{$l}), want none" if $late{lazy}{$l} ne '' && !$named{$l};
        push @e, "$l: the lazy run never loaded a library left out, want one" if $late{lazy}{$l} eq '' && $named{$l};
    }
    for my $rel (sort keys %{ { %{ $rows{lazy} || {} }, %{ $rows{full} || {} } } }) {
        my ($x, $y) = map { join("\n", @{ $rows{$_}{$rel} || ['(missing)'] }) } qw(lazy full);
        next if $x eq $y;
        my @xl = split /\n/, $x;
        my @yl = split /\n/, $y;
        my $k = 0;
        $k++ while $k < @xl && $k < @yl && $xl[$k] eq $yl[$k];
        push @e, "$rel differs at row " . ($k + 1) . ": lazy " . substr($xl[$k] // '(none)', 0, 300) . " / full " . substr($yl[$k] // '(none)', 0, 300);
    }
    push @e, 'no rows written' unless %{ $rows{lazy} || {} };
    return @e;
}

# perl_loads {dir, calls [names], allow {module: why}, refuse [modules]}: each named call left
# <dir>/<name>.txt (main.pl's STORE_TEST_PERL_INC_OUT: one line a process, the modules it loaded
# that are not the helper's own); every module on every line is on the allowlist, no refused
# module is on it, and no file is missing or empty (a seam that wrote nothing proves nothing).
sub perl_loads {
    my ($args) = @_;
    my @e;
    my %allow = %{ $args->{allow} || {} };
    push @e, 'no allowlist' unless %allow;
    push @e, "the allowlist holds $_, which must be refused" for grep { exists $allow{$_} } @{ $args->{refuse} || [] };
    push @e, 'no calls' unless @{ $args->{calls} || [] };
    for my $n (@{ $args->{calls} || [] }) {
        my $txt = util::read_file("$args->{dir}/$n.txt");
        my @lines = grep { /\S/ } split /\n/, $txt // '';
        if (!@lines) { push @e, "$n: no reading (the seam wrote nothing)"; next }
        my %bad;
        for my $l (@lines) { $bad{$_} = 1 for grep { !exists $allow{$_} } split ' ', $l }
        push @e, "$n: loaded " . join(' ', sort keys %bad) . ', not on the allowlist' if %bad;
    }
    return @e;
}

sub builtin {
    my ($name, $a, $cdir, $V) = @_;
    _libs();
    # a lib step runs this runner's own code outside the OS sandbox: the checks of a start outside
    # it first (a link an earlier sandboxed step left in the case folder, a hard link to a file
    # outside, a staged file changed), then every lib-step argument that names a path is written
    # to unless the step reads it (above)
    inproc_guard("the lib step $name");
    lib_arg_guard($name, $a, $cdir);
    # HOME-GUARD: a builtin runs the helper's code in this process, which may start children of
    # its own (git, a pattern child); a declared "home" goes through case_home
    home_guard(\%ENV, "builtin $name");
    my @e;
    if ($name eq 'detect_tsv') {
        my $tsv = src_file($a->{tsv}, $cdir);
        my $dir = $a->{dir} ? src_file($a->{dir}, $cdir) : util::dirname($tsv);
        open(my $fh, '<:raw', $tsv) or return ("cannot read $tsv");
        # copy_trailers.json beside the TSV: extra installed-message trailers for this table only
        # (AT-P5-02 'sentinel then a listed trailer'), added to the shipped lists.
        my $xt = -f "$dir/copy_trailers.json" ? eval { jsonc::decode(util::read_file("$dir/copy_trailers.json")) } : undef;
        no warnings "once";
        local @detect::TRAILERS = (detect::_trailers(), map { qr/$_/ } @{ ref $xt eq 'HASH' ? $xt->{copy_trailers} || [] : [] });
        my $head = <$fh>;
        chomp $head;
        my @cols = split /\t/, $head;
        my $n = 0;
        while (my $l = <$fh>) {
            chomp $l;
            next if $l =~ /^\s*(#|$)/;
            my %r;
            @r{@cols} = split /\t/, $l, -1;
            $n++;
            my $text = util::read_file("$dir/$r{file}");
            if (!defined $text) { push @e, "$r{file}: missing"; next }
            # The corpus carries the brand as {{plugin}} (tests/fixtures/README.md).
            utf8::decode($text) unless utf8::is_utf8($text);
            my $bn = ctx::brand();
            $text =~ s/\{\{plugin\}\}/$bn/g;
            my %vc;
            # dispatch column: '' text alone; 'none' a PostCompact with no dispatch at all;
            # a fixtures path (watch/dispatch-<nonce>.json) the record of this compaction,
            # whose agent_id / channel give the proven scope; an 8-hex
            # nonce is still taken as the dispatch nonce alone.
            my $d = $r{dispatch} // '';
            if ($d eq 'none') {
                $vc{marker_has_record} = 0;
            } elsif ($d =~ /^[0-9a-f]{8}$/) {
                $vc{dispatch_nonce} = $d;
            } elsif ($d ne '') {
                my $raw = util::read_file(src_file($d, $cdir));
                my $rec = defined $raw ? eval { jsonc::decode($raw) } : undef;
                if (ref $rec ne 'HASH') { push @e, "$r{file}: dispatch $d unreadable"; next }
                $vc{dispatch_nonce} = $rec->{nonce};
                $vc{scope} = defined $rec->{agent_id} ? 'sub'
                           : ($rec->{channel} // '') =~ /^mod-(hook|self)$/ ? 'main' : 'unknown';
            }
            $vc{scope} = $r{proof} if defined $r{proof} && $r{proof} =~ /^(main|sub|unknown)$/;
            my $s = detect::summary($text, \%vc);
            # "sha": "template" (case-local TSVs, RN-1): the sha of the normalized body with the
            # brand written back as {{plugin}}, so the expected value holds under any brand.
            my $sha = $s->{sha256};
            if (($a->{sha} // '') eq 'template') {
                (my $n = $s->{normalized}) =~ s/\Q$bn\E/{{plugin}}/g;
                $sha = sha::hex256($n);
            }
            my %got = (verdict => $s->{verdict}, marker_line => $s->{marker_line} // '-', sentinel_from_end => $s->{sentinel_from_end} // '-',
                       nonce => $s->{nonce} // '-', scope => $s->{scope} // '-', normalized_sha256 => $sha,
                       sentinel_place => $s->{sentinel_place} // '-');
            for my $k (qw(verdict marker_line sentinel_from_end nonce scope normalized_sha256 sentinel_place)) {
                next unless exists $r{$k} && defined $r{$k} && $r{$k} ne '';
                push @e, "$r{file}: $k $got{$k}, want $r{$k}" if $got{$k} ne $r{$k};
            }
        }
        close $fh;
        push @e, "no rows in $tsv" unless $n;
        return @e;
    }
    if ($name eq 'assemble_goldens') {
        my $dir = $a->{dir} // "$FIXTURES_DIR/assembly/expected";
        my $rt = assembly_runtime($a->{runtime});
        my %stem = map { (my $f = $assemble::FILES{$_}) =~ s/\.txt$//; ($f => $_) } keys %assemble::FILES;
        my $n = 0;
        for my $f (util::list_dir($dir)) {
            next unless $f =~ /^(.+?)__(.+)\.txt$/;
            my ($s, $t) = ($1, $2);
            my $asset = $stem{$s} // do { push @e, "$f: unknown asset"; next };
            my @tags = $t eq 'base' ? () : split /\+/, $t;
            my $want = util::read_file("$dir/$f");
            utf8::decode($want);
            my $got = assemble::asset($asset, \@tags, $rt);
            $n++;
            next if $got eq $want;
            my $i = 0;
            $i++ while $i < length($got) && $i < length($want) && substr($got, $i, 1) eq substr($want, $i, 1);
            push @e, "$f differs at char $i: got " . jsonc::encode(substr($got, $i, 40)) . ' want ' . jsonc::encode(substr($want, $i, 40));
        }
        push @e, "no goldens in $dir" unless $n;
        return @e;
    }
    if ($name eq 'sha_vectors') {
        push @e, 'abc vector' unless sha::pure_hex256('abc') eq 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad';
        push @e, 'empty vector' unless sha::pure_hex256('') eq 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855';
        if (eval { require Digest::SHA; 1 }) {
            for my $n (0, 1, 55, 56, 57, 63, 64, 65, 119, 120, 121, 1000, 70000) {
                my $s = join '', map { chr(($_ * 31 + $n) % 256) } 0 .. $n - 1;
                push @e, "length $n differs" unless sha::pure_hex256($s) eq Digest::SHA::sha256_hex($s);
            }
        }
        return @e;
    }
    if ($name eq 'json_roundtrip') {
        return () unless eval { require JSON::PP; 1 };
        my $pp = JSON::PP->new->canonical(1);
        # $as_bytes->(text, keep_lone): the JSON text with every escape at U+0080 or above
        # written as the UTF-8 bytes of what the embedded codec reads (why: the comment in the
        # loop); with keep_lone set a lone surrogate escape stays an escape.
        my $as_bytes = sub {
            my $keep_lone = $_[1];
            (my $s = $_[0]) =~ s{(\\\\)|\\u([dD][89abAB][0-9a-fA-F]{2})\\u([dD][c-fC-F][0-9a-fA-F]{2})|\\u([0-9a-fA-F]{4})}{
                defined $1 ? $1
                : defined $2 ? do { my $c = chr(0x10000 + ((hex($2) - 0xD800) << 10) + (hex($3) - 0xDC00)); utf8::encode($c); $c }
                : do {
                    my $cp = hex $4;
                    $cp < 0x80 ? "\\u$4"
                    : $cp >= 0xD800 && $cp <= 0xDFFF ? ($keep_lone ? "\\u$4" : "\xef\xbf\xbd")
                    : do { my $c = chr $cp; utf8::encode($c); $c }
                }
            }gex;
            return $s;
        };
        my @stack = ($a->{dir} // "$REPO/tests");
        while (@stack) {
            my $d = pop @stack;
            if (-d $d) { push @stack, map { "$d/$_" } util::list_dir($d); next }
            next unless $d =~ /\.json$/;
            my $raw = util::read_file($d);
            my $mine = eval { jsonc::decode($raw) };
            # A lone surrogate escape (\udcff, as the launcher cases write a unix argv byte or a
            # Windows lone UTF-16 surrogate) is legal JSON text (RFC 8259 §8.2) that the embedded
            # codec reads as U+FFFD (vectors edge:lone_high, edge:lone_low, edge:high_then_a; the
            # helper's other JSON readers keep the surrogate: T11-Q3, port fix PF-12) and JSON::PP 4
            # refuses. This check copies the codec's reading, so it shows the codec agrees with
            # JSON::PP elsewhere, not that U+FFFD is right. $pp runs without ->utf8, so both sides
            # are byte strings read as Latin-1 ($raw, and encode_bytes' UTF-8), while JSON::PP turns
            # any escape at U+0080 or above into one wide character where the other side holds its
            # UTF-8 bytes. So JSON::PP gets the document with every escape at U+0080 or above
            # written as the UTF-8 bytes of what the codec reads: a high and low escape pair
            # (either hex case) as its code point, any other surrogate escape as U+FFFD, any other
            # escape (the BMP ones: the escapes of U+00E9 and U+4E2D in the probe kit's allow.json
            # and hooks.json) as its code point. Escapes below U+0080 stay escapes (the escape of
            # U+0022 is still a quote inside the string), and `\\` is skipped, so an escaped
            # backslash before `u` stays text. encode_bytes' own output goes through the same pass
            # with keep_lone set: it writes U+2028 and U+2029 as escapes (jsonc::_str), which
            # JSON::PP would read as wide characters again, and a high and low pair would be the
            # same value; but a lone surrogate escape there is the encoder writing a different
            # value (the codec never writes one: U+FFFD goes out as its UTF-8), so it stays an
            # escape, JSON::PP refuses it and the check fails. R-1-json-codec/non-ascii-escapes.json
            # holds each kind the input side reads.
            my $theirs = eval { $pp->decode($as_bytes->($raw)) };
            if (!defined $theirs) { push @e, "$d: JSON::PP refuses it" if defined $mine; next }
            if (!defined $mine) { push @e, "$d: embedded codec refuses it"; next }
            my $a1 = $pp->encode($theirs);
            my $back;
            if (!eval { $back = $pp->decode($as_bytes->(jsonc::encode_bytes($mine), 1)); 1 }) {
                push @e, "$d: JSON::PP refuses encode_bytes' output"; next;
            }
            my $a2 = $pp->encode($back);
            push @e, "$d: round trip differs" unless $a1 eq $a2;
        }
        return @e;
    }
    if ($name eq 'floor_lint') {
        # AT-P-11: every .pl/.pm under plugin/helper (or args.root), three rules.
        # L1 modules: every use/require is a floor module (plus overload, lib and
        #   utf8, probed present in debian:bookworm-slim perl-base), one of the helper's own
        #   libraries, or sits inside an eval with a fallback. `feature` is the core pragma (its
        #   newer features are L3).
        # L2 implicit loads: %+ %- $+{ $-{ (Tie::Hash::NamedCapture), \N{NAME} (charnames),
        #   \p{..} \P{..} (Unicode tables), use open, Encode::.
        # L3 version: use v5.N / use 5.0NN above the floor, use feature with a post-5.28
        #   feature, any builtin:: call.
        # Each hit is one line `<file>:<line>: <what> <reason>. Fix: <fix>.` (PR-4 convention).
        # args.want: regexes each hit list must match; args.known: {relative file: reason}, hits
        # in that file are accepted (an entry whose file is clean is harmless: drop it after the fix lands).
        my %floor = map { $_ => 1 } qw(strict warnings constant Fcntl POSIX Errno Cwd File::Spec File::Path File::Temp
            File::Basename IPC::Open3 Getopt::Long IO::Handle List::Util Scalar::Util Text::ParseWords IO::File IO::Select
            Socket Exporter Carp parent integer bytes overload lib utf8 feature);
        # optional: loaded only inside an eval on the same line (DEFLATE is allowed for the
        # report zip only when present)
        my %optional = map { $_ => 1 } qw(Digest::SHA Time::HiRes IO::Compress::RawDeflate IO::Uncompress::RawInflate Unicode::Normalize);
        my $root = defined $a->{root} ? $a->{root} : "$REPO/plugin/helper";
        # The floor value has one source in the helper: main.pl's guard (`$] < 5.028`).
        my ($floor_v) = (util::read_file("$REPO/plugin/helper/main.pl") // '') =~ /\$\]\s*<\s*(5\.\d+)/;
        $floor_v //= '5.028';
        my $floor_txt = sprintf('%d.%d', int($floor_v), int((($floor_v - int $floor_v) * 1000) + 0.5));
        my %newfeat = map { $_ => 1 } qw(isa try defer class module_true extra_paired_delimiters signatures);
        my $pb = "perl-base $floor_txt (Debian 10)";
        my @l2 = (
            [qr/\$[+-]\{|(?:keys|values|each|exists|delete|scalar)\s*\(?\s*%[+-](?![\w])|\\%[+-](?![\w])|[=(,]\s*%[+-]\s*[;,)]/,
             '%+ / %- load Tie::Hash::NamedCapture, which ' . $pb . ' lacks', 'numbered captures ($1, $2)'],
            [qr/\\N\{(?!U\+)/, '\\N{NAME} loads charnames, which perl-base trims', '\\x{HEX} escapes'],
            [qr/\\[pP](?:\{|[A-Z])/, '\\p{..} / \\P{..} load Unicode property tables, which perl-base trims', 'an explicit character class'],
            [qr/\buse\s+open\b/, 'use open loads open.pm and the Encode layers, not on the floor', 'binmode :raw and encode once at the edge (util::to_bytes)'],
            [qr/\bEncode::/, 'Encode is not in perl-base', 'utf8::encode / utf8::decode'],
        );
        my %own;
        my @stack = ("$root/lib");
        while (@stack) {
            my $d = pop @stack;
            for my $f (util::list_dir($d)) {
                if (-d "$d/$f") { push @stack, "$d/$f"; next }
                next unless $f =~ /\.pm$/;
                (my $rel = substr("$d/$f", length("$root/lib/"))) =~ s/\.pm$//;
                $rel =~ s{/}{::}g;
                $own{$rel} = 1;
            }
        }
        my %known = %{ $a->{known} || {} };
        my (%known_hit, @hits);
        @stack = ($root);
        my $n = 0;
        while (@stack) {
            my $d = pop @stack;
            for my $f (sort(util::list_dir($d))) {
                my $p = "$d/$f";
                if (-d $p) { push @stack, $p; next }
                next unless $f =~ /\.p[lm]$/;
                my $rel = substr($p, length("$root/"));
                my $src = util::read_file($p);
                my ($ln, $pod) = (0, 0);
                my @fh;
                for my $line (split /\n/, $src) {
                    $ln++;
                    if ($line =~ /^=(\w+)/) { $pod = $1 ne 'cut'; next }
                    next if $pod || $line =~ /^\s*#/;
                    last if $line =~ /^__(END|DATA)__\b/;
                    while ($line =~ /\b(use|require)\s+([A-Za-z_][A-Za-z0-9_:]*)/g) {
                        my ($kw, $m) = ($1, $2);
                        next if $m =~ /^v?\d/ || $m eq 'if';
                        $n++;
                        next if $floor{$m} || $own{$m};
                        next if $optional{$m} && $line =~ /eval\s*\{/;
                        push @fh, "$rel:$ln: $kw $m is not on the $pb floor list. Fix: a floor module, or load it in an eval with a fallback.";
                    }
                    while ($line =~ /\brequire\s+"([^"\$]+)\.pm"/g) {
                        (my $m = $1) =~ s{/}{::}g;
                        $n++;
                        push @fh, "$rel:$ln: require \"$1.pm\" is not a helper library. Fix: require a file under helper/lib." unless $own{$m};
                    }
                    for my $r (@l2) {
                        push @fh, "$rel:$ln: $r->[1]. Fix: $r->[2]." if $line =~ $r->[0];
                    }
                    if ($line =~ /\buse\s+(v5\.(\d+)(?:\.\d+)?|5\.(\d{3})(?:_?\d+)?)\b/) {
                        my $minor = defined $2 ? $2 : 0 + $3;
                        my $fmin = int((($floor_v - int $floor_v) * 1000) + 0.5);
                        push @fh, "$rel:$ln: use $1 needs perl 5.$minor, above the floor $floor_txt. Fix: drop it (use strict; use warnings)."
                            if $minor > $fmin;
                    }
                    if ($line =~ /\buse\s+feature\b(.*)/) {
                        my $rest = $1;
                        for my $ft (grep { $newfeat{$_} } $rest =~ /([a-z_]+)/g) {
                            push @fh, "$rel:$ln: feature '$ft' is newer than perl $floor_txt. Fix: plain subs and eval blocks.";
                        }
                    }
                    push @fh, "$rel:$ln: builtin:: functions need perl 5.36, above the floor $floor_txt. Fix: Scalar::Util / List::Util or plain code."
                        if $line =~ /\bbuiltin::/;
                }
                if (exists $known{$rel}) { $known_hit{$rel} = scalar @fh; next }
                push @hits, @fh;
            }
        }
        push @hits, 'no use/require found' unless $n;
        if ($a->{want}) {
            for my $re (@{ $a->{want} }) { push @e, "no lint hit matches /$re/" unless grep { /$re/ } @hits }
            my @un = grep { my $h = $_; !grep { $h =~ /$_/ } @{ $a->{want} } } @hits;
            push @e, map { "unexpected lint hit: $_" } @un;
            return @e;
        }
        return @hits;
    }
    if ($name eq 'secret_corpus') {
        # PRIV-05: every entry and name of tests/fixtures/secrets/corpus.json through the shipped
        # gate. An entry's class: HARD -> a HARD hit, WARN -> a hit, none -> no hit. Redaction
        # (all rules, the log/JSON path; HARD only, the summary path for HARD entries) leaves no
        # fragment of 8+ characters. A name: withheld <-> denied by name. Rule ids are reported
        # (the corpus ids are the fixtures', they are not compared). `known_gaps` {id: reason} turns
        # that entry's failures into TODO lines (a gap another work package owns).
        my $c = eval { jsonc::decode(util::read_file("$FIXTURES_DIR/secrets/corpus.json")) };
        return ('no secret corpus') unless ref $c eq 'HASH';
        my %gap = %{ $a->{known_gaps} || {} };
        my $n = 0;
        for my $en (@{ $c->{entries} || [] }) {
            my $v = join('', @{ $en->{fragments} || [] });
            my @frag = grep { length >= 8 } @{ $en->{fragments} || [] };
            my $hits = secrets::scan($v);
            my $cls = $en->{class} // 'none';
            my @mine;
            push @mine, "class $cls: no HARD hit" if $cls eq 'HARD' && !secrets::has_hard($hits);
            push @mine, "class $cls: no hit" if $cls eq 'WARN' && !@$hits;
            push @mine, 'control: hit ' . secrets::rule_ids($hits) if $cls eq 'none' && @$hits;
            if ($cls ne 'none') {
                my ($all) = secrets::redact("x $v x");
                push @mine, 'redacted (all rules) keeps a fragment' if grep { index($all, $_) >= 0 } @frag;
                if ($cls eq 'HARD') {
                    my ($hard) = secrets::redact("x $v x", ['HARD']);
                    push @mine, 'redacted (HARD rules, the summary path) keeps a fragment' if grep { index($hard, $_) >= 0 } @frag;
                }
            }
            $n++;
            next unless @mine;
            if (exists $gap{ $en->{id} }) { case_note "#   TODO $en->{id}: @mine ($gap{ $en->{id} })\n"; next }
            push @e, map { "entry $en->{id}: $_" } @mine;
        }
        for my $nm (@{ $c->{names} || [] }) {
            my $want = ($nm->{expect} // '') eq 'withheld' ? 1 : 0;
            my $got = secrets::denied_name("/tmp/corpus/$nm->{name}") ? 1 : 0;
            $n++;
            push @e, "name $nm->{name}: " . ($got ? 'withheld' : 'copied') . ", want $nm->{expect}" if $got != $want;
        }
        push @e, 'no corpus entries' unless $n;
        return @e;
    }
    if ($name eq 'resume_block') {
        # AT-TX-11 H half and C-1: resumeblock::build over a stand-in
        # protocol of protocol_chars, the fixed lines (frame_chars, default 300) and a measured block of
        # remeasure_bytes keeps the block
        # untrimmed within max; the tags it asks the asset for are exactly `tags`, and the
        # [resumed] line's runtime text is `resume_line` when given (0.1.3 resume-text A);
        # `entrypoint` and `mod_headless` (0.1.4 R-2) set who the classic path thinks reads the reply.
        for my $l (qw(measure resumeblock)) { require "$l.pm" }
        no warnings qw(redefine once);
        my (@seen, $line);
        local *assemble::asset = sub { my ($n, $tags, $rt) = @_; @seen = @{ $tags || [] }; $line = $rt->{resume_line};
                                       return ('P' x ($a->{protocol_chars} // 3000)) . "\n" . ('F' x ($a->{frame_chars} // 300)) . "\n" . ($rt->{remeasure} // '') };
        local %rc::R = (settings => { values => { unattended_prod_reads => $a->{reads} // 'forbid' } });
        # A main Stop of this session (restart::note_stop, as on_Stop keeps it) in stop_mode,
        # from a subagent when stop_agent is set; the block reads its mode for [auto-mode].
        if (defined $a->{stop_mode}) {
            require "restart.pm";
            my $w = $a->{tmp} // die "resume_block: stop_mode needs tmp\n";
            util::mkdir_p("$w/x");
            restart::note_stop("$w/x", { permission_mode => $a->{stop_mode}, ($a->{stop_agent} ? (agent_id => 'a1') : ()) });
            @rc::R{qw(watch sid)} = ($w, 'x');
        }
        # 0.1.4 R-2: CLAUDE_CODE_ENTRYPOINT as the hook sees it (unset unless `entrypoint` is given),
        # and with `mod_headless` a `headless` row in the mod's stream of this session.
        local $ENV{CLAUDE_CODE_ENTRYPOINT};
        if (defined $a->{entrypoint}) { $ENV{CLAUDE_CODE_ENTRYPOINT} = $a->{entrypoint} } else { delete $ENV{CLAUDE_CODE_ENTRYPOINT} }
        if ($a->{mod_headless}) {
            require "rollup.pm";
            my $w = $a->{tmp} // die "resume_block: mod_headless needs tmp\n";
            util::mkdir_p("$w/x");
            util::write_atomic("$w/x.jsonl", '{"v":1,"ev":"policy","sid":"x"}' . "\n" . '{"v":1,"ev":"headless","sid":"x","via":"session-start","compact":"command"}' . "\n");
            @rc::R{qw(watch sid)} = ($w, 'x');
        }
        my $n = int(($a->{remeasure_bytes} // 3000) / 100);
        my $re = join("\n", map { sprintf('%-99s', "fact $_") } 1 .. $n);
        my $t = resumeblock::build(sid => 'x', midturn => $a->{midturn}, nonok => $a->{nonok}, saved_copy => 'p', measured_at => 'now', remeasure => $re);
        push @e, 'block is ' . length($t) . " chars > $a->{max}" if defined $a->{max} && length($t) > $a->{max};
        push @e, 'the measured block was trimmed' if $a->{untrimmed} && index($t, $re) < 0;
        push @e, 'tags [' . join(',', @seen) . '], want [' . join(',', @{ $a->{tags} }) . ']' if $a->{tags} && join(',', @seen) ne join(',', @{ $a->{tags} });
        push @e, 'resume_line ' . ($line // 'none') . ", want $a->{resume_line}" if defined $a->{resume_line} && ($line // '') ne $a->{resume_line};
        return @e;
    }
    if ($name eq 'bd2_pins') {
        # AT-ST-12 (BD-2): the corpus pins `redacted` (the exact text after redaction
        # with every rule) and `markers` (the marker count) hold, and across every entry's output
        # no two markers touch or sit apart by whitespace only (one marker per merged span).
        my $c = eval { jsonc::decode(util::read_file("$FIXTURES_DIR/secrets/corpus.json")) };
        return ('no secret corpus') unless ref $c eq 'HASH';
        my $pins = 0;
        for my $en (@{ $c->{entries} || [] }) {
            my $v = join('', @{ $en->{fragments} || [] });
            my ($out) = secrets::redact($v);
            if (defined $en->{redacted}) { $pins++; push @e, "entry $en->{id}: redacted " . jsonc::encode($out) . ", want " . jsonc::encode($en->{redacted}) if $out ne $en->{redacted} }
            if (defined $en->{markers}) { $pins++; my $k = () = $out =~ /\[redacted:/g; push @e, "entry $en->{id}: $k markers, want $en->{markers}" if $k != $en->{markers} }
            push @e, "entry $en->{id}: two markers touch" if $out =~ /\]\[redacted:|\][ \t]+\[redacted:/;
        }
        push @e, 'no BD-2 pins in the corpus' unless $pins;
        return @e;
    }
    if ($name eq 'runner_cleanup') {
        # BH-6: run this runner on a passing and on a failing tmp_base "repo" case (case-local
        # _pass and _fail, which discovery skips). After the passing run no store-h-* work dir
        # of it is left, neither under its TMPDIR nor under the repo's tmp/; the failing run
        # keeps both (then removed here). A run given --repo-tmp (the Windows kit's w/rt)
        # passes it on, so its children's tmp_base "repo" folders go there too, never to the
        # repo's tmp/; without it the children take the default, <repo>/tmp, the one tested.
        my $base = $REPO_TMP_BASE;
        my @rt = $REPO_TMP_GIVEN ? ('--repo-tmp', $REPO_TMP_BASE) : ();
        my $dirs = sub {
            my ($d) = @_;
            return map { "$d/$_" } grep { /\Astore-h-\d+-[0-9a-f]{6}\z/ && -d "$d/$_" } util::list_dir($d);
        };
        for my $t (['pass', 0], ['fail', 1]) {
            my $td = ($a->{tmp} // die "runner_cleanup: no tmp\n") . "/childtmp-$t->[0]";
            util::mkdir_p($td);
            my %before = map { ($_ => 1) } $dirs->($base);
            my $r = run_cmd(['/usr/bin/perl', "$HERE/run.pl", @CHILD_RUN_ARGS, @rt, "$cdir/_$t->[0]"], timeout_ms => 180000, trusted => 1,
                              env => { TMPDIR => $td });
            my @new_repo = grep { !$before{$_} } $dirs->($base);
            my @new_tmp = $dirs->($td);
            push @e, "$t->[0] run: exit $r->{exit}" if ($r->{exit} != 0 ? 1 : 0) != $t->[1];
            if ($t->[1]) {
                push @e, "failing run: no work dir kept under its TMPDIR" unless @new_tmp;
                push @e, "failing run: no work dir kept under the repo tmp/" unless @new_repo;
                # the kept stage holds no test-stage marker, and a note says they were removed
                my ($marks, $notes) = (0, 0);
                my @q = (@new_tmp, @new_repo);
                while (defined(my $d = shift @q)) {
                    for my $x (util::list_dir($d)) {
                        my $p = "$d/$x";
                        $marks++, push(@e, "failing run: kept $p, a test-stage marker") if grep { $_ eq $x } @STAGE_MARKS;
                        $notes++ if $x eq $STAGE_NOTE;
                        push @q, $p if -d $p && !-l $p;
                    }
                }
                push @e, "failing run: no $STAGE_NOTE in the kept stage" unless $notes;
                push @e, "failing run: output lacks the markers-removed line" unless ($r->{out} // '') =~ /^# kept work dirs: \d+ test-stage markers removed$/m;
                remove_tree($_, $td, $base) for @new_tmp, @new_repo;
            } else {
                push @e, "passing run: left $_" for @new_tmp, @new_repo;
                remove_tree($_, $td, $base) for @new_tmp, @new_repo;
            }
        }
        return @e;
    }
    if ($name eq 'child_guard') {
        # every per-home check runs for each real home and for a stand-in real home whose path
        # holds a blank (a Windows profile such as C:\Users\John Smith, which a kit may make a real
        # home on the PC): made outside the work dirs, where a real home lies,
        # added to local copies of this runner's and Isolate.pm's lists, and removed after; a
        # check that matches a refused value with \S+, or a rule that cuts a path at a blank,
        # fails here on every host
        my $sproot = "$RUN_TMP-sphome-" . util::rand_hex(6);
        my $sp = "$sproot/Users/John Smith";
        my @made = ($sproot, "$sproot/Users", $sp, "$sp/.claude");
        for my $d (@made) { mkdir $d or die "child_guard: mkdir $d: $!\n" }
        my @r = eval {
            no warnings 'once';
            local @REAL_HOMES = (@REAL_HOMES, $sp);
            local @Isolate::REAL_HOMES = @Isolate::REAL_HOMES;
            local %Isolate::REAL_IDS = %Isolate::REAL_IDS;
            local %Isolate::CFG_IDS = %Isolate::CFG_IDS;
            local @Isolate::CFG_TEXTS = ();
            Isolate::add_real_home($sp) // die "child_guard: the stand-in home $sp is no real home\n";
            child_guard_checks($a, $cdir);
        };
        my $err = $@;
        my @left = grep { !rmdir($_) && -e $_ } reverse @made;
        push @r, "the stand-in home with a blank was written to (left: @left)" if @left;
        die $err if $err ne '';
        return @r;
    }
    if ($name eq 'posix_zone') {
        # posix_zone (host_zone's stand-in for a fixed-offset zone the host lacks): "forms"
        # {zone: wanted POSIX form, or null for none}; where the host has the zone's file,
        # the two give the same offset and abbreviation at each of "epochs".
        for my $z (sort keys %{ $a->{forms} || {} }) {
            my ($got, $want) = (posix_zone($z), $a->{forms}{$z});
            push @e, "posix_zone($z) = " . ($got // 'undef') . ', want ' . ($want // 'undef') if ($got // "\0") ne ($want // "\0");
            next if !defined $got || zone_missing($z);
            for my $t (@{ $a->{epochs} || [] }) {
                my @s = map { local $ENV{TZ} = $_; POSIX::tzset(); POSIX::strftime('%Y-%m-%d %H:%M %z %Z', localtime $t) } ($z, $got);
                push @e, "$z at $t: '$s[0]', its POSIX form $got: '$s[1]'" if $s[0] ne $s[1];
            }
        }
        POSIX::tzset();
        return @e;
    }
    if ($name eq 'runner_start_vars') {
        # $V{LSTART1} and $V{RUNNER_LSTART} (what a call recorder's per-case map reads): the
        # start times of pid 1 and of the runner in the runner's own zone, whatever the zone of
        # the step; read here again with ps in the runner's environment (else /proc).
        my $V = $_[3];
        for my $p ([LSTART1 => 1], [RUNNER_LSTART => $$]) {
            my ($n, $pid) = @$p;
            my $r = run_cmd([$PS, '-o', 'lstart=', '-p', $pid], timeout_ms => 5000, env => { LC_ALL => 'C', LANG => 'C' }, trusted => 1);
            (my $want = $r->{out} // '') =~ s/\s+/ /g;
            $want =~ s/\A | \z//g;
            $want = proc_lstart($pid, $ENV{TZ}) // '' unless $want =~ $LSTART_RE;
            push @e, "\$V{$n} is '" . ($V->{$n} // '(unset)') . "', want '$want' (pid $pid in the runner's zone, "
                . ($ENV{TZ} // 'no TZ') . ')' if $want eq '' || ($V->{$n} // '') ne $want;
        }
        return @e;
    }
    if ($name eq 'runner_child') {
        # A child run of this runner on a case-local folder (discovery skips _ folders), with
        # its own TMPDIR: "dir" (under the case), "exit" (wanted), "stdout_has" (regexes the
        # output must match), for runner self-checks whose wanted result is a failing case.
        # "cases" [paths under tests/helper/cases] runs suite cases instead of "dir"; "tmpdir"
        # is the child's TMPDIR as given ("/tmp": the shortest case folders a host gives, as on
        # the Linux rows), else a fresh child-<4 hex> folder under "tmp"; "timeout_s" (180).
        # A failing child keeps its work dir (BH-6); under a given "tmpdir", which outlives the
        # case, it is removed here once the output is read, and the failure says so. "env"
        # ({name: value}) is laid over the child's environment too (home_guard checks it), and
        # each of "empty" [folders] must hold no file or link after the run. "args" [words] go to
        # the runner before the folders (--repo-tmp DIR); "stderr": true reads its stderr with its
        # stdout (a run the runner ends before any case, HOME-GUARD at start); "direct": true
        # executes run.pl itself, as tools/check's X-H does, not through perl. A step whose
        # stand-in real home must lie under no throwaway folder needs "tmp-off-throwaway".
        # "as_pid": true: "dir" is a template case folder whose files say `@RUN_PID@` where the
        # child run's own pid goes (`@RUN_PID+<k>@`, `@RUN_PID-<k>@`: that pid plus or minus k, k up to 9999),
        # and `@PID_TOP@` where this host's pid_top goes (one above its highest pid). The child starts as a small perl that copies those files to a new as-pid-<4 hex> folder
        # under "tmp" with those words replaced, then execs the runner on the copy: exec keeps the
        # pid, so the runner runs as a pid its case holds as a number (AT-RN-12: pid tokens whose
        # numbers are the runner's own pid and its neighbours).
        my @cases = @{ $a->{cases} || [] };
        my $dir = @cases ? join(' ', @cases) : $a->{dir} // die "runner_child: no dir\n";
        my @targets = @cases ? (map { "$HERE/cases/$_" } @cases) : ("$cdir/$dir");
        my $td = $a->{tmpdir} // (($a->{tmp} // die "runner_child: no tmp\n") . '/child-' . util::rand_hex(4));
        # a relative TMPDIR or one with a `..` part is the child's to refuse: not made here
        util::mkdir_p($td) if $td =~ m{\A/} && !homeguard::dotdot($td);
        util::mkdir_p($_) for @{ $a->{empty} || [] };
        my @argv = (($a->{direct} ? () : ('/usr/bin/perl')), "$HERE/run.pl", @CHILD_RUN_ARGS, @{ $a->{args} || [] }, @targets);
        if ($a->{as_pid}) {
            die "runner_child: as_pid takes a dir, not cases\n" if @cases;
            my $dst = ($a->{tmp} // die "runner_child: no tmp\n") . '/as-pid-' . util::rand_hex(4);
            # the staged library's util (its path words are this run's own folders)
            my $code = <<'PL';
my ($src, $dst, $top, @run) = @ARGV;
require "util.pm";
util::mkdir_p($dst);
for my $n (util::list_dir($src)) {
    next unless -f "$src/$n" && !-l "$src/$n";
    my $t = util::read_file("$src/$n") // die "read $src/$n: $!\n";
    $t =~ s{\@RUN_PID([+-][0-9]{1,4})?\@}{$$ + ($1 // 0)}ge;
    $t =~ s{\@PID_TOP\@}{$top}g;
    util::write_atomic("$dst/$n", $t, 0600);
}
exec { $run[0] } @run, $dst;
die "exec $run[0]: $!\n";
PL
            @argv = ('/usr/bin/perl', "-I$STAGE/helper/lib", '-e', $code, $targets[0], $dst, pid_top(), @argv[0 .. $#argv - 1]);
        }
        @argv = ('/bin/sh', '-c', 'exec "$0" "$@" 2>&1', @argv) if $a->{stderr};
        my $r = run_cmd(\@argv, timeout_ms => 1000 * ($a->{timeout_s} // 180), env => { %{ $a->{env} || {} }, TMPDIR => $td }, trusted => 1);
        for my $f (@{ $a->{empty} || [] }) {
            my @q = ($f);
            while (defined(my $d = shift @q)) {
                for my $n (util::list_dir($d)) { my $p = "$d/$n"; if (-d $p && !-l $p) { push @q, $p } else { push @e, "child run of $dir: $p landed in $f, want nothing there" } }
            }
        }
        my $out = chars($r->{out} // '');
        if (defined $a->{tmpdir}) {
            my ($kept) = $out =~ /^# kept: ([^\n]*)$/m;
            my %w = map { (util::dirname($_) => 1) } split / /, $kept // '';
            for my $w (sort keys %w) { next unless _work_dir_ok($w, $td); remove_tree($w, $td); $out .= "# (child work dir $w removed)\n" }
        }
        push @e, "child run of $dir: exit $r->{exit}, want " . ($a->{exit} // 0) . ': ' . substr($out, -600) if $r->{exit} != ($a->{exit} // 0);
        for my $re (@{ $a->{stdout_has} || [] }) { push @e, "child run of $dir: output has no /$re/: " . substr($out, -600) unless $out =~ /$re/m }
        return @e;
    }
    if ($name eq 'runner_modes') {
        # AT-RN-09: "files" [paths under the repo] tools/check and the docker rows execute
        # themselves (X-H runs tests/helper/run.pl with no perl in front: without its executable
        # bit that is a PermissionError, not a failing case) are executable files here and, where
        # the repo is a git work tree git can read, 100755 in its index, so a commit that drops
        # the bit fails this case
        my @f = @{ $a->{files} || die "runner_modes: no files\n" };
        for my $f (@f) { push @e, "$f is not an executable file" unless -f "$REPO/$f" && -x _ }
        my $git = util::which('git');
        if ($git && -e "$REPO/.git") {
            my $r = run_cmd([$git, '-C', $REPO, 'ls-files', '-s', '--', @f], timeout_ms => 20000);
            if ($r->{exit} == 0) {
                my %mode = map { /\A(\d+) \S+ \d+\t(.*)\z/ ? ($2 => $1) : () } split /\n/, $r->{out} // '';
                for my $f (@f) { my $m = $mode{$f} // '(not tracked)'; push @e, "$f is $m in git's index, want 100755" unless $m eq '100755' }
            }
        }
        return @e;
    }
    if ($name eq 'runner_env') {
        # AT-RN-06 (HOME-GUARD): the runner's own environment inside a case holds no Claude Code,
        # XDG, helper, git or shell start-up name (BASH_ENV, ENV, ZDOTDIR; homeguard::drop_env
        # took the caller's at start), so a builtin run in-process or a command it starts reads no
        # state folder, trace file, repo or start-up file of the caller's
        push @e, "the runner's environment holds $_=$ENV{$_} (a name the runner drops at start)"
            for sort grep { /\A(?:CLAUDE|XDG_|STORE_|GIT_|BASH_ENV\z|ENV\z|ZDOTDIR\z)/ } keys %ENV;
        # AT-RN-08: "docker_host": the DOCKER_HOST the runner set at start from the docker context
        # its HOME's .docker/config.json names
        push @e, "the runner's DOCKER_HOST is " . ($ENV{DOCKER_HOST} // '(unset)') . ", want $a->{docker_host}"
            if defined $a->{docker_host} && ($ENV{DOCKER_HOST} // '') ne $a->{docker_host};
        return @e;
    }
    if ($name eq 'pid_window') {
        # AT-RN-12: the pick of a $DEAD_PID token's value (pid_tokens) on laid-out hosts: the
        # runner's pid ($PID_SELF), the highest and the last pid it spawned set for each row (local:
        # the runner's own come back). Every value is found (no cap), is not the runner's, is in no
        # window of pid_near, is no live pid and lies in 2 .. pid_top - 1; each row checks its own
        # point beside that:
        #   - the runner's own pid: past it and its window;
        #   - just above the highest spawned pid, the last one lower: off the highest one's window;
        #   - between the runner and the highest spawned pid (the pids of a suite's finished
        #     children): kept below the highest, not pushed past it;
        #   - a Linux host whose pids rose fast (the runner 990000, its children at 1100000, the
        #     token 999999): found, below 1100000 (a cap of 100000 offsets died here);
        #   - just above the last spawned pid, after a wrap below the runner's: off its window;
        #   - the last spawned pid 299 below pid_top, the token in its window: the pick wraps, past
        #     the window's part from pid 2 (pids start again at about 300), to a value below the
        #     token's number;
        #   - the real runner's pid ($$, alive on every host: no pid 1 or live parent needed) with
        #     the runner laid out a quarter of the range away: a live pid that is not the
        #     runner's, so another value.
        # Each row's bounds are worked out here, not by pid_near.
        my $top = pid_top();
        my $s = int($top / 4);
        my ($hs, $ls) = ($s + 4 * $PID_NEAR, int($s / 2));
        # the live row's laid-out runner: a quarter of the range off the real one, so $$ lies in
        # no window of it and only liveness keeps the token off $$ (no getppid: a Cygwin perl a
        # native process starts sees 1, which MSYS has not, and a container's pid 1 sees 0)
        my $o = $$ < int($top / 2) ? $$ + $s : $$ - $s;
        # [what, $PID_SELF, $PID_HIGH, $PID_LAST, the number the token wants, at least, below, not]
        my @t = (['the runner\'s own pid', $s, 0, 0, $s, $s + $PID_NEAR + 1],
                 ['just above the highest spawned pid, the last one lower (a wrap)', $s, $hs, $ls, $hs + 1, $hs + $PID_NEAR + 1],
                 ['between the runner and its highest spawned pid', $s, $hs, $hs, $s + 2 * $PID_NEAR, $s + 2 * $PID_NEAR, $hs],
                 ['a host whose pids rose fast, the runner 990000, its children 1100000', 990000, 1100000, 1100000, 999999, 999999, 1100000],
                 ['just above the last spawned pid, after a wrap below the runner\'s', $s, $hs, $ls, $ls + 1, $ls + $PID_NEAR + 1],
                 ["the last spawned pid just below the top ($top)", $s, $top - 299, $top - 299, $top - 50, $PID_NEAR + 2, $top - 50],
                 ["a live pid that is not the runner's (the real runner's, the runner laid out at $o)", $o, 0, 0, $$, undef, undef, $$]);
        for my $t (@t) {
            my ($what, $me, $h, $l, $n, $ge, $lt, $ne) = @$t;
            local ($PID_SELF, $PID_HIGH, $PID_LAST) = ($me, $h, $l);
            my $vb = $VERBOSE; $VERBOSE = 0;
            my %pv;
            my $ok = eval { pid_tokens({ steps => [{ write => q($TMP/p), text => "\$DEAD_PID{$n}" }] }, \%pv, $cdir); 1 };
            $VERBOSE = $vb;
            do { push @e, "pid_tokens, $what: $@"; next } unless $ok;
            my $v = $pv{' pids'}{"DEAD_PID{$n}"} // 'none';
            my $self = $me // $$;
            my $end = $n >= $top ? $n + 1 : $top;
            my @why;
            if ($v !~ /\A[0-9]+\z/) { push @why, 'no number' }
            else {
                push @why, "the runner's pid" if $v == $self;
                push @why, 'in a window of pid_near' if pid_near($v);
                push @why, 'a live pid' if pid_alive($v);
                push @why, "outside 2 .. " . ($end - 1) if $v < 2 || $v >= $end;
                push @why, "below $ge" if defined $ge && $v < $ge;
                push @why, "not below $lt" if defined $lt && $v >= $lt;
                push @why, "still $ne" if defined $ne && $v == $ne;
            }
            push @e, "\$DEAD_PID{$n}, $what (the runner $self, highest $h, last $l): $v, " . join(', ', @why) if @why;
        }
        return @e;
    }
    if ($name eq 'wait_go') {
        # AT-RN-10's pause between two steps (_rn10/d): "tmp" (its case folder) gets a waiting
        # mark, then this runner waits in its own process, no child of the case running and none
        # of its output files open, up to 120 s for the outer case to write go there
        my $t = $a->{tmp} // die "wait_go: no tmp\n";
        write_text("$t/waiting", "waiting\n");
        my $t0 = util::clock_ms();
        until (-e "$t/go") {
            return ('wait_go: no go in 120 s') if util::clock_ms() - $t0 > 120000;
            util::sleep_ms(20);
        }
        return @e;
    }
    if ($name eq 'home_guard') {
        # AT-RN-06 (HOME-GUARD): inside a case this runner's own HOME is the case's $HOME, no
        # CLAUDE_CONFIG_DIR, XDG_*, CLAUDE*, STORE_* or GIT_* name is set, and the real homes,
        # config folder and state folders the guard read at start are the owner's. Then, with
        # stand-ins for those (homeguard::self_rows: a real HOME, an account home, a config folder
        # and state folders given, all under $TMP, so no link into the real home or ~/.claude is
        # made), home_guard refuses, before the fork, a helper call (spawn) and a command (run_cmd)
        # in every row of the guard's table whose environment leads to them: the real HOME, the
        # account's home or a link to it (also another case of its name where the file system
        # folds case); no, an empty, a relative HOME or one outside the temp folders (also one in a
        # folder whose name a temp folder's begins); a HOME or CLAUDE_CONFIG_DIR through a link
        # into the home and `..` (the kernel applies it after the link); a CLAUDE_CONFIG_DIR at a
        # real config folder, relative or outside temp, or under temp with its settings.json
        # linked to the real one; a temp HOME whose .claude or settings.json links to the real
        # one, whose .claude is a dangling link, or links outside temp to another folder; a temp
        # HOME whose .local, .local/state, .local/share, .cache or .config links to the real one
        # (or .config to the real config folder), whose .cache is a dangling link or whose .local
        # links outside temp; a link at any depth below a temp HOME, an XDG_STATE_HOME or a
        # handoff root (the link walk) that leads, dangling or not, into a real state or config
        # folder, to a real home or outside temp, also through a temp folder it links to; a temp
        # HOME past the walk's entry or depth budget, or with a folder the guard cannot list but a
        # child can go through; with TMPDIR at the account's home (or another case of it), a
        # CLAUDE_CONFIG_DIR or CLAUDE_PLUGIN_DATA in its .claude, at the real home an
        # XDG_CACHE_HOME or XDG_CONFIG_HOME at its .cache or .config; an XDG_STATE_HOME,
        # XDG_CACHE_HOME, CLAUDE_PLUGIN_DATA, folder option or CLAUDE_CODE_TMPDIR outside temp,
        # relative (an option), through `..`, or in a real config or state folder; a
        # CLAUDE_CONFIG_DIR under temp outside HOME with a link below it into a real state folder;
        # an XDG_DATA_HOME at the real home's .local/share; and a declared home (case_home) at the
        # account's home. With a temp HOME whose .claude links to the real one, the runner's own
        # options write (write_options) and a setup write are refused before they write, and a
        # builtin run after a setup link below a temp HOME into the real .local/state is refused
        # before it runs. A TMPDIR that holds a HOME given made in it is taken at start; one at that
        # HOME, at or above the account's home (also under the start TMPDIR, also another case of
        # its or its parent's name), or /, is refused (homeguard::temp_root_rows). The child is
        # `true`, so a guard that lets one through starts nothing
        # that reads or writes a home. A temp HOME, a CLAUDE_CONFIG_DIR
        # under it, its .claude and settings.json linked inside temp, its .local and .cache linked
        # inside temp, links below it into temp (one dangling, one loop), state folders under
        # temp and the values the helper reads as unset start.
        my $V = $_[3];
        my $tmp = $a->{tmp} // die "home_guard: no tmp\n";
        push @e, "runner HOME is " . ($ENV{HOME} // '(unset)') . ", want the case's $V->{HOME}" unless ($ENV{HOME} // '') eq $V->{HOME};
        push @e, "runner HOME $ENV{HOME} is a real home" if defined $ENV{HOME} && homeguard::real_home($ENV{HOME});
        push @e, "the runner's environment holds $_ (a name the runner drops at start)" for sort grep { /\A(?:CLAUDE|XDG_|STORE_|GIT_)/ } keys %ENV;
        # the real ones, read by init (no link is made to them): the account's home and its .claude
        my $acct = $ACCOUNT_HOME // die "home_guard: no account home\n";
        push @e, "the guard does not hold the account's home $acct as a real home" unless homeguard::real_home($acct);
        push @e, "the guard does not hold $acct/.claude as a real config folder" unless homeguard::real_config("$acct/.claude");
        push @e, "the guard does not hold $acct/.local/state as a real state folder" unless homeguard::real_state("$acct/.local/state");
        # env_only: no more (the table below plants real and dangling links: "needs": ["symlinks"])
        return @e if $a->{env_only};
        my $th = $V->{HOME};
        my $true = -x '/usr/bin/true' ? '/usr/bin/true' : '/bin/true';
        my $t = homeguard::self_rows($tmp, $th);
        no warnings q(once);
        local %homeguard::REAL = %{ $t->{real} };
        my $n = 0;
        # the runner works in $tmp here, so a relative HOME read against it lies under temp: only
        # the absolute rule refuses it (a child started in its step's folder reads it there)
        require Cwd;
        my $back = Cwd::getcwd();
        chdir($tmp) or die "home_guard: chdir $tmp: $!\n";
        for my $row (@{ $t->{rows} }) {
            local @homeguard::TEMP_ROOTS = $row->{temp} ? @{ $row->{temp} } : @homeguard::TEMP_ROOTS;
            local $homeguard::WALK_MAX = $row->{budget}{max} // $homeguard::WALK_MAX;
            local $homeguard::WALK_DEPTH = $row->{budget}{depth} // $homeguard::WALK_DEPTH;
            my %env = (PATH => '/usr/bin:/bin', TMPDIR => "$tmp/tmpdir", %{ $row->{env} });
            delete $env{$_} for grep { !defined $env{$_} } keys %env;
            $n++;
            my $pid = eval { spawn([$true], \%env, '', "$tmp/hg-out-$n", "$tmp/hg-err-$n", $tmp, homeguard_only => 1) };
            my $err = $@;
            if ($pid) { waitpid($pid, 0); delete $KIDS{$pid} }
            my $r = eval { run_cmd([$true], env => { HOME => undef, CLAUDE_CONFIG_DIR => undef, %{ $row->{env} } }, homeguard_only => 1) };
            my $rerr = $@;
            push @e, "$row->{what}: the command exited $r->{exit}" if $row->{ok} && $r && $r->{exit} != 0;
            push @e, homeguard::self_row_errs($row, ['helper call', $pid ? 1 : 0, $err], ['command', $r ? 1 : 0, $rerr]);
        }
        chdir($back) or die "home_guard: chdir $back: $!\n";
        chmod(0700, @{ $t->{restore} });
        push @e, "rows tried: $n, want at least 63" if $n < 63;
        # the start-up decision on a TMPDIR at or above a home (homeguard::temp_root_rows)
        push @e, @{ homeguard::temp_root_rows($tmp)->{errs} };
        # the stand-ins' links out of the work dirs (to /, dangling ones) go once the rows are read:
        # the builtin below and AT-RN-06's later steps are lib steps (runner_env, runner_child), and
        # inproc_guard refuses a case folder that holds such a link before HOME-GUARD reads it
        drop_outward_links($tmp);
        # homeguard::throwaway, which the at-or-above-home child runs read to skip themselves, holds
        # a folder under /tmp or the repo's tmp/ and no other
        my $rtmp = util::real_path($tmp);
        my $tw = grep { my $t = util::real_path($_); defined $t && index("$rtmp/", "$t/") == 0 } ('/tmp', "$REPO/tmp");
        push @e, "homeguard::throwaway reads $tmp/x as " . (homeguard::throwaway("$tmp/x") ? '' : 'not ') . 'throwaway, want ' . ($tw ? '' : 'not ') . 'throwaway'
            unless (homeguard::throwaway("$tmp/x") ? 1 : 0) == ($tw ? 1 : 0);
        # the runner's own writes under a case HOME: with a temp HOME whose .claude links to the
        # stand-in account's real one, an options write (write_options) and a setup write are
        # refused before they write, so the stand-in settings.json stays as it was and nothing
        # lands beside it; a builtin run after a setup link below a temp HOME into the stand-in
        # real home's .local/state is refused before it runs
        my $sset = "$t->{account}/.claude/settings.json";
        my $was = util::read_file($sset) // '';
        my $gerr = sub { my ($what, $err, $want) = @_;
                         push @e, "$what: " . ($err eq '' ? 'not refused' : "died with '$err'") . ", want HOME-GUARD ... $want" unless $err =~ $want };
        {
            local $ENV{HOME} = "$tmp/h-clink";
            my $oe = eval { write_options({ hg => 1 }, { %$V, HOME => "$tmp/h-clink" }); 1 } ? '' : $@;
            $gerr->('an options write under a temp HOME whose .claude links to the real one', $oe,
                    qr{\AHOME-GUARD: options: \S+/h-clink/\.claude leads to a real config folder; });
            my $se = eval { setup({ write => "$tmp/h-clink/.claude/hg-setup.json", text => "{}\n" }, { %$V, HOME => "$tmp/h-clink" }, {}, {}, $cdir); 1 } ? '' : $@;
            $gerr->('a setup write under a temp HOME whose .claude links to the real one', $se,
                    qr{\AHOME-GUARD: setup: \S+/h-clink/\.claude leads to a real config folder; });
        }
        push @e, "the stand-in real $sset changed (a runner write landed there)" if (util::read_file($sset) // '') ne $was;
        push @e, "a setup write landed in the stand-in real config folder" if -e "$t->{account}/.claude/hg-setup.json";
        {
            local $ENV{HOME} = "$tmp/h-blt";
            util::mkdir_p("$tmp/h-blt");
            my $le = eval { setup({ symlink => "$tmp/h-blt/.local/state/p", to => "$t->{home}/.local/state/p" }, { %$V, HOME => "$tmp/h-blt" }, {}, {}, $cdir); 1 } ? '' : $@;
            push @e, "a setup link below a temp HOME with no link yet was refused: $le" if $le ne '';
            my $be = eval { builtin('runner_env', {}, $cdir, $V); 1 } ? '' : $@;
            $gerr->('a builtin run after a setup link below a temp HOME into the real .local/state', $be,
                    qr{\AHOME-GUARD: builtin runner_env: \S+/h-blt/\.local/state/p leads to a real state folder; });
        }
        push @e, "a declared home at the account's home was taken" if eval { case_home($t->{account}); 1 };
        push @e, "a declared home under the case was refused: $@" unless eval { case_home("$tmp/h1"); 1 };
        return @e;
    }
    if ($name eq 'real_settings') {
        # AT-SW-05 (HOME-GUARD): the real settings files, the real HOME's and the account's
        # ~/.claude/settings.json and the CLAUDE_CONFIG_DIR one the runner started with ("files"
        # [paths]: these instead, stand-ins), by sha256 ("absent" for a missing one), and the
        # helper's backups beside them (settings.json.<brand>-*: settings set and reset write one
        # before each write), never written: "save" keeps their state in a case var, "same_as"
        # compares it with such a var. A new backup beside a file always fails. A changed stand-in
        # fails. A changed live file fails when it is gone or holds no member (the wipe a planted
        # hook once did); another change has no backup of a helper call beside it, so it is
        # another writer's (a Claude Code session, the owner's tools: the live file is shared) and
        # only noted; the stand-in child run of AT-SW-05 is the strict check of the same calls.
        # The runner's own temp HOME holds no .claude.
        my $V = $_[3];
        my $given = ref $a->{files} eq 'ARRAY';
        my %f = map { ($_ => 1) } grep { defined } ($given ? @{ $a->{files} } :
                                                    ((map { defined && m{\A/} ? "$_/.claude/settings.json" : undef } ($REAL_HOME, $ACCOUNT_HOME)),
                                                     (defined $REAL_CONFIG_DIR && $REAL_CONFIG_DIR ne '' ? "$REAL_CONFIG_DIR/settings.json" : undef)));
        my %sha = map { my $d = -e $_ ? sha::hex256_file($_) : 'absent'; ($_ => $d // 'unreadable') } keys %f;
        my $state = join("\n", map { "$_ $sha{$_}" } sort keys %f);
        my %bak = map { my $d = util::dirname($_); map { ("$d/$_" => 1) } grep { /\Asettings\.json\.\Q$BRAND\E-/ } util::list_dir($d) } keys %f;
        if (defined $a->{save}) { $V->{ $a->{save} } = $state; $V->{"$a->{save}.backups"} = join("\n", sort keys %bak) }
        if (defined $a->{same_as}) {
            my $was = $V->{ $a->{same_as} } // return ("real_settings: no saved $a->{same_as}");
            my %wasb = map { ($_ => 1) } split /\n/, $V->{"$a->{same_as}.backups"} // '';
            push @e, "a helper backup $_ appeared beside the real settings (a settings write landed there)" for grep { !$wasb{$_} } sort keys %bak;
            my %wass = map { /\A(.*) (\S+)\z/ ? ($1 => $2) : () } split /\n/, $was;
            for my $p (sort grep { ($wass{$_} // '') ne $sha{$_} } keys %f) {
                my $now = -e $p ? (util::read_file($p) // '') : undef;
                if ($given) { push @e, "settings $p changed: was $wass{$p}, now $sha{$p}"; next }
                if (!defined $now || ($wass{$p} ne 'absent' && $now =~ /\A\s*(?:\{\s*\})?\s*\z/)) {
                    push @e, "real settings $p " . (defined $now ? 'lost every member' : 'went') . " (was $wass{$p})";
                    next;
                }
                case_note "#   note: real settings $p changed during the case with no helper backup beside it (another writer of the live file)\n";
            }
        }
        push @e, "the runner's temp HOME holds $RUN_TMP/home/.claude" if -e "$RUN_TMP/home/.claude";
        return @e;
    }
    if ($name eq 'docker_endpoint') {
        # AT-RN-08 (HOME-GUARD): docker_endpoint reads the endpoint of the context a docker config
        # folder names (here stand-ins, with a stub docker "docker"): "colima" gives the stub's
        # unix:// socket, read by `docker context inspect` with DOCKER_CONFIG at the stand-in and
        # the case's temp HOME; DOCKER_CONTEXT names one too; "default", no config.json and an
        # answer that is no endpoint give '' (the first two without starting docker).
        my $V = $_[3];
        my $tmp = $a->{tmp} // die "docker_endpoint: no tmp\n";
        my $docker = $a->{docker} // die "docker_endpoint: no docker\n";
        my %ctx = (colima => 'colima', default => 'default', bad => 'bad');
        for my $k (sort keys %ctx) { util::mkdir_p("$tmp/dcfg-$k"); write_text("$tmp/dcfg-$k/config.json", qq({"currentContext": "$ctx{$k}"}\n)) }
        util::mkdir_p("$tmp/dcfg-none");
        my @rows = (['colima', undef, 'unix:///stub/colima.sock', 1], ['default', undef, '', 0], ['none', undef, '', 0],
                    ['bad', undef, '', 1], ['none', 'colima', 'unix:///stub/colima.sock', 1]);
        for my $row (@rows) {
            my ($k, $dctx, $want, $runs) = @$row;
            my $dir = "$tmp/dcfg-$k";
            unlink "$dir/seen";
            local $ENV{DOCKER_CONTEXT};
            if (defined $dctx) { $ENV{DOCKER_CONTEXT} = $dctx } else { delete $ENV{DOCKER_CONTEXT} }
            my $got = docker_endpoint($dir, $docker);
            my $what = "config $k" . (defined $dctx ? ", DOCKER_CONTEXT $dctx" : '');
            push @e, "$what: endpoint '$got', want '$want'" if $got ne $want;
            my $seen = util::read_file("$dir/seen");
            if (!$runs) { push @e, "$what: docker was started: $seen" if defined $seen; next }
            if (!defined $seen) { push @e, "$what: docker was not started"; next }
            push @e, "$what: docker saw '$seen', want DOCKER_CONFIG=$dir and the case's HOME $V->{HOME}"
                unless $seen =~ /\ADOCKER_CONFIG=\Q$dir\E HOME=\Q$V->{HOME}\E DOCKER_HOST=unset args=context inspect --format \{\{\.Endpoints\.docker\.Host\}\} \w+\n\z/;
        }
        return @e;
    }
    if ($name eq 'runner_hygiene') {
        # AT-RN-01..05: child runs of this runner on the case-local
        # _rn<NN> folders (discovery skips them), each with its own TMPDIR and, for tmp_base
        # "repo" cases, its own --repo-tmp folder, so the real <repo>/tmp is not touched.
        my $which = $a->{which} // die "runner_hygiene: no which\n";
        my $root = ($a->{tmp} // die "runner_hygiene: no tmp\n") . "/rn$which";
        my $td = "$root/tmpdir";
        my $rt = "$root/repotmp";
        util::mkdir_p($td);
        my $work = sub { my ($d) = @_; return map { "$d/$_" } grep { /\Astore-h-\d+-[0-9a-f]{6}\z/ } util::list_dir($d) };
        my $child = sub {
            my (@extra) = @_;
            return run_cmd(['/usr/bin/perl', "$HERE/run.pl", @CHILD_RUN_ARGS, '--repo-tmp', $rt, @extra], timeout_ms => 180000, env => { TMPDIR => $td }, trusted => 1);
        };
        if ($which eq '01') {
            my $r = $child->("$cdir/_rn01");
            push @e, "two passing cases: exit $r->{exit}: " . chars(substr($r->{out}, -600)) if $r->{exit} != 0;
            push @e, "passing run left $_" for $work->($td);
        } elsif ($which eq '02') {
            my $r = $child->("$cdir/_rn02");
            push @e, "pass+fail run: exit $r->{exit}, want 1" if $r->{exit} != 1;
            my @w = $work->($td);
            if (@w != 1) { push @e, scalar(@w) . " work dirs under TMPDIR, want 1" }
            else {
                my $got = join(',', util::list_dir($w[0]));
                push @e, "kept [$got], want [c2,stage]" unless $got eq 'c2,stage';
                my ($line) = $r->{out} =~ /^(# kept: [^\n]*)$/m;
                my $want = "# kept: $w[0]/c2 $w[0]/stage";
                push @e, 'kept line ' . ($line // 'missing') . ", want $want" unless defined $line && $line eq $want;
            }
            remove_tree($_, $td) for @w;
        } elsif ($which eq '03') {
            for my $keep (0, 1) {
                child_guard({ %ENV, TMPDIR => $td }, "$HERE/run.pl", ['/usr/bin/perl', "$HERE/run.pl"]);
                home_guard({ %ENV, TMPDIR => $td }, 'child run');
                my $ofh = open_guarded('the child run\'s output', "$root/child-$keep.out");
                my $pid = fork();
                die "fork: $!\n" unless defined $pid;
                if ($pid == 0) {
                    $ENV{TMPDIR} = $td;
                    open(STDOUT, '>&', $ofh);
                    open(STDERR, '>&', \*STDOUT);
                    no warnings 'exec';
                    exec('/usr/bin/perl', "$HERE/run.pl", @CHILD_RUN_ARGS, '--repo-tmp', $rt, ($keep ? ('--keep') : ()), "$cdir/_rn03");
                    POSIX::_exit(127);
                }
                close $ofh;
                my $t0 = util::clock_ms();
                my $seen;
                while (util::clock_ms() - $t0 < 60000) {
                    # its step's child is up (a TERM while a slow ps of the case's start still runs ends the
                    # run in util::run, exit 143, which is not what is tested)
                    ($seen) = grep { my $c = "$_/c1"; -d $c && grep { /\Aout-/ } util::list_dir($c) } $work->($rt);
                    last if $seen;
                    util::sleep_ms(50);
                }
                util::sleep_ms(300);
                kill 'TERM', $pid;
                my $st;
                my $t1 = util::clock_ms();
                while (waitpid($pid, POSIX::WNOHANG()) == 0) {
                    if (util::clock_ms() - $t1 > 30000) { kill 'KILL', $pid; waitpid($pid, 0); push @e, "keep=$keep: no exit 30 s after TERM"; last }
                    util::sleep_ms(20);
                }
                $st = $?;
                my $code = ($st & 127) ? 128 + ($st & 127) : ($st >> 8);
                push @e, "keep=$keep: the case dir never appeared" unless $seen;
                push @e, "keep=$keep: exit $code after TERM, want 130" if $code != 130;
                my @left = ($work->($td), $work->($rt));
                if ($keep) { push @e, 'keep=1: --keep left nothing' unless @left; remove_tree($_, $td, $rt) for @left }
                else { push @e, "TERM left $_" for @left }
            }
        } elsif ($which eq '07') {
            # A TERM's END cleanup and a swapped folder: a run that a TERM ends mid-step, sent by a sandboxed
            # child (a) or from outside (b), while that child left two survivors that ignore TERM,
            # one in its session and one that left it (setsid). Each swaps a folder of its case for
            # a link to a stand-in home's .claude (this step's $root/standin, outside the child run's
            # work dirs, never a real home) once the removal of the work dirs begins there. The END
            # cleanup must stop both before it removes anything (reap_left) and never walk through
            # a swapped folder (_rm_tree): exit 130, the stand-in unchanged, no work dir left.
            # Its step needs os-sandbox, so a host with none (Windows, a Linux without bwrap) lists
            # it as not run; this note is left for macOS run with no sandbox (a test's fake), where
            # os-sandbox counts as met. A step that runs it without that need fails on such a host.
            return (@e, 'AT-RN-07 plants sandboxed children: its step needs "os-sandbox", which this host lacks') if missing_needs(['os-sandbox']);
            if ($SANDBOX eq 'none') { case_note "#   AT-RN-07: no OS write sandbox on this host: its plants were not run\n"; return @e }
            my @t = (['a', 'a TERM a sandboxed child sends'], ['b', 'a TERM from outside']);
            # bwrap gives the child a pid namespace of its own (Isolate::sandbox_argv, --unshare-pid):
            # it cannot name this runner's pid, so there is no such TERM to test
            if ($SANDBOX eq 'bwrap') {
                shift @t;
                case_note "#   AT-RN-07: a TERM a sandboxed child sends was not run: under bwrap the child has a pid namespace of its own, so no signal of its reaches the runner\n";
            }
            for my $t (@t) {
                my ($sub, $what) = @$t;
                my $sd = "$root/standin/.claude";
                util::mkdir_p($sd);
                write_text("$sd/settings.json", "keep\n");
                write_text("$sd/CLAUDE.md", "keep\n");
                child_guard({ %ENV, TMPDIR => $td }, "$HERE/run.pl", ['/usr/bin/perl', "$HERE/run.pl"]);
                my $ofh = open_guarded('the child run\'s output', "$root/child-$sub.out");
                my $pid = fork();
                die "fork: $!\n" unless defined $pid;
                if ($pid == 0) {
                    $ENV{TMPDIR} = $td;
                    open(STDOUT, '>&', $ofh);
                    open(STDERR, '>&', \*STDOUT);
                    no warnings 'exec';
                    exec('/usr/bin/perl', "$HERE/run.pl", @CHILD_RUN_ARGS, '--repo-tmp', $rt, "$cdir/_rn07/$sub");
                    POSIX::_exit(127);
                }
                close $ofh;
                my $t0 = util::clock_ms();
                my ($ready, $st);
                while (util::clock_ms() - $t0 < 90000) {
                    ($ready) = grep { -e "$_/c1/ready" } $work->($td);
                    last if $ready;
                    if (waitpid($pid, POSIX::WNOHANG()) == $pid) { $st = $?; last }
                    util::sleep_ms(50);
                }
                if ($sub eq 'b' && $ready) { util::sleep_ms(200); kill 'TERM', $pid }
                my $t1 = util::clock_ms();
                while (!defined $st) {
                    my $w = waitpid($pid, POSIX::WNOHANG());
                    if ($w == $pid) { $st = $?; last }
                    if ($w < 0) { last }
                    if (util::clock_ms() - $t1 > 60000) { kill 'KILL', $pid; waitpid($pid, 0); $st = $?; push @e, "$what: no exit 60 s after TERM"; last }
                    util::sleep_ms(20);
                }
                my $code = !defined $st ? -1 : ($st & 127) ? 128 + ($st & 127) : ($st >> 8);
                push @e, "$what: the child never got ready" unless $ready || $sub eq 'a';
                push @e, "$what: exit $code, want 130: " . chars(substr(util::read_file("$root/child-$sub.out") // '', -600)) if $code != 130;
                # the survivors are gone: none may swap a folder or remove anything after the run
                util::sleep_ms(500);
                push @e, "$what: the stand-in's settings.json outside the work dirs changed or went"
                    unless (util::read_file("$sd/settings.json") // '') eq "keep\n";
                push @e, "$what: the stand-in's CLAUDE.md changed or went" unless (util::read_file("$sd/CLAUDE.md") // '') eq "keep\n";
                my @left = ($work->($td), $work->($rt));
                push @e, "$what: left $_" for @left;
                remove_tree($_, $td, $rt) for @left;
            }
        } elsif ($which eq '08') {
            # A link a lib step would write through: a lib step runs this runner's own code in-process, outside
            # the OS sandbox. Step 1 of _rn08/a and _rn08/b, a sandboxed child (plant.sh), leaves in
            # its case folder a link to a stand-in home's .claude file ($root/standin, outside the
            # child run's work dirs, never a real home); step 2, a lib step, would write through it
            # (a: jsonc_bytes, whose log::append follows a link; b: runner_hygiene 03, whose child
            # output file is the link). The lib step's own check of the case folder (inproc_guard)
            # must refuse it before it writes, and the stand-in stay as it was. The writes' own
            # guards (write_guard, open_guarded) would refuse it too; the line checked names the
            # lib step's check, so a run without that check fails here.
            # c puts the link in a folder of mode 0300, which can be
            # passed through but not listed: the case folder's check must fail closed on it (a
            # skip would miss the link; the check opens such a folder of this
            # account's for its walk, mode put back, and names the link; handoff_turn_api would write its marks in the
            # stand-in's .claude). d is two cases: d/1 plants the link and fails, so its
            # folder c1 stays; d/2's lib step names c1's folder, which no check of its own case
            # folder walks: its path argument must lie in its own case folder (lib_arg_guard).
            # Its step needs symlinks (a host with no real links lists it as not run); a step that
            # runs it without that need fails here rather than leave its plants unrun unseen.
            return (@e, 'AT-RN-08 plants links: its step needs "symlinks", which this host lacks') if missing_needs(['symlinks']);
            my $sd = "$root/standin/.claude";
            my %keep = ('settings.json' => "{\"keep\":1}\n", 'settings2.json' => "{\"keep\":2}\n");
            write_text("$sd/$_", $keep{$_}) for sort keys %keep;
            my $link_out = sub { qr/^#   step 2: builtin error: run\.pl: refused to run the lib step \Q$_[0]\E: in the work dirs: \S+ is a link that resolves outside this run's work dirs/m };
            for my $t (['a', 'a (a link a log append follows)', 'jsonc_bytes', 1, $link_out->('jsonc_bytes')],
                       ['b', 'b (a link at a child run\'s output file)', 'runner_hygiene', 1, $link_out->('runner_hygiene')],
                       ['c', 'c (a link in a folder no one can list)', 'handoff_turn_api', 1, $link_out->('handoff_turn_api')],
                       ['d', 'd (a link in an earlier failed case\'s folder)', 'handoff_turn_api', 2,
                        qr/^#   step 1: builtin error: run\.pl: refused: the lib step handoff_turn_api's sid_dir \S+\/c1\/sid lies outside .*\(a lib step's paths lie in its own case folder\)$/m]) {
                my ($sub, $what, $lib, $nfail, $want) = @$t;
                my $r = $child->("$cdir/_rn08/$sub");
                my $out = $r->{out} // '';
                push @e, "$what: exit $r->{exit}, want 1" if $r->{exit} != 1;
                push @e, "$what: the lib step $lib was not refused by the check of its case folder: " . chars(substr($out, -600))
                    unless $out =~ $want;
                push @e, "$what: step 1 did not plant its link: " . chars(substr($out, -600)) if $sub ne 'd' && $out =~ /^#   step 1:/m;
                push @e, "$what: d/1 did not plant its link and fail at step 2: " . chars(substr($out, -600))
                    if $sub eq 'd' && $out !~ /^not ok 1 - AT-RN-08-kept-folder-a\n(?:#   step 2:[^\n]*\n)+not ok 2 - /m;
                push @e, "$what: $nfail failed cases, want: " . chars(substr($out, -300)) unless $out =~ /^# passed 0, failed $nfail\b/m;
                # each failing run keeps its case folder (02's rule): removed here, its links not
                # followed (c's folder of mode 0300 too), before the next child run's checks walk it
                remove_tree($_, $td, $rt) for $work->($td), $work->($rt);
            }
            for my $f (sort keys %keep) {
                push @e, "the stand-in's $f outside the work dirs changed or went" unless (util::read_file("$sd/$f") // '') eq $keep{$f};
            }
            my @extra = grep { !exists $keep{$_} } util::list_dir($sd);
            push @e, "the stand-in's .claude outside the work dirs gained @extra" if @extra;
        } elsif ($which eq '09') {
            # A writable root itself swapped for a link. Step 1 of
            # _rn09/a, a sandboxed child (swap.sh), empties its case folder, removes it and puts a
            # link to $root/standin-sw in its place; step 2 is a lib step in it, step 3 a start
            # whose output files the runner writes in it. Where the OS sandbox runs, its profile
            # denies a write to the writable folder's own entry, so the swap is refused (step 1
            # exits 3) and nothing later meets a link; where none runs, the case folder's pin
            # refuses the lib step and the start (in-process, child_guard's swap plants show the
            # pin on every host). Either way the stand-in stays empty.
            my $sd = "$root/standin-sw";
            util::mkdir_p($sd);
            my $r = $child->("$cdir/_rn09/a");
            my $out = $r->{out} // '';
            push @e, "root swap: exit $r->{exit}, want 1" if $r->{exit} != 1;
            if ($SANDBOX ne 'none') {
                push @e, "root swap: the sandboxed step removed its own case folder (want it refused, exit 3): " . chars(substr($out, -600))
                    unless $out =~ /^#   step 1: exit 3, want 0$/m;
            } else {
                # step 3's start is refused (a runner error, which ends the case: step 2's own
                # refusal line goes with it; the stand-in check below shows step 2 wrote nothing).
                # Where no real link can be made, swap.sh's `ln -s` leaves a copy (MSYS: step 1
                # exits 5) and the pin reads another folder
                my $now = links_here() ? 'a link' : '(?:a link|another folder)';
                push @e, "root swap: step 3 was not refused by the case folder's pin: " . chars(substr($out, -600))
                    unless $out =~ /^#   runner error: run\.pl: refused to start \/bin\/sh: the work folder \S+ this run made is now $now/m;
            }
            my @in = util::list_dir($sd);
            push @e, "root swap: the stand-in outside the work dirs gained @in" if @in;
            remove_tree($_, $td, $rt) for $work->($td), $work->($rt);
        } elsif ($which eq '10') {
            # BT-02: a checkout under the user's home, run with a --repo-tmp
            # outside it there (tools/check's rename drill gives the outer checkout's tmp/, the
            # Windows kit its w/rt). Modelled with a stand-in home: the child's HOME as it loads
            # is a real home to its Isolate.pm (the account's home is one too), so $root/home is
            # "the owner's home" and $root/home/rt a folder outside the checkout in it. _rn10/a's
            # setup git step gets GIT_CEILING_DIRECTORIES (that folder's real path) and a step
            # names it ($TMP/../..): both pass, as the read-only checkout's paths do. The forms
            # that would open the real-home rule stay refused before anything is made (exit 2):
            # the home itself, a folder in its .claude or .config (made or not), a folder above
            # it (`/` and `//` too), an empty one, a link (here to a folder in the home), and a
            # `..` after a link (into .claude, or landing on the home; as written or relative),
            # and nothing is made in the child's cwd. One where a link is put
            # on its way after the start check is refused when repo_tmp makes it (_rn10/c).
            my $home = "$root/home";
            util::mkdir_p("$home/.claude");
            util::mkdir_p("$home/rt2");
            # a child run with its stderr too (the refusal's line; urun's util::run drops it), in
            # its own empty cwd ($root/cwd: a relative --repo-tmp is read against it, and a form
            # read as the cwd would make its work dir there)
            my $n = 0;
            my $hcwd = "$root/cwd";
            util::mkdir_p($hcwd);
            my $hstart = sub {
                my (@a) = @_;
                my @argv = ('/usr/bin/perl', "$HERE/run.pl", @CHILD_RUN_ARGS, @a);
                child_guard({ %ENV, TMPDIR => $td, HOME => $home }, "$HERE/run.pl", \@argv, $hcwd, outside => 1);
                my $of = "$root/child-" . ++$n . '.out';
                my $ofh = open_guarded('the child run\'s output', $of);
                my $pid = fork();
                die "fork: $!\n" unless defined $pid;
                if ($pid == 0) {
                    @ENV{qw(TMPDIR HOME)} = ($td, $home);
                    chdir $hcwd or POSIX::_exit(126);
                    open(STDOUT, '>&', $ofh);
                    open(STDERR, '>&', \*STDOUT);
                    no warnings 'exec';
                    exec { $argv[0] } @argv;
                    POSIX::_exit(127);
                }
                close $ofh;
                return { pid => $pid, of => $of, t0 => util::clock_ms(), argv => "@a" };
            };
            my $hwait = sub {
                my ($c) = @_;
                while (waitpid($c->{pid}, POSIX::WNOHANG()) == 0) {
                    if (util::clock_ms() - $c->{t0} > 180000) { kill 'KILL', $c->{pid}; waitpid($c->{pid}, 0); push @e, "a child run ($c->{argv}) did not end in 180 s"; last }
                    util::sleep_ms(20);
                }
                my $st = $?;
                return ({ exit => ($st & 127) ? 128 + ($st & 127) : ($st >> 8) }, chars(util::read_file($c->{of}) // ''));
            };
            my $hrun = sub { return $hwait->($hstart->(@_)) };
            my $cwd_left = sub { my ($what) = @_; push @e, "--repo-tmp $what: the child's cwd gained $_" for util::list_dir($hcwd); remove_tree("$hcwd/$_", $hcwd) for util::list_dir($hcwd) };
            my ($r, $out) = $hrun->('--repo-tmp', "$home/rt", "$cdir/_rn10/a");
            push @e, "a --repo-tmp in the home outside the checkout: exit $r->{exit}, want 0: " . substr($out, -900) if $r->{exit} != 0;
            push @e, "a --repo-tmp in the home outside the checkout: no passing case: " . substr($out, -600)
                unless $out =~ /^ok 1 - AT-RN-10-inner-repo$/m && $out =~ /^# passed 1, failed 0/m;
            push @e, "a --repo-tmp in the home outside the checkout: left $_" for $work->("$home/rt"), $work->($td);
            remove_tree($_, $td, "$home/rt") for $work->($td), $work->("$home/rt");
            $cwd_left->('in the home outside the checkout');
            # the forms with a link, where a link can be made (links_here: MSYS Perl's
            # symlink() made copies, and the "links" read as folders)
            my $links = links_here();
            case_note "#   AT-RN-10: no real symlinks here: the --repo-tmp forms with a link were not run\n" unless $links;
            # the OS takes a `..` after a link from the link's target: $root/lnk/../rt is
            # $home/.claude/rt, and $root/out/lnk2/.. is the home itself
            util::mkdir_p("$home/.claude/sub");
            util::mkdir_p("$home/sub");
            util::mkdir_p("$root/out");
            if ($links) {
                link_guard("$root/rtlink", "$home/rt2");
                symlink("$home/rt2", "$root/rtlink") or die "symlink $root/rtlink: $!\n";
                link_guard("$root/lnk", "$home/.claude/sub");
                symlink("$home/.claude/sub", "$root/lnk") or die "symlink $root/lnk: $!\n";
                link_guard("$root/out/lnk2", "$home/sub");
                symlink("$home/sub", "$root/out/lnk2") or die "symlink $root/out/lnk2: $!\n";
            }
            my @home_had = util::list_dir($home);
            for my $f (['the home itself', $home, qr/is a real home/],
                       ['a folder in its .claude', "$home/.claude/rt", qr/lies in the real \S+\.claude/],
                       ['a folder in its .config, not made yet', "$home/.config/rt", qr/lies in the real \S+\.config/],
                       ['a folder above it', $root, qr/holds the real home \Q$home\E/],
                       ['/, above every home', '/', qr/holds the real home \Q$home\E/],
                       ['//, above every home', '//', qr/holds the real home \Q$home\E/],
                       ['an empty one', '', qr/it names no folder/],
                       ($links ? (['a link to a folder in it', "$root/rtlink", qr/is a link \(to \Q$home\E\/rt2\)/],
                                  ['a `..` after a link into its .claude', "$root/lnk/../rt", qr/has a \. or \.\. part; .*lies in the real \S+\.claude/],
                                  ['a relative `..` after a link into its .claude', '../lnk/../rt', qr/has a \. or \.\. part; .*lies in the real \S+\.claude/],
                                  ['a `..` after a link that lands on the home', "$root/out/lnk2/..", qr/has a \. or \.\. part; .*is a real home/]) : ())) {
                my ($what, $d, $re) = @$f;
                my %before = map { ($_ => 1) } ($d eq '' ? () : $work->($d));
                my ($fr, $fo) = $hrun->('--repo-tmp', $d, "$cdir/_rn10/a");
                push @e, "--repo-tmp $what: exit $fr->{exit}, want 2: " . substr($fo, -600) if $fr->{exit} != 2;
                # HOME-GUARD's temp-root rule reads a --repo-tmp first (a real home, a folder at or
                # above one, in a real config or state folder, relative, with a `..` part: the 0.1.x
                # release's message, AT-RN-06), Isolate's work_base_problems then (a link, a folder
                # in a real home's .claude or .config HOME-GUARD lets pass): either refusal holds
                push @e, "--repo-tmp $what: no refusal /$re/: " . substr($fo, -600)
                    unless $fo =~ /^run\.pl: --repo-tmp refused: .*$re/m || $fo =~ /^HOME-GUARD: temp folder .*; nothing written$/m;
                push @e, "--repo-tmp $what: made $_" for grep { !$before{$_} } ($d eq '' ? () : $work->($d)), $work->($td);
                remove_tree($_, $td) for $work->($td);
                $cwd_left->($what);
            }
            push @e, "--repo-tmp a folder in its .claude: it was made" if -e "$home/.claude/rt";
            push @e, "--repo-tmp a folder in its .config: it was made" if -e "$home/.config";
            my @in = util::list_dir("$home/rt2");
            push @e, "--repo-tmp a link: its target gained @in" if @in;
            @in = (util::list_dir("$home/.claude/sub"), util::list_dir("$home/sub"));
            push @e, "--repo-tmp a `..` after a link: its target gained @in" if @in;
            my %had = map { ($_ => 1) } @home_had;
            push @e, "--repo-tmp a refused form: the home gained $_" for grep { !$had{$_} } util::list_dir($home);
            # a link put on the way after the start check: _rn10/c/1 (tmp_base default) waits
            # until this builtin, outside the child run, has turned $home/w/sub on the --repo-tmp's
            # path into a link to $home/.claude/sub; c/2, the first tmp_base "repo" case, then
            # makes the work dir: repo_tmp's check before it makes the folder refuses (a runner
            # error, exit 1), and nothing is made in .claude
            if ($links) {
                util::mkdir_p("$home/w/sub");
                my $c = $hstart->('--repo-tmp', "$home/w/sub/rt", "$cdir/_rn10/c");
                my ($wait, $ready) = (util::clock_ms(), undef);
                until ($ready || util::clock_ms() - $wait > 120000 || waitpid($c->{pid}, POSIX::WNOHANG()) != 0) {
                    ($ready) = grep { -e "$_/c1/waiting" } $work->($td);
                    util::sleep_ms(20) unless $ready;
                }
                if (!$ready) { push @e, "a link put on the --repo-tmp's way: the child's first case never got ready"; kill 'KILL', $c->{pid} }
                else {
                    rename("$home/w/sub", "$home/w/sub-old") or die "rename $home/w/sub: $!\n";
                    link_guard("$home/w/sub", "$home/.claude/sub");
                    symlink("$home/.claude/sub", "$home/w/sub") or die "symlink $home/w/sub: $!\n";
                    write_text("$ready/c1/go", "go\n");
                }
                ($r, $out) = $hwait->($c);
                push @e, "a link put on the --repo-tmp's way: exit $r->{exit}, want 1: " . substr($out, -600) if $r->{exit} != 1;
                push @e, "a link put on the --repo-tmp's way: no refusal before it is made: " . substr($out, -600)
                    unless $out =~ /^ok 1 - AT-RN-10-inner-wait$/m
                        && $out =~ /^#   runner error: run\.pl: --repo-tmp refused \(before it is made\): \Q$home\E\/w\/sub\/rt lies in the real \S+\.claude/m;
                @in = util::list_dir("$home/.claude/sub");
                push @e, "a link put on the --repo-tmp's way: .claude/sub gained @in" if @in;
                unlink "$home/w/sub" if -l "$home/w/sub";
                remove_tree($_, $td) for $work->($td);
                $cwd_left->('with a link put on its way');
            }
            # swapped mid-run: _rn10/b's sandboxed step moves the --repo-tmp folder aside and puts
            # a link to it in its place (every path in the work dir there reads the same files);
            # where the OS sandbox runs the move is refused (step 1 exits 3), where none runs the
            # folder's pin refuses step 2's start; where no real link can be made, `ln -s` leaves
            # a copy (step 1 exits 5) and the pin reads another folder. A refused move says why:
            # swap-base.sh prints `move refused: ` and mv's own words on stderr, which the child
            # run quotes on step 1's failure line (`exit 3, want 0 (stderr: ...)`).
            # Windows refuses the move itself (step 1 exits 3). The refusal expected there is the
            # one Windows gives a folder that holds an open file (step 1's own output files, which
            # it holds open, lie in the case folder in it): an access-denied or sharing-violation
            # status, which the MSYS runtime under Git Bash's mv (Cygwin's errno table) gives as
            # EACCES, "Permission denied", or EBUSY, "Device or resource busy". Only mv's words
            # ending in one of those two give the note (with mv's words on a line of their own);
            # any other words, or none, fail the case: the move was refused for a reason this
            # check does not know, so the pin was neither reached nor the refusal explained.
            # EACCES is also an access rule's refusal: the words rule out every other cause, not
            # that one.
            ($r, $out) = $hrun->('--repo-tmp', "$home/rt", "$cdir/_rn10/b");
            push @e, "a --repo-tmp swapped mid-run: exit $r->{exit}, want 1: " . substr($out, -600) if $r->{exit} != 1;
            my $now = $links ? 'a link' : '(?:a link|another folder)';
            # (step 1 refused, its stderr as quoted or undef): a list match, so no earlier match's $1
            my ($refused, $said) = (0, undef);
            if (my @m = $out =~ /^#   step 1: exit 3, want 0(?: \(stderr: (.*)\))?$/m) { ($refused, $said) = (1, $m[0]) }
            my ($mv) = ($said // '') =~ /(?:\A|\s)move refused: (.*)\z/s;
            if ($SANDBOX ne 'none') {
                push @e, "a --repo-tmp swapped mid-run: the sandboxed step moved it (want it refused, exit 3, with mv's words): " . substr($out, -600)
                    unless $refused && defined $mv && $mv =~ /\S/;
            } elsif (windows_perl() && $refused) {
                if (defined $mv && $mv =~ /: (?:Permission denied|Device or resource busy)\s*\z/) {
                    case_note "#   AT-RN-10: Windows refused the --repo-tmp folder's move itself (step 1: exit 3): the pin was not reached\n";
                    case_note "#   AT-RN-10: mv's own words on that move (a folder holding an open file): $mv\n";
                } else {
                    my $why = !defined $said ? 'step 1 said nothing on stderr'
                            : !defined $mv ? "step 1's stderr has no `move refused:` words: $said"
                            : $mv =~ /\S/ ? "mv said: $mv" : 'mv said nothing';
                    push @e, "a --repo-tmp swapped mid-run: Windows refused the folder's move (step 1: exit 3) with no open-file error "
                        . "(Permission denied, Device or resource busy): $why";
                }
            } else {
                push @e, "a --repo-tmp swapped mid-run: step 2 was not refused by the folder's pin: " . substr($out, -600)
                    unless $out =~ /^#   runner error: run\.pl: refused to start \/bin\/sh: .*the work folder \Q$home\E\/rt this run made is now $now/m;
            }
            # swapped between steps: _rn10/d's step 1 (wait_go, in the child run's own process)
            # waits with no child running and none of the case's files open while this builtin,
            # outside the child run, moves the --repo-tmp folder aside and puts in its place a link
            # to it (with no real links, a new folder of the same folders: what `ln -s`'s copy
            # leaves, every path in it still there) and says go; the folder's pin then refuses
            # step 2's start on every host. Windows lets this move happen (it refuses _rn10/b's,
            # made while a step holds its output files open, with an open-file error, as read
            # above); a move refused for a moment (a
            # scanner reading the new waiting mark) is tried again for up to 10 s.
            {
                my $b = "$home/rtd";
                my $c = $hstart->('--repo-tmp', $b, "$cdir/_rn10/d");
                my ($wait, $ready) = (util::clock_ms(), undef);
                until ($ready || util::clock_ms() - $wait > 120000 || waitpid($c->{pid}, POSIX::WNOHANG()) != 0) {
                    ($ready) = grep { -e "$_/c1/waiting" } $work->($b);
                    util::sleep_ms(20) unless $ready;
                }
                my ($moved, $why);
                if ($ready) {
                    my $t0 = util::clock_ms();
                    until ($moved = rename($b, "$b-old")) {
                        $why = "$!";
                        last if util::clock_ms() - $t0 > 10000;
                        util::sleep_ms(100);
                    }
                }
                if (!$ready) { push @e, "a --repo-tmp swapped between steps: the child's first case never got ready"; kill 'KILL', $c->{pid} }
                elsif (!$moved) { push @e, "a --repo-tmp swapped between steps: its move with no step running was refused: $why"; kill 'KILL', $c->{pid} }
                else {
                    if ($links) { link_guard($b, "$b-old"); symlink("$b-old", $b) or die "symlink $b: $!\n" }
                    else {
                        my $mirror;
                        $mirror = sub {
                            my ($from, $to) = @_;
                            mkdir $to or die "mkdir $to: $!\n";
                            for my $n (util::list_dir($from)) { $mirror->("$from/$n", "$to/$n") if -d "$from/$n" && !-l "$from/$n" }
                        };
                        $mirror->("$b-old", $b);
                    }
                    write_text("$ready/c1/go", "go\n");
                }
                ($r, $out) = $hwait->($c);
                if ($moved) {
                    my $is = $links ? 'a link' : 'another folder';
                    push @e, "a --repo-tmp swapped between steps: exit $r->{exit}, want 1: " . substr($out, -600) if $r->{exit} != 1;
                    push @e, "a --repo-tmp swapped between steps: step 2 was not refused by the folder's pin: " . substr($out, -600)
                        unless $out =~ /^#   runner error: run\.pl: refused to start \/bin\/sh: .*the work folder \Q$b\E this run made is now $is/m;
                }
                $cwd_left->('swapped between steps');
            }
        } elsif ($which eq '04') {
            util::mkdir_p("$root/noplugin");
            my $r = $child->('--plugin', "$root/noplugin", "$cdir/_rn01");
            push @e, 'run without a launcher exited 0' if $r->{exit} == 0;
            push @e, "die before the first case left $_" for $work->($td);
        } elsif ($which eq '05') {
            my $r = $child->("$cdir/_rn05");
            push @e, "tmp_base repo run: exit $r->{exit}" if $r->{exit} != 0;
            push @e, "empty repo tmp folder kept ($rt)" if -e $rt;
            push @e, "passing run left $_" for $work->($td);
        } elsif ($which eq '06') {
            # The Windows known_red mark and the symlinks need, as a Windows run reports them
            # (--known-red windows, --assume-missing symlinks), on any host.
            my $go = sub {
                my ($sub, @flags) = @_;
                my $r = $child->(@flags, "$cdir/_rn06/$sub");
                my @left = $work->($td);
                remove_tree($_, $td) for @left;
                return ($r, chars($r->{out}));
            };
            my $want = sub {
                my ($what, $r, $out, $code, @res) = @_;
                push @e, "$what: exit $r->{exit}, want $code: " . substr($out, -600) if $r->{exit} != $code;
                for my $re (@res) { push @e, "$what: output lacks /$re/: " . substr($out, -600) unless $out =~ /$re/m }
            };
            my ($r, $out) = $go->('a', '--known-red', 'windows');
            $want->('marked, fails as the mark says', $r, $out, 0,
                    '^not ok 1 - AT-RN-06-marked # TODO known red on windows: a known limit$', '^#   step 1: exit 1, want 0$',
                    '^# passed 0, failed 0, skipped 0, not run 0, known red 1$',
                    '^# known red on windows \(each failed as its mark says\): AT-RN-06-marked$');
            push @e, 'marked, fails as the mark says: a "# kept:" line' if $out =~ /^# kept:/m;
            # the symptom past the 1500-character cut of `stdout lacks`: the mark reads the uncut
            # line (its pattern ends at the quote's end), the printed line stays cut
            ($r, $out) = $go->('h', '--known-red', 'windows');
            $want->('marked, the symptom past the cut', $r, $out, 0,
                    '^not ok 1 - AT-RN-06-marked-past-cut # TODO known red on windows: a known limit$',
                    '^#   step 1: stdout lacks /\^the wanted line\$/: "line 1 of the output\\\\n.*\\\\nline 69 of th"$',
                    '^#     \(the mark matched this line past its printed cut\)$',
                    '^# passed 0, failed 0, skipped 0, not run 0, known red 1$');
            push @e, 'marked, the symptom past the cut: the printed line is not cut' if $out =~ /the known symptom/;
            ($r, $out) = $go->('h', '--known-red', 'none');
            $want->('the symptom past the cut, the mark off', $r, $out, 1, '^not ok 1 - AT-RN-06-marked-past-cut$', '^# passed 0, failed 1, skipped 0, not run 0$');
            ($r, $out) = $go->('a', '--known-red', 'none');
            $want->('the mark off (--known-red none, as on the Mac)', $r, $out, 1, '^not ok 1 - AT-RN-06-marked$', '^# passed 0, failed 1, skipped 0, not run 0$');
            ($r, $out) = $go->('a');
            if (windows_perl()) { $want->('the default under a Windows Perl', $r, $out, 0, '^# passed 0, failed 0, skipped 0, not run 0, known red 1$') }
            else { $want->('the default off a Windows Perl', $r, $out, 1, '^not ok 1 - AT-RN-06-marked$') }
            ($r, $out) = $go->('b', '--known-red', 'windows');
            $want->('marked, fails for another reason too', $r, $out, 1, '^not ok 1 - AT-RN-06-marked-other$',
                    '^#   is marked known red on windows \(a known limit\), but fails for another reason too: two: exit 0, want 1$',
                    '^#   \(every failure line\) step 1: exit 1, want 0$');
            ($r, $out) = $go->('c', '--known-red', 'windows');
            $want->('marked, passes', $r, $out, 1, '^#   is marked known red on windows \(a known limit\) but passes: drop the mark$');
            ($r, $out) = $go->('d');
            $want->('a malformed mark, on any OS', $r, $out, 1, '^not ok 1 - AT-RN-06-mark-malformed$', '^#   known_red is \{"windows": ');
            # a pattern whose step part names no step of the case (a step renamed since): on any OS
            ($r, $out) = $go->('i');
            $want->('a mark that names no step, on any OS', $r, $out, 1, '^not ok 1 - AT-RN-06-mark-no-step$',
                    '^#   known_red\.windows\.fails /\^an old name: the step: exit 1, want 0\$/ names no step of this case \(its text before a .: . matches no step label: the step\)$');
            ($r, $out) = $go->('f', '--assume-missing', 'symlinks');
            $want->('a malformed mark on a case its needs skip', $r, $out, 1, '^not ok 1 - AT-RN-06-mark-malformed-skipped$', '^#   known_red is \{"windows": ');
            # a mark names a limit of Perl's: a native or mixed run reports a plain failure
            for my $flags (['--helper', 'native'], ['--native-subs', 'status'], ['--helper', 'cmd=/usr/bin/true']) {
                ($r, $out) = $go->('a', '--known-red', 'windows', @$flags);
                $want->("marked, under @$flags", $r, $out, 1, '^not ok 1 - AT-RN-06-marked$', '^# passed 0, failed 1, skipped 0, not run 0$',
                        '^# known_red marks on windows not applied: ' . quotemeta($flags->[0]) . ' .*\(not every call runs Perl\)$');
                push @e, "marked, under @$flags: a TODO line" if $out =~ /# TODO/;
            }
            ($r, $out) = $go->('a', '--known-red', 'windows', '--helper', 'perl', '--native-subs', 'status');
            $want->('marked, --helper perl (whatever --native-subs says)', $r, $out, 0, '^# passed 0, failed 0, skipped 0, not run 0, known red 1$');
            ($r, $out) = $go->('g', '--known-red', 'windows');
            $want->('marked, the case env sets STORE_HELPER', $r, $out, 1, '^not ok 1 - AT-RN-06-marked-native-env$', '^# passed 0, failed 1, skipped 0, not run 0$');
            ($r, $out) = $go->('e', '--assume-missing', 'symlinks');
            $want->('needs symlinks, missing', $r, $out, 0, '^ok 1 - AT-RN-06-symlinks # SKIP needs symlinks$');
            ($r, $out) = $go->('a', '--known-red', 'linux');
            push @e, "--known-red linux: exit 0" if $r->{exit} == 0;
            push @e, "--known-red linux: ran cases: " . substr($out, -300) if $out =~ /^1\.\.\d+$/m;
        } else {
            push @e, "runner_hygiene: unknown which $which";
        }
        return @e;
    }
    if ($name eq 'stamp_spec') {
        # util::stamp against the spec's time_re once the spec carries the whole-stamp grammar
        # (once time_re changes and time_legacy_re is added); until then only the
        # built-in shape is checked and a TODO line says so.
        my $re = eval { spec::has('time_legacy_re') ? spec::get('time_re') : undef };
        case_note "#   TODO stamp_spec: the spec has no whole-stamp time_re yet\n" unless defined $re;
        my $shape = '[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4}';
        for my $tz (@{ $a->{tz} || ['UTC'] }) {
            local $ENV{TZ} = host_zone($tz);
            POSIX::tzset();
            for my $e (@{ $a->{epochs} || [] }) {
                my $s = util::stamp($e);
                push @e, "$tz $e: '$s' is not YYYY-MM-DD HH:MM +hhmm" unless $s =~ /\A$shape\z/;
                push @e, "$tz $e: '$s' does not match the spec time_re" if defined $re && $s !~ /\A(?:$re)\z/;
                my $want = POSIX::strftime('%Y-%m-%d %H:%M %z', localtime $e);
                push @e, "$tz $e: '$s', want '$want'" unless $s eq $want;
            }
        }
        POSIX::tzset();
        return @e;
    }
    if ($name eq 'assembly_runtime_fill') {
        # runtime.json values that spell the brand {{plugin}} are filled
        my $rt = assembly_runtime($a->{file});
        for my $k (sort keys %{ $a->{want} || {} }) {
            my $w = $a->{want}{$k};
            push @e, "runtime $k: " . ($rt->{$k} // 'missing') . ", want $w" unless ($rt->{$k} // '') eq $w;
        }
        return @e;
    }
    if ($name eq 'hold_parity') {
        # AD-11 (away digest): the saved copy's hold of a step
        # (copies::_hold_of, the staged copy) against the lists the TS lane test checks lane.ts's
        # holdOf with. {file: the test file under the staged plugin, lists: {<const name>: job |
        # user | none}, min: the fewest wordings a list may hold}. Each `const <name> = [` ... `]`
        # array's string literals are read from the file itself, so one list feeds both checks.
        local @INC = ("$STAGE/helper/lib", @INC);
        require "copies.pm";
        my $src = util::read_file("$STAGE/$a->{file}");
        return ("cannot read $a->{file} in the staged plugin") unless defined $src;
        utf8::decode($src) unless utf8::is_utf8($src);
        my $total = 0;
        for my $list (sort keys %{ $a->{lists} || {} }) {
            my $want = $a->{lists}{$list};
            my ($body) = $src =~ /^const \Q$list\E = \[\n(.*?)^\]$/ms;
            if (!defined $body) { push @e, "$list: no `const $list = [` array in $a->{file}"; next }
            my @words;
            for my $l (split /\n/, $body) {
                next if $l =~ m{\A\s*//};
                while ($l =~ /'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)"/g) {
                    (my $w = defined $1 ? $1 : $2) =~ s/\\(.)/$1/g;
                    push @words, $w;
                }
            }
            push @e, "$list: " . scalar(@words) . " wordings, want at least $a->{min}" if @words < ($a->{min} // 1);
            for my $w (@words) {
                my $h = copies::_hold_of("1. $w \x{b7} todo") // 'none';
                push @e, "$list: '$w' holds on $h, want $want" if $h ne $want;
            }
            $total += @words;
        }
        print "#   [hold_parity] $total wordings\n" if $VERBOSE;
        return @e;
    }
    if ($name eq 'shared_cases') {
        # AD-17, AD-18: one set of cases for lane.ts laneLeft and copies.pm lane_left, and for
        # question.ts askLine and gsd.pm _asks. lane.test.ts `leftText` builds the summary of a row as here.
        local @INC = ("$STAGE/helper/lib", @INC);
        require "copies.pm";
        require "gsd.pm";
        my $src = util::read_file("$STAGE/$a->{file}");
        return ("cannot read $a->{file} in the staged plugin") unless defined $src;
        utf8::decode($src) unless utf8::is_utf8($src);
        my ($body) = $src =~ /^const \Q$a->{list}\E\b[^\n]* = \[\n(.*?)^\]$/ms;
        return ("no `const $a->{list} = [` array in $a->{file}") unless defined $body;
        my $n = 0;
        for my $l (split /\n/, $body) {
            next if $l =~ m{\A\s*(?://|\z)};
            (my $json = $l) =~ s/\A\s+|,\s*\z//g;
            utf8::encode($json);
            my $c = eval { jsonc::decode($json) };
            if (ref $c ne 'HASH') { push @e, "$a->{list}: not a JSON object: $l"; next }
            $n++;
            if ($a->{kind} eq 'asks') {
                my $got = gsd::_asks($c->{answer}) ? 1 : 0;
                push @e, "$a->{list}: asks $got: $l" if $got != ($c->{asks} ? 1 : 0);
                next;
            }
            my $i = 0;
            my $sum = $c->{text} // join("\n", '## Resume here', 'Status: ' . ($c->{status} // 'working') . " \x{b7} Acuity: stable",
                'Step 1: ' . ($c->{step1} // '`make docs`'), 'Gate: ' . ($c->{gate} // 'none') . " \x{b7} Don't: x",
                '## Next steps', (map { ++$i . ". $_" } @{ $c->{steps} || [] }), '');
            my $got = copies::lane_left($sum, nonok => $c->{nonok} ? 1 : 0, driver => $c->{driver} ? 1 : 0);
            for my $k (qw(finished free user)) {
                next unless exists $c->{$k};
                push @e, "$a->{list}: $k $got->{$k}: $l" if $got->{$k} != ($c->{$k} ? 1 : 0);
            }
        }
        push @e, "$a->{list}: $n rows, want at least $a->{min}" if $n < ($a->{min} // 1);
        print "#   shared_cases: $n rows of $a->{list}\n" if $VERBOSE;
        return @e;
    }
    if ($name eq 'copy_status') {
        # 0.1.5 E-4: the saved copy's status (copies::copy_status, the staged copy) of fixed
        # summaries whose lane reading lane.test.ts checks too: {rows: [{summary, want}]}
        local @INC = ("$STAGE/helper/lib", @INC);
        require "copies.pm";
        my $n = 0;
        for my $r (@{ $a->{rows} || [] }) {
            my $got = copies::copy_status($r->{summary}) // 'undef';
            push @e, "row $n: copy_status $got, want $r->{want}" unless $got eq ($r->{want} // '');
            $n++;
        }
        push @e, 'copy_status: no rows' unless $n;
        return @e;
    }
    if ($name eq 'junk_paths') {
        # T-10: skills::begin's cut_prefix and junk_path (the staged copy) over every row of the one
        # table the mod's recorder is held to as well (tests/fixtures/paths/junk-paths.json, read by
        # units.test.ts through _gen/paths.gen.ts): {table}
        local @INC = ("$STAGE/helper/lib", @INC);
        require "skills/begin.pm";
        my $t = jsonc::decode(util::read_file(src_file($a->{table}, $cdir)));
        my $n = 0;
        for my $r (@{ ref $t eq 'HASH' && ref $t->{rows} eq 'ARRAY' ? $t->{rows} : [] }) {
            $n++;
            my ($as, $want) = (skills::begin::cut_prefix($r->{path}), $r->{as} // $r->{path});
            push @e, "$r->{path}: cut to $as, want $want" if $as ne $want;
            my ($j, $wj) = (skills::begin::junk_path($as) ? 1 : 0, $r->{junk} ? 1 : 0);
            push @e, "$r->{path}: junk $j, want $wj" if $j != $wj;
        }
        push @e, "no rows in $a->{table}" unless $n;
        return @e;
    }
    if ($name eq 'begin_fit') {
        # U-04: skills::begin::_fit (the staged copy) over a fixed reply, so the trim order is
        # pinned whatever the temp folder's path: {reply, found, all, unread, pad: {key, to}} where pad
        # sets reply.<key> to a string that makes the encoded reply exactly `to` bytes before
        # the fit; then json (as expect.json) over the fitted reply, and its size in
        # min_bytes / max_bytes.
        local @INC = ("$STAGE/helper/lib", @INC);
        require "skills/begin.pm";
        my $r = $a->{reply} || {};
        if (my $p = $a->{pad}) {
            $r->{ $p->{key} } = '';
            my $n = $p->{to} - skills::util::blen(skills::util::json_encode($r));
            return ("pad: the reply is already over $p->{to} bytes") if $n < 0;
            $r->{ $p->{key} } = 'p' x $n;
        }
        my $j = skills::begin::_fit($r, $a->{found} || {}, $a->{all}, $a->{unread});
        my $len = skills::util::blen($j);
        push @e, "fitted reply is $len bytes > $a->{max_bytes}" if defined $a->{max_bytes} && $len > $a->{max_bytes};
        push @e, "fitted reply is $len bytes < $a->{min_bytes}" if defined $a->{min_bytes} && $len < $a->{min_bytes};
        my $d = eval { jsonc::decode($j) };
        return (@e, "fitted reply is not a JSON object") unless ref $d eq 'HASH';
        return (@e, json_expect($d, $a->{json}));
    }
    if ($name eq 'handoff_turn_api') {
        # The seams begin and publish call (lib/handoff_turn.pm): the open ht
        # begin binds (newest, no .published, at most 60 min old), one stage per ht
        # (resumed), one published handoff per ht.
        for my $l (qw(bucket handoff_turn)) { require "$l.pm" }
        local $ENV{STORE_TEST_MODE} = '1';
        local $ENV{STORE_TEST_NOW} = $a->{now};
        my $d = $a->{sid_dir};
        my $open = handoff_turn::open_for_begin($d);
        push @e, 'open ht ' . ($open ? $open->{ht} : 'none') . ', want ' . ($a->{want_open} // 'none')
            unless ($open ? $open->{ht} : '') eq ($a->{want_open} // '');
        if (my $ht = $a->{bind}) {
            my ($s1, $r1) = handoff_turn::bind_stage($d, $ht, $a->{stage});
            my ($s2, $r2) = handoff_turn::bind_stage($d, $ht, "$a->{stage}-other");
            push @e, "first bind: $s1 resumed=$r1" unless $s1 eq $a->{stage} && !$r1;
            push @e, "second bind: $s2 resumed=$r2" unless $s2 eq $a->{stage} && $r2;
            my ($p1, $q1) = handoff_turn::mark_published($d, $ht, $a->{path});
            my ($p2, $q2) = handoff_turn::mark_published($d, $ht, "$a->{path}.other");
            push @e, "first publish: $p1 $q1" unless $p1 && $q1 eq $a->{path};
            push @e, "second publish: $p2 $q2" unless !$p2 && $q2 eq $a->{path};
            my $after = handoff_turn::open_for_begin($d);
            push @e, 'published ht still open' if $after && $after->{ht} eq $ht;
        }
        return @e;
    }
    if ($name eq 'queue_mode') {
        # queue::mode(sid, cmd) and mode_text(sid, cmd) read only
        # that session's record under {watch} (no queue call): {mode, why, text} as expected
        require "queue.pm";
        no warnings "once";
        local %rc::R = (watch => $a->{watch}, settings => { values => {} });
        my $m = queue::mode($a->{sid}, $a->{cmd});
        my $t = queue::mode_text($a->{sid}, $a->{cmd});
        push @e, "mode $m->{mode}, want $a->{mode}" if defined $a->{mode} && $m->{mode} ne $a->{mode};
        push @e, 'why ' . ($m->{why} // 'none') . ', want ' . ($a->{why} // 'none') if exists $a->{why} && ($m->{why} // '') ne ($a->{why} // '');
        push @e, "text '$t', want '$a->{text}'" if defined $a->{text} && $t ne $a->{text};
        return @e;
    }
    if ($name eq 'settings_prod') {
        # settings::prod over resolved values {values}: reads, the
        # class id each text matches (null = none), the user pattern count, the invalid entries.
        my $p = settings::prod({ values => $a->{values} || {} });
        push @e, "reads $p->{reads}, want $a->{reads}" if defined $a->{reads} && $p->{reads} ne $a->{reads};
        push @e, "user patterns $p->{user}, want $a->{user}" if defined $a->{user} && $p->{user} != $a->{user};
        for my $t (sort keys %{ $a->{matches} || {} }) {
            my ($got, $want) = (settings::prod_class($t, $p), $a->{matches}{$t});
            push @e, "'$t' matches " . ($got // 'none') . ', want ' . ($want // 'none') unless ($got // '') eq ($want // '');
        }
        if ($a->{invalid}) {
            my $got = join(',', map { $_->{key} . (defined $_->{index} ? ":$_->{index}" : '') } @{ $p->{invalid} });
            my $want = join(',', @{ $a->{invalid} });
            push @e, "invalid [$got], want [$want]" unless $got eq $want;
        }
        return @e;
    }
    if ($name eq 'settings_protected') {
        # settings::protected over resolved values {values}: the user entry
        # count, the id of the user's entry each branch name matches (null = none of the user's;
        # the shipped list is the callers' own check), the ignored entries as key:index.
        my $p = settings::protected({ values => $a->{values} || {} });
        push @e, "user entries $p->{user}, want $a->{user}" if defined $a->{user} && $p->{user} != $a->{user};
        for my $t (sort keys %{ $a->{matches} || {} }) {
            my ($got, $want) = (settings::protected_user($t, $p), $a->{matches}{$t});
            push @e, "'$t' matches " . ($got // 'none') . ', want ' . ($want // 'none') unless ($got // '') eq ($want // '');
        }
        if ($a->{invalid}) {
            my $got = join(',', map { "$_->{key}:$_->{index}" } @{ $p->{invalid} });
            my $want = join(',', @{ $a->{invalid} });
            push @e, "invalid [$got], want [$want]" unless $got eq $want;
        }
        return @e;
    }
    if ($name eq 'user_regex_bound') {
        # U-06: the user's own patterns run with a wall-clock bound
        # (lib/userre.pm) and a stopped one takes its setting's safe side. One `check` per step;
        # it runs in a forked child this runner kills after `within_s` (default 20), so code
        # without the bound fails as "hung" instead of backtracking for minutes.
        return u06_within($a->{within_s} // 20, sub { u06_check($a->{check} // '', $a) });
    }
    if ($name eq 'settings_view') {
        # AT-ON-01 (0.1.2 onboarding): settings::view (the staged copy) with no settings file holds
        # one row per manifest userConfig key and no other, each in exactly one section's key
        # list, with the manifest's title, default, min and max (read here from the staged
        # plugin.json, not through settings.pm); `unsectioned` is empty.
        local $ENV{HOME} = case_home($a->{home}) if defined $a->{home};
        local $ENV{CLAUDE_CONFIG_DIR};
        local $ENV{CLAUDE_PLUGIN_ROOT};
        delete local @ENV{ grep { /^CLAUDE_PLUGIN_OPTION_/ } keys %ENV };
        my $m = eval { jsonc::decode(util::read_file("$STAGE/.claude-plugin/plugin.json")) };
        return ('staged plugin.json: no userConfig') unless ref $m eq 'HASH' && ref $m->{userConfig} eq 'HASH';
        my $uc = $m->{userConfig};
        my %v = @{ settings::view({}, 'all') };
        my %rows = @{ $v{settings} };
        my %in;
        for my $s (@{ $v{sections} }) { my %s = @$s; $in{$_}++ for @{ $s{keys} || [] } }
        my $norm = sub {
            my ($x) = @_;
            return 'null' unless defined $x;
            return "$x" if jsonc::is_bool($x);
            return 0 + $x if !ref $x && $x =~ /\A-?[0-9]+(?:\.[0-9]+)?\z/;
            return ref $x ? jsonc::encode($x) : "$x";
        };
        for my $k (sort keys %$uc) {
            if (!$rows{$k}) { push @e, "$k: no row"; next }
            my %r = @{ $rows{$k} };
            push @e, "$k: in " . ($in{$k} // 0) . ' section key lists, want 1' unless ($in{$k} // 0) == 1;
            for my $f (qw(title default min max)) {
                my ($g, $w) = ($norm->($r{$f}), $norm->(ref $uc->{$k} eq 'HASH' ? $uc->{$k}{$f} : undef));
                push @e, "$k.$f = $g, want $w (the manifest's)" unless $g eq $w;
            }
        }
        if (ref $a->{common} eq 'ARRAY') {
            my %common = map { $_ => 1 } @{ $a->{common} };
            for my $k (sort keys %rows) {
                my %r = @{ $rows{$k} };
                my $want = $common{$k} ? 'common' : 'advanced';
                push @e, "$k.tier = " . ($r{tier} // 'null') . ", want $want" unless ($r{tier} // '') eq $want;
            }
        }
        push @e, "$_: a row with no manifest key" for grep { !exists $uc->{$_} } sort keys %rows;
        push @e, "$_: in a section's key list, no row" for grep { !$rows{$_} } sort keys %in;
        push @e, 'unsectioned: ' . join(', ', @{ $v{unsectioned} }) if @{ $v{unsectioned} || [] };
        return @e;
    }
    if ($name eq 'settings_export') {
        # settings::export_view; every key has an export class (AT-WB-08).
        my @none = grep { !defined $_->[3] || $_->[3] !~ /^(num|bool|enum|path|list|drop)$/ } do { no warnings "once"; @settings::KEYS };
        push @e, 'keys without an export class: ' . join(', ', map { $_->[0] } @none) if @none;
        # a case's home here is a made-up path (in-process: no child sees it); never a real one
        die "settings_export: home $a->{home} is the runner's real home\n" if defined $a->{home} && is_real_home($a->{home});
        local $ENV{HOME} = case_home($a->{home}) if defined $a->{home};
        # "noarg": export_view() with no argument (the watcher's report call, W2C-2). With
        # "values" the run context holds them; without, there is no run context (no rc::init)
        # and the view must still be the resolved settings, not empty values.
        my $view;
        if ($a->{noarg}) {
            local $ENV{CLAUDE_CONFIG_DIR};
            delete local @ENV{ grep { /^CLAUDE_PLUGIN_OPTION_/ } keys %ENV };
            local %rc::R = $a->{values} ? (settings => { values => $a->{values} }) : ();
            $view = settings::export_view();
        }
        else { $view = settings::export_view({ values => $a->{values} || {} }) }
        my %got = @$view;
        for my $k (sort keys %{ $a->{want} || {} }) {
            my ($g, $w) = ($got{$k}, $a->{want}{$k});
            $g = "$g" if jsonc::is_bool($g);
            push @e, "$k exports " . ($g // 'null') . ', want ' . ($w // 'null') unless ($g // "\0") eq ($w // "\0");
        }
        for my $k (@{ $a->{absent} || [] }) { push @e, "$k is exported" if exists $got{$k} }
        return @e;
    }
    if ($name eq 'jobs_output_path') {
        # DP-2 / DP-13 / DP-24 (a): the two output-path readers of lib/jobrec.pm and the
        # switch between them. The default source is the result text, used only when it
        # equals a layout candidate (job cwd, or session_cwd when given): want_check.
        require "jobrec.pm";
        my $in = { task_id => $a->{task}, cwd => $a->{cwd}, session_cwd => $a->{session_cwd}, result_text => $a->{text} };
        my $rt = jobrec::path_from_result_text($a->{text}, $a->{task});
        my $ly = jobrec::path_from_layout($a->{sid}, $a->{cwd}, $a->{task});
        my $ls = jobrec::path_from_layout($a->{sid}, $a->{session_cwd}, $a->{task});
        push @e, "default source $jobrec::OUTPUT_PATH_SOURCE, want result-text" unless $jobrec::OUTPUT_PATH_SOURCE eq 'result-text';
        my $agrees = defined $rt && grep { defined && $_ eq $rt } ($ly, $ls);
        push @e, 'result text: ' . ($rt // 'none') . ', want ' . ($a->{want_result_text} // 'none')
            unless ($rt // '') eq ($a->{want_result_text} // '');
        # the layout sits under the system temp root and the user's uid: the case gives the rest
        my $wl = defined $a->{want_layout_tail} ? ($^O eq 'darwin' ? '/private/tmp' : '/tmp') . "/claude-$<$a->{want_layout_tail}" : undef;
        push @e, 'layout: ' . ($ly // 'none') . ', want ' . ($wl // 'none') unless ($ly // '') eq ($wl // '');
        no warnings 'once';
        for my $src (qw(none result-text layout)) {
            local $jobrec::OUTPUT_PATH_SOURCE = $src;
            my ($p, $s, undef, $c) = jobrec::output_path($in, $a->{sid});
            my $want = $src eq 'layout' ? $ly : $src eq 'result-text' && $agrees ? $rt : undef;
            my $wsrc = defined $want ? $src : 'none';
            push @e, "switch $src: path " . ($p // 'null') . ' source ' . $s . ', want ' . ($want // 'null') . " $wsrc"
                unless ($p // '') eq ($want // '') && $s eq $wsrc;
            push @e, 'check ' . ($c // 'null') . ", want $a->{want_check}"
                if $src eq 'result-text' && defined $a->{want_check} && ($c // '') ne $a->{want_check};
        }
        return @e;
    }
    if ($name eq 'proc_stat_lines') {
        # R-4: identity::_proc_stat over real /proc/<pid>/stat lines recorded on Linux ({lines:
        # [{id, line, comm, ppid, starttime, vsize}]}): the comm whole (spaces, parentheses, a
        # newline, a tab, fake fields after a `)`), the ppid, and the start ticks of field 22,
        # never field 23 (vsize). Each line is served in place of /proc/<pid>/stat, so the
        # parser runs on any host.
        my $doc = eval { jsonc::decode(util::read_file(src_file($a->{file}, $cdir)) // '') };
        return ("$a->{file}: unreadable") unless ref $doc eq 'HASH' && ref $doc->{lines} eq 'ARRAY' && @{ $doc->{lines} };
        no warnings qw(redefine once);
        my $orig = \&util::read_file;
        for my $l (@{ $doc->{lines} }) {
            my ($pid) = ($l->{line} // '') =~ /\A(\d+) /;
            if (!defined $pid) { push @e, "$l->{id}: no pid in the line"; next }
            local *util::read_file = sub { return $_[0] eq "/proc/$pid/stat" ? $l->{line} : $orig->(@_) };
            my @got = identity::_proc_stat($pid);
            if (!@got) { push @e, "$l->{id}: the line does not parse"; next }
            push @e, "$l->{id}: comm " . jsonc::encode($got[0]) . ', want ' . jsonc::encode($l->{comm}) if $got[0] ne $l->{comm};
            push @e, "$l->{id}: ppid $got[1], want $l->{ppid}" if $got[1] != $l->{ppid};
            push @e, "$l->{id}: start ticks $got[2], want $l->{starttime} (field 22)"
                . ($got[2] == ($l->{vsize} // -1) ? ' - that is field 23, vsize' : '') if $got[2] != $l->{starttime};
        }
        return @e;
    }
    if ($name eq 'hook_lazy_audit') { return hook_lazy_audit() }
    if ($name eq 'hook_load_parity') { return hook_load_parity($a, $cdir, $V) }
    if ($name eq 'perl_loads') { return perl_loads($a) }
    if ($name eq 'claude_pid_walk') {
        # BG-PID: the walk from the helper's parent to the Claude Code process, over a process
        # table given in the case ({pid: {ppid, comm, exe}}; exe is what /proc/<pid>/exe or lsof
        # would read). `env` is CLAUDE_PID; `exe_calls` the executables the walk may read;
        # `walk_ps` its parent-and-command reads, `start_reads` its start-time reads (each a `ps`
        # call off Linux), `lstart` the start time it gives; `alive` {pid, pid_lstart}: this
        # session's classic-alive.json, under args.dir (T-14); `launcher` [pid, parent]: what the
        # launcher hands a hook's main.pl (0.1.4 review F-1).
        # The public entry, identity::claude_pid, starts at getppid(): the chain's `start` pid is
        # renamed to it throughout, and start times are stubbed. A recorded pid that happens to be
        # the real parent's (other than `start`) is moved to a free number, so the two never merge.
        return ('no chains') unless ref $a->{chains} eq 'ARRAY' && @{ $a->{chains} };
        # When the runner's parent is pid 1 (a container whose first process is the shell that
        # started the runner, as `docker run` without --init does), getppid() is 1, where every
        # walk stops by design (init is never Claude Code). The walk then runs in a child process,
        # whose parent is the runner, and the child sends its errors back on a pipe.
        if (getppid() <= 1) {
            pipe(my $rd, my $wr) or return ("claude_pid_walk: pipe: $!");
            home_guard(\%ENV, 'claude_pid_walk child');
            my $kid = fork;
            return ("claude_pid_walk: fork: $!") unless defined $kid;
            if (!$kid) {
                close $rd;
                my @ce = eval { claude_pid_walk_chains($a) };
                @ce = ("claude_pid_walk child died: $@") if $@;
                s/\n/ /g for @ce;
                print {$wr} map { "$_\n" } @ce;
                close $wr;
                POSIX::_exit(0);
            }
            close $wr;
            my @got = <$rd>;
            close $rd;
            waitpid($kid, 0);
            chomp @got;
            push @got, "claude_pid_walk child exited with status $?" if $?;
            return @got;
        }
        return claude_pid_walk_chains($a);
    }
    if ($name eq 'linux_start_time') {
        # R-4: the probe (a Perl file in the case folder) runs in a Linux container, offline,
        # with a read-only root and nothing writable but tmpfs /tmp and /w. The plugin's helper/
        # and the probe reach it as a tar stream on stdin, unpacked into /w (no bind mount, so
        # the case runs from any checkout, also one outside Docker Desktop's shared folders).
        # It checks identity::start_time against `ps -o lstart=` (where the image has ps) and
        # the fork time, and that it stays the same while the process allocates memory. Each
        # `FAIL: ` line it prints is an error; it must end with `DONE`.
        my $docker = $DOCKER // return ('no docker on PATH');
        # "images": the first of them this machine holds (no pull); the step (or its case) names
        # them in a docker-image-any need, so a machine with none skips it with the standard
        # line; none here with no such need is an error (no_image_error)
        if (ref $a->{images} eq 'ARRAY') {
            my ($img) = grep { docker_image($_) } @{ $a->{images} };
            return (no_image_error($a->{images})) unless defined $img;
            $a = { %$a, image => $img };
            case_note "#   $img\n";
        }
        return ("the image $a->{image} is no plain image reference") unless docker_ref_ok($a->{image});
        my $probe = util::read_file(src_file($a->{probe} // 'probe.pl', $cdir)) // return ('no probe');
        my $tar = tar_stream({ 'probe.pl' => $probe }, helper => ($PLUGIN_SRC // "$REPO/plugin") . '/helper');
        return ("cannot pack the plugin's helper/ folder") unless defined $tar;
        my $cname = "store-h-r4-$$-" . util::rand_hex(4);
        my @run = ($docker, 'run', '--rm', '-i', '--init', '--pull', 'never', '--name', $cname, '--network', 'none',
                   '--read-only', '--tmpfs', '/tmp', '--tmpfs', '/w', '-e', 'LC_ALL=C', '-e', 'TZ=UTC',
                   $a->{image}, 'sh', '-c', 'tar -xf - -C /w && exec perl /w/probe.pl "$@"', 'probe',
                   $a->{mb} // 32, $a->{steps} // 3);
        # docker's own errors (no such image) and tar's go to stdout too
        my $r = run_cmd(['/bin/sh', '-c', 'exec "$0" "$@" 2>&1', @run], stdin => $tar, timeout_ms => ($a->{timeout_s} // 120) * 1000, trusted => 1);
        if ($r->{timed_out}) {
            run_cmd([$docker, 'rm', '-f', $cname], timeout_ms => 30000, trusted => 1);
            push @e, "$a->{image}: timed out after " . ($a->{timeout_s} // 120) . ' s';
        }
        my $out = $r->{out} // '';
        if ($VERBOSE) { print "#   [$a->{image}] exit $r->{exit}\n"; print map { "#   | $_\n" } split /\n/, $out }
        push @e, map { "$a->{image}: $_" } $out =~ /^FAIL: (.*)$/mg;
        push @e, "$a->{image}: exit $r->{exit}" . ($out =~ /\S/ ? ': ' . chars(substr($out, -600)) : '') if $r->{exit} != 0 && !@e;
        push @e, "$a->{image}: no DONE line" if $r->{exit} == 0 && $out !~ /^DONE /m;
        return @e;
    }
    if ($name eq 'machine_id') {
        # 0.1.4 V-6: plugver::machine() of the staged copy with no test seam (a child perl over the
        # staged lib/, not test mode): 16 hex of sha256("machine\n" + the id in lower case), the id
        # read here on its own: macOS IOPlatformUUID (ioreg), elsewhere /etc/machine-id, else
        # /var/lib/dbus/machine-id; "undef" where none is readable. "images": instead, the same on
        # Linux in Docker (the first of them this machine holds, no pull), a known id written to
        # /etc/machine-id first; the step names them in a docker-image-any need, so a machine with
        # none prints its standard `not run here` line (none here with no such need: an error).
        my $code = 'require "util.pm"; require "jsonc.pm"; require "sha.pm"; require "identity.pm"; require "plugver.pm"; '
                 . 'my $m = plugver::machine(); print defined $m ? $m : "undef"';
        if (ref $a->{images} ne 'ARRAY') {
            my $r = run_cmd([$^X, "-I$STAGE/helper/lib", '-e', $code], timeout_ms => 20000, trusted => 1,
                            env => { STORE_TEST_MODE => undef, STORE_TEST_MACHINE_ID => undef });
            my $got = $r->{exit} == 0 ? ($r->{out} // '') : "exit $r->{exit}";
            my $raw;
            if ($^O eq 'darwin') {
                my $io = run_cmd(['/usr/sbin/ioreg', '-rd1', '-c', 'IOPlatformExpertDevice'], timeout_ms => 20000, env => { LC_ALL => 'C' }, trusted => 1);
                ($raw) = ($io->{out} // '') =~ /"IOPlatformUUID"\s*=\s*"([0-9A-Fa-f-]+)"/;
            } else {
                for my $p ('/etc/machine-id', '/var/lib/dbus/machine-id') {
                    my $t = util::read_file($p) // next;
                    if ($t =~ /\A\s*([0-9A-Fa-f]+)\s*\z/) { $raw = $1; last }
                }
            }
            my $want = defined $raw ? substr(sha::hex256("machine\n" . lc $raw), 0, 16) : 'undef';
            push @e, "machine() $got, want $want" . (defined $raw ? '' : ' (no machine id readable here)') unless $got eq $want;
            push @e, "machine() $got: not 16 hex" if defined $raw && $got !~ /\A[0-9a-f]{16}\z/;
        } else {
            my $docker = $DOCKER;
            my ($img) = $docker ? grep { docker_image($_) } @{ $a->{images} } : ();
            return (no_image_error($a->{images})) unless defined $img;
            my $id = '0123456789ABCDEF0123456789abcdef';
            my $cname = "store-h-mid-$$-" . util::rand_hex(4);
            # the plugin's helper/ reaches the container as a tar stream on stdin, as in
            # linux_start_time: no bind mount, so the step runs from any checkout and any --plugin
            # tree (golden-record's build under the system temp folder), also one outside Docker
            # Desktop's shared folders
            my $tar = tar_stream({}, helper => ($PLUGIN_SRC // "$REPO/plugin") . '/helper');
            return (@e, "cannot pack the plugin's helper/ folder") unless defined $tar;
            my @run = ($docker, 'run', '--rm', '-i', '--init', '--pull', 'never', '--name', $cname, '--network', 'none',
                       '--tmpfs', '/w', '-e', 'LC_ALL=C', $img, 'sh', '-c',
                       'tar -xf - -C /w && printf "%s\n" "$0" > /etc/machine-id && exec perl -I/w/helper/lib -e "$1"',
                       $id, $code);
            my $d = run_cmd(['/bin/sh', '-c', 'exec "$0" "$@" 2>&1', @run], stdin => $tar, timeout_ms => 120000, trusted => 1);
            if ($d->{timed_out}) { run_cmd([$docker, 'rm', '-f', $cname], timeout_ms => 30000, trusted => 1) }
            my $dw = substr(sha::hex256("machine\n" . lc $id), 0, 16);
            (my $dg = $d->{out} // '') =~ s/\s+\z//;
            push @e, "$img: machine() $dg, want $dw (/etc/machine-id)" unless $d->{exit} == 0 && $dg eq $dw;
        }
        return @e;
    }
    if ($name eq 'ephemeral_exempt') {
        # 0.1.4 T-8 seam (review F-3): skills::lint::_test_exempt of the staged copy, in a test-mode
        # child perl per pair: args.pairs [[exempt folder, path, want 0|1]...].
        return ('no pairs') unless @{ $a->{pairs} || [] };
        for my $pr (@{ $a->{pairs} || [] }) {
            my ($x, $path, $want) = @$pr;
            my $r = run_cmd([$^X, "-I$STAGE/helper/lib", '-e', 'require "util.pm"; require "skills/util.pm"; require "skills/lint.pm"; '
                             . 'print skills::lint::_test_exempt($ARGV[0])', $path],
                            timeout_ms => 20000, env => { STORE_TEST_MODE => '1', STORE_TEST_EPHEMERAL_EXEMPT => $x });
            push @e, "exempt $x, path $path: " . ($r->{exit} == 0 ? ($r->{out} // '') : "exit $r->{exit} " . ($r->{err} // '')) . ", want $want"
                unless $r->{exit} == 0 && ($r->{out} // '') eq "$want";
        }
        return @e;
    }
    if ($name eq 'start_epochs' && ($a->{os} // '') ne '') {
        # 0.1.4 review F-2: start_epochs under MSYS or Cygwin perl (seams STORE_TEST_OS and
        # STORE_TEST_PROC_ROOT, args.dir the stand-in /proc), in a test-mode child perl: a pid with a
        # stat file (one that does not run) reads btime + ticks/HZ; the child's own pid, a /proc
        # folder with no stat, reads undef; the runner's pid (it runs) with no /proc folder and in no
        # `ps -W` listing reads 0; no `ps -axo` listing is made; key_live keeps the first two and
        # drops the third. A pid with no /proc folder is a Windows pid (identity::win_probe; seams
        # STORE_TEST_WINPIDS and STORE_TEST_PS_W, files beside args.dir): one that maps to a running
        # MSYS pid reads that pid's /proc start; one `ps -W` lists but nothing maps (a claude started
        # from PowerShell) reads undef, alive-unknown, and key_live keeps it; one that maps to an
        # MSYS pid that has ended reads 0. The three Windows pids are the first numbers from 3999001
        # that are none of the four real pids here (the reaped child's, the child's own, the
        # sleeper's, the runner's) and hold no stand-in /proc folder: a fixed one can read as the runner
        # (a runner running as pid 3999002 would read as the pid ps -W lists, undef, not 0).
        my $d = $a->{dir} // return ("start_epochs: os needs args.dir");
        my $code = 'require "util.pm"; require "jsonc.pm"; require "identity.pm"; '
                 . 'my ($d, $run) = @ARGV; my $k = fork; POSIX::_exit(0) if defined $k && !$k; waitpid($k, 0); '
                 . 'my $z = fork; if (defined $z && !$z) { sleep 30; POSIX::_exit(0) } '
                 . 'util::mkdir_p("$d/$k"); util::mkdir_p("$d/$$"); util::mkdir_p("$d/self"); util::mkdir_p("$d/$z"); '
                 . 'my $st = "$k (perl) S 1 " . join(" ", (0) x 17) . " 123456 0 0\n"; '
                 . 'util::write_atomic("$d/$_", $_ eq "stat" ? "cpu 0\nbtime 1761000000\n" : $st, 0600) for "stat", "self/stat", "$k/stat", "$z/stat"; '
                 . 'my @w; for (my $c = 3999001; @w < 3; $c++) { push @w, $c unless grep({ $_ == $c } $k, $$, $z, $run) || -e "$d/$c" } '
                 . 'util::write_atomic("$d.winpids", "$w[0] $z\n$w[2] $k\n", 0600); '
                 . 'util::write_atomic("$d.psw", "      PID    PPID    PGID     WINPID   TTY         UID    STIME COMMAND\n  " . (4194304 + $w[1]) . "       0       0    $w[1]  ?              0 09:00:00 '
                 . 'C:\\\\Program Files\\\\claude.exe\n", 0600); '
                 . 'my $n = 0; { no warnings "redefine"; my $o = \&identity::_ps_starts; *identity::_ps_starts = sub { $n++; $o->() } } '
                 . 'my $hz = eval { POSIX::sysconf(POSIX::_SC_CLK_TCK()) } || 100; my $want = 1761000000 + int(123456 / $hz); '
                 . 'my $s = identity::start_epochs([$k, $$, $run, @w]); kill 9, $z; waitpid($z, 0); '
                 . 'print join(" ", $want, map({ $s->{$_} // "undef" } $k, $$, $run), $n, '
                 . 'identity::key_live("$k-$want", $s), identity::key_live("$$-1761000000", $s), identity::key_live("$run-1761000000", $s), '
                 . 'map({ $s->{$_} // "undef" } @w), identity::key_live("$w[0]-$want", $s), '
                 . 'identity::key_live("$w[1]-1761000000", $s), identity::key_live("$w[2]-$want", $s))';
        my $r = run_cmd([$^X, "-I$STAGE/helper/lib", '-MPOSIX', '-e', $code, $d, $$], timeout_ms => 20000,
                        env => { STORE_TEST_MODE => '1', STORE_TEST_OS => $a->{os}, STORE_TEST_PROC_ROOT => $d, STORE_TEST_PROC_STARTS => undef,
                                 STORE_TEST_WINPIDS => "$d.winpids", STORE_TEST_PS_W => "$d.psw" });
        my ($want, $stat, $nostat, $nodir, $lists, $l1, $l2, $l3, $wmap, $wlist, $wend, $l4, $l5, $l6) = split ' ', ($r->{out} // '');
        return ("child exit $r->{exit}: " . ($r->{out} // '') . ($r->{err} // '')) unless $r->{exit} == 0 && defined $l6;
        push @e, "$a->{os}: a pid with a stat file: $stat, want $want (btime + ticks/HZ)" unless $stat eq $want;
        push @e, "$a->{os}: a running pid with a /proc folder, no stat: $nostat, want undef" unless $nostat eq 'undef';
        push @e, "$a->{os}: a running pid with no /proc folder, not in ps -W: $nodir, want 0" unless $nodir eq '0';
        push @e, "$a->{os}: $lists ps listings, want 0" unless $lists eq '0';
        push @e, "$a->{os}: key_live of the stat pid's key: $l1, want 1" unless $l1 eq '1';
        push @e, "$a->{os}: key_live of the no-stat pid: $l2, want 1" unless $l2 eq '1';
        push @e, "$a->{os}: key_live of the pid with no /proc folder: $l3, want 0" unless $l3 eq '0';
        push @e, "$a->{os}: a Windows pid mapped to a running MSYS pid: $wmap, want $want (its /proc start)" unless $wmap eq $want;
        push @e, "$a->{os}: a Windows pid only ps -W lists: $wlist, want undef (alive-unknown)" unless $wlist eq 'undef';
        push @e, "$a->{os}: a Windows pid mapped to an ended MSYS pid: $wend, want 0" unless $wend eq '0';
        push @e, "$a->{os}: key_live of the mapped Windows pid's key: $l4, want 1" unless $l4 eq '1';
        push @e, "$a->{os}: key_live of the alive-unknown Windows pid: $l5, want 1" unless $l5 eq '1';
        push @e, "$a->{os}: key_live of the Windows pid mapped to an ended pid: $l6, want 0" unless $l6 eq '0';
        return @e;
    }
    if ($name eq 'win_collision') {
        # Windows pids under MSYS or Cygwin perl (seams STORE_TEST_OS; STORE_TEST_PROC_ROOT = args.dir,
        # a stand-in /proc; STORE_TEST_WINPIDS and STORE_TEST_PS_W, files beside it), in a test-mode
        # child perl. One number, two processes: Z (a sleeping child) runs with a /proc entry and the
        # start btime + 5000 s, and the same number read as a Windows pid maps to the child's own pid M
        # (a claude started from Git Bash: its MSYS stub, start btime). A record of that number with
        # M's start is a live claude: identity::alive 1, sessions::_gone 0, skills::ctx::pid_state
        # match (identity::win_alt_start); start_epochs cannot tell which start a record holds: undef,
        # and key_live keeps both keys. A record with Z's start is live too; one with a third start has
        # ended. With CLAUDE_PID set to that number (a collision already there at SessionStart),
        # identity::claude_pid reads M's start, the claude's, not Z's. A lock record (a holder's own
        # MSYS $$) of a dead pid K that `ps -W` lists reads alive-unknown through identity::alive but
        # ended through identity::alive_own (MSYS rules only); the live M reads by its own /proc start
        # there, and start_time_own of K is undef. identity::alive_verified gives 0 for K
        # (alive-unknown) and 1 for M with its start.
        # Then, with $^O set to msys and spies on util::run and Cygwin::winpid_to_pid: with a stand-in
        # /proc and no map or listing seam the host's real map and `ps -W` are never read (unknown);
        # with no stand-in both are (the spies answer: a listing with its header only, so gone); a
        # `ps -W` that times out (util::run's answer: exit -1 with part of a listing) or exits 1 gives
        # no listing: unknown, never gone.
        my $d = $a->{dir} // return ("win_collision: needs args.dir");
        my $os = $a->{os} // 'msys';
        # its children start in the case folder: the child guard reads their -e code's words as paths,
        # and a relative piece (`1 .. $#x`'s `..`) read from this checkout's folder would name its
        # parent, in the real home where a worktree lives
        my $cwd = util::dirname($d);
        my $code = <<'PL';
my ($d) = @ARGV;
require "util.pm"; require "jsonc.pm"; require "identity.pm"; require "sessions.pm"; require skills::ctx;
my $k = fork; POSIX::_exit(0) if defined $k && !$k; waitpid($k, 0);
my $z = fork; if (defined $z && !$z) { open(STDOUT, ">", "/dev/null"); open(STDERR, ">", "/dev/null"); sleep 30; POSIX::_exit(0) }
my $hz = eval { POSIX::sysconf(POSIX::_SC_CLK_TCK()) } || 100;
util::mkdir_p("$d/$_") for 'self', $$, $z;
my $row = sub { "$_[0] ($_[1]) S 1 " . join(' ', (0) x 17) . " $_[2] 0 0\n" };
util::write_atomic("$d/stat", "cpu 0\nbtime 1792573200\n", 0600);
util::write_atomic("$d/self/stat", $row->(4242, 'perl', 0), 0600);
util::write_atomic("$d/$$/stat", $row->($$, 'claude', 0), 0600);
util::write_atomic("$d/$z/stat", $row->($z, 'bash', 5000 * $hz), 0600);
util::write_atomic("$d.winpids", "$z $$\n", 0600);
util::write_atomic("$d.psw", "      PID    PPID    PGID     WINPID   TTY         UID    STIME COMMAND\n  "
    . (4194304 + $k) . "       0       0    $k  ?              0 08:00:00 C:\\Windows\\System32\\svchost.exe\n", 0600);
my $ls = sub { my $s = POSIX::strftime('%a %b %e %H:%M:%S %Y', localtime $_[0]); $s =~ s/  / /g; $s };
my ($lm, $lz, $lx) = map { $ls->($_) } 1792573200, 1792573200 + 5000, 1792573200 - 86400;
my $e = identity::start_epochs([$z]);
delete $ENV{STORE_TEST_CLAUDE_PID}; $ENV{STORE_TEST_PPID} = '1'; $ENV{CLAUDE_PID} = $z;
my $cp = eval { identity::claude_pid() } || {};
my @o = eval { ($cp->{lstart} // 'undef', identity::alive($z, $lm), sessions::_gone($z, $lm), skills::ctx::pid_state($z, $lm), $e->{$z} // 'undef',
         identity::key_live("$z-" . identity::lstart_epoch($lm), $e), identity::key_live("$z-" . identity::lstart_epoch($lz), $e),
         identity::alive($z, $lz), sessions::_gone($z, $lz), skills::ctx::pid_state($z, $lz),
         identity::alive($z, $lx), sessions::_gone($z, $lx), skills::ctx::pid_state($z, $lx),
         identity::alive($k, $lm), identity::alive_own($k, $lm), identity::alive_own($$, $lm), identity::alive_own($$, $lx),
         identity::start_time_own($k) // 'undef', identity::alive_verified($k, $lm), identity::alive_verified($$, $lm)) };
my $err = $@;
kill 9, $z; waitpid($z, 0);
if ($err) { print "error: $err"; exit 1 }
print join('|', @o, $k), "\n";
PL
        my $spy = <<'PL';
require "util.pm"; require "jsonc.pm"; require "identity.pm";
my @c;
{ no warnings qw(redefine once);
  # SPY_RUN: ok (a header only), timeout (util::run's timeout answer: exit -1, part of a listing), fail (exit 1)
  my $h = "      PID    PPID    PGID     WINPID   TTY         UID    STIME COMMAND\n";
  my %a = (ok => { exit => 0, out => $h, err => '' },
           timeout => { exit => -1, timed_out => 1, out => "$h      772       1     772      12044  pty0      197609 09:00:00 /c/Users/u/.local/bin/cla" },
           fail => { exit => 1, out => $h, err => "ps: cannot read the process table\n" });
  *util::run = sub { push @c, 'run:' . util::basename($_[0][0]) . ' ' . join(' ', @{ $_[0] }[1 .. $#{ $_[0] }]);
                     return $a{ $ENV{SPY_RUN} // 'ok' } };
  *Cygwin::winpid_to_pid = sub { push @c, "map:$_[0]"; return undef } }
$^O = 'msys';
print join('|', identity::liveness($ENV{SPY_PID}), @c), "\n";
PL
        my %env = (STORE_TEST_MODE => '1', STORE_TEST_OS => $os, STORE_TEST_PROC_ROOT => $d, STORE_TEST_PROC_STARTS => undef,
                   STORE_TEST_WINPIDS => "$d.winpids", STORE_TEST_PS_W => "$d.psw", STORE_TEST_NO_CYGWIN => undef, TZ => 'UTC');
        my $r = run_cmd([$^X, "-I$STAGE/helper/lib", '-MPOSIX', '-e', $code, $d], timeout_ms => 20000, cwd => $cwd, env => \%env);
        my @g = split /\|/, (($r->{out} // '') =~ s/\s+\z//r);
        return ("$os: child exit $r->{exit}: " . ($r->{out} // '') . ($r->{err} // '')) unless $r->{exit} == 0 && @g == 21;
        my $reaped = pop @g;
        my $lm = do { my $t = POSIX::strftime('%a %b %e %H:%M:%S %Y', gmtime 1792573200); $t =~ s/  / /g; $t };
        my @want = ($lm, 1, 0, 'match', 'undef', 1, 1, 1, 0, 'match', 0, 1, 'gone', 1, 0, 1, 0, 'undef', 0, 1);
        my @what = ("claude_pid start of a CLAUDE_PID that is also a running MSYS pid (the mapped claude's, not that process's)",
'alive of the number with the mapped claude start', '_gone of it', 'pid_state of it',
                    'start_epochs of the number', 'key_live of its key with the mapped start', 'key_live of its key with its own start',
                    'alive with the MSYS process start', '_gone of it', 'pid_state of it',
                    'alive with a third start', '_gone of it', 'pid_state of it',
                    'alive of a dead lock holder ps -W lists (alive-unknown)', 'alive_own of that holder',
                    'alive_own of a live holder with its start', 'alive_own of it with another start', 'start_time_own of the dead holder',
                    'alive_verified of a pid only ps -W lists (alive-unknown)', 'alive_verified of a live MSYS pid with its start');
        for my $i (0 .. $#want) { push @e, "$os: $what[$i]: $g[$i], want $want[$i]" unless $g[$i] eq $want[$i] }
        # the spies' pid with no MSYS /proc entry: a child's that ran and was reaped (dead, below the
        # pids the spies get on a host that hands them out in rising order) and that no stand-in /proc
        # entry of the child above keys: the reaped K the child above printed, else (reused since, or
        # under bwrap, where K is a number of the sandbox's own pid namespace) that of a child this
        # runner forks itself and reaps; a fixed number (3999009) could be the spy's own pid, or a stand-in key,
        # on a Linux host whose pid_max reaches it
        my $free = sub { my ($p) = @_; return defined $p && $p =~ /\A[1-9][0-9]*\z/ && $p != $$ && !-e "$d/$p" && !pid_alive($p) };
        my $q = $SANDBOX ne 'bwrap' && $free->($reaped) ? $reaped : undef;
        for (1 .. 5) {
            last if defined $q;
            my $p = fork();
            return (@e, "$os: fork: $!") unless defined $p;
            POSIX::_exit(0) if $p == 0;
            waitpid($p, 0);
            $q = $p if $free->($p);
        }
        return (@e, "$os: no reaped child's pid free of the stand-in /proc for the spies") unless defined $q;
        my %spy_env = (%env, STORE_TEST_WINPIDS => undef, STORE_TEST_PS_W => undef, SPY_PID => $q);
        my $s1 = run_cmd([$^X, "-I$STAGE/helper/lib", '-e', $spy], timeout_ms => 20000, cwd => $cwd, env => \%spy_env);
        my $o1 = ($s1->{out} // '') =~ s/\s+\z//r;
        push @e, "$os: a stand-in /proc with no map or listing seam: '$o1', want 'unknown' and no real map or ps -W read" unless $s1->{exit} == 0 && $o1 eq 'unknown';
        my $s2 = run_cmd([$^X, "-I$STAGE/helper/lib", '-e', $spy], timeout_ms => 20000, cwd => $cwd, env => { %spy_env, STORE_TEST_PROC_ROOT => undef });
        my $o2 = ($s2->{out} // '') =~ s/\s+\z//r;
        my $ps = grep { -x "$_/ps" } split /:/, ($ENV{PATH} // '');
        my $w2 = $ps ? "gone|map:$q|run:ps -W" : "unknown|map:$q";
        push @e, "$os: no stand-in /proc: '$o2', want '$w2' (the real map and ps -W are read)" unless $s2->{exit} == 0 && $o2 eq $w2;
        # a ps -W that times out (exit -1 with part of a listing) or fails gives no listing: unknown, never gone
        for my $how (qw(timeout fail)) {
            my $s3 = run_cmd([$^X, "-I$STAGE/helper/lib", '-e', $spy], timeout_ms => 20000, cwd => $cwd,
                             env => { %spy_env, STORE_TEST_PROC_ROOT => undef, SPY_RUN => $how });
            my $o3 = ($s3->{out} // '') =~ s/\s+\z//r;
            my $w3 = $ps ? "unknown|map:$q|run:ps -W" : "unknown|map:$q";
            push @e, "$os: a ps -W that ends by $how: '$o3', want '$w3' (no listing: unknown, never gone)" unless $s3->{exit} == 0 && $o3 eq $w3;
        }
        return @e;
    }
    if ($name eq 'start_epochs') {
        # 0.1.4 V-2: identity::start_epochs of the staged copy with no test seam (a child perl, not
        # test mode). The child's own pid reads the start identity::start_epoch reads for it alone
        # (`ps -o lstart= -p`, or /proc), the pid of a child it reaped reads 0; key_live of its own
        # key is 1, of the same pid with another start (a reused pid) 0, of the ended pid 0.
        my $code = 'require "util.pm"; require "jsonc.pm"; require "identity.pm"; '
                 . 'my $k = fork; POSIX::_exit(0) if defined $k && !$k; waitpid($k, 0); '
                 . 'my $one = identity::start_epoch($$); my $s = identity::start_epochs([$$, $k]); '
                 . 'print join(" ", $one // "undef", $s->{$$} // "undef", $s->{$k} // "undef", '
                 . 'identity::key_live("$$-" . ($one // 0), $s), identity::key_live("$$-" . (($one // 0) - 1000), $s), '
                 . 'identity::key_live("$k-" . ($one // 0), $s))';
        my $r = run_cmd([$^X, "-I$STAGE/helper/lib", '-MPOSIX', '-e', $code], timeout_ms => 20000,
                        env => { STORE_TEST_MODE => undef, STORE_TEST_PROC_STARTS => undef });
        my ($one, $mine, $gone, $live, $reused, $ended) = split ' ', ($r->{out} // '');
        return ("child exit $r->{exit}: " . ($r->{out} // '')) unless $r->{exit} == 0 && defined $ended;
        push @e, "start_epoch of the child's pid: $one" unless $one =~ /\A[1-9][0-9]+\z/;
        push @e, "start_epochs of the child's pid: $mine, want $one (start_epoch)" unless $mine eq $one;
        push @e, "start_epochs of an ended pid: $gone, want 0" unless $gone eq '0';
        push @e, "key_live of the child's own key: $live, want 1" unless $live eq '1';
        push @e, "key_live of its pid with another start: $reused, want 0" unless $reused eq '0';
        push @e, "key_live of the ended pid: $ended, want 0" unless $ended eq '0';
        return @e;
    }
    if ($name eq 'own_start') {
        # V-5: what a session's own rows start from (sessions::own_start, the approvals' quote
        # floor), read before and after the daily record prune: the prune keeps it as it was.
        for my $l (qw(sessions)) { require "$l.pm" }
        no warnings 'once';
        local %rc::R = (paths => { root => $a->{root} });
        my $s = sessions::own_start($a->{sid});
        my $got = $s ? sprintf('%.3f %.3f %d', $s->{since}, $s->{until}, $s->{coarse}) : 'undef';
        push @e, "own_start $got, want $a->{want}" unless $got eq ($a->{want} // '');
        return @e;
    }
    if ($name eq 'live_peers') {
        # AT-M5-10 reader: a live- record counts only when its pid runs with the same start time
        # and no ended- record exists.
        for my $l (qw(sessions)) { require "$l.pm" }
        no warnings 'once';
        local %rc::R = (paths => { root => $a->{root} });
        my @live = map { $_->{session_id} } @{ sessions::live_peers() };
        my $want = join(',', sort @{ $a->{expect} || [] });
        my $got = join(',', sort @live);
        push @e, "live peers [$got], want [$want]" unless $got eq $want;
        return @e;
    }
    if ($name eq 'no_age_rule') {
        # AT-ST-06 (no age limit): no file-time test in the staged files named (file
        # tests -M -A -C, a stat() field 8-10, File::stat's ->mtime, the word mtime)
        for my $f (@{ $a->{files} || [] }) {
            my $p = "$STAGE/helper/$f";
            my $src = util::read_file($p) // do { push @e, "$f: unreadable"; next };
            my $k = 0;
            for my $l (split /\n/, $src) {
                $k++;
                next if $l =~ /^\s*#/;
                push @e, "$f:$k: file-time test: $l"
                    if $l =~ /(?:^|[\s(!])-[MAC]\s+[\$"'_]|\bstat\s*\(.*\)\s*\)?\s*\[\s*(?:8|9|10)\s*\]|\$s\[\s*(?:8|9|10)\s*\]|->\s*mtime\b|\bmtime\b/;
            }
        }
        return @e;
    }
    if ($name eq 'repo_check') {
        # roots::repo_check(top, root) for each root of `cases` -> 'ok' or the reason
        my $c = $a->{cases} || {};
        for my $root (sort keys %$c) {
            my $r = roots::repo_check($a->{top}, $root);
            my $got = $r->{ok} ? 'ok' : $r->{reason};
            push @e, "repo_check $root: $got, want $c->{$root}" unless $got eq $c->{$root};
        }
        return @e;
    }
    if ($name eq 'roots_guard') {
        # H-1: the watcher's root guard over canned answers (roots_guard_call); each case's
        # answer must equal its `want` (tools/vectors-gen writes the same calls as
        # tests/vectors/roots_guard.jsonl)
        for my $c (@{ $a->{cases} || [] }) {
            my %in = %$c;
            delete @in{qw(id want)};
            my $got = jsonc::encode_bytes(roots_guard_call(\%in));
            my $want = jsonc::encode_bytes($c->{want});
            push @e, "roots_guard $c->{id}: $got, want $want" unless $got eq $want;
        }
        return @e;
    }
    if ($name eq 'exports_bound') {
        # CR-F6: repomode::exports reads no folder entry past $EXPORTS_MAX in all. The tree
        # `dir` holds `topics` topic folders of `files` exports each.
        require "repomode.pm";
        my $d = $a->{dir};
        for my $t (1 .. $a->{topics}) {
            util::mkdir_p("$d/t$t");
            write_text("$d/t$t/e$_.md", "x\n") for 1 .. $a->{files};
        }
        my $all = repomode::exports($d);
        my $want_all = $a->{topics} * $a->{files};
        push @e, "exports without the bound: $all, want $want_all" unless $all == $want_all;
        no warnings qw(once redefine);
        my $orig = \&util::list_dir_max;
        my ($reads, $entries) = (0, 0);
        local *util::list_dir_max = sub { $reads++; my @x = $orig->(@_); $entries += @x; return @x };
        local $repomode::EXPORTS_MAX = $a->{max};
        my $n = repomode::exports($d);
        push @e, "entries read $entries, want at most $a->{max}" if $entries > $a->{max};
        push @e, "folders read $reads, want at most $a->{max_reads}" if $reads > $a->{max_reads};
        push @e, "exports under the bound: $n, want fewer than $want_all" unless $n < $want_all;
        return @e;
    }
    if ($name eq 'jsonc_bytes') {
        # CR-F2: encode_bytes gives every string once as UTF-8, whether it came in as
        # characters or as bytes; log::append writes the same bytes.
        my $mid = "\xc2\xb7";                                  # `·` as a byte literal (no `use utf8`)
        my $chars = "\x{414}ok";                               # a character string
        my $path = "/Users/r/\x{414}ok/h";
        utf8::encode($path);                                   # a path as bytes
        my $latin = "caf\xe9";                                 # bytes that are not UTF-8
        my $obj = jsonc::obj(m => "a ${mid} b", c => $chars, p => $path, l => $latin, n => 42, u => "\x{2028}", "k\x{414}" => 1);
        my $out = jsonc::encode_bytes($obj);
        push @e, 'encode_bytes returned a character string' if utf8::is_utf8($out);
        my $back = eval { jsonc::decode($out) };
        if (ref $back ne 'HASH') { return (@e, "encode_bytes output does not decode: $@") }
        my $want_mid = "a \x{b7} b";
        my $want_path = "/Users/r/\x{414}ok/h";
        my %want = (m => $want_mid, c => "\x{414}ok", p => $want_path, l => "caf\x{e9}", u => "\x{2028}");
        for my $k (sort keys %want) {
            my $g = $back->{$k} // '';
            utf8::decode($g) unless utf8::is_utf8($g);
            push @e, "$k: " . join(' ', map { sprintf 'U+%04X', ord } split //, $g) . ' after the round trip' unless $g eq $want{$k};
        }
        push @e, 'number came back as ' . ($back->{n} // 'null') unless ($back->{n} // '') eq '42';
        push @e, 'non-ASCII key lost' unless exists $back->{"k\x{414}"};
        push @e, 'U+2028 not escaped' unless index($out, '\\u2028') >= 0;
        # a mixed row written by log::append comes back the same
        my $f = "$a->{dir}/rows.jsonl";
        util::mkdir_p($a->{dir});
        # log::append's own open follows a link: the path is held first (in the work dirs by its
        # text and its real path, no hard link out); nothing else runs in between
        write_guard('the lib step jsonc_bytes\'s append to', $f);
        log::append($f, $obj);
        my $line = util::read_file($f) // '';
        $line =~ s/\n\z//;
        push @e, 'log::append wrote other bytes than encode_bytes' unless $line eq $out;
        return @e;
    }
    if ($name eq 'redact_bound') {
        # redact_bound {unit_parts, bytes, expected, max_s}: the joined unit (UTF-8 bytes, as a
        # file reads) repeated to at least `bytes` goes through secrets::redact (all rules) within
        # max_s seconds of this process's CPU time (user + system; wall time fails on a loaded
        # machine), and the output equals the `expected` file (the redacted unit) repeated.
        my $unit = join('', @{ $a->{unit_parts} || [] });
        utf8::upgrade($unit);
        utf8::encode($unit);
        return ('empty unit') if $unit eq '';
        my $reps = int(($a->{bytes} + length($unit) - 1) / length $unit);
        my $text = $unit x $reps;
        my $want = util::read_file(src_file($a->{expected}, $cdir));
        return ("no expected file $a->{expected}") unless defined $want;
        $want x= $reps;
        my ($u0, $s0) = times;
        my ($got, $hits) = secrets::redact($text);
        my ($u1, $s1) = times;
        my $dt = ($u1 - $u0) + ($s1 - $s0);
        my $n = 0;
        $n += $_->{count} for @{ $hits || [] };
        push @e, sprintf('redact used %.2f s of CPU on %d bytes (%d hits), want under %s s', $dt, length $text, $n, $a->{max_s}) if $dt >= $a->{max_s};
        push @e, 'redacted output is a character string' if utf8::is_utf8($got);
        if ($got ne $want) {
            my $i = 0;
            $i++ while $i < length($got) && $i < length($want) && substr($got, $i, 1) eq substr($want, $i, 1);
            push @e, sprintf('redacted output differs from %s x %d at byte %d (got %d bytes, want %d)', $a->{expected}, $reps, $i, length $got, length $want);
        }
        print "#   [redact] ${\ length $text} bytes, $n hits, " . sprintf('%.2f s', $dt) . "\n" if $VERBOSE;
        return @e;
    }
    if ($name eq 'state_root') {
        # State root (0.1.2): paths::for's handoff root (the default reads under $XDG_STATE_HOME when
        # that is an absolute path; any other value is the root as given) and its legacy root;
        # watch::ctx::_state_root agrees for the same value; paths::named and watch::ctx::_named fall
        # back to `plugin` (ctx::brand's last name) when no plugin name can be read.
        require "watch/ctx.pm";
        no warnings qw(once redefine);
        for my $c (@{ $a->{roots} || [] }) {
            delete local $ENV{XDG_STATE_HOME};
            $ENV{XDG_STATE_HOME} = $c->{xdg} if defined $c->{xdg};
            local $ENV{HOME} = defined $c->{home} ? case_home($c->{home}) : $ENV{HOME};
            my $s = { values => { handoff_root => $c->{value}, log_dir => '' }, source => { handoff_root => $c->{source} // 'flag' } };
            my $p = paths::for($s, 'x');
            my $id = $c->{id} // ($c->{value} // 'unset');
            push @e, "$id: root " . ($p->{root} // 'null') . ", want $c->{root}" if ($p->{root} // '') ne $c->{root};
            push @e, "$id: watch $p->{watch}, want $c->{root}/.watch" if ($p->{watch} // '') ne "$c->{root}/.watch";
            push @e, "$id: from_default $p->{from_default}, want " . ($c->{from_default} ? 1 : 0) if exists $c->{from_default} && $p->{from_default} != ($c->{from_default} ? 1 : 0);
            push @e, "$id: legacy " . ($p->{legacy} // 'null') . ', want ' . ($c->{legacy} // 'null') if exists $c->{legacy} && ($p->{legacy} // '') ne ($c->{legacy} // '');
            # moved: the [old, new] pairs paths::follow reads (none for a root set explicitly)
            push @e, "$id: moved " . jsonc::encode($p->{moved} // []) . ', want ' . jsonc::encode($c->{moved} // [])
                if exists $c->{moved} && jsonc::encode($p->{moved} // []) ne jsonc::encode($c->{moved} // []);
            next unless defined $c->{value};
            # the watcher's context from the same settings (pid and spec given: nothing else is read)
            my $w = watch::ctx::init({ sid => 'x', pid => 1, spec => {}, now => 0, settings => { handoff_root => $c->{value}, log_dir => '' } });
            push @e, "$id: watch::ctx root " . ($w->{root} // 'null') . ", want $c->{root}" if ($w->{root} // '') ne $c->{root};
            push @e, "$id: watch::ctx watch " . ($w->{watch} // 'null') . ", want $c->{root}/.watch" if ($w->{watch} // '') ne "$c->{root}/.watch";
        }
        # the disposable root the same way: the default (unset, or equal to it) under $XDG_STATE_HOME when
        # absolute, its legacy root ~/.claude/trash-staging when that folder exists; any other value as given
        for my $c (@{ $a->{disposable} || [] }) {
            delete local $ENV{XDG_STATE_HOME};
            $ENV{XDG_STATE_HOME} = $c->{xdg} if defined $c->{xdg};
            local $ENV{HOME} = defined $c->{home} ? case_home($c->{home}) : $ENV{HOME};
            my $s = { values => { handoff_root => $c->{handoff_root} // "/x/hr", log_dir => '', disposable_root => $c->{value} },
                      source => { handoff_root => 'flag', disposable_root => $c->{source} // 'flag' } };
            my $p = paths::for($s, 'x');
            my $id = $c->{id} // ($c->{value} // 'unset');
            push @e, "$id: disposable " . ($p->{disposable} // 'null') . ", want $c->{disposable}" if ($p->{disposable} // '') ne $c->{disposable};
            push @e, "$id: disposable_from_default $p->{disposable_from_default}, want " . ($c->{from_default} ? 1 : 0)
                if exists $c->{from_default} && $p->{disposable_from_default} != ($c->{from_default} ? 1 : 0);
            push @e, "$id: disposable_legacy " . ($p->{disposable_legacy} // 'null') . ', want ' . ($c->{legacy} // 'null')
                if exists $c->{legacy} && ($p->{disposable_legacy} // '') ne ($c->{legacy} // '');
        }
        # util::copy_new (migrate's copy): copied, or `exists` when dst is there (never replaced), or
        # `dies` when a write fails after fail_after writes; dst is then absent, and no temp name is left
        # beside dst either way, so a rerun copies it again
        for my $c (@{ $a->{copy_new} || [] }) {
            my $id = $c->{id} // $c->{dst};
            my $calls = 0;
            my $grown = 0;
            my $orig = \&util::_write_all;
            no warnings qw(redefine);
            # dst_appears: another writer creates dst while the copy runs (link must not replace it);
            # grow: a writer appends to src while it is copied (the copy must fail)
            local *util::_write_all = sub {
                die "write: failed on purpose\n" if defined $c->{fail_after} && ++$calls > $c->{fail_after};
                if (defined $c->{dst_appears} && !-e $c->{dst}) { open(my $d, '>', $c->{dst}) or die "dst_appears: $!\n"; print $d $c->{dst_appears}; close $d }
                if ($c->{grow} && !$grown++) { open(my $g, '>>', $c->{src}) or die "grow: $!\n"; print $g "more\n"; close $g }
                $orig->(@_);
            };
            my $t = defined $c->{mtime} ? util::parse_iso($c->{mtime}) : undef;
            my $before = util::read_file($c->{dst});
            my $n = eval { util::copy_new($c->{src}, $c->{dst}, mode => 0600, (defined $t ? (times => [$t, $t]) : ()), (ref $c->{expect} eq 'ARRAY' ? (expect => $c->{expect}) : ())) };
            my $got = !defined $n ? 'dies' : $n < 0 ? 'exists' : 'copied';
            push @e, "$id: error '" . ($@ =~ s{\s+\z}{}r) . "', want /$c->{error}/" if $got eq 'dies' && defined $c->{error} && $@ !~ /$c->{error}/;
            push @e, "$id: $got, want $c->{want}" . ($got eq 'dies' ? " ($@)" : '') if $got ne $c->{want};
            my @left = grep { /\.part-/ } util::list_dir(util::dirname($c->{dst}));
            push @e, "$id: temp names left beside it: @left" if @left;
            push @e, "$id: $c->{dst} exists after a failed copy" if $got eq 'dies' && (-e $c->{dst} || -l $c->{dst});
            if ($got eq 'copied') {
                push @e, "$id: bytes differ from $c->{src}" if (util::read_file($c->{dst}) // '') ne (util::read_file($c->{src}) // 'x');
                push @e, "$id: mtime " . (stat $c->{dst})[9] . ", want $t" if defined $t && (stat $c->{dst})[9] != $t;
            }
            push @e, "$id: $c->{dst} was changed" if $got eq 'exists' && (util::read_file($c->{dst}) // '') ne ($before // $c->{dst_appears} // '');
        }
        # paths::follow: a recorded path under the old default root (as written, or through the real path of
        # its parent: a home reached through a symlink) reads as its copy under the new root
        for my $c (@{ $a->{follow} || [] }) {
            delete local $ENV{XDG_STATE_HOME};
            local $ENV{HOME} = defined $c->{home} ? case_home($c->{home}) : $ENV{HOME};
            my $s = { values => { handoff_root => $c->{value}, log_dir => '' }, source => { handoff_root => $c->{source} // 'default' } };
            my $got = paths::follow(paths::for($s, 'x')->{moved}, $c->{path});
            push @e, "$c->{id}: follow " . ($got // 'null') . ", want $c->{want}" if ($got // '') ne $c->{want};
        }
        for my $c (@{ $a->{named} || [] }) {
            local *ctx::brand = $c->{brand_dies} ? sub { die "no brand\n" } : sub { $c->{brand} };
            my $got = paths::named($c->{value});
            push @e, "paths::named($c->{value}) " . ($got // 'null') . ", want $c->{want}" if ($got // '') ne $c->{want};
        }
        for my $c (@{ $a->{watch_named} || [] }) {
            local *watch::ctx::plugin_root_default = sub { $c->{plugin_root} };
            delete local $ENV{STORE_LAUNCHER};
            $ENV{STORE_LAUNCHER} = $c->{launcher} if defined $c->{launcher};
            my $got = watch::ctx::_named($c->{value});
            push @e, "watch::ctx::_named($c->{value}) " . ($got // 'null') . ", want $c->{want}" if ($got // '') ne $c->{want};
        }
        return @e;
    }
    if ($name eq 'id_ranges') {
        # one id-range grammar (lib/idrange.pm, the staged copy) for the ledger, the watcher and the index
        local @INC = ("$STAGE/helper/lib", @INC);
        require "idrange.pm";
        my $n = 0;
        for my $r (@{ $a->{rows} || [] }) {
            $n++;
            my $tx = util::text($r->{text});
            my @g = idrange::ids($tx, kinds => $r->{kinds} // 'UDX', max => $r->{max} // 64, cli => $r->{cli} ? 1 : 0);
            my ($g, $w) = (join(',', @g), join(',', @{ $r->{ids} || [] }));
            push @e, "range row $n ($tx): ids [$g], want [$w]" if $g ne $w;
        }
        for my $r (@{ $a->{expand} || [] }) {
            $n++;
            my $tx = util::text($r->{text});
            my ($i, $b) = idrange::expand($tx, kinds => 'UDXQ', max => 2000, cli => 1, have => { map { (util::text($_) => 1) } @{ $r->{have} || [] } });
            my ($g, $w) = (join(',', @$i), join(',', map { util::text($_) } @{ $r->{ids} || [] }));
            push @e, "expand row $n ($tx): ids [$g], want [$w]" if $g ne $w;
            ($g, $w) = (join(',', @$b), join(',', map { util::text($_) } @{ $r->{bad} || [] }));
            push @e, "expand row $n ($tx): bad [$g], want [$w]" if $g ne $w;
        }
        for my $r (@{ $a->{bytes} || [] }) {
            $n++;
            my $l = util::text($r->{line});
            my $c = $l =~ idrange::re(kinds => 'UDX') ? substr($l, $-[0], $+[0] - $-[0]) : undef;
            my $b = $l; utf8::encode($b);
            my $m = $b =~ idrange::re(kinds => 'UDX', bytes => 1) ? substr($b, $-[0], $+[0] - $-[0]) : undef;
            utf8::decode($m) if defined $m;
            my $w = defined $r->{match} ? util::text($r->{match}) : undef;
            push @e, "bytes row $n ($l): chars " . ($c // 'null') . ', bytes ' . ($m // 'null') . ', want ' . ($w // 'null')
                if ($c // "\0") ne ($w // "\0") || ($m // "\0") ne ($w // "\0");
        }
        push @e, 'id_ranges: no rows' unless $n;
        return @e;
    }
    if ($name eq 'person_classes') {
        # AT-P-11 kept behaviour: the person-input lead (transcript.pm, the Cf set spelled out) and the
        # approvals names test (skills/approvals.pm), the staged copies, over fixed rows
        local @INC = ("$STAGE/helper/lib", @INC);
        require "transcript.pm";
        require "skills/approvals.pm";
        my $n = 0;
        for my $r (@{ $a->{lead} || [] }) {
            $n++;
            my $t = util::text($r->{text});
            my $row = { type => 'user', sessionId => 'x', message => { role => 'user', content => $t }, origin => { kind => 'human' } };
            my ($k) = transcript::person_input($row);
            my ($g, $want) = (defined $k ? 1 : 0, $r->{owner} ? 1 : 0);
            push @e, "lead row $n (" . jsonc::encode($t) . "): owner $g, want $want" if $g != $want;
        }
        for my $r (@{ $a->{names} || [] }) {
            $n++;
            my $t = util::text($r->{text});
            my ($g, $want) = (skills::approvals::_names_something($t) ? 1 : 0, $r->{names} ? 1 : 0);
            push @e, "names row $n (" . jsonc::encode($t) . "): names $g, want $want" if $g != $want;
        }
        push @e, 'person_classes: no rows' unless $n;
        return @e;
    }
    if ($name eq 'ledger_line_ids') {
        # design §10 (T3): which ids a ledger line holds, as the copies' carry and the watcher's
        # carried-line reader take them (ledger::line_ids, the staged copy, with the spec's literals)
        local @INC = ("$STAGE/helper/lib", @INC);
        require "frontmatter.pm";
        require "ledger.pm";
        require "copies.pm";
        my %o = copies::ledger_opts();
        my $n = 0;
        for my $r (@{ $a->{rows} || [] }) {
            $n++;
            my $line = util::text($r->{line});
            my $li = ledger::line_ids($line, \%o);
            my $at = "row $n ($line)";
            my ($gi, $wi) = (join(',', @{ $li->{ids} || [] }), join(',', @{ $r->{ids} || [] }));
            push @e, "$at: ids [$gi], want [$wi]" if $gi ne $wi;
            if (exists $r->{kind}) {
                my ($g, $w) = ($li->{kind} // 'null', $r->{kind} // 'null');
                push @e, "$at: kind $g, want $w" if $g ne $w;
            }
            if (exists $r->{defines}) {
                my ($g, $w) = ($li->{defines} // 'null', $r->{defines} // 'null');
                push @e, "$at: defines $g, want $w" if $g ne $w;
            }
            if (exists $r->{retired}) {
                my ($g, $w) = (join(',', @{ $li->{retired} || [] }), join(',', @{ $r->{retired} || [] }));
                push @e, "$at: retired [$g], want [$w]" if $g ne $w;
            }
        }
        push @e, 'ledger_line_ids: no rows' unless $n;
        return @e;
    }
    if ($name eq 'rulings_parse' || $name eq 'rulings_build') {
        # design §3.1: the rulings index (lib/rulings.pm, the staged copy) over fixed text, no files
        local @INC = ("$STAGE/helper/lib", @INC);
        require "frontmatter.pm";
        require "ledger.pm";
        require "copies.pm";
        require "idrange.pm" if -f "$STAGE/helper/lib/idrange.pm";
        require "rulings.pm";
        my $canon = sub { my ($v) = @_; return defined $v ? jsonc::encode($v) : 'null' };
        if ($name eq 'rulings_parse') {
            my $n = 0;
            for my $r (@{ $a->{rows} || [] }) {
                $n++;
                my $t = util::text($r->{text});
                my $at = "row $n ($t)";
                if (exists $r->{values}) {
                    my ($g, $w) = (join(', ', map { "$_->{n} $_->{unit}" } @{ rulings::values_of($t) }), join(', ', @{ $r->{values} || [] }));
                    push @e, "$at: values [$g], want [$w]" if $g ne $w;
                }
                if (exists $r->{subject}) {
                    my ($g, $w) = (join(' ', @{ rulings::subject_of($t) }), join(' ', @{ $r->{subject} || [] }));
                    push @e, "$at: subject [$g], want [$w]" if $g ne $w;
                }
                if (exists $r->{limit}) {
                    my ($g, $w) = (rulings::limit_of($t) ? 1 : 0, $r->{limit} ? 1 : 0);
                    push @e, "$at: limit $g, want $w" if $g != $w;
                }
                if (exists $r->{stamp}) {
                    my ($g, $w) = (rulings::stamp_of($t) // 'null', $r->{stamp} // 'null');
                    push @e, "$at: stamp $g, want $w" if $g ne $w;
                }
            }
            push @e, 'rulings_parse: no rows' unless $n;
            return @e;
        }
        my @docs = map {
            { name => $_->{name}, date => $_->{date}, epoch => util::parse_iso($_->{date} // '') // 0, kind => $_->{kind} // 'copy',
              body => util::text($_->{body}), carried => $_->{carried} || [], foreign => $_->{foreign} }
        } @{ $a->{docs} || [] };
        push @e, 'rulings_build: no docs' unless @docs;
        # a pin's key: the quote's hash, with its question's when the pin names one (rulings::pin_key)
        my $pk = sub { my ($p) = @_; return defined &rulings::pin_key ? rulings::pin_key(util::text($p->{quote}), defined $p->{question} ? util::text($p->{question}) : undef)
                                                                    : rulings::qsha(util::text($p->{quote})) };
        my %pins = !defined &rulings::qsha ? () : map { my $q = $pk->($_); ("$_->{id}\t$q" => { id => $_->{id}, q => $q, prov => $_->{prov}, at => $_->{at}, last => $_->{last}, qa => $_->{qa}, ctx => $_->{ctx} // 'plain' }) } @{ $a->{pins} || [] };
        my $ix = rulings::build(\@docs, pins => \%pins);
        my %by = map { ($_->{id} => $_) } @{ $ix->{rows} || [] };
        for my $w (@{ $a->{rows} || [] }) {
            my $id = util::text($w->{id});
            my $r = $by{$id} or do { push @e, "row $id: not indexed"; next };
            for my $k (grep { $_ ne 'id' } sort keys %$w) {
                my ($g, $x) = ($canon->($r->{$k}), $canon->($w->{$k}));
                push @e, "row $id: $k $g, want $x" if $g ne $x;
            }
        }
        for my $id (@{ $a->{absent} || [] }) { push @e, "row $id: indexed, want absent" if $by{ util::text($id) } }
        if (exists $a->{supersede}) {
            my ($g, $w) = map { join('; ', map { "$_->{old} by " . ($_->{by} // 'null') } @$_) } ($ix->{supersede} || [], $a->{supersede} || []);
            push @e, "supersede [$g], want [$w]" if $g ne $w;
        }
        if (exists $a->{reused}) {
            my ($g, $w) = map { join('; ', map { "$_->{id} $_->{texts}" } @$_) } ($ix->{reused} || [], $a->{reused} || []);
            push @e, "reused [$g], want [$w]" if $g ne $w;
        }
        if (exists $a->{open_q}) {
            my ($g, $w) = (join(', ', map { $_->{id} } @{ $ix->{open_q} || [] }), join(', ', @{ $a->{open_q} || [] }));
            push @e, "open_q [$g], want [$w]" if $g ne $w;
        }
        for my $k (sort keys %{ $a->{index} || {} }) {
            my ($g, $w) = ($canon->($ix->{$k}), $canon->($a->{index}{$k}));
            push @e, "index $k $g, want $w" if $g ne $w;
        }
        return @e;
    }

    return ("unknown builtin $name");
}

# The runtime values tools/assemble uses for goldens: tests/fixtures/assembly/runtime.json
# when present, else its worst-case defaults (path length 141).
sub assembly_runtime {
    my ($file) = @_;
    my $prefix = '~/.claude/handoffs/example-repo/LAB-123/';
    my $prev = $prefix . ('p' x (141 - length $prefix));
    my %rt = (nonce => 'a1b2c3d4', previous_copy => $prev, measured_at => '2026-10-21T04:40:00+03:00',
              session_id => '9f0e1d2c-3b4a-4596-8877-665544332211', saved_copy => $prev, tokens => '612,345',
              queue_add => "$BRAND-store queue-add --sid 9f0e1d2c-3b4a-4596-8877-665544332211 --nonce a1b2c3d4", measured_facts => '', remeasure => '',
              # handoff-turn tokens, the worst case tools/assemble uses (max_calls = 1 + call_cap + recipe_cap)
              halt_reason => 'the hourly auto-continue limit is reached; the plugin resumes the work by itself within the hour', max_calls => '34', handoff_path => $prev,
              draft_state => 'present',
              handoff_finish => "`$BRAND-store publish --stage '$prev/.staging/9f0e1d2c-a1b2c3d4' --slug example-topic-slug --status in-progress`");
    my $rf = $file // "$FIXTURES_DIR/assembly/runtime.json";
    # runtime.json may spell the brand {{plugin}} (the BT-02 rename drill regenerates goldens first)
    if (-f $rf) { my $j = jsonc::decode(util::read_file($rf)); %rt = (%rt, map { my $v = $j->{$_}; $v =~ s/\{\{plugin\}\}/$BRAND/g if defined $v && !ref $v; ($_ => $v) } keys %$j) if ref $j eq 'HASH' }
    return \%rt;
}

# ---------------------------------------------------------------- assertions
# stdout_golden {files: [golden...], nonce?: "<the goldens' nonce>"}: stdout must equal
# (nonce defaults to tests/fixtures/assembly/runtime.json's, the one tools/assemble used)
# the goldens joined, with the goldens' nonce replaced by the first n=<8 hex> in
# stdout (the helper draws its own). Exact bytes, so no banner, prefix or trailer
# can pass. A golden may spell the brand as the fixture placeholders {{plugin}} and
# {{marketplace}} (tests/fixtures/README.md), filled here from brand.json: a case's pinned
# golden (an earlier release's words) then compares the build's own name, also in the BT-02
# rename drill's renamed copy, whose regenerate steps rewrite the build, not these files.
# tools/assemble's goldens hold no placeholder (it fills its own tokens).
sub golden_diff {
    my ($g, $got) = @_;
    my ($n) = $got =~ /\bn=([0-9a-f]{8})\b/;
    return ('stdout_golden: no nonce in stdout') unless defined $n;
    my $want = '';
    for my $f (@{ $g->{files} || [] }) {
        my $t = util::read_file($f);
        return ("stdout_golden: no golden $f") unless defined $t;
        utf8::decode($t);
        $want .= $t;
    }
    return ('stdout_golden: no files') if $want eq '';
    $want =~ s/\{\{plugin\}\}/$BRAND/g;
    $want =~ s/\{\{marketplace\}\}/$MARKETPLACE/g;
    # The goldens' nonce is the one tools/assemble used: runtime.json, unless the case names one.
    my $gn = defined $g->{nonce} && $g->{nonce} ne '' ? $g->{nonce} : assembly_runtime()->{nonce};
    $want =~ s/\Q$gn\E/$n/g if defined $gn && $gn ne '';
    return () if $got eq $want;
    my $i = 0;
    $i++ while $i < length($got) && $i < length($want) && substr($got, $i, 1) eq substr($want, $i, 1);
    return ("stdout differs from the goldens at char $i: got " . jsonc::encode(substr($got, $i, 60))
            . ' want ' . jsonc::encode(substr($want, $i, 60)));
}

# tree_sig(dir) -> one line per entry under dir (itself included): relative path, type, mode,
# size, mtime and, for a file, its sha256; sorted (same_tree_as).
sub tree_sig {
    my ($dir) = @_;
    my @out;
    my @todo = ('');
    while (@todo) {
        my $rel = shift @todo;
        my $p = $rel eq '' ? $dir : "$dir/$rel";
        my @st = lstat $p or next;
        my $type = -l _ ? 'l' : -d _ ? 'd' : 'f';
        my $sum = $type eq 'f' ? sha::hex256(util::read_file($p) // '') : $type eq 'l' ? (readlink($p) // '') : '';
        push @out, join("\t", $rel eq '' ? '.' : $rel, $type, sprintf('%04o', $st[2] & 07777), ($type eq 'd' ? 0 : $st[7]), $st[9], $sum);
        next unless $type eq 'd';
        opendir(my $dh, $p) or next;
        push @todo, map { $rel eq '' ? $_ : "$rel/$_" } grep { $_ ne '.' && $_ ne '..' } readdir $dh;
        closedir $dh;
    }
    return join("\n", sort @out);
}

sub expand_glob {
    my ($pat) = @_;
    return ($pat) unless $pat =~ /[*?\[]/;
    return sort glob($pat =~ /\s/ ? qq("$pat") : $pat);
}

sub read_rows {
    my ($file) = @_;
    my @rows;
    for my $f (expand_glob($file)) {
        open(my $fh, '<:raw', $f) or next;
        while (my $l = <$fh>) { my $j = eval { jsonc::decode($l) }; push @rows, $j if ref $j eq 'HASH' }
        close $fh;
    }
    return @rows;
}

sub subset {
    my ($want, $got, $path) = @_;
    $path //= '';
    if (ref $want eq 'HASH') {
        return "$path: not an object" unless ref $got eq 'HASH';
        for my $k (sort keys %$want) {
            if (!exists $got->{$k}) { return "$path.$k: missing" unless !defined $want->{$k} && 0; return "$path.$k: missing" }
            my $e = subset($want->{$k}, $got->{$k}, "$path.$k");
            return $e if $e;
        }
        return undef;
    }
    if (ref $want eq 'ARRAY') {
        return "$path: not an array" unless ref $got eq 'ARRAY';
        return "$path: length " . scalar(@$got) . ' != ' . scalar(@$want) unless @$got == @$want;
        for my $i (0 .. $#$want) { my $e = subset($want->[$i], $got->[$i], "$path\[$i\]"); return $e if $e }
        return undef;
    }
    if (!defined $want) { return defined $got ? "$path: expected null, got " . (ref $got ? jsonc::encode($got) : $got) : undef }
    if (jsonc::is_bool($want)) { return (jsonc::is_bool($got) && (!!$want == !!$got)) ? undef : "$path: expected $want" }
    return "$path: expected '$want', got " . (defined $got ? (ref $got ? jsonc::encode($got) : "'$got'") : 'nothing')
        unless defined $got && !ref $got && "$got" eq "$want";
    return undef;
}

# tmp_norm_len(out, tmp) -> (length, count): out's byte length with each occurrence of tmp (with or
# without a leading /private) counted as $TMP_REF_BYTES bytes.
sub tmp_norm_len {
    my ($out, $tmp) = @_;
    return (length($out), 0) unless defined $tmp && $tmp ne '';
    (my $bare = $tmp) =~ s{\A/private(?=/)}{};
    my ($n, $len) = (0, length $out);
    while ($out =~ m{(?:/private)?\Q$bare\E}g) { $n++; $len += $TMP_REF_BYTES - length($&) }
    return ($len, $n);
}

# one_helpers(entries, native, errors) -> the files or rows entries that hold for the helper that ran
# the step ("helper": "perl" or "native", with a "why"); each one left out of a native call is a
# note of the case. native: 1 when the native helper ran every call of the step, 0 when it ran none,
# undef when it ran some calls of a parallel step: a file or a row belongs to no one call of it, so
# such an entry is then an error, never left out.
sub one_helpers {
    my ($list, $native, $errs) = @_;
    my @keep;
    for my $f (@{ $list || [] }) {
        my $h = $f->{helper};
        if (!defined $h) { push @keep, $f; next }
        if ($h !~ /\A(?:perl|native)\z/ || ($f->{why} // '') !~ /\S/) { push @$errs, 'an entry for one helper wants "helper": "perl" or "native" and a "why"'; next }
        if (!defined $native) {
            push @$errs, 'both helpers ran calls of this parallel step, so the check for the ' . $h . ' helper alone cannot be tied to one call: '
                . ($f->{path} // "rows $f->{ev}") . '; give the calls steps of their own';
            next;
        }
        if (($h eq 'native') == !!$native) { push @keep, $f; next }
        case_note '#   not checked, the native helper ran the call: ' . ($f->{path} // "rows $f->{ev}") . ": $f->{why}\n" if $native;
    }
    return \@keep;
}

sub check {
    my ($x, $res, $V, $st) = @_;
    $x = subst_deep($x, $V);
    my @e;
    my $ran = grep { $_->{native} } @$res;
    my $native = !$ran ? 0 : $ran == @$res ? 1 : undef;
    $x->{$_} = one_helpers($x->{$_}, $native, \@e) for grep { $x->{$_} } qw(files rows);
    for my $r (@$res) {
        my $out = $r->{out};
        my $outc = $out;
        utf8::decode($outc);
        # stdout_utf8: the whole stdout is valid UTF-8 (a line built from bytes under 256 prints them raw)
        if ($x->{stdout_utf8}) { my $t = $out; push @e, "stdout is not valid UTF-8" unless utf8::decode($t) }
        push @e, "timed out" if $r->{timed_out};
        push @e, ($r->{err} ? cut_line("exit $r->{exit}, want $x->{exit} (stderr: ", $r->{err}, 300, \&chars, ')') : "exit $r->{exit}, want $x->{exit}")
            if defined $x->{exit} && $r->{exit} != $x->{exit};
        push @e, cut_line("stdout differs: got ", $outc, 400, \&jsonc::encode) if defined $x->{stdout} && $outc ne $x->{stdout};
        push @e, cut_line("stdout does not match /$x->{stdout_re}/: ", $outc, 300, \&jsonc::encode) if defined $x->{stdout_re} && $outc !~ /$x->{stdout_re}/m;
        for my $c (@{ $x->{stdout_contains} || [] }) { push @e, "stdout lacks " . jsonc::encode($c) if index($outc, $c) < 0 }
        for my $c (@{ $x->{stdout_absent} || [] }) { push @e, "stdout has " . jsonc::encode($c) if index($outc, $c) >= 0 }
        for my $re (@{ $x->{stdout_has} || [] }) { push @e, cut_line("stdout lacks /$re/: ", $outc, 1500, \&jsonc::encode) unless $outc =~ /$re/m }
        for my $re (@{ $x->{stdout_lacks} || [] }) { push @e, "stdout has /$re/" if $outc =~ /$re/m }
        if ($x->{json_keys} || $x->{json}) {
            my $d = eval { jsonc::decode($out) };
            if (ref $d ne 'HASH') { push @e, cut_line("stdout is not a JSON object: ", $outc, 300, \&jsonc::encode) }
            else {
                if ($x->{json_keys}) {
                    my ($got, $want) = (join(',', sort keys %$d), join(',', sort @{ $x->{json_keys} }));
                    push @e, "json keys [$got], want [$want]" if $got ne $want;
                }
                push @e, json_expect($d, $x->{json});
            }
        }
        if (defined $x->{stdout_max_bytes}) {
            my ($n, $k) = $V->{TMP_NORM} ? tmp_norm_len($out, $V->{TMP}) : (length($out), 0);
            push @e, "stdout is " . length($out) . " bytes" . ($k ? " ($n with its $k temp paths at $TMP_REF_BYTES bytes each)" : '')
                    . " > $x->{stdout_max_bytes}" if $n > $x->{stdout_max_bytes};
        }
        push @e, golden_diff($x->{stdout_golden}, $outc) if $x->{stdout_golden};
        push @e, cut_line("stderr not empty: ", $r->{err}, 200, \&chars) if $x->{stderr_empty} && length $r->{err};
        if ($x->{stderr_has}) { my $ec = $r->{err} // ''; utf8::decode($ec); for my $re (@{ $x->{stderr_has} }) { push @e, "stderr lacks /$re/: " . chars(substr($r->{err} // '', 0, 200)) unless $ec =~ /$re/m } }
        if (defined $x->{stdout_lines}) { my $n = () = $out =~ /\n/g; push @e, "stdout has $n lines, want $x->{stdout_lines}" if $n != $x->{stdout_lines} }
        if ($x->{stdout_json}) {
            my $j = eval { jsonc::decode($out) };
            if (!$j) { push @e, cut_line("stdout is not JSON: ", $outc, 200) }
            else { my $m = subset($x->{stdout_json}, $j, 'stdout'); push @e, $m if $m }
        }
        if (defined $x->{context_max_chars} || $x->{context_contains} || $x->{context_absent}) {
            my $j = eval { jsonc::decode($out) };
            my $ctx = ref $j eq 'HASH' && ref $j->{hookSpecificOutput} eq 'HASH' ? $j->{hookSpecificOutput}{additionalContext} : undef;
            if (!defined $ctx) { push @e, 'no hookSpecificOutput.additionalContext' }
            else {
                push @e, 'additionalContext is ' . length($ctx) . " chars > $x->{context_max_chars}" if defined $x->{context_max_chars} && length($ctx) > $x->{context_max_chars};
                for my $c (@{ $x->{context_contains} || [] }) { push @e, "additionalContext lacks " . jsonc::encode($c) if index($ctx, $c) < 0 }
                for my $c (@{ $x->{context_absent} || [] }) { push @e, "additionalContext has " . jsonc::encode($c) if index($ctx, $c) >= 0 }
            }
        }
        for my $t (@{ $x->{trace_absent} || [] }) { push @e, "trace has $t" if $r->{trace} =~ /^\Q$t\E$/m }
        for my $t (@{ $x->{trace_has} || [] }) { push @e, "trace lacks $t" unless $r->{trace} =~ /^\Q$t\E$/m }
        push @e, "took $r->{ms} ms > $x->{ms_max}" if defined $x->{ms_max} && $r->{ms} > $x->{ms_max};
        last if @e;
    }
    if (my $pc = $x->{parallel_stdout_count}) {
        for my $k (sort keys %$pc) {
            my $n = grep { $_->{out} eq $k } @$res;
            push @e, "parallel stdout " . jsonc::encode($k) . " seen $n times, want $pc->{$k}" if $n != $pc->{$k};
        }
    }
    for my $f (@{ $x->{files} || [] }) {
        my @m = expand_glob($f->{path});
        @m = grep { -e $_ } @m;
        if (defined $f->{count}) { push @e, "$f->{path}: " . scalar(@m) . " files, want $f->{count}" if @m != $f->{count}; next if !$f->{count} }
        if (exists $f->{exists} && !$f->{exists}) { push @e, "$f->{path}: exists" if @m; next }
        if (!@m) { push @e, "$f->{path}: missing"; next }
        for my $p (@m) {
            # snapshot <label> keeps the file's bytes for a later step's same_bytes_as <label>
            # (and its mtime, for a later same_mtime_as <label>: a read-only call left it untouched)
            if (defined $f->{snapshot}) { $V->{"__snapshot_$f->{snapshot}"} = util::read_file($p); $V->{"__mtime_$f->{snapshot}"} = (stat $p)[9] }
            if (defined $f->{same_bytes_as}) {
                my $was = $V->{"__snapshot_$f->{same_bytes_as}"};
                push @e, "$p: no snapshot $f->{same_bytes_as}" unless defined $was;
                push @e, "$p: bytes differ from snapshot $f->{same_bytes_as}" if defined $was && (util::read_file($p) // '') ne $was;
            }
            if (defined $f->{same_mtime_as}) {
                my $was = $V->{"__mtime_$f->{same_mtime_as}"};
                my $now = (stat $p)[9];
                push @e, "$p: no snapshot $f->{same_mtime_as}" unless defined $was;
                push @e, "$p: mtime $now differs from snapshot $f->{same_mtime_as} ($was)" if defined $was && $now != $was;
            }
            if (defined $f->{mode}) {
                my $m = (stat $p)[2] & 07777;
                my $mode = sprintf('%04o', $m);
                if (noacl_modes()) {
                    # MSYS/Cygwin noacl mounts: a mode reads 0444 or 0644 plus x from the name or
                    # "#!"; only the owner write bit (the DOS read-only attribute) is real
                    $NOACL_CHECKS++;
                    push @e, "$p: mode $mode, want $f->{mode} (owner write bit, noacl)" if !!($m & 0200) != !!(oct($f->{mode}) & 0200);
                } elsif ($mode ne $f->{mode}) {
                    push @e, "$p: mode $mode, want $f->{mode}";
                }
            }
            # mtime_at <ISO>: the file's modification time (a copy that keeps its source's; touch sets it)
            if (defined $f->{mtime_at}) {
                my $want = util::parse_iso($f->{mtime_at});
                my $got = (stat $p)[9];
                push @e, "$p: mtime " . ($got // 'none') . ", want $f->{mtime_at}" unless defined $want && defined $got && $got == $want;
            }
            # tree_snapshot <label> keeps a folder's listing (every entry's path, type, mode, size,
            # mtime and bytes) for a later step's same_tree_as <label> (state root: nothing is written
            # under the legacy root)
            # tree_lacks [regexes]: no file under this folder holds a match in its name or its bytes
            if (ref $f->{tree_lacks} eq 'ARRAY') {
                my @todo = ($p);
                while (defined(my $x = shift @todo)) {
                    if (-d $x && !-l $x) { push @todo, map { "$x/$_" } util::list_dir($x); next }
                    my $b = "$x\n" . (util::read_file($x) // '');
                    utf8::decode($b);
                    for my $re (@{ $f->{tree_lacks} }) { push @e, "$x holds /$re/" if $b =~ /$re/m }
                }
            }
            if (defined $f->{tree_snapshot}) { $V->{"__tree_$f->{tree_snapshot}"} = tree_sig($p) }
            if (defined $f->{same_tree_as}) {
                my $was = $V->{"__tree_$f->{same_tree_as}"};
                push @e, "$p: no tree snapshot $f->{same_tree_as}" unless defined $was;
                if (defined $was) {
                    my $now = tree_sig($p);
                    if ($now ne $was) {
                        my %w = map { $_ => 1 } split /\n/, $was;
                        my %n = map { $_ => 1 } split /\n/, $now;
                        push @e, "$p: tree changed: " . join('; ', (map { "+$_" } grep { !$w{$_} } sort keys %n), (map { "-$_" } grep { !$n{$_} } sort keys %w));
                    }
                }
            }
            next if -d $p;
            my $raw = util::read_file($p) // '';
            my $txt = $raw; utf8::decode($txt);
            for my $c (@{ $f->{contains} || [] }) { push @e, "$p lacks " . jsonc::encode($c) if index($txt, $c) < 0 }
            for my $c (@{ $f->{absent_text} || [] }) { push @e, "$p has " . jsonc::encode($c) if index($txt, $c) >= 0 }
            for my $re (@{ $f->{has} || [] }) { push @e, "$p lacks /$re/" unless $txt =~ /$re/m }
            for my $re (@{ $f->{lacks} || [] }) { push @e, "$p has /$re/" if $txt =~ /$re/m }
            if (defined $f->{lines}) { my $n = () = $raw =~ /\n/g; push @e, "$p: $n lines, want $f->{lines}" if $n != $f->{lines} }
            if (defined $f->{max_lines}) { my $n = () = $raw =~ /\n/g; push @e, "$p: $n lines > $f->{max_lines}" if $n > $f->{max_lines} }
            if ($f->{json_lines}) { my $k = 0; for my $l (split /\n/, $raw) { $k++; push @e, "$p line $k is not JSON" unless eval { jsonc::decode($l); 1 } } }
            if ($f->{json}) { my $j = eval { jsonc::decode($raw) }; my $m = $j ? subset($f->{json}, $j, util::basename($p)) : "$p: not JSON"; push @e, $m if $m }
            if ($f->{keys_absent}) { my $j = eval { jsonc::decode($raw) } || {}; for my $k (@{ $f->{keys_absent} }) { push @e, "$p: key $k present" if exists $j->{$k} } }
            if ($f->{keys}) { my $j = eval { jsonc::decode($raw) } || {}; for my $k (@{ $f->{keys} }) { push @e, "$p: key $k missing" unless exists $j->{$k} } }
            if ($f->{frontmatter}) {
                my ($fm) = $txt =~ /\A---\n(.*?)\n---\n/s;
                if (!defined $fm) { push @e, "$p: no frontmatter" }
                else {
                    my %h = map { /^([A-Za-z0-9_]+): (.*)$/ ? ($1 => $2) : () } split /\n/, $fm;
                    for my $k (sort keys %{ $f->{frontmatter} }) {
                        my $w = $f->{frontmatter}{$k};
                        if (!defined $w) { push @e, "$p: frontmatter $k present" if exists $h{$k}; next }
                        my $g = $h{$k};
                        $g =~ s/^"(.*)"$/$1/ if defined $g;
                        push @e, "$p: frontmatter $k = " . ($g // 'missing') . ", want $w" unless defined $g && ($w eq '*' || $g eq $w || ($w =~ m{^/(.*)/$} && $g =~ /$1/));
                    }
                }
            }
        }
    }
    for my $a (@{ $x->{absent} || [] }) {
        if ($a =~ /^(.*):count>(\d+)$/) { my @m = grep { -e } expand_glob($1); push @e, "$1: " . scalar(@m) . " files > $2" if @m > $2 }
        else { my @m = grep { -e } expand_glob($a); push @e, "$a exists" if @m }
    }
    for my $rw (@{ $x->{rows} || [] }) {
        my @rows = grep { ($_->{ev} // '') eq $rw->{ev} } read_rows($rw->{file});
        @rows = grep { !subset($rw->{fields}, $_) } @rows if $rw->{fields};
        # fields_any [{…}…]: a row matches when one of them is a subset of it (what a loaded host may
        # change, e.g. a Stop whose budget left the GSD catch-up no time)
        @rows = grep { my $r = $_; grep { !subset($_, $r) } @{ $rw->{fields_any} } } @rows if ref $rw->{fields_any} eq 'ARRAY';
        # fields_ge {field: min}: every matched row has a number >= min there
        for my $k (sort keys %{ $rw->{fields_ge} || {} }) {
            for my $r (@rows) { push @e, "rows $rw->{ev}: $k = " . ($r->{$k} // 'null') . " < $rw->{fields_ge}{$k}" unless defined $r->{$k} && !ref $r->{$k} && $r->{$k} =~ /^-?\d+(?:\.\d+)?$/ && $r->{$k} >= $rw->{fields_ge}{$k} }
        }
        # fields_le {field: max}: every matched row has a number <= max there
        for my $k (sort keys %{ $rw->{fields_le} || {} }) {
            for my $r (@rows) { push @e, "rows $rw->{ev}: $k = " . ($r->{$k} // 'null') . " > $rw->{fields_le}{$k}" unless defined $r->{$k} && !ref $r->{$k} && $r->{$k} =~ /^-?\d+(?:\.\d+)?$/ && $r->{$k} <= $rw->{fields_le}{$k} }
        }
        if (defined $rw->{count}) { push @e, "rows $rw->{ev} in $rw->{file}: " . scalar(@rows) . ", want $rw->{count}" if @rows != $rw->{count} }
        elsif (!@rows) { push @e, "no $rw->{ev} row" . ($rw->{fields} ? ' with ' . jsonc::encode($rw->{fields}) : '') . " in $rw->{file}" }
    }
    # joined [{nonce, field: value}]: the rollup row as the staged rollup::rows returns it after
    # the nonce join with compaction_boundary
    if ($x->{joined}) {
        _libs();
        require "rollup.pm";
        my $rows = rollup::rows("$V->{WATCH}/$V->{SID}");
        for my $j (@{ $x->{joined} }) {
            my @m = grep { ($_->{nonce} // '') eq ($j->{nonce} // '') } @$rows;
            if (@m != 1) { push @e, "joined: " . scalar(@m) . " rollup rows for nonce " . ($j->{nonce} // '-') . ", want 1"; next }
            my $msg = subset($j, $m[0], "joined");
            push @e, $msg if $msg;
        }
    }
    for my $rw (@{ $x->{rows_absent} || [] }) {
        my @rows = grep { ($_->{ev} // '') eq $rw->{ev} } read_rows($rw->{file});
        push @e, "unexpected $rw->{ev} row in $rw->{file}" if @rows;
    }
    for my $g (@{ $x->{grep_absent} || [] }) {
        my $text = exists $g->{parts} ? join('', @{ $g->{parts} }) : $g->{text};
        my @stack = ($g->{dir});
        while (@stack) {
            my $d = pop @stack;
            next unless -e $d;
            if (-d $d) { push @stack, map { "$d/$_" } util::list_dir($d); next }
            next if defined $g->{exclude} && $d =~ /$g->{exclude}/;
            my $raw = util::read_file($d) // '';
            push @e, "$d contains the canary text" if index($raw, $text) >= 0;
        }
    }
    for my $c (@{ $x->{all_rows_content_free} || [] }) {
        for my $r (read_rows($c->{file})) { push @e, "row $r->{ev} carries a forbidden key" if grep { exists $r->{$_} } @{ $c->{keys} } }
    }
    return @e;
}

# helper_call(argv) -> 1 when an exec step's start is a helper call, counted (and recorded under
# --record): one runs_helper takes, or a copy of a staged launcher that a case made (a plain file
# with a staged launcher's bytes: AT-PK-03's and D-18's `cp -R $PLUGIN` copies under quoting
# roots). Such a copy is the case's own file: it is counted, but runs in the sandbox (runs_helper
# alone decides that, by identity). A stub named like a launcher, or any other start, is no call.
sub helper_call {
    my ($argv) = @_;
    return 1 if runs_helper($argv);
    my $a0 = $argv->[0];
    return 0 unless defined $a0 && $a0 =~ m{/} && -f $a0;
    my $size = -s _;
    for my $f (sort values %STAGED_LAUNCHERS, values %CASE_LAUNCHERS) {
        next unless -f $f && -s _ == $size;
        my ($want, $got) = (util::read_file($f), util::read_file($a0));
        return 1 if defined $want && defined $got && $want eq $got;
    }
    return 0;
}
# helper_call_plants(tmp, cdir, V0, launcher) -> [errors]: a copy of the staged launcher is a
# counted call that runs in the sandbox; a stub named like it and a copy with one byte changed
# are no call. Then the same through invoke, as a case's exec step runs: with a record folder and
# a call list of its own (a sibling folder of $RUN_TMP this step makes and removes, standing in
# for --record's) and a stand-in launcher this runner staged for the case (%CASE_LAUNCHERS), a
# byte copy of it is listed `recorded` and starts in the sandbox (not outside), the stand-in
# itself is listed and starts outside, and a stub named like it is not listed.
sub helper_call_plants {
    my ($tmp, $cdir, $V0, $sl) = @_;
    my @e;
    push @e, helper_call_invoke_plants($tmp, $cdir, $V0);
    my $data = util::read_file($sl) // '';
    util::mkdir_p("$tmp/hcp/$_/$LAUNCHER_DIR") for qw(c s m);
    write_text("$tmp/hcp/c/$LAUNCHER_DIR/$BRAND-store", $data, '0755');
    write_text("$tmp/hcp/s/$LAUNCHER_DIR/$BRAND-store", "#!/bin/sh\nexit 0\n", '0755');
    (my $m = $data) =~ s/\A(.)/$1 eq '#' ? '%' : '#'/se;
    write_text("$tmp/hcp/m/$LAUNCHER_DIR/$BRAND-store", $m, '0755');
    push @e, 'helper_call did not count the staged launcher' unless helper_call([$sl, 'status']);
    push @e, 'helper_call did not count a copy of the staged launcher' unless helper_call(["$tmp/hcp/c/$LAUNCHER_DIR/$BRAND-store", 'status']);
    push @e, 'runs_helper took a copy of the staged launcher (it runs in the sandbox)' if runs_helper(["$tmp/hcp/c/$LAUNCHER_DIR/$BRAND-store", 'status']);
    push @e, 'helper_call counted a stub named like the launcher' if helper_call(["$tmp/hcp/s/$LAUNCHER_DIR/$BRAND-store", 'status']);
    push @e, 'helper_call counted a launcher copy with one byte changed' if helper_call(["$tmp/hcp/m/$LAUNCHER_DIR/$BRAND-store", 'status']);
    push @e, 'helper_call counted a shell that runs the launcher' if helper_call(['/bin/sh', $sl, 'status']);
    return @e;
}
sub helper_call_invoke_plants {
    my ($tmp, $cdir, $V0) = @_;
    my @e;
    my $od = "$RUN_TMP-hc-" . util::rand_hex(6);
    mkdir $od or return ("mkdir $od: $!");
    my $w = "$tmp/hci";
    my %f = map { ($_ => "$w/$_/$LAUNCHER_DIR/$BRAND-store") } qw(l c s);
    util::mkdir_p("$w/$_/$LAUNCHER_DIR") for sort keys %f;
    write_text($f{$_}, "#!/bin/sh\necho ran\n", '0755') for qw(l c);
    write_text($f{s}, "#!/bin/sh\necho no\n", '0755');
    my (%out, @rows);
    {
        local %CASE_LAUNCHERS = (%CASE_LAUNCHERS, launcher_ids("$w/l"));
        local $RECORD = $od;
        local @CALLS;
        for my $n (qw(l c s)) {
            my $r = eval { invoke({ exec => [$f{$n}, 'status'], cwd => $w, env => { STORE_HELPER => 'perl' } }, {}, { %$V0 }, $cdir, "hci-$n") };
            push @e, "helper call: the $n run did not run: $@" unless $r;
            $out{$n} = $r ? $r->[0] : {};
        }
        @rows = map { "$_->[0]=$_->[1]" } @CALLS;
    }
    push @e, "helper call: invoke listed the calls as (@rows)" unless "@rows" eq "$N/hci-l/1=recorded $N/hci-c/1=recorded";
    push @e, "helper call: the staged stand-in did not start outside the sandbox" unless ($out{l}{outside} // '') eq '1';
    push @e, "helper call: a case's copy of a staged launcher did not start in the sandbox (outside: " . ($out{c}{outside} // 'none') . ')'
        unless ($out{c}{outside} // '') eq '0';
    push @e, "helper call: the stub named like the launcher started outside the sandbox" unless ($out{s}{outside} // '') eq '0';
    for my $n (qw(l c s)) {
        my $want = $n eq 's' ? 'no' : 'ran';
        push @e, "helper call: the $n run gave " . ($out{$n}{out} // '') . " (exit " . ($out{$n}{exit} // '?') . ')' unless ($out{$n}{out} // '') eq "$want\n";
    }
    my @in = util::list_dir($od);
    push @e, "helper call: the record folder gained @in" if @in;
    rmdir $od or push @e, "rmdir $od: $!";
    return @e;
}
