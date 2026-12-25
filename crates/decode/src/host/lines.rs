//! A wire decoder's input from its source's windows: stretches in which every line is known, and what
//! lies between them.

use super::{
    steady::Steady,
    window::{Known, Seam, Window},
};
use crate::{
    contract::{
        Broke, Cut, LINES_AT_MOST, Levels,
        run::{Batch, FILL, Feed, Step, WireRun},
    },
    output::{CutBy, Span, Tick},
};

/// What a wire run's input came to, in the order it did. Each comes with what the decoder emitted.
#[derive(Clone, Copy, Debug)]
pub(super) enum Fed {
    /// It has taken all it can of what was read.
    Wants,
    Reads {
        floor: Tick,
        taken: usize,
    },
    Cuts {
        cut: Cut,
        clear: Tick,
    },
    /// Nothing is known of some line over this.
    Lost(Span),
    Begins {
        at: Tick,
    },
    /// The recording ends here.
    Ends(Tick),
}

pub(super) struct Lines {
    feed: Feed,
    /// What keeps short pulses from it, where any are to be.
    steady: Option<Steady>,
    /// The lines that have a channel. Any other reads low all through.
    bound: Levels,
    /// The lines known, out of a stretch. In one it says nothing: the feed has their levels.
    known: Known,
    place: Place,
    /// What was read and not yet taken: the window, and the next of its edges and of its seams.
    window: Window,
    edge: usize,
    seam: usize,
    /// How far the input is read.
    reached: Tick,
    /// Input passed over whole, of a tick with more edges than a frame may hold.
    passed: Option<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Place {
    /// Before anything is seen of a run from here.
    Start(Tick),
    /// In a stretch, which the feed has.
    Known,
    /// Out of one since here.
    Lost(Tick),
    Ended,
}

impl Lines {
    /// `run`'s input from `from`. `bound` says which of its lines have a channel, and `least` how
    /// long a pulse on one is at least, for the run to be given it.
    pub fn new(run: Box<dyn WireRun>, bound: &[bool], least: Tick, from: Tick) -> Self {
        let line = |(line, &b)| Levels::from(b) << line;
        Self {
            feed: Feed::new(run, bound.len()),
            steady: Steady::new(least),
            bound: (0..LINES_AT_MOST).zip(bound).map(line).sum(),
            known: Known::default(),
            place: Place::Start(from),
            window: Window::default(),
            edge: 0,
            seam: 0,
            reached: from,
            passed: None,
        }
    }

    /// Where the input goes on from, and about how many edges of it to read.
    pub fn wants(&self) -> (Tick, usize) {
        match self.place {
            Place::Known => (self.reached, self.feed.wants().1),
            _ => (self.reached, FILL),
        }
    }

    /// How far the decoder took its input: where it's read on from after a checkpoint.
    pub fn taken(&self) -> Tick {
        match self.place {
            Place::Known => self.feed.at(),
            // The edges before the next seam are taken with whatever came before them.
            _ => {
                let seam = self.window.seams.get(self.seam);
                seam.map_or(self.reached, |s| s.at)
            }
        }
    }

    /// The window to read the next of its input into, empty: `take` has it back. Only with nothing
    /// left of the last.
    pub fn lend(&mut self) -> Window {
        (self.edge, self.seam) = (0, 0);
        let (from, _) = self.wants();
        self.window.begin(from, []);
        std::mem::take(&mut self.window)
    }

    /// Takes back the window lent. Where it's `read`, from where `wants` said, `step` gives it to
    /// the decoder; else the input stands where it did.
    pub fn take(&mut self, w: Window, read: bool) {
        let (from, _) = self.wants();
        self.window = w;
        let w = &mut self.window;
        if !read {
            // A checkpoint may be taken before the next read.
            return w.begin(from, []);
        }
        w.clip(from);
        w.only(self.bound);
        if self.place == Place::Ended {
            // The host reads no run past its end but one from a state that no run left. It ends
            // again where the input does.
            self.place = Place::Lost(self.reached);
        }
        self.reached = w.end.unwrap_or(w.upto);
        self.known = w.starts;
    }

    /// Does the next thing there is to do with what was read.
    pub fn step(&mut self, out: &mut Batch) -> Result<Fed, Broke> {
        out.clear();
        if let Some(span) = self.passed.take() {
            return Ok(Fed::Lost(span));
        }
        loop {
            match self.feed.step(out)? {
                Step::Wants => {}
                Step::Reads { floor, taken } => return Ok(Fed::Reads { floor, taken }),
                Step::Begins { at } => return Ok(Fed::Begins { at }),
                Step::Cuts { cut, clear } => {
                    let on = self.feed.at();
                    if cut.by != CutBy::TooDense {
                        if self.place == Place::Known {
                            self.known = Known {
                                ports: self.bound,
                                levels: self.feed.levels(),
                            };
                        }
                        self.place = Place::Lost(cut.at);
                    } else if on > cut.at {
                        self.passed = Some(Span {
                            start: cut.at,
                            end: on,
                        });
                    }
                    return Ok(Fed::Cuts { cut, clear });
                }
            }
            if let Some(fed) = self.go_on() {
                return Ok(fed);
            }
        }
    }

    /// Goes on along the window to what the feed can take, or to what it can't be told.
    fn go_on(&mut self) -> Option<Fed> {
        if let Place::Start(from) = self.place
            && self.all_known()
            && self.window.end.is_none_or(|e| e > from)
        {
            self.begin(from);
            return None;
        }
        let seam = self.window.seams.get(self.seam).copied();
        let rest = &self.window.edges[self.edge..];
        // The edges at the seam's own tick come after it.
        let before = seam.map_or(rest.len(), |s| rest.partition_point(|e| e.at < s.at));
        if let Some(steady) = &mut self.steady
            && self.place == Place::Known
        {
            steady.edges(&rest[..before], &mut self.feed);
            self.edge += before;
        } else if self.place == Place::Known && before == self.window.edges.len() {
            self.feed.take(&mut self.window.edges);
        } else if let Some(last) = rest[..before].last() {
            match self.place {
                Place::Known => self.feed.edges(&rest[..before]),
                _ => self.known.levels = last.levels,
            }
            self.edge += before;
        }
        match seam {
            Some(seam) => self.at_seam(seam),
            None => self.window_ends(),
        }
    }

    /// Takes the lines lost and found at a tick, with every edge before it taken.
    fn at_seam(&mut self, s: Seam) -> Option<Fed> {
        if self.place == Place::Known {
            if s.lost == 0 {
                self.seam += 1;
            } else {
                // The stretch ends here. The seam is taken again once it has.
                self.ends(s.at, CutBy::Gap);
            }
            return None;
        }
        let Known { ports, levels } = &mut self.known;
        *ports = *ports & !s.lost | s.found.ports;
        *levels = *levels & !(s.lost | s.found.ports) | s.found.levels;
        if self.all_known() {
            // What was lost before here is told first, and the seam taken again.
            match self.place {
                Place::Start(from) if from < s.at => {
                    self.feed.begin_cut(from, CutBy::Gap);
                    return None;
                }
                Place::Lost(from) if from < s.at => {
                    self.place = Place::Lost(s.at);
                    return Some(Fed::Lost(Span {
                        start: from,
                        end: s.at,
                    }));
                }
                // A line found here wasn't known just before, which an edge here would say it was.
                // So the stretch begins at the levels after them.
                Place::Lost(_) => {
                    let rest = &self.window.edges[self.edge..];
                    let here = rest.partition_point(|e| e.at == s.at);
                    let levels = rest[..here].last().map_or(self.known.levels, |e| e.levels);
                    self.edge += here;
                    self.feed.begin_changed(s.at, levels);
                    if let Some(steady) = &mut self.steady {
                        steady.stand(s.at, levels);
                    }
                    self.place = Place::Known;
                }
                // A run that starts here is given them.
                _ => self.begin(s.at),
            }
        }
        self.seam += 1;
        None
    }

    fn all_known(&self) -> bool {
        self.bound & !self.known.ports == 0
    }

    fn begin(&mut self, at: Tick) {
        self.feed.begin(at, self.known.levels);
        if let Some(steady) = &mut self.steady {
            steady.stand(at, self.known.levels);
        }
        self.place = Place::Known;
    }

    /// The stretch ends at `at`, every edge before there given.
    fn ends(&mut self, at: Tick, by: CutBy) {
        match &mut self.steady {
            Some(steady) => steady.end(at, by, &mut self.feed),
            None => {
                self.feed.known(at);
                self.feed.end(by);
            }
        }
    }

    /// The window has nothing more: the feed knows its input as far as it goes, and then
    /// the recording's end if that's in it.
    fn window_ends(&mut self) -> Option<Fed> {
        let end = self.window.end;
        if self.place == Place::Known {
            let known = (self.steady.as_ref()).map_or_else(|| self.feed.wants().0, Steady::known);
            match &mut self.steady {
                _ if end.is_some() => self.ends(self.reached, CutBy::RecordingEnd),
                _ if known >= self.reached => return Some(Fed::Wants),
                Some(steady) => steady.knows(self.reached, &mut self.feed),
                None => self.feed.known(self.reached),
            }
            return None;
        }
        let Some(end) = end else {
            return Some(Fed::Wants);
        };
        match self.place {
            Place::Start(from) => {
                let why = match from < end {
                    true => CutBy::Gap,
                    false => CutBy::RecordingEnd,
                };
                self.feed.begin_cut(from, why);
                None
            }
            Place::Lost(from) if from < end => {
                self.place = Place::Lost(end);
                Some(Fed::Lost(Span { start: from, end }))
            }
            Place::Lost(_) => {
                self.place = Place::Ended;
                Some(Fed::Ends(end))
            }
            Place::Known | Place::Ended => Some(Fed::Wants),
        }
    }

    /// Appends where the input stands and the run's state, for `load`. Only with nothing left of
    /// what was read.
    pub fn save(&self, out: &mut Vec<u8>) -> Result<(), String> {
        let stands = (self.place, self.taken());
        crate::contract::write(&stands, out)?;
        self.feed.save(out)
    }

    pub fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
        let ((place, reached), feed) = crate::contract::read(bytes)?;
        let on = self.feed.load(feed)?;
        if on != (place == Place::Known).then_some(reached) {
            return Err("its input stands in two places".into());
        }
        (self.place, self.reached) = (place, reached);
        if let Some(steady) = &mut self.steady {
            steady.stand(reached, self.feed.levels());
        }
        (self.window, self.edge, self.seam) = (Window::default(), 0, 0);
        self.passed = None;
        Ok(())
    }
}
