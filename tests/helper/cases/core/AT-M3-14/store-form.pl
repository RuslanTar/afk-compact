# AT-M3-14 setup: `perl store-form.pl TYPES OUT [alter]` writes TYPES with $.store as Claude Code
# 2.1.333 and later declare it: its calls' types named, with versioned overloads. `alter` changes
# one of those types.
use strict;
use warnings;

my ($in, $out, $mut) = @ARGV;
die "usage: TYPES OUT [alter]\n" unless defined $out;
open(my $fh, '<:raw', $in) or die "read $in: $!\n";
my $t = do { local $/; <$fh> };
close $fh;
$t =~ s{^(\s*)store: \{\s*?\n.*?^\1\};\n}{$1store: {\n$1    get: StoreGetCall;\n$1    set: StoreSetCall;\n$1    delete: StoreDeleteCall;\n$1    keys: () => Promise<string[]>;\n$1};\n}ms
    or die "$in: no store block\n";
my $types = <<'TS';
  export type StoreDeleteCall = {
      (key: string): Promise<void>;
      (key: string, options: StoreCondition): Promise<StoreDeleteResult>;
  };
  export type StoreGetCall = {
      (key: string): Promise<unknown>;
      (key: string, options: {
          isVersioned: true;
      }): Promise<StoreRead>;
  };
  export type StoreSetCall = {
      (key: string, value: unknown): Promise<void>;
      (key: string, value: unknown, options: StoreCondition): Promise<StoreSetResult>;
  };
TS
$types =~ s/value: unknown\): Promise<void>/value: string): Promise<void>/ if defined $mut && $mut eq 'alter';
open(my $o, '>:raw', $out) or die "write $out: $!\n";
print $o $t, $types;
close($o) or die "close $out: $!\n";
