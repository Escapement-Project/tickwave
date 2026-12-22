//! testdata/view/decode-moved.json: SWD decoded over a capture read with its channels moved and
//! trimmed (`Recording::shaped`), as a shaped capture's preview decodes it, against the recording
//! Save writes with the same moves and trims, converted or merged in this process as Save converts
//! or merges it.

#![cfg(feature = "recipe")]

#[path = "common/decoded.rs"]
mod decoded;

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use decoded::{Quiet, decode, open};
use escapement_tickwave_decode::recipe;
use escapement_tickwave_import::capture::Capture;
use escapement_tickwave_import::convert::{Keep, Settings};
use escapement_tickwave_import::merge::{self, Input, InputSettings};
use escapement_tickwave_import::saleae;
use escapement_tickwave_view::shape::ChannelShape;
use serde_json::Value;

const SWD: &str = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
                   inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(repo().join("web/fixtures").join(name)).unwrap()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

/// `offsets` as Save's settings give them: each a channel's name and a time.
fn offsets(v: &Value) -> Vec<(String, String)> {
    (v.as_array().into_iter().flatten())
        .map(|o| (text(&o[0]), text(&o[1])))
        .collect()
}

/// `keeps` as Save's settings give them: each a channel's name and its two ends, a time or none.
fn keeps(v: &Value) -> Vec<Keep> {
    let end = |t: &Value| t.as_str().map(str::to_owned);
    (v.as_array().into_iter().flatten())
        .map(|k| (text(&k[0]), end(&k[1]), end(&k[2])))
        .collect()
}

/// The Saleae export `dir` under testdata/saleae converted as Save converts it, its channels
/// `channels`, moved and trimmed as `save` says.
fn converted(dir: &str, channels: &Value, save: &Value) -> Vec<u8> {
    let capture =
        Capture::Saleae(saleae::export_files(&repo().join("testdata/saleae").join(dir)).unwrap());
    let channels: Vec<(String, String)> = (channels.as_array().unwrap().iter())
        .map(|c| (text(&c[0]), text(&c[1])))
        .collect();
    let settings = Settings {
        level: 3,
        offsets: offsets(&save["offsets"]),
        keeps: keeps(&save["keeps"]),
        ..Settings::default()
    };
    let mut out = Cursor::new(Vec::new());
    capture
        .convert(&channels, None, &settings, &Quiet, &mut out)
        .unwrap();
    out.into_inner()
}

/// The fixtures `inputs` merged as Save merges them, each aligned by `aligns` and the channels
/// moved by `offsets`.
fn merged(inputs: &Value, aligns: &Value, offsets: Vec<(String, String)>) -> Vec<u8> {
    let names: Vec<String> = inputs.as_array().unwrap().iter().map(text).collect();
    let open = || {
        (names.iter())
            .map(|n| Input::read(Arc::new(fixture(n)), n.trim_end_matches(".tickwave")))
            .collect()
    };
    let settings = merge::Settings {
        inputs: (aligns.as_array().unwrap().iter())
            .map(|a| InputSettings {
                align: a.as_str().map(str::to_owned),
                ..InputSettings::default()
            })
            .collect(),
        offsets,
        level: 3,
        ..merge::Settings::default()
    };
    let mut out = Cursor::new(Vec::new());
    merge::merge(&open, &settings, &Quiet, &mut out).unwrap();
    out.into_inner()
}

#[test]
fn a_capture_shaped_decodes_as_the_recording_save_writes_with_its_shape() {
    let table: Value = serde_json::from_slice(
        &std::fs::read(repo().join("testdata/view/decode-moved.json")).unwrap(),
    )
    .unwrap();
    let captures = &table["captures"];
    for group in table["tests"].as_array().unwrap() {
        for row in group["rows"].as_array().unwrap() {
            let (args, expect) = (&row["args"], &row["expect"]);
            let what = format!("{}: {}", group["name"], row["note"]);
            let capture = &captures[args["capture"].as_str().unwrap()];
            let save = &args["save"];
            let (preview, saved) = match capture.get("merge") {
                None => (
                    fixture(capture["fixture"].as_str().unwrap()),
                    (!save.is_null()).then(|| {
                        converted(
                            capture["saleae"].as_str().unwrap(),
                            &capture["channels"],
                            save,
                        )
                    }),
                ),
                Some(inputs) => (
                    merged(inputs, &capture["aligns"], Vec::new()),
                    (!save.is_null())
                        .then(|| merged(inputs, &save["aligns"], offsets(&save["offsets"]))),
                ),
            };
            let preview = open(preview);
            let (moves, kept) = (&args["moves"], &args["keeps"]);
            let shape: Vec<ChannelShape> = (preview.channels().iter().enumerate())
                .map(|(channel, c)| ChannelShape {
                    channel,
                    by: moves[&c.name].as_i64().unwrap_or(0),
                    keep: kept[&c.name].as_array().map(|k| {
                        let end = |t: &Value, open| t.as_i64().unwrap_or(open);
                        end(&k[0], 0)..end(&k[1], preview.length())
                    }),
                })
                .collect();
            let window = recipe::window(&preview);
            let got = decode(preview.shaped(&shape).unwrap(), SWD, window);
            if let Some(refused) = expect.get("refused") {
                assert_eq!(got.err(), Some(text(refused)), "{what}");
                continue;
            }
            let got = got.unwrap_or_else(|e| panic!("{what}: {e}")).items;
            let base = expect["base"].as_i64().unwrap();
            let first: Vec<i64> = got.iter().take(2).map(|i| i.1).collect();
            assert_eq!(
                (got.len() as u64, first),
                (
                    expect["items"].as_u64().unwrap(),
                    (expect["first"].as_array().unwrap().iter())
                        .map(|t| t.as_i64().unwrap())
                        .collect()
                ),
                "{what}"
            );
            let want: Vec<(String, i64)> = decode(open(saved.unwrap()), SWD, window)
                .unwrap()
                .items
                .into_iter()
                .map(|(item, at)| (item, at + base))
                .collect();
            if got != want {
                let at = got.iter().zip(&want).position(|(a, b)| a != b);
                panic!(
                    "{what}: the preview's items aren't Save's: {} against {}, first apart: {:?}",
                    got.len(),
                    want.len(),
                    at.map(|k| (&got[k], &want[k]))
                );
            }
        }
    }
}
