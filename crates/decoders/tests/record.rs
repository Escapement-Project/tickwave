//! The decode record of a recipe over a recording (FORMAT.md, "Decode record"): written the same
//! byte for byte, read back within its bounds, and used as "Using a record" says: a window derived
//! from a checkpoint holds the items an unbroken pass does, the summaries are the pass's, each
//! matching rule takes or leaves its part, and a broken record is left, never a panic.

#![cfg(feature = "recipe")]

mod common;

use common::*;
use escapement_tickwave_decode::recipe::{self, Entry, Recipe, Registry};
use escapement_tickwave_decode::record::{self, At, Fault, Options, Reading};
use escapement_tickwave_decode::{
    AnalysisId, Contract, Decoder, Definition, Exchange, Host, HostOptions, Id, InputDecl, Item,
    Pause, Restorer, Setting, Span, Tick, Time, name,
};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::decode_record as rec;
use escapement_tickwave_view::{Cache, Recording};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// An SWD clock period, in the recording's nanoseconds.
const P: Tick = 20;
/// A pause longer than a session's and a clock session's, 20 ms.
const PAUSE: Tick = 25_000_000;
/// The work between checkpoints these small recordings are written with.
const SPACING: u64 = 1 << 12;

/// A session's transfers: reads and writes of the DP, and MEM-AP reads through DRW with TAR
/// incrementing, written again every 128 words before it would cross 1 KiB, a WAIT among them.
/// A MEM-AP read's address is TAR after every read before it, so a read missed moves the
/// addresses of those after it.
fn transfers(session: u32, n: u32) -> Vec<T> {
    let mut out = vec![
        dp_read(0x0, 0x2BA0_1477),
        dp_write(0x8, 0),
        ap_write(0x0, 0x2300_0012),
    ];
    for k in 0..n {
        if k % 128 == 0 {
            out.push(ap_write(
                0x4,
                0x2000_0000 + 0x1000 * (session * 64 + k / 128),
            ));
        }
        let x = session.wrapping_mul(7919).wrapping_add(k);
        out.extend([ap_read(0xC, 0), dp_read(0xC, x.wrapping_mul(2_654_435_761))]);
        if k % 37 == 5 {
            out.push(T {
                ack: 2,
                ..dp_read(0x4, 0)
            });
        }
    }
    out
}

/// Sessions of SWD `PAUSE` apart, the second cut by a gap in its middle.
fn swd_wires() -> Wires {
    let mut clock = Line::default();
    let mut data = Line::default();
    let mut at = 0;
    for (s, n) in [(0u32, 300u32), (1, 400), (2, 250)] {
        let w = wires(&bits(&transfers(s, n)).0, P);
        clock.edges.extend(w.lines[0].edges.iter().map(|e| e + at));
        data.edges.extend(w.lines[1].edges.iter().map(|e| e + at));
        if s == 1 {
            let mid = at + w.end / 2;
            for l in [&mut clock, &mut data] {
                l.gaps.push(Span {
                    start: mid,
                    end: mid + 5_000,
                });
            }
        }
        at += w.end + PAUSE;
    }
    Wires {
        lines: vec![clock, data],
        end: at,
        reversed: false,
    }
}

/// `w`'s two lines as a recording's digital channels `names`, at 1 GHz.
fn recording(w: &Wires, names: [&str; 2]) -> Arc<Recording> {
    let file = tickwave_file(w, &names);
    Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap())
}

const SWD: &str = r#"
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
id = "mem"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "SWCLK" }
"#;

fn swd() -> (Arc<Recording>, Recipe) {
    (
        recording(&swd_wires(), ["SWCLK", "SWDIO"]),
        Recipe::parse(SWD).unwrap(),
    )
}

/// The JTAG fixture with the JTAG, JTAG-DP, ADIv5 and MEM-AP preset.
fn jtag() -> (Arc<Recording>, Recipe, Registry) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/fixtures/identify-jtag.tickwave");
    let file = std::fs::File::open(path).unwrap();
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap());
    let reg = registry();
    let channels: Vec<String> = rec.channels().iter().map(|c| c.name.clone()).collect();
    let recipe = reg.presets[1].recipe.on_channels(&reg, &channels);
    (rec, recipe, reg)
}

fn options() -> Options {
    let mut o = Options::default();
    o.spacing = SPACING;
    o
}

fn written(rec: &Arc<Recording>, recipe: &Recipe, reg: &Registry) -> record::Written {
    record::write_with(rec, recipe, reg, options()).unwrap()
}

/// `written`, with checkpoints every `spacing` units of work.
fn written_every(
    rec: &Arc<Recording>,
    recipe: &Recipe,
    reg: &Registry,
    spacing: u64,
) -> record::Written {
    let mut o = options();
    o.spacing = spacing;
    record::write_with(rec, recipe, reg, o).unwrap()
}

/// The work between checkpoints of the small cJTAG recordings: three on the fixture, eleven on the
/// session of paused packets.
const CJTAG_SPACING: u64 = 1 << 9;

fn expect(rec: &Recording) -> rec::Expect {
    rec::Expect::new(*rec.content_id().unwrap().as_bytes(), rec.length())
}

/// `recipe` bound over `rec` keeping `keep`, window chains taking every turn they can.
fn bound(rec: &Arc<Recording>, recipe: &Recipe, reg: &Registry, keep: &[Span]) -> Host {
    let mut o = HostOptions::default();
    o.window_turns = usize::MAX;
    recipe
        .bind(reg, rec, recipe::window(rec), keep, o)
        .unwrap()
        .host
}

/// An item in full, as the tests compare it.
fn shown(i: &Item) -> String {
    format!(
        "{:?} {} {:?} {:?} {:?} {:?} {:?} {:?}",
        i.id, i.start, i.end, i.status, i.cut, i.fields, i.links, i.seqs
    )
}

/// Each analysis's items in a window.
type Seen = BTreeMap<String, BTreeMap<Id, Item>>;

/// Whether window chain `got` holds what an unbroken pass, `want`, holds in window `w`: the same
/// items of each analysis it runs, each closed one in full, and each one it holds open still
/// from the same start, as one open across the window's end stays open in a window chain. One
/// it holds open that the pass closed before the window, `every` holding all the pass's items,
/// is open only until a later turn closes it there: an SWD session through a pause.
fn alike(got: &Seen, want: &Seen, every: &Seen, w: Span) -> Result<(), String> {
    for (n, items) in got {
        let theirs = &want[n];
        let other: Vec<_> = theirs.keys().filter(|k| !items.contains_key(k)).collect();
        let mine: Vec<_> = (items.iter())
            .filter(|(k, i)| {
                !theirs.contains_key(k)
                    && !(i.end.is_none()
                        && every[n].get(k).is_some_and(|t| {
                            t.start == i.start && t.end.is_some_and(|e| e <= w.start)
                        }))
            })
            .map(|(k, _)| k)
            .collect();
        if !mine.is_empty() || !other.is_empty() {
            return Err(format!(
                "{n}: only derived {mine:?}, only unbroken {other:?}"
            ));
        }
        for (id, i) in items {
            let Some(t) = theirs.get(id) else {
                continue;
            };
            let same = match i.end {
                Some(_) => shown(i) == shown(t),
                None => i.start == t.start,
            };
            if !same {
                return Err(format!("{n}: {}\n  against {}", shown(i), shown(t)));
            }
        }
    }
    Ok(())
}

fn meets(i: &Item, w: Span) -> bool {
    i.start < w.end && i.end.is_none_or(|e| e > w.start)
}

/// Each analysis's items meeting `w`, by name, with the elements whose cells meet it: a pass
/// keeping several windows keeps elements meeting any.
fn in_window(items: impl Iterator<Item = (String, Vec<Item>)>, w: Span) -> Seen {
    let cell = |e: &escapement_tickwave_decode::Element| {
        e.cell.start < w.end && w.start < e.cell.end.max(e.cell.start + 1)
    };
    items
        .map(|(n, items)| {
            let kept = items.into_iter().filter(|i| meets(i, w)).map(|mut i| {
                for (_, es) in &mut i.seqs {
                    es.retain(cell);
                }
                i.seqs.retain(|(_, es)| !es.is_empty());
                (i.id, i)
            });
            (n, kept.collect())
        })
        .collect()
}

/// Every item one unbroken pass keeping all of them gives, by analysis.
fn unbroken(rec: &Arc<Recording>, recipe: &Recipe, reg: &Registry) -> Seen {
    let all = Span {
        start: Tick::MIN,
        end: Tick::MAX,
    };
    let mut h = bound(rec, recipe, reg, &[all]);
    h.run_until(|_| false).unwrap();
    let items = recipe.analyses.iter().map(|a| {
        let x = h.index(&a.id).unwrap();
        (
            a.id.clone(),
            h.store(x).items().values().cloned().collect::<Vec<_>>(),
        )
    });
    in_window(items, all)
}

/// `every`'s items meeting `w`, with the elements whose cells meet it.
fn of_window(every: &Seen, w: Span) -> Seen {
    in_window(
        every
            .iter()
            .map(|(n, items)| (n.clone(), items.values().cloned().collect())),
        w,
    )
}

fn frame_of<'b>(r: &Reading, record: &'b [u8], at: At) -> &'b [u8] {
    let (offset, len) = r.opened.frame_at(at.frame).unwrap();
    &record[offset as usize..offset as usize + len as usize]
}

/// The items of window `w` of `root`'s chain derived from checkpoint `at` of the record on a fresh
/// host, whose forward pass has not run, and whether the window settled.
fn derived(
    rec: &Arc<Recording>,
    recipe: &Recipe,
    reg: &Registry,
    record: &[u8],
    root: &str,
    w: Span,
    at: Option<At>,
) -> Seen {
    let mut h = bound(rec, recipe, reg, &[]);
    let opened = rec::Opened::open_whole(record, &expect(rec)).unwrap();
    let r = Reading::new(opened, &h, recipe);
    let root = h.index(root).unwrap();
    let at = at
        .or_else(|| r.latest_at(root, w.start))
        .expect("a checkpoint at or before");
    assert!(at.entry.consumed <= w.start);
    let d = r
        .derive(&mut h, root, w, at, frame_of(&r, record, at))
        .unwrap();
    assert_eq!(d.restored, Some(at.entry.consumed));
    h.run_until(|h| h.window_settled(d.window)).unwrap();
    let chain: Vec<String> = (recipe.analyses.iter())
        .filter(|a| h.window_run(d.window, h.index(&a.id).unwrap()).is_some())
        .map(|a| a.id.clone())
        .collect();
    let items = chain.iter().map(|n| {
        let a = h.index(n).unwrap();
        let run = h.window_run(d.window, a).unwrap();
        (
            n.clone(),
            run.store().items().values().cloned().collect::<Vec<_>>(),
        )
    });
    in_window(items, w)
}

/// Each analysis's density overview as `opened` reads it, in the writer's lists.
fn densities(opened: &rec::Opened) -> Vec<rec::Density> {
    (0..opened.densities())
        .map(|k| opened.density(k).unwrap().unwrap().to_density())
        .collect()
}

/// `rec` read and written again: its head, density overview and each checkpoint decoded and
/// encoded again into a record.
fn again(rec: &Recording, w: &record::Written) -> Vec<u8> {
    let opened = rec::Opened::open_whole(&w.record, &expect(rec)).unwrap();
    assert_eq!(opened.head, w.head);
    let density = densities(&opened);
    assert_eq!(density, w.density);
    let mut chains: Vec<rec::Chain> = vec![];
    for (k, f) in opened.head.frames.iter().enumerate() {
        let (offset, len) = opened.frame_at(k).unwrap();
        let bytes = &w.record[offset as usize..(offset + u64::from(len)) as usize];
        let cps = opened.checkpoints(k, bytes).unwrap();
        if chains.last().is_none_or(|c| c.wire != f.wire) {
            chains.push(rec::Chain {
                wire: f.wire,
                checkpoints: vec![],
            });
        }
        let chain = chains.last_mut().unwrap();
        for (e, c) in f.checkpoints.iter().zip(cps) {
            let bytes = rec::encode_checkpoint(&c, e.consumed).unwrap();
            chain.checkpoints.push((e.consumed, e.observed, bytes));
        }
    }
    let wired: Vec<_> = (w.chains.iter())
        .filter(|c| !c.checkpoints.is_empty())
        .cloned()
        .collect();
    assert_eq!(chains, wired);
    rec::record(&rec::payload(&opened.head, &density, &chains).unwrap().0)
}

#[test]
fn a_record_written_twice_is_the_same_bytes_and_read_then_written_again_the_same_record() {
    let (rec, recipe) = swd();
    let (jrec, jrecipe, jreg) = jtag();
    for (rec, recipe, reg) in [
        (rec.clone(), recipe, registry()),
        (jrec, jrecipe, jreg),
        (rec, Recipe::parse(LATE).unwrap(), with_late()),
    ] {
        let a = written(&rec, &recipe, &reg);
        let b = written(&rec, &recipe, &reg);
        assert_eq!(a.record, b.record, "the same bytes");
        assert!(a.stats.checkpoints >= 8, "{:?}", a.stats);
        assert_eq!(again(&rec, &a), a.record, "read and written again");
        // A chain all of summaries, as the clock's, has no checkpoints, and has its summaries.
        if let Some(clock) = a.head.analyses.iter().position(|x| x.id == "clock") {
            assert!(a.head.frames.iter().all(|f| f.wire as usize != clock));
            assert!(!a.head.analyses[clock].summaries.is_empty());
        }
    }
}

/// A decoder of a line's rises, each a pulse from the rise to 300 ticks after it, closed as soon as
/// read: so a checkpoint holds closed items that end past the input taken. A span from its first
/// rise to the end stays open, so a loss it declares where the line isn't known stays unsettled,
/// and every checkpoint after one holds it.
struct Late {
    next: Tick,
    window: Tick,
    eof: Option<Tick>,
    first: Option<Tick>,
    lost_from: Option<Tick>,
}

const PULSE: escapement_tickwave_decode::KindId = escapement_tickwave_decode::KindId(0);
const SPAN: escapement_tickwave_decode::KindId = escapement_tickwave_decode::KindId(1);

impl Decoder for Late {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        use escapement_tickwave_decode::{Observed, Status};
        if let Some(end) = self.eof {
            if let Some(f) = self.first {
                ex.out
                    .close(Id::new(SPAN, f), end.max(f + 1), Status::Complete);
            }
            if let Some(from) = self.lost_from.take()
                && from < end
            {
                ex.lost(from, end);
            }
            ex.finish(end);
            return Pause::Finished;
        }
        if let Some(w) = ex.reply() {
            for e in &w.events {
                match *e {
                    Observed::Start { level: None, .. } => {
                        self.lost_from.get_or_insert(w.from);
                    }
                    Observed::Unknown { at, .. } if w.end != Some(at) => {
                        self.lost_from.get_or_insert(at);
                    }
                    Observed::Known { at, .. } => {
                        if let Some(from) = self.lost_from.take()
                            && from < at
                        {
                            ex.lost(from, at);
                        }
                    }
                    Observed::Edge {
                        at, level: true, ..
                    } if self.lost_from.is_none() => {
                        if self.first.is_none() {
                            self.first = Some(at);
                            ex.out.open(Id::new(SPAN, at), None, at);
                        }
                        let id = Id::new(PULSE, at);
                        ex.out.open(id, None, at);
                        ex.out.close(id, at + 300, Status::Complete);
                    }
                    _ => {}
                }
            }
            self.next = w.upto;
            ex.frontier(w.upto);
            if let Some(end) = w.end {
                self.eof = Some(end);
                return Pause::Work;
            }
        }
        ex.request(escapement_tickwave_decode::Request::Window {
            from: self.next,
            upto: self.next + self.window,
        });
        Pause::Input
    }
    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(Late { ..*self }))
    }
    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        out.extend(self.next.to_le_bytes());
        for t in [self.eof, self.first, self.lost_from] {
            out.push(u8::from(t.is_some()));
            out.extend(t.unwrap_or(0).to_le_bytes());
        }
        true
    }
}

/// The registry with `Late` in it, as decoder `late`.
fn with_late() -> Registry {
    use escapement_tickwave_decode::{KindDecl, PortDecl, Schema};
    let schema =
        Schema::new(vec![KindDecl::new("pulse"), KindDecl::new("span")]).with_open_at_most(2);
    let def = Definition::new("late", 1, schema)
        .with_versions(1, 1)
        .with_ports([PortDecl::new("line")]);
    let entry = Entry::new(Arc::new(def), "Late", |window| {
        Box::new(move |_, local| {
            Box::new(Late {
                next: local.unwrap_or(0),
                window,
                eof: None,
                first: None,
                lost_from: None,
            }) as Box<dyn Decoder>
        })
    })
    .with_restorer(|window| {
        Box::new(move |_, bytes: &[u8]| {
            let fail = || escapement_tickwave_decode::StateError::new("not a late state");
            if bytes.len() != 8 + 3 * 9 {
                return Err(fail());
            }
            let tick = |b: &[u8]| Tick::from_le_bytes(b.try_into().unwrap());
            let maybe = |k: usize| match bytes[8 + 9 * k] {
                0 => Ok(None),
                1 => Ok(Some(tick(&bytes[9 + 9 * k..17 + 9 * k]))),
                _ => Err(fail()),
            };
            Ok(Box::new(Late {
                next: tick(&bytes[..8]),
                window,
                eof: maybe(0)?,
                first: maybe(1)?,
                lost_from: maybe(2)?,
            }) as Box<dyn Decoder>)
        })
    });
    let mut reg = registry();
    reg.decoders.push(entry);
    reg
}

const LATE: &str = r#"
[[decode]]
id = "late"
decoder = "late"
version = 1
inputs = { line = "SWCLK" }
"#;

#[test]
fn a_window_from_a_record_checkpoint_holds_the_items_an_unbroken_pass_holds_there() {
    for (rec, recipe, reg, root) in [
        {
            let (rec, recipe) = swd();
            (rec, recipe, registry(), "swd")
        },
        {
            let (rec, recipe, reg) = jtag();
            (rec, recipe, reg, "jtag")
        },
        {
            let (rec, _) = swd();
            (rec, Recipe::parse(LATE).unwrap(), with_late(), "late")
        },
    ] {
        let w = written(&rec, &recipe, &reg);
        let r = Reading::new(
            rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap(),
            &bound(&rec, &recipe, &reg, &[]),
            &recipe,
        );
        let host = bound(&rec, &recipe, &reg, &[]);
        let at = r.checkpoints(host.index(root).unwrap()).unwrap().to_vec();
        assert!(at.len() >= 4, "{root}: {} checkpoints", at.len());
        // From each checkpoint to the next; just after one, just before the next, between, and
        // across the next.
        let mut cases: Vec<(Span, Option<At>)> = (at.windows(2))
            .map(|p| {
                let (c, n) = (p[0].entry.consumed, p[1].entry.consumed);
                (Span { start: c, end: n }, Some(p[0]))
            })
            .collect();
        for k in [0, at.len() / 2, at.len() - 2] {
            let (c, n) = (at[k].entry.consumed, at[k + 1].entry.consumed);
            let step = ((n - c) / 8).max(2);
            cases.push((
                Span {
                    start: c,
                    end: c + step,
                },
                Some(at[k]),
            ));
            cases.push((
                Span {
                    start: n - step,
                    end: n - 1,
                },
                Some(at[k]),
            ));
            cases.push((
                Span {
                    start: c + 3 * step,
                    end: n + 2 * step,
                },
                Some(at[k]),
            ));
            cases.push((
                Span {
                    start: c + 3 * step,
                    end: c + 5 * step,
                },
                None,
            ));
        }
        let every = unbroken(&rec, &recipe, &reg);
        let (mut held, n) = (0, cases.len());
        for (window, at) in cases {
            let got = derived(&rec, &recipe, &reg, &w.record, root, window, at);
            held += usize::from(got.values().any(|v| !v.is_empty()));
            if let Err(e) = alike(&got, &of_window(&every, window), &every, window) {
                panic!("{root} {window:?} from {at:?}: {e}");
            }
        }
        assert!(held >= n / 2, "{root}: {held} windows hold items");
    }
}

#[test]
fn the_records_summaries_are_the_items_the_pass_closed_of_its_summary_kinds() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    let mut h = bound(&rec, &recipe, &reg, &[]);
    let ids: Vec<AnalysisId> = recipe
        .analyses
        .iter()
        .map(|a| h.index(&a.id).unwrap())
        .collect();
    for &a in &ids {
        h.hand_over(a);
    }
    let mut pass: BTreeMap<String, Vec<String>> = BTreeMap::new();
    loop {
        let more = h.step().unwrap();
        for &a in &ids {
            let schema = h.definition(a).schema.clone();
            for i in h.handed(a) {
                if schema.kind(i.id.kind).is_some_and(|k| k.summary) {
                    pass.entry(h.name(a).to_owned())
                        .or_default()
                        .push(shown(&i));
                }
            }
        }
        if !more {
            break;
        }
    }
    let host = bound(&rec, &recipe, &reg, &[]);
    let r = Reading::new(
        rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap(),
        &host,
        &recipe,
    );
    let mut got: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for a in &recipe.analyses {
        let items = r.summaries(host.index(&a.id).unwrap()).unwrap();
        if !items.is_empty() {
            got.insert(a.id.clone(), items.iter().map(shown).collect());
        }
    }
    for v in pass.values_mut() {
        v.sort();
    }
    for v in got.values_mut() {
        v.sort();
    }
    assert_eq!(got.keys().collect::<Vec<_>>(), ["clock", "sessions"]);
    assert_eq!(got, pass);
}

/// `reg` with decoder `name`'s definition changed by `change`.
fn changed(reg: &Registry, name: &str, change: impl Fn(&mut Definition)) -> Registry {
    let mut reg = reg.clone();
    for e in &mut reg.decoders {
        if e.definition.name == name {
            let mut d = (*e.definition).clone();
            change(&mut d);
            let (base, r) = (e.clone(), e.clone());
            *e = Entry::new(Arc::new(d), e.label.clone(), move |w| base.factory(w))
                .with_restorer(move |w| r.restorer(w).expect("every decoder here restores"));
        }
    }
    reg
}

#[test]
fn each_matching_rule_takes_or_leaves_its_part() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    let reading = |recipe: &Recipe, reg: &Registry, record: &[u8]| {
        let h = bound(&rec, recipe, reg, &[]);
        let r = Reading::new(
            rec::Opened::open_whole(record, &expect(&rec)).unwrap(),
            &h,
            recipe,
        );
        let each: BTreeMap<String, (bool, bool)> = (recipe.analyses.iter())
            .map(|a| {
                let id = h.index(&a.id).unwrap();
                (
                    a.id.clone(),
                    (r.summaries(id).is_ok(), r.density(id).is_ok()),
                )
            })
            .collect();
        let chains = |n: &str| r.checkpoints(h.index(n).unwrap()).map(|c| c.len());
        (each, chains("swd"), chains("clock"))
    };
    let all = |b: bool| -> BTreeMap<String, (bool, bool)> {
        ["swd", "adi", "mem", "sessions", "clock"]
            .iter()
            .map(|n| (n.to_string(), (b, b)))
            .collect()
    };
    let (each, swd, clock) = reading(&recipe, &reg, &w.record);
    assert_eq!(each, all(true));
    assert!(
        swd.as_ref().is_ok_and(|n| *n == w.stats.checkpoints),
        "{swd:?}"
    );
    assert_eq!(clock, Ok(0), "a chain of summaries has no checkpoints");

    // A setting bound otherwise: that analysis, and its chain's checkpoints, are left.
    let other = Recipe::parse(&SWD.replace(
        "inputs = { transfers = { analysis = \"swd\" } }\n\n[[decode]]\nid = \"clock\"",
        "inputs = { transfers = { analysis = \"swd\" } }\nsettings = { pause = \"21 ms\" }\n\n[[decode]]\nid = \"clock\"",
    ))
    .unwrap();
    let (each, swd, clock) = reading(&other, &reg, &w.record);
    let mut want = all(true);
    want.insert("sessions".into(), (false, false));
    assert_eq!(each, want);
    assert!(swd.is_err() && clock.is_ok());

    // The wire analysis bound otherwise: everything that reads it, near or far, too.
    let other = Recipe::parse(&SWD.replacen(
        "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }",
        "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\nsettings = { turnaround = 2 }",
        1,
    ))
    .unwrap();
    let (each, swd, _) = reading(&other, &reg, &w.record);
    let mut want = all(false);
    want.insert("clock".into(), (true, true));
    assert_eq!(each, want);
    assert!(swd.is_err());

    // Either deploy order leaves the SWD chain to a fresh pass.
    let old = changed(&reg, "swd", |d| d.output -= 1);
    let mut head = w.head.clone();
    head.analyses
        .iter_mut()
        .find(|a| a.id == "swd")
        .unwrap()
        .output -= 1;
    for a in &mut head.analyses {
        for item in &mut a.summaries {
            if let rec::ItemState::Closed {
                cause: c @ Some(0x1000..),
                ..
            } = &mut item.state
            {
                *c = (c.unwrap() & 0xfff).checked_sub(1);
            }
        }
    }
    let (payload, _) = rec::payload(&head, &w.density, &w.chains).unwrap();
    let previous = rec::record(&payload);
    for (reader, record) in [(&old, &w.record), (&reg, &previous)] {
        let (each, checkpoints, _) = reading(&recipe, reader, record);
        let mut want = all(false);
        want.insert("clock".into(), (true, true));
        assert_eq!(each, want);
        assert!(checkpoints.is_err());
    }

    // Another output version: the analysis and what reads it are left.
    let reg2 = changed(&reg, "adiv5", |d| d.output += 1);
    let (each, swd, _) = reading(&recipe, &reg2, &w.record);
    let mut want = all(true);
    want.insert("adi".into(), (false, false));
    want.insert("mem".into(), (false, false));
    assert_eq!(each, want);
    assert!(swd.is_err());

    // Another state version: summaries and density stand, the chain's checkpoints don't.
    let reg2 = changed(&reg, "mem-ap", |d| d.state += 1);
    let (each, swd, clock) = reading(&recipe, &reg2, &w.record);
    assert_eq!(each, all(true));
    assert!(swd.is_err() && clock.is_ok());

    // Another host version, later or earlier (as a record written before the spacing changed):
    // no chain's checkpoints.
    let opened = rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap();
    let density = densities(&opened);
    for host in [opened.head.host_version + 1, opened.head.host_version - 1] {
        let mut head = opened.head.clone();
        head.host_version = host;
        let (payload, _) = rec::payload(&head, &density, &w.chains).unwrap();
        let (each, swd, clock) = reading(&recipe, &reg, &rec::record(&payload));
        assert_eq!(each, all(true), "host version {host}");
        assert!(swd.is_err() && clock.is_err(), "host version {host}");
    }
}

/// The record matches analyses by id, whatever order the tables come in: a record written for one
/// order is taken whole for the recipe in another, two chains swapped and two siblings swapped, so
/// no pass runs.
#[test]
fn a_record_is_taken_whole_for_its_tables_in_another_order() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    let ids = |r: &Recipe| r.analyses.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&recipe), ["swd", "adi", "mem", "sessions", "clock"]);
    let at = |r: &Recipe, id: &str| r.analyses.iter().position(|a| a.id == id).unwrap();
    // The clock's chain first, and the sessions before ADIv5 and MEM-AP: both on SWD.
    let mut other = recipe.clone();
    let clock = other.analyses.remove(at(&other, "clock"));
    other.analyses.insert(0, clock);
    let sessions = other.analyses.remove(at(&other, "sessions"));
    other.analyses.insert(at(&other, "adi"), sessions);
    assert_eq!(ids(&other), ["clock", "swd", "sessions", "adi", "mem"]);
    let h = bound(&rec, &other, &reg, &[]);
    let r = Reading::new(
        rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap(),
        &h,
        &other,
    );
    for a in &other.analyses {
        let id = h.index(&a.id).unwrap();
        assert!(r.summaries(id).is_ok() && r.density(id).is_ok(), "{}", a.id);
    }
    let checkpoints = |n: &str| r.checkpoints(h.index(n).unwrap()).map(|c| c.len());
    assert_eq!(
        checkpoints("swd"),
        Ok(w.stats.checkpoints),
        "SWD's chain whole"
    );
    assert_eq!(checkpoints("clock"), Ok(0), "a chain of summaries has none");
}

/// The record's payload, as its record frames it.
fn payload_of(record: &[u8]) -> Vec<u8> {
    record[5..record.len() - 8].to_vec()
}

#[test]
fn a_record_of_another_version_or_content_or_broken_is_left_never_a_panic() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    let e = expect(&rec);
    let payload = payload_of(&w.record);
    // Another version, the one before the overview went by rows or a later one, and another
    // recording's content.
    for version in [1, 3] {
        let mut v = payload.clone();
        v[0] = version;
        assert!(rec::Opened::open_whole(&rec::record(&v), &e).is_err());
    }
    let mut other = e;
    other.content_id[3] ^= 1;
    let err = rec::Opened::open_whole(&w.record, &other).unwrap_err();
    assert!(err.0.contains("another recording"), "{err}");
    // The record's own check, cut short anywhere, and each of the prefix's lengths wrong.
    let mut flipped = w.record.clone();
    flipped[w.record.len() / 2] ^= 1;
    assert!(rec::Opened::open_whole(&flipped, &e).is_err());
    for n in (0..w.record.len()).step_by(97) {
        assert!(
            rec::Opened::open_whole(&w.record[..n], &e).is_err(),
            "cut to {n}"
        );
        assert!(
            rec::Opened::open_whole(&rec::record(&payload[..n.min(payload.len() - 1)]), &e)
                .is_err()
        );
    }
    for at in (2..22).step_by(4) {
        for d in [1u32, u32::MAX, 0x8000_0000] {
            let mut p = payload.clone();
            let n = u32::from_le_bytes(p[at..at + 4].try_into().unwrap()).wrapping_add(d);
            p[at..at + 4].copy_from_slice(&n.to_le_bytes());
            match rec::Opened::open_whole(&rec::record(&p), &e) {
                // The density overview's decoded length: its frame is refused, and every
                // analysis is without a density overview; the rest of the record stands.
                Ok(o) if at == 14 => {
                    assert!((0..o.densities()).all(|k| matches!(o.density(k), Some(Err(_)))))
                }
                Ok(_) => panic!("length at {at} read"),
                Err(_) => {}
            }
        }
    }
    // Two checkpoints of a chain at the same input.
    let mut chains = w.chains.clone();
    let c = &mut (chains.iter_mut())
        .find(|c| c.checkpoints.len() >= 2)
        .unwrap()
        .checkpoints;
    c[1].0 = c[0].0;
    assert!(
        rec::payload(&w.head, &w.density, &chains).is_err(),
        "a writer holds the head it states as a reader does"
    );
    // A byte changed anywhere, the record framed again: refused, or read and used, without a
    // panic. A changed frame leaves its chain.
    let stride = (payload.len() / 300).max(1);
    let h = bound(&rec, &recipe, &reg, &[]);
    let root = h.index("swd").unwrap();
    let mut used = 0;
    for at in (0..payload.len()).step_by(stride) {
        for flip in [0x01u8, 0x80] {
            let mut p = payload.clone();
            p[at] ^= flip;
            let record = rec::record(&p);
            let Ok(opened) = rec::Opened::open_whole(&record, &e) else {
                continue;
            };
            used += 1;
            let r = Reading::new(opened, &h, &recipe);
            for a in &recipe.analyses {
                let _ = r.summaries(h.index(&a.id).unwrap());
            }
            if let Ok(cps) = r.checkpoints(root) {
                for c in cps.iter().step_by(7) {
                    let mut h2 = bound(&rec, &recipe, &reg, &[]);
                    let w = Span {
                        start: c.entry.consumed,
                        end: c.entry.consumed + 2000,
                    };
                    if let Ok(d) = r.derive(&mut h2, root, w, *c, frame_of(&r, &record, *c)) {
                        let _ = h2.run_until(|h| h.window_settled(d.window));
                    }
                }
            }
        }
    }
    assert!(used > 0, "some changes leave the record readable");
}

/// A decoder that says whether its first turn after it was made came with a reply.
struct First {
    inner: Box<dyn Decoder>,
    seen: Arc<Mutex<Vec<bool>>>,
    first: bool,
}

impl Decoder for First {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        if std::mem::take(&mut self.first) {
            let reply = ex.reply();
            self.seen.lock().unwrap().push(reply.is_some());
            assert!(
                reply.is_none(),
                "a restored decoder's first turn has no reply"
            );
        }
        self.inner.turn(ex)
    }
    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(First {
            inner: self.inner.save()?,
            seen: self.seen.clone(),
            first: self.first,
        }))
    }
    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        self.inner.write_state(out)
    }
}

#[test]
fn a_chain_restored_from_a_record_checkpoint_has_no_reply_on_its_first_turn_and_asks_again() {
    // All of these take turns.
    let (rec, recipe, reg) = jtag();
    let w = written(&rec, &recipe, &reg);
    let mut h = bound(&rec, &recipe, &reg, &[]);
    let r = Reading::new(
        rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap(),
        &h,
        &recipe,
    );
    let seen: Arc<Mutex<Vec<bool>>> = Arc::default();
    for a in &recipe.analyses {
        let entry = reg.find(&a.decoder, a.version);
        let inner: Restorer = entry.unwrap().restorer(recipe::window(&rec)).unwrap();
        let seen = seen.clone();
        let wrapped: Restorer = Box::new(move |b, bytes| {
            Ok(Box::new(First {
                inner: inner(b, bytes)?,
                seen: seen.clone(),
                first: true,
            }) as Box<dyn Decoder>)
        });
        h.set_restorer(h.index(&a.id).unwrap(), wrapped);
    }
    let root = h.index("jtag").unwrap();
    let at = r.checkpoints(root).unwrap()[3];
    let window = Span {
        start: at.entry.consumed,
        end: at.entry.consumed + 50_000,
    };
    let d = r
        .derive(&mut h, root, window, at, frame_of(&r, &w.record, at))
        .unwrap();
    h.run_until(|h| h.window_settled(d.window)).unwrap();
    let jtag = h.window_run(d.window, root).unwrap();
    assert!(
        jtag.consumed() >= window.end,
        "it read on from the checkpoint"
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 4, "each restored decoder took a turn");
    assert!(seen.iter().all(|s| !s));
}

#[test]
fn the_density_overview_counts_each_row_the_pass_closed_where_its_items_start() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    let binding = recipe
        .bind(
            &reg,
            &rec,
            recipe::window(&rec),
            &[],
            HostOptions::default(),
        )
        .unwrap();
    let mut h = binding.host;
    for b in &binding.analyses {
        h.tally(b.id);
    }
    let mut closed: Vec<Vec<escapement_tickwave_decode::Closed>> =
        vec![vec![]; recipe.analyses.len()];
    loop {
        let more = h.step().unwrap();
        for (k, b) in binding.analyses.iter().enumerate() {
            closed[k].extend(h.closed(b.id));
        }
        if !more {
            break;
        }
    }
    let length = rec.length();
    use rec::CountOf::{Children, Conditions, Tops};
    type Counts = BTreeMap<(u8, rec::CountOf), BTreeMap<u64, u64>>;
    for (k, b) in binding.analyses.iter().enumerate() {
        let d = &w.density[k];
        let schema = &h.definition(b.id).schema;
        let shift = |row: usize| {
            (d.rows.iter())
                .find(|r| usize::from(r.row) == row)
                .map(|r| r.shift)
        };
        let mut want: Counts = BTreeMap::new();
        for c in &closed[k] {
            let kind = schema.kind(c.id.kind).unwrap();
            if kind.summary {
                continue;
            }
            let s = shift(kind.row).expect("a row for each kind that closed an item");
            let at = (b.map.axis(c.start).unwrap().clamp(0, length - 1) as u64) >> s;
            let cond =
                c.unknown || matches!(c.status, escapement_tickwave_decode::Status::Incomplete(_));
            let starts = if c.parent.is_none() { Tops } else { Children };
            let mut add = |of| {
                *(want.entry((kind.row as u8, of)).or_default())
                    .entry(at)
                    .or_default() += 1
            };
            add(starts);
            if cond {
                add(Conditions);
            }
        }
        let got: Counts = (d.rows.iter())
            .flat_map(|r| {
                (r.counts.iter()).map(|c| ((r.row, c.of), c.buckets.iter().copied().collect()))
            })
            .collect();
        assert_eq!(got, want, "{}", recipe.analyses[k].id);
        // Summaries have no counts, and a row with none is left out.
        if schema.kinds.iter().all(|k| k.summary) {
            assert!(d.rows.is_empty());
        }
        assert!(d.rows.iter().all(|r| !r.counts.is_empty()));
    }
    // Far from 2^21 buckets, each row of the SWD chain's analyses counts at the chain's shift.
    let swd = w.density[0].rows[0].shift;
    assert!(swd > 0);
    for d in &w.density[..4] {
        assert!(d.rows.iter().all(|r| r.shift == swd));
    }
    // At the default spacing the chain's work takes far fewer buckets: its shift is coarser than
    // the finest the length allows, and each of its rows counts there too.
    let finest = (0..=rec::MAX_SHIFT)
        .find(|&s| (length as u64).div_ceil(1 << s) <= 1 << 24)
        .unwrap();
    let w = record::write(&rec, &recipe, &reg).unwrap();
    let swd = w.density[0].rows[0].shift;
    assert!(swd > finest);
    for d in &w.density[..4] {
        assert!(d.rows.iter().all(|r| r.shift == swd));
    }
}

#[test]
fn a_checkpoint_that_breaks_a_rule_leaves_its_chain_and_the_rest_of_the_record_stands() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    let e = expect(&rec);
    // A byte of the first checkpoint frame changed: the head reads, the frame doesn't.
    let opened = rec::Opened::open_whole(&w.record, &e).unwrap();
    let (offset, len) = opened.frame_at(0).unwrap();
    let mut broken = w.record.clone();
    broken[(offset + u64::from(len) / 2) as usize] ^= 0x10;
    let broken = rec::record(&payload_of(&broken));
    let mut h = bound(&rec, &recipe, &reg, &[]);
    let r = Reading::new(rec::Opened::open_whole(&broken, &e).unwrap(), &h, &recipe);
    assert_eq!(
        r.stale(&recipe),
        None,
        "current until a checkpoint is fetched"
    );
    let root = h.index("swd").unwrap();
    let at = r.checkpoints(root).unwrap()[0];
    let span = Span {
        start: at.entry.consumed,
        end: at.entry.consumed + 1000,
    };
    assert!(
        r.derive(&mut h, root, span, at, frame_of(&r, &broken, at))
            .is_err()
    );
    let why = r.checkpoints(root).unwrap_err();
    assert!(why.contains("broke"), "{why}");
    let stale = r.stale(&recipe).expect("broken");
    assert_eq!(
        (stale.analysis.as_str(), stale.fault),
        ("swd", Fault::Broken)
    );
    assert!(r.latest_at(root, Tick::MAX).is_none());
    let sessions = h.index("sessions").unwrap();
    assert!(
        !r.summaries(sessions).unwrap().is_empty(),
        "the summaries stand"
    );
    assert!(r.density(root).is_ok(), "the density overview stands");

    // A checkpoint whose decoder's state its decoder refuses, or whose items break a rule.
    let opened = rec::Opened::open_whole(&w.record, &e).unwrap();
    let entry = opened.head.frames[0].checkpoints[1];
    let (offset, len) = opened.frame_at(0).unwrap();
    let frame = &w.record[offset as usize..(offset + u64::from(len)) as usize];
    let good = opened.checkpoints(0, frame).unwrap()[1].clone();
    let h = bound(&rec, &recipe, &reg, &[]);
    h.checkpoint_from_data(root, entry.consumed, entry.observed, &good)
        .unwrap();
    let mut bad = good.clone();
    bad.analyses[0].decoder.truncate(3);
    assert!(
        h.checkpoint_from_data(root, entry.consumed, entry.observed, &bad)
            .is_err()
    );
    let mut bad = good.clone();
    bad.analyses.pop();
    assert!(
        h.checkpoint_from_data(root, entry.consumed, entry.observed, &bad)
            .is_err()
    );
    let mut bad = good.clone();
    let item = (bad.analyses.iter_mut())
        .find_map(|a| a.items.first_mut())
        .unwrap();
    item.id.kind = 999;
    assert!(
        h.checkpoint_from_data(root, entry.consumed, entry.observed, &bad)
            .is_err()
    );
    let mut bad = good.clone();
    let item = (bad.analyses.iter_mut())
        .find_map(|a| a.items.first_mut())
        .unwrap();
    item.fields.push(rec::Field {
        field: 63,
        value: rec::Value::Flag(true),
        span: None,
        driver: None,
    });
    assert!(
        h.checkpoint_from_data(root, entry.consumed, entry.observed, &bad)
            .is_err()
    );
    // An open item whose parent isn't an open item: its schema's parent kind, but no such item.
    let mut bad = good.clone();
    let item = (bad.analyses.iter_mut())
        .find_map(|a| {
            (a.items.iter_mut())
                .find(|i| matches!(i.state, rec::ItemState::Open { .. }) && i.parent.is_some())
        })
        .expect("an open item with a parent");
    item.parent.as_mut().unwrap().disc = u32::MAX;
    assert!(
        h.checkpoint_from_data(root, entry.consumed, entry.observed, &bad)
            .is_err()
    );
    // More items open than an analysis's schema allows.
    let mut chain: Vec<AnalysisId> = (["swd", "adi", "mem", "sessions"].iter())
        .map(|n| h.index(n).unwrap())
        .collect();
    chain.sort();
    let mut bad = good.clone();
    let (k, open) = (bad.analyses.iter().enumerate())
        .find_map(|(k, a)| {
            let i = (a.items.iter())
                .find(|i| i.parent.is_none() && matches!(i.state, rec::ItemState::Open { .. }))?;
            Some((k, i.clone()))
        })
        .expect("an open item with no parent");
    for d in 0..h.definition(chain[k]).schema.open_at_most as u32 {
        bad.analyses[k].items.push(rec::Item {
            id: rec::Id {
                disc: u32::MAX - d,
                ..open.id
            },
            ..open.clone()
        });
    }
    assert!(
        h.checkpoint_from_data(root, entry.consumed, entry.observed, &bad)
            .is_err()
    );
}

/// A checkpoint its frame decodes but that breaks a rule as it is restored leaves its chain without
/// checkpoints, as a frame that doesn't decode does: here one the frame lacks. Restoring several
/// of a frame stops at it.
#[test]
fn a_checkpoint_that_breaks_a_rule_as_it_restores_leaves_its_chain() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    let h = bound(&rec, &recipe, &reg, &[]);
    let r = Reading::new(
        rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap(),
        &h,
        &recipe,
    );
    let root = h.index("swd").unwrap();
    let at = r.checkpoints(root).unwrap()[0];
    let frame = frame_of(&r, &w.record, at);
    let lacking = At {
        index: usize::MAX,
        ..at
    };
    let restored = r.restore_frame(&h, root, &[lacking, at], frame);
    assert!(
        restored.len() == 1 && restored[0].is_err(),
        "stops at the first"
    );
    let why = r.checkpoints(root).unwrap_err();
    assert!(why.contains("broke"), "{why}");
    assert!(r.latest_at(root, Tick::MAX).is_none());
    assert!(
        r.checkpoint(&h, root, at, frame).is_err(),
        "nor another of its checkpoints"
    );
}

#[test]
fn a_checkpoint_is_taken_only_where_the_chain_is_quiet_and_restores_from_a_host_keeping_items() {
    let (rec, recipe) = swd();
    let reg = registry();
    let all = Span {
        start: Tick::MIN,
        end: Tick::MAX,
    };
    let mut h = bound(&rec, &recipe, &reg, &[all]);
    let fresh = bound(&rec, &recipe, &reg, &[]);
    let root = h.index("swd").unwrap();
    let (mut busy, mut restored) = (0, 0);
    while h.step().unwrap() {
        if !h.quiet_below(root) {
            busy += 1;
            assert!(
                h.checkpoint_data(root).is_err(),
                "a stacked analysis has work"
            );
            continue;
        }
        // The store keeps closed items behind the input taken; a checkpoint leaves them out.
        let consumed = h.consumed(root);
        let behind = (h.store(root).items().values()).any(|i| i.end.is_some_and(|e| e <= consumed));
        if restored < 8
            && behind
            && let Ok((c, o, data)) = h.checkpoint_data(root)
        {
            fresh.checkpoint_from_data(root, c, o, &data).unwrap();
            restored += 1;
        }
    }
    assert!(
        busy > 0 && restored == 8,
        "{busy} busy, {restored} restored"
    );
}

#[test]
fn a_summary_item_its_schema_refuses_leaves_its_analysis_without_summaries_and_the_rest_stands() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    // A field the sessions' schema doesn't declare, on one of their summary items.
    let mut head = w.head.clone();
    let at = |id: &str| head.analyses.iter().position(|a| a.id == id).unwrap();
    let k = at("sessions");
    head.analyses[k].summaries[0].fields.push(rec::Field {
        field: 63,
        value: rec::Value::Flag(true),
        span: None,
        driver: None,
    });
    let (payload, _) = rec::payload(&head, &w.density, &w.chains).unwrap();
    let broken = rec::record(&payload);
    let h = bound(&rec, &recipe, &reg, &[]);
    let r = Reading::new(
        rec::Opened::open_whole(&broken, &expect(&rec)).unwrap(),
        &h,
        &recipe,
    );
    let id = |n: &str| h.index(n).unwrap();
    assert!(r.summaries(id("sessions")).is_err());
    assert!(
        r.density(id("sessions")).is_ok(),
        "its density overview stands"
    );
    assert!(
        r.analysis(id("sessions")).is_ok(),
        "the analysis is still matched"
    );
    assert!(
        !r.summaries(id("clock")).unwrap().is_empty(),
        "another analysis's summaries stand"
    );
    let swd = id("swd");
    assert_eq!(r.checkpoints(swd).unwrap().len(), w.stats.checkpoints);

    // A summary item of a kind that isn't a summary kind, and a density row of summary kinds
    // alone.
    let schema = &h.definition(id("sessions")).schema;
    let kind = |summary: bool| {
        (schema.kinds.iter())
            .position(|k| k.summary == summary)
            .unwrap() as u16
    };
    let mut head = w.head.clone();
    let mut item = head.analyses[k].summaries[0].clone();
    item.id.kind = kind(false);
    item.fields.clear();
    item.links.clear();
    item.parent = None;
    head.analyses[k].summaries.push(item);
    head.analyses[k].summaries.sort_by_key(|i| i.id);
    let mut density = w.density.clone();
    let row = schema.kinds[usize::from(kind(true))].row as u8;
    assert!(
        (schema.kinds.iter()).all(|k| k.row as u8 != row || k.summary),
        "a row of summary kinds alone"
    );
    let rows = &mut density[k].rows;
    rows.push(rec::RowDensity {
        row,
        shift: rows[0].shift,
        counts: vec![rec::Count {
            of: rec::CountOf::Tops,
            buckets: vec![(0, 1)],
        }],
    });
    rows.sort_by_key(|r| r.row);
    let (payload, _) = rec::payload(&head, &density, &w.chains).unwrap();
    let r = Reading::new(
        rec::Opened::open_whole(&rec::record(&payload), &expect(&rec)).unwrap(),
        &h,
        &recipe,
    );
    assert!(r.summaries(id("sessions")).is_err());
    assert!(r.density(id("sessions")).is_err());
    assert!(r.summaries(id("clock")).is_ok() && r.density(swd).is_ok());
}

#[test]
fn a_refused_density_frame_leaves_every_analysis_without_an_overview_and_the_rest_stands() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    // The payload's prefix: u16 version; u32 frames, head length, head frame length, density
    // length and density frame length; a u32 for each frame. Then the head frame and the density
    // frame.
    let mut payload = payload_of(&w.record);
    let u32_at = |p: &[u8], at: usize| u32::from_le_bytes(p[at..at + 4].try_into().unwrap());
    let frames = u32_at(&payload, 2) as usize;
    let (head_frame, density_frame) = (u32_at(&payload, 10), u32_at(&payload, 18));
    let density_at = 22 + 4 * frames + head_frame as usize;
    payload[density_at + density_frame as usize / 2] ^= 0x10;
    let broken = rec::record(&payload);
    let h = bound(&rec, &recipe, &reg, &[]);
    let r = Reading::new(
        rec::Opened::open_whole(&broken, &expect(&rec)).unwrap(),
        &h,
        &recipe,
    );
    for a in &recipe.analyses {
        let x = h.index(&a.id).unwrap();
        assert!(r.density(x).is_err(), "{}'s overview", a.id);
        assert!(r.summaries(x).is_ok(), "{}'s summaries", a.id);
    }
    let swd = h.index("swd").unwrap();
    assert_eq!(r.checkpoints(swd).unwrap().len(), w.stats.checkpoints);
}

/// Each checkpoint of `w`'s chain of wire analysis `wire`, decoded, with its head entry.
fn checkpoints_of(
    rec: &Recording,
    w: &record::Written,
    wire: usize,
) -> Vec<(rec::Entry, rec::Checkpoint)> {
    let o = rec::Opened::open_whole(&w.record, &expect(rec)).unwrap();
    let mut out = vec![];
    for (k, f) in o.head.frames.iter().enumerate() {
        if f.wire as usize != wire {
            continue;
        }
        let (offset, len) = o.frame_at(k).unwrap();
        let bytes = &w.record[offset as usize..(offset + u64::from(len)) as usize];
        out.extend(
            f.checkpoints
                .iter()
                .copied()
                .zip(o.checkpoints(k, bytes).unwrap()),
        );
    }
    out
}

#[test]
fn a_checkpoint_holding_losses_restores_them_and_a_window_across_them_holds_the_passs_items() {
    let (rec, _) = swd();
    let (recipe, reg) = (Recipe::parse(LATE).unwrap(), with_late());
    let w = written(&rec, &recipe, &reg);
    let lossy: Vec<_> = (checkpoints_of(&rec, &w, 0).into_iter())
        .filter(|(_, c)| !c.analyses[0].run.lost.is_empty())
        .collect();
    assert!(lossy.len() >= 3, "{} checkpoints hold losses", lossy.len());
    let (gap_from, gap_to) = lossy[0].1.analyses[0].run.lost[0];
    assert!(gap_to > gap_from && gap_to <= lossy[0].0.consumed);
    let every = unbroken(&rec, &recipe, &reg);
    let mut h = bound(&rec, &recipe, &reg, &[]);
    let r = Reading::new(
        rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap(),
        &h,
        &recipe,
    );
    let root = h.index("late").unwrap();
    let all = r.checkpoints(root).unwrap().to_vec();
    for (e, c) in &lossy[..3] {
        let at = *all.iter().find(|a| a.entry == *e).unwrap();
        // From the checkpoint, over the stretch that holds the loss behind it and past it.
        let span = Span {
            start: e.consumed,
            end: e.consumed + 200_000,
        };
        let d = r
            .derive(&mut h, root, span, at, frame_of(&r, &w.record, at))
            .unwrap();
        h.run_until(|h| h.window_settled(d.window)).unwrap();
        let run = h.window_run(d.window, root).unwrap();
        let lost: Vec<(Tick, Tick)> = run.lost().iter().map(|s| (s.start, s.end)).collect();
        assert_eq!(
            lost, c.analyses[0].run.lost,
            "the losses restored, still unsettled"
        );
        let items = run.store().items().values().cloned().collect::<Vec<_>>();
        let got = in_window([("late".to_owned(), items)].into_iter(), span);
        alike(&got, &of_window(&every, span), &every, span).unwrap();
        h.retire(d.window);
    }
    // A closed item that ends at or before the input taken.
    let (e, c) = &lossy[0];
    let mut bad = c.clone();
    let end = (bad.analyses[0].items.iter_mut())
        .find_map(|i| match &mut i.state {
            rec::ItemState::Closed { end, .. } if i.start <= e.consumed => Some(end),
            _ => None,
        })
        .expect("a closed item that ends past the input taken");
    *end = e.consumed;
    assert!(
        h.checkpoint_from_data(root, e.consumed, e.observed, &bad)
            .is_err()
    );
    // More losses than the host holds: refused, and taken by a host that holds as many.
    let mut held = c.clone();
    held.analyses[0].recent.clear();
    let lost = held.analyses[0].run.lost.len();
    for (at_most, ok) in [(lost - 1, false), (lost, true)] {
        let mut o = HostOptions::default();
        o.recent_at_most = at_most;
        let h = (recipe.bind(&reg, &rec, recipe::window(&rec), &[], o))
            .unwrap()
            .host;
        let r = h.checkpoint_from_data(root, e.consumed, e.observed, &held);
        assert_eq!(r.is_ok(), ok, "{lost} losses, {at_most} held");
    }
}

#[test]
fn a_restored_run_refuses_to_open_again_an_id_it_holds_as_recent_as_the_live_host_does() {
    use escapement_tickwave_decode::{Batch, Op, Refusal, Refused};
    let (rec, recipe, reg) = jtag();
    let w = written(&rec, &recipe, &reg);
    let (e, c) = (checkpoints_of(&rec, &w, 0).into_iter())
        .find(|(_, c)| !c.analyses[0].recent.is_empty())
        .expect("a checkpoint holding recent ids");
    let mut h = bound(&rec, &recipe, &reg, &[]);
    let root = h.index("jtag").unwrap();
    let cut = h
        .checkpoint_from_data(root, e.consumed, e.observed, &c)
        .unwrap();
    let span = Span {
        start: e.consumed,
        end: e.consumed + 1_000,
    };
    let d = h.derive_from(root, span, &cut).unwrap();
    let run = h.window_run(d.window, root).unwrap().id();
    let recent = c.analyses[0].recent[0];
    let id = Id {
        anchor: recent.anchor,
        kind: escapement_tickwave_decode::KindId(recent.kind),
        disc: recent.disc,
    };
    let open = |id: Id| Op::Open {
        id,
        parent: None,
        start: id.anchor,
    };
    let refused = h.submit(Batch::new(run, 0, vec![open(id)]));
    assert!(
        matches!(
            refused,
            Err(Refusal::Lifecycle {
                why: Refused::Reopened,
                ..
            })
        ),
        "{refused:?}"
    );
    // The live host's forward run where it took the checkpoint, its next batch's number read from
    // the refusal of a wrong one: the same open refused alike.
    let mut live = bound(&rec, &recipe, &reg, &[]);
    let lr = live.index("jtag").unwrap();
    while live.consumed(lr) < e.consumed {
        assert!(live.step().unwrap());
    }
    assert_eq!(live.consumed(lr), e.consumed);
    let forward = live.run_id(lr);
    let Err(Refusal::BatchOrder { expected, .. }) =
        live.submit(Batch::new(forward, u64::MAX, vec![open(id)]))
    else {
        panic!("a batch out of order");
    };
    let refused = live.submit(Batch::new(forward, expected, vec![open(id)]));
    assert!(
        matches!(
            refused,
            Err(Refusal::Lifecycle {
                why: Refused::Reopened,
                ..
            })
        ),
        "live: {refused:?}"
    );
    let fresh = Id {
        disc: id.disc + 1_000,
        ..id
    };
    let mut d2 = bound(&rec, &recipe, &reg, &[]);
    let cut2 = d2
        .checkpoint_from_data(root, e.consumed, e.observed, &c)
        .unwrap();
    let w2 = d2.derive_from(root, span, &cut2).unwrap();
    let run2 = d2.window_run(w2.window, root).unwrap().id();
    assert!(
        d2.submit(Batch::new(run2, 0, vec![open(fresh)])).is_ok(),
        "an id it doesn't hold is opened"
    );
    // More recent ids than the host holds: refused, and taken by a host that holds as many.
    let held = c.analyses.iter().map(|a| a.recent.len()).max().unwrap();
    assert!(c.analyses.iter().all(|a| a.run.lost.len() < held));
    for (at_most, ok) in [(held - 1, false), (held, true)] {
        let mut o = HostOptions::default();
        o.recent_at_most = at_most;
        let h = (recipe.bind(&reg, &rec, recipe::window(&rec), &[], o))
            .unwrap()
            .host;
        let r = h.checkpoint_from_data(root, e.consumed, e.observed, &c);
        assert_eq!(r.is_ok(), ok, "{held} recent ids, {at_most} held");
    }
}

#[test]
fn a_recipe_listing_an_analysis_before_what_it_reads_writes_the_same_record_and_any_order_reads_it()
{
    let (rec, recipe) = swd();
    let reg = registry();
    let at = |ids: &[&str]| Recipe {
        analyses: (ids.iter())
            .map(|id| {
                recipe
                    .analyses
                    .iter()
                    .find(|a| a.id == *id)
                    .unwrap()
                    .clone()
            })
            .collect(),
    };
    // MEM-AP before the ADIv5 it reads: the record lists ADIv5 first, as the recipe in order does.
    let before = at(&["swd", "mem", "adi", "sessions", "clock"]);
    let w = written(&rec, &recipe, &reg);
    assert_eq!(
        written(&rec, &before, &reg).record,
        w.record,
        "the same bytes"
    );
    let order: Vec<&str> = w.head.analyses.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(order, ["swd", "adi", "mem", "sessions", "clock"]);
    // Read with tables in another order: each analysis matched by id, and a window derived from
    // each checkpoint of the SWD chain holds what an unbroken pass holds there. The host takes the
    // analyses in another order, so a window settles after other turns: an item one holds open
    // another may have closed, each as `alike` allows.
    let other = at(&["clock", "mem", "sessions", "adi", "swd"]);
    let every = unbroken(&rec, &recipe, &reg);
    for recipe_read in [&before, &other] {
        let h = bound(&rec, recipe_read, &reg, &[]);
        let r = Reading::new(
            rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap(),
            &h,
            recipe_read,
        );
        for a in &recipe_read.analyses {
            let x = h.index(&a.id).unwrap();
            assert!(r.summaries(x).is_ok() && r.density(x).is_ok(), "{}", a.id);
        }
        let root = h.index("swd").unwrap();
        assert_eq!(r.checkpoints(root).unwrap().len(), w.stats.checkpoints);
        let mut held = 0;
        for at in r.checkpoints(root).unwrap().iter().step_by(3) {
            let span = Span {
                start: at.entry.consumed,
                end: at.entry.consumed + 20_000,
            };
            let got = derived(&rec, recipe_read, &reg, &w.record, "swd", span, Some(*at));
            held += usize::from(got.values().any(|v| !v.is_empty()));
            if let Err(e) = alike(&got, &of_window(&every, span), &every, span) {
                panic!("{span:?}: {e}");
            }
        }
        assert!(held >= 4, "{held} windows hold items");
    }
}

/// A chain held takes no turns, so no forward pass runs over it, while a window derived beside it
/// from the record's checkpoint settles and another chain runs. Let go, it runs from where it was
/// held; a run that replaces it, as a change of its settings starts, isn't held.
#[test]
fn a_held_chain_runs_no_pass_while_a_window_derives_beside_it() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    let mut h = bound(&rec, &recipe, &reg, &[]);
    let r = Reading::new(
        rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap(),
        &h,
        &recipe,
    );
    let [swd, sessions, clock] = ["swd", "sessions", "clock"].map(|n| h.index(n).unwrap());
    assert!(
        h.hold(sessions, true).is_err(),
        "a stacked analysis isn't a chain's root"
    );
    h.hold(swd, true).unwrap();
    assert!(h.held(swd) && h.held(sessions) && !h.held(clock));
    let at = r.checkpoints(swd).unwrap()[2];
    let span = Span {
        start: at.entry.consumed + 1_000,
        end: at.entry.consumed + 20_000,
    };
    let d = (r.derive(&mut h, swd, span, at, frame_of(&r, &w.record, at))).unwrap();
    h.run_until(|_| false).unwrap();
    assert!(h.window_settled(d.window));
    let run = h.window_run(d.window, swd).unwrap();
    assert!(!run.store().items().is_empty(), "the window decoded");
    assert!(h.finished(clock).is_some(), "the clock's chain ran");
    assert_eq!(h.consumed(swd), Tick::MIN, "the held chain didn't");
    assert_eq!((h.finished(swd), h.finished(sessions)), (None, None));
    h.hold(swd, false).unwrap();
    h.run_until(|_| false).unwrap();
    assert!(h.finished(swd).is_some() && h.finished(sessions).is_some());
    h.hold(swd, true).unwrap();
    let before = h.run_id(swd);
    let turnaround = escapement_tickwave_decode::Setting::Int(2);
    h.rebind(swd, &[("turnaround", turnaround)]).unwrap();
    assert!(h.run_id(swd) != before && !h.held(swd) && !h.held(sessions));
    assert!(h.step().unwrap(), "the new run takes turns");
}

/// Where a window derived from the record holds a session and its group open across its end, the
/// record's closed items take their places once the window takes no more turns, each a change its
/// store's log names; while the window runs, nothing changes. The summaries' own store holds
/// every one, closed.
#[test]
fn a_windows_open_summaries_take_the_records_closed_items_once_it_has_settled() {
    let (rec, recipe) = swd();
    let reg = registry();
    let w = written(&rec, &recipe, &reg);
    let mut h = bound(&rec, &recipe, &reg, &[]);
    let r = Reading::new(
        rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap(),
        &h,
        &recipe,
    );
    let (swd, sessions) = (h.index("swd").unwrap(), h.index("sessions").unwrap());
    h.hold(swd, true).unwrap();
    let summaries = r.summaries(sessions).unwrap().to_vec();
    // The second session's, a few transfers into its middle.
    let second = (summaries.iter())
        .filter(|i| i.id.kind == escapement_tickwave_decoders::sessions::SESSION)
        .nth(1)
        .unwrap();
    let mid = (second.start + second.end.unwrap()) / 2;
    let at = r.latest_at(swd, mid).unwrap();
    assert!(
        at.entry.consumed > second.start,
        "a checkpoint inside the session"
    );
    let span = Span {
        start: mid,
        end: mid + 5_000,
    };
    let d = (r.derive(&mut h, swd, span, at, frame_of(&r, &w.record, at))).unwrap();
    assert_eq!(
        r.close_summaries(&mut h, d.window),
        0,
        "while the window runs"
    );
    h.run_until(|h| h.window_settled(d.window)).unwrap();
    let summary = |i: &&Item| {
        i.id.kind == escapement_tickwave_decoders::sessions::SESSION
            || i.id.kind == escapement_tickwave_decoders::sessions::GROUP
    };
    let store = h.window_run(d.window, sessions).unwrap().store();
    let open: Vec<Id> = (store.items().values())
        .filter(summary)
        .filter(|i| i.end.is_none())
        .map(|i| i.id)
        .collect();
    assert!(open.contains(&second.id) && open.len() >= 2, "{open:?}");
    let since = store.revision();
    assert_eq!(r.close_summaries(&mut h, d.window), open.len());
    let store = h.window_run(d.window, sessions).unwrap().store();
    for id in &open {
        let want = summaries.iter().find(|s| s.id == *id).unwrap();
        assert_eq!(shown(&store.items()[id]), shown(want));
    }
    let changed = store.changed_since(since).unwrap();
    assert!(open.iter().all(|id| changed.contains(id)), "{changed:?}");
    assert_eq!(store.open_count() + open.len(), {
        let mut h2 = bound(&rec, &recipe, &reg, &[]);
        h2.hold(swd, true).unwrap();
        let d2 = (r.derive(&mut h2, swd, span, at, frame_of(&r, &w.record, at))).unwrap();
        h2.run_until(|h| h.window_settled(d2.window)).unwrap();
        h2.window_run(d2.window, sessions)
            .unwrap()
            .store()
            .open_count()
    });
    assert_eq!(r.close_summaries(&mut h, d.window), 0, "once");
    let own = r.summary_store(sessions).unwrap();
    let got: Vec<String> = own.items().values().map(shown).collect();
    let mut want: Vec<String> = summaries.iter().map(shown).collect();
    want.sort();
    let mut got_sorted = got.clone();
    got_sorted.sort();
    assert_eq!(got_sorted, want);
    assert!(own.items().values().all(|i| i.end.is_some()) && own.open_count() == 0);
}

/// The cJTAG fixture, two OScan1 sessions, with the recipe its generated record takes: cJTAG, and
/// JTAG on it over a 4-bit IR.
fn cjtag() -> (Arc<Recording>, Recipe) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let file = std::fs::read(root.join("testdata/decoders/cjtag.tickwave")).unwrap();
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap());
    let recipe = std::fs::read_to_string(root.join("web/fixtures/cjtag.recipe.toml")).unwrap();
    (rec, Recipe::parse(&recipe).unwrap())
}

/// The JTAG-DAP fixture with the recipe its generated record takes: JTAG, JTAG-DP, ADIv5 and
/// MEM-AP.
fn jtag_dap() -> (Arc<Recording>, Recipe) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let file = std::fs::read(root.join("testdata/decoders/jtag-dap.tickwave")).unwrap();
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(16 << 20)).unwrap());
    let recipe = std::fs::read_to_string(root.join("web/fixtures/jtag-dap.recipe.toml")).unwrap();
    (rec, Recipe::parse(&recipe).unwrap())
}

/// An OScan1 session whose every Scan Packet comes 10 µs after the one before, across about 33 of a
/// decode record's 100 µs windows: where a packet starts then turns on the burst gap.
fn cjtag_paused() -> Arc<Recording> {
    let mut g = cjtag_wire::Gen {
        t: 1_000,
        line: false,
        edges: Default::default(),
    };
    g.activate_oscan1();
    for &(m, i, o) in &cjtag_wire::session_clocks() {
        g.t += 10_000;
        g.clock_oscan1(m, i, o);
    }
    let line = |k: usize| Line {
        edges: g.edges[k].clone(),
        ..Line::default()
    };
    let w = Wires {
        lines: vec![line(0), line(1)],
        end: g.t + 100,
        reversed: false,
    };
    recording(&w, ["TCKC", "TMSC"])
}

/// `recipe` with analysis `id`'s setting `key` at `value`.
fn setting(recipe: &Recipe, id: &str, key: &str, value: Setting) -> Recipe {
    let mut r = recipe.clone();
    let a = r.analyses.iter_mut().find(|a| a.id == id).unwrap();
    a.settings.retain(|(k, _)| k != key);
    a.settings.push((key.to_owned(), value));
    r
}

/// Each item `seen` holds, in full, as the tests compare them.
fn rendered(seen: &Seen) -> Vec<String> {
    seen.values()
        .flat_map(|items| items.values().map(shown))
        .collect()
}

fn time(t: &str) -> Setting {
    Setting::Time(Time::parse(t).unwrap())
}

/// cJTAG's output-only settings, each at a value other than the fixtures' default.
fn output_only() -> [(&'static str, Setting); 3] {
    [
        ("tdo_at_least", time("200 ns")),
        ("assume_qualified", Setting::Flag(true)),
        ("pad", Setting::Name(name("nobody"))),
    ]
}

/// The state a pass of `recipe` holds of `root`'s chain at each of record `w`'s checkpoints of it,
/// as a record keeps it, against the record's: how many are the same, how many differ, and how
/// many the pass passed without stopping there quiet.
fn at_checkpoints(
    rec: &Arc<Recording>,
    recipe: &Recipe,
    reg: &Registry,
    w: &record::Written,
    root: &str,
) -> (usize, usize, usize) {
    let opened = rec::Opened::open_whole(&w.record, &expect(rec)).unwrap();
    let wire = (opened.head.analyses.iter())
        .position(|a| a.id == root)
        .unwrap() as u32;
    let mut targets = vec![];
    for (f, frame) in opened.head.frames.iter().enumerate() {
        if frame.wire != wire {
            continue;
        }
        let (offset, len) = opened.frame_at(f).unwrap();
        let bytes = &w.record[offset as usize..(offset + u64::from(len)) as usize];
        let states = opened.checkpoints(f, bytes).unwrap();
        targets.extend(frame.checkpoints.iter().map(|e| e.consumed).zip(states));
    }
    let mut h = bound(rec, recipe, reg, &[]);
    let id = h.index(root).unwrap();
    let mut next = targets.into_iter().peekable();
    let (mut same, mut differ, mut missed) = (0, 0, 0);
    while h.step().unwrap() {
        let at = h.consumed(id);
        while next.next_if(|(c, _)| *c < at).is_some() {
            missed += 1;
        }
        if h.quiet_below(id)
            && let Some((_, want)) = next.next_if(|(c, _)| *c == at)
        {
            match h.checkpoint_data(id) {
                Ok((_, _, got)) if got == want => same += 1,
                _ => differ += 1,
            }
        }
    }
    (same, differ, missed + next.count())
}

/// A setting cJTAG marks output-only leaves the chain's state at every one of a record's
/// checkpoints as the record holds it, on the cJTAG fixture and on a session of paused packets,
/// though what cJTAG emits differs. A burst gap past the pause, which moves where a paused packet
/// starts, leaves another.
#[test]
fn an_output_only_setting_leaves_the_state_at_every_checkpoint_and_the_burst_gap_doesnt() {
    let reg = registry();
    let (fixture, recipe) = cjtag();
    let mut controls = 0;
    for rec in [fixture, cjtag_paused()] {
        let w = written_every(&rec, &recipe, &reg, CJTAG_SPACING);
        let n = w.stats.checkpoints;
        assert!(n >= 3, "{n} checkpoints");
        let every = rendered(&unbroken(&rec, &recipe, &reg));
        assert_eq!(at_checkpoints(&rec, &recipe, &reg, &w, "cjtag"), (n, 0, 0));
        for (key, value) in output_only() {
            let other = setting(&recipe, "cjtag", key, value);
            let got = at_checkpoints(&rec, &other, &reg, &w, "cjtag");
            assert_eq!(got, (n, 0, 0), "{key}: the same, differing, missed");
            if key == "tdo_at_least" {
                assert!(
                    rendered(&unbroken(&rec, &other, &reg)) != every,
                    "what it emits"
                );
            }
        }
        let other = setting(&recipe, "cjtag", "burst_gap", time("20 us"));
        controls += at_checkpoints(&rec, &other, &reg, &w, "cjtag").1;
    }
    assert!(controls > 0, "the burst gap leaves another state");
}

/// A record's checkpoints restore a chain whose settings differ from the record's only in those
/// cJTAG marks output-only, every analysis that reads cJTAG at contract 1.2 and reading none of
/// the fields they change, the packets' driver; not where a setting reaches a state, upstream or
/// in a middle layer, nor without the mark, nor where JTAG takes drivers or reads every field of
/// a packet. The changed analysis and what reads it take neither summaries nor an overview.
#[test]
fn a_chains_checkpoints_restore_where_only_output_only_settings_differ() {
    let reg = registry();
    let (rec, recipe) = cjtag();
    let w = written(&rec, &recipe, &reg);
    // Whether the chain takes all the record's checkpoints, and each analysis whether its
    // summaries and its overview.
    let reading = |recipe: &Recipe, reg: &Registry| {
        let h = bound(&rec, recipe, reg, &[]);
        let opened = rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap();
        let r = Reading::new(opened, &h, recipe);
        let id = |n: &str| h.index(n).unwrap();
        let taken = r.checkpoints(id("cjtag")).map(|c| c.len());
        let each: Vec<(bool, bool)> = ["cjtag", "jtag"]
            .map(|n| (r.summaries(id(n)).is_ok(), r.density(id(n)).is_ok()))
            .into();
        (taken == Ok(w.stats.checkpoints), each)
    };
    let both = |b: bool| vec![(b, b); 2];
    assert_eq!(reading(&recipe, &reg), (true, both(true)));
    for (key, value) in output_only() {
        let other = setting(&recipe, "cjtag", key, value);
        assert_eq!(reading(&other, &reg), (true, both(false)), "{key}");
    }
    for (id, key, value) in [
        ("cjtag", "burst_gap", time("5 us")),
        ("cjtag", "start_up", Setting::Name(name("offline"))),
    ] {
        let other = setting(&recipe, id, key, value);
        assert_eq!(reading(&other, &reg), (false, both(false)), "{key}");
    }
    // JTAG's chain, a middle layer: cJTAG's part stands, JTAG's and the chain's checkpoints don't.
    let other = setting(&recipe, "jtag", "chain", Setting::List(vec![5]));
    assert_eq!(
        reading(&other, &reg),
        (false, vec![(true, true), (false, false)])
    );

    let tdo = setting(&recipe, "cjtag", "tdo_at_least", time("200 ns"));
    let pad = setting(&recipe, "cjtag", "pad", Setting::Name(name("nobody")));
    // Without the mark.
    let unmarked = changed(&reg, "cjtag", |d| {
        for s in &mut d.settings {
            s.output_only = None;
        }
    });
    assert!(!reading(&tdo, &unmarked).0, "tdo_at_least unmarked");
    // JTAG reading every field of a packet, its driver among them: the TDO threshold changes what
    // it reads, the PAD driver only who drives.
    let every_field = |d: &mut Definition| {
        for i in &mut d.inputs {
            if let InputDecl::Upstream(u) = i {
                u.fields.clear();
            }
        }
    };
    let reads_all = changed(&reg, "jtag", every_field);
    assert!(!reading(&tdo, &reads_all).0, "JTAG reads the driver");
    assert!(reading(&pad, &reads_all).0, "JTAG reads no driver");
    // JTAG of contract 1.1, which takes who drives.
    let older = changed(&reg, "jtag", |d| {
        every_field(d);
        d.contract = Contract { major: 1, minor: 1 };
    });
    assert!(!reading(&pad, &older).0, "JTAG takes drivers");

    // JTAG-DP's TAP, a middle layer of the JTAG-DAP fixture's chain.
    let (rec, recipe) = jtag_dap();
    let w = written(&rec, &recipe, &reg);
    let taken = |recipe: &Recipe| {
        let h = bound(&rec, recipe, &reg, &[]);
        let opened = rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap();
        let r = Reading::new(opened, &h, recipe);
        r.checkpoints(h.index("jtag").unwrap()).is_ok()
    };
    assert!(taken(&recipe));
    let dp = recipe
        .analyses
        .iter()
        .find(|a| a.decoder == "jtag-dp")
        .unwrap()
        .id
        .clone();
    assert!(
        !taken(&setting(&recipe, &dp, "tap", Setting::Int(1))),
        "JTAG-DP's TAP"
    );
    assert!(!taken(&setting(
        &recipe,
        "jtag",
        "chain",
        Setting::List(vec![4, 5])
    )));
}

/// A window derived from a record's checkpoint under a cJTAG setting the record wasn't made with,
/// one it marks output-only, holds what a pass from the start under that setting holds there,
/// each item in full and under the same id: on the cJTAG fixture and on a session of paused
/// packets, in windows between each pair of checkpoints. The TDO threshold changes some of them.
#[test]
fn a_window_from_a_checkpoint_under_an_output_only_setting_holds_what_a_pass_under_it_holds() {
    let reg = registry();
    let (fixture, recipe) = cjtag();
    for rec in [fixture, cjtag_paused()] {
        let w = written_every(&rec, &recipe, &reg, CJTAG_SPACING);
        let unchanged = unbroken(&rec, &recipe, &reg);
        for (key, value) in output_only() {
            let other = setting(&recipe, "cjtag", key, value);
            let every = unbroken(&rec, &other, &reg);
            let host = bound(&rec, &other, &reg, &[]);
            let opened = rec::Opened::open_whole(&w.record, &expect(&rec)).unwrap();
            let r = Reading::new(opened, &host, &other);
            let at = r
                .checkpoints(host.index("cjtag").unwrap())
                .unwrap()
                .to_vec();
            let mut changes = 0;
            for p in at.windows(2) {
                let (c, n) = (p[0].entry.consumed, p[1].entry.consumed);
                for window in [
                    Span { start: c, end: n },
                    Span {
                        start: (c + n) / 2,
                        end: n,
                    },
                ] {
                    let got = derived(&rec, &other, &reg, &w.record, "cjtag", window, None);
                    if let Err(e) = alike(&got, &of_window(&every, window), &every, window) {
                        panic!("{key} {window:?}: {e}");
                    }
                    let before = of_window(&unchanged, window);
                    changes += usize::from(alike(&got, &before, &unchanged, window).is_err());
                }
            }
            if key == "tdo_at_least" {
                assert!(changes > 0, "the TDO threshold changes no window");
            }
        }
    }
}

#[test]
fn a_summary_cut_has_a_declared_cause_and_a_decoder_that_states_cuts() {
    let (rec, recipe) = swd();
    let reg = registry();
    // Nor does one of that contract name the fields it reads.
    let old = changed(&reg, "swd-sessions", |d| {
        d.contract = Contract { major: 1, minor: 1 };
        for input in &mut d.inputs {
            if let InputDecl::Upstream(up) = input {
                up.fields.clear();
            }
        }
    });
    let w = written(&rec, &recipe, &reg);
    let mut items = w
        .head
        .analyses
        .iter()
        .find(|a| a.id == "sessions")
        .unwrap()
        .summaries[..1]
        .to_vec();
    let h = bound(&rec, &recipe, &reg, &[]);
    let a = h.index("sessions").unwrap();
    for raw in [
        0x1000, 0x1001, 0x2000, 0x2001, 0x1100, 0x1101, 0x3000, 0xffff,
    ] {
        let rec::ItemState::Closed { cause, .. } = &mut items[0].state else {
            panic!()
        };
        *cause = Some(raw);
        let decoded = h.summaries_from_data(a, &items);
        assert_eq!(
            decoded.is_ok(),
            matches!(raw, 0x1000 | 0x1001 | 0x2000 | 0x2001),
            "{raw:x}"
        );
    }
    let old = bound(&rec, &recipe, &old, &[]);
    let rec::ItemState::Closed { cause, .. } = &mut items[0].state else {
        panic!()
    };
    *cause = Some(0x1000);
    assert!(
        old.summaries_from_data(old.index("sessions").unwrap(), &items)
            .is_err()
    );
}
