//! What a host's `+ Row` drops down: a list, filtered as the reader types, of the channels that are
//! hidden and of the decoders and presets, those first that the recording's channels are named for;
//! and under it the rows that come from elsewhere: the host's own, and a decoder from a module.

use egui::{Label, RichText, Ui, UiBuilder};
use escapement_tickwave_decode::recipe::{Analysis as Planned, Input};
use escapement_tickwave_present::decoding::Offer;
use escapement_tickwave_words::{Marked, of, tr, tr_mark, tr_n};

use super::{Stack, cited, cited_id};
use crate::graph::Placing;
use crate::icons::{self, Mark};
use crate::layout::Name;
use crate::palette::Palette;
use crate::pick::{self, Choice, Pick};
use crate::sheet::{self, Entry};
use crate::viewer::Viewer;

/// How many recent picks lead the decoders.
const RECENT_AT_MOST: usize = 3;
/// How far a choice's wash reaches past the field on either side.
const REACH: f32 = 8.0;
const FROM_A_MODULE: Marked = tr_mark!("A decoder from a module…");

/// What can have a row besides decoders, for the list that `DecodeState::add_row` opens
/// (`Decode::sheet`).
#[derive(Clone, Copy, Default)]
#[non_exhaustive]
pub struct OtherRows<'a> {
    pub(crate) names: &'a [(usize, &'a str)],
    pub(crate) hidden: &'a [usize],
    pub(crate) own: &'a [Entry<'a>],
    pub(crate) places: bool,
    pub(crate) hides: bool,
}

impl<'a> OtherRows<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    /// The names channels show under, as the graph has them (`Graph::names`).
    pub fn names(mut self, names: &'a [(usize, &'a str)]) -> Self {
        self.names = names;
        self
    }

    /// The channels that have no row now, which the list offers first (`RowAsk::Shown`).
    pub fn hidden(mut self, channels: &'a [usize]) -> Self {
        self.hidden = channels;
        self
    }

    /// The host's own ways to a row, under the list (`RowAsk::Own`).
    pub fn own(mut self, entries: &'a [Entry<'a>]) -> Self {
        self.own = entries;
        self
    }

    /// With `on`, a decoder's form moves its rows among the others, and keeps them at the top where the
    /// graph can (`RowAsk::Placed`).
    pub fn places(mut self, on: bool) -> Self {
        self.places = on;
        self
    }

    /// With `on`, a decoder's form hides its rows (`DecodeState::hidden`): for a host that has the list
    /// at hand, which brings them back.
    pub fn hides(mut self, on: bool) -> Self {
        self.hides = on;
        self
    }
}

/// What the reader asked for of the rows, for the host to do (`Decode::sheet`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowAsk {
    /// These channels, which were hidden, shown again.
    Shown(Vec<usize>),
    /// One more, by the host's own way of this place among those it gave.
    Own(usize),
    /// A decoder's, with its wires, elsewhere among the others.
    Placed(Placing),
}

/// What the list keeps between frames, and what the host says to it.
#[derive(Debug, Default)]
pub(crate) struct List {
    /// The host loads modules of decoders, which has the list offer one; the reader's press of that,
    /// for the host to take; and what came of the last while the list is open.
    pub(crate) modules: bool,
    pub(crate) module_asked: bool,
    loaded: String,
    /// The decoders of that module, by name, until the list leads with what they add.
    led: Vec<String>,
    /// What was picked, by its words, latest first.
    recent: Vec<String>,
    pub(super) opening: bool,
    /// How tall the list last was with nothing said under it: what is said takes its room from that,
    /// so that nothing below moves.
    tall: f32,
}

/// What the list can offer of decoders.
pub(crate) enum Decoders<'a> {
    /// They aren't known yet.
    Waits,
    /// None can be added, and why.
    None(&'a str),
    Some(&'a Stack<'a>),
}

impl<'a> Decoders<'a> {
    pub(super) fn stack(&self) -> Option<&'a Stack<'a>> {
        match *self {
            Self::Some(stack) => Some(stack),
            Self::Waits | Self::None(_) => None,
        }
    }
}

/// What the reader took from it.
pub(super) enum Taken {
    Row(RowAsk),
    /// The hidden decoder of this analysis's id, shown again.
    Shown(String),
    /// Tables to add, by what the list calls them.
    Tables(String, Vec<Planned>),
}

/// A choice in the list.
struct Can {
    says: String,
    /// The whole of a channel's name, where a shorter one shows.
    whole: Option<String>,
    hint: Option<String>,
    mark: Mark,
    gives: Gives,
}

enum Gives {
    Hidden(Vec<usize>),
    /// The hidden decoder at this place among the analyses.
    Decoder(usize),
    /// The offer at this place.
    Offer(usize),
}

impl List {
    /// Nothing typed or said, its field to take the focus.
    pub(super) fn begin(&mut self) {
        self.opening = true;
        self.loaded.clear();
        self.led.clear();
    }

    /// Says what came of the module at `file`: the names of its decoders, which lead the list from
    /// then on, or why it gives none.
    pub(super) fn loaded(&mut self, file: &str, gave: Result<Vec<String>, String>) {
        match gave {
            Ok(names) => {
                self.loaded = match &names[..] {
                    [first, second] => {
                        tr!(
                            "Loaded {first} and {second} from {file}",
                            first,
                            second,
                            file
                        )
                    }
                    [..] if names.len() > 2 => tr_n!(
                        names.len(),
                        "Loaded {n} decoders from {file}",
                        n = names.len(),
                        file
                    ),
                    _ => tr!("Loaded {name} from {file}", name = names.concat(), file),
                };
                self.led = names;
                self.opening = true;
            }
            Err(why) => self.loaded = tr!("Couldn't load {file}: {why}", file, why),
        }
    }

    /// Has the list offer `words` first, before what it took last.
    fn lead_with(&mut self, words: Vec<String>) {
        self.recent.retain(|w| !words.contains(w));
        self.recent.splice(0..0, words);
        self.recent.truncate(RECENT_AT_MOST);
    }

    /// What a module just loaded adds leads the list.
    fn lead(&mut self, offers: &[Offer]) {
        let led = std::mem::take(&mut self.led);
        if led.is_empty() {
            return;
        }
        let adds = |o: &&Offer| o.tables.analyses.iter().any(|a| led.contains(&a.decoder));
        let words: Vec<_> = (offers.iter().filter(adds))
            .map(|o| o.says.clone())
            .collect();
        if words.is_empty() {
            self.loaded += match led.len() {
                1 => ". It reads an analysis that isn't here.",
                _ => ". They read analyses that aren't here.",
            };
        }
        self.lead_with(words);
    }

    /// The channels `hidden`, then the decoders of `stack` that are, the recent picks, and the rest of
    /// `offers`.
    fn choices(
        &self,
        hidden: &[(usize, Name<'_>)],
        stack: Option<&Stack<'_>>,
        offers: &[Offer],
    ) -> Vec<Can> {
        let now = || Some(tr!("hidden now").to_owned());
        let mut all = vec![];
        if hidden.len() > 1 {
            all.push(Can {
                says: tr_n!(hidden.len(), "All {n} hidden channels", n = hidden.len()),
                whole: None,
                hint: None,
                mark: Mark::Channel,
                gives: Gives::Hidden(hidden.iter().map(|(c, _)| *c).collect()),
            });
        }
        all.extend(hidden.iter().map(|&(c, name)| Can {
            says: name.shown.to_owned(),
            whole: name.is_short().then(|| name.whole.to_owned()),
            hint: now(),
            mark: Mark::Channel,
            gives: Gives::Hidden(vec![c]),
        }));
        let decoders = stack.into_iter().flat_map(Stack::hidden);
        all.extend(decoders.map(|(k, a)| Can {
            says: a.label.to_owned(),
            whole: None,
            hint: now(),
            mark: icons::decoder(&a.definition.name, a.reads.is_some()),
            gives: Gives::Decoder(k),
        }));
        let at = |says: &String| offers.iter().position(|o| o.says == *says);
        let recent: Vec<usize> = self.recent.iter().filter_map(at).collect();
        let rest = (0..offers.len()).filter(|k| !recent.contains(k));
        all.extend(recent.iter().copied().chain(rest).map(|k| {
            let o = &offers[k];
            Can {
                says: o.says.clone(),
                whole: None,
                hint: o.hint.clone(),
                mark: mark(&o.tables.analyses),
                gives: Gives::Offer(k),
            }
        }));
        all
    }

    /// Lays it out in the sheet: the field, the choices, what came of a module, and the rows from
    /// elsewhere; then the citations of analyses the tables lack, which adding their decoder
    /// resolves.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        decoders: &Decoders<'_>,
        viewer: &Viewer,
        others: &OtherRows<'_>,
    ) -> Option<Taken> {
        let facts = viewer.facts();
        let hidden: Vec<(usize, Name<'_>)> = (others.hidden.iter())
            .map(|&c| (c, Name::of(others.names, &facts, c)))
            .collect();
        let offers = match decoders {
            Decoders::Some(stack) => stack.offers(),
            _ => vec![],
        };
        if let Decoders::Some(_) = decoders {
            self.lead(&offers);
        }
        let can = self.choices(&hidden, decoders.stack(), &offers);
        let cannot = match decoders {
            Decoders::None(why) => Some(*why),
            _ => None,
        };
        let module = Entry::new(Mark::File, of(FROM_A_MODULE)).off(cannot);
        let module = self.modules.then_some(module);
        let ways: Vec<Entry<'_>> = others.own.iter().copied().chain(module).collect();
        let (taken, lit) = self.pick(ui, p, decoders, &can, &ways);
        let mut own = None;
        if !ways.is_empty() {
            sheet::group(ui, p, |ui| {
                for (k, way) in ways.into_iter().enumerate() {
                    let found = lit.filter(|(l, _)| *l == k);
                    let way = way.lit(found.is_some());
                    let entered = found.is_some_and(|(_, entered)| entered);
                    match k == others.own.len() {
                        true => self.module(ui, p, way, entered),
                        false if way.show(ui, p) || entered => own = Some(k),
                        false => {}
                    }
                }
            });
        }
        if let Decoders::Some(stack) = decoders {
            let here = |c: &str| stack.analyses.iter().any(|a| a.id == cited_id(c));
            cited(ui, p, (stack.cited.iter()).filter(|(c, _)| !here(c)));
        }
        if let Some(own) = own {
            return Some(Taken::Row(RowAsk::Own(own)));
        }
        Some(match &can[taken?].gives {
            Gives::Hidden(channels) => Taken::Row(RowAsk::Shown(channels.clone())),
            &Gives::Decoder(k) => Taken::Shown(decoders.stack()?.analyses[k].id.to_owned()),
            &Gives::Offer(k) => {
                let o = &offers[k];
                self.lead_with(vec![o.says.clone()]);
                Taken::Tables(o.says.clone(), o.tables.analyses.clone())
            }
        })
    }

    /// The field and the choices that match it, and under them what came of a module. The place of
    /// the choice taken; and where none matches, that of the way that does, and whether Enter took it.
    fn pick(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        decoders: &Decoders<'_>,
        can: &[Can],
        ways: &[Entry<'_>],
    ) -> (Option<usize>, Option<(usize, bool)>) {
        let choices: Vec<Choice<'_>> = (can.iter())
            .map(|c| Choice {
                whole: c.whole.as_deref(),
                hint: c.hint.as_deref(),
                by_hint: !matches!(c.gives, Gives::Offer(_)),
                mark: Some(c.mark),
                ..Choice::new(&c.says)
            })
            .collect();
        let says = match decoders {
            Decoders::Waits => Some("…".to_owned()),
            Decoders::None(why) => Some(tr!("Decoders: {why}", why)),
            Decoders::Some(_) if can.is_empty() => Some(tr!("Every row is here").to_owned()),
            Decoders::Some(_) => None,
        };
        let id = ui.make_persistent_id("tickwave rows to add");
        let name = tr!("Find a decoder, a preset or a hidden channel");
        let mut pick = Pick::new(id, "", name, &choices);
        pick.such_as = Some(tr!("I2C, CAN, a hidden channel"));
        pick.says = says.as_deref();
        pick.reach = REACH;
        let (places, words): (Vec<usize>, Vec<&str>) = (ways.iter().enumerate())
            .filter_map(|(k, way)| Some((k, way.takes()?)))
            .unzip();
        pick.under = &words;
        let said = (!self.loaded.is_empty()).then(|| {
            let words = RichText::new(&self.loaded).color(p.ink);
            Label::new(words).wrap()
        });
        let under = match &said {
            Some(_) => {
                let room = ui.available_width();
                let font = crate::modal::words_font(ui);
                let words = self.loaded.clone();
                let laid = ui.fonts_mut(|f| f.layout(words, font, p.ink, room));
                laid.size().y + ui.spacing().item_spacing.y
            }
            None => 0.0,
        };
        let waits = matches!(decoders, Decoders::Waits);
        pick.tall = match said.is_some() && self.tall > 0.0 {
            true => ((self.tall - under).max(2.0 * under), true),
            false => (pick::TALL, waits),
        };
        let opening = std::mem::take(&mut self.opening);
        let took = pick::filtered(ui, p, &pick, opening, None);
        match said {
            Some(said) => _ = ui.add(said),
            None => self.tall = took.tall,
        }
        (took.taken, took.under.map(|(k, on)| (places[k], on)))
    }

    /// The entry that has the host load a module, which leaves the sheet open for what comes of it.
    fn module(&mut self, ui: &mut Ui, p: &Palette, entry: Entry<'_>, entered: bool) {
        // It would lie over what came of the module, with the pointer still here.
        let tip = tr!("A WASM module of decoders, for this window until it closes");
        let entry = entry.says(self.loaded.is_empty().then_some(tip));
        let own = UiBuilder::new().closable();
        let pressed = ui.scope_builder(own, |ui| entry.show(ui, p)).inner;
        self.module_asked |= pressed || entered;
    }
}

fn mark(tables: &[Planned]) -> Mark {
    match tables {
        [one] => {
            let reads = one
                .inputs
                .iter()
                .any(|(_, i)| matches!(i, Input::Analysis(_)));
            icons::decoder(&one.decoder, reads)
        }
        _ => Mark::Stack,
    }
}
