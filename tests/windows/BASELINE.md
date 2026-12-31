# Windows baseline: the A-6 Windows run

**Port history.** Commit hashes written in this file name release commits of this line or
commits of the port's local archive, the port branch r0b at 3263e992. The port's later work is
part of the port commit and is named by what it did, with no hash; see PORT-DEBT.md, Port
history.

This file is the record of the baseline Windows run (runbook A-6). It gives each step's status
and counts, a cause class for every failure, the PC's facts that answer the Windows items, and the
real step times against the runbook's estimates. It comes from the A-6 triage, whose groups
were each checked again against the code; where that check corrected a group, this file uses the
corrected count, class and fix. File and line citations are to the kit's commit `8b17be36`. [D] marks a fact read from the logs or the code, [I] an inference not run on the PC.
"Status of the fixes" gives each failure group's FX id and what was done about it; nothing has run on Windows since this run.

Nothing in this run is a Windows defect of the native helper: at R0b the native build ports no
subcommand. Most failures come from the kit and the test tools, which had never run on Windows.
The rest are Git Bash/MSYS behaviour, limits of the Perl helper on Windows, and port requirements.
None is Mac-red: the Mac baseline of the same commit and records passed every step it ran.

## The run

The kit at commit `8b17be36`, built with `--bin` for the R0b store only
(`kit/bin/store-windows-amd64.exe`; 8,914 kit files against the Mac kit's 8,912). The PC: Windows
11 Pro 25H2, x64, NTFS, not elevated, Git for Windows 2.53.0 (bash 5.2.37, MSYS
Perl 5.38.2), installed Python 3.12.10. The run ran the kit twice at once, in two unpacked copies, then reran three steps alone.

| Run | Kit folder | What ran | Notes |
|---|---|---|---|
| A | `C:\winkit` | `-Quick -Skip replay-native`: every step but perl-suite and replay-native | 4,870.4 s (81.2 min); replay-perl took 4,763.6 s (79.4 min) |
| B | `C:\wkb\winkit` | `-Only perl-suite` | a second unpacked kit; ran for 405 s, starting 8 s into run A's replay-perl and ending inside it; never rerun alone |
| | `C:\winkit` | `-Only shim-suite` | alone, after A and B ended: the same counts as run A |
| | `C:\winkit` | `-Only cases-sh` | alone: the same counts |
| | `C:\winkit` | `-Only scenarios-perl` | alone: the same log as run A apart from times, pids and temp names |
| Mac | `$HOME/wkd-*` | dry run of the same commit and records  | every step it ran PASS |

kit-verify passed in all five PC runs: `KIT FILES: PASS (8914 listed, 0 missing, changed or with
another time (0 times), 0 extra, 0 of them stale)` (runkit.py:604-665). The three reruns at
`C:\winkit` show run A left no unlisted file outside the skipped folders (runkit.py:76, 649); the
check does not see `.git`, `w/` or `gb`. Masking held: 18 `<PROFILE>` tokens in all, every one the
Python install path under `%LOCALAPPDATA%` (runkit.py:289-315 masks it as `<PROFILE>`), no
`<USER>`, `<HOST>`, `<DOMAIN>` or `<SID>`, and no file held back.

## Results by step

| Step | Variant | Run | Status | PC counts | Mac baseline | Failure groups |
|---|---|---|---|---|---|---|
| `kit-verify` | - | all | PASS | 8,914 files, 0 differences | PASS (8,912) | none |
| `facts` | - | all | PASS | | PASS | none (see "PC facts") |
| `cases-check` | no-git-bash | A | PASS | static check | PASS | none |
| `shim-suite` | git-bash | A, rerun | FAIL | 121 pass, 2 fail, 10 skipped | 132 pass, 0 fail, 1 skipped | L1 watchdog clock (1), L2 noacl `#!` (1) |
| `replay-perl` | git-bash | A | FAIL | 1,124 records: 370 pass, 587 fail, 128 N/A, 39 skipped | 1,078 pass, 0 fail, 46 skipped | R1-R14 (587) |
| `scenarios-perl` | git-bash | A, rerun | FAIL | 1 pass, 13 fail, 14 NOT RUN, 12 KNOWN RED | 20 pass, 0 fail, 8 NOT RUN, 12 KNOWN RED | S1-S6 (13); S7 known red for the wrong reason (3) |
| `cases-sh` | git-bash | A, rerun | FAIL | 11 pass, 17 fail, 16 NOT RUN (10 windows, 5 unix, 1 here) | 34 pass, 0 fail, 10 NOT RUN | C1-C5 (17) |
| `cases-entry` | no-git-bash, git-bash | A | NOT RUN | "not in the kit: kit/bin/<name>-store.exe" | skipped | by design: the Windows entry and the §11 stub .exe are RW work |
| `replay-native` | no-git-bash, git-bash | A | NOT RUN | `--skip` | skipped | by plan (at `--round R0b` it would pass with 0 replayed) |
| `scenarios-native` | no-git-bash, git-bash | A | PASS | 0 pass, 0 fail, 40 NOT RUN | skipped | none: 23 scenarios got the exact R0b `<sub>: not yet ported` answer (exit 70) from the .exe |
| `perl-suite` | git-bash | B | FAIL | 224 cases: 32 pass, 189 fail, 3 skipped | 223 pass, 0 fail, 1 skipped | P1-P8 (189) |
| `probes` | git-bash, no-git-bash | A | NOT RUN | opt-in | skipped | by design: no `-Probes`, and the probe kit is not written |

Every NOT RUN above has its reason from runkit.py's gates (`--only` :980-981, `--skip` :982-983,
quick :984-985, opt-in :989-991, missing file :992-997). For cases-entry runkit.py names only the
first missing need; the stub .exe is missing too.

## Cause classes

- **kit**: the Windows kit's layout or runner (`tests/windows/kit/`, `tools/windows-kit`).
- **test tool**: helper-replay, its `--scenarios` and `--cases` runners (`tools/helper-replay`,
  `tools/lib/*.py`).
- **test suite**: run.pl, the launcher suite, or a case or scenario file.
- **Git Bash/MSYS**: what the MSYS runtime does (noacl modes, argv parsing, pid space, mounts).
- **Perl on Windows**: a limit of the Perl helper under MSYS; the Rust port owes the answer.
- **port requirement**: a rule the native helper must meet, shown here first.
- **expected PC failure**: a fixture or capability this PC cannot hold.
- **environment**: the PC's state (missing programs, load, intermittent stalls).

## perl-suite (run B)

189 of 224 cases failed. One cause pair explains 176 of them (P1, P2, P3). The full per-case list
is Appendix A.

| Group | Cases | Class | Mechanism | Fix |
|---|---|---|---|---|
| P1 store root in the kit's work tree, no git on the helper's PATH | 129 | kit + test suite | runkit.py:477-482 sets TEMP/TMP/TMPDIR to `<kit>/w/t`, so run.pl:185-190 and :491 put every case dir and HOME inside the kit's git work tree. roots.pm:24-33 finds `C:/wkb/winkit/.git`, and roots.pm:49-53 then needs `git check-ignore`. run.pl:1038-1041 gives the helper `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, which under Git for Windows holds no git (the cases' own `git` steps exit 127). util.pm:373-381 finds no git, git.pm:13-16 and :41-44 answer unknown, and roots.pm:50 refuses every root as root-in-git. CLI calls print `REFUSED: root-in-git` (exit 3, before usage checks); hooks write nothing; git facts read `git: unavailable` | FX-01 + FX-02, both needed |
| P2 repo-tmp roots, no git on the helper's PATH | 43 | test suite | tmp_base `repo` cases put roots under `<kit>/tmp`, inside the kit's checkout and git-ignored (`.gitignore:4`). The ignore test needs git, which run.pl:1040's PATH lacks: roots read root-in-git, then no-stage or not-found; repo mode reads repo-git-unavailable (roots.pm:96, repomode.pm:176); `git push` in V7 reads command not found. AT-PR-RA-prod-cases is here, not under `make`: its k8/k9 checks fail on `effects unknown` because publish was refused (jobs.pm:207-209) | FX-02 |
| P3 slow or absent git meets the kit's work tree | 4 | kit (+ test suite) | AT-E-01, AT-RM-15/16, D-12-roots-budget and M1-sessionstart-budget slow git (git-slow, 3 s a call) or remove it. Because the store sits in the kit's tree, the store's own root checks (2 s each, or the shared hook budget of 500/1500 ms, hook.pl:77) meet that git too: root-unchecked or root-in-git, nothing written, AT-E-01 at 10,428 ms against 10,000 | FX-01 (+ FX-02 for the normal-git steps) |
| P4 MSYS noacl modes | 5 | Git Bash/MSYS | Git's noacl mounts derive a mode from the content: a 0644 or 0600 `#!` queue_cmd passes `-f && -x _` (cmd/queue-add.pl:135, queue.pm:44 and :123, skills/core.pm:320, skills/session_cmds.pm:34); a 0400 file reads 0444 against run.pl:2165's literal compare; a 0500 folder stays writable. 81 more mode checks (0400 x19, 0600 x50, 0700 x12) in about 59 cases are hidden behind P1/P2 and will fail the same way | FX-06 |
| P5 no live pid 1 | 5 | test-suite assumption (expected on Windows) | The cases put pid 1 in the `STORE_TEST_CLAUDE_PID` seam and the by-pid records. MSYS has no pid 1, so `kill(0, 1)` fails, skills/ctx.pm:116-125 returns `gone`, and jobs.pm:352-353 and inventory.pm:89-90 read the owner as ended (`live=no`, verdicts flip). HT-HC-01 and HT-JV-05 also carry P2 lines | FX-10 |
| P6 wait cannot read a start time | 1 | Perl on Windows (port requirement) | HT-WA-03 anchors `$RUNNER_PID@1`. wait.pm:175-183 runs `ps -o lstart=`, which Cygwin's ps lacks, so wait.pm:201-203 takes the pid as alive and never `reused`: exit 10 and 5,284 ms | FX-10 (interim skip); port reads GetProcessTimes |
| P7 `shasum` missing | 1 | test suite | Dev-1-jobs-stream pipes through `shasum -a 256` (case.json:39, :100); Git for Windows' `/usr/bin` has none (exit 127) | FX-07 (+ FX-02) |
| P8 names NTFS refuses | 1 | expected PC failure (not in the runbook's list) | AT-ST-10's setup renames to `x*[y].env` (case.json:107) and then to a name with a newline (:115); git dies with exit 128 (run.pl:946-950 drops git's stderr) | FX-17 |

What a rerun after FX-01 and FX-02 is likely to show next [I]: native git.exe prints `C:/...`
toplevel and common-dir paths, which git.pm:57-70 and measure.pm:178 use unconverted (HT-ME-01,
HT-LO-01, AT-RM-03/07/13/14: Perl on Windows); the hidden noacl mode checks (P4); and pid-1 cases
now behind exit 3 (HT-PI-01, HT-B-01, AT-ST-05/06, AT-M5-04: P5).

Run B overlapped run A, and its MSYS `/tmp` mount was not its own temp root: its case dirs read
`/c/wkb/winkit/w/t/store-h-<pid>-<hex>/cN` (978 times), where a lone run at `C:\winkit` reads
`/tmp/...`. The helper's temp-root tests key on a `/tmp/` prefix (sweep.pm:16-27,
transcript.pm:158), so sweep and scratchpad cases may score differently alone. perl-suite must be
rerun alone before its counts are final (FX-23).

## replay-perl (run A)

587 records failed, against 0 on the Mac. Each record sits in the group of the first difference
its FAIL line shows; the full list with each record's first difference is Appendix B.

| Group | Records | Class | Mechanism | Fix |
|---|---|---|---|---|
| R1 drive paths | 276 | Perl on Windows | The Perl helper tests absoluteness with `m{^/}` and compares paths as strings (skills/util.pm:501-507, skills/stage.pm:16-23, settings.pm:236, sweep.pm:18 and :37, jobs.pm:179-181, session_cmds.pm:77-80). The replay hands argv and env in `C:\...` form (helper-replay:1012-1013) and files and stdin in `C:/...` (:983-984); MSYS hands HOME, TMPDIR and the cwd in POSIX form. So a drive path is prefixed with the cwd, dropped as invalid, or compared unequal: no-stage (92), not-found and the like from argv (81), `cd '...' &&` run lines (44), empty sweeps (17), plugin-option roots (18), pre-state strings (24). 10 members also carry a runbook-expected Mac-recording cause (AT-IC-02 x5, HT-EV-01/02 x3, AT-RM-15/16, CR-F5) | FX-25 (no Perl change; port vectors); FX-20 option escalated |
| R2 temp root in the kit's work tree | 128 | kit | temp_root (helper-replay:529-537) makes `$TMP` under `C:\winkit\w\t`, inside the kit's git work tree (windows-kit:2997-3020; `/w/` is only excluded, :384). git rev-parse (git.pm:51-73, gitfacts.pm:35-49) and roots.pm:24-31's own walk find `C:\winkit\.git`: buckets read `$ROOT/winkit`, Measured facts gain a 48-byte git line (measure.pm:20), checkpoints a git object, traces extra git calls. Includes the 3 AT-TS-03 TZ records | FX-01 |
| R3 device numbers | 112 | test tool | Python's `st_dev` is not MSYS's (the volume serial); inodes agree. callrec.py:1126-1142 rewrites stored `dev:ino` with Python's numbers, so reconcile.pm:77-79 sees a replaced log and re-reads from 0 (doubled pre/rolls_l, alerts). normalize.py:1225-1237 and :1335-1343 need the device to match the walk's (helper-replay:574). Up to 48 more of the 162 reconcile-writing records may hide it behind the 3-line limit | FX-03 |
| R4 wait grammar | 23 | port requirement (shared spec) | handoff-spec.json:501-509 `file:([^:]+)`, `exit:([^:]+)`, `marker:([^:]+):(.+)` and the guard's `file:`: a drive colon ends the path. file: and exit: give usage exit 64 (wait.pm:130-139); marker: waits on a file named `C`. Claude Code on Windows hands drive paths, so any helper reading this grammar breaks | FX-04 |
| R5 9-byte length | 10 | test tool | The plugin stage is padded to PLUGIN_REAL in its `C:\` form (helper-replay:669-674, 516-525); the MSYS helper finds its root as `/tmp/replay-stage-.../plugin` (<name>-store:43, main.pl:26), 9 bytes shorter, and logs `bytes => length($block)` (cmd/hook.pl:237). 8 of the 10 also show an extra git call: measure.pm:178 keeps a toplevel only if it starts with `/` (Perl on Windows, R1's class) | FX-15 |
| R6 `make` missing | 10 | environment difference (replay tool gap) | AT-PR-RA-prod-cases k8-k17 run `make test`; jobs.pm:306-315 finds no `make` on this PC's PATH (helper-replay:1012), so V7 fails and LOST turns NOT-LOST (jobs.pm:158-175) | FX-07 |
| R7 start time unreadable | 6 | Perl on Windows (expected, runbook:629-631) | The stand-in is alive (`owner pid alive`), but identity::start_time (identity.pm:44-62) skips `/proc` on msys and `ps -o lstart=` fails, so pid_state reads `unverified` (HT-JV-02#193/4/1) and sessions.pm:107-121 counts the live pid-1 session ended (AT-ST-05#94/5, AT-ST-06#95/3-6; orphans.pm:76 finishes it) | none for Perl; port reads GetProcessTimes |
| R8 no exec bit | 6 | Git Bash/MSYS + replay tool gap | noacl reads the 0644/0600 `#!` stubs as executable (as P4); replay_os.py's state rules (587-614) have no case for a file without its exec bit, and runs_script (681-715) skips only executable ones | FX-06 |
| R9 MSYS argv parsing | 4 | Git Bash/MSYS | Popen's list2cmdline (helper-replay:540-543) writes `\"` and leaves `{}` unquoted; the MSYS runtime parses the line by Cygwin rules (no `\"` escape, GLOB_BRACE): JSON arrives empty (`usage: --json is required`, args.pm:38) and `${user_config.handoff_root}` becomes `$user_config.handoff_root` (HT-B-01#185/1/1) | FX-09 |
| R10 `$CCTMP` | 4 | test tool | callrec.py:47-51 returns no CCTMP on Windows; Placeholders.decode raises (callrec.py:166-170) and the error counts as FAIL (helper-replay:1209-1212) | FX-12 |
| R11 60 s timeouts | 4 | environment, intermittent | Each call passed run_call's 60 s cap (helper-replay:178, 548-552) after the helper had printed its whole buffered answer (skills/cli.pm:55) or refused before any child (stage.pm:18-23); the pipes closed after the kill. Only AT-E-03#14/3/1 overlapped run B | FX-11 |
| R12 runner pid | 2 | test tool gap | `$RUNNER_PID` is the replay's Windows pid (helper-replay:683), which MSYS `kill 0` cannot see (wait.pm:186-194). #220/1/1 would then also meet R7's limit | FX-13 |
| R13 JSON argv | 1 | test tool | A backslash `$TMP` inside a `--json` argv value (helper-replay:1013) is no JSON (jsonc.pm:144-146) | FX-08 |
| R14 pre-state path spelling | 1 | test tool | HT-B-01#185/9/1: begin.pm:336-337 compares the pin's `C:/...` bucket_path, written by the replay (helper-replay:984), with the MSYS helper's `/tmp/...` root by `eq` | FX-20 |

N/A (128) by the Windows replay rules: 27 links, 26 refused names, 12 FIFOs, 5 folders without a
write bit, 3 darwin-only, which match the runbook's classes; and 55 that are right for a native
helper but too broad for replay-perl: 48 "runs a `#!` script CreateProcess cannot start" and 7
PATH-stub or hidden-PATH (replay_os.py:551-569, 718-731 ignore `msys_helper`). MSYS Perl does start
`#!` scripts (R8 shows it), so FX-26 would replay those 55. 39 skipped against the Mac's 46: 7
records now reach N/A before the withheld or transcript skips (helper-replay:871-894).

NOTEs: the 3 records under an IANA TZ (America/New_York x2, Europe/Berlin x1) cost nothing here
(no DST change between recording and replay); the one time difference (#109/2 `-04:00` against
`+00:00`) is the MSYS Perl helper writing UTC under an IANA zone [I], and all 3 fail first for R2.
One `cygpath -u` call timed out at 30 s (c189, HT-EV-02's tmp_in_repo root); its answer equals the
cygdrive fallback there, so it changed no result; the NOTE keeps only the last failure
(replay_os.py:230-236).

## scenarios-perl (run A, rerun alone)

| Group | Scenarios | Class | Mechanism | Fix |
|---|---|---|---|---|
| S1 bucket from the kit's repo | 3: lock-contention-2, lock-contention-8, lock-holder-killed | kit | `--cwd $TMP/work` under `C:\winkit\w\t`: git.pm:57-73 climbs to `C:/winkit/.git` and bucket.pm:46-47 names the bucket `winkit`; the scenarios want `work`. The lock behaviour itself passed (no lock_stale, distinct seq): flock works between two MSYS Perl processes | FX-01 |
| S2 hook payload JSON | 5: drawn-values, postcompact-subagents-3, postcompact-two-sessions, w-fs-2-foreign-reader, w-fs-2-replace-while-open | test tool | scenarios.py:792 fills `$TMP` raw into stdin_text, so `"cwd":"C:\winkit\w\t..."` holds `\w`; jsonc.pm:143-146 rejects it and hook.pl:65-73 logs a payload watch_error and exits 0. The two W-FS-2 scenarios never reached a rename: the W-FS-2 rule is untested, not answered | FX-08 |
| S3 MSYS argv parsing | 1: append-interleave | Git Bash/MSYS | as R9 (scenarios.py:784, 797) | FX-09 |
| S4 kill_when pid namespace | 1: lock-helper-killed | test tool | `lock_holder` compares the record's MSYS `$$` (lock.pm:48) with Popen's Windows pid of `bin/bash.exe` (scenarios.py:865): never equal, "15 times in 15 tries" | FX-13 |
| S5 flock blind to LockFileEx (P-W7, Perl side) | 2: lock-held-no-record, lock-holder-live | expected PC failure (+ pending R1 rule) | MSYS flock (lock.pm:42-44) does not see the stand-in's LockFileEx byte (scenarios.py:507-523): the save took the lock at once (305 ms). lock-holder-live also needs S6: without the kill(0) miss the record loop (lock.pm:50-66) would have waited and refused lock-timeout | FX-14 |
| S6 kill(0) cannot see a Windows pid | 1: lock-stale-start-time (and a co-cause in lock-holder-live) | expected on Windows (W-LOCK-4 cross-implementation) | The native Python stand-in's record holds a Windows pid and impl native-win (scenarios.py:565-576). MSYS `kill(0)` fails on it, so identity.pm:124 reads dead and lock.pm:59 labels the takeover `dead`, not `start-time` | FX-14 |
| S7 known red for another reason | 3 KNOWN RED: pf-git-optional-locks, pf-unset-values, pf-locale-quiet | test tool | run_one (scenarios.py:1320-1325) counts any failure of a marked scenario as known red and prints only its first line. pf-git-optional-locks: Windows env() skips path_prepend (scenarios.py:643-647); pf-unset-values: as S3; pf-locale-quiet: Git Bash 5.2's own setlocale warning before the shim's perl exec (<name>-store:90). pf-trailing-newline may be a fourth [I] | FX-21 |

The other 9 KNOWN RED fail on the same assertion as on the Mac. NOT RUN is 14, not the runbook's
12 (runbook:307): checkpoint-queue-term and slow-child-term wait for the Windows sleeper stub
(scenarios.py:709-710), as their own notes and runbook:444 and :584-585 say. The runbook's
"Expected PC failures" (:704-705) lists them as failures, wrongly (FX-28).

## cases-sh and shim-suite (run A, reruns alone)

| Group | Count | Class | Mechanism | Fix |
|---|---|---|---|---|
| C1 Git's wrapper shadows the fake perl | 13 cases-sh: helper-missing, hook-exec-failed, hook-stdin-bytes, perl-env-cleanup, record-shipped-none, seams-need-test-mode, sel-fallback-reasons, sel-flag-route, sel-perl-switch, sel-sessionstart-check, sel-unrouted-to-perl, targets-table (row 7), targets-windows-rows | test tool | runkit.py:507 passes `<gb>/bin/sh.exe`, Git's wrapper, which sets MSYSTEM and puts `mingw64\bin;usr\bin` before the PATH launcher_cases.py:1029-1062 built. The shim's `command -v perl` (<name>-store:83) finds Git's perl 5.38, which runs the placeholder main.pl silently (exit 0, empty stdout). shim-suite avoids it with `env -i` (run.sh:151) | FX-05 |
| C2 MSYS argv parsing | 1 cases-sh: argv-non-ascii | Git Bash/MSYS | as R9: `q\"uote's` opens a quoted run that swallows the rest of the line (launcher_cases.py:1132, :1157). The non-ASCII arguments arrived intact | FX-09 |
| C3 tools/build refuses `--out` | 1 cases-sh: record-test-build-hook | kit | the test build's `--out` is `<base>/test-build` (launcher_cases.py:550, base from :896) under `C:\winkit\w\t`; tools/build:445-466 refuses an `--out` inside the repo outside `tmp/<name>/` | FX-01 |
| C4 no PROCESSOR_ARCHITECTURE | 1 cases-sh: targets-from-os | test tool | the step env starts empty (launcher_cases.py:998, 1053-1068); with the real uname the shim finds no arch (<name>-store:156-169) and refuses `helper-native platform` | FX-18 |
| C5 needs a native target | 1 cases-sh: targets-seam-needs-test-mode | test suite | the case needs a natively routed real platform; the runner checks no such precondition (launcher_cases.py:961-971) where run.sh:218-225 skips | FX-19 |
| L1 watchdog clock | 1 shim-suite: crash-hook-watchdog | expected PC failure (runbook:707-713) | wait_gone counts 0.1 s sleeps as its clock (run.sh:372-376); an MSYS round takes about 0.15-0.18 s, so a correct exit reads 11/10 and 12/10 s. cases-sh's real-clock twin hook-watchdog passed | FX-16 |
| L2 noacl `#!` file | 1 shim-suite: manifest-not-executable | Git Bash/MSYS (not in the runbook's list) | `chmod 644` cannot clear x on a `#!` file under noacl (run.sh:296-303); <name>-store:221 execs it | FX-06 |

Not failures, but coverage lost on the PC: shim-suite's 8 `record-*` tests skip with "no test
build" (run.sh:680-686: no `python3` on the PC, or C3's `--out` rule); `pg_count` (run.sh:360-362)
prints 0 under Cygwin's ps, so the group-empty checks of crash-hook-watchdog, crash-hook-*-to-launcher,
crash-hook-kill-launcher and crash-cmd-*-in-slow-child pass vacuously; root-physical is NOT RUN
(WinError 1314: no Developer Mode, not elevated; launcher_cases.py:1088-1097), handled correctly.

## PC facts (the Windows items)

All five runs give the same facts apart from the kit path. [D: 01-facts.json; run.ps1:55-74,
runkit.py:736-818.]

| Item | PC fact | What it settles |
|---|---|---|
| W-PATH-6 long paths | `LongPathsEnabled` 1 (run.ps1:64) | On, which is not Windows' default. It works only for a longPathAware process, so it proves nothing for a default PC or an unmanifested exe: the port must not rely on it, and a leg with the key set to 0 is still owed |
| P-W10 Smart App Control | state 0, off (run.ps1:66) | Not answerable on this PC |
| P-W4 / P-W10 Defender | mode Not running, real-time False, product 4.18.25080.5 (run.ps1:67) | The Defender part is not answerable here; which antivirus, if any, scans is not recorded (FX-24) |
| W-ENC code pages | ACP 1252, OEMCP 437, console 437; culture en-US (run.ps1:68) | A typical non-UTF-8 PC. Non-ASCII argv reached MSYS sh intact (argv-non-ascii), which shows Python's wide CreateProcess, not the native argv path (P-W3) |
| W-FS-4 symlinks | Developer Mode off (key absent), not elevated | `os.symlink` fails (WinError 1314): root-physical NOT RUN. The 27 link records are N/A by the fixed rule (replay_os.py:595-598) on any PC |
| W-FS-6 line endings | Git system config: core.autocrlf=true, core.symlinks=false, core.fscache=true, init.defaultbranch=master | The cases' own repos get this config (realism, runbook:735-741) |
| architecture | Win32_Processor 9 (x64), amd64 used, no WOW64 | The amd64 build starts and answers (scenarios-native) |
| P-W3, partly | MSYS spells run A's temp root `C:\winkit\w\t` as `/tmp/...`; run B's as `/c/wkb/winkit/w/t/...` | TMPDIR reaches an MSYS helper as `/tmp/...` when the kit's own process set the mount table; another MSYS process can own it first |
| P-W7, Perl side, partly | MSYS Perl's flock did not exclude the stand-in's LockFileEx hold (S5) | The reverse direction, and flock against records-only mode, are unprobed |
| context | PowerShell 5.1 only, execution policies Undefined (Process Bypass from run.cmd); Python 3.12.10 installed, UTF-8 mode on with `-X utf8` and with `PYTHONUTF8=1`; no WSL bash; a clean cmd.exe start (no MSYS, MSYSTEM, LANG, LC_ALL or CLAUDE_CODE_GIT_BASH_PATH in runkit's env); the steps through `gb/bin/bash.exe` and `sh.exe` still ran with MSYSTEM=MINGW64, which Git's wrapper sets; Claude Code not on PATH and no node, though `~/.claude` exists (0 enabled plugins, 0 hook entries) | O-7 must make `claude --version` answer in cmd.exe before O-9 |

## What the runbook left open, as the run answered it

- MSYS Perl's `kill 0` sees the MSYS bash stand-in by its printed pid: yes. HT-JV-02#193/4/1 prints
  "owner pid alive"; there is no `n/a:pid1` and no WARN line.
- What MSYS Perl's start_time reads for the stand-in: nothing (R7). Consistent with Cygwin's ps
  having no `-o` [I: ps's own error text is in no log].
- TMPDIR, TMP and TEMP reach the helper as `/tmp/...` in run A (cases-sh `/tmp/launcher-cases-*`,
  scenarios `/tmp/scen-*`, R5's 9-byte shorter plugin path); not in run B.
- `cygpath.exe` sits beside the helper's MSYS program: yes; one call stalled for 30 s.
- Another spelling the helper meets: native git.exe answers `C:/...` toplevels (measure.pm:178
  drops them; inferred from traces [I]).
- "Git's `bin\bash.exe` puts its own folders on PATH" (runbook:287-288): confirmed indirectly. Git's
  `bin\sh.exe` shadowed the fake perl (C1), and uname reads MINGW64 with no MSYSTEM in runkit's env.

## Times

| Step | PC (s) | Mac baseline (s) | Factor | Runbook estimate [E] (runbook:798-808) |
|---|---|---|---|---|
| kit-verify | 4.4 (4.4-4.6 in all runs) | 0.8 | 5.5x | 1-3 min |
| facts | 0.5 | 0.2 | | 1-5 min, with cases-check |
| cases-check | 0.2 | 0.1 | | (above) |
| shim-suite | 34.7 (32.8 alone) | 20.8 | 1.67x raw, 1.79x per test run (123 against 132) | 3-15 min |
| replay-perl | 4,763.6 (79.4 min) | 919.7 | 5.18x raw, 5.83x per replayed record (4.98 s against 0.85 s); 4.3-5.2x against the Mac's 920-1,118 s spread | 30-120 min |
| scenarios-perl | 35.2 (35.9 alone) | 40.5 | 0.87x, a lower bound (14 NOT RUN against 8; most FAILs end early) | 5-20 min |
| cases-sh | 25.4 (25.2 alone) | 40.4 | 0.63x, a lower bound (17 FAIL, 16 NOT RUN) | 3-15 min |
| scenarios-native | 3.1 and 3.2 | skipped | (0 scenarios run) | no runbook row |
| perl-suite | 404.6 (run B) | 240.3 | 1.68x, a lower bound (189 failed early) and loaded (overlapped replay-perl) | 60-180 min |
| run A whole | 4,870.4 (81.2 min) | 1,262.9 (whole dry run) | | `-Quick` 43-178 min |

What the times show: replay-perl is 98% of a `-Quick` run. It starts Git's `bin\bash.exe`
(likely a second `usr\bin\bash.exe`), then MSYS Perl, then one `cygpath -u` per call, and walks each
state tree on NTFS (helper-replay:1036, 847, 1055) [I: no per-call timings in the logs]. Per-process
shell work (shim-suite) runs about 1.7-1.8x the Mac. Every estimate but replay-perl's was 7-90x too
high. A `-Quick` run is about 80-90 min; a full one without replay-native about 1.5-2 h. The PC
ran without Defender's real-time scan, so a scanned PC is likely slower. The 5x does not carry to
replay-native or cases-entry, whose .exe skips the bash, Perl and cygpath chain. Limits that fired:
4 calls at helper-replay's 60 s cap (R11, at most 240 s of worker time over 4 jobs) and 1 cygpath at
30 s; neither should be raised on this evidence. CPU model, core count and RAM are not in the facts
(FX-24).

## Findings for the helper and the port (escalate)

- **H-1, a Perl helper bug the Rust port must not copy** (D-12-roots, D-12-roots-budget): the
  watcher's refusal guard is a no-op. watch/ctx.pm:197-206 `refused()` reads `$r->{refused}`, but
  roots::check (roots.pm:102-110) returns per-key `{ok, reason}` hashes with no such key. When
  rc.pm:21-26 leaves the watch dir undef (log_dir and the default store both unsafe),
  watch/ctx.pm:155-156 falls back to `<handoff_root>/.watch`, and hook.pl:101-102 runs
  post_compact (watch.pm:23-26, gate :64), which writes under the refused or unchecked root. This
  breaks WATCH §6.1 and can happen on any OS (a home folder that is a dotfiles repo). The Mac suite
  had no case for it in the run (FX-22). Later: fixed in Perl by the release (c341efa1) and cherry-picked through the merge `fc62573a`, with the
  29 watch/D-12-* cases, core/H-1-roots-guard (the roots_guard vectors) and the five
  pf-watch-roots-guard* scenarios; the port's one rule is cli.json PF-14 (FX-22's row below).
- **H-2, drive paths in the Perl helper** (R1, R5's extra git, P1's second layer): skills/util.pm:505,
  util.pm:165 clean_path, settings.pm:236, sweep.pm:18 and :37, measure.pm:178 and git.pm:57-70 treat
  `C:\...` and `C:/...` as relative or drop them. The port's W-PATH-2, W-PATH-3 and W-PATH-5 already
  cover them; the vectors were not written in the run (FX-25). Later: written,
  tests/vectors/w_path_3.jsonl (66 lines), merged through `fc62573a`; FX-25 is done in
  the port contract, with no Perl change (R1's row below).
- **H-3, production PATH under Git Bash** [I: that Claude Code launches hooks through `bin\bash.exe`]:
  Git's wrapper puts `mingw64\bin;usr\bin` first, so the sh shim always gets Git's MSYS perl, and a
  user's own perl never wins. A fact for SPEC.md and the runbook.
- **H-4, Windows process identity**: MSYS Perl reads no start time for any pid but the seam's
  (identity.pm:45-63, wait.pm:175-183); identity::alive returns 0 on an unreadable start
  (identity.pm:129-133) while wait reads it as alive (wait.pm:203). The native helper must read
  liveness and start through OpenProcess and GetProcessTimes, with no `kill 0` and no ps.
- **H-5, device numbers across implementations**: if the native helper keys files on the 32-bit
  `dwVolumeSerialNumber` (as Cygwin does) but Perl and native disagree, state one wrote makes the
  other re-read every stream from 0, with duplicate rows and order_anomaly alerts [I]. One PC check
  settles Python's side: `python -c "import os;print(os.stat('C:/winkit').st_dev)"` against
  `stat -c %d /c/winkit`. Decided: the native
  key is `<dwVolumeSerialNumber>:<FileId decimal below 2^64, else x and 32 hex digits>`,
  nFileIndex where FileIdInfo is refused; Cygwin-equal on NTFS [I], unique on ReFS.
- **H-6, what "executable" means on Windows** (P4, R8, L2): CreateProcess cannot start a `#!` file
  (W-PROC-4), and native/src/proc/run.rs:1038-1042 counts any existing file as runnable. A W-PROC
  decision is owed: extension or PATHEXT, or any file. queue-add.pl:135 reports a non-executable
  queue_cmd as `off` where every other site says `degraded (not-executable)`. Decided (merged through `fc62573a`): platform.json
  W-PROC-4's executable clause, an absolute path to a file ending in .exe, .com, .bat or .cmd
  (tests/vectors/w_proc_4.jsonl).
- **H-7, V7 `runnable` on native Windows** (R6): which() must split PATH on `;` and try PATHEXT; MSYS
  Perl gets both from Cygwin for free.
- **H-8, temp roots by prefix**: sweep.pm:16-27, transcript.pm:158 and jobrec.pm:104-105 key on
  `/tmp/` or `/private/tmp/`. The native helper needs its own Windows temp-root rule (GetTempPath,
  `%TEMP%`), and replay-native's `$CCTMP` must follow it.
- **H-9, zone data**: under Git Bash the MSYS Perl helper likely writes `+00:00` for an IANA TZ
  (util.pm:41, `%z`) while POSIX-parseable zones such as Etc/GMT-3 work [I]. The native helper must
  carry its own zone data (W-TIME).

## What the next Windows run needs

Before the next kit (each is a fix in the list the triage returns): FX-01 (kit temp root out of the
kit's git work tree), FX-02 (git on run.pl's child PATH), FX-03 (device numbers), FX-05 (sh shim
under `usr/bin/sh.exe`), FX-06 (at least run.pl:2165's owner-write-bit compare, or about 59 hidden
mode checks fail next), FX-08 (JSON text paths, so W-FS-2 is tested at all) and FX-23 (no
overlapping runs; perl-suite alone at `C:\winkit`). Then rerun replay-perl once with `--verbose`
(to settle R3's hidden members and the extra git lines), rerun D-12-roots-budget with its dir kept
(c131), and run the two PC one-offs: the device-number check (H-5) and an argv probe through
`usr/bin/echo.exe` (FX-09).

## Status of the fixes

Each failure group above with its FX id and what was done about it. "Done" means
done in code and checked on macOS; nothing has run on Windows since this run, so no status here
is a Windows result. The rows below give each group's status after the first fixes and, where it moved, after the later ones.

| Group | FX | Status |
|---|---|---|
| P1 store root in the kit's work tree, no git on the helper's PATH | FX-01 + FX-02 | done: the snapshot is in `r` and the steps' temp root `w\t` beside it, in no work tree (kit); Git's folder is on run.pl's helper PATH under `$^O` msys only (suites) |
| P2 repo-tmp roots, no git on the helper's PATH | FX-02 | done (suites) |
| P3 slow or absent git meets the kit's work tree | FX-01 (+ FX-02) | done (kit, suites) |
| P4 MSYS noacl modes | FX-06 | done: under a Windows Perl the expected modes compare the owner write bit only, with a closing count line; the exact-modes steps (M1-fallback-unwritable (a) and (b), HT-LT-04 steps 5-7; the port's posix-modes need before the 0.1.17 merge) print as not run here; the not-executable fixtures have no `#!` line (suites) |
| P5 no live pid 1 | FX-10 | done: the 11 cases need `unix-pid1` and print as SKIP under a Windows Perl (suites) |
| P6 wait cannot read a start time | FX-10 | done as an interim skip: HT-WA-03 steps 1 and 5 need `ps-lstart` (suites); a limit of Perl on Windows, which the port owes (GetProcessTimes) |
| P7 `shasum` missing | FX-07 | done: Dev-1-jobs-stream uses run.pl's sha256_text setup (suites) |
| P8 names NTFS refuses | FX-17 | done: AT-ST-10 builds its odd names with git plumbing, and a failed setup git step prints git's stderr (suites) |
| R1 drive paths | FX-25 (FX-20's escalation) | first fixes: not done (the spec lane not merged). Later: done in the port contract, merged through `fc62573a`: tests/vectors/w_path_3.jsonl (66 lines: W-PATH-2's resolve, W-PATH-3's absolute test and case-folded compare, W-PATH-5's temp prefix; no MSYS /c/ spelling) and platform.json's drive-path rules; no Perl change; FX-20's argv/env/HOME escalation stays deferred. AT-IC-02 x5 and AT-WD-11#119/5/1 and #120/5/1 also fail under a temp root outside the system temp folder (runbook "Records of the Mac recording"), so their R1 placement is confounded |
| R2 temp root in the kit's work tree | FX-01 | done (kit) |
| R3 device numbers | FX-03 | done for an MSYS helper: the replay asks `stat -c %d` once per volume and keys dev:ino in MSYS numbering (replay). Two of its members, AT-WD-10#114/7/1 and AT-BD-01#2/6/1, fail first for another cause (a temp root outside the system temp folder, runbook "Records of the Mac recording"), so their R3 placement is confounded. For a native helper the mapping follows R0b's H-5 key (decided and implemented there; the replay's st_dev and st_ino mapping for native, which BASELINE calls FX-03's native half, is not done: a precondition of R1's run) |
| R4 wait grammar | FX-04 | first fixes: not done (the spec lane not merged). Later: done, merged through `fc62573a`: handoff-spec.json's wait `file`, `exit`, `marker` and guard `file` patterns take a drive prefix tied to a separator (and `\\?\`), so the Perl helper reads them at run time too; cli.json's wait.pm:139 and :150 vectors pin the grammar, with unix regressions such as `marker:x:a:b`. Not run on Windows |
| R5 9-byte length | FX-15 | done for its 2 (the plugin stage padded in its MSYS spelling; replay); the other 8 are R1's class (FX-25) |
| R6 `make` missing | FX-07 | done: such a job is N/A (replay) |
| R7 start time unreadable | none for Perl | unchanged: a limit of Perl on Windows; the port reads GetProcessTimes |
| R8 no exec bit | FX-06 | done: a configured queue_cmd without its exec bit is N/A, provisional for a native helper until W-PROC decides (replay) |
| R9 MSYS argv parsing | FX-09 | done in helper-replay: the argv goes NUL-separated through a file the runtime's bash reads (replay) |
| R10 `$CCTMP` | FX-12 | done: `/tmp/claude-<MSYS uid>` (replay); the recorder's own fix is not done |
| R11 60 s timeouts | FX-11 | done: the tree is listed and ended, a TIMEOUT line names it, and under an MSYS helper the record is replayed once more alone (replay) |
| R12 runner pid | FX-13 | done: an MSYS stand-in serves as `$RUNNER_PID` (replay) |
| R13 JSON argv | FX-08 | done: JSON argv and env values get the W-PATH-1 values (replay) |
| R14 pre-state path spelling | FX-20 (first part) | done: the HOME-derived state roots are MSYS-spelt in the helper's own files (replay) |
| N/A too broad for replay-perl (55) | FX-26 | done in code: the `#!` and PATH rules apply to a native helper only (replay); the 7 PATH records count as regained only after the next Windows run's launcher-PATH one-off |
| `cygpath` stall | FX-27 | done: cygpath once per run, each ask with a timeout and one retry, failures counted (replay) |
| S1 bucket from the kit's repo | FX-01 | done (kit) |
| S2 hook payload JSON | FX-08 | done: values in JSON text are JSON-escaped, and a round fails on a watch_error payload row (scencases) |
| S3 MSYS argv parsing | FX-09 | not done: the replay's argv file is not wired into the scenarios runner |
| S4 kill_when pid namespace | FX-13 | done: `lock_holder` takes the record with a pid and no impl and kills the tree (scencases) |
| S5 flock blind to LockFileEx | FX-14 | done: Perl waits on a native-win record (W-LOCK-4 (b)), so lock-holder-live passes on Windows (2026-12-31) and has no mark; lock-held-no-record stays an expected failure (P-W7) |
| S6 kill(0) cannot see a Windows pid | FX-14 | done: lock-stale-start-time carries a `known_red.windows` mark: Perl never breaks a native-win record, so the save refuses with lock-timeout |
| S7 known red for another reason | FX-21 | done: a mark holds only for the failures it names, and every line is printed (scencases); pf-unset-values FAILs until FX-09 reaches the scenarios runner |
| C1 Git's wrapper shadows the fake perl | FX-05 | done: the runner runs Git's `usr/bin` shell with MSYSTEM set, and broken-126 meets MSYS's 126 (scencases) |
| C2 MSYS argv parsing | FX-09 | not done: not wired into the cases runner |
| C3 tools/build refuses `--out` | FX-01 | done (kit) |
| C4 no PROCESSOR_ARCHITECTURE | FX-18 | done (scencases) |
| C5 needs a native target | FX-19 | done: a `native-target` tag (suites) |
| L1 watchdog clock | FX-16 | done: a real clock in `wait_gone` (suites) |
| L2 noacl `#!` file | FX-06 | done: the stub is written without `#!` (suites) |
| `pg_count` reads 0 (vacuous group checks) | FX-16 | done: Cygwin's `ps -a` columns, else `# skip <id> (group check)` (suites) |
| root-physical NOT RUN (no symlinks) | FX-30 | done in code: a junction step (scencases); `pwd -P` on a junction is a one-off at the next Windows run |

The fixes that belong to no failure group:

| FX | Status |
|---|---|
| FX-22 H-1, the watcher's refusal guard | first fixes: not done on the port (the spec lane not merged). Later (merged at `fc62573a`): done on macOS. The Perl fix is the release's, v011-roots-guard through 0a74dbe3 (merged into release-0.1.1c at c341efa1), cherry-picked into the port's Perl with its 29 D-12-* cases and the release's later D-12-watch-nfd-negation change (7888a36c). The port's one rule is cli.json PF-14 (`perl_has` c341efa1, H-1 rules 1-5; its rule 1 names the roots checked and their order, with no fallback); this row does not restate it. The roots_guard vectors (core/H-1-roots-guard) and the five pf-watch-roots-guard* scenarios pass under Perl on macOS. R0b's native/src/watch/mod.rs restates the rule since `be1f1791` (not yet merged). Recordings made before `fc62573a` hold the pre-fix watcher rows and status line, so 12 of their records fail at the port's head (tests/golden/FORMAT.md "Reference pair"); the reference pair made at the port's `df90bcd5` is `tmp/golden-d5-r1` and `-r2`. Nothing has run on Windows |
| FX-23 no overlapping kit runs | done: run.ps1's mutex and its lock on `w\run.lock`, runkit.py's own lock, exit 4 (kit) |
| FX-24 the facts the next triage needs | done (kit) |
| FX-28 the runbook from the run's measurements | done (kit) |
| FX-29 masker tokens and PASS (0 run) | done (kit) |

Not fixed at first, from the list above: FX-04 and FX-25 (spec lane not merged), FX-09 for the
scenarios and cases runners (S3, C2, and pf-unset-values behind S7), and FX-22's port half.
Later: FX-04, FX-25 and FX-22's port half are done in the port since the merge
(`fc62573a`); FX-22's port rule is the one text cli.json PF-14 (`perl_has` c341efa1, H-1 rules
1-5), with no fallback to the default store. Still not fixed: FX-09 for the scenarios and cases
runners (S3, C2, pf-unset-values behind S7), FX-03's native half (the replay's st_dev and st_ino
mapping for a native helper, a precondition of R1's run: st_dev as the volume's 32-bit
dwVolumeSerialNumber from GetVolumeInformationW, st_ino as FILE_ID_INFO's FileId in decimal
below 2^64, else `x` and 32 lowercase hex digits, a ReFS file N/A before Python 3.12; the
reference mapping is the tools/native-test-check win_dev_ino_problems) and repo_check's
slash-only ask (H-1 rule 5, a known gap). Partly done, the rest named in their rows: FX-12 (the
recorder's own `$CCTMP` fix, R10), FX-14 (W-LOCK-4 (b), R1's Perl rule, S5), and FX-26 and
FX-30, done in code, whose checks wait for the next Windows run (the launcher-PATH one-off, and
`pwd -P` on a junction). The
Mac dry run's steps once ran under a system-temp `--tmp`; since the FX-01 layout decision they run under the unpacked kit's own `w/t`, as the PC's do, and
replay-perl's 9 records that fail under that root on both machines are steps.json's `mac_fails`,
which the dry run wants exactly (runbook A-3 and "Records of the Mac recording").

## After the 0.1.17 merge

The merge of afk-compact 0.1.17 (0.1.12 to 0.1.17) brings the release's own fixes for the later causes. Its
case-level and step-level `needs` replace the port's `known_red.windows` marks for the same failures, and
tests/helper/run.pl keeps one probe per concept under the release's names: `symlinks` (symlinks_ok, which also
probes a link to a folder that reads through, the port's earlier probe), `exact-modes` (noacl_modes; the port's
`posix-modes` need is gone, root stays with `nonroot`), `long-paths`, `unix-os`, `posix-names` and
`repo-tmp-off-temp`. The marks are gone from these cases (nothing ran on Windows for this merge; the next Windows run
shows each as passing or as a plain failure, never as known red):

- In the merge itself (the conflicted cases): RS-14-41-42-restart-bg (T5); AT-CF-02-03-06-long-short-tmpdir, AT-CF-02-03-06-relations-long, AT-CF-03-06-fit-counted-long (T4); AT-STATE-ROOT-03-legacy-root-in-planning, HT-PR-01-prune, RF-10-report-name-clash (T1); AT-RM-04-mode-reasons (P1).
- After it, cause P1 (D-14, git's C:/ toplevel read as a relative path (lifted by 0.1.12's util::root_form)): AT-PK-04-store-path, AT-QA-07-08-skills, AT-RM-01-02-08-10-publish-export, AT-RM-03-project-init, AT-RM-05-consent-keys, AT-RM-06-11-12-locate, AT-RM-07-repo-lifecycle, AT-RM-13-project-copy-private, AT-RM-14-project-copy-repo, AT-RM-15-16-store-and-git, CR-F5-repo-roots-case, HT-LO-01, HT-ME-01, LG-08-ledger-carried-lints.
- After it, cause P2 (git's C:/ toplevel against the transcript's /c/ root in GSD (0.1.12 root_form, 0.1.17 GSD Windows paths)): AT-E-09, AT-GR-01-gsd-five-sessions, AT-GR-03-gsd-handoff, AT-GR-09-gsd-live-at-cut.
- After it, cause P4 (root_form and a non-ASCII toplevel (0.1.12)): AT-GR-03-gsd-bytes-pure-cwd.
- After it, cause T1 (MSYS Perl makes no real symlink (the release's symlinks need)): AT-DH-21-trial-owner, AT-DH-25-trial-measure-reads, AT-RN-06-home-guard, AT-STATE-ROOT-04-xdg-state-home, AT-STATE-ROOT-05-disposable-migrate, AT-SW-01-set, AT-VD-06-reset-apply, CACHE-08-shim-marketplace-moved, V013-VS-06-scope-project.
- After it, cause T2 (chmod not enforced on noacl mounts (the release's exact-modes need)): AT-ON-01-settings-show, AT-STATE-ROOT-08-migrate-unreadable, AT-SW-03-write-failures.
- After it, cause T2 (chmod not enforced on noacl mounts (lifted by the release's b1e1f6e7, which replaced the step's mode-0000 transcript with a folder of that name, unreadable as a file on every host; the case needs only nonroot, no exact-modes)): AT-AP-02-03-12-publish-approvals.
- After it, cause T3 (MSYS reads #! as executable (the release's fixtures without #!)): AT-QK-01-queue-check.
- After it, cause T5 (restart is unix-only (the release's unix-os need)): RS-20-restart-setting.

- With a case change after the merge: AT-RN-10-ephemeral-exempt (P1: its nested run of the 48 repo-based cases).
  Its child summary now counts the 48 as passed or skipped by a need the host lacks (a later MSYS run read
  `# passed 42, failed 0, skipped 6`, 6 children needing unix-pid1), and still fails on a failure, a known-red
  child or any other skip. Its mark's why had said that the dropped children's marks would make it fail plainly
  until this change.

AT-ST-10b (the odd-name half the release split from AT-ST-10) makes its two renames in the index only (git
update-index with core.protectNTFS=false, then --skip-worktree), as the port's AT-ST-10 did, so it runs under a
Windows Perl too, with no posix-names need: BD-1's deny-name withholding of the renamed .npmrc and k.pem is
checked there again. The watch driver asks the case runner's symlink probe (Isolate::symlinks_probe), so the two
agree on a host, and run.pl refuses an --assume-missing token it does not know.

The marks left are the ones the release does not lift. Among the cases discovery runs, AT-TS-03 (H-9) is the
only one still marked; the AT-RN `_rn06` test children, which discovery skips, carry marks of their own for
AT-RN-06's checks of the mark rules. The other marks are the scenarios': 13 files under tests/scenarios hold a
known_red key (read by helper-replay's --scenarios, not by run.pl); on the PC 12 of them read KNOWN RED and
pf-git-optional-locks is NOT RUN by rule. w-proc-5-host.json names known_red only in its note.

The native helper reads the test-stage marker too (native/src/seams.rs): a release build counts its
STORE_TEST_* switches only where the folder three above it holds `.store-test-stage`, so the kit's
snapshot holds one for kit/bin's programs and tools/native-test-check's own-start copies lie in a marked
folder of their own (both checked on macOS with a release-profile build in the kit's shape: native-console-check
24 pass, native-test-check 23 pass and 1 allowed not run; unmarked, the console check fails). The watch driver
now passes no XDG_CONFIG_HOME on, as the case runner does, so tools/check X-H's AT-RN-07 holds on a host whose
caller sets one; ISO-01 wants none in a child.

Owed at the next Windows run, from the release's own Windows work (none of it has run on the PC): HOOK-LAZY-02 on
the 0.1.17 helper and later (main.pl's module list leaves out what both of its Cwd::abs_path calls load,
60946483; under MSYS and Cygwin perl the first call is where File::Spec, File::Spec::Unix and constant load),
and GB-02 to GB-05 with their test fixes. The kit's perl-suite runs them with every other case, and the extra
run's `x-hook-gb` runs the five alone, in a log of their own (the runbook's "What the extra run runs"). The extra
run also carries `x-xgen` (tools/check xgen --no-c8: it stopped at its first tool's start on Windows' Python,
[WinError 193]; its tools are ported since, checked off the PC by unit tests that fake Windows' starts and
emulate its path spelling, not yet against Git for Windows' sh, Perl and git) and `x-msys-owner` (whether MSYS Perl compares file owners, which decides whether
an elevated unpack splits the Perl steps' and the native helper's test-stage reading).

## Appendix A: perl-suite, every failing case (run B)

Classes (each case's first cause; the `Also` column names the others the logs show or the code predicts):

| Class | Cases | Cause |
|---|---|---|
| P1 | 129 | kit + test suite: store root in the kit's git work tree, and no git on run.pl's child PATH (FX-01 + FX-02) |
| P2 | 43 | test suite: no git on run.pl's child PATH; repo-tmp roots read root-in-git or repo-git-unavailable (FX-02) |
| P3 | 4 | kit (+ test suite): a slow or absent git stub meets the store's own root check in the kit's work tree (FX-01, + FX-02 for the normal-git steps) |
| P4 | 5 | Git Bash/MSYS: noacl mode emulation ('#!' reads executable, 0400 reads 0444, a 0500 folder stays writable) (FX-06) |
| P5 | 5 | test-suite assumption, expected on Windows: the case needs a live pid 1 (FX-10) |
| P6 | 1 | Perl on Windows (port requirement): wait cannot read a process start time (`ps -o lstart=`) (FX-10; port) |
| P7 | 1 | test suite portability: the fixture pipes through `shasum`, which Git for Windows lacks (FX-07) |
| P8 | 1 | expected PC failure (fixture not portable): setup renames to names NTFS refuses (FX-17) |
| total | 189 | |

| # | Case | tmp_base | Class | Also |
|---|---|---|---|---|
| 1 | AT-AC-02 (rollup acuity and acuity_floor) | - | P1 |  |
| 2 | AT-BD-01 (BD-3 window logging, S-21-bd3) | - | P1 |  |
| 5 | AT-C-04 | - | P1 |  |
| 6 | AT-C-05 | - | P1 |  |
| 7 | AT-C-06 | - | P1 |  |
| 9 | AT-C-08 | - | P1 |  |
| 10 | AT-C-09 | - | P1 |  |
| 11 | AT-C-10 | - | P1 |  |
| 12 | AT-E-01 | - | P3 | 10,428 ms against a 10,000 ms budget; load-suspect (run B overlapped run A) |
| 13 | AT-E-02 | - | P1 |  |
| 14 | AT-E-03 | - | P1 | its own `git` steps exit 127 (needs FX-02) |
| 15 | AT-E-04 | - | P1 |  |
| 16 | AT-E-05 | - | P1 |  |
| 17 | AT-E-06 | - | P1 |  |
| 18 | AT-E-07 | - | P1 |  |
| 19 | AT-E-08 | - | P1 |  |
| 20 | AT-E-09 | - | P1 | its own `git` steps exit 127 (needs FX-02) |
| 21 | AT-E-10 | - | P1 |  |
| 22 | AT-E-11-H | - | P1 |  |
| 23 | AT-IC-02 (dispatch --idle, --idle-gap-s) | - | P1 |  |
| 24 | AT-IC-02 (none-mod-idle) | - | P1 |  |
| 25 | AT-IC-02 (none-mod-not-idle) | - | P1 |  |
| 26 | AT-IC-02 (notice-mod-idle) | - | P1 |  |
| 27 | AT-IC-02 (notice-mod-not-idle) | - | P1 |  |
| 28 | AT-IC-02 (return-mod-idle) | - | P1 |  |
| 29 | AT-IC-10 (SessionStart clear prints nothing) | - | P1 |  |
| 30 | AT-M1-01 | - | P1 |  |
| 31 | AT-M1-02 | - | P1 |  |
| 32 | AT-M1-03 | - | P1 |  |
| 33 | AT-M1-04 | - | P1 |  |
| 34 | AT-M1-05 | - | P1 |  |
| 35 | AT-M1-08 | - | P1 |  |
| 36 | AT-M1-09 | - | P1 |  |
| 37 | AT-M1-10 | - | P1 |  |
| 38 | AT-M1-15 | - | P1 |  |
| 39 | AT-M3-01 | - | P1 |  |
| 40 | AT-M3-02 | - | P1 |  |
| 41 | AT-M3-03 | - | P1 |  |
| 42 | AT-M3-05 | - | P1 |  |
| 43 | AT-M3-06 | - | P1 |  |
| 44 | AT-M3-07, AT-S-02 | - | P1 |  |
| 45 | AT-M3-10 | - | P1 |  |
| 46 | AT-M3-11 | - | P1 |  |
| 47 | AT-M3-12 | - | P1 |  |
| 48 | AT-M3-14 | - | P1 |  |
| 49 | AT-M3-15 | - | P1 |  |
| 50 | AT-M3-16 | - | P1 |  |
| 51 | AT-M3-17 | - | P1 |  |
| 52 | AT-M4-02 | - | P1 |  |
| 53 | AT-M4-03 | - | P1 |  |
| 54 | AT-M4-04 | - | P1 |  |
| 55 | AT-M4-07 | - | P1 |  |
| 56 | AT-M5-01 | - | P1 |  |
| 57 | AT-M5-02 | - | P1 |  |
| 58 | AT-M5-03 | - | P1 |  |
| 59 | AT-M5-04 | - | P1 |  |
| 60 | AT-M5-05 | - | P1 |  |
| 61 | AT-M5-07 | - | P1 | may hide a second cause (inode) |
| 62 | AT-M5-08 | - | P1 |  |
| 63 | AT-M5-09 | - | P1 |  |
| 64 | AT-M5-10 | - | P1 |  |
| 66 | AT-P-06 | - | P1 |  |
| 67 | AT-P-10 | - | P1 |  |
| 73 | AT-P5-01, AT-P5-02 (shapes) | - | P1 |  |
| 74 | AT-P5-04 | - | P1 |  |
| 75 | AT-P5-05 | - | P1 | may hide a second cause (non-ASCII text through mingw git) |
| 76 | AT-P5-10, AT-P5-11, AT-P5-12 | - | P1 |  |
| 77 | AT-PC-01, AT-IC-05 (handoff-turn open reasons precompact and idle) | - | P1 |  |
| 78 | AT-PK-03-store-word | - | P1 |  |
| 79 | AT-PK-05, AT-P5-09, AT-J-08, AT-RM-05 (status lines, CORE-16) | - | P1 |  |
| 80 | AT-PR-04, AT-PR-02 (settings part) | - | P1 |  |
| 81 | AT-PR-05 (checkpoint consent field) | - | P1 |  |
| 82 | AT-Q-01..07 | - | P4 | also P1 |
| 83 | AT-QA-02, AT-QA-03 (core part: queue mode, strict list, queue_contract) | - | P4 | also P1 |
| 84 | AT-QA-03 (WP-fix queue replies: tagged, count, untagged, v2) | - | P1 |  |
| 85 | AT-QA-05 (helper part) | - | P1 |  |
| 86 | AT-RM-01, AT-RM-04, AT-RM-06 (mode part) | - | P1 |  |
| 87 | AT-RM-05, AT-J-14 | - | P1 |  |
| 88 | AT-RM-15, AT-RM-16 | - | P3 | its 'store inside the repository' step is P2 (needs FX-02) |
| 90 | AT-ST-01, AT-ST-02 (RRP-04 mismatch settle) | - | P1 |  |
| 91 | AT-ST-03 (RRP-05 final mode) | - | P1 |  |
| 92 | AT-ST-04 (RRP-05 cross-session finish via an ended- record) | - | P1 |  |
| 93 | AT-ST-05 a, e (crash eligibility, provisional C-STORE-1) | - | P1 |  |
| 94 | AT-ST-05 b, c, d, f (finish eligibility) | - | P1 |  |
| 96 | AT-ST-07 (backstop full scan) | - | P1 |  |
| 97 | AT-ST-08 (fill by nonce, P5 replay) | - | P1 |  |
| 98 | AT-ST-09 a (fill by body sha, fill-joins) | - | P1 |  |
| 99 | AT-ST-09 b (no fill when two agents are near, fill-joins) | - | P1 |  |
| 100 | AT-ST-09 c (fill by time when exactly one agent row is in the window, fill-joins) | - | P1 |  |
| 101 | AT-ST-09 c (fill: a failed verification keeps the old copy, fill-joins) | - | P1 |  |
| 102 | AT-ST-09 c, d (fill: a failed verification keeps the old copy; main and unattributed copies untouched) | - | P1 |  |
| 103 | AT-ST-09 d (fill touches only subagents/ copies, st-09-fill-scope) | - | P4 | also P1 |
| 105 | AT-ST-13 (BD-4 agent output always withheld, sweep) | - | P1 |  |
| 106 | AT-ST-13 (BD-4 agent output always withheld, evidence --keep) | repo | P2 |  |
| 107 | AT-ST-13 (BD-4 detector c on a first row longer than the 64 KB head block) | - | P1 |  |
| 108 | AT-ST-14 (Late copy defer, $LATE_WINDOW_S) | - | P1 |  |
| 109 | AT-TS-03 (core), AT-TS-05 (measure part) | - | P1 |  |
| 112 | AT-WB-09 (watcher off stops stop_failure and permission_denied) | - | P1 |  |
| 113 | AT-WB-12 (helper half: notice claim) | - | P1 |  |
| 114 | AT-WD-10 (S-21-pd) | - | P1 |  |
| 115 | AT-WD-10 (S-21-pd-512k) | - | P1 |  |
| 116 | AT-WD-10 (S-21-pd-noboundary) | - | P1 |  |
| 117 | AT-WD-10 (S-21-pd-stale) | - | P1 |  |
| 118 | AT-WD-10 (S-21-pd-sub) | - | P1 |  |
| 119 | AT-WD-11 (compaction_boundary join conflict, S-21-mod-conflict) | - | P1 |  |
| 120 | AT-WD-11 (compaction_boundary, S-21-mod) | - | P1 |  |
| 121 | AT-WF-01 | - | P1 |  |
| 122 | AT-WF-02 | - | P1 |  |
| 125 | BT-07 | - | P1 |  |
| 126 | CORE-20 (copy_attributed when the late slot differs from the rollup actor) | - | P1 |  |
| 128 | CR-F34 (DP-3; provisional) | - | P1 |  |
| 129 | CR-F5-repo-roots-case | - | P1 |  |
| 130 | D-12-roots | - | P1 | shows the watcher refusal-guard bug (H-1): PostCompact wrote under the refused root |
| 131 | D-12-roots-budget | - | P3 | its 'normal git' step needs FX-02; its slow-git step wrote a .watch file through the watcher refusal-guard bug (H-1) |
| 132 | D-18 B8 (handoff-turn, handoff-state, dispatch --handoff-ht) | - | P1 |  |
| 133 | DP-29 (no compaction_unresolved for a dispatch the mod closed: native-ran) | - | P1 |  |
| 134 | Dev-1-jobs-stream (AT-J-01 helper half, AT-J-03 write half, AT-J-09, AT-J-10 caller half) | - | P7 | also P1 (most of its lines are root-in-git) |
| 135 | F2-11-sweep-private | - | P1 |  |
| 136 | F2-2-stale-marker | - | P1 |  |
| 137 | F2-4-reconcile-state | - | P1 |  |
| 138 | F2-5-core-rows | - | P1 |  |
| 139 | F2-6-log-stdin | - | P1 |  |
| 140 | F2-7-stash-drop | - | P1 |  |
| 142 | M1-fallback-unwritable | - | P4 | also P1 |
| 143 | M1-measure-nonce-evidence | - | P1 |  |
| 144 | M1-sessionstart-budget | - | P3 |  |
| 145 | M3-reconcile-refused-root | - | P1 |  |
| 146 | M4-defer-open-only | - | P1 |  |
| 147 | PD-long-session | - | P1 |  |
| 148 | PRIV-02-symlinks | - | P1 | may hide a second cause (MSYS symlink emulation) |
| 150 | PRIV-08-redact-delimiters | - | P1 |  |
| 156 | RR-S21-01-swap | - | P1 |  |
| 157 | RR-S21-02-session-end | - | P1 |  |
| 158 | RR-S21-04-late-sweep | - | P1 |  |
| 159 | RR-S21-06-stale-bucket | - | P1 |  |
| 160 | RRP-07-sweep-scope-real | repo | P2 |  |
| 161 | S-21-event-order | - | P1 |  |
| 163 | SR-1.1-non-ascii-manifest | - | P1 |  |
| 164 | T02-prev-copy | - | P1 |  |
| 166 | ident-watch | - | P1 |  |
| 167 | AT-CF-01..04, AT-CF-06 | repo | P2 |  |
| 168 | AT-CF-02, AT-CF-03, AT-CF-06 | repo | P2 |  |
| 169 | AT-P5-05 skills (SKL-06) | repo | P2 |  |
| 170 | AT-PK-04 (PKG-RUNTIME A.4, store-path) | repo | P2 |  |
| 172 | AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json) | repo | P2 | triage first put it under shasum/make; its k8/k9 checks fail on 'effects unknown' from the no-stage publish, not on `make` (reclassed P2) |
| 173 | AT-QA-02-04-skills | repo | P4 | also P2 (REFUSED: root-in-git x12) |
| 174 | AT-QA-07-08-skills | repo | P2 |  |
| 175 | AT-RM-01, AT-RM-02, AT-RM-08, AT-RM-10 | repo | P2 |  |
| 176 | AT-RM-03 | repo | P2 | second layer likely after FX-02: C:/ toplevel in repo-mode compares |
| 177 | AT-RM-06, AT-RM-11, AT-RM-12 | repo | P2 |  |
| 178 | AT-RM-07 | repo | P2 | second layer likely after FX-02: C:/ toplevel in repo-mode compares |
| 179 | AT-RM-13 | repo | P2 | second layer likely after FX-02: C:/ toplevel in repo-mode compares |
| 180 | AT-RM-14 | repo | P2 | second layer likely after FX-02: C:/ toplevel in repo-mode compares |
| 181 | AT-ST-10 | repo | P8 | the next rename, to a name with a newline, is refused too |
| 182 | AT-ST-11 | repo | P2 |  |
| 183 | AT-TS-02, AT-TS-06 | repo | P2 |  |
| 184 | AT-TX-02, AT-TX-04, AT-TX-14, AT-AC-01 (T-TEXT E6, E7) | repo | P2 |  |
| 185 | HT-B-01 | repo | P2 | may show P5 after FX-02 |
| 186 | HT-B-02 | repo | P2 |  |
| 187 | HT-B-03 | repo | P2 |  |
| 188 | HT-EV-01 | repo | P2 |  |
| 189 | HT-EV-02 | repo | P2 |  |
| 190 | HT-HC-01 | repo | P5 | also P2 (steps 1, 2, 7: begin/evidence exit 3, publish no-stage) |
| 191 | HT-IN-01 | repo | P5 |  |
| 192 | HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10) | repo | P2 | may show P5 after FX-02 |
| 193 | HT-JV-02 (AT-J-04 rows 1, 2a, 2b) | repo | P5 |  |
| 194 | HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03) | repo | P2 | may show P5 after FX-02 |
| 195 | HT-JV-04 (DP-24 (b), (c); AT-J-04 rows 2a, 2b, 3) | repo | P5 |  |
| 196 | HT-JV-05 (CR-F8, CR-F11, CR-F12) | repo | P5 | also P2 (step 2 and CR-F8: no-stage) |
| 198 | HT-LO-01 | repo | P2 | second layer likely after FX-02: C:/ toplevel (locate.pm:185, git.pm:57-70) |
| 199 | HT-LT-01, HT-LT-02, HT-LT-03 | repo | P2 |  |
| 200 | HT-LT-04 (CR-F9, CR-F10) | repo | P2 | its CR-F9 step relies on a 0500 folder: hidden P4 |
| 201 | HT-LT-05 (CR-F9) | repo | P2 |  |
| 202 | HT-LT-06 (DP-28, CR-F9 residual) | repo | P2 |  |
| 203 | HT-ME-01 | repo | P2 | second layer likely after FX-02: native git.exe prints C:/ toplevel (git.pm:57-70), Perl on Windows |
| 204 | HT-PB-01 | repo | P2 |  |
| 205 | HT-PB-02 | repo | P2 |  |
| 206 | HT-PB-03 | repo | P2 |  |
| 207 | HT-PB-04 | repo | P2 |  |
| 208 | HT-PB-05 (CR-F29, DP-27) | repo | P2 |  |
| 209 | HT-PB-06 (CR-F29, DP-27) | repo | P2 |  |
| 210 | HT-PI-01 | repo | P2 | may show P5 after FX-02 |
| 212 | HT-RE-01 | repo | P2 |  |
| 213 | HT-SS-01 | repo | P2 |  |
| 214 | HT-SS-02 | repo | P2 |  |
| 215 | HT-SS-03 | repo | P2 |  |
| 216 | HT-ST-01 | repo | P2 |  |
| 217 | HT-VE-01 | repo | P2 |  |
| 220 | HT-WA-03 | - | P6 |  |

Passed (32): 3 AT-C-02-H, 4 AT-C-03, 8 AT-C-07, 65 AT-M6-06, 68 AT-P-11, 69 AT-P-13, 70 AT-P-13-main, 72 AT-P5-01/02 (P5 corpus), 89 AT-RN-01..05, 95 AT-ST-06 (no age rule), 104 AT-ST-12, 110 AT-TX-11 H half, 111 AT-WB-08 (helper part), 123 BH-6-runner-cleanup, 124 BT-04-H, 127 CR-F2-F6-codec-and-bounds, 141 FX-runner-setups, 149 PRIV-05-secret-corpus, 151 R-1-json-codec, 152 R-1-sha-fallback, 155 R-4-proc-stat-start-time, 162 SEC-redact-linear, 165 W9-stop-deadline, 171 AT-PR-01..04, 197 HT-LA-01, 211 HT-RC-01, 218 HT-WA-01, 219 HT-WA-02, 221 HT-WA-04, 222 HT-WA-05, 223 HT-WA-06, 224 HT-WA-07.

Skipped (3): 71 AT-P-14 (needs darwin), 153 R-4-linux-start-time (needs docker-image:node:20), 154 R-4-linux-start-time-floor (needs docker-image:perl:5.28-slim). The Mac baseline skipped 154 only.

## Appendix B: replay-perl, every FAIL record by group (run A)

Each record is in the group of the first difference its FAIL line shows (the log prints at most 3 differences per record without `--verbose`). The text after each id is that first difference, cut at 118 characters.

| Group | Records | Cause class and fix |
|---|---|---|
| R1 perl-drive-path-not-absolute | 276 | Perl on Windows: drive paths fail `m{^/}` and are compared as strings across C:/ and MSYS spellings (reclass; port W-PATH-2/3/5, FX-25) |
| R2 kit-tmp-in-git-worktree | 128 | kit: the replay's $TMP under C:\winkit\w\t is inside the kit's git work tree, so buckets read 'winkit' and git facts read branch r0b (FX-01) |
| R3 tool-file-identity-dev | 112 | replay tool: Python's st_dev is not MSYS's (the volume serial) in stored and compared dev:ino (FX-03) |
| R4 perl-wait-spec-drive-colon | 23 | shared spec (port requirement): the wait grammar's `[^:]+` path cannot hold a drive colon (FX-04) |
| R5 tool-len9-msys-tmp | 10 | replay tool: the plugin stage is padded in its C:\ form, the MSYS helper prints /tmp/... (9 bytes shorter) (FX-15); 8 also show Perl's extra git call from measure.pm:178 (R1 class) |
| R6 path-missing-make | 10 | environment difference, replay tool gap: the job runs `make`, which this PC's PATH lacks (FX-07, to N/A) |
| R7 perl-start-time-unreadable | 6 | Perl on Windows, expected (runbook pid-1 bullet): MSYS Perl reads no start time for the pid-1 stand-in, so the live owner reads unmeasured or ended (port: GetProcessTimes) |
| R8 noexec-queue-cmd | 6 | Git Bash/MSYS + replay tool gap: noacl reads a 0644/0600 '#!' stub as executable; no Windows N/A rule for a pre-state without its exec bit (FX-06) |
| R9 msys-argv-glob | 4 | Git Bash/MSYS: the MSYS runtime re-parses the native command line (quotes, GLOB_BRACE) (FX-09) |
| R10 tool-cctmp | 4 | replay tool: $CCTMP has no value on Windows, a replay error counted as FAIL (FX-12) |
| R11 replay-timeout | 4 | environment, intermittent: the Git Bash/MSYS process chain did not exit within 60 s after the helper finished (FX-11) |
| R12 tool-runner-pid-invisible | 2 | replay tool gap: $RUNNER_PID is a Windows pid MSYS kill 0 cannot see; #220/1/1 then also meets the start-time limit (FX-13) |
| R13 tool-json-argv-backslash | 1 | replay tool: a backslash $TMP inside a JSON argv value is no JSON (FX-08) |
| R14 replay-prestate-path-spelling | 1 | replay tool: a pre-state path written C:/ is compared by `eq` with the MSYS helper's /tmp root (begin.pm:336-337) (FX-20) |
| total | 587 | |

### R1 perl-drive-path-not-absolute (276 records)

```
AT-CF-01..04, AT-CF-06#167/10/1: exit 0 vs 3
AT-CF-01..04, AT-CF-06#167/11/1: stdout: line 2 col 1: b'cwd: $TMP/repo' vs b'handoff: not found $ROOT/repo/LAB-7/2026'
AT-CF-01..04, AT-CF-06#167/4/1: exit 0 vs 3
AT-CF-01..04, AT-CF-06#167/6/1: stdout: line 1 col 1: b'LINT carry-provenance line 9' vs b'REFUSED: no-stage'
AT-CF-01..04, AT-CF-06#167/8/1: stdout: line 1 col 1: b'LINT carry-approval line 10' vs b'REFUSED: no-stage'
AT-E-02#13/1/1: stdout: line 1 col 1: b'copied\t$TMP/tmpdir/scratch/small.txt\t~/.' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
AT-E-02#13/2/1: stdout: line 1 col 1: b'copied\t$TMP/tmpdir/cap/part-1.bin\t~/.cla' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
AT-E-03#14/1/1: stdout: line 1 col 1: b'copied\t$TMP/tmpdir/scratch/shared-result' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
AT-E-04#15/1/1: stdout: line 1 col 1: b'withheld\t$TMP/tmpdir/sweep/key-material.' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
AT-E-05#16/1/1: stdout: line 1 col 1: b'redacted\t$TMP/tmpdir/claude-tasks/tasks/' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
AT-E-07#18/1/1: stdout: line 1 col 1: b'copied\t$TMP/tmpdir/scratch/shared-result' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
AT-E-07#18/2/1: stdout: line 1 col 1: b'dup\t$TMP/tmpdir/scratch/shared-result.tx' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
AT-E-08#19/1/1: stdout: line 1 col 1: b'copied\t$TMP/tmpdir/scratch/new-result.tx' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
AT-IC-02 (none-mod-idle)#24/2/1: post "$DISP": missing
AT-IC-02 (none-mod-not-idle)#25/2/1: post "$DISP": missing
AT-IC-02 (notice-mod-idle)#26/2/1: post "$DISP": missing
AT-IC-02 (notice-mod-not-idle)#27/2/1: post "$DISP": missing
AT-IC-02 (return-mod-idle)#28/2/1: post "$DISP": missing
AT-P-06#66/1/1: post "$TMP/r": missing
AT-P-10#67/2/1: exit 0 vs 70
AT-P-10#67/3/1: exit 0 vs 70
AT-P5-05 skills (SKL-06)#169/2/1: stdout: JSON value $.bucket.path: '$TMP/räume/h/rëpo/LAB-7' vs '$TMP/rëpo/$TMP/räume/h/rëpo/LAB-7'
AT-P5-05 skills (SKL-06)#169/3/1: exit 0 vs 3
AT-P5-05 skills (SKL-06)#169/5/1: exit 0 vs 3
AT-P5-05 skills (SKL-06)#169/7/1: exit 0 vs 3
AT-P5-05 skills (SKL-06)#169/8/1: stdout: line 1 col 7: b'tier: 3' vs b'tier: none'
AT-P5-05 skills (SKL-06)#169/9/1: stdout: line 1 col 7: b'tier: 6' vs b'tier: none'
AT-P5-05#75/5/1: stdout: line 26 col 1: b'Over ~2,000 characters of decisions, fol' vs b'Aim for 6\xe2\x80\x9310K characters, 12K wi...
AT-P5-05#75/6/1: stdout: line 1 col 25: b'her: shadow \xc2\xb7 logs 2 KB in 1 sessions \xc2\xb7 share: /compactinu' vs b'her: shadow...
AT-PK-04 (PKG-RUNTIME A.4, store-path)#170/3/1: stdout: JSON type $.export_target: string vs null
AT-PK-04 (PKG-RUNTIME A.4, store-path)#170/5/1: exit 0 vs 3
AT-PK-04 (PKG-RUNTIME A.4, store-path)#170/6/1: stdout: JSON type $.export_target: string vs null
AT-PK-04 (PKG-RUNTIME A.4, store-path)#170/8/1: exit 0 vs 3
AT-PK-05, AT-P5-09, AT-J-08, AT-RM-05 (status lines, CORE-16)#79/3/1: post "$TMP/trace-3.log": content: line 3 col 1: b'git' vs b''
AT-PK-05, AT-P5-09, AT-J-08, AT-RM-05 (status lines, CORE-16)#79/4/1: post "$TMP/trace-4.log": content: line 3 col 1: b'git' vs b''
AT-PK-05, AT-P5-09, AT-J-08, AT-RM-05 (status lines, CORE-16)#79/5/1: post "$TMP/trace-5.log": content: line 3 col 1: b'git' vs b''
AT-PK-05, AT-P5-09, AT-J-08, AT-RM-05 (status lines, CORE-16)#79/6/1: post "$TMP/trace-6.log": content: line 3 col 1: b'git' vs b''
AT-PK-05, AT-P5-09, AT-J-08, AT-RM-05 (status lines, CORE-16)#79/7/1: post "$TMP/trace-7.log": content: line 3 col 1: b'git' vs b''
AT-PK-05, AT-P5-09, AT-J-08, AT-RM-05 (status lines, CORE-16)#79/8/1: post "$TMP/trace-8.log": content: line 3 col 1: b'git' vs b''
AT-PK-05, AT-P5-09, AT-J-08, AT-RM-05 (status lines, CORE-16)#79/9/1: post "$TMP/trace-9.log": content: line 3 col 1: b'git' vs b''
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/10/1: stdout: line 13 col 14: b'ask-command: ls -la /srv/prod-eu; echo "__exit $?"' vs b"ask-command: cd '$TMP/repo' && l...
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/12/1: stdout: line 10 col 14: b'ask-command: ls -la /srv/acme-eu1; echo "__exit $?"' vs b"ask-command: cd '$TMP/repo' && ...
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/13/1: post "$TMP/trace-13.log": content: line 5 col 1: b'git' vs b''
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/15/1: stdout: line 11 col 6: b'run: ls -la /srv/acme-eu1; echo "__exit $?"' vs b"run: cd '$TMP/repo' && ls -la /srv/acme-...
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/2/1: stdout: line 10 col 14: b'ask-command: ls -la /srv/prod-eu; echo "__exit $?"' vs b"ask-command: cd '$TMP/repo' && l...
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/3/1: stdout: line 10 col 6: b'run: ls -la product-build; echo "__exit $?"' vs b"run: cd '$TMP/repo' && ls -la product-bu...
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/4/1: post "$TMP/repo/.git/index": replaced by a new file vs kept as the same file (inode)
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/5/1: stdout: line 11 col 14: b'ask-command: ls -la /srv/prod-eu; echo "__exit $?"' vs b"ask-command: cd '$TMP/repo' && l...
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/7/1: stdout: line 10 col 6: b'run: ls -la /srv/prod-eu; echo "__exit $?"' vs b"run: cd '$TMP/repo' && ls -la /srv/prod-e...
AT-PR-01..04 (S-SETTINGS B: unattended_prod_reads, prod_patterns)#171/8/1: post "$TMP/trace-8.log": content: line 5 col 1: b'git' vs b''
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/11/1: stdout: line 10 col 14: b'ask-command: sh scripts/reindex.sh --env production; ' vs b"ask-command: cd '$TMP/repo' &...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/13/1: stdout: line 10 col 14: b'ask-command: kubectl get pods --context=acme-eu1; ech' vs b"ask-command: cd '$TMP/repo' &...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/15/1: stdout: line 10 col 14: b'ask-command: kubectl get pods --context=acme-eu1; ech' vs b"ask-command: cd '$TMP/repo' &...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/17/1: stdout: line 10 col 14: b'ask-command: kubectl get pods --context=acme-eu1; ech' vs b"ask-command: cd '$TMP/repo' &...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/19/1: exit 0 vs 3
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/4/1: exit 0 vs 3
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/7/1: stdout: line 10 col 14: b'ask-command: kubectl get pods --context prod-eu; echo' vs b"ask-command: cd '$TMP/repo' &...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/9/1: stdout: line 10 col 14: b'ask-command: kubectl get pods --context prod-eu; echo' vs b"ask-command: cd '$TMP/repo' &...
AT-QA-02-04-skills#173/11/1: exit 0 vs 3
AT-QA-02-04-skills#173/12/1: post "$TMP/trace-12.log": content: line 5 col 1: b'git' vs b''
AT-QA-02-04-skills#173/14/1: exit 0 vs 3
AT-QA-02-04-skills#173/15/1: post "$TMP/trace-15.log": content: line 5 col 1: b'git' vs b''
AT-QA-02-04-skills#173/3/1: exit 0 vs 3
AT-QA-02-04-skills#173/4/1: post "$TMP/repo/.git/index": replaced by a new file vs kept as the same file (inode)
AT-QA-07-08-skills#174/4/1: stdout: line 1 col 1: b'LINT queue-off line 21' vs b'REFUSED: no-stage'
AT-QA-07-08-skills#174/8/1: exit 0 vs 3
AT-RM-01, AT-RM-02, AT-RM-08, AT-RM-10#175/11/1: stdout: line 1 col 1: b'LINT private-path line 23 claude-project' vs b'REFUSED: no-stage'
AT-RM-01, AT-RM-02, AT-RM-08, AT-RM-10#175/14/1: exit 0 vs 3
AT-RM-01, AT-RM-02, AT-RM-08, AT-RM-10#175/15/1: stdout: JSON type $.export_target: string vs null
AT-RM-01, AT-RM-02, AT-RM-08, AT-RM-10#175/17/1: exit 0 vs 3
AT-RM-01, AT-RM-02, AT-RM-08, AT-RM-10#175/4/1: exit 0 vs 3
AT-RM-01, AT-RM-02, AT-RM-08, AT-RM-10#175/6/1: stdout: JSON type $.export_target: string vs null
AT-RM-01, AT-RM-02, AT-RM-08, AT-RM-10#175/8/1: exit 0 vs 3
AT-RM-01, AT-RM-02, AT-RM-08, AT-RM-10#175/9/1: stdout: JSON type $.export_target: string vs null
AT-RM-03#176/10/1: exit 0 vs 3
AT-RM-03#176/11/1: stdout: line 1 col 10: b'REFUSED: repo-decl-invalid' vs b'REFUSED: not-in-git'
AT-RM-03#176/2/1: post "$TMP/trace-2.log": content: line 4 col 1: b'git' vs b''
AT-RM-03#176/3/1: stdout: JSON type $.main_checkout: string vs null
AT-RM-03#176/4/1: exit 0 vs 3
AT-RM-03#176/6/1: exit 0 vs 3
AT-RM-03#176/9/1: exit 0 vs 3
AT-RM-05, AT-J-14#87/2/1: stdout: line 1 col 25: b'her: shadow \xc2\xb7 logs 1014 B in 1 sessions \xc2\xb7 share: /compacti' vs b'her: shadow...
AT-RM-05, AT-J-14#87/3/1: stdout: line 1 col 25: b'her: shadow \xc2\xb7 logs 1 KB in 1 sessions \xc2\xb7 share: /compactinu' vs b'her: shadow...
AT-RM-05, AT-J-14#87/4/1: stdout: line 1 col 25: b'her: shadow \xc2\xb7 logs 1 KB in 1 sessions \xc2\xb7 share: /compactinu' vs b'her: shadow...
AT-RM-05, AT-J-14#87/5/1: stdout: line 1 col 25: b'her: shadow \xc2\xb7 logs 2 KB in 1 sessions \xc2\xb7 share: /compactinu' vs b'her: shadow...
AT-RM-05, AT-J-14#87/6/1: stdout: line 1 col 25: b'her: shadow \xc2\xb7 logs 3 KB in 1 sessions \xc2\xb7 share: /compactinu' vs b'her: shadow...
AT-RM-06, AT-RM-11, AT-RM-12#177/11/1: exit 0 vs 3
AT-RM-06, AT-RM-11, AT-RM-12#177/13/1: stdout: line 1 col 7: b'tier: 6' vs b'tier: none'
AT-RM-06, AT-RM-11, AT-RM-12#177/2/1: stdout: JSON type $.export_target: string vs null
AT-RM-06, AT-RM-11, AT-RM-12#177/4/1: exit 0 vs 3
AT-RM-06, AT-RM-11, AT-RM-12#177/5/1: stdout: line 9 col 1: b'export: $TMP/w/.claude/handoffs/LAB-7/20' vs b'production: forbid \xc2\xb7 patterns: prod-tok'
AT-RM-06, AT-RM-11, AT-RM-12#177/7/1: stdout: line 9 col 1: b'export: $TMP/w/.claude/handoffs/LAB-7/20' vs b'production: forbid \xc2\xb7 patterns: prod-tok'
AT-RM-06, AT-RM-11, AT-RM-12#177/8/1: stdout: line 4 col 13: b'candidate: $TMP/w/.claude/handoffs/LAB-9/2026-10-21_' vs b'candidate: $ROOT/m/LAB-7/2026-1...
AT-RM-06, AT-RM-11, AT-RM-12#177/9/1: stdout: line 1 col 7: b'tier: 5' vs b'tier: none'
AT-RM-07#178/2/1: exit 0 vs 3
AT-RM-07#178/4/1: stdout: JSON type $.export_target: string vs null
AT-RM-07#178/5/1: exit 0 vs 3
AT-RM-07#178/7/1: stdout: line 1 col 1: b'LINT headings missing User constraints' vs b'REFUSED: no-stage'
AT-RM-07#178/9/1: exit 0 vs 3
AT-RM-13#179/10/1: exit 0 vs 3
AT-RM-13#179/4/1: exit 0 vs 3
AT-RM-13#179/7/1: exit 0 vs 3
AT-RM-14#180/3/1: exit 0 vs 3
AT-RM-14#180/4/1: exit 0 vs 3
AT-RM-14#180/7/1: exit 0 vs 3
AT-RM-14#180/8/1: stdout: line 9 col 1: b'export: $TMP/repo/.claude/handoffs/LAB-9' vs b'source: repo'
AT-RM-15, AT-RM-16#88/2/1: stdout: line 1 col 25: b'her: shadow \xc2\xb7 logs 764 B in 1 sessions \xc2\xb7 share: /compactin' vs b'her: shadow...
AT-TS-02, AT-TS-06#183/11/1: stdout: line 1 col 1: b'LINT time-format line 6' vs b'REFUSED: no-stage'
AT-TS-02, AT-TS-06#183/13/1: stdout: line 1 col 1: b'LINT unprinted-time line 6' vs b'REFUSED: no-stage'
AT-TS-02, AT-TS-06#183/15/1: exit 0 vs 3
AT-TS-02, AT-TS-06#183/16/1: stdout: line 2 col 1: b'cwd: $TMP/repo' vs b'handoff: not found $ROOT/repo/LAB-7/2026'
AT-TS-02, AT-TS-06#183/17/1: stdout: line 2 col 1: b'cwd: $TMP/repo' vs b'handoff: not found $ROOT/repo/LAB-7/2026'
AT-TS-02, AT-TS-06#183/3/1: exit 0 vs 3
AT-TS-02, AT-TS-06#183/5/1: stdout: line 1 col 1: b'LINT time-format line 6' vs b'REFUSED: no-stage'
AT-TS-02, AT-TS-06#183/7/1: stdout: line 1 col 1: b'LINT time-format line 23' vs b'REFUSED: no-stage'
AT-TS-02, AT-TS-06#183/9/1: stdout: line 1 col 1: b'LINT time-format line 6' vs b'REFUSED: no-stage'
AT-TX-02, AT-TX-04, AT-TX-14, AT-AC-01 (T-TEXT E6, E7)#184/13/1: exit 0 vs 3
AT-TX-02, AT-TX-04, AT-TX-14, AT-AC-01 (T-TEXT E6, E7)#184/16/1: exit 0 vs 3
AT-TX-02, AT-TX-04, AT-TX-14, AT-AC-01 (T-TEXT E6, E7)#184/19/1: exit 0 vs 3
AT-TX-02, AT-TX-04, AT-TX-14, AT-AC-01 (T-TEXT E6, E7)#184/4/1: stdout: line 1 col 1: b'LINT headings line 17' vs b'REFUSED: no-stage'
AT-TX-02, AT-TX-04, AT-TX-14, AT-AC-01 (T-TEXT E6, E7)#184/6/1: exit 0 vs 3
AT-WD-11 (compaction_boundary join conflict, S-21-mod-conflict)#119/5/1: post "$WATCH/$SID.classic.jsonl": content: JSON value $[5].missing: 2 vs 0
AT-WD-11 (compaction_boundary, S-21-mod)#120/5/1: post "$WATCH/$SID.classic.jsonl": content: JSON value $[5].missing: 2 vs 0
CR-F5-repo-roots-case#129/2/1: stdout: line 17 col 15: b'handoff mode: repo (accepted)' vs b'handoff mode: private (not-declared)'
D-12-roots#130/1/1: stdout: line 2 col 10: b'REFUSED: root-in-git' vs b'REFUSED: write-error'
D-12-roots#130/2/1: exit 0 vs 3
D-12-roots#130/3/1: post "$TMP/w3": missing
D-12-roots#130/4/1: post "$TMP/trace-4.log": missing
D-12-roots#130/5/1: post "$TMP/trace-5.log": missing
D-12-roots-budget#131/2/1: post "$ROOT": missing
HT-B-02#186/3/1: exit 0 vs 3
HT-B-02#186/4/1: stdout: JSON value $.own_latest.unchanged: True vs False
HT-B-03#187/6/1: exit 0 vs 3
HT-EV-01#188/14/1: exit 0 vs 3
HT-EV-01#188/6/1: exit 0 vs 3
HT-EV-02#189/2/1: exit 0 vs 3
HT-HC-01#190/2/1: exit 0 vs 3
HT-HC-01#190/7/1: exit 0 vs 3
HT-IN-01#191/1/1: exit 0 vs 3
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/10/1: stdout: line 10 col 14: b'ask-command: ls -la lib; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la l...
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/14/1: stdout: line 10 col 14: b'ask-command: ls -la forged; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -l...
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/16/1: stdout: line 10 col 14: b'ask-command: git push origin feature/LAB-7-retry; ech' vs b"ask-command: cd '$TMP/repo' &...
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/17/1: stdout: line 10 col 14: b'ask-command: sh scripts/t.sh; echo "__exit $?"' vs b"ask-command: cd '$TMP/repo' && sh sc...
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/18/1: stdout: line 10 col 6: b'run: ls -la bin; echo "__exit $?"' vs b'run: cd \'$TMP/repo\' && ls -la bin; echo "__ex'
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/19/1: stdout: line 10 col 6: b'run: ls -la app; echo "__exit $?"' vs b'run: cd \'$TMP/repo\' && ls -la app; echo "__ex'
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/20/1: stdout: line 10 col 14: b'ask-command: ls -la app; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la a...
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/3/1: stdout: line 10 col 14: b'ask-command: ls -la app; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la a...
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/5/1: stdout: line 10 col 14: b'ask-command: ls -la app; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la a...
HT-JV-01 (AT-J-03, 04, 06, 07, 08, 09, 10)#192/7/1: stdout: line 10 col 14: b'ask-command: ls -la app; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la a...
HT-JV-02 (AT-J-04 rows 1, 2a, 2b)#193/3/1: stdout: line 10 col 14: b'ask-command: ls -la lib; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la l...
HT-JV-02 (AT-J-04 rows 1, 2a, 2b)#193/5/1: stdout: line 10 col 6: b'run: ls -la doc; echo "__exit $?"' vs b'run: cd \'$TMP/repo\' && ls -la doc; echo "__ex'
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/10/1: stdout: line 10 col 14: b'ask-command: sh build.sh | tee build.log; echo "__exi' vs b"ask-command: cd '$TMP/repo' &...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/11/1: stdout: line 10 col 14: b'ask-command: sh build.sh $(cat target); echo "__exit ' vs b"ask-command: cd '$TMP/repo' &...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/12/1: stdout: line 10 col 14: b'ask-command: sh build.sh; rm a; echo "__exit $?"' vs b"ask-command: cd '$TMP/repo' && sh ...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/13/1: stdout: line 10 col 14: b'ask-command: sh build.sh <(sh wipe.sh); echo "__exit ' vs b"ask-command: cd '$TMP/repo' &...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/14/1: stdout: line 10 col 14: b'ask-command: sh build.sh >(sh wipe.sh); echo "__exit ' vs b"ask-command: cd '$TMP/repo' &...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/15/1: stdout: line 10 col 14: b'ask-command: sh build.sh $\'\\\'\' ; sh wipe.sh; echo "__' vs b"ask-command: cd '$TMP/rep...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/16/1: stdout: line 10 col 14: b'ask-command: sh build.sh "${ sh wipe.sh; }"; echo "__' vs b'ask-command: cd \'$TMP/repo\'...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/17/1: stdout: line 10 col 14: b'ask-command: sh build.sh *(e:\'sh wipe.sh\':); echo "__' vs b"ask-command: cd '$TMP/repo'...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/18/1: stdout: line 10 col 14: b'ask-command: git push origin feature/LAB-7-retry; ech' vs b"ask-command: cd '$TMP/repo' &...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/19/1: stdout: line 6 col 22: b'ignal: V6 no-effect fail (1 expected output(s) written since' vs b'ignal: V6 no-effect pas...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/20/1: exit 0 vs 3
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/22/1: stdout: line 10 col 14: b'ask-command: ls -la bin; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la b...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/23/1: exit 0 vs 3
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/4/1: exit 0 vs 3
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/6/1: stdout: line 10 col 14: b'ask-command: ls -la lib; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la l...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/7/1: exit 0 vs 3
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/8/1: stdout: line 10 col 14: b'ask-command: sh build.sh --profile prod; echo "__exit' vs b"ask-command: cd '$TMP/repo' &...
HT-JV-03 (AT-J-05, AT-J-08, AT-RA-01, AT-RA-02, AT-PR-03)#194/9/1: stdout: line 10 col 14: b'ask-command: sh build.sh && ./scripts/wipe-db.sh; ech' vs b"ask-command: cd '$TMP/repo' &...
HT-JV-04 (DP-24 (b), (c); AT-J-04 rows 2a, 2b, 3)#195/11/1: stdout: line 10 col 14: b'ask-command: ls -la app; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la a...
HT-JV-04 (DP-24 (b), (c); AT-J-04 rows 2a, 2b, 3)#195/6/1: stdout: line 10 col 14: b'ask-command: ls -la app; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la a...
HT-JV-04 (DP-24 (b), (c); AT-J-04 rows 2a, 2b, 3)#195/7/1: stdout: line 10 col 14: b'ask-command: ls -la app; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la a...
HT-JV-05 (CR-F8, CR-F11, CR-F12)#196/4/1: exit 0 vs 3
HT-JV-05 (CR-F8, CR-F11, CR-F12)#196/5/1: exit 0 vs 3
HT-JV-05 (CR-F8, CR-F11, CR-F12)#196/6/1: stdout: line 10 col 6: b'run: ls -la doc; echo "__exit $?"' vs b'run: cd \'$TMP/repo\' && ls -la doc; echo "__ex'
HT-JV-05 (CR-F8, CR-F11, CR-F12)#196/7/1: stdout: line 10 col 14: b'ask-command: ls -la doc; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la d...
HT-JV-05 (CR-F8, CR-F11, CR-F12)#196/8/1: stdout: line 10 col 14: b'ask-command: ls -la lib; echo "__exit $?"' vs b'ask-command: cd \'$TMP/repo\' && ls -la l...
HT-LO-01#198/1/1: stdout: line 11 col 1: b'state-file: $TMP/repo/.planning/HANDOFF.' vs b'draft: $ROOT/repo/LAB-7/.staging/1111111'
HT-LO-01#198/10/1: stdout: line 11 col 1: b'state-file: $TMP/repo/.planning/HANDOFF.' vs b'draft: $ROOT/repo/LAB-7/.staging/1111111'
HT-LO-01#198/11/1: stdout: line 11 col 1: b'state-file: $TMP/repo/.planning/HANDOFF.' vs b'draft: $ROOT/repo/LAB-7/.staging/1111111'
HT-LO-01#198/12/1: stdout: line 11 col 1: b'state-file: $TMP/repo/.planning/HANDOFF.' vs b'draft: $ROOT/repo/LAB-7/.staging/1111111'
HT-LO-01#198/2/1: stdout: line 1 col 7: b'tier: 1' vs b'tier: 3'
HT-LO-01#198/3/1: stdout: line 1 col 7: b'tier: 2' vs b'tier: 3'
HT-LO-01#198/4/1: stdout: line 1 col 7: b'tier: 2' vs b'tier: 3'
HT-LO-01#198/5/1: stdout: line 1 col 7: b'tier: 2' vs b'tier: 3'
HT-LO-01#198/6/1: stdout: line 1 col 7: b'tier: 1' vs b'tier: 3'
HT-LO-01#198/7/1: stdout: line 1 col 7: b'tier: 1' vs b'tier: 6'
HT-LO-01#198/8/1: stdout: line 11 col 1: b'state-file: $TMP/repo/.planning/HANDOFF.' vs b'draft: $ROOT/repo/LAB-7/.staging/1111111'
HT-LO-01#198/9/1: stdout: line 11 col 1: b'state-file: $TMP/repo/.planning/HANDOFF.' vs b'draft: $ROOT/repo/LAB-7/.staging/1111111'
HT-LT-01, HT-LT-02, HT-LT-03#199/11/1: stdout: JSON value $.own_latest.unchanged: True vs False
HT-LT-01, HT-LT-02, HT-LT-03#199/13/1: stdout: line 1 col 10: b'REFUSED: handoff-exists $ROOT/repo/LAB-7/2026-10-' vs b'REFUSED: no-stage'
HT-LT-01, HT-LT-02, HT-LT-03#199/9/1: exit 0 vs 3
HT-LT-04 (CR-F9, CR-F10)#200/11/1: exit 0 vs 3
HT-LT-05 (CR-F9)#201/6/1: stdout: line 1 col 10: b'REFUSED: handoff-exists $ROOT/repo/LAB-7/other-na' vs b'REFUSED: no-stage'
HT-LT-05 (CR-F9)#201/8/1: exit 0 vs 3
HT-LT-06 (DP-28, CR-F9 residual)#202/10/1: stdout: JSON value $.own_latest.unchanged: True vs False
HT-LT-06 (DP-28, CR-F9 residual)#202/13/1: stdout: line 1 col 10: b'REFUSED: handoff-exists $ROOT/repo/LAB-7/2026-10-' vs b'REFUSED: no-stage'
HT-LT-06 (DP-28, CR-F9 residual)#202/5/1: exit 70 vs 3
HT-LT-06 (DP-28, CR-F9 residual)#202/7/1: exit 0 vs 3
HT-ME-01#203/1/1: stdout: line 2 col 1: b'cwd: $TMP/repo' vs b'handoff: not found $ROOT/repo/LAB-7/2026'
HT-PB-01#204/11/1: stdout: line 1 col 1: b'LINT headings title' vs b'REFUSED: no-stage'
HT-PB-01#204/13/1: stdout: line 1 col 1: b'LINT meta-in-draft line 22' vs b'REFUSED: no-stage'
HT-PB-01#204/15/1: stdout: line 1 col 1: b'LINT resume-lines line 2' vs b'REFUSED: no-stage'
HT-PB-01#204/17/1: stdout: line 1 col 1: b'LINT step1-mismatch line 2' vs b'REFUSED: no-stage'
HT-PB-01#204/19/1: stdout: line 1 col 1: b'LINT none-form Open questions' vs b'REFUSED: no-stage'
HT-PB-01#204/21/1: stdout: line 1 col 1: b'LINT ephemeral-path line 22' vs b'REFUSED: no-stage'
HT-PB-01#204/23/1: stdout: line 1 col 1: b'LINT live-asof line 16' vs b'REFUSED: no-stage'
HT-PB-01#204/25/1: stdout: line 1 col 1: b'LINT unprinted-time line 12' vs b'REFUSED: no-stage'
HT-PB-01#204/27/1: stdout: line 1 col 1: b'LINT time-format line 12' vs b'REFUSED: no-stage'
HT-PB-01#204/29/1: stdout: line 1 col 1: b'LINT id-range line 10' vs b'REFUSED: no-stage'
HT-PB-01#204/3/1: stdout: line 1 col 1: b'LINT headings missing Open questions' vs b'REFUSED: no-stage'
HT-PB-01#204/31/1: stdout: line 1 col 1: b'LINT headings line 23' vs b'REFUSED: no-stage'
HT-PB-01#204/34/1: stdout: line 1 col 1: b'LINT recipe-placeholder restart/B-2.md:3' vs b'REFUSED: no-stage'
HT-PB-01#204/36/1: stdout: line 1 col 1: b'LINT recipe-script restart/B-2.md:2' vs b'REFUSED: no-stage'
HT-PB-01#204/38/1: stdout: line 1 col 1: b'LINT recipe-spawn restart/B-2.md:5' vs b'REFUSED: no-stage'
HT-PB-01#204/40/1: stdout: line 1 col 1: b'LINT secret-hard restart/B-2.md rules=au' vs b'REFUSED: no-stage'
HT-PB-01#204/43/1: stdout: line 1 col 1: b'LINT secret-hard body.md rules=auth-head' vs b'REFUSED: no-stage'
HT-PB-01#204/45/1: exit 0 vs 3
HT-PB-01#204/5/1: stdout: line 1 col 1: b'LINT headings line 17' vs b'REFUSED: no-stage'
HT-PB-01#204/7/1: stdout: line 1 col 1: b'LINT headings line 15' vs b'REFUSED: no-stage'
HT-PB-01#204/9/1: stdout: line 1 col 1: b'LINT headings title' vs b'REFUSED: no-stage'
HT-PB-02#205/3/1: exit 0 vs 3
HT-PB-02#205/4/1: stdout: JSON value $.own_latest.unchanged: True vs False
HT-PB-02#205/6/1: exit 0 vs 3
HT-PB-03#206/2/1: exit 0 vs 3
HT-PB-03#206/4/1: exit 0 vs 3
HT-PB-03#206/6/1: exit 0 vs 3
HT-PB-03#206/7/1: stdout: line 1 col 10: b'REFUSED: already-published' vs b'REFUSED: no-stage'
HT-PB-04#207/10/1: exit 0 vs 3
HT-PB-04#207/3/1: stdout: line 1 col 1: b'LINT id-range line 10' vs b'REFUSED: no-stage'
HT-PB-04#207/5/1: stdout: line 1 col 1: b'LINT unprinted-time line 23' vs b'REFUSED: no-stage'
HT-PB-04#207/7/1: stdout: line 1 col 1: b'LINT time-format line 23' vs b'REFUSED: no-stage'
HT-PB-05 (CR-F29, DP-27)#208/4/1: stdout: line 1 col 1: b'LINT unprinted-time line 11' vs b'REFUSED: no-stage'
HT-PB-05 (CR-F29, DP-27)#208/6/1: exit 0 vs 3
HT-PB-06 (CR-F29, DP-27)#209/4/1: stdout: line 1 col 1: b'LINT unprinted-time line 11' vs b'REFUSED: no-stage'
HT-PB-06 (CR-F29, DP-27)#209/6/1: stdout: line 1 col 1: b'LINT unprinted-time line 11' vs b'REFUSED: no-stage'
HT-PB-06 (CR-F29, DP-27)#209/8/1: exit 0 vs 3
HT-PI-01#210/1/1: exit 0 vs 3
HT-PI-01#210/3/1: exit 0 vs 3
HT-PI-01#210/5/1: stdout: line 1 col 10: b'REFUSED: pin-locked' vs b'REFUSED: not-found'
HT-PI-01#210/7/1: stdout: line 1 col 14: b'REFUSED: not-under-root' vs b'REFUSED: not-found'
HT-PI-01#210/8/1: stdout: line 1 col 10: b'REFUSED: lane-id' vs b'REFUSED: not-found'
HT-RC-01#211/1/1: post "$WATCH/$SID.classic.jsonl": content: JSON value $.handoff: 'repo/LAB-7/x.md' vs 'external'
HT-RE-01#212/2/1: exit 0 vs 3
HT-RE-01#212/4/1: exit 0 vs 3
HT-RE-01#212/5/1: exit 0 vs 3
HT-RE-01#212/6/1: exit 0 vs 3
HT-RE-01#212/7/1: exit 64 vs 3
HT-SS-01#213/1/1: exit 0 vs 3
HT-SS-01#213/2/1: exit 0 vs 3
HT-SS-01#213/3/1: stdout: line 1 col 10: b'REFUSED: withheld' vs b'REFUSED: not-found'
HT-SS-02#214/1/1: exit 0 vs 3
HT-SS-02#214/2/1: exit 0 vs 3
HT-SS-02#214/3/1: exit 0 vs 3
HT-SS-02#214/4/1: stdout: line 1 col 10: b'REFUSED: withheld' vs b'REFUSED: not-found'
HT-SS-03#215/1/1: stdout: line 1 col 10: b'REFUSED: withheld' vs b'REFUSED: not-found'
HT-SS-03#215/2/1: stdout: line 1 col 10: b'REFUSED: withheld' vs b'REFUSED: not-found'
HT-ST-01#216/2/1: exit 0 vs 3
HT-ST-01#216/3/1: exit 0 vs 3
HT-VE-01#217/2/1: exit 0 vs 3
HT-VE-01#217/6/1: exit 0 vs 3
HT-VE-01#217/9/1: exit 0 vs 3
M1-measure-nonce-evidence#143/1/1: stdout: line 1 col 1: b'copied\t$TMP/tmpdir/scratch/shared-result' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
M3-reconcile-refused-root#145/1/1: post "$TMP/trace-1.log": missing
M3-reconcile-refused-root#145/2/1: post "$TMP/trace-2.log": missing
M3-reconcile-refused-root#145/3/1: post "$TMP/trace-3.log": missing
M3-reconcile-refused-root#145/4/1: post "$TMP/trace-4.log": missing
M3-reconcile-refused-root#145/5/1: post "$TMP/trace-5.log": missing
M3-reconcile-refused-root#145/6/1: post "$TMP/trace-6.log": missing
M3-reconcile-refused-root#145/7/1: post "$TMP/safe": missing
M3-reconcile-refused-root#145/8/1: post "$TMP/safe/work/general/compact/unattributed": missing
PRIV-08-redact-delimiters#150/1/1: stdout: line 1 col 1: b'redacted\t$TMP/tmpdir/keys.json\t~/.claude' vs b'TOTAL copied=0 dup=0 ref_only=0 redacted'
S-21-event-order#161/9/1: post "$WATCH/22222222-2222-4333-8444-555555555555/scratchpad.json": missing
ident-watch#166/1/1: stdout: JSON value $.watch: '$WATCH' vs '$TMP/$WATCH'
ident-watch#166/2/1: stdout: JSON value $.watch: '$HOME/.claude/handoffs/.watch' vs '$TMP/$TMP/example-repo/logs'
ident-watch#166/4/1: stdout: JSON type $.watch: null vs string
```

### R2 kit-tmp-in-git-worktree (128 records)

```
AT-AC-02 (rollup acuity and acuity_floor)#1/1/1: post "$ROOT/winkit": unexpected
AT-AC-02 (rollup acuity and acuity_floor)#1/2/1: post "$ROOT/winkit": unexpected
AT-AC-02 (rollup acuity and acuity_floor)#1/3/1: post "$ROOT/winkit": unexpected
AT-C-07#8/2/1: stdout: JSON value $.hookSpecificOutput.additionalContext: 'The <name> plugin adds this after compaction (<sto...
AT-C-08#9/12/1: post "$ROOT/winkit": unexpected
AT-C-08#9/15/1: post "$ROOT/winkit": unexpected
AT-C-08#9/2/1: post "$ROOT/winkit": unexpected
AT-C-08#9/3/1: post "$ROOT/winkit": unexpected
AT-C-08#9/4/1: post "$ROOT/winkit": unexpected
AT-C-08#9/6/1: post "$ROOT/winkit": unexpected
AT-C-08#9/8/1: post "$ROOT/winkit": unexpected
AT-C-08#9/9/1: post "$ROOT/winkit": unexpected
AT-C-09#10/3/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
AT-E-06#17/1/1: post "$ROOT/example-repo": missing
AT-IC-10 (SessionStart clear prints nothing)#29/2/1: post "$ROOT/.sessions/by-pid/424242-1792562400.live-11111111.json": content: JSON type $.worktree: null vs string
AT-IC-10 (SessionStart clear prints nothing)#29/4/1: stdout: JSON value $.hookSpecificOutput.additionalContext: 'The <name> plugin adds this after compaction (<sto...
AT-M1-09#36/1/1: stdout: JSON value $.hookSpecificOutput.additionalContext: 'The <name> plugin adds this after compaction (<sto...
AT-M1-10#37/1/1: stdout: JSON value $.hookSpecificOutput.additionalContext: 'The <name> plugin adds this after compaction (<sto...
AT-M1-10#37/3/1: post "$ROOT/winkit": unexpected
AT-M1-15#38/1/1: stdout: JSON value $.hookSpecificOutput.additionalContext: 'The <name> plugin adds this after compaction (<sto...
AT-M1-15#38/2/1: stdout: JSON value $.hookSpecificOutput.additionalContext: 'The <name> plugin adds this after compaction (<sto...
AT-M3-03#41/1/1: post "$ROOT/winkit": unexpected
AT-M3-03#41/2/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
AT-M3-03#41/3/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
AT-M3-05#42/1/1: post "$ROOT/winkit": unexpected
AT-M3-07, AT-S-02#44/10/1: stdout: line 2 col 33: b'~/.claude/handoffs/work/general/compact/<wall-clock:DDDD-DD-' vs b'~/.claude/handoffs/wink...
AT-M3-07, AT-S-02#44/11/1: post "$ROOT/winkit": unexpected
AT-M3-07, AT-S-02#44/12/1: post "$ROOT/winkit": unexpected
AT-M3-07, AT-S-02#44/2/1: post "$ROOT/winkit": unexpected
AT-M3-07, AT-S-02#44/3/1: post "$ROOT/winkit": unexpected
AT-M3-07, AT-S-02#44/4/1: post "$ROOT/winkit": unexpected
AT-M3-07, AT-S-02#44/5/1: post "$ROOT/winkit": unexpected
AT-M3-07, AT-S-02#44/6/1: post "$ROOT/winkit": unexpected
AT-M3-07, AT-S-02#44/7/1: post "$ROOT/winkit": unexpected
AT-M3-07, AT-S-02#44/8/1: post "$ROOT/winkit": unexpected
AT-M3-15#49/2/1: stdout: line 2 col 33: b'~/.claude/handoffs/work/general/compact/<wall-clock:DDDD-DD-' vs b'~/.claude/handoffs/wink...
AT-M3-15#49/5/1: post "$ROOT/winkit": unexpected
AT-M3-16#50/3/1: post "$ROOT/winkit": unexpected
AT-M3-16#50/4/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
AT-M3-17#51/1/1: post "$ROOT/winkit": unexpected
AT-M3-17#51/2/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
AT-M4-02#52/1/1: post "$ROOT/winkit": unexpected
AT-M4-03#53/2/1: post "$ROOT/winkit": unexpected
AT-M4-03#53/4/1: post "$ROOT/winkit": unexpected
AT-M4-03#53/6/1: post "$ROOT/winkit": unexpected
AT-M5-01#56/1/1: post "$ROOT/winkit": unexpected
AT-M5-02#57/4/1: post "$ROOT/plain-dir": missing
AT-M5-04#59/1/1: stdout: line 2 col 33: b'~/.claude/handoffs/work/general/compact/<wall-clock:DDDD-DD-' vs b'~/.claude/handoffs/wink...
AT-M5-04#59/2/1: stdout: line 2 col 33: b'~/.claude/handoffs/work/general/compact/2026-10-21_14-05-12_' vs b'~/.claude/handoffs/wink...
AT-M5-07#61/2/1: post "$ROOT/winkit": unexpected
AT-M5-07#61/3/1: post "$ROOT/winkit": unexpected
AT-M5-07#61/4/1: post "$ROOT/winkit": unexpected
AT-P5-01, AT-P5-02 (shapes)#73/2/1: post "$ROOT/c73": missing
AT-P5-04#74/1/1: post "$ROOT/c74": missing
AT-P5-04#74/2/1: post "$ROOT/c74/general/compact/subagents/2026-10-21_14-05-12_11111111-aa9a00b3f_c1-aa0000-2.md": missing
AT-P5-04#74/3/1: post "$ROOT/c74/general/compact/2026-10-21_14-05-12_11111111_c1-aa0000-3.md": missing
AT-P5-04#74/4/1: post "$ROOT/c74/general/compact/subagents/2026-10-21_14-05-12_11111111_c2-aa0000-4.md": missing
AT-P5-04#74/5/1: post "$ROOT/c74/general/compact/2026-10-21_14-05-12_11111111_c2-aa0000-5.md": missing
AT-P5-10, AT-P5-11, AT-P5-12#76/1/1: post "$ROOT/.sessions/by-pid/424242-1792562400.live-11111111.json": content: JSON type $.worktree: null vs string
AT-PR-05 (checkpoint consent field)#81/1/1: stdout: JSON type $.git: string vs object
AT-PR-05 (checkpoint consent field)#81/2/1: stdout: JSON type $.git: string vs object
AT-PR-05 (checkpoint consent field)#81/3/1: stdout: JSON type $.git: string vs object
AT-PR-05 (checkpoint consent field)#81/4/1: stdout: JSON type $.git: string vs object
AT-PR-05 (checkpoint consent field)#81/5/1: stdout: JSON type $.git: string vs object
AT-QA-05 (helper part)#85/1/1: stdout: JSON type $.git: string vs object
AT-QA-05 (helper part)#85/3/1: stdout: JSON type $.git: string vs object
AT-ST-01, AT-ST-02 (RRP-04 mismatch settle)#90/1/1: post "$ROOT/winkit": unexpected
AT-ST-01, AT-ST-02 (RRP-04 mismatch settle)#90/2/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
AT-ST-01, AT-ST-02 (RRP-04 mismatch settle)#90/3/1: post "$ROOT/winkit": unexpected
AT-ST-01, AT-ST-02 (RRP-04 mismatch settle)#90/4/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
AT-ST-03 (RRP-05 final mode)#91/2/1: post "$ROOT/winkit": unexpected
AT-ST-04 (RRP-05 cross-session finish via an ended- record)#92/2/1: post "$ROOT/.sessions/by-pid/424242-1792562400.live-11111111.json": content: JSON type $.worktree: null vs string
AT-ST-05 a, e (crash eligibility, provisional C-STORE-1)#93/6/1: post "$ROOT/.sessions/by-pid/424242-1792562400.live-11111111.json": content: JSON type $.worktree: null vs string
AT-ST-05 b, c, d, f (finish eligibility)#94/7/1: post "$ROOT/winkit": unexpected
AT-ST-07 (backstop full scan)#96/2/1: post "$ROOT/.sessions/by-pid/424242-1792562400.live-11111111.json": content: JSON type $.worktree: null vs string
AT-ST-07 (backstop full scan)#96/4/1: post "$ROOT/winkit": unexpected
AT-ST-07 (backstop full scan)#96/5/1: post "$ROOT/winkit": unexpected
AT-ST-07 (backstop full scan)#96/6/1: post "$ROOT/winkit": unexpected
AT-ST-08 (fill by nonce, P5 replay)#97/2/1: post "$ROOT/example-repo": missing
AT-ST-08 (fill by nonce, P5 replay)#97/3/1: post "$ROOT/example-repo/general/compact/subagents/2026-10-21_14-01-08_5e55a001_c2-f5d2cc.md": missing
AT-ST-08 (fill by nonce, P5 replay)#97/4/1: post "$ROOT/example-repo/general/compact/subagents/2026-10-21_14-01-18_5e55a001_c3-d21582.md": missing
AT-ST-08 (fill by nonce, P5 replay)#97/5/1: post "$ROOT/example-repo/general/compact/subagents/2026-10-21_14-01-30_5e55a001_c4-4dae03.md": missing
AT-ST-08 (fill by nonce, P5 replay)#97/6/1: post "$ROOT/example-repo/general/compact/subagents/2026-10-21_14-01-42_5e55a001_c5-228e0c.md": missing
AT-ST-08 (fill by nonce, P5 replay)#97/7/1: post "$ROOT/example-repo/general/compact/subagents/2026-10-21_14-01-53_5e55a001_c6-084ad8.md": missing
AT-ST-09 a (fill by body sha, fill-joins)#98/3/1: post "$ROOT/example-repo": missing
AT-ST-09 b (no fill when two agents are near, fill-joins)#99/3/1: post "$ROOT/example-repo": missing
AT-ST-09 c (fill by time when exactly one agent row is in the window, fill-joins)#100/3/1: post "$ROOT/example-repo": missing
AT-ST-09 c (fill: a failed verification keeps the old copy, fill-joins)#101/3/1: post "$ROOT/example-repo": missing
AT-ST-09 c, d (fill: a failed verification keeps the old copy; main and unattributed copies untouched)#102/1/1: post "$ROOT/winkit": unexpected
AT-ST-09 c, d (fill: a failed verification keeps the old copy; main and unattributed copies untouched)#102/4/1: post "$ROOT/winkit": unexpected
AT-ST-09 c, d (fill: a failed verification keeps the old copy; main and unattributed copies untouched)#102/6/1: post "$ROOT/winkit": unexpected
AT-ST-14 (Late copy defer, $LATE_WINDOW_S)#108/4/1: post "$ROOT/winkit": unexpected
AT-TS-03 (core), AT-TS-05 (measure part)#109/2/1: stdout: line 1 col 6: b'git: not a repository' vs b'git: branch r0b \xc2\xb7 HEAD 5d12f2905712 \xc2\xb7 0 cha'
AT-TS-03 (core), AT-TS-05 (measure part)#109/4/1: stdout: line 1 col 6: b'git: not a repository' vs b'git: branch r0b \xc2\xb7 HEAD 5d12f2905712 \xc2\xb7 0 cha'
AT-TS-03 (core), AT-TS-05 (measure part)#109/5/1: stdout: line 1 col 6: b'git: not a repository' vs b'git: branch r0b \xc2\xb7 HEAD 5d12f2905712 \xc2\xb7 0 cha'
AT-WF-02#122/5/1: post "$ROOT/c122": missing
CORE-20 (copy_attributed when the late slot differs from the rollup actor)#126/2/1: post "$ROOT/winkit": unexpected
CORE-20 (copy_attributed when the late slot differs from the rollup actor)#126/4/1: post "$ROOT/winkit": unexpected
F2-2-stale-marker#136/11/1: post "$ROOT/winkit": unexpected
F2-2-stale-marker#136/13/1: stdout: line 2 col 33: b'~/.claude/handoffs/work/general/compact/<wall-clock:DDDD-DD-' vs b'~/.claude/handoffs/wink...
F2-2-stale-marker#136/3/1: post "$ROOT/winkit": unexpected
F2-2-stale-marker#136/6/1: post "$ROOT/winkit": unexpected
F2-2-stale-marker#136/9/1: post "$ROOT/winkit": unexpected
F2-4-reconcile-state#137/4/1: post "$ROOT/winkit": unexpected
F2-7-stash-drop#140/1/1: post "$ROOT/winkit": unexpected
F2-7-stash-drop#140/2/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
F2-7-stash-drop#140/3/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
F2-7-stash-drop#140/4/1: stdout: line 2 col 33: b'~/.claude/handoffs/work/general/compact/2026-10-21_14-05-12_' vs b'~/.claude/handoffs/wink...
M1-measure-nonce-evidence#143/2/1: stdout: line 1 col 6: b'git: not a repository' vs b'git: branch r0b \xc2\xb7 HEAD 5d12f2905712 \xc2\xb7 0 cha'
M1-measure-nonce-evidence#143/3/1: stdout: line 1 col 6: b'git: not a repository' vs b'git: branch r0b \xc2\xb7 HEAD 5d12f2905712 \xc2\xb7 0 cha'
M4-defer-open-only#146/3/1: post "$ROOT/winkit": unexpected
M4-defer-open-only#146/6/1: post "$ROOT/winkit": unexpected
M4-defer-open-only#146/8/1: post "$ROOT/winkit": unexpected
RR-S21-01-swap#156/6/1: post "$ROOT/winkit": unexpected
RR-S21-02-session-end#157/3/1: stdout: JSON value $.hookSpecificOutput.additionalContext: 'The <name> plugin adds this after compaction (<sto...
RR-S21-02-session-end#157/5/1: post "$ROOT/winkit": unexpected
RR-S21-02-session-end#157/6/1: post "$ROOT/.sessions/by-pid/424242-1792562400.live-99999999.json": content: JSON type $.worktree: null vs string
RR-S21-04-late-sweep#158/3/1: post "$ROOT/winkit": unexpected
RR-S21-06-stale-bucket#159/2/1: post "$ROOT/winkit": unexpected
RR-S21-06-stale-bucket#159/4/1: post "$ROOT/work/lab-7/compact/2026-10-21_14-30-10_11111111_c1-b2b2b2.md": content: line 9 col 14: b'repository: wo...
S-21-event-order#161/10/1: post "$ROOT/winkit": unexpected
S-21-event-order#161/11/1: stdout: line 2 col 1: b'EXISTS: ~/.claude/handoffs/work/general/' vs b'Saved copy: ~/.claude/handoffs/winkit/ge'
S-21-event-order#161/13/1: post "$ROOT/winkit": unexpected
S-21-event-order#161/15/1: post "$ROOT/winkit": unexpected
S-21-event-order#161/4/1: stdout: JSON value $.hookSpecificOutput.additionalContext: 'The <name> plugin adds this after compaction (<sto...
S-21-event-order#161/7/1: post "$ROOT/winkit": unexpected
T02-prev-copy#164/2/1: stdout: line 2 col 33: b'~/.claude/handoffs/work/general/compact/<wall-clock:DDDD-DD-' vs b'~/.claude/handoffs/wink...
T02-prev-copy#164/3/1: stdout: line 2 col 33: b'~/.claude/handoffs/work/general/compact/<wall-clock:DDDD-DD-' vs b'~/.claude/handoffs/wink...
```

### R3 tool-file-identity-dev (112 records)

```
AT-BD-01 (BD-3 window logging, S-21-bd3)#2/11/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.pre: 4 items vs 6
AT-BD-01 (BD-3 window logging, S-21-bd3)#2/6/1: post "$WATCH/$SID.classic.jsonl": content: JSON value $[11].missing: 2 vs 0
AT-C-07#8/4/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-C-08#9/11/1: post "$WATCH/d7444444-2222-4333-8444-555555555555/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/...
AT-C-08#9/14/1: post "$WATCH/d8444444-2222-4333-8444-555555555555/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/...
AT-IC-02 (none-mod-idle)#24/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-IC-02 (none-mod-idle)#24/4/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 1 items vs 2
AT-IC-02 (none-mod-not-idle)#25/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-IC-02 (none-mod-not-idle)#25/4/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 1 items vs 2
AT-IC-02 (notice-mod-idle)#26/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-IC-02 (notice-mod-idle)#26/4/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 1 items vs 2
AT-IC-02 (notice-mod-not-idle)#27/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-IC-02 (notice-mod-not-idle)#27/4/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 1 items vs 2
AT-IC-02 (return-mod-idle)#28/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-IC-02 (return-mod-idle)#28/4/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 1 items vs 2
AT-M3-02#40/4/1: post "$WATCH/32222222-2222-4333-8444-555555555555/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/...
AT-M3-05#42/2/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M3-06#43/1/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M3-06#43/2/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M3-07, AT-S-02#44/13/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M3-12#47/2/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M3-15#49/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-05#60/1/1: post "$WATCH/a7777777-2222-4333-8444-555555555555/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/...
AT-M5-07#61/5/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/1/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/10/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/11/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/12/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/13/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/14/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/15/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/16/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/17/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/18/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/19/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/2/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/20/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/21/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/22/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/23/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/24/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/25/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/26/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/27/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/28/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/29/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/30/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/31/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/32/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/33/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/34/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/35/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/36/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/37/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/38/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/39/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/4/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/40/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/41/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/42/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/43/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/44/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/45/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/46/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/47/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/48/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/49/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/5/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/50/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/51/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/52/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/53/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/54/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/55/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/6/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/7/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/8/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-08#62/9/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-M5-10#64/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-P-06#66/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-P5-05#75/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-ST-01, AT-ST-02 (RRP-04 mismatch settle)#90/5/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-ST-01, AT-ST-02 (RRP-04 mismatch settle)#90/6/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 2 items vs 4
AT-ST-03 (RRP-05 final mode)#91/4/1: post "$WATCH/c3c3c3c3-1111-4222-8333-444444444444/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/...
AT-ST-04 (RRP-05 cross-session finish via an ended- record)#92/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-ST-07 (backstop full scan)#96/3/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-ST-08 (fill by nonce, P5 replay)#97/8/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-ST-08 (fill by nonce, P5 replay)#97/9/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 6 items vs 12
AT-ST-09 b (no fill when two agents are near, fill-joins)#99/4/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-ST-09 c (fill: a failed verification keeps the old copy, fill-joins)#101/4/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-ST-09 c, d (fill: a failed verification keeps the old copy; main and unattributed copies untouched)#102/2/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-ST-09 c, d (fill: a failed verification keeps the old copy; main and unattributed copies untouched)#102/3/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 1 items vs 2
AT-ST-09 c, d (fill: a failed verification keeps the old copy; main and unattributed copies untouched)#102/7/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 3 items vs 5
AT-ST-09 d (fill touches only subagents/ copies, st-09-fill-scope)#103/2/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-WD-10 (S-21-pd)#114/7/1: post "$WATCH/$SID.classic.jsonl": content: JSON value $[12].missing: 2 vs 0
AT-WD-10 (S-21-pd-stale)#117/6/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-WD-11 (compaction_boundary join conflict, S-21-mod-conflict)#119/6/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-WD-11 (compaction_boundary join conflict, S-21-mod-conflict)#119/7/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.pre: 2 items vs 4
AT-WD-11 (compaction_boundary, S-21-mod)#120/6/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
AT-WD-11 (compaction_boundary, S-21-mod)#120/7/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.pre: 2 items vs 4
BT-07#125/12/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
BT-07#125/15/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.pre: 2 items vs 4
CORE-20 (copy_attributed when the late slot differs from the rollup actor)#126/3/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.rolls_l: 1 items vs 2
DP-29 (no compaction_unresolved for a dispatch the mod closed: native-ran)#133/1/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
F2-2-stale-marker#136/14/1: post "$WATCH/12222222-2222-4333-8444-555555555555/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/...
F2-4-reconcile-state#137/1/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
F2-4-reconcile-state#137/2/1: post "$WATCH/$SID.alerts.jsonl": unexpected
M4-defer-open-only#146/4/1: post "$WATCH/$SID/reconcile.json": content: JSON type $.pre: 2 items vs 4
RR-S21-02-session-end#157/7/1: post "$WATCH/99999999-2222-4333-8444-555555555555/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/...
S-21-event-order#161/12/1: post "$WATCH/22222222-2222-4333-8444-555555555555/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/...
W9-stop-deadline#165/1/1: post "$WATCH/$SID/reconcile.json": content: JSON value $.classic.ino: '<ino:$WATCH/$SID.classic.jsonl>' vs '1486371...
```

### R4 perl-wait-spec-drive-colon (23 records)

```
HT-JV-04 (DP-24 (b), (c); AT-J-04 rows 2a, 2b, 3)#195/8/1: exit 0 vs 64
HT-JV-04 (DP-24 (b), (c); AT-J-04 rows 2a, 2b, 3)#195/9/1: exit 0 vs 64
HT-WA-01#218/2/1: exit 0 vs 64
HT-WA-01#218/3/1: exit 0 vs 10
HT-WA-01#218/4/1: exit 0 vs 64
HT-WA-01#218/5/1: exit 0 vs 64
HT-WA-01#218/6/1: exit 0 vs 64
HT-WA-01#218/9/1: exit 0 vs 64
HT-WA-02#219/1/1: exit 10 vs 64
HT-WA-02#219/2/1: exit 10 vs 64
HT-WA-02#219/8/1: stderr: line 1 col 18: b'wait: usage: bad guard marker:$TMP/x:y' vs b'wait: usage: bad condition file:$TMP/none'
HT-WA-03#220/5/1: exit 12 vs 64
HT-WA-03#220/8/1: exit 0 vs 64
HT-WA-04#221/2/1: stdout: line 1 col 15: b'wait: stalled $TMP/log no growth for 1s' vs b'wait: stalled C no growth for 1s'
HT-WA-04#221/3/1: exit 11 vs 64
HT-WA-04#221/5/1: stderr: line 1 col 14: b'wait: usage: --stall needs a marker: or exit: conditi' vs b'wait: usage: bad condition fil...
HT-WA-04#221/7/1: exit 13 vs 64
HT-WA-04#221/8/1: exit 10 vs 64
HT-WA-07#224/3/1: exit 0 vs 10
HT-WA-07#224/4/1: stdout: line 1 col 15: b'wait: stalled $TMP/w/log no growth for 1s' vs b'wait: stalled C no growth for 1s'
HT-WA-07#224/5/1: exit 10 vs 64
HT-WA-07#224/6/1: exit 3 vs 64
HT-WA-07#224/7/1: exit 0 vs 64
```

### R5 tool-len9-msys-tmp (10 records)

```
AT-BD-01 (BD-3 window logging, S-21-bd3)#2/4/1: post "$TMP/trace-4.log": content: line 5 col 1: b'' vs b'git'
AT-BD-01 (BD-3 window logging, S-21-bd3)#2/9/1: post "$TMP/trace-9.log": content: line 5 col 1: b'' vs b'git'
AT-M4-04#54/1/1: post "$WATCH/$SID.classic.jsonl": content: JSON value $[2].bytes: 2563 vs 2554
AT-M5-10#64/2/1: post "$WATCH/$SID.classic.jsonl": content: JSON value $[3].bytes: 2578 vs 2569
AT-P5-05#75/4/1: post "$TMP/trace-4.log": content: line 5 col 1: b'' vs b'git'
AT-WD-10 (S-21-pd)#114/4/1: post "$TMP/trace-4.log": content: line 5 col 1: b'' vs b'git'
AT-WD-10 (S-21-pd-512k)#115/4/1: post "$TMP/trace-4.log": content: line 5 col 1: b'' vs b'git'
AT-WD-10 (S-21-pd-noboundary)#116/4/1: post "$TMP/trace-4.log": content: line 5 col 1: b'' vs b'git'
AT-WD-10 (S-21-pd-stale)#117/4/1: post "$TMP/trace-4.log": content: line 5 col 1: b'' vs b'git'
AT-WD-10 (S-21-pd-sub)#118/4/1: post "$TMP/trace-4.log": content: line 5 col 1: b'' vs b'git'
```

### R6 path-missing-make (10 records)

```
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/21/1: exit 0 vs 3
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/22/1: exit 0 vs 3
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/23/1: stdout: line 7 col 21: b'signal: V7 runnable pass (cwd and command found)' vs b'signal: V7 runnable fail (command n...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/24/1: stdout: line 7 col 21: b'signal: V7 runnable pass (cwd and command found)' vs b'signal: V7 runnable fail (command n...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/25/1: stdout: line 7 col 21: b'signal: V7 runnable pass (cwd and command found)' vs b'signal: V7 runnable fail (command n...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/26/1: stdout: line 7 col 21: b'signal: V7 runnable pass (cwd and command found)' vs b'signal: V7 runnable fail (command n...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/27/1: stdout: line 7 col 21: b'signal: V7 runnable pass (cwd and command found)' vs b'signal: V7 runnable fail (command n...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/28/1: stdout: line 7 col 21: b'signal: V7 runnable pass (cwd and command found)' vs b'signal: V7 runnable fail (command n...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/29/1: stdout: line 7 col 21: b'signal: V7 runnable pass (cwd and command found)' vs b'signal: V7 runnable fail (command n...
AT-PR-RA-prod-cases (fix-to-skills 2: settings/prod-cases.json)#172/30/1: stdout: line 7 col 21: b'signal: V7 runnable pass (cwd and command found)' vs b'signal: V7 runnable fail (command n...
```

### R7 perl-start-time-unreadable (6 records)

```
AT-ST-05 b, c, d, f (finish eligibility)#94/5/1: post "$ROOT/.sessions/by-pid/424242-1792562400.live-11111111.json": content: JSON type $.worktree: null vs string
AT-ST-06 (no age rule)#95/3/1: post "$ROOT/.sessions/by-pid/424242-1792562400.live-11111111.json": content: JSON type $.worktree: null vs string
AT-ST-06 (no age rule)#95/4/1: post "$ROOT/winkit": unexpected
AT-ST-06 (no age rule)#95/5/1: stdout: line 1 col 104: b'0; orphans finished=0 kept=0 left=0' vs b'0; orphans finished=1 kept=0 left=0'
AT-ST-06 (no age rule)#95/6/1: post "$ROOT/winkit": unexpected
HT-JV-02 (AT-J-04 rows 1, 2a, 2b)#193/4/1: stdout: line 2 col 24: b'nal: V2 owner-ended fail (owner session live in another proc' vs b'nal: V2 owner-ended unm...
```

### R8 noexec-queue-cmd (6 records)

```
AT-Q-01..07#82/7/1: stdout: line 1 col 1: b'NOT QUEUED (off): keep it in Questions' vs b'EXISTS proj/11111111-01'
AT-QA-02, AT-QA-03 (core part: queue mode, strict list, queue_contract)#83/2/1: post "$TMP/trace-2.log": content: line 7 col 1: b'sweep' vs b'queue_cmd'
AT-QA-02, AT-QA-03 (core part: queue mode, strict list, queue_contract)#83/3/1: stdout: line 21 col 8: b'queue: degraded (not-executable)' vs b'queue: on'
AT-QA-02-04-skills#173/6/1: stdout: JSON value $.queue.why: 'not-executable' vs 'not-json'
AT-QA-02-04-skills#173/7/1: stdout: line 5 col 8: b'queue: degraded (not-executable)' vs b'queue: on'
AT-QA-02-04-skills#173/8/1: stdout: line 1 col 16: b'REFUSED: queue degraded (not-executable)' vs b'REFUSED: queue answer names no lane'
```

### R9 msys-argv-glob (4 records)

```
AT-C-05#6/2/1: exit 0 vs 64
AT-C-05#6/3/1: exit 3 vs 64
AT-Q-01..07#82/setup/1: exit 0 vs 64
HT-B-01#185/1/1: exit 0 vs 3
```

### R10 tool-cctmp (4 records)

```
AT-P5-10, AT-P5-11, AT-P5-12#76/4/1: replay error: RecordError('placeholder $CCTMP has no value here')
AT-P5-10, AT-P5-11, AT-P5-12#76/5/1: replay error: RecordError('placeholder $CCTMP has no value here')
AT-P5-10, AT-P5-11, AT-P5-12#76/6/1: replay error: RecordError('placeholder $CCTMP has no value here')
Dev-1-jobs-stream (AT-J-01 helper half, AT-J-03 write half, AT-J-09, AT-J-10 caller half)#134/15/1: replay error: RecordError('placeholder $CCTMP has no value here')
```

### R11 replay-timeout (4 records)

```
AT-E-03#14/3/1: exit 3 vs timeout
HT-RE-01#212/1/1: exit 0 vs timeout
HT-VE-01#217/1/1: exit 0 vs timeout
HT-VE-01#217/4/1: exit 0 vs timeout
```

### R12 tool-runner-pid-invisible (2 records)

```
HT-WA-03#220/1/1: stdout: line 1 col 50: b'id>@1 after 0s note=reused' vs b'id>@1 after 0s note=not-running-at-start'
HT-WA-03#220/2/1: exit 10 vs 0
```

### R13 tool-json-argv-backslash (1 records)

```
F2-6-log-stdin#139/6/1: exit 0 vs 64
```

### R14 replay-prestate-path-spelling (1 records)

```
HT-B-01#185/9/1: stdout: JSON type $.ownership.repin: keys only in expected ['held_by'] / only in actual ['from']
```

