//! What a reader looks for in a whole capture, over every analysis at once: what a query matches
//! (`Running::find_matches`), or every error, for a view to count, mark and list (`Running::find_errors`).
//! A capture may hold tens of millions of items, so it keeps what it finds alone. It derives each
//! wire analysis's chain in pieces, as a persistence view's walk does (`walk::Pieces`), one at a
//! time, of the chain that has come least far.
//!
//! Most captures hold few errors, so those are decoded only where there may be one. The counts, a
//! decode record's or else the pass's, say where a row that has an error kind holds any item: a
//! place. The chain goes from one place to the next, and a capture whose error rows are empty
//! derives nothing. Start reading at `Running::search_step`.
//!
//! The List has its rows from here too, where their chain holds more items than are decoded at
//! once: every item it has a row of (`Running::list_rows`), and none of the bits and frames
//! under them. It goes from place to place as the errors do.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

use super::walk::Pieces;
use super::{Lane, Listing, Running};
use crate::find::{Expected, FOUND_AT_MOST, Finder, Match, Query, Question, RowsOf};
use crate::heading;
use crate::stretch::Stretch;
use crate::text::label_targets;
use escapement_tickwave_decode::{Id, Item, KindId, StoppedAt, Store, grouped};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::readouts::format_interval;
use escapement_tickwave_words::{Marked, of, tr, tr_in, tr_mark, tr_n};

/// What to type, where a find has found nothing.
const FIND_HOW: Marked = tr_mark!(
    "Type what a row says. 0x1A 0x20 finds one after the other, and \"login\", in quotes, finds text."
);

/// How many different things the errors of one kind may say and still be a group each. A bus scanned
/// for its devices has over a hundred addresses that nobody answers at.
const APART_AT_MOST: usize = 6;

/// The two searches a decode may have beside each other, one of each at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchFor {
    /// What a reader typed (`Running::find_matches`).
    Find,
    /// The capture's errors (`Running::find_errors`).
    Errors,
}

/// A search under way, or done.
pub struct Search {
    /// Which it is of all there have been: one that starts over has another.
    number: u64,
    question: Question,
    /// The one lane whose items it looks at; None for every lane's.
    lane: Option<usize>,
    axis: Range<i64>,
    /// Where the notes a find was given start on the axis.
    notes: Vec<i64>,
    /// Each lane it looks at, with what it has found there.
    finders: BTreeMap<usize, Finder>,
    /// The chain of each wire analysis it reads.
    chains: Vec<Chain>,
    /// What it has found, in order of time: `FOUND_AT_MOST` at most, the first ones; and how many
    /// the lanes and the notes held when it was put in order.
    found: Vec<(i64, Of)>,
    gathered: usize,
    /// Where the last of `FOUND_AT_MOST` starts, once it holds as many.
    filled: Option<i64>,
    /// How many of `found` its rows are (`Search::rows`), and those by their groups.
    shown: usize,
    groups: Vec<Group>,
    stretch: Option<Stretch>,
}

/// Something found: the lane and its place among what the lane's finder holds, or the note.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Of {
    Item(usize, usize),
    Note(usize),
}

/// A row of a search's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit<'a> {
    /// An item of a lane's analysis, or of a find, a run of them side by side. Its end is None
    /// where it runs on past the piece it was found in.
    Item(usize, &'a Match),
    /// A note, by its place among those the find was given.
    Note(usize),
}

/// What the rows of a group have in common, for a view to narrow the list to them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Common {
    /// Errors that say the same.
    Words(String),
    /// What was found of one kind of a lane's analysis: a find's, or errors that say too many
    /// things to tell apart.
    Kind(usize, KindId),
    Notes,
}

impl Common {
    /// What a reader who expects these errors expects of lane `k`'s analysis.
    fn of_lane(&self, k: usize) -> Option<Expected> {
        match self {
            Self::Words(words) => Some(Expected::Words(words.clone())),
            &Self::Kind(lane, kind) if lane == k => Some(Expected::Kind(kind)),
            _ => None,
        }
    }

    fn holds(&self, hit: &Hit<'_>) -> bool {
        match (self, hit) {
            (Self::Words(words), Hit::Item(_, m)) => m.says == *words,
            (Self::Kind(k, kind), Hit::Item(lane, m)) => (lane, m.id.kind) == (k, *kind),
            (Self::Notes, Hit::Note(_)) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub of: Common,
    /// How many rows it has.
    pub count: usize,
    /// Whether a reader expects these errors (`Running::expect`): the list has no rows of them.
    pub expected: bool,
}

/// What the next piece of a search reads (`Running::plan_search`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchPlan {
    /// The number of the search it is for.
    pub search: u64,
    /// The lane of the wire analysis whose chain it derives.
    pub root: usize,
    /// Where the piece ends on the axis.
    pub to: i64,
    /// The bytes, each an offset and a length.
    pub ranges: Vec<(u64, u32)>,
}

struct Chain {
    /// `at` is where a search for errors begins its next place, once the counts give one.
    pieces: Pieces,
    /// Where the stretch to derive from `at` on ends; None until there is one.
    next: Option<i64>,
    /// Where its pieces stop until its host has fetched what the next one reads; None where the
    /// host fetches nothing ahead.
    fetched: Option<i64>,
    /// Where a match starts that the next piece may complete.
    begun: Option<i64>,
    /// Whether it is of summaries alone, which no piece derives (`Running::summary_chain`).
    summaries: bool,
    failed: Option<String>,
}

impl Chain {
    /// Everything it holds that starts before this is found.
    fn through(&self, end: i64) -> i64 {
        let at = self.pieces.at;
        // Nothing comes that could complete one there.
        let begun = self.begun.filter(|_| at < end);
        begun.map_or(at, |begun| begun.min(at))
    }

    /// Whether it has nothing left to look through up to `until`, in a search that ends at `end`.
    fn done(&self, until: i64, end: i64) -> bool {
        self.failed.is_some() || self.through(end) >= until
    }

    fn waits(&self) -> bool {
        let at = self.pieces.at;
        self.pieces.deriving.is_none()
            && self.next.is_some_and(|next| at < next)
            && self.fetched.is_some_and(|to| at >= to)
    }
}

impl Search {
    /// The lane it looks at alone, where it does.
    pub fn lane(&self) -> Option<usize> {
        self.lane
    }

    /// Its rows, or those of group `of` alone, in order of time. A find's are those it has
    /// looked `through`, so that none comes in above another; the errors' are all found so far.
    pub fn rows<'a>(&'a self, of: Option<&'a Common>) -> impl Iterator<Item = Hit<'a>> {
        (self.found[..self.shown].iter())
            .map(|&(_, of)| self.hit(of))
            .filter(move |hit| of.is_none_or(|of| of.holds(hit)))
    }

    fn hit(&self, of: Of) -> Hit<'_> {
        match of {
            Of::Item(k, at) => Hit::Item(k, &self.finders[&k].found()[at]),
            Of::Note(n) => Hit::Note(n),
        }
    }

    /// The items it has of lane `k`, whole, where it is the List's.
    pub(super) fn kept(&self, k: usize) -> Option<&Store> {
        Some(self.finders.get(&k)?.kept())
    }

    /// Those, which it lets go of.
    pub(super) fn take_kept(&mut self, k: usize) -> Store {
        (self.finders.get_mut(&k)).map_or_else(Store::default, Finder::take_kept)
    }

    /// The share of its span it has looked through.
    pub(super) fn share(&self) -> f64 {
        let Range { start, end } = self.axis;
        let done = self.through().saturating_sub(start) as f64;
        (done / end.saturating_sub(start).max(1) as f64).clamp(0.0, 1.0)
    }

    /// How many rows there are in all.
    pub fn count(&self) -> usize {
        self.shown
    }

    /// How many errors came by that a reader expects.
    pub fn expected(&self) -> usize {
        let expected = self.groups.iter().filter(|g| g.expected);
        expected.map(|g| g.count).sum()
    }

    /// Its rows by what they have in common, the largest group first and of two as large the one
    /// whose row comes first: errors by their words, or by their kind where one says more than
    /// `APART_AT_MOST` different things, and what a find found by its kind. Then the errors a
    /// reader expects.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// The group that the row `hit` is of.
    pub fn group_of(&self, hit: &Hit<'_>) -> Option<&Group> {
        self.groups.iter().find(|g| g.of.holds(hit))
    }

    /// The stretch its rows' small traces share, settled by the first rows it had: None until
    /// there are any.
    pub fn stretch(&self) -> Option<Stretch> {
        self.stretch
    }

    /// Whether it holds as many as it may (`FOUND_AT_MOST`), `through` how far.
    pub fn full(&self) -> bool {
        self.filled.is_some()
    }

    /// Everything that starts before this on the axis is found, but for what lies past where a
    /// decoder stopped or a piece failed to derive (`Running::search_short`).
    pub fn through(&self) -> i64 {
        let looked = self.chains.iter().filter(|c| c.failed.is_none());
        let through = looked.map(|c| c.through(self.axis.end)).min();
        through.map_or(self.until(), |t| t.min(self.until()))
    }

    pub fn over(&self) -> bool {
        let (until, end) = (self.until(), self.axis.end);
        self.chains.iter().all(|c| c.done(until, end))
    }

    /// Where on the axis it stops looking.
    fn until(&self) -> i64 {
        self.filled.unwrap_or(self.axis.end)
    }

    /// Puts what the lanes and the notes hold in order where that has changed, and counts its rows
    /// and their groups again where those have.
    fn settle(&mut self, lanes: &[Lane], expected: &[Common]) {
        let held: usize = self.finders.values().map(|f| f.found().len()).sum();
        let grown = held + self.notes.len() != self.gathered;
        if grown {
            self.gathered = held + self.notes.len();
            self.gather(lanes);
        }
        let shown = match self.question {
            Question::Words(_) if !self.over() => {
                let through = self.through();
                self.found.partition_point(|&(start, _)| start < through)
            }
            _ => self.found.len(),
        };
        if grown || shown != self.shown {
            self.shown = shown;
            self.groups = self.grouped();
            if self.stretch.is_none() && shown > 0 {
                self.stretch = Some(self.settled_stretch(lanes));
            }
        }
        if matches!(self.question, Question::Errors) {
            // Those come by without a row more.
            self.groups.retain(|g| !g.expected);
            let came_by = |of: &Common| {
                let of_lane = |(&k, f): (&usize, &Finder)| Some(f.expected(&of.of_lane(k)?));
                self.finders.iter().filter_map(of_lane).sum()
            };
            let expected = expected.iter().map(|of| Group {
                of: of.clone(),
                count: came_by(of),
                expected: true,
            });
            let expected: Vec<Group> = expected.collect();
            self.groups.extend(expected);
        }
    }

    fn gather(&mut self, lanes: &[Lane]) {
        let notes = self.notes.iter().enumerate();
        self.found = notes.map(|(n, &start)| (start, Of::Note(n))).collect();
        for (&k, finder) in &self.finders {
            let map = &lanes[k].map;
            let items = finder.found().iter().enumerate();
            (self.found).extend(items.map(|(n, m)| (map.axis_saturating(m.start), Of::Item(k, n))));
        }
        self.found.sort_unstable();
        self.found.truncate(FOUND_AT_MOST);
        self.filled = self.found.get(FOUND_AT_MOST - 1).map(|&(start, _)| start);
    }

    fn grouped(&self) -> Vec<Group> {
        // How many different things the errors of a kind say.
        let mut says: HashMap<(usize, KindId), HashSet<&str>> = HashMap::new();
        if matches!(self.question, Question::Errors) {
            for hit in self.rows(None) {
                if let Hit::Item(k, m) = hit {
                    says.entry((k, m.id.kind)).or_default().insert(&m.says);
                }
            }
        }
        let mut at: HashMap<(usize, u16, &str), usize> = HashMap::new();
        let mut groups: Vec<Group> = vec![];
        for hit in self.rows(None) {
            let apart = |k, m: &Match| {
                (says.get(&(k, m.id.kind))).is_some_and(|says| says.len() <= APART_AT_MOST)
            };
            let (key, of) = match hit {
                Hit::Item(k, m) if apart(k, m) => ((0, 0, &m.says[..]), None),
                Hit::Item(k, m) => ((k, m.id.kind.0, ""), Some(Common::Kind(k, m.id.kind))),
                Hit::Note(_) => ((usize::MAX, 0, ""), Some(Common::Notes)),
            };
            let g = *at.entry(key).or_insert_with(|| {
                groups.push(Group {
                    of: of.unwrap_or_else(|| Common::Words(key.2.to_owned())),
                    count: 0,
                    expected: false,
                });
                groups.len() - 1
            });
            groups[g].count += 1;
        }
        // Stable: those as large stay in the order of their first rows.
        groups.sort_by_key(|g| std::cmp::Reverse(g.count));
        groups
    }

    fn settled_stretch(&self, lanes: &[Lane]) -> Stretch {
        let lengths = self.rows(None).map(|hit| match hit {
            Hit::Item(k, m) => {
                let axis = |t| lanes[k].map.axis_saturating(t);
                Some(axis(m.end?).saturating_sub(axis(m.start)))
            }
            Hit::Note(_) => Some(0),
        });
        let whole = self.axis.end.saturating_sub(self.axis.start);
        match self.question {
            Question::Errors => Stretch::around_errors(lengths, whole),
            Question::Words(_) | Question::Rows(..) => Stretch::of(lengths, whole),
        }
    }
}

/// Has `finder` take the items of `lane` that start in `piece` of the span `axis`, and at the
/// span's own start those begun before it that reach into it, as the List lists them.
fn take(
    finder: &mut Finder,
    lane: &Lane,
    items: &BTreeMap<Id, Item>,
    piece: &Range<i64>,
    axis: &Range<i64>,
    question: &Question,
) {
    let on = |t| lane.map.axis_saturating(t);
    let first = piece.start == axis.start;
    let here = |i: &&Item| {
        let start = on(i.start);
        question.asks(&lane.schema, i.id.kind)
            && (piece.contains(&start)
                || first && start < piece.start && i.end.is_none_or(|e| on(e) > piece.start))
    };
    let mut here: Vec<&Item> = items.values().filter(here).collect();
    if matches!(question, Question::Rows(..)) {
        let end = lane.map.first_at(piece.end);
        here.into_iter().for_each(|item| finder.keep(item, end));
        return;
    }
    here.sort_unstable_by_key(|i| (i.start, i.id));
    for item in here {
        if finder.full() {
            return;
        }
        finder.take(&lane.schema, &lane.labels, items, item);
    }
}

impl Running {
    /// Finds what `query` matches over `axis`, in place of the find before: the items of lane
    /// `lane`, or with None those of every lane, among which its rows place `notes`, where on the
    /// axis each note starts whose words match it (`Query::matches`). Its host steps the decode
    /// and reads `search`. A chain decoded again is looked through again, and an analysis added
    /// is too.
    pub fn find_matches(
        &mut self,
        query: Query,
        lane: Option<usize>,
        axis: Range<i64>,
        notes: Vec<i64>,
    ) {
        self.look(SearchFor::Find, Question::Words(query), lane, axis, notes);
    }

    /// Finds every item of an error kind in the recording, of every analysis bound, over again
    /// where it has already. A window, the List, a find and a walk go first. A tally kept to a
    /// span (`DecodeOptions::tally_within`) counts no error outside it, so none is found there
    /// without a decode record.
    pub fn find_errors(&mut self) {
        self.find_errors_in(0..self.recording.length());
    }

    /// `find_errors`, of those that lie in `axis` alone.
    pub fn find_errors_in(&mut self, axis: Range<i64>) {
        self.look(SearchFor::Errors, Question::Errors, None, axis, vec![]);
    }

    /// A search for `rows` over `axis`, and the items that their labels name: what the List has of a
    /// chain too long to decode at once.
    pub(super) fn sift(&mut self, rows: &RowsOf, axis: Range<i64>) -> Search {
        let schema = &self.lanes[rows.lane].schema;
        let named = label_targets(schema, |id| rows.kinds.contains(&id));
        let question = Question::Rows(rows.clone(), named);
        self.search_of(question, Some(rows.lane), axis, vec![])
    }

    /// A reader `expects` the errors that `of` holds, or does no longer: an I2C memory gives no
    /// answer while it writes, and software asks until it does. They aren't among the errors then,
    /// of a search or of an item (`is_error`), and `Search::groups` goes on counting them.
    pub fn expect(&mut self, of: Common, expects: bool) {
        let had = self.expected.iter().position(|e| *e == of);
        match (had, expects) {
            (Some(at), false) => _ = self.expected.remove(at),
            (None, true) => self.expected.push(of.clone()),
            _ => return,
        }
        let which = SearchFor::Errors;
        // Those let go before, and those past the most it holds, are nowhere: it looks again.
        let again = |s: &Search| !expects || s.finders.values().any(Finder::full);
        match self.searches[which as usize].take() {
            Some(s) if again(&s) => {
                self.searches[which as usize] = Some(s);
                self.find_errors();
            }
            Some(mut s) => {
                for (&k, finder) in &mut s.finders {
                    of.of_lane(k).into_iter().for_each(|of| finder.expect(of));
                }
                s.gathered = usize::MAX;
                s.settle(&self.lanes, &self.expected);
                self.searches[which as usize] = Some(s);
            }
            None => {}
        }
    }

    /// The errors a reader expects, in the order they were named.
    pub fn expected(&self) -> &[Common] {
        &self.expected
    }

    /// Whether `item`, among `items` of lane `k`, is an error that a reader doesn't expect: what a
    /// view marks as one.
    pub fn is_error(&self, k: usize, items: &BTreeMap<Id, Item>, item: &Item) -> bool {
        let lane = &self.lanes[k];
        if !lane
            .schema
            .kind(item.id.kind)
            .is_some_and(|kind| kind.error)
        {
            return false;
        }
        let mut expected = self
            .expected
            .iter()
            .filter_map(|of| of.of_lane(k))
            .peekable();
        expected.peek().is_none() || {
            let says = heading(&lane.schema, &lane.labels, items, item);
            !expected.any(|of| of.holds(item.id.kind, &says))
        }
    }

    /// What a reader who expects `item`, an error among `items` of lane `k`, expects with it, and
    /// whether they do: what takes it in already, else its group among the errors found, else its
    /// words. None where it is no error.
    pub fn expects_with(
        &self,
        k: usize,
        items: &BTreeMap<Id, Item>,
        item: &Item,
    ) -> Option<(Common, bool)> {
        let lane = &self.lanes[k];
        let kind = item.id.kind;
        (lane.schema.kind(kind)).filter(|kind| kind.error)?;
        let words = heading(&lane.schema, &lane.labels, items, item);
        Some(self.expects_saying(k, kind, &words))
    }

    /// `expects_with`, of an error of lane `k` by its `kind` and what it `says`.
    pub fn expects_saying(&self, k: usize, kind: KindId, says: &str) -> (Common, bool) {
        let takes = |of: &&Common| of.of_lane(k).is_some_and(|of| of.holds(kind, says));
        if let Some(of) = self.expected.iter().find(takes) {
            return (of.clone(), true);
        }
        let found = self.search(SearchFor::Errors);
        let group = found.and_then(|s| s.groups.iter().map(|g| &g.of).find(takes));
        let of = group.cloned();
        (of.unwrap_or_else(|| Common::Words(says.to_owned())), false)
    }

    fn look(
        &mut self,
        which: SearchFor,
        question: Question,
        lane: Option<usize>,
        axis: Range<i64>,
        mut notes: Vec<i64>,
    ) {
        self.drop_search(which);
        notes.retain(|t| axis.contains(t));
        self.searches[which as usize] = Some(self.search_of(question, lane, axis, notes));
        // A step of the host may be behind `after_step`: what that closed is counted first, as the
        // pass has moved past it.
        self.tally_lanes();
        self.search_step(which);
    }

    fn numbered(&mut self) -> u64 {
        self.searched += 1;
        self.searched
    }

    fn search_of(
        &mut self,
        question: Question,
        lane: Option<usize>,
        axis: Range<i64>,
        notes: Vec<i64>,
    ) -> Search {
        let mut s = Search {
            number: self.numbered(),
            question,
            lane,
            axis,
            notes,
            finders: BTreeMap::new(),
            chains: vec![],
            found: vec![],
            gathered: 0,
            filled: None,
            shown: 0,
            groups: vec![],
            stretch: None,
        };
        for root in 0..self.lanes.len() {
            self.look_through(&mut s, root);
        }
        s
    }

    /// Adds wire analysis lane `root`'s chain to what `s` looks through, from its start, where a
    /// lane of it may hold what that looks for.
    fn look_through(&self, s: &mut Search, root: usize) {
        let before = s.finders.len();
        for (k, lane) in self.lanes.iter().enumerate() {
            let asks = || s.question.asked(&lane.schema).next().is_some();
            if lane.root == root && s.lane.is_none_or(|l| l == k) && asks() {
                let mut finder = Finder::new(s.question.clone());
                if matches!(s.question, Question::Errors) {
                    let expected = self.expected.iter().filter_map(|of| of.of_lane(k));
                    expected.for_each(|of| finder.expect(of));
                }
                s.finders.insert(k, finder);
            }
        }
        if s.finders.len() == before {
            return;
        }
        let from = s.axis.start;
        // Only words may be anywhere: the others wait for the counts to give a place.
        let summaries = self.summary_chain(root);
        let words = matches!(s.question, Question::Words(_));
        let mut pieces = Pieces::new(root, from);
        pieces.closed = !matches!(s.question, Question::Errors);
        s.chains.push(Chain {
            pieces,
            next: (words && !summaries).then_some(s.axis.end),
            fetched: self.fetches.then_some(from),
            begun: None,
            summaries,
            failed: None,
        });
    }

    /// The search `which`, under way or done; None where none was asked for.
    pub fn search(&self, which: SearchFor) -> Option<&Search> {
        self.searches[which as usize].as_ref()
    }

    /// Lets the search `which` go, its chains retired.
    pub fn drop_search(&mut self, which: SearchFor) {
        let gone = self.searches[which as usize].take();
        gone.iter().for_each(|s| self.retire_search(s));
    }

    pub(super) fn retire_search(&mut self, s: &Search) {
        s.chains.iter().for_each(|c| self.retire_piece(c));
    }

    fn retire_piece(&mut self, c: &Chain) {
        if let Some((id, _)) = c.pieces.deriving {
            self.host.retire(id);
        }
    }

    /// Whether a search, of a reader's, for the List's rows or for a file of them, reads no further
    /// until its host has fetched what the next piece reads (`plan_search`).
    pub fn search_waits(&self) -> bool {
        self.waiting().is_some()
    }

    /// Of the search a reader waits for first, its number and the chain whose bytes to fetch next,
    /// the one that has come least far, and where the stretch that reads ends. The errors don't
    /// wait while something goes before them, whose bytes come first too.
    fn waiting(&self) -> Option<(u64, &Chain, i64)> {
        let sift = (self.listing.as_ref()).and_then(|l| l.sift.as_ref());
        let through = self.through.as_ref().map(|(_, s)| s);
        let [find, errors] = &self.searches;
        let errors = (errors.as_ref()).filter(|_| !self.goes_before(SearchFor::Errors));
        let all = [sift, find.as_ref(), through, errors];
        all.into_iter().flatten().find_map(|s| {
            let (until, end) = (s.until(), s.axis.end);
            let waits = (s.chains.iter()).filter(|c| c.waits() && !c.done(until, end));
            let c = waits.min_by_key(|c| c.pieces.at)?;
            Some((s.number, c, c.next?))
        })
    }

    /// The bytes that the next piece of a search reads, as `plan` gives a window's; None where no
    /// piece waits. It reads at most `bytes` that aren't `held`, or the least a piece can where
    /// that is more. Where the pass is less than a piece ahead there are none, to the stretch's
    /// end: it reads right behind the pass what that has just read.
    pub fn plan_search(
        &self,
        bytes: u64,
        held: impl Fn(u64, u32) -> bool,
    ) -> Result<Option<SearchPlan>, String> {
        let Some((search, c, next)) = self.waiting() else {
            return Ok(None);
        };
        let root = c.pieces.root;
        let (to, ranges) = self.plan_piece(root, c.pieces.at..next, bytes, held)?;
        Ok(Some(SearchPlan {
            search,
            root,
            to,
            ranges,
        }))
    }

    /// The host has fetched what the search numbered `search` reads of wire analysis lane `root`'s
    /// chain up to `to` on the axis (`plan_search`): it goes on to there, where there still is one.
    pub fn search_on(&mut self, search: u64, root: usize, to: i64) {
        let sift = (self.listing.as_mut()).and_then(|l| l.sift.as_mut());
        let through = self.through.as_mut().map(|(_, s)| s);
        let all = (self.searches.iter_mut().flatten())
            .chain(sift)
            .chain(through);
        let chains = (all.filter(|s| s.number == search)).flat_map(|s| &mut s.chains);
        for c in chains.filter(|c| c.pieces.root == root) {
            c.fetched = Some(to);
        }
        self.tally_lanes();
        self.searches_step();
    }

    /// After a step, or once bytes are fetched: each search goes on.
    pub(super) fn searches_step(&mut self) {
        self.sift_step();
        self.rows_step();
        self.search_step(SearchFor::Find);
        self.search_step(SearchFor::Errors);
    }

    /// Looks again through wire analysis lane `root`'s chain, which the host decodes again or
    /// which has gained an analysis. What was found of the others stays.
    pub(super) fn searches_restarted(&mut self, root: usize) {
        for which in [SearchFor::Find, SearchFor::Errors] {
            let Some(mut s) = self.searches[which as usize].take() else {
                continue;
            };
            // What a host fetches for it now is for pieces that are gone.
            s.number = self.numbered();
            for c in s.chains.extract_if(.., |c| c.pieces.root == root) {
                self.retire_piece(&c);
            }
            s.finders.retain(|&k, _| self.lanes[k].root != root);
            self.look_through(&mut s, root);
            // As many may be found again as were let go.
            s.gathered = usize::MAX;
            s.settle(&self.lanes, &self.expected);
            self.searches[which as usize] = Some(s);
        }
    }

    /// After a step: takes in the piece that is derived, moves each chain on to where its counts
    /// next hold an error, and derives the next piece where nothing goes before it.
    pub(super) fn search_step(&mut self, which: SearchFor) {
        let Some(mut s) = self.searches[which as usize].take_if(|s| !s.over()) else {
            return;
        };
        self.go_on(&mut s, |r| r.goes_before(which));
        self.searches[which as usize] = Some(s);
    }

    /// Goes on with `s`, which `waits` where it is to derive no piece now.
    pub(super) fn go_on(&mut self, s: &mut Search, waits: impl FnOnce(&Self) -> bool) {
        for c in &mut s.chains {
            let root = c.pieces.root;
            if c.summaries {
                self.take_summaries(c, (&mut s.finders, &s.question), &s.axis);
                continue;
            }
            let (at, end) = (c.pieces.at, c.pieces.deriving.map(|(_, end)| end));
            self.piece_taken(&mut c.pieces, |k, lane, items, piece| {
                if let Some(finder) = s.finders.get_mut(&k) {
                    take(finder, lane, items, piece, &s.axis, &s.question);
                }
            });
            if c.pieces.at != at {
                let of = s
                    .finders
                    .iter()
                    .filter(|(k, _)| self.lanes[**k].root == root);
                let begun =
                    of.filter_map(|(&k, f)| Some(self.lanes[k].map.axis_saturating(f.begun()?)));
                c.begun = begun.min();
                if c.fetched == end && end > Some(c.pieces.at) {
                    // An item begun there runs on past what is fetched.
                    c.fetched = Some(c.pieces.at);
                }
            }
            self.next_place(c, (&s.finders, &s.question), &s.axis);
        }
        s.settle(&self.lanes, &self.expected);
        let deriving = |c: &Chain| c.pieces.deriving.is_some();
        if !s.chains.iter().any(deriving) && !waits(self) {
            let (until, end) = (s.until(), s.axis.end);
            s.chains.sort_by_key(|c| c.pieces.at);
            for c in s.chains.iter_mut().filter(|c| !c.done(until, end)) {
                if !self.figured(c.pieces.root, &s.finders, &s.question) {
                    continue;
                }
                let next = c.next.unwrap_or(c.pieces.at);
                let to = c.fetched.map_or(next, |fetched| fetched.min(next));
                c.failed = self.piece_next(&mut c.pieces, to).err();
                if deriving(c) {
                    break;
                }
            }
        }
    }

    /// Whether the summaries that `finders` ask for of wire analysis lane `root`'s chain are whole:
    /// a piece's chain takes the figures of a session or a group from the whole pass.
    fn figured(&self, root: usize, finders: &BTreeMap<usize, Finder>, asked: &Question) -> bool {
        let lanes = finders.keys().map(|&k| &self.lanes[k]);
        lanes.filter(|l| l.root == root).all(|l| {
            l.summaries.is_some()
                || self.host.over(l.id)
                || !asked.asked(&l.schema).any(|kind| kind.summary)
        })
    }

    /// Looks through chain `c`, of summaries alone, once they are whole.
    fn take_summaries(
        &self,
        c: &mut Chain,
        s: (&mut BTreeMap<usize, Finder>, &Question),
        axis: &Range<i64>,
    ) {
        let (finders, question) = s;
        let root = c.pieces.root;
        if c.pieces.at >= axis.end || !self.figured(root, finders, question) {
            return;
        }
        for (&k, finder) in finders
            .iter_mut()
            .filter(|(k, _)| self.lanes[**k].root == root)
        {
            if let Some(held) = self.summaries_of(k) {
                take(finder, &self.lanes[k], held.items(), axis, axis, question);
            }
        }
        c.pieces.at = axis.end;
    }

    /// Whether something else goes before the search `which`: a window or the List's span being
    /// derived. Before the errors, whatever else a reader asked for goes too, a find or a
    /// persistence view's walk or a file of a list's rows, and the List's span even while it only
    /// waits for the pass, which a piece would hold up.
    fn goes_before(&self, which: SearchFor) -> bool {
        self.derives_shown()
            || which == SearchFor::Errors
                && (self.listed() == Some(Listing::Waiting)
                    || self.search(SearchFor::Find).is_some_and(|f| !f.over())
                    || self.through.is_some()
                    || self.walk.as_ref().is_some_and(|w| !w.over()))
    }

    /// Moves chain `c` on to the next place its counts give, or as far as they reach where they
    /// give none, `end` at most; and says where the places to derive with it end. Two are derived
    /// together unless a whole stretch between checkpoints lies between them: a derive of its own
    /// would save the second less than that, and costs a fetch.
    fn next_place(
        &self,
        c: &mut Chain,
        s: (&BTreeMap<usize, Finder>, &Question),
        axis: &Range<i64>,
    ) {
        let (root, at, end) = (c.pieces.root, c.pieces.at, axis.end);
        if c.pieces.deriving.is_some() || c.next.is_some_and(|next| at < next) || at >= end {
            return;
        }
        c.next = None;
        let map = &self.lanes[root].map;
        let counted = self.places_counted(root, s).min(end);
        let place = |from: i64| {
            // What reaches into the span from before its start isn't counted in it.
            let first = from == axis.start && matches!(s.1, Question::Rows(..));
            let place = match first {
                true => Some(from..from + 1),
                false => self.next_counted(root, s, from),
            };
            place.filter(|p| p.start < counted)
        };
        let Some(first) = place(at) else {
            c.pieces.at = at.max(counted);
            return;
        };
        c.pieces.at = first.start;
        // Behind a pass, only up to its last checkpoint: what lies between two derives once then,
        // rather than over again after each step of the pass.
        let id = self.lanes[root].id;
        let reach = match self.host.over(id) || self.whole(root) {
            true => counted,
            false => {
                let last = self.derives_from(root, self.host.consumed(id));
                counted.min(map.axis_saturating(last))
            }
        };
        let end_of = |p: &Range<i64>| p.end.min(end);
        if end_of(&first) > reach {
            return;
        }
        let Some(most) = self.piece_end(root, first.start, reach) else {
            return;
        };
        let near = |to: i64, p: &Range<i64>| {
            let from = self.derives_from(root, map.first_at(p.start));
            self.derives_from(root, from.saturating_sub(1)) <= map.first_at(to)
        };
        let mut next = end_of(&first);
        while next < most
            && let Some(p) = place(next).filter(|p| end_of(p) <= reach)
            && near(next, &p)
        {
            next = end_of(&p);
        }
        c.next = Some(next.min(most));
    }

    /// The lanes of wire analysis lane `root`'s chain that a search of `finders` looks at.
    fn looked_at<'a>(
        &'a self,
        root: usize,
        finders: &'a BTreeMap<usize, Finder>,
    ) -> impl Iterator<Item = &'a Lane> {
        let lanes = finders.keys().map(|&k| &self.lanes[k]);
        lanes.filter(move |l| l.root == root)
    }

    /// The first place from `from` on in wire analysis lane `root`'s chain: a bucket of the counts
    /// of a row that has a kind asked for, where that holds an item; or where an item of one starts
    /// that the pass holds open, which it counts only as it closes.
    fn next_counted(
        &self,
        root: usize,
        (finders, asked): (&BTreeMap<usize, Finder>, &Question),
        from: i64,
    ) -> Option<Range<i64>> {
        let places = self.looked_at(root, finders).flat_map(|l| {
            let counts = l.counting(true);
            let has = |row: usize| asked.asked(&l.schema).any(|kind| kind.row == row);
            let marked = matches!(asked, Question::Rows(rows, _) if rows.marked);
            let counted = (counts.rows().iter().enumerate())
                .filter(move |&(_, &row)| has(row))
                .filter_map(move |(r, _)| match marked {
                    true => counts.mark_nearest(r, from),
                    false => counts.row_nearest(r, from, true),
                });
            let open = (self.host.store(l.id).items().values())
                .filter(|i| i.end.is_none())
                .filter(|i| asked.asks(&l.schema, i.id.kind))
                .map(|i| l.map.axis_saturating(i.start))
                .filter(move |&t| t >= from);
            counted.chain(open.map(|t| t..t.saturating_add(1)))
        });
        (places.map(|p| p.start.max(from)..p.end)).min_by_key(|p| p.start)
    }

    /// How far on the axis wire analysis lane `root`'s chain has counted what a search of `finders`
    /// asks for, or holds it open: all that starts before this.
    fn places_counted(
        &self,
        root: usize,
        (finders, _): (&BTreeMap<usize, Finder>, &Question),
    ) -> i64 {
        let lanes = self.looked_at(root, finders);
        let counted = lanes.map(|l| match l.overview.is_some() || self.host.over(l.id) {
            true => i64::MAX,
            false => l.map.axis_saturating(self.host.start_frontier(l.id)),
        });
        counted.min().unwrap_or(i64::MAX)
    }

    /// Where the decoders that search `s` reads of stopped, once it has come past there: each stop
    /// of the lane that broke the rule, once for all those it stopped.
    fn stops<'a>(&'a self, s: &'a Search) -> impl Iterator<Item = (usize, &'a StoppedAt)> {
        let by = |&k: &usize| self.host.stopped_by(self.lanes[k].id);
        let stopped: BTreeSet<_> = s.finders.keys().filter_map(by).collect();
        self.lanes.iter().enumerate().filter_map(move |(k, lane)| {
            let stop = (self.host.stopped(lane.id)).filter(|_| stopped.contains(&lane.id))?;
            let c = s.chains.iter().find(|c| c.pieces.root == lane.root)?;
            (lane.map.axis_saturating(stop.at) < c.pieces.at).then_some((k, stop))
        })
    }

    /// Why some of what the search `which` looks for may be missing, though `Search::over`: where a
    /// decoder it reads of stopped, or why a piece failed to derive. Of a find that looked through
    /// it all and found nothing, what to type.
    pub fn search_short(&self, which: SearchFor) -> Option<String> {
        let s = self.search(which)?;
        let mut why: Vec<String> = (self.stops(s))
            .map(|(k, stop)| self.stop_says(k, stop))
            .collect();
        why.extend(s.chains.iter().filter_map(|c| c.failed.clone()));
        if why.is_empty() && which == SearchFor::Find && s.over() && s.found.is_empty() {
            return Some(of(FIND_HOW).to_owned());
        }
        (!why.is_empty()).then(|| why.join("; "))
    }

    /// The line over the find's rows, `rows` of them: how many it has found, how far it is while it
    /// runs or then where it looked, and how many of them the rows leave out. None where there is
    /// no find.
    pub fn find_line(&self, rows: usize) -> Option<String> {
        let f = self.search(SearchFor::Find)?;
        let map = f.lane.map_or(Mapping::IDENTITY, |k| self.lanes[k].map);
        let time = |t| format_interval(t, self.recording.timebase(), map.m());
        let count = f.count();
        let hidden = match count.saturating_sub(rows) {
            0 => None,
            n if n == count => Some(tr!("all hidden").to_owned()),
            n => Some(tr_n!(n, "{n} hidden", n = grouped(n as u64))),
        };
        let with_hidden = |line: String| match &hidden {
            Some(hidden) => tr!("{first}, {second}", first = line, second = hidden),
            None => line,
        };
        if f.full() && f.over() {
            let most = grouped(FOUND_AT_MOST as u64);
            let to = time(f.through());
            return Some(with_hidden(tr!("The first {most}, up to {to}", most, to)));
        }
        let found = match count {
            0 => tr_in!("how many were found", "None").to_owned(),
            n => grouped(n as u64),
        };
        let stops = (self.stops(f)).map(|(k, stop)| self.lanes[k].map.axis_saturating(stop.at));
        let failed = (f.chains.iter().filter(|c| c.failed.is_some())).map(|c| c.pieces.at);
        let line = match stops.chain(failed).min() {
            Some(at) => tr_n!(count, "{found} found, up to {to}", found, to = time(at)),
            None if !f.over() => {
                let done = f.through().saturating_sub(f.axis.start) as f64;
                let all = f.axis.end.saturating_sub(f.axis.start).max(1) as f64;
                tr_n!(
                    count,
                    "{found} found, {percent} %",
                    found,
                    percent = format!("{:.0}", (done / all * 100.0).floor())
                )
            }
            // Short enough for the narrowest list.
            None if hidden.is_some() => tr_n!(count, "{found} found", found),
            None if f.axis == (0..self.recording.length()) => {
                tr_n!(count, "{found} found in the whole capture", found)
            }
            None => tr_n!(count, "{found} found in the span", found),
        };
        Some(with_hidden(line))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::walk::tests::{
        CAN, SMBUS, UARTS, WIRE, bound, bound_to, connected, half_broken, opened, recorded,
        request, sample, swd, transfer, written,
    };
    use super::super::{Asked, Change, DecodeOptions};
    use super::SearchFor::{Errors, Find};
    use super::*;
    use crate::text;
    use escapement_tickwave_decode::recipe::Recipe;
    use escapement_tickwave_decode::{Setting, WindowId};
    use escapement_tickwave_view::Recording;

    /// SWD on `SWCLK1` and `SWDIO1`, and ADIv5, which has no error kind, on each.
    const TWO: &str = r#"
[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "wire" } }

[[decode]]
id = "other"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK1", SWDIO = "SWDIO1" }
"#;

    fn two() -> String {
        format!("{WIRE}{TWO}")
    }

    /// What a target answers a transfer.
    enum Ack {
        Ok,
        Wait,
        Fault,
        Invalid,
    }

    /// SWD's bits, transfer `k` of `n` answered as `ack` says of it, the first four OK.
    fn answered(n: u32, ack: impl Fn(u32) -> Ack) -> Vec<bool> {
        let mut bits = connected();
        for k in 4..n {
            let refused = match ack(k) {
                Ack::Ok => {
                    transfer(&mut bits, true, k % 3 == 0, 0xC, k);
                    continue;
                }
                Ack::Wait => [false, true, false],
                Ack::Fault => [false, false, true],
                Ack::Invalid => [true, true, false],
            };
            request(&mut bits, true, true, 0xC);
            bits.push(true);
            bits.extend(refused);
            bits.extend([true, false, false]);
        }
        bits
    }

    /// WAITs and FAULTs on one row, a WAIT every 7 transfers and a FAULT every `every`.
    fn mixed(n: u32, every: u32) -> Vec<bool> {
        answered(n, |k| match k {
            k if k % every == 5 => Ack::Fault,
            k if k % 7 == 0 => Ack::Wait,
            _ => Ack::Ok,
        })
    }

    fn pieces_of(n: u64) -> DecodeOptions {
        DecodeOptions {
            list_at_most: n,
            ..DecodeOptions::default()
        }
    }

    fn finding(r: &Running) -> &Search {
        r.search(Find).unwrap()
    }

    fn errors(r: &Running) -> &Search {
        r.search(Errors).unwrap()
    }

    /// The errors asked for, of a host that `fetches` the bytes or has them all.
    fn look_for_errors(r: &mut Running, fetches: bool) {
        r.fetches = fetches;
        r.find_errors();
    }

    fn step(r: &mut Running) -> bool {
        r.host.step().unwrap() | r.after_step()
    }

    /// Whether it is the search `which` that waits for bytes.
    fn waits(r: &Running, which: SearchFor) -> bool {
        (r.waiting()).is_some_and(|(n, ..)| n == r.search(which).unwrap().number)
    }

    /// Has what waits for bytes read on, as once its host has fetched them.
    fn fetched(r: &mut Running) {
        if let Some(plan) = r.plan_search(1 << 20, |_, _| false).unwrap() {
            r.search_on(plan.search, plan.root, plan.to);
        }
    }

    /// The window chain deriving a piece of the search `which`.
    fn deriving(r: &Running, which: SearchFor) -> Option<WindowId> {
        let mut chains = r.search(which)?.chains.iter();
        chains.find_map(|c| c.pieces.deriving.map(|(id, _)| id))
    }

    /// The items the runs of window chain `id` have opened, from the checkpoint it began at.
    fn opens(r: &Running, id: WindowId) -> u64 {
        let runs = r.lanes.iter().filter_map(|l| r.host.window_run(id, l.id));
        runs.map(|run| run.store().counts.opens).sum()
    }

    /// Steps `r` until its errors are over, `each` step, fetching nothing for each piece it waits
    /// for. How many items the chains derived for them opened.
    fn found_all(r: &mut Running, mut each: impl FnMut(&Running)) -> u64 {
        let (mut idle, mut opened) = (0, 0);
        // The chain under way, the items it began with and those it has opened.
        let mut chain: Option<(WindowId, u64, u64)> = None;
        while !errors(r).over() {
            fetched(r);
            if let Some(id) = deriving(r, Errors)
                && chain.is_none_or(|(was, ..)| was != id)
            {
                opened += chain.map_or(0, |(_, from, to)| to - from);
                chain = Some((id, opens(r, id), opens(r, id)));
            }
            let more = r.host.step().unwrap();
            if let Some((id, _, to)) = &mut chain
                && deriving(r, Errors) == Some(*id)
            {
                *to = opens(r, *id);
            }
            let more = r.after_step() | more;
            each(r);
            idle = if more { 0 } else { idle + 1 };
            assert!(idle < 3, "the errors stopped short of the end");
        }
        opened + chain.map_or(0, |(_, from, to)| to - from)
    }

    /// An error: its lane, its id, its start and end, and what it says.
    type Said = (usize, Id, i64, Option<i64>, String);

    fn said(r: &Running) -> Vec<Said> {
        let rows = r.search(Errors).unwrap().rows(None);
        rows.map(|hit| match hit {
            Hit::Item(lane, i) => (lane, i.id, i.start, i.end, i.says.clone()),
            Hit::Note(_) => unreachable!("an error is an item"),
        })
        .collect()
    }

    /// The errors among every item of `rec`, as the List decodes the whole of it at once, in order
    /// of time.
    fn decoded(rec: &Arc<Recording>, recipe: &str) -> Vec<Said> {
        let mut r = bound_to(rec, recipe, &pieces_of(u64::MAX));
        let mut out = vec![];
        for root in 0..r.lanes.len() {
            if r.lanes[root].reads.is_some() {
                continue;
            }
            r.list_span(root, 0..rec.length()).unwrap();
            while r.listed() != Some(Listing::Listed) {
                assert!(step(&mut r) || r.listed() == Some(Listing::Listed));
            }
            for (k, lane) in r.lanes.iter().enumerate().filter(|(_, l)| l.root == root) {
                let items = r.listed_store(k).unwrap().items();
                for i in items
                    .values()
                    .filter(|i| lane.schema.kinds[usize::from(i.id.kind.0)].error)
                {
                    let says = text::heading(&lane.schema, &lane.labels, items, i);
                    let at = lane.map.axis_saturating(i.start);
                    out.push((at, (k, i.id, i.start, i.end, says)));
                }
            }
        }
        out.sort_by_key(|(at, e)| (*at, e.0, e.1));
        out.into_iter().map(|(_, e)| e).collect()
    }

    /// The errors of `file` under `recipe`, with its bytes all here or fetched, in pieces of 60
    /// items or as long as may be: each time those of the whole decoded at once.
    fn finds_what_a_decode_holds(file: Vec<u8>, recipe: &str) -> Vec<Said> {
        let rec = opened(file, None);
        let every = decoded(&rec, recipe);
        for (most, fetches) in [(60, false), (60, true), (150_000, false), (150_000, true)] {
            let mut r = bound_to(&rec, recipe, &pieces_of(most));
            look_for_errors(&mut r, fetches);
            let mut through = 0;
            found_all(&mut r, |r| {
                let e = errors(r);
                assert!(e.through() >= through, "it went back");
                through = e.through();
                // Those before `through` are all there already.
                let start = |s: &Said| r.lanes[s.0].map.axis_saturating(s.2) < through;
                let so_far = said(r);
                let before: Vec<&Said> = so_far.iter().filter(|s| start(s)).collect();
                assert!(before.iter().copied().eq(every.iter().filter(|s| start(s))));
            });
            assert_eq!(said(&r), every, "{most} at most, fetched: {fetches}");
            assert_eq!(errors(&r).through(), rec.length());
            assert!(!errors(&r).full() && r.search_short(Errors).is_none());
            assert!(deriving(&r, Errors).is_none(), "a chain left");
        }
        every
    }

    /// Asked for, and told of bytes, between a step of the decode and its end, however far that had
    /// come.
    #[test]
    fn errors_asked_for_in_the_middle_of_a_step_are_all_found() {
        let rec = opened(written(&[mixed(300, 11)]), None);
        let every = decoded(&rec, WIRE);
        for fetches in [false, true] {
            for steps in 0.. {
                let mut r = bound_to(&rec, WIRE, &pieces_of(60));
                (0..steps).for_each(|_| _ = step(&mut r));
                let more = r.host.step().unwrap();
                look_for_errors(&mut r, fetches);
                r.after_step();
                while !errors(&r).over() {
                    r.host.step().unwrap();
                    fetched(&mut r);
                    r.after_step();
                }
                assert_eq!(said(&r), every, "after {steps} steps, fetched: {fetches}");
                if !more {
                    break;
                }
            }
        }
    }

    /// Over two analyses at once and one stacked on the first, FAULTs among the WAITs of their row,
    /// with a decode record and without.
    #[test]
    fn the_errors_are_those_of_the_whole_decoded_at_once() {
        let file = written(&[mixed(1_200, 41), mixed(1_000, 59)]);
        let every = finds_what_a_decode_holds(file.clone(), &two());
        let of = |lane| every.iter().filter(|e| e.0 == lane).count();
        assert_eq!((of(0), of(1), of(2)), (30, 0, 17));
        assert!(every.iter().all(|e| e.4.contains("FAULT")), "{every:?}");
        assert!(
            every.windows(2).any(|w| w[0].0 == 0 && w[1].0 == 2)
                && every.windows(2).any(|w| w[0].0 == 2 && w[1].0 == 0),
            "one analysis's lie among the other's"
        );
        let file = recorded(&file, &two(), 1 << 10);
        assert_eq!(finds_what_a_decode_holds(file, &two()), every);
    }

    /// Each decoder that gives errors, over a capture that holds some.
    #[test]
    fn each_decoders_errors_are_those_of_the_whole_decoded_at_once() {
        for (name, recipe, errors) in [
            ("can", CAN, 2),
            ("i2c", SMBUS, 2),
            ("smbus", SMBUS, 5),
            ("swd-wait-runs", WIRE, 1),
            ("uart", UARTS, 3),
        ] {
            let file = sample(name);
            let every = finds_what_a_decode_holds(file.clone(), recipe);
            assert_eq!(every.len(), errors, "{name}");
            let file = recorded(&file, recipe, 1 << 6);
            assert_eq!(finds_what_a_decode_holds(file, recipe), every, "{name}");
        }
    }

    /// In 40,000 transfers, two FAULTs lie next to each other and one far from them. With a decode
    /// record, the errors decode only from the checkpoint before each of the two places, and the
    /// pass nothing: 852 items, parts included, of the 199,997. Behind a pass they decode from its
    /// checkpoints, which lie further apart: 7,172.
    #[test]
    fn a_long_capture_with_few_errors_decodes_little_of_it() {
        let ack = |k| match k {
            9_000 | 9_010 | 31_000 => Ack::Fault,
            _ => Ack::Ok,
        };
        let file = written(&[answered(40_000, ack)]);
        for (file, most, by_pass) in [
            (recorded(&file, WIRE, 1 << 14), 1_000, 0),
            (file, 8_000, 199_997),
        ] {
            let rec = opened(file, None);
            let mut r = bound_to(&rec, WIRE, &DecodeOptions::default());
            r.find_errors();
            let opened = found_all(&mut r, |_| ());
            assert_eq!(errors(&r).count(), 3);
            assert_eq!(r.host.store(r.lanes[0].id).counts.opens, by_pass);
            assert!(opened > 0 && opened <= most, "it decoded {opened} items");
        }
    }

    /// Where no row of an error kind holds an item, a decode record says so at once, and a pass as
    /// far as it has come: nothing is derived or fetched.
    #[test]
    fn a_capture_without_errors_derives_nothing() {
        let file = written(&[answered(3_000, |_| Ack::Ok), answered(3_000, |_| Ack::Ok)]);
        let rec = opened(recorded(&file, &two(), 1 << 10), None);
        let mut r = bound_to(&rec, &two(), &pieces_of(60));
        for fetches in [false, true] {
            look_for_errors(&mut r, fetches);
            let e = errors(&r);
            assert!(e.over() && e.count() == 0 && e.through() == rec.length());
        }
        let rec = opened(file, None);
        let mut r = bound_to(&rec, &two(), &pieces_of(60));
        look_for_errors(&mut r, true);
        let mut came = vec![];
        while !errors(&r).over() {
            assert!(step(&mut r), "it stopped short of the end");
            assert!(deriving(&r, Errors).is_none() && !waits(&r, Errors));
            came.push(errors(&r).through());
        }
        came.dedup();
        assert!(came.len() > 10, "it follows the pass: {came:?}");
    }

    /// What a reader asked for goes first: no piece begins and no bytes are wanted while a window,
    /// the List, a find or a walk still reads.
    #[test]
    fn the_errors_wait_for_what_a_reader_asked_for() {
        let rec = opened(written(&[mixed(3_000, 41)]), None);
        let every = decoded(&rec, WIRE);
        let all = 0..rec.length();
        type Under = (
            &'static str,
            fn(&mut Running, Range<i64>),
            fn(&Running) -> bool,
        );
        let under: [Under; 4] = [
            (
                "a window",
                |r, _| {
                    let window = 100_000..110_000;
                    let (width, per_second) = (1e6, 40e6);
                    r.ask(&Asked {
                        window,
                        width,
                        per_second,
                    })
                    .unwrap();
                },
                |r| r.chains[0].pending.is_some(),
            ),
            (
                "the List",
                |r, all| {
                    r.list_span(0, all).unwrap();
                },
                |r| r.listed() != Some(Listing::Listed),
            ),
            (
                "a find",
                |r, all| {
                    r.find_matches(query("0x0"), Some(0), all, vec![]);
                },
                |r| !finding(r).over(),
            ),
            (
                "a walk",
                |r, all| {
                    let transfer = r.lanes[0].schema.kind_id("transfer").unwrap();
                    r.walk_span(all, &[(0, transfer)], None).unwrap();
                },
                |r| !r.walk.as_ref().unwrap().over(),
            ),
        ];
        for (what, ask, reads) in under {
            for (passed, fetches) in [(true, false), (true, true), (false, false), (false, true)] {
                let mut r = bound_to(&rec, WIRE, &pieces_of(20_000));
                while passed && step(&mut r) {}
                ask(&mut r, all.clone());
                look_for_errors(&mut r, fetches);
                let mut steps = 0;
                while reads(&r) {
                    assert!(
                        deriving(&r, Errors).is_none(),
                        "beside {what}, at step {steps}"
                    );
                    assert!(!waits(&r, Errors), "wants bytes beside {what}");
                    step(&mut r);
                    steps += 1;
                }
                assert!(steps > 1, "{what} was over at once");
                found_all(&mut r, |_| ());
                assert_eq!(said(&r), every, "after {what}");
            }
        }
    }

    /// UART on the lines the two SWDs have, at a bit every 4 ticks, each byte with an even parity
    /// bit.
    const PARITY: &str = r#"
[[decode]]
id = "a"
decoder = "uart"
version = 1
inputs = { line = "SWDIO" }
settings = { baud = 10000000, parity = "odd" }

[[decode]]
id = "b"
decoder = "uart"
version = 1
inputs = { line = "SWDIO1" }
settings = { baud = 10000000, parity = "even" }
"#;

    /// `n` bytes with even parity as a UART sends them, but with odd in each byte `wrong` says.
    fn sent(n: u32, wrong: impl Fn(u32) -> bool) -> Vec<bool> {
        let mut bits = vec![true; 20];
        for k in 0..n {
            let byte = |b: u32| k >> b & 1 != 0;
            bits.push(false);
            bits.extend((0..8).map(byte));
            bits.push((0..8).fold(wrong(k), |parity, b| parity ^ byte(b)));
            bits.extend([true, true]);
        }
        bits
    }

    /// Full, it holds the first and says how far it got, where one chain fills it with the other's
    /// among them. The first then decoded with the right parity, it has none, and there is room for
    /// the other's from there on, which had been let go.
    #[test]
    fn a_full_list_holds_the_first_errors_and_says_how_far_it_got() {
        let file = written(&[sent(10_500, |_| false), sent(10_500, |k| k % 4 == 3)]);
        let rec = opened(file, None);
        let every = decoded(&rec, PARITY);
        let theirs = || every.iter().filter(|e| e.0 == 1).cloned();
        assert_eq!((every.len(), theirs().count()), (13_125, 2_625));
        for fetches in [false, true] {
            let mut r = bound_to(&rec, PARITY, &pieces_of(900));
            look_for_errors(&mut r, fetches);
            found_all(&mut r, |r| {
                assert!(errors(r).count() <= FOUND_AT_MOST);
            });
            let e = errors(&r);
            assert!(e.full() && e.over());
            let first = &every[..FOUND_AT_MOST];
            assert_eq!(said(&r), first);
            assert_eq!(e.through(), first[FOUND_AT_MOST - 1].2);
            assert_eq!(r.search_short(Errors), None);

            // The first's expected, there is room for all of the other's.
            let ours = Common::Kind(0, every[0].1.kind);
            r.expect(ours.clone(), true);
            assert!(!errors(&r).full() && !errors(&r).over());
            found_all(&mut r, |_| ());
            assert_eq!(said(&r), theirs().collect::<Vec<_>>());
            assert_eq!(errors(&r).expected(), 10_500);
            r.expect(ours, false);
            found_all(&mut r, |_| ());
            assert_eq!(said(&r), first);

            let right = [
                ("baud".to_owned(), Setting::Int(10_000_000)),
                ("parity".to_owned(), Setting::Name("even".into())),
            ];
            r.rebind(0, &right).unwrap();
            assert!(!errors(&r).full() && !errors(&r).over());
            found_all(&mut r, |_| ());
            assert_eq!(said(&r), theirs().collect::<Vec<_>>());
            assert_eq!(errors(&r).through(), rec.length());
        }
    }

    /// SWD's bits, transfer `k` of `n` refused where `to` gives what it asked of the debug port or
    /// an access port, whether it read, and its register.
    fn refused(n: u32, to: impl Fn(u32) -> Option<(bool, bool, u32)>) -> Vec<bool> {
        let mut bits = connected();
        for k in 4..n {
            let Some((ap, read, register)) = to(k) else {
                transfer(&mut bits, true, k % 3 == 0, 0xC, k);
                continue;
            };
            request(&mut bits, ap, read, register);
            bits.extend([true, false, false, true, true, false, false]);
        }
        bits
    }

    /// What each group says of itself, how many it has, and whether a reader expects them.
    fn grouped(r: &Running) -> Vec<(Common, usize, bool)> {
        let groups = errors(r).groups().iter();
        groups
            .map(|g| (g.of.clone(), g.count, g.expected))
            .collect()
    }

    /// Those a reader expects leave the list, asked for before the search, in the middle of it or
    /// after, and have a group with their count. They come back once they aren't expected. An item
    /// is an error as long as it's in the list.
    #[test]
    fn errors_a_reader_expects_are_counted_apart() {
        let polled = |k| (k % 5 == 0).then_some((true, true, if k % 45 == 0 { 0x4 } else { 0xC }));
        let rec = opened(written(&[refused(600, polled)]), None);
        let every = decoded(&rec, WIRE);
        let often = Common::Words(every[0].4.clone());
        let holds = |e: &&Said| Common::Words(e.4.clone()) == often;
        let (expected, rest): (Vec<_>, Vec<_>) = every.iter().cloned().partition(|e| holds(&e));
        assert_eq!((expected.len(), rest.len()), (106, 13));
        let rare = Common::Words(rest[0].4.clone());
        let mut r = bound_to(&rec, WIRE, &pieces_of(u64::MAX));
        r.expect(often.clone(), true);
        r.list_span(0, 0..rec.length()).unwrap();
        while r.listed() != Some(Listing::Listed) {
            assert!(step(&mut r) || r.listed() == Some(Listing::Listed));
        }
        let items = r.listed_store(0).unwrap().items();
        let marked = items.values().filter(|i| r.is_error(0, items, i));
        assert_eq!(marked.count(), 13);
        let with = items.values().map(|i| r.expects_with(0, items, i));
        let with: Vec<_> = with.collect();
        let of = |of: &Common, expected| {
            let is = |w: &&(Common, bool)| w.0 == *of && w.1 == expected;
            with.iter().flatten().filter(is).count()
        };
        let known = (of(&often, true), of(&rare, false));
        assert_eq!(known, (106, 13));
        assert_eq!(with.iter().flatten().count(), 119, "no transfer is one");
        for after in [None, Some(0), Some(4), Some(usize::MAX)] {
            let mut r = bound_to(&rec, WIRE, &pieces_of(60));
            if after.is_none() {
                r.expect(often.clone(), true);
            }
            look_for_errors(&mut r, false);
            for _ in 0..after.unwrap_or(0) {
                if errors(&r).over() {
                    break;
                }
                step(&mut r);
            }
            r.expect(often.clone(), true);
            assert!(said(&r).iter().all(|e| !holds(&e)), "{after:?}");
            found_all(&mut r, |_| ());
            assert_eq!(said(&r), rest, "{after:?}");
            assert_eq!((errors(&r).count(), errors(&r).expected()), (13, 106));
            let apart = [(rare.clone(), 13, false), (often.clone(), 106, true)];
            assert_eq!(grouped(&r), apart, "{after:?}");
            r.expect(often.clone(), false);
            found_all(&mut r, |_| ());
            assert_eq!(said(&r), every, "{after:?}");
            assert_eq!(
                grouped(&r),
                [(often.clone(), 106, false), (rare.clone(), 13, false)]
            );
        }
    }

    /// A list that one analysis fills by itself lets go of what comes after in the same piece: with
    /// the most of them expected, those are found and counted too.
    #[test]
    fn a_full_lists_errors_expected_make_room_for_all_the_others() {
        let to = |k| Some((true, true, if k % 100 == 7 { 0x4 } else { 0xC }));
        let rec = opened(written(&[refused(10_604, to)]), None);
        let mut r = bound_to(&rec, WIRE, &pieces_of(900));
        look_for_errors(&mut r, false);
        found_all(&mut r, |_| ());
        assert!(errors(&r).full());
        let often = errors(&r).groups()[0].of.clone();
        r.expect(often, true);
        found_all(&mut r, |_| ());
        assert_eq!((errors(&r).count(), errors(&r).expected()), (106, 10_494));
    }

    /// What a view keeps of the errors' marks is read again when a reader expects some of them, and
    /// when no longer, though the items are those they were.
    #[test]
    fn an_errors_mark_goes_as_a_reader_expects_it_and_comes_back() {
        let polled = |k| (k % 5 == 0).then_some((true, true, if k % 45 == 0 { 0x4 } else { 0xC }));
        let rec = opened(written(&[refused(600, polled)]), None);
        let often = Common::Words(decoded(&rec, WIRE)[0].4.clone());
        let mut r = bound_to(&rec, WIRE, &pieces_of(u64::MAX));
        r.list_span(0, 0..rec.length()).unwrap();
        while r.listed() != Some(Listing::Listed) {
            assert!(step(&mut r) || r.listed() == Some(Listing::Listed));
        }
        let mut wrongs = super::super::Wrongs::default();
        let mut marked = |r: &Running| {
            let wrong = wrongs.of(r, 0, r.listed_store(0).unwrap());
            wrong.items.len() + wrong.apart.len()
        };
        assert_eq!(marked(&r), 119);
        r.expect(often.clone(), true);
        assert_eq!(marked(&r), 13);
        r.expect(often, false);
        assert_eq!(marked(&r), 119);
    }

    /// Errors of a kind that say a few things have a group for each, and more than that one for all.
    #[test]
    fn errors_that_say_too_much_to_tell_apart_are_one_group() {
        let registers = |k: u32| (k % 4 != 0, k % 3 == 0, k % 4 * 4);
        let rec = opened(written(&[refused(40, |k| Some(registers(k)))]), None);
        let mut r = bound_to(&rec, WIRE, &pieces_of(60));
        look_for_errors(&mut r, false);
        found_all(&mut r, |_| ());
        let kind = errors(&r).rows(None).next().unwrap();
        let Hit::Item(0, &Match { id, .. }) = kind else {
            panic!("{kind:?}");
        };
        let all = Common::Kind(0, id.kind);
        assert_eq!(grouped(&r), [(all.clone(), 36, false)]);
        let mut whole = bound_to(&rec, WIRE, &pieces_of(u64::MAX));
        whole.list_span(0, 0..rec.length()).unwrap();
        while whole.listed() != Some(Listing::Listed) {
            assert!(step(&mut whole) || whole.listed() == Some(Listing::Listed));
        }
        let one = whole.listed_store(0).unwrap().items();
        let with = |r: &Running| r.expects_with(0, one, &one[&id]);
        assert_eq!(with(&r), Some((all.clone(), false)), "as its group goes");
        r.expect(all.clone(), true);
        assert_eq!(with(&r), Some((all.clone(), true)));
        assert_eq!(grouped(&r), [(all, 36, true)]);
        assert_eq!(errors(&r).count(), 0);
    }

    /// Settings of one analysis changed halfway, its errors go and are found again, and the other
    /// chain's stay and go on from where they were.
    #[test]
    fn a_chain_decoded_again_starts_over_alone() {
        let rec = opened(written(&[mixed(1_200, 41), mixed(1_000, 59)]), None);
        let every = decoded(&rec, &two());
        for fetches in [false, true] {
            let mut r = bound_to(&rec, &two(), &pieces_of(60));
            while step(&mut r) {}
            look_for_errors(&mut r, fetches);
            let of = |r: &Running, lane| said(r).iter().filter(|s| s.0 == lane).count();
            while of(&r, 0) < 9 || of(&r, 2) < 9 || deriving(&r, Errors).is_none() {
                fetched(&mut r);
                assert!(step(&mut r));
            }
            let at = |r: &Running, root| {
                let e = errors(r);
                e.chains
                    .iter()
                    .find(|c| c.pieces.root == root)
                    .unwrap()
                    .pieces
                    .at
            };
            let (theirs, others) = (of(&r, 2), at(&r, 2));
            r.rebind(0, &[("turnaround".to_owned(), Setting::Int(2))])
                .unwrap();
            assert_eq!((of(&r, 0), at(&r, 0)), (0, 0));
            assert_eq!((of(&r, 2), at(&r, 2)), (theirs, others));
            found_all(&mut r, |_| ());
            // The line reset the recording starts with puts the turnaround back to one cycle.
            assert_eq!(said(&r), every);
        }
    }

    /// An analysis added is looked through too: one with a wire of its own, and one stacked on a
    /// chain that has run.
    #[test]
    fn an_analysis_added_has_its_errors_found() {
        let rec = opened(written(&[mixed(1_200, 41), mixed(1_000, 59)]), None);
        let every = decoded(&rec, &two());
        let mut r = bound_to(&rec, WIRE, &pieces_of(60));
        r.find_errors();
        found_all(&mut r, |_| ());
        let mut recipe = Recipe::parse(WIRE).unwrap();
        let mut added = Recipe::parse(&two()).unwrap();
        added.analyses.remove(0);
        let registry = escapement_tickwave_decoders::recipe::registry();
        let mut refused = None;
        r.apply(Change::Add(added), &mut recipe, &mut refused, &registry);
        assert_eq!((refused, r.lanes.len()), (None, 3));
        assert!(!errors(&r).over());
        found_all(&mut r, |_| ());
        assert_eq!(said(&r), every);
    }

    /// Where a checkpoint of the decode record doesn't restore, the pass goes on without them. An
    /// error it hasn't come to waits for it: decoded from mid-stream, it might be none.
    #[test]
    fn a_broken_checkpoint_leaves_the_errors_to_the_pass() {
        let file = recorded(&written(&[mixed(3_000, 41)]), WIRE, 1 << 10);
        let rec = opened(file.clone(), None);
        let every = decoded(&rec, WIRE);
        let rec = opened(half_broken(file), None);
        let mut r = bound_to(&rec, WIRE, &pieces_of(60));
        r.find_errors();
        found_all(&mut r, |r| {
            let at = errors(r).chains[0].pieces.at;
            let passed = r.host.consumed(r.lanes[0].id);
            let ahead = !r.broken.is_empty() && deriving(r, Errors).is_some() && at > passed;
            assert!(!ahead, "a piece at {at}, the pass at {passed}");
        });
        assert!(!r.broken.is_empty(), "no checkpoint was broken");
        assert_eq!(said(&r), every);
    }

    /// A chain with a piece that fails to derive is given up, and says why: here a lane that reads
    /// no wire stands in for its root. The other's errors are found all the same.
    #[test]
    fn a_chain_that_fails_says_why_and_the_other_goes_on() {
        let rec = opened(written(&[mixed(1_200, 41), mixed(1_000, 59)]), None);
        let theirs = decoded(&rec, &two()).into_iter().filter(|e| e.0 == 2);
        let mut r = bound_to(&rec, &two(), &pieces_of(60));
        r.find_errors();
        let c = &mut r.searches[1].as_mut().unwrap().chains[0];
        (c.pieces.root, c.next) = (1, Some(rec.length()));
        while step(&mut r) {}
        assert!(errors(&r).over());
        assert_eq!(said(&r), theirs.collect::<Vec<_>>());
        let why = r.search_short(Errors).unwrap();
        assert!(why.contains("adi"), "{why}");
    }

    fn query(typed: &str) -> Query {
        Query::parse(typed).unwrap()
    }

    /// The find's rows, of items alone.
    fn matches(r: &Running) -> Vec<Match> {
        let rows = finding(r).rows(None);
        rows.map(|hit| match hit {
            Hit::Item(_, m) => m.clone(),
            Hit::Note(_) => unreachable!("it was given no notes"),
        })
        .collect()
    }

    /// Steps `r` until its find is over, `each` of its finds as it goes, and gives what it found.
    fn found(r: &mut Running, mut each: impl FnMut(&Running)) -> Vec<Match> {
        let mut idle = 0;
        while !finding(r).over() {
            let more = r.host.step().unwrap() | r.after_step();
            each(r);
            idle = if more { 0 } else { idle + 1 };
            assert!(idle < 3, "the find stopped short of its end");
        }
        matches(r)
    }

    /// The data that `swd` moves in transfer `k`, as a label writes it.
    fn data(k: u32) -> String {
        format!("0x{:08X}", k.wrapping_mul(2_654_435_761))
    }

    /// Where the checkpoint before a span doesn't restore, a find there waits for the pass to come
    /// to it: decoded from mid-stream, the first transfers might be none.
    #[test]
    fn a_find_after_a_broken_checkpoint_waits_for_the_pass() {
        let file = recorded(&swd(3_000), WIRE, 1 << 10);
        let find = |file: Vec<u8>| {
            let rec = opened(file, None);
            let mut r = bound(&rec, &DecodeOptions::default());
            let half = rec.length() / 2;
            r.find_matches(query("write"), Some(0), half..half + 20_000, vec![]);
            let all = found(&mut r, |r| {
                let passed = r.host.consumed(r.lanes[0].id);
                let deriving = deriving(r, Find).is_some();
                assert!(r.broken.is_empty() || !deriving || passed >= half);
            });
            (all, r.broken.is_empty())
        };
        let (whole, restored) = find(file.clone());
        assert!(restored && whole.len() > 50);
        assert_eq!(find(half_broken(file)), (whole, false));
    }

    /// Found over 2,000 transfers in pieces of 50 items at most, each match is there once, as one
    /// piece over the whole recording finds them: a value, and two transfers side by side wherever
    /// a piece ends between them. No chain holds more than a few hundred items.
    #[test]
    fn a_find_in_pieces_finds_what_one_over_the_whole_finds() {
        let rec = opened(swd(2_000), None);
        let all = 0..rec.length();
        let mut whole = bound(&rec, &DecodeOptions::default());
        let mut pieces = bound(&rec, &pieces_of(50));
        let run = |r: &mut Running, typed: &str| {
            r.find_matches(query(typed), Some(0), all.clone(), vec![]);
            found(r, |r| {
                if let Some(id) = deriving(r, Find) {
                    let held = r.host.window_run(id, r.lanes[0].id).unwrap().store();
                    assert!(r.list_at_most > 50 || held.items().len() < 400);
                }
            })
        };
        for k in [4, 1_999] {
            let one = run(&mut pieces, &data(k));
            assert_eq!(one, run(&mut whole, &data(k)), "transfer {k}");
            assert_eq!(one.len(), 1, "transfer {k}");
            assert!(one[0].says.contains(&data(k)), "{}", one[0].says);
        }
        // A read and the write after it, so some pairs have a piece's end between them.
        let pairs = run(&mut pieces, "read ok write ok");
        assert_eq!(pairs, run(&mut whole, "read ok write ok"));
        let read = |k: &u32| k.is_multiple_of(3);
        // The capture starts with a read and a write of the DP.
        assert_eq!(pairs.len(), 1 + (4..1_999).filter(read).count());
        let reads = run(&mut pieces, "read ap");
        assert_eq!(reads, run(&mut whole, "read ap"));
        assert_eq!(reads.len(), (4..2_000).filter(read).count());
    }

    /// A find whose host fetches the bytes waits for each piece's, and finds what one over the
    /// whole does. A chain decoded again has it wait from its start.
    #[test]
    fn a_find_waits_for_the_bytes_of_each_piece() {
        let rec = opened(swd(2_000), None);
        let all = 0..rec.length();
        let typed = "read ok write ok";
        let mut whole = bound(&rec, &DecodeOptions::default());
        whole.find_matches(query(typed), Some(0), all.clone(), vec![]);
        let expected = found(&mut whole, |_| ());
        let mut r = bound(&rec, &pieces_of(50));
        while r.host.step().unwrap() | r.after_step() {}
        r.fetches = true;
        r.find_matches(query(typed), Some(0), all.clone(), vec![]);
        let at = |r: &Running| finding(r).chains[0].pieces.at;
        let mut pieces = 0;
        while !finding(&r).over() {
            assert!(waits(&r, Find));
            let from = at(&r);
            let plan = r.plan_search(1 << 20, |_, _| false).unwrap().unwrap();
            let (root, to) = (plan.root, plan.to);
            assert!(from < to && !plan.ranges.is_empty());
            while r.host.step().unwrap() | r.after_step() {}
            assert_eq!(at(&r), from, "read before it's fetched");
            r.search_on(plan.search, root, to);
            assert_eq!(r.plan_search(1 << 20, |_, _| false).unwrap(), None);
            while r.host.step().unwrap() | r.after_step() {}
            assert!((from + 1..=to).contains(&at(&r)));
            pieces += 1;
        }
        assert!(pieces > 4, "{pieces} pieces");
        assert_eq!(matches(&r), expected);
        let before = finding(&r).number;
        r.rebind(0, &[("turnaround".to_owned(), Setting::Int(2))])
            .unwrap();
        while r.host.step().unwrap() | r.after_step() {}
        // What was fetched for it as it was is for nothing now.
        r.search_on(before, 0, all.end);
        assert!(waits(&r, Find) && finding(&r).through() == all.start);
    }

    /// Asked for before the pass has counted a piece, a find waits for no bytes: it reads behind
    /// the pass what that has read.
    #[test]
    fn a_find_right_behind_the_pass_waits_for_no_bytes() {
        let rec = opened(swd(2_000), None);
        let mut r = bound(&rec, &pieces_of(50));
        r.fetches = true;
        r.find_matches(query("read"), Some(0), 0..rec.length(), vec![]);
        let plan = r.plan_search(4 << 10, |_, _| false).unwrap().unwrap();
        assert!(plan.root == 0 && plan.to == rec.length() && plan.ranges.is_empty());
        r.search_on(plan.search, 0, rec.length());
        assert_eq!(found(&mut r, |r| assert!(!r.search_waits())).len(), 666);
    }

    /// A session and its groups run on over many pieces' ends. Each is taken once, with the figures
    /// of the whole, though the find was asked for before the pass was over; and the transfers of
    /// the decoder under them, in the same chain, are none of its find's.
    #[test]
    fn a_find_takes_an_item_that_runs_over_a_pieces_end_once() {
        let rec = opened(swd(200), None);
        let stack = format!(
            "{WIRE}\n[[decode]]\nid = \"sessions\"\ndecoder = \"swd-sessions\"\nversion = 1\n\
             inputs = {{ transfers = {{ analysis = \"wire\" }} }}\n"
        );
        let mut whole = bound_to(&rec, &stack, &DecodeOptions::default());
        let mut pieces = bound_to(&rec, &stack, &pieces_of(20));
        let run = |r: &mut Running, typed: &str| {
            r.find_matches(query(typed), Some(1), 0..rec.length(), vec![]);
            found(r, |_| ())
        };
        // The session, its group of reads, and the transfers under it.
        for (typed, n) in [("200 transfers", 1), ("66 reads", 1), ("0x0C:", 196)] {
            let all = run(&mut whole, typed);
            assert_eq!(all.len(), n, "{typed}");
            assert_eq!(run(&mut pieces, typed), all, "{typed}");
        }
    }

    /// Over a span, only what lies in it or reaches into it from before.
    #[test]
    fn a_find_over_a_span_keeps_to_it() {
        let rec = opened(swd(400), None);
        let mut r = bound(&rec, &pieces_of(50));
        // From inside transfer 10 to inside transfer 20.
        let span = 280 + 192 * 10 + 100..280 + 192 * 20 + 100;
        let mut run = |typed: &str| {
            r.find_matches(query(typed), Some(0), span.clone(), vec![]);
            found(&mut r, |_| ()).len()
        };
        for (k, n) in [(9, 0), (10, 1), (20, 1), (21, 0)] {
            assert_eq!(run(&data(k)), n, "transfer {k}");
        }
    }

    /// The host reads on for its newest chain first, so a find begins none while a window that a view
    /// shows is being derived.
    #[test]
    fn a_find_waits_for_the_window_a_view_shows() {
        let rec = opened(swd(2_000), None);
        let mut r = bound(&rec, &pieces_of(50));
        while r.host.step().unwrap() | r.after_step() {}
        let asked = Asked {
            window: 100_000..300_000,
            width: 1e6,
            per_second: 40e6,
        };
        r.ask(&asked).unwrap();
        r.find_matches(query("0x0"), Some(0), 0..rec.length(), vec![]);
        let mut steps = 0;
        while r.chains[0].pending.is_some() {
            assert!(
                deriving(&r, Find).is_none(),
                "a piece begun at step {steps}"
            );
            r.host.step().unwrap();
            r.after_step();
            steps += 1;
        }
        assert!(steps > 1, "the window was derived at once");
        found(&mut r, |_| ());
    }

    /// The line over the rows: how far it is while it runs, and then where it looked. Rows of a
    /// kind the List hides are left out, and the line says how many were.
    #[test]
    fn a_find_says_how_far_it_is_and_where_it_looked() {
        let rec = opened(swd(400), None);
        let mut r = bound(&rec, &pieces_of(50));
        let mut said = |typed: &str, span: Range<i64>| {
            r.find_matches(query(typed), Some(0), span, vec![]);
            let mut says = vec![];
            found(&mut r, |r| {
                says.push(r.find_line(finding(r).count()).unwrap());
            });
            says.dedup();
            says
        };
        let all = 0..rec.length();
        let says = said("read", all.clone());
        assert!(says.len() > 4, "{says:?}");
        assert_eq!(says[0], "None found, 0 %");
        assert!(
            says[2].ends_with(" %") && !says[2].starts_with("None"),
            "{says:?}"
        );
        assert_eq!(says.last().unwrap(), "133 found in the whole capture");
        assert_eq!(
            said("gone", 0..9_000).last().unwrap(),
            "None found in the span"
        );
        assert_eq!(r.search_short(Find).as_deref(), Some(FIND_HOW.english()));
        r.find_matches(query("read"), Some(0), all, vec![]);
        found(&mut r, |r| {
            let none = finding(r).count() == 0;
            assert!(!none || r.search_short(Find).is_none(), "still looking");
        });
        assert_eq!(r.search_short(Find), None);
        let line = |rows| r.find_line(rows).unwrap();
        assert_eq!(line(0), "133 found, all hidden");
        assert_eq!(line(100), "133 found, 33 hidden");
    }

    /// A find that holds as many matches as it may stops there and says up to where it looked.
    #[test]
    fn a_full_find_says_up_to_where_it_looked() {
        let rec = opened(swd(6_000), None);
        let mut r = bound(&rec, &DecodeOptions::default());
        r.find_matches(query("ok"), Some(0), 0..rec.length(), vec![]);
        let all = found(&mut r, |_| ());
        assert_eq!(all.len(), FOUND_AT_MOST);
        let f = finding(&r);
        let last = r.lanes[0].map.axis_saturating(all.last().unwrap().start);
        assert!(last < rec.length() && f.through() == last);
        let last = format_interval(last, rec.timebase(), r.lanes[0].map.m());
        let line = format!("The first 10,000, up to {last}");
        assert_eq!(r.find_line(all.len()).unwrap(), line);
        assert_eq!(r.find_line(0).unwrap(), line + ", all hidden");
    }

    /// A chain decoded again starts its find over, and finds what the new decode says.
    #[test]
    fn a_find_starts_over_with_its_chain() {
        let rec = opened(swd(400), None);
        let mut r = bound(&rec, &pieces_of(50));
        r.find_matches(query(&data(300)), Some(0), 0..rec.length(), vec![]);
        let first = found(&mut r, |_| ());
        assert_eq!(first.len(), 1);
        let turnaround = [("turnaround".to_owned(), Setting::Int(2))];
        r.rebind(0, &turnaround).unwrap();
        assert!(!finding(&r).over());
        assert!(finding(&r).count() == 0);
        // The line reset the recording starts with puts it back to one cycle.
        assert_eq!(found(&mut r, |_| ()), first);
    }

    /// A row of a find over everything: where it starts on the axis, and its lane, its item and
    /// what it says, or its note.
    type Found = (i64, Result<(usize, Id, String), usize>);

    fn found_rows(r: &Running, s: &Search) -> Vec<Found> {
        let row = |hit| match hit {
            Hit::Item(k, m) => {
                let start = r.lanes[k].map.axis_saturating(m.start);
                (start, Ok((k, m.id, m.says.clone())))
            }
            Hit::Note(n) => (s.notes[n], Err(n)),
        };
        s.rows(None).map(row).collect()
    }

    /// What `typed` matches of every item of `rec`, each chain decoded whole at once, with `notes`
    /// among it.
    fn everything(rec: &Arc<Recording>, recipe: &str, typed: &str, notes: &[i64]) -> Vec<Found> {
        let mut r = bound_to(rec, recipe, &pieces_of(u64::MAX));
        let mut out: Vec<Found> = (0..notes.len()).map(|n| (notes[n], Err(n))).collect();
        for root in 0..r.lanes.len() {
            if r.lanes[root].reads.is_some() {
                continue;
            }
            r.list_span(root, 0..rec.length()).unwrap();
            // On to the end of the pass, which gives a session its figures.
            while step(&mut r) || r.listed() != Some(Listing::Listed) {}
            for (k, lane) in r.lanes.iter().enumerate().filter(|(_, l)| l.root == root) {
                let items = r.listed_store(k).unwrap().items();
                let mut by: Vec<&Item> = items.values().collect();
                by.sort_by_key(|i| (i.start, i.id));
                let mut finder = Finder::new(Question::Words(query(typed)));
                for i in by {
                    finder.take(&lane.schema, &lane.labels, items, i);
                }
                let of = |m: &Match| {
                    (
                        lane.map.axis_saturating(m.start),
                        Ok((k, m.id, m.says.clone())),
                    )
                };
                out.extend(finder.found().iter().map(of));
            }
        }
        // Items before notes, by lane, and those of a lane in the order they were completed.
        out.sort_by_key(|(at, of)| {
            (
                *at,
                of.as_ref().map_or_else(|&n| (true, n), |o| (false, o.0)),
            )
        });
        out.truncate(FOUND_AT_MOST);
        out
    }

    /// Steps `r` until its find is over, asked between a step and its end each time. Its rows only
    /// ever come in below those there, up to where it has looked, and its groups count them.
    fn looked_through(r: &mut Running) -> Vec<Found> {
        let (mut idle, mut rows, mut stretch) = (0, vec![], None);
        while !finding(r).over() {
            let more = r.host.step().unwrap();
            fetched(r);
            let more = r.after_step() | more;
            idle = if more { 0 } else { idle + 1 };
            assert!(idle < 3, "the find stopped short of the end");
            let s = finding(r);
            assert!(stretch.is_none() || s.stretch() == stretch, "it moved");
            stretch = s.stretch();
            if s.count() == rows.len() {
                continue;
            }
            let now = found_rows(r, s);
            // What one says may grow by the parts beside it.
            let of = |(at, row): &Found| (*at, row.as_ref().map(|i| (i.0, i.1)).map_err(|&n| n));
            let above = rows.iter().map(of).eq(now.iter().take(rows.len()).map(of));
            assert!(above, "a row came in above another");
            assert!(s.over() || now.iter().all(|(at, _)| *at < s.through()));
            grouped_as_its_rows_are(s);
            rows = now;
        }
        found_rows(r, finding(r))
    }

    /// Holds `rows` to `every`, and says only the first that differs.
    fn the_same(rows: &[Found], every: &[Found], what: &str) {
        let n = (rows.iter().zip(every)).take_while(|(a, b)| a == b).count();
        assert_eq!(rows.get(n), every.get(n), "{what}: row {n}");
    }

    /// The groups of `s` hold each of its rows once, the largest first, and of two as large the one
    /// that begins first.
    fn grouped_as_its_rows_are(s: &Search) {
        let mut last = (usize::MAX, 0);
        for g in s.groups() {
            assert_eq!(s.rows(Some(&g.of)).count(), g.count, "{:?}", g.of);
            let first = s.rows(None).position(|hit| g.of.holds(&hit)).unwrap();
            assert!(
                (last.0, first) > (g.count, last.1) && last.0 >= g.count,
                "{:?}",
                g.of
            );
            last = (g.count, first);
        }
        let held: usize = s.groups().iter().map(|g| g.count).sum();
        assert_eq!(held, s.count());
    }

    /// A find over every analysis gives what a decode of everything at once holds, notes among it,
    /// in order of time: with the counts of a decode record or behind the passes, its bytes here or
    /// fetched, in small pieces or as long as may be.
    fn finds_everything(file: &[u8], recipe: &str, typed: &str) -> Vec<Found> {
        let mut every = vec![];
        for file in [file.to_vec(), recorded(file, recipe, 1 << 8)] {
            let rec = opened(file, None);
            let notes = vec![rec.length() / 2, 0, rec.length() / 3, rec.length() / 2];
            every = everything(&rec, recipe, typed, &notes);
            for (most, fetches) in [(60, false), (60, true), (150_000, false), (150_000, true)] {
                let mut r = bound_to(&rec, recipe, &pieces_of(most));
                r.fetches = fetches;
                r.find_matches(query(typed), None, 0..rec.length(), notes.clone());
                let found = looked_through(&mut r);
                let how = format!("{typed}: {most} at most, fetched: {fetches}");
                the_same(&found, &every, &how);
                let s = finding(&r);
                assert!(s.through() == rec.length() && !s.full());
                assert!(deriving(&r, Find).is_none(), "a chain left");
            }
        }
        every
    }

    #[test]
    fn a_find_over_everything_finds_what_a_decode_of_it_all_holds() {
        let file = written(&[mixed(500, 41), mixed(400, 59)]);
        let every = finds_everything(&file, &two(), "read ap");
        let of = |lane| (every.iter()).filter(move |(_, f)| f.as_ref().is_ok_and(|f| f.0 == lane));
        assert!(
            (0..3).all(|lane| of(lane).count() > 100),
            "of every analysis"
        );
        assert_eq!(every.iter().filter(|(_, f)| f.is_err()).count(), 4);
        // Two items one after the other, some with a piece's end between them.
        assert!(finds_everything(&file, &two(), "read ok write ok").len() > 100);
    }

    /// Each fixture with a figure of the whole pass, a stacked analysis or two chains.
    #[test]
    fn a_find_over_everything_finds_each_decoders_items() {
        for (name, recipe, typed) in [
            ("can", CAN, "0x"),
            ("smbus", SMBUS, "read"),
            ("uart", UARTS, "0x"),
            ("uart", UARTS, "baud"),
        ] {
            let every = finds_everything(&sample(name), recipe, typed);
            assert!(every.len() > 4, "{name}: {typed}");
        }
    }

    /// One that finds more than it holds holds the first of all the analyses together, not of the
    /// one it read first, and reads no further than those.
    #[test]
    fn a_full_find_holds_the_first_of_everything() {
        let file = written(&[mixed(9_000, 41), mixed(9_000, 59)]);
        let rec = opened(recorded(&file, &two(), 1 << 12), None);
        let every = everything(&rec, &two(), "ap", &[]);
        assert_eq!(every.len(), FOUND_AT_MOST);
        let mut r = bound_to(&rec, &two(), &pieces_of(1_000));
        r.find_matches(query("ap"), None, 0..rec.length(), vec![]);
        the_same(&looked_through(&mut r), &every, "the first");
        let s = finding(&r);
        assert!(s.full() && s.through() == every[FOUND_AT_MOST - 1].0);
        let at = |c: &Chain| c.pieces.at < rec.length() * 3 / 4;
        assert!(s.chains.iter().all(at), "it read on");
    }

    /// Where one chain is decoded again, a find over everything looks through that one alone.
    #[test]
    fn a_find_over_everything_keeps_what_the_other_chains_hold() {
        let rec = opened(written(&[mixed(600, 41), mixed(600, 59)]), None);
        let mut r = bound_to(&rec, &two(), &pieces_of(60));
        r.find_matches(query("fault"), None, 0..rec.length(), vec![]);
        let every = looked_through(&mut r);
        r.rebind(2, &[("turnaround".to_owned(), Setting::Int(2))])
            .unwrap();
        let s = finding(&r);
        assert!(!s.over() && s.count() == 0, "rows above those to come");
        let at = |root| {
            s.chains
                .iter()
                .find(|c| c.pieces.root == root)
                .unwrap()
                .pieces
                .at
        };
        assert_eq!((at(0), at(2)), (rec.length(), 0));
        // The line reset the recording starts with puts it back to one cycle.
        assert_eq!(looked_through(&mut r), every);
    }

    /// Errors by their words, whichever analysis they are of: the most of them first, though
    /// another began before.
    #[test]
    fn errors_group_by_their_words() {
        let ack = |k| match k {
            4 => Ack::Invalid,
            20 | 30 => Ack::Fault,
            _ => Ack::Ok,
        };
        let rec = opened(written(&[answered(60, ack), mixed(600, 59)]), None);
        let mut r = bound_to(&rec, &two(), &pieces_of(60));
        r.find_errors();
        found_all(&mut r, |r| grouped_as_its_rows_are(errors(r)));
        let s = errors(&r);
        let says = |g: &Group| match &g.of {
            Common::Words(w) => (w.clone(), g.count),
            of => panic!("{of:?}"),
        };
        let groups: Vec<_> = s.groups().iter().map(says).collect();
        // 2 on the one wire, and on the other each 59th of 600 from the 5th on.
        let fault = ("FAULT to a read AP 0x0C".to_owned(), 2 + 11);
        let invalid = ("Invalid acknowledge 011 to a read AP 0x0C".to_owned(), 1);
        assert_eq!(groups, [fault, invalid]);
        let of = |hit| match hit {
            Hit::Item(k, _) => k,
            Hit::Note(n) => panic!("note {n}"),
        };
        let lanes: BTreeSet<usize> = s.rows(Some(&s.groups()[0].of)).map(of).collect();
        assert_eq!(lanes, BTreeSet::from([0, 2]), "the same words of both");
    }

    /// The stretch its rows' traces share is settled by the first of them, and stays though those
    /// to come are longer: a WAIT is a quarter of a transfer.
    #[test]
    fn a_finds_first_rows_settle_the_stretch() {
        let bits = answered(1_000, |k| if k < 14 { Ack::Wait } else { Ack::Ok });
        let rec = opened(written(&[bits]), None);
        let mut r = bound(&rec, &pieces_of(20));
        let axis = 280 + 192 * 4..rec.length();
        r.find_matches(query("ap"), Some(0), axis.clone(), vec![]);
        while finding(&r).count() == 0 {
            step(&mut r);
        }
        let (first, settled) = (finding(&r).count(), finding(&r).stretch());
        looked_through(&mut r);
        let long = |m: &Match| Some(m.end? - m.start);
        let lengths: Vec<_> = matches(&r).iter().map(long).collect();
        let of = |rows: usize| {
            let lengths = lengths[..rows].iter().copied();
            Some(Stretch::of(lengths, axis.end - axis.start))
        };
        assert_eq!((settled, finding(&r).stretch()), (of(first), of(first)));
        assert_ne!(of(first), of(100), "{first} rows");
    }
}
