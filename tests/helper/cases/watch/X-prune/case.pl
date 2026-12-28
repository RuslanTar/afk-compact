# `watch prune --days N` (D-9; built and tested, not wired, E-8), run through
# the real launcher. Deletes only UUID-named per-session sets whose every file
# is older than the cut; keeps a set with any newer file, a set holding a
# symlink, a set with a stash under <sid>/pending/ (D-8), a set with a lock file that a process holds
# (by flock, or by the record in it), and every global file. A lock file nobody holds goes too.
# In a child perl whose flock is replaced: a set is kept when flock does not work (ENOLCK), and when a
# lock file has lost its name to a new file by the time its flock is had (another prune, a new caller).
# The symlink set needs symlinks: where links cannot be made (Git for Windows' MSYS perl copies, and
# a copy of $TMP would land inside itself) the link step is not run, and set C, one old file, goes.
my $links = main::need_met('symlinks');
my $old = $T::BASE + 3600 - 40 * 86400;
my $new = $T::BASE + 3600 - 86400;
my ($A, $B, $C) = ('aaaaaaaa-1111-4111-8111-111111111111', 'bbbbbbbb-2222-4222-8222-222222222222',
                   'cccccccc-3333-4333-8333-333333333333');
my ($D, $E2) = ('dddddddd-4444-4444-8444-444444444444', 'eeeeeeee-5555-4555-8555-555555555555');
my ($F, $G, $H) = map { my $c = $_; join '-', $c x 8, $c x 4, "4$c$c$c", "8$c$c$c", $c x 12 } qw(f 1 2);
my ($flock, $kept, %child);
my $code = <<'PERL';
use strict;
use warnings;
use Errno ();
our ($MODE, $LOCK) = ('');
BEGIN {
    *CORE::GLOBAL::flock = sub (*$) {
        my ($fh, $op) = @_;
        if ($main::MODE eq 'nolock') { $! = Errno::ENOLCK(); return 0 }
        if ($main::MODE eq 'swap') { unlink $main::LOCK; open(my $w, '>', $main::LOCK) or die "new lock: $!" }
        return CORE::flock($fh, $op);
    };
}
(my $lib, my $dir, my $s, $MODE) = @ARGV;
unshift @INC, $lib;
require $_ for qw(util.pm jsonc.pm identity.pm rc.pm lock.pm watch/prune.pm);
mkdir $_ or die "mkdir $_: $!" for $dir, "$dir/$s";
$LOCK = "$dir/$s/seq.lock";
for my $f ("$dir/$s.jsonl", $LOCK) { open(my $w, '>', $f) or die "$f: $!"; close $w; utime(1, 1, $f) }
my $r = watch::prune::prune(watch => $dir, days => 1, now => time);
print "$r->{kept},$r->{files},", join(',', map { -e $_ ? 1 : 0 } "$dir/$s.jsonl", $LOCK), "\n";
PERL
{
    files => [
        { path => "\$WATCH/$F.jsonl", text => "{}\n", mtime => $old },
        { path => "\$WATCH/$F/seq.lock", text => '', mtime => $old },
        { path => "\$WATCH/$G.jsonl", text => "{}\n", mtime => $old },
        { path => "\$WATCH/$G/restart.lock", text => "{\"impl\":\"native-win\",\"pid\":4242}\n", mtime => $old },
        { path => "\$WATCH/$H/seq.lock", text => '', mtime => $old },
        { path => "\$WATCH/$A.jsonl", text => "{}\n", mtime => $old },
        { path => "\$WATCH/$A.classic.jsonl", text => "{\"v\":1}\n", mtime => $old },
        { path => "\$WATCH/$A/dispatch/0a0a0a0a.json", text => "{\"x\":1}\n", mtime => $old },
        { path => "\$WATCH/$B.classic.jsonl", text => "{}\n", mtime => $old },
        { path => "\$WATCH/$B.alerts.jsonl", text => "{}\n", mtime => $new },
        { path => "\$WATCH/$C.jsonl", text => "{}\n", mtime => $old },
        { path => "\$WATCH/$D.classic.jsonl", text => "{}\n", mtime => $old },
        { path => "\$WATCH/$D/pending/dddddd.post.mismatch.md", text => "x\n", mtime => $old },
        { path => "\$WATCH/$E2.classic.jsonl", text => "{}\n", mtime => $old },
        { path => "\$WATCH/$E2/pending/eeeeee.post.md", text => "x\n", mtime => $old },
        { path => "\$WATCH/.orphans/$E2", text => "", mtime => $old },
        { path => "\$WATCH/heal/$A/item.count", text => "1\n", mtime => $old },
        { path => '$WATCH/version.json', text => "{}\n", mtime => $old },
        { path => '$WATCH/evidence-index.tsv', text => "x\n", mtime => $old },
        { path => '$WATCH/notes.txt', text => "x\n", mtime => $old },
    ],
    steps => [
        { call => 'code', needs => ['symlinks'], what => 'a link in set C',
          code => sub { my $v = shift; mkdir "$v->{WATCH}/$C"; symlink($v->{TMP}, "$v->{WATCH}/$C/link") or die "symlink: $!" } },
        { call => 'code', code => sub { my $v = shift;
              open($flock, '+<', "$v->{WATCH}/$F/seq.lock") or die "open: $!"; flock($flock, 2 | 4) or die "flock: $!" } },
        { call => 'cli', argv => ['watch', 'prune', '--days', '0'], exit => 64 },
        { call => 'cli', argv => ['watch', 'prune', '--bogus'], exit => 64 },
        { call => 'cli', argv => ['watch', 'backfill'], exit => 64 },
        { call => 'cli', argv => ['watch', 'prune', '--days', '30'], exit => 0, stdout_re => $links ? qr/\Apruned files=4 bytes=19\n\z/ : qr/\Apruned files=5 bytes=22\n\z/ },
        { call => 'cli', argv => ['watch', 'prune', '--days', '30', '--sid', $B], exit => 0, stdout_re => qr/\Apruned files=0 bytes=0\n\z/ },
        { call => 'code', code => sub { my $v = shift; $kept = join ',', map { -e "$v->{WATCH}/$_" ? 1 : 0 } "$F.jsonl", "$F/seq.lock"; close $flock } },
        { call => 'code', code => sub {
              my $v = shift;
              open(my $w, '>', "$v->{TMP}/child.pl") or die "child.pl: $!";
              print {$w} $code;
              close $w;
              for my $m (qw(plain nolock swap)) {
                  open(my $p, '-|', $^X, "$v->{TMP}/child.pl", "$T::REPO/plugin/helper/lib", "$v->{TMP}/w-$m", $A, $m) or die "perl: $!";
                  $child{$m} = <$p>;
                  close $p;
              }
          } },
        { call => 'cli', argv => ['watch', 'prune', '--days', '30', '--sid', $B], exit => 0, stdout_re => qr/\Apruned files=2 bytes=3\n\z/ },
    ],
    expect => sub {
        my ($E) = @_;
        my $w = $E->var('WATCH');
        $E->ok(!-e "$w/$A.jsonl" && !-e "$w/$A.classic.jsonl" && !-e "$w/$A", 'old session set removed');
        $E->is($kept, '1,1', "a set whose lock file's flock is held is kept whole");
        $E->ok(!-e "$w/$F.jsonl" && !-e "$w/$F", 'and removed once it is let go');
        $E->ok(-e "$w/$G.jsonl" && -e "$w/$G/restart.lock", 'a set whose lock a record holds is kept whole');
        $E->is($child{plain}, "0,2,0,0\n", 'child, control: removed');
        $E->is($child{nolock}, "1,0,1,1\n", 'no working flock: kept whole');
        $E->is($child{swap}, "1,0,1,1\n", 'the lock file lost its name: kept whole, the new one too');
        $E->ok(!-e "$w/$H", 'a set with a free lock file is removed');
        $E->ok(-e "$w/$B.classic.jsonl" && -e "$w/$B.alerts.jsonl", 'a set with a newer file is kept whole');
        $E->ok(-e "$w/$C.jsonl" && -l "$w/$C/link", 'a set holding a symlink is kept') if $links;
        $E->ok(!-e "$w/$C.jsonl" && !-e "$w/$C", 'with no link, the old set C goes') if !$links;
        $E->ok(-e "$w/$D/pending/dddddd.post.mismatch.md" && -e "$w/$D.classic.jsonl", 'a set with a kept mismatch stash is kept whole (D-8)');
        $E->ok(-e "$w/$E2/pending/eeeeee.post.md" && -e "$w/.orphans/$E2", 'a set with an unsaved stash is kept, and so is its orphan marker');
        $E->ok(-e "$w/heal/$A/item.count" && -e "$w/version.json" && -e "$w/evidence-index.tsv" && -e "$w/notes.txt",
               'global files untouched');
        $E->ok(-d $E->var('TMP'), 'the symlink target is untouched');
        my @r = $E->rows('$WATCH/unknown.classic.jsonl', 'watch_prune');
        $E->count(\@r, 1, 'watch_prune row without --sid');
        $E->is($r[0]{files}, $links ? 4 : 5, 'row counts');
        $E->count([ $E->rows("\$WATCH/$B.classic.jsonl", 'watch_prune') ], 2, 'rows to the given session');
    },
};
