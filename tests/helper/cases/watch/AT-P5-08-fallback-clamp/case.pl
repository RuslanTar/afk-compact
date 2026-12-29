# AT-P5-08: with no mod `config_effective` row, the
# watcher's fallback thresholds equal the mod's clamp() (config.ts, plus the A3 window
# floor) for every window x `handoff_turn`. The table below is config.ts's arithmetic
# (native = window - 33,000; target = min(400,000, native - 100,000); nudge = min(600,000,
# native - 52,000), never below the target). On or off is a condition of its own, the one from before
# these points: reserve 52,000 + 64,000 with `halt`, 100,000 with `off`; off while floor(2/3 of
# min(600,000, native - reserve, floor(0.8 window))) is below 120,000. min_window: 329,000
# (`halt`), 313,000 (`off`).
# The constants come from the spec's `clamp` object when it has them (one shared source).
my @T = (
['halt', 100000, 67000, 15000, -33000, 1],
['halt', 200000, 167000, 115000, 67000, 1],
['halt', 312999, 279999, 227999, 179999, 1],
['halt', 313000, 280000, 228000, 180000, 1],
['halt', 328999, 295999, 243999, 195999, 1],
['halt', 329000, 296000, 244000, 196000, 0],
['halt', 350000, 317000, 265000, 217000, 0],
['halt', 400000, 367000, 315000, 267000, 0],
['halt', 500000, 467000, 415000, 367000, 0],
['halt', 532999, 499999, 447999, 399999, 0],
['halt', 533000, 500000, 448000, 400000, 0],
['halt', 700000, 667000, 600000, 400000, 0],
['halt', 800000, 767000, 600000, 400000, 0],
['halt', 1000000, 967000, 600000, 400000, 0],
['off' , 100000, 67000, 15000, -33000, 1],
['off' , 200000, 167000, 115000, 67000, 1],
['off' , 312999, 279999, 227999, 179999, 1],
['off' , 313000, 280000, 228000, 180000, 0],
['off' , 328999, 295999, 243999, 195999, 0],
['off' , 329000, 296000, 244000, 196000, 0],
['off' , 350000, 317000, 265000, 217000, 0],
['off' , 400000, 367000, 315000, 267000, 0],
['off' , 500000, 467000, 415000, 367000, 0],
['off' , 532999, 499999, 447999, 399999, 0],
['off' , 533000, 500000, 448000, 400000, 0],
['off' , 700000, 667000, 600000, 400000, 0],
['off' , 800000, 767000, 600000, 400000, 0],
['off' , 1000000, 967000, 600000, 400000, 0],
);
{
    steps => [],
    expect => sub {
        my ($E) = @_;
        require watch::rules;
        my $th = sub {
            my ($settings, $spec) = @_;
            my $ctx = watch::ctx::init({ sid => $T::SID, settings => $settings, spec => ($spec || {}),
                                         plugin_root => $E->var('PLUGIN'), now => $T::BASE });
            return watch::rules::thresholds($ctx, { by => {} });
        };
        for my $r (@T) {
            my ($ht, $w, $native, $soft, $target, $off) = @$r;
            my $t = $th->({ handoff_turn => $ht, native_window_tokens => $w });
            my $id = "$ht/$w";
            $E->ok((ref $t eq 'HASH' ? 1 : 0), "$id: thresholds") or next;
            $E->is($t->{min_window}, ($ht eq 'halt' ? 329000 : 313000), "$id: min_window");
            if ($off) {
                $E->ok(($t->{off} ? 1 : 0), "$id: plugin compactions off");
                $E->is($t->{why}, 'trigger-disabled-small-window', "$id: why");
                $E->is($t->{soft_max_raw}, $soft, "$id: soft_max_raw");
                $E->is($t->{target_raw}, $target, "$id: target_raw");
                $E->ok((!defined $t->{target} ? 1 : 0), "$id: no target when off");
            } else {
                $E->ok(($t->{off} ? 0 : 1), "$id: on");
                $E->is($t->{native}, $native, "$id: native");
                $E->is($t->{soft_max}, $soft, "$id: soft_max");
                $E->is($t->{target}, $target, "$id: target");
            }
        }
        # Below the floor counts as the floor (Claude Code reads it as 100,000).
        my $f = $th->({ native_window_tokens => 50000 });
        $E->is($f->{window}, 100000, 'window 50,000 counts as 100,000');
        $E->is($f->{soft_max_raw}, 15000, 'floor: raw soft_max as at 100,000');
        # Settings parsed as the mod parses them: ` Off ` folds to off; an unknown value is halt.
        $E->is($th->({ handoff_turn => ' Off ', native_window_tokens => 313000 })->{target}, 180000, "' Off ' folds to off");
        $E->ok(($th->({ handoff_turn => 'sometimes', native_window_tokens => 313000 })->{off} ? 1 : 0), "'sometimes' counts as halt");
        # The settings view the export reads spells the switch `false`, as /config stores it.
        for my $v ('off', 'false', ' False ') {
            my $s = watch::rules::fallback_thresholds({ handoff_turn => $v, handoff_turn_max_tokens => 64000, native_window_tokens => 320000,
                                                        compact_soft_max_tokens => 600000, compact_target_tokens => 400000 }, {});
            $E->is($s->{target}, 187000, "handoff_turn '$v': on at 320,000");
            $E->is($s->{soft_max}, 235000, "handoff_turn '$v': its nudge point");
        }
        # handoff_turn_max_tokens moves the reserve (clamped to 20,000..150,000 as the mod does).
        $E->is($th->({ handoff_turn_max_tokens => 150000, native_window_tokens => 1000000 })->{min_window}, 415000,
               'reserve 52,000 + 150,000: min_window 415,000');
        $E->is($th->({ handoff_turn_max_tokens => 900000, native_window_tokens => 1000000 })->{min_window}, 415000,
               'handoff_turn_max_tokens clamped to 150,000');
        $E->is($th->({ compact_target_tokens => 100000, native_window_tokens => 1000000 })->{min_window}, 329000,
               'target 100,000 counts as 120,000: min_window as with the default');
        $E->is($th->({ compact_target_tokens => 100000, native_window_tokens => 1000000 })->{target}, 120000, 'and the planned compaction at 120,000');
        $E->ok(($th->({ triggers => 'false', native_window_tokens => 1000000 })->{off} ? 1 : 0), 'triggers false: off');
        $E->ok((!defined $th->({}) ? 1 : 0), 'window unknown (0): no fallback thresholds');
        # The shared constants: a spec `clamp` object changes the result.
        my $s = $th->({ native_window_tokens => 1000000 }, { clamp => { native_offset => 40000, reserve_base => 60000 } });
        $E->is($s->{native}, 960000, 'spec clamp.native_offset 40,000 is read');
        $E->is($s->{min_window}, 344000, 'spec clamp.reserve_base 60,000 is read (180,000 + 40,000 + 124,000)');
        $E->is($th->({ native_window_tokens => 400000 }, { clamp => { target_room => 90000 } })->{target}, 277000, 'spec clamp.target_room is read');
        $E->is($th->({ native_window_tokens => 400000 }, { clamp => { nudge_room => 40000 } })->{soft_max}, 327000, 'spec clamp.nudge_room is read');
        $E->is($th->({ native_window_tokens => 1000000, compact_soft_max_tokens => 300000 })->{target}, 300000, 'a nudge point set below the target brings it down');
        $E->is($th->({ native_window_tokens => 400000, compact_soft_max_tokens => 300000 })->{target}, 267000, 'the window holds it lower still');
        $E->is($th->({ native_window_tokens => 1000000, compact_target_tokens => 700000 })->{target}, 700000, 'the default nudge point holds back no target');
        $E->is($th->({ native_window_tokens => 1000000, compact_soft_max_tokens => 110000 })->{min_window}, 'never', 'a nudge point under 180,000: off');
        my $b = $th->({ native_window_tokens => 1000000 }, { clamp => { native_offset => 'x', min_target => -1 } });
        $E->is($b->{native}, 967000, 'a non-numeric constant takes the built-in value');
        # The mod's config_effective row wins over the fallback: when it
        # says disabled, its thresholds are null and the _raw values are never taken as thresholds.
        my $cfg = sub {
            my ($row) = @_;
            my $ctx = watch::ctx::init({ sid => $T::SID, settings => { native_window_tokens => 1000000 }, spec => {},
                                         plugin_root => $E->var('PLUGIN'), now => $T::BASE });
            return watch::rules::thresholds($ctx, { by => { config_effective => [ $row ] } });
        };
        my $d = $cfg->({ ev => 'config_effective', window => 150000, native_trigger => 117000, soft_max => undef, target => undef,
                         soft_max_raw => -7000, target_raw => -4667, disabled => 'trigger-disabled-small-window',
                         small_window => 1, min_window => 'never' });
        $E->ok(($d->{off} ? 1 : 0), 'a disabled config_effective row: off, even with no triggers_off row');
        $E->is($d->{why}, 'trigger-disabled-small-window', 'its disabled reason');
        $E->ok((!defined $d->{target} && !defined $d->{soft_max} ? 1 : 0), 'no thresholds taken from the _raw values');
        my $on = $cfg->({ ev => 'config_effective', window => 1000000, native_trigger => 967000, soft_max => 600000, target => 400000,
                          soft_max_raw => 600000, target_raw => 400000, disabled => undef, small_window => 0, min_window => 329000 });
        $E->is($on->{target}, 400000, 'an enabled row gives its target');
        $E->ok(($on->{off} ? 0 : 1), 'and is on');
        # The window is read again in a load: the newest row decides, in both directions.
        my $two = sub {
            my $ctx = watch::ctx::init({ sid => $T::SID, settings => {}, spec => {}, plugin_root => $E->var('PLUGIN'), now => $T::BASE });
            return watch::rules::thresholds($ctx, { by => { config_effective => [@_], trigger_disabled_small_window => [ { ev => 'trigger_disabled_small_window' } ] } });
        };
        my $small = { ev => 'config_effective', window => 200000, native_trigger => 167000, soft_max => undef, target => undef, disabled => 'trigger-disabled-small-window' };
        my $large = { ev => 'config_effective', window => 1000000, native_trigger => 967000, soft_max => 600000, target => 400000, disabled => undef };
        $E->is($two->($small, $large)->{target}, 400000, 'a small window, then a large one: on');
        $E->ok(($two->($large, $small)->{off} ? 1 : 0), 'a large window, then a small one: off');
        $E->ok(($two->()->{off} ? 1 : 0), 'the small-window row alone: off');
        # So do the triggers: switched off, then on again in the same session, and the other way round.
        my $trig = sub {
            my $ctx = watch::ctx::init({ sid => $T::SID, settings => {}, spec => {}, plugin_root => $E->var('PLUGIN'), now => $T::BASE });
            return watch::rules::thresholds($ctx, { by => { config_effective => [@_], triggers_off => [ { ev => 'triggers_off' } ] } });
        };
        my $offrow = { %$large, soft_max => undef, target => undef, disabled => 'triggers-off' };
        $E->is($trig->($offrow, $large)->{target}, 400000, 'triggers off, then on: on');
        $E->is($trig->($large, $offrow)->{why}, 'triggers-off', 'triggers on, then off: off');
        $E->ok(($trig->()->{off} ? 1 : 0), 'the triggers_off row alone: off');
    },
};
