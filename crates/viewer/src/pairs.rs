//! Every pair of edges like the one the cursors are on, in the Measure tab, in the web view's words
//! (web/src/elements/pair-readout.ts): the rule they were found by, how many, the shortest, the
//! median and the longest, how many a typed limit parts, and the edges in no pair. A figure takes
//! the cursors to its pair, and ‹ and › go on from there.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::text::LayoutJob;
use eframe::egui::{self, Color32, Key, RichText, Stroke, TextFormat, WidgetInfo};
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::pairs::{
    EdgeKind, LeftOut, Limit, Pair, PairEnd, PairReader, Pairs,
};
use escapement_tickwave_egui::view::readouts::format_count;
use escapement_tickwave_egui::view::shape::ChannelShape;
use escapement_tickwave_egui::view::time::{TimeSpec, typed_time};
use escapement_tickwave_egui::view::{Error, Recording};
use escapement_tickwave_egui::{Palette, Step, Viewer};

use crate::keys;
use crate::lines::{NONE, WAITING, live};
use crate::look;
use crate::read::Read;

/// About how many edges are read between two looks at how far the reading is.
const STRETCH: u64 = 1 << 20;
/// The room `Cell::Gap` adds.
const GAP: f32 = 10.0;
/// The width of the limit's box.
const LIMIT: f32 = 84.0;
/// The line of the answer that gives its figures.
const FOUND: usize = 1;
const MENU: f32 = 68.0;
/// How often figures still being read are shown.
const EVERY: Duration = Duration::from_millis(80);

/// The lists ‹ and › walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Walk {
    Shortest,
    Longest,
    Under,
    Over,
    First,
    Second,
    Unsure,
}

/// A figure's place, which stays as wide as the widest it has shown since the pairs were asked for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Place {
    Count,
    Median,
    /// Where the pair gone to is in its list.
    Walked,
    Go(Walk),
}

/// A piece of the answer's lines.
enum Cell {
    Words(String),
    Name(String),
    /// Where the pairs are looked for, and how far that is read.
    Within(String),
    /// Room between a figure and the next one's words.
    Gap,
    Figure(Place, String),
    /// Which edges of an end's channel, a menu.
    Kind(usize),
    Limit,
}

/// The list walked.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PairSteps {
    words: String,
    /// Which one the cursors are on, of how many, of which the first `listed` can be gone to.
    at: Option<usize>,
    count: usize,
    listed: usize,
}

impl PairSteps {
    /// "3 of 16", or "– of 16" at none.
    fn says(&self) -> String {
        let place = (self.at).map_or_else(|| NONE.to_owned(), |at| format_count(at as i64 + 1));
        format!("{place} of {}", format_count(self.count as i64))
    }
}

/// Where the cursors go: onto a pair, or A alone onto an edge in none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Went {
    pub from: i64,
    pub to: Option<i64>,
}

/// Where the cursors are as the button is pressed, the earlier first: each one's name, its tick, and
/// the channel it was put on an edge of.
#[derive(Clone, PartialEq)]
struct EndsAsk {
    cursors: [(&'static str, i64, Option<usize>); 2],
    digital: Vec<usize>,
}

#[derive(Clone, PartialEq)]
struct Ask {
    ends: [PairEnd; 2],
    span: Range<i64>,
    shape: Vec<ChannelShape>,
}

/// The pairs as far as they are read, and how much of them that is, from 0 to 1.
type Partly = Option<(Arc<Pairs>, f32)>;

#[derive(Default)]
pub struct EveryPair {
    wanted: Option<EndsAsk>,
    finding: Read<EndsAsk, Result<[PairEnd; 2], String>>,
    ends: Option<[PairEnd; 2]>,
    asked: Option<Ask>,
    read: Read<Ask, Result<Arc<Pairs>, Error>>,
    partly: Arc<Mutex<Partly>>,
    /// What is shown: the answer, or before it, the last of `partly`.
    shown: Partly,
    limit: Option<(TimeSpec, String)>,
    typed: String,
    wrong: bool,
    /// The list walked, and the pair the cursors were taken to.
    walk: Option<(Walk, Went)>,
    widths: HashMap<Place, usize>,
}

/// What the answer reads of the capture as a frame draws it.
pub struct Reads<'a> {
    pub names: &'a dyn Fn(usize) -> String,
    pub timebase: Ratio,
    pub selection: Option<Range<i64>>,
    pub shape: &'a [ChannelShape],
}

impl EveryPair {
    pub fn open(&self) -> bool {
        self.ends.is_some()
    }

    /// The recording has grown: the pairs are read again.
    pub fn grew(&mut self) {
        self.read.grew();
    }

    /// Neither open nor asked for, with nothing still to be let go of.
    pub fn at_rest(&self) -> bool {
        self.wanted.is_none() && self.ends.is_none() && self.asked.is_none()
    }

    /// Finds which edges `cursors` are on, `digital` the digital channels in the order drawn, and
    /// then every pair like them.
    pub fn ask(&mut self, cursors: [(i64, Option<usize>); 2], digital: Vec<usize>) {
        let [(a, on_a), (b, on_b)] = cursors;
        let mut cursors = [("A", a, on_a), ("B", b, on_b)];
        if b < a {
            cursors.swap(0, 1);
        }
        self.wanted = Some(EndsAsk { cursors, digital });
    }

    pub fn close(&mut self) {
        (self.wanted, self.ends, self.asked) = (None, None, None);
        (self.shown, self.walk) = (None, None);
        self.widths.clear();
    }

    /// Reads what this frame asks, off it. What the plot says where the cursors aren't both on an
    /// edge.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        viewer: &Arc<Viewer>,
        reads: &Reads,
    ) -> Option<String> {
        let wanted = (self.wanted.clone(), false);
        (self.finding).ask(ctx, viewer, wanted, "tickwave cursor edges", read_ends);
        let mut says = None;
        if let Some(found) = self.finding.answer.take() {
            self.wanted = None;
            match found {
                Ok(ends) => self.ends = Some(ends),
                Err(why) => says = Some(why),
            }
        }
        let ask = self.ends.map(|ends| Ask {
            ends,
            // Every tick: a channel moved earlier may reach before the capture's start.
            span: reads.selection.clone().unwrap_or(i64::MIN..i64::MAX),
            shape: reads.shape.to_vec(),
        });
        if ask != self.asked {
            self.asked.clone_from(&ask);
            (self.partly, self.shown, self.walk) = (Arc::default(), None, None);
            self.widths.clear();
        }
        let (partly, wake) = (Arc::clone(&self.partly), ctx.clone());
        let read = move |recording: &Recording, ask: &Ask, cancel: &AtomicBool| {
            read_pairs(recording, ask, cancel, |now| {
                *partly.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
                wake.request_repaint();
            })
        };
        (self.read).ask(ctx, viewer, (ask, false), "tickwave pairs of edges", read);
        self.shown = match &self.read.answer {
            Some(Ok(pairs)) => Some((Arc::clone(pairs), 1.0)),
            _ => (self.partly.lock().unwrap_or_else(|e| e.into_inner())).clone(),
        };
        says
    }

    fn pairs(&self) -> Option<&Pairs> {
        self.shown.as_ref().map(|(p, _)| &**p)
    }

    /// The limit in the unit the pairs' times are in.
    fn parts(&self, timebase: Ratio) -> Option<(&Pairs, Limit)> {
        let (pairs, (time, _)) = (self.pairs()?, self.limit.as_ref()?);
        Some((pairs, pairs.unit.limit(time, timebase)))
    }

    /// How many `of` counts, and how many of those it lists.
    fn counts(&self, of: Walk, timebase: Ratio) -> (u64, usize) {
        let Some(p) = self.pairs() else {
            return (0, 0);
        };
        let left = |l: &LeftOut| (l.count, l.first.len());
        let past = || {
            let (p, limit) = self.parts(timebase)?;
            Some((p.past(limit)?, limit))
        };
        match of {
            Walk::Shortest => (p.count, p.shortest.len()),
            Walk::Longest => (p.count, p.longest.len()),
            Walk::Under => past().map_or((0, 0), |(past, limit)| {
                let under = |x: &Pair| x.ticks < limit.ceil;
                (past.under, p.shortest.partition_point(under))
            }),
            Walk::Over => past().map_or((0, 0), |(past, limit)| {
                let over = |x: &Pair| x.ticks > limit.floor;
                (past.over, p.longest.partition_point(over))
            }),
            Walk::First => left(&p.alone[0]),
            Walk::Second => left(&p.alone[1]),
            Walk::Unsure => left(&p.unsure),
        }
    }

    /// Place `at` of `of`'s list.
    fn pair(&self, of: Walk, at: usize) -> Option<Went> {
        let p = self.pairs()?;
        let edge = |l: &LeftOut| (l.first.get(at)).map(|&from| Went { from, to: None });
        let of_pair = |x: &Pair| Went {
            from: x.from,
            to: Some(x.to),
        };
        match of {
            Walk::Shortest | Walk::Under => p.shortest.get(at).map(of_pair),
            Walk::Longest | Walk::Over => p.longest.get(at).map(of_pair),
            Walk::First => edge(&p.alone[0]),
            Walk::Second => edge(&p.alone[1]),
            Walk::Unsure => edge(&p.unsure),
        }
    }

    /// What the row that walks a list calls it.
    fn words(&self, of: Walk, reads: &Reads) -> String {
        let limit = self.limit.as_ref().map_or("", |(_, text)| text);
        let left = |end: usize| match self.ends {
            Some(ends) => {
                let end = ends[end];
                format!(
                    "{}s of {} left out",
                    end.kind.word(),
                    (reads.names)(end.channel)
                )
            }
            None => String::new(),
        };
        match of {
            Walk::Shortest => "shortest pairs".into(),
            Walk::Longest => "longest pairs".into(),
            Walk::Under => format!("under {limit}"),
            Walk::Over => format!("over {limit}"),
            Walk::First => left(0),
            Walk::Second => left(1),
            Walk::Unsure => "edges cut off".into(),
        }
    }

    /// The list walked; None where the reader has gone to no pair.
    fn steps(&self, reads: &Reads) -> Option<PairSteps> {
        let (of, went) = self.walk?;
        let (count, listed) = self.counts(of, reads.timebase);
        Some(PairSteps {
            words: self.words(of, reads),
            at: (0..listed).find(|&i| self.pair(of, i) == Some(went)),
            count: count as usize,
            listed,
        })
    }

    /// Goes to the pair before or after in the list walked, its first from a pair no longer in it.
    fn step(&mut self, step: Step, reads: &Reads) -> Option<Went> {
        let at = self.steps(reads)?.at;
        let to = match (at, step) {
            (None, _) => 0,
            (Some(at), Step::Previous) => at.checked_sub(1)?,
            (Some(at), _) => at + 1,
        };
        self.take(self.walk?.0, to, reads.timebase)
    }

    fn take(&mut self, of: Walk, at: usize, timebase: Ratio) -> Option<Went> {
        let went = (self.pair(of, at)).filter(|_| at < self.counts(of, timebase).1)?;
        self.walk = Some((of, went));
        Some(went)
    }

    /// The answer's lines, as the web view's.
    fn lines(&self, reads: &Reads) -> Vec<Vec<Cell>> {
        let Some(ends) = self.ends else {
            return vec![];
        };
        let words = |t: &str| Cell::Words(t.into());
        let names = ends.map(|e| (reads.names)(e.channel));
        let pairs = self.pairs();
        let time = |ticks: Option<i64>| match (pairs, ticks) {
            (None, _) => WAITING.to_owned(),
            (Some(p), Some(ticks)) => p.unit.format(ticks, reads.timebase),
            (Some(_), None) => NONE.to_owned(),
        };
        let counted = |n: u64, kind: EdgeKind| {
            let n = pairs.map_or_else(|| WAITING.into(), |_| format_count(n as i64));
            let s = if n == "1" { "" } else { "s" };
            format!("{n} {}{s}", kind.word())
        };
        let mut within = match reads.selection {
            Some(_) => "in the selection".to_owned(),
            None => "in the whole capture".to_owned(),
        };
        if let Some((p, part)) = &self.shown
            && !p.done
        {
            within += &format!(", {} % read", (part * 100.0) as u32);
        }
        let [first, second] = names.clone();
        let mut out = vec![vec![
            words("From each"),
            Cell::Kind(0),
            words("of"),
            Cell::Name(first),
            words("to the next"),
            Cell::Kind(1),
            words("of"),
            Cell::Name(second),
            Cell::Gap,
            Cell::Within(within),
        ]];
        let ticks = |p: Option<&Pair>| p.map(|p| p.ticks);
        let count = pairs.map_or_else(|| WAITING.into(), |p| format_count(p.count as i64));
        let mut found = vec![
            words("count"),
            Cell::Figure(Place::Count, count),
            Cell::Gap,
            words("min"),
            Cell::Figure(
                Place::Go(Walk::Shortest),
                time(ticks(pairs.and_then(|p| p.shortest.first()))),
            ),
            Cell::Gap,
            words("median"),
            Cell::Figure(Place::Median, time(pairs.and_then(|p| p.median))),
            Cell::Gap,
            words("max"),
            Cell::Figure(
                Place::Go(Walk::Longest),
                time(ticks(pairs.and_then(|p| p.longest.first()))),
            ),
            Cell::Gap,
            Cell::Limit,
        ];
        let past = self.parts(reads.timebase);
        if self.limit.is_some() {
            let known = past.as_ref().and_then(|(p, limit)| p.past(*limit));
            let side = |n: Option<u64>, side: &str| match n {
                Some(n) => format!("{} {side}", format_count(n as i64)),
                None => format!("{WAITING} {side}"),
            };
            let under = side(known.map(|k| k.under), "under");
            let over = side(known.map(|k| k.over), "over");
            found.extend([
                Cell::Gap,
                Cell::Figure(Place::Go(Walk::Under), under),
                Cell::Figure(Place::Go(Walk::Over), over),
            ]);
        }
        out.push(found);
        // On one channel no edge is left out: each is followed by one of the other kind.
        let one = ends[0].channel == ends[1].channel;
        let unsure = pairs.map_or(0, |p| p.unsure.count);
        let mut none = vec![words("Left out")];
        if !one {
            let alone = |i: usize| pairs.map_or(0, |p| p.alone[i].count);
            let left = |i: usize| format!("{} of {}", counted(alone(i), ends[i].kind), names[i]);
            none.extend([
                Cell::Gap,
                Cell::Figure(Place::Go(Walk::First), left(0)),
                Cell::Words(format!("with no {} before the next", names[1])),
                Cell::Gap,
                Cell::Figure(Place::Go(Walk::Second), left(1)),
                Cell::Words(format!("with no {} since the last", names[0])),
            ]);
        }
        if unsure > 0 {
            none.push(Cell::Gap);
            none.push(Cell::Figure(
                Place::Go(Walk::Unsure),
                counted(unsure, EdgeKind::Edge),
            ));
            none.push(words("cut off by a gap or an end"));
        }
        if none.len() > 1 {
            out.push(none);
        }
        if let Some(w) = pairs.and_then(|p| p.wider.as_ref()) {
            let mut said = format!(
                "With each edge of {}: count {}, min {}",
                names[w.end],
                format_count(w.count as i64),
                time(Some(w.shortest.ticks))
            );
            if let Some(past) = past.and_then(|(p, limit)| p.wider_past(limit)) {
                said += &format!(", {} under", format_count(past.under as i64));
            }
            out.push(vec![Cell::Words(said)]);
        }
        out
    }

    /// The lines as plain text, as the web's read.
    pub fn text(&self, reads: &Reads) -> Vec<String> {
        let said = |c: Cell| match c {
            Cell::Words(t) | Cell::Name(t) | Cell::Within(t) | Cell::Figure(_, t) => Some(t),
            Cell::Gap => None,
            Cell::Kind(end) => self.ends.map(|e| e[end].kind.word().to_owned()),
            Cell::Limit => self.limit.as_ref().map(|(_, t)| format!("Limit {t}")),
        };
        (self.lines(reads).into_iter())
            .map(|line| {
                let parts: Vec<String> = line.into_iter().filter_map(said).collect();
                parts.join(" ")
            })
            .collect()
    }

    /// Why there are no figures, where the reading failed.
    pub fn problem(&self) -> Option<String> {
        match &self.read.answer {
            Some(Err(error)) => Some(error.to_string()),
            _ => self.read.problem.clone(),
        }
    }

    /// Draws the answer. Where a figure pressed takes the cursors.
    pub fn show(&mut self, ui: &mut egui::Ui, palette: &Palette, reads: &Reads) -> Option<Went> {
        let mut went = None;
        for (k, line) in self.lines(reads).into_iter().enumerate() {
            if k == FOUND {
                // Over the figures that go to a pair, so that it's in sight as one is pressed.
                went = self.walked(ui, palette, reads).or(went);
                went = self.columns(ui, palette, reads, line).or(went);
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                for cell in line {
                    went = self.cell(ui, palette, reads, cell).or(went);
                }
            });
        }
        if let Some(problem) = self.problem() {
            let id = ui.label(problem).id;
            live(ui, id);
        }
        went
    }

    /// ‹, where the pair gone to is in its list, ›, and what the list is of: off until the reader
    /// has gone to one.
    fn walked(&mut self, ui: &mut egui::Ui, palette: &Palette, reads: &Reads) -> Option<Went> {
        let steps = self.steps(reads);
        let (at, listed) = (steps.as_ref()).map_or((None, 0), |s| (s.at, s.listed));
        let can = [
            listed > 0 && at != Some(0),
            at.map_or(0, |at| at + 1) < listed,
        ];
        let says = steps
            .as_ref()
            .map_or_else(|| NONE.to_owned(), PairSteps::says);
        let mut went = None;
        ui.horizontal(|ui| {
            let ways = [
                (Step::Previous, "‹", "The pair before"),
                (Step::Next, "›", "The next pair"),
            ];
            for ((step, sign, name), can) in ways.into_iter().zip(can) {
                let button = ui.add_enabled(can, egui::Button::new(sign));
                crate::lines::named(ui, &button, name);
                if button.on_hover_text(name).clicked() {
                    went = self.step(step, reads);
                }
                if step == Step::Previous {
                    let widest = self.widths.entry(Place::Walked).or_default();
                    *widest = (*widest).max(says.chars().count());
                    let figures = RichText::new(format!("{says:^0$}", *widest));
                    let id = ui.label(figures.font(palette.figures.clone())).id;
                    live(ui, id);
                }
            }
            if let Some(steps) = &steps {
                ui.label(look::quiet(ui, steps.words.as_str()));
            }
        });
        went
    }

    /// `found`'s figures two to a row, as a card's are, each after its name.
    fn columns(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        reads: &Reads,
        found: Vec<Cell>,
    ) -> Option<Went> {
        let mut went = None;
        let mut runs = vec![vec![]];
        for cell in found {
            match cell {
                Cell::Gap => runs.push(vec![]),
                cell => runs.last_mut().unwrap().push(cell),
            }
        }
        let half = (ui.available_width() / 2.0).floor();
        let mut runs = runs.into_iter();
        while let Some(first) = runs.next() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for run in [Some(first), runs.next()].into_iter().flatten() {
                    look::cell(ui, half, |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for cell in run {
                            went = match cell {
                                Cell::Words(name) => {
                                    look::cell(ui, look::NAME, |ui| {
                                        ui.label(look::quiet(ui, name))
                                    });
                                    None
                                }
                                cell => self.cell(ui, palette, reads, cell),
                            }
                            .or(went);
                        }
                    });
                }
            });
        }
        went
    }

    fn cell(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        reads: &Reads,
        cell: Cell,
    ) -> Option<Went> {
        match cell {
            Cell::Words(text) => {
                ui.add(egui::Label::new(text).wrap());
            }
            Cell::Name(text) => {
                let name = RichText::new(text).font(palette.labels.clone());
                ui.add(egui::Label::new(name).extend());
            }
            Cell::Within(text) => {
                ui.add(egui::Label::new(RichText::new(text).color(palette.ink_2)).extend());
            }
            Cell::Gap => ui.add_space(GAP),
            Cell::Kind(end) => self.kind(ui, reads, end),
            Cell::Limit => self.limit(ui, palette, reads),
            Cell::Figure(place, text) => {
                let widest = self.widths.entry(place).or_default();
                *widest = (*widest).max(text.chars().count());
                let mut held = *widest;
                // Under and over change with the limit, up to all of the pairs.
                if let Place::Go(Walk::Under | Walk::Over) = place {
                    let all = self.counts(Walk::Shortest, reads.timebase).0;
                    let side = if place == Place::Go(Walk::Under) {
                        6
                    } else {
                        5
                    };
                    held = held.max(format_count(all as i64).chars().count() + side);
                }
                return self.figure(ui, palette, reads, place, (&text, held));
            }
        }
        None
    }

    fn figure(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        reads: &Reads,
        place: Place,
        (text, widest): (&str, usize),
    ) -> Option<Went> {
        let listed = match place {
            Place::Go(of) => Some(of).filter(|&of| self.counts(of, reads.timebase).1 > 0),
            _ => None,
        };
        let lit = listed.is_some() && listed == self.walk.map(|(of, _)| of);
        let ink = ui.visuals().text_color();
        let format = TextFormat {
            valign: egui::Align::Center,
            ..TextFormat::simple(palette.figures.clone(), ink)
        };
        let mut job = LayoutJob::default();
        let said = TextFormat {
            underline: match (listed, lit) {
                (None, _) => Stroke::NONE,
                (Some(_), lit) => Stroke::new(if lit { 2.0 } else { 1.0 }, ink),
            },
            background: if lit {
                palette.wash
            } else {
                Color32::TRANSPARENT
            },
            ..format.clone()
        };
        job.append(text, 0.0, said);
        // The figures font is monospaced: a character holds a character's room.
        let room = widest.saturating_sub(text.chars().count());
        job.append(&"\u{a0}".repeat(room), 0.0, format);
        let Some(of) = listed else {
            ui.add(egui::Label::new(job).extend());
            return None;
        };
        let button = ui.add(
            egui::Button::new(job)
                .frame(false)
                .wrap_mode(egui::TextWrapMode::Extend),
        );
        let text = text.to_owned();
        button.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, lit, &text));
        (button.clicked()).then(|| self.take(of, 0, reads.timebase))?
    }

    fn kind(&mut self, ui: &mut egui::Ui, reads: &Reads, end: usize) {
        let Some(ends) = &mut self.ends else { return };
        let name = (reads.names)(ends[end].channel);
        let kind = &mut ends[end].kind;
        let menu = egui::ComboBox::from_id_salt(("edges of a pair", end))
            .width(MENU)
            .selected_text(kind.word())
            .show_ui(ui, |ui| {
                for k in [EdgeKind::Rise, EdgeKind::Fall, EdgeKind::Edge] {
                    ui.selectable_value(kind, k, k.word());
                }
            })
            .response;
        ui.ctx().accesskit_node_builder(menu.id, |node| {
            node.set_label(format!("Which edges of {name}"));
        });
    }

    /// The limit's box: a number alone is in the unit the shortest pair is shown in.
    fn limit(&mut self, ui: &mut egui::Ui, palette: &Palette, reads: &Reads) {
        let label = look::cell(ui, look::NAME, |ui| ui.label(look::quiet(ui, "Limit")));
        let field = egui::TextEdit::singleline(&mut self.typed)
            .id_salt("limit of the pairs")
            .hint_text("none")
            .font(palette.figures.clone())
            .text_color_opt(self.wrong.then(|| ui.visuals().error_fg_color))
            .desired_width(LIMIT);
        let field = ui.add(field).labelled_by(label.id);
        if self.wrong {
            field.clone().on_hover_text(HOW);
        }
        if field.changed() {
            self.wrong = false;
        }
        if !field.lost_focus() {
            return;
        }
        let was = self.limit.as_ref().map_or("", |(_, text)| text);
        if keys::VIEWS.pressed(ui.ctx(), keys::TIME, Key::Escape) {
            (self.typed, self.wrong) = (was.to_owned(), false);
            return;
        }
        let text = self.typed.trim().to_owned();
        if text == was {
            return;
        }
        let shown = (self.pairs())
            .and_then(|p| Some(p.unit.format(p.shortest.first()?.ticks, reads.timebase)));
        let shown = shown.unwrap_or_default();
        let limit = match text.is_empty() {
            true => None,
            false => match typed_time(&text, &shown) {
                Some(time) => {
                    let unit = shown.trim_start_matches(|c: char| !c.is_alphabetic());
                    let alone = text.ends_with(|c: char| c.is_ascii_digit());
                    let text = if alone {
                        format!("{text} {unit}")
                    } else {
                        text
                    };
                    Some((time, text))
                }
                None => {
                    self.wrong = true;
                    return;
                }
            },
        };
        self.typed = limit.as_ref().map_or_else(String::new, |(_, t)| t.clone());
        self.limit = limit;
        if matches!(self.walk, Some((Walk::Under | Walk::Over, _))) {
            self.walk = None;
        }
        if keys::VIEWS.pressed(ui.ctx(), keys::TIME, Key::Enter) {
            field.request_focus();
        }
    }
}

/// What the limit's box says of text that isn't a time.
const HOW: &str = "Write a time as \"10 us\"";

/// The edge each cursor is on, the earlier cursor's first: of the channel it was put on, or else of
/// the first drawn that has one there.
fn read_ends(
    recording: &Recording,
    ask: &EndsAsk,
    cancel: &AtomicBool,
) -> Result<[PairEnd; 2], String> {
    let end = |(name, at, on): (&str, i64, Option<usize>)| {
        let on = on.filter(|c| ask.digital.contains(c));
        for channel in on.into_iter().chain(ask.digital.iter().copied()) {
            let (level, ticks) =
                (recording.edges(channel, at, at + 1, cancel)).map_err(|e| e.to_string())?;
            if !ticks.is_empty() {
                let kind = if level {
                    EdgeKind::Fall
                } else {
                    EdgeKind::Rise
                };
                return Ok(PairEnd { channel, kind });
            }
        }
        Err(format!("Put cursor {name} on an edge first"))
    };
    let [first, second] = ask.cursors;
    Ok([end(first)?, end(second)?])
}

fn read_pairs(
    recording: &Recording,
    ask: &Ask,
    cancel: &AtomicBool,
    mut now: impl FnMut((Arc<Pairs>, f32)),
) -> Result<Arc<Pairs>, Error> {
    // The recording a graph shapes is moved already, and a trim is read from the whole of it.
    let shaped = recording.shaped(&ask.shape)?;
    let mut reader = PairReader::new(&shaped, ask.ends, ask.span.clone(), cancel)?;
    let cuts = reader.stretches(&shaped, STRETCH)?;
    let mut said = Instant::now();
    for (i, &until) in cuts.iter().enumerate().skip(1) {
        if reader.read(&shaped, until, cancel)? {
            break;
        }
        if said.elapsed() >= EVERY {
            now((Arc::new(reader.pairs()), i as f32 / (cuts.len() - 1) as f32));
            said = Instant::now();
        }
    }
    Ok(Arc::new(reader.pairs()))
}
