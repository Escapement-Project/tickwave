//! What else happened while an item lasted, drawn: one stretch of time for all its rows, the
//! item's part shaded. First the wires its decoder reads, the painted one first, then the analog
//! channels on their rows' scale, then what each other decoder found. It is drawn once, and again
//! only as something in it changes.

use std::ops::Range;

use egui::{
    Align2, Color32, FontId, Pos2, Rangef, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind,
    Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::grouped;
use escapement_tickwave_present::Reach;
use escapement_tickwave_present::moment::wire_did;
use escapement_tickwave_view::roles::{Driven, stretches_by_place};
use escapement_tickwave_view::{Answer, ChannelKind};

use super::{Did, Inks, link};
use crate::cells::cut;
use crate::decode::about::{Beside, Moment, Wire};
use crate::decode::{Analysis, lead_in};
use crate::draw::{Pen, driven_trace, small_trace, swatch};
use crate::graph::Shown;
use crate::palette::Palette;
use crate::shelf::act::Act;
use crate::shelf::rows::Key as RowKey;
use crate::shelf::trace::step;
use crate::shelf::{Scene, icons};
use crate::track::Track;
use crate::viewer::{AroundAsk, AroundRead, ChannelDid, Pending, Viewer, valued};

/// How tall a row is, by the room there is, and how few of them it has at least.
const LEAST: f32 = 24.0;
const MOST: f32 = 42.0;
const FEWEST: usize = 2;
/// The room of what stands over them, and of what is under them where not all show.
const HEAD: f32 = 20.0;
const MORE: f32 = 24.0;
/// The room of the rows' names at most, of their words, and what parts them from what is drawn.
const NAMES: f32 = 110.0;
const WORDS: f32 = 256.0;
const FEW_WORDS: f32 = 170.0;
const GAP: f32 = 10.0;
/// The room over and under a trace in its row.
const SPARE: f32 = 3.0;
/// An analog channel that changes by less than this share of its row's scale says one figure.
const STEADY: f64 = 1.0 / 32.0;

/// The recording and the moves channels were read with (`Viewer::read_as`).
type Of = (u64, u64, Vec<(usize, i64)>);

/// How a card's moment was last drawn.
#[derive(Default)]
pub(in crate::shelf) struct View {
    /// All its rows show.
    whole: bool,
    /// What the channels did, and what was asked for it.
    read: Option<(Of, AroundAsk, AroundRead)>,
    pending: Option<(Of, AroundAsk, Pending<AroundRead>)>,
    /// How many times they were read.
    reads: u64,
    /// What the last frame drew needs of them.
    wants: Option<AroundAsk>,
    drawn: Option<(Look, Vec<(Rect, Shape)>)>,
}

/// What its traces are drawn as.
#[derive(Clone, PartialEq)]
struct Look {
    rows: Vec<Rect>,
    per_point: f32,
    palette: Palette,
    scales: Vec<(usize, (f64, f64))>,
    /// What was read of the decoders, and how often of the channels.
    stamps: (u64, u64),
}

impl View {
    /// Takes in what `viewer` read, and asks it for what the frame drew without.
    /// Whether it still waits.
    pub fn ask(&mut self, ctx: &egui::Context, viewer: &Viewer) -> bool {
        let Some(ask) = self.wants.take() else {
            self.pending = None;
            return false;
        };
        let of = viewer.read_as();
        if let Some(read) = (self.pending.as_ref()).and_then(|(.., read)| read.poll())
            && let Some((of, ask, _)) = self.pending.take()
            && let Some(read) = read
        {
            self.read = Some((of, ask, read));
            self.reads += 1;
            // Drawn in this frame yet, for which it came too late.
            ctx.request_discard("what the channels did was read");
        }
        let same = |(was, asked): (&Of, &AroundAsk)| *was == of && *asked == ask;
        let has = self.read.as_ref().is_some_and(|(o, a, _)| same((o, a)));
        let waits = self.pending.as_ref().is_some_and(|(o, a, _)| same((o, a)));
        if !has && !waits {
            let read = viewer.aside(ask.clone());
            self.pending = Some((of, ask, read));
        }
        !has
    }

    /// The reader has asked for all its rows.
    pub fn whole(&self) -> bool {
        self.whole
    }

    /// Lets go of what was read, and of what is asked for.
    pub fn let_go(&mut self) {
        *self = Self {
            whole: self.whole,
            ..Self::default()
        };
    }

    /// What channel `n` of those asked for did, where that was read for `m`.
    fn did(&self, m: &Moment, n: usize) -> Option<ChannelDid> {
        let (_, ask, read) = self.read.as_ref()?;
        let same = ask.item == m.item && ask.stretch == m.stretch;
        *read.did.get(n).filter(|_| same)?
    }
}

/// A row of it: a channel by its place among those read, or what a decoder found.
#[derive(Clone, Copy)]
enum Row<'s> {
    Wire(usize, &'s Wire),
    Analog(usize, usize),
    Beside(&'s Beside),
}

/// What a row says after its trace.
struct Says {
    wrong: bool,
    /// What it did or found isn't known, or is nothing.
    quiet: bool,
    text: String,
    /// When it was, in the quieter ink.
    when: String,
}

/// The moment `m` of an item.
pub(super) struct Drawing<'s> {
    pub inks: &'s Inks<'s>,
    pub scene: &'s Scene<'s>,
    pub shown: &'s Shown,
    pub m: &'s Moment,
    /// Zooms to the item.
    pub zoom: &'s dyn Fn() -> Act,
}

impl Drawing<'_> {
    /// Its rows, and the channels among them. Around what went wrong the stretch is too long to
    /// read the item's own wires in: they come after all that may say why.
    fn rows(&self) -> (Vec<Row<'_>>, Vec<usize>) {
        let channels = &self.scene.facts.channels;
        let here = |c: usize| channels.get(c).filter(|c| c.unavailable.is_none());
        let mut read = Vec::new();
        let mut rows = Vec::new();
        for wire in self.m.wires.iter().filter(|w| here(w.channel).is_some()) {
            rows.push(Row::Wire(read.len(), wire));
            read.push(wire.channel);
        }
        for &(c, _) in &self.shown.traces {
            let analog = here(c).is_some_and(|c| !matches!(c.kind, ChannelKind::Digital));
            if analog && !read.contains(&c) {
                rows.push(Row::Analog(read.len(), c));
                read.push(c);
            }
        }
        rows.extend(self.m.beside.iter().map(Row::Beside));
        rows.sort_by_key(|row| match row {
            Row::Wire(..) if self.m.wrong => 4,
            Row::Wire(..) => 0,
            Row::Analog(..) => 1,
            Row::Beside(b) if b.found.item.is_some() => 2,
            Row::Beside(b) if b.counted => 3,
            Row::Beside(_) => 5,
        });
        (rows, read)
    }

    /// Draws it from `at`, `width` wide and at most `room` tall, and at least the fewest rows. How
    /// tall it is, and would be with all of them.
    pub fn show(
        &self,
        ui: &mut Ui,
        (at, width, room): (Pos2, f32, f32),
        view: &mut View,
        did: &mut Did,
    ) -> (f32, f32) {
        let (rows, channels) = self.rows();
        if rows.is_empty() {
            return (0.0, 0.0);
        }
        let whole = HEAD + rows.len() as f32 * LEAST;
        let fits = |room: f32| ((room / LEAST).floor().max(0.0) as usize).max(FEWEST);
        let all = whole <= room || rows.len() <= FEWEST;
        let shows = if all || view.whole {
            rows.len()
        } else {
            fits(room - HEAD - MORE).min(rows.len())
        };
        let foot = if all { 0.0 } else { MORE };
        let tall = ((room - HEAD - foot) / shows as f32)
            .floor()
            .clamp(LEAST, MOST);
        let names: Vec<&str> = rows.iter().map(|r| self.name(r)).collect();
        let wide = |name: &&str| self.wide(ui, name, &self.inks.name);
        let left = names.iter().map(wide).fold(0.0, f32::max).min(NAMES) + GAP;
        let words = if width < 560.0 { FEW_WORDS } else { WORDS };
        let words = words.min(width * 0.4);
        let x = (at.x + left).round()..=(at.x + width - words - GAP).round();
        let row = |k: usize| {
            let top = at.y + HEAD + k as f32 * tall;
            Rect::from_x_y_ranges(x.clone(), top..=top + tall)
        };
        let drawn: Vec<Rect> = (0..shows).map(row).collect();
        self.head(ui, at, &drawn, &rows);
        self.traces(ui, (&rows[..shows], &drawn), &channels, view);
        for (k, rect) in drawn.iter().enumerate() {
            let line = Rect::from_x_y_ranges(at.x..=at.x + width, rect.y_range());
            self.row(ui, (&rows[k], names[k]), (line, *rect), (view, words), did);
        }
        let bottom = drawn[shows - 1].bottom();
        if !all {
            let left = rows.len() - shows;
            let says = match left {
                0 => "Fewer".to_owned(),
                left => format!("{} more", grouped(left as u64)),
            };
            let size = vec2(self.wide(ui, &says, &self.inks.name) + 8.0, MORE);
            let rect = Rect::from_min_size(pos2(at.x, bottom), size);
            let r = ui.interact(rect, ui.unique_id().with("more rows"), Sense::click());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, says.clone()));
            link(
                ui.painter(),
                rect.center(),
                &says,
                (&self.inks.name, self.inks.p.ink_2),
            );
            self.inks.focused(ui, &r);
            if r.clicked() {
                view.whole = !view.whole;
                ui.ctx()
                    .request_discard("the rows of a moment came or went");
            }
        }
        (bottom + foot - at.y, whole)
    }

    fn wide(&self, ui: &Ui, text: &str, font: &FontId) -> f32 {
        let galley =
            ui.painter()
                .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER);
        galley.size().x.ceil()
    }

    fn name(&self, row: &Row<'_>) -> &str {
        match row {
            Row::Wire(_, wire) => self.scene.channel(wire.channel),
            Row::Analog(_, c) => self.scene.channel(*c),
            Row::Beside(b) => self.scene.analyses[b.found.analysis].name,
        }
    }

    /// What it is, who drives the painted wire in it, and how long the stretch is, at its end.
    fn head(&self, ui: &Ui, at: Pos2, rows: &[Rect], all: &[Row<'_>]) {
        let (p, inks) = (self.inks.p, self.inks);
        let painter = ui.painter();
        let y = at.y + HEAD / 2.0 - 1.0;
        let long = pos2(rows[0].right(), y);
        let end = Align2::RIGHT_CENTER;
        let long = painter.text(long, end, &self.m.says, inks.small.clone(), p.ink_2);
        let room = long.left() - GAP - at.x;
        let (title, _) = cut(painter, "At the same moment", &inks.name, p.ink_2, room);
        let mut x = at.x + title.size().x + 16.0;
        painter.galley(pos2(at.x, y - title.size().y / 2.0), title, p.ink_2);
        for wire in all.iter().filter_map(|r| match r {
            Row::Wire(_, wire) => Some(wire),
            _ => None,
        }) {
            for (label, pen) in self.drivers(wire) {
                let wide = self.wide(ui, label, &inks.name);
                if x + 23.0 + wide > long.left() - GAP {
                    break;
                }
                swatch(painter, pos2(x, y), 18.0, &pen);
                let label_at = pos2(x + 23.0, y);
                painter.text(
                    label_at,
                    Align2::LEFT_CENTER,
                    label,
                    inks.name.clone(),
                    p.ink_2,
                );
                x += 23.0 + wide + 12.0;
            }
        }
    }

    /// Who drives `wire` over the stretch, each once, with their pen: none where all draw alike.
    fn drivers(&self, wire: &Wire) -> Vec<(&str, Pen)> {
        let Some((k, paint)) = &wire.paint else {
            return Vec::new();
        };
        let roles = &self.scene.analyses[*k].schema.roles;
        let mut seen: Vec<u16> = paint.iter().map(|d| d.role).collect();
        seen.sort_unstable();
        seen.dedup();
        let mut drivers: Vec<(&str, Pen)> = (seen.into_iter())
            .filter_map(|role| {
                let name = &**roles.get(usize::from(role))?;
                Some((name, self.inks.pen(name)?))
            })
            .collect();
        if drivers.iter().all(|(_, pen)| *pen == drivers[0].1) {
            drivers.clear();
        }
        drivers
    }

    /// The traces of `rows`, each in its rect, over the item's part of the stretch: those of the
    /// last frame, where nothing in them changed.
    fn traces(
        &self,
        ui: &Ui,
        (rows, rects): (&[Row<'_>], &[Rect]),
        channels: &[usize],
        view: &mut View,
    ) {
        let p = self.inks.p;
        let ground = rects[0].union(rects[rects.len() - 1]);
        let ppp = ui.ctx().pixels_per_point();
        // One to a pixel: more of them would lie over one another, and darken an even clock there.
        let columns = (ground.width() * ppp).round().max(1.0) as u32;
        view.wants = (!channels.is_empty()).then(|| AroundAsk {
            stretch: self.m.stretch.clone(),
            columns,
            item: self.m.item.clone(),
            channels: channels.to_vec(),
        });
        let look = Look {
            rows: rects.to_vec(),
            per_point: ppp,
            palette: p.clone(),
            scales: self.shown.traces.clone(),
            stamps: (self.m.stamp, view.reads),
        };
        let painter = ui.painter();
        painter.rect_filled(ground, 0.0, p.surface);
        let across = across(&self.m.stretch, &self.m.item, ground.x_range());
        painter.rect_filled(Rect::from_x_y_ranges(across, ground.y_range()), 0.0, p.wash);
        if view.drawn.as_ref().is_none_or(|(was, _)| *was != look) {
            let mut shapes = Vec::new();
            for (row, rect) in rows.iter().zip(rects) {
                self.trace(ui, row, *rect, view, &mut shapes);
            }
            view.drawn = Some((look, shapes));
        }
        let clip = ui.clip_rect();
        for (at, shape) in view.drawn.iter().flat_map(|(_, shapes)| shapes) {
            let painter = painter.with_clip_rect(at.intersect(clip));
            painter.add(shape.clone());
        }
        for rect in &rects[1..] {
            let hair = Stroke::new(1.0, p.hair.gamma_multiply(0.6));
            painter.hline(rect.x_range(), rect.top() + 0.5, hair);
        }
        let edge = Stroke::new(1.0, p.hair);
        painter.rect_stroke(ground, 0.0, edge, StrokeKind::Inside);
    }

    fn trace(
        &self,
        ui: &Ui,
        row: &Row<'_>,
        rect: Rect,
        view: &View,
        shapes: &mut Vec<(Rect, Shape)>,
    ) {
        let read = view
            .read
            .as_ref()
            .filter(|(_, ask, _)| ask.stretch == self.m.stretch && ask.item == self.m.item);
        let answer = read.and_then(|(.., read)| read.answer.as_ref());
        let timebase = self.scene.timebase;
        let lane = rect.shrink2(vec2(0.0, SPARE));
        match row {
            Row::Wire(n, wire) => {
                let Some(answer) = answer else { return };
                let cut = self.cut(ui, (wire, answer), lane);
                shapes.extend(driven_trace(ui, lane, (answer, *n), timebase, &cut));
            }
            Row::Analog(n, c) => {
                let Some(answer) = answer else { return };
                let own = (self.shown.traces.iter()).find(|(of, _)| of == c);
                let scale = own.map(|(_, scale)| *scale);
                let trace = small_trace(ui, lane, (answer, *n), (scale, timebase), self.inks.p);
                shapes.extend(trace.into_iter().map(|s| (rect, s)));
            }
            Row::Beside(b) => {
                let found = self.found(ui, b, rect);
                shapes.extend(found.into_iter().map(|s| (rect, s)));
            }
        }
    }

    /// `rect` cut where who drives `wire` changes, each stretch in their pen: by its decoder, and over
    /// that by the sidecar's notes in `answer`.
    fn cut(&self, ui: &Ui, (wire, answer): (&Wire, &Answer), rect: Rect) -> Vec<(Rect, Pen)> {
        let plain = self.inks.plain();
        let own = self.scene.facts.channels.get(wire.channel);
        let on = |c: &String| own.is_some_and(|own| own.name == *c);
        let noted = (answer.markers.paints.iter())
            .filter(|p| p.channels.is_empty() || p.channels.iter().any(on))
            .map(|p| (&p.span, &*p.role));
        let decoded = wire.paint.iter().flat_map(|(k, paint)| {
            let roles = &self.scene.analyses[*k].schema.roles;
            let role = |d: &Driven| roles.get(usize::from(d.role)).map(|role| &**role);
            paint.iter().filter_map(move |d| Some((&d.span, role(d)?)))
        });
        let mut pens: Vec<(&str, Pen)> = Vec::new();
        let ppp = ui.ctx().pixels_per_point();
        let w = &self.m.stretch;
        let per = f64::from(rect.width() * ppp) / (w.end - w.start).max(1) as f64;
        let column = |t: i64| ((t.saturating_sub(w.start)) as f64 * per).round() as i64;
        let mut spans: Vec<(i64, i64, usize)> = Vec::new();
        for (span, role) in decoded.chain(noted) {
            let at = pens.iter().position(|(name, _)| *name == role).or_else(|| {
                pens.push((role, self.inks.pen(role)?));
                Some(pens.len() - 1)
            });
            spans.extend(at.map(|at| (column(span.start), column(span.end), at)));
        }
        let all = (rect.width() * ppp).round() as i64;
        let mut cut: Vec<(Rect, Pen)> = Vec::new();
        for s in stretches_by_place(&spans, 0, all) {
            let pen = s.role.map_or(&plain, |r| &pens[r].1).clone();
            let x = |px: i64| rect.left() + px as f32 / ppp;
            match cut.last_mut() {
                // Neighbours in one pen are one, so no edge shows where nothing changes.
                Some((last, was)) if *was == pen => last.max.x = x(s.px1),
                _ => cut.push((
                    Rect::from_x_y_ranges(x(s.px0)..=x(s.px1), rect.y_range()),
                    pen,
                )),
            }
        }
        if cut.is_empty() {
            cut.push((rect, plain));
        }
        cut
    }

    /// The first row of what a decoder found over the stretch, as its own row on the plot draws
    /// it.
    fn found(&self, ui: &Ui, b: &Beside, rect: Rect) -> Vec<Shape> {
        let an = &self.scene.analyses[b.found.analysis];
        let stretch = &self.m.stretch;
        let shown = Shown::new(stretch.clone(), rect.left()..rect.right());
        // Nothing of it answers to the pointer: its row does.
        let nowhere = ui.unique_id().with("no part of a moment");
        let nowhere = ui.interact(Rect::NOTHING, nowhere, Sense::hover());
        let overlap = b.held.as_ref().is_none_or(|h| h.overlap);
        let places = lead_in(an.schema, rect, overlap);
        let draw = |track: Track<'_>| {
            let track = track.timebase(self.scene.timebase);
            track.draw(ui, rect, &places, &nowhere).0
        };
        let p = self.inks.p;
        let of = |items, density, map| {
            Track::new(
                &shown, an.name, an.schema, items, density, an.labels, p, map,
            )
        };
        if let Some(held) = &b.held {
            // Where all of them are summaries, no width is crowded by less.
            let summaries = Some((&held.items, Reach::of(held.items.values())));
            let track = of(&held.items, &held.density, held.map);
            let track = track.settled(held.settled).lost(&held.lost);
            let track = track.summaries(summaries).said(&held.lines);
            return draw(track.wrong(Some(&held.wrong)).errs(&|i| held.is_error(i)));
        }
        let Some(r) = self.scene.r else {
            return Vec::new();
        };
        // Counts over all of the window say nothing of so short a stretch.
        if b.counted {
            return Vec::new();
        }
        let k = b.found.analysis;
        let src = r.source(k, stretch);
        let summaries = r.summaries_drawn(k).map(|(s, reach)| (s.items(), reach));
        draw(
            of(src.items, src.density, an.map)
                .settled(src.settled)
                .lost(src.lost)
                .provisional(src.provisional)
                .summaries(summaries)
                .to_counts(src.to_counts),
        )
    }

    /// What `row` says after its trace, the first of its texts that fits in `width`.
    fn says(&self, ui: &Ui, row: &Row<'_>, (view, width): (&View, f32)) -> Says {
        let plain = |text: String| Says {
            wrong: false,
            quiet: matches!(row, Row::Beside(_)),
            text,
            when: String::new(),
        };
        match row {
            Row::Wire(n, wire) => plain(match view.did(self.m, *n) {
                Some(ChannelDid::Wire(level, edges)) => {
                    let names: Option<Vec<&str>> = (wire.drivers.as_ref())
                        .map(|names| names.iter().map(String::as_str).collect());
                    wire_did(level, edges, wire.clock, names.as_deref())
                }
                _ => String::new(),
            }),
            Row::Analog(n, c) => plain(self.measured(*c, view.did(self.m, *n))),
            Row::Beside(b) => {
                let found = &b.found;
                if b.counted {
                    return plain("zoom in to read it".to_owned());
                }
                if found.item.is_none() {
                    return plain("nothing".to_owned());
                }
                let when = match found.when.is_empty() {
                    true => 0.0,
                    false => self.wide(ui, &found.when, &self.inks.name) + 6.0,
                };
                let mark = if found.wrong { icons::ROOM + 4.0 } else { 0.0 };
                let room = width - when - mark;
                let fits = |t: &&String| self.wide(ui, t, &self.inks.small) <= room;
                let text = found.texts.iter().find(fits).or(found.texts.last());
                Says {
                    wrong: found.wrong,
                    quiet: false,
                    text: text.cloned().unwrap_or_default(),
                    when: found.when.clone(),
                }
            }
        }
    }

    /// An analog channel's value over the item: one figure where it hardly changes, else its least
    /// and its greatest.
    fn measured(&self, c: usize, did: Option<ChannelDid>) -> String {
        let Some(ChannelDid::Analog(least, mean, most)) = did else {
            return String::new();
        };
        let channel = &self.scene.facts.channels[c];
        let scale = (self.shown.traces.iter()).find(|(of, _)| *of == c);
        let range = scale.map_or(0.0, |(_, (lo, hi))| hi - lo);
        let one = |v| valued(channel, v).unwrap_or_default();
        if most - least <= range * STEADY || step(channel).is_some_and(|by| most - least <= by) {
            return one(mean);
        }
        let (low, high) = (one(least), one(most));
        // The unit once, where both are in the same one.
        let unit = |v: &str| {
            v.rsplit_once('\u{a0}')
                .map(|(n, u)| (n.to_owned(), u.to_owned()))
        };
        match (unit(&low), unit(&high)) {
            (Some((n, a)), Some((_, b))) if a == b => format!("{n} to {high}"),
            _ => format!("{low} to {high}"),
        }
    }

    /// `row`'s name before its trace, `rect`, and what it says after it, in its `line`. A
    /// decoder's is pressed to read what it says.
    fn row(
        &self,
        ui: &Ui,
        (row, name): (&Row<'_>, &str),
        (line, rect): (Rect, Rect),
        (view, words): (&View, f32),
        did: &mut Did,
    ) {
        let (p, inks) = (self.inks.p, self.inks);
        let says = self.says(ui, row, (view, words));
        let painter = ui.painter();
        let y = rect.center().y;
        // A decoder may be called as a channel is, or as another is.
        let of = match row {
            Row::Wire(_, Wire { channel: c, .. }) | Row::Analog(_, c) => (false, *c),
            Row::Beside(b) => (true, b.found.analysis),
        };
        let salt = ui.unique_id().with(("a row of a moment", of));
        let goes = matches!(row, Row::Beside(b) if b.found.item.is_some() || b.counted);
        let sense = if goes { Sense::click() } else { Sense::hover() };
        let r = ui.interact(line, salt, sense);
        let wrong = if says.wrong { "an error" } else { "" };
        let said = [name, &says.text, &says.when, wrong];
        let said: Vec<&str> = said.into_iter().filter(|s| !s.is_empty()).collect();
        let role = if goes { Role::Button } else { Role::Label };
        r.widget_info(|| WidgetInfo::labeled(role, true, said.join(", ")));
        if goes && r.hovered() {
            let (left, right) = (line.with_max_x(rect.left()), line.with_min_x(rect.right()));
            painter.rect_filled(left, 0.0, p.wash);
            painter.rect_filled(right, 0.0, p.wash);
        }
        let room = rect.left() - GAP / 2.0 - line.left();
        let (galley, was_cut) = cut(painter, name, &inks.name, p.ink_2, room);
        painter.galley(
            pos2(line.left(), y - galley.size().y / 2.0),
            galley,
            p.ink_2,
        );
        let mut x = rect.right() + GAP;
        if says.wrong {
            let at = pos2(x + icons::ROOM / 2.0, y);
            icons::draw(painter, icons::Mark::Error, at, p.fault_ink);
            x += icons::ROOM + 4.0;
        }
        let ink = match (says.wrong, says.quiet) {
            (true, _) => p.fault_ink,
            (_, true) => p.ink_2,
            _ => p.ink,
        };
        let when = self.wide(ui, &says.when, &inks.name);
        let gap = if says.when.is_empty() { 0.0 } else { 6.0 };
        let room = line.right() - x - when - gap;
        let (galley, short) = cut(painter, &says.text, &inks.small, ink, room);
        let after = x + galley.size().x + gap;
        painter.galley(pos2(x, y - galley.size().y / 2.0), galley, ink);
        let at = pos2(after, y);
        painter.text(
            at,
            Align2::LEFT_CENTER,
            &says.when,
            inks.name.clone(),
            p.ink_2,
        );
        inks.focused(ui, &r);
        self.answers(row, r, was_cut || short, &says, did);
    }

    /// Goes to what the row found where that is pressed, or in to the item where its decoder is
    /// only counted there, and says it whole where it is cut.
    fn answers(&self, row: &Row<'_>, r: Response, short: bool, says: &Says, did: &mut Did) {
        let beside = match row {
            Row::Beside(b) if r.clicked() => Some(b),
            _ => None,
        };
        if let Some(b) = beside {
            let k = b.found.analysis;
            let an: &Analysis<'_> = &self.scene.analyses[k];
            did.acts.push(match b.found.item {
                None => (self.zoom)(),
                Some(id) => match b.held.as_ref().and_then(|h| h.items.get(&id)) {
                    Some(item) => Act::Go(RowKey::Item(k, id), an.on_axis(item.start, item.end)),
                    None => Act::Link(k, id),
                },
            });
        }
        if matches!(row, Row::Beside(b) if b.counted) {
            r.on_hover_text("Zoom to the item, for what this decoder read then");
        } else if short {
            let name = self.name(row);
            r.on_hover_text(format!("{name}\n{} {}", says.text, says.when).trim_end());
        }
    }
}

/// Where `item` lies in `x`, which shows `stretch`: two points wide at least.
fn across(stretch: &Range<i64>, item: &Range<i64>, x: Rangef) -> Rangef {
    let per = f64::from(x.span()) / (stretch.end - stretch.start).max(1) as f64;
    let at = |t: i64| x.min + ((t - stretch.start) as f64 * per) as f32;
    let (from, to) = (at(item.start), at(item.end));
    let least = ((2.0 - (to - from)) / 2.0).max(0.0);
    Rangef::new((from - least).max(x.min), (to + least).min(x.max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instants_part_of_a_stretch_can_be_seen() {
        let at = across(&(0..1000), &(500..500), Rangef::new(10.0, 110.0));
        assert_eq!((at.min, at.max), (59.0, 61.0));
    }

    #[test]
    fn an_items_part_of_a_stretch_is_as_wide_as_its_time() {
        let at = across(&(100..200), &(120..170), Rangef::new(0.0, 100.0));
        assert_eq!((at.min, at.max), (20.0, 70.0));
    }
}
