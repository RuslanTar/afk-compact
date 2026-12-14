#!/usr/bin/perl
# tools/lib/cli-vectors.pl: runs the parser-level vectors of tests/contract/cli.json with the
# helper's own code (contract-cli; `tools/contract-cli --check --vectors` calls it).
#
# Usage: perl tools/lib/cli-vectors.pl <helper lib dir> < requests.json > results.json
# A request is {"kind": "args"|"getopt"|"decode"|"sid"|"since", ...}:
#   args    {argv, known?, bools?, multi?}  -> {opt, rest} or {error, exit: 64}   (args::parse)
#   getopt  {spec, argv}                    -> {opt, keep?, rest} or {error, exit: 64}
#                                              (skills::cli::opts; `name=s{1,} => \@keep` is an
#                                              array destination, returned as keep)
#   decode  {bytes: hex}                    -> {decoded, chars: [hex code points]} (skills::util::text)
# Every scalar comes back as a string (Perl does not say which it held): 0 and 1 for false and true.
#   sid     {session_id_json}               -> {sid, valid} (jsonc::decode, Perl's string, args::valid_sid)
#   since   {since}                         -> {taken, as} (watch::export::_since; as: local
#                                              `YYYY-MM-DD HH:MM local`)
# Strings in argv, spec and since are UTF-8 text in the JSON; argv items go to the parsers as
# bytes, the way the launcher passes them. Results come back in request order.
use strict;
use warnings;

my $lib = shift @ARGV or die "usage: cli-vectors.pl <helper lib dir>\n";
unshift @INC, $lib;
require settings;
require args;
require jsonc;
require skills::util;
require skills::cli;
require watch::export;
require POSIX;

require JSON::PP;
local $/;
my $in = <STDIN>;
my $req = JSON::PP->new->utf8->decode($in);
my @out;
for my $r (@$req) {
    my $k = $r->{kind} // '';
    my $res = eval { _run($k, $r) };
    $res = { error => "runner: $@" } unless defined $res;
    push @out, $res;
}
binmode STDOUT;
print _enc(\@out), "\n";

sub _bytes { my ($s) = @_; my $b = $s; utf8::encode($b) if utf8::is_utf8($b); return $b }

sub _run {
    my ($k, $r) = @_;
    if ($k eq 'args') {
        my @argv = map { _bytes($_) } @{ $r->{argv} };
        my %o = (bools => $r->{bools} || [], multi => $r->{multi} || []);
        $o{known} = $r->{known} if $r->{known};
        my ($opt, $rest) = eval { args::parse(\@argv, %o) };
        if (!$opt) { (my $e = $@) =~ s/\n.*//s; return { error => $e, exit => 64 } }
        return { opt => $opt, rest => $rest };
    }
    if ($k eq 'getopt') {
        my @argv = map { skills::util::text(_bytes($_)) } @{ $r->{argv} };
        my (@keep, @spec);
        for my $s (@{ $r->{spec} }) {
            if ($s =~ /\A(\S+)\s*=>\s*\\\@keep\z/) { push @spec, $1, \@keep } else { push @spec, $s }
        }
        my $o = eval { skills::cli::opts(\@argv, @spec) };
        if (!$o) {
            my $e = $@;
            return { error => (ref $e ? $e->{why} : "$e"), exit => 64 };
        }
        my %res = (opt => $o, rest => \@argv);
        $res{keep} = \@keep if grep { /=>/ } @{ $r->{spec} };
        return \%res;
    }
    if ($k eq 'decode') {
        my $b = pack('H*', $r->{bytes});
        my $t = skills::util::text($b);
        return { decoded => (utf8::is_utf8($t) ? 1 : 0), chars => [ map { sprintf('%02X', ord) } split //, $t ] };
    }
    if ($k eq 'sid') {
        my $j = jsonc::decode('{"session_id":' . $r->{session_id_json} . '}');
        my $v = $j->{session_id};
        return { sid => undef, valid => 0 } unless defined $v;
        my $s = ref $v ? ($$v ? 'true' : 'false') : "" . $v;
        return { sid => $s, valid => (args::valid_sid($s) ? 1 : 0) };
    }
    if ($k eq 'since') {
        my $t = watch::export::_since($r->{since}, time());
        return { taken => 0 } if !defined $t || $t eq 'bad';
        return { taken => 1, as => POSIX::strftime('%Y-%m-%d %H:%M local', localtime($t)) };
    }
    return { error => "unknown kind $k" };
}

sub _u {
    my ($c) = @_;
    return sprintf('\\u%04x', $c) if $c <= 0xFFFF;
    return sprintf('\\u{%X}', $c) if $c > 0x10FFFF;
    $c -= 0x10000;
    return sprintf('\\u%04x\\u%04x', 0xD800 + ($c >> 10), 0xDC00 + ($c & 0x3FF));
}

# JSON out (keys sorted; strings as UTF-8; byte strings read as Latin-1 characters)
sub _enc {
    my ($v) = @_;
    return 'null' unless defined $v;
    if (ref $v eq 'HASH') { return '{' . join(',', map { _str($_) . ':' . _enc($v->{$_}) } sort keys %$v) . '}' }
    if (ref $v eq 'ARRAY') { return '[' . join(',', map { _enc($_) } @$v) . ']' }
    if (ref $v) { return $$v ? '"1"' : '"0"' }
    return _str($v);
}

sub _str {
    my ($s) = @_;
    $s =~ s/([\\"])/\\$1/g;
    $s =~ s/([\x00-\x1f])/sprintf('\\u%04x', ord $1)/ge;
    $s =~ s/([^\x00-\x7f])/_u(ord $1)/ge;
    return qq("$s");
}
