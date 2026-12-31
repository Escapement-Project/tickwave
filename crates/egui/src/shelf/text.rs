//! What a decoder reads as text, as the text it is: its lines one under the other, a value in doubt
//! underlined and a byte that no character stands for in a box. The character under the pointer
//! lights its item, and a press selects that.

use std::cell::RefCell;
use std::ops::Range;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align2, Galley, Key, Painter, Pos2, Rect, RichText, Role, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::{Id, Span};
use escapement_tickwave_present::{self as present, Line, wrapped};
use escapement_tickwave_words::{tr, tr_n};

use super::act::Act;
use super::list::{Boxed, View};
use super::long::{self, Goal, Long, Part, Rolled, Units};
use super::rows::{Key as RowKey, Rows};
use super::{Did, SIDE, Scene};
use crate::controls::region;
use crate::keys::{self, KEYS};

/// How tall a line is.
const LINE: f32 = 20.0;
const GAP: f32 = 12.0;

/// What a run of a line's characters is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    Plain,
    /// The decoder couldn't tell what it was.
    Doubted,
    /// A byte written as an escape, for it is no character.
    Byte,
}

/// The lines as text, a line of them a line, each after its start.
pub(super) fn written(rows: &Rows<'_>, scene: &Scene<'_>, lane: usize) -> String {
    let Rows::Lines { lines, .. } = rows else {
        return String::new();
    };
    let map = &scene.analyses[lane].map;
    (lines.iter())
        .map(|l| {
            let mark = if l.doubted.is_empty() { "" } else { "\t!" };
            let time = present::time(map, scene.timebase, l.start);
            format!("{time}\t{}{mark}\n", l.text)
        })
        .collect()
}

/// Draws the lines of analysis `lane` that `list` has in what `ui` has left; how tall they are.
pub(super) fn show(
    ui: &mut Ui,
    list: &Boxed<'_>,
    lane: usize,
    view: &mut View,
    scene: &Scene<'_>,
    did: &mut Did,
) -> f32 {
    let rows = list.rows;
    let lines = match rows {
        Rows::Lines { lines, .. } => *lines,
        _ => &[],
    };
    let p = scene.p;
    let width = |text: String| {
        let galley = (ui.painter()).layout_no_wrap(text, p.figures.clone(), p.ink);
        galley.size().x
    };
    let map = &scene.analyses[lane].map;
    let words = SIDE + width(present::time(map, scene.timebase, map_end(scene, lane))) + GAP;
    let room = ui.available_width() - words - ui.spacing().scroll.allocated_width() - SIDE;
    let eight = width("\\xff".repeat(8));
    let columns = (room * 32.0 / eight).max(8.0) as usize;
    let wraps = wrapped(lines, columns);
    if let Some((long, part)) = &list.long {
        return rolls(
            ui,
            (list, long, part.as_ref()),
            (lane, words, &wraps, columns),
            view,
            scene,
            did,
        );
    }
    let tall = ui.available_height();
    let mut scroll = ScrollArea::vertical().auto_shrink(false).id_salt("lines");
    let most = (wraps.len() as f32 * LINE - tall).max(0.0);
    if std::mem::take(&mut view.places) && !lines.is_empty() {
        let k = rows.from(scene.window.start, scene);
        let at = wraps.partition_point(|&(line, _)| line < k);
        scroll = scroll.vertical_scroll_offset((at as f32 * LINE).min(most));
    }
    let focus = std::mem::take(&mut view.focus);
    let salt = ("the text", lane);
    let viewed = region(
        ui,
        salt,
        (Role::ScrollView, tr!("Lines")),
        |ui, _, focused| {
            if let Some(by) = focused.then(|| scrolled(ui, view.height)).flatten() {
                scroll = scroll.vertical_scroll_offset((view.offset + by).clamp(0.0, most));
            }
            let mut pressed = focus;
            let out = scroll.show_rows(ui, LINE, wraps.len(), |ui, range| {
                for &(k, from) in &wraps[range] {
                    let part = from..from + columns;
                    pressed |= line(ui, (lane, &lines[k], part), words, scene, did);
                }
            });
            let viewed = (out.state.clamped_offset().y, out.inner_rect.height());
            (pressed, viewed)
        },
    );
    (view.offset, view.height) = viewed;
    wraps.len() as f32 * LINE
}

/// `show`, of a `long` list that has a `part` of its lines: those `wraps` of them, `columns` wide,
/// from `words` on.
fn rolls(
    ui: &mut Ui,
    (list, long, part): (&Boxed<'_>, &Long, Option<&Part>),
    (lane, words, wraps, columns): (usize, f32, &[(usize, usize)], usize),
    view: &mut View,
    scene: &Scene<'_>,
    did: &mut Did,
) -> f32 {
    let lines = match list.rows {
        Rows::Lines { lines, .. } => *lines,
        _ => &[],
    };
    if std::mem::take(&mut view.places) {
        view.reel.goal = Some(Goal::Time(scene.window.start));
    }
    let mut reel = std::mem::take(&mut view.reel);
    let focus = std::mem::take(&mut view.focus);
    let units = Units {
        len: wraps.len(),
        tall: LINE,
        start: &|k| list.rows.start(wraps[k].0, scene).unwrap_or(long.of.start),
        unit: &|k| Some((list.rows.key(wraps[k].0)?, wraps[k].1)),
        place: &|(key, from)| {
            let k = list.rows.place(key)?;
            let past = wraps.partition_point(|&(line, at)| (line, at) <= (k, from));
            past.checked_sub(1)
        },
    };
    let salt = ("the text", lane);
    region(
        ui,
        salt,
        (Role::ScrollView, tr!("Lines")),
        |ui, _, focused| {
            let tall = ui.available_height();
            match focused.then(|| scrolled(ui, tall)).flatten() {
                Some(f32::INFINITY) => reel.goal = Some(Goal::Last),
                Some(f32::NEG_INFINITY) => reel.goal = Some(Goal::First),
                Some(by) => reel.by(f64::from(by / LINE)),
                None => {}
            }
            let mut pressed = focus;
            reel.roll(
                ui,
                scene,
                (long, part),
                &units,
                &mut |ui, rolled| match rolled {
                    Rolled::There(k) => {
                        let (at, from) = wraps[k];
                        let part = from..from + columns;
                        pressed |= line(ui, (lane, &lines[at], part), words, scene, did);
                    }
                    Rolled::Counted(time) => long::counted(ui, scene, SIDE, time),
                },
            );
            (pressed, ())
        },
    );
    view.reel = reel;
    f32::MAX
}

/// The last tick of the recording on lane `lane`'s timeline: as wide as a time gets.
fn map_end(scene: &Scene<'_>, lane: usize) -> i64 {
    scene.analyses[lane].map.first_at(scene.length)
}

/// How far the key pressed this frame scrolls, `view` the height in sight.
fn scrolled(ui: &Ui, view: f32) -> Option<f32> {
    let page = (view - LINE).max(LINE);
    let (key, _) = KEYS.taken(ui.ctx(), keys::TEXT).first().copied()?;
    Some(match key {
        Key::ArrowDown => LINE,
        Key::ArrowUp => -LINE,
        Key::PageDown => page,
        Key::PageUp => -page,
        Key::Home => f32::NEG_INFINITY,
        _ => f32::INFINITY,
    })
}

/// The runs of `text`, the characters of a line from its `part`'s first on, whose items are `from`.
fn runs(line: &Line, text: &str, from: &[Id]) -> Vec<(Is, String)> {
    let mut runs: Vec<(Is, Option<Id>, String)> = Vec::new();
    for (c, id) in text.chars().zip(from) {
        let doubted = line.doubted.contains(id);
        // An escape is as many characters of one item, the first a backslash.
        let goes_on = matches!(runs.last(), Some((Is::Byte, Some(was), _)) if was == id);
        let is = match (goes_on, doubted, c) {
            (true, ..) | (_, false, '\\') => Is::Byte,
            (_, true, _) => Is::Doubted,
            _ => Is::Plain,
        };
        match runs.last_mut() {
            Some((was, of, run)) if *was == is && (is != Is::Byte || goes_on) => {
                *of = Some(*id);
                run.push(c);
            }
            _ => runs.push((is, Some(*id), c.into())),
        }
    }
    runs.into_iter()
        // A backslash alone is itself.
        .map(|(is, _, run)| match is == Is::Byte && run.len() == 1 {
            true => (Is::Plain, run),
            false => (is, run),
        })
        .collect()
}

/// The characters `part` of `line`, a line of analysis `lane`, from `words` on, the first after the
/// line's start; whether it was pressed.
fn line(
    ui: &mut Ui,
    (lane, line, part): (usize, &Line, Range<usize>),
    words: f32,
    scene: &Scene<'_>,
    did: &mut Did,
) -> bool {
    let p = scene.p;
    let size = vec2(ui.available_width(), LINE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK);
    let (skip, take) = (part.start, part.len());
    let text: String = line.text.chars().skip(skip).take(take).collect();
    let an = &scene.analyses[lane];
    let first = part.start == 0;
    let time = first.then(|| present::time(&an.map, scene.timebase, line.start));
    let marked = line.doubts(part.clone());
    let said = time
        .as_ref()
        .map_or_else(|| text.clone(), |t| format!("{t}  {text}"));
    let named = if marked { said + "  !" } else { said };
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &named));
    let painter = ui.painter_at(rect);
    let y = rect.center().y;
    let at = pos2(rect.left() + SIDE, y);
    let time = time.unwrap_or_default();
    painter.text(at, Align2::LEFT_CENTER, time, p.figures.clone(), p.ink_2);
    let from = &line.from[part.start.min(line.from.len())..];
    let runs = runs(line, &text, from);
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for (is, run) in &runs {
        let ink = if *is == Is::Byte { p.ink_2 } else { p.ink };
        let mut format = TextFormat::simple(p.figures.clone(), ink);
        if *is == Is::Doubted {
            format.color = p.attention_ink;
            format.underline = Stroke::new(1.0, p.attention_ink);
        }
        job.append(run, 0.0, format);
    }
    let galley = painter.layout_job(job);
    let origin = pos2(rect.left() + words, y - galley.size().y / 2.0);
    boxes(&painter, &galley, origin, &runs, scene);
    let under = response.hover_pos().and_then(|q| cell(&galley, origin, q));
    if let Some((k, cell)) = under
        && let Some(id) = line.from.get(part.start + k)
        && let Some(span) = spanned(scene, lane, id)
    {
        painter.rect_filled(cell, 0.0, p.wash);
        did.lit = Some(span);
        if response.clicked() {
            let at = an.on_axis(span.start, Some(span.end));
            did.acts.push(Act::Go(RowKey::Item(lane, *id), at));
        }
    }
    painter.galley(origin, galley, p.ink);
    response.clicked()
}

/// Item `id` of analysis `lane`'s span, as the window or the list holds it.
fn spanned(scene: &Scene<'_>, lane: usize, id: &Id) -> Option<Span> {
    let listed = scene.r.and_then(|r| r.listed_store(lane));
    let stores = [listed, Some(scene.analyses[lane].store)];
    let item = (stores.into_iter().flatten()).find_map(|s| s.items().get(id))?;
    Some(present::selected::span_of(item))
}

/// The character of `galley`, drawn from `origin`, under `at`, and where it is.
fn cell(galley: &Galley, origin: Pos2, at: Pos2) -> Option<(usize, Rect)> {
    let placed = galley.rows.first()?;
    let x = at.x - origin.x - placed.pos.x;
    let k = (placed.row.glyphs.iter()).position(|g| {
        let r = g.logical_rect();
        r.left() <= x && x < r.right()
    })?;
    let cell = placed.row.glyphs[k].logical_rect();
    Some((k, cell.translate(origin.to_vec2() + placed.pos.to_vec2())))
}

/// A box about each byte of `runs` that no character stands for.
fn boxes(
    painter: &Painter,
    galley: &Galley,
    origin: Pos2,
    runs: &[(Is, String)],
    scene: &Scene<'_>,
) {
    let Some(placed) = galley.rows.first() else {
        return;
    };
    let mut from = 0;
    for (is, run) in runs {
        let to = from + run.chars().count();
        // A line's end is shown, but is no byte astray.
        let newline = run == "\\n";
        if let (Is::Byte, false, Some(glyphs)) = (*is, newline, placed.row.glyphs.get(from..to)) {
            let span = (glyphs.iter())
                .map(|g| g.logical_rect())
                .reduce(|a, b| a.union(b));
            if let Some(span) = span {
                let at = span.translate(origin.to_vec2() + placed.pos.to_vec2());
                let edge = Stroke::new(1.0, scene.p.hair);
                painter.rect_stroke(at.expand2(vec2(0.0, 1.0)), 2.0, edge, StrokeKind::Inside);
            }
        }
        from = to;
    }
}

/// The counts of a text, and the lines they are of: how many, and where the first and the last
/// start.
pub(super) type Counted = RefCell<Option<((usize, i64, i64), [usize; 2])>>;

/// How many bytes of `rows` are in doubt, and how many no character stands for, as `held` from a
/// frame before where they are the same.
pub(super) fn counts(rows: &Rows<'_>, held: &Counted) -> Option<[usize; 2]> {
    let Rows::Lines { lines, .. } = rows else {
        return None;
    };
    let of = (lines.len(), lines.first()?.start, lines.last()?.start);
    if let Some((was, counts)) = *held.borrow()
        && was == of
    {
        return Some(counts);
    }
    let mut counts = [0; 2];
    for line in *lines {
        for (is, run) in runs(line, &line.text, &line.from) {
            counts[0] += if is == Is::Doubted {
                run.chars().count()
            } else {
                0
            };
            counts[1] += usize::from(is == Is::Byte && run != "\\n");
        }
    }
    *held.borrow_mut() = Some((of, counts));
    Some(counts)
}

/// What the marks in the text mean, each drawn as it is there, with how many there are.
pub(super) fn legend(ui: &mut Ui, scene: &Scene<'_>, [doubted, astray]: [usize; 2]) {
    use escapement_tickwave_decode::grouped;
    let p = scene.p;
    let quiet = |s: String| RichText::new(s).color(p.ink_2);
    if doubted > 0 {
        let ab = RichText::new("ab")
            .font(p.figures.clone())
            .color(p.attention_ink);
        ui.label(ab.underline());
        ui.label(quiet(tr_n!(
            doubted,
            "in doubt {n}",
            n = grouped(doubted as u64)
        )));
    }
    if astray > 0 {
        let r = ui.label(
            RichText::new("\\x00")
                .font(p.figures.clone())
                .color(p.ink_2),
        );
        let edge = Stroke::new(1.0, p.hair);
        ui.painter()
            .rect_stroke(r.rect.expand(1.0), 2.0, edge, StrokeKind::Inside);
        ui.label(quiet(tr_n!(
            astray,
            "not text {n}",
            n = grouped(astray as u64)
        )));
    }
}
