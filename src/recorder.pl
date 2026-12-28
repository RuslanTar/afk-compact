#!perl
# The call recorder of {{plugin}}-store (helper port). It exists only in a test build
# (tools/build --test-build); the shipped launcher has no record mode at all. The launcher runs
#   perl -x <launcher> <where> <launcher as called> <arg>...
# with the call's stdin on fd 3; the launcher's shell part never reads this text. <where> is:
# - a folder: STORE_RECORD_DIR (the golden harness), honoured only in test mode (STORE_TEST_MODE=1 on
#   a test stage, the plugin root's .store-test-stage marker) and an
#   absolute path that is not inside a git work tree (the launcher checks the first two). The
#   folder must already exist and carry the .store-record-dir mark, which tests/helper/run.pl
#   --record (and so tools/golden-record) writes before its first call: a stray STORE_TEST_MODE
#   and STORE_RECORD_DIR in a hook's environment make no folder and record nothing. Only the
#   raw/ and blobs/ folders this call makes get mode 0700;
# - switch:<file>, the session recorder, where <file> is record-calls in the log folder.
#   Recordings go to one fixed folder, ~/.cache/{{plugin}}-recordings: one 0700 folder per
#   session, each with a marker file; a folder there without its marker is never written to.
#   That folder must be outside every git work tree, and must neither hold nor sit inside the
#   handoff root, the log folder or the disposable root (what report, watch exports and
#   evidence copies read). Only a session id shaped like Claude Code's (a UUID) gets a folder of
#   its own and the log folder's <sid> and <sid>.* entries; any other id (a --sid the helper may
#   refuse, or one naming a global log-folder entry) is recorded under unknown/ with no log
#   folder listed. The switch's line `cap_mb=<n>` sets a size cap (default 256 MiB): once the
#   recordings reach it, calls run unrecorded and recorder.log there gets one recorder_capped
#   row per cap value. The counter is read and each blob's bytes are added to it under the
#   recordings' lock before the blob is written (a blob that would pass the cap is not stored:
#   withheld budget), so calls at once go past the cap by at most their raw captures; without
#   the lock (a .lock that cannot be opened) nothing is recorded. The recorder deletes nothing
#   it did not just write.
#   Session content is filtered: a file under a pending/ folder (a stash, which may hold an
#   unredacted summary) is never stored, nor is a file whose name the plugin's deny list
#   (secrets::denied_name, secrets::never_copy) or a user NAME:<glob> rule names (deny-name:
#   its mac and size only); every other blob, argument and environment value
#   goes through the plugin's own secret scan first (its rules, the user's secret_extra_rules
#   included where the plugin has them; where it has not and the user set some, nothing is
#   scanned and so nothing stored): a hit of any rule, or a scan that cannot run, stores
#   nothing ("withheld"). The scan reads the value as given and, when it holds JSON string
#   escapes, with them undone level by level (a password inside a JSON string in hook input; at
#   most eight levels). Every rule but high-entropy and cloud-key-bare reads that text as it is;
#   all rules read it once more with the call's own folders (%MAP: TMPDIR, HOME, the log folder
#   and the rest, and their real paths) written as placeholders, as the converter writes them: a
#   macOS temp path matches the high-entropy rule. A token any other rule describes (a HARD
#   token, a password pair) still hits in the text or in a folder name; a high-entropy or bare
#   cloud key that is part of one of the call's own folders is masked away with it. The
#   capture's own paths (cwd, the folders of map, the launcher, manifest paths, link targets,
#   the helper note) are scanned the same way: a hit there records nothing of the call. A
#   withheld value is named by an HMAC-SHA256 under the session's own key (~/.cache/{{plugin}}-recorder-keys/<sid>.key, outside
#   the recordings folder, so a copy of the recordings carries no key), never by a plain hash:
#   a plain sha256 of a short password can be guessed. A call with no session id gets a key of
#   its own that is never written. A value that passed is remembered under passed/<mac of the
#   rules, the scan's code, the masked folders and its sha256>, so a later call skips the scan
#   only for bytes that passed under the same rules, the same code (every helper lib file the
#   scan loaded, the spec JSON, this launcher, the perl version) and the same folders. A value
#   that already has a blob and is now withheld gets one recorder_blob_now_withheld row in
#   recorder.log: earlier captures still name that blob. The scan is best effort: a secret no
#   rule describes (a password written in words, a lowercase hex key, one under more than eight
#   levels of JSON escaping) is stored. The recorder writes only files it creates (O_EXCL and
#   O_NOFOLLOW: no final name that is a link is written through) and the log it appends to (no
#   link followed). Its folders are checked when the call starts and their device and inode are
#   compared again before each file is made or renamed in them; a folder swapped for a link
#   between that check and the write is still written through (a same-user race).
#
# It runs the launcher again as the recorded call (STORE_RECORD_INNER=1), passes the call's
# stdout, stderr and exit code through (a hook: exit 0, no stderr), and then writes one raw
# capture, raw/<t0 ms>-<pid>.json, plus the bytes it names under blobs/<sha256>: argv, cwd,
# environment (all of it in a STORE_RECORD_DIR run; else an allow list with no secret-like
# names), stdin, stdout, stderr, exit code, the helper the launcher picked, and manifests of the
# files the call can see, before and after it: STORE_RECORD_BASE (tests; STORE_RECORD_SKIP drops
# matching relative paths), else this session's files in the log folder (<sid> and <sid>.*).
# A session capture also names the folders its paths sit in (map), so tools/lib/callrec.py can
# turn it into a record (tests/golden/FORMAT.md in the plugin repo). The recorder never stops
# the call: when it cannot record, the call runs unrecorded (a golden call notes why: note_unrecorded).
use strict;
use warnings;
use POSIX ();
use Cwd ();
use File::Basename ();
use Fcntl qw(:flock O_WRONLY O_CREAT O_EXCL O_APPEND);
# (0 where the OS has no O_NOFOLLOW; O_EXCL alone already refuses a link at a new name)
my $NOFOLLOW = eval { Fcntl::O_NOFOLLOW() } // 0;

my ($WHERE, $LAUNCHER, @CALL) = @ARGV;
my $HOOK = (@CALL && $CALL[0] eq 'hook') ? 1 : 0;
# Test mode, as the launcher and helper/lib/testgate.pm read it (0.1.17): STORE_TEST_MODE=1 and a
# test stage, the plugin root (two folders above this script, read through its links) holding the
# marker .store-test-stage, a regular file (not a link) owned by this user. A prefix of the
# environment alone makes no test recording.
my $TEST = ($ENV{STORE_TEST_MODE} // '') eq '1' ? 1 : 0;
$TEST = 0 unless test_stage();

# test_stage() -> 1 when the plugin root this recorder runs from holds the test-stage marker.
sub test_stage {
    my $root = eval { File::Basename::dirname(File::Basename::dirname(Cwd::abs_path(__FILE__))) };
    my @l = defined $root ? lstat("$root/.store-test-stage") : ();
    return @l && -f _ && !-l _ && $l[4] == $< ? 1 : 0;
}
my $HIRES = eval { require Time::HiRes; 1 } ? 1 : 0;
my $DIGEST = eval { require Digest::SHA; 1 } ? 1 : 0;
my $HASH_MAX = $DIGEST ? 256 * 1024 * 1024 : 8 * 1024 * 1024;
my $BLOB_MAX = 64 * 1024 * 1024;
# Session recordings: a file over FILE_MAX is noted, not hashed; one call stores at most
# CALL_MAX bytes of new blobs (a hook must stay inside its timeout).
my $SESSION_FILE_MAX = 4 * 1024 * 1024;
my $SESSION_CALL_MAX = 32 * 1024 * 1024;
my $CAP_DEFAULT_MB = 256;
my $SESSION_MARK = '.store-recording';
my $DIR_MARK = '.store-record-dir';
my $ROOT_MARK = '.store-recordings';
my $KEYS_MARK = '.store-recorder-keys';
# Bump when the withhold policy changes, so blobs stored under the old one are scanned again.
my $SCAN_POLICY = 'withhold-any-rule/unmasked-but-path-rules/unescaped-8/user-rules-counted/deny-names/code-digest/5';
# Claude Code's session ids: only these get a session folder and a log-folder scope.
my $SID_RX = qr/\A[0-9A-Fa-f]{8}-(?:[0-9A-Fa-f]{4}-){3}[0-9A-Fa-f]{12}\z/;
my $UNESCAPE_MAX = 8;
# A session folder younger than this (seconds) may still be waiting for its mark.
my $MARK_WAIT_AGE = 2;
# The rules that match a plain macOS temp path (/var/folders/<hash>/T/): they read the text only
# with the call's own folders masked. Every other rule reads it unmasked too.
my %MASKED_ONLY = map { $_ => 1 } qw(high-entropy cloud-key-bare);

# PERL5OPT and the rest were moved aside for this perl, and PERL_BADLANG set for it alone
# (STORE_RECORD_BADLANG: `set:<value>` or `unset`); the call gets them back as they were.
for my $k (grep { /\ASTORE_RECORD_KEEP_/ } keys %ENV) {
    (my $n = $k) =~ s/\ASTORE_RECORD_KEEP_//;
    $ENV{$n} = delete $ENV{$k};
}
if (defined(my $b = delete $ENV{STORE_RECORD_BADLANG})) {
    if ($b =~ /\Aset:(.*)\z/s) { $ENV{PERL_BADLANG} = $1 } else { delete $ENV{PERL_BADLANG} }
}
$SIG{PIPE} = 'IGNORE';

sub now { return $HIRES ? Time::HiRes::time() : time }

# ---------------------------------------------------------------- set-up
my (%RAW, $DIR, $BLOBS, $SID, $CAP, $RECROOT, $KEYDIR, %MAP);
my $CALL_UMASK;      # the call's own umask: the recorder writes under 077, the call runs under this
my $STDIN;           # the call's stdin bytes; undef when fd 3 is a terminal
my @ROOTS;           # [abs path, keep(top-level name) or undef, skip rx or undef]
my $SESSION = 0;
my $WRITTEN = 0;     # bytes this call added to the recordings (session cap)
my $NEW_BLOB_BYTES = 0;
my %SCAN;            # sha -> undef (may be stored) or why it is withheld (this process)
my %STAT_SHA;        # lstat key -> sha (pre and post share hashes of unchanged files)
my $KEY;             # the session's HMAC key (bytes); withheld values are named under it
my %DIRID;           # folder -> "dev:ino" as set-up saw it (compared before each write in it)

sub unslash { my ($p) = @_; $p =~ s{/+\z}{} if $p ne '/'; return $p }

# inside(a, b): a is b or under it, compared by whole path parts (case-blind on macOS, whose
# file systems usually are).
sub inside {
    my ($a, $b) = map { my $x = unslash($_); $^O eq 'darwin' ? lc $x : $x } @_;
    return $a eq $b || $b eq '/' || index("$a/", "$b/") == 0;
}

# real(p): p with links resolved, for its nearest existing folder; the rest appended.
sub real {
    my ($p) = @_;
    my ($q, $tail) = (unslash($p), '');
    while ($q ne '' && $q ne '/' && !-e $q) {
        $q =~ s{/([^/]*)\z}{} or last;
        $tail = "/$1$tail";
        $q = '/' if $q eq '';
    }
    my $r = Cwd::abs_path($q eq '' ? '/' : $q);
    $r = $q unless defined $r;
    return unslash($r eq '/' ? $tail || '/' : "$r$tail");
}

# in_work_tree(p): p, or a folder above it, holds a .git entry (a git work tree: `git add -A`
# there would pick recordings up).
sub in_work_tree {
    my $r = real($_[0]);
    while (1) {
        return 1 if -e "$r/.git" || ($r eq '/' && -e '/.git');
        last if $r eq '/' || $r eq '';
        $r =~ s{/[^/]*\z}{};
        $r = '/' if $r eq '';
    }
    return 0;
}

# a_dir(p): p is a folder of ours to write in: an existing real folder (not a link), or one this
# call makes, 0700.
sub a_dir {
    my ($d) = @_;
    if (lstat $d) {
        die "link: $d\n" if -l _;
        die "not a folder: $d\n" unless -d _;
        return 1;
    }
    return 1 if mkdir($d, 0700);
    my $e = $!;
    # a parallel call of the same session may have made it a moment ago
    return 1 if lstat($d) && !-l _ && -d _;
    die "mkdir $d: $e\n";
}

# pin_dir(d...): remember each folder's device and inode as set-up checked it.
sub pin_dir {
    for my $d (@_) {
        my @st = lstat $d;
        die "link or gone: $d\n" unless @st && !-l _ && -d _;
        $DIRID{$d} = "$st[0]:$st[1]";
    }
}

# parent_ok(path): the folder path sits in is still the one set-up checked (same device and
# inode, not a link). A folder set-up did not pin passes. This narrows a swap of one of the
# recorder's folders for a link to the moment between this check and the write; it does not
# close it (a same-user process racing the call).
sub parent_ok {
    my ($p) = @_;
    (my $d = $p) =~ s{/[^/]*\z}{};
    return 1 unless exists $DIRID{$d};
    my @st = lstat $d;
    return @st && !-l _ && -d _ && "$st[0]:$st[1]" eq $DIRID{$d} ? 1 : 0;
}

# record_dir(d): d may take raw captures: an existing folder (not a link) that already carries
# the .store-record-dir mark (tests/helper/run.pl --record writes it first). A new, empty or
# foreign folder is refused: a foreign folder is never written to and never has its mode
# changed, and a stray STORE_TEST_MODE=1 with STORE_RECORD_DIR in a hook's environment
# makes no folder and records nothing (review of 430540c..242ad0c).
sub record_dir {
    my ($d) = @_;
    my @made;
    lstat $d or die "no $d\n";
    die "link: $d\n" if -l _;
    die "not a folder: $d\n" unless -d _;
    my $mark = "$d/$DIR_MARK";
    die "link: $mark\n" if -l $mark;
    die "no $DIR_MARK in $d: not a record folder of the golden harness\n" unless -f $mark;
    for my $sub ("$d/raw", "$d/blobs") {
        if (lstat $sub) {
            die "link: $sub\n" if -l _;
            die "not a folder: $sub\n" unless -d _;
        } else {
            mkdir($sub, 0700) and push @made, $sub;
            -d $sub && !-l $sub or die "mkdir $sub: $!\n";
        }
    }
    chmod 0700, @made if @made;
    pin_dir($d, "$d/raw", "$d/blobs");
}

sub read_fd3 {
    open(my $in, '<&=', 3) or return undef;
    return undef if -t $in;
    binmode $in;
    my $b = '';
    1 while sysread($in, $b, 1 << 16, length $b);
    return $b;
}

sub session_id {
    for my $i (0 .. $#CALL) {
        return $1 if $CALL[$i] =~ /\A--sid=(.+)\z/s;
        return $CALL[$i + 1] if $CALL[$i] eq '--sid' && defined $CALL[$i + 1];
    }
    return $1 if defined $STDIN && $STDIN =~ /"session_id"\s*:\s*"([A-Za-z0-9._-]{1,128})"/;
    return undef;
}

sub plugin_root {
    my $l = Cwd::abs_path($LAUNCHER) // $LAUNCHER;
    $l =~ s{/[^/]*\z}{};    # scripts/
    $l =~ s{/[^/]*\z}{};    # the plugin root
    return $l;
}

# opt(name, default): a userConfig value the launcher's environment gives (unset or an
# unfilled `${user_config...}` -> default), `~` expanded.
sub opt {
    my ($k, $def) = @_;
    my $v = $ENV{"CLAUDE_PLUGIN_OPTION_$k"};
    $v = $def if !defined $v || $v eq '' || $v =~ /\A\$\{user_config\./;
    my $home = $ENV{HOME} // '';
    $v =~ s{\A~(?=/|\z)}{$home};
    return $v;
}

sub prepare {
    $STDIN = read_fd3();
    $CALL_UMASK = umask 077;
    if ($WHERE =~ /\Aswitch:(.+)\z/s) {
        prepare_session($1);
    } else {
        die "STORE_RECORD_DIR needs STORE_TEST_MODE=1 and a test stage (.store-test-stage)\n" unless $TEST;
        die "STORE_RECORD_DIR is not absolute\n" unless $WHERE =~ m{\A/};
        die "STORE_RECORD_DIR is inside a git work tree\n" if in_work_tree($WHERE);
        $DIR = $WHERE;
        if (defined $ENV{STORE_RECORD_BASE} && $ENV{STORE_RECORD_BASE} =~ m{\A/}) {
            my $skip = $ENV{STORE_RECORD_SKIP};
            my $rx = defined $skip && $skip ne '' ? qr/$skip/ : undef;
            push @ROOTS, [$ENV{STORE_RECORD_BASE}, undef, $rx];
        }
        $BLOBS = "$DIR/blobs";
        record_dir($DIR);
    }
    $RAW{t0} = now();
    $RAW{cwd} = Cwd::getcwd() // '';
    $RAW{stdin} = defined $STDIN ? blob_of_bytes($STDIN) : { tty => 1 };
    $RAW{roots} = [map { { path => $_->[0], pre => [manifest(@$_)] } } @ROOTS];
    mark_live($_->{path}, $_->{pre}) for $SESSION ? () : @{ $RAW{roots} };
}

# mark_live(root, entries): golden recordings only. A pid record in the pre-state (a file named
# *.pid of at most 4 KiB holding a JSON "pid" of 2 or more and its "lstart", as the restart
# helper's restart-respawn.pid does) whose process runs at the call's start with that start
# time (kill 0, and `ps -o lstart` under the call's own TZ, whitespace runs as one space) gets
# live: a replay restores each record alone, so it starts a stand-in in that process's place
# (tests/golden/FORMAT.md, `live`); a call that signals the process (restart respawn-cancel)
# acts on it as it did here. No ps, or a start it cannot read: not marked.
sub mark_live {
    my ($root, $entries) = @_;
    my ($ps) = grep { -x $_ } qw(/bin/ps /usr/bin/ps);
    return unless defined $ps;
    for my $e (@$entries) {
        next unless ($e->{k} // '') eq 'f' && $e->{p} =~ /(?:\A|\/)[^\/]+\.pid\z/ && defined $e->{s} && $e->{s} <= 4096;
        my $d = read_file("$root/$e->{p}");
        next unless defined $d;
        my ($pid) = $d =~ /"pid"\s*:\s*([0-9]+)/;
        my ($ls) = $d =~ /"lstart"\s*:\s*"([^"\\]+)"/;
        next unless defined $pid && defined $ls && $pid >= 2 && kill(0, $pid);
        my $out = '';
        my $kid = open(my $fh, '-|');
        next unless defined $kid;
        if (!$kid) {
            # ps alone writes to that pipe: its errors go nowhere, never into the call's stderr
            open(STDERR, '>', '/dev/null');
            exec($ps, '-o', 'lstart=', '-p', $pid) or POSIX::_exit(127);
        }
        { local $/; $out = <$fh> // '' }
        close $fh;
        s/\s+/ /g, s/\A | \z//g for $out, $ls;
        $e->{live} = 1 if $out ne '' && $out eq $ls;
    }
}

sub prepare_session {
    my ($switch) = @_;
    $SESSION = 1;
    my %o;
    if (open(my $fh, '<', $switch)) {
        while (my $l = <$fh>) { $o{$1} = $2 if $l =~ /\A\s*([a-z_]+)\s*=\s*(.*?)\s*\z/ }
        close $fh;
    }
    my $home = $ENV{HOME} // '';
    die "no home\n" unless $home =~ m{\A/} && -d $home;
    $home = unslash($home);
    my $cache = "$home/.cache";
    $RECROOT = "$cache/{{plugin}}-recordings";
    # The session keys live in a folder of their own beside the recordings, never inside them:
    # copying, backing up or moving the recordings folder carries no key.
    $KEYDIR = "$cache/{{plugin}}-recorder-keys";
    # Every check before anything is made: a refused place gets no folder either.
    die "the recordings folder is inside a git work tree\n" if in_work_tree($RECROOT);
    die "the recorder's key folder is inside a git work tree\n" if in_work_tree($KEYDIR);
    (my $watch = $switch) =~ s{/[^/]*\z}{};
    # the helper's default roots (0.1.2: under ~/.local/state/<plugin>, or $XDG_STATE_HOME/<plugin>
    # when that is an absolute path), and the pre-0.1.2 ones migrate still reads
    my $state = defined $ENV{XDG_STATE_HOME} && $ENV{XDG_STATE_HOME} =~ m{\A/} ? unslash($ENV{XDG_STATE_HOME}) : "$home/.local/state";
    my $hroot = opt('HANDOFF_ROOT', "$state/{{plugin}}/handoffs");
    my $disp = opt('DISPOSABLE_ROOT', "$state/{{plugin}}/disposable");
    for my $mine (real($RECROOT), real($KEYDIR)) {
        for my $other ($watch, $hroot, $disp, "$home/.claude/handoffs", "$home/.claude/trash-staging") {
            next unless $other =~ m{\A/};
            my $o = real($other);
            die "the recordings or key folder overlaps $other\n" if inside($mine, $o) || inside($o, $mine);
        }
    }
    a_dir($cache);
    own_root($RECROOT, $ROOT_MARK, "recordings of the {{plugin}} call recorder (test builds only)\n");
    pin_dir($RECROOT);
    $CAP = (defined $o{cap_mb} && $o{cap_mb} =~ /\A\d{1,6}\z/ ? $o{cap_mb} : $CAP_DEFAULT_MB) * 1024 * 1024;
    # The check and the one recorder_capped row per cap value under the lock: calls at once log
    # one row (review of 3867ef7).
    my $capped = with_lock(sub {
        my $used = usage_locked();
        return 0 if $used < $CAP;
        capped_locked($used);
        return 1;
    });
    die "capped\n" if $capped;
    # Only a Claude Code session id (a UUID) names a session folder and scopes the log folder:
    # a --sid such as `evidence-index.tsv` or `.orphans` (which the helper may refuse) would
    # list a global log-folder entry or another session's files as this session's (review of
    # 3867ef7). Any other id is recorded under unknown/, with no log folder listed.
    $SID = session_id();
    $SID = 'unknown' unless defined $SID && $SID =~ $SID_RX;
    $DIR = "$RECROOT/$SID";
    if (mkdir($DIR, 0700)) {
        write_mark("$DIR/$SESSION_MARK", "one session's recordings ({{plugin}} call recorder)\n");
    } else {
        # The folder exists. A first call of the session running at the same time may have made
        # it a moment ago, and its mark follows within moments (whether this call's mkdir failed
        # or found it already there): wait for the mark a bounded time. Without the mark the
        # folder is not the recorder's.
        my $e = $!;
        die "mkdir $DIR: $e\n" unless lstat $DIR;
        die "link: $DIR\n" if -l _;
        die "not a folder: $DIR\n" unless -d _;
        die "$DIR has no $SESSION_MARK: not the recorder's\n" unless wait_mark("$DIR/$SESSION_MARK", $DIR);
        die "link: $DIR\n" if -l $DIR;
    }
    if ($SID eq 'unknown') {
        # No session id: the calls share one folder, but not one key, so their withheld values
        # cannot be linked to each other (this call's key is never written).
        $KEY = random_bytes(32);
    } else {
        own_root($KEYDIR, $KEYS_MARK, "session keys of the {{plugin}} call recorder (test builds only)\n");
        pin_dir($KEYDIR);
        $KEY = session_key("$KEYDIR/$SID.key");
    }
    $BLOBS = "$DIR/blobs";
    a_dir("$DIR/raw");
    a_dir($BLOBS);
    a_dir("$DIR/withheld");
    a_dir("$DIR/passed") unless $SID eq 'unknown';
    pin_dir($DIR, "$DIR/raw", $BLOBS, "$DIR/withheld", ($SID eq 'unknown' ? () : "$DIR/passed"));
    my $sid = $SID;
    push @ROOTS, [$watch, sub { my ($top) = @_; return $top eq $sid || index($top, "$sid.") == 0 }]
        unless $SID eq 'unknown';
    %MAP = (HOME => $home, ROOT => $hroot, WATCH => $watch, DISP => $disp, SID => $SID,
            PLUGIN => plugin_root(), CWD => Cwd::getcwd() // '');
    $MAP{SYSTMP} = unslash($ENV{TMPDIR}) if defined $ENV{TMPDIR} && $ENV{TMPDIR} =~ m{\A/.};
    # The capture names these as they are (no placeholder hides a secret in a folder name).
    die "a folder of the call holds a secret: the call is not recorded\n"
        if paths_hit($LAUNCHER, values %MAP);
}

# wait_mark(path[, folder]): the mark is (or within half a second becomes) a file, not a link:
# the call that made its folder writes it right after the mkdir. With a folder, the wait is only
# for one that changed in the last $MARK_WAIT_AGE seconds (made just now by a parallel first
# call); an older folder without its mark (a first call killed before writing it, or a mark
# removed) is refused at once, so it does not cost every later call of the session the wait.
sub wait_mark {
    my ($p, $dir) = @_;
    return 1 if -f $p && !-l $p;
    return 0 if -l $p;
    if (defined $dir) {
        my @st = $HIRES ? Time::HiRes::lstat($dir) : lstat($dir);
        return 0 unless @st && now() - $st[10] < $MARK_WAIT_AGE;
    }
    for (1 .. 50) {
        return 1 if -f $p && !-l $p;
        return 0 if -l $p;
        select(undef, undef, undef, 0.01);
    }
    return -f $p && !-l $p ? 1 : 0;
}

# own_root(dir, mark, text): dir is one of the recorder's own folders (0700): made now, or
# carrying its mark; an existing folder without the mark is taken only while it is empty. The
# recorder writes nothing in it before the mark, so a folder whose readdir shows other names
# has its mark already, unless it is not the recorder's: a parallel first call that made the
# mark between this call's check and its readdir is seen by a second look.
sub own_root {
    my ($d, $mark, $text) = @_;
    a_dir($d);
    if (!-e "$d/$mark") {
        opendir(my $dh, $d) or die "opendir $d: $!\n";
        my @e = grep { $_ ne '.' && $_ ne '..' && $_ ne $mark } readdir $dh;
        closedir $dh;
        die "$d holds files the recorder did not write\n" if @e && !(-e "$d/$mark");
        write_mark("$d/$mark", $text) unless -e "$d/$mark";
    }
    die "link: $d/$mark\n" if -l "$d/$mark";
    die "$d has no $mark\n" unless wait_mark("$d/$mark");
    chmod 0700, $d;
}

sub random_bytes {
    my ($n) = @_;
    open(my $r, '<:raw', '/dev/urandom') or die "no /dev/urandom\n";
    my $got = sysread($r, my $k, $n);
    close $r;
    die "short read from /dev/urandom\n" unless defined $got && $got == $n;
    return $k;
}

# session_key(path): the session's HMAC key, 32 random bytes kept hex in a 0600 file made once;
# no key (no /dev/urandom, a link, a malformed file) means no recording. The file appears whole
# (written under a temp name, then linked to its name, which fails if it exists), so two first
# calls of a session at once agree on one key; the loser reads the winner's.
sub session_key {
    my ($p) = @_;
    if (!lstat $p) {
        my $hex = unpack('H*', random_bytes(32)) . "\n";
        my $tmp = "$p." . unpack('H*', random_bytes(6)) . ".tmp";
        sysopen(my $fh, $tmp, O_WRONLY | O_CREAT | O_EXCL, 0600) or die "create $tmp: $!\n";
        print $fh $hex;
        close($fh) or do { unlink $tmp; die "close $tmp: $!\n" };
        my $linked = link($tmp, $p);
        my $err = $!;
        unlink $tmp;    # the temp name this call just wrote
        die "link $p: $err\n" unless $linked || lstat $p;
    }
    die "link: $p\n" if -l $p;
    my $t = read_file($p);
    die "bad key file $p\n" unless defined $t && $t =~ /\A([0-9a-f]{64})\n?\z/;
    return pack('H*', $1);
}

# mac(sha): the name of a withheld value, HMAC-SHA256(key, its sha256 hex).
sub mac {
    my ($sha) = @_;
    die "no key\n" unless defined $KEY;
    return Digest::SHA::hmac_sha256_hex($sha, $KEY) if $DIGEST;
    my $k = $KEY . ("\0" x (64 - length $KEY));
    my $inner = pack('H*', sha_hex(($k ^ ("\x36" x 64)) . $sha));
    return sha_hex(($k ^ ("\x5c" x 64)) . $inner);
}

# write_mark(path, text): write_new for a marker file; a parallel call may write it first, and
# that one is as good.
sub write_mark {
    my ($p, $text) = @_;
    return if eval { write_new($p, $text); 1 };
    my $e = $@;
    return if -f $p && !-l $p;
    die $e;
}

# create(path, bytes): a new file of these bytes, 0600, made by this call: O_EXCL (a name that
# exists, a link included, fails) and O_NOFOLLOW, so no final name that is a link is written
# through (review of 430540c..242ad0c), in a folder whose device and inode are still the ones
# set-up saw (parent_ok; this narrows a folder swap, it does not close it). 1 when written; a
# half-written file is removed (this call made it).
sub create {
    my ($p, $bytes) = @_;
    return 0 unless parent_ok($p);
    sysopen(my $fh, $p, O_WRONLY | O_CREAT | O_EXCL | $NOFOLLOW, 0600) or return 0;
    binmode $fh;
    my $ok = print $fh $bytes;
    $ok = close($fh) && $ok;
    unlink $p unless $ok;
    return $ok ? 1 : 0;
}

# tmp_name(path): a temp name beside path that no other call picks (a stale one of a killed
# recorder with the same pid stays where it is).
sub tmp_name {
    my ($p) = @_;
    my $r = eval { unpack('H*', random_bytes(6)) } // sprintf('%d-%d', $$, int(rand(1 << 30)));
    return "$p.$r.tmp";
}

# write_new(path, text): a new file (never replaces one), 0600; counts toward the cap.
sub write_new {
    my ($p, $text) = @_;
    create($p, $text) or die "create $p: $!\n";
    $WRITTEN += length $text;
}

# ---------------------------------------------------------------- session cap
# with_lock(code): code under the recordings' lock. A lock that cannot be opened or taken (a
# planted link, which O_NOFOLLOW refuses) dies: the call is then not recorded, rather than
# counting without the lock (review of 3867ef7). Never nested (a second flock in this process
# would wait for the first).
sub with_lock {
    my ($code) = @_;
    die "lock folder changed\n" unless parent_ok("$RECROOT/.lock");
    sysopen(my $lk, "$RECROOT/.lock", O_WRONLY | O_CREAT | O_APPEND | $NOFOLLOW, 0600) or die "no lock: $!\n";
    flock($lk, LOCK_EX) or die "no lock: $!\n";
    my @r = eval { $code->() };
    my $e = $@;
    close $lk;
    die $e if $e;
    return wantarray ? @r : $r[0];
}

sub tree_size {
    my ($d) = @_;
    my $n = 0;
    my @todo = ($d);
    while (@todo) {
        my $p = pop @todo;
        my @st = lstat $p or next;
        if (-d _ && !-l _) {
            opendir(my $dh, $p) or next;
            push @todo, map { "$p/$_" } grep { $_ ne '.' && $_ ne '..' } readdir $dh;
            closedir $dh;
        } else {
            $n += $st[7];
        }
    }
    return $n;
}

# usage_locked(): the recordings' size in bytes, from the counter file (made by a walk of the
# folder the first time). The caller holds the lock.
sub usage_locked {
    my $u = read_file("$RECROOT/.usage");
    return $1 if defined $u && $u =~ /\A(\d+)\n?\z/;
    my $n = tree_size($RECROOT);
    replace_small("$RECROOT/.usage", "$n\n");
    return $n;
}

# add_usage(n): n bytes more (or fewer, n < 0) in the counter, under the lock.
sub add_usage {
    my ($n) = @_;
    return unless $SESSION && $n != 0;
    with_lock(sub {
        my $u = read_file("$RECROOT/.usage");
        my $t = (defined $u && $u =~ /\A(\d+)/ ? $1 : 0) + $n;
        $t = 0 if $t < 0;
        replace_small("$RECROOT/.usage", "$t\n");
    });
}

# reserve(n): under the lock, the counter plus this call's uncounted bytes plus n stays under
# the cap: all of it is counted now and 1 is returned; else 0 (nothing counted). A blob is
# reserved before it is written, so calls at once cannot each pass the start check and store
# past the cap together (review of 3867ef7); what they still add past it is their raw captures.
sub reserve {
    my ($n) = @_;
    return with_lock(sub {
        my $used = usage_locked();
        return 0 if $used + $WRITTEN + $n > $CAP;
        replace_small("$RECROOT/.usage", ($used + $WRITTEN + $n) . "\n");
        $WRITTEN = 0;
        return 1;
    });
}

sub replace_small {
    my ($p, $text) = @_;
    my $tmp = tmp_name($p);
    create($tmp, $text) or return;
    parent_ok($p) && rename($tmp, $p) or unlink $tmp;
}

# log_row(json): one row appended to recorder.log (no link followed).
sub log_row {
    my ($row) = @_;
    return unless parent_ok("$RECROOT/recorder.log");
    if (sysopen(my $fh, "$RECROOT/recorder.log", O_WRONLY | O_CREAT | O_APPEND | $NOFOLLOW, 0600)) {
        print $fh $row;
        close $fh;
    }
}

# capped_locked(used): one recorder_capped row in recorder.log per cap value; the caller holds
# the lock, so calls at once write one row.
sub capped_locked {
    my ($used) = @_;
    my $mb = int($CAP / 1024 / 1024);
    my $last = read_file("$RECROOT/.capped");
    return if defined $last && $last eq "$mb\n";
    replace_small("$RECROOT/.capped", "$mb\n");
    my $ts = POSIX::strftime('%Y-%m-%dT%H:%M:%S', localtime);
    log_row(qq({"ts":"$ts","ev":"recorder_capped","cap_mb":$mb,"used_bytes":$used,"note":"calls run unrecorded until cap_mb in record-calls is raised"}\n));
}

# ---------------------------------------------------------------- the secret scan (sessions)
my $SCANNER;     # undef: not loaded yet; 0: cannot run; 1: ready
my $RULES_FP;    # the rule set's fingerprint (with $SCAN_POLICY)
my $MASK_RX;     # the call's own folders, longest first (undef: none)
my %MASK_NAME;   # folder value -> placeholder name
my $MASK_FP;     # the masked folders and their names, one text (part of a passed verdict's name)

# user_rules_set(): the user has set secret_extra_rules somewhere a plugin that reads them would
# look: CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES, or any pluginConfigs entry's options in the
# settings file (${CLAUDE_CONFIG_DIR:-~/.claude}/settings.json, a leading ~ in CLAUDE_CONFIG_DIR
# expanded as the plugin's settings::config_dir does, and ~/.claude/settings.json). A settings
# file that exists but cannot be read or parsed counts as set. Only that one key is looked at,
# and only whether it is empty.
sub user_rules_set {
    my $unset = sub { my ($v) = @_; return !defined $v || ref $v || $v =~ /\A\s*\z/ || $v =~ /\A\$\{user_config\./ };
    return 1 unless $unset->($ENV{CLAUDE_PLUGIN_OPTION_SECRET_EXTRA_RULES});
    my $home = $ENV{HOME} // '';
    my %seen;
    # (a copy: a list that names $ENV{X} would make X exist, empty, for the call)
    my $cfg = exists $ENV{CLAUDE_CONFIG_DIR} ? $ENV{CLAUDE_CONFIG_DIR} : undef;
    if (defined $cfg) {
        $cfg = $home if $cfg eq '~';
        $cfg =~ s{\A~/}{$home/};
    }
    for my $dir (grep { defined && $_ ne '' } $cfg, "$home/.claude") {
        my $f = "$dir/settings.json";
        next if $seen{$f}++ || !-e $f;
        my $raw = read_file($f);
        return 1 unless defined $raw;
        next unless index($raw, 'secret_extra_rules') >= 0;
        my $s = eval { jsonc::decode($raw) };
        return 1 unless ref $s eq 'HASH';
        my $pc = $s->{pluginConfigs};
        next unless defined $pc;
        return 1 unless ref $pc eq 'HASH';
        for my $k (keys %$pc) {
            my $o = ref $pc->{$k} eq 'HASH' ? $pc->{$k}{options} : undef;
            return 1 if ref $o eq 'HASH' && !$unset->($o->{secret_extra_rules});
        }
    }
    return 0;
}

# scanner(): the plugin's own secret scan, loaded from the plugin this launcher belongs to. A
# scan without the user's own secret_extra_rules would store what the user asked to withhold,
# so the scan does not run (fail closed: every value withheld as no-scan) when:
# - the plugin reads them (secrets::rules, through settings) and the settings do not resolve
#   here, or its rule list is not the spec's rules plus every HARD/WARN rule that settings
#   parse from the resolved value (secrets::rules falls back to no user rules on an error), or
#   the NAME:<glob> rules settings parse are not a list of patterns (the recorder applies them
#   to the files it lists, beside the plugin's own deny list: name_denied);
# - the plugin does not read them (no secrets::rules) and the user has set some;
# - a file the scan runs (a helper lib file it loaded, the spec JSON, this launcher) cannot be
#   read: their digest is part of a passed verdict's name, so a scan code change in place (an
#   edit, a rebuild, a git pull of the plugin) scans every value again (review of 3867ef7).
my @USER_NAMES;  # the user's NAME:<glob> rules as patterns (a plugin that reads them)
sub scanner {
    return $SCANNER if defined $SCANNER;
    $SCANNER = 0;
    return 0 if $] < 5.028;
    my $helper = plugin_root() . '/helper';
    my $ok = eval {
        unshift @INC, "$helper/lib";
        require util;
        require jsonc;
        require ctx;
        require spec;
        require secrets;
        require settings if -f "$helper/lib/settings.pm";
        ctx::init($helper);
        my $spec = spec::secret_rules();
        die "no rules\n" unless ref $spec eq 'ARRAY' && @$spec;
        my $rules;
        if (defined &secrets::rules) {
            die "no settings module\n" unless defined &settings::resolve && defined &settings::secret_extra;
            my $r = settings::resolve({});
            die "settings do not resolve\n" unless ref $r eq 'HASH' && ref $r->{values} eq 'HASH';
            my $want = settings::secret_extra($r);
            die "the user's rules do not parse\n" unless ref $want eq 'HASH' && ref $want->{rules} eq 'ARRAY';
            my $names = $want->{names} // [];
            die "the user's NAME rules do not parse\n"
                unless ref $names eq 'ARRAY' && !grep { ref $_ ne 'HASH' || ref $_->{re} ne 'Regexp' } @$names;
            @USER_NAMES = map { $_->{re} } @$names;
            my $user = grep { ref $_ eq 'HASH' && ($_->{class} // '') =~ /\A(?:HARD|WARN)\z/ } @{ $want->{rules} };
            $rules = secrets::rules();
            die "no rules\n" unless ref $rules eq 'ARRAY';
            die "the scan does not carry the user's rules\n" unless @$rules == @$spec + $user;
        } else {
            die "the user's secret_extra_rules need a plugin that reads them\n" if user_rules_set();
            $rules = $spec;
        }
        die "the plugin has no deny list\n" unless defined &secrets::denied_name && defined &secrets::never_copy;
        # The code the scan runs, not only its rule data (review of 3867ef7): every helper lib
        # file loaded now, the spec JSON, this launcher (the recorder's own masking and
        # unescaping), the perl version.
        my @code = sort grep { index($_, "$helper/lib/") == 0 } values %INC;
        push @code, ctx::asset_path('handoff-spec.json'), Cwd::abs_path($LAUNCHER) // $LAUNCHER;
        my @digest;
        for my $f (@code) {
            my $b = read_file($f);
            die "cannot read $f\n" unless defined $b;
            push @digest, "$f\t" . sha_hex($b);
        }
        $RULES_FP = sha_hex(join("\n", $SCAN_POLICY, sprintf('perl %vd', $^V), @digest,
                                 (map { join("\t", $_->{id}, $_->{class}, "$_->{re}", $_->{min_entropy} // '') } @$rules),
                                 (map { "name\t$_" } @USER_NAMES)));
        1;
    };
    $SCANNER = $ok ? 1 : 0;
    return $SCANNER;
}

# passed_name(sha): the name of the verdict "these bytes passed the scan" under the rules and the
# scan code in force now and the folders this call masks: passed/<HMAC(key, policy+rules+code
# fingerprint, masked folders, sha256)>. A later call skips the scan of a value only when its own
# verdict name is there, so a value that passed under narrower rules or other scan code, or with
# other folders masked (another cwd or TMPDIR), is scanned again (review of 430540c..242ad0c and
# of 3867ef7: one folder-wide rule fingerprint let a blob
# stored under narrower rules pass once the rules came back to the folder's first set). Keyed:
# the names cannot be checked against a guessed user rule or value from a copied folder. The
# sid-less folder `unknown` has no lasting key and keeps no verdicts.
sub passed_name {
    my ($sha) = @_;
    return undef if $SID eq 'unknown' || !scanner();
    mask_init();
    return "$DIR/passed/" . mac(join("\n", 'passed', $RULES_FP, $MASK_FP, $sha));
}

# mask_init(): the call's own folders (%MAP) as one pattern, longest first, each in its given
# form and its real one (/var and /private/var on macOS).
sub mask_init {
    if (!defined $MASK_RX) {
        my %v;
        for my $k (qw(SYSTMP HOME ROOT WATCH DISP CWD PLUGIN)) {
            my $x = $MAP{$k};
            next unless defined $x && $x =~ m{\A/[^/]};
            for my $y ($x, real($x)) {
                next unless defined $y && $y =~ m{\A/[^/]};
                $y = unslash($y);
                $v{$y} //= $k;
                $v{"/private$y"} //= $k if $y =~ m{\A/(?:var|tmp|etc)/};
                $v{substr($y, 8)} //= $k if $y =~ m{\A/private/(?:var|tmp|etc)/};
            }
        }
        %MASK_NAME = %v;
        my @alt = map { quotemeta } sort { length $b <=> length $a || $a cmp $b } keys %v;
        $MASK_RX = @alt ? qr{(?<![A-Za-z0-9+._-])(@{[ join '|', @alt ]})(?![A-Za-z0-9+._-])} : qr/(?!)/;
        $MASK_FP = join("\0", map { "$_\t$v{$_}" } sort keys %v);
    }
}

# masked(text): text with the call's own folders written as placeholders ($SYSTMP, $HOME,
# $WATCH, ...), as the converter writes them. A folder value matches only as a whole path (not
# inside a longer name).
sub masked {
    my ($t) = @_;
    mask_init();
    (my $m = $t) =~ s/$MASK_RX/'$' . $MASK_NAME{$1}/ge;
    return $m;
}

# unescaped(text): the text with JSON string escapes undone, once per level of nesting, until a
# pass changes nothing (at most $UNESCAPE_MAX levels): hook input is JSON, so a password inside a
# JSON string (an assistant message quoting {"password": "..."}) reads \"password\": \"...\" in
# the raw bytes, which no rule matches.
my %ESC = ('"' => '"', '\\' => '\\', '/' => '/', b => "\b", f => "\f", n => "\n", r => "\r", t => "\t");
sub unescaped {
    my ($t) = @_;
    my @out;
    for (1 .. $UNESCAPE_MAX) {
        last unless $t =~ /\\(?:["\\\/bfnrt]|u[0-9a-fA-F]{4})/;
        (my $u = $t) =~ s{\\(?:u([0-9a-fA-F]{4})|(["\\/bfnrt]))}{
            if (defined $2) { $ESC{$2} }
            else {
                my $c = hex $1;
                if ($c < 0x80) { chr $c }
                elsif ($c >= 0xD800 && $c <= 0xDFFF) { '?' }
                else { my $s = chr $c; utf8::encode($s); $s }
            }
        }ge;
        last if $u eq $t;
        push @out, $u;
        $t = $u;
    }
    return @out;
}

# own_keys(text): the text with each `"key":"<name>"` read as `"key":"-"` where <name> is one of
# the plugin's own settings keys (settings.pm %TYPE). The helper's log rows name a key that way
# (rc.pm's config_note and config_invalid rows, 0.1.17: a test HOME is not the account home, so
# every session log of a test call holds one), and the WARN key-value rule reads the field name
# `key` with any word of 6 characters or more after it as a secret. A settings key's name is the
# plugin's own vocabulary, never a value; any other word there is still scanned.
my $OWN_KEY_RX;
sub own_keys {
    my ($t) = @_;
    if (!defined $OWN_KEY_RX) {
        no strict 'refs';
        my @k = sort { length $b <=> length $a || $a cmp $b } grep { /\A[a-z][a-z0-9_]*\z/ } keys %{'settings::TYPE'};
        $OWN_KEY_RX = @k ? do { my $alt = join('|', map { quotemeta } @k); qr/"key":"(?:$alt)"/ } : qr/(?!)/;
    }
    (my $m = $t) =~ s/$OWN_KEY_RX/"key":"-"/g;
    return $m;
}

# hits(text): the plugin's secret scan finds a rule in the text or in its JSON-unescaped form:
# all rules with the call's own folders masked, and every rule but %MASKED_ONLY unmasked too (a
# HARD token inside a folder name is not hidden by its placeholder). Dies when the scan fails.
sub hits {
    my ($text) = @_;
    for my $view (map { own_keys($_) } $text, unescaped($text)) {
        my $m = masked($view);
        my $h = secrets::scan($m);
        die "scan\n" unless ref $h eq 'ARRAY';
        return 1 if @$h;
        next if $m eq $view;
        $h = secrets::scan($view);
        die "scan\n" unless ref $h eq 'ARRAY';
        return 1 if grep { !$MASKED_ONLY{ $_->{rule} // '' } } @$h;
    }
    return 0;
}

# paths_hit(string...): a session capture's own paths and names hold a secret, or cannot be
# scanned (both mean: record nothing of this call).
sub paths_hit {
    return 0 unless $SESSION;
    return 1 unless scanner();
    my $text = join("\n", grep { defined && $_ ne '' } @_);
    return 0 if $text eq '';
    my $hit = eval { hits($text) };
    return defined $hit ? $hit : 1;
}

# withheld(bytes, sha): undef when the bytes may be stored; in a session the reason they may
# not: `secret` (hits(): the plugin's secret scan finds any rule, HARD or WARN, in the bytes or
# in their JSON-unescaped form) or `no-scan` (the scan cannot run here). The
# masking keeps the high-entropy rule usable: it matches a macOS temp path such as
# /var/folders/<hash>/T/ (TMPDIR, a test HOME) but not $SYSTMP/, and still matches a bare random
# token or base64 key in the same text. A withheld verdict is remembered under withheld/<mac>
# (under any later rules too); a passed one under passed_name(), for these rules and these
# masked folders only.
sub withheld {
    my ($bytes, $sha) = @_;
    return undef unless $SESSION;
    return $SCAN{$sha} if exists $SCAN{$sha};
    my $why;
    my $pass = scanner() ? passed_name($sha) : undef;
    if (-e "$DIR/withheld/" . mac($sha)) { $why = 'secret' }
    elsif (!scanner()) { $why = 'no-scan' }
    elsif (defined $pass && -f $pass && !-l $pass) { $why = undef }
    else {
        my $hit = eval { hits($bytes) };
        if (!defined $hit) { $why = 'no-scan' }
        elsif ($hit) {
            $why = 'secret';
            # Stored under earlier rules or code: the captures that named it still do, and a
            # conversion of the session copies it; say so once (the withheld/ verdict below
            # stops the next call before this point). Review of 3867ef7.
            if (lstat("$BLOBS/$sha") && -f _ && !-l _) {
                my $ts = POSIX::strftime('%Y-%m-%dT%H:%M:%S', localtime);
                my $sid = js_str($SID);
                log_row(qq({"ts":"$ts","ev":"recorder_blob_now_withheld","sid":$sid,"mac":"@{[ mac($sha) ]}","note":"blobs/ of this session holds a value the current rules call secret; earlier captures name it and a conversion copies it; delete the session folder to drop it"}\n));
            }
            create("$DIR/withheld/" . mac($sha), '');
        }
        elsif (defined $pass) {
            create($pass, '');
        }
    }
    $SCAN{$sha} = $why;
    return $why;
}

# name_denied(path): a session file the plugin never copies by its name: its deny list
# (secrets::denied_name, secrets::never_copy: .netrc, *.key, .env*, history.jsonl, *.har,
# transcripts and the rest) or one of the user's NAME:<glob> rules (review of 3867ef7). Its
# bytes are not stored (withheld: deny-name). An error counts as denied; no scan here means
# every value is withheld as no-scan anyway.
sub name_denied {
    my ($p) = @_;
    return 0 unless $SESSION && scanner();
    (my $base = $p) =~ s{\A.*/}{}s;
    return 1 if grep { $base =~ $_ } @USER_NAMES;
    my $d = eval { secrets::denied_name($p) || secrets::never_copy($p) ? 1 : 0 };
    return defined $d ? $d : 1;
}

# ---------------------------------------------------------------- blobs and manifests
sub sha_hex {
    my ($bytes) = @_;
    return Digest::SHA::sha256_hex($bytes) if $DIGEST;
    my $lib = plugin_root() . '/helper/lib';
    require "$lib/sha.pm";
    return sha::hex256($bytes);
}

sub put_blob {
    my ($sha, $bytes) = @_;
    my $p = "$BLOBS/$sha";
    # stored already (a link or anything but a plain file there is not a stored blob)
    return (-f _ && !-l _ ? 1 : 0) if lstat $p;
    return 0 if $SESSION && $NEW_BLOB_BYTES + length($bytes) > $SESSION_CALL_MAX;
    # counted against the cap before it is written (review of 3867ef7)
    return 0 if $SESSION && !reserve(length $bytes);
    my $tmp = tmp_name($p);
    my $made = create($tmp, $bytes);
    if (!($made && parent_ok($p) && rename($tmp, $p))) {
        unlink $tmp if $made;    # the temp name this call just wrote
        add_usage(-length $bytes);
        return 0;
    }
    $WRITTEN += length $bytes unless $SESSION;
    $NEW_BLOB_BYTES += length $bytes;
    return 1;
}

# blob_of_bytes(bytes) -> {sha, size, stored, withheld?, raw}: stored under blobs/ unless too
# big, or, in a session, unless the secret scan finds anything (withheld: secret; sha is then
# the value's mac); raw is its plain sha256, for this process only.
sub blob_of_bytes {
    my ($bytes) = @_;
    my $sha = sha_hex($bytes);
    my %b = (sha => $sha, size => length $bytes, stored => 0, raw => $sha);
    if (length($bytes) > $BLOB_MAX) { return \%b }
    my $why = withheld($bytes, $sha);
    if (defined $why) { $b{withheld} = $why; $b{sha} = mac($sha); return \%b }
    $b{stored} = put_blob($sha, $bytes) ? 1 : 0;
    $b{withheld} = 'budget' if !$b{stored} && $SESSION;
    return \%b;
}

sub read_file {
    my ($p) = @_;
    open(my $fh, '<:raw', $p) or return undef;
    local $/;
    my $d = <$fh>;
    close $fh;
    return $d // '';
}

sub stat_key {
    my ($p, @st) = @_;
    my @hr = $HIRES ? (Time::HiRes::lstat($p))[9, 10] : @st[9, 10];
    return join(':', $p, @st[0, 1, 7], map { defined $_ ? $_ : '' } @hr);
}

# manifest(root, keep, skip) -> entries {p, k (f|d|l|o), m, s, mt, dv, i, h, t, blob, big,
# unreadable, withheld} for the root and everything under it (links are not followed); dv and i
# are the device and inode numbers, so a replay can tell which file a stored inode names
# (tests/golden/FORMAT.md, `dev` and `ino`); keep(top-level name)
# limits the root's own entries; skip matches relative paths to leave out. In a session, a file
# with a pending/ folder in its path is a stash: its mac and size only (withheld: stash); so is
# a file name_denied() names (withheld: deny-name). A withheld file's h is its mac; %STAT_SHA
# keeps the plain sha256 for this process.
sub manifest {
    my ($root, $keep, $skip) = @_;
    my @out;
    my @todo = ('');
    while (@todo) {
        my $rel = shift @todo;
        my $p = $rel eq '' ? $root : "$root/$rel";
        my @st = lstat $p;
        next unless @st;
        my %e = (p => $rel, m => $st[2] & 07777, mt => mtime_hr($p, $st[9]), dv => $st[0], i => $st[1]);
        if (-l _) {
            $e{k} = 'l';
            $e{t} = readlink($p) // '';
        } elsif (-d _) {
            $e{k} = 'd';
            if (opendir(my $dh, $p)) {
                my @names = sort grep { $_ ne '.' && $_ ne '..' } readdir $dh;
                closedir $dh;
                for my $n (@names) {
                    next if $rel eq '' && $keep && !$keep->($n);
                    my $r = $rel eq '' ? $n : "$rel/$n";
                    next if $skip && $r =~ $skip;
                    push @todo, $r;
                }
            } else {
                $e{unreadable} = 1;
            }
        } elsif (-f _) {
            $e{k} = 'f';
            $e{s} = $st[7];
            # held by its path: a stash, or a name the plugin never copies
            my $held = !$SESSION ? undef : "/$rel/" =~ m{/pending/} ? 'stash' : name_denied($p) ? 'deny-name' : undef;
            if ($st[7] > ($SESSION ? $SESSION_FILE_MAX : $HASH_MAX)) {
                $e{big} = 1;
            } else {
                my $key = stat_key($p, @st);
                my $d;
                if (!defined $STAT_SHA{$key} || (!$held && !-e "$BLOBS/$STAT_SHA{$key}" && !$SESSION)) {
                    $d = read_file($p);
                }
                if (defined $STAT_SHA{$key} && !defined $d) {
                    # unchanged since the pre-state: the same hash and the same verdict. The
                    # pre-state's scan comes first: a blob stored under older rules may exist for
                    # a value this call withheld, and it must not be named as stored.
                    my $sha = $STAT_SHA{$key};
                    my $why = $held // $SCAN{$sha};
                    $e{blob} = (!$held && !defined $why && -e "$BLOBS/$sha") ? 1 : 0;
                    $why = 'budget' if !defined $why && $SESSION && !$e{blob};
                    $e{withheld} = $why if defined $why;
                    $e{h} = defined $why && $why ne 'budget' ? mac($sha) : $sha;
                } elsif (!defined $d) {
                    $e{unreadable} = 1;
                } elsif ($held) {
                    my $sha = sha_hex($d);
                    $e{h} = mac($sha);
                    $e{blob} = 0;
                    $e{withheld} = $held;
                    $STAT_SHA{$key} = $sha;
                } else {
                    my $b = blob_of_bytes($d);
                    $e{h} = $b->{sha};
                    $e{blob} = $b->{stored};
                    $e{withheld} = $b->{withheld} if $b->{withheld};
                    $STAT_SHA{$key} = $b->{raw};
                }
            }
        } else {
            # what it is, so a replay restores only what it can (a FIFO) and refuses the rest
            $e{k} = 'o';
            $e{ot} = -p _ ? 'fifo' : -S _ ? 'socket' : -c _ ? 'char' : -b _ ? 'block' : 'unknown';
        }
        push @out, \%e;
    }
    return sort { $a->{p} cmp $b->{p} } @out;
}

# ---------------------------------------------------------------- the call
sub run_call {
    my ($note) = @_;
    my ($in_r, $in_w, $out_r, $out_w, $err_r, $err_w);
    pipe($out_r, $out_w) or return undef;
    pipe($err_r, $err_w) or return undef;
    if (defined $STDIN) { pipe($in_r, $in_w) or return undef }
    local $ENV{STORE_RECORD_INNER} = 1;
    local $ENV{STORE_RECORD_NOTE} = $note if defined $note;
    my $pid = fork();
    return undef unless defined $pid;
    if ($pid == 0) {
        if (defined $STDIN) { close $in_w; open(STDIN, '<&', $in_r) or POSIX::_exit(126) }
        else { open(STDIN, '<&=', 3) or POSIX::_exit(126) }
        close $out_r;
        close $err_r;
        open(STDOUT, '>&', $out_w) or POSIX::_exit(126);
        open(STDERR, '>&', $err_w) or POSIX::_exit(126);
        POSIX::close(3) if defined $STDIN;
        umask $CALL_UMASK if defined $CALL_UMASK;
        { no warnings 'exec'; exec { $LAUNCHER } $LAUNCHER, @CALL; }
        POSIX::_exit(127);
    }
    for my $s (qw(TERM INT HUP)) { $SIG{$s} = sub { kill 'TERM', $pid } }
    close $out_w;
    close $err_w;
    my $feeder;
    if (defined $STDIN) {
        close $in_r;
        $feeder = fork();
        if (defined $feeder && $feeder == 0) {
            $SIG{PIPE} = 'IGNORE';
            close $out_r;
            close $err_r;
            binmode $in_w;
            my $off = 0;
            while ($off < length $STDIN) {
                my $n = syswrite($in_w, $STDIN, 1 << 16, $off);
                last unless $n;
                $off += $n;
            }
            POSIX::_exit(0);
        }
        close $in_w;
    }
    my ($out, $err) = ('', '');
    my %open = (out => $out_r, err => $err_r);
    binmode $_ for values %open;
    binmode STDOUT;
    while (%open) {
        my $rin = '';
        vec($rin, fileno($open{$_}), 1) = 1 for keys %open;
        my $n = select(my $rout = $rin, undef, undef, undef);
        next if $n < 0;
        for my $k (sort keys %open) {
            next unless vec($rout, fileno($open{$k}), 1);
            my $buf;
            my $got = sysread($open{$k}, $buf, 1 << 16);
            next if !defined $got && ($!{EINTR} || $!{EAGAIN});
            if (!$got) { close $open{$k}; delete $open{$k}; next }
            if ($k eq 'out') { $out .= $buf; syswrite(STDOUT, $buf) }
            else { $err .= $buf; syswrite(STDERR, $buf) unless $HOOK }
        }
    }
    my $w;
    do { $w = waitpid($pid, 0) } while ($w == -1 && $!{EINTR});
    my $st = $?;
    waitpid($feeder, 0) if $feeder;
    return { status => $st, out => $out, err => $err };
}

sub run_plain {
    # The call without a record (set-up failed): the stdin bytes already read go to it.
    my $r = run_call(undef);
    return $r if $r;
    open(STDIN, '<&=', 3);
    umask $CALL_UMASK if defined $CALL_UMASK;
    { no warnings 'exec'; exec { $LAUNCHER } $LAUNCHER, @CALL; }
    exit($HOOK ? 0 : 70);
}

# ---------------------------------------------------------------- JSON (bytes in, UTF-8 out)
sub js {
    my ($v) = @_;
    return 'null' unless defined $v;
    if (ref $v eq 'HASH') {
        return '{' . join(',', map { js_str($_) . ':' . js($v->{$_}) } sort keys %$v) . '}';
    }
    if (ref $v eq 'ARRAY') { return '[' . join(',', map { js($_) } @$v) . ']' }
    if (ref $v eq 'SCALAR') { return $$v }    # a number, already formatted
    return js_str($v);
}

# A byte string: a JSON string when it is valid UTF-8, else {"hex": ...}.
sub js_str {
    my ($s) = @_;
    my $c = $s;
    if (utf8::is_utf8($c)) { utf8::encode($c) }
    my $t = $c;
    return '{"hex":"' . unpack('H*', $c) . '"}' unless utf8::decode($t);
    $c =~ s/(["\\])/\\$1/g;
    $c =~ s/([\x00-\x1f\x7f])/sprintf('\\u%04x', ord $1)/ge;
    return '"' . $c . '"';
}

sub num { my ($n) = @_; return \(defined $n ? (0 + $n) . '' : 'null') }

sub entry_js {
    my ($e) = @_;
    my %o = (p => $e->{p}, k => $e->{k}, m => num($e->{m}), mt => mt_num($e->{mt}));
    $o{$_} = num($e->{$_}) for grep { defined $e->{$_} } qw(dv i);
    $o{s} = num($e->{s}) if defined $e->{s};
    $o{h} = $e->{h} if defined $e->{h};
    $o{t} = $e->{t} if defined $e->{t};
    $o{ot} = $e->{ot} if defined $e->{ot};
    $o{withheld} = $e->{withheld} if defined $e->{withheld};
    $o{$_} = \'true' for grep { $e->{$_} } qw(big unreadable live);
    $o{blob} = \($e->{blob} ? 'true' : 'false') if defined $e->{blob};
    return \%o;
}

# a value that may hold session content: kept when the scan passes, else {withheld, sha: mac}
sub scanned {
    my ($v) = @_;
    return $v unless $SESSION;
    my $sha = sha_hex($v);
    my $why = withheld($v, $sha);
    return defined $why ? { withheld => $why, sha => mac($sha) } : $v;
}

sub env_kept {
    my %e;
    my $all = $TEST && !$SESSION;
    for my $k (sort keys %ENV) {
        next if $k =~ /\ASTORE_RECORD_/;
        if (!$all) {
            next unless $k =~ /\A(?:HOME|TMPDIR|TZ|LANG|LC_[A-Z]+|PATH|SHELL|USER|LOGNAME|STORE_[A-Z0-9_]+|CLAUDE_PLUGIN_OPTION_[A-Z0-9_]+|CLAUDE_PLUGIN_ROOT|CLAUDE_PLUGIN_DATA|CLAUDE_PROJECT_DIR|CLAUDE_CONFIG_DIR|CLAUDE_CODE_ENTRYPOINT|CLAUDE_CODE_EXECPATH|CLAUDECODE|PERL5LIB|PERLLIB|PERL5OPT|PERL5DB|PERL_UNICODE|PERLIO)\z/;
            next if $k =~ /TOKEN|SECRET|PASSW|KEY|AUTH|COOKIE|CREDENTIAL/i;
        }
        $e{$k} = scanned($ENV{$k});
    }
    return \%e;
}

sub io_js {
    my ($b) = @_;
    return $b unless ref $b eq 'HASH' && defined $b->{sha};
    my %o = (sha => $b->{sha}, size => num($b->{size}), stored => \($b->{stored} ? 'true' : 'false'));
    $o{withheld} = $b->{withheld} if $b->{withheld};
    return \%o;
}

sub finish {
    my ($r, $note) = @_;
    my $t1 = now();
    my $st = $r->{status};
    my %o;
    $o{format} = 'store-raw-capture/1';
    $o{launcher} = $LAUNCHER;
    $o{call} = [map { scanned($_) } @CALL];
    $o{hook} = \($HOOK ? 'true' : 'false');
    $o{cwd} = $RAW{cwd};
    $o{env} = env_kept();
    $o{t0} = \sprintf('%.3f', $RAW{t0});
    $o{t1} = \sprintf('%.3f', $t1);
    $o{tag} = $ENV{STORE_RECORD_TAG} if $TEST && !$SESSION && defined $ENV{STORE_RECORD_TAG};
    $o{sid} = $SID if defined $SID;
    $o{map} = {%MAP} if $SESSION;
    $o{stdin} = $RAW{stdin};
    $o{stdout} = blob_of_bytes($r->{out});
    $o{stderr} = blob_of_bytes($r->{err});
    $o{exit} = num(($st & 127) ? 128 + ($st & 127) : ($st >> 8));
    $o{signal} = num(($st & 127) || undef);
    # The note's name is new for this call (checked absent before it ran), so what is there now
    # the call's launcher wrote.
    my $n;
    if (defined $note && parent_ok($note) && lstat $note && -f _) {
        $n = read_file($note);
        unlink $note;
    }
    $o{helper} = defined $n ? $n : '';
    $o{recorder} = { digest => \($DIGEST ? 'true' : 'false'), perl => sprintf('%vd', $^V),
                     session => \($SESSION ? 'true' : 'false'), hires => \($HIRES ? 'true' : 'false') };
    my @roots;
    for my $i (0 .. $#ROOTS) {
        my $pre = $RAW{roots}[$i]{pre};
        my %root = (path => $ROOTS[$i][0], pre => [map { entry_js($_) } @$pre],
                    post => [map { entry_js($_) } manifest(@{ $ROOTS[$i] })]);
        $root{scope} = { sid => $SID } if $SESSION && $ROOTS[$i][1];
        push @roots, \%root;
    }
    $o{roots} = \@roots;
    # Paths and names go into the capture as they are: a secret in any of them (a token in a
    # folder or file name, a link target) records nothing of this call.
    if (paths_hit($LAUNCHER, $RAW{cwd}, $o{helper}, values %MAP,
                  map { my $r = $_; ($r->{path}, map { ($_->{p}, $_->{t}) } @{ $r->{pre} }, @{ $r->{post} }) } @roots)) {
        add_usage($WRITTEN);    # what it wrote besides its blobs (counted as they were written)
        die "a path of the call holds a secret: the call is not recorded\n";
    }
    $o{$_} = io_js($o{$_}) for qw(stdin stdout stderr);
    $o{stdin} = { tty => \'true' } if ref $o{stdin} eq 'HASH' && $o{stdin}{tty} && !ref $o{stdin}{tty};
    my $name = sprintf('%d-%d', int($RAW{t0} * 1000), $$);
    my $tmp = tmp_name("$DIR/raw/.$name");
    my $text = js(\%o) . "\n";
    create($tmp, $text) or die "write $tmp: $!\n";
    parent_ok("$DIR/raw/$name.json") && rename($tmp, "$DIR/raw/$name.json") or do { unlink $tmp; die "rename: $!\n" };
    $WRITTEN += length $text;
    add_usage($WRITTEN);
}

# mtime_hr(path, whole-second mtime) -> the mtime with its fraction (Time::HiRes; recorder.hires
# says so), else the whole seconds: a file the call rewrote in the second it started must not
# read as kept (the replay compares each file's mtime by its class, tests/golden/FORMAT.md)
sub mtime_hr {
    my ($p, $whole) = @_;
    return $whole unless $HIRES;
    my $t = (Time::HiRes::lstat($p))[9];
    return defined $t ? $t : $whole;
}

# an mtime for the capture: whole seconds as an integer, else 6 decimals (num's 15 significant
# digits would keep only 5)
sub mt_num {
    my ($n) = @_;
    return \'null' unless defined $n;
    return \(int($n) == $n ? sprintf('%d', $n) : sprintf('%.6f', $n));
}

# note_unrecorded(why): a golden harness call (STORE_RECORD_DIR in test mode, with a
# STORE_RECORD_TAG) that this recorder could not record leaves a note saying so and why, a
# store-raw-capture/1 object with unrecorded `recorder-failed`, the tag and `why` (the reason
# set-up or the write failed): a hook's stderr goes nowhere, and a record folder the call cannot
# write (an OS write sandbox without it) would otherwise show only as a missing record. The note
# goes to STORE_RECORD_FAULT, an absolute path that tests/helper/run.pl names in the case folder
# (which the call can write where the record folder may be what it cannot; the runner moves the
# note to raw/ after the call), as a new file (create: O_EXCL, O_NOFOLLOW); best effort. Without
# that variable nothing is noted. Session recordings note nothing here (recorder.log has rows).
sub note_unrecorded {
    my ($why) = @_;
    my ($tag, $f) = $TEST && !$SESSION ? ($ENV{STORE_RECORD_TAG}, $ENV{STORE_RECORD_FAULT}) : ();
    return if $WHERE =~ /\Aswitch:/ || !defined $tag || $tag eq '';
    return unless defined $f && $f =~ m{\A/} && $f !~ m{(?:\A|/)\.\.?(?:/|\z)};
    $why = defined $why && $why ne '' ? $why : 'unknown';
    $why =~ s/\s+\z//;
    create($f, js({ format => 'store-raw-capture/1', unrecorded => 'recorder-failed', tag => $tag, why => substr($why, 0, 2000) }) . "\n");
}

# ---------------------------------------------------------------- main
my $prepared = eval { prepare(); 1 };
note_unrecorded("set-up: $@") unless $prepared;
my ($r, $note);
if ($prepared) {
    # A name no earlier call used (a stale note of a killed recorder with this pid stays where
    # it is and is never read as this call's); it must not exist yet. The launcher writes it as a
    # new file.
    $note = eval { "$DIR/raw/.note-$$-" . unpack('H*', random_bytes(8)) };
    $note = undef if defined $note && lstat $note;
    $r = run_call($note);
    if (!$r) {
        note_unrecorded("the call did not start under the recorder: $!");
        $prepared = 0;
    }
}
$r = run_plain() unless $r;
if ($prepared && !eval { finish($r, $note); 1 }) {
    note_unrecorded("the capture: $@");
}
my $st = $r->{status};
exit 0 if $HOOK;
exit(($st & 127) ? 128 + ($st & 127) : ($st >> 8));
__END__
