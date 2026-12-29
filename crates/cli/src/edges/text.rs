//! An answer as a table for a screen. Only its rows start with no `#`.

use std::io::Write;

use anyhow::{Context, Result};
use escapement_tickwave_format::model::Ratio;

use super::{Asked, Closing, Form, Has, Question, Row};
use crate::question::{NAMED, WRITING, Which, over, unrecorded};
use crate::words::{Clock, Values, all_of, count, many, shown};

/// Room for a length of time: four figures, a point, and a unit.
const LONG: usize = 8;
/// And for a value: a sign, seven figures, a point and a unit.
const VALUE: usize = 12;

pub struct Text<W> {
    out: W,
    clock: Clock,
    /// How wide the ticks, the times and the channels' names are.
    widths: [usize; 3],
    /// Which edges each channel was asked for.
    edges: Vec<Which>,
    /// How each channel beside the rows writes its values, by its name; None for a digital one.
    values: Vec<(String, Option<Values>)>,
}

impl<W: Write> Text<W> {
    pub fn new(out: W, question: &Question, values: Vec<(String, Option<Values>)>) -> Self {
        let clock = question.recording.clock();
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
            values,
            out,
        }
    }

    fn values(&self, name: &str) -> Option<&Values> {
        self.values.iter().find(|v| v.0 == name)?.1.as_ref()
    }

    /// How wide what stands beside the rows of channel `name` is.
    fn beside(&self, name: &str) -> usize {
        let head = shown(name).chars().count() + " before".len();
        match self.values(name) {
            Some(_) => head.max(VALUE),
            None => head,
        }
    }

    /// What channel `name` `has`, in words; None where it isn't known.
    fn says(&self, name: &str, has: Has) -> Option<String> {
        match has {
            Has::Level(level) => level.map(|_| says(level).to_owned()),
            Has::Value(value) => Some(self.values(name)?.say(value?)),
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
        let over = over(&self.clock, asked.span, asked.window);
        self.line(&format!("# {}, {over}", what(asked)))?;
        let [tick, time, channel] = self.widths;
        let mut head = format!(
            "{:<tick$}  {:<time$}  {:<channel$}  {:<4}  {:<LONG$}",
            "# tick", "time", "channel", "to", "after"
        );
        for name in &asked.level_of {
            let wide = self.beside(name);
            head += &format!("  {:<wide$}", format!("{} before", shown(name)));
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
        for (name, has) in &row.level_of.0 {
            let (wide, says) = (self.beside(name), self.says(name, *has));
            line += &format!("  {:<wide$}", says.as_deref().unwrap_or("?"));
        }
        line += match (row.edge, row.level) {
            (true, _) => "",
            (false, None) => "  not recorded from here",
            (false, Some(_)) => "  recorded from here",
        };
        self.line(&line)
    }

    fn closing(&mut self, closing: &Closing) -> Result<()> {
        self.line(&format!("# {}", cut(closing)))?;
        // Those that only --level-of names come last, and none of their edges were asked for.
        let edges: Vec<Which> = self.edges.clone();
        let edges = edges.into_iter().map(Some).chain(std::iter::repeat(None));
        for (told, which) in closing.channels.iter().zip(edges) {
            let starts = self.says(&told.name, told.starts);
            let starts = starts.as_deref().unwrap_or("not known");
            let what = which.unwrap_or(Which::Edge).word();
            let edges = match told.edges {
                None => String::new(),
                Some(0) => format!(", no {what}s"),
                Some(n) => format!(", {}", many(n, what)),
            };
            let unknown = unrecorded(&self.clock, &told.unknown);
            self.line(&format!(
                "# {}: {starts} at the start{edges}, {unknown}",
                shown(&told.name)
            ))?;
        }
        Ok(())
    }
}

pub fn says(level: Option<bool>) -> &'static str {
    match level {
        Some(true) => "high",
        Some(false) => "low",
        None => "?",
    }
}

/// How much of the list there is, and how to have all of it.
pub fn cut(closing: &Closing) -> String {
    let more = match closing.rows < closing.of {
        true => ": --limit all lists every one",
        false => "",
    };
    format!(
        "{} of {}{more}",
        count(closing.rows),
        many(closing.of, "row")
    )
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
