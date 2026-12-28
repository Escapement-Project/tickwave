//! The decoded item selected, and what a frame reads of each analysis's items for it: a reading of
//! each one's store, so that what is around an item costs a few lookups, however many the store holds.
//!
//! Each frame takes in what a store's change log says changed. A store not read yet, or one whose
//! log no longer reaches back to where it was read, is read `READ_AT_MOST` ids a frame, shared
//! between the analyses.

use std::ops::Range;

use escapement_tickwave_decode::{Id, Item, Revision, Schema, Span, Store};
use escapement_tickwave_present::selected::{self, Panelled, Selected};
use escapement_tickwave_present::{self as present, Found, Index, Labels, READ_AT_MOST};
use escapement_tickwave_view::format::mapping::Mapping;

use super::about::{About, Of, ReadAs};

/// How long an item is selected before what lies further around it is decoded, in seconds: not as
/// a reader steps through many.
const REST: f64 = 0.15;

/// One analysis as a frame reads it: its id, which its items' citations name it by, its name, its
/// schema, the labels its row draws it with, the store of the window's items, the analysis it is
/// stacked on, by its place, and the map that places its items' ticks on the recording's axis.
#[derive(Clone, Copy)]
pub(crate) struct Analysis<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub schema: &'a Schema,
    pub labels: &'a Labels,
    pub store: &'a Store,
    pub reads: Option<usize>,
    pub map: Mapping,
}

impl Analysis<'_> {
    /// Where an item from `start` to `end` lies on the recording's axis, one with no end at its
    /// start.
    pub(crate) fn on_axis(&self, start: i64, end: Option<i64>) -> Range<i64> {
        self.map.axis_saturating(start)..self.map.axis_saturating(end.unwrap_or(start))
    }
}

/// The item selected, which its host's tracks draw so, and what the pointer rests on in a shelf.
#[derive(Clone, Debug, Default)]
pub struct Chosen {
    /// The item selected, by the place of its analysis.
    pub selected: Option<(usize, Id)>,
    /// Where the row that draws it lies down the graph, as last drawn: the one that stands for its
    /// decoder where its own is shut away.
    pub row: Option<egui::Rangef>,
    /// What the pointer rests on in the shelf this frame: its span on its items' timeline.
    pub lit: Option<Span>,
    /// That item as the window's decode last held it, which a shelf shows once it no longer does.
    kept: Option<KeptItem>,
    /// A change of the decoders or the moves left no item where the one selected was: the shelf
    /// says so until another is selected.
    pub(crate) gone: bool,
    /// Since when, by the frames' clock, the selected item has been, and whether what lies around
    /// it was asked for.
    since: Option<((usize, Id), f64, bool)>,
    /// Each analysis's store as read, by its place, and as of what change.
    indexes: Vec<Index>,
    seen: Vec<Revision>,
    /// The frame it last read them in: a frame of several passes reads once.
    read_at: Option<u64>,
}

/// An item, and what a shelf shows of it.
#[derive(Clone, Debug)]
pub(crate) struct KeptItem {
    pub at: (usize, Id),
    pub item: Item,
    pub sel: Selected,
    pub about: About,
}

impl Chosen {
    /// Item `at`, where it is the one selected and a window's decode has held it since.
    pub(crate) fn kept(&self, at: (usize, Id)) -> Option<&Item> {
        (self.kept.as_ref()).filter(|k| k.at == at).map(|k| &k.item)
    }

    pub(crate) fn shown(&self) -> Option<&KeptItem> {
        self.kept.as_ref()
    }

    /// The stretch to decode around the item selected, for what a card says of it that the
    /// window's decode doesn't hold: once, when it has been selected for `REST`, for which a frame
    /// is asked, and only while `window` shows some of that stretch.
    pub(crate) fn lacks(&mut self, ctx: &egui::Context, window: &Range<i64>) -> Option<Range<i64>> {
        let at = self.selected?;
        let now = ctx.input(|i| i.time);
        if self.since.is_none_or(|(of, ..)| of != at) {
            self.since = Some((at, now, false));
        }
        let (_, since, asked) = self.since.as_mut().filter(|(.., asked)| !asked)?;
        let kept = self.kept.as_ref().filter(|k| k.at == at)?;
        let reach = kept.about.moment.as_ref()?.lacks()?;
        if reach.end <= window.start || window.end <= reach.start {
            return None;
        }
        let left = *since + REST - now;
        if left > 0.0 {
            ctx.request_repaint_after_secs(left as f32);
            return None;
        }
        *asked = true;
        Some(reach.clone())
    }

    /// The items of `id`'s kind just before and after it, as read of analysis `a`'s store
    /// (`Index::neighbours`).
    pub(crate) fn neighbours(&self, (a, id): (usize, Id)) -> (Option<Id>, Option<Id>) {
        self.indexes
            .get(a)
            .map_or((None, None), |i| i.neighbours(id))
    }

    /// Analysis `a`'s store as read.
    pub(crate) fn index(&self, a: usize) -> Option<&Index> {
        self.indexes.get(a)
    }

    /// Lets go of what it read and what it selected: for analyses bound anew, whose places no longer
    /// hold the same ones.
    pub(crate) fn forget(&mut self) {
        *self = Self::default();
    }

    /// Reads on in `analyses`' stores, all of them `READ_AT_MOST` ids a frame at most. How many ids
    /// that leaves this frame, none where it has read them already, and whether a store is left to
    /// read.
    pub(crate) fn read(&mut self, frame: u64, analyses: &[Analysis<'_>]) -> (usize, bool) {
        // Decoders bound between two passes of a frame have no index yet.
        if self.read_at == Some(frame) && self.indexes.len() == analyses.len() {
            return (0, self.behind(analyses));
        }
        self.read_at = Some(frame);
        let n = analyses.len();
        self.indexes.resize_with(n, Index::default);
        // An equal share each, then what those with less to read left to those still behind.
        let mut left = READ_AT_MOST;
        let share = (left / n.max(1)).max(1);
        for (index, an) in self.indexes.iter_mut().zip(analyses) {
            left -= index.step(an.store, an.schema, an.reads.is_some(), share.min(left));
        }
        for (index, an) in self.indexes.iter_mut().zip(analyses) {
            if left == 0 {
                break;
            }
            if !index.current() {
                left -= index.step(an.store, an.schema, an.reads.is_some(), left);
            }
        }
        self.seen = analyses.iter().map(|an| an.store.revision()).collect();
        (left, self.behind(analyses))
    }

    /// Whether a store holds what its index doesn't: not read through yet, or changed between two
    /// passes of a frame.
    fn behind(&self, analyses: &[Analysis<'_>]) -> bool {
        let now = analyses.iter().map(|an| an.store.revision());
        self.indexes.iter().any(|i| !i.current()) || !now.eq(self.seen.iter().copied())
    }

    /// Keeps the selected item as the window's decode holds it, `held`, read again once that has
    /// more to say of it.
    pub(crate) fn keep(&mut self, analyses: &[Analysis<'_>], held: Option<&Item>, of: &Of<'_>) {
        let Some(at @ (a, id)) = self.selected else {
            self.kept = None;
            return;
        };
        self.gone = false;
        self.kept.take_if(|k| k.at != at);
        let Some(item) = held else {
            if let Some(kept) = &mut self.kept {
                kept.about.mark(of.r, a);
            }
            return;
        };
        let read = ReadAs::of(of, a, &self.seen);
        let reading = self.behind(analyses);
        let stands = |k: &KeptItem| !reading && !k.sel.reading && *k.about.read_as() == read;
        if !self.kept.as_ref().is_some_and(stands) {
            let was = self.kept.take().map(|k| k.about);
            self.kept = Some(self.read_item(analyses, (at, item), of, (read, was)));
        }
        if let Some(kept) = &mut self.kept {
            kept.about.counted(of, a, id);
        }
    }

    fn read_item(
        &self,
        analyses: &[Analysis<'_>],
        (at, item): ((usize, Id), &Item),
        of: &Of<'_>,
        (read, was): (ReadAs, Option<About>),
    ) -> KeptItem {
        let (a, _) = at;
        let reads = analyses.iter().map(|a| a.reads);
        let found = Found::of(&self.indexes, reads, at);
        let panelled: Vec<Panelled<'_>> = (analyses.iter())
            .map(|an| Panelled {
                id: an.id,
                name: an.name,
                schema: an.schema,
                labels: an.labels,
                items: an.store.items(),
                reads: an.reads,
                map: an.map,
            })
            .collect();
        let timebase = of.r.recording.timebase();
        let mut sel = selected::selected(&panelled, &found, a, item, timebase);
        if present::unknown_end(item, of.r.source(a, of.window).provisional) {
            sel.status = present::END_UNKNOWN.to_owned();
        }
        KeptItem {
            at,
            item: item.clone(),
            sel,
            about: About::read(of, (&panelled, a, item), read, was),
        }
    }
}
