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
# A summary in Claude Code's own form (summary_form native, the scan's `native`): the copy holds only the
# sections known not to list the user's messages (native_text), no ledger line is carried into it and no
# Status is read in it; frontmatter `user_messages` says what was left out, with the whole text's sha256.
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
    if (defined $fm->{user_messages} && !ref $fm->{user_messages} && $fm->{user_messages} =~ /sha256 ([0-9a-f]{64})/) { return ($1, $fm) }
    # The copy holds the normalized body (final \n); an empty body is written as one \n.
    $body = '' if $body eq "\n";
    return (sha::hex256($body), $fm);
}

# The sections Claude Code's summary prompts ask for (2.1.358: `Current Work` and `Optional Next Step`, or in a
# partial summary `Work Completed` and `Context for Continuing Work`), numbered from 1, in this order. The list of
# all user messages is section 6, between the first five (@NATIVE_SAFE below $NATIVE_TAIL) and the others.
our @NATIVE_SAFE = (qr/primary request and intent/i, qr/key technical concepts/i, qr/files and code(?: sections?)?/i,
                    qr/errors?(?: and fix(?:es)?)?/i, qr/problem solving/i, qr/pending tasks?/i, qr/current work|work completed/i,
                    qr/(?:optional )?next steps?|context for continuing work/i);
our $NATIVE_TAIL = 5;
# What a safe title may be joined with (`Problem Solving / data answers`, `Pending tasks, for next time`); any
# other second name is not known.
my $SAFE_JOIN = qr{\s*(?:(?:/|&|\+|,|and\b)\s*(?:rules|(?:data )?(?:answers|results)(?: given)?(?: (?:from )?this (?:session|segment))?)|,\s*(?:when|for)\b[^:.(]*)}i;
my $LIST_ITEM = qr/\A[ \t]*(?:[-*+][ \t]|[ \t][ \t]*[0-9]+[.)][ \t])/;
# A line that starts with a name for the user's messages, whatever is before it (a bullet, a number, `#`, bold).
my $NAMES_LIST = qr/\A[\s\d_*#+.)-]*(?=[^:.]*\b(?:user|your)\b)(?=[^:.]*\bmessages\b|[^:.]*\bmessage (?:list|log|history)\b)/i;
our $NATIVE_WITHHELD = "(The text of this summary is not saved: its sections were not recognized.)\n";

# What frontmatter `user_messages` says for each answer of native_text.
our %NATIVE_LEFT = (list => 'left out', more => 'left out, and other parts with it that could not be told from it',
                    part => 'list not found, the parts that may hold it left out', withheld => 'withheld');

# _native_head(line) -> (number, title, rest of the line) of a numbered line at the margin, or ().
sub _native_head {
    my ($x) = @_;
    my ($b1, $n, $b2, $t) = $x =~ /\A(?:#{1,6}[ \t]+)?(\*\*|__)?([0-9]{1,4})[.)][ \t]+(\*\*|__)?(\S.*)\z/ or return;
    my $bold = $b1 // $b2;
    my $re = defined $bold ? qr/\A(.*?)\Q$bold\E(.*)\z/ : qr/\A([^:]*)(.*)\z/;
    my ($title, $rest) = $t =~ $re ? ($1, $2) : ($t, '');
    return ($n + 0, $title, $rest);
}

# _native_safe(title, rest) -> the place in @NATIVE_SAFE of a title that names one safe section and
# nothing else (a note in brackets or after a colon may follow), or undef.
sub _native_safe {
    my ($title, $rest) = @_;
    return undef if $title =~ /\bmessages?\b/i || $rest =~ /\b(?:user(?:'s|s')?|your)\s+messages\b/i;
    for my $k (0 .. $#NATIVE_SAFE) {
        return $k if $title =~ /\A(?:$NATIVE_SAFE[$k])(?:$SAFE_JOIN)?\s*(?:[.:]|\(|\z)/;
    }
    return undef;
}

# _native_named(line) -> 1 when the line, at any depth, is only a name for the user's messages, not prose
# that starts with the words of one.
sub _native_named {
    my ($x) = @_;
    return 0 unless $x =~ $NAMES_LIST;
    return 1 if _native_marked($x) || $x =~ /:[*_]*\s*["\x{201c}]/;
    return $x !~ /[.]\s*\z/ && (() = $x =~ /[A-Za-z]+/g) <= 6 ? 1 : 0;
}

# Written as a heading: a colon at its end, or all bold.
sub _native_marked { return $_[0] =~ /:[*_]*\s*\z/ || $_[0] =~ /\A[ \t]*(?:[0-9]+[.)][ \t]+)?(\*\*|__)(?:(?!\1).)+\1[:.]?\s*\z/ ? 1 : 0 }

# _native_foreign(lines, at) -> 1 when a line without a number, at the margin, is written as a heading
# (`#`, all bold, a colon at its end) or has a list below it: no section of the prompt has one.
sub _native_foreign {
    my ($l, $i) = @_;
    my $x = $l->[$i];
    return 0 if $x !~ /\A\S/ || $x =~ /\A[-*+][ \t]/;
    return 1 if _native_marked($x) || $x =~ /\A#{1,6}[ \t]/;
    my ($next) = grep { $l->[$_] =~ /\S/ } $i + 1 .. $#$l;
    return defined $next && $l->[$next] =~ $LIST_ITEM ? 1 : 0;
}

# _native_quotes(lines) -> 'shut' when every quote and code fence these lines open is closed again, 'open'
# when one is still open, 'odd' when the marks do not pair up (6" wide), so nothing can be told.
sub _native_quotes {
    my $fence = 0;
    my $t = join "\n", grep { my $f = $_ =~ /\A(?:[ \t]*(?:[-*+]|[0-9]+[.)])(?=[ \t]))*[ \t]*(?:```|~~~)/; $fence ^= 1 if $f; !$f && !$fence } @_;
    return 'open' if $fence;
    return 'open' if ($t =~ tr/`//) % 2;
    $t =~ s/`[^`]*`/x/g;
    return 'odd' if $t =~ /[\x{201e}\x{201a}]/;
    for my $q ([ "\x{201c}", "\x{201d}" ], [ "\x{ab}", "\x{bb}" ]) {
        my $deep = 0;
        while ($t =~ /([$q->[0]$q->[1]])/g) { $deep += $1 eq $q->[0] ? 1 : -1; return 'odd' if $deep < 0 || $deep > 1 }
        return 'open' if $deep;
    }
    return 'open' if (() = $t =~ /\x{2018}/g) > (() = $t =~ /\x{2019}/g);
    my $in = 0;
    while ($t =~ /"/g) {
        my ($a, $b) = ($-[0] ? substr($t, $-[0] - 1, 1) : ' ', $+[0] < length $t ? substr($t, $+[0], 1) : ' ');
        return 'odd' if $in ? $a =~ /\s/ && $b =~ /\w/ : $a =~ /\w/ || $b =~ /\s/;
        $in = !$in;
    }
    return 'open' if $in;
    # an apostrophe inside or after a word opens nothing
    return (() = $t =~ /(?<![^\s(\[])'(?=\S)/g) > (() = $t =~ /(?<=\S)'(?!\w)/g) ? 'open' : 'shut';
}

# A numbered heading at the margin that the prompt knows, the list's included.
sub _native_known {
    my ($n, $title, $rest) = _native_head($_[0]) or return 0;
    return defined _native_safe($title, $rest) || $title =~ /\bmessages\b/i ? 1 : 0;
}

# scan_unknown(text) -> the scan of a summary whose form nothing recorded (its dispatch record could not be
# written): Claude Code's own when it has no marker of ours in its first lines and a heading of that form, so its
# message list is not saved. `guessed` unless this helper's setting asks for that form too: the verdict stays unshaped.
sub scan_unknown {
    my ($text) = @_;
    my $s = detect::scan($text);
    return $s if defined $s->{nonce};
    my $n = detect::scan_native($text);
    return $s unless grep { _native_known($_) || (/\A\S/ && _native_marked($_) && _native_named($_)) } split /\n/, $n->{normalized};
    $n->{guessed} = 1 unless settings::native_form(rc::settings());
    return $n;
}

# native_text(normalized body) -> (the text a file may hold, what was left out: `list` when only the
# user's messages were, `more` when other text went with them, `part` when no heading named them,
# `withheld` when nothing is certain and the text is only $NATIVE_WITHHELD). Text before section 1 never counts.
# The plugin never stores every message of the user, and Claude Code names their list as it likes
# (`User messages this segment`), so a section is kept only while the text has the prompt's own structure:
# headings at the margin, known titles in their order, each once, the numbers without a gap. Any other line
# that may be a heading shows that the section it stands in may hold the list, so that section goes whole, with
# what follows, up to the next heading the structure expects, and only when no quote is open there and it
# stands as the earlier headings do. When nothing shows where the messages are (no heading names them, none of
# an unknown name or missing number stands in their place), they can be anywhere: the text is withheld.
sub native_text {
    my ($norm) = @_;
    my @l = split /\n/, $norm, -1;
    # Lines of a closed code fence are no headings; one that holds a known heading is not trusted as a fence.
    my %code;
    for (my $i = 0; $i < @l; $i++) {
        next unless $l[$i] =~ $detect::FENCE;
        my $j = $i + 1;
        $j++ while $j < @l && $l[$j] !~ $detect::FENCE && !_native_known($l[$j]);
        next unless $j < @l && $l[$j] =~ $detect::FENCE;
        @code{ $i .. $j } = ();
        $i = $j;
    }
    # @keep: the sections kept, [place, first line, line after the last]; open: the last one still runs;
    # (cur, k): number and place of the last heading taken; out: where the text left out now begins;
    # skip: the next heading may have one number more, for the list; airy: a blank line stood before every
    # heading; hid: a known heading was passed over since `out`, as a quote was open there
    my (@keep, $open, $out);
    my ($cur, $k, $skip, $airy, $hid, $list, $placed, $more) = (0, -1, 0, 1, 0, 0, 0, 0);
    my $drop = sub { pop @keep if $open; ($open, $out, $more) = (0, $_[0], 1) };
    my $stop = @l;
    for my $i (0 .. $#l) {
        my $x = $l[$i];
        next if $x !~ /\S/ || (exists $code{$i} && !defined $out);
        my ($n, $title, $rest) = _native_head($x);
        my $safe = defined $n ? _native_safe($title, $rest) : undef;
        if (!$cur) {
            next unless defined $safe;
            last if $n != 1 || $safe != 0;
            ($cur, $k, $open) = (1, 0, 1);
            push @keep, [ 0, $i ];
            next;
        }
        my $names = defined $n && $title =~ /\bmessages\b/i ? 1 : 0;
        if (defined $safe || ($names && $k < $NATIVE_TAIL && !$list)) {
            my $quotes = defined $out ? _native_quotes(@l[ $out .. $i - 1 ]) : 'shut';
            if ($quotes eq 'open') { $hid = 1; next }
            my $air = $l[ $i - 1 ] !~ /\S/;
            if ($quotes eq 'shut' && $names) {
                # the list's own heading; after a gap in the numbers the section before goes too
                $drop->($i) if $n != $cur + 1 && $open;
                $keep[-1][2] = $i if $open;
                ($cur, $open, $out, $skip, $list, $placed) = ($n, 0, $out // $i, 0, 1, 1) if $n > $cur;
                next;
            }
            my $tail = $safe // -1;
            # the list's number alone is missing before its next section: it is in the one before
            my $gap = $n == $cur + 2 && ($skip || (!$placed && $k < $NATIVE_TAIL && $tail == $NATIVE_TAIL));
            my $fits = $quotes eq 'shut' && $tail > $k && ($n == $cur + 1 || $gap);
            if ($fits && defined $out) {
                my ($before) = grep { $l[$_] =~ /\S/ } reverse $out .. $i - 1;
                $fits = 0 if ($airy && !$air) || ($before > $out && $l[$before] =~ /:\s*\z/);
            }
            if (!$fits) {
                # A second heading of a section after the list: a message may quote either one
                if (grep { $_->[0] >= $NATIVE_TAIL && $_->[0] >= $tail } @keep) { @keep = grep { $_->[0] < $NATIVE_TAIL } @keep; $open = 0 }
                $placed = 1 if $open && $n > $cur + 1;
                $drop->($i);
                $stop = $i;
                last;
            }
            $drop->($i) if $gap && $open;
            $placed = 1 if $tail >= $NATIVE_TAIL && $k < $NATIVE_TAIL && defined $out;
            $keep[-1][2] = $i if $open;
            $airy &&= $air;
            ($cur, $k, $open, $out, $skip, $hid) = ($n, $tail, 1, undef, 0, 0);
            push @keep, [ $tail, $i ];
            next;
        }
        next unless $open;
        if (defined $n) {
            $drop->($i);
            if ($n == $cur + 1) { $cur = $n; $placed = 1 if $k < $NATIVE_TAIL }
        }
        elsif (_native_named($x)) {
            $drop->($i);
            ($list, $placed, $skip) = (1, 1, 1);
        }
        elsif (_native_foreign(\@l, $i) || ($x =~ /\A {1,3}(?:\*\*|__)?([0-9]{1,4})[.)][ \t]/ && $1 == $cur + 1 && _native_marked($x))) { $drop->($i) }
    }
    $keep[-1][2] = $stop if $open;
    return ($NATIVE_WITHHELD, 'withheld') unless $placed && @keep;
    my $out_text = join "\n", map { @l[ $_->[1] .. $_->[2] - 1 ] } @keep;
    $out_text =~ s/\n*\z//;
    return ("$out_text\n", !$list ? 'part' : $more || $hid ? 'more' : 'list');
}

# native_head_sha(normalized body) -> the sha256 of a native summary from its first numbered heading up to its last
# one, or undef with none: the same for the text a PostCompact hook gets and for the installed one, which
# differ only before the first section and at the end (detect::scan_native).
sub native_head_sha {
    my ($norm) = @_;
    my @l = split /\n/, $norm, -1;
    my @h = grep { _native_head($l[$_]) } 0 .. $#l;
    return @h ? sha::hex256(join "\n", @l[ $h[0] .. $h[-1] ]) : undef;
}

our $NATIVE_HEAD_SHA = 'up to its last heading sha256';

# native_held(copy, scan [, named]) -> 1 when that copy holds this native summary. What a copy keeps can be
# the same for two compactions, so the proof is the hash its header has of the whole text up to the last
# heading (native_head_sha); after that heading the kept texts must be the same, or one the start of the other:
# Claude Code adds lines after a summary it installs, which the text a PostCompact hook gets does not have.
# With `named` (the copy has this summary's own id) two texts that were both withheld are the same one.
sub native_held {
    my ($path, $s, $named) = @_;
    my ($fm, $have) = frontmatter::read(util::read_file($path) // return 0);
    my ($want, $what) = native_text($s->{normalized});
    my $note = $fm && !ref $fm->{user_messages} ? $fm->{user_messages} // '' : '';
    return 0 if ($note =~ /\A([^;]*)/)[0] ne $NATIVE_LEFT{$what};
    return $named ? 1 : 0 if $what eq 'withheld';
    my $head = native_head_sha($s->{normalized});
    return 0 unless defined $head && $note =~ /\Q$NATIVE_HEAD_SHA\E $head\b/;
    ($want) = secrets::redact($want, ['HARD']) if secrets::has_hard(secrets::scan($want));
    ($have, $want) = map { my $x = util::to_bytes($_ // ''); $x =~ s/\s*\z//; $x } ($have, $want);
    return 0 if $have eq '' || $want eq '';
    return index("$have\n", "$want\n") == 0 || index("$want\n", "$have\n") == 0 ? 1 : 0;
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
# kept redacted first (_keep, why after-close), and stays when that fails; not so for a native
# summary (save's `native`), whose stash lists all the user's messages.
sub drop_stash {
    my ($path, $result, $save) = @_;
    return 0 unless defined $result && $result =~ /\A(?:saved|unattributed|late|exists)\z/;
    return 0 unless own_stash($path);
    my $text = util::read_file($path);
    return _keep($path, $text, 'after-close', $save) ? 1 : 0 if defined $text && !(ref $save eq 'HASH' && $save->{native}) && _left_out($text);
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
    my $chars = $s && $s->{native} ? (native_text($s->{normalized}))[0] : $text;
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
# - a blocked word counts as in-progress while a step can run: one marked
#   todo that names no gate, ask, pending answer, wait or needed approval, or Step 1 set with
#   `Gate: none` (Step 1 itself naming none of them). No step with no wait mark reads more held
#   on a job, or freer, than on release-0.1.1b (lane.ts
#   `holdOf`): a step 0.1.1b reads held ($HELD_RE, unchanged) is held on the user, a wait on a
#   job too (`Wait for the timer notification, then reply`: a known limit of 0.1.1); a step it
#   reads free is held on a job only when a job trigger leads it (`On the timer notification,
#   reply …`, `when CI finishes, …`, `After the run, commit`; lane.ts `JOB_RE`) and no person,
#   pronoun or person's say stands anywhere in it. A job hold is not a step that can run: the
#   copy is taken with no result in, so it stays blocked (only the session's result turn reads
#   it working). A wait mark (`· waits: job` or `· waits: you`, after any separator a step
#   mark takes; lane.ts `WAITS_SRC`) leads the wording: either holds the step (a mark never
#   makes one free; `waits: job` holds a step whose words wait on a person on the job, unless
#   it is gated), an item with
#   one and no step mark read is to do, and the mark of the first Next steps item not done
#   (Step 1's item), while it is to do, holds Step 1 under `Gate: none`. The form's placeholder
#   copied as it stands (`waits: job|you`) is no mark.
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
# todo` holds the step), inside brackets too (it can only hold a step, never free one).
my $WAITS_RE = qr/(?:·|•|—|–|:|\(|$JS_SPACE--?)$JS_SPACE*waits:$JS_SPACE*(job|you)\b(?!$JS_SPACE*[|\/])/iaa;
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

# What holds a step (lane.ts `holdOf`): 'user', 'job', or undef when it can run. Held on the
# user where release-0.1.1b reads it held ($HELD_RE on the step as it is); else on a job when a
# job trigger leads it and no user-wins word stands in it; else free, as on 0.1.1b.
sub _hold_of {
    my ($text) = @_;
    my $w = _waits_of($text);
    return $w if defined $w;
    return 'user' if $text =~ $HELD_RE;
    $text =~ s/$JS_SPACE/ /g;
    (my $u = $text) =~ s/$OWN_REPLY_RE/$1$2/g;
    return $text =~ $JOB_RE && $u !~ $USER_WINS_RE ? 'job' : undef;
}

# The hold a step's wait marks give (lane.ts `waitsOf`): 'user' when one says `you`, 'job' when
# they say `job` and the step is not gated, else undef.
sub _waits_of {
    my ($item) = @_;
    my @marks = map { lc } $item =~ /$WAITS_RE/g;
    return undef unless @marks;
    my $you = grep { $_ eq 'you' } @marks;
    return $you || $item =~ $GATED_RE ? 'user' : 'job';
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

sub copy_status {
    my ($body) = @_;
    my $t = $body // '';
    utf8::decode($t) unless utf8::is_utf8($t);
    my (undef, @resume) = _section($t, 'resume here');
    my $where = join("\n", @resume);
    $where = $t if $where eq '';
    my ($w) = $where =~ /^\s*Status:\s*([a-z][a-z-]*)/m;
    return 'in-progress' unless defined $w;
    my ($s1) = $where =~ /^\s*Step 1:[ \t]*(.*)$/m;
    my $step = defined $s1 ? _trim($s1) : '';
    my $step1 = $step eq '' ? 'missing' : $step =~ /\A`?none\b/i ? 'none' : $step =~ /\|\s*proposed\s*\z/ ? 'proposed' : 'set';
    my ($g) = $where =~ /^\s*Gate:[ \t]*([^·\n]*)/m;
    $g = defined $g ? _trim($g) : '';
    (my $cmd = $step) =~ s/\s+—\s+for\s+".*\z//;
    my ($listed, @next) = _section($t, 'next steps');
    my @list = _items(@next);
    my ($first) = grep { (_last_mark($_) // '') ne 'done' } @list;
    my $mark1 = defined $first && (_last_mark($first) // '') eq 'todo' ? _waits_of($first) : undef;
    my $gate = $g eq '' ? 'missing' : ($g =~ /\A`?none\b/i && !defined($mark1 // _hold_of($cmd))) ? 'none' : 'set';
    my ($todo, $unmarked, $free) = (0, 0, 0);
    for my $item (@list) {
        my $m = _last_mark($item);
        if (!defined $m) { $unmarked++ }
        elsif ($m eq 'todo') { $todo++; $free++ unless defined _hold_of($item) }
    }
    if ($w eq 'finished' || $w eq 'done') {
        return 'in-progress' unless $listed && $todo == 0 && $unmarked == 0 && join("\n", @next) !~ /\bsee handoff\b/i;
        return $step1 eq 'none' || $step1 eq 'proposed' ? 'completed' : 'in-progress';
    }
    if ($w =~ /\A(?:hard-blocked|soft-blocked|blocked|waiting-owner|waiting-job)\z/) {
        return 'in-progress' if $free > 0 || ($step1 eq 'set' && $gate eq 'none');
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
    my %ret = (verdict => $verdict, id6 => $id6, sha256 => $s->{sha256}, line1 => $vline, nonce => $nonce,
               ($s->{native} ? (native => 1) : ()));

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
    my $messages;
    if ($s->{native}) {
        ($body, my $what) = native_text($body);
        my $head = native_head_sha($s->{normalized});
        $messages = "$NATIVE_LEFT{$what}; sha256 $s->{sha256} (the full summary, in the transcript)"
                  . (defined $head ? "; $NATIVE_HEAD_SHA $head" : '');
    }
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
                if ($same && defined $esha && ($esha eq $s->{sha256} || ($s->{native} && native_held($existing, $s, 1)))) {
                    return { kind => 'exists', path => $existing, match => 1, fm => $efm, sha => $esha };
                }
                if (!$same || $cur =~ /^h/) { $cur = $id6 . '-' . ($try + 1); next }
                return { kind => 'exists', path => $existing, match => 0, fm => $efm, sha => $esha };
            }
            my $seq = $scope eq 'unknown' ? undef : _seq($dir, $sid8, $actor_tag);
            # a late save (reconcile, from a stash) may come after a newer copy: no carry then
            my $lg = $a{late} || $scope ne 'main' || $s->{native} ? undef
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
                status              => ($s->{native} ? 'in-progress' : copy_status($body)),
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
                (defined $messages ? (user_messages => $messages) : ()),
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
