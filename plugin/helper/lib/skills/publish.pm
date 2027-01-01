package skills::publish;
# lib/skills/publish.pm: `publish --stage DIR --slug S --status …`. Lint and secret scan, then
# in this order:
# file the stage into evidence/<stem>/ (recipes gain sha256 and
# origin_session_id), MANIFEST.tsv, the handoff by exclusive create, read
# back, pin under lock, one receipt and one handoff_publish row.
# The lint also sees the own chain's file when the carry base is
# foreign and, in repo mode, the export text (private-path); the
# frontmatter keys and their order are the spec's frontmatter_keys_handoff (with
# previous_kind and own_previous_handoff); a stage bound to a plugin handoff turn
# publishes once (`<ht>.published` before the handoff file, else REFUSED: handoff-exists
# <path>; a claim whose file was never placed is filled by a retry of the same
# stage); shell recipes of a recorded job carry `job:` and the recorded
# command; in repo mode the handoff is then exported
# (skills/export.pm) and one receipt line says what happened to the export.
# The lint checks `## Approvals` (skills/approvals.pm) against the own
# chain's file and this session's transcript; the ids that passed go to frontmatter
# `approvals_checked`, and the row gains `approvals {lines, checked, unchecked}` and
# `approval_classes` (counts and class ids only).
# 0.1.2: in a stage bound to a plugin handoff turn every own approval is context only
# (skills/approvals.pm): no approvals_checked and no line-hash record, so nothing carries; the
# frontmatter says `requested_by: plugin`. 0.1.16: except the standing approvals publish puts back
# from the own chain's previous file (skills::approvals::restore_standing), checked and hashed.
# 0.1.3: an own approval line of `## Approvals` failing approval-quote or
# approval-plugin-turn moves to `## Open questions` as a re-ask instead of refusing (one ADVISORY
# line each; skills::approvals::move_lines); a written row gains `approvals_moved` (a count).
# 0.1.5 (stable ledger): the lint compares the draft's ledger with the own chain's previous
# file (an id reused for another item blocks; a changed line is advisory) and names the ledger
# lines the draft dropped without a Superseded line; publish copies those back, unchanged, into
# their sections of the written file (skills::core::ledger_merge), and the row gains
# `ledger {carried, changed, reused}` (counts).
# 0.1.5: the mechanical lints (an id range, a missing Next steps item 1) are fixed instead of
# refusing (skills::lint::fix; one ADVISORY line each); a written row gains `lint_fixed` (a count).
use strict;
use warnings;
use utf8;
use File::Basename ();
use Fcntl qw(O_WRONLY O_CREAT O_EXCL);
use skills::util;
use skills::cli;
use skills::core;
use skills::ctx;
use skills::stage;
use skills::store;
use skills::spec;
use skills::lint;
use skills::gitfacts;
use skills::export;
use skills::approvals;

my %STATUS = map { $_ => 1 } qw(in-progress blocked completed);
my $LANE_RE = qr/\A(?:lane|auto):[A-Za-z0-9._\/-]+\z/;
# Frontmatter keys and their order: the spec's frontmatter_keys_handoff; empty
# values are omitted. The list is read at publish time (fail closed: spec-missing).

sub run {
    my ($argv) = @_;
    my $o = skills::cli::opts($argv, 'stage=s', 'slug=s', 'status=s', 'ledger-full');
    die skills::cli::usage('unexpected argument ' . $argv->[0]) if @$argv;
    die skills::cli::usage('--status in-progress|blocked|completed') unless defined $o->{status} && $STATUS{ $o->{status} };
    die skills::cli::usage('--slug must be kebab-case') unless defined $o->{slug} && $o->{slug} =~ /\A[a-z0-9]+(?:-[a-z0-9]+)*\z/;
    my ($dir, $s, $ctx) = skills::stage::open_stage($o->{stage});
    my $row = { kind => 'handoff', writer => 'handoff', bytes => 0, lint_rules => [], size_band => undef };
    # Counters: every publish call on this stage counts, a refused one too, and
    # each row names the built template the skill read.
    $row->{attempt} = _attempt($dir);
    $row->{template_rev} = _template_rev();
    $row->{acuity_floor} = (defined $s->{acuity_floor} && $s->{acuity_floor} =~ /\A[a-z]+\z/) ? $s->{acuity_floor} : '-';

    if (-e "$dir/published") {
        _refuse($ctx, $row, 'already-published');
    }
    my $rr = skills::core::roots_check($ctx->{settings});
    _refuse($ctx, $row, $rr) if $rr;
    my $body = skills::util::read_text("$dir/body.md");
    _refuse($ctx, $row, 'no-draft') unless defined $body && $body =~ /\S/;
    _refuse($ctx, $row, 'spec-missing') unless skills::spec::available();
    my $need = eval { skills::spec::need(qw(frontmatter_keys_handoff frontmatter_keys_export time_re lint_ids carry.tag_re private_path_classes)); 1 };
    _refuse($ctx, $row, ($@ =~ s/\s+\z//r)) unless $need;
    my $ht = (defined $s->{handoff_ht} && skills::core::ht_valid($s->{handoff_ht})) ? $s->{handoff_ht} : undef;
    # A publish inside a plugin handoff turn names its ht on every handoff_publish row,
    # so the watcher's A-18 matches the row to the turn exactly, not by time.
    $row->{ht} = $ht if $ht;
    my $sid_dir = skills::core::sid_dir();
    # A claim whose file was never placed (the earlier publish of this stage died
    # between the claim and the link) is fulfilled by this retry, at the claimed path only;
    # see _claimed_free. Any other claim refuses.
    my $claimed;
    if ($ht && defined $sid_dir) {
        my $done = skills::core::ht_record($sid_dir, $ht) && skills::core::ht_published_of($sid_dir, $ht);
        if ($done) {
            _refuse($ctx, $row, "handoff-exists $done") unless _claimed_free($done, $s);
            $claimed = $done;
        }
    }

    my %recipes;
    for my $f (skills::util::list_dir("$dir/restart")) {
        next unless $f =~ /\.md\z/ && -f "$dir/restart/$f";
        $recipes{$f} = skills::util::read_text("$dir/restart/$f") // '';
    }
    my %extra;
    for my $f ('ledger.md', 'inflight.md') {
        $extra{$f} = skills::util::read_text("$dir/$f") if -f "$dir/$f";
    }
    my ($prev_text, $own_text);
    if ($s->{previous_handoff} && -f $s->{previous_handoff}) {
        my $pd = skills::store::read_doc($s->{previous_handoff});
        $prev_text = $pd->{body} if $pd;
    }
    if (($s->{previous_kind} // '') eq 'foreign' && $s->{own_previous_handoff} && -f $s->{own_previous_handoff}) {
        my $od = skills::store::read_doc($s->{own_previous_handoff});
        $own_text = $od->{body} if $od;
    }
    # The handoff-root mode of this worktree, decided again for this call; in repo mode the lint
    # sees the text the export would hold.
    my $m = skills::core::mode($s->{cwd} // $s->{worktree} // $s->{bucket});
    my $repo = $m->{mode} eq 'repo' && defined $m->{root_path};
    my $xplan = $repo ? skills::export::plan($m, "$s->{bucket}/$s->{stem}.md") : undef;
    my $jobs = _jobs($s);
    my $ev = skills::stage::evidence_rows($dir);
    # The own chain's file (its approvals_checked ids carry) and this session's transcript.
    my $pk = $s->{previous_kind} // '';
    my $own_path = ($pk eq 'own' || $pk eq 'chain') ? $s->{previous_handoff} : $pk eq 'foreign' ? $s->{own_previous_handoff} : undef;
    # 0.1.29: a handoff this session saved after begin is the newest own one, so it decides, not begin's.
    my $newer = _newer_own($ctx, $s, $own_path);
    $own_path = $newer->{path} if $newer;
    # Only a file that is own by spec §4 lends its checked ids (not a fork's
    # or bg-copy's base; not an export, an imported copy or a file
    # outside the store).
    my @achain = grep { defined } skills::approvals::chain_doc($own_path, $ctx, $s->{session_id});
    # An approval that a handoff of the own chain (this folder's, and the files before begin's) holds as
    # used or denied or ends is spent: no draft makes it usable again. The user's words also count from
    # the session's last handoff elsewhere.
    my $pin = skills::ctx::pin_read($ctx, $s->{session_id}) || {};
    my @line = map { skills::ctx::sid8($_) } $s->{session_id}, map { $_->{sid} } @{ skills::ctx::chain($ctx, $s->{session_id}) };
    my $spent = skills::approvals::spent([ $own_path, map { my $b = $_; map { my $f = $_; $f =~ /\.md\z/ && (grep { index($f, "_${_}_") > 0 } @line) ? "$b/$f" : () } skills::util::list_dir($b) } @{ skills::store::twin_buckets($ctx, $s->{bucket}) } ],
        [ ref $pin->{last_handoff} eq 'HASH' ? $pin->{last_handoff}{path} : undef ]);
    my $transcript = skills::approvals::transcript_path($ctx, $s->{session_id}, $s->{cwd}, $s->{worktree});
    # 0.1.5: the ledger's base is the own chain's previous file: the carry base when it is
    # own or chain, own_previous_handoff when the base is foreign (foreign lines are renumbered and
    # capped by the template, so they are never copied by code).
    my $ledger_base = ($pk eq 'own' || $pk eq 'chain') ? $prev_text : $pk eq 'foreign' ? $own_text : undef;
    # 0.1.29: the draft holds only the ledger's changes, so publishing without that file would drop
    # every unchanged line. It is read as begin saw it (the stage's copy), or, when this session has
    # saved another handoff since, from that newer one, which holds the older lines too.
    my $lb = _ledger_base($dir, $s, $ledger_base, $newer);
    if (defined $lb->{why}) {
        _refuse($ctx, $row, "ledger-base $lb->{why}; write every ledger line you still have into body.md, then publish with --ledger-full")
            unless $o->{'ledger-full'};
        $row->{ledger_full} = \1;
    }
    $ledger_base = $lb->{text};
    my $from = { file => File::Basename::basename($lb->{file} // $own_path // 'the previous handoff'), at => $lb->{at} };
    # A withheld line of the base stands in an older file of this folder: the reuse check compares with it.
    my %old;
    my $known = ledgermerge::unfold($ledger_base, sub {
        my ($f, $n) = @_;
        my ($p) = grep { -f $_ } map { "$_/$f" } (defined $own_path ? File::Basename::dirname($own_path) : ()), @{ skills::store::twin_buckets($ctx, $s->{bucket}) };
        $old{$f} //= [ split /\n/, defined $p ? skills::util::read_text($p) // '' : '' ];
        return $old{$f}[ $n - 1 ];
    });
    # The saved copy begin recorded; one that is gone or changed only means that nothing is named.
    my $ledger_copy;
    if (ref $s->{ledger_copy} eq 'HASH' && defined $s->{ledger_copy}{path} && -f $s->{ledger_copy}{path}
        && (skills::util::sha256_file($s->{ledger_copy}{path}) // '') eq ($s->{ledger_copy}{sha256} // '')) {
        my $cd = skills::store::read_doc($s->{ledger_copy}{path});
        $ledger_copy = $cd->{body} if $cd;
    }
    my $times = skills::stage::printed_times($dir, $s);
    my $floor = [ skills::approvals::quote_floor($ctx, $s->{session_id}) ];
    my $lint = sub {
        my ($text, $carried_as) = @_;
        my $r = eval { skills::lint::lint({
            body => $text, recipes => \%recipes, extra => \%extra, previous => $prev_text,
            previous_kind => $s->{previous_kind}, own_previous => $own_text,
            repo_mode => ($repo ? 1 : 0), export_text => ($repo ? skills::export::body($text, $m, $xplan) : undef),
            jobs => $jobs, times => $times, evidence => $ev, bucket => $s->{bucket},
            brand => $ctx->{brand}, acuity_floor => ($row->{acuity_floor} eq '-' ? undef : $row->{acuity_floor}),
            queue_mode => $s->{queue_mode}, approval_chain => \@achain, approval_spent => $spent, transcript => $transcript, session_id => $s->{session_id},
            quote_floor => $floor, carried_as => $carried_as,
            approval_context_only => (defined $ht ? 1 : 0), ledger_base => $ledger_base, ledger_known => $known, ledger_from => $from,
            ledger_newer => $lb->{newer}, ledger_expected => $lb->{expected}, ledger_copy => $ledger_copy,
            ledger_copy_path => (defined $ledger_copy ? $s->{ledger_copy}{path} : undef),
            export_fn => ($repo ? sub { skills::export::body($_[0], $m, $xplan) } : undef),
        }) };
        if (!$r) { my $e = $@; _refuse($ctx, $row, $e =~ s/\s+\z//r) if $e =~ /\Aspec-missing /; die $e }
        return $r;
    };
    my $res = $lint->($body);
    # 0.1.5: the mechanical blocking lints are fixed here instead of refusing
    # (skills::lint::fix: an id range written as its ids, Step 1 added as Next steps item 1 when
    # that item is missing); one ADVISORY line per fix says what changed, at the draft's line.
    # The fixed text is linted again (a rewritten line that was carried, from the own chain or a
    # foreign base, stays carried; an approval line is never rewritten) and goes on as the draft
    # would; a refused publish keeps body.md as written.
    my $fx = skills::lint::fix($body, $res->{blocking});
    my %cas = %{ $fx->{was} };
    if (@{ $fx->{fixes} }) {
        $body = $fx->{body};
        $res = $lint->($body, \%cas);
    }
    my $fmap = $fx->{map};
    # 0.1.3: an own approval line of `## Approvals` that fails approval-quote or
    # approval-plugin-turn no longer refuses: it moves to `## Open questions` as a re-ask
    # (skills::approvals::move_lines) and one ADVISORY line per moved approval says so, with the
    # draft's line number and the rule in plain words. When nothing else blocks, the moved text is
    # linted again and published (its approvals, checks and hashes are the moved text's); when
    # something else blocks, publish refuses as before and the ADVISORY lines say what publish will
    # move once the rest passes.
    # Q numbers go on above the chain's (spec §4): the base, the own file and the stage's ledger.
    # The reason a quote failed (copy, claim, pasted) comes from the lint.
    # A carried line whose only change is that rewrite stays carried for the re-lint (its old stamps
    # stay exempt).
    my ($mbody, $moved, $keep, $was, $lmap) = skills::approvals::move_lines($body, $res->{blocking}, ($res->{approvals} || {})->{why},
                                                                            $prev_text, $own_text, $ledger_base, $extra{'ledger.md'});
    my %rules;
    my $map = $fmap;
    if (@$moved) {
        $rules{ $_->{rule} } = 1 for @$moved;
        if (!@$keep) {
            $body = $mbody;
            # A line move_lines rewrote reads through to its draft text (0.1.5: through a fix too).
            $res = $lint->($body, { %cas, map { ($_ => $cas{ $was->{$_} } // $was->{$_}) } keys %$was });
            # One numbering per output (0.1.4): the moved-line ADVISORY lines and the skill's
            # "edit those body lines" read the draft (body.md), while the moved text exists only in
            # memory (and the written file adds a header), so every line number the re-lint names,
            # blocking or advisory, is printed as the draft's line (an inserted re-ask item: its
            # moved approval's line; integration review: secret-warn printed lines=13,35 for draft
            # lines 19,34).
            $map = { map { ($_ => $fmap->{ $lmap->{$_} } // $lmap->{$_}) } keys %$lmap };
            $keep = $res->{blocking};
        }
        # The moved lines' numbers name the fixed text's lines (0.1.5): printed as the draft's.
        for my $m (@$moved) {
            $m->{line} = $fmap->{ $m->{line} } // $m->{line};
            $m->{$_} = [ map { $fmap->{$_} // $_ } @{ $m->{$_} } ] for grep { ref $m->{$_} eq 'ARRAY' } qw(refs see see_both);
        }
    }
    $res = { %$res, advisory => _draft_lines($res->{advisory}, $map) };
    $keep = _draft_lines($keep, $map);
    my @fixed = @{ $fx->{fixes} };
    $rules{ $_->{rule} } = 1 for @fixed;
    # 0.1.16: a plugin handoff turn puts back, byte for byte, each standing approval the own
    # chain's previous file holds as checked and hashed (skills::approvals::restore_standing); the
    # model's Write held only the context-only shape. Only these lines are listed as checked.
    my ($rids, $rorg, $rents, $rwords) = ([], {}, [], {});
    if (defined $ht && !@$keep) {
        (my $rbody, $rids, $rorg, $rents, $rwords) = skills::approvals::restore_standing($body, \@achain, $transcript, $s->{session_id}, $spent);
        $body = $rbody if @$rids;
    }
    # an approval moved to Open questions or put back here is not a dropped one
    my %gone = map { $_ => 1 } @$rids, map { $_->{id} } @$moved;
    $res = { %$res, advisory => [ grep { !($_->[0] eq 'approval-dropped' && $gone{ $_->[1] }) } @{ $res->{advisory} } ] };
    $row->{bytes} = skills::util::blen($body);
    $row->{size_band} = _band($row->{bytes});
    my @b = @$keep;
    my @a = @{ $res->{advisory} };
    $rules{ $_->[0] } = 1 for @b, @a;
    $row->{lint_rules} = [ sort keys %rules ];
    $row->{acuity} = $res->{acuity} // '-';
    # 0.1.5: counts only, on a refused row too.
    my $lg = $res->{ledger} || {};
    my %ln = (carried => scalar(@{ $lg->{carried} || [] }), changed => scalar(@{ $lg->{changed} || [] }), reused => scalar(@{ $lg->{reused} || [] }));
    for my $k (qw(in_copy withheld)) { $ln{$k} = scalar(@{ $lg->{$k} }) if @{ $lg->{$k} || [] } }
    $row->{ledger} = \%ln if grep { $_ } values %ln;
    # counts and outward class ids only, never a quote, action or target.
    my $ap = $res->{approvals} || {};
    # A plugin handoff turn (0.1.2): nothing in this file is listed as checked or hashed, except
    # (0.1.16) the standing approvals put back from the own chain above.
    if (defined $ht) {
        my %cl;
        for my $e (@$rents) { $cl{$_} = 1 for @{ skills::approvals::classes($e)->{outward} } }
        $ap = { %$ap, checked => $rids, origins => $rorg, words => $rwords, classes => [ sort keys %cl ],
                context => ($ap->{context} // 0) - scalar(@$rids) };
    }
    if ($ap->{lines}) {
        $row->{approvals} = { lines => $ap->{lines}, checked => scalar(@{ $ap->{checked} || [] }), unchecked => $ap->{unchecked} // 0 };
        $row->{approvals}{context} = $ap->{context} if $ap->{context};
        $row->{approval_classes} = $ap->{classes} || [];
    }
    # 0.1.29: a usable approval the draft neither holds nor ends is named before anything is written:
    # publish refuses once for it, and the next call saves without it. Not in a plugin handoff turn: an
    # approval written there is context only, so the next session asks with or without the line.
    my $told_f = "$dir/$skills::stage::APPR_TOLD";
    my %was_told = map { $_ => 1 } split /\n/, skills::util::read_text($told_f) // '';
    my @left = defined $ht ? () : grep { !$was_told{$_} } map { $_->[1] } grep { $_->[0] eq 'approval-dropped' && $_->[1] =~ /\AU-[0-9]+\z/ } @a;
    skills::util::append_line($told_f, "$_\n") for @left;
    my $saved = !@b && !@left;   # the lines below are printed for a file that is then written
    # Under the first line of each id in this run, its `  why: … · fix: …` line from
    # the spec's lint_texts (an id without one is a build failure, AT-TX-03; a spec without
    # lint_texts at all, an older one, prints the first lines only).
    my $texts = skills::spec::lint_texts();
    my %told;
    my $why = sub {
        my ($id) = @_;
        return if !%$texts || $told{$id}++;
        my $t = $texts->{$id} or die "lint id $id has no lint_texts entry in the spec\n";
        # a saved stage is never published again, so its fix is one for the report or the next handoff
        my $f = $t->{fix};
        $f = "none for this handoff, it is saved; in the next one: $f" if $saved && $f !~ /\breport\b/ && !($f =~ /\A(?:none needed|nothing to do)\b/ && $f !~ /;\s*else\b/);
        skills::cli::say("  why: $t->{why} · fix: $f");
    };
    for (@b) { skills::cli::say("LINT $_->[0] $_->[1]"); $why->($_->[0]) }
    # A moved line needs no Edit: its why/fix line says so (the rule's own fix asks for a rewrite,
    # and a second publish of a written stage is refused as already-published).
    my $moved_fix = @b ? 'none needed: publish moves the line once the LINT lines are fixed'
                       : 'none needed: the handoff is written with the line moved; list it in the report';
    for (@$moved) {
        # The draft lines whose references now read the new id or Open questions.
        my $refs = $_->{refs} ? sprintf('; line%s %s cite%s %s instead', (@{ $_->{refs} } > 1 ? ('s', join(', ', @{ $_->{refs} }), '') : ('', $_->{refs}[0], 's')), $_->{q}) : '';
        my $see = join '', map { my ($l, $to) = @$_; $l ? sprintf('; line%s %s say%s see %s instead', (@$l > 1 ? ('s', join(', ', @$l), '') : ('', $l->[0], 's')), $to) : '' }
            [ $_->{see}, 'Open questions' ], [ $_->{see_both}, 'Approvals and Open questions' ];
        skills::cli::say("ADVISORY $_->{rule} line $_->{line}: $_->{id} goes to Open questions as $_->{q}, a re-ask; $_->{why}$refs$see");
        next if !%$texts || $told{"moved $_->{rule}"}++;
        my $t = $texts->{ $_->{rule} } or die "lint id $_->{rule} has no lint_texts entry in the spec\n";
        skills::cli::say("  why: $t->{why} · fix: $moved_fix");
    }
    # 0.1.5: one line per fix publish made, the same way (no Edit, no second round).
    my $fixed_fix = @b ? 'none needed: publish makes this change once the LINT lines are fixed'
                       : 'none needed: the handoff is written with this change';
    for (@fixed) {
        skills::cli::say("ADVISORY $_->{rule} line $_->{line}: $_->{text}");
        next if !%$texts || $told{"fixed $_->{rule}"}++;
        my $t = $texts->{ $_->{rule} } or die "lint id $_->{rule} has no lint_texts entry in the spec\n";
        skills::cli::say("  why: $t->{why} · fix: $fixed_fix");
    }
    for (@a) { skills::cli::say("ADVISORY $_->[0] $_->[1]"); $why->($_->[0]) }
    # an old line that may not be written (its text holds a secret or a private path): named with every
    # refusal, so the round that fixes the rest writes it clean too
    # (a line without an id is named by its number in that file)
    my $named = sub {
        my ($x) = @_;
        return $x->{name} =~ /\Aline / ? 'line ' . ($x->{n} + ($from->{at} // 0)) : $x->{name};
    };
    my $unwritten = sub {
        skills::cli::say('LOST ' . $named->($_) . ": its text holds a secret or a private path, so publish may not write it; write it out again without that (" . ledgermerge::place($_->{n}, from => $from) . ')') for @_;
    };
    $unwritten->(@{ $lg->{withheld} || [] }) if @b || @left;
    if (@b) {
        $row->{result} = 'REFUSED:lint';
        $row->{blocking} = scalar @b;
        $ctx->log('handoff_publish', $row);
        die skills::cli::refuse(sprintf('lint (%d blocking); draft kept at %s/body.md', scalar @b, $dir));
    }
    _refuse($ctx, $row, 'ledger-approvals ' . join(', ', @left) . ': not in the draft; write each into ## Approvals of body.md with its present state'
        . ' (not yet used, used <stamp>, or context only when denied), or end it with a Superseded line, then publish again; a second publish saves without them') if @left;
    # Only a written file holds moved lines (a refused draft is kept as written).
    $row->{approvals_moved} = scalar @$moved if @$moved;
    # The ledger lines the draft left out go back into the written text (never into body.md), after
    # every lint pass, so the line numbers printed above are the draft's.
    # 0.1.29: then a second reader checks the result against the base: every line of it stands in the
    # text, or a line printed above names it.
    if (defined $ledger_base) {
        my %w = (bad => $lg->{check}, from => $from);
        my $mg = skills::core::ledger_merge($ledger_base, $body, %w);
        my $final = $mg->{text};
        # test only: one line goes missing, as a fault of the merge would leave it
        if (skills::util::test_mode() && ($ENV{STORE_TEST_PUBLISH_FAIL} // '') =~ /\Alose-(line|mark|words)\z/) {
            my $t = $1 eq 'words' ? qr/ \x{2014} words kept: .*/ : $1 eq 'mark' ? qr/^- Superseded: .*\n/m : @{ $mg->{add} } ? qr/^\Q$mg->{add}[-1]{text}\E\n/m : undef;
            $final =~ s/$t// if $t;
        }
        # 0.1.29: it refuses once, with each line to write again; from then on publish puts them back
        # itself, so no handoff is kept from being saved. An approval is only named: code never puts one
        # back. A line that may not be written refuses once too; then a note stands in its place, and the
        # receipt names it as LOST.
        skills::core::ledger_verify($ledger_base, $final, $mg, %w);
        my @l = @{ $mg->{lost} };
        my @appr = grep { $_->{appr} } @l;
        my @back = grep { !$_->{appr} && !$lg->{check}->($_->{text}) } @l;
        my %h;
        my @held = grep { !$h{"$_->{n} $_->{name}"}++ } @{ $mg->{withheld} }, grep { !$_->{appr} && $lg->{check}->($_->{text}) } @l;
        my $lost_f = "$dir/$skills::stage::LOST_TOLD";
        if ((@l || @held) && !-e $lost_f) {
            for my $x (@back) { skills::cli::say('LOST ' . $named->($x) . ": $_") for split /\n/, $x->{text} }
            skills::cli::say("LOST $_->{name}: an approval; write it with its present state") for @appr;
            $unwritten->(@held);
            my %s;
            my @n = grep { !$s{$_}++ } map { $named->($_) } @back, @appr, @held;
            skills::util::append_line($lost_f, "$_\n") for @n;
            _refuse($ctx, $row, 'ledger-lost ' . join(', ', @n) . "; draft kept at $dir/body.md");
        }
        $final = skills::core::ledger_restore($final, [ grep { !$_->{appr} } @l ], %w) if @l;
        for my $x ([ 'ledger-restored', @back ], [ 'approval-dropped', @appr ], [ 'ledger-withheld', @held ]) {
            my ($rule, @i) = @$x;
            next unless @i;
            if ($rule eq 'ledger-withheld') { skills::cli::say('LOST ' . $named->($_) . ": only a note stands for it; the old text is " . ledgermerge::place($_->{n}, %w)) for @i }
            else { skills::cli::say("ADVISORY $rule " . join(', ', map { $named->($_) } @i)) }
            $why->($rule);
            $row->{lint_rules} = [ sort keys %{ { map { $_ => 1 } @{ $row->{lint_rules} }, $rule } } ];
        }
        if ($final ne $body) {
            $body = $final;
            $row->{bytes} = skills::util::blen($body);
            $row->{size_band} = _band($row->{bytes});
        }
    }
    $row->{lint_fixed} = scalar @fixed if @fixed;

    # ---- file the stage into evidence/<stem>/
    my $now = skills::util::now();
    my $bucket = $s->{bucket};
    # a stage begun before 0.1.2 publishes into its bucket under the new root (open_stage)
    skills::util::mkdir_p($bucket) unless -d $bucket;
    my $edir = "$bucket/evidence/$s->{stem}";
    my @manifest;
    for my $r (@$ev) {
        next if ($r->{status} // '') eq 'missing';
        push @manifest, {
            copy_path => $r->{copy}, origin => $r->{origin}, bytes => $r->{bytes}, sha256 => $r->{sha256},
            mtime => $r->{mtime}, copied_at => $r->{ts}, mode => ($r->{copy} ? '0600' : ''),
            scan => _scan($r), regen_cmd => '',
            meaning => ($r->{meaning} // ($r->{where} eq 'dispose' ? 'disposable' : '')),
        };
    }
    my %by_copy = map { ($_->{copy} // '') => $_ } grep { $_->{copy} } @$ev;
    my @stage_files;
    for my $f (sort keys %recipes) {
        my $t = $recipes{$f};
        my $script_sha = 'none';
        if ($t =~ /^\s*script:\s*(\S+)/m && $1 !~ /\Anone\z/i) {
            my $sp = $1;
            my $abs = $sp =~ m{\A/} ? $sp : "$bucket/$sp";
            $script_sha = $by_copy{$abs} ? $by_copy{$abs}{sha256} : (skills::util::sha256_file($abs) // 'none');
        }
        $t = _job_lines($t, $jobs);
        $t .= "\n" unless $t =~ /\n\z/;
        $t .= "sha256: $script_sha\norigin_session_id: $s->{session_id}\n";
        my ($item) = $f =~ /\A(.+)\.md\z/;
        push @stage_files, [ "restart/$f", $t, "restart recipe $item", "$dir/restart/$f" ];
    }
    for my $f (sort keys %extra) {
        push @stage_files, [ $f, $extra{$f}, ($f eq 'ledger.md' ? 'ledger' : 'in-flight overflow'), "$dir/$f" ];
    }
    if (@stage_files || grep { $_->{copy_path} && index($_->{copy_path}, "$edir/") == 0 } @manifest) {
        skills::util::mkdir_p($edir);
    }
    for my $sf (@stage_files) {
        my ($rel, $content, $meaning, $origin) = @$sf;
        my $dest = "$edir/$rel";
        skills::util::mkdir_p(File::Basename::dirname($dest));
        skills::util::write_excl($dest, $content, 0600) or die "exists: $dest\n";
        my $sha = skills::util::sha256_file($dest);
        push @manifest, { copy_path => $dest, origin => $origin, bytes => skills::util::blen($content), sha256 => $sha,
                          mtime => skills::util::iso_local((stat $dest)[9]), copied_at => skills::util::iso_local($now),
                          mode => '0600', scan => 'full', regen_cmd => '', meaning => $meaning };
    }
    if (@manifest) {
        skills::util::mkdir_p($edir);
        skills::util::write_excl("$edir/more.txt", "", 0600);
        my $m = join("\t", skills::store::manifest_cols()) . "\n" . join('', map { skills::store::manifest_line($_) } @manifest);
        skills::util::write_excl("$edir/MANIFEST.tsv", $m, 0600) or die "exists: $edir/MANIFEST.tsv\n";
    }

    # ---- frontmatter, marker, sentinel; exclusive create; read back
    my $g = skills::gitfacts::facts($s->{cwd} // $s->{worktree} // $bucket);
    my $cp = skills::core::claude_pid();
    my %fm = (
        kind => 'handoff', writer => 'handoff', nonce => $s->{nonce}, date => skills::util::iso_local($now),
        session_id => $s->{session_id}, actor => 'main',
        previous_session_id => $s->{previous_session_id}, lineage_reason => $s->{lineage_reason},
        claude_pid => ($cp ? $cp->{pid} : undef), cc_version => _cc_version($ctx),
        # 0.1.4: the plugin copy that wrote it, as a summary copy names it (spec §8).
        plugin_version => skills::ctx::version(), plugin_root => skills::util::text(skills::ctx::plugin_root()),
        repository => $s->{repo}, bucket => $s->{bucket_rel}, worktree => $g->{worktree} // $s->{worktree},
        branch => $g->{branch} // $s->{branch}, git_commit => $g->{head_full} // $s->{head},
        status => $o->{status},
        ticket => skills::gitfacts::ticket($g->{branch} // $s->{branch}) // skills::gitfacts::ticket(File::Basename::basename($bucket)),
        queue_lane => (defined $s->{queue_lane} && $s->{queue_lane} =~ $LANE_RE ? $s->{queue_lane} : undef),
        previous_handoff => $s->{previous_handoff}, gsd => $s->{gsd_state},
        previous_kind => $s->{previous_kind},
        own_previous_handoff => (($s->{previous_kind} // '') eq 'foreign' ? $s->{own_previous_handoff} : undef),
        approvals_checked => (@{ $ap->{checked} || [] } ? join(', ', @{ $ap->{checked} }) : undef),
        # 0.1.2: the plugin asked for this handoff (a stage bound to a handoff turn), so
        # `measure` names that reason and none of its approvals carries.
        requested_by => ($ht ? 'plugin' : undef),
    );
    my $fm = "---\n" . join('', map { "$_: $fm{$_}\n" } grep { defined $fm{$_} && $fm{$_} ne '' }
                               @{ skills::spec::frontmatter_keys('handoff') }) . "---\n";
    my $brand = $ctx->{brand};
    my $marker = "\x{27ea}$brand v1 n=$s->{nonce} s=manual\x{27eb}";
    my $sentinel = "\x{27ea}/$brand n=$s->{nonce}\x{27eb}";
    my ($mre, $sre) = (skills::spec::marker_re(), skills::spec::sentinel_re());
    die "marker does not match the spec grammar\n" if ($mre && $marker !~ $mre) || ($sre && $sentinel !~ $sre);
    (my $btxt = $body) =~ s/\s+\z//;
    # The whole file is written and read back under a temp name first;
    # only then is the handoff-turn claim made, and the file is linked into place (an
    # exclusive create). A failed write or read-back leaves no claim behind.
    my ($path, $content);
    for (1 .. 5) {
        $path = $claimed // skills::util::unique_path($bucket, $s->{stem}, '.md');
        (my $bb = $btxt) =~ s/\@self\@/$path/g;
        $content = $fm . $marker . "\n" . $bb . "\n" . $sentinel . "\n";
        my $tmp = "$bucket/.$s->{stem}.md.publish-$$-" . int(rand(1e6));
        my $placed = eval {
            skills::util::write_excl($tmp, $content, 0600) or die "publish tmp exists: $tmp\n";
            my $back = skills::util::read_file($tmp);
            my @tail = grep { /\S/ } split /\n/, skills::util::text($back // '');
            die "read-back failed: $path\n" unless defined $back && skills::util::sha256_hex($back) eq skills::util::sha256_hex($content)
                && @tail && $tail[-1] eq $sentinel;
            if ($ht && defined $sid_dir && !defined $claimed) {
                # One handoff per plugin handoff turn: the claim comes before the file.
                my ($ok, $have) = skills::core::ht_mark_published($sid_dir, $ht, $path);
                if (!$ok) { unlink $tmp; _refuse($ctx, $row, "handoff-exists $have") }
            }
            _place($tmp, $path, $content, $ht);
        };
        my $err = $@;
        unlink $tmp if -e $tmp;
        die $err unless defined $placed;
        last if $placed;
        undef $path;
    }
    die "no free handoff name\n" unless $path;
    skills::util::write_excl("$dir/published", "$path\n", 0600);
    unlink "$dir/$skills::stage::LEDGER_BASE";   # the saved handoff holds its lines

    # ---- the checked approval lines' hashes, read from the placed file, in the store's
    # plugin-owned record; without it every line of this handoff is context only (re-ask).
    if (@{ $ap->{checked} || [] }) {
        my $pd = skills::store::read_doc($path);
        my ($n, $hwhy) = $pd ? skills::approvals::record_hashes($ctx, $pd, $ap->{checked}, $ap->{origins}, $ap->{words}) : (0, q(read-back));
        $row->{approvals}{hashed} = $n if $row->{approvals};
        if ($hwhy) {
            skills::cli::say("ADVISORY approval-hash-unrecorded $hwhy (the approvals of this handoff are context only)");
            $row->{lint_rules} = [ sort(@{ $row->{lint_rules} }, 'approval-hash-unrecorded') ];
        }
    }

    # ---- pin under the pin lock
    my $wh = $g->{in_git} ? skills::gitfacts::work_hash($g->{worktree}) : undef;
    my ($ok, $err) = skills::ctx::pin_update($ctx, $s->{session_id}, sub {
        my ($pin) = @_;
        my %n = %$pin;
        $n{bucket} = $s->{bucket_rel};
        $n{bucket_path} = $bucket;
        $n{bucket_source} = $s->{bucket_source};
        $n{worktree} = $g->{worktree} // $s->{worktree};
        $n{lane} = $fm{queue_lane} if defined $fm{queue_lane} && $fm{queue_lane} =~ /\Alane:/;
        $n{last_handoff} = { path => $path, date => $fm{date}, head => $g->{head_full}, work_hash => $wh };
        return \%n;
    });
    if (!$ok) {
        my $pin = skills::ctx::pin_path($ctx, $s->{session_id});
        my $b = lock::blocker("$pin.lock");
        # (a second publish of this stage is refused as already-published)
        skills::cli::say("ADVISORY pin-locked $pin" . (defined $b ? " ($b; this handoff is saved, do not publish it again: the session's next handoff writes the record)" : ''));
        $row->{lint_rules} = [ sort(@{ $row->{lint_rules} }, 'pin-locked') ];
    }
    $row->{result} = 'wrote';
    $row->{bucket_source} = $s->{bucket_source};
    $ctx->log('handoff_publish', $row);
    # 0.1.20 rulings health (lib/rulingshealth.pm): the quote check of the new rows and one
    # content-free health_publish row; a failure costs the publish nothing
    eval {
        skills::core::bind_sid($s->{session_id});
        my %h = rulingshealth::publish($s->{session_id}, $path, $transcript);
        $ctx->log('health_publish', { map { ($_ => $h{$_}) } sort keys %h }) if %h;
        1;
    };
    skills::cli::say("Wrote handoff to: $path");

    # ---- export (repo mode only), after the private handoff is safe.
    if ($repo) {
        my %pfm = map { $_ => $fm{$_} } grep { defined $fm{$_} } keys %fm;
        my $x = skills::export::export_one(mode => $m, private => $path, fm => \%pfm, body => $btxt,
                                           marker => $marker, sentinel => $sentinel);
        $ctx->log('handoff_export', { result => $x->{result}, reason => $x->{reason}, bytes => $x->{bytes}, rules => $x->{rules} });
        if ($x->{result} eq 'exported' || $x->{result} eq 'exists') {
            skills::cli::say("Exported to repository: $x->{rel} (untracked; review and commit it yourself)");
        } else {
            my $why = $x->{reason} // 'unknown';
            $why .= ' ' . join(',', @{ $x->{rules} }) if $why =~ /\Asecret/ && @{ $x->{rules} };
            skills::cli::say("Export refused: $why");
        }
    } elsif (($m->{reason} // '') eq 'not-accepted') {
        my $mc = $m->{main_checkout} // $m->{toplevel} // 'this repository';
        $ctx->log('handoff_export', { result => 'not-exported', reason => 'not-accepted', bytes => 0, rules => [] });
        skills::cli::say("Not exported: repository asks for repo mode; accept it by adding $mc to repo_roots in /config");
    }
    return 0;
}

# _draft_lines([[rule, where]…], {moved-text line => draft line}) -> the same entries with every
# body line number of `where` (`line <n>` at its start, the bare numbers of `lines=<n>,…`) read
# through the map; a mapped list is sorted and has no repeats (its other items, `<file>:<n>` and
# `+<n>`, stay after the numbers, in order).
sub _draft_lines {
    my ($es, $map) = @_;
    return $es unless ref $map eq 'HASH' && %$map;
    my @out;
    for my $e (@{ $es || [] }) {
        my $w = $e->[1];
        if (defined $w && !ref $w) {
            $w =~ s{\A(line )([0-9]+)\b}{ $1 . ($map->{$2} // $2) }e;
            $w =~ s{(\blines=)(\S+)}{
                my $p = $1;
                my (%seen, @n, @o);
                for my $x (split /,/, $2) {
                    if ($x =~ /\A[0-9]+\z/) { my $d = $map->{$x} // $x; push @n, $d unless $seen{$d}++ }
                    else { push @o, $x }
                }
                $p . join(',', (sort { $a <=> $b } @n), @o);
            }e;
        }
        push @out, [ $e->[0], $w, @$e[ 2 .. $#$e ] ];
    }
    return \@out;
}

# Job rows of this stage's session, newest per task: {task id => row}.
sub _jobs {
    my ($s) = @_;
    my $d = skills::core::sid_dir() // return {};
    my %j;
    for my $r (@{ skills::core::job_rows($d) }) {
        next unless ($r->{ev} // $r->{kind} // '') eq 'job' && defined $r->{task_id};
        $j{ $r->{task_id} } = $r;
    }
    return \%j;
}

# A recipe for a task the plugin recorded gets `job: <id> · recorded` and the
# recorded command (a withheld one is named, never printed); one with a runtime id and
# no record gets `job: <id> · not recorded`. Hand-typed text is shown, never run.
sub _job_lines {
    my ($t, $jobs) = @_;
    my ($rid) = $t =~ /^\s*item:\s*B-\d+.*?runtime id\s+([A-Za-z0-9._:-]+)/m;
    return $t unless defined $rid && $t !~ /^\s*job:/m;
    my $job = $jobs->{$rid};
    if (!$job) {
        $t =~ s/^(\s*item:[^\n]*\n)/$1job: $rid · not recorded\n/m;
        return $t;
    }
    my $cmd = defined $job->{command} ? skills::core::recipe_command($job->{command})
            : '(withheld: ' . join(',', @{ ref $job->{command_withheld} eq 'ARRAY' ? $job->{command_withheld} : ['secret'] }) . ')';
    if ($t =~ /^\s*command:/m) { $t =~ s/^(\s*)command:[^\n]*/$1command: $cmd/m }
    else { $t =~ s/^(\s*item:[^\n]*\n)/$1command: $cmd\n/m }
    $t =~ s/^(\s*item:[^\n]*\n)/$1job: $rid · recorded\n/m;
    return $t;
}

# Link the checked temp file to the handoff path, never over an existing file: 1 placed,
# 0 the name is taken (try the next one; after a handoff-turn claim it dies instead).
# A file system without hard links falls back to an exclusive create of the same bytes
# (never a rename, which would replace a file made in the gap), read back.
# When the fallback's write or read-back fails after its own exclusive
# open made the file, that file (the publish's own partial, checked by device and inode, never
# anything else) is removed and the publish dies, so a retry of the stage finds the claim with
# no file and fills it (_claimed_free). A partial left by a killed process stays:
# handoff-state then answers publish-failed and nothing replaces it.
# Test seams (STORE_TEST_MODE=1 only): STORE_TEST_PUBLISH_NOLINK=1 takes the fallback as on a
# file system without hard links; STORE_TEST_PUBLISH_FAIL=after-create fails right after the
# exclusive open, as a full disk would.
sub _place {
    my ($tmp, $path, $content, $ht) = @_;
    my $tm = skills::util::test_mode();
    my $nolink = $tm && ($ENV{STORE_TEST_PUBLISH_NOLINK} // '') eq '1';
    return 1 if !$nolink && link($tmp, $path);
    my $eexist = $nolink ? 0 : $!{EEXIST};
    if ($eexist || -e $path || -l $path) {
        die "handoff name taken after the handoff-turn claim: $path\n" if $ht;
        return 0;
    }
    my $fh;
    if (!sysopen($fh, $path, O_WRONLY | O_CREAT | O_EXCL, 0600)) {
        die "create $path: $!\n" unless $!{EEXIST};
        die "handoff name taken after the handoff-turn claim: $path\n" if $ht;
        return 0;
    }
    my @mine = (stat $fh)[0, 1];
    my $ok = eval {
        binmode $fh;
        die "write $path: no space left on device (test)\n" if $tm && ($ENV{STORE_TEST_PUBLISH_FAIL} // '') eq 'after-create';
        my $bytes = skills::util::bytes($content);
        my $off = 0;
        while ($off < length $bytes) {
            my $n = syswrite($fh, $bytes, length($bytes) - $off, $off);
            die "write $path: $!\n" unless defined $n;
            $off += $n;
        }
        close($fh) or die "close $path: $!\n";
        undef $fh;
        chmod 0600, $path;
        my $back = skills::util::read_file($path);
        die "read-back failed: $path\n" unless defined $back && $back eq $bytes;
        1;
    };
    if (!$ok) {
        my $err = $@ || "place failed: $path\n";
        close $fh if $fh;
        my @now = lstat $path;
        unlink $path if @now && -f _ && $now[0] == $mine[0] && $now[1] == $mine[1];
        die $err;
    }
    return 1;
}

# The handoff-turn claim names a path this retry may still fill: nothing is there
# (no file, no link), and it is the name this stage's publish picks (its bucket, its stem,
# an optional -N), so it was claimed by an earlier publish of the same stage.
sub _claimed_free {
    my ($p, $s) = @_;
    return 0 if -e $p || -l $p;
    return 0 unless defined $s->{bucket} && defined $s->{stem};
    return 0 unless File::Basename::dirname($p) eq $s->{bucket};
    return File::Basename::basename($p) =~ /\A\Q$s->{stem}\E(?:-[0-9]+)?\.md\z/ ? 1 : 0;
}

# The 1-based number of this publish call on the stage: one line appended to the
# stage's attempts.log (O_APPEND under flock), then the lines counted.
sub _attempt {
    my ($dir) = @_;
    my $f = "$dir/attempts.log";
    eval { skills::util::append_line($f, skills::util::iso_local() . "\n") } or return undef;
    my $t = skills::util::read_file($f) // '';
    my $n = () = $t =~ /\n/g;
    return $n || undef;
}

# sha256/8 of the built handoff template the skill reads, or undef without one.
sub _template_rev {
    my $h = skills::util::sha256_file(skills::ctx::plugin_root() . '/skills/handoff/references/handoff-template.md');
    return defined $h ? substr($h, 0, 8) : undef;
}

# _newer_own(ctx, settings, own path) -> the newest handoff this session saved in the stage's folder
# after the own chain's file that begin took (all of them when it took none), or undef.
sub _newer_own {
    my ($ctx, $s, $own) = @_;
    my $rec = ref $s->{ledger_base} eq 'HASH' ? $s->{ledger_base} : {};
    my $d = !defined $rec->{epoch} && defined $own && -f $own ? skills::store::read_doc($own) : undef;
    my $since = $rec->{epoch} // ($d && $d->{epoch}) // 0;
    my ($n) = sort { ($b->{epoch} // 0) <=> ($a->{epoch} // 0) || $b->{path} cmp $a->{path} }
        grep { skills::store::is_handoff($_) && !skills::store::imported($_) && ($_->{fm}{session_id} // '') eq ($s->{session_id} // '') }
        grep { defined } map { skills::store::read_doc($_) }
        grep { /\.md\z/ && ((stat $_)[9] // 0) >= $since }   # older files are not read
        map { my $b = $_; map { "$b/$_" } skills::util::list_dir($b) } @{ skills::store::twin_buckets($ctx, $s->{bucket}) };
    return $n && $n->{path} ne ($rec->{path} // $own // '') && ($n->{epoch} // 0) > $since ? $n : undef;
}

# _ledger_base(stage dir, settings, text, _newer_own) -> {text, at (the lines before it in its file), file, newer,
# expected, why}: the file the unchanged ledger lines come from.
#   1. a handoff this session saved after begin (another stage): it holds the older lines and newer
#      ones; `newer` names it;
#   2. the stage's own copy of the file begin read, or that file, when it has the recorded sha256;
#   3. else no text, `why`, and the ids begin recorded (`expected`).
# A stage begun by a version before 0.1.29 has no record and publishes with `text`, as it did.
sub _ledger_base {
    my ($dir, $s, $text, $n) = @_;
    my $rec = $s->{ledger_base};
    return { text => $text } unless ref $rec eq 'HASH';
    my $doc = sub {
        my ($d) = @_;
        my $i = index($d->{text}, $d->{body});
        return { text => $d->{body}, at => ($i > 0 ? (substr($d->{text}, 0, $i) =~ tr/\n//) : 0) };
    };
    return { %{ $doc->($n) }, file => $n->{path}, newer => skills::store::stem_of($n->{path}) . (skills::store::cut_off($n) ? ' (cut off: it has no end line, so look for its missing lines in the one before it)' : '') } if $n;
    return { text => undef } unless defined $rec->{path};
    for my $p ("$dir/$skills::stage::LEDGER_BASE", $rec->{path}) {
        next unless -f $p && (eval { skills::util::sha256_file($p) } // '') eq ($rec->{sha256} // '');
        my $d = skills::store::read_doc($p) or next;
        return { %{ $doc->($d) }, file => $rec->{path} };
    }
    return { text => undef, expected => $rec->{ids}, why => "$rec->{path} " . (-f $rec->{path} ? 'changed' : 'is gone') . ' since begin, and the copy in the stage too' };
}

sub _refuse {
    my ($ctx, $row, $why) = @_;
    my $class = $why =~ s/\s.*//sr;
    $row->{result} = "REFUSED:$class";
    $ctx->log('handoff_publish', $row);
    die skills::cli::refuse($why);
}

sub _band {
    my ($n) = @_;
    return 'lt6k' if $n < 6 * 1024;
    return '6-15k' if $n <= 15 * 1024;
    return '15-20k' if $n <= 20 * 1024;
    return 'gt20k';
}

sub _scan {
    my ($r) = @_;
    my $st = $r->{status} // '';
    return 'withheld' if $st eq 'withheld';
    return 'ref-only' if $st eq 'ref-only';
    return 'redacted' if $st eq 'redacted';
    return $r->{scan} && $r->{scan} =~ /\A(full|excerpt)\z/ ? $r->{scan} : 'full';
}

# Last version the mod recorded (C1 mirror), if any.
sub _cc_version {
    my ($ctx) = @_;
    my $d = eval { skills::util::json_decode(skills::util::read_file("$ctx->{watch}/version.json", 65536)) };
    return undef unless ref $d eq 'HASH';
    my $v = $d->{lastVersion} // $d->{version};
    return (defined $v && !ref $v && $v =~ /\A[0-9A-Za-z.+-]{1,32}\z/) ? $v : undef;
}

1;
