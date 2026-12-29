//! A decoder's form in its sheet: each wire with its channel and a small trace of it, and its settings.
//! What the reader chooses and types is held until the decode has made it. The form of a decoder that
//! is there has it made at once: a choice as it is made, what is typed on Enter or as its field is
//! left. One that adds has it all put on as one change.

use std::collections::BTreeMap;
use std::ops::Range;

use egui::{CollapsingHeader, Context, Label, Response, RichText, Ui, WidgetText};
use escapement_tickwave_decode::recipe::{Analysis as Planned, Input, Recipe};
use escapement_tickwave_decode::{Definition, LinesDecl, Setting, SettingDecl};
use escapement_tickwave_present::decoding::settings::{self, Given, Typed, default_of, typed};
use escapement_tickwave_present::decoding::{Change, held, named};

use super::fields::{self, Did, Wire};
use super::list::Taken;
use super::{Configured, Kept, Stack, cited, cited_id, quiet, read_by};
use crate::graph::{Place, Placing};
use crate::icons::Mark;
use crate::palette::Palette;
use crate::pictures::Pictures;
use crate::sheet::{self, Entry};
use crate::viewer::Viewer;
use crate::{controls, modal};

/// What the reader asked for in the sheet.
pub(super) enum Act {
    Keep,
    /// The list again.
    Back,
    /// The decoder taken off.
    Remove,
    /// Its rows elsewhere among the others.
    Place(Placing),
    Take(Taken),
}

/// What a form has the decode do.
pub(super) enum Made {
    Nothing,
    Change(Change),
    /// What it adds is there; or it was shut, and nothing it holds is left to make.
    Done,
}

/// A setting of one of a form's tables, by the table's place and its name.
type At = (usize, String);

#[derive(Debug)]
pub(super) struct Form {
    of: Of,
    /// A table each.
    held: Vec<Held>,
    /// How many of a run of lines it shows, by its table's place and the run's among its decoder's: at
    /// first as many as take in the channels given, so that taking one away hides no row.
    lines: BTreeMap<(usize, usize), u8>,
    /// What is typed for its name and not made yet.
    name: Option<String>,
    refused: Option<(String, Option<At>)>,
    /// What it holds is to be made.
    takes: bool,
    /// What was asked for, until the decode has made or refused it.
    sent: Option<Sent>,
    focus: Option<Focus>,
    pictures: Pictures,
}

#[derive(Debug)]
enum Of {
    /// The analysis of this id, and what it was last called.
    There(String, String),
    /// Tables to add, by what the list calls them.
    Adds(String, Vec<Planned>),
}

/// What the reader chose and typed for a table that isn't made yet: channels by port, None for none,
/// and settings by name.
#[derive(Clone, Debug, Default, PartialEq)]
struct Held {
    inputs: BTreeMap<String, Option<String>>,
    given: BTreeMap<String, Typed>,
}

#[derive(Debug)]
enum Sent {
    Name(String),
    Edit(Held),
    Add,
}

/// What of it is to take the focus as it is next drawn.
#[derive(Debug, PartialEq)]
enum Focus {
    /// Its first control that isn't its name, which it can do without.
    First,
    Setting(At),
}

/// A table as the form has it, by its place: on the channels the form gives it.
struct Table<'a> {
    t: usize,
    table: Planned,
    called: String,
    def: &'a Definition,
    settings: Vec<&'a SettingDecl>,
    alone: bool,
}

impl Form {
    fn new(of: Of, tables: usize, focus: Option<Focus>) -> Self {
        Self {
            of,
            held: vec![Held::default(); tables],
            lines: BTreeMap::new(),
            name: None,
            refused: None,
            takes: false,
            sent: None,
            focus,
            pictures: Pictures::default(),
        }
    }

    /// The form of the analysis of this `id`.
    pub fn of(id: &str) -> Self {
        Self::new(Of::There(id.to_owned(), id.to_owned()), 1, None)
    }

    /// The form of `tables` to add, which the list calls `says`.
    pub fn adds(says: String, tables: Vec<Planned>) -> Self {
        let n = tables.len();
        Self::new(Of::Adds(says, tables), n, Some(Focus::First))
    }

    fn id(&self) -> Option<&str> {
        match &self.of {
            Of::There(id, _) => Some(id),
            Of::Adds(..) => None,
        }
    }

    pub fn is_of(&self, id: &str) -> bool {
        self.id() == Some(id)
    }

    /// Whether the analysis it is of is gone.
    pub fn is_gone(&self, stack: &Stack<'_>) -> bool {
        (self.id()).is_some_and(|id| stack.settled && stack.analysis(id).is_none())
    }

    pub fn awaits(&self) -> bool {
        self.sent.is_some()
    }

    pub fn title(&mut self, stack: Option<&Stack<'_>>) -> String {
        match &mut self.of {
            Of::Adds(says, _) => format!("Add {says}"),
            Of::There(id, called) => {
                if let Some((_, a)) = stack.and_then(|stack| stack.analysis(id)) {
                    a.label.clone_into(called);
                }
                called.clone()
            }
        }
    }

    pub fn refused(&self) -> Option<&str> {
        self.refused.as_ref().map(|(why, _)| why.as_str())
    }

    /// The change that takes its decoder off.
    pub fn remove(&self, stack: &Stack<'_>) -> Option<Change> {
        let (k, _) = stack.analysis(self.id()?)?;
        Some(Change::Remove(k))
    }

    /// Its sheet is shut: itself, where what was typed in it is to be made still.
    pub fn left(mut self) -> Option<Self> {
        let holds = self.name.is_some() || self.held.iter().any(|h| *h != Held::default());
        self.takes = holds;
        (self.id().is_some() && (holds || self.sent.is_some())).then_some(self)
    }

    /// Its tables: as the reader has them, or as adding starts them, on the channels it gives them.
    fn tables<'a>(&self, stack: &'a Stack<'_>) -> Vec<Table<'a>> {
        let mut tables = match &self.of {
            Of::Adds(_, tables) => tables.clone(),
            Of::There(id, _) => {
                let table = stack.recipe.analyses.iter().find(|t| t.id == *id);
                table.into_iter().cloned().collect()
            }
        };
        for (table, held) in tables.iter_mut().zip(&self.held) {
            table.inputs = inputs(&table.inputs, held);
        }
        let shown = tables.iter().enumerate().filter_map(|(t, table)| {
            let def = stack.definition(table)?;
            Some(Table {
                t,
                called: (table.label.as_deref())
                    .unwrap_or(stack.own_name(table))
                    .to_owned(),
                table: table.clone(),
                def,
                settings: stack.settings(def, table, &tables),
                alone: tables.len() == 1,
            })
        });
        shown.collect()
    }

    /// Lays it out in the sheet, the small traces those of the window `of` the viewer.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        stack: &Stack<'_>,
        of: (&Viewer, Range<i64>),
        kept: &mut Kept,
    ) -> Act {
        let there = self.id().and_then(|id| stack.analysis(id)).map(|(_, a)| a);
        let tables = self.tables(stack);
        let mut did = Did::default();
        if let [table] = &tables[..] {
            did |= self.naming(ui, p, table, stack.own_name(&table.table), there);
        }
        let from = (tables.iter()).find_map(|t| kept.modules.get(&t.table.decoder));
        if let Some(from) = from {
            ui.add(Label::new(quiet(p, format!("from {from}"))).truncate());
        }
        if let Some(a) = there {
            passed(ui, p, a);
            self.whose(ui, p, a, kept);
        }
        let mut ready = true;
        for table in &tables {
            did |= self.table(ui, p, stack, table, (&of, there));
            ready &= self.is_ready(table);
        }
        more(ui, p, stack, &tables, there);
        if let Some(why) = self.refused() {
            let why = RichText::new(format!("Not done: {why}")).color(p.ink);
            ui.add(Label::new(why).wrap());
        }
        if there.is_some() {
            self.takes |= did.takes;
        }
        match there {
            Some(a) => row(ui, p, a, stack.place_of(a)),
            None => self.puts(ui, p, (ready, did.entered)),
        }
    }

    /// The field of its name, over its decoder's `own`.
    fn naming(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        table: &Table<'_>,
        own: &str,
        there: Option<&Configured<'_>>,
    ) -> Did {
        let given = match there {
            Some(a) => a.named,
            None => table.table.label.as_deref(),
        };
        let was = self.name.as_deref().or(given).unwrap_or_default();
        let mut text = was.to_owned();
        let did = fields::beside(ui, p, "Name", |ui| {
            fields::words(ui, &mut text, own, "Name").0
        });
        if did.changed {
            self.name = Some(text);
        }
        did
    }

    /// The two ways the settings of `a` stand, where the recording's tables hold it: the recording's,
    /// and the reader's own.
    fn whose(&mut self, ui: &mut Ui, p: &Palette, a: &Configured<'_>, kept: &mut Kept) {
        let Some(recorded) = a.recorded.as_ref().filter(|r| !r.is_empty()) else {
            return;
        };
        let bound = held(a.definition, a.bound);
        let as_typed = |of: &[(String, Setting)], name: &str| {
            let decl = a.definition.settings.iter().find(|d| d.name == name)?;
            let (_, v) = of.iter().find(|(n, _)| n == name)?;
            Some((name.to_owned(), value_of(decl, v)))
        };
        let differs = |(name, v): &&(String, Setting)| {
            let now = bound.iter().find(|(n, _)| n == name);
            now.is_some_and(|(_, now)| now != v)
        };
        let differing: Vec<&str> = (recorded.iter().filter(differs))
            .map(|(name, _)| name.as_str())
            .collect();
        let of = |of: &[(String, Setting)]| {
            let each = differing.iter().filter_map(|name| as_typed(of, name));
            each.collect::<BTreeMap<_, _>>()
        };
        let theirs = differing.is_empty();
        let mut gives = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Settings").color(p.ink));
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                controls::joined(ui, |ui| {
                    let can = !theirs || kept.yours.contains_key(a.id);
                    let own = fields::way(ui, "yours", (!theirs, can), false);
                    if own.clicked() && theirs {
                        gives = kept.yours.remove(a.id);
                    }
                    let own = fields::way(ui, "the recording's", (theirs, true), true);
                    if own.clicked() && !theirs {
                        kept.yours.insert(a.id.to_owned(), of(&bound));
                        gives = Some(of(recorded));
                    }
                });
            });
        });
        if let Some(gives) = gives {
            self.held[0].given.extend(gives);
            self.takes = true;
        }
    }

    /// The wires of `of`, or what it reads, and its settings.
    fn table(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        stack: &Stack<'_>,
        of: &Table<'_>,
        (seen, there): (&(&Viewer, Range<i64>), Option<&Configured<'_>>),
    ) -> Did {
        let mut did = Did::default();
        if !of.alone {
            ui.label(RichText::new(&of.called).color(p.ink));
        }
        if let Some(read) = read_by(&of.table) {
            let read = self.called(stack, read);
            ui.add(Label::new(quiet(p, format!("reads {read}"))).truncate());
        } else if of.def.wire_input().is_some() {
            did |= self.wires(ui, p, stack, of, seen);
        }
        let known = there.map(|a| held(a.definition, a.bound));
        let known = known.as_deref().unwrap_or(&of.table.settings);
        // One the recording's tables don't hold is held against its decoder's defaults.
        let added = there.is_some_and(|a| a.recorded.is_none());
        let recorded = there.and_then(|a| a.recorded.as_deref()).unwrap_or(&[]);
        let find = |list: &[(String, Setting)], decl: &SettingDecl| {
            let found = list.iter().find(|(n, _)| decl.name == n.as_str());
            found.map(|(_, v)| v.clone())
        };
        let mut one = |ui: &mut Ui, decl: &SettingDecl| {
            let now = find(known, decl).or_else(|| default_of(decl));
            let recorded = find(recorded, decl).filter(|v| now.as_ref() != Some(v));
            let key = (of.t, decl.name.to_string());
            let given = &mut self.held[of.t].given;
            let was = given.get(&key.1).cloned();
            let was = was.or_else(|| Some(value_of(decl, now.as_ref()?)));
            let Some(mut value) = was else {
                return;
            };
            let marked = (self.refused.as_ref()).is_some_and(|(_, at)| at.as_ref() == Some(&key));
            let says = fields::Says {
                decl,
                differs: recorded.is_some() || (added && now != default_of(decl)),
                recorded: recorded.map(|v| settings::said(decl, &v)),
                marked,
            };
            let (now, first) = fields::setting(ui, p, &says, &mut value);
            if now.changed {
                given.insert(key.1.clone(), value);
            }
            did |= now;
            self.focus_on(first.as_ref(), Some(key));
        };
        // Two of the tables can have a setting of the same name.
        ui.push_id(of.t, |ui| fields::grid(ui, &of.settings, &mut one));
        did
    }

    /// What the analysis of this `id` is called, one that is there or that is added with it.
    fn called<'a>(&'a self, stack: &'a Stack<'_>, id: &'a str) -> &'a str {
        let own = match &self.of {
            Of::Adds(_, tables) => tables.iter().find(|t| t.id == id),
            Of::There(..) => None,
        };
        let own = own.map(|t| t.label.as_deref().unwrap_or(stack.own_name(t)));
        own.or_else(|| Some(stack.analysis(id)?.1.label))
            .unwrap_or(id)
    }

    /// The focus to `control`, the setting at `at` or a wire, where the form asks for that.
    fn focus_on(&mut self, control: Option<&Response>, at: Option<At>) {
        let wanted = match &self.focus {
            Some(Focus::First) => true,
            Some(Focus::Setting(wanted)) => at.as_ref() == Some(wanted),
            None => false,
        };
        if let Some(control) = control.filter(|_| wanted) {
            control.request_focus();
            self.focus = None;
        }
    }

    /// How many of `run`, the lines at this place among those of `of`, it shows.
    fn count(&self, of: &Table<'_>, (run, l): (usize, &LinesDecl)) -> u8 {
        let covering = l.covering(|k| has(&of.table, &l.ports[k].name));
        let chosen = self.lines.get(&(of.t, run)).copied();
        chosen.map_or(covering, |chosen| chosen.max(covering))
    }

    /// What the runs of lines of `of` lack, by their places, and whether each wire has the channel it
    /// needs.
    fn is_ready(&self, of: &Table<'_>) -> bool {
        if read_by(&of.table).is_some() {
            return true;
        }
        let lacks = |(run, l)| lacking(&of.table, l, self.count(of, (run, l))).is_some();
        if of.def.lines.iter().enumerate().any(lacks) {
            return false;
        }
        let needs = |k: usize| {
            let past = |(run, l): (usize, &LinesDecl)| {
                let count = usize::from(self.count(of, (run, l)));
                l.places().skip(count).any(|place| place == k)
            };
            !of.def.ports[k].optional && !of.def.lines.iter().enumerate().any(past)
        };
        (of.def.ports.iter().enumerate()).all(|(k, p)| has(&of.table, &p.name) || !needs(k))
    }

    /// The wires of `of`, each with its channel and a small trace of it.
    fn wires(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        stack: &Stack<'_>,
        of: &Table<'_>,
        (viewer, window): &(&Viewer, Range<i64>),
    ) -> Did {
        let mut did = Did::default();
        let facts = viewer.facts();
        let words = (of.def.ports.iter().map(|p| p.called().to_string()))
            .chain(of.def.lines.iter().map(|l| l.name.to_string()));
        let rows = fields::Wires::new(ui, p, words);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = fields::WIRES_APART;
            for (k, port) in of.def.ports.iter().enumerate() {
                let mut runs = of.def.lines.iter().enumerate();
                let run = runs.find(|(_, l)| l.places().contains(&k));
                let count = run.map_or(0, |run| self.count(of, run));
                if let Some((r, l)) =
                    run.filter(|(_, l)| l.places().start == k && l.counts.len() > 1)
                {
                    let mut chosen = count;
                    rows.count(ui, (of.t, l), &mut chosen);
                    self.lines.insert((of.t, r), chosen);
                    if chosen != count {
                        // Those it no longer shows give up their channels.
                        let past = l.ports.iter().skip(chosen.into());
                        for port in past.filter(|port| has(&of.table, &port.name)) {
                            (self.held[of.t].inputs).insert(port.name.to_string(), None);
                        }
                        did |= Did::chose();
                    }
                }
                if run.is_some_and(|(_, l)| k - l.places().start >= usize::from(count)) {
                    continue;
                }
                let was = channel(&of.table, &port.name);
                let mut channel = was.map(str::to_owned);
                let place = |c: &str| facts.channels.iter().position(|f| f.name == c);
                let wire = Wire {
                    called: &of.called,
                    port,
                    trace: was.and_then(place).map(|c| (c, window.clone())),
                };
                let pictures = (&mut self.pictures, *viewer);
                let chooser = rows.wire(ui, stack, (of.t, &wire), &mut channel, pictures);
                self.focus_on(Some(&chooser), None);
                if channel.as_deref() != was {
                    (self.held[of.t].inputs).insert(port.name.to_string(), channel);
                    did |= Did::chose();
                }
                // Under the last of them, what so many lack.
                let last = run.filter(|(_, l)| k - l.places().start + 1 == usize::from(count));
                if let Some(why) = last.and_then(|(_, l)| lacking(&of.table, l, count)) {
                    rows.past(ui, quiet(p, why));
                }
            }
        });
        did
    }

    /// What puts it on, where it is `ready`, as `entered` does; and what goes back to the list.
    fn puts(&mut self, ui: &mut Ui, p: &Palette, (ready, entered): (bool, bool)) -> Act {
        ui.horizontal(|ui| {
            let put = modal::primary(ui, p, ready, "Put it on");
            let another = ui.button("Another one");
            // With no wire and no setting, it asks for nothing.
            self.focus_on(Some(if ready { &put } else { &another }), None);
            self.takes |= put.clicked() || (entered && ready);
            match another.clicked() {
                true => Act::Back,
                false => Act::Keep,
            }
        })
        .inner
    }

    /// The next change that has the decode as it holds it, once it is drawn.
    pub fn make(&mut self, ctx: &Context, stack: &Stack<'_>) -> Made {
        if let Some(done) = self.answered(stack) {
            return done;
        }
        if !self.takes {
            return Made::Nothing;
        }
        ctx.request_repaint();
        self.next(stack)
    }

    /// `make`, for one whose sheet is shut.
    pub fn make_left(&mut self, stack: &Stack<'_>) -> Made {
        if let Some(done) = self.answered(stack) {
            return done;
        }
        if self.takes {
            let next = self.next(stack);
            if !matches!(next, Made::Nothing) {
                return next;
            }
        }
        Made::Done
    }

    /// Takes in what came of the change it asked for. What to say to that where there is nothing
    /// more to do now: it waits for that change still, or that was all.
    fn answered(&mut self, stack: &Stack<'_>) -> Option<Made> {
        if !stack.settled {
            return Some(Made::Nothing);
        }
        let sent = self.sent.take()?;
        if let Some(why) = stack.refused {
            self.refused = Some((why.to_owned(), None));
            self.takes = false;
            return None;
        }
        self.refused = None;
        match sent {
            Sent::Add => return Some(Made::Done),
            Sent::Name(typed) => _ = self.name.take_if(|name| *name == typed),
            // What the reader chose since stays held, for the change after it.
            Sent::Edit(made) => {
                let held = &mut self.held[0];
                held.inputs
                    .retain(|port, c| made.inputs.get(port) != Some(c));
                held.given.retain(|name, v| made.given.get(name) != Some(v));
            }
        }
        None
    }

    fn next(&mut self, stack: &Stack<'_>) -> Made {
        let there = self.id().and_then(|id| stack.analysis(id));
        let made = match there {
            Some((k, a)) => {
                if let Some(change) = self.names(stack, k, a) {
                    return Made::Change(change);
                }
                self.edits(stack, k, a)
            }
            None => self.added(stack).map(|recipe| Some(Change::Add(recipe))),
        };
        self.takes = false;
        match made {
            Ok(Some(change)) => {
                self.sent = Some(match &change {
                    Change::Add(_) => Sent::Add,
                    _ => Sent::Edit(self.held[0].clone()),
                });
                Made::Change(change)
            }
            Ok(None) => Made::Nothing,
            Err((why, at)) => {
                // Told once: the reader can leave the field as it is.
                let told = (self.refused.as_ref()).is_some_and(|(_, was)| *was == Some(at.clone()));
                self.focus = (!told).then(|| Focus::Setting(at.clone()));
                self.refused = Some((why, Some(at)));
                Made::Nothing
            }
        }
    }

    /// The change that has analysis `k`, `a`, called what is typed.
    fn names(&mut self, stack: &Stack<'_>, k: usize, a: &Configured<'_>) -> Option<Change> {
        let typed = self.name.clone()?;
        let table = stack.recipe.analyses.iter().find(|t| t.id == a.id)?;
        let to = named(&typed, stack.own_name(table));
        if to.as_deref() == a.named {
            self.name = None;
            return None;
        }
        self.sent = Some(Sent::Name(typed));
        Some(Change::Name(k, to))
    }

    /// The change that has analysis `k`, `a`, on the channels and with the settings it holds: none
    /// where they are as bound, or while a wire still needs its channel. Or what a setting takes, for
    /// one that isn't what it takes.
    fn edits(
        &mut self,
        stack: &Stack<'_>,
        k: usize,
        a: &Configured<'_>,
    ) -> Result<Option<Change>, (String, At)> {
        let tables = self.tables(stack);
        let Some(of) = tables.first() else {
            return Ok(None);
        };
        let bound = held(a.definition, a.bound);
        let mut values = bound.clone();
        for (name, v) in self.given(of)? {
            match values.iter_mut().find(|(n, _)| *n == name) {
                Some(slot) => slot.1 = v,
                None => values.push((name, v)),
            }
        }
        let was = |port: &str| {
            let input = a.inputs.iter().find(|(n, _)| n == port);
            input.and_then(|(_, i)| channel_of(i))
        };
        let moved: Vec<(String, Option<String>)> = (self.held[0].inputs.iter())
            .filter(|(port, c)| was(port) != c.as_deref())
            .map(|(port, c)| (port.clone(), c.clone()))
            .collect();
        if moved.is_empty() && values == bound {
            self.held[0] = Held::default();
            self.refused = None;
            return Ok(None);
        }
        let ready = self.is_ready(of);
        Ok(ready.then_some(Change::Edit(k, moved, values)))
    }

    /// What it holds for the settings of `of`.
    fn given(&self, of: &Table<'_>) -> Result<Vec<(String, Setting)>, (String, At)> {
        let given = &self.held[of.t].given;
        let each = of.settings.iter().filter_map(|decl| {
            let name = decl.name.to_string();
            let v = given.get(&name)?;
            Some(match setting_of(decl, v) {
                Ok(v) => Ok((name, v)),
                Err(takes) => Err((format!("{}: {takes}", settings::named(decl)), (of.t, name))),
            })
        });
        each.collect()
    }

    /// The tables to add: with the settings that aren't their decoder's defaults, and the name typed
    /// where there is one table.
    fn added(&self, stack: &Stack<'_>) -> Result<Recipe, (String, At)> {
        let mut analyses = vec![];
        for of in self.tables(stack) {
            let given = self.given(&of)?;
            let mut table = of.table;
            for (name, v) in given {
                table.settings.retain(|(n, _)| *n != name);
                let decl = of.settings.iter().find(|d| d.name == name.as_str());
                if decl.and_then(|decl| default_of(decl)).as_ref() != Some(&v) {
                    table.settings.push((name, v));
                }
            }
            if let Some(typed) = self.name.as_ref().filter(|_| of.alone) {
                table.label = named(typed, stack.own_name(&table));
            }
            analyses.push(table);
        }
        Ok(Recipe { analyses })
    }
}

/// `was`, a table's inputs, on the channels that `held` gives it.
fn inputs(was: &[(String, Input)], held: &Held) -> Vec<(String, Input)> {
    let mut now = was.to_vec();
    for (port, c) in &held.inputs {
        now.retain(|(n, _)| n != port);
        if let Some(c) = c {
            now.push((port.clone(), Input::Channel(c.clone())));
        }
    }
    now
}

fn channel_of(input: &Input) -> Option<&str> {
    match input {
        Input::Channel(c) => Some(c),
        Input::Analysis(_) => None,
    }
}

/// The channel that `table` has `port` on.
fn channel<'t>(table: &'t Planned, port: &str) -> Option<&'t str> {
    let (_, input) = table.inputs.iter().find(|(n, _)| n == port)?;
    channel_of(input)
}

fn has(table: &Planned, port: &str) -> bool {
    channel(table, port).is_some()
}

/// What `count` of the lines `l` lack in `table`.
fn lacking(table: &Planned, l: &LinesDecl, count: u8) -> Option<String> {
    let checked = l.check(count, |k| has(table, &l.ports[k].name));
    checked.err().map(|wrong| wrong.to_string())
}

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

/// What the pass of `a` has decoded, or why it may decode nothing while it has decoded none. Where its
/// decoder stopped it says why, whole on hover: longer, it moves nothing in a form that is open.
fn passed(ui: &mut Ui, p: &Palette, a: &Configured<'_>) {
    let why = a.why_none.as_deref();
    match why.filter(|_| a.items == 0 && !a.stopped) {
        Some(why) => ui.add(Label::new(quiet(p, why)).wrap()),
        None => {
            let pass = quiet(p, a.pass.as_str()).font(p.figures.clone());
            ui.add(Label::new(pass).truncate())
        }
    };
}

/// What the decoder is and reads, where its result comes from, its citations, and what the settings do.
fn more(
    ui: &mut Ui,
    p: &Palette,
    stack: &Stack<'_>,
    tables: &[Table<'_>],
    there: Option<&Configured<'_>>,
) {
    let settings = tables.iter().flat_map(|t| &t.settings);
    let mut told = settings.filter(|d| d.about.is_some()).peekable();
    if there.is_none() && told.peek().is_none() {
        return;
    }
    let words = WidgetText::from(RichText::new("More").color(p.ink));
    CollapsingHeader::new(words).show_unindented(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        if let Some(a) = there {
            let def = a.definition;
            let on = a.reads.and_then(|r| stack.analyses.get(r));
            let on = on.map_or_else(String::new, |on| format!(", reading {}", on.label));
            let what = format!("{} decoder, version {}{on}", def.name, def.version);
            ui.add(Label::new(quiet(p, what)).wrap())
                .on_hover_text(format!("{} {}", def.name, def.version));
            // In plain words, the worker's on hover.
            ui.add(Label::new(quiet(p, a.record_said.as_str())).wrap())
                .on_hover_text(format!("{}\n{}", a.record_said, a.record));
            cited(
                ui,
                p,
                (stack.cited.iter()).filter(|(c, _)| cited_id(c) == a.id),
            );
        }
        for decl in told {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(settings::named(decl)).color(p.ink));
                let about = decl.about.as_deref().unwrap_or_default();
                ui.add(Label::new(fields::small(ui, quiet(p, about))).wrap());
            });
        }
    });
}

/// What is done with the rows of `a`, which stand at `place` among the others.
fn row(ui: &mut Ui, p: &Palette, a: &Configured<'_>, place: Option<&Place>) -> Act {
    let says = format!("Take off {}, and every decoder that reads it", a.label);
    let off = Entry::new(Mark::Bin, "Take it off").says(Some(&says));
    sheet::group(ui, p, |ui| {
        let placing = place.and_then(|place| sheet::places(ui, p, place));
        match off.show(ui, p) {
            true => Act::Remove,
            false => placing.map_or(Act::Keep, Act::Place),
        }
    })
}
