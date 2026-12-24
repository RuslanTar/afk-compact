# lock::with on a lock file whose bytes cannot be read (the read fails, as it does on Windows while
# another process holds a byte-range lock): the lock counts as held, so the call waits, gives up,
# does not run the caller's code and leaves the file alone. A child perl makes every read of that
# one file fail with EIO, for both ways perl reads a handle. Control: the same record, readable, is
# taken over (its pid has ended).
use File::Temp ();
my %got;
my $dir = File::Temp->newdir;
my $code = <<'PERL';
use strict;
use warnings;
use Errno ();
our $INO = 0;
sub bad { my ($fh) = @_; return 0 unless $INO; my @s = stat $fh; return @s && $s[1] == $INO }
BEGIN {
    no strict 'refs';
    *CORE::GLOBAL::readline = sub (;*) {
        my $fh = ref $_[0] || ref \$_[0] eq 'GLOB' ? $_[0] : \*{ caller() . "::$_[0]" };
        if (main::bad($fh)) { $! = Errno::EIO(); return }
        return CORE::readline($fh);
    };
    *CORE::GLOBAL::sysread = sub (*\$$;$) {
        if (main::bad($_[0])) { $! = Errno::EIO(); return undef }
        return CORE::sysread($_[0], ${ $_[1] }, $_[2], $_[3] // 0);
    };
}
my ($lib, $path, $fail) = @ARGV;
unshift @INC, $lib;
require $_ for qw(util.pm jsonc.pm identity.pm rc.pm lock.pm);
open(my $w, '>', $path) or die "$path: $!";
print {$w} '{"sid":"o","actor":"main","pid":999999999,"pid_lstart":"x","host":"' . identity::host() . qq("}\n);
close $w;
my $size = -s $path;
$INO = (stat $path)[1] if $fail;
my $ran = 0;
eval { lock::with($path, { sid => 's', actor => 'main' }, sub { $ran = 1 }, wait_ms => 300, log => 0) };
(my $err = $@) =~ s/\s+\z//;
print "err=$err ran=$ran kept=", ((-s $path) == $size ? 1 : 0), "\n";
PERL
+{
    steps => [
        { call => 'code', code => sub {
              open(my $w, '>', "$dir/child.pl") or die "child.pl: $!";
              print {$w} $code;
              close $w;
              for my $fail (0, 1) {
                  open(my $p, '-|', $^X, "$dir/child.pl", "$T::REPO/plugin/helper/lib", "$dir/$fail.lock", $fail) or die "perl: $!";
                  local $/;
                  $got{$fail} = <$p> // '';
                  close $p;
              }
          } },
    ],
    expect => sub {
        my ($E) = @_;
        $E->is($got{1}, "err=lock-timeout ran=0 kept=1\n", 'a lock file that cannot be read counts as held');
        $E->is($got{0}, "err= ran=1 kept=0\n", 'control: the same record, readable, is taken over');
    },
};
