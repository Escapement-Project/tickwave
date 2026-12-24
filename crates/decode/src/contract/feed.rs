//! A wire run and the input it reads. Everything that depends on how the host came by the input
//! stops here: how much of it is at hand, where a call ends, and where a checkpoint was taken.

use super::{
    Breach, Broke, Cut, Edge, Raw,
    out::Batch,
    run::{Answer, Input, STILL_AT_MOST, Stopped, WireRun},
    state,
    wire::{LINES_AT_MOST, Levels, Origin, pass_over},
};
use crate::output::{CutBy, Tick};
use serde::{Deserialize, Serialize};
use std::cell::Cell;

/// The most edges one frame holds.
const FRAME_HOLDS: usize = 1 << 16;
/// The edges a turn is filled to, where no frame needs more.
const FILL: usize = 256;
/// The calls in a row that may end full and take nothing: more than an honest run makes, whose frames
/// that take nothing are `STILL_AT_MOST` in a row.
const FULL_AT_MOST: u32 = 2 * STILL_AT_MOST;

/// A wire run with its input: stretches of it, each with every line known, one after another.
///
/// The host says where a stretch begins (`begin`), what changes in it (`change`), how far it is
/// known (`known`) and why it ends (`end`), and after each calls `step` until it wants more.
pub struct Feed {
    run: Box<dyn WireRun>,
    lines: usize,
    stage: Stage,
    /// The edges given, those from `from` on taken by no frame yet, and the levels after the last.
    edges: Vec<Edge>,
    from: usize,
    last: Levels,
    stands: Stands,
    known: Tick,
    end: Option<CutBy>,
    /// Whether the stretch about to begin has what its first tick changed in its levels.
    changed: bool,
    /// Where the frame under way is cut, needing more edges than it may hold.
    dense: Option<Tick>,
    /// Edges to come that frames took before the checkpoint this was restored from.
    again: u32,
    /// Where an item still to come may start, at the earliest.
    floor: Tick,
    full: u32,
    want: usize,
    fill: usize,
    frame_holds: usize,
    broke: Option<Broke>,
}

/// Where the frames so far left the input, which a checkpoint holds.
#[derive(Debug, Serialize, Deserialize)]
struct Stands {
    at: Tick,
    /// The edges they took at that very tick, more of which are still to come.
    there: u32,
    levels: Raw,
    since: Vec<Tick>,
    origin: Option<Origin>,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    /// Before a stretch, or after one.
    Between,
    Begins,
    Reads,
    /// It has read what is at hand.
    Wants,
    Cuts {
        from: Tick,
        clear: Tick,
    },
}

/// What a step came to. The batch it was given holds what the decoder emitted in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// It has read all it can of the input at hand.
    Wants,
    /// It took some frames, and so many edges. No item still to come starts before `floor`.
    Reads { floor: Tick, taken: usize },
    /// The input ended. The first of it that made nothing began at `clear`.
    Cuts { cut: Cut, clear: Tick },
    /// Known input begins at `at`: a stretch's start, or where the one before was cut as too dense.
    Begins { at: Tick },
}

impl Feed {
    /// `run` over so many lines, no more than [`LINES_AT_MOST`](super::LINES_AT_MOST).
    pub fn new(run: Box<dyn WireRun>, lines: usize) -> Self {
        Self {
            run,
            lines: lines.min(LINES_AT_MOST),
            stage: Stage::Between,
            edges: vec![],
            from: 0,
            last: 0,
            stands: Stands {
                at: 0,
                there: 0,
                levels: Raw(0),
                since: vec![],
                origin: None,
            },
            known: 0,
            end: None,
            changed: false,
            dense: None,
            again: 0,
            floor: Tick::MIN,
            full: 0,
            want: FILL,
            fill: FILL,
            frame_holds: FRAME_HOLDS,
            broke: None,
        }
    }

    /// Turns of so many edges, and frames of so many at the most.
    #[cfg(test)]
    pub(super) fn limit(&mut self, fill: usize, frame_holds: usize) {
        (self.fill, self.want, self.frame_holds) = (fill, fill, frame_holds);
    }

    /// A stretch of known input begins at `at`, once the one before has ended. The lines are at
    /// `levels`, the first in the lowest bit.
    pub fn begin(&mut self, at: Tick, levels: u64) {
        self.edges.clear();
        (self.from, self.end, self.dense) = (0, None, None);
        self.known = at;
        self.stand(at, levels);
        self.last = levels;
    }

    /// As `begin`, with the levels after what changes at `at`, none of which is given.
    pub fn begin_changed(&mut self, at: Tick, levels: u64) {
        self.begin(at, levels);
        self.changed = true;
    }

    /// The run begins at `at` in a gap, or at the input's end: it's told of that before any stretch
    /// begins.
    pub fn begin_cut(&mut self, at: Tick, by: CutBy) {
        self.begin(at, 0);
        self.end = Some(by);
        self.stage = Stage::Cuts {
            from: at,
            clear: at,
        };
    }

    /// `line`'s level after the last change given.
    pub fn high(&self, line: u8) -> bool {
        self.last.unbounded_shr(line.into()) & 1 == 1
    }

    /// How far its frames took the input, which goes on from there after a checkpoint.
    pub fn at(&self) -> Tick {
        self.stands.at
    }

    fn stand(&mut self, at: Tick, levels: Levels) {
        self.stands = Stands {
            at,
            there: 0,
            levels: Raw(levels),
            since: vec![at; self.lines],
            origin: None,
        };
        (self.stage, self.again, self.full) = (Stage::Begins, 0, 0);
        (self.want, self.changed) = (self.fill, false);
    }

    /// Each change is a tick, a line and its level from there. A tick's come line by line, the
    /// lowest first, each line's in the order it made them.
    #[inline]
    pub fn changes(&mut self, changes: impl IntoIterator<Item = (Tick, u8, bool)>) {
        // One more change of the last edge's tick may be the next call's.
        let last = Edge {
            at: Tick::MIN,
            levels: self.last,
            changed: 0,
        };
        let mut e = self.edges.pop().unwrap_or(last);
        for (at, line, level) in changes {
            if usize::from(line) >= self.lines {
                continue;
            }
            let bit: Levels = 1 << line;
            if e.at != at || e.changed & bit != 0 {
                if e.changed != 0 {
                    self.edges.push(e);
                }
                (e.at, e.changed) = (at, 0);
            }
            e.changed |= bit;
            e.levels = e.levels & !bit | Levels::from(level) << line;
        }
        self.last = e.levels;
        if e.changed != 0 {
            self.edges.push(e);
        }
    }

    /// Every change before `to` has been given, and none at or after it.
    pub fn known(&mut self, to: Tick) {
        self.known = self.known.max(to);
        self.goes_on();
    }

    /// The stretch ends where it is known to.
    pub fn end(&mut self, by: CutBy) {
        self.end = Some(by);
        self.goes_on();
    }

    fn goes_on(&mut self) {
        if let Stage::Wants = self.stage {
            self.stage = Stage::Reads;
        }
    }

    /// Where its input goes on from, and about how many edges of it to give next. More costs
    /// nothing but memory, and fewer time: a frame longer than what's at hand is read again.
    pub fn wants(&self) -> (Tick, usize) {
        let room = (self.frame_holds + 1).saturating_sub(self.edges.len() - self.from);
        (self.known, self.want.min(room).max(1))
    }

    /// Does the next thing there is to do with the input at hand. Once the decoder has broken a
    /// rule it does no more, and `out` holds what came before.
    pub fn step(&mut self, out: &mut Batch) -> Result<Step, Broke> {
        out.clear();
        if let Some(why) = self.broke {
            return Err(why);
        }
        let step = match self.stage {
            Stage::Between | Stage::Wants => Ok(Step::Wants),
            Stage::Begins => self.begins(out),
            Stage::Reads => self.reads(out),
            Stage::Cuts { from, clear } => self.cuts(from, clear, out),
        };
        if step.is_err_and(|broke| broke.why == Breach::Lied) {
            out.clear();
        }
        self.broke = step.err();
        step
    }

    fn begins(&mut self, out: &mut Batch) -> Result<Step, Broke> {
        let at = self.stands.at;
        self.run.begin(at, out)?;
        self.floor = self.floor.max(at);
        if std::mem::take(&mut self.changed) {
            // So a checkpoint here doesn't read the tick again.
            self.stands.at = at + 1;
            self.known = self.known.max(at + 1);
        }
        self.stage = Stage::Reads;
        Ok(Step::Begins { at })
    }

    fn reads(&mut self, out: &mut Batch) -> Result<Step, Broke> {
        // A run restored inside a tick is given the whole of it again.
        if self.again > 0 && self.known > self.stands.at {
            let taken = self.edges.iter().take(self.again as usize);
            self.from += taken.take_while(|e| e.at == self.stands.at).count();
            self.again = 0;
        }
        let rest = &self.edges[self.from..];
        // Counted from the frame's first edge, and a tick's edges come together.
        let over = (self.dense).or_else(|| rest.get(self.frame_holds).map(|e| e.at));
        let (shown, known, cut) = match over {
            Some(t) => (
                rest.partition_point(|e| e.at < t),
                t,
                self.dense.map(|_| CutBy::TooDense),
            ),
            None => (rest.len(), self.known, self.end),
        };
        let shown = &rest[..shown];
        let input = Input {
            edges: shown,
            levels: self.stands.levels.0,
            since: &self.stands.since,
            at: self.stands.at,
            known,
            cut,
            origin: self.stands.origin.as_ref(),
        };
        let answer = self.run.read(&input, out);
        let stood = self.stands.at;
        if !self.stands.take(shown, known, cut, self.floor, &answer) {
            return Err(self.lied());
        }
        self.from += answer.taken;
        self.full = match answer.stop {
            Stopped::Full if answer.taken == 0 && answer.at == stood => self.full + 1,
            _ => 0,
        };
        if self.full > FULL_AT_MOST {
            return Err(self.lied());
        }
        self.floor = self.floor.max(answer.floor);
        match answer.stop {
            Stopped::Full => {}
            // It has been shown as much as one frame may hold, and needs more.
            Stopped::More if answer.taken == 0 && over.is_some() => self.dense = over,
            Stopped::More if over.is_some() => {}
            Stopped::More => {
                self.edges.drain(..self.from);
                self.from = 0;
                // With twice the input each time, reading a frame again from its start costs at most
                // as much again as reading it once.
                self.want = match answer.taken {
                    0 => self.fill.max(2 * self.edges.len()),
                    _ => self.fill,
                };
                self.stage = Stage::Wants;
            }
            Stopped::Cut { from, clear } => self.stage = Stage::Cuts { from, clear },
            Stopped::Broke(broke) => return Err(broke),
        }
        Ok(Step::Reads {
            floor: self.floor,
            taken: answer.taken,
        })
    }

    fn lied(&self) -> Broke {
        Broke {
            at: self.stands.at,
            why: Breach::Lied,
        }
    }

    fn cuts(&mut self, from: Tick, clear: Tick, out: &mut Batch) -> Result<Step, Broke> {
        let (at, by) = match (self.dense, self.end) {
            (Some(at), _) => (at, CutBy::TooDense),
            (None, by) => (self.known, by.unwrap_or(CutBy::Gap)),
        };
        let cut = Cut { at, by };
        let unread = self.run.cut(cut, from, out)?;
        if unread.is_some_and(|t| t < self.floor) {
            return Err(self.lied());
        }
        let clear = unread.map_or(clear, |t| t.min(clear));
        match self.dense.take() {
            Some(at) => self.goes_on_after(at),
            None => self.stage = Stage::Between,
        }
        Ok(Step::Cuts { cut, clear })
    }

    /// Nothing is lost but the frame: a stretch begins where it was cut. A tick that holds more
    /// edges than a frame may by itself is passed over whole.
    fn goes_on_after(&mut self, at: Tick) {
        let rest = &self.edges[self.from..];
        let before = rest.partition_point(|e| e.at < at);
        let there = rest[before..].iter().take_while(|e| e.at == at).count();
        let (skipped, at) = match there > self.frame_holds {
            true => (before + there, at + 1),
            false => (before, at),
        };
        let levels = (rest[..skipped].last()).map_or(self.stands.levels.0, |e| e.levels);
        self.from += skipped;
        self.stand(at, levels);
    }

    /// Appends a checkpoint's bytes: where the input stands, then the run's. It holds none of the
    /// edges at hand, so the input is to be given again from where `load` says. Only between steps
    /// that want more is there one to take.
    pub fn save(&self, out: &mut Vec<u8>) -> Result<(), String> {
        let stands = match self.stage {
            Stage::Between => None,
            Stage::Wants => Some(&self.stands),
            _ => return Err("it has input still to read".into()),
        };
        state::write(&stands, out)?;
        self.run.save(out)
    }

    /// Goes back, or on, to a checkpoint. Gives the tick to give its input again from, whole, or
    /// None where a stretch is to begin. Where the bytes are none of its decoder's, it's left as it
    /// was.
    pub fn load(&mut self, bytes: &[u8]) -> Result<Option<Tick>, String> {
        let (stands, run) = state::read::<Option<Stands>>(bytes)?;
        if let Some(s) = &stands {
            let fits =
                |since: &[Tick]| since.len() == self.lines && since.iter().all(|&t| t <= s.at);
            if !fits(&s.since) || !s.origin.as_ref().is_none_or(|o| fits(&o.since)) {
                return Err("its lines aren't this decoder's".into());
            }
        }
        self.run.load(run)?;
        self.edges.clear();
        (self.from, self.end, self.dense, self.broke) = (0, None, None, None);
        (self.floor, self.full, self.want) = (Tick::MIN, 0, self.fill);
        let Some(s) = stands else {
            self.stage = Stage::Between;
            return Ok(None);
        };
        (self.known, self.again, self.last) = (s.at, s.there, s.levels.0);
        (self.stands, self.stage) = (s, Stage::Wants);
        Ok(Some(self.known))
    }
}

impl Stands {
    /// Moves on to where `a` left the edges shown. False where it answered for others.
    fn take(
        &mut self,
        shown: &[Edge],
        known: Tick,
        cut: Option<CutBy>,
        floor: Tick,
        a: &Answer,
    ) -> bool {
        let Some(taken) = shown.get(..a.taken) else {
            return false;
        };
        let last = taken.last().map_or(self.at, |e| e.at);
        let next = shown.get(a.taken).map_or(known, |e| e.at);
        let mut honest = (last..=next).contains(&a.at);
        honest &= match a.stop {
            Stopped::More => cut.is_none(),
            Stopped::Cut { from, clear } => {
                cut.is_some() && a.floor <= from && from <= clear && clear <= known
            }
            Stopped::Full | Stopped::Broke(_) => true,
        };
        honest &= matches!(a.stop, Stopped::Broke(_)) || (floor..=known).contains(&a.floor);
        honest &= a.lets_go.is_none_or(|n| n <= a.taken);
        if !honest {
            return false;
        }

        let since = Cell::from_mut(&mut self.since[..]).as_slice_of_cells();
        let levels = |n: usize| shown[..n].last().map_or(self.levels.0, |e| e.levels);
        let began = a.lets_go.unwrap_or(a.taken);
        pass_over(&shown[..began], since);
        if a.framed || self.origin.is_none() {
            self.origin = a.lets_go.map(|n| Origin {
                levels: Raw(levels(n)),
                since: since.iter().map(Cell::get).collect(),
            });
        }
        pass_over(&shown[began..a.taken], since);

        let there = taken.iter().rev().take_while(|e| e.at == a.at).count() as u32;
        self.there = match a.at == self.at {
            true => self.there.saturating_add(there),
            false => there,
        };
        (self.levels, self.at) = (Raw(levels(a.taken)), a.at);
        true
    }
}
