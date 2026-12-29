//! The rules for what differs between two recordings.
//!
//! What is seen a few times in a recording doesn't show how much it varies by itself, so it has to change
//! by more than a tenth to be a difference. What is seen often does show it, and has to change by more
//! than that, and by more than a clock's rate moves from one run to the next.

use super::against::{
    APART, AnalogBurstsDiffer, Axis, BurstsDiffer, Compared, Earlier, Edges, Event, Held, Kept,
    Lengths, NotCompared, Pair, What, begins, common, digital, events, few,
};
use super::answer::{
    Analog, AnalogBursts, Answer, Asked, BUSY, Channel, Counts, Digital, Does, Follows, Level,
    NotLooked, Odd, Reading, Unlike, around,
};
use crate::question::{Class, Span, Ticks, factor};

/// By how much something seen `OFTEN` times in both has to change, of the larger.
const DRIFT: f64 = 0.005;
const OFTEN: u64 = 10;
/// By how much a level has to change, where it doesn't vary as much.
const LEVELS: f64 = 0.02;
/// The share of its samples a channel has at a level, for its absence in the other to say something.
const KEPT: f64 = 0.2;
/// The share of a follower's edges that a lag is of. A few come after a pause, whenever that ends.
const LAG: f64 = 1.0 / 3.0;
/// Two edges may each lie a tick from where they read. This is a hair more than both, as seconds are no
/// whole numbers.
const TICKS: f64 = 2.01;

/// What two recordings are compared by.
pub struct Sides<'a> {
    /// Each one's channels, over all of it.
    pub whole: Pair<&'a [Channel]>,
    /// What `look` answers of the stretch that is compared.
    pub answer: Pair<&'a Answer>,
    pub stretch: Pair<Span>,
    pub axis: Axis,
    pub asked: &'a Asked,
    /// Whether a part was asked for.
    pub window: bool,
}

/// What was found so far.
#[derive(Default)]
pub struct Found {
    pub differ: Vec<Compared>,
    pub alike: Vec<Compared>,
    pub not_compared: Vec<NotCompared>,
}

impl Found {
    fn differs(&mut self, what: What, see: Option<Pair<Span>>) {
        let by = None;
        self.differ.push(Compared { what, by, see });
    }

    /// Something that is a number in both, `by` so much apart.
    fn measured(&mut self, differs: bool, what: What, by: f64, see: Option<Pair<Span>>) {
        let by = Some(by);
        match differs {
            true => self.differ.push(Compared { what, by, see }),
            // There's nothing to go and see.
            false => self.alike.push(Compared {
                what,
                by,
                see: None,
            }),
        }
    }
}

impl What {
    /// The most telling first. That nobody answers comes before how much there is on the bus.
    fn rank(&self) -> u8 {
        match self {
            What::Interval { .. } => 0,
            What::Edges { .. } => 1,
            What::Reading { .. } => 2,
            What::Length { .. } => 3,
            What::Bursts(_) | What::AnalogBursts(_) => 4,
            What::Level { .. } => 5,
            What::Lag { .. } => 6,
            What::PicksUp { .. } => 7,
            What::Unlike { .. } => 8,
        }
    }
}

impl Sides<'_> {
    pub fn compare(&self) -> Found {
        let mut found = Found::default();
        self.intervals(&mut found);
        for (name, of) in common(self.answer.map(|a| &a.channels[..])) {
            self.channel(name, of, &mut found);
        }
        self.readings(&mut found);
        self.follows(&mut found);
        self.unlike(&mut found);
        // What changed by a little comes last, whatever it is.
        found.differ.sort_by(|a, b| {
            let little = |c: &Compared| c.by.is_some_and(|by| by < APART);
            let by = |c: &Compared| c.by.unwrap_or(1.0);
            let first = (little(a), a.what.rank()).cmp(&(little(b), b.what.rank()));
            first.then(by(b).total_cmp(&by(a)))
        });
        let by = |c: &Compared| c.by.unwrap_or(0.0);
        found.alike.sort_by(|a, b| by(b).total_cmp(&by(a)));
        // Where one has no busy lines, none were tried on it.
        let Pair { recording, against } = self.answer.map(|a| &a.not_looked_at);
        let tried = recording.iter().chain(against).find_map(|n| match n {
            NotLooked::OnlyProtocols { tried } => Some(tried.clone()),
            _ => None,
        });
        if let Some(tried) = tried {
            (found.not_compared).push(NotCompared::OnlyProtocols { tried });
        }
        found
    }

    /// Whether both have the channel `name`.
    fn have(&self, name: &str) -> bool {
        self.answer
            .all(|a| a.channels.iter().any(|c| c.name == name))
    }

    /// A stretch of both `around` a span of the one asked about.
    fn see(&self, span: Span, by: f64) -> Option<Pair<Span>> {
        let here = around(span, by, self.stretch.recording);
        let [start, end] = self.stretch.against;
        let there = [self.axis.there(here[0])?, self.axis.there(here[1])?];
        let there = there.map(|t| t.clamp(start, end));
        (here[0] < here[1] && there[0] < there[1]).then_some(Pair::new(here, there))
    }

    /// `see` for a span of the other.
    fn see_there(&self, [from, to]: Span, by: f64) -> Option<Pair<Span>> {
        self.see([self.axis.here(from)?, self.axis.here(to)?], by)
    }

    /// Where a channel's first burst is, or its first edge, in the first of the two that has one.
    fn first(&self, d: Pair<&Digital>) -> Option<Pair<Span>> {
        let place = |d: &Digital| {
            let span = match &d.bursts {
                Some(b) => b.kinds.first()?.first,
                None => [d.first_edges.first()?.at; 2],
            };
            let commonest = d.lengths.all.iter().max_by_key(|c| c.count);
            Some((span, commonest.map_or(0.0, |c| 20.0 * c.median.0)))
        };
        match place(d.recording) {
            Some((span, by)) => self.see(span, by),
            None => place(d.against).and_then(|(span, by)| self.see_there(span, by)),
        }
    }

    // ---- Times ----

    /// How long it is from the edge before to each edge that both have.
    fn intervals(&self, found: &mut Found) {
        if self.axis.there(0).is_none() {
            return;
        }
        let events = events(self.whole, self.axis.length);
        let is_asked =
            |e: &Event| self.asked.channels.is_empty() || self.asked.channels.contains(&e.channel);
        let [start, end] = self.asked.span;
        // Which of them came at another time than those before them would have it.
        let mut moved = vec![false; events.len()];
        for (k, to) in events.iter().enumerate().skip(1) {
            // Held to the edge before it, or, where that has moved itself, to the last that hasn't.
            let steady = (0..k).rev().find(|&j| !moved[j]).unwrap_or(0);
            let near = |&j: &usize| self.interval(&events[j], to).1 <= APART;
            let from = [k - 1, steady].into_iter().find(near);
            moved[k] = from.is_none();
            let from = &events[from.unwrap_or(k - 1)];
            let within = !self.window || (start..end).contains(&to.at.recording);
            if !within || !is_asked(to) {
                continue;
            }
            let (lasts, by) = self.interval(from, to);
            let or_from = moved[k].then(|| self.earlier(&events[..k], to)).flatten();
            let ends = [from, to].map(|e| {
                let there = self.axis.here(e.at.against).unwrap_or(e.at.recording);
                [e.at.recording.min(there), e.at.recording.max(there)]
            });
            let span = [ends[0][0].min(ends[1][0]), ends[0][1].max(ends[1][1])];
            let what = What::Interval {
                from: from.clone(),
                to: to.clone(),
                lasts,
                or_from,
            };
            found.measured(moved[k], what, by, self.see(span, 0.0));
        }
    }

    /// How long it is from one edge to another in each, and how far apart that is of the larger: nothing
    /// where it's no more than the ticks they're read to.
    fn interval(&self, from: &Event, to: &Event) -> (Pair<Ticks>, f64) {
        let ticks = to.at.zip(from.at);
        let ticks = ticks.map(|(to, from)| to.saturating_sub(from) as f64);
        let seconds = self.axis.seconds(ticks);
        let step = |e: &Event| self.axis.seconds(e.source_tick.map(factor)).most();
        let sure = seconds.off() > TICKS * step(from).max(step(to));
        (ticks.map(Ticks), if sure { seconds.by() } else { 0.0 })
    }

    /// The edge of `before` that `to` keeps its distance from far better than from the last of them.
    fn earlier(&self, before: &[Event], to: &Event) -> Option<Earlier> {
        let off = |from: &Event| {
            let (lasts, _) = self.interval(from, to);
            self.axis.seconds(lasts.map(|t| t.0)).off()
        };
        let (last, rest) = before.split_last()?;
        let nearest = (rest.iter()).min_by(|a, b| off(a).total_cmp(&off(b)))?;
        let (lasts, by) = self.interval(nearest, to);
        (by <= APART && off(nearest) <= off(last) / 2.0).then(|| Earlier {
            from: nearest.clone(),
            lasts,
        })
    }

    // ---- Channels ----

    fn channel(&self, name: &str, of: Pair<&Channel>, found: &mut Found) {
        let channel = name.to_owned();
        if of.any(|c| c.unknown.count > 0) {
            let unknown = of.map(|c| c.unknown.clone());
            let channel = channel.clone();
            (found.not_compared).push(NotCompared::NotRecorded { channel, unknown });
        }
        let kind = |c: &Channel| match &c.does {
            Does::Digital(_) => Some("digital".to_owned()),
            Does::Analog(a) if a.unit.is_empty() => Some("analog".to_owned()),
            Does::Analog(a) => Some(format!("analog ({})", a.unit)),
            Does::Derived { .. } | Does::Unavailable => None,
        };
        let Some(kind) = of.map(kind).both() else {
            (found.not_compared).push(NotCompared::NotLookedAt { channel });
            return;
        };
        let analog = of.map(|c| match &c.does {
            Does::Analog(a) => Some(a),
            _ => None,
        });
        if kind.recording != kind.against {
            (found.not_compared).push(NotCompared::OtherKind { channel, kind });
        } else if let Some(a) = analog.both().filter(|a| a.all(|a| a.samples > 0)) {
            self.analog(name, a, found);
        } else if let Some(d) = digital(of).filter(|d| d.all(|d| d.high_share.is_some())) {
            self.digital(name, of, d, found);
        }
    }

    /// `d` is what the channel does in what is compared, and `all` what it does in all of both.
    fn digital(&self, name: &str, of: Pair<&Channel>, d: Pair<&Digital>, found: &mut Found) {
        let whole = common(self.whole).into_iter().find(|c| c.0 == name);
        let Some(all) = whole.and_then(|(_, of)| digital(of)) else {
            return;
        };
        let complete = of.zip(self.stretch).all(|(c, span)| complete(c, span));
        let still_first =
            |(d, length): (&Digital, i64)| d.edges == 0 || few(d) && begins(d, length);
        // It does nothing, or a few things after being still, in both.
        let once = all.zip(self.axis.length).all(still_first);
        let of = if self.window { d } else { all };
        let differs = match once {
            true => self.other_steps(all, of),
            false => self.other_number(all, of, d),
        };
        let mut told = complete && differs;
        if told {
            let of = if once { of } else { d };
            let edges = of.map(|d| Edges {
                starts: d.starts,
                count: d.edges,
                first: d.first_edges.clone(),
            });
            let what = What::Edges {
                channel: name.to_owned(),
                edges,
                source_tick: d.map(|d| d.source_tick),
            };
            found.differs(what, self.first(of));
        }
        // A follower has its leader's lengths and bursts, and the few edges of a channel that was still
        // before them were held against each other as intervals.
        let follows = self.answer.any(|a| {
            let mut leaders = a.follows.iter().filter(|f| f.channel == name);
            leaders.any(|f| self.have(&f.leader))
        });
        let mut measured = once || follows;
        if !measured {
            measured = self.lengths(name, d, found);
            told |= self.bursts(name, d, complete, found);
        }
        // Of a few edges, all is said by how long they are apart.
        let silent = !measured || d.any(|d| d.edges >= BUSY);
        if !told && silent && !self.alike(d) {
            found.not_compared.push(NotCompared::Data {
                channel: name.to_owned(),
                edges: d.map(|d| d.edges),
            });
        }
    }

    /// Whether a channel has as many edges in both, as long apart.
    fn alike(&self, d: Pair<&Digital>) -> bool {
        let classes = d.map(|d| &d.lengths.all);
        let near = |(a, b): (&Class, &Class)| {
            let medians = self.axis.seconds(Pair::new(a.median.0, b.median.0));
            a.count == b.count && medians.by() <= APART
        };
        d.recording.edges == d.against.edges
            && classes.recording.len() == classes.against.len()
            && classes.recording.iter().zip(classes.against).all(near)
    }

    /// Whether a channel with a few steps at most has another level at the start in one, or a step more.
    fn other_steps(&self, all: Pair<&Digital>, of: Pair<&Digital>) -> bool {
        let starts = all.map(|d| d.starts);
        if starts.recording != starts.against && starts.all(|s| s.is_some()) {
            return true;
        }
        // Each step was held against the other's where there are as many.
        let count = of.map(|d| d.edges);
        if all.recording.edges == all.against.edges || count.recording == count.against {
            return false;
        }
        let fewest = count.recording.min(count.against) as usize;
        self.window || (self.axis).reaches(of.map(|d| d.first_edges.get(fewest).map(|e| e.at)))
    }

    /// Whether a channel does nothing in one, or changes much more often in the other. How often one with
    /// data does so tells nothing, and of one with bursts those are counted.
    fn other_number(&self, all: Pair<&Digital>, of: Pair<&Digital>, d: Pair<&Digital>) -> bool {
        if of.any(|d| d.edges == 0) {
            let first = of.map(|d| d.first_edges.first().map(|e| e.at));
            return first.any(|at| at.is_some()) && (self.window || self.axis.reaches(first));
        }
        let steady = d.all(|d| repeats(d) && d.bursts.is_none());
        let lined_up = self.axis.there(0).is_some();
        lined_up && (all.any(few) || steady) && d.map(|d| d.edges).differ()
    }

    /// Whether both have a length that most of their pulses do, or that all are multiples of.
    fn lengths(&self, name: &str, d: Pair<&Digital>, found: &mut Found) -> bool {
        let step = self.axis.seconds(d.map(|d| d.step.0)).most();
        // A length may be off by a tick of either's source.
        let apart = |s: Pair<f64>| s.off() > TICKS / 2.0 * step;
        let mut tell = |of: Lengths, lasts: Pair<Ticks>, differs: bool| {
            let what = What::Length {
                channel: name.to_owned(),
                of,
                lasts,
                source_tick: d.map(|d| d.source_tick),
            };
            let by = self.axis.seconds(lasts.map(|t| t.0)).by();
            found.measured(differs, what, by, self.first(d));
        };
        if let Some(units) = d.map(|d| d.pulse_unit.as_ref()).both() {
            let seconds = self.axis.seconds(units.map(|u| u.ticks.0));
            let often = units.all(|u| u.pulses >= OFTEN);
            let least = if often { DRIFT } else { APART };
            let differs = apart(seconds) && seconds.by() > least;
            tell(Lengths::PulseUnit, units.map(|u| u.ticks), differs);
            return true;
        }
        let differs = |c: Pair<&Class>| {
            let seconds = |of: fn(&Class) -> Ticks| self.axis.seconds(c.map(|c| of(c).0));
            let (least, median, most) = (
                seconds(|c| c.least),
                seconds(|c| c.median),
                seconds(|c| c.most),
            );
            let meet = least.recording <= most.against && least.against <= most.recording;
            apart(median)
                && match c.all(|c| c.count >= OFTEN) {
                    true => !meet && median.by() > DRIFT,
                    false => median.by() > APART,
                }
        };
        // A clock's high and low pulses are one length.
        let even = d.all(|d| {
            typical(d).both().is_some_and(|c| {
                let long = c.map(|c| c.median.0);
                long.by() <= 0.05 || long.off() <= 1.5 * d.step.0
            })
        });
        let sides = match even {
            true => vec![(Lengths::Pulses, d.map(|d| usual(d, &d.lengths.all)))],
            false => vec![
                (Lengths::HighPulses, d.map(|d| typical(d).recording)),
                (Lengths::LowPulses, d.map(|d| typical(d).against)),
            ],
        };
        let mut any = false;
        for (of, classes) in sides {
            if let Some(c) = classes.both() {
                tell(of, c.map(|c| c.median), differs(c));
                any = true;
            }
            // As many of the rest, and seen often: what it does now and then is the same thing in both.
            let (of, rest) = match of {
                Lengths::HighPulses => (Lengths::OtherHighPulses, d.map(|d| &d.lengths.high)),
                Lengths::LowPulses => (Lengths::OtherLowPulses, d.map(|d| &d.lengths.low)),
                _ => (Lengths::OtherPulses, d.map(|d| &d.lengths.all)),
            };
            let others = classes.zip(d.zip(rest));
            let others = others.map(|(usual, (d, all))| usual.and_then(|u| other(d, all, u)));
            if let Some(c) = others.both()
                && c.all(|c| c.count >= OFTEN)
                && c.map(|c| c.count as f64).by() <= APART
                && self.axis.seconds(c.map(|c| c.median.0)).by() > APART
                && differs(c)
            {
                tell(of, c.map(|c| c.median), true);
            }
        }
        any
    }

    /// Whether it said how many bursts there are, or how large they are.
    fn bursts(&self, name: &str, d: Pair<&Digital>, complete: bool, found: &mut Found) -> bool {
        let Some(b) = d.map(|d| d.bursts.as_ref()).both() else {
            return false;
        };
        let count = b.map(|b| b.count);
        let counts = complete && self.axis.there(0).is_some() && count.differ();
        // Those that most are like. One that the recording cut off may be as long as the rest.
        let most = b.map(|b| {
            let whole = b.kinds.iter().filter(|k| k.whole && 2 * k.count >= b.count);
            whole.max_by_key(|k| k.count)
        });
        let edges = most.both().filter(|k| {
            let long = self.axis.seconds(k.map(|k| k.length.0));
            k.map(|k| k.edges as f64).by() > APART && long.by() > APART
        });
        // The longest pause of one is far shorter than the shortest of the other.
        let ends = |k: usize| self.axis.seconds(b.map(|b| b.pauses[k].0));
        let (least, most) = (ends(0), ends(1));
        let far = |most: f64, least: f64| most < least && Pair::new(most, least).by() > APART;
        let further = far(most.recording, least.against) || far(most.against, least.recording);
        if counts || edges.is_some() || further {
            let what = What::Bursts(BurstsDiffer {
                channel: name.to_owned(),
                count: counts.then_some(count),
                edges: edges.map(|k| k.map(|k| k.edges)),
                apart: further.then(|| b.map(|b| b.pauses)),
                source_tick: d.map(|d| d.source_tick),
            });
            found.differs(what, self.first(d));
        }
        counts || edges.is_some()
    }

    fn analog(&self, name: &str, a: Pair<&Analog>, found: &mut Found) {
        let levels = self.levels(name, a, found);
        if !self.loads(name, a, found) && !levels {
            let channel = name.to_owned();
            found.not_compared.push(NotCompared::Samples { channel });
        }
    }

    /// The levels that only one keeps to, and the one that it keeps to the longest where both do. Whether
    /// the levels of both say anything.
    fn levels(&self, name: &str, a: Pair<&Analog>, found: &mut Found) -> bool {
        // Two levels are one where their samples meet, or where they're nearly as high.
        let near = |a: &Level, b: &Level| {
            let meet = a.least <= b.most && b.least <= a.most;
            meet || Pair::new(a.median, b.median).by() <= LEVELS
        };
        // One that keeps to none tells by where it goes at all.
        let lacks = |of: &Analog, l: &Level| match of.levels.is_empty() {
            true => {
                of.most.is_some_and(|most| most < l.least) || of.least.is_some_and(|x| x > l.most)
            }
            false => !of.levels.iter().any(|o| near(l, o)),
        };
        let alone = |of: &Analog, other: &Analog| -> Vec<Held> {
            let alone = |l: &&Level| l.share >= KEPT && lacks(other, l);
            of.levels.iter().filter(alone).map(held).collect()
        };
        let goes = a.map(|a| Held {
            kept: None,
            least: a.least.unwrap_or(0.0),
            most: a.most.unwrap_or(0.0),
        });
        let of = |level| What::Level {
            channel: name.to_owned(),
            level,
            values: a.map(|a| a.values.clone()),
        };
        let lone = Pair::new(alone(a.recording, a.against), alone(a.against, a.recording));
        let most = lone.recording.len().max(lone.against.len());
        for k in 0..most {
            let level = lone.as_ref().map(|l| l.get(k).copied()).zip(goes);
            found.differs(of(level.map(|(level, goes)| level.unwrap_or(goes))), None);
        }
        let longest = (a.recording.levels.iter()).max_by(|a, b| a.share.total_cmp(&b.share));
        if let Some(main) = longest
            && let Some(other) = a.against.levels.iter().find(|o| near(main, o))
        {
            // A level about zero is near another by how far the channel goes in all.
            let goes = goes.map(|g| g.most - g.least).most().max(main.median.abs());
            let by = Pair::new(main.median, other.median).off() / goes.max(f64::MIN_POSITIVE);
            found.measured(false, of(Pair::new(main, other).map(held)), by, None);
        }
        most > 0 || a.all(|a| !a.levels.is_empty())
    }

    /// The bursts of samples over the rest. Whether both could be compared by them.
    fn loads(&self, name: &str, a: Pair<&Analog>, found: &mut Found) -> bool {
        let b = a.map(|a| a.bursts.as_ref());
        let over = b.map(|b| b.map(|b| b.over));
        // There are none where it never goes over the value that the other's do.
        let count = |b: Option<&AnalogBursts>, of: &Analog, over: Option<f64>| match b {
            Some(b) => Some(b.count),
            None => (of.most? < over?).then_some(0),
        };
        let count = Pair::new(
            count(b.recording, a.recording, over.against),
            count(b.against, a.against, over.recording),
        );
        let Some(count) = count.both() else {
            return false;
        };
        let lined_up = self.axis.there(0).is_some();
        let counts = b.any(|b| b.is_none()) || lined_up && count.differ();
        let mean = b.both().and_then(|b| {
            let most = b.map(|b| {
                let whole = b.kinds.iter().filter(|k| k.whole && 2 * k.count >= b.count);
                whole.max_by_key(|k| k.count).map(|k| k.mean)
            });
            most.both().filter(|mean| mean.by() > APART)
        });
        if counts || mean.is_some() {
            let first = |b: &AnalogBursts| b.kinds.first().map(|k| k.first);
            let see = match b.recording.and_then(first) {
                Some(span) => self.see(span, 0.0),
                None => (b.against.and_then(first)).and_then(|span| self.see_there(span, 0.0)),
            };
            let what = What::AnalogBursts(AnalogBurstsDiffer {
                channel: name.to_owned(),
                over,
                count: counts.then_some(count),
                mean,
                values: a.map(|a| a.values.clone()),
            });
            found.differs(what, see);
        }
        true
    }

    // ---- Between channels ----

    /// A protocol that only one reads as, or whose transfers aren't answered in one.
    fn readings(&self, found: &mut Found) {
        // That nothing can be read on a channel with no edges is said already.
        let idle = |name: &str| {
            found.differ.iter().any(|c| {
                matches!(&c.what, What::Edges { channel, edges, .. }
                    if channel == name && edges.as_ref().any(|e| e.count == 0))
            })
        };
        let of = self.answer.map(|a| &a.reads_as);
        let same = |a: &Reading, b: &Reading| a.decoder == b.decoder && a.channels == b.channels;
        let there = |r: &&Reading| !of.recording.iter().any(|o| same(o, r));
        let pairs = (of.recording.iter())
            .map(|r| Pair::new(Some(r), of.against.iter().find(|o| same(r, o))))
            .chain((of.against.iter().filter(there)).map(|r| Pair::new(None, Some(r))));
        let mut told = Vec::new();
        for pair in pairs {
            let Some(r) = pair.recording.or(pair.against) else {
                continue;
            };
            let read = pair.map(|r| r.map(sum));
            let has = |p: &super::answer::Port| self.have(&p.channel) && !idle(&p.channel);
            let otherwise = |read| answered_otherwise(&read) || joined_otherwise(&read);
            if r.channels.iter().all(has) && read.both().is_none_or(otherwise) {
                let what = What::Reading {
                    decoder: r.decoder,
                    channels: r.channels.clone(),
                    read,
                };
                let first = common(self.answer.map(|a| &a.channels[..]));
                let first = first.into_iter().find(|c| c.0 == r.channels[0].channel);
                let see = first.and_then(|(_, of)| self.first(digital(of)?));
                told.push((what, see));
            }
        }
        for (what, see) in told {
            found.differs(what, see);
        }
        for r in of.recording {
            if let Some(o) = of.against.iter().find(|o| same(r, o)) {
                found.not_compared.push(NotCompared::Said {
                    decoder: r.decoder,
                    channels: r.channels.clone(),
                    recipe: Pair::new(r, o).map(|r| r.recipe.clone()),
                });
            }
        }
    }

    /// How long after its leader a follower comes, and whether nothing drives it.
    fn follows(&self, found: &mut Found) {
        let follows = self.answer.map(|a| &a.follows);
        let same = |a: &Follows, b: &Follows| a.channel == b.channel && a.leader == b.leader;
        for f in follows.recording {
            let Some(other) = follows.against.iter().find(|o| same(f, o)) else {
                continue;
            };
            for rises in [true, false] {
                let lags = Pair::new(f, other).map(|f| lags(f, rises));
                // The first with the first. Of one more in one, nothing tells which it is.
                if lags.recording.len() == lags.against.len() {
                    for (a, b) in lags.recording.into_iter().zip(lags.against) {
                        self.lag(f, rises, Pair::new(a, b), found);
                    }
                }
            }
        }
        for f in follows.recording.iter().chain(follows.against) {
            let picks_up = follows.map(|of| of.iter().any(|o| same(f, o) && o.picks_up.is_some()));
            let one = picks_up.recording != picks_up.against;
            if f.picks_up.is_some() && one && self.have(&f.channel) {
                let what = What::PicksUp {
                    channel: f.channel.clone(),
                    leader: f.leader.clone(),
                    picks_up,
                };
                found.differs(what, None);
            }
        }
    }

    fn lag(&self, f: &Follows, rises: bool, lag: Pair<Span>, found: &mut Found) {
        let ends = |k: usize| self.axis.seconds(lag.map(|l| l[k] as f64));
        let (least, most) = (ends(0), ends(1));
        let middle = least.zip(most).map(|(a, b)| (a + b) / 2.0);
        let meet = least.recording <= most.against && least.against <= most.recording;
        let sure = middle.off() > TICKS * self.axis.seconds(Pair::new(1.0, 1.0)).most();
        let by = if sure { middle.by() } else { 0.0 };
        let what = What::Lag {
            channel: f.channel.clone(),
            leader: f.leader.clone(),
            rises,
            lag,
        };
        found.measured(!meet && by > APART, what, by, None);
    }

    /// What stands out from the rest of its channel in one of them only.
    fn unlike(&self, found: &mut Found) {
        // A message as long as no other is other data. Only on a line that carries none does it tell.
        let carries = |a: &Answer, name: &str| {
            let mut of = a.channels.iter().filter(|c| c.name == name);
            of.any(|c| matches!(&c.does, Does::Digital(d) if !repeats(d)))
        };
        let tells = |u: &Unlike| {
            let burst = matches!(u.what, Odd::Bursts { .. });
            self.have(&u.channel) && !(burst && self.answer.any(|a| carries(a, &u.channel)))
        };
        let same = |a: &Unlike, b: &Unlike| {
            let kind = |u: &Unlike| std::mem::discriminant(&u.what);
            a.channel == b.channel && kind(a) == kind(b)
        };
        let Pair { recording, against } = self.answer.map(|a| &a.unlike);
        let alone = |u: &&Unlike, other: &[Unlike]| tells(u) && !other.iter().any(|o| same(u, o));
        for u in recording.iter().filter(|u| alone(u, against)) {
            let unlike = Pair::new(Some(u.clone()), None);
            let see = u.what.place().and_then(|(span, by)| self.see(span, by));
            found.differs(What::Unlike { unlike }, see);
        }
        for u in against.iter().filter(|u| alone(u, recording)) {
            let unlike = Pair::new(None, Some(u.clone()));
            let see = (u.what.place()).and_then(|(span, by)| self.see_there(span, by));
            found.differs(What::Unlike { unlike }, see);
        }
    }
}

/// How long after its leader's rises, or its falls, a follower comes, the shortest first. A strobe that
/// something drives has two.
fn lags(f: &Follows, rises: bool) -> Vec<Span> {
    let often = (f.after.iter()).filter(|a| a.rises == rises && a.share >= LAG);
    let mut lags: Vec<Span> = often.map(|a| a.lag).collect();
    lags.sort_unstable();
    lags
}

fn held(l: &Level) -> Held {
    Held {
        kept: Some(Kept {
            median: l.median,
            share: l.share,
        }),
        least: l.least,
        most: l.most,
    }
}

/// Whether nothing of `span` is lost between where a channel begins and where it ends.
fn complete(c: &Channel, span: Span) -> bool {
    let outside = c.known.map_or(0, |k| (k[0] - span[0]) + (span[1] - k[1]));
    c.unknown.ticks <= outside
}

/// The length that most of its high pulses have, and most of its low ones, pauses aside.
fn typical(d: &Digital) -> Pair<Option<&Class>> {
    Pair::new(&d.lengths.high, &d.lengths.low).map(|classes| usual(d, classes))
}

/// Whether a line does the same over and over, as a clock does, and so carries no data.
fn repeats(d: &Digital) -> bool {
    d.pulse_unit.is_none() && typical(d).all(|c| c.is_some())
}

/// The class that the most of `classes` are of, pauses and those `usual` aside.
fn other<'a>(d: &Digital, classes: &'a [Class], usual: &Class) -> Option<&'a Class> {
    let pause = d.bursts.as_ref().map_or(f64::INFINITY, |b| b.pauses[0].0);
    let of = (classes.iter()).filter(|c| c.least.0 < pause && c.median.0 != usual.median.0);
    of.max_by_key(|c| c.count)
}

/// The class that more than half of `classes` are of, pauses aside.
fn usual<'a>(d: &Digital, classes: &'a [Class]) -> Option<&'a Class> {
    let pause = d.bursts.as_ref().map_or(f64::INFINITY, |b| b.pauses[0].0);
    let of = || classes.iter().filter(|c| c.least.0 < pause);
    let all: u64 = of().map(|c| c.count).sum();
    of().max_by_key(|c| c.count).filter(|c| 2 * c.count > all)
}

/// What a decoder read, over all the stretches it was given.
fn sum(r: &Reading) -> Counts {
    let mut all = Counts::default();
    for stretch in &r.read {
        let c = &stretch.counts;
        for (all, n) in [
            (&mut all.frames, c.frames),
            (&mut all.transfers, c.transfers),
            (&mut all.bytes, c.bytes),
            (&mut all.unanswered, c.unanswered),
            (&mut all.waits, c.waits),
            (&mut all.faults, c.faults),
            (&mut all.joined, c.joined),
            (&mut all.errors, c.errors),
        ] {
            *all = all.map(|a| a + n.unwrap_or(0)).or(n);
        }
    }
    all
}

/// Whether some of the transfers, a UART's bytes or CAN's frames are so in one and none in the other, where that tells, or many more of them.
fn shares_differ(read: &Pair<Counts>, of: fn(&Counts) -> Option<u64>, none_tells: bool) -> bool {
    let all = |c: &Counts| c.transfers.or(c.bytes).or(c.frames);
    let all = |c: &Counts| all(c).unwrap_or(0).max(1) as f64;
    let shares = (read.as_ref()).map(|c| of(c).unwrap_or(0) as f64 / all(c));
    let none = shares.any(|s| s == 0.0) && shares.any(|s| s > 0.0);
    none_tells && none || (shares.recording - shares.against).abs() > APART
}

/// Whether some aren't answered in one and all are in the other, or many more of them, or are wrong. A
/// target that has a few of them wait does so in one run and not in the next.
fn answered_otherwise(read: &Pair<Counts>) -> bool {
    let differ = |of, none_tells| shares_differ(read, of, none_tells);
    differ(|c| c.unanswered, true)
        || differ(|c| c.faults, true)
        || differ(|c| c.errors, true)
        || differ(|c| c.waits, false)
}

/// Whether a repeated START ends some transfers in one and none in the other, or many more of them. A device
/// may take that for another thing than a STOP and a START.
pub fn joined_otherwise(read: &Pair<Counts>) -> bool {
    shares_differ(read, |c| c.joined, true)
}
