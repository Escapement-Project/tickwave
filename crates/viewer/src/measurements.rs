//! The Measurements tab: what each channel does from cursor A to B, or reads at A, read on workers.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{self, RichText};
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::probe::{self, PulseFigures};
use escapement_tickwave_egui::view::readouts::{
    format_count, format_difference, format_interval, format_value,
};
use escapement_tickwave_egui::view::shape::ChannelShape;
use escapement_tickwave_egui::view::spans::ChannelPlace;
use escapement_tickwave_egui::view::{
    ChannelInfo, ChannelKind, ChannelStatistics, Error, Periods, Recording, Resolution,
    statistics_names, total_name,
};
use escapement_tickwave_egui::{Palette, Viewer};

use crate::lines::{
    FEWER, Line, NONE, Part, WAITING, figures, gap_note, item, live, period_items, words,
};
use crate::look;
use crate::pairs::{EveryPair, Reads, Went};
use crate::read::Read;

/// Between a card's lines.
const LINES: f32 = 5.0;

#[derive(Default)]
pub struct Measurements {
    cursor: Read<CursorAsk, CursorRead>,
    totals: Read<TotalsAsk, TotalsRead>,
    /// The cursor rows hold their last figures until the next are in.
    following: bool,
    stretch: Read<StretchAsk, StretchRead>,
    /// The digital channel whose periods the stretch's lines give, where it is shown; else the
    /// first digital row shown.
    chosen: Option<usize>,
    /// Every pair of edges like the cursors'.
    pub pairs: EveryPair,
    /// Their card is brought into sight once they show.
    pub to_pairs: bool,
}

/// The cursors' readings: each channel shown at A and B, and where B is placed, each digital
/// row's periods between them.
#[derive(Clone, PartialEq)]
struct CursorAsk {
    a: i64,
    b: Option<i64>,
    channels: Vec<usize>,
    digital: Vec<usize>,
}

struct CursorRead {
    rows: Vec<Row>,
    between: Vec<Result<Periods, Error>>,
}

/// The charge or the energy from one cursor to the other of each trace that has one. It goes through
/// every sample, so it has a read of its own, which the cursors' other figures don't wait for.
#[derive(Clone, PartialEq)]
struct TotalsAsk {
    span: Range<i64>,
    channels: Vec<usize>,
}

type TotalsRead = Vec<Result<ChannelStatistics, Error>>;

/// From one cursor to the other: each digital row's edges there, and the chosen one's periods.
#[derive(Clone, PartialEq)]
struct StretchAsk {
    span: Range<i64>,
    digital: Vec<usize>,
    chosen: Option<usize>,
}

struct StretchRead {
    /// Each digital row's edges, and how many of its gaps meet the stretch.
    counts: Vec<Result<(u64, usize), Error>>,
    periods: Option<Result<Periods, Error>>,
}

type Row = Result<Reading, Error>;

enum Reading {
    /// The value at A, at B and between them, each to its channel's digits.
    Analog([Option<String>; 3]),
    Digital(Option<PulseFigures>),
}

/// What the panel reads of the capture as the frame draws it.
pub struct Shown<'a> {
    /// The recording's, under the names their rows show.
    pub channels: Cow<'a, [ChannelInfo]>,
    /// Each channel's reading step, the ticks one tick of its source spans.
    pub steps: &'a [Ratio],
    /// The cursors' reading step: the finest source's tick, as the web's
    /// `readingStep` gives it for no channel.
    pub free: Ratio,
    pub timebase: Ratio,
    pub traces: Vec<usize>,
    pub lanes: &'a [usize],
    /// A and B where they are placed and their edge searches have finished, as reads take them.
    pub cursors: [Option<i64>; 2],
    /// Whether A is placed, its edge search perhaps still under way.
    pub placed: bool,
    /// Whether the reader is dragging one (`Cursors::moving`).
    pub moving: bool,
    /// From one cursor to the other (`Cursors::stretch`).
    pub stretch: Option<Range<i64>>,
    /// The statistics of a stretch between the cursors that the viewer's answer holds, and whether
    /// it is this one.
    pub statistics: Option<(bool, &'a [Option<ChannelStatistics>])>,
    /// What the capture's shaping does to its channels, as Save would.
    pub shape: Vec<ChannelShape>,
}

impl Shown<'_> {
    /// What the pairs of edges read.
    fn pairs<R>(&self, with: impl FnOnce(&Reads) -> R) -> R {
        with(&Reads {
            names: &|c| self.channels[c].name.clone(),
            timebase: self.timebase,
            shape: &self.shape,
        })
    }

    pub fn digital(&self) -> Vec<usize> {
        let digital = |c: &&usize| self.channels[**c].kind == ChannelKind::Digital;
        self.lanes.iter().filter(digital).copied().collect()
    }

    fn step(&self, channel: usize) -> Ratio {
        self.steps.get(channel).copied().unwrap_or(Ratio::ONE)
    }
}

/// What was pressed in the tab.
#[derive(Default)]
pub struct Did {
    /// Where a figure of the pairs' takes the cursors.
    pub went: Option<Went>,
    /// Every pair like this.
    pub every: bool,
}

/// A figure and its name.
type Named = (String, String);

impl Measurements {
    /// Reads what this frame's marks ask, where the tab is `open`, and the pairs. What the plot is
    /// to say, where the pairs' button found the cursors on no edge.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        viewer: &Arc<Viewer>,
        shown: &Shown,
        open: bool,
    ) -> Option<String> {
        let digital = shown.digital();
        let channels = shown.traces.iter().chain(shown.lanes).copied().collect();
        let [a, b] = shown.cursors;
        let cursor = a.filter(|_| open).map(|a| CursorAsk {
            a,
            b,
            channels,
            digital: if b.is_some() { digital.clone() } else { vec![] },
        });
        // While a drag moves a cursor over the same rows, they hold their last figures, and after
        // it until those of where it ended are in.
        let rows = |ask: &CursorAsk| (ask.channels.clone(), ask.digital.clone());
        let read = &self.cursor;
        let late = shown.statistics.is_some_and(|(this, _)| !this);
        let landing = read.job.is_some() || read.asked != cursor || late;
        self.following = (shown.moving || (self.following && landing))
            && read.asked.as_ref().map(rows) == cursor.as_ref().map(rows);
        let name = "tickwave cursor measurements";
        (self.cursor).ask(ctx, viewer, (cursor, self.following), name, read_cursor);
        let totals = (a.zip(b).filter(|_| open && !shown.moving)).map(|(a, b)| TotalsAsk {
            span: a.min(b)..a.max(b),
            channels: (shown.traces.iter().copied())
                .filter(|&c| total_name(&shown.channels[c].unit).is_some())
                .collect(),
        });
        let totals = totals.filter(|ask| !ask.channels.is_empty());
        let name = "tickwave cursor totals";
        self.totals
            .ask(ctx, viewer, (totals, false), name, read_totals);
        let chosen = self.chosen(&digital);
        let stretch = (shown.stretch.clone())
            .filter(|_| open)
            .map(|span| StretchAsk {
                span,
                digital,
                chosen,
            });
        // Held with the cursors' rows, and like them only over the same ones.
        let rows = |ask: &StretchAsk| (ask.digital.clone(), ask.chosen);
        let held =
            self.following && self.stretch.asked.as_ref().map(rows) == stretch.as_ref().map(rows);
        let name = "tickwave stretch measurements";
        self.stretch
            .ask(ctx, viewer, (stretch, held), name, read_stretch);
        shown.pairs(|reads| self.pairs.update(ctx, viewer, reads))
    }

    /// The recording has grown: what is read of it is read again.
    pub fn grew(&mut self) {
        self.cursor.grew();
        self.totals.grew();
        self.stretch.grew();
        self.pairs.grew();
    }

    /// Nothing is asked: `update` has nothing to read while the tab isn't open.
    pub fn at_rest(&self) -> bool {
        self.cursor.asked.is_none()
            && self.totals.asked.is_none()
            && self.stretch.asked.is_none()
            && self.pairs.at_rest()
    }

    /// The pairs' lines as plain text; none with no pairs asked for.
    #[cfg(test)]
    pub fn pairs_text(&self, shown: &Shown) -> Vec<String> {
        shown.pairs(|reads| self.pairs.text(reads))
    }

    /// The channel the stretch's periods are of: the chosen one where shown, else the first
    /// digital row shown, as the web's `measureFirstDigital`.
    fn chosen(&self, digital: &[usize]) -> Option<usize> {
        (self.chosen)
            .filter(|c| digital.contains(c))
            .or_else(|| digital.first().copied())
    }

    /// Why there is no reading at the cursors, where there is none.
    fn unread(&self, shown: &Shown) -> Option<String> {
        match (&self.cursor.problem, &self.cursor.asked) {
            (Some(problem), _) => Some(problem.clone()),
            (None, None) if shown.placed => Some("Reading cursor…".into()),
            (None, None) => Some("Place cursor A to measure channels.".into()),
            (None, Some(asked)) if asked.channels.is_empty() => {
                Some("Choose a channel to display.".into())
            }
            _ => None,
        }
    }

    /// The cursors' readings as asked, where there are any.
    fn at_cursors(&self) -> Option<&CursorAsk> {
        (self.cursor.asked.as_ref()).filter(|_| self.cursor.problem.is_none())
    }

    /// The periods from A to B of the `i`th digital channel asked.
    fn between(&self, shown: &Shown, i: usize, channel: usize) -> Vec<Part> {
        let read = self.cursor.answer.as_ref().map(|r| &r.between[i]);
        periods_parts(read, shown.timebase, shown.step(channel))
    }

    /// The stretch's periods, of the channel chosen for them.
    fn chosen_periods(&self, shown: &Shown, chosen: usize) -> Vec<Part> {
        let read = self.stretch.answer.as_ref();
        let periods = read.and_then(|r| r.periods.as_ref());
        periods_parts(periods, shown.timebase, shown.step(chosen))
    }

    /// How many edges the stretch holds of the `i`th digital channel.
    fn edges(&self, i: usize) -> Part {
        let read = self.stretch.answer.as_ref();
        match read.and_then(|r| r.counts.get(i)) {
            None => figures(WAITING),
            Some(Ok((n, gaps))) => {
                let s = if *n == 1 { "" } else { "s" };
                let edges = format!("{} edge{s}", format_count(*n as i64));
                let said: Vec<String> = [Some(edges), gap_note(*gaps)]
                    .into_iter()
                    .flatten()
                    .collect();
                figures(said.join(", "))
            }
            Some(Err(error)) => words(error.to_string()),
        }
    }

    /// Where the stretch lies, and its length.
    fn spans(shown: &Shown, span: &Range<i64>) -> [String; 2] {
        let at = |ticks| format_interval(ticks, shown.timebase, shown.free);
        let between = format!("{} to {}", at(span.start), at(span.end));
        [between, at(span.end - span.start)]
    }

    fn statistics(&self, shown: &Shown, channel: usize) -> Line {
        let read = (shown.statistics.filter(|(this, _)| *this || self.following))
            .map(|(_, s)| s.get(channel).and_then(Option::as_ref));
        statistics_line(&shown.channels[channel], read, shown.timebase)
    }

    /// What the tab shows as plain text, a line each in the web's words: the pairs, the cursors'
    /// readings, the periods between them, and what the stretch holds.
    pub fn text(&self, shown: &Shown) -> Vec<String> {
        let mut out = shown.pairs(|reads| self.pairs.text(reads));
        let mut say = |line: Line| out.push(line.text());
        let name = |c: usize| shown.channels[c].name.clone();
        if let Some(asked) = self.at_cursors() {
            let rows = (self.cursor.answer.as_ref()).map_or(&[][..], |r| &r.rows[..]);
            for (i, &c) in asked.channels.iter().enumerate() {
                match rows.get(i) {
                    None => say(Line(vec![words(name(c)), figures(WAITING)])),
                    Some(row) => {
                        let total = self.total(shown, asked, i);
                        cursor_line(&shown.channels[c], row, asked.b.is_some(), total)
                            .into_iter()
                            .for_each(&mut say);
                    }
                }
            }
            for (i, &c) in asked.digital.iter().enumerate() {
                let mut line = vec![words(format!("{} from A to B", name(c)))];
                line.extend(self.between(shown, i, c));
                say(Line(line));
            }
        }
        let Some(span) = &shown.stretch else {
            return out;
        };
        let [between, long] = Self::spans(shown, span);
        let mut stretch = Vec::from(item("A to B", between));
        stretch.extend(item("Δt", long));
        say(Line(stretch));
        let digital = shown.digital();
        if let Some(chosen) = self.chosen(&digital) {
            let counts = digital.iter().enumerate();
            say(Line(
                counts
                    .flat_map(|(i, &c)| [words(name(c)), self.edges(i)])
                    .collect(),
            ));
            let mut line = vec![words(format!("Periods of {}", name(chosen)))];
            line.extend(self.chosen_periods(shown, chosen));
            say(Line(line));
        }
        for &c in &shown.traces {
            say(self.statistics(shown, c));
        }
        out
    }

    /// Draws the tab under its head: a card a channel with its readings at the cursors, one of the
    /// pairs, whose button is off where `can_pair` isn't, and one of what lies between the cursors.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        shown: &Shown,
        can_pair: bool,
    ) -> Did {
        let mut did = Did::default();
        egui::ScrollArea::vertical()
            .id_salt("cursor measurements")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // A card's lines are close: its figures are one thing's.
                let card = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                    look::card(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = LINES;
                        add(ui);
                    });
                };
                if let Some(why) = self.unread(shown) {
                    look::band(ui, |ui| said(ui, &why));
                }
                if let Some(asked) = self.at_cursors() {
                    for i in 0..asked.channels.len() {
                        card(ui, &mut |ui| {
                            self.channel_card(ui, palette, shown, (asked, i))
                        });
                    }
                }
                // Over what lies from A to B, which comes and goes with B: the button stays where
                // it is.
                let top = ui.cursor().min;
                card(ui, &mut |ui| {
                    did = self.pairs_card(ui, palette, shown, can_pair)
                });
                if self.pairs.shows() && std::mem::take(&mut self.to_pairs) {
                    let card = egui::Rect::from_two_pos(top, ui.cursor().min);
                    ui.scroll_to_rect(card, Some(egui::Align::Min));
                }
                if let Some(span) = &shown.stretch {
                    card(ui, &mut |ui| self.stretch_card(ui, palette, shown, span));
                }
                ui.add_space(12.0);
            });
        did
    }

    fn channel_card(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        shown: &Shown,
        (asked, i): (&CursorAsk, usize),
    ) {
        let c = asked.channels[i];
        let channel = &shown.channels[c];
        let digital = channel.kind == ChannelKind::Digital;
        let about = match (digital, channel.unit.is_empty()) {
            (true, _) => "digital",
            (false, true) => "analog, no unit",
            (false, false) => "analog",
        };
        look::titled(ui, palette, &channel.name, about, |_| {});
        let row = self.cursor.answer.as_ref().and_then(|r| r.rows.get(i));
        match readings(row, digital) {
            // A pulse's width has a row to itself: "at least" its figure is long.
            Ok(mut named) if digital => {
                let rest = named.split_off(1);
                grid(ui, palette, &named);
                grid(ui, palette, &rest);
            }
            Ok(mut named) => {
                named.extend(
                    (self.total(shown, asked, i)).map(|(name, total)| (name.into(), total)),
                );
                grid(ui, palette, &named);
            }
            Err(error) => said(ui, &error),
        }
        if digital {
            // Its place is there with A alone, so that nothing moves as B comes and goes.
            let at = asked.digital.iter().position(|&d| d == c);
            let between = at.map(|i| self.between(shown, i, c));
            ui.label(look::quiet(ui, "From A to B"));
            periods(ui, palette, between.unwrap_or_else(|| vec![figures(NONE)]));
        }
    }

    fn stretch_card(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        shown: &Shown,
        span: &Range<i64>,
    ) {
        let [between, long] = Self::spans(shown, span);
        look::titled(ui, palette, "A to B", &between, |_| {});
        let mut named = vec![("Δt".to_owned(), long)];
        let digital = shown.digital();
        let name = |c: usize| shown.channels[c].name.clone();
        let counts = digital.iter().enumerate();
        named.extend(counts.map(|(i, &c)| (name(c), self.edges(i).text().to_owned())));
        grid(ui, palette, &named);
        if let Some(problem) = &self.stretch.problem {
            said(ui, problem);
        }
        if let Some(chosen) = self.chosen(&digital) {
            let mut pick = chosen;
            ui.horizontal(|ui| {
                ui.label(look::quiet(ui, "Periods of"));
                let menu = egui::ComboBox::from_id_salt("channel for periods")
                    .selected_text(&shown.channels[chosen].name)
                    .show_ui(ui, |ui| {
                        for &d in &digital {
                            ui.selectable_value(&mut pick, d, &shown.channels[d].name);
                        }
                    });
                crate::lines::named(ui, &menu.response, "Channel for periods");
            });
            periods(ui, palette, self.chosen_periods(shown, chosen));
            if pick != chosen {
                self.chosen = Some(pick);
                ui.request_repaint();
            }
        }
        for &c in &shown.traces {
            let mut parts = self.statistics(shown, c).0.into_iter();
            let name = parts.next();
            ui.label(look::quiet(ui, name.as_ref().map_or("", Part::text)));
            grid(ui, palette, &by_name(parts).0);
        }
    }

    fn pairs_card(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        shown: &Shown,
        can_pair: bool,
    ) -> Did {
        let mut did = Did::default();
        look::titled(ui, palette, "Edge to edge", "", |ui| {
            let every = egui::Button::selectable(self.pairs.open(), "Every pair like this")
                .frame_when_inactive(true);
            did.every = (ui.add_enabled(can_pair, every))
                .on_hover_text("Find every pair of edges like the two the cursors are on")
                .on_disabled_hover_text("Place A and B on edges first")
                .clicked();
        });
        if self.pairs.open() {
            did.went = shown.pairs(|reads| self.pairs.show(ui, palette, reads));
        }
        did
    }

    /// The charge or the energy between the cursors of row `i`, and its name; None for a channel
    /// that has neither. "–" with one cursor placed, "…" until read, and while a cursor is dragged.
    fn total(&self, shown: &Shown, asked: &CursorAsk, i: usize) -> Option<(&'static str, String)> {
        let c = asked.channels[i];
        let channel = &shown.channels[c];
        let (name, unit) = total_name(&channel.unit)?;
        let at = (self.totals.asked.as_ref())
            .and_then(|asked| asked.channels.iter().position(|&asked| asked == c));
        let read = at.and_then(|at| self.totals.answer.as_ref()?.get(at));
        let figure = match read {
            _ if asked.b.is_none() => NONE.into(),
            None if self.totals.problem.is_some() => NONE.into(),
            None => WAITING.into(),
            Some(Err(error)) => error.to_string(),
            Some(Ok(s)) if s.measured.units == 0 => NONE.into(),
            // A code step is no integral's resolution: its significant figures alone.
            Some(Ok(s)) => {
                let significant = channel.significant.map(u32::from);
                format_value(s.integral(shown.timebase), None, unit, significant)
                    .unwrap_or_else(|| NONE.into())
            }
        };
        Some((name, figure))
    }
}

/// What a cursor row reads, named, or why it can't be read: "…" until it is. A digital channel's
/// pulse at A has its place where there is none.
fn readings(row: Option<&Row>, digital: bool) -> Result<Vec<Named>, String> {
    let none = if row.is_some() { NONE } else { WAITING };
    let figure = |v: Option<&String>| v.map_or_else(|| none.to_owned(), String::clone);
    let named = |name: &str, v: String| (name.to_owned(), v);
    if digital {
        let pulse = match row {
            Some(Ok(Reading::Digital(pulse))) => pulse.as_ref(),
            Some(Err(error)) => return Err(error.to_string()),
            _ => None,
        };
        let of =
            |v: fn(&PulseFigures) -> &Option<String>| figure(pulse.and_then(|p| v(p).as_ref()));
        let level = pulse.map_or("A", |p| p.level.trim());
        return Ok(vec![
            named(level, figure(pulse.map(|p| &p.width))),
            named("1/width", of(|p| &p.inverse_width)),
            named("period", of(|p| &p.period)),
            named("rate", of(|p| &p.frequency)),
            named("duty", of(|p| &p.duty)),
        ]);
    }
    let values = match row {
        Some(Ok(Reading::Analog(values))) => values.each_ref().map(Option::as_ref),
        Some(Err(error)) => return Err(error.to_string()),
        _ => [None; 3],
    };
    Ok((["A", "B", "Δ"].iter().zip(values))
        .map(|(name, v)| named(name, figure(v)))
        .collect())
}

/// Each figure of `parts` with the words before it, and what else they say.
fn by_name(parts: impl IntoIterator<Item = Part>) -> (Vec<Named>, Vec<Part>) {
    let (mut named, mut rest, mut name) = (Vec::new(), Vec::new(), None);
    for part in parts {
        match (part, name.take()) {
            (Part::Words(words), before) => {
                rest.extend(before.map(Part::Words));
                name = Some(words);
            }
            (figure, Some(name)) => named.push((name, figure.text().to_owned())),
            (figure, None) => rest.push(figure),
        }
    }
    rest.extend(name.map(Part::Words));
    (named, rest)
}

/// `parts`, a span's periods, in the room they take where it has any, so that nothing under them
/// moves as they are read.
fn periods(ui: &mut egui::Ui, palette: &Palette, parts: Vec<Part>) {
    let (named, rest) = by_name(parts);
    let gap = ui.spacing().item_spacing.y;
    let room = 4.0 * (line_height(ui, palette) + gap) - gap;
    ui.scope(|ui| {
        ui.set_min_height(room);
        grid(ui, palette, &named);
        match &rest[..] {
            [] => {}
            // The figures are to come, or there are none.
            [Part::Figures(figure)] => {
                let figure = RichText::new(figure).font(palette.figures.clone());
                let id = ui.label(figure).id;
                live(ui, id);
            }
            rest => {
                let words: Vec<&str> = rest.iter().map(Part::text).collect();
                said(ui, &words.join(", "));
            }
        }
    });
}

/// Figures two to a row, each after its name, the columns where they are whatever they hold. One
/// alone in its row has the whole of it.
fn grid(ui: &mut egui::Ui, palette: &Palette, named: &[Named]) {
    let height = line_height(ui, palette);
    ui.spacing_mut().interact_size.y = height;
    let half = (ui.available_width() / 2.0).floor();
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    for pair in named.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let wide = match pair.len() {
                1 => ui.available_width(),
                _ => half,
            };
            for (name, value) in pair {
                let cell = |ui: &mut egui::Ui, width: f32, text: RichText| {
                    let size = egui::vec2(width, height);
                    let cell = ui.allocate_ui_with_layout(size, layout, |ui| {
                        ui.set_min_width(width);
                        ui.add(egui::Label::new(text).truncate())
                    });
                    cell.inner
                };
                let words = look::quiet(ui, name);
                cell(ui, look::NAME, words);
                ui.add_space(6.0);
                let text = RichText::new(value).font(palette.figures.clone());
                let figure = cell(ui, wide - look::NAME - 14.0, text);
                live(ui, figure.id);
                // A label is read out by its value, not by a name given it.
                let said = format!("{name} {value}");
                (ui.ctx()).accesskit_node_builder(figure.id, |node| node.set_value(said));
                ui.add_space(8.0);
            }
        });
    }
}

/// `words` across a card, read out as they change.
fn said(ui: &mut egui::Ui, words: &str) {
    let id = ui.add(egui::Label::new(words).wrap()).id;
    live(ui, id);
}

/// A line's height in a card.
fn line_height(ui: &egui::Ui, palette: &Palette) -> f32 {
    ui.text_style_height(&egui::TextStyle::Body)
        .max(ui.fonts_mut(|fonts| fonts.row_height(&palette.figures)))
        .ceil()
}

/// A line's height in the panel: its words', its figures' or a control's, the tallest.
pub fn row_height(ui: &egui::Ui, palette: &Palette) -> f32 {
    ui.text_style_height(&egui::TextStyle::Body)
        .max(ui.fonts_mut(|fonts| fonts.row_height(&palette.figures)))
        .max(ui.spacing().interact_size.y)
}

/// A span's periods as a line gives them after its name: the figures, or why there are none, and
/// its gaps; "…" until read.
fn periods_parts(read: Option<&Result<Periods, Error>>, timebase: Ratio, step: Ratio) -> Vec<Part> {
    match read {
        None => vec![figures(WAITING)],
        Some(Err(error)) => vec![words(error.to_string())],
        Some(Ok(p)) => {
            let mut parts = match &p.stats {
                Some(stats) => period_items(stats, timebase, step),
                None => vec![words(FEWER)],
            };
            parts.extend(gap_note(p.gaps.len()).map(words));
            parts
        }
    }
}

/// An analog or derived row's statistics over the stretch: how many samples, the least, the
/// mean, the greatest, and the integral over time.
/// `None` until the viewer's answer holds the stretch's; a channel it holds none for reads "–".
fn statistics_line(
    channel: &ChannelInfo,
    statistics: Option<Option<&ChannelStatistics>>,
    timebase: Ratio,
) -> Line {
    let (names, unit) = statistics_names(&channel.unit);
    let significant = channel.significant.map(u32::from);
    let value = |v: Option<f64>, resolution: Option<f64>, unit: &str| {
        (v.and_then(|v| format_value(v, resolution, unit, significant)))
            .unwrap_or_else(|| NONE.into())
    };
    let resolution = channel.resolution.map(Resolution::step);
    let figures: [String; 5] = match statistics {
        None => std::array::from_fn(|_| WAITING.into()),
        Some(None) => std::array::from_fn(|_| NONE.into()),
        Some(Some(s)) => [
            format_count(s.samples as i64),
            value(s.min, resolution, &channel.unit),
            value(s.mean(), resolution, &channel.unit),
            value(s.max, resolution, &channel.unit),
            // A code step is no integral's resolution: its significant figures alone.
            value(
                (s.measured.units > 0).then(|| s.integral(timebase)),
                None,
                &unit,
            ),
        ],
    };
    let mut parts = vec![words(channel.name.clone())];
    for (name, figure) in names.into_iter().zip(figures) {
        parts.extend(item(name, figure));
    }
    Line(parts)
}

/// A cursor row as the web's readout gives its line: an analog channel's value at A, and at B and
/// between them where B is placed, and its `total`; a digital channel's pulse at A, and no line where
/// it has none.
fn cursor_line(
    channel: &ChannelInfo,
    row: &Row,
    b: bool,
    total: Option<(&'static str, String)>,
) -> Option<Line> {
    let figure = |v: &Option<String>| v.clone().unwrap_or_else(|| NONE.into());
    let mut parts = vec![words(channel.name.clone())];
    match row {
        Ok(Reading::Analog([at_a, at_b, delta])) => {
            parts.extend(item("A", figure(at_a)));
            if b {
                parts.extend(item("B", figure(at_b)));
                if at_a.is_some() && at_b.is_some() {
                    parts.extend(item("Δ", figure(delta)));
                }
                if let Some((name, total)) = total {
                    parts.extend(item(name, total));
                }
            }
            if channel.unit.is_empty() {
                parts.push(words("no unit"));
            }
        }
        Ok(Reading::Digital(None)) => return None,
        Ok(Reading::Digital(Some(p))) => {
            parts.extend(item(p.level, p.width.clone()));
            if let Some(inverse) = &p.inverse_width {
                parts.extend(item("1/width", inverse.clone()));
            }
            if let Some(period) = &p.period {
                parts.extend(item("period", period.clone()));
                parts.push(figures(figure(&p.frequency)));
                parts.extend(item("duty", figure(&p.duty)));
            }
        }
        Err(error) => parts.push(words(error.to_string())),
    }
    Some(Line(parts))
}

fn read_cursor(recording: &Recording, ask: &CursorAsk, cancel: &AtomicBool) -> CursorRead {
    let rows = (ask.channels.iter())
        .take_while(|_| !cancel.load(Ordering::Relaxed))
        .map(|&channel| read_row(recording, ask, channel, cancel))
        .collect();
    let between = match ask.b {
        Some(b) => {
            let (from, to) = (ask.a.min(b), ask.a.max(b));
            // A period that ends on the later cursor counts, and a gap that starts on it doesn't.
            let periods = |c: usize| {
                let mut p = recording.periods(c, from..to.saturating_add(1), cancel)?;
                p.gaps.retain(|g| g.from < to);
                Ok(p)
            };
            ask.digital.iter().map(|&c| periods(c)).collect()
        }
        None => vec![],
    };
    CursorRead { rows, between }
}

fn read_totals(recording: &Recording, ask: &TotalsAsk, cancel: &AtomicBool) -> TotalsRead {
    (ask.channels.iter())
        .map(|&c| recording.channel_statistics(c, ask.span.clone(), cancel))
        .collect()
}

fn read_stretch(recording: &Recording, ask: &StretchAsk, cancel: &AtomicBool) -> StretchRead {
    let span = &ask.span;
    let count = |c: usize| -> Result<(u64, usize), Error> {
        let edges = recording.edge_count(c, span.start, span.end, cancel)?;
        let gaps = match recording.known(c)? {
            ChannelPlace::Digital { gaps, .. } => (gaps.iter())
                .filter(|g| g.from < span.end && span.start < g.to)
                .count(),
            ChannelPlace::Analog { .. } => 0,
        };
        Ok((edges, gaps))
    };
    StretchRead {
        counts: ask.digital.iter().map(|&c| count(c)).collect(),
        // A period that ends as the span does is in it, and a gap that starts there isn't.
        periods: ask.chosen.map(|c| {
            let mut p = recording.periods(c, span.start..span.end.saturating_add(1), cancel)?;
            p.gaps.retain(|g| g.from < span.end);
            Ok(p)
        }),
    }
}

fn read_row(recording: &Recording, ask: &CursorAsk, channel: usize, cancel: &AtomicBool) -> Row {
    let info = &recording.channels()[channel];
    if info.kind == ChannelKind::Digital {
        return Ok(Reading::Digital(probe::pulse_at(
            recording, channel, ask.a, cancel,
        )?));
    }
    let a = probe::value_at(recording, channel, ask.a, cancel)?;
    let b = ask
        .b
        .map(|tick| probe::value_at(recording, channel, tick, cancel))
        .transpose()?
        .flatten();
    let step = info.resolution.map(Resolution::step);
    let significant = info.significant.map(u32::from);
    let value = |v: Option<f64>| format_value(v?, step, &info.unit, significant);
    let delta =
        (a.zip(b)).and_then(|(a, b)| format_difference(a, b, step, &info.unit, significant));
    Ok(Reading::Analog([value(a), value(b), delta]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(unit: &str) -> ChannelInfo {
        ChannelInfo {
            name: "X".into(),
            kind: ChannelKind::Analog,
            unit: unit.into(),
            resolution: None,
            significant: None,
            unavailable: None,
        }
    }

    /// Until the viewer's answer holds the stretch's statistics each figure waits as "…"; where
    /// it holds none for a channel, each is "–". The integral is charge from amps, energy from
    /// watts, and otherwise the unit times seconds.
    #[test]
    fn a_statistics_line_waits_and_names_its_integral() {
        let timebase = Ratio::integer(1_000_000).unwrap();
        let text = |unit: &str, s| statistics_line(&channel(unit), s, timebase).text();
        assert_eq!(text("A", None), "X samples … min … mean … max … charge …");
        assert_eq!(
            text("W", Some(None)),
            "X samples – min – mean – max – energy –"
        );
        assert_eq!(
            text("V", Some(None)),
            "X samples – min – mean – max – integral –"
        );
    }
}
