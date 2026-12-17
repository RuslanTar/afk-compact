# R0a contracts

**Port history.** Commit hashes written in this file and in the contract files beside it
(`cli.json`'s `perl_has` values among them) name release commits of this line or commits of the
port's local archive, the port branch r0b at 3263e992. The port's later work is part of the port
commit and is named by what it did, with no hash; see PORT-DEBT.md, Port history.

The helper port's contracts (R0a). Each file has its own check, and X-port
(`tools/check integration`) runs every one with `--check`:

| File | What it holds | Check |
|---|---|---|
| `cli.json` | subcommands, flags, value forms, exits and replies | `tools/contract-cli --check --vectors` (the vectors run in a fresh `cv-*` folder in /tmp, whatever `$TMPDIR` is) |
| `env.json` | environment variables the shim, the helper and the mod read or set | `tools/contract-env --check` |
| `files.json` | every file the helper reads or writes, its form, lock and mode | `tools/contract-files --check` |
| `platform.json` | the Windows items | `tools/contract-platform --check` |
| `platform.schema.json` | the JSON schema `platform.json` must validate against | `tools/contract-platform --check` |
| `gates.md` | each gate of `tools/gates` and its native successor | `tools/contract-gates --check` |
| `inventory/*.tsv` | the Perl source inventories | `tools/inventory-gen --check` |

The scope of `contract-env`'s launcher checks (TESTFLAG, its reading of the shell text, and
XCHECK, the comparison with the shells' own reading): they guard the launcher against honest
edits that read the environment or set the test switch by an unexpected route. Its refusals and
the comparison with bash's prints of the launcher (by default, with extglob and with history
expansion) cover the spellings the PR #2 review found in its rounds 1 to 6. Text bash prints as
written (a word's text, a here-document's body, bash 3.2's text of a command substitution) relies
on the refusals alone. Code review remains the guard against launcher text obfuscated on purpose.
With no bash on the host no print is compared, and the summary line says so with a WARN. Out of
scope, as `PATH` is: an environment that runs code in the shell (`PS4` under an xtrace imported
from `SHELLOPTS` or `BASH_ENV`, before the launcher's first command; `BASH_FUNC_*` functions, in
place of the commands they name),
since such an environment can already set `PATH`.

Brand tokens: no JSON contract names the plugin (brand.json's name) or a name made from it
literally, since `tools/check`'s BT-02 renames the plugin in a copy of the tree and runs X-port
there. `{{brand}}` is the name (`plugin/scripts/{{brand}}-store`), `{{brand_re}}` the name as a
regular expression (files.json's token `brand`) and `{{BRAND}}` the name upper-cased with `-` as
`_` (env.json's `{{BRAND}}_LAUNCH`). Each tool fills them from brand.json when it reads its
contract, `--write` writes them back, and a literal name fails (BRAND, tools/lib/contract_cite.py).
The build's own `{{plugin}}` in a quoted src/ template line is no brand token.

`cli.json` fields added with the 0.1.11 merge (tools/contract-cli's header gives the full rules):
- `mod_by_hand`, per subcommand: `{src, anchor, unread, flags, note}`. It names a mod call whose
  argv the scan cannot read (`[...].concat(...)`), the scan's exact reasons and the flags that
  call may pass; an entry that no unreadable call needs is reported.
- A session-id form's `by_hand` with `via` `{src, anchor}`: where an args subcommand hands the
  id to a library sub that checks it (cache, usage), `by_hand` says why the scan cannot see the
  check and `via` names the hand-over line.
- `k.*` keys (and `k.*.x`) under a `maps` object: they describe the values (and their keys) of a
  free-form map whose own keys are not listed.

## Decisions recorded here

- ROOT 46: caps.tsv's scan S4 stays wide (every scalar or array count compared with a 4+ digit
  literal, so time budgets and bands are rows too): it fails closed; their `decision` cells stay
  blank until each slice decides.
- ROOT 47: the latent spellings a review of the contracts named (form modifiers and anchors,
  print spellings, the env child-start and locale spellings, the gates parameter binding, the caps
  spellings) are closed where a site exists (aef7172, b823695, 3c4746d, fbc4b93). The rest have no
  site in today's Perl, so they are R0b review items: when native code or a Perl change brings one
  of these spellings in, review the check that should see it by hand (the review's examples are
  in that review's report, not in this repository).

## Port fixes

`cli.json` describes Perl, which the native helper copies, except where a port fix has it
differ: those places are `cli.json` `port_fixes` (PF-1 to PF-14: the three fixes and
`receipt`'s non-ASCII digits, the six small flaws, CW-1, T11-Q3's two
parts, and H-1's watcher refusal guard). Each entry gives the native rule, what Perl does and the Perl line it changes.

- **Tags.** A flag, form, rule or vector that a fix overrides still pins Perl and names the fix
  in `port_fix` (`"PF-6"`, or a list), and its text says what the native helper does instead
  (for example the save-copy `--from` form and its `<dir>` vector, the three `--since` forms and
  their impossible-date vectors, status's `--sid` flag, handoff-turn's `close\n` vector, the 34
  forms whose `end` is `dollar-before-final-newline`, receipt's four unicode forms, the init_sid
  `--sid` forms, handoff-turn's three verbs). A port built from `cli.json` reads a tagged entry
  through its fix's native text. A tagged vector keeps Perl's answer and gives `native`, the
  native helper's answer to the same input (the keys its own answer uses: exit, stderr, stdout,
  json_has ... for an argv vector; error, opt, rest for a parser vector; taken for a --since
  vector), so it stays a native test: `tools/contract-cli --check --vectors --helper
  cmd=<native>` runs the argv vectors with that helper, a tagged one against `native` and every
  other one against its own answer (the parser-level vectors wait for the native `__test`
  entry). Run with `cmd=/usr/bin/perl <plugin before CW-1>/helper/main.pl` it passes every
  untagged argv vector and every PF-11 `native` answer, and fails the PF-2, PF-4, PF-5 and PF-8
  ones, which that Perl lacks. `tools/contract-cli --check` requires the tag where it can tell
  the contradiction (PORT FIX TAG; its header lists the cases), and both ways on a vector: a tag
  of a fix it can tell (PF-2 to PF-6, PF-8, PF-11) on a vector whose input that fix does not
  change is refused, as a tag would swap the vector's answer for `native`. It also refuses a tag
  that names no fix or a fix that does not cover the subcommand, a PF-12 or PF-13 tag on any
  `cli.json` entry (their tests are vector lines and scenarios), a tagged vector without
  `native`, `native` on an untagged vector and a `native` equal to Perl's answer (PORT FIX
  NATIVE). A contradiction it cannot tell (a free-text `test`) is tagged by hand.
- **Tests.** Each fix has scenarios in `tests/scenarios` (`pf-*`) that Perl fails (known red) or
  that need a native helper, or `tests/vectors` lines tagged `port_fix` (`out` the native answer,
  `perl_out` Perl's; PF-13), and a `PORT-DEBT.md` row keyed by its id (`Ruling PF-<n>: ...`,
  pending until the native helper meets it). `tools/contract-cli --check` and `tools/port-debt`
  hold them together.
- **Retiring a fix Perl gains.** When a Perl change brings a fix to Perl (PF-11 when the
  CW-1 change reaches the port's Perl), the entry stays and gains `"perl_has": "<commit>"`; its
  scenarios drop their `known_red` mark (contract-cli then refuses the mark), its tags and Perl
  text are rewritten to the new Perl (the tags go where Perl now agrees), and its ledger row's
  Native twin becomes `not needed: Perl has it since <commit>` (the native helper then simply
  copies Perl).

- **Today's helper.** The rows say "Perl here unchanged": this branch changes no Perl. PF-1 to
  PF-4 are the compiled helper's alone. Of the six small flaws,
  PF-5, PF-6, PF-9 and PF-10 (the launcher for PF-10) are
  also fixed in today's Perl helper in 0.1.1; PF-7 and PF-8 stay
  port-only. `PORT-DEBT.md` lists that half under "Owed to today's helper", each item with the
  commit it landed in (all four have: the 0.1.11 merge, below). PF-14 (H-1, the watcher refusal
  guard) is the same: it is
  made in today's Perl (the roots-guard series). It is the first to
  land: that series (merged into release-0.1.1c at c341efa1) is carried into
  the port's Perl, so PF-14 has `perl_has` `c341efa1`, its five `tests/scenarios/pf-watch-roots-guard*.json`
  carry no known red mark, and its entry states H-1's rules 1-5 (the refusal reads each root's
  `{ok}`; a root that exists as a folder is asked as it is; any other in one `--stdin` call of both
  `./` forms, read as NUL-separated 4-field records; the command-line form when its name is not
  NFC-stable; repo_check's slash-only ask a known gap), with vectors in
  `tests/vectors/roots_guard.jsonl`. When a Perl or launcher fix lands on the branch today's helper ships from and
  reaches the port's Perl, its entry gains `perl_has` as above. The 0.1.11 merge brought PF-5, PF-6, PF-9
  and PF-10 (640644a4, 0.1.1's Perl fixes) and PF-11 (2150935b, the cw-1 series) to this
  branch's Perl: their entries have `perl_has`, their scenarios no mark and their ledger rows say
  `not needed: Perl has it since <commit>` (`tools/port-debt` holds a `perl_has` and its row
  together). PF-8 stays port-only: settings.pm `_unset` is unchanged, and
  tests/scenarios/pf-unset-values.json is known red on `status --keep-days '${foo}'` (its `log
  --log-dir` caller writes under the default folder on both sides since RF-2 made a relative root
  root-invalid).

`env.json` notes GIT_OPTIONAL_LOCKS (PF-1) and PERL_BADLANG (PF-10).

## Known check gaps

A check passes some changes that should fail. The first table holds the gaps accepted
as known; the second holds the other known gaps, which are not ruled on.
The tables hold the gaps known when they were written: those the contracts reviews found in `contract-cli`,
`contract-gates` and `inventory-gen`'s `json-emit.tsv`, the `inventory-gen` sites and the
`contract-files` fields the earlier reports left unchecked, and what plain `contract-cli
--check` leaves to `--vectors`. They are not a survey of every check: a field or kind of change
that no row names is not thereby proven checked, and a gap found later gets a row in the second
table. The contract text is right today (OCG-10 was not; its about text is narrowed now), but the
check would not notice it going wrong in these ways. Treat the named fields as unchecked when you
edit them, and review such edits by hand until the planned fix lands. Perl changes at these
fields' src lines are unchecked too: re-read the listed fields when reviewing a Perl change. Each
gap was shown by planting the change (the plant ids in each row, described under "Plants" below)
and seeing the check pass. For `cli.json` the check is `--check --vectors`, as X-port runs it
(`tools/check` PORT_CHECK_ARGS): every `contract-cli` plant in these rows also passes with
`--vectors` (all re-run so), except OCG-14's, which is about plain `--check`.

### Accepted gaps

| Id | Check | What passes that should fail | Plants | Planned fix |
|---|---|---|---|---|
| KCG-1 | `contract-cli` JSON replies (`json_shape_problems`, `json_static_problems`); `inventory-gen` JSON CLI DIFFERS | JSON reply facts are checked one way only: printed output must fit what is listed, but what is listed need not be true. A phantom key behind `conditional`, a wider type (`string` to `string\|null`, or any JSON type), listed keys replaced by `maps`, and an enum value dropped or invented all pass, also with `--vectors` and after `inventory-gen --write` (begin is `Not compared` in `json-emit.tsv`). Perl changes pass too: a Perl change that assigns a new value on a `values_src` line (B04: begin's repin result becomes `'unknown'` or `'refused'`; C08: checkpoint pushes a new `timeouts` value on the same line), and a narrower or changed type, also one a case contradicts (A35: ident `pid` `number\|null` to `number`; B18: begin `repin.held_by` `string` to `number` while HT-B-01 asserts `"22222222"`). | A01-A05, A39, A41, B04, B18, A35, C08 | Enums both ways: every word a `values_src` line can assign is a value, and a case's value of an enum key is in its values; a key with `values_src` lines needs an enum. `conditional` cites a src that prints the key, checked like holes' `values_src`. `maps` needs a src that builds the object in a loop or hash copy. A listed type that no vector, case or literal shows needs a `types_by_hand` src, and a case's JSON value must fit the listed type. |
| KCG-2 | `contract-cli` reply patterns (`_format_problems`, `pattern_wider_problems`, `reply_format_problems`, `refusal_problems`) | A hole's pattern class is never compared with what the source puts there, so narrowing or widening a hole passes (sweep `([0-9]+\|-)` to `([0-9]+)` although sweep prints `// '-'`; claim `^REFUSED: no-watch$` to `^REFUSED: \S+$`). The PATTERN WIDER check runs on 5 of the 14 non-REFUSED line replies with literal alternatives and skips the other 9 without a report (an unreadable print, an exit list holding 3, or `loose`). | A08, A21, A38, B03, B01, A22 | Fail closed: a reply that is not `loose` and whose print cannot be read needs `holes` or `loose`. Run PATTERN WIDER for exit lists holding 3. Read `// '<lit>'` defaults and `?:` literals as alternatives the hole must accept. Each hole of a tight pattern needs `holes` values or a class justified at a src. Pin the patterns tightened by earlier reviews with vectors. |
| KCG-3 | `contract-cli` reply forms (`reply_format_problems`, print coverage) | A reply that prints can be relabelled `form: none` (prints nothing) unless a case step prints that line: hook PreCompact's fallback text, publish's `Exported to repository:`, sweep's TOTAL and heal-check's `run:` all pass as `none`. The print-coverage check only asks that the print line is some reply's src or site, whatever its form. | F02, I01, I02, I05, I06 | A reply whose src or sites hold a stdout print cannot be `form: none`; `none` needs a src that returns or exits without printing, and a `text`/`line`/`lines` form must match the print kind. |
| KCG-4 | `contract-cli` exit derivation (exit after print) | At a reply site whose exit the walk cannot derive (55 of 203 sites), the reply's exit list can be changed freely: sweep `WARN quota` (exit 0) set to exit 3, and heal-check's verdict (exits 0 and 3) set to exit 0 both pass. | A18, B16 | A site whose exit the walk cannot derive gives `exit_by_hand` {src, anchor, why}, and `--check` requires it. |

### Other known check gaps (not ruled on)

The planned fixes here are proposals; where a direction is decided, the row names it.

| Id | Check | What passes that should fail | Plants | Planned fix |
|---|---|---|---|---|
| OCG-1 | `contract-cli` flag verbs | A flag's `verbs` list can be dropped or widened. handoff-turn `--reason` without its `[open]` list (every verb would take it) passes, and so does watch `--out` `[report]` to `[report, audit]`, which makes the contract false: `audit_cli` calls `_opts($argv)` without `out => 1` (report.pm:488 against :448 and :436), so Perl's audit refuses `--out` with exit 64. | F12, F13 | Derive each flag's verbs from the parser call of each verb (the `_opts` allow list, the args spec) and compare both ways. |
| OCG-2 | `contract-cli` line order | Partly fixed (ROOT 43): save-copy, heal-check, sweep and publish give an `order` per exit (the slots of their lines in print order); the check refuses an order that misses a line reply of that exit or names a pattern no reply has, and checks each case step's exact stdout and each multi-line `stdout_re` or `stdout_has` item (cut at its `\n`, each piece placed by its fixed prefix) against it, so swapping save-copy's slots (F14o) now fails on 10 save-copy case assertions, and a reversed case regex fails (unit tests `OrderFromCaseRegexes`). Still passing: save-copy's per-reply `line_no`, which no check reads (F14); sweep's order (no case step asserts two sweep lines; its slots are rows, TOTAL and WARN quota) and the exit-3 orders of save-copy, heal-check and publish (no case step asserts two of their ordered lines: publish's three multi-line exit-3 items are LINT lines with their `why:` lines); a case regex piece whose groups span lines, or with no fixed prefix, is passed over. The other subcommands' order is left to the replay (ROOT 43 (b)). | F14, F14s | Derive `line_no` from the order (or drop it); a sweep case step with its rows, TOTAL and a WARN quota line in one multi-line `stdout_re`, and exit-3 steps that assert a VERDICT, REFUSED or LINT line with the line after it; or read the order from the golden records under `--records`. |
| OCG-3 | `contract-cli` reply forms | A print in a loop can be relabelled from `lines` to `line`: sweep's row list as `line` passes. | F01 | A reply whose print sits in a loop must be `lines` (or name why one line). |
| OCG-4 | `contract-cli` reply list | Deleting a `form: none` reply passes: log's exit-0 none reply (R32) and wait's 130/143 none reply (R33). | R32, R33 | Every exit a site can reach without printing needs a `form: none` reply, found by the same walk that finds print sites. |
| OCG-5 | `contract-cli` loose replies and `text` replies | Partly fixed (ROOT 42 first step): the 12 single-print fixed lines lost `loose` and give their whole text (evidence `Evidence:`, `Disposable:`, `Ref-only:`; publish `Not exported:`; lane `mismatch:`; project `nothing is committed:` and `TOTAL`; watch `AUDIT:`; report `TRUNCATED:`, `WITHHELD`, `NOT INCLUDED:`, `SEND:`), so L01-L03, R40 and R41 now fail. 23 replies keep `loose` (the REFUSED catch-alls, the multi-print and computed ones), so queue-add's NOT QUEUED widened to its first word (R46) still passes. A `text` reply's pattern is not compared with its src (from a contracts review; no plant). | R46 | Decision (ROOT 42): exact patterns; next the remaining `loose` waivers, one by one, with a `holes` list where a computed value fills a hole. |
| OCG-6 | `contract-cli` refusal patterns (`refusal_problems`) | An alternative next to a catch-all is not checked: claim's REFUSED pattern gaining `\S+` beside `no-watch` (A21b), and stash's gaining `bogus-reason` (A23) or `gone` (R45b, also with `--vectors`) beside its catch-all `\S+`, all pass. | A21b, A23, R45b | Report a pattern whose alternatives include a catch-all next to literals, and check each literal alternative against the source like the others. |
| OCG-7 | `contract-cli` JSON replies | `optional_keys` can gain a key the source always prints: begin's `optional_keys` gaining `checked_at` passes. | A40 | An optional key needs a src where it can be left out (a condition around its assignment), checked like `conditional`. |
| OCG-8 | `contract-cli` exit verbs | An exit whose src is a shared helper can have its `verbs` cut: project exit 3 `[init, copy]` to `[init]` passes, because the exit's src is the shared `skills/cli.pm:43`. | R74 | An exit with a shared src lists its per-verb sites, and the verbs are derived from them. |
| OCG-9 | `contract-gates` prose cells | A prose cell's text in `gates.md` is not checked: changing the `names` gate's Reads text (Q02) or a Rust cell's `R0b:` to `R9:` (Q32) passes. | Q02, Q32 | Check the parts of a cell a reader acts on (round names, paths, gate ids) against their sources; leave free prose unchecked and say so. |
| OCG-10 | `contract-cli` pattern dialect | `--check` does not compile the reply patterns with node or the Rust regex crate; it lints only the DIALECT constructs (`\A`, lookaround, backreferences and the like) and `\d` (ROOT 44 (b), first lint: the 15 reply patterns that used it write `[0-9]`; the mod copies none of them: plugin/hooks/lib/helper.ts uses `\S`, `.` and `[0-9a-f]`). `\s`, `\S`, `\w` and `.`, which Python, JavaScript and Rust read differently on non-ASCII letters and spaces and on CR, U+2028 and U+2029, pass, and 87 of the 121 reply patterns use one; so does a form text pattern ending in `$`, which in Python also matches before a final newline (from a contracts review). Form patterns keep Perl's own text (`\d` included), and their `classes` says how Perl reads it; the native helper reads `\d` as ASCII in every form (PF-4). | none | Decision (ROOT 44): explicit classes for the rest (a listed space class for `\s` and `\S`, a word class, a rule for `.` and `$`), each with its lint, as the follow-up; then compile every pattern in node and Rust's regex crate in the check. |
| OCG-11 | `inventory-gen` `json-emit.tsv` | The cli column is not a full nested comparison, and hook SessionStart's value types are checked only by its vector: plain `--check` checks its keys, not their types (from a contracts review). | none | Compare `json-emit.tsv` with `cli.json` key by key at every level, types included. |
| OCG-12 | `inventory-gen` site lists | Partly fixed (ROOT 45): readdir sites are a list now (`listing.tsv`: each readdir and list_dir_max call with a hand-written order rule, sort, set or ordered; `LISTING NO ORDER` fails an empty one), so V20 fails. Still passing: a slash written as the escape `"\x2f"` (I83; the tool's header says escapes are not read), and case folding with `fc` or `lc` (I98, I99). The control, a new length comparison (V00), fails as it should. | I83, I98, I99 | Read `\x2f` and `\057` as a slash, as `chr(47)` already is. A case-folding list (fc, lc, uc and `/i` on names) with a decision per site. |
| OCG-13 | `contract-files` entries | Without records only the static part is checked: in a checkout with no golden recording under tmp/ an entry's mode can change, watch.classic `0600` to `0644` (T02-W8m), and pass. X-port now passes `--all-recordings` (every `tmp/golden*` folder tools/golden-record made, ROOT 51), so where a recording exists the plant fails (MODE, 294 writes in golden-d3-r1, which the port's main checkout holds). Every helper entry now names a line that makes its write (a src or also anchor with a call of its write method, else a `write_src`, on 52 entries; a mkdir entry's is a call that makes the folder; ROOT 52), so watch.classic `append` to `rdwr` (T02-W8) fails. A `write_src` is checked for its method only: a line of the same method that writes another path passes (watch.version's write_src at queue.pm:180, which writes queue-caps.json), and so does a folder's at any write that makes parent folders (watch.heal.dir's at evidence.pm:134, `util::append($index, `); the root folders watch, root and disp (write_src) and ancestor (src) all name util.pm:199, mkdir_p's own recursion, which says nothing about where each root is made (planted in a files review; each of the 52 write_src lines was read against the source and does write its entry's path or make its folder). X-port holds the records part only in a checkout that holds a tools/golden-record recording under `tmp/golden*`, and a recording shows the helper as it was when recorded. Fixed for modes and removers: every helper entry with a mode and writers (184 with three temp entries: 181 by mode_src, 3 by mode_from; legacy.copy_source, mode keep and no writers, needs neither) pins it without a recording, by `mode_src` {src, anchor} (the line with the octal literal and no stat, a `umask NNN` line for a file opened without a mode, or for mode keep the line that reads the kept mode with stat or lstat) or by `mode_from` (the entry it is renamed or linked from, same mode); a mode_src line must be one of the entry's own pinned lines, in a sub that holds one, in a sub they call or in a sub that calls them (three calls deep), and a file whose write line passes its own octal mode is held to that line. Every remover (90 entries) has a `removers_src` {<remover>: {src, anchor}} (a list of them, sorted by src, where its code removes the entry at several lines): a removal (a file's unlink, remove_tree or rename; a folder's rmdir, remove_tree or rename) in the code that remover runs, read from its cmd file through the subs it calls. A coverage rule holds removals both ways: files.json `removals` classifies each of the helper's 47 lines that remove or may remove a path (every .pm and .pl under plugin/helper, read with tools/lib/perllex: unlink, rmdir, remove_tree, rmtree, rename, a File::Copy move, and a shell rm, rmdir or mv by system, exec, qx or backticks; a word in a comment, POD, a string or a regex is none, and a `#` in `$#a` starts no comment; a line no row classifies fails): 24 `reach` entries, 24 remove the call's own temp file or claim (`own`), 2 also `replace` a path the call writes again. Each own or replaces row names at least one entry, of a kind the line removes (a file for unlink, a folder for rmdir), with a writer whose code runs the line and a pinned line of its own (src, write_src, also or writes_by) in the same named sub, for own above the removal; so a reach row turned into `own: []`, or into own of an entry that sub never makes (prune.pm:752 or restart.pm:832), fails. Entries were given to the three temp files no entry listed (config.settings_tmp, `settings.json.<brand>-tmp-<n>-<hex>`; root.copy_part and disp.copy_part, util::copy_new's `.<name>.part-<n>-<n>`, which a killed migrate can leave for prune or the loads prune), added watch::io::write_atomic's temp line to watch.tmp, and made restart.pm:1001 a reach row (the grandchild removes the pid record its parent wrote); the two former `none` rows were words in a string or a regex, which the lexer leaves out. An `except` is a reason alone only for a path that lives inside one call (an entry some `own` row names); any other is {why, keep {src, anchor}}, the helper line that keeps the entry (skills/prune.pm:233 for MANIFEST.tsv, watch/prune.pm:72 for <sid>/pending/), run by every subcommand that runs the removal, so an except added with any reason fails; the keep line is another line than the removal, holds no removal itself, and names in its code the deepest part of the entry's path with no placeholder (`MANIFEST.tsv`, `pending`) where a path holds it (beside a `/`, and a file entry's name also as a whole quoted string: `'MANIFEST.tsv'`, `/pending/`; a folder entry's name only beside a `/`), so the MANIFEST keep given to disp.stash, disp.day, disp.evidence.dir or root.evidence.handoff, the removal's own line, another removal line, the pending/ keep given to watch.sid.respawn_out, or a line that names the part as a word (the ledger keep at prune.pm:234 given to root.evidence.handoff, the owner lines at prune.pm:271 and :285 given to disp.stash, the owner lines at :271 and :277 given to the folder disp.stash.dir, which the rmdir at :752 removes) fails; a src is spelled one way (no leading zero, no empty, `.` or `..` part, no `\`, each part spelled as the file is, letter case included), so the removal's own line or a removal line cited as `prune.pm:0735`, `./prune.pm` or `Resumeblock.pm:148` (which a file system that ignores case opens) fails as BAD SRC. No row kind classifies a removal as no call: the earlier `none` kind let a real removal the call pattern did not list (`unlink @stale`, `rmdir for @_`) pass, so every line the scan finds is reach, own or replaces. A reach row names entries by id or as every entry of a kind below a folder entry (prune's unlink at skills/prune.pm:735 reaches every file of an evidence or disposable unit, MANIFEST.tsv and root.tmp excepted with a reason; watch prune's at watch/prune.pm:77 every file of a session set but those under <sid>/pending/), each entry it reaches cites that line in its removers_src, and each removers_src line is a reach row that holds its entry. So dropping both removers and removers_src fails for each of the 88 entries there were (planted for all of them: disp.stash, disp.day, disp.evidence.dir and root.evidence.handoff fail at prune.pm:735 or :752), and the rule found six entries whose code removes them at a second line (watch.sid.pending.post_md and mod_md at copies.pm:126 and :155, root.sessions.loads at plugver.pm:287, root.sessions.loads_drop.record at :337, launch_runtime.refusal at restart.pm:880, watch.sid.respawn_pid at :1082) and one that cited its own lock's release instead of the stale-lock removal (root.sessions.loads_drop.lock: plugver.pm:257). Which entries a reach row holds is read from the code by hand (a removal's path is data flow), so an entry dropped from a row's ids and from its own removers together still passes, an own row may name an entry whose pinned line is above the removal in the same sub without that being the path removed, and a keep line is checked for one literal part of the entry's path where a path holds it, not for the data flow that keeps it (a folder walk such as `_dirs("$bucket/evidence")` at prune.pm:255, the link test at :254 or the cited-path regex at :158 given to root.evidence.handoff, or the manifest list at :313 given to root.evidence.manifest, passes; PORT-DEBT.md, contract checker limits); an under clause holds every entry below its folder, so a new entry there fails until it cites the line or an except says why. So the review's plants fail: keep to 0644 or 0600, prune to sweep in the list alone or in the list and removers_src together (sweep's code holds no prune.pm:752), disp.stash 0600 to 0644, disp.evidence.dir 0700 to 0755 or its removers changed or dropped, a mode_src moved to another write's line, a dropped pin. Each mode_src and removers_src line was chosen from the code the rule reads and checked against it; a removal line is tied to the entries it can reach by its `removals` row, not by data flow. From a contracts review (not planted here): deleting both `keys.mod` and the mod co-writer passes, and a Perl key added to a read-modify-write list without an extract (for example `$n{planted} = 1` in publish's pin) passes until a recording shows it. | T02-W8m | Proposals: a write_src line in the same sub as the entry's src or reachable from it, or a write call whose first argument is the variable the src line sets; a static mode src per created entry (the chmod or sysopen line); a scan of the mod's write sites against the mod and co-writer entries; a scan of the read-modify-write lists. |
| OCG-14 | `contract-cli` plain `--check` (no `--vectors`) | JSON reply keys and every kind of vector are checked only with `--vectors`, so a hand run of plain `--check` passes: ident's JSON reply gaining a key no source prints (R01b) or losing `execpath_version` (R08), checkpoint's Perl renaming its key `lane` to `lane_id` (J01), the session-id rule's first vector given another sid (R80), report `--since`'s vector `taken` flipped (R81), handoff-turn's first verbs vector exit 0 to 3 (R82x), and hook SessionStart's `hookSpecificOutput.additionalContext` typed `number` (R06p). With `--vectors`, as X-port runs it, each of these fails (R01, R08v, J01v, R80v, R81v, R82xv, R06). | R01b, R08, J01, R80, R81, R82x, R06p | Make `--vectors` the default (a `--no-vectors` opt-out for a quick run), or have plain `--check` print a NOTE naming what it left out. |
| OCG-15 | every contract file's free text (`note`, `meaning`, `invalid`, `test`, `form`, `today`, ...) | Fixed in review rounds of the contracts: one CITE rule (tools/lib/contract_cite.py) reads the free text of cli.json, env.json, files.json and platform.json, and tools/regex-spans-gen reads tests/vectors/regex-spans/README.md the same way. A helper line citation is held by the object whose text it is in, never by a neighbour's pin: the nearest object that pins lines itself or is a list element (a flag's form, a reply, a hole, a rule, an entry, a writes_by element, a probe; a platform item by its own src), by its own {src, anchor} pairs and checked citation fields (a reply's sites, a flag's pattern_src, an entry's also or mode_src) or by its own `cites` list [{at, has}]. The contract's top-level `cites` holds its top-level texts only (`about`), and the README its "Line anchors" list. A range a-b pins both ends: its first text starts on line a, its last text (a second one, which may hold a newline) is once in the range and ends on line b; an entry no citation of its holder needs fails (CITE UNUSED). A full repo path, also after `./` (`./plugin/helper/lib/lock.pm:44`), is read; the plugin's own version (`0.1.18's`) and a commit's possessive (`651c10b1's`) are no other version; a version after a citation list (`util.pm:466-515, 0.1.11's ...`) is no line of it; a bare name two helper files end in (`export.pm`, `prune.pm`) is reported. The scan found 226 unanchored citations in the three JSON files and 79 README ranges, over 90 stale at 0.1.18, all fixed; the file-wide `cites` list still let a citation pass that only another flag's, reply's or entry's pin held (19 such in cli.json, 4 of them stale since the import: dispatch --resume-pref, --midturn and --idle, log --json), watch --days's stale citation was pinned at its wrong line by that list, and files.json's mod-alive compare cited the file read, not the compare; a later round put every anchor in the object that cites it (248 entries) and fixed those 6. A bare `:N` is read against the nearest file citation before it in its text (`dispatch.pl:26, the default at :31` is dispatch.pl:31; after another file's citation, `restart.ts:469 and :648`, it is not read), and one that follows no file citation fails (CITE BARE); this found 2 stale citations (receipt --approvals's `:251`, now session_cmds.pm:252, and status's `before :157`) and 9 unheld ones, all fixed. Each value of a map of objects (an exit code, a hook verb, an enum) and each object with a src of its own (stdin) is a holder of its own, and a holder's scope stops at each inner holder, so cache's exit 3 can no longer cite a line that exit 0's `cites` holds. CITE reads every file of the checkout a contract cites, not the helper's only: the mod's plugin/hooks/lib/*.ts (its generated spec.gen.ts too), src/launcher.tmpl and any file named with its folder, and a bare `:N` after such a citation (`restart.ts:469 and :648`); a reply's `mod` is a checked citation field (its mod_anchor holds it). A citation of code (.pm, .pl, .ts, .tmpl, .js, .sh, ...) whose name resolves to no file of the checkout fails (CITE NOFILE: `utils.pm:999`, `skill/prune.pm:999`, a file renamed or removed), and a line citation written another way (`util.pm line 999`, `util.pm: 999`) fails (CITE FORM); a file outside the checkout (a probe run's output, a Claude Code doc page) is not read. This found 17 stale line citations in 11 places, all fixed: platform.json W-HOOK-1 (src/launcher.tmpl:127-139, :240-241, :248, :291, now 142-153, :337, :344, :387), W-PATH-7 (spec.gen.ts:488-500 and :768, now 595-607 and :878), W-MOD-2 (helper.ts:52, now :77); files.json watch.version (canary.ts:38 and :44, now :82 and :85), watch.sid.dispatch (compact.ts:97-104, now 180-181), watch.classic (src/launcher.tmpl:147, now :221), watch.sid (alive.ts:22, now :25), the pid_lstart deviation (log.ts:80-86, now 201-202); cli.json PF-10 (src/launcher.tmpl:112-113, now 127-128, and plugin/scripts/afk-compact-store:102-103, now 117-118) and checkpoint's consent note (helper.ts:183, now :219); the regex-spans README (detect.ts:180, now :203). The same round narrowed three true ranges in two places to the line their item pins: W-MOD-1's also[2] (platform.ts:97-108 and :90-95, now :104 and :91) and W-MOD-3's origin.rule (platform.ts:85-88, now :85). A path written with its folder is read whatever its extension, or with none (PF-10's `plugin/scripts/afk-compact-store:117-118` is now held by PF-10's `cites`), and CITE FORM also refuses `util.pm, line 999`, `util.pm (line 999)`, `line 999 of util.pm`, `util.pm#L999` and `util.pm:L999`. Still not read: another version's lines (`BASELINE's measure.pm:178`), by design. | in cli.json, `(skills/util.pm:515-520)` back to `(util.pm:511-515)`; a line added above skills::ctx::resolve_sid; `lock.pm:999` as a full path, after `./`, `0.1.18's` or `651c10b1's`; dispatch --resume-pref's note citing `dispatch.pl:24`, `:32` (midturn's pattern line) or `skills/ctx.pm:209` (the unset-values rule's anchor); the five stale flag citations put back; files.json disp.day's note citing `util.pm:466-515` (a writes_by element's anchor); `util.pm:466-515` to `466-560` or `466-470` in prose and anchor; in platform.json, W-PROC-4's `(util.pm:601,620-623)` back to `(util.pm:402,419-424)` and a probe citation held only by the top-level list; a README citation moved by one line, a README range end moved; receipt --approvals's citation as `:999` after its file or as a bare `:252`, dispatch --resume-pref's note given `the default at :999`, cache's exit 3 citing `cache.pl:61`, a bare `:999` after a README citation and a bare `:47` with no file (each fails); `utils.pm:999` or `skill/prune.pm:999` beside a citation, `util.pm line 999` and `util.pm: 999`, each of the 17 fixed citations put back, a mod call site's line moved; `plugin/scripts/afk-compact-store:9999` in files.json's watch.classic note or platform.json's W-HOOK-1, and each of the five other spellings (each fails) | Done |
| OCG-16 | `contract-files` `reads` | `reads` is hand-written: a new file the helper reads (outside its own entries) needs no reads item, so a read site can be left out and the check passes. The 0.1.12 to 0.1.18 review added the status line's settings scopes, the test-stage marker, the installed Claude Code smoke counts and the Windows pid map by hand. | deleting `read.statusline_settings` | Have the check list every `util::read_file`, `open(... '<'` and `lstat` site under plugin/helper whose path is no entry's and require a reads item (src or also) for each, as LOCK SITE does for lock calls. |
| OCG-17 | `contract-cli` printed usage refusals (`PRINT_USAGE`, `_die_forms`) | A usage line printed to stderr counts as a refusal only in an `if`, `unless` or `elsif` block and only when the statement starts with print or printf to STDERR (bare, in parentheses or a `{*STDERR}` block) or warn, followed by a literal `"usage: ` or `'usage: `. Not read, so a requirement planted there passes: such a block in an `else` (no condition to read, as for a die there), a print through a handle variable (`print $err "usage: ..."`) or `STDERR->print`, and a message built first (`print STDERR $usage` or `sprintf`). Only cache.pl:25 and usage.pl:19 print usage in a block today; main.pl:79 is outside every subcommand's region. | moving usage.pl's print into `else { ... }` after an `if` that holds the condition | Fail closed: any statement that prints `usage: ` to any handle, in a block the rule cannot read, gives REQUIRED UNREADABLE for the flags of the block's subcommand, as an unreadable die does. |
| OCG-18 | `contract-files` entries (write-site completeness) | An entry is needed for a written path only once a recording shows that path (UNMATCHED): no rule reads the helper's write sites, so in a checkout with no recording a new file the helper writes passes with no entry. STORE_TEST_PERL_INC_OUT's file (main.pl:180-184, since 0.1.17) had none until the 0.1.18 contracts review; a filtered recording of HOOK-LAZY-01 and HOOK-LAZY-02 showed 32 UNMATCHED writes before its entry and none after. | deleting the `perl_inc_out` entry (plain `--check` passes; `--records` of HOOK-LAZY-02 fails) | Have `--check` list every write call under plugin/helper (an open for writing, the util and watch::io write and append calls, rename) and require an entry whose src, also, write_src or seam_writers names it, as LOCK SITE does for lock calls. |

### Plants

Each plant is one change made in a scratch copy of the repository, after which the named check was
run (`--check`; `+v` marks an id whose plant runs `contract-cli --check --vectors`; the plain ids
of KCG-1 to KCG-4 and OCG-1 to OCG-8 were re-run with `--vectors` as well and pass). The plant
definitions live in the reviews' scratch harnesses, not in this repository; the list below says
what each one changes.

| Plant | Check | The change |
|---|---|---|
| A01, A01v (+v) | contract-cli | begin's JSON reply lists a key no source prints, marked `conditional` |
| A02, A02v (+v) | contract-cli | begin's `session.id` type widened from `string` to `string\|null` |
| A03 | contract-cli | checkpoint's `checkpoint_ms` keys dropped and the object marked a free-form map (`maps`) |
| A04, A04v (+v) | contract-cli | begin's `ownership.repin.result` enum cut to `[ok]`, with one values_src line |
| A05 | contract-cli | begin's `pin_lock` enum deleted |
| A39 | contract-cli | checkpoint's `timeouts` enum gains a value the source never pushes |
| A41 | contract-cli | ident's `watch` type widened to every JSON type |
| B04, B04v (+v) | contract-cli | Perl: begin's repin result line assigns `'unknown'` |
| B18 | contract-cli | begin's `repin.held_by` type `string` to `number` (HT-B-01 asserts `"22222222"`) |
| A35, A35v (+v) | contract-cli | ident's `pid` type `number\|null` to `number` |
| C08 (+v) | contract-cli | Perl: checkpoint pushes a new `timeouts` value on its existing push line |
| A08 | contract-cli | sweep's bytes hole `([0-9]+\|-)` to `([0-9]+)` |
| A21 | contract-cli | claim's REFUSED pattern `^REFUSED: no-watch$` to `^REFUSED: \S+$` |
| A38 | contract-cli | sweep TOTAL's copied hole widened to `.*` |
| B03 | contract-cli | heal-check's signal hole `V[1-7]` to `V[1-9]` |
| B01 | contract-cli | notice's `(show\|seen)` gains `hidden` (exit 0) |
| A22 | contract-cli | heal-check's confidence alternatives gain `medium` |
| F02, I06 (+v) | contract-cli | hook PreCompact's fallback text reply relabelled `form: none` |
| I01 | contract-cli | publish's `Exported to repository:` reply relabelled `form: none` |
| I02 | contract-cli | sweep's TOTAL reply relabelled `form: none` |
| I05 | contract-cli | heal-check's `run:` reply relabelled `form: none` |
| A18 | contract-cli | sweep's `WARN quota` reply exit 0 to 3 |
| B16 | contract-cli | heal-check's verdict reply exits `[0, 3]` to `[0]` |
| F12 | contract-cli | handoff-turn `--reason` loses its verbs list `[open]` |
| F13 | contract-cli | watch `--out` verbs `[report]` to `[report, audit]` |
| F14 | contract-cli | save-copy's `line_no` 1 and 2 swapped (no check reads `line_no`) |
| F14o | contract-cli | save-copy's exit-0 order slots swapped (fails: the order is read from the cases' multi-line regexes; a control now) |
| F14s | contract-cli | sweep's order slots reversed (not planted: no case step asserts two sweep lines) |
| F01 | contract-cli | sweep's row list (printed in a loop) relabelled from `lines` to `line` |
| R32 | contract-cli | log's exit-0 `form: none` reply deleted |
| R33 | contract-cli | wait's 130/143 `form: none` reply deleted |
| L01 | contract-cli | Perl: report's SEND tail text changed |
| L02 | contract-cli | Perl: report's TRUNCATED text says the oldest rows are kept, not the newest |
| L03 | contract-cli | Perl: report's NOT INCLUDED list shortened |
| R40 | contract-cli | evidence's loose pattern widened to `^Evidence.*$` |
| R41 | contract-cli | report's loose SEND pattern widened to `^SEND.*$` |
| R46 | contract-cli | queue-add's NOT QUEUED pattern widened to `^NOT QUEUED.*$` |
| A21b | contract-cli | claim's REFUSED pattern gains `\S+` beside `no-watch` |
| A23 | contract-cli | stash's REFUSED pattern gains `bogus-reason` beside its catch-all `\S+` |
| R45b (also +v) | contract-cli | stash's REFUSED pattern gains `gone` beside its catch-all `\S+` |
| A40 | contract-cli | begin's `optional_keys` gains `checked_at`, which the source always prints |
| R74 | contract-cli | project's exit 3 verbs `[init, copy]` to `[init]` |
| Q02 | contract-gates | the `names` gate's Reads text changed |
| Q32 | contract-gates | a Rust cell's `R0b:` changed to `R9:` |
| V20 | inventory-gen | a new sub in nonce.pm returns the entries of `readdir` |
| I83 | inventory-gen | a new sub in nonce.pm joins a path with `"\x2f"` |
| I98, I99 | inventory-gen | a new sub in nonce.pm compares names after `fc` (I98) or `lc` (I99) |
| T02-W8 | contract-files | watch.classic's `write` `append` to `rdwr` |
| T02-W8m | contract-files | watch.classic's `mode` `0600` to `0644` |
| R01b; R01 (+v) | contract-cli | ident's JSON reply lists a key `bogus` no source prints |
| R08; R08v (+v) | contract-cli | ident's JSON reply loses `execpath_version` |
| J01; J01v (+v) | contract-cli | Perl: checkpoint's JSON key `lane` renamed `lane_id` |
| R80; R80v (+v) | contract-cli | the session-id rule's first vector's sid set to `1e3` |
| R81; R81v (+v) | contract-cli | report `--since`'s vector with `taken: false` set to `true` |
| R82x; R82xv (+v) | contract-cli | handoff-turn's first verbs vector exit 0 to 3 |
| R06p; R06 (+v) | contract-cli | hook SessionStart's `hookSpecificOutput.additionalContext` typed `number` |
| controls | | caught, as they should be: A01cv (+v, A01 without `conditional`), B02 (claim's REFUSED gains `bogus` with no catch-all), V00 (inventory-gen: a new length comparison) |

Long-term option: make each row executable. A `test_contract_cli` class would plant each listed
change and expect `--check` to pass, so a row must be removed when its fix lands (the same rule as
the runner's "marked known red but passes: drop the mark").

## Open contract gaps

Unlike the check gaps above, these are wrong or missing contract text that a port built from
`cli.json` would copy. None is open: the entries the port fixes override now name
their fix (`port_fix`, above), and the two gaps the contracts round left are closed:

- CG-1, heal-check's exit-3 after-lines: `cli.json` gives `ask-command:` (and its withheld
  `none (...)` form), `ask-source: recorded|handoff (...)` and `collect:` their own exit-3 replies,
  with when each prints; `run:` and `ask-command:` say that a command holding newlines continues
  on the following lines. `tools/contract-cli` now reads a refusal's after list as a multi-line
  print: every quoted line an after list can hold must match an exit-3 reply (REFUSE AFTER).
  Since the 0.1.18 contracts review the rule also reads prune's after-lines (0.1.17: the list
  `_protected_refusal` returns for `@$pr`, and plan-changed's quoted line), and each line that
  gives after-lines must be an exit-3 reply's src or site (REFUSE AFTER SITE). Since a later
  review each such line's quoted texts are read as a print's format and held to the patterns of
  the replies that cite that very line only, so prune's `^.+$` catch-all (exit [0, 3], the
  report's own print) holds none of them, and a reply that drops one of a line's two sites
  (heal.pm:151 and :152 each give an ask-command and an ask-source line) leaves that line's other
  text unheld. `return [ @lines, '...' ]` and `die refuse(..., "...")` are read that way too, and
  smoke's `push @lines, @{ $c->{info} }` is followed into c8_compare's `push @info, "info c8
  ..."` line, which its reply now cites. Since a later review such a line's text is read in full
  whatever the reply says: `loose` exempts nothing there, and a loose reply that cites an
  after-line fails (REFUSE AFTER LOOSE), so `^.+$` with a `loose` reason no longer passes at
  prune.pm:554, :569 or :720 or heal.pm:150. Prune's plan hole at :720 has a shape
  (`[0-9a-f]{12}`, the first 12 hex digits of the sha256 at prune.pm:710) with an example and
  negative samples (11 and 13 digits, upper case, a non-hex digit, a space): its pattern must
  read that slot as exactly the shape, so widening it to `\S+`, `.*` or `[0-9a-z]{12}` fails
  (HOLE SHAPE). A print that cuts a value to a fixed width (`substr(EXPR, 0, N)` or a
  `%.Ns` in its statement, or in the statement that last sets a plain scalar it prints, in the
  same sub: prune's `my $plan = substr(..., 0, 12)`) must keep that width in a shaped hole whose
  shape_src is that line, whose shape holds `{N}` and whose example is N long, and every shape is a
  fixed width, read with the regex parser: one alternative has a single width, the example's
  length, and any other is a fixed fallback text its shape_src line writes (evidence's `|| '-'`, or
  the empty text of `// ''`). So dropping prune's hole, or widening its shape, pattern and rejects
  together, fails, whether the widening has no end (`\S+`, `{12,}`) or a bound
  (`[0-9a-f]{12}(?:[0-9a-f]{2})*`, `(?:[0-9a-f]{12}|\S{20,})`, `{12,16}`; an earlier form of the
  rule tried only the example one character shorter and longer). evidence's row (sha8 or `-`) and its
  Ref-only line (8 hex or nothing; its pattern `[0-9a-f]{0,8}` took 3 hex and is now
  `(?:[0-9a-f]{8})?`) got shapes by that rule, and handoff-state's `superseded <nonce>` one by hand
  (the nonce handoff-turn supersede takes is 8 lowercase hex). A print's list of values goes on
  over the lines after a `,` (evidence's join reads all six values), a shaped hole may fill another
  hole for its samples (`fill`), and a shape may be its own group in the pattern
  (`([0-9a-f]{8})`). Every line and lines reply pattern starts with `^` and ends with `$` with no
  `|` outside a group (161 of them), so a pattern that drops either anchor fails (BAD).
- CG-2, `log --stream jobs`: `stdin.form` gives the jobs stream its own rules (the order: log
  folder, caller check, then the 1 MiB read; the `usage: <reason> (stdin line K)` texts; rebuilt
  rows; an over-4 KB job row written with its command withheld; an absent `kind` is `job`), and
  `exits.3.meaning` follows. Six stdin vectors pin the caller check before the read, three of
  complete()'s usage texts, a line without `kind` checked as a job, and the withheld row; the fourth text (`job row over 4 KB without its command, paths and cwd`)
  is unreachable today (every field of the last-level row is bounded, CR-F4). The vectors run
  with the runner standing in for Claude Code (`env` STORE_TEST_CLAUDE_PID `<ppid>:<ppid-lstart>`
  and a `before` hook SessionStart with its payload).

A gap found later gets a row here: Id, where, the gap, the planned fix.
