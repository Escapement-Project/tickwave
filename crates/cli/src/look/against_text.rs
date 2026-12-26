//! An [`Against`] in words, for a screen.

use escapement_tickwave_format::model::Ratio;

use super::against::{
    Against, Axis, Compared, Earlier, Edges, Event, Held, Lengths, NotCompared, Pair, What,
};
use super::answer::{Edge, Port};
use super::text::{FEW, ROWS, Side, TICK, counts};
use crate::question::{Span, Ticks, Unknown, factor};
use crate::words::{Clock, Values, acts, all_of, count, figures, many, percent, quoted, shown};

/// Writes `against` for a reader. `files` are the recordings as a command takes them.
pub fn say(against: &Against, files: Pair<&str>, detail: bool) -> String {
    let of = Pair::new(&against.recording, &against.against);
    let timebase = of.map(|r| {
        let [num, den] = r.ticks_per_second;
        Ratio::new(num, den).unwrap_or(Ratio::ONE)
    });
    let length = of.map(|r| r.length);
    let text = Text {
        against,
        axis: Axis::new(timebase, length).lined_up(against.lined_up.as_ref()),
        side: timebase.zip(length).map(|(timebase, length)| Side {
            clock: Clock::new(timebase, length),
            detail,
        }),
        name: of.map(|r| shown(&r.name)),
        files,
    };
    let mut out = text.recordings();
    out.extend(text.lined_up());
    out.extend(text.differ());
    out.extend(text.alike());
    out.extend(text.not_compared());
    out.extend(text.next());
    out.join("\n") + "\n"
}

struct Text<'a> {
    against: &'a Against,
    axis: Axis,
    side: Pair<Side>,
    name: Pair<String>,
    files: Pair<&'a str>,
}

/// The first forty of `rows`, and how many more there are.
fn cut(mut rows: Vec<Vec<String>>, what: &str) -> Vec<String> {
    let left = rows.len().saturating_sub(ROWS);
    rows.truncate(ROWS);
    let mut rows = rows.concat();
    if left > 0 {
        rows.push(format!(
            "and {} more {what}, which --json gives",
            count(left as u64)
        ));
    }
    rows
}

/// Names as a line lists them, eight at most.
fn names(of: &[String]) -> String {
    let shown: Vec<String> = of.iter().map(|n| shown(n)).collect();
    all_of(&shown, 8)
}

impl Text<'_> {
    /// What is so in each: "2.1 ms in a.vcd, 121.6 us in b.vcd".
    fn each(&self, of: &Pair<String>, between: &str) -> String {
        let Pair { recording, against } = self.name.as_ref().zip(of.as_ref());
        let one = |(name, said): (&String, &String)| format!("{said} in {name}");
        format!("{}{between}{}", one(recording), one(against))
    }

    /// Lengths of each, in its own ticks.
    fn long(&self, lasts: Pair<Ticks>, step: Pair<Ratio>) -> Pair<String> {
        let sides = self.side.as_ref().zip(lasts.zip(step));
        sides.map(|(side, (ticks, step))| side.clock.long(ticks.0.abs(), step))
    }

    fn recordings(&self) -> Vec<String> {
        let a = self.against;
        let of = Pair::new(&a.recording, &a.against);
        let line = of.zip(self.side.as_ref()).map(|(r, side)| {
            format!(
                "{}, ticks of {}, {}",
                side.at(r.length),
                side.clock.tick(),
                r.content_id.as_deref().unwrap_or("not finished")
            )
        });
        let mut lines = vec![
            format!("{}: {}", self.name.recording, line.recording),
            format!("against {}: {}", self.name.against, line.against),
            format!(
                "Both have {}.",
                match a.channels.is_empty() {
                    true => "no channel of the same name".to_owned(),
                    false => names(&a.channels),
                }
            ),
        ];
        for n in &a.not_compared {
            if let NotCompared::OnlyInOne { channels } = n {
                let only = channels.as_ref().zip(self.name.as_ref());
                let only = only.map(|(channels, name)| match channels.is_empty() {
                    true => None,
                    false => Some(format!("Only {name} has {}.", names(channels))),
                });
                let only = [only.recording, only.against].into_iter().flatten();
                lines.push(only.collect::<Vec<_>>().join(" "));
            }
        }
        lines
    }

    fn lined_up(&self) -> Vec<String> {
        let a = self.against;
        if a.channels.is_empty() {
            return Vec::new();
        }
        let of = a.compared.zip(self.side.as_ref());
        let whole = a.compared.recording == [0, a.recording.length]
            && a.compared.against == [0, a.against.length];
        let stretch = of.map(|(span, side)| side.start_to_end(span));
        let Some(edge) = &a.lined_up else {
            let part = match whole {
                true => String::new(),
                false => format!(
                    " Compared {} of {} with all of {}.",
                    stretch.recording, self.name.recording, self.name.against
                ),
            };
            return vec![
                String::new(),
                format!(
                    "They aren't lined up: there's no edge in both, of a channel that was still before it, to do \
                 it by. So no times were compared, nor how many edges and bursts there are.{part}"
                ),
            ];
        };
        let at = edge.at.zip(self.side.as_ref());
        let at = at
            .zip(edge.source_tick)
            .map(|((at, side), step)| side.clock.at(at, step));
        let later = self.axis.here(0).map_or(0, |tick| -tick);
        let by = self.side.recording.at(later.saturating_abs());
        let moves = match later {
            0 => "the times of both are the same".to_owned(),
            later => format!(
                "a time in {} is {by} {}",
                self.name.against,
                if later > 0 { "later" } else { "earlier" }
            ),
        };
        let mut lines = vec![
            String::new(),
            format!(
                "Lined up where {}, at {}: {moves}. It's the earliest edge in both of a channel that was still \
             before it.",
                self.event(edge),
                self.each(&at, " and "),
            ),
        ];
        if !whole {
            let Pair { recording, against } = stretch.zip(self.name.as_ref());
            lines.push(format!(
                "Compared {} of {} with {} of {}.",
                recording.0, recording.1, against.0, against.1
            ));
        }
        lines
    }

    /// An edge as a clause: "VDD rises", "SCL first falls".
    fn event(&self, e: &Event) -> String {
        let how = if e.rises { "rises" } else { "falls" };
        let channel = shown(&e.channel);
        match (e.edge, e.edges) {
            (
                1,
                Pair {
                    recording: 1,
                    against: 1,
                },
            ) => format!("{channel} {how}"),
            (1, _) => format!("{channel} first {how}"),
            (n, _) => format!("{channel} {how} (its edge {n})"),
        }
    }

    fn differ(&self) -> Vec<String> {
        let a = self.against;
        if !a.differ.is_empty() {
            let rows = a.differ.iter().map(|c| self.difference(c)).collect();
            let title = vec![String::new(), "What differs".to_owned()];
            return [title, cut(rows, "differences")].concat();
        }
        let ids = [&a.recording, &a.against].map(|r| r.content_id.as_ref());
        let nothing = if a.channels.is_empty() {
            "So nothing was compared."
        } else if ids[0].is_some() && ids[0] == ids[1] {
            "Nothing differs: both hold the same, by their content id."
        } else {
            "Nothing differs that `look` measures. Something may still be wrong with either."
        };
        vec![String::new(), nothing.to_owned()]
    }

    fn difference(&self, c: &Compared) -> Vec<String> {
        let mut lines = match &c.what {
            What::Unlike { unlike } => {
                let sides = self.side.as_ref().zip(self.name.as_ref());
                let odd = unlike.as_ref().zip(sides).map(|(u, (side, name))| {
                    let mut lines = side.odd(u.as_ref()?);
                    lines[0] = format!("In {name} only, {}", lines[0]);
                    Some(lines)
                });
                odd.recording.or(odd.against).unwrap_or_default()
            }
            what => vec![self.sentence(what)],
        };
        for (k, line) in lines.iter_mut().enumerate() {
            *line = format!("{}{line}", if k == 0 { "  " } else { "    " });
        }
        lines
    }

    /// What differs, in both. Something unlike the rest has lines of its own.
    fn sentence(&self, what: &What) -> String {
        match what {
            What::Interval {
                from,
                to,
                lasts,
                or_from,
            } => self.interval(from, to, *lasts, or_from.as_ref()),
            What::Edges {
                channel,
                edges,
                source_tick,
            } => {
                let of = edges.as_ref().zip(self.side.as_ref().zip(*source_tick));
                let does = of.map(|(e, (side, step))| edges_of(e, side, step));
                format!("{}: {}", shown(channel), self.each(&does, "; "))
            }
            What::Reading {
                decoder,
                channels,
                read,
            } => {
                let not = || "doesn't read as that".to_owned();
                let read = read.map(|r| r.map_or_else(not, |c| counts(&c)));
                let name = decoder.to_uppercase();
                format!("{name}, {}: {}", on(channels), self.each(&read, "; "))
            }
            What::Length {
                channel,
                of,
                lasts,
                source_tick,
            } => {
                let long = self.each(&self.long(*lasts, *source_tick), ", ");
                let of = lasts_of(*of);
                format!("{}: {of} {long}{}", shown(channel), self.longer(*lasts))
            }
            What::Bursts { .. } | What::AnalogBursts { .. } => self.bursts(what),
            What::Level {
                channel,
                level,
                values,
            } => {
                let kept = level.zip(values.as_ref()).map(|(l, v)| kept(&l, v));
                format!("{}: {}", shown(channel), self.each(&kept, "; "))
            }
            What::Lag {
                channel,
                leader,
                rises,
                lag,
            } => format!(
                "{}: comes after {} {}, {}",
                shown(channel),
                shown(leader),
                if *rises { "rises" } else { "falls" },
                self.each(&self.lag(*lag), ", ")
            ),
            What::PicksUp {
                channel,
                leader,
                picks_up,
            } => {
                let by = match picks_up.recording {
                    true => &self.name.recording,
                    false => &self.name.against,
                };
                format!(
                    "{}: in {by} only, nothing drives it, by the look of it: it picks up {}",
                    shown(channel),
                    shown(leader)
                )
            }
            What::Unlike { .. } => String::new(),
        }
    }

    fn interval(
        &self,
        from: &Event,
        to: &Event,
        lasts: Pair<Ticks>,
        or: Option<&Earlier>,
    ) -> String {
        let long = self.long(lasts, coarser(from, to));
        let long = long
            .zip(lasts)
            .map(|(long, t)| format!("{long} {}", if t.0 < 0.0 { "before" } else { "after" }));
        let mut line = format!(
            "{} {} {} in {}, and {} it in {}",
            self.event(to),
            long.recording,
            self.event(from),
            self.name.recording,
            long.against,
            self.name.against
        );
        if let Some(or) = or {
            let long = self.long(or.lasts, coarser(&or.from, to));
            line += &format!(
                ". It may wait for another edge: after {} it's {} and {}",
                self.event(&or.from),
                long.recording,
                long.against
            );
        }
        line
    }

    fn lag(&self, lag: Pair<Span>) -> Pair<String> {
        let sides = lag.zip(self.side.as_ref());
        sides.map(|([least, most], side)| side.clock.between(least as f64, most as f64, TICK))
    }

    /// By how much a length of the other is longer, where that is too little to see at a glance.
    fn longer(&self, lasts: Pair<Ticks>) -> String {
        let s = self.axis.seconds(lasts.map(|t| t.0));
        let by = 100.0 * (s.against / s.recording - 1.0);
        match by.abs() < 10.0 {
            true => format!(
                ", {} % {}",
                figures(by.abs(), 2),
                if by > 0.0 { "longer" } else { "shorter" }
            ),
            false => String::new(),
        }
    }

    fn bursts(&self, what: &What) -> String {
        let mut said = Vec::new();
        let tell_count = |n: &Option<Pair<u64>>| {
            let count = n.map(|n| n.map(|n| many(n, "burst")));
            count.map(|n| self.each(&n, ", "))
        };
        let channel = match what {
            What::Bursts {
                channel,
                count,
                edges,
                apart,
                source_tick,
            } => {
                said.extend(tell_count(count));
                said.extend(edges.map(|edges| {
                    let of = edges.map(|n| format!("bursts of {}", many(n, "edge")));
                    self.each(&of, ", ")
                }));
                said.extend(apart.map(|apart| {
                    let of = apart.zip(self.side.as_ref().zip(*source_tick));
                    let of = of.map(|([least, most], (side, step))| {
                        format!("{} apart", side.clock.between(least.0, most.0, step))
                    });
                    self.each(&of, ", ")
                }));
                channel
            }
            What::AnalogBursts {
                channel,
                over,
                count,
                mean,
                values,
            } => {
                if let Some(count) = count {
                    let of = count.zip(over.zip(values.as_ref()));
                    let of = of.map(|(n, (over, values))| match over {
                        Some(over) => format!("{} over {}", many(n, "burst"), values.say(over)),
                        None => "none that high".to_owned(),
                    });
                    said.push(self.each(&of, ", "));
                }
                said.extend(mean.map(|mean| {
                    let of = mean.zip(values.as_ref());
                    let of = of.map(|(mean, v)| v.say(mean));
                    format!("a burst averages {}", self.each(&of, ", "))
                }));
                channel
            }
            _ => return String::new(),
        };
        format!("{}: {}", shown(channel), said.join("; "))
    }

    /// What was measured and is the same or nearly so, on a line.
    fn alike(&self) -> Vec<String> {
        let alike = &self.against.alike;
        if alike.is_empty() {
            return Vec::new();
        }
        let and = |of: Pair<String>| match of.recording == of.against {
            true => of.recording,
            false => format!("{} and {}", of.recording, of.against),
        };
        let one = |c: &Compared| match &c.what {
            What::Interval {
                from, to, lasts, ..
            } => {
                let how = if lasts.recording.0 < 0.0 {
                    "before"
                } else {
                    "after"
                };
                let long = and(self.long(*lasts, coarser(from, to)));
                format!("{} {long} {how} {}", self.event(to), self.event(from))
            }
            What::Length {
                channel,
                of,
                lasts,
                source_tick,
            } => {
                let long = and(self.long(*lasts, *source_tick));
                format!("{}: {} {long}", shown(channel), lasts_of(*of))
            }
            What::Level {
                channel,
                level,
                values,
            } => {
                let level = level.zip(values.as_ref());
                let level = level.map(|(l, v)| l.kept.map_or(String::new(), |l| v.say(l.median)));
                format!("{}: keeps to {}", shown(channel), and(level))
            }
            What::Lag {
                channel,
                leader,
                rises,
                lag,
            } => format!(
                "{} {} after {} {}",
                shown(channel),
                and(self.lag(*lag)),
                shown(leader),
                if *rises { "rises" } else { "falls" }
            ),
            _ => String::new(),
        };
        // The first is the furthest apart.
        let within = match alike[0].by.filter(|&by| by >= 0.0001) {
            Some(by) => format!(" to within {}", percent(figures(by, 2))),
            None => String::new(),
        };
        let mut said: Vec<String> = alike.iter().take(FEW).map(one).collect();
        if alike.len() > FEW {
            said.push(format!("{} more, as near or nearer", alike.len() - FEW));
        }
        vec![
            String::new(),
            format!("The same{within}: {}", said.join("; ")),
        ]
    }

    fn not_compared(&self) -> Vec<String> {
        let mut rows = Vec::new();
        let mut data = Vec::new();
        let mut unread = Vec::new();
        let mut samples = Vec::new();
        for n in &self.against.not_compared {
            match n {
                // The first lines have it.
                NotCompared::OnlyInOne { .. } => {}
                NotCompared::Data { channel, edges } => data.push(format!(
                    "{} ({} and {})",
                    shown(channel),
                    count(edges.recording),
                    count(edges.against)
                )),
                NotCompared::NotLookedAt { channel } => unread.push(shown(channel)),
                NotCompared::Samples { channel } => samples.push(shown(channel)),
                NotCompared::OtherKind { channel, kind } => {
                    let kind = kind.as_ref().map(|k| shown(k));
                    rows.push(format!("{}: {}", shown(channel), self.each(&kind, ", ")));
                }
                NotCompared::NotRecorded { channel, unknown } => {
                    rows.push(self.not_recorded(channel, unknown));
                }
                NotCompared::OnlyProtocols { tried } => {
                    let tried: Vec<String> = tried.iter().map(|t| t.to_uppercase()).collect();
                    rows.push(format!("Protocols other than {}", all_of(&tried, 8)));
                }
            }
        }
        let mut told = |of: &[String], what: &str| {
            if !of.is_empty() {
                rows.insert(0, format!("{what}: {}", all_of(of, 8)));
            }
        };
        told(&unread, "Worked out from others, or not readable");
        told(&samples, "Samples that keep to no level and have no bursts");
        told(&data, "Edges at other times, as other data would have them");
        if rows.is_empty() {
            return rows;
        }
        let rows = rows.into_iter().map(|r| vec![format!("  {r}")]).collect();
        let title = vec![String::new(), "What wasn't compared".to_owned()];
        [title, cut(rows, "such things")].concat()
    }

    fn not_recorded(&self, channel: &str, unknown: &Pair<Unknown>) -> String {
        let sides = unknown
            .as_ref()
            .zip(self.side.as_ref().zip(self.name.as_ref()));
        let lost = sides.map(|(u, (side, name))| {
            (u.count > 0).then(|| {
                let long = side.clock.long(u.ticks as f64, TICK);
                let places = side.places(u.first.iter().map(|&s| side.start_to_end(s)), u.count);
                format!("not recorded for {long} of {name}, {places}")
            })
        });
        let lost: Vec<String> = [lost.recording, lost.against]
            .into_iter()
            .flatten()
            .collect();
        format!("{}: {}", shown(channel), lost.join("; "))
    }

    fn next(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let files = [self.files.recording, self.files.against];
        // A name that acts on a terminal has no place in a line to copy.
        let pastes: Vec<&str> = files.into_iter().filter(|f| !f.chars().any(acts)).collect();
        if pastes.is_empty() {
            return lines;
        }
        lines.extend(
            [
                "",
                "Next",
                "  each by itself, with what wasn't looked at in it:",
            ]
            .map(String::from),
        );
        lines.extend(
            pastes
                .iter()
                .map(|f| format!("    tickwave look {}", quoted(f))),
        );
        let see = self.against.differ.iter().find_map(|c| c.see);
        if let Some(see) = see.filter(|_| pastes.len() == 2) {
            lines.push(
                "  a picture of the same stretch of both, where the first of these differs:".into(),
            );
            let sides = [
                (see.recording, &self.side.recording),
                (see.against, &self.side.against),
            ];
            for (k, (file, (see, side))) in files.into_iter().zip(sides).enumerate() {
                lines.push(format!(
                    "    tickwave render {} --window {} -o look-{}.png",
                    quoted(file),
                    side.clock.window(see[0], see[1]),
                    k + 1
                ));
            }
        }
        lines
    }
}

/// What a channel's edges are, or the level it's at where it has none.
fn edges_of(e: &Edges, side: &Side, step: Ratio) -> String {
    let at = |tick| side.clock.at(tick, step);
    let level = |high| if high { "high" } else { "low" };
    match (&e.first[..], e.starts) {
        ([], Some(high)) => format!("{} throughout", level(high)),
        ([], None) => "no edges".to_owned(),
        (first, starts) if first.len() as u64 == e.count && first.len() <= FEW => {
            let one = |e: &Edge| {
                format!(
                    "{} at {}",
                    if e.rises { "rises" } else { "falls" },
                    at(e.at)
                )
            };
            let edges: Vec<String> = first.iter().map(one).collect();
            let starts = starts.map_or(String::new(), |high| format!("starts {}, ", level(high)));
            format!("{starts}{}", edges.join(", "))
        }
        ([first, ..], _) => format!("{} from {}", many(e.count, "edge"), at(first.at)),
    }
}

/// What an analog channel does, where the other keeps to a level that it doesn't.
fn kept(level: &Held, values: &Values) -> String {
    match level.kept {
        Some(k) => format!(
            "keeps to {} for {} of the time",
            values.say(k.median),
            percent(k.share)
        ),
        None => format!(
            "goes from {} to {} and keeps to nothing near that",
            values.say(level.least),
            values.say(level.most)
        ),
    }
}

fn lasts_of(of: Lengths) -> &'static str {
    match of {
        Lengths::Pulses => "pulses of",
        Lengths::HighPulses => "high pulses of",
        Lengths::LowPulses => "low pulses of",
        Lengths::PulseUnit => "pulses of whole multiples of",
    }
}

fn on(channels: &[Port]) -> String {
    match channels {
        [only] => shown(&only.channel),
        channels => {
            let on = channels
                .iter()
                .map(|p| format!("{} as {}", shown(&p.channel), p.port));
            all_of(&on.collect::<Vec<_>>(), 4)
        }
    }
}

/// The larger of two edges' source's ticks, in each.
fn coarser(a: &Event, b: &Event) -> Pair<Ratio> {
    a.source_tick
        .zip(b.source_tick)
        .map(|(a, b)| if factor(a) < factor(b) { b } else { a })
}
