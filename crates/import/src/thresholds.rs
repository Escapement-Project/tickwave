//! A digital channel worked out from an analog one's readings, by the rule
//! `escapement_tickwave_look::thresholds` has.

use std::ops::Range;
use std::vec;

use escapement_tickwave_format::header::{AnalogCoding, Derived};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Digital, Gap, Grid, Levels, Recording, Samples,
};
use escapement_tickwave_format::samples::{Product, value_f64};
use escapement_tickwave_look::thresholds::{Level, Thresholds, Turn, time_ends};

use crate::derive::{self, Derive};
use crate::shape::{input_mapping, own_span};

/// The edges of an analog channel's readings, as source ticks.
pub struct Crossings {
    readings: Box<dyn Iterator<Item = f64> + Send>,
    /// The next reading's.
    index: u64,
    grid: Grid,
    run: Break,
    breaks: vec::IntoIter<Break>,
    end: i64,
    level: Level,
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
            readings,
            index: 0,
            grid,
            run: grid.first_run(a.first, 0),
            breaks: a.breaks.clone().into_iter(),
            end: span.end,
            level: Level::new(at, None, span.start),
            initial: false,
            gaps: Vec::new(),
        }
    }

    /// Reads the rest: the channel but for its edges, which are counted.
    pub fn count(mut self) -> Digital {
        let count = self.by_ref().count() as u64;
        let end = i128::from(self.end) * i128::from(self.grid.d());
        self.level
            .stops(|| time_ends(self.grid, self.run, self.index, end));
        Digital {
            initial: self.initial,
            end: self.level.since(),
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
            if let Some(&run) = self.breaks.as_slice().first()
                && run.index == self.index
            {
                self.breaks.next();
                let start = self.grid.start(run);
                (self.level).stops(|| time_ends(self.grid, self.run, self.index, start));
                self.run = run;
            }
            let index = self.index;
            self.index += 1;
            let place = || self.grid.floor(self.grid.place(self.run, index));
            let Some((level, tick, turn)) = self.level.reads(x, place) else {
                continue;
            };
            match (turn, self.gaps.last_mut()) {
                (Turn::Edge, _) => return Some(tick),
                (Turn::Known { since }, _) if since < tick => self.gaps.push(Gap {
                    from: since,
                    to: tick,
                    level,
                }),
                // No edge may lie at a gap's end.
                (Turn::Instead, Some(gap)) => gap.level = level,
                (Turn::Instead | Turn::Known { .. }, _) => self.initial = level,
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
