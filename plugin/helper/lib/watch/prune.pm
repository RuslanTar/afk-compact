package watch::prune;
# lib/watch/prune.pm: `watch prune --days N`. Built and tested, NOT wired into any hook
# yet: it is the plugin's only deletion code.
#
# It deletes only per-session files under <watch> whose session id is a UUID:
# `<sid>.jsonl`, `<sid>.classic.jsonl`, `<sid>.alerts.jsonl` and the `<sid>/`
# tree, and only when every one of them is older than the cut (a session with
# any newer file is kept whole, and so is a session with a stash under
# `<sid>/pending/`, which the plugin never deletes). Global files (heal/, fingerprints/,
# version.json, evidence-index.tsv, anything else) are never touched. A
# symlink or a non-regular file anywhere in a session's set keeps the set, and so
# does a lock file (`*.lock`) that is held, or was used since the cut.
use strict;
use warnings;
use utf8;
use Fcntl qw(LOCK_EX LOCK_NB);

my $UUID = qr/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/;

# Walk one path with lstat; returns (ok, newest mtime, [files], [dirs], bytes).
sub _walk {
    my ($path) = @_;
    my @st = lstat $path or return (0);
    return (0) if -l _;
    if (-f _) { return (1, $st[9], [$path], [], $st[7]) }
    return (0) unless -d _;
    my ($newest, @files, @dirs, $bytes) = (0);
    $bytes = 0;
    opendir(my $dh, $path) or return (0);
    my @e = grep { $_ ne '.' && $_ ne '..' } readdir $dh;
    closedir $dh;
    for my $e (@e) {
        my ($ok, $mt, $f, $d, $b) = _walk("$path/$e");
        return (0) unless $ok;
        $newest = $mt if $mt > $newest;
        push @files, @$f;
        push @dirs, @$d;
        $bytes += $b;
    }
    push @dirs, $path;
    return (1, $newest, \@files, \@dirs, $bytes);
}

# _hold(cut, lock files) -> their open handles, each with its flock, or undef when one flock cannot be
# had (another holds it, or there is none on this file system), its name leads to another file by
# then, its record holds it (lib/lock.pm) or it was written since the cut. A caller of lock::with that
# waits for one then finds its name gone, and starts again on a new file.
sub _hold {
    my ($cut, @locks) = @_;
    my @h;
    for my $f (@locks) {
        open(my $fh, '+<', $f) or return undef;
        return undef unless flock($fh, LOCK_EX | LOCK_NB) && lock::_named($fh, $f);
        return undef if (stat $fh)[9] >= $cut || lock::state($f) eq 'held';
        push @h, $fh;
    }
    return \@h;
}

sub prune {
    my (%a) = @_;
    my $watch = $a{watch};
    my $cut = $a{now} - $a{days} * 86400;
    my %res = (files => 0, bytes => 0, sessions => 0, kept => 0);
    my @st = lstat $watch;
    return \%res unless @st && -d _ && !-l _;
    opendir(my $dh, $watch) or return \%res;
    my @names = grep { $_ ne '.' && $_ ne '..' } readdir $dh;
    closedir $dh;
    my %by;
    for my $n (@names) {
        if ($n =~ /\A($UUID)(?:\.jsonl|\.classic\.jsonl|\.alerts\.jsonl)?\z/) {
            push @{ $by{ lc $1 } }, $n;
        }
    }
    for my $sid (sort keys %by) {
        my ($ok, $newest, @files, @dirs) = (1, 0);
        my $bytes = 0;
        for my $n (@{ $by{$sid} }) {
            my ($k, $mt, $f, $d, $b) = _walk("$watch/$n");
            unless ($k) { $ok = 0; last }
            $newest = $mt if $mt > $newest;
            push @files, @$f;
            push @dirs, @$d;
            $bytes += $b;
        }
        # F2-7: a stash under <sid>/pending/ (an unsaved raw
        # summary, or one kept after a copy mismatch) is never deleted by the plugin, so a set
        # holding one is kept whole.
        $ok = 0 if $ok && grep { m{\A\Q$watch\E/[^/]+/pending/} } @files;
        my @locks = grep { /\.lock\z/ } @files;
        my $hold = $ok && $newest < $cut ? _hold($cut, @locks) : undef;    # until this set is gone
        if (!$hold) { $res{kept}++; next }
        my $removed = 0;
        for my $f ((grep { !/\.lock\z/ } @files), @locks) {
            next unless index($f, "$watch/") == 0;
            if (unlink $f) { $removed++; $res{files}++ }
        }
        for my $d (@dirs) {
            next unless index($d, "$watch/") == 0;
            rmdir $d;
        }
        $res{bytes} += $bytes;
        $res{sessions}++ if $removed;
    }
    return \%res;
}

1;
