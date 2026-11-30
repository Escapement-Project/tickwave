//! The Decoders tab: each analysis as bound, stacked under the one it reads, with its inputs, its
//! settings, each a control of its type, and how far its pass has come; and below them what can
//! be added: a wire decoder, with a channel for each port, a decoder that reads an analysis
//! already there, or a preset stack. A setting changed decodes the analysis's chain again.

use std::collections::BTreeMap;

use egui::{Align, Button, ComboBox, Grid, Layout, ScrollArea, TextEdit, Ui};
use escapement_tickwave_decode::recipe::{Analysis as Planned, Input, Recipe, Registry};
use escapement_tickwave_decode::{
    Bound, Definition, InputDecl, Setting, SettingDecl, SettingId, SettingType, Time,
};
use escapement_tickwave_present::decoding::settings::{self, grouped, number, parse};
use escapement_tickwave_present::decoding::{
    Change, Running, held, not_bound, on_channels, setting_time as time,
};

use super::Panel;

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
}

/// What the tab keeps between frames.
#[derive(Clone, Debug, Default)]
pub(crate) struct StackState {
    /// What is being added, its ports given channels in the form; and the control that opened it.
    adding: Option<(Opened, Recipe)>,
    /// The form was just opened: the next frame scrolls it into sight.
    bring: bool,
    /// A list setting's rows or a time setting as typed, by analysis id, setting and row (0 for
    /// a time), until taken in.
    typed: BTreeMap<(String, usize, usize), String>,
}

/// The control that opened the form: a wire decoder or a preset, by its place in the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opened {
    Decoder(usize),
    Preset(usize),
}

/// How far an analysis stacked on another sits in from it, in points.
const INDENT: f32 = 12.0;
/// A list setting's row or a time setting as typed, wide enough for a 32-bit word in hex.
const TYPED: f32 = 96.0;

impl Panel<'_> {
    /// The Decoders tab: each analysis, then what can be added.
    pub(super) fn decoders_tab(&mut self, ui: &mut Ui) {
        let Some(stack) = self.stack.take() else {
            ui.label(self.quiet("Nothing here decodes."));
            return;
        };
        let mut change = None;
        ScrollArea::vertical()
            .auto_shrink(false)
            .id_salt("panel decoders")
            .show(ui, |ui| {
                if stack.analyses.is_empty() {
                    ui.label(self.quiet("Nothing decoded yet: add a decoder below."));
                }
                for k in stack.running.stack_order() {
                    let depth = depth(&stack.analyses, k);
                    ui.horizontal_top(|ui| {
                        ui.add_space(depth as f32 * INDENT);
                        ui.vertical(|ui| self.configured(ui, &stack, k, &mut change));
                    });
                    ui.add_space(6.0);
                }
                // A line each, whatever it says, so a change of state moves nothing.
                if !stack.cited.is_empty() {
                    ui.label(self.text("Cited").strong());
                    for (citation, state) in &stack.cited {
                        ui.add(egui::Label::new(self.figures(citation.clone())).truncate());
                        ui.add(egui::Label::new(self.quiet(state.clone())).truncate());
                    }
                    ui.add_space(6.0);
                }
                ui.separator();
                self.add_section(ui, &stack, &mut change);
            });
        if change.is_some() {
            *stack.change = change;
        }
    }

    /// One analysis: its name, what it is and reads, its pass, and its settings.
    fn configured(
        &mut self,
        ui: &mut Ui,
        stack: &Stack<'_>,
        k: usize,
        change: &mut Option<Change>,
    ) {
        let a = &stack.analyses[k];
        let def = a.definition;
        ui.horizontal(|ui| {
            ui.label(self.text(a.label).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let remove = ui.add(Button::new(self.quiet("remove")).frame(false));
                if remove
                    .on_hover_text("Remove it, and every decoder that reads it")
                    .clicked()
                {
                    *change = Some(Change::Remove(k));
                }
            });
        });
        let input = def.inputs.get(usize::from(a.bound.input().0));
        match input {
            Some(InputDecl::Upstream(u)) => {
                let from = a.reads.map_or("an analysis", |r| stack.analyses[r].label);
                let said = format!(
                    "{} decoder, version {}, reading {from}",
                    def.name, def.version
                );
                let worker = format!("{} {}", def.name, def.version);
                let hover = match &u.about {
                    Some(about) => format!("{worker}\n{about}"),
                    None => worker,
                };
                ui.label(self.quiet(said)).on_hover_text(hover);
            }
            _ => {
                let said = format!("{} decoder, version {}", def.name, def.version);
                (ui.label(self.quiet(said))).on_hover_text(format!("{} {}", def.name, def.version));
                Grid::new(("panel ports", a.id))
                    .num_columns(2)
                    .show(ui, |ui| {
                        for p in &def.ports {
                            let port = ui.label(self.quiet(p.name.to_string()));
                            if let Some(about) = &p.about {
                                port.on_hover_text(about.to_string());
                            }
                            let channel = (a.inputs.iter())
                                .find(|(n, _)| p.name == n.as_str())
                                .and_then(|(_, i)| match i {
                                    Input::Channel(c) => Some(c.clone()),
                                    Input::Analysis(_) => None,
                                });
                            // On a chooser of the recording's channels, changed in place.
                            let mut pick = channel.clone();
                            let id = ("panel bound port", a.id, p.name.to_string());
                            ComboBox::from_id_salt(id)
                                .selected_text(self.figures(pick.as_deref().unwrap_or("none")))
                                .show_ui(ui, |ui| {
                                    if p.optional {
                                        ui.selectable_value(&mut pick, None, "none");
                                    }
                                    for c in stack.channels {
                                        let named = channel_named(stack.running, c);
                                        ui.selectable_value(&mut pick, Some(c.clone()), named);
                                    }
                                });
                            if pick != channel {
                                *change = Some(Change::Input(k, p.name.to_string(), pick));
                            }
                            ui.end_row();
                        }
                    });
            }
        }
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
            ui.add(egui::Label::new(why).wrap());
        }
        // In plain words, wrapped where the panel is narrow rather than cut; the worker's on hover.
        let record = ui.add(egui::Label::new(self.quiet(a.record_said.clone())).wrap());
        record.on_hover_text(format!("{}\n{}", a.record_said, a.record));
        let applies: Vec<_> = (def.settings.iter().enumerate())
            .filter(|(_, d)| d.applies_to(a.bound.input()))
            .collect();
        if applies.is_empty() {
            return;
        }
        // A setting a line, its name and control, then what it does, wrapped to the panel: a wrapping
        // label in a grid column would size the column afresh each frame.
        let held = held(def, a.bound);
        for (s, decl) in applies {
            let name = decl.name.as_ref();
            // Where it differs from the recording's tables, their value.
            let now = held.iter().find(|(n, _)| n == name).map(|(_, v)| v);
            let was = (a.recorded.iter())
                .find(|(n, _)| n == name)
                .map(|(_, v)| v)
                .filter(|v| now.map(|n| settings::said(decl, n)) != Some(settings::said(decl, v)));
            ui.horizontal_top(|ui| {
                match was {
                    Some(_) => ui.label(self.text(name.to_string())),
                    None => ui.label(self.quiet(name.to_string())),
                };
                ui.vertical(|ui| self.setting(ui, stack, k, s, decl, change));
                if let Some(v) = was {
                    ui.label(self.quiet(format!("recording's: {}", settings::said(decl, v))));
                }
            });
            if let Some(about) = &decl.about {
                ui.label(self.quiet(about.to_string()).size(11.0));
            }
        }
    }
}

impl Panel<'_> {
    /// Setting `s` of the analysis at place `k`, as a control of its type.
    fn setting(
        &mut self,
        ui: &mut Ui,
        stack: &Stack<'_>,
        k: usize,
        s: usize,
        decl: &SettingDecl,
        change: &mut Option<Change>,
    ) {
        let a = &stack.analyses[k];
        let Ok(id) = u16::try_from(s).map(SettingId) else {
            return;
        };
        let set = |value: Setting| {
            let mut settings = held(a.definition, a.bound);
            if let Some(slot) = settings.iter_mut().find(|(n, _)| decl.name == n.as_str()) {
                slot.1 = value;
            }
            Change::Settings(k, settings)
        };
        match &decl.ty {
            SettingType::Flag { .. } => {
                let on = a.bound.flag(id) == Some(true);
                ui.horizontal(|ui| {
                    for (v, word) in [(false, "off"), (true, "on")] {
                        if self.toggle(ui, on == v, word).clicked() && on != v {
                            *change = Some(set(Setting::Flag(v)));
                        }
                    }
                });
            }
            &SettingType::Int { min, max, .. } => {
                let v = a.bound.int(id).unwrap_or(min);
                // As wide as its widest value, so the controls hold their places.
                let wide = [min, max]
                    .map(|x| self.width(ui, number(x, decl.notation, max)))
                    .into_iter()
                    .fold(0.0, f32::max);
                ui.horizontal(|ui| {
                    let less = Button::new(self.text("−")).frame(false);
                    if ui.add_enabled(v > min, less).clicked() {
                        *change = Some(set(Setting::Int(v - 1)));
                    }
                    let text = egui::Label::new(self.figures(number(v, decl.notation, max)));
                    ui.add_sized([wide, ui.spacing().interact_size.y], text);
                    let more = Button::new(self.text("+")).frame(false);
                    if ui.add_enabled(v < max, more).clicked() {
                        *change = Some(set(Setting::Int(v + 1)));
                    }
                });
            }
            SettingType::Choice { names, .. } => {
                let on = a.bound.choice(id);
                ui.horizontal_wrapped(|ui| {
                    for (c, name) in names.iter().enumerate() {
                        if self.toggle(ui, on == Some(c), name).clicked() && on != Some(c) {
                            *change = Some(set(Setting::Name(name.clone())));
                        }
                    }
                });
            }
            &SettingType::List {
                min, max, at_most, ..
            } => {
                let list = a.bound.list(id).unwrap_or(&[]).to_vec();
                let entry = decl
                    .entries
                    .as_ref()
                    .map_or("#".to_owned(), |e| e.to_string());
                let analysis = a.id.to_owned();
                // Each row, then one more to type a value into, while there is room.
                for row in 0..(list.len() + usize::from(list.len() < at_most)) {
                    let key = (analysis.clone(), s, row);
                    let was = list.get(row).map(|&v| number(v, decl.notation, max));
                    let mut text = (self.state.stack.typed.get(&key).cloned())
                        .or_else(|| was.clone())
                        .unwrap_or_default();
                    let mut invalid = false;
                    ui.horizontal(|ui| {
                        ui.label(self.quiet(format!("{entry} {row}")));
                        let edit = TextEdit::singleline(&mut text)
                            .font(self.palette.figures.clone())
                            .desired_width(TYPED)
                            .hint_text("new");
                        let r = ui.add(edit);
                        if r.changed() {
                            self.state.stack.typed.insert(key.clone(), text.clone());
                        }
                        let typed = self.state.stack.typed.contains_key(&key);
                        if r.lost_focus() && typed {
                            match parse(&text).filter(|n| (min..=max).contains(n)) {
                                Some(n) => {
                                    let mut l = list.clone();
                                    match l.get_mut(row) {
                                        Some(x) => *x = n,
                                        None => l.push(n),
                                    }
                                    *change = Some(set(Setting::List(l)));
                                    self.state.stack.typed.remove(&key);
                                }
                                None if text.trim().is_empty() && was.is_none() => {
                                    self.state.stack.typed.remove(&key);
                                }
                                None => {}
                            }
                        }
                        invalid = typed
                            && !r.has_focus()
                            && parse(&text).filter(|n| (min..=max).contains(n)).is_none();
                        if row < list.len() {
                            let remove = ui.add(Button::new(self.quiet("×")).frame(false));
                            if remove.on_hover_text("Remove this row").clicked() {
                                let mut l = list.clone();
                                l.remove(row);
                                *change = Some(set(Setting::List(l)));
                                self.state
                                    .stack
                                    .typed
                                    .retain(|(b, t, _), _| (b, *t) != (&analysis, s));
                            }
                        }
                    });
                    if invalid {
                        let range = format!(
                            "A whole number from {} to {}.",
                            number(min, decl.notation, max),
                            number(max, decl.notation, max)
                        );
                        ui.label(self.quiet(range));
                    }
                }
            }
            SettingType::Time { .. } => {
                let key = (a.id.to_owned(), s, 0);
                let held = time(a.bound, id).map(|t| t.to_string()).unwrap_or_default();
                let mut text = (self.state.stack.typed.get(&key).cloned()).unwrap_or(held);
                let edit = TextEdit::singleline(&mut text)
                    .font(self.palette.figures.clone())
                    .desired_width(TYPED);
                let r = ui.add(edit);
                if r.changed() {
                    self.state.stack.typed.insert(key.clone(), text.clone());
                }
                let typed = self.state.stack.typed.contains_key(&key);
                if r.lost_focus()
                    && typed
                    && let Some(t) = Time::parse(&text)
                {
                    *change = Some(set(Setting::Time(t)));
                    self.state.stack.typed.remove(&key);
                }
                if typed && !r.has_focus() && Time::parse(&text).is_none() {
                    ui.label(self.quiet("A number and its unit: s, ms, us, ns or ps."));
                }
            }
            _ => {
                ui.label(self.quiet("not shown here"));
            }
        }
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

impl Panel<'_> {
    /// What can be added: a wire decoder or a preset, each opening a form under its group that
    /// gives its ports channels, or a decoder that reads an analysis already here, added at once.
    fn add_section(&mut self, ui: &mut Ui, stack: &Stack<'_>, change: &mut Option<Change>) {
        ui.label(self.text("Add").strong());
        if let Some(why) = stack.refused {
            ui.label(self.quiet(format!("Not done: {why}")));
        }
        let registry = stack.registry;
        // A form starts a wire decoder's clock on the channel with clearly the most edges.
        let started = |recipe: &Recipe| {
            on_channels(recipe, registry, stack.channels, |c| {
                stack.running.edges_of(c)
            })
        };
        let opened = self.state.stack.adding.as_ref().map(|(o, _)| *o);
        let open = |this: &mut Self, o: Opened, recipe: Recipe| {
            this.state.stack.adding = match opened == Some(o) {
                true => None,
                false => Some((o, started(&recipe))),
            };
            this.state.stack.bring = this.state.stack.adding.is_some();
        };
        ui.label(self.quiet("reading the recording's channels"));
        ui.horizontal_wrapped(|ui| {
            for (e, entry) in registry.decoders.iter().enumerate() {
                if entry.definition.wire_input().is_none() {
                    continue;
                }
                let on = opened == Some(Opened::Decoder(e));
                if self.toggle(ui, on, &entry.label).clicked() {
                    let d = &entry.definition;
                    let one = Planned {
                        id: d.name.to_string(),
                        decoder: d.name.to_string(),
                        version: d.version,
                        label: None,
                        inputs: vec![],
                        settings: vec![],
                    };
                    open(
                        self,
                        Opened::Decoder(e),
                        Recipe {
                            analyses: vec![one],
                        },
                    );
                }
            }
        });
        if matches!(self.opened(), Some(Opened::Decoder(_))) {
            self.form_here(ui, stack, change);
        }
        let fits = stack.running.fits(registry, stack.recipe);
        if !fits.is_empty() {
            ui.label(self.quiet("reading an analysis here"));
            // One a line: their names hold spaces, and a preset's commas.
            ui.vertical(|ui| {
                for (k, e, port) in fits {
                    let (a, entry) = (&stack.analyses[k], &registry.decoders[e]);
                    let text = format!("{} on {}", entry.label, a.label);
                    if ui.add(Button::new(self.text(text)).frame(false)).clicked() {
                        let d = &entry.definition;
                        let one = Planned {
                            id: d.name.to_string(),
                            decoder: d.name.to_string(),
                            version: d.version,
                            label: None,
                            inputs: vec![(port, Input::Analysis(a.id.to_owned()))],
                            settings: vec![],
                        };
                        *change = Some(Change::Add(Recipe {
                            analyses: vec![one],
                        }));
                        self.state.stack.adding = None;
                    }
                }
            });
        }
        // A stack while it holds a decoder not here already, on the channels its form starts on.
        let presets: Vec<usize> = (registry.presets.iter().enumerate())
            .filter(|(_, p)| not_bound(stack.recipe, &started(&p.recipe), registry).is_ok())
            .map(|(p, _)| p)
            .collect();
        if !presets.is_empty() {
            ui.label(self.quiet("a whole stack"));
            ui.vertical(|ui| {
                for p in presets {
                    let preset = &registry.presets[p];
                    let on = opened == Some(Opened::Preset(p));
                    if self.toggle(ui, on, &preset.name).clicked() {
                        open(self, Opened::Preset(p), preset.recipe.clone());
                    }
                }
            });
            if matches!(self.opened(), Some(Opened::Preset(_))) {
                self.form_here(ui, stack, change);
            }
        }
    }

    /// What opened the form, where one is open.
    fn opened(&self) -> Option<Opened> {
        self.state.stack.adding.as_ref().map(|(o, _)| *o)
    }

    /// The form of what is being added, under the group of the toggle that opened it; scrolled
    /// into sight the frame it opens.
    fn form_here(&mut self, ui: &mut Ui, stack: &Stack<'_>, change: &mut Option<Change>) {
        let Some((opened, mut recipe)) = self.state.stack.adding.take() else {
            return;
        };
        ui.add_space(6.0);
        let shown = ui.scope(|ui| self.form(ui, &mut recipe, stack));
        let (add, keep) = shown.inner;
        if std::mem::take(&mut self.state.stack.bring) {
            ui.scroll_to_rect(shown.response.rect, None);
        }
        if add {
            *change = Some(Change::Add(recipe));
        } else if keep {
            self.state.stack.adding = Some((opened, recipe));
        }
    }

    /// The form that gives each wire port of what is being added a channel: a chooser for each,
    /// "none" for an optional one. Whether it was added, and whether it stays open.
    fn form(&self, ui: &mut Ui, recipe: &mut Recipe, stack: &Stack<'_>) -> (bool, bool) {
        let registry = stack.registry;
        let mut ready = true;
        for a in &mut recipe.analyses {
            let Some(entry) = registry.find(&a.decoder, a.version) else {
                continue;
            };
            let def = &entry.definition;
            let stacked = a
                .inputs
                .iter()
                .any(|(_, i)| matches!(i, Input::Analysis(_)));
            if stacked || def.wire_input().is_none() {
                continue;
            }
            ui.label(self.text(a.label.clone().unwrap_or_else(|| entry.label.clone())));
            Grid::new(("panel form", a.id.clone()))
                .num_columns(2)
                .show(ui, |ui| {
                    for p in &def.ports {
                        let port = ui.label(self.quiet(p.name.to_string()));
                        if let Some(about) = &p.about {
                            port.on_hover_text(about.to_string());
                        }
                        let at = a.inputs.iter().position(|(n, _)| p.name == n.as_str());
                        let chosen = at.and_then(|k| match &a.inputs[k].1 {
                            Input::Channel(c) => Some(c.clone()),
                            Input::Analysis(_) => None,
                        });
                        let mut pick = chosen.clone();
                        ComboBox::from_id_salt(("panel port", a.id.clone(), p.name.to_string()))
                            .selected_text(pick.clone().unwrap_or_else(|| "none".to_owned()))
                            .show_ui(ui, |ui| {
                                if p.optional {
                                    ui.selectable_value(&mut pick, None, "none");
                                }
                                for c in stack.channels {
                                    let named = channel_named(stack.running, c);
                                    ui.selectable_value(&mut pick, Some(c.clone()), named);
                                }
                            });
                        if pick != chosen {
                            if let Some(k) = at {
                                a.inputs.remove(k);
                            }
                            if let Some(c) = pick.clone() {
                                a.inputs.push((p.name.to_string(), Input::Channel(c)));
                            }
                        }
                        ready &= pick.is_some() || p.optional;
                        ui.end_row();
                    }
                });
        }
        let mut result = (false, true);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(ready, Button::new(self.text("add")))
                .clicked()
            {
                result = (true, false);
            }
            if ui
                .add(Button::new(self.quiet("cancel")).frame(false))
                .clicked()
            {
                result = (false, false);
            }
        });
        result
    }
}
