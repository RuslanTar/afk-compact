# JR-01 (0.1.27): Stop and SubagentStop look up every running task's job record in one read of
# jobs.jsonl (jobrec::records_of), and each answer is the one the lookup of 0.1.26 gave, which read
# and decoded the whole file for each task (written out below as $old). The counts of reads and of
# decoded lines are what goes red when the lookup reads once per task again; no time is measured.
my $old = sub {
    my ($f, $task) = @_;
    my $best;
    for my $l (split /\n/, (util::read_file($f) // '')) {
        my $r = eval { jsonc::decode($l) };
        next unless ref $r eq 'HASH';
        $best = $r if ($r->{ev} // '') eq 'job' && ($r->{task_id} // '') eq $task;
    }
    return $best;
};
my $job = sub { my ($id, $n, $more) = @_; return qq({"v":1,"ev":"job","task_id":"$id","n":$n,"output_path":"/tmp/$id-$n.output","output_path_source":"result-text"$more}) };
my $file = join "\n",
    $job->('twice', 1, ''), $job->('twice', 2, ''),                         # the newest row wins
    $job->('stopped', 3, ''), '{"v":1,"ev":"stop","task_id":"stopped"}',    # a stop row is no job row
    '{"v":1,"ev":"stop","task_id":"onlystop"}',
    $job->('torn', 4, ''), '{"v":1,"ev":"job","task_id":"torn","n":5,"output_pa',    # does not decode: the older one
    $job->('torn2', 6, ''), $job->('torn2', 7, '') . ' x', '{"task_id":"torn2","ev":"job",}',
    '{ "ev" : "job" , "task_id"' . "\t: " . '"spaced" , "n" : 8 }',
    '{"ev":"job","task_id":"esc\u0061ped","n":9}', '{"ev":"job","task\u005fid":"key","n":10}', '{"\u0065v":"job","task_id":"evkey","n":11}',
    '{"ev":"job","task_id":"a\/b","n":12}', '{"ev":"job","task_id":"a/c","n":13}',
    '{"ev":"job","task_id":77,"n":14}', '{"ev":"job","task_id":true,"n":15}', '{"ev":"job","task_id":null,"n":16}', '{"ev":"job","n":17}',
    '{"ev":"job","task_id":"dup1","n":18,"task_id":"dup2"}', '{"ev":"job","task_id":"dup3","n":19,"task\u005fid":"dup4"}',
    $job->('quoted', 20, ''), $job->('other', 21, ',"command":"echo \"task_id\":\"quoted\" {\"task_id\":\"quoted\"}"'),
    $job->('nested', 22, ''), $job->('other', 23, ',"owner":{"task_id":"nested"}'),
    '{"ev":"job","owner":{"task_id":"inner"},"n":24}', '["task_id","inlist"]', '"task_id"', '', '   ', "\xff\xfe",
    $job->('latin', 25, qq(,"cwd":"/tmp/\xe9")), $job->('utf8', 26, qq(,"cwd":"/tmp/\xc3\xa9")), $job->('crlf', 27, '') . "\r",
    '{"ev":"job","task_id":"\u043a\u043b\u044e\u0447","n":28}', '{"ev":"job","task_id":"line\n","n":29}', '{"ev":["job"],"task_id":"evlist","n":30}',
    $job->('last', 31, '');                                                  # no newline behind it
my @ids = (qw(twice stopped onlystop torn torn2 spaced escaped key evkey a/b a/c 77 true dup1 dup2 dup3 dup4 quoted nested other inner inlist
              latin utf8 crlf last none evlist), '', "line\n", "\x{43a}\x{43b}\x{44e}\x{447}", 'twice"', 'tw.ce');
my $show = sub { return defined $_[0] ? jsonc::encode($_[0]) : 'none' };
my $dir = sub { my ($E, $n, $text) = @_; my $d = $E->var('TMP') . "/jobs-$n"; util::mkdir_p($d); if (defined $text) { open my $fh, '>:raw', "$d/jobs.jsonl" or die $!; print $fh $text; close $fh } return $d };
# (what tasks_of answers for the ids, reads of jobs.jsonl, decoded lines)
my $tasks = sub {
    my ($d, @id) = @_;
    my ($reads, $decodes) = (0, 0);
    my ($rf, $dc) = (\&util::read_file, \&jsonc::decode);
    no warnings 'redefine';
    local *util::read_file = sub { $reads++ if $_[0] =~ /jobs\.jsonl\z/; return $rf->(@_) };
    local *jsonc::decode = sub { $decodes++; return $dc->(@_) };
    my ($t) = sidecar::tasks_of({ background_tasks => [ map { { id => $_, type => 'shell', status => 'running' } } @id ] }, $d);
    return ($t, $reads, $decodes);
};
{
    steps => [ { call => 'code', code => sub { require "$_.pm" for qw(util jsonc sha jobrec sidecar) } } ],
    expect => sub {
        my ($E) = @_;
        my $n = 0;
        for my $text ($file, "$file\n", '', "\n\n", undef) {
            my $d = $dir->($E, ++$n, $text);
            my $f = jobrec::jobs_path($d);
            for my $id (@ids) { $E->is($show->(jobrec::record_of($d, $id)), $show->($old->($f, $id)), "file $n, record_of " . jsonc::encode($id)) }
            # The Stop's own path: all tasks at once, one named twice.
            my @t = grep { m{\A[A-Za-z0-9._:/-]+\z} } @ids;
            my %o = map { my @o = @$_; ({ @o }->{id} => $show->({ @o }->{output_path}) . ' ' . ({ @o }->{output_path_source} // '')) } @{ ($tasks->($d, @t, 'twice'))[0] };
            $E->is(scalar keys %o, scalar @t, "file $n, every task once");
            for my $id (@t) { my $r = $old->($f, $id); $E->is($o{$id}, $show->($r->{output_path}) . ' ' . ($r->{output_path_source} // ''), "file $n, tasks_of $id") }
        }
        $E->is(jobrec::record_of(undef, 'twice'), undef, 'no folder');
        $E->is(jobrec::record_of($dir->($E, 1), undef), undef, 'no id');
        # 300 rows, 40 tasks of which 30 have a row: one read, and one decode for each row found.
        my $d = $dir->($E, 'many', join '', map { $job->("job$_", $_, '') . "\n" } 1 .. 300);
        my ($t, $reads, $decodes) = $tasks->($d, map { "job$_" } 271 .. 310);
        $E->is(scalar(grep { defined { @$_ }->{output_path} } @$t), 30, 'many: tasks with a record');
        $E->is($reads, 1, 'many: reads of jobs.jsonl for 40 tasks');
        $E->is($decodes, 30, 'many: decoded lines for 30 records');
        (undef, $reads) = $tasks->($d);
        $E->is($reads, 0, 'no task: jobs.jsonl is not read');
    },
};
