//! An [`Answer`] in words, for a screen.

use super::answer::{
    Analog, AnalogBurst, Answer, Burst, Bursts, Channel, Class, Counts, Digital, Does, Follows,
    Near, NotLooked, Odd, Reading, Span, Stretch, Unknown, Unlike,
};
use super::timed;
use super::words::{Clock, all_of, count, many, percent, roundest, shown};
use crate::which::{Which, as_picked};
use crate::words::quoted;
use escapement_tickwave_format::model::Ratio;

/// The most rows of a list.
pub const ROWS: usize = 40;
/// How many lengths of a channel, and places of one thing, a line gives.
pub const FEW: usize = 4;
const PLACES: usize = 12;

/// Writes `answer` for a reader. `file` is the recording as a command takes it, and `detail` has every
/// burst and every length in place of the first few.
pub fn say(answer: &Answer, file: &str, detail: bool) -> String {
    let timebase = Ratio::new(
        answer.recording.ticks_per_second[0],
        answer.recording.ticks_per_second[1],
    );
    let mut text = Text {
        side: Side {
            clock: Clock::new(timebase.unwrap_or(Ratio::ONE), answer.recording.length),
            detail,
        },
        answer,
        file: quoted(file),
        // A name that acts on a terminal has no place in a line to copy.
        pastes: file.chars().all(|c| !super::words::acts(c)),
        pictures: 0,
        out: String::new(),
    };
    text.recording();
    text.list(&answer.channels, "channels", |t, c| t.channel(c));
    text.follows();
    text.unlike();
    text.reads_as();
    text.not_looked_at();
    text.next();
    text.out
}

struct Text<'a> {
    answer: &'a Answer,
    side: Side,
    file: String,
    pastes: bool,
    /// How many of the commands so far draw one, each to a file of its own.
    pictures: u32,
    out: String,
}

/// A kind of burst: how many there are, what one is like, and its lengths.
struct Kind {
    count: u64,
    like: String,
    lengths: Vec<String>,
}

/// Where the first of `count` bursts begins, and whether it may be part of a longer one.
fn from(count: u64, whole: bool, at: &str) -> String {
    let first = if count > 1 { "the first " } else { "" };
    let cut = if whole { "" } else { ", maybe cut off" };
    format!(", {first}from {at}{cut}")
}

/// One of the recording's ticks, as `step`s go.
pub const TICK: Ratio = Ratio::ONE;

/// Writes the places and the lengths of one recording.
pub struct Side {
    pub clock: Clock,
    /// Whether every place is given, or the first few.
    pub detail: bool,
}

impl Side {
    pub fn at(&self, tick: i64) -> String {
        self.clock.at(tick, TICK)
    }

    pub fn start_to_end(&self, [from, to]: Span) -> String {
        format!("{} to {}", self.at(from), self.at(to))
    }

    /// The first few places, and how many more there are.
    pub fn places(&self, at: impl Iterator<Item = String>, all: u64) -> String {
        let most = if self.detail { ROWS } else { PLACES };
        let said: Vec<String> = at.take(most).collect();
        match all.saturating_sub(said.len() as u64) {
            0 => said.join(", "),
            more => format!("{} and {} more", said.join(", "), count(more)),
        }
    }

    /// Something unlike the rest, and whose edges it lies beside, a line each.
    pub fn odd(&self, u: &Unlike) -> Vec<String> {
        let line = match &u.what {
            Odd::Pulses {
                pulse_unit: unit,
                pulses,
                places,
                at,
            } => {
                let last = if *pulses == 1 { "lasts" } else { "last" };
                let places_are = match pulses == places {
                    true => String::new(),
                    false => format!(", in {}", many(*places, "place")),
                };
                format!(
                    "{} that {last} no whole number of {}{places_are}: {}",
                    many(*pulses, "pulse"),
                    self.clock.long(unit.0, TICK),
                    self.places(at.iter().map(|&t| self.at(t)), *places)
                )
            }
            Odd::ExtraEdge { count, first } => {
                let one = |e: &super::answer::Extra| {
                    format!("{} (upside down to {})", self.at(e.at), self.at(e.until))
                };
                format!(
                    "by a guess, {} not on the wire, each with the clock upside down from there: {}",
                    many(*count, "edge"),
                    self.places(first.iter().map(one), *count)
                )
            }
            Odd::Bursts { of, alike, at } => {
                let others = match of - alike {
                    1 => "The other".to_owned(),
                    n => format!("The other {}", count(n)),
                };
                let at_each = at.iter().map(|&s| self.start_to_end(s));
                format!(
                    "{} of {} bursts are alike. {others}: {}",
                    count(*alike),
                    count(*of),
                    self.places(at_each, at.len() as u64)
                )
            }
        };
        let mut lines = vec![format!("{}: {line}", shown(&u.channel))];
        lines.extend(u.beside.iter().map(|n| self.near(n)));
        if !u.no_nearer.is_empty() {
            let names: Vec<String> = u.no_nearer.iter().map(|n| shown(n)).collect();
            lines.push(format!(
                "The edges of {} come no nearer than chance would have them",
                all_of(&names, 8)
            ));
        }
        lines
    }

    fn near(&self, n: &Near) -> String {
        let channel = shown(&n.channel);
        let how_many = match n.near == n.of {
            true if n.of == 1 => "It lies".to_owned(),
            true => format!("All {} lie", count(n.of)),
            false => format!("{} of the {} lie", count(n.near), count(n.of)),
        };
        let within = self.clock.long(n.within as f64, TICK);
        let median = self.clock.long(n.median.unsigned_abs() as f64, TICK);
        let side = match n.median {
            0 => "at it",
            m if m > 0 => "after it",
            _ => "before it",
        };
        let median = if n.median == 0 {
            String::new()
        } else {
            format!("{median} ")
        };
        format!(
            "{how_many} within {within} of an edge of {channel}, {median}{side} at the median. {channel} \
             has {}",
            many(n.edges, "edge")
        )
    }
}

impl Text<'_> {
    fn line(&mut self, line: &str) {
        self.out.push_str(line);
        self.out.push('\n');
    }

    fn title(&mut self, title: &str) {
        self.line("");
        self.line(title);
    }

    /// Each of `rows`, or the first forty and how many more there are.
    fn list<T>(&mut self, rows: &[T], what: &str, each: impl Fn(&mut Self, &T)) {
        for row in rows.iter().take(ROWS) {
            each(self, row);
        }
        if rows.len() > ROWS {
            let left = count((rows.len() - ROWS) as u64);
            self.line(&format!("and {left} more {what}, which --json gives"));
        }
    }

    fn at(&self, tick: i64) -> String {
        self.side.at(tick)
    }

    fn start_to_end(&self, span: Span) -> String {
        self.side.start_to_end(span)
    }

    fn recording(&mut self) {
        let r = &self.answer.recording;
        let tick = self.side.clock.tick();
        let id = r.content_id.as_deref().unwrap_or("not finished");
        let length = self.at(r.length);
        let channels = many(self.answer.channels.len() as u64, "channel");
        let channels = match self.answer.asked.channels.is_empty() {
            true => channels,
            false => format!("{channels} asked for"),
        };
        self.line(&format!(
            "{}: {length}, {channels}, ticks of {tick}, {id}",
            shown(&r.name)
        ));
        let span = self.answer.asked.span;
        let window = match span == [0, r.length] {
            true => String::new(),
            false => format!(" Only {} was looked at.", self.start_to_end(span)),
        };
        self.line(&format!("Times are from the capture's start.{window}"));
        self.line("");
    }

    fn channel(&mut self, c: &Channel) {
        let name = shown(&c.name);
        match &c.does {
            Does::Digital(d) => self.digital(&name, d),
            Does::Analog(a) => self.analog(&name, a),
            Does::Derived { from } => {
                let from: Vec<String> = from.iter().map(|n| shown(n)).collect();
                self.line(&format!("{name}: worked out from {}", all_of(&from, 2)));
            }
            Does::Unavailable => self.line(&format!("{name}: can't be read")),
        }
    }

    fn digital(&mut self, name: &str, d: &Digital) {
        let at = |tick| self.side.clock.at(tick, d.source_tick);
        let high = percent(d.high_share.unwrap_or(0.0));
        let starts = match d.starts {
            Some(true) => "starts high",
            Some(false) => "starts low",
            None => "isn't known at the start",
        };
        let few = d.first_edges.len() as u64 == d.edges;
        let line = match (d.first_edges.first(), d.last_edge) {
            (None, _) | (_, None) => match d.high_share {
                None => "nothing of it was recorded".into(),
                Some(1.0) => "high, no edges".into(),
                Some(0.0) => "low, no edges".into(),
                Some(_) => format!("no edges, high {high} of the time it was recorded"),
            },
            (Some(_), Some(_)) if few => {
                let edge = |e: &super::answer::Edge| {
                    format!(
                        "{} at {}",
                        if e.rises { "rises" } else { "falls" },
                        at(e.at)
                    )
                };
                let edges: Vec<String> = d.first_edges.iter().map(edge).collect();
                format!("{starts}, {}", edges.join(", "))
            }
            (Some(first), Some(last)) => format!(
                "{starts}, {} from {} to {}, high {high} of the time",
                many(d.edges, "edge"),
                at(first.at),
                at(last)
            ),
        };
        self.line(&format!("{name}: {line}"));
        if !few || self.side.detail {
            self.lengths(d);
        }
        if let Some(b) = &d.bursts {
            self.bursts(d, b);
        }
    }

    fn lengths(&mut self, d: &Digital) {
        let most_common = |classes: &[Class]| classes.iter().max_by_key(|c| c.count).copied();
        let of = |classes: &[Class]| self.classes(d, classes);
        let unit = match &d.pulse_unit {
            None => String::new(),
            Some(u) => {
                let nearly = if u.odd > 0 { "nearly all " } else { "" };
                format!(
                    ", {nearly}multiples of {}",
                    self.side.clock.long(u.ticks.0, d.source_tick)
                )
            }
        };
        let lines = match (most_common(&d.lengths.high), most_common(&d.lengths.low)) {
            (Some(high), Some(low)) => {
                let (a, b) = (high.median.0, low.median.0);
                let alike = (a - b).abs() <= (0.05 * a.max(b)).max(1.5 * d.step.0);
                match alike && !self.side.detail {
                    true => vec![format!("  pulses{unit}: {}", of(&d.lengths.all))],
                    false => vec![
                        format!("  high pulses{unit}: {}", of(&d.lengths.high)),
                        format!("  low pulses{unit}: {}", of(&d.lengths.low)),
                    ],
                }
            }
            (None, None) => Vec::new(),
            _ => vec![format!("  pulses{unit}: {}", of(&d.lengths.all))],
        };
        for line in lines {
            self.line(&line);
        }
    }

    /// The lengths that aren't pauses, the commonest first, and the one that takes the most time where
    /// that is another.
    fn classes(&self, d: &Digital, classes: &[Class]) -> String {
        let pause = d.bursts.as_ref().map_or(f64::INFINITY, |b| b.pauses[0].0);
        let mut classes: Vec<&Class> = classes.iter().filter(|c| c.least.0 < pause).collect();
        classes.sort_by_key(|c| std::cmp::Reverse(c.count));
        let most = if self.side.detail { ROWS } else { FEW };
        let one = |c: &&Class| {
            let long = self.side.clock.long(c.median.0, d.source_tick);
            format!("{long} × {}", count(c.count))
        };
        let mut line = classes
            .iter()
            .take(most)
            .map(one)
            .collect::<Vec<_>>()
            .join(", ");
        if classes.len() > most {
            line += &format!(
                " and {}",
                many((classes.len() - most) as u64, "other length")
            );
        }
        let longest = classes
            .iter()
            .max_by(|a, b| a.total.0.total_cmp(&b.total.0));
        if let (Some(commonest), Some(longest)) = (classes.first(), longest)
            && commonest.count > 1
            && longest.total.0 >= 2.0 * commonest.total.0
        {
            line += &format!(
                ". Those of {} take the most time, {} together",
                self.side.clock.long(longest.median.0, d.source_tick),
                self.side.clock.long(longest.total.0, d.source_tick)
            );
        }
        match classes.is_empty() {
            true => "all part of its pauses".into(),
            false => line,
        }
    }

    fn bursts(&mut self, d: &Digital, b: &Bursts) {
        let long = |c: &Class| self.side.clock.long(c.median.0, d.source_tick);
        let commonest = |k: &Burst| {
            let most = k.lengths.iter().max_by_key(|c| c.count)?;
            let all: u64 = k.lengths.iter().map(|c| c.count).sum();
            (2 * most.count > all).then(|| long(most))
        };
        // Said only where it tells one kind from another.
        let first = b.kinds.first().and_then(commonest);
        let differ = b.kinds.iter().any(|k| commonest(k) != first);
        let one = |k: &Burst| {
            let mostly = commonest(k).filter(|_| differ && !self.side.detail);
            Kind {
                count: k.count,
                like: format!(
                    "{}{}{}{}",
                    many(k.edges, "edge"),
                    match k.edges {
                        1 => String::new(),
                        _ => format!(" in {}", self.side.clock.long(k.length.0, d.source_tick)),
                    },
                    mostly.map_or(String::new(), |m| format!(", mostly {m} apart")),
                    from(
                        k.count,
                        k.whole,
                        &self.side.clock.at(k.first[0], d.source_tick)
                    ),
                ),
                lengths: (k.lengths.iter())
                    .map(|c| format!("{} × {}", long(c), count(c.count)))
                    .collect(),
            }
        };
        let kinds: Vec<Kind> = b.kinds.iter().map(one).collect();
        let apart = self
            .side
            .clock
            .between(b.pauses[0].0, b.pauses[1].0, d.source_tick);
        let head = format!("{} {apart} apart", many(b.count, "burst"));
        self.kinds(&head, &kinds, b.count, b.others);
    }

    /// Kinds of burst: all of them where there are few or they were asked for, else the commonest.
    fn kinds(&mut self, head: &str, kinds: &[Kind], all: u64, others: u64) {
        let says = |k: &Kind| match k.count {
            1 => format!("one has {}", k.like),
            n => format!("{} alike have {}", count(n), k.like),
        };
        let line = match kinds {
            [one] if one.count == all => format!("{head}, all alike: {}", one.like),
            _ if self.side.detail => {
                self.line(&format!("  {head}:"));
                for k in kinds {
                    self.line(&format!("    {}", says(k)));
                    if !k.lengths.is_empty() {
                        self.line(&format!("      {}", k.lengths.join(", ")));
                    }
                }
                if others > 0 {
                    self.line(&format!("    {} like none of these", count(others)));
                }
                return;
            }
            few if few.len() <= 3 && others == 0 => {
                let few: Vec<String> = few.iter().map(says).collect();
                format!("{head}: {}", few.join("; "))
            }
            several => match several.iter().rev().max_by_key(|k| k.count) {
                Some(k) if k.count > 1 => {
                    let rest = many(all - k.count, "other");
                    format!("{head}: {}; {rest}", says(k))
                }
                _ => format!("{head}, no two alike"),
            },
        };
        self.line(&format!("  {line}"));
    }

    fn analog(&mut self, name: &str, a: &Analog) {
        let say = |v: f64| a.values.say(v);
        let samples = many(a.samples, "sample");
        let line = match (a.least, a.most, a.mean) {
            (Some(least), Some(most), _) if least == most => {
                format!("{samples}, all {}", say(least))
            }
            (Some(least), Some(most), Some(mean)) => {
                let (least, most, mean) = (say(least), say(most), say(mean));
                format!("{samples}, {least} to {most}, {mean} on average")
            }
            _ => samples,
        };
        self.line(&format!("{name}: {line}"));
        if let [only] = &a.levels[..]
            && only.share == 1.0
        {
            self.line(&format!("  keeps to {} throughout", say(only.median)));
        } else if !a.levels.is_empty() {
            let level = |l: &super::answer::Level| {
                let sum = l
                    .of_sum
                    .map_or(String::new(), |s| format!(" and {} of its sum", percent(s)));
                format!(
                    "{} for {} of the time{sum}",
                    say(l.median),
                    percent(l.share)
                )
            };
            let most = if self.side.detail { ROWS } else { FEW };
            let mut levels: Vec<String> = a.levels.iter().take(most).map(level).collect();
            if a.levels.len() > most {
                levels.push(format!("{} more", a.levels.len() - most));
            }
            self.line(&format!("  keeps to {}", levels.join(", ")));
        }
        let Some(b) = &a.bursts else {
            return;
        };
        let one = |k: &AnalogBurst| {
            let [start, end] = k.first;
            let long = self.side.clock.long((end - start) as f64, TICK);
            let from = from(k.count, k.whole, &self.at(start));
            Kind {
                count: k.count,
                like: format!("{} on average for {long}{from}", say(k.mean)),
                lengths: Vec::new(),
            }
        };
        let kinds: Vec<Kind> = b.kinds.iter().map(one).collect();
        let head = format!("{} over {}", many(b.count, "burst"), say(b.over));
        self.kinds(&head, &kinds, b.count, b.others);
        if let [first, rest @ ..] = &b.between[..] {
            let most = if self.side.detail { ROWS } else { FEW };
            let mut line = format!("  {} between them", say(first.level));
            for x in rest.iter().take(most) {
                line += &format!(", {} from {}", say(x.level), self.at(x.from));
            }
            if rest.len() > most {
                line += &format!(" and {} more changes", rest.len() - most);
            }
            self.line(&line);
        }
    }

    fn follows(&mut self) {
        let answer = self.answer;
        if !answer.follows.is_empty() {
            self.title("Which follows which");
            self.list(&answer.follows, "followers", |t, f| t.follower(f));
        }
    }

    fn follower(&mut self, f: &Follows) {
        let (channel, leader) = (shown(&f.channel), shown(&f.leader));
        let after = |edges: &str| {
            let after = f.after.iter().enumerate().map(|(k, a)| {
                let how_many = match a.share {
                    s if s >= 0.995 => "nearly all".into(),
                    s => format!("about {:.0} %", 100.0 * s),
                };
                let of = if k == 0 {
                    format!(" of its {edges}")
                } else {
                    String::new()
                };
                let rises = if a.rises { "rises" } else { "falls" };
                match a.lag {
                    [0, 0] => format!("{how_many}{of} come as {leader} {rises}"),
                    [least, most] => {
                        let lag = self.side.clock.between(least as f64, most as f64, TICK);
                        format!("{how_many}{of} come {lag} after {leader} {rises}")
                    }
                }
            });
            after.collect::<Vec<_>>().join(", and ")
        };
        let line = match &f.picks_up {
            None => after("edges"),
            Some(p) => {
                let level = if p.rests { "high" } else { "low" };
                let [least, most] = p.pulses.map(|t| t.0);
                let long = self.side.clock.between(least, most, TICK);
                format!(
                    "rests {level} but for pulses of {long}, and {}. Nothing drives it, by the look of \
                     it: it picks up {leader}",
                    after("pulses")
                )
            }
        };
        self.line(&format!("  {channel}: {line}"));
    }

    fn unlike(&mut self) {
        let answer = self.answer;
        if answer.unlike.is_empty() {
            self.title("Nothing here stands out from the rest. Something may still be wrong.");
            return;
        }
        self.title("Unlike the rest");
        self.list(&answer.unlike, "things", |t, u| {
            for (k, line) in t.side.odd(u).iter().enumerate() {
                t.line(&format!("{}{line}", if k == 0 { "  " } else { "    " }));
            }
        });
    }

    fn reads_as(&mut self) {
        let answer = self.answer;
        if !answer.reads_as.is_empty() {
            self.title("Reads as");
            self.list(&answer.reads_as, "readings", |t, r| t.reading(r));
        }
    }

    fn reading(&mut self, r: &Reading) {
        let name = r.decoder.to_uppercase();
        let on = match &r.channels[..] {
            [only] => shown(&only.channel),
            channels => {
                let on = channels
                    .iter()
                    .map(|p| format!("{} as {}", shown(&p.channel), p.port));
                all_of(&on.collect::<Vec<_>>(), 4)
            }
        };
        let rate = r.measured_rate.map_or(String::new(), |rate| {
            format!(", at {} baud by its pulses", count(rate.round() as u64))
        });
        // A few thousand edges are tried, so the stretch isn't where the protocol ends.
        let tried = match r.read.len() + r.not_so.len() {
            1 => "the stretch that was tried",
            _ => "one of the stretches that were tried",
        };
        for (k, Stretch { span, counts }) in r.read.iter().enumerate() {
            let (read, answers) = (how_many(counts), answers(counts));
            let whole = *span == self.answer.asked.span;
            let over = self.start_to_end(*span);
            self.line(&match k {
                0 => {
                    let over = match whole {
                        true => " throughout".to_owned(),
                        false => format!(" from {over}, {tried}"),
                    };
                    format!(
                        "  {name}, {on}: {read}{over}{answers}, none with a decoding error{rate}"
                    )
                }
                _ => format!("    and {read} from {over}{answers}"),
            });
        }
        if !r.not_so.is_empty() {
            let spans: Vec<String> = r.not_so.iter().map(|&s| self.start_to_end(s)).collect();
            self.line(&format!("    but not as {name} from {}", all_of(&spans, 4)));
        }
        for (k, spec) in std::iter::once(&r.recipe).chain(&r.or_recipes).enumerate() {
            if self.pastes && !spec.chars().any(super::words::acts) {
                if k == 1 {
                    self.line("    and as well by");
                }
                let spec = quoted(spec);
                self.line(&format!(
                    "    tickwave decode {} -d {spec} --list",
                    self.file
                ));
            }
        }
    }

    fn not_looked_at(&mut self) {
        let answer = self.answer;
        let gaps = answer.channels.iter().filter(|c| c.unknown.count > 0);
        let gaps: Vec<&Channel> = gaps.collect();
        if !gaps.is_empty() || !answer.not_looked_at.is_empty() {
            self.title("What wasn't looked at");
            self.list(&gaps, "channels", |t, c| {
                t.not_recorded(&c.name, &c.unknown)
            });
            // A clock or two show what to do about the others.
            let mut steady: Vec<String> = Vec::new();
            let mut rows: Vec<&NotLooked> = Vec::new();
            for n in &answer.not_looked_at {
                match n {
                    NotLooked::ClockNeverPauses { clock, .. } => {
                        steady.push(shown(clock));
                        rows.extend((steady.len() <= 2).then_some(n));
                    }
                    n => rows.push(n),
                }
            }
            self.list(&rows, "such things", |t, n| t.not_looked(n));
            if let more @ [_, ..] = &steady[steady.len().min(2)..] {
                let clocks = if more.len() == 1 { "clock" } else { "clocks" };
                self.line(&format!(
                    "  The same goes for the {clocks} {}",
                    all_of(more, 8)
                ));
            }
        }
    }

    fn not_recorded(&mut self, channel: &str, u: &Unknown) {
        let lost = match u.samples {
            0 => String::new(),
            n => format!(", {} lost", many(n, "sample")),
        };
        let long = self.side.clock.long(u.ticks as f64, TICK);
        let first = u.first.iter().map(|&s| self.start_to_end(s));
        self.line(&format!(
            "  {}: not recorded for {long}{lost}: {}",
            shown(channel),
            self.side.places(first, u.count)
        ));
    }

    fn not_looked(&mut self, n: &NotLooked) {
        let names = |of: &[String]| {
            let shown: Vec<String> = of.iter().map(|n| shown(n)).collect();
            all_of(&shown, 8)
        };
        let line = match n {
            NotLooked::CannotRead { channel, reason } => {
                let reason = reason.as_deref().unwrap_or("this version can't read it");
                format!("{}: {}", shown(channel), shown(reason))
            }
            NotLooked::WorkedOut { channel } => format!(
                "{}: worked out from others, and its own values weren't looked at",
                shown(channel)
            ),
            NotLooked::ClockNeverPauses {
                clock,
                channels,
                see,
            } => {
                let go = if channels.len() == 1 { "goes" } else { "go" };
                let clock_is = shown(clock);
                let line = format!(
                    "Whether {} {go} with {clock_is} can't be told: {clock_is} never pauses, so every edge lies \
                     near one of its. To see them together:",
                    names(channels)
                );
                self.line(&format!("  {line}"));
                let draw = channels.iter().take(3).chain([clock]);
                let draw: Vec<&str> = draw.map(String::as_str).collect();
                self.render(*see, &draw, None);
                return;
            }
            NotLooked::TooMany { channels } => format!(
                "No protocol was tried on {}: only on the busiest channels",
                names(channels)
            ),
            NotLooked::OnlyProtocols { tried } => {
                let tried: Vec<String> = tried.iter().map(|t| t.to_uppercase()).collect();
                format!(
                    "Protocols other than {} weren't tried. `tickwave decoders` lists what there is",
                    all_of(&tried, 8)
                )
            }
        };
        self.line(&format!("  {line}"));
    }

    /// The command that draws `see`, of `channels` or of all, with the `lengths` of one's pulses.
    fn render(&mut self, see: Span, channels: &[&str], lengths: Option<&str>) {
        let names = channels.iter().any(|c| c.chars().any(super::words::acts));
        if !self.pastes || names {
            return;
        }
        let only: String = (channels.iter())
            .map(|c| format!(" --channel={}", quoted(c)))
            .chain(lengths.map(|c| format!(" --lengths={}", quoted(c))))
            .collect();
        let window = self.side.clock.window(see[0], see[1]);
        self.pictures += 1;
        self.line(&format!(
            "    tickwave render {} --window {window}{only} -o look-{}.png",
            self.file, self.pictures
        ));
    }

    fn next(&mut self) {
        if !self.pastes {
            return;
        }
        self.title("Next");
        let answer = self.answer;
        let odd = answer.unlike.first();
        let look = match &answer.asked.channels[..] {
            [] => {
                let named = |c: &&Channel| !c.name.chars().any(super::words::acts);
                let first = odd.and_then(|u| answer.channels.iter().find(|c| c.name == u.channel));
                let busiest = answer.channels.iter().max_by_key(|c| match &c.does {
                    Does::Digital(d) => d.edges,
                    Does::Analog(a) => a.samples,
                    _ => 0,
                });
                first.or(busiest).filter(named).map(|c| {
                    let dashes = if c.name.starts_with('-') { "-- " } else { "" };
                    let command =
                        format!("tickwave look {dashes}{} {}", self.file, quoted(&c.name));
                    (command, "every burst and length of one channel")
                })
            }
            _ => Some((format!("tickwave look {}", self.file), "every channel")),
        };
        if let Some((command, what)) = look {
            self.line(&format!("  {what}:"));
            self.line(&format!("    {command}"));
        }
        if let Some(channel) = odd_lengths(answer) {
            self.line(&format!(
                "  a picture of how long the pulses of {channel} last:"
            ));
            self.render(answer.asked.span, &[], Some(channel));
        } else if let Some((see, what)) = self.place() {
            self.line(&format!("  a picture of {what}:"));
            self.render(see, &[], None);
        }
        if let Some([channel, other]) = timed::after(answer) {
            let what = format!("how long after an edge of {other} the next of {channel} comes");
            self.measure(&what, channel, Some(other));
        }
        if let Some(clock) = timed::clock(answer) {
            let what = format!("the periods of {clock}, each length with where it first comes");
            self.measure(&what, clock, None);
        }
    }

    /// `what`, and the command that measures it: the periods of `channel`, or how long after `other`'s
    /// edges its own come.
    fn measure(&mut self, what: &str, channel: &str, other: Option<&str>) {
        let acts = |name: &str| name.chars().any(super::words::acts);
        if acts(channel) || other.is_some_and(acts) {
            return;
        }
        let which = match other {
            None => Which::Rise,
            Some(_) => Which::Edge,
        };
        let mut options = String::new();
        let [from, to] = self.answer.asked.span;
        if [from, to] != [0, self.answer.recording.length] {
            options += &format!(" --window {}", self.side.clock.window(from, to));
        }
        if let Some(other) = other {
            options += &format!(" --after={}", quoted(&format!("{other}:edge")));
        }
        let names = format!("{} {}", self.file, quoted(&as_picked(channel, which)));
        self.line(&format!("  {what}:"));
        self.line(&match channel.starts_with('-') {
            true => format!("    tickwave measure{options} -- {names}"),
            false => format!("    tickwave measure {names}{options}"),
        });
    }

    /// A window around the first odd place, or else the first burst or edge there is.
    fn place(&self) -> Option<(Span, &'static str)> {
        let odd = self.answer.unlike.first().and_then(|u| {
            Some(match &u.what {
                Odd::Pulses {
                    pulse_unit: unit,
                    at,
                    ..
                } => {
                    let at = *at.first()?;
                    self.around([at, at], 20.0 * unit.0)
                }
                Odd::ExtraEdge { first, .. } => {
                    let first = first.first()?;
                    self.around([first.at, first.at], 20.0 * first.short.0)
                }
                Odd::Bursts { at, .. } => self.beside(*at.first()?),
            })
        });
        if let Some(see) = odd {
            return Some((see, "the first odd place"));
        }
        self.answer.channels.iter().find_map(|c| match &c.does {
            Does::Digital(d) => match &d.bursts {
                Some(b) => Some((self.beside(b.kinds.first()?.first), "the first burst")),
                None => {
                    let at = d.first_edges.first()?.at;
                    let commonest = d.lengths.all.iter().max_by_key(|c| c.count);
                    let [start, end] = self.answer.asked.span;
                    let by = commonest.map_or((end - start) as f64 / 20.0, |c| 20.0 * c.median.0);
                    Some((self.around([at, at], by), "the first edges"))
                }
            },
            Does::Analog(a) => {
                let first = a.bursts.as_ref()?.kinds.first()?.first;
                Some((self.beside(first), "the first burst"))
            }
            _ => None,
        })
    }

    /// `span` with an eighth of it on each side.
    fn beside(&self, span: Span) -> Span {
        self.around(span, span[1].saturating_sub(span[0]) as f64 / 8.0)
    }

    /// `span` with about `by` on each side, to round times.
    fn around(&self, [from, to]: Span, by: f64) -> Span {
        let [start, end] = self.answer.asked.span;
        let by = (by as i64).max(2);
        let least = from.saturating_sub(by).max(start);
        let most = to.saturating_add(by).min(end);
        [
            roundest(least, from.saturating_sub(by / 2).max(least)),
            roundest(to.saturating_add(by / 2).min(most), most),
        ]
    }
}

/// The channel whose pulses are the first odd thing, if a command can name it. Its picture is of the
/// whole stretch: that has all the odd places, over the other channels' edges, where a picture of the
/// first place has one.
fn odd_lengths(answer: &Answer) -> Option<&str> {
    let first = answer.unlike.first()?;
    let names = !first.channel.chars().any(super::words::acts);
    (names && matches!(first.what, Odd::Pulses { .. })).then_some(&*first.channel)
}

/// What a decoder read, and who answered, as a sentence has it.
pub fn counts(c: &Counts) -> String {
    how_many(c) + &answers(c)
}

fn how_many(c: &Counts) -> String {
    let some = |n: Option<u64>, what: &str| n.filter(|&n| n > 0).map(|n| many(n, what));
    let read = [
        some(c.frames, "frame"),
        some(c.transfers, "transfer"),
        some(c.bytes, "byte"),
    ];
    let read: Vec<String> = read.into_iter().flatten().collect();
    all_of(&read, 3)
}

/// How many weren't answered as they should be, after a comma each.
fn answers(c: &Counts) -> String {
    let mut line = String::new();
    let answers = [
        (c.unanswered, "none", "not answered"),
        (c.waits, "all", "answered WAIT"),
        (c.faults, "all", "answered FAULT"),
    ];
    for (n, all, how) in answers {
        let Some(n) = n.filter(|&n| n > 0) else {
            continue;
        };
        line += &match Some(n) == c.transfers {
            true => format!(", {all} {}", how.trim_start_matches("not ")),
            false => format!(", {} {how}", count(n)),
        };
    }
    line
}
