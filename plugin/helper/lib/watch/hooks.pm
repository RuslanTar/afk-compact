package watch::hooks;
# lib/watch/hooks.pm: rows written at hook time (the precompact and postcompact
# field lists). Nothing here prints: PreCompact stdout would
# become summarizer instructions. The `stop_failure` and
# `permission_denied` rows have one writer, core's `hook`;
# the watcher reads them and writes neither.
use strict;
use warnings;
use utf8;
use watch::ctx;
use watch::io;
use watch::json;
use watch::rows;
use watch::shape;
use watch::spec;

my $OPEN = "\xe2\x9f\xaa";    # U+27EA, the marker bracket
my $CLOSE = "\xe2\x9f\xab";   # U+27EB

sub _nonce_ok { return defined $_[0] && $_[0] =~ /\A[0-9a-f]{8}\z/ }

sub dispatch_record {
    my ($ctx, $nonce) = @_;
    return undef unless _nonce_ok($nonce);
    my $d = watch::io::read_json_file(watch::ctx::sid_dir($ctx) . "/dispatch/$nonce.json");
    return ref $d eq 'HASH' ? $d : undef;
}

sub _keyset_hash {
    my ($ctx, $payload) = @_;
    return $ctx->{keyset_hash} if defined $ctx->{keyset_hash};
    return undef unless ref $payload eq 'HASH';
    my $hex = watch::io::sha256_hex(join(',', sort keys %$payload), $ctx);
    return defined $hex ? substr($hex, 0, 8) : undef;
}

# A bracketed header line that is not ours (foreign headers never match).
sub foreign_header {
    my ($text, $spec) = @_;
    return 0 unless defined $text && index($text, $OPEN) >= 0;
    # marker_scopeless_re (MK-01): a summary marker the model wrote without its s= field is ours too
    my @ours = grep { defined } map { watch::spec::regex($spec, $_) } qw(instr_marker_re marker_re marker_scopeless_re sentinel_re);
    for my $line (split /\n/, $text) {
        next unless index($line, $OPEN) >= 0;
        my $l = $line;
        $l =~ s/$_//g for @ours;
        return 1 if $l =~ /\Q$OPEN\E[^\n]*?\Q$CLOSE\E/;
    }
    return 0;
}

# Core's PreCompact passes its detect.instructions result as `instructions`.
# ALIAS: `instr` is the older documented name; core never
# passes it. It is still read, and marked for removal after one release.
sub _ci_nonce {
    my ($ctx, $ci) = @_;
    my $in = ref $ctx->{instr} eq 'HASH' ? $ctx->{instr} : ref $ctx->{instructions} eq 'HASH' ? $ctx->{instructions} : undef;
    if ($in) {
        return _nonce_ok($in->{nonce}) ? $in->{nonce} : undef;
    }
    return undef unless defined $ci && length $ci;
    my $rx = watch::spec::regex($ctx->{spec}, 'instr_marker_re');
    return undef unless $rx;
    my $last;
    while ($ci =~ /$rx/g) { $last = $1 }
    return _nonce_ok($last) ? $last : undef;
}

# `precompact {trigger, ci_bytes, ci_has_nonce, ci_nonce, ci_foreign_header, keyset_hash}`, and
# `rec_nonce` when core named the dispatch record itself: a compaction that keeps Claude Code's own
# form has no marker in its instructions to join by.
sub pre_compact {
    my ($ctx) = @_;
    my $p = $ctx->{payload};
    my $ci = defined $p->{custom_instructions} && !ref $p->{custom_instructions} ? $p->{custom_instructions} : undef;
    my $nonce = _ci_nonce($ctx, $ci);
    watch::ctx::log_row($ctx, 'precompact', {
        trigger           => _enum($p->{trigger}, qw(manual auto)),
        ci_bytes          => defined $ci ? length($ci) : 0,
        ci_has_nonce      => watch::ctx::B(defined $nonce),
        ci_nonce          => $nonce,
        ci_foreign_header => watch::ctx::B(foreign_header($ci, $ctx->{spec})),
        (_nonce_ok($ctx->{rec_nonce}) ? (rec_nonce => $ctx->{rec_nonce}) : ()),
        keyset_hash       => _keyset_hash($ctx, $p),
    });
}

sub _enum {
    my ($v, @ok) = @_;
    return undef unless defined $v && !ref $v;
    return (grep { $_ eq $v } @ok) ? $v : 'unknown';
}

# The `copy` rows of both streams (all previous_summary reads); every other
# line is skipped before the JSON decode.
sub _copy_rows {
    my ($ctx) = @_;
    my @r;
    for my $f (watch::ctx::classic_log($ctx), watch::ctx::mod_log($ctx)) {
        push @r, @{ watch::io::read_jsonl($f, undef, qr/"ev"\s*:\s*"copy(?:_attributed)?"/) } if -f $f;
    }
    return \@r;
}

# A reconcile fill renames a `sub-unknown` copy; the
# newest `copy_attributed` row for the copy's id6 has the path that exists now.
sub _attributed_path {
    my ($rows, $id6) = @_;
    return undef unless defined $id6 && !ref $id6;
    my ($best, $bt);
    for my $r (@$rows) {
        next unless ($r->{ev} // '') eq 'copy_attributed' && ($r->{id6} // '') eq $id6;
        my $t = watch::io::parse_iso($r->{ts}) // 0;
        if (!defined $bt || $t >= $bt) { $best = $r; $bt = $t }
    }
    return $best ? $best->{rel_path} : undef;
}

sub _strip_frontmatter {
    my ($t) = @_;
    return $t unless defined $t && $t =~ /\A---\n/;
    my $i = index($t, "\n---\n", 4);
    return $i >= 0 ? substr($t, $i + 5) : $t;
}

# is_pointer(file text) -> 1 for a saved file that holds no summary text (lib/copies.pm is_pointer).
sub is_pointer {
    my ($t) = @_;
    return 0 unless defined $t && $t =~ /\A---\n/;
    my $i = index($t, "\n---\n", 4);
    return $i >= 0 && substr($t, 0, $i + 1) =~ /^summary_text: "?not saved"?$/m ? 1 : 0;
}

# A saved copy's text as the summary had it: the body without frontmatter and without the ledger
# lines the helper carried into it from the previous copy (0.1.5, frontmatter
# `ledger_carried`; watch::shape::uncarried), so A-09 still counts what the summary itself lost.
sub copy_text {
    my ($t, $spec) = @_;
    return $t unless defined $t;
    my $body = _strip_frontmatter($t);
    return $body unless $t =~ /\A---\n/;
    my $i = index($t, "\n---\n", 4);
    my $head = $i >= 0 ? substr($t, 0, $i + 1) : '';
    my ($v) = $head =~ /^ledger_carried: (.*)$/m;
    return defined $v ? watch::shape::uncarried($body, $v, $spec) : $body;
}

# The previous summary of the same chain: the newest saved copy of this
# session's same slot that holds a text (a pointer has none to compare), else the newest earlier summary
# row in the transcript.
sub previous_summary {
    my ($ctx, $is_main, $nonce, $body, $rows) = @_;
    my @saved;
    for my $r (@$rows) {
        next unless ($r->{ev} // '') eq 'copy';
        next unless ($r->{result} // '') =~ /\A(?:saved|exists|late)\z/;
        my $slot = $r->{slot} // '';
        next if $is_main ? $slot ne 'main' : $slot eq 'main';
        next if defined $nonce && defined $r->{nonce} && $r->{nonce} eq $nonce;
        push @saved, [ watch::io::parse_iso($r->{ts}) // 0, scalar @saved, $r ];
    }
    for my $s (sort { $b->[0] <=> $a->[0] || $b->[1] <=> $a->[1] } @saved) {
        my $best = $s->[2];
        my $rel = _attributed_path($rows, $best->{id6}) // $best->{rel_path} // $best->{copy_path} // $best->{path};
        if (defined $rel && !ref $rel && $rel !~ m{(?:\A|/)\.\.(?:/|\z)}) {
            my $path = $rel =~ m{\A/} ? $rel : $ctx->{root} . '/' . $rel;
            my $t = watch::io::slurp($path, 1 << 20);
            next if is_pointer($t);
            return (copy_text($t, $ctx->{spec}), 'copy') if defined $t;
        }
        last;
    }
    my $tp = $ctx->{payload}{transcript_path};
    return (undef, 'none') unless defined $tp && !ref $tp && -f $tp;
    my @cands = @{ _summary_texts($tp, 5 << 20) };
    my $probe = length($body) > 120 ? substr($body, int(length($body) / 2), 60) : $body;
    for my $t (reverse @cands) {
        next if length $probe && index($t, $probe) >= 0;
        return ($t, 'transcript');
    }
    return (undef, 'none');
}

sub _summary_texts {
    my ($path, $max) = @_;
    my @out;
    open(my $fh, '<:raw', $path) or return \@out;
    my $size = -s $fh;
    my $from = $size > $max ? $size - $max : 0;
    seek($fh, $from, 0);
    <$fh> if $from > 0;
    while (my $line = <$fh>) {
        next unless index($line, $watch::rows::SUMMARY_HEAD) >= 0;
        my $r = eval { watch::json::decode($line) } or next;
        next unless ref $r eq 'HASH' && ($r->{type} // '') eq 'user' && ref $r->{message} eq 'HASH';
        my $c = $r->{message}{content};
        my $t = !ref $c ? $c : join('', map { ref $_ eq 'HASH' && defined $_->{text} ? $_->{text} : '' } @{ ref $c eq 'ARRAY' ? $c : [] });
        push @out, $t if defined $t && index($t, $watch::rows::SUMMARY_HEAD) == 0;
        shift @out if @out > 3;
    }
    close $fh;
    return \@out;
}

# Did the mod write its liveness file in this turn,
# from this process? Core's answer wins when it passes one.
sub mod_alive_this_turn {
    my ($ctx) = @_;
    return $ctx->{mod_alive_this_turn} ? 1 : 0 if exists $ctx->{mod_alive_this_turn};
    my $alive = watch::io::read_json_file(watch::ctx::sid_dir($ctx) . '/mod-alive.json');
    return 0 unless ref $alive eq 'HASH';
    if (defined $ctx->{pid} && defined $alive->{pid}) {
        return 0 unless $alive->{pid} == $ctx->{pid};
        require "identity.pm" unless defined &identity::same_start;
        return 0 if defined $ctx->{pid_lstart} && defined $alive->{pid_lstart}
                    && !identity::same_start("$ctx->{pid_lstart}", "$alive->{pid_lstart}");
    }
    # The mod's turn_id is the `turn.start` turnId, minted per turn; the
    # payload's prompt_id is a different id. Equal ids prove it; different ids
    # prove nothing, so the time test below decides.
    my $pid_prompt = $ctx->{payload}{prompt_id};
    if (defined $alive->{turn_id} && defined $pid_prompt && !ref $pid_prompt) {
        return 1 if "$alive->{turn_id}" eq "$pid_prompt";
    }
    my $at = watch::io::parse_iso($alive->{ts});
    return 0 unless defined $at;
    my $rows = watch::rows::tail_rows($ctx->{payload}{transcript_path}, 1 << 20, $ctx->{brand}, []);
    my ($start) = map { $_->{ts} } grep { ($_->{kind} // '') =~ /\A(?:prompt|continue)\z/ && defined $_->{ts} } reverse @$rows;
    return 0 unless defined $start;
    return $at >= $start - 2 ? 1 : 0;
}

# The detector result for compact_summary. Core's PostCompact passes its own
# result: the detect.summary fields (nonce, the marker's scope, normalized,
# marker_line, sentinel_from_end) under `scan`, and its final verdict on top.
# ALIAS: a flat `detect` (the detect.summary fields with no `scan`) is the
# older documented form; core never passes it. Still read; marked for removal after one release.
sub _detect {
    my ($ctx) = @_;
    my $d = $ctx->{detect};
    return undef unless ref $d eq 'HASH';
    return $d unless ref $d->{scan} eq 'HASH';
    my %m = %{ $d->{scan} };
    $m{verdict} = $d->{verdict} if defined $d->{verdict};
    return \%m;
}

# printed_stamps(ctx) -> [the whole stamps the helper printed in this session for the model to copy]: `checked_at`
# of each handoff stage of this very session (settings.json) and the times `begin` and `stamp` printed for it
# later (stamps.log, `<ISO time>\t<stamp>`), in <root>/<repo>/<bucket>/.staging/<sid8>-<nonce>/, and the session's own
# stamps.log in its watch folder: what `measure`, the checkpoint and the resume block printed. Only these files,
# which the helper writes itself; never the transcript or the summary.
sub printed_stamps {
    my ($ctx) = @_;
    my ($root, $sid) = ($ctx->{root}, $ctx->{sid});
    my %t;
    my $note = sub { for my $l (split /\n/, $_[0] // '') { my (undef, $shown) = split /\t/, $l, 2; $t{$shown} = 1 if defined $shown } };
    my $own = watch::ctx::sid_dir($ctx);
    $note->(watch::io::slurp("$own/stamps.log", 1 << 20)) if defined $own;
    return [ sort keys %t ] unless defined $root && defined $sid && length $sid >= 8;
    my $pre = lc(substr($sid, 0, 8)) . '-';
    for my $repo (grep { !/\A\./ } watch::io::list_dir($root)) {
        for my $b (grep { !/\A\./ } watch::io::list_dir("$root/$repo")) {
            my $dir = "$root/$repo/$b/.staging";
            for my $e (grep { index($_, $pre) == 0 } watch::io::list_dir($dir)) {
                my $s = watch::io::read_json_file("$dir/$e/settings.json");
                next unless ref $s eq 'HASH' && defined $s->{session_id} && $s->{session_id} eq $sid;
                $t{ $s->{checked_at} } = 1 if defined $s->{checked_at} && !ref $s->{checked_at};
                $note->(watch::io::slurp("$dir/$e/stamps.log", 1 << 20));
            }
        }
    }
    return [ sort keys %t ];
}

# `postcompact` with the shape metrics of compact_summary.
sub post_compact {
    my ($ctx) = @_;
    my $p = $ctx->{payload};
    my $text = defined $p->{compact_summary} && !ref $p->{compact_summary} ? $p->{compact_summary} : '';
    my $det = _detect($ctx);
    if (!$det && defined &detect::summary) {
        my $d = eval { local $SIG{__DIE__}; detect::summary($text, $ctx->{dispatch}) };
        $det = $d if ref $d eq 'HASH';
    }
    $det ||= {};
    my $body = defined $det->{normalized} ? $det->{normalized} : $text;
    my $nonce = _nonce_ok($det->{nonce}) ? $det->{nonce} : undef;
    # A summary in Claude Code's own form (the scan's `native`): its record's nonce comes from core, and
    # nothing of the plugin's form is read in it (headings, ledger, check marks, a new shape).
    my $native = $det->{native} ? 1 : 0;
    my $rec_nonce = ref $ctx->{detect} eq 'HASH' && _nonce_ok($ctx->{detect}{rec_nonce}) ? $ctx->{detect}{rec_nonce} : undef;
    my $disp = ref $ctx->{dispatch} eq 'HASH' ? $ctx->{dispatch} : dispatch_record($ctx, $rec_nonce // $nonce);
    my $scope = $det->{scope};
    my $is_main;
    if ($disp && defined $disp->{agent_id}) { $is_main = 0 }
    elsif (defined $scope && $scope eq 'sub') { $is_main = 0 }
    elsif (defined $scope && $scope =~ /\A(?:main|manual)\z/) { $is_main = 1 }
    else { $is_main = _looks_main($body, $ctx->{spec}) }
    my @tags = ref $disp eq 'HASH' && ref $disp->{tags} eq 'ARRAY' ? @{ $disp->{tags} } : ();
    my $measured = grep { $_ eq 'measured' } @tags;
    # the measured block's stamps (the first is the row's `measured_stamp`).
    my @stamps;
    if ($measured && $nonce) {
        my $cp = watch::io::read_json_file(watch::ctx::sid_dir($ctx) . "/checkpoint/$nonce.json");
        @stamps = watch::shape::measured_stamps($cp->{measured_block}, $ctx->{spec}) if ref $cp eq 'HASH';
    }
    my $printed = $body =~ /\bchecked |\[verified / ? printed_stamps($ctx) : [];
    my $rows = _copy_rows($ctx);
    my ($prev, $src) = $native ? (undef, 'none') : previous_summary($ctx, $is_main, $nonce, $body, $rows);
    my $m = watch::shape::metrics(body => $body, spec => $ctx->{spec}, is_main => $is_main,
                                  measured => $measured, measured_stamps => \@stamps, printed => $printed,
                                  day => watch::io::local_date($ctx->{now}), prev => $prev, prev_src => $src);
    my $verdict = $det->{verdict};
    my ($fp, $fp_new);
    if (!$native && !defined $nonce && (!defined $verdict || $verdict eq 'unshaped')) {
        $fp = watch::shape::arm_fp($body, $ctx);
        $fp_new = $fp ? watch::io::excl_create($ctx->{watch} . "/fingerprints/$fp.seen", '') : 0;
    }
    my $hits = $ctx->{secret_hits};
    if (!defined $hits && defined &secrets::scan) {
        my $s = eval { local $SIG{__DIE__}; secrets::scan($text) };
        $hits = [ map { ref $_ eq 'HASH' ? $_->{rule} : $_ } @$s ] if ref $s eq 'ARRAY';
    }
    $hits = [ grep { defined && !ref && /\A[A-Za-z0-9_.:-]{1,40}\z/ } @{ $hits || [] } ];
    my %seen;
    $hits = [ grep { !$seen{$_}++ } @$hits ];
    watch::ctx::log_row($ctx, 'postcompact', {
        trigger                 => _enum($p->{trigger}, qw(manual auto)),
        nonce_found             => $nonce,
        (defined $rec_nonce ? (rec_nonce => $rec_nonce) : ()),
        scope_found             => (defined $scope && $scope =~ /\A(?:main|sub|manual)\z/ ? $scope : undef),
        verdict                 => $verdict,
        marker_line             => $det->{marker_line},
        sentinel_from_end       => $det->{sentinel_from_end},
        summary_chars           => $m->{summary_chars},
        size_band               => $m->{size_band},
        form                    => ($is_main ? 'main' : 'sub'),
        main_headings           => ($native ? 0 : _main_headings($body, $ctx->{spec})),
        section_chars           => $m->{section_chars},
        elements                => $m->{elements},
        fabricated_check_tokens => ($native ? 0 : $m->{fabricated_check_tokens}),
        untimed_check_marks     => ($native ? 0 : $m->{untimed_check_marks}),
        measured                => watch::ctx::B($measured),
        measured_stamp          => $stamps[0],
        ledger                  => $m->{ledger},
        clutter                 => $m->{clutter},
        tmp_paths               => $m->{tmp_paths},
        arm_fp                  => $fp,
        arm_new                 => (defined $fp ? watch::ctx::B($fp_new) : undef),
        secret_hits             => $hits,
        keyset_hash             => _keyset_hash($ctx, $p),
        mod_alive_this_turn     => watch::ctx::B(mod_alive_this_turn($ctx)),
    }, actor => ($disp && defined $disp->{actor} ? $disp->{actor} : 'unknown'));
}

sub _main_headings {
    my ($body, $spec) = @_;
    my @main = watch::spec::list($spec, q(sections_main));
    return undef unless @main;
    my $n = 0;
    for my $h (@main) { $n++ if length $h && $body =~ /^\Q$h\E/m }
    return $n;
}

sub _looks_main {
    my ($body, $spec) = @_;
    my @sub = watch::spec::list($spec, 'sections_subagent');
    my @main = watch::spec::list($spec, 'sections_main');
    my $has = sub { my $h = shift; return grep { length $_ && $body =~ /^\Q$_\E/m } @$h };
    return ($has->(\@sub) && !$has->(\@main)) ? 0 : 1;
}

1;
