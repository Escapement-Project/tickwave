//! Save, at the corner's right end while something isn't saved, with the other ways to save and to
//! discard behind its ▾; and what became of the last one.

use eframe::egui::{
    Align, Id, Label, Layout, Popup, PopupCloseBehavior, Rect, RichText, Ui, UiBuilder,
};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::decoded;
use crate::annotation_edit::Elsewhere;
use crate::capture::{Capture, Offer};
use crate::command::Command;
use crate::folders::filename;
use crate::row::entry;
use crate::split::Size;
use crate::{keys, lines};

/// The least width of its place, which a recording keeps for it whatever stands there.
const WIDE: f32 = 68.0;
const SAVE: Size = Size {
    tall: 28.0,
    words: 13.0,
    pad: 9.0,
    more: 22.0,
    arrow: 12.0,
    edged: false,
};
/// The room right of what became of it.
const AFTER: f32 = 6.0;
const WAYS: Marked = tr_mark!("More ways to save, and to discard");
const ALONE: Marked = tr_mark!("In a sidecar's file, with how the recording opens");
/// The tick for the notes of agents in what is written elsewhere, here and on Send's sheet.
pub const AGENTS_TOO: Marked = tr_mark!("Agents' notes too");
const KEPT: Marked = tr_mark!("In what these two write: Save itself always keeps them");

/// What stands in its place.
pub enum Stands {
    Nothing,
    /// Save, of a recording's changes or of what makes a recording.
    Save {
        changes: bool,
        says: String,
        off: Option<Marked>,
    },
    /// What the last one wrote.
    Saved(String),
}

impl Stands {
    /// What stands there for `capture`; `asked` is why nothing can be asked of the reader now.
    pub fn of(capture: &Capture, asked: Option<Marked>) -> Self {
        let making = capture.stage.shaping();
        if making.is_none() && !capture.editing_changed() {
            return capture.saved().map_or(Self::Nothing, Self::Saved);
        }
        let says = match (making, capture.stage.reworked()) {
            (Some(shaping), _) => tr!("Save {file}", file = shaping.recording()),
            (None, Some(reworked)) => {
                let name = filename(reworked.makes().file());
                tr!(
                    "Save {file} with its channels, its notes and how it opens",
                    file = name
                )
            }
            (None, None) => capture.saves_to(),
        };
        Self::Save {
            changes: making.is_none(),
            says,
            off: capture.to_save().err().or(asked),
        }
    }

    /// How much of the corner's right end it has: what isn't a recording yet has no other ways to
    /// save.
    pub fn wide(&self, ui: &Ui) -> f32 {
        let said = SAVE.wide(ui, tr!("Saved")) - 2.0 * SAVE.pad + AFTER;
        let wide = WIDE.max(SAVE.wide(ui, tr!("Save")) + SAVE.more).max(said);
        match self {
            Self::Save { changes: false, .. } => wide - SAVE.more,
            _ => wide,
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
    (capture, stands, asked): (&mut Capture, &Stands, Option<Marked>),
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
            let said = RichText::new(tr!("Saved")).size(SAVE.words).color(p.ink_2);
            let said = ui.new_child(build).add(Label::new(said));
            lines::live(ui, said.id);
            said.on_hover_text(words);
        }
        Stands::Save { changes, says, off } => {
            let mut left = at;
            if *changes {
                let more = at.with_min_x(at.right() - SAVE.more);
                left.max.x = more.left();
                ways(ui, p, (ids[1], more), (capture, asked), pressed);
            }
            let ui = &mut ui.new_child(UiBuilder::new().max_rect(left));
            if off.is_some() {
                ui.disable();
            }
            left.min.x = left.right() - SAVE.wide(ui, tr!("Save"));
            let save = SAVE.button(ui, p, (ids[0], left), tr!("Save"), *changes);
            let keyed = format!("{says} ({})", keys::SAVE.text(ui.ctx()));
            let told = off.map_or(says.as_str(), |why| of(why));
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

/// The ▾ after it, and the menu that opens.
fn ways(
    ui: &mut Ui,
    p: &Palette,
    (id, at): (Id, Rect),
    (capture, asked): (&mut Capture, Option<Marked>),
    pressed: &mut Vec<Command>,
) {
    let more = SAVE.arrow(ui, p, (id, at), of(WAYS));
    let menu = Popup::menu(&more).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let open = menu.show(|ui| way(ui, capture, asked));
    ui.ctx()
        .accesskit_node_builder(id, |n| n.set_expanded(open.is_some()));
    if let Some(chosen) = open.and_then(|shown| shown.inner) {
        // The entry goes, and the focus would with it.
        more.request_focus();
        pressed.push(chosen);
    }
    more.on_hover_text(of(WAYS));
}

/// What the menu holds, and the one chosen. The ticks leave the menu open.
fn way(ui: &mut Ui, capture: &mut Capture, asked: Option<Marked>) -> Option<Command> {
    // What discards them and what saves them elsewhere need them read.
    capture.read_notes(ui.ctx());
    let mut chosen = None;
    let off = capture.off(Offer::Discard).or(asked);
    if entry(ui, tr!("Discard the changes"), None, None, off.map(of)) {
        chosen = Some(Command::Discard);
    }
    let off = capture.off(Offer::CopyNotes).or(asked);
    let ways = [
        (
            tr!("Save the notes and decoders on their own…"),
            Some(of(ALONE)),
            Elsewhere::Sidecar,
        ),
        (
            tr!("Save a copy of the recording with the notes…"),
            None,
            Elsewhere::Copy,
        ),
    ];
    // A sidecar goes beside a recording's file, and no file has this one.
    let alone = usize::from(capture.stage.reworked().is_some());
    for (words, says, to) in ways.into_iter().skip(alone) {
        if entry(ui, words, None, says, off.map(of)) {
            chosen = Some(Command::Save(Some(to)));
        }
    }
    let (agents, decoded) = (capture.agents_too(), capture.decoded_too());
    if agents.is_some() || decoded.is_some() {
        ui.scope(|ui| {
            // A menu's own takes the edges off, and with them the box while there is no tick in it.
            ui.visuals_mut().widgets = ui.ctx().global_style().visuals.widgets.clone();
            if let Some(mut too) = agents
                && (ui
                    .checkbox(&mut too, of(AGENTS_TOO))
                    .on_hover_text(of(KEPT)))
                .changed()
            {
                capture.set_agents_too(too);
            }
            decoded::tick(ui, capture);
        });
    }
    chosen
}
