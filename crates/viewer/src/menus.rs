//! File, View and Help, at the start of the toolbar's row.

use eframe::egui::containers::menu::{SubMenu, SubMenuButton};
use eframe::egui::{
    self, Button, Checkbox, Context, Frame, Id, Key, OpenUrl, Popup, RadioButton, Response, Ui,
    Widget,
};
use escapement_tickwave_desktop::{FaceChoice, KeptFace};
use escapement_tickwave_egui::keys::Press;
use escapement_tickwave_egui::panel::menu_item;

use crate::annotation_edit::Elsewhere;
use crate::capture::{Capture, MERGE_UNEDITED, VIEW};
use crate::capture_list::Pressed as OfCapture;
use crate::files::{CAPTURE_SIDECAR, Shown, UNFINISHED_SIDECAR};
use crate::help::{DOCUMENTATION, Page};
use crate::keys::{self, APP};
use crate::look;
use crate::picture::Picture;
use crate::recent::{Chosen, Recent};
use crate::row::group;
use crate::side::Tab;

/// Each menu, and the letter that opens it with Alt.
const MENUS: [(&str, Key); 3] = [("File", Key::F), ("View", Key::V), ("Help", Key::H)];

/// What Add a recording… does.
const ADD: &str = "Add a capture or recording to merge with this one";
/// What Use the setup of a recording… does, and when it does nothing.
const SETUP: &str =
    "Take the channels' names and order, and the decoders, of a recording you saved";
const NO_SETUP: &str = "A capture you've just opened takes one, before you save it";
/// What As it was saved puts back, and As I had it.
const BACK: &str = "The stretch, the channels and the decoders. The notes stay";
/// Why an entry is off with nothing open, and while something opens.
pub const NOTHING_OPEN: &str = "Open a capture or a recording first";
const OPENING: &str = "Something is still opening";

/// What the toolbar, the row at the foot, or a key that does the same, was pressed for this frame.
#[derive(Default)]
pub(crate) struct Pressed {
    pub(crate) pick: bool,
    pub(crate) folder: bool,
    /// Of Open recent.
    pub(crate) recent: Option<Chosen>,
    pub(crate) address: bool,
    pub(crate) annotations: bool,
    /// Use the setup of a recording….
    pub(crate) setup: bool,
    pub(crate) add: bool,
    pub(crate) add_folder: bool,
    pub(crate) save: bool,
    /// Another way to save the notes.
    pub(crate) save_to: Option<Elsewhere>,
    /// Discard changes….
    pub(crate) discard: bool,
    pub(crate) new_window: bool,
    pub(crate) close: bool,
    /// The page of Help's window to open, or to shut.
    pub(crate) help: Option<Page>,
    pub(crate) repair: bool,
    /// Stop, while an address opens, or Cancel, while a capture converts.
    pub(crate) stop: bool,
    /// Of a converted capture's, in the row at the foot.
    pub(crate) capture: Option<OfCapture>,
}

/// What the menus act on, and why some of it can't be done now.
pub struct On<'a> {
    pub capture: Option<&'a mut Capture>,
    pub shown: Shown,
    pub face: &'a mut KeptFace,
    pub recent: &'a mut Recent,
    /// Why nothing can be asked now, where a dialog waits for its answer.
    pub asked: Option<&'static str>,
    /// Why nothing can be opened now, where nothing can.
    pub busy: Option<&'static str>,
    pub opening: bool,
}

/// The menus from frame to frame.
#[derive(Default)]
pub struct Menus {
    /// The one open, by its place.
    open: Option<usize>,
    /// What had the focus when one opened, which has it again once they are shut; and what had it
    /// last while one was open.
    back: Option<Id>,
    at: Option<Id>,
    /// Open recent, in the File menu, which is beside a menu of its own.
    recent: Option<Id>,
}

impl Menus {
    pub fn show(&mut self, ui: &mut Ui, mut on: On<'_>, pressed: &mut Pressed) {
        let ctx = ui.ctx().clone();
        let was = self.open;
        let mut k = 0;
        let buttons = group(ui, "menus", |ui| {
            MENUS.map(|(name, key)| {
                let open = was == Some(k);
                k += 1;
                let button = ui.add(look::menu(ui, name, open));
                let key = Press::Alt(key).text(&ctx);
                ctx.accesskit_node_builder(button.id, |node| {
                    node.set_keyboard_shortcut(key);
                    node.set_expanded(open);
                });
                button
            })
        });
        if let Some(k) = asked_for(&ctx, was, &buttons, self.recent) {
            let popup = Popup::default_response_id(&buttons[k]);
            match was == Some(k) {
                true => Popup::close_id(&ctx, popup),
                false => Popup::open_id(&ctx, popup),
            }
        }
        self.open = None;
        self.recent = None;
        let around = Frame::menu(ui.style()).total_margin().sum().y;
        for (k, button) in buttons.iter().enumerate() {
            // What there is under the button, which it scrolls in where that is short.
            let most = ctx.content_rect().bottom() - button.rect.bottom() - around;
            let shown = Popup::menu(button).show(|ui| {
                egui::ScrollArea::vertical()
                    .max_height(most)
                    .min_scrolled_height(most)
                    .show(ui, |ui| match k {
                        0 => {
                            if was != Some(0) {
                                on.recent.read();
                            }
                            self.recent = file(ui, &mut on, button.id, pressed);
                        }
                        1 => view(ui, &mut on),
                        _ => help(ui, pressed),
                    });
            });
            if shown.is_some() {
                self.open = Some(k);
            }
        }
        self.follow(&ctx, was, &buttons);
    }

    /// The focus on the button of a menu that opens, from where ↓ goes into it, and back where it
    /// was once none is open, unless something else has taken it.
    fn follow(&mut self, ctx: &Context, was: Option<usize>, buttons: &[Response]) {
        let focused = ctx.memory(egui::Memory::focused);
        match self.open {
            Some(k) => {
                if was.is_none() {
                    self.back = focused.filter(|id| buttons.iter().all(|b| b.id != *id));
                }
                if was != Some(k) {
                    buttons[k].request_focus();
                }
                self.at = ctx.memory(egui::Memory::focused);
            }
            None if was.is_some() => {
                if let Some(back) = self.back.take()
                    && (focused.is_none() || focused == self.at)
                {
                    ctx.memory_mut(|m| m.request_focus(back));
                }
            }
            None => {}
        }
    }
}

/// The menu asked for this frame, by its letter, or with `open` open, by ← → or the pointer moving
/// onto its button. The open one asked for again is to shut.
fn asked_for(
    ctx: &Context,
    open: Option<usize>,
    buttons: &[Response],
    recent: Option<Id>,
) -> Option<usize> {
    // On a Mac, Option and a letter type a character.
    let types = ctx.os().is_mac() && ctx.text_edit_focused();
    if !types && ctx.memory(|m| m.top_modal_layer().is_none()) {
        let letter = |&(_, key): &_| APP.take_once(ctx, keys::ANYWHERE, Press::Alt(key));
        if let Some(k) = MENUS.iter().position(letter) {
            return Some(k);
        }
    }
    let open = open?;
    let n = MENUS.len();
    // Open recent's own: → goes into its menu, and ← comes out.
    let at = ctx.memory(egui::Memory::focused);
    let entering = at.is_some() && at == recent;
    let within = recent
        .zip(at.and_then(|at| ctx.read_response(at)))
        .is_some_and(|(recent, at)| at.layer_id.id == SubMenu::id_from_widget_id(recent));
    if !within && APP.take(ctx, keys::MENU, Key::ArrowLeft) {
        return Some((open + n - 1) % n);
    }
    if !entering && APP.take(ctx, keys::MENU, Key::ArrowRight) {
        return Some((open + 1) % n);
    }
    // One that holds still over a button takes nothing from the keys.
    let moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
    let over = |b: &Response| moved && b.hovered() && !b.clicked();
    buttons.iter().position(over).filter(|&k| k != open)
}

/// An entry of a menu: its words, the key that does the same, what it does where the words don't
/// say, and why it is off, where it is. Whether it was chosen.
pub fn entry(
    ui: &mut Ui,
    words: &str,
    key: Option<Press>,
    says: Option<&str>,
    off: Option<&str>,
) -> bool {
    let mut button = Button::new(words);
    if let Some(key) = key {
        button = button.shortcut_text(key.text(ui.ctx()));
    }
    told(ui, button, says, off)
}

/// `entry`'s, whatever `item` draws it.
fn told(ui: &mut Ui, item: impl Widget, says: Option<&str>, off: Option<&str>) -> bool {
    menu_item(ui, off.is_none(), |ui: &mut Ui| {
        let entry = ui.add(item);
        if entry.gained_focus() {
            entry.scroll_to_me(None);
        }
        match off.or(says) {
            Some(words) => entry.on_hover_text(words).on_disabled_hover_text(words),
            None => entry,
        }
    })
}

/// `button` is what opens the menu. Open recent's id, where it can be opened.
fn file(ui: &mut Ui, on: &mut On<'_>, button: Id, pressed: &mut Pressed) -> Option<Id> {
    let nothing = on.capture.is_none().then_some(NOTHING_OPEN);
    let busy = on.busy;
    pressed.pick |= entry(ui, "Open…", Some(keys::OPEN), None, busy);
    let recent = recent(ui, on.recent, busy, pressed);
    pressed.folder = entry(ui, "Open a folder…", None, None, busy);
    pressed.address |= entry(ui, "Open an address…", Some(keys::ADDRESS), None, busy);
    let annotations = match on.shown {
        Shown::Capture => Some(CAPTURE_SIDECAR),
        Shown::Merge => Some(MERGE_UNEDITED),
        Shown::Unfinished => Some(UNFINISHED_SIDECAR),
        _ => nothing.or(busy),
    };
    pressed.annotations = entry(ui, "Open annotations…", None, None, annotations);
    ui.separator();
    let alone = on.capture.as_ref().and_then(|c| c.unmergeable());
    let opening = on.opening.then_some(OPENING);
    let add = nothing.or(alone).or(busy).or(opening);
    pressed.add = entry(ui, "Add a recording…", None, Some(ADD), add);
    pressed.add_folder = entry(ui, "Add an export's folder…", None, None, add);
    let shaped = matches!(on.shown, Shown::Capture);
    let setup = (!shaped).then_some(NO_SETUP).or(busy);
    let words = "Use the setup of a recording…";
    pressed.setup = entry(ui, words, None, Some(SETUP), setup);
    ui.separator();
    let saves = on.capture.as_mut().map(|capture| {
        capture.read_notes(ui.ctx());
        (capture.to_save().err(), capture.uncopied())
    });
    let (save, copy) = saves.map_or((nothing, nothing), |(save, copy)| {
        (save.or(on.asked), copy.or(on.asked))
    });
    pressed.save |= entry(ui, "Save", Some(keys::SAVE), None, save);
    if entry(ui, "Save the sidecar on its own…", None, None, copy) {
        pressed.save_to = Some(Elsewhere::Sidecar);
    }
    let words = "Save a copy of the recording with the notes…";
    if entry(ui, words, None, None, copy) {
        pressed.save_to = Some(Elsewhere::Copy);
    }
    let picture = on.capture.as_ref().and_then(|c| c.unpictured());
    if entry(ui, "Save a picture…", None, None, nothing.or(picture))
        && let Some(capture) = &mut on.capture
    {
        capture.picture = Picture::Asked;
    }
    let export = on.capture.as_ref().and_then(|c| c.unexported());
    if entry(ui, "Export…", None, None, nothing.or(export))
        && let Some(capture) = &mut on.capture
    {
        capture.exporting = Some(capture.export_form(button));
    }
    ui.separator();
    let back = on.capture.as_ref().map(|c| c.back_entry());
    let (words, off) = back.unwrap_or(("As it was saved", nothing));
    if entry(ui, words, None, Some(BACK), off)
        && let Some(capture) = &mut on.capture
    {
        capture.go_back(ui.ctx());
    }
    ui.separator();
    pressed.new_window |= entry(ui, "New window", Some(keys::NEW), None, None);
    pressed.close |= entry(ui, "Close the window", Some(keys::CLOSE), None, None);
    recent
}

/// Open recent, and the list beside it.
fn recent(ui: &mut Ui, list: &Recent, busy: Option<&str>, pressed: &mut Pressed) -> Option<Id> {
    let button = Button::new("Open recent").right_text(SubMenuButton::arrow_atom(None));
    let none = list.is_empty().then_some("Nothing has been opened yet");
    if let Some(off) = busy.or(none) {
        told(ui, button, None, Some(off));
        return None;
    }
    let (button, _) = SubMenuButton::from_button(button).ui(ui, |ui| {
        let around = Frame::menu(ui.style()).total_margin().sum().y;
        let most = ui.ctx().content_rect().height() - around;
        egui::ScrollArea::vertical()
            .max_height(most)
            .min_scrolled_height(most)
            .show(ui, |ui| {
                pressed.recent = list.entries(ui, |ui, words, says| {
                    entry(ui, words, None, Some(says), None)
                });
            });
    });
    if button.gained_focus() {
        button.scroll_to_me(None);
    }
    Some(button.id)
}

fn view(ui: &mut Ui, on: &mut On<'_>) {
    let nothing = on.capture.is_none().then_some(NOTHING_OPEN);
    let entries = on.capture.as_ref().map_or(VIEW, |c| c.view_entries());
    // Each does what its key does on the focused plot, which the graph takes as it draws.
    for (words, key) in entries {
        if entry(ui, words, Some(Press::Key(key)), None, nothing)
            && let Some(capture) = &mut on.capture
        {
            capture.press = Some(key);
        }
    }
    ui.separator();
    let mut fitted = on.capture.as_ref().is_some_and(|c| c.fitted());
    let item = Checkbox::new(&mut fitted, "Keep values fitted");
    if told(ui, item, None, nothing)
        && let Some(capture) = &mut on.capture
    {
        capture.keep_fitted(fitted);
    }
    ui.separator();
    for tab in Tab::ALL {
        let mut open = on.capture.as_ref().is_some_and(|c| c.tab() == Some(tab));
        let item = Checkbox::new(&mut open, tab.words());
        if told(ui, item, None, nothing)
            && let Some(capture) = &mut on.capture
        {
            capture.press_tab(tab);
        }
    }
    ui.separator();
    let worn = on.face.choice();
    for (choice, words) in FaceChoice::ALL {
        if told(ui, RadioButton::new(choice == worn, words), None, None) {
            on.face.choose(choice);
        }
    }
}

fn help(ui: &mut Ui, pressed: &mut Pressed) {
    if entry(ui, "Keys", Some(keys::EVERY), None, None) {
        pressed.help = Some(Page::Keys);
    }
    let says = format!("Opens {DOCUMENTATION} in your browser");
    if entry(ui, "The documentation", None, Some(&says), None) {
        ui.ctx().open_url(OpenUrl::new_tab(DOCUMENTATION));
    }
    ui.separator();
    if entry(ui, "About tickwave", None, None, None) {
        pressed.help = Some(Page::About);
    }
}
