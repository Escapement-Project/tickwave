//! An answer as tables for a screen. Only their rows start with no `#`.

use escapement_tickwave_format::model::Ratio;

use super::{Answer, Goes, Has, LeftOut, Row, Told};
use crate::edges::says;
use crate::question::{Class, Ticks, over, unrecorded};
use crate::words::{Clock, Values, count, many, shown};

/// The most lengths listed.
const LISTED: usize = 40;

/// Writes `answer` for a reader.
pub fn say(answer: &Answer) -> String {
    let text = Text {
        clock: answer.question.recording.clock(),
        answer,
    };
    let mut lines = vec![text.answer.question.heading(&text.clock), text.asked()];
    lines.extend(text.figures());
    lines.extend(text.warnings());
    lines.extend(text.lengths());
    lines.push(text.left_out());
    if answer.closing.two_sources {
        let names = text.names();
        lines.push(format!(
            "# {names} were recorded by two instruments: a time between them is only as good as the \
             merge that lined them up"
        ));
    }
    lines.extend(answer.closing.channels.iter().map(|c| text.channel(c)));
    lines.join("\n") + "\n"
}

struct Text<'a> {
    clock: Clock,
    answer: &'a Answer,
}

/// `rows` in columns under the names in `head`. The columns in `right` end at their right.
fn table(head: &[&str], rows: &[Vec<String>], right: &[usize]) -> Vec<String> {
    // The head's line starts with a #, which its first name makes room for.
    let head: Vec<String> = (head.iter().enumerate())
        .map(|(i, name)| format!("{}{name}", if i == 0 { "  " } else { "" }))
        .collect();
    let wide = |i: usize| {
        let cells = rows.iter().map(|r| &r[i]).chain([&head[i]]);
        cells.map(|cell| cell.chars().count()).max()
    };
    let widths: Vec<usize> = (0..head.len()).filter_map(wide).collect();
    let line = |row: &Vec<String>| {
        let cells = row.iter().zip(&widths).enumerate();
        let cells = cells.map(|(i, (cell, &wide))| match right.contains(&i) {
            true => format!("{cell:>wide$}"),
            false => format!("{cell:<wide$}"),
        });
        cells.collect::<Vec<_>>().join("  ").trim_end().to_owned()
    };
    let head = format!("#{}", &line(&head)[1..]);
    [head].into_iter().chain(rows.iter().map(line)).collect()
}

fn goes(way: Goes) -> &'static str {
    match way {
        Goes::Rise => "low to high",
        Goes::Fall => "high to low",
        Goes::LowAndBack => "low, and back",
        Goes::HighAndBack => "high, and back",
    }
}

impl Row {
    /// What tells it from the others, where there are any: the way it goes, or a channel's level.
    fn told_by(&self) -> Option<&'static str> {
        self.goes.map(goes).or(self.level.map(says))
    }
}

impl Text<'_> {
    fn long(&self, ticks: Ticks) -> String {
        self.clock.long(ticks.0, self.answer.step)
    }

    fn between(&self, least: Ticks, most: Ticks) -> String {
        self.clock.between(least.0, most.0, self.answer.step)
    }

    /// The values that `--between` was given.
    fn value(&self, value: f64) -> String {
        let unit = self.answer.question.asked.between.as_ref();
        let unit = unit.map(|b| b.unit.clone()).unwrap_or_default();
        let values = Values {
            unit,
            ..Values::default()
        };
        values.say(value)
    }

    /// What was measured, and where.
    fn asked(&self) -> String {
        let asked = &self.answer.question.asked;
        let name = shown(&asked.channel);
        let what = match (&asked.between, &asked.after, asked.edge) {
            (Some(b), ..) => {
                let [low, high] = [b.low, b.high].map(|v| self.value(v));
                format!("How long {name} takes from {low} to {high}, and back")
            }
            (_, Some(after), edge) => format!(
                "How long after {} of {} each {} of {name} comes",
                a(after.edge.word()),
                shown(&after.channel),
                edge.map_or("edge", |e| e.word())
            ),
            (_, _, edge) => {
                let edge = edge.map_or("rise", |e| e.word());
                format!("Periods of {name}, {edge} to {edge}")
            }
        };
        format!("# {what}, {}", over(&self.clock, asked.span, asked.window))
    }

    fn figures(&self) -> Vec<String> {
        let by = self.told_by();
        let mut names = vec!["count", "least", "nine tenths", "median", "most", "mean"];
        names.splice(0..0, by.as_deref());
        let mut rows = Vec::new();
        for row in &self.answer.rows {
            let long = |t: Option<Ticks>| t.map_or("-".into(), |t| self.long(t));
            let tenths = row.p5.zip(row.p95);
            let mut cells = vec![
                count(row.count),
                long(row.least),
                tenths.map_or("-".into(), |(a, b)| self.between(a, b)),
                long(row.median),
                long(row.most),
                row.mean
                    .map_or("-".into(), |mean| self.mean(mean, row.count)),
            ];
            cells.splice(0..0, row.told_by().map(str::to_owned));
            rows.push(cells);
        }
        table(&names, &rows, &[usize::from(by.is_some())])
    }

    /// The head over what tells the rows apart.
    fn told_by(&self) -> Option<String> {
        let row = &self.answer.rows[0];
        let level_of = self.answer.question.asked.level_of.as_deref();
        (row.goes.map(|_| "goes".to_owned())).or(level_of.map(shown))
    }

    /// Periods come one after another, so their sum is right to a tick or two where nothing was cut off,
    /// and their mean to that part of a tick. Other lengths are each off by up to a tick, all alike.
    fn mean(&self, mean: Ticks, count: u64) -> String {
        let (asked, step) = (&self.answer.question.asked, self.answer.step);
        let periods = asked.after.is_none() && asked.between.is_none();
        let runs = 1 + self.answer.closing.left_out.cut_off;
        let part = || {
            let (num, den) = (
                step.num().checked_mul(runs)?,
                step.den().checked_mul(count)?,
            );
            Ratio::new(num, den)
        };
        let step = part().filter(|_| periods).unwrap_or(step);
        self.clock.long(mean.0, step)
    }

    /// Where a figure isn't what it may be taken for.
    fn warnings(&self) -> Vec<String> {
        let mut said = Vec::new();
        for row in &self.answer.rows {
            let these = match (row.goes, self.told_by(), row.told_by()) {
                (Some(way), ..) => goes(way).to_owned(),
                (None, Some(channel), Some(level)) => format!("those with {channel} {level}"),
                _ => "these".to_owned(),
            };
            if let (true, Some(p5), Some(p95)) = (row.mixed, row.p5, row.p95) {
                said.push(format!(
                    "# No one figure stands for {these}: nine tenths of them last {}",
                    self.between(p5, p95)
                ));
            }
            if !row.exact {
                said.push(format!(
                    "# More than 65,536 lengths of {these} differ: the median and the nine tenths are \
                     within 1/64"
                ));
            }
            if let (Some(way), Some(f)) = (row.goes, &row.farthest) {
                said.push(format!(
                    "# {}: got as far as {}, at tick {}, {}",
                    goes(way),
                    self.sampled(f.value),
                    f.tick,
                    self.clock.at(f.tick, Ratio::ONE)
                ));
            }
        }
        said
    }

    /// Each length, the shortest first, where there is more to them than the figures say.
    fn lengths(&self) -> Vec<String> {
        let rows = &self.answer.rows;
        if rows.iter().all(|r| r.lengths.len() < 2 && !r.mixed) {
            return Vec::new();
        }
        let by = self.told_by();
        let mut names = vec!["count", "length", "first tick", "time"];
        names.splice(0..0, by.as_deref());
        let all: Vec<(&Row, &Class)> = rows
            .iter()
            .flat_map(|r| r.lengths.iter().map(move |c| (r, c)))
            .collect();
        let kept = kept(&all);
        let mut lines = Vec::new();
        for (row, class) in &kept {
            let mut cells = vec![
                count(class.count),
                self.between(class.least, class.most),
                class.first.to_string(),
                self.clock.column(class.first),
            ];
            cells.splice(0..0, row.told_by().map(str::to_owned));
            lines.push(cells);
        }
        let cut = (kept.len() < all.len()).then(|| {
            format!(
                "# {} of {} lengths: the shortest, the longest, and the commonest of the rest. --json has \
                 them all",
                kept.len(),
                count(all.len() as u64)
            )
        });
        let count = usize::from(by.is_some());
        let mut lines = table(&names, &lines, &[count, count + 2, count + 3]);
        lines.extend(cut);
        lines
    }

    fn left_out(&self) -> String {
        let asked = &self.answer.question.asked;
        let LeftOut {
            no_partner,
            not_followed,
            cut_off,
        } = self.answer.closing.left_out;
        let name = shown(&asked.channel);
        let edge = asked.edge.map_or("edge", |e| e.word());
        let said = match (&asked.between, &asked.after) {
            (Some(_), _) => [
                (
                    no_partner,
                    format!("{} under way at the start or the end", count(no_partner)),
                ),
                (cut_off, format!("{} with a gap on the way", count(cut_off))),
                (0, String::new()),
            ],
            (_, Some(after)) => {
                let (leader, first) = (shown(&after.channel), after.edge.word());
                let not_followed = not_followed.unwrap_or(0);
                [
                    (
                        no_partner,
                        format!(
                            "{} of {name} with no {first} of {leader} since the one before",
                            many(no_partner, edge)
                        ),
                    ),
                    (
                        not_followed,
                        format!(
                            "{} of {leader} with no {edge} of {name} before the next",
                            many(not_followed, first)
                        ),
                    ),
                    (
                        cut_off,
                        format!("{} cut off by a gap or an end", many(cut_off, "edge")),
                    ),
                ]
            }
            _ => [
                (
                    no_partner,
                    format!("the first {edge}, which has none before it"),
                ),
                (cut_off, format!("{} after a gap", many(cut_off, edge))),
                (0, String::new()),
            ],
        };
        let said: Vec<String> = said.into_iter().filter(|s| s.0 > 0).map(|s| s.1).collect();
        match said.is_empty() {
            true => "# Nothing was left out".into(),
            false => format!("# Left out: {}", said.join(", ")),
        }
    }

    fn names(&self) -> String {
        let names = self.answer.closing.channels.iter().map(|c| shown(&c.name));
        names.collect::<Vec<_>>().join(" and ")
    }

    /// A value that was sampled, to what its samples tell apart.
    fn sampled(&self, value: f64) -> String {
        match &self.answer.closing.channels[0].has {
            Has::Samples { values, .. } => values.say(value),
            Has::Edges { .. } | Has::Level { .. } => self.value(value),
        }
    }

    fn channel(&self, told: &Told) -> String {
        let has = match &told.has {
            Has::Edges { edge, edges: 0 } => format!("no {}s", edge.word()),
            Has::Edges { edge, edges } => many(*edges, edge.word()),
            Has::Level { starts: None } => "not known at the start".to_owned(),
            Has::Level { starts } => format!("{} at the start", says(*starts)),
            Has::Samples {
                samples,
                every,
                least,
                most,
                ..
            } => {
                let range = least.zip(*most).map(|(least, most)| {
                    format!(" from {} to {}", self.sampled(least), self.sampled(most))
                });
                format!(
                    "{}{}, one every {}",
                    many(*samples, "sample"),
                    range.unwrap_or_default(),
                    self.long(*every)
                )
            }
        };
        let unknown = unrecorded(&self.clock, &told.unknown);
        format!("# {}: {has}, {unknown}", shown(&told.name))
    }
}

/// The shortest and the longest of each row and the commonest of the rest, in the order they were in.
fn kept<'a>(all: &[(&'a Row, &'a Class)]) -> Vec<(&'a Row, &'a Class)> {
    let at_an_end = |row: &Row, class: &Class| {
        let ends = row.lengths.first().zip(row.lengths.last());
        ends.is_some_and(|(a, b)| class.first == a.first || class.first == b.first)
    };
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by_key(|&i| {
        let (row, class) = all[i];
        (!at_an_end(row, class), std::cmp::Reverse(class.count))
    });
    order.truncate(LISTED);
    order.sort_unstable();
    order.into_iter().map(|i| all[i]).collect()
}

/// `word` with the article it takes.
fn a(word: &str) -> String {
    match word.starts_with('e') {
        true => format!("an {word}"),
        false => format!("a {word}"),
    }
}
