# A lock whose record cannot be written (a full disk) stops the work it protects, and the caller hears
# of it. The real `reconcile` command runs in a child perl that makes each write to one file named
# reconcile.lock fail with ENOSPC.
#   own: this session's lock: exit 70 and `error: lock write ...`, no `reconciled` line.
#   ended: the lock of an ended session that `--orphans` would finish: the line for this session, then
#     the same error; its stash stays.
#   none: the control, no write fails.
# reconcile::run says busy and lock_error (the watcher then holds an A-01 whose stash waits), and for a
# lock another process holds busy only, as before. The error class of a hook's watch_error row is io.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $mod = <<'PERL';
package Nospc;
use strict;
use warnings;
use Errno ();
BEGIN {
    *CORE::GLOBAL::syswrite = sub (*$;$$) {
        my ($fh, $buf, $len, $off) = @_;
        my @s = stat $fh;
        my @l = stat($ENV{NOSPC_FILE} // '');
        if (@s && @l && $s[0] == $l[0] && $s[1] == $l[1]) { $! = Errno::ENOSPC(); return undef }
        $off //= 0;
        return CORE::syswrite($fh, $buf, $len // length($buf) - $off, $off);
    };
}
1;
PERL
my $ended = 'aaaaaaaa-1111-4111-8111-111111111111';
+{
    files => [
        { path => "\$WATCH/$ended/pending/aaaaaa.post.md", text => "x\n" },
        map { my $k = $_;
              { path => "\$ROOT/.sessions/by-pid/777777-1761022800.$k-aaaaaaaa.json",
                text => qq({"session_id":"$ended","pid":777777,"pid_lstart":"Tue Oct 21 08:00:00 2026","ts":"2026-10-21T14:00:00+03:00"}\n) } } qw(live ended),
    ],
    steps => [
        { call => 'code', code => sub {
              my ($v) = @_;
              open(my $w, '>', "$dir/Nospc.pm") or die "Nospc.pm: $!";
              print {$w} $mod;
              close $w;
              watch::io::mkdir_p("$v->{WATCH}/$T::SID");
              (my $main = main::cli_launcher()) =~ s{/scripts/[^/]+\z}{/helper/main.pl} or die "launcher: $main";
              for my $c (['own', $T::SID], ['ended', $ended], ['none', undef]) {
                  my ($name, $sid) = @$c;
                  local $ENV{NOSPC_FILE} = defined $sid ? "$v->{WATCH}/$sid/reconcile.lock" : '';
                  my $out = `'$^X' '-I$dir' -MNospc '$main' reconcile --sid '$T::SID' --orphans --full 2>&1`;
                  $got{$name} = ($? >> 8) . ':' . ($out =~ s/lock write [^:\n]+/lock write PATH/r);
                  $got{"$name-stash"} = -e "$v->{WATCH}/$ended/pending/aaaaaa.post.md" ? 1 : 0;
              }
              require $_ for qw(util.pm jsonc.pm identity.pm rc.pm lock.pm reconcile.pm watchcall.pm);
              no warnings 'redefine';
              local *rc::sid_dir = sub { return "$dir" };
              local *rc::sid = sub { return $T::SID };
              my $run = sub { my $n = reconcile::run(); return join ',', map { $_ // '-' } $n->{busy}, ($n->{lock_error} // '-') =~ s/\n\z//r };
              for my $e ("lock write PATH: full\n", "lock-timeout\n") {
                  local *lock::with = sub { die $e };
                  push @{ $got{run} }, $run->();
                  push @{ $got{class} }, watchcall::error_class($e);
              }
          } },
    ],
    expect => sub {
        my ($E) = @_;
        my $line = 'reconciled late=0 unresolved=0 precompute_not_reused=0 order_anomaly=0 undelivered=0';
        my $err = 'error: lock write PATH: ' . do { local $! = 28; "$!" };
        $E->is($got{own}, "70:$err\n", 'own: an error, no counts');
        $E->ok($got{ended} =~ /\A70:/ && index($got{ended}, "$line; orphans finished=0 kept=0 left=0\n") > 0 && index($got{ended}, "$err\n") > 0,
               "ended: this session's line, then the error: $got{ended}");
        $E->is($got{'ended-stash'}, 1, 'ended: its stash stays');
        $E->ok($got{none} =~ /\A0:\Q$line\E; orphans finished=1 /, "none: $got{none}");
        $E->is(join(' | ', @{ $got{run} }), '1,lock write PATH: full | 1,-', 'reconcile::run: nothing ran, and why');
        $E->is(join(',', @{ $got{class} }), 'io,lock-timeout', 'the error classes');
    },
};
