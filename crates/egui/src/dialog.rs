//! The decoder dialog: one modal dialog for a decoder's ports and settings, adding and editing.
//! "Add decoder…" in the host's menu (`Decode::menu`) opens it on a list of what can be added,
//! filtered as the reader types; taking one shows its form in the same dialog. A track's name opens
//! it on that analysis's form, which also says what the analysis is, where its result comes from,
//! what it has decoded or why none, and where each of the sidecar's citations of its items stands.
//! A form gives each wire port a channel and each setting a value, and Save makes them one change:
//! an analysis's form changes it, and one taken from the list adds it. Save with nothing changed
//! makes none, and closes the dialog as Cancel does. A setting is named by its label, its key on
//! hover, with its default beside it and what it does under it. A refusal keeps the dialog open,
//! saying why and marking the setting it names.
//!
//! The focus goes to its first control as it opens, and back to what opened it as it closes.
//! Escape closes a dropdown open in it first, then the dialog, as Cancel does.

use std::collections::BTreeMap;

use egui::{
    Align, Align2, Button, ComboBox, Frame, Grid, Id, Key, Layout, Modal, Modifiers, Response,
    RichText, ScrollArea, TextEdit, Ui, vec2,
};
use escapement_tickwave_decode::recipe::{Analysis as Planned, Input, Recipe, Registry};
use escapement_tickwave_decode::{
    Bound, Definition, InputId, LinesDecl, PortDecl, Setting, SettingDecl, SettingType,
};
use escapement_tickwave_present::decoding::settings::{self, Given, Typed, default_of, typed};
use escapement_tickwave_present::decoding::{
    Change, Running, held, not_bound, on_channels, preset_says, table_of,
};

use crate::decode::shown_as;
use crate::palette::Palette;
use crate::panel::pick::{self, Choice, Pick};

/// A channel as a port's chooser names it: with its edges in all where they are known.
fn channel_named(running: &Running, c: &str, shown: &str) -> String {
    match running.edges_of(c) {
        Some(1) => format!("{shown} (1 edge)"),
        Some(n) => format!("{shown} ({} edges)", escapement_tickwave_decode::grouped(n)),
        None => shown.to_owned(),
    }
}

/// One analysis as the dialog shows it.
pub(crate) struct Configured<'a> {
    /// Its id in the recipe, and what its recipe table binds each port to.
    pub id: &'a str,
    pub inputs: &'a [(String, Input)],
    /// Its track's name.
    pub label: &'a str,
    pub definition: &'a Definition,
    pub bound: &'a Bound,
    /// The analysis it reads, by its place among the dialog's.
    pub reads: Option<usize>,
    /// How far its pass has come, as a line (`Running::pass_says`).
    pub pass: String,
    /// The items its pass has closed that are no part of another, or the decode record's count of
    /// them where it gives the analysis whole.
    pub items: u64,
    /// What it takes from the recording's decode record, a line in the worker's words and one in
    /// plain ones.
    pub record: String,
    pub record_said: String,
    /// Why it may decode nothing, where its inputs and the recording say (`why_none_shown`).
    pub why_none: Option<String>,
    /// The settings the recording's tables give it, which the form marks each that differs
    /// against: none for an analysis the reader added.
    pub recorded: Vec<(String, Setting)>,
}

/// What the dialog shows and changes.
pub(crate) struct Stack<'a> {
    pub analyses: Vec<Configured<'a>>,
    pub registry: &'a Registry,
    /// The recording's channels a wire port can read, by name.
    pub channels: &'a [String],
    /// The name a channel shows under, by its name in the recording, where the host's graph gives
    /// it another (`Graph::names`).
    pub shown: &'a [(&'a str, &'a str)],
    /// Why the last change asked for was refused: the form that sent it reads it the next frame.
    pub refused: Option<&'a str>,
    /// Each decoded item the sidecar cites, and where it stands: current, pending or missing,
    /// and why.
    pub cited: Vec<(String, String)>,
    /// The analyses as they run, and as the reader has them: what the list offers to add
    /// (`Running::fits`, `not_bound`).
    pub running: &'a Running,
    pub recipe: &'a Recipe,
}

impl Stack<'_> {
    /// The name channel `c` shows under: the host's, else its own.
    fn name<'c>(&'c self, c: &'c str) -> &'c str {
        shown_as(self.shown, c)
    }
}

/// What the dialog keeps between frames, and what a track's name or the host's menu asks of the
/// decode.
#[derive(Clone, Debug, Default)]
pub(crate) struct DialogState {
    /// Shown: on the list of what can be added while it has no form, else on the form.
    open: bool,
    form: Option<Form>,
    /// The analysis whose form a track's name asked for, by its id: built the frame it shows.
    asked: Option<String>,
    /// Opened this frame: its first control takes the focus.
    opening: bool,
    /// What opened it, which takes the focus back as it closes; and what is to take it back once
    /// no modal layer stands over it, as egui lets no widget under one hold the focus.
    opener: Option<Id>,
    refocus: Option<Id>,
    /// What the list took, by its words, latest first: what it offers first while nothing is
    /// typed.
    recent: Vec<String>,
    /// The host's word that it loads modules of decoders, which shows "Load a module…" in the list;
    /// the reader's press of it, for the host to take; and what came of the module it loaded last,
    /// while the list is open.
    pub(crate) modules: bool,
    pub(crate) module_asked: bool,
    loaded: String,
    /// The decoders of that module, by name, until the list leads with what they add.
    led: Vec<String>,
    /// The host's menu, as it last drew: its pass, and what had the focus outside it as it opened.
    pub(crate) menu: Option<(u64, Option<Id>)>,
    /// A move or a removal from a track's name, made once the tracks have drawn.
    pub(crate) change: Option<Change>,
    /// The host's menu's "Use the recording's settings" taken, or with false, "Use my settings".
    pub(crate) switch: Option<bool>,
}

impl DialogState {
    /// Opened on the list of what can be added; the focus goes back to `opener` as it closes.
    pub(crate) fn add(&mut self, opener: Option<Id>) {
        self.open = true;
        self.opening = true;
        self.opener = opener;
        self.form = None;
        self.asked = None;
        self.loaded.clear();
        self.led.clear();
    }

    /// Says in the list what came of the module at `file`: the names of its decoders, which lead it
    /// from then on, or why it gives none. Nothing where the list isn't open.
    pub(crate) fn module_loaded(&mut self, file: &str, gave: Result<Vec<String>, String>) {
        if !self.open || self.form.is_some() || self.asked.is_some() {
            return;
        }
        match gave {
            Ok(names) => {
                let gave = match names.len() {
                    0..=2 => names.join(" and "),
                    n => format!("{n} decoders"),
                };
                self.loaded = format!("Loaded {gave} from {file}");
                self.led = names;
                self.opening = true;
            }
            Err(why) => self.loaded = format!("Couldn't load {file}: {why}"),
        }
    }

    /// Opened on the form of the analysis `id` names; the focus goes back to `opener` as it
    /// closes.
    pub(crate) fn edit(&mut self, id: &str, opener: Id) {
        self.open = true;
        self.opening = true;
        self.opener = Some(opener);
        self.form = None;
        self.asked = Some(id.to_owned());
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Put away; the focus goes back to what opened it once the dialog's layer is gone (`refocus`).
    fn close(&mut self) {
        self.open = false;
        self.form = None;
        self.asked = None;
        self.refocus = self.opener.take();
    }

    /// The focus back on what opened the dialog, where it has closed, once egui counts no modal
    /// layer from the frame before.
    pub(crate) fn refocus(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.top_modal_layer()).is_some() {
            return;
        }
        if let Some(id) = self.refocus.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }
}

/// Why Save was refused, and the setting it names, by table and name, where it names one.
type Refused = (String, Option<(usize, String)>);

/// A form: an analysis's, or what is being added.
#[derive(Clone, Debug)]
struct Form {
    /// The analysis it changes, by its id; none for what it adds.
    edits: Option<String>,
    /// Its heading: "Add SWD", or the analysis's name.
    title: String,
    /// Its tables, each its ports on the channels the form gives them.
    tables: Vec<Planned>,
    /// How many of a run of lines the reader chose, by its table's place and the run's among its
    /// decoder's. Until then it's as many as take in the channels given.
    lines: BTreeMap<(usize, usize), u8>,
    /// Each setting's value as the form holds it, by its table's place and its name.
    values: BTreeMap<(usize, String), Typed>,
    refused: Option<Refused>,
    /// Save was pressed: the next frame closes the dialog, unless the decode refused the change.
    saved: bool,
}

/// How many recent picks lead the list.
const RECENT_AT_MOST: usize = 3;
/// The dialog's widest, in points: on a narrower screen, its width less `GUTTER` either side. Its
/// top at `TOP` of the screen's height down, `GUTTER` at least.
const WIDTH: f32 = 480.0;
const GUTTER: f32 = 16.0;
const TOP: f32 = 0.08;
/// A whole number, a time or a list's row as typed, wide enough for a 32-bit word in hex.
const TYPED: f32 = 96.0;

/// Setting `decl`'s value `v` as a form holds it: a value this version doesn't know as empty text.
fn value_of(decl: &SettingDecl, v: &Setting) -> Typed {
    typed(decl, v).unwrap_or_else(|| Typed::Text(String::new()))
}

/// `v` as setting `decl`'s value, or what the setting takes where it isn't one. A list's empty rows
/// are left out.
fn setting_of(decl: &SettingDecl, v: &Typed) -> Result<Setting, String> {
    let given = match v {
        &Typed::Flag(b) => Given::Flag(b),
        Typed::Text(t) => Given::Text(t),
        Typed::Rows(rows) => Given::List(
            (rows.iter())
                .filter(|r| !r.trim().is_empty())
                .map(|r| Given::Text(r))
                .collect(),
        ),
    };
    settings::value(decl, &given)
}

/// The settings of `def` its form shows for a table reading `input`: those that apply to it, every
/// one where the input isn't known.
fn applying(def: &Definition, input: Option<InputId>) -> Vec<(usize, &SettingDecl)> {
    (def.settings.iter().enumerate())
        .filter(|(_, d)| input.is_none_or(|i| d.applies_to(i)))
        .collect()
}

/// The input table `t` of `tables` reads: the wire, or the analysis it reads, among `tables` or
/// those `recipe` holds.
fn input_of(def: &Definition, t: &Planned, tables: &[Planned], recipe: &Recipe) -> Option<InputId> {
    let read = (t.inputs.iter()).find_map(|(_, i)| match i {
        Input::Analysis(x) => Some(x.as_str()),
        Input::Channel(_) => None,
    });
    match read {
        Some(x) => (tables.iter().chain(&recipe.analyses))
            .find(|a| a.id == x)
            .and_then(|a| def.upstream_input(&a.decoder))
            .map(|(i, _)| i),
        None => def.wire_input(),
    }
}

/// The analysis a citation names: its first part, `swd` of `swd/transfer/412093311`.
fn cited_id(citation: &str) -> &str {
    citation.split('/').next().unwrap_or(citation)
}

/// The focus to `r` where `first` still asks for it: the dialog's first control as it opens.
fn first(first: &mut bool, r: &Response) {
    if std::mem::take(first) {
        r.request_focus();
    }
}

/// What the list offers: its words, what a preset is beside them, and the tables its form starts
/// with.
struct Offer {
    words: String,
    hint: Option<String>,
    tables: Recipe,
}

/// The dialog over `stack`, drawn where its state has it open.
pub(crate) struct Dialog<'a> {
    palette: &'a Palette,
    state: &'a mut DialogState,
}

impl<'a> Dialog<'a> {
    pub(crate) fn new(palette: &'a Palette, state: &'a mut DialogState) -> Self {
        Self { palette, state }
    }

    fn text(&self, t: impl Into<String>) -> RichText {
        RichText::new(t)
            .font(self.palette.labels.clone())
            .color(self.palette.ink)
    }

    fn quiet(&self, t: impl Into<String>) -> RichText {
        RichText::new(t)
            .font(self.palette.labels.clone())
            .color(self.palette.ink_2)
    }

    fn figures(&self, t: impl Into<String>) -> RichText {
        RichText::new(t)
            .font(self.palette.figures.clone())
            .color(self.palette.ink)
    }

    /// The dialog, where open, over `ui`'s screen: the change Save asked for this frame.
    pub(crate) fn show(mut self, ui: &Ui, stack: &Stack<'_>) -> Option<Change> {
        let ctx = ui.ctx();
        if !self.state.open {
            return None;
        }
        // A form saved last frame closes the dialog, unless the decode refused its change.
        if let Some(form) = self.state.form.as_mut().filter(|f| f.saved) {
            form.saved = false;
            match stack.refused {
                Some(why) => form.refused = Some((why.to_owned(), None)),
                None => {
                    self.state.close();
                    return None;
                }
            }
        }
        if let Some(id) = self.state.asked.take() {
            self.state.form = self.edit_form(stack, &id);
            // An analysis gone before its form showed: nothing to edit.
            if self.state.form.is_none() {
                self.state.close();
                return None;
            }
        }
        let mut opening = std::mem::take(&mut self.state.opening);
        let was_opening = opening;
        let screen = ctx.content_rect();
        let width = (screen.width() - 2.0 * GUTTER).min(WIDTH);
        let frame = Frame::popup(&ctx.global_style())
            .fill(self.palette.surface)
            .stroke(egui::Stroke::new(1.0, self.palette.hair));
        // Its top fixed, so nothing in it moves as what it holds grows or shrinks: what is left under
        // it, less the gutter, its frame's margin and its stroke, is for it to scroll in.
        let top = (screen.height() * TOP).max(GUTTER);
        let room = screen.height() - top - GUTTER - frame.total_margin().sum().y;
        let add = ui.make_persistent_id("tickwave decoder dialog add");
        let id = ui.make_persistent_id("tickwave decoder dialog");
        // Below its dropdowns' lists, which open in the foreground. In one order with it, a list
        // opened again by a press and release in one frame stays under the dialog.
        let area = Modal::default_area(id)
            .order(egui::Order::Middle)
            .anchor(Align2::CENTER_TOP, vec2(0.0, top));
        let shown = Modal::new(id)
            .area(area)
            .backdrop_color(self.palette.ink.gamma_multiply(0.3))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width - frame.total_margin().sum().x);
                // The room under its top, not the height it last had, which an area keeps for its
                // content: else a page taller than the one before scrolls in the old one's height.
                ui.set_max_height(room);
                let measures = ui.is_sizing_pass();
                let act = ScrollArea::vertical()
                    .max_height(room)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match self.state.form.take() {
                        Some(mut form) => {
                            let act = self.form(ui, &mut form, stack, &mut opening);
                            self.state.form = Some(form);
                            act
                        }
                        None => self.add_page(ui, stack, add, &mut opening),
                    })
                    .inner;
                (act, measures)
            });
        // A pass that only measured it drew nothing to take the focus: the next one gives it.
        self.state.opening |= was_opening && shown.inner.1;
        // A dropdown open as the frame began takes Escape itself; else Escape cancels.
        let escaped = shown.is_top_modal
            && !shown.any_popup_open
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        match shown.inner.0 {
            Act::Cancel => self.state.close(),
            Act::Keep if escaped => self.state.close(),
            Act::Keep => {}
            Act::Save(c) => {
                if let Some(form) = self.state.form.as_mut() {
                    form.saved = true;
                    form.refused = None;
                }
                return Some(c);
            }
        }
        None
    }

    /// The form of the analysis `id` names, as it is bound.
    fn edit_form(&self, stack: &Stack<'_>, id: &str) -> Option<Form> {
        let a = stack.analyses.iter().find(|a| a.id == id)?;
        let table = (stack.recipe.analyses.iter()).find(|t| t.id == a.id)?;
        let tables = vec![table.clone()];
        Some(Form {
            edits: Some(a.id.to_owned()),
            title: a.label.to_owned(),
            values: self.values(&tables, stack, Some(a)),
            tables,
            lines: BTreeMap::new(),
            refused: None,
            saved: false,
        })
    }

    /// The list of what can be added, filtered as typed, the recent picks first; under it, the
    /// citations of analyses the tables lack, which adding their decoder resolves; then the button
    /// that loads a module, where the host does, Cancel, and what came of the module.
    /// Taking one shows its form, its ports on the channels a form starts them on. It makes no
    /// change, so it has no refusal to say.
    fn add_page(&mut self, ui: &mut Ui, stack: &Stack<'_>, id: Id, opening: &mut bool) -> Act {
        let registry = stack.registry;
        let started = |recipe: &Recipe| {
            on_channels(
                recipe,
                registry,
                stack.channels,
                |c| stack.name(c),
                |c| stack.running.edges_of(c),
            )
        };
        let mut offers: Vec<Offer> = vec![];
        for entry in &registry.decoders {
            let d = entry.definition();
            if d.wire_input().is_some() {
                let tables = started(&Recipe {
                    analyses: vec![table_of(d, vec![])],
                });
                offers.push(Offer {
                    words: entry.label.clone(),
                    hint: None,
                    tables,
                });
            }
        }
        for (k, e, port) in stack.running.fits(registry, stack.recipe) {
            let (a, entry) = (&stack.analyses[k], &registry.decoders[e]);
            let tables = Recipe {
                analyses: vec![table_of(
                    entry.definition(),
                    vec![(port, Input::Analysis(a.id.to_owned()))],
                )],
            };
            offers.push(Offer {
                words: format!("{} on {}", entry.label, a.label),
                hint: None,
                tables,
            });
        }
        // A preset while it holds a decoder not here already, on the channels its form starts on.
        for preset in &registry.presets {
            let tables = started(&preset.recipe);
            if not_bound(stack.recipe, &tables, registry).is_ok() {
                offers.push(Offer {
                    words: preset.name.clone(),
                    hint: Some(preset_says(&preset.recipe)),
                    tables,
                });
            }
        }
        // What a module just loaded adds leads the list.
        let led = std::mem::take(&mut self.state.led);
        if !led.is_empty() {
            let adds = |o: &&Offer| o.tables.analyses.iter().any(|a| led.contains(&a.decoder));
            let words: Vec<String> = (offers.iter().filter(adds))
                .map(|o| o.words.clone())
                .collect();
            if words.is_empty() {
                self.state.loaded += match led.len() {
                    1 => ". It reads an analysis that isn't here.",
                    _ => ". They read analyses that aren't here.",
                };
            }
            let recent = &mut self.state.recent;
            recent.retain(|w| !words.contains(w));
            recent.splice(0..0, words);
            recent.truncate(RECENT_AT_MOST);
        }
        let choices: Vec<Choice<'_>> = (offers.iter())
            .map(|o| Choice {
                label: &o.words,
                ticked: None,
                hint: o.hint.as_deref(),
            })
            .collect();
        let first: Vec<usize> = (self.state.recent.iter())
            .filter_map(|w| offers.iter().position(|o| o.words == *w))
            .collect();
        ui.label(self.text("Add decoder").strong());
        let taken = pick::filtered(
            ui,
            self.palette,
            &Pick {
                id,
                text: self.text("Add decoder"),
                width: 0.0,
                name: "Find a decoder or a preset",
                choices: &choices,
                first: &first,
                multi: false,
            },
            std::mem::take(opening),
            None,
        );
        if let Some(c) = taken {
            let o = &offers[c];
            let recent = &mut self.state.recent;
            recent.retain(|w| *w != o.words);
            recent.insert(0, o.words.clone());
            recent.truncate(RECENT_AT_MOST);
            let values = self.values(&o.tables.analyses, stack, None);
            self.state.form = Some(Form {
                edits: None,
                title: format!("Add {}", o.words),
                tables: o.tables.analyses.clone(),
                lines: BTreeMap::new(),
                values,
                refused: None,
                saved: false,
            });
            // The form's first control takes the focus, as the field had it.
            self.state.opening = true;
            return Act::Keep;
        }
        // Citations of analyses the tables lack: here, where adding their decoder resolves them.
        let orphans: Vec<_> = (stack.cited.iter())
            .filter(|(c, _)| !stack.analyses.iter().any(|a| a.id == cited_id(c)))
            .collect();
        self.cited(ui, &orphans);
        let mut act = Act::Keep;
        // In a row of its own: laid out from the right alone, it would take all the room left.
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    act = Act::Cancel;
                }
                if self.state.modules {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let mut load = ui.button("Load a module…");
                        // It would lie over what came of the module, with the pointer still here.
                        if self.state.loaded.is_empty() {
                            load = load.on_hover_text(
                                "A WASM module of decoders, for this window until it closes",
                            );
                        }
                        self.state.module_asked |= load.clicked();
                    });
                }
            });
        });
        // Last, so what it says moves nothing.
        if !self.state.loaded.is_empty() {
            let said = self.quiet(self.state.loaded.clone());
            ui.add(egui::Label::new(said).wrap());
        }
        act
    }

    /// Each citation of `lines` and where it stands, a line each, whatever it says, so a change of
    /// state moves nothing.
    fn cited(&self, ui: &mut Ui, lines: &[&(String, String)]) {
        if lines.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.label(self.text("Cited").strong());
        for (citation, state) in lines {
            ui.add(egui::Label::new(self.figures(citation.clone())).truncate());
            ui.add(egui::Label::new(self.quiet(state.clone())).truncate());
        }
    }

    /// The values a form starts `tables` with: each setting that applies at the table's value,
    /// else at its default; for analysis `bound`, at the value it is bound with.
    fn values(
        &self,
        tables: &[Planned],
        stack: &Stack<'_>,
        bound: Option<&Configured<'_>>,
    ) -> BTreeMap<(usize, String), Typed> {
        let mut out = BTreeMap::new();
        for (t, table) in tables.iter().enumerate() {
            let Some(entry) = stack.registry.find(&table.decoder, table.version) else {
                continue;
            };
            let def = entry.definition();
            let input = input_of(def, table, tables, stack.recipe);
            let held = bound
                .map(|b| held(b.definition, b.bound))
                .unwrap_or_default();
            for (_, decl) in applying(def, input) {
                let name = decl.name.to_string();
                let given = (held.iter().chain(&table.settings))
                    .find(|(n, _)| *n == name)
                    .map(|(_, v)| v.clone())
                    .or_else(|| default_of(decl));
                if let Some(v) = given {
                    out.insert((t, name), value_of(decl, &v));
                }
            }
        }
        out
    }

    /// The form: for an analysis's, what it is, where its result comes from and what it has
    /// decoded; for each table, its ports and its settings; for an analysis's, the citations of its
    /// items; then why Save was refused, and Reset, Cancel and Save. `opening` focuses its first
    /// control.
    fn form(&self, ui: &mut Ui, form: &mut Form, stack: &Stack<'_>, opening: &mut bool) -> Act {
        let registry = stack.registry;
        let edited =
            (form.edits.as_deref()).and_then(|id| stack.analyses.iter().position(|a| a.id == id));
        ui.label(self.text(form.title.clone()).strong());
        if let Some(k) = edited {
            let a = &stack.analyses[k];
            let def = a.definition;
            let reads = a
                .reads
                .map(|r| format!(", reading {}", stack.analyses[r].label));
            let said = format!(
                "{} decoder, version {}{}",
                def.name,
                def.version,
                reads.unwrap_or_default()
            );
            ui.add(egui::Label::new(self.quiet(said)).wrap())
                .on_hover_text(format!("{} {}", def.name, def.version));
            // In plain words, wrapped where the dialog is narrow rather than cut; the worker's on
            // hover.
            ui.add(egui::Label::new(self.quiet(a.record_said.clone())).wrap())
                .on_hover_text(format!("{}\n{}", a.record_said, a.record));
            // One line, whole on hover where it's cut: it says why a decoder stopped, as it does,
            // and moves nothing of the form.
            ui.add(egui::Label::new(self.figures(a.pass.clone())).truncate());
            // Why it may decode nothing, while it has decoded none.
            if let Some(why) = a.why_none.as_deref().filter(|_| a.items == 0) {
                ui.add(egui::Label::new(self.quiet(why)).wrap());
            }
        }
        let mut ready = true;
        // Enter in a field saves, as Save does.
        let mut entered = false;
        let tables = form.tables.clone();
        for (t, table) in form.tables.iter_mut().enumerate() {
            let Some(entry) = registry.find(&table.decoder, table.version) else {
                continue;
            };
            let def = entry.definition();
            if tables.len() > 1 {
                ui.add_space(4.0);
                ui.label(self.text(table.label.clone().unwrap_or_else(|| entry.label.clone())));
            }
            let stacked = (table.inputs.iter()).any(|(_, i)| matches!(i, Input::Analysis(_)));
            if !stacked && def.wire_input().is_some() {
                ready &= self.ports(ui, (t, table), &mut form.lines, def, stack, opening);
            }
            let input = input_of(def, table, &tables, stack.recipe);
            // Where the analysis as bound differs from the recording's tables, their value: what
            // the form holds as it is typed moves nothing under the pointer.
            let bound = edited.map(|k| &stack.analyses[k]);
            let held = bound
                .map(|a| held(a.definition, a.bound))
                .unwrap_or_default();
            for (_, decl) in applying(def, input) {
                let name = decl.name.as_ref();
                let now = held
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, v)| settings::said(decl, v));
                let was = (bound.into_iter().flat_map(|a| a.recorded.iter()))
                    .find(|(n, _)| n == name)
                    .map(|(_, v)| settings::said(decl, v))
                    .filter(|v| now.as_ref() != Some(v));
                entered |= ui
                    .push_id(("dialog form setting", t, name), |ui| {
                        self.setting(ui, &mut form.values, t, decl, was, &form.refused, opening)
                    })
                    .inner;
            }
        }
        if let Some(k) = edited {
            let id = stack.analyses[k].id;
            let lines: Vec<_> = (stack.cited.iter())
                .filter(|(c, _)| cited_id(c) == id)
                .collect();
            self.cited(ui, &lines);
        }
        if let Some((why, _)) = &form.refused {
            ui.add(egui::Label::new(self.text(format!("Not done: {why}"))).wrap());
        }
        let mut act = Act::Keep;
        // Under an id of their own, as the lines over them come and go.
        ui.push_id("dialog form buttons", |ui| {
            ui.horizontal(|ui| {
                let reset = ui
                    .button("Reset")
                    .on_hover_text("Every setting at its default");
                let cancel = ui.button("Cancel");
                let save = ui.add_enabled(ready, Button::new("Save"));
                // A form with no port or setting: Save takes the focus, or Cancel where it waits.
                first(opening, if ready { &save } else { &cancel });
                if reset.clicked() {
                    for (t, table) in form.tables.iter().enumerate() {
                        let Some(entry) = registry.find(&table.decoder, table.version) else {
                            continue;
                        };
                        let def = entry.definition();
                        for (_, decl) in applying(def, input_of(def, table, &tables, stack.recipe))
                        {
                            if let Some(v) = default_of(decl) {
                                form.values
                                    .insert((t, decl.name.to_string()), value_of(decl, &v));
                            }
                        }
                    }
                }
                if cancel.clicked() {
                    act = Act::Cancel;
                }
                if save.clicked() || (entered && ready) {
                    act = match self.saved(form, edited, stack) {
                        Ok(Some(c)) => Act::Save(c),
                        Ok(None) => Act::Cancel,
                        Err(refused) => {
                            form.refused = Some(refused);
                            Act::Keep
                        }
                    };
                }
            })
        });
        act
    }

    /// Table `table`'s wire ports, each a chooser of the recording's channels named with their
    /// edges, "none" for an optional one. Over a run of lines that comes in several counts, a chooser
    /// of how many, whose ports past that aren't shown and give up their channels. Whether each port
    /// that needs a channel has one; under them, what a run lacks.
    fn ports(
        &self,
        ui: &mut Ui,
        (t, table): (usize, &mut Planned),
        chosen_lines: &mut BTreeMap<(usize, usize), u8>,
        def: &Definition,
        stack: &Stack<'_>,
        opening: &mut bool,
    ) -> bool {
        let mut ready = true;
        let given =
            |table: &Planned, p: &PortDecl| table.inputs.iter().any(|(n, _)| p.name == n.as_str());
        let mut counts: Vec<u8> = (def.lines.iter().enumerate())
            .map(|(run, l)| {
                let covering = || l.covering(|k| given(table, &l.ports[k]));
                chosen_lines
                    .get(&(t, run))
                    .copied()
                    .unwrap_or_else(covering)
            })
            .collect();
        Grid::new(("dialog form ports", table.id.clone()))
            .num_columns(2)
            .show(ui, |ui| {
                for (k, p) in def.ports.iter().enumerate() {
                    let runs = def.lines.iter().enumerate();
                    if let Some((run, l)) = runs.clone().find(|(_, l)| l.places().start == k) {
                        let chosen = &mut counts[run];
                        if l.counts.len() > 1 {
                            self.count_of(ui, &table.id, l, chosen);
                            chosen_lines.insert((t, run), *chosen);
                        }
                        let past = l.ports.iter().skip(usize::from(*chosen));
                        for p in past {
                            table.inputs.retain(|(n, _)| p.name != n.as_str());
                        }
                    }
                    if (runs.clone())
                        .any(|(run, l)| l.places().skip(counts[run].into()).any(|place| place == k))
                    {
                        continue;
                    }
                    let called = p.called();
                    let named =
                        format!("{}: {called}", table.label.as_deref().unwrap_or(&table.id));
                    let port = ui.label(self.quiet(called.to_string()));
                    if let Some(about) = &p.about {
                        port.clone().on_hover_text(about.to_string());
                    }
                    let at = table.inputs.iter().position(|(n, _)| p.name == n.as_str());
                    let chosen = at.and_then(|k| match &table.inputs[k].1 {
                        Input::Channel(c) => Some(c.clone()),
                        Input::Analysis(_) => None,
                    });
                    let mut pick = chosen.clone();
                    let chooser = ComboBox::from_id_salt((
                        "dialog form port",
                        table.id.clone(),
                        p.name.to_string(),
                    ))
                    .selected_text(self.figures(pick.as_deref().map_or("none", |c| stack.name(c))))
                    .show_ui(ui, |ui| {
                        if p.optional {
                            ui.selectable_value(&mut pick, None, "none");
                        }
                        for c in stack.channels {
                            ui.selectable_value(
                                &mut pick,
                                Some(c.clone()),
                                channel_named(stack.running, c, stack.name(c)),
                            );
                        }
                    })
                    .response
                    .labelled_by(port.id);
                    first(opening, &chooser);
                    chooser.on_hover_text(named);
                    if pick != chosen {
                        if let Some(k) = at {
                            table.inputs.remove(k);
                        }
                        if let Some(c) = pick.clone() {
                            table.inputs.push((p.name.to_string(), Input::Channel(c)));
                        }
                    }
                    ready &= pick.is_some() || p.optional;
                    ui.end_row();
                }
            });
        for (l, &count) in def.lines.iter().zip(&counts) {
            if let Err(wrong) = l.check(count, |k| given(table, &l.ports[k])) {
                ready = false;
                ui.add(egui::Label::new(self.quiet(wrong.to_string())).wrap());
            }
        }
        ready
    }

    /// A row that chooses how many of the lines `l` table `id` reads.
    fn count_of(&self, ui: &mut Ui, id: &str, l: &LinesDecl, count: &mut u8) {
        let says = |n: u8| match n {
            0 => "none".to_owned(),
            n => n.to_string(),
        };
        let label = ui.label(self.quiet(l.name.to_string()));
        ComboBox::from_id_salt(("dialog form lines", id.to_owned(), l.name.to_string()))
            .selected_text(self.figures(says(*count)))
            .width(0.0)
            .show_ui(ui, |ui| {
                for &n in &l.counts {
                    ui.selectable_value(count, n, says(n));
                }
            })
            .response
            .labelled_by(label.id);
        ui.end_row();
    }

    /// Setting `decl` of table `t`: its label, its key on hover; one control of its type at the
    /// form's value; its default beside it, and `was`, the recording's tables' value where the
    /// analysis differs from them; what it does under it. Marked where Save was refused for it.
    /// Whether Enter was pressed in its field.
    #[expect(clippy::too_many_arguments, reason = "each is the setting's own")]
    fn setting(
        &self,
        ui: &mut Ui,
        values: &mut BTreeMap<(usize, String), Typed>,
        t: usize,
        decl: &SettingDecl,
        was: Option<String>,
        refused: &Option<Refused>,
        opening: &mut bool,
    ) -> bool {
        let key = (t, decl.name.to_string());
        let Some(value) = values.get_mut(&key) else {
            return false;
        };
        let mut entered = false;
        let enter =
            |r: &egui::Response| r.lost_focus() && r.ctx.input(|i| i.key_pressed(egui::Key::Enter));
        let named = settings::named(decl).to_owned();
        let marked = refused
            .as_ref()
            .is_some_and(|(_, at)| at.as_ref() == Some(&key));
        ui.horizontal_wrapped(|ui| {
            let label = match was.is_some() || marked {
                true => ui.label(self.text(named.clone())),
                false => ui.label(self.quiet(named.clone())),
            };
            let label = label.on_hover_text(decl.name.to_string());
            let id = label.id;
            match (&decl.ty, value) {
                (SettingType::Flag { .. }, Typed::Flag(on)) => {
                    first(opening, &ui.checkbox(on, "").labelled_by(id));
                }
                (SettingType::Choice { names, .. }, Typed::Text(chosen)) => {
                    let r =
                        ComboBox::from_id_salt(("dialog form setting", t, decl.name.to_string()))
                            .selected_text(self.text(chosen.clone()))
                            .show_ui(ui, |ui| {
                                for n in names {
                                    ui.selectable_value(chosen, n.to_string(), n.as_ref());
                                }
                            })
                            .response
                            .labelled_by(id);
                    first(opening, &r);
                }
                (SettingType::List { at_most, .. }, Typed::Rows(rows)) => {
                    let entry = decl
                        .entries
                        .as_ref()
                        .map_or("#".to_owned(), |e| e.to_string());
                    // Each row, then one more to type a value into, while there is room.
                    if rows.len() < *at_most && rows.last().is_none_or(|r| !r.trim().is_empty()) {
                        rows.push(String::new());
                    }
                    ui.vertical(|ui| {
                        let mut gone = None;
                        let last = rows.len() - 1;
                        for (r, row) in rows.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                let which = ui.label(self.quiet(format!("{entry} {r}")));
                                let mut field = TextEdit::singleline(row)
                                    .font(self.palette.figures.clone())
                                    .desired_width(TYPED);
                                if r == last {
                                    field = field.hint_text("new");
                                }
                                let typed = ui
                                    .add(field)
                                    .labelled_by(which.id)
                                    .on_hover_text(format!("{named}: {entry} {r}"));
                                first(opening, &typed);
                                entered |= enter(&typed);
                                let remove = ui.add(Button::new(self.quiet("×")).frame(false));
                                if remove
                                    .on_hover_text(format!("{named}: remove {entry} {r}"))
                                    .clicked()
                                {
                                    gone = Some(r);
                                }
                            });
                        }
                        if let Some(r) = gone {
                            rows.remove(r);
                        }
                    });
                }
                (_, Typed::Text(text)) => {
                    let field = TextEdit::singleline(text)
                        .font(self.palette.figures.clone())
                        .desired_width(TYPED);
                    let typed = ui.add(field).labelled_by(id);
                    first(opening, &typed);
                    entered |= enter(&typed);
                }
                _ => {
                    ui.label(self.quiet("not shown here"));
                }
            }
            if let Some(d) = default_of(decl) {
                ui.label(self.quiet(format!("default {}", settings::said(decl, &d))));
            }
            if let Some(v) = &was {
                ui.label(self.quiet(format!("recording's: {v}")));
            }
        });
        if marked {
            ui.label(
                self.text(settings::takes(decl))
                    .color(self.palette.attention_ink),
            );
        }
        if let Some(about) = &decl.about {
            ui.add(egui::Label::new(self.quiet(about.to_string()).size(11.0)).wrap());
        }
        entered
    }

    /// The change Save makes of `form`: the analysis at `edited` with its ports and settings as the
    /// form gives them, none where they are as bound, or its tables added. Or why not, and the
    /// setting it names.
    fn saved(
        &self,
        form: &Form,
        edited: Option<usize>,
        stack: &Stack<'_>,
    ) -> Result<Option<Change>, Refused> {
        let registry = stack.registry;
        let mut tables = form.tables.clone();
        let all = form.tables.clone();
        let mut given: Vec<Vec<(String, Setting)>> = vec![];
        for (t, table) in tables.iter_mut().enumerate() {
            let Some(entry) = registry.find(&table.decoder, table.version) else {
                given.push(vec![]);
                continue;
            };
            let def = entry.definition();
            let mut settings = vec![];
            for (_, decl) in applying(def, input_of(def, table, &all, stack.recipe)) {
                let key = (t, decl.name.to_string());
                let Some(v) = form.values.get(&key) else {
                    continue;
                };
                let s = setting_of(decl, v)
                    .map_err(|takes| (format!("{}: {takes}", settings::named(decl)), Some(key)))?;
                settings.push((decl.name.to_string(), s));
            }
            given.push(settings);
        }
        match edited {
            Some(k) => {
                let a = &stack.analyses[k];
                // The ports the form moved, and every setting the analysis takes.
                let mut inputs = vec![];
                for p in &a.definition.ports {
                    let was = a
                        .inputs
                        .iter()
                        .find(|(n, _)| p.name == n.as_str())
                        .map(|(_, i)| i);
                    let now = tables[0]
                        .inputs
                        .iter()
                        .find(|(n, _)| p.name == n.as_str())
                        .map(|(_, i)| i);
                    if was != now {
                        let channel = now.and_then(|i| match i {
                            Input::Channel(c) => Some(c.clone()),
                            Input::Analysis(_) => None,
                        });
                        inputs.push((p.name.to_string(), channel));
                    }
                }
                let bound = held(a.definition, a.bound);
                let mut settings = bound.clone();
                for (name, s) in given.into_iter().flatten() {
                    match settings.iter_mut().find(|(n, _)| *n == name) {
                        Some(slot) => slot.1 = s,
                        None => settings.push((name, s)),
                    }
                }
                Ok((!inputs.is_empty() || settings != bound)
                    .then_some(Change::Edit(k, inputs, settings)))
            }
            None => {
                // Each table with the settings the form gives that aren't its decoder's default.
                for (table, settings) in tables.iter_mut().zip(given) {
                    let Some(entry) = registry.find(&table.decoder, table.version) else {
                        continue;
                    };
                    table.settings = (settings.into_iter())
                        .filter(|(n, s)| {
                            let decl = entry
                                .definition()
                                .settings
                                .iter()
                                .find(|d| d.name.as_ref() == n.as_str());
                            decl.and_then(default_of).as_ref() != Some(s)
                        })
                        .collect();
                }
                Ok(Some(Change::Add(Recipe { analyses: tables })))
            }
        }
    }
}

/// What a form's controls asked for this frame.
enum Act {
    Keep,
    Cancel,
    Save(Change),
}
