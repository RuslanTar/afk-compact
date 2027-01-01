# The Perl side of tests/skills_rest.rs: one call a line, its answer in src/corelib/testcall.rs's form.
use strict; use warnings;
use JSON::PP (); use MIME::Base64 ();
require B;
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm git.pm roots.pm settings.pm paths.pm log.pm identity.pm lock.pm
                  userre.pm secrets.pm rc.pm bucket.pm args.pm transcript.pm dispatch.pm nonce.pm frontmatter.pm sidecar.pm
                  sessions.pm repomode.pm evidence.pm detect.pm ledger.pm gsd.pm queue.pm handoff_turn.pm jobrec.pm);
require $_ for qw(skills/util.pm skills/cli.pm skills/spec.pm skills/core.pm skills/ctx.pm skills/store.pm skills/gitfacts.pm
                  skills/stage.pm skills/begin.pm skills/wait.pm);
ctx::init("$ENV{STORE_PLUGIN_ROOT}/helper");
umask 077;
$testgate::IN_PROCESS = 1;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical;
sub enc { my ($v) = @_; my $c = utf8::is_utf8($v) ? 'c' : 'b'; utf8::encode($v) if $c eq 'c'; return "$c:" . unpack('H*', $v) }
sub tv {
    return undef unless defined $_[0];
    my $r = ref $_[0];
    return ${ $_[0] } if $r eq 'RAW';
    return { bool => ${ $_[0] } ? 1 : 0 } if $r eq 'jsonc::Bool';
    return [map { tv($_) } @{ $_[0] }] if $r eq 'ARRAY';
    if ($r eq 'HASH') { my $h = $_[0]; return { map { $_ => tv($h->{$_}) } keys %$h } }
    my $f = B::svref_2object(\$_[0])->FLAGS;
    my $v = $_[0];
    return "n:$v" if ($f & (B::SVf_IOK() | B::SVf_NOK())) && !($f & B::SVf_POK());
    return enc($_[0]);
}
sub text { my ($v) = @_; return defined $v ? "$v" : undef }
# rc::init of (root, sid, the call's own arguments, '--', flags); its own arguments
sub run_ctx {
    my ($root, $sid, @own) = @{ $_[0] };
    my ($i) = grep { ($own[$_] // '') eq '--' } 0 .. $#own;
    my %f = splice(@own, $i + 1);
    pop @own;
    ctx::init("$root/helper");
    do $INC{$_} for qw(roots.pm spec.pm userre.pm secrets.pm repomode.pm);
    rc::init(sid => $sid, flags => settings::flags_from(\%f));
    return @own;
}
sub classic { my $f = rc::stream_path('classic'); return defined $f ? util::read_file($f) : undef }
sub mode_of {
    my %m = %{ $_[0] };
    $m{$_} //= undef for qw(toplevel main_checkout root_rel root_path decl);
    return \%m;
}
# a text by its bytes, a number as text; lists keep their form
sub flat {
    my ($v) = @_;
    return undef unless defined $v;
    return [map { flat($_) } @$v] if ref $v eq 'ARRAY';
    my $x = "$v";
    utf8::encode($x) if utf8::is_utf8($x);
    return 'b:' . unpack('H*', $x);
}
sub raw { my $f = flat($_[0]); return bless \$f, 'RAW' }
sub doc_of {
    my ($d) = @_;
    return [$d->{path}, $d->{epoch} // 0, $d->{is_copy}, skills::store::title_of($d), @$d{qw(source export_root export_path)},
            skills::store::is_handoff($d), skills::store::imported($d), skills::store::is_export($d)];
}
# a skill's end as one text
sub ends {
    my ($f) = @_;
    my $r = eval { $f->() };
    my $e = $@;
    return raw($r) if $e eq '';
    die $e unless ref $e;
    die((ref $e eq 'skills::cli::Usage' ? 'usage' : 'refused') . " $e->{why}\n");
}
sub sk { my ($root) = @_; return skills::ctx::new({ handoff_root => util::text($root) }) }
my %W = (
    gate => sub { my ($v, $h, $r) = skills::core::classify_file_hits($_[0]); [$v, hits_of($h), $v eq 'withhold' ? undef : $r] },
    denied => sub { skills::core::denied_path($_[0]) },
    redact => sub { my ($t, $h) = skills::core::secrets_redact($_[0]); [$t, hits_of($h)] },
    evidence => sub {
        my ($d, @src) = @_;
        my $used = 5;
        [map {
            my $e = skills::core::evidence_copy($_, $d, { file_max => 200, total_max => 260, used => \$used }, "$d.tsv");
            [@$e{qw(status origin copy bytes sha256 mtime scan)}, $e->{rules} // [], $used];
        } @src];
    },
    ended => sub { skills::core::session_ended($_[0]) },
    bucket => sub { my $b = skills::core::bucket_resolve(@_[0, 1, 2]); [@$b{qw(path rel source repo)}] },
    ticket => sub { skills::gitfacts::ticket($_[0]) },
    gsd => sub {
        my $g = skills::core::gsd(sid => $_[0], cwd => $_[1], worktree => $_[2]) or return undef;
        [$g->{status}, $g->{lines}, @$g{qw(line driver mode state workstream)}, $g->{reenter} && "@{ $g->{reenter} }"];
    },
    queue => sub {
        my $l = skills::core::queue_lane($_[0], $_[1], 5000);
        [$l->{status}, skills::core::queue_mode_text(skills::core::queue_mode($l)), @$l{qw(lane ids queued_line)}];
    },
    call => sub { my $r = skills::core::queue_call([map { skills::util::bytes($_) } @_], 5000); [$r->{rc}, $r->{out}, $r->{timed_out} ? 1 : 0] },
    ledger => sub {
        my ($b, $d, $last, $copy, $no) = @_;
        my %w = (bad => sub { defined $no && length $no && index($_[0], $no) >= 0 }, from => { file => 'prev.md', at => 7 });
        $copy //= '';
        my $m = skills::core::ledger_merge($b, $d, %w);
        $last //= $m->{text};
        skills::core::ledger_verify($b, $last, $m, %w);
        my $c = skills::core::ledger_check($b // '', $d);
        my $pairs = sub { [map { "$_->[0] $_->[1]" } @{ $_[0] }] };
        my @was = split /\n/, $b // '';
        [$m->{text}, @$m{qw(carried words retired dropped dropped_used state)}, [map { "$_->{name} $_->{n}" } @{ $m->{withheld} }],
         $pairs->($m->{renumbered}), $pairs->($m->{changed}), [map { "$_" } @{ $m->{unnumbered} }],
         [map { ["$_->{name} $_->{n} $_->{appr}", $_->{sec}, $_->{text}] } @{ $m->{lost} }],
         skills::core::ledger_restore($last, $m->{lost}, %w), $pairs->($c->{reused}), $pairs->($c->{changed}),
         skills::core::ledger_ids($d), skills::core::ledger_ended($d), skills::core::ledger_in_copy($copy, $b, $d),
         do { my $u = ledgermerge::unfold($m->{text}, sub { $_[0] eq 'prev.md' && $_[1] >= 8 ? $was[$_[1] - 8] : undef }); utf8::upgrade($u); $u }];
    },
    integrity => sub {
        my ($p) = @_;
        my @l;
        for my $on (0, 1) {
            my $d = skills::store::read_doc($p) or return undef;
            my $r = skills::store::integrity($d, alias => $on);
            push @l, [@$r{qw(integrity marker sentinel scope nonce verdict former cut transcript)}];
        }
        \@l;
    },
);
sub hits_of { return [map { [@$_{qw(rule class)}] } @{ $_[0] }] }
my %F = (
    wait => sub {
        my ($root, $events, @argv) = @_;
        my @e = split /\n/, $events, -1;
        my $at = 100;
        no warnings 'redefine';
        local *skills::wait::_clock = sub { $at };
        local *skills::wait::_sleep = sub {
            $at += $_[0];
            my ($op, $p, $text) = split / /, shift(@e) // '', 3;
            $op //= '';
            $text = ($text // '') =~ s/\\n/\n/gr;
            my $put = sub { my ($mode, $to) = @_; open(my $fh, $mode, $to) or die "$to: $!"; print $fh $text; close $fh };
            if ($op eq 'add') { $put->('>>', $p) }
            elsif ($op eq 'over') { $put->('>', $p) }
            elsif ($op eq 'new') { $put->('>', 'aside'); rename 'aside', $p or die }
            elsif ($op eq 'away') { rename($p, 'away') or die }
            elsif ($op eq 'del') { unlink $p or die }
            elsif ($op eq 'dir') { mkdir $p or die }
        };
        local $skills::cli::OUT = '';
        my $rc = eval { skills::wait::run([map { skills::util::text($_) } @argv]) };
        my $e = $@;
        $rc //= ref $e ? (ref $e eq 'skills::cli::Usage' ? 'usage ' : 'refused ') . $e->{why} : $e;
        raw([$rc, $skills::cli::OUT, $at * 100]);
    },
    check_ignore => sub { raw(skills::gitfacts::check_ignore(map { util::text($_) } @_)) },
    gsd_line => sub { raw(skills::core::gsd_state(util::text($_[0]))) },
    wrap => sub {
        my ($root, $w, @own) = map { util::text($_) } @_;
        my ($i) = grep { ($own[$_] // '') eq '--' } 0 .. $#own;
        my %f = defined $i ? splice(@own, $i + 1) : ();
        pop @own if defined $i;
        ends(sub {
            my $c = skills::ctx::new({ handoff_root => $root, %f });
            if ($w eq 'gsd' || $w eq 'queue') { $c->{sid} = $own[0]; skills::core::bind_sid($own[0]) }
            $W{$w}->(@own);
        });
    },
    json_encode => sub { raw(skills::util::json_encode(skills::util::json_decode($_[0]))) },
    times => sub { my ($e) = @_; raw([skills::util::iso_local($e), skills::util::stamp($e), skills::util::ymd($e), skills::util::stem_time($e)]) },
    copy => sub { raw(skills::util::copy_file((map { util::text($_) } @_), 0640)) },
    unique => sub { raw(skills::util::unique_path(map { util::text($_) } @_)) },
    sha_file => sub { raw(skills::util::sha256_file(util::text($_[0]))) },
    facts => sub {
        my $w = skills::gitfacts::facts(util::text($_[0]));
        raw([@$w{qw(in_git repo worktree common_dir)},
             $w->{in_git} ? @$w{qw(branch head head_full porcelain_measured porcelain dirty_count behind ahead in_progress)} : ()]);
    },
    work_hash => sub { raw(skills::gitfacts::work_hash(util::text($_[0]))) },
    commits => sub { my $l = skills::gitfacts::commits_since(map { util::text($_) } @_); $l ? raw([map { [@$_{qw(hash short author ctime)}] } @$l]) : undef },
    ancestor => sub { raw(skills::gitfacts::is_ancestor(map { util::text($_) } @_)) },
    worktrees => sub { raw(skills::gitfacts::worktrees(util::text($_[0]))) },
    pid_state => sub { raw(skills::ctx::pid_state(@_)) },
    heading => sub { raw(skills::store::heading_line(map { util::text($_) } @_)) },
    manifest => sub { raw([map { skills::store::manifest_line($_) } @{ skills::store::read_manifest(util::text($_[0])) || [] }]) },
    recipe_command => sub { raw(skills::core::recipe_command(util::text($_[0]))) },
    sidecar_tasks => sub {
        my ($d, $p) = skills::core::sidecar_newest(util::text($_[0]));
        $d ? raw([$p, [map { [@$_{qw(id kind status output)}] } @{ skills::begin::sidecar_tasks($d) }]]) : undef;
    },
    exports => sub {
        my ($root, $b, $top, $rel) = map { util::text($_) } @_;
        sk($root);
        my $own = skills::store::docs_in($b);
        my $all = skills::store::export_docs($top, $rel, 'lbl');
        my $first = flat([map { doc_of($_) } @$all]);
        my $rest = skills::store::dedupe_exports($own, $all);
        my $f = [$first, flat([map { doc_of($_) } @$rest]), flat([map { doc_of($_) } @$own])];
        bless \$f, 'RAW';
    },
    store => sub {
        my ($root, $b) = map { util::text($_) } @_;
        my $c = sk($root);
        my $r = skills::store::read_repos($c);
        raw([$r, [map { skills::store::read_buckets($c, $_->[1]) } @$r], skills::store::twin_buckets($c, $b),
             skills::store::bucket_key($c, $b), skills::store::in_store($c, $b),
             [map { doc_of($_) } @{ skills::store::docs_in($b, compact => 1) }],
             [map { [@$_{qw(path stage date sid epoch)}] } @{ skills::store::drafts_in($b) }]]);
    },
    stage => sub {
        my ($d) = map { util::text($_) } @_;
        ends(sub {
            my ($dir, $s, $c) = skills::stage::open_stage($d);
            [$dir, skills::util::json_encode($s), $c->{root}, $c->{sid}, [sort keys %{ skills::stage::printed_times($dir, $s) }],
             [map { skills::util::json_encode($_) } @{ skills::stage::evidence_rows($dir) }]];
        });
    },
    pin => sub {
        my ($root, $sid) = map { util::text($_) } @_;
        my $c = sk($root);
        my $show = sub { ref $_[0] eq 'HASH' ? skills::util::json_encode($_[0]) : $_[0] };
        my $before = skills::ctx::pin_read($c, $sid);
        $before = $show->($before);
        my (undef, $r) = skills::ctx::pin_update($c, $sid, sub { $_[0]{"x\x7f"} = "a\"\x01"; $_[0] });
        raw([$before, $show->($r), skills::util::read_text(skills::ctx::pin_path($c, $sid))]);
    },
    peers => sub {
        my ($root, $wt, $sid) = map { util::text($_) } @_;
        my $c = sk($root);
        my $all = skills::ctx::records($c);
        raw([[map { [$_->{data}{session_id}, skills::ctx::record_live($c, $_, $all)] } @$all],
             [map { "$_->{sid8} $_->{pid} $_->{session_id}" } @{ skills::ctx::live_peers($c, $wt, $sid) }]]);
    },
    nonce_draw => sub { nonce::valid(nonce::draw($_[0], $_[1] // '/none')) },
    gitignore_text => sub { repomode::gitignore_text() },
    list_dir_max => sub { [util::list_dir_max(@_)] },
    version => sub { transcript::version(@_) },
    lock_state => sub { lock::state(@_) },
    lock_blocker => sub { lock::blocker(@_) },
    ht_open => sub { handoff_turn::open_for_begin(@_) },
    ht_record => sub { handoff_turn::record(@_) },
    ht_bind => sub { [handoff_turn::bind_stage(@_)] },
    ht_mark => sub { [handoff_turn::mark_published(@_)] },
    ht_lines => sub { [handoff_turn::stage_of(@_), handoff_turn::published_of(@_)] },
    records_of => sub { my ($d, @t) = @_; jobrec::records_of($d, [map { util::text($_) } @t]) },
    repo_check => sub { roots::repo_check(@_) },
    declaration => sub { repomode::declaration(@_) },
    valid_root => sub { repomode::valid_root(@_) },
    linked => sub { repomode::linked_worktree(@_) },
    count_exports => sub { repomode::exports(@_) },
    drift => sub { repomode::gitignore_drift(@_) },
    mode => sub { my ($d) = run_ctx(\@_); my $m = rc::mode($d); rc::mode($d); [mode_of($m), classic()] },
    decide => sub {
        my ($d, $top, $cd) = run_ctx(\@_);
        mode_of(repomode::decide($d, fresh => 1, where => { in_git => 1, toplevel => $top, common_dir => $cd }));
    },
    repo_roots => sub { run_ctx(\@_); my $r = settings::repo_roots(rc::settings()); [@$r{qw(roots stale invalid)}] },
    relaunch => sub {
        run_ctx(\@_);
        my $r = settings::relaunch(rc::settings());
        my ($c) = @{ $r->{clamped} };
        [$r->{auto}, [map { text($_) } @{ $r->{allow_at} }], text($r->{quiet_s}),
         [map { [$_->{key}, text($_->{value})] } @{ $r->{invalid} }], $c ? text($c->{configured}) : undef];
    },
    relaunch_allowed => sub { my ($c) = run_ctx(\@_); settings::relaunch_allowed(util::text($c), settings::relaunch(rc::settings())) },
    queue_mode => sub { my ($s, $c) = run_ctx(\@_); defined $s ? queue::mode_text($s, $c) : defined $c ? queue::mode_text($c) : queue::mode_text() },
    queue_must_exist => sub { my ($c) = run_ctx(\@_); queue::must_exist($c) },
    add_pending => sub {
        my ($p) = run_ctx(\@_);
        jobrec::add_pending(rc::sid_dir(), jsonc::decode($p));
        util::read_file(jobrec::pending_path(rc::sid_dir()));
    },
);
while (my $l = <STDIN>) {
    my $q = $js->decode($l);
    my @a = map { defined $_ ? MIME::Base64::decode_base64($_->{'$b64'}) : undef } @{ $q->{in}{args} };
    my $v = eval { [scalar $F{ $q->{in}{fn} }->(@a)] };
    my $e = $@;
    my $out;
    if ($e ne '') { $e =~ s/\n\z//; $out = { err => enc($e) } }
    else { $out = { v => tv($v->[0]) } }
    print $js->encode({ id => $q->{id}, out => $out }), "\n";
}
