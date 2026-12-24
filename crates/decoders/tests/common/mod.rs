//! Synthetic wires for the decoders' tests: lines with edges and gaps served as windows, and an
//! SWD encoder.

#![allow(dead_code)]

#[path = "../../examples/check/rows.rs"]
mod rows;

pub mod cjtag_wire;
pub mod jtag_wire;
pub mod uart_wire;

use escapement_tickwave_decode::contract::run::Makes;
use escapement_tickwave_decode::{
    AnalysisId, Bound, Decoder, Definition, Exchange, Factory, Host, InputSpec, Observed, Pause,
    Restorer, Setting, Source, SourceError, Span, Tick, Window, name,
};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// One line: its level from tick 0, its edges, and its gaps.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub initial: bool,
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

/// Lines served as windows on one timeline that ends at `end`. Observations at one tick come in
/// port order, or in reverse where `reversed`, since a decoder may rely on neither. An edge at a
/// gap's end is part of the level the gap ends at, as a recording has it (FORMAT.md).
#[derive(Clone, Debug)]
pub struct Wires {
    pub lines: Vec<Line>,
    pub end: Tick,
    pub reversed: bool,
}

impl Source for Wires {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        cancel: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        if cancel.load(Relaxed) {
            return Ok(None);
        }
        let mut w = Window::new(from, upto);
        let mut points = vec![];
        for (port, line) in self.lines.iter().enumerate() {
            let port = port as u8;
            w.events.push(Observed::Start {
                port,
                level: line.level_at(from - 1).filter(|_| from - 1 < self.end),
            });
            let inside = |t: Tick| from <= t && t < upto && t < self.end;
            if inside(0) && !line.in_gap(0) {
                points.push((0, port, 0, Some(line.initial)));
            }
            for &e in &line.edges {
                if inside(e) && !line.in_gap(e) && !line.found_at(e) && e > 0 {
                    points.push((e, port, 1, line.level_at(e)));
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
            w.events.push(match (what, level) {
                (0, Some(level)) => Observed::Known { at, port, level },
                (1, Some(level)) => Observed::Edge { at, port, level },
                _ => Observed::Unknown { at, port },
            });
        }
        w.end = (self.end < w.upto).then_some(self.end);
        Ok(Some(w))
    }
    fn binding(&self) -> escapement_tickwave_decode::Binding {
        // Each line's edges after their count.
        let lines = (self.lines.iter()).flat_map(|l| {
            [l.edges.len() as u64]
                .into_iter()
                .chain(l.edges.iter().map(|&e| e as u64))
        });
        escapement_tickwave_decode::Binding::new([self.end as u64].into_iter().chain(lines))
    }
    fn ports(&self) -> Vec<bool> {
        vec![true; self.lines.len()]
    }
    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
    /// The tests' ticks are nanoseconds.
    fn tick(&self) -> Option<escapement_tickwave_decode::TickLength> {
        Some(NS)
    }
}

/// A tick of a nanosecond.
pub const NS: escapement_tickwave_decode::TickLength = escapement_tickwave_decode::TickLength {
    num: 1,
    den: 1_000_000_000,
};

/// `of`, at most `most` ticks of its observations a read: where a decoder's input runs out is then
/// where a test wants it, whatever the host asks for.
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
        cancel: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        self.of.window(from, upto, most.min(self.most), cancel)
    }
    fn binding(&self) -> escapement_tickwave_decode::Binding {
        self.of.binding()
    }
    fn ports(&self) -> Vec<bool> {
        self.of.ports()
    }
    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
    fn tick(&self) -> Option<escapement_tickwave_decode::TickLength> {
        self.of.tick()
    }
}

/// `wires` with port `port` left without a channel: its line is not read.
#[derive(Clone, Debug)]
pub struct Without {
    pub wires: Wires,
    pub port: u8,
}

impl Source for Without {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        cancel: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        let Some(mut w) = self.wires.window(from, upto, most, cancel)? else {
            return Ok(None);
        };
        w.events.retain(|e| {
            let (Observed::Start { port, .. }
            | Observed::Edge { port, .. }
            | Observed::Known { port, .. }
            | Observed::Unknown { port, .. }) = *e
            else {
                return true;
            };
            port != self.port
        });
        Ok(Some(w))
    }
    fn binding(&self) -> escapement_tickwave_decode::Binding {
        let wires = self.wires.binding();
        escapement_tickwave_decode::Binding::new(
            [u64::from(self.port)]
                .into_iter()
                .chain(wires.words().iter().copied()),
        )
    }
    fn ports(&self) -> Vec<bool> {
        (0..self.wires.lines.len())
            .map(|p| p != usize::from(self.port))
            .collect()
    }
    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
    fn tick(&self) -> Option<escapement_tickwave_decode::TickLength> {
        Some(NS)
    }
}

/// Where a window of `points`, sorted by tick, ends to hold at most `most` ticks of them and at
/// least one: at the first tick past them, or None where all fit.
pub fn cut_at<T>(points: &[T], tick: impl Fn(&T) -> Tick, most: usize) -> Option<Tick> {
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

/// An SWD transfer to encode.
#[derive(Clone, Copy, Debug)]
pub struct T {
    pub ap: bool,
    pub read: bool,
    pub addr: u8,
    /// 1 OK, 2 WAIT, 4 FAULT.
    pub ack: u8,
    pub data: u32,
}

pub fn dp_write(addr: u8, data: u32) -> T {
    T {
        ap: false,
        read: false,
        addr,
        ack: 1,
        data,
    }
}
pub fn dp_read(addr: u8, data: u32) -> T {
    T {
        ap: false,
        read: true,
        addr,
        ack: 1,
        data,
    }
}
pub fn ap_write(addr: u8, data: u32) -> T {
    T {
        ap: true,
        read: false,
        addr,
        ack: 1,
        data,
    }
}
pub fn ap_read(addr: u8, data: u32) -> T {
    T {
        ap: true,
        read: true,
        addr,
        ack: 1,
        data,
    }
}

/// The bits of each transfer, sampled one a clock: request, turnaround, acknowledge, and for OK
/// the data and its parity with the second turnaround where the direction says.
pub fn bits(transfers: &[T]) -> (Vec<bool>, Vec<usize>) {
    let mut out = vec![false; 8];
    let mut starts = vec![];
    for t in transfers {
        starts.push(out.len());
        let a2 = t.addr & 4 != 0;
        let a3 = t.addr & 8 != 0;
        let parity = t.ap ^ t.read ^ a2 ^ a3;
        out.extend([true, t.ap, t.read, a2, a3, parity, false, true]);
        out.push(true);
        out.extend((0..3).map(|k| t.ack >> k & 1 != 0));
        if t.ack == 1 {
            let data: Vec<bool> = (0..32).map(|k| t.data >> k & 1 != 0).collect();
            let p = t.data.count_ones() % 2 == 1;
            if !t.read {
                out.push(true);
            }
            out.extend(data);
            out.push(p);
            if t.read {
                out.push(true);
            }
        } else {
            out.push(true);
        }
        out.extend([false, false]);
    }
    out.extend([false; 8]);
    (out, starts)
}

/// SWCLK and SWDIO for `bits`, one bit every `period` ticks: SWDIO set at each fall, sampled at
/// each rise half a period later.
pub fn wires(bits: &[bool], period: Tick) -> Wires {
    let half = period / 2;
    let mut clock = Line::default();
    let mut data = Line::default();
    let mut level = false;
    for (k, &b) in bits.iter().enumerate() {
        let at = 10 + k as Tick * period;
        if b != level {
            data.edges.push(at);
            level = b;
        }
        clock.edges.push(at + half);
        clock.edges.push(at + period);
    }
    Wires {
        lines: vec![clock, data],
        end: 10 + bits.len() as Tick * period + period,
        reversed: false,
    }
}

/// The tick of bit `k`'s rise.
pub fn rise(k: usize, period: Tick) -> Tick {
    10 + k as Tick * period + period / 2
}

/// Asserts that every row of analysis `a`'s items holds no more at once than its lanes.
pub fn fits_its_rows(h: &Host, a: escapement_tickwave_decode::AnalysisId) {
    let schema = &h.definition(a).schema;
    let items = h.store(a).items().values();
    let spans = items.map(|i| (i.id.kind, i.start, i.end.unwrap_or(i.start)));
    for (row, (most, lanes)) in rows::most_at_once(schema, spans).into_iter().enumerate() {
        assert!(most <= lanes, "row {row}: {most} at once in {lanes} lanes");
    }
}

/// The states a `Swapping` decoder wrote, in the order it wrote them.
pub type Written = Arc<Mutex<Vec<Vec<u8>>>>;

/// A decoder that, at every `every`th turn, writes its decoder's state, makes a decoder from the
/// bytes and takes the turn with that one, once the new one writes the same bytes again. So a run
/// of it equals an unbroken run only where every state it wrote held all the decoder needed.
pub struct Swapping {
    inner: Box<dyn Decoder>,
    restorer: Arc<Restorer>,
    bound: Bound,
    every: usize,
    turns: usize,
    written: Written,
}

impl Decoder for Swapping {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        if self.turns.is_multiple_of(self.every) {
            let mut bytes = vec![];
            if self.inner.write_state(&mut bytes) {
                let restored =
                    (self.restorer)(&self.bound, &bytes).expect("a state it wrote restores");
                let mut again = vec![];
                assert!(
                    restored.write_state(&mut again),
                    "a restored decoder writes its state"
                );
                assert_eq!(again, bytes, "write, restore and write give the same bytes");
                self.inner = restored;
                self.written.lock().unwrap().push(bytes);
            }
        }
        self.turns += 1;
        self.inner.turn(ex)
    }
}

/// `factory`'s runs, each swapped for one `restorer` makes from its state every `every`th turn.
pub fn swapping(factory: Factory, restorer: Restorer, every: usize, written: &Written) -> Factory {
    let (restorer, written) = (Arc::new(restorer), written.clone());
    Box::new(move |b, local| {
        Box::new(Swapping {
            inner: factory(b, local),
            restorer: restorer.clone(),
            bound: b.clone(),
            every,
            turns: 0,
            written: written.clone(),
        })
    })
}

/// Adds a decoder on the contract to `h`, which keeps every item of it and can restore it from its
/// state's bytes.
pub fn add(
    h: &mut Host,
    id: &'static str,
    definition: Arc<Definition>,
    input: InputSpec,
    makes: Makes,
    settings: &[(&str, Setting)],
) -> AnalysisId {
    let keep = vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let added = h.add(name(id), definition, input, makes.factory, settings, keep);
    let a = added.unwrap();
    h.set_restorer(a, makes.restorer);
    a
}

/// `source` as a wire analysis's input, from `local` where one is given.
pub fn wire(source: impl Source + 'static, local: Option<Tick>) -> InputSpec {
    InputSpec::Wire {
        source: Box::new(source),
        local,
    }
}

/// Runs `h` to its end, and after every `every`th step puts the chain of `root` back from a
/// checkpoint of it, which makes each decoder on the contract again from its state's bytes. So it
/// equals an unbroken run only where every state held all its decoder needed. Gives the states
/// written, by the analyses' order in the chain.
///
/// A checkpoint holds none of the edges of a frame under way. So one is taken only where the
/// decoder has taken some since the last, or a source that gives a few at a time would never give a
/// whole frame.
pub fn run_restored(h: &mut Host, root: AnalysisId, every: usize) -> Vec<Vec<Vec<u8>>> {
    let mut written: Vec<Vec<Vec<u8>>> = vec![];
    let (mut steps, mut last) = (0, Tick::MIN);
    while h.step().unwrap() {
        steps += 1;
        if steps % every != 0 || h.finished(root).is_some() || h.consumed(root) == last {
            continue;
        }
        last = h.consumed(root);
        let (.., state) = h.checkpoint_data(root).unwrap();
        written.resize(state.analyses.len(), vec![]);
        for (to, a) in written.iter_mut().zip(&state.analyses) {
            to.push(a.decoder.clone());
        }
        let cut = h.checkpoint(root).unwrap();
        h.restore(&cut).unwrap();
    }
    written
}

/// Each of a few of `written` cut short, and with a byte past its end, is refused; with one byte
/// changed it restores or is refused, and a decoder it restores writes a state. None of it
/// panics. A long state is cut at its first 256 lengths and its last, and every few between, and
/// changed at about 512 places.
pub fn refuses_broken_states(restorer: &Restorer, bound: &Bound, written: &[Vec<u8>]) {
    assert!(!written.is_empty(), "no state was written");
    let picks = [0, written.len() / 3, written.len() / 2, written.len() - 1];
    for &k in &picks {
        let bytes = &written[k];
        let stride = (bytes.len() / 512).max(1);
        let cuts = (0..bytes.len()).filter(|&n| n < 256 || n % stride == 0 || n + 1 == bytes.len());
        for n in cuts {
            assert!(
                restorer(bound, &bytes[..n]).is_err(),
                "state {k} cut to {n} bytes"
            );
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(
            restorer(bound, &long).is_err(),
            "state {k} with a byte past its end"
        );
        for at in (0..bytes.len()).step_by(stride) {
            for flip in [0x01, 0x40, 0x80, 0xFF] {
                let mut changed = bytes.clone();
                changed[at] ^= flip;
                if let Ok(d) = restorer(bound, &changed) {
                    d.write_state(&mut vec![]);
                }
            }
        }
    }
}

/// cJTAG on `w` with `settings`, and JTAG on it over a 4-bit IR, in windows of `window` ticks, run
/// to the end: the chain as a decode record keeps a checkpoint of it, at each step after which
/// JTAG has taken everything cJTAG gave it, by the input cJTAG had taken there; and every item
/// each emitted, in full.
pub fn chain_states(
    w: Wires,
    window: Tick,
    settings: &[(&str, escapement_tickwave_decode::Setting)],
) -> (
    std::collections::BTreeMap<Tick, escapement_tickwave_format::decode_record::Checkpoint>,
    Vec<String>,
) {
    use escapement_tickwave_decode::{InputSpec, name};
    use escapement_tickwave_decoders::{cjtag, jtag};
    let all = vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let mut h = Host::default();
    let wire = InputSpec::Wire {
        source: Box::new(w),
        local: None,
    };
    let c = (h.add(
        name("cjtag"),
        cjtag::definition(),
        wire,
        cjtag::Cjtag::factory(window),
        settings,
        all.clone(),
    ))
    .unwrap();
    let j = (h.add(
        name("jtag"),
        jtag::definition(),
        InputSpec::Upstream(c),
        jtag::Jtag::factory(1 << 16),
        &[jtag::chain(&[4])],
        all,
    ))
    .unwrap();
    let mut states = std::collections::BTreeMap::new();
    while h.step().unwrap() {
        // A decoder holding a window part read writes no state there.
        if h.quiet_below(c)
            && let Ok((at, _, state)) = h.checkpoint_data(c)
        {
            states.entry(at).or_insert(state);
        }
    }
    let items = [c, j]
        .iter()
        .flat_map(|&a| h.store(a).items().values().map(|i| format!("{i:?}")))
        .collect();
    (states, items)
}

/// cJTAG on `w` with `settings`, and JTAG on it, in windows of `window` ticks; each decoder
/// swapped every `every`th turn for one restored from its state where `every` is given. The
/// analyses, and the states each wrote.
pub fn cjtag_stack(
    w: Wires,
    window: Tick,
    settings: &[(&str, escapement_tickwave_decode::Setting)],
    every: Option<usize>,
) -> (
    Host,
    [escapement_tickwave_decode::AnalysisId; 2],
    [Written; 2],
) {
    use escapement_tickwave_decode::{InputSpec, name};
    use escapement_tickwave_decoders::{cjtag, jtag};
    let written: [Written; 2] = Default::default();
    let f = |k: usize, factory: Factory, restorer: Restorer| match every {
        Some(n) => swapping(factory, restorer, n, &written[k]),
        None => factory,
    };
    let all = vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let mut h = Host::default();
    let c = h
        .add(
            name("cjtag"),
            cjtag::definition(),
            InputSpec::Wire {
                source: Box::new(w),
                local: None,
            },
            f(
                0,
                cjtag::Cjtag::factory(window),
                cjtag::Cjtag::restorer(window),
            ),
            settings,
            all.clone(),
        )
        .unwrap();
    let j = h
        .add(
            name("jtag"),
            jtag::definition(),
            InputSpec::Upstream(c),
            f(
                1,
                jtag::Jtag::factory(1 << 16),
                jtag::Jtag::restorer(1 << 16),
            ),
            &[jtag::chain(&[4])],
            all,
        )
        .unwrap();
    h.run_until(|_| false).unwrap();
    (h, [c, j], written)
}

/// `w`'s lines as a recording's digital channels `names`, in order, at 1 GHz: the bytes of a
/// tickwave file.
pub fn tickwave_file(w: &Wires, names: &[&str]) -> Vec<u8> {
    use escapement_tickwave_format::{
        header::{Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader},
        model::{Gap, Ratio},
        writer::{Finish, WriteOptions, Writer},
    };

    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |(n, l): (&&str, &Line)| {
        DeclaredChannel::new((*n).into(), DeclaredKind::digital(l.initial))
            .with_source_name(n.to_lowercase())
    };
    let d = Declaration::new(
        timebase,
        names.iter().zip(&w.lines).map(digital).collect(),
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let options = WriteOptions::default().with_block_bytes(4096);
    let mut wr = Writer::new(d, options).unwrap();
    let mut file = wr.take_output();
    let mut at: Vec<(Tick, usize, Option<Tick>)> = vec![];
    for (c, l) in w.lines.iter().enumerate() {
        let inside = |t: Tick| l.gaps.iter().any(|g| g.start <= t && t < g.end);
        at.extend(
            l.edges
                .iter()
                .filter(|&&t| !inside(t))
                .map(|&t| (t, c, None)),
        );
        at.extend(l.gaps.iter().map(|g| (g.start, c, Some(g.end))));
    }
    at.sort();
    for (t, c, gap) in at {
        match gap {
            None => wr.edge(c, t).unwrap(),
            Some(to) => {
                let level = w.lines[c].level_at(to).unwrap();
                wr.gap(c, Gap { from: t, to, level }).unwrap();
            }
        }
    }
    file.extend(wr.take_output());
    let known = vec![w.end; names.len()];
    file.extend(&wr.finish(w.end, &known, Finish::default()).unwrap().tail);
    file
}
