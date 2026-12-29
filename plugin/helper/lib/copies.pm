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
# A summary that is not provably in the plugin's own form (`ours`) can list every message of the user, so
# no text of it is written anywhere: its file is a pointer, the same name and frontmatter with
# `summary_text: not saved`, the text's sha256 and size, and one sentence that names Claude Code's
# transcript. Its stash in pending/ is a stub of what code measured (stub, stub_scan).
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
    return ($fm->{summary_sha256}, $fm) if is_pointer($fm);
    if (defined $fm->{redacted} && $fm->{redacted} =~ /sha256 ([0-9a-f]{64})/) { return ($1, $fm) }
    # 0.1.5: a copy with carried ledger lines records the summary's own sha256 too
    if (defined $fm->{ledger_carried} && !ref $fm->{ledger_carried} && $fm->{ledger_carried} =~ /sha256 ([0-9a-f]{64})/) { return ($1, $fm) }
    # The copy holds the normalized body (final \n); an empty body is written as one \n.
    $body = '' if $body eq "\n";
    return (sha::hex256($body), $fm);
}

# is_pointer(frontmatter) -> 1 for a saved file that holds no summary text.
our $NO_TEXT = 'not saved';
sub is_pointer { my ($fm) = @_; return ref $fm eq 'HASH' && !ref $fm->{summary_text} && ($fm->{summary_text} // '') eq $NO_TEXT ? 1 : 0 }

# ours(sid, scan, nonce of this compaction or undef) -> 1 when the summary is provably in the plugin's own form: the
# marker in its first lines (closing line or not) names a dispatch record of this session that asked for that
# form, and no other compaction's. Only such a text is ever written to a file.
sub ours {
    my ($sid, $s, $nonce) = @_;
    return 0 if $s->{native} || $s->{stub} || !nonce::valid($s->{nonce}) || (defined $nonce && $nonce ne $s->{nonce});
    my $r = dispatch::read(rc::watch(), $sid, $s->{nonce});
    return $r && !dispatch::is_native($r) ? 1 : 0;
}

# holds(copy, sha256, nonce or undef) -> 1 when that file is of this very compaction: the same nonce, or a
# summary with the same sha256. Nothing weaker: two pointers for one summary do no harm, a lost one does.
sub holds {
    my ($path, $sha, $nonce) = @_;
    my ($have, $fm) = copy_sha($path);
    return 1 if defined $have && $have eq $sha;
    return defined $nonce && ($fm->{nonce} // '') eq $nonce ? 1 : 0;
}

# others(copy, scan, nonce or undef) -> 1 when that file, of this nonce, is another compaction's: it has another text
# and not the nonce's marker, so it was put under the nonce by its time or its actor. A marker decides over
# both; between two texts without one the hooks do (one_hook), and else each gets a file. Not in Claude Code's
# own form, where no summary has a marker and the record alone names a file.
sub others {
    my ($path, $s, $nonce) = @_;
    return 0 if $s->{native} || !defined $path;
    my ($have, $fm) = copy_sha($path);
    return 0 if !defined $have || $have eq $s->{sha256} || ($fm->{verdict} // '') eq 'native';
    if (is_pointer($fm)) {
        my $n = $nonce // $fm->{nonce};
        return defined $s->{nonce} && defined $n && $s->{nonce} eq $n || !one_hook($n, $fm) ? 1 : 0;
    }
    my (undef, $body) = frontmatter::read(util::read_file($path) // '');
    my $n = defined $body ? detect::scan($body)->{nonce} : undef;
    return defined $n && $n eq ($nonce // $fm->{nonce} // '') ? 0 : 1;
}

# one_hook(nonce, frontmatter of a file under it) -> 1 when the hook's summary and the after-step's of that nonce are of
# one compaction, whatever their checksums (the installed text can end with a line the plugin does not know). An
# after-step always comes after the PostCompact hook of its own compaction, so that is certain when one hook took its
# summary for this nonce's with no other actor's record open (its meta: `deferred`, not `unsure`) and no other hook
# that can be the nonce's ran from then until the after-step saved (the file's date when the mod wrote it, else now).
sub one_hook {
    my ($nonce, $fm) = @_;
    my $sd = rc::sid_dir();
    return 0 unless defined $sd && nonce::valid($nonce);
    my @m;
    for my $f (grep { /\.post\.json\z/ } util::list_dir("$sd/pending")) {
        my $j = eval { jsonc::decode(util::read_file("$sd/pending/$f") // '') };
        next unless ref $j eq 'HASH' && defined(my $e = util::parse_iso($j->{ts} // ''));
        push @m, { e => $e, nonce => $j->{nonce}, took => !$j->{unsure} && !defined $j->{nonce} && ($j->{deferred} // '') eq $nonce ? 1 : 0 };
    }
    my @took = grep { $_->{took} } @m;
    return 0 unless @took == 1;
    my $till = ($fm->{writer} // '') eq 'mod' ? (util::parse_iso($fm->{date} // '') // return 0) + 1 : util::now();
    return (grep { !$_->{took} && $_->{e} >= $took[0]{e} && $_->{e} <= $till && ($_->{nonce} // $nonce) eq $nonce } @m) ? 0 : 1;
}

# stub(scan) -> what stands in pending/ in place of a summary that is not ours: one JSON line of measured facts.
# stub_scan(raw) -> the scan it stands for (`stub` 1, no lines and no text), or undef for a text. The mod's
# after-step writes the same line with its `verdict` (compact.ts summaryStub).
my %STUB = (nonce => qr/\A[0-9a-f]{8}\z/, sentinel_nonce => qr/\A[0-9a-f]{8}\z/, scope => qr/\A(?:main|sub|manual)\z/, sentinel_place => qr/\A(?:inside|after-close)\z/,
            marker_line => qr/\A[0-9]{1,3}\z/, sentinel_from_end => qr/\A[0-9]{1,6}\z/, shape => qr/\A(?:ours|numbered|headings|prose)\z/,
            check_tokens => qr/\A[0-9]{1,6}\z/, verdict => qr/\A[a-z-]{2,12}\z/);
my @STUB_BOOL = qw(native empty scope_missing has_main_heading unclosed);
sub stub {
    my ($s) = @_;
    return jsonc::encode_bytes(jsonc::obj(v => 1, summary => $NO_TEXT, sha256 => $s->{sha256} // sha::hex256($s->{normalized}), chars => $s->{chars},
        shape => detect::shape_class($s), check_tokens => detect::check_tokens($s),
        (map { ($_ => $s->{$_}) } grep { defined $s->{$_} } qw(nonce scope marker_line sentinel_from_end sentinel_nonce sentinel_place)),
        (map { ($_ => jsonc::true()) } grep { $_ eq 'empty' ? $s->{normalized} !~ /\S/ : $s->{$_} } @STUB_BOOL))) . "\n";
}
sub stub_scan {
    my ($raw) = @_;
    return undef unless defined $raw && $raw =~ /\A\{"v":1,"summary":"\Q$NO_TEXT\E",[^\n]*\}\n?\z/;
    my $j = eval { jsonc::decode($raw) };
    return undef unless ref $j eq 'HASH' && ($j->{sha256} // '') =~ /\A[0-9a-f]{64}\z/;
    my %s = (stub => 1, lines => [], normalized => '', sha256 => $j->{sha256}, chars => (($j->{chars} // '') =~ /\A[0-9]{1,9}\z/ ? 0 + $j->{chars} : 0));
    for my $k (keys %STUB) { $s{$k} = $j->{$k} if defined $j->{$k} && !ref $j->{$k} && $j->{$k} =~ $STUB{$k} }
    $s{$_} = $j->{$_} ? 1 : 0 for @STUB_BOOL;
    return \%s;
}

# where_full(sid, scope, agent, transcript) -> (the transcript that has the summary or undef, the pointer's sentence)
sub where_full {
    my ($sid, $scope, $agent, $tp) = @_;
    my $p = defined $tp && !ref $tp && $tp ne '' ? $tp : undef;
    if ($scope eq 'sub' && defined $p && defined $agent) {
        my ($f) = grep { $_->{agent_id} eq $agent } @{ transcript::subagent_files($p, $sid) };
        $p = $f->{path} if $f;
    }
    return ($p, "This file holds no summary text: the full summary is in Claude Code's transcript " . (defined $p ? util::text($p) : "of session $sid")
              . ($scope eq 'main' ? '' : ', or in a file of its subagents/ folder') . ', in the row marked isCompactSummary, until Claude Code deletes that file.' . "\n"
              . 'summary_sha256 and summary_chars are of the text below its opening lines (down to "Summary:") and above "If you need specific details",'
              . " without blank lines at either end, plus one newline.\n");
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
# kept redacted first (_keep, why after-close), and stays when that fails; a text that is not ours
# (save's `not_ours`) just goes.
sub drop_stash {
    my ($path, $result, $save) = @_;
    return 0 unless defined $result && $result =~ /\A(?:saved|unattributed|late|exists)\z/;
    return 0 unless own_stash($path);
    my $text = util::read_file($path);
    return _keep($path, $text, 'after-close', $save) ? 1 : 0 if defined $text && !(ref $save eq 'HASH' && $save->{not_ours}) && _left_out($text);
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
#   a text that is not ours (save's `not_ours`): the stash goes, why pointer: no text of it is kept;
#   else the stash is kept redacted (_keep), why mismatch, or after-close when only that text differs.
sub settle_mismatch {
    my (%a) = @_;
    my ($path, $save) = @a{qw(path save)};
    return undef unless ref $save eq 'HASH' && ($save->{result} // '') eq 'mismatch';
    return undef unless own_stash($path);
    my $text = util::read_file($path) // return undef;
    if ($save->{not_ours}) {
        my ($id6, $nonce) = _stash_ids($path, $save) or return undef;
        return undef unless unlink $path;
        rc::emit('stash_dropped', [id6 => $id6, nonce => $nonce, why => 'pointer', copy_rel => $save->{rel}]);
        return 'dropped';
    }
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
# - a blocked word counts as in-progress while a step can run: one marked todo and `waits: none`
#   that no form of the template holds (_form_hold, _gate_of), or one that names no gate, ask, pending
#   answer, wait or needed approval, or Step 1 set with
#   `Gate: none` (Step 1 itself naming none of them). No step with no wait mark reads more held
#   on a job, or freer, than on release-0.1.1b (lane.ts
#   `holdOf`): a step 0.1.1b reads held ($HELD_RE, unchanged) is held on the user, a wait on a
#   job too (`Wait for the timer notification, then reply`: a known limit of 0.1.1); a step it
#   reads free is held on a job only when a job trigger leads it (`On the timer notification,
#   reply …`, `when CI finishes, …`, `After the run, commit`; lane.ts `JOB_RE`) and no person,
#   pronoun or person's say stands anywhere in it. A job hold is not a step that can run: the
#   copy is taken with no result in, so it stays blocked (only the session's result turn reads
#   it working). A wait mark (`· waits: job`, `· waits: you` or `· waits: none`, after any separator
#   a step mark takes; lane.ts `WAITS_SRC`) leads the wording: `job` (unless the step is gated) and
#   `you` hold it, `none` leaves it to the template's forms, an item with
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
my $GATED_RE = qr/\b(?:gated|ask user)\b/iaa;
my $HELD_RE = qr/\b(?:gated|ask user|pending answer|wait(?:s|ing)? (?:on|for)|await(?:s|ing)?|blocked (?:on|by)|needs? (?:an? )?(?:approval|the user|user|owner|you|your))\b/iaa;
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

# What holds a step for the idle lane (lane.ts `holdOf`): 'user', 'job', or undef when it can run. Held
# on the user where release-0.1.1b reads it held ($HELD_RE on the step as it is); else on a job when a
# job trigger leads it and no user-wins word stands in it; else free, as on 0.1.1b. A wait mark leads.
sub _hold_of {
    my ($text, $rows) = @_;
    my $w = _waits_of($text);
    return $w eq 'none' ? _form_hold($text, $rows) : $w if defined $w;
    return 'user' if $text =~ $HELD_RE;
    $text =~ s/$JS_SPACE/ /g;
    (my $u = $text) =~ s/$OWN_REPLY_RE/$1$2/g;
    return $text =~ $JOB_RE && $u !~ $USER_WINS_RE ? 'job' : undef;
}

# What a step's wait marks say for the idle lane (lane.ts `waitsOf`): 'user' when one says `you`, 'job'
# when one says `job` ('user' when the step is gated), else 'none'; undef without a mark.
sub _waits_of {
    my ($item) = @_;
    my %m = map { lc($_) => 1 } $item =~ /$WAITS_RE/g or return undef;
    return $m{you} ? 'user' : !$m{job} ? 'none' : $item =~ $GATED_RE ? 'user' : 'job';
}

# ---- what holds a step back from an automatic continue: forms of the template, and nothing else
# (lane.ts, the block of the same name, says why and has the same patterns; helper case AD-17 checks both
# sides with one set of rows). What fits no form is free.
my $ASK_RE = qr/^(?:gated: )?ask user:/iaa;
my $ACT_RE = qr{^(?:git (?:-C \S+ )?push|(?:gh|glab) (?:[a-z]+ (?:merge|create|comment)|release (?!view|list|download)[a-z]+)|push|merge|deploy|release|publish|post|delete (?:the )?remote (?:branch|branches|tags?))(?![\w/-]|\.\w)(?! [a-z-]+: )}iaa;
# The fields an approval line may have behind its action and targets, each whole.
my $FIELD_RE = qr/^(?:once|standing(?: \(until [^)]*\))?|checked[\d :+-]*|not yet used|used [\d :+-]+|given .*)$/iaa;
my $TARGETS_RE = qr/^targets \S(?!.*; ?context only\b)/iaa;
my $NO_GATE_RE = qr/^(?:none|no gate|not gated|no approval needed)\b/iaa;
my $STAY_RE = qr/^stay in this Claude Code process\b/iaa;

# A step's words: no number, no marks (each a `;`), no emphasis or code marks, plain spaces.
sub _plain_step {
    my ($t) = @_;
    $t =~ s/$WAITS_RE/ ; /g;
    $t =~ s/$MARK_RE/ ; /g;
    $t =~ s/[`*]/ /g;
    $t =~ s/$JS_SPACE+/ /g;
    $t =~ s/^ ?(?:[0-9]{1,4}\. )? ?//;
    return $t;
}

# What the step itself says (lane.ts `formHold`): 'user', 'job' or undef. $rows: _approval_rows.
sub _form_hold {
    my ($item, $rows) = @_;
    my %m = map { lc($_) => 1 } $item =~ /$WAITS_RE/g;
    my $t = _plain_step($item);
    return 'user' if $m{you} || $t =~ $ASK_RE;
    return 'job' if $m{job};
    return $t =~ $ACT_RE && !_covered($t, $rows) ? 'user' : undef;
}

# lane.ts `covered`: the text names a recorded approval (`under U-2`), and each one it names is in $rows.
sub _covered {
    my ($t, $rows) = @_;
    my @under = map { uc } $t =~ /\bunder (U-\d{1,4})\b/giaa;
    return @under && !(grep { !$rows || !$rows->{$_} } @under) ? 1 : 0;
}

# lane.ts `approvalRows`: the U-n of the Approvals section that are standing, or one-time and not used.
sub _approval_rows {
    my ($t) = @_;
    my %out;
    my (undef, @l) = _section($t, 'approvals');
    for my $l (@l) {
        my ($id) = $l =~ /^[ *-]*(U-\d{1,4}):? approval\b/iaa or next;
        (my $says = $l) =~ s/"[^"]*"|\x{201C}[^\x{201D}]*\x{201D}/ /g;
        my ($head, @all) = map { _trim($_) } split /·/, $says, -1;
        my @f = grep { $_ !~ $TARGETS_RE } @all;
        my $has = sub { my ($re) = @_; return scalar grep { $_ =~ $re } @f };
        my $ok = $head =~ /\baction \S/iaa && @f < @all && !(grep { $_ !~ $FIELD_RE } @f)
            && ($has->(qr/^standing/iaa) || ($has->(qr/^once/iaa) && $has->(qr/^not yet used/iaa) && !$has->(qr/^used/iaa)));
        if ($ok) { $out{ uc $id } = 1 } else { delete $out{ uc $id } }
    }
    return \%out;
}

# lane.ts `stepNumbers`: the steps a text names by number (`steps 2 and 3`, `items 2-4`), as {n => 1}.
sub _step_numbers {
    my ($t) = @_;
    my %out;
    while ($t =~ /\b(?:steps?|items?) (\d{1,4}(?!\d)(?: ?(?:,|and|or|&|\/|-|\x{2013}|to) ?\d{1,4}(?!\d))*)/giaa) {
        my $l = $1;
        while ($l =~ /(\d+)(?: ?(?:-|\x{2013}|to) ?(\d+))?/giaa) { $out{$_} = 1 for $1 + 0 .. ($2 // $1) + 0 }
    }
    return \%out;
}
sub _number_of { return $_[0] =~ /^([0-9]{1,4})\./ ? $1 + 0 : 0 }

# lane.ts `gateOf`: what the Gate line holds, split at `;` only: {steps => {n => 1}, step1 => 0|1}.
sub _gate_of {
    my ($g) = @_;
    $g =~ s/`//g;
    my @parts = map { _step_numbers($_) } grep { $_ ne '' && $_ !~ $NO_GATE_RE && $_ !~ $STAY_RE } map { _trim($_) } split /;/, $g;
    return { steps => { map { %$_ } @parts }, step1 => $g !~ $NO_GATE_RE && (grep { !%$_ } @parts) ? 1 : 0 };
}

# lane.ts `stems`, `common` (_shares: how many words) and `headOf`: whether two texts name one thing, and what a step does.
my %STOP = map { $_ => 1 } qw(the and for from into with that this these those its are was been has have had will when after once before until user owner ask asks wait waits waiting
    blocked need needs approval answer question step steps then first last next all any new one two not none yet done todo only also still out off);
sub _stems {
    my ($t) = @_;
    my %out;
    for my $w (lc($t) =~ m{[a-z0-9][a-z0-9_./-]*[a-z0-9]}g) {
        next if length $w < 3 || $STOP{$w};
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
        next unless $line =~ /\A([0-9]{1,4})\.\s/;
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
    return grep { /\A[0-9]{1,4}\.\s/ } @out;
}

# _read_lane(summary text) -> the lane facts, and `starts` and `asks`, what an automatic continue goes by
# (lane.ts `readLane`, which says the rules): status (undef with no Status line), todo, done, unmarked,
# free, on_job, on_user, elsewhere, listed, step1 (none|proposed|set|missing), gate (none|job|set|missing),
# unstable; `starts`: a step to do that no form holds; `asks`: one that a form holds on the user.
sub _read_lane {
    my ($t) = @_;
    $t =~ s/(?:(?!\n)$JS_SPACE)+/ /g;
    my (undef, @resume) = _section($t, 'resume here');
    my $where = join("\n", @resume);
    $where = $t if $where eq '';
    my ($w) = $where =~ /^\s*Status:\s*([a-z][a-z-]*)/m;
    my ($s1) = $where =~ /^\s*Step 1:[ \t]*(.*)$/m;
    my $step = defined $s1 ? _trim($s1) : '';
    my $step1 = $step eq '' ? 'missing' : $step =~ /\A`?none\b/i ? 'none' : $step =~ /\|\s*proposed\s*\z/ ? 'proposed' : 'set';
    my ($g) = $where =~ /^\s*Gate:[ \t]*([^·\n]*)/m;
    $g = defined $g ? _trim($g) : '';
    my ($listed, @next) = _section($t, 'next steps');
    my @list = _items(@next);
    my @marks = map { _last_mark($_) // '' } @list;
    my $rows = _approval_rows($t);
    my $gate = _gate_of($g);
    my ($note) = $where =~ /^\s*Status:\s*hard-blocked\b([^·\n]*)/m;
    # Step 1 is the first Next steps item not done; what holds one of the two holds both.
    my ($at1) = grep { $marks[$_] ne 'done' } 0 .. $#list;
    $at1 = -1 unless defined $at1;
    my $first = $at1 < 0 ? '' : $list[$at1];
    (my $own = $step) =~ s/\s+—\s+for\s+".*\z//;
    my $near = _shares($own, _head_of($first));
    my $apart = $at1 >= 0 && grep { $_ != $at1 && $marks[$_] eq 'todo' && _shares($own, _head_of($list[$_])) > $near } 0 .. $#list;
    my $own1 = $step1 eq 'none' ? undef : _form_hold($own, $rows);
    my $gated1 = $gate->{step1} || $gate->{steps}{ $at1 < 0 ? 1 : _number_of($first) };
    my @forms = map {
        my ($i, $x) = ($_, $list[$_]);
        $marks[$i] ne 'todo' ? undef
            : $gate->{steps}{ _number_of($x) } || (defined $note && _status_holds($note, $x))
                || ($i == $at1 && !$apart && ($gate->{step1} || ($own1 // '') eq 'user')) ? 'user' : _form_hold($x, $rows);
    } 0 .. $#list;
    my $starts = (grep { $marks[$_] eq 'todo' && !defined $forms[$_] } 0 .. $#list)
        || ($step1 eq 'set' && $g ne '' && !$gated1 && !defined $own1 && ($at1 < 0 || !defined $forms[$at1])) ? 1 : 0;

    # The idle lane: the first item's wait mark, while it is to do, is Step 1's.
    my $w1 = $at1 >= 0 && $marks[$at1] eq 'todo' ? _waits_of($first) : undef;
    my $mark1 = ($w1 // '') eq 'job' && ($own =~ $GATED_RE || (_waits_of($own) // '') eq 'user') ? 'user' : $w1;
    my $held1 = $gated1 ? 'user' : !defined $mark1 ? _hold_of($own, $rows) : $mark1 eq 'none' ? $forms[$at1] : $mark1;
    my @holds = map {
        $marks[$_] ne 'todo' ? undef : (_waits_of($list[$_]) // '') eq 'none' ? $forms[$_]
            : $_ == $at1 && ($mark1 // '') eq 'user' ? 'user' : _hold_of($list[$_], $rows);
    } 0 .. $#list;
    my $n = sub { my ($m) = @_; return scalar grep { $_ eq $m } @marks };
    return {
        status => $w, todo => $n->('todo'), done => $n->('done'), unmarked => $n->(''),
        free => $n->('todo') - (scalar grep { defined } @holds),
        on_job => (scalar grep { ($_ // '') eq 'job' } @holds), on_user => (scalar grep { ($_ // '') eq 'user' } @holds),
        elsewhere => (join("\n", @next) =~ /\bsee handoff\b/i ? 1 : 0), listed => $listed ? 1 : 0, step1 => $step1,
        gate => $g eq '' ? 'missing' : !defined $held1 ? 'none' : $held1 eq 'job' ? 'job' : 'set',
        unstable => ($where =~ /(?:^|· )Acuity: unstable\b/m || $where =~ /checkpoint: MID-STEP\b/ ? 1 : 0),
        starts => $starts, asks => (grep { ($_ // '') eq 'user' } @forms) ? 1 : 0,
    };
}

# lane_left(summary text, nonok => 0|1, driver => 0|1) -> {finished, free, user}, each 0 or 1: what a
# summary leaves to an automatic continue, as lane.ts `laneLeft` says (`user`: its `onUser`).
# nonok: the summary is not in the handoff form; driver: the measure names an Active driver.
sub lane_left {
    my ($body, %m) = @_;
    my $t = $body // '';
    utf8::decode($t) unless utf8::is_utf8($t);
    my $f = _read_lane($t);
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
        user => ($ok && $f->{asks} ? 1 : 0),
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

# prev_copy(sid, bucket [, text]) -> the session's newest main copy; with `text`, undef when that one is a
# pointer: its summary's lines cannot be read there.
sub prev_copy {
    my ($sid, $bucket, $text) = @_;
    my $c = session_copies($sid, 'main', $bucket);
    return @$c && !($text && is_pointer($c->[-1]{fm})) ? $c->[-1]{path} : undef;
}

# The transcript of a compaction whose saver was not told it (the mod's after-step): what its PostCompact hook
# got, else Claude Code's file for this session and folder.
sub _transcript {
    my ($sid, $id6, $cwd) = @_;
    my $sd = rc::sid_dir();
    my $j = defined $sd ? eval { jsonc::decode(util::read_file("$sd/pending/$id6.post.json") // '') } : undef;
    return $j->{transcript} if ref $j eq 'HASH' && defined $j->{transcript} && !ref $j->{transcript} && $j->{transcript} ne '';
    return eval { require "skills/approvals.pm"; skills::approvals::transcript_path(undef, $sid, $cwd) };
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
# A text that is not `ours` is saved as a pointer: `not_ours` 1 in the result; `transcript` in it, for any
# file that is a pointer, is where the full summary is.
sub save {
    my (%a) = @_;
    my $sid = $a{sid};
    my $s = $a{scan} || detect::scan($a{text});
    $s->{sha256} //= sha::hex256($s->{normalized});
    my $nonce = $a{content_name} ? undef : nonce::valid($a{nonce}) ? $a{nonce} : $s->{nonce};
    $nonce = undef unless nonce::valid($nonce);
    my $ptr = $a{content_name} || !ours($sid, $s, $nonce) ? 1 : 0;
    my $rec = $a{dispatch} // (defined $nonce ? dispatch::read(rc::watch(), $sid, $nonce) : undef);
    my $scope = $a{scope} // 'unknown';
    my %vc = %{ $a{verdict_ctx} || {} };
    $vc{scope} //= $scope;
    $vc{precomputed} //= $a{precomputed};
    my $verdict = $a{verdict} // detect::verdict($s, %vc);
    my $vline = detect::verdict_line($s, $verdict);
    my $id6 = id6($nonce, $s->{sha256});
    my %ret = (verdict => $verdict, id6 => $id6, sha256 => $s->{sha256}, line1 => $vline, nonce => $nonce, ($ptr ? (not_ours => 1) : ()));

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
    my $tp = $a{transcript} // ($ptr ? _transcript($sid, $id6, $a{cwd}) : undef);
    my ($full, $sentence) = $ptr ? where_full($sid, $scope, $a{agent}, $tp) : ();
    $ret{transcript} = $full // '-' if $ptr;
    my $redacted;
    my $hits = secrets::scan($body);
    if ($ptr) { $body = $sentence }
    elsif (secrets::has_hard($hits)) {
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
                if ($same && defined $nonce && others($existing, $s, $nonce)) { $cur = $id6 . '-' . ($try + 1); next }
                if ($same && defined $esha && ($esha eq $s->{sha256} || ($ptr && defined $nonce))) {
                    return { kind => 'exists', path => $existing, match => 1, fm => $efm, sha => $esha };
                }
                if (!$same || $cur =~ /^h/) { $cur = $id6 . '-' . ($try + 1); next }
                return { kind => 'exists', path => $existing, match => 0, fm => $efm, sha => $esha };
            }
            my $seq = $scope eq 'unknown' ? undef : _seq($dir, $sid8, $actor_tag);
            # a late save (reconcile, from a stash) may come after a newer copy: no carry then
            my $lg = $a{late} || $scope ne 'main' || $ptr ? undef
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
                transcript_path     => $tp,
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
                (!$ptr ? (status => copy_status($body)) : ()),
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
                ($ptr ? (summary_text => $NO_TEXT, summary_sha256 => $s->{sha256}, summary_chars => $s->{chars}) : ()),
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
        rc::emit('copy', [nonce => $nonce, id6 => $id6, result => $result, slot => $slot, rel_path => $rel, writer => $a{writer}, @tr,
                          (is_pointer($out->{fm}) ? (pointer => jsonc::true()) : ())]);
        my $pv = $out->{fm}{verdict};
        if (($a{writer} // '') eq 'mod' && postcompact_writer($out->{fm}{writer}) && defined $pv && $pv ne $verdict) {
            rc::emit('verdict_mismatch', [nonce => $nonce, postcompact => $pv, after_step => $verdict, @tr]);
        }
        if (is_pointer($out->{fm})) { $ret{transcript} = (where_full($sid, $scope, $a{agent}, $out->{fm}{transcript_path}))[0] // '-' } else { delete $ret{transcript} }
        return { %ret, exit => 0, result => $result, path => $out->{path}, rel => $rel, ($trailer ? (trailer => 1) : ()),
                 line2 => 'EXISTS: ' . util::abbrev($out->{path}) . ($out->{match} ? ' sha-match' : $trailer ? ' sha-differs-trailer' : ' sha-differs') };
    }
    return $refuse->($out->{why} // 'race') unless $out->{kind} eq 'saved';
    my $result = $a{late} ? 'late' : $scope eq 'unknown' ? 'unattributed' : 'saved';
    rc::emit('copy', [nonce => $nonce, id6 => $out->{id6}, result => $result, slot => $slot, rel_path => $rel, writer => $a{writer},
                      seq => $out->{seq}, redacted => (defined $redacted ? jsonc::true() : jsonc::false()), ($ptr ? (pointer => jsonc::true()) : ()), (defined $a{proof} ? (proof => $a{proof}) : ()),
                      ($ret{ledger} ? (ledger => jsonc::obj(map { ($_ => $ret{ledger}{$_}) } qw(carried changed reused))) : ())]);
    rc::emit('verdict', [nonce => $nonce, verdict => $verdict, verdict_source => (($a{writer} // '') eq 'mod' ? 'after-step' : 'postcompact'),
                         marker_line => $s->{marker_line}, sentinel_from_end => $s->{sentinel_from_end}]);
    return { %ret, exit => 0, result => $result, path => $out->{path}, rel => $rel, seq => $out->{seq}, id6 => $out->{id6},
             line2 => 'Saved copy: ' . util::abbrev($out->{path}), bucket => $bk };
}

1;
