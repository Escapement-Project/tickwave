//! A UART and SWD on `contract`, held to the shipped ones that take turns, in one host and on random
//! wires: whole passes, windows from the checkpoints a pass keeps, in memory and as data, and a
//! chain that goes on from a checkpoint after every step.
//!
//! `FROM` and `TO` give the seeds to run, for a longer run than the suite's.

#[path = "../common/mod.rs"]
mod common;
mod swd;
#[allow(
    dead_code,
    reason = "a bound that the shipped UART alone needs is in what they share"
)]
mod uart;

use common::uart_wire::{N81, Sender};
use common::*;
use escapement_tickwave_decode::contract::{Breach, Cut, Out, Stop, Wire, WireDecoder, run};
use escapement_tickwave_decode::recipe::{self, Entry, Recipe, Registry};
use escapement_tickwave_decode::record;
use escapement_tickwave_decode::{
    AnalysisId, Binding, Bound, Definition, Factory, Host, HostOptions, InputSpec, Item, Keeping,
    Restorer, Setting, Source, SourceError, Span, Tick, TickLength, Window, name,
};
use escapement_tickwave_decoders::{adiv5, sessions, swd as shipped_swd, uart as shipped_uart};
use escapement_tickwave_format::decode_record;
use escapement_tickwave_view::{Cache, Recording};
use std::sync::{Arc, atomic::AtomicBool};

/// A decoder of a stack: its definition, what makes it, and its settings.
struct Layer {
    name: &'static str,
    definition: Arc<Definition>,
    factory: Factory,
    restorer: Restorer,
    settings: Vec<(&'static str, Setting)>,
}

/// Those of a stack, upstream first, each with the place of the one it reads.
type Stack = Vec<(Layer, usize)>;

const WHOLE: Span = Span {
    start: Tick::MIN,
    end: Tick::MAX,
};

/// Wires read so many ticks of observations at a time at the most.
#[derive(Clone)]
struct Reads {
    wires: Wires,
    most: usize,
}

impl Source for Reads {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        cancel: &AtomicBool,
    ) -> Result<Option<Window>, SourceError> {
        self.wires.window(from, upto, most.min(self.most), cancel)
    }

    fn binding(&self) -> Binding {
        self.wires.binding()
    }

    fn ports(&self) -> Vec<bool> {
        self.wires.ports()
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }

    fn tick(&self) -> Option<TickLength> {
        self.wires.tick()
    }
}

fn host(w: &Reads, stack: Stack, keep: Vec<Span>) -> (Host, Vec<AnalysisId>) {
    let mut h = Host::default();
    let mut ids = vec![];
    for (l, up) in stack {
        let input = match ids.get(up) {
            None => InputSpec::Wire {
                source: Box::new(w.clone()),
                local: None,
            },
            Some(&up) => InputSpec::Upstream(up),
        };
        let (n, def) = (name(l.name), l.definition);
        let a = (h.add(n, def, input, l.factory, &l.settings, keep.clone())).unwrap();
        h.set_restorer(a, l.restorer);
        ids.push(a);
    }
    (h, ids)
}

/// An item as text, what it holds in one order: the two decoders give its fields and links in orders
/// of their own.
fn text(i: &Item, elements: bool) -> String {
    let mut i = i.clone();
    i.fields.sort_by_key(|f| f.field);
    i.links.sort_by_key(|l| l.0);
    i.seqs.sort_by_key(|s| s.0);
    if !elements {
        i.seqs.clear();
    }
    format!("{i:?}")
}

/// Analysis `a`'s items, but those of no length at a cut: where two gaps meet, where a gap runs to
/// the recording's end or where a run begins in one, a decoder on `contract` gives none.
fn items(h: &Host, a: AnalysisId) -> Vec<String> {
    let items = h.store(a).items().values();
    let there = |i: &&Item| i.end != Some(i.start) || i.cut.is_none();
    items.filter(there).map(|i| text(i, true)).collect()
}

fn meets(i: &Item, s: Span) -> bool {
    i.start < s.end && s.start < i.end.map_or(Tick::MAX, |e| e.max(i.start + 1))
}

/// Holds window `s`, run to its end as chain `w` of `h`, to what `pass` gave over the whole.
fn window_agrees(
    h: &mut Host,
    d: &escapement_tickwave_decode::Derived,
    ids: &[AnalysisId],
    s: Span,
    pass: &Host,
) -> usize {
    h.run_until(|h| h.window_settled(d.window)).unwrap();
    let mut n = 0;
    for &a in ids {
        let run = h.window_run(d.window, a).unwrap();
        assert!(run.stopped().is_none());
        let got = run.store().items();
        let whole = pass.store(a).items();
        for (id, i) in whole.iter().filter(|(_, i)| meets(i, s)) {
            let g = got.get(id);
            let g = g.unwrap_or_else(|| panic!("{s:?} from {:?} lacks {i:?}", d.restored));
            // One that ends far past the window is still open in it.
            assert!(
                g.end.is_none() || text(g, false) == text(i, false),
                "{s:?} from {:?}: {g:?}\nwhole: {i:?}",
                d.restored
            );
            n += 1;
        }
        let more = got
            .values()
            .find(|i| meets(i, s) && !whole.contains_key(&i.id));
        assert!(more.is_none(), "{s:?} from {:?}: {more:?}", d.restored);
    }
    h.retire(d.window);
    n
}

/// Holds window `s`, decoded before any pass reaches it, to what the shipped stack gives of it.
fn ahead_agrees(
    w: &Reads,
    stack: impl Fn(bool) -> Stack,
    ids: &[AnalysisId],
    s: Span,
    same: fn(&[String], &[String]) -> bool,
) -> usize {
    // Where the input begins at the very tick the window does, the UART on `contract` takes that for
    // the window's own start, and says nothing of the rate until the pass is there.
    let mut gaps = w.wires.lines.iter().flat_map(|l| &l.gaps);
    if s.start == 0 || gaps.any(|g| g.end == s.start) {
        return 0;
    }
    let decoded = |on| {
        let (mut h, _) = host(w, stack(on), vec![]);
        let d = h.derive(ids[0], s).unwrap();
        assert!(d.provisional);
        h.run_until(|h| h.window_settled(d.window)).unwrap();
        (h, d.window)
    };
    let ((turns, was), (h, now)) = (decoded(false), decoded(true));
    let mut n = 0;
    for &a in ids {
        let was = turns.window_run(was, a).unwrap().store().items();
        let now = h.window_run(now, a).unwrap().store().items();
        // Both give all that starts in the window, and what ends far past it may be open in either.
        let there = |i: &&Item| i.start < s.end && (i.end != Some(i.start) || i.cut.is_none());
        let closed = |of: &std::collections::BTreeMap<_, Item>, i: &Item| {
            of.get(&i.id).is_none_or(|i| i.end.is_some()) && i.end.is_some()
        };
        let was_there = was.values().filter(there).filter(|i| closed(now, i));
        let now_there = now.values().filter(there).filter(|i| closed(was, i));
        let was_there: Vec<String> = was_there.map(|i| text(i, true)).collect();
        let now_there: Vec<String> = now_there.map(|i| text(i, true)).collect();
        assert!(
            same(&was_there, &now_there),
            "{s:?}: {}",
            differ(&was_there, &now_there)
        );
        n += now_there.len();
    }
    n
}

/// Runs seeds of `wire` through `stack`, whose wire decoder is on `contract` where asked, and holds
/// each analysis's items to the shipped stack's.
fn compare(
    what: &str,
    wire: fn(&mut fastrand::Rng) -> Wires,
    stack: fn(bool, &mut fastrand::Rng) -> Stack,
    same: fn(&[String], &[String]) -> bool,
) {
    let of = |name: &str| std::env::var(name).ok().and_then(|v| v.parse().ok());
    let seeds = of("FROM").unwrap_or(0)..of("TO").unwrap_or(60);
    let (mut n, mut in_windows, mut restored, mut provisional) = (0, 0, 0, 0);
    for seed in seeds {
        let mut r = fastrand::Rng::with_seed(seed);
        let w = Reads {
            wires: wire(&mut r),
            most: [1, 5, 17, 60, 256][r.usize(..5)],
        };
        let end = w.wires.end;
        let settings = r.u64(..);
        let stack = |on| stack(on, &mut fastrand::Rng::with_seed(settings));

        let (mut turns, ids) = host(&w, stack(false), vec![WHOLE]);
        turns.run_until(|_| false).unwrap();
        let (mut pass, _) = host(&w, stack(true), vec![WHOLE]);
        let mut steps = 1;
        while pass.step().unwrap() {
            steps += 1;
        }
        for &a in &ids {
            let (was, now) = (items(&turns, a), items(&pass, a));
            assert!(
                same(&was, &now),
                "{what}, seed {seed}, {}: {}",
                pass.name(a),
                differ(&was, &now)
            );
            assert_eq!(pass.stopped(a), None);
            assert_eq!(pass.left_open(a), (&[][..], 0), "seed {seed}");
            assert!(pass.finished(a).is_some());
            assert_eq!(pass.lost(a), turns.lost(a), "seed {seed}");
            n += now.len();
        }

        // About a dozen checkpoints a wire, in memory and as data.
        let due = |r: &mut fastrand::Rng| r.usize(..steps) < 12;
        // A pass that goes on from each.
        let (mut kept, _) = host(&w, stack(true), vec![WHOLE]);
        let mut last = Tick::MIN;
        while kept.step().unwrap() {
            if kept.consumed(ids[0]) > last && due(&mut r) {
                last = kept.consumed(ids[0]);
                let cut = kept.checkpoint(ids[0]).unwrap();
                kept.restore(&cut).unwrap();
                restored += 1;
            }
        }
        for &a in &ids {
            let (whole, on) = (items(&pass, a), items(&kept, a));
            assert!(
                whole == on,
                "{what}, seed {seed}, restored: {}",
                differ(&whole, &on)
            );
        }

        let (mut h, _) = host(&w, stack(true), vec![]);
        let every = end / 20 + 1;
        h.keep_checkpoints(ids[0], Keeping::new(every, 1 << 24))
            .unwrap();
        let mut data = vec![];
        while h.step().unwrap() {
            if h.quiet_below(ids[0]) && h.finished(ids[0]).is_none() && due(&mut r) {
                data.push(h.checkpoint_data(ids[0]).unwrap());
            }
        }
        for _ in 0..3 {
            let start = r.i64(0..end.max(2));
            let s = Span {
                start,
                end: start + r.i64(1..end.max(8) / 4 + 2),
            };
            provisional += ahead_agrees(&w, stack, &ids, s, same);
            let d = h.derive(ids[0], s).unwrap();
            in_windows += window_agrees(&mut h, &d, &ids, s, &pass);
            let at = data.partition_point(|(consumed, ..)| *consumed <= start);
            if let Some((consumed, observed, cut)) = at.checked_sub(1).map(|k| &data[k]) {
                let cut = h.checkpoint_from_data(ids[0], *consumed, *observed, cut);
                let d = h.derive_from(ids[0], s, &cut.unwrap()).unwrap();
                in_windows += window_agrees(&mut h, &d, &ids, s, &pass);
            }
        }
    }
    println!(
        "{what}: {n} items, {in_windows} in windows, {provisional} in windows ahead of the pass, \
         {restored} checkpoints gone on from"
    );
}

/// The first few of what only one of two has.
fn differ(a: &[String], b: &[String]) -> String {
    let only = |x: &[String], y: &[String]| {
        let only: Vec<&String> = x.iter().filter(|t| !y.contains(t)).take(2).collect();
        format!("{only:#?}")
    };
    format!(
        "{} and {}\nonly {}\nand {}",
        a.len(),
        b.len(),
        only(a, b),
        only(b, a)
    )
}

/// Edges dropped and added, gaps put anywhere, and the end moved. No line changes twice at a tick,
/// nor at one where a line is lost or found: there what the shipped decoders give depends on the
/// order of their ports.
fn perturb(r: &mut fastrand::Rng, mut w: Wires) -> Wires {
    let span = w.end.max(1);
    for l in &mut w.lines {
        if r.u8(..) < 64 {
            l.edges.retain(|_| r.u8(..) > 8);
        }
        for _ in 0..r.usize(0..=3) {
            l.edges.push(r.i64(0..=span));
        }
        l.edges.retain(|&e| e > 0);
        l.edges.sort_unstable();
        l.edges.dedup();
        let mut at = 0;
        for _ in 0..r.usize(0..=3) {
            let start = at + r.i64(0..=span / 4 + 1);
            let end = start + r.i64(1..=span / 8 + 2);
            l.gaps.push(Span { start, end });
            at = end + 1;
        }
    }
    let gaps = w.lines.iter().flat_map(|l| &l.gaps);
    let ends: Vec<Tick> = gaps.flat_map(|g| [g.start, g.end]).collect();
    for l in &mut w.lines {
        l.edges.retain(|e| !ends.contains(e));
    }
    if r.bool() {
        w.end = r.i64(1..=span + 10);
    }
    w
}

fn uart_wire(r: &mut fastrand::Rng) -> Wires {
    let mut s = Sender::new(N81, [3.3, 8.68, 40.0][r.usize(..3)], 4.0);
    for _ in 0..r.usize(2..60) {
        s.byte(r.u16(..256));
        s.idle((r.f64() * 20.0 - 10.0).max(0.0));
    }
    let w = s.wires(2.0);
    match r.bool() {
        true => w,
        false => perturb(r, w),
    }
}

fn swd_wire(r: &mut fastrand::Rng) -> Wires {
    let sent: Vec<T> = (0..r.usize(3..=14))
        .map(|_| {
            let (addr, data) = (r.u8(0..4) * 4, r.u32(..));
            let make = [dp_write, dp_read, ap_write, ap_read][r.usize(..4)];
            let ack = [1, 1, 1, 2, 4][r.usize(..5)];
            T {
                ack,
                ..make(addr, data)
            }
        })
        .collect();
    let w = wires(&bits(&sent).0, r.i64(2..=20));
    match r.bool() {
        true => w,
        false => perturb(r, w),
    }
}

#[test]
fn a_uart_on_the_contract_gives_what_the_shipped_one_does() {
    let stack = |on: bool, r: &mut fastrand::Rng| {
        let makes = run::frames::<uart::Uart>();
        let baud = [115_207_373, 303_030_303, 25_000_000][r.usize(..3)];
        let window = r.i64(1..2_000);
        let layer = Layer {
            name: "uart",
            definition: shipped_uart::definition(),
            factory: match on {
                true => makes.factory,
                false => shipped_uart::Uart::factory(window),
            },
            restorer: match on {
                true => makes.restorer,
                false => shipped_uart::Uart::restorer(window),
            },
            settings: vec![
                ("baud", Setting::Int(baud)),
                ("measure", Setting::Flag(r.u8(..) < 60)),
            ],
        };
        vec![(layer, 1)]
    };
    // The shipped one says what the line runs at whatever errors its bytes have. This one leaves
    // that out once a byte whose start is proven has a framing error.
    let same = |was: &[String], now: &[String]| {
        let runs_at = format!("Field {{ field: {:?}, ", shipped_uart::RATE_RUNS_AT);
        let without = |i: &String| match i.split_once(&runs_at) {
            Some((before, _)) => before.trim_end_matches(", ").to_owned() + "],",
            None => i.clone(),
        };
        was.len() == now.len()
            && (was.iter().zip(now)).all(|(was, now)| {
                was == now || !now.contains(&runs_at) && now.starts_with(&without(was))
            })
    };
    compare("UART", uart_wire, stack, same);
}

#[test]
fn swd_on_the_contract_gives_what_the_shipped_one_does_to_those_stacked_on_it() {
    let stack = |on: bool, r: &mut fastrand::Rng| {
        let makes = run::edges::<swd::Swd>();
        let window = r.i64(1..2_000);
        let layer = |name, definition, factory, restorer| Layer {
            name,
            definition,
            factory,
            restorer,
            settings: vec![],
        };
        let mut wire = layer(
            "swd",
            shipped_swd::definition(),
            match on {
                true => makes.factory,
                false => shipped_swd::Swd::factory(window),
            },
            match on {
                true => makes.restorer,
                false => shipped_swd::Swd::restorer(window),
            },
        );
        wire.settings = vec![shipped_swd::orundetect(r.bool())];
        let adi = layer(
            "adi",
            adiv5::adi_definition(),
            adiv5::Adi::factory(),
            adiv5::Adi::restorer(),
        );
        let mem = layer(
            "mem",
            adiv5::mem_definition(),
            adiv5::Mem::factory(),
            adiv5::Mem::restorer(),
        );
        let sessions = layer(
            "sessions",
            sessions::definition(),
            sessions::Sessions::factory(),
            sessions::Sessions::restorer(),
        );
        vec![(wire, 9), (adi, 0), (mem, 1), (sessions, 0)]
    };
    compare("SWD", swd_wire, stack, |was, now| was == now);
}

/// SWD and what is stacked on it, the first on `contract` where asked, for a recipe to bind.
fn registry(on: bool) -> Registry {
    let swd = Entry::new(shipped_swd::definition(), "SWD", move |window| match on {
        true => run::edges::<swd::Swd>().factory,
        false => shipped_swd::Swd::factory(window),
    });
    let swd = swd.with_restorer(move |window| match on {
        true => run::edges::<swd::Swd>().restorer,
        false => shipped_swd::Swd::restorer(window),
    });
    let adi = Entry::new(adiv5::adi_definition(), "ADIv5", |_| adiv5::Adi::factory())
        .with_restorer(|_| adiv5::Adi::restorer());
    let sessions = Entry::new(sessions::definition(), "Sessions", |_| {
        sessions::Sessions::factory()
    })
    .with_restorer(|_| sessions::Sessions::restorer());
    Registry {
        decoders: vec![swd, adi, sessions],
        ..Registry::default()
    }
}

const RECIPE: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

/// A record written of a chain on `contract` holds the summaries and counts that the shipped
/// chain's does, and any window derives from its checkpoints as the pass has it.
#[test]
fn a_record_of_a_decoder_on_the_contract_gives_windows_and_summaries() {
    let sent: Vec<T> = (0..400u32)
        .map(|k| match k % 3 {
            0 => ap_write(0x4, k),
            1 => ap_read(0xC, k),
            _ => dp_read(0xC, k),
        })
        .collect();
    let mut w = wires(&bits(&sent).0, 20);
    let gap = Span {
        start: w.end / 2,
        end: w.end / 2 + 5_000,
    };
    w.lines.iter_mut().for_each(|l| l.gaps.push(gap));
    let file = tickwave_file(&w, &["SWCLK", "SWDIO"]);
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap());
    let recipe = Recipe::parse(RECIPE).unwrap();
    let mut options = record::Options::default();
    options.spacing = 1 << 11;
    let write = |on| record::write_with(&rec, &recipe, &registry(on), options).unwrap();
    let (written, shipped) = (write(true), write(false));
    assert_eq!(written.record, write(true).record, "the same each time");
    // How fine a row's counts are follows from where a pass does its work, which differs.
    let counts = |w: &record::Written| -> Vec<(u64, u64)> {
        let rows = w.density.iter().flat_map(|d| &d.rows);
        let counts = rows.flat_map(|r| r.counts.iter().map(move |c| (r.shift, c)));
        let coarse = |(shift, c): (u8, &decode_record::Count)| {
            let at = c
                .buckets
                .iter()
                .map(|&(at, n)| (at << shift >> 12) * n)
                .sum();
            (at, c.buckets.iter().map(|b| b.1).sum())
        };
        counts.map(coarse).collect()
    };
    assert_eq!(counts(&written), counts(&shipped));
    for (a, b) in written.head.analyses.iter().zip(&shipped.head.analyses) {
        assert_eq!(a.summaries, b.summaries);
    }
    let checkpoints = &written.chains[0].checkpoints;
    assert!(checkpoints.len() > 10, "{}", checkpoints.len());
    assert_eq!((written.stats.declined, written.stats.left_out), (0, 0));

    let bound = |keep| {
        let window = recipe::window(&rec);
        let bound = recipe.bind(&registry(true), &rec, window, keep, HostOptions::default());
        bound.unwrap().host
    };
    let mut pass = bound(&[WHOLE]);
    pass.run_until(|_| false).unwrap();
    let mut h = bound(&[]);
    let ids: Vec<AnalysisId> = ["swd", "adi", "sessions"]
        .map(|n| h.index(n).unwrap())
        .to_vec();
    let mut n = 0;
    for (k, (consumed, observed, bytes)) in checkpoints.iter().enumerate() {
        let data = decode_record::decode_checkpoint(bytes, *consumed).unwrap();
        let cut = h
            .checkpoint_from_data(ids[0], *consumed, *observed, &data)
            .unwrap();
        for ahead in [0, 700, 9_000] {
            let start = consumed + ahead;
            let s = Span {
                start,
                end: start + 2_000,
            };
            let d = h.derive_from(ids[0], s, &cut).unwrap();
            n += window_agrees(&mut h, &d, &ids, s, &pass);
        }
        assert!(k == 0 || *consumed > checkpoints[k - 1].0);
    }
    assert!(n > 100, "{n}");
}

/// Stops at its third edge.
struct Stops;

impl WireDecoder for Stops {
    type State = u64;
    type Frame<'a> = ();

    fn definition() -> Definition {
        (*shipped_swd::definition()).clone()
    }

    fn bind(_: &Bound) -> Self {
        Self
    }

    fn start(&self, _: Option<Tick>) -> u64 {
        0
    }

    fn read(&self, n: &u64, wire: &mut Wire<'_>) -> Result<(), Stop> {
        let e = wire.next()?;
        match n {
            2 => wire.level_at(0, e.at - 1_000_000).map(drop),
            _ => Ok(()),
        }
    }

    fn take(&self, n: &mut u64, (): (), _: &mut Out<'_>) {
        *n += 1;
    }

    fn cut(&self, _: &mut u64, _: Cut, _: &mut Out<'_>) {}
}

#[test]
fn no_record_is_written_of_a_decoder_that_stops() {
    let w = wires(&bits(&[dp_read(0, 0)]).0, 20);
    let file = tickwave_file(&w, &["SWCLK", "SWDIO"]);
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap());
    let mut registry = registry(true);
    registry.decoders[0] = Entry::new(shipped_swd::definition(), "SWD", |_| {
        run::frames::<Stops>().factory
    });
    let e = record::write(&rec, &Recipe::parse(RECIPE).unwrap(), &registry);
    let Err(record::WriteError::Stopped { analysis, stopped }) = e else {
        panic!("{:?}", e.map(|w| w.stats));
    };
    let third = {
        let mut edges: Vec<Tick> = w.lines.iter().flat_map(|l| l.edges.clone()).collect();
        edges.sort();
        edges.dedup();
        edges[2]
    };
    assert_eq!((&*analysis, stopped.at), ("swd", third));
    assert_eq!(stopped.why, Breach::Astray.into());
}
