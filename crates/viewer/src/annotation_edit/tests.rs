use super::*;
use escapement_tickwave_egui::view::time::{parse_time, to_ticks};
use escapement_tickwave_format::annotations::Time;
use std::fs;
use std::time::{Duration, Instant};

/// A document's mode with only where Save writes given.
fn placed(placed: bool) -> Mode {
    Mode {
        placed,
        ..Mode::default()
    }
}

/// An alias of a generated annotation changed, previewed with no save, saved, and bundled
/// into a copy: Save writes the file and opens nothing, and the next save checks against what
/// it wrote.
#[test]
fn edit_a_generated_alias_save_and_bundle_a_copy() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    let before = include_bytes!("../../../../web/fixtures/identify-swd.tickwave");
    fs::write(&capture, before).unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let id = viewer.recording(|r| r.content_id()).unwrap();
    let path = sidecar::beside(&capture);
    let hand = format!(
        r#"format = "tickwave-annotations/1"
recording_id = "{id}"
include = ["events.jsonl"]

# Keep this note.
[[annotation]]
id = "on-page"
ref = "events/ready"
label = "Ready"
values = {{ evidence = "17" }}
"#
    );
    let generated = format!(
        "{{\"format\":\"tickwave-annotations/1\",\"source\":\"events\",\"recording_id\":\"{id}\"}}\n\
         {{\"id\":\"ready\",\"start\":377100000}}\n"
    );
    fs::write(&path, &hand).unwrap();
    fs::write(dir.path().join("events.jsonl"), &generated).unwrap();
    let sidecar = Some(Arc::new(Sidecar::load(path.clone()).unwrap().0));
    let mut document = Document::open(
        capture.clone(),
        Arc::clone(&viewer),
        sidecar,
        Vec::new(),
        Some("on-page".into()),
        placed(true),
    )
    .unwrap();
    assert_eq!(document.state(), "");
    let label = |viewer: &Viewer| {
        viewer.recording(|r| {
            let page = r.markers(i64::MIN..i64::MAX, None, 100);
            (page.entries.iter())
                .find(|m| m.annotation.id == "on-page")
                .and_then(|m| m.annotation.label.clone())
        })
    };
    let mut alias = document
        .draft
        .as_ref()
        .unwrap()
        .fields(document.header.timebase);
    alias.label = Some("Ready to read".into());
    document.apply(
        &ctx,
        Op::Replace {
            index: 0,
            fields: alias,
        },
    );
    assert!(matches!(
        finish(&mut document),
        Some(Landed::Shown { aliases: false })
    ));
    let updated = hand.replace("label = \"Ready\"", "label = \"Ready to read\"");
    assert_eq!(document.hand, updated);
    assert_eq!(document.state(), "Changes not saved");
    assert_eq!(
        label(&viewer).as_deref(),
        Some("Ready to read"),
        "previewed"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), hand, "not saved yet");
    let dest = dir.path().join("share.tickwave");
    document.write(&ctx, dest.clone(), Output::RecordingCopy, false);
    assert!(finish(&mut document).is_none());
    assert_eq!(fs::read(&capture).unwrap(), before);
    let bundled = Viewer::open(&ctx, &dest).unwrap();
    bundled.recording(|r| {
        assert_eq!(r.content_id(), Some(id));
        let files = r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files;
        assert_eq!(files["capture.annotations.toml"], updated);
        assert_eq!(files["events.jsonl"], generated);
    });
    document.write(&ctx, path.clone(), Output::Sidecar, false);
    let Some(Landed::Saved { sidecar: saved, .. }) = finish(&mut document) else {
        panic!("saved");
    };
    assert_eq!(saved.hand, updated);
    assert_eq!(document.state(), "Saved capture.annotations.toml");
    assert_eq!(fs::read_to_string(&path).unwrap(), updated);
    assert_eq!(
        fs::read_to_string(dir.path().join("events.jsonl")).unwrap(),
        generated
    );
    // The next save checks against the file it wrote.
    let mut alias = document
        .draft
        .as_ref()
        .unwrap()
        .fields(document.header.timebase);
    alias.label = Some("Ready again".into());
    document.apply(
        &ctx,
        Op::Replace {
            index: 0,
            fields: alias,
        },
    );
    finish(&mut document);
    assert_eq!(document.state(), "Changes not saved");
    document.write(&ctx, path.clone(), Output::Sidecar, false);
    assert!(matches!(finish(&mut document), Some(Landed::Saved { .. })));
    assert!(fs::read_to_string(&path).unwrap().contains("Ready again"));
}

/// A copy of the capture opens as the view stands, whatever its sidecar said of that; the
/// sidecar saved, or copied by itself, says what it did. A view as the sidecar has it leaves
/// the copy's as it's written.
#[test]
fn a_copy_of_the_capture_opens_as_the_view_stands() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    fs::write(
        &capture,
        include_bytes!("../../../../web/fixtures/identify-swd.tickwave"),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let id = viewer.recording(|r| r.content_id()).unwrap();
    let path = sidecar::beside(&capture);
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n[view]\n\
         channels = ['SWDIO']  # alone\nend = \"0.4 s\"\ncolour = \"#d9480f\"\n"
    );
    fs::write(&path, &hand).unwrap();
    let sidecar = Some(Arc::new(Sidecar::load(path.clone()).unwrap().0));
    let mut document = Document::open(
        capture,
        Arc::clone(&viewer),
        sidecar,
        Vec::new(),
        None,
        placed(true),
    )
    .unwrap();
    let axis = crate::carry::Axis::of(document.header.timebase, &document.header.sources);
    let length = document.header.length;
    let mut copied = |channels: &[&str], window: Option<Range<i64>>, name: &str| {
        document.opens = Opens {
            channels: channels.iter().map(|c| c.to_string()).collect(),
            window: window.map(|w| (w, axis)),
        };
        let dest = dir.path().join(name);
        document.write(&ctx, dest.clone(), Output::RecordingCopy, false);
        assert!(finish(&mut document).is_none());
        assert_eq!(document.problem, None);
        assert_eq!(document.hand, hand, "the sidecar stays");
        let copy = Viewer::open(&ctx, &dest).unwrap();
        copy.recording(|r| {
            let mut files = r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files;
            files.remove("capture.annotations.toml").unwrap()
        })
    };
    let table = |view: &str| hand[..hand.find("[view]").unwrap()].to_owned() + view;
    assert_eq!(
        copied(&["SWDIO"], Some(0..400_000_000), "same.tickwave"),
        hand
    );
    assert_eq!(
        copied(
            &["SWCLK", "SWDIO"],
            Some(377_000_000..378_000_000),
            "both.tickwave"
        ),
        table("[view]\nstart = \"377.000000 ms\"\nend = \"378.000000 ms\"\ncolour = \"#d9480f\"\n")
    );
    // In another order than the recording's, or the whole of it.
    assert_eq!(
        copied(&["SWDIO", "SWCLK"], Some(-5..length), "turned.tickwave"),
        table("[view]\nchannels = [\"SWDIO\", \"SWCLK\"]  # alone\ncolour = \"#d9480f\"\n")
    );
    document.write(&ctx, path.clone(), Output::Sidecar, false);
    finish(&mut document);
    assert_eq!(fs::read_to_string(&path).unwrap(), hand);
}

/// A sidecar the recording bundles, saved beside it, then changed and saved again: the
/// second save checks the file against what the first wrote, read back. The bundle holds its
/// includes in name order and the file names them in another, which the check must not take
/// for a change on disk.
#[test]
fn a_bundled_sidecar_saved_beside_the_capture_saves_again() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain.tickwave");
    fs::write(
        &plain,
        include_bytes!("../../../../web/fixtures/identify-swd.tickwave"),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let id = Viewer::open(&ctx, &plain)
        .unwrap()
        .recording(|r| r.content_id())
        .unwrap();
    let generator = |source: &str, at: i64| {
        format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"{source}\",\"recording_id\":\"{id}\"}}\n\
             {{\"id\":\"{source}1\",\"start\":{at}}}\n"
        )
    };
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
         include = [\"zz.jsonl\", \"aa.jsonl\"]\n"
    );
    let files = std::collections::BTreeMap::from([
        ("annotations.toml".to_owned(), hand),
        ("zz.jsonl".to_owned(), generator("zz", 377_100_000)),
        ("aa.jsonl".to_owned(), generator("aa", 377_200_000)),
    ]);
    let folder = dir.path().join("bundled");
    fs::create_dir(&folder).unwrap();
    let capture = folder.join("capture.tickwave");
    annotation_bundle::write(&plain.clone().into(), &capture, id, files, false).unwrap();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let mut document = Document::open(
        capture.clone(),
        Arc::clone(&viewer),
        None,
        Vec::new(),
        None,
        placed(true),
    )
    .unwrap();
    let add = |document: &mut Document, name: &str| {
        let fields = Fields {
            id: Some(name.into()),
            start: Some(Time::Ticks(377_150_000)),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 0, fields });
        finish(document);
        let path = document.baseline.path.clone();
        document.write(&ctx, path, Output::Sidecar, false);
        assert!(
            matches!(finish(document), Some(Landed::Saved { .. })),
            "{name}"
        );
    };
    add(&mut document, "first");
    add(&mut document, "second");
    let saved = fs::read_to_string(sidecar::beside(&capture)).unwrap();
    assert!(saved.contains("\"second\""), "{saved}");
}

/// A recording from a zip, deflated there, is edited through its bytes: Capture with
/// sidecar… copies it, and Save checks it before replacing the sidecar beside the zip.
#[test]
fn a_zipped_recording_bundles_and_saves_through_its_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("shared.zip");
    fs::write(
        &zip,
        include_bytes!("../../../../web/fixtures/zip/deflated.zip"),
    )
    .unwrap();
    let items = crate::source::unzip(&zip, &dir.path().join("spools")).unwrap();
    let source = items[0].source().unwrap();
    let crate::source::At::Text(text) = &items[1].at else {
        panic!("the zip's sidecar, read")
    };
    let path = dir.path().join("identify-swd.annotations.toml");
    fs::write(&path, text).unwrap();
    let sidecar = Some(Arc::new(Sidecar::load(path.clone()).unwrap().0));
    let ctx = egui::Context::default();
    let opener = {
        let source = source.clone();
        move || source.bytes()
    };
    let viewer = Viewer::open_bytes(&ctx, opener, Default::default(), None).unwrap();
    let viewer = Arc::new(viewer);
    let id = viewer.recording(|r| r.content_id()).unwrap();
    assert!(!source.path().exists(), "{:?}", source.path());
    let mut document = Document::open(
        source,
        Arc::clone(&viewer),
        sidecar,
        Vec::new(),
        None,
        placed(true),
    )
    .unwrap();
    let fields = Fields {
        id: Some("added".into()),
        start: Some(Time::Ticks(377_100_000)),
        ..Fields::default()
    };
    document.apply(&ctx, Op::Insert { index: 1, fields });
    finish(&mut document);
    let dest = dir.path().join("share.tickwave");
    document.write(&ctx, dest.clone(), Output::RecordingCopy, false);
    assert!(finish(&mut document).is_none());
    Viewer::open(&ctx, &dest).unwrap().recording(|r| {
        assert_eq!(r.content_id(), Some(id));
        let files = r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files;
        assert_eq!(files["identify-swd.annotations.toml"], document.hand);
    });
    document.write(&ctx, path.clone(), Output::Sidecar, false);
    let Some(Landed::Saved { .. }) = finish(&mut document) else {
        panic!("saved");
    };
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("id = \"from-a-zip\""), "{saved}");
    assert!(saved.contains("id = \"added\""), "{saved}");
}

/// A sidecar with no place of its own, as one read by its address or from a zip, is written
/// new where the first Save is pointed, its includes beside it, and replaced there from then
/// on; nothing is written where it seemed to stand.
#[test]
fn the_first_save_of_a_sidecar_with_no_place_writes_it_new_where_it_is_pointed() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    fs::write(
        &capture,
        include_bytes!("../../../../web/fixtures/identify-swd.tickwave"),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let id = viewer.recording(|r| r.content_id()).unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"more.jsonl\"]\n"
    );
    let generated = format!(
        "{{\"format\":\"tickwave-annotations/1\",\"source\":\"more\",\"recording_id\":\"{id}\"}}\n"
    );
    // As a sidecar by its address reads: its name alone for a path.
    let sidecar = Arc::new(Sidecar {
        path: PathBuf::from("capture.annotations.toml"),
        hand: hand.clone(),
        files: vec![("more.jsonl".into(), generated.clone())],
    });
    let mut document = Document::open(
        capture,
        viewer,
        Some(sidecar),
        Vec::new(),
        None,
        placed(false),
    )
    .unwrap();
    assert_eq!(document.home, Home::File { placed: false });
    let fields = Fields {
        id: Some("added".into()),
        start: Some(Time::Ticks(377_100_000)),
        ..Fields::default()
    };
    document.apply(&ctx, Op::Insert { index: 0, fields });
    finish(&mut document);
    let chosen = dir.path().join("chosen").join("mine.annotations.toml");
    fs::create_dir(chosen.parent().unwrap()).unwrap();
    document.write(&ctx, chosen.clone(), Output::Sidecar, false);
    let Some(Landed::Saved { sidecar: saved, .. }) = finish(&mut document) else {
        panic!("saved");
    };
    assert_eq!(saved.path, chosen);
    assert_eq!(document.home, Home::File { placed: true });
    assert_eq!(fs::read_to_string(&chosen).unwrap(), document.hand);
    assert_eq!(
        fs::read_to_string(chosen.with_file_name("more.jsonl")).unwrap(),
        generated
    );
    assert!(!Path::new("capture.annotations.toml").exists());
    // From then on Save replaces it where it went.
    let mut fields = document
        .draft
        .as_ref()
        .unwrap()
        .fields(document.header.timebase);
    fields.label = Some("again".into());
    document.apply(&ctx, Op::Replace { index: 0, fields });
    finish(&mut document);
    assert!(document.notes_changed());
    document.write(&ctx, document.baseline.path.clone(), Output::Sidecar, false);
    assert!(matches!(finish(&mut document), Some(Landed::Saved { .. })));
    assert!(!document.notes_changed());
    assert!(
        fs::read_to_string(&chosen)
            .unwrap()
            .contains("label = \"again\"")
    );
}

/// A file the save dialog gave has been asked about there: the first Save of a sidecar with
/// no place of its own writes over one, and so do the menu's sidecar and copy of the recording;
/// but a copy can't take the place of the recording it copies.
#[test]
fn a_file_picked_in_the_save_dialog_is_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    let recorded = include_bytes!("../../../../web/fixtures/identify-swd.tickwave");
    fs::write(&capture, recorded).unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let id = viewer.recording(|r| r.content_id()).unwrap();
    // As a sidecar by its address reads: no place of its own on disk.
    let sidecar = Arc::new(Sidecar {
        path: PathBuf::from("capture.annotations.toml"),
        hand: format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n"),
        files: Vec::new(),
    });
    let mut document = Document::open(
        capture.clone(),
        viewer,
        Some(sidecar),
        Vec::new(),
        None,
        placed(false),
    )
    .unwrap();
    let fields = Fields {
        id: Some("added".into()),
        start: Some(Time::Ticks(377_100_000)),
        ..Fields::default()
    };
    document.apply(&ctx, Op::Insert { index: 0, fields });
    finish(&mut document);
    // The dialog gives `path` for `output`.
    let picked = |document: &mut Document, path: &Path, output: Output| {
        let path = path.to_owned();
        let answer = Pending::spawn(&ctx, "picked", move || Some(path)).unwrap();
        document.dialog = Some((answer, output));
        let t = Instant::now();
        while document.dialog.is_some() {
            document.poll_dialog(&ctx);
            assert!(t.elapsed() < Duration::from_secs(20), "the dialog's answer");
            std::thread::sleep(Duration::from_millis(2));
        }
        settle(document)
    };
    let stale = "# another file\n";
    let chosen = dir.path().join("chosen.annotations.toml");
    fs::write(&chosen, stale).unwrap();
    let landed = picked(&mut document, &chosen, Output::Sidecar);
    assert!(
        matches!(landed, Some(Landed::Saved { .. })),
        "{:?}",
        document.problem
    );
    assert_eq!(fs::read_to_string(&chosen).unwrap(), document.hand);
    let copy = dir.path().join("copy.toml");
    fs::write(&copy, stale).unwrap();
    picked(&mut document, &copy, Output::SidecarCopy);
    assert_eq!(fs::read_to_string(&copy).unwrap(), document.hand);
    let bundled = dir.path().join("bundled.tickwave");
    fs::write(&bundled, stale).unwrap();
    picked(&mut document, &bundled, Output::RecordingCopy);
    let files = Viewer::open(&ctx, &bundled)
        .unwrap()
        .recording(|r| r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files);
    assert_eq!(files["chosen.annotations.toml"], document.hand);
    picked(&mut document, &capture, Output::RecordingCopy);
    let problem = document.problem.clone().unwrap_or_default();
    assert!(problem.contains("can't take the place"), "{problem}");
    assert_eq!(
        fs::read(&capture).unwrap(),
        recorded,
        "the recording as it was"
    );
}

/// A sidecar opened with problems is refused at a change and at Save, its problems a line
/// each in the viewer's words, the decoders' change's on one line in the web's. The text and
/// the file are left as they were.
#[test]
fn a_sidecar_with_problems_is_refused_at_a_change_and_at_save() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    fs::write(
        &capture,
        include_bytes!("../../../../web/fixtures/identify-swd.tickwave"),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let id = viewer.recording(|r| r.content_id()).unwrap();
    let path = sidecar::beside(&capture);
    let hand = format!(
        r#"format = "tickwave-annotations/1"
recording_id = "{id}"

[[annotation]]
id = "nowhere"
start = 376800000
channels = ["NOPE"]

[[annotation]]
id = "backwards"
start = 376800000
end = 376700000
"#
    );
    fs::write(&path, &hand).unwrap();
    let sidecar = Some(Arc::new(Sidecar::load(path.clone()).unwrap().0));
    let mut document =
        Document::open(capture, viewer, sidecar, Vec::new(), None, placed(true)).unwrap();
    let words = "annotation 1: no channel \"NOPE\"\nannotation 2: ends before it starts";
    let fields = Fields {
        id: Some("fine".into()),
        start: Some(Time::Ticks(377_100_000)),
        ..Fields::default()
    };
    document.apply(&ctx, Op::Insert { index: 2, fields });
    settle(&mut document);
    let refused = format!("the annotations: {words}");
    assert_eq!(document.problem(), Some(refused.as_str()), "the edit");
    let swd = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    document.take_recipe(&ctx, Ok(swd.into()));
    settle(&mut document);
    let one_line = words.replace('\n', "; ");
    assert_eq!(
        document.unwritten(),
        Some(format!("The decoders' change can't go into the sidecar: {one_line}").as_str()),
        "the decoders'"
    );
    assert_eq!(document.hand, hand, "the text as it was");
    document.write(&ctx, path.clone(), Output::Sidecar, false);
    settle(&mut document);
    assert_eq!(document.problem(), Some(refused.as_str()), "the save");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        hand,
        "the file as it was"
    );
}

/// A change clears what the last one said: a refusal's problem, an export's notice.
#[test]
fn a_change_clears_the_last_ones_problem_and_notice() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    fs::write(
        &capture,
        include_bytes!("../../../../web/fixtures/identify-swd.tickwave"),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let mut document =
        Document::open(capture, viewer, None, Vec::new(), None, placed(true)).unwrap();
    let here = |channel: &str| Fields {
        id: Some("here".into()),
        start: Some(Time::Ticks(377_100_000)),
        channels: Some(vec![channel.into()]),
        ..Fields::default()
    };
    let fields = here("NOPE");
    document.apply(&ctx, Op::Insert { index: 0, fields });
    settle(&mut document);
    assert!(document.problem().is_some(), "refused");
    let fields = here("SWDIO");
    document.apply(&ctx, Op::Insert { index: 0, fields });
    settle(&mut document);
    assert_eq!(document.problem(), None, "the problem cleared");
    document.write(
        &ctx,
        dir.path().join("copy.toml"),
        Output::SidecarCopy,
        false,
    );
    settle(&mut document);
    assert!(document.notice.is_some(), "exported");
    document.apply(&ctx, Op::Remove { index: 0 });
    settle(&mut document);
    assert_eq!(document.notice, None, "the notice cleared");
}

/// The form offers a derived channel among the recording's, and a note on one is taken and
/// saved.
#[test]
fn a_note_on_a_derived_channel_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("energy.tickwave");
    fs::write(
        &capture,
        include_bytes!("../../../../web/fixtures/energy.tickwave"),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let mut document =
        Document::open(capture, viewer, None, Vec::new(), None, placed(true)).unwrap();
    let fields = Fields {
        id: Some("peak".into()),
        start: Some(Time::Ticks(1000)),
        channels: Some(vec!["P".into()]),
        ..Fields::default()
    };
    document.apply(&ctx, Op::Insert { index: 0, fields });
    settle(&mut document);
    assert_eq!(document.problem(), None);
    let path = dir.path().join("energy.annotations.toml");
    document.write(&ctx, path.clone(), Output::Sidecar, false);
    settle(&mut document);
    assert_eq!(document.problem(), None);
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("channels = [\"P\"]"), "{saved}");
}

/// Save puts the notes in the recording's own file, its content as it was, and writes no file
/// beside it, and has it open as the view stands. It saves there again, a generator's lines out of
/// order in what the recording held; discarding goes back to what was saved last; and notes
/// another program has put in the recording since are left there.
#[test]
fn save_puts_the_notes_in_the_recording() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    let plain = dir.path().join("plain.tickwave");
    let recorded = include_bytes!("../../../../web/fixtures/identify-swd.tickwave");
    fs::write(&plain, recorded).unwrap();
    let ctx = egui::Context::default();
    let id = Viewer::open(&ctx, &plain)
        .unwrap()
        .recording(|r| r.content_id())
        .unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = [\"more.jsonl\"]\n"
    );
    let generated = format!(
        "{{\"format\":\"tickwave-annotations/1\",\"source\":\"more\",\"recording_id\":\"{id}\"}}\n\
         {{\"id\":\"late\",\"start\":377200000}}\n{{\"id\":\"early\",\"start\":377100000}}\n"
    );
    let files = |hand: &str| {
        let hand = ("capture.annotations.toml".to_owned(), hand.to_owned());
        std::collections::BTreeMap::from([hand, ("more.jsonl".to_owned(), generated.clone())])
    };
    annotation_bundle::write(&plain.into(), &capture, id, files(&hand), false).unwrap();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let mut document = Document::open(
        capture.clone(),
        Arc::clone(&viewer),
        None,
        Vec::new(),
        None,
        placed(true),
    )
    .unwrap();
    let held = || {
        let viewer = Viewer::open(&ctx, &capture).unwrap();
        viewer.recording(|r| {
            assert_eq!(r.content_id(), Some(id));
            r.bundled_sidecar(MAX_BUNDLE).unwrap().unwrap().files
        })
    };
    let insert = |document: &mut Document, id: &str| {
        let fields = Fields {
            id: Some(id.into()),
            start: Some(Time::Ticks(377_100_000)),
            ..Fields::default()
        };
        document.apply(&ctx, Op::Insert { index: 0, fields });
        finish(document);
        assert_eq!(document.state(), IN_RECORDING);
    };
    for (note, shown) in [("first", "SWDIO"), ("second", "SWCLK")] {
        insert(&mut document, note);
        document.opens.channels = vec![shown.into()];
        document.save(&ctx, None);
        let landed = finish(&mut document);
        assert!(
            matches!(landed, Some(Landed::Saved { placed: false, .. })),
            "{:?}",
            document.problem
        );
        assert_eq!(document.state(), "Saved capture.tickwave");
        assert_eq!(held()["capture.annotations.toml"], document.hand);
        assert!(document.hand.contains(&format!("id = \"{note}\"")));
        assert!(
            document
                .hand
                .contains(&format!("[view]\nchannels = [\"{shown}\"]"))
        );
    }
    assert!(!sidecar::beside(&capture).exists());

    insert(&mut document, "third");
    document.discard(&ctx);
    finish(&mut document);
    let shown = viewer.recording(|r| {
        let page = r.markers(i64::MIN..i64::MAX, None, 100);
        let mut ids: Vec<_> = page
            .entries
            .iter()
            .map(|m| m.annotation.id.clone())
            .collect();
        ids.sort();
        ids
    });
    assert_eq!(shown, ["first", "more/early", "more/late", "second"]);

    insert(&mut document, "fourth");
    let other = fs::read(&capture).unwrap();
    let source = dir.path().join("other.tickwave");
    fs::write(&source, other).unwrap();
    annotation_bundle::write(&source.into(), &capture, id, files(&hand), true).unwrap();
    document.save(&ctx, None);
    assert!(settle(&mut document).is_none());
    let problem = document.problem.clone().unwrap_or_default();
    assert!(problem.contains("changed on disk"), "{problem}");
    assert_eq!(
        held()["capture.annotations.toml"],
        hand,
        "left as they were"
    );
    assert!(document.changed(), "still to save");
}

/// A program writes its own notes into a file the sidecar includes, and the first time a line that
/// includes it into the sidecar.
#[test]
fn a_save_and_a_programs_notes_are_both_kept() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let capture = at("capture.tickwave");
    let recorded = include_bytes!("../../../../web/fixtures/identify-swd.tickwave");
    fs::write(&capture, recorded).unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let id = viewer.recording(|r| r.content_id()).unwrap();
    let head = format!("format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n");
    let with = format!("{head}include = [\"capture.agent.jsonl\"]\n");
    let agents = |notes: &[&str]| {
        let head = format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"agent\",\"recording_id\":\"{id}\"}}\n"
        );
        let note = |id: &&str| format!("{{\"id\":\"{id}\",\"start\":377200000}}\n");
        let text = head + &notes.iter().map(note).collect::<String>();
        fs::write(at("capture.agent.jsonl"), &text).unwrap();
        text
    };
    let hand = at("capture.annotations.toml");
    let open = || {
        let sidecar = Sidecar::load(hand.clone()).unwrap().0;
        let (viewer, sidecar) = (Arc::clone(&viewer), Some(Arc::new(sidecar)));
        Document::open(
            capture.clone(),
            viewer,
            sidecar,
            Vec::new(),
            None,
            placed(true),
        )
        .unwrap()
    };
    let insert = |document: &mut Document, fields: Fields| {
        document.apply(&ctx, Op::Insert { index: 0, fields });
        finish(document);
    };
    let mine = |id: &str| Fields {
        id: Some(id.into()),
        start: Some(Time::Ticks(377_100_000)),
        ..Fields::default()
    };

    // The first of them changes the sidecar, and what it says to do then can be done.
    fs::write(&hand, &head).unwrap();
    let mut document = open();
    insert(&mut document, mine("early"));
    agents(&["one"]);
    fs::write(&hand, &with).unwrap();
    document.save(&ctx, None);
    settle(&mut document);
    let problem = document.problem.clone().unwrap_or_default();
    assert!(
        problem.contains("Save yours as a sidecar on its own"),
        "{problem}"
    );
    assert_eq!(fs::read_to_string(&hand).unwrap(), with);
    document.write(&ctx, at("mine.toml"), Output::SidecarCopy, false);
    finish(&mut document);
    assert!(
        fs::read_to_string(at("mine.toml"))
            .unwrap()
            .contains("early")
    );

    // Those after it don't, wherever the notes are saved.
    let mut document = open();
    insert(&mut document, mine("late"));
    let more = agents(&["one", "two"]);
    document.write(&ctx, at("copy.toml"), Output::SidecarCopy, false);
    finish(&mut document);
    assert_eq!(document.problem, None);
    document.save(&ctx, None);
    assert!(
        matches!(finish(&mut document), Some(Landed::Saved { .. })),
        "{:?}",
        document.problem
    );
    assert!(fs::read_to_string(&hand).unwrap().contains("late"));
    assert_eq!(fs::read_to_string(at("capture.agent.jsonl")).unwrap(), more);

    // What is saved checks with them as they are now.
    let alias = Fields {
        id: Some("it".into()),
        target: Some("agent/two".into()),
        ..Fields::default()
    };
    insert(&mut document, alias);
    assert_eq!(document.problem, None);
    let before = fs::read_to_string(&hand).unwrap();
    agents(&["one"]);
    document.save(&ctx, None);
    settle(&mut document);
    let problem = document.problem.clone().unwrap_or_default();
    assert!(problem.contains("agent/two"), "{problem}");
    assert_eq!(fs::read_to_string(&hand).unwrap(), before);
}

/// Notes kept in the recording would be hidden by a sidecar that a program has put beside it.
#[test]
fn notes_are_not_saved_in_a_recording_with_a_sidecar_beside_it_since() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    let recorded = include_bytes!("../../../../web/fixtures/identify-swd.tickwave");
    fs::write(&capture, recorded).unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let mut document = Document::open(
        capture.clone(),
        viewer,
        None,
        Vec::new(),
        None,
        placed(true),
    )
    .unwrap();
    let fields = Fields {
        id: Some("mine".into()),
        start: Some(Time::Ticks(377_100_000)),
        ..Fields::default()
    };
    document.apply(&ctx, Op::Insert { index: 0, fields });
    finish(&mut document);
    fs::write(sidecar::beside(&capture), "theirs").unwrap();
    document.save(&ctx, None);
    settle(&mut document);
    let problem = document.problem.clone().unwrap_or_default();
    assert!(
        problem.contains("a sidecar beside the recording"),
        "{problem}"
    );
    assert_eq!(fs::read(&capture).unwrap(), recorded);
    assert!(document.changed(), "still to save");
    let copy = dir.path().join("copy.tickwave");
    document.write(&ctx, copy, Output::RecordingCopy, false);
    finish(&mut document);
    assert_eq!(document.problem, None);
}

/// Discarding puts the baseline back in the document and in the viewer.
#[test]
fn discarding_puts_the_baseline_back_in_the_viewer() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    fs::write(
        &capture,
        include_bytes!("../../../../web/fixtures/identify-swd.tickwave"),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let mut document = Document::open(
        capture.clone(),
        Arc::clone(&viewer),
        None,
        Vec::new(),
        None,
        placed(true),
    )
    .unwrap();
    assert_eq!(document.state(), "");
    let ids = |viewer: &Viewer| {
        viewer.recording(|r| {
            let page = r.markers(i64::MIN..i64::MAX, None, 100);
            (page.entries.iter())
                .map(|m| m.annotation.id.clone())
                .collect::<Vec<_>>()
        })
    };
    let baseline = ids(&viewer);
    let fields = Fields {
        id: Some("here".into()),
        start: Some(Time::Ticks(377_100_000)),
        ..Fields::default()
    };
    document.apply(&ctx, Op::Insert { index: 0, fields });
    finish(&mut document);
    assert!(ids(&viewer).contains(&"here".to_owned()));
    assert_eq!(document.state(), IN_RECORDING);
    assert!(document.changed() && document.notes_changed());
    document.discard(&ctx);
    assert!(matches!(
        finish(&mut document),
        Some(Landed::Discarded { .. })
    ));
    assert!(!document.changed() && !document.notes_changed());
    assert_eq!(document.notes(), 0);
    assert_eq!(ids(&viewer), baseline);
}

pub(crate) fn finish(document: &mut Document) -> Option<Landed> {
    let landed = settle(document);
    assert!(document.problem.is_none(), "{:?}", document.problem);
    landed
}

/// On a capture shaped, the document holds the notes for the recording Save writes, and says no
/// save state. The form shows a note on one moved channel where it is drawn, and follows the
/// move as it changes; one on every channel stays. Its times go back to the file unmoved.
#[test]
fn a_held_document_shows_its_notes_moved_and_keeps_them_unmoved() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    fs::write(
        &capture,
        include_bytes!("../../../../web/fixtures/identify-swd.tickwave"),
    )
    .unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let id = viewer.recording(|r| r.content_id()).unwrap();
    let hand = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
         [[annotation]]\nid = \"clk\"\nstart = 2000\nend = 3000\nchannels = [\"SWCLK\"]\n\n\
         [[annotation]]\nid = \"all\"\nstart = 2000\nend = 3000\n"
    );
    let sidecar = Arc::new(Sidecar {
        path: sidecar::beside(&capture),
        hand,
        files: Vec::new(),
    });
    let mode = Mode {
        placed: true,
        held: true,
    };
    let mut document =
        Document::open(capture, viewer, Some(sidecar), Vec::new(), None, mode).unwrap();
    assert_eq!(document.state(), "", "no save state");
    assert_eq!(document.notes(), 2);
    let tb = document.header.timebase;
    document.shaped(vec![("SWCLK".into(), 500)]);
    document.pick_id("clk", false);
    let shown = |t: i64| match crate::carry::time_value(t, tb) {
        Time::Text(text) => text,
        Time::Ticks(t) => t.to_string(),
    };
    let times = |doc: &Document| {
        let (start, end) = doc.draft_times().unwrap();
        (start.to_owned(), end.to_owned())
    };
    assert_eq!(times(&document), (shown(2500), shown(3500)), "the form");
    document.shaped(vec![("SWCLK".into(), 800)]);
    assert_eq!(
        times(&document),
        (shown(2800), shown(3800)),
        "the form follows"
    );
    assert!(
        !document.draft.as_ref().unwrap().differs(),
        "no change of its own"
    );
    let fields = document.draft.as_ref().unwrap().fields(tb);
    let tick = |t: Option<Time>| match t {
        Some(Time::Ticks(t)) => Some(t),
        Some(Time::Text(text)) => parse_time(&text).and_then(|s| to_ticks(&s, tb)),
        None => None,
    };
    assert_eq!(
        (tick(fields.start), tick(fields.end)),
        (Some(2000), Some(3000)),
        "unmoved"
    );
    document.pick_id("all", false);
    assert_eq!(
        times(&document),
        ("2000".to_owned(), "3000".to_owned()),
        "every channel's"
    );
    // With only its label changed, its times stay as the file has them, though it moved with
    // the form on it.
    document.pick_id("clk", false);
    document.shaped(vec![("SWCLK".into(), 900)]);
    let apply = |document: &mut Document, change: &dyn Fn(&mut Draft)| {
        change(document.draft.as_mut().unwrap());
        let op = document.submit().unwrap();
        document.apply(&ctx, op);
        finish(document);
        document.hand.clone()
    };
    let text = apply(&mut document, &|d| d.edited.label = Some("Clock".into()));
    assert!(
        text.contains("start = 2000\nend = 3000\nchannels = [\"SWCLK\"]\nlabel = \"Clock\"\n"),
        "{text}"
    );
    // On both channels it has no move, as the form gives it once they're ticked: it stays
    // where it was drawn.
    let text = apply(&mut document, &|d| {
        d.edited.channels = Some(vec!["SWCLK".into(), "SWDIO".into()]);
        d.moved = 0;
    });
    let (start, end) = (shown(2900), shown(3900));
    assert!(
        text.contains(&format!(
            "start = \"{start}\"\nend = \"{end}\"\nchannels = [\"SWCLK\", \"SWDIO\"]\n"
        )),
        "{text}"
    );
}

/// A reference typed into the form of an annotation with times takes them out, and one taken
/// out of an alias's leaves it the times the form showed. An alias on channels of its own is
/// shown moved with those, not with the annotation's it names.
#[test]
fn a_reference_given_or_taken_out_changes_the_times_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let capture = dir.path().join("capture.tickwave");
    let bytes = include_bytes!("../../../../web/fixtures/identify-swd.tickwave");
    fs::write(&capture, bytes).unwrap();
    let ctx = egui::Context::default();
    let viewer = Arc::new(Viewer::open(&ctx, &capture).unwrap());
    let id = viewer.recording(|r| r.content_id()).unwrap();
    let head = format!(
        "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
         include = [\"capture.gen.jsonl\"]\n"
    );
    let own = "\n[[annotation]]\nid = \"own\"\nstart = 2000\nend = 3000\n";
    let alias = "\n[[annotation]]\nid = \"alias\"\nref = \"gen/read\"\nchannels = [\"SWDIO\"]\n";
    let generated = format!(
        "{{\"format\":\"tickwave-annotations/1\",\"source\":\"gen\",\"recording_id\":\"{id}\"}}\n\
         {{\"id\":\"read\",\"start\":5000,\"end\":6000,\"channels\":[\"SWCLK\"]}}\n"
    );
    fs::write(sidecar::beside(&capture), [&head, own, alias].concat()).unwrap();
    fs::write(dir.path().join("capture.gen.jsonl"), generated).unwrap();
    let sidecar = Some(Sidecar::load(sidecar::beside(&capture)).unwrap().0);
    let mut document = Document::open(
        capture,
        viewer,
        sidecar.map(Arc::new),
        Vec::new(),
        None,
        placed(true),
    )
    .unwrap();
    let refer = |document: &mut Document, id: &str, to: Option<&str>| {
        document.pick_id(id, false);
        document.draft.as_mut().unwrap().edited.target = to.map(str::to_owned);
        let op = document.submit().unwrap();
        document.apply(&ctx, op);
        finish(document);
    };
    refer(&mut document, "own", Some("gen/read"));
    let named = "\n[[annotation]]\nid = \"own\"\nref = \"gen/read\"\n";
    assert_eq!(document.hand, [&head, named, alias].concat());
    document.shaped(vec![("SWCLK".into(), 100), ("SWDIO".into(), 500)]);
    document.pick_id("alias", false);
    assert_eq!(document.draft_times(), Some(("5.500 µs", "6.500 µs")));
    document.shaped(Vec::new());
    refer(&mut document, "alias", None);
    let timed = "\n[[annotation]]\nid = \"alias\"\nstart = \"5.000 µs\"\nend = \"6.000 µs\"\n\
                 channels = [\"SWDIO\"]\n";
    assert_eq!(document.hand, [&head, named, timed].concat());
}

fn settle(document: &mut Document) -> Option<Landed> {
    let ctx = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let landed = document.poll(&ctx);
        if document.pending.is_none() {
            return landed;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}
