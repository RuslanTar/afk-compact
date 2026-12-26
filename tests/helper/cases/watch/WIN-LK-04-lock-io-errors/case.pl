# lock::with when the lock file cannot be read or written. A child perl makes every read, or every
# write from some byte on, of that one file fail.
#   read: the read fails (as it does on Windows while another process holds a byte-range lock): the
#     lock counts as held, so the call waits, gives up and leaves the file alone.
#   write, part: a full disk (ENOSPC), at once or after 12 bytes of our record: the call releases
#     the lock and dies, and the caller's code does not run without a record to protect it. What it
#     leaves does not block a later call, also when the file could not be emptied again.
#   native: the write fails, and a native Windows helper's record is in the file by then: it stays.
#   short: each write takes 7 bytes only: the whole record is written before the code runs.
# Control (none): the same record, readable, is taken over (its pid has ended).
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $code = <<'PERL';
use strict;
use warnings;
use Errno ();
our ($INO, $MODE, $DONE) = (0, '', 0);
our ($PATH, $NATIVE) = ($ARGV[1], qq({"impl":"native-win","pid":4242}\n));
sub on { my ($fh, @m) = @_; return 0 unless $INO && grep { $_ eq $MODE } @m; my @s = stat $fh; return @s && $s[1] == $INO }
BEGIN {
    no strict 'refs';
    *CORE::GLOBAL::readline = sub (;*) {
        my $fh = ref $_[0] || ref \$_[0] eq 'GLOB' ? $_[0] : \*{ caller() . "::$_[0]" };
        if (main::on($fh, 'read')) { $! = Errno::EIO(); return }
        return CORE::readline($fh);
    };
    *CORE::GLOBAL::sysread = sub (*\$$;$) {
        if (main::on($_[0], 'read')) { $! = Errno::EIO(); return undef }
        return CORE::sysread($_[0], ${ $_[1] }, $_[2], $_[3] // 0);
    };
    *CORE::GLOBAL::syswrite = sub (*$;$$) {
        my ($fh, $buf, $len, $off) = @_;
        $off //= 0;
        $len //= length($buf) - $off;
        if (main::on($fh, 'native')) {
            open(my $o, '>>', $main::PATH) or die "$main::PATH: $!";
            CORE::syswrite($o, $main::NATIVE);
            close $o;
            $! = Errno::ENOSPC();
            return undef;
        }
        if (main::on($fh, 'write') || (main::on($fh, 'part') && $main::DONE)) { $! = Errno::ENOSPC(); return undef }
        $len = 12 if main::on($fh, 'part') && $len > 12;
        $len = 7 if main::on($fh, 'short') && $len > 7;
        my $n = CORE::syswrite($fh, $buf, $len, $off);
        $main::DONE += $n if defined $n;
        return $n;
    };
}
my ($lib, $path, $mode) = @ARGV;
unshift @INC, $lib;
require $_ for qw(util.pm jsonc.pm identity.pm rc.pm lock.pm);
my $slurp = sub { open(my $r, '<', $path) or return ''; my $t = join '', <$r>; return $t };
open(my $w, '>', $path) or die "$path: $!";
print {$w} '{"sid":"o","actor":"main","pid":999999999,"pid_lstart":"x","host":"' . identity::host() . qq("}\n);
close $w;
my $first = $slurp->();
($INO, $MODE) = ((stat $path)[1], $mode);
my ($ran, $whole) = (0, 0);
my $try = sub {
    $ran = 0;
    eval { lock::with($path, { sid => 's', actor => 'main' }, sub { $ran = 1; $whole = eval { jsonc::decode($slurp->()) } ? 1 : 0 }, wait_ms => 300, log => 0) };
    (my $err = $@) =~ s/\s+\z//;
    $err =~ s/\Q$path\E.*/PATH/;
    return "err=$err ran=$ran";
};
print $try->();
($INO, $MODE) = (0, '');
my $left = $slurp->();
print $mode eq 'read' ? ' kept=' . ($left eq $first ? 1 : 0) : ' left=' . length $left;
print ' native=' . ($left eq $NATIVE ? 1 : 0) if $mode eq 'native';
print " whole=$whole" if $mode =~ /short|none/;
if ($mode =~ /write|part/) {
    print ' later: ', $try->();
    # the file could not be emptied: the first bytes of our record are still there
    open($w, '>', $path) or die "$path: $!";
    print {$w} '{"actor":"mai';
    close $w;
    print ' cut: ', $try->();
}
print "\n";
PERL
+{
    steps => [
        { call => 'code', code => sub {
              open(my $w, '>', "$dir/child.pl") or die "child.pl: $!";
              print {$w} $code;
              close $w;
              for my $mode (qw(none read write part native short)) {
                  open(my $p, '-|', $^X, "$dir/child.pl", "$T::REPO/plugin/helper/lib", "$dir/$mode.lock", $mode) or die "perl: $!";
                  local $/;
                  $got{$mode} = <$p> // '';
                  close $p;
              }
          } },
    ],
    expect => sub {
        my ($E) = @_;
        $E->is($got{read}, "err=lock-timeout ran=0 kept=1\n", 'a lock file that cannot be read counts as held');
        for my $m (qw(write part)) {
            $E->is($got{$m}, "err=lock write PATH ran=0 left=0 later: err= ran=1 cut: err= ran=1\n", "$m: the code is not run, and a later call gets the lock");
        }
        $E->is($got{native}, "err=lock write PATH ran=0 left=33 native=1\n", "native: another writer's record is not emptied");
        $E->is($got{short}, "err= ran=1 left=0 whole=1\n", 'short writes: the whole record is written first');
        $E->is($got{none}, "err= ran=1 left=0 whole=1\n", 'control: the same record, readable, is taken over');
    },
};
