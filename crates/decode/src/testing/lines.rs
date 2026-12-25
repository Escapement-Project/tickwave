//! Lines of the wire written in memory, as the host's input.

use crate::{
    host::{Binding, Source, SourceError, Window},
    output::{Span, Tick},
    schema::TickLength,
};

/// One line: its level from tick 0, its edges, and its gaps.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub initial: bool,
    /// In order.
    pub edges: Vec<Tick>,
    pub gaps: Vec<Span>,
}

impl Line {
    fn in_gap(&self, t: Tick) -> bool {
        self.gaps.iter().any(|g| g.start <= t && t < g.end)
    }

    fn found_at(&self, t: Tick) -> bool {
        self.gaps.iter().any(|g| g.end == t)
    }

    /// The level at tick `t`, after anything at it; None in a gap or before tick 0.
    pub fn level_at(&self, t: Tick) -> Option<bool> {
        if t < 0 || self.in_gap(t) {
            return None;
        }
        let n = self.edges.partition_point(|&e| e <= t);
        Some(self.initial ^ (n % 2 == 1))
    }
}

/// Lines served as windows on one timeline of nanoseconds that ends at `end`, a decoder's ports in
/// order. They tell of a tick's ports in order, or in reverse where `reversed`, which no decoder can
/// see. An edge at a gap's end is part of the level the gap ends at, as a recording has it
/// (FORMAT.md).
#[derive(Clone, Debug)]
pub struct Wires {
    pub lines: Vec<Line>,
    pub end: Tick,
    pub reversed: bool,
}

impl Wires {
    /// Makes `w` its window, with nothing of the ports `without`.
    fn read(&self, from: Tick, upto: Tick, most: usize, without: &[u8], w: &mut Window) {
        let read = |port| !without.contains(&port);
        let before = |(port, line): (u8, &Line)| {
            let level = line.level_at(from - 1).filter(|_| from - 1 < self.end);
            level.filter(|_| read(port))
        };
        w.begin(upto, (0..).zip(&self.lines).map(before));
        let mut points = vec![];
        for (port, line) in (0..).zip(&self.lines).filter(|&(port, _)| read(port)) {
            let inside = |t: Tick| from <= t && t < upto && t < self.end;
            if inside(0) && !line.in_gap(0) {
                points.push((0, port, 0, Some(line.initial)));
            }
            // Of one more tick than the window holds, for where it's cut.
            let (first, mut ticks, mut last) =
                (line.edges.partition_point(|&e| e < from), 0, from - 1);
            for (k, &e) in line.edges.iter().enumerate().skip(first) {
                if ticks > most || e >= upto {
                    break;
                }
                if inside(e) && !line.in_gap(e) && !line.found_at(e) && e > 0 {
                    ticks += usize::from(e > last);
                    last = e;
                    points.push((e, port, 1, Some(line.initial ^ (k % 2 == 0))));
                }
            }
            for g in &line.gaps {
                if inside(g.start) {
                    points.push((g.start, port, 2, None));
                }
                if inside(g.end) {
                    points.push((g.end, port, 0, line.level_at(g.end)));
                }
            }
            if from <= self.end && self.end < upto {
                points.push((self.end, port, 2, None));
            }
        }
        if self.reversed {
            points.sort_by_key(|&(at, port, what, _)| (at, std::cmp::Reverse(port), what));
        } else {
            points.sort_by_key(|&(at, port, what, _)| (at, port, what));
        }
        if let Some(t) = cut_at(&points, |p| p.0, most) {
            points.retain(|p| p.0 < t);
            w.upto = t;
        }
        for (at, port, what, level) in points {
            match (what, level) {
                (0, Some(level)) => w.found(at, port, level),
                (1, Some(level)) => w.change(at, port, level),
                _ => w.lost(at, port),
            }
        }
        w.end = (self.end < w.upto).then_some(self.end);
    }
}

impl Source for Wires {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.read(from, upto, most, &[], w);
        Ok(())
    }
    fn binding(&self) -> Binding {
        // Each line's edges after their count.
        let lines = (self.lines.iter()).flat_map(|l| {
            [l.edges.len() as u64]
                .into_iter()
                .chain(l.edges.iter().map(|&e| e as u64))
        });
        Binding::new([self.end as u64].into_iter().chain(lines))
    }
    fn ports(&self) -> Vec<bool> {
        vec![true; self.lines.len()]
    }
    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }

    fn tick(&self) -> Option<TickLength> {
        Some(NS)
    }
}

/// A tick of a nanosecond.
pub const NS: TickLength = TickLength {
    num: 1,
    den: 1_000_000_000,
};

/// `of`, at most `most` ticks a read of those at which something happens. Where a decoder's input
/// runs out is then where a test wants it, whatever the host asks for.
#[derive(Clone, Debug)]
pub struct Few<S> {
    pub of: S,
    pub most: usize,
}

impl<S: Source + Clone + 'static> Source for Few<S> {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.of.window(from, upto, most.min(self.most), w)
    }
    fn binding(&self) -> Binding {
        self.of.binding()
    }
    fn ports(&self) -> Vec<bool> {
        self.of.ports()
    }
    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
    fn tick(&self) -> Option<TickLength> {
        self.of.tick()
    }
}

/// `wires` with `ports` left without a channel: their lines are not read.
#[derive(Clone, Debug)]
pub struct Without {
    pub wires: Wires,
    pub ports: Vec<u8>,
}

impl Source for Without {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.wires.read(from, upto, most, &self.ports, w);
        Ok(())
    }
    fn binding(&self) -> Binding {
        let wires = self.wires.binding();
        let count = self.ports.len() as u64;
        let ports = [count]
            .into_iter()
            .chain(self.ports.iter().map(|&p| p.into()));
        Binding::new(ports.chain(wires.words().iter().copied()))
    }
    fn ports(&self) -> Vec<bool> {
        (0..self.wires.lines.len())
            .map(|p| !self.ports.iter().any(|&w| usize::from(w) == p))
            .collect()
    }
    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
    fn tick(&self) -> Option<TickLength> {
        Some(NS)
    }
}

/// Where a window of `points`, sorted by tick, ends to hold at most `most` ticks of them and at
/// least one: at the first tick past them, or None where all fit.
fn cut_at<T>(points: &[T], tick: impl Fn(&T) -> Tick, most: usize) -> Option<Tick> {
    let (mut ticks, mut last) = (0, None);
    for t in points.iter().map(tick) {
        if last != Some(t) {
            if ticks == most.max(1) {
                return Some(t);
            }
            ticks += 1;
            last = Some(t);
        }
    }
    None
}
