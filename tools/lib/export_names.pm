package export_names;
# tools/lib/export_names.pm: a stand-in for every name the OS gives a Perl helper, for the reference
# round and build of tools/lib/export_words.py (helper port, the account-word need of
# tools/lib/scenarios.py; w-fs-7-devices). Loaded with -M before the program is compiled, so every
# later call of these builtins in the program and the libraries it loads takes the stand-in:
#
#   getpwuid($<)       the stand-in entry: name, real-name (gecos) field and home folder replaced
#                      (any other uid: the real entry); in scalar context the stand-in name
#   getpwnam(N)        the stand-in entry when N is the stand-in name or the real account name
#   getlogin           the stand-in name
#   getpwent           no entry (the user database cannot be walked)
#   POSIX::uname       the node name replaced by the stand-in host name (system name, release and
#                      machine as they are: the runner states those itself)
#   Sys::Hostname      the stand-in host name
#
# export_words.py also puts a `hostname`, `whoami` and `logname` stub first on the round's PATH,
# and a `perl` that loads this file, since the launcher clears PERL5OPT. So the list it writes is
# the same on every machine and no name the OS gives can reach it through the helper: a stand-in
# found in the reference export is a leak, and the list is not written.
#
#   perl -I tools/lib -Mexport_names -e 'print export_names::table()'
#     prints each stand-in (kind TAB value, one a line), then what the overridden calls return
#     (call TAB value), which export_words.py checks before the round.
use strict;
use warnings;
no warnings qw(once redefine);
use POSIX ();

our $ACCOUNT = 'zqaccountzq';
our @REAL_NAME = ('Zqrealzq', 'Zqgecoszq');
our $HOME_DIR = '/zqhomezq/' . $ACCOUNT;
our $HOST = 'zqhostzq.zqdomainzq';
(our $SHORT_HOST = $HOST) =~ s/\..*//s;
# the names an export's identity scan would look for under these stand-ins (identity_list's OS part)
our @IDENTITY = ($ACCOUNT, $HOME_DIR, @REAL_NAME, $HOST, $SHORT_HOST);

my $real_name = do { my @pw = CORE::getpwuid($<); $pw[0] };

sub _entry {
    my @pw = CORE::getpwuid($<);
    @pw = ($ACCOUNT, '*', $<, $(, '', '', '', '', '/bin/sh') unless @pw;
    @pw[0, 6, 7] = ($ACCOUNT, join(' ', @REAL_NAME), $HOME_DIR);
    return @pw;
}

BEGIN {
    *CORE::GLOBAL::getpwuid = sub {
        my ($uid) = @_;
        return CORE::getpwuid($uid) unless defined $uid && $uid == $<;
        return wantarray ? _entry() : $ACCOUNT;
    };
    *CORE::GLOBAL::getpwnam = sub {
        my ($n) = @_;
        my $ours = defined $n && (lc $n eq $ACCOUNT || (defined $real_name && $n eq $real_name));
        return CORE::getpwnam($n) unless $ours;
        return wantarray ? _entry() : $<;
    };
    *CORE::GLOBAL::getlogin = sub { return $ACCOUNT };
    *CORE::GLOBAL::getpwent = sub { return };
}

{
    my $uname = \&POSIX::uname;
    *POSIX::uname = sub { my @u = $uname->(@_); $u[1] = $HOST if @u > 1; return @u };
}
if (eval { require Sys::Hostname; 1 }) {
    *Sys::Hostname::hostname = sub { return $HOST };
}

sub table {
    my @pw = getpwuid($<);
    my $login = getlogin;
    my $pwn = getpwnam($ACCOUNT);
    return join('', map { "$_->[0]\t$_->[1]\n" }
        [ 'the account name', $ACCOUNT ], (map { [ 'a real-name word of the user database', $_ ] } @REAL_NAME),
        [ "the user database's home folder", $HOME_DIR ], [ 'the host name', $HOST ], [ 'the short host name', $SHORT_HOST ],
        [ 'call getpwuid name', $pw[0] // '' ], [ 'call getpwuid gecos', $pw[6] // '' ], [ 'call getpwuid dir', $pw[7] // '' ],
        [ 'call scalar getpwuid', scalar(getpwuid($<)) // '' ], [ 'call getlogin', $login // '' ],
        [ 'call getpwnam', defined $pwn && $pwn == $< ? 'uid' : '' ], [ 'call uname node', (POSIX::uname())[1] // '' ],
        [ 'call Sys::Hostname', defined &Sys::Hostname::hostname ? Sys::Hostname::hostname() : '' ]);
}

1;
