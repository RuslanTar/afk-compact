#!/usr/bin/perl
# tests/windows/kit/cwd-abs-path.pl: the kit's x-step x-cwd-abs-path (tests/windows/kit/x-steps.json),
# for an open question. On the PC, AT-P5-05 skills (SKL-06) got `inventory ... REFUSED: not-found`
# for a folder with a non-ASCII name. The triage's reading: skills::util::abs_path gives
# Cwd::abs_path a character string, and where abs_path is the pure-Perl Cwd::fast_abs_path
# (Cygwin and MSYS builds) the name comes back encoded twice; the core's util::real_path turns
# the path into bytes first. That reading was reproduced on a Mac with fast_abs_path called by
# hand; whether Git for Windows' perl takes that path is what this prints.
#
# Prints, and always exits 0 once it has run (a fact, not a test):
#   abs_path: fast|xs      \&Cwd::abs_path == \&Cwd::fast_abs_path (want fast on the PC)
#   perl: <version> <osname>; Cwd <version>
#   <function>(<target>, <form>): same|double-encoded|other|undef ...
# for Cwd::abs_path and Cwd::fast_abs_path, each given the path of a new folder r<U+00E4>ume and of a
# file in it (under TMPDIR, the kit's w/t; removed at the end) as characters (decoded, as skills::util::abs_path
# passes it) and as bytes (as util::real_path passes it). fast_abs_path takes a folder by chdir
# and getcwd (bytes back) and a file by its folder's answer joined to the file's name, so a
# file's path given as characters joins getcwd's bytes to a character string, which reads those
# bytes as Latin-1. "same" means the answer ends in the target's own name (UTF-8 bytes on disk),
# "double-encoded" that it ends in those bytes encoded once more.
# ASCII source on purpose: no `use utf8`, the name is built from its code point. Cwd is the only
# module it loads: the floor rule of tests/helper/run.pl treats Encode as not guaranteed, and no
# kit step had loaded a module past Cwd under Git for Windows' perl, so the conversions are the
# built-in utf8::encode and utf8::decode (a byte string read as Latin-1 is that string itself)
# and the work folder is made by hand. The abs_path line comes first, so it prints even when a
# later line fails.
use strict;
use warnings;
use Cwd ();

my $kind = \&Cwd::abs_path == \&Cwd::fast_abs_path ? 'fast' : 'xs';
print "abs_path: $kind\n";
printf "perl: %s %s; Cwd %s\n", $^V, $^O, $Cwd::VERSION // 'unknown';

# the UTF-8 bytes of a character string, and the characters of a UTF-8 byte string (copies)
sub to_bytes { my ($s) = @_; utf8::encode($s); return $s }
sub to_chars { my ($s) = @_; utf8::decode($s); return $s }

my $tmp = $ENV{TMPDIR} // $ENV{TEMP} // '/tmp';
$tmp =~ s{[/\\]+$}{};
my $base;
for my $n (1 .. 50) {
    my $try = sprintf '%s/cwd-abs-%d-%d', $tmp, $$, $n;
    if (mkdir $try) { $base = $try; last }
}
defined $base or do { print "no work folder under $tmp: $!\n"; exit 0 };
my $dir = to_bytes("r\x{e4}ume");
my @made = ("$base/$dir/SKILL.md", "$base/$dir", $base);
END { if (@made) { unlink $made[0]; rmdir $made[1]; rmdir $made[2] } }
mkdir "$base/$dir" or do { print "mkdir failed: $!\n"; exit 0 };
open(my $fh, '>', "$base/$dir/SKILL.md") or do { print "write failed: $!\n"; exit 0 };
close $fh;

for my $target (['folder', $dir], ['file', "$dir/SKILL.md"]) {
    my $tail = $target->[1];
    # its UTF-8 bytes, each read as a Latin-1 character, encoded once more
    my $twice = to_bytes($tail);
    my $chars = to_chars("$base/$tail");
    for my $fn (['abs_path', \&Cwd::abs_path], ['fast_abs_path', \&Cwd::fast_abs_path]) {
        for my $form (['characters', $chars], ['bytes', "$base/$tail"]) {
            local $!;
            my $got = eval { $fn->[1]->($form->[1]) };
            my $what;
            if (!defined $got) {
                $what = 'undef' . ($@ ? ' (died: ' . (split /\n/, $@)[0] . ')' : $! ? " ($!)" : '');
            } else {
                my $b = utf8::is_utf8($got) ? to_bytes($got) : $got;
                $what = substr($b, -length($tail) - 1) eq "/$tail" ? 'same'
                      : substr($b, -length($twice) - 1) eq "/$twice" ? 'double-encoded' : 'other';
                my ($end) = $b =~ m{([^/\\]*(?:[/\\][^/\\]*)?)$};
                $what .= sprintf ' (ends %s, utf8 flag %s)', unpack('H*', $end), utf8::is_utf8($got) ? 'on' : 'off';
            }
            print "$fn->[0]($target->[0], $form->[0]): $what\n";
        }
    }
}
exit 0;
