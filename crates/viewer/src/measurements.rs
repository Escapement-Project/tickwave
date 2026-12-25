use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{self, RichText};
use escapement_tickwave_desktop::{Pending, Stopped};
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
use escapement_tickwave_egui::{Palette, Step, Viewer};

use crate::lines::{
    FEWER, Line, NONE, Part, WAITING, figures, gap_note, item, live, period_items, words,
};
use crate::pairs::{EveryPair, PairSteps, Reads, Went};

/// The most of the capture's height the panel takes; past it, its lines scroll.
pub const MOST: f32 = 0.45;

/// What it may take of that height where the plot's rows, at their least, leave it less.
pub const LEAST: f32 = 0.25;

#[derive(Default)]
pub struct Measurements {
    pub open: bool,
    /// The panel's height once it has shown lines: as tall as it has been since, until the
    /// recording closes, so nothing moves under the reader as lines come and go.
    room: f32,
    cursor: Read<CursorAsk, CursorRead>,
    totals: Read<TotalsAsk, TotalsRead>,
    /// The cursor rows hold their last figures until the next are in.
    following: bool,
    selection: Read<SelectionAsk, SelectionRead>,
    /// The digital channel whose periods the selection's lines give, where it is shown; else the
    /// first digital row shown.
    chosen: Option<usize>,
    /// Every pair of edges like the cursors', above the other lines while it is open.
    pub pairs: EveryPair,
    /// The panel was closed when the pairs opened it, and closes with them.
    pub for_pairs: bool,
}

/// A read of the recording off the frame: the ask it answers or is under way for, its job, and
/// its answer. A newer ask overtakes it.
pub(crate) struct Read<Q, A> {
    asked: Option<Q>,
    job: Option<Pending<A>>,
    pub(crate) answer: Option<A>,
    pub(crate) problem: Option<String>,
}

impl<Q, A> Default for Read<Q, A> {
    fn default() -> Self {
        Self {
            asked: None,
            job: None,
            answer: None,
            problem: None,
        }
    }
}

impl<Q: Clone + PartialEq + Send + 'static, A: Send + 'static> Read<Q, A> {
    /// Asks `ask`. The same ask keeps its job or its answer; another drops them, cancels the job
    /// under way and starts its own once that has stopped, so one reader at a time reads the file
    /// however fast the asks change. Where `follows`, another keeps the last answer until its own is
    /// in, and lets the job under way finish first, so figures come however long the asks go on
    /// changing.
    pub(crate) fn ask(
        &mut self,
        ctx: &egui::Context,
        viewer: &Arc<Viewer>,
        (ask, follows): (Option<Q>, bool),
        name: &str,
        read: impl FnOnce(&Recording, &Q, &AtomicBool) -> A + Send + 'static,
    ) {
        if self.asked.is_some() && self.asked != ask && !follows {
            (self.asked, self.answer, self.problem) = (None, None, None);
            if let Some(job) = &self.job {
                job.cancel();
            }
        }
        if let Some(job) = &self.job {
            match job.poll() {
                Some(Ok(answer)) if self.asked.is_some() => self.answer = Some(answer),
                Some(Err(Stopped)) if self.asked.is_some() => {
                    self.problem = Some("The measurement reader stopped.".into());
                }
                None => return,
                _ => {}
            }
            self.job = None;
        }
        let Some(ask) = ask.filter(|a| self.asked.as_ref() != Some(a)) else {
            return;
        };
        self.problem = None;
        let (viewer, asked) = (Arc::clone(viewer), ask.clone());
        let job = Pending::cancellable(ctx, name, move |cancel| {
            viewer.recording(|recording| read(recording, &asked, cancel))
        });
        match job {
            Ok(job) => self.job = Some(job),
            Err(error) => self.problem = Some(error.to_string()),
        }
        self.asked = Some(ask);
    }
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

/// The selection's readings: each digital row's edges in it, and the chosen one's periods.
#[derive(Clone, PartialEq)]
struct SelectionAsk {
    span: Range<i64>,
    digital: Vec<usize>,
    chosen: Option<usize>,
}

struct SelectionRead {
    /// Each digital row's edges, and how many of its gaps meet the selection.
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
    /// The cursors' and the selection's reading step: the finest source's tick, as the web's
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
    pub selection: Option<Range<i64>>,
    /// The selection's statistics, once the viewer's answer holds them.
    pub statistics: Option<&'a [Option<ChannelStatistics>]>,
    /// What the capture's shaping does to its channels, as Save would.
    pub shape: Vec<ChannelShape>,
}

impl Shown<'_> {
    /// What the pairs of edges read.
    fn pairs<R>(&self, with: impl FnOnce(&Reads) -> R) -> R {
        with(&Reads {
            names: &|c| self.channels[c].name.clone(),
            timebase: self.timebase,
            selection: self.selection.clone(),
            shape: &self.shape,
        })
    }

    /// The list of pairs the stepper walks.
    pub fn steps(&self, measurements: &Measurements) -> Option<PairSteps> {
        self.pairs(|reads| measurements.pairs.steps(reads))
    }

    pub fn digital(&self) -> Vec<usize> {
        let digital = |c: &&usize| self.channels[**c].kind == ChannelKind::Digital;
        self.lanes.iter().filter(digital).copied().collect()
    }

    fn step(&self, channel: usize) -> Ratio {
        self.steps.get(channel).copied().unwrap_or(Ratio::ONE)
    }
}

/// An entry of the panel, from the top.
enum Entry {
    /// Words that say why there is nothing to read; not copied.
    Note(String),
    /// Cursor row `i`, as cells, copied as the web's line.
    Cells(usize),
    Line(Line),
    /// The selection's periods: the channel menu, then the figures.
    Periods {
        chosen: usize,
        line: Line,
    },
}

impl Measurements {
    /// Reads what this frame's marks ask. What the plot is to say, where the pairs' button found the
    /// cursors on no edge.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        viewer: &Arc<Viewer>,
        shown: &Shown,
    ) -> Option<String> {
        let digital = shown.digital();
        let channels = shown.traces.iter().chain(shown.lanes).copied().collect();
        let [a, b] = shown.cursors;
        let cursor = a.filter(|_| self.open).map(|a| CursorAsk {
            a,
            b,
            channels,
            digital: if b.is_some() { digital.clone() } else { vec![] },
        });
        // While a drag moves a cursor over the same rows, they hold their last figures, and after
        // it until those of where it ended are in.
        let rows = |ask: &CursorAsk| (ask.channels.clone(), ask.digital.clone());
        let read = &self.cursor;
        let landing = read.job.is_some() || read.asked != cursor;
        self.following = (shown.moving || (self.following && landing))
            && read.asked.as_ref().map(rows) == cursor.as_ref().map(rows);
        let name = "tickwave cursor measurements";
        (self.cursor).ask(ctx, viewer, (cursor, self.following), name, read_cursor);
        let totals = (a.zip(b).filter(|_| self.open && !shown.moving)).map(|(a, b)| TotalsAsk {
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
        let selection = (shown.selection.clone())
            .filter(|_| self.open)
            .map(|span| SelectionAsk {
                span,
                digital,
                chosen,
            });
        let name = "tickwave selection measurements";
        self.selection
            .ask(ctx, viewer, (selection, false), name, read_selection);
        shown.pairs(|reads| self.pairs.update(ctx, viewer, reads))
    }

    /// The pairs' lines as plain text; none with no pairs asked for.
    #[cfg(test)]
    pub fn pairs_text(&self, shown: &Shown) -> Vec<String> {
        shown.pairs(|reads| self.pairs.text(reads))
    }

    /// Goes to the pair before or after in the list the stepper walks.
    pub fn step_pair(&mut self, step: Step, shown: &Shown) -> Option<Went> {
        shown.pairs(|reads| self.pairs.step(step, reads))
    }

    /// The channel the selection's periods are of: the chosen one where shown, else the first
    /// digital row shown, as the web's `measureFirstDigital`.
    fn chosen(&self, digital: &[usize]) -> Option<usize> {
        (self.chosen)
            .filter(|c| digital.contains(c))
            .or_else(|| digital.first().copied())
    }

    /// The panel's height: the room it has taken, at least a line, at most `most`.
    pub fn height(&self, line: f32, most: f32) -> f32 {
        (self.room.max(line) + self.pairs.room).min(most.max(line))
    }

    fn entries(&self, shown: &Shown) -> Vec<Entry> {
        let mut out = vec![];
        let digital = shown.digital();
        match (&self.cursor.problem, &self.cursor.asked) {
            (Some(problem), _) => out.push(Entry::Note(problem.clone())),
            (None, None) if shown.placed => out.push(Entry::Note("Reading cursor…".into())),
            (None, None) if shown.selection.is_none() => {
                out.push(Entry::Note("Place cursor A to measure channels.".into()));
            }
            (None, None) => {}
            (None, Some(asked)) if asked.channels.is_empty() => {
                out.push(Entry::Note("Choose a channel to display.".into()));
            }
            (None, Some(asked)) => {
                out.extend((0..asked.channels.len()).map(Entry::Cells));
                for (i, &c) in asked.digital.iter().enumerate() {
                    let read = self.cursor.answer.as_ref().map(|r| &r.between[i]);
                    let name = format!("{} from A to B", shown.channels[c].name);
                    let mut line = vec![words(name)];
                    line.extend(periods_parts(read, shown.timebase, shown.step(c)));
                    out.push(Entry::Line(Line(line)));
                }
            }
        }
        let Some(span) = &shown.selection else {
            return out;
        };
        let at = |ticks| format_interval(ticks, shown.timebase, shown.free);
        let between = format!("{} to {}", at(span.start), at(span.end));
        let mut selection = Vec::from(item("Selection", between));
        selection.extend(item("Δt", at(span.end - span.start)));
        out.push(Entry::Line(Line(selection)));
        if let Some(problem) = &self.selection.problem {
            out.push(Entry::Note(problem.clone()));
        }
        let read = self.selection.answer.as_ref();
        if let Some(chosen) = self.chosen(&digital) {
            let mut counts = vec![];
            for (i, &c) in digital.iter().enumerate() {
                counts.push(words(shown.channels[c].name.clone()));
                counts.push(match read.and_then(|r| r.counts.get(i)) {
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
                });
            }
            out.push(Entry::Line(Line(counts)));
            let periods = read.and_then(|r| r.periods.as_ref());
            let parts = periods_parts(periods, shown.timebase, shown.step(chosen));
            out.push(Entry::Periods {
                chosen,
                line: Line(parts),
            });
        }
        for &c in &shown.traces {
            let statistics = shown.statistics.map(|s| s.get(c).and_then(Option::as_ref));
            let line = statistics_line(&shown.channels[c], statistics, shown.timebase);
            out.push(Entry::Line(line));
        }
        out
    }

    /// Every line the panel shows, as plain text in the web's words: the cursor rows as the web's
    /// lines, and the periods line with its channel's name for its menu. Notes aren't copied.
    pub fn text(&self, shown: &Shown) -> Vec<String> {
        let rows = (self.cursor.answer.as_ref()).map_or(&[][..], |r| &r.rows[..]);
        let asked = self.cursor.asked.as_ref();
        let pairs = shown.pairs(|reads| self.pairs.text(reads));
        let rest = (self.entries(shown).into_iter()).filter_map(|entry| match entry {
            Entry::Note(_) => None,
            Entry::Cells(i) => {
                let asked = asked?;
                let channel = &shown.channels[asked.channels[i]];
                let line = match rows.get(i) {
                    None => Some(Line(vec![words(channel.name.clone()), figures(WAITING)])),
                    Some(row) => {
                        let total = self.total(shown, asked, i);
                        cursor_line(channel, row, asked.b.is_some(), total)
                    }
                };
                line.map(|l| l.text())
            }
            Entry::Line(line) => Some(line.text()),
            Entry::Periods { chosen, line } => Some(format!(
                "Periods of {} {}",
                shown.channels[chosen].name,
                line.text()
            )),
        });
        pairs.into_iter().chain(rest).collect()
    }

    /// Draws the panel. Where a figure of the pairs' takes the cursors.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        shown: &Shown,
        most: f32,
    ) -> Option<Went> {
        let mut went = None;
        let was = self.pairs.room;
        let row_height = row_height(ui, palette);
        let entries = self.entries(shown);
        let digital = shown.digital();
        let mut picked = None;
        // The periods' menu is a button, taller than a line: its row is as tall from the start,
        // so the words before it are centred on it.
        let menu_height =
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
        let row = |ui: &mut egui::Ui, height: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), height),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| add(ui),
            );
        };
        let output = egui::ScrollArea::both()
            .id_salt("cursor measurements")
            .max_height(self.height(row_height, most))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if self.pairs.open() {
                    went = shown.pairs(|reads| self.pairs.show(ui, palette, reads));
                }
                for entry in &entries {
                    match entry {
                        Entry::Note(words) => row(ui, row_height, &mut |ui| {
                            let id = ui.label(words).id;
                            live(ui, id);
                        }),
                        Entry::Cells(i) => {
                            row(ui, row_height, &mut |ui| self.cells(ui, palette, shown, *i));
                        }
                        Entry::Line(line) => row(ui, row_height, &mut |ui| {
                            line.show(ui, palette);
                        }),
                        Entry::Periods { chosen, line } => {
                            row(ui, row_height.max(menu_height), &mut |ui| {
                                ui.label("Periods of");
                                let mut pick = *chosen;
                                let menu = egui::ComboBox::from_id_salt("channel for periods")
                                    .selected_text(&shown.channels[*chosen].name)
                                    .show_ui(ui, |ui| {
                                        for &d in &digital {
                                            let name = &shown.channels[d].name;
                                            ui.selectable_value(&mut pick, d, name);
                                        }
                                    })
                                    .response;
                                ui.ctx().accesskit_node_builder(menu.id, |node| {
                                    node.set_label("Channel for periods");
                                });
                                if pick != *chosen {
                                    picked = Some(pick);
                                }
                                line.show(ui, palette);
                            })
                        }
                    }
                }
            });
        if let Some(c) = picked {
            self.chosen = Some(c);
            ui.request_repaint();
        }
        let grown = (output.content_size.y - self.pairs.room).min(most.max(row_height));
        if grown > self.room || self.pairs.room != was {
            self.room = self.room.max(grown);
            ui.request_repaint();
        }
        went
    }

    /// The charge or the energy between the cursors of row `i`, and its name; None for a channel that
    /// has neither, or with one cursor placed. "…" until read, and while a cursor is dragged.
    fn total(&self, shown: &Shown, asked: &CursorAsk, i: usize) -> Option<(&'static str, String)> {
        let c = asked.channels[i];
        let channel = &shown.channels[c];
        let (name, unit) = total_name(&channel.unit).filter(|_| asked.b.is_some())?;
        let at = (self.totals.asked.as_ref())
            .and_then(|asked| asked.channels.iter().position(|&asked| asked == c));
        let read = at.and_then(|at| self.totals.answer.as_ref()?.get(at));
        let figure = match read {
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

    fn cells(&self, ui: &mut egui::Ui, palette: &Palette, shown: &Shown, i: usize) {
        let Some(asked) = &self.cursor.asked else {
            return;
        };
        let channel = &shown.channels[asked.channels[i]];
        cell(ui, channel.name.clone().into(), 124.0);
        match self.cursor.answer.as_ref().and_then(|r| r.rows.get(i)) {
            Some(Ok(Reading::Analog(values))) => {
                for (name, value) in ["A", "B", "Δ"].iter().zip(values) {
                    let text = format!("{name}  {}", value.as_deref().unwrap_or(NONE));
                    cell(ui, RichText::new(text).font(palette.figures.clone()), 198.0);
                }
                if let Some((name, total)) = self.total(shown, asked, i) {
                    let text = format!("{name}  {total}");
                    cell(ui, RichText::new(text).font(palette.figures.clone()), 198.0);
                }
                if channel.unit.is_empty() {
                    ui.label("No unit");
                }
            }
            Some(Ok(Reading::Digital(pulse))) => pulse_cells(ui, palette, pulse.as_ref()),
            Some(Err(error)) => {
                ui.add(egui::Label::new(error.to_string()).extend());
            }
            None => {
                ui.label("Reading…");
            }
        }
    }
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

/// An analog or derived row's statistics over the selection: how many samples, the least, the
/// mean, the greatest, and the integral over time.
/// `None` until the viewer's answer holds the selection's; a channel it holds none for reads "–".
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

fn read_selection(recording: &Recording, ask: &SelectionAsk, cancel: &AtomicBool) -> SelectionRead {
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
    SelectionRead {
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

fn cell(ui: &mut egui::Ui, text: RichText, width: f32) {
    let full = text.text().to_owned();
    ui.allocate_ui_with_layout(
        egui::vec2(width, ui.text_style_height(&egui::TextStyle::Body)),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            let label = ui.add(egui::Label::new(text).truncate());
            live(ui, label.id);
            label.on_hover_text(full)
        },
    );
}

fn pulse_cells(ui: &mut egui::Ui, palette: &Palette, pulse: Option<&PulseFigures>) {
    let figures = |text| RichText::new(text).font(palette.figures.clone());
    let width = pulse.map_or_else(
        || format!("A  {NONE}"),
        |p| format!("A  {:4} {}", p.level, p.width),
    );
    cell(ui, figures(width), 270.0);
    if let Some(p) = pulse {
        for (name, value, width) in [
            ("1/width ", &p.inverse_width, 178.0),
            ("period ", &p.period, 165.0),
            ("", &p.frequency, 142.0),
            ("duty ", &p.duty, 147.0),
        ] {
            let text = value
                .as_ref()
                .map_or_else(String::new, |value| format!("{name}{value}"));
            cell(ui, figures(text), width);
        }
    }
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

    /// Until the viewer's answer holds the selection's statistics each figure waits as "…"; where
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
