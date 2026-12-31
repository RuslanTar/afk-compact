#!/usr/bin/perl
# tools/lib/export-schema.pl: the allow list of `report` (plugin/helper/lib/watch/export_schema.pm)
# as one line of JSON. tools/build runs it and renders native/src/watchexport/schema_table.rs from
# the answer, so export_schema.pm stays the one source.
#
# Usage: export-schema.pl LIB   (LIB: the helper's lib folder)
# It loads export_schema.pm and jsonc.pm and reads no file or variable of the user's. A class it does
# not know is refused (exit 1 with its place): the export would drop its value in Perl, and in Rust
# there is no such class. So is an `our` name of export_schema.pm that is in neither %READ nor %SKIP.
use strict;
use warnings;

my ($lib) = @ARGV;
die "usage: export-schema.pl LIB\n" unless @ARGV == 1 && -f "$lib/watch/export_schema.pm";
unshift @INC, $lib;
require 'jsonc.pm';
require 'watch/export_schema.pm';

my %READ = map { $_ => 1 } qw($VERSION @BUILTIN_TOOLS %SCHEMA @CONTENT_KINDS %CONTENT @SECTION_KEEP);
my %SKIP = ('$SECTION_ID_RE' => 'a compiled pattern', '@MISS_REASON' => 'in the classes that use it');
open(my $fh, '<', "$lib/watch/export_schema.pm") or die "export_schema.pm: $!\n";
my %here;
while (my $l = <$fh>) { $here{$1} = 1 if $l =~ /^our ([\$\@%]\w+)/ }
close $fh;
my @new = grep { !$READ{$_} && !exists $SKIP{$_} } sort keys %here;
die "export_schema.pm has a table this tool does not know: @new (add it to \%READ or \%SKIP)\n" if @new;
my @gone = grep { !$here{$_} } sort(keys %READ, keys %SKIP);
die "export_schema.pm no longer has @gone\n" if @gone;

my %PLAIN = map { $_ => 1 } qw(num int bool hash actor slot word tool heading drop nonce id6 hex8 hex12 stamp ts version
    model rule window wsrc);

sub words {
    my ($at, @w) = @_;
    for my $w (@w) { die "export_schema.pm: $at: a word that is no plain text\n" if !defined $w || ref $w }
    return [ map { "$_" } @w ];
}

sub fields {
    my ($at, $f) = @_;
    die "export_schema.pm: $at is no hash\n" unless ref $f eq 'HASH';
    return [ map { [ $_, class("$at.$_", $f->{$_}) ] } sort keys %$f ];
}

sub class {
    my ($at, $c) = @_;
    if (defined $c && !ref $c) {
        die "export_schema.pm: $at: no class `$c`\n" unless $PLAIN{$c};
        return $c;
    }
    die "export_schema.pm: $at is no class\n" unless ref $c eq 'ARRAY' && defined $c->[0] && !ref $c->[0];
    my ($k, @a) = @$c;
    return [ $k, words($at, @a) ] if $k eq 'enum';
    return [ $k, words($at, @{ $a[0] }), words($at, @{ $a[1] }) ] if $k eq 'pre' && @a == 2;
    return [ $k, class($at, $a[0]) ] if $k eq 'list' && @a == 1;
    return [ $k, class($at, $a[0] // 'word') ] if $k eq 'counts' && @a <= 1;
    return [ $k, class($at, shift @a), words($at, @a) ] if $k eq 'or' && @a;
    return [ $k, fields($at, $a[0]) ] if $k eq 'obj' && @a == 1;
    die "export_schema.pm: $at: no class [$k ...] of that form\n";
}

no warnings 'once';
my $s = watch::export_schema::schema();
my @kinds = @watch::export_schema::CONTENT_KINDS;
for my $k (@kinds) {
    # content_kind's patterns: `<kind>/<12 hex>.md`, which the Rust side writes by hand
    my $re = $watch::export_schema::CONTENT{$k}{re};
    die "export_schema.pm: $k has another file name than <kind>/<12 hex>.md\n"
        unless $re eq qr{\A$k/[0-9a-f]{12}\.md\z} || $re =~ m{\A\(\?\^u?:\\A\Q$k\E/\[0-9a-f\]\{12\}\\\.md\\z\)\z};
}
die "export_schema.pm: %CONTENT and \@CONTENT_KINDS differ\n" if join(',', sort @kinds) ne join(',', sort keys %watch::export_schema::CONTENT);
binmode STDOUT;
print jsonc::encode_bytes(jsonc::obj(
    version => $watch::export_schema::VERSION,
    envelope => fields('envelope', watch::export_schema::envelope()),
    schema => [ map { [ $_, fields($_, $s->{$_}) ] } sort keys %$s ],
    builtin_tools => \@watch::export_schema::BUILTIN_TOOLS,
    section_keep => \@watch::export_schema::SECTION_KEEP,
    content => [ map { [ $_, $watch::export_schema::CONTENT{$_}{flag} ] } @kinds ],
)), "\n";
