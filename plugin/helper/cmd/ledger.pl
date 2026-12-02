# cmd/ledger.pl: `ledger show|index|check`, an alias of `rulings` (cmd/rulings.pl, lib/rulings.pm),
# kept for the name the 0.1.20 drafts used.
use strict;
use warnings;
use utf8;

package cmd_ledger;

$rulings::CMD = "ledger";
exit(args::main(\&rulings::cli, @ARGV));
