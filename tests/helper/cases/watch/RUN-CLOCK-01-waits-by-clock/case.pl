# The helper's short waits end by the clock, not by a count of sleeps: a busy system stretches each
# sleep, and 15 sleeps of 20 ms once made the 300 ms between TERM and KILL 1.5 s. A child perl
# runs the waits on a clock of its own, which only the sleeps move (each by what it asks for, or by
# more), so the times below are exact on any machine.
#   term-<ms>: util::run stops a command that ignores TERM; KILL comes 300 ms after TERM, or at the
#     end of the one sleep that passes them, never sooner.
#   group: the command itself ends in the last sleep, a process it started ignores TERM: the group
#     still gets KILL, and that process ends.
#   coarse-<phase>-<ms>: without Time::HiRes, the clock counting whole seconds and starting at that
#     part of one: never sooner than 300 ms, and no later than the sleep that passes 2 s.
#   claim-<ms>: resumeblock::claim on a nonce whose winner wrote no channel yet: 500 ms, the same
#     way; claim-late: a channel written in the last sleep is still read.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $code = <<'PERL';
use strict;
use warnings;
our ($T, @SENT) = (0);    # the clock (ms); [signal, target, when]
BEGIN {
    *CORE::GLOBAL::kill = sub { my ($s, @p) = @_; push @SENT, [$s, $p[0], $T] if $s; return CORE::kill($s, @p) };
    # the command's time limit passes once its output says that its trap is set
    *CORE::GLOBAL::sysread = sub (*\$$;$) { my $n = CORE::sysread($_[0], ${ $_[1] }, $_[2], $_[3] // 0); $T += 100_000 if $n; return $n };
}
my ($lib, $dir) = @ARGV;
unshift @INC, $lib;
require $_ for qw(util.pm jsonc.pm rc.pm resumeblock.pm);
no warnings 'redefine';
my ($step, $hook, $coarse) = (0);
{
    no warnings 'once';
    *util::_hires = sub { return $coarse ? 0 : 1 };
    *util::clock_ms = sub { return $coarse ? 1000 * int($T / 1000) : $T };
    *util::sleep_ms = sub { $hook->() if $hook; $T += $_[0] < $step ? $step : $_[0] };
    *rc::sid_dir = sub { return $dir };
}
my $stop = sub {
    my ($name, $child) = @_;
    @SENT = ();
    my $r = util::run([$^X, '-e', $child], timeout_ms => 60_000);
    my ($t) = grep { $_->[0] eq 'TERM' } @SENT;
    my ($k) = grep { $_->[0] eq 'KILL' && $_->[1] < 0 } @SENT;
    print "$name=$r->{timed_out},$r->{out},", ($k ? $k->[2] - $t->[2] : 'no KILL'), "\n";
};
# (each child ends by itself after a while, should no signal end it)
my $deaf = '$SIG{TERM} = "IGNORE"; syswrite(STDOUT, "up"); sleep 1 for 1 .. 60';
for my $s (0, 100, 700) { $step = $s; $stop->("term-$s", $deaf) }
{
    $step = 300;
    my $go = "$dir/go";
    # in the wait's only sleep the command ends (it stays a zombie until the helper reaps it)
    $hook = sub {
        open(my $w, '>', $go) or die "go: $!";
        close $w;
        my ($t) = grep { $_->[0] eq 'TERM' && $_->[1] > 0 } @SENT;
        for (1 .. 600) { last if `ps -o stat= -p $t->[1]` =~ /Z|\A\s*\z/; select(undef, undef, undef, 0.05) }
    };
    $stop->('group', '$SIG{TERM} = "IGNORE"; my $p = fork(); if (!$p) { sleep 1 for 1 .. 60; exit 0 }'
            . " open(my \$w, '>', '$dir/pid') or die; print {\$w} \$p; close \$w; syswrite(STDOUT, 'up');"
            . " for (1 .. 1200) { exit 0 if -e '$go'; select(undef, undef, undef, 0.05) }");
    undef $hook;
    open(my $r, '<', "$dir/pid") or die "pid: $!";
    my $p = <$r>;
    my $left = 1;
    for (1 .. 200) { $left = `ps -o stat= -p $p` =~ /\A\s*[^Z\s]/ ? 1 : 0; last unless $left; select(undef, undef, undef, 0.05) }
    CORE::kill('KILL', $p) if $left;
    print "descendant=", ($left ? 'runs' : 'ended'), "\n";
}
$coarse = 1;
for my $c ([0, 0], [950, 0], [0, 1000], [950, 1000], [950, 100]) {
    $step = $c->[1];
    $T = 1000 * int($T / 1000) + $c->[0];
    $stop->("coarse-$c->[0]-$c->[1]", $deaf);
}
$coarse = 0;
mkdir "$dir/resume-claimed" or die "mkdir: $!";
my $claim = sub {
    my ($name, $nonce) = @_;
    open(my $w, '>', "$dir/resume-claimed/$nonce") or die "claim file: $!";
    close $w;
    my $t0 = $T;
    print "$name=", join(',', resumeblock::claim('s', $nonce, 'prompt.submit'), $T - $t0), "\n";
};
for my $s (0, 100, 700) { $step = $s; $claim->("claim-$s", sprintf('%08x', $s)) }
$hook = sub { open(my $w, '>', "$dir/resume-claimed/0a0b0c0d") or die; print {$w} "sessionstart\n"; close $w };
$claim->('claim-late', '0a0b0c0d');
PERL
+{
    steps => [
        { call => 'code', code => sub {
              open(my $w, '>', "$dir/child.pl") or die "child.pl: $!";
              print {$w} $code;
              close $w;
              open(my $p, '-|', $^X, "$dir/child.pl", "$T::REPO/plugin/helper/lib", "$dir") or die "perl: $!";
              while (<$p>) { $got{$1} = $2 if /\A([^=]+)=(.*)$/ }
              close $p;
          } },
    ],
    expect => sub {
        my ($E) = @_;
        my %want = ('term-0' => '1,up,300', 'term-100' => '1,up,300', 'term-700' => '1,up,700', group => '1,up,300', descendant => 'ended',
                    'coarse-0-0' => '1,up,300', 'coarse-950-0' => '1,up,300', 'coarse-0-1000' => '1,up,2000', 'coarse-950-1000' => '1,up,2000',
                    'coarse-950-100' => '1,up,1100',
                    'claim-0' => 'TAKEN,unknown,500', 'claim-100' => 'TAKEN,unknown,500', 'claim-700' => 'TAKEN,unknown,700', 'claim-late' => 'TAKEN,sessionstart,700');
        $E->is($got{$_}, $want{$_}, $_) for sort keys %want;
    },
};
