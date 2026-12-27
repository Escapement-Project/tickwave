//! Every error of a capture, found in the background for a view to count, mark and list: the items
//! of its analyses' error kinds (`KindDecl::error`). Most captures hold few, among tens of millions
//! of items, so it decodes only where there may be one. The counts, a decode record's or else the
//! pass's, say where a row that has an error kind holds any item: a place. From one place to the
//! next, it derives the chain around them alone, in pieces as a persistence view's walk does
//! (`walk::Pieces`), and a capture whose error rows are empty derives nothing. Start reading at
//! `Running::errors_step`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::walk::Pieces;
use super::{Lane, Listing, Running};
use crate::find::{FOUND_AT_MOST, Match};
use crate::text;
use escapement_tickwave_decode::{Id, Item, KindId};

/// An error of a capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureError {
    /// The lane of the analysis whose item it is.
    pub lane: usize,
    /// The item, as a find gives one: its end None where it runs on past the piece it was found in.
    pub item: Match,
}

/// The errors of a capture, being found or all found.
pub struct Errors {
    found: Vec<CaptureError>,
    /// Each wire analysis's chain that has an error kind.
    chains: Vec<Chain>,
    /// The recording's end on the axis.
    end: i64,
    /// Whether its host fetches the recording's bytes ahead.
    fetches: bool,
    /// Where the last of `FOUND_AT_MOST` errors starts, once it holds as many: any past it are
    /// let go.
    filled: Option<i64>,
}

/// What the next piece of a capture's errors reads (`Running::plan_errors`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorsPlan {
    /// The lane of the wire analysis whose chain it derives.
    pub root: usize,
    /// Where the piece ends on the axis.
    pub to: i64,
    /// The bytes, each an offset and a length.
    pub ranges: Vec<(u64, u32)>,
}

struct Chain {
    /// `at` is where the next place begins, once the counts give one.
    pieces: Pieces,
    /// Where the places to derive together, from `at` on, end; None until the counts give one.
    next: Option<i64>,
    /// Where its pieces stop until its host has fetched what the next one reads; None where the
    /// host fetches nothing ahead.
    fetched: Option<i64>,
    failed: Option<String>,
}

impl Chain {
    fn new(root: usize, fetches: bool) -> Self {
        Self {
            pieces: Pieces::new(root, 0),
            next: None,
            fetched: fetches.then_some(0),
            failed: None,
        }
    }

    /// Whether it has nothing left to look through up to `until`.
    fn done(&self, until: i64) -> bool {
        self.failed.is_some() || self.pieces.at >= until
    }

    fn waits(&self) -> bool {
        let at = self.pieces.at;
        self.pieces.deriving.is_none()
            && self.next.is_some_and(|next| at < next)
            && self.fetched.is_some_and(|to| at >= to)
    }
}

impl Errors {
    /// What it has found, in order of time: `FOUND_AT_MOST` at most, the first ones.
    pub fn found(&self) -> &[CaptureError] {
        &self.found
    }

    /// Whether it holds as many as it may, `through` how far.
    pub fn full(&self) -> bool {
        self.filled.is_some()
    }

    /// Every error starting before this on the axis is found, but for those past where a decoder
    /// stopped (`Running::errors_short`).
    pub fn through(&self) -> i64 {
        let chains = self.chains.iter().map(|c| c.pieces.at);
        chains.min().unwrap_or(self.end).min(self.until())
    }

    pub fn over(&self) -> bool {
        self.chains.iter().all(|c| c.done(self.until()))
    }

    /// Where on the axis it stops looking.
    fn until(&self) -> i64 {
        self.filled.unwrap_or(self.end)
    }

    /// Puts what is found in order, and lets go of what is past the most it holds.
    fn settle(&mut self, lanes: &[Lane]) {
        let start = |e: &CaptureError| lanes[e.lane].map.axis_saturating(e.item.start);
        self.found.sort_by_key(|e| (start(e), e.lane, e.item.id));
        self.found.truncate(FOUND_AT_MOST);
        self.filled = self.found.get(FOUND_AT_MOST - 1).map(start);
    }

    /// Forgets what is of lanes whose wire analysis is `root`, and looks through its chain from
    /// the start where it `has` an error kind. The other chains keep what they found, but look
    /// again from where the list was full: it has room now for what they let go past there.
    fn restart(&mut self, lanes: &[Lane], root: usize, has: bool) {
        let start = |e: &CaptureError| lanes[e.lane].map.axis_saturating(e.item.start);
        let until = self.until();
        self.found
            .retain(|e| lanes[e.lane].root != root && start(e) < until);
        self.filled = None;
        self.chains.retain(|c| c.pieces.root != root);
        for c in self.chains.iter_mut().filter(|c| c.pieces.at > until) {
            c.pieces.at = until;
            c.next = None;
            c.fetched = c.fetched.map(|_| until);
        }
        if has {
            self.chains.push(Chain::new(root, self.fetches));
        }
    }
}

/// Whether items of `lane`'s kind `kind` are errors.
fn is_error(lane: &Lane, kind: KindId) -> bool {
    lane.schema.kind(kind).is_some_and(|k| k.error)
}

fn has_errors(lane: &Lane) -> bool {
    lane.schema.kinds.iter().any(|k| k.error)
}

/// The errors among `items`, lane `k`'s, that start in `piece` on the axis: the first
/// `FOUND_AT_MOST`.
fn errors_in(
    k: usize,
    lane: &Lane,
    items: &BTreeMap<Id, Item>,
    piece: &Range<i64>,
) -> Vec<CaptureError> {
    let here =
        |i: &&Item| is_error(lane, i.id.kind) && piece.contains(&lane.map.axis_saturating(i.start));
    let mut here: Vec<&Item> = items.values().filter(here).collect();
    here.sort_unstable_by_key(|i| (i.start, i.id));
    here.truncate(FOUND_AT_MOST);
    (here.into_iter())
        .map(|i| CaptureError {
            lane: k,
            item: Match::of(i, text::heading(&lane.schema, &lane.labels, items, i)),
        })
        .collect()
}

impl Running {
    /// Finds every item of an error kind in the recording, of every analysis bound, over again
    /// where it has already. Its host steps the decode and reads `errors`. A window, the List, a
    /// find and a walk go first. A chain decoded again is looked through again, and an analysis
    /// added is too. A tally kept to a span (`DecodeOptions::tally_within`) counts no error
    /// outside it, so none is found there without a decode record.
    pub fn find_errors(&mut self) {
        self.look_for_errors(false);
    }

    /// `find_errors` for a host that fetches the recording's bytes: a piece is read once the host
    /// has fetched its bytes (`plan_errors`) and says so (`errors_on`). Where the counts hold no
    /// error, it reads none.
    pub fn find_errors_fetched(&mut self) {
        self.look_for_errors(true);
    }

    fn look_for_errors(&mut self, fetches: bool) {
        self.drop_errors();
        let chains = (0..self.lanes.len())
            .filter(|&k| self.lanes[k].reads.is_none() && self.chain_has_errors(k))
            .map(|root| Chain::new(root, fetches))
            .collect();
        self.errors = Some(Errors {
            found: vec![],
            chains,
            end: self.recording.length(),
            fetches,
            filled: None,
        });
        self.errors_asked();
    }

    /// The errors found so far; None where none were asked for.
    pub fn errors(&self) -> Option<&Errors> {
        self.errors.as_ref()
    }

    /// Lets the errors go, and looks for no more.
    pub fn drop_errors(&mut self) {
        let Some(e) = self.errors.take() else {
            return;
        };
        for (id, _) in e.chains.iter().filter_map(|c| c.pieces.deriving) {
            self.host.retire(id);
        }
    }

    /// Why some errors may be missing, though `Errors::over`: where a decoder they come from
    /// stopped, or why a piece failed to derive.
    pub fn errors_short(&self) -> Option<String> {
        let mut why = vec![];
        for c in &self.errors.as_ref()?.chains {
            // Each stop is said of the decoder that broke the rule, once for all those it stopped.
            let stopped: BTreeSet<_> = (self.lanes.iter())
                .filter(|l| l.root == c.pieces.root && has_errors(l))
                .filter_map(|l| self.host.stopped_by(l.id))
                .collect();
            let lanes = self.lanes.iter().enumerate();
            for (k, lane) in lanes.filter(|(_, l)| stopped.contains(&l.id)) {
                if let Some(stop) = self.host.stopped(lane.id)
                    && lane.map.axis_saturating(stop.at) < c.pieces.at
                {
                    why.push(self.stop_says(k, stop));
                }
            }
            why.extend(c.failed.clone());
        }
        (!why.is_empty()).then(|| why.join("; "))
    }

    /// Whether the errors read no further until their host has fetched what the next piece reads
    /// (`plan_errors`). Not while something else goes first, whose bytes come first too.
    pub fn errors_wait(&self) -> bool {
        self.errors_waiting().is_some()
    }

    /// The chain whose bytes to fetch next: of those that wait, the one that has come least far.
    fn errors_waiting(&self) -> Option<(&Chain, i64)> {
        let e = self.errors.as_ref()?;
        if self.goes_before_errors() {
            return None;
        }
        (e.chains.iter().filter(|c| c.waits() && !c.done(e.until())))
            .min_by_key(|c| c.pieces.at)
            .and_then(|c| Some((c, c.next?)))
    }

    /// The bytes the errors' next piece reads, as `plan` gives a window's; None where no piece
    /// waits. It reads at most `bytes` that aren't `held`, or the least a piece can where that is
    /// more.
    pub fn plan_errors(
        &self,
        bytes: u64,
        held: impl Fn(u64, u32) -> bool,
    ) -> Result<Option<ErrorsPlan>, String> {
        let Some((c, next)) = self.errors_waiting() else {
            return Ok(None);
        };
        let root = c.pieces.root;
        let (to, ranges) = self.plan_piece(root, c.pieces.at..next, bytes, held)?;
        Ok(Some(ErrorsPlan { root, to, ranges }))
    }

    /// The host has fetched what the errors read of wire analysis lane `root`'s chain up to `to`
    /// on the axis (`plan_errors`).
    pub fn errors_on(&mut self, root: usize, to: i64) {
        let chains = self.errors.iter_mut().flat_map(|e| &mut e.chains);
        for c in chains.filter(|c| c.pieces.root == root) {
            c.fetched = Some(to);
        }
        self.errors_asked();
    }

    /// `errors_step` at a host's word, which may come between a step and `after_step`: what that
    /// step closed is counted first, as the pass has moved past it.
    fn errors_asked(&mut self) {
        self.tally_lanes();
        self.errors_step();
    }

    fn chain_has_errors(&self, root: usize) -> bool {
        (self.lanes.iter()).any(|l| l.root == root && has_errors(l))
    }

    /// Looks again through wire analysis lane `root`'s chain, which the host decodes again or
    /// which has gained an analysis.
    pub(super) fn errors_restarted(&mut self, root: usize) {
        let has = self.chain_has_errors(root);
        let Some(e) = &mut self.errors else {
            return;
        };
        for c in e.chains.iter().filter(|c| c.pieces.root == root) {
            if let Some((id, _)) = c.pieces.deriving {
                self.host.retire(id);
            }
        }
        e.restart(&self.lanes, root, has);
    }

    /// After a step: takes in the piece that is derived, moves each chain on to where its counts
    /// next hold an error, and derives the next piece where nothing goes before it: one at a time,
    /// of the chain that has come least far.
    pub(super) fn errors_step(&mut self) {
        let Some(mut e) = self.errors.take_if(|e| !e.over()) else {
            return;
        };
        let before = e.found.len();
        for c in &mut e.chains {
            self.piece_taken(&mut c.pieces, |k, lane, items, piece| {
                e.found.extend(errors_in(k, lane, items, piece));
            });
        }
        if e.found.len() > before {
            e.settle(&self.lanes);
        }
        for c in &mut e.chains {
            self.next_errors(c, e.end);
        }
        let deriving = |c: &Chain| c.pieces.deriving.is_some();
        if !e.chains.iter().any(deriving) && !self.goes_before_errors() {
            let until = e.until();
            e.chains.sort_by_key(|c| c.pieces.at);
            for c in e.chains.iter_mut().filter(|c| !c.done(until)) {
                let next = c.next.unwrap_or(c.pieces.at);
                let to = c.fetched.map_or(next, |fetched| fetched.min(next));
                c.failed = self.piece_next(&mut c.pieces, to).err();
                if deriving(c) {
                    break;
                }
            }
        }
        self.errors = Some(e);
    }

    /// Whether something a reader asked for is still reading: a window or the List's span, a find,
    /// or a persistence view's walk. The List's span goes first even while it only waits for the
    /// pass, which a piece would hold up.
    fn goes_before_errors(&self) -> bool {
        self.derives_shown()
            || self.listed() == Some(Listing::Waiting)
            || self.finding.as_ref().is_some_and(|f| !f.over())
            || self.walk.as_ref().is_some_and(|w| !w.over())
    }

    /// Moves chain `c` on to the next place its counts give, or as far as they reach where they
    /// give none, `end` at most; and says where the places to derive with it end. Two are derived
    /// together unless a whole stretch between checkpoints lies between them: a derive of its own
    /// would save the second less than that, and costs a fetch.
    fn next_errors(&self, c: &mut Chain, end: i64) {
        let (root, at) = (c.pieces.root, c.pieces.at);
        if c.pieces.deriving.is_some() || c.next.is_some_and(|next| at < next) || at >= end {
            return;
        }
        c.next = None;
        let map = &self.lanes[root].map;
        let counted = self.errors_counted(root).min(end);
        let place = |from: i64| self.errors_place(root, from).filter(|p| p.start < counted);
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

    /// The first place from `from` on in wire analysis lane `root`'s chain: a bucket of the counts
    /// of a row that has an error kind, where that holds an item; or where an error starts that the
    /// pass holds open, which it counts only as it closes.
    fn errors_place(&self, root: usize, from: i64) -> Option<Range<i64>> {
        let lanes = self.lanes.iter().filter(|l| l.root == root);
        let places = lanes.flat_map(|l| {
            let counts = l.counting(true);
            let has = |row: usize| l.schema.kinds.iter().any(|k| k.error && k.row == row);
            let counted = (counts.rows().iter().enumerate())
                .filter(move |&(_, &row)| has(row))
                .filter_map(move |(r, _)| counts.row_nearest(r, from, true));
            let open = (self.host.store(l.id).items().values())
                .filter(|i| i.end.is_none() && is_error(l, i.id.kind))
                .map(|i| l.map.axis_saturating(i.start))
                .filter(move |&t| t >= from);
            counted.chain(open.map(|t| t..t.saturating_add(1)))
        });
        (places.map(|p| p.start.max(from)..p.end)).min_by_key(|p| p.start)
    }

    /// How far on the axis wire analysis lane `root`'s chain has counted its errors, or holds them
    /// open: every one that starts before this.
    fn errors_counted(&self, root: usize) -> i64 {
        let lanes = (self.lanes.iter()).filter(|l| l.root == root && has_errors(l));
        let counted = lanes.map(|l| match l.overview.is_some() || self.host.over(l.id) {
            true => i64::MAX,
            false => l.map.axis_saturating(self.host.start_frontier(l.id)),
        });
        counted.min().unwrap_or(i64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::walk::tests::{
        WIRE, bound_to, connected, half_broken, opened, recorded, request, transfer, written,
    };
    use super::super::{Asked, Change, DecodeOptions, SpanFor};
    use super::*;
    use crate::Labels;
    use crate::find::Query;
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

    fn step(r: &mut Running) -> bool {
        r.host.step().unwrap() | r.after_step()
    }

    /// The window chain deriving a piece of the errors.
    fn deriving(r: &Running) -> Option<WindowId> {
        let e = r.errors.as_ref()?;
        (e.chains.iter()).find_map(|c| c.pieces.deriving.map(|(id, _)| id))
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
        while !r.errors().unwrap().over() {
            if r.errors_wait() {
                let plan = r.plan_errors(1 << 20, |_, _| false).unwrap().unwrap();
                r.errors_on(plan.root, plan.to);
            }
            if let Some(id) = deriving(r)
                && chain.is_none_or(|(was, ..)| was != id)
            {
                opened += chain.map_or(0, |(_, from, to)| to - from);
                chain = Some((id, opens(r, id), opens(r, id)));
            }
            let more = r.host.step().unwrap();
            if let Some((id, _, to)) = &mut chain
                && deriving(r) == Some(*id)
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
        (r.errors().unwrap().found().iter())
            .map(|e| {
                let i = &e.item;
                (e.lane, i.id, i.start, i.end, i.says.clone())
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
            r.list_span(SpanFor::List, root, 0..rec.length()).unwrap();
            while r.listed() != Some(Listing::Listed) {
                assert!(step(&mut r) || r.listed() == Some(Listing::Listed));
            }
            for (k, lane) in r.lanes.iter().enumerate().filter(|(_, l)| l.root == root) {
                let items = r.listed_store(k).unwrap().items();
                for i in items.values().filter(|i| is_error(lane, i.id.kind)) {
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
            match fetches {
                true => r.find_errors_fetched(),
                false => r.find_errors(),
            }
            let mut through = 0;
            found_all(&mut r, |r| {
                let e = r.errors().unwrap();
                assert!(e.through() >= through, "it went back");
                through = e.through();
                // Those before `through` are all there already.
                let start = |s: &Said| r.lanes[s.0].map.axis_saturating(s.2) < through;
                let so_far = said(r);
                let before: Vec<&Said> = so_far.iter().filter(|s| start(s)).collect();
                assert!(before.iter().copied().eq(every.iter().filter(|s| start(s))));
            });
            assert_eq!(said(&r), every, "{most} at most, fetched: {fetches}");
            assert_eq!(r.errors().unwrap().through(), rec.length());
            assert!(!r.errors().unwrap().full() && r.errors_short().is_none());
            assert!(deriving(&r).is_none(), "a chain left");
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
                r.look_for_errors(fetches);
                r.after_step();
                while !r.errors().unwrap().over() {
                    r.host.step().unwrap();
                    if let Some(plan) = r.plan_errors(1 << 20, |_, _| false).unwrap() {
                        r.errors_on(plan.root, plan.to);
                    }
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
        const CAN: &str = r#"
[[decode]]
id = "can"
decoder = "can"
version = 1
inputs = { RX = "CAN" }
"#;
        const SMBUS: &str = r#"
[[decode]]
id = "i2c"
decoder = "i2c"
version = 1
inputs = { SCL = "SCL", SDA = "SDA" }

[[decode]]
id = "smbus"
decoder = "smbus"
version = 1
inputs = { transfers = { analysis = "i2c" } }
"#;
        const UARTS: &str = r#"
[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }

[[decode]]
id = "rx"
decoder = "uart"
version = 1
inputs = { line = "RX" }
settings = { baud = 57600, data = 7, parity = "odd", stop = "2", inverted = true }
"#;
        for (name, recipe, errors) in [
            ("can", CAN, 2),
            ("i2c", SMBUS, 2),
            ("smbus", SMBUS, 5),
            ("swd-wait-runs", WIRE, 1),
            ("uart", UARTS, 3),
        ] {
            let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/decoders");
            let file = std::fs::read(format!("{dir}/{name}.tickwave")).unwrap();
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
            assert_eq!(r.errors().unwrap().found().len(), 3);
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
            r.look_for_errors(fetches);
            let e = r.errors().unwrap();
            assert!(e.over() && e.found().is_empty() && e.through() == rec.length());
        }
        let rec = opened(file, None);
        let mut r = bound_to(&rec, &two(), &pieces_of(60));
        r.find_errors_fetched();
        let mut came = vec![];
        while !r.errors().unwrap().over() {
            assert!(step(&mut r), "it stopped short of the end");
            assert!(deriving(&r).is_none() && !r.errors_wait());
            came.push(r.errors().unwrap().through());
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
                    r.list_span(SpanFor::List, 0, all).unwrap();
                },
                |r| r.listed() != Some(Listing::Listed),
            ),
            (
                "a find",
                |r, all| {
                    let query = Query::parse("0x0").unwrap();
                    r.find_matches(0, all, query, Labels::default()).unwrap();
                },
                |r| !r.finding().unwrap().over(),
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
                r.look_for_errors(fetches);
                let mut steps = 0;
                while reads(&r) {
                    assert!(deriving(&r).is_none(), "beside {what}, at step {steps}");
                    assert!(!r.errors_wait(), "wants bytes beside {what}");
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
            r.look_for_errors(fetches);
            found_all(&mut r, |r| {
                assert!(r.errors().unwrap().found().len() <= FOUND_AT_MOST);
            });
            let e = r.errors().unwrap();
            assert!(e.full() && e.over());
            let first = &every[..FOUND_AT_MOST];
            assert_eq!(said(&r), first);
            assert_eq!(e.through(), first[FOUND_AT_MOST - 1].2);
            assert_eq!(r.errors_short(), None);

            let right = [
                ("baud".to_owned(), Setting::Int(10_000_000)),
                ("parity".to_owned(), Setting::Name("even".into())),
            ];
            r.rebind(0, &right).unwrap();
            assert!(!r.errors().unwrap().full() && !r.errors().unwrap().over());
            found_all(&mut r, |_| ());
            assert_eq!(said(&r), theirs().collect::<Vec<_>>());
            assert_eq!(r.errors().unwrap().through(), rec.length());
        }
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
            r.look_for_errors(fetches);
            let of = |r: &Running, lane| said(r).iter().filter(|s| s.0 == lane).count();
            while of(&r, 0) < 9 || of(&r, 2) < 9 || deriving(&r).is_none() {
                if let Some(plan) = r.plan_errors(1 << 20, |_, _| false).unwrap() {
                    r.errors_on(plan.root, plan.to);
                }
                assert!(step(&mut r));
            }
            let at = |r: &Running, root| {
                let e = r.errors().unwrap();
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
        assert!(!r.errors().unwrap().over());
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
            let at = r.errors.as_ref().unwrap().chains[0].pieces.at;
            let passed = r.host.consumed(r.lanes[0].id);
            let ahead = !r.broken.is_empty() && deriving(r).is_some() && at > passed;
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
        let c = &mut r.errors.as_mut().unwrap().chains[0];
        (c.pieces.root, c.next) = (1, Some(rec.length()));
        while step(&mut r) {}
        assert!(r.errors().unwrap().over());
        assert_eq!(said(&r), theirs.collect::<Vec<_>>());
        let why = r.errors_short().unwrap();
        assert!(why.contains("adi"), "{why}");
    }
}
