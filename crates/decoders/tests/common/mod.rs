//! Synthetic wires for the decoders' tests: an encoder for each protocol, and what runs them.

#![allow(dead_code)]

#[path = "../../examples/check/rows.rs"]
mod rows;

pub mod can_wire;
pub mod cjtag_wire;
pub mod i2c_wire;
pub mod jtag_wire;
pub mod spi_wire;
pub mod uart_wire;

#[allow(unused_imports)]
pub use escapement_tickwave_decode::testing::{Few, Line, NS, Wires, Without};
use escapement_tickwave_decode::{
    AnalysisId, Bound, Factory, Host, InputSpec, Setting, Source, SourceError, Span, Tick, Window,
    name,
};
use escapement_tickwave_decoders::{cjtag, jtag};
use escapement_tickwave_format::decode_record::Checkpoint;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

/// `of` as a recording still being written gives it: known up to `settled`, with more to come.
#[derive(Clone, Debug)]
pub struct Live {
    pub of: Wires,
    pub settled: Arc<AtomicI64>,
}

impl Source for Live {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let settled = self.settled.load(Ordering::Relaxed);
        (self.of).window(from, upto.min(settled).max(from), most, w)
    }
    fn binding(&self) -> escapement_tickwave_decode::Binding {
        self.of.binding()
    }
    fn ports(&self) -> Vec<bool> {
        self.of.ports()
    }
    fn tick(&self) -> Option<escapement_tickwave_decode::TickLength> {
        self.of.tick()
    }
}

/// Has `h` read what `live` gives analysis `a` up to `tick`.
pub fn settle(h: &mut Host, a: AnalysisId, live: &AtomicI64, tick: Tick) {
    live.store(tick, Ordering::Relaxed);
    let reads = (0..100).take_while(|_| h.consumed(a) < tick && h.step().unwrap());
    assert!(reads.count() < 100, "it reads up to {tick}");
}

/// Wires on a timeline of other ticks than a nanosecond, or of ticks nobody knows the length of.
#[derive(Clone, Debug)]
pub struct Ticked<S = Wires>(pub S, pub Option<escapement_tickwave_decode::TickLength>);

impl<S: Source> Source for Ticked<S> {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.0.window(from, upto, most, w)
    }
    fn binding(&self) -> escapement_tickwave_decode::Binding {
        self.0.binding()
    }
    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }
    fn tick(&self) -> Option<escapement_tickwave_decode::TickLength> {
        self.1
    }
}

/// A source that gives no more than 1,000 ticks a read, though nothing happens in them.
#[derive(Clone, Debug)]
pub struct Slow(pub Wires);

impl Source for Slow {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        self.0.window(from, upto.min(from + 1_000), most, w)
    }
    fn binding(&self) -> escapement_tickwave_decode::Binding {
        self.0.binding()
    }
    fn ports(&self) -> Vec<bool> {
        self.0.ports()
    }
    fn tick(&self) -> Option<escapement_tickwave_decode::TickLength> {
        self.0.tick()
    }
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

/// Adds a decoder to `h`, which keeps every item of it and can restore it from its
/// state's bytes.
pub fn add(
    h: &mut Host,
    id: &'static str,
    factory: Factory,
    input: InputSpec,
    settings: &[(&str, Setting)],
) -> AnalysisId {
    let keep = vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let added = h.add(name(id), factory, input, settings, keep);
    added.unwrap()
}

/// `source` as a wire analysis's input, from `local` where one is given.
pub fn wire(source: impl Source + 'static, local: Option<Tick>) -> InputSpec {
    InputSpec::Wire {
        source: Box::new(source),
        local,
    }
}

/// Runs `h` to its end, and after every `every`th step puts the chain of `root` back from a
/// checkpoint of it, which makes each decoder again from its state's bytes. So it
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
/// changed it restores, and the decoder writes a state, or it's refused. None of it panics. A long
/// state is cut at its first 256 lengths and its last, and every few between, and changed at about
/// 512 places.
pub fn refuses_broken_states(makes: &Factory, bound: &Bound, written: &[Vec<u8>]) {
    assert!(!written.is_empty(), "no state was written");
    let picks = [0, written.len() / 3, written.len() / 2, written.len() - 1];
    for &k in &picks {
        let bytes = &written[k];
        let stride = (bytes.len() / 512).max(1);
        let cuts = (0..bytes.len()).filter(|&n| n < 256 || n % stride == 0 || n + 1 == bytes.len());
        for n in cuts {
            assert!(
                makes.restores(bound, &bytes[..n]).is_err(),
                "state {k} cut to {n} bytes"
            );
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(
            makes.restores(bound, &long).is_err(),
            "state {k} with a byte past its end"
        );
        for at in (0..bytes.len()).step_by(stride) {
            for flip in [0x01, 0x40, 0x80, 0xFF] {
                let mut changed = bytes.clone();
                changed[at] ^= flip;
                let _ = makes.restores(bound, &changed);
            }
        }
    }
}

/// cJTAG on `w` with `settings`, and JTAG on it over a 4-bit IR, not run yet.
pub fn cjtag_stack(
    w: impl Source + 'static,
    settings: &[(&str, Setting)],
) -> (Host, [AnalysisId; 2]) {
    let mut h = Host::default();
    let c = add(&mut h, "cjtag", cjtag::factory(), wire(w, None), settings);
    let j = add(
        &mut h,
        "jtag",
        jtag::factory(),
        InputSpec::Upstream(c),
        &[jtag::chain(&[4])],
    );
    (h, [c, j])
}

/// Every item of `analyses`, in full.
pub fn all_items(h: &Host, analyses: &[AnalysisId]) -> Vec<String> {
    (analyses.iter())
        .flat_map(|&a| h.store(a).items().values().map(|i| format!("{i:?}")))
        .collect()
}

/// `cjtag_stack` run to the end: the chain as a decode record keeps a checkpoint of it after each
/// step, by the input cJTAG had taken there; and every item each emitted, in full.
pub fn chain_states(
    w: impl Source + 'static,
    settings: &[(&str, Setting)],
) -> (BTreeMap<Tick, Checkpoint>, Vec<String>) {
    let (mut h, analyses) = cjtag_stack(w, settings);
    let mut states = BTreeMap::new();
    while h.step().unwrap() {
        if h.finished(analyses[0]).is_none() {
            let (at, _, state) = h.checkpoint_data(analyses[0]).unwrap();
            states.insert(at, state);
        }
    }
    (states, all_items(&h, &analyses))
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
