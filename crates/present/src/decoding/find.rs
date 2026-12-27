//! A find over the decode, as the List's box asks for: what a query matches among one analysis's
//! items, over a span that may hold far more of them than a window chain. It reads them as a
//! persistence view's walk does, a piece at a time in a chain of its own, and keeps the matches
//! alone.

use std::collections::BTreeMap;
use std::ops::Range;

use super::walk::Pieces;
use super::{Lane, Listing, NO_SUCH_ANALYSIS, Running, has_summaries, planned};
use crate::Labels;
use crate::find::{FOUND_AT_MOST, Finder, Match, Query};
use escapement_tickwave_decode::{Id, Item, KindId, Span, StoppedAt, grouped};
use escapement_tickwave_view::readouts::format_interval;

/// What to type, where a find has found nothing.
const FIND_HOW: &str = "Type what a row says. 0x1A 0x20 finds one after the other, and \"login\", in quotes, finds text.";

/// A find under way, or done.
pub struct Finding {
    lane: usize,
    axis: Range<i64>,
    query: Query,
    labels: Labels,
    finder: Finder,
    from: From,
    /// Where on the axis its pieces stop until its host has fetched what the next one reads
    /// (`find_on`); None where the host fetches nothing ahead.
    fetched: Option<i64>,
    /// Where the item that filled it starts, once it is full.
    filled: Option<i64>,
    failed: Option<String>,
}

/// Where a find reads its items.
enum From {
    /// A chain of summaries alone: from the lane's summaries once they're whole, which they are
    /// not yet where false.
    Summaries(bool),
    Pieces(Pieces),
}

impl From {
    fn start(summaries: bool, root: usize, axis: &Range<i64>) -> Self {
        match summaries {
            true => Self::Summaries(false),
            false => Self::Pieces(Pieces::new(root, axis.start)),
        }
    }
}

impl Finding {
    /// The lane whose items it finds.
    pub fn lane(&self) -> usize {
        self.lane
    }

    pub fn axis(&self) -> &Range<i64> {
        &self.axis
    }

    /// What it has found, in order of time but for two that began within one item of each other.
    pub fn found(&self) -> &[Match] {
        self.finder.found()
    }

    /// Whether it stopped at the most it holds (`FOUND_AT_MOST`), `through` where.
    pub fn full(&self) -> bool {
        self.finder.full()
    }

    /// Every match starting before this on the axis is found, but for one that runs on past it.
    pub fn through(&self) -> i64 {
        if let Some(filled) = self.filled {
            return filled;
        }
        match &self.from {
            From::Summaries(false) => self.axis.start,
            From::Summaries(true) => self.axis.end,
            From::Pieces(p) => p.at,
        }
    }

    pub fn over(&self) -> bool {
        self.failed.is_some() || self.full() || self.through() >= self.axis.end
    }

    /// Whether it reads no further until its host has fetched what the next piece reads
    /// (`plan_find`).
    pub fn waits(&self) -> bool {
        !self.over() && self.fetched.is_some_and(|to| self.through() >= to)
    }

    /// The matches the List shows, a row each in order of time: those whose first item is of none
    /// of the kinds `hidden`, and with `marked`, those marked alone.
    pub fn rows(&self, hidden: &[KindId], marked: bool) -> Vec<&Match> {
        let shown = |m: &&Match| !hidden.contains(&m.id.kind) && (m.marked || !marked);
        let mut rows: Vec<&Match> = self.found().iter().filter(shown).collect();
        rows.sort_by_key(|m| m.start);
        rows
    }

    /// Takes in the items of `lane` that start in `piece`, and at the span's own start, those begun
    /// before it that reach into it, as the List lists them.
    fn take(&mut self, lane: &Lane, items: &BTreeMap<Id, Item>, piece: &Range<i64>) {
        let axis = |t| lane.map.axis_saturating(t);
        let first = piece.start == self.axis.start;
        let here = |i: &&Item| {
            let start = axis(i.start);
            piece.contains(&start)
                || first && start < piece.start && i.end.is_none_or(|e| axis(e) > piece.start)
        };
        let mut here: Vec<&Item> = items.values().filter(here).collect();
        here.sort_unstable_by_key(|i| (i.start, i.id));
        for item in here {
            self.finder.take(&lane.schema, &self.labels, items, item);
            if self.finder.full() {
                self.filled = Some(axis(item.start));
                return;
            }
        }
    }
}

impl Running {
    /// Finds what `query` matches among lane `k`'s items over `axis`, whose labels are `labels`'
    /// where those give them, in place of the find before. Its host steps the decode and reads
    /// `finding`. A chain decoded again starts it over. Err for a lane not bound, or a first piece
    /// that fails to derive.
    pub fn find_matches(
        &mut self,
        k: usize,
        axis: Range<i64>,
        query: Query,
        labels: Labels,
    ) -> Result<(), String> {
        self.look(k, axis, query, labels, None)
    }

    /// `find_matches` for a host that fetches the recording's bytes: it reads nothing until the
    /// host has fetched what the next piece reads (`plan_find`) and says so (`find_on`), and then
    /// that piece alone.
    pub fn find_matches_fetched(
        &mut self,
        k: usize,
        axis: Range<i64>,
        query: Query,
        labels: Labels,
    ) -> Result<(), String> {
        let from = axis.start;
        self.look(k, axis, query, labels, Some(from))
    }

    fn look(
        &mut self,
        k: usize,
        axis: Range<i64>,
        query: Query,
        labels: Labels,
        fetched: Option<i64>,
    ) -> Result<(), String> {
        self.drop_find();
        let root = self.lanes.get(k).ok_or(NO_SUCH_ANALYSIS)?.root;
        self.finding = Some(Finding {
            lane: k,
            from: From::start(self.summary_chain(root), root, &axis),
            axis,
            finder: Finder::new(query.clone()),
            query,
            labels,
            fetched,
            filled: None,
            failed: None,
        });
        self.find_step();
        match self.finding.as_ref().and_then(|f| f.failed.clone()) {
            Some(why) => {
                self.drop_find();
                Err(why)
            }
            None => Ok(()),
        }
    }

    /// The bytes the next piece of a find that waits for them reads, as `plan` gives a window's,
    /// and where on the axis that piece ends, for `find_on`; None where no find waits. The piece
    /// reads at most `bytes` that aren't `held`, or the least a piece can where that is more. Where
    /// the pass is less than a piece ahead, there are none, to the find's end: it reads right behind
    /// the pass what that has just read.
    #[expect(clippy::type_complexity, reason = "a piece's end and its ranges")]
    pub fn plan_find(
        &self,
        bytes: u64,
        held: impl Fn(u64, u32) -> bool,
    ) -> Result<Option<(i64, Vec<(u64, u32)>)>, String> {
        let Some(f) = self.finding.as_ref().filter(|f| f.waits()) else {
            return Ok(None);
        };
        let (from, end) = (f.through(), f.axis.end);
        let rest = Ok(Some((end, vec![])));
        if let From::Summaries(_) = f.from {
            return rest;
        }
        let root = self.lanes[f.lane].root;
        let map = self.lanes[root].map;
        let recorded = self.checkpoints(root).is_some();
        let (mut to, mut uncounted) = (end, false);
        // The last piece that read too much, and how much.
        let mut past: Option<(u64, (i64, Vec<(u64, u32)>))> = None;
        loop {
            let span = Span {
                start: map.first_at(from),
                end: map.first_at(to),
            };
            let least = to.saturating_sub(from) <= 1;
            match self.list_items(root, &(from..to), span) {
                None if least => return rest,
                None => uncounted = true,
                Some(n) if n <= self.list_at_most || least => {
                    if uncounted {
                        return rest;
                    }
                    let (mut out, mut failed) = (vec![], None);
                    self.plan_derive(root, span, recorded, &mut out, &mut failed);
                    let ranges = planned(out, failed)?;
                    let reads: u64 = (ranges.iter())
                        .filter(|&&(o, l)| !held(o, l))
                        .map(|&(_, l)| u64::from(l))
                        .sum();
                    // A shorter piece in the same blocks saves nothing.
                    if let Some((_, piece)) = past.take_if(|(read, _)| *read == reads) {
                        return Ok(Some(piece));
                    }
                    if least || reads <= bytes {
                        return Ok(Some((to, ranges)));
                    }
                    past = Some((reads, (to, ranges)));
                }
                Some(_) => uncounted = false,
            }
            to = from.midpoint(to);
        }
    }

    /// The host has fetched what the find reads up to `to` on the axis (`plan_find`): it goes on
    /// to there.
    pub fn find_on(&mut self, to: i64) {
        if let Some(f) = &mut self.finding {
            f.fetched = Some(to);
        }
        self.find_step();
    }

    /// The find under way or done; None where none was asked for.
    pub fn finding(&self) -> Option<&Finding> {
        self.finding.as_ref()
    }

    /// The line over the find's rows, `rows` of them: how many it has found, how far it is while it
    /// runs or then where it looked, and how many of them the rows leave out. None where there is
    /// no find.
    pub fn find_line(&self, rows: usize) -> Option<String> {
        let f = self.finding.as_ref()?;
        let map = &self.lanes[f.lane].map;
        let time = |t| format_interval(t, self.recording.timebase(), map.m());
        let count = f.found().len();
        let hidden = match count.saturating_sub(rows) {
            0 => String::new(),
            n if n == count => ", all hidden".to_owned(),
            n => format!(", {} hidden", grouped(n as u64)),
        };
        if f.full() {
            let most = grouped(FOUND_AT_MOST as u64);
            let to = time(f.through());
            return Some(format!("The first {most}, up to {to}{hidden}"));
        }
        let found = match count {
            0 => "None".to_owned(),
            n => grouped(n as u64),
        };
        let stop = self.find_stop(f).map(|s| map.axis_saturating(s.at));
        let short = stop.or(f.failed.as_ref().map(|_| f.through()));
        let line = match short {
            Some(at) => format!("{found} found, up to {}", time(at)),
            None if !f.over() => {
                let done = f.through().saturating_sub(f.axis.start) as f64;
                let all = f.axis.end.saturating_sub(f.axis.start).max(1) as f64;
                format!("{found} found, {:.0} %", (done / all * 100.0).floor())
            }
            // Short enough for the narrowest list.
            None if !hidden.is_empty() => format!("{found} found"),
            None if f.axis == (0..self.recording.length()) => {
                format!("{found} found in the whole capture")
            }
            None => format!("{found} found in the span"),
        };
        Some(line + &hidden)
    }

    /// Why the find looked no further than `find_line` says, where it fell short of its span's
    /// end: a piece failed to derive, or the lane's decoder stopped. Or what to type, where it
    /// looked through it all and found nothing.
    pub fn find_short(&self) -> Option<String> {
        let f = self.finding.as_ref()?;
        let stop = self.find_stop(f).map(|s| self.stop_says(f.lane, s));
        let nothing = || (f.over() && f.finder.found().is_empty()).then(|| FIND_HOW.to_owned());
        stop.or(f.failed.clone()).or_else(nothing)
    }

    /// Where the decoder of find `f`'s lane stopped, once the find has come past there.
    fn find_stop(&self, f: &Finding) -> Option<&StoppedAt> {
        let lane = &self.lanes[f.lane];
        let stop = self.host.stopped(lane.id)?;
        (lane.map.axis_saturating(stop.at) < f.through()).then_some(stop)
    }

    /// Lets the find go, its chain retired.
    pub fn drop_find(&mut self) {
        if let Some(f) = self.finding.take() {
            self.retire_piece(&f);
        }
    }

    fn retire_piece(&mut self, f: &Finding) {
        if let From::Pieces(p) = &f.from
            && let Some((id, _)) = p.deriving
        {
            self.host.retire(id);
        }
    }

    /// Starts the find over where it reads wire analysis lane `root`'s chain, which the host
    /// decodes again: what it found is of the chain as it was.
    pub(super) fn find_restarted(&mut self, root: usize) {
        let summaries = self.summary_chain(root);
        let Some(mut f) = self.finding.take_if(|f| self.lanes[f.lane].root == root) else {
            return;
        };
        self.retire_piece(&f);
        f.finder = Finder::new(f.query.clone());
        f.from = From::start(summaries, root, &f.axis);
        f.fetched = f.fetched.map(|_| f.axis.start);
        (f.filled, f.failed) = (None, None);
        self.finding = Some(f);
    }

    /// After a step: the find takes in the piece its chain has derived, then derives the next. The
    /// host reads on for the newest chain first, so a piece waits while one that a view shows, or
    /// the List's, is still being derived.
    pub(super) fn find_step(&mut self) {
        let Some(mut f) = self.finding.take_if(|f| !f.over()) else {
            return;
        };
        let k = f.lane;
        match &mut f.from {
            From::Summaries(read) => {
                let lane = &self.lanes[k];
                if lane.summaries.is_some() || self.host.over(lane.id) {
                    *read = true;
                    if let Some(s) = self.summaries_of(k) {
                        let axis = f.axis.clone();
                        f.take(lane, s.items(), &axis);
                    }
                }
            }
            From::Pieces(p) => {
                let mut p = std::mem::replace(p, Pieces::new(p.root, p.at));
                self.piece_taken(&mut p, |of, lane, items, piece| {
                    if of == k {
                        f.take(lane, items, piece);
                    }
                });
                // A piece's chain takes the figures of a session or a group in it from the whole
                // pass, so a find in a decoder of those begins once that is over.
                let lane = &self.lanes[k];
                let waits = has_summaries(&lane.schema)
                    && lane.summaries.is_none()
                    && !self.host.over(lane.id);
                let busy = self.chains.iter().any(|c| c.pending.is_some())
                    || matches!(self.listed(), Some(Listing::Decoding(_)));
                if !waits && !busy && !f.full() {
                    let to = f.fetched.map_or(f.axis.end, |to| to.min(f.axis.end));
                    f.failed = self.piece_next(&mut p, to).err();
                }
                f.from = From::Pieces(p);
            }
        }
        self.finding = Some(f);
    }
}

#[cfg(test)]
mod tests {
    use super::super::walk::tests::{WIRE, bound, bound_to, opened, swd};
    use super::super::{Asked, DecodeOptions};
    use super::*;
    use escapement_tickwave_decode::Setting;

    fn query(typed: &str) -> Query {
        Query::parse(typed).unwrap()
    }

    /// Steps `r` until its find is over, `each` of its finds as it goes, and gives what it found.
    fn found(r: &mut Running, mut each: impl FnMut(&Running)) -> Vec<Match> {
        let mut idle = 0;
        while !r.finding().unwrap().over() {
            let more = r.host.step().unwrap() | r.after_step();
            each(r);
            idle = if more { 0 } else { idle + 1 };
            assert!(idle < 3, "the find stopped short of its end");
        }
        r.finding().unwrap().found().to_vec()
    }

    fn pieces_of(n: u64) -> DecodeOptions {
        DecodeOptions {
            list_at_most: n,
            ..DecodeOptions::default()
        }
    }

    /// The data that `swd` moves in transfer `k`, as a label writes it.
    fn data(k: u32) -> String {
        format!("0x{:08X}", k.wrapping_mul(2_654_435_761))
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
            let labels = Labels::default();
            r.find_matches(0, all.clone(), query(typed), labels)
                .unwrap();
            found(r, |r| {
                if let Some(From::Pieces(p)) = r.finding().map(|f| &f.from)
                    && let Some((id, _)) = p.deriving
                {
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
        whole
            .find_matches(0, all.clone(), query(typed), Labels::default())
            .unwrap();
        let expected = found(&mut whole, |_| ());
        let mut r = bound(&rec, &pieces_of(50));
        while r.host.step().unwrap() | r.after_step() {}
        r.find_matches_fetched(0, all.clone(), query(typed), Labels::default())
            .unwrap();
        let mut pieces = 0;
        while !r.finding().unwrap().over() {
            assert!(r.finding().unwrap().waits());
            let from = r.finding().unwrap().through();
            let (to, ranges) = r.plan_find(1 << 20, |_, _| false).unwrap().unwrap();
            assert!(from < to && !ranges.is_empty());
            while r.host.step().unwrap() | r.after_step() {}
            assert_eq!(
                r.finding().unwrap().through(),
                from,
                "read before it's fetched"
            );
            r.find_on(to);
            assert_eq!(r.plan_find(1 << 20, |_, _| false).unwrap(), None);
            while r.host.step().unwrap() | r.after_step() {}
            assert_eq!(r.finding().unwrap().through(), to);
            pieces += 1;
        }
        assert!(pieces > 4, "{pieces} pieces");
        assert_eq!(r.finding().unwrap().found(), expected);
        r.rebind(0, &[("turnaround".to_owned(), Setting::Int(2))])
            .unwrap();
        while r.host.step().unwrap() | r.after_step() {}
        let f = r.finding().unwrap();
        assert!(f.waits() && f.through() == all.start);
    }

    /// Asked for before the pass has counted a piece, a find waits for no bytes: it reads behind
    /// the pass what that has read.
    #[test]
    fn a_find_right_behind_the_pass_waits_for_no_bytes() {
        let rec = opened(swd(2_000), None);
        let mut r = bound(&rec, &pieces_of(50));
        r.find_matches_fetched(0, 0..rec.length(), query("read"), Labels::default())
            .unwrap();
        let plan = r.plan_find(4 << 10, |_, _| false).unwrap();
        assert_eq!(plan, Some((rec.length(), vec![])));
        r.find_on(rec.length());
        assert_eq!(
            found(&mut r, |r| assert!(!r.finding().unwrap().waits())).len(),
            666
        );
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
            r.find_matches(1, 0..rec.length(), query(typed), Labels::default())
                .unwrap();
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
            let labels = Labels::default();
            r.find_matches(0, span.clone(), query(typed), labels)
                .unwrap();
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
        r.find_matches(0, 0..rec.length(), query("0x0"), Labels::default())
            .unwrap();
        let mut steps = 0;
        while r.chains[0].pending.is_some() {
            let Some(From::Pieces(p)) = r.finding().map(|f| &f.from) else {
                panic!("a chain read in pieces");
            };
            assert!(p.deriving.is_none(), "a piece begun at step {steps}");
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
            r.find_matches(0, span, query(typed), Labels::default())
                .unwrap();
            let mut says = vec![];
            found(&mut r, |r| {
                let rows = r.finding().unwrap().rows(&[], false).len();
                says.push(r.find_line(rows).unwrap());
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
        assert_eq!(r.find_short().as_deref(), Some(FIND_HOW));
        let transfer = r.lanes[0].schema.kind_id("transfer").unwrap();
        r.find_matches(0, all, query("read"), Labels::default())
            .unwrap();
        found(&mut r, |r| {
            let none = r.finding().unwrap().finder.found().is_empty();
            assert!(!none || r.find_short().is_none(), "still looking");
        });
        assert_eq!(r.find_short(), None);
        let f = r.finding().unwrap();
        assert_eq!(f.rows(&[transfer], false), [] as [&Match; 0]);
        assert_eq!(f.rows(&[], true), [] as [&Match; 0]);
        let line = |rows| r.find_line(rows).unwrap();
        assert_eq!(line(0), "133 found, all hidden");
        assert_eq!(line(100), "133 found, 33 hidden");
    }

    /// A find that holds as many matches as it may stops there and says up to where it looked.
    #[test]
    fn a_full_find_says_up_to_where_it_looked() {
        let rec = opened(swd(6_000), None);
        let mut r = bound(&rec, &DecodeOptions::default());
        r.find_matches(0, 0..rec.length(), query("ok"), Labels::default())
            .unwrap();
        let all = found(&mut r, |_| ());
        assert_eq!(all.len(), FOUND_AT_MOST);
        let f = r.finding().unwrap();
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
        let labels = Labels::default();
        r.find_matches(0, 0..rec.length(), query(&data(300)), labels)
            .unwrap();
        let first = found(&mut r, |_| ());
        assert_eq!(first.len(), 1);
        let turnaround = [("turnaround".to_owned(), Setting::Int(2))];
        r.rebind(0, &turnaround).unwrap();
        assert!(!r.finding().unwrap().over());
        assert!(r.finding().unwrap().found().is_empty());
        // The line reset the recording starts with puts it back to one cycle.
        assert_eq!(found(&mut r, |_| ()), first);
    }
}
