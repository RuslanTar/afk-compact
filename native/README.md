# native/: the native helper (helper port, R0b)

**Port history.** Commit hashes written in this file and in the crate's comments name release
commits of this line or commits of the port's local archive, the port branch r0b at 3263e992.
The port's later work is part of the port commit and is named by what it did, with no hash; see
PORT-DEBT.md, Port history.

One Rust crate, package and binary `store`. It does not ship: from R1 on, `tools/release`'s
outputs ship as `scripts/native/store-<os>-<arch>[.exe]`. Toolchain, layout and steps:
the sections Commands, Layout and Each step's check below.

## Commands

The toolchain lives outside the repo (`tools/install-rust-toolchain`; Rust 1.99.1, zig 0.17.0,
cargo-zigbuild 0.24.0) and runs through `tools/rust-env`, which sets RUSTUP_HOME, CARGO_HOME and
PATH for one command. On a shared machine, prefix `nice -n 15` and set `CARGO_BUILD_JOBS`.

| What | Command (from native/) |
|---|---|
| unit tests and the guard tests (`tests/guard.rs`: the binary run directly) | `../tools/rust-env cargo test --locked` |
| lint, format | `../tools/rust-env cargo clippy --locked --all-targets -- -D warnings`, `../tools/rust-env cargo fmt --check` |
| a Windows or musl target, checked | the same clippy line with `--target x86_64-pc-windows-gnu` (or `aarch64-pc-windows-gnullvm`, `aarch64-unknown-linux-musl`) |
| six release binaries | `../tools/native-build` (sha256 and size in `target/dist/BUILD.tsv`; gate 10 MB each, 60 MB together; the host's own target's binary then gets the test-stage gate check, `tools/lib/stagegate.py`) |
| the two helpers side by side, over copies of real sessions and of the cases' states (macOS; its usage text has the rules) | `../tools/native-trial --sessions N --cases N` |
| the distribution files (`scripts/native/`: the six binaries, `MANIFEST`, `SHA256SUMS`, `THIRD_PARTY_NOTICES`), from the commit HEAD, built twice and compared, then checked (size, sums, the launcher over `MANIFEST`, every gate of `tools/gates` with its byte scan of the binaries); nothing is published or put into `plugin/` | `../tools/release --out <empty folder outside the checkout> --names <the competitor-name list>`; needs a Mac for all six, or for `--set macos-linux`, a release without Windows while `windows_routed` is false (`--target` for a trial of some); tests: `tools/lib/test_release.py` |
| the whole plugin with its native files, checked and started: a folder this machine can install from, or a release's one zip with the `src/native/release.json` that names it; nothing is installed or published | `../tools/bundle local --commit REV --native FILE --sha256 HEX --built-from REV --out DIR`, `../tools/bundle zip --release DIR --out DIR2` (DIR: tools/release's); tests: `tools/lib/test_bundle.py`, `tools/lib/test_marketplace_entry.py` |
| the shipped side of the test-stage gate (a dev build stands in for the marker) | `../tools/native-build --host --out <dir>`, or `python3 ../tools/lib/stagegate.py <release binary>` (tests: `tools/lib/test_stagegate.py`) |
| the no-network gate | `../tools/native-netgate` (tests: `tools/lib/test_native_netgate.py`) |
| the launcher's crash cases on a real binary | `sh ../tests/launcher/shim-suite.sh --only crash- --native target/dist/store-darwin-arm64` |
| the `__test` surface | `STORE_TEST_MODE=1 target/debug/store __test ping` |
| the vectors through `__test` | `../tools/vectors-check --helper cmd=target/debug/store [--file sha_vectors --all-ported]` (a dev build: release and fastrel abort on a panic, so a panicking line would end the whole file) |
| W-TIME's Windows zone code (timefmt.rs `tzdb`, jiff's bundled database) on unix | `../tools/rust-env cargo test --locked --features tzdb-host`, then `../tools/vectors-check --helper cmd=target/debug/store --file stamp_spec --file w_proc_1 --all-ported` over the build it leaves (a check build only; no shipped binary has the feature) |
| the helper cases in a slice's three modes (from the checkout root; the slice: `--native-subs LIST`, default every ported command) | `perl tests/helper/run.pl --mode perl`, then `--mode mixed --native-bin native/target/debug/store` (the slice native, the rest Perl) and `--mode native --native-bin ...` (only the cases that call nothing else; no Perl); a slice call that fell back to Perl fails its case (tests: `tools/lib/test_runner_modes.py`) |
| the whole case suite in the three modes on GitHub, the modes compared case by case (`tools/lib/suite_modes.py`), and the mod's recorded replies through the native helper | `gh workflow run ci.yml --ref BRANCH -f only=native-suite-ubuntu` (`-f cases=REGEX`: only those cases); the replies alone: `../tools/helper-replies-gen --check --native-bin FILE` |
| a check that holds for one helper alone | in the case, on the `files` or `rows` entry: `"helper": "perl"` or `"native"`, with `"why"` (tests/helper/run.pl, One helper's checks) |
| the 63 regex span goldens through `__test regex_spans` | `../tools/vectors-check --helper cmd=target/debug/store --regex-spans [--file secret]` |
| the Linux half (musl), in a throwaway `--network none` container (from the checkout root) | `tools/native-linux [--target aarch64-unknown-linux-musl]`: builds the musl test binaries and the dev `store`, then runs every test binary, the vectors as X-native runs them, tools/native-console-check, tools/native-test-check, the launcher's crash cases with that `store` under /bin/dash and /bin/bash (`tests/launcher/shim-suite.sh --only crash- --native`; busybox ash is not run there) and the portable Perl lock scenarios (`tests/scenarios/lock-*.json`) on Linux; needs Docker and the node:20 image (never pulled) |
| all of the above that a step needs, in one command (from the checkout root) | `tools/check native --names <the competitor-name list> [--linux]`: the per-line gates and the launcher text rules over native/ (gates.md R0b items 2-6), then fmt, clippy for the host and the five other shipped targets, cargo test, the no-network gate, `tools/native-build --host` (the release build's test-stage gate) and the vectors runs: the files of testcmd.rs `PORTED` and the span goldens with `--all-ported`, the others without, then the tzdb-host leg (clippy and cargo test with the feature, stamp_spec and w_proc_1 over that build, a sentinel line that only that build answers so on macOS and Linux, then `cargo build --locked` to put the default dev build back) (tools/lib/test_native_check.py pins these); `--linux` adds `tools/native-linux` |

Windows binaries are built on every step; running them waits for a Windows machine.

## Size

The size gate (`../tools/native-build`, step 1): at most 10 MB per binary,
60 MB for the six. W-TIME's pin adds jiff and its bundled database (jiff-tzdb's
concatenated tzdata, 206,788 bytes) to the two Windows binaries only; the unix builds do not
compile jiff (no shipped build turns `tzdb-host` on). Measured against r0b
81e41b21, both through `tools/native-build`: store-windows-amd64.exe 2,426,368 to 2,759,680
bytes (+333,312), store-windows-arm64.exe 2,027,520 to 2,348,544 (+321,024); all six
14,298,336 bytes. The gate holds with room to spare, so the bundle stays whole (no zone
subset).

## Layout

| File | Holds |
|---|---|
| `src/main.rs` | argv dispatch over the 48 subcommands of `tests/contract/cli.json` (`SUBCOMMANDS`; `run` is None until a slice ports one), `__test` (test mode only), the hook-mode guard, `plugin_root()` |
| `src/exit.rs` | the one exit routine: clean-ups, the panic hook, the signal mapping, the hook watchdog |
| `src/seams.rs` | STORE_TEST_* seams (only with STORE_TEST_MODE=1 on a test stage: the marker `.store-test-stage` three folders above the binary, or a dev build), and STORE_TEST_NATIVE_DO, the crash-case stand-in |
| `src/testcmd.rs` | `__test <builtin> --root DIR`: the registry of every module's builtins and the line loop |
| `src/testkit.rs` | the `__test` types (`Builtin`, `Ctx`, `Tv`, the harness's JSON); names no other module |
| `src/jsonc.rs` `args.rs` `sha.rs` `timefmt.rs` `lock.rs` `proc/ident.rs` `proc/run.rs` `rx.rs` `secrets.rs` | stubs for steps 2-8, each saying what it will hold and which vectors check it; the cross-module API (below) declared with `todo!()` bodies |
| `src/proc/mod.rs` | `pub mod ident; pub mod run;` only: step 5 owns ident.rs, step 7 run.rs |
| `src/plat/{mod,unix,windows}.rs` | the OS layer; unix.rs and windows.rs hold the skeleton's own calls and stay the skeleton's |
| `src/plat/fs.rs` | util.pm's path and file helpers (`dirname`, `basename`, `mkdir_p`, `read_file` whole; `home`, `clean_path`, `real_path` for the plat step) |
| `tests/guard.rs` | the binary's own guard run directly: hook mode, command-mode codes, signals, clean-ups and their budget, the seam outside test mode |
| `clippy.toml` | refuses `std::process::exit`, `std::process::abort` and `std::env::var`/`var_os`/`vars`/`vars_os` outside exit.rs and seams.rs; tools/native-netgate refuses a `clippy::disallowed_methods` (or `style`, `all`) lint attribute anywhere else but tests/ |
| `src/corelib/` | the port of the helper's core layer (slice A); `cmd/` holds slice A's commands, one file each, whose `RUN` is None until the command is ported; `settings.rs` holds the settings keys, whose rows (`settings_table.rs`) `tools/build` makes from plugin/helper/lib/settings.pm: edit that file, never the rows; `settings_source.rs`, `settings_read.rs` and `settings_rules.rs` hold what reads them; `util.rs` holds util.pm's functions that are in no leaf module, and Perl's string operators over `PStr` |
| `src/skills/` `src/watch/` `src/watchexport/` | the later slices' modules; empty now. `watchexport/` is the report path the no-network gate follows |
| `netgate.tsv` | the no-network gate's allow lists: crates, windows-sys features, and per file the libc names, extern symbols, macros and includes |

The core layer's folder is `corelib/`, not `core/`: a module named `core` at the crate root shadows
the `core` crate, so `use core::mem;` names the local module and fails (E0432, checked with rustc
1.99.1); the crate is then reachable only as `::core`.

## How a step adds its part

Each step edits its own module file(s) and their tests (its own `tests/<step>.rs`, below), its
rows under its file's heading in `netgate.tsv` (every step's src and tests file has its heading
already), and at most dependency lines in `Cargo.toml` (every crate the regex engines need
is in already, and the windows-sys features the steps need: Console, JobObjects, Security). So
steps in separate worktrees touch different lines. Files by step: jsonc.rs (2), sha.rs (3),
args.rs (4), timefmt.rs and proc/ident.rs (5), lock.rs (6), proc/run.rs (7), rx.rs and
secrets.rs (8), plat/mod.rs, plat/fs.rs's todo!() bodies and plat/windows.rs's Windows-only
parts (9). The rest (main.rs, exit.rs, seams.rs, testcmd.rs, testkit.rs, plat/unix.rs, the
skeleton's lines of plat/windows.rs, proc/mod.rs, clippy.toml, netgate.tsv's crate and feature
rows) is no step's.

- **The cross-module API**: the functions and types other steps call are declared in their
  step's file with `todo!()` bodies, so a step compiles against them before their step lands
  (a call still panics until then, so its checks wait for that step): `jsonc::{PStr, Num, Val,
  decode, encode, encode_bytes, DecodeError}` (the spike's value model), `timefmt::{now
  (STORE_TEST_NOW), clock_ms, sleep_ms, iso, parse_iso}`, `proc::ident::{start_time,
  lstart_epoch, alive, host, claude_pid}`, `proc::run::{run, Opts, Outcome, which}`,
  `plat::fs::{dirname, basename, path, mkdir_p, read_file, home, clean_path, real_path}`,
  `lock::{Owner, LockErr, with}` (the spike's form: an `on_stale(reason)` callback stands in
  for lock.pm's `rc::emit('lock_stale', ...)`, whose rc module comes with the core slice),
  `secrets::{Rules, rules_from_spec, scan, redact, Hit}` (the rules come in as a decoded spec, so
  secrets needs no spec or settings module). The step fills the bodies and may add items; a
  change of a declared signature is a change for every caller. R1 changed one:
  `claude_pid` takes the session's folder (rc::sid_dir), whose classic-alive.json holds the
  start time.
- **`__test` builtins**: return them from the module's `test_builtins()`, using
  `crate::testkit::{Builtin, Ctx, Tv}`. testcmd.rs lists every module already, so it needs no
  edit (a new module adds one line to `REGISTRIES`). A builtin of `tests/vectors/INDEX.tsv`
  that no module has answers `{"error": "not yet ported: <name>"}` per line. The builtins by
  module: jsonc `json_roundtrip`, `jsonc_bytes`; sha `sha_vectors`; timefmt `stamp_spec`,
  `w_proc_1`; secrets `secret_corpus`, `bd2_pins`; plat `w_path_1`, `w_fs_5`, `w_path_3` (and
  its own `plat_fs`, for tools/native-test-check); proc::run `w_proc_4`; R1 slices
  `detect_tsv`, `settings_prod`, `repo_check`, `assemble_goldens`, `handoff_turn_api`.
  `w_path_3` (W-PATH-2, -3 and -5's absolute, same, inside and resolve checks; 75 lines, pure:
  the 4 inside-sweep-* lines cover the sweep's temp scope) and `w_proc_4` (W-PROC-4's executable clause, 32 lines, on files made for real) are ported;
  they run with `--all-ported` in X-native and the kit's native-test step (steps 7 and
  9 below). `w_proc_2` (W-PROC-2's parent walk on canned Toolhelp32 tables from Windows runs'
  P-W6 records, with E-5; 19 lines) is R0b's last vector file.
  Not R0b exit items (a vector that
  needs a guard or module of a later slice moves to that slice; tests/vectors/README.md "Which
  round answers each file"): `w_root_check` (W-PATH-3's root check,
  moved out of `w_path_3`: the root check on a temp work tree with git canned and git's call
  pinned, reason `root-invalid` for a root W-PATH-2 cannot read) and `roots_guard`'s `forms` and
  `check` lines bind in slice A (R1: core's roots and git); `roots_guard` whole (its `refused`
  lines are watch::ctx's, PF-14) and `w_fs_2` (watch/cache.pm's save) in slice C (R3);
  `w_enc_paths` (skills::util::abs_path) in slice D (R3). Until then X-native runs them without
  `--all-ported` (tools/check `NATIVE_PENDING_VECTORS`).
  `Ctx::bytes` reads a vector's byte value (string, `$b64`, `$file` with `fill`); `Tv::text`
  writes a text answer (`$b64` when not UTF-8).
- **Leaving the process**: always `exit::exit(code)`, never `std::process::exit` (clippy.toml
  refuses it). A temp file not yet renamed: `exit::register(Cleanup::RemoveFile(..))`,
  `unregister` after the rename. A child in its own process group: spawn it and register its
  clean-up while holding `exit::spawn_guard()` (proc::run does), take `exit::child_wait()`
  right after the spawn (util::run sets its `local $SIG` after the fork, so a child keeps an
  INT ignored at start) and register `Cleanup::KillGroup(pgid)`; TERM, INT and HUP then exit
  143 after TERM to the group and its leader (util::run's `$reap`), with no stdout flush. Another handler of Perl's (`wait`: INT 130,
  TERM 143): `exit::catch_signals([Some(143), Some(130), None])` for as long as it holds. A
  `Cleanup::Call` must be quick and must not panic: the clean-ups get 2 s together, and one that
  panics ends the process at once with the exit's code.
- **Children**: start them with `std::process::Command` (`process_group(0)` on unix), never
  with libc: the no-network gate refuses `fork`, `vfork`, `clone`, `clone3`, the `exec*`
  family, `posix_spawn`, `posix_spawnp`, `system` and `popen` (and `mmap`, `mprotect`,
  `ptrace`), whatever netgate.tsv says.
- **stderr**: `exit::err_line` (one line; nothing in hook mode).
- **Environment**: `seams::get("STORE_TEST_<NAME>")` for a seam, `seams::env(name)` for any
  other variable; never `std::env::var` or `var_os` (clippy.toml refuses them elsewhere).
- **New seams and tests/ JSON files are added once for all steps**: a new STORE_TEST_* seam changes
  tests/contract/env.json, its line in tests/vectors/json_roundtrip.jsonl and the pinned list in
  tools/lib/test_contract_env.py, and any new or changed `*.json` under tests/ changes a
  json_roundtrip line, so two steps doing either always conflict. A step asks for them; they are
  added for every step in one commit.
- **libc or a Windows import**: in the step's own file, with a `libc` row (file, name, reason)
  under that file's heading in `netgate.tsv`; never a socket, DNS, `syscall`, loader, fork,
  exec, spawn, `system`/`popen` or clone name (the gate refuses those whatever the file says;
  its NEVER_LIBC list). plat/unix.rs is not a shared wrapper file. A new file (a second test
  file, a file under plat/) needs a heading and, under src/, a `mod` line in a file another
  step owns: ask first.
- **Windows parts that need a pin first** stay `todo!()` until they are pinned (Windows runs
  wait for a Windows machine anyway). Every `todo!()` left on Windows, and what it blocks at the
  R0b Windows run (`rg -n 'todo!' src` lists them; tests/windows/WINDOWS-PC-RUNBOOK.md's R0b
  row names them as preconditions): none is left. The last one, `timefmt`'s
  `system_zone_only` (W-TIME), is pinned: a TZ value on Windows
  reads jiff's bundled copy of the time zone database (the `jiff` crate, `tzdb-bundle-always`,
  default features off, a `cfg(windows)` dependency; jiff-tzdb's tzdata 2026e), timefmt.rs's
  `tzdb` module; any other TZ (unset, empty, or a value `tzdb` cannot read as a zone name:
  `Not/AZone`, a path, `Pacific Standard Time`, `GMT0BST`) is the OS zone, W-TIME's
  "otherwise". So `stamp_spec` (36 lines) and `w_proc_1` (16), every line of which sets a
  `tz`, run on Windows (tools/native-test-check sends them, and its ident-start-time line sends
  a `proc_ident` line with tz Etc/GMT-3, one without, and one with tz Not/AZone, whose answer
  is the no-TZ one there and UTC's from the C library on unix). The Windows calls around `tzdb` run only on Windows (not yet: nothing has
  run there since the first native-test run); `tzdb` itself runs on unix in the `tzdb-host` check build
  (`cargo test --features tzdb-host`, tools/check native's tzdb-host leg), where the
  vectors and tests/timefmt.rs check it against Perl's util.pm (its documented differences
  from the C library, timefmt.rs's module text, are told apart there). The release `.exe`
  grows by the bundled database (the size gate, `../tools/native-build`: see "Size").
  `plat::fs::path` (W-ENC's byte-path form) is no longer one: on Windows a byte path is decoded
  as UTF-8 lossily (an invalid sequence U+FFFD, the same rule W-ENC gives argv and the
  environment, which `args::bytes_of` now reads through `plat::fs::os_text`) and each `/` is
  written `\`; std adds the `\\?\` prefix itself past MAX_PATH (W-PATH-6), and real paths come
  back in W-PATH-1's form (plat/fs.rs's module text). Its probe P-W3 is still not run; the R0b
  `native-test` step (tools/native-test-check) puts a non-ASCII folder and a path over
  300 characters through lock::with, mkdir_p and real_path on the PC.
  Not a `todo!()` in R0b, still to pin before R1's settings slice: W-PATH-4's profile folder from
  the OS, settings' account home (`GetUserProfileDirectoryW` is in `Win32_UI_Shell`,
  `SHGetKnownFolderPath` also needs `CoTaskMemFree` from `Win32_System_Com`, which the gate
  refuses); R0b's `home()` reads HOME when set and not empty, else USERPROFILE (`windows_home`, as the mod's windowsHome). Pinned since: the OS random source (W-FS-7,
  `sha::os_fill`: ProcessPrng, `Win32_Security_Cryptography`), and W-PATH-3's absolute rule
  (`plat::is_absolute`, `clean_with`, `is_inside`, `is_root`, `parent`; clean_path and
  real_path's walk use them), pure functions over `OsKind` that unix tests run under both rule
  sets.
  No `todo!()`, so `rg` does not list it, and the runbook's R0b row names its check as a
  precondition too: W-PROC-4's console half, plat/windows.rs. It ran once on Windows (r0b
  5bebe640): the `native-console` step passed 24 of 24 in both variants (18
  seam lines, seam-shutdown, seam-logoff and 4 os lines); that run is not R0b's
  Windows proof.
  SetConsoleCtrlHandler takes Ctrl-C as INT and Ctrl-Break, close and shutdown as TERM
  (`plat::console_event_signal`), and exit.rs's signal path gives platform.json's codes: 143
  for all three while util::run waits (`child_wait`), 130 and 143 in `wait` (`WAIT_CODES`) and
  anywhere else (an unflushed exit with 128 + n, Windows' stand-in for a death by the signal),
  0 in hook mode. A Ctrl-C ignored at start (inherited) stays ignored, also inside a catch: no
  API reads that flag, so it could not be put back. Hook mode also points stderr at NUL
  (SetStdHandle). A registration the system refuses gives one stderr line in command mode.
  Decided here, beyond the rule's three events: shutdown is TERM (the clean-ups run); logoff
  goes on to the next handler (the system sends it only to services, for any user's logoff,
  so a helper a service runs must not end on it). util::run's children start with
  CREATE_NEW_PROCESS_GROUP, as Perl's setpgrp: a console Ctrl-C (disabled in the new group)
  and a Ctrl-Break sent to the helper's group reach only the helper. A keyboard Ctrl-Break and
  the console closing still reach the child too, which can end first; so the handler marks the
  event before it reads the catch, and proc::run, before it drops util::run's catch, waits for
  a handler that has started (its clean-up budget and a margin) and, after a child that ended
  with STATUS_CONTROL_C_EXIT, up to 1 s for one to start (`plat::console_wait_more`, pure,
  unit-tested; `plat::await_console_event`). Left: a child that handles that event itself and
  exits with another code before the helper's handler starts gives the helper's own rule
  without the catch (Ctrl-Break and close: still 143; Ctrl-C: the child gets it only if it
  turned Ctrl-C back on). An event while util::run starts its child is held by exit.rs's spawn
  guard, which covers CreateProcess to AssignProcessToJobObject and the clean-up's
  registration (by reading; on unix tests/guard.rs
  `a_signal_as_util_run_starts_its_child_leaves_no_child` checks the same guard). Checked on
  macOS and Linux: the pure mapping (exit.rs `console_events_give_w_proc_4_codes`, plat
  `console_events_stand_for_int_and_term`, `console_wait_after_the_child`), tests/guard.rs
  `console_events_follow_w_proc_4`, and tools/native-console-check (X-native over the dev build
  on macOS, tools/native-linux over the musl build in its container) through the binary with
  the seam's `signal=CTRL_C|CTRL_BREAK|CTRL_CLOSE` (sent there as INT or TERM; hook mode with a
  planted stderr line) and a real TERM. Its os-run-child line sends that TERM only once
  util::run's child has written its id (`child=30;pid=...`), then fails when the child still
  runs 2 s after the helper's exit or shares the helper's process group. On Windows the seam
  first checks that the system holds the handler (removing it fails otherwise; to confirm at
  the PC), then runs it on a new thread, and tools/native-console-check sends a real
  Ctrl-Break to the helper's own group (the runbook's R0b row): os-run-child there fails when
  the child still runs or its own handler ran (the seam's `eventmark=`: the Ctrl-Break reached
  it, so it is not in a console group of its own; a run where the helper's job ends the child
  first can miss that). Not checked anywhere before RW: proc::run's wait for the helper's own
  handler after a child the event ended first (`plat::await_console_event`), which only a
  keyboard Ctrl-Break or the console closing reaches; keyboard Ctrl-C, Ctrl-Break and close
  (they reach a slow child too) stay with the runner's Windows signals, RW.

## Each step's check (R0b; what a lane runs before it hands in)

Every step: `tools/check native --linux` passes (the one command above; `--linux` is the Linux
half: tests/lock.rs's mixed-primitive check of W-LOCK-1, the `/proc` start time and musl's
libc hold only there). A step that registers a `__test` builtin adds it to testcmd.rs `PORTED`
and its vector file to tools/check `NATIVE_PORTED_VECTORS` (a unit test and
tools/lib/test_native_check.py fail until both say so). Its own check besides:

| Step | Check | What the step runs in R0b |
|---|---|---|
| 2 jsonc | json_roundtrip, jsonc_bytes vectors; the replay tool's typed-JSON check | `vectors-check --file json_roundtrip --file jsonc_bytes --all-ported` (T11-Q1 and T11-Q2 are settled as copy, so every line binds) |
| 3 sha | sha_vectors | `vectors-check --file sha_vectors --all-ported` |
| 4 args | both parsers against tests/contract/cli.json (every flag of every subcommand) and the usage-error exit 64 cases | unit tests or `tests/args.rs` that read cli.json; the exit 64 cases through the binary once a subcommand's `run` is set (until then main.rs answers `not yet ported`) |
| 5 timefmt, proc::ident | stamp_spec, w_proc_1; lstart against `ps` (macOS) and `/proc` (Linux) | `vectors-check --file stamp_spec --file w_proc_1 --all-ported` (both ran on Windows with the W-TIME pin: native-test PASS, 1,281 vector lines the same); `tests/timefmt.rs` for lstart against `ps` here and in a Linux container; W-TIME's Windows zone code (timefmt.rs `tzdb`) on unix: `cargo test --features tzdb-host` and the same two files over that build (tools/check native's tzdb-host leg). E-5 (the release's 0.1.11 ruling; W-PROC-2): when the walk starts at pid <= 1 and util::os is `msys` or `cygwin`, claude_pid anchors on CLAUDE_PID (read through seams::env), else stays degraded; the native helper's util::os is `MSWin32`, `darwin` or `linux` (`UTIL_OS`), never msys, so it stays degraded there (`walk_from`, `e5_anchor`; unit tests `e5_anchors_only_under_msys_and_cygwin`, `walk_from_finds_the_nearest_claude`). W-PROC-2's walk on canned process tables: `__test w_proc_2` runs `walk_from` with a table in place of the snapshot (tests/vectors/w_proc_2.jsonl, 19 lines: the P-W6 chains 1, 2 and 3 parents up, a versions path in either separator, a reused pid created after its child, an unreadable creation time, an MSYS program with no parent in the table, the 12-process limit, and E-5 on both sides of its OS test, `util_os` standing in for util::os), `--all-ported` in X-native. |
| 6 lock | the portable lock scenarios, Perl against native, mixed | The scenarios drive `save-copy`, `log --json`, `claim`, `checkpoint` and `wait`, which no R0b step ports (`run` is None for all 34), so they wait for the slice that ports save-copy (R1). Until then: a `__test lock_with` builtin in lock.rs (one line: `{"path", "sid", "hold_ms", "wait_ms"}`; answer `{"acquired_after_ms", "stale": [reasons]}` or `{"error": "lock-timeout"}`) and `tests/lock.rs`, which runs 2 and 8 callers at once, native only and mixed with Perl holders (`perl -I plugin/helper/lib -e '... lock::with(...)'`), a killed holder's takeover (`stale` holds `dead`), and a corrupt record, on macOS and in a Linux container; W-LOCK-4 (b) and rule (c)'s wait half (ROOT 28: R0b's Windows run checks rule (c) through `__test lock_with`): a line's `"os": "windows"` applies the Windows record rules on any OS, and the unit test `lock::tests::w_lock_4_record_rules` plus `tests/lock.rs` `w_lock_4_windows_rules_wait_on_a_foreign_record` hold platform.json's fixture (no impl, no start time, an ended pid, a fresh ts) to lock-timeout with no stale under Windows rules and to stale `dead` under unix rules |
| 7 proc::run | the non-hook 143 and the `wait` 130/143 cases | Those cases also drive unported subcommands. Until then: a `__test proc_run` builtin in proc/run.rs (one line: util::run's argv and options; answer `{exit, out, timed_out, started}`, `ms` left out) and `tests/proc_run.rs`: the same inputs through Perl's `util::run` (`perl -e`) give the same answers (PATH search, exit 126 and 127, -1 on a timeout, the output cap), and TERM, INT and HUP to `store __test proc_run` running `sleep 30` exit 143 with the sleeper's group gone. W-PROC-4's cwd rule (Windows: every child gets `NoDefaultCurrentDirectoryInExePath=1`) is unit-tested as a pure function on every OS (`windows_children_skip_the_current_folder`) and, through the binary, by tools/native-test-check's `run-cwd-exe` (unix: a planted file in the cwd does not run and the variable is left as given; Windows, not run yet: a `.cmd` calling a bare name gets the PATH copy, not the cwd's, and a control without the variable shows cmd.exe would have run the planted one). W-PROC-4's executable clause: `proc::run::exec_rule`, a pure function over `OsKind` with the file system as a function (`exec_rule_reads_the_path_as_given`), and `__test w_proc_4` (tests/vectors/w_proc_4.jsonl, 32 lines, `--all-ported` in X-native and the kit's native-test step): each line's files are made for real under a temp folder that stands for its root, and under the host's rules the start the clause picks runs through `run` (the stubs print which file ran; on Windows a `.exe` or `.com` stub is a copy of the helper, which answers `{"self": true}` with its own path); lines of the other OS get the clause's answer over the same files, as nothing of theirs can start here. Unix: 32 of 32 on macOS; a unix bare name keeps today's split (checked as `<cwd>/<name>`, started by execvp's PATH search: `Runs::PathSearch`, `exec_rule_keeps_the_unix_bare_name_split`; platform.json leaves narrowing it open), and a `..` part in a line's paths is an error line (`w_proc_4_refuses_climbing_out`). The Windows start (std's Command, as recalled, starts `<program>.exe` for a program named with a folder that does not end in `.exe` when that file is there, so the file checked would not be the file started): a batch file named with a folder starts by its own name through GetSystemDirectoryW's cmd.exe with a port of std's batch command line (`bat_command_tail`, `the_batch_line_quotes_as_std`; a CR, LF or NUL argument fails the start, 127; a `%` in the script's own path is protected as std protects one in an argument, where std passes the path as it is and cmd.exe would expand a `%NAME%` folder name), checked against std's own start on Windows by tools/native-test-check's `run-batch-args`, and the path's `%` by its `run-batch-percent`; any other such program (a `.com`, or a name with no extension: `std_appends_exe`, which reads only `/` and `\` as folders, as std's is_file_name) starts by its own name whatever lies beside it: `sys::spawn_own` calls CreateProcessW with the program as lpApplicationName, std's command line (`std_command_line`, `the_command_line_quotes_as_std`) and the environment block std builds for a child with `env` entries (`env_block`, `the_env_block_merges_as_std`, which fakes the whole environment; production reads it through `seams::whole_env_for_child`, the one reader), suspended, in a group of its own, with only the three standard handles inherited (PROC_THREAD_ATTRIBUTE_HANDLE_LIST), and `Kid::Own` runs it through the same job, timeout and wait as std's children; its pipes are std::io::pipe's (synchronous CreatePipe handles), whose parent ends stay `PipeReader` and `PipeWriter` (`sys::Stdout`, `sys::Stdin`), never ChildStdout or ChildStdin, which std reads and writes with ReadFileEx and WriteFileEx and documents as needing an overlapped handle; both start paths take one lock (`STARTS`), so no std start on another thread inherits the own start's inheritable handle copies. tools/native-test-check's `run-own-start-args` compares a `.com` copy of the helper under the own start with an `.exe` copy under std's start: the file that runs, every hard word of argv (std's quoting rules, non-ASCII), and the whole environment, entry for entry and in order, with a case variant of a parent name set and another unset (`__test plat_fs` exe, argv, env). So `win-cmd-exe-beside` runs the `.cmd` on Windows and `win-com-exe-beside` the `.com` (no `pending` mark; before the own start it was refused, 127). Not run on Windows yet: the first Windows vectors-check run covers both. `which` still tries PATHEXT (a proposal the clause does not take; no caller of the clause uses it) |
| 8 rx, secrets | 63 span goldens with zero diffs, then secret_corpus | a `__test regex_spans` builtin in rx.rs and `vectors-check --regex-spans --all-ported` (0 differ); then `vectors-check --file secret_corpus --file bd2_pins --all-ported` |
| 9 plat | w_path_1, w_fs_5; Windows on the PC | Unix half done: `vectors-check --file w_path_1 --file w_fs_5 --all-ported` (w_path_1.jsonl has 21 lines, the three probe-* lines among them, so the native-test step's vectors count on the PC grows with it) (both builtins are pure functions with the OS's rules as input, so the Windows lines run on every OS; `msys-drive` has no pending mark: MSYS's `/c/x` stays as given and W-PATH-2 never reads it, so the file has 0 pending), `plat::fs` home, clean_path and real_path against util.pm (`home_clean_real_match_perl`), `plugin_root` in W-PATH-1's form (`plat::out_path`); both Windows targets build and pass clippy. W-PATH-3's absolute, root and inside-root checks are pure functions over `OsKind` (`plat::tests::w_path_3_*`, `plat::fs::tests::w_path_3_real_walk`), and clean_path uses them on Windows. W-PATH-2's resolve: `plat::resolve` (`w_path_3_resolve`) refuses, under Windows rules, a rooted path with no drive (`\x`, `/x`, the MSYS `/c/x`), a drive-relative one (`C:x`) and a relative one against a cwd that is not absolute, and never joins a drive-form path to the cwd; clean_path uses it, so on Windows it answers None for those (unix unchanged: `clean_with`, util::clean_path's fold; `clean_with` itself stays the fold, so `w_path_3_clean` still pins `cw("/x", "C:/base", w) == "C:/base/x"`). tests/vectors/w_path_3.jsonl (75 lines: the probe spellings, resolve-drive-root-not-cwd-joined, inside-drive-root-in-work-tree and the 4 inside-sweep-* lines for the sweep's temp scope under a drive-spelled TMPDIR (archive commit 6570c4a3); its eight `root_check` lines are in tests/vectors/w_root_check.jsonl, slice A's) runs through `__test w_path_3` (`plat::resolve`, `plat::same_path`, `is_absolute`, `is_inside`): 75 of 75 on macOS with `--all-ported` (71 of 71 at r0b-n1 7257e0a5, before the inside-sweep-* lines); pure, so the Windows lines run on every OS. The same rule also binds clean_path's callers in the root guard: a drive-form root is absolute and is never joined to the base, and a root that W-PATH-2 cannot read makes the root check refuse, never pass (platform.json W-PATH-3). That refusal is tested by tests/vectors/w_root_check.jsonl in slice A (R1), with core's roots, not in this step. `plat::fs::path` on Windows is built (W-ENC's byte-path form) and `plat::fs::dev_ino` gives H-5's key there (the volume serial and FILE_ID_INFO's id: Cygwin's numbers on NTFS [I], an `x` id on ReFS); both, and the lock, process and vector checks, are what the kit's native-test step checks on the PC through tools/native-test-check (steps.json `native-test`; X-native runs it over the dev build with `--no-vectors`, and tools/native-linux in the Linux containers). It ran once on Windows (r0b 5bebe640): no-git-bash 22 pass, 0 fail, 1 not run (dev-ino-perl, no Perl there, allowed), git-bash 23 pass, 0 fail, with the vectors left out of stamp_spec and w_proc_1 (W-TIME); that run is not R0b's Windows proof. Left for a Windows run: W-PATH-2's other input forms (MSYS's `/c/x` is never read: a settled choice); the stamp_spec and w_proc_1 files and a `proc_ident` line with a `tz` (W-TIME, pinned since), which tools/native-test-check now sends on Windows too |

`tests/vectors/w_enc.jsonl` (twin process): the Windows command-line split (MSVC 2008-and-later rules, which Rust's std args_os follows) needs a Windows process runner, R0b's to write. Under H2, argv[0] is the extensionless command as written, so nothing may derive the program's own path or the plugin root from argv[0]; use std::env::current_exe. `__test w_enc` is an unknown builtin (exit 64), and tools/vectors-check skips the file (it runs only twin `yes` rows), as tests/vectors/README.md says.

`lock_with`, `proc_run` and `regex_spans` are in testcmd.rs's `STEP_BUILTINS`, so they answer
`not yet ported` until their step registers them; their line formats are the step's to settle
and write into its module's header.

## Slice A's shared base (R1)

The Perl functions of the core layer that slice A's commands reach (`function:line` in
plugin/helper), and where each is here. Made from a static call graph of the 11 commands, then
checked against the subs a traced run of each command called: the trace found nothing the graph
lacks but lib/idrange.pm's two pattern makers, which run as that file loads. Every function is in,
with its comparison against Perl, or its row says why it is not needed.

| Perl file | Functions | Here |
|---|---|---|
| `lib/util.pm` | _hires:14 | not needed (std has sub-second time) |
| `lib/util.pm` | test_mode:20 | `seams` |
| `lib/util.pm` | os:25, _drive_posix:214, _win_to_posix:237 | not needed (MSYS and Cygwin perl only) |
| `lib/util.pm` | now:40, clock_ms:49, sleep_ms:51, _offset:56, iso:64, iso_ms:73, _days_from_civil:103, timegm:114, parse_iso:120 | `timefmt` |
| `lib/util.pm` | home:140, expand_tilde:142, dirname:162, basename:169, clean_path:296, real_path:314, mkdir_p:330, read_file:346 | `plat::fs` |
| `lib/util.pm` | abbrev:151, root_form:185, posix_form:202, write_atomic:432, list_dir:543, trace:672 | `corelib::util` |
| `lib/util.pm` | read_tail:364 | not needed yet (transcript::version alone calls it, below) |
| `lib/util.pm` | _bytes:378, to_bytes:387, text:394, fsb:402 | `corelib::util` (`text`; the others are `PStr::b`) |
| `lib/util.pm` | _write_all:404, write_excl:416, append:447 | `lock` |
| `lib/util.pm` | which:569, run:583 | `proc::run` |
| `lib/testgate.pm` | root:29, marked:40, on:49, ignored:57, note_ignored:65 | `seams` |
| `lib/args.pm` | parse:8, need:36, valid_sid:79, no_sid:88, unsubstituted:96, reserved_sid:105 | `args` |
| `lib/args.pm` | main:43, out:77, init_sid:63 | `args` (a body ends early with a `Stop`: a die text, or a call for Perl) |
| `lib/ctx.pm` | init:12, root:28, brand:29, version:30, launcher:35, store_word:40, store_cmd:51, asset_path:60, user_config:63 | `corelib::ctx` (a `Ctx` the callers pass on) |
| `lib/spec.pm` | load:13, get:24, has:31, re:34, list:45 | `corelib::spec` |
| `lib/spec.pm` | secret_rules:53 | `secrets::rules_from_spec` |
| `lib/git.pm` | available:13, cmd:30, check_ignore:42, check_ignore_forms:60, where:83 | `corelib::git` (`where` is `where_is`; `cmd` is `Git::call`) |
| `lib/roots.pm` | _worktree_of:25, _time_left:36, _ignored:76, check_path:96, check:163 | `corelib::roots` (`Roots`: one per command, it keeps the answers) |
| `lib/paths.pm` | for:29, default_root:68, state_default:80, from_default:95, named:107, legacy:120, _moved:134 | `corelib::paths` (`for` is `for_settings`) |
| `lib/settings.pm` | config_dir:284, consent_dir:305, config_dir_other:313, config_dir_foreign:328, same_settings_file:340, inline_key:378, load_source:407, _marketplace_of:438, _install_of_data:476, _settings_file_options:492, options_key:501, options_source:514 | `corelib::settings_source` |
| `lib/settings.pm` | account_home:304 | `plat::fs::account_home` |
| `lib/settings.pm` | switch_read:221, switch_form:238, _unset:258, _coerce:267, resolve:571, _decimal:752, flags_from:1411 | `corelib::settings_read` |
| `lib/settings.pm` | ticket_re:790, ticket:798, secret_extra:827, glob_linear:861, glob_re:868, list:899, wildcard_prop:1008, pattern_ok:1009, prod:1017, protected:1081, _branch_glob_ok:1099 | `corelib::settings_rules` (`ticket` takes userre::capture as a function, which `corelib::bucket` passes) |
| `lib/settings.pm` | trim:908 | `corelib::util` |
| `lib/settings.pm` | _current:774 | not needed (each function takes the value it reads) |
| `lib/identity.pm` | _is_claude:20, _proc_stat:35, _btime:43, _read_start:189, start_time:218, lstart_epoch:356 | `proc::ident` |
| `lib/identity.pm` | _proc:52 | `proc::ident` (Linux, for STORE_TEST_PROC_ROOT) |
| `lib/identity.pm` | cyg:58, win_probe:80, _win_msys:92, win_alt_start:103, _stand_in:121, _winpid_to_pid:128, _ps_w:160, _claude_start:524 | not needed (MSYS and Cygwin perl only) |
| `lib/identity.pm` | liveness:73 | `proc::ident` (inside `alive`) |
| `lib/identity.pm` | _fake_proc:368, _parent_and_comm:377, _exe:394, _never_claude:407, _by_exe:422, _walk:450, claude_pid:493, alive_verified:589 | `proc::ident` (`claude_pid` takes rc::sid_dir as an argument; a hook's launcher parent waits for the hook) |
| `lib/log.pm` | row:13, append:35 | `corelib::log` |
| `lib/rc.pm` | init:11, sid:38, settings:46, val:47, root:49, watch:50, sid_dir:51, root_ok:52, root_reason:53, read_roots:62, claude:79, cc_version:115, _cc:118, _ver_ok:134, exec_version:149, stream_path:156, envelope:169, emit:178, once:192, preamble:214 | `corelib::rc` (a `RunCtx` the callers pass on; `settings` and `val` are its field `settings`) |
| `lib/bucket.pm` | _pin_bucket:17, _pin_of:42, slug:52, resolve:61 | `corelib::bucket` |
| `lib/nonce.pm` | valid:20 | `corelib::nonce` |
| `lib/notice.pm` | _fallback_text:17, valid_id:22, spec:27, fill:35, marker:37, claim:42 | `corelib::notice` (`text` is the text of `spec`; the id, the version and `shown` wait for status) |
| `lib/queue.pm` | caps_path:153, _caps_key:155, caps_get:163, caps_put:177, add_supported:190, add:205 | `corelib::queue` (caps_put for an `add` verdict alone: `commands` comes from `lane`, which the listing slices port) |
| `lib/secrets.pm` | _extra:98, rules:104, _user_spans:120, scan:149, redact:196 | `secrets` (the shipped rules) and `corelib::user_secrets` (the user's, and `RunCtx::scan` and `redact` over both); scan's `lines` waits for publish |
| `lib/userre.pm` | limits:128, _budget:136, _limit:139, _pool:160, _note:162, _dir:186, _names:187, _name:197, _records:198, _slow:214, _record:220, _child:262, run:372, capture:457 | `corelib::userre` (rc::sid_dir and the `regex_timeout` row come from its `Session` trait) |
| `lib/userre.pm` | _hires:91, _now:96, _watch:107, _write_all:170, _arm:181, _detach:235 | not needed (the forked child's: a worker thread runs the patterns) |

### The small commands

`claim`, `dispatch`, `handoff-state`, `handoff-turn`, `ident` and `prev-copy` (`corelib::cmd`), whole, with
what only they reach. native/tests/cmd_small.rs runs each through the binary and through main.pl over the
same files: the exit code, stdout, stderr and every file left.

| Perl file | Functions | Here |
|---|---|---|
| `lib/nonce.pm` | valid:20 | `corelib::nonce` |
| `lib/dispatch.pm` | path:20, record:23, valid_model:55, write:61 | `corelib::dispatch` |
| `lib/handoff_turn.pm` | valid_ht:26, dir:27, _f:28, _read_line:30, open_ht:38, record:47, stage_of:85, published_of:86, close_ht:101, supersede:111, finish_command:124, published_ok:148, state:179 | `corelib::handoff_turn` (`record` is `has_record`: these commands ask only whether there is one) |
| `lib/resumeblock.pm` | claim:135 | `corelib::resumeblock` |
| `lib/copies.pm` | session_copies:453, prev_copy:572 | `corelib::copies` |
| `lib/frontmatter.pm` | read:37 | `corelib::frontmatter` (the keys; not the text after them) |
| `lib/restart.pm` | is_sid:134, is_ver:136, is_short:141, is_ms:142, now_ms:153, carry_path:192, result_path:197, _json_file:201, read_c:688, write_c:690, respawn_result:1055, failed_bg:1093, report_failed:1121 | `corelib::restart` (`failed_bg` without the notes reported before, which `status` asks for) |

Accepted difference: where a file of the plugin's own is damaged (a respawn result whose `rc` is no
number), Perl also prints a warning of its own on stderr; the native helper prints none.

### What the base settles

For the commands built on these functions:

- **A user's pattern has three answers** (`settings_rules::Pat`): it compiles, Perl refuses it
  (`Invalid`, Perl's note), or it is left to Perl (`Unsupported`). A user's pattern is compiled by
  `rx::Rx::user` alone, which runs only what is on an explicit list (`src/rx/listed.rs`). There a match
  is a run of plain ASCII characters and those characters alone decide it, so no Unicode table, no
  reading of bytes as characters and no rewriting by an engine has a part in it; the linear engine
  runs it on the string's own bytes. On the list: printable ASCII, tab, newline and return as they are
  or escaped (`\t \n \r`, a backslash before punctuation or a blank, `\x01` to `\x7F`); classes of these
  and of ranges between them; `* + ? {n} {n,} {n,m}` right after one such literal or class; `(..)`,
  `(?:..)` and `|`; `^`, `\A` and `\z`. Left to Perl is all else: `\d \w \s` and their opposites, `\b`, `.`,
  `[^..]`, `$`, `(?i)` and every other modifier, lazy and possessive counts, a count after a group, a
  letter beyond ASCII, lookarounds, named groups, backreferences; a pattern that can match nothing
  (`a*`, `^`), whose endless loop in Perl takes time from the rules after it; and one whose counts
  written out, times one more than the groups that are read, pass 10,000. `Unsupported` is never
  written as Perl's note and never counts as "no match": `settings_read::Resolved::unsupported`, and
  the `unsupported` list of `secret_extra`, `prod` and `protected`, name the entries. A command that
  meets one hands the call to Perl (below); while a HARD entry of secret_extra_rules is in the
  list, no text may be called free of secrets. A pattern Perl itself refuses but words differently
  can land there too (an unknown `\p{..}` name): then Perl answers it.
- **A pattern of the spec** is compiled by `rx::Rx::of_spec`. The shipped ones are a closed set
  (`src/rx/shipped.rs`: the sha256 of each, the plugin's name in a marker apart; a unit test holds the
  list to the spec and to the span goldens, which compare each with Perl) and run by the whole
  translation. Any other one, in a damaged or changed spec, is read as a user's: on the list, refused
  as Perl refuses it, or Perl's. It is never a rule less.
- **A call that belongs to Perl** (`corelib::rc::NeedsPerl`, `corelib::handover`). `RunCtx::init`
  answers it when a pattern of ticket_pattern, secret_extra_rules, prod_patterns or
  protected_branches is unsupported, or one of the spec's that the command matches with: its
  prod_classes, for `handoff-state` its sentinel_re, for `log` and `queue-add` its secret rules and deny
  names. It has
  read the settings and the spec by then, nothing else: no stdin, no file written, nothing printed.
  `args::main` then runs the launcher in the helper's place with STORE_HELPER=perl added, so the
  Perl helper gets the same arguments, environment and stdin and its exit code is the call's
  (STORE_PLUGIN_ROOT, which the launcher sets for the native helper alone, is taken out: Perl never
  reads it, and its children do not see it on the Perl route). No
  loop: that value never routes here, and a call that has it already is refused. In test mode the
  helper says in the file STORE_TEST_ANSWER_OUT names who answers, `native` at its start and
  `to perl` before a hand-over; the case runner's modes count a native call only by that. The variable
  leaves the environment at the start, so no child of a call can write there. With no perl, or no
  launcher to run, the answer is the launcher's `REFUSED: helper-runtime`, exit 3. On Windows the
  launcher is a child (the `sh` on PATH, every argument quoted); that half compiles and has not run:
  RW must run it before Windows is routed.
- **The user's secret rules** (`corelib::user_secrets`) withhold when they give no answer: a HARD rule
  that was stopped, not reached or cannot match the text makes the hit `regex-timeout` of class
  HARD, and `redact` replaces the whole text. The answers of one run are kept by the text's
  characters, as Perl keeps them: a text scanned as bytes and then as characters is scanned once.
- **A damaged spec's secret rules** (`secrets::rules_from_spec`): a rule holds whatever its `id` is, and
  the id is written as it came. One difference from Perl: a HARD rule with no `id` (or null) holds too,
  named `no-id`, where Perl leaves it out and lets the text pass. As text, an id that is a list or an
  object is an address in Perl, whose length can decide whether a draft fits: a `queue-add` with such a
  rule in the spec is a call that belongs to Perl, and with no perl it is refused, never sent
  (`secrets::has_nameless_rule`). `log` writes the id itself, so it needs no Perl.
- **The consent folder** is the account's home by the user database, never HOME
  (`plat::fs::account_home`, getpwuid_r). The Linux builds are musl, which reads /etc/passwd and nscd
  but not the other name services a glibc perl asks (LDAP, sssd without nscd): there the native
  helper finds no account home and the consent keys take their safe values, where Perl would read the
  file. On Windows there is none until RW pins a source, with the same effect.
- **PF-8** is in `settings_read::flags_from` alone: a flag that starts with `${` is no flag. The
  environment and the settings file keep Perl's narrower `${user_config.`.
- Two flags that name one key (`--root`, `--handoff-root`): the last one wins. Perl takes either, by
  its hash order.
- `ctx`: the plugin's name comes from its manifest, else it is `plugin`. Perl's step between the two
  (STORE_LAUNCHER in the environment) is dead: no launcher sets it.
- The patterns are matched by Perl 5.34's rules everywhere (`rx`), while a Perl helper has its own
  perl's: 5.38 and later answer a few of them otherwise.

Vectors: `w_root_check` is a builtin (`corelib::testroots`); roots_guard's `forms` and `check` lines
and settings_prod's `prod` lines run in `cargo test` (testroots.rs), as those files also hold lines of
later slices. No slice A command reaches what the rest of five files checks, so they moved
(tests/vectors/README.md, "Which round answers each file"): `detect_tsv` (detect::summary),
`repo_check` and `assemble_goldens` to slice C, settings_prod's `prod_class` and `handoff_turn_api`
(what begin and publish call) to slice D.

**bucket copies Perl's double encoding.** A ticket or a predecessor's session id that is a character
string, joined to a root or repository name that is not ASCII, gives a path encoded twice
(bucket.pm:78). Both helpers must find the same folder, and a fix would move existing handoffs: it is
a change of the Perl helper with a migration, not of this port.

In the graph, but never in a slice A call: `transcript::version` and `util::read_tail` (rc::_cc
asks for them only after rc::note_transcript, which hooks call), and the `mod` source of
rc::cc_version (rc::note_dispatch, hooks too).

**Accepted differences from Perl in this base.** Each module's header has the detail:

- **The user's patterns** (`corelib::userre`). Perl kills a forked child at the time limit; the
  native helper abandons a worker thread there and gives the same answer (stopped, and why). A
  pattern Perl stops and the native helper answers in time is accepted: they all run in
  linear time here. At most 8 pattern threads live at once; past that a pattern is stopped as
  `error`, Perl's answer when it cannot fork.
- **Patterns left to Perl** (`rx::RxErr::Unsupported`, `userre::Pattern::Unsupported`,
  `userre::Capture::Unsupported`): all that is not on the list above. They are an answer of their
  own, never "invalid" and never "no match": the call is handed to Perl before it starts
  (`corelib::handover`), and with no perl it is refused. A pattern Perl refuses gets it too when
  something that is not on the list comes before the error: Perl then refuses it.
- **A repeated group of a shipped pattern runs past 65,535 passes** here, where Perl stops the loop
  and goes on from there, so on so long a run the two can end a match at different places, and with a
  `|` after the loop find another one. The shipped rules this can reach are `pem` (matched by hand with
  Perl's limit) and `cookie` (a header of more than 65,535 pairs). A user's pattern with a repeated
  group is Perl's.
- **The dialect is Perl 5.34's** on every machine; Perl 5.38 and later answer a few patterns
  otherwise.
- **A script found through an empty PATH part** (Linux, a bare `queue_cmd` such as `q` with
  `PATH=:/usr/bin`) reads `./q` as its `$0`, where glibc's search, and so Perl's child, gives `q`: only an
  execve of our own could start the bare name, which the no-network gate refuses.
- **An executable's path on macOS** (`proc::ident::exe`) is read with proc_pidpath, not lsof: no
  child process, and no time limit that a busy machine can pass.
- **A process's start time on macOS** (`proc::ident::start_time`) comes from sysctl, not `ps`. So
  `ident`, `dispatch` and a lock's owner record have it also where Perl finds no `ps` on PATH (or
  `ps` runs past its limit) and writes null. A record with null and one with the time never make
  each other's running process look ended: with no recorded time the pid alone decides, and a time
  the reader cannot check counts as the same (`identity::alive`; tests/lock.rs,
  `a_start_time_one_helper_cannot_read_leaves_the_holder_live`). What acts on a process asks
  `alive_verified`, which takes neither as proof.

- **`/i` and characters that fold to several letters** (`rx.rs`, Known gaps): a word spelled with a ligature or
  `ß` (U+FB00 to U+FB06, U+00DF, U+1E9E) is found as in Perl when its letters stand side by side in the pattern;
  not when a group, an escape or a class of one letter parts them, or in a backreference, and not with the other
  such characters (`ẗ`, `ŉ`, Greek with iota), which Perl finds in some patterns and not in others. Hence:
- **An approval that rests on a text with such a character asks again** (all 103 of Unicode 13 but for `ß`, which
  is matched as in Perl), where Perl may let it stand. One in any line of the Approvals section of a summary, a
  handoff or a draft, or in an approval's own line elsewhere in a summary, makes every approval there ask; one in the
  question or the answer, or in any answer after it (for a push or a merge), that approval; one in a refused call, all
  that it does not cover (`skills/approvals/mod.rs`, "A section that is not read"). Each that would stand is listed as unchecked with that
  reason, never carried and never in `push_to`. What fails, is refused, a gate or used is told as ever: a line of a
  draft whose quote fails moves or blocks, unless the user's own answer is what is not read. In `risk`, a command about production with one counts as a write, and a file
  whose name begins with `env` and holds one is withheld.
- **A search has a limit** (`rx.rs`, `rx/memo.rs`): one that goes on for some 100 million steps, over all its starts
  and, for a global one, all its matches, ends without an answer, where Perl goes on. The approvals and `risk`
  then ask, `lint`, `publish` and the export end with an error, a secret scan ends the call (exit 70), as for a
  pattern that cannot run, and the GSD state is `unread`, which `begin`, `measure`, `measure --facts`, the checkpoint
  and the block after a compaction say as "not measured (a pattern gave up)".
- **A process whose recorded start is the same clock reading in another time zone** (whole quarters of an
  hour apart, and 26 hours at most where both texts read as dates; `proc::ident::may_be_same_start`) may
  still be the recorded one. Where a text has names in another language that do not read as a date
  (`di. okt.`), the clock alone decides, without that limit; three-letter names (`tis okt`) read as a wrong
  month, so such a process counts as ended after a change of zone, as in Perl. For one that may be the same: its
  session is not finished, closed or migrated, and heal-check calls its owner unverified. Perl compares
  the text, and takes it for ended when the machine's time zone changed since. A signal still needs the
  recorded text itself (`alive_verified`).
- **On Windows a record without `"impl":"native-win"`** may hold an MSYS pid (Git Bash's Perl wrote it):
  what Windows says of that number never makes its process ended (`sessions::placed`, for the finish of
  stashes, `close_gone`, the daily prunes of records and of load records, heal-check's owner and
  `inventory`). This helper's own records say it: a session's live record, a load record, a job's owner.
  Two places hold no such word, so nothing there shows a process gone on Windows: the entries of `auto`
  (whose pid the mod passes on; a session whose process died in the middle of a turn waits for the person)
  and the launcher's `sid` file. A pid on `wait`'s command line is taken for a Windows one. Not run on
  Windows yet.

**The approvals, `publish` and heal-check.** Accepted differences; where one side asks more often, it is this
one, but for heal-check's:

- An approval whose check wanted an answer git did not give (over its 2 seconds, killed) is unchecked in
  `publish`, stays context only in a plugin's turn, and is listed as `unchecked, re-ask` by
  `measure <handoff>`; the others are not touched. Perl reads such an answer as "nothing there". Words that
  stand in no message fail all the same, a gate that is seen without git stays a gate, and a used approval is
  not offered again.
- `publish` puts no standing approval back while the calls the session was refused could not all be read.
- A used approval whose line holds a character that folds to several letters is spent even where it says
  standing (`approvals/past.rs`): a later handoff asks again.
- A ledger line that could not be scanned for secrets is never written: `publish` ends with the scan's error.
- A draft that gives the id of a spent approval (used, denied or ended) to another one, where publish still saves,
  files no `ledger.md` the stage does not have. Perl's lint makes that entry of publish's list by asking for it
  (lint.pm, the free id), so 0.1.29 files an empty
  `evidence/<stem>/ledger.md` with a MANIFEST.tsv row and prints a warning
  (`tests/cmd_ledger.rs` `a_ledger_file_that_is_not_there` holds both answers).
- Perl's own warnings are not on stderr, as for `log`; exit, stdout and files are the same. Seen: two
  `uninitialized` ones where a mark of the previous handoff names its successor in lower case
  (`Superseded: U-1 by u-2`) and the draft leaves it out or corrects it; a handoff whose date has the month 13, or a
  digit of another script in a field that is counted; a stage's `ledger.md` or `inflight.md` that cannot be read.
- `begin` and `publish` with a spec that does not read or is not of the shipped one's shape (corelib/spec.rs
  `as_shipped`: a value of another type, a key more or less), or with a stage whose settings.json holds what no
  `begin` writes (skills/stage.rs `as_begun`; also one that another `begin` bound the turn to first), are Perl's
  whole calls. Without a perl they end `REFUSED: helper-runtime`.
- Not a difference, as Perl does the same: a 0.1.29 draft published by 0.1.28, and a 0.1.28 stage whose previous
  handoff is gone, are saved without the lines they leave out; and a second `begin` of a turn whose first one has not
  written its settings.json yet gets a stage of its own.
- The refused calls of a session's agents count when its main transcript cannot be read. Perl looks no
  further there, and may list an approval as checked that was refused.
- A stage whose `settings` are no object ends `evidence` and `stamp` with Perl's text, but without its
  ` at <file> line N.`.
- `publish` asks git for the branch once before the first file is written, so that a ticket pattern only Perl
  takes hands the call over in time.
- A recipe file named `.md`, or with a newline in its name: Perl warns of an undefined item and leaves it
  empty in MANIFEST.tsv; here the item is the name without its ending, and there is no warning.
- heal-check: a recorded command with half of a surrogate pair holds U+FFFD in the job's record on both
  sides. This helper reads it from the transcript as U+FFFD too, so V1 passes; Perl keeps the half there, V1
  fails, and the job is not started again.

**The settings and housekeeping commands** (`settings`, `restart`, `auto`, `queue check`, `migrate`,
`handoff`). Accepted differences:

- `settings set` and `reset`: a string of more than 65,534 characters in settings.json ends Perl's call with
  `scan: string at N`, exit 70 (its regex engine's recursion limit). Here the file is read and written like
  any other, with the same read-back, backup and compare.
- `settings set` with a pattern only Perl can judge is handed over after the root checks: git runs for both.
- `auto`: a `pid`, `start` or `token` that is a list or an object is no text here, where Perl keeps its address.
  An `import` of a shape Perl dies on ends the call as there (exit 70, nothing written), in other words.
- `restart claim`: a time that is a list or an object proves nothing here; Perl counts with its address. Of
  several slots whose `seq` is one, the restart gate refuses for what any of them lists.
- `restart respawn-cancel` and `migrate` read a start time without `ps`, so they have one where Perl, with no
  `ps`, has none: the TERM goes only to a process whose start, just read, is the recorded text.
- `handoff read`: the name of a file that is not there is printed as it was given; Perl prints its
  characters as Latin-1 where it can.
- relaunch_allow with one pattern twice, stopped by the time limit: one row, of the first place.
- `prune`: of a draft's evidence row nested deeper than 512 levels, which Perl reads, every string counts as a
  copy that stays, and a draft with such settings counts as young. Perl also warns on stderr there
  (`Deep recursion on subroutine "skills::util::_jval"`).
- `migrate`: large files are compared where Perl has no program for their sums and says `differs`; a copy
  gets its times before its mode.

**`smoke`** (`corelib::cmd::smoke`, compared with cmd/smoke.pl by `tests/cmd_smoke.rs`):

- A shipped baseline (assets/canary-baseline.json) that Perl warns about or dies on (no
  `cc_version`, a `c9` part of another shape, a `start_re` that does not compile) or whose pattern
  only Perl takes is a call that belongs to Perl, like a user's pattern above: found before the root
  checks ask git, a child starts or anything is written. With no perl it is refused, never passed.
- The children, and git (with macOS's `xcode-select` probe) in every command, get the environment of
  the Perl route (`proc::run::perl_route_env`): without the six variables the launcher takes out before
  it starts perl (PERL5OPT, PERL5LIB, ...), with its PERL_BADLANG=0, and without STORE_PLUGIN_ROOT,
  which the launcher sets for this helper alone and no child needs (a caller's own STORE_PLUGIN_ROOT,
  which Perl's children would see, cannot be told from it). queue_cmd's child alone keeps the whole
  environment (tests/contract/env.json), with the caller's own PERL5LIB and PERLLIB.
- The baseline is read twice: before the root checks to see whose call it is, and after them, where
  Perl reads it, to be judged. Accepted: when a baseline only Perl takes appears between the two, the
  call handed over asks git a second time (two sets of `git` steps in a STORE_TEST_TRACE).
- Accepted: a `start_re` that runs into an engine's own limit ends the call (exit 70), where Perl
  has none. On Windows the declarations Claude Code writes have no known place, so C9 needs --types.
- Copied: `--claude` with a `..` after a link that is no link itself is folded as text before it is
  read (util::real_path), so it can name another file than the one checked; `--version` runs with
  `--skip-cli` too; the version a binary prints is written to the row as it is.

**queue-add and notice** (`corelib::cmd`, tests/cmd_queue.rs: the same calls through this binary and
through helper/main.pl on a staged plugin copy, every file compared after each call). Kept as Perl has
them:

- The ledger (`queue-adds.jsonl`) is read, then the program asked, then a row appended: only the append
  is under a lock. Two calls with one question at once both ask the program, which gets one client id.
- `queue-caps.json` is replaced whole, with no lock; of two writers the last one's file stays.
- A queue program whose path has a byte past 0x7f never finds its own caps entry (the key is written as
  bytes and read back as characters), so an `unsupported` program is asked again each time.

Accepted differences: a ledger row whose id is a list or an object prints `ARRAY(0x0)` or `HASH(0x0)`,
where Perl prints an address; Perl's own warnings on stderr (a null among the commands of a damaged caps cache) are not
copied. A panic of the native helper still exits 70, where Perl's eval would say `NOT QUEUED (error)`.
`notice claim` makes its marker with the lock module's claim: a marker whose close fails (a full disk, a
network file system) is not left behind, and the answer is `REFUSED: marker-unwritable`, exit 3. Perl has
the marker by then, answers `seen`, and the notice is never shown. A number of a draft that is whole and
from 2^53 to 2^62 but written with a point (`"blocks":10000000000000000.0`) is sent as a string (`"1e+16"`);
Perl 5.34 and 5.36 send the first such number of a process as a number and later ones as strings, 5.40
sends numbers alone (`jsonc::nv_output`, which every command's JSON goes through: the epoch of a job
row, read from a damaged pending row such as `"9007199254740991\u0663"`, is one more such number).
On Windows queue_cmd follows W-PROC-4 (`proc::run::configured`), not `-f` and `-x`; not run there yet.

## `log` and `usage` (R1)

| Perl file | Functions | Here |
|---|---|---|
| `cmd/log.pl` | all | `corelib::cmd::log` |
| `cmd/usage.pl` | all | `corelib::cmd::usage` |
| `lib/jobrec.pm` | jobs_path:51, pending_path:52, owner:56, caller_ok:77, cwd_slug:90, path_from_result_text:93, path_from_layout:104, output_path:112, _bool_true:140, read_rows:142, _match_pending:155, complete:173 | `corelib::jobrec` ($OUTPUT_PATH_SOURCE is its shipped value, `result-text`); still Perl's: add_pending, unmatched, on_stop, record_of |
| `lib/cachestate.pm` | base:59, sid_ok:74, file:76, _num:83, _t:85, _safe:90, _put:107, read_state:126, _update:138, note_rows:153, _same_gap:161, _apply:163 | `corelib::cachestate`; still Perl's: on_start, on_end, the shim, stale, the reader and its renderer |
| `lib/usagerec.pm` | all but from_statusline:202 | `corelib::usagerec` |
| `lib/sessions.pm` | dir:20, by_pid:21 | `corelib::sessions` |

- **`log` reads stdin last.** The arguments, the settings (and with them the hand-over to Perl) and, for
  `--stream jobs`, the caller check come first. A batch is checked whole, then written in one
  `lock::append`; job rows are appended one by one, as in Perl.
- **`usage` has no run context**: no settings, no row, no hand-over. As main.pl loads no settings.pm for
  it, a settings flag (`--root`) is a usage error there and here. A usage error is one stderr line and
  exit 0; an argument that ends with a newline (PF-2) is one too, where the other commands exit 64.
- **Numbers held as text.** A number text in a damaged cache state that Perl compares is written back
  as a number (`Val::NumStr`), so it is here.

Tests: `tests/cmd_log.rs` runs whole calls through both helpers' main on a test stage and compares
stdout, stderr, the exit code and every file left with its mode; also Perl and native batches at the
same time in one file. The suite cases that call the two run there too, these natively and every
other call in Perl.

Accepted differences:

- Perl's own warnings are not on stderr: `isn't numeric` and `uninitialized` on damaged files and rows, and
  `Deep recursion on subroutine "jsonc::_value"` on a valid row or file nested past 100 levels. The tests
  name each warning they leave out (`World::warns`); any other line of stderr is compared.
- A number text with a second sign or a blank after its sign (`--5`, `+ 5`) reads as Perl's C library
  reads it, but for a hexadecimal one (`--0x10`): 0 here, 16 there.
- On Windows a job has no layout candidate (Perl under MSYS names a `/tmp` folder there), so its output
  path is never confirmed and such a job asks before a relaunch.
- A year below 1000 is written as a Perl on macOS (`0999`) or on a glibc Linux (`999`) writes it, by the
  system this helper is built for; a Perl on another C library may differ. Perl's strftime has a calendar
  of its own before March of year 0: it writes January and February of that year two or three days late
  (1 January as the 3rd, 29 February as 1 March) and most days before it as no date at all
  (`0000--1-02`). Here they are the C library's days.

## `report`: the zip is stored

Accepted difference: `watchexport/bundle.rs` (lib/watch/bundle.pm) writes every entry stored, a form Perl writes
too where it has no deflate module. So the zip is larger (7.0 KB for Perl's 2.7 KB in the case
PF-6-since-real-dates), the size in the first line of `report` is another one, and `--max-mb`, which counts the
zip's bytes, leaves out the oldest rows earlier. Comparisons give Perl STORE_TEST_ZIP_STORE=1, with which it stores
too.

## Decisions taken in the skeleton (R0b step 1)

- **Panic strategy** (left open at first): `panic = "abort"` in release, as the
  spike, with a panic hook that runs the clean-ups and exits 70 with one stderr line
  (`<sub>: internal error: <message> at <file>:<line>`), or 0 with nothing in hook mode. The
  abort itself never runs. Why: one exit path for every way out, and no
  unwinding code in the binary. So `__test` answers a panicking line with an error line only in
  a dev build; vectors run against `target/debug/store`.
- **Hook mode exits 0 on every path**, `exit(code)` included: Perl's hook returns 0 on every
  path (cmd/hook.pl), and after any other code the launcher takes the file for one that cannot run
  and sends the calls after it to Perl (tests/launcher/SPEC.md, SEL-7).
- **The clean-ups' budget**: 2 s from the first exit (0.2 s when the hook watchdog is first);
  a clean-up that panics, or the end of the budget, ends the process with the first exit's
  code (`_exit`, no further clean-ups, no stdout flush); in hook mode the watchdog ends it at
  its deadline with 0 whatever is running.
- **A subcommand not ported yet** answers as Perl does for a missing `cmd/<sub>.pl`
  (main.pl:71-74): `<sub>: not yet ported` on stderr, exit 70; `hook` drains stdin and exits 0.
- **Signals** (unix): TERM, INT and HUP run the clean-ups, then the signal is put back at its
  default and sent again, so the process dies by it as Perl does (a shell shows 143, 130, 129;
  a caller that is not a shell sees the signal, as with Perl); while an `exit::catch_signals`
  lives, the code it maps the signal to, as a normal exit (Perl's `_exit(128 + n)` handlers:
  143 for all three while a child is waited for, `wait`'s INT 130 and TERM 143); 0 in hook
  mode. A signal ignored at start stays ignored (Perl changes a disposition only where its code
  sets `%SIG`), except while a catch names it, as util::run's and wait's `local $SIG{...}`. The
  handler writes the signal number to a pipe that a thread reads. Not a blocked mask with `sigwait`: a child started with `std::process::Command`
  (`process_group(0)`) kept the parent's blocked mask (probed with Rust 1.99.1 on macOS), so
  TERM to its group did nothing.
- **SIGPIPE**: ignored in hook mode (a write fails with EPIPE, the hook still exits 0); at its
  default in command mode, as Perl, so `store status | head -1` ends quietly by the signal.
- **Hook watchdog**: exit 0 at the event's `src/hooks.json` timeout minus 0.3 s (the launcher's
  own table; a unit test compares them), 1.7 s for an event not listed.
- **A session start that is ended early** (src/corelib/hook/start.rs, start_compact.rs): a resume lays its
  waiting block ready first of all; Perl does it after the live record and git, and here every resume looks once
  more there, for a block that came or was let go of meanwhile. Two resumes of one session id at once: Perl may lay
  the waiting block ready for neither, as each sees the other's live record. Here the first lays it ready at its
  first look, and the one that asks for it first gets it; but where neither could at its first look (the session's
  earlier process still ran, or had not written the block), both may leave it, as in Perl.
  A compaction's start takes the record's one-time mark (`ss-seen/<nonce>`) before it measures, as in Perl, so
  starts of both helpers beside each other take the same records. One that is ended between that mark and its
  claim (`resume-claimed/<nonce>`): with the mod loaded and its after-step run, the mod gives the block at the
  next turn, as it asks for the claim alone; else nobody does (no prompt's hook gives it, no later start takes the
  record), and a main compaction's is logged as `resume_undelivered` by a pass more than 30 s later. Both helpers
  are the same there; the limits below make it rare.
  The block is printed right after its claim, before the rows `resume_inject` and `stamps.log`, which can wait for
  another process's lock. A start that is ended at one of them has given its block and lacks a row, so the watcher
  may count no block (A-23) or not know its times; in Perl the block is lost there. Between the claim and the
  print a signal, or a stdout that takes nothing, still loses the block, as in Perl.
- **A session start's optional waits** (src/corelib/hook/limit.rs; Perl has no such limit): the launcher's
  watchdog can be shorter than ours (4.0 s after a slow probe) and counts from this process's fork, so it
  tells the hook its seconds (STORE_HOOK_LIMIT). Claude Code's own limit began at the launcher's start: the
  end is the earlier of the told seconds after the fork and 4.7 s after the start of the launcher's shell
  (STORE_LAUNCHER_PARENT, while that is this process's parent; one of 4.7 to 5.0 s leaves no time). git, `xcode-select`, the queue and the
  machine's id then end 0.6 s before it at the latest, whatever their own limits. The block of a compaction
  is whole and says when git's state or the GSD scan was not measured, also when only git's last call was cut, the
  one that tells a merge or a rebase (one that took all of git's own 2 s says nothing of them, as in Perl). A cut
  queue has no line, and is not written down as the queue program's fault; one that had all of its own time is. Other sessions' waiting
  copies stay for a later hook once that time is over. Where the look for the repository was cut, the live record
  has no work tree, so another session in that repository may not be told of this one (Perl: when it took 2 s).
  A process's age comes from its start time (macOS kinfo, Linux /proc/<pid>/stat); where there is none (Windows) the time before `main` is not counted. The
  root checks, their `xcode-select` among them, are not cut: a refused root loses the hook's rows. The other
  events keep their own budgets.
- **A caught signal leaves without a stdout flush** (`exit::catch_signals`, `child_wait`):
  Perl's handlers there end in `POSIX::_exit(128 + n)`. Two differences stay, decided here as
  accepted diffs: the registered clean-ups run (Perl's `_exit` runs none; here a temp file is
  removed, and `KillGroup` is how the group gets its TERM), and what a command had printed is lost
  where Perl loses it, up to the buffer (below), but for a child that only one side starts (`ps`,
  `lsof`). The `wait-term` scenario's empty stdout holds for both.
- **A command's stdout waits in a buffer** (`exit::out`, `args::out`), as Perl's STDOUT: 8192 bytes,
  a line at a time on a terminal, written before a child starts, before a hand-over and at the exit,
  ahead of the clean-ups. So a pipe nobody reads any more ends the call after its last file is
  written, not at its first line (tests/cmd_smoke.rs, `a_closed_stdout_leaves_the_same_files`).
  Where the write at the exit fails (a full disk), `Unable to flush stdout: <reason>` stands on
  stderr and exit 0 becomes 1; an earlier write that fails is not told (tests/guard.rs,
  `a_stdout_that_takes_nothing_ends_as_in_perl`). Accepted: a call started with no stdout at all
  (`>&-`) has /dev/null there, by Rust's own start, and one whose parent ignores SIGPIPE has it at
  its default (above), so neither gives that line; Perl gives it in both.
  Accepted: where Perl runs `ps` or `lsof` between a line and a file (macOS, the first row of a
  `smoke` whose Claude Code process has no classic-alive record), its fork writes the line first and
  a closed pipe ends it before that row; here nothing is started and the row is written. A command
  that comes later and prints before it matches a user's pattern (Perl forks there) must keep this
  order itself, and prints with `args::out` or `exit::out` only.
- **Windows** (built, not run): hook mode's stderr goes to NUL (SetStdHandle), the console
  events give W-PROC-4's codes (SetConsoleCtrlHandler; "Windows parts that need a pin first"
  above), and proc::run starts each child in a console process group of its own
  (CREATE_NEW_PROCESS_GROUP) and puts it in a Job Object with kill-on-close
  (`Win32_System_Console`, `Win32_System_JobObjects`, `Win32_Security`, with their `feature`
  rows). The exit routine's last resort is TerminateProcess on this process.
- **The spawn guard** (exit.rs): a signal (unix) or console event (Windows) is handled on a
  thread of its own while the main thread runs on, so an exit could take the clean-ups just
  before util::run registered its child's, and the child outlived the helper (measured before
  the guard: 8 of 25 runs on macOS, 17 of 25 on Linux musl, TERM sent as the child started).
  proc::run now holds the guard from before the spawn until the clean-up is registered (or
  the child ended); an exit takes it before the clean-ups and keeps it, so no child starts
  after; a clean-up registered after an exit took the list runs at once; and when an exit took
  util::run's clean-up after the child ended (`unregister` gives None), proc::run parks instead
  of closing the job (Windows) and returning. Perl has no such window (no handler set yet: it
  dies by the default action and starts no child). Left as Perl has it: on unix that late
  clean-up's TERM can reach the reaped child's group id, as `$reap` can between `waitpid` and
  util::run's return.

## Rulings in the ported modules, and open items for R1

Rulings the R0b modules carry (each module's header has the detail):

- **H-5** (the port's triage label,
  not REQUIREMENTS.md's H-5): file identity on Windows. `plat::fs::dev_ino` gives
  Perl's `"$s[0]:$s[1]"`
  (reconcile.pm's stream key, R1; repomode.pm and skills/wait.pm use it too): on Windows the
  32-bit volume serial number (read for C: through MSYS `stat`), then the
  file's 128-bit FILE_ID_INFO FileId, in decimal when it fits 64 bits and as `x` and 32 hex
  digits when not; where FileIdInfo is refused (FAT), the 64-bit file index in decimal. On
  NTFS the decimal id is the file index Cygwin's stat gives MSYS Perl [I], so keys either
  helper wrote there read the same in the other. On ReFS (Windows 11's Dev Drive) the 64-bit
  file index is not unique, so a key built from it alone (Cygwin's rule on every volume) can
  give two files or folders one key, a false match that R1's repomode port (same_dir and the
  accepted-roots listing) would read as one accepted folder; the `x` form is unique there, and
  never equals a decimal key a Perl helper wrote (one re-read, never a false match; Cygwin's
  ReFS rule is [I], from its source when checked). On unix st_dev and st_ino as Perl prints
  them (tests/contract/platform.json W-LOCK-4's file-identity note). Not taken: Cygwin's file
  index on every volume (the ReFS false match); Python's or FILE_ID_INFO's 64-bit serial
  (every key the Perl helper wrote differs: those streams read again from 0, with duplicate
  rows and order_anomaly alerts); ignoring a device change alone (a format change from Perl,
  and a file replaced across volumes missed). What carries over from the Perl helper on
  dev:ino alone is only what reconcile.pm keys by role (the classic and rolls streams); the
  main and sub-agent streams are also keyed on path strings (reconcile.pm:354, :402), so they
  carry over only if both helpers spell paths alike, which W-PATH-2 and FX-25 leave open
  (whether state an MSYS Perl helper wrote is in scope is an open call). For R1's
  reconcile port: compare stored paths in W-PATH-1's form, case-folded per W-PATH-3. Unix is
  checked against Perl (`dev_ino_matches_perl_stat`, tools/native-test-check `dev-ino-perl`),
  the key's form on every OS (`h_5_win_key`). On Windows the kit's `native-test` step
  compares the .exe with Python's stat and the volume's serial (`dev-ino-python`) and with MSYS
  Perl's stat (`dev-ino-perl`, git-bash variant), and prints whether the serial's high bit is
  set (Cygwin's dev_t unsigned, so the sign is [I]). It ran once on Windows (r0b
  5bebe640): both passed on NTFS, native and Perl gave the same keys, and the serial's high
  bit was clear; the nFileIndex fallback, a serial with the
  high bit set and ReFS were not exercised. That run is not R0b's Windows proof. FAT's hashed inodes stay as they are (no helper state is expected there).
  Pending (the native half, not done yet): the replay's file identity must map Python's
  st_dev to this same 32-bit serial and st_ino to this id form (decimal below 2^64, else `x`
  and 32 hex digits) for every Windows helper kind, native too. tools/helper-replay maps the
  device for an MSYS helper only, so replay-native on Windows still keys files by Python's
  64-bit st_dev. It keeps no record at R0b; the mapping is a precondition of the first
  run where replay-native keeps records (R1).
- **H-1** (the port's triage label, not REQUIREMENTS.md's H-1): the
  watcher's refusal rule is tests/contract/cli.json PF-14 rules 1-5 alone; see
  native/src/watch/mod.rs's module text for the pointer and its native-only note.
- **W-PROC-4's cwd rule** (platform.json W-PROC-4's
  rule): on Windows every util::run child starts with `NoDefaultCurrentDirectoryInExePath=1`
  (proc/run.rs `exe_path_rule`, over any caller value; skills::util::run's port from R1 must
  take it too), so cmd.exe running a `.cmd` or `.bat` queue_cmd in the project folder looks
  for its bare command names on PATH only, never in that folder [I]. Unix is untouched.
  Checked by `run-cwd-exe` (above; its `.cmd` calls the bare name on its last line, since
  cmd.exe does not come back from a batch file started without `call`). It ran once on
  Windows, in the native-test step (r0b 5bebe640), and passed in both
  variants: the PATH copy ran, and the control without the variable ran the folder's planted
  copy; that
  run is not R0b's Windows proof.
- **T11-Q3** (U+FFFD everywhere; tests/contract/cli.json port fixes
  PF-12 and PF-13): `jsonc::decode` reads a lone surrogate escape as U+FFFD for every reader
  (PF-12), and in a byte text reads a string's raw UTF-8 as UTF-8 beside any escape at U+0080
  or above, lone, valid or Latin-1 (`\u00e9`), where jsonc.pm reads it as Latin-1 (PF-13;
  json_roundtrip `edge:escape_keeps_utf8`, `edge:escape_keeps_utf8_e9`, compared with their
  `out`; tests/jsonc.rs holds their character mode to jsonc.pm). A string whose raw bytes are
  ASCII or not UTF-8 keeps jsonc.pm's reading.
  **Claude Code's settings files are read as Perl reads them, without PF-13** (`jsonc::decode_as_perl`):
  the plugin's saved options (every reader of them and the writer, its read-back too), the list of known
  marketplaces, which says whose options those are, and the files
  read for the status line in use, for permission rules and for native idle compaction. A value there chooses a program,
  grants consent or protects, so in a file that is not UTF-8 as a whole both helpers must read one
  value (tests/cmd_settings.rs, `a_file_that_is_not_utf8_reads_as_perl_reads_it`). PF-12 holds there
  as everywhere.
  **What this means for the secret rules** (`log`, `queue-add`): in a document that is not UTF-8 as a
  whole, a letter beyond ASCII right before a token reads as a letter here and as Latin-1 bytes in
  Perl, so a shipped rule that starts with `\b` can hit in Perl and not here, or the other way round
  (`\u00e9` as raw UTF-8, then a token, an escape such as `\u2026` in the same string, and a raw byte FF
  elsewhere). In a document that is UTF-8 the two agree. The user's own rules are not touched: they
  hold no `\b` and no letter beyond ASCII. Such a call is not handed to Perl: the draft comes on
  stdin, which has been read by then, after the preamble's rows are written. The R1 watch and skills slices read JSON
  through `jsonc`, not through copies of watch::json or skills::util::json_decode. T11-Q1 and
  T11-Q2 are settled as copy: their constants copy Perl, their vector
  lines (`edge:cesu_surrogate`, `edge:inf`, `edge:neg_inf`) bind it, and the unit tests run
  both settings (the other one is the fix for after the Perl helper retires).
- **PF-2 to PF-4** (refuse a final newline everywhere; receipt's digits too), as cli.json's port
  fixes state the native answers: a native subcommand parses through
  `args::SubSpec::parse_args_strict(verb, argv)` or `args::SubSpec::getopt_strict(verb, argv)`,
  the only public parse entry points (Perl's parsers `parse`, `getopt`, `cli_opts`, kept for
  the comparison in tests/args.rs, are private to args.rs). PF-2 first: any word after the
  subcommand that ends in a newline, the verb included, is `usage: an argument ends with a
  newline` (`<sub>: usage: ...` for a getopt subcommand), whatever Perl's own check of it would
  say. Then an args verb that is not an exact word (Perl's usage line), Perl's parser's own
  errors, and PF-3 for an args subcommand: `--k=` with nothing after `=` (`usage: --k needs a
  value`) and an unread positional (`usage: unexpected argument <word>`). A getopt option
  given with the `-` or `+` prefix (`-name`, `+name`, with or without `=`) is `Option name
  takes the form --name VALUE`: the native reading of PF-3's "forms no caller sends", which
  cli.json does not tag yet (its PF-3 names the args subcommands only, and its rule
  getopt-forms records Perl's `=`, `-` and `+` forms without a port fix; left for the
  contract). `--name=value` is taken as Perl takes it, as args and the manual parsers do
  (`begin --topic=x` is `begin --topic x`; a unit test runs the getopt-forms vectors through
  the strict parse). The usage error exits 64, except
  in queue-add, which never exits 64 (cli.json): it maps any Err of its parse to `NOT QUEUED
  (invalid): usage queue-add ...` with exit 0 (pinned in tests/cmd_queue.rs).
  `args::valid_sid` refuses a final newline; receipt's counts use `args::ascii_count` (PF-4).
  The unit test `strict_parse_meets_cli_json_vectors` runs cli.json's parser-level vectors
  (a tagged one against its `native` answer) and every argv vector the parse refuses.
- **PF-1**: `proc::run::run` gives every git child (argv[0]'s file name
  `git`, `git.exe` on Windows) GIT_OPTIONAL_LOCKS=0 over this process's value and over any
  caller `env` entry for the name (a caller may pass 0, as lib/git.pm's runner does; another
  value or an unset is a programming error: a debug assertion, and 0 is still sent). proc::run
  is the single native runner, so lib/git.pm's and skills::util::run's git calls are covered
  alike. Unit tests `git_children_get_optional_locks_off` and
  `git_children_refuse_another_optional_locks_value`, and tests/proc_run.rs (a fake `git` on PATH); scenario pf-git-optional-locks waits for R3
  (begin, locate, evidence native), so PORT-DEBT.md's PF-1 row stays pending until then.
- **W-LOCK-4** (ROOT 28): rule (b) and rule (c)'s wait half are in
  lock.rs (module text); the foreign-age exception waits for RW's review. Under unix rules a native
  Windows record, whole or cut short, is never broken, as lock.pm has it since PR #7.
- **W-LOCK-1's busy code** (lock.rs:19's held-code list: ERROR_LOCK_VIOLATION is busy, any
  other error records only). Evidence: P-W7: a second handle on a byte held at 2^62
  got an IOException (HRESULT 0x80131501) whose inner HRESULT is 0x80070021 =
  ERROR_LOCK_VIOLATION (tests/windows/probes/PROBES.md; .NET FileStream.Lock in one process).
  Across two processes, the native-test step measured it through the native helper
  itself: `lock-holder-live` passed in both variants,
  and its `trylock` from a second process answers busy only
  for ERROR_LOCK_VIOLATION (lock.rs's Windows `sys::lock`); that run is not R0b's
  Windows proof.
- **PF-11** (CW-1): `args::sid_arg` makes ship-cw1's init_sid checks with their texts (no
  session id, not substituted, a placeholder id); `no_sid`, `unsubstituted`, `reserved_sid`
  and `placeholder_sid` are there for status, queue-add and the skills' resolve_sid
  (`placeholder_sid` takes the decoded getopt value, so a leading Unicode space before `$`
  counts on a decoded word, as Perl's `\s` there). **PF-8**:
  `args::unset_value`, one unset rule ('' or a `${` prefix) for every parser.
- **Repeated keys** (ROOT 2): `jsonc::Val::Obj` writes a repeated key as often as it
  is given, so the R1 row writer can reproduce log::row's repeated envelope keys byte for byte;
  readers keep the last value.
- **JSON nesting** (ROOT 3): jsonc.pm's limit of 512 levels, copied.
- **OS error texts on Linux** (ROOT 4): `plat::fs::os_reason` gives glibc's text for an errno
  (`plat::fs::glibc_strerror`, glibc 2.43's table, 1-134), so the musl build prints what a
  glibc Perl prints. An older glibc prints `Unknown error 134` for EFTYPE where the native
  prints the text; a glibc newer than 2.43 that names a new errno is reported by
  `glibc_table_matches_glibc_perl` (add it to the table). Const asserts refuse a Linux build
  for an arch whose errno numbers are not the generic ones (mips, sparc, alpha, powerpc).
  Accepted gap: a Perl built on musl (Alpine) prints musl's texts (5 `I/O error`, 10 `No child
  process`, 12 `Out of memory`, ...), which the native does not copy; the table test skips
  such a Perl. Long-term option: pick the table at run time by the system's libc.

Open items for R1:

- **No-flock test seam** (ROOT 5, deferred): a test-mode seam that makes native `os_lock`
  report "no flock here" (and the Perl driver's twin) to drive lock.pm `_take`'s records-only path
  for every caller and catch "unsupported read as busy". It lands with the port of
  watch/io.pm's `open_locked`, the first caller that needs it; until then only `op:record`
  holders reach that path in tests/lock.rs. The seam is a change to tests/contract/env.json.
- **PF-2 to PF-4 in the R1 slices** (port-debt rows `Ruling PF-2`, `PF-3`, `PF-4`, `PF-8`,
  `PF-11`): each slice parses through `parse_args_strict(verb, argv)` (handoff-turn and notice
  pass the word their Perl body shifts as `verb`) or `getopt_strict` before it writes anything,
  and ports its own checks, `\z` where Perl writes `$`. watch's and report's hand loops call
  `args::ends_with_newline` before their loops; hook never refuses. status and queue-add map
  `no_sid`/`reserved_sid` to their own answers, and the settings and skills flags go through
  `unset_value`. The receipt slice: `--calls`, `--questions`, `--cmds-asked` and each
  `status=count` count in `--bg` (session_cmds.pm:121) use `ascii_count(v, 4)` with Perl's
  usage texts, so `receipt --calls ١٢` exits 64; nothing in the parse enforces this, the
  slice's tests must. The scenarios pf-trailing-newline, pf-strict-forms, pf-ascii-digits,
  pf-unset-values, pf-cw1-no-sid and pf-cw1-skills-no-sid then run with `--helper-kind native`.
- **Windows error texts** (plat/Windows step): `plat::fs::os_reason` keeps Rust's text on
  Windows, FormatMessageW's for the Win32 code (`The system cannot find the file
  specified.`), while the Windows Perl, Git for Windows' MSYS perl, prints a newlib errno text
  (`No such file or directory`). Either map Win32 codes to errno and print the newlib texts
  from a table, as the glibc one, or record a W-* deviation that error texts are
  not compared on Windows.
- **TZ=EST5EDT, CST6CDT, MST7MDT, PST8PDT** (timefmt.rs module text; a recorded defect):
  musl reads these as POSIX TZ strings without rules and applies summer time all year, where
  glibc reads the zoneinfo file, so the native is an hour off in winter in every timefmt
  function and a Perl and a native lstart of one process differ, which makes alive() read a
  live holder as stale. `:EST5EDT` and `America/New_York` agree. Fix options: map these four
  names to their zoneinfo files before musl reads TZ, or record the deviation.
- **x86_64 Linux** has not run on a real machine. The static x86_64 musl test binaries run
  emulated inside the local arm64 Docker images (Docker Desktop runs a static x86_64 binary
  there): `docker run --rm --network none --init -v "$WT:$WT:ro" node:20 ...` in bash; in zsh
  write `${WT}:${WT}:ro`, since `$WT:ro` applies zsh's `:r` modifier. With field 23 (before the
  merge of main's bfaccb3) tests/lock.rs `a_zombie_holder_answers_per_os`
  failed there 3 of 3; the native helper now reads field 22 only (the field-23 switch and its
  test branches are gone). Both it and proc_run
  `term_int_hup_while_waiting_exit_143_and_stop_the_group` stay unverified on real x86_64
  until CI or a real machine runs them.
- **The reference Perl** (open): the rx and secrets differential unit tests
  (`rx::tests::spans_are_perls_on_the_differential_cases`,
  `secrets::tests::pem_is_perls_on_long_blocks`) compare with the host's Perl and fail under
  Perl 5.42 (a review saw it with Perl 5.42.3 on aarch64 musl; the other 20 rx and secrets tests pass). Pin the
  reference Perl per platform (macOS's 5.34, Linux's distro Perl, Windows' Git for Windows
  Perl, whose version is not checked yet) and give those lines a version guard or
  per-version answers before a Windows run.
- **The six small flaws** (the port fixes all six; cli.json PF-5 to PF-10, each
  with its port-debt row `Ruling PF-<n>` and scenario; none is in an R0b module but PF-7's
  clock and PF-8's rule, so each lands with its slice):
  1. PF-5, save-copy `--from` a folder: `usage: --from cannot be read`, exit 64, no copy
     (save-copy slice; `plat::fs::read_file` keeps util::read_file's empty answer for a folder
     for its other callers).
  2. PF-6, report and watch `--since YYYY-MM-DD`: an impossible date (31 February) is the bad
     --since usage error, not shifted by mktime (watch/export.pm `_since`; watch and report
     slices).
  3. PF-7, skills::util::run's deadline in whole seconds: the port runs on `proc::run`, whose
     deadline is in milliseconds on a monotonic clock (skills slices). And before R1 ports
     gitfacts and evidence on it: `proc::run` always starts its child in a group of its own
     (CREATE_NEW_PROCESS_GROUP on Windows) and takes util::run's catch (`child_wait`: 143),
     while W-PROC-4 makes skills::util::run "anywhere else" (Ctrl-C 130; on unix no process
     group and no handler, so the helper dies by the signal and the child runs on). It needs a
     mode with no group and no catch (on Windows still a Job Object) for those callers.
  4. PF-8, the two "not set" rules: one rule, `args::unset_value` (settings and skills slices).
  5. PF-9, begin's pin-lock check reads `pid_lstart` (lock.rs writes and reads that key), so a
     live holder is named, not shown as stale (slice D, begin).
  6. PF-10, a broken locale setting makes Perl print a warning: a launcher fix (PERL_BADLANG=0
     on the Perl route, launcher SPEC PERL-1), not a native one; the native binary prints none
     (tests/scenarios/pf-locale-quiet.json with the native helper, R1).
  PF-5, PF-6, PF-9 and PF-10 also land in today's helper in 0.1.1;
  PF-7 and PF-8 are port-only.
