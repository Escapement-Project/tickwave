//! What an article goes to and what its card is of: a citation comes to an item, which the decode's
//! state then has selected, to a note, or to nothing.

use egui::Context;
use escapement_tickwave_view::format::annotations::Annotation;
use escapement_tickwave_view::notes::{around, text};
use escapement_tickwave_view::readouts::format_interval;

use super::Article;
use super::notes::noted;
use super::reads::Says;
use super::sight::Sight;
use crate::Window;
use crate::shelf::alone;
use crate::shelf::{Note, NoteCard};
use crate::viewer::Viewer;

/// What the card is of in place of the item selected.
#[derive(Default)]
pub(super) enum Stands {
    #[default]
    Item,
    Note(Box<Noted>),
    /// Nothing, and why.
    Nowhere(String),
}

pub(super) struct Noted {
    id: String,
    note: Note,
    card: NoteCard,
}

/// A citation on its way to be what is selected.
pub(crate) struct Going {
    citation: String,
    /// An alias's own words are asked for, not the item it names.
    words: bool,
    /// The app's page scrolls there too.
    page: bool,
}

impl Going {
    pub fn to(citation: String) -> Self {
        Self {
            citation,
            words: false,
            page: false,
        }
    }

    /// `to`, for a press elsewhere in the app's page.
    pub fn there(citation: String) -> Self {
        Self {
            page: true,
            ..Self::to(citation)
        }
    }

    pub fn words(citation: String) -> Self {
        Self {
            words: true,
            ..Self::to(citation)
        }
    }
}

impl Stands {
    pub fn card(&self) -> alone::Stands<'_> {
        match self {
            Self::Item => alone::Stands::Item,
            Self::Note(noted) => alone::Stands::Note(&noted.note, &noted.card),
            Self::Nowhere(why) => alone::Stands::Nowhere(why),
        }
    }

    /// The id of the note it is of.
    pub fn note(&self) -> Option<&str> {
        match self {
            Self::Note(noted) => Some(&noted.id),
            _ => None,
        }
    }
}

impl Article {
    /// Goes on to what it is on its way to, as far as that is read by now.
    pub(super) fn arrive(&mut self, ctx: &Context) {
        self.measure(ctx);
        let Some(going) = &self.going else {
            return;
        };
        let decode = self.decoded.as_ref().map(|(decode, _)| decode);
        let reads = (&self.viewer, decode);
        let figure = match self.reads.cite(ctx, reads, &going.citation, None) {
            Says::Is(figure) => figure,
            Says::No(_, why) => {
                self.stands = Stands::Nowhere(why.to_owned());
                self.sight = Some(Sight::new(going.page));
                self.going = None;
                return;
            }
            // What is there stays, as in a page.
            Says::Waits(..) => return,
        };
        let note = figure.note;
        self.sight = Some(Sight::new(going.page));
        // Where the graph is easing to already, of a note pressed on it.
        let length = self.viewer.facts().length;
        self.state.window = Window::At(around(note.start, note.end, length, 1));
        // An item cited by its own citation has no note.
        let own = note.target.is_some() || figure.item.is_none();
        self.state.note = own.then(|| note.id.clone());
        match (figure.item, &mut self.decoded) {
            (Some(item), Some((decode, state))) if !going.words => {
                self.stands = Stands::Item;
                state.chosen.selected = Some(item);
                state.chosen.gone = false;
                decode.bring_row(state, true);
            }
            _ => {
                let card = card(&self.viewer, note);
                self.stands = Stands::Note(Box::new(Noted {
                    id: note.id.clone(),
                    note: noted(note, true),
                    card,
                }));
                if let Some((_, state)) = &mut self.decoded {
                    state.chosen.selected = None;
                }
            }
        }
        self.going = None;
    }

    /// Reads what the note on the card measures, or those on an item's do.
    fn measure(&mut self, ctx: &Context) {
        let decode = self.decoded.as_ref().map(|(decode, _)| decode);
        let of = (&self.viewer, decode);
        let mut read = |id: &str| {
            // Its channels come with it, in as few columns as there are.
            let Says::Is(figure) = self.reads.cite(ctx, of, id, Some(1)) else {
                return None;
            };
            let says = |(on, r): &(String, _)| said(on, r);
            Some(figure.channels?.measure.as_ref().map(says))
        };
        let on = std::mem::take(&mut self.notes.on_item);
        let on = on
            .into_iter()
            .filter_map(|n| Some((n, read(self.notes.id(n)?)??)));
        self.notes.figures = on.collect();
        if let Stands::Note(noted) = &mut self.stands
            && noted.card.reads.as_deref() == Some("")
            && let Some(says) = read(&noted.id)
        {
            noted.card.reads = says;
        }
    }

    /// Takes the card away, and what was selected with it.
    pub(super) fn unselect(&mut self) {
        (self.stands, self.going, self.state.note) = (Stands::Item, None, None);
        if let Some((_, state)) = &mut self.decoded {
            state.chosen.selected = None;
            state.chosen.gone = false;
        }
    }

    /// Whether anything has a card.
    pub(super) fn carded(&self) -> bool {
        let item = |chosen: &crate::Chosen| chosen.selected.is_some() || chosen.gone;
        match &self.stands {
            Stands::Item => (self.decoded.as_ref()).is_some_and(|(_, state)| item(&state.chosen)),
            Stands::Note(_) | Stands::Nowhere(_) => true,
        }
    }
}

/// What a measure reads of channel `on`, in words.
pub(super) fn said(on: &str, reading: &escapement_tickwave_view::readouts::Reading) -> String {
    format!("{on} {} {}", reading.value, reading.note)
}

/// What the card of `note` says.
fn card(viewer: &Viewer, note: &Annotation) -> NoteCard {
    let facts = viewer.facts();
    let time = |t| format_interval(t, facts.timebase, facts.step);
    let long = note.end.map_or(0, |end| end.saturating_sub(note.start));
    let heading = Some(text(note)).filter(|text| !text.is_empty());
    let heading = heading.unwrap_or_else(|| note.id.clone());
    // Its `number` is in the heading.
    let own = note.values.iter().flatten();
    let own = own.filter(|(name, _)| *name != "number");
    let own = own.map(|(name, is)| (name.as_str(), Some(is.clone())));
    let figures = own
        .chain([("id", (note.id != heading).then(|| note.id.clone()))])
        .chain([("kind", note.kind.clone())])
        .chain([("channels", Some(note.channels.join(", ")))]);
    let given = |(name, says): (&str, Option<String>)| {
        let says = says.filter(|says| !says.is_empty())?;
        Some((name.to_owned(), says))
    };
    let place = |name: &String| facts.channels.iter().position(|c| c.name == *name);
    NoteCard {
        when: (time(note.start), (long > 0).then(|| time(long))),
        reads: note.measure.as_ref().map(|_| String::new()),
        text: (note.text.as_deref().map(str::trim))
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        figures: figures.filter_map(given).collect(),
        channels: note.channels.iter().filter_map(place).collect(),
        heading,
        ..NoteCard::default()
    }
}
