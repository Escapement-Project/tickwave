//! The record target: a decode record read and used over a recording of SWD written once, from
//! any bytes. Nothing may panic, and nothing is allocated past what the bytes hold; a reader
//! leaves a record or a part of one that breaks a rule.
//!
//! An input is `[mode u8][rest]`. In mode 0 the rest is a record's payload, framed and opened:
//! each analysis's summaries and density overview taken, the overview walked, and a window derived
//! from each of the first checkpoints of each chain the reader takes. In mode 1 it is
//! `[checkpoint u8][bytes]`, a checkpoint's decoded bytes against the fixture record's checkpoint
//! of that index: restored on the SWD chain and a window derived from it. A seed is the fixture's
//! payload, or one of its checkpoints, or a payload crafted to cost a reader the most it can.

use escapement_tickwave_decode::recipe::{self, Recipe, Registry};
use escapement_tickwave_decode::record::{self, Options, Reading};
use escapement_tickwave_decode::{AnalysisId, Host, HostOptions, Span, Tick};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::decode_record::{self as rec, DensityWalk};
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{Cache, Recording};
use std::sync::{Arc, OnceLock};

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

/// The most a window derived for one input runs, in host steps.
const STEPS: usize = 4_000;
/// The checkpoints of a chain an input derives windows from.
const WINDOWS: usize = 3;

struct Fixture {
    recording: Arc<Recording>,
    recipe: Recipe,
    registry: Registry,
    written: record::Written,
}

/// Each bit of SWD transfers on SWCLK and SWDIO, one a clock of `period` ticks, and the edges.
fn swd(transfers: u32, period: Tick) -> (Vec<Tick>, Vec<Tick>, Tick) {
    let mut bits = vec![false; 8];
    for k in 0..transfers {
        let (ap, read, addr, data) = (
            k % 2 == 0,
            k % 3 != 0,
            (k % 4) as u8 * 4,
            k.wrapping_mul(2_654_435_761),
        );
        let parity = ap ^ read ^ (addr & 4 != 0) ^ (addr & 8 != 0);
        bits.extend([
            true,
            ap,
            read,
            addr & 4 != 0,
            addr & 8 != 0,
            parity,
            false,
            true,
        ]);
        bits.extend([true, true, false, false]);
        if !read {
            bits.push(true);
        }
        bits.extend((0..32).map(|b| data >> b & 1 != 0));
        bits.push(data.count_ones() % 2 == 1);
        if read {
            bits.push(true);
        }
        bits.extend([false, false]);
    }
    bits.extend([false; 8]);
    let (mut clock, mut line, mut level) = (vec![], vec![], false);
    for (k, &b) in bits.iter().enumerate() {
        let at = 10 + k as Tick * period;
        if b != level {
            line.push(at);
            level = b;
        }
        clock.extend([at + period / 2, at + period]);
    }
    (clock, line, 10 + (bits.len() as Tick + 1) * period)
}

fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let timebase = Ratio::integer(1_000_000_000).unwrap();
        let digital = |n: &str| {
            DeclaredChannel::new(n.into(), DeclaredKind::digital(false))
                .with_source_name(n.to_lowercase())
        };
        let d = Declaration::new(
            timebase,
            vec![digital("SWCLK"), digital("SWDIO")],
            vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
        )
        .with_overview_shift(6);
        let mut wr = Writer::new(d, WriteOptions::default()).unwrap();
        let mut file = wr.take_output();
        let (clock, line, end) = swd(240, 20);
        let mut at: Vec<(Tick, usize)> = clock.iter().map(|&t| (t, 0)).collect();
        at.extend(line.iter().map(|&t| (t, 1)));
        at.sort();
        for (t, c) in at {
            wr.edge(c, t).unwrap();
        }
        file.extend(wr.take_output());
        file.extend(&wr.finish(end, &[end; 2], Finish::default()).unwrap().tail);
        let recording = Arc::new(Recording::open(Arc::new(file), Cache::new(8 << 20)).unwrap());
        let recipe = Recipe::parse(RECIPE).unwrap();
        let registry = registry();
        let mut o = Options::default();
        o.spacing = 1 << 10;
        let written = record::write_with(&recording, &recipe, &registry, o).unwrap();
        Fixture {
            recording,
            recipe,
            registry,
            written,
        }
    })
}

fn host(f: &Fixture) -> Host {
    let mut o = HostOptions::default();
    o.window_turns = usize::MAX;
    (f.recipe)
        .bind(
            &f.registry,
            &f.recording,
            recipe::window(&f.recording),
            &[],
            o,
        )
        .unwrap()
        .host
}

fn expect(f: &Fixture) -> rec::Expect {
    rec::Expect::new(
        *f.recording.content_id().unwrap().as_bytes(),
        f.recording.length(),
    )
}

/// Runs window chain `w` until it settles, or for `STEPS` steps, then retires it.
fn settle(h: &mut Host, w: escapement_tickwave_decode::WindowId) {
    for _ in 0..STEPS {
        if h.window_settled(w) || !matches!(h.step(), Ok(true)) {
            break;
        }
    }
    h.retire(w);
}

fn window(from: Tick) -> Span {
    Span {
        start: from,
        end: from.saturating_add(4_000),
    }
}

pub fn run(data: &[u8]) {
    let f = fixture();
    match data.split_first() {
        Some((0, payload)) => record_of(f, payload),
        Some((1, rest)) => checkpoint_of(f, rest),
        _ => {}
    }
}

fn record_of(f: &Fixture, payload: &[u8]) {
    let record = rec::record(payload);
    let Ok(opened) = rec::Opened::open_whole(&record, &expect(f)) else {
        return;
    };
    let mut h = host(f);
    let r = Reading::new(opened, &h, &f.recipe);
    let ids: Vec<AnalysisId> = (f.recipe.analyses.iter())
        .filter_map(|a| h.index(&a.id))
        .collect();
    for &a in &ids {
        let _ = r.summaries(a);
        if let Ok(d) = r.density(a) {
            d.walk(|_, _, _, _| ());
        }
        let _ = r.analysis(a);
    }
    let roots: Vec<AnalysisId> = ["swd", "clock"].iter().filter_map(|n| h.index(n)).collect();
    for root in roots {
        let Ok(at) = r.checkpoints(root) else {
            continue;
        };
        for &c in at.iter().take(WINDOWS) {
            let Some((offset, len)) = r.opened.frame_at(c.frame) else {
                continue;
            };
            let Some(frame) = record.get(offset as usize..(offset + u64::from(len)) as usize)
            else {
                continue;
            };
            if let Ok(d) = r.derive(&mut h, root, window(c.entry.consumed), c, frame) {
                settle(&mut h, d.window);
            }
        }
    }
}

fn checkpoint_of(f: &Fixture, rest: &[u8]) {
    let Some((&k, bytes)) = rest.split_first() else {
        return;
    };
    let entries: Vec<rec::Entry> = (f.written.head.frames.iter())
        .flat_map(|fr| fr.checkpoints.iter().copied())
        .collect();
    let Some(e) = entries.get(usize::from(k) % entries.len().max(1)) else {
        return;
    };
    let Ok(data) = rec::decode_checkpoint(bytes, e.consumed) else {
        return;
    };
    let mut h = host(f);
    let Some(root) = h.index("swd") else {
        return;
    };
    let Ok(cut) = h.checkpoint_from_data(root, e.consumed, e.observed, &data) else {
        return;
    };
    if let Ok(d) = h.derive_from(root, window(e.consumed), &cut) {
        settle(&mut h, d.window);
    }
}

/// A payload of the head that decodes to `head`, the density overview that decodes to `density`,
/// and the checkpoint frames `frames`, compressed already.
fn payload(head: &[u8], density: &[u8], frames: &[&[u8]]) -> Vec<u8> {
    let (h, d) = (rec::compress_frame(head), rec::compress_frame(density));
    let (h, d) = (h.unwrap(), d.unwrap());
    let mut out = rec::VERSION.to_le_bytes().to_vec();
    for n in [frames.len(), head.len(), h.len(), density.len(), d.len()] {
        out.extend((n as u32).to_le_bytes());
    }
    for f in frames {
        out.extend((f.len() as u32).to_le_bytes());
    }
    out.extend(h);
    out.extend(d);
    out.extend(frames.concat());
    out
}

fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Two payloads that each decode to near 64 MiB from a few KB, as a reader's memory limit tests
/// them: the fixture's, its first analysis's density overview 22 million rows that pass row 255
/// and start again, which leaves it without one; and a head whose one analysis lists 6.7 million
/// summary items of 10 bytes, past the most a head holds.
fn crafted() -> Vec<Vec<u8>> {
    let f = fixture();
    let fixture = rec::result(&f.written.record[5..f.written.record.len() - 8]).unwrap();
    let mut density = vec![];
    varint(&mut density, f.written.head.analyses.len() as u64);
    varint(&mut density, 22_000_000);
    for k in 0..22_000_000u32 {
        density.extend([k as u8, 0, 0]);
    }
    density.extend(vec![0; f.written.head.analyses.len() - 1]);
    let opened = rec::Opened::open_whole(&f.written.record, &expect(f)).unwrap();
    let frames: Vec<&[u8]> = (0..f.written.head.frames.len())
        .map(|k| {
            let (at, len) = opened.frame_at(k).unwrap();
            &f.written.record[at as usize..(at + u64::from(len)) as usize]
        })
        .collect();
    let rows = payload(&fixture.head, &density, &frames);
    let mut head = vec![7u8; 32];
    // The host version, one analysis: its id, decoder, versions, no inputs and no settings.
    head.extend([1, 1, 1, b'a', 3, b's', b'w', b'd', 1, 0, 0, 0, 0]);
    varint(&mut head, 6_700_000);
    for _ in 0..6_700_000 {
        // Its start a tick on, kind 0, anchor 0, discriminator 0, no parent, closed at its start
        // with no cause, no fields and no links.
        head.extend([2, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
    }
    head.push(0);
    let summaries = payload(&head, &[1, 0], &[]);
    vec![rows, summaries]
}

/// The fixture record's payload as a mode 0 input, each of its checkpoints as a mode 1 one, and
/// the crafted payloads as mode 0 inputs.
pub fn seeds() -> Vec<Vec<u8>> {
    let f = fixture();
    let record = &f.written.record;
    let mut out = vec![[&[0u8][..], &record[5..record.len() - 8]].concat()];
    let mut k = 0u8;
    for c in &f.written.chains {
        for (_, _, bytes) in &c.checkpoints {
            out.push([&[1u8, k][..], bytes].concat());
            k = k.wrapping_add(1);
        }
    }
    for raw in [0x1000, 0x1001, 0x2000, 0x2001, 0x1101, 0x3000, 0xffff] {
        let mut head = f.written.head.clone();
        let a = head
            .analyses
            .iter_mut()
            .find(|a| a.id == "sessions")
            .unwrap();
        let rec::ItemState::Closed { cause, .. } = &mut a.summaries[0].state else {
            unreachable!()
        };
        *cause = Some(raw);
        let (bytes, _) = rec::payload(&head, &f.written.density, &f.written.chains).unwrap();
        out.push([&[0u8][..], &bytes].concat());
    }
    out.extend(crafted().into_iter().map(|p| [&[0u8][..], &p].concat()));
    out
}

#[test]
fn the_record_reader_opens_or_refuses_each_seed() {
    for input in seeds() {
        run(&input);
    }
}
