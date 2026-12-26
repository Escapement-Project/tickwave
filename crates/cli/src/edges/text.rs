//! An answer as a table for a screen. Only its rows start with no `#`.

use std::io::Write;

use anyhow::{Context, Result};
use escapement_tickwave_format::model::Ratio;

use super::{Asked, Closing, Form, Question, Row};
use crate::look::words::{Clock, all_of, count, many, shown};
use crate::question::{NAMED, WRITING, from_to, unrecorded};
use crate::which::Which;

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
        let clock = question.clock();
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
}

impl<W: Write> Form for Text<W> {
    fn question(&mut self, question: &Question) -> Result<()> {
        self.line(&question.heading(&self.clock))?;
        let asked = &question.asked;
        let cut = match asked.window {
            Some(_) => ", which is all the recording has of the window",
            None => "",
        };
        let span = from_to(&self.clock, asked.span);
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
            let what = which.unwrap_or(Which::Edge).word();
            let edges = match told.edges {
                None => String::new(),
                Some(0) => format!(", no {what}s"),
                Some(n) => format!(", {}", many(n, what)),
            };
            let unknown = unrecorded(&self.clock, &told.unknown);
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
