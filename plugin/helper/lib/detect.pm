package detect;
# lib/detect.pm: marker/sentinel detector, normalized body and verdict.
# Grammar and headings come from the spec literals.
#
# Normalized body: strip the head parts (a `This session is being continued…`
# line, a <tools-used-before-summary>…</tools-used-before-summary> block, a closed
# <analysis>…</analysis> block (a PostCompact compact_summary keeps it, 2.1.309), a
# closed <system-reminder>…</system-reminder> block (the installed message wraps the
# tools-used block in it, 2.1.311), in an installed message Claude Code's own notes before or after
# its first line (_skip_notes), a `Summary:` line, a `<summary>` tag, and blank
# lines between them), cut before the first `</summary>` when present, else cut installed-message trailers
# (spec `copy_trailers`, canary-baseline `copy_trailers`), trim trailing blank
# lines. Sentinel after the close tag: when the first non-blank
# text after `</summary>` (the rest of that line, else the next non-blank line) matches
# `sentinel_re`, that line is appended as the body's last line and the lines after it
# follow as trailers (listed ones cut, never the moved sentinel); any other first line
# keeps everything after the tag outside the body. Then trim trailing blank
# lines; line ends `\n`; the body lines joined by `\n` plus one final `\n`
# (empty body: empty string), the reading of tests/fixtures/summaries/expected.tsv
# and hooks/lib/normalize.ts. Marker: anchored grammar in the first 5 body lines (marker_re on any
# of them first, else marker_scopeless_re: the marker without a valid s= field, MK-01).
# Sentinel: the summary's own closing line (the marker's nonce) wherever it stands (closing_line),
# whatever follows it; without one, any other sentinel in the last 3 non-blank lines (reported only).
use strict;
use warnings;
use utf8;

our @TRAILERS;
our $TRAILERS_LOADED;
sub _trailers {
    return @TRAILERS if $TRAILERS_LOADED;
    $TRAILERS_LOADED = 1;
    my @src = spec::list('copy_trailers');
    my $raw = util::read_file(ctx::asset_path('canary-baseline.json'));
    my $b = defined $raw ? eval { jsonc::decode($raw) } : undef;
    push @src, @{ $b->{copy_trailers} } if ref $b eq 'HASH' && ref $b->{copy_trailers} eq 'ARRAY';
    for my $t (@src) {
        my $s = ref $t eq 'HASH' ? $t->{re} : $t;
        next unless defined $s && $s ne '';
        my $re = eval { qr/$s/ } or next;
        push @TRAILERS, $re;
    }
    return @TRAILERS;
}

sub _chars {
    my ($t) = @_;
    $t = '' unless defined $t;
    if (!utf8::is_utf8($t)) { my $c = $t; $t = $c if utf8::decode($c) }
    return $t;
}

# A self-closing tag alone on its line: how Claude Code opens a note of its own around a summary,
# whatever the tag's name.
our $NOTE_TAG = qr{^<[A-Za-z][A-Za-z0-9_-]*(?:[ \t][^<>]*)?/>[ \t]*$};

# A line the head may go on with after a note: another head part, or the marker.
sub _head_part {
    my ($x) = @_;
    return $x =~ /^This session is being continued/ || $x =~ /^\s*<(?:tools-used-before-summary|analysis|system-reminder)>/
        || $x =~ /^\s*Summary:\s*$/ || $x =~ /^<summary>/ || $x =~ /^\x{27ea}/ ? 1 : 0;
}

# _skip_notes(lines, i) -> the index after the run of Claude Code's notes at i (each a tag line and the
# one line of text under it, blank lines between them) when a head part or the marker follows it,
# else i: a tag line the summary itself starts with stays body.
sub _skip_notes {
    my ($l, $i) = @_;
    my $k = $i;
    while (1) {
        $k++ while $k < @$l && $l->[$k] =~ /^\s*$/;
        return $i if $k >= @$l;
        return ($k > $i && _head_part($l->[$k])) ? $k : $i if $l->[$k] !~ $NOTE_TAG;
        $k++;
        $k++ if $k < @$l && $l->[$k] =~ /\S/ && $l->[$k] !~ $NOTE_TAG && !_head_part($l->[$k]);
    }
}

# normalize(text) -> (\@body_lines, $normalized, $moved, $left): $moved = the body index of a sentinel
# moved from after `</summary>`, else undef; $left = 1 when text after `</summary>` stayed outside the
# body (no copy holds it: copies::drop_stash), else 0
sub normalize {
    my ($text) = @_;
    $text = _chars($text);
    $text =~ s/\r\n?/\n/g;
    my @l = split /\n/, $text, -1;
    # Notes are read as head parts only in an installed message, up to its `Summary:` line or
    # `<summary>` tag: Claude Code writes none in the text a PostCompact hook gets.
    my $i = _skip_notes(\@l, 0);
    $i = 0 unless $i < @l && $l[$i] =~ /^This session is being continued/;
    my $installed = 0;
    while ($i < @l) {
        my $x = $l[$i];
        if ($x =~ /^\s*$/) { $i++; next }
        if ($x =~ /^This session is being continued/) { $installed = 1; $i++; next }
        if ($installed && $x =~ $NOTE_TAG) {
            my $k = _skip_notes(\@l, $i);
            last if $k == $i;
            $i = $k;
            next;
        }
        if ($x =~ /^\s*<tools-used-before-summary>/) {
            while ($i < @l && $l[$i] !~ m{</tools-used-before-summary>}) { $i++ }
            $i++;
            next;
        }
        # The summarizer's scratch block that a PostCompact compact_summary keeps before
        # <summary> (seen on Claude Code 2.1.309); an unclosed one is body.
        if ($x =~ /^\s*<analysis>/) {
            my $j = $i;
            $j++ while $j < @l && $l[$j] !~ m{</analysis>};
            last if $j >= @l;
            $i = $j + 1;
            next;
        }
        # The reminder block the installed message wraps the tools-used block in (seen on Claude
        # Code 2.1.311); an unclosed one is body.
        if ($x =~ /^\s*<system-reminder>/) {
            my $j = $i;
            $j++ while $j < @l && $l[$j] !~ m{</system-reminder>};
            last if $j >= @l;
            $i = $j + 1;
            next;
        }
        if ($x =~ /^\s*Summary:\s*$/) { $installed = 0; $i++; next }
        if ($x =~ /^\s*<summary>(.*)$/) {
            $installed = 0;
            my $rest = $1;
            if ($rest =~ /\S/) { $l[$i] = $rest; last }
            $i++;
            next;
        }
        last;
    }
    my @b = @l[$i .. $#l];
    my ($cut, $moved);
    my $left = 0;
    for (my $j = 0; $j <= $#b; $j++) {
        if ($b[$j] =~ m{^(.*?)</summary>(.*)$}) {
            my ($before, $tail) = ($1, $2);
            my @after = (($tail =~ /\S/ ? ($tail) : ()), @b[$j + 1 .. $#b]);
            shift @after while @after && $after[0] =~ /^\s*$/;
            $cut = 1;
            splice(@b, $j);
            push @b, $before if $before =~ /\S/;
            if (@after && _rstrip($after[0]) =~ spec::re('sentinel_re')) {
                pop @b while @b && $b[-1] =~ /^\s*$/;
                $moved = scalar @b;
                push @b, @after;
            } elsif (@after) {
                $left = 1;
            }
            last;
        }
    }
    _cut_trailers(\@b, 0) if !$cut;
    _cut_trailers(\@b, $moved + 1) if defined $moved;
    pop @b while @b && $b[-1] =~ /^\s*$/;
    return (\@b, @b ? join("\n", @b) . "\n" : '', $moved, $left);
}

# Cut listed installed-message trailers from the end of the body, never at or above index keep.
sub _cut_trailers {
    my ($b, $keep) = @_;
    my @tr = _trailers() or return;
    my $j = $#$b;
    while ($j >= $keep) {
        if ($b->[$j] =~ /^\s*$/) { $j--; next }
        last unless grep { $b->[$j] =~ $_ } @tr;
        splice(@$b, $j);
        $j--;
    }
}

sub _rstrip { my $s = $_[0]; $s =~ s/\s+$//; return $s }

# scan(text [, scopeless => 0]) -> {lines, normalized, sha256, marker_line, nonce, scope,
#   scope_missing, sentinel_from_end, sentinel_nonce, sentinel_place (inside | after-close | undef),
#   has_main_heading, chars, unclosed (see unclosed)}
# MK-01: when no line of the window matches marker_re, the first line that matches
# marker_scopeless_re is the marker the model wrote without a valid s= field: nonce set, scope
# undef, scope_missing 1. A whole marker anywhere in the window comes first. The scope is
# the caller's proof (summary() fills it from its context), never the text's. scopeless => 0 reads
# the full grammar only (a handoff file, whose marker code writes whole). For such a marker,
# unclosed is the main sections' reading; verdict() reads the body again for the proven scope.
sub scan {
    my ($text, %o) = @_;
    my ($b, $norm, $moved) = normalize($text);
    my $mre = $o{mre} // spec::re('marker_re');
    my $sre = $o{sre} // spec::re('sentinel_re');
    my $lre = exists $o{lre} ? $o{lre}
            : (($o{scopeless} // 1) && spec::has('marker_scopeless_re')) ? spec::re('marker_scopeless_re') : undef;
    my %r = (lines => $b, normalized => $norm, chars => length($norm));
    my $n = @$b < 5 ? scalar @$b : 5;
    my @win = map { _rstrip($b->[$_]) } 0 .. $n - 1;
    for my $j (0 .. $#win) {
        next unless $win[$j] =~ $mre;
        @r{qw(marker_line nonce scope)} = ($j + 1, $1, $2);
        last;
    }
    # Only when no line of the window holds a whole marker: a stray line without s= above the
    # whole one never wins.
    if ($lre && !defined $r{marker_line}) {
        for my $j (0 .. $#win) {
            next unless $win[$j] =~ $lre;
            @r{qw(marker_line nonce scope_missing)} = ($j + 1, $1, 1);
            last;
        }
    }
    my $at = defined $r{nonce} ? closing_line($b, $r{nonce}, $r{marker_line}, $sre) : undef;
    my $k = 0;
    for (my $j = $#$b; $j >= 0 && (defined $at || $k < 3); $j--) {
        next if $b->[$j] =~ /^\s*$/;
        $k++;
        my $n = defined $at ? ($j == $at ? $r{nonce} : undef) : _rstrip($b->[$j]) =~ $sre ? $1 : undef;
        if (defined $n && (defined $at || !defined $r{nonce} || $n ne $r{nonce})) {
            @r{qw(sentinel_from_end sentinel_nonce)} = ($k, $n);
            $r{sentinel_place} = (defined $moved && $j == $moved) ? 'after-close' : 'inside';
            last;
        }
    }
    $r{unclosed} = unclosed($b, $r{scope}, $sre);
    my @heads = spec::list('sections_main');
    my $first = $heads[0];
    if (defined $first) {
        $r{has_main_heading} = (grep { index($_, $first) == 0 } @$b) ? 1 : 0;
    }
    return \%r;
}

# scan_native(text) -> the scan of a summary in Claude Code's own form (summary_form native): the
# normalized body and its size alone. No marker, closing line, section or Status of the plugin's is
# read in it, whatever it repeats of an earlier summary. `native` travels with the scan: the verdict
# goes by it, and no text of it is saved (copies::ours). The summary is what the first `<summary>` tag opens: the
# model's scratch <analysis> before it, which can quote every message, and a sentence before either are
# not part of it. An installed message has neither tag of its own, so one in it is a quote.
sub scan_native {
    my ($text) = @_;
    $text = _chars($text);
    my ($tag, $at) = $text =~ /^[ \t]*<(analysis|summary)>/m ? ($1, $-[0]) : ();
    if (defined $tag && substr($text, 0, $at) !~ /^This session is being continued/m) {
        # its own end is the one the summary follows: the scratch text may quote a tag
        if ($tag eq 'summary') { substr($text, 0, $at) = '' }
        elsif (substr($text, $at) =~ m{</analysis>\s*(?=<summary>)}) { substr($text, 0, $at + $+[0]) = '' }
        elsif (substr($text, $at) =~ /^[ \t]*<summary>/m) { substr($text, 0, $at + $-[0]) = '' }
        elsif (substr($text, $at) =~ m{</analysis>}) { substr($text, $at, $+[0]) = '' }
    }
    my ($b, $norm) = normalize($text);
    return { lines => $b, normalized => $norm, chars => length($norm), native => 1 };
}

# closing_line(lines, nonce, marker_line, sentinel_re) -> the index of the summary's own closing line,
# or undef: the last line after the marker in the sentinel grammar with the marker's nonce that ends
# the body. What follows it is not judged, so nothing Claude Code or the model adds there makes a
# complete summary read as cut. A copy of the line quoted inside the body is not its end: a section
# heading of the spec follows it, or it is a quote in a code fence that closes after it
# (_quoted_in_fence).
our $FENCE = qr/^[ \t]*(?:```|~~~)/;
sub closing_line {
    my ($b, $nonce, $marker_line, $sre) = @_;
    my @heads = (spec::list('sections_main'), spec::list('sections_subagent'));
    my $after = 0;
    for (my $j = $#$b; $j >= $marker_line; $j--) {
        my $x = $b->[$j];
        return undef if grep { index($x, $_) == 0 } @heads;
        $after = 1 if $x =~ $FENCE;
        next unless _rstrip($x) =~ $sre && $1 eq $nonce;
        my $n = grep { $_ =~ $FENCE } @$b[$marker_line .. $j - 1];
        return $j if !$after || $n % 2 == 0 || !_quoted_in_fence($b, $marker_line, $j, \@heads);
    }
    return undef;
}

# _quoted_in_fence(lines, marker_line, at, heads) -> 1 when the closing line at `at`, in a code fence
# that closes after it, is only a quote: text of the summary's own follows (past the fence's end; not a
# line Claude Code adds), or the sections `unclosed_required` lists, for neither form, are complete
# before it. A heading in a fence is quoted too and does not count; a fence opened before the first
# heading holds the whole summary, so its headings do. Else 0: the model put its own closing line in a
# fence.
sub _quoted_in_fence {
    my ($b, $marker_line, $at, $heads) = @_;
    my $is_head = sub { my $x = $_[0]; return (grep { index($x, $_) == 0 } @$heads) ? 1 : 0 };
    my @after = grep { /\S/ } @$b[$at + 1 .. $#$b];
    shift @after if @after && $after[0] =~ $FENCE;
    return 1 if @after && !_engine_line($after[0]);
    my ($seen, $fenced, @own) = (0, 0);
    for my $x (@$b[$marker_line .. $at - 1]) {
        $seen ||= $is_head->($x);
        next unless $seen;
        if ($x =~ $FENCE) { $fenced = !$fenced; next }
        push @own, $x unless $fenced && $is_head->($x);
    }
    return (_sections_complete(\@own, 'main') || _sections_complete(\@own, 'sub')) ? 0 : 1;
}

# A line Claude Code adds after a summary: a note's tag line or a listed trailer.
sub _engine_line {
    my ($x) = @_;
    return 1 if $x =~ $NOTE_TAG;
    return (grep { my $t = $_; $x =~ /$t/ } spec::list('copy_trailers')) ? 1 : 0;
}

# unclosed(lines, scope, sentinel_re) -> 1 when no body line is in the sentinel grammar (any
# nonce) and the body holds every section the spec's `unclosed_required` lists for the marker's
# scope (sub, else main), in that order, with text of its own under the last, not a line Claude Code
# adds after a summary (or text after a colon on its heading line, as in `## Next steps: 1. ...`): a summary complete
# but for its closing line (0.1.3: 3 of 77 saved summaries, each complete through Next steps);
# else 0
sub unclosed {
    my ($b, $scope, $sre) = @_;
    return 0 if grep { _rstrip($_) =~ $sre } @$b;
    return _sections_complete($b, $scope);
}

# The sections part of unclosed(): every required one there, in order, with text of its own under the last.
sub _sections_complete {
    my ($b, $scope) = @_;
    my $req = spec::has('unclosed_required') ? spec::get('unclosed_required') : undef;
    my $heads = ref $req eq 'HASH' ? $req->{ ($scope // '') eq 'sub' ? 'sub' : 'main' } : undef;
    return 0 unless ref $heads eq 'ARRAY' && @$heads;
    my $j = 0;
    for my $h (@$heads) {
        $j++ while $j < @$b && index($b->[$j], $h) != 0;
        return 0 if $j >= @$b;
        $j++;
    }
    return 1 if substr($b->[$j - 1], length $heads->[-1]) =~ /:\s*\S/;
    my ($first) = grep { /\S/ } @$b[$j .. $#$b];
    return defined $first && !_engine_line($first) ? 1 : 0;
}

# alias_scan(text, name) -> scan() with the marker and sentinel grammar written under a former
# plugin name (a read-only alias): the spec's marker_re and
# sentinel_re with the plugin name replaced by `name`. undef when the name is not a plain lower-case
# word or the grammar does not hold the plugin name. Read-only: nothing writes this grammar. The full
# grammar only (no marker_scopeless_re): the alias reads handoff files, whose marker code writes whole.
sub alias_scan {
    my ($text, $name) = @_;
    return undef unless defined $name && !ref $name && $name =~ /\A[a-z0-9][a-z0-9-]{0,63}\z/;
    my $brand = ctx::brand();
    return undef unless defined $brand && $brand ne '' && $brand ne $name;
    my %re;
    for my $k (qw(marker_re sentinel_re)) {
        my $src = spec::get($k);
        return undef if ref $src;
        my $i = index($src, $brand);
        return undef if $i < 0;
        substr($src, $i, length $brand) = quotemeta $name;
        $re{$k} = eval { qr/$src/ } or return undef;
    }
    return scan($text, mre => $re{marker_re}, sre => $re{sentinel_re}, lre => undef);
}

# acuity(scan) -> the Acuity word of a shaped summary (spec acuity_re), or -
our $ACUITY_RE = '(?:^|· )Acuity: (stable|watch|unstable)\b';
sub acuity {
    my ($s) = @_;
    return '-' if $s->{native};
    my $re = spec::has('acuity_re') ? spec::re('acuity_re') : do { my $x = $ACUITY_RE; qr/$x/ };
    for my $l (@{ $s->{lines} || [] }) { return $1 if $l =~ $re }
    return '-';
}

# verdict(scan, %ctx) -> verdict string (first match of the verdict table)
#   ctx: precomputed (bool), scope (main|sub|unknown), dispatch_nonce (expected),
#        marker_has_record (0 = our marker without any dispatch record),
#        marker_earlier (1 = the marker's nonce belongs to an earlier dispatch)
sub verdict {
    my ($s, %c) = @_;
    return $s->{verdict} if $s->{stub} && defined $s->{verdict};    # the mod judged the text itself
    return ($s->{stub} ? !$s->{empty} : $s->{normalized} =~ /\S/) ? 'native' : 'unshaped' if $s->{native};
    my $m = defined $s->{nonce};
    return 'stale' if $c{precomputed};
    if ($m) {
        return 'stale' if defined $c{marker_has_record} && !$c{marker_has_record};
        return 'stale' if $c{marker_earlier};
        return 'stale' if defined $c{dispatch_nonce} && $c{dispatch_nonce} ne $s->{nonce};
    }
    my $scope = $c{scope} // 'unknown';
    # A marker without its s= field (MK-01) has no scope of its own to leak; the heading still can.
    my $ms = $s->{scope} // '';
    if ($scope eq 'sub' && (($m && $ms eq 'main') || $s->{has_main_heading})) { return 'scope-leak' }
    if ($scope eq 'main' && $m && $ms eq 'sub') { return 'scope-leak' }
    return 'unshaped' unless $m;
    unless (defined $s->{sentinel_nonce} && $s->{sentinel_nonce} eq $s->{nonce}) {
        # A marker without its s= field (MK-01) reads ok-unclosed by the sections of the scope
        # the caller proved, as a whole marker of that scope would; scan() had none to read by.
        my $unc = $s->{scope_missing}
                ? unclosed($s->{lines} || [], $s->{scope} // $scope, spec::re('sentinel_re'))
                : $s->{unclosed};
        return $unc ? 'ok-unclosed' : 'truncated';
    }
    return 'ok-trailer' if $s->{sentinel_from_end} > 1;
    return 'ok';
}

# summary(text, \%ctx) -> {verdict, marker_line, sentinel_from_end, nonce, scope, normalized, sha256, ...}
#   ctx: verdict()'s keys, plus scopeless => 0 (scan()'s option). A marker without its s= field
#   takes ctx scope when that is a proven main or sub (MK-01), else its scope stays undef.
sub summary {
    my ($text, $dispatch) = @_;
    my %c = ref $dispatch eq 'HASH' ? %$dispatch : ();
    $c{dispatch_nonce} = $c{nonce} if exists $c{nonce} && !exists $c{dispatch_nonce};
    my $s = scan($text, scopeless => $c{scopeless} // 1);
    $s->{scope} = $c{scope} if $s->{scope_missing} && defined $c{scope} && $c{scope} =~ /\A(?:main|sub)\z/;
    $s->{verdict} = verdict($s, %c);
    $s->{sha256} = sha::hex256($s->{normalized});
    return $s;
}

sub verdict_line {
    my ($s, $v) = @_;
    return sprintf('VERDICT %s marker_line=%s sentinel_from_end=%s', $v // $s->{verdict},
                   $s->{marker_line} // '-', $s->{sentinel_from_end} // '-');
}

# instructions(text, sid [, watch]) -> {found, nonce, scope, has_record}
# Unanchored search; the last match counts; ours only with a dispatch record.
sub instructions {
    my ($text, $sid, $watch) = @_;
    $watch //= rc::watch();
    my $re = spec::re('instr_marker_re');
    my %r = (found => 0, has_record => 0);
    return \%r unless defined $text && !ref $text && $text ne '';
    $text = _chars($text);
    my ($nonce, $scope);
    while ($text =~ /$re/g) { ($nonce, $scope) = ($1, $2) }
    return \%r unless defined $nonce;
    $r{found} = 1;
    $r{nonce} = $nonce;
    $r{scope} = $scope;
    $r{has_record} = (defined $watch && defined $sid && -e "$watch/$sid/dispatch/$nonce.json") ? 1 : 0;
    return \%r;
}

# C4 shape class
sub shape_class {
    my ($s) = @_;
    return $s->{shape} if defined $s->{shape};
    return 'ours' if defined $s->{nonce};
    my $b = $s->{lines} || [];
    return 'numbered' if grep { /^\s*1\.\s+Primary Request/ } @$b;
    return 'headings' if grep { /^#{1,3} / } @$b;
    return 'prose';
}

# check_tokens(scan) -> fabricated_check_tokens of its text; 0 in Claude Code's own form, where none is ours
sub check_tokens { my ($s) = @_; return $s->{native} ? 0 : $s->{check_tokens} // fabricated_check_tokens($s->{normalized}) }

sub fabricated_check_tokens {
    my ($norm) = @_;
    my $n = 0;
    $n++ while $norm =~ /checked \d\d:\d\d/g;
    $n++ while $norm =~ /\[verified /g;
    return $n;
}

1;
