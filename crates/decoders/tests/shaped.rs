//! A shaped capture's preview, read trimmed and moved through `Recording::shaped`, decodes as the
//! recording Save writes with the same trims and moves: generated SWD, JTAG and clock wires with
//! gaps and early ends, cut by the converter's own plan, or by a merge of sources at two rates.
//! The converter cuts a channel's items as they stream; the view cuts its blocks' reads. What both
//! sides share is the cursor over the file each reads, so the wires' lines are also held to the
//! whole ones clipped here, and the sweep counts how often leaving the trims out decodes otherwise.

#![cfg(feature = "recipe")]

mod common;
#[path = "common/decoded.rs"]
mod decoded;

use std::io::Cursor;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::jtag_wire::{self, IDCODE};
use common::{Line, Wires, ap_read, ap_write, bits, dp_read, dp_write, tickwave_file, wires};
use decoded::{Quiet, decode, open};
use escapement_tickwave_decode::Span;
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::model::{Ratio, Recording as Model};
use escapement_tickwave_import::merge::{self, Input, InputSettings};
use escapement_tickwave_import::shape::{Keep, Plan};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::cursor::{Stretch, whole_line};
use escapement_tickwave_view::shape::ChannelShape;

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
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "SWCLK" }
"#;

const JTAG: &str = r#"
[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { TCK = "TCK", TMS = "TMS", TDI = "TDI", TDO = "TDO" }
"#;

const SWD_LINES: [&str; 2] = ["SWCLK", "SWDIO"];
const JTAG_LINES: [&str; 4] = ["TCK", "TMS", "TDI", "TDO"];

/// A run of SWD transfers.
fn swd(r: &mut fastrand::Rng) -> Wires {
    let transfers: Vec<_> = (0..r.usize(2..12))
        .map(|_| match r.u8(0..4) {
            0 => dp_read(0x0, 0x0BC1_1477),
            1 => dp_write(0x8, r.u32(..)),
            2 => ap_read(0xC, r.u32(..)),
            _ => ap_write(0x4, r.u32(..)),
        })
        .collect();
    wires(&bits(&transfers).0, 2 * r.i64(2..=5))
}

/// A run of JTAG scans.
fn jtag(r: &mut fastrand::Rng) -> Wires {
    let mut s = jtag_wire::Session::new(20, 2 * r.i64(2..=5));
    s.tms(&[1, 1, 1, 1, 1, 0]);
    for _ in 0..r.usize(2..8) {
        match r.bool() {
            true => jtag_wire::dr_scan(&mut s, 32, IDCODE.into()),
            false => jtag_wire::dap_ir(&mut s, r.u64(0..16)),
        }
    }
    s.end = s.t + 30;
    s.wires()
}

/// `w` with a few edges dropped, gaps on some lines, and its end moved in.
fn worn(r: &mut fastrand::Rng, mut w: Wires) -> Wires {
    if r.u8(0..4) == 0 {
        w.end = r.i64(w.end / 2..=w.end);
    }
    let end = w.end;
    for l in &mut w.lines {
        if r.u8(0..4) == 0 {
            l.edges.retain(|_| r.u8(..) > 4);
        }
        let mut at = 0;
        for _ in 0..r.usize(0..=4) / 2 {
            let start = at + r.i64(1..=end / 3);
            let stop = start + r.i64(1..=end / 6);
            if stop >= end {
                break;
            }
            l.gaps.push(Span { start, end: stop });
            at = stop + 1;
        }
        let gaps = l.gaps.clone();
        l.edges
            .retain(|&e| 0 < e && e < end && !gaps.iter().any(|g| g.start <= e && e <= g.end));
    }
    w
}

/// A trim and a move of one channel, in its source's ticks: the span kept, its ends open where
/// None, and the ticks moved.
#[derive(Clone, Copy, Debug)]
struct Cut {
    from: Option<i64>,
    to: Option<i64>,
    by: i64,
}

fn cut(r: &mut fastrand::Rng, end: i64) -> Cut {
    let from = r.bool().then(|| r.i64(1..end));
    let least = from.map_or(1, |f| f + 1);
    Cut {
        from,
        to: (r.bool() && least < end).then(|| r.i64(least..end)),
        by: [0, r.i64(-20..=20)][r.usize(0..2)],
    }
}

fn model(file: &[u8]) -> Model {
    Input::read(Arc::new(file.to_vec()), "capture")
        .unwrap()
        .recording
}

fn offsets(names: &[&str], cuts: &[Cut]) -> Vec<(String, String)> {
    (names.iter().zip(cuts))
        .filter(|(_, c)| c.by != 0)
        .map(|(n, c)| (n.to_string(), c.by.to_string()))
        .collect()
}

fn keeps(names: &[&str], cuts: &[Cut]) -> Vec<Keep> {
    let end = |t: Option<i64>| t.map(|t| t.to_string());
    (names.iter().zip(cuts))
        .filter(|(_, c)| c.from.is_some() || c.to.is_some())
        .map(|(n, c)| (n.to_string(), end(c.from), end(c.to)))
        .collect()
}

/// `file` as Save converts it with `cuts`.
fn converted(file: &[u8], names: &[&str], cuts: &[Cut]) -> Vec<u8> {
    let mut plan = Plan::new(
        &model(file),
        &offsets(names, cuts),
        &keeps(names, cuts),
        None,
    )
    .unwrap();
    plan.count(model(file));
    encode(plan.apply(model(file)), &Options::default()).unwrap()
}

/// `known` clipped to `kept`: each stretch's part in it, from the level just before that starts.
fn clipped(known: &[Stretch], kept: &Range<i64>) -> Vec<Stretch> {
    (known.iter())
        .filter_map(|s| {
            let (from, to) = (s.from.max(kept.start), s.to.min(kept.end));
            (from < to).then(|| Stretch {
                from,
                to,
                level: s.level ^ (s.edges.iter().filter(|&&e| e < from).count() % 2 == 1),
                edges: (s.edges.iter().copied())
                    .filter(|e| (from..to).contains(e))
                    .collect(),
            })
        })
        .collect()
}

/// What the sweeps met.
#[derive(Debug, Default)]
struct Met {
    /// Previews that decoded items.
    items: usize,
    /// Those whose decode with the moves alone isn't Save's.
    otherwise: usize,
}

/// `preview`, whose channels `cuts` cuts and moves, each `step` axis ticks a source tick and
/// `align` more, decodes as `saved`, which starts at the preview's tick `base`.
#[expect(
    clippy::too_many_arguments,
    reason = "a case: two recordings, how one is shaped, and how it is read"
)]
fn same(
    preview: &Recording,
    saved: &[u8],
    recipe: &str,
    cuts: &[Cut],
    (step, align): (i64, i64),
    window: i64,
    met: &mut Met,
    what: &str,
) {
    let end = preview.length();
    let shape: Vec<ChannelShape> = (cuts.iter().enumerate())
        .map(|(channel, c)| ChannelShape {
            channel,
            by: c.by * step + align,
            keep: (c.from.is_some() || c.to.is_some())
                .then(|| c.from.map_or(0, |t| t * step)..c.to.map_or(end, |t| t * step)),
        })
        .collect();
    let shaped = preview.shaped(&shape).unwrap();
    let never = AtomicBool::new(false);
    for (c, cut) in cuts.iter().enumerate() {
        let line = whole_line(preview, c, i64::MAX, &never).unwrap();
        let kept = cut.from.unwrap_or(0)..cut.to.unwrap_or(i64::MAX);
        let mut want = clipped(&line, &kept);
        for s in &mut want {
            (s.from, s.to) = (s.from + cut.by, s.to + cut.by);
            s.edges.iter_mut().for_each(|e| *e += cut.by);
        }
        let got = whole_line(&shaped, c, i64::MAX, &never).unwrap();
        // One known nowhere has a stretch of no ticks where it starts.
        let got: Vec<Stretch> = got.into_iter().filter(|s| s.from < s.to).collect();
        assert_eq!(got, want, "{what}: channel {c}'s line clipped");
    }
    let saved = open(saved.to_vec());
    // Save's recording starts at the earliest of its channels' starts.
    let starts = shape.iter().map(|s| {
        let from = s.keep.as_ref().map_or(0, |k| k.start);
        from + s.by
    });
    let others = (cuts.len()..preview.channels().len()).map(|_| 0);
    let base = starts.chain(others).min().unwrap();
    let want = decode(saved, recipe, window).map(|mut d| {
        d.items.iter_mut().for_each(|i| i.1 += base);
        d
    });
    let got = decode(shaped, recipe, window);
    if let (Ok(g), Ok(w)) = (&got, &want) {
        let at = (0..g.items.len().max(w.items.len())).find(|&k| g.items.get(k) != w.items.get(k));
        let apart = at.map(|k| (g.items.get(k), w.items.get(k)));
        assert_eq!(apart, None, "{what}: the preview's item, then Save's");
    }
    assert_eq!(got, want, "{what}");
    let moves: Vec<(usize, i64)> = shape.iter().map(|s| (s.channel, s.by)).collect();
    met.items += usize::from(want.as_ref().is_ok_and(|d| !d.items.is_empty()));
    met.otherwise += usize::from(decode(preview.moved(&moves).unwrap(), recipe, window) != want);
}

/// A window from one that splits a transfer to one past the wires' end.
fn window(r: &mut fastrand::Rng) -> i64 {
    [7, 100, 1_000, 1 << 20][r.usize(0..4)]
}

#[test]
fn a_trimmed_capture_decodes_as_the_recording_converted_with_its_trims() {
    let mut met = Met::default();
    for case in 0..400 {
        let mut r = fastrand::Rng::with_seed(case);
        let (w, recipe, names) = match case % 3 {
            0 => (jtag(&mut r), JTAG, &JTAG_LINES[..]),
            _ => (swd(&mut r), SWD, &SWD_LINES[..]),
        };
        let w = worn(&mut r, w);
        let file = tickwave_file(&w, names);
        let cuts: Vec<Cut> = names.iter().map(|_| cut(&mut r, w.end)).collect();
        same(
            &open(file.clone()),
            &converted(&file, names, &cuts),
            recipe,
            &cuts,
            (1, 0),
            window(&mut r),
            &mut met,
            &format!("case {case}, {cuts:?} of {w:?}"),
        );
    }
    assert!(met.items > 300 && met.otherwise > 250, "{met:?}");
}

/// A digital channel X at 3 GHz, high from its tick 5 to its end.
fn faster() -> Vec<u8> {
    let line = Line {
        edges: vec![5],
        ..Line::default()
    };
    let x = Wires {
        lines: vec![line],
        end: 100,
        reversed: false,
    };
    let mut m = model(&tickwave_file(&x, &["X"]));
    let hz = Ratio::integer(3_000_000_000).unwrap();
    m.timebase = hz;
    m.sources[0].timebase = hz;
    encode(m, &Options::default()).unwrap()
}

/// `file` with `cuts` on its channels `names`, `align` merged ticks later, merged with `other`.
fn merged(file: &[u8], other: &[u8], names: &[&str], cuts: &[Cut], align: i64) -> Vec<u8> {
    let open = || {
        [(file, "wires"), (other, "x")]
            .map(|(f, stem)| Input::read(Arc::new(f.to_vec()), stem))
            .into_iter()
            .collect()
    };
    let aligned = InputSettings {
        align: (align != 0).then(|| align.to_string()),
        ..InputSettings::default()
    };
    let settings = merge::Settings {
        inputs: vec![aligned],
        offsets: offsets(names, cuts),
        keeps: keeps(names, cuts),
        level: 1,
        ..merge::Settings::default()
    };
    let mut out = Cursor::new(Vec::new());
    merge::merge(&open, &settings, &Quiet, &mut out).unwrap();
    out.into_inner()
}

/// The wires, at 1 GHz, merged with a channel at 3 GHz: each of their ticks spans three of the
/// merged axis's, and an alignment can take part of one.
#[test]
fn a_trimmed_merge_decodes_as_the_recording_merged_with_its_trims() {
    let mut met = Met::default();
    let x = faster();
    for case in 0..200 {
        let mut r = fastrand::Rng::with_seed(1_000 + case);
        let w = swd(&mut r);
        let w = worn(&mut r, w);
        let file = tickwave_file(&w, &SWD_LINES);
        let mut cuts = [0; 2].map(|_| cut(&mut r, w.end));
        let align = [0, 3 * r.i64(-10..=10) + r.i64(1..=2)][r.usize(0..2)];
        if align != 0 {
            // An alignment of part of a tick takes the least of the channels' own moves into the
            // origin with it, where Save's takes the alignment alone (`Recording::moved`).
            let least = cuts.iter().map(|c| c.by).min().unwrap();
            cuts.iter_mut().for_each(|c| c.by -= least);
        }
        same(
            &open(merged(&file, &x, &[], &[], 0)),
            &merged(&file, &x, &SWD_LINES, &cuts, align),
            SWD,
            &cuts,
            (3, align),
            3 * window(&mut r),
            &mut met,
            &format!("case {case}, aligned {align}, {cuts:?} of {w:?}"),
        );
    }
    assert!(met.items > 150 && met.otherwise > 125, "{met:?}");
}
