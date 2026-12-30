//! Save, at the corner's right end while something isn't saved, with the other ways to save and to
//! discard behind its ▾; and what became of the last one.

use eframe::egui::{
    Align, CornerRadius, FontId, Id, Label, Layout, Popup, PopupCloseBehavior, Rect, Response,
    RichText, Role, Sense, Ui, UiBuilder, WidgetInfo, WidgetText, pos2, vec2,
};
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_egui::Palette;
use escapement_tickwave_egui::icons::{self, Mark};

use crate::annotation_edit::Elsewhere;
use crate::capture::{Capture, Offer};
use crate::command::Command;
use crate::folders::filename;
use crate::row::entry;
use crate::{keys, lines, look};

/// The width of its place, which a recording keeps for it whatever stands there.
const WIDE: f32 = 68.0;
const TALL: f32 = 28.0;
const WORDS: f32 = 13.0;
/// The room at the sides of its word, and right of what became of it.
const PAD: f32 = 9.0;
const AFTER: f32 = 6.0;
/// How wide its ▾ is.
const MORE: f32 = 22.0;
const ARROW: f32 = 12.0;
const ROUND: u8 = 6;
const WAYS: &str = "More ways to save, and to discard";
const ALONE: &str = "In a sidecar's file, with how the recording opens";
/// The tick for the notes of agents in what is written elsewhere, here and on Send's sheet.
pub const AGENTS_TOO: &str = "Agents' notes too";
const KEPT: &str = "In what these two write: Save itself always keeps them";

/// What stands in its place.
pub enum Stands {
    Nothing,
    /// Save, of a recording's changes or of what makes a recording.
    Save {
        changes: bool,
        says: String,
        off: Option<&'static str>,
    },
    /// What the last one wrote.
    Saved(String),
}

impl Stands {
    /// What stands there for `capture`; `asked` is why nothing can be asked of the reader now.
    pub fn of(capture: &Capture, asked: Option<&'static str>) -> Self {
        let making = capture.stage.shaping();
        if making.is_none() && !capture.editing_changed() {
            return capture.saved().map_or(Self::Nothing, Self::Saved);
        }
        let says = match (making, capture.stage.reworked()) {
            (Some(shaping), _) => format!("Save {}", shaping.recording()),
            (None, Some(reworked)) => {
                let name = filename(reworked.makes().file());
                format!("Save {name} with its channels, its notes and how it opens")
            }
            (None, None) => {
                let to = capture.saves_to();
                format!("Save the notes, the decoders and how it opens {to}")
            }
        };
        Self::Save {
            changes: making.is_none(),
            says,
            off: capture.to_save().err().or(asked),
        }
    }

    /// How much of the corner's right end it has: what isn't a recording yet has no other ways to
    /// save.
    pub fn wide(&self) -> f32 {
        match self {
            Self::Save { changes: false, .. } => WIDE - MORE,
            _ => WIDE,
        }
    }

    /// Whether a recording has changes that aren't saved.
    pub fn changes(&self) -> bool {
        matches!(self, Self::Save { changes: true, .. })
    }
}

/// Lays `stands` out at the right end of `at`. Whether the focus was on what isn't there to press any
/// more.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    at: Rect,
    (capture, stands, asked): (&mut Capture, &Stands, Option<&'static str>),
    pressed: &mut Vec<Command>,
) -> bool {
    let ids = ["save", "more ways to save"].map(|salt| ui.scope_id().with(salt));
    // Before they are laid out: one drawn off lets go of it.
    let focus = ui.memory(|m| m.focused());
    let mut there = [false; 2];
    match stands {
        Stands::Nothing => {}
        Stands::Saved(words) => {
            let from_right = Layout::right_to_left(Align::Center);
            let place = at.with_max_x(at.right() - AFTER);
            let build = UiBuilder::new().max_rect(place).layout(from_right);
            let said = RichText::new("Saved").size(WORDS).color(p.ink_2);
            let said = ui.new_child(build).add(Label::new(said));
            lines::live(ui, said.id);
            said.on_hover_text(words);
        }
        Stands::Save { changes, says, off } => {
            let mut left = at;
            if *changes {
                let more = at.with_min_x(at.right() - MORE);
                left.max.x = more.left();
                ways(ui, p, (ids[1], more), (capture, asked), pressed);
            }
            let ui = &mut ui.new_child(UiBuilder::new().max_rect(left));
            if off.is_some() {
                ui.disable();
            }
            let save = save(ui, p, (ids[0], left), *changes);
            let keyed = format!("{says} ({})", keys::SAVE.text(ui.ctx()));
            let told = off.unwrap_or(says);
            ui.ctx()
                .accesskit_node_builder(save.id, |n| n.set_description(told));
            let save = save.on_hover_text(keyed).on_disabled_hover_text(told);
            if save.clicked() {
                pressed.push(Command::Save(None));
            }
            there = [off.is_none(), *changes];
        }
    }
    (ids.iter().zip(there)).any(|(&id, there)| !there && focus == Some(id))
}

/// Save itself, at the right end of `at`, with its ▾ to come after it where it is `joined`.
fn save(ui: &mut Ui, p: &Palette, (id, at): (Id, Rect), joined: bool) -> Response {
    let page = look::face(ui.style()).page;
    let font = FontId::new(WORDS, desktop::Role::Body.font().family);
    let words = WidgetText::from(RichText::new("Save").font(font.clone()).color(page));
    let words = words.into_galley(ui, None, f32::INFINITY, font);
    let wide = (words.size().x + 2.0 * PAD).round();
    let at = at.with_min_x(at.right() - wide);
    let round = CornerRadius::same(ROUND);
    let round = match joined {
        true => CornerRadius {
            ne: 0,
            se: 0,
            ..round
        },
        false => round,
    };
    let r = part(ui, p, (id, at, round), "Save");
    let corner = at.center() - words.size() / 2.0;
    ui.painter().galley(corner, words, page);
    r
}

/// The ▾ after it, and the menu that opens.
fn ways(
    ui: &mut Ui,
    p: &Palette,
    (id, at): (Id, Rect),
    (capture, asked): (&mut Capture, Option<&'static str>),
    pressed: &mut Vec<Command>,
) {
    let round = CornerRadius {
        ne: ROUND,
        se: ROUND,
        ..CornerRadius::ZERO
    };
    let more = part(ui, p, (id, at, round), WAYS);
    let page = look::face(ui.style()).page;
    let (painter, edge) = (ui.painter(), at.left() + 0.5);
    painter.vline(edge, at.y_range(), (1.0, page));
    let middle = pos2(at.center().x + 0.5, at.center().y);
    icons::sized(painter, (Mark::Down, ARROW), middle, page);
    let menu = Popup::menu(&more).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let open = menu.show(|ui| way(ui, capture, asked));
    ui.ctx()
        .accesskit_node_builder(id, |n| n.set_expanded(open.is_some()));
    if let Some(chosen) = open.and_then(|shown| shown.inner) {
        // The entry goes, and the focus would with it.
        more.request_focus();
        pressed.push(chosen);
    }
    more.on_hover_text(WAYS);
}

/// What the menu holds, and the one chosen. The tick is for the two over it, and leaves the menu open.
fn way(ui: &mut Ui, capture: &mut Capture, asked: Option<&'static str>) -> Option<Command> {
    // What discards them and what saves them elsewhere need them read.
    capture.read_notes(ui.ctx());
    let mut chosen = None;
    let off = capture.off(Offer::Discard).or(asked);
    if entry(ui, "Discard the changes", None, None, off) {
        chosen = Some(Command::Discard);
    }
    let off = capture.off(Offer::CopyNotes).or(asked);
    let ways = [
        (
            "Save the notes and decoders on their own…",
            Some(ALONE),
            Elsewhere::Sidecar,
        ),
        (
            "Save a copy of the recording with the notes…",
            None,
            Elsewhere::Copy,
        ),
    ];
    // A sidecar goes beside a recording's file, and no file has this one.
    let alone = usize::from(capture.stage.reworked().is_some());
    for (words, says, to) in ways.into_iter().skip(alone) {
        if entry(ui, words, None, says, off) {
            chosen = Some(Command::Save(Some(to)));
        }
    }
    if let Some(mut too) = capture.agents_too() {
        let tick = |ui: &mut Ui| {
            // A menu's own takes the edges off, and with them the box while there is no tick in it.
            ui.visuals_mut().widgets = ui.ctx().global_style().visuals.widgets.clone();
            ui.checkbox(&mut too, AGENTS_TOO).on_hover_text(KEPT)
        };
        if ui.scope(tick).inner.changed() {
            capture.set_agents_too(too);
        }
    }
    chosen
}

/// One part of it: a button filled with ink at `at`.
fn part(ui: &Ui, p: &Palette, (id, at, round): (Id, Rect, CornerRadius), name: &str) -> Response {
    let at = Rect::from_center_size(at.center(), vec2(at.width(), TALL));
    let r = ui.interact(at, id, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let lit = ui.is_enabled() && (r.hovered() || r.is_pointer_button_down_on());
    let fill = if lit { p.ink_2 } else { p.ink };
    ui.painter().rect_filled(at, round, fill);
    r
}
