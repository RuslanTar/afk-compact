# cmd/rulings.pl: the session's rulings index (lib/rulings.pm). `ledger show|index` is an alias.
#   rulings show --sid S [--cwd DIR] <ids>…  -> the stored rows of the ids asked for (`U-7`,
#     `D-7′`, `Q-26`, `1a2b3c4d:U-5`, ranges: `U-1–U-16`, `U-1 to U-16`, `U-1..16`), each row's
#     line byte for byte, then one `  · ` line of what code knows about it (state, part
#     replacements, provenance, drift, the other session); the ids the index lacks on a last line
#     `not in the rulings index: <ids>`. The states rest on the session's last window check when no row that
#     can be an input follows it, else on that check run again now, in memory (VERDICT-19 rule 2), else a first
#     line says the check is older than an input. Read-only: no cache, no pin, no log row is written.
#   rulings index --sid S [--cwd DIR]  -> builds the index (or finds the cache current), writes the
#     cache <watch>/<sid>/rulings/index.json (0600, no ruling text) and prints one JSON line of
#     counts, never text.
#   rulings check --sid S [--cwd DIR] --transcript PATH  -> checks the quotes no pin holds yet
#     against the transcript (rulings::check_quotes), writes their pins
#     (<watch>/<sid>/rulings/pins.json: ids, quote hashes, provenance, times) and the cache, and
#     prints one JSON line of counts.
#   rulings pages --sid S [--cwd DIR] [--source S] [--transcript PATH] [--page N]  -> page N of the
#     rulings pages as the hooks print it, or one JSON line of what the pages hold
#     (lib/rulingspages.pm). Read-only.
# Exit 0, 64 (usage), 70.
use strict;
use warnings;
use utf8;

package cmd_rulings;

if (@ARGV && $ARGV[0] eq 'pages') {
    shift @ARGV;
    require "rulingspages.pm";
    exit(args::main(\&rulingspages::cli, @ARGV));
}
exit(args::main(\&rulings::cli, @ARGV));
