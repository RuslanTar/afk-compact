# Launcher entry spec: the sh shim and the Windows entry

This is the contract of the two programs that start the plugin helper:

- the **sh shim** `scripts/<name>-store` (POSIX sh: macOS, Linux, and Windows under Git Bash),
  generated from `src/launcher.tmpl` by `tools/build`;
- the **Windows entry** `scripts/<name>-store.exe`, for Windows with or without Git Bash. The
  port uses the hook form H2: one exec-form entry per event whose `command`
  is the extensionless `${CLAUDE_PLUGIN_ROOT}/scripts/<name>-store`, which Claude Code on Windows
  resolved to the `.exe` beside it (P-W1b). On macOS the same entry runs the sh shim
  through its `#!` line (P-W1a, shown with Claude Code 2.1.316: `${CLAUDE_PLUGIN_ROOT}`
  was replaced inside `command`, the args arrived intact, claude was the shim's parent and a
  `<name>-store.exe` beside it did no harm). Still open, for the
  Windows entry: that Claude Code on Windows replaces `${CLAUDE_PLUGIN_ROOT}` inside an
  exec `command` (P-W1b showed it in `args`, and `${CLAUDE_PROJECT_DIR}` inside `command`). So
  every hook reaches the Windows entry on Windows, as the mod's calls do (W-MOD-1). H4's pair is refused: on a PC with
  Git for Windows in its default folder both of its entries ran, with Git on `PATH` and off it
  (P-W2; `tests/contract/platform.json` W-HOOK-4). It is a small Rust program of its own, `native/src/entry/`, built with the
  native helper and switched off: no release ships it while `windows_routed` is 0.

Both entries read the same generated inputs (ENT-1), and both must behave as described below.
The conformance cases in `tests/launcher/cases/*.json` are written once and run against either
entry:

    tools/helper-replay --cases [FILE...] [--shell CMD] [--entry PATH] [--windows-routed 0|1]
                        [--expect-target T] [--stub PATH] [--test-entry PATH] [--only RE] [--keep] [-v]
    tools/helper-replay --cases --check     the static check of this file and the cases
    tools/helper-replay --cases --list      one line per case: id, tags, requirements

Without `--entry` the cases run against this repo's generated sh shim, under `--shell` (default
`/bin/sh`). With `--entry` they run against that program, copied into each case's plugin tree as
`scripts/<name>-store.exe`. `tests/launcher/shim-suite.sh` stays as the sh shim's own suite:
it covers the sh-only mechanisms (fork counts, the v1 comparison, record-note confinement).

Against the Windows entry (the `windows-latest` job of tools/windows-ci, or a Windows PC), the
runner needs Python 3.9+, the entry, a stub `.exe` that implements §11, and the entry's generated
`windows_routed` flag (0 or 1, from `src/native/routing.json` of the build):

    py tools\helper-replay --cases --entry <dir>\<name>-store.exe --stub <dir>\stub.exe --windows-routed 0

Without `--windows-routed`, the routed `targets.tsv` steps of the Windows targets and the
`flag_expect` steps (§11) are NOT RUN. The
steps with `perl: real` use Git Bash's own `perl.exe`: they find it through
`CLAUDE_CODE_GIT_BASH_PATH` in the runner's environment (Git's `bin\bash.exe`), else under
`%ProgramFiles%\Git`, and are NOT RUN when neither has `usr\bin\perl.exe`. No step depends on the
entry's routing table (§11), so the command needs no table. `--routing LIST`, the earlier option,
is accepted and ignored for one round, so a caller written for it still runs.

The runner's Windows parts run on GitHub's `windows-latest` (x64, an elevated account): the fake and the real
Git Bash Perl, both console events, TerminateProcess and `IsWow64Process2`. Not seen there: ARM64, an account that is
not elevated, and a start by Claude Code itself.

The sh shim under Git Bash on Windows (Windows test row 3) needs no `.exe`: without
`--entry` the runner stages it the unix way there too. `--shell` is Git's `usr\bin\sh.exe`.
Given Git's `bin\sh.exe` or `bin\bash.exe`, the runner runs the `usr\bin` shell beside it instead
(default: the one next to the runner's Git Bash, found as `perl: real` finds it, §11), with
`MSYSTEM` set as Git's wrapper would set it: `CLANGARM64` where Git has `clangarm64\bin`, else
`MINGW64`. Git's `bin\sh.exe` and `bin\bash.exe` are a wrapper. Before it starts `usr\bin`'s shell
it sets `MSYSTEM` and puts `<git>\mingw64\bin`, `<git>\usr\bin` and `%HOME%\bin` ahead of the
`PATH` it was given, so a step's fake `perl` lost to Git's own (a Windows run). This is a
production fact [I: H-3, inferred]: Claude Code starts hooks through `bin\bash.exe`, so under Git
Bash the sh shim's `command -v perl` finds Git's `usr\bin\perl.exe` first, whatever the user's
PATH. A step whose target comes from the machine (the real `uname`) gets the runner's
`PROCESSOR_ARCHITECTURE` and `PROCESSOR_ARCHITEW6432`, which every Windows process inherits
(TGT-1). The stub is the sh
`stub-helper`, which MSYS `sh` runs through its `#!` line; the fake Perl is that stub named `perl`,
first on `PATH`, and Git's `usr\bin` follows it for `uname`, `sed` and the rest. `$PLUGIN` is what
the shim's `pwd -P` gives there (`/c/...`, or a mount such as `/tmp/...`), which the runner asks
the shell for, while the shim's `windows_routed` flag is 0; from the flip it is ENT-2's W-PATH-1
form, which the shim then hands its helpers (ENT-2). Not run yet either, and some steps may need
more on the route: the `$WORK` paths in the step's variables are Windows paths that MSYS must
accept, and a record note outside test mode must match `/*/raw/.note-*`.

**With the `windows_routed` flip.** The sh shim holds the change already and does it only while its
generated flag is 1 (`src/launcher.tmpl`): its Windows branch checks both Windows rows, `windows-amd64` then
`windows-arm64`, and runs its own row's helper (TGT-1, `store_pick`), it hands its helpers its root as
`cygpath -m` gives it under Git Bash (ENT-2, `store_given`), and its helper-missing hook reads stdin to
the end (MISS-1). What else it does then stands between `# @routed-begin` and `# @routed-end` in the template, which
`tools/build` leaves out while the flag is 0, so the shipped text is the one without it: path operands go to Perl as
`/c/x` (CMD-3, `store_operand`), a marker of either Windows file sends a call to Perl (SEL-7, `store_fits`), and the
root is read by its drive where a mount of Git Bash's own lies over it (`/tmp`), so that both entries give a file's
marker one name. The steps that hold these follow the entry's flag (`flag_expect`, §11): at 0 they hold
today's shim, at 1 the shim after the flip (`targets-windows-rows`, `helper-missing` step 21, `shim-paths`,
`shim-known-bad-rows`, and every Git Bash step's `$PLUGIN`). `tools/lib/test_launcher_cases.py` runs them over the
shim as `tools/build` renders it with the flag at 1, and over wrong forms of the change. The Windows entry follows every one of these rules from the
start (`perl-needs-git-bash` step 3, windows). The flip itself is `src/native/routing.json`'s flag, the
mod's `WINDOWS_ROUTING` (plugin/hooks/lib/platform.ts), the exec form of `src/hooks.json` (H2) and the
shipped `.exe`, in one release. `tools/lib/winswitch.py` holds them together: all on or all off in the source
(`tools/build`), and with the `.exe` and the table compiled into it in the plugin that `tools/release` and
`tools/bundle` made (`tools/gates`). `tools/lib/winswitch.py --flip <checkout>` turns the source parts on.

Words used here:
- *native* is the helper that `MANIFEST` names for this platform. *Perl* is `helper/main.pl`.
- *Test mode* means `STORE_TEST_MODE=1` is set in the environment and the plugin root holds the test-stage marker `.store-test-stage`, a regular file (not a link) owned by the user (0.1.17, as `helper/lib/testgate.pm` reads it: on unix the file's uid is the real uid; on Windows the native helper compares the file's owner SID with the user SID of its process token, `plat::fs::owned_by_me`, which is stricter than Git for Windows' MSYS Perl on a noacl mount such as the kit's: there stat reports the calling user as every file's owner, so Perl's owner check holds for any marker; only the test stagers write it, a built or installed plugin never holds it). The sh shim reads it (`store_test`), and so does the native helper (`native/src/seams.rs`): in the plugin root three folders above the binary's own real path (`<root>/scripts/native/<bin>`), never a root from the environment. A dev build of the native helper (debug assertions on: `cargo build`, `cargo test`) stands in for the marker, as `$testgate::IN_PROCESS` does for a Perl harness; every shipped binary is a release build, which reads it. Outside test mode the sh shim also starts the native helper without `STORE_TEST_MODE` (`store_native` unsets it), so a dev build linked into a plugin tree gets no switch either. The Windows entry reads the same marker beside itself, with the native helper's owner rule.
- Each requirement has an id. The cases name the ids they check in their `spec` list.
- Each requirement cites the items it implements as `(items: ...)`: the design items §3.1 to §3.7 and §6.8 (§10 lists them) and the Windows items of `tests/contract/platform.json`.
- A requirement that no case can check here says why, as `(no case: ...)`.
- **proposed** marks a rule for the Windows entry that the design does not fix. These rules are
  accepted as RW's starting point; they can still change before RW, and each one is checked on the Windows route.

## 1. Entries and the plugin root

- **ENT-1** There are two entries: the sh shim `scripts/<name>-store` and the Windows entry `scripts/<name>-store.exe`, side by side in one shipped tree. Their only inputs are generated at build time: the routing table and the `windows_routed` flag (from `src/native/routing.json`), the hook watchdog table (each `hooks.json` event's timeout minus 0.3 s, HOOK-4) and `scripts/native/MANIFEST`. Neither reads a configuration of its own. One Windows file ships, `plugin/scripts/<name>-store.exe` (the shipped tree). It is the amd64 build, which ARM64 Windows runs under emulation; the helper it starts there is the arm64 one (TGT-1). Its generated inputs are `native/src/entry/table.rs`; the plugin's name it takes from its own file's name (items: §3.6, W-DIST) (no case: every case checks it when it runs against each entry; the build of the `.exe` is RW's build check)
- **ENT-2** The plugin root is the parent of the entry's own folder, as a physical path: a symlinked entry, or an entry under a symlinked folder, gives the root the links point to. A link whose target holds ` -> `, or whose name holds a blank, gives it too, whatever `QUOTING_STYLE` says: the sh shim reads each target with `readlink`, else (a system without it, or a readlink that fails) from `ls -ld` after `<link> -> ` with GNU ls's quoting (`QUOTING_STYLE`) and BSD ls's forced colours (`CLICOLOR_FORCE`) turned off, and reads a relative target against the link's folder (`root-link-arrow` step 2 and `root-physical` step 4 under `QUOTING_STYLE=shell-always`; `tests/launcher/shim-suite.sh`'s `link-*` run GNU ls with and without readlink). It reads the root with `cd -P`, so a `..` that follows a linked folder (a relative target `../plugin/scripts/<entry>` read under a link to its folder) is that folder's parent on disk, not the folder a lexical `cd` would reach (`link-dotdot` and `link-dotdot-ls`, a decoy plugin there; skipped where the system's own path lookup reads `..` lexically too, so no shell can tell the two roots apart; whether Git Bash's MSYS does is not yet seen on the PC). A native helper gets it as `STORE_PLUGIN_ROOT`. On Windows the root is written in the W-PATH-1 form: forward slashes, an upper-case drive letter (`C:/...`), never a `\\?\` prefix, and `//server/share/...` for a UNC path. Claude Code passed `${CLAUDE_PLUGIN_ROOT}` in that form to shell-form hooks, but as `C:\...` to exec-form hooks and the mod (the P-W1b and P-W3 records; the plugin folder was given as `C:\...`, and whether a folder given as `C:/` stays `C:/` is not probed), so the entry derives the root from its own path (ENT-3), never from that variable. The sh shim under Git Bash gives its own `pwd -P` (`/c/...`, or a mount such as `/tmp/...`) while `windows_routed` is 0, when no Windows call runs native; from the flip it converts that root with `cygpath -m` before it passes it on, so both entries hand the native helper and Perl one form (a decided rule, `store_given` in `src/launcher.tmpl`; the runner's `$PLUGIN` for the shim on Windows follows the flag). **proposed:** every path the Windows entry passes on is `<root in the W-PATH-1 form>/<relative path>`, joined with `/`: `STORE_PLUGIN_ROOT`, Perl's `<root>/helper/main.pl` and an interp line's script (`<root>/scripts/native/<file>`); a `\` inside a manifest file field is a separator (MAN-4) and becomes `/` in the path passed on, so a Rust entry builds these strings itself rather than with `Path::join`, which writes `\` (`manifest-interp` step 11, and every Perl step's `perl $PLUGIN/helper/main.pl`). Paths over 260 characters work, both the root and the helper's path: the Windows entry uses long-path support or `\\?\` inside, never in the root it passes on. No case makes a root over 260 characters yet: the cases' plugin tree sits in a short temp folder, and W-PATH-6's scenario (`scenario:w-path-6-long-path` in `tests/contract/platform.json`) is not written and has no owner (items: §3.4, W-PATH-1, W-HOOK-5, W-PATH-6) A folder that reaches the sh shim with a drive (`C:\x`, `C:/x`: Claude Code on Windows gives CLAUDE_CONFIG_DIR, log_dir and handoff_root so, and MSYS turns only HOME and the PATH into its own form) is read as `/c/x` under Git Bash, as the helper reads it, so MISS-1's row and HOOK-9's settings file are found there; on any other system such a name is no absolute folder, as before. XDG_STATE_HOME counts only when it starts with `/`, on every system, for the row and for SEL-7's marker, since the Perl helper takes no other form (shim-suite `drive-*`)
- **ENT-3** The Windows entry's own inputs (a Windows probe run; `tests/contract/platform.json` W-HOOK-1, W-ENC, W-PATH-2). It reads its arguments with the MSVC rules of the 2008-and-later runtime, as Rust's std splits `GetCommandLineW` (`tests/vectors/w_enc.jsonl`; P-W3 recorded Claude Code's quoting, `\"` inside and a trailing `\\` before the closing quote). It never assumes that argv[0] ends in `.exe` or names its own file: under H2 argv[0] is the extensionless `command` as `hooks.json` wrote it (P-W1b: the process's command line kept the path as written), so the entry takes its own path from the OS (`GetModuleFileNameW`, Rust's `current_exe`) for ENT-2. It reads stdin as raw bytes (HOOK-3: no console code page, no CRLF translation, no end at Ctrl-Z; every stdin file of P-W3 was valid UTF-8, and non-ASCII bytes (`é中`) were shown through the powershell, shell and mod forms, while the exec-form payloads, H2's form, were ASCII only, so non-ASCII stdin through the exec form is not shown yet; the 44 hook payloads are 6 bytes short of their logged length because of the kit's `<PROFILE>` mask, so byte-for-byte equality is shown only for the 15 mod payloads and for the powershell form against the native child it starts). Every path it reads (`CLAUDE_CODE_GIT_BASH_PATH`, MISS-1's variables) may come as `C:\` or `C:/`, both of which reached the probed hooks, and it writes one form (W-PATH-1); it reads no MSYS `/c/` spelling there, as the native helper reads none outside a call's path operands (W-PATH-2, CMD-3): a value that W-PATH-2 does not read counts as unset (MISS-1) (items: §3.6, W-ENC, W-PATH-2) (no case: `argv-non-ascii` and `hook-stdin-bytes` check the bytes, and `w_enc.jsonl`'s process runner the command-line split; the argv[0] rule needs Claude Code's own start or a runner that sets lpCommandLine, which the cases' runner does not)

## 2. Selection, in order (item §3.1)

- **SEL-1** `STORE_HELPER=perl` gives Perl for every call. The value is compared exactly: `PERL` is no switch, and the call goes to the table (`sel-perl-switch` step 3). It is honoured outside test mode too (the rollback switch), and it runs no platform check (items: §3.1)
- **SEL-2** `STORE_HELPER=native` counts only in test mode, and is ignored otherwise. The value is compared exactly, in test mode too: `NATIVE` forces nothing. The sh shim compares the switch, the subcommand and the flag (SEL-3) with test(1), never with a `case` pattern, which bash's `nocasematch` makes match in either case; bash 4.1 and later import that option from `BASHOPTS` in the environment, also when they run as sh (`sel-native-forced` steps 3-4; `tests/launcher/shim-suite.sh`'s `switch-nocasematch` under `-O nocasematch`, and `switch-nocasematch-bashopts` where a bash imports `BASHOPTS`). In test mode every call runs the native helper and never Perl. When the native helper cannot run, a hook reads its stdin, prints nothing and exits 0; any other command prints `REFUSED: helper-native <reason>` and exits 3. A forced native hook whose start fails (126 or 127 on unix; a failed CreateProcess on Windows) prints nothing and exits 0, as a routed one does (HOOK-7; `sel-forced-cannot-run` step 4) (items: §3.1)
- **SEL-3** Routing: a call goes native only if its subcommand is in the routing table: `sub`, or `sub+--flag` (only with that flag among the arguments, as a whole argument: `--flagx`, `x--flag`, `--flag=1` and one argument that holds the flag between blanks, `note --flag later`, do not count; the subcommand and the flag are compared exactly, so `MEASURE --compact` and `measure --COMPACT` do not route `measure+--compact`). In test mode, `STORE_NATIVE_SUBS` replaces the table when it is set, also when it is set to the empty string (then nothing routes: the cases use that to send a call to Perl whatever the generated table holds). Any other call goes to Perl with no fallback reason of its own and no platform check. Both entries unset `STORE_NATIVE_FALLBACK` at start, so a value already in the caller's environment reaches neither Perl nor the native helper: a stray value would make Perl's SessionStart write a false `helper_native_fallback` row (§3.3). Only the entry's own fallback (SEL-4, SEL-5, HOOK-7) sets it (a decided rule of the port; `sel-unrouted-to-perl` steps 4-5, and 6-7 for the Windows entry; the sh shim unsets it just before its selection, which nothing earlier reads) (items: §3.1)
- **SEL-4** The `hook SessionStart` exception: while the table is not empty, `hook SessionStart` runs the target check and the manifest check even though `hook` is not routed. If they fail, or the file is known not to run (SEL-7), the reason goes to Perl as `STORE_NATIVE_FALLBACK` (items: §3.1, §3.3)
- **SEL-5** A routed call that cannot run natively runs in Perl with `STORE_NATIVE_FALLBACK=<reason>`. The reasons are `platform`, `darwin-old`, `windows-not-routed`, `no-binary`, `not-executable`, `no-runtime` and `exec-failed`. `quarantine` is reserved, and its check is off by default (items: §3.1, §3.3)
- **SEL-6** Outside hook mode, a native start that fails is not retried in Perl. Every check runs before the start, the answer of the last probe (SEL-7) among them, so this is left to a file nothing has probed yet or one that went bad since. The call exits non-zero with nothing on stdout. The sh shim `exec`s the helper, so the code is the shell's own: dash gives 126 or 127, while bash 3.2 (macOS `/bin/sh`) exits 1 after a `#!` line it cannot run (measured with bash 3.2.57 on macOS). **proposed:** the Windows entry exits 126 when the file exists but cannot be started, and 127 when it is gone. `cmd-exec-failed` accepts 1, 126 or 127 in its unix steps and wants 126 in its windows steps (items: §3.1)
- **SEL-7** A native file that is there but cannot run (macOS blocks and kills it, no loader, damaged, not a program, hanging at its start) falls back with `exec-failed`, for hooks and for every other command. A call's own exit code never decides it, since a call that ended with 137, 1 or 3 may have begun its work: no call that started natively is run again in Perl. What decides is a **probe**, the file started with no arguments, no stdin, no descriptor of the caller's and no `STORE_TEST_MODE`: the native helper then prints its usage line and exits 64 before it reads or writes anything (its rule: that stays so). Any other end, or none within 0.5 s (then it is killed), is bad. (items: §3.1, §3.3) (`entry-known-bad` for the Windows entry; `tests/launcher/shim-suite.sh`'s `fallback-*` for the sh shim: each needs several calls that share one home, and the counting stubs)
  - *Who asks.* Every `hook SessionStart` without `--page` probes, whatever is known, so a damaged file is found there even when it has the size and time of the good one. It runs in Perl when the answer is bad, kept or not, and also when it finds a marker that counts: a good answer then only takes the marker away, for the calls after it. So a file that answers the probe and dies in its work does not lose each session start, and one bad moment (load, a timeout) costs the next session start (or resume, clear or compaction of any session) in Perl as well, no more. No other call starts the file: it looks for the marker. A native hook that ends with any code but 0, with no signal to the entry (its own watchdog's kill included), has the marker made for the calls that follow; that hook itself is lost, not rerun.
  - *The marker.* `<state home>/native/<the native file's whole path>`, the folders mirrored, so two files never share one; the state home is `$XDG_STATE_HOME/<name>` when that is an absolute path, else `~/.local/state/<name>` (no plugin option moves it: a skill's command does not get the options). An empty file there means *bad*; a good answer leaves none. It counts only as this user's own regular file, empty, no link, no older than the native file, with no link at `<name>` and `native`. Anything else counts for nothing: the call goes native, and never refuses for it.
  - *The parts.* The launcher only looks for the marker (shell builtins alone) and chooses. The start of the file and every change on disk are `scripts/native-probe.pl` (source `src/native-probe.pl`, core modules, perl 5.28): `probe`, and `mark` after a bad end, which the entry does not wait for. It prints nothing. The exit status of `probe` is 200 for bad; else the file is good and the status is what the probe left of the hook's watchdog time, in tenths of a second (40 to 47). 0 means that nobody knows (an older perl, no fork, a file that is gone, the script's own time over before the file's), and the marker stays as it is. The sh shim takes every other status (a perl that broke off) the same way: no answer, so the probe counts as having taken its whole time and the hook gets 4.0 s, and only a marker that is there sends it to Perl (shim-suite `fallback-status`, `fallback-unknown`).
  - *Writing it.* `$HOME` or `$XDG_STATE_HOME` must exist, and may be reached through a link. Below it each folder is looked at, entered by its bare name and compared with what was looked at; a link, or a folder of another user, ends it. Missing ones are made (0700) for a bad file only. The marker is a new file (`O_EXCL`, `O_NOFOLLOW`, 0600). Only an empty regular file of this user's is ever removed, and one that still counts stays as it is. Nothing is made, changed or removed: in or below a git work tree or a `.planning` folder (MISS-1's rule); when the path holds a newline, a `..` part, or a part named `.git` or `.planning`; when the native file (device, inode, size, time) is no longer the one that was asked; for a file dated in the future, whose marker would never count.
  - *Its time.* The file gets 0.5 s, the whole script 0.7 s, so that the hook after it always keeps the 3.5 s its helper may work on a compaction's start, the 0.3 s it may then wait for a child that ignores TERM and 0.2 s to start and to print (the rule stands beside the numbers in `src/native-probe.pl`; `test_launcher_cases`' ProbeTimes; shim-suite `fallback-compaction`, `fallback-compaction-child`, `fallback-tenths`). A native helper that is slower to start than that ends its own waits earlier instead, by the limit it is told (HOOK-4). It runs in a process group of its own, which is killed when the file ends or its time is over, before the file is reaped, so nothing it started in that group stays; it ends too when the entry gets a signal. After a probe the hook's watchdog (HOOK-4) is shorter by the time the probe took (SessionStart: 4.6 s after a quick one, 4.0 s at the least, in place of 4.7 s).
  - *What it costs.* A main SessionStart: one perl and one start of the native file. Every other call starts no process for this, but for a native hook that ended badly: one perl, behind it.
  - *Accepted.* Where the marker cannot be made (a git work tree, a linked, foreign or read-only folder), a file that cannot run fails each command, and the hooks between two session starts. Where it cannot be removed (the folder became read-only or a git work tree), every call runs in Perl, with right answers. A file that answers the probe and dies only in the session start's own work loses every second one. A file that stands where a folder of the marker's path should be (a native file moved from `native/x` to `native/x/y`) keeps the marker from being made. A file that takes over 0.5 s at every start (a scanner that looks at each one, a machine always under load) is never used: each main session start finds it bad, and Perl answers everything; the log row's reason is `exec-failed` too. A file that takes over 0.5 s to start the first time, as macOS scans it, runs in Perl until the next main session start; so does one that replaces another while a hook of the old one ends badly, one that is replaced within the second of its marker (bash 3.2's `-nt` compares seconds) or by a file with an older time. Two machines of different platforms that share a home have paths of their own; two of one platform share the marker. A process that the file starts and that leaves its group is not found.
  - *Out of it.* `STORE_HELPER=perl` and a forced native call (SEL-2) neither ask nor look for a marker, and neither does a machine with no perl, no `helper/main.pl` or no `scripts/native-probe.pl`.
  - *Two Windows files, one answer.* Once Windows routes, a marker of either file of the two Windows lines (TGT-1) sends every call of both entries to Perl: two entries on one machine may see two processors, and one that ran Perl beside one that ran native would share no lock (W-LOCK-4). The main session start asks the entry's own file; the other one it asks only when that has a marker, and only on an ARM64 machine, which runs the amd64 file too: a good answer lifts the marker for the calls after it. An amd64 machine cannot run the arm64 file and leaves its marker alone. The sh shim only looks for the other file's marker: every session start goes to the Windows entry there (H2), which lifts it (`entry-known-bad` steps 15-18, `shim-known-bad-rows`). Accepted: where an ARM64 and an amd64 PC share one home, a marker of the arm64 file keeps both on Perl until the ARM64 PC lifts it or that file changes.
  - **proposed:** *What the Windows entry counts as the file's fault.* A start that fails is the native file's (bad; a hook's has the marker made), but for an error that says what this machine or this call lacked: `ERROR_NOT_ENOUGH_MEMORY`, `ERROR_OUTOFMEMORY`, `ERROR_NO_SYSTEM_RESOURCES`, `ERROR_COMMITMENT_LIMIT`, `ERROR_NOT_ENOUGH_QUOTA`, `ERROR_PAGEFILE_QUOTA`, `ERROR_WORKING_SET_QUOTA`, `ERROR_TOO_MANY_OPEN_FILES`, `ERROR_MAX_THRDS_REACHED`, `ERROR_INVALID_HANDLE`, `ERROR_INVALID_PARAMETER`, `ERROR_FILENAME_EXCED_RANGE`, a command line over 32,767 characters, or a stream or job that could not be made. After one of these nobody knows, and the marker stays as it is. A mistake this way costs Perl for the calls until the next session start; the other way every call would meet a file that cannot run. A command's failed start makes no marker, as under the sh shim. Nor does a console event, a wait that the system did not answer, or a hook that had less than 0.5 s left when its helper started (`native/src/entry/sys.rs` `Fail`, `Ended`).
  - **proposed:** *The Windows entry's time for it.* The file's 0.5 s count from before its start, so a start that a scanner holds up is the file's; when less than that is left of the 0.7 s, nobody knows. The look for both markers, the question, the owner's name and the marker written fit in 0.7 s and in the hook's own end (HOOK-4), whichever comes first; a disk or an account server that answers later is not waited for, and the hook goes on with what is known. The marker of a hook that ended badly gets 0.2 s after that end.
  - **proposed:** the Windows entry keeps the same marker and rules, and asks and writes itself, with no `native-probe.pl` (`native/src/entry/known.rs`). The marker of `C:/x` is `<state home>/native/c/x`, the name Git Bash gives the folder, so both entries find one marker; a share's is `native/<server>/<share>/...`. Each folder below the state home is held open while the marker is written, so that none can be put in its place, and the native file is compared (volume, number, size, both times) once more when they are held. Where the marker has no place (no home, a path that cannot be mirrored) the file is asked all the same and nothing is kept. While `windows_routed` is 0 nothing is asked there

## 3. Targets (item §3.5)

- **TGT-1** The target table of item §3.5, with the rows in `tests/launcher/targets.tsv`. The sh shim reads the OS, the release and the arch from one `uname -srm`. On Windows the arch comes from `PROCESSOR_ARCHITEW6432`, else `PROCESSOR_ARCHITECTURE` (`AMD64`, `ARM64`). Darwin needs release 22 or later (`darwin-old` below that); any other OS or arch gives `platform`. **proposed:** the Windows entry takes `windows-<arch>` from the OS: the machine's native arch (for example from `IsWow64Process2`), never from `uname` or the two variables. Where a process sees its own arch, that is the answer the variables give. Under emulation the two can differ: x64 Git Bash on ARM64 Windows may see `PROCESSOR_ARCHITECTURE=AMD64` (the `targets.tsv` line `MINGW64_NT-10.0-26100 ... AMD64 windows-amd64`, which the runner labels `row 24`), so the sh shim picks `windows-amd64` there, while the Windows entry picks `windows-arm64`. Both entries run on one machine (hooks and the mod's calls through the `.exe`, H2 and W-MOD-1; skill commands through the sh shim under Git Bash, W-TEXT), so with one row per arch they would read different `MANIFEST` lines, and MAN-2..MAN-5 check each line's file on its own: when one arch's helper is missing, not executable or removed by antivirus (W-DIST), one entry runs Perl (MSYS flock) and the other native (LockFileEx), the mix that W-LOCK-4 (a)'s all-or-nothing routing exists to prevent (MAN-1; W-LOCK-4; P-W7 measured that MSYS Perl's flock and a native byte-range lock do not exclude each other, in either order, `tests/contract/platform.json` W-LOCK-4). The rule (the route can still revise it with evidence): on a Windows target both entries treat the `windows-amd64` and `windows-arm64` rows as one unit. Each entry finds the line for each of the two targets (a `*` line counts for both) and checks both with all of MAN-2..MAN-5, always in the same order: `windows-amd64` first, then `windows-arm64`, whichever the entry's own target is, so the two entries on one machine give the same reason. The call goes native only when both pass, and then it runs the helper of the entry's own target's line, never the other line's; otherwise it runs in Perl with the reason of the first line that fails in that order (a target with no line fails with `no-binary`, MAN-5), and a forced call (SEL-2) prints `REFUSED: helper-native <reason>` instead. The same check is the target and manifest check of `hook SessionStart` (SEL-4), so the session's `helper_native_fallback` row names the reason every routed call falls back with. `tools/build` refuses a `src/native/MANIFEST` that, while `routing.json` sets `windows_routed`, has no line for either Windows target, or whose first line for one is not `exe <file>` or `interp <command> <min-version> <script>`, names a file that MAN-4 refuses (empty, absolute, a drive, or a `..` part, with `\` read as a separator too), or is an `exe` line whose file does not end in `.exe` (MAN-2) (`check_windows`); `src/native/MANIFEST` need not be there, since `tools/release` writes the one that ships, and `tools/gates` holds that one to the same rule, so no build ships a manifest whose Windows lines every entry refuses, or that the two entries could read apart. Whether the named file exists and can start is the entries' check at run time, not this one. The sh shim's Windows branch checks only its own row while its flag is 0: that is safe while `windows_routed` is 0, when nothing on Windows routes; at 1 it checks both (`store_pick`). `targets-windows-rows` holds it: its steps go through the `STORE_TEST_UNAME` seam (x64 Git Bash on ARM64 Windows seeing `AMD64` or `ARM64`) and follow the entry's flag, so steps 1-4 and 8-12 fail a flip without `store_pick`; steps 5-6 give the other row a `broken` helper (it passes MAN-2 but cannot start), so an entry that ran the other row's file fails them; step 9 is SessionStart's check; steps 10-12 fail an entry that checks the other row with less than MAN-2..MAN-5 or in another order. The other option, not taken: on ARM64 the `.exe` falls back to the `windows-amd64` row when its own row's helper cannot run; that alone does not close the other direction (the amd64 helper gone, the arm64 one there: the x64 shim runs Perl, the `.exe` native). `targets-from-os` steps 3-6 (windows) check the `.exe`'s side with the real detection and no seam: on any Windows machine, either row's helper missing gives `no-binary`, and both present give native with the machine's own row's helper (step 6: the other row's is `broken`) (items: §3.5, W-LOCK-4)
- **TGT-2** The test seam `STORE_TEST_UNAME` replaces the `uname -srm` output, together with the two `PROCESSOR_ARCHITECTURE` variables, in test mode only. **proposed:** in test mode the Windows entry reads the same seam with the same table, so that `targets.tsv` is shared (accepted as RW's starting point). The seam covers every row of `targets.tsv` for the Windows entry too: the `.exe` must parse Darwin, Linux and FreeBSD `uname` strings in test mode, a parser that only the tests use, because every test-mode step sets the seam (default `Darwin 23.6.0 arm64`) (items: §3.5)
- **TGT-3** A Windows target goes native only when the generated `windows_routed` flag is 1, which is all or nothing per machine, never per subcommand, or when `STORE_HELPER=native` is set in test mode. Otherwise the call runs in Perl with reason `windows-not-routed` (items: §3.1, W-LOCK-4)

## 4. The manifest (item §3.7)

- **MAN-1** `scripts/native/MANIFEST` is read with no fork. Blank lines and `#` lines are skipped. The first line whose target is this target or `*` wins, and the other fields of that line choose the helper. A line ends with LF: a last line with no LF is not read, and a CR is an ordinary character, so a CRLF line's last field ends in CR (`stub.exe\r` names no file: `no-binary`). A line splits into fields at runs of spaces and tabs (the sh `read` with the default `IFS`): blanks at the start and the end of a line do not count, a line with no field or whose first field starts with `#` is skipped, and fields after the ones its kind uses are ignored (`* exe stub extra` names `stub`); no other character separates fields, and a field cannot hold a blank. That is how the sh shim's `read` behaves, and the Windows entry reads the file the same way (no `lines()` that drops a CR or keeps an unended last line, no split on single spaces), so both entries pick the same helper on one machine: else Perl and native would mix there, the state that W-LOCK-4 (a)'s all-or-nothing routing exists to prevent. `tools/build` refuses a `src/native/MANIFEST` with a CR or with no final LF, so a shipped manifest has neither (items: §3.7). The fork count is a sh mechanism, so `tests/launcher/shim-suite.sh` checks it (manifest-no-fork); the Windows entry has nothing to fork
- **MAN-2** `<target> exe <file>`: the file must exist (else `no-binary`) and be executable (else `not-executable`). The sh shim tests the mode bit. **proposed:** the Windows entry gives `not-executable` for a file whose name does not end in `.exe` (items: §3.7)
- **MAN-3** `<target> interp <command> <min-version> <script>`. The script is checked first: it must exist (else `no-binary`), so a missing script and a missing interpreter together give `no-binary`. Then `<command>` must be on `PATH`, its `--version` must exit 0, and the first dotted number in its output must be at least `<min-version>`, compared numerically part by part (else `no-runtime`). The version query is the only fork. **proposed:** the Windows entry waits 5 s at most for the answer, in a hook no longer than the hook's own end, and reads it while the program runs, the first 64 KiB of it (`manifest-interp` step 12) (items: §3.7)
- **MAN-4** Files are relative to the manifest's folder. An absolute path, or one with a `..` part, gives `no-binary`. **proposed:** on Windows a backslash separates parts too, and a path is absolute when it starts with `/` or `\`, or has a drive (`C:\...`, `C:/...`, and the drive-relative `C:x`); `\\server\share\...` is absolute too. W-PATH-3 defines an absolute Windows path after the W-PATH-1 conversion (`X:/...` or `//...`); MAN-4 applies it to the manifest's raw text, where a backslash and the drive-relative `C:x` count too, so that no manifest path leaves the manifest's folder (items: §3.7, W-PATH-3)
- **MAN-5** No manifest, no line for the target, or an unknown kind gives `no-binary` (items: §3.7)

## 5. Hook mode (item §3.2)

`hook <Event>` with a native helper. The entry supervises the helper as a child process and never passes the helper's exit code on.

- **HOOK-1** Every event exits 0 with empty stderr, whatever the helper does: any exit code, death by a signal, a crash, a write to a closed or broken stdout. The sh shim sends stderr to `/dev/null`; the Windows entry sends it to `NUL` (items: §3.2, W-HOOK-1, W-FS-7)
- **HOOK-2** stdout is exactly what the helper wrote, byte for byte: no CRLF translation and no console code page (items: §3.2, W-ENC)
- **HOOK-3** A hook whose stdin is closed gets an empty one (shim-suite `crash-hook-stdin-closed`). The stdin payload reaches the helper unchanged, byte for byte, including non-ASCII text and payloads over 64 KiB, a UTF-8 byte-order mark, a lone CR and a Ctrl-Z byte (0x1A), which a text-mode C runtime read would take as the end (items: §3.2, W-HOOK-2, W-ENC)
- **HOOK-4** The watchdog fires at the event's `hooks.json` timeout minus 0.3 s, so the entry ends before Claude Code would end the hook. The per-event table is a generated input (ENT-1). An event that `hooks.json` does not name gets 1.7 s: the template's fixed default (`*) store_wd=1.7`), which equals the smallest timeout (2 s) minus 0.3 s today. The sh shim sends TERM, then KILL 0.2 s later, so a helper that ignores TERM ends too (`hook-watchdog` step 4, the stub's `ignore-term`). Such a helper ends at about the timeout minus 0.1 s, not minus 0.3 s, so that step has about 0.1 s of slack against the case's late bound (the timeout itself), and on a loaded machine it can miss it twice running (measured at load 60-128: 2051-2439 ms after the note for StopFailure's 2 s); it is on the suites' list of load-flaky steps, to be rerun alone before it counts as red. **long-term option** (a template change): send KILL earlier inside the 0.3 s, which shortens the helper's TERM grace that R0b's TERM handler uses. **proposed:** the Windows entry terminates the helper's Job Object. The entry then exits 0, with whatever the helper had written. The cases want the end between the timeout minus 0.45 s and the timeout itself, counted from the record note (SEAM-1): 0.3 s is what the entry has to stop the helper and exit (§11). Claude Code's timeout counts from the moment it spawns the hook. The Windows entry tells what is left at the helper's start, in whole tenths, since its watchdog began before (`entry-hook-limit`). **proposed:** a hook has one absolute end in the Windows entry (`native/src/entry/end.rs`): its process's creation time and the watchdog's seconds, fixed before anything else is done. What is left of it is counted again right before each wait, so the time before the helper starts (the manifest read, an interp's `--version`, the probe, a slow account server) and a slow start of the helper itself both count and cannot move the end. A native hook is told the watchdog's seconds in `STORE_HOOK_LIMIT` (`4.7`, or what a probe left: SEL-7), and no other helper is: the entry removes a value from outside unread (shim-suite `parent-limit-*`, `fallback-status`). The sh shim starts the watchdog right after the helper's fork and the helper counts from that fork too, by its own process's start time, so the two differ by the moment between them, and a file that is slow to start has that much less for its work. The helper uses it at `SessionStart` (`native/src/corelib/hook/limit.rs`): its waits for git, `xcode-select`, the queue and the machine's id end 0.6 s before the limit at the latest, which leaves 0.3 s for a child that ignores TERM and 0.3 s to claim the text, write and print. The sh shim counts from the helper's start, after the `uname` fork, the manifest read and any `--version` fork: a known limitation, not changed here (a template change). The cases count from the note, so an entry that counts from its own start passes them only when its start-up before the note stays under 0.15 s, which holds for an `exe` line; no case checks a slow start-up (for example a cold `node.exe --version`, probe P-W4), nor a slow start of the helper, which needs a build that sleeps there (`hook-watchdog` passes over one that sleeps 0.4 s) (items: §3.2)
- **HOOK-5** A signal to the entry ends the helper, the entry exits 0, and no process is left. On unix the signals are TERM, INT and HUP (the sh shim forwards them as TERM, each one, and waits until the helper has ended: shim-suite `crash-hook-second-signal`). Accepted: a shell has no step that waits for a child and forgets its number at once, so for some microseconds between the end of the wait and the next command a signal to the sh shim is passed on to a number that is free; the same holds for its watchdog's sleeps, and for the watchdog of an entry that was killed, up to the event's limit. A system gives a freed number out again only after its counter has gone round (32,768 processes or more). A signal that reaches the sh shim in the moment between the helper's start and its own trap ends the shim by that signal; the helper then goes on until the watchdog ends it. **proposed:** on Windows they are Ctrl-C, Ctrl-Break and console close. The Windows entry installs a console control handler (`SetConsoleCtrlHandler`) that returns TRUE for `CTRL_C_EVENT`, `CTRL_BREAK_EVENT` and `CTRL_CLOSE_EVENT`, so the default handler does not end the entry (`STATUS_CONTROL_C_EXIT`) before it has ended the helper and exited 0. On console close Windows ends the entry a few seconds later anyway, and the Job Object then ends the helper (HOOK-6). Console close has no case: `GenerateConsoleCtrlEvent` cannot send `CTRL_CLOSE_EVENT`. (The Win32 behaviour here is from memory of its documentation, not re-read, not run.) (items: §3.2, W-PROC-4)
- **HOOK-6** An entry that is killed outright (KILL; TerminateProcess) leaves no helper process. On unix the sh shim's watchdog keeps running and still ends the helper at the deadline. The Windows entry starts the helper inside a Job Object with kill-on-close (named in the start itself, `PROC_THREAD_ATTRIBUTE_JOB_LIST`, so there is no moment outside it), and the helper dies as soon as the entry does. **proposed:** a hook leaves nothing behind there, however it ended: when its helper is gone, native or Perl, the entry ends the job, with every process the helper started in it. No helper starts anything in a hook that is meant to outlive it: Perl's forks (util.pm, skills/util.pm, userre.pm) are all waited for, and the native helper's children are in jobs of their own; `restart respawn`, which does leave a process, is a command (CMD-4) (`entry-leaves-nothing`) (items: §3.6, W-PROC-4)
- **HOOK-7** A hook that began natively is never run a second time, in Perl or natively, whatever its end: a shell cannot tell a start that failed (126 or 127) from a helper that read its stdin, did its work and ended with that code. A start that fails prints nothing and exits 0; the hook is lost, and the marker is made, so the calls after it run in Perl (SEL-7). A file that cannot run is found before that by the main session start, so what is left is one hook when the file breaks between two session starts. The Windows entry does the same after a failed CreateProcess. The native helper exits 0 in hook mode on every path, since any other code has the marker made (the helper's rule, R0b: §10) (`hook-exec-failed`; shim-suite `crash-hook-127-once`, `crash-hook-term-after-wait`) (items: §3.2, §3.3)
- **HOOK-8** A hook that runs in Perl also exits 0 with empty stderr, whatever Perl does. The sh shim wraps `main.pl` in `END { $? = 0 }` and sends stderr to `/dev/null`. **proposed:** the Windows entry supervises Perl the same way it supervises a native helper (exit 0, empty stderr, the Job Object): `perl -e 'END { $? = 0 } my $main = shift @ARGV; do $main;' <main.pl> <words>`, so that only a perl that ran main.pl to its end leaves 0; any other end takes MISS-1's path, whose row names no session when perl had read the payload (`hook-perl-exit-0` step 4, both entries). It runs no watchdog on a Perl hook. The sh shim runs none either: it `exec`s perl (`store_perl` in `src/launcher.tmpl`), so Claude Code's own timeout ends a Perl hook. No watchdog on a Perl hook is accepted as RW's starting point. The helper's walk to Claude Code starts at the entry's own parent, not at the entry, which ends with the hook: the sh shim tells the helper `<its pid>:<its parent>`, Perl as an argument and a native helper in `STORE_LAUNCHER_PARENT`, and the helper uses it only while that shell is its parent. A native hook that hands its call to Perl leaves the variable for the shim it runs in its own place, which passes the same start on; any other value from the environment is removed unread (shim-suite `parent-*`). On Windows nobody reads the pair: the Windows entry sets it for a native hook (`entry-hook-limit`), the native helper takes its walk's start from the system there (`native/src/proc/ident.rs`) and steps over the entry, a real parent, and a Perl helper gets no pair from the entry, so its walk starts from CLAUDE_PID (items: §3.2)
- **HOOK-9** The rulings-off switch (0.1.20's rulings pages): when `CLAUDE_PLUGIN_OPTION_RULINGS_PAGES` is one of its false words (`0`, `false`, `no` or `off`, in any case; `tests/fixtures/settings/rulings-pages-values.json`, the table the helper and the mod read too), `hook UserPromptSubmit` (whatever words follow) and `hook SessionStart --page N` (`--page` the third argument) read their stdin to the end and exit 0 with empty stdout and stderr before any other step of the entry: no helper starts, native (forced or routed) or Perl, and no record note is written. They do the same with the option unset or empty, as Claude Code leaves it for a setting at its default (off), when the user's settings file, `settings.json` in `CLAUDE_CONFIG_DIR` or, that unset or empty, in `$HOME/.claude`, is missing, or is a plain file that holds neither the text `rulings_pages` nor a `\u` escape (0.1.28). Any other value, a file that holds one of the two or cannot be read this way, a config folder that is no absolute path, `hook SessionStart` without `--page` and every other event go on as the rest of this spec says; the setting off in settings.json alone is the helper's to honour. The sh shim does it with `cat >/dev/null` at its top (`src/launcher.tmpl`), and goes on to the helper, which reads the payload, where there is no `cat`; so the setting off costs one shell per prompt (and one `grep` at the default) and no helper. **proposed:** the Windows entry does the same before its manifest read; `hook-rulings-off` runs against it (items: §3.2)

## 6. Other commands (items §3.1, §3.2)

- **CMD-1** The helper's exit code, stdout and stderr pass through unchanged: 0, 1, 3, 10-13, 64, 70 and 73 (items: §3.2)
- **CMD-2** A signal while the helper waits on a slow child: the helper's own code passes through (143 after TERM, HUP or INT inside `util::run`; 130 after INT and 143 after TERM in `wait`), and no process is left. The sh shim has `exec`'d the helper, so the signal reaches the helper directly. **proposed:** the Windows entry waits for the helper and returns its code; Ctrl-C gives 130, and Ctrl-Break or console close gives 143. The helper shares the entry's console, so it gets the event itself. The entry's console control handler (HOOK-5) returns TRUE, so the entry outlives the event and returns the helper's code: with the default handler the entry would end at once, and its kill-on-close Job Object (CMD-4) would end the helper before the helper could exit 130 or 143. An event that comes before the helper's start, while the entry asks an interpreter or Perl for its version, starts nothing: the command ends with the same code, a hook with 0 and no row (`entry-event-before-helper`). So in every mode the Windows entry is one more parent between `claude.exe` and the helper, which the helper's walk up to Claude Code's process (W-PROC-2) steps over (items: §3.2, W-PROC-4, W-PROC-2)
- **CMD-3** The argument bytes reach the helper unchanged: non-ASCII text, spaces, empty arguments, quotes and glob characters. One exception, on Windows: **a path has one form on each side of Git Bash's border.** A Perl helper there takes only a path that starts with `/` for a whole one and the native helper only `C:/x`, and a mod call may meet either one within one load, so the Windows entry gives Perl each path operand as `/c/x` (`C:\x`, `C:/x` and `\\?\C:\x`; a share's as `//server/share/x`), and so does the native helper when it hands a call to Perl, and the sh shim under Git Bash when it falls back to Perl itself, once Windows routes (`store_operand` in `src/launcher.tmpl`; `shim-paths`). The native helper reads `/c/x` in the same operands as `C:/x`. Operands are what the command line names as a path, in `--flag V` and `--flag=V` alike: the value of a path flag, and a bare word of a subcommand that takes a path; never a text, the value of an unknown flag or any other word (`native/src/entry/border.rs`, one rule for the entry and the helper, held to `tests/contract/cli.json`; the sh shim's lists are held to it, and both to `tests/launcher/path-operands.tsv`). The mod keeps whole Windows paths: what a helper tells it as `/c/x` it turns into `C:/x` where the answer comes in (`helperPath` in plugin/hooks/lib/platform.ts). A folder of Git Bash's own (`/tmp/x`, `/home/u`) has no Windows name: the mod opens no file by it, and the native helper refuses it as not absolute (`entry-paths`). On Windows the UTF-16 argv becomes UTF-8, and a lone surrogate becomes U+FFFD; no argument makes the entry fail. `argv-non-ascii` also passes argument and environment bytes that are not UTF-8 on unix (they reach the helper byte for byte) and a lone surrogate on Windows. The same holds for environment values on Windows: the entry passes each value with every lone surrogate replaced by U+FFFD, so the native helper and Git Bash's MSYS Perl read the same text (following T11-Q3: the new helper reads a lone surrogate as U+FFFD everywhere) (`argv-non-ascii` steps 10-12, windows: an argument and a variable through the real `perl.exe`, a variable through the native stub; whether MSYS Perl would make U+FFFD itself from a lone surrogate is not known here). A Rust entry reads them with `args_os` and `var_os`: `std::env::args` and `vars` panic on such values (platform.json W-ENC) (items: W-ENC)
- **CMD-4** **proposed:** in every mode, not only for hooks (HOOK-6), the Windows entry starts the helper in a Job Object with kill-on-close, so a killed entry leaves no helper. What a command's helper leaves running when it ends by itself goes on, as under the sh shim: the entry then takes kill-on-close from the job (`entry-leaves-nothing` step 4). Outside hook mode the entry is a parent that waits (CMD-2), and the mod's `$.process.run` timeout or the Bash tool may kill it. Without the Job Object the helper would keep running, keep a lock (W-LOCK-3's release delay) and keep writing files. The sh shim `exec`s the helper, so a killed entry is the helper itself (items: §3.6, W-PROC-4)
- **CMD-5** The status-line meter, `cache` with `--bar` among its arguments (0.1.13), shows the meter or nothing and exits 0 on every route, whatever its helper does. On the Perl route and on the native route (routed or forced) the helper's stdout passes through, its stderr is dropped and the call exits 0, also when the helper exits non-zero or ends on a signal; the sh shim runs the helper as a child with its own stderr dropped, not `exec`. Where the helper cannot run, the call prints nothing and exits 0 instead of the refusal: a forced native that cannot run (SEL-2's `REFUSED: helper-native <reason>`) and the helper-missing path (MISS-1's `REFUSED: helper-runtime`). Without `--bar` CMD-1, SEL-2 and MISS-1 hold as written. `cmd-cache-bar` covers both helpers' routes (items: §3.1, §3.2)

## 7. Perl and the helper-missing path (item §3.6)

- **PERL-1** Perl means perl 5.28 or later running `<root>/helper/main.pl`. The sh shim takes `command -v perl`, else `/usr/bin/perl`; the Windows entry takes PERL-2's. The version check is `perl -e 'exit($] < 5.028 ? 1 : 0)'` (exit 0: usable). The sh shim of 0.1.11 (merged from the release) runs no check of its own: main.pl's first lines refuse a perl older than 5.28 and, for a hook, run the shim again as `--fallback-hook hook <Event>`, stdin unread (MISS-1's path), and a hook's perl runs as the shim's child, `perl -e <code> main.pl <shim> <pid>:<parent> <words>`, so a perl that cannot start or ends on a signal takes MISS-1's path too; the stub's perl role answers both forms (§11). **proposed:** the Windows entry runs the same command, which the stub's perl role answers (§11). Before either entry starts Perl, it saves `PERL5LIB` and `PERLLIB` as `STORE_ORIG_PERL5LIB` and `STORE_ORIG_PERLLIB`, and unsets `PERL5OPT`, `PERL5LIB`, `PERLLIB`, `PERL5DB`, `PERL_UNICODE` and `PERLIO`. Both entries also set `PERL_BADLANG=0` for that perl, so a locale the system lacks gives no warning on stderr (port fix PF-10, `tests/contract/cli.json`: today's launcher gains it in 0.1.1, through the release). The Windows entry does so from the start, and the sh shim since the 0.1.11 merge, where the release's launcher template sets it (`perl-env-cleanup` step 2, run on every OS) (items: §3.1)
- **PERL-2** The Windows entry falls back to Perl only when Git Bash's Perl exists. **proposed:** that Perl is `<git>/usr/bin/perl.exe`, where `<git>` is the Git folder that `CLAUDE_CODE_GIT_BASH_PATH` names (`<git>/bin/bash.exe` or `<git>/usr/bin/bash.exe`, with `/` or `\` separators), else, also when that one has no `perl.exe`, `%ProgramFiles%/Git`, else the Git that a whole folder of `PATH` shows by its `git.exe` or `sh.exe` (`<git>/cmd`, `<git>/bin`, `<git>/<mingw>/bin` or `<git>/usr/bin`; a link there is also read where it leads): a Git installed for one user, or on another drive (`perl-git-bash-forms` step 5). Scoop's `shims\git.exe` is no link, so that Git is found only through the variable (remembered, not checked). Another perl on `PATH` is never used. The native helper hands a call to Perl through the sh shim while an `sh` is on `PATH`, and through the Windows entry only without one and only once Windows routes (`native/src/corelib/handover.rs`). A program that is not Git Bash does not give Perl Git Bash's `PATH`, and the Perl helper runs `ps`, `git` and other tools, so the entry starts Perl with `<git>/<mingw>/bin;<git>/usr/bin;` in front of `PATH` (Git Bash's order), where `<mingw>` is the folder of Git Bash's own MSYSTEM: `clangarm64` when `<git>/clangarm64/bin` exists (native ARM64 Git for Windows, MSYSTEM CLANGARM64: remembered, not checked here), else `mingw64`. Which folders an ARM64 install has is checked on the route. Which other variables MSYS Perl needs (for example `MSYSTEM`) is checked on the Windows route. **proposed:** MSYS Perl gets its arguments unchanged but for the form of its path operands (CMD-3). An MSYS program started by a program that is not MSYS parses its own command line, and, as remembered from Cygwin's `glob` setting (on by default; not re-read here), expands unquoted `*`, `?` and `[...]` against the working folder; its quoting rules may also differ from the Microsoft C runtime's that Rust's `Command` writes for. So the Windows entry puts every argument in quotes, a backslash before each quote and backslash in them; a word that starts with a drive gets an empty pair of single quotes in front, since Cygwin's start otherwise keeps every backslash of it and ends it at a quote (`argv-non-ascii`'s steps with the real Perl, in a working folder where `*`, `x?` and `[ab]` match files) (items: §3.6)
- **MISS-1** With no usable Perl, or no readable `helper/main.pl`: a hook prints nothing and exits 0 after appending one content-free row to `<watch>/<sid>.classic.jsonl`; any other command prints `REFUSED: helper-runtime` and exits 3. That file is the session's hook and helper event log, so the entry appends: it never truncates or rewrites it (no `>`, no `File::create`; the rows already there stay), and the row is one line ended by LF, with no CR, so the next appended row starts a line of its own and every line parses as JSON (`helper-missing` step 20 and `missing-home-userprofile` step 4 pre-seed the log with a row, want two lines and want the file to start with the pre-seeded bytes unchanged: `row`'s `keeps`; every row check wants the file to end in LF with no CR: `row`'s `lf`, §11). The whole line, LF included, is formatted into one buffer first and goes to the file in one append write: `O_APPEND` (Windows: `FILE_APPEND_DATA` without `FILE_WRITE_DATA`), as the helper's own rows in the same file are one `O_APPEND` write (`plugin/helper/lib/log.pm`), so two hooks of one session that append at once (for example Stop and SubagentStop) never join two rows into one broken line. The sh shim's one `printf` to a `>>` redirect makes one write for a row of this size; a Rust entry must not use `writeln!` on an unbuffered `File`, which can write the row and the LF in two calls (the Win32 flag and the Rust behaviour are from memory of their documentation, not re-read). No case checks the single write: two concurrent appenders would interleave too rarely to fail a step. The hook reads its stdin to the end, whatever its size, as the forced hook of SEL-2 does, so a caller that writes a large payload through a pipe never gets a broken pipe; only the first 64 KiB count for `<sid>`. The sh shim reads only those 64 KiB (`tr '\000' '\001' | head -c 65536`) and leaves the rest unread: it drains the rest only once its `windows_routed` flag is 1, so `helper-missing` step 21 sends its 432 KB payload through a pipe only when the entry's flag is 1, and the Windows entry drains from the start (`perl-needs-git-bash` step 3). The row is the row envelope of `tests/contract/files.json` (`row_envelope`) plus `event`, these keys and no others (the cases check the set; the key order, here the sh shim's `printf` in `store_missing`, is not part of the contract): `{"v":1,"ts":"<time>","ev":"helper_runtime_missing","sid":"<sid>","actor":"unknown","writer":"helper","pid":<pid>,"plugin_version":"<version>","cc_version":null,"turn_seq":null,"event":"<event>"}`. `<sid>` comes from the first 64 KiB of the payload: the first line on which the whole pattern matches (`"session_id"`, then `:` with only spaces, no tab, around it, then a quoted id of 8 to 64 of `[0-9A-Za-z-]`; a line that names `"session_id"` with no such id does not count), and the last such match on that line; else `unknown`. The payload is read as bytes, whatever the locale: the sh shim runs the sid's `sed` and the event's `tr` with `LC_ALL=C` and their stderr to the null device, so a UTF-8 locale with a payload whose 64 KiB cut splits a multibyte character still gives the id and empty stderr (before this fix macOS sed printed `RE error: illegal byte sequence` to the hook's stderr and the row went to `unknown`; GNU sed kept the stray byte in the id). A NUL byte is such a byte too: no id character and no line end, so `abcd<NUL>efgh` gives `unknown`, and a line with two ids and a NUL between them gives the last (`helper-missing` steps 23-24). The sh shim keeps the payload's bytes in its pipe and turns each NUL into 0x01 before its `sed`: a command substitution drops NUL bytes (bash 4.4 and later also say so on stderr), which made the id `abcdefgh` of that payload. `<event>` is the hook's event argument with everything but ASCII letters (bytes A-Z, a-z) removed. `<version>` is the value on the first line of `.claude-plugin/plugin.json` that holds a `"version"` value (the last such value on that line: the sh shim's `sed`), which for a plugin.json written one key per line is the first `"version"` value. `<watch>` is `CLAUDE_PLUGIN_OPTION_LOG_DIR`, else `CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT/.watch`, else `~/.local/state/<name>/handoffs/.watch` (0.1.2's default root; `$XDG_STATE_HOME/<name>/handoffs/.watch` when XDG_STATE_HOME is an absolute path). The sh shim of 0.1.11 also takes a handoff root that is not absolute (nor `~`) as unset, and writes no row in a watch folder that is not absolute or that a folder from it up to `/` marks as a git work tree or a `.planning` folder (the helper's root rule without git); **proposed:** the Windows entry takes the same default and rules (owed by the native helper's side; its cases, `missing-home-userprofile` and `perl-needs-git-bash`, name the new default already). A literal `${user_config.` value counts as unset (either option), and a leading `~` is the home folder. The sh shim takes `HOME` as it is, on unix and under Git Bash (an empty one gives `/.claude/...`: its `${HOME-}`). On Windows the home folder is `HOME` when it is set and not empty, else `USERPROFILE` (as the mod and W-PATH-4 read it), and `HOME`, `USERPROFILE`, `CLAUDE_PLUGIN_OPTION_LOG_DIR` and `CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT` may each arrive as `C:\` or `C:/`, or start with `~\`; **proposed:** the Windows entry converts each to the W-PATH-1 form before it uses it, and reads no MSYS `/c/` spelling, as the native helper does not (W-PATH-2): a value that W-PATH-2 does not read (`/c/x`, `\x`, `/x`, `C:x`) counts as unset, as a literal `${user_config.` value does, so the next source applies (the entry and the helper read one set of forms) (`missing-home-userprofile` steps 2, 3 and 5). The sh shim makes the folders and the file with umask 077 (`helper-missing` step 18 checks the modes, unix); **proposed:** the Windows entry applies the W-FS-1 rule (an ACL, reviewed in RW). **Known differences from `row_envelope`:** the entry's `ts` has whole seconds (`%Y-%m-%dT%H:%M:%S` and the offset as `+hh:mm`), not milliseconds, and its `pid` is the entry's own, not Claude Code's. The cases check `ts` by pattern and `pid` by type; changing the sh shim goes through the port-debt ledger (open) (items: §3.6, W-PATH-4, W-PATH-2, W-FS-1)

## 8. Record mode (item §6.8: test builds only)

- **REC-1** A shipped entry has no recorder. `STORE_RECORD_DIR` and the `record-calls` switch file do nothing, in test mode or not. Outside test mode it writes no record note either, not even at the name a test build's recorder makes (`STORE_RECORD_INNER=1` with `<folder>/raw/.note-<hex>`: SEAM-1) (items: §6.8)
- **REC-2** A test build (`tools/build --test-build`; for the Windows entry, RW's test build) records every call when test mode is on and `STORE_RECORD_DIR` names an absolute folder marked `.store-record-dir`. A recorded hook still exits 0 with empty stderr and the helper's stdout. A test build also records without test mode when the session switch is on: a regular file (not a symlink) named `record-calls` in the log folder (`CLAUDE_PLUGIN_OPTION_LOG_DIR`, else the handoff root's `.watch`, with MISS-1's rules for `${user_config.` and `~`). That is how real sessions are recorded (only once the recorder's safety rules pass review: test builds only, no deletes, stashes and secrets withheld, a marked record folder only). The Windows entry has the same switch and writes the same raw capture format, `store-raw-capture/1`: `src/recorder.pl` (`finish()`) defines it, `tools/lib/callrec.py` reads it, and `tests/golden/FORMAT.md` describes the recordings made from it. That includes the `helper` field, the text of the record note (SEAM-1) that the recorded run of the call wrote (`record-test-build-hook` checks `format`, `call`, `hook`, `exit` and `helper`). Like `src/recorder.pl`, it refuses a `STORE_RECORD_DIR`, a recordings folder or a key folder inside a git work tree (items: §6.8)

## 9. Test seams

- **SEAM-1** Only test mode turns on `STORE_HELPER=native`, `STORE_NATIVE_SUBS`, `STORE_TEST_UNAME` and `STORE_RECORD_NOTE`. Without test mode each of them is ignored, and `STORE_TEST_MODE=1` in a tree without the test-stage marker is no test mode, on every route: Perl, the forced and the routed native helper, the helper-missing fallback, the recorder of a test build and the status-line meter on each (`seams-need-test-stage`, `seams-need-test-stage-routes`, `seams-need-test-stage-routed`, `record-needs-test-stage`). A marker that is a symlink, a folder, or a regular file another user owns (the owner half of the gate: a hard link to a root-owned file, made without root) counts as none (§11's `test_stage` `link`, `folder` and `foreign`). The sh shim's own flag is no switch either: an environment entry `store_test=1` turns nothing on, with or without `STORE_TEST_MODE=1`, since the shim sets it empty before its marker check (`seams-need-test-stage` steps 3-4; tools/contract-env's TESTFLAG reads the same statically). Nor does an xtrace that bash takes from `SHELLOPTS` in the environment, whose `PS4` the shell expands before each traced command and which can assign (`PS4='$((store_test=1))'`): the shim's first command is `set +x`, which closes every expansion of `PS4` after it, so none follows the shim's `store_test=` (`tests/launcher/shim-suite.sh`'s `stage-xtrace-ignored`). It cannot close the one expansion for `set +x` itself, which comes before the shim's first command: that expansion can still assign (`${name:=...}`, `$((name=...))`) and run commands (`$(...)`), and a name it assigns keeps its value unless the shim sets that name again (it sets `store_test` empty after it). An environment that runs code in the shell (that `PS4` under an imported xtrace or `BASH_ENV`, before the shim's first command; a `BASH_FUNC_*` function, in place of the command it names whenever the shim calls it) is out of the shim's scope, as `PATH` is: such an environment can already set `PATH`, and with it the perl and the helper the shim starts. The Windows entry runs no shell, so neither applies to it. Outside test mode the routed native helper gets no `STORE_TEST_MODE` (the shim unsets it), so it names no ignored switch, where the Perl helper prints `<sub>: test switches ignored (not a test stage): <names>` on stderr (testgate's `note_ignored`): the two differ in what they tell the user, not in what runs. `STORE_RECORD_NOTE` names a new file, which gets one line saying which helper the call picked: `helper=native target=<target>` or `helper=perl reason=<reason>`. The entry writes it just before it starts that helper (HOOK-4's cases count from it). The note is a new file: one that is already there is never overwritten (the sh shim writes it under `set -C`), and no call writes it twice: a hook whose start fails is not run again (HOOK-7), so its note stays the native one (`hook-exec-failed`). A routed call that fails its checks (SEL-5) writes only the Perl note, because the checks run before the native note. One more writer, in test builds only (REC-2): the recorder runs the call again with `STORE_RECORD_INNER=1`, and that run writes the note outside test mode too, but only to the name the recorder made, an absolute `<folder>/raw/.note-<id>`, where `<id>` is lower-case hex digits and `-` and no part of the path is `.` or `..`; the recorder copies it into the capture's `helper` field. A test build that ignored the note there would record `helper: ""` for every session call (items: §3.1, §3.5)

## 10. Items this spec implements

| Item | Requirements |
|---|---|
| §3.1 | SEL-1, SEL-2, SEL-3, SEL-4, SEL-5, SEL-6, SEL-7, TGT-3, PERL-1, SEAM-1, CMD-5 |
| §3.2 | HOOK-1, HOOK-2, HOOK-3, HOOK-4, HOOK-5, HOOK-7, HOOK-8, HOOK-9, CMD-1, CMD-2, CMD-5 |
| §3.3 | SEL-4, SEL-5, SEL-7, HOOK-7 |
| §3.4 | ENT-2 |
| §3.5 | TGT-1, TGT-2, SEAM-1 |
| §3.6 | ENT-1, ENT-3, HOOK-6, CMD-4, PERL-2, MISS-1 |
| §3.7 | MAN-1, MAN-2, MAN-3, MAN-4, MAN-5 |
| §6.8 | REC-1, REC-2 |
| W-DIST | ENT-1 |
| W-ENC | ENT-3, HOOK-2, HOOK-3, CMD-3 |
| W-FS-1 | MISS-1 |
| W-FS-7 | HOOK-1 |
| W-HOOK-1 | HOOK-1 |
| W-HOOK-2 | HOOK-3 |
| W-HOOK-5 | ENT-2 |
| W-LOCK-4 | TGT-1, TGT-3 |
| W-PATH-1 | ENT-2 |
| W-PATH-2 | ENT-3, MISS-1 |
| W-PATH-3 | MAN-4 |
| W-PATH-4 | MISS-1 |
| W-PATH-6 | ENT-2 |
| W-PROC-2 | CMD-2 |
| W-PROC-4 | HOOK-5, HOOK-6, CMD-2, CMD-4 |

Not the entries' items: W-HOOK-3 (start-up budget: probe P-W4) and W-HOOK-4 (one run per event:
the `hooks.json` form, probe P-W2) depend on the hook form, not on the entry. W-MOD-1 is the
mod's argv. The binary side of §3.2 (SIGPIPE ignored, stderr to the null device, the panic
or thread wrapper, the helper's own watchdog) and the hook-mode exit-code rule of HOOK-7 (always 0)
are the native helper's, in R0b.

## 11. Case format

One JSON file per case, `tests/launcher/cases/<id>.json`:

    {"id": "<id: the file name>", "spec": ["HOOK-1", ...], "covers": ["W-HOOK-1", ...],
     "tags": [...], "note": "...", "env": {...}, "steps": [<step>, ...]}

- `covers` lists the Windows items (tests/contract/platform.json) that the case is a test of. Each one must list
  `case:<id>` in `tests/contract/platform.json`, and the reverse must hold too.
- `tags`:
  - `windows`: only the Windows entry runs it (section 12);
  - `sh`: only the sh shim runs it, because it uses a sh mechanism (section 13);
  - `unix`: it needs POSIX signals or mode bits;
  - `native-target`: it runs outside test mode and needs this machine's real platform to be a
    darwin or linux native target, which the sh shim routes natively (`shim-suite.sh`'s
    targets-seam-ignored asks the same); elsewhere, Windows included, it is NOT RUN;
  - `test-build`: it runs against a test build's entry;
  - `slow`: it takes a second or more.
- Case-level `env` is merged under each step's `env`.
- No step depends on the entry's generated routing table, which is empty in R0a but routes calls
  from R1 on (and is compiled into the Windows entry, ENT-1). A step that expects Perl runs in test
  mode with `STORE_NATIVE_SUBS` set (`""`: nothing routes, SEL-3); a native step sets the list it
  needs or `STORE_HELPER=native`; `STORE_HELPER=perl` and a `routing` step (sh cases) are fine too.
  Outside test mode (a step whose tree lacks the test-stage marker included) a step calls `no-such-sub`, a subcommand that `src/native/routing.json` must
  never name, or (the hook form of SEL-2) sets `STORE_HELPER=native` with no `manifest` or
  `manifest_text` and checks stdout only with a `stdout_re` whose `fallback=[a-z-]*` admits any
  reason: a correct entry then runs Perl whatever its table holds, unrouted (`fallback=`) or routed
  and failing its checks (`no-binary`, `windows-not-routed`, `platform`), while an entry that
  honoured the variable outside test mode would print nothing. The narrower
  `fallback=(no-binary|windows-not-routed)?` is the same form for a step that also sets
  `STORE_TEST_UNAME` to a machine with no target and needs `$MACHINE_TARGET`: on a machine with a
  target a correct entry never gives `platform`, while one that honoured the seam outside test mode
  does (seams-need-test-mode step 3). The static check refuses any other step, and a routing.json
  that names `no-such-sub`. It applies the rule to the expect that each `flag_expect` entry gives
  too.
- Every `row` check on a session log (a `file` ending in `.classic.jsonl`, MISS-1) has `lines` and
  `"lf": true`, and one on a log that the step pre-seeds with `files` has `"keeps": true`; the
  static check refuses one without, so no step can pass an entry that truncates or rewrites the
  log or leaves the row unended.
- A step whose expectation depends on the entry's generated `windows_routed` flag says so with
  `flag_expect` (below), as the routed `targets.tsv` steps do: it holds the behaviour of today's
  flag at 0 and the behaviour due with the flip at 1, so a flip without its template change fails.
- A step that cannot run here (for example `perl: real` with no perl, a symlink that cannot be
  made, no UTF-8 locale, a mode-000 file when the runner is root) is NOT RUN on its own, as a
  tagged step is: the case keeps the result of its other steps. Such a skip is an acceptance that
  did not run, so it also gets a line `WARN NOT RUN <case> <step>: <why>` (tools/check X-port
  repeats them), and the CASES line counts the skipped steps of passing cases by kind: tagged
  windows, tagged sh or unix, and not run here. Where the step should run and the runner itself
  fails, the step FAILs instead: a `tools/build --test-build` that fails when the runner makes the
  sh shim's test build (with `--entry` and no `--test-entry` those steps are NOT RUN), and a
  `CTRL_C` or `CTRL_BREAK` that cannot be sent. A step whose only problems are timing bounds
  (`ms_min`, `ms_max`, `watchdog`) runs again: once after an end that came too early, and up to five
  runs in all while it only ends too late, which a loaded machine can cause. When a run passes, the
  PASS line names the step and the first run's miss. A late watchdog misses every time.

A step:
- `argv`: the entry's arguments. On unix, `\udc80`-`\udcff` stand for the raw bytes 0x80-0xff
  (surrogateescape). Any other lone surrogate is for a step tagged `windows`.
- `tags`: `windows`, `sh` or `unix`, with the case tags' meaning, for one step. A case whose steps
  are all NOT RUN is NOT RUN; otherwise its PASS line counts the steps that did not run.
- `env`: the environment, on top of a clean one. That clean environment holds `PATH` and `HOME`
  (`$WORK/home`), plus `SystemRoot` and the temp variables on Windows.
- `uname` (default `Darwin 23.6.0 arm64`, a native target): sets `STORE_TEST_UNAME` when test
  mode is on. `null` leaves it unset.
- `manifest`: the `MANIFEST` lines (default: none, so there is no file), written after a comment
  line, each ended by LF. `manifest_text` instead: the file's exact text (MAN-1's line rules).
- `native`: the files under `scripts/native/`:
  `{"<file>": "stub" | "broken" | "broken-126" | "text" | "folder", "<file>:mode": "0644"}`.
  - `stub` is the stub helper.
  - `broken` cannot start (unix and the sh shim under Git Bash: `#!/no/such/interpreter`; the
    Windows entry: text in a `.exe`).
  - `broken-126` cannot start, but exists (unix and the sh shim under Git Bash: a `#!` naming a
    folder, LF only, the folder in the C:/ form under Git Bash, so MSYS gives 126; the Windows
    entry: as `broken`).
- `$EXE` is empty on unix and `.exe` on Windows, so a manifest can name `stub$EXE`.
- `plugin`: `{"main_pl": false}` gives a tree with no `helper/main.pl`, and `{"main_pl": "<perl>"}`
  gives that text as `main.pl`; `"main_pl_mode": "0000"` sets its mode (unix steps; NOT RUN when
  the runner is root). `"plugin_json": "<text>"` is `.claude-plugin/plugin.json`'s exact text
  (default: one line, `"version": "9.9.9"`). `{"link": "dir" | "entry" | "junction"}` calls the
  entry through a symlinked plugin folder, through a symlink to the entry, or (Windows only,
  against either entry; NOT RUN by design elsewhere) through a directory junction to the plugin
  folder. A junction needs no privilege, so that step runs on a PC without Developer Mode or admin
  rights, where `dir` and `entry` are NOT RUN (WinError 1314).
  Every staged tree holds the test-stage marker `.store-test-stage`; `"test_stage": false` leaves it
  out, and `"link"` (a symlink to a regular file), `"folder"` or `"foreign"` (a hard link to a
  regular file another user owns, from `tools/lib/stagegate.py`'s `FOREIGN` list) plants in its
  place what `helper/lib/testgate.pm` refuses, so the step runs outside test mode whatever
  `STORE_TEST_MODE` says (SEAM-1). A `link` or `foreign` step is a unix step (the case or the step
  tagged `unix`). A `foreign` step is NOT RUN where no such file links into the work folder (another
  volume, a runner that is root); where Linux's `fs.protected_hardlinks` refuses it, that NOT RUN is
  by design, as a platform tag's is.
- `perl`: `fake` (the default: the stub in its perl role, first on `PATH`; on Windows,
  `<git>/usr/bin/perl.exe` with `CLAUDE_CODE_GIT_BASH_PATH` set in the W-PATH-1 form),
  `fake-backslash` (Windows: the same with backslashes), `programfiles` (Windows: under
  `%ProgramFiles%/Git`, the variable unset), `git-path` (Windows: under `<git>`, the variable unset and
  `<git>/cmd` with a git.exe on `PATH`), `path` (Windows: a perl.exe on `PATH` only), `real`
  (unix: the perl on `/usr/bin:/bin:/usr/sbin:/sbin`; Windows: Git Bash's own `perl.exe`, found
  from the runner's `CLAUDE_CODE_GIT_BASH_PATH`, else `%ProgramFiles%/Git`; NOT RUN without one),
  or `none`. On unix the Windows forms are `fake`.
- `node`: a version string. The stub in its interpreter role, named `node`, goes on `PATH` and
  prints that version for `--version`.
- `routing`: the generated routing table, filled into a copy of the sh shim (`sh` cases only).
- `files`: `{"<path>": "<text>" | {"text": ..., "count": N}}`, files written before the call
  (placeholders filled in both; folders made), for example a session log that already holds a row.
- `links`: `{"<path>": "<target>"}`, a link made there after the files (Windows: a junction to a folder; a
  symlink to a file, NOT RUN without the right to make one).
- `foreign`: paths whose owner becomes the Administrators group (Windows; NOT RUN where the session may not).
- `ages`: `{"<path>": N}`, the file dated N seconds before now, ahead of now when N is below 0.
- `stdin` (text), `stdin_hex`, or `stdin_repeat` (`{"text": ..., "count": N, "then": ...}`: the
  text N times, then the optional `then` text). The runner gives it as a file, except with
  `stdin_drained` (below).
- `stdout_mode`: `closed` (fd 1 closed: unix only) or `first-line` (the reader reads one line,
  then closes its end).
- `signal`: `{"after_ms": N, "sig": "TERM" | "INT" | "HUP" | "KILL" | "CTRL_C" | "CTRL_BREAK"}`,
  sent to the entry. `KILL` means TerminateProcess on Windows; `CTRL_*` works on Windows only (on
  unix such a step sends nothing). When the step's stub writes its pid (`STUB_DO pid:<file>`) and
  that file is still empty after `after_ms` (a loaded host, where the chain up to the stub can take
  longer), the runner waits for it (at most 10 s, while the entry runs), then 200 ms more, before
  it sends: the signal is meant to meet the helper while it runs.
  A process group made with `CREATE_NEW_PROCESS_GROUP` starts with Ctrl-C disabled, and
  `CTRL_C_EVENT` cannot be sent to one group. So a `CTRL_C` step starts the entry with a console
  of its own (`CREATE_NEW_CONSOLE`, hidden), and a small Python process attaches to that console,
  ignores Ctrl-C itself and sends the event to group 0 there: the entry and the helper get it, and
  nothing on the runner's console does (not the runner, its shell or a CI step). When the event
  cannot be sent, the step FAILs (above). Every other step starts the entry in a new group, which
  `CTRL_BREAK_EVENT` can target. (From the Win32 documentation of CreateProcess, AttachConsole
  and GenerateConsoleCtrlEvent, as remembered: not re-read here, and not run yet.)
- `table`: `"targets.tsv"` expands to two steps per row of that file, one forced and one routed,
  as `tests/launcher/shim-suite.sh` checks it. A routed step of a Windows target follows the entry's
  `windows_routed` flag (read from the sh shim, or `--windows-routed` for `--entry`; without it
  those steps are NOT RUN).
- `expect`:
  - `exit` (a number or a list of numbers);
  - `stdout`, `stdout_hex` or `stdout_re`;
  - `stderr` or `stderr_empty`;
  - `note`: the `STORE_RECORD_NOTE` line, or `null` for no note file;
  - `ms_min` and `ms_max` (from the entry's start), or `watchdog: "<Event>"`: bounds from
    `hooks.json`, the timeout minus 0.45 s to the timeout itself, counted from the record note
    (the note file's last change; with no note, from the entry's start). So an entry whose
    watchdog fires at the timeout or later fails, because it ends after Claude Code would end the
    hook, and the entry's own start-up under load does not count. An event that `hooks.json` does
    not name counts from the smallest timeout. (Measured on macOS at load 15-25: the sh shim ends
    1705-1713 ms after the note for StopFailure, and a copy whose watchdog is 2 s ends at
    2007-2009 ms.)
  - `stdin_copy` (the stub's copy of stdin equals the step's stdin);
  - `stdin_drained` (the step's stdin goes through a pipe, written by a thread: the entry must read
    it to the end; a broken pipe, or a writer still blocked 10 s after the entry ended, fails);
  - `argv_copy` (the stub's copy of its arguments equals `argv`);
  - `pids_gone_ms` (every pid the stub wrote is gone that many ms after the entry started);
  - `pids_stay` (`N`: that many of them still run when the entry has ended; the runner ends them);
  - `group_empty` (unix: nothing is left in the entry's process group);
  - `row` (`{"file": ..., "fields": {...}, "exact": true, "lines": 1, "lf": true, "keeps": true}`:
    the file's last JSON line holds these fields, with `exact` no other key, with `lines` the file
    holds that many lines, with `lf` the file ends in LF and holds no CR, and with `keeps` the file
    starts with the exact bytes that the step's `files` wrote to it before the call; a field's
    value is the value, `{"type": "int" | "string" | "null"}` or `{"re": PATTERN}`, placeholders
    filled; a `file` with `*` must match exactly one file, such as a raw capture);
  - `untouched` (folders whose entry list must not change);
  - `glob_count` (`{"<pattern>": N}`: that many files match);
  - `modes` (`{"<path>": "0700"}`: the mode bits of each path; checked on unix only).
- `flag_expect`: `{"0": {...}, "1": {...}}`, `expect` keys added (over `expect`) by the entry's
  `windows_routed` flag: read from the sh shim, or `--windows-routed` for `--entry`; without it
  the step is NOT RUN. A key given at 1 only, such as `stdin_drained`, is not checked at 0.

Placeholders: `$WORK` (the case's temp folder), `$WORK_MSYS` (on Windows `$WORK` in Git Bash's
`/c/...` form, which W-PATH-2 does not read; elsewhere `$WORK`), `$WORK_C` (on Windows `$WORK` in the `C:/...` form; elsewhere `$WORK`), `$PLUGIN` (the plugin root in the entry's form,
ENT-2), `$PLUGIN_BS` (the root with backslashes, for Windows manifest lines), `$MIRROR` (`$PLUGIN` as SEL-7's marker mirrors it: no `/` in front, a drive as `c/`), `$UTF8_LOCALE` (a
UTF-8 locale from `locale -a`, else the step is NOT RUN; Windows: `C.UTF-8`), `$HOME`, `$SID`, `$ENTRY_PID` and `$RUNNER_PID` (in an `expect`: the entry's process id, and its parent's, the runner's),
`$NAME` (the plugin name), `$EXE`, `$TARGET` (the target that the default `uname` maps to), and
`$MACHINE_TARGET` in a step (this machine's target: `--expect-target`, else `IsWow64Process2` on
Windows, else `uname` as TGT-1 maps it), and `$OTHER_WINDOWS_TARGET` (the Windows target that is
not `$MACHINE_TARGET`; the step is NOT RUN on a machine whose target is not a Windows one).

**The stub** (`tests/launcher/stub-helper`; on Windows, an `.exe` that implements the same
contract, given with `--stub`) has three roles, chosen by its own file name:
- **helper** (any other name): with no arguments (the probe, SEL-7) prints a usage line on stderr and exits 64 (with `STUB_PROBE` that code; `hang`: it sleeps 30 s first); else prints `stub <args> root=<STORE_PLUGIN_ROOT> fallback=<STORE_NATIVE_FALLBACK>`. In a hook it then prints `stdin=<payload>`, unless a `stdin:` word copies stdin instead.
- **perl** (`perl`, `perl.exe`): answers PERL-1's version check, `-e` with exactly the code
  `exit($] < 5.028 ? 1 : 0)`, with exit 0, or with exit 1 (a perl older than 5.28: MISS-1's "no
  usable Perl") when `STUB_PERL_OLD=1`. The sh shim's hook start (`-e <code> main.pl <shim>
  <pid>:<parent> <words>`) loses its shim and pid words, and with `STUB_PERL_OLD=1` runs the shim
  again as `--fallback-hook <words>`, as main.pl's guard does; a start of main.pl with no `-e` and
  `STUB_PERL_OLD=1` prints `REFUSED: helper-runtime` and exits 3. Any other `-e` code that contains `$]` (another version
  check) exits 2 with no output, so an entry with a wrong check fails its Perl steps. Otherwise it
  drops a leading `-e <code>`, prints `perl <args> fallback=<...>` with every remaining argument,
  and then takes the next argument as the script (`main.pl`): as in the node role, the hook test
  (`stdin=<payload>` when the argument after the script is `hook`) and the `STUB_DO` words,
  `argv:` included, see only the arguments after it. On Windows it reads its command line as Git Bash's programs do (PERL-2).
- **node** (`node`, `node.exe`): prints `STUB_NODE_VERSION` (default `v20.11.1`) for `--version`;
  `exit:N` there means no output and exit N, and ` flood:N` after the version N more bytes. Otherwise it prints `node <script>` and then acts as
  the helper with the remaining arguments.

In every role, `STUB_DO` holds words that run in order:
- `pid:<file>` appends the stub's own pid to the file;
- `stdin:<file>` copies stdin there;
- `argv:<file>` writes the arguments there, each one ended by a NUL byte;
- `cat:<file>` writes that file's bytes to stdout;
- `env:<A,B>` prints `env A=<value>` (or `env A unset`) for each name;
- `stderr` writes a line to stderr;
- `exit:N` exits with code N;
- `sigpipe`, `term` and `kill` make the stub die by that signal (Windows: it ends itself with exit
  code 141, 143 or 137);
- `hang` sleeps for 30 s, with the same pid;
- `ignore-term` ignores TERM, then sleeps for 30 s with the same pid, so only KILL ends it
  (Windows: it only sleeps; TerminateProcess and the Job Object end it anyway);
- `leave-child` starts a 30 s child that keeps the stub's streams open, writes its pid to the `pid:` file and goes on;
- `slow-check` (perl): the version check writes its pid to the `pid:` file and takes 5 s;
- `slow-child` starts a 30 s child, whose pid goes to the `pid:` file, prints the line `ready` on
  stdout once its handler is in place, and on TERM, HUP or INT ends the child and exits 143;
- `wait-signals` prints the line `waiting` on stdout once its handlers are in place, then waits
  30 s, and exits 130 on INT and 143 on TERM (Windows: Ctrl-C and Ctrl-Break). The cases expect
  these lines (`cmd-signal-slow-child`, `cmd-console-ctrl`).

## 12. Cases tagged windows

These cases make sense only for the Windows entry. Against the sh shim they print `NOT RUN`, and
they wait on the Windows route. Steps tagged `windows` inside other cases wait the same
way; the static check holds this line to the cases:

Cases with steps tagged `windows`: `argv-non-ascii`, `cmd-exec-failed`, `manifest-bad-paths`, `manifest-interp`, `seams-need-test-stage`, `sel-unrouted-to-perl`, `targets-from-os`.

- `plugin-root-drive-form`: STORE_PLUGIN_ROOT in the `C:/...` form (ENT-2)
- `manifest-not-exe-name`: an `exe` line naming a file without `.exe` gives `not-executable` (MAN-2)
- `hook-ctrl-break`: Ctrl-Break to the entry while a hook runs (HOOK-5)
- `hook-entry-killed-job-object`: TerminateProcess on the entry ends the helper at once (HOOK-6)
- `cmd-entry-killed-job-object`: TerminateProcess on the entry while a command waits on a slow child ends both (CMD-4)
- `cmd-console-ctrl`: Ctrl-C and Ctrl-Break while a command waits: 130 and 143 (CMD-2)
- `perl-needs-git-bash`: no Git Bash Perl, so the helper-missing path (PERL-2, MISS-1)
- `perl-not-from-path`: a perl on `PATH` that is not Git Bash's is not used (PERL-2)
- `perl-git-bash-forms`: Git Bash's Perl from a backslash `CLAUDE_CODE_GIT_BASH_PATH` and from `%ProgramFiles%/Git`, and its `PATH` (PERL-2)
- `entry-known-bad`: SEL-7's probe and marker, which the sh shim's own suite holds for the sh shim (SEL-7, HOOK-7)
- `entry-paths`: the path operands a Perl helper gets, as `/c/x` (CMD-3, PERL-2)
- `entry-hook-limit`: what a native hook is told of its time and of the entry's parent (HOOK-4, HOOK-8)
- `entry-leaves-nothing`: a hook's helper that leaves a child: the child ends; a command's goes on (HOOK-6, CMD-4)
- `entry-event-before-helper`: Ctrl-Break before any helper runs (CMD-2, HOOK-5)
- `missing-home-userprofile`: the helper-missing row under `USERPROFILE` when `HOME` is unset, and a `/c/` log folder read as unset (MISS-1)

## 13. Cases tagged sh

These cases use a sh mechanism. Against the Windows entry they print `NOT RUN`:

- `targets-seam-needs-test-mode`: it edits the routing table in a copy of the sh shim (TGT-2, SEAM-1)
- `seams-need-test-stage-routes`: each step edits the routing table in a copy of the sh shim, whose tree lacks the test-stage marker (SEAM-1, SEL-2, MISS-1, CMD-5)
- `seams-need-test-stage-routed`: the same, for the routed native helper on this machine's own target (SEAM-1, TGT-2, CMD-5)
- `manifest-not-executable`: a mode bit (MAN-2)
- `hook-signal-to-entry`: POSIX TERM, INT and HUP (HOOK-5)
- `hook-closed-stdout`: fd 1 closed before the start (HOOK-1)
- `cmd-signal-slow-child`: POSIX signals while a command waits (CMD-2)
- `shim-paths`: the path operands that the shim's own fall-back to Perl turns once Windows routes (CMD-3)
- `shim-known-bad-rows`: a marker of either Windows file, once Windows routes (SEL-7, TGT-1)
