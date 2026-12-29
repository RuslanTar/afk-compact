package copies;
# lib/copies.pm: summary copies.
#   main    -> <bucket>/compact/<stamp>_<sid8>_c<seq>-<id6>.md
#   sub     -> <bucket>/compact/subagents/<stamp>_<sid8>[-a<agent8>]_c<seq>-<id6>.md
#   unknown -> <bucket>/compact/unattributed/<stamp>_<sid8>_<id6>.md
# <id6> = nonce6, or h + 5 hex of the normalized body's sha256. One copy per id6:
# an existing file is verified by sha (EXISTS sha-match / sha-differs, or sha-differs-trailer
# when the text is the copy plus lines after the copy's end), never
# replaced; a true h-id collision with other content gets -2. seq under seq.lock.
# Mode 0400; frontmatter from the dispatch record and the boundary row only.
# 0.1.5 (stable ledger): a main copy of a shaped summary (an ok verdict) also holds the
# ledger lines of the session's newest earlier ok copy, or of its newest published handoff when
# that is newer (ledger_base), that the summary dropped
# without a Superseded line (lib/ledger.pm), copied unchanged into their sections; frontmatter
# `ledger_carried` names them with the summary's own sha256, which copy_sha returns, so a second
# save of the same summary still matches; a late save from a stash carries nothing (a newer copy may exist by then). The
# `copy` row gains `ledger {carried, changed, reused}` (counts).
use strict;
use warnings;
use utf8;

our @SLOTS = ('compact', 'compact/subagents', 'compact/unattributed');

sub slot_dir {
    my ($bucket, $scope) = @_;
    return "$bucket/compact" if $scope eq 'main';
    return "$bucket/compact/subagents" if $scope eq 'sub';
    return "$bucket/compact/unattributed";
}

sub id6 {
    my ($nonce, $sha) = @_;
    return substr($nonce, 0, 6) if nonce::valid($nonce);
    return 'h' . substr($sha, 0, 5);
}

# find(bucket, id6) -> path of the copy carrying this id6, or undef
sub find {
    my ($bucket, $id6) = @_;
    for my $s (@SLOTS) {
        for my $f (util::list_dir("$bucket/$s")) {
            return "$bucket/$s/$f" if $f =~ /[-_]\Q$id6\E\.md$/;
        }
    }
    return undef;
}

# body sha of an existing copy (the original's sha when the copy is redacted)
sub copy_sha {
    my ($path) = @_;
    my $raw = util::read_file($path) // return (undef, {});
    my ($fm, $body) = frontmatter::read($raw);
    return (undef, {}) unless $fm;
    if (defined $fm->{redacted} && $fm->{redacted} =~ /sha256 ([0-9a-f]{64})/) { return ($1, $fm) }
    # 0.1.5: a copy with carried ledger lines records the summary's own sha256 too
    if (defined $fm->{ledger_carried} && !ref $fm->{ledger_carried} && $fm->{ledger_carried} =~ /sha256 ([0-9a-f]{64})/) { return ($1, $fm) }
    # The copy holds the normalized body (final \n); an empty body is written as one \n.
    $body = '' if $body eq "\n";
    return (sha::hex256($body), $fm);
}

# Is this path one of the plugin's own raw-summary stashes of this session
# (<watch>/<sid>/pending/<id6>.post.md or <nonce>.mod.md)?
sub own_stash {
    my ($path) = @_;
    my $sd = rc::sid_dir();
    return 0 unless defined $path && defined $sd && -f $path && !-l $path;
    return 0 unless util::basename($path) =~ /\A(?:[0-9a-f]{6}|h[0-9a-f]{5}(?:-\d+)?)\.post\.md\z|\A[0-9a-f]{8}\.mod\.md\z/;
    my $real = util::real_path($path);
    my $dir = util::real_path("$sd/pending");
    return (defined $real && defined $dir && util::dirname($real) eq $dir) ? 1 : 0;
}

# drop_stash(path, result [, save]) -> 1 when removed. F2-7: once a copy holds
# the summary (saved, unattributed, late, or EXISTS sha-match), the plugin's own transient
# raw stash goes, so a HARD secret redacted in the copy does not stay beside it. Only our
# stash files; an unsaved stash (refused, mismatch, deferred) stays for reconcile. The
# content-free .post.json meta stays. Text after `</summary>` is in no copy: a stash that has some is
# kept redacted first (_keep, why after-close), and stays when that fails.
sub drop_stash {
    my ($path, $result, $save) = @_;
    return 0 unless defined $result && $result =~ /\A(?:saved|unattributed|late|exists)\z/;
    return 0 unless own_stash($path);
    my $text = util::read_file($path);
    return _keep($path, $text, 'after-close', $save) ? 1 : 0 if defined $text && _left_out($text);
    return unlink($path) ? 1 : 0;
}

# Does the text hold more after `</summary>` than the copy's body takes? Claude Code writes nothing
# there in the text a PostCompact hook gets, so it is the model's.
sub _left_out { return (detect::normalize($_[0]))[3] }

# trailer_only(scan => scan, verdict => v, sha => the copy's body sha) -> 1 when the text's
# verdict is ok-trailer and its body, cut at its closing line or at a later line, has that sha: the
# text is the copy, which may hold text of the model's own after the closing line, plus lines after the
# copy's end, so the copy is complete (AT-M3-17). Claude Code's trailer lines change between
# versions, so this is checked on the text itself, not against the copy_trailers list.
sub trailer_only {
    my (%a) = @_;
    my ($s, $csha) = @a{qw(scan sha)};
    return 0 unless ($a{verdict} // '') eq 'ok-trailer' && defined $csha && ref $s eq 'HASH' && defined $s->{sentinel_from_end};
    my @b = @{ $s->{lines} || [] };
    my $k = 0;
    for (my $j = $#b; $j >= 0 && $k < $s->{sentinel_from_end}; $j--) {
        next if $b[$j] =~ /^\s*$/;
        $k++;
        return 1 if sha::hex256(join("\n", @b[0 .. $j]) . "\n") eq $csha;
    }
    return 0;
}

# settle_mismatch(path => stash, save => copies::save result (EXISTS sha-differs), scan => scan)
# -> 'dropped' | 'kept' | undef (not our stash, or no mismatch):
#   redundant: the stash is the copy plus lines after the copy's end (trailer_only, AT-M3-17), and has
#     no text after a `</summary>` -> the stash goes,
#     row stash_dropped {id6, nonce, why: redundant, copy_rel};
#   else the stash is kept redacted (_keep), why mismatch, or after-close when only that text differs.
sub settle_mismatch {
    my (%a) = @_;
    my ($path, $save) = @a{qw(path save)};
    return undef unless ref $save eq 'HASH' && ($save->{result} // '') eq 'mismatch';
    return undef unless own_stash($path);
    my $text = util::read_file($path) // return undef;
    my $s = $a{scan} || detect::scan($text);
    my ($csha) = defined $save->{path} ? copy_sha($save->{path}) : (undef);
    my $only = trailer_only(scan => $s, verdict => $save->{verdict}, sha => $csha);
    if ($only && !_left_out($text)) {
        my ($id6, $nonce) = _stash_ids($path, $save) or return undef;
        return undef unless unlink $path;
        rc::emit('stash_dropped', [id6 => $id6, nonce => $nonce, why => 'redundant', copy_rel => $save->{rel}]);
        return 'dropped';
    }
    return _keep($path, $text, ($only ? 'after-close' : 'mismatch'), $save, $s);
}

# _stash_ids(path, save) -> (id6, nonce, stem, kind): the save's own ids, else those in the file's name
sub _stash_ids {
    my ($path, $save) = @_;
    my ($stem, $kind) = util::basename($path) =~ /\A(.+)\.(post|mod)\.md\z/ or return;
    return ($save->{id6} // ($kind eq 'mod' ? substr($stem, 0, 6) : $stem), $save->{nonce} // ($kind eq 'mod' ? $stem : undef), $stem, $kind);
}

# _keep(path, text, why, save [, scan]) -> 'kept' | undef: the stash is rewritten with the
# summary-copy redaction (HARD, as a saved copy) to pending/<id>.<post|mod>.mismatch.md (0600, temp +
# link, never over an earlier keep), its sha side file beside it, then the raw stash goes; row
# stash_kept {id6, nonce, why, redacted_n}. Kept files are never deleted by the plugin.
sub _keep {
    my ($path, $text, $why, $save, $s) = @_;
    $save = {} unless ref $save eq 'HASH';
    my ($id6, $nonce, $stem, $kind) = _stash_ids($path, $save) or return undef;
    my $raw_sha = sha::hex256(($s || detect::scan($text))->{normalized});
    my ($csha) = defined $save->{path} ? copy_sha($save->{path}) : (undef);
    my $chars = $text;
    utf8::decode($chars) unless utf8::is_utf8($chars);
    my ($kept, $rh) = secrets::redact($chars, ['HARD']);
    my $n = 0;
    $n += $_->{count} for @$rh;
    my $dir = util::dirname($path);
    my $target;
    my $tmp = sprintf('%s/.%s.%s.mismatch.tmp-%d-%04x', $dir, $stem, $kind, $$, int(rand(65536)));
    return undef unless eval { util::write_excl($tmp, $kept, 0600) };
    for my $try (1 .. 9) {
        my $cand = "$dir/$stem.$kind" . ($try > 1 ? "-$try" : '') . '.mismatch.md';
        if (link($tmp, $cand)) { $target = $cand; last }
        last unless $!{EEXIST};
    }
    unlink $tmp;
    return undef unless defined $target;
    (my $side = $target) =~ s/\.md\z/.json/;
    my $kb = $kept;
    utf8::encode($kb) if utf8::is_utf8($kb);
    eval {
        util::write_excl($side, jsonc::encode_bytes(jsonc::obj(
            v => 1, id6 => $id6, nonce => $nonce, kind => $kind, raw_sha256 => $raw_sha, kept_sha256 => sha::hex256($kb),
            redacted => sprintf('%d (%s)', $n, ($n ? secrets::rule_ids($rh) : '-')), copy_rel => $save->{rel},
            copy_sha256 => $csha, ts => util::iso_ms(util::now()))) . "\n", 0600);
    };
    unlink $path;
    rc::emit('stash_kept', [id6 => $id6, nonce => $nonce, why => $why, redacted_n => $n]);
    return 'kept';
}

# attribute(path => old copy, agent => agent id, proof => a|b|c) -> {ok => 1, path, rel, seq}
# or {why}: the fill step. A sub-unknown copy in compact/subagents/ is
# re-created under <same stamp>_<sid8>-a<agent8>_c<seq'>-<id6>.md (seq' under seq.lock), its
# frontmatter the old one in the old order with actor, compaction_seq replaced and
# attributed_by, attributed_at, renamed_from added; the body byte-identical. Exclusive create,
# 0400, then re-read: the frontmatter parses and the body sha equals the old body's; only then
# the old name is unlinked (a new file, never an edit in place). Any failure leaves the
# old file, and a new file that was written but did not verify is unlinked.
sub attribute {
    my (%a) = @_;
    my ($old, $agent, $proof) = @a{qw(path agent proof)};
    my $base = util::basename($old // '');
    return { why => 'not-sub-unknown' } unless $base =~ /\A(\d{4}-\d\d-\d\d_\d\d-\d\d-\d\d)_([0-9a-z]{8})_c\d+-([0-9a-z-]+)\.md\z/;
    my ($stamp, $sid8, $id6) = ($1, $2, $3);
    my $dir = util::dirname($old);
    return { why => 'not-subagents' } unless util::basename($dir) eq 'subagents' && util::basename(util::dirname($dir)) eq 'compact';
    return { why => 'agent' } unless defined $agent && $agent =~ /\A[A-Za-z0-9][A-Za-z0-9_-]*\z/;
    my $raw = util::read_file($old) // return { why => 'unreadable' };
    return { why => 'frontmatter' } unless $raw =~ /\A(---\n)(.*?\n)(---\n)(.*)\z/s;
    my ($head, $body) = ($2, $4);
    my ($fm) = frontmatter::read($raw);
    return { why => 'frontmatter' } unless $fm && ($fm->{actor} // '') eq 'sub-unknown';
    my $sid = $fm->{session_id} // return { why => 'frontmatter' };
    my $body_sha = sha::hex256($body);
    my $tag = '-a' . substr($agent, 0, 8);
    my $sd = rc::sid_dir() // return { why => 'no-watch' };
    my $out = eval {
        lock::with("$sd/seq.lock", { sid => $sid, actor => $agent }, sub {
            my $seq = _seq($dir, $sid8, $tag);
            my $new = "$dir/${stamp}_${sid8}${tag}_c${seq}-$id6.md";
            my @lines;
            for my $l (split /\n/, $head) {
                if ($l =~ /\Aactor: /) { push @lines, 'actor: ' . frontmatter::_scalar($agent) }
                elsif ($l =~ /\Acompaction_seq: /) { push @lines, "compaction_seq: $seq" }
                else { push @lines, $l }
            }
            push @lines, "compaction_seq: $seq" unless grep { /\Acompaction_seq: / } @lines;
            push @lines, 'attributed_by: ' . frontmatter::_scalar("reconcile-$proof"), 'attributed_at: ' . frontmatter::_scalar(util::iso(util::now())),
                         'renamed_from: ' . frontmatter::_scalar($base);
            my $data = "---\n" . join("\n", @lines) . "\n---\n" . $body;
            return { why => 'exists' } unless util::write_excl($new, $data, 0400);
            _test_corrupt($new);
            my $back = util::read_file($new);
            my ($bfm) = frontmatter::read($back);
            my ($bbody) = defined $back && $back =~ /\A---\n.*?\n---\n(.*)\z/s;
            if (!$bfm || ($bfm->{actor} // '') ne $agent || !defined $bbody || sha::hex256($bbody) ne $body_sha) {
                unlink $new;
                return { why => 'verify' };
            }
            unlink($old) or do { unlink $new; return { why => 'unlink' } };
            return { ok => 1, path => $new, seq => $seq };
        }, wait_ms => 500);
    };
    return { why => (($@ // '') =~ /lock-timeout/ ? 'lock-timeout' : 'write-error') } unless $out;
    $out->{rel} = substr($out->{path}, length(rc::root()) + 1) if $out->{ok};
    return $out;
}

# Test seam (STORE_TEST_MODE only): STORE_TEST_FILL_CORRUPT=1 flips one byte of a fill's new
# file before its read-back, so the verification fails (AT-ST-09 c).
sub _test_corrupt {
    my ($p) = @_;
    return unless util::test_mode() && ($ENV{STORE_TEST_FILL_CORRUPT} // '') eq '1';
    chmod 0600, $p;
    my $d = util::read_file($p) // return;
    substr($d, -2, 1) = substr($d, -2, 1) eq 'x' ? 'y' : 'x';
    open(my $fh, '>:raw', $p) or return;
    print $fh $d;
    close $fh;
    chmod 0400, $p;
}

# Away digest phase 1: the copy's frontmatter
# status from the summary's own Status word: finished (or the older done) is completed, a blocked
# lane (hard-blocked, soft-blocked, or the older blocked and waiting-*) is blocked, anything else
# (working, active, none) is in-progress. The model's word, not a checked fact, read as the
# plugin's lane check reads the summary's own text (hooks/lib/lane.ts laneFacts and laneOf, less
# what only the session measures): the Status, Step 1 and Gate lines from `## Resume here` (the
# whole body when it has none), the steps from `## Next steps` alone, an item's last `· todo` or
# `· done` that ends its words (never `· done when`).
# - finished counts as completed only with a Next steps section (a summary cut near its cap can
#   lose it), every listed step marked done, the steps in the summary (not `see handoff`), and
#   Step 1 none or proposed; else in-progress;
# - a blocked word counts as in-progress while a step can run: one marked todo and `waits: none`,
#   or one that names no gate, ask, pending answer, wait or needed approval and has no held step
#   listed before it, or Step 1 set with `Gate: none` (Step 1 itself naming none of them). No step with no wait mark reads more held
#   on a job, or freer, than on release-0.1.1b (lane.ts
#   `holdOf`): a step 0.1.1b reads held ($HELD_RE, unchanged) is held on the user, a wait on a
#   job too (`Wait for the timer notification, then reply`: a known limit of 0.1.1); a step it
#   reads free is held on a job only when a job trigger leads it (`On the timer notification,
#   reply …`, `when CI finishes, …`, `After the run, commit`; lane.ts `JOB_RE`) and no person,
#   pronoun or person's say stands anywhere in it. A job hold is not a step that can run: the
#   copy is taken with no result in, so it stays blocked (only the session's result turn reads
#   it working). A wait mark (`· waits: job`, `· waits: you` or `· waits: none`, after any separator
#   a step mark takes; lane.ts `WAITS_SRC`) leads the wording unless the step is gated: `job` and
#   `you` hold it, `none` says that it can run (unless its words need the person: _needs_person;
#   `gated` in `non-gated` or `not gated` is no gate), an item with
#   one and no step mark read is to do, and the mark of the first Next steps item not done
#   (Step 1's item), while it is to do, holds Step 1 under `Gate: none`. The form's placeholder
#   copied as it stands (`waits: job|you|none`) is no mark.
# 0.1.5: the other common marks read too (lane.ts MARK_SRC, word for word): after `—`,
# `–`, `•`, `:`, `(` or a spaced `-` or `--`, in any case, and a mark may take a note in brackets
# (`— done (commit 1a2b3c)`). _step_mark says which one counts.
my $MARK_RE = qr/(·|•|—|–|:|\(|\s--?)\s*(todo|done)(?=\s*$|\s*[;,.()]|\s+\d+\.\s)/mi;
# JS `\s`: wider than /aa's ASCII `\s` (a no-break or thin space is one), so a regex lane.ts
# applies to raw text reads its spaces as this class; `holdOf` reads them as a plain space for
# the job reading.
my $JS_SPACE = qr/[\t\n\x{0B}\f\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]/;
# The hold regexes from here on read with /aa, as JS does: \w, \d and \b are ASCII, and no
# non-ASCII letter folds to an ASCII one (`café`, `B-٣`, `Müller` read as in lane.ts). The wait
# mark is read on raw text, so its spaces are JS's (`·<no-break space>waits: job` is one). It
# reads after the separators a step mark takes ($MARK_RE's, lane.ts `MARK_SEP`: `- waits: you -
# todo` holds the step), inside brackets too.
my $WAITS_RE = qr/(?:·|•|—|–|:|\(|$JS_SPACE--?)$JS_SPACE*waits:$JS_SPACE*(job|you|none)\b(?!$JS_SPACE*[|\/])/iaa;
# lane.ts `GATED`: `gated`, but not `non-gated`, `not gated`, `never gated`.
my $GATED = qr/(?<!\bnon[- ])(?<!\bnot )(?<!n't )(?<!n\x{2019}t )(?<!\bnever )(?<!\bno longer )\bgated/iaa;
my $GATED_RE = qr/(?:$GATED|\bask user)\b/iaa;
my $HELD_RE = qr/$GATED\b|\b(?:ask user|pending answer|wait(?:s|ing)? (?:on|for)|await(?:s|ing)?|blocked (?:on|by)|needs? (?:an? )?(?:approval|the user|user|owner|you|your))\b/iaa;
# lane.ts `JOB_RE` and its parts, word for word.
my $J_WORD = q{(?:(?!(?:of|from|by|for)\s)[\w.#/"`-]+\s+)};
my $J_JOB = q{(?:jobs?|builds?|CI|pipelines?|timers?|agents?|subagents?|workflows?|shells?|runs?|tasks?|tests?|suites?|B-\d+)};
my $J_RESULT = q{(?:results?|outputs?|completion|returns?|notifications?)};
my $J_JOB_RESULT = "(?:notifications?|$J_JOB(?:'s)?\\s+$J_RESULT|(?:results?|outputs?|completion|returns?)\\s+(?:of|from)\\s+(?:(?:the|that|this|its)\\s+)?$J_WORD?$J_JOB)";
my $J_FINISH = q{(?:finish(?:es|ed)?|ends?|ended|completes?|completed|arrives?|arrived|returns?|returned|comes? (?:in|back)|reports? back|reported back|}
    . q{fires?|fired|exits?|exited|pass(?:es|ed)?|fail(?:s|ed)?|succeed(?:s|ed)?|is (?:done|in|back|green|red|over)|are (?:done|in|back|green|red|over))};
my $J_LEAD = q{^(?:\d+\.\s+)?(?:then,?\s+)?};
my $JOB_RE = qr/${J_LEAD}(?:on|upon|after)\s+(?:$J_WORD){0,4}?$J_JOB_RESULT\b|${J_LEAD}(?:upon|after)\s+(?:(?:the|that|this|its)\s+)?(?:B-\d+\s+)?$J_JOB\s*[,;:]|${J_LEAD}(?:when|after|once|as soon as)\s+(?:$J_WORD){0,4}?(?:$J_JOB(?:'s)?\s+)?(?:$J_JOB|$J_RESULT)\s+(?:$J_WORD){0,2}?$J_FINISH\b/iaa;
# lane.ts `PRONOUN`, `PERSON`, `APPROVAL`, `USER_WINS_RE` and `OWN_REPLY_RE`, word for word: a
# person, a pronoun or a person's say anywhere in the step keeps it off the job (a `reply` or
# `answer` with no object opening the step or a clause after `,`, `—` or `then` is the session's
# own, not one). Helper case AD-11 checks this file's _hold_of against the wording lists of
# plugin/tests/unit/lane.test.ts.
my $J_PRONOUN = q{(?:I|me|my|mine|myself|we|us|our|ours|you|your|yours|he|him|his|she|her|hers|they|them|their|theirs|}
    . q{someone|somebody|anyone|anybody|everyone|everybody|nobody|who|whom|whoever)};
my $J_PERSON = q{(?:users?|owners?|humans?|people|persons?|reviewers?|approvers?|maintainers?|teams?|teammates?|colleagues?|clients?|customers?|}
    . q{vendors?|stakeholders?|managers?|designers?|engineers?|developers?|leads?|QA|PMs?|POs?|CTO|CEO|SREs?|ops|on-call|CAB|legal|operators?|admins?)};
my $J_APPROVAL = q{(?:approv\w*|accept(?:s|ed|ing|ance)?|permi(?:ssions?|ts?|tted)|authori[sz](?:e|es|ed|ing|ation)|allow(?:s|ed)?|}
    . q{go[- ]ahead|go/no-go|no-go|green[- ]?(?:light(?:s|ed)?|lit)|say-so|final say|thumbs?[- ]?ups?|nods?|bless(?:ing|ed)?|}
    . q{acks?|acked|votes?|voted|verdicts?|consent\w*|clearance|sign(?:s|ed|ing)?[- ]?offs?|LGTM|OK|okay|yes|}
    . q{confirm\w*|review\w*|feedback|answer\w*|repl(?:y|ies|ied)|respon(?:se|ses|d|ds|ded)|input|instructions?|directions?|}
    . q{guidance|decid(?:e|es|ed|ing)|decisions?|choose|chooses|chose|choices?|questions?|ask(?:s|ed|ing)?|request\w*|agree\w*|}
    . q{check(?:s|ed|ing)?\s+(?:in\s+)?with|pending|needs?|needed|manual(?:ly)?|gat(?:e|es|ed|ing))};
my $USER_WINS_RE = qr/\b(?:$J_PRONOUN|$J_PERSON|$J_APPROVAL)(?![\w-])/iaa;
my $OWN_REPLY_RE = qr/(^|[,—]|\bthen\b)(\s*(?:\d+\.\s+)?)(?:repl(?:y|ies)|answers?)(?=\s*(?:$|[,.;·—]|(?:with|and|in)\b))/iaa;

# What holds a step (lane.ts `holdOf`): 'user', 'job', or undef when it can run. Held on the
# user where release-0.1.1b reads it held ($HELD_RE on the step as it is); else on a job when a
# job trigger leads it and no user-wins word stands in it; else free, as on 0.1.1b.
sub _hold_of {
    my ($text, $rows) = @_;
    my $w = _waits_of($text, $rows);
    return $w eq 'none' ? undef : $w if defined $w;
    return 'user' if $text =~ $HELD_RE;
    $text =~ s/$JS_SPACE/ /g;
    (my $u = $text) =~ s/$OWN_REPLY_RE/$1$2/g;
    return $text =~ $JOB_RE && $u !~ $USER_WINS_RE ? 'job' : undef;
}

# What a step's wait marks say (lane.ts `waitsOf`): 'user' when one says `you` or the step is
# gated, else 'job' when one says `job`, else 'none', or 'user' where the step needs the person
# whatever its mark (_needs_person; $rows: _approval_rows); undef without a mark.
sub _waits_of {
    my ($item, $rows) = @_;
    my @marks = map { lc } $item =~ /$WAITS_RE/g;
    return undef unless @marks;
    return 'user' if $item =~ $GATED_RE || grep { $_ eq 'you' } @marks;
    return 'job' if grep { $_ eq 'job' } @marks;
    return _needs_person($item, $rows) ? 'user' : 'none';
}

# ---- what a step does, read from its words (lane.ts, the block of the same name, says each rule;
# the patterns are the same word for word, and helper case AD-17 checks both sides with one set of
# rows). A step that names an act on others is the user's unless it is read safely as local work.
# Compiled at the first use: most calls of the helper read no lane.
my $S;
sub _step_words {
    return $S if $S;
    my $act = q{(?:(?:force|squash|auto|fast-forward|re)[- ]?)?(?:push(?:es|ing)?|merg(?:e|es|ing)|deploy(?:s|ing|ments?)?|releas(?:e|es|ing)|publish(?:es|ing)?|ships?|promot(?:e|es|ing)|roll(?:s|ing)?[- ]?outs?|go(?:es|ing)? live)};
    my $done = q{(?:pushed|merged|deployed|released|published|shipped|promoted|rolled out|posted|sent|live)};
    my $end = q{(?=\s*(?:$|[\d#!,;:.)])|\s+(?:v\d|(?:to|on|in|into|onto|for|of|from|with|at|by|after|before|when|once|as|via|through|without|again|now|today|first|is|are|was|done|ready|titled|called|named|that|which|and|or|then|only|x)\b))};
    my $not = q{(?<!\bnot )(?<!n't )(?<!\bno )(?<!\bnever )(?<!\bno longer )(?<!\bwithout )(?<!\bnor )};
    my $say = q{(?:approvals?|permissions?|authori[sz]ations?|sign-?offs?|go-aheads?|go ahead|green light|consent|clearance|blessing|nod|OK|okay)};
    my $local = q{(?:re-?)?(?:read|writ|draft|fix|add|implement|refactor|document|describ|test|check|verif|review|inspect|investigat|analy[sz]|compar|updat|edit|chang|adjust|extend|renam|clean|tid|format|lint|debug|trac|profil|measur|benchmark|count|list|find|search|look|collect|gather|not|record|log|summari[sz]|explain|plan|design|sketch|outlin|study|research|explor|build|compil|install|generat|mock|stub|simulat|reproduc|bisect|rebas|commit|stag|stash|fetch|pull|diff|sav|copy|stor|pars|handl|support|cover|correct|improv|resolv|simplif|optimi[sz]|split|extract|convert|port|mention|translat|remov|delet|wait|watch|monitor|poll|track|see|report|tell|show|answer|reply)(?:e|ed|es|s|y|ies|ying|ing|ting|ning)?};
    my $gh_read = q{(?:(?:pr|mr|run|issue|release|repo|ci|workflow)\s+(?:view|list|diff|checks|status|watch|checkout|download|clone)|search|status|auth)};
    my $local_cmd = q{(?:cat|less|head|tail|ls|rg|grep|sed|awk|jq|wc|find|diff|vim|pytest|jest|vitest|rspec|tsc|eslint|ruff|mypy|curl|python3?|node|ruby|perl|bash|sh|zsh|uv|docker\s+(?:build|run|compose|ps|logs|images|exec)|}
        . q{git\s+(?:-C\s+\S+\s+)?(?:add|blame|branch|checkout|cherry-pick|commit|describe|diff|fetch|grep|log|pull|rebase|reset|restore|rev-parse|show|stash|status|switch|worktree)|}
        . q{(?:npm|yarn|pnpm|cargo|go|make|npx|bundle exec)\s+(?:run\s+)?(?:test|check|lint|build|docs|ci|install|rspec|tsc)\w*|(?:gh|glab)\s+} . $gh_read . ')';
    my $others = q{(?:team|reviewers?|clients?|customers?|colleagues?|maintainers?|vendors?|stakeholders?|managers?|everyone|support|mailing list|channel|Slack|Discord|Telegram|Jira|Linear|Confluence|Notion)};
    my $prod = q{(?:(?:on|onto|to|against)\s+(?:the\s+)?(?:live|prod(?:uction)?)|(?:on|in)to\s+(?:main|master|trunk))};
    my $re = sub { my $x = join '', @_; return qr/$x/iaa };
    $S = {
        say => $re->('\b', $say, '\b'),
        say_needed => $re->(
            $not, q{\b(?:needs?|needing|requir(?:es?|ed|ing)|await(?:s|ing)?|wait(?:s|ing)? (?:on|for)|pending|subject to|after|once|upon|until|ask(?:s|ing)? for|get|request(?:s|ing)?)\s+(?:(?!no\b|not\b|any\b)[\w'-]+\s+){0,4}?}, $say, '\b', $end,
            '|', $not, '\b', $say, q{\s+(?:(?:is|was|still|explicitly)\s+)*(?:required|needed|pending|missing|outstanding|first)\b},
            q{|\b(?:once|if|when|until|after|unless)\s+(?:[\w'-]+\s+){0,3}?approve[ds]\b|\b(?:must|has to|have to)\s+(?:first\s+)?approve\b}),
        say_by => $re->(q{\byour\s+(?:[\w-]+\s+){0,2}?(?:approval|permission|authori[sz]ation|sign-?off|go-ahead|go ahead|green light|consent|clearance|blessing|OK|okay|nod|say-so)\b|(?:\b(?:your|[\w-]+'s|owner|user|explicit)\s+(?:[\w-]+\s+){0,2}?(?:approval|permission|authori[sz]ation|sign-?off|go-ahead|go ahead|green light|consent|clearance|blessing|OK|okay|nod|say-so)\b|\b(?:with|without|under|given|by|on)\s+(?:(?:an?|explicit|written|clear|prior)\s+){0,2}(?:approval|sign-?off|go-ahead|go ahead|consent|clearance|blessing)\b)}, $end),
        no_need => $re->(q{(?:\bnot|n't|\bno longer|\bnever)\s+(?:need|requir|wait|depend)\w*\s+(?:[\w'-]+\s+){0,4}?}, $say, q{\b|\bno\s+(?:\w+\s+){0,2}?}, $say, q{\s+(?:is\s+)?(?:needed|required|necessary)\b|\b(?:needs?|requires?)\s+no\s+(?:\w+\s+){0,2}?}, $say, q{\b}),
        # lane.ts `awaitsAnswer`: the person's answer in the step's own words; a fact it checks before is none.
        yes => $re->(q{\b(?:if|once|when|on|unless)\s+(?:(?:the\s+)?(?:(?:user|owner)'s\s+|your\s+)?(?:answer|reply)\s+is\s+|(?:it|that|this)\s+(?:is|was)\s+)?(?:an?\s+)?["']?(?:yes\b|(?:no|ok|okay)(?=["']?\s*(?:$|[:;,.)-]|then\b))|(?:confirmed|agreed|accepted|wanted|desired)\b(?!\s+(?:by|in|with|from|as|that)\s+(?!(?:you|the\s+(?:user|owner))\b)))}),
        fact => $re->(q{\b(?:check|verif|test|whether|compar|see if|look|search|inspect|grep|count|is there|does)}),
        person_says => $re->(
            q{\b(?:if|once|when|after|as soon as|unless|until|provided|assuming)\s+(?:that\s+)?(?:you(?:'ve|'re)?\s+(?:(?:have|has|had|do|does|are|is|also|explicitly|first|then|still|would)\s+)*(?:confirm|approv|agree|accept|decid|answer|repl(?:y|ied)|respond|sign(?:ed)? off|say|said|give|gave|allow|permit|authori[sz]|choos|chose|pick|want|like|prefer|wish|ok\b|okay|fine|happy|tell|told|ask|order|request|let)},
            q{|the\s+(?:user|owner|person)(?:'s)?\s+(?:(?:have|has|had|do|does|are|is|also|explicitly|first|then|still|would)\s+)*(?:fine|happy|confirm|approv|agree|accept|decid|answer|repl(?:y|ie)|respond|sign(?:s|ed)? off|sa(?:ys?|id) (?:yes|so|go|ok)|g(?:ive|ave)\w* (?:the|an?|their) (?:ok|go|yes|word|nod|approval|green)|wants?\b|allow|permit|authori[sz]|ok'?s))},
            q{|\b(?:after|on|upon|pending|once|until|following)\s+(?:(?:your|(?:the\s+)?(?:user|owner)(?:'s)?)\s+(?:(?:explicit|final|next|own|clear)\s+)?(?:word|yes|nod|say-so|signal|answer|reply|response|decision|choice|verdict|feedback)|(?:(?:your|(?:the\s+)?(?:user|owner)(?:'s)?|explicit)\s+)?confirmation(?!\s+that\b))\b}, $end),
        local => $re->("^(?:$local|$local_cmd)", q{(?![\w-])}),
        local_cmd => $re->('^', $local_cmd, q{(?![\w-])}),
        known => $re->(q{^(?:re-?)?(?:append|appl|us|insert|replac|load|download|dump|print|past|combin|concat|sort|group|rank|number|annotat|highlight|fill|rework|shorten|trim|tighten|polish|wrap|get|bump|try|tri|scan|quer|select|sampl|estimat|calculat|comput|tabulat|plot|render|draw|transcrib|paraphras|proofread|evaluat|assess|audit|diagnos|figur|decid|choos|pick|clarif|learn|touch|mov|pars|adapt|align|tun|validat|assert|prov|demonstrat|finaliz|begin|keep|leav|ask|fold|answer|merg|rout|reword|spell|quot|cit|sum|total|return|work|sketch|say|acknowledg|not)(?:e|ed|es|s|y|ies|ying|[a-z]?ing)?(?![\w-])}),
        part => $re->(q{^(?:round|part|step|phase|lane|task|item|wave|batch|section|chapter)s?\s+[\w.-]+\s*(?:$|[,;(\x{2014}])}),
        for => $re->(q{^(?:re-?)?(?:compar|add|writ|draft|implement|document|describ|test|plan|design|explain)\w*\b}),
        to_act => $re->(q{\bto\s+(?:\w+ly\s+)?}, $act, q{\b|\b(?:with|by)\s+(?:(?:a|an|one)\s+)?}, $act, '\b', $end),
        make => $re->(q{^(?:mak|creat|cut|prepar|open|set)\w*\b}),
        run => $re->(q{^(?:re-?(?!start))?(?:run|start|trigger|execut|launch|do|perform|retr|finish|complet|continu|resum|repeat|redo|schedul)\w*\b}),
        tests => $re->(q{\b(?:tests?|specs?|suites?|lint(?:er)?|checks?|benchmarks?|dry[- ]run|simulations?)\b}),
        run_path => $re->(q{(?:^|[,;:(]\s*|\b(?:run|rerun|re-run|execute|start|launch|trigger|call|invoke|bash|sh|zsh|exec|sudo|make|just|rake|yarn|pnpm|npx|python3?|node|ruby|perl|and|then)\s+(?:the\s+)?)((?:[\w.~@-]*\/)*(?:deploy|publish|release|ship|push|promote|merge)[\w.:-]*)}),
        to_agent => $re->(q{^[\w-]+\s+(?:(?:the|an?|each|both|all|every|that|this)\s+)*(?:agents?|subagents?|teammates?|workers?|workflows?|sessions?|codex|B-\d+)\b(?:\s+(?:B-\d+|[\w-]*\d)\b)?(?=\s*$|\s+(?:for|to|about|on|with|whether|what|which|why|how|when|where|that|if|its|their|the|a|an|again|now)\b)|\bto\s+(?:(?:the|an?|each|both|all|every|that|this)\s+)*(?:\w+\s+)?(?:agents?|subagents?|teammates?|workers?|workflows?|sessions?|codex|B-\d+)\b(?:\s+(?:B-\d+|[\w-]*\d)\b)?(?=\s*$|\s+(?:for|to|about|on|with|whether|what|which|why|how|when|where|that|if|its|their|the|a|an|again|now)\b)}),
        elsewhere_to => $re->(q{\b(?:to|in|on)\s+(?:the\s+|our\s+)?(?:\w+\s+)?(?:}, $others, q{|PRs?|MRs?|issues?|tickets?|threads?)\b}, $end),
        about => $re->(q{\b(?:how|whether|what|when|where|why|which)\b.*\bto\s+}, $act, q{\b|\b(?:ready|safe|able|allowed|possible)\s+to\s+}, $act, q{\b}),
        on_prod => $re->(q{\b(?:on|onto|to|against)\s+(?:the\s+)?(?:live|prod(?:uction)?)\b}, $end),
        posts => $re->(
            q{^(?:post|send|e-?mail|mail|notify|announc|tweet|messag|ping|upload|broadcast)(?:e|s|es|ing)?\b(?!\s+(?:templates?|address(?:es)?|fields?|validation|handlers?|formats?|queue|types?|body|parser|bus|tests?|x)\b|\s+(?:to\s+)?(?:the\s+)?user\b)},
            q{|^comment(?:ing)?\s+(?:on|in)\b|^(?:reply|respond)(?:ing)?\s+to\b(?!\s+(?:the\s+)?user\b)|^reply(?:ing)?\s+(?:on|in)\s+(?:the\s+|a\s+)?(?:PR|MR|issue|ticket|thread|review|channel|Slack)\b|^land\s|^resolv(?:e|ing)\b.*\bthreads?\b|^(?:updat|edit|chang)(?:e|ing)?\s+(?:the\s+)?(?:Jira|Linear|Confluence|Notion|wiki|origin)\b},
            q{|^(?:add|writ|leav|put|attach|link|edit|updat|chang|set|mov|remov|delet|record|log|not|past|append|react)(?:e|ed|es|s|ing|ting|ning|ting)?\b(?:(?:(?!\b(?:how|what|why|whether|when|where|about)\b|\b(?:for|that|which)\s+(?:post|send|repl|comment|notif|writ|push|upload)).)*\s)?(?:to|on|in|into|from)\s+(?:the\s+|a\s+|our\s+)?(?:\w+\s+)?(?:PRs?|MRs?|issues?|tickets?|review(?: threads?)?|threads?|Jira|Linear|Slack|Discord|Telegram|Confluence|Notion|wiki)\b}, $end, q{|^(?:writ|talk|speak)(?:e|ing)?\s+to\s+(?:the\s+|our\s+)?}, $others, '\b',
            q{|^(?:check|confirm|consult)(?:ing)?\s+with\s+(?:the\s+)?(?:user|owner)\b},
            q{|^answer(?:ing)?\s+(?:the\s+|our\s+)?}, $others, q{\b|^(?:tell|inform|show|remind)(?:ing)?\s+(?:the\s+|our\s+)?}, $others, '\b',
            q{|^(?:share|report|hand|give|write|say|reach|talk|explain|check|confirm|consult)\b(?:(?:(?!\b(?:how|what|why|whether|when|where|about)\b|\b(?:for|that|which)\s+(?:post|send|repl|comment|notif|writ|push|upload)).)*\s)?(?:to|with|in|on)\s+(?:the\s+|our\s+|a\s+)?(?:\w+\s+)?}, $others, '\b', $end,
            q{|^(?:open|creat|rais|fil|submit|updat|edit|clos|reopen|approv|mark|undraft|convert|request|assign|set|mov|label|mak|squash|finish)(?:e|ing|ting)?\s+(?:(?!(?:of|for|from|in|about|with|to|on)\b)[\w'-]+\s+){0,4}?},
            q{(?:(?:PRs?|MRs?|issues?|tickets?)(?:\s+(?:descriptions?|titles?|body|labels?|status|comments?))?|(?:code )?reviews?|threads?|gist)\b}, $end,
            q{|^tag(?:ging)?\s+(?:v?\d|(?:the|it|this|a|HEAD|main|release|version|commit)\b)}),
        deletes => $re->(
            q{(?:^|[,;:(]\s*|\b(?:and|then|also|please)\s+)(?:delet|remov|drop|prun|clean)(?:e|es|s|ing|ping)?(?:\s+up)?\s+(?:[\w'#/.-]+\s+){0,5}?},
            (map { "(?<!\\b$_ )" } qw(else dead if unreachable switch case code html script style meta closing opening xml img link template)),
            q{(?:(?:branch(?:es)?|tags)\b(?!\s+(?:names?|labels?|columns?|fields?|checks?|coverage|filters?|conditions?|inputs?|parsers?)\b)|(?:prod(?:uction)?|remote|accounts?|buckets?)\b|tag\b(?:}, $end, q{|(?=\s+\S*[/.]))|(?<=\s)origin/\S)}),
        tool_act => $re->(q{(?:^|[,;:(]\s*|\s--?\s|[\x{2014}\x{2013}]\s*|\b(?:run|rerun|and|then|or|with|use|using|by|via|execute)\s+)(?:git\s+(?:-C\s+\S+\s+)?(?:branch\s+(?:-[dD]\b|--delete\b)|tag\s+(?:-d\b|--delete\b))|(?:gh|glab)\s+(?!}, $gh_read, q{\b)[a-z]|(?:terraform|tofu|pulumi|kubectl|helm|aws|gcloud|az|heroku|vercel|flyctl|netlify|ansible(?:-playbook)?|ssh|scp|rsync)\s+(?!(?:\S+\s+)?(?:get|list|describe|logs|status|show|diff|plan|version|template|validate|fmt|whoami|ls|help|--help|--version)\b)\S|curl\b[^;]*\s(?:-X\s*(?!GET\b)\w|-[dFT]\b|--(?:data|request|json|form|upload-file)\b))}),
        done_act => $re->(q{\bdone (?=(?:when|once)\b)[^;]*?\b(?:when|once|is|are|be|been|gets?|and|has|have)\s+(?:(?!not\b)[\w-]+\s+)?}, $done, '\b'),
        get_done => $re->(q{^(?:get|have|make sure|ensure)\b.*\b}, $done, q{\b|^mak(?:e|ing)\b.*\b}, $done, q{$|^mak(?:e|ing)\b.*\b(?:repo|repository|project|package|site|page|bucket|link|artifact|docs?) public\b|^make\s+}, $act, '\b'),
        no_say => $re->(q{\b(?:no|not|without)\s+(?:\w+\s+){0,2}?}, $say, q{(?:\s+(?:is\s+)?(?:needed|required))?\b}),
        act => $re->("(?<![\\w-])(?:$act|$prod)", q{(?![\w-])}),
        act_first => $re->('^', $act, q{(?![\w-])}),
        act_made => $re->("(?<![\\w-])(?:$act\\b$end|$prod\\b)"),
        # lane.ts NO_ACT: what names an act and is none, cut one after another
        no_act => [
            [$re->(q{\bdone (?:when|once)\b[^;]*}), ' '],
            [qr/$JS_SPACE\/$JS_SPACE/, ' ; '],
            [$re->('\b(', $act, ')/(?=', $act, '\b)'), undef],
            [$re->(q{(?<![\w./@~-])[\w@~.-]*(?:[/_]|\.(?=[a-z]))[\w./@~-]*}), 'x'],
            [$re->(q{(?<!\S)--?[a-z][\w-]*}), 'x'],
            [$re->(q{\bpost-(?:process\w*|mortems?)\b}), 'sort x'],
            [$re->(q{\b(?:(?:pre|post|un|non|self|cross)-\w|(?:}, $act, q{|post)-\w)[\w-]*}), 'x'],
            [$re->(q{\b(?:merge (?:sorts?|conflicts?|base|commits?|queue|strategy|logic|algorithm|functions?|helpers?|order|keys?)|releases? (?:notes?|dates?|names?|schedule|checklist|logs?|history|branch(?:es)?)|},
                q{push (?:notifications?|events?|handlers?|buttons?|subscriptions?)|deploy(?:ment)? (?:keys?|logs?|checklist|history)|publish dates?|post (?:body|titles?|types?|templates?|processing|mortem|meta))\b}), 'sort x'],
            [$re->(q{\bmerg(?:e|es|ing) (?:(?:the|these|those|their|its|all|both|two|three|duplicate|my) )*(?:[\w-]+ )?(?:files?|lists?|tables?|notes|results?|sections?|paragraphs?|cells?|rows?|columns?|entries|data|dicts?|maps?|configs?|settings|cases|findings|reports?|outputs?|lines|functions?|class(?:es)?|helpers?|tests)\b(?!\s+(?:in)?to\s+(?:the\s+)?(?:main|master|develop|trunk|staging)\b)}, $end), 'sort x'],
            [$re->(q{\breleas(?:e|es|ing) (?:(?:the|a|an|its|all|any|held) )*(?:[\w-]+ )?(?:locks?|memory|resources?|handles?|connections?|buffers?|mutex(?:es)?|semaphores?|slots?|seats?|ports?)\b}), 'sort x'],
            [$re->(q{\bpush(?:es|ing)? [^,;:()]{0,80}?\b(?:to|onto) (?:(?:the|a|an|its) )?(?:\w+ )?(?:stack|queue|list|array|heap|buffer)\b}), 'sort x'],
            [$re->(q{(?:\b(?:not|no|never|nor|without|avoid|skip|instead of|rather than|cannot)|n't)\s+(?:(?:the|a|an|any|yet|ever|to|be|do|it|doing)\s+){0,3}(?:}, $act, '|', $done, ')\b(?:(?:\s*,\s*', $act, q{)*\s*,?\s*(?:or|nor)\s+}, $act, '\b)?'), 'x'],
            [$re->('\b(', $act, ')\s+(?:and|or)\s+', $act, '\b'), undef, ''],
            [$re->(q{\b(?:before|after|once|when|if|upon|following|since|until)\s+(?:(?:the|a|an|this|that|it|its|they|any|each|last|first|next|final|PR|MR|branch|tag|commit|is|are|was|were|has|have|been|be|being)\s+){0,4}(?:}, $act, '|', $done, ')\b'), 'x'],
            [$re->('\b', $act, q{ (?:fail(?:s|ed|ures?)?|hangs|errors?|broke)\b}), 'x'],
        ],
        clause => $re->(q{[,;:()\[\]|+]|\s--?\s|[\x{2014}\x{2013}\x{2192}]|&{1,2}|[.!?](?=\s|$)|\b(?:and|or|then|but|plus|also|finally|so)\b}),
        lead_in => $re->(q{^(?:(?:please|just|only|again|first|last|later|now|next|still|otherwise|to|we|I|you|let's|will|must|should|can|may|have to|need to|needs to|want to|going to|try to|remember to|\d+\.?)\s+)+}),
        goes_on => $re->(q{^(?:the|a|an|its|their|our|this|that|these|those|for|in|of|on|from|with|by|at|as|which|where|what|how|why|whether|per|via|using|into|x|see)\b}),
        after => $re->('(?<!\bdone )', $not, q{\b(?:after|once|when|upon|following|as soon as|depend(?:s|ing)? on|blocked (?:by|on)|build(?:s|ing)? on|based on|needs|requires)\s+([^,;()\x{2014}\x{2013}]+)}),
        stop => { map { $_ => 1 } qw(the and for from into with that this these those its are was been has have had will when after once before until user owner ask asks wait waits waiting
            blocked need needs approval answer question step steps then first last next all any new one two not none yet done todo only also still out off) },
    };
    return $S;
}

# A step's words: no number, no marks (each a `;`), no emphasis or code marks, plain spaces and quotes.
sub _plain_step {
    my ($t) = @_;
    $t =~ s/$WAITS_RE/ ; /g;
    $t =~ s/$MARK_RE/ ; /g;
    $t =~ s/[`*]/ /g;
    $t =~ s/\x{2019}/'/g;
    $t =~ s/$JS_SPACE/ /g;
    $t =~ s/ {2,}/ /g;
    $t =~ s/^ ?(?:[0-9]+\. )? ?//;
    return $t;
}

# The step's own words act on others (lane.ts `actsOnOthers`; $x: _plain_step); a longer step than
# $STEP_READ_MAX is not read word by word and counts as one that does, and so does a step code cannot
# read as local work (lane.ts `KNOWN_RE`). %o: gate, the text is a Gate line; command, the step opens
# with a command in backticks.
my $STEP_READ_MAX = 2000;
sub _acts_on_others {
    my ($x, %o) = @_;
    return 1 if length($x) > $STEP_READ_MAX;
    my $r = _step_words();
    $x =~ s/\bmerge (request)/MR$1/giaa;
    $x =~ s/\bpull (request)/PR$1/giaa;
    $x =~ s/\b([MP]R)request(s?)\b/$1$2/giaa;
    return 1 if $x =~ $r->{tool_act} || $x =~ $r->{deletes} || $x =~ $r->{done_act};
    while ($x =~ /$r->{run_path}/g) {
        (my $path = $1) =~ s/[.:-]+\z//;
        return 1 if $path =~ m{[/._:-]\w}aa && $path !~ m{test|spec|note|check|dry|log|doc|conf|key|button|process|\.(?:md|ya?ml|json|txt|toml|html|css|ts|env)\z}iaa
            && $path !~ m{(?:^|/)merge(?!(?:\.\w+)?\z)}iaa;
    }
    my $known = $o{gate} || $o{command} || $x =~ $r->{part} ? 1 : 0;
    (my $said = $x) =~ s/"[^"]*"|\x{201C}[^\x{201D}]*\x{201D}|\x{AB}[^\x{BB}]*\x{BB}//g;
    return 1 if !$o{gate} && $said =~ /[\x{370}-\x{1FFF}\x{2C00}-\x{2DFF}\x{3040}-\x{D7FF}\x{F900}-\x{FAFF}]/;
    $x =~ s/^((?:(?!\b(?:and|then|or)\b)[^,;:()"])*)"[^"]*"/$1x/iaa if $x =~ $r->{local};
    for my $n (@{ $r->{no_act} }) {
        my ($re, $to, $pair) = @$n;
        if (defined $to) { $x =~ s/$re/$to/g } elsif (defined $pair) { $x =~ s/$re/$1/g } else { $x =~ s/$re/$1 and /g }
    }
    my $opens = sub { my ($c) = @_; return $c =~ $r->{local} || $c =~ $r->{make} || $c =~ $r->{run} || $c =~ $r->{known} };
    if (!$o{gate}) {
        for my $c ($x =~ /\bthen\b,? *([^,;:()]+)/giaa) {
            $c = _trim($c);
            $c =~ s/$r->{lead_in}//;
            return 1 if $c =~ $r->{goes_on} ? $c =~ $r->{act} : !$opens->($c);
        }
    }
    my $lead = '';
    for my $part (split /$r->{clause}/, $x) {
        my $c = _trim($part);
        $c =~ s/$r->{lead_in}//;
        next if $c eq '';
        $lead = $c unless $c =~ $r->{goes_on};
        $known ||= $opens->($c);
        if ($c =~ $r->{posts} || ($c =~ /^(?:ask|tell|inform|remind)(?:s|ing)?\b/iaa && $c !~ /^(?:tell|inform|remind)(?:s|ing)?\s+(?:the\s+)?user\b/iaa)) {
            my ($task) = $c =~ /\bto\s+(.*)$/iaa;
            return 1 if $c !~ $r->{to_agent} || $c =~ $r->{elsewhere_to} || ($task // '') =~ $r->{posts};
            $known = 1;
        }
        return 1 if $c =~ $r->{get_done} || $c =~ $r->{act_first};
        next unless $c =~ $r->{act};
        return 1 if $lead =~ $r->{local_cmd} && $c =~ /\b(?:on|onto|to|against)\s+(?:the\s+)?(?:live|prod(?:uction)?)\b/iaa;
        if ($lead =~ $r->{local}) {
            (my $not = $c) =~ s/\b(?:push|merg|deploy|releas|publish|promot)ing\b[^,;:()]{0,40}?\b(?:on|onto|to|against)\s+(?:the\s+)?(?:live|prod(?:uction)?)\b/x/giaa;
            return 1 if $lead !~ $r->{for} && ($not =~ $r->{on_prod} || ($c =~ $r->{to_act} && $c !~ $r->{about})) }
        elsif ($lead =~ $r->{make}) { return 1 if $c =~ $r->{act_made} }
        elsif ($lead !~ $r->{run} || $c !~ $r->{tests}) { return 1 }
    }
    return $known ? 0 : 1;
}

# The step needs the person whatever its wait mark says (lane.ts `needsPerson`). $rows: the U-n the
# summary lists as approvals not used up or superseded (_approval_rows), which a step can name.
sub _needs_person {
    my ($item, $rows) = @_;
    my $t = _plain_step($item);
    return 1 if length($t) > $STEP_READ_MAX || _awaits_answer($t);
    return 0 if _covered($t, $rows);
    my $w = _step_words();
    my $needs = $t;
    $needs =~ s/^[\w-]+ (?:whether|which|who|what)\b[^,;:()]*/ /iaa if $t =~ $w->{local};
    $needs =~ s/$w->{no_need}/ /g;
    return _acts_on_others($t, command => $item =~ /^$JS_SPACE*(?:[0-9]+\.$JS_SPACE+)?[*_]*`/ ? 1 : 0) || $needs =~ _step_words()->{say_needed} ? 1 : 0;
}

sub _awaits_answer {
    my ($t) = @_;
    my $w = _step_words();
    (my $needs = $t) =~ s/$w->{no_need}/ /g;
    return 1 if $needs =~ $w->{say_by} || $t =~ $w->{person_says};
    return $t =~ $w->{yes} && substr($t, 0, $-[0]) !~ $w->{fact} ? 1 : 0;
}

# lane.ts `covered`: the text names a recorded approval (`under U-2`), and each one it names is in $rows.
sub _covered {
    my ($t, $rows) = @_;
    my @under = map { uc } $t =~ /\bunder (U-\d+)\b/giaa;
    return @under && !(grep { !$rows || !$rows->{$_} } @under) ? 1 : 0;
}

# lane.ts `approvalRows`: the U-n of the Approvals section that are standing, or checked and not used yet.
sub _approval_rows {
    my ($t) = @_;
    my %out;
    my (undef, @l) = _section($t, 'approvals');
    for my $l (@l) {
        my ($id) = $l =~ /^(?:$JS_SPACE|[*-])*(U-\d+):?$JS_SPACE+approval\b/iaa or next;
        (my $says = $l) =~ s/"[^"]*"|\x{201C}[^\x{201D}]*\x{201D}/ /g;
        $says =~ s/\bnot (?:yet )?used\b/ /giaa;
        my $over = $says =~ /\b(?:superseded|context only|not valid|re-?ask|revoked|withdrawn)\b/iaa;
        if (!$over && ($says =~ /(?<!\bnot )\bstanding\b/iaa || ($says =~ /(?<!\bnot )\bchecked\b/iaa && $says !~ /\bused\b/iaa))) { $out{ uc $id } = 1 }
        else { delete $out{ uc $id } }
    }
    return \%out;
}

# lane.ts `stepNumbers`: the steps a text names by number (`steps 2 and 3`, `items 2-4`), as {n => 1}.
sub _step_numbers {
    my ($t) = @_;
    my %out;
    while ($t =~ /\b(?:steps?|items?|points?)$JS_SPACE+(\d+(?:$JS_SPACE*(?:,|and|or|&|\/|-|\x{2013}|to)$JS_SPACE*\d+)*)/giaa) {
        my $l = $1;
        while ($l =~ /(\d+)(?:$JS_SPACE*(?:-|\x{2013}|to)$JS_SPACE*(\d+))?/giaa) {
            my ($from, $to) = ($1 + 0, ($2 // $1) + 0);
            $to = $from + 50 if $to > $from + 50;
            $out{$_} = 1 for $from .. ($to < $from ? $from : $to);
        }
    }
    return \%out;
}
sub _number_of { return $_[0] =~ /^([0-9]+)\./ ? $1 + 0 : 0 }

# lane.ts `gateOf`: the Gate line clause by clause: {open, steps => {n => 1}, rest}.
sub _gate_of {
    my ($g, $rows) = @_;
    (my $x = $g) =~ s/[()]/;/g;
    my @holding = grep { $_ ne '' && !_opens_gate($_, $rows) } map { _trim($_) } split /;|\.$JS_SPACE|,(?!$JS_SPACE*\d)/aa, $x;
    my @steps = map { (my $p = $_) =~ s/\b(?:until|once|after|before|unless|when)\b.*\z//iaa; _step_numbers($p) } @holding;
    return { open => ($g ne '' && !@holding ? 1 : 0), steps => { map { %$_ } @steps }, rest => (grep { !%$_ } @steps) ? 1 : 0 };
}

sub _opens_gate {
    my ($p, $rows) = @_;
    return 0 if $p =~ $GATED_RE || $p =~ /\b(?:until|unless|except|but|once)\b/iaa;
    return 1 if $p =~ /^`?none\b|\bno gate\b|\b(?:not|never|no longer) gated\b|\bungated\b/iaa;
    my $w = _step_words();
    return 1 if _covered($p, $rows);
    (my $rest = $p) =~ s/$w->{no_need}//g;
    return $rest ne $p && $rest !~ $w->{say} ? 1 : 0;
}

# lane.ts `stems`, `common` (_shares: how many words) and `headOf`: whether two texts name one thing, and what a step does.
sub _stems {
    my ($t) = @_;
    my $stop = _step_words()->{stop};
    my %out;
    for my $w (lc($t) =~ m{[a-z0-9][a-z0-9_./-]*[a-z0-9]}g) {
        next if length $w < 3 || $stop->{$w};
        if ($w =~ /\A[a-z]+\z/) { $w =~ s/(?:ments?|ing|ed|es|s|e)\z//; $w = substr($w, 0, 5) }
        $out{$w} = 1;
    }
    return \%out;
}

sub _shares {
    my ($x, $y) = (_stems($_[0]), _stems($_[1]));
    return scalar grep { $x->{$_} } keys %$y;
}

sub _head_of {
    my $t = _plain_step($_[0]);
    $t =~ s/^(?:gated:? )?ask (?:the )?user:? //iaa;
    ($t) = $t =~ /^([^,;:()\x{2014}\x{2013}]*)/;
    $t =~ s/\b(?:after|once|when|before|until)\b.*\z//iaa;
    return $t;
}

# lane.ts `comesAfterHeld`: the step's own words put it after a held step. $held: [0|1, ...];
# $asked->(Q-n): the summary does not call it answered.
sub _comes_after_held {
    my ($list, $at, $held, $asked) = @_;
    my $t = substr(_plain_step($list->[$at]), 0, $STEP_READ_MAX);
    my $prev = $at > 0 && $held->[$at - 1];
    return 1 if $prev && $t =~ /^then\b|\bafterwards?\b/iaa;
    my $after = _step_words()->{after};
    for my $ref ($t =~ /$after/g) {
        my $steps = _step_numbers($ref);
        if (%$steps) {
            return 1 if grep { $held->[$_] && $steps->{ _number_of($list->[$_]) } } 0 .. $#$list;
            next;
        }
        return 1 if grep { $asked->(uc $_) } $ref =~ /\b(Q-\d+)\b/giaa;
        return 1 if $prev && $ref =~ /^(?:that|this|it|both|these|those|the above)\b/iaa;
        my $says = $ref =~ /\b(?:answers?|answered|repl(?:y|ies)|decisions?|decides)\b/iaa;
        for my $i (0 .. $#$list) {
            next if $i == $at || !$held->[$i];
            return 1 if _shares($ref, _head_of($list->[$i])) || ($says && $list->[$i] =~ /\bask\b/iaa);
        }
    }
    return 0;
}

# lane.ts `gateElsewhere`: the Gate line is another step's.
sub _gate_elsewhere {
    my ($g, $step) = @_;
    (my $says = $g) =~ s/@{[_step_words()->{no_say}]}/ /g;
    return $g !~ $GATED_RE && $g =~ /\bQ-\d+\b/iaa && $says !~ /\bapprov|\bconfirm|\ballow/iaa
        && $says !~ _step_words()->{say} && !_acts_on_others(_plain_step($g), gate => 1) && !_shares($g, _head_of($step)) ? 1 : 0;
}

# lane.ts `statusHolds`: the note of `Status: hard-blocked (...)` names this step as what is blocked.
sub _status_holds {
    my ($note, $item) = @_;
    my @parts = split /[;,()]/, $note;
    my @waits = grep { /\b(?:wait|block|ask|need|approv|user|owner|answer|decision|choice|pending|gate)/iaa } @parts;
    for my $p (@waits ? @waits : @parts) {
        return 1 if _step_numbers($p)->{ _number_of($item) } || _shares($p, _head_of($item));
    }
    return 0;
}

sub _trim { my ($s) = @_; $s =~ s/\A\s+|\s+\z//g; return $s }

# (found, lines): the body of the first `## <heading>` section, its heading's inline text first.
sub _section {
    my ($t, $heading) = @_;
    my @lines = split /\n/, $t, -1;
    my $at;
    for my $i (0 .. $#lines) {
        if (lc(_trim($lines[$i])) =~ /\A\Q## $heading\E/) { $at = $i; last }
    }
    return (0) unless defined $at;
    my @out;
    my $head = $lines[$at];
    my $c = index($head, ':');
    push @out, _trim(substr($head, $c + 1)) if $c >= 0 && _trim(substr($head, $c + 1)) ne '';
    for my $l (@lines[$at + 1 .. $#lines]) {
        last if $l =~ /\A#{1,2} / || index($l, '⟪/') == 0 || index($l, '</summary>') == 0;
        push @out, $l;
    }
    return (1, @out);
}

# The item's step mark (lane.ts `stepMark`); a mark inside brackets is a note's and never counts.
# Of the marks outside brackets: the last `·` mark, as on 0.1.4; else the others, `todo` if any is.
# A wait mark after it is hidden.
sub _step_mark {
    my ($item) = @_;
    (my $t = $item) =~ s/$WAITS_RE//g;
    my ($dot, $other);
    while ($t =~ /$MARK_RE/g) {
        my ($sep, $mark, $at) = ($1, lc $2, $-[0]);
        next if _depth_at($t, $at) > 0;
        if ($sep eq '·') { $dot = $mark; next }
        next if defined $other && $other eq 'todo';
        $other = $mark;
    }
    return $dot // $other;
}

# How many brackets are open before offset $at (a `)` with none open counts none; lane.ts `depthAt`).
sub _depth_at {
    my ($text, $at) = @_;
    my $depth = 0;
    for my $c (split //, substr($text, 0, $at)) {
        if ($c eq '(') { $depth++ }
        elsif ($c eq ')' && $depth > 0) { $depth-- }
    }
    return $depth;
}

# The step mark; with none, an item with a wait mark is to do (lane.ts `lastMark`).
sub _last_mark {
    my ($item) = @_;
    return _step_mark($item) // ($item =~ $WAITS_RE ? 'todo' : undef);
}

# The items of a Next steps section, split as lane.ts `items` splits them.
sub _items {
    my @out;
    for my $raw (@_) {
        my $line = _trim($raw);
        next unless $line =~ /\A(\d+)\.\s/;
        my $next = $1 + 1;
        my $start = 0;
        while ($line =~ /\s(\d+)\.\s/g) {
            my ($n, $at) = ($1, $-[0]);
            next unless $n == $next;
            my $cur = substr($line, $start, $at - $start);
            next unless defined _step_mark($cur) || $cur =~ /$WAITS_RE$JS_SPACE*[;,.)]?$JS_SPACE*\z/;
            push @out, _trim($cur);
            $start = $at + 1;
            $next++;
        }
        push @out, _trim(substr($line, $start));
    }
    return grep { /\A\d+\.\s/ } @out;
}

# _read_lane(summary text) -> the lane facts and `starts` (lane.ts `readLane`, which says the rules):
# status (undef with no Status line), todo, done, unmarked, free, on_job, on_user, elsewhere, listed,
# step1 (none|proposed|set|missing), gate (none|job|set|missing), unstable. `starts` (work an
# automatic continue may begin although a question is open) only with $want_starts.
sub _read_lane {
    my ($t, $want_starts) = @_;
    my (undef, @resume) = _section($t, 'resume here');
    my $where = join("\n", @resume);
    $where = $t if $where eq '';
    my ($w) = $where =~ /^\s*Status:\s*([a-z][a-z-]*)/m;
    my ($s1) = $where =~ /^\s*Step 1:[ \t]*(.*)$/m;
    my $step = defined $s1 ? _trim($s1) : '';
    my $step1 = $step eq '' ? 'missing' : $step =~ /\A`?none\b/i ? 'none' : $step =~ /\|\s*proposed\s*\z/ ? 'proposed' : 'set';
    my ($g) = $where =~ /^\s*Gate:[ \t]*([^·\n]*)/m;
    $g = defined $g ? _trim($g) : '';
    (my $own = $step) =~ s/\s+—\s+for\s+".*\z//;
    my ($listed, @next) = _section($t, 'next steps');
    my @list = _items(@next);
    my @marks = map { _last_mark($_) // '' } @list;
    my $rows = _approval_rows($t);
    my $gates = _gate_of($g, $rows);
    my $ungated = $g =~ /\A`?none\b/i || $gates->{open} ? 1 : 0;
    my ($note) = $where =~ /^\s*Status:\s*hard-blocked\b([^·\n]*)/m;
    my $blocked = sub { return $gates->{steps}{ _number_of($_[0]) } || (defined $note && _status_holds($note, $_[0])) };
    my (undef, @questions) = _section($t, 'open questions');
    my $asked = sub { my ($q) = @_; return !grep { /\b\Q$q\E\b/iaa && /\banswered\b/iaa } @questions };
    # Step 1 is the first Next steps item not done; what holds one of the two holds both.
    my ($at1) = grep { $marks[$_] ne 'done' } 0 .. $#list;
    $at1 = -1 unless defined $at1;
    my $first = $at1 < 0 ? '' : $list[$at1];
    my $near = _shares($own, _head_of($first));
    my $apart = $at1 >= 0 && grep { $_ != $at1 && $marks[$_] eq 'todo' && _shares($own, _head_of($list[$_])) > $near } 0 .. $#list;
    my $own_needs = $step1 ne 'none' && $step1 ne 'missing' && _needs_person($own, $rows);
    my $w1 = $at1 >= 0 && $marks[$at1] eq 'todo' ? _waits_of($first, $rows) : undef;
    my $mark1 = $w1;
    if (defined $w1 && ($own =~ $GATED_RE || (_waits_of($own, $rows) // '') eq 'user'
        || ($w1 eq 'none' && ($blocked->($first) || (!$apart
            && ((!$ungated && $gates->{rest} && (defined $note || !_gate_elsewhere($g, "$own ; $first"))) || $own_needs)))))) { $mark1 = 'user' }
    my $hold1 = !defined $mark1 ? _hold_of($own, $rows) : $mark1 eq 'none' ? undef : $mark1;
    my $held1 = $ungated ? $hold1 : 'user';
    my $gate = $g eq '' ? 'missing' : !defined $held1 ? 'none' : $held1 eq 'job' ? 'job' : 'set';
    my @none = map { (_waits_of($_, $rows) // '') eq 'none' ? 1 : 0 } @list;
    my @holds = map {
        $marks[$_] ne 'todo' ? undef : $_ == $at1 && ($mark1 // '') eq 'user' ? 'user'
            : _hold_of($list[$_], $rows) // ($none[$_] && $blocked->($list[$_]) ? 'user' : undef)
    } 0 .. $#list;
    my $gated1 = sub { my ($i) = @_; return $i == $at1 && $marks[$i] eq 'todo' && !$none[$i] && ($gate eq 'set' || $gate eq 'job') };
    my $spread = sub {
        my ($also, $reads) = @_;
        my @held = map { $marks[$_] eq 'todo' && (defined $holds[$_] || $also->($_)) ? 1 : 0 } 0 .. $#list;
        for (my $more = 1; $more;) {
            $more = 0;
            for my $i (0 .. $#list) {
                $held[$i] = $more = 1 if !$held[$i] && $marks[$i] eq 'todo' && $reads->($i) && _comes_after_held(\@list, $i, \@held, $asked);
            }
        }
        return \@held;
    };
    my $can = sub { my ($no, $i) = @_; return $marks[$i] eq 'todo' && !$no->[$i] && ($none[$i] || !grep { $_ } @$no[0 .. $i - 1]) };
    my $held = $spread->($gated1, sub { $none[ $_[0] ] });
    my $n = sub { my ($m) = @_; return scalar grep { $_ eq $m } @marks };
    my %f = (status => $w, todo => $n->('todo'), done => $n->('done'), unmarked => $n->(''),
             free => (scalar grep { $can->($held, $_) || ($gated1->($_) && !defined $holds[$_]) } 0 .. $#list),
             on_job => (scalar grep { ($_ // '') eq 'job' } @holds), on_user => (scalar grep { ($_ // '') eq 'user' } @holds),
             elsewhere => (join("\n", @next) =~ /\bsee handoff\b/i ? 1 : 0), listed => $listed ? 1 : 0, step1 => $step1, gate => $gate,
             unstable => ($where =~ /(?:^|· )Acuity: unstable\b/m || $where =~ /checkpoint: MID-STEP\b/ ? 1 : 0));
    if ($want_starts) {
        my $strict = $spread->(sub { my ($i) = @_; return ($gated1->($i) && ($gates->{rest} || $gate eq 'job')) || $blocked->($list[$i]) || _needs_person($list[$i], $rows) || ($i == $at1 && !$apart && $own_needs) }, sub { 1 });
        $f{starts} = (grep { $can->($strict, $_) } 0 .. $#list)
            || ($step1 eq 'set' && $gate eq 'none' && !$own_needs && ($at1 < 0 || !$strict->[$at1])) ? 1 : 0;
    }
    return \%f;
}

# lane_left(summary text, nonok => 0|1, driver => 0|1) -> {finished, free, user}, each 0 or 1: what a
# summary leaves to an automatic continue, as lane.ts `laneLeft` says (`user`: its `onUser`).
# nonok: the summary is not in the handoff form; driver: the measure names an Active driver.
sub lane_left {
    my ($body, %m) = @_;
    my $t = $body // '';
    utf8::decode($t) unless utf8::is_utf8($t);
    my $f = _read_lane($t, 1);
    my $w = $f->{status} // '';
    # lane.ts `laneOf`, with nothing running and no turn under way
    my $told = $w eq 'finished' && $f->{elsewhere};
    my $done = $w eq 'finished'
        ? $f->{todo} == 0 && $f->{unmarked} == 0 && ($f->{step1} eq 'none' || $f->{step1} eq 'proposed') && ($told || $f->{listed})
        : $w ne 'hard-blocked' && $w ne 'soft-blocked'
            && $f->{done} > 0 && $f->{todo} == 0 && $f->{unmarked} == 0 && !$f->{elsewhere} && $f->{step1} eq 'none';
    my $ok = $m{nonok} ? 0 : 1;
    return {
        finished => ($ok && !$f->{unstable} && !$m{driver} && $done ? 1 : 0),
        free => ($ok && $f->{starts} ? 1 : 0),
        user => ($ok && $f->{on_user} > 0 ? 1 : 0),
    };
}

sub copy_status {
    my ($body) = @_;
    my $t = $body // '';
    utf8::decode($t) unless utf8::is_utf8($t);
    my $f = _read_lane($t);
    my $w = $f->{status} // return 'in-progress';
    if ($w eq 'finished' || $w eq 'done') {
        return 'in-progress' unless $f->{listed} && $f->{todo} == 0 && $f->{unmarked} == 0 && !$f->{elsewhere};
        return $f->{step1} eq 'none' || $f->{step1} eq 'proposed' ? 'completed' : 'in-progress';
    }
    if ($w =~ /\A(?:hard-blocked|soft-blocked|blocked|waiting-owner|waiting-job)\z/) {
        return 'in-progress' if $f->{free} > 0 || ($f->{step1} eq 'set' && $f->{gate} eq 'none');
        return 'blocked';
    }
    return 'in-progress';
}

sub _seq {
    my ($dir, $sid8, $actor_tag) = @_;
    my $n = 0;
    for my $f (util::list_dir($dir)) {
        $n++ if $f =~ /^\d{4}-\d\d-\d\d_\d\d-\d\d-\d\d_\Q$sid8\E\Q$actor_tag\E_c\d+-/;
    }
    return $n + 1;
}

# session_copies(sid, actor) -> [{path, date, epoch}] across <root>/*/*/compact/ of every read root
# (the legacy root too, so a session that spans the upgrade keeps its previous copy)
sub session_copies {
    my ($sid, $actor, $extra_bucket) = @_;
    my $sid8 = substr($sid, 0, 8);
    my %b;
    for my $root (rc::read_roots()) {
        for my $repo (util::list_dir($root)) {
            next if $repo =~ /^\./;
            for my $top (util::list_dir("$root/$repo")) {
                next if $top =~ /^\./;
                $b{"$root/$repo/$top"} = 1 if -d "$root/$repo/$top/compact";
            }
        }
    }
    $b{$extra_bucket} = 1 if defined $extra_bucket && -d "$extra_bucket/compact";
    my @out;
    for my $bk (sort keys %b) {
        my $dir = $actor eq 'main' ? "$bk/compact" : "$bk/compact/subagents";
        for my $f (util::list_dir($dir)) {
            next unless $f =~ /^\d{4}-\d\d-\d\d_\d\d-\d\d-\d\d_\Q$sid8\E(?:-a[0-9A-Za-z]+)?_c\d+-[0-9a-z-]+\.md$/;
            my $raw = util::read_file("$dir/$f", 8192) // next;
            my ($fm) = frontmatter::read($raw . ($raw =~ /\n---\n/ ? '' : "\n---\n"));
            next unless $fm && ($fm->{session_id} // '') eq $sid;
            next if $actor eq 'main' && ($fm->{actor} // '') ne 'main';
            push @out, { path => "$dir/$f", date => $fm->{date}, epoch => util::parse_iso($fm->{date} // '') // 0, fm => $fm };
        }
    }
    return [sort { $a->{epoch} <=> $b->{epoch} || $a->{path} cmp $b->{path} } @out];
}

# session_handoffs(sid, extra bucket) -> [{path, date, epoch, fm}], oldest first: the session's own
# published handoffs (`kind: handoff`, its session_id, neither an imported copy nor a repository
# export) at the top of every bucket of every read root, by file name (`<stamp>_<sid8>_<slug>.md`)
# and then frontmatter, as session_copies finds its copies.
sub session_handoffs {
    my ($sid, $extra_bucket) = @_;
    my $sid8 = substr($sid, 0, 8);
    my %b;
    for my $root (rc::read_roots()) {
        for my $repo (util::list_dir($root)) {
            next if $repo =~ /^\./ || !-d "$root/$repo";
            for my $top (util::list_dir("$root/$repo")) {
                $b{"$root/$repo/$top"} = 1 if $top !~ /^\./ && -d "$root/$repo/$top";
            }
        }
    }
    $b{$extra_bucket} = 1 if defined $extra_bucket && -d $extra_bucket;
    my @out;
    for my $bk (sort keys %b) {
        for my $f (util::list_dir($bk)) {
            next unless $f =~ /^\d{4}-\d\d-\d\d_\d\d-\d\d-\d\d_\Q$sid8\E_[^\/]+\.md$/ && -f "$bk/$f";
            my $raw = util::read_file("$bk/$f", 8192) // next;
            my ($fm) = frontmatter::read($raw . ($raw =~ /\n---\n/ ? '' : "\n---\n"));
            next unless $fm && ($fm->{kind} // '') eq 'handoff' && ($fm->{session_id} // '') eq $sid;
            next if (defined $fm->{imported_from} && $fm->{imported_from} ne '') || ($fm->{export} // '') eq 'repo';
            push @out, { path => "$bk/$f", date => $fm->{date}, epoch => util::parse_iso($fm->{date} // '') // 0, fm => $fm };
        }
    }
    return [sort { $a->{epoch} <=> $b->{epoch} || $a->{path} cmp $b->{path} } @out];
}

# The carry base of a main copy (0.1.5): the newest earlier main copy of the session whose own
# verdict was ok. An unshaped copy has no ledger sections, so the chain carries past it; a copy of
# this summary (its nonce or sha256) ends the search: nothing is carried then. Since the rulings
# work (design §10), the session's newest published handoff is the base when it is as new as that
# copy or newer: publish repairs a handoff's ledger to full, so a line the copy chain lost once is
# carried back from it.
sub ledger_base {
    my ($sid, $bucket, $nonce, $sha) = @_;
    my %ok = map { $_ => 1 } spec::list('ok_verdicts');
    my $copy;
    for my $c (reverse @{ session_copies($sid, 'main', $bucket) }) {
        my $fm = $c->{fm} || {};
        return undef if defined $nonce && ($fm->{nonce} // '') eq $nonce;
        my ($psha) = copy_sha($c->{path});
        return undef if defined $psha && defined $sha && $psha eq $sha;
        if (!defined $fm->{verdict} || $ok{ $fm->{verdict} }) { $copy = $c; last }
    }
    my $h = session_handoffs($sid, $bucket)->[-1];
    return $h->{path} if $h && (!$copy || $h->{epoch} >= $copy->{epoch});
    return $copy ? $copy->{path} : undef;
}

# _ledger(scope, verdict, carry base path, nonce, summary sha, body) -> undef (no carry base, not a
# main copy of a shaped summary, the base is this summary's) or {text, note, counts}:
# ledger::check of the body against the previous copy (0.1.5). A summary is already written,
# so nothing refuses: the copy gets the dropped lines, and the counts say what differed.
sub _ledger {
    my ($scope, $verdict, $prev, $nonce, $sha, $body) = @_;
    return undef unless $scope eq 'main' && defined $prev && defined $verdict && grep { $_ eq $verdict } spec::list('ok_verdicts');
    my ($psha, $pfm) = copy_sha($prev);
    return undef unless $pfm && %$pfm && !(defined $psha && $psha eq $sha) && !(defined $nonce && ($pfm->{nonce} // '') eq $nonce);
    my (undef, $pbody) = frontmatter::read(util::read_file($prev) // '');
    return undef unless defined $pbody;
    my %o = ledger_opts();
    my $r = eval { ledger::check($pbody, $body, %o) } or return undef;
    my %c = (carried => scalar @{ $r->{ids} }, changed => scalar @{ $r->{changed} }, reused => scalar @{ $r->{reused} });
    my $out = { counts => ((grep { $_ } values %c) ? \%c : undef) };
    if (@{ $r->{carry} }) {
        $out->{text} = ledger::carry($body, $r, %o, end_re => (eval { spec::re('sentinel_re') } || undef));
        $out->{note} = ledger::copy_note($r, $sha);
    }
    return $out;
}

# The spec literals lib/ledger.pm reads (as skills::core::ledger_opts does for publish), with the
# summary's none-form of User constraints.
sub ledger_opts {
    my @secs = spec::list('sections_main');
    my $ids = spec::has('section_ids') ? spec::get('section_ids') : {};
    my %lit = ref $ids eq 'HASH' ? reverse %$ids : ();
    my $user = $lit{'main:user-constraints'};
    my $nf = spec::has('none_forms_compaction') ? spec::get('none_forms_compaction') : {};
    my @none = map { my $f = $_; eval { qr/$f/ } || () } grep { defined && !ref } @{ (ref $nf eq 'HASH' && defined $user && ref $nf->{$user} eq 'ARRAY') ? $nf->{$user} : [] };
    my $tag = spec::has('carry') ? spec::get('carry') : {};
    my $tre = ref $tag eq 'HASH' && defined $tag->{tag_re} ? eval { my $x = $tag->{tag_re}; qr/$x/ } : undef;
    return (sections => \@secs, user => $user, approvals => $lit{'main:approvals'}, decisions => $lit{'main:decisions'},
            fold_re => (eval { spec::re('fold_line_re') } || undef), tag_re => $tre, none_res => \@none);
}

sub prev_copy {
    my ($sid, $bucket) = @_;
    my $c = session_copies($sid, 'main', $bucket);
    return @$c ? $c->[-1]{path} : undef;
}

# The writer of a copy the classic PostCompact hook saved, the plugin's main saver, or that
# reconcile saved later from its stash: `postcompact`. Copies before 0.1.3 call it
# `postcompact-fallback` (the same path), so readers take both; `mod` is the mod's after-step.
our $POSTCOMPACT = 'postcompact';
sub postcompact_writer { my ($w) = @_; return defined $w && !ref $w && ($w eq 'postcompact' || $w eq 'postcompact-fallback') ? 1 : 0 }

# save(%a) -> {exit, line1, line2, result, path, verdict, id6, sha256}
# a: sid text nonce writer scope agent tokens cwd transcript trigger dispatch
#    seat_state channel precomputed scan verdict_ctx late queue_lane evidence where
#    content_name (the summary repeats an earlier marker: saved under h<sha5> with no
#    nonce, F2-2)
sub save {
    my (%a) = @_;
    my $sid = $a{sid};
    my $s = $a{scan} || detect::scan($a{text});
    $s->{sha256} //= sha::hex256($s->{normalized});
    my $nonce = $a{content_name} ? undef : nonce::valid($a{nonce}) ? $a{nonce} : $s->{nonce};
    $nonce = undef unless nonce::valid($nonce);
    my $rec = $a{dispatch} // (defined $nonce ? dispatch::read(rc::watch(), $sid, $nonce) : undef);
    my $scope = $a{scope} // 'unknown';
    my %vc = %{ $a{verdict_ctx} || {} };
    $vc{scope} //= $scope;
    $vc{precomputed} //= $a{precomputed};
    my $verdict = $a{verdict} // detect::verdict($s, %vc);
    my $vline = detect::verdict_line($s, $verdict);
    my $id6 = id6($nonce, $s->{sha256});
    my %ret = (verdict => $verdict, id6 => $id6, sha256 => $s->{sha256}, line1 => $vline, nonce => $nonce);

    my $refuse = sub {
        my ($why) = @_;
        rc::emit('copy', [nonce => $nonce, id6 => $id6, result => "failed:$why", slot => undef, rel_path => undef, writer => $a{writer}]);
        return { %ret, exit => 3, result => "failed:$why", line2 => "REFUSED: $why" };
    };
    return $refuse->(rc::root_reason('handoff_root') // 'root-unsafe') unless rc::root_ok('handoff_root');
    return $refuse->('no-watch') unless defined rc::watch();

    my $where = $a{where} || git::where($a{cwd});
    my $bk = bucket::resolve($sid, $a{cwd}, undef, $where);
    my $dir = slot_dir($bk->{path}, $scope);
    my $sid8 = substr($sid, 0, 8);
    my $actor = $scope eq 'main' ? 'main' : $scope eq 'sub' ? ($a{agent} // 'sub-unknown') : 'unknown';
    my $actor_tag = ($scope eq 'sub' && defined $a{agent} && $a{agent} =~ /^[A-Za-z0-9]/) ? '-a' . substr($a{agent}, 0, 8) : '';

    # Secret scan of the summary before writing: a HARD hit -> redacted copy.
    my $body = $s->{normalized};
    my $redacted;
    my $hits = secrets::scan($body);
    if (secrets::has_hard($hits)) {
        my ($red, $rh) = secrets::redact($body, ['HARD']);
        my $n = 0;
        $n += $_->{count} for @$rh;
        $redacted = sprintf('%d (%s); sha256 %s', $n, secrets::rule_ids($rh), $s->{sha256});
        $body = $red;
    }
    $ret{secret_hits} = [map { $_->{rule} } @$hits];

    my $owner = { sid => $sid, actor => $actor };
    my $sid_dir = rc::sid_dir();
    my $prev = prev_copy($sid, $bk->{path});
    my $lin = sessions::lineage($sid) || {};
    my $c = rc::claude();
    my $tb = ref $a{tokens} eq 'ARRAY' ? $a{tokens}[0] : undef;
    my $ta = ref $a{tokens} eq 'ARRAY' ? $a{tokens}[1] : undef;
    my $out = eval {
        lock::with("$sid_dir/seq.lock", $owner, sub {
            my $cur = $id6;
            for my $try (1 .. 9) {
                my $existing = find($bk->{path}, $cur);
                last unless $existing;
                my ($esha, $efm) = copy_sha($existing);
                # Same id6 from another session or another nonce (6 hex of 8 can repeat)
                # is a true collision, never "already saved": suffix -2, -3, ...
                my $same = ($efm->{session_id} // '') eq $sid && ($efm->{nonce} // '') eq ($nonce // '');
                if ($same && defined $esha && $esha eq $s->{sha256}) {
                    return { kind => 'exists', path => $existing, match => 1, fm => $efm, sha => $esha };
                }
                if (!$same || $cur =~ /^h/) { $cur = $id6 . '-' . ($try + 1); next }
                return { kind => 'exists', path => $existing, match => 0, fm => $efm, sha => $esha };
            }
            my $seq = $scope eq 'unknown' ? undef : _seq($dir, $sid8, $actor_tag);
            # a late save (reconcile, from a stash) may come after a newer copy: no carry then
            my $lg = $a{late} || $scope ne 'main' ? undef
                   : _ledger($scope, $verdict, ledger_base($sid, $bk->{path}, $nonce, $s->{sha256}), $nonce, $s->{sha256}, $body);
            $body = $lg->{text} if $lg && defined $lg->{text};
            $ret{ledger} = $lg->{counts} if $lg && $lg->{counts};
            my $stamp = util::file_stamp(util::now());
            my $name = $scope eq 'unknown' ? "${stamp}_${sid8}_$cur.md" : "${stamp}_${sid8}${actor_tag}_c${seq}-$cur.md";
            my $path = "$dir/$name";
            my $fm = frontmatter::write([
                kind                => ($scope eq 'sub' ? 'subagent-summary' : 'compact-summary'),
                writer              => $a{writer},
                nonce               => $nonce,
                date                => util::iso(util::now()),
                session_id          => $sid,
                actor               => $actor,
                previous_session_id => $lin->{previous_session_id},
                lineage_reason      => $lin->{lineage_reason},
                transcript_path     => $a{transcript},
                claude_pid          => $c->{pid},
                cc_version          => rc::cc_version(),
                plugin_version      => ctx::version(),
                plugin_root         => ctx::root(),
                repository          => $bk->{repo},
                bucket              => $bk->{rel},
                bucket_source       => $bk->{source},
                worktree            => $where->{toplevel},
                branch              => $where->{branch},
                git_commit          => $where->{head},
                status              => copy_status($body),
                queue_lane          => $a{queue_lane},
                previous_handoff    => (defined $prev ? util::abbrev($prev) : undef),
                trigger             => $a{trigger} // ($rec ? $rec->{trigger} : undef),
                compaction_seq      => $seq,
                tokens_before       => $tb,
                tokens_after        => $ta,
                verdict             => $verdict,
                channel             => $a{channel} // ($rec ? $rec->{channel} : 'none'),
                seat_state          => $a{seat_state},
                evidence            => $a{evidence},
                redacted            => $redacted,
                ledger_carried      => ($lg && $lg->{note}),
                finished_by         => rc::finished_by(),
            ]);
            util::mkdir_p($dir);
            # the frontmatter is bytes; the body is joined as bytes too, so neither is encoded twice
            my $ok = util::write_excl($path, $fm . util::to_bytes($body =~ /\n\z/ ? $body : $body . "\n"), 0400);
            return { kind => 'race', path => $path } unless $ok;
            my $back = util::read_file($path);
            my ($pfm) = frontmatter::read($back);
            return { kind => 'failed', why => 'frontmatter-parse', path => $path } unless $pfm && ($pfm->{session_id} // '') eq $sid;
            return { kind => 'saved', path => $path, seq => $seq, id6 => $cur };
        });
    };
    if (!$out) {
        my $e = $@ // 'error';
        my $why = $e =~ /lock-timeout/ ? 'lock-timeout' : 'write-error';
        return $refuse->($why);
    }
    my $rel = substr($out->{path}, length(rc::root()) + 1);
    my $slot = $scope eq 'main' ? 'main' : $scope eq 'sub' ? 'subagents' : 'unattributed';
    if ($out->{kind} eq 'exists') {
        my $result = $out->{match} ? 'exists' : 'mismatch';
        # a difference that is only lines after the copy's own end: the copy is complete,
        # so the reply says so (sha-differs-trailer) and the rows carry `trailer` (no escalation)
        my $trailer = !$out->{match} && trailer_only(scan => $s, verdict => $verdict, sha => $out->{sha});
        my @tr = $trailer ? (trailer => jsonc::true()) : ();
        rc::emit('copy', [nonce => $nonce, id6 => $id6, result => $result, slot => $slot, rel_path => $rel, writer => $a{writer}, @tr]);
        my $pv = $out->{fm}{verdict};
        if (($a{writer} // '') eq 'mod' && postcompact_writer($out->{fm}{writer}) && defined $pv && $pv ne $verdict) {
            rc::emit('verdict_mismatch', [nonce => $nonce, postcompact => $pv, after_step => $verdict, @tr]);
        }
        return { %ret, exit => 0, result => $result, path => $out->{path}, rel => $rel, ($trailer ? (trailer => 1) : ()),
                 line2 => 'EXISTS: ' . util::abbrev($out->{path}) . ($out->{match} ? ' sha-match' : $trailer ? ' sha-differs-trailer' : ' sha-differs') };
    }
    return $refuse->($out->{why} // 'race') unless $out->{kind} eq 'saved';
    my $result = $a{late} ? 'late' : $scope eq 'unknown' ? 'unattributed' : 'saved';
    rc::emit('copy', [nonce => $nonce, id6 => $out->{id6}, result => $result, slot => $slot, rel_path => $rel, writer => $a{writer},
                      seq => $out->{seq}, redacted => (defined $redacted ? jsonc::true() : jsonc::false()), (defined $a{proof} ? (proof => $a{proof}) : ()),
                      ($ret{ledger} ? (ledger => jsonc::obj(map { ($_ => $ret{ledger}{$_}) } qw(carried changed reused))) : ())]);
    rc::emit('verdict', [nonce => $nonce, verdict => $verdict, verdict_source => (($a{writer} // '') eq 'mod' ? 'after-step' : 'postcompact'),
                         marker_line => $s->{marker_line}, sentinel_from_end => $s->{sentinel_from_end}]);
    return { %ret, exit => 0, result => $result, path => $out->{path}, rel => $rel, seq => $out->{seq}, id6 => $out->{id6},
             line2 => 'Saved copy: ' . util::abbrev($out->{path}), bucket => $bk };
}

1;
