//! What the rows of pulse lengths show (`Graph::lengths`), read and painted beside the frames: which
//! pulses of a channel are unlike the rest, once for the recording, and a picture of the window's dots.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::task::Poll;

use egui::{
    Atom, Button, Color32, ColorImage, Context, FontId, Galley, IdSalt, Painter, Pos2, Response,
    TextureHandle, TextureOptions, Ui, Vec2,
};
use escapement_tickwave_look::{Dots, Lasts, Piece, Room, Scale, Sizes, Spot};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_brief;

use crate::icons::{self, Mark};
use crate::palette::Palette;
use crate::viewer::{Alone, Viewer};

/// From a row's top to the dots of the longest pulses, and from those of the shortest to its foot.
pub(crate) const INSET: f32 = 6.0;
/// A dot's radius, and that of one unlike the rest.
const DOT: f32 = 1.9;
pub(crate) const ODD: f32 = 3.6;
/// Between a dot unlike the rest and how long it is.
const GAP: f32 = 4.0;
/// Of a recording still written, the pulses are gone over again after this many seconds, or this many
/// times as long as that took.
const AGAIN: f64 = 1.0;
const AGAIN_TIMES: f64 = 4.0;
/// What a row says whose reading ended without anything.
const STOPPED: &str = "The reader stopped.";

/// The digital channels with a row of how long each of their pulses lasts, which the host keeps between
/// frames (`Graph::lengths`).
#[derive(Default)]
pub struct Lengths {
    rows: BTreeMap<usize, Of>,
    pub(crate) pointed: Option<Pointed>,
}

/// What was read, and as what: the viewer, its recording, and its channels' moves.
type ReadAs = (u64, u64, Vec<(usize, i64)>);

/// What one channel's row shows.
#[derive(Default)]
pub(crate) struct Of {
    whole: Option<Whole>,
    reading: Option<Reading>,
    /// When a recording still written may be gone over again.
    again: f64,
    pub(crate) drawn: Option<Drawn>,
    painting: Option<(Key, Alone<(Dots, ColorImage)>)>,
    /// What gave no picture, which isn't asked for again.
    tried: Option<Key>,
}

/// Which pulses are unlike the rest over all of a recording `length` ticks long.
struct Whole {
    of: ReadAs,
    length: i64,
    is: Result<Arc<Lasts>, String>,
}

struct Reading {
    of: ReadAs,
    length: i64,
    since: f64,
    alone: Alone<Result<Lasts, String>>,
}

/// What a picture is of: what was read, over which window, how large in pixels, and in what colours.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    of: ReadAs,
    length: i64,
    window: Range<i64>,
    size: [usize; 2],
    pixels_per_point: f32,
    look: Look,
}

#[derive(Clone, Debug, PartialEq)]
struct Look {
    high: Color32,
    low: Color32,
    odd: Color32,
    ink: Color32,
    figures: FontId,
}

/// A window's dots, and what stands beside those unlike the rest.
pub(crate) struct Drawn {
    key: Key,
    pub texture: TextureHandle,
    pub labels: Vec<Label>,
    /// How many are unlike the rest, of the first 1,000.
    pub odd: usize,
}

/// How long a pulse is, `right` of where it begins on the plot, about `down` the row.
pub(crate) struct Label {
    pub from: i64,
    pub right: f32,
    pub down: f32,
    pub words: Arc<Galley>,
}

/// The place in a row that the pointer is at, and the pulse there.
pub(crate) struct Pointed {
    pub channel: usize,
    /// None until the pulses are known, by which it is looked for.
    at: Option<Pos2>,
    window: Range<i64>,
    near: Option<Alone<Option<Piece>>>,
    pub found: Option<Piece>,
    /// It was pressed: the pulse there is taken once it is known, wherever the pointer is by then.
    pub pressed: bool,
}

/// The plot's part of a row, and what its dots are drawn in.
pub(crate) struct Place<'a> {
    pub window: &'a Range<i64>,
    /// Its width and its height, in points.
    pub size: [f32; 2],
    pub pixels_per_point: f32,
    pub palette: &'a Palette,
    /// The colour of the channel's trace.
    pub ink: Color32,
}

impl Place<'_> {
    /// From the dots of the longest pulses to those of the shortest, in points.
    fn tall(&self) -> f32 {
        (self.size[1] - 2.0 * INSET).max(1.0)
    }
}

impl Lengths {
    /// Gives `channel` a row under its own, or takes that away.
    pub fn show(&mut self, channel: usize, on: bool) {
        match on {
            true => _ = self.rows.entry(channel).or_default(),
            false => _ = self.rows.remove(&channel),
        }
    }

    /// Whether `channel` has one.
    pub fn shows(&self, channel: usize) -> bool {
        self.rows.contains_key(&channel)
    }

    /// An entry for a menu of the host's that gives `channel`, a digital one, its row, or takes it away.
    pub fn entry(&mut self, ui: &mut Ui, channel: usize) -> Response {
        let has = self.shows(channel);
        let words = match has {
            true => "Take away the row of how long each pulse lasts",
            false => "A row of how long each pulse lasts",
        };
        let id = IdSalt::new("a row of dots");
        let button = Button::new((Atom::custom(id, Vec2::splat(icons::ROOM)), words)).atom_ui(ui);
        if let Some(rect) = button.rect(id) {
            let ink = ui.style().interact(&button.response).text_color();
            icons::draw(ui.painter(), Mark::Lasts, rect.center(), ink);
        }
        if button.response.clicked() {
            self.show(channel, !has);
        }
        button.response
    }

    /// The channels that have one.
    pub fn channels(&self) -> impl Iterator<Item = usize> {
        self.rows.keys().copied()
    }

    pub(crate) fn of(&self, channel: usize) -> Option<&Of> {
        self.rows.get(&channel)
    }

    /// Takes in what was read for `channel`'s row, and asks for what `place` needs next.
    pub(crate) fn read(&mut self, ctx: &Context, viewer: &Viewer, channel: usize, place: &Place) {
        if let Some(row) = self.rows.get_mut(&channel) {
            row.go_over(ctx, viewer, channel);
            row.paint(ctx, viewer, channel, place);
        }
    }

    /// The channel whose row was pressed, and where, until the pulse there is found.
    pub(crate) fn pressed(&self) -> Option<(usize, Pos2)> {
        let pointed = self.pointed.as_ref().filter(|p| p.pressed)?;
        Some((pointed.channel, pointed.at?))
    }

    /// The pulse of `channel` whose dot is `reach` points from `at` at most, `from` being the corner of
    /// the row: as soon as that is read, and until then the last one found there.
    pub(crate) fn point(
        &mut self,
        viewer: &Viewer,
        channel: usize,
        (at, from, reach): (Pos2, Pos2, f32),
        place: &Place,
    ) -> &mut Pointed {
        let had = self.pointed.take();
        let had = had.filter(|p| p.channel == channel && p.window == *place.window);
        let mut pointed = had.unwrap_or_else(|| Pointed {
            channel,
            at: None,
            window: place.window.clone(),
            near: None,
            found: None,
            pressed: false,
        });
        let whole = (self.rows.get(&channel)).and_then(|row| Some((row.lasts()?, row.scale()?)));
        if pointed.at != Some(at)
            && let Some((lasts, scale)) = whole
        {
            pointed.at = Some(at);
            let window = place.window.clone();
            let spot = Spot {
                across: f64::from(place.size[0]),
                tall: f64::from(place.tall()),
                at: (f64::from(at.x - from.x), f64::from(at.y - from.y - INSET)),
            };
            let near = move |rec: &Recording, cancel: &AtomicBool, give: &dyn Fn(_)| {
                let spot = (&spot, f64::from(reach));
                give((lasts.near(rec, &window, spot, &scale, cancel)).unwrap_or_default());
            };
            pointed.near = Some(viewer.alone(near));
        }
        if let Some((found, ended)) = pointed.near.as_ref().map(Alone::take) {
            if let Some(found) = found.last() {
                pointed.found = *found;
            }
            pointed.near = pointed.near.filter(|_| !ended);
        }
        self.pointed.insert(pointed)
    }
}

impl Pointed {
    /// The pulse pressed, once it is known.
    pub fn taken(&mut self) -> Option<Piece> {
        if self.near.is_some() || !std::mem::take(&mut self.pressed) {
            return None;
        }
        self.found
    }
}

impl Of {
    fn lasts(&self) -> Option<Arc<Lasts>> {
        Some(Arc::clone(self.whole.as_ref()?.is.as_ref().ok()?))
    }

    /// The scale of the whole recording, on which a dot stays at its height as the window moves.
    pub fn scale(&self) -> Option<Scale> {
        self.lasts()?.scale()
    }

    /// How far down the dots' part of the row that of `pulse` is, from 0 to 1.
    pub fn down(&self, pulse: &Piece) -> Option<f64> {
        let lasts = self.lasts()?;
        Some(lasts.down(pulse, &lasts.scale()?))
    }

    /// What the row says in place of dots: that there is no pulse, or why they can't be read.
    pub fn says(&self) -> Option<&str> {
        match &self.whole.as_ref()?.is {
            Ok(lasts) => lasts.scale().is_none().then_some("no pulses"),
            Err(why) => Some(why),
        }
    }

    /// Whether what it shows is still being read.
    pub fn waits(&self) -> bool {
        self.reading.is_some() || self.painting.is_some()
    }

    /// Has the recording gone over for which pulses are unlike the rest, where that wasn't done for it
    /// as it is.
    fn go_over(&mut self, ctx: &Context, viewer: &Viewer, channel: usize) {
        let now = ctx.input(|i| i.time);
        let (of, length) = (viewer.read_as(), viewer.facts().length);
        if let Some(reading) = self.reading.take_if(|r| r.of == of) {
            let Poll::Ready(is) = reading.alone.answer() else {
                self.reading = Some(reading);
                return;
            };
            let is = is.unwrap_or_else(|| Err(STOPPED.to_owned()));
            self.again = now + (AGAIN_TIMES * (now - reading.since)).max(AGAIN);
            self.whole = Some(Whole {
                of: reading.of,
                length: reading.length,
                is: is.map(Arc::new),
            });
        }
        let had = self.whole.as_ref().filter(|w| w.of == of);
        if had.is_some_and(|w| w.length == length || now < self.again) {
            return;
        }
        let read = move |rec: &Recording, cancel: &AtomicBool, give: &dyn Fn(_)| {
            give(Lasts::of(rec, channel, cancel).map_err(|e| e.to_string()));
        };
        self.reading = Some(Reading {
            of,
            length,
            since: now,
            alone: viewer.alone(read),
        });
    }

    /// Has the dots of `place` painted, where the picture there is is of something else. The one there is
    /// stands until then.
    fn paint(&mut self, ctx: &Context, viewer: &Viewer, channel: usize, place: &Place) {
        let Some((lasts, scale)) = self.lasts().zip(self.scale()) else {
            self.drawn = None;
            return;
        };
        if let Some((key, alone)) = self.painting.take() {
            match alone.answer() {
                Poll::Ready(Some(got)) => {
                    self.take(ctx, viewer, (channel, &lasts, &scale), (key, got));
                }
                Poll::Ready(None) => self.tried = Some(key),
                Poll::Pending => {
                    self.painting = Some((key, alone));
                    return;
                }
            }
        }
        let Some(whole) = &self.whole else { return };
        let (p, ppp) = (place.palette, place.pixels_per_point);
        let pixels = |points: f32| ((points * ppp).round() as usize).max(1);
        let key = Key {
            of: whole.of.clone(),
            length: whole.length,
            window: place.window.clone(),
            size: place.size.map(pixels),
            pixels_per_point: ppp,
            look: Look {
                high: place.ink,
                low: p.ink_2,
                odd: p.attention_fill,
                ink: p.ink,
                figures: p.figures.clone(),
            },
        };
        let has = self.drawn.as_ref().is_some_and(|d| d.key == key);
        if has || self.tried.as_ref() == Some(&key) {
            return;
        }
        let (of, grid) = (key.clone(), (f64::from(place.size[0]), cells(place.tall())));
        let read = move |rec: &Recording, cancel: &AtomicBool, give: &dyn Fn(_)| {
            if let Ok(dots) = lasts.dots(rec, &of.window, grid, &scale, cancel) {
                let image = picture(&dots, &of);
                give((dots, image));
            }
        };
        self.painting = Some((key, viewer.alone(read)));
    }

    /// Takes in the `dots` of `key` and their picture, and finds room for how long those are that are
    /// unlike the rest.
    fn take(
        &mut self,
        ctx: &Context,
        viewer: &Viewer,
        (channel, lasts, scale): (usize, &Lasts, &Scale),
        (key, (dots, image)): (Key, (Dots, ColorImage)),
    ) {
        let own = viewer.recording(|r| Some((r.timebase(), r.mapping(channel).ok()?.m())));
        let labels = own.map(|own| labels(ctx, (lasts, scale), &key, &dots, own));
        let options = TextureOptions::LINEAR;
        let mut texture = match self.drawn.take() {
            Some(drawn) => drawn.texture,
            None => ctx.load_texture("tickwave pulse lengths", ColorImage::default(), options),
        };
        texture.set(image, options);
        self.drawn = Some(Drawn {
            key,
            texture,
            labels: labels.unwrap_or_default(),
            odd: dots.odd.len(),
        });
    }
}

/// How many cells `tall` points are down, one a point.
fn cells(tall: f32) -> usize {
    tall.round() as usize + 1
}

/// How long the pulses unlike the rest are, where there is room beside their dots.
fn labels(
    ctx: &Context,
    (lasts, scale): (&Lasts, &Scale),
    key: &Key,
    dots: &Dots,
    (timebase, m): (Ratio, Ratio),
) -> Vec<Label> {
    let points = key
        .size
        .map(|px| f64::from(px as f32 / key.pixels_per_point));
    let each = points[0] / (key.window.end - key.window.start).max(1) as f64;
    let tall = points[1] - 2.0 * f64::from(INSET);
    let at = |p: &Piece| {
        let x = (p.from.axis - key.window.start) as f64 * each;
        (x, lasts.down(p, scale) * tall)
    };
    let places: Vec<(f64, f64)> = dots.odd.iter().map(at).collect();
    let words = |p: &Piece| {
        let long = format_brief(p.to.axis - p.from.axis, timebase, m);
        ctx.fonts_mut(|f| f.layout_no_wrap(long, key.look.figures.clone(), key.look.ink))
    };
    let sizes = Sizes {
        cell: 1.0,
        dot: f64::from(ODD),
        gap: f64::from(GAP),
        words: f64::from(ctx.fonts_mut(|f| f.row_height(&key.look.figures))),
        across: points[0],
    };
    let mut room = Room::new(dots, sizes, &places);
    (dots.odd.iter().zip(&places))
        .filter_map(|(p, &(x, y))| {
            let words = words(p);
            let left = room.beside((x, y), f64::from(words.size().x))?;
            Some(Label {
                from: p.from.axis,
                right: (left - x) as f32,
                down: y as f32 + INSET,
                words,
            })
        })
        .collect()
}

/// The `dots` as `key` has them drawn: the low ones, over them the high, and over those the ones unlike
/// the rest.
fn picture(dots: &Dots, key: &Key) -> ColorImage {
    let [wide, tall] = key.size;
    let ppp = key.pixels_per_point;
    let mut image = ColorImage::filled(key.size, Color32::TRANSPARENT);
    let look = &key.look;
    for (which, radius, ink) in [
        (Dots::LOW, DOT, look.low),
        (Dots::HIGH, DOT, look.high),
        (Dots::ODD, ODD, look.odd),
    ] {
        let radius = radius * ppp;
        let of = dots
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| **c & which != 0);
        for (k, _) in of {
            let x = ((k % dots.across) as f32 + 0.5) * ppp;
            let y = ((k / dots.across) as f32 + INSET) * ppp;
            let reach = |at: f32, most: usize| {
                let from = (at - radius - 0.5).floor().max(0.0) as usize;
                from..((at + radius + 0.5).ceil() as usize).min(most)
            };
            for row in reach(y, tall) {
                for column in reach(x, wide) {
                    let far = (column as f32 + 0.5 - x).hypot(row as f32 + 0.5 - y);
                    let covers = (radius + 0.5 - far).clamp(0.0, 1.0);
                    let pixel = &mut image.pixels[row * wide + column];
                    *pixel = pixel.blend(ink.gamma_multiply(covers));
                }
            }
        }
    }
    image
}

/// Paints `drawn` over `rows`' part of the plot as `x` has its ticks now, a little off while the window
/// moves on from the one it is of.
pub(crate) fn paint(painter: &Painter, drawn: &Drawn, y: egui::Rangef, x: impl Fn(i64) -> f32) {
    let across = x(drawn.key.window.start)..=x(drawn.key.window.end);
    let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let rect = egui::Rect::from_x_y_ranges(across, y);
    painter.image(drawn.texture.id(), rect, whole, Color32::WHITE);
    for label in &drawn.labels {
        let down = y.min + label.down - label.words.size().y / 2.0;
        let at = egui::pos2(x(label.from) + label.right, down);
        painter.galley(at, Arc::clone(&label.words), Color32::PLACEHOLDER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each dot is a point's cell wide of its place, and one unlike the rest is larger, over the others.
    #[test]
    fn a_dot_is_painted_for_each_cell_that_has_a_pulse() {
        let [high, low, odd] = [Color32::RED, Color32::GREEN, Color32::BLUE];
        let look = Look {
            high,
            low,
            odd,
            ink: Color32::BLACK,
            figures: FontId::default(),
        };
        let mut cells = vec![0; 40 * 9];
        cells[5] = Dots::HIGH;
        cells[8 * 40 + 15] = Dots::LOW;
        cells[4 * 40 + 25] = Dots::HIGH | Dots::LOW;
        cells[4 * 40 + 35] = Dots::HIGH | Dots::ODD;
        let dots = Dots {
            across: 40,
            cells,
            odd: Vec::new(),
        };
        for ppp in [1.0_f32, 2.0] {
            let key = Key {
                of: (0, 0, Vec::new()),
                length: 40,
                window: 0..40,
                size: [40.0, 20.0].map(|n: f32| (n * ppp) as usize),
                pixels_per_point: ppp,
                look: look.clone(),
            };
            let image = picture(&dots, &key);
            let at = |x: f32, y: f32| {
                let [x, y] = [x, y].map(|n| (n * ppp) as usize);
                image.pixels[y * key.size[0] + x]
            };
            let seen =
                [(5.5, 6.2), (15.5, 14.2), (25.5, 10.2), (35.5, 10.2)].map(|(x, y)| at(x, y));
            assert_eq!(seen, [high, low, high, odd], "at {ppp}");
            let beside =
                [(5.5 + 3.0, 6.2), (35.5 + 3.0, 10.2), (30.5, 10.2)].map(|(x, y)| at(x, y));
            assert_eq!(beside, [Color32::TRANSPARENT, odd, Color32::TRANSPARENT]);
        }
    }
}
