# cmd/handoff.pl: `handoff read <path> [--part N]`, a handoff in parts of at most 40,000
# characters cut at section boundaries, each with its span and the command for the next one
# (lib/handoffread.pm). Read-only. Exit 0, 64 (usage), 70 (an unreadable file).
use strict;
use warnings;
use utf8;

package cmd_handoff;

exit(args::main(\&handoffread::cli, @ARGV));
