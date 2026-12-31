//! A digital channel worked out from an analog one's readings: high from the first at or over one
//! level until one at or under another.

use std::iter::Peekable;
use std::ops::Range;
use std::vec;

use escapement_tickwave_format::header::{AnalogCoding, Derived};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Digital, Gap, Grid, Levels, Recording, Samples,
};
use escapement_tickwave_format::samples::{Product, value_f64};

use crate::derive::{self, Derive};
use crate::shape::{input_mapping, own_span};

/// The two levels, `low` at most `high`.
#[derive(Clone, Copy, Debug)]
pub struct Thresholds {
    pub low: f64,
    pub high: f64,
}

impl Thresholds {
    /// The level a reading of `x` sets: None between the two, and for a NaN.
    pub fn reached(self, x: f64) -> Option<bool> {
        (x >= self.high || x <= self.low).then_some(x >= self.high)
    }

    /// The level a reading of `x` sets where `level`, the one before it, isn't that: an edge, unless
    /// `level` wasn't known.
    pub fn turned(self, level: Option<bool>, x: f64) -> Option<bool> {
        self.reached(x).filter(|&now| level != Some(now))
    }
}

/// The edges of an analog channel's readings, as source ticks.
pub struct Crossings {
    at: Thresholds,
    readings: Box<dyn Iterator<Item = f64> + Send>,
    /// The next reading's.
    index: u64,
    grid: Grid,
    run: Break,
    breaks: Peekable<vec::IntoIter<Break>>,
    end: i64,
    level: Option<bool>,
    /// Where the level stopped being known: past every tick while it is.
    since: i64,
    /// The last level that was known.
    last: Option<bool>,
    initial: bool,
    gaps: Vec<Gap>,
}

impl Crossings {
    /// Of `readings`, which `a` has the times of, in a channel that holds its source's ticks `span`.
    pub fn new(
        at: Thresholds,
        a: &Analog,
        readings: Box<dyn Iterator<Item = f64> + Send>,
        span: Range<i64>,
    ) -> Self {
        // The encoder refuses a channel with no grid.
        let grid = Grid::new(a.period, a.phase).unwrap_or(Grid::WHOLE);
        Self {
            at,
            readings,
            index: 0,
            grid,
            run: grid.first_run(a.first, 0),
            breaks: a.breaks.clone().into_iter().peekable(),
            end: span.end,
            level: None,
            since: span.start,
            last: None,
            initial: false,
            gaps: Vec::new(),
        }
    }

    /// Where the time of the last reading taken ends, or `cap` if that is sooner, in `1/d` ticks:
    /// past the tick the reading lies in.
    fn read_to(&self, cap: i128) -> i64 {
        let place = |index| self.grid.place(self.run, index);
        let last = self.grid.floor(place(self.index - 1));
        (self.grid.floor(place(self.index).min(cap))).max(last.saturating_add(1))
    }

    /// Reads the rest: the channel but for its edges, which are counted.
    pub fn count(mut self) -> Digital {
        let count = self.by_ref().count() as u64;
        Digital {
            initial: self.initial,
            end: match self.level {
                Some(_) => self.read_to(i128::from(self.end) * i128::from(self.grid.d())),
                None => self.since,
            },
            edges: Box::new(std::iter::empty()),
            count,
            gaps: self.gaps,
        }
    }
}

impl Iterator for Crossings {
    type Item = i64;

    fn next(&mut self) -> Option<i64> {
        loop {
            let x = self.readings.next()?;
            if let Some(run) = self.breaks.next_if(|b| b.index == self.index) {
                if self.level.take().is_some() {
                    self.since = self.read_to(self.grid.start(run));
                }
                self.run = run;
            }
            let index = self.index;
            self.index += 1;
            let Some(now) = self.at.turned(self.level, x) else {
                continue;
            };
            self.level = Some(now);
            let last = self.last.replace(now);
            let tick = self.grid.floor(self.grid.place(self.run, index));
            let since = std::mem::replace(&mut self.since, i64::MAX);
            if tick > since {
                self.gaps.push(Gap {
                    from: since,
                    to: tick,
                    level: now,
                });
                continue;
            }
            // A pause can end in the tick it began in, which leaves no gap to state.
            match (last, self.gaps.last_mut()) {
                (None, _) => self.initial = now,
                (Some(last), _) if last == now => {}
                // No edge may lie at a gap's end.
                (Some(_), Some(gap)) if gap.to == tick => gap.level = now,
                (Some(_), _) => return Some(tick),
            }
        }
    }
}

/// A digital channel to add to a recording, its edges counted.
pub(crate) struct Crossed {
    pub name: String,
    /// The stored channel it moves with: the one its levels are of, or the first that one is worked
    /// out from.
    pub from: String,
    levels: Levels,
    /// How the channel its levels are of is worked out, where it is.
    of: Option<Derived>,
    digital: Digital,
}

impl Crossed {
    /// Those of `asked` for over the recording `open` gives, which it opens again to read each.
    pub fn of<E: From<derive::Error>>(
        open: &dyn Fn() -> Result<Recording, E>,
        asked: &[Derive],
    ) -> Result<Vec<Self>, E> {
        if !asked.iter().any(Derive::is_digital) {
            return Ok(Vec::new());
        }
        let over = derive::digital(&open()?, asked)?;
        (over.into_iter())
            .map(|(name, levels, of)| {
                let from = of.as_ref().map_or(&levels.of, |d| &d.operands[0]).clone();
                let (_, crossings) = crossings(&levels, of.as_ref(), open()?);
                Ok(Self {
                    name,
                    from,
                    digital: crossings.count(),
                    levels,
                    of,
                })
            })
            .collect()
    }

    /// Whether it's read from the stored channel `name`.
    pub fn reads(&self, name: &str) -> bool {
        match &self.of {
            Some(d) => d.operands.iter().any(|o| o == name),
            None => self.levels.of == name,
        }
    }

    /// The channel, its edges read from `recording`: one more opened as those it was counted from.
    pub fn channel(&self, recording: Recording) -> Channel {
        let (from, edges) = crossings(&self.levels, self.of.as_ref(), recording);
        Channel {
            name: self.name.clone(),
            source_name: self.name.clone(),
            data: ChannelData::Digital(Digital {
                edges: Box::new(edges),
                gaps: self.digital.gaps.clone(),
                ..self.digital
            }),
            shaping: from.shaping.with_levels(Some(self.levels.clone())),
            source: from.source,
        }
    }
}

/// The edges that `levels` give of a channel of `recording`, or of the one `of` works out from its
/// channels, and the stored channel they lie with.
fn crossings(
    levels: &Levels,
    of: Option<&Derived>,
    mut recording: Recording,
) -> (Channel, Crossings) {
    const RESOLVED: &str = "`derive::digital` resolved it over this recording";
    let [a, b] = of
        .map_or(Some([&*levels.of; 2]), Derived::pair)
        .expect(RESOLVED);
    let find = |name| recording.channels.iter().position(|c| c.name == name);
    let (a, b) = (find(a).expect(RESOLVED), find(b).expect(RESOLVED));
    let channel = &recording.channels[a];
    let map = input_mapping(&recording, channel).unwrap_or(Mapping::IDENTITY);
    let (from, to) = own_span(&recording, channel, &map);
    let mut samples = |c: usize| {
        let ChannelData::Analog(a) = &mut recording.channels[c].data else {
            unreachable!("{RESOLVED}")
        };
        let taken = std::mem::replace(&mut a.samples, Samples::F64(Box::new(std::iter::empty())));
        let coding = taken
            .int_coding()
            .map_or(AnalogCoding::F64, AnalogCoding::Int);
        (coding, taken.into_samples())
    };
    let (coding, x) = samples(a);
    let (other, y) = if a == b {
        (coding, None)
    } else {
        let (c, y) = samples(b);
        (c, Some(y))
    };
    let rule = of.map(|d| Product::rule(d, coding, other).expect(RESOLVED));
    let readings: Box<dyn Iterator<Item = f64> + Send> = match (rule, y) {
        (None, _) => Box::new(x.map(move |x| value_f64(x, coding))),
        (Some(rule), None) => Box::new(x.map(move |x| rule.value(rule.sample(x, x)))),
        (Some(rule), Some(y)) => {
            Box::new(x.zip(y).map(move |(x, y)| rule.value(rule.sample(x, y))))
        }
    };
    let (low, high) = levels.figures().expect(RESOLVED);
    let channel = recording.channels.swap_remove(a);
    let ChannelData::Analog(times) = &channel.data else {
        unreachable!("{RESOLVED}")
    };
    let crossings = Crossings::new(Thresholds { low, high }, times, readings, from..to);
    (channel, crossings)
}
