//! The Decoders tab: "+ Add decoder", which opens a list of what can be added, filtered as the
//! reader types, and each analysis as bound as a compact row under the one it reads: its name,
//! which opens its form under it, what it has decoded or why none, and × to remove it. A form gives
//! each wire port a channel and each setting a value, and Save makes them one change: an analysis's
//! form changes it, and one taken from "+ Add decoder" adds it, in place of the rows. A setting is
//! named by its label, its key on hover, with its default beside it and what it does under it. The
//! tab's ⋯ menu has "Use the recording's settings", which puts the recording's tables back in place
//! of the reader's analyses, and reads "Use my settings" while it holds them, to put them back.

use std::collections::BTreeMap;

use egui::{Align, Button, ComboBox, Grid, Layout, Popup, ScrollArea, TextEdit, Ui};
use escapement_tickwave_decode::recipe::{Analysis as Planned, Input, Recipe, Registry};
use escapement_tickwave_decode::{Bound, Definition, InputId, Setting, SettingDecl, SettingType};
use escapement_tickwave_present::decoding::settings::{
    self, Given, Typed, default_of, grouped, typed,
};
use escapement_tickwave_present::decoding::{Change, Running, held, not_bound, on_channels};

use super::Panel;
use super::pick::{self, Choice, Pick};

/// A channel as a port's chooser names it: with its edges in all where they are known.
fn channel_named(running: &Running, c: &str) -> String {
    match running.edges_of(c) {
        Some(1) => format!("{c} (1 edge)"),
        Some(n) => format!("{c} ({} edges)", escapement_tickwave_decode::grouped(n)),
        None => c.to_owned(),
    }
}

/// One analysis as the Decoders tab shows it.
pub(crate) struct Configured<'a> {
    /// Its id in the recipe, and what its recipe table binds each port to.
    pub id: &'a str,
    pub inputs: &'a [(String, Input)],
    /// Its track's name.
    pub label: &'a str,
    pub definition: &'a Definition,
    pub bound: &'a Bound,
    /// The analysis it reads, by its place among the tab's.
    pub reads: Option<usize>,
    /// How far its pass has come: the share of the recording behind it, until it finishes.
    pub done: Option<f64>,
    /// The items its pass has closed that are no part of another, or the decode record's count of
    /// them where it gives the analysis whole.
    pub items: u64,
    /// What it takes from the recording's decode record, a line in the worker's words and one in
    /// plain ones.
    pub record: String,
    pub record_said: String,
    /// Why it may decode nothing, where its inputs and the recording say (`Running::why_none`).
    pub why_none: Option<String>,
    /// The settings the recording's tables give it, which the tab marks each that differs
    /// against: none for an analysis the reader added.
    pub recorded: Vec<(String, Setting)>,
}

/// What the Decoders tab shows and changes.
pub(crate) struct Stack<'a> {
    pub analyses: Vec<Configured<'a>>,
    pub registry: &'a Registry,
    /// The recording's channels a wire port can read, by name.
    pub channels: &'a [String],
    /// Why the last change asked for was refused.
    pub refused: Option<&'a str>,
    pub change: &'a mut Option<Change>,
    /// Each decoded item the sidecar cites, and where it stands: current, pending or missing,
    /// and why.
    pub cited: Vec<(String, String)>,
    /// The analyses as they run, and as the reader has them: what the tab lists them in the
    /// order of (`Running::stack_order`), and what it offers to add (`Running::fits`, `not_bound`).
    pub running: &'a Running,
    pub recipe: &'a Recipe,
    /// The reader's analyses are kept while the recording's tables are in their place.
    pub mine: bool,
    /// The recording has tables of its own.
    pub tables: bool,
    /// The analyses as the reader has them differ from the recording's tables
    /// (`Running::recipe_differs`).
    pub differs: bool,
    /// The ⋯ menu's "Use the recording's settings" taken this frame, or with false, "Use my
    /// settings".
    pub switch: &'a mut Option<bool>,
}

/// What the tab keeps between frames.
#[derive(Clone, Debug, Default)]
pub(crate) struct StackState {
    /// The form open, where one is.
    form: Option<Form>,
    /// The form was just opened: the next frame scrolls it into sight.
    bring: bool,
    /// What "+ Add decoder" took, by its words, latest first: what it offers first while nothing
    /// is typed.
    recent: Vec<String>,
    /// A dropdown, list or menu was open as this frame began: Escape closes it, and not the form.
    popped: bool,
}

/// A form: an analysis's, under its row, or what is being added, in place of the rows.
#[derive(Clone, Debug)]
struct Form {
    /// The analysis it changes, by its id; none for what it adds.
    edits: Option<String>,
    /// Its heading: "Add SWD", or the analysis's name.
    title: String,
    /// Its tables, each its ports on the channels the form gives them.
    tables: Vec<Planned>,
    /// Each setting's value as the form holds it, by its table's place and its name.
    values: BTreeMap<(usize, String), Typed>,
    /// Why Save was refused, and the setting it names, by table and name, where it names one.
    refused: Option<(String, Option<(usize, String)>)>,
    /// Save was pressed: the next frame closes the form, unless the decode refused the change.
    saved: bool,
}

/// How far an analysis stacked on another sits in from it, in points.
const INDENT: f32 = 12.0;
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

/// How many analyses the one at `k` is stacked above.
fn depth(analyses: &[Configured<'_>], k: usize) -> usize {
    let mut n = 0;
    let mut at = analyses[k].reads;
    while let Some(up) = at.filter(|_| n < analyses.len()) {
        n += 1;
        at = analyses[up].reads;
    }
    n
}

/// What "+ Add decoder" offers: its words, and the tables its form starts with.
struct Offer {
    words: String,
    tables: Recipe,
}

impl Panel<'_> {
    /// The Decoders tab: "+ Add decoder", then each analysis, or the form of what is being added.
    pub(super) fn decoders_tab(&mut self, ui: &mut Ui) {
        let Some(stack) = self.stack.take() else {
            ui.label(self.quiet("Nothing here decodes."));
            return;
        };
        let mut change = None;
        // Before any of the tab's own close on this frame's Escape.
        self.state.stack.popped = Popup::is_any_open(ui.ctx());
        // A form saved last frame closes, unless the decode refused its change.
        if let Some(form) = self.state.stack.form.as_mut().filter(|f| f.saved) {
            form.saved = false;
            match stack.refused {
                Some(why) => form.refused = Some((why.to_owned(), None)),
                None => self.state.stack.form = None,
            }
        }
        let mut switch = None;
        ui.horizontal(|ui| {
            self.add_list(ui, &stack);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let words = match stack.mine {
                    true => "Use my settings",
                    false => "Use the recording's settings",
                };
                // A recording without tables has no settings of its own to go back to.
                let can = stack.mine || (stack.tables && stack.differs);
                ui.menu_button(self.text("⋯"), |ui| {
                    if ui.add_enabled(can, Button::new(words)).clicked() {
                        switch = Some(!stack.mine);
                    }
                })
                .response
                .on_hover_text("More for the decoders");
            });
        });
        ui.separator();
        ScrollArea::vertical()
            .auto_shrink(false)
            .id_salt("panel decoders")
            .show(ui, |ui| {
                // What is being added, in place of the rows, from its top.
                if self
                    .state
                    .stack
                    .form
                    .as_ref()
                    .is_some_and(|f| f.edits.is_none())
                {
                    self.form_here(ui, &stack, &mut change);
                    return;
                }
                if stack.analyses.is_empty() {
                    ui.label(self.quiet("Nothing decoded yet: add a decoder with + Add decoder."));
                }
                // Each row under an id of its own, so a form opening above it, or a line coming and
                // going, leaves its controls' ids as they were.
                for k in stack.running.stack_order() {
                    let depth = depth(&stack.analyses, k);
                    ui.push_id(("panel analysis", stack.analyses[k].id), |ui| {
                        ui.horizontal_top(|ui| {
                            ui.add_space(depth as f32 * INDENT);
                            ui.vertical(|ui| self.analysis_row(ui, &stack, k, &mut change));
                        });
                    });
                    ui.add_space(4.0);
                }
                // A line each, whatever it says, so a change of state moves nothing.
                if !stack.cited.is_empty() {
                    ui.add_space(6.0);
                    ui.label(self.text("Cited").strong());
                    for (citation, state) in &stack.cited {
                        ui.add(egui::Label::new(self.figures(citation.clone())).truncate());
                        ui.add(egui::Label::new(self.quiet(state.clone())).truncate());
                    }
                }
            });
        if change.is_some() {
            *stack.change = change;
        }
        if switch.is_some() {
            *stack.switch = switch;
            self.state.stack.form = None;
        }
    }

    /// "+ Add decoder": a list of what can be added, filtered as typed, the recent picks first.
    /// Taking one opens its form, its ports on the channels a form starts them on.
    fn add_list(&mut self, ui: &mut Ui, stack: &Stack<'_>) {
        let registry = stack.registry;
        let started = |recipe: &Recipe| {
            on_channels(recipe, registry, stack.channels, |c| {
                stack.running.edges_of(c)
            })
        };
        let one = |d: &Definition, inputs: Vec<(String, Input)>| Planned {
            id: d.name.to_string(),
            decoder: d.name.to_string(),
            version: d.version,
            label: None,
            inputs,
            settings: vec![],
        };
        let mut offers: Vec<Offer> = vec![];
        for entry in &registry.decoders {
            let d = &entry.definition;
            if d.wire_input().is_some() {
                let tables = started(&Recipe {
                    analyses: vec![one(d, vec![])],
                });
                offers.push(Offer {
                    words: entry.label.clone(),
                    tables,
                });
            }
        }
        for (k, e, port) in stack.running.fits(registry, stack.recipe) {
            let (a, entry) = (&stack.analyses[k], &registry.decoders[e]);
            let tables = Recipe {
                analyses: vec![one(
                    &entry.definition,
                    vec![(port, Input::Analysis(a.id.to_owned()))],
                )],
            };
            offers.push(Offer {
                words: format!("{} on {}", entry.label, a.label),
                tables,
            });
        }
        // A stack while it holds a decoder not here already, on the channels its form starts on.
        for preset in &registry.presets {
            let tables = started(&preset.recipe);
            if not_bound(stack.recipe, &tables, registry).is_ok() {
                offers.push(Offer {
                    words: preset.name.clone(),
                    tables,
                });
            }
        }
        let choices: Vec<Choice<'_>> = (offers.iter())
            .map(|o| Choice {
                label: &o.words,
                ticked: None,
                hint: None,
            })
            .collect();
        let first: Vec<usize> = (self.state.stack.recent.iter())
            .filter_map(|w| offers.iter().position(|o| o.words == *w))
            .collect();
        let (button, taken) = pick::pick(
            ui,
            self.palette,
            &Pick {
                id: ui.make_persistent_id("panel add"),
                text: self.text("+ Add decoder"),
                width: 0.0,
                name: "Find a decoder or a stack",
                choices: &choices,
                first: &first,
                multi: false,
            },
        );
        button.on_hover_text("Add a decoder, or a stack of them");
        if let Some(c) = taken {
            let o = &offers[c];
            let recent = &mut self.state.stack.recent;
            recent.retain(|w| *w != o.words);
            recent.insert(0, o.words.clone());
            recent.truncate(3);
            let values = self.values(&o.tables.analyses, stack, None);
            self.state.stack.form = Some(Form {
                edits: None,
                title: format!("Add {}", o.words),
                tables: o.tables.analyses.clone(),
                values,
                refused: None,
                saved: false,
            });
            self.state.stack.bring = true;
        }
        if let Some(why) = stack.refused.filter(|_| self.state.stack.form.is_none()) {
            ui.label(self.quiet(format!("Not done: {why}")));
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
            let def = &entry.definition;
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

    /// One analysis's row: its name, which opens its form under it, what it has decoded or why
    /// none, and × to remove it.
    fn analysis_row(
        &mut self,
        ui: &mut Ui,
        stack: &Stack<'_>,
        k: usize,
        change: &mut Option<Change>,
    ) {
        let a = &stack.analyses[k];
        let open =
            (self.state.stack.form.as_ref()).is_some_and(|f| f.edits.as_deref() == Some(a.id));
        ui.horizontal(|ui| {
            let sign = if open { "▾" } else { "▸" };
            let name = ui.add(Button::new(self.text(format!("{sign} {}", a.label))).frame(false));
            if name.on_hover_text("Its ports and settings").clicked() {
                self.state.stack.form = match open {
                    true => None,
                    false => {
                        let table = (stack.recipe.analyses.iter())
                            .find(|t| t.id == a.id)
                            .cloned();
                        table.map(|table| {
                            let tables = vec![table];
                            Form {
                                edits: Some(a.id.to_owned()),
                                title: a.label.to_owned(),
                                values: self.values(&tables, stack, Some(a)),
                                tables,
                                refused: None,
                                saved: false,
                            }
                        })
                    }
                };
                self.state.stack.bring = self.state.stack.form.is_some();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let remove = ui.add(Button::new(self.text("×")).frame(false));
                if remove
                    .on_hover_text(format!(
                        "Remove {}, and every decoder that reads it",
                        a.label
                    ))
                    .clicked()
                {
                    *change = Some(Change::Remove(k));
                    self.state.stack.form = None;
                }
            });
        });
        let items = grouped(a.items);
        let pass = match a.done {
            None => format!("decoded: {items} items"),
            Some(done) => format!(
                "decoding, {:.0} %: {items} items so far",
                (done * 100.0).floor()
            ),
        };
        ui.label(self.figures(pass));
        // Why it may decode nothing, while it has decoded none.
        if let Some(why) = a.why_none.as_deref().filter(|_| a.items == 0) {
            ui.add(egui::Label::new(self.quiet(why)).wrap());
        }
        if open {
            ui.add_space(4.0);
            self.form_here(ui, stack, change);
        }
    }

    /// The form open, scrolled into sight the frame it opens, its foot, Save, first.
    fn form_here(&mut self, ui: &mut Ui, stack: &Stack<'_>, change: &mut Option<Change>) {
        let Some(mut form) = self.state.stack.form.take() else {
            return;
        };
        let shown = ui.scope(|ui| self.form(ui, &mut form, stack));
        if std::mem::take(&mut self.state.stack.bring) {
            ui.scroll_to_rect(shown.response.rect, Some(Align::Max));
        }
        match shown.inner {
            Act::Keep => self.state.stack.form = Some(form),
            Act::Cancel => {}
            Act::Save(c) => {
                *change = Some(c);
                form.saved = true;
                form.refused = None;
                self.state.stack.form = Some(form);
            }
        }
    }

    /// The form: for each table, its ports and its settings; then Reset, Cancel and Save.
    fn form(&self, ui: &mut Ui, form: &mut Form, stack: &Stack<'_>) -> Act {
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
            // In plain words, wrapped where the panel is narrow rather than cut; the worker's on
            // hover.
            ui.add(egui::Label::new(self.quiet(a.record_said.clone())).wrap())
                .on_hover_text(format!("{}\n{}", a.record_said, a.record));
        }
        let mut ready = true;
        // Enter in a field saves, as Save does.
        let mut entered = false;
        let tables = form.tables.clone();
        for (t, table) in form.tables.iter_mut().enumerate() {
            let Some(entry) = registry.find(&table.decoder, table.version) else {
                continue;
            };
            let def = &entry.definition;
            if tables.len() > 1 {
                ui.add_space(4.0);
                ui.label(self.text(table.label.clone().unwrap_or_else(|| entry.label.clone())));
            }
            let stacked = (table.inputs.iter()).any(|(_, i)| matches!(i, Input::Analysis(_)));
            if !stacked && def.wire_input().is_some() {
                ready &= self.ports(ui, table, def, stack);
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
                    .push_id(("panel form setting", t, name), |ui| {
                        self.setting(ui, &mut form.values, t, decl, was, &form.refused)
                    })
                    .inner;
            }
        }
        if let Some((why, _)) = &form.refused {
            ui.add(egui::Label::new(self.text(format!("Not done: {why}"))).wrap());
        }
        let mut act = Act::Keep;
        // Under an id of their own, as the lines over them come and go.
        ui.push_id("panel form buttons", |ui| {
            ui.horizontal(|ui| {
                if ui
                    .button("Reset")
                    .on_hover_text("Every setting at its default")
                    .clicked()
                {
                    for (t, table) in form.tables.iter().enumerate() {
                        let Some(entry) = registry.find(&table.decoder, table.version) else {
                            continue;
                        };
                        let def = &entry.definition;
                        for (_, decl) in applying(def, input_of(def, table, &tables, stack.recipe))
                        {
                            if let Some(v) = default_of(decl) {
                                form.values
                                    .insert((t, decl.name.to_string()), value_of(decl, &v));
                            }
                        }
                    }
                }
                if ui.button("Cancel").clicked() {
                    act = Act::Cancel;
                }
                if ui.add_enabled(ready, Button::new("Save")).clicked() || (entered && ready) {
                    act = match self.saved(form, edited, stack) {
                        Ok(c) => Act::Save(c),
                        Err(refused) => {
                            form.refused = Some(refused);
                            Act::Keep
                        }
                    };
                }
            })
        });
        let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if escaped && !self.state.stack.popped && matches!(act, Act::Keep) {
            act = Act::Cancel;
        }
        act
    }

    /// Table `table`'s wire ports, each a chooser of the recording's channels named with their
    /// edges, "none" for an optional one. Whether each port that needs a channel has one.
    fn ports(&self, ui: &mut Ui, table: &mut Planned, def: &Definition, stack: &Stack<'_>) -> bool {
        let mut ready = true;
        Grid::new(("panel form ports", table.id.clone()))
            .num_columns(2)
            .show(ui, |ui| {
                for p in &def.ports {
                    let named = format!(
                        "{}: {}",
                        table.label.as_deref().unwrap_or(&table.id),
                        p.name
                    );
                    let port = ui.label(self.quiet(p.name.to_string()));
                    if let Some(about) = &p.about {
                        port.clone().on_hover_text(about.to_string());
                    }
                    let at = table.inputs.iter().position(|(n, _)| p.name == n.as_str());
                    let chosen = at.and_then(|k| match &table.inputs[k].1 {
                        Input::Channel(c) => Some(c.clone()),
                        Input::Analysis(_) => None,
                    });
                    let mut pick = chosen.clone();
                    ComboBox::from_id_salt((
                        "panel form port",
                        table.id.clone(),
                        p.name.to_string(),
                    ))
                    .selected_text(self.figures(pick.clone().unwrap_or_else(|| "none".to_owned())))
                    .show_ui(ui, |ui| {
                        if p.optional {
                            ui.selectable_value(&mut pick, None, "none");
                        }
                        for c in stack.channels {
                            ui.selectable_value(
                                &mut pick,
                                Some(c.clone()),
                                channel_named(stack.running, c),
                            );
                        }
                    })
                    .response
                    .labelled_by(port.id)
                    .on_hover_text(named);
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
        ready
    }

    /// Setting `decl` of table `t`: its label, its key on hover; one control of its type at the
    /// form's value; its default beside it, and `was`, the recording's tables' value where the
    /// analysis differs from them; what it does under it. Marked where Save was refused for it. Whether Enter was
    /// pressed in its field.
    fn setting(
        &self,
        ui: &mut Ui,
        values: &mut BTreeMap<(usize, String), Typed>,
        t: usize,
        decl: &SettingDecl,
        was: Option<String>,
        refused: &Option<(String, Option<(usize, String)>)>,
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
                    ui.checkbox(on, "").labelled_by(id);
                }
                (SettingType::Choice { names, .. }, Typed::Text(chosen)) => {
                    ComboBox::from_id_salt(("panel form setting", t, decl.name.to_string()))
                        .selected_text(self.text(chosen.clone()))
                        .show_ui(ui, |ui| {
                            for n in names {
                                ui.selectable_value(chosen, n.to_string(), n.as_ref());
                            }
                        })
                        .response
                        .labelled_by(id);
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
                    entered |= enter(&ui.add(field).labelled_by(id));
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
    /// form gives them, or its tables added. Or why not, and the setting it names.
    fn saved(
        &self,
        form: &Form,
        edited: Option<usize>,
        stack: &Stack<'_>,
    ) -> Result<Change, (String, Option<(usize, String)>)> {
        let registry = stack.registry;
        let mut tables = form.tables.clone();
        let all = form.tables.clone();
        let mut given: Vec<Vec<(String, Setting)>> = vec![];
        for (t, table) in tables.iter_mut().enumerate() {
            let Some(entry) = registry.find(&table.decoder, table.version) else {
                given.push(vec![]);
                continue;
            };
            let def = &entry.definition;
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
                let mut settings = held(a.definition, a.bound);
                for (name, s) in given.into_iter().flatten() {
                    match settings.iter_mut().find(|(n, _)| *n == name) {
                        Some(slot) => slot.1 = s,
                        None => settings.push((name, s)),
                    }
                }
                Ok(Change::Edit(k, inputs, settings))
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
                                .definition
                                .settings
                                .iter()
                                .find(|d| d.name.as_ref() == n.as_str());
                            decl.and_then(default_of).as_ref() != Some(s)
                        })
                        .collect();
                }
                Ok(Change::Add(Recipe { analyses: tables }))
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
