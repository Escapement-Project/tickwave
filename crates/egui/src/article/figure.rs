//! The stretch of one note or decoded item, as the page's `<tickwave-inset>` has it: its label and its
//! text, the channels it is on, the row of its decoder, and under them what it measures and who drives
//! the wires. What it has, and so how tall it is, is settled as it is first laid out.

use std::collections::HashMap;
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align2, Color32, CursorIcon, FontId, Galley, Id, Pos2, Rect, Response, Role, Sense, Shape,
    TextStyle, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_view::ChannelKind;
use escapement_tickwave_view::scale::{Rounded, rounded};

use super::reads::{Figure, Says};
use super::stands::said;
use super::{Article, Linked};
use crate::cells::{cut, cut_name, ring, whole_name};
use crate::decode::aside::row_of;
use crate::decode::stretch::{Drawn as Of, Stretch, drove, noted};
use crate::decode::{Decode, Phase, Running, decoder_tall, row_in};
use crate::draw::{Pen, driven_trace, lane_levels, role_pen_of, small_trace, swatch};
use crate::palette::Palette;
use crate::shelf::roles;
use crate::shelf::trace::step;
use crate::viewer::{Facts, FigureChannels, Viewer, shown_of, valued};

/// The room beside its words, and between what stands under one another.
const SIDE: f32 = 4.0;
const APART: f32 = 4.0;
/// How tall a wire's row is and an analog channel's, and the room over and under what that one draws.
const WIRE: f32 = 26.0;
const ANALOG: f32 = 56.0;
const SPARE: f32 = 3.0;
/// The most of the rows' names, how many digits an analog one's values may take there, and what parts them
/// from what is drawn.
const NAMES: f32 = 110.0;
const DIGITS: f32 = 8.0;
const GAP: f32 = 8.0;
/// How long a driver's line is in the key, and from it to its name, and to the next.
const SWATCH: f32 = 18.0;
const BESIDE: f32 = 5.0;
const NEXT: f32 = 12.0;
/// How long, in seconds, one that isn't whole yet waits before it is laid out with what is known.
const WAIT: f64 = 0.5;

/// Those that the app's page has, by their places in it.
#[derive(Default)]
pub(super) struct Figures {
    kept: HashMap<Id, Kept>,
    pass: u64,
}

struct Kept {
    /// When it was first asked for.
    from: f64,
    laid: Laid,
    /// It has been shown, and keeps what it is laid out with.
    stands: bool,
    columns: Option<u32>,
    drawn: Option<Drawn>,
    pass: u64,
}

/// What it has.
#[derive(Default)]
struct Laid {
    label: String,
    text: String,
    rows: Vec<Row>,
    foot: bool,
}

struct Row {
    /// By its place in the recording; None for the row of the item's decoder.
    channel: Option<usize>,
    name: String,
    tall: f32,
}

/// Its words and its size, `width` wide.
pub(super) struct Sized {
    /// Its label, its text, and what stands in place of its rows where it has none, as far as it has them.
    words: Vec<Arc<Galley>>,
    names: f32,
    foot: f32,
    pub size: Vec2,
}

/// What its rows draw from `at`, each shape with what it is clipped to, and who drives them.
struct Drawn {
    look: Look,
    at: Pos2,
    shapes: Vec<(Rect, Shape)>,
    drivers: Vec<(String, Pen)>,
}

#[derive(Clone, PartialEq)]
struct Look {
    size: Vec2,
    per_point: f32,
    palette: Arc<Palette>,
    /// How often more was read of it.
    stamp: u64,
}

/// What its rows are drawn from.
struct Scene<'a> {
    facts: &'a Facts,
    decode: Option<&'a Decode>,
    figure: &'a Figure<'a>,
    p: &'a Arc<Palette>,
}

impl Laid {
    /// Of `figure`, whose rows are left out where there is no such thing to draw.
    fn of(viewer: &Viewer, decode: Option<&Decode>, figure: &Figure<'_>, none: bool) -> Self {
        let note = figure.note;
        let label = note.label.as_deref().filter(|label| !label.is_empty());
        let mut laid = Self {
            label: label.unwrap_or(&note.id).to_owned(),
            text: note.text.as_deref().unwrap_or_default().trim().to_owned(),
            ..Self::default()
        };
        if none {
            return laid;
        }
        let facts = viewer.facts();
        let channels = viewer.recording(|r| shown_of(r, note));
        let row = |c: usize| Row {
            channel: Some(c),
            name: facts.shown[c].clone(),
            tall: match facts.channels[c].kind {
                ChannelKind::Digital => WIRE,
                _ => ANALOG,
            },
        };
        laid.rows = channels.into_iter().map(row).collect();
        if let (Some((k, id)), Some(decode)) = (figure.item, decode)
            && let Phase::Running(r) = &decode.lock().phase
            && let Some(lane) = r.lanes.get(k)
        {
            laid.rows.push(Row {
                channel: None,
                name: lane.name.clone(),
                tall: decoder_tall(&lane.schema, row_of(r, k, id)),
            });
        }
        let answer = figure.channels.and_then(|c| c.answer.as_ref());
        let painted = answer.is_some_and(|a| !a.markers.paints.is_empty());
        laid.foot = figure.item.is_some() || note.measure.is_some() || painted;
        laid
    }

    /// `why` is what stands where its rows would.
    fn sized(&self, ui: &Ui, p: &Palette, width: f32, why: Option<(&str, bool)>) -> Sized {
        let painter = ui.painter();
        let room = width - 2.0 * SIDE;
        // Among the app's own words, in its own letters.
        let own = TextStyle::Body.resolve(ui.style());
        let small = FontId::new(p.labels.size + 1.0, own.family);
        let title = FontId::new(p.labels.size + 2.0, p.title.family.clone());
        let mut words = vec![
            (&*self.label, title, p.ink),
            (&*self.text, small.clone(), p.ink_2),
        ];
        if let Some((why, none)) = why.filter(|_| self.rows.is_empty()) {
            let ink = if none { p.attention_ink } else { p.ink_2 };
            words.push((why, small, ink));
        }
        let words: Vec<Arc<Galley>> = (words.into_iter())
            .filter(|(text, ..)| !text.is_empty())
            .map(|(text, font, ink)| painter.layout(text.to_owned(), font, ink, room))
            .collect();
        let wide = |text: &str, font: &FontId| {
            let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), p.ink);
            galley.size().x.ceil()
        };
        let name = |row: &Row| {
            let analog = row.tall == ANALOG;
            let values = if analog {
                DIGITS * wide("0", &p.figures)
            } else {
                0.0
            };
            wide(&row.name, &p.labels).max(values)
        };
        let names = self.rows.iter().map(name).fold(0.0, f32::max);
        let foot = ui.fonts_mut(|f| f.row_height(&p.figures).max(f.row_height(&p.labels)));
        let foot = if self.foot { foot + APART } else { 0.0 };
        let rows: f32 = self.rows.iter().map(|row| row.tall).sum();
        let apart = if self.rows.is_empty() { 0.0 } else { APART };
        Sized {
            size: vec2(width, (above(&words) + rows + apart + foot).ceil()),
            names: names.min(NAMES).min(width * 0.3) + SIDE + GAP,
            words,
            foot,
        }
    }
}

impl Sized {
    /// Where its rows are drawn, from `at`, their names left of that.
    fn rows(&self, at: Pos2, laid: &Laid) -> Vec<Rect> {
        let mut top = at.y + above(&self.words);
        let across = (at.x + self.names).round()..=at.x + self.size.x;
        let row = |row: &Row| {
            let rows = top..=top + row.tall;
            top += row.tall;
            Rect::from_x_y_ranges(across.clone(), rows)
        };
        laid.rows.iter().map(row).collect()
    }
}

impl Article {
    /// The stretch around the note or the decoded item that `citation` names, as wide as `ui` has room:
    /// its words, the channels it is on, an item in the row of its decoder, and what it measures. It
    /// keeps the height that it is first shown with. It stays where it is in the recording; a press goes
    /// there in the view, as one on a link does.
    pub fn figure(&mut self, ui: &mut Ui, citation: impl AsRef<str>) -> Linked {
        let citation = citation.as_ref();
        let p = self.face(ui);
        let width = ui.available_width();
        // Not by its place among the widgets, for those above it may come and go.
        let mut id = ui.scope_id().with(("tickwave figure", citation));
        while self.figures.drawn(id, ui.ctx().cumulative_pass_nr()) {
            id = id.with("another");
        }
        let of = (id, citation);
        let sized = self.figured(ui, of, width, &p);
        let size = sized.as_ref().map_or(vec2(width, 0.0), |sized| sized.size);
        let (at, _) = ui.allocate_exact_size(size, Sense::hover());
        let sense = if sized.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui
            .interact(at, of.0, sense)
            .on_hover_cursor(CursorIcon::PointingHand);
        if sized.is_some() {
            self.tells(ui, of, &response);
        }
        if let Some(sized) = sized.filter(|_| ui.is_rect_visible(at)) {
            self.draw_figure(ui, of, at.min, (&sized, &p));
            ring(ui, &p, &response);
        }
        let went = response.clicked();
        self.goes(response, went, citation)
    }

    /// Has a screen reader say the words of the figure at place `id`, and what it measures.
    fn tells(&mut self, ui: &Ui, (id, citation): (Id, &str), response: &Response) {
        let Some(kept) = self.figures.kept.get(&id) else {
            return;
        };
        let Laid { label, text, .. } = &kept.laid;
        response.widget_info(|| WidgetInfo::labeled(Role::Link, ui.is_enabled(), label));
        let decode = self.decoded.as_ref().map(|(decode, _)| decode);
        let of = (&self.viewer, decode);
        let says = self.reads.cite(ui.ctx(), of, citation, kept.columns);
        ui.ctx().accesskit_node_builder(id, |node| {
            let read = match &says {
                Says::Is(figure) => figure.channels.and_then(|c| c.measure.as_ref()),
                _ => None,
            };
            let read = read.map(|(on, reading)| said(on, reading));
            let words = [Some(&**text), read.as_deref()].into_iter().flatten();
            let words = words.filter(|words| !words.is_empty());
            node.set_description(words.collect::<Vec<_>>().join(" "));
        });
    }

    /// How the figure at place `id` in the app's page, of what `citation` names, lies `width` wide. None
    /// until it is known what it shows, which another frame then has.
    pub(super) fn figured(
        &mut self,
        ui: &Ui,
        (id, citation): (Id, &str),
        width: f32,
        p: &Palette,
    ) -> Option<Sized> {
        let (pass, now) = (ui.ctx().cumulative_pass_nr(), ui.input(|i| i.time));
        self.figures.begin(pass);
        let kept = self.figures.kept.entry(id).or_insert_with(|| Kept {
            from: now,
            laid: Laid::default(),
            stands: false,
            columns: None,
            drawn: None,
            pass,
        });
        kept.pass = pass;
        let decode = self.decoded.as_ref().map(|(decode, _)| decode);
        let of = (&self.viewer, decode);
        let says = self.reads.cite(ui.ctx(), of, citation, kept.columns);
        let whole = |f: &Figure<'_>| {
            let read = f.channels.is_some_and(|c| Some(c.columns) == kept.columns);
            read && (f.item.is_none() || f.row.is_some())
        };
        let (figure, why, ready) = match &says {
            Says::Waits(figure, why) => (figure.as_ref(), Some((*why, false)), false),
            Says::No(figure, why) => (figure.as_ref(), Some((*why, true)), true),
            Says::Is(figure) => (Some(figure), None, whole(figure)),
        };
        let none = matches!(says, Says::No(..));
        if let Some(figure) = figure
            && !kept.stands
        {
            kept.laid = Laid::of(&self.viewer, decode, figure, none);
        }
        let known = figure.is_some() || why.is_some_and(|(why, _)| !why.is_empty());
        let left = WAIT - (now - kept.from);
        kept.stands |= ready || (known && left <= 0.0);
        let sized = kept.laid.sized(ui, p, width, why.filter(|_| known));
        if !none && !kept.laid.rows.is_empty() {
            let wide = (width - sized.names) * ui.ctx().pixels_per_point();
            let columns = Some(wide.round().max(1.0) as u32);
            if kept.columns != columns {
                kept.columns = columns;
                self.reads.cite(ui.ctx(), of, citation, columns);
            }
        }
        if !kept.stands {
            (ui.ctx()).request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.0)));
            return None;
        }
        Some(sized)
    }

    /// Draws it with its top left at `at`, as `figured` has it in this frame.
    pub(super) fn draw_figure(
        &mut self,
        ui: &Ui,
        (id, citation): (Id, &str),
        at: Pos2,
        (sized, p): (&Sized, &Arc<Palette>),
    ) {
        let Some(kept) = self.figures.kept.get_mut(&id) else {
            return;
        };
        let decode = self.decoded.as_ref().map(|(decode, _)| decode);
        let of = (&self.viewer, decode);
        let says = self.reads.cite(ui.ctx(), of, citation, kept.columns);
        let painter = ui.painter();
        let mut y = at.y;
        for galley in &sized.words {
            painter.galley(pos2(at.x + SIDE, y), Arc::clone(galley), p.ink);
            y += galley.size().y + APART;
        }
        let rows = sized.rows(at, &kept.laid);
        let (figure, why) = match &says {
            Says::Is(figure) => (Some(figure), None),
            Says::Waits(_, why) => (None, Some((*why, p.ink_2))),
            Says::No(_, why) => (None, Some((*why, p.attention_ink))),
        };
        let facts = self.viewer.facts();
        if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
            painter.rect_filled(first.union(*last), 0.0, p.surface);
            for (row, rect) in kept.laid.rows.iter().zip(&rows) {
                let channels = figure.and_then(|f| f.channels);
                let scale = row.channel.and_then(|c| scale_of(&facts, channels?, c));
                name(ui, p, (row, &facts), (at.x + SIDE, *rect), scale);
            }
            if let Some(figure) = figure {
                let scene = Scene {
                    facts: &facts,
                    decode,
                    figure,
                    p,
                };
                scene.show(ui, (&kept.laid, &rows), &mut kept.drawn);
            }
            let failed = figure
                .and_then(|f| f.row?.err())
                .map(|why| (why, p.attention_ink));
            if let Some((why, ink)) = why.or(failed) {
                over(ui, p, *last, why, ink);
            }
        }
        if sized.foot > 0.0 {
            let y = at.y + sized.size.y - sized.foot / 2.0;
            let line = Rect::from_x_y_ranges(at.x + SIDE..=at.x + sized.size.x - SIDE, y..=y);
            let read = figure.and_then(|f| f.channels?.measure.as_ref());
            let drivers = kept.drawn.as_ref().filter(|_| figure.is_some());
            let drivers = drivers.map_or(&[][..], |drawn| &drawn.drivers);
            foot(ui, p, line, read, drivers);
        }
    }
}

impl Figures {
    /// Whether pass `pass` has the one at place `id` already.
    fn drawn(&self, id: Id, pass: u64) -> bool {
        self.kept.get(&id).is_some_and(|kept| kept.pass == pass)
    }

    /// The first of a pass lets go of those that the pass before did without.
    fn begin(&mut self, pass: u64) {
        if self.pass != pass {
            let last = std::mem::replace(&mut self.pass, pass);
            self.kept.retain(|_, kept| kept.pass >= last);
        }
    }
}

impl Scene<'_> {
    /// Draws what is in the rows `rects` of `laid`: what the last frame drew there, moved, where nothing in
    /// it changed.
    fn show(&self, ui: &Ui, (laid, rects): (&Laid, &[Rect]), kept: &mut Option<Drawn>) {
        let (Some(first), Some(last)) = (rects.first(), rects.last()) else {
            return;
        };
        let ground = first.union(*last);
        let per_point = ui.ctx().pixels_per_point();
        let at = (ground.min * per_point).round() / per_point;
        let look = Look {
            size: ground.size(),
            per_point,
            palette: Arc::clone(self.p),
            stamp: self.figure.stamp,
        };
        // Counts go on coming in, which nothing here says.
        let counts = matches!(self.figure.row, Some(Ok(row)) if row.held.is_none());
        let drawn = match kept.take().filter(|drawn| drawn.look == look && !counts) {
            Some(mut drawn) => {
                let by = at - drawn.at;
                if by != Vec2::ZERO {
                    for (clip, shape) in &mut drawn.shapes {
                        *clip = clip.translate(by);
                        shape.translate(by);
                    }
                    drawn.at = at;
                }
                drawn
            }
            None => {
                let by = at - ground.min;
                let rects: Vec<Rect> = rects.iter().map(|rect| rect.translate(by)).collect();
                self.draw(ui, laid, &rects, (look, at))
            }
        };
        let clip = ui.clip_rect();
        for (at, shape) in &drawn.shapes {
            let painter = ui.painter().with_clip_rect(at.intersect(clip));
            painter.add(shape.clone());
        }
        *kept = Some(drawn);
    }

    fn draw(&self, ui: &Ui, laid: &Laid, rects: &[Rect], (look, at): (Look, Pos2)) -> Drawn {
        let (p, figure) = (self.p, self.figure);
        let decode = self.decode.filter(|_| figure.item.is_some());
        let g = decode.map(Decode::lock);
        let r = g.as_ref().and_then(|g| match &g.phase {
            Phase::Running(r) => Some(&**r),
            _ => None,
        });
        let mut drawn = Drawn {
            look,
            at,
            shapes: Vec::new(),
            drivers: Vec::new(),
        };
        let Some(channels) = figure.channels else {
            return drawn;
        };
        let stretch = Stretch {
            at: &channels.stretch,
            timebase: self.facts.timebase,
            p,
        };
        let roles = roles(self.facts, r);
        let ink = p.trace_colour(self.facts.stored.as_ref());
        let plain = Pen::plain(ink, p.line_weight);
        let trace = (ink, ui.ctx().pixels_per_point());
        let pen = |name: &str| role_pen_of(&roles, name, p, trace);
        let mut driven: Vec<String> = Vec::new();
        for (row, rect) in laid.rows.iter().zip(rects) {
            let Some(c) = row.channel else {
                let row = r.map(|r| self.decoded(ui, &stretch, r, *rect));
                drawn
                    .shapes
                    .extend(row.into_iter().flatten().map(|s| (*rect, s)));
                continue;
            };
            let (Some(n), Some(answer)) = (
                channels.channels.iter().position(|on| *on == c),
                &channels.answer,
            ) else {
                continue;
            };
            if row.tall == ANALOG {
                let lane = rect.shrink2(vec2(0.0, SPARE));
                let scale = scale_of(self.facts, channels, c).map(|s| (s.lo, s.hi));
                let of = (scale, self.facts.timebase);
                let trace = small_trace(ui, lane, (answer, n), of, (&plain, p));
                drawn.shapes.extend(trace.into_iter().map(|s| (*rect, s)));
                continue;
            }
            // Its two levels as far from the middle.
            let (high, low) = lane_levels(*rect);
            let lane = rect.translate(vec2(0.0, rect.center().y - (high + low) / 2.0));
            let drives = self.drives(r, c, answer);
            driven.extend(drives.iter().map(|(_, role)| (*role).to_owned()));
            let cut = stretch.cut(ui, lane, (&plain, pen), drives.into_iter());
            let trace = driven_trace(ui, lane, (answer, n), self.facts.timebase, &cut);
            drawn.shapes.extend(trace);
        }
        let named = roles.iter().filter(|role| driven.contains(&role.name));
        drawn.drivers = named
            .filter_map(|role| Some((role.label.clone(), pen(&role.name)?)))
            .collect();
        // A key of those that all draw alike would tell nothing.
        let alike = drawn.drivers.windows(2).all(|two| two[0].1 == two[1].1);
        if drawn.drivers.len() > 1 && alike {
            drawn.drivers.clear();
        }
        drawn
    }

    /// Who drives the wire `c` when: by its decoder, and over that by the sidecar's notes in `answer`.
    fn drives<'s>(
        &'s self,
        r: Option<&'s Running>,
        c: usize,
        answer: &'s escapement_tickwave_view::Answer,
    ) -> Vec<(&'s std::ops::Range<i64>, &'s str)> {
        let paints = match (r, self.figure.row) {
            (Some(r), Some(Ok(row))) => Some((r, &row.paints)),
            _ => None,
        };
        let paints = paints.into_iter().flat_map(|(r, paints)| {
            let on = paints.iter().filter(move |(on, ..)| *on == c);
            on.filter_map(|(_, by, paint)| Some(drove(&r.lanes.get(*by)?.schema, paint)))
        });
        let noted = noted(answer, &self.facts.channels[c].name);
        paints.flatten().chain(noted).collect()
    }

    /// The row of its item's decoder.
    fn decoded(&self, ui: &Ui, stretch: &Stretch<'_>, r: &Running, rect: Rect) -> Vec<Shape> {
        let (Some((k, id)), Some(Ok(row))) = (self.figure.item, self.figure.row) else {
            return Vec::new();
        };
        let Some(lane) = r.lanes.get(k) else {
            return Vec::new();
        };
        let of = match (&row.held, r.aside(k, stretch.at)) {
            (Some(held), _) => Of::Held(held),
            (None, Ok(Some(src))) => Of::Decoded(r, k, src),
            (None, _) => return Vec::new(),
        };
        let places = row_in(&lane.schema, row_of(r, k, id), rect);
        let decoder = (&*lane.name, &lane.schema, &lane.labels);
        stretch.row(ui, (rect, &places), decoder, &of, Some(id))
    }
}

/// How tall `words` are, one under another over the rows.
fn above(words: &[Arc<Galley>]) -> f32 {
    words.iter().map(|galley| galley.size().y + APART).sum()
}

/// The scale of the analog channel `c`: the whole recording's.
fn scale_of(facts: &Facts, channels: &FigureChannels, c: usize) -> Option<Rounded> {
    let (_, whole) = channels.wholes.iter().find(|(on, _)| *on == c)?;
    rounded((*whole)?, step(&facts.channels[c]))
}

/// The name of `row` from `left` to its `rect`, with the ends of its `scale`, where they fit.
fn name(
    ui: &Ui,
    p: &Palette,
    (row, facts): (&Row, &Facts),
    (left, rect): (f32, Rect),
    scale: Option<Rounded>,
) {
    let painter = ui.painter();
    let right = rect.left() - GAP;
    let (galley, was_cut) = cut_name(painter, &row.name, &p.labels, p.ink_2, right - left);
    let at = Align2::LEFT_CENTER.anchor_size(pos2(left, rect.center().y), galley.size());
    painter.galley(at.min, galley, p.ink_2);
    let Some(c) = row.channel else {
        return;
    };
    let whole = &facts.channels[c].name;
    if was_cut || row.name != *whole {
        whole_name(
            ui,
            at,
            ("tickwave figure name", rect.top().to_bits(), c),
            whole,
        );
    }
    let Some(scale) = scale else {
        return;
    };
    let ends = [(scale.hi, rect.top(), 0.0), (scale.lo, rect.bottom(), 1.0)];
    for (value, y, up) in ends {
        let says = valued(&facts.channels[c], value).unwrap_or_default();
        let galley = painter.layout_no_wrap(says, p.figures.clone(), p.ink_2);
        if galley.size().x <= right - left {
            let at = pos2(right - galley.size().x, y - up * galley.size().y);
            painter.galley(at, galley, p.ink_2);
        }
    }
}

/// `why` nothing is in the row `rect`, over it.
fn over(ui: &Ui, p: &Palette, rect: Rect, why: &str, ink: Color32) {
    let painter = ui.painter();
    let (galley, _) = cut(painter, why, &p.labels, ink, rect.width() - 4.0 * SIDE);
    let at = Align2::CENTER_CENTER.anchor_size(rect.center(), galley.size());
    painter.rect_filled(at.expand2(vec2(6.0, 2.0)), 3.0, p.surface);
    painter.galley(at.min, galley, ink);
}

/// What it `read` on the left of `line`, and on its right who `drivers` are, as many as have room.
fn foot(
    ui: &Ui,
    p: &Palette,
    line: Rect,
    read: Option<&(String, escapement_tickwave_view::readouts::Reading)>,
    drivers: &[(String, Pen)],
) {
    let painter = ui.painter();
    let mut from = line.left();
    if let Some((channel, reading)) = read {
        let quiet = TextFormat::simple(p.labels.clone(), p.ink_2);
        let mut job = LayoutJob::default();
        job.append(channel, 0.0, quiet.clone());
        let value = TextFormat::simple(p.figures.clone(), p.ink);
        job.append(&format!(" {}", reading.value), 0.0, value);
        job.append(&format!(" {}", reading.note), 0.0, quiet);
        job.wrap = egui::text::TextWrapping::truncate_at_width(line.width());
        let galley = painter.layout_job(job);
        painter.galley(
            pos2(from, line.top() - galley.size().y / 2.0),
            Arc::clone(&galley),
            p.ink,
        );
        from += galley.size().x + NEXT;
    }
    let layout = |label: &String| painter.layout_no_wrap(label.clone(), p.labels.clone(), p.ink_2);
    let named: Vec<(Arc<Galley>, &Pen)> = drivers.iter().map(|(l, pen)| (layout(l), pen)).collect();
    let wide = |galley: &Galley| SWATCH + BESIDE + galley.size().x;
    let all: f32 = named.iter().map(|(galley, _)| wide(galley) + NEXT).sum();
    let mut x = (line.right() - (all - NEXT)).max(from);
    for (galley, pen) in named {
        if x + wide(&galley) > line.right() + 0.5 {
            break;
        }
        swatch(painter, pos2(x, line.top()), SWATCH, pen);
        let at = pos2(x + SWATCH + BESIDE, line.top() - galley.size().y / 2.0);
        x += wide(&galley) + NEXT;
        painter.galley(at, galley, p.ink_2);
    }
}
