//! The settings, each beside a picture of what it does. One takes effect as it is pressed, in every
//! tab, and is kept with the others.

use std::ops::Range;

use eframe::egui::style::HandleShape;
use eframe::egui::{
    self, Align, Color32, FontId, Label, Layout, Painter, Pos2, Rect, Response, Role as Is, Sense,
    Slider, Stroke, StrokeKind, TextFormat, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use escapement_tickwave_decode::grouped;
use escapement_tickwave_desktop::{Face, KeptFace, Role, text};
use escapement_tickwave_egui::Keeps;
use escapement_tickwave_words::{Part, tr, tr_parts};

use crate::look;
use crate::settings::{MEMORY, SIZES, Settings, Values};

/// How wide the settings are.
pub const WIDTH: f32 = 368.0;
/// The room between one setting and the next, and between what one is made of.
const APART: f32 = 18.0;
const GAP: f32 = 8.0;
/// How many bars the recording is drawn in.
pub const BARS: usize = 122;

/// How much of a recording stays decoded, as it lies in it.
pub struct Held {
    /// The decoder whose list it is of.
    pub name: String,
    pub keeps: Keeps,
    pub window: Range<i64>,
    pub length: i64,
}

/// What the settings are of.
pub struct On<'a> {
    pub settings: &'a mut Settings,
    pub face: &'a mut KeptFace,
    /// None with no decoder to say it of.
    pub held: Option<Held>,
}

impl On<'_> {
    /// The first takes the focus where they are `opening`.
    pub fn show(&mut self, ui: &mut Ui, opening: bool) {
        ui.spacing_mut().item_spacing = vec2(GAP, 6.0);
        let first = self.wheel(ui);
        if opening {
            first.request_focus();
        }
        ui.add_space(APART);
        self.values(ui);
        ui.add_space(APART);
        self.scales(ui);
        ui.add_space(APART);
        self.memory(ui);
        ui.add_space(APART);
        line(ui, tr!("Day and night"), |ui| {
            let ground = ui.visuals().window_fill;
            self.face.switch(ui, ground);
        });
        line(ui, tr!("Size of text and controls"), |ui| self.sizes(ui));
        let words = tr!("Open a recording where I left it");
        line(ui, words, |ui| {
            toggle(ui, &mut self.settings.open_as_left, words)
        });
    }

    /// The response of the first of its choices.
    fn wheel(&mut self, ui: &mut Ui) -> Response {
        named(ui, tr!("The wheel"));
        let scrolls = &mut self.settings.wheel_scrolls;
        let mut first = None;
        ui.horizontal(|ui| {
            let zooms = pick(ui, (2, 44.0), !*scrolls, tr!("zooms in time"), |p, ink| {
                p.line(
                    steps(
                        &[14.0, 22.0, 30.0, 38.0, 46.0, 54.0, 62.0, 70.0, 78.0, 86.0],
                        (4.0, 92.0),
                        (32.0, 14.0),
                    ),
                    ink,
                );
                for (x, by) in [(26.0, 8.0), (70.0, -8.0)] {
                    p.line(
                        vec![pos2(x + by, 6.0), pos2(x, 10.0), pos2(x + by, 14.0)],
                        ink,
                    );
                    p.line(vec![pos2(x, 10.0), pos2(x + 2.0 * by, 10.0)], ink);
                }
            });
            let rows = pick(
                ui,
                (2, 44.0),
                *scrolls,
                tr!("scrolls the rows"),
                |p, ink| {
                    let traces: [(&[f32], f32); 3] = [
                        (&[18.0, 30.0, 48.0, 58.0], 12.0),
                        (&[26.0, 42.0, 52.0, 66.0], 25.0),
                        (&[14.0, 36.0, 44.0, 62.0], 38.0),
                    ];
                    for (at, y) in traces {
                        p.line(steps(at, (4.0, 72.0), (y, y - 7.0)), ink);
                    }
                    p.line(vec![pos2(86.0, 6.0), pos2(86.0, 38.0)], ink);
                    for (y, by) in [(5.0, 5.0), (39.0, -5.0)] {
                        p.line(
                            vec![pos2(82.0, y + by), pos2(86.0, y), pos2(90.0, y + by)],
                            ink,
                        );
                    }
                },
            );
            if zooms.clicked() {
                *scrolls = false;
            }
            if rows.clicked() {
                *scrolls = true;
            }
            first = Some(zooms);
        });
        let command = match ui.ctx().os().is_mac() {
            true => "Cmd",
            false => "Ctrl",
        };
        let parts = match scrolls {
            false => {
                tr_parts!("With {shift} it moves along, and over the names it scrolls the rows")
            }
            true => tr_parts!("With {shift} it moves along, and with {command} it zooms"),
        };
        let says = parts.map(|part| match part {
            Part::Text(words) => (words, false),
            Part::Name("command") => (command, true),
            Part::Name(_) => ("Shift", true),
        });
        keyed(ui, says);
        first.expect("the first choice")
    }

    fn values(&mut self, ui: &mut Ui) {
        named(ui, tr!("Decoded values"));
        let values = &mut self.settings.values;
        ui.horizontal(|ui| {
            for (which, words, says) in [
                (Values::Hex, tr!("hex"), "0x48"),
                (Values::Decimal, tr!("decimal"), "72"),
                (Values::Binary, tr!("binary"), "0b01001000"),
            ] {
                let picked = pick(ui, (3, 24.0), *values == which, words, |p, ink| {
                    p.words(says, ink.color);
                });
                if picked.clicked() {
                    *values = which;
                }
            }
        });
    }

    fn scales(&mut self, ui: &mut Ui) {
        named(ui, tr!("Analog rows"));
        let fitted = &mut self.settings.keep_values_fitted;
        ui.horizontal(|ui| {
            for (is, words, [low, high]) in [
                (false, tr!("their whole scale"), [20.0, 17.0]),
                (true, tr!("always fit to the window"), [29.0, 5.0]),
            ] {
                let picked = pick(ui, (2, 34.0), *fitted == is, words, |p, ink| {
                    for y in [3.0, 31.0] {
                        p.dots([2.0, 94.0], y, ink);
                    }
                    let points = [4.0, 24.0, 28.0, 42.0, 46.0, 66.0, 70.0, 90.0];
                    let ys = [low, low, high, high, low, low, high, high];
                    let points = points.into_iter().zip(ys);
                    p.line(points.map(|(x, y)| pos2(x, y)).collect(), ink);
                });
                if picked.clicked() {
                    *fitted = is;
                }
            }
        });
    }

    /// How much is held, drawn on the recording that is open.
    fn memory(&mut self, ui: &mut Ui) {
        let words = tr!("Memory for decoded items");
        let mb = &mut self.settings.decoded_mb;
        let size = match *mb {
            mb if mb >= 1000 => format!("{:.1} GB", f64::from(mb) / 1000.0),
            mb => format!("{mb} MB"),
        };
        line(ui, words, |ui| {
            ui.label(text(Role::Figures, size.as_str()));
        });
        if let Some(held) = &self.held {
            let (at, r) = ui.allocate_exact_size(vec2(WIDTH, 44.0), Sense::hover());
            r.widget_info(|| WidgetInfo::labeled(Is::Image, true, held.says()));
            held.draw(ui, at);
        }
        let near = |mb: u32| {
            (MEMORY.iter())
                .position(|&m| m >= mb)
                .unwrap_or(MEMORY.len() - 1)
        };
        let mut step = near(*mb);
        let slider = Slider::new(&mut step, 0..=MEMORY.len() - 1)
            .show_value(false)
            .handle_shape(HandleShape::Circle)
            .trailing_fill(true);
        let face = look::face(ui.style());
        let slider = ui.scope(|ui| {
            ui.spacing_mut().slider_width = WIDTH;
            let visuals = ui.visuals_mut();
            visuals.selection.bg_fill = face.ink;
            visuals.widgets.inactive.bg_fill = face.hair;
            for on in [
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
            ] {
                on.fg_stroke = Stroke::new(1.5, face.ink);
            }
            ui.add(slider)
        });
        let slider = slider.inner;
        slider.widget_info(|| WidgetInfo::slider(true, step as f64, words));
        if slider.changed() {
            *mb = MEMORY[step];
        }
        let says = match &self.held {
            Some(held) => held.says(),
            None => tr!(
                "A decoder's list holds {n} items at most. The rest is decoded again when you go there",
                n = grouped(self.settings.items())
            ),
        };
        quiet(ui, &says);
    }

    fn sizes(&mut self, ui: &mut Ui) {
        let face = look::face(ui.style());
        ui.spacing_mut().item_spacing.x = 0.0;
        // From the right.
        for size in SIZES.into_iter().rev() {
            let (at, r) = ui.allocate_exact_size(vec2(34.0, 32.0), Sense::click());
            let on = self.settings.text_percent == size;
            r.widget_info(|| WidgetInfo::selected(Is::RadioButton, true, on, format!("{size} %")));
            let ink = match on {
                true => face.page,
                false => face.ink,
            };
            let ground = match (on, r.hovered()) {
                (true, _) => face.ink,
                (false, true) => face.wash(),
                (false, false) => Color32::TRANSPARENT,
            };
            ui.painter().rect_filled(at, 4.0, ground);
            let font = FontId::proportional(14.0 * size as f32 / 100.0);
            let middle = egui::Align2::CENTER_CENTER;
            ui.painter().text(at.center(), middle, "A", font, ink);
            if r.clicked() {
                self.settings.text_percent = size;
            }
            r.on_hover_text(format!("{size} %"));
        }
    }
}

impl Held {
    /// How much of it that is.
    fn says(&self) -> String {
        let (all, name) = (grouped(self.keeps.all), &self.name);
        match self.keeps.rows >= self.keeps.all {
            true => tr!("All {all} items of {name} stay decoded", all, name),
            false => tr!(
                "{n} of the {all} items of {name} stay decoded around the window. The rest is decoded \
                 again when you go there",
                n = grouped(self.keeps.rows),
                all,
                name
            ),
        }
    }

    fn draw(&self, ui: &Ui, at: Rect) {
        let ink = look::face(ui.style()).ink;
        let most = self.keeps.columns.iter().copied().max().unwrap_or(0).max(1) as f32;
        let wide = at.width() / self.keeps.columns.len().max(1) as f32;
        let x = |t: i64| at.left() + (t as f64 / self.length.max(1) as f64) as f32 * at.width();
        let held = egui::Rangef::new(x(self.keeps.at.start), x(self.keeps.at.end));
        for (n, &count) in self.keeps.columns.iter().enumerate() {
            let left = at.left() + n as f32 * wide;
            // By the root, so that a few beside many still show.
            let tall = match count {
                0 => 1.5,
                count => ((count as f32 / most).sqrt() * (at.height() - 10.0)).max(3.0),
            };
            let bar = Rect::from_min_max(
                pos2(left, at.bottom() - 3.0 - tall),
                pos2(left + wide * 0.6, at.bottom() - 3.0),
            );
            let there = held.contains(bar.center().x);
            let ink = ink.gamma_multiply(if there { 0.85 } else { 0.22 });
            ui.painter().rect_filled(bar, 0.0, ink);
        }
        let middle = x(self.window.start.midpoint(self.window.end));
        let held = match held.span() < 6.0 {
            true => egui::Rangef::new(middle - 3.0, middle + 3.0),
            false => held,
        };
        let shape = Rect::from_x_y_ranges(held, at.y_range()).intersect(at);
        let edge = Stroke::new(1.5, ink);
        ui.painter()
            .rect_stroke(shape, 0.0, edge, StrokeKind::Inside);
    }
}

/// What a choice is drawn with, on a sheet 96 wide.
struct Pen<'a> {
    painter: &'a Painter,
    at: Rect,
}

impl Pen<'_> {
    fn line(&self, points: Vec<Pos2>, ink: Stroke) {
        let on = |p: Pos2| self.at.min + p.to_vec2();
        self.painter.line(points.into_iter().map(on).collect(), ink);
    }

    fn dots(&self, [from, to]: [f32; 2], y: f32, ink: Stroke) {
        let on = |x: f32| self.at.min + vec2(x, y);
        let shapes = egui::Shape::dotted_line(&[on(from), on(to)], ink.color, 4.0, 0.8);
        self.painter.extend(shapes);
    }

    fn words(&self, says: &str, ink: Color32) {
        let font = FontId::new(14.0, Role::Code.font().family);
        let middle = egui::Align2::CENTER_CENTER;
        self.painter.text(self.at.center(), middle, says, font, ink);
    }
}

/// A trace from one x to another that goes from `low` to `high`, or back, at each of `at`.
fn steps(at: &[f32], (from, to): (f32, f32), (low, high): (f32, f32)) -> Vec<Pos2> {
    let mut points = vec![pos2(from, low)];
    for (n, &x) in at.iter().enumerate() {
        let (was, is) = match n % 2 {
            0 => (low, high),
            _ => (high, low),
        };
        points.extend([pos2(x, was), pos2(x, is)]);
    }
    let last = points.last().map_or(low, |p| p.y);
    points.push(pos2(to, last));
    points
}

/// One of `of` choices side by side, with a picture `tall` of what it does over its `words`.
fn pick(
    ui: &mut Ui,
    (of, tall): (u8, f32),
    on: bool,
    words: &str,
    draw: impl FnOnce(&Pen<'_>, Stroke),
) -> Response {
    let wide = (WIDTH - f32::from(of - 1) * GAP) / f32::from(of);
    let (at, r) = ui.allocate_exact_size(vec2(wide, tall + 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Is::RadioButton, true, on, words));
    let face: &Face = look::face(ui.style());
    let ground = match (on, r.hovered()) {
        (true, _) => face.raised,
        (false, false) => face.surface,
        (false, true) => face.washed(face.surface),
    };
    let edge = match on {
        true => Stroke::new(2.0, face.ink),
        false => Stroke::new(1.0, face.hair),
    };
    let ink = if on { face.ink } else { face.ink_2 };
    ui.painter().rect(at, 6.0, ground, edge, StrokeKind::Inside);
    let sheet = Vec2::new(96.0, tall);
    let sheet = Rect::from_center_size(pos2(at.center().x, at.top() + 8.0 + tall / 2.0), sheet);
    let pen = Pen {
        painter: ui.painter(),
        at: sheet,
    };
    draw(&pen, Stroke::new(1.5, ink));
    let foot = pos2(at.center().x, at.bottom() - 7.0);
    let bottom = egui::Align2::CENTER_BOTTOM;
    ui.painter()
        .text(foot, bottom, words, FontId::proportional(13.0), ink);
    r
}

/// What a setting is called.
fn named(ui: &mut Ui, words: &str) {
    let ink = look::face(ui.style()).ink_2;
    ui.label(text(Role::Label, words).color(ink));
}

/// One in a row: what it is called, and what `add` lays out from the right.
fn line(ui: &mut Ui, words: &str, add: impl FnOnce(&mut Ui)) {
    let (_, at) = ui.allocate_space(vec2(WIDTH, 32.0));
    let build = |layout| UiBuilder::new().max_rect(at).layout(layout);
    let from_right = Layout::right_to_left(Align::Center);
    ui.scope_builder(build(from_right).id_salt(words), add);
    let from_left = Layout::left_to_right(Align::Center);
    ui.scope_builder(build(from_left).id_salt((words, "name")), |ui| {
        named(ui, words)
    });
}

/// `words` in the quieter ink, in as many lines as they take.
fn quiet(ui: &mut Ui, words: &str) {
    keyed(ui, [(words, false)]);
}

/// Words in the quieter ink, those that name a key as one.
fn keyed<'a>(ui: &mut Ui, says: impl IntoIterator<Item = (&'a str, bool)>) {
    let face = look::face(ui.style());
    let mut job = egui::text::LayoutJob::default();
    for (words, key) in says {
        let format = match key {
            false => TextFormat::simple(FontId::proportional(13.0), face.ink_2),
            true => TextFormat {
                background: face.hair,
                expand_bg: 2.0,
                valign: Align::Center,
                ..TextFormat::simple(FontId::new(11.0, Role::Code.font().family), face.ink)
            },
        };
        let clear = if key || !job.is_empty() { 3.0 } else { 0.0 };
        job.append(words, clear, format);
    }
    ui.add(Label::new(job).wrap());
}

/// A switch that is `on` or not.
fn toggle(ui: &mut Ui, on: &mut bool, words: &str) {
    let (at, r) = ui.allocate_exact_size(vec2(36.0, 24.0), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    r.widget_info(|| WidgetInfo::selected(Is::Switch, true, *on, words));
    let face = look::face(ui.style());
    let moves = escapement_tickwave_desktop::motion(ui.ctx());
    let to = match moves {
        true => ui.ctx().animate_bool_with_time(r.id, *on, 0.12),
        false => f32::from(u8::from(*on)),
    };
    let track = Rect::from_center_size(at.center(), vec2(36.0, 20.0));
    let (ground, thumb) = match *on {
        true => (face.ink, face.page),
        false => (face.surface, face.ink_2),
    };
    let edge = Stroke::new(1.0, if *on { face.ink } else { face.rule });
    ui.painter()
        .rect(track, 10.0, ground, edge, StrokeKind::Inside);
    let x = egui::lerp(track.left() + 10.0..=track.right() - 10.0, to);
    ui.painter()
        .circle_filled(pos2(x, track.center().y), 7.0, thumb);
}
