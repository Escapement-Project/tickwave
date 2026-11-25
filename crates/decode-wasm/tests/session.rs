//! The decode worker's session, natively, over tickwave's own SWD capture and the decoders'
//! synthetic JTAG and cJTAG recordings, each with a decode record written in as `tickwave decode
//! --record` writes it: binding, the open's two rounds, a window's plan and answer, the panel's
//! queries, changes from the Decoders tab, aliases, and a read that fails.

use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decode::record::{self, Options};
use escapement_tickwave_decode_wasm::bytes::{Fetch, Held};
use escapement_tickwave_decode_wasm::session::{Columns, Key, Session, Window, open_ranges};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, Shaping, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::format::annotations::{self, Analysis, Pending};
use escapement_tickwave_view::format::auxiliary;
use escapement_tickwave_view::format::decode::{DecodeError, Footer};
use escapement_tickwave_view::{Cache, Recording};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

fn file(path: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path),
    )
    .unwrap()
}

const SWD: &str = r#"
[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "wire" } }
"#;

const JTAG: &str = r#"
[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { TCK = "TCK", TMS = "TMS", TDI = "TDI", TDO = "TDO" }
settings = { chain = [4, 6] }

[[decode]]
id = "dp"
decoder = "jtag-dp"
version = 1
inputs = { scans = { analysis = "jtag" } }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "dp" } }

[[decode]]
id = "mem"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }
"#;

const CJTAG: &str = r#"
[[decode]]
id = "cjtag"
decoder = "cjtag"
version = 1
inputs = { TCKC = "TCKC", TMSC = "TMSC" }

[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { clocks = { analysis = "cjtag" } }
settings = { chain = [4] }
"#;

/// A bit every 250 ns: SWD at 4 MHz, at 1 GHz.
const PERIOD: i64 = 250;

/// SWD bits: SELECT, CSW and TAR written, then `reads` DRW reads, each with its data from RDBUFF,
/// and where each transfer starts, by bit.
fn swd_bits(reads: u32) -> (Vec<bool>, Vec<usize>) {
    let (mut out, mut starts) = (vec![false; 8], vec![]);
    let mut put = |ap: bool, read: bool, addr: u8, data: u32| {
        starts.push(out.len());
        let (a2, a3) = (addr & 4 != 0, addr & 8 != 0);
        out.extend([
            true,
            ap,
            read,
            a2,
            a3,
            ap ^ read ^ a2 ^ a3,
            false,
            true,
            true,
        ]);
        out.extend([true, false, false]);
        if !read {
            out.push(true);
        }
        out.extend((0..32).map(|k| data >> k & 1 != 0));
        out.push(data.count_ones() % 2 == 1);
        if read {
            out.push(true);
        }
        out.extend([false, false]);
    };
    put(false, false, 0x8, 0);
    put(true, false, 0x0, 0x2300_0012);
    put(true, false, 0x4, 0x2000_0000);
    for k in 0..reads {
        put(true, true, 0xC, 0);
        put(false, true, 0xC, k.wrapping_mul(2_654_435_761));
    }
    out.extend([false; 8]);
    (out, starts)
}

/// SWCLK and SWDIO carrying `swd_bits(reads)` from tick 10. Without `spread`, each channel is
/// one block. With it, blocks close at 4 KiB decoded, and each half period of the clock wanders
/// from 115 to 135 ns, as `web/scripts/generate.ts`'s swd-long does, so the channels take many
/// blocks.
fn synthetic(reads: u32, spread: bool) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |n: &str| DeclaredChannel {
        name: n.into(),
        source_name: n.to_lowercase(),
        source: 0,
        data: DeclaredKind::Digital { initial: false },
        shaping: Shaping::default(),
        overview_shift: None,
        codec: None,
        requires: Vec::new(),
    };
    let d = Declaration {
        timebase,
        channels: vec![digital("SWCLK"), digital("SWDIO")],
        derived: vec![],
        sources: vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
        title: None,
        meta: BTreeMap::new(),
        overview_shift: 6,
        requires: Vec::new(),
    };
    let o = WriteOptions {
        level: 3,
        block_bytes: 4 << 10,
        promise_with_items: spread,
        ..WriteOptions::default()
    };
    let mut wr = Writer::new(d, o).unwrap();
    let mut file = wr.take_output();
    let (mut level, mut at, mut seed) = (false, 10, 1u32);
    let mut half = || {
        if !spread {
            return PERIOD / 2;
        }
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        115 + i64::from(seed >> 16) % 21
    };
    let (bits, _) = swd_bits(reads);
    for &b in &bits {
        if b != level {
            wr.edge(1, at).unwrap();
            level = b;
        }
        at += half();
        wr.edge(0, at).unwrap();
        at += half();
        wr.edge(0, at).unwrap();
        file.extend(wr.take_output());
    }
    let end = at + PERIOD;
    file.extend(wr.take_output());
    file.extend(&wr.finish(end, &[end; 2], Finish::default()).unwrap().tail);
    file
}

/// `synthetic(2000, false)`, about 48 ms, with its decode record written in at checkpoints every 2^10
/// units of work: a record long enough that its head lies before the tail an open reads first.
fn synthetic_recorded() -> Vec<u8> {
    static FILE: OnceLock<Vec<u8>> = OnceLock::new();
    (FILE.get_or_init(|| recorded_every(&synthetic(2000, false), SYNTHETIC, 1 << 10))).clone()
}

/// A window of 100 µs in the synthetic recording's middle.
const MIDDLE: std::ops::Range<i64> = 24_000_000..24_100_000;

const SYNTHETIC: &str = r#"
[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

/// `file` with the decode record of `recipe` written in, checkpoints every 2^12 units of work.
fn recorded(file: &[u8], recipe: &str) -> Vec<u8> {
    recorded_every(file, recipe, 1 << 12)
}

fn recorded_every(file: &[u8], recipe: &str, spacing: u64) -> Vec<u8> {
    let rec = Arc::new(Recording::open(Arc::new(file.to_vec()), Cache::new(64 << 20)).unwrap());
    let recipe = Recipe::parse(recipe).unwrap();
    let mut o = Options::default();
    o.spacing = spacing;
    let written = record::write_with(&rec, &recipe, &registry(), o).unwrap();
    let footer = Footer::parse(file, file.len() as u64).unwrap();
    let (at, len) = (footer.trailer.footer_offset, footer.trailer.footer_len);
    let footer_record = &file[at as usize..(at + u64::from(len)) as usize];
    let fetch = |at: u64, len: u32| -> Result<Vec<u8>, DecodeError> {
        Ok(file[at as usize..at as usize + len as usize].to_vec())
    };
    let placed =
        auxiliary::place_decode_record(footer_record, &footer, Some(&written.record), fetch)
            .unwrap();
    let mut out = file[..placed.keep as usize].to_vec();
    out.extend_from_slice(&placed.tail);
    out
}

/// A file in memory, read as a worker's synchronous requests would read it: each read logged,
/// and every read failing once `fail` is set.
struct Served {
    bytes: Vec<u8>,
    reads: Mutex<Vec<(u64, usize)>>,
    fail: Arc<AtomicBool>,
    count: AtomicU64,
}

struct Reader(Arc<Served>);

impl Fetch for Reader {
    fn fetch(&self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let s = &self.0;
        if s.fail.load(Ordering::Relaxed) {
            return Err(io::Error::other("HTTP 503 for the range"));
        }
        s.count.fetch_add(1, Ordering::Relaxed);
        s.reads.lock().unwrap().push((offset, len));
        let end = (offset as usize)
            .checked_add(len)
            .filter(|&e| e <= s.bytes.len());
        let end = end.ok_or(io::ErrorKind::UnexpectedEof)?;
        Ok(s.bytes[offset as usize..end].to_vec())
    }
}

fn served(bytes: Vec<u8>) -> (Arc<Served>, Arc<Held>) {
    let s = Arc::new(Served {
        bytes,
        reads: Mutex::default(),
        fail: Arc::default(),
        count: AtomicU64::new(0),
    });
    let size = s.bytes.len() as u64;
    let held = Arc::new(Held::new(size, Box::new(Reader(Arc::clone(&s))), 64 << 20));
    (s, held)
}

fn tables(recipe: &str) -> Vec<Analysis> {
    annotations::recipe(recipe).unwrap()
}

fn alias(place: usize, cite: &str) -> (usize, Pending) {
    let alias: Pending = serde_json::from_value(json!({
        "id": format!("cited-{place}"), "ref": cite, "label": "cited", "kind": null,
        "text": null, "paint": null, "values": null
    }))
    .unwrap();
    (place, alias)
}

/// Steps `s` until nothing is left to run or `done` holds; the steps.
fn settle(s: &mut Session, done: impl Fn(&Session) -> bool) -> usize {
    for n in 0..100_000 {
        let stepped = s.step(&mut || true).unwrap();
        if done(s) || stepped["ran"] == false {
            return n;
        }
    }
    panic!("never settled");
}

fn window(start: i64, end: i64, width: f32) -> Window {
    Window {
        start,
        end,
        width,
        columns: None,
    }
}

/// Each analysis's answer, settled: no chain still deriving the window.
fn settled_answer(s: &mut Session) -> Vec<Value> {
    settle(s, |s| !s.deriving());
    let a = s.answer();
    assert!(
        (a.as_array().unwrap().iter()).all(|l| l["deriving"] == false),
        "{a}"
    );
    a.as_array().unwrap().clone()
}

/// The SWD fixture's first read, at 377 ms, in a window of 300 µs.
const READ: std::ops::Range<i64> = 377_000_000..377_300_000;

#[test]
fn a_session_binds_a_sidecars_tables_and_says_what_each_analysis_is() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let a = s.analyses();
    let analyses = a["analyses"].as_array().unwrap();
    assert_eq!(analyses.len(), 2);
    assert_eq!(analyses[0]["id"], "wire");
    assert_eq!(analyses[0]["decoder"], "swd");
    assert_eq!(analyses[0]["parts"], true);
    assert_eq!(analyses[1]["reads"], 0);
    assert_eq!(analyses[1]["parts"], false);
    assert_eq!(a["record"], "read");
    assert_eq!(analyses[0]["record"], "decode record: in use");
    assert_eq!(analyses[0]["held"], true);
    let settings = analyses[0]["settings"].as_array().unwrap();
    assert!(
        settings
            .iter()
            .any(|s| s["name"] == "turnaround" && s["type"] == "int")
    );
    assert_eq!(a["tables"][0]["id"], "wire");
    assert!(a["presets"].as_array().unwrap().len() >= 3);
    assert_eq!(a["painted"], serde_json::json!([["SWDIO", 0]]));
}

#[test]
fn a_crowded_window_answers_density_in_its_columns_and_a_narrow_one_its_items() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let whole = Window {
        start: 0,
        end: 523_583_100,
        width: 400.0,
        columns: Some(Columns {
            x0: 0.0,
            per: 523_583_100.0 / 400.0,
            count: 400,
        }),
    };
    s.window(&whole).unwrap();
    let a = settled_answer(&mut s);
    let counts = a[0]["density"]["counts"].as_array().unwrap();
    assert_eq!(counts.len(), 400);
    let total: u64 = counts.iter().map(|c| c.as_u64().unwrap()).sum();
    assert!(total > 100, "the transfers counted: {total}");
    assert!(a[0].get("items").is_none());

    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
    let items = a[0]["items"].as_array().unwrap();
    assert!(!items.is_empty());
    for i in items {
        let (start, end) = (i["start"].as_f64().unwrap(), i["end"].as_f64().unwrap());
        assert!(
            start < READ.end as f64 && end >= READ.start as f64,
            "meets the window"
        );
        assert!(i["lane"].is_u64(), "a lane");
        assert!(
            i["hover"].as_str().unwrap().contains('\n'),
            "label, then its time"
        );
    }
    let transfer = (items.iter())
        .find(|i| !i["parts"].as_array().unwrap().is_empty())
        .expect("a transfer with parts");
    assert!(!transfer["labels"].as_array().unwrap().is_empty());
    let texts = &transfer["parts"][0]["texts"];
    assert_eq!(texts.as_array().unwrap().len(), 3);
    assert!(
        !a[0]["paint"].as_array().unwrap().is_empty(),
        "who drives SWDIO"
    );
    assert_eq!(a[0]["provisional"], false, "from the record");
}

#[test]
fn the_panel_selects_an_item_lists_its_analysis_and_gives_its_text() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
    settle(&mut s, |s| {
        s.list(0, &[], false, 0..1, None)["reading"] == false
    });
    let transfer = (a[0]["items"].as_array().unwrap().iter())
        .find(|i| !i["parts"].as_array().unwrap().is_empty())
        .unwrap();
    let key: Key = serde_json::from_value(transfer["key"].clone()).unwrap();
    let sel = s.select(0, key);
    assert!(
        sel["citation"]
            .as_str()
            .unwrap()
            .starts_with("wire/transfer/")
    );
    assert!(
        ["complete", "open"].contains(&sel["status"].as_str().unwrap())
            || sel["status"].as_str().unwrap().starts_with("incomplete")
    );
    assert!(!sel["parts"].as_array().unwrap().is_empty());
    assert!(sel["parts"][0]["title"].is_string());
    assert!(sel["readers"].as_array().unwrap().len() <= 32);
    let list = s.list(0, &[], false, 0..10, None);
    assert_eq!(list["reading"], false);
    assert!(list["total"].as_u64().unwrap() >= 1);
    let row = &list["rows"][0];
    assert!(
        row["line"]
            .as_str()
            .unwrap()
            .contains(row["label"].as_str().unwrap())
    );
    // The row of the item selected, as the List scrolls to it.
    let fifth: Key = serde_json::from_value(list["rows"][4]["key"].clone()).unwrap();
    assert_eq!(s.list(0, &[], false, 0..1, Some(fifth))["row"], 4);
    let conditions = s.list(0, &[], true, 0..1000, None);
    assert!(conditions["total"].as_u64().unwrap() <= list["total"].as_u64().unwrap());
    // No reference decoder declares its text: the tab answers none.
    assert_eq!(s.text(0, 0..10)["total"], 0);
    assert!(
        s.select(
            0,
            Key {
                anchor: 1,
                kind: 0,
                disc: 0
            }
        )
        .is_null()
    );
}

#[test]
fn a_setting_changed_an_analysis_added_and_one_removed() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    settled_answer(&mut s);
    s.change(&json!({"settings": {"analysis": 0, "values": {"turnaround": 2}}}))
        .unwrap();
    let a = s.analyses();
    assert_eq!(a["tables"][0]["settings"]["turnaround"], 2);
    assert_eq!(
        a["analyses"][0]["held"], false,
        "decoded again, not the record's"
    );
    assert!(
        a["analyses"][0]["record"]
            .as_str()
            .unwrap()
            .contains("not used")
    );
    s.change(&json!({"settings": {"analysis": 0, "values": {"turnaround": 1}}}))
        .unwrap();
    assert_eq!(
        s.analyses()["analyses"][0]["held"],
        true,
        "back to the record"
    );
    s.change(&json!({"add": [{"id": "mem", "decoder": "mem-ap", "version": 1, "label": null, "inputs": {"accesses": {"analysis": "adi"}}, "settings": {}}]})).unwrap();
    assert_eq!(s.analyses()["analyses"].as_array().unwrap().len(), 3);
    s.change(&json!({"remove": 1})).unwrap();
    let ids: Vec<String> = (s.analyses()["analyses"].as_array().unwrap().iter())
        .map(|a| a["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, ["wire"], "ADIv5 removed with what reads it");
    s.change(&json!({"add": [{"id": "bad", "decoder": "swd", "version": 1, "label": null, "inputs": {"SWCLK": "NOPE", "SWDIO": "SWDIO"}, "settings": {}}]})).unwrap();
    assert!(s.analyses()["refused"].is_string(), "refused, and says why");
    assert!(s.change(&json!({"remove": 9})).is_err());
}

/// SWD's analyses with the ids the decoders' expected output gives them.
const SWD_AS_EXPECTED: &str = r#"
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

/// How many items analysis `id` decodes in case `case`, as the decoders' committed expected
/// output counts them from a pass over the whole recording.
fn expected_items(case: &str, id: &str) -> usize {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../decoders/tests/expected");
    let head = format!("case {case} analysis {id}");
    for e in std::fs::read_dir(dir).unwrap() {
        let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
        let mut lines = text.lines().skip_while(|l| *l != head);
        if lines.next().is_some() {
            let items = lines.find_map(|l| l.strip_prefix("items ")).unwrap();
            return items.split(' ').next().unwrap().parse().unwrap();
        }
    }
    panic!("no expected output for {head}");
}

#[test]
fn windows_across_a_recording_derive_from_its_record_what_a_pass_decodes() {
    for (path, case, recipe) in [
        (
            "web/fixtures/identify-swd.tickwave",
            "identify-swd",
            SWD_AS_EXPECTED,
        ),
        ("testdata/decoders/jtag-dap.tickwave", "jtag-dap", JTAG),
        ("testdata/decoders/cjtag.tickwave", "cjtag", CJTAG),
    ] {
        let bytes = recorded(&file(path), recipe);
        let length = Recording::open(Arc::new(bytes.clone()), Cache::new(1 << 20))
            .unwrap()
            .length();
        let (_, held) = served(bytes);
        let mut s = Session::bind(held, &tables(recipe), vec![]).unwrap();
        let a = s.analyses();
        let analyses = a["analyses"].as_array().unwrap();
        let mut counted = vec![0; analyses.len()];
        // In pieces short enough that none is too far from a checkpoint to derive, each over
        // enough points to list its items.
        let pieces = 64;
        for p in 0..pieces {
            let (from, to) = (length * p / pieces, length * (p + 1) / pieces);
            s.window(&window(from, to, 2000.0)).unwrap();
            for lane in settled_answer(&mut s) {
                let k = lane["analysis"].as_u64().unwrap() as usize;
                assert_eq!(lane["skipped"], false, "{case} {k} at {from}");
                assert_eq!(lane["provisional"], false, "{case} {k} at {from}");
                // The record's overview answers a piece only where nothing starts in it.
                let Some(items) = lane["items"].as_array() else {
                    let counts = lane["density"]["counts"].as_array().unwrap();
                    assert!(counts.iter().all(|c| c == 0), "{case} {k} at {from}");
                    continue;
                };
                let starts = (items.iter())
                    .map(|i| i["start"].as_f64().unwrap())
                    .filter(|&t| from as f64 <= t && t < to as f64);
                counted[k] += starts.count();
            }
        }
        for (k, analysis) in analyses.iter().enumerate() {
            let id = analysis["id"].as_str().unwrap();
            assert_eq!(analysis["held"], true, "{case} {id}: from the record");
            assert_eq!(counted[k], expected_items(case, id), "{case} {id}");
        }
    }
}

/// Holds what round one of an open fetches, the magic and the last 32 KiB, then each round
/// `open_ranges` asks for until it asks for none; the rounds after the first.
fn opened(held: &Arc<Held>, bytes: &[u8]) -> Vec<Vec<(u64, u32)>> {
    let tail = bytes.len().saturating_sub(32 << 10);
    held.add(0, bytes[..12].to_vec());
    held.add(tail as u64, bytes[tail..].to_vec());
    let mut rounds = vec![];
    loop {
        let round = open_ranges(held).unwrap();
        if round.is_empty() {
            return rounds;
        }
        for &(o, l) in &round {
            held.add(o, bytes[o as usize..o as usize + l as usize].to_vec());
        }
        rounds.push(round);
        assert!(rounds.len() < 4, "{rounds:?}");
    }
}

#[test]
fn the_open_fetches_the_tail_then_the_records_head_and_binding_reads_no_more() {
    let bytes = synthetic_recorded();
    let place = (Recording::open(Arc::new(bytes.clone()), Cache::new(1 << 20)).unwrap())
        .decode_place()
        .unwrap()
        .unwrap();
    assert!(
        place.offset + place.head < (bytes.len() - (32 << 10)) as u64,
        "the record's head lies before the tail"
    );
    let (served, held) = served(bytes);
    let rounds = opened(&held, &served.bytes);
    assert_eq!(rounds, [[(place.offset, place.head as u32)]]);
    Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
    assert_eq!(
        served.count.load(Ordering::Relaxed),
        0,
        "binding read nothing past the two rounds, though its pass is held: {:?}",
        served.reads.lock().unwrap()
    );
}

/// Fetches window `w`'s plan into `held` round by round until it is ready; the bytes fetched,
/// and the rounds that took.
fn fetch_plan(s: &Session, held: &Held, bytes: &[u8], w: &Window) -> (u64, usize) {
    let mut fetched = 0;
    for round in 1..10 {
        let plan = s.plan(w).unwrap();
        let ranges = plan["ranges"].as_array().unwrap();
        for pair in ranges.windows(2) {
            let (a, n, b) = (
                pair[0][0].as_u64(),
                pair[0][1].as_u64(),
                pair[1][0].as_u64(),
            );
            assert!(
                a.unwrap() + n.unwrap() < b.unwrap(),
                "joined where they touch: {plan}"
            );
        }
        for r in ranges {
            let (o, l) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap());
            held.add(o, bytes[o as usize..(o + l) as usize].to_vec());
            fetched += l;
        }
        if plan["ready"] == true {
            return (fetched, round);
        }
    }
    panic!("the plan never got ready");
}

#[test]
fn a_windows_plan_is_every_byte_its_derive_reads_and_few_of_the_files() {
    let bytes = synthetic_recorded();
    let derive = |w: &Window, plan: bool| {
        let (served, held) = served(bytes.clone());
        opened(&held, &bytes);
        let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
        let (planned, rounds) = if plan {
            fetch_plan(&s, &held, &bytes, w)
        } else {
            (0, 2)
        };
        // Both channels' index pages in one round, then the frame and the blocks.
        assert_eq!(rounds, 2);
        s.window(w).unwrap();
        let a = settled_answer(&mut s);
        assert!(!a[0]["items"].as_array().unwrap().is_empty());
        let reads = served.reads.lock().unwrap().clone();
        (planned, reads)
    };
    let middle = window(MIDDLE.start, MIDDLE.end, 1200.0);
    let (_, unplanned) = derive(&middle, false);
    assert!(
        !unplanned.is_empty(),
        "a derive reads what isn't fetched ahead"
    );
    let (planned, reads) = derive(&middle, true);
    assert_eq!(reads, [], "the derive read only what its plan fetched");
    assert!(
        planned > 0 && planned < bytes.len() as u64 / 8,
        "{planned} of {}",
        bytes.len()
    );
    // Windows ending anywhere among the blocks, some close before one's end.
    for k in 1..24 {
        let at = 1_900_017 * k;
        let (_, reads) = derive(&window(at, at + 100_000, 1200.0), true);
        assert_eq!(
            reads,
            [],
            "the derive at {at} read only what its plan fetched"
        );
    }
}

#[test]
fn an_alias_waits_then_resolves_current_and_one_to_nothing_missing() {
    let bytes = recorded(&file("web/fixtures/identify-swd.tickwave"), SWD);
    let cited = {
        let (_, held) = served(bytes.clone());
        let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
        s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
        let a = settled_answer(&mut s);
        let item = &a[0]["items"][0];
        let key: Key = serde_json::from_value(item["key"].clone()).unwrap();
        s.select(0, key)["citation"].as_str().unwrap().to_owned()
    };
    let (_, held) = served(bytes);
    let aliases = vec![alias(0, &cited), alias(1, "wire/transfer/1")];
    let mut s = Session::bind(held, &tables(SWD), aliases).unwrap();
    assert_eq!(s.aliases()["markers"][0]["look"], "pending");
    settle(&mut s, |s| {
        let a = s.aliases();
        (a["markers"].as_array().unwrap().iter()).all(|m| m["look"] != "pending")
    });
    let a = s.aliases();
    assert_eq!(a["markers"][0]["look"], "current", "{a}");
    assert_eq!(a["markers"][1]["look"], "missing", "{a}");
    assert_eq!(a["lines"].as_array().unwrap().len(), 2);
}

#[test]
fn a_read_that_fails_comes_back_as_an_error() {
    let (served, held) = served(synthetic_recorded());
    served.fail.store(true, Ordering::Relaxed);
    let e = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).err();
    assert!(e.unwrap().contains("503"));
    served.fail.store(false, Ordering::Relaxed);
    let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
    served.fail.store(true, Ordering::Relaxed);
    s.window(&window(MIDDLE.start, MIDDLE.end, 1200.0)).unwrap();
    let mut stepped = Ok(json!(null));
    for _ in 0..10_000 {
        stepped = s.step(&mut || true);
        if stepped.is_err() {
            break;
        }
    }
    let e = stepped.unwrap_err();
    assert!(e.contains("503"), "{e}");
}

#[test]
fn a_whole_file_serves_a_session_with_no_reads() {
    let bytes = synthetic_recorded();
    let (served, held) = served(bytes.clone());
    held.whole(bytes);
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    s.window(&window(MIDDLE.start, MIDDLE.end, 1200.0)).unwrap();
    assert!(
        !settled_answer(&mut s)[0]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(served.count.load(Ordering::Relaxed), 0);
}

#[test]
fn the_records_head_and_frames_stay_held_past_the_bound_as_the_rest_goes() {
    let bytes = synthetic_recorded();
    let place = (Recording::open(Arc::new(bytes.clone()), Cache::new(1 << 20)).unwrap())
        .decode_place()
        .unwrap()
        .unwrap();
    let record = place.offset..place.offset + place.length;
    let s = Arc::new(Served {
        bytes: bytes.clone(),
        reads: Mutex::default(),
        fail: Arc::default(),
        count: AtomicU64::new(0),
    });
    // Room for two or three blocks besides the record; binding reads through it.
    let held = Arc::new(Held::new(
        bytes.len() as u64,
        Box::new(Reader(Arc::clone(&s))),
        8 << 10,
    ));
    let mut session = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
    let w = window(MIDDLE.start, MIDDLE.end, 1200.0);
    let (mut frames, mut blocks) = (vec![], vec![]);
    loop {
        let plan = session.plan(&w).unwrap();
        for r in plan["ranges"].as_array().unwrap() {
            let (o, l) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap());
            held.add(o, bytes[o as usize..(o + l) as usize].to_vec());
            if record.contains(&o) {
                frames.push((o, l))
            } else {
                blocks.push((o, l))
            }
        }
        if plan["ready"] == true {
            break;
        }
    }
    assert!(
        !frames.is_empty() && !blocks.is_empty(),
        "the window's frame and blocks"
    );
    session.window(&w).unwrap();
    settled_answer(&mut session);
    // Windows across the recording, narrow enough to derive, whose blocks hold several times
    // the bound.
    for k in 0..117 {
        session
            .window(&window(k * 400_000, (k + 1) * 400_000, 1200.0))
            .unwrap();
        settled_answer(&mut session);
    }
    assert!(held.fetched().1 > 3 * (8 << 10), "{:?}", held.fetched());
    assert!(
        blocks.iter().any(|&(o, l)| !held.holds(o, l)),
        "the window's blocks let go"
    );
    assert!(held.holds(place.offset, place.head), "the head");
    for (o, l) in frames {
        assert!(held.holds(o, l), "the frame at {o}");
    }
}

#[test]
fn a_window_says_it_is_deriving_until_its_chain_has_derived_it() {
    let bytes = synthetic_recorded();
    let w = window(MIDDLE.start, MIDDLE.end, 1200.0);
    let keys = |a: &[Value]| -> Vec<Value> {
        (a[0]["items"].as_array().unwrap().iter())
            .map(|i| i["key"].clone())
            .collect()
    };
    let (_, held) = served(bytes.clone());
    let mut whole = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    whole.window(&w).unwrap();
    while whole.step(&mut || true).unwrap()["ran"] == true {}
    let expected = keys(whole.answer().as_array().unwrap());
    // A host step a slice, as a worker's slices are when a derive outlasts one.
    let (_, held) = served(bytes);
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    s.window(&w).unwrap();
    let mut slices = 0;
    while s.deriving() {
        s.step(&mut || false).unwrap();
        slices += 1;
        assert!(slices < 1_000_000);
    }
    assert!(slices > 1, "{slices} slices");
    assert!(!expected.is_empty());
    assert_eq!(keys(s.answer().as_array().unwrap()), expected);
}

#[test]
fn a_window_before_the_records_first_checkpoint_plans_from_the_chains_start() {
    use escapement_tickwave_present::decoding::Record;
    // Checkpoints every 2^18 units of work: the first comes well into the recording.
    let bytes = recorded_every(&synthetic(2000, true), SYNTHETIC, 1 << 18);
    let w = window(10_000_000, 10_100_000, 1200.0);
    let derive = |plan: bool| {
        let (served, held) = served(bytes.clone());
        opened(&held, &bytes);
        let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
        let r = s.running();
        let Record::Read { reading, .. } = &r.record else {
            panic!("the record reads");
        };
        let first = reading.checkpoints(r.lanes[0].id).unwrap()[0]
            .entry
            .consumed;
        let blocks = r.recording.block_ranges(0, 0, w.start).unwrap().len();
        // The window and its width either side lie after the recording's start, before the
        // first checkpoint, and past the first of several blocks.
        let wide = w.start - (w.end - w.start);
        assert!(
            0 < wide && w.end + (w.end - w.start) < first,
            "first at {first}"
        );
        assert!(blocks > 1, "{blocks} blocks before the window");
        if plan {
            fetch_plan(&s, &held, &bytes, &w);
        }
        s.window(&w).unwrap();
        let a = settled_answer(&mut s);
        assert!(!a[0]["items"].as_array().unwrap().is_empty());
        assert_eq!(a[0]["provisional"], false, "from the record");
        served.reads.lock().unwrap().clone()
    };
    assert!(
        !derive(false).is_empty(),
        "a derive reads what isn't fetched ahead"
    );
    assert_eq!(
        derive(true),
        [],
        "the derive read only what its plan fetched"
    );
}

#[test]
fn each_analysis_says_where_its_result_comes_from_and_the_view_where_the_record_falls_short() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let a = s.analyses();
    assert_eq!(a["analyses"][0]["from"], "record");
    assert_eq!(a["analyses"][0]["why"], Value::Null);
    assert_eq!(s.record_line(), Value::Null);

    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let a = s.analyses();
    assert_eq!(a["analyses"][1]["from"], "pass");
    assert_eq!(a["analyses"][1]["why"], "decode record: none");
    let line = s.record_line();
    assert!(
        line.as_str()
            .unwrap()
            .starts_with("decode record: none; decoding, "),
        "{line}"
    );
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    settle(&mut s, |s| s.progress()[0]["finished"] != Value::Null);
    settle(&mut s, |s| s.progress()[1]["finished"] != Value::Null);
    assert_eq!(s.record_line(), "decode record: none; decoded");
}

#[test]
fn a_citation_finds_its_item_with_its_span_or_says_why_not() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
    settle(&mut s, |s| {
        s.list(0, &[], false, 0..1, None)["reading"] == false
    });
    let items = a[0]["items"].as_array().unwrap();
    // A transfer with one before and after it in the window.
    let middle = &items[items.len() / 2];
    let key: Key = serde_json::from_value(middle["key"].clone()).unwrap();
    let sel = s.select(0, key);
    let citation = sel["citation"].as_str().unwrap().to_owned();
    assert_eq!(
        (sel["start"].as_f64(), sel["end"].as_f64()),
        (middle["start"].as_f64(), middle["end"].as_f64())
    );
    for near in ["previous", "next"] {
        let at = &sel[near];
        assert_eq!(at["analysis"], 0, "{sel}");
        assert!(
            at["start"].as_f64().unwrap() < at["end"].as_f64().unwrap(),
            "{sel}"
        );
        let other = s.select(0, serde_json::from_value(at["key"].clone()).unwrap());
        assert_eq!(other["start"], at["start"], "{near}");
    }
    assert!(sel["previous"]["end"].as_f64() <= sel["start"].as_f64());
    assert!(sel["next"]["start"].as_f64() >= sel["end"].as_f64());

    let found = s.cite(&citation);
    assert_eq!(found["analysis"], 0);
    assert_eq!(found["key"], sel["key"]);
    assert_eq!(found["anchor"].as_f64(), Some(key.anchor as f64));
    assert_eq!(found["selected"]["citation"], citation.as_str());
    assert_eq!(found["why"], Value::Null);

    let unbound = s.cite("nowire/transfer/1");
    assert_eq!(unbound["analysis"], Value::Null);
    let why = unbound["why"].as_str().unwrap();
    assert!(
        why.starts_with("nowire/transfer/1: ") && why.contains("isn't decoded"),
        "{why}"
    );
    assert!(
        s.cite("wire/nokind/1")["why"]
            .as_str()
            .unwrap()
            .contains("has no kind")
    );
    let missing = s.cite("wire/transfer/1");
    assert_eq!(missing["analysis"], 0);
    assert_eq!(missing["selected"], Value::Null);
    assert!(
        missing["why"].as_str().unwrap().contains("missing"),
        "{missing}"
    );
}

/// The citations of a transfer and of a part of it, from the SWD fixture's first read.
fn read_citations() -> (String, String) {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
    let items = a[0]["items"].as_array().unwrap();
    let cite = |i: &Value| {
        let key: Key = serde_json::from_value(i["key"].clone()).unwrap();
        s.select(0, key)["citation"].as_str().unwrap().to_owned()
    };
    let transfer = items
        .iter()
        .find(|i| !i["parts"].as_array().unwrap().is_empty())
        .unwrap();
    let part = items
        .iter()
        .find(|i| i["parts"].as_array().unwrap().is_empty())
        .unwrap();
    (cite(transfer), cite(part))
}

/// Without a record, from the whole recording, where the pass keeps no items: a citation answers
/// the window to show, narrower and round its anchor; shown and decoded, the item is there. One
/// whose anchor holds no item says missing there too.
#[test]
fn a_citation_the_window_doesnt_decode_answers_the_window_that_does() {
    let length = 523_583_100;
    let (transfer, part) = read_citations();
    for citation in [transfer.as_str(), part.as_str(), "wire/transfer/2"] {
        // Afresh: a chain derived for the last one would hold this one's item.
        let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
        let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
        s.window(&window(0, length, 1000.0)).unwrap();
        settle(&mut s, |s| s.progress()[1]["finished"] != Value::Null);
        let c = s.cite(citation);
        assert_eq!(
            c["selected"],
            Value::Null,
            "{citation}: the pass keeps none"
        );
        let w = c["window"].as_array().unwrap();
        let (a, b) = (w[0].as_f64().unwrap() as i64, w[1].as_f64().unwrap() as i64);
        let anchor = c["anchor"].as_f64().unwrap() as i64;
        // Narrower than the whole where its items crowd; near the start, where they are few, a
        // quarter of it derives.
        assert!(
            b - a <= length / 4 && a <= anchor && anchor < b,
            "{citation}: {a}..{b}"
        );
        s.window(&window(a, b, 1000.0)).unwrap();
        settled_answer(&mut s);
        let again = s.cite(citation);
        if citation == "wire/transfer/2" {
            assert_eq!(again["selected"], Value::Null);
            assert!(
                again["why"].as_str().unwrap().contains("missing"),
                "{again}"
            );
        } else {
            assert_eq!(again["selected"]["citation"], citation, "{again}");
            assert_eq!(again["window"], Value::Null);
        }
    }
}

/// The line's progress is the least of the passes': a clock on SWCLK runs its own pass beside
/// SWD's, and the two are apart at some step.
#[test]
fn the_record_lines_progress_is_the_least_of_the_passes() {
    const BOTH: &str = r#"
[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "SWCLK" }
"#;
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(BOTH), vec![]).unwrap();
    let length = s.running().recording.length() as f64;
    let (mut apart, mut seen) = (false, 0);
    for _ in 0..100_000 {
        let p = s.progress();
        let shares: Vec<f64> = (p.as_array().unwrap().iter())
            .filter(|x| x["finished"].is_null())
            .map(|x| {
                x["settled"]
                    .as_f64()
                    // Null before the pass has settled anything.
                    .map_or(0.0, |t| t.clamp(0.0, length) / length)
            })
            .map(|share| (share * 100.0).floor())
            .collect();
        let line = s.record_line();
        let line = line.as_str().unwrap();
        if shares.is_empty() {
            assert_eq!(line, "decode record: none; decoded");
            break;
        }
        let least = shares.iter().copied().fold(f64::INFINITY, f64::min);
        assert_eq!(
            line,
            format!("decode record: none; decoding, {least:.0} %"),
            "{p}"
        );
        apart |= shares.iter().any(|&x| x != least);
        seen += 1;
        if s.step(&mut || false).unwrap()["ran"] == false {
            break;
        }
    }
    assert!(apart, "the passes were never apart, over {seen} steps");
}

/// A record read that doesn't give an analysis names it in the line: a clock the record never
/// held, beside the SWD it holds.
#[test]
fn a_record_that_doesnt_hold_an_analysis_names_it_in_the_line() {
    let with_clock = format!(
        "{SWD}\n[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = {{ clock = \"SWCLK\" }}\n"
    );
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let s = Session::bind(held, &tables(&with_clock), vec![]).unwrap();
    assert_eq!(s.analyses()["record"], "read");
    let line = s.record_line();
    assert!(
        line.as_str().unwrap().starts_with("Clock: decode record: "),
        "{line}"
    );
}

/// `SWD`'s tables with SWD's turnaround set to `t`.
fn turnaround(t: u32) -> String {
    with_turnaround(SWD, t)
}

/// `recipe`'s tables with SWD's turnaround set to `t`.
fn with_turnaround(recipe: &str, t: u32) -> String {
    recipe.replace(
        "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n",
        &format!("inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\nsettings = {{ turnaround = {t} }}\n"),
    )
}

/// The first read's transfer's citation, on the SWD fixture.
fn first_read() -> String {
    read_citations().0
}

/// Each alias as a lane draws it: pending as bound, then the cited transfer current with its
/// item's span and joined label, and one citing nothing missing at its anchor.
#[test]
fn each_alias_answers_its_annotation_in_each_state() {
    let cited = first_read();
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let aliases = vec![alias(0, &cited), alias(1, "wire/transfer/1")];
    let mut s = Session::bind(held, &tables(SWD), aliases).unwrap();
    let a = s.aliases();
    let looks = |a: &Value| {
        (a["annotations"].as_array().unwrap().iter())
            .map(|x| x["look"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(looks(&a), ["pending", "pending"]);
    settle(&mut s, |s| {
        looks(&s.aliases()) != ["pending", "pending"]
            && !looks(&s.aliases()).contains(&json!("pending"))
    });
    let a = s.aliases();
    assert_eq!(looks(&a), ["current", "missing"], "{a}");
    let [current, missing] = [&a["annotations"][0], &a["annotations"][1]];
    assert_eq!(current["annotation"]["id"], "cited-0");
    assert_eq!(current["annotation"]["ref"], cited.as_str());
    assert!(current["annotation"]["end"].as_i64() > current["annotation"]["start"].as_i64());
    assert!(
        current["annotation"]["label"]
            .as_str()
            .unwrap()
            .starts_with("cited: ")
    );
    let anchor: i64 = cited.rsplit('/').next().unwrap().parse().unwrap();
    assert_eq!(current["anchor"].as_f64(), Some(anchor as f64));
    assert_eq!(
        (
            missing["annotation"]["start"].as_i64(),
            &missing["annotation"]["end"]
        ),
        (Some(1), &Value::Null)
    );
    assert_eq!(missing["annotation"]["label"], "cited");
    assert_eq!(missing["annotation"]["kind"], "transfer");
    assert!(missing["state"].as_str().unwrap().starts_with("missing, "));
    assert_eq!(
        (current["place"].as_u64(), missing["place"].as_u64()),
        (Some(0), Some(1))
    );
}

/// The recipe as TOML, its settings changed and set back: the alias's chain differs from the
/// recording's, then doesn't; an analysis added or left out is refused, the recipe as it was.
#[test]
fn a_recipe_sets_settings_and_refuses_analyses_added_or_left_out() {
    let cited = first_read();
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![alias(0, &cited)]).unwrap();
    let text = s.recipe_text();
    assert!(
        text.starts_with("[[decode]]\nid = \"wire\"\ndecoder = \"swd\"\nversion = 1\n")
            && text.contains("id = \"adi\""),
        "in the sidecar's order: {text}"
    );
    assert_eq!(s.alias_state("cited-0")["differs"], false);
    s.set_recipe(&turnaround(2)).unwrap();
    assert!(
        s.recipe_text().contains("turnaround = 2"),
        "{}",
        s.recipe_text()
    );
    assert_eq!(s.alias_state("cited-0")["differs"], true);
    let added = format!(
        "{SWD}\n[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = {{ clock = \"SWCLK\" }}\n"
    );
    let why = s.set_recipe(&added).unwrap_err();
    assert!(why.contains("add an analysis, clock"), "{why}");
    let left_out = SWD
        .split("\n[[decode]]\nid = \"adi\"")
        .next()
        .unwrap()
        .to_owned();
    let why = s.set_recipe(&left_out).unwrap_err();
    assert!(why.contains("leave out an analysis, adi"), "{why}");
    assert!(s.recipe_text().contains("turnaround = 2"), "as it was");
    s.set_recipe(&text).unwrap();
    assert_eq!(s.alias_state("cited-0")["differs"], false);
    assert!(!s.recipe_text().contains("turnaround"));
}

/// The reference's control: the cited chain on the recording's settings, the reader's kept, then
/// back on the reader's.
#[test]
fn a_chain_takes_the_recordings_settings_and_the_readers_back() {
    let cited = first_read();
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![alias(0, &cited)]).unwrap();
    s.set_recipe(&turnaround(2)).unwrap();
    s.use_recording("cited-0", true).unwrap();
    let state = s.alias_state("cited-0");
    assert_eq!(
        (state["differs"].clone(), state["mine"].clone()),
        (json!(false), json!(true))
    );
    assert!(!s.recipe_text().contains("turnaround"));
    settle(&mut s, |s| s.alias_state("cited-0")["look"] == "current");
    assert!(
        s.alias_state("cited-0")["line"]
            .as_str()
            .unwrap()
            .starts_with("current: cited: ")
    );
    s.use_recording("cited-0", false).unwrap();
    let state = s.alias_state("cited-0");
    assert_eq!(
        (state["differs"].clone(), state["mine"].clone()),
        (json!(true), json!(false))
    );
    assert!(s.recipe_text().contains("turnaround = 2"));
    assert_eq!(s.alias_state("nothing"), Value::Null);
}

/// A setting that changes how SWD reads the wire leaves a transfer's data missing at its anchor:
/// the synthetic SWD has no line reset to set its turnaround back. Set back, the record gives it
/// again, current with no pass.
#[test]
fn a_setting_changed_and_set_back_takes_an_alias_missing_and_current_again() {
    let (_, held) = served(synthetic_recorded());
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    s.window(&window(20_000_000, 20_060_000, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
    // A transfer's data: with two cycles of turnaround, data starts a cycle later.
    let cited = (a[0]["items"].as_array().unwrap().iter())
        .map(|i| {
            let key: Key = serde_json::from_value(i["key"].clone()).unwrap();
            s.select(0, key)["citation"].as_str().unwrap().to_owned()
        })
        .find(|c| c.starts_with("wire/data/"))
        .unwrap();
    let (_, held) = served(synthetic_recorded());
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![alias(0, &cited)]).unwrap();
    let look = |s: &Session| s.alias_state("cited-0")["look"].clone();
    settle(&mut s, |s| look(s) == "current");
    let text = s.recipe_text();
    s.set_recipe(&with_turnaround(SYNTHETIC, 2)).unwrap();
    assert_eq!(
        s.alias_state("cited-0")["differs"],
        true,
        "{}",
        s.recipe_text()
    );
    assert_eq!(look(&s), "pending");
    settle(&mut s, |s| look(s) != "pending");
    assert_eq!(look(&s), "missing", "{}", s.alias_state("cited-0"));
    s.set_recipe(&text).unwrap();
    settle(&mut s, |s| look(s) != "pending");
    assert_eq!(look(&s), "current");
    assert_eq!(s.analyses()["analyses"][0]["from"], "record");
}

/// A change answers the window asked last, which the view shows, with no window asked again:
/// decoded on the changed settings, then from the record once set back.
#[test]
fn a_change_answers_the_window_asked_last() {
    let (_, held) = served(synthetic_recorded());
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    s.window(&window(20_000_000, 20_060_000, 1200.0)).unwrap();
    let labels = |a: &[Value]| -> Vec<String> {
        (a[0]["items"].as_array().unwrap().iter())
            .map(|i| i["labels"].to_string())
            .collect()
    };
    let recorded = labels(&settled_answer(&mut s));
    assert!(!recorded.is_empty());
    let text = s.recipe_text();
    s.set_recipe(&with_turnaround(SYNTHETIC, 2)).unwrap();
    let changed = labels(&settled_answer(&mut s));
    assert!(!changed.is_empty(), "decoded again");
    assert_ne!(changed, recorded, "on the changed settings");
    s.set_recipe(&text).unwrap();
    assert_eq!(labels(&settled_answer(&mut s)), recorded);
    assert_eq!(s.analyses()["analyses"][0]["from"], "record");
}

/// ADIv5's table, as `SWD` gives its inputs.
const ADI_INPUTS: &str = "inputs = { transfers = { analysis = \"wire\" } }\n";

/// `recipe`'s tables with ADIv5's IDRs set to `idr`.
fn with_idr(recipe: &str, idr: &str) -> String {
    recipe.replace(
        ADI_INPUTS,
        &format!("{ADI_INPUTS}settings = {{ idr = [{idr}] }}\n"),
    )
}

/// The first read's ADIv5 access's citation, on the SWD fixture: it reads that read's transfer.
fn first_access() -> String {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
    let item = &a[1]["items"].as_array().unwrap()[0];
    let key: Key = serde_json::from_value(item["key"].clone()).unwrap();
    let cited = s.select(1, key)["citation"].as_str().unwrap().to_owned();
    assert!(cited.starts_with("adi/"), "{cited}");
    cited
}

/// What an alias's line and control look at is the analysis it cites and those it reads, down to
/// the wire. ADIv5's setting changed leaves an alias of an SWD transfer as it was, and its control
/// leaves ADIv5's setting be; SWD's changed reaches an alias of an ADIv5 access, which reads SWD's
/// transfers. Each alias says which analysis it cites, none where it names none bound.
#[test]
fn an_alias_looks_at_the_analysis_it_cites_and_those_it_reads() {
    let (transfer, access) = (first_read(), first_access());
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let aliases = vec![
        alias(0, &transfer),
        alias(1, &access),
        alias(2, "nope/transfer/1"),
    ];
    let mut s = Session::bind(held, &tables(SWD), aliases).unwrap();
    let cited: Vec<Value> = (s.aliases()["annotations"].as_array().unwrap().iter())
        .map(|a| a["analysis"].clone())
        .collect();
    assert_eq!(cited, [json!(0), json!(1), Value::Null]);
    let differs = |s: &Session| {
        ["cited-0", "cited-1"].map(|id| s.alias_state(id)["differs"].as_bool().unwrap())
    };
    s.set_recipe(&with_idr(SWD, "0x24770011")).unwrap();
    assert_eq!(
        differs(&s),
        [false, true],
        "ADIv5's setting: the access's, not the transfer's"
    );
    s.use_recording("cited-0", true).unwrap();
    assert!(
        s.recipe_text().contains("idr"),
        "the transfer's control leaves ADIv5's setting: {}",
        s.recipe_text()
    );
    s.use_recording("cited-0", false).unwrap();
    s.use_recording("cited-1", true).unwrap();
    assert!(
        !s.recipe_text().contains("idr"),
        "the access's takes the recording's"
    );
    s.use_recording("cited-1", false).unwrap();
    assert!(s.recipe_text().contains("idr"), "and back");
    s.set_recipe(&turnaround(2)).unwrap();
    assert_eq!(differs(&s), [true, true], "SWD's setting: both");
    s.use_recording("cited-1", true).unwrap();
    assert_eq!(
        differs(&s),
        [false, false],
        "the access's control takes SWD's back too"
    );
}

/// Tables that give an analysis another decoder, version or inputs are refused, and so are
/// settings a decoder refuses, though another analysis's settings before them are fine: the
/// decode is left as it was.
#[test]
fn a_recipe_refused_changes_nothing() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let text = s.recipe_text();
    let swapped = SWD.replace(
        "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }",
        "inputs = { SWCLK = \"SWDIO\", SWDIO = \"SWCLK\" }",
    );
    let newer = SWD.replacen("version = 1", "version = 2", 1);
    for other in [swapped, newer] {
        let why = s.set_recipe(&other).unwrap_err();
        assert_eq!(
            why,
            "wire takes another decoder or other inputs; only settings change here"
        );
    }
    // SWD's turnaround comes first and is fine; an IDR past 32 bits isn't one.
    let why = (s.set_recipe(&with_idr(&turnaround(2), "4294967296"))).unwrap_err();
    assert_eq!(s.recipe_text(), text, "nothing made");
    assert_eq!(s.analyses()["analyses"][0]["from"], "record");
    assert!(why.starts_with("adi: "), "{why}");
}
