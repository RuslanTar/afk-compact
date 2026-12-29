# Portable scenarios

What the per-call replay cannot show, on every OS: callers side by side, callers killed while
they work, and what is left on disk afterwards (the Windows items in tests/contract/platform.json). The
golden records of calls that ran beside others are flagged `concurrent` and skipped by the
replay, and a call the runner kills leaves no golden record at all. A scenario's `golden` list
names the golden case steps it stands for; the replay's skip line names that scenario, or says
that none covers the step. Every such step in `tests/helper/cases` has one today (a unit test
checks it): see "Golden case steps" below.

- `tools/helper-replay --scenarios [FILE...]` runs every `tests/scenarios/*.json` (or the files
  given) against `--helper perl|native|cmd=<argv prefix>` (default perl, the staged launcher).
  `--helper-kind perl|native` says what a `cmd=` helper runs: the runner cannot tell
  `bash.exe <the sh shim>` (Perl) from a native `.exe`, so the Windows kit and CI give `perl` for
  the first and `native` for the second. A scenario that `needs` `native` runs only when the
  helper is native (`--helper native`, or `cmd=` with `--helper-kind native`), and a caller pinned
  to `"helper": "native"` then runs that `cmd=` helper. A `cmd=` helper with no `--helper-kind`
  counts as neither.
  `--helper-b H` runs with H the helper calls of every instance whose `$N` is even: `$N` numbers
  the instances across all callers, stand-ins and peeks counted, and an instance that repeats
  keeps one helper for all its repeats. So a scenario with one stand-in and one helper call
  sends that call to H every time. Each call is judged by the helper it ran (a `not yet ported`
  answer below): H's kind is `perl` or `native`, and a `cmd=` H counts as neither. `--round R` (`R0a`, `R0b`, `R1`, ..., `RW`) runs the
  scenarios written ahead for rounds up to R (their `round`) and leaves the later ones NOT RUN;
  with no `--round` every round but RW runs. `--rounds N` overrides each scenario's repeat
  count. `--all-os` also runs the scenarios written for another OS. `--keep` keeps a failing round's
  temp folder. A `cmd=` helper gets `STORE_PLUGIN_ROOT` (the staged plugin, `C:/...` on
  Windows), as the sh shim gives a native helper; on Windows every helper call also gets `TEMP`
  and `TMP` (the round's `tmpdir`) and `USERPROFILE` (its `HOME`), as the per-call replay does
  (`tools/lib/replay_os.py`, tests/golden/FORMAT.md). When the program a call starts is an MSYS
  one (`replay_os.msys_helper`, as the per-call replay decides: on Windows Git Bash's bash.exe or
  sh.exe, or any program beside msys-2.0.dll, whatever `--helper-kind` says, so a native helper
  behind an MSYS sh entry is covered too), its argv goes past the Windows command line when one of
  the scenario's own words would not pass it as it is (a quote, blank, glob or brace character, a
  newline, non-ASCII, an empty word, a leading `@`: `replay_os.msys_cmdline_safe`): NUL-separated
  in a file under the round's folder that the runtime's bash reads back and execs
  (`replay_os.msys_argv`, FX-09, as the per-call replay runs its records). The
  runner's own words before them (the program, the staged `$STORE`) are not checked:
  list2cmdline quotes a path with a blank. A call whose words all pass keeps its command line, so
  the processes a kill meets stay as they were; a killed caller (`kill_after_ms`, `kill_when`)
  whose words would need the file fails as a runner error, since its kill would meet the file's
  reader bash.
- It prints `PASS <id> (...)`, `FAIL <id> round <r>: <first failed assertion>` (up to 5 more
  lines indented; all of them with `-v`), `NOT RUN <id>: <reason>`, or `KNOWN RED <id>: <why> (it fails as expected: ...)`,
  then `SCENARIOS: PASS|FAIL (<n> pass, <n> fail, <n> not run[, <n> known red]; helper ...)`.
  Exit 0; 1 on a FAIL; 2 on a malformed scenario (`SCENARIO MALFORMED ...`). A `known_red`
  scenario is `KNOWN RED` only when every failure line matches one of its mark's `fails`
  patterns, and then every failure line follows, indented; a failure the mark does not name is a
  FAIL (`... but fails for another reason too: <that line>`, then every other line the mark does
  not name and every failure line, all printed without `-v` too), so a test
  environment that breaks a known-red scenario cannot hide behind the mark (S7). A
  `known_red` scenario that passes is a FAIL (`... but passes: drop the mark`).
- Every round fails when a hook logged that it could not read its payload (a `watch_error` row
  with `error_class` `payload` in `$WATCH/unknown.classic.jsonl`: not JSON, or no valid session
  id; the hook then exits 0 and does nothing), unless the scenario's `rows` check that file
  itself. S2 (five hook scenarios sent invalid JSON on Windows) would have shown at once.
- A call that a native build answers `<sub>: not yet ported` (alone on stderr, nothing on
  stdout, exit 70: the native helper's answer for a subcommand its build has no code for, R0b's
  `native/src/main.rs`) makes the scenario `NOT RUN` (`the native helper does not port <sub> yet
  ...`), from a caller or a setup `run`, so a native run counts only what the build ports: at
  an R0b build, which ports no subcommand, `scenarios-native` fails nothing for that reason.
  Only that exact answer for the call's own subcommand counts; Perl's missing-command text is
  `not implemented`, and under `--helper-kind perl` the answer is never NOT RUN.
  The fail-closed half: when the build should port `<sub>`, that answer is a FAIL (a subcommand
  lost from the build), not NOT RUN. `--ported LIST` names the subcommands it must port; without
  it, a run given `--round R` must port the slices of R and the rounds before
  it in every call a native or `cmd=` helper ran (a `cmd=` helper of no kind is held to the round
  as a native one is; Perl's answer is `not implemented`, so this costs a Perl helper nothing) (R1 slice A, R2 B, R3 C and D, R4 and RW E too; `SLICES` in `tools/lib/scenarios.py`, which
  a unit test holds to the port's table of slices, copied there, and to `tests/contract/cli.json`'s
  subcommands and `hook`; `measure` without `--compact` is slice D's). In a mixed
  run the round's slices bind every call that `--helper` or `--helper-b` ran but Perl's. With
  neither option the run has not said what the build ports, so every subcommand counts as
  ported and every such answer FAILs (fail-closed, as before the round gate). The kit's `scenarios-native` step passes `--round` with the round
  of the build it carries (R0b now; each slice's round sets it).
- An unported `hook` drains stdin and exits 0 (as Perl's does, hook mode never fails), so the
  runner cannot tell it is missing: a scenario that drives only `hook` carries round R3 (slice C)
  and is NOT RUN before it under `--round`: `postcompact-subagents-3`, `postcompact-two-sessions`
  and the two W-FS-2 ones. A scenario with a `hook` call and no round FAILs under an earlier
  native build that ports its other calls, unless its checks hold for a hook that does nothing:
  `pf-locale-quiet` (`hook` and `ident`; it checks only exit 0 and empty stderr) passes from R1,
  its `hook` half vacuous until slice C. `drawn-values` is NOT RUN by its `heal-check` (slice D, R3, with `hook`).
- `tools/check integration` runs it (X-port). `tools/check selftest` (X-tools) plants two
  faults through `stage_overlay`. First, a `lock::with` that skips `flock` must fail
  `lock-contention-8` (in 20 rounds: without flock the record loop still mostly works, so it is
  a race that one round catches about 9 times in 10) and `lock-held-no-record` (every time).
  Second, a `lock::with` that takes every record it finds for stale must fail `lock-record-live`
  (on macOS and Linux alike; the planted copy drops any `known_red` mark, so a mark added later
  cannot hide the probe).
- The runner is `tools/lib/scenarios.py` (python3, standard library only); its unit tests are
  `tools/lib/test_scenarios.py`. `tools/lib/export_words.txt` is the runner's own copy of what
  the report export writes, for the `account-word` need: the export's vocabulary and, for each
  scenario that needs account-word, the words of its reference export, written by
  `tools/lib/export_words.py` (with `tools/lib/export_words.pl`) from the repo's `plugin/helper`
  with a stand-in for every name the OS gives (`tools/lib/export_names.pm`: getpwuid, getpwnam,
  getlogin, uname's node name, Sys::Hostname, and `hostname`, `whoami`, `logname` and a `perl`
  that loads it first on the reference round's PATH). Run `python3 -B tools/lib/export_words.py
  --write` after a change to the export, its vocabulary or such a scenario. It writes nothing,
  failing closed, when the reference export holds a stand-in, a name this machine's OS gives
  (but one that is part of a word of the repo's text, which the stand-ins cover), or a word that
  neither `plugin/helper` nor the scenario's fixture (its setup, vars, env, sid and callers)
  holds: that is a leak to fix, never a list to rewrite (a word the export composes at run time
  must be in `plugin/helper`'s text as such). `ExportWords` reruns it, pins the file, holds the
  committed list to the same rules, and plants leaks that must stop it.
- **Adding a scenario file** changes `tests/vectors/json_roundtrip.jsonl`, which covers every
  `tests/**/*.json`. Run `tools/vectors-gen --write` and update the `json_roundtrip` count pinned
  in `tools/lib/test_vectors.py`, or X-port goes red.

## The scenarios

| Id | Covers | What it shows |
|---|---|---|
| `lock-contention-2` | W-LOCK-1 | 2 callers of one session at once, each running `save-copy` 3 times: seqs 1..6 once each, no `lock_stale`, the lock released (5 rounds) |
| `lock-contention-8` | W-LOCK-1 | the same with 8 callers: seqs 1..24 (5 rounds) |
| `lock-held-no-record` | W-LOCK-1 | the OS lock alone keeps a caller out: a holder that has locked but written no record yet gives `REFUSED: lock-timeout` after the 5 s wait. KNOWN RED under Git Bash's MSYS Perl (`known_red.windows`, P-W7: MSYS flock does not see the stand-in's LockFileEx hold, and no Perl rule covers a hold without a record, so it fails there for good, about 230 ms and a saved copy, measured on Windows); a native helper must pass it |
| `lock-holder-live` | W-LOCK-1 | the OS lock keeps a live holder's lock: the stand-in holds it the whole round, so the save stops at the OS lock (`lock-timeout`, no `lock_stale`, its record stays) and never reaches the record check. A second process reads the record while the lock is held (W-LOCK-1's test) |
| `lock-record-live` | W-LOCK-3, W-PROC-3 | a live holder's record is never broken (`lock.pm:5-7, :63-65`): the holder unlocks at once but keeps running and keeps its true record, so the save meets the record alone: `lock-timeout` after 5 s, no `lock_stale`, the record still the holder's. unix only; it runs on Linux too since identity.pm reads `/proc` field 22 (see Facts for R0b) |
| `lock-holder-killed` | W-LOCK-1, W-LOCK-3 | a stand-in holder killed after 400 ms while a save waits: the save takes over within its wait with one `lock_stale` row, reason `dead`. On Windows `lock-timeout` is allowed too (W-LOCK-3: the OS may release late); the PASS line gives the delay from the kill to the save's end. It `needs` `stand-in-hold`: NOT RUN under Git Bash's MSYS Perl, which sees neither the stand-in's LockFileEx lock (P-W7) nor its Windows pid (S6) and takes the lock at once, so there pass or fail was a race between the save's speed and the 400 ms kill (measured on Windows: the save ended after 234 ms, before the kill, or after 294-305 ms, so it passed). A native helper runs it on Windows; an MSYS Perl does once R1's W-LOCK-4 (b) rule makes it wait on an `impl` `native-win` record (then the need goes, with `lock-holder-live`'s `windows` mark: `test_stand_in_hold_need_goes_with_lock_holder_live_mark` fails when one goes without the other) |
| `lock-helper-killed` | W-LOCK-1, W-LOCK-3 | a real helper killed the moment the lock record names it (inside `lock::with`); the next save writes `lock_stale` reason `dead` and saves. A Windows run missed the kill 15 times in 15 tries under MSYS Perl; the runner now kills the tree in-process (no `taskkill.exe` start-up) and its FAIL line says how each try missed (below) |
| `lock-stale-start-time` | W-LOCK-3, W-PROC-3 | a record whose pid runs with another start time (a reused pid) is stale: `lock_stale` reason `start-time` at once |
| `append-interleave` | W-LOCK-2 | 8 writers x 12 rows of `log --json`, rows near the 4 KB limit: 96 whole JSON lines, every (writer, row) once |
| `claim-race` | | 2 `claim` calls at once on one nonce: one `CLAIMED`, one `TAKEN prompt.context`, one `resume_inject` row (5 rounds) |
| `auto-interrupt-race` | | 8 `auto interrupt` calls at once on one session's record of automatic work: 8 generations, none lost, and a continue due before them is stale (5 rounds; AT-CC-01) |
| `auto-reserve-race` | | 8 `auto reserve` calls at once, each for its own continue: one gets the place and its token, 7 answer `taken` (5 rounds; AT-CC-01) |
| `keep-warm-state-writers` | | 8 `log --stdin` calls at once, 10 keep_warm_start rows each: the session's cache state stays one valid JSON line and no temp file is left (3 rounds; 0.1.7 keep-warm, CACHE-02) |
| `report-name-clash` | | 12 `watch report` calls at once with no --out: each takes its own `<date>_watch-report[-n].md` by an exclusive create (3 rounds; RF-10) |
| `restart-claim-race` | | 2 `restart claim --bg` calls at once on one sent restart record: one `restart.claimed-<load>.json`, no `restart.json` (5 rounds; AT-RS-24) |
| `drawn-values` | | drawn values are drawn, not counted: 16 fallback `hook PreCompact` calls over 2 sessions (2 instances at once in one) give 16 distinct `dispatch/<8 hex>.json` names, and 8 sid-less `heal-check` calls 8 distinct `anon-<16 hex>.classic.jsonl` files (2 rounds). A per-session counter or two instances reading one state fail it; the redraw when `dispatch/<nonce>.json` exists is not reached (a `pending` PORT-DEBT.md row) |
| `postcompact-subagents-3` | | 3 `hook PostCompact` calls at once for 3 subagent compactions of one session: 3 distinct subagent copies, no MANIFEST, no main copy (2 rounds) |
| `postcompact-two-sessions` | | 2 sessions in one bucket, `hook PostCompact` at once in the same second: two copies whose names differ by sid8 (2 rounds) |
| `report-name-concurrent` | | 2 `watch report` calls at once with the default name: both exit 0, each prints its own `WATCH-REPORT`, two distinct files in `$WATCH/reports` (100 rounds). Binds both helpers since the 0.1.11 merge: Perl takes the name by an exclusive create (RF-10); before it, Perl's check-then-act pick lost the race within a few dozen rounds (`REFUSED: output folder not writable`) on the Mac (the release's RF-10), a race that cannot be marked known red without flaking; the native report picks its name atomically |
| `slow-child-term` | W-PROC-4 | TERM to the helper while it waits on a slow child (a `git` stub that sleeps): exit 143 and no child left 1 s later |
| `slow-child-hup` | W-PROC-4 | the same with HUP: exit 143, no child left |
| `checkpoint-queue-term` | W-PROC-4 | TERM to `checkpoint` while it waits for `queue_cmd` (a stub that sleeps): exit 143, no `queue_cmd` process left 1 s later |
| `wait-term` | W-PROC-4 | TERM ends a `wait` at once: exit 143, empty stdout |
| `wait-int` | W-PROC-4 | INT (Ctrl-C) ends a `wait` at once: exit 130, empty stdout |
| `wait-hup` | W-PROC-4 | HUP is not caught in `wait`: the helper dies by the signal (129), empty stdout; unix only |
| `skills-run-int` | W-PROC-4 | INT while the skills' own run routine (`skills::util::run`: no process group, no handler) waits on a slow `git` stub (`project init`): the helper dies by the signal (130), empty stdout, and the child runs on (`children_left`); unix only. It pins today's code so a native port with one run routine (143, the group taken along) cannot change it unseen |
| `w-proc-5-host` | W-PROC-5 | the helper's host is the runner's `$HOSTNAME` (hostname.exe's line on Windows, uname's node name elsewhere): two stand-in records of a holder that has ended, one naming `$HOSTNAME` and one another host; the save that meets the first takes it over at once (`lock_stale` reason `dead`), the one that meets the second leaves it (`lock-timeout` after 5 s, the record kept). The compare side only; `w-proc-5-host-written` checks the host the helper writes. Round R2 (save-copy, slice B) |
| `w-proc-5-host-written` | W-PROC-5 | the host the helper writes is the runner's `$HOSTNAME`: `hook SessionStart` writes its live record `$ROOT/.sessions/by-pid/<pid>-<lstart>.live-<sid8>.json` (sessions.pm write_live) with `"host":"$HOSTNAME"`, so a port whose written host differs from the host it compares fails this or `w-proc-5-host`. Round R3 (hook, slice C) |
| `w-path-6-long-path` | W-PATH-6 | a save under a path over 300 characters (a pinned bucket 24 folders deep): save-copy prints it as `~/.claude/handoffs/<the deep bucket>/compact/<name>` and logs it as `rel_path`, and prev-copy reads it back and prints the same; on Windows the runner's own read of the long path is left out (`expect_on.windows`: Python reads past 260 characters only with LongPathsEnabled 1); the round's cleanup removes the deep tree by the `\\?\` form there (replay_os.remove_tree), so with LongPathsEnabled 0 too. Round R2 (save-copy) |
| `w-fs-7-devices` | W-FS-7 | the random source, the null device and the account name with the real programs, on every OS: 4 nonce draws in one session at once give 4 distinct dispatch names; the real git's `fatal: not a git repository` stays off the helper's stderr (util::run, skills::util::run); `report` withholds the one rows file that holds the account name the OS gives (`$ACCOUNT`) and only that one: exactly one `WITHHELD` line and exactly one `FILES` line naming README.txt, manifest.json, config.json, probes.json, sizes.json and `rows/` of 1 session (`stdout_line_count`: the other session's rows reach the zip), one `report_withheld` row, file_kind rows, reason identity, one zip in `$WATCH/reports` (the round's HOME has no Downloads folder), and the runner's own account check after the round, which can only add FAIL lines. `needs` `account-word` (NOT RUN, decided before the run by the runner's own words alone, never by the staged plugin, where the account name is not a word the export keeps, `root` among them, is made of hex digits and 8 or fewer long, or is part of a word this scenario's export writes whatever the OS names are, by its reference export in `tools/lib/export_words.txt`, written with a stand-in for every name the OS gives and never when that export holds one: `mark` of marker_line, `test` of test_mode, `sess` of the README's session, `chain` and `tags`, fields of the hook's dispatch rows that the schema drops into the manifest; `user`, `home`, `work` and `mary` run). Round R4 (report, slice E) |
| `w-fs-7-child-null` | W-FS-7 | each run routine's child (util::run, skills::util::run, the export's `_run_capture`) gets the null device as stdin and stderr: `git` and `hostname` stubs log, at each start, whether their stdin and their stderr are the null device (`test -ef /dev/null`), keep their stdin and write to stderr, while each call has a text on its own stdin; `$TMP/children.txt` must hold `git: stdin null`, `git: stderr null`, `hostname: stdin null` and `hostname: stderr null` and no `: stdin other` or `: stderr other`, so an inherited, empty-pipe or closed stdin and an inherited or closed stderr each fail it, and no kept stdin may hold the caller's text. Runs on unix only (it also needs path_prepend stubs). Round R4 (report) |

On Windows `w-fs-7-child-null` prints `NOT RUN` (runs on unix only; it also needs path_prepend stubs;
R0b's `__test proc_run` lines check the child's NUL there), and so do `slow-child-term`, `slow-child-hup`, `checkpoint-queue-term`, `wait-term`,
`wait-int`, `wait-hup` and `skills-run-int`: the first three need a Windows
sleeper stub, which a follow-up writes (not yet written), `wait-hup` and `skills-run-int` are
unix only (Windows has no HUP, and the second needs the stub and an INT), and the INT
and HUP ones and the `wait` ones need a signal the helper can catch (W-PROC-4: inside `util::run`
Ctrl-C, Ctrl-Break and close all give 143; in `wait` Ctrl-C gives 130 and Ctrl-Break or close
143; anywhere else Ctrl-C gives 130 and Ctrl-Break or close 143), while the runner has only
TerminateProcess there.
Once the stub exists, `slow-child-term` and `checkpoint-queue-term` check on Windows only that
no child is left after TerminateProcess (the Job Object rule; `expect_on.windows`), not the
exit code.

Port fixes (`tests/contract/cli.json` `port_fixes`: rulings that make the native helper differ
from Perl). Each fails on Perl for the reason its `known_red` gives, so a Perl-only run prints
`KNOWN RED`; a fix Perl has gained (`perl_has`: PF-14's five since c341efa1) carries no mark and passes on Perl. Each mark names `unix` and `windows`: the `windows` one says that Git Bash's MSYS Perl
runs the same Perl code, and gives the unix failure lines as its `fails`, which no Windows run has
shown in full yet [I: a Windows run printed only a known-red scenario's first line], so a Windows run where MSYS Perl
passes one drops that mark, and one where it fails otherwise shows every line; with `--helper native` or `cmd=...` the mark does not apply and the scenario must pass.
`pf-locale-quiet` has an `expect_on.windows` of its own: Git Bash's bash.exe, which runs the sh
shim, prints its own `setlocale` warning at start-up under a locale the system lacks, before any
helper code, so on Windows each call's stderr may hold that warning and nothing else.
`pf-git-optional-locks` is NOT RUN on Windows (its `git` stub goes on PATH through `path_prepend`,
below).
A Perl change that lands the fix makes the scenario pass under Perl, which fails the run (`drop the
mark`). `tools/contract-cli --check` checks that each fix names its scenarios and each scenario
names its fix.

| Id | Fix | What the native helper must do |
|---|---|---|
| `pf-git-optional-locks` | PF-1 (fix 1) | every git child gets GIT_OPTIONAL_LOCKS=0 (a `git` stub logs it for locate, begin and evidence --clone; Perl's `locate` logs `GOL=unset`) |
| `pf-trailing-newline` | PF-2 (fix 2) | an argument ending in a newline is `usage: an argument ends with a newline`, exit 64, nothing written: no row file, once marker or session folder under the log folder, no dispatch, handoff-turn or staging file (dispatch --nonce, ident --sid, handoff-turn's verb, begin --topic) |
| `pf-strict-forms` | PF-3 (fix 3) | an args subcommand refuses an unread positional and an empty `--k=`; `--k ''` stays unset (ident; dispatch's stray word, no dispatch file) |
| `pf-ascii-digits` | PF-4 (fix 3) | receipt's `\d` forms refuse non-ASCII digits (U+0663, U+FF11) |
| `pf-save-copy-folder` | PF-5 (flaw 1) | `save-copy --from <folder>` is `usage: --from cannot be read`, no copy |
| `pf-since-real-dates` | PF-6 (flaw 2) | `--since 2026-02-31`, `2026-13-01` and `2026-02-29` are refused with the usage text (report, watch report); `2026-02-28` and the leap day `2028-02-29` are taken; `watch_ok` starts after `watch` (`after`), since two `watch report` calls started together clash on the one default report name under Perl (`REFUSED: output folder not writable`, exit 73; within a few dozen rounds on the Mac; `report-name-concurrent` holds the native report to an atomic name pick) |
| `pf-run-ms-deadline` | PF-7 (flaw 3) | a child's 2000 ms limit is 2000 ms: a git that answers about the folder `fast` after 1.5 s is waited for, one about `slow` after 2.5 s is not, whichever call asks (needs native: Perl's result depends on the start's fraction of a second, so it prints `NOT RUN` under Perl) |
| `pf-unset-values` | PF-8 (flaw 4) | `--log-dir '${foo}'` counts as not given (default log folder), as in the getopt rule |
| `pf-begin-pin-lock-held` | PF-9 (flaw 5) | begin's `ownership.pin_lock` is `held` while a live stand-in holds the pin lock, `stale` for a holder whose record has another start time, `free` without a lock file |
| `pf-locale-quiet` | PF-10 (flaw 6) | no locale warning on stderr under LC_ALL=xx_YY.UTF-8 (`hook Stop` is quiet in Perl already; `ident` is not) |
| `pf-cw1-no-sid` | PF-11 (CW-1) | `status` without a session id (missing, empty, spaces only, unsubstituted, a bare `CLAUDE_*` name) or with a placeholder id prints `session: unknown (no session id); ...` and the store-wide lines and writes nothing; reconcile, checkpoint and ident refuse with the reason |
| `pf-cw1-skills-no-sid` | PF-11 (CW-1) | begin takes an empty or placeholder --sid as none: a fresh `anon-<16 hex>` marked degraded, never the given placeholder; pin without a record is `REFUSED: no-session` |
| `pf-lone-surrogate-readers` | PF-12 (T11-Q3) | a lone surrogate escape in paths.jsonl (skills reader) prints as the bytes of U+FFFD in begin's tmp_candidates |
| `pf-watch-roots-guard` | PF-14 (H-1) | in a home folder that is a git work tree (dotfiles; nothing ignored), `hook PostCompact` and `hook Stop` write nothing under the refused default handoff root: no `$ROOT`, nothing under `$HOME/.claude`. Perl wrote the watcher's rows, offsets, cache and fingerprints under `<handoff_root>/.watch` until the release's fix (v011-roots-guard, in Perl since c341efa1: PF-14 has `perl_has`, and the five `pf-watch-roots-guard*` scenarios pass under Perl with no known red mark for it). On Windows `pf-watch-roots-guard-logdir` and `-no-fallback` are KNOWN RED under Git Bash's MSYS Perl for another reason, R1: their `log_dir` is a `C:\...` path, which Perl's clean_path joins to the cwd (`known_red.windows`, a Perl-on-Windows limit). A port that only drops the fallback passes it; the next two pin the guard |
| `pf-watch-roots-guard-logdir` | PF-14 (H-1) | the same dotfiles home with `log_dir` outside any work tree: core keeps its rows there, but the refused handoff root stops the watcher (no offsets, watch-cache or fingerprints in `log_dir`), and `status` says `Watcher: writes nothing (handoff_root: root-in-git)` |
| `pf-watch-roots-guard-no-fallback` | PF-14 (H-1) | `log_dir` inside a work tree that does not ignore it, the default store ok: core passes `<handoff_root>/.watch`, and the watcher still writes nothing in either folder; `status` says `Watcher: writes nothing (log_dir: root-in-git)` |
| `pf-watch-roots-guard-unchecked` | PF-14 (H-1) | a dotfiles home that ignores `.claude/`, `log_dir` outside any work tree, and a `git` stub whose first `check-ignore` about the handoff root (named on the command line, or on stdin for a root not made yet) takes 4 s: the first `hook PostCompact` reads `handoff_root: root-unchecked` and the watcher writes no postcompact row, the second checks again and writes one (a port that takes root-unchecked as ok writes 2, one that keeps the refusal writes 0; unix only) |
| `pf-watch-roots-guard-cli` | PF-14 (H-1) | in the dotfiles home `watch prune`, `watch report`, `watch report --export` and `report` print `REFUSED: log_dir: root-in-git`, exit 3, `report --dry-run` and `watch report --out <file>` run (exit 0), nothing appears under `$ROOT` (round R4, slice E) |

Written now, run later (each prints `NOT RUN` with its reason here):

| Id | Covers | Runs |
|---|---|---|
| `w-lock-4-native-meets-perl-record` | W-LOCK-4 (b, c) | Windows, the native helper alone (round R2: its contender is `save-copy`, slice B; `--helper cmd=<the .exe> --helper-kind native`): the Perl holder is a record that a stand-in writes. NOT RUN under a Perl helper |
| `w-lock-4-native-foreign-age` | W-LOCK-4 (c) | Windows, RW: a stand-in record and a native save, no MSYS Perl; it waits on RW's review of the age rule |
| `w-lock-4-perl-meets-native-record` | W-LOCK-4 (b) | Windows, RW: a stand-in `native-win` record and an MSYS Perl save, no native helper; Perl's half ships in R1 |
| `w-lock-4-perl-killed-native-waits` | W-LOCK-4 (c) | Windows, RW: MSYS Perl and native side by side |
| `w-lock-4-native-killed-perl-waits` | W-LOCK-4 (b) | the same |
| `w-fs-2-replace-while-open` | W-FS-2 | Windows (round R3: `hook` is slice C's; Perl runs it today): a reader that opens as the rule says (read, write and delete sharing) does not stop the replace; `--all-os` runs it on unix, where a rename over an open file always works. KNOWN RED under Git Bash's MSYS Perl (`known_red.windows`: last-stop keeps the old time; whether the rename was refused or the hook wrote nothing is open) |
| `w-fs-2-foreign-reader` | W-FS-2 | Windows (round R3, as above): a reader without delete sharing held for the whole round; the replace cannot land, so hook Stop exits 0 quietly after its 500 ms retry and the old time stays. `--all-os` on unix fails it by design (the rename works there). KNOWN RED under Git Bash's MSYS Perl, which has no retry (`known_red.windows`: hook Stop ends after about 190 ms) |

The W-LOCK-4 files hold the contract's proposed rule (`rule`): if RW changes the rule, they change
with it. Four of them stay RW, each for its own reason: the two killed-holder files need an MSYS
Perl and the native entry side by side on one Windows machine (the runner's two-helper invocation
is RW work); `w-lock-4-perl-meets-native-record` needs an MSYS Perl (and no native helper) that
honours `impl`, which R1 ships; `w-lock-4-native-foreign-age` needs only the native helper, but its
age rule waits on RW's security and correctness review. Their `round` (`RW`) keeps all four NOT
RUN: the runner leaves a scenario written ahead for a later round NOT RUN unless `--round` names
that round, so `needs` say only what each needs (`native` for `w-lock-4-native-foreign-age`,
`msys-perl` for `w-lock-4-perl-meets-native-record`, both for the killed-holder pair). With
`--round RW` on Windows the first runs under `--helper-kind native`, the second under
`--helper-kind perl`, and the pair stays NOT RUN until the runner has a two-helper invocation there.
`w-lock-4-native-meets-perl-record` needs only the native helper, since its Perl holder is a record
that a stand-in writes: it is the end-to-end Windows check of rule (c) from round R2 (its
contender is `save-copy`, which slice B ports; R0b checks rule (c) through the native lock test
surface with a fixture record), run with
`--helper-kind native`, and NOT RUN under a Perl helper (`--helper-kind perl`), which would break
the dead-pid record by design. Its foreign record names a pid that has ended (`$DEAD_PID`) and
no start time, so a native helper that checked the pid anyway would break it and fail. The two
killed-holder files kill on the record's form (`kill_when` `lock_record`), not on a pid match,
and kill the whole process tree: under bash.exe and the shim the entry's pid is not the
helper's, and MSYS `$$` is not a Windows pid.

## Golden case steps

| Case step | Scenario |
|---|---|
| AT-C-05 step 1 (parallel `log`) | `append-interleave` |
| AT-C-06 step 1 (parallel `claim`) | `claim-race` |
| AT-M4-07 step 1 (parallel `hook PostCompact`, subagents) | `postcompact-subagents-3` |
| AT-M5-03 step 1 (parallel `hook PostCompact`, two sessions) | `postcompact-two-sessions` |
| AT-M5-04 step 3 (parallel `save-copy`) | `lock-contention-2` |
| M1-sessionstart-budget step 2 (TERM while queue_cmd runs) | `checkpoint-queue-term` |
| HT-WA-07 step 10 (SIGTERM) | `wait-term` |
| HT-WA-07 step 11 (SIGINT) | `wait-int` |
| AT-RS-14 (helper part), AT-RS-22, AT-RS-24, AT-RS-41, AT-RS-42 step 68 (parallel `restart claim`) | `restart-claim-race` |
| AT-CC-01 step 1 (parallel `auto interrupt`) | `auto-interrupt-race` |
| AT-CC-01 step 4 (parallel `auto reserve`) | `auto-reserve-race` |
| CACHE-02-keep-warm-state step 37 (parallel `log --stdin`) | `keep-warm-state-writers` |
| RF-10 (watch report picks its file name by exclusive create) step 3 (parallel `watch report`) | `report-name-clash` |

## Not covered, and why

- **KILL during a slow child (unix).** The Perl helper takes its child's process group along on
  TERM, HUP or INT (`util.pm` `run`), not on KILL, which no process can catch: the child (in its
  own group, `setpgrp`) runs on until its own end. With the scenario's signal set to KILL, Perl
  fails it (`child pid ... still runs 1000 ms after the helper ended`). `slow-child-term` uses
  TERM; whether native must do better on unix is an open question.
- **A real helper paused inside its lock.** The helper has no seam that holds it inside
  `lock::with`, and the scenarios change nothing under `plugin/helper/`. So `lock-holder-killed` uses the
  runner's stand-in holder (deterministic), and `lock-helper-killed` kills a real helper the
  moment its record appears (a round where the call ends first is retried; the save is given a
  1 MB body so its time inside the lock is long enough to catch).
- **The record rule on Windows.** `lock-record-live` is unix only: a stand-in record on Windows
  has no start time, and W-LOCK-4 (c) makes a native helper wait on a record without `impl`
  anyway, so it would pass for the wrong reason there.
- **Lock users other than seq.lock and the log append.** Every lock scenario runs `save-copy`,
  `log` or `hook Stop`. These lock primitives have no concurrent scenario, so R0b ports
  them with none:
  - the blocking `slot.lock` with no owner record (`sidecar.pm:57-58`);
  - the non-blocking `open_locked` that skips when busy (`watch/io.pm:247`);
  - watch `append_row` (`watch/io.pm:153`);
  - `reconcile.lock` with `wait_ms` 300 (`reconcile.pm:310`);
  - the skills lock that answers `REFUSED: pin-locked` (`skills/core.pm:146`).

## Facts for R0b

- **Linux start times: `/proc` field 22.** The contract (W-PROC-1) and `identity.pm`'s own
  comment say `/proc/<pid>/stat` field 22 (start ticks) plus btime, and the `_proc_stat`
  pattern (`identity.pm:31`) reads it since main's bfaccb3, which the port carries. Before it the
  pattern skipped 18 fields after the ppid, so its last group was field 23, vsize in bytes, and
  `start_time` returned btime + vsize/HZ. Measured then in Docker (node:20, perl 5.36, HZ 100):
  for a `sleep`, `ps -o lstart` and btime + field 22 agreed, while `identity::start_time` read
  35 minutes early; for a perl holding 50 MB it gave a time about 12 days later. So
  Linux Perl read a live holder's true record as start-time stale (`lock-record-live` was
  `known_red` on Linux: `Saved copy` after 67 ms, one `lock_stale`); with the fix it passes on
  Linux (node:20 in Docker), and the mark is gone. The native helper reads field 22 too (a
  ruling of the port): a reader of field 23 next to Perl reading field 22 would agree
  on no live process. A Linux record written by Perl from before the fix holds btime +
  vsize/HZ; both helpers now judge it as another process's (ended, S-17;
  `identity.pm:114-120`).
- **macOS start times** come from `ps -o lstart` in the C locale, read in the helper's TZ. The
  stand-in writes the same, so `lock-record-live` checks the record rule there.
- **Windows stand-in holders.** A stand-in that takes the lock (`primitive` `flock`, which is
  LockFileEx there) writes `"impl":"native-win"`, as a native Windows helper does (W-LOCK-4 b),
  unless its `record` sets `impl` (null: none).

## Format

One JSON object per file; `id` equals the file name. Unknown keys are refused.

| Key | |
|---|---|
| `id`, `note`, `covers` | name, what it shows, the contract items (W-*) it tests |
| `golden` | the golden case steps it stands for: `"<case id> step <n>"` (steps from 1, as run.pl numbers them) |
| `runs_on` | `unix`, `darwin`, `linux`, `windows` (default: all) |
| `needs` | what the scenario needs, never its round: `native` (a native helper: `--helper native`, or `cmd=` with `--helper-kind native`), `msys-perl` (Windows with Git Bash's Perl: `cmd=<bash.exe> <the sh shim>` with `--helper-kind perl`; with `native` too, both side by side, which the runner cannot do on Windows yet), `console-signals` (a signal the helper can catch: NOT RUN on Windows for now; a caller with `signal` INT or HUP implies it), `stand-in-hold` (a helper that sees a live stand-in's hold, its OS lock or its record's pid: NOT RUN on Windows under Git Bash's MSYS Perl, which sees neither, P-W7 and S6; for a scenario whose result there would be a race, not a failure: `lock-holder-killed`), `account-word` (decided before the run by the runner's own words alone, never by the staged plugin and never after the run. Those words are written with a stand-in for every name the OS gives, and their generator writes nothing when the reference export holds a stand-in, a name the OS gives or a word the repo's text lacks (the runner note above), so a fault of the helper that writes a name the OS gives stops the list being written, and with the committed list a fault of the helper under test, in any of the round's calls, can only FAIL. Before the run: `$ACCOUNT` must be a word the export carries as itself, 4 to 32 of a-z, 0-9, `_` and `-` from a letter (watch/export.pm's word class and IDENTITY_MIN), none of the words its identity scan leaves out (`tools/lib/export_words.txt` `[vocabulary]`, the brand and the OS name and architecture: `root`, the account of a node:20 container, `main`, `mod`, a settings key), not made of hex digits and 8 or fewer long (a hash, nonce, sha256 value or install id could hold it by chance; a longer one, such as a container's 12-hex host name, runs), and part of no word the scenario's export writes whatever the OS names are, since the scan is a case-folded substring search (identity_hits): the words of its reference export (the `[scenario <id>]` section of `tools/lib/export_words.txt`: `tools/lib/export_words.py` runs the scenario's own round with the repo's `plugin/helper` up to its `report` call, with a stand-in for every name the OS gives, and builds the export of that `$WATCH` with the repo's watch::export, so it holds the README, manifest, config, probes and sizes words, the rows' field names and word values, and every field name an earlier call wrote that the schema drops into the manifest, as `chain` and `tags`; each run of a-z, 0-9, `_` and `-` from its first letter, 4 characters or more, no hex value; the brand as `{brand}`), the OS name and architecture and the plugin version, which the manifest states; each other name the OS gives that the scan keeps (the user database's real-name words and home folder; on Windows the display name, taken to be what an MSYS getpwuid gives [I: not checked on Windows; MSYS2's default gecos may differ]; USER and LOGNAME; the host name, its short form and `hostname -s`) must be neither; a name with another character (a path, a dotted host name) is part of no word, so it is never predicted. Each NOT RUN names the word (`'mark' is part of 'marker_line'`), and for a name other than the account name what it is, never the name; a uid with no entry in the user database (a container's bare `--user` uid) is NOT RUN. After each round, only FAIL lines, naming the file: every `WITHHELD ... (identity` line of a report but the one rows file, a manifest the report refused for identity, each file of a report zip that holds a name the OS gives, by the scan's own rule, which the export should have withheld (a scan that misses a leak: the zip each report call's `REPORT` line names, which must lie in the round's folder, and any zip in `$WATCH/reports`), such a name in the zip's own file name (then shown by its folder alone), its comment or a member's comment or extra field, and a report call that exits 0 with no zip the runner can read. So `mark`, `test`, `sess`, `chain`, `tags`, `root` and `cafe` are NOT RUN, while `alice`, `user`, `home`, `work` and `mary` run; a word list that cannot be read or has no section for the scenario is that scenario's runner error: `w-fs-7-devices`) |
| `round`, `rule` | for a scenario written ahead: the first round whose run holds it with the native helper, that is the round whose slice ports the subcommands it drives, or a later one that its rule or the runner waits on (`RW`); not the round of the contract item it covers (`tests/contract/platform.json` gives that). Its first word is a round of the port (`R0a`, `R0b`, `R1`, ..., `RW`); the runner leaves it NOT RUN when that round comes after `--round`, by default only `RW`, whatever the helper. The rule it holds |
| `known_red` | `{"<os>": {"why": "<why Perl fails it there>", "fails": ["<regex>", ...]}}`: Perl fails it on that OS for a known reason, in the way `fails` says: each failure line (without the first line's `round <n>: `) must match one of the patterns (a search); `unix` means macOS and Linux, as in `runs_on` and `expect_on`, so Git Bash's MSYS Perl on Windows needs its own `windows` mark. In a Perl-only run there (no `--helper`, `perl`, or a `cmd=` helper with `--helper-kind perl`; no `--helper-b`) such a failure prints `KNOWN RED` and does not fail the run; a failure line no pattern matches, or a pass, fails it |
| `sid`, `now`, `tz`, `env`, `path_prepend` | as `tests/helper/run.pl`: the session id (default `11111111-2222-4333-8444-555555555555`), STORE_TEST_NOW, TZ (default UTC), extra env (null unsets), PATH entries before `/usr/bin:/bin:/usr/sbin:/sbin`. On Windows the runner keeps the system PATH (and passes on `SYSTEMROOT`, `COMSPEC`, `PATHEXT`, `WINDIR`, `PROCESSOR_ARCHITECTURE` and `PROCESSOR_ARCHITEW6432`), so a scenario with `path_prepend` is NOT RUN there: no stub has a Windows form yet |
| `vars` | more placeholders: a string, or `{"repeat": "<text>", "times": n}` |
| `stage_overlay` | `{"<path under plugin/>": "<file, relative to the scenario>"}`: a staged plugin with those files replaced (the planted fault) |
| `rounds` | how many times the whole scenario runs, each in a fresh temp root (default 1) |
| `setup` | `{"mkdir": P}`, `{"write": P, "text"\|"json"\|"lines", "mode"}`, `{"stub": P, "kind": "sleeper", "seconds": n, "pidfile": F}` (an executable that appends its pid to F, then sleeps; unix only so far), `{"run": [argv], "exit": n}` (a helper call). A plugin option is a `write` of `$HOME/.claude/settings.json` with `{"pluginConfigs": {"$BRAND@m": {"options": {...}}}}`, as run.pl writes options |
| `callers` | below |
| `expect`, `expect_on` | below; `expect_on` `{"<os>": {...}}` replaces `expect` on that OS (`darwin` or `linux` before `unix`) |
| `report_delay` | `{"from_kill": <caller>, "to_end": <caller>}`: the PASS line gives the ms from the one's kill to the other's end (min/median/max over the rounds); never fails |

The home rule (tools/lib/isolate.py): the round's `$TMP` is the one place a scenario may make the
runner or a helper call write. A setup `mkdir`, `write`, `stub` and its `pidfile`, a stand-in's
`hold` lock and `open` file and a `peek` file must lie in it (by their text and their real path);
the runner's own writes there (a setup `write`, a `stub`, a stand-in's lock) open no link at their
last part and check that the file opened is the one at its real path, with no hard link out. Every
start (a setup `run`, a caller, a peek) gets the checks the per-call replay gives its records
(`isolate.start_problems`): no `HOME`, `USERPROFILE`, `XDG_CONFIG_HOME` or `CLAUDE_CONFIG_DIR`
outside `$TMP` (a scenario's or a caller's `env` naming another home), no write root outside it (a
handoff root, a log folder, a `--root`, the launcher's `STORE_RECORD_NOTE`), no value or argv word
in a real home or its `.claude` or `.config` (a relative one read from the call's cwd as the helper
reads a path; the runner's own staged plugin is read only and no refusal), no link out of it. Such a
scenario fails with `refused by the home rule` before anything starts. On macOS every helper call
and setup run starts in the OS write sandbox (sandbox-exec), writable in `$TMP` alone (its stubs
run; `/bin/ps` starts outside it), and a round ends by killing every process its sandboxes left;
on Linux and Windows `$TMP`'s tree is checked before each start too (every link in it resolves
inside it, every folder in it can be listed). `$TMP` and the round's folder are pinned when the
round makes them (`isolate.pin_root`: a real folder and its identity): a check of any path in
them refuses once either is no longer that folder (removed and a link put in its place), and on
macOS the sandbox denies a write to `$TMP`'s own entry, so a call cannot remove it at all. Where
the helper runs outside the sandbox (Linux, Windows), what a setup run starts is code the scenario
controls (an executable a setup `write` puts on its own `path_prepend`, which the launcher's
`command -v perl` finds) and it runs with no OS write sandbox: the home rule holds what the runner
itself writes and starts, not what such code writes. A call's stdin, stdout and stderr files are the
runner's own: they lie beside `$TMP` (`io/`), out of a call's reach, each a fresh name. A pid that
a `no_children` or `children_left` pidfile names is killed afterwards only when it carries the
round's sandbox mark (macOS) or the run's mark in its environment (Linux); else the run prints
`# left running: pid N ...` and leaves it (on Windows always).

Placeholders in every string but the regular expressions (`stdout_re`, `stdout_lacks_re`, the keys of
`stdout_line_count`, `stderr_re`, `distinct` and a mark's `fails`, where `$` is the anchor): `$TMP` (the round's root), `$HOME` (`$TMP/home`), `$ROOT`
(`$HOME/.claude/handoffs`), `$WATCH` (`$ROOT/.watch`), `$SID`, `$SID8`, `$HOST` (the stand-in's own
record host: `socket.gethostname()` on Windows, uname's node name elsewhere), `$HOSTNAME` (W-PROC-5's
host: on Windows the one line `hostname.exe` prints; when it fails or prints anything but one ASCII
word, that scenario FAILs with a `runner:` line and the run goes on; elsewhere `$HOST`), `$ACCOUNT` (W-FS-7's account name as the OS gives it, lower-cased: getpwuid
on unix, GetUserNameW on Windows), `$PLUGIN` (the staged plugin), `$BRAND`, `$STORE` (its
launcher), `$DEAD_PID` (a pid that ran and has ended; a record `pid` given so is written as a
number; not the helper runner's `$DEAD_PID{N}`, tests/helper/run.pl: N, moved off live pids; `$DEAD_PID`, `$HOSTNAME` and `$ACCOUNT` are filled only in a scenario that names them),
the `vars`, and per call `$K` (the instance,
from 1 within a caller), `$N` (the instance, from 1 across all callers, stand-ins included) and
`$I` (the repeat, from 1). `${K:02}` pads to 2 digits. In a text a helper reads that is JSON
(a caller's or a setup `run`'s `stdin_text`, or a setup `write`'s `text` or each of its `lines`,
when it parses as JSON or as JSON lines) every value goes in JSON-escaped, so a Windows path's
backslashes keep a hook payload valid JSON, as Claude Code sends it (`"cwd":"C:\\Users\\..."`);
on unix a path reads the same either way. A setup `json` is written with json.dumps already.

A caller is one of:
- `{"argv": [...]}`: a helper call. `count` (instances started together), `repeat` (calls one
  after the other in each instance), `start_ms` (after the stand-ins are ready), `after` (start
  when the named caller has ended), `stdin_text`, `env`, `cwd`, `helper` (`perl`, `native`,
  `msys-perl`: this caller's helper, for the W-LOCK-4 files), `kill_tree` (a kill goes to the
  call's process tree: on unix the call leads its own process group and the signal goes to the
  group; on Windows the process tree, as below);
- `{"hold": {"lock": P, "record": {...} | false, "primitive": "flock" | "none", "release_after_ms": n}}`:
  the stand-in lock holder. It locks P as the contract says (flock(LOCK_EX); on Windows the
  file opened with read, write and delete sharing and LockFileEx on one byte at 2^62, W-LOCK-1;
  `none` takes no lock), writes the owner record (its own pid, `pid_lstart` its true start time
  in the contract's form: `/proc` field 22 plus btime on Linux, `ps -o lstart` elsewhere,
  in the scenario's TZ; host, ts; on Windows `impl` `native-win` when it takes the lock; then
  the `record` keys over them; `false`: no record), and waits. With `release_after_ms` it
  unlocks then but keeps its record and keeps running;
- `{"open": P, "share": "rw" | "rwd"}`: the stand-in reader: P open for reading until the round
  ends. On Windows `share` is its share mode: read and write (`rw`, the default, as Python opens
  files there), or read, write and delete (`rwd`, the form W-FS-2 asks readers to use);
- `{"peek": P}`: a second process that reads P once (on Windows with read, write and delete
  sharing), prints its bytes and ends 0; with `start_ms` it reads while a stand-in holds the
  lock. Its own `exit` default is 0, whatever `expect.exit` says, and `stdout_count` skips it.

Any caller can be killed: `kill_after_ms` (from its own start), or for a helper call
`kill_when`:
- `{"lock_holder": P}`: the moment the record in P names its pid. For an MSYS entry (on
  Windows a `cmd=` helper of kind `perl`: bash.exe and the sh shim) the record holds Perl's MSYS
  `$$`, never the Windows pid the runner started (S4), so there it takes the first
  record with a pid and no `impl` (only the one call it watches may write P meanwhile) and
  kills the call's whole tree (ending bash.exe alone leaves Perl running). On Windows a tree
  kill runs in the runner's own process, since `taskkill.exe`'s own start-up can outlast an
  MSYS Perl's lock hold: while kill_when polls, `replay_os.TreeWatch` keeps the
  call's process tree listed with open handles (a snapshot every 20 ms on its own thread), so a
  hit costs only TerminateProcess on those handles, the deepest (perl.exe) first, then a sweep for
  a process started since (`replay_os.terminate_tree` is the same kill with no watch before it).
  taskkill runs only when that cannot be done: the processes cannot be listed, the call's own
  process was not ended, or the in-process code raised anything (its ctypes calls have run on no
  PC yet); the FAIL line counts those kills apart;
- `{"lock_record": {"file": P, "impl": <value or null>}}`: the moment the record in P has a pid
  and that `impl` (null: no `impl`), for an entry whose pid is not the helper's;
- `{"file_nonempty": F}`: the moment F is not empty (a child it runs has started).

A record kill counts only if the record is still there after the death; a round where the
trigger does not land is retried, up to 5 times the round count. When the tries run out the
FAIL line says how each missed: no matching record while the call ran, or the call had left
the lock when the kill landed, the kills' own time in ms (min/median/max) and, for a Windows
tree kill, how many processes each ended (one: it never reached Perl below bash.exe) and how
many fell back to taskkill. `signal` is `KILL` (default),
`TERM`, `INT` or `HUP`; on Windows every signal is TerminateProcess. A killed process is
reaped at once: a zombie would still read as alive.

`expect`:
- `exit` (default 0, or a list), `stderr_empty` (default true): every helper call not killed;
- `callers`: `{"<name>": {"exit", "stdout", "stdout_re", "stdout_lacks_re", "stdout_line_count", "stdout_has_bytes",
  "stderr", "stderr_as", "stderr_re", "stderr_empty", "killed": true, "exit_after_kill", "min_ms", "max_ms",
  "record_of"}}`.
  `stdout_re`, `stdout_lacks_re` and `stderr_re` search the output decoded as UTF-8 (an invalid
  byte reads as U+FFFD, so a `�` in a pattern also matches any invalid byte) with `^` and `$` at
  every line: they bound a line, not the whole output. `stdout_lacks_re` must not match stdout;
  `stdout_line_count` `{"<regex>": n}`: exactly n lines of stdout (decoded so too) hold a match of
  the regex (`{"^WITHHELD ": 1}`: one such line and no other; the FAIL line shows the lines found);
  `stderr_re` must match stderr (set `stderr_empty` false with it). `stdout` and `stderr` are the
  whole output, byte for byte after the placeholders are filled (`"usage: ...\n"`: a refusal that
  prints anything more, such as a panic trace, fails). `stderr_as` names another helper caller
  (by its `name`): the stderr must equal that caller's byte for byte (a refusal that must be
  the same usage error another input gets, whatever that text is). `stdout_has_bytes` is a list of lower-case
  hex strings, each a byte run the raw stdout must hold (`efbfbd` is U+FFFD as UTF-8, which no
  other invalid byte passes). For a killed call only `exit_after_kill` and the
  `stdout_re`, `stderr_empty` and `max_ms` written in its own entry are checked. `record_of`
  `<hold stand-in>`: the caller's stdout (a peek's) is a JSON record naming that stand-in's pid;
- `stdout_count`: `{"<regex>": n}`: how many calls (not killed, not peeks) print a matching stdout;
- `files`: `[{"path": <glob>, "count"|"min"|"max", "lines", "json_lines", "mode", "contains", "lacks",
  "empty", "distinct": "<regex with one group, on the file name>"}]` (`contains` and `lacks` are lists
  of texts each matching file must hold or must not hold);
- `rows`: `[{"file", "ev", "fields", "count"|"min"|"max", "distinct": [field...]}]`; every line of
  the file must be a whole JSON object ending in `\n` (a torn or merged row fails);
- `no_children`: `{"pidfile": F, "grace_ms": n}`: no pid in F runs n ms after the round;
- `children_left`: `{"pidfile": F, "grace_ms": n}`: every pid in F still runs n ms after the
  round (today's behaviour pinned: a run with no process group); the runner ends them after;
- `lock_released`: a lock file (or a list) that must hold no record.

On Windows the runner's process checks follow W-PROC-3: `OpenProcess` access denied counts as
alive. The Windows code paths (CreateFileW share flags, LockFileEx, OpenProcess, taskkill) ran
on the Windows PC; the in-process tree kill (TreeWatch) and this runner's use of the argv file
(which the per-call replay's x-argv step ran there) have not run on Windows yet.
