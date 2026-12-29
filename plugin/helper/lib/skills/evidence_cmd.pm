package skills::evidence_cmd;
# lib/skills/evidence_cmd.pm: `evidence --stage DIR [--keep P…] [--dispose P…]
# [--clone DIR…]`. Needed-later copies go to
# <bucket>/evidence/<stem>/, disposable ones to today's
# <disposable_root>/<YYYY-MM-DD>/<stem>-evidence/. Caps, secret gate and
# cross-bucket dedupe are the core evidence.copy seam's.
use strict;
use warnings;
use utf8;
use File::Basename ();
use skills::util;
use skills::cli;
use skills::core;
use skills::stage;
use skills::gitfacts;

our $FILE_MAX  = 10 * 1024 * 1024;
# The total is evidence::total_max() (evidence_total_max_mb), one value for the
# sweep and this command.
our $CLONE_MAX = 50;

sub run {
    my ($argv) = @_;
    my $o = skills::cli::opts($argv, 'stage=s', 'keep=s{1,}' => \my @keep, 'dispose=s{1,}' => \my @dispose,
        'clone=s{1,}' => \my @clone);
    die skills::cli::usage('unexpected argument ' . $argv->[0]) if @$argv;
    die skills::cli::usage('nothing to do') unless @keep || @dispose || @clone;
    my ($dir, $s, $ctx) = skills::stage::open_stage($o->{stage});
    my $refused = skills::core::roots_check($ctx->{settings});
    die skills::cli::refuse($refused) if $refused;

    my $now = skills::util::now();
    my $bucket = $s->{bucket};
    my $keep_dir = "$bucket/evidence/$s->{stem}";
    my $disp_dir = "$ctx->{disposable}/" . skills::util::ymd($now) . "/$s->{stem}-evidence";
    my $index = "$ctx->{watch}/evidence-index.tsv";
    skills::util::mkdir_p($ctx->{watch});
    my $used = 0;
    $used += ($_->{bytes} // 0) for grep { ($_->{status} // '') =~ /\A(copied|redacted)\z/ } @{ skills::stage::evidence_rows($dir) };

    my @jobs = ((map { _expand(keep => $_) } @keep), (map { _expand(dispose => $_) } @dispose));
    for my $c (@clone) { push @jobs, map { [ keep => undef, $_->{label}, $_ ] } _clone_patches($c) }

    my @rows;
    for my $j (@jobs) {
        my ($where, $path, $origin_label, $patch) = @$j;
        my $src = defined $path ? (skills::util::abs_path($path) // $path) : undef;
        my $dest = $where eq 'keep' ? $keep_dir : $disp_dir;
        my $r;
        if ($patch && $patch->{withhold}) {
            # a path left out of a rebuilt patch, or a patch the numstat check refused:
            # nothing is written
            my $b = $patch->{bytes};
            $r = { status => 'withheld', copy => undef, scan => 'withheld', rules => $patch->{withhold},
                   bytes => (defined $b ? length $b : undef), sha256 => (defined $b ? skills::util::sha256_hex($b) : undef),
                   mtime => skills::util::iso_local($now) };
        } elsif ($patch && defined $patch->{bytes}) {
            $r = _gate_patch($patch, $dest, $used);
        } elsif (!defined $src || !-e $src || -d _) {
            $r = { status => 'missing', copy => undef, bytes => 0, sha256 => '' };
        } else {
            skills::util::mkdir_p($dest);
            $r = skills::core::evidence_copy($src, $dest,
                { file_max => $FILE_MAX, total_max => evidence::total_max(), used => $used }, $index);
        }
        $used += $r->{bytes} // 0 if $r->{status} =~ /\A(copied|redacted)\z/;
        my %row = (status => $r->{status}, copy => $r->{copy}, origin => $origin_label // $src // $path, src => $src,
                   bytes => $r->{bytes}, sha256 => $r->{sha256}, mtime => $r->{mtime}, scan => $r->{scan},
                   rules => $r->{rules}, where => $where, ts => skills::util::iso_local($now));
        if ($patch && $patch->{partial} && $r->{copy}) {
            $row{label} = "partial ($patch->{partial} withheld)";
            $row{meaning} = "partial patch: $patch->{partial} path(s) left out";
        }
        push @rows, \%row;
        skills::util::append_line("$dir/evidence.jsonl", skills::util::json_encode(\%row) . "\n");
    }

    for my $r (@rows) {
        skills::cli::say(join ' ', $r->{status}, ($r->{copy} // '-'), ($r->{bytes} // '-'),
            (substr($r->{sha256} // '', 0, 8) || '-'), _line($r->{origin}), (defined $r->{label} ? $r->{label} : ()));
    }
    my $all = skills::stage::evidence_rows($dir);
    if (grep { $_->{where} eq 'keep' && $_->{copy} } @$all) {
        my ($n, $b) = _dir_size($keep_dir);
        skills::cli::say(sprintf('Evidence: %s/ (%d files, %.1f MB; MANIFEST.tsv)', $keep_dir, $n, $b / 1048576));
    }
    if (grep { $_->{where} eq 'dispose' && $_->{copy} } @$all) {
        my $kd = $ctx->{settings}{disposable_keep_days};
        my $note = (!defined $kd || $kd eq '' || $kd eq '0') ? 'kept until you remove it' : "retention $kd days";
        skills::cli::say("Disposable: $disp_dir/ ($note)");
    }
    my $stamp = skills::util::stamp($now);
    # a time the model may copy: noted as `stamp` notes its own
    skills::util::append_line("$dir/stamps.log", skills::util::iso_local($now) . "\t$stamp\n") if grep { $_->{status} eq 'missing' } @rows;
    for my $r (@rows) {
        if ($r->{status} eq 'ref-only') {
            skills::cli::say(sprintf('Ref-only: %s — %d B, sha256 %s', $r->{origin}, $r->{bytes} // 0, substr($r->{sha256} // '', 0, 8)));
        } elsif ($r->{status} eq 'missing') {
            skills::cli::say("Volatile: $r->{origin} — missing at $stamp");
        } elsif ($r->{status} eq 'withheld') {
            my @rl = ref $r->{rules} eq 'ARRAY' ? @{ $r->{rules} } : ();
            if (grep { $_ eq 'over-total' } @rl) {
                my ($mb) = eval { settings::num_clamped('evidence_total_max_mb') };
                skills::cli::say('Volatile: ' . _line($r->{origin}) . ' — withheld: over-total (evidence_total_max_mb '
                    . ($mb // '?') . ')');
                next;
            }
            my $rules = @rl ? ' (' . join(',', @rl) . ')' : '';
            skills::cli::say('Volatile: ' . _line($r->{origin}) . " — withheld by the secret gate$rules");
        }
    }
    my $quota = $ctx->{settings}{evidence_quota_mb};
    if (defined $quota && $quota =~ /\A\d+\z/ && $quota > 0) {
        my $tot = 0;
        for my $sub ('evidence', 'compact') { my (undef, $b) = _dir_size("$bucket/$sub"); $tot += $b }
        my $mb = $tot / 1048576;
        skills::cli::say(sprintf('WARN quota %s %d', $bucket, int($mb + 0.5))) if $mb > $quota;
    }
    return 0;
}

# git for a patch: up to one byte over the file cap is kept, so an over-cap patch is seen
# as such (never cut short and copied as if whole). Arguments go as UTF-8 bytes; stdin =>
# bytes feeds a patch to `git apply --numstat`.
sub _git_bytes {
    my ($top, @args) = @_;
    my %o = (ref $args[-1] eq 'HASH') ? %{ pop @args } : ();
    return { rc => -1, out => '' } unless skills::gitfacts::usable();
    return skills::util::run([ map { skills::util::bytes($_) } 'git', '-C', $top, @args ], 10000, trace => 'git',
                             max_bytes => $FILE_MAX + 1, %o);
}

# A printed origin stays one line (a path may hold a newline or a tab).
sub _line { my ($s) = @_; $s //= ''; $s =~ s/[\x00-\x1f\x7f]/?/g; return $s }

# `--name-status -M -C -z` output -> [[status, path_bytes...]] (two paths for R and C).
sub _name_status {
    my ($r) = @_;
    return undef unless $r->{rc} == 0;
    my @f = split /\0/, $r->{out}, -1;
    pop @f if @f && $f[-1] eq '';
    my @e;
    while (@f) {
        my $st = shift @f;
        return undef unless $st =~ /\A([A-Z])\d*\z/;
        my $k = $1;
        my @p = $k =~ /\A[RC]\z/ ? (shift @f, shift @f) : (shift @f);
        return undef if grep { !defined || $_ eq '' } @p;
        push @e, [ $k, @p ];
    }
    return \@e;
}

# `git apply --numstat -z` output -> the path bytes it lists (both sides of a rename).
sub _numstat_paths {
    my ($r) = @_;
    return undef unless $r->{rc} == 0;
    my @f = split /\0/, $r->{out}, -1;
    pop @f if @f && $f[-1] eq '';
    my @p;
    while (@f) {
        my $rec = shift @f;
        my ($ad, $de, $path) = split /\t/, $rec, 3;
        return undef unless defined $path && $ad =~ /\A(\d+|-)\z/ && $de =~ /\A(\d+|-)\z/;
        if ($path eq '') {
            my ($from, $to) = (shift @f, shift @f);
            return undef unless defined $to;
            push @p, $from, $to;
        } else {
            push @p, $path;
        }
    }
    return \@p;
}

# Clone patches (handoff-spec §10 "Clone patches"): which touched paths are blocked.
# Returns (\@all, \%blocked) with path bytes as keys: \@all is every path the --no-renames
# patch holds, %blocked maps a blocked path to its rule (deny-name, or rename-from-denied
# for the other side of a rename or copy whose one side the name gate refuses). undef when
# git could not list the paths.
sub _blocked {
    my ($top, $plain, $pairs) = @_;
    my $all = _paths_raw($plain);
    my $ent = _name_status($pairs);
    return undef unless $all && $ent;
    my $denied = sub { skills::core::denied_path("$top/" . skills::util::text($_[0])) };
    my %blocked;
    for my $p (@$all) { $blocked{$p} = 'deny-name' if $denied->($p) }
    for my $e (@$ent) {
        my ($k, @p) = @$e;
        my @d = grep { $denied->($_) } @p;
        for my $p (@p) { $blocked{$p} //= 'deny-name' if $denied->($p) }
        next unless @d && @p == 2;
        for my $p (@p) { $blocked{$p} //= 'rename-from-denied' }
    }
    return ($all, \%blocked);
}

sub _paths_raw {
    my ($r) = @_;
    return undef unless $r->{rc} == 0;
    return [ grep { $_ ne '' } split /\0/, $r->{out} ];
}

sub _paths_z {
    my ($r) = @_;
    my $p = _paths_raw($r);
    return $p ? [ map { skills::util::text($_) } @$p ] : undef;
}

# A patch with blocked paths, rebuilt without them. Gives the items for the run
# loop: the partial patch (<name>.partial.patch), or the whole patch withheld
# `exclude-failed` when git fails or `git apply --numstat`
# over the rebuilt bytes does not list exactly the touched paths minus the blocked ones;
# then one withheld row per path left out (origin <label>:<path>, no bytes, no hash). A
# patch whose every path is blocked gives the rows only.
sub _rebuild {
    my ($top, $label, $name, $all, $blocked, @build) = @_;
    my @out = grep { exists $blocked->{$_} } @$all;
    # a blocked path the --no-renames listing lacks (the source of a copy) is excluded too,
    # but it is not in the patch, so it gets no row
    my @excl = map { ":(top,literal,exclude)$_" } sort keys %$blocked;
    my @rows = map { { label => "$label:" . skills::util::text($_), withhold => [ $blocked->{$_} ] } } @out;
    my @want = grep { !exists $blocked->{$_} } @$all;
    return @rows unless @want;
    my $fail = { label => $label, withhold => ['exclude-failed'] };
    my $re = _git_bytes($top, @build, '--', '.', @excl);
    return ($fail, @rows) if $re->{rc} != 0 || $re->{out} eq '';
    my $part = { name => "$name.partial.patch", label => $label, top => $top, bytes => $re->{out},
                 paths => [ map { skills::util::text($_) } @want ], partial => scalar @out };
    # over the file cap: the gate makes it ref-only (nothing written), so no check is needed
    return ($part, @rows) if length($re->{out}) > $FILE_MAX;
    $fail->{bytes} = $re->{out};
    my $got = _numstat_paths(_git_bytes($top, 'apply', '--numstat', '-z', { stdin => $re->{out} }));
    return ($fail, @rows) unless $got;
    my %got = map { $_ => 1 } @$got;
    my %want = map { $_ => 1 } @want;
    return ($fail, @rows) if grep { exists $blocked->{$_} } keys %got;
    return ($fail, @rows) if keys(%got) != keys(%want) || grep { !$want{$_} } keys %got;
    return ($part, @rows);
}

# Scratch git clone with local commits -> one patch per commit plus the uncommitted diff
# (a scratch-clone patch series), built in memory: nothing is written until the
# gate has run. A patch touching a blocked path is rebuilt without it
# (_rebuild). Returns items {name, label, top, bytes, paths, partial?} or {label,
# withhold, bytes?}; a clone outside git gives one row with no bytes (missing).
sub _clone_patches {
    my ($clone) = @_;
    my $src = skills::util::abs_path($clone) // $clone;
    my $w = skills::gitfacts::where($src);
    return ({ name => undef, label => $src }) unless $w->{in_git};
    my $top = $w->{worktree};
    my @res;
    my $rl = skills::gitfacts::git($top, 'rev-list', '--reverse', "--max-count=$CLONE_MAX", 'HEAD', '--not', '--remotes');
    my @shas = $rl->{rc} == 0 ? grep { /\A[0-9a-f]{40}\z/ } split /\n/, $rl->{out} : ();
    my $i = 0;
    for my $sha (@shas) {
        $i++;
        my ($name, $label) = (sprintf('%04d-%s', $i, substr($sha, 0, 8)), "$top#" . substr($sha, 0, 8));
        my ($all, $blocked) = _blocked($top,
            _git_bytes($top, 'diff-tree', '--no-commit-id', '--name-only', '-r', '--root', '--no-renames', '-z', $sha),
            _git_bytes($top, 'diff-tree', '-r', '--root', '--no-commit-id', '-z', '--name-status', '-M', '-C', $sha));
        if ($all && %$blocked) {
            push @res, _rebuild($top, $label, $name, $all, $blocked, 'format-patch', '--stdout', '--no-renames', '-1', $sha);
            next;
        }
        my $fp = _git_bytes($top, 'format-patch', '--stdout', '-1', $sha);
        next if $fp->{rc} != 0 || $fp->{out} eq '';
        push @res, { name => "$name.patch", label => $label, top => $top, bytes => $fp->{out},
                     paths => ($all ? [ map { skills::util::text($_) } @$all ] : undef) };
    }
    my $d = _git_bytes($top, 'diff', 'HEAD', '--binary');
    if ($d->{rc} == 0 && $d->{out} ne '') {
        my ($all, $blocked) = _blocked($top, _git_bytes($top, 'diff', 'HEAD', '--name-only', '--no-renames', '-z'),
            _git_bytes($top, 'diff', 'HEAD', '-z', '--name-status', '-M', '-C'));
        if ($all && %$blocked) {
            push @res, _rebuild($top, "$top#uncommitted", 'uncommitted', $all, $blocked, 'diff', 'HEAD', '--binary', '--no-renames');
        } else {
            push @res, { name => 'uncommitted.patch', label => "$top#uncommitted", top => $top, bytes => $d->{out},
                         paths => ($all ? [ map { skills::util::text($_) } @$all ] : undef) };
        }
    }
    return @res;
}

# One in-memory patch through the gate, the way a file is gated (handoff-spec §10):
# over the caps -> ref-only; a touched path that the name gate refuses (.netrc, *.sqlite,
# a transcript), or a path list git could not give -> withheld whole; a HARD hit in the
# text -> withheld; a WARN hit -> a redacted copy; else copied. Only the gated result is
# written, and only into the evidence folder.
sub _gate_patch {
    my ($pt, $dest, $used) = @_;
    my $bytes = $pt->{bytes};
    my $sha = skills::util::sha256_hex($bytes);
    my %r = (copy => undef, bytes => length $bytes, sha256 => $sha,
             mtime => skills::util::iso_local(skills::util::now()), rules => []);
    if (length($bytes) > $FILE_MAX) {
        return { %r, status => 'ref-only', scan => 'ref-only' };
    }
    # past the total, withheld with rules over-total, as a file is
    if ($used + length($bytes) > evidence::total_max()) {
        return { %r, status => 'withheld', scan => 'withheld', rules => ['over-total'] };
    }
    my $paths = $pt->{paths};
    if (!$paths || grep { skills::core::denied_path("$pt->{top}/$_") } @$paths) {
        return { %r, status => 'withheld', scan => 'withheld', rules => ['deny-name'] };
    }
    my $hits = skills::core::secrets_scan($bytes);
    my %u;
    my @ids = grep { !$u{$_}++ } map { $_->{rule} } @$hits;
    if (grep { $_->{class} eq 'HARD' } @$hits) {
        return { %r, status => 'withheld', scan => 'withheld', rules => \@ids };
    }
    my ($out, $status) = ($bytes, 'copied');
    if (@$hits) { ($out) = skills::core::secrets_redact($bytes); $status = 'redacted' }
    skills::util::mkdir_p($dest);
    my ($stem, $ext) = $pt->{name} =~ /\A(.*?)((?:\.[^.]+)?)\z/;
    my $p = skills::util::unique_path($dest, $stem, $ext);
    skills::util::write_excl($p, $out, 0600) or die "evidence: $p exists\n";
    return { %r, status => $status, copy => $p, scan => ($status eq 'copied' ? 'full' : 'redacted'), rules => \@ids };
}

# A directory argument stands for its regular files (at most 100, sorted).
sub _expand {
    my ($where, $path) = @_;
    my $abs = skills::util::abs_path($path) // $path;
    return ([ $where => $path ]) unless -d $abs;
    my (@files, @stack);
    @stack = ($abs);
    while (@stack && @files < 100) {
        my $x = shift @stack;
        for my $e (skills::util::list_dir($x)) {
            my $p = "$x/$e";
            next if -l $p;
            if (-d $p) { push @stack, $p unless $e eq '.git'; next }
            push @files, $p if -f $p;
            last if @files >= 100;
        }
    }
    return map { [ $where => $_ ] } @files;
}

sub _dir_size {
    my ($d) = @_;
    my ($n, $b) = (0, 0);
    return (0, 0) unless -d $d;
    my @stack = ($d);
    while (@stack) {
        my $x = pop @stack;
        for my $e (skills::util::list_dir($x)) {
            my $p = "$x/$e";
            if (-l $p) { next }
            if (-d $p) { push @stack, $p; next }
            next if $e eq 'MANIFEST.tsv';
            $n++;
            $b += -s $p // 0;
        }
    }
    return ($n, $b);
}

1;
