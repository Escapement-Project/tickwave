//! The readout's lines as the web view's readout gives them (web/src/elements/readout.ts): words,
//! and figures in the figures font, read out as one text.

use eframe::egui::{self, TextFormat, text::LayoutJob};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::readouts::{
    PeriodStats, clock_note, format_clock_rate, format_count, format_source_interval,
};

/// What a figure reads before it is read.
pub const WAITING: &str = "…";
/// What a figure reads where there is none.
pub const NONE: &str = "\u{2013}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Words(String),
    Figures(String),
    /// A figure as wide as `widest` takes, so the line holds its place as it changes.
    Held {
        text: String,
        widest: String,
    },
}

impl Part {
    pub fn text(&self) -> &str {
        match self {
            Part::Words(t) | Part::Figures(t) | Part::Held { text: t, .. } => t,
        }
    }
}

pub fn words(text: impl Into<String>) -> Part {
    Part::Words(text.into())
}

pub fn figures(text: impl Into<String>) -> Part {
    Part::Figures(text.into())
}

/// A name and its figure: "count 29".
pub fn item(name: &str, value: impl Into<String>) -> [Part; 2] {
    [words(name), figures(value)]
}

/// A line of parts, a space between each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line(pub Vec<Part>);

impl Line {
    /// As plain text, as the web's line reads: a held figure without its room.
    pub fn text(&self) -> String {
        let parts: Vec<&str> = self.0.iter().map(Part::text).collect();
        parts.join(" ")
    }

    fn job(&self, ui: &egui::Ui, palette: &Palette) -> LayoutJob {
        let color = ui.visuals().text_color();
        let body = egui::TextStyle::Body.resolve(ui.style());
        let format = |font| TextFormat {
            valign: egui::Align::Center,
            ..TextFormat::simple(font, color)
        };
        let mut job = LayoutJob::default();
        for (i, part) in self.0.iter().enumerate() {
            if i > 0 {
                job.append(" ", 0.0, format(body.clone()));
            }
            let (text, font) = match part {
                Part::Words(t) => (t.clone(), body.clone()),
                Part::Figures(t) => (t.clone(), palette.figures.clone()),
                // The figures font is monospaced: a character holds a character's room.
                Part::Held { text, widest } => {
                    let room = widest.chars().count().saturating_sub(text.chars().count());
                    (
                        format!("{text}{}", "\u{a0}".repeat(room)),
                        palette.figures.clone(),
                    )
                }
            };
            job.append(&text, 0.0, format(font));
        }
        job
    }

    /// Shows it as one label on one row, a polite live region, as the web's readout is.
    pub fn show(&self, ui: &mut egui::Ui, palette: &Palette) -> egui::Response {
        let label = egui::Label::new(self.job(ui, palette)).extend();
        let response = ui.add(label);
        live(ui, response.id);
        response
    }
}

/// `response`'s widget named `label` for a screen reader: the words of the label beside it, or
/// over its column.
pub fn named(ui: &egui::Ui, response: &egui::Response, label: &str) {
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
}

/// `text`'s width in `font`.
pub fn text_width(ui: &egui::Ui, text: &str, font: &egui::FontId) -> f32 {
    let color = ui.visuals().text_color();
    ui.fonts_mut(|f| f.layout_no_wrap(text.into(), font.clone(), color).size().x)
}

/// A screen reader reads `id`'s widget out as it changes.
pub fn live(ui: &egui::Ui, id: egui::Id) {
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });
}

/// Period figures as a readout gives them: their count, least, median and greatest, and the clock
/// they make, `m` the recording's ticks one of the channel's source's lasts.
pub fn period_items(stats: &PeriodStats, timebase: Ratio, m: Ratio) -> Vec<Part> {
    let interval = |ticks| format_source_interval(ticks, timebase, m);
    let median = match stats.source_median {
        Some(median) => figures(interval(median)),
        None => Part::Held {
            text: NONE.into(),
            widest: interval(stats.source_max),
        },
    };
    let mut parts = Vec::new();
    parts.extend(item("count", format_count(stats.count as i64)));
    parts.extend(item("min", interval(stats.source_min)));
    parts.extend([words("median"), median]);
    parts.extend(item("max", interval(stats.source_max)));
    let clock = format_clock_rate(stats, timebase, m);
    parts.extend(item("clock", clock.unwrap_or_else(|| NONE.into())));
    parts.push(words(clock_note(stats)));
    parts
}

/// A span's gaps as a readout says them, so neither its edge counts nor its periods read as
/// whole: "1 gap in span". None where there are none.
pub fn gap_note(n: usize) -> Option<String> {
    let s = if n == 1 { "" } else { "s" };
    (n > 0).then(|| format!("{} gap{s} in span", format_count(n as i64)))
}

/// What the readout says of a span with fewer than two rising edges with no gap between them.
pub const FEWER: &str = "fewer than two rising edges";

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_egui::view::readouts::PeriodCounter;

    /// Past the distinct cap a median is a "–" held as wide as the max, which it can't be wider
    /// than, in the figures font; the line's text has it plain.
    #[test]
    fn a_held_figure_takes_its_widest_forms_room() {
        // Periods of 10 and 20 ticks, past a cap of one distinct period.
        let mut counter = PeriodCounter::new(false, 1);
        for tick in [0, 5, 10, 17, 30] {
            counter.edge(tick);
        }
        let stats = counter.stats().unwrap();
        assert_eq!(stats.source_median, None);
        let line = Line(period_items(
            &stats,
            Ratio::integer(1_000_000_000).unwrap(),
            Ratio::ONE,
        ));
        assert_eq!(
            line.text(),
            "count 2 min 10\u{a0}ns median – max 20\u{a0}ns clock 67\u{a0}MHz mean of 2 \
             periods: no median, and pauses not set aside, past 2,097,152 distinct periods"
        );
        let ctx = egui::Context::default();
        let palette = Palette::from_visuals(&ctx.style_of(egui::Theme::Light).visuals);
        let mut sections = vec![];
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let job = line.job(ui, &palette);
            for s in &job.sections {
                let text = &job.text[s.byte_range.start.0..s.byte_range.end.0];
                sections.push((text.to_owned(), s.format.font_id == palette.figures));
            }
        })
        .drop_without_applying_deltas();
        // Words and the spaces between parts in the body font, each figure in the figures font,
        // "20 ns" five characters wide.
        let figure = |t: &str| (t.to_owned(), true);
        let words = |t: &str| (t.to_owned(), false);
        assert_eq!(
            sections[..9],
            [
                words("count "),
                figure("2"),
                words(" min "),
                figure("10\u{a0}ns"),
                words(" median "),
                figure("–\u{a0}\u{a0}\u{a0}\u{a0}"),
                words(" max "),
                figure("20\u{a0}ns"),
                words(" clock "),
            ]
        );
    }

    /// Periods of 1,000 of the source's ticks, each lengthened or shortened by 100 ppm.
    #[test]
    fn period_figures_count_the_sources_ticks() {
        let edges = [0, 250, 1000, 1250, 2000];
        let mut counter = PeriodCounter::new(false, 8);
        for tick in edges {
            counter.edge(tick);
        }
        assert!(counter.fences());
        for tick in edges {
            counter.again(tick);
        }
        let stats = counter.stats().unwrap();
        let text = |ppm: u64| {
            let m = Ratio::new(ppm, 10_000).unwrap();
            let line = Line(period_items(
                &stats,
                Ratio::integer(1_000_000_000).unwrap(),
                m,
            ));
            line.text().replace('\u{a0}', " ")
        };
        assert_eq!(
            text(10_001),
            "count 2 min 1.000 µs median 1.000 µs max 1.000 µs clock 999.9 kHz mean of 2 periods"
        );
        assert_eq!(
            text(9_999),
            "count 2 min 999.9 ns median 999.9 ns max 999.9 ns clock 1.0001 MHz mean of 2 periods"
        );
    }

    #[test]
    fn a_gap_note_counts_the_gaps() {
        assert_eq!(gap_note(0), None);
        assert_eq!(gap_note(1).as_deref(), Some("1 gap in span"));
        assert_eq!(gap_note(1234).as_deref(), Some("1,234 gaps in span"));
    }
}
