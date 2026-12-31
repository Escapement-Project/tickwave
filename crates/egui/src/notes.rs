//! The lane of notes over a graph's rows: the annotations that meet the window on the channels
//! shown, and the aliases a decode resolves, as brackets for spans and ticks for points, each with
//! its label where it fits (`view::notes::layout`), in sub-lanes; how many it leaves out, said
//! beside it; the note the pointer is over, washed, with what it says on hover; the focused note
//! in ink; and the bounds of those two, or of every note, ruled across the rows.

use std::ops::Range;

use egui::{Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2};
use escapement_tickwave_view::format::annotations::{Annotation, Role};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::notes::{self, NoteIn, NoteOut};
use escapement_tickwave_view::readouts::{format_count, format_interval};
use escapement_tickwave_view::{MarkerCursor, Page};
use escapement_tickwave_words::{Marked, of, tr, tr_mark, tr_n};

use crate::layout::View;
use crate::palette::{PROVISIONAL_DASH, Palette};

/// Room kept between two labels in a sub-lane.
pub(crate) const GAP: f64 = 8.0;
/// How far past a note's extent the pointer still reads it, in points.
const REACH: f32 = 3.0;
/// The notes' lane holds this many sub-lanes, each a label's row and its bracket under it.
pub(crate) const NOTE_LANES: usize = 3;
/// What the pointer over the count of the notes left out says.
pub(crate) const LEFT_OUT: Marked = tr_mark!("Zoom in or use the list");

/// A sidecar's alias of a decoded item as a decode resolves it (ANNOTATIONS.md, "Decoded items"):
/// the annotation it stands for, resolved while current, else its own fields at its anchor; the
/// anchor, where it takes its sub-lane and its label in every state; its place in sidecar order;
/// how it looks; and what the pointer resting on it shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CitedMarker {
    pub annotation: Annotation,
    pub anchor: i64,
    pub arrival: u64,
    pub look: CitedLook,
    pub hover: String,
}

/// How a cited alias draws: current, as any note; pending, pale and dashed, as a provisional
/// window's items; missing, dashed in the attention ink. Each keeps its place in the lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(feature = "decode"),
    expect(dead_code, reason = "a decode resolves markers pending or missing")
)]
pub(crate) enum CitedLook {
    Current,
    Pending,
    Missing,
    /// One being written: in ink, and a click on it goes nowhere.
    Written,
}

/// A note as the reader who writes it has it so far, for `Graph::writing`.
#[derive(Clone, Debug, PartialEq)]
pub struct WrittenNote {
    /// Its id is nobody's to read: a note has one once it is in its file. None while it has no
    /// place, and nothing is drawn of it.
    pub annotation: Option<Annotation>,
    /// The ids of the notes it is drawn in place of: its own as the file has it, and the one it
    /// names.
    pub instead: Vec<String>,
    /// The place in the sidecar's order of the note it changes (`MarkerCursor::arrival`), which paints
    /// nothing meanwhile.
    pub changes: Option<u64>,
    /// The role that comes with it, which its paint may name.
    pub role: Option<Role>,
}

/// The note the reader clicked in the lane of notes in a frame. The graph shows it, as the web
/// view's label click does: the window `notes::around` it, eased, and `ViewState::note`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ClickedNote {
    /// A marker's annotation id, or an alias's a decode resolves.
    pub id: String,
    /// The marker's cursor; None for an alias a decode resolves, which has none.
    pub cursor: Option<MarkerCursor>,
    /// On the axis; a point's is `start..start`.
    pub span: Range<i64>,
}

/// The height of a lane of notes with `lines` sub-lanes, each a label's line, and two points over and
/// under them; 0 with none.
pub(crate) fn notes_height(lines: usize, label_row: f32) -> f32 {
    match lines {
        0 => 0.0,
        n => n as f32 * label_row + 4.0,
    }
}

/// An annotation the lane takes: a marker of the recording's, or an alias a decode resolves.
pub(crate) struct Note<'a> {
    pub annotation: &'a Annotation,
    /// A marker's cursor; an alias a decode resolves has none.
    pub cursor: Option<MarkerCursor>,
    /// Where an alias takes its sub-lane and its label, whatever its span.
    pub anchor: Option<i64>,
    /// Its place in sidecar order, which keeps notes that tie in the lane's order in it.
    arrival: u64,
    pub look: CitedLook,
    /// What an alias's hover says: its words and where it stands.
    pub hover: Option<&'a str>,
    pub text: String,
}

/// The lane laid out for a frame: its notes, where each lies, and how many it left out.
pub(crate) struct Laid<'a> {
    pub rect: Rect,
    /// The window and the lane's width in whole points that `x` places a tick by.
    window: Range<i64>,
    width: u32,
    /// A sub-lane's height.
    pub row: f32,
    pub notes: Vec<Note<'a>>,
    /// Where each note laid out lies, by its place in `notes`, in order of sub-lane.
    pub out: Vec<NoteOut>,
    /// The notes the lane takes in the window that it doesn't lay out: those the page left out,
    /// and those no sub-lane has room for.
    pub left_out: usize,
    /// The host's words for an empty lane: where no annotation lies on a channel shown, an alias a
    /// decode resolves among them, anywhere in the recording, as the web's `laneSays` has it.
    pub says: Option<&'a str>,
}

/// What a frame lays the lane out from.
pub(crate) struct Lane<'a> {
    /// Where the lane lies, over the first row.
    pub rect: Rect,
    /// Its width in whole points, which the page was asked for (`NoteLane`): it lays out over that
    /// many, so that it places the page's notes as the view did, then maps them onto the plot.
    pub width: u32,
    pub label_row: f32,
    /// The window's page of notes the view laid out for this lane (`MarkerQuery::notes`), and
    /// whether any annotation lies on the channels shown anywhere (`MarkerAnswer::notes_anywhere`).
    pub page: Option<&'a Page>,
    pub anywhere: Option<bool>,
    pub cited: &'a [CitedMarker],
    /// The channels shown, by name.
    pub channels: &'a [String],
    /// What the host has the lane say where it takes nothing.
    pub empty: Option<&'a str>,
    /// The page's notes a row's move carries since the page was read (`moved`).
    pub moved: &'a [Moved],
    /// The note being written, which has the first sub-lane for itself: the others then keep
    /// theirs as its ends are dragged past them.
    pub written: Option<&'a WrittenNote>,
}

/// A note of a page moved: its place on the page, its annotation and its cursor.
pub(crate) type Moved = (usize, Annotation, MarkerCursor);

/// Each note on `page` that `by` gives a move, moved by it, in the page's order.
pub(crate) fn moved(page: &Page, by: impl Fn(&Annotation) -> i64) -> Vec<Moved> {
    let mut out = Vec::new();
    for (k, m) in page.entries.iter().enumerate() {
        let d = by(&m.annotation);
        if d != 0 {
            let mut a = m.annotation.clone();
            a.start = a.start.saturating_add(d);
            a.end = a.end.map(|e| e.saturating_add(d));
            let cursor = MarkerCursor {
                tick: m.cursor.tick.saturating_add(d),
                ..m.cursor
            };
            out.push((k, a, cursor));
        }
    }
    out
}

/// Points on the plot, `rect` across, a unit of a lane `width` whole points wide.
fn per(rect: Rect, width: u32) -> f64 {
    f64::from(rect.width()) / f64::from(width.max(1))
}

impl<'a> Lane<'a> {
    /// Its notes over `window` in the lane's order, the one being written last, and how many the
    /// others are.
    fn listed(&self, window: &Range<i64>) -> (Vec<Note<'a>>, usize) {
        let none = Default::default();
        let moved = self.moved;
        let own = (self
            .page
            .into_iter()
            .flat_map(|p| p.entries.iter().enumerate()))
        .map(|(k, m)| {
            let (annotation, cursor) = match moved.binary_search_by_key(&k, |x| x.0) {
                Ok(j) => (&moved[j].1, moved[j].2),
                Err(_) => (&m.annotation, m.cursor),
            };
            Note {
                annotation,
                cursor: Some(cursor),
                anchor: None,
                arrival: cursor.arrival,
                look: CitedLook::Current,
                hover: None,
                text: notes::text(annotation),
            }
        });
        let cited = (self.cited.iter())
            .filter(|c| window.contains(&c.anchor))
            .filter(|c| notes::takes(&c.annotation, self.channels, &none))
            .map(|c| Note {
                annotation: &c.annotation,
                cursor: None,
                anchor: Some(c.anchor),
                arrival: c.arrival,
                look: c.look,
                hover: Some(&c.hover),
                text: notes::text(&c.annotation),
            });
        let mut list: Vec<Note<'a>> = own.chain(cited).collect();
        if let Some(w) = self.written {
            list.retain(|n| !w.instead.contains(&n.annotation.id));
        }
        list.sort_by(|a, b| {
            notes::by_time(a.annotation, b.annotation).then(a.arrival.cmp(&b.arrival))
        });
        let others = list.len();
        let written = self.written.and_then(|w| w.annotation.as_ref());
        let meets =
            |a: &&Annotation| a.start < window.end && a.end.unwrap_or(a.start) >= window.start;
        list.extend(written.filter(meets).map(|annotation| Note {
            annotation,
            cursor: None,
            anchor: None,
            arrival: 0,
            look: CitedLook::Written,
            hover: None,
            text: notes::text(annotation),
        }));
        (list, others)
    }

    /// The lane over `view`: the page's markers, and each alias the decode resolves that the
    /// lane takes and whose anchor lies in the window, in the lane's order (`notes::by_time`, then
    /// sidecar order), laid out at `width`'s scale with labels as `palette` measures them, and
    /// mapped onto the plot by its width. With no alias, every note on the page is placed, and in
    /// the sub-lane the view gave it where the view thinned none.
    pub(crate) fn lay_out(self, ui: &Ui, palette: &Palette, view: &View) -> Laid<'a> {
        let row = self.label_row;
        let window = &view.window;
        let (list, others) = self.listed(window);
        let ins: Vec<NoteIn<'_>> = (list.iter())
            .map(|n| NoteIn {
                start: n.annotation.start,
                end: n.annotation.end,
                text: &n.text,
                at: n.anchor,
            })
            .collect();
        let measure = |s: &str| {
            let galley =
                ui.painter()
                    .layout_no_wrap(s.to_owned(), palette.labels.clone(), palette.ink);
            f64::from(galley.size().x)
        };
        let x_at = notes::lane_x(window, self.width);
        let lane = 0.0..f64::from(self.width);
        let (ins, written) = ins.split_at(others);
        let own = usize::from(self.written.is_some());
        let lay = |ins, lanes| notes::layout(ins, &x_at, lane.clone(), lanes, measure, GAP);
        let lanes = ((self.rect.height() - 4.0) / row).round() as usize;
        let mut out = lay(ins, lanes - own);
        if self.written.is_some() {
            out.iter_mut().for_each(|o| o.lane += own);
            out.extend(lay(written, own).into_iter().map(|mut o| {
                o.note += others;
                o
            }));
        }
        // Onto the plot, by its scale: the ticks then lie on the trace's x.
        let (left, per) = (f64::from(self.rect.left()), per(self.rect, self.width));
        for o in &mut out {
            let on = |x: f64| left + x * per;
            (o.x0, o.x1, o.label_x) = (on(o.x0), on(o.x1), on(o.label_x));
            (o.left, o.right) = (on(o.left), on(o.right));
        }
        let past = self
            .page
            .map_or(0, |p| p.total.saturating_sub(p.entries.len()));
        let left_out = past + list.len().saturating_sub(out.len());
        // One naming no channel lies on every one. `notes_anywhere` counts the recording's own.
        let shown = |a: &Annotation| {
            a.channels.is_empty() || a.channels.iter().any(|c| self.channels.contains(c))
        };
        let says = (self.empty).filter(|_| {
            self.written.is_none()
                && self.anywhere == Some(false)
                && !self.cited.iter().any(|c| shown(&c.annotation))
        });
        Laid {
            rect: self.rect,
            window: window.clone(),
            width: self.width,
            row,
            notes: list,
            out,
            left_out,
            says,
        }
    }
}

impl Laid<'_> {
    /// Where tick `t` lies across the lane, in points: the lane's ticks' x, and its rules'.
    fn x(&self, t: i64) -> f32 {
        let per = per(self.rect, self.width);
        self.rect.left() + (notes::lane_x(&self.window, self.width)(t) * per) as f32
    }

    /// The top of sub-lane `lane`.
    fn top(&self, lane: usize) -> f32 {
        self.rect.top() + 2.0 + lane as f32 * self.row
    }

    /// How far down the brackets of sub-lane `lane` lie: a label's row ends there.
    fn bracket(&self, lane: usize) -> f32 {
        self.top(lane) + self.row - 3.0
    }

    /// What note `o` takes in its sub-lane, its bracket and its label, and the reach around them.
    fn extent(&self, o: &NoteOut) -> Rect {
        let top = self.top(o.lane);
        Rect::from_min_max(
            pos2(o.left as f32 - REACH, top),
            pos2(o.right as f32 + REACH, top + self.row),
        )
    }

    /// The note laid out under `p`, by its place in `out`: the first whose extent holds it.
    pub(crate) fn at(&self, p: Pos2) -> Option<usize> {
        if !self.rect.contains(p) {
            return None;
        }
        self.out.iter().position(|o| self.extent(o).contains(p))
    }

    /// Note `i` of `out` as a click on it reports it.
    pub(crate) fn clicked(&self, i: usize) -> Option<ClickedNote> {
        let n = Some(&self.notes[self.out.get(i)?.note]);
        let n = n.filter(|n| n.look != CitedLook::Written)?;
        let a = n.annotation;
        Some(ClickedNote {
            id: a.id.clone(),
            cursor: n.cursor,
            span: a.start..a.end.unwrap_or(a.start).max(a.start),
        })
    }

    /// Note `i` of `out` answers the pointer resting on it with its time, its words and its text, or
    /// an alias with what its decode says of it. `tick` is the recording's timebase and the finest
    /// source's tick.
    pub(crate) fn hover(&self, ui: &Ui, id: egui::Id, i: usize, tick: (Ratio, Ratio)) {
        let Some(o) = self.out.get(i) else {
            return;
        };
        let n = &self.notes[o.note];
        let mut said = match n.hover {
            Some(said) => said.to_owned(),
            None => {
                let at = |t: i64| format_interval(t, tick.0, tick.1);
                let a = n.annotation;
                let when = match a.end {
                    Some(end) if end > a.start => {
                        tr!("{first} to {second}", first = at(a.start), second = at(end))
                    }
                    _ => at(a.start),
                };
                match n.text.is_empty() {
                    true => when,
                    false => format!("{when} · {}", n.text),
                }
            }
        };
        if let Some(text) = n.annotation.text.as_deref().map(str::trim)
            && !text.is_empty()
        {
            said = format!("{said}\n{text}");
        }
        ui.interact(self.extent(o), id.with(("note", i)), Sense::hover())
            .on_hover_text(said);
    }

    /// Draws the lane, the note `lit` washed and the note `focus` names in ink: each note's
    /// bracket or tick and its label, an alias's look as a provisional window's items have it
    /// where it is pending or missing; the host's words where it takes nothing.
    fn paint(&self, ui: &Ui, palette: &Palette, lit: Option<usize>, focus: Option<&str>) {
        let p = palette;
        let painter = ui.painter().with_clip_rect(self.rect);
        if let Some(o) = lit.and_then(|i| self.out.get(i)) {
            painter.rect_filled(self.extent(o).shrink2(egui::vec2(0.0, 0.5)), 0.0, p.wash);
        }
        for o in &self.out {
            let n = &self.notes[o.note];
            let ink = match n.look {
                CitedLook::Missing => p.attention_ink,
                CitedLook::Written => p.ink,
                _ if focus == Some(n.annotation.id.as_str()) => p.ink,
                _ => p.ink_2,
            };
            let ink = match n.look {
                CitedLook::Pending => ink.gamma_multiply(p.pale),
                _ => ink,
            };
            let top = self.top(o.lane);
            let foot = top + self.row - 0.5;
            let (x0, x1) = (o.x0 as f32, o.x1 as f32);
            let mark = match o.point {
                true => vec![pos2(x0, top + 3.0), pos2(x0, foot)],
                false => {
                    let by = self.bracket(o.lane);
                    vec![pos2(x0, foot), pos2(x0, by), pos2(x1, by), pos2(x1, foot)]
                }
            };
            stroke_mark(&painter, mark, ink, n.look);
            if let Some(label) = &o.label {
                let galley = painter.layout_no_wrap(label.clone(), p.labels.clone(), ink);
                let at = pos2(o.label_x as f32, self.bracket(o.lane) - galley.size().y);
                painter.galley(at, galley, ink);
            }
        }
        if let Some(words) = self.says {
            let at = pos2(self.rect.left() + 4.0, self.top(0));
            painter.text(at, Align2::LEFT_TOP, words, p.labels.clone(), p.ink_2);
        }
    }

    /// Says how many notes the lane left out, beside it in the names column `gutter`, the remedy
    /// on hover; nothing where it left none out.
    pub(crate) fn count(&self, ui: &Ui, id: egui::Id, gutter: Rect, palette: &Palette) {
        if self.left_out == 0 {
            return;
        }
        let beside = Rect::from_min_max(
            pos2(gutter.left(), self.rect.top()),
            pos2(gutter.right(), self.rect.bottom()),
        );
        let painter = ui.painter().with_clip_rect(beside);
        let laid = |words: String| painter.layout_job(palette.counted(&words, palette.ink_2));
        // The first that fits: cut off, a count would read as another.
        let count = format_count(self.left_out as i64);
        let shorter = [format!("+{count}"), format!("+{}k", self.left_out / 1000)];
        let mut galley = laid(tr_n!(self.left_out, "{n} more", n = count));
        for words in shorter {
            if galley.size().x > beside.width() - 6.0 {
                galley = laid(words);
            }
        }
        let up = self.bracket(0) - galley.size().y;
        let at = pos2(beside.right() - 6.0 - galley.size().x, up);
        let rect = Rect::from_min_size(at, galley.size());
        painter.galley(at, galley, palette.ink_2);
        ui.interact(
            rect.intersect(beside),
            id.with("notes left out"),
            Sense::hover(),
        )
        .on_hover_text(of(LEFT_OUT));
    }
}

/// The lane as a frame draws it: laid out, the note lit by its place in `out`, the focused note by
/// id, and whether every note's bounds are ruled.
pub(crate) struct Drawing<'a> {
    pub laid: &'a Laid<'a>,
    pub lit: Option<usize>,
    pub focus: Option<&'a str>,
    pub every: bool,
}

impl Drawing<'_> {
    /// Under the rows, from the lane's foot to `foot`: hair rules at the bounds of the focused and
    /// the lit note, or of every note; with every note's, the lit span washed across.
    pub(crate) fn under_rows(&self, ui: &Ui, palette: &Palette, foot: f32) {
        let Laid { rect, notes, .. } = self.laid;
        let top = rect.bottom();
        if foot <= top {
            return;
        }
        let painter = ui.painter();
        let lit = (self.lit.and_then(|i| self.laid.out.get(i))).map(|o| &notes[o.note]);
        let x = |t: i64| self.laid.x(t);
        if self.every
            && let Some(a) = lit.map(|n| n.annotation)
            && let Some(end) = a.end
        {
            let (x0, x1) = (x(a.start).max(rect.left()), x(end).min(rect.right()));
            if x1 > x0 {
                let wash = Rect::from_min_max(pos2(x0, top), pos2(x1, foot));
                painter.rect_filled(wash, 0.0, palette.wash);
            }
        }
        let focused = |n: &&Note<'_>| self.focus == Some(n.annotation.id.as_str());
        let ruled: Vec<&Note<'_>> = match self.every {
            true => notes.iter().collect(),
            false => (notes.iter().filter(focused)).chain(lit).collect(),
        };
        let stroke = Stroke::new(1.0, palette.hair);
        let mut xs: Vec<f32> = (ruled.iter())
            .flat_map(|n| [Some(n.annotation.start), n.annotation.end])
            .flatten()
            .map(x)
            .filter(|x| (rect.left()..=rect.right()).contains(x))
            .collect();
        xs.sort_by(f32::total_cmp);
        xs.dedup();
        for x in xs {
            painter.line_segment([pos2(x, top), pos2(x, foot)], stroke);
        }
    }

    /// The lane itself (`Laid::paint`).
    pub(crate) fn lane(&self, ui: &Ui, palette: &Palette) {
        self.laid.paint(ui, palette, self.lit, self.focus);
    }
}

/// A note's bracket or tick through `points`: solid where it is current, dashed as a provisional
/// window's items are where it is pending or missing.
fn stroke_mark(painter: &egui::Painter, points: Vec<Pos2>, ink: Color32, look: CitedLook) {
    let stroke = Stroke::new(1.0, ink);
    match look {
        CitedLook::Current | CitedLook::Written if points.len() == 2 => {
            painter.line_segment([points[0], points[1]], stroke);
        }
        CitedLook::Current | CitedLook::Written => {
            painter.add(Shape::line(points, stroke));
        }
        CitedLook::Pending | CitedLook::Missing => {
            let [dash, gap] = PROVISIONAL_DASH;
            painter.extend(Shape::dashed_line(&points, stroke, dash, gap));
        }
    }
}
