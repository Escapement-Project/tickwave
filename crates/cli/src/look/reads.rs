//! Which protocols the lines carry, as tickwave's own decoders read them.
//!
//! A reading is offered only where its decoder could have failed and didn't: over a stretch that holds
//! enough, with the line's edges nearly all part of what was read. In a long one some of it may be wrong:
//! a line that has a fault is the one somebody looks at. The decoders of SPI and JTAG make something of
//! any wires, so neither is tried.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use escapement_tickwave_decode::recipe::{Input, Registry};
use escapement_tickwave_decode::{CutBy, FieldId, HostOptions, Item, KindId, Span, Status, Value};
use escapement_tickwave_decoders::{can, i2c, swd, uart};
use escapement_tickwave_look::{self as rules, side_by_side};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::cursor::{Budget, DigitalCursor, Seen};

use super::answer::{BUSY, Counts, NotLooked, Port, Reading, Stretch, Teller};
use crate::question::factor;
use crate::words::{figures, roundest};

/// How many channels are tried, the busiest.
const TRIED: usize = 16;
/// How many edges of a line, or of a pair's clock, one try reads.
const EDGES: usize = 4096;
/// How many reads a decoder may take over them. One that needs more reads on and on for an end.
const READS: usize = 256;
/// The share of a line's edges that have to be part of what was read.
const NEARLY_ALL: f64 = 0.95;
/// How many times a clock has a data line's edges, at most, and the other way round.
const CLOCKS_A_CHANGE: u64 = 64;
/// A line idles where it keeps a level for so many bits.
const IDLE: f64 = 12.0;
/// How many bits a decoder gets to find its footing on a line that never idles: a frame of CAN, or twenty
/// bytes of a UART.
const FOOTING: f64 = 200.0;

/// The rates serial lines usually run at, and those of CAN.
const SERIAL: [u32; 23] = [
    300, 600, 1200, 2400, 4800, 9600, 14_400, 19_200, 28_800, 38_400, 57_600, 76_800, 115_200,
    230_400, 250_000, 460_800, 500_000, 921_600, 1_000_000, 1_500_000, 2_000_000, 3_000_000,
    4_000_000,
];
const CAN: [u32; 8] = [
    50_000, 100_000, 125_000, 250_000, 500_000, 800_000, 1_000_000, 2_000_000,
];

/// The rate of `usual` nearest `rate`, where it's within a share `by` of it.
fn nearest(usual: &[u32], rate: f64, by: f64) -> Option<u32> {
    let off = |u: &u32| (f64::from(*u) / rate - 1.0).abs();
    let best = usual.iter().min_by(|a, b| off(a).total_cmp(&off(b)))?;
    (off(best) <= by).then_some(*best)
}

/// A line's edges over some stretch, each with the level it begins.
struct Line {
    edges: Vec<(i64, bool)>,
}

impl Line {
    /// How many edges lie in one of `items`, which are in order. An edge at an end is in it.
    fn within(&self, items: &[&Found]) -> usize {
        let mut items = items.iter().peekable();
        let mut within = 0;
        for &(t, _) in &self.edges {
            while items.next_if(|i| i.at[1] < t).is_some() {}
            within += usize::from(items.peek().is_some_and(|i| i.at[0] <= t));
        }
        within
    }

    fn mostly_in(&self, items: &[&Found], share: f64) -> bool {
        self.within(items) as f64 >= share * self.edges.len() as f64
    }
}

/// An item, where it lies in the recording's ticks.
struct Found {
    item: Item,
    at: [i64; 2],
}

impl Found {
    fn is(&self, kind: KindId) -> bool {
        self.item.id.kind == kind
    }

    /// Whether it ends as one does, or the recording ended first, which is no fault in it.
    fn whole(&self) -> bool {
        match self.item.cut {
            None => self.item.status == Some(Status::Complete),
            cut => cut == Some(CutBy::RecordingEnd),
        }
    }

    fn field(&self, field: FieldId) -> Option<&Value> {
        let field = self.item.fields.iter().find(|f| f.field == field);
        field.map(|f| &f.value)
    }

    fn named(&self, field: FieldId, name: u16) -> bool {
        self.field(field) == Some(&Value::Name(name))
    }
}

/// Whether nearly all of `read` things are right, with so many errors among them. Of a few, all are.
fn nearly_all(read: usize, errors: usize) -> bool {
    10 * errors <= read
}

/// `n` as a count that isn't there where there are none.
fn some(n: usize) -> Option<u64> {
    (n > 0).then_some(n as u64)
}

/// How many errors are in what shows that a line reads so.
fn errors(reading: &Reading) -> u64 {
    reading.read[0].counts.errors.unwrap_or(0)
}

/// Takes the soundest of `readings` out of them, the first of those.
fn soundest(readings: &mut Vec<Reading>) -> Option<Reading> {
    let soundest = (0..readings.len()).min_by_key(|&k| errors(&readings[k]));
    soundest.map(|k| readings.remove(k))
}

/// What a decoder's reading of a stretch says of the protocol.
enum Says {
    /// It is this one. With the share of the data line's edges the reading accounts for.
    Is(f64, Counts),
    /// It may be: nothing is wrong, and there is too little to tell by.
    Maybe(Counts),
    Not,
}

/// A stretch of a line to try. Where it doesn't begin while the line idles, it may in the midst of a byte or
/// a frame, and a decoder's errors before `footing` say nothing of the line.
struct Try {
    over: Range<i64>,
    footing: Option<i64>,
}

impl Try {
    /// Where the reading begins, and what of `found` is in it: without `footing`, all.
    fn read(&self, mut found: Vec<Found>, errors: &[KindId]) -> (i64, Vec<Found>) {
        let mut start = self.over.start;
        if let Some(footing) = self.footing {
            let before = |f: &&Found| errors.contains(&f.item.id.kind) && f.at[0] < footing;
            let sure = found.iter().rfind(before).map_or(start, |f| f.at[1]);
            found.retain(|f| f.at[0] >= sure.max(start));
            start = found.first().map_or(start, |f| f.at[0]);
        }
        (start, found)
    }
}

/// A reading, the channels it takes up, and the share of their edges it accounts for.
struct Read {
    reading: Reading,
    lines: Vec<usize>,
    accounts_for: f64,
}

struct Tries<'a> {
    rec: &'a Arc<Recording>,
    teller: &'a Teller<'a>,
    registry: Registry,
    span: &'a Range<i64>,
    cancel: &'a AtomicBool,
}

/// The protocols read, each wire in the best reading of it, and what wasn't tried. `wanted` are the
/// channels asked for, or none for all.
pub fn read(
    rec: &Arc<Recording>,
    teller: &Teller,
    wanted: &[usize],
    span: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<(Vec<Reading>, Vec<NotLooked>)> {
    let is_wanted = |c: usize| wanted.is_empty() || wanted.contains(&c);
    let mut busy: Vec<usize> = (0..rec.channels().len())
        .filter(|&c| teller.edges(c) >= BUSY)
        .collect();
    if !busy.iter().any(|&c| is_wanted(c)) {
        return Ok((Vec::new(), Vec::new()));
    }
    busy.sort_by_key(|&c| (!wanted.contains(&c), std::cmp::Reverse(teller.edges(c))));
    let mut not_tried = vec![NotLooked::OnlyProtocols {
        tried: vec!["uart", "swd", "i2c", "can"],
    }];
    if busy.len() > TRIED {
        let channels = busy.split_off(TRIED);
        not_tried.push(NotLooked::TooMany {
            channels: channels.into_iter().map(|c| teller.name(c)).collect(),
        });
    }
    let tries = Tries {
        rec,
        teller,
        registry: escapement_tickwave_decoders::recipe::registry(),
        span,
        cancel,
    };
    let pairs = busy.iter().flat_map(|&a| busy.iter().map(move |&b| (a, b)));
    let mut pairs: Vec<_> = pairs.collect();
    pairs.retain(|&(clock, data)| {
        (is_wanted(clock) || is_wanted(data)) && tries.may_pair(clock, data)
    });
    let read = side_by_side(pairs.len(), |i| tries.pair(pairs[i].0, pairs[i].1));
    let mut found: Vec<Read> = read
        .into_iter()
        .filter_map(Result::transpose)
        .collect::<Result<_>>()?;
    let mut alone = busy;
    alone.retain(|c| is_wanted(*c) && !found.iter().any(|r| r.lines.contains(c)));
    for read in side_by_side(alone.len(), |i| tries.alone(alone[i])) {
        found.extend(read?);
    }
    found.sort_by(|a, b| b.accounts_for.total_cmp(&a.accounts_for));
    let mut taken: Vec<usize> = Vec::new();
    found.retain(|r| {
        let free = r.lines.iter().all(|c| !taken.contains(c));
        if free {
            taken.extend(&r.lines);
        }
        free
    });
    found.sort_by_key(|r| r.lines.iter().min().copied());
    Ok((found.into_iter().map(|r| r.reading).collect(), not_tried))
}

impl Tries<'_> {
    fn digital(&self, c: usize) -> &rules::Digital {
        self.teller.digital(c).expect("a busy channel is digital")
    }

    /// Whether `clock` may clock `data`, by what the rules say of them.
    fn may_pair(&self, clock: usize, data: usize) -> bool {
        if clock == data {
            return false;
        }
        let leader = |c| self.teller.leader(c);
        let (clocks, changes) = (self.teller.edges(clock), self.teller.edges(data));
        leader(clock) != Some(data)
            // Where the data follows another line, that is its clock, or the clock follows it too.
            && leader(data).is_none_or(|l| l == clock || leader(clock) == Some(l))
            // A START and a STOP are changes with no clock of their own.
            && 2 * changes <= 3 * clocks
            && clocks <= CLOCKS_A_CHANGE * changes
    }

    /// The first edges of `c` from `from` to `to`, `most` at most.
    fn edges(&self, c: usize, from: i64, to: i64, most: usize) -> Result<Vec<(i64, bool)>> {
        let budget = Budget {
            items: most,
            block_bytes: u32::MAX,
            keep: true,
        };
        let mut cursor = DigitalCursor::seek(self.rec, c, from, &budget, self.cancel)?;
        let (mut seen, mut edges) = (Vec::new(), Vec::new());
        while edges.len() < most {
            seen.clear();
            let read = cursor.next(self.rec, to, &budget, self.cancel, &mut seen)?;
            edges.extend(seen.iter().filter_map(|s| match s {
                Seen::Edge(e) => Some((e.axis, e.level)),
                _ => None,
            }));
            if read.taken == 0 || read.reached >= to {
                break;
            }
        }
        edges.truncate(most);
        Ok(edges)
    }

    /// What the decoder and the settings of `spec` make of `over`, or None where it can't read the
    /// channels, or not in the time it has. `channels` are those `spec` names, by its keys.
    fn decode(
        &self,
        spec: &str,
        channels: &[Port],
        over: &Range<i64>,
    ) -> Result<Option<Vec<Found>>> {
        let given = [spec.to_owned()];
        let Ok(recipe) = crate::decoders::recipe(&self.registry, self.teller.header, &given) else {
            return Ok(None);
        };
        // A name that holds a comma and a key would be read as two.
        let inputs = recipe.analyses.iter().flat_map(|a| &a.inputs);
        let bound = inputs.filter(|(port, input)| {
            let is = |p: &Port| {
                p.port.eq_ignore_ascii_case(port) && *input == Input::Channel(p.channel.clone())
            };
            channels.iter().any(is)
        });
        if bound.count() != channels.len() {
            return Ok(None);
        }
        let options = HostOptions::default();
        let Ok(binding) = recipe.bind(&self.registry, self.rec, &[], options) else {
            return Ok(None);
        };
        let (mut host, analysis) = (binding.host, &binding.analyses[0]);
        let tick = |axis| analysis.map.first_at(axis);
        let window = Span {
            start: tick(over.start),
            end: tick(over.end),
        };
        let window = host.derive(analysis.id, window)?.window;
        let mut reads = 0;
        while !host.window_settled(window) {
            let run = host.window_run(window, analysis.id).map(|r| r.id());
            let read = host.next_read(|r| Some(r) == run);
            let (Some(mut read), true) = (read, reads < READS) else {
                return Ok(None);
            };
            read.read();
            host.take(read)?;
            reads += 1;
        }
        let Some(run) = host.window_run(window, analysis.id) else {
            return Ok(None);
        };
        if run.stopped().is_some() {
            return Ok(None);
        }
        let axis = |t| analysis.map.axis_saturating(t);
        let items = run.store().items().values();
        let found = items.filter(|i| axis(i.start) < over.end).map(|i| Found {
            at: [axis(i.start), i.end.map_or(i64::MAX, axis)],
            item: i.clone(),
        });
        let mut found: Vec<Found> = found.collect();
        found.sort_by_key(|f| f.at);
        Ok(Some(found))
    }

    /// Where the commonest and the longest of `c`'s bursts first begin, and half the pause before one.
    fn bursts(&self, c: usize) -> (Vec<i64>, f64) {
        let Some(bursts) = &self.digital(c).stretches else {
            return (Vec::new(), 0.0);
        };
        let commonest = bursts.kinds.iter().max_by_key(|k| (k.whole, k.count));
        let longest = bursts.kinds.iter().max_by_key(|k| k.edges);
        let at = commonest.into_iter().chain(longest).map(|k| k.first.start);
        (
            at.collect(),
            bursts.pauses.0 as f64 * factor(self.teller.step(c)) / 2.0,
        )
    }

    /// Stretches of `c` to a pause, each to hold a place and to start in a range before it. A place that an
    /// earlier one holds gets none.
    fn stretches(&self, c: usize, places: Vec<(i64, [f64; 2])>) -> Result<Vec<Range<i64>>> {
        let mut stretches: Vec<Range<i64>> = Vec::new();
        for (at, [least, most]) in places {
            if stretches.iter().any(|s| s.contains(&at)) {
                continue;
            }
            let least = (least.ceil() as i64).max(self.span.start);
            let start = roundest(least, (most as i64).max(least));
            let edges = self.edges(c, start, self.span.end, EDGES)?;
            stretches.extend(self.pause_near(&edges).map(|end| start..end));
        }
        Ok(stretches)
    }

    /// The stretches to try a pair on: where both have begun to do something, and the commonest and the
    /// longest of the clock's bursts.
    fn for_pair(&self, clock: usize, data: usize) -> Result<Vec<Range<i64>>> {
        let first = |c: usize| self.digital(c).edges.first[0].0;
        let half = self.half(clock);
        let before = |at: i64, most: f64, least: f64| (at, [at as f64 - most, at as f64 - least]);
        // The clock may have run for a while before the data line's first change.
        let both = first(clock).max(first(data));
        let mut places = vec![before(both, 1024.0 * half, 64.0 * half)];
        let (bursts, pause) = self.bursts(clock);
        let most = pause.min(64.0 * half);
        places.extend(bursts.iter().map(|&b| before(b, most, most / 2.0)));
        self.stretches(clock, places)
    }

    /// The commonest length of `c`'s pulses, in the recording's ticks.
    fn half(&self, c: usize) -> f64 {
        let all = &self.digital(c).all;
        let commonest = all.iter().max_by_key(|l| l.count);
        commonest.map_or(1.0, |l| l.median * factor(self.teller.step(c)))
    }

    /// Where to stop reading `edges`, which are of a stretch: at the end of all there is, or in the longest
    /// pause of their later half.
    fn pause_near(&self, edges: &[(i64, bool)]) -> Option<i64> {
        if edges.len() < EDGES {
            return (!edges.is_empty()).then_some(self.span.end);
        }
        let later = edges[EDGES / 2..].windows(2).map(|w| (w[0].0, w[1].0));
        let (from, to) = later.max_by_key(|(from, to)| to.saturating_sub(*from))?;
        let part = to.saturating_sub(from) / 4;
        Some(roundest(from + part.max(1), to - part))
    }

    fn pair(&self, clock: usize, data: usize) -> Result<Option<Read>> {
        type Judge = fn(&[Found], &Line, &Line) -> Says;
        let protocols: [(&'static str, [&'static str; 2], Judge); 2] = [
            ("swd", ["swclk", "swdio"], swd),
            ("i2c", ["scl", "sda"], i2c),
        ];
        let mut tried = [const { (Vec::new(), Vec::new()) }; 2];
        for over in self.for_pair(clock, data)? {
            let line = |c| -> Result<Line> {
                let edges = self.edges(c, over.start, over.end, 2 * EDGES)?;
                Ok(Line { edges })
            };
            let (clocks, changes) = (line(clock)?, line(data)?);
            let span = [over.start, over.end];
            for ((decoder, ports, judge), (read, not_so)) in protocols.iter().zip(&mut tried) {
                let channels = [(ports[0], clock), (ports[1], data)].map(|(port, c)| Port {
                    port,
                    channel: self.teller.name(c),
                });
                let [on, with] = &channels;
                let spec = format!(
                    "{decoder}:{}={},{}={}",
                    on.port, on.channel, with.port, with.channel
                );
                let Some(found) = self.decode(&spec, &channels, &over)? else {
                    continue;
                };
                match judge(&found, &clocks, &changes) {
                    Says::Is(accounts_for, counts) => {
                        read.insert(0, Stretch { span, counts });
                        let reading = Reading {
                            decoder,
                            channels: channels.into(),
                            read: std::mem::take(read),
                            not_so: std::mem::take(not_so),
                            measured_rate: None,
                            recipe: spec,
                            or_recipes: Vec::new(),
                        };
                        return Ok(Some(Read {
                            reading,
                            lines: vec![clock, data],
                            accounts_for,
                        }));
                    }
                    Says::Maybe(counts) => read.push(Stretch { span, counts }),
                    Says::Not => not_so.push(span),
                }
            }
        }
        Ok(None)
    }

    /// What `c` carries by itself. Its lengths have to be whole multiples of a bit, and a channel that
    /// follows another isn't tried: it has a clock.
    fn alone(&self, c: usize) -> Result<Option<Read>> {
        let alone = self.teller.leader(c).is_none();
        let Some(unit) = self.digital(c).unit.as_ref().filter(|_| alone) else {
            return Ok(None);
        };
        let bit = unit.ticks * factor(self.teller.step(c));
        let timebase = self.rec.timebase();
        let rate = timebase.num() as f64 / timebase.den() as f64 / bit;
        let mut readings = Vec::new();
        // A UART and CAN idle high, unless they are inverted.
        for idle in [true, false] {
            readings.extend(self.idling(c, idle, bit, rate)?);
            if readings.last().is_some_and(|r| errors(r) == 0) {
                break;
            }
        }
        Ok(soundest(&mut readings).map(|reading| Read {
            reading,
            lines: vec![c],
            accounts_for: 1.0,
        }))
    }

    /// `alone`, where the line idles at `idle`: the soundest reading of the stretches there are to try, up to
    /// the first without an error.
    fn idling(&self, c: usize, idle: bool, bit: f64, rate: f64) -> Result<Option<Reading>> {
        let (mut readings, mut not_so) = (Vec::new(), Vec::new());
        for on in self.for_one(c, idle, bit)? {
            let over = &on.over;
            let edges = self.edges(c, over.start, over.end, 2 * EDGES)?;
            let line = Line { edges };
            let read = match self.can(c, idle, rate, &on, &line)? {
                None => self.uart(c, idle, rate, &on)?,
                read => read,
            };
            let Some(read) = read else {
                not_so.push([over.start, over.end]);
                continue;
            };
            let sound = errors(&read) == 0;
            readings.push(read);
            if sound {
                break;
            }
        }
        let Some(mut reading) = soundest(&mut readings) else {
            return Ok(None);
        };
        for other in readings {
            match other.recipe == reading.recipe {
                true => reading.read.extend(other.read),
                false => not_so.extend(other.read.iter().map(|s| s.span)),
            }
        }
        reading.not_so = not_so;
        Ok(Some(reading))
    }

    /// The stretches to try `c` on by itself, each begun while it idles at `idle`: from the first time it
    /// does, and the commonest and the longest of its bursts. One that never does is tried from the start.
    fn for_one(&self, c: usize, idle: bool, bit: f64) -> Result<Vec<Try>> {
        let long = IDLE * bit;
        let start = self.span.start;
        let mut edges = self.edges(c, start, self.span.end, EDGES)?;
        let pause = self.pause_near(&edges);
        if self.digital(c).edges.starts == Some(idle) {
            edges.insert(0, (start, idle));
        }
        let idles = edges.windows(2).filter(|w| w[0].1 == idle);
        let mut idles = idles.map(|w| (w[0].0 as f64, w[1].0 as f64));
        let first = idles.find(|(from, to)| to - from >= long);
        // An edge at the start of a stretch would be in it, so it begins a tick after the last.
        let first = first.map(|(from, to)| {
            let after = f64::from(from > start as f64);
            (to as i64, [from + after, to - long / 2.0])
        });
        let (bursts, half) = self.bursts(c);
        let bursts = bursts.iter().filter(|_| half >= long);
        let bursts = bursts.map(|&b| (b, [b as f64 - half, b as f64 - long / 2.0]));
        let stretches = self.stretches(c, first.into_iter().chain(bursts).collect())?;
        let never = stretches
            .is_empty()
            .then_some(pause)
            .flatten()
            .map(|end| Try {
                over: start..end,
                footing: Some(start.saturating_add((FOOTING * bit) as i64)),
            });
        let idling = stretches.into_iter().map(|over| Try {
            over,
            footing: None,
        });
        Ok(idling.chain(never).collect())
    }

    fn can(
        &self,
        c: usize,
        idle: bool,
        rate: f64,
        on: &Try,
        line: &Line,
    ) -> Result<Option<Reading>> {
        let Some(bitrate) = nearest(&CAN, rate, 0.01) else {
            return Ok(None);
        };
        let name = self.teller.name(c);
        let inverted = if idle { "" } else { ",inverted=on" };
        // In CAN FD the shortest bits may be the data's, and the rest slower.
        let slower = CAN.iter().filter(|b| **b < bitrate);
        let fd = slower.map(|b| format!("bitrate={b},data_bitrate={bitrate}"));
        let mut readings = Vec::new();
        for rates in std::iter::once(format!("bitrate={bitrate}")).chain(fd) {
            let spec = format!("can:rx={name},{rates}{inverted}");
            let channels = [Port {
                port: "rx",
                channel: name.clone(),
            }];
            let Some(found) = self.decode(&spec, &channels, &on.over)? else {
                continue;
            };
            let (start, found) = on.read(found, &CAN_ERRORS);
            if let Some(counts) = can(&found, line) {
                let span = [start, on.over.end];
                readings.push(Reading {
                    decoder: "can",
                    channels: channels.into(),
                    read: vec![Stretch { span, counts }],
                    not_so: Vec::new(),
                    measured_rate: None,
                    recipe: spec,
                    or_recipes: Vec::new(),
                });
                if counts.errors.is_none() {
                    break;
                }
            }
        }
        Ok(soundest(&mut readings))
    }

    fn uart(&self, c: usize, idle: bool, rate: f64, on: &Try) -> Result<Option<Reading>> {
        let name = self.teller.name(c);
        let inverted = if idle { "" } else { ",inverted=on" };
        let measured = (rate * 100.0).round() / 100.0;
        let usual = nearest(&SERIAL, rate, 0.03).map(|u| u.to_string());
        let mut readings = Vec::new();
        for baud in usual.into_iter().chain([measured.to_string()]) {
            let mut good = Vec::new();
            for frame in [
                "",
                ",parity=even",
                ",parity=odd",
                ",data=7,parity=even",
                ",data=7,parity=odd",
            ] {
                let spec = format!("uart:line={name},baud={baud}{frame}{inverted}");
                let channels = [Port {
                    port: "line",
                    channel: name.clone(),
                }];
                let Some(found) = self.decode(&spec, &channels, &on.over)? else {
                    continue;
                };
                let (start, found) = on.read(found, &UART_ERRORS);
                // Where the reading begins was picked, so it has to hold for longer.
                let fewest = if on.footing.is_some() { 32 } else { 16 };
                if let Some(counts) = uart(&found, fewest) {
                    let span = [start, on.over.end];
                    good.push((spec, channels, Stretch { span, counts }));
                }
            }
            // Without a parity bit there is one thing less to be wrong, so where there are errors the
            // fewest don't tell the settings, and those with a few more are as likely.
            good.sort_by_key(|g| g.2.counts.errors);
            let sound = good.first().is_some_and(|g| g.2.counts.errors.is_none());
            good.retain(|g| !sound || g.2.counts.errors.is_none());
            let mut good = good.into_iter();
            if let Some((recipe, channels, read)) = good.next() {
                readings.push(Reading {
                    decoder: "uart",
                    channels: channels.into(),
                    read: vec![read],
                    not_so: Vec::new(),
                    measured_rate: Some(figures(rate, 4)),
                    recipe,
                    or_recipes: good.map(|g| g.0).collect(),
                });
                if sound {
                    break;
                }
            }
        }
        Ok(soundest(&mut readings))
    }
}

/// Those of `found` of one kind.
fn of(found: &[Found], kind: KindId) -> Vec<&Found> {
    found.iter().filter(|f| f.is(kind)).collect()
}

/// How many of `found` are of one of `kinds`.
fn how_many(found: &[Found], kinds: &[KindId]) -> usize {
    (found.iter().filter(|f| kinds.contains(&f.item.id.kind))).count()
}

const CAN_ERRORS: [KindId; 2] = [can::FAULT, can::ERROR_FLAG];
const UART_ERRORS: [KindId; 4] = [uart::FRAMING, uart::PARITY_WRONG, uart::BREAK, uart::GLITCH];

/// CAN's frames, of which three prove it where nothing is wrong with any, the CRC included. By chance one
/// in 32,768 has the CRC it should.
fn can(found: &[Found], line: &Line) -> Option<Counts> {
    let frames = of(found, can::FRAME);
    let errors = how_many(found, &CAN_ERRORS);
    let is = frames.len() >= 3
        && nearly_all(frames.len(), errors)
        && line.mostly_in(&frames, NEARLY_ALL);
    is.then(|| Counts {
        frames: Some(frames.len() as u64),
        errors: some(errors),
        ..Counts::default()
    })
}

/// A UART's bytes, of which `fewest` prove it where nothing is wrong with any. An edge outside them would be
/// an error. A line that is no UART has a stop bit where one is due half the time, so it passes sixteen
/// bytes once in 65,536 times. That holds for bytes that differ: the same few over and over prove no more
/// than one does.
///
/// Among many bytes some may be wrong. On a line that is no UART a stop bit is low as often as a bit of the
/// data is, which is seldom where the line is mostly high, so the errors have to be far fewer than that.
fn uart(found: &[Found], fewest: usize) -> Option<Counts> {
    let bytes = of(found, uart::BYTE);
    let differ: HashSet<_> = bytes.iter().filter_map(|b| b.field(uart::DATA)).collect();
    let errors = how_many(found, &UART_ERRORS);
    let by_chance = bytes.len() as f64 * low_share(&bytes);
    let few = errors == 0 || by_chance >= 32.0 && 4.0 * errors as f64 <= by_chance;
    let is = bytes.len() >= fewest && few && differ.len() >= 8;
    is.then(|| Counts {
        bytes: Some(bytes.len() as u64),
        errors: some(errors),
        ..Counts::default()
    })
}

/// The share of the data bits of `bytes`, a UART's, that are low.
fn low_share(bytes: &[&Found]) -> f64 {
    let words = bytes.iter().filter_map(|b| match b.field(uart::DATA) {
        Some(Value::Word { value, bits }) => Some((value.count_ones(), u32::from(*bits))),
        _ => None,
    });
    let (high, all) = words.fold((0, 0), |(high, all), (ones, bits)| {
        (high + ones, all + bits)
    });
    1.0 - f64::from(high) / f64::from(all.max(1))
}

/// SWD, which four transfers prove that are answered OK, not all the same, where no acknowledge and no parity
/// is wrong: what isn't a transfer passes for one that's answered once in 256 times. Those nobody answers
/// prove nothing. The data line also changes in a reset, and where the host lets go of it.
fn swd(found: &[Found], _: &Line, changes: &Line) -> Says {
    let transfers = of(found, swd::TRANSFER);
    let is_in = changes.mostly_in(&transfers, 0.66);
    let errors = how_many(found, &[swd::BAD_ACK, swd::PARITY_WRONG]);
    if transfers.is_empty() || !is_in || !nearly_all(transfers.len(), errors) {
        return Says::Not;
    }
    let answered = |f: &&&Found| f.whole() && f.named(swd::ACK, 0);
    let ok: Vec<&&Found> = transfers.iter().filter(answered).collect();
    let values = |f: &Found| -> Vec<Value> {
        let fields = [swd::PORT, swd::DIR, swd::A, swd::DATA].map(|id| f.field(id).cloned());
        fields.into_iter().flatten().collect()
    };
    let differ = ok.windows(2).any(|w| values(w[0]) != values(w[1]));
    let count = |kind| of(found, kind).len();
    let counts = Counts {
        transfers: Some(transfers.len() as u64),
        unanswered: Some(count(swd::NO_ACK) as u64),
        waits: some(count(swd::WAIT)),
        faults: some(count(swd::FAULT)),
        errors: some(errors),
        ..Counts::default()
    };
    match ok.len() >= 4 && differ {
        true => {
            let within = changes.within(&transfers) as f64;
            Says::Is(within / changes.edges.len().max(1) as f64, counts)
        }
        false => Says::Maybe(counts),
    }
}

/// I2C, where every transfer holds an address and whole bytes, and the clock has nine pulses for each byte
/// and nearly no others. One that the recording's end cut off may have no address yet. A line that selects
/// a chip makes a START and a STOP too, but with no clock pulse of the STOP's own, so the last byte is cut
/// short. That or a transfer without an address is an error where most of the others are whole.
fn i2c(found: &[Found], clocks: &Line, changes: &Line) -> Says {
    let transfers = of(found, i2c::TRANSFER);
    let addresses = of(found, i2c::ADDRESS);
    let bytes = of(found, i2c::BYTE);
    let shifted = addresses.iter().chain(&bytes);
    let due = 18.0 * shifted.clone().filter(|f| f.item.cut.is_none()).count() as f64;
    let at_end = |t: &&&Found| t.item.cut == Some(CutBy::RecordingEnd);
    let begun = addresses.len() + transfers.iter().filter(at_end).count();
    let cut = shifted.clone().filter(|f| !f.whole()).count();
    let errors = transfers.len().saturating_sub(begun) + cut;
    let is = nearly_all(transfers.len(), errors)
        && (due * 0.95..=due * 1.2).contains(&(clocks.edges.len() as f64))
        && changes.mostly_in(&transfers, NEARLY_ALL);
    if !is {
        return Says::Not;
    }
    let within = changes.within(&transfers) as f64;
    let joined = |t: &&&Found| t.named(i2c::ENDED_BY, i2c::BY_START);
    let counts = Counts {
        transfers: Some(transfers.len() as u64),
        bytes: Some(bytes.len() as u64),
        unanswered: Some(of(found, i2c::NO_ANSWER).len() as u64),
        joined: Some(transfers.iter().filter(joined).count() as u64),
        errors: some(errors),
        ..Counts::default()
    };
    Says::Is(within / changes.edges.len().max(1) as f64, counts)
}
