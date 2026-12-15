package handoffread;
# lib/handoffread.pm: `handoff read`, a handoff (or any saved copy) in parts a whole Read returns
# whole (owner-rulings design §4.3: a whole Read is returned whole up to about 57 KB and cut from
# about 62 KB, silently).
#   - Parts of at most $PART_MAX characters, cut at section boundaries: whole `## ` sections packed
#     in order; a section longer than a part is cut at line ends, a line longer than a part at
#     $PART_MAX characters. No text is left out or repeated: the parts joined are the file.
#   - Each part opens with one line naming the part, its character span, the file's size and the
#     path, and ends with the command for the next part (or `end of file`).
# Read-only: nothing is written, no row is logged.
use strict;
use warnings;
use utf8;

our $PART_MAX = 40000;
# the most of a file this reads (the largest handoff measured was 140 KB)
our $FILE_MAX = 16 * 1024 * 1024;

# spans(text) -> [[from, to]…]: character offsets (to exclusive) of the parts.
sub spans {
    my ($t, $max) = @_;
    $max //= $PART_MAX;
    my $len = length $t;
    return [[0, 0]] unless $len;
    # the section starts: offset 0 and every line that begins `## `
    my @cut = (0);
    while ($t =~ /\n(?=## )/g) { push @cut, pos($t) }
    push @cut, $len;
    my @units;
    for my $i (0 .. $#cut - 1) {
        my ($a, $b) = @cut[$i, $i + 1];
        next if $b <= $a;
        if ($b - $a <= $max) { push @units, [$a, $b]; next }
        # a long section: line ends, then hard cuts
        my $p = $a;
        while ($p < $b) {
            my $end = $p + $max < $b ? $p + $max : $b;
            if ($end < $b) {
                my $nl = rindex($t, "\n", $end - 1);
                $end = $nl + 1 if $nl >= $p;
            }
            push @units, [$p, $end];
            $p = $end;
        }
    }
    my @parts;
    for my $u (@units) {
        if (@parts && $u->[1] - $parts[-1][0] <= $max) { $parts[-1][1] = $u->[1] }
        else { push @parts, [@$u] }
    }
    return \@parts;
}

sub _n { my $n = reverse $_[0]; $n =~ s/(\d{3})(?=\d)/$1,/g; return scalar reverse $n }

# part(path, n) -> (text, parts count) | die
sub part {
    my ($path, $n) = @_;
    my $raw = util::read_file(util::fsb($path), $FILE_MAX);
    die "cannot read $path\n" unless defined $raw;
    my $t = util::text($raw);
    my $sp = spans($t);
    die "usage: $path has " . scalar(@$sp) . ' part' . (@$sp == 1 ? '' : 's') . "\n" if $n > @$sp;
    my ($a, $b) = @{ $sp->[ $n - 1 ] };
    return (substr($t, $a, $b - $a), scalar @$sp, $a, $b, length $t);
}

# cli(verb, argv…) -> exit code: `handoff read <path> [--part N]`.
sub cli {
    my ($verb, @argv) = @_;
    die "usage: handoff read <path> [--part N]\n" unless defined $verb && $verb eq 'read';
    my ($opt, $rest) = args::parse(\@argv, known => [qw(part)]);
    die "usage: handoff read <path> [--part N]\n" unless @$rest == 1;
    my $n = $opt->{part} // 1;
    die "usage: --part is a whole number from 1\n" unless $n =~ /\A[1-9][0-9]{0,3}\z/;
    my $path = util::text($rest->[0]);
    my ($text, $count, $a, $b, $len) = part($path, $n);
    my $store = eval { ctx::store_cmd() };
    $text =~ s/\n\z//;
    args::out("[handoff read \x{b7} part $n of $count \x{b7} characters " . _n($a + 1) . "\x{2013}" . _n($b) . ' of ' . _n($len) . " \x{b7} $path]");
    args::out($text);
    my $word = eval { ctx::store_word($path) } // "'$path'";
    args::out($n < $count ? '[next: `' . (defined $store ? "$store " : '') . "handoff read $word --part " . ($n + 1) . '`]' : '[end of file]');
    return 0;
}

1;
