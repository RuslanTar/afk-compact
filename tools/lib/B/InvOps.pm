package B::InvOps;
# perl -I<helper lib> -I tools/lib -MO=InvOps FILE
#
# A compiler backend for the inventory-gen tests (tools/lib/test_inventory_gen.py). It
# compiles FILE (it does not run it) and prints one line per op of these kinds, from the file's
# main code, every named sub the file defines, and every anonymous sub inside them (found in
# the pads, so closures and nested anonymous subs count too):
#   rx <op> <line> <pattern>   match, subst, qr, split, trans, transr; <pattern> is the
#                              compiled constant pattern text with \t, \n and \\ escaped and each character
#                              above 127 as \x{..} (its code point), or
#                              `-` (a runtime pattern, a split with no pattern, a tr)
#   st <op> <line>             the file tests (ft*), stat, lstat, readlink, symlink
# <line> is the line of the statement (the nearest COP before the op in tree order).
use strict;
use warnings;
use B qw(main_root main_cv class);

my %RX = map { $_ => 1 } qw(match subst qr split trans transr);
my %ST = map { $_ => 1 } qw(stat lstat readlink symlink);

sub compile {
    return sub {
        my $file = $0;
        my (%seen, @queue);
        my $line = 0;
        my $want = sub {
            my ($cv) = @_;
            return unless $cv && class($cv) eq 'CV' && ${$cv};
            return if $seen{ ${$cv} }++;
            return if $cv->XSUB;
            my $f = eval { $cv->FILE } // '';
            return unless $f eq $file;
            push @queue, $cv;
        };
        my $walk;
        $walk = sub {
            my ($op) = @_;
            return unless $op && ${$op};
            my $name = $op->name;
            my $cls = class($op);
            if ($cls eq 'COP') {
                $line = $op->line;
            } elsif ($RX{$name}) {
                my $pat = '-';
                if ($cls eq 'PMOP') {
                    my $p = eval { $op->precomp };
                    if (defined $p) {
                        $p =~ s/\\/\\\\/g;
                        $p =~ s/\t/\\t/g;
                        $p =~ s/\n/\\n/g;
                        $p =~ s/([^\x00-\x7f])/sprintf('\\x{%x}', ord $1)/ge;
                        $pat = $p;
                    }
                }
                print "rx\t$name\t$line\t$pat\n";
            } elsif ($name =~ /\Aft/ || $ST{$name}) {
                print "st\t$name\t$line\n";
            }
            if ($op->flags & B::OPf_KIDS) {
                for (my $k = $op->first; ${$k}; $k = $k->sibling) {
                    $walk->($k);
                }
            }
            if ($cls eq 'PMOP' && $name eq 'subst') {
                my $r = eval { $op->pmreplroot };
                $walk->($r) if $r && ref($r) && $r->can('name') && ${$r};
            }
        };
        my $pads = sub {
            my ($cv) = @_;
            my $pl = eval { $cv->PADLIST } or return;
            return unless ref($pl) && $pl->can('ARRAY');
            my @pl = $pl->ARRAY;
            return unless @pl > 1 && $pl[1] && $pl[1]->can('ARRAY');
            for my $sv ($pl[1]->ARRAY) {
                $want->($sv) if ref($sv) && class($sv) eq 'CV';
            }
        };
        # named subs: every stash, every glob with code defined in this file
        my %stash_seen;
        my $stashes;
        $stashes = sub {
            my ($pkg) = @_;
            no strict 'refs';
            my $st = \%{ $pkg . '::' };
            return if $stash_seen{"$st"}++;
            for my $k (sort keys %$st) {
                if ($k =~ /::\z/) {
                    next if $k eq 'main::';
                    $stashes->(($pkg eq 'main' ? '' : $pkg . '::') . substr($k, 0, -2));
                    next;
                }
                my $g = $st->{$k};
                next unless ref(\$g) eq 'GLOB';
                my $code = *{$g}{CODE} or next;
                $want->(B::svref_2object($code));
            }
        };
        $stashes->('main');
        $line = 0;
        $walk->(main_root);
        $pads->(main_cv);
        while (my $cv = shift @queue) {
            $line = 0;
            $walk->($cv->ROOT);
            $pads->($cv);
        }
    };
}

1;
