# Call records (`store-call-record/1`)

**Port history.** Commit hashes written in this file name release commits of this line or
commits of the port's local archive, the port branch r0b at 3263e992. The port's later work is
part of the port commit and is named by what it did, with no hash; see PORT-DEBT.md, Port
history.

A call record is one helper call made through the launcher, kept so that any helper (the Perl
helper, a native binary, an interpreter and its script) can be run on the same input, on any
OS, and its result compared byte for byte (the port's call records, normalizer and recorder).
`tools/lib/callrec.py` reads and writes records, `record.schema.json` is their schema (checked
before every write), `tools/golden-record` makes them from the test suite and
`tools/helper-replay` replays them.

## Where records come from

- **Golden records.** `tools/golden-record` builds a test build of the plugin
  (`tools/build --test-build`: only its launcher carries the call recorder; the shipped
  launcher has no record mode), runs `tests/helper/run.pl --record` on it, and turns the raw
  captures into records under `tmp/golden/` (git-ignored: a build output, made again on any
  unix machine with Perl). They hold fixture content only. run.pl marks its record folder
  `.store-record-dir` before the first call: the recorder's `STORE_RECORD_DIR` mode takes no
  other folder (not a new or an empty one), so a stray `STORE_TEST_MODE=1` and
  `STORE_RECORD_DIR` in a hook's environment record nothing. run.pl records each helper call it
  makes (`calls.tsv`: tag and state) except a step with `kill_after_ms` (`not-recorded:kill`), a
  call that names the runner as Claude Code (`runner-parent`) and the runner's own self-test
  calls (`runner-self-test`: AT-RN-01..05's `hsa`, `hsb` and `hsc`, whose case folder holds what
  no record may name). A helper call is a step's `argv` call, or an `exec` step whose argv[0] is
  a launcher run.pl staged (by identity: the stage, a manifest or consent copy, the `--helper
  cmd=` program) or a case's own copy of one (a plain file with a staged launcher's bytes:
  AT-PK-03-store-word's and D-18 B8's `cp -R $PLUGIN` copies under the quoting roots). Such a
  copy is counted and recorded, and still runs in the OS write sandbox like any start of the
  case's own files; a stub named like a launcher, or a shell that runs one, is no call. From
  `164c54bb` (a helper run known by its launcher's identity) until
  `5c660d82`, run.pl did not count a case's copy at all, so recordings made in that span (d6)
  lack those 7 calls. Only a recorded call's run may write the record folder, whether its
  launcher runs in the OS write sandbox or not (AT-WF-01's stage_overlay launcher). A recorded
  call that is not recorded leaves a store-raw-capture/1 note with `unrecorded` and its `tag` at
  `STORE_RECORD_FAULT`, a file in the case folder (the record folder may be what the call cannot
  write) that run.pl moves to `raw/unrecorded-runner-<tag>.json`: the launcher's `no-perl` (no
  perl to record with), or the recorder's `recorder-failed` with `why` (its set-up or its capture
  failed). golden-record prints each call not recorded with its reason (`not recorded: call
  <tag> (<reason>)`). A `no-perl` call counts as not recorded; any other note keeps the call
  recordable, so it fails as `MISSING record for call <tag> (the call's note: recorder-failed:
  <why>)`. Since `c71c387f` run.pl --record gives the recorder its own perl
  (`STORE_RECORD_PERL`): the recorder never starts the perl a call finds on PATH (AT-P-13's
  stand-in counts its starts), so a golden run has no `no-perl` call (AT-P-13's steps 19, 21
  and 23, whose PATH perl cannot start, are recorded), and only the session recorder can still
  leave one. The recorder also runs with `PERL_BADLANG=0` (no locale warning of its own on the
  call's stderr, PF-10) and runs the call under the umask it was started with (`2e157ae5`;
  before it the call inherited the recorder's 077). A case's records sit in
  `records/<nnn>-<case>/<step>-<k>.json`, where `<case>` is the case id with each character
  Windows refuses in a file name (`" * : < > ? | / \`, control characters), each `%`, and a
  trailing dot or space written as `%XX`: the records go to Windows as an artifact (the
  Windows CI workflow) or a copy (the kit on a Windows PC). The record itself keeps the full id.
  This is the test data's folder encoding (`callrec.windows_safe`), not the helper's W-FS-5
  name rule: the helper follows `tests/vectors/w_fs_5.jsonl`, which escapes a device name's
  first character and only the last trailing dot or space (`CON` gives `%43ON` there, and
  `name..` gives `name.%2E`; here they give `CON` and `name%2E%2E`).
  Older recordings used the raw id, `:` and `/` included.
- **The recording's own trees.** Before the suite starts, golden-record writes
  `recording.json` (format `store-recording/1`) next to `records/` and `blobs/`: `commit` (the
  checkout's HEAD), `dirty` (the paths of `plugin/` and `tests/fixtures/` that differ from it),
  and `plugin` and `fixtures`, each `{digest, files}`: every regular file of this repo's
  `plugin/` (the tree stock Perl runs) and `tests/fixtures/` (the tree the cases read through
  `$FIX`) by its `/`-separated path, with `sha` (its bytes are in `blobs/`), `exec` (the owner's
  execute bit) and `mtime_ns`; `.DS_Store`, `node_modules` and `__pycache__` are left out. The
  digest is the sha256 of one `<path>\t<x or ->\t<sha>` line per file in path order: paths,
  bytes and exec bits, not mtimes. Where the OS reports no execute bit (Windows: CPython sets
  it only for `.exe`, `.bat`, `.cmd` and `.com` names) a manifest's `exec` is `null`, and a
  replay there takes the pinned bit of a file with the same path and bytes, so a recording made
  on unix keeps its plugin as the reference on Windows. The suite runs `tools/build
  --test-build` output, rendered from `src/` and `plugin/`: golden-record refuses to record
  when `tools/build --check` fails (GEN files in `plugin/` stale against `src/`), as `plugin/`
  would then not be the tree the suite ran. Files a case keeps beside its `case.json` and passes
  to calls through `$CASE` (`QUEUE_STUB_DIR=$CASE/queue-*`, ...) are not pinned. Recordings older
  than the d4 pair (tmp/golden-d3-r1 and -r2) have no `recording.json`. The reference pair is
  tmp/golden-d8-r1 and -r2 (recorded on the port with 0.1.17 merged, see "Reference pair" below); it, the d7
  pair tmp/golden-d7-r1 and -r2 (`05f12dc1`), the
  d6 pair tmp/retired-d6/golden-d6-r1 and -r2 (`a2d8d490`; no reference after the 0.1.11 merge,
  retired out of the tmp/golden* glob), tmp/golden-d5-r1 and -r2
  (`50b9bf66`; no reference at or after `7ff24a4f`) and the earlier
  tmp/golden-d5old2-r1 and -r2 (`27136655`), tmp/golden-d5old-r1 and -r2 (`df90bcd5`) and
  tmp/golden-d4-r1 and -r2 each have one.
- **Session records.** In a test build, a file `record-calls` in the log folder turns on the
  session recorder (`src/recorder.pl` has its rules). Its raw captures live under
  `~/.cache/<plugin>-recordings/<session id>/`, never in a repository, and are turned into
  records only by `tools/helper-replay --session`, in a temp folder. They hold session content
  and never leave the machine they were made on.

## One record

One line of JSON with sorted keys, so the same record is always the same bytes. File bytes are
not inside the record: each is stored once under `blobs/<sha256>` next to the `records/`
folder. A text blob (no NUL byte) is stored with placeholders, like the record.

Byte strings (arguments, environment values, paths, link targets) are a JSON string when the
bytes are valid UTF-8, else `{"hex": "..."}`.

| Field | Meaning |
|---|---|
| `format` | `store-call-record/1` |
| `id`, `case`, `tag` | `<case>#<n>/<step>/<k>` for a golden record (case number, step, caller; a `p` suffix marks a parallel step); `session#<t0>-<pid>` for a session record |
| `source` | `golden` or `session` |
| `launcher` | the launcher path the call used |
| `call` | the arguments after the launcher. A session value the recorder withheld is `{"withheld", "raw_sha"}` |
| `hook` | the call was `hook <Event>` |
| `cwd`, `env` | working folder and environment (all of it for golden records; an allow list without secret-like names for session records) |
| `seams` | the `STORE_TEST_*` variables in force |
| `clock` | `elapsed_ms`; `t0`, the call's start in whole epoch seconds (an entry's mtime is `t0 + mtime_rel`; missing in the oldest records); and `now` / `tz` when a test seam fixed them |
| `stdin`, `stdout`, `stderr` | `{"sha", "size"}`; `{"tty": true}` when stdin was a terminal; `{"raw_sha", "size", "blob": false, "withheld"?}` when the bytes were not kept |
| `exit`, `signal` | exit code (a hook through the launcher always exits 0), and the signal that ended the call |
| `helper` | which helper the launcher picked: `selected` (`perl`, `native`), `reason` (`STORE_NATIVE_FALLBACK`), `target` |
| `tmp_name` | golden records: the last part of `$TMP`'s path (run.pl's `c<N>`); a replay ends its own temp folder with it, since the helper names a bucket after its working folder's name |
| `runner` | golden records: the test runner that stood in for Claude Code, `pid`, `lstart` (its start time as `ps -o lstart` prints it in the case's zone, UTC for a case with no `tz`; the raw map names that zone as `LSTART_TZ`) and `start` (the same in epoch seconds); the helper writes them into rows and file names as numbers, which placeholders do not cover |
| `vars` | how each placeholder is found on the replaying machine (below) |
| `lens` | each placeholder value's length at record time (the replay pads `$TMP` to the same length, so path lengths inside outputs match) |
| `roots`, `scope` | the folders whose files the record lists; `scope` limits a session record's log folder to that session's own entries (`<sid>` and `<sid>.*`). Only a session id shaped like Claude Code's (a UUID) gets a session folder and the log folder; a call with any other id (a `--sid` the helper may refuse, or one naming a global log-folder entry such as `evidence-index.tsv`) is recorded under `unknown/` with no log folder listed |
| `pre` | every entry under the roots before the call: `path`, `kind` (`file`, `dir`, `link`, `other`), `mode` (`0644`), `mtime_rel` (seconds before the call), `dev` and `ino` (the device and inode numbers, from all but the oldest recorders: which file a stored inode names), and for a file `size`, `sha` and, in a golden record, `raw256` (the sha256 of the bytes as the call saw them, before placeholders: which file a digest in an output names), for a link `target`, for an `other` entry `other` (`fifo`, `socket`, `char`, `block`, `unknown`; missing in records made before the recorder named it), and `live`: true on a *.pid JSON record whose process ran with its start when the call was recorded (src/recorder.pl mark_live): a replay starts a stand-in, leading its own process group, and writes its pid and lstart into the restored file; if the call leaves that file exactly as the replay wrote it, the walk takes the recorded bytes (AT-RS-14#56); a file the call rewrote or removed is compared as it is |
| `post` | `changed`: entries created or changed by the call (a new inode at a path is a change, even with the same bytes; so is a file, not a folder, whose mtime alone moved: written in place with the same bytes); `removed`: paths gone after it |
| `flags` | `concurrent` (the call ran beside others: replayed by the scenarios, not alone), `partial` (some bytes were not kept), `mtime_exact` (the recorder kept each mtime's fraction, Time::HiRes, its raw capture's `recorder.hires`: every `mtime_rel` has it, 6 decimals, and an unchanged mtime means the call did not write the file; records made before it have whole seconds), `plugin_in_state` (the call ran a plugin copy inside its own tree), `tmp_in_repo` (the case's temp folder lay under the repo's git-ignored `tmp/`, run.pl's `tmp_base: "repo"`), `transcript_not_recorded` (a session hook whose input names a `transcript_path` or `agent_transcript_path` outside the recorded folders, or in the log folder outside the session's scope), `withheld_input` |

An entry without its bytes has `blob: false` and `raw_sha` (the hash of the unsubstituted
bytes), plus `big` (too big to hash), `unreadable`, or `withheld`:
- `stash`: a file under a `pending/` folder in a session recording. Stashes may hold an
  unredacted summary, so only their hash and size are kept;
- `deny-name`: a session file whose name the plugin never copies: its deny list
  (`secrets::denied_name`, `secrets::never_copy`: `.netrc`, `*.key`, `.env*`, `history.jsonl`,
  `*.har`, transcripts and the rest) or one of the user's `NAME:<glob>` rules (where the plugin
  reads them). Only its hash and size are kept, whatever its content;
- `secret`: the plugin's own secret scan found a rule in it, any rule, HARD or WARN, the
  user's own `secret_extra_rules` included where the plugin has them (session recordings). The
  scan reads the bytes as given and, when they hold JSON string escapes, with the escapes undone
  level by level until nothing changes, at most eight levels (a `"password": "..."` quoted
  inside hook input). Every rule but `high-entropy` and `cloud-key-bare` reads that text as it
  is; all rules read it once more with the call's own folders (TMPDIR, HOME, the log folder, the
  handoff and disposable roots, the cwd, the plugin, and their real paths) written as
  placeholders: a macOS temp path matches the high-entropy rule, `$SYSTMP/...` does not, a bare
  token or base64 key in the same text still does, and so does a token any other rule describes
  (a HARD token, a password pair) inside a folder name;
- `no-scan`: the scan failed on this value, so nothing was kept;
- `budget`: the call's blob budget (32 MiB per session call) was spent, or storing the blob
  would have taken the recordings past their cap.

The cap (`cap_mb` in `record-calls`) is kept under the recordings' lock: a call checks the
counter when it starts (at the cap: not recorded, and one `recorder_capped` row in
`recorder.log` per cap value, however many calls start at once), and each blob's bytes are
added to the counter before the blob is written. Calls at once therefore go past the cap by at
most their raw captures. A lock that cannot be opened (a link planted as `.lock`) means the
call is not recorded.

A session call is not recorded at all (it runs as usual) when the scan cannot run: no plugin
scan or deny list; a plugin that reads the user's `secret_extra_rules` whose settings do not
resolve, or whose rule list is not the spec's rules plus every HARD/WARN rule the settings parse
from the user's value, or whose `NAME:<glob>` rules do not parse into patterns (the recorder
applies them to the files it lists, beside the plugin's own deny list); a file the scan runs
that cannot be read (below); or a plugin that does not read them while the user has set some (`CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES`, or any
`pluginConfigs` entry's options in `${CLAUDE_CONFIG_DIR:-~/.claude}/settings.json`, a leading
`~` in `CLAUDE_CONFIG_DIR` expanded, or `~/.claude/settings.json`; a settings file that cannot
be parsed counts as set). It is not recorded either when one of the capture's own
paths and names holds a secret by the same scan: the launcher path, `cwd`, the folders of
`map`, a manifest path or link target, the helper note.

The scan is best effort, like every pattern scan: a secret no rule describes (a password
written in words, "my db password is ...", a URL-encoded one, or a lowercase 40-hex key) is
stored, and so are two kinds a rule does describe: one under more than eight levels of JSON
string escaping, and a `high-entropy` or `cloud-key-bare` token that is part of one of the
call's own folders (a cwd such as `proj-<random token>`): the folder's placeholder masks it
away, so the call is recorded with it. Hook input carries assistant messages, compact
summaries, custom instructions and tool input word for word, so a session recording can hold
any secret said in the session that no rule matches.

A value that passed the scan is remembered in the session folder as an empty file
`passed/<name>`, the name an HMAC-SHA256 under the session's key of the scan policy, the rule
set (the user's own rules, `NAME:<glob>` ones included), the scan's code, the call's masked
folders and the value's sha256. The scan's code is a digest of every helper lib file the scan
loaded (`secrets.pm`, `spec.pm`, `settings.pm`, `util.pm` and the rest), the spec JSON, the
launcher (which carries the recorder's own masking and unescaping) and the perl version. A
later call skips the scan only for a value whose name, under its own rules, code and folders,
is there. So a value is scanned again after any of: a rule change (a settings edit, a plugin
upgrade or downgrade), a change to any of those files (an edit in place, a rebuild, a `git
pull` of the plugin), another perl, a recorder policy change, or other folders masked (another
cwd or TMPDIR).

Widening the rules never takes a value out of an existing recording. A blob stored under the
narrower rules stays in `blobs/` (the recorder deletes nothing), the captures made then still
name it as stored, and converting the session (`tools/helper-replay --session`) copies its
bytes. From the first call that withholds it, no new capture names it as stored (not even for a
file the call leaves unchanged), and `recorder.log` in the recordings folder gets one
`recorder_blob_now_withheld` row with the session id and the value's keyed name. Deleting the
session folder is the only way to drop the value. Keyed names mean the rule set and the values
cannot be checked against guesses from a copied folder. The sid-less `unknown/` folder keeps no
verdicts: every value there is scanned every time. Session folders made by earlier recorders
may hold a `.scan-rules` file, which is no longer read.

The recorder makes its files with O_EXCL and O_NOFOLLOW and appends only to `recorder.log`
(O_NOFOLLOW): no final name that is a link is written through, and a blob never replaces an
existing file. Its folders (the recordings root, the session folder, `raw/`, `blobs/`,
`withheld/`, `passed/`, the key folder) are checked when the call starts, and each folder's
device and inode are compared with what that check saw before every file is made or renamed in
it. That narrows a folder swapped for a link while the call runs to the moment between the
comparison and the write; it does not close it. A same-user process racing the call there can
still have a capture, a blob or the counter written into the folder the link points to (a
rename there replaces a file of the same name).

For `stash`, `secret` and `no-scan` (and a withheld `call` or `env` value) `raw_sha` is not a
plain sha256: it is HMAC-SHA256 of the value's sha256 hex under the session's own key, so a
short password cannot be found by hashing guesses. The key (`<sid>.key`, 0600) lives in
`~/.cache/<plugin>-recorder-keys/`, a folder of its own beside the recordings folder, so copying
or moving `~/.cache/<plugin>-recordings` (or one session folder) carries no key. A call without
a session id is recorded under `unknown/` with a key of its own that is never written, so such
calls cannot be linked to each other by their withheld values. The same value has the same
`raw_sha` within one session. `budget` entries passed the scan and keep the plain sha256. A
withheld value keeps its exact `size`, which tells the length of a withheld password.

## Placeholders

Paths inside a record and inside its text blobs are written as `$TMP`, `$HOME`, `$ROOT`,
`$WATCH`, `$DISP`, `$PLUGIN`, `$STAGE`, `$REPO`, `$FIX`, `$CASE`, `$CWD`, `$SYSTMP`, `$TMPENC`,
`$CCTMP`, `$CLAUDE_BIN`, `$TYPES`, and the tokens `$SID`, `$HOST`, `$LSTART1`, `$RUNNER_LSTART`,
`$RUNNER_PID`, and the derived hex words `$SCOPE<n>` and `$MARK<n>`. The longest value wins, a path value matches only up to the end of a path part
(`$TMPENC`, a dash-encoded path, also before a `-`: a folder under `$TMP` continues it as
`-<name>`), and a token only as a whole word. A literal `$` run right before a placeholder name or
value is doubled, so decoding is exact.

`vars` says where each value comes from when replaying:
- `TMP: null`: the replay's own new temp folder;
- an expression such as `"$TMP/home"` or `"$HOME/.claude/handoffs"`: through the others;
- `{"value": ...}`: the recorded value itself (`SID`, the call's own input);
- `{"dash_encode": "TMP"}`: `$TMP` as Claude Code names a project folder after a path;
- `"external"`: the replaying machine supplies it (the plugin under test, this repo, its host,
  the start times of pid 1 and of the runner, Claude Code's temp folder);
- `{"sha8": [part, ...], "real": [i, ...]}` (`$SCOPE<n>`): a load record's scope tag
  (lib/plugver.pm scope: the first 8 hex of the sha256 of its kind and folders joined by
  newlines), each part in placeholder form and the parts listed in `real` read as real paths;
  the converter writes one only for a tag that formula gives from the call's own paths (a
  fixture's fixed `deadbeef` stays literal), and a replay computes it from its own paths, so a
  wrong tag formula stays a difference;
- `{"window_sha256": {"file": path, "offset": N, "max": 256}}` (`$MARK<n>`): the mark of a
  gsd-scan.json cache in the pre-state (gsd.pm _mark: the sha256 of the up to 256 transcript
  bytes before the cached offset), written only when it is that digest of the transcript the
  pre-state holds at `file`; a replay computes it over the transcript as it restores it, so the
  helper reuses the cache as the recorded call did. A recording comparison compares these
  derived vars' expressions between the two records;
- `{"plan_of": [path, ...]}` (`$PLAN<n>`): prune's plan id (prune.pm:466, the first 12 hex of
  sha256 over `<path>\t<size>\t<mtime>\n` of the files, sorted) of an --apply that deleted
  files, and of the dry run before it ("Replay rules": `prune-plan`); a replay recomputes it from
  the files it restored (callrec.plan_vars), on Windows over the helper's own spelling of the
  paths (an MSYS Perl helper's /c/... roots and its HOME, from which it builds the cache state
  folder HT-PR-03 prunes, `$HOME/.local/state/<plugin>/cache`, cachestate.pm base; a native
  helper's W-PATH-1 form; replay_os.plan_spelling).

`$LSTART1` and `$RUNNER_LSTART` get their form in a step's own zone as aliases
(FX-runner-zones), read without zone data for a POSIX fixed offset (`<+03>-3`).

A session record places `HOME` at `$TMP/home` and every other folder through the one that
holds it, else as its own folder under `$TMP`.

No golden record may name an absolute user or temp path (`/Users/...`, `/home/...`,
`/var/folders/...`, `/private/tmp/...`, `/private/var/...`) outside a placeholder, except paths
the repository's own tracked text already names. Session records are
exempt: they never leave the machine.

## Replay rules

`tools/helper-replay` restores the pre-state into a fresh temp folder (each file's bytes, a
second name of the same recorded inode as a hard link, a file the case made unreadable at its
recorded size in NUL bytes up to 1 MiB, a link to a system program the replaying user cannot
write and whose folder they cannot write, and the recorded test runner's pid swapped for the
replaying one's only where a case names its runner: a stand-in `proc/<pid>`, a
`by-pid/<pid>-<start>` record, a load record's `<epoch>_<pid>-<start>_...json` name and the
`<pid> <start>` lines of the file STORE_TEST_PROC_STARTS names), runs the helper and
compares exit code, stdout, stderr and post-state after `NORMALIZE.json`, in bytes and as typed
JSON (a number where a string was recorded is a difference even after masking). JSON (and JSON
lines) is compared three ways: the type at every path, the values after the rules, then the
bytes with only what a rule covers replaced (key order, whitespace, duplicate keys, number and
escape forms, blank lines and the final newline stay as written). Whether the call kept each
file it found as the same file (inode) or replaced it is compared too (a git index as well:
git replaces it only when it takes the optional index lock to refresh a stale stat cache, which
the helper's lib/git.pm runner forbids with GIT_OPTIONAL_LOCKS=0 and its skills runner does not,
so which calls rewrite the case repo's index is part of the behaviour; a call of the git-index
rule's `refresh_calls` (begin, evidence, locate, publish, risk and `measure <handoff>`; not
`measure --compact`, which reads git through lib/git.pm) that replaced an index the recording
kept is not a difference only where stock Perl replaces it too in a replay of the same record:
a restored cache is stale, so Perl's git status refreshes the index of each repo it reads, and
only those. The other way round, an index that a refresh call replaced when recorded and a native
helper leaves alone is no difference: that is PF-1 (tests/contract/cli.json), and whether Perl's
git found it stale is the recording's timing. A replay of stock Perl on the recording's own plugin (the digest in
`recording.json`; for an older recording, this repo's `plugin/` by its path) is that
reference; a replay of any other helper or plugin (a Perl fix in this checkout included) runs
a stock Perl replay of the record to ask, only when such an index differs, on the recording's
plugin tree written from its blobs when this repo's `plugin/` is another. Stock Perl runs as `tools/helper-replay --reference` says: by default the
launcher itself, which Windows cannot start (a sh script: CreateProcess's documented
behaviour, not run on Windows), so on Windows give `--reference
'cmd=<Git Bash's bash.exe> $PLUGIN/scripts/<name>-store'`; with `--reference none`, or a
reference that does not run, such an index is a difference whose note says why), and so is
each file's mode and its
mtime by its class:
written during the call's own run, kept from before the call (the recorded pre mtime, or what
the restore set), copied (a file with the bytes of another file from before the call and
that file's mtime floored to whole seconds: the helper's copies keep the source's CORE stat
seconds, migrate.pl and util.pm copy_new; a copy that kept the fraction, or any other time, is
not one), or set from elsewhere. In a record with
`flags.mtime_exact` (the recorder kept each mtime's fraction) an mtime equal to the one before
the call is kept only. In an older record (whole seconds) a time that fits two classes (a file
written in the second the call started) matches either: that is the common case, not an edge.
In tmp/golden-d3-r1 37,326 of the 51,879 files its 1,065 non-concurrent records list as unchanged
have an mtime from 1 s before the call's start to 1 s after its end, and 1,020 of those records
hold such a file, so there a
helper that rewrites a file in place with the same bytes (the user's settings.json), or skips
a rewrite Perl makes (a lock or offset file), passes in most records (review of c8bd426). The
reference pairs from tmp/golden-d4-r1 and -r2 on ("Reference pair" below) were made with the
current recorder (every record `mtime_exact`) and close it. One exception, by file system
(NORMALIZE.json `noop-truncate-mtime`): the watch cache's save
truncates `$WATCH/<sid>/watch-cache/rows.jsonl` to its own size when it has nothing to add, and
macOS moves the mtime on that truncate while NTFS keeps it. For the three records that do it
(AT-ST-09 b #99/4/1, AT-ST-09 c #101/4/1, F2-4-reconcile-state #137/2/1) written against kept is
set aside for that file only, and only when on both sides the call kept it as the same file with
the same bytes as before; `tests/vectors/w_fs_2.jsonl` holds that save's contract for the
native helper.

- Nothing is written outside the replay folder: a path with a `.` or `..` part, a folder whose
  real path leaves it, or a link pointing out of it stops the replay of that record.
  Folders are made one part at a time, each checked before the next; a link target is
  resolved from the real path of the folder it sits in, and every link is checked again once
  the whole pre-state is written.
- **Replay trusts the record.** The confinement covers the restore only: the replay runs the
  helper with the record's own `env` (`PERL5OPT`, `PERL5LIB` and the rest, as recorded) and,
  for a record whose launcher sat in its own state, that launcher. Replay only records you
  made (golden records from this repo's suite, or your own session recordings);
  a record from anyone else is code to run, not data to read.
- The temp folder is the system's, or for a record with `tmp_in_repo` a new folder under this
  repo's git-ignored `tmp/` (as run.pl's `tmp_base: "repo"`: the publish lint treats system temp
  paths as ephemeral), padded to the recorded `$TMP` length when it can be.
- Mtimes: a call that ran with the test clock (`clock.now`) gets every file at its recorded
  mtime (`clock.t0 + mtime_rel`), so the test clock sees the same ages and cache keys holding an
  mtime match. A printed time equal to one of those restored mtimes is compared as that exact
  instant (the wall-clock rule), so a helper that prints now where it should print a file's
  mtime is a difference, unless that instant is also the mtime of a file the call wrote (the
  second the call started, for most fixtures): a time printed there may be the new file's
  mtime, which moves with the replay, so it keeps the tolerance and printing now there is not
  caught. A call without the test clock gets its mtimes relative to now (the
  ages the real clock saw), and a printed mtime there is compared like any real-clock time:
  the same offset from the call's start, within the rule's tolerance, so printing now in place
  of an mtime written within that tolerance of the call's start is not caught there.
- Inodes: a restored file is a new file. A JSON member `ino` or `inode` in a restored file that
  holds a recorded entry's inode (a number, or `"dev:ino"`) is rewritten to the restored file's,
  so the helper finds the files it recorded unchanged (records whose entries carry `ino`).
- A record is skipped, with its reason, when it ran beside other calls (`concurrent`), when a
  session input was withheld, when a file it could read was kept without its bytes, or when a
  session hook's input names a transcript the recording does not hold
  (`transcript_not_recorded`; reason `transcript-not-recorded`). The recorder lists only this
  session's files in the log folder; the transcript Claude Code writes in the `projects/`
  folder of its config folder is outside it, and the helper reads it (Stop, PostCompact, the
  reconcile pass), so such a replay would compare a call that found no transcript with one
  that read it. In a real session every hook names one there and is skipped; the mod's calls compare.
- A file kept without its bytes on purpose (`withheld`) is compared by presence, kind and mode
  only.
- An `other` entry recorded as a FIFO (or with no `other` field, from an older recorder) is
  restored as a FIFO where the OS has them, with its mode and mtime; a socket or device stops
  the replay of that record (a FIFO in its place would block an open that failed at once).
- `$LSTART1` and `$RUNNER_LSTART` are `ps -o lstart` texts, local time: the replay makes them in
  the record's own `TZ` (its `env`; the host's zone when it sets none), the zone the helper reads
  them in. Made in the replay's own zone they would be an hour or more off on a host in another
  zone, or on the same host after a DST change (a live session would read as `start-differs`).
  The record's `runner.start` (epoch seconds) is the runner's start. run.pl writes the zone it
  made `$RUNNER_LSTART` in (the case's `tz`, UTC for a case with none) into each case map as
  `LSTART_TZ`, and the converter reads the text in that zone, which gives the same instant in any
  converting zone; golden-record's `runner.json` (taken from `ps` under `TZ=UTC` while the
  recording ran) gives the same value when its pid matches and its text or instant does. Only
  raw captures from a run.pl before `LSTART_TZ` that have no matching `runner.json` are read in
  the converting machine's zone, which is right only in the recording host's zone, and
  golden-record prints a NOTE with their count. Before that change every case whose zone was not
  golden-record's own (`Etc/GMT-3`) got that guess, so 76 records of a full recording (d5's
  included) have a `runner.start` off by the recording host's UTC offset; none of d5's holds that
  start in a path or blob. The replay takes its own start under `TZ=UTC` too. Since the 0.1.11
  merge the record map's `LSTART1` and `RUNNER_LSTART` are in the case's zone (the step's `tz`
  set before step 1; a `host_zone` POSIX form where the host lacks the zone), and `LSTART_TZ`
  names that zone; `%V`'s own entries are in the runner's zone (the release's
  `runner_start_vars`).
- Real-clock times: the wall-clock rule keeps each time's zone as written, except that a zone
  equal to the offset the record's own `TZ` has at that instant is compared as
  `<tz-offset:FORM>`: a DST zone (AT-TS-03 under America/New_York and Europe/Berlin) prints
  another offset after a DST change, and that is not a difference; a zone that is not the
  record's is. A zoneless `YYYY-MM-DD_HH-MM-SS` stamp's instant is read in the record's `TZ`
  too. Every golden record sets `TZ`; a session record has it only when the session did, and
  without it no zone is `<tz-offset>` and a zoneless stamp is local time read as UTC, so its
  real-clock times differ after a DST change or on a host in another zone (not yet handled:
  the session recorder does not store the recording host's zone). A zone needs this machine's
  zone data (Python's zoneinfo): a fixed zone (`UTC`, `Etc/GMT-3`) does not, a DST zone does.
  Where it is missing (Python from python.org on Windows without the `tzdata` package) the
  replay and `--compare` print a NOTE naming the zones and how many records ran under them;
  for those records a DST zone's offset is compared literally and a zoneless stamp is read as
  UTC (AT-TS-03's three DST records fail after a DST change there).
- Given times: in a replay a time the call was given (its stdin, arguments, environment or
  pre-state hold that text) keeps its literal, so a helper that writes now where it should copy
  it is a difference. A given time inside the recorded call's own run (from `clock.t0`, or the
  start of t0's minute for a form without seconds, to 1 s after its end; a zoneless
  `YYYY-MM-DD_HH-MM-SS` stamp read in the record's `TZ`) is compared as a real-clock time
  instead: the recorded helper may have read the same second fresh (HT-HC-01, HT-PB-03). Only
  the text as given is pinned: a given time the helper prints in another form is compared as a
  real-clock time.
- Timing-dependent records: AT-E-02 #13/2/1 copies six 9 MB evidence parts against sweep.pm's
  real-clock budget. Since `27136655` that step sets main's test seam
  STORE_TEST_SWEEP_BUDGET_MS to 600000, so in records made from then on parts 1 to 5 are copied
  on any host. Part 6 is `ref-only` at evidence.pm's 50 MB cap in the d5 and d6 pairs ("Reference
  pair" below), both recorded before the 0.1.11 merge, and `withheld` in records made after it
  (rules over-total, by the 50 MB `evidence_total_max_mb` default since SK-5, 2aed6680; `TOTAL
  copied=5 dup=0 ref_only=0 redacted=0 withheld=1 referenced_budget=0`); d7 must show it
  withheld. Records made before `27136655` (the d3, d4 and d5old pairs, a kit's `tmp/golden-r8`) ran the step
  against the 8,000 ms budget with no seam (the d3 pair in about 6.1 s, the d5old pair in 8.7 and
  8.6 s, over it). On a slow or loaded host that budget runs out and the helper answers
  `referenced-budget` where such a recording copied. NORMALIZE.json's `timing` rule names the
  record and judges it by the budget its call ran with: the rule's 8,000 ms, or, when the
  record's env sets the rule's seam (STORE_TEST_SWEEP_BUDGET_MS, read as sweep.pm reads it: under
  STORE_TEST_MODE=1, 1 to 7 digits, no leading 0), that value (helper-replay `record_budget`).
  After a replay that itself ran at least that budget (timed on the monotonic clock from before
  the helper's process starts to its end, so it bounds the helper's own budget clock), the record
  is printed as `TIMING`, counted apart from pass and fail, only when every difference is what the
  budget running out explains (the sweep rows from the first `referenced-budget` one on, the TOTAL
  line, those parts' copies, MANIFEST.tsv and evidence-index.tsv rows and the sweep_evidence
  counts); any other difference, or any difference after a shorter replay, is a plain failure.
  With `--jobs` above 1 a TIMING record is replayed again alone. On the recording Mac a d3
  record went either way: the stock Perl replay of it took about 8.1 to 8.4 s in most runs
  (TIMING), and passed in two full replays (TZ=UTC and America/New_York, the review
  of c8bd426). In a TIMING run what its turned parts would show (evidence.pm's 50 MB total cap on
  part 6) is not checked. A record made with the seam is never TIMING, for any helper under test:
  the replay hands the helper the record's env, the seam with it, and a call is stopped at the
  60 s cap long before 600,000 ms, so a helper that ignores the seam, or honours only part of it
  (min(seam, 8000)), and runs out FAILs on any host, a slow one included (an integration
  finding: the rule's earlier fixed 8,000 ms excused such a helper on a host where the
  replay took 8 s or more). AT-E-02's third step (#13/3/1, from `9c04d9e1` on) sets a 300 ms
  budget on purpose and is `referenced-budget` for both its files on any host; the rule does not
  name it. Run replays alone (no other replay, recording or test suite beside them).
- Times: every record whose call ran prints a `TIME <record>: started <UTC time to the ms>Z;
  call <ms> ms; spawn <ms> ms; <result>` line, whatever its result: the call's time from its
  process's start to its end (the span the 60 s cap bounds), and the time its process took to
  start, both on the monotonic clock, so a slow call shows on a passing record too and a slow
  process start is told from a slow call (on Windows HT-RE-01#213/4/1 printed only
  `replayed in 202804 ms`, a wall-clock total over the process start and a lock, on its FAIL
  line). A record replayed again (a TIMING one beside other jobs, a timeout under an MSYS
  helper) prints a TIME line for each run. `-v`'s `(replayed in N ms; recorded M ms)` line gives
  the whole span, process start included. The line also gives the replay tool's phases
  after `spawn`: `restore`, `walk`, `encode`, `define`, `prime`, `compare` and `clean`, then
  `record`, the record's whole span in the replay process. These are wall-clock times within one
  job, so under `--jobs N` (threads of one process sharing the interpreter lock) each phase
  includes waiting for the other jobs. `record` minus `call`, `spawn` and the phases is
  per-record overhead outside them (a median of about 55-60 ms on the Mac).
- The runner's pid: a replay's runner (the helper's Claude Code stand-in: the replay process, or
  its MSYS stand-in) has an OS pid of this run, which can be a number the record holds (a pid of
  the recording's helper in a pre-state row, a byte count in a file). Then the runner rule would
  read that number as `<runner-pid>` on the replay's side only, and a process the record has as
  ended would be alive. A gate's one failure was that: `HT-LT-05 (CR-F9)#202/8/1:
  ... $[6].pid: <n> vs '<runner-pid>'`, the pre-state row of the recording's step-6 helper,
  and a replay process with that same pid (it passed alone, with another pid). Such a
  record is replayed by a fresh helper-replay process of its own, whose pid differs, and its
  TIME line says so (`replayed in a fresh process: ...`); three fresh processes that clash too
  make it a FAIL that names them. A record clashes where the runner rule reads the pid in a
  text the replay compares (a whole word for 4 digits or more, else after `pid:`, `pid-exit:`,
  `pid=` or as a JSON pid member): its argv and cwd (compared through the paths rules), its
  stdin, stdout and stderr, the paths and link targets of its pre- and post-state (the post
  manifest holds the pre-state's paths) and the contents of its post-state changes. It also
  clashes where a pid stands in a text the call is given (those inputs, its env values and its
  pre-state contents): a JSON `pid` or `*_pid` member, a line that starts `pid: N`
  (`claude_pid: N`) or `Leftover: N ·` (a handoff's leftover process, which inventory probes), a
  `pid:N`, `pid-exit:N` or `pid=N` token, a `by-pid/N-<start>` name, and a whole text that is the
  number (a pid file, an argv word, an env value) or starts `N:` (STORE_TEST_CLAUDE_PID's
  `<pid>:<start>`). Any other number in a text that is only given names no process and is no
  clash: an env value is compared literally, and an unchanged pre-state file is skipped by its
  sha (a file the len-shift rule's `texts` name is compared even then, so it counts as
  compared). AT-ST-13 (BD-4 agent output always withheld, sweep)#105/2/1's pre-state `x.output`
  holds `line N of fixture task output` for every N from 1 to 5000, and while every number there
  counted, every runner pid of 5000 or less clashed, so on a host whose pids had wrapped into
  that range the record and its three fresh processes all
  did. The part of that text the call copies into its evidence (and its stdout's date) is
  compared and still clashes: 41 pids of 2 to 5000 for that record. A call whose own pid (the
  helper's, which the launcher execs) is a pid the record's inputs hold where a pid stands (the
  forms above; the runner rule never reads that pid)
  is run again, up to three times (`replayed again: ...` on the TIME line), since the pid rule
  keeps a given pid literal where the recording's fresh pid reads `<pid>`. Not covered: the pid
  of a process the helper starts (git, a queue command) that it writes into a row, and under an
  MSYS helper the call's own MSYS pid (the replay sees only its Windows pid).
- Case needs: a record whose case needs `darwin` or `nocase-fs` (case.json `needs`, which
  tests/helper/run.pl skips on a machine that lacks them) is printed as `N/A` on such a machine
  and counted apart: AT-P-14 and CR-F5-repo-roots-case on Linux. So is a record whose own step
  needs `ps-lstart` (a step's `needs`, which run.pl checks as it reaches that step) when the
  helper under test is an MSYS one on Windows and its runtime's `ps -o lstart=` reads no start
  time (asked once per run; P-W7: Git for Windows' ps exits 1, `unknown
  option -- o`): HT-WA-03 #221/1/1 ("reused") and #221/5/1 ("guard pid reused"), which
  the replay-perl step failed on Windows (`exit 0 vs 10`, `exit 12 vs 10`) and its perl-suite skipped.
  A native helper (GetProcessTimes) and any helper on another OS run them, as run.pl counts the
  need met there.
- Inode members: the restore rewrites the `ino`/`inode` members of restored state files to the
  restored files' numbers, so the helper sees the same files. When those numbers have fewer or
  more digits than the recording machine's (tmpfs on Linux against APFS's 10-digit inodes and
  8-digit device), the restored files change length, and a byte total over them can change:
  AT-M5-07 #61/6/1 prints `logs 35 KB` where it recorded 36 KB (its $WATCH holds 36,379 bytes,
  27 above the 35/36 KB line, and 84 digits of stored inode members). A known replay limit, not
  a platform difference.
- `masked-width` (NORMALIZE.json): the log folder's byte total (`watch_mb.mb` in the offsets and
  the gsd state) may differ by, for each of pid, ino and dev, and for each number of a flat
  checkpoint_ms or watch_mb object (`objects`: real-clock checkpoint durations written into the
  classic log and the checkpoint file, and the earlier total's own float text), the widths those
  members take more on one side than on the other, file by file (the difference of each file's
  summed widths, so widths in two files do not cancel out), and never more than the larger
  side's count times the spread of widths either side holds. A session replay pads its `$TMP`
  so that its `$HOME` keeps the recorded length.
- `report-zip-duration` (zip-members): a report zip (`**/afk-compact-report-*.zip`) is compared
  member by member: names, order, header fields (`ZIP_INFO`: date and time, method, the
  external and internal attributes, the creating system, both version fields, the volume, the
  flag bits, the extra field and the comment) and bytes equal, and every member's stored
  (compressed) bytes too, which watch/bundle.pm writes deterministically (STORE, or RawDeflate at
  level 9); only manifest.json's one top-level `ms` (how long the export took on the real clock,
  watch/export.pm:1051) may differ, a whole number of at least 0 (in a replay at most the call's
  run time), and manifest.json alone is compared by its decompressed text, since its stream
  changes with that duration.
- `load-drain-batch` (drain-subset): a drain takes the first entries readdir gives of a moved
  folder (plugver.pm:323, util.pm:467; an order nothing specifies). In
  `.sessions/loads-drop/<x>` the two post-states may differ in which entries are left and which
  went back to `loads/`, when both took as many, put back as many, and gave each entry both took
  the same fate (V013-VS-08 step 8). An entry only one side put back must hold its own pre-state
  record of that name moved (the same bytes, mode and inode, exactly its mtime), and an entry
  only one side left must be as it was: neither is paired with the other side's. On a replay's
  actual side the pre-state is what the restore wrote: callrec.restore's info holds each
  restored path's kind, dev, ino, mode (as the walk writes it, `0600`), mtime and raw256.
- `prune-plan`: a dry run whose printed plan a later --apply of its case takes, and whose own
  pre-state entries of the files that apply deleted hash to it, gets that `$PLAN1` (HT-PR-01
  step 9, HT-PR-03 step 1). Its plan is compared as it is and recomputed by the replay; other
  dry-run plans are set aside as the same word twice.
- The wall-clock rule's process start time takes `ps -o lstart` as the helper keeps it, every
  run of spaces made one (identity.pm _read_start): one space before a one- or two-digit day;
  ps's padding or wider spacing is a difference, and so is a weekday that is not its date's (an
  RFC 2822 time's too).
- The moved mtime class: a file with the bytes, exactly the mtime and the inode (and device) of a
  pre-state file whose path is gone after the call is a rename (a load record moved to
  loads-drop/ and back, restart's claim, the resume arm); a copy that sets its source's mtime
  and unlinks the source has a new inode and is no rename. contract-files holds the same with an
  entry's `move` (the rename( lines that move its files or folders: plugver.pm:287, :289, :337,
  restart.pm:832, resumeblock.pm:148).
  `lock-age-real-clock` (real-clock-mtime): the replay gives `$ROOT/.sessions/loads-drop/.lock`
  now plus its recorded age (plugver.pm _locked reads `time`).
- `$RUNNER_PID` in a replay is the replaying process's pid, which the runner rule masks as a whole
  word only from 4 digits on. On unix a replay that starts below pid 1000 (the macOS counter wraps
  at 99999, so a lone replay can get a 3-digit pid) goes on in a forked child at or
  above it, and the parent passes signals on and returns its exit code (helper-replay
  away_from_short_pid).
- The rename rule numbers volatile values in an order independent of how a manifest lists its
  paths: arguments, working folder, stdin, stdout, stderr first, then the paths with no volatile
  part in their name, then each volatile root's paths (a stage folder `.staging/<sid8>-<nonce>`
  with what it holds), roots ordered by what they hold with every volatile part taken out
  (tools/lib/normalize.py `prime`). Roots alike in all that (two approval files that differ only
  in their nonce and a drawn digest) are ordered by the numbers the paths with no volatile part
  (and the arguments and outputs) already gave the values in their names, and only then by name,
  which differs between two runs (AT-AP-25#331/24: the old file's nonce sorted first in one
  recording and last in the other, and the drawn digests in them were numbered the other way
  round).
- `regex-budget-cut` (budget-cut): a process runs a setting's user patterns in position order out
  of one real-clock budget (userre.pm `$BUDGET_S`); once it is spent, every later position takes
  its safe side unrun and writes an empty `once/regex_timeout.<key>.<position>.budget` marker and
  one `regex_timeout` row (`why` budget) per session. Where it runs out is the clock's (U-06 step
  37 cut at position 4 in d7-r1 and 3 in d7-r2, and later steps carry those markers and rows). The
  two sides may cut at another position when each side's markers of that key are empty files at
  every position from its cut to the same last one, its classic log holds exactly one such row for
  each position only it cut, and the other side's log none; a gap, another last position, a
  marker with bytes, a missing or doubled row, or a row of a position the other side ran is a
  difference, as is the rest of the log. So is a cut at the first position (`floor` 1) on one
  side only: that pattern runs while more than 10 ms of the budget is left, so a side that cut
  there finished no pattern. The rule holds only for U-06's records from step 37 on (`records`),
  the only ones that hold such markers.
- Two answers that a busy machine gives now and then are taken in a replay, whichever side has them,
  and all else in the record is compared as ever. `stop-budget-left`: the step trace names
  reconcile's budget only under its cap of 2,000 ms, so the call's one `stop-reconcile-budget N`
  line may stand on one side alone, when N is what the budget can have left after that call's run
  time. `regex-slow-note`: a pattern that a busy machine stopped once and that matched when tried
  again leaves one line `<text length> <cpu ms>` in `once/regex_slow.<key>.<hash>`; it may stand on
  one side alone when that CPU time is under half the pattern's limit (U-06 from step 37 on).
- `tests/golden/NORMALIZE.json` lists every rule with why its values vary and what is still
  compared; rules marked `"only": "compare"` apply only between two recordings
  (`tools/golden-record --compare`): they cover the fixture's own randomness (run.pl's uuids, git
  commit times), which a replay restores as recorded and so compares exactly.
- `tools/golden-record --compare` leaves out the calls of parallel steps (as replay does). A
  difference in a case's calls after its first parallel step counts like any other; the summary
  names how many there are and in which cases, since their state can hold that step's race
  outcome.
- On Windows the replay keeps one form of a path, W-PATH-1's `C:/...`: in what it writes into
  the pre-state's files and the stdin (a backslash path would make JSON invalid), in its walk of
  the post-state (the root's `C:/...` form, then `/` and the names below it) and in what the
  restore wrote; the env, argv and cwd get the Windows values as they are (`HOME` is `$TMP/home`
  on a backslash `$TMP`). An expected `$HOME/x` matches its `C:/.../x` form (W-PATH-1), which is
  all a native helper may print: the call's own `C:\...\replay-1/home/.claude` echoed back stays a
  difference (`replay_os.post_path`, `replay_os.windows_values`). Under a helper that runs in
  Git Bash's MSYS runtime (a `cmd=` helper run by `bash.exe`, `sh.exe` or another MSYS program:
  the Perl helper) it also matches the value's own spelling, the backslash form, either
  drive-letter case, the MSYS spelling (the runtime hands the helper HOME, TMPDIR, TMP, TEMP and
  its cwd in POSIX form): what that Git install's `cygpath -u` answers, `/tmp/.../x` under its
  `/tmp` mount (the temp folder), and the cygdrive `/c/.../x`, and the JSON-escaped
  `C:\\...\\x` (a path from argv printed in JSON): `replay_os.windows_path_aliases`,
  `replay_os.MsysPaths`.
- A `cmd=` helper (a binary, or an interpreter and its script) gets `STORE_PLUGIN_ROOT`, the
  staged plugin (`C:/...`, the W-PATH-1 form, on Windows), as the sh shim exports it to a native
  helper (`tests/contract/env.json`); without it a native binary takes a root of its own (the
  folder three levels above itself; on Windows canonicalised into the `\\?\C:\...` form
  SPEC.md ENT-2 forbids), not the plugin under test. The stock reference does not get it: it
  runs the launcher, which sets it on its native branch only. The portable scenarios do the same.
- Windows (`tools/lib/replay_os.py`): a call also gets `TEMP` and `TMP` (its `TMPDIR`) and
  `USERPROFILE` (its `HOME`), the Windows names of those folders, and this machine's `PATH` in
  place of the recorded unix one. Of a mode only the read-only bit is compared: Windows keeps no
  other, and `os.stat` reports 0666 or 0444 for a file, 0777 or 0555 for a folder. A record does
  not apply there (`N/A`, counted apart) when its pre-state holds a symbolic link (Developer
  Mode or admin rights to make one), a FIFO, a name Windows refuses (W-FS-5) or a mode Windows
  does not enforce: a folder without its owner's write bit (`os.chmod` sets only the folder's
  read-only attribute, and Windows still creates files in it, so a case that provokes a failed
  write would FAIL every time) or an entry without its owner's read bit. The replay does not
  rebuild such a folder with a deny-write ACL (a follow-up if Windows needs those cases). A
  record does not apply either when its `PATH` has no Windows form (the case's own stub folder
  first, sh scripts a Windows helper does not start, or no `/usr/bin`: a case that hides git;
  in the hidden Git Bash leg, where this machine's `PATH` has no git, a `PATH` of system folders
  without `/usr/bin` is that leg's own form and applies), when its call ran a `#!` script (the
  trace gained a `queue_cmd` line and an executable `queue_cmd` the pre-state's settings name,
  a pre-state file or a `$FIX` file, starts with `#!`: CreateProcess, W-PROC-4, cannot start
  one), and, when this machine's `PATH` has no git, when its call ran git: the helper writes a
  `git` line to its test trace (`STORE_TEST_TRACE`) before each git run, so the trace file
  gained one; the export identity list (`report`, `watch report --export`) runs `git remote -v`
  with no trace line, so such a call without `STORE_TEST_MODE=1` and `STORE_TEST_NO_GIT=1`
  whose pre-state holds a repository (a `.git` folder or a worktree's `.git` file) counts as
  one. Nor does one whose settings name a folder by a `\x` path, a plain name on unix and a folder of
  the drive's root there (AT-E-03 step 7), nor one that runs git in a repository that has files past
  260 characters in the replay, which Git for Windows opens only with core.longpaths (AT-GR-01 step
  179). Of tmp/golden-d3-r1's 1,086 records that are not concurrent, 128 are N/A in the leg
  with git (48 for a `#!` queue_cmd, 5 for a folder without its write bit) and 684 in the
  hidden Git Bash leg. The replay removes read-only files and folders without the chmod
  program. Windows has no pid 1: the 129 d4 records that read it (100 that set
  `STORE_TEST_CLAUDE_PID=1:<start>`, 95 of them with `$LSTART1`, and 29 under another seam whose
  pre-state names pid 1 or `$LSTART1`: session and lock files, `by-pid/1-<start>` names) replay
  with a live stand-in the replay starts once (an MSYS bash under an MSYS helper, started before
  any helper call, else a Python child; a record that already holds its pid gets one of its
  own): its pid goes in the seam and in the pre-state and stdin where the record has pid 1 (pid
  members, lines that start `pid: 1`, `pid:1:` keys, `by-pid/1-<start>` names), `$LSTART1` is
  its start time in the record's zone (an MSYS stand-in's from its runtime's /proc, btime + field
  22 // CLK_TCK, as the MSYS helper reads it; else, and when /proc cannot be read, the OS's,
  GetProcessTimes; the run prints one NOTE with both, for the stand-in in use and each spare,
  and /proc read again when it stopped), and its pid in the
  call's output and files reads back as 1. A record whose stand-in cannot start is N/A
  (`n/a:pid1`), and the run fails with a WARN line: that is the tool's failure.
  `--pid1-stand-in` does the same on macOS and Linux, the check of this rule there.
- Fixtures: `$FIX` is this repo's `tests/fixtures`, and a call reads its files where they are,
  so their mtimes are this checkout's (AT-E-10 and AT-QA-02/03/05, 18 records, key the queue
  caps cache by the stub's path, mtime and size). With `recording.json`, when a fixture file's bytes, exec
  bit or mtime (to the microsecond) differ from the recording's, `$FIX` is the recording's own
  fixture tree written under this repo's `tmp/` (as the fixtures sit under the repo, outside the
  system temp folder), or under `--fixtures-tmp DIR` when given (the Windows kit gives its `w/rt`,
  outside its snapshot and outside the temp root Git for Windows mounts on `/tmp`), with its
  recorded mtimes, and a NOTE says how many files differ and where. A record's temp folder with
  `tmp_in_repo` stays under this repo's `tmp/` whatever `--fixtures-tmp` says: it must lie in a
  git work tree, as the recording's did (the helper runs git there, and the test trace holds
  those calls). Without
  it a NOTE says that those records pass only from the recording's own checkout.
- The refresh exemption of a stock replay: a replay that is the reference sets aside every
  refresh call's index that it replaced where the recording kept it (a restored stat cache is
  stale). With `recording.json` that holds only for the recording's own plugin, so an edit to
  this repo's Perl makes a replay that asks the pinned reference. Without it the reference is
  whatever `plugin/` holds now (a NOTE says so), so an edit to this repo's Perl is not checked
  for index rewrites in refresh calls (begin, evidence, locate, publish, `measure <handoff>`)
  by such a replay. The long-term fix, a restore that leaves a fresh stat cache in each restored
  repository so that no replay needs the exemption, is not built yet: no Rust work waits on it
  (ROOT 13).

## Reference pair

`tmp/golden-d8-r1` and `tmp/golden-d8-r2` (recorded on the port with afk-compact 0.1.17 merged,
golden-record's `--record-only` and run.pl's listing of a `"test_stage": false` case's calls as
`not-recorded:no-test-stage`, before the replay-tool fixes below; plugin digest `57a1275b59ea` (247
files) and 1,174 fixture files (digest `3c5fa3d819b9`)) are the reference recordings. They replace the d7 pair (below), whose plugin and cases
are 0.1.11's. Each was made as d7 was, but in two steps: `tools/golden-record --out tmp/golden-d8-rN
--tmpdir <a folder under /private/tmp> --record-only` (a 33-byte --tmpdir) under `nice -n 15`
in a 54-byte checkout (a local clone at that commit beside the port's worktrees, with the
worktree's `.types/claude-code.d.ts` copied in), with the fake home (HOME, USERPROFILE and
XDG_CONFIG_HOME in a scratch folder, a stub claude first on PATH, `env -i`, no CLAUDE_* or
ANTHROPIC_* variable; DOCKER_HOST `unix:///var/run/docker.sock` and /usr/local/bin on PATH), each
run alone on a quiet machine under a 30-minute cap: d8-r1 took 1,400 s for the suite and d8-r2 1,387 s, started at
1-minute load averages of 3.95 and 5.99; then `tools/golden-record --convert <kept folder> --out
tmp/golden-d8-rN` (336 and 325 s). The suite and the conversion together took
1,736 and 1,712 s (28.9 and 28.5 minutes) for this case set, close to that cap, so the quiet
run holds the suite alone (`--record-only`), the conversion runs after it
and takes the suite's verdict from the kept `suite.json`
(written before the suite starts as a run that has not reached its end; since the review of this pair
a `--convert` of a folder whose `suite.json` does not read is a FAIL, and one with none, raw
captures kept before it existed, prints a NOTE that the suite's result is not part of the
verdict). Both gave `SUITE: PASS` and
`GOLDEN RECORD: PASS (4130 records)`; each holds 4,130 records, every one `mtime_exact`, with its
`recording.json` (`commit` names the port's local commit it was recorded at, which is not on this line: the
plugin and fixture digests above pin what it ran; `dirty` empty). A first d8-r1 without the type
declarations in the clone (`env -i` drops CC_TYPES_DIR) skipped AT-M3-14, AT-M3-14b-bundled-types
and AT-M3-14c-c8-rare (`needs types`, 34 helper calls) and was dropped.

Each recording made 4,157 helper calls, 4,130 of them recordable (not recorded: 3 kill, 2
no-test-stage, 19 runner-parent, 3 runner-self-test; no no-perl call), with 0 refused and 0 missing
(run.log: `# helper calls 4157, recorded 4130, not recorded 27`); the suite passed all 491 cases,
none skipped. The 2 no-test-stage calls are HT-TG-01-test-mode-off's steps 2 and 3, which run a
plugin copy without the test-stage marker: the launcher's record mode needs that marker as every
test switch does, so until run.pl listed them `not-recorded:no-test-stage` it listed them
`recorded` and the recorder wrote nothing (2 MISSING). Blobs: 20,844 and 20,833 files, 478.2 MiB of content each. No blob holds a
`referenced-budget` row except `AT-E-02#38/3/1`'s (the step that sets a 300 ms budget on purpose)
and sweep.pm's source in the plugin copies cases install. Path lengths: `lens.REPO` 54, a 33-byte
--tmpdir, no `CLAUDE_BIN`. These are the comparison for later recordings.

The checks over the pair (the fake home, the stub claude):
- `tools/golden-record --compare tmp/golden-d8-r1 tmp/golden-d8-r2 --jobs 3` (from the 54-byte
  clone at the recording's commit; no later tool change touches a compare-mode rule; 2,316 s, 1-minute loads of 11 at its start and 12 at its end): `DETERMINISM: PASS (4079
  records compared, 0 differences, 0 of them in calls after a parallel step; 51 calls of parallel
  steps not compared)`, with no new rule; of the earlier rules it took `prune-plan` x86,
  `report-zip-duration` x5 and `masked-width` x1180 (no budget ran out: no `regex-budget-cut` or
  `load-drain-batch`).
- A stock replay of a cp -Rp copy of `tmp/golden-d8-r1` (`tools/helper-replay --records <copy>
  --jobs 3`, the 54-byte clone, a 31-byte TMPDIR under /private/tmp) with the replay-tool fixes below (3,571 s, 1-minute loads of 9 at its start and 13 at its end): `REPLAY: PASS (4130
  records: 4079 pass, 0 fail, 51 skipped; helper perl)`, with `prune-plan` x86 and no load-timed
  failure. At
  the recording's commit (3,607 s, 1-minute loads of 8 to 11) it gave `REPLAY: FAIL (4130 records: 4046 pass,
  33 fail, 51 skipped; helper perl)` in three classes, each a gap of the replay tools that
  0.1.17's cases opened, fixed in the tools, not in the recordings:
  - 30 WIN-ID records (WIN-ID-01 to -07, -09, -10, -12 and -13): the cases name the runner's pid
    as the MSYS pid in their winpid map (`12044 $RUNNER_PID`), as the first word of the stand-in
    /proc's `$RUNNER_PID/stat`, as a lock owner's string `"pid": "$RUNNER_PID"` (WIN-ID-10) and as
    a handoff's `claude_pid: $RUNNER_PID` (WIN-ID-13); the restore swapped the replaying runner's
    pid in only path parts and JSON number members, so the replayed helper mapped the winpid to
    the recording's pid, which no longer ran. The fix (tools/lib/callrec.py) swaps it in those two seam files (named
    by STORE_TEST_WINPIDS and STORE_TEST_PROC_ROOT), in a pid member that is a string of digits
    and in a `claude_pid:` front-matter line (`--only '^WIN-ID'`: 89 pass).
  - `HT-PR-04 ...#455/28/1` and `/29/1` (a dry run's `--root /System/Volumes/Data` and
    `/System/Volumes`): tools/lib/isolate.py read every `--root` as a write root, where
    tests/helper/Isolate.pm reads a prune dry run's as read (the real-home rule alone);
    the fix gives the Python twin that rule (`sub_at` 0 for helper-replay's words after the
    helper's command): 33 pass.
  - `GB-05 ...#250/7/1`: its pre-state gsd-scan.json is the cache step 6 wrote for the transcript
    under `-x` (inode 2559143303), but the call scans the one under `C--w-repo` (2559143414), so
    gsd.pm's scan reuses no cache (path, dev and inode must all match: gsd.pm `scan`) in the
    recording or in a replay: each reads the transcript from the start and writes a fresh mark.
    The two transcripts hold the same 466 bytes (sha256 `e10ed074...`), so the recorded fresh
    mark equals the given one by chance, and the normaliser kept it as a given literal; the
    replayed helper's fresh mark hashes the replay's own paths (the transcript's cwd) and is
    another value. The fix (tools/lib/normalize.py): a window mark in a cache the call wrote anew is checked like that
    side's own digest even where it equals a given literal (only a window mark: a given
    `filled_sha256` copied into a rewritten file, and a cache the call kept, keep the given
    literal; a copy of the given mark differs). With a planted gsd.pm, a helper that keeps the
    old mark, hashes another window or writes a zero mark still fails `#250/7/1` (the review
    of this pair).
  - Replay from a checkout outside every temp root (/tmp, /private/tmp, /var/folders and
    /private/var/folders), as the recording was made: RRP-07-sweep-scope-real needs
    `repo-tmp-off-temp` (its `$TMP` lies under the checkout's tmp/, which the helper's sweep must
    not read as temp). Replayed from a checkout under /private/tmp its records `#292/1/1` and
    `/2/1` failed (the helper swept private/notes.md); since the review of this pair helper-replay reads
    that need as run.pl does, so from such a checkout they are `N/A` (counted
    apart) and pass from any other: from a clone under /private/tmp, `REPLAY: PASS
    (2 records: 0 pass, 0 fail, 2 not applicable here (N/A lines), 0 skipped; helper perl)`, and
    from the port branch both pass.
  - After the review's fixes (tests, comments, that need and golden-record's `--convert`; no
    compare or replay rule changed), replays of the copy from the port branch pass: RRP-07 and GB-05 (10 records) and HT-PR-04, WIN-ID, AT-GR-01 to -04, GB-*
    and HS-03 (557 records, 868 s at 1-minute loads of 6 to 8).
- `tools/contract-files --check --all-recordings` (the port branch with the replay-tool fixes, d8 the only tmp/golden*
  pair, 22 s): `CONTRACT-FILES: PASS (204 entries: 185 helper, 2 git, 10 fixture, 6 mod, 1
  launcher; 9 locks; 25 read without their lock; records: golden-d8-r1 (4130 records, 20207
  paths), golden-d8-r2 (4130 records, 20202 paths))`.

So a stock replay of d8-r1 passes at the port's head, and a kit or gate may use the pair as a passing
reference.

Where the copies are: `tmp/golden-d8-r1` and `-r2` in the port checkout (moved out of the recording
clone after the compare), each with its `.golden-record-out` mark, run.log and failed-cases.txt
(empty). The d7 pair is kept in the port's archive (no copy here: the tmp/golden* glob holds d8
only, so contract-files --all-recordings reads d8). A kit or check that needs d7 takes it from
there.

Before the d8 pair, `tmp/golden-d7-r1` and `tmp/golden-d7-r2` (`05f12dc1`: the port's head
with afk-compact 0.1.11 merged, the d7 case and recorder fixes of `872d4682`,
`4dc94a3b` and `950e0853` and the contract-files merge; plugin digest `6d079b40bcd5`
(245 files) and 1,174 fixture files (digest `14cf073660c2`)) were the reference recordings until
the d8 pair. They replace an earlier recording of d7 at `2e157ae5` (below) and d6, which no
stock replay passes after the 0.1.11 merge ("After the 0.1.11 merge", below). Each was made as
d6 was, with `--keep-raw` added: `tools/golden-record --out tmp/golden-d7-rN --tmpdir
"$(mktemp -d)" --keep-raw` under the system temp folder (a 63-byte --tmpdir) and `nice -n 15`, in
a 54-byte checkout (a local clone at that commit, a folder of 8 characters beside the port's
worktrees, since HOME-GUARD refuses one under ~/.cache: below), with a fake home (HOME,
USERPROFILE and XDG_CONFIG_HOME in a scratch folder, a stub claude first on PATH, `env -i`, no
CLAUDE_* or ANTHROPIC_* variable; DOCKER_HOST `unix:///var/run/docker.sock` and /usr/local/bin on
PATH, so R-4's three Docker cases, U-06-regex-bound-floor and V014-VS-12's Docker step ran) and
each run alone on a quiet machine under a 30-minute cap: d7-r1
took 1,656 s (suite and conversion) and d7-r2 1,648 s,
started at 1-minute load averages of 4.40 and 6.22. Both ended inside the 1,800 s
cap, so no conversion of the kept raw captures was needed (the recordings at `2e157ae5`
were stopped by the cap while they converted, and were converted afterwards, not alone on the
machine). Both gave
`GOLDEN RECORD: PASS (3736 records)`; each holds 3,736 records, every one `mtime_exact`, with its
`recording.json` (`commit` `05f12dc1`, `dirty` empty).

Each recording made 3,761 helper calls, 3,736 of them recordable (not recorded: 3 kill, 19
runner-parent, 3 runner-self-test; no no-perl call), with 0 refused and 0 missing (run.log:
`# helper calls 3761, recorded 3736, not recorded 25`); the suite passed all 452 cases, none
skipped. One record more than the recording at `2e157ae5`: V013-VS-08's step 8 (from `4dc94a3b`),
which drains 3 of 5 load records, compared as a set by `load-drain-batch`. Blobs: 19,712 and
19,713 files, 475.9 MiB of content each (537 MiB allocated on APFS, as `du -sh` shows). They were the comparison for later recordings until d8.

What d7 holds that d6 lacked: the 0.1.11 behaviour of the merged plugin, over the 452 cases of
the merged case set (d6: 225 cases, 1,119 records); the 7 exec-step records restored by
`5c660d82`, `AT-PK-03-store-word#124/7/1` to `/10/1`, `/12/1`, `/14/1` and `D-18 B8
(handoff-turn, handoff-state, dispatch --handoff-ht)#223/9/1`; the release's four replay cases,
which the release re-recorded for its own replays (rf2-replay, rf3-replay-kit,
rf3-replay-narrow): `AT-E-03#39` (12 records, steps 1 and 3 to 13; d6 held 3), `HT-WA-03#432` (7
records, steps 1, 2, 5, 8 and 10 to 12: the `pid-exit:$RUNNER_PID@<start>` and `--while pid:`
waits, RF-5's `#432/5/1` among them; d6 held 4), `HT-JV-02 (AT-J-04 rows 1, 2a, 2b)#401` (4
records, steps 2 to 5; the HT-JV-02-same-session case) and `AT-ST-06 (no age rule)#150` (4
records, steps 3 to 6); AT-P-13's three no-perl calls; and the Docker cases (d6 skipped R-4's
two). The same in both recordings, by id. Path lengths: `lens.REPO` 54, a 63-byte --tmpdir, no
`CLAUDE_BIN`. No blob holds a `referenced-budget` row except `AT-E-02#38/3/1`'s (the step that
sets a 300 ms budget on purpose) and sweep.pm's source in the plugin copies that CACHE-08 and
V013-VS-08 install.

The checks over the pair at `7ec4dc69` (the rules of `a41f1c70` and the review fixes
of `7ec4dc69`; the fake home, the stub claude):
- `tools/golden-record --compare tmp/golden-d7-r1 tmp/golden-d7-r2 --jobs 3` (from a 54-byte
  clone at that commit, 2,132 s, 1-minute loads of 9.7 at its start and 38 at its end):
  `DETERMINISM: PASS (3685 records compared, 0 differences, 0 of them in calls after a parallel
  step; 51 calls of parallel steps not compared)`. Rules it took that the 0.1.11 work added:
  `regex-budget-cut` x13, `load-drain-batch` x1, `report-zip-duration` x5, `prune-plan` x32,
  `masked-width` x982 (with its `objects`).
- A stock replay of a cp -Rp copy of `tmp/golden-d7-r1` (`tools/helper-replay --records <copy>
  --jobs 3`, the 54-byte clone, the system TMPDIR, 3,692 s, 1-minute loads of 38 at its start and
  26 at its end): `REPLAY: PASS (3736 records: 3685 pass, 0 fail, 51 skipped; helper perl)`, with
  `load-drain-batch` x1 (its drain took another 3 of the 5 than the recording) and `prune-plan`
  x32. `V013-VS-08-prune#304/8/1` alone, 5 runs at `7ec4dc69`: 5 PASS, 4 of them on another
  subset than the recorded one. At `a41f1c70` the replay's actual side compared a left or put-back
  entry's mode with restore info that held none, so that record failed whenever the replay's
  readdir took another subset (the review's full replay: 6 fail; `7ec4dc69` puts the mode in the
  restore info).
- Load-timed records: under a loaded full replay these have failed and then passed alone, on the
  real clock, and no timing entry names them (a long-term option: a timing kind for each):
  `F2-4-reconcile-state#233/2/1` and `M3-reconcile-refused-root#252/3/1` and `/4/1` (the Stop
  hook's `stop-watch-window` line, which the helper leaves out when less than the floor of its
  3,500 ms budget is left: `stop-budget-left`), `AT-GR-03 gsd path guard, drive-form git toplevel
  (MSYS)#344/4/1` (measure ran no git: gitfacts' 2 s git bound is 1 to 2 s in fact, because
  skills::util::run's deadline is whole-second `time`, skills/util.pm:557), `AT-RS-14 (helper
  part), AT-RS-22, AT-RS-24, AT-RS-41, AT-RS-42#278/49/1` (`$WATCH/$SID.jsonl` missing) and
  `#278/60/1` (restart.lock empty), and `U-06#285/34/1`, `/36/1` (a regex row's `why` `timeout`
  for `load`) and `/37/1` (the regex budget: 24 rows for 25, or a pattern marked slow). The
  review's full replay at `a41f1c70` (loads of 10 to 22) failed the AT-RS-14 and U-06 ones, and
  they passed alone right after (`--only`, load about 19): `REPLAY: PASS (5 records)`.
- `tools/contract-files --check --all-recordings` (d6 out of the tmp/golden* glob):
  `CONTRACT-FILES: PASS (198 entries: 179 helper, 2 git, 10 fixture, 6 mod, 1 launcher; 9 locks;
  25 read without their lock; records: golden-d7-r1 (3736 records, 18802 paths), golden-d7-r2
  (3736 records, 18802 paths))`, with the `move` entries (`7ec4dc69`).

So a stock replay of d7-r1 passed at the port's head, and a kit or gate could use the pair as a passing
reference. Before: at `630b028e` the compare passed and the full replay failed the four
load-timed records above, at `0ff47524` the review's replay passed, and at `a41f1c70` the
review's replay failed 6 (V013-VS-08#304/8/1 and the AT-RS-14 and U-06 load-timed records).

At the recording's own head (`05f12dc1`) the compare gave `DETERMINISM: FAIL (3685 records
compared, 30 differences)` in two classes, both fixed in the rules (`630b028e`), not in the
recordings: U-06 step 37 and the states of steps 38 to 46 after it (26: the regex budget ran out
at position 4 in d7-r1 and 3 in d7-r2; `regex-budget-cut`, "Replay rules"), and
`AT-AP-25 (moved approvals: numbering, placement, references)#331/24` (4: two approval files
alike but for their nonce and a drawn digest, numbered in name order; `prime` now orders alike
roots by the numbers their names already have). The earlier recording at `2e157ae5` (3,735
records each) is the one the 0.1.11 rules were written against: its last checks, with the
converter of `2c341502`, were a compare with 109 differences, a stock replay with 31 failures and
contract-files with 217 problems, every class closed by `872d4682`, `00b5d232`, `4dc94a3b` and
`950e0853`, as a filtered pair of the changed cases at `4dc94a3b` showed (235 records each,
compared with 0 differences; its stock replay at `950e0853` passed: 221 pass, 14 skipped).

Where the copies are: `tmp/golden-d7-r1` and `-r2` in the port archive are cp -Rp copies of
the two recordings, each with its `.golden-record-out` mark, run.log and failed-cases.txt (empty).
The `2e157ae5` copies are kept, out of the tmp/golden* glob, in `tmp/old-d7-2e157ae5/`, and d6 is
retired to `tmp/retired-d6/golden-d6-r1` and `-r2` (kept on disk): its 0.1.0 helper's files
(`$HOME/.claude` as the default root, among others) break 0.1.11's files.json, which no rule can
make true, so contract-files --all-recordings reads d7 only. A kit or check that needs d6 takes
it from there.

Before the d7 pair, `tmp/golden-d6-r1` and `tmp/golden-d6-r2` (`a2d8d490`: the merged
head, which `d3e635a1` contains with the same `plugin/`, `src/`, `tests/helper`,
`tests/fixtures`, `tests/golden`, `tools/golden-record`, `tools/helper-replay` and
`tools/lib/callrec.py`; plugin digest `e63bfe89cf94` (183 files, the plugin of `7ff24a4f`) and the
same 1,039 fixture files; each made with `tools/golden-record --out tmp/golden-d6-tN --tmpdir
"$(mktemp -d)"` under the system temp folder and `nice -n 15`, in a 54-byte checkout (a local
clone at that commit), with a fake home (HOME, USERPROFILE and XDG_CONFIG_HOME in a scratch
folder, a stub claude first on PATH, `env -i`, no CLAUDE_* or ANTHROPIC_* variable) and run alone on a quiet machine, d6-r1 (546 s)
and d6-r2 (528 s), each started at a 1-minute load average under 8: 3.90 and
2.87) were the reference recordings until the d7 pair
(at the merged head no stock replay of d6 passes: "After the 0.1.11 merge", below). They hold
1,119 records each, every one `mtime_exact`, each with its `recording.json` (`dirty` empty).

Since the 0.1.11 merge, run.pl and tools/golden-record refuse any checkout under ~/.cache,
~/.local or ~/.config (HOME-GUARD: homeguard.pm check_temp_root counts each real home's
.local, .cache and .config as real state folders, and run.pl adds <repo>/tmp as a temp root).
The record checkout is therefore a 54-byte clone outside them (on the recording Mac a folder
of 8 characters beside the port's worktrees: a 46-byte parent plus 8 bytes), never under
~/.cache.

Each recording made 1,144 helper calls, 1,119 of them recordable (not recorded: 3 kill, 2
no-perl, 17 runner-parent, 3 runner-self-test: AT-RN-01..05's `hsa`, `hsb` and `hsc`), with 0
refused and 0 missing, and gave `GOLDEN RECORD: PASS (1119 records)`. The suite passed 223 cases
and skipped 2 (R-4's two Docker cases: no image here). AT-WF-01's 6 records are back.

Against d5's 1,126 records, d6 lacks 7 and adds none: `AT-PK-03-store-word#78/7/1` to `/10/1`,
`/12/1`, `/14/1` and `D-18 B8 (handoff-turn, handoff-state, dispatch --handoff-ht)#132/9/1`. These
are `exec` steps that run a `cp -R` copy of the plugin's launcher under a quoting root, and run.pl
no longer counts them as helper calls (d5's run.log: `# helper calls 1148, recorded 1128`; d6's:
`# helper calls 1144, recorded 1121`). Every other record keeps its id.

The same path lengths hold (`lens.REPO` 54, a 71-byte runner TMPDIR, 5-digit runner pids, no
`CLAUDE_BIN`). `AT-E-02#13/2/1` ran with STORE_TEST_SWEEP_BUDGET_MS 600000 (6,292 and 6,257 ms),
with part 6 `ref-only` at the cap (recorded before the 0.1.11 merge, after which part 6 is
`withheld`: "Replay rules", timing-dependent records). No blob holds a `referenced-budget` row except
`AT-E-02#13/3/1`'s (913 and 880 ms); the other blob that holds the word is sweep.pm's source in a
plugin copy. So d6 is the stock-replay reference and the records of a kit built at `a2d8d490`, or
at a later commit with the same `plugin/`, cases and fixtures (runbook A-1). Under 1-minute load
averages of about 3 to 4:
- `tools/golden-record --compare tmp/golden-d6-r1 tmp/golden-d6-r2` (295 s): `DETERMINISM: PASS
  (1090 records compared, 0 differences, 0 of them in calls after a parallel step; 29 calls of
  parallel steps not compared)`;
- a stock replay of `tmp/golden-d6-r1` at `a2d8d490` (the 54-byte recording checkout, the system
  TMPDIR, the same fake home, `--jobs 3`, 645 s): `REPLAY: PASS (1119 records: 1090 pass, 0 fail,
  29 skipped; helper perl)`, with no TIMING line, no NOTE and no record replayed in a fresh
  process. `tools/contract-files --check --all-recordings` over the pair passed: `golden-d6-r1
  (1119 records, 7079 paths), golden-d6-r2 (1119 records, 7090 paths)`.

The kit's records (runbook A-1) were `tmp/golden-d6-r1`, copied unchanged; replayed under the kit's
`w/t` they fail the same 9 records as d5 and skip 39 (steps.json `mac_skipped`, kit commit
`3ab9c006`). A Windows run replayed them on the PC (runbook "Times"; its triage
has the results).

Where the copies are: the port's `tmp/` was emptied, the reference
pairs there with it. The d6 pair was restored there from a kit's records checkout copy (which
`diff -rq` finds byte-identical to the restored `tmp/golden-d6-r1`). The d5 pair is gone from
the port checkout. Its last copy, in an earlier kit's records checkout (`tmp/golden-d5-r1` and `-r2`: 1,126
records each, `recording.json` commit `50b9bf66`, each with its `.golden-record-out` mark), was
deleted, so no d5 copy is left. It was no reference either way
(since `7ff24a4f`), so nothing needs it; a check that names d5 can no longer run.

What a recording at or after `5c660d82` holds that d6 lacks (written
before d7 was recorded; d7 holds all of it, by key: above). That
commit, checked end to end by AT-RN-01..05 from `4aec0f70`, makes run.pl count and record a
case's byte copy of a staged launcher again (helper_call: a start that runs_helper takes, or a
plain file with a staged launcher's bytes). Such a copy still starts in the OS sandbox:
runs_helper alone decides that, by identity, as `164c54bb` made it. So d7 is expected to hold the
7 records d6 lacks: AT-PK-03-store-word's steps 7 to 10, 12 and 14 (call 1 each; `cp -R $PLUGIN`
copies under quoting roots) and D-18 B8's step 9 (call 1). A record's id and its folder
(`<nnn>-<case id>`, golden-record's record_key) carry the case's number in the run, and the
0.1.11 merge doubled the case set (220 `tests/helper/cases/<group>/<case>/case.json` files at `35db330e`, 445 after it; the full
perl suite at `2ac1963d` ran 452), so the numbers moved: d6's `AT-PK-03-store-word#78/7/1` and
`D-18 B8 (handoff-turn, handoff-state, dispatch --handoff-ht)#132/9/1` are `#124/...` and
`#223/9/1` in a full run at `2ac1963d` (its `ok 124` and `ok 223`). Look the 7 records up by
case id, step and call, never by d6's numbers. The merge changed only the two cases' notes and
D-18 B8's step names, not their steps. The filtered recording
`--filter ^(AT-PK-03-store-word|D-18 B8 .*)$` at `4ad35045` gave `helper calls 30, recorded 30`
and `GOLDEN RECORD: PASS (30 records)`, against d6's 23 for those two cases; d7 is expected to
hold the same 30 for them. The worked-out totals of 1,151 helper calls and 1,126 records (d6's
1,144 and 1,119 plus the 7) were for the case set before the 0.1.11 merge and do not apply to
d7. The record stage writes down d7's measured helper calls, records and not-recorded classes
(run.log's `# helper calls N, recorded M` and the recording's `not recorded:` lines), and those
become the comparison for later recordings. golden-record checks a recording only against its
own calls.tsv, so a recording that loses such calls shows no MISSING line; check the 7 records
above by key in d7. d6 still replays at that head, and it stays the reference until d7
is recorded, because a replay replays only the records a recording holds and contract-files
checks only those. At `4ad35045` a stock replay of a copy of d6-r1 (54-byte checkout, system
TMPDIR, fake home, `--jobs 3`) took 487 s and gave `REPLAY: PASS (1119 records: 1090 pass, 0
fail, 29 skipped; helper perl)`, and `tools/contract-files --check --all-recordings` passed.
Replay times, all on the Mac:
- The same stock replay took 847 s at the phase-timing commit without the skips (1-minute,
  5-minute and 15-minute load averages 22.25, 34.65 and 42.81 at its start), 395 s at
  `6570c4a3` (15.37, 18.81 and 27.97) and 487 s at `4ad35045` (35.55, 31.48 and 34.23 at its
  start, 68.56 at its end).
- Per record, with `--jobs 1` alone on a quiet machine, tools at `18459bf1` (phases, no skips) against
  `4ad35045`: the 18 records of HT-RE-01, HT-VE-01, HT-EV-01#189/14, 15 and 17 and AT-E-02#13
  took 452 s against 75 s (1-minute loads 43.8 and 30.2 at their starts). An HT-RE-01 or
  HT-VE-01 record took 4.8-6.7 s against 0.45-1.2 s (encode 2.9-4.3 s and define 1.3-1.7 s,
  against 30-70 ms each). HT-EV-01#189/14/1 took 49.3 s against 14.3 s. AT-E-02#13/3/1 took
  94.7 s against 8.6 s.
- The figures after the change depend on the shape-search cache that earlier records of the
  same replay process fill. AT-E-02#13/3/1 replayed alone took 21.7 s (define 12.9 s: the shape
  scan of its 181 MiB). HT-EV-01#189/14/1's define (6.1 s) pays for /15 and /17 (0.3 s each).
  The '147 s -> 8 s' in `fc084aaf`'s subject is such an in-step figure.
- The final gate of that work, at the merged head (`9c4cdcf6`, which holds `35db330e`;
  54-byte checkout, system TMPDIR, fake home, `--jobs 3`): the stock replay of a
  copy of `tmp/golden-d6-r1` took 343 s and gave `REPLAY: PASS (1119 records: 1090 pass, 0 fail,
  29 skipped; helper perl, reference perl)` (its load was not recorded), and `golden-record
  --compare` of d6-r1 and d6-r2 gave `DETERMINISM: PASS (1090 records compared, 0 differences)`.

After the 0.1.11 merge (`bf14f422` and the commits on it) d6 can no longer
serve as a gate reference: d7 was recorded on the merged head, and d7
replaces d6 as the gate reference (above):
- A stock replay of d6-r1 on the merged head fails 1000 records (90 pass, 29 skipped) with
  21,744 difference lines. Classified by cause, by replaying single records against the
  release's plugin tree at commits of d3bf07c..50b1f191: (1) 92 records (976 lines) pass with
  the pre-0.1.2 default roots (~/.claude/handoffs, ~/.claude/trash-staging) patched in: the
  state root move alone (0de731f7, merged e0cdead6), which also explains 16,414 of the other
  records' lines. (2) 23 more records pass once the pre-rename brand is patched in as well
  (plugin.json name; the spec's marker_re, sentinel_re and instr_marker_re): the rename alone
  (62139bc3, NM-1/NM-2). The records hold the old brand in markers, settings keys
  (`<old brand>@...`) and data paths. In 292 of the remaining records, 1,836 old-root lines also
  go away with the old brand. (3) The other 885 records (3,972 lines) fail with both patched in.
  Each line is classed by the first release commit at which it appears in its record's replay:
  a binary search on the release's first-parent line, then inside the merged branch. 296
  records were bisected themselves, including every record with a row-count, mtime or inode
  line. Other records' lines take the commit of the same line shape. A record counts in every
  class it shows. Classes, as records/lines: adaf5d1c Version 0.1.1 (plugin_version 0.1.0 ->
  0.1.11 in rows and markers, and the .orphans/.fullscan cursor a new version rewrites)
  610/1158; 931a784c restart (<sid>/restart-mode.json) 278/278; 73de9bf1 watch 0.1.4, A-09
  (<sid>/superseded, the offsets' session and carry keys) 261/378; 50965a61 version skew
  (.sessions/loads, saved copies' writer) 169/198; 451ed294 Stop's one 3.5 s budget (trace
  rows, gsd-scan.json) 163/218; c02ab111 Stop's stop_timing row (one more classic row)
  141/155; e4bd60ed watcher A-12/A-28/A-29 (watch-cache kinds and rows) 139/211; 94d9279f alert
  noise round 2 (.supersede.lock) 139/139; b48ee928 GSD re-entry per session (skills/core.pm's
  Use of uninitialized value warning gone) 81/88; d16f45c3 HC-1 run_source 78/94; caa5ffbf
  U-04 store_root and begin-full.json 73/146; e434e0a5 settings snapshot keys (driver_skills
  ...) 71/71; a2893524 status opens with one verdict line 55/55; 7625916e cache state under
  ~/.local/state/<plugin>/cache 48/259; 0cb853bb load-record prune (loads-drop, .pruned)
  48/144; 62139bc3 asset texts naming the brand 45/45; 064753e7 skill
  and asset text edits 44/52; 6790e0f6 publish 0.1.4 (plugin_version in handoff frontmatter) 34/40;
  1de5abe0 SK-1..7 settings lines 27/27; 9cbbd322 live record head 18/18; 52e898b3 digest
  review fixes 3 (measured_block, row bytes) 17/27; 2e3610e2 keep-warm statistics (resp_id,
  resp_ts) 17/17; 8c6df732 Version 0.1.10 (reconcile.json classic.off) 14/14; 5d7839c9
  config_note for pre-0.1.6 on/off values 13/37; de49aacc ledger carried lines 11/21; c5147f92
  restart_on_update config-dir note 5/10; 0400f8b8 measure lists checked approvals 4/9;
  01fd41b4 lint Evidence cap 4/4; 99fd2667 watch refused() 3/3; 0f857be0 canary baseline
  2.1.314 3/3; 4e6c3f33 receipt approvals keys 3/3; 17f8a25d approvals relation line 2/2;
  2aed6680 SK-5 withheld 2/6; 9a4e56e9 publish id range 2/22; 4b94e579 status verdict counts an
  unattributed compaction 2/2; 18fbffea lint wording 2/2; 08dda65a secret-warn lines= 2/2;
  d0e45a68 step1-mismatch wording 1/1; b999c766 A-11 alerts 1/1; 325caa5e RF-4 publish root
  1/7; 9fc5996a last-version folder 1/2; and the replay host 1/3 (AT-M3-14#48/1/1 differs with
  the recording's own plugin tree too: this machine's Claude Code install, not code). No line
  is unclassified.
- `tools/contract-files --check --records` over d6-r1 and d6-r2 fails with 85 problems, every
  one traced to a release change: 68 UNMATCHED writes under the pre-0.1.2 state root (36 for
  the $HOME/.claude folder, 32 under $HOME/.claude/handoffs; the default root is
  ~/.local/state/<plugin>/handoffs since 0de731f7, merged in e0cdead6); 14 UNMATCHED under
  $TMP/rÃ¤ume (RF-4's double-encoded publish root, fixed in Perl by 325caa5e); 2 KEYS (a live
  record without `head`, which 9cbbd322 added); 1 COVERAGE (no d6 record calls 0.1.11's ten new
  subcommands, nor report or watch).
- files.json lists no deviation since the merge (325caa5e fixed RF-4, the double-encoded
  publish root): the d6 pair still shows it as 7 written paths under $TMP/rÃ¤ume (AT-P5-05
  skills #170/5/1), so contract-files --records on d6 reports them UNMATCHED; d7 must not show
  them.

Before the d6 pair, `tmp/golden-d5-r1` and `tmp/golden-d5-r2` (`50b9bf66`: the merged
head, with the same plugin as `27136655` (plugin digest `e17eccd5e3ce`) and the same fixtures,
but cases that changed what a recording captures: RRP-07's link check is a second step of its
own, a second session's sweep that needs real symlinks (`RRP-07-sweep-scope-real#161/2/1`, and
step 1's pre-state no longer holds the link), AT-RM-04's CR-F7 `.git` files hold relative
gitdirs, AT-RM-07 runs the PATH's git, and 15 cases carry `known_red.windows` marks,
which change nothing on the Mac; each made with `tools/golden-record --out tmp/golden-d5-tN
--tmpdir "$(mktemp -d)"` under the system temp folder and `nice -n 15`, in a 54-byte checkout,
with a fake home (HOME in a scratch folder, a stub claude first on PATH, no CLAUDE_* or
ANTHROPIC_* variable) and run alone on a quiet machine, d5-r1 and
then d5-r2, each started at a 1-minute load average under 8: 5.4
and 6.3) were the reference recordings until `7ff24a4f` (the
bullet below): 1,126 records each (the
d5old2 pair's 1,125 and `RRP-07-sweep-scope-real#161/2/1`), every one `mtime_exact`, each with
its `recording.json`. Case numbers are unchanged, so every other record keeps its id. The same
path lengths hold (`lens.REPO` 54, a 71-byte runner TMPDIR, 5-digit runner pids, no
`CLAUDE_BIN`). `AT-E-02#13/2/1` ran with STORE_TEST_SWEEP_BUDGET_MS 600000 (6,375 and 6,378 ms),
part 6 `ref-only` at the cap; no blob holds a `referenced-budget` row but `AT-E-02#13/3/1`'s (923
and 929 ms; the other blob that holds the word is sweep.pm's source in a plugin copy). R-4's two
Docker cases were skipped again (no image here). So d5 served as the stock-replay reference and serves as
the records of a kit built at `50b9bf66` or at a later commit with the same `plugin/`, cases and
fixtures (runbook A-1); a kit's A-3 measures replay-perl's `mac_fails` with them again. Under
load averages of 5 to 7:
- `tools/golden-record --compare tmp/golden-d5-t1 tmp/golden-d5-t2` (as recorded, before the move
  to `-r1` and `-r2`): `DETERMINISM: PASS (1097 records compared, 0 differences, 0 of them in
  calls after a parallel step; 29 calls of parallel steps not compared)`;
- a stock replay of `tmp/golden-d5-r1` at `50b9bf66` (the 54-byte recording checkout, the system
  TMPDIR, the same fake home, `--jobs 3`, 772 s, at load averages of 9 to 17): `REPLAY: PASS (1126
  records: 1097 pass, 0 fail, 29 skipped; helper perl)`, with no TIMING line; two records printed
  `replayed in a fresh process` (the replay's runner pid is a number they hold), which is
  not a finding;
- At the merged head `44564c90` the pair was kept: that head has the same
  `plugin/` and fixtures, and its one case change (AT-RN-runner-hygiene's sub-check h, a runner
  self-test) is in no record. There `tools/contract-files --check --all-recordings` passed, and a
  stock replay of `tmp/golden-d5-r1` (a 54-byte checkout of that head, the system TMPDIR, a fake
  home, `--jobs 3`, 860 s, at load averages of 13 to 28) gave `REPLAY: PASS (1126 records: 1097
  pass, 0 fail, 29 skipped; helper perl)` with no TIMING line, and `--compare` of the pair still
  gives `DETERMINISM: PASS (1097 records compared, 0 differences ...)`;
- At `7ff24a4f` the pair was kept, but it is not the reference there: its
  plugin digest is `e63bfe89cf94` (only `scripts/<old-brand>-store` differs: the launcher's
  link-target read, `cf80f8ec`), and its new runner and launcher cases (AT-RN-runner-hygiene's
  _rn07 to _rn09, ISO-01-driver-env, root-link-arrow) are in no record. There `tools/contract-files
  --check --all-recordings` passed, a stock replay of `tmp/golden-d5-r1` (54-byte checkout, system
  TMPDIR, fake home, `--jobs 3`, 665 s, load averages 10 to 13) gave `REPLAY: PASS (1126 records:
  1097 pass, 0 fail, 29 skipped; helper perl, reference perl)` with the NOTE that the replayed
  plugin is not the recording's, and `--compare` of the pair still gives 0 differences. A
  re-record waits for a quiet Mac; until then the pair is no records of a kit built at or after
  `7ff24a4f`.
- At a later merged head the pair was kept, and it is still not the reference
  there: the plugin is `7ff24a4f`'s (digest `e63bfe89cf94`; the merges since
  change nothing under `plugin/` or `tests/fixtures`), and the new runner
  cases and scenarios are in no record. There `tools/contract-files --check --all-recordings`
  passed (1,126 records each), and a stock replay of `tmp/golden-d5-r1` (54-byte checkout, system
  TMPDIR, fake home, `--jobs 3`, 771 s, 1-minute load averages of about 21 at its start and 15 at
  its end) gave `REPLAY: PASS (1126 records: 1097 pass, 0 fail, 29 skipped; helper perl, reference
  perl)` with the NOTE that the replayed plugin is not the recording's and no TIMING line; three
  records (`HT-HC-01#191/17/1` to `/19/1`) were `replayed in a fresh process` (the replay's runner
  pid is a number they hold), which is not a finding. The re-record still waits for a quiet
  Mac.
- At `1db32c7c` no pair was made, and d5 is still not the reference. Its recording of
  `1db32c7c` (`fca1b4c3` contains it; the 54-byte checkout, the system TMPDIR, a
  fake home, `nice -n 15`, alone on a quiet machine) started
  at a 1-minute load average of 5.53 and ended after 578 s with `GOLDEN RECORD: FAIL (1113
  records)` (3 refused, 6 recordable calls without a record): 1,144 helper calls, 1,122
  recordable (not recorded: 3 kill, 2 no-perl, 17 runner-parent); plugin digest `e63bfe89cf94`
  (183 files), fixtures 1,039 files; the suite itself passed 223 cases and skipped 2.
  AT-RN-01..05's isolation step makes three helper calls of its own (`hsa`, `hsb`, `hsc`, its
  runner self-test's, from `ed774a56`), which recorded the case's `$TMP`, and golden-record
  refused them for naming a user path: the AT-RN-10 step's work folder `rn10/home/.claude/sub`
  under that `$TMP` (`4db1d7c3`, `56f5185f`), and in `hsc`'s record also plant C's folder named
  `d -> `, under which the case folder's absolute path is spelled out as folders. The 6 calls
  without a record are AT-WF-01's (`121/1/1` to `/6/1`): the launcher of its stage_overlay copy
  is the case's code, so it runs in the OS write sandbox (`164c54bb`), and that sandbox let only
  a staged launcher's run write the --record folder (`ed774a56`), so the recorder wrote no raw
  capture and said nothing (a hook call's stderr goes to /dev/null). Both commits came after
  d5's `50b9bf66`, whose pair holds AT-WF-01's 6 records. 79 converted captures (the 76 records
  of the cases with no `tz` and the 3 refused `hs` captures) took the runner's start from its
  lstart text read in the recording host's zone: run.pl makes `$RUNNER_LSTART` in the case's
  zone (UTC for a case with no `tz`, since `29e563e3`), golden-record's `runner.json` holds the
  text in its own zone (`Etc/GMT-3`), and callrec read a text that differed from it in the
  host's zone, so such a record's `runner.start` was off by the host's UTC offset (2 h on this
  Mac). d5's records were converted the same way (76 of them have a start that differs from
  their lstart text read in their `TZ`), but no path or blob of those 76 holds the start, and
  their stock replay passes.
- The recorder was fixed in `3e7bd3c6` (merged as `e8fda0c9`). run.pl gives the --record folder as a write root exactly to the run
  of a call it records, wherever that call's launcher lies (AT-WF-01's stage_overlay launcher
  included), and to no other run; AT-RN-01..05's isolation step checks this
  (`record_root_plants`, mutation-checked both ways). It lists AT-RN-01..05's `hsa`, `hsb` and
  `hsc` as `not-recorded:runner-self-test`; callrec's user-path match is unchanged. A recorded
  call the recorder cannot record leaves a `recorder-failed` note with its cause, which
  golden-record prints per call. run.pl writes the zone of its lstart texts into each case map
  (`LSTART_TZ`), so `runner.start` is the same in any converting zone (Asia/Tokyo and
  America/Los_Angeles, with `runner.json` and without). At `3e7bd3c6`, in a 54-byte checkout
  with the system TMPDIR and a fake home, `tools/golden-record -- --filter
  '^(AT-RN-01\.\.05|AT-WF-01)$'` gave `GOLDEN RECORD: PASS (6 records)` with the three `hs`
  calls not recorded. At an earlier commit of the same code (squashed into `3e7bd3c6`,
  which differs from it only in PORT-DEBT.md and a tools/lib test), one throwaway full recording (1-minute load about 3, 533 s) gave
  `GOLDEN RECORD: PASS (1119 records)`: 1,144 helper calls, 1,119 recordable (not recorded: 3
  kill, 2 no-perl, 17 runner-parent, 3 runner-self-test), 0 refused, 0 missing, no zone NOTE,
  one `runner.start` for all 1,119 records (76 lstart texts in UTC, 1,043 in Etc/GMT-3), plugin
  digest `e63bfe89cf94`, the suite 223 passed and 2 skipped. A stock replay of
  `tmp/golden-d5-r1` there (54-byte checkout, system TMPDIR, fake home, `--jobs 3`, 705 s) gave
  `REPLAY: PASS (1126 records: 1097 pass, 0 fail, 29 skipped; helper perl, reference perl)` with
  the NOTE that the replayed plugin is not the recording's, and `tools/contract-files --check
  --all-recordings` passed (1,126 records each). At the merged head (its docs commit
  `d4a78f26`; the same 54-byte checkout, system TMPDIR and fake home, 1-minute
  loads of about 5 to 10) the filtered recording again gave `GOLDEN RECORD: PASS (6 records)`
  with `hsa`, `hsb` and `hsc` not recorded, run.pl passed 223 and skipped 2, `tools/contract-files
  --check --all-recordings` passed (1,126 records each), and a stock replay of
  `tmp/golden-d5-r1` (`--jobs 3`, 743 s) gave the same `REPLAY: PASS (1126 records: 1097 pass, 0
  fail, 29 skipped; helper perl, reference perl)` with the same NOTE and no TIMING line. A d6
  pair recorded at the merged head should hold 1,119 records each; d5 stays no reference. (It does:
  the d6 pair above.)

Before the d5 pair, the reference pair was the d5old2 pair, `tmp/golden-d5old2-r1` and `-r2` (made as
`tmp/golden-d5-r1` and `-r2` at `27136655`: the merged
head with AT-E-02's cap step on main's sweep budget seam; plugin digest `e17eccd5e3ce`; each made
with `tools/golden-record --out tmp/golden-d5-tN --tmpdir "$(mktemp -d)"` under the system temp
folder and `nice -n 15`, in a 54-byte checkout and with a fake home (HOME in a scratch folder, a
stub claude first on PATH, no CLAUDE_* or ANTHROPIC_* variable), d5-r1 and then
d5-r2, each started at a 1-minute load average under 8: 7.7 and 6.1)
were the reference recordings: 1,125 records each (the d5old pair's
1,124 and `AT-E-02#13/3/1`, the third step), every one `mtime_exact`, each with its
`recording.json`. They keep the path lengths described below for the d4 pair (the 54-byte
recording checkout, `lens.REPO`, and a 71-byte runner TMPDIR), so the same replay TMPDIR rule
holds, and both runners' pids have 5 digits. Their `lens` has no `CLAUDE_BIN` (the fake home
holds no Claude Code; no record uses `$CLAUDE_BIN`). `AT-E-02#13/2/1` runs with
STORE_TEST_SWEEP_BUDGET_MS 600000 (6,380 and 6,478 ms): parts 1 to 5 copied, part 6 `ref-only`
at evidence.pm's 50 MB cap. No blob holds a `referenced-budget` row but `AT-E-02#13/3/1`'s, whose
300 ms budget makes both its files `referenced-budget` on any host (927 ms in d5-r1). So that pair
served as the stock-replay reference, with no record the timing rule can excuse (its
`AT-E-02#13/2/1` ran with the seam, so the budget-timing rule judges it by 600,000 ms, which no
replay reaches: a difference there FAILs for any helper under test), and as the records
of a kit built at `27136655` or at a later commit with the same `plugin/`, cases and fixtures
(runbook A-1). R-4-linux-start-time and R-4-linux-start-time-floor were skipped in both (this Mac
holds no `node:20` or `perl:5.28-slim` image); they make no helper call records, so the record
set is the d5old pair's plus the third step's. The recording checkout was removed afterwards; the
fixture times the records were made with (runbook A-1's `touch -r` reads them from that checkout)
are in each `recording.json`, `fixtures.files[<path>].mtime_ns`, for all 1,039 files under
`tests/fixtures`. Under load averages of 6 to 9 from other sessions:
- `tools/golden-record --compare tmp/golden-d5-r1 tmp/golden-d5-r2`: `DETERMINISM: PASS (1096
  records compared, 0 differences, 0 of them in calls after a parallel step; 29 calls of parallel
  steps not compared)`;
- a stock replay of `tmp/golden-d5-r1` at `27136655` (a 54-byte checkout, the system TMPDIR,
  the same fake home, `--jobs 3`, 722 s): `REPLAY: PASS (1125 records: 1096 pass, 0 fail, 29
  skipped; helper perl)`, with no TIMING line.

Before the d5old2 pair, the reference pair was the d5old pair, `tmp/golden-d5old-r1` and `-r2`
(made as `tmp/golden-d5-r1` and `-r2` at `df90bcd5`, the merged
head; plugin digest `828ac4cd8e5a`; d5-r1 under load averages of about 8 to 25,
d5-r2 under about 3 to 23; both runner pids of 5 digits; 1,124 records each, every
one `mtime_exact`). They hold `AT-E-02#13/2/1` run over its 8,000 ms budget with no seam (8,732
and 8,571 ms): its sweep copied five parts and wrote part 6 as `referenced-budget`, where a run
within the budget writes it `ref-only` at the 50 MB cap. Each of the nine recordings at that
commit whose time was read ran it at 8,521 to 9,962 ms, at load averages from 4 to 230 [I: cause
unknown; a kit's `tmp/golden-r8`, recorded at `5bebe640` under the same `nice -n 15`, ran
it at 6,645 ms, and the d4 pair at 6,851 and 7,826 ms]; that is why the step now sets the seam. A
replay of the d5old pair has three outcomes for that record: PASS when the replay's own budget
runs out at the recorded part (part 6), TIMING when it runs out at an earlier part (the
budget-timing rule), and FAIL when the replay runs within the budget (part 6 then reads
`ref-only`) or differs in anything else; so it was no set of kit records. Its compare gave
`DETERMINISM: PASS (1095 records compared, 0 differences ...)`, and a stock replay of d5old-r1 at
`df90bcd5`'s plugin `REPLAY: PASS (1124 records: 1094 pass, 0 fail, 1 timing-dependent (TIMING
lines), 29 skipped; helper perl)` in 1,464 s with `--jobs 3`. It lacks `AT-E-02#13/3/1` and was
not replayed at `27136655`; it is kept for the record only.

Before the d5old pair, the reference pair was the d4 pair.
`tmp/golden-d4-r1` and `tmp/golden-d4-r2` (at the commit that became `4e7cd8b`
when its branch was rebuilt with the same plugin, cases and fixtures; made one after the other
with `tools/golden-record --out tmp/golden-d4-rN --tmpdir <dir>`) were the reference
recordings: 1,124 records each, every one `mtime_exact`, each with its `recording.json`. They
keep the path lengths the d3 pair had, which the replays and the Windows kit rely on: the
recording checkout's path is 54 bytes (`lens.REPO`, the kit's `records_repo_length`), and the
runner's TMPDIR is a `mktemp -d` folder in the system temp folder (`/private/var/folders/...`,
71 bytes as a real path), so `$TMP` is 92 bytes plus `/c<N>` (79 plus `/c<N>` for the 377
`tmp_base: "repo"` records). Replay them under a TMPDIR whose real path is at most 68 bytes,
as the default system one is (56): `tools/helper-replay` stages the plugin under
`<TMPDIR>/replay-stage-XXXXXXXX/stage/` and pads it to the recorded `$PLUGIN` real path (105
bytes; run.pl zero-pads the pid in its temp folder name `store-h-<pid>-<hex>` to 5 digits, so
`$TMP` and the plugin's real path have this length whatever pid the recording's runner had), which a 71-byte TMPDIR overshoots by one byte, so the records that print the plugin's
path (a resume block's `bytes`) fail there.

Under load averages of 30 to 280 from other sessions:
- `tools/golden-record --compare tmp/golden-d4-r1 tmp/golden-d4-r2`: `DETERMINISM: PASS (1095
  records compared, 0 differences ...; 29 calls of parallel steps not compared)`;
- a stock replay of `tmp/golden-d4-r1`: `REPLAY: PASS (1124 records: 1095 pass, 0 fail, 29
  skipped)`;
- the three mutants of the review of c8bd426, each a copy of `plugin/` replayed with
  `--plugin`, fail on it: a helper that writes back each `.json` it reads with the same bytes
  (`util::read_file`, `watch::io::slurp`) fails 632 records ("mtime kept from before the call
  vs written during the call"); one that skips `lock.pm`'s owner-record writes (`_write_record`
  returns at once) fails 154 (the lock files: "mtime written during the call vs kept from
  before the call"); one that moves each `.json` it reads to another fraction of the same
  second (`Time::HiRes::utime`, bytes and whole second kept) fails 632.

Over the 40 non-concurrent records of AT-AC-02, AT-BD-01, AT-C-07, AT-M5-04 and AT-Q-01..07,
replayed in d3-r1 (whole seconds) and d4-r1: stock Perl passes all 40 in both; the same-bytes
mutant fails 7 in d3 and 34 in d4, the lock mutant 2 and 5, the fraction mutant 34 and 34 (a
moved fraction differs from the whole-second time the replay restored, so the older records
catch it too).

Records made before the H-1 merge (`fc62573a`) no longer replay at
the port's head. A stock replay of `tmp/golden-d4-r1` at `f5129098` (a 54-byte checkout, the
system TMPDIR, `--jobs 3`) gave `REPLAY: FAIL (1124 records: 1005 pass, 89 fail, 1
timing-dependent, 29 skipped)`; at `4eb8f617` the same records pass. At `69579a47` the same
replay gave 90: the 89 and HT-PB-01#204/43 (`$[20].pid`, the pid normalisation), which passed
alone, so load-dependent. Both causes come with the
H-1 cherry-pick (release-0.1.1c's `dbbeff82`, here `b45e046d`):
- 77 records hold Perl's warning `Use of uninitialized value $r in split at
  $PLUGIN/helper/lib/skills/core.pm line 253.` in their stderr, and that commit's comment edit at
  the top of skills/core.pm moves the line to 254 (`stderr: ... b'ills/core.pm line 253.' vs
  b'ills/core.pm line 254.'`). Such a record is tied to that file's line numbers while the
  warning stays.
- 12 records hold the watcher's writes or status line from before the fix: AT-RM-15/16#88/2,
  #88/3 and #88/4 (status now prints `Watcher: writes nothing (...)`), D-12-roots#130/4/1 and
  #130/5/1, D-12-roots-budget#131/1/1, and M3-reconcile-refused-root#145/1, 2, 3, 5 and 6 (rows,
  offsets, alerts and fingerprints the guard no longer writes).

A kit's `tmp/golden-r7` fails the same 3 D-12 records at that head (only its D-12 records were
replayed there). So the d4 pair is not a reference at the port's head; the d5 pair above replaces it. A
kit's records are made at the head the kit is built from (runbook A-1, in a 54-byte checkout).

The pair lives in `tmp/`, which git does not track, so a checkout needs its own copy:
`tests/contract/files.json` leaves `prev-copy` out of `coverage.source_only` because only this
pair calls it (contract-files), and `tools/check`'s X-port step (`tools/contract-files --check
--all-recordings`) judges COVERAGE over the marked recordings it finds. In a checkout that holds
only `tmp/golden-d3-r1` and `-r2` it fails (`the subcommands no record calls are ['prev-copy',
'report', 'watch']`). Copy `tmp/golden-d6-r1` and `-r2`, each with its `.golden-record-out`
mark, into the checkout's `tmp/` before running `tools/check` there.
