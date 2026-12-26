//! An answer as a table for a screen. Only its rows start with no `#`.

use std::io::Write;

use anyhow::{Context, Result};
use escapement_tickwave_format::model::Ratio;

use super::{Asked, Closing, Form, Question, Row, Told, WRITING, Which};
use crate::look::words::{Clock, all_of, count, many, shown};

/// The most names a line lists, and the most places.
const NAMED: usize = 8;
/// Room for a length of time: four figures, a point, and a unit.
const LONG: usize = 8;

pub struct Text<W> {
    out: W,
    clock: Clock,
    /// How wide the ticks, the times and the channels' names are.
    widths: [usize; 3],
    /// Which edges each channel was asked for.
    edges: Vec<Which>,
}

impl<W: Write> Text<W> {
    pub fn new(out: W, question: &Question) -> Self {
        let [n, d] = question.recording.ticks_per_second;
        let timebase = Ratio::new(n, d).unwrap_or(Ratio::ONE);
        let clock = Clock::new(timebase, question.recording.length);
        let widest = |of: &dyn Fn(i64) -> String| {
            let wide = question.asked.span.map(|tick| of(tick).chars().count());
            wide[0].max(wide[1])
        };
        let names = question.asked.channels.iter();
        let names = names.map(|n| shown(n).chars().count()).max();
        Self {
            widths: [
                widest(&|t| t.to_string()).max("# tick".len()),
                widest(&|t| clock.column(t)),
                names.unwrap_or(0).max("channel".len()),
            ],
            edges: question.asked.edges.clone(),
            clock,
            out,
        }
    }

    fn line(&mut self, line: &str) -> Result<()> {
        writeln!(self.out, "{}", line.trim_end()).context(WRITING)
    }

    fn start_to_end(&self, [from, to]: [i64; 2]) -> String {
        format!("{} to {}", self.at(from), self.at(to))
    }

    fn at(&self, tick: i64) -> String {
        self.clock.at(tick, Ratio::ONE)
    }

    /// Where a channel wasn't recorded.
    fn unknown(&self, told: &Told) -> String {
        let u = &told.unknown;
        if u.count == 0 {
            return "no gap recorded".into();
        }
        let first = u.first.iter().take(NAMED);
        let first: Vec<String> = first.map(|&s| self.start_to_end(s)).collect();
        let more = match u.count - first.len() as u64 {
            0 => String::new(),
            more => format!(" and {} more", count(more)),
        };
        format!(
            "not recorded for {}: {}{more}",
            self.clock.long(u.ticks as f64, Ratio::ONE),
            first.join(", ")
        )
    }
}

impl<W: Write> Form for Text<W> {
    fn question(&mut self, question: &Question) -> Result<()> {
        let r = &question.recording;
        let id = r.content_id.as_deref().unwrap_or("not finished");
        let (length, tick) = (self.at(r.length), self.clock.tick());
        self.line(&format!(
            "# {}: {length}, ticks of {tick}, {id}",
            shown(&r.name)
        ))?;
        let asked = &question.asked;
        let cut = match asked.window {
            Some(_) => ", which is all the recording has of the window",
            None => "",
        };
        let span = self.start_to_end(asked.span);
        self.line(&format!("# {}, from {span}{cut}", what(asked)))?;
        let [tick, time, channel] = self.widths;
        let mut head = format!(
            "{:<tick$}  {:<time$}  {:<channel$}  {:<4}  {:<LONG$}",
            "# tick", "time", "channel", "to", "after"
        );
        for name in &asked.level_of {
            head += &format!("  {} before", shown(name));
        }
        self.line(&head)
    }

    fn row(&mut self, row: &Row) -> Result<()> {
        let [tick, time, channel] = self.widths;
        let since = row.since.map(|t| self.clock.long(t.0, Ratio::ONE));
        let mut line = format!(
            "{:>tick$}  {:>time$}  {:<channel$}  {:<4}  {:<LONG$}",
            row.tick,
            self.clock.column(row.tick),
            shown(row.channel),
            says(row.level),
            since.as_deref().unwrap_or("?")
        );
        for (name, level) in &row.level_of.0 {
            let wide = shown(name).chars().count() + " before".len();
            line += &format!("  {:<wide$}", says(*level));
        }
        line += match (row.edge, row.level) {
            (true, _) => "",
            (false, None) => "  not recorded from here",
            (false, Some(_)) => "  recorded from here",
        };
        self.line(&line)
    }

    fn closing(&mut self, closing: &Closing) -> Result<()> {
        let more = match closing.rows < closing.of {
            true => ": --limit all lists every one",
            false => "",
        };
        self.line(&format!("# {}{more}", cut(closing)))?;
        // Those that only --level-of names come last, and none of their edges were asked for.
        let edges: Vec<Which> = self.edges.clone();
        let edges = edges.into_iter().map(Some).chain(std::iter::repeat(None));
        for (told, which) in closing.channels.iter().zip(edges) {
            let starts = match told.starts {
                Some(true) => "high at the start",
                Some(false) => "low at the start",
                None => "not known at the start",
            };
            let what = match which {
                Some(Which::Rise) => "rise",
                Some(Which::Fall) => "fall",
                _ => "edge",
            };
            let edges = match told.edges {
                None => String::new(),
                Some(0) => format!(", no {what}s"),
                Some(n) => format!(", {}", many(n, what)),
            };
            let unknown = self.unknown(told);
            self.line(&format!(
                "# {}: {starts}{edges}, {unknown}",
                shown(&told.name)
            ))?;
        }
        Ok(())
    }
}

fn says(level: Option<bool>) -> &'static str {
    match level {
        Some(true) => "high",
        Some(false) => "low",
        None => "?",
    }
}

/// How much of the list there is.
pub fn cut(closing: &Closing) -> String {
    format!("{} of {}", count(closing.rows), many(closing.of, "row"))
}

/// Which edges were asked for: "Edges of SDA, rises of SCL".
fn what(asked: &Asked) -> String {
    let kinds = [
        (Which::Edge, "edges"),
        (Which::Rise, "rises"),
        (Which::Fall, "falls"),
    ];
    let kinds = kinds.map(|(which, says)| {
        let of = asked.channels.iter().zip(&asked.edges);
        let of: Vec<String> = of.filter(|w| *w.1 == which).map(|w| shown(w.0)).collect();
        (!of.is_empty()).then(|| format!("{says} of {}", all_of(&of, NAMED)))
    });
    let kinds: Vec<String> = kinds.into_iter().flatten().collect();
    let what = kinds.join(", ");
    what[..1].to_uppercase() + &what[1..]
}
