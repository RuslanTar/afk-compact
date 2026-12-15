package idrange;
# lib/idrange.pm: the one id-range grammar. The copies' carry and lint (ledger.pm), the watcher's
# ledger reading (watch/shape.pm), the rulings index and `rulings show` (rulings.pm) read id ranges
# through it, so no two readers differ. Pure, no I/O.
#
# A range is two ids joined by
#   - `..` or `…` (spaces allowed; the second id may drop its kind: `U-1..16`),
#   - an en dash with no spaces (`U-63–U-71`, `U-6–7`),
#   - an en dash with spaces, the second id keeping its kind (`U-6 – U-9`; so `D-3 – 5 retries`
#     is no range),
#   - `to` or `through` (`U-1 to U-16`, `D-2 through D-4`),
#   - and, for ids typed on a command line only (cli), a plain hyphen (`U-1-U-16`, `U-1-16`).
# Both ids have one kind. A range is read low to high and names at most `max` ids.
#
#   re(kinds => 'UDX', bytes => 0, cli => 0) -> the compiled range regex (group 1: the kind). With
#     bytes, the same grammar over UTF-8 bytes (the watcher reads lines as bytes).
#   ids(text, kinds => 'UDX', max => 64, cli => 0) -> the ids one whole range names, low to high
#     (`U-3`), or () when the text is no range, has two kinds, runs high to low or is too long.
#   expand(text, kinds => 'UDXQ', max => 2000, cli => 1, have => {id => 1}) -> ([ids], [bad tokens]):
#     ids, reused ids (`U-5′`, `U-5'`) and ranges split at commas and spaces; a range stands for
#     each id in it and each reused id of it that `have` holds.
use strict;
use warnings;
use utf8;

our $PRIME = "\x{2032}";
my %CACHE;

sub _parts {
    my ($bytes) = @_;
    return $bytes ? ("\xe2\x80\xa6", "\xe2\x80\x93") : ("\x{2026}", "\x{2013}");
}

sub re {
    my (%o) = @_;
    my $kinds = $o{kinds} // 'UDX';
    my $key = join "\t", $kinds, ($o{bytes} ? 1 : 0), ($o{cli} ? 1 : 0);
    return $CACHE{$key} //= do {
        my ($ell, $en) = _parts($o{bytes});
        my $k = "[$kinds]";
        my $cli = $o{cli} ? "|-(?:\\g{-1}-)?[0-9]+" : '';
        my $s = "\\b($k)-[0-9]+(?:\\s*(?:\\.\\.|$ell)\\s*(?:$k-)?[0-9]+|$en(?:\\g{-1}-)?[0-9]+"
              . "|\\s*$en\\s*\\g{-1}-[0-9]+|\\s+(?:to|through)\\s+\\g{-1}-[0-9]+$cli)\\b";
        qr/$s/;
    };
}

sub ids {
    my ($text, %o) = @_;
    return () unless defined $text;
    my $kinds = $o{kinds} // 'UDX';
    my $max = $o{max} // 64;
    my ($ell, $en) = _parts($o{bytes});
    my $cli = $o{cli} ? '|-' : '';
    my ($k, $lo, $k2, $hi) = $text =~ /\A\s*([$kinds])-0*([0-9]+)\s*(?:\.\.|$ell|$en|\s(?:to|through)\s$cli)\s*(?:([$kinds])-)?0*([0-9]+)\s*\z/
        or return ();
    return () if (defined $k2 && $k2 ne $k) || $hi < $lo || $hi - $lo >= $max;
    return map { "$k-" . (0 + $_) } $lo .. $hi;
}

sub expand {
    my ($text, %o) = @_;
    my $kinds = $o{kinds} // 'UDXQ';
    my $max = $o{max} // 2000;
    my $have = $o{have} || {};
    my $s = defined $text ? $text : '';
    my $r = re(kinds => $kinds, cli => ($o{cli} // 1));
    my (@ids, @bad, %seen);
    my $add = sub { push @ids, $_[0] unless $seen{ $_[0] }++ };
    # ranges first (they may hold spaces: `U-1 to U-16`), then the single ids between them
    my $pos = 0;
    my @chunks;
    while ($s =~ /$r/g) {
        push @chunks, [0, substr($s, $pos, $-[0] - $pos)], [1, substr($s, $-[0], $+[0] - $-[0])];
        $pos = $+[0];
    }
    push @chunks, [0, substr($s, $pos)];
    for my $c (@chunks) {
        if ($c->[0]) {
            my @r = ids($c->[1], kinds => $kinds, max => $max, cli => ($o{cli} // 1));
            if (!@r) { push @bad, $c->[1]; next }
            for my $id (@r) {
                $add->($id);
                for (my $p = $PRIME; $have->{"$id$p"}; $p .= $PRIME) { $add->("$id$p") }
            }
            next;
        }
        for my $tok (grep { length } split /[\s,]+/, $c->[1]) {
            if ($tok =~ /\A([$kinds])-0*([0-9]+)((?:\x{2032}|')*)\z/) { $add->("$1-" . (0 + $2) . ($PRIME x length $3)) }
            else { push @bad, $tok }
        }
    }
    return (\@ids, \@bad);
}

1;
