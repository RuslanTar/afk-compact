# lock::with against a native Windows helper's record (impl native-win) that is not there when the
# lock is first read: it appears while a stale record is judged (written into the file, or a new
# file renamed over it), or while the caller's code runs. It is never overwritten or cleared, and
# before the caller's code it makes the call give up. A record that does not decode but names
# native-win is kept as a whole one is. Controls: our own record is cleared after the code, also
# when it dies, and a stale record with no such change is taken over.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $slurp = sub { open(my $r, '<:raw', $_[0]) or return "unreadable: $!"; local $/; return <$r> // '' };
my $put = sub { open(my $w, '>:raw', $_[0]) or die "$_[0]: $!"; print {$w} $_[1]; close $w };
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
                  my ($name, $first, $judged, $in_fn) = @_;
                  my $p = "$dir/$name.lock";
                  $put->($p, $first);
                  my $orig = \&identity::alive_own;
                  my ($ran, $held) = (0, '');
                  local *identity::alive_own = sub { my $a = $orig->(@_); if ($judged) { $judged->($p); undef $judged } return $a };
                  eval {
                      lock::with($p, { sid => $T::SID, actor => 'main' }, sub { $ran = 1; $held = $slurp->($p); $in_fn->($p) if $in_fn },
                                 wait_ms => 300, log => 0);
                  };
                  my $after = $slurp->($p);
                  $got{$name} = { err => $@, ran => $ran, after => $after eq $native ? 'native' : $after,
                                  held => index($held, qq("pid":$$)) >= 0 ? 1 : 0 };
              };
              $try->('judged-write', $dead, $by_write);
              $try->('judged-rename', $dead, $by_rename);
              $try->('running-write', '', undef, $by_write);
              $try->('running-rename', '', undef, $by_rename);
              my $cut = qq({"impl":"native-win","pid":42);
              $try->('cut-short', $cut);
              $got{'cut-short'}{after} = 'kept' if $got{'cut-short'}{after} eq $cut;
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
        $E->is(join(',', @{ $got{'cut-short'} }{qw(ran after)}), '0,kept', 'a record cut short that names native-win is kept');
        for my $n (qw(free dead)) {
            $E->is(join(',', @{ $got{$n} }{qw(err ran held after)}), ',1,1,', "$n: run with our record in the lock, which is cleared after");
        }
        $E->is(join(',', @{ $got{dies} }{qw(err ran held after)}), "from the code\n,1,1,", 'code that dies: our record is cleared, its error comes back');
    },
};
