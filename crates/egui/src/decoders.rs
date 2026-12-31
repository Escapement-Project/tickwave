//! The sheet for a view's decoders. `DecodeState::add_row` drops it down on the list of what can have
//! a row (`list`), where a decoder picked gives way to its form; a decoder's name, on that decoder's
//! own form (`form`), which acts at once: a choice as it is made, what is typed on Enter or as the
//! field is left. One being added is put on as a whole. A refusal keeps the form open, saying why and
//! marking the setting it names.

use std::cell::{Cell, OnceCell};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use egui::{Context, Key, Label, Response, RichText, Ui};
use escapement_tickwave_decode::recipe::{Analysis as Planned, Input, Recipe, Registry};
use escapement_tickwave_decode::{Bound, Definition, Setting, SettingDecl};
use escapement_tickwave_present::decoding::settings::Typed;
use escapement_tickwave_present::decoding::{Change, Offer, Running};

use self::form::{Act, Form, Made};
pub(crate) use self::list::Decoders;
use self::list::{List, Taken};
pub use self::list::{OtherRows, RowAsk};
use escapement_tickwave_view::ChannelInfo;
use escapement_tickwave_words::tr;

use crate::graph::{Place, Shown};
use crate::layout::Name;
use crate::palette::Palette;
use crate::sheet::{Back, Sheet};
use crate::viewer::{Facts, Viewer};

mod fields;
mod form;
mod list;

/// One analysis as the sheet shows it.
pub(crate) struct Configured<'a> {
    /// Its id in the recipe, and what its recipe table binds each port to.
    pub id: &'a str,
    pub inputs: &'a [(String, Input)],
    /// Its track's name, and what the reader or the recording called it in place of its decoder's.
    pub label: &'a str,
    pub named: Option<&'a str>,
    pub definition: &'a Definition,
    pub bound: &'a Bound,
    /// The analysis it reads, by its place among the sheet's.
    pub reads: Option<usize>,
    /// How far its pass has come, as a line (`Running::pass_says`), and whether its decoder broke a
    /// rule and stopped there, which the line then says.
    pub pass: String,
    pub stopped: bool,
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
    /// against: None for an analysis the reader added.
    pub recorded: Option<Vec<(String, Setting)>>,
}

/// The names the recording's channels show under, by those they were recorded with: read from `facts`
/// and the host's `names` (`Graph::names`) once one is asked for.
pub(crate) struct ShownNames<'a> {
    names: &'a [(usize, &'a str)],
    facts: &'a Facts,
    by_own: OnceCell<HashMap<&'a str, Name<'a>>>,
}

impl<'a> ShownNames<'a> {
    pub(crate) fn new(names: &'a [(usize, &'a str)], facts: &'a Facts) -> Self {
        Self {
            names,
            facts,
            by_own: OnceCell::new(),
        }
    }

    pub(crate) fn of<'c>(&'c self, own: &'c str) -> Name<'c> {
        let by_own = self.by_own.get_or_init(|| {
            let channels = self.facts.channels.iter().enumerate();
            channels
                .map(|(c, info)| (info.name.as_str(), Name::of(self.names, self.facts, c)))
                .collect()
        });
        by_own.get(own).copied().unwrap_or(Name {
            shown: own,
            whole: own,
        })
    }
}

/// What the sheet shows and changes.
pub(crate) struct Stack<'a> {
    pub analyses: Vec<Configured<'a>>,
    pub registry: &'a Registry,
    /// The recording's channels a wire port can read, by name.
    pub channels: &'a [String],
    pub names: &'a ShownNames<'a>,
    /// The last change asked for is made or refused, and another can be. Why it was refused.
    pub settled: bool,
    pub refused: Option<&'a str>,
    /// Each decoded item the sidecar cites, and where it stands: current, pending or missing,
    /// and why.
    pub cited: Vec<(String, String)>,
    /// The analyses as they run, and as the reader has them: what the list offers to add
    /// (`Running::fits`, `not_bound`).
    pub running: &'a Running,
    pub recipe: &'a Recipe,
    /// The graph as last drawn, and the recording's channels, where the host moves the graph's rows for
    /// a form (`OtherRows::places`).
    pub graph: Option<(&'a Shown, &'a [ChannelInfo])>,
    /// The ids of the analyses without rows.
    pub hidden: &'a [String],
}

impl Stack<'_> {
    /// The name channel `c` shows under, `c` its name in the recording, and its whole one.
    fn name<'c>(&'c self, c: &'c str) -> Name<'c> {
        self.names.of(c)
    }

    /// The settings of `def` a form shows for `table`, one of the form's `tables`: those that apply
    /// to the input it reads, every one where that isn't known.
    fn settings<'d>(
        &self,
        def: &'d Definition,
        table: &Planned,
        tables: &[Planned],
    ) -> Vec<&'d SettingDecl> {
        let input = match read_by(table) {
            Some(x) => (tables.iter().chain(&self.recipe.analyses))
                .find(|a| a.id == x)
                .and_then(|a| def.upstream_input(&a.decoder))
                .map(|(i, _)| i),
            None => def.wire_input(),
        };
        (def.settings.iter())
            .filter(|d| input.is_none_or(|i| d.applies_to(i)))
            .collect()
    }

    /// The decoder `table` names, where the registry has it.
    fn definition(&self, table: &Planned) -> Option<&Definition> {
        let entry = self.registry.find(&table.decoder, table.version)?;
        Some(entry.definition())
    }

    /// What the decoder of `table` is called where nobody has named it.
    fn own_name<'t>(&'t self, table: &'t Planned) -> &'t str {
        (self.registry.find(&table.decoder, table.version))
            .map_or(&table.decoder, |entry| &entry.label)
    }

    /// What the list offers (`Running::offers`).
    fn offers(&self) -> Vec<Offer> {
        (self.running).offers(self.registry, self.recipe, |c| self.name(c).shown)
    }

    /// Where the rows of `a` stand among the graph's, by a wire of the decoder it is stacked on.
    fn place_of(&self, a: &Configured<'_>) -> Option<&Place> {
        let mut base = a;
        while let Some(under) = base.reads {
            base = self.analyses.get(under)?;
        }
        let (shown, channels) = self.graph?;
        let wire = base.inputs.iter().find_map(|(_, i)| match i {
            Input::Channel(c) => channels.iter().position(|of| of.name == *c),
            Input::Analysis(_) => None,
        });
        shown.place_of(wire?)
    }

    /// The analyses without rows, by their places.
    fn hidden(&self) -> impl Iterator<Item = (usize, &Configured<'_>)> {
        let all = self.analyses.iter().enumerate();
        all.filter(|(_, a)| self.hidden.iter().any(|id| id == a.id))
    }

    fn analysis(&self, id: &str) -> Option<(usize, &Configured<'_>)> {
        (self.analyses.iter().enumerate()).find(|(_, a)| a.id == id)
    }
}

/// The analysis that `table` reads, by its id, where it reads one.
fn read_by(table: &Planned) -> Option<&str> {
    (table.inputs.iter()).find_map(|(_, i)| match i {
        Input::Analysis(x) => Some(x.as_str()),
        Input::Channel(_) => None,
    })
}

/// What the forms of a decode keep from one to the next.
#[derive(Debug, Default)]
struct Kept {
    /// The settings the reader had before the recording's, by analysis and by name: "yours" has them
    /// back.
    yours: BTreeMap<String, BTreeMap<String, Typed>>,
    /// The module each decoder came from that isn't built in, by its decoder's name.
    modules: BTreeMap<String, String>,
}

/// What the sheet keeps between frames, and what else was asked of the decode.
#[derive(Debug, Default)]
pub(crate) struct DecodersState {
    open: Option<Open>,
    /// The forms whose sheets are shut, until what was typed in them is made.
    left: Vec<Form>,
    pub(crate) list: List,
    kept: Kept,
    /// A change asked for outside the forms, for the next frame.
    pub(crate) change: Option<Change>,
    /// The recording's settings in place of the reader's, or with false, the reader's back.
    pub(crate) switch: Option<bool>,
    /// Why what was typed in a form that is gone by now wasn't made, until the host has it.
    pub(crate) refused: Option<String>,
    /// The pass the sheet was last shown in.
    pub(crate) pass: u64,
    pub(crate) back: Back,
}

#[derive(Debug)]
struct Open {
    /// The control that opened it, which it stands by, as last laid out.
    by: Response,
    /// In place of the list.
    form: Option<Form>,
}

impl Open {
    fn title(&mut self, stack: Option<&Stack<'_>>) -> String {
        match &mut self.form {
            None => tr!("Add a row").to_owned(),
            Some(form) => form.title(stack),
        }
    }
}

/// What the reader asked for in the sheet this frame.
#[derive(Default)]
pub(crate) struct Asks {
    pub row: Option<RowAsk>,
    pub change: Option<Change>,
    /// The rows of the analysis of this id hidden, or with false shown again.
    pub hides: Option<(String, bool)>,
}

impl DecodersState {
    /// Opens the list by `by`, or shuts the sheet that `by` has open.
    pub(crate) fn add(&mut self, by: &Response) {
        if self.open.as_ref().is_some_and(|o| o.by.id == by.id) {
            return self.shut();
        }
        self.list.begin();
        self.open(by, None);
    }

    /// Opens the form of the analysis of this `id` by `by`, or shuts it where it is open.
    pub(crate) fn edit(&mut self, id: &str, by: &Response) {
        if self.is_on(id) {
            return self.shut();
        }
        // What was typed as it was shut is still in it, where that isn't made yet.
        let left = self.left.iter().position(|form| form.is_of(id));
        let form = left.map_or_else(|| Form::of(id), |k| self.left.remove(k));
        self.open(by, Some(form));
    }

    fn open(&mut self, by: &Response, form: Option<Form>) {
        if let Some(was) = self.open.take() {
            self.leave(was);
        }
        let by = by.clone();
        self.open = Some(Open { by, form });
    }

    fn shut(&mut self) {
        if let Some(was) = self.open.take() {
            was.by.request_focus();
            self.leave(was);
        }
    }

    /// What was typed in it is made still.
    fn leave(&mut self, was: Open) {
        self.left.extend(was.form.and_then(Form::left));
    }

    /// Whether the form of the analysis of this `id` is open.
    pub(crate) fn is_on(&self, id: &str) -> bool {
        let form = self.open.as_ref().and_then(|open| open.form.as_ref());
        form.is_some_and(|form| form.is_of(id))
    }

    /// Whether it has a sheet to show, or a form to have made.
    pub(crate) fn shows(&self) -> bool {
        self.open.is_some() || !self.left.is_empty()
    }

    /// Whether a form is still to read what came of the change it asked for.
    pub(crate) fn awaits(&self) -> bool {
        let open = self.open.iter().filter_map(|open| open.form.as_ref());
        open.chain(&self.left).any(Form::awaits)
    }

    /// Takes in what came of the module at `file`, which the list says where it is open.
    pub(crate) fn module_loaded(&mut self, file: &str, gave: Result<Vec<String>, String>) {
        for name in gave.iter().flatten() {
            self.kept.modules.insert(name.clone(), file.to_owned());
        }
        if self.open.as_ref().is_some_and(|open| open.form.is_none()) {
            self.list.loaded(file, gave);
        }
    }

    /// Shows the sheet where it is open, and makes what the forms hold.
    pub(crate) fn show(
        &mut self,
        ctx: &Context,
        p: &Palette,
        decoders: &Decoders<'_>,
        (viewer, window): (&Viewer, Range<i64>),
        others: &OtherRows<'_>,
    ) -> Asks {
        let mut asks = Asks {
            change: self.make_left(decoders),
            ..Asks::default()
        };
        let Some(mut open) = self.open.take() else {
            return asks;
        };
        if let Some(by) = ctx.read_response(open.by.id) {
            open.by = by;
        }
        let stack = decoders.stack();
        let escaped = ctx.input(|i| i.key_pressed(Key::Escape));
        // A form of an analysis that is gone has nothing left to say.
        let mut stays =
            !(open.form.as_ref().zip(stack)).is_some_and(|(form, stack)| form.is_gone(stack));
        let by = open.by.clone();
        let mut sheet = Sheet::new(by.id.with("tickwave decoders"), &by, open.title(stack));
        let leads = Cell::new(false);
        if open.form.as_ref().is_some_and(Form::is_new) {
            sheet = sheet.leads(tr!("Back to the list"), &leads);
        }
        let act = sheet.show(ctx, p, &mut stays, |ui| match (&mut open.form, stack) {
            (Some(form), Some(stack)) => {
                form.show(ui, p, stack, (viewer, window), others, &mut self.kept)
            }
            (Some(_), None) => Act::Keep,
            (None, _) => {
                (self.list.show(ui, p, decoders, viewer, others)).map_or(Act::Keep, Act::Take)
            }
        });
        if leads.get() {
            self.list.begin();
            open.form = None;
        }
        if self.act(ctx, act.unwrap_or(Act::Keep), &mut open, stack, &mut asks) {
            stays = false;
            by.request_focus();
        }
        if let Some((form, stack)) = open.form.as_mut().zip(stack)
            && stays
            && asks.change.is_none()
        {
            match form.make(ctx, stack) {
                Made::Nothing => {}
                Made::Change(change) => asks.change = Some(change),
                Made::Done => {
                    stays = false;
                    by.request_focus();
                }
            }
        }
        if stays {
            self.open = Some(open);
            return asks;
        }
        self.back.shut(ctx, &by);
        // Escape lets go of what is typed.
        if !escaped {
            self.leave(open);
        }
        asks
    }

    /// Does what was asked for in the sheet `open`, into `asks` where that isn't the sheet's own to do.
    /// Whether it shuts for it.
    fn act(
        &mut self,
        ctx: &Context,
        act: Act,
        open: &mut Open,
        stack: Option<&Stack<'_>>,
        asks: &mut Asks,
    ) -> bool {
        match act {
            Act::Keep => {}
            Act::Remove => {
                let form = open.form.take();
                asks.change = form.zip(stack).and_then(|(form, stack)| form.remove(stack));
            }
            Act::Place(placing) => {
                asks.row = Some(RowAsk::Placed(placing));
                ctx.request_repaint();
            }
            Act::Hide(id) => asks.hides = Some((id, true)),
            Act::Take(Taken::Tables(title, tables)) => {
                open.form = Some(Form::adds(title, tables));
                ctx.request_repaint();
            }
            Act::Take(Taken::Row(row)) => {
                asks.row = Some(row);
                return true;
            }
            Act::Take(Taken::Shown(id)) => {
                asks.hides = Some((id, false));
                return true;
            }
        }
        false
    }

    /// The change that a form whose sheet is shut makes still.
    fn make_left(&mut self, decoders: &Decoders<'_>) -> Option<Change> {
        let stack = decoders.stack()?;
        while let Some(form) = self.left.first_mut() {
            match form.make_left(stack) {
                Made::Change(change) => return Some(change),
                Made::Nothing => return None,
                Made::Done => {
                    let why = form.refused().map(|why| tr!("Not done: {why}", why));
                    self.refused = why.or(self.refused.take());
                    self.left.remove(0);
                }
            }
        }
        None
    }
}

/// The analysis a citation names: its first part, `swd` of `swd/transfer/412093311`.
fn cited_id(citation: &str) -> &str {
    citation.split('/').next().unwrap_or(citation)
}

/// Each citation of `lines` and where it stands, a line each, whatever it says, so a change of
/// state moves nothing.
fn cited<'c>(ui: &mut Ui, p: &Palette, lines: impl Iterator<Item = &'c (String, String)>) {
    let mut lines = lines.peekable();
    if lines.peek().is_none() {
        return;
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(tr!("Cited")).color(p.ink));
        for (citation, state) in lines {
            let citation = RichText::new(citation).font(p.figures.clone()).color(p.ink);
            ui.add(Label::new(citation).truncate());
            ui.add(Label::new(quiet(p, state)).truncate());
        }
    });
}

fn quiet(p: &Palette, text: impl Into<String>) -> RichText {
    RichText::new(text).color(p.ink_2)
}
