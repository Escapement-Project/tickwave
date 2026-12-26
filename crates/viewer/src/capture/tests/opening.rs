//! What a capture opens from and with: a file, a zip or an address, and its sidecar or what is
//! wrong with it.

use escapement_tickwave_egui::Progress;

use super::*;
use crate::capture::annotating::REFUSED_LEAD;

/// A sidecar with three problems opens the capture with the rest of it, and lists them under the
/// toolbar from the first frame, under the web's lead, a line each, in place of the toolbar's
/// one-line notice. Close puts the box away.
#[test]
fn a_sidecars_problems_are_listed_a_line_each_and_the_box_closes() {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("capture.tickwave");
    fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
    fs::write(
        sidecar::beside(&recording),
        format!(
            r#"format = "tickwave-annotations/1"
recording_id = "{CONTENT}"

[[annotation]]
id = "nowhere"
start = 376800000
channels = ["NOPE"]

[[annotation]]
id = "backwards"
start = 376800000
end = 376700000

[[annotation]]
id = "late"
start = 999999999999

[[annotation]]
id = "kept"
start = 376900000
kind = "mark"
"#
        ),
    )
    .unwrap();
    // The desktop face, whose Close is taller than the lead: the box cut its list off in it.
    let mut capture = Scene::open(recording, None, egui::vec2(1600.0, 900.0));
    assert_eq!(capture.failure(), None, "no toolbar notice");
    let shown = capture.viewer.recording(|r| {
        r.load_markers().unwrap();
        r.marker_count()
    });
    assert_eq!(shown, 1, "the one that holds");
    let nodes = capture.whole(vec![]);
    let labels = heard(&nodes);
    let lead = (labels.iter())
        .position(|l| l == PROBLEMS_LEAD)
        .unwrap_or_else(|| panic!("no lead in {labels:?}"));
    let problems: Vec<&str> = (labels.iter())
        .filter(|l| l.starts_with("annotation "))
        .map(String::as_str)
        .collect();
    let three = [
        "annotation 1: no channel \"NOPE\"",
        "annotation 2: ends before it starts",
        "annotation 3: ticks 999999999999 to 999999999999 fall outside the capture, 0..523583100",
    ];
    assert_eq!(problems, three, "{labels:?}");
    let first = labels.iter().position(|l| l.starts_with("annotation "));
    assert!(
        first.is_some_and(|f| f > lead),
        "under the lead: {labels:?}"
    );
    // Drawn whole, frames on: AccessKit gives a line the box cuts off too.
    for _ in 0..3 {
        capture.whole(vec![]);
    }
    // The lines drawn, each with its bounds and clip, taken before the output drops:
    // dropped as a failing assertion unwinds, an output that carries texture changes aborts
    // the run.
    let out = capture.whole_output(vec![]);
    let drawn: Vec<(String, egui::Rect, egui::Rect)> = (out.shapes.iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.text().starts_with("annotation ") => Some((
                text.galley.text().to_owned(),
                text.visual_bounding_rect(),
                s.clip_rect,
            )),
            _ => None,
        })
        .collect();
    out.drop_without_applying_deltas();
    for (words, bounds, clip) in &drawn {
        assert!(
            clip.contains_rect(*bounds),
            "{words:?} cut off: {bounds:?} in {clip:?}"
        );
    }
    assert_eq!(drawn.len(), 3);
    capture.click(at(&nodes, "Close").center());
    let labels = heard(&capture.whole(vec![]));
    assert!(!labels.iter().any(|l| l == PROBLEMS_LEAD), "{labels:?}");
    assert!(
        !labels.iter().any(|l| l.starts_with("annotation ")),
        "{labels:?}"
    );
}

/// An include that's there and doesn't read costs its own lines alone, and the list says why it
/// didn't read.
#[test]
fn an_include_that_doesnt_read_is_listed_with_why() {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("capture.tickwave");
    fs::copy(fixture("identify-swd.tickwave"), &recording).unwrap();
    fs::write(dir.path().join("odd.jsonl"), [0xff, 0xfe]).unwrap();
    fs::write(
        sidecar::beside(&recording),
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n\
             include = [\"odd.jsonl\"]\n\n[[annotation]]\nid = \"kept\"\nstart = 376900000\n"
        ),
    )
    .unwrap();
    let mut capture = Scene::new(&context(), recording, None, egui::vec2(1600.0, 900.0));
    let shown = capture.viewer.recording(|r| {
        r.load_markers().unwrap();
        r.marker_count()
    });
    assert_eq!(shown, 1, "the hand-written file's");
    let labels = heard(&capture.whole(vec![]));
    let lines: Vec<&str> = (labels.iter())
        .filter(|l| l.contains("odd.jsonl"))
        .map(String::as_str)
        .collect();
    assert_eq!(
        lines,
        [
            "Could not read the included odd.jsonl: stream did not contain valid UTF-8",
            "odd.jsonl: included but not provided",
        ],
        "{labels:?}"
    );
}

/// A sidecar opened over the capture shown that isn't this recording's isn't opened: the capture
/// keeps its own annotations, and its box lists the other's problems under "The sidecar has
/// problems, so it wasn't opened:", a line each, in place of a one-line error. Close puts the
/// box away. A sidecar that opens takes the capture's place, one that lists problems too.
#[test]
fn a_sidecar_with_problems_opened_over_a_capture_is_listed_and_not_opened() {
    if !generated("identify-swd.swd.jsonl") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let sidecar = dir.path().join("problems.annotations.toml");
    fs::write(
        &sidecar,
        format!(
            r#"format = "tickwave-annotations/1"
recording_id = "blake3:{}"

[[annotation]]
id = "nowhere"
start = 376800000
channels = ["NOPE"]

[[annotation]]
id = "backwards"
start = 376800000
end = 376700000

[[annotation]]
id = "late"
start = 999999999999
"#,
            "ab".repeat(32)
        ),
    )
    .unwrap();
    let ctx = context();
    let recording = fixture("identify-swd.tickwave");
    let own = sidecar::beside(&recording);
    let mut shown = Scene::new(&ctx, recording.clone(), None, egui::vec2(1600.0, 900.0));
    shown.catalogued();
    let mut good = Capture::open(&ctx, recording.clone(), Some(own.clone())).unwrap();
    assert!(!shown.refuse_sidecar(&mut good), "one that opens");
    let some = dir.path().join("some.annotations.toml");
    let text = fs::read_to_string(&sidecar).unwrap();
    fs::write(
        &some,
        text.replace(&format!("blake3:{}", "ab".repeat(32)), CONTENT),
    )
    .unwrap();
    let mut with_some = Capture::open(&ctx, recording.clone(), Some(some.clone())).unwrap();
    assert!(!shown.refuse_sidecar(&mut with_some), "one with problems");
    assert_eq!(with_some.sidecar_path(), Some(some.as_path()));
    assert!(
        with_some.annotation_failure().is_some(),
        "and it lists them"
    );
    let mut opened = Capture::open(&ctx, recording, Some(sidecar)).unwrap();
    assert!(shown.refuse_sidecar(&mut opened));
    let nodes = shown.whole(vec![]);
    let labels = heard(&nodes);
    let lead = (labels.iter())
        .position(|l| l == REFUSED_LEAD)
        .unwrap_or_else(|| panic!("no lead in {labels:?}"));
    assert!(!labels.iter().any(|l| l == PROBLEMS_LEAD), "{labels:?}");
    let problems: Vec<&str> = (labels.iter())
        .filter(|l| l.starts_with("annotation "))
        .map(String::as_str)
        .collect();
    let three = [
        "annotation 1: no channel \"NOPE\"",
        "annotation 2: ends before it starts",
        "annotation 3: ticks 999999999999 to 999999999999 fall outside the capture, 0..523583100",
    ];
    assert_eq!(problems, three, "{labels:?}");
    let first = labels.iter().position(|l| l.starts_with("annotation "));
    assert!(
        first.is_some_and(|f| f > lead),
        "under the lead: {labels:?}"
    );
    assert_eq!(shown.failure(), None, "no one-line error");
    assert_eq!(shown.sidecar_path(), Some(own.as_path()));
    assert_eq!(count(&nodes), "\u{2013} of 16", "its own annotations");
    shown.click(at(&nodes, "Close").center());
    let nodes = shown.whole(vec![]);
    let labels = heard(&nodes);
    assert!(!labels.iter().any(|l| l == REFUSED_LEAD), "{labels:?}");
    assert!(
        !labels.iter().any(|l| l.starts_with("annotation ")),
        "{labels:?}"
    );
    assert_eq!(count(&nodes), "\u{2013} of 16");
}

/// A recording opened from a zip, deflated there and so read from a spool file, opens with
/// the zip's sidecar, and its decode and its editor read it through its bytes: where it stands
/// beside the zip there is no file.
#[test]
fn a_zipped_recording_decodes_and_edits_through_its_bytes() {
    let spools = tempfile::tempdir().unwrap();
    let items = crate::source::unzip(&fixture("zip/deflated.zip"), spools.path()).unwrap();
    let source = items[0].source().unwrap();
    let hand = crate::source::hand(&items[1], &[], &source.path());
    let ctx = egui::Context::default();
    let capture = Capture::open_source(&ctx, source, hand).unwrap();
    let mut scene = Scene {
        capture,
        menus: Menus::default(),
        panel: Size::default(),
        ctx: ctx.clone(),
        size: egui::vec2(1000.0, 600.0),
    };
    let path = scene.path();
    assert!(!path.exists(), "{path:?}");
    let markers = |c: &Capture| {
        c.viewer.recording(|r| {
            r.load_markers().unwrap();
            r.marker_count()
        })
    };
    let plain = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
    assert_ne!(markers(&plain), 1, "the file's own sidecar");
    assert_eq!(markers(&scene), 1, "the zip's");
    scene.decode_with(&ctx, Recipe::default());
    let t = Instant::now();
    while opened_with(&path).is_empty() {
        assert!(t.elapsed() < Duration::from_secs(20), "the decode's open");
        scene.whole(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    let hand = opened_with(&path).remove(0).unwrap_or_default();
    assert!(hand.contains("from-a-zip"), "{hand}");
    scene.open_document(&ctx, None);
    let text = loop {
        scene.whole(vec![]);
        if let Some(doc) = scene.annotating.editing.document() {
            break doc.text().to_owned();
        }
        assert!(
            matches!(scene.annotating.editing, Editing::Loading { .. }),
            "{}",
            scene.annotation_failure().unwrap_or_default()
        );
        assert!(t.elapsed() < Duration::from_secs(20), "the document");
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(text.contains("id = \"from-a-zip\""), "{text}");
}

/// `served` at an address of a server keeping to RFC 9110, opened by it and drawn: the
/// server, and the scene.
fn by_address(
    served: Vec<u8>,
    size: egui::Vec2,
) -> Result<(crate::http::tests::Server, Scene), String> {
    use crate::http::tests::{open, options, ranged, serve};
    let server = serve(move |asked| ranged(&served, asked, "\"v1\""));
    let spools = std::env::temp_dir();
    let http = open(&server.url("/r.tickwave"), options(&spools)).unwrap();
    let ctx = context();
    let source = crate::source::Source::Url(Arc::new(http));
    let capture = Capture::open_source(&ctx, source, None).map_err(|f| f.words())?;
    let menus = Menus::default();
    let scene = Scene {
        capture,
        menus,
        panel: Size::default(),
        ctx,
        size,
    };
    Ok((server, scene))
}

/// Frames of `scene` until its viewer has answered and the server has taken no request for
/// 300 ms: what has been fetched by then, requests and bytes.
fn settled(scene: &mut Scene, server: &crate::http::tests::Server) -> (usize, u64) {
    let t = Instant::now();
    let mut last = (server.counts(), Instant::now());
    loop {
        scene.whole(vec![]);
        let now = server.counts();
        if now != last.0 {
            last = (now, Instant::now());
        }
        let quiet = last.1.elapsed() > Duration::from_millis(300);
        if quiet && scene.viewer.answer().is_some() && !scene.viewer.busy() {
            return now;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "settled");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A recording opened by its address fetches what its first frame needs, not the file: of a
/// recording of many blocks, under a quarter of its bytes. The sidecar beside an address
/// isn't guessed at.
#[test]
fn an_address_fetches_what_the_first_frame_needs() {
    let file = crate::http::tests::written_once();
    let (server, mut scene) = by_address(file.to_vec(), egui::vec2(1600.0, 900.0)).unwrap();
    assert_eq!(scene.path(), PathBuf::from("r.tickwave"));
    assert_eq!(scene.sidecar_path(), None);
    assert_eq!(scene.source.beside(), None);
    let (requests, bytes) = settled(&mut scene, &server);
    assert!(file.len() > 2 << 20, "{} bytes", file.len());
    assert!(
        bytes * 4 < file.len() as u64,
        "{requests} requests, {bytes} of {} bytes",
        file.len()
    );
    assert!(server.asked().iter().all(|a| a.path == "/r.tickwave"));
    // One reader, which everything that reads the recording shares: its end asked for once.
    let ends = (server.asked().iter())
        .filter(|a| a.range.as_deref() == Some("bytes=-32768"))
        .count();
    assert_eq!(ends, 1);
}

/// Save has a place of its own for a sidecar read from disk and beside a local recording;
/// not for one read from a zip or by an address, or beside either, where it asks first.
#[test]
fn save_has_a_place_only_on_disk() {
    let ctx = egui::Context::default();
    let local = Capture::open(&ctx, fixture("identify-swd.tickwave"), None).unwrap();
    assert!(local.annotating.placed, "beside a local file");
    let spools = tempfile::tempdir().unwrap();
    let items = crate::source::unzip(&fixture("zip/deflated.zip"), spools.path()).unwrap();
    let source = items[0].source().unwrap();
    let hand = crate::source::hand(&items[1], &[], &source.path());
    let zipped = Capture::open_source(&ctx, source.clone(), hand).unwrap();
    assert!(!zipped.annotating.placed, "the zip's sidecar");
    let bare = Capture::open_source(&ctx, source, None).unwrap();
    assert!(!bare.annotating.placed, "beside a zip's file");
    let file = std::fs::read(fixture("identify-swd.tickwave")).unwrap();
    let (_server, scene) = by_address(file, egui::vec2(800.0, 600.0)).unwrap();
    assert!(!scene.annotating.placed, "an address");
}

/// The capture's title is the recording's, or its file's name where it states none.
#[test]
fn a_capture_is_titled_by_its_recording() {
    let ctx = egui::Context::default();
    let title = |name| {
        Capture::open(&ctx, fixture(name), None)
            .unwrap()
            .title()
            .to_owned()
    };
    assert_eq!(title("energy.tickwave"), "A synthetic energy capture");
    assert_eq!(title("identify-swd.tickwave"), "identify-swd.tickwave");
}

#[test]
fn adjacent_sidecar_loads_generated_markers_view_and_decoders() {
    let dir = tempfile::tempdir().unwrap();
    let recording = dir.path().join("capture.tickwave");
    fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/identify-swd.tickwave"
        ),
        &recording,
    )
    .unwrap();
    fs::write(
        sidecar::beside(&recording),
        format!(
            r#"format = "tickwave-annotations/1.1"
recording_id = "{CONTENT}"
include = ["events.jsonl"]

[view]
channels = ["SWDIO", "SWCLK"]
start = 377090000
end = 377250000

[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = {{ SWCLK = "SWCLK", SWDIO = "SWDIO" }}

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = {{ transfers = {{ analysis = "wire" }} }}

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = {{ accesses = {{ analysis = "adi" }} }}

[[annotation]]
id = "first-read"
ref = "wire/transfer/377095057"
label = "First read"
"#
        ),
    )
    .unwrap();
    let events = dir.path().join("events.jsonl");
    fs::write(
        &events,
        format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"events\",\"recording_id\":\"{CONTENT}\"}}\n\
             {{\"id\":\"ready\",\"start\":377100000,\"label\":\"Ready\"}}\n"
        ),
    )
    .unwrap();

    let ctx = egui::Context::default();
    let mut capture = Capture::open(&ctx, recording.clone(), None).unwrap();
    assert_eq!(capture.failure(), None);
    assert_eq!(capture.state.window, Window::At(377090000..377250000));
    capture.viewer.recording(|r| {
        let page = r.try_markers(377090000..377250000, None, 10).unwrap();
        assert_eq!(page.entries[0].annotation.id, "events/ready");
        assert_eq!(r.decoded_aliases().unwrap().len(), 1);
    });
    let (decode, _) = capture.decoding.decode.as_ref().unwrap();
    assert_eq!(decode.recipe().analyses[0].id, "wire");
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match decode.progress() {
            Progress::Running(analyses)
                if analyses.len() == 3
                    && analyses.iter().all(|analysis| analysis.finished.is_some()) =>
            {
                break;
            }
            Progress::Refused(problem) => panic!("{problem}"),
            _ => assert!(Instant::now() < deadline, "decoder did not bind"),
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    jump(&mut capture, "events/ready", None);
    assert_eq!(
        capture.state.window,
        Window::At(navigation::around(377100000..377100000, capture.length))
    );
    jump(&mut capture, "first-read", None);
    assert_eq!(capture.navigating.problem, None);
    let framed = capture.state.window.clone();
    assert_ne!(framed, Window::At(377090000..377250000));
    assert!(
        capture
            .decoding
            .decode
            .as_ref()
            .unwrap()
            .1
            .panel
            .selected
            .is_some()
    );

    jump(
        &mut capture,
        "wire/request/377095057",
        Some("377.09ms..377.25ms"),
    );
    assert_eq!(capture.navigating.problem, None);
    assert_eq!(capture.state.window, Window::At(377090000..377250000));

    jump(&mut capture, "not-an-annotation", None);
    assert_eq!(capture.state.window, Window::At(377090000..377250000));
    assert!(
        capture
            .navigating
            .problem
            .as_deref()
            .unwrap()
            .contains("No annotation")
    );
    capture.navigating.problem = None;
    jump(&mut capture, "mem/mem-read/380577389", None);
    assert_eq!(capture.navigating.problem, None);
    assert_eq!(
        capture.state.window,
        Window::At(navigation::around(380576889..380670081, capture.length))
    );

    let explicit = dir.path().join("explicit.toml");
    fs::write(
        &explicit,
        format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{CONTENT}\"\n"),
    )
    .unwrap();
    let capture = Capture::open(&ctx, recording.clone(), Some(explicit)).unwrap();
    assert_eq!(capture.failure(), None);
    assert_eq!(capture.viewer.recording(|r| r.marker_count()), 0);
    assert!(capture.decoding.decode.is_none());

    fs::remove_file(events).unwrap();
    let capture = Capture::open(&ctx, recording, None).unwrap();
    assert!(
        capture
            .annotation_failure()
            .unwrap()
            .contains("events.jsonl")
    );
    assert!(!capture.lanes.is_empty());
}
