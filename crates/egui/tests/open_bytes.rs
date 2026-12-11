//! A viewer over bytes in memory answers as the same recording opened by its path, its sidecar
//! read the same, and `reopen` calls its opener again.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use egui_kittest::Harness;
use escapement_tickwave_egui::{Graph, Palette, ViewState, Viewer, ViewerOptions};
use escapement_tickwave_view::format::annotations::Included;
use escapement_tickwave_view::{Answer, Bytes, Error};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/fixtures")
        .join(name)
}

struct Host {
    viewer: Viewer,
    state: ViewState,
    palette: Palette,
}

/// What a graph of energy's first trace and its lanes asks of `open`'s viewer, once answered.
fn answered(open: impl FnOnce(&egui::Context) -> Viewer) -> Answer {
    let ctx = egui::Context::default();
    let host = Host {
        viewer: open(&ctx),
        state: ViewState::default(),
        palette: Palette::from_visuals(&egui::Visuals::default()),
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(800.0, 400.0))
        .build_ui_state(
            |ui, host: &mut Host| {
                ui.add(
                    Graph::new(&host.viewer, &mut host.state, &host.palette, 0)
                        .motion(false)
                        .lanes(&[2, 3, 4]),
                );
            },
            host,
        );
    for _ in 0..1000 {
        h.step();
        let viewer = &h.state().viewer;
        if let Some(a) = viewer.answer().filter(|_| !viewer.busy()) {
            return Answer::clone(&a);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("no answer");
}

/// The bytes of fixture `name`, as an opener gives them.
fn in_memory(name: &str) -> impl Fn() -> io::Result<Arc<dyn Bytes>> + Send + Sync + 'static {
    let bytes: Arc<[u8]> = std::fs::read(fixture(name)).unwrap().into();
    move || Ok(Arc::new(Arc::clone(&bytes)) as Arc<dyn Bytes>)
}

#[test]
fn bytes_in_memory_answer_as_the_file_does() {
    let by_path = answered(|ctx| Viewer::open(ctx, &fixture("energy.tickwave")).unwrap());
    let mut in_bytes = answered(|ctx| {
        Viewer::open_bytes(
            ctx,
            in_memory("energy.tickwave"),
            ViewerOptions::default(),
            None,
        )
        .unwrap()
    });
    assert_ne!(in_bytes.revision, by_path.revision, "two recordings");
    in_bytes.revision = by_path.revision;
    assert!(in_bytes == by_path, "the same answer");
}

/// A sidecar handed to `open_bytes` is read as `open_annotated` reads it from a path.
#[test]
fn a_sidecar_is_read_as_beside_a_path() {
    let hand = "format = \"tickwave-annotations/1\"\nrecording = \"energy.tickwave\"\n\
                recording_id = \"blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326\"\n\n[[annotation]]\nid = \"a\"\nstart = 1000\n\n\
                [[annotation]]\nid = \"b\"\nstart = 2000\nend = 3000\n";
    let ctx = egui::Context::default();
    let included: [Included<'_>; 0] = [];
    let markers = |v: &Viewer| {
        v.recording(|r| {
            r.load_markers().unwrap();
            r.marker_count()
        })
    };
    let by_path =
        Viewer::open_annotated(&ctx, &fixture("energy.tickwave"), hand, &included).unwrap();
    let in_bytes = Viewer::open_bytes(
        &ctx,
        in_memory("energy.tickwave"),
        ViewerOptions::default(),
        Some((hand, &included)),
    )
    .unwrap();
    assert_eq!(markers(&in_bytes), 2);
    assert_eq!(markers(&in_bytes), markers(&by_path));
}

/// `reopen` calls the opener again; a recording cut off before its footer is `Unfinished`.
#[test]
fn reopen_opens_again_and_a_cut_recording_is_unfinished() {
    let ctx = egui::Context::default();
    let opened = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&opened);
    let bytes = in_memory("energy.tickwave");
    let open = move || {
        counted.fetch_add(1, Ordering::Relaxed);
        bytes()
    };
    let viewer = Viewer::open_bytes(&ctx, open, ViewerOptions::default(), None).unwrap();
    assert_eq!(opened.load(Ordering::Relaxed), 1);
    viewer.reopen().unwrap();
    assert_eq!(opened.load(Ordering::Relaxed), 2);

    let cut: Arc<[u8]> = std::fs::read(fixture("swd50-cut.tickwave")).unwrap()[..60_000].into();
    let open = move || Ok(Arc::new(Arc::clone(&cut)) as Arc<dyn Bytes>);
    let got = Viewer::open_bytes(&ctx, open, ViewerOptions::default(), None);
    assert!(matches!(got, Err(Error::Unfinished)), "{:?}", got.err());
}
