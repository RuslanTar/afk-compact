# The Perl side of tests/skills_rest.rs: one call a line, its answer in src/corelib/testcall.rs's form.
use strict; use warnings;
use JSON::PP (); use MIME::Base64 ();
require B;
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm git.pm roots.pm settings.pm paths.pm log.pm identity.pm lock.pm
                  userre.pm secrets.pm rc.pm bucket.pm args.pm transcript.pm dispatch.pm nonce.pm frontmatter.pm sidecar.pm
                  sessions.pm repomode.pm queue.pm handoff_turn.pm jobrec.pm);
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
my %F = (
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
    exports => sub { repomode::exports(@_) },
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
