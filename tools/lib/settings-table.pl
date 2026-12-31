#!/usr/bin/perl
# tools/lib/settings-table.pl: the tables of plugin/helper/lib/settings.pm that a settings read
# needs, as one line of JSON. tools/build runs it and renders native/src/corelib/settings_table.rs
# from the answer, so settings.pm stays the one source.
#
# Usage: settings-table.pl LIB   (LIB: the folder of settings.pm)
# It loads settings.pm and jsonc.pm, calls no settings function and reads no file or variable of
# the user's. Every `our` name of settings.pm must be in %READ (in the answer) or %SKIP (why not),
# so a new table there cannot be missed: exit 1 with the name.
use strict;
use warnings;

my ($lib) = @ARGV;
die "usage: settings-table.pl LIB\n" unless @ARGV == 1 && -f "$lib/settings.pm";
unshift @INC, $lib;
require 'jsonc.pm';
require 'settings.pm';

# in the answer: the key tables, and the words and caps under "values"
my %READ = map { $_ => 1 } qw(@KEYS %ENUM %SWITCH %FILE_ONLY %SAFE %NO_FLAG %TIGHTEN %ONOFF %WHOLE %HIDDEN %SECTION @SECTIONS %FLAG_ALIAS
    @IDLE_OFF_WORDS @IDLE_AUTO_WORDS $IDLE_INVALID $TEST_CONSENT_MARK $TICKET_DEFAULT $EXTRA_MAX
    $REPO_ROOTS_MAX $ALLOW_MAX $ALLOW_LEN $PROD_MAX $PROD_LEN @PROD_FALLBACK $PROTECTED_MAX $PROTECTED_LEN @FORMER_NAMES);
my %SKIP = (
    '%TYPE' => 'made from @KEYS', '%EXPORT' => 'made from @KEYS',
    '$TICKET_ID' => 'a compiled pattern', '$WILDCARD_RE' => 'a compiled pattern',
    (map { $_ => 'the settings commands alone read it' } qw(%RESET_KEEP %RESET_EFFECT %SOURCE_LABEL %KIND)),
);
open(my $fh, '<', "$lib/settings.pm") or die "settings.pm: $!\n";
my %here;
while (my $l = <$fh>) { $here{$1} = 1 if $l =~ /^our ([\$\@%]\w+)/ }
close $fh;
my @new = grep { !$READ{$_} && !exists $SKIP{$_} } sort keys %here;
die "settings.pm has a table this tool does not know: @new (add it to \%READ or \%SKIP)\n" if @new;
my @gone = grep { !$here{$_} } sort(keys %READ, keys %SKIP);
die "settings.pm no longer has @gone\n" if @gone;

no warnings 'once';
my %known = map { $_->[0] => 1 } @settings::KEYS;
for my $t (['%ENUM', \%settings::ENUM], ['%SWITCH', \%settings::SWITCH], ['%FILE_ONLY', \%settings::FILE_ONLY],
           ['%SAFE', \%settings::SAFE], ['%NO_FLAG', \%settings::NO_FLAG], ['%TIGHTEN', \%settings::TIGHTEN],
           ['%ONOFF', \%settings::ONOFF], ['%WHOLE', \%settings::WHOLE], ['%HIDDEN', \%settings::HIDDEN], ['%SECTION', \%settings::SECTION]) {
    my @odd = grep { !$known{$_} } sort keys %{ $t->[1] };
    die "settings.pm $t->[0] names no key of \@KEYS: @odd\n" if @odd;
}
my @odd = grep { !$known{ $settings::FLAG_ALIAS{$_} } } sort keys %settings::FLAG_ALIAS;
die "settings.pm \%FLAG_ALIAS: @odd name no key of \@KEYS\n" if @odd;

my @keys;
for my $k (@settings::KEYS) {
    my ($key, $type, $fallback, $class) = @$k;
    my @rule = ((exists $settings::FILE_ONLY{$key} ? 'file_only' : ()), (exists $settings::NO_FLAG{$key} ? 'no_flag' : ()),
                (exists $settings::TIGHTEN{$key} ? 'tighten' : ()));
    die "settings.pm: $key is in more than one of \%FILE_ONLY, \%NO_FLAG and \%TIGHTEN\n" if @rule > 1;
    die "settings.pm: $key: \%SAFE and \%FILE_ONLY differ\n" if (exists $settings::SAFE{$key}) != (exists $settings::FILE_ONLY{$key});
    push @keys, jsonc::obj(
        key => $key, type => $type, fallback => "$fallback", class => $class, rule => $rule[0] // 'open',
        safe => $settings::SAFE{$key}, tighten => $settings::TIGHTEN{$key} // [],
        section => $settings::SECTION{$key} // [],
        options => $settings::ENUM{$key} // [], switch => $settings::SWITCH{$key} // [],
        (map { $_->[0] => $_->[1]{$key} ? jsonc::true() : jsonc::false() }
            ['onoff', \%settings::ONOFF], ['whole', \%settings::WHOLE], ['hidden', \%settings::HIDDEN]));
}
my $v = jsonc::obj(
    idle_off_words => \@settings::IDLE_OFF_WORDS, idle_auto_words => \@settings::IDLE_AUTO_WORDS,
    idle_invalid => $settings::IDLE_INVALID, test_consent_mark => $settings::TEST_CONSENT_MARK,
    ticket_default => $settings::TICKET_DEFAULT,
    extra_max => $settings::EXTRA_MAX, repo_roots_max => $settings::REPO_ROOTS_MAX,
    allow_max => $settings::ALLOW_MAX, allow_len => $settings::ALLOW_LEN,
    prod_max => $settings::PROD_MAX, prod_len => $settings::PROD_LEN,
    former_names => \@settings::FORMER_NAMES,
    protected_max => $settings::PROTECTED_MAX, protected_len => $settings::PROTECTED_LEN,
    prod_fallback => [map { [$_->{id}, $_->{re}] } @settings::PROD_FALLBACK]);
binmode STDOUT;
print jsonc::encode_bytes(jsonc::obj(keys => \@keys, sections => \@settings::SECTIONS, flag_alias => { %settings::FLAG_ALIAS }, values => $v)), "\n";
