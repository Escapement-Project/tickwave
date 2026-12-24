//! The decoders on `contract` in one host with themselves, on random wires: windows from the
//! checkpoints a pass keeps, in memory and as data, and a chain that goes on from a checkpoint after
//! every step, give what an unbroken pass does. ADIv5 and MEM-AP are held to those that take turns
//! too, which JTAG-DP still needs.
//!
//! `FROM` and `TO` give the seeds to run, for a longer run than the suite's.

#[path = "../common/mod.rs"]
mod common;

use common::uart_wire::{N81, Sender};
use common::*;
use escapement_tickwave_decode::contract::{
    Breach, Cut, Edge, EdgeDecoder, Out, Stop, Val, Why, Wire, WireDecoder, run,
};
use escapement_tickwave_decode::recipe::{self, Entry, Recipe};
use escapement_tickwave_decode::record;
use escapement_tickwave_decode::{
    AnalysisId, Bound, Definition, Factory, Host, HostOptions, InputSpec, Item, Keeping, Restorer,
    Setting, Span, Tick, Time, Value, name,
};
use escapement_tickwave_decoders::adiv5::{self, turns};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_decoders::{jtag, jtagdp, sessions, swd, uart};
use escapement_tickwave_format::decode_record;
use escapement_tickwave_view::{Cache, Recording};
use std::cell::RefCell;
use std::sync::Arc;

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

fn host(w: &Few<Wires>, stack: Stack, keep: Vec<Span>) -> (Host, Vec<AnalysisId>) {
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

fn text(i: &Item, elements: bool) -> String {
    let mut i = i.clone();
    if !elements {
        i.seqs.clear();
    }
    format!("{i:?}")
}

fn items(h: &Host, a: AnalysisId) -> Vec<String> {
    let items = h.store(a).items().values();
    items.map(|i| text(i, true)).collect()
}

/// As `items`, but for those of no length at a cut: where two gaps meet, or a gap runs to the
/// recording's end, a decoder on `contract` gives none.
fn items_with_length(h: &Host, a: AnalysisId) -> Vec<String> {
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

/// Runs seeds of `wire` through the stack `stack` gives, whole, in windows and restored.
fn holds(
    what: &str,
    wire: fn(&mut fastrand::Rng) -> Wires,
    stack: fn(&mut fastrand::Rng) -> Stack,
    also: impl Fn(&Few<Wires>, &mut fastrand::Rng, &Host, &[AnalysisId]),
) {
    let of = |name: &str| std::env::var(name).ok().and_then(|v| v.parse().ok());
    let seeds = of("FROM").unwrap_or(0)..of("TO").unwrap_or(60);
    let (mut n, mut in_windows, mut restored) = (0, 0, 0);
    for seed in seeds {
        let mut r = fastrand::Rng::with_seed(seed);
        let w = Few {
            of: wire(&mut r),
            most: [1, 5, 17, 60, 256][r.usize(..5)],
        };
        let end = w.of.end;
        let settings = r.u64(..);
        let settings = || fastrand::Rng::with_seed(settings);

        let (mut pass, ids) = host(&w, stack(&mut settings()), vec![WHOLE]);
        let mut steps = 1;
        while pass.step().unwrap() {
            steps += 1;
        }
        for &a in &ids {
            assert_eq!(pass.stopped(a), None, "{what}, seed {seed}");
            assert_eq!(pass.left_open(a), (&[][..], 0), "{what}, seed {seed}");
            assert!(pass.finished(a).is_some());
            n += pass.store(a).items().len();
        }
        also(&w, &mut settings(), &pass, &ids);

        // About a dozen checkpoints a wire, in memory and as data.
        let due = |r: &mut fastrand::Rng| r.usize(..steps) < 12;
        // A pass that goes on from each.
        let (mut kept, _) = host(&w, stack(&mut settings()), vec![WHOLE]);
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

        let (mut h, _) = host(&w, stack(&mut settings()), vec![]);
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
    println!("{what}: {n} items, {in_windows} in windows, {restored} checkpoints gone on from");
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

/// Edges dropped and added, gaps put anywhere, and the end moved.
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

/// A debugger's transfers as they come, few of them alike: SELECT over a few APs and banks, CSW of
/// each size and increment, TAR about a 1 KiB boundary, data accesses, IDRs, and transfers that the
/// target doesn't take.
fn transfers(r: &mut fastrand::Rng) -> Vec<T> {
    let mut sent = vec![];
    for _ in 0..r.usize(2..=30) {
        let t = match r.u8(0..12) {
            0 => dp_write(0x8, [0, 0x10, 0xF0, 1, 0x0100_0000][r.usize(..5)]),
            1 => ap_write(0x0, u32::from(r.u8(0..6)) | u32::from(r.u8(0..4)) << 4),
            2 | 3 => ap_write(0x4, 0x2000_0000 + r.u32(0x3E0..0x410)),
            4 | 5 => ap_write(0xC, r.u32(..)),
            6 | 7 => ap_read(0xC, r.u32(..)),
            8 => dp_read(0xC, [0x2477_0011, 0, r.u32(..)][r.usize(..3)]),
            _ => {
                let make = [dp_write, dp_read, ap_write, ap_read][r.usize(..4)];
                make(r.u8(0..4) * 4, r.u32(..))
            }
        };
        let ack = [1, 1, 1, 1, 1, 1, 2, 2, 4, 7, 5][r.usize(..11)];
        // A WAIT is mostly sent again.
        let again = if ack == 2 { r.usize(1..4) } else { 1 };
        sent.extend([T { ack, ..t }].repeat(again));
    }
    sent
}

/// `w` with its clock stretched here and there, and paused now and then.
fn uneven(r: &mut fastrand::Rng, mut w: Wires) -> Wires {
    let mut ticks: Vec<Tick> = w.lines.iter().flat_map(|l| l.edges.clone()).collect();
    ticks.sort_unstable();
    ticks.dedup();
    let mut later = 0;
    let moved: Vec<(Tick, Tick)> = (ticks.iter())
        .map(|&t| {
            later += match r.u8(..) {
                0..2 => r.i64(0..3_000),
                2..12 => r.i64(0..40),
                _ => 0,
            };
            (t, t + later)
        })
        .collect();
    for e in w.lines.iter_mut().flat_map(|l| &mut l.edges) {
        *e = moved[moved.partition_point(|m| m.0 < *e)].1;
    }
    w.end += later;
    w
}

fn swd_wire(r: &mut fastrand::Rng) -> Wires {
    let mut w = wires(&bits(&transfers(r)).0, r.i64(2..=20));
    if r.bool() {
        w = uneven(r, w);
    }
    match r.bool() {
        true => w,
        false => perturb(r, w),
    }
}

/// A decoder of a stack, from what makes it.
fn layer(
    name: &'static str,
    definition: Arc<Definition>,
    makes: (Factory, Restorer),
    settings: Vec<(&'static str, Setting)>,
) -> Layer {
    Layer {
        name,
        definition,
        factory: makes.0,
        restorer: makes.1,
        settings,
    }
}

fn of(makes: run::Makes) -> (Factory, Restorer) {
    (makes.factory, makes.restorer)
}

#[test]
fn a_uarts_windows_and_checkpoints_give_what_its_pass_does() {
    let stack = |r: &mut fastrand::Rng| {
        let baud = [115_207_373, 303_030_303, 25_000_000][r.usize(..3)];
        let settings = vec![
            ("baud", Setting::Int(baud)),
            ("measure", Setting::Flag(r.u8(..) < 60)),
        ];
        let makes = of(run::frames::<uart::Uart>());
        vec![(layer("uart", uart::definition(), makes, settings), 1)]
    };
    holds("UART", uart_wire, stack, |_, _, _, _| {});
}

/// SWD, its sessions, and ADIv5 with MEM-AP on it, the last two ones that take turns where `turns`.
fn swd_stack(turning: bool, r: &mut fastrand::Rng) -> Stack {
    let settings = vec![swd::orundetect(r.bool()), swd::turnaround(r.u8(1..=2))];
    let ns = |n| Setting::Time(Time::ns(n));
    let sessions_at = vec![
        ("pause", ns(r.u64(20..2_000))),
        ("stretch", ns(r.u64(1..30))),
    ];
    let idrs = vec![adiv5::idr(
        &[0x2477_0011, adiv5::IDR_NOT_GIVEN][..r.usize(..3)],
    )];
    let swd = of(run::edges::<swd::Swd>());
    let sessions = of(run::items::<sessions::Sessions>());
    let (adi, mem) = match turning {
        true => (
            (turns::Adi::factory(), turns::Adi::restorer()),
            (turns::Mem::factory(), turns::Mem::restorer()),
        ),
        false => (
            of(run::items::<adiv5::Adi>()),
            of(run::items::<adiv5::Mem>()),
        ),
    };
    let (adi_def, mem_def) = match turning {
        true => (turns::adi_definition(), turns::mem_definition()),
        false => (adiv5::adi_definition(), adiv5::mem_definition()),
    };
    vec![
        (layer("swd", swd::definition(), swd, settings), 9),
        (layer("adi", adi_def, adi, idrs), 0),
        (layer("mem", mem_def, mem, vec![]), 1),
        (
            layer("sessions", sessions::definition(), sessions, sessions_at),
            0,
        ),
    ]
}

#[test]
fn swds_windows_and_checkpoints_give_what_its_pass_does_and_what_taking_turns_does() {
    let stack = |r: &mut fastrand::Rng| swd_stack(false, r);
    let taking_turns = |w: &Few<Wires>, r: &mut fastrand::Rng, pass: &Host, ids: &[AnalysisId]| {
        let (mut turning, _) = host(w, swd_stack(true, r), vec![WHOLE]);
        turning.run_until(|_| false).unwrap();
        for &a in &ids[1..3] {
            let (was, now) = (items_with_length(&turning, a), items_with_length(pass, a));
            assert!(was == now, "{}: {}", pass.name(a), differ(&was, &now));
            assert_eq!(pass.lost(a), turning.lost(a));
        }
    };
    holds("SWD", swd_wire, stack, taking_turns);
}

thread_local! {
    /// What `Replayed` gives, in the order it does: a test's thread is its host's too.
    static TRANSFERS: RefCell<Vec<Item>> = const { RefCell::new(vec![]) };
}

/// JTAG-DP's transfers as a decoder on the contract gives them, on JTAG's lines: those that the one
/// that takes turns gave.
struct Replayed(Vec<Item>);

impl Replayed {
    /// Gives those that have closed by `t`.
    fn give(&self, next: &mut u64, t: Tick, out: &mut Out<'_>) {
        while let Some(i) = self.0.get(*next as usize).filter(|i| i.end <= Some(t)) {
            let mut item = out.anchored(i.id.kind, i.start, i.id.anchor);
            for f in &i.fields {
                let v = match f.value {
                    Value::Word { value, .. } => Val::Word(value),
                    Value::Name(n) => Val::Name(n),
                    Value::Unknown { reason, needs } => Val::Unknown(reason, needs),
                    _ => panic!("{f:?}"),
                };
                match f.span {
                    Some(span) => item.part(f.field, v, span),
                    None => item.set(f.field, v),
                };
            }
            let cut = i.cut.map(|c| match c {
                escapement_tickwave_decode::Cut::Gap => Why::Gap,
                _ => Why::RecordingEnd,
            });
            item.end(i.end.unwrap(), i.status.unwrap(), cut);
            *next += 1;
        }
    }
}

impl EdgeDecoder for Replayed {
    type State = u64;

    fn definition() -> Definition {
        Definition::new("jtag-dp", 1, jtagdp::schema()).with_ports(["TCK", "TMS", "TDI", "TDO"])
    }

    fn bind(_: &Bound) -> Self {
        Self(TRANSFERS.take())
    }

    fn start(&self, _: Option<Tick>) -> u64 {
        0
    }

    fn edge(&self, next: &mut u64, e: &Edge, out: &mut Out<'_>) {
        self.give(next, e.at - 1, out);
    }

    fn cut(&self, next: &mut u64, cut: Cut, out: &mut Out<'_>) -> Option<Tick> {
        self.give(next, cut.at, out);
        None
    }

    fn holds(&self, next: &u64) -> Option<Tick> {
        self.0[*next as usize..].iter().map(|i| i.start).min()
    }
}

fn dap_wire(r: &mut fastrand::Rng) -> Wires {
    let mut s = jtag_wire::Session::new(5_000, 100);
    s.tms(&[1, 1, 1, 1, 1, 0]);
    jtag_wire::dap_ir(&mut s, 0xA);
    jtag_wire::access(&mut s, false, 0x8, 0, 0b010, 0);
    for _ in 0..r.usize(5..40) {
        if r.u8(0..6) == 0 {
            jtag_wire::dap_ir(&mut s, [0xA, 0xB, 0xB, 0xB, 0x8, 0xE][r.usize(..6)]);
        }
        let ack = [0b010, 0b010, 0b010, 0b010, 0b001, 0b100][r.usize(..6)];
        let result = [0x2477_0011, 0, r.u32(..)][r.usize(..3)];
        let (a, data) = match r.u8(0..5) {
            0 => (0x8, [0, 0xF0, 0x10][r.usize(..3)]),
            1 => (0x0, 0x12),
            2 => (0x4, 0x2000_0000 + r.u32(0x3E0..0x410)),
            _ => (r.u64(0..4) * 4, r.u32(..)),
        };
        jtag_wire::access(&mut s, r.bool(), a, data.into(), ack, result.into());
    }
    s.end = s.t + 20;
    let mut after = 0;
    for _ in 0..r.usize(0..=2) {
        let start = after + r.i64(5_000..s.end);
        let end = start + r.i64(1..4_000);
        s.gaps.push(Span { start, end });
        after = end + 1;
    }
    s.wires()
}

/// ADIv5 reads JTAG-DP's transfers too, each read with its own data. JTAG-DP takes turns yet, so
/// its transfers are given again by a decoder that doesn't.
#[test]
fn adiv5_and_mem_ap_on_jtag_dp_give_what_those_that_take_turns_do() {
    let mut n = [0; 2];
    for seed in 0..40 {
        let mut r = fastrand::Rng::with_seed(seed);
        let w = Few {
            of: dap_wire(&mut r),
            most: [60, 256][r.usize(..2)],
        };
        let idrs = vec![adiv5::idr(&[0x2477_0011][..r.usize(..2)])];
        let (window, none) = (r.i64(1..5_000), Vec::new);
        let (j, dp) = (
            (jtag::Jtag::factory(window), jtag::Jtag::restorer(window)),
            (jtagdp::JtagDp::factory(), jtagdp::JtagDp::restorer()),
        );
        let (a, m) = (
            (turns::Adi::factory(), turns::Adi::restorer()),
            (turns::Mem::factory(), turns::Mem::restorer()),
        );
        let chain = vec![jtag::chain(&[4, 6])];
        let stack = vec![
            (layer("jtag", jtag::definition(), j, chain), 9),
            (layer("dp", jtagdp::definition(), dp, none()), 0),
            (layer("adi", turns::adi_definition(), a, idrs.clone()), 1),
            (layer("mem", turns::mem_definition(), m, none()), 2),
        ];
        let (mut turning, was) = host(&w, stack, vec![WHOLE]);
        turning.run_until(|_| false).unwrap();
        let mut given: Vec<Item> = turning.store(was[1]).items().values().cloned().collect();
        given.sort_by_key(|i| (i.end, i.id.anchor));
        TRANSFERS.set(given);
        let replayed = Arc::new(Replayed::definition());
        let (dp, a, m) = (
            of(run::edges::<Replayed>()),
            of(run::items::<adiv5::Adi>()),
            of(run::items::<adiv5::Mem>()),
        );
        let stack = vec![
            (layer("dp", replayed, dp, none()), 9),
            (layer("adi", adiv5::adi_definition(), a, idrs), 0),
            (layer("mem", adiv5::mem_definition(), m, none()), 1),
        ];
        let (mut h, now) = host(&w, stack, vec![WHOLE]);
        h.run_until(|_| false).unwrap();
        for (k, (&was, &now)) in was[1..].iter().zip(&now).enumerate() {
            assert_eq!(h.stopped(now), None, "seed {seed}");
            let (was, now) = (items_with_length(&turning, was), items_with_length(&h, now));
            assert!(was == now, "seed {seed}, {k}: {}", differ(&was, &now));
            if let Some(n) = k.checked_sub(1).map(|k| &mut n[k]) {
                *n += now.len();
            }
        }
    }
    assert!(n.iter().all(|&n| n > 30), "{n:?}");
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

/// Any window derives from the checkpoints of a chain's record as the pass has it.
#[test]
fn a_records_checkpoints_give_what_its_pass_does() {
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
    let write = || record::write_with(&rec, &recipe, &registry(), options).unwrap();
    let written = write();
    assert_eq!(written.record, write().record, "the same each time");
    let checkpoints = &written.chains[0].checkpoints;
    assert!(checkpoints.len() > 10, "{}", checkpoints.len());
    assert_eq!((written.stats.declined, written.stats.left_out), (0, 0));

    let bound = |keep| {
        let window = recipe::window(&rec);
        let bound = recipe.bind(&registry(), &rec, window, keep, HostOptions::default());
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
        (*swd::definition()).clone()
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
    let mut registry = registry();
    registry.decoders[0] = Entry::new(swd::definition(), "SWD", |_| run::frames::<Stops>().factory);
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
