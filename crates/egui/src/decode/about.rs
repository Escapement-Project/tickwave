//! What a card shows of the selected item beside what `selected` says of it: its cells, its place
//! in its row, what it is part of, what went wrong with it, and what else happened while it
//! lasted; and of a note, only that. All of it is `present`'s to say; here it is read of a running
//! decode, and kept until that has more.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use escapement_tickwave_decode::recipe::{Input, Recipe};
use escapement_tickwave_decode::{
    AnalysisId, Id, Item, Notation, Ref, Revision, Schema, Span, Store, Tick,
};
use escapement_tickwave_present::cells::{self, cells, read_as};
use escapement_tickwave_present::decoding::{Common, Running, Source, clock_port};
use escapement_tickwave_present::moment::{self, moment, reach};
use escapement_tickwave_present::selected::{Panelled, part_elements};
use escapement_tickwave_present::wrong::{Wrong, wrong};
use escapement_tickwave_present::{Density, condition, driver_paint, field_name, heading};
use escapement_tickwave_view::ChannelKind;
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_brief;
use escapement_tickwave_view::roles::Driven;

use super::Fault;

/// More items of a row than this in the stretch are too many to tell apart in what a card draws of
/// it: they are drawn as the window has them, and not kept.
const HELD: usize = 1 << 12;

/// The decode an item is read of, and the window that is shown.
#[derive(Clone, Copy)]
pub(crate) struct Of<'a> {
    pub r: &'a Running,
    pub recipe: &'a Recipe,
    pub window: &'a Range<i64>,
    /// Whether what else happened then is read too.
    pub moment: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct About {
    /// Where it lies on the axis, one with no end up to where its decoder has settled.
    pub at: Range<i64>,
    pub cells: Vec<Cell>,
    /// How many parts have no cell, and the first of them.
    pub more: usize,
    pub after: Option<Id>,
    pub figures: Vec<(String, String)>,
    /// What it is part of, and what that says.
    pub parent: Option<(Id, String)>,
    /// Which of its row it is, and how many that has so far.
    pub nth: Option<(u64, u64)>,
    /// The error it is, or those that happened to it.
    pub faults: Vec<Fault>,
    /// None where its end isn't known.
    pub moment: Option<Moment>,
    /// Another number for each that was read.
    pub stamp: u64,
    read: ReadAs,
}

#[derive(Clone, Debug)]
pub(crate) struct Cell {
    pub cell: cells::Cell,
    /// What is said in place of its text, where that has a channel's short name: with the whole one.
    pub whole: Option<String>,
    /// Where it lies on the axis.
    pub at: Range<i64>,
    pub driver: Option<String>,
    pub fault: Option<Fault>,
    /// It lasts as the reader's limit doesn't allow.
    pub past: bool,
    /// Its sequence's elements, each by its name or number, its value and its time; and how many more it
    /// has.
    pub elements: Vec<(String, String, String)>,
    pub rest: usize,
}

/// What else happened while the item lasted, or the note.
#[derive(Clone, Debug)]
pub(crate) struct Moment {
    pub item: Range<i64>,
    pub stretch: Range<i64>,
    /// How long the stretch is.
    pub says: String,
    /// Around an item that went wrong, expected or not.
    pub wrong: bool,
    pub wires: Vec<Wire>,
    pub beside: Vec<Beside>,
    /// Another number for each that was read.
    pub stamp: u64,
    lacks: Option<Range<i64>>,
    /// The part of what it says may lie in that the decode held as it was read, and whether all of
    /// that part was decoded by then.
    covered: Range<i64>,
    settled: bool,
}

/// A wire that the item's decoder reads, or that the note names.
#[derive(Clone, Debug)]
pub(crate) struct Wire {
    /// By its place in the recording.
    pub channel: usize,
    pub clock: bool,
    /// The analysis that paints it, with who drives it over the stretch.
    pub paint: Option<(usize, Vec<Driven>)>,
    /// Who drove it over the item, one after the other.
    pub drivers: Option<Vec<String>>,
}

/// What another decoder found then.
#[derive(Clone, Debug)]
pub(crate) struct Beside {
    pub found: moment::Beside,
    /// The error that what it says is.
    fault: Option<Fault>,
    /// The window only counts its items, and there are some: what it found isn't known.
    pub counted: bool,
    pub held: Option<Held>,
}

/// A row's items in the stretch, which the window's decode lets go of as the reader pans on.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub items: BTreeMap<Id, Item>,
    /// Where its items spell text, the words of each line of it: `items` are the lines then, each
    /// under the id of its first and placed on the axis.
    pub lines: BTreeMap<Id, String>,
    pub map: Mapping,
    pub density: Density,
    pub settled: Tick,
    pub wrong: Wrong,
    /// Those of `items` that are errors, expected ones too.
    faults: BTreeMap<Id, Fault>,
    /// The items that `lines` are of.
    spelt: Option<Box<Held>>,
    pub lost: Vec<Span>,
    /// The row of its decoder that shows them.
    row: usize,
    /// Some that this row has lie over others of them.
    pub overlap: bool,
}

/// What the decode held as an item was read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReadAs {
    /// Of each analysis: the window's items, its summaries and the List's.
    stores: Vec<[Option<Revision>; 3]>,
    /// As of what change each analysis's items were indexed, for the item's neighbours and
    /// readers.
    indexed: Vec<Revision>,
    /// Of each analysis that the window only counts: how far over what the card may say of it those
    /// counts have come.
    counts: Vec<Option<i64>>,
    expected: Vec<Common>,
    values: Notation,
    provisional: bool,
}

impl ReadAs {
    /// Of an item of analysis `a`, or of a note, which is of none, over `span`.
    pub fn of(of: &Of<'_>, a: Option<usize>, indexed: &[Revision], span: &Range<i64>) -> Self {
        let r = of.r;
        let end = reach(span, &(0..r.recording.length())).end;
        let counted = |k: usize| {
            let src = r.source(k, of.window);
            let to = r.lanes[k].map.axis_saturating(src.settled);
            src.to_counts.then_some(to.min(end))
        };
        let revisions = |k: usize| {
            let store = |s: Option<&Store>| s.map(Store::revision);
            [
                store(Some(r.source(k, of.window).store)),
                store(r.summaries_drawn(k).map(|(s, _)| s)),
                store(r.listed_store(k)),
            ]
        };
        Self {
            stores: (0..r.lanes.len()).map(revisions).collect(),
            indexed: indexed.to_vec(),
            counts: (0..r.lanes.len()).map(counted).collect(),
            expected: r.expected().to_vec(),
            values: r.values(),
            provisional: (0..r.lanes.len())
                .filter(|&k| a.is_none_or(|a| a == k))
                .any(|k| r.source(k, of.window).provisional),
        }
    }

    /// Whether a reader expected the same errors as `now`.
    pub fn expects(&self, now: &Self) -> bool {
        self.expected == now.expected
    }
}

impl About {
    /// From its first cell's start to where the last ends: an item may last longer than what was
    /// read of it. The item's own ends where it has no cells.
    pub fn read_from(&self) -> Range<i64> {
        let starts = self.cells.iter().map(|c| c.at.start).min();
        let ends = self.cells.iter().map(|c| c.at.end).max();
        starts.zip(ends).map_or(self.at.clone(), |(s, e)| s..e)
    }

    /// Of `item`, of analysis `a`, as the decode holds it now; `was` what was read of the same
    /// item before.
    pub fn read(
        of: &Of<'_>,
        (analyses, a, item): (&[Panelled<'_>], usize, &Item),
        read: ReadAs,
        was: Option<About>,
    ) -> Self {
        let (r, an) = (of.r, &analyses[a]);
        let held = cells(an.schema, an.labels, an.items, item);
        let axis = |t| an.map.axis_saturating(t);
        let settled = r.source(a, of.window).settled;
        let after = (held.more > 0).then(|| {
            let shown: BTreeSet<Id> = held.cells.iter().filter_map(|c| c.part).collect();
            let parts = an.items.values().filter(|i| i.parent == Some(item.id));
            let rest = parts.filter(|i| !shown.contains(&i.id));
            rest.min_by_key(|i| (i.start, i.id)).map(|i| i.id)
        });
        let up = item.parent.and_then(|id| an.items.get(&id));
        Self {
            at: axis(item.start)..axis(item.end.unwrap_or(settled.max(item.start))),
            cells: (held.cells.into_iter())
                .map(|c| Cell::read(of, (an, a, item), c))
                .collect(),
            more: held.more,
            after: after.flatten(),
            figures: held.figures,
            parent: up.map(|up| (up.id, heading(an.schema, an.labels, an.items, up))),
            nth: None,
            faults: Fault::all(r, a, an.items, item),
            moment: (of.moment)
                .then(|| Moment::next(of, (analyses, a, item), was))
                .flatten(),
            stamp: next_stamp(),
            read,
        }
    }

    pub fn read_as(&self) -> &ReadAs {
        &self.read
    }

    /// Whether something went wrong with it that no reader expects.
    pub fn wrong(&self) -> bool {
        self.faults.iter().any(|f| !f.expected)
    }

    /// Whether something went wrong with it, all of which a reader expects.
    pub fn expects(&self) -> bool {
        !self.faults.is_empty() && !self.wrong()
    }

    /// Takes in what a reader of `r` expects by now, where its item, of analysis `a`, can't be
    /// read again.
    pub fn mark(&mut self, r: &Running, a: usize) {
        if self.read.expected == r.expected() {
            return;
        }
        self.read.expected = r.expected().to_vec();
        self.faults.iter_mut().for_each(|f| f.mark(r, a));
        let cells = self.cells.iter_mut().filter_map(|c| c.fault.as_mut());
        cells.for_each(|f| f.mark(r, a));
        if let Some(m) = &mut self.moment {
            m.mark(r);
        }
        self.stamp = next_stamp();
    }

    /// Takes its place in its row, of which the last that was known stands while the window
    /// doesn't hold it.
    pub fn counted(&mut self, of: &Of<'_>, a: usize, id: Id) {
        self.nth = of.r.nth(a, of.window, &id).or(self.nth);
    }

    /// Whether its cells say no more of it than its heading: one that has neither parts nor fields
    /// read from a stretch of their own stands as a cell of itself.
    pub fn says_itself(&self, kind: &str) -> bool {
        matches!(&self.cells[..], [one] if self.more == 0
            && one.cell.part.is_none()
            && one.cell.name == kind
            && one.elements.is_empty())
    }
}

/// The parts of `item`, by where they start.
fn parts_of<'a>(an: &Panelled<'a>, item: &Item) -> impl Iterator<Item = &'a Item> {
    let (id, end) = (item.id, item.end.unwrap_or(Tick::MAX));
    (an.items.values())
        .take_while(move |i| i.id.anchor <= end)
        .filter(move |i| i.parent == Some(id))
}

impl Cell {
    pub fn wrong(&self) -> bool {
        self.fault.as_ref().is_some_and(|f| !f.expected)
    }

    fn read(of: &Of<'_>, (an, a, item): (&Panelled<'_>, usize, &Item), cell: cells::Cell) -> Self {
        let r = of.r;
        let part = cell.part.and_then(|id| an.items.get(&id));
        let read = read_as(an.schema, an.items, item).unwrap_or(item);
        let field = (read.fields.iter())
            .filter(|_| cell.part.is_none())
            .find(|f| f.span == Some(cell.span) && field_name(an.schema, read, f) == cell.name);
        let timebase = r.recording.timebase();
        let (elements, rest) = field.map_or_else(Default::default, |f| {
            part_elements(an.schema, &an.map, timebase, read, f)
        });
        Self {
            whole: None,
            at: an.map.axis_saturating(cell.span.start)..an.map.axis_saturating(cell.span.end),
            driver: (cell.driver).map(|d| an.schema.roles[usize::from(d.0)].to_string()),
            fault: part.and_then(|i| Fault::of(r, a, an.items, i)),
            past: false,
            elements,
            rest,
            cell,
        }
    }
}

/// What else happens while it lasts: an item of analysis `a`, or a note, which is of none.
struct Lasts {
    a: Option<usize>,
    span: Range<i64>,
    /// It went wrong, expected or not.
    wrong: bool,
    /// How finely its own times are known, in ticks of the axis.
    step: Ratio,
}

/// What was said of the same before, and whether a reader expected the same errors.
type Was = Option<(Moment, bool)>;

impl Moment {
    /// What there is around `item` now.
    fn next(
        of: &Of<'_>,
        (analyses, a, item): (&[Panelled<'_>], usize, &Item),
        was: Option<About>,
    ) -> Option<Self> {
        let (r, an) = (of.r, &analyses[a]);
        let end = item.recorded_end()?;
        let span = an.map.axis_saturating(item.start)..an.map.axis_saturating(end);
        let was = was.and_then(|mut was| {
            let same = was.read.expected == r.expected();
            was.mark(r, a);
            Some((was.moment?, same))
        });
        // Also what a reader expects: saying so moves nothing on the card.
        let went_wrong = |i: &Item| an.schema.kind(i.id.kind).is_some_and(|k| k.error);
        let lasts = Lasts {
            a: Some(a),
            wrong: went_wrong(item) || parts_of(an, item).any(went_wrong),
            step: an.map.m(),
            span: span.clone(),
        };
        let wires = |stretch: &_| wires_of(of, a, &span, stretch);
        Some(Self::read(of, analyses, &lasts, was, &wires))
    }

    /// What there is around a note over `span` now, that names `channels`, where it is short enough
    /// for that.
    pub fn of_note(
        of: &Of<'_>,
        analyses: &[Panelled<'_>],
        (span, channels): (&Range<i64>, &[usize]),
        was: Was,
    ) -> Option<Self> {
        if !moment::of_note(span, of.r.recording.timebase()) {
            return None;
        }
        let was = was.map(|(mut was, same)| {
            if !same {
                was.mark(of.r);
            }
            (was, same)
        });
        let lasts = Lasts {
            a: None,
            span: span.clone(),
            wrong: false,
            step: Ratio::ONE,
        };
        let wires = |stretch: &_| wires_named(of, channels, span, stretch);
        Some(Self::read(of, analyses, &lasts, was, &wires))
    }

    /// What there is now: `was` where the window has come to hold less of it since, so that nothing
    /// in it changes as the reader pans on.
    fn read(
        of: &Of<'_>,
        analyses: &[Panelled<'_>],
        lasts: &Lasts,
        was: Was,
        wires: &dyn Fn(&Range<i64>) -> Vec<Wire>,
    ) -> Self {
        let (r, a, span) = (of.r, lasts.a, &lasts.span);
        let extent = 0..r.recording.length();
        let reach = reach(span, &extent);
        let counted = |k: usize| r.source(k, of.window).to_counts;
        let others = r.derived_beside(a, &reach, of.window);
        let covered = match a.and_then(|a| r.derived_over(a, of.window)) {
            Some(own) => others.start.max(own.start)..others.end.min(own.end),
            None if a.is_some_and(counted) => 0..0,
            None => others.clone(),
        };
        let covered = if covered.is_empty() { 0..0 } else { covered };
        let long = |s: &Range<i64>| s.end.saturating_sub(s.start);
        if let Some((was, same)) = was
            && was.item == *span
            && (long(&covered) < long(&was.covered)
                || same && was.settled && covered == was.covered)
        {
            return was;
        }
        let settled = (0..r.lanes.len()).all(|k| {
            let src = r.source(k, of.window);
            let to = r.lanes[k].map.axis_saturating(src.settled);
            !src.provisional && !src.to_counts && to >= covered.end
        });
        let is_error = |k: usize, i: &Item| r.is_error(k, analyses[k].items, i);
        let timebase = r.recording.timebase();
        let m = moment(analyses, a, span, lasts.wrong, &extent, timebase, is_error);
        Self {
            says: format_brief(long(&m.stretch), timebase, lasts.step),
            wrong: lasts.wrong,
            wires: wires(&m.stretch),
            beside: (m.beside.into_iter())
                .map(|found| Beside {
                    fault: found.item.and_then(|id| {
                        let (k, items) = (found.analysis, analyses[found.analysis].items);
                        Fault::of(r, k, items, items.get(&id)?)
                    }),
                    held: Held::beside(of, analyses, &found, &m.stretch),
                    counted: found.item.is_none()
                        && counted(found.analysis)
                        && some_counted(of, found.analysis, &m.stretch),
                    found,
                })
                .collect(),
            item: span.clone(),
            stretch: m.stretch,
            stamp: next_stamp(),
            lacks: (settled && others != reach).then_some(reach),
            covered,
            settled,
        }
    }
}

impl Moment {
    /// All of what it says may lie in, where the decoders on other wires held less of that as it
    /// was read.
    pub fn lacks(&self) -> Option<&Range<i64>> {
        self.lacks.as_ref()
    }

    fn mark(&mut self, r: &Running) {
        for b in &mut self.beside {
            let k = b.found.analysis;
            if let Some(fault) = &mut b.fault {
                fault.mark(r, k);
                b.found.wrong = !fault.expected;
            }
            if let Some(held) = &mut b.held {
                held.mark(r, k);
            }
        }
        self.stamp = next_stamp();
    }
}

/// Whether analysis `k`'s counts have any of what its row on the plot shows over `stretch`.
fn some_counted(of: &Of<'_>, k: usize, stretch: &Range<i64>) -> bool {
    let src = of.r.source(k, of.window);
    let lead = of.r.lanes[k].schema.lead;
    let row = src.density.rows().iter().position(|&n| n == lead);
    row.is_some_and(|row| {
        let scale = src.density.row_scale(row, 0.0);
        let (starts, _) = (src.density).row_count(row, scale, stretch.start, stretch.end);
        starts > 0
    })
}

fn next_stamp() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed)
}

impl Held {
    /// What `found`'s row draws over `stretch`: its lines of text, where its items spell some.
    fn beside(
        of: &Of<'_>,
        analyses: &[Panelled<'_>],
        found: &moment::Beside,
        stretch: &Range<i64>,
    ) -> Option<Self> {
        let k = found.analysis;
        let (an, src) = (&analyses[k], of.r.source(k, stretch));
        let held = Self::of(of.r, (k, an.schema.lead), &src, stretch);
        if found.lines.is_empty() {
            return held;
        }
        let axis = |t| an.map.axis_saturating(t);
        let line = |l: &moment::Line| {
            let mut line = Item::new(l.first, l.at.start);
            line.end = Some(l.at.end);
            line
        };
        let items: BTreeMap<Id, Item> = found.lines.iter().map(|l| (l.first, line(l))).collect();
        Some(Self {
            density: Density::of(an.schema, &items, &Mapping::IDENTITY, condition),
            wrong: (held.as_ref()).map_or_else(Wrong::default, |h| h.on_lines(&items, an.schema)),
            faults: BTreeMap::new(),
            spelt: held.map(Box::new),
            settled: axis(src.settled),
            lost: (src.lost.iter())
                .map(|s| Span {
                    start: axis(s.start),
                    end: axis(s.end),
                })
                .collect(),
            row: an.schema.lead,
            overlap: overlap(an.schema, an.schema.lead, items.values()),
            lines: (found.lines.iter().map(|l| (l.first, l.text.clone()))).collect(),
            map: Mapping::IDENTITY,
            items,
        })
    }

    /// Whether `item` is an error that no reader expects.
    pub fn is_error(&self, item: &Item) -> bool {
        self.faults.get(&item.id).is_some_and(|f| !f.expected)
    }

    /// What went wrong on `lines` that spell its items, each by its first error.
    fn on_lines(&self, lines: &BTreeMap<Id, Item>, schema: &Schema) -> Wrong {
        let on_row = |i: &&Item| schema.kind(i.id.kind).is_some_and(|k| k.row == schema.lead);
        let wrong: BTreeMap<i64, Id> = (self.items.values().filter(on_row))
            .filter_map(|i| {
                let own = || self.is_error(i).then_some(i.id);
                let error = self.wrong.items.get(&i.id).copied().or_else(own)?;
                Some((self.map.axis_saturating(i.start), error))
            })
            .collect();
        let marked = |line: &Item| {
            let (_, error) = wrong.range(line.start..line.end?).next()?;
            Some((line.id, *error))
        };
        Wrong {
            items: lines.values().filter_map(marked).collect(),
            apart: vec![],
        }
    }

    /// Takes in what a reader of `r` expects by now, of the items of its lane `k`.
    fn mark(&mut self, r: &Running, k: usize) {
        let schema = &r.lanes[k].schema;
        self.faults.values_mut().for_each(|f| f.mark(r, k));
        self.wrong = match &mut self.spelt {
            Some(spelt) => {
                spelt.mark(r, k);
                spelt.on_lines(&self.items, schema)
            }
            None => wrong(schema, &self.items, self.row, |i| self.is_error(i)),
        };
    }

    /// What `src` has of lane `k` over `stretch`, for its row `row`; None where that is counts, or too
    /// many items.
    pub fn of(
        r: &Running,
        (k, row): (usize, usize),
        src: &Source<'_>,
        stretch: &Range<i64>,
    ) -> Option<Self> {
        let an = &r.lanes[k];
        if src.to_counts {
            return None;
        }
        let meeting = src
            .density
            .meeting(src.items, &an.map, stretch, src.settled);
        let mut items: BTreeMap<Id, Item> = (meeting.take(HELD + 1))
            .map(|i| (i.id, i.clone()))
            .collect();
        // Those of a kind that sums up what it lasted over may have closed long before the window.
        let meets = |i: &&Item| {
            let end = i.end.map_or(i64::MAX, |t| an.map.axis_saturating(t));
            an.map.axis_saturating(i.start) < stretch.end && stretch.start < end
        };
        let summaries = r.summaries_drawn(k).into_iter();
        for summary in summaries.flat_map(|(s, _)| s.items().values().filter(meets)) {
            items.entry(summary.id).or_insert_with(|| summary.clone());
            if items.len() > HELD {
                return None;
            }
        }
        if items.len() > HELD {
            return None;
        }
        let overlap = overlap(&an.schema, row, items.values());
        // What their labels are read from beside them, and what an error happened to.
        let own = |to: &Ref| match to {
            Ref::Own(id) => Some(*id),
            _ => None,
        };
        let linked: Vec<Item> = (items.values())
            .flat_map(|i| (i.parent.into_iter()).chain(i.links.iter().filter_map(|l| own(&l.1))))
            .filter_map(|id| src.items.get(&id).cloned())
            .collect();
        items.extend(linked.into_iter().map(|i| (i.id, i)));
        let faults: BTreeMap<Id, Fault> = (items.values())
            .filter_map(|i| Some((i.id, Fault::of(r, k, src.items, i)?)))
            .collect();
        let is_error = |i: &Item| faults.get(&i.id).is_some_and(|f| !f.expected);
        Some(Self {
            density: Density::of(&an.schema, &items, &an.map, condition),
            wrong: wrong(&an.schema, &items, row, is_error),
            faults,
            spelt: None,
            settled: src.settled,
            lost: src.lost.to_vec(),
            row,
            overlap,
            lines: BTreeMap::new(),
            map: an.map,
            items,
        })
    }
}

/// Whether one of `items` that row `row` has begins before another ends.
fn overlap<'a>(schema: &Schema, row: usize, items: impl Iterator<Item = &'a Item>) -> bool {
    let on_row = |i: &&Item| (schema.kind(i.id.kind)).is_some_and(|k| k.row == row);
    let mut spans: Vec<(Tick, Tick)> = (items.filter(on_row))
        .map(|i| (i.start, i.end.unwrap_or(Tick::MAX)))
        .collect();
    spans.sort_unstable();
    spans.windows(2).any(|w| w[1].0 < w[0].1)
}

/// The channels that analysis `id` reads itself, by their names, each with whether that is its
/// clock.
pub(super) fn inputs<'a>(
    (r, recipe): (&'a Running, &'a Recipe),
    id: AnalysisId,
) -> impl Iterator<Item = (&'a str, bool)> {
    let host = &r.host;
    let clock = clock_port(host.definition(id));
    let table = (recipe.analyses.iter()).find(|t| t.id == host.name(id));
    let inputs = table.into_iter().flat_map(|t| &t.inputs);
    inputs.filter_map(move |(port, on)| match on {
        Input::Channel(name) => Some((name.as_str(), Some(port.as_str()) == clock)),
        Input::Analysis(_) => None,
    })
}

/// The wires that analysis `a`'s decoder reads, the one it paints first, as they were over `span`
/// and are drawn over `stretch`.
fn wires_of(of: &Of<'_>, a: usize, span: &Range<i64>, stretch: &Range<i64>) -> Vec<Wire> {
    let r = of.r;
    let under: Vec<usize> = std::iter::successors(Some(a), |&k| r.lanes[k].reads).collect();
    let painted = (r.painted().into_iter()).find(|(_, k)| under.contains(k));
    let mut wires: Vec<Wire> = inputs((of.r, of.recipe), r.lanes[r.lanes[a].root].id)
        .filter_map(|(name, clock)| {
            let by = (painted.as_ref()).and_then(|(on, k)| (on == name).then_some(*k));
            let channel = r.recording.channel(name)?;
            Some(Wire::read(of, (channel, clock, by), span, stretch))
        })
        .collect();
    wires.sort_by_key(|w| w.paint.is_none());
    wires
}

/// The digital ones of `channels`, those that a decoder paints first, as they were over `span` and
/// are drawn over `stretch`.
fn wires_named(
    of: &Of<'_>,
    channels: &[usize],
    span: &Range<i64>,
    stretch: &Range<i64>,
) -> Vec<Wire> {
    let r = of.r;
    let painted = r.painted();
    let named = channels
        .iter()
        .filter_map(|&c| Some((c, r.recording.channels().get(c)?)));
    let mut wires: Vec<Wire> = named
        .filter(|(_, info)| matches!(info.kind, ChannelKind::Digital))
        .map(|(channel, info)| {
            let is = |on: &str| on == info.name;
            let clock = (r.lanes.iter())
                .any(|lane| inputs((of.r, of.recipe), lane.id).any(|(on, clock)| clock && is(on)));
            let by = painted.iter().find(|(on, _)| is(on)).map(|(_, k)| *k);
            Wire::read(of, (channel, clock, by), span, stretch)
        })
        .collect();
    wires.sort_by_key(|w| w.paint.is_none());
    wires
}

impl Wire {
    /// Wire `channel`, painted by the analysis `by` where one does.
    fn read(
        of: &Of<'_>,
        (channel, clock, by): (usize, bool, Option<usize>),
        span: &Range<i64>,
        stretch: &Range<i64>,
    ) -> Self {
        let r = of.r;
        let paint = by.map(|k| {
            let (lane, src) = (&r.lanes[k], r.source(k, of.window));
            let (schema, map) = (&lane.schema, &lane.map);
            let whole = f32::INFINITY;
            let paint = driver_paint(schema, src.items, src.density, map, stretch, whole);
            (k, paint)
        });
        let drivers = by.and_then(|k| r.drivers(k, of.window, span));
        Self {
            channel,
            clock,
            paint,
            drivers: drivers.map(|(_, names)| names.into_iter().map(Into::into).collect()),
        }
    }
}
