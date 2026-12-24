//! A wire decoder's input as `contract` has it, from windows of observations: stretches in which
//! every line is known, and what lies between them.

use super::{Observed, Window};
use crate::{
    contract::{
        Broke, Cut, Why,
        run::{Batch, Feed, Step, WireRun},
    },
    output::{Span, Tick},
};

/// About how many edges to read where no stretch is under way.
const FILL: usize = 256;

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
    /// Nothing is known of some line over this. The last thing that the decoder could not finish
    /// before it began at `clear`.
    Lost {
        span: Span,
        clear: Tick,
    },
    Begins {
        at: Tick,
    },
    /// The recording ends.
    Ends {
        end: Tick,
        clear: Tick,
    },
}

pub(super) struct Lines {
    feed: Feed,
    /// Out of a stretch, each line's level, None where it isn't known.
    levels: Vec<Option<bool>>,
    place: Place,
    /// What was read and not yet taken: the window, and the next of its observations.
    window: Window,
    next: usize,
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
    Lost {
        from: Tick,
        clear: Tick,
    },
    Ended,
}

fn change(e: &Observed) -> Option<(Tick, u8, bool)> {
    match *e {
        Observed::Edge { at, port, level } => Some((at, port, level)),
        _ => None,
    }
}

/// The levels as the feed has them, the first line's in the lowest bit.
fn levels(of: &[Option<bool>]) -> u64 {
    let level = |(line, l): (usize, &Option<bool>)| u64::from(*l == Some(true)) << line;
    of.iter().enumerate().map(level).sum()
}

/// Turns the lines of `levels` that are known as `changes` has them.
fn turn(levels: &mut [Option<bool>], changes: impl Iterator<Item = (Tick, u8, bool)>) {
    for (_, port, level) in changes {
        if let Some(l @ Some(_)) = levels.get_mut(usize::from(port)) {
            *l = Some(level);
        }
    }
}

impl Lines {
    /// `run`'s input from `from`. `bound` says which of its lines have a channel: any other reads
    /// low all through.
    pub fn new(run: Box<dyn WireRun>, bound: impl Iterator<Item = bool>, from: Tick) -> Self {
        let levels: Vec<Option<bool>> = bound.map(|b| (!b).then_some(false)).collect();
        Self {
            feed: Feed::new(run, levels.len()),
            levels,
            place: Place::Start(from),
            window: Window::default(),
            next: 0,
            reached: from,
            passed: None,
        }
    }

    /// Where the input goes on from, and about how many edges of it to read.
    pub fn wants(&self) -> (Tick, usize) {
        match self.place {
            Place::Known => self.feed.wants(),
            _ => (self.reached, FILL),
        }
    }

    /// How far the decoder took its input: where it's read on from after a checkpoint.
    pub fn taken(&self) -> Tick {
        match self.place {
            Place::Known => self.feed.at(),
            _ => {
                let next = self.window.events.get(self.next).and_then(Observed::at);
                next.unwrap_or(self.reached)
            }
        }
    }

    /// Takes in `w`, which begins where `wants` said, for `step` to give the decoder.
    pub fn read(&mut self, w: Window) {
        if self.place == Place::Ended {
            // The host reads no run past its end but one from a state that no run left. It ends
            // again where the input does.
            let from = self.reached;
            self.place = Place::Lost { from, clear: from };
        }
        self.reached = w.end.unwrap_or(w.upto);
        let started = |e: &Observed| matches!(e, Observed::Start { .. });
        self.next = w.events.partition_point(started);
        // In a stretch every line is known, but at its first tick a window says so only there.
        if self.place != Place::Known {
            for e in &w.events[..self.next] {
                if let Observed::Start { port, level } = *e
                    && let Some(l) = self.levels.get_mut(usize::from(port))
                {
                    *l = level;
                }
            }
        }
        self.window = w;
    }

    /// Does the next thing there is to do with what was read.
    pub fn step(&mut self, out: &mut Batch) -> Result<Fed, Broke> {
        out.clear();
        if let Some(span) = self.passed.take() {
            let clear = span.start;
            return Ok(Fed::Lost { span, clear });
        }
        loop {
            match self.feed.step(out)? {
                Step::Wants => {}
                Step::Reads { floor, taken } => return Ok(Fed::Reads { floor, taken }),
                Step::Begins { at } => return Ok(Fed::Begins { at }),
                Step::Cuts { cut, clear } => {
                    let on = self.feed.at();
                    if cut.why != Why::TooDense {
                        if self.place == Place::Known {
                            for (line, l) in (0..).zip(&mut self.levels) {
                                *l = Some(self.feed.high(line));
                            }
                        }
                        let from = cut.at;
                        self.place = Place::Lost { from, clear };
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
            && self.known()
            && self.window.end.is_none_or(|e| e > from)
        {
            self.begin(from);
            return None;
        }
        let end = self.window.end;
        let events = &self.window.events;
        let Some(at) = events.get(self.next).and_then(Observed::at) else {
            return self.window_ends();
        };
        if end == Some(at) {
            self.next = events.len();
            return None;
        }
        // Edges alone, as far as nothing else comes at their tick.
        if self.place == Place::Known {
            let rest = &events[self.next..];
            let edge = |e: &Observed| matches!(e, Observed::Edge { .. });
            let mut edges = rest.len();
            if let Some(k) = rest.iter().position(|e| !edge(e)) {
                let before = |e: &Observed| e.at() < rest[k].at();
                edges = rest[..k].partition_point(before);
            }
            self.feed.changes(rest[..edges].iter().filter_map(change));
            if edges > 0 {
                self.next += edges;
                return None;
            }
        }
        self.tick(at)
    }

    /// Takes the observations at tick `at`, some of which are no edge or in no stretch. The lines
    /// lost and found come first, whatever their order, and the edges there after them.
    fn tick(&mut self, at: Tick) -> Option<Fed> {
        let rest = &self.window.events[self.next..];
        let here = rest.iter().take_while(|e| e.at() == Some(at)).count();
        let events = &rest[..here];
        let lost = events.iter().any(|e| matches!(e, Observed::Unknown { .. }));
        if lost && self.place == Place::Known {
            // The stretch ends here. This tick is taken again once it has.
            self.feed.known(at);
            self.feed.end(Why::Gap);
            return None;
        }
        if self.place != Place::Known {
            for e in events {
                let (port, level) = match *e {
                    Observed::Unknown { port, .. } => (port, None),
                    Observed::Known { port, level, .. } => (port, Some(level)),
                    _ => continue,
                };
                if let Some(l) = self.levels.get_mut(usize::from(port)) {
                    *l = level;
                }
            }
            if self.levels.iter().all(Option::is_some) {
                // What was lost before here is told first, and this tick taken again.
                match self.place {
                    Place::Start(from) if from < at => {
                        self.feed.begin_cut(from, Why::Gap);
                        return None;
                    }
                    Place::Lost { from, clear } if from < at => {
                        self.place = Place::Lost {
                            from: at,
                            clear: at,
                        };
                        let span = Span {
                            start: from,
                            end: at,
                        };
                        return Some(Fed::Lost { span, clear });
                    }
                    _ => {}
                }
                // A line found here wasn't known just before, which an edge here would say it was.
                // So the stretch begins at the levels after them.
                if let Place::Lost { .. } = self.place {
                    turn(&mut self.levels, events.iter().filter_map(change));
                    self.feed.begin_changed(at, levels(&self.levels));
                    self.place = Place::Known;
                    self.next += here;
                    return None;
                }
                self.begin(at);
            }
        }
        let events = &self.window.events[self.next..][..here];
        let changes = events.iter().filter_map(change);
        match self.place {
            Place::Known => self.feed.changes(changes),
            _ => turn(&mut self.levels, changes),
        }
        self.next += here;
        None
    }

    fn known(&self) -> bool {
        self.levels.iter().all(Option::is_some)
    }

    fn begin(&mut self, at: Tick) {
        self.feed.begin(at, levels(&self.levels));
        self.place = Place::Known;
    }

    /// The window has no more observations: the feed knows its input as far as it goes, and then
    /// the recording's end if that's in it.
    fn window_ends(&mut self) -> Option<Fed> {
        let end = self.window.end;
        if self.place == Place::Known {
            let (known, _) = self.feed.wants();
            if end.is_none() && known >= self.reached {
                return Some(Fed::Wants);
            }
            self.feed.known(self.reached);
            if end.is_some() {
                self.feed.end(Why::RecordingEnd);
            }
            return None;
        }
        let Some(end) = end else {
            return Some(Fed::Wants);
        };
        match self.place {
            Place::Start(from) => {
                let why = match from < end {
                    true => Why::Gap,
                    false => Why::RecordingEnd,
                };
                self.feed.begin_cut(from, why);
                None
            }
            Place::Lost { from, clear } if from < end => {
                self.place = Place::Lost {
                    from: end,
                    clear: end,
                };
                let span = Span { start: from, end };
                Some(Fed::Lost { span, clear })
            }
            Place::Lost { clear, .. } => {
                self.place = Place::Ended;
                Some(Fed::Ends { end, clear })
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
        (self.window, self.next, self.passed) = (Window::default(), 0, None);
        Ok(())
    }
}
