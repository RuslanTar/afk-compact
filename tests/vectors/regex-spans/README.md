# Regex span goldens

Perl's match spans, in bytes, for every spec pattern (the helper port's regex span goldens).
R0b's regex layer must give the same spans: zero differences on all 75 patterns is its exit
check. Perl's results are the expected values.

- `tools/regex-spans-gen --write` writes the `.jsonl` files here; `tools/regex-spans-gen --check`
  regenerates them in memory, compares byte for byte, and asserts the pattern count and the
  coverage. `tools/check integration` runs `--check` (X-port).
- Run `--write` after a change to a pattern in the spec (`plugin/assets/handoff-spec.json`), to
  `tests/fixtures/secrets/corpus.json`, or to the corpora written in the generator.
- This README is hand-written; every other file here is generated.

## The patterns

A spec pattern is a string under a key named `re`, `*_re` or `*regex` in
`plugin/assets/handoff-spec.json`. There are 75 (the first spec had 63; the 0.1.11 merge's spec adds the 3 `risk_classes` with a pattern of their own, `approval_re`, `approval_context_re`, `readonly_cmd_re`, `test_build_re`, `protected_branch_re` and `outward_classes.env-write`; the 0.1.17 merge adds 0.1.16's `standing_words_re`, the 0.1.22 merge 0.1.19's `marker_scopeless_re`), and `--check` fails on any other count. Each is
compiled the way `spec.pm` compiles it: `jsonc::decode` of the file, then `qr/$src/` with no
flags.

**The goldens record this one reading (core `spec.pm`) only.** The helper reads the same 75
strings other ways too (below, "Readers": two other decoders, and `/i` or `/m` at some
sites), and they give other spans. Recomputed under the watcher's reading (on the 74-pattern goldens, before
0.1.19's `marker_scopeless_re`), 77 of the 17,957
span lines differ; under the skills reading (every string as characters), 6; with skills'
`/i` on the outward classes, 1; with the watcher's `/m` on the clutter and outward classes, 2.
A port tuned to zero diffs on these files with one reader for every site therefore changes
what the watcher and the skills code match. Whether the port uses one reader everywhere or copies each one is an open
question (T12-Q1, "Open questions" below); until then these goldens pin the core sites only.

Not counted, and with no span goldens until the count is ruled on (T12-Q2):
- `wait.marker_regex_forbidden`: substrings a user regex may not hold (`skills/wait.pm:170`),
  matched with `index`, not compiled.
- `wait.cond_res` (4) and `wait.guard_res` (2): compiled by the skills reader and matched
  against the `wait --for` and `--while` (guard) argv values, as `$spec =~ /$re/`
  (`skills/wait.pm:140` in `_parse_cond`, `skills/wait.pm:152` in `_parse_guard`).
- the `none_forms_*` strings that start with `^` (10): compiled with `qr/$f/` by
  `skills::spec::none_res` (`skills/spec.pm:141`) and matched against handoff body lines; the
  other none forms are literals (`\Q..\E`).

These strings are patterns the helper runs on user argv and handoff bodies; R0b's exit check
("63 spec patterns: zero span diffs") does not cover them.

`patterns.jsonl`, one line per pattern, in key order:

| Key | |
|---|---|
| `id` | the key path joined by `.`; an entry of a list that has an `id` is `<list>.<id>`, for example `secret_rules.pem` |
| `path` | the key path with list indexes, for example `secret_rules.0.re` |
| `name` | the entry's `id`, when it has one |
| `class` | the corpus class (below) |
| `re` | the pattern source, with the brand written as `plugin` (see "Brand") |
| `chars` | `true` when Perl holds the pattern as characters. `jsonc::decode` downgrades a pure-ASCII string, so only patterns with a non-ASCII literal have this (`⟪ ⟫ · – — ×`) |
| `features` | `lookahead`, `lookbehind`, `backref`: 3 patterns use lookahead (`secret_rules.pem`, `.cloud-key-bare`, `.high-entropy`), 1 a backreference (`pem`), none lookbehind |

## Readers

The helper decodes `handoff-spec.json` three ways, and compiles the strings with or without
flags. Paths are under `plugin/helper/lib/`.

| Reading | Decoder | How the 75 strings come out | Flags |
|---|---|---|---|
| **core** (these goldens) | `spec::load` (`spec.pm:18`, `jsonc::decode`) | ASCII strings as bytes, `(?^:...)`; the 8 with a non-ASCII literal as characters, `(?^u:...)` | none (`spec.pm:39` `re`, `spec.pm:61` `secret_rules`, `settings.pm:1053-1056` prod classes) |
| **skills** | `skills::spec::load` (`skills/spec.pm:12-21`, `skills::util::json_decode`, which runs `text()` on the whole file, `skills/util.pm:101`) | every string as characters, `(?^u:...)`: an ASCII pattern then uses Unicode rules on a byte string too (`\s` takes the bytes `A0` and `85`, `\w` and `\b` see the byte `E9` as a letter) | none, except `/i` on the outward classes (`skills/spec.pm:195`) |
| **watch** | `watch::ctx::load_spec` (`watch/ctx.pm:273-278`, `watch::io::read_json_file`, `watch::json::decode`) | every string as bytes, `(?^:...)`: a non-ASCII literal is its UTF-8 bytes (`sentinel_re` is `^\xE2\x9F\xAA/plugin ...`), so it matches raw UTF-8 bytes and not decoded text | `watch::spec::regex` none; `watch::spec::classes` adds `/m` (`watch/spec.pm:44`, compiled at `watch/spec.pm:54`) |

Each pattern's compile sites, with their callers in brackets (`-`: that reader does not compile
it; none: no helper code compiles it):

| Patterns | core | skills | watch |
|---|---|---|---|
| `secret_rules.*` (18) | `spec.pm:61` (`secrets.pm:107`, also for skills through `skills::core::secrets_scan`; `trial.pm:532`) | - | `watch/export.pm:612` (no core rule set loaded) |
| `marker_re` | `spec.pm:39` (`detect.pm:189`) | `skills/spec.pm:151` (`skills/publish.pm:375`, `skills/lint.pm:138`, `skills/export.pm:160`) | `watch/spec.pm:54` (`watch/hooks.pm:42`) |
| `marker_scopeless_re` (0.1.19) | `spec.pm:39` (`detect.pm:192`, also for skills through `skills::core::detect_summary`) | - | `watch/spec.pm:54` (`watch/hooks.pm:42`) |
| `sentinel_re` | `spec.pm:39` (`detect.pm:146,190`, `handoff_turn.pm:163`, `copies.pm:863`) | `skills/spec.pm:151` (the same three as `marker_re`) | `watch/spec.pm:54` (`watch/hooks.pm:42`) |
| `instr_marker_re` | `spec.pm:39` (`detect.pm:422`) | - | `watch/spec.pm:54` (`watch/hooks.pm:42,62`) |
| `fold_line_re` | `spec.pm:39` (`copies.pm:881`) | `skills/spec.pm:151` (`skills/core.pm:600`) | `watch/spec.pm:54` (`watch/shape.pm:340`) |
| `wait.exit_markers.*` (3) | - | `skills/wait.pm:80`, `skills/jobs.pm:311` | - |
| `clutter_classes.*` (7) | - | `skills/spec.pm:181` for code-block, log-line, stack-line, hash-run (`skills/lint.pm:451,463,466`) | all 7, `/m` (`watch/shape.pm:368`) |
| `outward_classes.*` (9) | - | `/i`, `skills/spec.pm:195` (`skills/jobs.pm:213`, `skills/measure_handoff.pm:222`, `skills/approvals.pm:470,497,657,704`); no flags, `skills/risk.pm:145` (`skills/risk.pm:143`) | `/m` (`watch/sweep.pm:480`) |
| `private_path_classes.*` (4) | - | `skills/spec.pm:73` (`skills/lint.pm:301`) | - |
| `prod_classes.prod-token` | `settings.pm:1056` (`settings.pm:1053`) | `skills/core.pm:556` (`skills/core.pm:551`) | - |
| `time_re` | - | `skills/spec.pm:151` (`skills/lint.pm:212`) | `watch/spec.pm:54` (`watch/shape.pm:85`) |
| `time_legacy_re` | - | - | `watch/spec.pm:54` (`watch/shape.pm:86`) |
| `acuity_re` | `spec.pm:39` (`detect.pm:359`) | `skills/spec.pm:151` (`skills/lint.pm:439`) | - |
| `claim_tags.verified_re` | - | `skills/spec.pm:166` (`skills/lint.pm:212`) | - |
| `id_range_re` | - | `skills/spec.pm:151` (`skills/lint.pm:327,545`) | - |
| `carry.tag_re` | `copies.pm:879` | `skills/spec.pm:55` (`skills/lint.pm:249`, `skills/core.pm:600`) | - |
| `inflight_compact_row_re`, `more_compaction_re` | - | - | `watch/spec.pm:54` (`watch/shape.pm:450,451`) |
| `risk_classes.*` (3) | - | `skills/risk.pm:166` (`skills/risk.pm:164`) | - |
| `readonly_cmd_re`, `test_build_re` | - | `skills/spec.pm:55` (`skills/risk.pm:171,172`, `skills/approvals.pm:889`) | - |
| `approval_re`, `approval_context_re` | - | `skills/spec.pm:55` (`skills/approvals.pm:277,291`) | - |
| `standing_words_re` | - | `skills/spec.pm:55` (`skills/approvals.pm:592`) | - |
| `protected_branch_re` | - | `skills/spec.pm:55` (`skills/approvals.pm:739`); `skills/risk.pm:591` (`skills/risk.pm:590`) | `watch/sweep.pm:483` (`watch/sweep.pm:482`) |
| `lane_re`, `lane_adopt_re`, `receipts.*` (2), `claim_tags.inherited_re`, `claim_tags.superseded_re`, `question_owners_re`, `question_status_re`, `more_handoff_re` | none | none | none |

So no helper site compiles the 9 outward classes with no flags: their goldens here describe a
reading no call site uses. The written corpus has no upper-case command, so the `/i` reading
(case folding) is not exercised either. Outside the helper, the TypeScript
hooks compile `marker_re`, `sentinel_re` and `instr_marker_re` from their own copy
(`plugin/hooks/lib/spec.gen.ts`) with `new RegExp` (`plugin/hooks/lib/detect.ts:73,321`); that
is a fourth reading, which these goldens do not pin either.

What the other readings change, from the T12 review's probes (re-run for the fix; the core
reading's answer second):
- watch: `marker_re`, `sentinel_re`, `instr_marker_re` and `inflight_compact_row_re` match the
  UTF-8 bytes of their own line (1) where the core reading does not (0);
  `watch::hooks::foreign_header("x\n<our marker>\n")` returns 0 with the watch-decoded spec and 1
  with a `jsonc`-decoded one (the helper's own header would read as foreign).
- skills `/i`: `GIT PUSH origin` matches `outward_classes.push` (1), not under the core reading (0).
- skills characters: `private_path_classes.other-home` on the bytes `2f686f6d652f61a0622f7820ff`
  gives no match; the core reading gives `[0,10]`.

## The classes

These are the per-class corpora. Each class has a span file `<class>.jsonl`:

| Class | Patterns | Corpus |
|---|---|---|
| `secret` | the 18 `secret_rules` | `tests/fixtures/secrets/corpus.json`: each entry's fragments joined, and each `files` text with its `$SECRET{id}` values. Then written lines: the rules the corpus lacks (github-pat, npm-token), near misses, the bench's edge shapes (40- and 46-character runs at the start, a run before `=`, two runs one space apart, a glued run, unterminated, nested and mismatched PEM blocks, PEM in JSON and with CRLF), and UTF-8 values, NEL and NBSP. The bench files themselves are not run ("Not pinned") |
| `marker` | marker, scopeless marker (0.1.19), sentinel, instr, fold-line, the 3 `wait.exit_markers` (8) | written lines |
| `class` | clutter (7), outward (9), private-path (4), prod (1) | written lines |
| `time` | `time_re`, `time_legacy_re`, `lane_re`, `lane_adopt_re`, the 2 receipts (6) | written lines. Rule 4 also names "wait markers" here; read as the `wait.exit_markers`, which are in `marker` with the other markers. The `marker:` form of `wait.cond_res` is not one of the 75 (T12-Q2) |
| `ledger` | the patterns rule 4 does not name: `acuity_re`, the 3 `claim_tags`, `id_range_re`, `question_owners_re`, `question_status_re`, `inflight_compact_row_re`, `more_handoff_re`, `more_compaction_re`, `carry.tag_re` (11) | written lines |
| `risk` | the 0.1.x command risk classes with a pattern of their own (`risk_classes.credential-read`, `.network`, `.opaque`), `approval_re`, `approval_context_re`, `readonly_cmd_re`, `test_build_re`, `protected_branch_re` (8; merged with 0.1.11), `standing_words_re` (0.1.16, merged with 0.1.17) | written lines |

A pattern runs over these inputs:
- its class's corpus;
- edits of one matching input per pattern (the first corpus input it matches): `nl` (a trailing
  `\n`), `nl2` (`\n\n`), `crlf` (every `\n` as `\r\n`, plus one at the end), `vt` (the first
  space as VT, else VT on both sides), `letter` (the first ASCII letter as U+00E9 in UTF-8),
  `digit` (the first digit as U+0663 ARABIC-INDIC DIGIT THREE), `latin1` (the first letter as
  the one byte `E9`), `invalid` (`FF` and a space before, a space and `C3 28` after), `hibytes`
  (a space and the bytes `80`-`FF` after), `glued` (U+00E9 just before, U+00FC just after),
  `long` (64 KiB of `lorem ipsum ` on each side, on one line). An edit that does not apply (no
  letter, no digit) is skipped. These inputs are named `<input>~<edit>` and run against every
  pattern of the class;
- the `edge` inputs, which every pattern gets: empty, `\n`, `\r\n`, VT, a space, a NUL between
  letters, the bytes `80`-`FF`, all 256 bytes, a UTF-8 line of several scripts (with non-ASCII
  digits and the marker brackets), invalid UTF-8, a truncated sequence, a surrogate (`ED A0 80`),
  forms only Perl takes (`F4 90 80 80`, past U+10FFFF; the 5-byte `F8 88 80 80 80`; the 6-byte
  `FD BF BF BF BF BF`), an overlong form, a BOM, and three 64 KiB inputs: one letter, a
  base64-alphabet run, short lines.

Every pattern has at least one input it matches and one it does not (`COVER` lines otherwise).

## `inputs.jsonl`

One line per input:

| Key | |
|---|---|
| `id` | `<class>/<name>`; `edge/<name>` for the edge inputs |
| `class` | the class, or `edge` |
| `from` | `tests/fixtures/secrets/corpus.json entry <id>` (or `files <path>`), `tools/regex-spans-gen` (written), `<input>, edit <edit>`, or `tools/regex-spans-gen (edge)` |
| `decoded` | `true` when the input has a byte >= `0x80` and Perl's `utf8::decode` takes it: `util::text` then gives characters. Perl is lax here (perl 5.34): it takes surrogates (`edge/surrogate`, `ED A0 80`), code points past U+10FFFF (`edge/above-unicode`, `F4 90 80 80`) and Perl's extended forms of 5 to 13 bytes up to 2^63 - 1 (`edge/perl-5byte`, `edge/perl-6byte`); it refuses overlong forms (`edge/overlong`). A `text()` built on strict UTF-8 plus a surrogate case would differ on these. The port copies this (T11-Q1, settled as copy: `../README.md` "Settled rulings") |
| `length`, `sha256` | of the input's bytes, to check that a runner built them right |
| `text` | the bytes, as a byte value (below) |

A **byte value** is one of:
- a JSON string: its UTF-8 bytes (always well-formed UTF-8);
- `{"$hex": "<lower-case hex>"}`: those bytes;
- `{"$cat": [<byte value>, ...]}`: the values joined;
- `{"$rep": <byte value>, "n": <count>}`: the value repeated `n` times.

No file here holds a whole secret-shaped value (a hit of any of the 18 rules) or a home or temp
folder path, so the inputs are written in parts, as `corpus.json` writes its fragments. A part
that a rule would still read across the `","` between parts is written as `$hex`. `--check`
scans every file for such a hit (`SAFE` lines); `patterns.jsonl` is not scanned for paths, since
it holds the spec's own text.

## The span files

`<class>.jsonl`: one line per pattern, input and mode, in pattern order, then input order (the
class's inputs, then the edge inputs):

```
{"pattern":"secret_rules.aws-key-id","input":"secret/corpus:aws-access-key~glued","mode":"bytes","spans":[[[2,22],[2,6]]]}
```

- `mode`:
  - `bytes`: the input as a Perl byte string, one character per byte, as the evidence path
    matches raw files;
  - `text`: the input as `util::text` gives it (characters), the way the helper reads text;
  - `both`: the input has no byte >= `0x80`, or it is not UTF-8 (`decoded` false), so
    `util::text` returns the same byte string and the two modes are one.

  A `decoded` input has a `bytes` line and a `text` line; any other input has one `both` line.
- `spans`: Perl's `while ($s =~ /$re/g)` loop, one entry per match, in order. An entry is
  `[[start, end], group 1, group 2, ...]`: the whole match, then every capture group of the
  pattern as `[start, end]`, or `null` when the group took no part. Offsets are **bytes** into
  the input in every mode (a `text` match's character offsets are mapped back). `[]` is no
  match. No spec pattern makes an empty match on these inputs, so Perl's step after an empty
  match is not exercised.

## Brand

The marker and sentinel patterns hold the plugin's name. Patterns and inputs write it as the
stand-in word `plugin` (the generator replaces the brand in each pattern), so a rename (BT-02)
changes no file. `--check` fails if a written file holds the brand, or if a spec pattern holds
the word `plugin` itself (the stand-in could then not be told from the brand). A runner gives
the native regex layer the pattern text from `patterns.jsonl`, not the shipped spec's.

## Runner contract (R0b)

The R0b runner resolves each span line's `pattern` and `input` (the byte value above), and
asks the native regex layer for the spans of that pattern on those bytes in that mode, through
`__test` (`../README.md`). The expected values are the `spans` here, compared exactly. A `both`
line is compared in both modes.

The runner is `tools/vectors-check --helper cmd=<binary> --regex-spans` (R0b). It builds every
input and checks its `length` and `sha256` first, then groups each span file's lines by input
and mode, and sends `__test regex_spans --root DIR` one line per group:

```
{"id":"<input> <mode>","in":{"text":{"$b64":"..."},"mode":"bytes","patterns":[{"id":"marker_re","re":"...","chars":true},...]}}
```

`patterns` holds the group's patterns in span-file order, with `re` and `chars` from
`patterns.jsonl` (the brand as `plugin`). The answer is
`{"id":"<input> <mode>","out":[<spans>,...]}`, one spans value per pattern in that order, each
as the span lines write it; `{"id","error":"not yet ported: regex_spans"}` counts every line of
the group as not run. A span line is same when every mode it is asked in gives its spans.

## Facts for R0b found by the goldens

These are facts of the core reading ("Readers"). The other readings differ as noted.

- **A pattern held as characters reads a byte string as Latin-1** (core and skills; not
  watch). Perl upgrades the byte string, so each byte is the character of the same number. A
  literal at or above U+0100 (`⟪` is `E2 9F AA` in UTF-8) then never matches: `marker_re`,
  `sentinel_re`, `instr_marker_re`, `inflight_compact_row_re` and `carry.tag_re` have no `bytes`
  line with a match. A literal below U+0100 matches the last byte of its UTF-8 form: `·`
  (U+00B7, `C2 B7`) matches the byte `B7`, so `acuity_re` on `ledger/acuity-dot` gives `[16,31]`
  in `bytes` mode and `[15,31]` in `text` mode. Under the watch reading it is the other way
  round: the non-ASCII patterns are byte patterns (`⟪` as the 3 bytes `E2 9F AA`), so they match
  the raw UTF-8 bytes and do not match decoded text (the `foreign_header` probe under
  "Readers").
- **`\b` beside a non-ASCII letter differs by mode.** With an ASCII pattern on a byte string,
  Perl uses ASCII rules, so the bytes of `é` are not word characters and `\b` holds before the
  next letter; in `text` mode `é` is a word character. The `glued` edits of the `\b` rules
  (aws-key-id, the provider tokens, jwt, url-userinfo, the outward classes) match in `bytes`
  mode and not in `text` mode.
  Under the skills reading every pattern is held as characters, so a byte string uses Unicode
  rules too (`C3` is a letter there, `A9` is not), and the `bytes` lines of
  `secret/corpus:aws-access-key~glued`, `secret/npm-token~glued` and `class/pull~glued`
  (history-rewrite) differ.
- **A lead or trail group takes one byte or one character.** A group such as `(^|[^A-Za-z0-9])`
  takes one byte of a non-ASCII character in `bytes` mode and the whole character in `text`
  mode (`class/prod~glued`: `[1,2]` against `[0,2]`; `secret/corpus:github-token~digit`:
  `[7,8]` against `[6,8]`).
- **`\s` takes NEL and NBSP only in `text` mode.** `secret/kv-nel` (`password=abc` U+0085
  `defghi`) and `secret/kv-nbsp` (`token=` U+00A0 ...) match key-value in `bytes` mode and not
  in `text` mode.
  Under the skills reading they do not match in `bytes` mode either (the bytes `85` and `A0` are
  `\s` there).
- **Counts are of characters in `text` mode and of bytes in `bytes` mode.** `secret/kv-utf8-value`
  (`password=` and 3 Cyrillic letters, 6 bytes) meets key-value's `{6,}` in `bytes` mode only;
  `secret/kv-utf8-long` (6 letters) in both, with the same byte span.
- Invalid UTF-8 (`decoded` false) is matched once: `util::text` leaves it as bytes.

## Not pinned

- The other readings of the 63 ("Readers"): skills (every string as characters; `/i` on the
  outward classes) and watch (byte strings; `/m` on the clutter and outward classes). Recomputed
  on the 17,957 lines of the 74-pattern goldens: watch 77 differ, skills 6, skills `/i` 1, watch `/m` 2. No input here
  is in upper case, so case folding is barely exercised.
- The regex strings outside the key rule ("Not counted"): `wait.cond_res`, `wait.guard_res`
  and the `^` none forms (T12-Q2).
- The bench files (12 MiB each, outside the repo): their edge shapes are
  written into the `secret` corpus, but the files are not run here. They are left to R0b's
  rx + secrets step and to R2's secrets criterion (plan: identical spans and redacted bytes on
  the bench corpora); T12-Q3.
- The TypeScript hooks' `new RegExp` reading of the marker, sentinel and instr patterns.

## Open questions

Open questions these goldens raise; the lines stay as they are until they are ruled on.

| Id | Question |
|---|---|
| T12-Q1 | One reader for every site (this changes the watcher on the 8 non-ASCII patterns and the skills sites on bytes `80`-`FF`, so it needs a ledger row), or copy each reader? Either way, a later version could give each span line a `reading` key and write lines for each reading a site uses, with case-varied inputs for `/i`. |
| T12-Q2 | Are `wait.cond_res`, `wait.guard_res` and the `^` none forms spec patterns (more than 63, with span goldens)? |
| T12-Q3 | Are the bench files' edge shapes in the `secret` corpus enough here, with the files themselves run in R0b's rx + secrets step and in R2? |

## Line anchors

Each line of the checkout this README cites (the helper's, and the mod's), with a text that line holds:
`tools/regex-spans-gen --check` reads every citation above against this list (CITE), so a cited
line that moves fails here instead of going stale, and an anchor no citation needs fails too. One
line per range, `<file>:<lines> <text>`, the file named as above (under `plugin/helper/lib/`,
`plugin/helper/` or `plugin/helper/cmd/`, or with its folder). A citation of code that names no
file of the checkout fails (CITE NOFILE), and so does a line citation written another way
(`util.pm line 9`, `util.pm: 9`: CITE FORM). A range a-b is `<file>:<a>-<b> <first text> ... <last
text>`: the first text on line a, the last once in the range and ending on line b (`\n` in it is a
newline, for a last line such as `}` the range holds more than once), so neither end can slide.
A bare `:N` is read as a line of the file cited before it in its paragraph, and one that follows
no file citation in its paragraph fails (CITE BARE): write the file name.

```text
copies.pm:863 $out->{text} = ledger::carry($body, $r, %o, end_re => (eval {
copies.pm:879 my $tre = ref $tag eq 'HASH' && defined $tag->{tag_re} ? eval {
copies.pm:881 fold_re => (eval { spec::re('fold_line_re') } || undef), tag_re
detect.pm:146 if (@after && _rstrip($after[0]) =~ spec::re('sentinel_re')) {
plugin/hooks/lib/detect.ts:73 return { marker: new RegExp(marker), scopeless: new RegExp(scopeless)
plugin/hooks/lib/detect.ts:321 const re = new RegExp(grammar(plugin).instr, 'g')
detect.pm:189 my $mre = $o{mre} // spec::re('marker_re');
detect.pm:190 my $sre = $o{sre} // spec::re('sentinel_re');
detect.pm:192 : (($o{scopeless} // 1) && spec::has('marker_scopeless_re')) ? spec::re('marker_scopeless_re') : undef;
detect.pm:359 my $re = spec::has('acuity_re') ? spec::re('acuity_re') : do {
detect.pm:422 my $re = spec::re('instr_marker_re');
handoff_turn.pm:163 my $sre = eval { spec::re('sentinel_re') } or return 1;
secrets.pm:107 return [ @{ spec::secret_rules() }, @x ];
settings.pm:1053 my @shipped = spec::has('prod_classes') ?
settings.pm:1053-1056 my @shipped = spec::has('prod_classes') ? ... my $re = eval { qr/$c->{re}/ } or next;
settings.pm:1056 my $re = eval { qr/$c->{re}/ } or next;
skills/approvals.pm:277 my $re = skills::spec::regex_at('approval_re') or return undef;
skills/approvals.pm:291 my $re = skills::spec::regex_at('approval_context_re') or
skills/approvals.pm:470 for my $set ([ map { $_->{re} } @{ (eval {
skills/approvals.pm:497 for my $k (@{ (eval { skills::spec::outward_classes() }) || []
skills/approvals.pm:592 my $re = skills::spec::regex_at('standing_words_re') or return
skills/approvals.pm:657 for my $c (@{ (eval { skills::spec::outward_classes() }) || []
skills/approvals.pm:704 for my $c (@{ (eval { skills::spec::outward_classes() }) || []
skills/approvals.pm:739 my $pre = skills::spec::regex_at('protected_branch_re');
skills/approvals.pm:889 my $ro = skills::spec::regex_at('readonly_cmd_re');
skills/core.pm:551 my $spec = eval { skills::spec::get('prod_classes') };
skills/core.pm:556 my $re = eval { qr/$c->{re}/ } or next;
skills/core.pm:600 fold_re => skills::spec::fold_line_re(), tag_re =>
skills/export.pm:160 my ($mre, $sre) = (skills::spec::marker_re(),
skills/jobs.pm:213 my $classes = eval { skills::spec::outward_classes() } || [];
skills/jobs.pm:311 my $re = eval { qr/$e->{re}/ } or next;
skills/lint.pm:138 my ($mre, $sre) = (skills::spec::marker_re(),
skills/lint.pm:212 my ($tre, $vre) = (skills::spec::time_re(),
skills/lint.pm:249 my $tag_re = skills::spec::regex_at('carry.tag_re');
skills/lint.pm:301 my $classes = skills::spec::private_path_classes();
skills/lint.pm:327 if (my $idr = skills::spec::id_range_re()) {
skills/lint.pm:439 if (my $are = skills::spec::acuity_re()) {
skills/lint.pm:451 my $cb = skills::spec::clutter_class('code-block');
skills/lint.pm:463 my @logcl = grep { defined } map {
skills/lint.pm:466 my $hr = skills::spec::clutter_class('hash-run');
skills/lint.pm:545 my $idr = $at{'id-range'} ? skills::spec::id_range_re() : undef;
skills/measure_handoff.pm:222 my $classes = eval { skills::spec::outward_classes() } || [];
skills/publish.pm:375 my ($mre, $sre) = (skills::spec::marker_re(),
skills/risk.pm:143 for my $c (@{ skills::spec::get('outward_classes') || [] }) {
skills/risk.pm:145 my $re = eval { qr/$c->{re}/ } or next;
skills/risk.pm:164 for my $c (@{ skills::spec::get('risk_classes') || [] }) {
skills/risk.pm:166 my $re = eval { qr/$c->{re}/ } or next;
skills/risk.pm:171 my $ro = skills::spec::regex_at('readonly_cmd_re') or die
skills/risk.pm:172 my $tb = skills::spec::regex_at('test_build_re') or die
skills/risk.pm:590 my $pbr = skills::spec::get('protected_branch_re');
skills/risk.pm:591 my $pre = defined $pbr ? eval { qr/$pbr/ } : undef;
skills/spec.pm:12-21 sub load { ... return $SPEC;\n}
skills/spec.pm:55 return eval { qr/$v/ };
skills/spec.pm:73 my $re = eval { qr/$e->{re}/ } or next;
skills/spec.pm:141 my $re = $f =~ /\A\^/ ? eval { qr/$f/ } : qr/\A\Q$f\E\z/;
skills/spec.pm:151 my $re = eval { qr/$v/ };
skills/spec.pm:166 return eval { qr/$v/ };
skills/spec.pm:181 my $re = eval { qr/$e->{re}/ } or return undef;
skills/spec.pm:195 my $re = eval { qr/$p/i } or next;
skills/util.pm:101 $text = text($text);
skills/wait.pm:80 my @exit_res = map { { re => qr/$_->{re}/, killed =>
skills/wait.pm:140 my @m = $spec =~ /$re/ or next;
skills/wait.pm:152 my @m = $spec =~ /$re/ or next;
skills/wait.pm:170 die skills::cli::usage("marker regex holds $bad") if
spec.pm:18 my $s = jsonc::decode($raw);
spec.pm:39 my $re = eval { qr/$src/ };
spec.pm:61 my $re = eval { qr/$src/ } or next;
trial.pm:532 my $rules = eval { spec::secret_rules() };
watch/ctx.pm:273-278 sub load_spec { ... return ref $spec eq 'HASH' ? $spec : {};\n}
watch/export.pm:612 my $re = eval { qr/$src/ } or next;
watch/hooks.pm:42 my @ours = grep { defined } map { watch::spec::regex($spec, $_)
watch/hooks.pm:62 my $rx = watch::spec::regex($ctx->{spec}, 'instr_marker_re');
watch/shape.pm:85 my $full = watch::spec::regex($spec || {}, 'time_re') ||
watch/shape.pm:86 my $legacy = watch::spec::regex($spec || {}, 'time_legacy_re')
watch/shape.pm:340 my $fold_rx = watch::spec::regex($spec, 'fold_line_re');
watch/shape.pm:368 my $classes = watch::spec::classes($spec, 'clutter_classes');
watch/shape.pm:450 my $row_rx = watch::spec::regex($spec,
watch/shape.pm:451 my $more_rx = watch::spec::regex($spec, 'more_compaction_re');
watch/spec.pm:44 my $rx = compile($p->[1], 'm');
watch/spec.pm:54 my $rx = eval { $flags eq 'm' ? qr/$re/m : qr/$re/ };
watch/sweep.pm:480 my $outward = watch::spec::classes($ctx->{spec},
watch/sweep.pm:482 my $pbr = ref $ctx->{spec} eq 'HASH' ?
watch/sweep.pm:483 local $watch::rows::PROTECTED_RE = (defined $pbr && !ref $pbr)
```
