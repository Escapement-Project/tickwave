//! Moving and trimming channels at conversion (FORMAT.md, "Moved and trimmed channels"). A plan
//! takes each channel's offset and kept span in the source's time and works out where the
//! recording starts. Applied to a recording as a pass opens it, it cuts each channel as its items
//! stream through; the items keep their source ticks, and the move is the channel's `offset`.

use std::fmt;

use escapement_tickwave_format::annotations::{self, ExactTicks};
use escapement_tickwave_format::header::{Header, JSON_SAFE};
use escapement_tickwave_format::mapping::{Mapping, axis_ratio};
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Digital, Gap, Grid, Kept, Offset, Ratio, Recording,
    Shaping, Wrap,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{what} for {name:?}: the recording has no channel by that name; it has {has:?}")]
    NoChannel {
        what: &'static str,
        name: String,
        has: Vec<String>,
    },
    #[error("{name:?} is given {what} twice")]
    Twice { what: &'static str, name: String },
    #[error("{name}: {problem}")]
    Time { name: String, problem: String },
    #[error(
        "{name}: an offset of {time:?} is {ticks:.3} ticks, more than 0.01 of a tick off the grid"
    )]
    OffGrid {
        name: String,
        time: String,
        ticks: f64,
    },
    #[error("{name}: an offset of {ticks} ticks is past 2^53")]
    OffsetRange { name: String, ticks: i64 },
    #[error("{name}: kept {span}: its from must come before its to")]
    Backwards { name: String, span: Span },
    #[error("{name}: kept {span}, which leaves nothing of the capture's ticks 0 to {length}")]
    Outside {
        name: String,
        span: Span,
        length: i64,
    },
    #[error(
        "{name}: kept {span}; its first kept sample's phase gives a coarser grid than a later \
         run's phase needs, which a channel can't state"
    )]
    GridChanges { name: String, span: Span },
    #[error(
        "the recording's channels start {base} ticks into the source, but its source states an \
         origin of {origin}, not {}",
        -base
    )]
    Origin { origin: i64, base: i64 },
    #[error("the recording has {0} sources; a plan shapes a recording of one")]
    Sources(usize),
}

/// A kept span as given, in ticks, for a message: an end not given is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub from: Option<i64>,
    pub to: Option<i64>,
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.from, self.to) {
            (Some(from), Some(to)) => write!(f, "from tick {from} to {to}"),
            (Some(from), None) => write!(f, "from tick {from} to the end"),
            (None, Some(to)) => write!(f, "from the start to tick {to}"),
            (None, None) => f.write_str("whole"),
        }
    }
}

/// A part of a channel to keep, by the channel's name: from and to, each a time in the channel's
/// own source time, before its offset. None is an open end.
pub type Keep = (String, Option<String>, Option<String>);

/// A part to keep of every channel no `Keep` names, from and to as a `Keep` has them.
pub type KeepAll = (Option<String>, Option<String>);

/// Checks a time's syntax: a whole tick count, or a decimal with a unit (ANNOTATIONS.md, "Times"),
/// either with a leading `-`.
pub fn check_time(text: &str) -> Result<(), String> {
    exact(text, Ratio::ONE).map(drop)
}

/// The ticks a time counts, where it's a whole number with no unit.
pub fn bare_ticks(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

pub(crate) fn exact(text: &str, timebase: Ratio) -> Result<ExactTicks, String> {
    match bare_ticks(text) {
        Some(ticks) => Ok(ExactTicks {
            negative: ticks < 0,
            numerator: i128::from(ticks.unsigned_abs()),
            denominator: 1,
        }),
        None => annotations::exact_ticks(text.trim(), timebase),
    }
}

pub(crate) fn rounded(text: &str, exact: &ExactTicks) -> Result<i64, String> {
    exact
        .rounded()
        .ok_or_else(|| format!("{:?}: out of range", text.trim()))
}

/// Whether `exact` lies more than 0.01 of a tick from `tick`, its nearest: in whole numbers,
/// 100 × |numerator − |tick| × denominator| against the denominator.
pub(crate) fn off_grid(exact: &ExactTicks, tick: i64) -> bool {
    i128::from(tick.unsigned_abs())
        .checked_mul(exact.denominator)
        .and_then(|at| exact.numerator.checked_sub(at))
        .and_then(|off| off.unsigned_abs().checked_mul(100))
        .is_none_or(|off| off > exact.denominator.unsigned_abs())
}

/// The first tick at or past a time `exact` ticks after another axis's start, which lies `later`
/// ticks after this one's: a cut between two ticks keeps what the other axis shows past it.
fn first_past(exact: &ExactTicks, later: f64) -> Option<i64> {
    // A time this little past a tick is on it: one is written to within 0.01 of a tick, and `later`
    // is a difference of two f64 times.
    const ERROR: f64 = 0.02;
    let n = if exact.negative {
        -exact.numerator
    } else {
        exact.numerator
    };
    let whole = i64::try_from(n.div_euclid(exact.denominator)).ok()?;
    let part = n.rem_euclid(exact.denominator) as f64 / exact.denominator as f64;
    let past = (part + (later - later.floor()) - ERROR).ceil();
    whole
        .checked_add(later.floor() as i64)?
        .checked_add(past as i64)
}

/// Each channel's move and cut, and where the recording starts: everything a pass needs to shape
/// a recording as it opens it.
#[derive(Clone, Debug)]
pub struct Plan {
    channels: Vec<ChannelPlan>,
    /// The tick of the source's grid where the recording starts.
    base: i64,
    length: i64,
    source_length: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ChannelPlan {
    /// Ticks the channel moves, positive later.
    offset: i64,
    /// Where the channel is cut, in its own source ticks; None at an end not cut.
    from: Option<i64>,
    to: Option<i64>,
    /// An analog channel's samples kept: how many to skip, then how many to keep.
    samples: Option<(u64, u64)>,
    /// A cut digital channel's edges kept, once `Plan::count` has read them.
    edges: Option<u64>,
}

impl Plan {
    /// Resolves `offsets`, `keeps` and `keep_all` against `recording`: its channels' names and the
    /// sample rate its timebase gives the times. `keeps_begin_s` is where the keeps' times count
    /// from, as `convert::Settings` has it.
    pub fn new(
        recording: &Recording,
        offsets: &[(String, String)],
        keeps: &[Keep],
        keep_all: &KeepAll,
        keeps_begin_s: Option<f64>,
    ) -> Result<Self, Error> {
        let timebase = recording.timebase;
        // How many ticks past this recording's tick 0 the keeps' times count from.
        let keeps_later = keeps_begin_s.map(|from| {
            let begin = recording.sources.first().and_then(|s| s.begin_s);
            let rate = timebase.num() as f64 / timebase.den() as f64;
            (from - begin.unwrap_or(from)) * rate
        });
        let length = recording.length;
        let has = || recording.channels.iter().map(|c| c.name.clone()).collect();
        let find = |what, name: &str| {
            recording
                .channels
                .iter()
                .position(|c| c.name == name)
                .ok_or_else(|| Error::NoChannel {
                    what,
                    name: name.to_owned(),
                    has: has(),
                })
        };
        let time_error = |name: &str| {
            let name = name.to_owned();
            move |problem| Error::Time { name, problem }
        };
        let mut plans: Vec<ChannelPlan> = recording
            .channels
            .iter()
            .map(|c| ChannelPlan {
                samples: match &c.data {
                    ChannelData::Analog(a) => Some((0, a.count)),
                    ChannelData::Digital(_) => None,
                },
                ..ChannelPlan::default()
            })
            .collect();

        let mut seen = vec![false; plans.len()];
        for (name, time) in offsets {
            let c = find("an offset", name)?;
            if std::mem::replace(&mut seen[c], true) {
                return Err(Error::Twice {
                    what: "an offset",
                    name: name.clone(),
                });
            }
            let exact = exact(time, timebase).map_err(time_error(name))?;
            let ticks = rounded(time, &exact).map_err(time_error(name))?;
            if off_grid(&exact, ticks) {
                let ticks = exact.numerator as f64 / exact.denominator as f64;
                return Err(Error::OffGrid {
                    name: name.clone(),
                    time: time.clone(),
                    ticks: if exact.negative { -ticks } else { ticks },
                });
            }
            if ticks.unsigned_abs() >= JSON_SAFE {
                return Err(Error::OffsetRange {
                    name: name.clone(),
                    ticks,
                });
            }
            plans[c].offset = ticks;
        }

        let mut cut = |c: usize, from: &Option<String>, to: &Option<String>| {
            let name = &recording.channels[c].name;
            let tick = |time: &Option<String>| {
                let ticks = |t: &str| {
                    let e = exact(t, timebase)?;
                    match keeps_later {
                        None => rounded(t, &e),
                        Some(later) => first_past(&e, later)
                            .ok_or_else(|| format!("{:?}: out of range", t.trim())),
                    }
                };
                time.as_deref()
                    .map(ticks)
                    .transpose()
                    .map_err(time_error(name))
            };
            let span = Span {
                from: tick(from)?,
                to: tick(to)?,
            };
            if let Span {
                from: Some(f),
                to: Some(t),
            } = span
                && f >= t
            {
                return Err(Error::Backwards {
                    name: name.clone(),
                    span,
                });
            }
            // An end outside the capture cuts nothing there.
            let from = span.from.filter(|&f| f > 0);
            let to = span.to.filter(|&t| t < length);
            if from.unwrap_or(0) >= to.unwrap_or(length) {
                return Err(Error::Outside {
                    name: name.clone(),
                    span,
                    length,
                });
            }
            let plan = &mut plans[c];
            (plan.from, plan.to) = (from, to);
            if let ChannelData::Analog(a) = &recording.channels[c].data {
                let cut = AnalogCut::new(a, from, to.unwrap_or(length)).ok_or_else(|| {
                    Error::GridChanges {
                        name: name.clone(),
                        span,
                    }
                })?;
                plan.from = cut.from;
                plan.samples = Some((cut.skip, cut.keep));
            }
            Ok(())
        };
        let mut seen = vec![false; recording.channels.len()];
        for (name, from, to) in keeps {
            let c = find("a keep", name)?;
            if std::mem::replace(&mut seen[c], true) {
                return Err(Error::Twice {
                    what: "a keep",
                    name: name.clone(),
                });
            }
            cut(c, from, to)?;
        }
        let (from, to) = keep_all;
        if from.is_some() || to.is_some() {
            for c in (0..seen.len()).filter(|&c| !seen[c]) {
                cut(c, from, to)?;
            }
        }

        // Each channel's data starts at its cut, or the source's start, and ends at its cut, or
        // the source's length.
        let base = plans
            .iter()
            .map(|p| p.from.unwrap_or(0) + p.offset)
            .min()
            .unwrap_or(0);
        let shaped_length = plans
            .iter()
            .map(|p| p.to.unwrap_or(length) + p.offset - base)
            .max()
            .unwrap_or(length);
        Ok(Self {
            channels: plans,
            base,
            length: shaped_length,
            source_length: length,
        })
    }

    /// The plan that made the recording `header` describes from `source`, read back from its
    /// channels' `offset` and `kept`, both in the source's ticks, and its source's `origin`
    /// (FORMAT.md, "Times"): what `tickwave verify` checks a shaped recording through.
    /// `source`'s channels carry the recording's names. Call `count` before applying it to a
    /// recording whose digital channels it cuts.
    pub fn of_header(source: &Recording, header: &Header) -> Result<Self, Error> {
        let [only] = header.sources.as_slice() else {
            return Err(Error::Sources(header.sources.len()));
        };
        let origin = only.origin;
        let mut offsets = Vec::new();
        let mut keeps = Vec::new();
        for c in &header.channels {
            let offset = c.shaping.offset.as_ref().map_or(0, |o| o.ticks);
            if offset != 0 {
                offsets.push((c.name.clone(), offset.to_string()));
            }
            if let Some(kept) = c.shaping.kept {
                keeps.push((
                    c.name.clone(),
                    Some(kept.from.to_string()),
                    Some(kept.to.to_string()),
                ));
            }
        }
        let plan = Self::new(source, &offsets, &keeps, &KeepAll::default(), None)?;
        if plan.base != -origin {
            return Err(Error::Origin {
                origin,
                base: plan.base,
            });
        }
        Ok(plan)
    }

    /// The tick of the source's grid where the recording starts: 0 unless a channel moved or was
    /// cut.
    pub fn base(&self) -> i64 {
        self.base
    }

    /// Whether the plan moves and cuts nothing.
    pub fn is_whole(&self) -> bool {
        self.channels
            .iter()
            .all(|p| p.offset == 0 && p.from.is_none() && p.to.is_none())
    }

    /// Whether the plan cuts a digital channel, whose edges kept `count` must read before the
    /// plan applies.
    pub fn cuts_edges(&self) -> bool {
        self.channels
            .iter()
            .any(|p| p.samples.is_none() && (p.from.is_some() || p.to.is_some()))
    }

    /// Reads `recording`, the source the plan was made from, for each cut digital channel's
    /// edges in its kept span: the count the encoder holds the channel to.
    pub fn count(&mut self, recording: Recording) {
        for (p, c) in self.channels.iter_mut().zip(recording.channels) {
            if let (ChannelData::Digital(d), None, true) =
                (c.data, p.samples, p.from.is_some() || p.to.is_some())
            {
                let (from, to) = (p.from.unwrap_or(i64::MIN), p.to.unwrap_or(i64::MAX));
                p.edges = Some(d.edges.filter(|t| (from..to).contains(t)).count() as u64);
            }
        }
    }

    /// `recording`, which must be the source the plan was made from, moved and cut: its items keep
    /// their source ticks, cut as they are read. A digital channel cut at its start reads its
    /// edges up to the cut here, for its level there. A plan that cuts a digital channel must have
    /// counted it.
    pub fn apply(&self, recording: Recording) -> Recording {
        if self.is_whole() {
            return recording;
        }
        assert_eq!(
            (recording.length, recording.channels.len()),
            (self.source_length, self.channels.len()),
            "a plan applies to the source it was made from"
        );
        let Recording {
            timebase,
            length,
            channels,
            derived,
            mut sources,
        } = recording;
        // The recording starts `base` ticks into the source's grid: the source's tick 0 lies
        // `base` before it. Its own time at its tick 0, `begin_s`, stays.
        for source in &mut sources {
            source.origin -= self.base;
        }
        let channels = channels
            .into_iter()
            .zip(&self.channels)
            .map(|(c, p)| p.apply(c, length))
            .collect();
        Recording {
            timebase,
            length: self.length,
            channels,
            derived,
            sources,
        }
    }
}

/// A channel's mapping on its recording's axis.
pub(crate) fn input_mapping(r: &Recording, c: &Channel) -> Option<Mapping> {
    let source = r.sources.get(c.source as usize)?;
    let m = axis_ratio(
        source.stretch.unwrap_or(Ratio::ONE),
        r.timebase,
        source.timebase,
    )?;
    Some(Mapping::new(
        source.origin,
        c.shaping.offset.as_ref().map_or(0, |o| o.ticks),
        m,
    ))
}

/// A channel's own span, in its source's ticks: its `kept`, or, where it states none, from the source
/// tick at its recording's start to the one at its end.
pub(crate) fn own_span(r: &Recording, c: &Channel, map: &Mapping) -> (i64, i64) {
    c.shaping.kept.map_or_else(
        || (map.first_at(0), map.first_at(r.length)),
        |k| (k.from, k.to),
    )
}

impl ChannelPlan {
    /// The channel moved and cut. Once anything in the recording is, every channel states its
    /// kept span, so a reader can tell the ticks outside a channel's source data from ticks the
    /// instrument lost. `length` is the source's.
    fn apply(&self, channel: Channel, length: i64) -> Channel {
        let cut = self.from.is_some() || self.to.is_some();
        let (from, to) = (self.from.unwrap_or(0), self.to.unwrap_or(length));
        let shaping = Shaping::default()
            .with_offset((self.offset != 0).then(|| Offset::new(self.offset, Offset::DELAY.into())))
            .with_kept(Some(Kept { from, to }))
            .with_levels(channel.shaping.levels);
        let data = if !cut {
            channel.data
        } else {
            match channel.data {
                ChannelData::Digital(d) => {
                    let count = self
                        .edges
                        .expect("a plan counts what it cuts before it applies");
                    ChannelData::Digital(digital(d, from, to, count))
                }
                ChannelData::Analog(a) => {
                    let samples = self.samples.expect("an analog channel's plan");
                    ChannelData::Analog(analog(a, (from, to), self.to.is_some(), samples))
                }
            }
        };
        Channel {
            data,
            shaping,
            ..channel
        }
    }
}

/// A digital channel kept at source ticks `from..to`, `count` edges there (FORMAT.md, "Moved and
/// trimmed channels"): it starts at `from`, its level there the one just before it, and it keeps
/// every edge in its span, one at `from` included. A gap the cut lies in starts the channel with a
/// gap from `from`. Its items keep their ticks.
pub(crate) fn digital(d: Digital, from: i64, to: i64, count: u64) -> Digital {
    let Digital {
        initial,
        end,
        edges,
        gaps,
        ..
    } = d;
    let mut edges = edges.peekable();
    let mut level = initial;
    // The level just before `from`: every edge before it, and every gap end at or before it. No
    // edge lies in a gap's `from..=to`, so the edges before a gap all come before its `from`.
    let mut next = 0;
    for g in gaps.iter().take_while(|g| g.to <= from) {
        while edges.next_if(|&t| t < g.from).is_some() {
            level = !level;
        }
        level = g.level;
        next += 1;
    }
    while edges.next_if(|&t| t < from).is_some() {
        level = !level;
    }
    let rest = gaps[next..]
        .iter()
        .take_while(|g| g.from < to)
        .map(|g| Gap {
            from: g.from.max(from),
            to: g.to,
            level: g.level,
        });
    // A gap that reaches the end ends what is known at its `from`, as a writer has it.
    let mut known = end.min(to).max(from);
    let mut kept = Vec::new();
    for g in rest {
        if g.to >= known {
            known = known.min(g.from);
            break;
        }
        kept.push(g);
    }
    let unknown_at_start = known == from || kept.first().is_some_and(|g| g.from == from);
    Digital {
        initial: level && !unknown_at_start,
        end: known,
        edges: Box::new(edges.take_while(move |&t| t < to)),
        count,
        gaps: kept,
    }
}

/// An analog channel's grid; a whole one for a grid no header allows, which the writer refuses.
fn grid_of(a: &Analog) -> Grid {
    Grid::new(a.period, a.phase).unwrap_or(Grid::WHOLE)
}

/// Where an analog channel with its first `skip` samples left out and the next `keep` kept starts,
/// with the breaks it keeps: its first kept sample's place as a whole tick and a phase, and each
/// later run's phase on the grid that phase gives. None where a later run's phase is finer than that
/// grid holds (FORMAT.md, "Header": a channel's grid follows from its phase and period).
fn cut_start(a: &Analog, skip: u64, keep: u64) -> Option<(i64, Option<Ratio>, Vec<Break>)> {
    let grid = grid_of(a);
    let (first, f) = grid.split(grid.sample_place(a.first, &a.breaks, skip));
    let phase = Ratio::new(u64::from(f), grid.d()).map(Ratio::lowest);
    let new = Grid::new(a.period, phase)?;
    // The new grid divides the old one: a break's phase in its units is a whole number of the
    // new ones, or the cut can't be stated.
    let scale = grid.d() / new.d();
    let breaks = a
        .breaks
        .iter()
        .filter(|b| b.index > skip && b.index - skip < keep)
        .map(|b| {
            (u64::from(b.phase) % scale == 0).then_some(Break {
                index: b.index - skip,
                phase: b.phase / scale as u32,
                ..*b
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some((first, phase, breaks))
}

/// How many of the samples lost before an analog channel's first and after its last it states, kept
/// at source ticks `from..to`: those whose whole time lies in the span (FORMAT.md, "Moved and trimmed
/// channels"), since the recording can start at `from` or end at `to`. Where `to` isn't cut, but the
/// source's own end, the last of them can end a fraction of a tick past it: the source ends at a
/// whole tick, which a sample's time needn't.
pub(crate) fn losses_held(a: &Analog, from: i64, to: i64, end_cut: bool) -> (u64, u64) {
    let grid = grid_of(a);
    let at = |tick: i64| i128::from(tick) * i128::from(grid.d());
    // Whole periods in `units`; none where the samples reach past the span's end.
    let periods = |units: i128| u128::try_from(units).unwrap_or(0) / grid.step();
    let held = |lost: u64, units: i128| {
        u64::try_from(periods(units)).map_or(lost, |whole| lost.min(whole))
    };
    let first = grid.start(grid.first_run(a.first, 0));
    let after_last = lost_end(a, 0);
    let end = at(to) + if end_cut { 0 } else { i128::from(grid.d()) - 1 };
    (
        held(a.lost_before, first - at(from)),
        held(a.lost_after, end - after_last),
    )
}

/// Where `lost` samples after an analog channel's last end, in units of its grid.
pub(crate) fn lost_end(a: &Analog, lost: u64) -> i128 {
    let grid = grid_of(a);
    let last = grid.run_of(a.first, &a.breaks, a.count.saturating_sub(1));
    grid.place(last, a.count.saturating_add(lost))
}

/// `a` stating the losses `losses_held` gives.
pub(crate) fn hold_losses(mut a: Analog, from: i64, to: i64, end_cut: bool) -> Analog {
    (a.lost_before, a.lost_after) = losses_held(&a, from, to, end_cut);
    a
}

/// An analog channel kept at source ticks `from..to`, where its first `skip` samples are left out
/// and the next `keep` kept. Every kept sample keeps its place (FORMAT.md, "Moved and trimmed
/// channels"): a cut inside a run starts the first run at the first kept sample's place, its whole
/// tick as `first` and the rest as its phase. `AnalogCut::new` has checked that the cut can be
/// stated. `end_cut` says whether `to` is the cut's or the source's own end.
pub(crate) fn analog(
    a: Analog,
    (from, to): (i64, i64),
    end_cut: bool,
    (skip, keep): (u64, u64),
) -> Analog {
    let a = hold_losses(a, from, to, end_cut);
    let end = skip + keep;
    let (first, phase, breaks) = if keep == 0 {
        (0, None, Vec::new())
    } else {
        cut_start(&a, skip, keep).expect("a cut AnalogCut::new checked")
    };
    /// Skips `0` samples, then keeps `1`.
    struct Cut(u64, u64);
    impl Wrap for Cut {
        fn wrap<T: Send + 'static>(
            self,
            mut samples: Box<dyn Iterator<Item = T> + Send>,
        ) -> Box<dyn Iterator<Item = T> + Send> {
            // Counted in u64: a usize is 32 bits in the browser.
            let Cut(mut to_skip, mut to_keep) = self;
            Box::new(std::iter::from_fn(move || {
                while to_skip > 0 {
                    to_skip -= 1;
                    samples.next()?;
                }
                to_keep = to_keep.checked_sub(1)?;
                samples.next()
            }))
        }
    }
    Analog {
        unit: a.unit,
        first,
        phase,
        period: a.period,
        count: keep,
        breaks,
        significant: a.significant,
        samples: a.samples.map(Cut(skip, keep)),
        // With no sample kept there is no run to place a lost one on.
        lost_before: if skip == 0 && keep > 0 {
            a.lost_before
        } else {
            0
        },
        lost_after: if end == a.count && keep > 0 {
            a.lost_after
        } else {
            0
        },
    }
}

/// Where an analog channel kept at ticks `from..to` keeps its samples.
pub(crate) struct AnalogCut {
    pub(crate) skip: u64,
    pub(crate) keep: u64,
    /// The cut's start, `from`, as given: no sample moves.
    pub(crate) from: Option<i64>,
}

impl AnalogCut {
    /// Every sample whose place lies in `from..to` is kept. None where the first kept sample's
    /// phase gives a grid too coarse for a later kept run's phase.
    pub(crate) fn new(a: &Analog, from: Option<i64>, to: i64) -> Option<Self> {
        let grid = grid_of(a);
        let runs = runs(a, grid);
        let end = first_at(&runs, grid, to);
        let skip = from.map_or(0, |f| first_at(&runs, grid, f)).min(end);
        if skip < end && skip > 0 {
            cut_start(a, skip, end - skip)?;
        }
        Some(Self {
            skip,
            keep: end - skip,
            from,
        })
    }
}

/// An analog channel's runs: each one, and its sample count.
fn runs(a: &Analog, grid: Grid) -> Vec<(Break, u64)> {
    let starts: Vec<Break> = std::iter::once(grid.first_run(a.first, a.lost_before))
        .chain(a.breaks.iter().copied())
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(i, &run)| {
            let next = starts.get(i + 1).map_or(a.count, |s| s.index);
            (run, next - run.index)
        })
        .collect()
}

/// The first sample whose place lies at or after source tick `tick`; the count when every sample
/// lies before it. Places never fall from one sample to the next.
fn first_at(runs: &[(Break, u64)], grid: Grid, tick: i64) -> u64 {
    let at = i128::from(tick) * i128::from(grid.d());
    for &(run, len) in runs {
        // place(k) = start + k × step ≥ at from k = ceil((at − start) / step).
        let k = match at - grid.start(run) {
            ..=0 => 0,
            after => (after as u128).div_ceil(grid.step()),
        };
        if k < u128::from(len) {
            return run.index + k as u64;
        }
    }
    runs.last().map_or(0, |(r, len)| r.index + len)
}
