//! `verify --against`: a recording's header checked against what it says it came from, rebuilt
//! by `merge::expected` from two fixtures, or shaped by `Plan::of_header` from a capture. And a
//! recording that opens bundled with a sidecar, and merged with a fixture, as convert-wasm's
//! `merge` does, the merge then verified against its inputs. Half the merges anchor each input on
//! its first digital channel's first rise, so a crafted recording's blocks reach the edge search.
//! Over 6, the first byte also shapes the merge, a bit each: a keep (1) and a move (2) on the
//! crafted recording's first channel and a stretch on the recording (4), each a channel the merge
//! encodes where it can't copy it, and the fixture aligned by 7 merged ticks (8).
#![no_main]

use std::sync::{Arc, LazyLock};

use escapement_tickwave_format::bundle;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{ChannelKind, Header};
use escapement_tickwave_format::model::Recording;
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_import::convert::{Pass, Progress, Step};
use escapement_tickwave_import::shape::Plan;
use escapement_tickwave_import::{merge, recording, vcd};
use libfuzzer_sys::fuzz_target;

static SWD: &[u8] = include_bytes!("../../web/fixtures/identify-swd.tickwave");
static ENERGY: &[u8] = include_bytes!("../../web/fixtures/energy.tickwave");
static VCD: &[u8] = include_bytes!("../../testdata/import/demo-logic.vcd");

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

fn read(bytes: &'static [u8]) -> Recording {
    recording::read(Arc::new(bytes)).unwrap().1
}

fn capture() -> Recording {
    vcd::read_from(VCD, "demo-logic.vcd").unwrap().recording
}

/// An anchor on `h`'s first digital channel's first rise, where it has one.
fn first_rise(h: &Header) -> Option<merge::Anchor> {
    let c = (h.channels.iter()).find(|c| matches!(c.data, ChannelKind::Digital { .. }))?;
    Some(merge::Anchor::Edge {
        channel: c.name.clone(),
        rise: true,
        from: None,
    })
}

static SWD_RISE: LazyLock<Option<merge::Anchor>> =
    LazyLock::new(|| first_rise(&Footer::parse_file(SWD).expect("the fixture reads").header));

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let file = escapement_tickwave_fuzz::file(rest);
    let Ok(footer) = Footer::parse_file(&file) else {
        return;
    };
    let sidecar = std::collections::BTreeMap::from([("r.annotations.toml".to_owned(), "x".into())]);
    if let Ok(bundled) = bundle::bundle(&file, &footer, sidecar, 1) {
        Footer::parse_file(&bundled).expect("a bundled file reads");
    }
    let h = &footer.header;
    if mode % 3 == 2 {
        let input: Arc<[u8]> = file.into();
        let open = || {
            Ok(vec![
                merge::Input::read(Arc::new(Arc::clone(&input)), "fuzzed")?,
                merge::Input::read(Arc::new(SWD), "swd")?,
            ])
        };
        // Input 2 takes an anchor only where input 1 does, and an alignment only where it has no
        // anchor: a merge refuses an input with both.
        let anchors = (mode % 6 == 5).then(|| first_rise(h)).flatten();
        let shaped = mode / 6;
        let first = h.channels.first().map(|c| c.name.clone());
        let mut inputs = match anchors {
            Some(a) => [Some(a), SWD_RISE.clone()]
                .map(|anchor| merge::InputSettings {
                    anchor,
                    ..merge::InputSettings::default()
                })
                .to_vec(),
            None => vec![merge::InputSettings::default(); 2],
        };
        if shaped & 4 != 0 {
            inputs[0].stretch = Some("+20ppm".into());
        }
        if shaped & 8 != 0 && inputs[1].anchor.is_none() {
            inputs[1].align = Some("7".into());
        }
        let named = |what: u8| first.clone().filter(|_| shaped & what != 0);
        let settings = merge::Settings {
            inputs,
            keeps: (named(1).into_iter())
                .map(|c| (c, Some("1".into()), Some("100000".into())))
                .collect(),
            offsets: named(2).into_iter().map(|c| (c, "1".into())).collect(),
            level: 1,
            block_kib: 4,
            ..merge::Settings::default()
        };
        let mut out = std::io::Cursor::new(Vec::new());
        if let Ok(merged) = merge::merge(&open, &settings, &Quiet, &mut out) {
            Footer::parse_file(out.get_ref()).expect("a merged file reads");
            let inputs = open().expect("inputs that merged open again");
            let expected = merge::expected(
                &merged.header,
                inputs.into_iter().map(|i| i.recording).collect(),
            )
            .expect("a merged file's header follows from its inputs");
            verify(&out.get_ref()[..], expected).expect("a merged file matches its inputs");
        }
    } else if mode & 1 == 0 {
        if let Ok(r) = merge::expected(h, vec![read(SWD), read(ENERGY)]) {
            escapement_tickwave_fuzz::drain(r);
        }
    } else if let Ok(mut plan) = Plan::of_header(&capture(), h) {
        if plan.cuts_edges() {
            plan.count(capture());
        }
        escapement_tickwave_fuzz::drain(plan.apply(capture()));
    }
});
