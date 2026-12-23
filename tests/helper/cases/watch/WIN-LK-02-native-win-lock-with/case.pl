# lock::with itself against a record a native Windows helper wrote (impl native-win): it waits its
# whole wait_ms, dies lock-timeout, never runs the caller's code and leaves the record byte for byte,
# also when the record's pid is this process's own number (a Windows pid that happens to equal $$)
# and when the record holds a key named corrupt (the reader's own mark for a record it cannot
# decode). Controls: a record without impl whose pid has ended,
# and one that is no JSON, are taken over at once.
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $try = sub {
    my ($name, $text) = @_;
    my $p = "$dir/$name.lock";
    open(my $w, '>:raw', $p) or die "$p: $!";
    print {$w} $text;
    close $w;
    my ($ran, $t0) = (0, util::clock_ms());
    eval { lock::with($p, { sid => $T::SID, actor => 'main' }, sub { $ran = 1 }, wait_ms => 300, log => 0) };
    my $err = $@;
    my $ms = util::clock_ms() - $t0;
    open(my $r, '<:raw', $p) or die "$p: $!";
    local $/;
    my $after = <$r> // '';
    $got{$name} = { ran => $ran, err => $err, waited => $ms > 300 ? 1 : 0, kept => $after eq $text ? 1 : 0 };
};
+{
    steps => [
        { call => 'code', code => sub {
              require $_ for qw(util.pm jsonc.pm identity.pm rc.pm lock.pm);
              my $h = identity::host();
              my $rec = sub { my ($pid, $more) = @_; qq({"sid":"o","actor":"main","pid":$pid,"pid_lstart":"x","host":"$h"$more}\n) };
              $try->('native', $rec->(999999999, ',"impl":"native-win"'));
              $try->('native-own-pid', $rec->($$, ',"impl":"native-win"'));
              $try->('native-corrupt-key', $rec->(999999999, ',"impl":"native-win","corrupt":true'));
              $try->('ended', $rec->(999999999, ''));
              $try->('no-json', "{not json\n");
          } },
    ],
    expect => sub {
        my ($E) = @_;
        for my $n (qw(native native-own-pid native-corrupt-key)) {
            $E->is($got{$n}{err}, "lock-timeout\n", "$n: gives up");
            $E->is(join(',', @{ $got{$n} }{qw(ran waited kept)}), '0,1,1', "$n: not run, waited, record kept");
        }
        for my $n (qw(ended no-json)) {
            $E->is(join(',', $got{$n}{err}, @{ $got{$n} }{qw(ran waited)}), ',1,0', "$n: taken over at once");
        }
    },
};
