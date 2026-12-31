//! `tickwave decode` as a script runs it, on a synthetic SWD recording: its JSON lines, the kinds
//! and the span it is asked for.

use std::path::{Path, PathBuf};

use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use serde_json::Value;

mod common;
#[path = "../../external/tests/common/build.rs"]
mod modules;

use common::tickwave;

/// SWD's bits, LSB first, one turnaround cycle, for a `(read, address, data)` transfer to the
/// DP, OK and followed by two idle cycles.
fn bits(&(read, addr, data): &(bool, u8, u32)) -> Vec<bool> {
    let (a2, a3) = (addr & 4 != 0, addr & 8 != 0);
    let mut out = vec![true, false, read, a2, a3, read ^ a2 ^ a3, false, true, true];
    out.extend([true, false, false]);
    let data: Vec<bool> = (0..32).map(|k| data >> k & 1 != 0).collect();
    let parity = data.iter().filter(|&&b| b).count() % 2 == 1;
    if !read {
        out.push(true);
    }
    out.extend(data);
    out.push(parity);
    if read {
        out.push(true);
    }
    out.extend([false, false]);
    out
}

/// Reads and writes of the DP: SWCLK at 50 MHz on a 1 GS/s axis, its rises 20 ticks apart, SWDIO
/// set 10 ticks before each. The clock stops for 40 ns in the second's data, at its rise 30, and
/// for `PAUSE` after each transfer, so the pass reads several windows.
const TRANSFERS: [(bool, u8, u32); 6] = [
    (true, 0x0, 0x2BA0_1477),
    (true, 0x4, 0x1234_5678),
    (false, 0x8, 0x0000_00F0),
    (true, 0x0, 0x2BA0_1477),
    (true, 0xC, 0x0000_0001),
    (false, 0x4, 0x5000_0000),
];
const PAUSE: i64 = 150_000;
/// The first transfer's first rise.
const FIRST: i64 = 100;

fn recording(dir: &Path) -> PathBuf {
    let (mut clk, mut dio) = (vec![], vec![]);
    let (mut rise, mut level) = (FIRST, false);
    for (n, t) in TRANSFERS.iter().enumerate() {
        for (k, b) in bits(t).into_iter().enumerate() {
            if b != level {
                dio.push(rise - 10);
                level = b;
            }
            clk.extend([rise, rise + 10]);
            rise += if (n, k) == (1, 30) { 60 } else { 20 };
        }
        rise += PAUSE;
    }
    let channel = |name: &str| {
        DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
            .with_source_name(name.to_lowercase())
    };
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let d = Declaration::new(
        timebase,
        vec![channel("SWCLK"), channel("SWDIO")],
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let options = WriteOptions::default().with_block_bytes(256);
    let mut w = Writer::new(d, options).unwrap();
    let mut bytes = w.take_output();
    let mut edges: Vec<(i64, usize)> = clk.iter().map(|&t| (t, 0)).collect();
    edges.extend(dio.iter().map(|&t| (t, 1)));
    edges.sort();
    for (t, c) in edges {
        w.edge(c, t).unwrap();
    }
    bytes.extend(w.take_output());
    bytes.extend(
        &w.finish(rise, &[rise, rise], Finish::default())
            .unwrap()
            .tail,
    );
    let path = dir.join("swd.tickwave");
    std::fs::write(&path, bytes).unwrap();
    path
}

const RECIPE: &str = r#"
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
"#;

struct Fixture {
    _dir: tempfile::TempDir,
    rec: PathBuf,
    recipe: PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let rec = recording(dir.path());
    let recipe = dir.path().join("swd.toml");
    std::fs::write(&recipe, RECIPE).unwrap();
    Fixture {
        _dir: dir,
        rec,
        recipe,
    }
}

impl Fixture {
    /// `tickwave decode` with `args`, each line of its output.
    fn decode(&self, args: &[&str]) -> Vec<String> {
        let mut all = vec![
            "decode",
            self.rec.to_str().unwrap(),
            "--recipe",
            self.recipe.to_str().unwrap(),
        ];
        all.extend(args);
        let (ok, out, err) = tickwave(&all);
        assert!(ok, "{err}");
        out.lines().map(str::to_owned).collect()
    }

    fn json(&self, args: &[&str]) -> Vec<Value> {
        let mut all = vec!["--json"];
        all.extend(args);
        let lines = self.decode(&all);
        lines
            .iter()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
}

#[test]
fn each_item_is_a_line_with_its_citation_label_fields_paint_and_measure() {
    let f = fixture();
    let lines = f.json(&["--kinds", "transfer"]);
    assert_eq!(lines.len(), 6);
    let t = &lines[0];
    assert_eq!(t["citation"], format!("swd/transfer/{FIRST}"));
    assert_eq!(
        (&t["analysis"], &t["kind"]),
        (&"swd".into(), &"transfer".into())
    );
    assert_eq!(t["label"], "Read DP 0x00: OK, 0x2BA01477");
    assert_eq!(t["fields"]["data"]["value"], "0x2BA01477");
    assert_eq!(t["fields"]["ack"]["value"], "OK");
    assert!(
        t["fields"]["trn"]["value"].is_null(),
        "a turnaround holds no value"
    );
    assert!(t["incomplete"].is_null() && t["parent"].is_null());
    assert!(t["start"].as_i64().unwrap() < FIRST);
    // Who drives SWDIO: the probe to rise 7, nobody to rise 8, the target to its parity's rise
    // 44, nobody until the probe sets the turnaround bit 10 ticks before rise 45, then the probe.
    let r = |k: i64| FIRST + 20 * k;
    let paint: Vec<(&str, i64, i64)> = (t["paint"].as_array().unwrap().iter())
        .map(|p| {
            let at = |k: &str| p[k].as_i64().unwrap();
            (p["role"].as_str().unwrap(), at("start"), at("end"))
        })
        .collect();
    let (start, end) = (t["start"].as_i64().unwrap(), t["end"].as_i64().unwrap());
    assert_eq!(
        paint,
        [
            ("probe", start, r(7)),
            ("neither", r(7), r(8)),
            ("target", r(8), r(44)),
            ("neither", r(44), r(45) - 10),
            ("probe", r(45) - 10, end),
        ]
    );
    assert_eq!(lines[2]["label"], "Write DP 0x08: OK, 0x000000F0");

    let measure = |l: &Value| {
        l["measure"]["text"]
            .as_str()
            .unwrap()
            .replace('\u{a0}', " ")
    };
    let parts = f.json(&[
        "--kinds",
        "request,ack-check,data",
        "--to",
        &r(46).to_string(),
    ]);
    let cited: Vec<&str> = parts
        .iter()
        .map(|l| l["citation"].as_str().unwrap())
        .collect();
    let (r12, r0) = (r(12).to_string(), FIRST.to_string());
    assert_eq!(
        cited,
        [
            format!("swd/request/{r0}"),
            format!("swd/ack-check/{r12}"),
            format!("swd/data/{r12}"),
        ],
        "each part at its first rise"
    );
    assert!(parts.iter().all(|l| l["parent"] == t["citation"]));
    // Rises 0 to 7, 20 ticks apart: 7 periods over 140 ticks, uncertain by 1 tick, so 50 MHz × 1
    // / 140 is 357 kHz and the last digit is 100 kHz's. Periods 11 and 12 tie, so the check is
    // the later. The data's 32 periods over 640 ticks: 78 kHz, the last digit 10 kHz's.
    let read: Vec<String> = parts.iter().map(measure).collect();
    assert_eq!(
        read,
        [
            "SWCLK 50.0 MHz mean of 7 periods",
            "SWCLK 20 ns one period",
            "SWCLK 50.00 MHz mean of 32 periods",
        ]
    );
    assert_eq!(parts[2]["label"], "Data and parity");
    // A transfer takes the clock over its whole span: a read's rises 0 to 45, 45 periods over 900
    // ticks, so 50 MHz × 1 / 900 is 56 kHz and the last digit 10 kHz's. The second read's stop is
    // fenced out of it as out of its data, leaving 44 periods in two runs over 880 ticks: 50 MHz ×
    // 2 / 880 is 114 kHz, and the last digit 100 kHz's.
    assert_eq!(measure(t), "SWCLK 50.00 MHz mean of 45 periods");
    assert_eq!(
        measure(&lines[1]),
        "SWCLK 50.0 MHz mean of 44 of 45 periods"
    );
    // The second read's stop is fenced out of its data, leaving 31 periods in two runs over 620
    // ticks: 50 MHz × 2 / 620 is 161 kHz, and the last digit 100 kHz's.
    let second = f.json(&["--kinds", "data", "--from", &(r(46) + PAUSE).to_string()]);
    assert_eq!(
        measure(&second[0]),
        "SWCLK 50.0 MHz mean of 31 of 32 periods"
    );

    let reads = f.json(&["--kinds", "adi/dp-read"]);
    assert_eq!(reads.len(), 4);
    assert_eq!(
        reads[0]["citation"].as_str().unwrap().split('/').nth(1),
        Some("dp-read")
    );
    assert_eq!(reads[0]["links"][0]["role"], "transfer");
    assert_eq!(
        reads[0]["links"][0]["to"], t["citation"],
        "a link to the analysis read cites its item"
    );
    assert!(reads[0]["measure"].is_null(), "ADIv5 declares none");
}

#[test]
fn only_the_kinds_asked_for_and_the_analyses_they_read_are_run() {
    let f = fixture();
    let counts = f.decode(&[]);
    assert!(counts.contains(&"swd/transfer: 6".to_owned()), "{counts:?}");
    assert!(counts.contains(&"adi/dp-write: 2".to_owned()), "{counts:?}");
    assert_eq!(f.decode(&["--kinds", "transfer"]), ["swd/transfer: 6"]);
    assert_eq!(
        f.decode(&["--kinds", "dp-read,swd/transfer"]),
        ["swd/transfer: 6", "adi/dp-read: 4"]
    );
}

/// Without a decoder or a recipe it's the sidecar's beside the recording, as every command takes it, and
/// before the one the recording bundles.
#[test]
fn the_sidecar_beside_a_recording_says_what_to_decode() {
    let f = fixture();
    let rec = f.rec.to_str().unwrap();
    let said = |args: &[&str]| {
        let (ok, out, err) = tickwave(args);
        assert!(ok, "{args:?}: {err}");
        out
    };
    let info = said(&["info", rec]);
    let id = (info.split_whitespace().find(|w| w.starts_with("blake3:"))).unwrap();
    let head = format!("format = \"tickwave-annotations/1.1\"\nrecording_id = {id:?}\n");
    let beside = f.rec.with_extension("annotations.toml");
    std::fs::write(&beside, head.clone() + RECIPE).unwrap();

    let both = said(&["decode", rec]);
    assert!(both.contains("adi/dp-write: 2"), "{both}");
    said(&["decode", rec, "--record"]);
    said(&["decode", rec, "--check"]);
    assert!(!said(&["decode", rec, "-d", "swd"]).contains("adi/"));

    let bundled = f.rec.with_file_name("bundled.tickwave");
    said(&["bundle", rec, "-o", bundled.to_str().unwrap()]);
    std::fs::rename(&bundled, &f.rec).unwrap();
    let (swd, _) = RECIPE.split_once("[[decode]]\nid = \"adi\"").unwrap();
    std::fs::write(&beside, head + swd).unwrap();
    let first = said(&["decode", rec]);
    assert!(
        first.contains("swd/transfer: 6") && !first.contains("adi/"),
        "{first}"
    );
    std::fs::remove_file(&beside).unwrap();
    assert_eq!(said(&["decode", rec]), both);

    // One beside a capture is of the recording made from it, whose ticks may be others.
    let dump = f.rec.with_file_name("dump.vcd");
    std::fs::write(&dump, common::vcd(&[("SWCLK", false, vec![10, 20])], 30)).unwrap();
    std::fs::write(dump.with_extension("annotations.toml"), RECIPE).unwrap();
    let (ok, _, err) = tickwave(&["decode", dump.to_str().unwrap()]);
    assert!(!ok && err.contains("no sidecar of its own"), "{err}");
}

/// `analysis/*` is every kind of that analysis, and `*` every kind there is, as no `--kinds` is.
#[test]
fn a_star_is_every_kind() {
    let f = fixture();
    let all = f.decode(&[]);
    let adi: Vec<&String> = all.iter().filter(|l| l.starts_with("adi/")).collect();
    assert!(!adi.is_empty() && adi.len() < all.len(), "{all:?}");
    assert_eq!(
        f.decode(&["--kinds", "adi/*"]).iter().collect::<Vec<_>>(),
        adi
    );
    assert_eq!(f.decode(&["--kinds", "*"]), all);
    assert_eq!(f.decode(&["--kinds", "transfer,*"]), all);
    let some = f.decode(&["--kinds", "transfer,adi/*"]);
    assert_eq!(some[0], "swd/transfer: 6");
    assert_eq!(some[1..].iter().collect::<Vec<_>>(), adi);
}

/// A kind that isn't there is refused, and the refusal names those that are, the nearest first: by
/// its analysis too where one is given.
#[test]
fn a_kind_that_is_not_there_is_told_the_nearest() {
    let f = fixture();
    let [rec, recipe] = [&f.rec, &f.recipe].map(|p| p.to_str().unwrap());
    for (kinds, first) in [
        ("adi/transfer", "swd/transfer"),
        ("tranfser", "swd/transfer"),
        ("adi/dp-raed", "adi/dp-read"),
        ("ady/*", "adi/"),
        ("dp-read,wiat", "swd/wait"),
        ("*/ack", "swd/ack"),
        ("*,parrity", "swd/parity"),
    ] {
        let given = ["decode", rec, "--recipe", recipe, "--kinds", kinds];
        let (ok, _, err) = tickwave(&given);
        let kind = kinds.split(',').next_back().unwrap();
        let why = format!(
            "--kinds {kind}: no analysis of the recipe has that kind. Those there are, the nearest \
             first: [\"{first}"
        );
        assert!(!ok && err.contains(&why), "{kinds}: {err}");
        let all = f.decode(&[]);
        let named = all.iter().map(|l| l.split(':').next().unwrap());
        for kind in named {
            assert!(err.contains(&format!("\"{kind}\"")), "{kind}: {err}");
        }
    }
}

/// A span's items are the whole pass's that meet it, though the decoders stop once nothing more
/// can.
#[test]
fn a_span_gives_the_items_of_the_whole_pass_that_meet_it() {
    let f = fixture();
    let all = f.decode(&["--json"]);
    let span = |l: &String| {
        let v: Value = serde_json::from_str(l).unwrap();
        (v["start"].as_i64().unwrap(), v["end"].as_i64().unwrap())
    };
    let starts: Vec<i64> = all.iter().map(|l| span(l).0).collect();
    let middle = starts[starts.len() / 2];
    let second = FIRST + 46 * 20 + PAUSE;
    for (from, to) in [
        (0, 300),
        (FIRST, FIRST + 1),
        (middle, middle + 1),
        (middle - 1, middle + 500),
        (second - 10, second + 2 * PAUSE),
        (2_900, 100_000),
        (3 * PAUSE, i64::MAX),
    ] {
        let meets = |l: &&String| {
            let (s, e) = span(l);
            s < to && from < e.max(s + 1)
        };
        let want: Vec<&String> = all.iter().filter(meets).collect();
        assert_eq!(want.is_empty(), from == 2_900, "only the pause holds none");
        let got = f.decode(&[
            "--json",
            "--from",
            &from.to_string(),
            "--to",
            &to.to_string(),
        ]);
        assert_eq!(got.iter().collect::<Vec<_>>(), want, "{from}..{to}");
    }
    assert_eq!(
        f.decode(&["--json", "--from", "150us", "--to", "0.31 ms"]),
        f.decode(&["--json", "--from", "150000", "--to", "310000"]),
        "a time with a unit"
    );
}

/// With no id of its own, one takes its name without whose it is: an id holds no slash.
#[test]
fn a_decoder_from_a_module_is_named_with_d() {
    let f = fixture();
    let module = f.rec.with_file_name("reference.wasm");
    std::fs::write(&module, modules::module("reference", "reference.wasm")).unwrap();
    let given = |swd: &str, adiv5: &str| {
        let mut args = vec!["decode", f.rec.to_str().unwrap(), "--json"];
        args.extend(["--module", module.to_str().unwrap(), "-d", swd, "-d", adiv5]);
        let (ok, out, err) = tickwave(&args);
        assert!(ok, "{err}");
        out
    };
    let built_in = given("swd", "adiv5");
    assert!(built_in.contains("adiv5/"), "{built_in}");
    assert_eq!(given("ref/swd", "ref/adiv5"), built_in);
    assert_eq!(given("swd=ref/swd", "adiv5=ref/adiv5"), built_in);
}

/// Tickwave's own SWD and ADIv5 decoders, loaded from a WASM module, give what those built in do,
/// and a record they write is theirs alone: neither another build's nor the built-in decoders'.
#[test]
fn a_decoder_from_a_module_decodes_and_records_as_one_built_in_does() {
    let f = fixture();
    let built_in = f.decode(&["--json"]);
    let recipe = RECIPE.replace("decoder = \"", "decoder = \"ref/");
    std::fs::write(&f.recipe, recipe).unwrap();
    let mut bytes = modules::module("reference", "reference.wasm");
    let of = |name: &str, bytes: &[u8]| {
        let path = f.rec.with_file_name(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let module = of("ours.wasm", &bytes);
    assert_eq!(f.decode(&["--json", "--module", &module]), built_in);
    f.decode(&["--record", "--module", &module]);
    f.decode(&["--check", "--full", "--module", &module]);

    let check = |args: &[&str]| {
        let mut all = vec!["decode", f.rec.to_str().unwrap(), "--check", "--recipe"];
        all.push(f.recipe.to_str().unwrap());
        all.extend(args);
        let (ok, _, err) = tickwave(&all);
        assert!(!ok, "{err}");
        err
    };
    // An empty custom section, which changes nothing it does.
    bytes.extend([0, 2, 1, b'x']);
    let rebuilt = check(&["--module", &of("rebuilt.wasm", &bytes)]);
    assert!(rebuilt.contains("stale"), "{rebuilt}");
    let without = check(&[]);
    assert!(without.contains("ref/swd"), "{without}");
    let none = check(&["--module", &of("none.wasm", b"text")]);
    assert!(none.contains("no decoders to load"), "{none}");
}

/// A sidecar that names a module's decoders is checked, drawn and merged by as one that names those
/// built in.
#[test]
fn whatever_runs_decoders_takes_a_module() {
    let f = fixture();
    let path = |name: &str| f.rec.with_file_name(name).to_str().unwrap().to_owned();
    let (rec, module) = (path("swd.tickwave"), path("reference.wasm"));
    std::fs::write(&module, modules::module("reference", "reference.wasm")).unwrap();
    let (ok, info, err) = tickwave(&["info", &rec, "--json"]);
    assert!(ok, "{err}");
    let info: Value = serde_json::from_str(&info).unwrap();
    let id = &info["header"]["content_id"];
    let sidecar = |whose: &str| {
        let tables = RECIPE.replace("decoder = \"", &format!("decoder = \"{whose}"));
        let text = format!(
            "format = \"tickwave-annotations/1.1\"\nrecording_id = {id}\n{tables}\n\
             [[annotation]]\nid = \"first\"\nref = \"swd/transfer/{FIRST}\"\n"
        );
        std::fs::write(path("swd.annotations.toml"), text).unwrap();
    };
    let merged = path("merged.tickwave");
    // Its status is 3 with either: the recording holds no decode record.
    let check = ["annotations", "check", &rec, "--decode", "--json"];
    let render = ["render", &rec, "--annotation", "first"];
    let merge = ["merge", &rec, &rec, "--anchor", "@first", "-o", &merged];
    for args in [&check[..], &render, &merge] {
        // A merge says nothing of the items: its recording holds the decoders, which do.
        let run = |whose: &str, module: &[&str]| {
            sidecar(whose);
            let ran = tickwave(&[args, module].concat());
            match args == merge && ran.0 {
                true => tickwave(&[&["decode", &merged, "--json"], module].concat()),
                false => ran,
            }
        };
        let (ok, out, err) = run("", &[]);
        assert!(ok || args == check, "{args:?}: {err}");
        assert!(out.contains("Read DP 0x00"), "{out}");
        let (ours, theirs, why) = run("ref/", &["--module", &module]);
        assert_eq!(ours, ok, "{args:?}: {why}");
        // A figure names the decoder, and holds the font's glyphs for that.
        if args == render {
            assert!(theirs.contains("Read DP 0x00"), "{theirs}");
            let record = format!("{rec} --record --module {module} --sidecar");
            assert!(why.contains(&record), "{why}");
        } else {
            assert_eq!(theirs, out, "{args:?}");
        }
        let (ok, _, err) = run("ref/", &[]);
        assert!(!ok && err.contains("no decoder ref/swd"), "{args:?}: {err}");
    }
}

/// With the flag that a decode of its line needs too.
#[test]
fn a_modules_decoders_are_listed_and_described() {
    let dir = tempfile::tempdir().unwrap();
    let module = dir.path().join("reference.wasm");
    std::fs::write(&module, modules::module("reference", "reference.wasm")).unwrap();
    let module = module.to_str().unwrap();
    let said = |args: &[&str]| {
        let (ok, out, err) = tickwave(&[&["decoders", "--module", module], args].concat());
        assert!(ok, "{err}");
        out
    };
    let all = said(&[]);
    assert!(all.lines().any(|l| l.starts_with("swd ")), "{all}");
    assert!(all.lines().any(|l| l.starts_with("ref/swd ")), "{all}");
    let one = said(&["ref/swd"]);
    let line = format!("capture.sr --module {module} -d ref/swd:SWCLK=D0,SWDIO=D1");
    assert!(one.contains(&line), "{one}");
}
