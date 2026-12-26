//! What a decoder of the wire reads: its lines' edges, and for one that reads frames, a cursor on
//! them that never blocks.

use crate::output::{CutBy, Tick};
use serde::{Deserialize, Serialize};
use std::cell::Cell;

/// A level for each line, the first line's in the lowest bit.
pub(crate) type Levels = u64;

/// The most lines a decoder reads.
pub const LINES_AT_MOST: usize = Levels::BITS as usize;

/// A line past the last reads low.
#[inline]
const fn level(levels: Levels, line: u8) -> bool {
    levels.unbounded_shr(line as u32) & 1 == 1
}

/// The first lines of a run its decoder declares ([`LinesDecl`](crate::LinesDecl)), as many as the
/// binding gave ([`Bound::lines`](crate::Bound::lines)), read as one number: the first line's level
/// in its lowest bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSet {
    first: u8,
    count: u8,
    /// Those with a channel, the first of them in the lowest bit.
    given: Levels,
}

impl LineSet {
    /// Its first line, how many it is and those given, as `new` takes them.
    #[cfg(feature = "external")]
    pub(crate) const fn parts(self) -> (u8, u8, Levels) {
        (self.first, self.count, self.given)
    }

    /// The `count` lines from `first` on, `given` those of them with a channel.
    pub(crate) const fn new(first: u8, count: u8, given: Levels) -> Self {
        let past = Levels::MAX.unbounded_shl(count as u32);
        Self {
            first,
            count,
            given: given & !past,
        }
    }

    /// How many lines wide the bus is, one with no channel among them included.
    pub const fn count(self) -> u8 {
        self.count
    }

    /// The decoder's line that is line `k` of these. None past the last, and for one the binding left
    /// out, as it may of the least count: its bit reads 0.
    pub fn line(self, k: u8) -> Option<u8> {
        (k < self.count && level(self.given, k)).then(|| self.first + k)
    }

    /// The first `n` of them, or all where they're fewer: a bus of four lines carries some words on
    /// one.
    pub const fn first(self, n: u8) -> Self {
        let count = if n < self.count { n } else { self.count };
        Self::new(self.first, count, self.given)
    }

    /// Those after the first `n`.
    pub const fn past(self, n: u8) -> Self {
        let n = if n < self.count { n } else { self.count };
        let given = self.given.unbounded_shr(n as u32);
        Self::new(self.first + n, self.count - n, given)
    }

    #[inline]
    const fn of(self, levels: Levels) -> u64 {
        levels.unbounded_shr(self.first as u32) & self.given
    }
}

/// A tick at which lines changed. An edge takes a tick's changes line by line, the lowest first,
/// until a line would change twice: the next edge, at the same tick, begins there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub at: Tick,
    /// The levels after it.
    pub(crate) levels: Levels,
    pub(crate) changed: Levels,
}

impl Edge {
    #[inline]
    pub const fn changed(&self, line: u8) -> bool {
        level(self.changed, line)
    }

    #[inline]
    pub const fn rose(&self, line: u8) -> bool {
        level(self.changed & self.levels, line)
    }

    #[inline]
    pub const fn fell(&self, line: u8) -> bool {
        level(self.changed & !self.levels, line)
    }

    /// The line's level just before this edge, which is what a clock's edge here samples.
    #[inline]
    pub const fn before(&self, line: u8) -> bool {
        level(self.levels ^ self.changed, line)
    }

    /// The line's level from this edge on.
    #[inline]
    pub const fn after(&self, line: u8) -> bool {
        level(self.levels, line)
    }

    /// What `lines` held just before this edge, which is what a clock's edge here samples.
    #[inline]
    pub const fn all_before(&self, lines: LineSet) -> u64 {
        lines.of(self.levels ^ self.changed)
    }

    /// What `lines` hold from this edge on.
    #[inline]
    pub const fn all_after(&self, lines: LineSet) -> u64 {
        lines.of(self.levels)
    }

    /// Whether any of `lines` changed.
    #[inline]
    pub const fn any_changed(&self, lines: LineSet) -> bool {
        lines.of(self.changed) != 0
    }
}

/// A wait gave nothing: the input ends here (`cut`), or the host has no more of it yet and calls the
/// read again once it has. `?` is the right answer to both, unless a reader should see the part of
/// a frame that a cut leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop {
    cut: Option<Cut>,
}

impl Stop {
    pub const fn cut(&self) -> Option<Cut> {
        self.cut
    }
}

/// Where a stretch of known input ends, and what cut it. Nothing from `at` on was seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    pub at: Tick,
    pub by: CutBy,
}

/// The decoder's lines, from where its last frame ended. A wait (`next`, `peek`, `rise`, `fall`,
/// `turn`, `find`, `level_at`, `change_before`) gives a [`Stop`] where the input runs out first.
///
/// **Where the frame begins.** At its first edge. A read that asks `since` before anything else
/// begins it at the edge that ended the last frame, and one that passes no edge where the last frame
/// ended. No item may start before its frame, nor may the read ask for a level from before it.
///
/// **What the host holds.** All the input since the read began, until it gives a frame, and a frame
/// holds at most 65,536 edges. A read whose first wait is a find lets go of what comes before the
/// edge it finds, so a quiet line, or another device's traffic, costs nothing however long it is.
///
/// How much input the host has at hand never shows. A frame made after a wait ran out is dropped
/// and read again, and a read begun again is told what it was told the first time.
pub struct Wire<'a> {
    /// The input at hand, and in it the first edge of the frame and the next to pass.
    edges: &'a [Edge],
    first: usize,
    next: usize,
    levels: Levels,
    /// Every edge before here is passed, and none from here on, but at a tick that gives several.
    at: Tick,
    began: Place,
    /// Where `since` began the frame, asked before anything else.
    asked: Option<Tick>,
    /// The find the read begins with hasn't found its edge.
    pub(super) loose: bool,
    /// Where the input at hand ends, and why, where it's the input's own end.
    known: Tick,
    cut: Option<CutBy>,
    /// Where each line had last changed when the read began.
    since: &'a [Cell<Tick>],
    /// The lines as they were where a read begun again first began, until its first wait: the find
    /// that let go of what came between.
    origin: Option<&'a Origin>,
    waits: &'a Waits,
}

/// A place in the input at hand: the edges before it, and how far that is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    pub next: usize,
    pub at: Tick,
}

/// The lines' levels at a place, and where each came to its own.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Origin {
    pub levels: super::Raw,
    pub since: Vec<Tick>,
}

/// What a read's waits came to. Its cursor shares it with every clone, so the host hears of each.
#[derive(Default)]
pub(super) struct Waits {
    pub stage: Cell<Stage>,
    /// One came to the input's end.
    pub ended: Cell<bool>,
    /// A level was asked for from before the frame, a time of a line that isn't there, or a wait
    /// made once the read was over.
    pub astray: Cell<bool>,
    /// One waited for a line the decoder doesn't declare to change, in the frame that begins here.
    pub undeclared: Cell<Option<Tick>>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Stage {
    /// No wait yet, and no clone that may make one from where the read began.
    #[default]
    Fresh,
    Looked,
    /// A wait ran out of what the host has. No other may give anything: what the read makes of how
    /// far it came is dropped.
    Starved,
    /// The read has given its frame.
    Over,
}

/// A second cursor, to look ahead with. The host then holds all that the read passes: a find after
/// it lets go of nothing. Where one comes to the input's end, the other may still wait from where it
/// is, so a read can try a frame on the clone and, if it doesn't hold, go on from its start.
impl Clone for Wire<'_> {
    fn clone(&self) -> Self {
        if self.waits.stage.get() == Stage::Fresh {
            self.waits.stage.set(Stage::Looked);
        }
        Self { ..*self }
    }
}

impl<'a> Wire<'a> {
    pub(super) fn new(
        input: &super::run::Input<'a>,
        since: &'a [Cell<Tick>],
        waits: &'a Waits,
    ) -> Self {
        let at = input.at;
        Self {
            edges: input.edges,
            first: 0,
            next: 0,
            levels: input.levels,
            at,
            began: Place { next: 0, at },
            asked: None,
            loose: false,
            known: input.known,
            cut: input.cut,
            since,
            origin: input.origin,
            waits,
        }
    }

    /// `line`'s level here.
    #[inline]
    pub fn high(&self, line: u8) -> bool {
        level(self.origin.map_or(self.levels, |o| o.levels.0), line)
    }

    /// Where `line` came to its level: its last change, or where the input began. An item may start
    /// there where that is in the frame, or where it is the edge that ended the last one and the
    /// read asks this before anything else.
    #[inline]
    pub fn since(&mut self, line: u8) -> Tick {
        if self.waits.stage.get() == Stage::Fresh {
            self.asked = Some(self.last_taken());
        }
        self.last_change(line, self.next)
    }

    /// Where `line` had come to the level it held until the edge just passed, which
    /// [`Edge::before`] gives of it there. So a low that a rise ends lasted from here to the rise.
    #[inline]
    pub fn held_from(&self, line: u8) -> Tick {
        let passed = usize::from(self.next > self.first);
        self.last_change(line, self.next - passed)
    }

    /// Where `line` last changed before edge `n`.
    #[inline]
    fn last_change(&self, line: u8, n: usize) -> Tick {
        let line_at = usize::from(line);
        if let Some(o) = self.origin
            && let Some(&t) = o.since.get(line_at)
        {
            return t;
        }
        let edges = self.edges[self.began.next..n].iter();
        match (
            edges.rev().find(|e| e.changed(line)),
            self.since.get(line_at),
        ) {
            (Some(e), _) => e.at,
            (None, Some(t)) => t.get(),
            (None, None) => {
                self.waits.astray.set(true);
                self.began.at
            }
        }
    }

    /// The edges of the frame passed so far.
    #[inline]
    pub fn passed(&self) -> &'a [Edge] {
        &self.edges[self.first..self.next]
    }

    /// The next edge of any line, left where it is.
    #[inline]
    pub fn peek(&mut self) -> Result<Edge, Stop> {
        self.look()?;
        match self.edges.get(self.next) {
            Some(&e) => Ok(e),
            None => Err(self.out()),
        }
    }

    /// Passes the next edge of any line.
    #[inline]
    #[allow(
        clippy::should_implement_trait,
        reason = "a cursor that waits is no iterator"
    )]
    pub fn next(&mut self) -> Result<Edge, Stop> {
        let e = self.peek()?;
        self.pass(e);
        Ok(e)
    }

    /// Finds the next edge `line` rises at.
    #[inline]
    pub fn rise(&mut self, line: u8) -> Result<Edge, Stop> {
        self.find_on(Some(line), |e| e.rose(line))
    }

    /// Finds the next edge `line` falls at.
    #[inline]
    pub fn fall(&mut self, line: u8) -> Result<Edge, Stop> {
        self.find_on(Some(line), |e| e.fell(line))
    }

    /// Finds the next edge `line` goes to `level` at, for a line whose sense is a setting.
    #[inline]
    pub fn turn(&mut self, line: u8, level: bool) -> Result<Edge, Stop> {
        self.find_on(Some(line), |e| e.changed(line) && e.after(line) == level)
    }

    /// Passes the next edge that `wanted` takes, and every one before it. Where this is the read's
    /// first wait, those before it are no part of the frame; and where the input ends first, the
    /// read is over, whatever it gives.
    ///
    /// `wanted` is `Sync` to keep a `Cell` out of it: which edges it's asked of, and how often,
    /// depends on the reads.
    #[inline]
    pub fn find(&mut self, wanted: impl Fn(&Edge) -> bool + Sync) -> Result<Edge, Stop> {
        self.find_on(None, wanted)
    }

    /// `find`, of an edge of `line` where it's one line's.
    #[inline]
    fn find_on(&mut self, line: Option<u8>, wanted: impl Fn(&Edge) -> bool) -> Result<Edge, Stop> {
        let begins = self.waits.stage.get() == Stage::Fresh;
        self.look()?;
        let from = self.next;
        let found = self.edges[from..].iter().position(wanted);
        // The last edge at hand is passed either way, for the levels after it.
        let to = found.map_or(self.edges.len(), |k| self.next + k + 1);
        if to > self.next {
            self.next = to - 1;
            if begins {
                self.first = self.next;
            }
            self.pass(self.edges[self.next]);
        }
        if begins {
            self.asked = None;
            if found.is_none() {
                (self.loose, self.first) = (true, self.next);
            }
        }
        match found {
            Some(_) => Ok(self.edges[self.next - 1]),
            None => {
                self.declared(line, (!begins).then_some(from));
                Err(self.out())
            }
        }
    }

    /// `line`'s level at tick `t`, after anything at it.
    #[inline]
    pub fn level_at(&mut self, line: u8, t: Tick) -> Result<bool, Stop> {
        self.look()?;
        if t < self.at {
            return Ok(self.level_then(line, t));
        }
        while let Some(&e) = self.edges.get(self.next)
            && e.at <= t
        {
            self.pass(e);
        }
        if t >= self.known {
            return Err(self.out());
        }
        self.at = t + 1;
        Ok(level(self.levels, line))
    }

    /// `line`'s level at a tick the cursor is past.
    #[cold]
    fn level_then(&self, line: u8, t: Tick) -> bool {
        let mut now = level(self.levels, line);
        for e in self.passed().iter().rev() {
            if e.at <= t {
                return now;
            }
            if e.changed(line) {
                now = e.before(line);
            }
        }
        if t < self.last_change(line, self.first) {
            self.waits.astray.set(true);
        }
        now
    }

    /// `line`'s next change from here and before tick `t`, left where it is; None once the line is
    /// read to `t` with none. A change at `t` itself is none before it, though [`level_at`] there takes
    /// it in: to hear of every change up to a sample at `t`, ask for `t + 1`.
    ///
    /// [`level_at`]: Self::level_at
    #[inline]
    pub fn change_before(&mut self, line: u8, t: Tick) -> Result<Option<Edge>, Stop> {
        self.look()?;
        let from = self.next;
        while let Some(&e) = self.edges.get(self.next)
            && e.at < t
        {
            if e.changed(line) {
                self.at = self.at.max(e.at);
                return Ok(Some(e));
            }
            self.pass(e);
        }
        self.declared(Some(line), Some(from));
        if t > self.known {
            return Err(self.out());
        }
        self.at = self.at.max(t);
        Ok(None)
    }

    /// Notes a wait for `line` that found no change of it, where that's none the decoder declares: it
    /// never has one. Asked only once nothing was found, so that a wait that finds an edge costs no
    /// more. `from` is the edge the wait began at, or None for a find that the read begins with: how
    /// far it came is how much input was at hand, and no part of the frame.
    #[inline]
    fn declared(&self, line: Option<u8>, from: Option<usize>) {
        if line.is_some_and(|l| usize::from(l) >= self.since.len()) {
            let at = from.map_or(self.began.at, |from| self.frame_to(from));
            // The first of them, whatever the read goes on to.
            let first = self.waits.undeclared.get().unwrap_or(at);
            self.waits.undeclared.set(Some(first));
        }
    }

    /// Notes a wait.
    #[inline]
    fn look(&mut self) -> Result<(), Stop> {
        match self.waits.stage.get() {
            Stage::Fresh => {
                self.waits.stage.set(Stage::Looked);
                self.origin = None;
            }
            Stage::Looked => {}
            Stage::Starved => return Err(Stop { cut: None }),
            Stage::Over => {
                self.waits.astray.set(true);
                return Err(Stop { cut: None });
            }
        }
        Ok(())
    }

    #[inline]
    fn pass(&mut self, e: Edge) {
        self.next += 1;
        self.levels = e.levels;
        self.at = match self.edges.get(self.next) {
            Some(n) if n.at == e.at => e.at,
            _ => e.at.saturating_add(1),
        };
    }

    /// The input at hand has run out.
    #[cold]
    fn out(&self) -> Stop {
        match self.cut {
            Some(_) => self.waits.ended.set(true),
            None => self.waits.stage.set(Stage::Starved),
        }
        let at = self.known;
        Stop {
            cut: self.cut.map(|by| Cut { at, by }),
        }
    }

    /// Begins the next read here.
    #[inline]
    pub(super) fn begin(&mut self) {
        pass_over(&self.edges[self.began.next..self.next], self.since);
        self.first = self.next;
        self.began = Place {
            next: self.next,
            at: self.at,
        };
        (self.asked, self.origin) = (None, None);
        self.waits.stage.set(Stage::Fresh);
        self.waits.ended.set(false);
    }

    pub(super) fn began(&self) -> Place {
        self.began
    }

    /// Whether the read has taken any input.
    #[inline]
    pub(super) fn moved(&self) -> bool {
        self.next != self.began.next || self.at != self.began.at
    }

    /// The last edge that frames before this one took, or where the input began.
    pub(super) fn last_taken(&self) -> Tick {
        (self.since.iter().map(Cell::get).max()).unwrap_or(self.began.at)
    }

    /// Where the frame begins.
    #[inline]
    pub(super) fn frame(&self) -> Tick {
        self.frame_to(self.next)
    }

    /// Where the frame begins, by the edges of it before `next`.
    #[inline]
    fn frame_to(&self, next: usize) -> Tick {
        match (self.asked, self.edges[self.first..next].first()) {
            (Some(t), _) => t,
            (_, Some(e)) => e.at,
            _ if self.loose => self.known,
            _ => self.began.at,
        }
    }

    /// Where the first edge that no frame took is, or `end` where there is none.
    pub(super) fn unfinished(&self, end: Tick) -> Tick {
        let first = self.passed().first().map(|e| e.at);
        self.asked.or(first).unwrap_or(end)
    }

    /// Where the frame, or any after it, may begin at the earliest. A frame that passes no edge
    /// leaves the last one taken for the next to begin at.
    pub(super) fn promise(&self) -> Tick {
        match self.loose || self.next > self.first {
            true => self.frame(),
            false => self.last_taken(),
        }
    }

    /// Where a read that gave no frame begins again, and whether it let go of any input to begin
    /// there.
    pub(super) fn again(&self) -> (Place, bool) {
        if self.loose {
            let place = Place {
                next: self.next,
                at: self.known,
            };
            return (place, true);
        }
        match self.edges[self.began.next..self.first].last() {
            Some(e) => {
                let place = Place {
                    next: self.first,
                    at: match self.edges.get(self.first) {
                        Some(n) if n.at == e.at => e.at,
                        _ => e.at.saturating_add(1),
                    },
                };
                (place, true)
            }
            None => (self.began, false),
        }
    }
}

/// Moves `since`, where each line last changed, over `edges`.
#[inline]
pub(super) fn pass_over(edges: &[Edge], since: &[Cell<Tick>]) {
    let mut left = match since.len() {
        0 => return,
        n => Levels::MAX >> (LINES_AT_MOST - n.min(LINES_AT_MOST)),
    };
    for e in edges.iter().rev() {
        let mut now = e.changed & left;
        left &= !now;
        while now != 0 {
            since[now.trailing_zeros() as usize].set(e.at);
            now &= now - 1;
        }
        if left == 0 {
            break;
        }
    }
}
