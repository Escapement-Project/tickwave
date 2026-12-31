//! A note as a reader writes it on the card: what its fields hold, what it can name and what it
//! takes of that, and whether anything would be lost with it. `card::form` draws it.

use std::collections::BTreeMap;
use std::ops::Range;

use egui::Id;
use escapement_tickwave_view::format::annotations::Role;
use escapement_tickwave_view::{ChannelInfo, ChannelKind};
use escapement_tickwave_words::{Marked, of, tr_mark};

mod added;
mod stated;

pub use added::AddedRole;
pub(super) use added::Adding;
pub(super) use stated::{At, Line, Part, Stated};

/// What a note can measure of a wire, as its file calls it.
const MEASURES: [Marked; 3] = [tr_mark!("duration"), tr_mark!("rate"), tr_mark!("period")];
const FIRST: Marked = tr_mark!("Write what happens here first");

/// What a note says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    /// As the reader typed it: empty where it is to follow from the words (`NoteForm::follows`).
    pub id: String,
    /// None while it has no place yet.
    pub start: Option<i64>,
    /// None for a point.
    pub end: Option<i64>,
    /// None for every one.
    pub channels: Vec<String>,
    pub label: String,
    pub kind: String,
    pub text: String,
    /// The role that drives its wires.
    pub paint: Option<String>,
    /// One that the reader adds with the note, which drives them then (`NoteForm::adds_roles`).
    pub role: Option<AddedRole>,
    /// A wire, and what of it is measured.
    pub measure: Option<(String, String)>,
    /// The figures it states of its own, each by its name, as typed: the sidecar's check says whether
    /// they are figures.
    pub values: BTreeMap<String, String>,
    /// The note or the item it names.
    pub names: Option<String>,
}

/// What a note can name, and what it takes from that then.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    /// A note's id, or an item's citation.
    pub names: String,
    pub start: i64,
    pub end: Option<i64>,
    pub channels: Vec<String>,
    /// Any of these goes for the note's own where the reader leaves that empty.
    pub label: String,
    pub kind: String,
    pub text: String,
    /// It has a figure of its own, so a note that names it measures none.
    pub measures: bool,
}

/// What the reader asked of the form (`Asks::form`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormAsk {
    /// To have the note among the others: it holds enough for that.
    Put,
    /// To let it go, with what is in it.
    Drop,
    /// To let it go, but not what is in it before the reader has said so
    /// (`NoteForm::unfinished`). What they went to instead comes once the shelf has no form, or
    /// never, where the host says `ShelfState::stay`.
    Leave,
    /// The host's cursors on the ends it now has.
    Ends,
    /// The host's cursors away: it began with no place, and has none again.
    Unplace,
}

/// What the form of a frame says beside what the reader wrote.
pub struct Writing<'a> {
    pub form: &'a mut NoteForm,
    /// The id it gets where the reader types none.
    pub id: &'a str,
    /// The figure of each measure that `NoteForm::figures` names: none where its wire gives none
    /// there, and empty while nobody knows.
    pub figures: &'a [Option<String>],
}

struct Channel {
    name: String,
    digital: bool,
    on: bool,
}

/// `channels` as the form has them, those `on` marked.
fn listed(channels: &[ChannelInfo], on: &[String]) -> Vec<Channel> {
    let channel = |c: &ChannelInfo| Channel {
        name: c.name.clone(),
        digital: c.kind == ChannelKind::Digital,
        on: on.contains(&c.name),
    };
    channels.iter().map(channel).collect()
}

/// A field where something is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    /// One of a figure's.
    Figure(At),
    /// The name of the role that the reader adds.
    Role,
}

/// The note being written. Its host has it for as long as the reader writes, and its cursors on the
/// ends.
pub struct NoteForm {
    fresh: bool,
    pub(super) id: String,
    pub(super) label: String,
    pub(super) kind: String,
    pub(super) text: String,
    /// The recording's, in its order.
    channels: Vec<Channel>,
    paint: Option<String>,
    /// None where the host takes no new role.
    pub(super) adding: Option<Adding>,
    measure: Option<String>,
    pub(super) stated: Stated,
    /// The wire measured, where the reader chose one: else it is the first the note is on.
    wire: Option<String>,
    /// None while it has no place.
    ends: Option<(i64, Option<i64>)>,
    named: Option<Named>,
    names: bool,
    opened: Written,
    /// The fields behind More show.
    pub(super) more: bool,
    wrong: Option<String>,
    busy: bool,
    /// One of its fields takes the focus as it is next drawn, and which had it last.
    pub(super) focus: bool,
    pub(super) field: Option<Id>,
    /// The field that takes the focus next, in place of `field`.
    pub(super) spot: Option<Spot>,
}

impl NoteForm {
    /// For a note that begins as `note`, in a recording of these `channels`, and can name `named`:
    /// it does where `Written::names` says so.
    pub fn new(note: Written, named: Option<Named>, channels: &[ChannelInfo]) -> Self {
        Self::of(note, named, channels, true)
    }

    /// For the note of a file that says `note`, to have it say something else.
    pub fn change(note: Written, named: Option<Named>, channels: &[ChannelInfo]) -> Self {
        Self::of(note, named, channels, false)
    }

    fn of(note: Written, named: Option<Named>, channels: &[ChannelInfo], fresh: bool) -> Self {
        let (wire, measure) = note.measure.clone().unzip();
        let mut form = Self {
            fresh,
            channels: listed(channels, &note.channels),
            more: note.names.is_some()
                || note.paint.is_some()
                || measure.is_some()
                || !note.values.is_empty(),
            names: named.is_some() && note.names.is_some(),
            named,
            ends: note.start.map(|start| (start, note.end)),
            id: note.id,
            label: note.label,
            kind: note.kind,
            text: note.text,
            paint: note.paint,
            adding: None,
            measure,
            stated: Stated::new(note.values),
            wire,
            opened: Written::default(),
            wrong: None,
            busy: false,
            focus: true,
            field: None,
            spot: None,
        };
        form.opened = form.note();
        form
    }

    /// The reader can add a role beside `roles`, those there are: the host puts it in the file with the
    /// note (`Written::role`).
    pub fn adds_roles(mut self, roles: &[Role]) -> Self {
        self.adding = Some(Adding::beside(roles));
        self
    }

    /// The note as it stands.
    pub fn note(&self) -> Written {
        let named = self.named();
        let (start, end) = match named.map(|n| (n.start, n.end)).or(self.ends) {
            Some((start, end)) => (Some(start), end),
            None => (None, None),
        };
        let measures = end.is_some() && !named.is_some_and(|n| n.measures);
        let measure = self.measure.clone().filter(|_| measures);
        let trimmed = |t: &String| t.trim().to_owned();
        let role = self.adding.as_ref().and_then(Adding::role);
        Written {
            id: trimmed(&self.id),
            start,
            end,
            channels: named.map_or_else(|| self.on().cloned().collect(), |n| n.channels.clone()),
            label: trimmed(&self.label),
            kind: trimmed(&self.kind),
            text: trimmed(&self.text),
            paint: self.paint.clone().filter(|_| role.is_none()),
            role,
            measure: measure.map(|what| (self.wire().to_owned(), what)),
            values: self.stated.values(),
            names: named.map(|n| n.names.clone()),
        }
    }

    /// The note as the form had it when it opened, so that only what the reader changed differs
    /// from it: none for a new one.
    pub fn was(&self) -> Option<&Written> {
        (!self.fresh).then_some(&self.opened)
    }

    /// What it names now.
    pub fn named(&self) -> Option<&Named> {
        self.named.as_ref().filter(|_| self.names)
    }

    /// The words its id is made from where the reader types none.
    pub fn follows(&self) -> &str {
        let named = self.named().map_or("", |n| &n.label);
        let words = [self.label.trim(), named, self.kind.trim()];
        words.into_iter().find(|w| !w.is_empty()).unwrap_or("")
    }

    /// Whether the reader wrote something in it, or changed something of it. The ends of a new one
    /// are the cursors' as they stood.
    pub fn unfinished(&self) -> bool {
        let told = |note: Written| match self.fresh || note.names.is_some() {
            true => Written {
                start: None,
                end: None,
                ..note
            },
            false => note,
        };
        told(self.note()) != told(self.opened.clone())
    }

    /// The host's cursors stand at `ends`, a point's second none; with none placed, a note that
    /// began with no place has none. A note that names something has that one's: moved off them, it
    /// names it no more.
    pub fn moved(&mut self, ends: Option<(i64, Option<i64>)>) {
        self.ends = ends;
        if self.named().is_some_and(|n| Some((n.start, n.end)) != ends) {
            self.names = false;
        }
    }

    /// The channels it is on were shifted `by` ticks, and it goes with them.
    pub fn shift(&mut self, by: i64) {
        let shifted = |tick: i64| tick.saturating_add(by);
        self.ends = (self.ends).map(|(start, end)| (shifted(start), end.map(shifted)));
        self.opened.start = self.opened.start.map(shifted);
        self.opened.end = self.opened.end.map(shifted);
        if let Some(named) = &mut self.named {
            (named.start, named.end) = (shifted(named.start), named.end.map(shifted));
        }
    }

    /// The recording has these `channels` now.
    pub fn channels(&mut self, channels: &[ChannelInfo]) {
        let on: Vec<String> = self.on().cloned().collect();
        self.channels = listed(channels, &on);
    }

    /// The note it changes is called `id` in its file now.
    pub fn renamed(&mut self, id: &str) {
        if self.id.trim() == self.opened.id {
            self.id = id.to_owned();
        }
        self.opened.id = id.to_owned();
    }

    /// The host is putting it among the others: nothing of it changes until that says how it went.
    pub fn put(&mut self) {
        (self.busy, self.wrong) = (true, None);
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// `why` it can't be among the others, a line each. What is of a figure it states is said there.
    pub fn refused(&mut self, why: String) {
        let mut spot = None;
        let mut rest = why.lines().filter(|line| {
            let at = self.stated.refused(line).map(Spot::Figure);
            spot = spot.or(at);
            at.is_none()
        });
        let rest = Vec::from_iter(&mut rest).join("\n");
        (self.busy, self.wrong) = (false, Some(rest).filter(|rest| !rest.is_empty()));
        self.goes_to(spot);
    }

    /// The reader goes on at `spot`, or without one at the first field.
    pub(super) fn goes_to(&mut self, spot: Option<Spot>) {
        (self.focus, self.field, self.spot) = (true, None, spot);
        // What is wrong has to be in sight.
        self.more |= spot.is_some();
    }

    /// The reader goes on writing where they were.
    pub fn resume(&mut self) {
        self.focus = true;
    }

    /// As `resume`, where the reader is writing now: for a form that another takes the place of.
    pub fn stays(&mut self, ctx: &egui::Context) {
        self.focus |= self.field.is_some() && ctx.memory(|m| m.focused()) == self.field;
    }

    /// The wire whose figures it shows, over which stretch, and what each is called: the host reads
    /// them (`Writing::figures`).
    pub fn figures(&self) -> Option<(&str, Range<i64>, Vec<&str>)> {
        let (start, end) = self.ends.filter(|_| self.more && self.measured())?;
        Some((self.wire(), start..end?, self.measures().collect()))
    }

    // What its drawing reads and does ------------------------------------------------------------

    pub(super) fn fresh(&self) -> bool {
        self.fresh
    }

    pub(super) fn ends(&self) -> Option<(i64, Option<i64>)> {
        self.ends
    }

    /// Whether it began with no place, and so has none without the host's cursors.
    pub(super) fn floats(&self) -> bool {
        self.opened.start.is_none()
    }

    pub(super) fn wrong(&self) -> Option<&str> {
        self.wrong.as_deref()
    }

    /// Which of the roles there are is to drive its wires.
    pub(super) fn paint(&self) -> Option<&str> {
        let adds = self.adding.as_ref().is_some_and(|adding| adding.on);
        self.paint.as_deref().filter(|_| !adds)
    }

    pub(super) fn measure(&self) -> Option<&str> {
        self.measure.as_deref()
    }

    /// What it can name, whether it does or not.
    pub(super) fn nameable(&self) -> Option<&Named> {
        self.named.as_ref()
    }

    /// The names of the channels it is on: none for every one.
    pub(super) fn on(&self) -> impl Iterator<Item = &String> {
        self.channels.iter().filter(|c| c.on).map(|c| &c.name)
    }

    /// Whether it is on channel `c`.
    pub(super) fn is_on(&self, c: usize) -> bool {
        self.channels.get(c).is_some_and(|c| c.on)
    }

    /// Whether there is a wire for it to measure, and what it names doesn't have its own figure.
    pub(super) fn measured(&self) -> bool {
        self.wires().next().is_some() && !self.named().is_some_and(|n| n.measures)
    }

    /// The measures it offers: one that a later version of the file has too, where it has that.
    pub(super) fn measures(&self) -> impl Iterator<Item = &str> {
        let own = self.opened.measure.as_ref().map(|(_, what)| what.as_str());
        let measures = MEASURES.map(Marked::english);
        let own = own.filter(move |what| !measures.contains(what));
        measures.into_iter().chain(own)
    }

    /// The wires it can measure.
    pub(super) fn wires(&self) -> impl Iterator<Item = &str> {
        let digital = self.channels.iter().filter(|c| c.digital);
        let digital = digital.map(|c| c.name.as_str());
        let own = self.opened.measure.as_ref().map(|(wire, _)| wire.as_str());
        let is = |name: &&str| (self.channels.iter()).any(|c| c.digital && c.name == **name);
        digital.chain(own.filter(|name| !is(name)))
    }

    pub(super) fn wire(&self) -> &str {
        let first = || {
            let on = |c: &&Channel| c.digital && c.on;
            let on = self.channels.iter().find(on).map(|c| c.name.as_str());
            on.or_else(|| self.wires().next())
        };
        self.wire.as_deref().or_else(first).unwrap_or("")
    }

    pub(super) fn choose_wire(&mut self, wire: String) {
        self.wire = Some(wire);
    }

    /// Measures `what`, or nothing where it did.
    pub(super) fn press_measure(&mut self, what: &str) {
        let on = self.measure.as_deref() != Some(what);
        self.measure = on.then(|| what.to_owned());
        if on {
            self.wire = Some(self.wire().to_owned());
        }
    }

    pub(super) fn press_paint(&mut self, role: &str) {
        let on = self.paint() != Some(role);
        self.paint = on.then(|| role.to_owned());
        if let Some(adding) = &mut self.adding {
            adding.on = false;
        }
    }

    /// One that the reader adds drives them, in the place of the one there is, or no longer.
    pub(super) fn press_role(&mut self) {
        if let Some(adding) = &mut self.adding {
            adding.on = !adding.on;
            if adding.on {
                self.goes_to(Some(Spot::Role));
            }
        }
    }

    /// Puts it on channel `c` too, or takes it off; with none, on every one.
    pub(super) fn press_channel(&mut self, c: Option<usize>) {
        match c {
            Some(c) => self.channels[c].on ^= true,
            None => self.channels.iter_mut().for_each(|c| c.on = false),
        }
    }

    /// Has it name what it can, with that one's stretch and channels, or be a note of its own.
    pub(super) fn press_name(&mut self) {
        self.names = !self.names;
        if let Some(named) = self.named.as_ref().filter(|_| self.names) {
            self.ends = Some((named.start, named.end));
            for c in &mut self.channels {
                c.on = named.channels.contains(&c.name);
            }
        }
    }

    /// Takes out the figure of this key that it states.
    pub(super) fn take_figure(&mut self, key: u64) {
        let at = self.stated.take(key);
        self.goes_to(Some(Spot::Figure(at)));
    }

    /// The reader wrote: what was wrong may be so no longer.
    pub(super) fn wrote(&mut self) {
        self.wrong = None;
    }

    /// Whether it holds enough to be put among the others. Where it doesn't, it says so, but for a
    /// place, which it asks for all along.
    pub(super) fn done(&mut self) -> bool {
        if self.busy || self.ends.is_none() {
            return false;
        }
        if self.fresh && self.named().is_none() && !self.unfinished() {
            self.refused(of(FIRST).to_owned());
            return false;
        }
        let role = self.adding.as_mut().is_some_and(Adding::unready);
        let spot = match role {
            true => Some(Spot::Role),
            false => self.stated.twice().map(Spot::Figure),
        };
        if spot.is_some() {
            self.goes_to(spot);
        }
        spot.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channels() -> Vec<ChannelInfo> {
        let (analog, digital) = (ChannelKind::Analog, ChannelKind::Digital);
        let channel = |(name, kind): (&str, ChannelKind)| ChannelInfo {
            name: name.into(),
            kind,
            unit: String::new(),
            resolution: None,
            significant: None,
            unavailable: None,
        };
        [("vdd", analog), ("swclk", digital), ("swdio", digital)]
            .map(channel)
            .into()
    }

    /// A note about an item of `swdio`, which measures its own figure.
    fn about_an_item() -> NoteForm {
        let named = Named {
            names: "swd/transfer:3".into(),
            start: 100,
            end: Some(200),
            channels: vec!["swclk".into(), "swdio".into()],
            label: "Read DPIDR".into(),
            kind: "transfer".into(),
            text: String::new(),
            measures: true,
        };
        let note = Written {
            start: Some(100),
            end: Some(200),
            channels: named.channels.clone(),
            ..Written::default()
        };
        NoteForm::new(note, Some(named), &channels())
    }

    fn plain() -> NoteForm {
        let note = Written {
            start: Some(10),
            end: Some(20),
            ..Written::default()
        };
        NoteForm::new(note, None, &channels())
    }

    #[test]
    fn a_new_note_is_unfinished_only_once_something_is_written_in_it() {
        let mut form = plain();
        form.moved(Some((15, Some(40))));
        assert!(!form.unfinished(), "its ends are the cursors'");
        assert!(!form.done());
        assert_eq!(form.wrong(), Some(FIRST.english()));
        form.kind = "fault".into();
        form.wrote();
        assert!(form.unfinished() && form.done() && form.wrong().is_none());
        form.kind = "  ".into();
        assert!(!form.unfinished(), "blanks are nothing written");
    }

    /// It takes what the reader writes meanwhile, and can't be put among the others.
    #[test]
    fn a_note_with_no_place_waits_for_one_and_says_nothing_is_wrong() {
        let mut form = NoteForm::new(Written::default(), None, &channels());
        assert!(form.floats() && !form.unfinished());
        assert!(!form.done() && form.wrong().is_none());
        form.label = "Reset".into();
        form.more = true;
        assert!(form.unfinished() && !form.done() && form.wrong().is_none());
        assert_eq!((form.note().start, form.figures()), (None, None));
        form.shift(5);
        assert_eq!(form.ends(), None);
        form.moved(Some((10, Some(20))));
        assert!(form.done() && form.figures().is_some());
        form.moved(None);
        assert!(!form.done() && form.unfinished());
        assert!(!plain().floats(), "it began somewhere");
    }

    #[test]
    fn a_changed_note_is_unfinished_once_its_ends_are_others() {
        let note = Written {
            id: "reset".into(),
            start: Some(10),
            end: Some(20),
            label: "Reset".into(),
            ..Written::default()
        };
        let mut form = NoteForm::change(note.clone(), None, &channels());
        assert_eq!((form.note(), form.was()), (note.clone(), Some(&note)));
        assert!(!form.unfinished() && form.done(), "as it is, it can stay");
        form.moved(Some((10, None)));
        assert!(form.unfinished());
        form.moved(Some((10, Some(20))));
        assert!(!form.unfinished());
    }

    #[test]
    fn naming_takes_the_stretch_and_the_channels_until_an_end_moves() {
        let mut form = about_an_item();
        assert_eq!(form.note().names, None);
        form.press_channel(Some(1));
        form.moved(Some((120, Some(140))));
        form.press_name();
        let note = form.note();
        assert_eq!(note.names.as_deref(), Some("swd/transfer:3"));
        assert_eq!((note.start, note.end), (Some(100), Some(200)));
        assert_eq!(note.channels, ["swclk", "swdio"]);
        assert!(form.done(), "a name alone says enough");
        assert_eq!(form.follows(), "Read DPIDR");
        form.label = "First read".into();
        assert_eq!(form.follows(), "First read");
        form.moved(Some((100, Some(200))));
        assert!(form.named().is_some(), "the cursors on its ends");
        form.moved(Some((100, Some(210))));
        assert_eq!((form.note().names, form.note().end), (None, Some(210)));
    }

    #[test]
    fn what_has_its_own_figure_has_a_name_measure_none() {
        let mut form = about_an_item();
        form.more = true;
        form.press_measure("rate");
        let rate = || Some(("swclk".to_owned(), "rate".to_owned()));
        assert_eq!(form.note().measure, rate());
        form.press_name();
        assert_eq!((form.note().measure, form.figures()), (None, None));
        form.press_name();
        assert_eq!(form.note().measure, rate(), "as the reader had it");
        form.moved(Some((100, None)));
        assert_eq!(form.note().measure, None, "a point has no figure");
        form.press_measure("rate");
        form.moved(Some((100, Some(200))));
        assert_eq!(form.note().measure, None);
    }

    /// The recording's axis or its channels change under the note as it is written.
    #[test]
    fn a_note_goes_with_its_channels() {
        let mut form = about_an_item();
        form.press_name();
        form.shift(50);
        assert_eq!(form.ends(), Some((150, Some(250))));
        form.moved(Some((150, Some(250))));
        assert!(form.named().is_some(), "what it names was shifted too");
        assert!(form.unfinished(), "the name");
        form.press_name();
        assert!(!form.unfinished());

        let all = channels();
        form.channels(&[all[2].clone(), all[0].clone()]);
        assert_eq!(form.note().channels, ["swdio"]);
        assert!(form.is_on(0) && !form.is_on(1));
        form.channels(&all);
        assert!(!form.is_on(1), "one that went is off as it comes back");
    }

    /// The file has it under another id: what the reader typed for one stays.
    #[test]
    fn a_note_renamed_in_its_file_is_no_change() {
        let note = |id: &str| Written {
            id: id.into(),
            ..Written::default()
        };
        let mut form = NoteForm::change(note("mine"), None, &channels());
        form.renamed("mine-2");
        assert_eq!((&*form.id, form.unfinished()), ("mine-2", false));
        form.id = "typed".into();
        form.renamed("mine-3");
        assert_eq!((&*form.id, form.unfinished()), ("typed", true));
        assert_eq!(form.was().unwrap().id, "mine-3");
    }

    /// The figures are of the first wire the note is on, until the reader chooses one.
    #[test]
    fn the_wire_measured_follows_the_channels_until_it_is_chosen() {
        let mut form = plain();
        assert_eq!(form.figures(), None, "More is shut");
        form.more = true;
        let figures = Some(("swclk", 10..20, MEASURES.map(Marked::english).to_vec()));
        assert_eq!(form.figures(), figures, "of no channel, the first");
        form.press_channel(Some(0));
        form.press_channel(Some(2));
        assert_eq!(form.wire(), "swdio", "an analog channel has no edges");
        form.choose_wire("swclk".into());
        form.press_channel(Some(2));
        assert_eq!(form.wire(), "swclk");
        form.moved(Some((10, None)));
        assert_eq!(form.figures(), None);
    }
}
