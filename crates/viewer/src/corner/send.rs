//! What Send drops down: the recording by a link and as its file, each with what goes along, and what
//! shows the window on screen in a page.

use eframe::egui::{
    Align, Color32, Context, CornerRadius, FontId, Label, Layout, Painter, Pos2, Rect, Response,
    RichText, Role, Sense, Shape, Stroke, StrokeKind, TextWrapMode, Ui, Vec2, WidgetInfo,
    WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::{self, Mark, ROOM};
use escapement_tickwave_egui::sheet::{Entry, Sheet, Stands, group};

use super::save::AGENTS_TOO;
use super::{Dropped, lane, titled};
use crate::annotation_edit::Elsewhere;
use crate::capture::sending::{Along, Linked};
use crate::capture::{Capture, Offer, UNREAD};
use crate::command::Command;
use crate::look;

const WIDE: f32 = 452.0;
/// Between the link and the file, and between what is said of each.
const ACROSS: f32 = 12.0;
const DOWN: f32 = 5.0;
/// A drawing's height, the room round what it draws, and what that is drawn on.
const TALL: f32 = 74.0;
const ROUND: f32 = 8.0;
const DRAWN: Vec2 = vec2(120.0, 44.0);
const TEXT: f32 = 14.0;
const QUIET: f32 = 13.5;
const BUTTON: f32 = 31.0;
const PAD: f32 = 12.0;
const APART: f32 = 7.0;
/// How long it says that it has copied, in seconds.
const SAID: f64 = 2.0;

const LINK: &str = "A link to this window";
const NO_LINK: &str = "Files from this computer can't be shared by link.";
const COPY: [&str; 2] = ["Copy the link", "Copied"];
const SAVE: &str = "Save the file";

/// What it keeps from frame to frame: when the link was copied, in input time.
#[derive(Default)]
pub struct Sending {
    copied: Option<f64>,
}

impl Sending {
    /// Shows it while `open`, under its button `by`. `asked` is why nothing can be asked of the reader
    /// now.
    pub fn show(
        &mut self,
        ctx: &Context,
        p: &Palette,
        (by, open): (&Response, &mut bool),
        (capture, asked): (&mut Capture, Option<&'static str>),
        pressed: &mut Vec<Command>,
    ) {
        let sheet = Sheet::new(Dropped::Send.id(), by, titled(lane::SEND));
        let sheet = sheet.stands(by.rect, Stands::Under).wide(WIDE);
        sheet.show(ctx, p, open, |ui| {
            // What the file takes along needs them read.
            capture.read_notes(ctx);
            let linked = capture.linked();
            let off = capture.off(Offer::CopyNotes);
            let along = capture.along().filter(|_| off.is_none());
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = vec2(ACROSS, DOWN);
                ui.columns(2, |ui| {
                    ragged(&mut ui[0], |ui| by_link(ui, p, linked.as_ref()));
                    let name = capture.name();
                    ragged(&mut ui[1], |ui| {
                        as_file(ui, p, &name, along.as_ref(), off);
                        if along.is_some()
                            && let Some(mut too) = capture.agents_too()
                            && ui.checkbox(&mut too, AGENTS_TOO).changed()
                        {
                            capture.set_agents_too(too);
                        }
                    });
                });
                ui.columns(2, |ui| {
                    if let Some(linked) = &linked {
                        ragged(&mut ui[0], |ui| self.copies(ui, p, &linked.to));
                    }
                    ragged(&mut ui[1], |ui| {
                        let save = (Mark::File, SAVE, 0.0);
                        if button(ui, p, save, (true, off.or(asked))).clicked() {
                            pressed.push(Command::Save(Some(Elsewhere::Copy)));
                            ui.close();
                        }
                    });
                });
            });
            group(ui, p, |ui| in_a_page(ui, p, capture));
        });
    }

    /// The button that copies the link `to` what the window shows, which says so once it has.
    fn copies(&mut self, ui: &mut Ui, p: &Palette, to: &str) {
        let now = ui.input(|i| i.time);
        let left = self
            .copied
            .map(|at| at + SAID - now)
            .filter(|&left| left > 0.0);
        let font = FontId::new(TEXT, desktop::Role::Body.font().family);
        let wide = COPY.map(|words| crate::lines::text_width(ui, words, &font));
        let (mark, words) = match left {
            Some(left) => {
                ui.request_repaint_after_secs(left as f32);
                (Mark::Done, COPY[1])
            }
            None => (Mark::Link, COPY[0]),
        };
        let copies = (mark, words, wide[0].max(wide[1]));
        if button(ui, p, copies, (false, None)).clicked() {
            ui.ctx().copy_text(to.to_owned());
            self.copied = Some(now);
            ui.request_repaint();
        }
    }
}

/// What a column holds at its left and as wide as it is, where the column would stretch each to its own
/// width.
fn ragged(ui: &mut Ui, adds: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::top_down(Align::LEFT), adds);
}

fn by_link(ui: &mut Ui, p: &Palette, linked: Option<&Linked>) {
    let goes = match linked {
        None => Goes::Not,
        Some(linked) if linked.without.is_some() => Goes::Without,
        Some(_) => Goes::Whole,
    };
    drawing(ui, p, |d| link_drawn(d, p, goes));
    ui.add(Label::new(strong(LINK)).wrap());
    match linked {
        None => said(ui, NO_LINK),
        Some(linked) => {
            let to = RichText::new(&linked.to).size(TEXT).color(p.ink_2);
            ui.add(Label::new(to).truncate());
            if let Some(without) = &linked.without {
                said(ui, without);
            }
        }
    }
}

/// The file `name`, and what goes along with it, or why it can't be saved now.
fn as_file(ui: &mut Ui, p: &Palette, name: &str, along: Option<&Along>, off: Option<&str>) {
    let any = along.is_some_and(|along| along.any);
    drawing(ui, p, |d| file_drawn(d, p, any));
    ui.add(Label::new(strong(name)).wrap());
    let says = match (along, off) {
        (Some(along), _) => along.says.as_str(),
        // For the moment that takes, its line stays empty.
        (None, None | Some(UNREAD)) => "",
        (None, Some(off)) => off,
    };
    said(ui, says);
}

/// What shows the window on screen in a page, or on tickwave's own.
fn in_a_page(ui: &mut Ui, p: &Palette, capture: &mut Capture) {
    let copy = Entry::new(Mark::Copy, "Copy for a page").says(capture.page_without());
    if copy.off(capture.off(Offer::Cite)).show(ui, p) {
        ui.ctx().copy_text(capture.page_view(capture.in_view()));
    }
    let browser = capture.to_browser();
    let (off, without) = match &browser {
        Ok(to) => (None, to.without),
        Err(why) => (Some(*why), None),
    };
    let open = Entry::new(Mark::Eye, "Open in the browser").says(without);
    if open.off(off).show(ui, p)
        && let Ok(to) = browser
    {
        capture.browse(ui.ctx(), to.way);
    }
}

fn strong(words: &str) -> RichText {
    let font = desktop::Role::Instruction.font().family;
    RichText::new(words).font(FontId::new(TEXT, font))
}

fn said(ui: &mut Ui, words: &str) {
    ui.add(Label::new(RichText::new(words).size(QUIET).weak()).wrap());
}

/// A button of `mark` and `words`, with room for words as `wide`: `filled` with ink, or in an edge.
/// Where it is `off`, that is on its hover.
fn button(
    ui: &mut Ui,
    p: &Palette,
    (mark, words, wide): (Mark, &str, f32),
    (filled, off): (bool, Option<&str>),
) -> Response {
    ui.scope(|ui| {
        if off.is_some() {
            ui.disable();
        }
        let ink = match filled {
            true => look::face(ui.style()).page,
            false => p.ink,
        };
        let font = FontId::new(TEXT, desktop::Role::Body.font().family);
        let set = WidgetText::from(words).into_galley(
            ui,
            Some(TextWrapMode::Extend),
            f32::INFINITY,
            font,
        );
        let across = 2.0 * PAD + ROOM + APART + set.size().x.max(wide).ceil();
        let (at, r) = ui.allocate_exact_size(vec2(across, BUTTON), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, off.is_none(), words));
        let lit = r.hovered() || r.is_pointer_button_down_on();
        let (fill, edge) = match (filled, lit) {
            (true, false) => (p.ink, p.ink),
            (true, true) => (p.ink_2, p.ink_2),
            (false, false) => (Color32::TRANSPARENT, p.rule),
            (false, true) => (p.wash, p.rule),
        };
        let round = CornerRadius::same(6);
        let edge = Stroke::new(1.0, edge);
        ui.painter().rect(at, round, fill, edge, StrokeKind::Inside);
        let middle = at.center().y;
        let mark_at = pos2(at.left() + PAD + ROOM / 2.0, middle);
        icons::draw(ui.painter(), mark, mark_at, ink);
        let left = at.left() + PAD + ROOM + APART;
        ui.painter()
            .galley(pos2(left, middle - set.size().y / 2.0), set, ink);
        match off {
            Some(off) => r.on_disabled_hover_text(off),
            None => r,
        }
    })
    .inner
}

/// What of the window a link takes along.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Goes {
    Whole,
    /// All but what the reader has added.
    Without,
    /// There is no link.
    Not,
}

/// Where a drawing in `DRAWN` lies.
struct Drawing<'a> {
    painter: &'a Painter,
    from: Pos2,
    scale: f32,
}

impl Drawing<'_> {
    fn at(&self, [x, y]: [f32; 2]) -> Pos2 {
        self.from + self.scale * vec2(x, y)
    }

    fn line(&self, points: &[[f32; 2]], wide: f32, ink: Color32) {
        let on = points.iter().map(|&at| self.at(at)).collect();
        let stroke = Stroke::new(self.scale * wide, ink);
        self.painter.add(Shape::line(on, stroke));
    }
}

/// How strong what a drawing is of is drawn, and what is said of it.
const THIN: f32 = 1.3;
const STRONG: f32 = 1.8;

/// The recording's wave, as the link's drawing has it and the file's.
const WINDOWED: [[f32; 2]; 18] = [
    [4.0, 30.0],
    [18.0, 30.0],
    [18.0, 21.0],
    [26.0, 21.0],
    [26.0, 30.0],
    [38.0, 30.0],
    [38.0, 21.0],
    [44.0, 21.0],
    [44.0, 30.0],
    [66.0, 30.0],
    [66.0, 21.0],
    [75.0, 21.0],
    [75.0, 30.0],
    [87.0, 30.0],
    [87.0, 21.0],
    [94.0, 21.0],
    [94.0, 30.0],
    [116.0, 30.0],
];
const FILED: [[f32; 2]; 14] = [
    [30.0, 34.0],
    [40.0, 34.0],
    [40.0, 26.0],
    [47.0, 26.0],
    [47.0, 34.0],
    [57.0, 34.0],
    [57.0, 26.0],
    [63.0, 26.0],
    [63.0, 34.0],
    [78.0, 34.0],
    [78.0, 26.0],
    [86.0, 26.0],
    [86.0, 34.0],
    [91.0, 34.0],
];

/// Lays a drawing out that `draws`, as wide as there is room.
fn drawing(ui: &mut Ui, p: &Palette, draws: impl FnOnce(&Drawing<'_>)) {
    let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), TALL), Sense::hover());
    ui.painter().rect_filled(at, 5.0, p.surface);
    let room = at.shrink(ROUND);
    let scale = (room.width() / DRAWN.x).min(room.height() / DRAWN.y);
    draws(&Drawing {
        painter: ui.painter(),
        from: room.center() - scale * DRAWN / 2.0,
        scale,
    });
}

/// A wave with the window over it, and over that a note left behind, or the whole struck out.
fn link_drawn(d: &Drawing<'_>, p: &Palette, goes: Goes) {
    d.line(&WINDOWED, THIN, p.ink_2);
    let window = Rect::from_min_max(d.at([42.0, 11.0]), d.at([72.0, 37.0]));
    let edge = Stroke::new(d.scale * STRONG, p.ink);
    let round = 2.5 * d.scale;
    d.painter
        .rect(window, round, p.wash, edge, StrokeKind::Middle);
    match goes {
        Goes::Whole => {}
        Goes::Without => {
            d.line(
                &[[48.0, 8.0], [48.0, 4.0], [66.0, 4.0], [66.0, 8.0]],
                STRONG,
                p.rule,
            );
            d.line(&[[52.5, 1.5], [61.5, 10.5]], STRONG, p.ink);
            d.line(&[[61.5, 1.5], [52.5, 10.5]], STRONG, p.ink);
        }
        Goes::Not => d.line(&[[12.0, 40.0], [108.0, 4.0]], STRONG, p.ink),
    }
}

/// A sheet of paper with a wave on it, and over that notes where any go `along`.
fn file_drawn(d: &Drawing<'_>, p: &Palette, along: bool) {
    let paper = [
        [22.0, 2.0],
        [84.0, 2.0],
        [98.0, 13.0],
        [98.0, 42.0],
        [22.0, 42.0],
    ];
    let paper = paper.iter().map(|&at| d.at(at)).collect();
    let edge = Stroke::new(d.scale * THIN, p.rule);
    d.painter.add(Shape::convex_polygon(paper, p.raised, edge));
    d.line(&FILED, THIN, p.ink_2);
    if along {
        d.line(
            &[[34.0, 19.0], [34.0, 15.0], [50.0, 15.0], [50.0, 19.0]],
            STRONG,
            p.ink,
        );
        d.line(
            &[[58.0, 19.0], [58.0, 15.0], [80.0, 15.0], [80.0, 19.0]],
            STRONG,
            p.ink,
        );
    }
}
