# lock::with against a native Windows helper's record (impl native-win) that is not there when the
# lock is first read: it appears while a stale record is judged (written into the file, or a new
# file renamed over it), or while the caller's code runs. It is never overwritten or cleared, and
# before the caller's code it makes the call give up. After the code only our own exact record is
# cleared: another writer's half-written one that starts as ours does stays, and so does a native
# one in the file that the call holds open when a new file has taken over the name.
# A record cut short is a native one by its impl field, never by the text native-win in another
# field, or when its keys, their order, its spaces or a pid that is no number show that this helper cannot
# have written it; an impl that only starts with native-win counts, whole records too;
# any other one is taken over, so that a crash of this helper never blocks a lock for good.
# Controls: our own record is cleared after the code, also when it dies, and a stale record with no
# such change is taken over.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $slurp = sub { open(my $r, '<:raw', $_[0]) or return "unreadable: $!"; local $/; return <$r> // '' };
my $put = sub { open(my $w, '>:raw', $_[0]) or die "$_[0]: $!"; print {$w} $_[1]; close $w };
my @HELD = (
    '{"impl":"native-win","pid":42', '{"impl":"native-wi', '{"impl":"', '{"impl"', '{"impl":', '{"impl":"native\u002dwin","pid":9', '{"impl":"native\u00',
    '{"actor":"main","host":"h","impl":"native-win","pi', '{"actor":"main","host":"h","im', '{"sid":"n","pid":42', '{ "actor":"main"', '{"actor":"main","pid":4',
    '{"actor":"main","host":"h","pid":"4242",', '{"actor":"main","host":"h","pid":"42', '{"actor":"main","host":"h","pid":null,', '{"actor":"main","host":"h","pid":false,', '{"impl":"native-win2","pid":9', '{"impl":"native-win2","pid":999999999}',
);
my @TAKEN = (
    '{', '{"', '{"act', '{"actor":"main","host":"native-win-dev","pid":9', '{"actor":"native-win","ho', '{"actor":"main","host":"h",', '{"actor":"main","host":"h","p',
    '{"actor":"main","host":"h","pid":7,"pid_lstart":null,"sid":"s","ts":"2026', '{"impl":"other","pid":4', '{not json', "\0\0\0\0", 'native-win',
);
+{
    steps => [
        { call => 'code', code => sub {
              require $_ for qw(util.pm jsonc.pm identity.pm rc.pm lock.pm);
              no warnings 'redefine';
              my $h = identity::host();
              my $dead = qq({"sid":"o","actor":"main","pid":999999999,"pid_lstart":"x","host":"$h"}\n);
              my $native = qq({"sid":"n","actor":"main","pid":4242,"pid_lstart":"x","host":"$h","impl":"native-win"}\n);
              my $by_write = sub { $put->($_[0], $native) };
              my $by_rename = sub { $put->("$_[0].new", $native); rename("$_[0].new", $_[0]) or die "rename: $!" };
              my $try = sub {
                  my ($name, $first, $judged, $in_fn, $wait) = @_;
                  my $p = "$dir/$name.lock";
                  $put->($p, $first);
                  my $orig = \&identity::alive_own;
                  my ($ran, $held) = (0, '');
                  local *identity::alive_own = sub { my $a = $orig->(@_); if ($judged) { $judged->($p); undef $judged } return $a };
                  eval {
                      lock::with($p, { sid => $T::SID, actor => 'main' }, sub { $ran = 1; $held = $slurp->($p); $in_fn->($p) if $in_fn },
                                 wait_ms => $wait // 300, log => 0);
                  };
                  my $after = $slurp->($p);
                  $got{$name} = { err => $@, ran => $ran, after => $after eq $native ? 'native' : $after,
                                  held => index($held, qq("pid":$$)) >= 0 ? 1 : 0 };
              };
              $try->('judged-write', $dead, $by_write);
              $try->('judged-rename', $dead, $by_rename);
              $try->('running-write', '', undef, $by_write);
              my $old;    # the file the call holds open, a native record in it, before the rename
              $try->('running-rename', '', undef, sub { $by_write->($_[0]); open($old, '<:raw', $_[0]) or die "open: $!"; $by_rename->($_[0]) });
              $got{'running-rename'}{old} = do { local $/; (<$old> // '') eq $native ? 1 : 0 };
              my $part = qq({"actor":"main","host":"$h","pid":);
              $try->('running-part', '', undef, sub { $put->($_[0], $part) });
              $got{'running-part'}{after} = 'part' if $got{'running-part'}{after} eq $part;
              $try->("held-$_", $HELD[$_], undef, undef, 40) for 0 .. $#HELD;
              $try->("taken-$_", $TAKEN[$_], undef, undef, 40) for 0 .. $#TAKEN;
              $try->('free', '');
              $try->('dead', $dead);
              $try->('dies', '', undef, sub { die "from the code\n" });
          } },
    ],
    expect => sub {
        my ($E) = @_;
        for my $n (qw(judged-write judged-rename)) {
            $E->is(join(',', @{ $got{$n} }{qw(ran after)}), '0,native', "$n: the code is not run, the native record stays");
            $E->is($got{$n}{err}, "lock-timeout\n", "$n: gives up");
        }
        for my $n (qw(running-write running-rename)) {
            $E->is(join(',', @{ $got{$n} }{qw(err ran held after)}), ',1,1,native', "$n: the native record is not cleared");
        }
        $E->is($got{'running-rename'}{old}, 1, 'running-rename: nor is the one in the file that lost the name');
        $E->is(join(',', @{ $got{'running-part'} }{qw(err ran held after)}), ',1,1,part', 'a half-written record that starts as ours is not cleared');
        for my $i (0 .. $#HELD) {
            $E->is(join(',', @{ $got{"held-$i"} }{qw(err ran after)}), "lock-timeout\n,0,$HELD[$i]", "kept, gives up: $HELD[$i]");
        }
        for my $i (0 .. $#TAKEN) {
            (my $t = $TAKEN[$i]) =~ s/\0/\\0/g;
            $E->is(join(',', @{ $got{"taken-$i"} }{qw(err ran held after)}), ',1,1,', "cut short, taken over: $t");
        }
        for my $n (qw(free dead)) {
            $E->is(join(',', @{ $got{$n} }{qw(err ran held after)}), ',1,1,', "$n: run with our record in the lock, which is cleared after");
        }
        $E->is(join(',', @{ $got{dies} }{qw(err ran held after)}), "from the code\n,1,1,", 'code that dies: our record is cleared, its error comes back');
    },
};
