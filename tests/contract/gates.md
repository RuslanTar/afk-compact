# Gate plan: tools/gates and the native helper

Each gate of `tools/gates --only` gets one row: what it reads, its native equivalent per
candidate language, the round it lands in, and what it means on Windows. Rust is the picked
language; the Go and Node cells stay as the record of the comparison. The native
helper is called `store` below; `<name>` is the plugin name from `brand.json`.

`tools/contract-gates --check` checks this file against `tools/gates` (its usage text, TEXT_GATES
and main()): the gate list and its order, the Test ids, the Perl source column, the paths each
gate's code names (they must appear under Reads), the round tokens, the R0b list and the
Patterns list below. `tools/contract-gates --write` rewrites the derived cells and the Patterns
list, and keeps the rest. Pattern text in the other cells and sections is a hand-written summary,
and nothing checks it against tools/gates.

Gates: 44, in `tools/gates --only` order.

Columns: **Test ids** are the ids of the gate's entry in the usage text, plus the ids on its
first line: AT-P-05 (names, user-path, markers), BT-01 (stale-name), BT-08 (attribution).
**Perl source** is `yes` when the gate's code reads helper source under `plugin/helper/`. It
either names a helper file, or it reads every file of the plugin folder (`names`, `user-path`,
`markers`, `attribution`, `stale-name`, and the three text rules of `launcher`). Those gates need
a successor. The native helper has no
Perl source: its source lives in a top-level `native/` folder, and its binaries are read by the
byte scan. The other gates read shipped text, the manifest or the
plugin layout, which the port keeps. They stay as they are (`unchanged`), unless native files
are added to what they must cover.
**Round**: R0a-R5 and RW as in the plan's §5.3, `none` (nothing to do) or `retired` (deleted
with Perl).

Windows, for every row: the gates are a dev check in `tools/check` and run on macOS or Linux.
No Windows run of `tools/gates` is planned (the Windows CI workflow runs the replay and the launcher
cases). `.gitattributes` checks every text file out with LF (BH-2), so line ends would not
change a result there. On Windows, `os.path.relpath` prints hits with `\`, so the X-tools probe
patterns, written with `/`, would not match. The Windows cell says what else differs.

| Gate | Test ids | Reads | Perl source | Go | Rust | Node | Round | Windows |
|---|---|---|---|---|---|---|---|---|
| `names` | AT-P-05 | every file of each target (the plugin folder, which holds plugin/helper/, and README.md) as text, against the competitor-name list kept outside the repo; a binary file (a NUL byte in its first 8 KiB) under scripts/ as its runs of printable text (the byte scan, byte_lines), any other binary skipped | yes | R0b: the Go source folder joins the targets in tools/check; R1: a byte scan of `scripts/native/*`, which today's text-only read skips | R0b: `native/` (the tracked helper source) joins the targets in tools/check; R1 (built): the byte scan of `scripts/native/*`; a name of 6 characters or more counts anywhere in a run, since a binary packs its strings with nothing between them | R0b: the source folder joins the targets; the bundle is a text file, so the shipped part is already read | R0b (`native/` as a target), R1 (byte scan of the binaries) | same |
| `user-path` | AT-P-05 | every text file of each target (helper source included): `/Users/`, `/home/`, the login name, the git user.email, the name of the folder that holds the repo; binary files under scripts/ by the byte scan, others are skipped (NUL in the first 8 KiB) | yes | R0b: the Go source folder joins the targets; R1: a byte scan of `scripts/native/*`, which today's text-only read skips; build with `-trimpath` | R0b: `native/` joins the targets (R0a's no-local-paths rule reaches a new tracked folder only by hand); R1 (built): the byte scan of `scripts/native/*`; builds use `--remap-path-prefix` for CARGO_HOME, RUSTUP_HOME and the repo, and the scan proves it worked | R0b: the source folder joins the targets; the bundle is a text file, so it is already read | R0b (`native/` as a target), R1 (byte scan of the binaries), RW (Windows patterns) | `C:\Users\` and `C:/Users/` are not patterns. The Windows binaries are cross-built on macOS, so a leaked path would be a macOS one. RW adds the Windows forms for anything built or packed on Windows |
| `markers` | AT-P-05 | every text file of each target (helper source included): `<!--` and `{{`; binary files under scripts/ by the byte scan: `<!--` and a whole `{{word}}` | yes | R1: the byte scan of `scripts/native/*` also reads `<!--` and `{{` (a marker left in text a binary embeds); Go source is not a target (Go templates write `{{`) | R1 (built): the same byte scan. `native/` is not a target, because Rust writes a literal brace in a format string as `{{`. Measured on a release binary: its one marker is `{{plugin}}`, the placeholder native/src/testkit.rs fills in the fixtures `__test` reads, so BYTE_MARKERS_KNOWN lets each binary hold it once; a second one is a hit | R1: nothing to add, the bundle is a text file and is already read | R1 (byte scan of the binaries) | same |
| `attribution` | BT-08 | every text file of each target (helper source included), binary files under scripts/ by the byte scan, and every commit message reachable from HEAD (`git log`) | yes | R0b: the Go source folder joins the targets; R1: the byte scan of `scripts/native/*`; the git log part is unchanged | R0b: `native/` joins the targets; R1 (built): the byte scan of `scripts/native/*`, each phrase anywhere in a run; the git log part is unchanged | R0b: the source folder joins the targets; the bundle is text, so it is already read | R0b (`native/` as a target), R1 (byte scan of the binaries) | same |
| `stale-name` | BT-01, BT-02 | every text file of each target (helper source included): the brand-shaped names (`⟪X v1`, `/X:handoff`, `X-store`, `X:handoff skill`), the other candidate names (both also in the byte scan of the binaries under scripts/), and the names in `.claude-plugin/plugin.json` and `marketplace.json` | yes | R0b: the Go source folder joins the X-name targets; R1: the byte scan of `scripts/native/*` for the other candidate names and the brand shapes with another name | R0b: `native/` joins the X-name targets; R1 (built): the byte scan of `scripts/native/*` for the other candidate names and the brand shapes with another name. The `launcher` gate's brand-byte check looks for the current brand only, so it does not cover them | R0b: the source folder joins the targets; the bundle is text, so it is already read | R0b (`native/` as a target), R1 (byte scan of the binaries), RW (the Windows entry) | `scripts/<name>-store.exe` matches the `X-store` shape (a `.` does not continue a name). The entry is binary and holds the brand, so this gate skips it. RW adds a byte check that a rename leaves no old name inside it |
| `npm` | BT-06 | names of files and folders inside each folder target: package.json, package-lock.json, npm-shrinkwrap.json, yarn.lock, pnpm-lock.yaml, node_modules/ | no | unchanged | unchanged | unchanged, and binding: an interpreted helper ships as one bundled script (`interp` in MANIFEST), never as an npm package | none | same |
| `skill-desc` | BT-09, AT-S-01 | the frontmatter of every `skills/<name>/SKILL.md` in a folder target: starts `---\n`, description ≤150 characters, trigger phrase in the first 50 | no | unchanged | unchanged | unchanged | none | same |
| `wait-text` | AT-W-01 | skills/** and assets/* (.md, .txt) and README.md as shipped (comments removed, `{{plugin}}` filled in); the main rule in skills/resume/SKILL.md | no | unchanged | unchanged | unchanged | none | same |
| `asset-bytes` | AT-W-02 | assets/resume-context.txt and assets/subagent-instructions.txt, their size as shipped | no | unchanged | unchanged | unchanged | none | same: sizes are counted on LF text |
| `skill-budget` | AT-SK-01 | the Budget line of skills/handoff/SKILL.md, and `call_cap`/`recipe_cap` in the spec-literals block of assets/handoff-spec.md | no | unchanged | unchanged | unchanged | none | same |
| `write-first` | AT-SK-03 | every skills/*/SKILL.md | no | unchanged | unchanged | unchanged | none | same |
| `self-heal` | AT-J-13 | skills/resume/references/self-heal.md (decision table, probe rules), skills/resume/SKILL.md (relaunch line, size cap), assets/resume-context.txt (step 3) | no | unchanged | unchanged | unchanged | none | same |
| `config-defaults` | AT-WD-02, AT-CAP-02, AT-IA-01 | `.claude-plugin/plugin.json` userConfig defaults (watcher, keep_days); the fallbacks in plugin/helper/lib/settings.pm `@KEYS`, plugin/helper/lib/watch/ctx.pm `%DEFAULTS` and the mod's plugin/hooks/lib/config.ts `DEFAULTS`, each against the manifest, and plugin/helper/lib/paths.pm (the state root's default paths) | yes | a Go table generated from settings.pm `@KEYS` and ctx.pm `%DEFAULTS` by tools/build (its `--check` keeps it current); the gate compares it with the manifest too. When Perl leaves, the source of truth flips to the Go table | the same, as a generated `settings_table.rs` (key, type, fallback, export class) under native/src; the gate reads it beside settings.pm while Perl ships, and alone after | the same, as a generated module | R1 | none: a text read |
| `launcher` | AT-PK-01 | the built plugin folder: no top-level bin/; `scripts/<name>-store` (a file, mode 0755, no recorder words outside test builds); the 8 hooks/hooks.json commands; scripts/native/ (MANIFEST lines, file names per target, exe mode 0755, no other files but SHA256SUMS and THIRD_PARTY_NOTICES, no brand bytes); `*.exe binary` in .gitattributes when an .exe ships; every text file of the plugin folder (helper source included: launcher_hits walks files_of(target)) and the byte scan of the binaries under scripts/ for the launcher's folder, "on the Bash PATH" and bare calls | yes | R0a done (shim v2, MANIFEST, both kinds); R0b: the three text rules (launcher-dir, bash-path, bare-call) also run over the Go source folder; R1: `store-<os>-<arch>[.exe]` binaries on `exe` lines, and the byte scan of `scripts/native/*` for the three text rules | R0a done; R0b: the three text rules (launcher-dir, bash-path, bare-call) also run over `native/`, because the helper's messages and usage text (today in the .pm/.pl files the rules read) move there; R1: the six targets of the pinned toolchain as `store-<os>-<arch>[.exe]` on `exe` lines, mode 0755 in the git tree (tools/release makes them; none ships yet), and (built) the byte scan of `scripts/native/*` for the three text rules (a string the binary embeds) | R0a done; R0b: the three text rules over the source folder; R1: one `interp` line (`node`, min version, script) and the script, which is text and already read | R0a (shim and manifest, done), R0b (the three text rules over `native/`), R1 (binaries, and the byte scan for the three text rules), RW (Windows entry and hooks.json form) | On Windows, Python's `os.stat` makes the mode bits from the read-only flag and the file extension: an extensionless file reads as 0666, an `.exe` as 0777. So both mode checks fail there: the launcher's (`scripts/<name>-store`) and native_hits' check of every MANIFEST `exe` file (`store-<os>-<arch>` reads as 0666, `store-windows-<arch>.exe` as 0777). Both must read the mode from the git tree (`git ls-files -s`, 100755). RW changes HOOK_CMD to the hooks.json form the probes pick (tests/windows/probes/PROBES.md) and adds `scripts/<name>-store.exe` |
| `template-shape` | AT-TX-01 | skills/handoff/references/handoff-template.md, §5 to §8 | no | unchanged | unchanged | unchanged | none | same |
| `lint-texts` | AT-TX-03 | `lint_ids` and `lint_texts` in the spec-literals block of assets/handoff-spec.md | no | unchanged | unchanged | unchanged | none | same |
| `section-caps` | — | skills/handoff/references/handoff-template.md (§2's section caps and its `sum about N.NK`), `section_caps` in the spec-literals block of assets/handoff-spec.md | no | unchanged | unchanged | unchanged | none | same |
| `xref` | AT-TX-05 | the headings of skills/handoff/references/handoff-template.md, assets/handoff-spec.md, skills/handoff/SKILL.md, skills/resume/SKILL.md and skills/resume/references/self-heal.md, and every cross-reference in the shipped text docs and assets/handoff-turn.txt | no | unchanged | unchanged | unchanged | none | same |
| `no-args-inline` | AT-TX-06, AT-WB-15 | skills/** and assets/* (.md, .txt); the plugin's top README.md is excluded | no | unchanged | unchanged | unchanged | none | same |
| `readback` | AT-TX-07 | the R8 section of skills/resume/SKILL.md | no | unchanged | unchanged | unchanged | none | same |
| `no-run-text` | AT-TX-08, AT-SR-10, AT-SR-01, AT-CK-08, AT-CK-13 | skills/resume/SKILL.md, assets/resume-context.txt (line 1.), Step 2 of skills/handoff/SKILL.md; since 0.1.x also assets/handoff-instructions.txt, assets/handoff-spec.md, skills/handoff/references/handoff-template.md, skills/report/SKILL.md and skills/status/SKILL.md | no | unchanged | unchanged | unchanged | none | same |
| `stalled-def` | AT-TX-12 | §4 **Stalled** of assets/handoff-spec.md, assets/resume-context.txt, the STALLED row of skills/resume/references/self-heal.md | no | unchanged | unchanged | unchanged | none | same |
| `prod-reads` | AT-PR-06 | R7 and R9 of skills/resume/SKILL.md, the lease line of skills/resume/references/self-heal.md | no | unchanged | unchanged | unchanged | none | same |
| `call-form` | AT-PK-02, AT-PK-04, AT-PK-03 | every skills/*/SKILL.md (and the .md/.txt beside it), assets/handoff-spec.md, skills/handoff/references/handoff-template.md, and the mod-assembled assets/resume-context.txt, assets/checkpoint-nudge.txt and assets/handoff-turn.txt | no | unchanged | unchanged | unchanged | none | same; how a `<store>` call runs from a Windows shell is a W item (platform.json), not this gate |
| `ic-desc` | AT-IC-11 | the descriptions of skills/resume/SKILL.md and skills/handoff/SKILL.md | no | unchanged | unchanged | unchanged | none | same |
| `clear-life` | — | every text of skills/** and assets/* (no `/clear` kills or loses background work; CL-02's "Move to background and exit"), `dies_on` in assets/handoff-spec.md, the gate line and report item of skills/handoff/SKILL.md and skills/handoff/references/handoff-template.md, R5 of skills/resume/SKILL.md | no | unchanged | unchanged | unchanged | none | same |
| `nudge-folder` | AT-TX-13 | assets/checkpoint-nudge.txt (step 3, the Dirty line) | no | unchanged | unchanged | unchanged | none | same |
| `export-classes` | AT-WB-08 | `.claude-plugin/plugin.json` userConfig keys; the type and export-class columns of plugin/helper/lib/settings.pm `@KEYS`, and its `%ENUM` | yes | the generated table of `config-defaults`, with its export-class and enum columns; the gate checks the classes there | the same, in `settings_table.rs` | the same, in the generated module | R1 | none: a text read |
| `settings-sections` | AT-ON-02 | `.claude-plugin/plugin.json` userConfig keys; `%SECTION` and `@SECTIONS` of plugin/helper/lib/settings.pm (each key's section and tier) | yes | the generated table of `config-defaults`, with each key's section and tier | the same, in `settings_table.rs` | the same, in the generated module | R1 | none: a text read |
| `no-network` | AT-WB-11 | plugin/helper/cmd/report.pl and each plugin/helper/lib module its `use`/`require` lines name, followed (12 files today): no code line matches NETWORK (see Patterns). Two gaps are listed under Findings | yes | `go list -deps` of the watchexport package has no `net`, `net/http`, `crypto/tls` or `golang.org/x/net`, plus a source scan for `syscall.Socket` | the R0b item below: an allow list for the crate graph, and a source scan of the whole crate (main.rs included) with `skills/inventory.rs` as the one named exception; the runtime half in R4 | the import graph from the watchexport entry reaches no `node:net`, `node:http`, `node:https`, `node:http2`, `node:tls`, `node:dgram` or `node:dns`, and uses none of the globals `fetch`, `WebSocket` or `EventSource` | R0b (first: the static half), R4 (the runtime half, with slice E's `report`) | The static half reads source, so it is the same everywhere; the windows-sys features are an allow list that holds no `Win32_Networking*` or `Win32_NetworkManagement*` feature. The runtime half on Windows waits on the Windows route |
| `export-schema` | AT-WB-01 | the `%SCHEMA` entries of plugin/helper/lib/watch/export_schema.pm; every .pm, .pl and .ts under plugin/helper and plugin/hooks (tests/ and *.gen.ts skipped) for rc::emit, log_row, ctx::log/log_event and the mod's log() | yes | one Go event registry that the row writer takes, checked against the schema table generated from export_schema.pm; the mod's log() names are still read from the .ts | landed: tools/build renders `native/src/watchexport/schema_table.rs` from export_schema.pm (tools/lib/export-schema.pl), and over `native/` the gate renders it again, compares, and looks for the `ev` of each literal row the Rust code writes in it. Planned further: an `Ev` enum (or one `const` table) that the row writer takes, so a row name is never a free string; the gate reads the registry and the mod's log() names and compares them with the generated schema table; an ast-grep rule refuses a string literal as a row name | the same as a frozen object, with a lint rule | R1 (registry), R4 (export schema as a generated table) | none: a text read (over `native/`: it runs the Perl dump of export_schema.pm) |
| `report-skill` | AT-WB-15, AT-RS-01 | skills/report/SKILL.md (description, one `<store> report` call, no log reads, REVEAL/COPY not run) | no | unchanged | unchanged | unchanged | none | same |
| `no-age-rule` | AT-ST-06 | plugin/helper/lib/reconcile.pm, plugin/helper/lib/copies.pm and plugin/helper/lib/postcompact.pm: no code line matches FILE_TIME (file-time reads; see Patterns) | yes | an ast-grep rule banning `ModTime()` and `Sys()` stat times in the age-sensitive packages | an ast-grep rule over the reconcile, copies and postcompact modules banning `.modified()`, `.accessed()`, `.created()`; any method or field whose name holds `mtime`, `atime`, `ctime`, `birthtime`, `last_write_time`, `last_access_time` or `creation_time` on a type from `std::os::unix::fs::MetadataExt` (`mtime`, `mtime_nsec`, `atime_nsec`, `ctime_nsec`), `std::os::linux::fs::MetadataExt` and `std::os::macos::fs::MetadataExt` (`st_mtime`, `st_atime`, `st_ctime`, `st_birthtime` and their `_nsec` forms) or `std::os::windows::fs::MetadataExt` (`last_write_time`, `last_access_time`, `creation_time`); `libc::stat`, `libc::fstat`, `libc::lstat` and the `st_mtime`/`st_mtimespec` fields of `libc::stat`; and the `filetime` crate. Each banned form gets one planted fault the rule must catch | a rule banning `mtime`, `mtimeMs`, `atime`, `ctime` and `birthtime` of fs.Stats in those modules | R2 | the same source rule; Windows has a creation time and last-write and last-access times, which `.created()` and `std::os::windows::fs::MetadataExt`'s `creation_time()`, `last_write_time()` and `last_access_time()` read: all banned (the rule above names them) |
| `perl-utf8` | AT-P5-06 | every .pm and .pl under plugin/helper: non-ASCII on a code line needs `use utf8` | yes | none needed: Go source is UTF-8 by definition | none needed: rustc refuses source that is not UTF-8 | none needed: the bundle is read as UTF-8 | retired (kept while Perl ships) | none |
| `one-sub` | AT-P5-13 | every .pm and .pl under plugin/helper, read together: no named sub with a body is defined twice in one package (`main` file by file) | yes | none needed: the Go compiler refuses a second definition | none needed: rustc refuses a second definition | none needed: the type check refuses a second definition | retired (kept while Perl ships) | none |
| `approvals` | — | the `## Approvals` skeleton and §4.2 block of skills/handoff/references/handoff-template.md, Rule 3 of skills/resume/SKILL.md, step 4 of assets/resume-context.txt, §12 and sections_main of assets/handoff-spec.md, the explicit-gate lists of skills/handoff/SKILL.md, assets/handoff-instructions.txt and skills/resume/references/self-heal.md, and every text for the banned wordings | no | unchanged | unchanged | unchanged | none | same |
| `model-pin` | — | every .ts under hooks/ (the compact, submit and command calls: no model, effort, fallback model or agent), `.claude-plugin/plugin.json` userConfig keys (none names a model) | no | unchanged: the mod stays TypeScript | unchanged: the mod stays TypeScript | unchanged | none | same |
| `queue-text` | AT-QA-06 | assets/queue.md (## Handoff, ## Resume, at most 1,600 bytes, the R8 `Queue:` line), the pointer lines of skills/handoff/SKILL.md, skills/handoff/references/handoff-template.md and skills/resume/SKILL.md | no | unchanged | unchanged | unchanged | none | same |
| `risk-corpus` | AT-SR-09 | tests/fixtures/risk/corpus.tsv and the risk literals of assets/handoff-spec.json (risk_reference, risk_classes, outward_classes, the production and HARD secret patterns), run by Python's `re` | no | unchanged: the gate runs the spec's patterns itself; the native reading of them is held by tests/vectors/regex-spans (class risk) | unchanged, as Go | unchanged, as Go | none | same |
| `store-flags` | — | every `<store> <command> --flag` in skills/** (skills/handoff/SKILL.md, skills/handoff/references/handoff-template.md, skills/report/SKILL.md, skills/resume/SKILL.md, skills/resume/references/self-heal.md, skills/status/SKILL.md), assets/* (assets/checkpoint-nudge.txt, assets/handoff-instructions.txt, assets/handoff-spec.md, assets/handoff-turn.txt, assets/queue.md, assets/resume-context.txt, assets/subagent-instructions.txt) and README.md; `%KNOWN` of plugin/helper/main.pl, each plugin/helper/cmd/<command>.pl parser (plugin/helper/cmd/report.pl among them) and the modules it calls (plugin/helper/lib/copies.pm, plugin/helper/lib/paths.pm, plugin/helper/lib/postcompact.pm, plugin/helper/lib/reconcile.pm, plugin/helper/lib/settings.pm, plugin/helper/lib/watch/ctx.pm, plugin/helper/lib/watch/export_schema.pm), and the flags the mod passes (plugin/hooks/lib/config.ts) | yes | R0b: the native command and flag table (generated from tests/contract/cli.json, which contract-cli holds against the Perl parsers) joins the Perl parsers as what a flag must name | R0b: the same, the native args tables under `native/` | R0b: the same, the generated module | R0b (the native flag table beside the Perl parsers), retired with Perl for the Perl half | none: a text read |
| `readme-pins` | — | README.md of each plugin folder target and the pages of a docs/ target (the three pinned headings, the Edit(~/.local/state/…) allow rule, installation.md's cc_min), brand.json (cc_min), the Claude Code badge of every Markdown target | yes | none needed: it reads only Markdown headings (README.md, a docs/ target's pages) and the brand file, and `native/` ships no Markdown | none needed: it reads only Markdown headings (README.md, a docs/ target's pages) and the brand file, and `native/` ships no Markdown | none needed: it reads only Markdown headings (README.md, a docs/ target's pages) and the brand file, and `native/` ships no Markdown | R0b (`native/` joins the targets: nothing there to read) | same |
| `test-stage` | — | every entry of a folder target (a `.store-test-stage` or `.test-consent-home` file anywhere under it) and, where the folder is in a git work tree, `git ls-files` for those names | yes | none needed: it reads entry names only, never a file's text, and the same two names are refused under `native/` when it joins the targets | none needed: it reads entry names only, never a file's text, and the same two names are refused under `native/` when it joins the targets | none needed: it reads entry names only, never a file's text, and the same two names are refused under `native/` when it joins the targets | R0b (`native/` joins the targets: no marker may sit there either) | same |
| `planning` | — | the git index of the repository tools/gates sits in (`git ls-files`) and, unless --no-git-log, the paths each commit reachable from HEAD adds (`git log`) | no | unchanged | unchanged | unchanged | none | same; skipped when the tree is not the top of its own work tree |
| `changelog` | — | a file target named CHANGELOG.md, through tools/changelog-lint (Keep a Changelog 2.0.0 under the house rules) | no | unchanged | unchanged | unchanged | none | same |

## R0b: the gates to re-create

R0b re-creates the static half of one gate before any slice code exists, and adds the new
source folder `native/` to four per-line gates and to the `launcher` gate's three text rules.
Everything else that replaces a Perl-source read lands later (the Round column):
`config-defaults` and `export-classes` in R1, `export-schema` in R1 and R4, `no-age-rule` in R2,
the byte scan of the binaries (`names`, `user-path`, `markers`, `attribution`, `stale-name`,
`launcher`'s text rules) in R1, and the `no-network` runtime half in R4. `perl-utf8` is
retired with Perl.

1. `no-network` (AT-WB-11; the privacy promise of the report path). Its static half lands in
   R0b with the crate skeleton, so the first native line is written under it. The skeleton's
   `native/src/watchexport/` starts as an empty module. Rust parts:
   - **Crate graph.** `cargo metadata --locked --format-version 1 --all-features
     --filter-platform <target>`, for each of the six targets, resolves only the allowed crates
     (with `--all-features`, so an optional dependency that only a non-default feature turns on
     is in the graph the list reads; the gate also reads every `[[package]]` of Cargo.lock, which
     holds the optional ones whatever the features): the pinned list (regex,
     regex-automata, regex-syntax, fancy-regex, aho-corasick, memchr, bit-set, bit-vec, libc,
     windows-sys, windows-link). Any other crate fails, so an HTTP or TLS crate (hyper,
     reqwest, ureq, rustls, native-tls, openssl, curl, tokio, mio, socket2) cannot come in as a
     dependency. A name is not enough: each resolved package must come from the crates.io
     registry (`source` is `registry+https://github.com/rust-lang/crates.io-index`) with its
     Cargo.lock `checksum`, so a path or git dependency, or a `[patch]` or `[replace]` entry,
     named like a pinned crate (a local `memchr`) fails. A dependency marked `optional = true`
     fails unless its crate is on the pinned list. native/Cargo.toml holds no `path =` or
     `git =` dependency and no `[patch]` or `[replace]` table. Cargo reads a `.cargo/config.toml`
     (or `.cargo/config`) in the folder it runs in and in every folder above it, then
     `$CARGO_HOME/config.toml`: the only one allowed is native/.cargo/config.toml, which holds
     no `paths =` and no `[source]` replacement (vendored code); any other, from native/ up to
     `/` and in the toolchain's CARGO_HOME, fails the gate (a `[source]` there brings in
     vendored code, a `[profile]` or `rustflags` there changes the shipped bytes), and
     tools/native-build refuses to build while one is there. The
     windows-sys features are an allow list: each feature native/Cargo.toml turns on is named
     in the gate's list, and any other fails. A deny pattern (`Win32_Networking*`) would let
     `Win32_NetworkManagement_WNet` or a later networking feature through. The list never holds
     a `Win32_Networking*` or `Win32_NetworkManagement*` feature, nor a feature that looks up
     or loads code at run time: `Win32_System_LibraryLoader` (LoadLibraryW and GetProcAddress,
     the Windows form of the dlopen and dlsym the libc list refuses) and `Win32_System_Com`
     (CoCreateInstance reaches the WinHTTP and XMLHTTP objects).
   - **Which files.** Scan every `.rs` file under `native/src/`, `main.rs` included. main.rs
     does the argv dispatch, the hook-mode guard and the brand read before any subcommand runs,
     so a scan that starts at `watchexport/` would miss it, as the Perl walk misses main.pl
     (finding 1). Code can also be compiled in from outside that folder, so the scan refuses:
     - a `#[path = "…"]` attribute (it points a `mod` at any file), and a `cfg_attr` that holds
       `path`, `link` or `link_name` (`#[cfg_attr(unix, path = "../x.rs")] mod x;` is the same
       attribute behind a condition), outer or inner (`#![cfg_attr(…)]`);
     - the `include!`, `include_str!` and `include_bytes!` macros, outside a named allow list
       (file, macro and a literal path under `native/`). An `include!` of
       `concat!(env!("OUT_DIR"), …)` is never allowed: it is how a build script's generated
       code comes in;
     - a crate build script: `native/build.rs`, or a `build =` key in native/Cargo.toml. None
       is planned. If one becomes needed, it is scanned under every rule here, and the files
       it writes are refused as `include!` targets all the same.
     One file is a named exception: `skills/inventory.rs`, the port of the inventory TCP probe
     (`_listening` in plugin/helper/lib/skills/inventory.pm, lines 148-163). A second rule keeps
     it off the report path: no file reached from `watchexport/` (through `mod`,
     `use crate::…`, `crate::…::` paths and `super::`) is `skills/inventory.rs`.
   - **What every other file must not hold.**
     - `std::net`, `std::os::unix::net` or the socket types `TcpStream`, `TcpListener`,
       `UdpSocket`, `UnixStream`, `UnixListener`, `UnixDatagram` and `ToSocketAddrs`, matched
       after every `use` tree is expanded to full paths (groups, nested groups, `self`, `as`
       renames), so `use std::{io, net};` counts as `std::net`. Paths are matched on tokens, in
       `use` trees and in expression and type paths alike, never on text: whitespace and
       comments between segments are dropped (`std :: net`, `std::/**/net`), and a raw
       identifier's `r#` is stripped (`std::r#net::TcpStream`, `use std::{io, r#net};`), so every
       spelling rustc takes for the same path is the same path to the gate;
     - a renamed std, core, alloc, libc, windows_sys or windows_link (`use std as s;`,
       `use ::std as s;`, `extern crate std as s;`, `use libc as c;`,
       `extern crate libc as c;`): after one, `s::net::TcpStream` or
       `(host, 80).to_socket_addrs()` through `use s::net::*;` names no refused path. A glob
       import of libc, windows_sys or `std::net` (`use libc::*;`) is refused for the same
       reason: the scan cannot see which names it brings in;
     - a libc name that is not on the gate's libc allow list. The list names each libc
       function and constant the crate uses, per file (the R1 slices add theirs, with a
       reason). It is an allow list because a deny list of socket calls misses forms such as
       `libc::syscall(libc::SYS_socket, …)`, `SYS_connect`, `accept4`, `connectx` (macOS),
       `getnameinfo` and `gethostbyaddr` (reverse DNS), and `gethostbyname2` and
       `gethostbyname_r`. The list never holds those, nor `socket`, `connect`, `bind`,
       `listen`, `accept`, `sendto`, `sendmsg`, `getaddrinfo`, `gethostbyname`, `syscall`,
       `dlopen` or `dlsym` (a symbol looked up at run time and cast to an `extern "C" fn`
       pointer needs no extern block). The check reads every form: a `libc::name` path,
       `use libc::{name, …}` and nested groups, `use libc::name as n`;
     - an `extern` block, a `#[link]` or `#[link_name]` attribute, or a `link!` macro call
       (`windows_link::link!`, `windows_targets::link!`, or a bare `link!` brought in by a
       `use`): `windows_link::link!("ws2_32.dll" "system" fn connect(…))` declares a DLL
       import with no extern block in the source text, and a hand-declared `getaddrinfo`
       needs neither libc nor a path. A later need gets a named allow entry (file and symbol,
       never one of the symbols above);
     - `windows_sys::Win32::Networking` or `windows_sys::Win32::NetworkManagement` (beside the
       feature allow list above);
     - inline or global assembly: `asm!`, `global_asm!` and `naked_asm!` in any spelling
       (`core::arch::asm!`, `std::arch::asm!`, a bare `asm!` after `use core::arch::asm;`, a
       renamed import). A raw `syscall` instruction opens a socket with no libc name, no extern
       block and no path the rules above see;
     - a `macro_rules!` body that builds a path from a fragment: a metavariable as a path
       segment or root (`std::$m::TcpStream`, `$k::net`, `$($p)::*`). A text scan for
       `std::net` does not see `use std::$m::TcpStream;` called as `m!(net)`. Every other
       `macro_rules!` is listed by name in the gate's macro list (file, macro, reason), so a new
       one is read by hand before it is allowed.
   - **Planted faults**, one per form, each in a temp copy and each must fail the gate:
     `use std::net::TcpStream;` in `watchexport/`; the same line in main.rs;
     `use std::{io, net};`; `std::r#net::TcpStream` in an expression; `use std::{io, r#net};`;
     `std :: net :: TcpStream`; `std::/**/net::TcpStream`;
     `use std::os::unix::net::UnixStream;`; `use std as s;` with
     `s::net::TcpStream`; `extern crate std as s;`; `use libc::{socket, connect};` with a call;
     `use libc::*;` with a `sendto(…)` call; `use libc as c;`;
     `libc::syscall(libc::SYS_socket, …)`; `libc::getnameinfo(…)`; `libc::gethostbyaddr(…)`;
     `libc::accept4(…)`; `libc::dlsym(…)`; a libc name the allow list does not hold (say
     `libc::getpwnam`), which fails though it is no socket call; an
     `unsafe extern "C" { fn getaddrinfo(…); }` block; a `#[link(name = "…")]` attribute;
     `windows_link::link!("ws2_32.dll" "system" fn connect(…));`;
     `#[path = "../x.rs"] mod x;`; `include!("../x.rs");`;
     `include!(concat!(env!("OUT_DIR"), "/gen.rs"));`; a `native/build.rs`;
     `use crate::skills::inventory;` in `watchexport/`; a `ureq` dependency in Cargo.toml
     (crate graph); a `ureq = { version = "…", optional = true }` dependency turned on only by
     a non-default feature (crate graph, `--all-features`); the windows-sys features
     `Win32_Networking_WinSock`,
     `Win32_NetworkManagement_WNet` and `Win32_System_LibraryLoader`;
     `#[cfg_attr(unix, path = "../x.rs")] mod x;`; `#![cfg_attr(all(), link(name = "c"))]`;
     `core::arch::asm!("syscall", …)`; `use core::arch::asm as a;` with `a!(…)`;
     `global_asm!(…)`; a `macro_rules! m { ($x:ident) => { use std::$x::TcpStream; } }` called
     as `m!(net);`; a new `macro_rules!` that is not on the macro list; a `memchr = { path =
     "../memchr" }` dependency; a `[patch.crates-io] memchr = { git = "…" }` entry; a
     `.cargo/config.toml` with `paths = ["../vendor/memchr"]`.
   - **What the static half covers.** For the Rust crate, both Perl gaps under Findings, as far
     as the forms above go: every file compiled from `native/` is read, because the forms that
     pull in other files are refused (finding 1); and no libc name outside the allow list, no
     socket type, no hand-declared import, no assembly and no path built in a macro passes
     (finding 2); the pinned crates are the crates.io ones by source and checksum, not a local
     crate under a pinned name. It does not cover a child
     process: `report` starting `curl` through `std::process::Command` passes the scan, just
     as `system('curl …')` passes the Perl gate. It does not read the pinned crates' own code
     (their build scripts and macros); the crate allow list limits that to crates with no
     network code, and libc and windows-sys are reached only through the names the allow lists
     hold. The runtime half covers both, for the code a case runs.
   - **Runtime half: R4, not R0b.** It needs a native `report`, which arrives with slice E
     (R4). The current case AT-WB-11-no-network makes Perl's `socket` and `connect`
     die (CORE::GLOBAL), which cannot reach a native binary. It also runs
     `perl -e … main.pl report` itself, not through the launcher, so under
     `run.pl --helper native` it still tests Perl. R4 adds a new or rewritten case that runs
     the binary's `report` under an OS network deny: on macOS `sandbox-exec` with
     `(deny network*)`, on Linux `unshare -rn` or Docker `--network none`. It asserts exit 0 and
     one zip. Windows waits on the Windows route.
2. `names` (AT-P-05): tools/check adds `native/` (the tracked helper source, outside the plugin
   folder) to this gate's targets, so the helper's text stays covered once it is Rust. R0a's
   no-local-paths rule reaches a new tracked folder only by hand.
3. `user-path` (AT-P-05): the same `native/` target.
4. `attribution` (BT-08): the same `native/` target for its file scan. Its git log part already
   reads every commit. The text scan counts each phrase unless a letter or digit joins it on
   either side (`regenerated with` is no hit; `_`, `-` and punctuation do not join, so `_..._`,
   `x_`, `-x` and hyphenated compounds such as `AI-` or `re-` before the phrase still hit). The
   letter or digits of an escape right before the phrase do not join either: `\n`, `\r`, `\t`,
   `\xHH`, `\uHHHH` and a `%HH` percent escape, as commit text looks inside string literals,
   JSON and URLs. The R1 byte
   scan of the binaries uses no such bound, since string literals there can sit back to back;
   it states its own rule when it lands.
5. `stale-name` (BT-01): the same `native/` target, in X-name.
6. `launcher` (AT-PK-01): its three text rules (launcher-dir, bash-path, bare-call) run over
   `native/` too. Today they read every text file of the plugin folder, so they read the helper's
   messages and usage text in its .pm and .pl files (a planted `# run <name>-store status` in a
   copy's helper/lib/util.pm fails the gate). launcher_hits returns nothing for a target without
   `.claude-plugin/plugin.json`, so passing `native/` as a target is not enough: tools/gates
   splits the three rules out of launcher_hits and runs them on the `native/` target as well.
   The bin/, hooks.json and scripts/native/ checks stay on the plugin folder only.
7. `store-flags` (TG-01, from the 0.1.11 merge): every `<store> <command> --flag` in the shipped
   text must be a command and a flag the native helper takes as well as Perl. R0b's first
   native flag table (generated from tests/contract/cli.json, which `tools/contract-cli` holds
   against the Perl parsers) joins `%KNOWN` and the Perl parsers as what the gate reads; when
   Perl goes, the Perl half is retired and the native table stays.
8. `readme-pins` (from the 0.1.11 merge): it walks a target's Markdown, so its code counts as a
   Perl-source read, but it reads only headings, README.md, a docs/ target's pages and the brand
   file. `native/` joins its targets with the per-line gates; it ships no Markdown, so nothing
   else changes.
9. `test-stage` (from the 0.1.17 merge): it walks a folder target, so its code counts as a
   Perl-source read, but it reads entry names only (the helper's test-stage marker and the
   consent seam's). `native/` joins its targets with the per-line gates, so no marker may sit
   there either; nothing else changes.

## Patterns (derived from tools/gates)

The patterns of the gates that name a helper file, as tools/gates has them (the Python source of
each `re.compile` argument). `tools/contract-gates --write` rewrites this list, and `--check`
names any pattern that changed, so a change in tools/gates (finding 2's fix, say) shows up here.

- `stale-name` `ATTRIBUTION`: `r"(?:(?<=\\[nrt])|(?<=\\x[0-9a-f]{2})|(?<=\\u[0-9a-f]{4})|(?<=%[0-9a-f]{2})|(?<![^\W_]))(?:Co-Authored-By|Generated with|noreply@anthropic\.com|claude\.ai/code)(?![^\W_])"`
- `stale-name` `BYTE_TEXT`: `rb"(?:[\t\x20-\x7e]|[\xc2-\xdf][\x80-\xbf]|[\xe0-\xef][\x80-\xbf]{2}|[\xf0-\xf4][\x80-\xbf]{3}){6,}"`
- `stale-name` `BYTE_WIDE`: `rb"(?:[\t\x20-\x7e]\x00){6,}"`
- `stale-name` `BYTE_ATTRIBUTION`: `r"Co-Authored-By|Generated with|noreply@anthropic\.com|claude\.ai/code"`
- `stale-name` `FORMER_NAME_DECL`: `r"^our @FORMER_NAMES = \('[a-z0-9-]+'(?:, '[a-z0-9-]+')*\);$"`
- `stale-name` `FORMER_NAME_RS_DECL`: `r'^pub const FORMER_NAMES: &\[&str\] = &\["[a-z0-9-]+"(?:, "[a-z0-9-]+")*\];$'`
- `stale-name` `NAME_SHAPES[0]`: `r"⟪/?([^\s⟫/]+) (?:v1|n=)"`
- `stale-name` `NAME_SHAPES[1]`: `B + r"/([A-Za-z0-9_{}@<>-]+):(?:handoff|resume|status|settings)\b"`
- `stale-name` `NAME_SHAPES[2]`: `B + r"([A-Za-z0-9_{}@<>]+(?:-[A-Za-z0-9_{}@<>]+)*)-store" + E`
- `stale-name` `NAME_SHAPES[3]`: `B + r"([A-Za-z0-9_{}@<>-]+):handoff skill"`
- `config-defaults` `SETTINGS_ROW`: `r"^\s*\[(\w+)\s*=>\s*'(\w+)',\s*('(?:[^'\\]|\\.)*'|-?\d+(?:\.\d+)?),\s*'(\w+)'\]"`
- `config-defaults` `ENUM_BLOCK`: `r"^our %ENUM = \((.*?)\);"`
- `config-defaults` `TITLE_DEFAULT`: `r" \[default(?:: empty = (?P<meaning>[^\]]+)| (?P<value>.+?)(?: = (?P<vm>[^\]]+))?)\]\Z"`
- `export-classes` `SETTINGS_ROW`: `r"^\s*\[(\w+)\s*=>\s*'(\w+)',\s*('(?:[^'\\]|\\.)*'|-?\d+(?:\.\d+)?),\s*'(\w+)'\]"`
- `settings-sections` `SECTION_ROW`: `r"^\s*(\w+)\s*=>\s*\[qw\((\w+)\s+(\w+)\)\],?\s*$"`
- `settings-sections` `SECTION_ID`: `r"^\s*\[(\w+)\s*=>\s*'[^']*'\],?\s*$"`
- `no-network` `NETWORK`: `r"\b(?:IO::Socket|LWP|HTTP::Tiny|Net::)"`
- `no-network` `USE_MOD`: `r"^\s*(?:use|require)\s+([A-Za-z_][\w:]*)\s*[;(\s]"`
- `export-schema` `EV_WRITERS[0]`: `r"rc::emit\(\s*'([a-z][a-z0-9_]+)'"`
- `export-schema` `EV_WRITERS[1]`: `r"log_row\(\s*\$[a-z]+,\s*'([a-z][a-z0-9_]+)'"`
- `export-schema` `EV_WRITERS[2]`: `r"(?:ctx::log|log_event)\(\s*\$[a-z]+,\s*'([a-z][a-z0-9_]+)'"`
- `export-schema` `EV_WRITERS[3]`: `r"\blog\(\s*[a-z]+,\s*[a-zA-Z.()]+,\s*'([a-z][a-z0-9_]+)'"`
- `export-schema` `EV_WRITER_RS`: `r'\b(?:emit|emit_with|log_row|log)\(\s*(?:&?(?:mut )?[a-z_.]+,\s*)?"([a-z][a-z0-9_]+)"'`
- `export-schema` `RS_TESTS`: `r"^#\[cfg\((?:test|all\(test, unix\))\)\]\n(?:#\[[^\n]*\]\n)*mod \w+ \{.*?^\}"`
- `no-age-rule` `FILE_TIME`: `r"(?:^|[\s(!])-[MAC]\s+[$\"'_]|\bstat\s*\(.*\)\s*\)?\s*\[\s*(?:8|9|10)\s*\]|\$s\[\s*(?:8|9|10)\s*\]|" r"->\s*mtime\b|\bmtime\b"`
- `perl-utf8` `USE_UTF8`: `r"^\s*use\s+utf8\s*;"`
- `one-sub` `PERL_PACKAGE`: `r"\s*package\s+([\w:]+)"`
- `one-sub` `PERL_SUB`: `r"\s*sub\s+(\w+)\s*(?:\([^)]*\)\s*)?(\{|#|$)"`
- `store-flags` `ATTRIBUTION`: `r"(?:(?<=\\[nrt])|(?<=\\x[0-9a-f]{2})|(?<=\\u[0-9a-f]{4})|(?<=%[0-9a-f]{2})|(?<![^\W_]))(?:Co-Authored-By|Generated with|noreply@anthropic\.com|claude\.ai/code)(?![^\W_])"`
- `store-flags` `MARKERS`: `r"<!--|\{\{"`
- `store-flags` `BYTE_TEXT`: `rb"(?:[\t\x20-\x7e]|[\xc2-\xdf][\x80-\xbf]|[\xe0-\xef][\x80-\xbf]{2}|[\xf0-\xf4][\x80-\xbf]{3}){6,}"`
- `store-flags` `BYTE_WIDE`: `rb"(?:[\t\x20-\x7e]\x00){6,}"`
- `store-flags` `BYTE_ATTRIBUTION`: `r"Co-Authored-By|Generated with|noreply@anthropic\.com|claude\.ai/code"`
- `store-flags` `BYTE_MARKERS`: `r"<!--|\{\{[A-Za-z_]+\}\}"`
- `store-flags` `FORMER_NAME_DECL`: `r"^our @FORMER_NAMES = \('[a-z0-9-]+'(?:, '[a-z0-9-]+')*\);$"`
- `store-flags` `FORMER_NAME_RS_DECL`: `r'^pub const FORMER_NAMES: &\[&str\] = &\["[a-z0-9-]+"(?:, "[a-z0-9-]+")*\];$'`
- `store-flags` `NAME_SHAPES[0]`: `r"⟪/?([^\s⟫/]+) (?:v1|n=)"`
- `store-flags` `NAME_SHAPES[1]`: `B + r"/([A-Za-z0-9_{}@<>-]+):(?:handoff|resume|status|settings)\b"`
- `store-flags` `NAME_SHAPES[2]`: `B + r"([A-Za-z0-9_{}@<>]+(?:-[A-Za-z0-9_{}@<>]+)*)-store" + E`
- `store-flags` `NAME_SHAPES[3]`: `B + r"([A-Za-z0-9_{}@<>-]+):handoff skill"`
- `store-flags` `COMMENT`: `r"[ \t]*<!--.*?-->"`
- `store-flags` `BLOCKING_READ`: `r"\bblocking (?:[\w-]+ )?read\b"`
- `store-flags` `NOTIFICATION_WAIT`: `r"\bwait(?:s|ing)? (?:for|on) (?:(?:a|an|the|its|your|their) )?(?:[\w-]+ ){0,3}" r"notifications?\b"`
- `store-flags` `BARE_SLEEP`: `r"(?i:\bsleep)\s+(?:\d|N\b|<[a-z_-]+>)"`
- `store-flags` `FOREGROUND_WAIT`: `r"\b(?:wait(?:s|ing)? in the foreground|foreground wait|bounded wait|" r"block on it in the foreground)\b"`
- `store-flags` `NEGATION`: `r"\b(?:never|not|no)\b"`
- `store-flags` `CLAUSE_START`: `r"[.;:]|\b(?:then|but|otherwise|else)\b"`
- `store-flags` `SUBCLAUSE`: `r"\b(?:if|when|whenever|until|unless|once|after|before|while|because|since)\b[^,]*,"`
- `store-flags` `COMMA_JOINER`: `r"\s*(?:so|and)\b"`
- `store-flags` `COMMA_IMPERATIVE`: `r"\s*" + VERBS + r"\b"`
- `store-flags` `DANGLING_NEGATION`: `r"\b(?:never|not|no)\s*$"`
- `store-flags` `NEG_LIST_HEAD`: `r"\b(?:never|not|no)\s+[a-z-]+\s*$"`
- `store-flags` `LIST_WORD`: `r"^\s*[a-z-]+\s*$"`
- `store-flags` `LIST_LAST`: `r"\b(?:or|nor)\s*$"`
- `store-flags` `LIST_NEXT`: `r"^\s*,?\s*(?:or|nor)\s+" + VERBS + r"\b"`
- `store-flags` `STORE_WAIT`: `r"(?:[\w{}@<>-]+-store|<store>) wait\b"`
- `store-flags` `MAIN_RULE`: `r"notification wakes you"`
- `store-flags` `EDIT_PER_LINT`: `r"one Edit per LINT line"`
- `store-flags` `SPEC_BLOCK`: ````r"^```json spec-literals[ \t]*\n(.*?)\n```[ \t]*$"````
- `store-flags` `HEAL_HEADER`: `r"^\|\s*#\s*\|\s*Finding \(first matching row wins\)\s*\|"`
- `store-flags` `RELAUNCH_LINE`: `r"foreign handoff['’]s recipe is never relaunched"`
- `store-flags` `RESUME_STEP3`: `r"^(?:\[[a-z-]+\] )?3\. "`
- `store-flags` `HOOK_CMD`: `r'^"\$\{CLAUDE_PLUGIN_ROOT\}/([^/"]+)/([^/"]+)-store" hook ([A-Za-z]+)( --page [1-3])?$'`
- `store-flags` `BASH_PATH`: `r"\bon the Bash PATH\b"`
- `store-flags` `NATIVE_EXE`: `r"^store-(darwin|linux|windows)-(amd64|arm64)(\.exe)?$"`
- `store-flags` `TEMPLATE_GONE`: `r"^- \*\*(Caps|Where|Secret gate|Manifest|Blocking|Advisory)\b"`
- `store-flags` `WHY`: `r"\bWhy\b[\w ]{0,12}:"`
- `store-flags` `TEMPLATE_CAPS_RE`: `r"Section caps in characters \(sum about (\d+(?:\.\d)?)K\): (.*?)\.$"`
- `store-flags` `TEMPLATE_CAP_ITEM`: `r"^([A-Z][a-z]+(?: [a-z]+)?) (\d{1,3}(?:,\d{3})*)\b"`
- `store-flags` `XREF_TEMPLATE_RE`: `r"\btemplate §(\d+(?:\.\d+)?)|\btemplate rule (\d+)"`
- `store-flags` `XREF_TEMPLATE_SELF_RE`: `r"(?<!template )\brule (\d+)\b"`
- `store-flags` `XREF_SPEC_RE`: `r"\bspec §(\d+)"`
- `store-flags` `XREF_STEP_RE`: `r"\bSteps? (\d+)(?:\.(\d+))?(?:[–-](\d+))?\b"`
- `store-flags` `XREF_RESUME_RE`: `r"(?<![\w-])(R\d+|5[a-d])(?![\w-])"`
- `store-flags` `ARGS_INLINE`: `r"\$ARGUMENTS\b"`
- `store-flags` `STALLED_SPEC`: `r"^- \*\*Stalled\*\*.*?\(a\) ([^.;)]+)"`
- `store-flags` `FRONTMATTER_BANNED`: `r"^(allowed-tools|disable-model-invocation)\s*:"`
- `store-flags` `CLEAR_FORBIDDEN`: ``r"\b(?:die|dies|lost|stops?|killed|ends?|gone)\s+(?:on|by|after)\W{0,6}/clear\b" r"|`/clear` and session end end|can no longer be resumed" r"|^\|\s*B-\S.*\|\s*/clear\b[^|]*\|"``
- `store-flags` `CLEAR_EXIT_FORBIDDEN`: `r'only "Move to background and exit" keeps' r"|unless (?:the user|you) (?:picks?|moves?|moved)\b[^.]*background"`
- `store-flags` `SETTINGS_ROW`: `r"^\s*\[(\w+)\s*=>\s*'(\w+)',\s*('(?:[^'\\]|\\.)*'|-?\d+(?:\.\d+)?),\s*'(\w+)'\]"`
- `store-flags` `ENUM_BLOCK`: `r"^our %ENUM = \((.*?)\);"`
- `store-flags` `TITLE_DEFAULT`: `r" \[default(?:: empty = (?P<meaning>[^\]]+)| (?P<value>.+?)(?: = (?P<vm>[^\]]+))?)\]\Z"`
- `store-flags` `SECTION_ROW`: `r"^\s*(\w+)\s*=>\s*\[qw\((\w+)\s+(\w+)\)\],?\s*$"`
- `store-flags` `SECTION_ID`: `r"^\s*\[(\w+)\s*=>\s*'[^']*'\],?\s*$"`
- `store-flags` `NETWORK`: `r"\b(?:IO::Socket|LWP|HTTP::Tiny|Net::)"`
- `store-flags` `USE_MOD`: `r"^\s*(?:use|require)\s+([A-Za-z_][\w:]*)\s*[;(\s]"`
- `store-flags` `EV_WRITERS[0]`: `r"rc::emit\(\s*'([a-z][a-z0-9_]+)'"`
- `store-flags` `EV_WRITERS[1]`: `r"log_row\(\s*\$[a-z]+,\s*'([a-z][a-z0-9_]+)'"`
- `store-flags` `EV_WRITERS[2]`: `r"(?:ctx::log|log_event)\(\s*\$[a-z]+,\s*'([a-z][a-z0-9_]+)'"`
- `store-flags` `EV_WRITERS[3]`: `r"\blog\(\s*[a-z]+,\s*[a-zA-Z.()]+,\s*'([a-z][a-z0-9_]+)'"`
- `store-flags` `EV_WRITER_RS`: `r'\b(?:emit|emit_with|log_row|log)\(\s*(?:&?(?:mut )?[a-z_.]+,\s*)?"([a-z][a-z0-9_]+)"'`
- `store-flags` `RS_TESTS`: `r"^#\[cfg\((?:test|all\(test, unix\))\)\]\n(?:#\[[^\n]*\]\n)*mod \w+ \{.*?^\}"`
- `store-flags` `LOG_READ`: `r"\b(?:Read|Grep|cat|grep|tail|less|head)\b[^.]*\blogs?\b"`
- `store-flags` `NEGATED_LOG_READ`: `r"\b(?:Do not|Never|never|don't)\b[^.]*\b(?:read|open|grep)\b[^.]*\blogs?\b"`
- `store-flags` `FILE_TIME`: `r"(?:^|[\s(!])-[MAC]\s+[$\"'_]|\bstat\s*\(.*\)\s*\)?\s*\[\s*(?:8|9|10)\s*\]|\$s\[\s*(?:8|9|10)\s*\]|" r"->\s*mtime\b|\bmtime\b"`
- `store-flags` `USE_UTF8`: `r"^\s*use\s+utf8\s*;"`
- `store-flags` `PERL_PACKAGE`: `r"\s*package\s+([\w:]+)"`
- `store-flags` `PERL_SUB`: `r"\s*sub\s+(\w+)\s*(?:\([^)]*\)\s*)?(\{|#|$)"`
- `store-flags` `APPROVALS_BANNED`: `r"approvals never carry|Approvals \(verified\)"`
- `store-flags` `GATE_CARRY_LINE`: `r"production write.*force-push, published-history rewrite"`
- `store-flags` `MODEL_PIN_CALL`: `r"\$\.(session\.compact|prompt\.submit|command\.run)\s*\("`
- `store-flags` `MODEL_PIN_KEY`: `r"(?<![\w$.])(model|effort|fallbackModel|agent)\s*:|\.\.\."`
- `store-flags` `OBJECT_LITERAL_ARG`: `r"^\s*\{.*\}\s*$"`
- `store-flags` `QUEUE_WORDS`: `r"(?i)queue|lane adopt|--lane\b|the lane is held|lane is held elsewhere"`
- `store-flags` `SEGMENT_SPLIT`: `r"\|\||&&|[|;&\n]"`
- `store-flags` `STORE_CALL`: ``r"<store>[ \t]+([a-z][a-z-]*)([^`\n|;&]*)"``
- `store-flags` `STORE_FLAG`: `r"(?<![\w-])--([a-z][a-z0-9-]*)"`
- `store-flags` `HELPER_KNOWN`: `r"my %KNOWN = map \{ \$_ => 1 \} qw\(([^)]*)\)"`
- `store-flags` `PERL_OPTS`: `r"skills::cli::opts\((.*?)\);"`
- `store-flags` `PERL_ARGS_PARSE`: `r"args::parse\((.*?)\);"`
- `store-flags` `PERL_LITERAL_FLAG`: `r"eq '--([a-z][a-z0-9-]*)'|\\A--([a-z][a-z0-9-]*)="`
- `store-flags` `PERL_ENTRY`: `r"\\&((?:skills|watch)(?:::\w+)+)::(\w+)|\b((?:skills|watch)(?:::\w+)+)::(\w+)\("`
- `store-flags` `STATE_RULE`: `r"Edit\(~/\.local/state/"`
- `store-flags` `DOC_HEADING`: `r"^#{1,6}[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*$"`
- `store-flags` `CC_BADGE`: `r"img\.shields\.io/badge/Claude_Code-([^-/)?\s]+)"`
- `store-flags` `TESTED_IN_TEXT`: `r"tested against \**([0-9]+\.[0-9]+\.[0-9]+)"`
- `store-flags` `CLOG_RELEASE`: `r"^## \[[0-9]+\.[0-9]+\.[0-9]+\]"`
- `store-flags` `CI_PIN`: `r"""^\s*CLAUDE_CODE_VERSION:\s*["']?([^"'\s]+)"""`

## Perl-source checks outside tools/gates (not checked by this file)

- The runner builtin `no_age_rule` (tests/helper/run.pl) uses the same pattern as the
  `no-age-rule` gate, and moves with it in R2.
- The runner builtin `floor_lint` stays Perl-only and is deleted with Perl.
- The watch driver AT-WB-01-schema greps the helper's .pm files for the `ev` writers. Native: the
  event registry, checked against the schema (slice E).
- The watch case AT-WB-11-no-network: its runtime half, see R0b item 1. It also has its own
  static half, which reads watch/export.pm, watch/export_schema.pm, watch/bundle.pm and
  cmd/report.pl for the NETWORK pattern. That half is retired with Perl; the R0b source scan
  replaces it.
- The watch driver X-floor (AT-P-11 for the watch files: the L1-L3 floor lint over watch.pm,
  cmd/watch.pl and lib/watch/*.pm) reads helper Perl source. Retired with Perl: it guards the
  Perl 5.28 floor, and the native helper's floor is the pinned toolchain.
- The watch driver AT-P5-05-watch-utf8 (`use utf8` in every watch source file) reads helper
  Perl source. Retired with Perl: rustc refuses source that is not UTF-8.

## Findings (not fixed here: tools/gates is outside this plan)

Findings 1 and 2 were probed on scratch copies of plugin/, run as
`tools/gates <copy> --names /dev/null --no-git-log --only no-network`:
1. **The `no-network` walk misses the core libraries.** It follows only report.pl's own
   `use`/`require` lines: 12 files, all report.pl and watch/*.pm. But main.pl loads 42 core
   libraries for every subcommand (the `for my $lib (qw(util jsonc sha ctx ...))` loop), and the
   report path calls into some of them, for example `secrets::scan` (watch/export.pm),
   `settings::resolve` (watch/export.pm, watch/ctx.pm) and `roots::check` (watch/ctx.pm). A
   `use HTTP::Tiny;` appended to helper/main.pl or to helper/lib/roots.pm passes the gate:
   exit 0. The same line appended to helper/lib/watch/export.pm is caught: exit 1. The runtime
   half covers only the code the case runs.
2. **The pattern misses the core `Socket` module and the socket builtins.** NETWORK (see
   Patterns) names IO::Socket, LWP, HTTP::Tiny and Net::, but skills/inventory.pm opens its
   probe with `use Socket ();`, `socket(...)` and `connect(...)`. The same three, appended to
   helper/lib/watch/export.pm, pass the gate: exit 0.
3. **The helper's text loses its per-line gates after the port.** `names`, `user-path`,
   `markers`, `attribution` and `stale-name` read every text file of the plugin folder, so
   today they read the helper's .pm and .pl files. After the port the helper's source lives in
   `native/`, which tools/check does not pass to tools/gates (it passes `plugin` and README.md),
   and the binaries were skipped: a NUL in the first 8 KiB makes text_of() return None. The
   `launcher` gate's brand-byte check in `scripts/native/` looks for the current brand only.
   Closed: `native/` is a target since R0b (all but `markers`), and since R1 the binaries under
   `scripts/` are read as runs of printable text (byte_lines) for the five rows and for the
   `launcher` gate's three text rules (launcher-dir, bash-path, bare-call).
4. **`user-path` has no Windows form** (`C:\Users\`, `C:/Users/`). See its row.
