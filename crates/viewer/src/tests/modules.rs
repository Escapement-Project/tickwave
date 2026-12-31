//! The modules of decoders that come with a recording, on the command line or from another program.

use escapement_tickwave_egui::Progress;
use escapement_tickwave_viewing::open::Request;

use super::adding::showing;
use super::carrying::capture;
use super::handed::{Took, listening, request, took};
use super::*;
use crate::testing::modules::module;

/// A sidecar's table that a module's decoder reads.
const TABLE: &str = "[[decode]]\nid = \"bus\"\n\
                    decoder = \"example/one-wire\"\nversion = 1\ninputs = { line = \"SWDIO\" }\n";
const MISSING: &str = "no module loaded here has it";

/// `x.tickwave` with that in the sidecar beside it, another without, and the module, `one_wire.wasm`.
fn theirs() -> tempfile::TempDir {
    with_table(TABLE, "one-wire", "one_wire.wasm")
}

fn with_table(table: &str, decoders: &str, wasm: &str) -> tempfile::TempDir {
    let swd = "identify-swd.tickwave";
    let dir = copies(&[(swd, "x.tickwave"), (swd, "plain.tickwave")]);
    let recording = Capture::open(&Context::default(), dir.path().join("x.tickwave"), None);
    let id = recording.unwrap().id();
    let hand = format!("format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n\n{table}");
    std::fs::write(dir.path().join("x.annotations.toml"), hand).unwrap();
    std::fs::write(dir.path().join(wasm), module(decoders, wasm)).unwrap();
    dir
}

fn decodes(app: &App) -> bool {
    let decoding = app.tab.capture.as_ref().and_then(Capture::decoding);
    decoding.is_some_and(|(decode, ..)| match decode.progress() {
        Progress::Running(lanes) => lanes.len() == 1,
        _ => false,
    })
}

/// The recording a window starts with is shown once its modules have loaded: no frame says that the
/// decoder its sidecar names is missing. `+ Row` has the module's too, whose form says its file.
#[test]
fn a_recording_opens_with_the_decoders_it_was_given() {
    let dir = theirs();
    let ctx = desktop_context();
    let mut app = app(None);
    let (file, module) = (
        dir.path().join("x.tickwave"),
        dir.path().join("one_wire.wasm"),
    );
    (app.tab).open_given(&mut app.shared, &ctx, file, None, OpenAt::default());
    app.load_given(&ctx, vec![module]);
    run_until(&mut app, &ctx, SIZE, "decoding", |app| {
        let said = app.tab.capture.as_ref().and_then(Capture::failure);
        assert_eq!(said, None);
        decodes(app)
    });
    press(&mut app, &ctx, "+ Row");
    comes(&mut app, &ctx, "A decoder from a module…");
    // The list's, which the first, the row's name, stands above.
    let nodes = quiet(&mut app, &ctx);
    let named = nodes.iter().rfind(|(label, _)| label == "example/one-wire");
    click(&mut app, &ctx, named.unwrap().1.center());
    comes(&mut app, &ctx, "from one_wire.wasm");
}

/// A window that is open takes the modules with what it's handed, for a recording that it has open
/// and for one that it opens beside that.
#[test]
fn a_window_takes_the_modules_with_what_it_is_handed() {
    let dir = theirs();
    let file = |name: &str| dir.path().join(name);
    let with = |name: &str| Request {
        modules: vec![file("one_wire.wasm").to_str().unwrap().into()],
        ..request(file(name))
    };
    let ctx = desktop_context();
    let mut app = showing(&ctx, &file("x.tickwave"));
    let missing = capture(&mut app).failure().unwrap();
    assert!(missing.contains(MISSING), "{missing}");
    let (_dir, places) = listening(&ctx, &mut app);
    assert_eq!(
        took(&mut app, &ctx, &places, with("x.tickwave")),
        Took::There
    );
    run_until(&mut app, &ctx, SIZE, "decoding", decodes);
    assert_eq!(capture(&mut app).failure(), None);

    let mut app = showing(&ctx, &file("plain.tickwave"));
    let (_dir, places) = listening(&ctx, &mut app);
    assert_eq!(
        took(&mut app, &ctx, &places, with("x.tickwave")),
        Took::Beside
    );
    run_until(&mut app, &ctx, SIZE, "decoding", decodes);
    assert_eq!(app.tab.error, None);

    // From the folder of the program that hands it over, which this window can't know.
    let elsewhere = Request {
        modules: vec!["one_wire.wasm".into()],
        ..request(file("x.tickwave"))
    };
    assert_eq!(took(&mut app, &ctx, &places, elsewhere), Took::Not);
}

/// An item that a module's decoder finds can be what a recording is opened at: with a window that
/// starts for it, with one that opens it beside another, and with one that has it open.
#[test]
fn a_recording_opens_at_an_item_of_a_decoder_it_was_given() {
    const SWD: &str = "[[decode]]\nid = \"bus\"\ndecoder = \"ref/swd\"\nversion = 1\n\
                       inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    const ITEM: &str = "bus/transfer/377095057";
    let dir = with_table(SWD, "reference", "reference.wasm");
    let file = |name: &str| dir.path().join(name);
    let ctx = desktop_context();
    let goes = |app: &mut App, how: &str| {
        run_until(app, &ctx, SIZE, how, |app| {
            let decoding = app.tab.capture.as_ref().and_then(Capture::decoding);
            let shown = decoding.and_then(|(decode, state, _)| decode.selected(state));
            shown.is_some_and(|item| item.citation == ITEM)
        });
    };

    let mut starts = app(None);
    let at = OpenAt {
        id: Some(ITEM.into()),
        ..OpenAt::default()
    };
    (starts.tab).open_given(&mut starts.shared, &ctx, file("x.tickwave"), None, at);
    starts.load_given(&ctx, vec![file("reference.wasm")]);
    goes(&mut starts, "a window of its own");

    for (open, how) in [
        ("plain.tickwave", Took::Beside),
        ("x.tickwave", Took::There),
    ] {
        let mut app = showing(&ctx, &file(open));
        let (_dir, places) = listening(&ctx, &mut app);
        let request = Request {
            modules: vec![file("reference.wasm").to_str().unwrap().into()],
            at: Some(ITEM.into()),
            ..request(file("x.tickwave"))
        };
        assert_eq!(took(&mut app, &ctx, &places, request), how);
        goes(&mut app, &format!("{how:?}"));
    }
}

/// With one that can't be loaded the recording opens all the same, and the window says why.
#[test]
fn a_file_that_is_no_module_is_said_over_the_recording() {
    let dir = theirs();
    let ctx = desktop_context();
    let mut app = app(None);
    let (file, text) = (dir.path().join("x.tickwave"), dir.path().join("text.wasm"));
    std::fs::write(&text, "text").unwrap();
    (app.tab).open_given(&mut app.shared, &ctx, file, None, OpenAt::default());
    app.load_given(&ctx, vec![text]);
    run_until(&mut app, &ctx, SIZE, "the recording", |app| {
        app.tab.capture.is_some()
    });
    let said = app.tab.error.as_deref().unwrap();
    assert!(
        said.starts_with("Couldn't load text.wasm: it is no module"),
        "{said}"
    );
}
