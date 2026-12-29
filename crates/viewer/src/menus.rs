//! File, View and Help, at the start of the toolbar's row.

use eframe::egui::containers::menu::{SubMenu, SubMenuButton};
use eframe::egui::{
    self, Button, Checkbox, Context, Frame, Id, Key, OpenUrl, Popup, RadioButton, Response, Ui,
};
use escapement_tickwave_desktop::{FaceChoice, KeptFace};
use escapement_tickwave_egui::keys::Press;

use crate::annotation_edit::Elsewhere;
use crate::capture::{AS_SAVED, Capture, NO_SETUP, Offer, VIEW};
use crate::command::{Command, Next};
use crate::help::{DOCUMENTATION, Page};
use crate::keys::{self, APP};
use crate::look;
use crate::picture::Picture;
use crate::recent::Recent;
use crate::row::{entry, group, told};
use crate::side::Tab;
use crate::tabs::Do;

/// Each menu, and the letter that opens it with Alt.
const MENUS: [(&str, Key); 3] = [("File", Key::F), ("View", Key::V), ("Help", Key::H)];

/// What Add a recording to this one… does.
const ADD: &str = "Add a capture or recording to merge with this one";
/// What Take names and decoders from a recording… does.
const SETUP: &str =
    "Take the channels' names and order, and the decoders, of a recording you saved";
/// What the entries of `Capture::back_words` put back.
const BACK: &str = "The stretch you see, the channels and the decoders. Your notes stay";
/// Why an entry is off with nothing open, and while something opens.
pub const NOTHING_OPEN: &str = "Open a capture or a recording first";
const OPENING: &str = "Something is still opening";

/// What the menus act on, and why some of it can't be done now.
pub struct On<'a> {
    pub capture: Option<&'a mut Capture>,
    pub face: &'a mut KeptFace,
    pub recent: &'a mut Recent,
    /// Why nothing can be asked now, where a dialog waits for its answer.
    pub asked: Option<&'static str>,
    /// Why nothing can be opened now, where nothing can.
    pub busy: Option<&'static str>,
    pub opening: bool,
    /// The place of the tab it's in.
    pub at: usize,
}

impl On<'_> {
    /// Why `offer` can't be done now, where it can't.
    fn off(&self, offer: Offer) -> Option<&'static str> {
        (self.capture.as_ref()).map_or(Some(NOTHING_OPEN), |c| c.off(offer))
    }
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
    pub fn show(&mut self, ui: &mut Ui, mut on: On<'_>, pressed: &mut Vec<Command>) {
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

/// `button` is what opens the menu. Open recent's id, where it can be opened.
fn file(ui: &mut Ui, on: &mut On<'_>, button: Id, pressed: &mut Vec<Command>) -> Option<Id> {
    let busy = on.busy;
    if entry(ui, "Open…", Some(keys::OPEN), None, busy) {
        pressed.push(Command::Open(Next::Pick));
    }
    let recent = recent(ui, on.recent, busy, pressed);
    if entry(ui, "Open a folder…", None, None, busy) {
        pressed.push(Command::Open(Next::Folder));
    }
    if entry(ui, "Open an address…", Some(keys::ADDRESS), None, busy) {
        pressed.push(Command::Address);
    }
    let annotations = on.off(Offer::OpenNotes).or(busy);
    if entry(ui, "Open annotations from a file…", None, None, annotations) {
        pressed.push(Command::Open(Next::Annotations));
    }
    ui.separator();
    let opening = on.opening.then_some(OPENING);
    let add = on.off(Offer::Add).or(busy).or(opening);
    if entry(ui, "Add a recording to this one…", None, Some(ADD), add) {
        pressed.push(Command::Open(Next::Add { folder: false }));
    }
    if entry(ui, "Add a Logic 2 export to this one…", None, None, add) {
        pressed.push(Command::Open(Next::Add { folder: true }));
    }
    let setup = (on.capture.as_ref()).map_or(Some(NO_SETUP), |c| c.off(Offer::SetUp));
    let words = "Take names and decoders from a recording…";
    if entry(ui, words, None, Some(SETUP), setup.or(busy)) {
        pressed.push(Command::Setup);
    }
    ui.separator();
    saves(ui, on, button, pressed);
    ui.separator();
    if entry(ui, "New tab", Some(keys::NEW_TAB), None, on.asked) {
        pressed.push(Command::Tab(Do::New));
    }
    if entry(ui, "New window", Some(keys::NEW), None, None) {
        pressed.push(Command::NewWindow);
    }
    if entry(ui, "Close the tab", Some(keys::SHUT), None, on.asked) {
        pressed.push(Command::Tab(Do::Shut(on.at)));
    }
    if entry(ui, "Close the window", Some(keys::CLOSE), None, None) {
        pressed.push(Command::Close);
    }
    recent
}

/// The entries that write a file. `button` is what opens the menu.
fn saves(ui: &mut Ui, on: &mut On<'_>, button: Id, pressed: &mut Vec<Command>) {
    let asked = on.asked;
    if let Some(capture) = &mut on.capture {
        capture.read_notes(ui.ctx());
    }
    let save = (on.capture.as_ref()).map_or(Some(NOTHING_OPEN), |c| c.to_save().err());
    if entry(ui, "Save", Some(keys::SAVE), None, save.or(asked)) {
        pressed.push(Command::Save(None));
    }
    let copy = on.off(Offer::CopyNotes).or(asked);
    if entry(
        ui,
        "Save the notes and decoders on their own…",
        None,
        None,
        copy,
    ) {
        pressed.push(Command::Save(Some(Elsewhere::Sidecar)));
    }
    let words = "Save a copy of the recording with the notes…";
    if entry(ui, words, None, None, copy) {
        pressed.push(Command::Save(Some(Elsewhere::Copy)));
    }
    let stretch = on.off(Offer::Trim).or(asked);
    let words = "Save A to B as a recording…";
    if entry(ui, words, None, None, stretch)
        && let Some(to) = on.capture.as_ref().and_then(|c| c.stretch())
    {
        let (from, to) = (to.start, to.end);
        pressed.push(Command::Save(Some(Elsewhere::Stretch { from, to })));
    }
    if entry(ui, "Save a picture…", None, None, on.off(Offer::Picture))
        && let Some(capture) = &mut on.capture
    {
        capture.picture = Picture::Asked;
    }
    if entry(
        ui,
        "Export as VCD or sigrok…",
        None,
        None,
        on.off(Offer::Export),
    ) && let Some(capture) = &mut on.capture
    {
        capture.exporting = Some(capture.export_form(button));
    }
}

/// Open recent, and the list beside it.
fn recent(
    ui: &mut Ui,
    list: &Recent,
    busy: Option<&str>,
    pressed: &mut Vec<Command>,
) -> Option<Id> {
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
                list.entries(ui, pressed, |ui, words, says| {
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
    let words = (on.capture.as_ref()).map_or(AS_SAVED, |c| c.back_words());
    if entry(ui, words, None, Some(BACK), on.off(Offer::GoBack))
        && let Some(capture) = &mut on.capture
    {
        capture.go_back(ui.ctx());
    }
    ui.separator();
    let mut fitted = on.capture.as_ref().is_some_and(|c| c.fitted());
    let item = Checkbox::new(&mut fitted, "Keep analog scales fitted to the window");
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
        // Among the menu's other entries "Desktop" alone wouldn't say what it is.
        let words = match choice {
            FaceChoice::Desktop => "Day or night as the desktop",
            _ => words,
        };
        if told(ui, RadioButton::new(choice == worn, words), None, None) {
            on.face.choose(choice);
        }
    }
}

fn help(ui: &mut Ui, pressed: &mut Vec<Command>) {
    if entry(ui, "Keys", Some(keys::EVERY), None, None) {
        pressed.push(Command::Help(Page::Keys));
    }
    let says = format!("Opens {DOCUMENTATION} in your browser");
    if entry(ui, "The documentation", None, Some(&says), None) {
        ui.ctx().open_url(OpenUrl::new_tab(DOCUMENTATION));
    }
    ui.separator();
    if entry(ui, "About tickwave", None, None, None) {
        pressed.push(Command::Help(Page::About));
    }
}
