#!/usr/bin/perl
# tools/lib/export_words.pl: the Perl half of tools/lib/export_words.py, which writes
# tools/lib/export_words.txt, the scenario runner's own copy of what the report export writes
# (helper port, the account-word need of tools/lib/scenarios.py; w-fs-7-devices).
# It runs only with tools/lib/export_names.pm loaded first (perl -I tools/lib -Mexport_names), so
# every name the OS gives (getpwuid, getpwnam, getlogin, POSIX::uname's node name, Sys::Hostname)
# is a stand-in; without it, it refuses to run.
#
# Usage: perl -I tools/lib -Mexport_names tools/lib/export_words.pl <helper dir> vocabulary
#          prints watch::export::vocabulary of the helper dir's Perl export, one word a line,
#          sorted: the words identity_list leaves out (its field names, event names and enum
#          values, the fixed file names and keys, the settings key names and enum values and the
#          README words), but the brand (a stand-in here) and the operating system's name and
#          architecture (POSIX::uname, read as empty here), which the runner adds at run time.
#        perl -I tools/lib -Mexport_names tools/lib/export_words.pl <helper dir> build <brand> <salt hex> <install id>
#          builds the report export of the watch folder that the environment names (HOME, as the
#          `report` call of a round would) with watch::export::build, the brand stand-in, no
#          plugin version, the OS name and architecture read as empty, the given salt (64 hex) and
#          install id (16 hex), and export_names' stand-ins (@export_names::IDENTITY: the account
#          name, its home folder, the real-name words, the host name and its short form) as the
#          identity list, as the round's own report call would under them. Prints one JSON object:
#          entries ([name, text] of each zip member, in zip order) and withheld, or refused (the
#          export's own refusal, such as `report: identity in the manifest`).
#
# It loads the core libraries main.pl loads, in its order (read from main.pl's own list), and runs
# ctx::init as main.pl does. The runner never runs it: export_words.py runs it on the repo's own
# plugin/helper and tools/lib/test_scenarios.py (ExportWords) pins the result, so a staged plugin
# under test never decides what the runner predicts.
use strict;
use warnings;
no warnings qw(once redefine);
use POSIX ();

my ($helper, $mode, @rest) = @ARGV;
die "usage: export_words.pl <helper dir> vocabulary | build <brand> <salt hex> <install id>\n"
    unless defined $helper && defined $mode
    && (($mode eq 'vocabulary' && !@rest) || ($mode eq 'build' && @rest == 3));
die "export_words: tools/lib/export_names.pm is not loaded (perl -I tools/lib -Mexport_names)\n"
    unless defined $export_names::ACCOUNT && @export_names::IDENTITY;
unshift @INC, "$helper/lib";
open(my $fh, '<', "$helper/main.pl") or die "export_words: $helper/main.pl: $!\n";
my $main = do { local $/; <$fh> };
close $fh;
# the core library list: main.pl's @CORE (0.1.4's lazy loader: a hook loads a subset, every
# other call all of @CORE), else the older `for my $lib (qw(...))` loop
my ($list) = $main =~ /^our \@CORE = qw\(([^)]*)\);/m;
($list) = $main =~ /for my \$lib \(qw\(([^)]*)\)\)/ unless defined $list;
die "export_words: no core library list in $helper/main.pl\n" unless defined $list;
require "$_.pm" for split ' ', $list;
ctx::init($helper);
require watch::export;
binmode STDOUT;

if ($mode eq 'vocabulary') {
    my $brand = 'zz-brand-zz';
    my $words = do {
        local *POSIX::uname = sub { () };
        watch::export::vocabulary($brand);
    };
    delete $words->{$brand};
    print "$_\n" for sort keys %$words;
    exit 0;
}

my ($brand, $salt_hex, $iid) = @rest;
die "export_words: salt is not 64 hex digits\n" unless $salt_hex =~ /\A[0-9a-f]{64}\z/;
die "export_words: install id is not 16 hex digits\n" unless $iid =~ /\A[0-9a-f]{16}\z/;
my %seed = (sid => 'unknown');
$seed{sha256} = \&sha::hex256 if defined &sha::hex256;
my $ctx = watch::ctx::init(\%seed);
$ctx->{brand} = $brand;
$ctx->{plugin_version} = undef;
my $res = eval {
    local *POSIX::uname = sub { () };
    watch::export::build($ctx, salt => pack('H*', $salt_hex), install_id => $iid, identity => [@export_names::IDENTITY],
                         now => $ctx->{now}, max_bytes => undef);
};
unless ($res) {
    (my $why = $@ // 'no result') =~ s/\s+\z//;
    print watch::json::encode({ refused => $why }), "\n";
    exit 0;
}
print watch::json::encode({ entries => [ map { [ $_->[0], $_->[1] ] } @{ $res->{entries} } ],
                            withheld => $res->{withheld} }), "\n";
exit 0;
