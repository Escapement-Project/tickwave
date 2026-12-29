//! A walk over a span of the decode for a persistence view's fold (ANNOTATIONS.md, "Persistence"):
//! the starts of the decoded kinds its anchors name, and who drives its paint filter's channel,
//! over a span that may hold far more items than a window chain holds. Each wire analysis's chain
//! it reads is derived in pieces of at most `DecodeOptions::list_at_most` items by its counts, in
//! a chain of its own beside the List's, from the record's checkpoints where it is current, else
//! once the forward pass has counted the piece. Each piece hands over what it found and is let go:
//! an item still open at its end, as a chain may leave one, hands over the paint it holds. A
//! summary kind the record gives comes from the record's summaries at once.

use std::collections::BTreeMap;
use std::ops::Range;

use super::reads::NotYet;
use super::{Lane, Listing, NO_SUCH_ANALYSIS, Running, planned};
use crate::persistence::USUAL_OF;
use escapement_tickwave_decode::{Id, Item, KindId, Span, WindowId};

/// What a walk found since its host last asked (`Running::walked`).
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Walked {
    /// The starts on the axis of the items of each kind the walk looks for, by the kind's place
    /// among those given, each kind's ascending. A kind with none since is left out.
    pub starts: Vec<(usize, Vec<i64>)>,
    /// The start of each of those among the first `USUAL_OF` of its kind, and how long it lasts:
    /// nought where it has no end.
    pub spans: Vec<(usize, Vec<(i64, i64)>)>,
    /// Each stretch on the axis that a field drives on the channel, of each item meeting the
    /// span, by the lane of the item's analysis, with the driving role's name.
    pub paint: Vec<(usize, Range<i64>, String)>,
    /// Every start, and every stretch driven over a tick of the span, before this is handed over.
    pub through: i64,
    /// Whether everything the walk finds is handed over: all of it, or all it found before it
    /// failed.
    pub done: bool,
    /// Why the walk failed, where a piece after its first failed to derive. It comes once, with
    /// `done`, and what the walk found before; `walked` gives none after it.
    pub failed: Option<String>,
}

/// A walk under way.
pub(super) struct Walk {
    axis: Range<i64>,
    /// Each kind looked for: its lane, the kind, and whether its starts come from the lane's
    /// summaries rather than from pieces.
    kinds: Vec<(usize, KindId, bool)>,
    /// The lanes whose items drive the channel.
    painting: Vec<usize>,
    /// Each wire analysis whose chain it derives in pieces.
    pieces: Vec<Pieces>,
    /// The lanes whose summaries it waits for, whole.
    waiting: Vec<usize>,
    /// Found since `walked`, by kind.
    starts: Vec<Vec<i64>>,
    spans: Vec<Vec<(i64, i64)>>,
    /// How many of each kind `spans` may still take.
    unspanned: Vec<usize>,
    paint: Vec<(usize, Range<i64>, String)>,
    /// Why it failed, once it has.
    failed: Option<String>,
}

/// One wire analysis's chain, walked a piece at a time.
pub(super) struct Pieces {
    pub root: usize,
    /// Each item starting before this on the axis is handed over.
    pub at: i64,
    /// The chain deriving the piece from `at`, and where the piece ends on the axis.
    pub deriving: Option<(WindowId, i64)>,
    /// Whether a piece ends sooner, where an item starts that its chain still holds open, for the
    /// next to hand that over closed. One longer than a piece comes open.
    pub closed: bool,
}

/// Where a chain's next piece ends on the axis, and the bytes it reads, each an offset and a length.
pub(super) type PiecePlan = (i64, Vec<(u64, u32)>);

impl Pieces {
    pub fn new(root: usize, at: i64) -> Self {
        Self {
            root,
            at,
            deriving: None,
            closed: false,
        }
    }
}

impl Walk {
    /// Whether it reads anything of wire analysis lane `root`'s chain.
    fn reads(&self, root: usize, lanes: &[Lane]) -> bool {
        self.pieces.iter().any(|p| p.root == root)
            || self.waiting.iter().any(|&k| lanes[k].root == root)
    }

    /// Whether it has nothing left to read.
    pub(super) fn over(&self) -> bool {
        self.failed.is_some()
            || self.waiting.is_empty()
                && (self.pieces.iter()).all(|p| p.at >= self.axis.end && p.deriving.is_none())
    }
}

impl Running {
    /// Walks `axis` for a fold, in a chain of its own beside the List's: in pieces each holding
    /// at most `list_at_most` items by the counts, from the record's checkpoints where it is
    /// current, else once the pass has counted them. Each piece hands over the starts of `kinds`,
    /// each a lane and a kind of its schema, and the paint driven on `channel`, then is let go,
    /// so nothing grows with the span. Its host steps the decode and takes what it found with
    /// `walked`. It replaces a walk under way. Err for a lane or kind not bound, or a first piece
    /// that fails to derive. A chain decoded again, or a later piece that fails to derive, lets
    /// it go. A tally kept to a span (`DecodeOptions::tally_within`) counts nothing outside it, so
    /// a piece there is as long as the rest of `axis`.
    pub fn walk_span(
        &mut self,
        axis: Range<i64>,
        kinds: &[(usize, KindId)],
        channel: Option<&str>,
    ) -> Result<(), String> {
        self.drop_walk();
        let mut looked = Vec::with_capacity(kinds.len());
        for &(k, kind) in kinds {
            let lane = self.lanes.get(k).ok_or(NO_SUCH_ANALYSIS)?;
            let decl = (lane.schema.kind(kind))
                .ok_or_else(|| format!("{} has no kind {}", lane.name, kind.0))?;
            let summaries =
                self.summary_chain(lane.root) || (decl.summary && lane.summaries.is_some());
            looked.push((k, kind, summaries));
        }
        let painting: Vec<usize> = (self.painted().into_iter())
            .filter(|(c, _)| Some(c.as_str()) == channel)
            .map(|(_, k)| k)
            .collect();
        let (mut roots, mut waiting) = (vec![], vec![]);
        for &(k, _, summaries) in &looked {
            match summaries {
                true => waiting.push(k),
                false => roots.push(self.lanes[k].root),
            }
        }
        for &k in &painting {
            let root = self.lanes[k].root;
            match self.summary_chain(root) {
                true => waiting.push(k),
                false => roots.push(root),
            }
        }
        roots.sort_unstable();
        roots.dedup();
        waiting.sort_unstable();
        waiting.dedup();
        let pieces = (roots.into_iter())
            .map(|root| Pieces::new(root, axis.start))
            .collect();
        self.walk = Some(Walk {
            axis,
            kinds: looked,
            painting,
            pieces,
            waiting,
            starts: vec![vec![]; kinds.len()],
            spans: vec![vec![]; kinds.len()],
            unspanned: vec![USUAL_OF; kinds.len()],
            paint: vec![],
            failed: None,
        });
        self.walk_step().inspect_err(|_| self.drop_walk())
    }

    /// What the walk found since the last call, and the tick it has walked through: none where no
    /// walk is under way, as after `drop_walk`, a chain decoded again, or once a failed walk has
    /// said why.
    pub fn walked(&mut self) -> Option<Walked> {
        if self.walk.as_ref()?.failed.is_some() {
            let w = self.walk.take()?;
            return Some(Walked {
                starts: some_of(w.starts),
                spans: some_of(w.spans),
                paint: w.paint,
                through: w.axis.start,
                done: true,
                failed: w.failed,
            });
        }
        let w = self.walk.as_mut()?;
        let mut through = w.axis.end;
        for p in &w.pieces {
            through = through.min(p.at);
        }
        if !w.waiting.is_empty() {
            through = w.axis.start;
        }
        let done = w.over();
        Some(Walked {
            starts: some_of(w.starts.iter_mut().map(std::mem::take)),
            spans: some_of(w.spans.iter_mut().map(std::mem::take)),
            paint: std::mem::take(&mut w.paint),
            through: through.max(w.axis.start),
            done,
            failed: None,
        })
    }

    /// Lets the walk go, its chains retired.
    pub fn drop_walk(&mut self) {
        let Some(w) = self.walk.take() else {
            return;
        };
        for (id, _) in w.pieces.iter().filter_map(|p| p.deriving) {
            self.host.retire(id);
        }
    }

    /// Ends the walk for `why`, its chains retired: `walked` hands that over next.
    pub(super) fn walk_failed(&mut self, why: String) {
        let Some(mut w) = self.walk.take() else {
            return;
        };
        for p in &mut w.pieces {
            if let Some((id, _)) = p.deriving.take() {
                self.host.retire(id);
            }
        }
        w.failed = Some(why);
        self.walk = Some(w);
    }

    /// Lets the walk go where it reads wire analysis lane `root`'s chain, which the host decodes
    /// again: what it handed over is of the chain as it was.
    pub(super) fn walk_restarted(&mut self, root: usize) {
        if (self.walk.as_ref()).is_some_and(|w| w.reads(root, &self.lanes)) {
            self.drop_walk();
        }
    }

    /// After a step: the walk takes each lane's summaries it waits for once they are whole, and
    /// each piece its chain has derived, then derives the next where the counts reach it.
    pub(super) fn walk_step(&mut self) -> Result<(), String> {
        let Some(mut w) = self.walk.take_if(|w| w.failed.is_none()) else {
            return Ok(());
        };
        let result = self.walk_on(&mut w);
        self.walk = Some(w);
        result
    }

    fn walk_on(&mut self, w: &mut Walk) -> Result<(), String> {
        let mut waiting = std::mem::take(&mut w.waiting);
        waiting.retain(|&k| {
            let lane = &self.lanes[k];
            if lane.summaries.is_none() && !self.host.over(lane.id) {
                return true;
            }
            let paints = w.painting.contains(&k) && self.summary_chain(lane.root);
            if let Some(s) = self.summaries_of(k) {
                let axis = w.axis.clone();
                take_items(w, k, lane, s.items(), &axis, paints, true);
            }
            false
        });
        w.waiting = waiting;
        let mut pieces = std::mem::take(&mut w.pieces);
        let result = (pieces.iter_mut()).try_for_each(|p| {
            self.piece_taken(p, |k, lane, items, piece| {
                let paints = w.painting.contains(&k);
                take_items(w, k, lane, items, piece, paints, false);
            });
            self.piece_next(p, w.axis.end)
        });
        w.pieces = pieces;
        result
    }

    /// Hands `take` the items of piece `p` once its chain is derived, each of the chain's lanes'
    /// with the piece on the axis, and lets the chain go.
    pub(super) fn piece_taken(
        &mut self,
        p: &mut Pieces,
        mut take: impl FnMut(usize, &Lane, &BTreeMap<Id, Item>, &Range<i64>),
    ) {
        let root = p.root;
        let Some((id, end)) = p.deriving else {
            return;
        };
        let until = self.lanes[root].map.first_at(end);
        let derived = (self.lanes.iter().filter(|l| l.root == root)).all(|l| {
            (self.host.window_run(id, l.id))
                .is_some_and(|r| r.over() || r.start_frontier() >= until)
        });
        if !derived {
            return;
        }
        self.close_summaries(id);
        let runs = (self.lanes.iter().enumerate())
            .filter(|(_, lane)| lane.root == root)
            .filter_map(|(k, lane)| Some((k, lane, self.host.window_run(id, lane.id)?)));
        let open = (runs.clone().filter(|_| p.closed))
            .flat_map(|(_, lane, run)| {
                let open = run.store().items().values().filter(|i| i.end.is_none());
                open.map(|i| lane.map.axis_saturating(i.start))
            })
            .filter(|at| *at > p.at);
        let end = open.min().map_or(end, |open| open.min(end));
        let piece = p.at..end;
        for (k, lane, run) in runs {
            take(k, lane, run.store().items(), &piece);
        }
        self.host.retire(id);
        (p.at, p.deriving) = (end, None);
    }

    pub(super) fn derives_window(&self) -> bool {
        self.chains.iter().any(|c| c.pending.is_some())
    }

    /// Whether a window that a view shows, or the List's span, is being derived. The host reads on
    /// for the newest chain first, so what a reader isn't looking at begins no piece meanwhile.
    pub(super) fn derives_shown(&self) -> bool {
        self.derives_window() || matches!(self.listed(), Some(Listing::Decoding(_)))
    }

    /// Derives piece `p`'s next one towards `to` on the axis, where none is being derived and the
    /// counts reach one.
    pub(super) fn piece_next(&mut self, p: &mut Pieces, to: i64) -> Result<(), String> {
        let root = p.root;
        if p.deriving.is_some() || p.at >= to {
            return Ok(());
        }
        let Some(end) = self.piece_end(root, p.at, to) else {
            return Ok(());
        };
        let map = self.lanes[root].map;
        let span = Span {
            start: map.first_at(p.at),
            end: map.first_at(end),
        };
        match self.derive_chain(root, span) {
            // Begun in mid-stream, as where a checkpoint of the record doesn't read and the pass
            // hasn't come so far: its items may be none of the capture's. The pass gets there.
            Ok(derived) if derived.provisional => self.host.retire(derived.window),
            Ok(derived) => p.deriving = Some((derived.window, end)),
            Err(NotYet::Unread) => {}
            Err(NotYet::Failed(why)) => return Err(why),
        }
        Ok(())
    }

    /// The bytes that the next piece of wire analysis lane `root`'s chain reads, as `plan` gives a
    /// window's, and where on the axis that piece ends: at `axis`'s end, or sooner where the bytes
    /// that aren't `held` would be more than `bytes`, though never less than a piece can be. None,
    /// to `axis`'s end, where the counts are less than a piece ahead: it reads right behind the
    /// pass what that has just read.
    pub(super) fn plan_piece(
        &self,
        root: usize,
        axis: Range<i64>,
        bytes: u64,
        held: impl Fn(u64, u32) -> bool,
    ) -> Result<PiecePlan, String> {
        let (from, end) = (axis.start, axis.end);
        let map = self.lanes[root].map;
        let recorded = self.checkpoints(root).is_some();
        let (mut to, mut uncounted) = (end, false);
        // The last piece that read too much, and how much.
        let mut past: Option<(u64, PiecePlan)> = None;
        loop {
            let span = Span {
                start: map.first_at(from),
                end: map.first_at(to),
            };
            let least = to.saturating_sub(from) <= 1;
            match self.list_items(root, &(from..to), span) {
                None if least => return Ok((end, vec![])),
                None => uncounted = true,
                Some(n) if n <= self.piece_at_most() || least => {
                    if uncounted {
                        return Ok((end, vec![]));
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
                        return Ok(piece);
                    }
                    if least || reads <= bytes {
                        return Ok((to, ranges));
                    }
                    past = Some((reads, (to, ranges)));
                }
                Some(_) => uncounted = false,
            }
            to = from.midpoint(to);
        }
    }

    /// Where the piece of wire analysis lane `root`'s chain from `at` ends, by its lanes' counts:
    /// as far towards `end` as holds `piece_at_most` items, their parts included, or the finest
    /// bucket holding `at` where that alone holds more. None while the counts reach neither `end`
    /// nor a whole piece's end. The counts, and the context a derive starts from, reach all the way
    /// where the chain's pass is over or the record gives the chain whole, else to where its pass
    /// has read.
    pub(super) fn piece_end(&self, root: usize, at: i64, end: i64) -> Option<i64> {
        let lane = &self.lanes[root];
        let reach = match self.host.over(lane.id) || self.whole(root) {
            true => end,
            false => lane
                .map
                .axis_saturating(self.host.consumed(lane.id))
                .min(end),
        };
        if reach <= at {
            return None;
        }
        let counts = || (self.lanes.iter().filter(|l| l.root == root)).map(|l| l.counting(true));
        // A pass asks this after each step: most are answered with no range to sum.
        if counts().map(|d| d.items()).sum::<u64>() <= self.piece_at_most() {
            return (reach == end).then_some(end);
        }
        let count = |to: i64| -> u64 { counts().map(|d| d.every(at, to)).sum() };
        let most = self.piece_at_most().max(count(at.saturating_add(1)));
        if count(reach) <= most {
            return (reach == end).then_some(end);
        }
        // The counts only grow with the piece's end: the last end at `most` or under.
        let (mut lo, mut hi) = (at.saturating_add(1), reach);
        while hi.abs_diff(lo) > 1 {
            let mid = lo.midpoint(hi);
            match count(mid) <= most {
                true => lo = mid,
                false => hi = mid,
            }
        }
        Some(lo)
    }
}

/// Takes what `items`, lane `k`'s, give the walk for those starting in `piece` on the axis: the
/// start of each of a kind it looks for, from the lane's `summaries` or else from a piece's
/// chain, and where it `paints`, each item's driven fields. At the span's start, an item begun
/// before it paints too, as a chain keeps those that meet its window.
fn take_items(
    w: &mut Walk,
    k: usize,
    lane: &Lane,
    items: &BTreeMap<Id, Item>,
    piece: &Range<i64>,
    paints: bool,
    summaries: bool,
) {
    let looked: Vec<(usize, KindId)> = (w.kinds.iter().enumerate())
        .filter(|(_, (lk, _, from))| *lk == k && *from == summaries)
        .map(|(i, &(_, kind, _))| (i, kind))
        .collect();
    if looked.is_empty() && !paints {
        return;
    }
    let from: Vec<usize> = looked.iter().map(|&(i, _)| w.starts[i].len()).collect();
    let first = piece.start == w.axis.start;
    for item in items.values() {
        let start = lane.map.axis_saturating(item.start);
        let here = piece.contains(&start);
        let before = first && start < piece.start;
        if here {
            for &(i, kind) in &looked {
                if item.id.kind != kind {
                    continue;
                }
                w.starts[i].push(start);
                if let Some(left) = w.unspanned[i].checked_sub(1) {
                    w.unspanned[i] = left;
                    let end = item.end.map_or(start, |end| lane.map.axis_saturating(end));
                    w.spans[i].push((start, end.saturating_sub(start)));
                }
            }
        }
        if paints && (here || before) {
            paint_of(w, k, lane, item);
        }
    }
    // Items come in order of their ids, whose anchors lie at or after their starts.
    for (&(i, _), from) in looked.iter().zip(from) {
        w.starts[i][from..].sort_unstable();
        w.spans[i].sort_unstable();
    }
}

/// What there is of each kind, by its place, but for a kind with none.
fn some_of<T>(kinds: impl IntoIterator<Item = Vec<T>>) -> Vec<(usize, Vec<T>)> {
    let kinds = kinds.into_iter().enumerate();
    kinds.filter(|(_, found)| !found.is_empty()).collect()
}

/// The stretches `item`, lane `k`'s, drives: each of its fields with a span and a role of the
/// lane's schema.
fn paint_of(w: &mut Walk, k: usize, lane: &Lane, item: &Item) {
    for f in &item.fields {
        let (Some(span), Some(d)) = (f.span, f.driver) else {
            continue;
        };
        let Some(role) = lane.schema.roles.get(usize::from(d.0)) else {
            continue;
        };
        let axis = |t| lane.map.axis_saturating(t);
        w.paint
            .push((k, axis(span.start)..axis(span.end), role.to_string()));
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use super::*;
    use crate::decoding::{BindFailure, DecodeOptions, Listing, Record};
    use escapement_tickwave_decode::recipe::Recipe;
    use escapement_tickwave_decode::{Setting, record};
    use escapement_tickwave_view::format::auxiliary;
    use escapement_tickwave_view::format::decode::{DecodeError, Footer};
    use escapement_tickwave_view::format::header::{
        Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_view::format::model::Ratio;
    use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
    use escapement_tickwave_view::persistence::{
        Budget, Fold, Given, Grid, PaintFrom, PaintSpan, Progress, RowGrid, annotation_given,
    };
    use escapement_tickwave_view::{Bytes, Cache, Recording};

    pub(in crate::decoding) const WIRE: &str = "[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n\
                        inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";

    pub(in crate::decoding) const CAN: &str = r#"
[[decode]]
id = "can"
decoder = "can"
version = 1
inputs = { RX = "CAN" }
"#;
    pub(in crate::decoding) const SPI: &str = r#"
[[decode]]
id = "spi"
decoder = "spi"
version = 1
inputs = { SCK = "SCK", CS = "CS", MOSI = "MOSI", MISO = "MISO" }
"#;
    pub(in crate::decoding) const SMBUS: &str = r#"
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
    pub(in crate::decoding) const UARTS: &str = r#"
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

    /// The recording `name` of testdata/decoders.
    pub(in crate::decoding) fn sample(name: &str) -> Vec<u8> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/decoders");
        std::fs::read(format!("{dir}/{name}.tickwave")).unwrap()
    }

    /// An SWD transfer's bits, one turnaround cycle and an OK acknowledge, then two idle bits: 48
    /// in all, as crates/bench writes them.
    pub(in crate::decoding) fn transfer(
        bits: &mut Vec<bool>,
        ap: bool,
        read: bool,
        addr: u32,
        data: u32,
    ) {
        request(bits, ap, read, addr);
        bits.extend([true, true, false, false]);
        if !read {
            bits.push(true);
        }
        bits.extend((0..32).map(|k| data >> k & 1 == 1));
        bits.push(data.count_ones() % 2 == 1);
        if read {
            bits.push(true);
        }
        bits.extend([false, false]);
    }

    /// An SWD transfer's request, 8 bits.
    pub(in crate::decoding) fn request(bits: &mut Vec<bool>, ap: bool, read: bool, addr: u32) {
        let (a2, a3) = (addr & 4 != 0, addr & 8 != 0);
        let parity = ap ^ read ^ a2 ^ a3;
        bits.extend([true, ap, read, a2, a3, parity, false, true]);
    }

    /// SWD on SWCLK and SWDIO at 40 MHz, as crates/bench's `swd_wires` writes it: a bit every 4
    /// ticks from tick 8, a line reset, DPIDR read, SELECT, CSW and TAR written, then DRW to
    /// `transfers` transfers in all, every third a read. Transfer `j`'s bits start at tick
    /// 280 + 192 `j`.
    pub(in crate::decoding) fn swd(transfers: u32) -> Vec<u8> {
        written(&[bits_of(transfers)])
    }

    pub(in crate::decoding) fn bits_of(transfers: u32) -> Vec<bool> {
        let mut bits = connected();
        for k in 4..transfers {
            transfer(
                &mut bits,
                true,
                k % 3 == 0,
                0xC,
                k.wrapping_mul(2_654_435_761),
            );
        }
        bits
    }

    /// SWD's bits up to its fifth transfer: a line reset, DPIDR read, then SELECT, CSW and TAR
    /// written.
    pub(in crate::decoding) fn connected() -> Vec<bool> {
        let mut bits = vec![true; 60];
        bits.extend([false; 8]);
        transfer(&mut bits, false, true, 0x0, 0x2ba0_1477);
        transfer(&mut bits, false, false, 0x8, 0);
        transfer(&mut bits, true, false, 0x0, 0x2300_0012);
        transfer(&mut bits, true, false, 0x4, 0x2000_0000);
        bits
    }

    /// `lines` at 40 MHz, a bit every 4 ticks from tick 8, each on a clock and a data channel of its
    /// own: SWCLK and SWDIO, then SWCLK1 and SWDIO1.
    pub(in crate::decoding) fn written(lines: &[Vec<bool>]) -> Vec<u8> {
        slowly(lines, 4)
    }

    /// As `written`, a bit every `bit` ticks.
    pub(in crate::decoding) fn slowly(lines: &[Vec<bool>], bit: i64) -> Vec<u8> {
        let timebase = Ratio::integer(40_000_000).unwrap();
        let channels = (0..lines.len())
            .map(|n| if n == 0 { String::new() } else { n.to_string() })
            .flat_map(|n| [format!("SWCLK{n}"), format!("SWDIO{n}")])
            .map(|n| DeclaredChannel::new(n, DeclaredKind::digital(false)))
            .collect::<Vec<_>>();
        let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
        let d = Declaration::new(timebase, channels, vec![source]).with_overview_shift(6);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        let mut file = w.take_output();
        let bits = lines.iter().map(Vec::len).max().unwrap();
        for k in 0..bits {
            let at = 8 + k as i64 * bit;
            w.promise(at).unwrap();
            for (n, line) in lines.iter().enumerate().filter(|(_, l)| k < l.len()) {
                if line[k] != (k > 0 && line[k - 1]) {
                    w.edge(2 * n + 1, at).unwrap();
                }
                w.edge(2 * n, at + bit / 2).unwrap();
            }
            w.promise(at + bit).unwrap();
            for (n, _) in lines.iter().enumerate().filter(|(_, l)| k < l.len()) {
                w.edge(2 * n, at + bit).unwrap();
            }
        }
        let end = 16 + bits as i64 * bit;
        file.extend(w.take_output());
        let ends = vec![end; 2 * lines.len()];
        file.extend(w.finish(end, &ends, Finish::default()).unwrap().tail);
        file
    }

    /// `file` with the decode record of `recipe` in it, a checkpoint every `spacing` units of work.
    pub(in crate::decoding) fn recorded(file: &[u8], recipe: &str, spacing: u64) -> Vec<u8> {
        let rec = opened(file.to_vec(), None);
        let recipe = Recipe::parse(recipe).unwrap();
        let mut o = record::Options::default();
        o.spacing = spacing;
        let registry = escapement_tickwave_decoders::recipe::registry();
        let w = record::write_with(&rec, &recipe, &registry, o).unwrap();
        placed(file.to_vec(), &w.record)
    }

    /// `file`, whose decode record is of `WIRE`, with the last checkpoint before its middle zeroed,
    /// so that it doesn't restore.
    pub(in crate::decoding) fn half_broken(mut file: Vec<u8>) -> Vec<u8> {
        let rec = opened(file.clone(), None);
        let r = bound(&rec, &DecodeOptions::default());
        let Record::Read { place, reading, .. } = &r.record else {
            panic!("no record");
        };
        let half = reading.latest_at(r.lanes[0].id, rec.length() / 2).unwrap();
        let (at, len) = reading.opened.frame_at(half.frame).unwrap();
        file[(place.offset + at) as usize..][..len as usize].fill(0);
        file
    }

    /// `file` with `record`, a decode record as it is stored, placed in it.
    pub(in crate::decoding) fn placed(mut file: Vec<u8>, record: &[u8]) -> Vec<u8> {
        let footer = Footer::parse(&file, file.len() as u64).unwrap();
        let (at, len) = (footer.trailer.footer_offset, footer.trailer.footer_len);
        let footer_record = &file[at as usize..][..len as usize];
        let fetch = |at: u64, len: u32| -> Result<Vec<u8>, DecodeError> {
            Ok(file[at as usize..][..len as usize].to_vec())
        };
        let placed =
            auxiliary::place_decode_record(footer_record, &footer, Some(record), fetch).unwrap();
        file.truncate(placed.keep as usize);
        file.extend_from_slice(&placed.tail);
        file
    }

    /// `file` opened, with a sidecar of version 1.3 holding `WIRE` and `body` where given.
    pub(in crate::decoding) fn opened(file: Vec<u8>, body: Option<&str>) -> Arc<Recording> {
        let id = Footer::parse_file(&file).unwrap().header.content_id;
        let bytes: Arc<dyn Bytes> = Arc::new(file);
        let rec = Recording::open(bytes, Cache::new(64 << 20)).unwrap();
        Arc::new(match body {
            Some(body) => {
                let hand = format!(
                    "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
                     {WIRE}\n{body}"
                );
                rec.with_sidecar(&hand, &[]).unwrap()
            }
            None => rec,
        })
    }

    /// `WIRE` bound over `rec`.
    pub(in crate::decoding) fn bound(rec: &Arc<Recording>, options: &DecodeOptions) -> Running {
        bound_to(rec, WIRE, options)
    }

    /// `recipe` bound over `rec`.
    pub(in crate::decoding) fn bound_to(
        rec: &Arc<Recording>,
        recipe: &str,
        options: &DecodeOptions,
    ) -> Running {
        let rec = rec.clone();
        let open = move || -> Result<Arc<Recording>, BindFailure> { Ok(rec.clone()) };
        let registry = escapement_tickwave_decoders::recipe::registry();
        Running::bind(&open, &registry, &Recipe::parse(recipe).unwrap(), options).unwrap()
    }

    /// Steps `r` and hands each `walked` to `take` until the walk is done.
    fn walk_to_end(r: &mut Running, mut take: impl FnMut(&mut Running, Walked)) {
        let mut idle = 0;
        loop {
            let more = r.host.step().unwrap() | r.after_step();
            let w = r.walked().expect("a walk under way");
            let done = w.done;
            take(r, w);
            if done {
                return;
            }
            idle = if more { 0 } else { idle + 1 };
            assert!(idle < 3, "the walk stopped short of its end");
        }
    }

    /// Each stretch `item` drives, on the axis, with its role.
    fn driven(lane: &Lane, item: &Item) -> Vec<(Range<i64>, String)> {
        let axis = |t| lane.map.axis_saturating(t);
        (item.fields.iter())
            .filter_map(|f| Some((f.span?, f.driver?)))
            .map(|(s, d)| {
                let role = lane.schema.roles[usize::from(d.0)].to_string();
                (axis(s.start)..axis(s.end), role)
            })
            .collect()
    }

    /// A span from inside transfer 10 to inside transfer 1,990 of 2,000, walked in pieces, hands
    /// over the start of each transfer in it and each stretch driven on SWDIO by an item meeting it
    /// once, as the List's one chain over the whole recording holds them: transfer 10's, begun
    /// before the span, and transfer 1,990's, which runs past its end. Each piece's chain is let go
    /// before the next derives, and no more items than the limit start in each, the transfers'
    /// parts included. Nothing comes over a tick before the one the walk had walked through.
    #[test]
    fn a_span_walked_in_pieces_hands_each_start_and_stretch_over_once() {
        let rec = opened(swd(2_000), None);
        let length = rec.length();
        let span = 280 + 192 * 10 + 100..280 + 192 * 1990 + 100;
        let mut whole = bound(&rec, &DecodeOptions::default());
        while whole.host.step().unwrap() | whole.after_step() {}
        whole.list_span(0, 0..length).unwrap();
        while whole.listed() != Some(Listing::Listed) {
            whole.host.step().unwrap();
            whole.after_step();
        }
        let lane = &whole.lanes[0];
        let transfer = lane.schema.kind_id("transfer").unwrap();
        let items = whole.listed_store(0).unwrap().items();
        let axis = |t| lane.map.axis_saturating(t);
        let mut starts: Vec<i64> = (items.values())
            .filter(|i| i.id.kind == transfer)
            .map(|i| axis(i.start))
            .filter(|t| span.contains(t))
            .collect();
        starts.sort_unstable();
        let meets =
            |i: &&Item| axis(i.start) < span.end && i.end.is_none_or(|e| axis(e) > span.start);
        let mut paint: Vec<(Range<i64>, String)> = (items.values().filter(meets))
            .flat_map(|i| driven(lane, i))
            .collect();
        paint.sort_unstable_by(|a, b| (a.0.start, a.0.end, &a.1).cmp(&(b.0.start, b.0.end, &b.1)));
        assert_eq!(starts.len(), 1_980);
        assert!(paint.iter().any(|(s, _)| s.start < span.start));
        assert!(paint.iter().any(|(s, _)| s.end > span.end));

        // Fewer than the transfers, and between them and what they hold with their parts.
        for most in [300, 2_500] {
            let options = DecodeOptions {
                list_at_most: most,
                ..DecodeOptions::default()
            };
            let mut r = bound(&rec, &options);
            r.walk_span(span.clone(), &[(0, transfer)], Some("SWDIO"))
                .unwrap();
            let (mut got, mut drove, mut chains, mut through) = (vec![], vec![], vec![], i64::MIN);
            let mut pieces = vec![];
            walk_to_end(&mut r, |r, w| {
                let p = &r.walk.as_ref().unwrap().pieces[0];
                if let Some((id, end)) = p.deriving
                    && chains.last() != Some(&id)
                {
                    if let Some(&before) = chains.last() {
                        assert!(r.host.window_run(before, r.lanes[0].id).is_none());
                    }
                    chains.push(id);
                    pieces.push(p.at..end);
                }
                // Nothing comes over a tick the walk said it had handed over whole.
                for (i, s) in w.starts {
                    assert_eq!(i, 0);
                    assert!(s.iter().all(|&t| t >= through), "a start before {through}");
                    got.extend(s);
                }
                for (k, s, role) in w.paint {
                    assert_eq!(k, 0);
                    assert!(s.start.max(span.start) >= through, "{s:?} before {through}");
                    drove.push((s, role));
                }
                assert!(w.through >= through);
                through = w.through;
            });
            assert_eq!(through, span.end);
            assert!(got.is_sorted(), "each piece's starts after the last's");
            assert_eq!(got, starts, "{most} at most");
            drove.sort_unstable_by(|a, b| {
                (a.0.start, a.0.end, &a.1).cmp(&(b.0.start, b.0.end, &b.1))
            });
            assert_eq!(drove, paint, "{most} at most");
            let within = |p: &Range<i64>| {
                (items.values())
                    .filter(|i| p.contains(&axis(i.start)))
                    .count()
            };
            let held: Vec<usize> = pieces.iter().map(within).collect();
            let few = within(&span).div_ceil(most as usize);
            assert!(held.iter().all(|&n| n <= most as usize), "{held:?}");
            assert!((few..=few + few / 4).contains(&held.len()), "{held:?}");
            for id in chains {
                assert!(r.host.window_run(id, r.lanes[0].id).is_none());
            }
        }
    }

    /// With pieces of no item, each of the tally's finest buckets holding one is a piece of its
    /// own, not a tick of one, and every transfer's start comes over.
    #[test]
    fn a_bucket_holding_more_than_a_piece_holds_is_a_piece_of_its_own() {
        let rec = opened(swd(40), None);
        let options = DecodeOptions {
            list_at_most: 0,
            ..DecodeOptions::default()
        };
        let mut r = bound(&rec, &options);
        let transfer = r.lanes[0].schema.kind_id("transfer").unwrap();
        r.walk_span(0..rec.length(), &[(0, transfer)], None)
            .unwrap();
        let (mut starts, mut chains) = (0, vec![]);
        walk_to_end(&mut r, |r, w| {
            if let Some((id, _)) = r.walk.as_ref().unwrap().pieces[0].deriving
                && chains.last() != Some(&id)
            {
                chains.push(id);
            }
            starts += w.starts.iter().map(|s| s.1.len()).sum::<usize>();
        });
        assert_eq!(starts, 40);
        // A transfer and its four parts start in five buckets at most.
        assert!((2..=200).contains(&chains.len()), "{} pieces", chains.len());
    }

    /// SWCLK is no port two sides drive, so a walk takes no paint on it, though SWD's fields drive
    /// SWDIO; nor with no channel.
    #[test]
    fn a_channel_no_analysis_drives_takes_no_paint() {
        let rec = opened(swd(40), None);
        for channel in [Some("SWCLK"), None] {
            let mut r = bound(&rec, &DecodeOptions::default());
            let transfer = r.lanes[0].schema.kind_id("transfer").unwrap();
            r.walk_span(0..rec.length(), &[(0, transfer)], channel)
                .unwrap();
            let (mut starts, mut paint) = (0, 0);
            walk_to_end(&mut r, |_, w| {
                starts += w.starts.iter().map(|s| s.1.len()).sum::<usize>();
                paint += w.paint.len();
            });
            assert_eq!((starts, paint), (40, 0), "{channel:?}");
        }
    }

    /// The clock decoder's kinds are summaries alone, so a walk takes a session's start from the
    /// summaries its pass hands over, once the pass has finished. Until then it has walked through
    /// nothing. SWCLK runs without a pause: one session.
    #[test]
    fn a_summary_chains_kinds_come_once_its_pass_has_finished() {
        let rec = opened(swd(40), None);
        let clock = "[[decode]]\nid = \"clk\"\ndecoder = \"clock\"\nversion = 1\n\
                     inputs = { clock = \"SWCLK\" }\n";
        let mut r = bound_to(&rec, clock, &DecodeOptions::default());
        let session = r.lanes[0].schema.kind_id("session").unwrap();
        r.walk_span(0..rec.length(), &[(0, session)], None).unwrap();
        let (mut starts, mut waited) = (vec![], 0);
        walk_to_end(&mut r, |r, w| {
            if !w.done {
                assert_eq!((w.through, w.starts.len()), (0, 0));
                waited += 1;
            }
            assert_eq!(w.done, r.host.finished(r.lanes[0].id).is_some());
            starts.extend(w.starts.into_iter().flat_map(|(_, s)| s));
        });
        assert!(waited > 0);
        assert_eq!(starts, [10]);
    }

    /// A piece after the first that fails to derive ends the walk: here the sessions' lane, which
    /// reads no wire, stands in for its chain's root. `walked` hands over why once, with `done`,
    /// then none; the failed walk derives nothing more.
    #[test]
    fn a_walk_that_fails_after_its_first_piece_says_why_once() {
        let sessions = "[[decode]]\nid = \"sessions\"\ndecoder = \"swd-sessions\"\nversion = 1\n\
                        inputs = { transfers = { analysis = \"wire\" } }\n";
        let rec = opened(swd(2_000), None);
        let options = DecodeOptions {
            list_at_most: 300,
            ..DecodeOptions::default()
        };
        let mut r = bound_to(&rec, &format!("{WIRE}\n{sessions}"), &options);
        assert_eq!(r.lanes[1].root, 0);
        let transfer = r.lanes[0].schema.kind_id("transfer").unwrap();
        r.walk_span(0..rec.length(), &[(0, transfer)], None)
            .unwrap();
        let mut starts = 0;
        while starts == 0 {
            r.host.step().unwrap();
            r.after_step();
            starts += r.walked().unwrap().starts.len();
        }
        r.walk.as_mut().unwrap().pieces[0].root = 1;
        let mut steps = 0;
        while r.walk.as_ref().unwrap().failed.is_none() {
            r.host.step().unwrap();
            r.after_step();
            steps += 1;
            assert!(steps < 100_000, "the walk never failed");
        }
        r.walk.as_mut().unwrap().pieces[0].root = 0;
        for _ in 0..3 {
            r.host.step().unwrap();
            r.after_step();
        }
        let w = r.walk.as_ref().unwrap();
        assert!(w.pieces.iter().all(|p| p.deriving.is_none()));
        let failed = r.walked().unwrap();
        assert!(failed.done);
        let why = failed.failed.unwrap_or_default();
        assert!(why.contains("sessions"), "{why}");
        assert_eq!(r.walked(), None);
    }

    /// SWD and its sessions over tickwave's own capture, as web/scripts/generate.ts binds them.
    const SESSIONS: &str = r#"[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

    /// web/fixtures' `name`, opened, or None where it isn't there, saying the test skips: some of
    /// its files web/scripts/generate.ts writes rather than commits.
    fn fixture(name: &str) -> Option<Arc<Recording>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web/fixtures")
            .join(name);
        let Ok(bytes) = std::fs::read(&path) else {
            eprintln!(
                "skipped: {} is missing; run `npm run generate` in web/ first",
                path.display()
            );
            return None;
        };
        let bytes: Arc<dyn Bytes> = Arc::new(bytes);
        Some(Arc::new(
            Recording::open(bytes, Cache::new(64 << 20)).unwrap(),
        ))
    }

    /// Steps `r`'s pass to its end, has the List decode the whole recording, and gives the starts
    /// of lane `k`'s items of `kind` there, as the pass and one chain give them.
    fn listed_starts(r: &mut Running, k: usize, kind: KindId) -> Vec<i64> {
        while r.host.step().unwrap() | r.after_step() {}
        let root = r.lanes[k].root;
        r.list_span(root, 0..r.recording.length()).unwrap();
        while r.listed() != Some(Listing::Listed) {
            r.host.step().unwrap();
            r.after_step();
        }
        let lane = &r.lanes[k];
        let mut starts: Vec<i64> = (r.listed_store(k).unwrap().items().values())
            .filter(|i| i.id.kind == kind)
            .map(|i| lane.map.axis_saturating(i.start))
            .collect();
        starts.sort_unstable();
        starts
    }

    /// With the record current, a walk derives its pieces from the record's checkpoints: the SWD
    /// chain is held at its start, so no pass runs. Its transfers' starts match those of the pass
    /// and the List over the capture without a record. Skips without web/fixtures/swd-long.tickwave
    /// and swd-long.record.tickwave.
    #[test]
    fn a_walk_derives_its_pieces_from_a_current_records_checkpoints() {
        let (Some(plain), Some(rec)) = (
            fixture("swd-long.tickwave"),
            fixture("swd-long.record.tickwave"),
        ) else {
            return;
        };
        let mut whole = bound(&plain, &DecodeOptions::default());
        let transfer = whole.lanes[0].schema.kind_id("transfer").unwrap();
        let want = listed_starts(&mut whole, 0, transfer);
        assert!(want.len() > 1000, "{}", want.len());

        let options = DecodeOptions {
            list_at_most: 600,
            ..DecodeOptions::default()
        };
        let mut r = bound(&rec, &options);
        assert!(
            r.checkpoints(0).is_some() && r.whole(0),
            "{:?}",
            r.record_line()
        );
        r.walk_span(0..rec.length(), &[(0, transfer)], None)
            .unwrap();
        let (mut got, mut chains) = (vec![], vec![]);
        walk_to_end(&mut r, |r, w| {
            if let Some((id, _)) = r.walk.as_ref().unwrap().pieces[0].deriving
                && chains.last() != Some(&id)
            {
                chains.push(id);
            }
            got.extend(w.starts.into_iter().flat_map(|(_, s)| s));
        });
        assert!(r.host.held(r.lanes[0].id), "no pass ran");
        assert!(chains.len() >= 3, "{} pieces", chains.len());
        assert_eq!(got, want);
    }

    /// With the record current, a walk takes the sessions, a summary kind, from the record's
    /// summaries at once, before any step, as the pass over the capture without a record hands
    /// them over. Skips without web/fixtures/sessions.record.tickwave.
    #[test]
    fn a_walk_takes_a_summary_kind_from_a_current_record_at_once() {
        let Some(rec) = fixture("sessions.record.tickwave") else {
            return;
        };
        let plain = fixture("identify-swd.tickwave").unwrap();
        let mut whole = bound_to(&plain, SESSIONS, &DecodeOptions::default());
        let transfer = whole.lanes[0].schema.kind_id("transfer").unwrap();
        let session = whole.lanes[1].schema.kind_id("session").unwrap();
        let transfers = listed_starts(&mut whole, 0, transfer);
        let lane = &whole.lanes[1];
        let sessions: Vec<i64> = (whole.summaries_of(1).unwrap().items().values())
            .filter(|i| i.id.kind == session)
            .map(|i| lane.map.axis_saturating(i.start))
            .collect();
        assert!(transfers.len() > 100 && !sessions.is_empty());

        let mut r = bound_to(&rec, SESSIONS, &DecodeOptions::default());
        assert!(r.checkpoints(0).is_some() && r.lanes[1].summaries.is_some());
        let kinds = [(0, transfer), (1, session)];
        r.walk_span(0..rec.length(), &kinds, None).unwrap();
        assert_eq!(r.walked().unwrap().starts, [(1, sessions)], "at once");
        let mut got = vec![];
        walk_to_end(&mut r, |_, w| {
            for (i, s) in w.starts {
                assert_eq!(i, 0);
                got.extend(s);
            }
        });
        assert_eq!(got, transfers);
    }

    /// A settings change decodes the chain again, and the walk over it is let go: what it handed
    /// over is of the chain as it was.
    #[test]
    fn a_chain_decoded_again_lets_its_walk_go() {
        let rec = opened(swd(40), None);
        let mut r = bound(&rec, &DecodeOptions::default());
        let transfer = r.lanes[0].schema.kind_id("transfer").unwrap();
        r.walk_span(0..rec.length(), &[(0, transfer)], None)
            .unwrap();
        r.host.step().unwrap();
        r.after_step();
        assert!(r.walked().is_some());
        let turnaround = vec![("turnaround".to_owned(), Setting::Int(2))];
        r.rebind(0, &turnaround).unwrap();
        assert_eq!(r.walked(), None);
    }

    /// A fold of each transfer's start, painted by the probe, over 40 transfers, its decoded
    /// paint and starts from the walk. The probe drives each transfer's start. `a`, painting
    /// SWDIO the target's over transfers 10 to 20, wins over the decoded paint; `b`, later in
    /// sidecar order, paints it the probe's again over 15 to 17. So 32 occurrences fold: all 40
    /// but the 8 `a` alone paints.
    #[test]
    fn a_decoded_kinds_starts_and_paint_fold_through_the_walk() {
        let at = |j: i64| 280 + 192 * j;
        let body = format!(
            "[[role]]\nname = \"probe\"\n\n[[role]]\nname = \"target\"\n\n\
             [[annotation]]\nid = \"a\"\nstart = {}\nend = {}\nchannels = [\"SWDIO\"]\n\
             paint = \"target\"\n\n\
             [[annotation]]\nid = \"b\"\nstart = {}\nend = {}\nchannels = [\"SWDIO\"]\n\
             paint = \"probe\"\n\n\
             [[persistence]]\nid = \"t\"\nanchor = \"wire/transfer\"\naround = \"-100ns..100ns\"\n\
             paint = {{ channel = \"SWDIO\", role = \"probe\" }}\n\
             traces = [{{ channel = \"SWCLK\" }}]\n",
            at(10) - 20,
            at(20) + 40,
            at(15) - 20,
            at(17) + 40,
        );
        let rec = opened(swd(40), Some(&body));
        let p = rec.persistences().unwrap().remove(0);
        let grid = Grid::new(-4..4, 8, vec![RowGrid::new(0, 3, vec![])]);
        let mut fold = Fold::new(&p, grid).unwrap();
        let mut sidecar = annotation_given(&rec, &p, 0..rec.length()).unwrap();
        (sidecar.done, sidecar.through) = (false, i64::MIN);
        fold.give(sidecar);
        let mut r = bound(&rec, &DecodeOptions::default());
        let k = (0..r.lanes.len()).find(|&k| r.host.name(r.lanes[k].id) == "wire");
        let k = k.unwrap();
        let transfer = r.lanes[k].schema.kind_id("transfer").unwrap();
        r.walk_span(0..rec.length(), &[(k, transfer)], Some("SWDIO"))
            .unwrap();
        let cancel = AtomicBool::new(false);
        let (mut starts, mut probe) = (vec![], vec![]);
        walk_to_end(&mut r, |_, w| {
            let mut given = Given::default();
            for (_, s) in w.starts {
                starts.extend(&s);
                given.occurrences.push((0, s));
            }
            for (analysis, span, role) in w.paint {
                if role == "probe" {
                    probe.push(span.clone());
                }
                let from = PaintFrom::Decoded { analysis };
                given.paint.push(PaintSpan { span, role, from });
            }
            (given.through, given.done) = (w.through, w.done);
            fold.give(given);
            while let Progress::Folded(_) = fold
                .step(&rec, Budget::occurrences(1 << 16), &cancel)
                .unwrap()
            {}
        });
        assert_eq!(starts.len(), 40);
        assert!(
            (starts.iter()).all(|t| probe.iter().any(|s| s.contains(t))),
            "the probe drives each transfer's start"
        );
        assert_eq!(
            fold.step(&rec, Budget::occurrences(1), &cancel).unwrap(),
            Progress::Complete
        );
        assert_eq!(fold.folded(0), 32);
    }
}
