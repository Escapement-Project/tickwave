//! A clock's sessions, bursts and groups on synthetic wires.

mod common;

use common::*;
use escapement_tickwave_decode::contract::run as makes;
use escapement_tickwave_decode::{
    AnalysisId, Decimal, Host, Item, Measure, Setting, Source, Span, Status, Tick, Time,
};
use escapement_tickwave_decoders::clock;

/// A clock rising at each of `rises` and falling a tick later.
fn line(rises: &[Tick]) -> Wires {
    let edges = rises.iter().flat_map(|&r| [r, r + 1]).collect();
    Wires {
        lines: vec![Line {
            initial: false,
            edges,
            gaps: vec![],
        }],
        end: rises.last().map_or(0, |r| r + 100),
        reversed: false,
    }
}

/// Rises from tick 100: for each `(n, p)`, `n` periods of `p` ticks, the first of them `gap`
/// after the last rise before.
fn bursts(spec: &[(usize, Tick)], gap: Tick) -> Vec<Tick> {
    let mut rises = vec![];
    let mut at = 100;
    for (k, &(n, p)) in spec.iter().enumerate() {
        if k > 0 {
            at += gap;
        }
        rises.push(at);
        for _ in 0..n {
            at += p;
            rises.push(at);
        }
    }
    rises
}

/// The clock on `source`, not run yet.
fn clock_on(source: impl Source + 'static, settings: &[(&str, Setting)]) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let (def, input) = (clock::definition(), wire(source, None));
    let makes = makes::edges::<clock::Clock>();
    let a = add(&mut h, "clock", def, input, makes, settings);
    (h, a)
}

fn run_on(source: impl Source + 'static, settings: &[(&str, Setting)]) -> (Host, AnalysisId) {
    let (mut h, a) = clock_on(source, settings);
    h.run_until(|_| false).unwrap();
    assert_eq!((h.stopped(a), h.left_open(a).1), (None, 0));
    fits_its_rows(&h, a);
    (h, a)
}

fn run(rises: &[Tick], settings: &[(&str, Setting)]) -> (Host, AnalysisId) {
    run_on(line(rises), settings)
}

fn of(h: &Host, a: AnalysisId, kind: escapement_tickwave_decode::KindId) -> Vec<Item> {
    let mut items: Vec<Item> = (h.store(a).items().values())
        .filter(|i| i.id.kind == kind)
        .cloned()
        .collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

fn headings(h: &Host, a: AnalysisId, kind: escapement_tickwave_decode::KindId) -> Vec<String> {
    let schema = clock::schema();
    of(h, a, kind).iter().map(|i| schema.heading(i)).collect()
}

const GAP: Tick = 6_000;

#[test]
fn a_burst_of_eight_periods_or_more_joins_the_group_of_its_median_period() {
    let rises = bursts(&[(10, 33), (12, 53), (7, 20), (9, 33)], GAP);
    let (h, a) = run(&rises, &[]);
    // 19 periods at 33 ns and 12 at 53 of 31; the 7 at 20 ns are too few.
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 33 ns 61%, 53 ns 39% of the periods"]
    );
    assert_eq!(
        headings(&h, a, clock::EXAMPLE),
        [
            "Bursts at 33 ns: 33 ns 100% of their 19 periods",
            "Bursts at 53 ns: 53 ns 100% of their 12 periods",
        ]
    );
    let s = &of(&h, a, clock::SESSION)[0];
    assert_eq!((s.id.anchor, s.start), (100, 100), "from its first rise");
    assert_eq!(
        s.end,
        Some(rises[rises.len() - 1] + 1),
        "to one past its last"
    );
    let rises = bursts(&[(10, 33), (12, 53), (8, 20), (9, 33)], GAP);
    let (h, a) = run(&rises, &[]);
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 33 ns 49%, 53 ns 31%, 20 ns 21% of the periods"],
        "eight are enough"
    );
    // Four periods of 30 ns and four of 40: the median of an even count is the lower half of the
    // middle two's sum, 35 ns, so the burst is in one group with a burst of eight at 35.
    let mut rises = turns(100, 8, &[30, 40]);
    let last = *rises.last().unwrap();
    rises.extend(turns(last + GAP, 8, &[35]));
    let (h, a) = run(&rises, &[]);
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 35 ns 100% of the periods"]
    );
}

#[test]
fn a_gap_as_long_as_the_setting_ends_a_burst() {
    let two = |between: Tick| {
        let mut rises = bursts(&[(5, 33)], GAP);
        let last = *rises.last().unwrap();
        rises.extend((0..6).map(|k| last + between + 33 * k));
        let (h, a) = run(&rises, &[("gap", Setting::Time(Time::ns(5000)))]);
        headings(&h, a, clock::SESSION)
    };
    assert_eq!(two(5000), ["Clock session"], "two bursts of five");
    assert_eq!(
        two(4999),
        ["Bursts at 33 ns 100% of the periods"],
        "one of eleven"
    );
    let mut rises = bursts(&[(5, 33)], GAP);
    let last = *rises.last().unwrap();
    rises.extend((0..6).map(|k| last + 4999 + 33 * k));
    let (h, a) = run(&rises, &[]);
    assert_eq!(
        headings(&h, a, clock::EXAMPLE),
        ["Bursts at 33 ns: 33 ns 91%, 4999 ns 9% of their 11 periods"],
        "5 us by default"
    );
}

#[test]
fn an_example_is_the_first_run_of_32_periods_within_twice_the_median_up_to_64() {
    // Five periods of 100 ns then 35 of 33: the median is 33, and the run starts after the
    // five. A later burst of 100 periods at 33 has a run too, but the first is taken. A burst of
    // 100 at 53 ns has one of 64 periods.
    let mut rises = vec![100];
    for p in [100; 5].into_iter().chain([33; 35]) {
        rises.push(rises.last().unwrap() + p);
    }
    let first = rises.clone();
    let last = *rises.last().unwrap();
    rises.extend(
        bursts(&[(100, 33), (100, 53)], GAP)
            .iter()
            .map(|r| r - 100 + last + GAP),
    );
    let (h, a) = run(&rises, &[]);
    let ex = of(&h, a, clock::EXAMPLE);
    assert_eq!(ex.len(), 2);
    assert_eq!((ex[0].start, ex[0].end), (first[5], Some(first[40] + 1)));
    let fast = rises.len() - 101;
    assert_eq!(
        (ex[1].start, ex[1].end),
        (rises[fast], Some(rises[fast + 64] + 1))
    );
    assert_eq!(ex[0].id.anchor, ex[0].start);
    let schema = clock::schema();
    let kind = schema.kind(clock::EXAMPLE).unwrap();
    let m = kind.measure.as_ref().unwrap();
    assert_eq!((m.what, m.port.as_ref()), (Measure::Rate, "clock"));
    // A period of twice the median is within the run.
    let mut rises = vec![100];
    for p in [33; 20].into_iter().chain([66]).chain([33; 50]) {
        rises.push(rises.last().unwrap() + p);
    }
    let (h, a) = run(&rises, &[]);
    let ex = of(&h, a, clock::EXAMPLE);
    assert_eq!((ex[0].start, ex[0].end), (rises[0], Some(rises[64] + 1)));
    // With no run of 32, the group's longest burst's first 64 periods.
    let rises = bursts(&[(20, 33), (30, 33), (70, 100), (25, 33)], GAP);
    let (h, a) = run(&rises, &[]);
    let ex = of(&h, a, clock::EXAMPLE);
    let second = 21;
    assert_eq!(
        (ex[0].start, ex[0].end),
        (rises[second], Some(rises[second + 30] + 1))
    );
    // Of two bursts as long, the first.
    let rises = bursts(&[(30, 33), (30, 33)], GAP);
    let (h, a) = run(&rises, &[]);
    assert_eq!(of(&h, a, clock::EXAMPLE)[0].start, rises[0]);
}

#[test]
fn a_group_has_an_example_once_it_holds_the_share_setting_of_the_sessions_periods() {
    // 392 periods at 33 ns and 8 at 53: 2%.
    let rises = bursts(&[(98, 33), (98, 33), (98, 33), (98, 33), (8, 53)], GAP);
    let examples = |share: i64| {
        let (h, a) = run(&rises, &[("share", Setting::Int(share))]);
        (
            headings(&h, a, clock::SESSION),
            of(&h, a, clock::EXAMPLE).len(),
        )
    };
    let label = vec!["Bursts at 33 ns 98%, 53 ns 2% of the periods".to_string()];
    assert_eq!(examples(2), (label.clone(), 2));
    assert_eq!(examples(3), (label, 1));
    assert_eq!(examples(0).1, 2);
    // The label names the four largest groups of at least 1%.
    let rises = bursts(&[(792, 33), (8, 53)], GAP);
    let (h, a) = run(&rises, &[]);
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 33 ns 99%, 53 ns 1% of the periods"]
    );
    let rises = bursts(&[(800, 33), (8, 53)], GAP);
    let (h, a) = run(&rises, &[]);
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 33 ns 99% of the periods"]
    );
    let spec = [(40, 20), (30, 33), (20, 53), (20, 60), (10, 100)];
    let (h, a) = run(&bursts(&spec, GAP), &[]);
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 20 ns 33%, 33 ns 25%, 60 ns 17%, 53 ns 17% of the periods"]
    );
}

/// A share in hundredths of a percent compares exactly: 8 periods of 1,600 are 0.5%, which a share
/// of 0.5 takes and one of 0.51 doesn't. Each share's examples are as many as the groups a count of
/// the rises' periods puts at that share or above.
#[test]
fn a_share_with_places_compares_exactly_against_a_count_of_the_periods() {
    // 17 bursts at 33 ns, 1,592 periods in all, then one of 8 periods at 53 ns: 8 of 1,600.
    let mut spec = vec![(98, 33); 16];
    spec.push((24, 33));
    spec.push((8, 53));
    let rises = bursts(&spec, GAP);
    let decimal = |t: &str| Setting::Decimal(Decimal::parse(t).unwrap());
    let examples = |share: &str| {
        let (h, a) = run(&rises, &[("share", decimal(share))]);
        of(&h, a, clock::EXAMPLE).len()
    };
    // The periods counted by length, from the rises themselves: each burst's own.
    let mut periods: std::collections::BTreeMap<Tick, u64> = Default::default();
    for &(n, p) in &spec {
        *periods.entry(p).or_default() += n as u64;
    }
    let total: u64 = periods.values().sum();
    assert_eq!((periods[&33], periods[&53], total), (1_592, 8, 1_600));
    // The groups whose share of the periods, n / total, is at least the share, given in hundredths.
    let counted = |hundredths: u64| {
        (periods.values())
            .filter(|&&n| n * 100 * 100 >= hundredths * total)
            .count()
    };
    for (share, hundredths) in [
        ("0", 0),
        ("0.49", 49),
        ("0.5", 50),
        ("0.51", 51),
        ("2", 200),
    ] {
        assert_eq!(examples(share), counted(hundredths), "share {share}");
    }
    assert_eq!(examples("0.5"), 2, "8 of 1,600 is 0.5%");
    assert_eq!(examples("0.51"), 1);
    assert_eq!(examples("99.5"), 1, "1,592 of 1,600 is 99.5%");
    assert_eq!(examples("99.51"), 0);
    // A whole number given is the share it was: 2%.
    let (h, a) = run(&rises, &[("share", Setting::Int(2))]);
    assert_eq!(of(&h, a, clock::EXAMPLE).len(), 1);
}

#[test]
fn a_pause_longer_than_the_setting_starts_a_session() {
    let sessions = |pause: Tick| {
        let rises = bursts(&[(10, 33), (10, 33)], pause);
        let (h, a) = run(&rises, &[]);
        let s = of(&h, a, clock::SESSION);
        (s.iter().map(|i| i.id.anchor).collect::<Vec<_>>(), rises)
    };
    let (one, _) = sessions(20_000_000);
    assert_eq!(one, [100], "a pause as long as the setting");
    let (two, rises) = sessions(20_000_001);
    assert_eq!(two, [100, rises[11]], "one longer");
}

#[test]
fn lost_input_closes_its_session_incomplete() {
    let rises = bursts(&[(20, 33), (20, 33)], GAP);
    let mut w = line(&rises);
    let cut = rises[25] + 2;
    w.lines[0].gaps = vec![Span {
        start: cut,
        end: cut + 200,
    }];
    let (h, a) = run_on(w, &[]);
    let s = of(&h, a, clock::SESSION);
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].status, Some(Status::Incomplete(clock::GAP_CUT)));
    assert_eq!(s[0].end, Some(cut));
    let after = rises.iter().copied().find(|&r| r >= cut + 200).unwrap();
    assert_eq!(
        (s[1].id.anchor, s[1].status),
        (after, Some(Status::Complete))
    );
}

#[test]
fn reads_of_a_few_ticks_do_not_change_its_items() {
    let rises = bursts(&[(40, 33), (12, 53), (70, 20), (7, 20), (9, 33)], GAP);
    let items = |most| {
        let of = line(&rises);
        let (h, a) = run_on(Few { of, most }, &[]);
        all_items(&h, &[a])
    };
    let want = items(usize::MAX);
    for most in [1, 7, 100] {
        assert_eq!(items(most), want, "{most} ticks a read");
    }
}

#[test]
fn a_session_holds_at_most_4096_groups() {
    // Bursts of 8 periods, each burst's three nanoseconds longer than the one before's, so no two
    // groups are counted together.
    let spec: Vec<(usize, Tick)> = (0..4097).map(|k| (8, 10 + 3 * k)).collect();
    let settings = [
        ("share", Setting::Int(0)),
        ("gap", Setting::Time(Time::ms(1))),
    ];
    let (h, a) = run_on(line(&bursts(&spec, 2_000_000)), &settings);
    assert_eq!(of(&h, a, clock::EXAMPLE).len(), 4096, "the last joins none");
}

#[test]
fn a_session_counts_at_most_65536_period_lengths_together() {
    // 4096 bursts of 17 periods, every length different: past 65,536 lengths, a group counts a
    // length it has not seen as the nearest it has.
    let mut rises = vec![100];
    for k in 0..4096 {
        let at = *rises.last().unwrap() + 2_000_000;
        rises.push(at);
        for j in 0..17 {
            rises.push(rises.last().unwrap() + 20 + 17 * k + j);
        }
    }
    let settings = [
        ("share", Setting::Int(0)),
        ("gap", Setting::Time(Time::ms(1))),
    ];
    let (h, a) = run_on(line(&rises), &settings);
    let ex = headings(&h, a, clock::EXAMPLE);
    assert_eq!(ex.len(), 4096);
    // Lengths as common as each other: counted in pairs from the shortest, 20 and 21 ns as 21,
    // and pairs as common as each other listed longest first.
    assert_eq!(
        ex[0],
        "Bursts at 28 ns: 35 ns 12%, 33 ns 12%, 31 ns 12% of their 17 periods"
    );
    // 3,855 groups of 17 hold 65,535 lengths, and the next takes one.
    assert_eq!(ex[3854].matches('%').count(), 3);
    assert_eq!(
        ex[3855],
        "Bursts at 65563 ns: 65555 ns 100% of their 17 periods"
    );
    assert_eq!(
        ex[4095],
        "Bursts at 69643 ns: 69635 ns 100% of their 17 periods"
    );
}

#[test]
fn an_example_is_looked_for_among_a_bursts_first_4096_periods() {
    // Runs of 31 periods at 33 ns, each ended by one of 200, for 4,128 periods; then 100 at 33.
    // The first run of 32 ends past the burst's first 4,096 rises, so the example is the
    // burst's first 64.
    let mut rises = vec![100];
    for k in 0..4228 {
        let p = if k < 4128 && k % 32 == 31 { 200 } else { 33 };
        rises.push(rises.last().unwrap() + p);
    }
    let (h, a) = run(&rises, &[]);
    let ex = of(&h, a, clock::EXAMPLE);
    assert_eq!(ex.len(), 1);
    assert_eq!((ex[0].start, ex[0].end), (rises[0], Some(rises[64] + 1)));
}

/// The example of one burst of `periods`: how many of them come before it, and how many it holds.
fn example_of(periods: &[Tick]) -> (usize, usize) {
    let mut rises = vec![100];
    for p in periods {
        rises.push(rises.last().unwrap() + p);
    }
    let (h, a) = run(&rises, &[]);
    let ex = of(&h, a, clock::EXAMPLE);
    assert_eq!(ex.len(), 1);
    let at = |t: Tick| rises.iter().position(|&r| r == t).unwrap();
    let first = at(ex[0].start);
    (first, at(ex[0].end.unwrap() - 1) - first)
}

/// A run is 32 periods or more of at most twice the median. Where a burst has none, its example is
/// its first periods.
#[test]
fn a_run_is_32_periods_each_at_most_twice_the_median() {
    let burst = |n: usize, odd: Tick| {
        let mut run = vec![33; n];
        run[n / 2] = odd;
        [&[100; 5][..], &run, &[100]].concat()
    };
    assert_eq!(example_of(&burst(32, 33)), (5, 32));
    assert_eq!(example_of(&burst(31, 33)), (0, 37));
    assert_eq!(example_of(&burst(32, 66)), (5, 32));
    assert_eq!(example_of(&burst(32, 67)), (0, 38));
}

/// A run that ends at a burst's rise 4,096 is found, and one that ends at the next isn't.
#[test]
fn a_run_ends_within_a_bursts_first_4096_rises() {
    let burst = |before: usize| {
        let mut periods: Vec<Tick> = (0..before)
            .map(|k| if k % 32 == 31 { 200 } else { 33 })
            .collect();
        periods[before - 1] = 200;
        periods.extend([33; 32]);
        periods.push(200);
        periods
    };
    assert_eq!(example_of(&burst(4095 - 32)), (4095 - 32, 32));
    assert_eq!(example_of(&burst(4096 - 32)), (0, 64));
}

#[test]
fn a_burst_counts_at_most_65536_period_lengths() {
    // One burst: 65,536 periods each a different length from 70,000 ns, then 70,000 from 3 ns.
    // Past 65,536 lengths a new one counts as the nearest held, 70,000 ns, which is then the
    // median; counted whole, the median would be 67,770 ns.
    let mut rises = vec![100];
    for p in (70_000..135_536).chain(3..70_003) {
        rises.push(rises.last().unwrap() + p);
    }
    let settings = [("gap", Setting::Time(Time::ms(1)))];
    let (h, a) = run_on(line(&rises), &settings);
    assert_eq!(
        headings(&h, a, clock::EXAMPLE),
        ["Bursts at 70000 ns: 70000 ns 52%, 70002 ns 0%, 135535 ns 0% of their 135,536 periods"]
    );
}

/// A burst of `n` periods taking `lengths` in turn, from `at`; with its rises.
fn turns(at: Tick, n: usize, lengths: &[Tick]) -> Vec<Tick> {
    let mut rises = vec![at];
    for k in 0..n {
        rises.push(rises.last().unwrap() + lengths[k % lengths.len()]);
    }
    rises
}

#[test]
fn a_period_not_a_whole_number_of_ticks_reads_as_one_length() {
    // A 33.33 ns clock read each nanosecond: 33, 33, 34 in turn.
    let (h, a) = run(&turns(100, 48, &[33, 33, 34]), &[]);
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 33 ns 100% of the periods"]
    );
    assert_eq!(
        headings(&h, a, clock::EXAMPLE),
        ["Bursts at 33 ns: 33 ns 100% of their 48 periods"]
    );
}

#[test]
fn a_period_that_jitters_by_a_tick_reads_as_its_whole_number() {
    // 1000 ns, a tick either way now and then.
    let lengths = [1000, 1000, 999, 1000, 1000, 1000, 1001, 1000, 1000, 1000];
    let (h, a) = run(&turns(100, 40, &lengths), &[]);
    assert_eq!(
        headings(&h, a, clock::EXAMPLE),
        ["Bursts at 1000 ns: 1000 ns 100% of their 40 periods"]
    );
}

#[test]
fn clocks_two_or_three_ticks_apart_stay_apart() {
    // A clock of 33 and 34 ns, and one of 36 and 37 or of 35 and 36, as long.
    for (other, label) in [
        (
            [36, 36, 37],
            "Bursts at 36 ns 50%, 33 ns 50% of the periods",
        ),
        (
            [35, 35, 36],
            "Bursts at 35 ns 50%, 33 ns 50% of the periods",
        ),
    ] {
        let mut rises = turns(100, 30, &[33, 33, 34]);
        let last = *rises.last().unwrap();
        rises.extend(turns(last + GAP, 30, &other));
        let (h, a) = run(&rises, &[]);
        assert_eq!(headings(&h, a, clock::SESSION), [label], "{other:?}");
        assert_eq!(of(&h, a, clock::EXAMPLE).len(), 2, "{other:?}");
    }
}

#[test]
fn lengths_as_common_as_each_other_are_counted_from_the_shortest() {
    // Five periods each of 33, 34 and 35 ns: 33 and 34 together, as 34 (33.5 up), and 35 alone.
    let (h, a) = run(&turns(100, 15, &[33, 34, 35]), &[]);
    assert_eq!(
        headings(&h, a, clock::EXAMPLE),
        ["Bursts at 34 ns: 34 ns 67%, 35 ns 33% of their 15 periods"]
    );
}

#[test]
fn groups_whose_medians_are_a_tick_apart_are_one() {
    // Forty periods at 34 ns, then forty at 33, then forty at 100: the groups at 33 and 34 ns
    // are one of 80 periods, as 34 (33.5 up), with the earlier example, the one at 34.
    let mut rises = turns(100, 40, &[34]);
    let second = *rises.last().unwrap() + GAP;
    rises.extend(turns(second, 40, &[33]));
    let third = *rises.last().unwrap() + GAP;
    rises.extend(turns(third, 40, &[100]));
    let (h, a) = run(&rises, &[]);
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 34 ns 67%, 100 ns 33% of the periods"]
    );
    let ex = of(&h, a, clock::EXAMPLE);
    assert_eq!(ex.len(), 2);
    assert_eq!(ex[0].start, 100, "the earlier group's example");
    assert_eq!(
        clock::schema().heading(&ex[0]),
        "Bursts at 34 ns: 34 ns 100% of their 80 periods"
    );
}

#[test]
fn a_groups_period_is_its_most_common_lengths_mean_not_its_medians() {
    // Nine periods of 53 ns, a median of 53; then three of 53, six of 54 and four of 80, a median
    // of 54. The two are one group, whose medians' mean is 54 (53.59) and whose most common
    // lengths, 53 and 54 together, have a mean of 53 (53.33).
    let mut rises = turns(100, 9, &[53]);
    let last = *rises.last().unwrap();
    rises.extend(turns(
        last + GAP,
        13,
        &[53, 54, 54, 80, 53, 54, 54, 80, 53, 54, 54, 80, 80],
    ));
    let (h, a) = run(&rises, &[]);
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 53 ns 100% of the periods"]
    );
    assert_eq!(
        headings(&h, a, clock::EXAMPLE),
        ["Bursts at 53 ns: 53 ns 82%, 80 ns 18% of their 22 periods"]
    );
}

#[test]
fn a_group_whose_bursts_mix_lengths_is_written_as_their_median() {
    // Four periods of 33 ns, three of 40 and two of 80: the median is 40, and the most common
    // lengths, 33, lie more than a tick from it.
    let (h, a) = run(&turns(100, 9, &[33, 40, 33, 80, 33, 40, 33, 80, 40]), &[]);
    assert_eq!(
        headings(&h, a, clock::EXAMPLE),
        ["Bursts at 40 ns: 33 ns 44%, 40 ns 33%, 80 ns 22% of their 9 periods"]
    );
}

#[test]
fn a_median_of_half_a_tick_is_written_rounded_up() {
    // Four periods of 53 ns and four of 80: the median is 66.5 ns, written as 67.
    let (h, a) = run(&turns(100, 8, &[53, 80]), &[]);
    assert_eq!(
        headings(&h, a, clock::SESSION),
        ["Bursts at 67 ns 100% of the periods"]
    );
    assert_eq!(
        headings(&h, a, clock::EXAMPLE),
        ["Bursts at 67 ns: 80 ns 50%, 53 ns 50% of their 8 periods"]
    );
}

/// Two sessions 300 µs apart, past `PAUSE`, each with bursts in several groups and one long
/// enough to count its periods in a batch.
fn two_sessions() -> Wires {
    let mut rises = bursts(&[(10, 33), (12, 53), (7, 20), (9, 33), (4_200, 40)], GAP);
    let last = *rises.last().unwrap();
    rises.extend(
        bursts(&[(40, 25), (9, 60), (40, 25)], GAP)
            .iter()
            .map(|r| r + last + 300_000),
    );
    line(&rises)
}

/// A pause between rises that `two_sessions` passes once.
fn pause() -> (&'static str, Setting) {
    ("pause", Setting::Time(Time::us(100)))
}

/// Reads of a few ticks end steps mid-burst, among the periods a burst holds to count, and between
/// sessions.
#[test]
fn a_state_restored_at_any_step_decodes_the_rest_as_an_unbroken_run_does() {
    let w = two_sessions();
    let ns = |t: u64| Setting::Time(Time::ns(t));
    for settings in [
        vec![pause()],
        vec![pause(), ("gap", ns(1_000)), ("share", Setting::Int(10))],
    ] {
        let (want, a) = run_on(w.clone(), &settings);
        assert_eq!(of(&want, a, clock::SESSION).len(), 2);
        for (most, every) in [(3, 1), (50, 1), (50, 7), (256, 1)] {
            let few = Few {
                of: w.clone(),
                most,
            };
            let (mut got, a) = clock_on(few, &settings);
            let written = run_restored(&mut got, a, every);
            let case = format!("{most} ticks a read, every {every}, {settings:?}");
            assert_eq!(all_items(&got, &[a]), all_items(&want, &[a]), "{case}");
            assert!(written[0].len() > 4, "{case}: {}", written[0].len());
        }
    }
}

#[test]
fn a_cut_short_long_or_changed_state_is_refused_or_restores_without_a_panic() {
    let few = Few {
        of: two_sessions(),
        most: 50,
    };
    let (mut h, a) = clock_on(few, &[pause()]);
    let written = run_restored(&mut h, a, 1);
    let restorer = makes::edges::<clock::Clock>().restorer;
    refuses_broken_states(&restorer, h.settings(a), &written[0]);
}

#[test]
fn only_a_proven_pause_before_loss_or_eof_ends_a_clock_session() {
    use escapement_tickwave_decode::Cut::*;
    let rises = bursts(&[(10, 33)], 0);
    for boundary in [Gap, RecordingEnd] {
        for tail in [9999, 10000, 10001] {
            let at = rises.last().unwrap() + tail;
            let mut w = line(&rises);
            w.end = at;
            if boundary == Gap {
                w.end += 300;
                w.lines[0].gaps.push(Span {
                    start: at,
                    end: w.end,
                });
            }
            let (h, a) = run_on(
                Few { of: w, most: 3 },
                &[("pause", Setting::Time(Time::us(10)))],
            );
            let session = of(&h, a, clock::SESSION);
            assert_eq!(session.len(), 1);
            let proven = tail > 10000;
            assert_eq!(session[0].cut, (!proven).then_some(boundary));
            // A proven pause ends it just after its last rise, complete, wherever the input stops.
            // Short of one, a gap ends it at the loss, incomplete; the recording's end just after
            // its last rise.
            let last = rises.last().unwrap() + 1;
            let (end, status) = match boundary {
                Gap if !proven => (at, Status::Incomplete(clock::GAP_CUT)),
                _ => (last, Status::Complete),
            };
            assert_eq!(
                (session[0].end, session[0].status),
                (Some(end), Some(status)),
                "tail {tail}, {boundary:?}"
            );
        }
    }
}
