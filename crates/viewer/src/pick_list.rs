//! The recordings of a set that holds several, for the reader to choose from.

use std::sync::atomic::AtomicBool;

use eframe::egui::Context;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::view::Error;

use crate::jobs::landed;
use crate::navigation::OpenAt;
use crate::sketch::Sketch;
use crate::source::{self, Hand, Item, Source};

/// How many columns each is drawn in, about two for each point of its picture.
const COLUMNS: u16 = 296;
const WITH: &str = ", with its annotations";

/// A recording of a set, to open with its sidecar's hand-written file.
#[derive(Clone, Debug)]
pub struct Member {
    pub source: Source,
    pub hand: Option<Hand>,
}

/// The recordings of a set to choose from, in the list's order.
#[derive(Debug)]
pub struct Set {
    pub members: Vec<Member>,
    /// Where the first one chosen opens.
    pub target: OpenAt,
    /// The tab shows the list, over the recording that it has open where it has one.
    pub listed: bool,
    /// The list takes the focus.
    pub focus: bool,
    /// What each looks like, the first ones first, and the next one being read.
    looks: Vec<Sketch>,
    reading: Option<Pending<Sketch>>,
}

impl Set {
    /// The set's list from `taken`'s members and the included files beside them, `items` the
    /// set's files by place.
    pub fn of(members: &[(usize, Option<usize>)], jsonl: &[usize], items: &[Item]) -> Self {
        let jsonl: Vec<&Item> = jsonl.iter().map(|&j| &items[j]).collect();
        Self {
            members: (members.iter())
                .filter_map(|&(r, h)| {
                    let source = items[r].source()?;
                    let hand = h.and_then(|h| source::hand(&items[h], &jsonl, &source.path()));
                    Some(Member { source, hand })
                })
                .collect(),
            target: OpenAt::default(),
            listed: true,
            focus: false,
            looks: Vec::new(),
            reading: None,
        }
    }

    /// What a tab with nothing open but this is called.
    pub fn name(&self) -> String {
        format!("{} recordings", self.members.len())
    }

    /// The list's lead: the web's `pickTitle`.
    pub fn title(&self) -> String {
        format!("There are {} here. Choose one to open:", self.name())
    }

    /// Has one after the other read on a worker, what they look like. Called in each frame that lists
    /// them.
    pub fn look(&mut self, ctx: &Context) {
        if let Some((_, read)) = landed(&mut self.reading, |reading| reading) {
            self.looks.push(read.unwrap_or_default());
        }
        let Some(member) = self.members.get(self.looks.len()) else {
            return;
        };
        if self.reading.is_none() {
            let member = member.clone();
            let reading =
                Pending::cancellable(ctx, "tickwave small", move |stop| member.look(stop));
            match reading {
                Ok(reading) => self.reading = Some(reading),
                Err(_) => self.looks.push(Sketch::default()),
            }
        }
    }

    /// What the one at `place` looks like, once that is known.
    pub fn looks(&mut self, place: usize) -> Option<&mut Sketch> {
        self.looks.get_mut(place)
    }
}

impl Member {
    /// What it looks like, or in place of its length and channels why it can't be said.
    fn look(&self, stop: &AtomicBool) -> Sketch {
        let facts = match Sketch::read(&self.source, COLUMNS, stop) {
            Ok(mut sketch) => {
                sketch.facts += if self.hand.is_some() { WITH } else { "" };
                return sketch;
            }
            Err(Error::Unfinished) => "Cut off before its end",
            Err(_) => "It doesn't open",
        };
        Sketch {
            facts: facts.into(),
            small: None,
        }
    }
}
