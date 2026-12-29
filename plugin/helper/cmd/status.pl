# cmd/status.pl: `status --sid S` (core, plus watch.status_lines). Lines: effective
# thresholds (clamped marked), last 5
# compactions (seat_state, trigger, verdict, copy path), open escalations, halt
# state and continues this hour, smokeDue with the user-run smoke line, policy
# flags, unsafe roots, the handoff-root mode, automatic
# relaunch, settings notes, then the watcher's open alerts. Never content.
# The first line is the watcher line with the first-run notice when its
# marker is missing; the min_window sentence; the allow rule, the stale-rule check
# and the user-run lines with the real plugin folder (read only, nothing is
# written); relaunch_allow active; the unattended_prod_reads line;
# the kept mismatch stashes with their paths; the
# protected branches line with a warning per ignored protected_branches entry.
# `status` without a session id (missing, empty or unsubstituted --sid):
# `session: unknown (no session id)` and the store-wide lines only; nothing is written. A
# placeholder id (`unknown`, `smoke`, `anon-*`) is taken the same way.
# U-06: a warning per pattern of the user's stopped at its time bound (lib/userre.pm).
# Headless loads: `automatic compaction: not available here …` for a headless load,
# from the mod's `headless` row; `automatic compaction: by /compact …` while its `/compact` path is
# on (`compact: command`). The `idle compaction: …` line (who compacts an
# idle session, from the mod's `idle_mode` row) replaces the `pre-idle handoff turn: …` line.
# Restart on update: the `restart on update` lines after the automatic relaunch
# lines: the setting and the route (the launcher's install line when a terminal session was not
# started through it), the drift, this session's last outcome, and store-wide the background
# restarts that failed after the kill and the launcher's refusals, each with its resume command.
# 0.1.2 visible defaults: the `settings values:` block after the `settings:` line (each value with
# its source and default; a warning per saved ""), also without a session id, and the user-run
# `settings reset <key> --apply` line.
# 0.1.3 (alert noise): a one-line verdict comes before the watcher line (`ok: …` or `attention: …`).
# 0.1.3 version skew: `plugin: <version> · <folder>` after the watcher lines, then `plugin notice: …`
# when sessions started since this one run another plugin version (lib/plugver.pm); with no log
# folder (a refused root) the version line still follows the refusal line.
use strict;
use warnings;
use utf8;

package cmd_status;

our @ESCALATIONS = qw(copy_failed copy_mismatch copy_late verdict_mismatch root_in_git precompact_marker_orphan
                      sessionstart_ambiguous scope_leak layers_missing bypass_suspected mod_off resume_undelivered
                      halt thrash self_call_hook_ran keyset_change order_anomaly trigger_unknown version_change
                      version_hint compaction_unresolved lock_stale watch_error lane_unknown config_ambiguous
                      relaunch_unmatched jobs_caller_refused);

# Status lines are text: rows and state files are decoded JSON
# (characters), byte paths are decoded where they join a line, and args::out encodes once.
sub _bytes_deep {
    my ($x) = @_;
    return [map { _bytes_deep($_) } @$x] if ref $x eq 'ARRAY';
    return { map { (util::text($_) => _bytes_deep($x->{$_})) } keys %$x } if ref $x eq 'HASH';
    return ref $x ? $x : util::text($x);
}

sub _last {
    my ($rows, $ev) = @_;
    for my $r (reverse @$rows) { return $r if ($r->{ev} // '') eq $ev }
    return undef;
}

sub run {
    my ($opt) = args::parse(\@_, known => [qw(sid root log-dir cwd)]);
    our $CWD = $opt->{cwd};
    # Status only reads, so a missing, empty or unsubstituted
    # --sid gives the store-wide lines and `session: unknown (no session id)` instead of a
    # refusal; this session's lines are left out and nothing is written (no preamble rows, no
    # once markers, no session folder). A value that is not a session id is still refused. A
    # placeholder id (args::reserved_sid: `unknown`, `smoke`, `anon-*`) names a pool of rows
    # from many sessions, not this one, so it takes the same no-id path.
    my $sid;
    if (args::no_sid($opt->{sid}) || args::reserved_sid($opt->{sid})) {
        rc::init(sid => undef, writer => 'helper', flags => settings::flags_from($opt));
    } else {
        $sid = args::init_sid($opt);
    }
    my $d = rc::sid_dir();
    my @out;
    my $brand = ctx::brand();
    if (!defined rc::watch()) {
        # the roots that refused it, with the fix for one in git (a home folder that is a dotfiles
        # repository refuses the default ~/.local/state/<plugin>/ root until it is ignored there)
        args::out('status: no log folder (' . (rc::root_reason('log_dir') // 'unset') . ')', plugin_lines(), root_lines());
        return 0;
    }
    push @out, verdict_lines($sid), watcher_lines(), plugin_lines();
    if (!defined $sid) {
        push @out, "session: unknown (no session id); this session's compactions, escalations, halt, policy and hook rows are not shown";
        push @out, sprintf('thresholds: settings only (target %s · soft max %s · min_window %s)',
                           target_set(), rc::val('compact_soft_max_tokens'), min_window());
        push @out, smoke_lines(), allow_lines($opt->{cwd}), user_run_lines(undef);
        push @out, store_lines($opt->{cwd}, undef, undef, undef, undef, []);
        push @out, watch_lines(undef);
        args::out(@out);
        return 0;
    }
    my $mod = _bytes_deep(rollup::stream_rows(rc::stream_path('mod')));
    my $classic = _bytes_deep(rollup::stream_rows(rc::stream_path('classic')));
    my @all = (@$mod, @$classic);

    # thresholds
    my $eff = _last($mod, 'config_effective');
    if ($eff) {
        my %cl;
        for my $r (grep { ($_->{ev} // '') eq 'config_clamped' } @$mod) { $cl{ $r->{key} } = $r->{configured} if defined $r->{key} }
        my @parts;
        for my $k (qw(target soft_max window native_trigger)) {
            next unless defined $eff->{$k};
            my $v = $eff->{$k};
            next if !ref $v && $v =~ /\A-/;    # a raw negative value is never shown
            # the thresholds are read again within a session: a clamp of an earlier read is not this one's
            delete $cl{$k} if ref $eff->{clamped} eq 'ARRAY' && !grep { $_ eq $k } @{ $eff->{clamped} };
            my $raw = $k eq 'target' && !exists $cl{$k} ? rc::val('compact_target_tokens') : undef;
            $cl{$k} = $raw if defined $raw && $raw < $v && $v == target_set();
            $v .= " (clamped from $cl{$k})" if exists $cl{$k};
            push @parts, "$k $v";
        }
        my $mw = (defined $eff->{min_window} && !ref $eff->{min_window} && $eff->{min_window} =~ /\A(?:\d+|never)\z/)
               ? $eff->{min_window} : min_window();
        push @parts, "min_window $mw";
        my $small = ($eff->{disabled} // '') eq 'trigger-disabled-small-window';
        my $state = ($eff->{disabled} && !$small) ? " · plugin compactions off ($eff->{disabled})" : '';
        push @out, 'thresholds: ' . join(' · ', @parts) . $state;
        push @out, small_window_line($eff->{window}, $mw) if $small;
        push @out, planned_line($eff, $cl{target}, $cl{soft_max} // $eff->{soft_max}) unless $eff->{disabled};
    } else {
        push @out, sprintf('thresholds: no mod row yet (settings: target %s · soft max %s · min_window %s)',
                           target_set(), rc::val('compact_soft_max_tokens'), min_window());
    }
    # the newest thresholds row says it; a triggers_off row alone counts only without one
    push @out, 'triggers: off (triggers-off)'
        if $eff ? ($eff->{disabled} // '') eq 'triggers-off' : grep { ($_->{ev} // '') eq 'triggers_off' } @$mod;
    my $headless = is_headless($mod);
    push @out, headless_lines($headless);

    # last 5 compactions
    my $rolls = rollup::join_copies(_bytes_deep(rollup::rows($d)), $classic);
    my @last = @$rolls > 5 ? @$rolls[-5 .. -1] : @$rolls;
    my $nonok = grep { defined $_->{verdict} && $_->{verdict} !~ /^(?:ok(?:-trailer|-unclosed)?|native)$/ } @last;
    push @out, summary_form_lines($sid);
    # a kept rollup size that disagrees with the boundary row joined by nonce
    my $jc = grep { $_->{join_conflict} } @$rolls;
    push @out, sprintf('compactions: %d in this session; last %d (%d not ok)%s:', scalar @$rolls, scalar @last, $nonok,
                       ($jc ? " · join_conflict $jc" : ''));
    for my $r (reverse @last) {
        push @out, sprintf('  %s · %s · %s · %s · %s · %s %s', $r->{ts} // '-', $r->{actor} // '-', $r->{seat_state} // '-',
                           $r->{trigger} // '-', $r->{verdict} // '-', ($r->{pointer} ? 'pointer' : 'copy'),
                           defined $r->{copy_path} ? util::abbrev(rc::root() . "/" . util::fsb($r->{copy_path})) : ($r->{copy} // 'none'));
    }

    # escalations
    my %n;
    # a verdict_mismatch whose texts differ only by Claude Code's trailer after the sentinel
    # (`trailer`: the copy is complete) is no escalation; its row stays in the log
    for my $r (@all) { my $e = $r->{ev} // ''; next if $e eq 'verdict_mismatch' && $r->{trailer}; $n{$e}++ if grep { $_ eq $e } @ESCALATIONS }
    # The classic saver has no mod stream: its EXISTS sha-differs (a second summary under one
    # nonce, which is not saved) counts as copy_mismatch; the mod logs its own for writer mod.
    $n{copy_mismatch} += grep { ($_->{ev} // '') eq 'copy' && ($_->{result} // '') eq 'mismatch' && ($_->{writer} // '') ne 'mod' && !$_->{trailer} } @$classic;
    my @esc = map { "$_ $n{$_}" } grep { $n{$_} } @ESCALATIONS;
    push @out, 'escalations: ' . (@esc ? join(', ', @esc) : 'none');

    # halt and continues: the session's record of automatic work (lib/autorec.pm), whose waiting
    # resume says when the pause ends by itself, shown while that is ahead. Without a record, what a
    # version up to 0.1.25 left: halt.json as {active, reason, since}, and the mod's continue rows.
    my $now = util::now();
    my ($rec) = -e autorec::path(rc::watch(), $sid) ? eval { autorec::load(autorec::path(rc::watch(), $sid), $now * 1000) } : ();
    my $hraw = $rec ? undef : util::read_file("$d/halt.json");
    my $h = $rec ? $rec->{halt} : defined $hraw ? _bytes_deep(eval { jsonc::decode($hraw) }) : undef;
    my $halted = ref $h eq 'HASH' && ($rec || $h->{active} || $h->{halted}) ? 1 : 0;
    my $ra = $halted && $rec && $rec->{op} && $rec->{op}{kind} eq 'resume' ? $rec->{op}{due} / 1000 : undef;
    my $by = !defined $ra || $ra <= $now ? ''
        : ', resumes by itself about ' . (util::day($ra) eq util::day($now) ? '' : util::day($ra) . ' ') . util::hhmm($ra);
    my $cont = $rec ? autorec::in_hour($rec, $now * 1000) : grep { ($_->{ev} // '') eq 'continue' && ($_->{result} // '') eq 'submitted'
                      && $now - (util::parse_iso($_->{ts} // '') // 0) <= 3600 } @$mod;
    # (Not known for an hour after a record that could not be read.)
    push @out, sprintf('halt: %s · continues this hour: %s of %s',
                       ($halted ? 'on (' . ($h->{reason} // 'unknown') . ")$by" : 'off'),
                       $cont // 'unknown', (eval { settings::num_clamped('max_auto_continues_per_hour') })[0] // rc::val('max_auto_continues_per_hour'));

    push @out, smoke_lines(), allow_lines($opt->{cwd}), user_run_lines($sid);

    # policy
    my $pol = _last($mod, 'policy');
    push @out, $pol ? sprintf('policy: mods managed only %s · hooks managed only %s',
                              ($pol->{mods_managed_only} ? 'yes' : 'no'), ($pol->{hooks_managed_only} ? 'yes' : 'no'))
                    : 'policy: no mod row yet';
    push @out, store_lines($opt->{cwd}, $d, $classic, $headless, $sid, $mod);

    my $last_row = (sort map { $_->{ts} // '' } @$classic)[-1];
    push @out, 'last hook row: ' . ($last_row // 'none');
    push @out, rulings_setting_line(), health_lines($classic, $sid);
    push @out, watch_lines($sid);
    args::out(@out);
    return 0;
}

# Lines on summary_form native and native-plus only: that it is on (or that rulings_pages keeps the plugin's own form),
# then, in any form, how many of this session's saved files are pointers (copies::is_pointer) and the
# transcript that has their summaries (the newest one's, with how many when they name more than one).
sub summary_form_lines {
    my ($sid) = @_;
    my @l;
    my $form = rc::val('summary_form') // '';
    if ($form =~ /\Anative(?:-plus)?\z/) {
        push @l, settings::plus_form(rc::settings())
            ? "summary form: native-plus (Claude Code's own request, plus one added instruction)"
            : settings::native_form(rc::settings())
            ? "summary form: native (Claude Code's own; the plugin adds nothing to a compaction request)"
            : "summary form: handoff (summary_form is $form, but rulings_pages is on and needs the plugin's form)";
    }
    my @p = grep { copies::is_pointer($_->{fm}) } map { @{ copies::session_copies($sid, $_) } } qw(sub main);
    if (@p) {
        my %t = map { ($_->{fm}{transcript_path} // '' => 1) } @p;
        my $tp = $p[-1]{fm}{transcript_path};
        push @l, sprintf("pointers: %d saved %s no summary text; the full %s in Claude Code's transcript%s%s", scalar @p,
                         (@p == 1 ? 'file holds' : 'files hold'), (@p == 1 ? 'summary is' : 'summaries are'),
                         (defined $tp && $tp ne '' ? ' ' . util::abbrev($tp) : ''), (keys %t > 1 ? ' and ' . (keys(%t) - 1) . ' more' : ''));
    }
    return @l;
}

# version / smoke (machine-wide: <watch>/version.json)
sub smoke_lines {
    my $vraw = util::read_file(rc::watch() . '/version.json');
    my $v = defined $vraw ? _bytes_deep(eval { jsonc::decode($vraw) }) : undef;
    return ('smokeDue: none' . (ref $v eq 'HASH' && $v->{lastVersion} ? " (Claude Code $v->{lastVersion})" : ''))
        unless ref $v eq 'HASH' && defined $v->{smokeDue} && $v->{smokeDue} ne '';
    my $store = ctx::store_cmd();
    return ("smokeDue: $v->{smokeDue} (Claude Code changed; "
            . (defined $store ? "run: ! " . util::text($store) . " smoke)"
               : "run the plugin's smoke command; its folder path holds both quote kinds, so no command line can name it: store_path_unquotable)"),
            '  the instruction text\'s "next window has / lacks" list was last reviewed for '
            . ($v->{previousVersion} // 'the previous version') . '; live smoke checks to re-run: compaction and resume delivery, the compaction nudge, background subagents');
}

# The refused roots of the private store, one line each (unsafe roots). For roots in a git work tree
# and not ignored, one more line per folder to ignore: the roots, their work tree, and the two ways out
# (ignore the folder there, or set the key to a folder outside any work tree). A root under the state
# folder (~/.local/state/<plugin>), which holds every default root, names that folder when it
# lies strictly inside the work tree: a home folder that is a git work tree (a dotfiles repository)
# refuses all of them until it is ignored. A work tree at or under the state folder (git init there)
# names the root's own path, joined by a later root under it in the same work tree (.watch under the
# handoff root); a root that is itself its work tree's top has nothing to ignore it in, so only the key
# to set. log_dir is named as a key only when it is set (unset, it follows handoff_root), unless it is
# the only key a line has.
sub root_lines {
    my @out;
    my $p = rc::paths() || {};
    my %path = (handoff_root => $p->{root}, log_dir => $p->{watch}, disposable_root => $p->{disposable});
    my $state = eval { util::dirname(paths::state_default()) };
    $state = undef if defined $state && $state eq '/';
    my $inside = sub {
        my ($real, $wt) = @_;
        my $top = $wt eq '/' ? '/' : "$wt/";
        return index($real, $top) == 0 && length($real) > length($top);
    };
    my @fix;
    for my $key (qw(handoff_root log_dir disposable_root)) {
        next if rc::root_ok($key);
        my $why = rc::root_reason($key);
        push @out, "root: $key refused (" . util::text($why) . '); copies and evidence under it are not written';
        next unless ($why // '') eq 'root-in-git' && defined $path{$key};
        my $wt = roots::check_path($path{$key})->{worktree};
        next unless defined $wt;
        my $at = $path{$key};
        my $dir = (defined $state && index("$at/", "$state/") == 0 && $inside->(util::real_path($state) // $state, $wt))
                ? $state : $at;
        my ($f) = grep { $_->{wt} eq $wt && index("$dir/", "$_->{dir}/") == 0 } @fix;
        push @fix, $f = { dir => $dir, wt => $wt } unless $f;
        push @{ $f->{paths} }, $at;
        push @{ $f->{all} }, $key;
        push @{ $f->{keys} }, $key unless $key eq 'log_dir' && (rc::val('log_dir') // '') eq '';
    }
    my $set = sub { 'set ' . join(' and ', @_) . ' in /config to ' . (@_ > 1 ? 'folders' : 'a folder') . ' outside any git work tree' };
    for my $f (@fix) {
        my $real = util::real_path($f->{dir}) // $f->{dir};
        my @keys = @{ $f->{keys} || [] };
        my $head = '  in git, not ignored: ' . join(', ', map { util::abbrev($_) } @{ $f->{paths} })
                 . ' (work tree ' . _home_form($f->{wt}) . '); to fix, ';
        if ($real eq $f->{wt}) {
            push @out, $head . $set->(@keys ? @keys : @{ $f->{all} });
            next;
        }
        my $top = $f->{wt} eq '/' ? '/' : "$f->{wt}/";
        my $line = $inside->($real, $f->{wt})
                 ? ' (the line /' . util::text(substr($real, length($top))) . '/ in ' . _home_form("$top.gitignore") . ')' : '';
        push @out, $head . 'ignore ' . util::abbrev($f->{dir}) . "/ there$line" . (@keys ? ', or ' . $set->(@keys) : '');
    }
    return @out;
}

# _home_form(real path) -> the path with the real home folder written `~` (a work tree is a real path).
sub _home_form {
    my ($p) = @_;
    my $h = util::real_path(util::home());
    if (defined $h && $h ne '' && $h ne '/') {
        return '~' if $p eq $h;
        return '~/' . util::text(substr($p, length($h) + 1)) if index($p, "$h/") == 0;
    }
    return util::abbrev($p);
}

# The lines from the settings and the store, not from this session's streams: unsafe roots,
# handoff mode, automatic relaunch (this session's jobs only with its folder d), prod reads,
# protected branches, idle compaction (with this session's idle_mode row when there is one),
# settings, queue mode, kept stashes, former-name options, notes.
# The U-06 pattern warnings read this session's hook rows (classic), so without a session id
# there are none to show.
sub store_lines {
    my ($cwd, $d, $classic, $headless, $sid, $mod) = @_;
    my @out;
    push @out, root_lines();
    push @out, legacy_lines();
    push @out, mode_lines($cwd);
    push @out, relaunch_lines($d);
    push @out, restart_lines($sid, $mod || []);
    push @out, prod_lines();
    push @out, protected_lines();
    push @out, regex_lines($classic);
    push @out, idle_lines($headless, $mod), keep_warm_lines($headless, $sid, $mod), usage_lines($sid), settings_keys_line(), values_lines();
    # The queue adapter mode (no queue call: the setting, the file and this
    # session's last list outcome); /status is the only place that says `queue: off`. Without a
    # session id that outcome is not read, so `on` says so
    my $q = queue::mode_text();
    $q .= " (this session's queue state unknown: no session id)" if $q eq 'on' && !defined $d;
    push @out, 'queue: ' . $q;
    # 0.1.6: while queue_cmd is set, a pointer to the user-run `queue check` (user_run_lines), which tests the program
    push @out, '  queue check (user-run, above) runs your program\'s list once and checks the reply against assets/queue-contract.md'
        if $q ne 'off' && defined ctx::store_cmd();
    push @out, kept_lines();
    push @out, former_name_lines();
    push @out, map { "note: " . util::text($_) } @{ rc::settings()->{notes} || [] };
    return @out;
}

# Old default folders (0.1.2): while handoff_root is the default, the old default ~/.claude/handoffs
# is read, never written, and never moved (`migrate --apply` copies it on request); one line says so, with
# its bucket count, or that the unsafe-root checks skipped it. The same for disposable_root and the old
# ~/.claude/trash-staging, with its dated folders. No line when there is no such folder.
sub legacy_lines {
    my @out;
    my $l = rc::legacy();
    if (defined $l) {
        my $n = 0;
        for my $repo (grep { !/^\./ && -d "$l/$_" } util::list_dir($l)) {
            $n += scalar grep { !/^\./ && -d "$l/$repo/$_" } util::list_dir("$l/$repo");
        }
        push @out, 'legacy handoff root ' . util::abbrev($l) . ": read-only, $n bucket" . ($n == 1 ? '' : 's');
    } elsif (defined rc::legacy_path() && defined rc::legacy_refused()) {
        push @out, 'legacy handoff root ' . util::abbrev(rc::legacy_path()) . ': skipped (' . util::text(rc::legacy_refused()) . ')';
    }
    my $d = rc::disposable_legacy();
    if (defined $d) {
        my $n = scalar grep { !/^\./ && -d "$d/$_" } util::list_dir($d);
        push @out, 'legacy disposable root ' . util::abbrev($d) . ": read-only, $n folder" . ($n == 1 ? '' : 's');
    } elsif (defined rc::disposable_legacy_path() && defined rc::disposable_legacy_refused()) {
        push @out, 'legacy disposable root ' . util::abbrev(rc::disposable_legacy_path()) . ': skipped ('
                   . util::text(rc::disposable_legacy_refused()) . ')';
    }
    push @out, '  migrate (user-run, above) lists what it would copy into the new folders; --apply copies; nothing is deleted' if @out && grep { /read-only/ } @out;
    return @out;
}

# Verdict 8 §9 (off by default): the rulings pages setting is experimental, so status names its state
# on one line before the health line: `rulings pages: off (the default; experimental)` at its default,
# `rulings pages: off` when set off, `rulings pages: on (experimental: it can lose a ruling; see the
# limitations page)` when on.
sub rulings_setting_line {
    my $v = eval { rc::val('rulings_pages') };
    my $src = eval { rc::settings()->{source}{rulings_pages} } // 'default';
    return 'rulings pages: on (experimental: it can lose a ruling; see the limitations page)' if $v;
    return 'rulings pages: off' . ($src eq 'default' ? ' (the default; experimental)' : '');
}

# 0.1.20 rulings health (lib/rulingshealth.pm; design §6.2): one `health:` line from this session's
# content-free rows, once a compaction was checked or rulings pages were rendered; built as
# characters (args::out encodes once), so its separators are valid UTF-8 (verdict 1, M18).
#   health: rulings 53 in force · 12 in full in the last summary · pages 2/2 delivered · retired 1, said 0 times · unfiled 0 · shown only as an id 0
sub health_lines {
    my ($rows, $sid) = @_;
    my ($hc, $pd, $rp);
    my ($said, $idonly) = (0, 0);
    for my $r (@{ $rows || [] }) {
        my $e = $r->{ev} // '';
        if ($e eq 'health_compaction') { $hc = $r }
        elsif ($e eq 'pages_delivered') { $pd = $r }
        elsif ($e eq 'rulings_pages') { $rp = $r }
        elsif ($e eq 'retired_value_stated') { $said++ }
        elsif ($e eq 'ruling_id_only') { $idonly++ }
    }
    # (self-attack set 3) a session whose first compaction never reached a finished check still says so
    my $u = _unfiled_now($sid);
    return () unless $hc || $rp || (defined $u && $u eq 'stale');
    my $n = sub { my $v = $_[0]; return (defined $v && !ref $v && $v =~ /\A[0-9]+\z/) ? 0 + $v : 0 };
    my @p;
    push @p, $hc ? sprintf('rulings %d in force', $n->($hc->{in_force})) : 'rulings: no compaction checked yet';
    push @p, sprintf('%d in full in the last summary', $n->($hc->{full})) if $hc;
    push @p, $pd ? sprintf('pages %d/%d delivered', $n->($pd->{found}), $n->($pd->{pages}))
           : $rp ? sprintf('pages %d rendered, delivery not checked yet', $n->($rp->{pages})) : 'pages none';
    push @p, sprintf('retired %d, said %d time%s', $n->($hc ? $hc->{retired} : $rp->{retired}), $said, $said == 1 ? '' : 's');
    # verdict 6 rule 7: a compaction whose check did not finish left no count (rulings/unfiled.json
    # holds PreCompact's stale mark), so the count is not checked; a later finished check (a handoff
    # publish) gives the current count
    push @p, defined $u && $u eq 'stale' ? 'unfiled not checked' : $hc ? (defined $u ? "unfiled $u" : sprintf('unfiled %d', $n->($hc->{unfiled}))) : ();
    push @p, sprintf('shown only as an id %d', $idonly);
    my $line = 'health: ' . join(" \x{b7} ", @p);
    # all its characters are under 256, so perl keeps it as bytes; flagged, args::out encodes it
    utf8::upgrade($line);
    return ($line);
}

# (verdict 9 rule 5: a count older than the transcript's newest compaction reads as stale too: sessions::count_fresh;
# the transcript is the session's own, found from the working folder)
our $CWD;
# _unfiled_now(sid) -> 'stale' when <watch>/<sid>/rulings/unfiled.json holds PreCompact's stale mark, the
# count of a finished check that read the transcript (a whole number), else undef.
sub _unfiled_now {
    my ($sid) = @_;
    my $w = rc::watch();
    return undef unless defined $sid && defined $w;
    my $raw = util::read_file("$w/$sid/rulings/unfiled.json", 65536) // return undef;
    my $j = eval { jsonc::decode($raw) };
    return undef unless ref $j eq 'HASH' && ($j->{v} // 0) == 1 && ($j->{sid} // '') eq $sid;
    return 'stale' if ref $j->{stale} && "$j->{stale}" eq 'true';
    return undef unless ref $j->{read} && "$j->{read}" eq 'true';
    my $tp = do { my $t = defined $j->{tp} && !ref $j->{tp} ? util::fsb($j->{tp}) : undef; defined $t && -f $t ? $t : undef }
          // eval { require "gsd.pm"; gsd::transcript_path($sid, undef, $CWD // do { require Cwd; Cwd::getcwd() }) };
    return 'stale' unless eval { sessions::count_fresh($j, $tp) };
    my $c = $j->{count};
    return defined $c && !ref $c && $c =~ /\A[0-9]{1,9}\z/ ? 0 + $c : undef;
}

# 0.1.3: the watcher's one-line verdict opens the output (lib/watch/status.pm verdict): this
# session's saved copies and open alerts, or the store's over 7 days without a sid; none while
# the watcher is off.
sub verdict_lines {
    my ($sid) = @_;
    my $v = eval { require "watch.pm"; watch::verdict_line($sid) };
    return (defined $v && !ref $v) ? ($v) : ();
}

# watcher lines: this session's alerts only with a sid, then the store-wide counts.
# The seam returns [line] (lib/watch.pm); a plain list is taken too.
sub watch_lines {
    my ($sid) = @_;
    my @wl = eval { require "watch.pm"; watch::status_lines($sid) };
    @wl = map { ref $_ eq 'ARRAY' ? @$_ : $_ } @wl;
    return grep { defined && !ref } @wl;
}

# Handoff-root mode: the mode line; when declared but not accepted, the accept route (the
# /config row or editing settings.json by hand; there is no typed mod command for it yet);
# the ignored and .gitignore-drift notes; the exports in this worktree.
sub mode_lines {
    my ($cwd) = @_;
    my $m = rc::mode($cwd);
    my @l = ("handoff mode: $m->{mode} ($m->{reason})");
    my $root = util::text($m->{root_rel} // ($m->{decl} && $m->{decl}{root}) // $repomode::DEFAULT_ROOT);
    if ($m->{declared} && !$m->{accepted}) {
        push @l, '  this repository asks for repo mode; to accept it, add ' . util::text($m->{main_checkout} // $m->{toplevel})
                 . ' to repo_roots in /config (or in your settings file by hand)';
    }
    push @l, "  exports in $root are git-ignored; they will not be committed" if $m->{ignored};
    push @l, "  $root/.gitignore lacks the generated lines; the plugin never edits it" if $m->{gitignore_drift};
    push @l, "  exports in this worktree: $m->{exports} under $root" if $m->{declared} && defined $m->{root_rel};
    push @l, 'handoff_root must stay outside the repository; repo mode only exports into it' if $m->{declared} && $m->{store_inside};
    push @l, "  repo_roots: stale entry " . util::text($_) . " (not a folder)" for @{ $m->{stale} || [] };
    return @l;
}

# Automatic relaunch needs a job's output file; the source is the
# Bash result text, checked against the task-file layout. The state follows
# relaunch_auto; this session's jobs without a confirmed output path ask. Then pending
# relaunches no recorded job matched.
my %RELAUNCH_STATE = (on => 'active (read-only jobs and allowlisted jobs)', shadow => 'shadow (reports would-relaunch, runs nothing)', off => 'off');
sub relaunch_lines {
    my ($d) = @_;
    my $rl = settings::relaunch(rc::settings());
    my @l;
    my $src = $jobrec::OUTPUT_PATH_SOURCE;
    my $state = $src eq 'none' ? 'inactive (no output path)' : $RELAUNCH_STATE{ $rl->{auto} } // 'off';
    push @l, "automatic relaunch: $state · relaunch_auto $rl->{auto}";
    if ($src ne 'none') {
        my @jobs = defined $d ? grep { ($_->{ev} // '') eq 'job' } @{ jobrec::read_rows(jobrec::jobs_path($d)) } : ();
        my $with = grep { defined $_->{output_path} } @jobs;
        my $differs = grep { ($_->{output_path_check} // '') eq 'differs' } @jobs;
        my $line = $src eq 'layout' ? '  output path: from the task-file layout'
                 : '  output path: from the Bash result text, checked against the task-file layout';
        $line .= ' · this session ' . scalar(@jobs) . " jobs, $with with an output path" if @jobs;
        $line .= ", $differs differ from the layout" if $differs;
        push @l, $line;
    }
    # the allowlist is active; it acts only while relaunch_auto is on
    push @l, '  relaunch_allow: ' . scalar(@{ $rl->{allow} }) . ' patterns, '
              . ($rl->{auto} eq 'on' ? 'active' : "not used while relaunch_auto is $rl->{auto}")
        if @{ $rl->{allow} };
    push @l, "  config: $_->{key} invalid, " . ($_->{key} eq 'relaunch_auto' ? 'off used' : 'pattern dropped') for @{ $rl->{invalid} };
    push @l, "  config: $_->{key} $_->{configured} clamped to $_->{used}" for @{ $rl->{clamped} };
    for my $p (defined $d ? @{ jobrec::unmatched($d) } : ()) {
        push @l, '  relaunch unmatched: ' . ($p->{task_id} // '-') . ' (no recorded job ran the bumped command)';
    }
    return @l;
}

# ---------------------------------------------------------------- restart on update
# Read only; `claude --version` (5 s) only while the setting is on.
my %RESTART_LAST = (
    'background-work' => 'background tasks would be lost', crons => 'session crons would be lost', draft => 'a draft in the prompt box',
    present => 'someone at the prompt', remote => 'a remote client', attached => 'a client attached', 'session-rules' => 'rules set for this session',
    'session-dirs' => 'folders added in this session', worktree => 'in a worktree',
    'no-launcher' => 'not started through the launcher', 'fg-not-shipped' => 'terminal restarts not enabled in this version yet',
    'bg-not-shipped' => 'background restarts not enabled in this version yet',
    'on-hold' => 'that release is on hold', 'bypass-left' => 'a permission bypass would come back',
    'restriction-lost' => 'a restriction it was started with would be lost (a launch flag a restart does not apply again)',
    'keepset-unverified' => 'a restriction it was started with may be lost (what a restart keeps is not checked for that version yet)',
    'mode-unknown' => 'the permission mode to restart in is not known',
);
# The launcher's refusal reasons (its file contract), for the `launcher did not restart` line.
my %LAUNCHER_REASON = (
    'exit-code' => 'Claude Code did not exit cleanly', pattern => 'the note was not valid', proto => 'another note version',
    token => 'the note was for another launch', age => 'the note was too old', window => 'the exit came too late',
    'other-session' => 'the launch was bound to another session', bypass => 'bypass was not allowed at launch',
    'mode-changed' => 'the permission mode changed', 'launch-file' => 'a file it was started with is gone',
    cap => '3 restarts in the last hour', 'no-terminal' => 'no terminal to start it in',
    consume => 'the note could not be taken', cancelled => 'stopped with Ctrl+C',
    'start-failed' => 'the new version did not start',
);
sub _hm { my ($ms) = @_; return defined $ms && $ms =~ /\A[0-9]+\z/ ? util::hhmm(int($ms / 1000)) : '--:--' }
sub restart_lines {
    my ($sid, $mod) = @_;
    my @l;
    my $brand = ctx::brand();
    my $set = rc::val('restart_on_update') // 'off';
    my $src = rc::settings()->{source}{restart_on_update} // 'default';
    my $os = restart::os_name();
    my $route_off = 0;
    if ($os ne 'darwin' && $os ne 'linux') {
        push @l, 'restart on update: not available on Windows yet';
    } elsif ($set eq 'off') {
        push @l, 'restart on update: off' . ($src eq 'default' ? ' (default) · set restart_on_update in ~/.claude/settings.json to turn it on' : '');
    } elsif ($set eq 'shadow') {
        push @l, 'restart on update: shadow (logs would-restart, restarts nothing)';
    } else {
        my $route;
        if (($ENV{CLAUDE_CODE_SESSION_KIND} // '') eq 'bg') {
            # Before the background route ships (the restriction gate) no `→ restarts` clause follows.
            $route_off = restart::bg_route() ? 0 : 1;
            $route = 'background session (claude respawn)'
                     . ($route_off ? ' · background restarts are not enabled in this version yet' : '');
        } else {
            my $launch = $ENV{ restart::launch_env_name() };
            my $lr = (defined $launch && $launch ne '' && defined $sid) ? restart::launcher($launch, $sid) : undef;
            if ($lr && $lr->{ok}) {
                # Until that route ships it is off (fg-not-shipped): no `→ restarts` clause.
                $route_off = restart::fg_route() ? 0 : 1;
                $route = "launcher $brand-claude (proto $restart::PROTO, pid $lr->{pid})"
                         . ($route_off ? ' · terminal restarts are not enabled in this version yet' : '');
            } else {
                my $path = util::text(ctx::root()) . "/scripts/$brand-claude";
                push @l, 'restart on update: on · this session was not started through the launcher; foreground sessions need it:',
                         qq(  install: "$path" --install), "  then start sessions with: $brand-claude [your claude arguments]";
            }
        }
        push @l, "restart on update: on · $route · " . _drift_text($route_off) if defined $route;
    }
    my ($last) = reverse grep { ($_->{ev} // '') =~ /\Arefresh_(done|skipped|failed|would|start)\z/ } @$mod;
    if ($last) {
        my $t = util::hhmm(util::parse_iso($last->{ts} // '') // util::now());
        my ($ev, $why) = ($last->{ev}, $last->{why} // 'other');
        my $ft = join(' → ', grep { defined } $last->{from}, $last->{to});
        if ($ev eq 'refresh_done') { push @l, "  last: restarted $ft at $t (same session)" }
        elsif ($ev eq 'refresh_would') {
            my @it = ref $last->{items} eq 'ARRAY' ? @{ $last->{items} } : ();
            push @l, "  last: would restart $ft ($t)" . (@it ? '; running then: ' . join(', ', @it) : '');
        }
        elsif ($ev eq 'refresh_start') { push @l, "  last: restarting on $last->{to} ($t)" }
        elsif ($ev eq 'refresh_skipped') {
            my $w = $RESTART_LAST{$why} // $why;
            $w .= ' (' . join(', ', @{ $last->{types} }) . ')' if ref $last->{types} eq 'ARRAY' && @{ $last->{types} };
            push @l, "  last: waiting, $w (as of $t)";
        } else {
            my $retry = (grep { $_ eq $why } qw(exit-not-run exit-refused respawn-refused not-respawned)) ? '; one more try at the next compaction' : '';
            push @l, "  last: failed, $why ($t)$retry";
        }
    }
    my $now = restart::now_ms();
    for my $f (restart::failed_bg(rc::watch(), $now, 1)) {
        push @l, "  restart of background session $f->{short} failed ($f->{code}, " . _hm($f->{at}) . "). Start it again with: claude respawn $f->{short}   or look at it with: claude attach $f->{short}";
    }
    for my $r (restart::refusals()) {
        next unless defined $r->{sid} && $now - $r->{at} * 1000 < $restart::REPORT_MS;
        my $why = $LAUNCHER_REASON{ $r->{reason} };
        push @l, '  launcher did not restart session ' . substr($r->{sid}, 0, 8) . " ($r->{reason}" . (defined $why ? ": $why" : '')
                 . ', ' . util::hhmm($r->{at}) . "). Resume with: claude --resume $r->{sid}";
    }
    return @l;
}

# _drift_text(off) -> `Claude Code X running, Y installed → restarts at the next compaction` (with
# off, a route not enabled yet: no arrow clause), or `up to date (X)`, or `installed version
# unknown`.
sub _drift_text {
    my ($off) = @_;
    my $run = rc::exec_version() // rc::cc_version();
    my $bin = restart::claude_bin();
    my $r = defined $bin ? util::run([$bin, '--version'], timeout_ms => 5000) : { exit => -1, out => '' };
    my ($inst) = ($r->{exit} == 0 ? $r->{out} : '') =~ /\A\s*([0-9]+\.[0-9]+\.[0-9]+)(?:\s|\z)/;
    return 'installed version unknown' unless defined $inst && restart::is_ver($run // '');
    return "up to date ($run)" unless restart::vcmp($inst, $run) > 0;
    return "Claude Code $run running, $inst installed" . ($off ? '' : ' → restarts at the next compaction');
}

# ---------------------------------------------------------------- watcher
# The first line: the watcher state, the size of its logs and the number of sessions; with
# `off` what stays written. The first-run notice line while its marker is missing (the mod
# claims it at session.start; a session where the mod never ran shows it here).
# 0.1.3 version skew: this session's plugin copy (its version and folder), then the notice when
# sessions started since run another version or (0.1.4) an install replaced this copy
# (lib/plugver.pm); also without a session id.
sub plugin_lines {
    my @l = ('plugin: ' . ctx::version() . ' · ' . util::abbrev(ctx::root()));
    my $n = plugver::line();
    push @l, "plugin notice: $n" if defined $n;
    return @l;
}

sub watcher_lines {
    my $w = settings::trim(lc(rc::val('watcher') // 'shadow'));
    my $brand = ctx::brand();
    return ('watcher: false · existing logs kept (nothing deleted) · core files still written: copies check, '
            . 'background list, heal counters, rollups, liveness') if $w eq 'off';
    my ($bytes, $sids) = _watch_size(rc::watch());
    my @l = ("watcher: true · logs " . _size($bytes) . " in $sids sessions · share: /$brand:report · off: watcher = false in /config");
    my $n = notice::spec();
    push @l, "notice: $n->{text}" unless notice::shown(rc::watch(), $n->{id});
    return @l;
}

# _watch_size(dir) -> (bytes of every file under it, sessions with a stream file); no symlink is
# followed; at most 100,000 entries are counted
sub _watch_size {
    my ($dir) = @_;
    my ($bytes, %sid, $n) = (0);
    my @stack = ($dir);
    while (@stack && ($n // 0) < 100_000) {
        my $d = pop @stack;
        for my $e (util::list_dir($d)) {
            $n++;
            my $p = "$d/$e";
            next if -l $p;
            if (-d _) { push @stack, $p; next }
            $bytes += -s _ // 0 if -f _;
            $sid{$1} = 1 if $d eq $dir && $e =~ /\A([0-9A-Za-z][0-9A-Za-z._-]*?)(?:\.classic|\.alerts)?\.jsonl\z/;
        }
    }
    return ($bytes, scalar keys %sid);
}

sub _size {
    my ($b) = @_;
    return "$b B" if $b < 1024;
    return sprintf('%d KB', int($b / 1024 + 0.5)) if $b < 1024 * 1024;
    return sprintf('%.1f MB', $b / (1024 * 1024)) if $b < 1024 * 1024 * 1024;
    return sprintf('%.1f GB', $b / (1024 * 1024 * 1024));
}

# ---------------------------------------------------------------- min_window
# The smallest window that keeps plugin compactions on with these settings, from the shared
# clamp constants (spec `clamp`, the same object the mod and the watcher read; these literals
# are its fallback): max(soft_needed + native_offset + reserve, ceil(soft_needed / soft_ratio)),
# soft_needed = ceil(min_target * target_den / target_num); `never` when compact_soft_max_tokens is
# below soft_needed. A compact_target_tokens below min_target counts as that (config.ts; target_set).
our %CLAMP_FALLBACK = (native_offset => 33000, min_target => 120000, reserve_base => 52000, reserve_no_handoff => 100000,
                       window_floor => 100000, soft_ratio => 0.8, target_num => 2, target_den => 3,
                       handoff_tokens_min => 20000, handoff_tokens_max => 150000, target_room => 100000);
sub clamp_constants {
    my $c = spec::has('clamp') ? eval { spec::get('clamp') } : undef;
    my %k = %CLAMP_FALLBACK;
    if (ref $c eq 'HASH') {
        for my $x (keys %CLAMP_FALLBACK) { $k{$x} = $c->{$x} if defined $c->{$x} && !ref $c->{$x} && $c->{$x} =~ /\A\d+(?:\.\d+)?\z/ && $c->{$x} > 0 }
    }
    return \%k;
}

sub _ceil { my ($x) = @_; my $i = int($x); return $i < $x ? $i + 1 : $i }

# The planned compaction the settings ask for: a value below the smallest one counts as that.
sub target_set {
    my $v = rc::val('compact_target_tokens') // 0;
    my $least = clamp_constants()->{min_target};
    return $v < $least ? $least : $v;
}

sub _soft_needed { my ($c) = @_; return _ceil($c->{min_target} * $c->{target_den} / $c->{target_num}) }

sub min_window {
    my $c = clamp_constants();
    my $soft = rc::val('compact_soft_max_tokens') // 0;
    my $need = _soft_needed($c);
    return 'never' if $soft < $need;
    my $ht = settings::trim(lc(rc::val('handoff_turn') // 'halt'));
    my $h = settings::whole('handoff_turn_max_tokens', rc::val('handoff_turn_max_tokens') // 64000);
    $h = $c->{handoff_tokens_min} if $h < $c->{handoff_tokens_min};
    $h = $c->{handoff_tokens_max} if $h > $c->{handoff_tokens_max};
    my $reserve = $ht eq 'off' ? $c->{reserve_no_handoff} : $c->{reserve_base} + $h;
    my $a = $need + $c->{native_offset} + $reserve;
    my $b = _ceil($need / $c->{soft_ratio} - 1e-9);
    return $a > $b ? $a : $b;
}

# Headless loads: the load is headless when the mod's last `headless` row comes
# after this session's last `session` start row: Claude Code runs it headless (`claude -p`, the
# Agent SDK, or an app or editor built on it) and rejects a plugin's compaction call there, so
# the mod gives no nudge. A later interactive load of the same session (its own start row) ends
# it. Returns '' (not headless), `command` (the mod compacts by running `/compact`, the row's
# `compact: command`) or `none` (that path is off, or a row from before it had the field).
sub is_headless {
    my ($mod) = @_;
    my ($start, $headless, $compact) = (-1, -1, 'none');
    for my $i (0 .. $#$mod) {
        my $ev = $mod->[$i]{ev} // '';
        $start = $i if $ev eq 'session' && ($mod->[$i]{phase} // '') eq 'start';
        next unless $ev eq 'headless';
        $headless = $i;
        $compact = ($mod->[$i]{compact} // '') eq 'command' ? 'command' : 'none';
    }
    return $headless > $start ? $compact : '';
}

# The line for a headless load. Only what was seen live is said: Claude Code rejects the call
# under `claude -p` and the SDK; an app or editor is named as a possible host, not as tested. The
# plugin does not turn Claude Code's own automatic compaction on or off, whatever its setting.
sub headless_lines {
    my ($headless) = @_;
    return () unless $headless;
    return ('automatic compaction: by /compact; Claude Code runs this session headless (claude -p, the Agent SDK, '
            . "or an app or editor built on it), where it rejects a plugin's compaction call, so the plugin runs /compact "
            . 'at a turn end at or above the target and shapes it as usual, with no nudge, handoff turn or continue; '
            . "Claude Code's own automatic compaction is not affected") if $headless eq 'command';
    return ('automatic compaction: not available here; Claude Code runs this session headless (claude -p, the Agent SDK, '
            . "or an app or editor built on it), where it rejects a plugin's compaction call and its /compact did not "
            . "work for the plugin, so the plugin does not nudge or start compactions; Claude Code's own automatic "
            . 'compaction is not affected');
}

# The disabled-for-a-small-window sentence; never a negative number.
sub small_window_line {
    my ($win, $mw) = @_;
    my $w = (defined $win && !ref $win && $win =~ /\A\d+\z/) ? $win : undef;
    if ($mw eq 'never') {
        my ($v, $least) = (rc::val('compact_soft_max_tokens') // 0, _soft_needed(clamp_constants()));
        return 'plugin compactions off on every window: ' . ($v < $least ? "compact_soft_max_tokens is $v, and the smallest that works is $least"
                                                                          : 'a setting this session started with is too low');
    }
    return defined $w ? "plugin compactions off: window $w is below $mw, the smallest for these settings"
                      : "plugin compactions off: the window is below $mw, the smallest for these settings";
}

# Why the planned compaction comes before the size set, and the window that gives it: when Claude
# Code's own point holds it back, or a nudge point the user set (soft, as configured) does.
sub planned_line {
    my ($eff, $set, $soft) = @_;
    my ($t, $n, $w) = map { defined $_ && !ref $_ && /\A\d+\z/ ? $_ : undef } @$eff{qw(target native_trigger window)};
    return () unless defined $set && $set =~ /\A\d+\z/ && defined $t && defined $n && defined $w && $t < $set && $n <= $w;
    my $def = eval { rc::settings()->{defaults}{compact_soft_max_tokens} } // 600000;
    if (defined $soft && $soft =~ /\A\d+\z/ && $soft != $def && $soft < $set) {
        return "planned compaction at $t tokens, not at the $set set: compact_soft_max_tokens is $soft, and the planned compaction never comes after a nudge point you set." if $t >= $soft;
        $set = $soft;
    }
    my $room = clamp_constants()->{target_room};
    return "planned compaction at $t tokens, not at the $set set: Claude Code compacts by itself at $n on this window, and the plugin stays "
         . "$room below that so a long turn does not run into it. A window of about " . ($set + $room + $w - $n) . " or more gives $set.";
}

# ---------------------------------------------------------------- allow rule
# The rule for default mode with the absolute current folder, and one line per older plugin
# folder that an allow rule in the user's or the project's settings still names. Read only:
# nothing is written and no settings file is edited.
sub allow_lines {
    my ($cwd) = @_;
    my $store = ctx::store_cmd();
    my $root = ctx::root();
    return ('allow rule (default mode): none (the plugin folder path holds both quote kinds: store_path_unquotable)')
        unless defined $store;
    my @l = ('allow rule (default mode): Bash(' . util::text($store) . ' wait *)');
    my %cur = map { ($_ => 1) } grep { defined && $_ ne '' } ($root, $ENV{CLAUDE_PLUGIN_ROOT}, util::real_path($ENV{CLAUDE_PLUGIN_ROOT} // ''));
    my %old;
    for my $f (_allow_files($cwd)) {
        for my $old (_rule_folders($f)) { $old{$old} = 1 unless $cur{$old} || $cur{ util::real_path($old) // '' } }
    }
    push @l, 'allow rule for an older plugin folder: ' . util::abbrev($_) . '; current: ' . util::abbrev($root) for sort keys %old;
    return @l;
}

sub _allow_files {
    my ($cwd) = @_;
    my @f;
    my $cfg = $ENV{CLAUDE_CONFIG_DIR};
    push @f, "$cfg/settings.json" if defined $cfg && $cfg ne '';
    push @f, util::home() . '/.claude/settings.json';
    $cwd //= do { require Cwd; Cwd::getcwd() };
    my @proj = grep { defined } ($cwd);
    my $g = defined $cwd ? eval { git::where($cwd, 1000) } : undef;
    push @proj, $g->{toplevel} if ref $g eq 'HASH' && defined $g->{toplevel};
    for my $p (@proj) { push @f, "$p/.claude/settings.json", "$p/.claude/settings.local.json" }
    my %seen;
    return grep { !$seen{$_}++ && -f $_ && !-l $_ } @f;
}

# _rule_folders(settings file) -> the plugin folders its permissions.allow entries name before
# the launcher path part (/scripts/ and the launcher's file name)
sub _rule_folders {
    my ($f) = @_;
    my $raw = util::read_file($f, 4 * 1024 * 1024) // return ();
    my $j = eval { jsonc::decode($raw) };
    return () unless ref $j eq 'HASH' && ref $j->{permissions} eq 'HASH' && ref $j->{permissions}{allow} eq 'ARRAY';
    my $tail = '/' . $ctx::LAUNCHER_DIR . '/' . ctx::brand() . '-store';
    my @out;
    for my $e (@{ $j->{permissions}{allow} }) {
        next if ref $e || !defined $e;
        my $s = $e;
        utf8::encode($s) if utf8::is_utf8($s);
        my $pos = 0;
        while ((my $i = index($s, $tail, $pos)) >= 0) {
            my $before = substr($s, 0, $i);
            $before =~ s/\A.*["'(\s]//s;
            push @out, $before if $before =~ m{\A/};
            $pos = $i + length $tail;
        }
    }
    return @out;
}

# The commands the user types (with the leading !), with the real plugin folder. Without a
# session id the reconcile line is left out: it works on this session first. `migrate` only while an
# old default folder is read.
sub user_run_lines {
    my ($sid) = @_;
    my $store = ctx::store_cmd() // return ();
    $store = util::text($store);
    return ('user-run commands (type them yourself, with the leading !):',
            map { "  ! $store $_" } ('smoke', 'project init', 'project copy', 'watch prune',
                                     (defined $sid ? ("reconcile --sid $sid --orphans --full") : ()), 'report',
                                     'settings reset <key> --apply',
                                     # only while an old default folder is read (a dry run; --apply copies)
                                     (defined rc::legacy() || defined rc::disposable_legacy() ? ('migrate') : ()),
                                     # 0.1.6: only while queue_cmd is set (runs its list once; never add or adopt)
                                     (queue::mode()->{mode} ne 'off' ? ('queue check') : ())));
}

# ---------------------------------------------------------------- prod reads
my %SRC = (settings => 'settings file', default => 'default', safe => 'safe value');
sub prod_lines {
    my $r = rc::settings();
    my $p = eval { settings::prod($r) } || { reads => 'forbid', user => 0, invalid => [] };
    my $src = $SRC{ $r->{source}{unattended_prod_reads} // 'default' } // 'default';
    my $shipped = scalar(@{ $p->{classes} || [] }) - ($p->{user} // 0);
    # the setting as /config shows it (false = forbid, true = allow)
    my $reads = settings::switch_form('unattended_prod_reads', $p->{reads}) // 'false';
    my @l = ("unattended_prod_reads: $reads ($src) · production patterns: "
             . ($shipped > 0 ? 'prod-token' : 'none') . ' + ' . ($p->{user} // 0) . ' yours');
    for my $i (@{ $p->{invalid} || [] }) {
        push @l, $i->{key} eq 'prod_patterns' ? "  config: prod_patterns #$i->{index} invalid, dropped"
                                               : "  config: $i->{key} invalid, false used";
    }
    return @l;
}

# ---------------------------------------------------------------- protected branches
# The user's add-only protected_branches entries in use beside the shipped list, and one warning
# per ignored (invalid) entry by its position, never its text.
sub protected_lines {
    my $r = rc::settings();
    my $p = eval { settings::protected($r) } || { user => 0, invalid => [] };
    my $src = $SRC{ $r->{source}{protected_branches} // 'default' } // 'default';
    my @l = ('protected branches: the shipped list + ' . ($p->{user} // 0) . " yours ($src)");
    push @l, "  warning: protected_branches #$_->{index} invalid, ignored (the shipped list still applies)" for @{ $p->{invalid} || [] };
    return @l;
}

# ---------------------------------------------------------------- the user's patterns (U-06)
# One warning per pattern of the user's that this session stopped at its time bound
# (lib/userre.pm, `regex_timeout` rows), by key and position, never the pattern, with what the
# plugin did instead.
my %REGEX_SAFE = (secret_extra_rules => 'counted as a hit of its kind on what it checked', prod_patterns => 'counted as production',
                  protected_branches => 'counted as protected', ticket_pattern => 'no ticket used',
                  relaunch_allow => 'not allowlisted (asks)', deny_class_patterns => 'not used for the class');
my %REGEX_WHY = (timeout => 'stopped after its time limit', load => 'stopped while the machine was busy',
                 budget => 'not run (the time for your patterns was used up)', error => 'could not run');
my %REGEX_RANK = (timeout => 4, budget => 3, load => 2, error => 1);
sub regex_lines {
    my ($rows) = @_;
    my (%why, @order);
    for my $r (grep { ($_->{ev} // '') eq 'regex_timeout' } @{ $rows || [] }) {
        my ($k, $i, $w) = ($r->{key} // '', $r->{index} // '', $r->{why} // '');
        next unless $REGEX_SAFE{$k} && $i =~ /\A[0-9]{1,3}\z/;
        push @order, "$k.$i" unless exists $why{"$k.$i"};
        # one line per pattern: its most telling row (a slow pattern over a busy machine)
        $why{"$k.$i"} = $w if !defined $why{"$k.$i"} || ($REGEX_RANK{$w} // 0) > ($REGEX_RANK{ $why{"$k.$i"} } // 0);
    }
    my @l;
    for my $ki (@order) {
        my ($k, $i) = $ki =~ /\A(.+)\.([0-9]+)\z/;
        my $w = $why{$ki};
        push @l, "warning: $k #$i " . ($REGEX_WHY{$w} // 'stopped') . "; $REGEX_SAFE{$k}" . ($w eq 'timeout' ? ' (make the pattern simpler)' : '');
    }
    return @l;
}

# ---------------------------------------------------------------- idle compaction and the settings keys line
# Who compacts an idle session: native idle compaction (Claude
# Code), plugin idle compaction or nobody, and the idle handoff turn, with their token bands.
# The source is this session's last `idle_mode` row (the mod's own merged reading: `native`
# vetoed / compaction-off / on / unknown, `plugin_turn`, `plugin_compact`, `compact_min`, `cache_s`),
# which the mod writes at load and whenever the policy changes for the session id (a `/clear` gets its own). With no such row (no load or turn end of
# this session yet, no session id, or a row from before the plugin's own idle compaction), the
# line is read the same way from the user settings file and the helper's environment
# (`autoCompactEnabled` false, DISABLE_COMPACT or DISABLE_AUTO_COMPACT: automatic compaction off;
# `idleCompaction` false alone: Claude Code's own idle compaction off; a file that is not JSON:
# unknown, since an unreadable file means checking what happened), and says so. While Claude Code's own idle
# compaction is on (or unknown) a neutral note says it runs in sessions without the plugin too, and
# how to keep it to the plugin's; when the user file says `"idleCompaction": false` but the
# session reads it on, another note says a project, local, --settings or managed value turned it
# back on. The test seam (STORE_TEST_IDLE_CACHE_S) gets a line while it is set.
sub _json_false { my ($v) = @_; return jsonc::is_bool($v) && !$$v ? 1 : 0 }
# An environment flag as Claude Code reads one (deps.ts envTruthy).
sub _env_true { my ($v) = @_; return defined $v && $v =~ /\A\s*(?:1|true|yes|on)\s*\z/i ? 1 : 0 }
# CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS as native reads it (deps.ts compactMinOf): a positive integer
# gives max(100,000, v), anything else 200,000.
sub _compact_min {
    my $v = $ENV{CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS} // '';
    $v =~ s/\A\s+|\s+\z//g;
    return 200000 unless $v =~ /\A[0-9]{1,15}\z/ && $v > 0;
    return $v < 100000 ? 100000 : $v + 0;
}
# STORE_TEST_IDLE_CACHE_S as the mod reads it (deps.ts cacheSOf): an integer from 120 to 3600, else none.
sub _cache_s {
    return undef unless util::test_mode();    # a test switch: honoured on a test stage only (lib/testgate.pm)
    my $v = $ENV{STORE_TEST_IDLE_CACHE_S} // '';
    $v =~ s/\A\s+|\s+\z//g;
    return undef unless $v =~ /\A[0-9]{1,6}\z/;
    return $v >= 120 && $v <= 3600 ? $v + 0 : undef;
}
sub _thousands { my ($n) = @_; 1 while $n =~ s/\A(\d+)(\d{3})/$1,$2/; return $n }
# Claude Code's own idle compaction as the user settings file and the helper's environment say:
# (native, the file says "idleCompaction": false).
sub _user_native {
    my $file = settings::config_dir() . '/settings.json';
    my ($native, $vetoed) = ('on', 0);
    if (-e util::to_bytes($file)) {
        my $raw = util::read_file($file);
        my $j = defined $raw ? eval { jsonc::decode($raw) } : undef;
        if (ref $j ne 'HASH') { $native = 'unknown' }
        else {
            $vetoed = _json_false($j->{idleCompaction});
            if (_json_false($j->{autoCompactEnabled})) { $native = 'compaction-off' }
            elsif ($vetoed) { $native = 'vetoed' }
        }
    }
    $native = 'compaction-off' if _env_true($ENV{DISABLE_COMPACT}) || _env_true($ENV{DISABLE_AUTO_COMPACT});
    return ($native, $vetoed);
}
# Terms: native idle compaction is Claude Code's own, plugin idle
# compaction the plugin's, and the idle handoff turn the turn that writes a handoff without
# compacting, from idle_handoff_min_tokens up to the idle-compaction minimum. The line prints
# each path's token band from the effective values (the minimum as the mod read it, else as
# native reads the environment; idle_handoff_min_tokens clamped as config.ts clamps it).
my $NATIVE_ON = "native idle compaction (Claude Code; your settings allow it, Claude Code decides per account whether it runs)";
my $NATIVE_UNKNOWN = 'native idle compaction (Claude Code; unknown: the settings could not be read)';
my $NATIVE_OFF = 'native idle compaction is off ("idleCompaction": false)';
my $FAILED = "it failed twice in this session; it is back once the plugin reloads";
my $TURN = 'idle handoff turn';
# The line for one policy (native, plugin_turn, plugin_compact), with the
# bands: $m the idle-compaction minimum, $h idle_handoff_min_tokens.
sub idle_line {
    my ($native, $pt, $pc, $min, $headless, $compact_opt, $hmin) = @_;
    $min //= _compact_min();
    $hmin //= 200000;
    my ($m, $h) = (_thousands($min), _thousands($hmin));
    my $p = 'idle compaction: ';
    # The turn's band under a compaction from the minimum up; none when the turn's minimum is not below it.
    my $under = sub {
        my ($at) = @_;
        return " · $h–$m → $TURN$at · below → nothing" if $hmin < $min;
        return " · below $m → nothing (no $TURN: idle_handoff_min_tokens $h is not below the minimum)";
    };
    # The turn alone (the plugin does not compact): from idle_handoff_min_tokens up.
    my $alone = sub { my ($at, $why) = @_; return "$h+ → $TURN$at" . ($why // '') . ' · below → nothing' };
    if ($native eq 'vetoed') {
        if ($pc eq 'on') {
            my $c = "$p$NATIVE_OFF · $m+ → plugin idle compaction about 54 min after the last request";
            return $c . ($pt eq 'on' ? $under->(' at 49 min') : " · below → nothing (no $TURN: idle_handoff_turn: false)");
        }
        return "$p$NATIVE_OFF · plugin idle compaction: none for now ($FAILED)"
               . ($pt eq 'on' ? ' · ' . $alone->(' at 49 min') : $headless ? " · no $TURN (headless session)"
                  : " · no $TURN (idle_handoff_turn: false)") if $pc eq 'failed';
        return "$p$NATIVE_OFF · plugin idle compaction: none for now (its /compact waited in the queue and did not start in time; "
               . "it is back once the plugin reloads) · no $TURN (headless session)" if $pc eq 'queued';
        return "$p$NATIVE_OFF · plugin idle compaction does not run in a headless session yet · no $TURN (headless session)"
            if $headless;
        my $c = "$p$NATIVE_OFF · plugin idle compaction is off (idle_compact: false)";
        return $c . ($pt eq 'on' ? ' · ' . $alone->(' at 49 min') : " · no $TURN (idle_handoff_turn: false)");
    }
    if ($native eq 'compaction-off') {
        return $p . 'none (automatic compaction is off: "autoCompactEnabled": false or DISABLE_AUTO_COMPACT)'
               . ($pt eq 'on' ? ' · ' . $alone->(' at 49 min') : $headless ? " · no $TURN (headless session)"
                  : " · no $TURN (idle_handoff_turn: false)");
    }
    my $who = $native eq 'unknown' ? $NATIVE_UNKNOWN : $NATIVE_ON;
    my $at = 'idle at 55.5 min';
    return "$p$at: $m+ → $who, else plugin idle compaction" . ($pt eq 'check' ? $under->('')
           : " · below → nothing (no $TURN: idle_handoff_turn: false)") if $pc eq 'check';
    # The plugin does not compact: native's band first (the minimum is native's, not the turn's),
    # then the turn, which runs at any size from idle_handoff_min_tokens when native did not run.
    if ($pt eq 'check') {
        # a row of a build before lane B: the compaction while agents run only
        my $why = $pc eq 'agents' ? ' (plugin idle compaction only while agents run)'
                : $pc eq 'failed' ? " (plugin idle compaction: none for now; $FAILED)"
                : ' (plugin idle compaction is off: idle_compact: false)';
        # "below" names its value: the turn's minimum under the band, else the idle-compaction minimum.
        return "$p$at: $m+ → $who, else $TURN" . ($hmin > $min ? " from $h up" : '') . $why
               . ($hmin < $min ? " · $h–$m → $TURN · below $h" : " · below $m") . ' → nothing';
    }
    my $why = $headless ? 'headless session'
            : $pc eq 'failed' ? "idle_handoff_turn: false; plugin idle compaction: $FAILED"
            : $compact_opt eq 'off' ? 'idle_handoff_turn and idle_compact: false' : 'idle_handoff_turn: false';
    return "${p}idle at about 54 min: $m+ → $who · below → nothing; the plugin does not check: no plugin idle compaction, no $TURN ($why)";
}
sub idle_lines {
    my ($headless, $mod) = @_;
    my $r = rc::settings();
    my $turn_opt = lc($r->{values}{idle_handoff_turn} // 'auto');
    my $compact_opt = lc($r->{values}{idle_compact} // 'auto');
    my ($user_native, $user_vetoed) = _user_native();
    my $row = ref $mod eq 'ARRAY' ? _last($mod, 'idle_mode') : undef;
    # A row without plugin_compact was written before the plugin's own idle compaction.
    undef $row unless ref $row eq 'HASH' && defined $row->{plugin_compact} && defined $row->{native} && defined $row->{plugin_turn};
    my ($native, $pt, $pc, $min, $cache);
    if ($row) {
        ($native, $pt, $pc, $min, $cache) = @$row{qw(native plugin_turn plugin_compact compact_min cache_s)};
    } else {
        # As the mod's policy reads it (idle.ts policy, idleSwitches): a headless load has neither path.
        $native = $user_native;
        my $turn_on = $turn_opt eq 'auto' && !$headless;
        my $compact_on = $compact_opt eq 'auto' && !$headless;
        my $live = $native eq 'on' || $native eq 'unknown';
        $pt = $live ? ($turn_on ? 'check' : 'off') : ($turn_on ? 'on' : 'off');
        $pc = $native eq 'compaction-off' ? 'off' : $compact_on ? ($live ? 'check' : 'on') : 'off';
        ($min, $cache) = (_compact_min(), _cache_s());
    }
    $min = undef unless defined $min && !ref $min && $min =~ /\A[0-9]{1,15}\z/;
    my ($hmin) = eval { settings::num_clamped('idle_handoff_min_tokens', $r) };
    my $line = idle_line($native, $pt, $pc, $min, $headless, $compact_opt, $hmin);
    $line .= ' (from your user settings; the session decides at its next turn end)' unless $row;
    my @out = ($line);
    if ($native eq 'on' || $native eq 'unknown') {
        my $brand = ctx::brand();
        push @out, "note: native idle compaction also runs in sessions where $brand is not enabled. To keep idle "
                   . "compaction to $brand sessions, set \"idleCompaction\": false in "
                   . util::abbrev(settings::config_dir() . '/settings.json') . "; plugin idle compaction then takes its place.";
    }
    push @out, 'note: your user settings say "idleCompaction": false, but a project, local, --settings or managed value turns '
               . "native idle compaction back on in this session." if $row && $native eq 'on' && $user_vetoed;
    push @out, "idle timers: test scale, cache $cache s (STORE_TEST_IDLE_CACHE_S)" if defined $cache && !ref $cache && $cache =~ /\A[0-9]{1,6}\z/;
    return @out;
}

# Keep-warm (the mod's keepwarm.ts): on or off by keep_warm_hours (0 = off), and,
# with a session id, this session's current idle gap from its last keep_warm_start, keep_warm_ping
# and keep_warm_stop rows: warming with the pings that kept the cache warm so far, or not warming
# (with the last warmed gap's pings and its stop reason), or (0.1.11) keep-warm off with the reason
# it refused the last gap before its first ping: a stop row with `refused` true and no start row (an
# older plugin wrote one only for `no-idle-path`, with no `refused` field). That is this gap only
# while the session's last main request (its transcript, which the cache state keeps) is not after
# the row, as the cache output reads it; after one (a later turn, this skill's own included), or
# with none known, it is the last gap. A headless session never warms.
sub keep_warm_lines {
    my ($headless, $sid, $mod) = @_;
    my ($h) = eval { settings::num_clamped('keep_warm_hours') };
    $h = 6 unless defined $h;
    return ('keep-warm: off (keep_warm_hours: 0)') unless $h > 0;
    my $on = "keep-warm: on (up to $h h of an idle gap, only while this session's own background jobs run, on the one-hour cache)";
    return ("$on; not in a headless session") if $headless;
    return ($on) unless defined $sid && ref $mod eq 'ARRAY';
    my ($pings, $state, $why, $at) = (0, 'none', undef, undef);
    my $ts = sub { my ($r) = @_; return util::parse_iso(ref $r->{ts} ? '' : $r->{ts} // '') };
    for my $r (@$mod) {
        my $ev = $r->{ev} // '';
        if ($ev eq 'keep_warm_start') { ($pings, $state, $why) = (0, 'warming', undef) }
        elsif ($ev eq 'keep_warm_ping') { $pings++ if $state eq 'warming' && ($r->{result} // '') eq 'warm' }
        # A gap keep-warm refused: its one stop row, with no start row before it.
        elsif ($ev eq 'keep_warm_stop' && $r->{refused} && !ref $r->{why}) { ($pings, $state, $why, $at) = (0, 'refused', $r->{why}, $ts->($r)) }
        elsif ($ev eq 'keep_warm_stop' && $state eq 'warming') { ($state, $why) = ('stopped', $r->{why}) }
        elsif ($ev eq 'keep_warm_stop' && ($r->{why} // '') eq 'no-idle-path') { ($pings, $state, $why, $at) = (0, 'refused', 'no-idle-path', $ts->($r)) }
    }
    my $n = $pings == 1 ? '1 ping' : "$pings pings";
    return ("$on · this gap: warming, $n so far") if $state eq 'warming';
    $why = 'other' unless defined $why && !ref $why && $why =~ /\A[a-z0-9-]{1,24}\z/;
    if ($state eq 'refused') {
        my $off = "keep-warm off ($why)" . ($why eq 'no-idle-path' ? ': no plugin idle compaction or idle handoff turn to take it over' : '');
        # The session's last main request, from the transcript the cache state keeps.
        my $st = eval { cachestate::read_state($sid) };
        my $main = $st && !ref $st->{transcript} ? eval { cachestate::last_main($st->{transcript}) } : undef;
        my $this = defined $at && $main && defined $main->{at} && $main->{at} <= $at;
        return ("$on · this gap: $off") if $this;
        return ("$on · this gap: not warming (the last gap: $off)");
    }
    return ("$on · this gap: not warming (the last warmed gap: $n, stopped: $why)") if $state eq 'stopped';
    return ("$on · this gap: not warming");
}

# 0.1.8: the session's last usage reading, from the shared usage record
# (lib/usagerec.pm, dated as the plugin's decisions date it: a status line's entry never newer
# than its session's plugin entry): per window kind its share, where it came from (the plugin or
# the status line's --note-usage; the plugin's on a tie), how old it is and when its window resets
# (a reading counts until then, however old; one past its reset, or one with no reset time older
# than 10 minutes, is marked not counted); then the other sessions' readings on this machine that
# count, as the plugin's near-limit rule reads them (limits.ts windowsOf): per window kind and
# reset (within a minute) the latest, with no reset time each session's newest, at most
# $USAGE_PEERS_SHOWN of them. The latest is the one read last; one dated more than a minute ahead
# of the clock is of unknown time (shown so) and the latest only with a larger share (limits.ts
# latestOf). An own reading whose window's latest is another session's says so, with that share:
# the plugin's rule goes by it. Read only; one line.
our $USAGE_PEERS_SHOWN = 6;
sub usage_lines {
    my ($sid) = @_;
    my $s8 = usagerec::sid8($sid);
    my $all = eval { usagerec::dated(usagerec::read_all()) } || [];
    my $now = util::now();
    my $counts = sub { my ($e) = @_; return defined $e->{resets_at} ? $e->{resets_at} > $now : abs($now - $e->{at}) <= 600 };
    my (%mine, @peer);
    for my $e (@$all) {
        if (defined $s8 && $e->{sid8} eq $s8) {
            my $o = $mine{ $e->{kind} };
            $mine{ $e->{kind} } = $e if !$o || $e->{at} > $o->{at} || ($e->{at} == $o->{at} && $e->{src} eq 'plugin');
        }
        elsif ($counts->($e)) { push @peer, $e }
    }
    # a reading's time as the near-limit rule reads it: more than a minute ahead of the clock is
    # not known (undef), up to a minute ahead is now
    my $t = sub { my ($e) = @_; return $e->{at} - $now > $usagerec::SAME_RESET_S ? undef : $e->{at} < $now ? $e->{at} : $now };
    # the latest of one window's readings (limits.ts latestOf; usagerec::_latest, the record's own
    # rule): the dated one read last (the larger share on the same time), unless one of unknown time
    # has a larger share
    my $latest = sub { return usagerec::_latest($now, @_) };
    # the windows of some readings: grouped by kind and reset (a group's resets within a minute of
    # its earliest), or by kind and session without one; each group's readings
    my $windows = sub {
        my @g;
        for my $e (sort { $a->{kind} cmp $b->{kind} || ($a->{resets_at} // 0) <=> ($b->{resets_at} // 0) || $a->{sid8} cmp $b->{sid8} } @_) {
            my $w;
            if (defined $e->{resets_at}) {
                $w = $g[-1] if @g && $g[-1][1][0]{kind} eq $e->{kind} && defined $g[-1][0] && $e->{resets_at} - $g[-1][0] <= 60;
            } else {
                ($w) = grep { !defined $_->[0] && $_->[1][0]{kind} eq $e->{kind} && $_->[1][0]{sid8} eq $e->{sid8} } @g;
            }
            if ($w) { push @{ $w->[1] }, $e } else { push @g, [$e->{resets_at}, [$e]] }
        }
        return map { $_->[1] } @g;
    };
    # the other sessions' windows, a no-reset entry left out where that session has a counted
    # entry of the kind with a reset (one reading); each one's latest
    my %timed = map { ("$_->{sid8}\0$_->{kind}" => 1) } grep { defined $_->{resets_at} } @peer;
    @peer = grep { defined $_->{resets_at} || !$timed{"$_->{sid8}\0$_->{kind}"} } @peer;
    my @win = map { $latest->(@$_) } $windows->(@peer);
    # an own counted reading with a reset: its window's latest beside the other sessions' readings
    # (the own one first, so on a full tie it stays the latest, as in the plugin)
    my %over;
    for my $g ($windows->(@peer, grep { defined $_->{resets_at} && $counts->($_) } values %mine)) {
        my ($own) = grep { defined $s8 && $_->{sid8} eq $s8 } @$g;
        my $l = $own && $latest->($own, grep { $_ != $own } @$g);
        $over{ $own->{kind} } = $l if $l && $l != $own;
    }
    my $ago = sub { my $x = $_[0] < 0 ? 0 : int($_[0]); return $x < 60 ? "${x}s" : $x < 3600 ? int($x / 60) . 'm' : $x < 172800 ? int($x / 3600) . 'h' : int($x / 86400) . 'd' };
    my $when = sub { my ($e) = @_; return defined $t->($e) ? $ago->($now - $e->{at}) . ' ago' : 'time unknown' };
    my $reset = sub {
        my ($e) = @_;
        return $counts->($e) ? 'no reset time' : 'no reset time: not counted after 10 min' unless defined $e->{resets_at};
        return 'reset passed: not counted' unless $e->{resets_at} > $now;
        return 'resets in ' . $ago->($e->{resets_at} - $now);
    };
    my @w = map {
        my $e = $mine{$_};
        my $o = $over{$_};
        sprintf('%s %s%% (%s, %s, %s%s)', $_, int($e->{pct}), $e->{src} eq 'statusline' ? 'status line' : 'plugin', $when->($e), $reset->($e),
                $o ? sprintf("; decided by another session's later %s%%, %s", int($o->{pct}), $when->($o)) : '')
    } sort keys %mine;
    my $l = 'usage: ' . (@w ? join(' · ', @w) : defined $s8 ? 'no reading of this session' : 'unknown (no session id)');
    if (@win) {
        my @p = map { sprintf('%s %s%% (%s, %s)', $_->{kind}, int($_->{pct}), $when->($_), $reset->($_)) } @win[0 .. ($#win < $USAGE_PEERS_SHOWN - 1 ? $#win : $USAGE_PEERS_SHOWN - 1)];
        push @p, '+' . (@win - $USAGE_PEERS_SHOWN) . ' more' if @win > $USAGE_PEERS_SHOWN;
        $l .= '; other sessions on this machine: ' . join(' · ', @p);
    }
    return ($l);
}

# The six keys (resume_proceed, handoff_reuse_window_min, ticket_pattern, secret_extra_rules,
# evidence_total_max_mb, watch_quota_mb) as values the user can check, never the ticket pattern
# or a secret rule's text.
sub settings_keys_line {
    my $r = rc::settings();
    my $v = $r->{values} || {};
    my $rp = ($v->{resume_proceed} // '') eq 'confirm' ? 'false' : 'true';
    my $tr = eval { settings::ticket_re($r) } || {};
    my $tk = $tr->{invalid} ? 'invalid (default used)' : $tr->{custom} ? 'custom' : 'default';
    my $sx = eval { settings::secret_extra($r) } || {};
    my $nx = scalar(@{ $sx->{rules} || [] }) + scalar(@{ $sx->{names} || [] });
    my @n = map { my ($x) = eval { settings::num_clamped($_, $r) }; defined $x ? $x : '?' }
            qw(handoff_reuse_window_min evidence_total_max_mb watch_quota_mb);
    return (sprintf('settings: resume_proceed %s (%s) · handoff_reuse_window_min %s · ticket_pattern %s · secret_extra_rules %d · evidence_total_max_mb %s · watch_quota_mb %s',
                    $rp, $r->{source}{resume_proceed} // 'default', $n[0], $tk, $nx, $n[1], $n[2]));
}

# 0.1.2 visible defaults (spec Behaviour 1-2): every effective value, store-wide (also without
# a session id). A key whose value is not its default gets one line with its source and default
# (a value equal to its default counts as at its default wherever it comes from); the keys at
# their defaults share one or two `at default:` lines. Then a warning per saved "" and for an ambiguous options key.
our $AT_DEFAULT_PER_LINE = 22;
sub values_lines {
    my $rows = eval { settings::effective_rows(rc::settings()) } || [];
    return () unless @$rows;
    my @set = grep { !$_->{at_default} } @$rows;
    my @def = grep { $_->{at_default} } @$rows;
    my @l = (sprintf('settings values: %d not at default, %d at default', scalar @set, scalar @def));
    push @l, "  $_->{key} " . settings::row_text($_) for @set;
    my $per = @def > $AT_DEFAULT_PER_LINE ? int((@def + 1) / 2) : scalar @def;
    while (my @part = splice(@def, 0, $per || 1)) { push @l, '  at default: ' . join(' · ', map { "$_->{key}=$_->{value}" } @part) }
    push @l, settings::value_warnings($rows, ctx::store_cmd());
    return @l;
}

# Rename order: options saved in the settings file under the
# plugin's former name are not read. One line per such key, with its option count and the key
# to move them to (the key this plugin reads now, else `<name>@…`); read-only, never a value.
sub former_name_lines {
    my $r = rc::settings();
    my $now = defined $r->{config_key} && $r->{config_key} ne 'ambiguous' ? $r->{config_key} : ctx::brand() . '@…';
    return map {
        my ($k, $n) = @$_;
        sprintf('warning: %d plugin %s saved under the old name "%s" %s not read; move %s to "%s" in /config',
                $n, ($n == 1 ? ('option', util::text($k), 'is', 'it') : ('options', util::text($k), 'are', 'them')), util::text($now));
    } eval { settings::former_name_keys() };
}

# ---------------------------------------------------------------- kept stashes
# Stashes kept after a real copy mismatch (pending/*.mismatch.md, redacted, never deleted by
# the plugin), in every session folder: the count and the paths (at most 10 shown).
our $KEPT_SHOW = 10;
sub kept_lines {
    my $w = rc::watch() // return ();
    my @kept;
    for my $s (util::list_dir($w)) {
        next if $s =~ /\A\./ || !-d "$w/$s/pending";
        push @kept, map { "$w/$s/pending/$_" } grep { /\.(?:post|mod)\.mismatch\.md\z/ } util::list_dir("$w/$s/pending");
    }
    return () unless @kept;
    @kept = sort @kept;
    my @l = ('kept mismatch stashes: ' . scalar(@kept) . ' (redacted; the plugin never deletes them)');
    push @l, map { '  ' . util::abbrev($_) } @kept[0 .. ($#kept < $KEPT_SHOW - 1 ? $#kept : $KEPT_SHOW - 1)];
    push @l, '  (+' . (@kept - $KEPT_SHOW) . ' more)' if @kept > $KEPT_SHOW;
    return @l;
}

exit(args::main(\&run, @ARGV));
