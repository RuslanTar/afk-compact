# The Perl side of `__test watch_call` for its pure functions: lines in, answers out, in the same form.
# Arguments: the folder of the helper's libraries.
use strict;
use warnings;
no warnings qw(once);
use MIME::Base64 ();
BEGIN { unshift @INC, $ARGV[0]; $testgate::IN_PROCESS = 1; require "$_.pm" for qw(util sha git settings ledger) }
use watch::json;
use watch::shape;
use watch::spec;
use watch::hooks;
use watch::rows;

my %DO = (
    metrics => sub {
        my ($v, $spec) = @_;
        my $m = watch::shape::metrics(body => $v->{body}, spec => $spec, is_main => $v->{is_main}, measured => $v->{measured},
                                      measured_stamps => $v->{stamps}, printed => $v->{printed}, day => $v->{day},
                                      prev => $v->{prev}, prev_src => 'copy');
        return { %$m, arm_fp => watch::shape::arm_fp($v->{body}, {}) };
    },
    measured_stamps => sub { my ($v, $spec) = @_; return [ watch::shape::measured_stamps($v->{block}, $spec) ] },
    norm => sub { my ($v, $spec) = @_; return [ map { watch::shape::norm_entry($_, $spec) } @{ $v->{lines} } ] },
    copy_text => sub {
        my ($v, $spec) = @_;
        return { text => watch::hooks::copy_text($v->{text}, $spec), pointer => (watch::hooks::is_pointer($v->{text}) ? \1 : \0) };
    },
    foreign => sub { my ($v, $spec) = @_; return watch::hooks::foreign_header($v->{text}, $spec) ? \1 : \0 },
    push => sub {
        my ($v, $spec) = @_;
        my $pb = settings::protected({ values => { protected_branches => $v->{user} } });
        my $re = $spec->{protected_branch_re};
        return { protected => (watch::rows::push_protected($v->{cmd}, qr/$re/, [ map { $_->{re} } @{ $pb->{globs} } ]) ? \1 : \0),
                 plain => scalar git::plain_pushes($v->{cmd}, $v->{cwd}) };
    },
    spec => sub {
        my ($v, $spec) = @_;
        my $l = sub { return [ watch::spec::list($spec, $_[0]) ] };
        return { main => $l->('sections_main'), none => $l->('none_forms_compaction'), ids => $l->('section_ids'), words => $l->('status_words'),
                 ok => [ sort keys %{ watch::spec::ok_verdicts($spec) } ], healthy => [ sort keys %{ watch::spec::healthy_verdicts($spec) } ],
                 slugs => [ map { watch::shape::_slug($_) } grep { !ref } @{ $l->('sections_main') } ],
                 (map { my $k = $_; ($k => [ map { $_->[0] } @{ watch::spec::classes($spec, "${k}_classes") } ]) } qw(clutter outward)),
                 secret => watch::spec::secret_classes($spec), alert => watch::spec::alert_text($spec, 'A-01') };
    },
);

$SIG{__WARN__} = sub { };
while (my $line = <STDIN>) {
    my ($b) = $line =~ /"\$b64":"([^"]*)"/ or die "a line without a value";
    my $v = watch::json::decode(MIME::Base64::decode_base64($b));
    print watch::json::encode(scalar $DO{ $v->{fn} }->($v, $v->{spec})), "\n";
}
