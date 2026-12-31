//! What a list has to show: its rows where they are read, how far they are where they aren't, and
//! which span the decode is asked for them.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Range;

use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decode::{KindId, Schema, grouped};
use escapement_tickwave_present::decoding::{
    Common, Group, Had, Hit, Listing, Running, SearchFor, rows_in,
};
use escapement_tickwave_present::find::{RowsOf, typed_time};
use escapement_tickwave_present::stretch::Stretch;
use escapement_tickwave_present::{Index, named_texts};
use escapement_tickwave_view::format::annotations::Citation;
use escapement_tickwave_words::{tr, tr_n};

use super::long::{Long, Part, Reel};
use super::rows::{Found, Key, Rows};
use super::{Asked, Finding, List, Narrow, Over, Scene, ShelfState, Sought};
use crate::decode::about::Of;
use crate::decode::{Analysis, Chosen};

/// The most ids of an open list's items that a frame reads: more than of a window's, for the reader
/// waits for them.
const READ: usize = 1 << 14;

/// What an open list has to show.
#[derive(Default)]
pub(super) struct Body<'s> {
    /// None until they are read.
    pub rows: Option<Rows<'s>>,
    /// How many there are with no span and no group chosen.
    pub of: usize,
    /// How many of them come under each group, the largest first.
    pub groups: &'s [Group],
    /// The share looked through, while that isn't all.
    pub done: Option<f32>,
    /// How many rows there may come to be meanwhile: the list opens as tall as they need, for its
    /// controls would move under the pointer as they come.
    pub coming: u64,
    /// What it says in place of rows.
    pub says: Option<String>,
    /// Why some may be missing.
    pub short: Option<String>,
    /// What it is of where that is too much to have all its rows, and which of them there are.
    pub long: Option<(&'s Long, Option<Part>)>,
    /// What its small traces reach over, where its search settled that.
    pub stretch: Option<Stretch>,
}

impl Body<'_> {
    pub fn len(&self) -> usize {
        self.rows.as_ref().map_or(0, Rows::len)
    }

    /// How many rows it shows, there or not.
    pub fn shows(&self) -> usize {
        self.long
            .as_ref()
            .map_or(self.len(), |(long, _)| long.total as usize)
    }
}

impl Narrow {
    /// The rows it leaves of the analysis at place `lane`, which has `schema`.
    pub(super) fn rows(&self, lane: usize, schema: &Schema) -> RowsOf {
        let mut rows = RowsOf::every(lane, schema.kinds.len());
        match self.lines {
            Some(lines) => rows.kinds = vec![lines],
            None => rows.kinds.retain(|k| !self.hidden.contains(k)),
        }
        rows.marked = self.marked && self.lines.is_none();
        rows
    }

    /// How a decoder's list opens: the lines of one whose row holds `text`, else the items of the
    /// row that stands for it.
    pub(super) fn of(schema: &Schema, text: bool) -> Self {
        let lead = |k: &usize| schema.kinds[*k].row == schema.lead;
        let text_of = |k: &usize| lead(k) && schema.kinds[*k].text.is_some();
        Self {
            lines: (0..schema.kinds.len())
                .find(text_of)
                .map(kind)
                .filter(|_| text),
            as_text: false,
            hidden: (0..schema.kinds.len())
                .filter(|k| !lead(k))
                .map(kind)
                .collect(),
            marked: false,
        }
    }
}

pub(super) fn kind(k: usize) -> KindId {
    KindId(k as u16)
}

impl Over {
    /// The span it keeps to, on the axis: none where it keeps to none, or what it was goes.
    pub(super) fn span(&self, scene: &Scene<'_>) -> Option<Range<i64>> {
        match self {
            Self::All => None,
            Self::Window => Some(scene.window.clone()),
            Self::Cursors => scene.cursors.clone(),
            Self::Item(_, span) => Some(span.clone()),
        }
    }
}

/// Reads on in what the window holds and in what the list was given, and keeps the selected item.
pub(super) fn read(
    ctx: &egui::Context,
    (asked, before): (Option<&mut Asked>, Option<&mut Asked>),
    chosen: &mut Chosen,
    held: Option<(&Running, &Recipe)>,
    (analyses, window): (&[Analysis<'_>], &Range<i64>),
) {
    let r = held.map(|(r, _)| r);
    let (_, mut behind) = chosen.read(ctx.cumulative_frame_nr(), analyses);
    let stands = |a: &&mut Asked| r.is_some_and(|r| a.stands(r));
    let store = |a: &Asked| r?.listed_store(a.rows.lane);
    let before_store = |a: &Asked| r?.behind_store(a.rows.lane);
    let mut step = |asked: &mut Asked, store: Option<&escapement_tickwave_decode::Store>| {
        if let Some((store, an)) = store.zip(analyses.get(asked.rows.lane)) {
            (asked.index).step(store, an.schema, an.reads.is_some(), READ);
            behind |= !asked.index.current();
        }
    };
    if let Some(asked) = asked.filter(stands) {
        let store = store(asked);
        step(asked, store);
    }
    if let Some(before) = before {
        let store = before_store(before);
        step(before, store);
    }
    if behind {
        ctx.request_repaint();
    }
    let Some((r, recipe)) = held else { return };
    let at = chosen.selected.filter(|(k, _)| *k < analyses.len());
    let held = at.and_then(|(k, id)| r.item_in(k, window, &id));
    let of = Of {
        r,
        recipe,
        window,
        moment: true,
    };
    chosen.keep(analyses, held, &of);
}

impl Asked {
    /// Whether the decode still has it: one it was bound again since doesn't.
    fn stands(&self, r: &Running) -> bool {
        r.list_lane() == Some(self.rows.lane) && r.list_axis() == Some(&self.axis)
    }

    /// Whether all of its rows are there and read.
    fn ready(&self, r: &Running) -> bool {
        let index = &self.index;
        self.stands(r) && r.listed() == Some(Listing::Listed) && index.read() && index.current()
    }

    /// The span it has the rows of: more than was asked for where those were few.
    fn at<'a>(&'a self, r: &'a Running) -> &'a Range<i64> {
        match self.stands(r) {
            true => r.list_reaches().unwrap_or(&self.axis),
            false => &self.axis,
        }
    }

    /// Whether it is, or comes to be, what has `rows`.
    fn has(&self, r: &Running, rows: &RowsOf) -> bool {
        self.rows == *rows || self.rows.lane == rows.lane && !r.list_sifts()
    }
}

/// What to ask the decode `r` for, for the open list over `window`: all there is, or where the
/// decode would hold too much for that, what the span has that the reader keeps it to; and of too
/// many rows of that, those around the ones in sight (`long`). `counted` says whether the window
/// only counts a lane's items. None too while the window moves, `stands` once it has not.
fn wants(
    state: &mut ShelfState,
    r: &Running,
    (window, stands): (&Range<i64>, bool),
    counted: impl Fn(&Running, usize) -> bool,
    spans: &dyn Fn(&Over) -> Option<Range<i64>>,
) -> Option<Option<(RowsOf, Range<i64>)>> {
    let rows = match &state.open {
        Some(List::Decoder(id)) => (0..r.lanes.len())
            .find(|&k| r.host.name(r.lanes[k].id) == id)
            .zip(state.narrow.get(id))
            .map(|(k, narrow)| (narrow.rows(k, &r.lanes[k].schema), narrow.lines.is_some())),
        _ => None,
    };
    let (whole, most) = (0..r.recording.length(), r.list_at_most());
    let of = match (&state.over, &rows) {
        (_, None) => None,
        (Over::All, _) => Some(whole.clone()),
        (_, Some((rows, _))) if r.chain_items(rows.lane) <= most => Some(whole.clone()),
        // Once the window has stood for a frame.
        (Over::Window, _) if !stands => return None,
        (Over::Window, Some((rows, _))) => counted(r, rows.lane).then(|| window.clone()),
        (over, _) => spans(over),
    };
    let now = state.asked.as_ref().filter(|a| a.stands(r));
    let was = state.long.take();
    Some(rows.zip(of).map(|((rows, text), of)| {
        if r.rows_whole(&rows, &of) {
            return (rows, of);
        }
        let long = Long {
            exact: of == whole && !text && r.rows_exact(&rows),
            apart: r.rows_apart(&rows),
            rows: rows.clone(),
            total: r.rows_held(&rows, &of),
            of,
            text,
        };
        if !was.is_some_and(|was| was.is_of(&long)) {
            state.view.reel = Reel::default();
        }
        let part = now.filter(|a| a.rows == rows);
        let had = part.map(|a| Had {
            at: a.at(r),
            ready: a.ready(r),
            away: state.away,
        });
        let axis = (long.wants(r, &state.view.reel, had))
            .or_else(|| Some(part?.axis.clone()))
            .unwrap_or_else(|| long.of.clone());
        state.long = Some(long);
        (rows, axis)
    }))
}

/// Asks the decode `r` for what the open list lists (`wants`), in place of what it was asked before.
/// Whether its worker has more to do.
pub(super) fn ask(
    state: &mut ShelfState,
    r: &mut Running,
    window: (&Range<i64>, bool),
    counted: impl Fn(&Running, usize) -> bool,
    spans: &dyn Fn(&Over) -> Option<Range<i64>>,
) -> bool {
    if state.asked.as_ref().is_some_and(|a| a.ready(r)) {
        r.drop_behind();
        state.behind = None;
    }
    let Some(want) = wants(state, r, window, counted, spans) else {
        return false;
    };
    let same = match (&state.asked, &want) {
        (None, None) => true,
        (Some(a), Some((rows, axis))) => {
            a.axis == *axis
                && match a.refused {
                    Some(_) => a.rows == *rows,
                    None => a.stands(r) && a.has(r, rows),
                }
        }
        _ => false,
    };
    if same {
        return false;
    }
    let was = state.asked.take().map(|mut a| {
        a.axis = a.at(r).clone();
        a
    });
    if r.listed() == Some(Listing::Listed) {
        // The decode keeps that one until the next is there.
        state.behind = was.filter(|a| a.ready(r));
    }
    let part_of = state.long.as_ref().map(|long| long.of.clone());
    let alone = part_of.is_some();
    state.asked = want.map(|(rows, axis)| Asked {
        refused: (r.list_rows((rows.clone(), part_of), axis.clone())).err(),
        rows,
        axis,
        index: Index::default(),
    });
    let kept = (state.behind.as_ref().zip(state.asked.as_ref()))
        .is_some_and(|(behind, asked)| alone && behind.rows == asked.rows);
    if !kept {
        r.drop_behind();
        state.behind = None;
    }
    if state.asked.as_ref().is_none_or(|a| a.refused.is_some()) {
        r.drop_list();
        state.behind = None;
    }
    true
}

/// Looks for what is typed among every analysis's items and `scene`'s notes, in place of what was
/// typed before. Whether the decode's worker has more to do.
pub(super) fn seek(find: &mut Finding, r: Option<&mut Running>, notes: super::Notes<'_>) -> bool {
    use escapement_tickwave_present::find::Query;
    let want = Query::parse(&find.typed).map(|query| {
        let found = |(n, note): (usize, &super::Note)| query.matches(&note.searched).then_some(n);
        Sought {
            notes: notes.rows.iter().enumerate().filter_map(found).collect(),
            generation: notes.generation,
            query,
        }
    });
    // Bound anew, the decode has let go of what was found.
    let there = (r.as_deref()).is_none_or(|r| r.search(SearchFor::Find).is_some());
    if want == find.sought && there == want.is_some() {
        return false;
    }
    find.sought = want;
    let Some(r) = r else { return false };
    match &find.sought {
        Some(s) => {
            let at = |&n: &usize| notes.rows[n].at.as_ref().map(|at| at.start);
            let placed = s.notes.iter().map_while(at).collect();
            let all = 0..r.recording.length();
            r.find_matches(s.query.clone(), None, all, placed);
        }
        None => r.drop_search(SearchFor::Find),
    }
    true
}

/// The group that the reader narrowed the open list to, where it is among those that list has: until
/// it's back, it has them all.
pub(super) fn group<'s>(state: &'s ShelfState, scene: &Scene<'_>) -> Option<&'s Common> {
    let search = |which| scene.r.and_then(|r| r.search(which));
    let (groups, over) = match state.open {
        Some(List::Notes) => (&state.kinds.1[..], true),
        Some(List::Errors) => search(SearchFor::Errors).map(|s| (s.groups(), s.over()))?,
        // Until it has looked everywhere, some may come.
        _ => search(SearchFor::Find).map(|s| (s.groups(), s.over()))?,
    };
    let there = |of: &&Common| !over || groups.iter().any(|g| g.of == **of);
    state.group.as_ref().filter(there)
}

/// What the list `open` shows, over the span chosen where `narrowed`.
pub(super) fn body<'s>(
    state: &'s ShelfState,
    find: &'s Finding,
    scene: &'s Scene<'_>,
    (open, narrowed): (&List, bool),
) -> Body<'s> {
    let span = state.over.span(scene).filter(|_| narrowed);
    match open {
        List::Decoder(id) => match (scene.lane(id), state.narrow.get(id)) {
            (Some(lane), Some(narrow)) => items(state, scene, (lane, narrow), span),
            _ => Body::default(),
        },
        List::Errors => match scene.r.filter(|r| r.search(SearchFor::Errors).is_some()) {
            Some(r) => searched(state, scene, (r, SearchFor::Errors, &[]), span),
            None => Body {
                done: Some(0.0),
                ..Body::default()
            },
        },
        List::Find => found(state, find, scene, span),
        // These read what they show.
        List::Cursors | List::Pairs => Body::default(),
        List::Notes => {
            let chosen = group(state, scene);
            let rows = (0..scene.notes.rows.len()).filter(|&n| {
                let note = &scene.notes.rows[n];
                let grouped = chosen.is_none_or(
                    |g| matches!(g, Common::Words(kind) if note.kind.as_ref() == Some(kind)),
                );
                let at = note.at.as_ref();
                grouped && (span.as_ref()).is_none_or(|s| at.is_some_and(|at| meets(at, s)))
            });
            let rows: Vec<_> = rows.map(Found::Note).collect();
            let none = tr!("No notes yet.").to_owned();
            Body {
                of: scene.notes.rows.len(),
                says: scene.notes.rows.is_empty().then_some(none),
                groups: &state.kinds.1,
                rows: Some(Rows::Found(rows)),
                ..Body::default()
            }
        }
    }
}

/// Counts the kinds of `notes`, the most first, where `kinds` is of other rows: none where they are
/// all of one.
pub(super) fn sort(kinds: &mut (u64, Vec<Group>), notes: super::Notes<'_>) {
    if kinds.0 == notes.generation {
        return;
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for kind in notes.rows.iter().filter_map(|n| n.kind.as_deref()) {
        *counts.entry(kind).or_default() += 1;
    }
    let one = counts.values().any(|&n| n == notes.rows.len());
    let mut groups: Vec<Group> = (counts.into_iter().filter(|_| !one))
        .map(|(kind, count)| Group {
            of: Common::Words(kind.to_owned()),
            count,
            expected: false,
        })
        .collect();
    groups.sort_by_key(|g| Reverse(g.count));
    *kinds = (notes.generation, groups);
}

/// Whether what lies `at` meets `span`: an instant does where it is in it.
fn meets(at: &Range<i64>, span: &Range<i64>) -> bool {
    at.start < span.end && (at.end > span.start || at.start >= span.start)
}

/// The items or the lines of the analysis at place `lane`.
fn items<'s>(
    state: &'s ShelfState,
    scene: &'s Scene<'_>,
    (lane, narrow): (usize, &'s Narrow),
    span: Option<Range<i64>>,
) -> Body<'s> {
    let an = &scene.analyses[lane];
    if let (Some(long), Some(r)) = (&state.long, scene.r) {
        return rolling(state, scene, (r, long), narrow);
    }
    let (index, store) = match held(state, scene, lane) {
        Ok(held) => held,
        Err(body) => return *body,
    };
    let (rows, of) = match narrow.lines {
        Some(kind) => {
            let lines = index.lines(kind);
            let start = |l: &escapement_tickwave_present::Line| an.map.axis_saturating(l.start);
            let last = |l: &escapement_tickwave_present::Line| {
                let last = l.from.last().map_or(l.start, |id| id.anchor);
                an.map.axis_saturating(last)
            };
            let part = span.map_or(0..lines.len(), |s| {
                let from = lines.partition_point(|l| start(l) < s.start);
                let to = lines.partition_point(|l| start(l) < s.end);
                // The line before may go on into it.
                let into = from > 0 && last(&lines[from - 1]) >= s.start;
                (from - usize::from(into)).min(to)..to
            });
            let of = lines.len();
            let lines = &lines[part];
            (Rows::Lines { lane, lines, store }, of)
        }
        None => {
            let shown = index.shown(&narrow.hidden, narrow.marked);
            let of = shown.len();
            let shown = match span {
                Some(s) => shown.within(index.meeting(store, &an.map, &s)),
                None => shown,
            };
            (Rows::Items { lane, shown, store }, of)
        }
    };
    let short = scene
        .r
        .and_then(|r| r.stopped_before(lane, &(0..scene.length)));
    Body {
        says: (of == 0).then(|| {
            let hidden = index.shown(&[], false).len();
            match (hidden, &short) {
                (0, Some(short)) => short.clone(),
                (0, None) if narrow.lines.is_some() => tr!("No text here.").to_owned(),
                (0, None) => tr!("It found nothing.").to_owned(),
                (n, _) => tr_n!(n, "All {n} hidden.", n = grouped(n as u64)),
            }
        }),
        short: short.filter(|_| of > 0),
        rows: Some(rows),
        of,
        ..Body::default()
    }
}

/// The items of analysis `lane` that its list is made of, as they are read: all of them, or the
/// window's where the list is of that and the window holds them. Else what there is to say.
fn held<'s>(
    state: &'s ShelfState,
    scene: &'s Scene<'_>,
    lane: usize,
) -> Result<(&'s Index, &'s escapement_tickwave_decode::Store), Box<Body<'s>>> {
    let window = || Some((scene.chosen.index(lane)?, scene.analyses[lane].store));
    let Some(r) = scene.r else {
        return window().ok_or_else(Box::default);
    };
    let asked = state.asked.as_ref().filter(|a| a.rows.lane == lane);
    if let Some(why) = asked.and_then(|a| a.refused.clone()) {
        return Err(Box::new(Body {
            says: Some(why),
            ..Body::default()
        }));
    }
    let asked = asked.filter(|a| a.stands(r));
    let listing = asked.and(r.listed());
    if let (Some(a), Some(store)) = (asked.filter(|a| a.ready(r)), r.listed_store(lane)) {
        return Ok((&a.index, store));
    }
    if state.over == Over::Window
        && scene.counted.get(lane) == Some(&false)
        && let Some(held) = window().filter(|(index, _)| index.read())
    {
        return Ok(held);
    }
    let coming = match (asked, r.done(lane)) {
        (Some(a), None) => r.rows_held(&a.rows, &a.axis),
        // No telling while it is still counted.
        _ => u64::MAX,
    };
    Err(Box::new(Body {
        done: Some(match listing {
            Some(Listing::Listed) => 1.0,
            Some(Listing::Decoding(done)) => done as f32,
            Some(Listing::Waiting) => r.done(lane).unwrap_or(0.0) as f32,
            _ => 0.0,
        }),
        coming,
        ..Body::default()
    }))
}

/// What there is of a list too `long` to have all of its rows.
fn rolling<'s>(
    state: &'s ShelfState,
    scene: &'s Scene<'_>,
    (r, long): (&'s Running, &'s Long),
    narrow: &'s Narrow,
) -> Body<'s> {
    let lane = long.rows.lane;
    let refused = state.asked.as_ref().and_then(|a| a.refused.clone());
    let there = part(state, scene, (r, long), narrow);
    let (rows, part) = there.unzip();
    Body {
        says: refused,
        short: r.stopped_before(lane, &(0..scene.length)),
        done: r.done(lane).map(|done| done as f32),
        of: match state.over {
            Over::All => long.total,
            _ => r.rows_held(&long.rows, &(0..scene.length)).max(long.total),
        } as usize,
        coming: long.total,
        rows: Some(rows.unwrap_or_else(|| Rows::Found(vec![]))),
        long: Some((long, part)),
        ..Body::default()
    }
}

/// The rows there are of a list too `long` to have them all: those asked for once they are all
/// there, else those it had before while they are in sight, else those that have come.
fn part<'s>(
    state: &'s ShelfState,
    scene: &'s Scene<'_>,
    (r, long): (&'s Running, &'s Long),
    narrow: &'s Narrow,
) -> Option<(Rows<'s>, Part)> {
    let lane = long.rows.lane;
    let asked = state.asked.as_ref().filter(|a| a.stands(r));
    let ready = asked.filter(|a| a.ready(r));
    let (a, store) = match (ready, &state.behind) {
        (None, Some(behind)) if !state.away => (behind, r.behind_store(lane)?),
        _ => (asked?, r.listed_store(lane)?),
    };
    let all = ready.is_some() || state.behind.as_ref().is_some_and(|b| std::ptr::eq(b, a));
    let hidden = &narrow.hidden;
    let rows = |part: Range<usize>| match narrow.lines {
        Some(kind) => {
            let lines = a.index.lines(kind);
            let lines = &lines[part.start.min(lines.len())..part.end.min(lines.len())];
            Rows::Lines { lane, lines, store }
        }
        None => {
            let shown = a.index.shown(hidden, narrow.marked).part(part);
            Rows::Items { lane, shown, store }
        }
    };
    let every = rows(0..usize::MAX);
    let open = |k: usize| match every.key(k) {
        Some(Key::Item(_, id)) => (store.items().get(&id)).is_none_or(|item| item.status.is_none()),
        _ => false,
    };
    let (there, at) = rows_in(
        (a.at(r).clone(), &long.of),
        every.len(),
        (narrow.lines.is_some(), all),
        |k| every.start(k, scene).unwrap_or(i64::MAX),
        open,
    )?;
    let first = r.rows_before(&long.rows, &long.of, at.start);
    Some((rows(there), Part { at, first }))
}

/// What the search `which` of `r` found, or the group chosen of it, among those `notes` it was
/// given.
fn searched<'s>(
    state: &'s ShelfState,
    scene: &'s Scene<'_>,
    (r, which, notes): (&'s Running, SearchFor, &[usize]),
    span: Option<Range<i64>>,
) -> Body<'s> {
    let Some(s) = r.search(which) else {
        return Body::default();
    };
    let on = |hit: &Hit<'_>| match hit {
        Hit::Item(lane, m) => Some(scene.analyses.get(*lane)?.on_axis(m.start, m.end)),
        Hit::Note(n) => scene.notes.rows.get(*notes.get(*n)?)?.at.clone(),
    };
    let rows = (s.rows(group(state, scene)))
        .filter(|hit| (span.as_ref()).is_none_or(|s| on(hit).is_some_and(|at| meets(&at, s))))
        .filter_map(|hit| match hit {
            Hit::Item(lane, m) => (lane < scene.analyses.len()).then_some(Found::Item(lane, m)),
            Hit::Note(n) => notes.get(n).map(|&n| Found::Note(n)),
        });
    let rows: Vec<_> = rows.collect();
    let through = s.through() as f32 / scene.length.max(1) as f32;
    let first = || tr_n!(s.count(), "The first {n}", n = grouped(s.count() as u64));
    let none = || match (which, s.expected()) {
        (SearchFor::Find, _) => tr!("Nothing found.").to_owned(),
        (SearchFor::Errors, 0) => tr!("No errors.").to_owned(),
        (SearchFor::Errors, n) => tr_n!(n, "None but the {n} you expect.", n = grouped(n as u64)),
    };
    Body {
        of: s.count(),
        groups: match which {
            SearchFor::Errors => &state.grouped.groups,
            SearchFor::Find => s.groups(),
        },
        done: (!s.over()).then_some(through.clamp(0.0, 1.0)),
        coming: if s.over() { 0 } else { u64::MAX },
        says: (s.over() && s.count() == 0).then(none),
        short: match s.full() {
            true => r
                .find_line(s.count())
                .filter(|_| which == SearchFor::Find)
                .or_else(|| Some(first())),
            false => r.search_short(which),
        },
        stretch: s.stretch(),
        rows: Some(Rows::Found(rows)),
        long: None,
    }
}

/// What is found of what is typed: the time it names, then the channels it does, then the items and
/// notes in order of time, with the notes that have no place yet last.
fn found<'s>(
    state: &'s ShelfState,
    find: &'s Finding,
    scene: &'s Scene<'_>,
    span: Option<Range<i64>>,
) -> Body<'s> {
    let Some(sought) = &find.sought else {
        return Body::default();
    };
    let mut body = match scene.r {
        Some(r) => searched(
            state,
            scene,
            (r, SearchFor::Find, &sought.notes),
            span.clone(),
        ),
        None => Body::default(),
    };
    let mut rows = Vec::new();
    let all = group(state, scene).is_none();
    if all && span.is_none() {
        let at = typed_time(&find.typed, scene.timebase, scene.length);
        rows.extend(at.map(Found::Time));
        rows.extend(cited(find, scene));
        // Which finds it by the short name that shows as well, the end of the whole one.
        let named = |c: &usize| sought.query.matches(scene.whole(*c));
        let channels = (0..scene.facts.channels.len()).filter(named);
        rows.extend(channels.map(Found::Channel));
    }
    if body.of == 0 && !rows.is_empty() {
        // What to type, which the search says as it found none itself.
        body.short = None;
    }
    if let Some(Rows::Found(found)) = body.rows.take() {
        rows.extend(found);
    }
    let waits = |n: &&usize| scene.notes.rows[**n].at.is_none();
    let late = sought
        .notes
        .iter()
        .filter(|n| scene.r.is_none() || waits(n));
    if all && span.is_none() {
        rows.extend(late.map(|&n| Found::Note(n)));
    }
    body.of = body.of.max(rows.len());
    let over = body.done.is_none();
    body.says = (over && rows.is_empty()).then(|| tr!("Nothing found.").to_owned());
    body.rows = Some(Rows::Found(rows));
    body
}

/// The item to go to by what is typed, where that is a citation of an analysis there is.
fn cited<'s>(find: &'s Finding, scene: &Scene<'_>) -> Option<Found<'s>> {
    let citation = Citation::parse(find.typed.trim()).ok()?;
    let lane = scene.lane(citation.analysis)?;
    let says = match &find.cited {
        None => tr!("Go to this item"),
        Some(cited) => cited
            .missing
            .as_deref()
            .unwrap_or(tr!("Looking for this item…")),
    };
    Some(Found::Cited(lane, says))
}

/// The kinds of text the analysis `an` holds, each with what to call it.
pub(super) fn texts(an: &Analysis<'_>) -> Vec<(KindId, String)> {
    named_texts("lines", an.schema)
}
