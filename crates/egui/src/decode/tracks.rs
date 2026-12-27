//! The tracks among each other: the order they lay out in while the reader moves one by its grip,
//! the slides and fades between one order and the next, and the controls over a track's name.

use crate::dialog::DialogState;
use crate::graph::EASE;
use crate::grip;
use crate::keyboard;
use crate::keys::{self, KEYS};
use crate::palette::Palette;
use crate::panel::menu_item;
use crate::track::{self, Track};
use egui::emath::TSTransform;
use egui::layers::{GraphicLayers, ShapeIdx};
use egui::{
    Button, CursorIcon, EventFilter, Id, Key, Popup, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_present::decoding::{Change, Running};
use std::collections::BTreeMap;

/// The tracks as the last frame laid them out and drew them, each by its analysis's id (its
/// table's, which a rebind keeps), a grip held, and the slides and fades under way. Positions are
/// from the first track's top.
#[derive(Clone, Debug, Default)]
pub(super) struct Tracks {
    /// Each track in the order the last frame laid them out, with its row's middle.
    laid: Vec<(String, f32)>,
    /// Each track's top as the last frame drew it: on its way to its row while it slides.
    drawn: BTreeMap<String, f32>,
    drag: Option<Drag>,
    preview: Option<Preview>,
    slide: Option<Slide>,
    fades: BTreeMap<String, Fade>,
}

/// A track's grip held: the track, and the middles of its siblings' rows, its own left out, as
/// they were laid out when the drag began.
#[derive(Clone, Debug)]
struct Drag {
    id: String,
    middles: Vec<f32>,
}

/// The order the tracks lay out in, in place of the stack's: while a grip is held, with the
/// track's block where the pointer would land it, the block faded; let go, the same order until
/// the move is made, none faded.
#[derive(Clone, Debug)]
struct Preview {
    order: Vec<String>,
    faded: Vec<String>,
}

/// Tracks sliding to the rows a new order gave them: since when, in egui's input time, and how far
/// each was from its row as it began.
#[derive(Clone, Debug)]
struct Slide {
    since: f64,
    from: BTreeMap<String, f32>,
}

/// A track's opacity easing from one value to another since a time.
#[derive(Clone, Copy, Debug)]
struct Fade {
    from: f32,
    to: f32,
    since: f64,
}

/// The opacity of a track the reader is moving, at the place it would land.
const MOVING: f32 = 0.4;

/// What this frame's tracks move by: the time, and whether they ease or are there at once; their
/// top on the screen; whether they lie in another order than the last frame's, and how far their
/// slide to it has gone; and the tracks that are faded.
pub(super) struct Motion {
    now: f64,
    eases: bool,
    top: f32,
    reordered: bool,
    slid: Option<f32>,
    faded: Vec<String>,
}

impl Tracks {
    /// Begins a frame that lays out the tracks `ids`, in that order, from `top` on the screen. In
    /// another order than the last frame's, each slides from where that frame drew it.
    pub(super) fn begin<'a>(
        &mut self,
        ids: impl Iterator<Item = &'a str>,
        now: f64,
        eases: bool,
        top: f32,
    ) -> Motion {
        let reordered =
            !self.laid.is_empty() && !self.laid.iter().map(|(id, _)| id.as_str()).eq(ids);
        if reordered {
            self.slide = Some(Slide {
                since: now,
                from: BTreeMap::new(),
            });
        }
        let slid = (self.slide.as_ref())
            .filter(|s| !done(s.since, now, eases))
            .map(|s| eased(s.since, now));
        if slid.is_none() {
            self.slide = None;
        }
        Motion {
            now,
            eases,
            top,
            reordered,
            slid,
            faded: (self.preview.as_ref()).map_or(vec![], |p| p.faded.clone()),
        }
    }

    /// Adds the `i`th track laid out, `track` of analysis `id`, to `ui`, slid and faded. Its
    /// response, and where it is drawn.
    pub(super) fn add(
        &mut self,
        ui: &mut Ui,
        motion: &Motion,
        (i, id): (usize, &str),
        track: Track<'_>,
    ) -> (Response, Rect) {
        let top = ui.cursor().top() - motion.top;
        if let Some(s) = &mut self.slide
            && motion.reordered
            && let Some(&drawn) = self.drawn.get(id)
            && drawn != top
        {
            s.from.insert(id.to_owned(), drawn - top);
        }
        let offset = match (&self.slide, motion.slid) {
            (Some(s), Some(f)) => s.from.get(id).map_or(0.0, |d| d * (1.0 - f)),
            _ => 0.0,
        };
        let faded = motion.faded.iter().any(|f| f == id);
        let alpha = self.alpha(id, faded, motion.now, motion.eases);
        let t = shifted(ui, track, offset, alpha);
        // What the last frame kept is updated in place: a frame in the same order allocates none.
        match self.drawn.get_mut(id) {
            Some(drawn) => *drawn = top + offset,
            None => _ = self.drawn.insert(id.to_owned(), top + offset),
        }
        let middle = t.rect.center().y - motion.top;
        match self.laid.get_mut(i) {
            Some((was, m)) if was == id => *m = middle,
            Some(slot) => *slot = (id.to_owned(), middle),
            None => self.laid.push((id.to_owned(), middle)),
        }
        let drawn = t.rect.translate(vec2(0.0, offset));
        (t, drawn)
    }

    /// Ends a frame that laid out `count` tracks: those gone are forgotten, and egui draws again
    /// while one is on its way.
    pub(super) fn end(&mut self, ctx: &egui::Context, motion: &Motion, count: usize) {
        if (self.slide.as_ref()).is_some_and(|s| s.from.is_empty()) {
            self.slide = None;
        }
        self.laid.truncate(count);
        (self.drawn).retain(|id, _| self.laid.iter().any(|(l, _)| l == id));
        self.fades.retain(|id, _| self.drawn.contains_key(id));
        let fading = (self.fades.values()).any(|f| !done(f.since, motion.now, motion.eases));
        if self.slide.is_some() || fading {
            ctx.request_repaint();
        }
    }

    /// The lanes in the order their tracks lay out this frame where it isn't `stack`, the
    /// decode's. While the reader holds a track's grip, the track and those reading it take the
    /// place among its siblings that the pointer picks by the rows' middles as the drag began,
    /// faded. Let go, they keep it, opaque, the move asked for in `change`, until the frame after,
    /// when the stack shows the move made or refused. Escape puts the stack's order back and asks
    /// for nothing. The tracks start at `origin` on the screen.
    pub(super) fn order(
        &mut self,
        ui: &Ui,
        r: &Running,
        stack: &[usize],
        named: bool,
        origin: f32,
        change: &mut Option<Change>,
    ) -> Option<Vec<usize>> {
        let name = |k: usize| r.host.name(r.lanes[k].id);
        let lane = |id: &str| (0..r.lanes.len()).find(|&k| name(k) == id);
        let ctx = ui.ctx();
        let (pointer, released) =
            ui.input(|i| (i.pointer.interact_pos(), i.pointer.any_released()));
        let escape = KEYS.pressed(ctx, keys::DRAG, Key::Escape);
        if self.drag.is_none()
            && named
            && let Some(held) = ctx.dragged_id()
            && let Some(k) = (stack.iter().copied()).find(|&k| grip_id(ui, name(k)) == held)
        {
            let middle = |j: usize| {
                (self.laid.iter())
                    .find(|(id, _)| id == name(j))
                    .map_or(f32::INFINITY, |&(_, m)| m)
            };
            let others = siblings(r, stack, k).into_iter().filter(|&j| j != k);
            self.drag = Some(Drag {
                id: name(k).to_owned(),
                middles: others.map(middle).collect(),
            });
        }
        if let Some(d) = &self.drag {
            let held = ctx.is_being_dragged(grip_id(ui, &d.id));
            let to = pointer.map(|p| d.middles.iter().filter(|&&m| m < p.y - origin).count());
            match (lane(&d.id), to) {
                (Some(k), Some(to)) if held || (released && !escape) => {
                    let (order, block) = moved(r, stack, k, to);
                    let ids = |ks: &[usize]| ks.iter().map(|&j| name(j).to_owned()).collect();
                    let faded = if held { ids(&block) } else { vec![] };
                    self.preview = Some(Preview {
                        order: ids(&order),
                        faded,
                    });
                    if !held {
                        self.drag = None;
                        if siblings(r, stack, k).iter().position(|&j| j == k) != Some(to) {
                            *change = Some(Change::Move(k, to));
                        }
                    }
                }
                // Held where the pointer isn't known: as it was.
                (Some(_), None) if held => {}
                // Escape, which ends egui's drag itself, or the track gone.
                _ => (self.drag, self.preview) = (None, None),
            }
        } else if change.is_none() {
            // Let go last frame, and the move since made or refused: the stack shows which.
            self.preview = None;
        }
        // One of analyses the decode holds no longer, after a rebind, is let go.
        let previewed = (self.preview.as_ref())
            .and_then(|p| {
                p.order
                    .iter()
                    .map(|id| lane(id))
                    .collect::<Option<Vec<_>>>()
            })
            .filter(|o| o.len() == stack.len());
        if previewed.is_none() {
            self.preview = None;
        }
        previewed
    }

    /// Track `id`'s opacity at `now`: on its way to `MOVING` where it is `faded`, else to 1.
    fn alpha(&mut self, id: &str, faded: bool, now: f64, motion: bool) -> f32 {
        let to = if faded { MOVING } else { 1.0 };
        let at = |f: &Fade| f.from + (f.to - f.from) * eased(f.since, now);
        let fade = match self.fades.get(id) {
            Some(f) if f.to == to => *f,
            None if to == 1.0 => return 1.0,
            was => {
                let f = Fade {
                    from: was.map_or(1.0, at),
                    to,
                    since: now,
                };
                self.fades.insert(id.to_owned(), f);
                f
            }
        };
        if !done(fade.since, now, motion) {
            return at(&fade);
        }
        if to == 1.0 {
            self.fades.remove(id);
        }
        to
    }
}

/// Whether an ease begun at `since` is over at `now`: at once where `motion` is off.
fn done(since: f64, now: f64, motion: bool) -> bool {
    !motion || now - since >= EASE
}

/// How far an ease begun at `since` has gone at `now`, from 0 to 1: quick at first, settling into
/// place, as the graph's zoom step eases.
fn eased(since: f64, now: f64) -> f32 {
    let k = ((now - since) / EASE).clamp(0.0, 1.0);
    (1.0 - (1.0 - k).powi(3)) as f32
}

/// The lanes in `stack`'s order with lane `k`, and every lane that reads it at any remove, moved as
/// one block to place `to` among `k`'s siblings, and that block: the order `stack_order` gives once
/// `Change::Move(k, to)` is made.
fn moved(r: &Running, stack: &[usize], k: usize, to: usize) -> (Vec<usize>, Vec<usize>) {
    let under =
        |j: usize, k: usize| std::iter::successors(Some(j), |&i| r.lanes[i].reads).any(|i| i == k);
    let (block, mut rest): (Vec<usize>, Vec<usize>) =
        stack.iter().copied().partition(|&j| under(j, k));
    let others: Vec<usize> = (siblings(r, stack, k).into_iter())
        .filter(|&j| j != k)
        .collect();
    // Before the sibling at `to`, or after the last sibling and every lane under it.
    let at = match others.get(to) {
        Some(&s) => rest.iter().position(|&j| j == s),
        None => (others.last())
            .and_then(|&last| rest.iter().rposition(|&j| under(j, last)))
            .map(|i| i + 1),
    };
    let at = at.unwrap_or(rest.len());
    rest.splice(at..at, block.iter().copied());
    (rest, block)
}

/// `track` added to `ui`, drawn `offset` points down at `alpha` of `ui`'s opacity. Only its drawing
/// shifts: the pointer finds it where it is laid out. It goes in `ui` itself, not a child, so its
/// widgets' ids are the same shifted or not. A shift copies each text and mesh it moves, so none is
/// made at a zero offset.
fn shifted(ui: &mut Ui, track: Track<'_>, offset: f32, alpha: f32) -> Response {
    let layer = ui.layer_id();
    let next = |ui: &Ui| {
        let list = |g: &GraphicLayers| g.get(layer).map_or(ShapeIdx(0), |l| l.next_idx());
        ui.ctx().graphics(list)
    };
    let from = (offset != 0.0).then(|| next(ui));
    let opacity = ui.opacity();
    ui.multiply_opacity(alpha);
    let t = ui.add(track);
    ui.set_opacity(opacity);
    if let Some(from) = from {
        let (to, shift) = (next(ui), TSTransform::from_translation(vec2(0.0, offset)));
        (ui.ctx()).graphics_mut(|g| g.entry(layer).transform_range(from, to, shift));
    }
    t
}

/// The analyses `order` lists that read what analysis `k` reads, its own place among them: those
/// reading the same analysis, or the wire analyses.
pub(super) fn siblings(r: &Running, order: &[usize], k: usize) -> Vec<usize> {
    let reads = r.lanes[k].reads;
    (order.iter().copied())
        .filter(|&j| r.lanes[j].reads == reads)
        .collect()
}

/// A track's name, as its controls take it: its lane, its analysis's id and the name; where the
/// track is drawn, and its first row's label; its place among its siblings, where known, how many
/// they are, and whether its grip's dots are drawn.
pub(super) struct Named<'a> {
    pub(super) lane: usize,
    pub(super) id: &'a str,
    pub(super) label: &'a str,
    pub(super) rect: Rect,
    pub(super) row_name: Option<Rect>,
    pub(super) place: Option<usize>,
    pub(super) count: usize,
    pub(super) dots: bool,
}

/// A track's ⋯ over its name's row, in points wide.
const MORE: f32 = 24.0;

/// The id of the controls over the name of the track of analysis `id`, under which its grip's and
/// its ⋯'s are.
fn name_id(ui: &Ui, id: &str) -> Id {
    ui.make_persistent_id(("tickwave track name", id))
}

fn grip_id(ui: &Ui, id: &str) -> Id {
    name_id(ui, id).with("grip")
}

/// A track's controls over its name, which ask their changes of `dialog`: the name, a button that
/// opens its dialog; where it has siblings, a grip at the name's left, which a drag up or down
/// moves among them (`Tracks::order`), as do the up and down arrows while it has the focus; and a ⋯
/// after the name with Move up and Move down, each disabled at its end of the siblings, and Remove.
/// The ⋯ shows over the name's row's label while the pointer is over the row, or a control of the
/// three has the focus, so the name stays whole; that label is covered whole where the ⋯ reaches
/// it, rather than a piece of it left showing past it.
pub(super) fn name_controls(
    ui: &mut Ui,
    palette: &Palette,
    named: &Named<'_>,
    dialog: &mut DialogState,
) {
    let Named {
        lane,
        id,
        label,
        rect,
        row_name,
        place,
        count,
        dots,
    } = *named;
    let name = track::name_rect(ui, palette, rect, label);
    let more_left = name.right() + 2.0;
    let row = Rect::from_min_max(
        pos2(rect.left(), name.center().y - track::ROW / 2.0),
        pos2(more_left + MORE, name.center().y + track::ROW / 2.0),
    );
    let base = name_id(ui, id);
    let (grip_id, more_id) = (base.with("grip"), base.with("more"));
    let ctx = ui.ctx().clone();
    let shown = ui.rect_contains_pointer(row)
        || ui.memory(|m| [base, grip_id, more_id].iter().any(|&i| m.has_focus(i)))
        || Popup::is_id_open(&ctx, more_id.with("popup"))
        || ctx.is_being_dragged(grip_id);
    let n = ui.interact(name.expand2(vec2(2.0, 1.0)), base, Sense::click());
    n.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    // Hue-free: the ink's wash under the pointer, an ink ring for the focus.
    if n.hovered() {
        ui.painter().rect_filled(n.rect, 4.0, palette.wash);
    }
    let ring = Stroke::new(1.5, palette.ink);
    if n.has_focus() {
        ui.painter()
            .rect_stroke(n.rect, 4.0, ring, StrokeKind::Outside);
    }
    let n = n.on_hover_text(format!("{label}: its ports and settings"));
    if n.clicked() {
        dialog.edit(id, base);
    }
    let inset = |r: Rect| r.shrink2(vec2(0.0, 2.0));
    if count > 1 {
        let grip_rect = inset(Rect::from_min_max(
            row.min,
            pos2(n.rect.left(), row.bottom()),
        ));
        let g = ui.interact(grip_rect, grip_id, Sense::click_and_drag());
        g.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Move {label}")));
        if dots {
            let at = pos2(rect.left() + grip::DOTS / 2.0, row.center().y);
            let lit = g.hovered() || g.dragged() || g.has_focus();
            grip::dots(palette, ui.painter(), at, lit);
        }
        if g.has_focus() {
            ui.painter()
                .rect_stroke(grip_rect, 4.0, ring, StrokeKind::Inside);
            // The arrows move the track, not the focus.
            let filter = EventFilter {
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(grip_id, filter));
            let [up, down] =
                [Key::ArrowUp, Key::ArrowDown].map(|key| KEYS.take(ui.ctx(), keys::TRACK, key));
            if let Some(k) = place {
                if up && k > 0 {
                    dialog.change = Some(Change::Move(lane, k - 1));
                }
                if down && k + 1 < count {
                    dialog.change = Some(Change::Move(lane, k + 1));
                }
            }
        }
        if g.dragged() {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if g.hovered() {
            ctx.set_cursor_icon(CursorIcon::Grab);
        }
        g.on_hover_ui(|ui| {
            // As `on_hover_text` lays a tooltip out, in the font its words take.
            ui.set_max_width(ui.spacing().tooltip_width);
            let font = egui::FontSelection::Default.resolve(ui.style());
            let keys = match keyboard::draws_arrows(ui, &font) {
                true => "\u{2191} or \u{2193}",
                false => "the up or down arrow",
            };
            ui.label(format!("Move {label}: drag it up or down, or press {keys}"));
        });
    }
    if !shown {
        return;
    }
    if let Some(r) = row_name.filter(|r| r.left() < more_left + MORE) {
        // The names stand on the host's own ground.
        let ground = ui.visuals().panel_fill;
        ui.painter()
            .rect_filled(r.expand2(vec2(0.0, 1.0)), 0.0, ground);
    }
    let more_rect = inset(Rect::from_min_max(
        pos2(more_left, row.top()),
        row.right_bottom(),
    ));
    let m = ui.interact(more_rect, more_id, Sense::click());
    m.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("More for {label}")));
    // Filled, so the label under it doesn't show through; its sign drawn, not set in the host's
    // font.
    let p = ui.painter();
    p.rect_filled(more_rect, 4.0, palette.raised);
    let edge = Stroke::new(1.0, palette.hair);
    p.rect_stroke(more_rect, 4.0, edge, StrokeKind::Inside);
    for x in [-4.0, 0.0, 4.0] {
        p.circle_filled(more_rect.center() + vec2(x, 0.0), 1.0, palette.ink);
    }
    if m.has_focus() {
        ui.painter()
            .rect_stroke(more_rect, 4.0, ring, StrokeKind::Outside);
    }
    Popup::menu(&m).show(|ui| {
        let up = place.and_then(|k| k.checked_sub(1));
        let down = place.map(|k| k + 1).filter(|&k| k < count);
        for (to, says) in [(up, "Move up"), (down, "Move down")] {
            if menu_item(ui, to.is_some(), Button::new(says)) {
                dialog.change = to.map(|to| Change::Move(lane, to));
            }
        }
        let remove = ui.button("Remove");
        if remove
            .on_hover_text(format!("Remove {label}, and every decoder that reads it"))
            .clicked()
        {
            dialog.change = Some(Change::Remove(lane));
            ui.close();
        }
    });
    m.on_hover_text(format!("More for {label}"));
}
