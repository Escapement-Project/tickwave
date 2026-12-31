//! A capture converted as it opens: every capture fixture shows what the same conversion opened by
//! its path shows, and has the CLI's content (testdata/import/converted.json); each pass is
//! said and Cancel stops it, leaving what was shown and no spool; the refusals; and the list.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::capture::{Capture as Captured, Described};
use escapement_tickwave_import::convert::{Pass, Progress, Settings, Step};
use serde_json::Value;

use super::*;
use crate::navigation::{parse_cursor, parse_window};
use crate::testing::Gate;

/// A conversion's progress nobody watches.
pub(super) struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

/// testdata, where the capture fixtures are.
pub(super) fn data() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata"))
}

#[path = "../../../import/tests/common/saleae_v0.rs"]
mod saleae_v0;
pub(super) use saleae_v0::v0_copy;

/// A capture of converted.json that a first conversion makes: a sigrok or VCD file's with no
/// settings, or a Saleae export's with every channel under its own name and nothing else.
struct First {
    name: String,
    kind: files::Kind,
    /// Under testdata: a Saleae export's folder, or the file.
    source: String,
    v0: bool,
    content_id: String,
    /// The converter's settings as its header names them, and where its rate came from.
    converter: String,
    rate: Option<String>,
    codes: Vec<(String, Option<u8>)>,
}

fn firsts() -> Vec<First> {
    let table: Value = serde_json::from_str(
        &std::fs::read_to_string(data().join("import/converted.json")).unwrap(),
    )
    .unwrap();
    let mut out = Vec::new();
    for case in table["cases"].as_array().unwrap() {
        let settings = case["settings"].as_object().unwrap();
        let own = |c: &Value| c[0] == c[1];
        let first = match case["kind"].as_str().unwrap() {
            "saleae" => {
                settings.len() == 1 && settings["channels"].as_array().unwrap().iter().all(own)
            }
            _ => settings.is_empty(),
        };
        if !first {
            continue;
        }
        let kind = match case["kind"].as_str().unwrap() {
            "saleae" => files::Kind::Saleae,
            "sigrok" => files::Kind::Sigrok,
            "vcd" => files::Kind::Vcd,
            _ => files::Kind::Csv,
        };
        let expect = &case["expect"];
        out.push(First {
            name: case["name"].as_str().unwrap().to_owned(),
            kind,
            source: case["source"].as_str().unwrap().to_owned(),
            v0: case["v0"] == true,
            content_id: expect["contentId"].as_str().unwrap().to_owned(),
            converter: expect["converter"].as_str().unwrap().to_owned(),
            rate: expect["rate"].as_str().map(str::to_owned),
            codes: (expect["codes"].as_array().unwrap().iter())
                .map(|c| {
                    (
                        c[0].as_str().unwrap().to_owned(),
                        c[1].as_u64().map(|b| b as u8),
                    )
                })
                .collect(),
        });
    }
    out
}

/// The app's frames until the open under way has landed, its viewer has answered, nothing is asked
/// and its notes are read; the last frame's labelled nodes.
pub(super) fn settled(app: &mut App, ctx: &Context, what: &str) -> Vec<(String, egui::Rect)> {
    let quiet_for = std::cell::Cell::new(0);
    run_until(app, ctx, SIZE, what, |app| {
        let landed = app.tab.opening.is_none() && app.tab.unzipping.is_none();
        let shows = |c: &Capture| c.viewer_answered() || c.persistence().is_some();
        let idle = (app.tab.capture.as_ref())
            .is_some_and(|c| shows(c) && !c.viewer_busy() && !c.notes_busy() && !c.reading_notes());
        quiet_for.set(if landed && idle {
            quiet_for.get() + 1
        } else {
            0
        });
        landed && (app.tab.capture.is_none() || quiet_for.get() > 3)
    })
}

/// What `path`'s capture converts to by import's own conversion with the first conversion's
/// settings, written beside it in `dir`, the way `tickwave convert` writes it; what the capture
/// offered, its reader, and the recording's header.
fn by_path(first: &First, source: &Path, dir: &Path) -> (PathBuf, Described, Captured, Header) {
    let files: Vec<PathBuf> = match first.kind {
        files::Kind::Saleae => {
            let mut files: Vec<PathBuf> = (std::fs::read_dir(source).unwrap())
                .map(|e| e.unwrap().path())
                .collect();
            files.sort();
            files
        }
        _ => vec![source.to_owned()],
    };
    let mut inputs: Vec<(PathBuf, Arc<dyn escapement_tickwave_import::input::Input>)> = (files
        .iter())
    .map(|f| {
        (
            f.clone(),
            escapement_tickwave_import::input::map(f).unwrap(),
        )
    })
    .collect();
    let name = filename(source);
    let captured = match first.kind {
        files::Kind::Saleae => Captured::Saleae(inputs),
        files::Kind::Sigrok => Captured::Sigrok {
            name,
            input: inputs.pop().unwrap().1,
        },
        files::Kind::Vcd => Captured::Vcd {
            name,
            input: inputs.pop().unwrap().1,
        },
        files::Kind::Csv => Captured::Csv {
            name,
            input: inputs.pop().unwrap().1,
        },
    };
    let described = captured.describe().unwrap();
    let channels: Vec<(String, String)> = (described.channels.iter())
        .map(|c| (c.name.clone(), c.name.clone()))
        .collect();
    let path = dir.join("by-path.tickwave");
    let mut out = std::fs::File::create(&path).unwrap();
    let converted = captured.convert(&channels, None, &Settings::default(), &Quiet, &mut out);
    (path, described, captured, converted.unwrap().header)
}

/// Every capture fixture, dropped on the window, converts as it opens: its recording has the
/// content the CLI's conversion of it has (converted.json), each analog channel's codes as the
/// CLI found them, and the first frame draws what the same conversion opened by its path draws.
#[test]
fn every_capture_converts_as_it_opens_as_the_cli_converts_it() {
    let ctx = desktop_context();
    let firsts = firsts();
    assert!(firsts.len() >= 16, "{} first conversions", firsts.len());
    for first in firsts {
        let dir = tempfile::tempdir().unwrap();
        let fixture = data().join(&first.source);
        let source = match first.v0 {
            true => {
                let copy = dir.path().join(filename(&fixture));
                v0_copy(&fixture, &copy);
                copy
            }
            false => fixture,
        };
        let name = &first.name;
        let mut app = app(None);
        dropping(&mut app, &ctx, std::slice::from_ref(&source));
        let nodes = settled(&mut app, &ctx, name);
        assert_eq!(app.tab.error, None, "{name}");
        let converted = app.tab.capture.as_ref().expect(name);
        assert!(converted.stage.shaping().is_some(), "{name}: the list");
        let stem = match first.kind {
            files::Kind::Saleae => filename(&source),
            _ => filename(&source).rsplit_once('.').unwrap().0.to_owned(),
        };
        assert_eq!(
            converted.source.name(),
            format!("{stem}.tickwave"),
            "{name}"
        );
        // Beside the capture: a Saleae export's folder, or the file.
        let beside = source.parent().unwrap().join(format!("{stem}.tickwave"));
        assert_eq!(converted.path(), beside, "{name}: where it stands");
        let id = converted
            .viewer()
            .recording(|r| r.content_id().map(|id| id.to_string()));
        assert_eq!(
            id.as_deref(),
            Some(first.content_id.as_str()),
            "{name}: the CLI's content"
        );
        // The settings it was written with, and where its rate came from, as the CLI's header
        // gives them.
        let (converter, rate) = converted.viewer().recording(|r| {
            let source = &r.sources()[0];
            let rate = source.rate.map(|r| serde_json::to_value(r).unwrap());
            (source.converter.clone().unwrap_or_default(), rate)
        });
        assert!(
            converter.ends_with(&format!(" ({})", first.converter)),
            "{name}: {converter}"
        );
        assert_eq!(
            rate.as_ref().and_then(Value::as_str),
            first.rate.as_deref(),
            "{name}"
        );
        let stored = capture_words::stored(&first.codes);
        assert!(
            stored.is_empty() || nodes.iter().any(|(l, _)| l.contains(&stored)),
            "{name}: the codes the CLI found, {stored:?}, in {nodes:?}"
        );
        assert!(
            nodes.iter().any(|(l, _)| l.contains(", converted in ")),
            "{name}"
        );

        // Shaped as the converted capture is, so its plot lies where that one's does.
        let (path, described, captured, header) = by_path(&first, &source, dir.path());
        let mut opened = Capture::open(&ctx, path, None).unwrap();
        opened.start_shaping(crate::convert::First {
            kind: first.kind,
            name: name.clone(),
            recording: format!("{stem}.tickwave"),
            described,
            found: (first.codes.clone(), 0, 0.0),
            origin: Arc::new(crate::convert::Origin {
                captured,
                files: Vec::new(),
            }),
            header: Arc::new(header),
            added: Default::default(),
        });
        let mut shown = app_with(opened);
        settled(&mut shown, &ctx, name);
        let (a, b) = (
            converted.viewer().answer(),
            shown.tab.capture.as_ref().unwrap().viewer().answer(),
        );
        let (Some(a), Some(b)) = (a, b) else {
            panic!("{name}: no answer")
        };
        // Which recording of its viewer each answer was read from aside.
        let mut a = (*a).clone();
        a.revision = b.revision;
        assert!(a == *b, "{name}: the first frame's answers differ");
    }
}

/// The app showing `capture`.
fn app_with(capture: Capture) -> App {
    app(Some(capture))
}

/// Each zipped capture converts as its files would: a Saleae export named after the zip, a file
/// after itself.
#[test]
fn a_zipped_capture_converts_as_its_files_would() {
    let ctx = desktop_context();
    let ids: std::collections::HashMap<String, String> = (firsts().into_iter())
        .filter(|f| !f.v0)
        .map(|f| (f.source, f.content_id))
        .collect();
    for (zip, named, like) in [
        (
            "capture.zip",
            "demo-logic.tickwave",
            "import/demo-logic.vcd",
        ),
        ("saleae.zip", "saleae.tickwave", "saleae/identify-swd"),
        ("sigrok.zip", "demo-mixed.tickwave", "import/demo-mixed.sr"),
    ] {
        let mut app = app(None);
        dropping(&mut app, &ctx, &[crate::testing::fixture("zip").join(zip)]);
        settled(&mut app, &ctx, zip);
        assert_eq!(app.tab.error, None, "{zip}");
        let capture = app.tab.capture.as_ref().expect(zip);
        assert_eq!(capture.source.name(), named, "{zip}");
        let id = capture
            .viewer()
            .recording(|r| r.content_id().map(|id| id.to_string()));
        assert_eq!(id.as_ref(), ids.get(like), "{zip}");
    }
}

/// A conversion says each pass beside the recording's name as it starts, a live region, with Cancel
/// where Stop stands for an address, and nothing else moves. Cancel puts it away: the recording shown
/// before stays, nothing is said of it, and once its worker ends no spool file is left. A second
/// conversion then runs as the first did.
#[test]
fn cancel_leaves_what_was_shown_and_no_spool() {
    let ctx = desktop_context();
    let spools = tempfile::tempdir().unwrap();
    let shown = Capture::open(&ctx, crate::testing::fixture("energy.tickwave"), None).unwrap();
    let mut app = app_with(shown);
    app.shared.spools = spools.path().to_owned();
    let before = settled(&mut app, &ctx, "the recording shown");
    let gate = Gate::shut();
    crate::testing::hold_passes(&ctx, Some(Arc::clone(&gate)));
    dropping(&mut app, &ctx, &[data().join("saleae/swd50-cut")]);
    let said = "Checking the export's edges";
    run_until(&mut app, &ctx, SIZE, "the first pass", |_| {
        gate.reached.load(std::sync::atomic::Ordering::Relaxed) > 0
    });
    let during = comes(&mut app, &ctx, said);
    let at = |nodes: &[(String, egui::Rect)], l: &str| {
        (nodes.iter())
            .find(|(s, _)| s == l)
            .unwrap_or_else(|| panic!("{l} in {nodes:?}"))
            .1
    };
    for control in ["energy.tickwave", "Close energy.tickwave"] {
        assert_eq!(
            at(&during, control),
            at(&before, control),
            "{control} stays"
        );
    }
    let output = frame(&mut app, &ctx, vec![], false, None);
    let live = (output
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter())
    .any(|(_, n)| n.value() == Some(said) && n.live() == Some(egui::accesskit::Live::Polite));
    output.drop_without_applying_deltas();
    assert!(live, "the pass is read out");
    assert!(!during.iter().any(|(l, _)| l == "Stop"), "{during:?}");
    press(&mut app, &ctx, "Cancel");
    assert!(app.tab.opening.is_none(), "put away");
    let after = quiet(&mut app, &ctx);
    assert!(
        !after.iter().any(|(l, _)| l == said || l == "Cancel"),
        "{after:?}"
    );
    let shown = app.tab.capture.as_ref().map(|c| c.source.name());
    assert_eq!(shown.as_deref(), Some("energy.tickwave"), "still shown");
    gate.open();
    let left = || {
        (std::fs::read_dir(spools.path()).unwrap())
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(spool::PREFIX)
            })
            .count()
    };
    let t = std::time::Instant::now();
    while left() > 0 {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "the spool stays"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let started = gate.arrived.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(started, 1, "it stopped in the pass Cancel found it in");
    crate::testing::hold_passes(&ctx, None);
    dropping(&mut app, &ctx, &[data().join("saleae/swd50-cut")]);
    settled(&mut app, &ctx, "the second conversion");
    assert_eq!(app.tab.error, None);
    let capture = app.tab.capture.as_ref().unwrap();
    assert_eq!(capture.source.name(), "swd50-cut.tickwave");
    assert_eq!(
        left(),
        1,
        "the converted recording's spool, while it is shown"
    );
}

/// What can't convert says why in the Open page's words: two captures at once, a capture its
/// reader refuses, one with nothing to take.
#[test]
fn what_cant_convert_says_why() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let broken = dir.path().join("broken.sr");
    std::fs::write(&broken, "not a sigrok session").unwrap();
    let table = dir.path().join("scope.csv");
    std::fs::write(&table, "Time [s],A\n0,1.5\nend,2.5\n").unwrap();
    let uneven = dir.path().join("uneven.csv");
    std::fs::write(&uneven, "Time [s],A\n0,1.5\n1,2.5\n5,1.5\n9,2.5\n").unwrap();
    let empty = dir.path().join("empty.vcd");
    std::fs::write(
        &empty,
        "$timescale 1ns $end\n$scope module top $end\n$upscope $end\n$enddefinitions $end\n#0\n",
    )
    .unwrap();
    for (drop, starts) in [
        (
            vec![
                data().join("import/demo-logic.vcd"),
                data().join("import/demo-mixed.sr"),
            ],
            files::ONE_CAPTURE.english().to_owned(),
        ),
        (vec![broken], "broken.sr couldn't be read: ".to_owned()),
        (vec![empty], "empty.vcd ".to_owned()),
        (
            vec![table],
            "scope.csv couldn't be read: row 3, column 1: \"end\" is no time".to_owned(),
        ),
        (
            vec![uneven],
            "uneven.csv has no channels tickwave can take. Left out: A: its samples do not lie \
             evenly in time"
                .to_owned(),
        ),
    ] {
        let mut app = app(None);
        dropping(&mut app, &ctx, &drop);
        settled(&mut app, &ctx, &starts);
        let error = app.tab.error.clone().unwrap_or_default();
        assert!(error.starts_with(&starts), "{drop:?}: {error}");
        assert!(app.tab.capture.is_none());
    }
}

/// The lines under the rows say what the capture is and offers, an analog channel with no unit
/// and what the reader left out among it, each a live region, and a channel has its fields at its
/// row. The tick over them takes none, and then every one again. A version 0 export is asked its
/// sample rate, in the sheet beside its name, a version 1 export isn't.
#[test]
fn the_list_describes_the_capture() {
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[data().join("import/demo-disabled.sr")]);
    settled(&mut app, &ctx, "demo-disabled.sr");
    let output = frame(&mut app, &ctx, vec![], false, None);
    let nodes = crate::testing::nodes_of(&output);
    let live: Vec<String> = (output
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter())
    .filter(|(_, n)| n.live() == Some(egui::accesskit::Live::Polite))
    .filter_map(|(_, n)| n.label().or(n.value()).map(str::to_owned))
    .collect();
    output.drop_without_applying_deltas();
    let facts = "a sigrok session, with 4 channels tickwave can take. A1 has no unit in the \
                 capture: type one under Unit to give its values one.";
    // What the reader leaves out of the session, as described.json has it.
    let table: Value = serde_json::from_str(
        &std::fs::read_to_string(data().join("import/described.json")).unwrap(),
    )
    .unwrap();
    let case = (table["cases"].as_array().unwrap().iter())
        .find(|c| c["source"] == "import/demo-disabled.sr")
        .unwrap();
    let skipped: Vec<String> = (case["expect"]["skipped"].as_array().unwrap().iter())
        .map(|s| format!("{}: {}", s[0].as_str().unwrap(), s[1].as_str().unwrap()))
        .collect();
    assert!(skipped.len() > 1);
    let left = format!("Left out: {}.", skipped.join("; "));
    let took = live.iter().find(|l| l.contains(", converted in ")).cloned();
    assert!(
        took.is_some(),
        "the conversion's facts are read out: {live:?}"
    );
    for said in [facts, left.as_str()] {
        assert!(live.iter().any(|l| l == said), "{said} in {live:?}");
    }
    let said = |l: &str| nodes.iter().any(|n| n.label == l || n.value == l);
    for l in [
        "demo-disabled.sr",
        "Take A1",
        "Name for A1",
        "Unit for A1",
        "Take D10",
    ] {
        assert!(said(l), "{l}");
    }
    assert!(!said("Unit for D10"), "a digital channel has no unit");
    assert!(!said("Take probe1"), "nor a channel left out a row");
    assert!(!said("Sample rate"), "the session states its rate");
    // Each channel's Take, ticked or not.
    let taken = |app: &mut App| {
        let output = frame(app, &ctx, vec![], false, None);
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let ticked: Vec<bool> = (update.nodes.iter())
            .filter(|(_, n)| n.role() == egui::accesskit::Role::CheckBox)
            .filter(|(_, n)| n.label().is_some_and(|l| l.starts_with("Take ")))
            .map(|(_, n)| n.toggled() == Some(egui::accesskit::Toggled::True))
            .collect();
        output.drop_without_applying_deltas();
        ticked
    };
    assert_eq!(taken(&mut app), [true; 4]);
    press(&mut app, &ctx, "4 of 4 kept");
    assert_eq!(taken(&mut app), [false; 4]);
    press(&mut app, &ctx, "0 of 4 kept");
    assert_eq!(taken(&mut app), [true; 4]);
    press(&mut app, &ctx, "Take A1");
    press(&mut app, &ctx, "3 of 4 kept");
    assert_eq!(taken(&mut app), [true; 4], "some of them, then all");
    let dir = tempfile::tempdir().unwrap();
    let v0 = dir.path().join("identify-swd");
    v0_copy(&data().join("saleae/identify-swd"), &v0);
    for (export, rate) in [(v0, true), (data().join("saleae/identify-swd"), false)] {
        let mut shown = super::app(None);
        dropping(&mut shown, &ctx, std::slice::from_ref(&export));
        let nodes = settled(&mut shown, &ctx, "the export");
        let asked = nodes.iter().any(|(l, _)| l == "Give it…");
        assert_eq!(asked, rate, "{export:?}: {nodes:?}");
        press_name(&mut shown, &ctx);
        let nodes = settled(&mut shown, &ctx, "its sheet");
        let field = nodes.iter().any(|(l, _)| l == "Sample rate");
        assert_eq!(field, rate, "{export:?}: {nodes:?}");
        if !rate {
            continue;
        }
        press_name(&mut shown, &ctx);
        press(&mut shown, &ctx, "Give it…");
        settled(&mut shown, &ctx, "its sheet, for the rate");
        let nodes = super::shaping::nodes(&mut shown, &ctx);
        let focused = nodes.iter().find(|n| n.focused).map(|n| &*n.label);
        assert_eq!(focused, Some("Sample rate"));
    }
}

/// The channels' own names get as much room as the longest of them, so every row's field for a name
/// stands in one column.
#[test]
fn every_rows_name_field_stands_in_one_column() {
    let ctx = desktop_context();
    let mut app = app(None);
    dropping(&mut app, &ctx, &[data().join("saleae/swd50-cut")]);
    let nodes = settled(&mut app, &ctx, "swd50-cut");
    let names: Vec<(&String, f32)> = (nodes.iter())
        .filter(|(l, _)| l.starts_with("Name for "))
        .map(|(l, r)| (l, r.left()))
        .collect();
    assert!(names.len() > 1, "{nodes:?}");
    assert!(names.iter().all(|n| n.1 == names[0].1), "{names:?}");
}

/// A converted capture reads no sidecar from disk: its recording isn't on disk yet, and a sidecar
/// beside where it would be belongs to another recording. The CLI's conversion, written there,
/// reads that sidecar.
#[test]
fn a_converted_capture_reads_no_sidecar_beside_it() {
    let ctx = desktop_context();
    let first = (firsts().into_iter())
        .find(|f| f.source == "import/demo-logic.vcd")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let vcd = dir.path().join("demo-logic.vcd");
    std::fs::copy(data().join("import/demo-logic.vcd"), &vcd).unwrap();
    let sidecar = dir.path().join("demo-logic.annotations.toml");
    let id = &first.content_id;
    std::fs::write(
        &sidecar,
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n[[annotation]]\n\
             id = \"beside\"\nstart = 0\n"
        ),
    )
    .unwrap();
    let mut app = app(None);
    dropping(&mut app, &ctx, std::slice::from_ref(&vcd));
    settled(&mut app, &ctx, "demo-logic.vcd");
    let capture = app.tab.capture.as_ref().expect("converted");
    assert_eq!(capture.path(), dir.path().join("demo-logic.tickwave"));
    assert_eq!(capture.sidecar_path(), None);
    assert_eq!(capture.annotation_failure(), None);

    let recording = dir.path().join("demo-logic.tickwave");
    std::fs::rename(by_path(&first, &vcd, dir.path()).0, &recording).unwrap();
    let shown = Capture::open(&ctx, recording, None).unwrap();
    assert_eq!(shown.annotation_failure(), None);
    assert_eq!(
        shown.sidecar_path(),
        Some(sidecar.as_path()),
        "the sidecar is one"
    );
}

/// The command line converts a capture, a Saleae export's folder named after it, as a drop
/// does, and opens it at the place given.
#[test]
fn the_command_line_converts_a_capture() {
    let ctx = desktop_context();
    for (given, named) in [
        (data().join("saleae/identify-swd"), "identify-swd.tickwave"),
        (data().join("import/marker.vcd"), "marker.tickwave"),
    ] {
        let mut app = app(None);
        app.tab.open_given(
            &mut app.shared,
            &ctx,
            given.clone(),
            None,
            OpenAt::default(),
        );
        settled(&mut app, &ctx, named);
        assert_eq!(app.tab.error, None, "{given:?}");
        let shown = app.tab.capture.as_ref().map(|c| c.source.name());
        assert_eq!(shown.as_deref(), Some(named));
    }
    let zip = |name: &str| crate::testing::fixture("zip").join(name);
    for (given, from, tick) in [
        (data().join("import/marker.vcd"), 2, 1),
        (zip("stored.zip"), 377, 1_000_000),
        (zip("set.zip"), 377, 1_000_000),
    ] {
        let mut app = app(None);
        let ms = |at: i64| format!("{at}ms");
        let at = OpenAt {
            id: Some("nowhere".into()),
            window: parse_window(&format!("{}..{}", ms(from), ms(from + 9))).ok(),
            cursors: vec![parse_cursor(&ms(from + 3)).unwrap()],
            ..OpenAt::default()
        };
        app.tab
            .open_given(&mut app.shared, &ctx, given.clone(), None, at);
        run_until(&mut app, &ctx, SIZE, "it to open", |app| {
            app.tab.capture.is_some() || app.tab.error.is_some() || app.tab.set.is_some()
        });
        if app.tab.set.is_some() {
            press_listed(&mut app, &ctx, SWD_WITH);
            run_until(&mut app, &ctx, SIZE, "the one chosen", |app| {
                app.tab.capture.is_some()
            });
        }
        assert_eq!(app.tab.error, None, "{given:?}");
        let shown = app.tab.capture.as_ref().unwrap();
        let window = from * tick..(from + 9) * tick;
        assert_eq!(shown.window(), Some(window), "{given:?}");
        assert_eq!(shown.cursor_ticks(), [Some((from + 3) * tick), None]);
        comes(&mut app, &ctx, "No annotation named \"nowhere\".");
    }
    // A recording whose name doesn't end in .tickwave still opens as one.
    let dir = tempfile::tempdir().unwrap();
    let renamed = dir.path().join("energy.rec");
    std::fs::copy(crate::testing::fixture("energy.tickwave"), &renamed).unwrap();
    let mut app = super::app(None);
    app.tab
        .open_given(&mut app.shared, &ctx, renamed, None, OpenAt::default());
    settled(&mut app, &ctx, "energy.rec");
    assert_eq!(app.tab.error, None);
    let shown = app.tab.capture.as_ref().map(|c| c.source.name());
    assert_eq!(shown.as_deref(), Some("energy.rec"));
}

/// Logic 2's own capture, and DSView's by its name, are refused with how to export one, opened by
/// their path or from Open…; and
/// a capture's list says that it left out the sidecar opened with it.
#[test]
fn what_a_capture_cant_take_is_said() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let sal = dir.path().join("session.sal");
    std::fs::write(&sal, "PK").unwrap();
    let mut app = app(None);
    app.tab
        .open_given(&mut app.shared, &ctx, sal.clone(), None, OpenAt::default());
    assert_eq!(
        app.tab.error.as_deref(),
        Some(crate::files::LOGIC2_OWN.english())
    );
    app.tab.error = None;
    let files = |paths| Files::of(crate::source::items(paths), None);
    app.tab.take(&mut app.shared, &ctx, files(vec![sal]));
    assert_eq!(
        app.tab.error.as_deref(),
        Some(crate::files::LOGIC2_OWN.english())
    );
    let dsl = dir.path().join("bench.dsl");
    std::fs::write(&dsl, "PK").unwrap();
    app.tab.error = None;
    app.tab
        .open_given(&mut app.shared, &ctx, dsl, None, OpenAt::default());
    let error = app.tab.error.take().unwrap_or_default();
    assert!(error.contains("In DSView, open bench.dsl"), "{error}");
    let notes = dir.path().join("marker.annotations.toml");
    std::fs::write(&notes, "").unwrap();
    let paths = vec![data().join("import/marker.vcd"), notes];
    app.tab.take(&mut app.shared, &ctx, files(paths));
    settled(&mut app, &ctx, "marker.vcd with a sidecar");
    let output = frame(&mut app, &ctx, vec![], false, None);
    let nodes = crate::testing::nodes_of(&output);
    output.drop_without_applying_deltas();
    let left =
        "Left out: marker.annotations.toml: a sidecar opens only with the recording it names.";
    let labels: Vec<&str> = nodes.iter().map(|n| n.label.as_str()).collect();
    assert!(
        nodes.iter().any(|n| n.label == left || n.value == left),
        "{labels:?}"
    );
}

/// A zip of `files`, each stored as it is, under its name.
fn stored_zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let crc = |bytes: &[u8]| {
        let mut crc = !0u32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
            }
        }
        !crc
    };
    let (mut zip, mut central) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let (at, size) = (zip.len() as u32, bytes.len() as u32);
        // Version, no flags, stored, no time or date, the CRC, both sizes, the name's length, no
        // extra field.
        let common = |out: &mut Vec<u8>| {
            out.extend(20u16.to_le_bytes());
            out.extend([0; 8]);
            out.extend(crc(bytes).to_le_bytes());
            out.extend(size.to_le_bytes());
            out.extend(size.to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0; 2]);
        };
        zip.extend(b"PK\x03\x04");
        common(&mut zip);
        zip.extend(name.as_bytes());
        zip.extend(bytes);
        central.extend(b"PK\x01\x02");
        central.extend(20u16.to_le_bytes());
        common(&mut central);
        // No comment, disk 0, no attributes, then where its header is.
        central.extend([0; 10]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let (start, count) = (zip.len() as u32, files.len() as u16);
    zip.extend(&central);
    zip.extend(b"PK\x05\x06");
    zip.extend([0; 4]);
    zip.extend(count.to_le_bytes());
    zip.extend(count.to_le_bytes());
    zip.extend((central.len() as u32).to_le_bytes());
    zip.extend(start.to_le_bytes());
    zip.extend([0; 2]);
    zip
}

/// A capture a zip stores rather than deflates is read in place from the zip, its files at their
/// places in it, and converts as its files would.
#[test]
fn a_stored_capture_converts_from_its_place_in_the_zip() {
    let ctx = desktop_context();
    let ids: std::collections::HashMap<String, String> = (firsts().into_iter())
        .filter(|f| !f.v0)
        .map(|f| (f.source, f.content_id))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let export = data().join("saleae/identify-swd");
    let mut bins: Vec<(String, Vec<u8>)> = (std::fs::read_dir(&export).unwrap())
        .map(|e| e.unwrap().path())
        .map(|p| {
            (
                format!("identify-swd/{}", filename(&p)),
                std::fs::read(p).unwrap(),
            )
        })
        .collect();
    bins.sort();
    // A file before the capture's, so no file of it starts where the zip does.
    bins.insert(0, ("README.txt".into(), b"stored".to_vec()));
    let vcd = std::fs::read(data().join("import/demo-logic.vcd")).unwrap();
    for (zip, files, named, like) in [
        ("export.zip", bins, "export.tickwave", "saleae/identify-swd"),
        (
            "logic.zip",
            vec![("demo-logic.vcd".to_owned(), vcd)],
            "demo-logic.tickwave",
            "import/demo-logic.vcd",
        ),
    ] {
        let path = dir.path().join(zip);
        std::fs::write(&path, stored_zip(&files)).unwrap();
        let mut app = app(None);
        dropping(&mut app, &ctx, &[path]);
        settled(&mut app, &ctx, zip);
        assert_eq!(app.tab.error, None, "{zip}");
        let capture = app.tab.capture.as_ref().expect(zip);
        assert_eq!(capture.source.name(), named, "{zip}");
        assert_eq!(
            capture.path(),
            dir.path().join(named),
            "{zip}: beside the zip"
        );
        let id = capture
            .viewer()
            .recording(|r| r.content_id().map(|id| id.to_string()));
        assert_eq!(id.as_ref(), ids.get(like), "{zip}");
    }
}

/// Every capture testdata/import/described.json describes, dropped on the window, lists what
/// import describes: a row a channel it offers, in its order, what it left out and why and what
/// its notes say, in the page's words, and it is asked for a sample rate only where the capture
/// records none.
#[test]
fn every_capture_lists_what_import_describes() {
    let ctx = desktop_context();
    let table: Value = serde_json::from_str(
        &std::fs::read_to_string(data().join("import/described.json")).unwrap(),
    )
    .unwrap();
    let cases = table["cases"].as_array().unwrap();
    assert!(cases.len() >= 17, "{} cases", cases.len());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let fixture = data().join(case["source"].as_str().unwrap());
        let mut source = fixture.clone();
        if case["v0"] == true || case["add"].is_array() {
            source = dir.path().join(filename(&fixture));
            match case["v0"] == true {
                true => v0_copy(&fixture, &source),
                false => {
                    std::fs::create_dir(&source).unwrap();
                    for entry in std::fs::read_dir(&fixture).unwrap() {
                        let entry = entry.unwrap();
                        std::fs::copy(entry.path(), source.join(entry.file_name())).unwrap();
                    }
                }
            }
        }
        for add in case["add"].as_array().into_iter().flatten() {
            let to = source.join(add[0].as_str().unwrap());
            match (add[1]["copy"].as_str(), add[1]["text"].as_str()) {
                (Some(copy), _) => std::fs::copy(source.join(copy), to).map(|_| ()),
                (_, Some(text)) => std::fs::write(to, text),
                _ => panic!("{name}: {add}"),
            }
            .unwrap();
        }
        let mut app = app(None);
        dropping(&mut app, &ctx, std::slice::from_ref(&source));
        let nodes = settled(&mut app, &ctx, name);
        assert_eq!(app.tab.error, None, "{name}");
        let expect = &case["expect"];
        let mut rows: Vec<(f32, &str)> = (nodes.iter())
            .filter_map(|(l, r)| l.strip_prefix("Take ").map(|n| (r.top(), n)))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let rows: Vec<&str> = rows.into_iter().map(|(_, n)| n).collect();
        let offered: Vec<&str> = (expect["channels"].as_array().unwrap().iter())
            .map(|c| c[0].as_str().unwrap())
            .collect();
        assert_eq!(rows, offered, "{name}: the rows");
        let text = |v: &Value| v.as_str().unwrap().to_owned();
        let skipped: Vec<(String, String)> = (expect["skipped"].as_array().unwrap().iter())
            .map(|s| (text(&s[0]), text(&s[1])))
            .collect();
        let notes: Vec<String> =
            (expect["notes"].as_array().into_iter().flatten().map(text)).collect();
        let starts = ["Left out: ", "The files start", "Channel "];
        let beside = (nodes.iter().map(|(l, _)| l.as_str()))
            .find(|l| starts.iter().any(|s| l.starts_with(s)));
        assert_eq!(
            beside.unwrap_or_default(),
            crate::capture_words::beside_facts(&skipped, &notes),
            "{name}"
        );
        let asked = nodes.iter().any(|(l, _)| l == "Give it…");
        assert_eq!(asked, expect["rateMissing"] == true, "{name}: the rate");
    }
}

/// `--window` as `tickwave open --native` hands it over, one that starts before 0 too; and refused
/// where one end alone has a unit.
#[test]
fn the_window_flag_takes_a_span_from_before_0() {
    let window = |value: &str| {
        let args = ["tickwave-viewer", value, "--", "capture.tickwave"];
        crate::Args::try_parse_from(args).map(|mut args| args.target().window.unwrap())
    };
    let rate = escapement_tickwave_format::model::Ratio::integer(1_000_000_000).unwrap();
    let ticks = |value| crate::navigation::window_ticks(window(value).unwrap(), rate);
    assert_eq!(ticks("--window=-5us..5us"), Ok(-5_000..5_000));
    assert_eq!(ticks("--window=0..5us"), Ok(0..5_000));
    for refused in ["--window=1..2ms", "--window=1ms...5ms"] {
        assert!(window(refused).is_err(), "{refused}");
    }
}

/// `--persistence` names a table beside `--at`, and only with a capture; an open asked for one
/// shows it, and one the sidecar lacks opens at the rows, which is said.
#[test]
fn the_persistence_flag_opens_showing_its_table_or_says_it_is_missing() {
    use clap::Parser as _;
    let args = [
        "tickwave-viewer",
        "overlaid.tickwave",
        "--persistence",
        "rails",
    ];
    let mut args = crate::Args::try_parse_from(args).unwrap();
    assert_eq!(args.target().persistence.as_deref(), Some("rails"));
    assert!(crate::Args::try_parse_from(["tickwave-viewer", "--persistence", "rails"]).is_err());
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let recording = crate::testing::fixture("overlaid.tickwave");
    let bytes = std::fs::read(&recording).unwrap();
    let id = escapement_tickwave_egui::view::format::decode::Footer::parse_file(&bytes)
        .unwrap()
        .header
        .content_id;
    let sidecar = dir.path().join("tabled.annotations.toml");
    let text = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"rails\"\nlabel = \"Rails\"\nanchor = \"EN:edge\"\n\
         around = \"-2ms..4ms\"\nscale = \"shared\"\n\
         traces = [{{ channel = \"V5\" }}, {{ channel = \"V3\" }}]\n"
    );
    std::fs::write(&sidecar, text).unwrap();
    for (asked, shows, says) in [
        ("rails", Some("rails"), None),
        (
            "nothing",
            None,
            Some("Persistence: the sidecar has no [[persistence]] table \"nothing\""),
        ),
    ] {
        let mut app = app(None);
        let at = OpenAt {
            persistence: Some(asked.into()),
            ..OpenAt::default()
        };
        app.tab.open_given(
            &mut app.shared,
            &ctx,
            recording.clone(),
            Some(sidecar.clone()),
            at,
        );
        // A table shown asks the rows nothing: the open has landed once the capture is in.
        run_until(&mut app, &ctx, SIZE, asked, |app| {
            app.tab.opening.is_none() && app.tab.capture.is_some()
        });
        let capture = app.tab.capture.as_ref().unwrap();
        assert_eq!(capture.persistence(), shows, "{asked}");
        assert_eq!(capture.failure().as_deref(), says, "{asked}");
    }
}

/// A sidecar dropped over a capture showing a table reads over it: the table stays where the new
/// sidecar declares it, and where it doesn't the rows show and why is said.
#[test]
fn a_sidecar_dropped_over_a_table_keeps_it_where_it_still_has_it() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let recording = crate::testing::fixture("overlaid.tickwave");
    let bytes = std::fs::read(&recording).unwrap();
    let id = escapement_tickwave_egui::view::format::decode::Footer::parse_file(&bytes)
        .unwrap()
        .header
        .content_id;
    let head = format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n");
    let rails = "[[persistence]]\nid = \"rails\"\nanchor = \"EN:edge\"\naround = \"-2ms..4ms\"\n\
                 scale = \"shared\"\ntraces = [{ channel = \"V5\" }, { channel = \"V3\" }]\n";
    let sidecar = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("{head}{body}")).unwrap();
        path
    };
    let first = sidecar("first.annotations.toml", rails);
    for (dropped, shows, says) in [
        (sidecar("kept.annotations.toml", rails), Some("rails"), None),
        (
            sidecar("bare.annotations.toml", ""),
            None,
            Some("Persistence: the sidecar has no [[persistence]] table \"rails\""),
        ),
    ] {
        let mut shown = Capture::open(&ctx, recording.clone(), Some(first.clone())).unwrap();
        shown.open_at(OpenAt {
            persistence: Some("rails".into()),
            ..OpenAt::default()
        });
        let mut app = app(Some(shown));
        dropping(&mut app, &ctx, &[dropped]);
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.tab.opening.is_none()
        });
        let capture = app.tab.capture.as_ref().unwrap();
        assert_eq!(capture.persistence(), shows);
        assert_eq!(capture.failure().as_deref(), says);
    }
}

/// The foot's entry says what the view of the sidecar dropped is of, and its own word again once
/// another without one takes that one's place. The name stays where it was.
#[test]
fn the_foot_follows_the_sidecars_views() {
    let ctx = desktop_context();
    let dir = tempfile::tempdir().unwrap();
    let recording = crate::testing::fixture("overlaid.tickwave");
    let bytes = std::fs::read(&recording).unwrap();
    let id = escapement_tickwave_egui::view::format::decode::Footer::parse_file(&bytes)
        .unwrap()
        .header
        .content_id;
    let head = format!("format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n");
    let tables = "[[persistence]]\nid = \"rails\"\nanchor = \"EN:edge\"\naround = \"-2ms..4ms\"\n\
                  scale = \"shared\"\ntraces = [{ channel = \"V5\" }, { channel = \"V3\" }]\n";
    let sidecar = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("{head}{body}")).unwrap();
        path
    };
    let (bare, tabled) = (
        sidecar("bare.annotations.toml", ""),
        sidecar("tabled.annotations.toml", tables),
    );
    let last = |nodes: &[(String, egui::Rect)]| {
        (nodes.iter().find(|(l, _)| l == "overlaid"))
            .map(|(_, r)| *r)
            .expect("the name")
    };
    let says = |nodes: &[(String, egui::Rect)], word: &str| nodes.iter().any(|(l, _)| l == word);
    let shown = Capture::open(&ctx, recording.clone(), Some(bare.clone())).unwrap();
    let mut app = app(Some(shown));
    (0..2).for_each(|_| drop(quiet(&mut app, &ctx)));
    let nodes = quiet(&mut app, &ctx);
    let at = last(&nodes);
    assert!(says(&nodes, "persistence") && !says(&nodes, "EN changes"));
    for (dropped, word, not) in [
        (tabled, "EN changes", "persistence"),
        (bare, "persistence", "EN changes"),
    ] {
        dropping(&mut app, &ctx, &[dropped]);
        run_until(&mut app, &ctx, SIZE, "the open", |app| {
            app.tab.opening.is_none()
        });
        (0..2).for_each(|_| drop(quiet(&mut app, &ctx)));
        let nodes = quiet(&mut app, &ctx);
        assert!(says(&nodes, word) && !says(&nodes, not), "{word}");
        assert_eq!(last(&nodes), at);
    }
}
