//! What a recording's header says of it beside its data: its title, its metadata, and how each
//! stored channel was moved and where it keeps its source's data. A finished file and a writer's
//! snapshot of the same declaration state the same.

use std::collections::BTreeMap;
use std::sync::Arc;

use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Kept, Offset, Shaping,
    SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{Cache, ChannelKind, Recording};

mod common;
use common::{fixture, open};

/// M is moved 7 of its ticks later for a known delay and keeps its source's ticks 0 to 900. D, V
/// and I keep 0 to 1,000, unmoved: a recording that states a kept span states one on every
/// channel. P is V and I's product.
fn declaration() -> Declaration {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let moved = Shaping::default()
        .with_offset(Some(Offset::new(7, Offset::DELAY.into())))
        .with_kept(Some(Kept { from: 0, to: 900 }));
    let whole = || Shaping::default().with_kept(Some(Kept { from: 0, to: 1_000 }));
    let analog = |name: &str| {
        DeclaredChannel::new(
            name.into(),
            DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), AnalogCoding::F32),
        )
        .with_shaping(whole())
    };
    Declaration::new(
        timebase,
        vec![
            DeclaredChannel::new("D".into(), DeclaredKind::digital(false)).with_shaping(whole()),
            DeclaredChannel::new("M".into(), DeclaredKind::digital(false)).with_shaping(moved),
            analog("V"),
            analog("I"),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    )
    .with_derived(vec![Derived::multiply("P", "W", "I", "V")])
    .with_title(Some("Reads after reset".into()))
    .with_meta(BTreeMap::from([
        ("firmware".into(), "1.4.2".into()),
        ("target".into(), "the debug port".into()),
    ]))
}

fn states(r: &Recording, how: &str) {
    assert_eq!(r.title(), Some("Reads after reset"), "{how}");
    assert_eq!(
        r.meta().iter().collect::<Vec<_>>(),
        [
            (&"firmware".to_string(), &"1.4.2".to_string()),
            (&"target".to_string(), &"the debug port".to_string()),
        ],
        "{how}"
    );
    let d = r.shaping(0).expect("D is stored");
    assert_eq!(
        (&d.offset, d.kept),
        (&None, Some(Kept { from: 0, to: 1_000 })),
        "{how}"
    );
    let m = r.shaping(1).expect("M is stored");
    let offset = m.offset.as_ref().expect("M is moved");
    assert_eq!((offset.ticks, offset.kind.as_str()), (7, "delay"), "{how}");
    assert_eq!(m.kept, Some(Kept { from: 0, to: 900 }), "{how}");
    let p = r.channel("P").expect("the product");
    assert!(matches!(r.channels()[p].kind, ChannelKind::Derived { .. }));
    assert_eq!(r.shaping(p), None, "{how}: a derived channel states none");
    assert_eq!(r.shaping(r.channels().len()), None, "{how}: past the last");
}

#[test]
fn a_finished_file_and_a_live_one_state_the_title_metadata_and_shaping() {
    let mut w = Writer::new(declaration(), WriteOptions::default()).unwrap();
    let mut file = w.take_output();
    w.edge(0, 100).unwrap();
    w.edge(1, 200).unwrap();
    let snapshot = w.snapshot();
    file.extend(w.take_output());
    let live = Recording::live(snapshot, Arc::new(file.clone()), Cache::new(1 << 20)).unwrap();
    states(&live, "live");
    let finished = w.finish(1_000, &[1_000, 900], Finish::default()).unwrap();
    file.extend(finished.tail);
    states(&open(&file), "finished");
}

#[test]
fn the_fixtures_state_their_titles() {
    let phased = open(&fixture("phased.tickwave"));
    assert_eq!(phased.title(), Some("Samples between ticks"));
    assert!(phased.meta().is_empty());
    assert_eq!(phased.shaping(0), Some(&Shaping::default()));

    let unavailable = open(&fixture("unavailable.tickwave"));
    assert_eq!(
        unavailable.title(),
        Some("Channels this version can't read")
    );
    let c = (unavailable.channels().iter())
        .position(|c| c.kind == ChannelKind::Unavailable)
        .expect("a channel this version can't read");
    assert_eq!(
        unavailable.shaping(c),
        Some(&Shaping::default()),
        "a channel kept by its name keeps its place among the stored"
    );

    assert_eq!(open(&fixture("identify-swd.tickwave")).title(), None);
}
