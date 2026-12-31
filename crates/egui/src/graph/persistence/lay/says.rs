//! What a persistence view says over its rows: which it is, what it is taken at, the bin that takes
//! it away, and the key to how dark it is.

use egui::{Align, FontId, Rect, Response, RichText, Shape, Ui, UiBuilder, WidgetText, pos2, vec2};
use escapement_tickwave_decode::grouped;
use escapement_tickwave_present::persistence::{Anchor, By, every};
use escapement_tickwave_view::format::annotations::persistence::Edge;
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::super::{line_words, swatch};
use super::Drawing;
use crate::cells;
use crate::icons::{self, Mark};
use crate::lays::Lays;
use crate::modal::button_height;
use crate::palette::Palette;
use crate::pick::{self, Choice, Pick};
use crate::viewer::FoldState;

/// The line it stands in, and the one the key takes where they have no room beside each other.
const LINE: f32 = 42.0;
const SECOND: f32 = 26.0;
pub(super) const MOST: f32 = LINE + SECOND;
/// From the plot's edge, and between the words and what they stand by.
const SIDE: f32 = 8.0;
const GAP: f32 = 7.0;
/// How far from words a line across the plot stops.
const CLEAR: f32 = 3.0;
/// The key: how far from the plot's end, and how wide its shades are.
const KEY_END: f32 = 13.0;
const SHADES: f32 = 110.0;

const EDGES: [Edge; 3] = [Edge::Rise, Edge::Fall, Edge::Either];
const WIRES: Marked = tr_mark!("Wires");
const KINDS: Marked = tr_mark!("What was decoded or noted");
/// The bin's name.
const AWAY: Marked = tr_mark!("Take this view away");

/// Where it is said: the line over the rows, and what the wash between the cursors takes of the plot.
pub(super) struct Over<'p> {
    pub p: &'p Palette,
    pub line: Rect,
    pub washed: Option<Rect>,
}

impl Over<'_> {
    /// The plot's ground, wash and all, for the words at `at`: the lines across the plot stop at it.
    fn ground(&self, at: Rect) -> Shape {
        let at = at.expand2(vec2(CLEAR, 0.0));
        let washed = self.washed.map(|w| w.intersect(at));
        let washed = washed.filter(|w| w.is_positive());
        let washed = washed.map(|w| Shape::rect_filled(w, 0.0, self.p.wash));
        let ground = Shape::rect_filled(at, 0.0, self.p.surface);
        Shape::Vec([ground].into_iter().chain(washed).collect())
    }
}

/// What the reader asks by it.
pub(super) enum Says {
    At(Anchor),
    Show(String),
    TakeAway,
}

impl Says {
    pub fn done(self, lays: &mut Lays) {
        match self {
            Self::At(at) => lays.take_at(&at),
            Self::Show(id) => _ = lays.show(Some(&id)),
            Self::TakeAway => lays.take_away(),
        }
    }
}

/// The words of the sentence, as `sentence` has them.
struct Words {
    /// What each view is called, where there are several, and which it is.
    views: Option<(Vec<Called>, usize)>,
    /// The edge it is taken at, by its place in `EDGES`, for a wire's.
    edge: Option<usize>,
    /// The wire, or the kind.
    of: Called,
    /// What no control shows.
    besides: Option<Called>,
}

/// Words with a wire's name in them: as shown, and with the whole name.
type Called = [String; 2];

/// What `words` gives by either.
fn called(words: impl Fn(By) -> String) -> Called {
    [By::Shown, By::Whole].map(words)
}

impl Words {
    fn of(lays: &Lays) -> Option<Self> {
        let (views, holds) = (lays.views(), lays.holds());
        let table = &views.shown()?.table;
        let named = || {
            let all = views.list().iter();
            let all = all.map(|v| called(|by| holds.named(&v.table, by)));
            let place = views.list().iter().position(|v| v.table.id == table.id);
            (all.collect(), place.unwrap_or(0))
        };
        let (edge, of) = match &table.anchor {
            Anchor::Edge { channel, edge } => {
                let shown = holds.channels.iter().find(|c| c.name == *channel);
                let place = EDGES.iter().position(|e| e == edge);
                (
                    Some(place.unwrap_or(2)),
                    called(|by| shown.map_or(&**channel, |c| c.called(by)).to_owned()),
                )
            }
            at => (None, called(|by| holds.every(at, by))),
        };
        Some(Self {
            views: (views.list().len() > 1).then(named),
            edge,
            of,
            besides: holds
                .besides(table, By::Shown)
                .zip(holds.besides(table, By::Whole))
                .map(Into::into),
        })
    }
}

/// How wide `text` is in `font`.
fn wide(ui: &Ui, text: &str, font: &FontId) -> f32 {
    let ink = ui.visuals().text_color();
    let words = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), ink);
    words.size().x
}

/// The room the key takes at the end of its line.
fn key_wide(ui: &Ui, p: &Palette) -> f32 {
    2.0 * GAP + 2.0 * wide(ui, "0,000,000", &p.figures) + SHADES + KEY_END
}

/// How tall the line over the rows is, over a plot `across` wide.
pub(super) fn height(ui: &Ui, p: &Palette, lays: &Lays, across: f32) -> f32 {
    let Some(words) = Words::of(lays) else {
        return LINE;
    };
    let edges = EDGES.map(|e| every(e).to_owned());
    let label = |text: &str| wide(ui, text, &p.labels) + GAP;
    let which = words.views.as_ref();
    let mut takes = which.map_or(0.0, |(all, at)| pick::width(ui, &all[*at][..1]) + 2.0 * GAP);
    takes += label(tr!("At")) + pick::width(ui, &words.of[..1]) + GAP;
    if words.edge.is_some() {
        takes += pick::width(ui, &edges) + GAP + label(tr!("of"));
    }
    takes += button_height(ui) + words.besides.map_or(0.0, |[b, _]| label(&b));
    match SIDE + takes + key_wide(ui, p) <= across {
        true => LINE,
        false => MOST,
    }
}

/// Words of the sentence, on the plot's ground.
fn said(ui: &mut Ui, over: &Over<'_>, words: impl Into<WidgetText>) -> Response {
    let under = ui.painter().add(Shape::Noop);
    let said = ui.label(words);
    ui.painter().set(under, over.ground(said.rect));
    said
}

/// The sentence of a picture, with nothing in it to press.
pub(super) fn plain(ui: &Ui, over: &Over<'_>, lays: &Lays) {
    let (p, line) = (over.p, over.line);
    let Some(says) = lays.said(By::Shown) else {
        return;
    };
    let key = match line.height() > LINE {
        true => SIDE,
        false => key_wide(ui, p),
    };
    let room = line.width() - SIDE - key;
    let (words, _) = cells::cut(ui.painter(), &says, &p.labels, p.ink, room);
    let at = pos2(
        line.left() + SIDE,
        line.top() + (LINE - words.size().y) / 2.0,
    );
    ui.painter()
        .add(over.ground(Rect::from_min_size(at, words.size())));
    ui.painter().galley(at, words, p.ink);
}

/// The sentence in the line `over` the rows: what the reader asked by it.
pub(super) fn sentence(ui: &mut Ui, over: &Over<'_>, lays: &Lays) -> Option<Says> {
    let words = Words::of(lays)?;
    let (p, line) = (over.p, over.line);
    let room = Rect::from_min_size(line.min, vec2(line.width(), LINE)).shrink2(vec2(SIDE, 0.0));
    let build = UiBuilder::new()
        .id_salt("what a view is of")
        .max_rect(room)
        .layout(egui::Layout::left_to_right(Align::Center));
    let mut ui = ui.new_child(build);
    ui.spacing_mut().item_spacing.x = GAP;
    let quiet = |ui: &mut Ui, says: &str| said(ui, over, RichText::new(says).color(p.ink_2));
    let mut asks = None;
    if let Some((names, now)) = &words.views {
        let choices = names.iter().map(|[n, whole]| Choice::new(n).whole(whole));
        let choices: Vec<Choice<'_>> = choices.collect();
        let id = ui.scope_id().with("which");
        let [name, whole] = &names[*now];
        let pick = Pick::new(id, &**name, tr!("Persistence view"), &choices).current(*now);
        let (button, taken) = pick::pick(&mut ui, p, &pick);
        icons::named(
            &button,
            &tr!("Which persistence view: {name}", name = whole),
        );
        let to = taken.and_then(|k| lays.views().list().get(k));
        asks = to.map(|v| Says::Show(v.table.id.clone()));
        ui.add_space(GAP);
    }
    quiet(&mut ui, tr!("At"));
    if let Some(now) = words.edge {
        let edges = EDGES.map(|e| every(e).to_owned());
        let choices: Vec<Choice<'_>> = edges.iter().map(|e| Choice::new(e)).collect();
        // It holds its place whichever it says.
        let pick = Pick::new(
            ui.scope_id().with("edge"),
            &*edges[now],
            tr!("Edges"),
            &choices,
        );
        let pick = pick.width(pick::width(&ui, &edges)).current(now);
        let (button, taken) = pick::pick(&mut ui, p, &pick);
        icons::named(&button, &tr!("At what: {edge}", edge = edges[now]));
        asks = (taken.and_then(|k| at_edge(lays, EDGES[k]))).or(asks);
        quiet(&mut ui, tr!("of"));
    }
    asks = of_what(&mut ui, p, lays, &words).or(asks);
    if let Some([besides, whole]) = &words.besides {
        let left = ui.available_width() - button_height(&ui) - GAP;
        let (galley, cut) = cells::cut(ui.painter(), besides, &p.labels, p.ink_2, left);
        let r = said(&mut ui, over, galley);
        if cut || besides != whole {
            r.on_hover_text(whole);
        }
    }
    if icons::button(&mut ui, p, Mark::Bin, of(AWAY)).clicked() {
        asks = Some(Says::TakeAway);
    }
    asks
}

/// The view taken at `edge` of the wire it is taken at.
fn at_edge(lays: &Lays, edge: Edge) -> Option<Says> {
    match &lays.views().shown()?.table.anchor {
        Anchor::Edge { channel, .. } => Some(Says::At(Anchor::Edge {
            channel: channel.clone(),
            edge,
        })),
        _ => None,
    }
}

/// The wire that the view is taken at, or the kind, and the list of all there are.
fn of_what(ui: &mut Ui, p: &Palette, lays: &Lays, words: &Words) -> Option<Says> {
    let holds = lays.holds();
    let wires: Vec<_> = holds.wires().collect();
    let kinds = holds.kinds();
    let edge = words.edge.map_or(Edge::Rise, |k| EDGES[k]);
    let mut takes: Vec<Anchor> = (wires.iter())
        .map(|w| Anchor::Edge {
            channel: w.name.clone(),
            edge,
        })
        .chain(kinds.iter().cloned())
        .collect();
    let says: Vec<Called> = (wires.iter().map(|w| called(|by| w.called(by).to_owned())))
        .chain(kinds.iter().map(|k| called(|by| holds.every(k, by))))
        .collect();
    let choices = says.iter().enumerate().map(|(k, [says, whole])| {
        let choice = Choice::new(says).whole(whole);
        match k {
            k if k == wires.len() => choice.heading(of(KINDS)),
            0 => choice.heading(of(WIRES)),
            _ => choice,
        }
    });
    let choices: Vec<Choice<'_>> = choices.collect();
    let now = &lays.views().shown()?.table.anchor;
    let [shown, whole] = &words.of;
    let pick = Pick::new(ui.scope_id().with("of"), &**shown, tr!("Of what"), &choices)
        .current(takes.iter().position(|at| at == now));
    let (button, taken) = pick::pick(ui, p, &pick);
    icons::named(&button, &tr!("Of what: {what}", what = whole));
    Some(Says::At(takes.swap_remove(taken?)))
}

/// The key of the anchor that the view is taken at: how many it is of so far, and what it says where
/// it has no shades to show, or beside them.
pub(super) struct Key {
    pub folded: u64,
    pub total: Option<u64>,
    /// What stands for it to a reader who doesn't see it.
    pub words: String,
    /// Said in place of the shades: why there are none, or what they wait for.
    pub instead: Option<String>,
    /// There is a picture under it.
    pub pictured: bool,
    pub complete: bool,
}

impl Key {
    /// Where the fold `s` of what is `drawn` stands, with a picture of it or not.
    pub fn of(s: &FoldState, drawn: &Drawing<'_, '_>, pictured: bool) -> Self {
        let spanned = (drawn.t).is_some_and(|t| t.table.span().is_some());
        let refused = (drawn.asked.refused.as_deref()).or(s.refused.as_deref());
        let folded = s.folded.first().copied().unwrap_or(0);
        let total = s.total.first().copied().flatten();
        let total = total.or(s.complete.then_some(folded));
        let words = line_words(refused, s, None, 0, spanned);
        let stopped = refused.is_some() || s.error.is_some() || s.failed.is_some();
        let none = folded == 0 && (s.waiting.is_some() || total == Some(0));
        Self {
            folded,
            total: total.filter(|_| !stopped),
            instead: (stopped || none).then(|| words.clone()),
            words,
            pictured,
            complete: s.complete,
        }
    }

    /// Draws it at the end of the line `over` the rows, or where there is no picture for it to stand
    /// by, in the middle of `rows`: each on the plot's ground.
    pub fn draw(&self, ui: &Ui, over: &Over<'_>, rows: Rect) {
        let (painter, p, line) = (ui.painter(), over.p, over.line);
        let two = line.height() > LINE;
        let middle = match two {
            true => line.bottom() - SECOND / 2.0 - 2.0,
            false => line.top() + LINE / 2.0,
        };
        let right = line.right() - KEY_END;
        if let Some(says) = &self.instead {
            let room = match (self.pictured, two) {
                (false, _) => rows.width() - 2.0 * KEY_END,
                (true, true) => line.width() - 2.0 * KEY_END,
                (true, false) => line.width() / 2.0,
            };
            let (words, at) = if self.pictured {
                let (words, _) = cells::cut(painter, says, &p.labels, p.ink_2, room);
                let at = pos2(right - words.size().x, middle - words.size().y / 2.0);
                (words, at)
            } else {
                let words = painter.layout(says.clone(), p.labels.clone(), p.ink_2, room.max(1.0));
                let at = rows.center() - words.size() / 2.0;
                (words, at)
            };
            painter.add(over.ground(Rect::from_min_size(at, words.size())));
            painter.galley(at, words, p.ink_2);
            return;
        }
        if self.folded == 0 {
            return;
        }
        let figure = |n: u64| painter.layout_no_wrap(grouped(n), p.figures.clone(), p.ink);
        // As wide as it comes to be, so that nothing moves as it grows.
        let most = figure(self.total.unwrap_or(0).max(self.folded)).size().x;
        let (one, count) = (figure(1), figure(self.folded));
        let count_at = right - most;
        let shades = count_at - GAP - SHADES;
        let one_at = shades - GAP - one.size().x;
        let far = (!self.complete)
            .then(|| painter.layout_no_wrap(tr!("so far").into(), p.labels.clone(), p.ink_2));
        let (wide, high) = far.as_ref().map_or((0.0, 0.0), |far| {
            let size = far.size();
            (2.0 * GAP + size.x, size.y)
        });
        let far_at = one_at - wide;
        let half = one.size().y.max(high) / 2.0;
        let at = Rect::from_x_y_ranges(far_at..=right, middle - half..=middle + half);
        painter.add(over.ground(at));
        let put = |galley: std::sync::Arc<egui::Galley>, left: f32, ink| {
            let at = pos2(left, middle - galley.size().y / 2.0);
            painter.galley(at, galley, ink);
        };
        put(count, count_at, p.ink);
        let look = (p.ink, escapement_tickwave_view::roles::Dash::Solid);
        swatch(painter, p, (shades, SHADES), middle, self.folded, &look);
        put(one, one_at, p.ink);
        if let Some(far) = far {
            put(far, far_at, p.ink_2);
        }
    }
}
