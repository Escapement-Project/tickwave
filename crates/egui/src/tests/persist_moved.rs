//! A persistence view refusing while its graph's shape shows a channel moved (T8), and anchors of
//! each its own on a merge's channels, counted apart (T10).

use std::sync::Arc;

use egui::vec2;
use egui_kittest::Harness;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::persistence::SHAPED;

use super::persistence::{folded, tabled, textures, until};
use super::{EN, Host, harness_sized};
use crate::{ShapeState, TraceState, ViewState, Viewer, ViewerOptions};

/// T8. With `shaping`, a host that moves EN while "en" shows reads its fold moved: the view
/// refuses in `SHAPED`'s words and draws no image; the move undone, it folds again. So for a trim
/// alone.
#[test]
fn a_shape_that_moves_a_channel_refuses_and_its_undoing_folds_again() {
    let mut h = tabled(vec2(900.0, 360.0), 1.0);
    h.state_mut().shape = Some(ShapeState::default());
    h.state_mut().persistence = Some("en");
    assert!(folded(&mut h).complete);
    h.state_mut().shape.as_mut().unwrap().set_offset(EN, 5);
    let f = until(&mut h, |f| f.anchors[0].total.is_none());
    assert_eq!(f.anchors[0].key, SHAPED.english());
    assert!(textures(&h).is_empty());
    h.state_mut().shape.as_mut().unwrap().set_offset(EN, 0);
    let f = until(&mut h, |f| f.complete);
    assert_eq!(f.anchors[0].key, "share of 2 occurrences");
    assert_eq!(textures(&h).len(), 1);
    let trim = |h: &mut Harness<'static, Host>, keep| {
        h.state_mut().shape.as_mut().unwrap().set_keep(EN, keep);
    };
    trim(&mut h, Some(1..20));
    let f = until(&mut h, |f| f.anchors[0].total.is_none());
    assert_eq!(f.anchors[0].key, SHAPED.english());
    assert!(textures(&h).is_empty());
    trim(&mut h, None);
    let f = until(&mut h, |f| f.complete);
    assert_eq!(f.anchors[0].key, "share of 2 occurrences");
    assert_eq!(textures(&h).len(), 1);
}

/// 1 ns a tick. run1/CLK rising at 10, 20 and 30 ns and run2/CLK at 12, 22, 32, 42 and 52, each
/// falling 5 ns after; run1/I and run2/I, analog, a sample every 10 ns. Named as a merge names
/// its runs' channels.
fn merged() -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |n: &str| DeclaredChannel::new(n.into(), DeclaredKind::digital(false));
    let analog = |n: &str| {
        let kind = DeclaredKind::analog("A".into(), Ratio::integer(10).unwrap(), AnalogCoding::F32);
        DeclaredChannel::new(n.into(), kind)
    };
    let channels = vec![
        digital("run1/CLK"),
        analog("run1/I"),
        digital("run2/CLK"),
        analog("run2/I"),
    ];
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let d = Declaration::new(timebase, channels, vec![source]);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for c in [1, 3] {
        w.run(c, 0, 0).unwrap();
        for k in 0..7 {
            w.sample(c, k as f32 * 0.1).unwrap();
        }
    }
    let mut edges: Vec<(i64, usize)> = Vec::new();
    for t in [10, 20, 30] {
        edges.extend([(t, 0), (t + 5, 0)]);
    }
    for t in [12, 22, 32, 42, 52] {
        edges.extend([(t, 2), (t + 5, 2)]);
    }
    edges.sort();
    for (t, c) in edges {
        w.edge(c, t).unwrap();
    }
    let mut file = w.take_output();
    file.extend(w.finish(70, &[70; 2], Finish::default()).unwrap().tail);
    file
}

/// A harness showing `merged`, its sidecar the one table `body` declares.
fn merged_shown(body: &str) -> Harness<'static, Host> {
    let bytes: Arc<[u8]> = merged().into();
    let id = Footer::parse_file(&bytes).unwrap().header.content_id;
    let sidecar =
        format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n{body}");
    let mut h = harness_sized(ViewState::default(), vec2(900.0, 360.0), 1.0, false);
    let open = move || Ok(Arc::new(Arc::clone(&bytes)) as _);
    let v = Viewer::open_bytes(
        &h.ctx,
        open,
        ViewerOptions::default(),
        Some((&sidecar, &[])),
    )
    .unwrap();
    let host = h.state_mut();
    host.viewer = Some(v);
    (host.trace, host.flags, host.include_zero) = (None, vec![], false);
    (host.lanes, host.traces) = (vec![0, 2], vec![TraceState::new(1)]);
    host.persistence = Some("t");
    h
}

/// T10. Each run's current around its own clock's rises: two anchors, run1/CLK's 3 rises and
/// run2/CLK's 5, counted apart, a key line each naming its anchor.
#[test]
fn each_runs_trace_folds_around_its_own_anchor_counted_apart() {
    let mut h = merged_shown(
        "[[persistence]]\nid = \"t\"\nanchor = \"run1/CLK:rise\"\naround = \"-2ns..6ns\"\nscale = \"own\"\n\
         traces = [{ channel = \"run1/I\" }, \
         { channel = \"run2/I\", anchor = \"run2/CLK:rise\" }]\n",
    );
    let f = folded(&mut h);
    assert!(f.complete, "{f:?}");
    let counts: Vec<_> = f.anchors.iter().map(|a| (a.folded, a.total)).collect();
    assert_eq!(counts, [(3, Some(3)), (5, Some(5))]);
    assert!(
        f.anchors[0].key.starts_with("run1/CLK"),
        "{:?}",
        f.anchors[0].key
    );
    assert!(
        f.anchors[0].key.ends_with(": share of 3 occurrences"),
        "{:?}",
        f.anchors[0].key
    );
    assert!(
        f.anchors[1].key.starts_with("run2/CLK"),
        "{:?}",
        f.anchors[1].key
    );
    assert!(
        f.anchors[1].key.ends_with(": share of 5 occurrences"),
        "{:?}",
        f.anchors[1].key
    );
    assert_eq!(textures(&h).len(), 2);
}
