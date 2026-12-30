//! Statistics against an oracle that walks every decoded sample.

use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Exact, IntCoding, Scale,
    SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{
    ChannelKind, ChannelStatistics, Recording, Resolution, Sum, Ticks, statistics_names, total_name,
};

mod common;
use common::{Oracle, Truth, bare, fixture, handed, kept_file, open, oracle, synth_cases};

fn same(got: &ChannelStatistics, want: &Truth, at: &str) {
    assert_eq!(
        (got.samples, got.measured, got.min, got.max),
        (want.samples, want.measured, want.min, want.max),
        "{at}"
    );
    match (got.sum, want.codes) {
        (Sum::Exact { codes_ticks, .. }, Some(codes)) => assert_eq!(codes_ticks, codes, "{at}"),
        (Sum::Float(s), None) => assert_eq!(s, want.float, "{at}"),
        (sum, codes) => panic!("{at}: {sum:?} against {codes:?}"),
    }
}

/// Every channel's statistics over each interval, against the oracle.
fn check(rec: &Recording, truth: &[Option<Oracle>], intervals: &[(i64, i64)]) {
    let cancel = AtomicBool::new(false);
    for &(a, b) in intervals {
        let s = rec.statistics(a..b, &cancel).unwrap();
        assert_eq!(s.channels.len(), truth.len());
        for (c, (got, want)) in s.channels.iter().zip(truth).enumerate() {
            match (got, want) {
                (Some(got), Some(o)) => same(got, &o.over(a, b), &format!("channel {c}, {a}..{b}")),
                (None, None) => {}
                _ => panic!("channel {c}: {got:?}"),
            }
        }
    }
}

/// Intervals around each of `ticks`, and some across the whole: one tick before to one after,
/// a period and a bucket's worth either side.
fn around(ticks: &[i64], length: i64) -> Vec<(i64, i64)> {
    let mut out = vec![
        (0, length),
        (-100, length + 100),
        (-50, 0),
        (length, length + 9),
    ];
    for &t in ticks {
        for d in [0, 1, 3, 9, 10, 11, 16, 17, 255, 4096, 70_000] {
            out.push((t - d, t + d + 1));
            out.push((t, t + d + 1));
            out.push((t - d, t));
        }
    }
    out
}

#[test]
fn the_synthetic_cases_against_every_sample() {
    let file = synth_cases(1 << 16);
    let rec = open(&file);
    let truth = oracle(&file);
    // Run ends, the zero-length last sample, the loss, the pause, the length, and bucket
    // boundaries at every level.
    let a = truth[0].as_ref().unwrap();
    let run_ends: Vec<i64> = [40_000, 65_000, 95_000, 145_000, 205_000, 325_000]
        .iter()
        .map(|&i: &usize| (a.samples[i - 1].0 / i128::try_from(a.per).unwrap()) as i64)
        .collect();
    let mut ticks = run_ends.clone();
    ticks.extend([1 << 12, 1 << 16, 3 << 20, 123_457, 1_000_003]);
    check(&rec, &truth, &around(&ticks, rec.length()));
    // And an interval of every width from every start, small.
    let mut small = Vec::new();
    for a in (run_ends[1] - 30)..(run_ends[1] + 30) {
        for w in 0..25 {
            small.push((a, a + w));
        }
    }
    check(&rec, &truth, &small);
}

/// A last sample is measured up to its channel's kept `to`, with every bucket before it read from
/// the overview; so an interval cut anywhere in it measures what its two parts do.
#[test]
fn a_last_sample_is_measured_to_the_kept_spans_end() {
    let file = kept_file();
    let rec = open(&file);
    let ticks = [
        2_990, 2_995, 3_015, 9_045, 19_980, 19_988, 23_431, 30_000, 30_003,
    ];
    check(&rec, &oracle(&file), &around(&ticks, rec.length()));

    let cancel = AtomicBool::new(false);
    let over = |a, b| {
        let s = rec.statistics(a..b, &cancel).unwrap().channels;
        s[1].clone().unwrap()
    };
    // V: 2,999 samples from tick 20, the last from 30,000 to 30,003.
    let whole = over(0, 40_000);
    assert_eq!(
        (whole.samples, whole.measured),
        (2_999, Ticks::whole(29_983))
    );
    for cut in 29_998..30_012 {
        let (a, b) = (over(0, cut).measured, over(cut, 40_000).measured);
        assert_eq!(a.units + b.units, 29_983, "cut at {cut}");
    }
}

#[test]
fn intervals_drawn_at_random() {
    let file = synth_cases(1 << 14);
    let rec = open(&file);
    let truth = oracle(&file);
    let length = rec.length();
    // xorshift, so a failure repeats.
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let intervals: Vec<(i64, i64)> = (0..300)
        .map(|_| {
            let a = (next() % (length as u64 + 200)) as i64 - 100;
            let w = (next() % (1 << (next() % 23))) as i64;
            (a, a + w)
        })
        .collect();
    check(&rec, &truth, &intervals);
}

#[test]
fn the_energy_fixtures_power_is_the_exact_sum_of_its_codes_products() {
    let file = fixture("energy.tickwave");
    let rec = open(&file);
    let truth = oracle(&file);
    let cancel = AtomicBool::new(false);
    let extent = rec.extent().unwrap();
    // P is channel 5: V, I, range, under_range, DIO0, then P. Its codes are I's nA times V's mV,
    // at 1/10^12 W.
    let (v, i) = (truth[0].as_ref().unwrap(), truth[1].as_ref().unwrap());
    let want: i128 = v
        .samples
        .iter()
        .zip(&i.samples)
        .map(|(v, i)| v.3.unwrap() * i.3.unwrap() * (v.1 - v.0))
        .sum();
    let s = rec.statistics(extent.clone(), &cancel).unwrap();
    let p = s.channels[5].as_ref().unwrap();
    let Sum::Exact {
        codes_ticks,
        scale,
        offset,
    } = p.sum
    else {
        panic!("{:?}", p.sum)
    };
    assert_eq!(codes_ticks, want);
    assert_eq!(
        (scale.num(), scale.den(), offset.num()),
        (1, 1_000_000_000_000, 0)
    );
    assert_eq!((p.samples, p.measured), (2600, Ticks::whole(2600 * 960)));
    // The capture lost 50 samples, and paused, last before its end: the extent's other ticks.
    assert_eq!(
        p.unmeasured(&extent, &extent),
        Ticks::whole(2_880_000 - 2600 * 960)
    );
    check(
        &rec,
        &truth,
        &around(
            &[959_040, 960_000, 1_008_000, 1_775_040, 2_000_000],
            rec.length(),
        ),
    );
}

#[test]
fn a_window_past_the_capture_counts_only_the_capture_as_unmeasured() {
    let rec = open(&fixture("energy.tickwave"));
    let cancel = AtomicBool::new(false);
    let extent = rec.extent().unwrap();
    // The last sample's time ends at 2,768,000, and the capture at 2,880,000.
    let past = 2_767_000..extent.end + 1_000_000;
    let s = rec.statistics(past.clone(), &cancel).unwrap();
    let v = s.channels[0].as_ref().unwrap();
    assert_eq!(v.measured, Ticks::whole(1000));
    assert_eq!(v.unmeasured(&past, &extent), Ticks::whole(112_000));
    let before = -500_000..500;
    let s = rec.statistics(before.clone(), &cancel).unwrap();
    assert_eq!(
        s.channels[0].as_ref().unwrap().unmeasured(&before, &extent),
        Ticks::whole(0)
    );
}

#[test]
fn a_mean_and_an_integral_from_the_exact_sum() {
    let rec = open(&fixture("energy.tickwave"));
    let cancel = AtomicBool::new(false);
    // The first sample alone: V 3.300 V for 960 ticks at 96 MHz, 10 us.
    let s = rec.statistics(0..960, &cancel).unwrap();
    let v = s.channels[0].as_ref().unwrap();
    assert_eq!((v.samples, v.measured), (1, Ticks::whole(960)));
    assert_eq!(v.mean(), Some(3.3));
    assert_eq!(v.integral(rec.timebase()), 3.3e-5);
    // Nothing measured, no mean.
    let s = rec.statistics(2_800_000..2_800_001, &cancel).unwrap();
    assert_eq!(s.channels[0].as_ref().unwrap().mean(), None);
}

/// energy's V and I over [957,120, 1,009,920): samples 997 to 999, whose time ends at 960,000 with
/// the loss, then 1,000 and 1,001 from 1,008,000, each 960 ticks, 10 us at 96 MHz. Worked by hand
/// from the example's rules: V's codes are 3286, 3287, 3285, 3301 and 3302 mV, 16,461 together,
/// and I's 1,750,243, 1,750,162, 1,750,081, 1,000,000 and 1,000,919 nA, 7,251,405.
#[test]
fn a_loss_inside_the_span_counts_in_neither_the_mean_nor_the_integral() {
    let rec = open(&fixture("energy.tickwave"));
    let never = AtomicBool::new(false);
    let over = |c, a, b| rec.channel_statistics(c, a..b, &never).unwrap();
    let v = over(0, 957_120, 1_009_920);
    assert_eq!((v.samples, v.measured), (5, Ticks::whole(4800)));
    assert_eq!((v.min, v.max), (Some(3.285), Some(3.302)));
    assert_eq!(v.mean(), Some(3.2922));
    assert_eq!(v.integral(rec.timebase()), 16.461e-5);
    let i = over(1, 957_120, 1_009_920);
    assert_eq!((i.min, i.max), (Some(1e-3), Some(1.750_243e-3)));
    assert_eq!(i.mean(), Some(1.450_281e-3));
    assert_eq!(i.integral(rec.timebase()), 7.251_405e-8);
    // To a tick inside the loss, which leaves the bucket holding sample 999 out: 3,286, 3,287 and
    // 3,285 mV.
    let v = over(0, 957_120, 961_000);
    assert_eq!((v.samples, v.measured), (3, Ticks::whole(2880)));
    assert_eq!(v.mean(), Some(3.286));
    // From the middle of sample 997, which weighs half: 16,461 less 1,643 mV over 4.5 samples.
    let v = over(0, 957_600, 1_009_920);
    assert_eq!((v.samples, v.measured), (5, Ticks::whole(4320)));
    assert_eq!(v.mean(), Some(14.818 / 4.5));
}

/// What a span takes is known with nothing read past the footer: every sample of a channel whose
/// overview keeps no sums or whose samples lie between ticks, and of any other, only what whole
/// buckets leave at the span's ends and its runs'. The statistics then ask for all they lack at
/// once, the index's pages and then the blocks.
#[test]
fn what_a_span_takes_is_known_before_any_of_it_is_read() {
    let file = synth_cases(1 << 12);
    let truth = oracle(&file);
    let length = open(&file).length();
    let never = AtomicBool::new(false);
    // Six runs, the finest buckets 16 ticks, a sample every 10.
    let ends = 7 * 2;
    for (a, b) in [(0, length), (12_345, 1_234_567), (100, 130)] {
        for (c, name) in [(0, "A"), (1, "B"), (2, "F"), (3, "G"), (5, "P")] {
            let at = format!("{name}, {a}..{b}");
            let want = truth[c].as_ref().unwrap().over(a, b);
            let (rec, held) = bare(&file);
            let (cost, rounds) = handed(&file, &held, || rec.statistics_cost(c, a..b));
            let cost = cost.unwrap();
            assert_eq!(rounds.len(), 0, "{at}: {rounds:?}");
            // One whose time is none is held, and counts in nothing.
            assert!(
                (want.samples..want.samples + 3).contains(&cost.held),
                "{at}: {cost:?}"
            );
            if name == "F" || name == "G" {
                assert_eq!(cost.read, cost.held, "{at}");
            } else {
                assert!(cost.read <= ends.min(cost.held), "{at}: {cost:?}");
            }
            let (got, rounds) = handed(&file, &held, || rec.channel_statistics(c, a..b, &never));
            same(&got.unwrap(), &want, &at);
            assert!(rounds.len() <= 2, "{at}: {} rounds", rounds.len());
        }
    }
}

/// A current's total over time is a charge and a power's an energy, under the prefix of its unit.
#[test]
fn a_total_keeps_the_prefix_of_its_unit() {
    for (unit, total) in [
        ("A", Some(("charge", "C"))),
        ("mA", Some(("charge", "mC"))),
        ("uA", Some(("charge", "uC"))),
        ("kW", Some(("energy", "kJ"))),
        ("mAh", None),
        ("mA/s", None),
        ("V", None),
        ("", None),
    ] {
        let got = total_name(unit);
        assert_eq!(got.as_ref().map(|(n, u)| (*n, &**u)), total, "{unit}");
    }
    assert_eq!(statistics_names("mW").1, "mJ");
    assert_eq!(statistics_names("mV").1, "mV·s");
}

/// A sensor's volts, 100 mV to a milliamp with 3 mV for none, as an `int` channel's millivolts and
/// as f32s: the amps' charge worked by hand, 0, 1 and 20 mA over 100 µs each.
#[test]
fn a_scaled_channel_has_the_charge_of_the_current_it_stands_for() {
    let ratio = |n, d| Exact::new(n, d).unwrap();
    let mv = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Some(ratio(1, 1000))));
    let volts = |name: &str, coding| {
        let period = Ratio::integer(100).unwrap();
        DeclaredChannel::new(
            name.into(),
            DeclaredKind::analog("V".into(), period, coding),
        )
    };
    let mhz = Ratio::integer(1_000_000).unwrap();
    let sensor = Scale::new(ratio(1, 100), ratio(3, 1000)).unwrap();
    let d = Declaration::new(
        mhz,
        vec![volts("VSENSE", mv), volts("COARSE", AnalogCoding::F32)],
        vec![SourceHeader::new(SourceFormat::Other("test".into()), mhz)],
    )
    .with_derived(vec![
        Derived::scale("I", "A", "VSENSE", sensor),
        Derived::scale("J", "A", "COARSE", sensor),
        Derived::multiply_scaled("P", "W", "VSENSE", "VSENSE", sensor),
    ]);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for c in 0..2 {
        w.run(c, 0, 0).unwrap();
    }
    for code in [3u64, 103, 2003] {
        w.sample(0, code).unwrap();
        w.sample(1, code as f32 / 1000.0).unwrap();
    }
    let mut file = w.take_output();
    file.extend(w.finish(300, &[], Finish::default()).unwrap().tail);

    let rec = open(&file);
    let never = AtomicBool::new(false);
    let i = rec.channel_statistics(2, 0..300, &never).unwrap();
    assert_eq!((i.samples, i.min, i.max), (3, Some(0.0), Some(0.02)));
    assert_eq!(i.mean(), Some(7e-3));
    assert_eq!(i.integral(rec.timebase()), 2.1e-6);
    let info = &rec.channels()[2];
    assert_eq!(info.kind, ChannelKind::Derived { operands: (0, 0) });
    assert_eq!(info.unavailable, None);
    let step = ratio(1, 100_000);
    let from = ratio(-3, 100_000);
    assert_eq!(
        info.resolution,
        Some(Resolution::Code {
            scale: step,
            offset: from
        })
    );
    // From f32s it comes within their rounding, and has no step to state.
    let j = rec.channel_statistics(3, 0..300, &never).unwrap();
    assert!(
        (j.integral(rec.timebase()) / 2.1e-6 - 1.0).abs() < 1e-6,
        "{j:?}"
    );
    assert_eq!(rec.channels()[3].resolution, None);
    // 3, 103 and 2003 mV by 0, 1 and 20 mA.
    let p = rec.channel_statistics(4, 0..300, &never).unwrap();
    let joules = (0.103 * 1e-3 + 2.003 * 20e-3) * 1e-4;
    assert!(
        (p.integral(rec.timebase()) / joules - 1.0).abs() < 1e-12,
        "{p:?}"
    );
}
