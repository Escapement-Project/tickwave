//! The figure beside each row of a list, where an analog channel stands beside them: what it reads
//! as the row starts, or one of its statistics over the row's stretch; and of a charge, an energy or an
//! integral, what all the rows come to together, and which come to the most and the least.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::pairs::Pair;
use escapement_tickwave_view::runs::{Runs, index_at_or_after};
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::spans::known_spans;
use escapement_tickwave_view::{ChannelKind, Error, Recording, statistics_names};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

/// What the figure is called that a channel reads where the row starts.
pub const STARTS: Marked = tr_mark!("as it starts");

/// The most rows listed by what they come to.
pub const LISTED: usize = 10_000;

/// The most samples read one by one for a row's figure: the page's `SAMPLES_AT_MOST`.
pub const SAMPLES_AT_MOST: u64 = 4_000_000;

/// A figure of a channel over a stretch of time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    Least,
    Most,
    Mean,
    /// The charge of a current, the energy of a power, the integral of anything else.
    Total,
}

impl Figure {
    pub const ALL: [Self; 4] = [Self::Least, Self::Most, Self::Mean, Self::Total];

    /// What it is called, of values in `unit`.
    pub fn word(self, unit: &str) -> &'static str {
        match self {
            Self::Least => tr!("least"),
            Self::Most => tr!("most"),
            Self::Mean => tr!("mean"),
            Self::Total => {
                let ([.., total], _) = statistics_names(unit);
                of(total)
            }
        }
    }

    /// The one called `word`, of values in `unit`.
    pub fn of(word: &str, unit: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.word(unit) == word)
    }

    /// It over `span` of channel `c`, as `Recording::channel_statistics` has it: None where no sample
    /// counts there. Over a span that takes more than `at_most` samples read one by one it reads none,
    /// and is infinite.
    pub fn over(
        self,
        rec: &Recording,
        c: usize,
        span: Range<i64>,
        at_most: u64,
        cancel: &AtomicBool,
    ) -> Result<Option<f64>, Error> {
        if rec.statistics_cost(c, span.clone())?.read > at_most {
            return Ok(Some(f64::INFINITY));
        }
        let s = rec.channel_statistics(c, span, cancel)?;
        if s.samples == 0 {
            return Ok(None);
        }
        Ok(match self {
            Self::Least => s.min,
            Self::Most => s.max,
            Self::Mean => s.mean(),
            Self::Total => Some(s.integral(rec.timebase())),
        })
    }
}

/// Where on `rec`'s axis channel `c` has what the recording holds of it that Save writes with the
/// channels shaped as `shape` has them: a figure over what of a stretch lies there is that recording's,
/// a sample placed between two ticks to within one. A wire cut in a gap is known from the gap's end,
/// or up to its start. Nowhere for a channel worked out from two that aren't moved and trimmed alike,
/// which that recording doesn't have.
pub fn kept(rec: &Recording, shape: &[ChannelShape], c: usize) -> Result<Range<i64>, Error> {
    const ALL: Range<i64> = i64::MIN..i64::MAX;
    if shape.is_empty() {
        return Ok(ALL);
    }
    let saved = rec.shaped(shape)?;
    let by = |c| shape.iter().find(|s| s.channel == c).map_or(0, |s| s.by);
    let kind = &rec.channels().get(c).ok_or(Error::NoChannel(c))?.kind;
    let trim = match *kind {
        ChannelKind::Derived { operands: (a, b) } => {
            if (by(a), saved.trim(a)) != (by(b), saved.trim(b)) {
                return Ok(0..0);
            }
            saved.trim(a)
        }
        _ => saved.trim(c),
    };
    let Some(trim) = trim else { return Ok(ALL) };
    let map = rec.mapping(c)?;
    let to = map.axis_saturating(trim.end);
    if matches!(kind, ChannelKind::Digital) {
        let known = known_spans(&rec.known(c)?, map.axis_saturating(trim.start), to);
        let ends = known.first().zip(known.last());
        return Ok(ends.map_or(0..0, |(first, last)| first.start..last.end));
    }
    // The sample before the first kept is cut whole, though its time reaches past the cut.
    let runs = rec.runs(c)?;
    let own = Runs {
        map: Mapping::IDENTITY,
        ..runs
    };
    let first = index_at_or_after(&own, trim.start as f64);
    if first == runs.count {
        return Ok(0..0);
    }
    let units = runs.grid.sample_place(runs.first, runs.breaks, first);
    let back = Mapping::new(0, -map.offset(), map.m()).axis_place(-units, runs.grid.d());
    let from = back.map_or(i64::MAX, |t| map.origin().saturating_sub(t));
    Ok(from..to)
}

/// What the two ends of an order by the total of values in `unit` are called: "most charge" and
/// "least charge".
pub fn order_names(unit: &str) -> [String; 2] {
    let ([.., total], _) = statistics_names(unit);
    let ends = match total {
        "integral" => [tr!("largest integral"), tr!("smallest integral")],
        "charge" => [tr!("most charge"), tr!("least charge")],
        _ => [tr!("most energy"), tr!("least energy")],
    };
    ends.map(str::to_owned)
}

/// What a channel comes to over many stretches, taken one after another.
#[derive(Clone, Debug, Default)]
pub struct Totals {
    sum: Option<f64>,
    most: Vec<(f64, Pair)>,
    least: Vec<(f64, Pair)>,
    /// Those with no figure, which stand after the others in either order.
    none: Vec<Pair>,
}

impl Totals {
    /// Takes in `of`, whose total is `total` as `Figure::over` gives it.
    pub fn take(&mut self, of: Pair, total: Option<f64>) {
        if let Some(x) = total {
            *self.sum.get_or_insert(0.0) += x;
        }
        let Some(x) = total.filter(|x| x.is_finite()) else {
            if self.none.len() < LISTED {
                self.none.push(of);
            }
            return;
        };
        for (listed, most) in [(&mut self.most, true), (&mut self.least, false)] {
            listed.push((x, of));
            // Those there is no room for go now and then, not one at a time.
            if listed.len() > 2 * LISTED {
                settle(listed, most);
            }
        }
    }

    /// All of them together: None where none has a figure, and not finite where one of them took too
    /// many samples to read.
    pub fn sum(&self) -> Option<f64> {
        self.sum
    }

    /// The `LISTED` that come to the most, the most first, or to the least; of equal ones the earliest
    /// first.
    pub fn listed(&mut self, most: bool) -> impl Iterator<Item = Pair> {
        let listed = if most {
            &mut self.most
        } else {
            &mut self.least
        };
        settle(listed, most);
        let figured = listed.iter().map(|&(_, p)| p);
        figured.chain(self.none.iter().copied()).take(LISTED)
    }
}

fn settle(listed: &mut Vec<(f64, Pair)>, most: bool) {
    listed.sort_unstable_by(|(x, a), (y, b)| {
        let by = if most { y.total_cmp(x) } else { x.total_cmp(y) };
        by.then(a.from.cmp(&b.from))
    });
    listed.truncate(LISTED);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use escapement_tickwave_format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Exact, IntCoding,
        SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::{Gap, Ratio};
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
    use escapement_tickwave_view::Cache;

    use super::*;

    static NEVER: AtomicBool = AtomicBool::new(false);

    /// Two channels at 1 kHz, a tick each: `I`, 0 to 9 mA in codes of 1 mA, and `F`, the same in
    /// amperes as floats.
    fn ramp() -> Recording {
        let timebase = Ratio::integer(1000).unwrap();
        let codes = AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 1000)));
        let channels = [("I", codes), ("F", AnalogCoding::F32)].map(|(name, coding)| {
            DeclaredChannel::new(
                name.into(),
                DeclaredKind::analog("A".into(), Ratio::ONE, coding),
            )
            .with_source_name(name.into())
        });
        let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
        let d = Declaration::new(timebase, channels.into(), vec![source]);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        let mut file = w.take_output();
        w.run(0, 0, 0).unwrap();
        w.run(1, 0, 0).unwrap();
        for mv in 0..10u64 {
            w.sample(0, mv).unwrap();
            w.sample(1, mv as f32 / 1000.0).unwrap();
        }
        file.extend(w.take_output());
        file.extend(w.finish(20, &[], Finish::default()).unwrap().tail);
        Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap()
    }

    /// V, I and their product P, 1 to 8 every two and a half ticks from 0, and a wire D, which isn't
    /// known from 9 to 12.
    fn power() -> Recording {
        let timebase = Ratio::integer(1000).unwrap();
        let every = Ratio::new(5, 2).unwrap();
        let analog = |name: &str| {
            let codes = AnalogCoding::Int(IntCoding::new(16, false));
            let kind = DeclaredKind::analog(name.into(), every, codes);
            DeclaredChannel::new(name.into(), kind).with_source_name(name.into())
        };
        let wire = DeclaredChannel::new("D".into(), DeclaredKind::digital(false));
        let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
        let d = Declaration::new(timebase, vec![analog("V"), analog("I"), wire], vec![source])
            .with_derived(vec![Derived::multiply("P", "W", "V", "I")]);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        let mut file = w.take_output();
        for c in 0..2 {
            w.run(c, 0, 0).unwrap();
            for v in 1..=8u64 {
                w.sample(c, v).unwrap();
            }
        }
        let (from, to, level) = (9, 12, false);
        w.gap(2, Gap { from, to, level }).unwrap();
        file.extend(w.take_output());
        file.extend(w.finish(20, &[20], Finish::default()).unwrap().tail);
        Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap()
    }

    #[test]
    fn a_figure_is_over_the_samples_save_keeps_alone() {
        const ALL: Range<i64> = i64::MIN..i64::MAX;
        let rec = power();
        let [v, i, d, p] = [0, 1, 2, 3];
        let shape = |channel, by, keep| ChannelShape { channel, by, keep };
        // The sample at 5 lasts until 7.5, and the first at 6 or later is that one at 7.5.
        let (cut, left) = (Some(6..18), 8..18);
        for (what, shape, c, want) in [
            ("as it is", vec![], v, ALL),
            ("moved", vec![shape(v, 3, None)], v, ALL),
            ("trimmed", vec![shape(v, 0, cut.clone())], v, left.clone()),
            ("on a sample", vec![shape(v, 0, Some(5..18))], v, 5..18),
            ("another", vec![shape(v, 0, cut.clone())], i, ALL),
            ("no sample", vec![shape(v, 0, Some(18..20))], v, 0..0),
            ("a wire", vec![shape(d, 0, cut.clone())], d, 6..18),
            ("up to a gap", vec![shape(d, 5, Some(6..10))], d, 6..9),
            ("from a gap", vec![shape(d, 0, Some(10..18))], d, 12..18),
            ("a gap", vec![shape(d, 0, Some(9..12))], d, 0..0),
            ("one factor", vec![shape(i, 0, cut.clone())], p, 0..0),
            ("one moved", vec![shape(i, 3, None)], p, 0..0),
            (
                "both",
                vec![shape(v, 3, cut.clone()), shape(i, 3, cut.clone())],
                p,
                left.clone(),
            ),
        ] {
            assert_eq!(kept(&rec, &shape, c).unwrap(), want, "{what}");
        }
        // It lies where `rec` has the channel, whether that is moved yet or not.
        let moved = rec.moved(&[(v, 100)]).unwrap();
        let shape = [shape(v, 100, cut)];
        assert_eq!(kept(&moved, &shape, v).unwrap(), 108..118);
        let over = |rec, span| Figure::Least.over(rec, v, span, 100, &NEVER).unwrap();
        assert_eq!(over(&rec, 6..18), Some(3.0));
        assert_eq!(over(&rec, 8..18), Some(4.0));
        assert_eq!(over(&moved, 108..118), Some(4.0));
    }

    fn pair(from: i64) -> Pair {
        Pair {
            from,
            to: from + 1,
            ticks: 1,
        }
    }

    #[test]
    fn a_figure_is_over_the_stretch_alone() {
        let rec = ramp();
        let over = |figure: Figure, span| figure.over(&rec, 0, span, 100, &NEVER).unwrap();
        // 2, 3 and 4 mA for a millisecond each.
        let figures = Figure::ALL.map(|f| over(f, 2..5).unwrap());
        for (got, want) in figures.into_iter().zip([0.002, 0.004, 0.003, 9e-6]) {
            assert!((got - want).abs() < 1e-12, "{got} for {want}");
        }
        for span in [3..3, 12..15] {
            assert_eq!(over(Figure::Total, span.clone()), None, "{span:?}");
        }
    }

    #[test]
    fn a_stretch_of_too_many_samples_is_left_unread_and_has_no_sum() {
        let rec = ramp();
        let total = |at_most| {
            let got = Figure::Total.over(&rec, 1, 0..10, at_most, &NEVER);
            got.unwrap().unwrap()
        };
        assert!((total(10) - 45e-6).abs() < 1e-10);
        assert_eq!(total(9), f64::INFINITY);
        let mut all = Totals::default();
        all.take(pair(0), Some(1.0));
        all.take(pair(1), Some(f64::INFINITY));
        all.take(pair(2), Some(-3.0));
        assert!(!all.sum().unwrap().is_finite());
    }

    #[test]
    fn a_total_is_called_by_its_unit() {
        let called = |unit| (Figure::Total.word(unit), order_names(unit)[0].clone());
        assert_eq!(called("mA"), ("charge", "most charge".into()));
        assert_eq!(called("W"), ("energy", "most energy".into()));
        assert_eq!(called("V"), ("integral", "largest integral".into()));
    }

    #[test]
    fn the_most_and_the_least_are_listed_out_of_all_and_those_with_none_last() {
        let mut all = Totals::default();
        assert_eq!(all.sum(), None);
        let n = 3 * LISTED as i64;
        // Each value comes twice, the later ones in between the earlier.
        for k in 0..n {
            all.take(pair(k), Some((k * 7919 % (n / 2)) as f64));
        }
        assert_eq!(all.sum(), Some((n / 2 * (n / 2 - 1)) as f64));
        let value = |p: &Pair| p.from * 7919 % (n / 2);
        for most in [true, false] {
            let got: Vec<Pair> = all.listed(most).collect();
            let mut want: Vec<Pair> = (0..n).map(pair).collect();
            want.sort_by_key(|p| (if most { -value(p) } else { value(p) }, p.from));
            want.truncate(LISTED);
            assert_eq!(got, want, "most: {most}");
        }
        let mut few = Totals::default();
        for (k, total) in [None, Some(2.0), Some(f64::INFINITY), Some(5.0)]
            .into_iter()
            .enumerate()
        {
            few.take(pair(k as i64), total);
        }
        let from = |most, few: &mut Totals| few.listed(most).map(|p| p.from).collect::<Vec<_>>();
        assert_eq!(from(true, &mut few), [3, 1, 0, 2]);
        assert_eq!(from(false, &mut few), [1, 3, 0, 2]);
    }
}
