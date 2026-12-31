# Pure-function vectors

The test data of the helper's pure-function builtins (`tests/helper/run.pl`), as files any
implementation can run (the helper port's pure-function vectors). Perl's results are the expected values.
The native helper answers them through `__test` (below); R0b implements that side. One file,
`assembly_runtime_fill`, tests the runner's own code and has no native twin (`twin` below).

- `tools/vectors-gen --write` writes the 13 Perl files and `INDEX.tsv`; `tools/vectors-gen --check`
  regenerates them in memory, compares byte for byte, asserts the counts and runs
  `tools/lib/vectors_check.py` (the shape of every line). `tools/check integration` runs `--check`
  (X-port).
- Run `--write` after a change to a pure function, to a case that calls one of these builtins, to
  a fixture they read, or to any `*.json` under `tests/` (`json_roundtrip` covers every one).
- The ten `w_*` files are hand-written from the Windows items' rules (platform.json) and, for some lines, from the
  Windows probe records that answered them (each such line's `note` names its record); they have no
  Perl reference and every line says `"source": "spec"`. `--write` never touches them.

`INDEX.tsv` lists every file: its builtin, source, number of cases, the number of checks the
builtin makes (`checks`, in the unit `check_unit`), `fill` (below) and `twin` (below). A Perl
file has at least as many cases as its builtin checks, and a line for each check; the extra
cases are edges written in `tools/vectors-gen`. The generator counts the checks apart from the
code that makes the cases: it walks the cases as run.pl does and follows each builtin's own
loop over its case args and fixtures (for `jsonc_bytes` and `sha_vectors`, the comparisons and
the length list written in run.pl's block). So a case the generator drops shows as a `COUNT`
line (`--check` and `--write` exit 1).

`twin` is `no` for a builtin that tests the runner, not the helper: `assembly_runtime_fill`
checks run.pl's `assembly_runtime()`, which lays a runtime file over the runner's defaults and
fills `{{plugin}}` with the brand (the helper has no `{{plugin}}` fill). Its file stays as the
runner's own test data; `__test` does not answer it, so R0b puts no runner logic into the
binary for it. `twin` is `process` for `w_enc`, a property of how a Windows program reads its own
command line, which no `__test` line can carry: its runner starts the program (below, "Process
files"), `__test w_enc` is an unknown builtin (exit 64) and tools/vectors-check, which runs only
the rows whose `twin` is `yes`, skips it. Every other file, the spec files included, is a `__test`
builtin.

## Which round answers each file

A file is answered by the native module that ports the code it checks, so it binds (runs with
`--all-ported`) from the round that ports that module (the port's slices;
R0b's exit items are the platform layer's and the leaf packages' builtins, and
a file that needs a guard or module of a later slice moves to that slice). Until its round the
native helper answers its lines `not yet ported`, which a run without `--all-ported` counts as not
run.

| Round | Files | The code they check |
|---|---|---|
| R0b | `json_roundtrip`, `jsonc_bytes`, `sha_vectors`, `stamp_spec`, `secret_corpus`, `bd2_pins`, `w_proc_1`, `w_path_1`, `w_fs_5`, `w_path_3`, `w_proc_4`, `w_proc_2`; `w_enc` (twin `process`, on Windows) | the leaf packages and the platform layer: jsonc, sha, the time formats and process identity (its parent walk too), secrets, plat's path forms, file names and path checks, proc::run's executable rule, the Windows command-line split |
| R1, slice A | `w_root_check`; `roots_guard`'s `forms` and `check` lines; `settings_prod`'s `prod` lines | core's roots (check_path) and settings (prod); git's check_ignore_forms |
| R2, part B | `roots_guard` whole (its `refused` lines); `detect_tsv` | watch::ctx's refused (the H-1 guard, PF-14); detect::summary, and with it the whole detector (corelib::detect) |
| R3, part D's base | `repo_check`; `handoff_turn_api` | roots::repo_check (status and the skills, through repo mode); core's handoff_turn as begin and publish call it (open_for_begin, bind_stage, mark_published) |
| R3, slice C | `w_fs_2`; `assemble_goldens` | watch::cache's save; assemble (hook) |
| R3, slice D | `settings_prod` whole (its `prod_class` lines); `w_enc_paths` | settings::prod_class (skills::jobs and skills::approvals); the skills subcommands' resolution (skills::util::abs_path today) |
| none | `assembly_runtime_fill` (twin `no`) | run.pl's own code |

`roots_guard` spans two slices: its `forms` and `check` lines are answerable from slice A (core's
git and roots), its `refused` lines from part B (watch::ctx, for `reconcile`), so the file binds whole
from there: as unit tests (native/src/watch/ctx.rs holds the `refused` lines), not as a builtin. `settings_prod` spans two in the same way: `prod`
is slice A's, `prod_class` slice D's. Until each binds whole, the native unit tests (cargo test,
native/src/corelib/testroots.rs) hold the lines slice A answers. `repo_check`,
`assemble_goldens` and `handoff_turn_api` were slice A's in the first plan, by module; by function, no slice A command
reaches the code they check. `w_root_check` is W-PATH-3's root check, which is
kept out of `w_path_3` so that plat's pure path builtin needs no guard: it binds with
core's roots in slice A.

## Lines

One JSON object per line, UTF-8, `\n` ends:

| Key | |
|---|---|
| `id` | unique in its file |
| `source` | `perl` or `spec` |
| `from` | where the input comes from: `<case dir> step <n>`, a fixture, `tools/vectors-gen` (an edge), or the plan item. `<n>` is the step's place in the case's `steps`, counted from 1, as run.pl numbers it (run.pl prints the step's `name` instead when it has one) |
| `ruling` | perl lines only, optional: the id of an open question (below, "Open rulings"); the line pins Perl's behaviour until it is ruled whether the port copies or fixes it |
| `port_fix`, `perl_out` | perl lines only, optional, together: the id of a ruling that has the native helper differ from Perl (`tests/contract/cli.json` `port_fixes`; below, "Port fixes"). `out` is then the native answer, written in `tools/vectors-gen`, and `perl_out` is Perl's, generated like any `out` (a Perl change that lands the fix shows as a diff, and `--check` refuses a `perl_out` equal to `out`) |
| `in` | the input |
| `out` | the expected output |
| `note`, `pending` | spec lines only: a remark; the probe (or the probe and the decision it waits on) the line waits for (a failure there is reported, not counted) |

### Values

In `in`, a **byte value** is one of:
- a JSON string: its UTF-8 bytes;
- `{"$b64": "..."}`: the bytes, base64;
- `{"$file": "<path>", "sha256": "<hex>", "fill": true}`: the bytes of that file, the path
  relative to the repo root with `/`. `sha256` (when given) is of the file as stored; a
  mismatch means the vector is stale. With `"fill": true`, `{{plugin}}` in the file's text is
  replaced by the brand first.

In `out`, a **text** is one of: a JSON string; `{"$b64"}` (exact bytes that are not well-formed
UTF-8); `{"$sha256": "<hex>", "$length": <bytes>}` (outputs over 1024 bytes); `{"$file": "<path>"}`
(the bytes of that repo file). Every other value is compared as JSON with its type: `1` is not
`"1"`, `0` is not `false`, `null` is not absent.

### Brand

Files with `fill` = `yes` in `INDEX.tsv` (`detect_tsv`, `assemble_goldens`,
`assembly_runtime_fill`) write the brand as `{{plugin}}` in their `out` strings; the runner
replaces it with the brand (`.claude-plugin/plugin.json` `name`) before comparing. No vector
holds the brand itself, so a rename (BT-02) changes no vector.

### Trees

`repo_check` builds its folder tree from `in.tree`, a list of actions run in order under a new
empty folder W (all paths relative to W):
- `{"repo": D, "files": {path: text}, "ignore": [lines]}`: `git init -q -b main` in D, write the
  files (parents made), write `.gitignore` from `ignore` (lines joined by `\n`, plus `\n`), then
  `git add -A` and `git commit -q -m fixture`. git must read no user or system configuration
  (`HOME` and `XDG_CONFIG_HOME` inside W, `GIT_CONFIG_NOSYSTEM=1`), so no global excludes file
  changes the ignore test;
- `{"mkdir": D}`;
- `{"symlink": L, "to": T}`: L is a symbolic link holding the absolute path of W/T.

The tree is rebuilt from these three actions of the case's setup only. `tools/vectors-gen`
refuses a repo_check case whose repo setup uses other keys run.pl honours (`branch`,
`planning_state`, `dirty`) or a recipe repo (`repo` as an object, `repo_fixture`), and it
checks that Perl's answer on the rebuilt tree is the answer the case expects for each of the
step's roots. The `extra` lines (the case's other repositories) are edges: their tree is the
repo action alone, without what later setup or commands of the case change there.

## The files

| File | `in` | `out` |
|---|---|---|
| `json_roundtrip` | `input` (byte value) | the decode of `input` (`jsonc::decode`), then `encode_bytes` of the result: `encoded` (text), or `error`, the decoder's message (`json: <reason> at <offset>`; the offset counts characters when the input is UTF-8). Only `encode_bytes` is pinned here and in `jsonc_bytes`; `jsonc::encode` (character mode, which differs for byte strings) is not: see "Not pinned" |
| `jsonc_bytes` | `fields`: `[{key, value, perl}]`, an ordered object; `perl` says whether Perl held the string as `chars` or `bytes` (a native string is bytes either way); `value` a byte value, number, boolean or null | `encoded` (`encode_bytes` of the object, keys in order), `decoded` (that line decoded), `log_line` (the line the row appender writes, without its `\n`) |
| `sha_vectors` | `input` (byte value), or `fill` `{len, mul, add}`: `len` bytes, byte i = (i × mul + add) mod 256 | `hex`: SHA-256, lower-case hex |
| `stamp_spec` | `tz` (IANA name), `epoch` | `stamp`: `util::stamp` in that zone, `YYYY-MM-DD HH:MM ±hhmm` |
| `secret_corpus` | `fn`: `scan` / `redact` (text = `prefix` + the `parts` joined + `suffix`; `classes` null = every rule, else the classes kept) / `denied_name` (`name`, as the last part of a path to a file that does not exist) | `scan`: `hits` `[{rule, class, count}]` in spec order, `hard`; `redact`: `text`, `hits`; `denied_name`: `denied` |
| `bd2_pins` | `parts` (joined) | `text` (redacted with every rule), `markers` (the `[redacted:` count), `touch` (two markers touch or sit apart by spaces or tabs only) |
| `detect_tsv` | `text` (byte value, `fill`), `ctx` (`marker_has_record`, `dispatch_nonce`, `scope`, as given), `trailers` (extra copy-trailer patterns, Perl syntax, after the shipped ones) | `verdict`, `marker_line`, `sentinel_from_end`, `nonce`, `scope`, `sentinel_place` (null when Perl had none) and `normalized` (the normalized body) |
| `settings_prod` | `fn` `prod` (`values`, the resolved option values) or `prod_class` (`values`, `text`) | `prod`: `reads`, `user` (user patterns kept), `invalid` (`key` or `key:index`, in order); `prod_class`: `class`, the first class the text matches, or null |
| `repo_check` | `tree` (above), `top`, `root` | `result`: `ok` (with `ignored` 0 or 1) or the refusal reason |
| `roots_guard` | `fn` and its input. `forms`: `paths` (the paths asked, in order) and `git`, git's canned answer (`exit`, `stdout` with its NULs, `timed_out` 1 when the call ran out of time). `check`: `rel` (a root's path below a work tree), `made` (1: it exists as a folder) and `git`. `refused`: `settings` (`log_dir`, `handoff_root`), `root` and `watch` (the paths core passed) and `checks`, the root check's canned answer per path (`{ok, reason}`, the string `dies` for a check that dies, any other value as it is; a path not listed is ok) | H-1's root guard (WATCH §6.1, MOD-SPEC §1.2 D-12; port fix PF-14, in Perl since c341efa1). `git` (`forms`, `check`): each git call, `cwd`, `args` and `stdin` (null for none), the work tree written `<wt>`. `forms` (git.pm check_ignore_forms): `status` `ok`, `unknown` (a field count other than 4 per path, an exit other than 0 or 1) or `timeout`, and `answers` (null unless ok): per path `{ignored: 1, match: [source, line, pattern]}`, or `{ignored: 0}` for a `!` pattern or an empty line or pattern field. `check` (roots.pm check_path of `<wt>/<rel>`): `result`, `ok` or the refusal reason (`root-in-git` for not ignored or unknown, `root-unchecked`); a root that exists as a folder (`made` 1) is asked as it is with `check-ignore -q`, any other in one `check-ignore -v -n -z --stdin` call of `./<rel>` and `./<rel>/`, or with `-q` on the command line when `<rel>` is not NFC-stable (the byte bounds of roots.pm _ignored). `refused` (watch/ctx.pm refused): `refused`, 0 or `<key>: <reason>`, and `asked`, the paths checked in order. The R0b `__test` runner answers with its git runner (or root check) swapped for the line's canned answer and a temp work tree for `check` |
| `assemble_goldens` | `asset` (main, sub, res, nudge, turn), `tags`, `runtime` (a JSON object file; `{{plugin}}` in its string values is the brand) | `text`: the assembled asset |
| `handoff_turn_api` | `tz`, `now` (the test clock, `STORE_TEST_NOW`), `files` (the `handoff-turn/` folder of a session, name → contents), `op` with `ht`, `arg` | `open_for_begin`: `ht` or null; `bind_stage` (`arg` = stage): `stage`, `resumed`; `mark_published` (`arg` = path): `created`, `path`; each also `files`, the folder after the call |
| `assembly_runtime_fill` (runner-only, `twin` no) | `file` (a runtime JSON object file), `key` | `value`: that key's value, a string's `{{plugin}}` filled with the brand (run.pl's `assembly_runtime()`) |
| `w_proc_1` (spec) | `filetime`: a Windows creation time (100 ns units since 1601-01-01 UTC, as a decimal string), `tz` | `lstart` (`%a %b %e %H:%M:%S %Y`, C locale, local time, runs of spaces collapsed to one; the second is truncated, not rounded), `epoch`, `roundtrip` (what `lstart_epoch` gives back: one epoch, or `{"one_of": [...]}` in a repeated hour; Perl itself gives no single answer there: its `mktime` with isdst -1 picks the first epoch on Linux (glibc) and the second on macOS for some times of that hour, so the native `lstart_epoch` is checked against `one_of`, not against either OS's Perl, and a mixed Perl/native comparison of start-time epochs in that hour can disagree) |
| `w_path_1` (spec) | `path`, `os` | `path`: the one output form (W-PATH-1): forward slashes, upper-case drive letter, UNC as `//server/share`, never a `\\?\` prefix; each backslash becomes one slash and nothing else changes (an MSYS `/c/x` too: it is never read, msys-drive); unix paths unchanged |
| `w_fs_5` (spec) | `name` (a file name valid on unix) | `unix`: unchanged; `windows`: `< > : " / \ \| ? *`, `%`, control characters, and a trailing dot or space as `%XX` (upper-case hex of the byte); a device name (CON, PRN, AUX, NUL, COM0-9, LPT0-9, COM/LPT with a superscript ¹ ² ³; any case, with or without an extension) has its first character escaped. Decoding every `%XX` gives the name back |
| `w_path_3` (spec) | `fn` and `os`; `absolute`: `path`; `same`: `a`, `b`; `inside`: `root`, `path`; `resolve`: `cwd`, `path` | every input is read in its W-PATH-1 form first (W-PATH-2: any W-PATH-1 input form; never an MSYS `/c/` spelling; w_path_1's msys-drive keeps it as given), and an absolute one is then folded as today's util::clean_path folds it (util.pm:161-176, on both OSes): empty and `.` parts dropped, `..` takes the part before it and never goes above the root (`/`, a drive's `X:/`, a UNC path's `//server/share`), so a trailing separator goes too (never the root's own, `C:/`). `absolute`: unix a leading `/`; Windows `X:/` or `//` (so `C:x`, `\x` and `/c/x` are not); `same`: the two folded paths are one, on Windows comparing each character's one-to-one upper-case form (a character whose upper case is one character takes it, any other is kept: `ß` stays `ß`, never `SS`), on unix bytes; `inside`: `path` is `root` or lies below it at a separator, compared as `same` does (W-PATH-3's prefix checks; the `temp-*` lines are W-PATH-5's, `pending` P-W8, which names the base); `resolve`: `path` (W-PATH-2: also relative to `cwd`, joined first) as one folded absolute path in W-PATH-1 form, or null (refused) on Windows for a rooted path with no drive (`\x`, `/x`, the MSYS `/c/x`) and a drive-relative one (`C:x`): neither is a W-PATH-1 form nor relative to the cwd. `resolve-drive-root-not-cwd-joined` (the recorded root resolves to itself, never joined to the cwd) and `inside-drive-root-in-work-tree` (a prefix compare) only hold the spellings; whether the root guard refuses such a root is `w_root_check`'s; the `*-probe-*` lines are spellings a Windows probe run recorded (P-W3, P-W5); the `inside-sweep-*` lines are the sweep's temp scope (sweep.pm:16-44): an entry of a session's paths.jsonl, written in W-PATH-1 form, under the TMPDIR the env gives in a drive spelling is inside it, a sibling or a `..` escape is not (12 empty-sweep records from a Windows run, which today's Perl, testing a leading /, sweeps nothing in) |
| `w_root_check` (spec) | `os` (the rules the root is read by), `rel` (the root's path below a work tree), `made` (1: the folder exists; the only value so far), `form` and `git` (git's canned answer, as `roots_guard`'s) | `result`, `ok` or the refusal reason, and `git`, each git call the check made, as `roots_guard`'s `check` writes them (`cwd`, `args`, `stdin`; the work tree `<wt>`, in its W-PATH-1 form). W-PATH-3's root check, seen in AT-E-03#14/3/1 on Windows, where the Perl helper failed open on a drive-form root under a work tree. The runner makes a temp work tree (a folder holding `.git`) and the folder `<wt>/<rel>`, under a temp root that stands for the line's root (`C:/` on a windows line, as `w_proc_4`'s runner does), runs the check with its cwd in another temp folder outside the work tree, has its git runner answer with the line's canned `git`, and hands the root check (roots.pm check_path today) the root `<wt>/<rel>` spelled by `form`: `backslash` (`C:\...\tracked\trash`), `slash` (`C:/.../tracked/trash`), `msys` (`/c/.../tracked/trash`), `rooted` (the backslash spelling without its drive, `\...`) or `drive-relative` (the backslash spelling with no separator after the colon, `C:...`); unix lines are `slash` only. A drive spelling is read in its W-PATH-2 form, git is asked once about the root in W-PATH-1 form below the work tree (`check-ignore -q --no-index <wt>/<rel>`, cwd `<wt>`), and the root is refused as `root-in-git` unless git calls it ignored (`root-unchecked` when the call runs out of time), so a guard that finds no work tree and passes it, joins it to the cwd or hands git another spelling fails `root-check-drive-*`; a spelling W-PATH-2 cannot read refuses as `root-invalid` with no git call. Answered by the module that answers `roots_guard`'s `check` (core's roots, slice A; "Which round answers each file") |
| `w_proc_2` (spec) | `os` (the rules the table is read by), `self` (this helper's pid), `procs` (the canned process table: `pid`, `ppid`, `image`, optional `created`, a Windows creation time in 100 ns units since 1601-01-01 UTC as a decimal string; absent: it cannot be read), optional `claude_pid` (the CLAUDE_PID variable's text; absent: unset) and `util_os` (util::os's answer; default `MSWin32` on a windows line, `linux` on a unix one) | `pid`, `found`: identity.pm claude_pid's answer without its lstart (W-PROC-2; E-5). The walk starts at `self`'s parent and reads at most 12 processes, ending at a pid <= 1 or one with no row; the first whose `image` is Claude Code's (`_is_claude`: the base name `claude` or `claude.exe`, or a path ending in `/claude/versions/<one part>`; under Windows rules `\` separates too) is `pid` with `found` true, else `pid` is the walk's first pid and `found` false. Under Windows rules a process's parent is its `ppid` only when both creation times are there and the parent's is not later than its child's (Windows reuses pids), else 0, which ends the walk (and starts it at 0 when this helper's own parent is not kept); under unix rules the `ppid` as it is. E-5 (the release's 0.1.11 ruling, identity.pm `_walk`): when the walk starts at pid <= 1 and `util_os` is `msys` or `cygwin`, `claude_pid` matching `^[1-9][0-9]*$` is the answer, found true; under any other util::os (the native helper's is `MSWin32` on Windows) the walk stays degraded. The lines are Windows P-W6 chains (exec: claude.exe 1 up; psn: 2; shps under Git Bash: 3), a versions path in either separator, a parent created after its child (a reused conhost.exe pid on Windows), a creation time that cannot be read, an MSYS program whose parent is not in the table, today's 12-process limit, and E-5's lines on both sides of its OS test; `unix-rules-backslash-is-no-separator` reads a Windows table under unix rules. They pin the port branch's walk: the release's later anchors (0.1.4's T-14, a hop that CLAUDE_PID names, and the executable check of the hops below the anchor) are port debt, so no line names CLAUDE_PID's pid inside a chain. The R0b `__test` runner answers from the table alone (the code the real walk runs, with the table in place of the snapshot) |
| `w_enc` (spec, twin `process`) | `os` (`windows`), `cmdline`: a whole Windows command line, as CreateProcessW's lpCommandLine gets it | `argv`: what the program reads, argv[0] included (W-ENC; from the P-W1b and P-W3 records): the MSVC rules of the 2008 and later runtime, as Rust's std splits GetCommandLineW. argv[0] ends at a space or tab outside quotes, a quote there only toggles and a backslash is kept; after it, runs of spaces and tabs separate, 2n backslashes before a quote give n and the quote toggles a quoted part, 2n+1 give n and a literal quote, other backslashes are kept, `""` inside a quoted part is one literal quote and the part goes on, a line that ends inside quotes keeps its argument (empty or not), and no wildcard is expanded; the UTF-16 text becomes UTF-8, a lone surrogate U+FFFD. argv[0] is the command as the caller wrote it, which under H2 has no `.exe` (`hook-h2-argv0-no-exe`) and, as recorded, mixes separators (`hook-h2-argv0-mixed-separators`): a program takes its own path from the OS, never from argv[0]. tools/lib/test_vectors.py checks every line against its own reading and the rows of Microsoft's table, as remembered |
| `w_proc_4` (spec) | `os`, `path` (a configured program such as `queue_cmd`), `kind` (`file`, `dir`, `missing`: what `path` names), optional `mode` (unix, octal), `head` (the file's first bytes), `pathext`, `cwd` (given exactly when `path` is relative or a bare name), `beside` (names of other files in `path`'s folder), `on_path` (files in folders on PATH) | `executable`, `start` and `runs` (W-PROC-4): on Windows an absolute `path` (W-PATH-3: `X:/` or `//`, the verbatim forms included) naming a `file` whose last extension, in any letter case, is `.exe` or `.com` (`direct`) or `.bat` or `.cmd` (`batch`: through cmd.exe with the runtime's batch-argument quoting), read as given (no PATH search, no extension added); a relative path, bare name, drive-relative `C:x` or rooted path with no drive is not executable whatever `cwd` holds (a repository could plant that file in the project folder), and anything else is not executable (`none`) whatever `head` or `pathext` say. On unix a `file` whose `mode` gives the caller execute permission (`direct`); the name and `head` do not count. `runs`: the file the start runs, `path` (on unix a relative one read against `cwd`) in W-PATH-1 form, or null; never a `beside` or `on_path` file. The R0b `__test` runner makes each line's files for real under a temp root that stands for the line's root (`C:/`, `/`; the cwd likewise), each `beside` and `on_path` file a stub that records its own path when run, sets PATH to the `on_path` folders, starts the program the native start picks and reports the file that ran, so a start that adds `.exe` or searches PATH fails `win-cmd-exe-beside`, `win-com-exe-beside` or `win-exe-on-path-too`, and one that reads a relative path against the cwd fails `win-relative-cmd`, `win-bare-name-cwd`, `win-drive-relative` or `win-rooted-no-drive` |
| `w_fs_2` (spec) | `before` (the watch cache's rows.jsonl before a save), `len` (the length state.json vouches for; 0 for a rebuilt cache), `new` (the rows the save appends) | `after`: the file's bytes after the save, its first `len` bytes then `new` (watch/cache.pm save: opened read-write, cut to `len`, `new` appended); `same_file`: true, the save rewrites the file in place (the same inode or file id, never a replace), so a reader that keys the log by it keeps its place; `mtime`: `moves` when the save changes the size on the way, `either` when it changes nothing (Perl truncates the file to its own size; macOS moves the mtime then, NTFS keeps it, and tests/golden/NORMALIZE.json's noop-truncate-mtime sets that class aside in a replay). The R0b `__test` runner writes `before` into a temp file, runs the native save on it and reports the bytes, whether the file is the same one and whether its mtime moved; `either` takes both |
| `w_enc_paths` (spec) | `tree` (actions run in order under a new empty folder W, paths relative to W: `{"mkdir": D}`, `{"file": F}` an empty file, its parents made), `cwd` (relative to W; `""` is W), `path` (the argument as given: `<w>/...` with W's real path, in W-PATH-1 form, for `<w>`; relative, read against `cwd`; or `~/...`), optional `home` (relative to W: HOME, for `~`) | `path`: the absolute path the helper resolves it to (the resolution `inventory <handoff>` and the other skills subcommands use, skills::util::abs_path today), W's real path written `<w>`. W-ENC for path names: every name keeps its bytes as given (UTF-8; no normalization either way, nothing decoded or encoded a second time), `.` and `..` are resolved on the real folders, and a last part that does not exist is kept as given below its folder's real path. On Windows (case 170, AT-P5-05): under Git for Windows' MSYS Perl, Cwd::abs_path is the pure-Perl fast_abs_path, which got the name as characters and encoded it twice (`räume` became `rÃ¤ume`), so inventory refused `not-found`; `double-encoded-twin-not-taken` holds both spellings as folders. The R0b `__test` runner makes each line's tree under a temp folder of its own, sets the cwd and HOME (USERPROFILE on Windows), resolves the line's path with the native resolution and writes the temp folder's real path back as `<w>`. On this Mac Perl's answer is the line's (tools/lib/test_vectors.py checks it and the host's real path); under MSYS Perl it is not (a release-side Perl defect) |

## `__test <builtin>` (the contract R0b implements)

```
STORE_TEST_MODE=1 <store> __test <builtin> --root <repo root>   < lines
```

- Only with `STORE_TEST_MODE=1`. Without it, `__test` is an unknown subcommand (exit 64, as
  today).
- `<builtin>` is a file name above without `.jsonl` whose `twin` is `yes` in `INDEX.tsv`; an
  unknown one, `assembly_runtime_fill` (runner-only, twin `no`) and `w_enc` (twin `process`)
  exit 64. `--root` is the folder that `$file` paths are relative to.
- `__test ping` (no `--root`) reads no stdin, prints `ok` and a newline, and exits 0: the check
  that the surface exists (R0b's skeleton step).
- stdin: one JSON object per line, `{"id": ..., "in": ...}`, the `in` of a vector line as it is.
- stdout: one line per input, in order: `{"id": ..., "out": ...}`, or `{"id": ..., "error": "..."}`
  when the implementation could not answer that input (a crash or a missing feature; not the
  `error` of `json_roundtrip`'s out, which is an answer). Texts are printed as JSON strings, or
  `{"$b64"}` when the bytes are not well-formed UTF-8; the runner does the digest, `$file` and
  `{{plugin}}` comparisons.
- Exit 0 when every input got an `out`, 1 when one got an `error`.
- File-system builtins (`repo_check`, `roots_guard`'s `check`, `w_root_check`, `handoff_turn_api`, `jsonc_bytes`'s row appender, `w_proc_4`, `w_fs_2`, `w_enc_paths`) work in
  a temp folder of their own and remove it.

The runner is `tools/vectors-check --helper cmd=<argv prefix>` (as `tools/helper-replay` takes
it; tests: `tools/lib/test_vectors_runner.py`): it sends each file's lines and compares, and
counts a `not yet ported` error as not run (`--all-ported` makes it fail). It reports a line with
a `ruling` mark apart from the others, as `RULING <question id> <file> <id>: same|differs`, and
such a line does not fail the run until it is ruled on; after the ruling the mark is removed
(copy) or the line is rewritten (fix). A `port_fix` line is compared with its `out` like any other:
`perl_out` is for Perl only. Run it on a dev build of the native helper: the release profiles
abort on a panic, so a panicking line would end the whole file.

## Process files

A file with `twin` `process` is not a `__test` builtin. Its runner (R0b's, on Windows) starts the
program under test once per line, with the line's `cmdline` as the whole command line
(CreateProcessW with lpApplicationName = the program and lpCommandLine = the text; Python's
`subprocess` on Windows passes a string `args` unchanged and `executable` as lpApplicationName),
and compares the arguments the program read with `out.argv`. The program is the native helper (in
test mode, a way to print its own argv that R0b names) and, from RW, the Windows entry (the stub
of tests/launcher/SPEC.md §11 writes its arguments with `STUB_DO=argv:<file>`, argv[0] aside).
Lines with another `os` than the runner's are NOT RUN; on unix every `w_enc` line is NOT RUN (a
unix program gets an argv, not a command line). tools/vectors-check skips the file, as it skips
every row whose `twin` is not `yes`. No Windows run yet.

## Open rulings

Open questions that some Perl lines pin (`ruling` on the line). Until they are ruled on, the
native helper may copy Perl or not; a runner reports these lines apart. None is open now.

| Id | Question | Lines |
|---|---|---|

## Settled rulings

Questions that are ruled on (or settled in the code where the question is technical and
the answer copies Perl). Their lines carry no `ruling` mark: they bind the native helper like
any other line.

| Id | Ruling | Lines |
|---|---|---|
| T11-Q1 | Copy (fixing it waits until the Perl helper retires): `jsonc::decode` takes the surrogate bytes `ED A0 80` as Perl's lax `utf8::decode` does, and `encode_bytes` writes them back, which is not well-formed UTF-8. The same lax test is `util::text`'s, so it also picks a regex span line's mode: it takes surrogates, code points past U+10FFFF and Perl's 5- to 13-byte forms (`regex-spans/README.md`, `decoded`). | `json_roundtrip` `edge:cesu_surrogate`; `regex-spans/inputs.jsonl` `edge/surrogate`, `edge/above-unicode`, `edge/perl-5byte`, `edge/perl-6byte` |
| T11-Q2 | Copy (fixing it waits until the Perl helper retires): a number past the double range (`1e400`, `-1e400`) decodes to Perl's infinity and encodes as the string `"Inf"` / `"-Inf"`, so a number becomes a string. | `json_roundtrip` `edge:inf`, `edge:neg_inf` |
| T11-Q3 | A lone surrogate escape (`\ud800`-`\udfff` outside a high-low pair) reads as U+FFFD in every JSON reader (`tests/contract/cli.json` port_fixes PF-12). This is jsonc::decode's reading, which the lines pin; Perl's other two readers stay as they are (`watch::json` writes the surrogate's bytes `ED A0 80`, `skills::util::json_decode` keeps the surrogate character), and the native helper, which has one decoder, reads U+FFFD at their sites too (`PORT-DEBT.md`, scenario `pf-lone-surrogate-readers`). U+FFFD merges distinct keys: `{"\ud800":1,"\udfff":2}` reads as one key, `{"�":2}` (`edge:lone_keys_merge`), the later value winning. The same option reads the correct letters next to such an escape correctly where Perl does not: port fix PF-13 ("Port fixes" below). | `json_roundtrip` `edge:lone_high`, `edge:lone_low`, `edge:lone_low_max`, `edge:high_then_a`, `edge:lone_keys_merge`, `file:tests/helper/cases/core/R-1-json-codec/lone-surrogates.json`; `file:tests/launcher/cases/argv-non-ascii.json` holds lone escapes too |

## Port fixes

Rulings that have the native helper answer otherwise than Perl here (`tests/contract/cli.json`
`port_fixes`, each with a `PORT-DEBT.md` row). Their lines carry `port_fix`: `out` binds the native
helper, `perl_out` records Perl.

| Fix | Ruling | Lines |
|---|---|---|
| PF-13 | T11-Q3 option (A): correct accented letters next to an escape are read correctly. In a document that is not UTF-8 as a whole, a string's raw bytes are read as UTF-8 when they are well-formed UTF-8, else as Latin-1, also when the string holds an escape at U+0080 or above. Perl reads them as Latin-1 there (the document `["é","é\udcff"]` with its first é written as the one byte E9 and its second as C3 A9 gives `["é","Ã©�"]`): `chr` of the escape turns the string into characters, so `encode_bytes` no longer reads its bytes as UTF-8. | `json_roundtrip` `edge:escape_keeps_utf8`, `edge:escape_keeps_utf8_e9`, `edge:wide_beside_raw_valid_escape` (an escape past U+00FF) |

## Not pinned

- `jsonc::encode` in character mode (the SessionStart hook output, `ident`, the sidecar hash,
  frontmatter values: `plugin/helper/cmd/hook.pl`, `cmd/ident.pl`, `lib/sidecar.pm`,
  `lib/frontmatter.pm`). For byte strings it differs from `encode_bytes`. Its cases belong to
  R0b's jsonc step or to the golden replay, which compares those subcommands' outputs.

## Facts for R0b found by the vectors

- `jsonc::decode` accepts the surrogate bytes `ED A0 80` (Perl's `utf8::decode` is lax), and
  `encode_bytes` then writes them back, which is not well-formed UTF-8
  (`json_roundtrip` `edge:cesu_surrogate`, written as `$b64`; settled as T11-Q1: copy).
- Numbers print with `%.15g`: `123456789012345678901234567890` → `1.23456789012346e+29`,
  `-1.25e-7` → `-1.25e-07`; integers up to 2^64 - 1 stay exact; `1e400` decodes to Perl's
  infinity and encodes as the string `"Inf"` (settled as T11-Q2: copy).
- `jsonc::decode` reads a lone `\ud800` or `\udc00` escape as U+FFFD; `watch::json` and
  `skills::util::json_decode` keep the surrogate, written as its bytes. The native helper reads
  U+FFFD everywhere (settled as T11-Q3).
  An escaped pair joins in either hex case, up to `􏿿` (`edge:pair_min`,
  `edge:pair_max`, `edge:pair_upper`, `edge:pair_upper_low_digits`).
- `-0` and `-0.0` encode as `0`.
- Nesting: 513 levels still decode (`edge:depth_512`, `edge:depth_513`) and a 514th is refused
  with `json: nesting too deep at <offset>` (jsonc.pm `_value` dies when the depth passes 512).
  The offset is where the 514th value is read, not the depth: in an array after the white space
  that follows `[` or `,`, in an object right after the `:` (before any white space); it counts
  characters when the input is UTF-8. So 514 unspaced `[` give 513 (`edge:depth_514`), `[ ` x 514
  gives 1026 (`edge:depth_514_spaced`) and `{"a":` x 514 gives 2565 (`edge:depth_514_objects`).
  The native decoder copies the limit and the offset (root decision ROOT 3; a
  `PORT-DEBT.md` row keyed ROOT 3): serde_json's own limit is 128, so it uses `unbounded_depth`
  with a depth counter in its wrapper that reports the offset.
- In a document that is not UTF-8 as a whole, each string, keys included, is read on its own:
  as UTF-8 when its bytes are, else as Latin-1 (`edge:mixed_values`, `edge:latin1_key_utf8_value`
  and their mirrors). A whole-document Latin-1 fallback gives other answers. Perl keeps this rule
  only for a string without an escape at U+0080 or above; with one, it reads the string's raw
  bytes as Latin-1 (`perl_out` of `edge:escape_keeps_utf8`). The native helper keeps the rule there
  too (port fix PF-13, above).
- `-9223372036854775808` stays exact; `-9223372036854775809` (below the 64-bit range) becomes
  the float `-9.22337203685478e+18`.
