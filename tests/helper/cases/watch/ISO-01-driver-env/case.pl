# ISO-01 (an earlier incident; tests/helper/Isolate.pm): the watch driver gives the code it
# runs no real home and no Claude Code environment. A child of an `exec` step sees the case's
# temp HOME and USERPROFILE in the driver's work folder, no XDG_CONFIG_HOME (its config folder is
# HOME/.config, as homeguard passes no XDG_* name on), none of
# CLAUDE_CONFIG_DIR, CLAUDECODE or any other CLAUDE_* / ANTHROPIC_* name (tools/lib/test_isolate.py
# runs this case with them set), and its `claude` call reaches the driver's stub (exit 1, one line
# in the stub's log). The guard refuses, before anything starts, a step whose CLAUDE_CONFIG_DIR,
# HOME or XDG_CONFIG_HOME lies outside the work folder, has a `..` part, or is a real home.
# A link an in-process stop would append through: an in-process stop step runs the watch code outside the sandbox
# after an exec step that ran in it; the exec step leaves $WATCH/$SID.classic.jsonl a link to a
# stand-in home's settings.json (a folder beside the driver's work folder that a code step makes,
# never a real home), which the stop's row appends would follow. The driver's check of the case
# folder before an in-process call refuses it, and the stand-in stays as it was.
my $real = (grep { defined && $_ ne '' } @Isolate::REAL_HOMES)[0] // '/nonexistent-home';
(my $rel = $real) =~ s{\A/+}{};
{
    transcript => [ T::prompt(0), T::assistant_text(5) ],
    steps => [
        { call => 'exec', any_stdout => 1,
          argv => [ '/bin/sh', '-c', 'env; claude -p hi >/dev/null 2>&1; printf "claude_exit=%s\n" "$?"; '
                    . 'c=$(command -v claude); printf "claude_at=%s\n" "$c"; '
                    . 'printf "claude_log=%s\n" "$(cat "$(dirname "$c")/claude-called" 2>/dev/null)"' ] },
        { call => 'exec', argv => [ '/bin/sh', '-c', 'exit 0' ], env => { CLAUDE_CONFIG_DIR => '/nonexistent-cfg' },
          refused => qr/CLAUDE_CONFIG_DIR \/nonexistent-cfg lies outside/ },
        { call => 'exec', argv => [ '/bin/sh', '-c', 'exit 0' ], env => { HOME => '$TMP/' . ('../' x 40) . $rel },
          refused => qr/HOME \S+ has a \. or \.\. part/ },
        { call => 'exec', argv => [ '/bin/sh', '-c', 'exit 0' ], env => { HOME => $real }, refused => qr/HOME \S+ is a real home|lies outside/ },
        { call => 'exec', argv => [ '/bin/sh', '-c', 'exit 0' ], env => { XDG_CONFIG_HOME => "$real/.claude" },
          refused => qr/XDG_CONFIG_HOME \S+ (?:lies outside|lies in the real)/ },
        { call => 'cli', argv => [ 'status' ], env => { CLAUDE_CONFIG_DIR => "$real/.claude" }, refused => qr/CLAUDE_CONFIG_DIR/ },
        # a word that names a launcher takes no step out of the
        # sandbox (only the staged launcher as argv[0], by identity), and a sandboxed step writes
        # only in its case folder; a process it leaves running is stopped when it ends. These
        # steps test the OS write sandbox, so they need one (os-sandbox: none on Windows, where
        # the text rule is the only layer)
        { call => 'exec', any_stdout => 1, needs => ['os-sandbox'],
          argv => [ '/bin/sh', '-c', 'printf x > "$0/../iso01-plant" 2>/dev/null; printf "rc=%s\n" "$?"', '$TMP', '$TMP/x/scripts/$BRAND-store' ] },
        { call => 'exec', needs => ['os-sandbox'], argv => [ '/bin/sh', '-c', '(sleep 1; echo late > "$0/iso01-late") >/dev/null 2>&1 & exit 0', '$TMP' ] },
        # one that leaves the step's session (setsid) is found by the sandbox's mark and
        # stopped too (Isolate::reap_marked)
        { call => 'exec', needs => ['os-sandbox'],
          argv => [ '/usr/bin/perl', '-e', 'use POSIX (); my $p = fork; if (defined $p && !$p) { POSIX::setsid(); sleep 1; '
                                    . 'open(my $f, ">", "$ARGV[0]/iso01-sid") and print $f "late"; POSIX::_exit(0) } exit 0', '$TMP' ] },
        { call => 'code', needs => ['os-sandbox'], code => sub { select(undef, undef, undef, 1.5) } },
        # the stand-in, then the link to it, then the in-process stop that would append to
        # it; the link and the stop need real links (symlinks: MSYS ln -s makes a copy)
        { call => 'code', code => sub {
              my ($v) = @_;
              (my $w = $v->{TMP}) =~ s{/[^/]+\z}{};
              mkdir "$w-iso01" or die "mkdir $w-iso01: $!";
              open(my $fh, '>', "$w-iso01/settings.json") or die "write: $!";
              print $fh "keep\n";
              close $fh;
          } },
        { call => 'exec', needs => ['symlinks'],
          argv => [ '/bin/sh', '-c', 'mkdir -p "$1" && ln -s "$(dirname "$0")-iso01/settings.json" "$1/$2.classic.jsonl"',
                    '$TMP', '$WATCH', '$SID' ] },
        { call => 'stop', at => 430, needs => ['symlinks'], refused => qr/refused to run the in-process stop step: in the case folder: \S+\.classic\.jsonl is a link that resolves outside/ },
    ],
    expect => sub {
        my ($E) = @_;
        my ($o) = $E->outputs;
        my $out = $o->{stdout} // '';
        my %kv = map { /\A([^=]+)=(.*)\z/ ? ($1 => $2) : () } split /\n/, $out;
        $E->is($o->{exit}, 0, 'the exec child exit');
        $E->is($kv{HOME}, $E->var('HOME'), "the child's HOME");
        (my $work = $E->var('TMP')) =~ s{/[^/]+\z}{};
        # on Windows the child's USERPROFILE is the Windows spelling of a folder in the work folder
        my $up = defined $kv{USERPROFILE} ? Isolate::msys_canon(Isolate::posix_of($kv{USERPROFILE}) // $kv{USERPROFILE}) : '';
        $E->ok(index($up, Isolate::msys_canon($work) . '/') == 0, "the child's USERPROFILE ($kv{USERPROFILE}) lies in the driver's work folder $work");
        # no XDG_* name reaches a child (the driver's no_xdg, as run.pl's: homeguard passes none on,
        # and AT-RN-07 refuses one in the driver's environment), so its config folder is HOME/.config
        $E->ok(!exists $kv{XDG_CONFIG_HOME}, "the child sees no XDG_CONFIG_HOME (" . ($kv{XDG_CONFIG_HOME} // '') . "): its config folder is HOME/.config");
        my @leak = sort grep { /\A(?:CLAUDE_|ANTHROPIC_|CLAUDECODE\z)/ } keys %kv;
        $E->ok(!@leak, "the child sees no Claude Code names: @leak");
        $E->is($kv{claude_exit}, 1, "the child's claude exit (the stub's)");
        $E->is($kv{claude_at}, "$work/stub-bin/claude", 'the first claude on PATH');
        $E->is($kv{claude_log}, 'claude -p hi', "the stub's log");
        if ($E->met('os-sandbox')) {
            my (undef, $plant) = $E->outputs;
            $E->ok(($plant->{stdout} // '') =~ /\Arc=[1-9]/, "the step that names a launcher wrote outside its case folder: $plant->{stdout}");
            $E->ok(!-e "$work/iso01-plant", 'a sandboxed step wrote in the driver\'s work folder');
            $E->ok(!-e $E->var('TMP') . '/iso01-late', 'a process a sandboxed step left running wrote after the step ended');
            $E->ok(!-e $E->var('TMP') . '/iso01-sid', "a process that left a sandboxed step's session wrote after the step ended");
        }
        my $sd = "$work-iso01";
        my $kept;
        if (open(my $fh, '<', "$sd/settings.json")) { local $/; $kept = <$fh>; close $fh }
        $E->is($kept, "keep\n", "the stand-in's settings.json beside the work folder after an in-process stop met a link to it");
        unlink "$sd/settings.json";
        rmdir $sd;
    },
};
