//! The menu a right click opens on what is under it, or a menu's key on what has the focus: a row,
//! a decoded item, a note, or the stretch from A to B. A second way to what the window does for it
//! elsewhere, and a way out of it.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, Align, Button, Context, Id, Layout, OpenUrl, Popup, PopupKind, Pos2, SetOpenCommand, Ui,
};
use escapement_tickwave_decode::recipe::{Analysis, Input, Recipe};
use escapement_tickwave_egui::controls::menu_item;
use escapement_tickwave_egui::view::ChannelKind;
use escapement_tickwave_egui::view::format::annotations::Citation;
use escapement_tickwave_egui::view::format::annotations::persistence::Anchor;
use escapement_tickwave_egui::{Expected, Graph, SelectedItem, ShapeChange, Shown, Window, Y};

use super::off::UNSAVED;
use super::writing::About;
use super::{Capture, Offer, analog, bundled_hand};
use crate::annotation_edit::Elsewhere;
use crate::browser::{self, At, Serve, Way};
use crate::folders::filename;
use crate::keys::{self, VIEWS};
use crate::markup::Files;
use crate::navigation;
use crate::row::{entry, told};
use crate::sidecar::Sidecar;
use crate::source::Source;

/// The most of a name that heads a menu, in characters: the rest is in its hover text.
const HEADING: usize = 48;

/// A page draws a recording's notes and items by the sidecar as saved, so it has none that isn't.
const NOTE_FIRST: &str = "Save the notes first, or the page won't have this one";
const DECODERS_FIRST: &str = "Save the decoders first, or the page won't have this item";

/// Why nothing opens in the browser.
const IN_ZIP: &str = "Take the recording out of its zip first, to open it in the browser";
const NO_COMMAND: &str = "A file opens in the browser by the tickwave command, which isn't beside \
                          this app or on your PATH";
/// What the page is without, which has the notes and the decoders as they are saved, or as they are
/// at their address.
const WITHOUT_UNSAVED: &str = "The page won't have the changes you haven't saved to a file";
const WITHOUT_CHANGES: &str = "The page won't have your changes to the notes and the decoders";

/// What a menu is of, besides the row under it.
#[derive(Clone, Debug)]
pub(super) enum On {
    /// With the error it is, or that happened to it.
    Item(SelectedItem, Option<Expected>),
    /// By its id.
    Note(String),
    /// From A to B.
    Stretch(Range<i64>),
    /// What reading the notes left out.
    LeftOut,
}

/// How what is shown opens in the browser, and what the page is without there.
#[derive(Clone, Debug)]
pub struct ToBrowser {
    pub way: Way,
    pub without: Option<&'static str>,
}

/// A menu asked for: where, and on what. `row` is the row's under it: its channel, an overlaid
/// one's in its order, or none. `tick` is the pointer's, where it was on the plot.
#[derive(Clone, Debug)]
struct Asked {
    at: Pos2,
    on: Option<On>,
    row: Vec<usize>,
    tick: Option<i64>,
}

#[derive(Default)]
pub(super) struct RightClick {
    /// This frame, from wherever in the window: it opens once all that can ask is drawn.
    asked: Option<Asked>,
    open: Option<Open>,
    /// What Open in the browser starts, for the app to take.
    serve: Option<Serve>,
    /// The stretch to save as a recording, for the app to take.
    stretch: Option<Elsewhere>,
    /// The graph is to press its scissors.
    pub(super) cuts: bool,
}

struct Open {
    of: Asked,
    /// A stretch's way to the browser, or why it has none, looked up as the menu opens.
    browser: Result<ToBrowser, &'static str>,
    /// What had the focus, which gets it back.
    back: Option<Id>,
    /// What in the menu had it last.
    at: Option<Id>,
    /// A key opened it: its first entry is to take the focus.
    keyed: bool,
}

impl RightClick {
    pub(super) fn ask(&mut self, at: Pos2, on: On) {
        let on = Some(on);
        self.asked = Some(Asked {
            at,
            on,
            row: Vec::new(),
            tick: None,
        });
    }

    /// Asks for the menu of `channel`'s row.
    pub(super) fn ask_row(&mut self, at: Pos2, channel: usize) {
        self.asked = Some(Asked {
            at,
            on: None,
            row: vec![channel],
            tick: None,
        });
    }
}

impl Capture {
    /// Asks for the menu of what this frame's right click was on in the rows that
    /// `response` is of: the decoded item, else the note, else the stretch from
    /// A to B, else the row.
    pub(super) fn right_clicked(&mut self, response: &egui::Response) {
        let item = (self.decoding.decode.as_mut()).and_then(|(_, state)| state.take_menu());
        if let Some(menu) = item {
            self.right_click
                .ask(menu.at, On::Item(menu.item, menu.error));
            return;
        }
        let (Some(shown), Some(at)) = (
            Graph::shown(response),
            response.ctx.input(|i| i.pointer.interact_pos()),
        ) else {
            return;
        };
        let on = match &shown.menu_note {
            Some(note) => Some(On::Note(note.id.clone())),
            None => (response.secondary_clicked())
                .then(|| self.stretch_under(&shown, at))
                .flatten()
                .map(On::Stretch),
        };
        let tick = tick_under(&shown, at).map(|tick| tick.round() as i64);
        let row = shown.menu_row.unwrap_or_default();
        if on.is_some() || !row.is_empty() {
            self.right_click.asked = Some(Asked { at, on, row, tick });
        }
    }

    /// From A to B, where `at` is inside that as `shown` has it drawn.
    fn stretch_under(&self, shown: &Shown, at: Pos2) -> Option<Range<i64>> {
        let tick = tick_under(shown, at)?;
        self.stretch()
            .filter(|span| (span.start as f64..=span.end as f64).contains(&tick))
    }

    /// The menu asked for this frame, or still open. The focus leaves what had it, so the arrows
    /// go into the menu, and comes back as it closes unless something else has taken it.
    pub(super) fn right_click_menu(&mut self, ctx: &egui::Context) {
        let focused = ctx.memory(egui::Memory::focused);
        let asked = self.right_click.asked.take();
        let opening = asked.is_some();
        if let Some(of) = asked {
            let was = self.right_click.open.take();
            let back = was.map_or(focused, |was| was.back);
            if let Some(focused) = focused {
                ctx.memory_mut(|m| m.surrender_focus(focused));
            }
            let keyed = !ctx.input(|i| i.pointer.any_click());
            let at = None;
            let browser = match of.on {
                Some(On::Stretch(_)) => self.to_browser(),
                _ => Err(""),
            };
            self.right_click.open = Some(Open {
                of,
                browser,
                back,
                at,
                keyed,
            });
        }
        let Some(open) = &mut self.right_click.open else {
            return;
        };
        if !opening {
            open.keyed &= focused.is_none();
        }
        if open.keyed {
            // As ↓ goes into a menu that opened with nothing in focus.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::Down));
        }
        // The key that opened it shuts it, whatever it is on.
        let key = |&press| VIEWS.take(ctx, keys::LIST, press);
        let shut = !opening && keys::ITS_MENU.iter().any(key);
        let (of, browser) = (open.of.clone(), open.browser.clone());
        let layer = egui::LayerId::background();
        let popup = Popup::new(Id::unique("right click"), ctx.clone(), of.at, layer)
            .kind(PopupKind::Menu)
            .layout(Layout::top_down_justified(Align::Min))
            .style(egui::containers::menu::menu_style)
            .open_memory((opening || shut).then_some(SetOpenCommand::Bool(opening)));
        let shown = popup.show(|ui| {
            match &of.on {
                Some(On::Item(item, error)) => {
                    self.item_items(ui, item);
                    if let Some(error) = error {
                        self.expect_entry(ui, error);
                    }
                }
                Some(On::Note(id)) => self.note_items(ui, id),
                Some(On::Stretch(span)) => self.stretch_items(ui, span, browser),
                Some(On::LeftOut) => self.left_out_items(ui),
                None => {}
            }
            if of.on.is_some() && !of.row.is_empty() {
                ui.separator();
            }
            self.row_items(ui, &of.row, of.tick);
        });
        let focused = ctx.memory(egui::Memory::focused);
        let Some(open) = &mut self.right_click.open else {
            return;
        };
        if shown.is_some() {
            open.at = focused;
        } else {
            let (back, at) = (open.back, open.at);
            self.right_click.open = None;
            if let Some(back) = back
                && (focused.is_none() || focused == at)
            {
                ctx.memory_mut(|m| m.request_focus(back));
            }
        }
    }

    fn item_items(&mut self, ui: &mut Ui, item: &SelectedItem) {
        heading(ui, &item.label);
        if entry(ui, "Copy its value", None, None, None) {
            ui.ctx().copy_text(item.label.clone());
        }
        if entry(ui, "Copy its citation", None, None, None) {
            ui.ctx().copy_text(item.citation.clone());
        }
        let text = (self.decoding.decode.as_ref()).and_then(|(_, state)| state.item_text());
        let off = (text.is_none()).then_some("It is still being read");
        if entry(ui, "Copy as text", None, None, off)
            && let Some(text) = &text
        {
            ui.ctx().copy_text(text.text.clone());
        }
        let decoders = self.decoding.running();
        let of = Citation::parse(&item.citation).map_or("", |c| c.analysis);
        let saves = self.shelf.exports();
        if saves
            && entry(ui, "Save item as text…", None, None, off)
            && let Some(text) = text
        {
            self.shelf.save(text);
        }
        if entry(ui, "Zoom to it", None, None, off)
            && let Some((_, state)) = &mut self.decoding.decode
        {
            state.frame_item();
        }
        self.note_entry(ui, || About::Item(item.clone()));
        self.lay_entry(
            ui,
            &Anchor::Decoded {
                analysis: of.to_owned(),
                kind: item.kind.clone(),
            },
        );
        let saved = self.decoding.saved_recipe();
        let changed = reached(&decoders, of) != reached(&saved, of);
        let unsaved = changed.then_some(DECODERS_FIRST);
        self.page_entry(ui, &item.citation, &item.label, unsaved);
    }

    /// Has the reader expect `error`, or no longer, by what it says.
    fn expect_entry(&mut self, ui: &mut Ui, error: &Expected) {
        let mut expected = self.decoding.expected().to_vec();
        let on = expected.contains(error);
        let (words, tip) = match on {
            true => (
                "Count these as errors again",
                "They are errors again, in the list, on the plot and at the foot",
            ),
            false => (
                "Expect these",
                "They are no errors any more: no list has them, and nothing marks them",
            ),
        };
        let (Expected::Words(says) | Expected::Kind { kind: says, .. }) = error;
        let (_, says) = short(says);
        if told(ui, Button::new(words).shortcut_text(says), Some(tip), None) {
            expected.retain(|e| e != error);
            if !on {
                expected.push(error.clone());
            }
            self.decoding.expect(expected);
            ui.ctx().request_repaint();
        }
    }

    fn note_items(&mut self, ui: &mut Ui, id: &str) {
        heading(ui, self.navigating.navigation.title(id).unwrap_or(id));
        // A program writes its own again: the reader's stands for it.
        let (words, about): (_, fn(String) -> About) =
            match self.navigating.navigation.generated(id) {
                true => ("Note this…", About::Named),
                false => ("Edit…", About::Change),
            };
        if entry(ui, words, None, None, self.unedited(id)) {
            self.write_about(ui.ctx(), about(id.to_owned()));
        }
        if let Some(kind) = self.navigating.navigation.kind(id) {
            let kind = kind.to_owned();
            self.lay_entry(ui, &Anchor::Kind { kind });
        }
        if entry(ui, "Copy its id", None, None, None) {
            ui.ctx().copy_text(id.to_owned());
        }
        if let Some(document) = self.annotating.editing.document_mut()
            && let Some((at, of)) = document.place(id)
        {
            for (words, press, end) in [
                ("Move up in the file", keys::UP, at == 0),
                ("Move down in the file", keys::DOWN, at + 1 == of),
            ] {
                let off = end.then_some("There is none to move it past");
                if entry(ui, words, Some(press), None, off) {
                    document.reorder(ui.ctx(), id, press == keys::UP);
                }
            }
        }
        let document = self.annotating.editing.document();
        let added = document.is_some_and(|d| d.added(id));
        let title = self.navigating.navigation.title(id).unwrap_or(id);
        self.page_entry(ui, id, title, added.then_some(NOTE_FIRST));
    }

    /// "Copy for a page": the phrase `words`, which shows `cited` there. `unsaved` says why a page
    /// couldn't.
    fn page_entry(&self, ui: &mut Ui, cited: &str, words: &str, unsaved: Option<&str>) {
        let off = self.off(Offer::Cite).or(unsaved);
        if entry(ui, "Copy for a page", None, None, off) {
            let markup = self.files().reference(cited, words);
            ui.ctx().copy_text(markup);
        }
    }

    /// The files a page has beside it.
    fn files(&self) -> Files {
        let sidecar = self.annotating.own_sidecar();
        Files {
            recording: self.source.name(),
            sidecar: sidecar.map(|(s, _)| filename(&s.path)),
        }
    }

    /// What the window shows, as a page can show it. It has the notes and the decoders as saved, so
    /// the selected item is left out where they'd give another.
    pub fn to_browser(&self) -> Result<ToBrowser, &'static str> {
        if let Some(why) = self.off(Offer::Browse) {
            return Err(why);
        }
        let own = self.annotating.own_sidecar();
        // Whether the page reads what is saved here.
        let same = match &self.source {
            Source::File(_) => own.is_none_or(|(_, placed)| placed),
            _ => {
                let bundled = || self.viewer.recording(bundled_hand);
                let there = self
                    .annotating
                    .address
                    .as_ref()
                    .and_then(|(_, s)| s.as_ref());
                let hand = |s: Option<&Arc<Sidecar>>| s.map(|s| s.hand.clone()).or_else(bundled);
                hand(there) == hand(self.annotating.sidecar.as_ref())
            }
        };
        let (running, saved) = (self.decoding.running(), self.decoding.saved_recipe());
        let cited = (self.decoding.decode.as_ref()).and_then(|(decode, state)| decode.cited(state));
        let at = At {
            window: self.state.window.resolve(Some(&(0..self.length)), None),
            cited: cited.filter(|cited| {
                let of = Citation::parse(cited).map_or("", |c| c.analysis);
                same && reached(&running, of) == reached(&saved, of)
            }),
        };
        let changed = !same || self.editing_changed();
        let (way, without) = match &self.source {
            Source::Url(http) => {
                let sidecar = self
                    .annotating
                    .address
                    .as_ref()
                    .map(|(url, _)| url.as_str());
                (
                    Way::Link(browser::link(http.url(), sidecar, &at)),
                    WITHOUT_CHANGES,
                )
            }
            Source::File(path) => {
                let sidecar = own.filter(|(_, placed)| *placed).map(|(s, _)| &*s.path);
                let command = browser::command().ok_or(NO_COMMAND)?;
                (
                    Way::Command(Serve::new(command, path, sidecar, &at)),
                    WITHOUT_UNSAVED,
                )
            }
            Source::Zipped(_) => return Err(IN_ZIP),
            Source::Converted(_) => return Err(UNSAVED),
        };
        Ok(ToBrowser {
            way,
            without: changed.then_some(without),
        })
    }

    /// The stretch the reader asked to save as a recording since the last call.
    pub fn take_stretch(&mut self) -> Option<Elsewhere> {
        self.right_click.stretch.take()
    }

    /// Has the app save `span` as a recording.
    pub(super) fn save_stretch(&mut self, span: Range<i64>) {
        let (from, to) = (span.start, span.end);
        self.right_click.stretch = Some(Elsewhere::Stretch { from, to });
    }

    /// What Open in the browser asked to start since the last call.
    pub fn take_serve(&mut self) -> Option<Serve> {
        self.right_click.serve.take()
    }

    fn stretch_items(
        &mut self,
        ui: &mut Ui,
        span: &Range<i64>,
        browser: Result<ToBrowser, &'static str>,
    ) {
        let length = self.time(span.end - span.start);
        heading(ui, &format!("A to B, {length}"));
        if entry(ui, "Zoom to it", None, None, None) {
            self.state.window = Window::At(navigation::around(span.clone(), self.length));
        }
        self.note_entry(ui, || About::Stretch(span.clone(), vec![]));
        self.read_notes(ui.ctx());
        let (off, without) = (self.off(Offer::Cite), self.page_without());
        if entry(ui, "Copy for a page", None, without, off) {
            ui.ctx().copy_text(self.page_view(span.clone()));
        }
        // What the scissors beside A and B do.
        if self.stage.shaping().is_some() {
            let words = match self.last_trim {
                Some(ShapeChange::TrimmedAll) => "Put back what each channel kept",
                _ => "Keep only A to B of every channel",
            };
            self.right_click.cuts |= entry(ui, words, None, None, None);
        } else {
            let words = "Save A to B as a recording…";
            if entry(ui, words, None, None, self.off(Offer::Trim)) {
                self.save_stretch(span.clone());
            }
        }
        let without = browser.as_ref().ok().and_then(|to| to.without);
        let off = browser.as_ref().err().copied();
        if entry(ui, "Open in the browser", None, without, off)
            && let Ok(ToBrowser { way, .. }) = browser
        {
            self.browse(ui.ctx(), way);
        }
    }

    /// Opens it `way` in the browser.
    pub fn browse(&mut self, ctx: &Context, way: Way) {
        match way {
            Way::Link(url) => ctx.open_url(OpenUrl::new_tab(url)),
            Way::Command(serve) => self.right_click.serve = Some(serve),
        }
    }

    /// The markup that shows `span` in a page, with the rows there are.
    pub fn page_view(&self, span: Range<i64>) -> String {
        let shown = self.rows.shown().map(|c| self.channels[c].name.as_str());
        self.files().view(span, &shown.collect::<Vec<_>>())
    }

    /// What such a page is without.
    pub fn page_without(&self) -> Option<&'static str> {
        self.editing_changed().then_some(WITHOUT_UNSAVED)
    }

    /// "Note this…", which opens the form on a note `about` it.
    fn note_entry(&mut self, ui: &mut Ui, about: impl FnOnce() -> About) {
        if entry(ui, "Note this…", None, None, self.off(Offer::NewNote)) {
            self.write_about(ui.ctx(), about());
        }
    }

    /// Lays every one of `at` over the others, where there are several.
    fn lay_entry(&mut self, ui: &mut Ui, at: &Anchor) {
        let within = self.stretch();
        let decode = self.decoding.decode.as_ref().map(|(decode, _)| decode);
        let (lays, viewer) = (&mut self.folding.lays, &self.viewer);
        if lays.offers(at) {
            let lays = |ui: &mut Ui| lays.entry(ui, viewer, decode, at, within);
            menu_item(ui, true, lays);
        }
    }

    /// The entries of the row of `channels`, under its channel's name, or a menu for each channel
    /// of an overlaid one, asked for at `tick`.
    fn row_items(&mut self, ui: &mut Ui, channels: &[usize], tick: Option<i64>) {
        if let &[channel] = channels {
            heading(ui, &self.named()[channel].name);
            self.channel_items(ui, channel, tick);
            return;
        }
        for &channel in channels {
            let name = self.named()[channel].name.clone();
            ui.menu_button(name, |ui| self.channel_items(ui, channel, tick));
        }
    }

    fn channel_items(&mut self, ui: &mut Ui, channel: usize, tick: Option<i64>) {
        let idle = !self.saving();
        if let Some(shaping) = self.stage.shaping_mut() {
            if shaping.lists(channel) && menu_item(ui, idle, Button::new("Rename…")) {
                shaping.rename(channel);
                self.channels_open = true;
            }
            let reading = Button::new("Add a sensor's reading from it…");
            if shaping.reads(channel) && menu_item(ui, idle, reading) {
                shaping.add_reading(channel);
                self.channels_open = true;
            }
        }
        if analog(self.channels[channel].kind) {
            let trace = self.rows.traces.iter_mut().find(|t| t.channel == channel);
            // Kept fitted, the rows take no scale of their own.
            let trace = trace.filter(|t| !self.fitted && t.y != Y::Fit);
            if menu_item(ui, trace.is_some(), Button::new("Fit its values"))
                && let Some(trace) = trace
            {
                trace.y = Y::Fit;
            }
        }
        if self.channels[channel].kind == ChannelKind::Digital {
            let name = &self.channels[channel].name;
            let at = self.folding.lays.near(&self.viewer, name, tick);
            self.lay_entry(ui, &at);
            menu_item(ui, true, |ui: &mut Ui| self.lengths.entry(ui, channel));
        }
        let shows = self.rows.shows(channel);
        if menu_item(ui, true, Button::new(if shows { "Hide" } else { "Show" })) {
            self.rows.set(channel, !shows);
        }
    }
}

/// The tick under `at`, where that is on the plot that `shown` has.
fn tick_under(shown: &Shown, at: Pos2) -> Option<f64> {
    let (plot, w) = (&shown.plot, &shown.window);
    if !shown.picture.contains(at) || !plot.contains(&at.x) {
        return None;
    }
    let across = f64::from(at.x - plot.start) / f64::from(plot.end - plot.start);
    Some(w.start as f64 + across * (w.end - w.start) as f64)
}

/// Whether `name` is longer than `HEADING`, and as much of it as that.
fn short(name: &str) -> (bool, String) {
    let cut = name.chars().count() > HEADING;
    let short = match cut {
        true => name.chars().take(HEADING - 1).chain(['…']).collect(),
        false => name.to_owned(),
    };
    (cut, short)
}

/// What the entries under it are for, at their words, which stand in from their buttons' edges.
fn heading(ui: &mut Ui, name: &str) {
    let (cut, short) = short(name);
    let inset = ui.spacing().button_padding.x;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(inset);
        let words = ui.weak(short);
        if cut {
            words.on_hover_text(name);
        }
    });
}

/// Analysis `id` of `recipe`, then those it reads the items of, each once.
fn reached<'a>(recipe: &'a Recipe, id: &str) -> Vec<&'a Analysis> {
    let mut found: Vec<&Analysis> = Vec::new();
    let mut to_read = vec![id];
    while let Some(id) = to_read.pop() {
        let analysis = recipe.analyses.iter().find(|a| a.id == id);
        let Some(analysis) = analysis.filter(|_| found.iter().all(|a| a.id != id)) else {
            continue;
        };
        found.push(analysis);
        to_read.extend(analysis.inputs.iter().filter_map(|(_, input)| match input {
            Input::Analysis(id) => Some(id.as_str()),
            Input::Channel(_) => None,
        }));
    }
    found
}

/// The channels analysis `id` of `recipe` reads, through the analyses it reads where it reads any.
pub(super) fn read_by(recipe: &Recipe, id: &str) -> Vec<String> {
    let mut channels = Vec::new();
    for (_, input) in reached(recipe, id).iter().flat_map(|a| &a.inputs) {
        if let Input::Channel(name) = input
            && !channels.contains(name)
        {
            channels.push(name.clone());
        }
    }
    channels
}
