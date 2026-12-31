//! The decode worker's session, natively, over tickwave's own SWD capture and the decoders'
//! synthetic JTAG and cJTAG recordings, each with a decode record written in as `tickwave decode
//! --record` writes it: binding, the open's two rounds, a window's plan and answer, the panel's
//! queries, a reader's changes, aliases, and a read that fails.

use escapement_tickwave_decode::recipe::{self, Entry, Recipe, Registry};
use escapement_tickwave_decode::record::{self, Options};
use escapement_tickwave_decode::{
    Bound, Cut, Definition, Factory, FieldDecl, FieldId, FieldType, KindDecl, KindId, Notation,
    Out, Refusal, Schema, Setting, Stop, Tick, Val, Wire, WireDecoder,
};
use escapement_tickwave_decode_wasm::bytes::{Fetch, Held};
use escapement_tickwave_decode_wasm::session::list::{Ask, Near, Shows};
use escapement_tickwave_decode_wasm::session::{
    BindWith, Columns, Key, Narrowed, Placed, Session, Shaped, Window, open_ranges,
};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_present::decoding::Record;
use escapement_tickwave_present::decoding::SearchFor::{self, Errors, Find};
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
    synthetic_quiet(reads, spread, PERIOD)
}

/// `synthetic`, its channels quiet for `quiet` ticks after their last edge.
fn synthetic_quiet(reads: u32, spread: bool, quiet: i64) -> Vec<u8> {
    recorded_bits(&swd_bits(reads).0, spread, quiet)
}

fn recorded_bits(bits: &[bool], spread: bool, quiet: i64) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |n: &str| {
        DeclaredChannel::new(n.into(), DeclaredKind::digital(false))
            .with_source_name(n.to_lowercase())
    };
    let d = Declaration::new(
        timebase,
        vec![digital("SWCLK"), digital("SWDIO")],
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let o = WriteOptions::default()
        .with_level(3)
        .with_block_bytes(4 << 10)
        .with_promise_with_items(spread);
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
    for &b in bits {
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
    let end = at + quiet;
    file.extend(wr.take_output());
    file.extend(&wr.finish(end, &[end; 2], Finish::default()).unwrap().tail);
    file
}

/// `synthetic(2000, false)`, about 48 ms, with its decode record written in at checkpoints every 2^7
/// units of work: a record long enough that its head lies before the tail an open reads first.
fn synthetic_recorded() -> Vec<u8> {
    static FILE: OnceLock<Vec<u8>> = OnceLock::new();
    (FILE.get_or_init(|| recorded_every(&synthetic(2000, false), SYNTHETIC, 1 << 7))).clone()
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

/// What a list of analysis `a` asks for in `of`, its kinds `hidden` left out, ten rows of it in
/// sight.
fn listing(a: usize, hidden: &[u16], of: std::ops::Range<i64>, near: Near) -> Ask {
    Ask {
        analysis: a,
        shows: Shows::But(hidden.to_vec()),
        of: (of.start, of.end),
        near,
        seen: 10,
    }
}

/// Has the search that `plan` is for read what was fetched for it; where that ends.
fn read_on(s: &mut Session, plan: &Value) -> f64 {
    let of = &plan["of"];
    let to = of["to"].as_f64().expect("a piece to read");
    let analysis = of["analysis"].as_u64().unwrap() as usize;
    s.search_on(of["search"].as_u64().unwrap(), analysis, to as i64);
    to
}

/// Has `s` list as `ask` says, and the rows come; where the list then stands.
fn lists(s: &mut Session, ask: &Ask) -> Value {
    s.list_on(Some(ask)).unwrap();
    loop {
        let stepped = s.step(&mut || true).unwrap();
        let rests = stepped["ran"] == false && stepped["reading"] == false;
        if s.listing()["state"] == "listed" || rests && !s.search_waits() {
            return s.listing();
        }
        if s.search_waits() {
            let plan = s.search_plan().unwrap();
            read_on(s, &plan);
        }
    }
}

/// Every row of the part it has.
fn rows_there(s: &Session) -> Vec<Value> {
    let page = s.list(s.listing()["n"].as_u64().unwrap(), 0..usize::MAX, None);
    page["rows"].as_array().unwrap().clone()
}

fn window(start: i64, end: i64, width: f32) -> Window {
    Window {
        start,
        end,
        width,
        columns: None,
        bit: None,
        drawn: true,
        around: None,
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

/// The forward pass reads each block once and keeps none in the cache of decoded blocks, so it
/// crowds no window's out; a window derived after it keeps its own there.
#[test]
fn a_pass_keeps_no_block_in_the_cache_and_a_window_keeps_its_own() {
    let cache = Cache::new(64 << 20);
    let (_, held) = served(synthetic(2000, false));
    let with = BindWith {
        cache: cache.clone(),
        ..BindWith::default()
    };
    let mut s = Session::bind_with(held, &tables(SWD), vec![], with).unwrap();
    settle(&mut s, |_| false);
    let passed = cache.bytes();
    s.window(&window(MIDDLE.start, MIDDLE.end, 1200.0)).unwrap();
    settled_answer(&mut s);
    let windowed = cache.bytes();
    assert!(
        windowed > passed,
        "the window's blocks kept: {passed} bytes after the pass, {windowed} after the window"
    );
}

#[test]
fn a_session_binds_a_sidecars_tables_and_says_what_each_analysis_is() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let a = s.analyses();
    let analyses = a["analyses"].as_array().unwrap();
    assert_eq!(analyses.len(), 2);
    assert_eq!(analyses[0]["id"], "wire");
    assert_eq!(analyses[0]["decoder"], "swd");
    assert_eq!(analyses[0]["bits"], json!([["bits", [0, 1, 2, 3, 4]]]));
    assert_eq!(analyses[1]["reads"], 0);
    assert_eq!(analyses[1]["bits"], json!([]));
    // ADIv5's one row takes two lanes, where two AP reads overlap.
    assert_eq!(analyses[1]["listed"], json!([[0, 2, null, null]]));
    assert_eq!(analyses[1]["lead"], 0);
    assert_eq!(analyses[0]["kindLanes"][0], analyses[0]["listed"][0][0]);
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

/// A recording of digital channels `names`, the kth with `edges[k]` edges, a period apart.
fn channels(names: &[&str], edges: &[i64]) -> Vec<u8> {
    split_channels(names, edges, i64::MAX)
}

fn split_channels(names: &[&str], edges: &[i64], every: i64) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |n: &&str| {
        DeclaredChannel::new((*n).into(), DeclaredKind::digital(false))
            .with_source_name(n.to_lowercase())
    };
    let d = Declaration::new(
        timebase,
        names.iter().map(digital).collect(),
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let mut wr = Writer::new(d, WriteOptions::default()).unwrap();
    let most = edges.iter().copied().max().unwrap_or(0);
    for k in 0..most {
        if k > 0 && k % every == 0 {
            wr.flush(k * PERIOD).unwrap();
        }
        for (c, &n) in edges.iter().enumerate() {
            if k < n {
                wr.edge(c, 10 + k * PERIOD).unwrap();
            }
        }
    }
    let end = (most + 1) * PERIOD;
    let mut file = wr.take_output();
    file.extend(
        &wr.finish(end, &vec![end; names.len()], Finish::default())
            .unwrap()
            .tail,
    );
    file
}

/// What the page says why an analysis may decode nothing from (web/src/elements/why-none.ts): each
/// port's channel by its recorded name, an analysis's input by its id, and each channel's edges.
/// SWD bound with SWDIO on SWCLK's channel, and ADIv5 reading it; SWD on a recording whose SWDIO
/// never changes.
#[test]
fn an_analysis_gives_the_page_its_ports_channels_and_their_edges() {
    const TWICE: &str = r#"
[[decode]]
id = "wire"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWCLK" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "wire" } }
"#;
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let s = Session::bind(held, &tables(TWICE), vec![]).unwrap();
    let a = s.analyses();
    let analyses = a["analyses"].as_array().unwrap();
    assert_eq!(
        analyses[0]["inputs"],
        json!([["SWCLK", "SWCLK"], ["SWDIO", "SWCLK"]])
    );
    assert_eq!(
        analyses[1]["inputs"],
        json!([["transfers", {"analysis": "wire"}]])
    );
    // A clock on SWCLK and nothing on SWDIO.
    let flat = channels(&["SWCLK", "SWDIO"], &[100, 0]);
    let (_, held) = served(flat);
    let s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    let a = s.analyses();
    assert_eq!(
        a["analyses"][0]["inputs"],
        json!([["SWCLK", "SWCLK"], ["SWDIO", "SWDIO"]])
    );
    assert_eq!(a["channels"], json!(["SWCLK", "SWDIO"]));
    assert_eq!(a["edges"], json!([100, 0]));
}

/// On channels named for no port, the Add list starts a wire decoder's clock on the channel with
/// clearly the most edges, and leaves its other ports for the reader; each channel's edges come
/// with the channels. Where two channels are close, it starts none.
#[test]
fn a_form_starts_the_clock_on_the_channel_with_clearly_the_most_edges() {
    let wire = |file: Vec<u8>, decoder: &str| {
        let (_, held) = served(file);
        let s = Session::bind(held, &[], vec![]).unwrap();
        let a = s.analyses();
        let table = (a["add"].as_array().unwrap().iter())
            .find(|w| w["tables"][0]["decoder"] == decoder)
            .map(|w| w["tables"][0]["inputs"].clone())
            .unwrap();
        (a["edges"].clone(), table)
    };
    let names = ["digital_3_0", "digital_3_1", "digital_3_2"];
    let (edges, swd) = wire(channels(&names, &[400, 60, 0]), "swd");
    assert_eq!(edges, json!([400, 60, 0]));
    assert_eq!(swd, json!({"SWCLK": "digital_3_0"}));
    let (_, jtag) = wire(channels(&names, &[60, 0, 400]), "jtag");
    assert_eq!(jtag, json!({"TCK": "digital_3_2"}));
    // 400 against 300: not clearly the clock.
    let (_, close) = wire(channels(&names, &[400, 300, 0]), "swd");
    assert_eq!(close, json!({}));
}

/// A crowded window over ADIv5's accesses, from a record, answers each of its rows by the lanes
/// `Schema::layout` gives the row: its first lane and how many it takes, two for ADIv5's one row,
/// as its AP reads declare.
#[test]
fn a_crowded_window_answers_each_row_by_its_lanes_in_the_layout() {
    let file = synthetic(2000, false);
    let length = Recording::open(Arc::new(file.clone()), Cache::new(64 << 20))
        .unwrap()
        .length();
    let (_, held) = served(recorded(&file, SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&Window {
        start: 0,
        end: length,
        width: 400.0,
        columns: Some(Columns {
            x0: 0.0,
            per: length as f64 / 400.0,
            count: 400,
        }),
        bit: None,
        drawn: true,
        around: None,
    })
    .unwrap();
    let a = settled_answer(&mut s);
    assert_eq!(a[1]["analysis"], 1, "ADIv5's");
    let schema = &escapement_tickwave_decoders::adiv5::adi_schema();
    let (_, by_kind) = schema.layout();
    let laid: std::collections::BTreeSet<(u64, u64)> = (by_kind.iter())
        .map(|r| (r.start as u64, r.len() as u64))
        .collect();
    let rows = a[1]["density"]["rows"].as_array().unwrap();
    let answered: Vec<(u64, u64)> = (rows.iter())
        .map(|r| (r["lane"].as_u64().unwrap(), r["lanes"].as_u64().unwrap()))
        .collect();
    assert!(
        answered.iter().all(|r| laid.contains(r)),
        "{answered:?} of {laid:?}"
    );
    assert!(
        answered.iter().any(|&(_, n)| n >= 2),
        "a row of several lanes: {answered:?} of {laid:?}"
    );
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
        bit: None,
        drawn: true,
        around: None,
    };
    s.window(&whole).unwrap();
    let a = settled_answer(&mut s);
    // SWD's rows: the transfers, their parts, what follows the acknowledge, and the errors, each
    // by its lane; the first row's columns count the transfers.
    let rows = a[0]["density"]["rows"].as_array().unwrap();
    let lanes: Vec<u64> = rows.iter().map(|r| r["lane"].as_u64().unwrap()).collect();
    assert!(lanes.len() >= 3 && lanes.is_sorted(), "{lanes:?}");
    let counts = rows[0]["counts"].as_array().unwrap();
    assert_eq!((rows[0]["lane"].as_u64(), counts.len()), (Some(0), 400));
    let total: u64 = counts.iter().map(|c| c.as_u64().unwrap()).sum();
    assert!(total > 100, "the transfers counted: {total}");
    let parts: u64 = (rows[1]["counts"].as_array().unwrap().iter())
        .map(|c| c.as_u64().unwrap())
        .sum();
    assert!(parts > total, "each transfer's parts: {parts}");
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

/// A bus, and SMBus's messages read off it.
const BUS: &str = r#"
    [[decode]]
    id = "bus"
    decoder = "i2c"
    version = 1
    inputs = { SCL = "SCL", SDA = "SDA" }

    [[decode]]
    id = "s"
    decoder = "smbus"
    version = 1
    inputs = { transfers = { analysis = "bus" } }
"#;

/// The row that stands for a decoder shows none of its errors, so an item there carries the words of
/// the one that happened to it, and an error that happened to nothing there says so.
#[test]
fn an_item_says_what_went_wrong_with_it_and_an_error_whether_its_row_has_to_show_it() {
    let answers = |name: &str, w: Window| {
        let (_, held) = served(file(&format!("testdata/decoders/{name}.tickwave")));
        let mut s = Session::bind(held, &tables(BUS), vec![]).unwrap();
        s.window(&w).unwrap();
        settle(&mut s, |_| false);
        settled_answer(&mut s)
    };
    let kinds = |lane: &Value| -> Vec<Value> {
        (lane["items"].as_array().unwrap().iter())
            .map(|i| json!([i["labels"][0], i.get("wrong")]))
            .collect()
    };
    // A write nobody answered, and one of two bytes of which the second was refused.
    let bus = kinds(&answers("i2c", window(535_000, 635_000, 1000.0))[0]);
    let wrong = |own: &str, error: &[&str]| json!([own, {"both": format!("{own}: {}", error[0]), "error": error, "apart": false}]);
    let error = |own: &str, apart| json!([own, {"both": null, "error": [], "apart": apart}]);
    for said in [
        wrong(
            "Write 0x2C, 0 bytes",
            &["No answer from 0x2C", "No answer", "NACK"],
        ),
        wrong(
            "Write 0x50, 2 bytes: 0x10 0xEE",
            &["Byte refused", "Refused"],
        ),
        error("No answer from 0x2C", false),
        error("Byte refused", false),
        json!(["0x10, ACK", null]),
    ] {
        assert!(bus.contains(&said), "{said} in {bus:?}");
    }
    let smbus = answers("smbus", window(32_700_000, 32_900_000, 1000.0));
    let held = error("Clock low past the time-out", true);
    let messages = kinds(&smbus[1]);
    assert!(messages.contains(&held), "{messages:?}");
}

/// A row of bytes comes with its text too, a stretch for each line of it and for each side of a silence
/// a reader can see, with where the byte of each character ends. A bus's items say none.
#[test]
fn a_row_of_bytes_comes_with_its_lines_of_text() {
    let rx = r#"
        [[decode]]
        id = "rx"
        decoder = "uart"
        version = 1
        inputs = { line = "RX" }
        settings = { baud = 57600, data = 7, parity = "odd", stop = "2", inverted = true }
    "#;
    let answered = |name: &str, tables_of: &str, w: Window| {
        let (_, held) = served(file(&format!("testdata/decoders/{name}.tickwave")));
        let mut s = Session::bind(held, &tables(tables_of), vec![]).unwrap();
        s.window(&w).unwrap();
        settle(&mut s, |_| false);
        settled_answer(&mut s).swap_remove(0)
    };
    // "ack", four bits of silence, 69,445 ticks, and "?" with a wrong parity bit: over 1000 points,
    // 24.1 of them and 23.9.
    let texts = |end: i64| -> Vec<Value> {
        let said = &answered("uart", rx, window(0, end, 1000.0))["said"][0];
        let of = |s: &Value| s["text"].clone();
        said["stretches"]
            .as_array()
            .unwrap()
            .iter()
            .map(of)
            .collect()
    };
    assert_eq!(texts(2_880_000)[..2], ["ack", "?!doubtful"]);
    assert_eq!(texts(2_905_000)[..1], ["ack?!doubtful"]);
    // Bytes as long as each other, the last line's end in sight.
    let lane = answered("uart", rx, window(6_000_000, 8_800_000, 1000.0));
    let bytes = lane["items"].as_array().unwrap();
    let bytes: Vec<&Value> = (bytes.iter()).filter(|i| i["row"] == 1).collect();
    let said = &lane["said"][0];
    assert_eq!(
        (&said["row"], &said["widest"]),
        (&json!(1), &json!(190_972.0))
    );
    let line = &said["stretches"][0];
    assert_eq!(line["text"], " temp 23.5 ok\\n");
    assert_eq!(line["first"], bytes[0]["key"]);
    // The line's end has two characters, and the carriage return before it none.
    let ends: Vec<&Value> = (bytes[..13].iter().chain([&bytes[14]; 2]))
        .map(|b| &b["end"])
        .collect();
    assert_eq!(line["last"], bytes[14]["key"]);
    assert_eq!(json!(line["ends"]), json!(ends));
    let bus = answered("i2c", BUS, window(535_000, 635_000, 1000.0));
    assert!(
        bus["items"].is_array() && bus.get("said").is_none(),
        "{bus}"
    );
}

/// Letters of 100 ticks each from tick 0 on, and two errors of no letter's: one between "b" and "c",
/// the other over "e".
struct Letters;

impl WireDecoder for Letters {
    /// The next letter.
    type State = Tick;
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        let letter = KindDecl::new("letter")
            .with_fields(vec![FieldDecl::new("byte", FieldType::Word { bits: 8 })])
            .with_text(FieldId(0))
            .with_text_in_row();
        let glitch = KindDecl::error("glitch").with_row(1);
        Definition::new("letters", 1, Schema::new(vec![letter, glitch]))
            .with_versions(1, 1)
            .with_ports(["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, from: Option<Tick>) -> Tick {
        from.unwrap_or(0)
    }

    fn begin(&self, next: &mut Tick, at: Tick, _: &mut Out<'_>) {
        *next = (at.max(*next) as u64).next_multiple_of(110) as Tick;
    }

    fn read(&self, &next: &Tick, wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        wire.level_at(0, next).map(|_| next)
    }

    fn take(&self, next: &mut Tick, t: Tick, out: &mut Out<'_>) {
        *next += 110;
        let mut letter = out.item(KindId(0), t);
        let byte = u64::from(b'a') + (t / 110 % 26) as u64;
        letter.set(FieldId(0), Val::Word(byte));
        letter.close(t + 100);
        if let Some(after) = [(110, 102), (440, 50)].iter().find(|(of, _)| *of == t) {
            out.item(KindId(1), t + after.1).close(t + after.1 + 6);
        }
    }

    fn cut(&self, _: &mut Tick, _: Cut, _: &mut Out<'_>) {}
}

/// An error that is drawn on the row of the text parts it there, and one that marks what is there
/// doesn't.
#[test]
fn an_error_between_two_letters_parts_the_text() {
    let (_, held) = served(file("testdata/decoders/uart.tickwave"));
    let letters = "[[decode]]\nid = \"l\"\ndecoder = \"letters\"\nversion = 1\n\
                   inputs = { line = \"RX\" }\n";
    let with = BindWith {
        registry: Registry {
            decoders: vec![Entry::new("Letters", Factory::frames::<Letters>())],
            presets: vec![],
        },
        ..BindWith::default()
    };
    let mut s = Session::bind_with(held, &tables(letters), vec![], with).unwrap();
    s.window(&window(0, 1_100, 1000.0)).unwrap();
    settle(&mut s, |_| false);
    let lane = settled_answer(&mut s).swap_remove(0);
    let stretches = lane["said"][0]["stretches"].as_array().unwrap();
    let texts: Vec<&Value> = stretches.iter().map(|s| &s["text"]).collect();
    assert_eq!(texts, ["ab", "cdefghij"]);
}

#[test]
fn the_panel_selects_an_item_lists_its_analysis_and_gives_its_text() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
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
    assert!(!sel["cells"].as_array().unwrap().is_empty());
    assert!(sel["readers"].as_array().unwrap().len() <= 32);
    let at = lists(&mut s, &listing(0, &[], READ, Near::Row(0)));
    let page = |s: &Session, rows, item| s.list(s.listing()["n"].as_u64().unwrap(), rows, item);
    let list = page(&s, 0..10, None);
    // The line Copy writes first: SWD's rows each name their kind, and with one kind left, none.
    assert_eq!(list["header"], "time (ms)\tkind\tlabel\tmarked");
    let n = s.analyses()["analyses"][0]["kinds"]
        .as_array()
        .unwrap()
        .len() as u16;
    let row = &list["rows"][0];
    assert!(
        row["line"]
            .as_str()
            .unwrap()
            .contains(row["label"].as_str().unwrap())
    );
    // The row of the item selected, as the list scrolls to it.
    let fifth: Key = serde_json::from_value(list["rows"][4]["key"].clone()).unwrap();
    assert_eq!(page(&s, 0..1, Some(fifth))["row"], 4);
    // Other kinds of what is decoded are another part at once, and the one before is gone.
    let others: Vec<u16> = (1..n).collect();
    s.list_on(Some(&listing(0, &others, READ, Near::Row(0))))
        .unwrap();
    assert_eq!(s.listing()["state"], "listed");
    let one = page(&s, 0..usize::MAX, None);
    assert_eq!(one["header"], "time (ms)\tlabel\tmarked");
    assert!(
        one["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["key"]["kind"] == 0)
    );
    assert_eq!(s.list(at["n"].as_u64().unwrap(), 0..1, None), Value::Null);
    // SWD declares no text.
    let text = Ask {
        shows: Shows::Text(0),
        ..listing(0, &[], READ, Near::Row(0))
    };
    let at = lists(&mut s, &text);
    assert_eq!(
        s.text(at["n"].as_u64().unwrap(), 0..10, 0)["lines"],
        json!([])
    );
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

/// How far a pass has come, as the dialog says it.
#[test]
fn the_pass_line_is_the_sessions() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    assert_eq!(s.progress()[0]["pass"], "decoding, 0 %: 0 items so far");
    passed(&mut s);
    assert_eq!(s.progress()[0]["pass"], "decoded: 191 items");
}

/// MEM-AP's reads give its text, each read's bytes in memory order, as the synthetic capture's
/// reads of DRW hold them: 0, then 2654435761, then twice that, wrapping.
#[test]
fn mem_aps_text_is_its_reads_words() {
    let recipe = format!(
        "{SYNTHETIC}\n[[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\ninputs = {{ transfers = {{ analysis = \"wire\" }} }}\n\n[[decode]]\nid = \"mem\"\ndecoder = \"mem-ap\"\nversion = 1\ninputs = {{ accesses = {{ analysis = \"adi\" }} }}\n"
    );
    let (_, held) = served(synthetic(2000, false));
    let mut s = Session::bind(held, &tables(&recipe), vec![]).unwrap();
    // Its reads alone read as text: one text, so it goes by the analysis's name.
    let texts = |a: usize| s.analyses()["analyses"][a]["texts"].clone();
    assert_eq!(texts(2), json!([[1, s.analyses()["analyses"][2]["label"]]]));
    assert_eq!(texts(1), json!([]));
    // The first reads, from the start.
    s.window(&window(0, 400_000, 1200.0)).unwrap();
    settled_answer(&mut s);
    let of = |of: std::ops::Range<i64>| Ask {
        shows: Shows::Text(1),
        ..listing(2, &[], of, Near::Row(0))
    };
    let n = |s: &Session| s.listing()["n"].as_u64().unwrap();
    let text = |s: &Session, rows, columns| s.text(n(s), rows, columns);
    lists(&mut s, &of(0..400_000));
    let first = text(&s, 0..usize::MAX, 0);
    let line = first["lines"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let shown = |b: u8| match b {
        0x20..=0x7e => char::from(b).to_string(),
        b'\n' => "\\n".to_owned(),
        b'\r' => "\\r".to_owned(),
        b'\t' => "\\t".to_owned(),
        _ => format!("\\x{b:02x}"),
    };
    let words: String = (0u32..3)
        .flat_map(|k| k.wrapping_mul(2_654_435_761).to_le_bytes())
        .map(shown)
        .collect();
    assert!(line.starts_with(&words), "{line:?} starts {words:?}");
    // Of the whole recording it reads the same, and the item a character came from can be selected
    // though the window only counts it.
    s.window(&window(0, 48_000_000, 1200.0)).unwrap();
    settled_answer(&mut s);
    assert_eq!(lists(&mut s, &of(0..48_000_000))["whole"], true);
    let whole = text(&s, 0..1, 0)["lines"][0].clone();
    assert!(
        whole["text"].as_str().unwrap().starts_with(&words),
        "{whole}"
    );
    let from: Key = serde_json::from_value(whole["items"][0]["key"].clone()).unwrap();
    assert_eq!(s.select(2, from)["analysis"], 2);
    assert_eq!(
        s.list(n(&s), 0..1, None),
        Value::Null,
        "it has lines, not items"
    );
    lists(&mut s, &of(0..400_000));
    // Rows of 8 characters at most, as a narrow panel asks: the first line's rows put back
    // together are the line, the rows after its first carry no time, and each character keeps
    // its item.
    let whole = text(&s, 0..1, 0)["lines"][0].clone();
    let narrow = text(&s, 0..usize::MAX, 8);
    let spans = s.list_spans(n(&s), 8);
    let (starts, ends) = spans.split_at(spans.len() / 2);
    let lines = narrow["lines"].as_array().unwrap();
    assert_eq!(starts.len(), lines.len());
    assert_eq!(starts[1], narrow["lines"][1]["start"].as_f64().unwrap());
    let last = &whole["items"].as_array().unwrap().last().unwrap()["end"];
    assert_eq!(ends[0], last.as_f64().unwrap());
    assert!(lines.len() > first["lines"].as_array().unwrap().len());
    let rows: Vec<&Value> = (lines.iter())
        .take(line.chars().count().div_ceil(8))
        .collect();
    let joined: String = rows.iter().map(|r| r["text"].as_str().unwrap()).collect();
    assert_eq!(joined, line);
    assert!(
        rows.iter()
            .all(|r| r["text"].as_str().unwrap().chars().count() <= 8)
    );
    assert_eq!(rows[0]["time"], whole["time"]);
    assert!(rows[1..].iter().all(|r| r["time"] == ""), "{rows:?}");
    let from: Vec<Value> = rows
        .iter()
        .flat_map(|r| r["from"].as_array().unwrap().clone())
        .collect();
    assert_eq!(&from, whole["from"].as_array().unwrap());
    // Each of the line's rows names the line's items, each by its key and span, as many as its
    // characters' places among them reach.
    let items = whole["items"].as_array().unwrap();
    let most = from.iter().filter_map(Value::as_u64).max().unwrap();
    assert_eq!(items.len() as u64, most + 1, "{items:?}");
    assert!(
        (items.iter()).all(|i| i["key"].is_object() && i["start"].is_number()),
        "{items:?}"
    );
    assert!(rows.iter().all(|r| r["items"] == whole["items"]));
    // Lines and rows asked backwards, or past the end, are none.
    let backwards = |start, end| std::ops::Range { start, end };
    let asked = [
        backwards(3, 1),
        1_000_000..1_000_010,
        backwards(usize::MAX, 0),
    ];
    for rows in &asked {
        assert_eq!(text(&s, rows.clone(), 8)["lines"], json!([]), "{rows:?}");
    }
    lists(&mut s, &listing(2, &[], 0..400_000, Near::Row(0)));
    for rows in asked {
        let l = s.list(n(&s), rows.clone(), None);
        assert_eq!(l["rows"], json!([]), "{rows:?}");
    }
}

#[test]
fn a_setting_changed_an_analysis_added_and_one_removed() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    settled_answer(&mut s);
    s.change(&json!({"settings": {"analysis": "wire", "values": {"turnaround": 2}}}))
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
    s.change(&json!({"settings": {"analysis": "wire", "values": {"turnaround": 1}}}))
        .unwrap();
    assert_eq!(
        s.analyses()["analyses"][0]["held"],
        true,
        "back to the record"
    );
    s.change(&json!({"add": [{"id": "mem", "decoder": "mem-ap", "version": 1, "label": null, "inputs": {"accesses": {"analysis": "adi"}}, "settings": {}}]})).unwrap();
    assert_eq!(s.analyses()["analyses"].as_array().unwrap().len(), 3);
    s.change(&json!({"remove": "adi"})).unwrap();
    let ids: Vec<String> = (s.analyses()["analyses"].as_array().unwrap().iter())
        .map(|a| a["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, ["wire"], "ADIv5 removed with what reads it");
    s.change(&json!({"add": [{"id": "bad", "decoder": "swd", "version": 1, "label": null, "inputs": {"SWCLK": "NOPE", "SWDIO": "SWDIO"}, "settings": {}}]})).unwrap();
    assert!(s.analyses()["refused"].is_string(), "refused, and says why");
    assert_eq!(
        s.change(&json!({"remove": "adi"})),
        Ok(false),
        "gone already"
    );
}

/// A decoder this version lacks is left out and named, and the rest decode from the record written
/// for them. The page's tables keep its table, so a change of another decoder, written into the
/// sidecar as the page's editor writes it, leaves that table's text as the file has it.
#[test]
fn a_table_the_page_cant_run_outlives_a_change_of_the_others() {
    use escapement_tickwave_format::edit::{Op, edit};
    let lacking = "\n# Kept: SWO beside the wires.\n[[decode]]\nid = \"swo\"\ndecoder = \"itm\"\n\
                   version = 3   # a later one\ninputs = { transfers = { analysis = \"wire\" } }\n\
                   settings = { ports = [\"a\", \"b\"], share = 0.250, deep = { x = 1 } }\n";
    let sidecar = format!("format = \"tickwave-annotations/1.1\"\n{SWD}{lacking}");
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let all = tables(&format!("{SWD}{lacking}"));
    let mut s = Session::bind(held, &all, vec![]).unwrap();
    let a = s.analyses();
    assert_eq!(a["analyses"].as_array().unwrap().len(), 2, "{a}");
    assert_eq!(
        a["leftOut"],
        json!([
            "decode \"swo\" does not bind: swo: no decoder itm of major version 3; this tickwave has \
             no decoder of that name"
        ])
    );
    assert_eq!(a["leftOutIds"], json!(["swo"]));
    let recorded = |a: &Value| {
        assert_eq!(a["analyses"][0]["held"], true, "from the record");
        assert_eq!(a["analyses"][0]["record"], "decode record: in use");
    };
    recorded(&a);
    assert_eq!(a["differs"], false);
    let written = |s: &Session| {
        let recipe = Some(s.recipe_text());
        let tables = None;
        edit(&sidecar, &Op::Decode { recipe, tables }).map_err(|e| e.to_string())
    };
    assert_eq!(written(&s).unwrap(), sidecar, "nothing changed yet");
    s.change(&json!({"settings": {"analysis": "wire", "values": {"turnaround": 2}}}))
        .unwrap();
    let a = s.analyses();
    assert_eq!(
        (&a["refused"], &a["differs"]),
        (&json!(null), &json!(true)),
        "{a}"
    );
    let text = written(&s).unwrap();
    assert!(text.contains("turnaround = 2"), "{text}");
    assert!(text.contains(lacking), "{text}");
    s.change(&json!({"settings": {"analysis": "wire", "values": {"turnaround": 1}}}))
        .unwrap();
    recorded(&s.analyses());
    // An analysis added, one moved off its wire, and the tables given back as the page wrote them.
    s.change(&json!({"add": [{"id": "mem", "decoder": "mem-ap", "version": 1, "label": null, "inputs": {"accesses": {"analysis": "adi"}}, "settings": {}}]})).unwrap();
    assert_eq!(s.analyses()["analyses"].as_array().unwrap().len(), 3);
    assert!(written(&s).unwrap().contains(lacking));
    let same = s.recipe_text();
    s.set_recipe(&same).unwrap();
    assert!(written(&s).unwrap().contains(lacking));
    // One that doesn't bind is still refused where a change brings it.
    let more = same.replace("\"itm\"", "\"etm\"");
    assert!(s.set_recipe(&more).unwrap_err().contains("no decoder etm"));
    // The analysis it reads removed, it stays, and the file refuses tables that would leave it
    // reading nothing, naming it.
    s.change(&json!({"remove": "wire"})).unwrap();
    assert_eq!(s.analyses()["analyses"], json!([]));
    let why = written(&s).unwrap_err();
    assert!(
        why.contains("decode \"swo\"") && why.contains("\"wire\""),
        "{why}"
    );
}

/// A change of an analysis the session no longer holds changes nothing and says nothing, whatever it
/// would change: a port alone, a port with values, values alone, nothing, a setting, an input, a
/// removal, a move or a name. The session takes a change of one it holds.
#[test]
fn a_change_of_an_analysis_no_longer_held_changes_nothing_on_every_path() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    let before = s.analyses();
    for change in [
        json!({"edit": {"analysis": "adi", "inputs": {"SWCLK": "SWDIO"}, "values": {}}}),
        json!({"edit": {"analysis": "adi", "inputs": {"SWCLK": "SWDIO"}, "values": {"turnaround": 2}}}),
        json!({"edit": {"analysis": "adi", "inputs": {}, "values": {"turnaround": 2}}}),
        json!({"edit": {"analysis": "adi"}}),
        json!({"settings": {"analysis": "adi", "values": {"turnaround": 2}}}),
        json!({"input": {"analysis": "adi", "port": "SWCLK", "channel": "SWDIO"}}),
        json!({"remove": "adi"}),
        json!({"move": {"analysis": "adi", "to": 0}}),
        json!({"name": {"analysis": "adi", "to": "Port"}}),
    ] {
        assert_eq!(s.change(&change), Ok(false), "{change}");
        assert_eq!(s.analyses(), before, "{change}");
    }
    let edit = json!({"edit": {"analysis": "wire", "values": {"turnaround": 2}}});
    assert_eq!(s.change(&edit), Ok(true));
    assert_eq!(s.tables()[0]["settings"]["turnaround"], 2);
}

/// What the page sends before it has heard of a removal is still of the analysis it names, though
/// another is at its place by then: removed again, moved, set, or looked in.
#[test]
fn what_crosses_a_removal_is_of_the_analysis_it_names() {
    let (served, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(Arc::clone(&held), &tables(MOVING), vec![]).unwrap();
    let ids = |s: &Session| -> Vec<String> {
        (s.tables().iter())
            .map(|t| t["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let remove = json!({"remove": "adi"});
    assert_eq!(s.change(&remove), Ok(true));
    assert_eq!(s.change(&remove), Ok(false));
    assert_eq!(ids(&s), ["wire", "sessions", "clock"]);
    let pause = json!({"settings": {"analysis": "sessions", "values": {"pause": "30 ms"}}});
    assert_eq!(s.change(&pause), Ok(true));
    assert_eq!(s.tables()[1]["settings"]["pause"], "30 ms");
    let up = json!({"move": {"analysis": "clock", "to": 0}});
    assert_eq!(s.change(&up), Ok(true));
    assert_eq!(ids(&s), ["clock", "wire", "sessions"]);
    assert!(s.find(Some("sessions"), None, "reads whose", vec![]));
    find_over(&mut s, &held, &served.bytes);
    assert_eq!(found_rows(&s, &[]).len(), 1);
}

/// A session as a message that crosses a change of recipe finds it: its window counts the items,
/// and the analysis the page names, at place 1, has gone.
fn without_its_second() -> Session {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    passed(&mut s);
    s.window(&window(0, 1_600_000_000, 1200.0)).unwrap();
    settled_answer(&mut s);
    s.set_recipe(SYNTHETIC).unwrap();
    assert_eq!(s.analyses()["analyses"].as_array().unwrap().len(), 1);
    s
}

/// The places no analysis is at once the second has gone.
const GONE: [usize; 2] = [1, usize::MAX];

/// A list of it is refused, and what was listed of it before is gone.
#[test]
fn an_analysis_no_longer_held_lists_nothing() {
    let mut s = without_its_second();
    let refused = Err("no such analysis".to_owned());
    for a in GONE {
        let ask = listing(a, &[0, 99], 0..100_000, Near::Row(0));
        assert_eq!(s.list_plan(&ask).map(|_| ()), refused, "{a}");
        assert_eq!(s.list_on(Some(&ask)).map(|_| ()), refused, "{a}");
        assert_eq!(s.listing(), Value::Null, "{a}");
    }
    assert_eq!(s.list(1, 0..10, None), Value::Null);
    assert_eq!(s.text(1, 0..10, 0), Value::Null);
    assert_eq!(s.list_spans(1, 0), Vec::<f64>::new());
    assert_eq!(s.list_counts(10), Vec::<f64>::new());
    assert_eq!(s.take_all(), Value::Null);
}

#[test]
fn an_item_of_an_analysis_no_longer_held_selects_nothing() {
    let s = without_its_second();
    let key: Key =
        serde_json::from_value(json!({"kind": 99, "anchor": 377_000_000, "disc": 0})).unwrap();
    for a in [0].into_iter().chain(GONE) {
        assert_eq!(s.select(a, key), Value::Null, "{a}");
    }
}

#[test]
fn an_analysis_no_longer_held_has_no_window_apart_and_no_stretch() {
    let s = without_its_second();
    let shown = window(0, 1_600_000_000, 1200.0);
    for a in GONE {
        assert_eq!(s.apart(a, 377_000_000, &shown), Value::Null, "{a}");
        assert_eq!(s.stretch(a, 0, 0, true)["stretch"], Value::Null, "{a}");
    }
    assert_eq!(
        s.stretch(0, 99, 0, true)["stretch"],
        Value::Null,
        "no such kind"
    );
}

#[test]
fn a_find_in_an_analysis_no_longer_held_looks_for_nothing() {
    let mut s = without_its_second();
    assert!(s.find(Some("wire"), None, "read", vec![]));
    assert!(!s.find(Some("adi"), None, "read", vec![]));
    assert_eq!(s.search(Find), Value::Null);
    assert_eq!(s.found(Find, Narrowed::default(), 0..10, None), Value::Null);
    assert_eq!(s.search_plan().unwrap()["of"]["to"], Value::Null);
}

#[test]
fn an_answer_for_analyses_no_longer_held_leaves_them_out() {
    let mut s = without_its_second();
    assert_eq!(s.answer_of(&GONE), json!([]));
    assert_eq!(s.answer_of(&[0, 1]).as_array().unwrap().len(), 1);
}

/// A change to the settings as bound is no change: nothing decodes again, and what "use the
/// recording's settings" kept stays, so the reader's analyses can be put back. A change of their
/// own lets it go.
#[test]
fn a_change_to_the_settings_as_bound_keeps_what_use_the_recordings_settings_kept() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    let turnaround = |s: &mut Session, n: u32| {
        let change = json!({"settings": {"analysis": "wire", "values": {"turnaround": n}}});
        s.change(&change).unwrap();
    };
    turnaround(&mut s, 2);
    s.use_recording_all(true).unwrap();
    passed(&mut s);
    let progress = s.progress();
    assert_eq!(s.analyses()["mine"], true);
    turnaround(&mut s, 1);
    assert_eq!(s.progress(), progress, "1 is as bound: decoded once");
    assert_eq!(s.analyses()["mine"], true, "kept");
    turnaround(&mut s, 3);
    assert_eq!(s.analyses()["mine"], false, "a change of the reader's own");
}

/// Each setting says the recording's value where it differs from it: none as bound, a time the
/// tables give in another unit included; the turnaround stepped, its recording's 1; a flag turned
/// on, its recording's "off", as its toggles say it; and none for an analysis the reader added.
#[test]
fn a_setting_that_differs_from_the_recordings_gives_the_recordings_value() {
    let recipe = format!("{SESSIONS}settings = {{ pause = \"20000 us\" }}\n");
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(&recipe), vec![]).unwrap();
    let recorded = |s: &Session, k: usize| -> Vec<(String, Value)> {
        (s.analyses()["analyses"][k]["settings"]
            .as_array()
            .unwrap()
            .iter())
        .filter(|x| !x["recorded"].is_null())
        .map(|x| {
            (
                x["name"].as_str().unwrap().to_owned(),
                x["recorded"].clone(),
            )
        })
        .collect()
    };
    assert_eq!((recorded(&s, 0), recorded(&s, 1)), (vec![], vec![]));
    s.change(&json!({"settings": {"analysis": "swd", "values": {"turnaround": 2}}}))
        .unwrap();
    assert_eq!(recorded(&s, 0), [("turnaround".to_owned(), json!("1"))]);
    // A flag in the words its toggles use.
    s.change(&json!({"settings": {"analysis": "swd", "values": {"orundetect": true}}}))
        .unwrap();
    assert_eq!(
        recorded(&s, 0),
        [
            ("turnaround".to_owned(), json!("1")),
            ("orundetect".to_owned(), json!("off"))
        ]
    );
    s.change(&json!({"settings": {"analysis": "sessions", "values": {"pause": "30 ms"}}}))
        .unwrap();
    assert_eq!(recorded(&s, 1), [("pause".to_owned(), json!("20 ms"))]);
    s.change(&json!({"add": [{"id": "adi", "decoder": "adiv5", "version": 1, "label": null, "inputs": {"transfers": {"analysis": "swd"}}, "settings": {}}]})).unwrap();
    let a = s.analyses();
    let added = (a["analyses"].as_array().unwrap().iter())
        .position(|x| x["id"] == "adi")
        .unwrap();
    assert_eq!(recorded(&s, added), vec![]);
}

/// A wire port put on another channel binds the analyses afresh with it, and back; one put on a
/// channel the recording hasn't, or a port that needs one left on none, is refused, saying why,
/// the analyses as they were.
#[test]
fn a_wire_port_moves_to_another_channel_in_place() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    settled_answer(&mut s);
    let on = |s: &Session| s.analyses()["tables"][0]["inputs"].clone();
    let input = |port: &str, channel: Option<&str>| json!({"input": {"analysis": "wire", "port": port, "channel": channel}});
    s.change(&input("SWCLK", Some("SWDIO"))).unwrap();
    let a = s.analyses();
    assert_eq!(a["refused"], Value::Null);
    assert_eq!(on(&s), json!({"SWCLK": "SWDIO", "SWDIO": "SWDIO"}));
    assert_eq!(
        a["analyses"].as_array().unwrap().len(),
        2,
        "ADIv5 still on it"
    );
    s.change(&input("SWCLK", Some("SWCLK"))).unwrap();
    assert_eq!(on(&s), json!({"SWCLK": "SWCLK", "SWDIO": "SWDIO"}));
    for (port, channel, why) in [
        ("SWCLK", Some("NOPE"), "the recording has no channel NOPE"),
        ("SWDIO", None, "SWDIO needs a channel"),
        ("CLK", Some("SWDIO"), "swd has no port CLK"),
    ] {
        s.change(&input(port, channel)).unwrap();
        assert_eq!(s.analyses()["refused"], why);
        assert_eq!(on(&s), json!({"SWCLK": "SWCLK", "SWDIO": "SWDIO"}), "{why}");
    }
}

/// The Add list offers a decoder on an analysis, and a stack, only while it can be added; one
/// added that is here already is refused, saying so; the analyses' order is the stack's, an
/// analysis right under the one it reads, however late it was added.
#[test]
fn the_add_list_offers_what_can_be_added_and_the_order_follows_the_stack() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let offers = |s: &Session, says: &str| {
        let a = s.analyses();
        (a["add"].as_array().unwrap().iter()).any(|o| o["says"] == says)
    };
    let order = |s: &Session| s.analyses()["order"].clone();
    let add = |s: &mut Session, id: &str, decoder: &str, port: &str, reads: &str| {
        s.change(&json!({"add": [{"id": id, "decoder": decoder, "version": 1, "label": null, "inputs": {port: {"analysis": reads}}, "settings": {}}]}))
            .unwrap();
    };
    assert!(!offers(&s, "ADIv5 on SWD"));
    assert!(offers(&s, "MEM-AP on ADIv5"));
    assert!(offers(&s, "SWD, ADIv5, MEM-AP"));
    let a = s.analyses();
    let hint = |name| {
        let mut all = a["add"].as_array().unwrap().iter();
        all.find(|o| o["says"] == name).unwrap()["hint"].clone()
    };
    assert_eq!(hint("SWD, ADIv5, MEM-AP"), "a stack");
    assert_eq!(hint("UART, both directions"), "2 decoders");
    add(&mut s, "mem", "mem-ap", "accesses", "adi");
    assert!(!offers(&s, "MEM-AP on ADIv5"));
    assert!(!offers(&s, "SWD, ADIv5, MEM-AP"), "each decoder of it here");
    add(&mut s, "adiv5", "adiv5", "transfers", "wire");
    assert_eq!(s.analyses()["refused"], "ADIv5 on SWD is here already");
    assert_eq!(s.analyses()["analyses"].as_array().unwrap().len(), 3);
    add(&mut s, "sessions", "swd-sessions", "transfers", "wire");
    assert_eq!(order(&s), json!([0, 1, 2, 3]));
    s.change(&json!({"remove": "mem"})).unwrap();
    add(&mut s, "mem", "mem-ap", "accesses", "adi");
    let ids: Vec<String> = (s.analyses()["analyses"].as_array().unwrap().iter())
        .map(|a| a["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, ["wire", "adi", "sessions", "mem"]);
    assert_eq!(order(&s), json!([0, 1, 3, 2]), "MEM-AP right under ADIv5");
}

/// SWD with ADIv5 and its sessions on it, and the clock on SWCLK: two chains.
const MOVING: &str = r#"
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

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "wire" } }

[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "SWCLK" }
"#;

/// A move takes an analysis among its siblings with everything stacked on it, its table and theirs
/// together, so the tables read in the tracks' order. It decodes nothing again: each pass that had
/// finished has still. The analyses differ from the recording's tables by their order alone, and
/// "use the recording's settings" puts it back as moves, decoding nothing either.
#[test]
fn a_move_reorders_the_tracks_and_tables_and_decodes_nothing_again() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(MOVING), vec![]).unwrap();
    passed(&mut s);
    let order = |s: &Session| s.analyses()["order"].clone();
    let ids = |s: &Session| -> Vec<String> {
        (s.tables().iter())
            .map(|t| t["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let finished = |s: &Session| -> Vec<Value> {
        (s.progress().as_array().unwrap().iter())
            .map(|p| p["finished"].clone())
            .collect()
    };
    let done = finished(&s);
    assert!(done.iter().all(|f| !f.is_null()));
    assert_eq!(order(&s), json!([0, 1, 2, 3]));
    assert_eq!(s.analyses()["differs"], false);
    let moved = |s: &mut Session, id: &str, to: u64| {
        s.change(&json!({"move": {"analysis": id, "to": to}}))
            .unwrap();
        assert_eq!(s.analyses()["refused"], Value::Null);
    };
    // The sessions above ADIv5, both on SWD.
    moved(&mut s, "sessions", 0);
    assert_eq!(order(&s), json!([0, 2, 1, 3]));
    assert_eq!(ids(&s), ["wire", "sessions", "adi", "clock"]);
    assert_eq!(finished(&s), done, "nothing decoded again");
    assert_eq!(s.analyses()["differs"], true, "the order alone differs");
    // The clock above SWD, its chain whole: SWD's block of three after it.
    moved(&mut s, "clock", 0);
    assert_eq!(order(&s), json!([3, 0, 2, 1]));
    assert_eq!(ids(&s), ["clock", "wire", "sessions", "adi"]);
    assert!(s.recipe_text().find("id = \"clock\"") < s.recipe_text().find("id = \"wire\""));
    // Past the end, it goes last; at its own place, nothing moves.
    moved(&mut s, "clock", 9);
    assert_eq!(order(&s), json!([0, 2, 1, 3]));
    moved(&mut s, "clock", 1);
    assert_eq!(order(&s), json!([0, 2, 1, 3]));
    assert_eq!(finished(&s), done);
    // The recording's order back, as moves.
    s.use_recording_all(true).unwrap();
    assert_eq!(order(&s), json!([0, 1, 2, 3]));
    assert_eq!(ids(&s), ["wire", "adi", "sessions", "clock"]);
    assert_eq!(finished(&s), done, "nothing decoded again");
    assert_eq!(s.analyses()["mine"], true);
    s.use_recording_all(false).unwrap();
    assert_eq!(ids(&s), ["wire", "sessions", "adi", "clock"]);
    assert_eq!(finished(&s), done);
}

/// A decoder named anew, and one named as it is added: the tables and the track say so, the
/// recording's name comes back with its settings, and nothing decodes again. Its decoder's own name
/// is no label, and typed where there is none it changes nothing.
#[test]
fn a_name_is_the_tables_label_and_decodes_nothing_again() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(MOVING), vec![]).unwrap();
    passed(&mut s);
    let finished = |s: &Session| -> Vec<Value> {
        (s.progress().as_array().unwrap().iter())
            .map(|p| p["finished"].clone())
            .collect()
    };
    let done = finished(&s);
    let called = |s: &Session| {
        let a = &s.analyses()["analyses"][0];
        (a["label"].clone(), s.tables()[0]["label"].clone())
    };
    let name = |s: &mut Session, to: &str| {
        let change = json!({"name": {"analysis": "wire", "to": to}});
        assert_eq!(s.change(&change), Ok(true));
        assert_eq!(s.analyses()["refused"], Value::Null);
    };
    let own = (json!("SWD"), Value::Null);
    assert_eq!(called(&s), own);
    name(&mut s, " SWD ");
    assert_eq!(called(&s), own);
    assert_eq!(s.analyses()["differs"], false);
    name(&mut s, " Debug port ");
    let port = (json!("Debug port"), json!("Debug port"));
    assert_eq!(called(&s), port);
    assert!(s.recipe_text().contains("label = \"Debug port\""));
    assert_eq!(s.analyses()["differs"], true, "the name alone differs");
    s.use_recording_all(true).unwrap();
    assert_eq!(called(&s), own);
    assert_eq!(s.analyses()["mine"], true);
    // No change of the reader's: theirs are still kept.
    name(&mut s, "SWD");
    assert_eq!(s.analyses()["mine"], true);
    s.use_recording_all(false).unwrap();
    assert_eq!(called(&s), port);
    name(&mut s, "  ");
    assert_eq!(called(&s), own);
    assert_eq!(finished(&s), done, "nothing decoded again");
    for (id, label) in [("a", "Second clock"), ("b", " Clock ")] {
        let table = json!({"id": id, "decoder": "clock", "version": 1, "label": label, "inputs": {"clock": if id == "a" { "SWDIO" } else { "SWCLK" }}, "settings": {}});
        s.change(&json!({"remove": "clock"})).unwrap();
        s.change(&json!({"add": [table]})).unwrap();
        assert_eq!(s.analyses()["refused"], Value::Null);
    }
    let labels: Vec<Value> = (s.tables().iter()).map(|t| t["label"].clone()).collect();
    assert_eq!(
        labels[labels.len() - 2..],
        [json!("Second clock"), Value::Null]
    );
}

/// Without a record, over the whole recording, where the tracks draw their rows' density: an
/// analysis added on SWD once its pass has finished decodes the chain again, and each lane's rows
/// count their items as the pass goes, the one it reads as well as the one added.
#[test]
fn an_analysis_added_draws_each_lanes_rows_zoomed_out() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    s.window(&window(0, 523_583_100, 400.0)).unwrap();
    settle(&mut s, |s| s.progress()[0]["finished"] != Value::Null);
    let counted = |a: &Value| -> u64 {
        (a["density"]["rows"].as_array().unwrap().iter())
            .flat_map(|r| r["counts"].as_array().unwrap().iter())
            .map(|c| c.as_u64().unwrap())
            .sum()
    };
    assert!(counted(&settled_answer(&mut s)[0]) > 0);
    s.change(&json!({"add": [{"id": "adi", "decoder": "adiv5", "version": 1, "label": null, "inputs": {"transfers": {"analysis": "wire"}}, "settings": {}}]}))
        .unwrap();
    settle(&mut s, |s| {
        (s.progress().as_array().unwrap().iter()).all(|p| p["finished"] != Value::Null)
    });
    let a = settled_answer(&mut s);
    let each: Vec<u64> = a.iter().map(counted).collect();
    assert!(each.len() == 2 && each.iter().all(|&n| n > 0), "{each:?}");
}

/// SWCLK clocking for `cycles` periods, each half wandering from 115 to 135 ns as `synthetic`'s
/// spread does, with SWDIO held low: SWD finds no start bit, so no item, in its many blocks.
fn clocked_idle(cycles: u32) -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let digital = |n: &str| {
        DeclaredChannel::new(n.into(), DeclaredKind::digital(false))
            .with_source_name(n.to_lowercase())
    };
    let d = Declaration::new(
        timebase,
        vec![digital("SWCLK"), digital("SWDIO")],
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let o = WriteOptions::default()
        .with_level(3)
        .with_block_bytes(4 << 10)
        .with_promise_with_items(true);
    let mut wr = Writer::new(d, o).unwrap();
    let mut file = wr.take_output();
    let (mut at, mut seed) = (10i64, 1u32);
    for _ in 0..cycles {
        for _ in 0..2 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            at += 115 + i64::from(seed >> 16) % 21;
            wr.edge(0, at).unwrap();
        }
        file.extend(wr.take_output());
    }
    let end = at + PERIOD;
    file.extend(&wr.finish(end, &[end; 2], Finish::default()).unwrap().tail);
    file
}

/// A chain the record counts no item of, anywhere: a window over the whole capture holds nothing
/// and nothing reaches into it, so it derives nothing and plans no read, where a derive would read
/// every block from the capture's start.
#[test]
fn a_chain_the_record_counts_nothing_of_derives_no_window() {
    let bytes = recorded(&clocked_idle(100_000), SYNTHETIC);
    let (_, held) = served(bytes.clone());
    opened(&held, &bytes);
    let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
    let whole = Recording::open(Arc::new(bytes.clone()), Cache::new(64 << 20)).unwrap();
    let blocks = whole.block_ranges(0, 0, whole.length()).unwrap().len();
    assert!(blocks > 10, "{blocks} blocks");
    let w = window(0, whole.length(), 1200.0);
    assert_eq!(s.plan(&w).unwrap(), json!({"ready": true, "ranges": []}));
    s.window(&w).unwrap();
    assert!(!s.deriving(), "a derive started");
    let a = settled_answer(&mut s);
    assert!(
        a[0]["items"].as_array().is_none_or(Vec::is_empty),
        "{}",
        a[0]
    );
}

/// The SWD capture with a record of SWD's chain alone, as web/fixtures/decoding.record.tickwave
/// has it. ADIv5 added on SWD at a narrow plot makes the record's checkpoints not the chain's; a
/// window narrow enough to draw items apart, as at the read before the change, still derives, each
/// lane answering its items rather than counts.
#[test]
fn a_window_after_an_analysis_is_added_derives_at_a_narrow_width() {
    let spacing = Options::default().spacing;
    let bytes = recorded_every(
        &file("web/fixtures/identify-swd.tickwave"),
        SYNTHETIC,
        spacing,
    );
    let (_, held) = served(bytes);
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    s.window(&window(READ.start, 377_150_000, 257.0)).unwrap();
    let before = settled_answer(&mut s);
    assert!(
        before[0]["skipped"] == false && !before[0]["items"].as_array().unwrap().is_empty(),
        "{}",
        before[0]
    );
    s.change(&json!({"add": [{"id": "adi", "decoder": "adiv5", "version": 1, "label": null, "inputs": {"transfers": {"analysis": "wire"}}, "settings": {}}]}))
        .unwrap();
    settled_answer(&mut s);
    for (start, end) in [(377_090_000, 377_110_000), (READ.start, 377_150_000)] {
        s.window(&window(start, end, 257.0)).unwrap();
        let a = settled_answer(&mut s);
        for (k, lane) in a.iter().enumerate() {
            assert!(
                lane["skipped"] == false && lane["items"].is_array(),
                "{start}..{end}, lane {k}: {}",
                serde_json::json!({"skipped": lane["skipped"], "items": lane["items"].as_array().map(|i| i.len())})
            );
        }
        assert!(
            !a[0]["items"].as_array().unwrap().is_empty(),
            "{start}..{end}: SWD's transfers"
        );
    }
}

/// A window crowded on screen, its columns wider than the longest transfer, that holds no item
/// is derived, not left to the counts. From the pass, over the synthetic capture's transfers and
/// then 100 ms with no edge: 10 ms in the quiet at 400 points.
#[test]
fn a_crowded_window_holding_no_item_is_derived() {
    let quiet = 100_000_000;
    let bytes = synthetic_quiet(20, false, quiet);
    let length = Recording::open(Arc::new(bytes.clone()), Cache::new(64 << 20))
        .unwrap()
        .length();
    let (_, held) = served(bytes);
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    passed(&mut s);
    let middle = length - quiet / 2;
    s.window(&window(middle - 5_000_000, middle + 5_000_000, 400.0))
        .unwrap();
    assert!(s.deriving(), "no derive started");
    let a = settled_answer(&mut s);
    assert!(
        a[0]["skipped"] == false && a[0]["items"].as_array().is_none_or(Vec::is_empty),
        "{}",
        shape(&a)
    );
}

/// From the record's overview without its checkpoints, as once ADIv5 is added to the SWD chain
/// the record holds alone, a window inside one of the overview's buckets is judged by each
/// bucket's share of it, as an estimate's are. Checkpoints spaced past all the work leave the
/// buckets as wide as they go, one holding all 52,003 transfers, more than a window may hold for
/// a chain to derive it; a window of 100 µs near the start still derives.
#[test]
fn a_window_inside_an_overview_bucket_is_judged_by_its_share() {
    let bytes = recorded_every(&synthetic(26_000, true), SYNTHETIC, u64::MAX);
    let (_, held) = served(bytes);
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    s.change(&json!({"add": [{"id": "adi", "decoder": "adiv5", "version": 1, "label": null, "inputs": {"transfers": {"analysis": "wire"}}, "settings": {}}]}))
        .unwrap();
    s.window(&window(1_000_000, 1_100_000, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
    assert!(
        a[0]["skipped"] == false && !a[0]["items"].as_array().is_none_or(Vec::is_empty),
        "{}",
        shape(&a)
    );
}

/// SWD and its sessions, one chain.
const SESSIONS: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

/// Steps `s` until every analysis's pass has finished.
fn passed(s: &mut Session) {
    settle(s, |s| {
        (s.progress().as_array().unwrap().iter()).all(|p| p["finished"] != Value::Null)
    });
}

/// A window left to the counts ahead of its pass says where the pass must settle for an ask to
/// derive it: past the window's end by its width, as a chain derives that much of either side. Once
/// there, one more ask is enough.
#[test]
fn a_window_skipped_ahead_of_its_pass_says_where_the_pass_must_settle_to_derive_it() {
    let (_, held) = served(synthetic(2000, true));
    let mut s = Session::bind(held, &tables(SESSIONS), vec![]).unwrap();
    let w = window(16_000_000, 20_000_000, 40_000.0);
    // Asks, where the pass has settled past `to`, a host step at a time.
    let ask = |s: &mut Session, to: f64| {
        // Null is everywhere, as before its first step it is not.
        let at = |s: &Session| s.progress()[0]["settled"].as_f64().unwrap_or(f64::MAX);
        while at(s) < to {
            s.step(&mut || false).unwrap();
        }
        s.window(&w).unwrap();
        let (at, a) = (at(s), s.answer());
        let waits = a[0]["waits"].as_f64();
        assert!(
            a[1]["waits"].is_null(),
            "SWD's sessions wait for SWD's pass: {a}"
        );
        (at < 24_000_000.0, a[0]["skipped"] == true, waits)
    };
    assert_eq!(ask(&mut s, f64::MIN), (true, true, Some(24_000_000.0)));
    // Past the window's end, and still short.
    assert_eq!(ask(&mut s, 20_000_000.0), (true, true, Some(24_000_000.0)));
    assert_eq!(ask(&mut s, 24_000_000.0), (false, false, None));
}

/// `answer` with each span clamped to `w`, as it draws there: how far past the window's end a chain
/// has reached, or holds an item open, changes nothing drawn.
fn drawn(mut answer: Vec<Value>, w: &std::ops::Range<i64>) -> Vec<Value> {
    let (a, b) = (w.start as f64, w.end as f64);
    let clamp = |v: &mut Value| {
        if let Some(x) = v.as_f64() {
            *v = json!(x.clamp(a, b));
        }
    };
    for lane in &mut answer {
        if lane["settled"].is_null() {
            lane["settled"] = json!(b);
        }
        clamp(&mut lane["settled"]);
        for item in (lane["items"].as_array_mut().into_iter()).flatten() {
            clamp(&mut item["start"]);
            clamp(&mut item["end"]);
        }
        for p in (lane["paint"].as_array_mut().into_iter()).flatten() {
            clamp(&mut p[1]);
            clamp(&mut p[2]);
        }
    }
    answer
}

/// Each lane of `answer`: whether its window was left to the counts, and its items and density rows.
fn shape(answer: &[Value]) -> Value {
    let len = |v: &Value| v.as_array().map(Vec::len);
    (answer.iter())
        .map(|l| json!([l["skipped"], len(&l["items"]), len(&l["density"]["rows"])]))
        .collect()
}

/// The synthetic SWD capture with its sessions, from a record and from the pass, at 400 points:
/// each window from 400 µs to 51.2 ms around the middle answers alike opened fresh, once the pass
/// has run, and reached by zooming out from the narrowest, where a chain derived for a narrower
/// window covers it.
#[test]
fn a_window_answers_alike_opened_fresh_and_reached_by_zooming_out() {
    let raw = synthetic(2000, false);
    let length = Recording::open(Arc::new(raw.clone()), Cache::new(64 << 20))
        .unwrap()
        .length();
    let record = recorded_every(&raw, SESSIONS, Options::default().spacing);
    let c = length / 2;
    for (from, bytes) in [("record", record), ("pass", raw)] {
        let (_, held) = served(bytes.clone());
        let mut zooming = Session::bind(held, &tables(SESSIONS), vec![]).unwrap();
        passed(&mut zooming);
        let mut skipped = 0;
        for k in 0..8 {
            let span = 400_000i64 << k;
            let w = c - span / 2..c + span / 2;
            zooming.window(&window(w.start, w.end, 400.0)).unwrap();
            let zoomed = drawn(settled_answer(&mut zooming), &w);
            let (_, held) = served(bytes.clone());
            let mut fresh = Session::bind(held, &tables(SESSIONS), vec![]).unwrap();
            passed(&mut fresh);
            fresh.window(&window(w.start, w.end, 400.0)).unwrap();
            let opened = drawn(settled_answer(&mut fresh), &w);
            assert!(
                zoomed == opened,
                "{from}, {span} ticks: zoomed out {}, opened {}",
                shape(&zoomed),
                shape(&opened)
            );
            skipped += usize::from(opened[0]["skipped"] == true);
        }
        assert!(
            skipped > 0 && skipped < 8,
            "{from}: {skipped} windows left to the counts"
        );
    }
}

/// The synthetic SWD capture with its sessions at 400 points: whole, from a record and from the
/// pass, and 3 ms of its middle from the pass, asked for before the pass ran, so a chain is derived
/// that holds the session open. SWD's track draws its rows' counts, and the sessions' track its
/// session and groups as items beside the counts of its transfers and their data. The session
/// selects, closed, with its span.
#[test]
fn a_crowded_window_draws_its_summary_rows_items_beside_the_other_rows_counts() {
    let raw = synthetic(2000, false);
    let length = Recording::open(Arc::new(raw.clone()), Cache::new(64 << 20))
        .unwrap()
        .length();
    let record = recorded_every(&raw, SESSIONS, Options::default().spacing);
    let (_, by_kind) = escapement_tickwave_decoders::sessions::schema().layout();
    // The session's row and the groups' take the lanes before the transfers'.
    let summary_lanes = by_kind[0].start..by_kind[1].end;
    let middle = length / 2 - 1_500_000..length / 2 + 1_500_000;
    for (from, bytes, w) in [
        ("record", record.clone(), 0..length),
        ("pass", raw.clone(), 0..length),
        ("record, 3 ms", record, middle.clone()),
        ("pass, 3 ms", raw, middle),
    ] {
        let (_, held) = served(bytes);
        let mut s = Session::bind(held, &tables(SESSIONS), vec![]).unwrap();
        let ahead = w.start > 0;
        if ahead {
            s.window(&window(w.start, w.end, 400.0)).unwrap();
        }
        passed(&mut s);
        if !ahead {
            s.window(&window(w.start, w.end, 400.0)).unwrap();
        }
        let a = settled_answer(&mut s);
        assert!(
            a[0]["skipped"] == !ahead && a[0].get("items").is_none(),
            "{from}: SWD's counts alone, {}",
            shape(&a)
        );
        let items = a[1]["items"].as_array();
        let items = items.unwrap_or_else(|| panic!("{from}: no items, {}", shape(&a)));
        let rows: std::collections::BTreeSet<u64> =
            items.iter().map(|i| i["row"].as_u64().unwrap()).collect();
        assert_eq!(
            rows,
            [by_kind[0].start as u64, by_kind[1].start as u64].into(),
            "{from}: the session's row and the groups'"
        );
        let counted: Vec<u64> = (a[1]["density"]["rows"].as_array().unwrap().iter())
            .map(|r| r["lane"].as_u64().unwrap())
            .collect();
        assert!(
            !counted.is_empty()
                && (counted.iter()).all(|&l| !summary_lanes.contains(&(l as usize))),
            "{from}: the other rows counted, {counted:?}"
        );
        let session = (items.iter())
            .find(|i| i["row"] == by_kind[0].start as u64)
            .unwrap();
        let label = session["labels"][0].as_str().unwrap();
        assert!(label.starts_with("4,003 transfers"), "{from}: {label}");
        let key: Key = serde_json::from_value(session["key"].clone()).unwrap();
        let selected = s.select(1, key);
        assert_eq!(selected["end"], json!(null));
        assert_eq!(selected["cut"], "recording-end");
        assert!(
            selected["text"]
                .as_str()
                .unwrap()
                .contains("end not recorded (recording ended)")
        );
        assert!(
            selected["when"]
                .as_str()
                .is_some_and(|w| !w.contains(" for ")),
            "{from}: {selected}"
        );
    }
}

/// Zoomed in inside the session, the pass's window holds the session and its groups open across
/// its end until the pass hands them over closed; then it draws them as the record's window does
/// from the start: closed and labelled.
#[test]
fn a_window_draws_from_the_pass_the_session_it_draws_from_the_record() {
    let raw = synthetic(2000, false);
    let length = Recording::open(Arc::new(raw.clone()), Cache::new(64 << 20))
        .unwrap()
        .length();
    let record = recorded_every(&raw, SESSIONS, Options::default().spacing);
    let (_, by_kind) = escapement_tickwave_decoders::sessions::schema().layout();
    let rows = [by_kind[0].start as u64, by_kind[1].start as u64];
    // The sessions lane's session and groups: each one's key, whether open, and its labels.
    let summaries = |a: &[Value]| -> Vec<Value> {
        (a[1]["items"].as_array().unwrap().iter())
            .filter(|i| rows.contains(&i["row"].as_u64().unwrap()))
            .map(|i| json!([i["key"], i["open"], i["labels"]]))
            .collect()
    };
    // 200 µs in the middle of the session, over 1400 points: its transfers drawn apart.
    let w = length / 2..length / 2 + 200_000;
    let mut drawn = vec![];
    for (from, bytes) in [("record", record), ("pass", raw)] {
        let (_, held) = served(bytes);
        let mut s = Session::bind(held, &tables(SESSIONS), vec![]).unwrap();
        s.window(&window(w.start, w.end, 1400.0)).unwrap();
        // A few steps at a time, until the window is drawn.
        for _ in 0..1_000_000 {
            let mut left = 4;
            s.step(&mut || {
                left -= 1;
                left > 0
            })
            .unwrap();
            if !s.deriving() {
                break;
            }
        }
        let first = summaries(s.answer().as_array().unwrap());
        if from == "pass" {
            let progress = s.progress();
            let running = (progress.as_array().unwrap().iter()).any(|p| p["finished"].is_null());
            assert!(running, "drawn before the pass hands the session over");
            assert!(
                !first.is_empty() && first.iter().all(|i| i[1] == true),
                "open until then: {first:?}"
            );
        }
        passed(&mut s);
        drawn.push(summaries(&settled_answer(&mut s)));
    }
    assert_eq!(
        drawn[0].len(),
        2,
        "the session and its reads: {:?}",
        drawn[0]
    );
    assert!(drawn[0].iter().all(|i| i[1] == false), "{:?}", drawn[0]);
    assert_eq!(drawn[1], drawn[0], "from the pass as from the record");
}

/// A column SWD's crowded track counts, zoomed out on the whole recording, gives the window in
/// which the track draws its items apart: shown, it draws boxes, among them the read the column
/// counts; from a record and from the pass, and from a record of SWD alone, as
/// web/fixtures/decoding.record.tickwave holds, whose overview says too few items start there to
/// crowd, where their lengths do.
#[test]
fn a_column_a_crowded_track_counts_gives_the_window_its_items_draw_apart_in() {
    let raw = file("web/fixtures/identify-swd.tickwave");
    let length = Recording::open(Arc::new(raw.clone()), Cache::new(64 << 20))
        .unwrap()
        .length();
    let alone = recorded_every(&raw, SYNTHETIC, Options::default().spacing);
    for (from, bytes, recipe) in [
        ("record", recorded(&raw, SWD), SWD),
        ("pass", raw.clone(), SWD),
        ("record of SWD alone", alone, SYNTHETIC),
    ] {
        let (_, held) = served(bytes);
        let mut s = Session::bind(held, &tables(recipe), vec![]).unwrap();
        passed(&mut s);
        let whole = window(0, length, 1200.0);
        s.window(&whole).unwrap();
        let a = settled_answer(&mut s);
        assert!(
            a[0]["density"].is_object(),
            "{from}: crowded, {}",
            shape(&a)
        );
        // The column the first read starts in.
        let per = length / 1200;
        let column = READ.start / per * per..(READ.start / per + 1) * per;
        let at = (column.start + column.end) / 2;
        let to = s.apart(0, at, &whole);
        let to = to.as_array().unwrap();
        let w = to[0].as_f64().unwrap() as i64..to[1].as_f64().unwrap() as i64;
        assert!(
            w.start <= at && at < w.end && w.end - w.start < length,
            "{from}: {w:?}"
        );
        s.window(&window(w.start, w.end, 1200.0)).unwrap();
        let a = settled_answer(&mut s);
        let items = a[0]["items"].as_array();
        let items = items.unwrap_or_else(|| panic!("{from}: no boxes in {w:?}, {}", shape(&a)));
        let starts = |i: &Value| i["start"].as_f64().unwrap() as i64;
        assert!(
            items.iter().any(|i| column.contains(&starts(i))),
            "{from}: the column's read among them, {w:?}"
        );
        assert_eq!(
            s.apart(9, at, &whole),
            Value::Null,
            "{from}: no such analysis"
        );
    }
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
                    let rows = lane["density"]["rows"].as_array().unwrap();
                    assert!(rows.is_empty(), "{case} {k} at {from}");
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

/// An answer the view won't draw keeps no lane: after a window asked so, one inside it lays as a
/// fresh session lays it. After the same window asked as drawn, the inner one keeps its lanes: its
/// first frame, on the outer window's second lane, stays there.
#[test]
fn a_window_the_view_wont_draw_leaves_the_kept_lanes_as_they_were() {
    let bytes = recorded(&file("testdata/decoders/cjtag.tickwave"), CJTAG);
    let bind = || {
        let (_, held) = served(bytes.clone());
        Session::bind(held, &tables(CJTAG), vec![]).unwrap()
    };
    let lanes = |answer: &[Value]| -> Vec<(String, u64)> {
        (answer[0]["items"].as_array().unwrap().iter())
            .filter_map(|i| Some((i["key"].to_string(), i["lane"].as_u64()?)))
            .collect()
    };
    let inner = window(12_700, 14_000, 1200.0);
    let after = |drawn: bool| {
        let mut s = bind();
        s.window(&Window {
            drawn,
            ..window(12_000, 14_000, 1200.0)
        })
        .unwrap();
        settled_answer(&mut s);
        s.window(&inner).unwrap();
        lanes(&settled_answer(&mut s))
    };
    let mut fresh = bind();
    fresh.window(&inner).unwrap();
    let fresh = lanes(&settled_answer(&mut fresh));
    assert_eq!(after(false), fresh, "after a window the view won't draw");
    assert_ne!(after(true), fresh, "after a drawn one, its lanes kept");
}

/// cJTAG's frames each meet the next, so they alternate between their row's two lanes: panned by
/// half a window at a time, each frame keeps the lane it took while it stays in the window. Laid
/// afresh, the frames take the first lane by the first one in the window.
#[test]
fn an_item_keeps_its_lane_while_it_stays_in_the_window() {
    let bytes = recorded(&file("testdata/decoders/cjtag.tickwave"), CJTAG);
    // Each item's lanes, by its key, answer after answer: kept from one answer to the next, and
    // each laid afresh in a session bound for it.
    let (mut kept, mut afresh) = (
        BTreeMap::<String, Vec<u64>>::new(),
        BTreeMap::<String, Vec<u64>>::new(),
    );
    let (_, held) = served(bytes.clone());
    let mut s = Session::bind(held, &tables(CJTAG), vec![]).unwrap();
    let laid = |answer: &[Value], into: &mut BTreeMap<String, Vec<u64>>| {
        for item in answer[0]["items"].as_array().unwrap() {
            let Some(lane) = item["lane"].as_u64() else {
                continue;
            };
            let lanes = into.entry(item["key"].to_string()).or_default();
            if lanes.last() != Some(&lane) {
                lanes.push(lane);
            }
        }
    };
    for pan in 0..7 {
        let w = window(12_000 + pan * 1000, 14_000 + pan * 1000, 1200.0);
        s.window(&w).unwrap();
        laid(&settled_answer(&mut s), &mut kept);
        let (_, held) = served(bytes.clone());
        let mut fresh = Session::bind(held, &tables(CJTAG), vec![]).unwrap();
        fresh.window(&w).unwrap();
        laid(&settled_answer(&mut fresh), &mut afresh);
    }
    let moved = |m: &BTreeMap<String, Vec<u64>>| m.iter().filter(|(_, l)| l.len() > 1).count();
    assert!(
        moved(&afresh) > 0,
        "laid afresh, a frame changes lane: {afresh:?}"
    );
    let lanes: std::collections::BTreeSet<u64> = kept.values().flatten().copied().collect();
    assert!(lanes.len() > 1 && kept.len() > 10, "{kept:?}");
    assert_eq!(moved(&kept), 0, "{kept:?}");
}

/// Holds what round one of an open fetches, the magic and the last 32 KiB, then each round
/// `open_ranges` asks for until it asks for none; the rounds after the first. None of the
/// channels' index pages.
fn opened(held: &Arc<Held>, bytes: &[u8]) -> Vec<Vec<(u64, u32)>> {
    opened_reading(held, bytes, &[])
}

/// `opened`, its rounds taking the block index pages of `channels` too.
fn opened_reading(held: &Arc<Held>, bytes: &[u8], channels: &[String]) -> Vec<Vec<(u64, u32)>> {
    let tail = bytes.len().saturating_sub(32 << 10);
    held.add(0, bytes[..12].to_vec());
    held.add(tail as u64, bytes[tail..].to_vec());
    let mut rounds = vec![];
    loop {
        let round = open_ranges(held, channels).unwrap();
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

#[test]
fn the_open_fetches_the_channels_index_pages_with_the_records_head_so_a_plan_takes_one_round() {
    let bytes = synthetic_recorded();
    let rec = Recording::open(Arc::new(bytes.clone()), Cache::new(1 << 20)).unwrap();
    let place = rec.decode_place().unwrap().unwrap();
    let channels = ["SWCLK".to_owned(), "SWDIO".to_owned()];
    let pages: Vec<(u64, u32)> = (channels.iter())
        .flat_map(|n| rec.block_pages(rec.channel(n).unwrap()).unwrap())
        .collect();
    let tail = (bytes.len() - (32 << 10)) as u64;
    assert!(
        !pages.is_empty() && pages.iter().all(|&(o, _)| o < tail),
        "the pages lie before the tail: {pages:?}"
    );
    let (served, held) = served(bytes.clone());
    let rounds = opened_reading(&held, &bytes, &channels);
    let mut round = vec![(place.offset, place.head as u32)];
    round.extend(&pages);
    assert_eq!(rounds, [round], "the pages with the record's head");
    let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
    let w = window(MIDDLE.start, MIDDLE.end, 1200.0);
    let (_, rounds) = fetch_plan(&s, &held, &bytes, &w);
    assert_eq!(rounds, 1, "the frame and the blocks, in one round");
    s.window(&w).unwrap();
    settled_answer(&mut s);
    assert_eq!(
        *served.reads.lock().unwrap(),
        [],
        "the derive read what wasn't fetched"
    );
}

/// Fetches window `w`'s plan into `held` round by round until it is ready; the bytes fetched,
/// and the rounds that took.
fn fetch_plan(s: &Session, held: &Held, bytes: &[u8], w: &Window) -> (u64, usize) {
    fetch_rounds(held, bytes, || s.plan(w).unwrap())
}

/// Fetches what `plan` asks for into `held` round by round until it is ready, as the worker does;
/// the bytes fetched, and the rounds that took.
fn fetch_rounds(held: &Held, bytes: &[u8], mut plan: impl FnMut() -> Value) -> (u64, usize) {
    let mut fetched = 0;
    for round in 1..10 {
        let plan = plan();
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
fn a_chain_over_budget_leaves_the_other_chains_plan_intact() {
    let full = include_str!("../../decoders/recipes/jtag.toml");
    let three = full
        .replace("id = \"jtag\"", "id = \"three\"")
        .replace(", TDO = \"TDO\"", "");
    let file = split_channels(&["TCK", "TMS", "TDI", "TDO"], &[2048, 0, 0, 2048], 32);
    for (recipe, skipped) in [
        (format!("{full}\n{three}"), [true, false]),
        (format!("{three}\n{full}"), [false, true]),
    ] {
        let bytes = recorded_every(&file, &recipe, u64::MAX);
        let (_, held) = served(bytes);
        let mut s = Session::bind(held, &tables(&recipe), vec![]).unwrap();
        let r = s.running();
        let end = r.recording.length();
        let mut expected = (0..3)
            .flat_map(|c| r.recording.block_ranges(c, 0, end).unwrap())
            .collect::<Vec<_>>();
        expected.sort_unstable();
        assert_eq!(expected.len(), 66);
        let asked = escapement_tickwave_present::decoding::Asked {
            window: 0..end,
            width: 1200.,
            per_second: 1e9,
        };
        assert_eq!(r.plan(&asked).unwrap(), expected);
        s.window(&window(0, end, 1200.)).unwrap();
        let answer = settled_answer(&mut s);
        for (i, skip) in skipped.into_iter().enumerate() {
            assert_eq!(answer[i]["skipped"], skip);
        }
    }
}

fn waits(reads: usize) -> Vec<u8> {
    let mut bits = vec![false; 8];
    for _ in 0..reads {
        bits.extend([
            true, false, true, true, true, true, false, true, true, false, true, false, true,
            false, false,
        ]);
    }
    bits.resize(6108, false);
    recorded_bits(&bits, false, PERIOD)
}

fn exact_lane(file: &[u8], recipe: &str) -> Session {
    let (_, held) = served(recorded_every(file, recipe, 512));
    let mut s = Session::bind(held, &tables(recipe), vec![]).unwrap();
    s.window(&window(500_000, 501_000, 970.)).unwrap();
    step_until(&mut s, |s| !s.deriving());
    s
}

const TAP: Key = Key {
    kind: 0,
    anchor: 0,
    disc: 0,
};
const WAIT_RUN: Key = Key {
    kind: 11,
    anchor: 2135,
    disc: 0,
};

fn unknown_end(s: &mut Session, key: Key) {
    let a = s.answer();
    let lane = &a[0];
    assert_eq!(lane["provisional"], false);
    let shown = lane["items"]
        .as_array()
        .expect("selectable boxes")
        .iter()
        .find(|i| i["key"] == json!(key))
        .unwrap();
    assert_eq!(shown["open"], true);
    assert!(
        shown["hover"]
            .as_str()
            .unwrap()
            .ends_with("end not yet known")
    );
    let selected = s.select(0, key);
    assert_eq!(selected.get("end"), Some(&serde_json::Value::Null));
    assert_eq!(selected["frameEnd"], shown["end"]);
    assert_eq!(selected["status"], "end not yet known");
    assert!(
        selected["text"]
            .as_str()
            .unwrap()
            .contains("end not yet known")
    );
    assert!(!selected["when"].as_str().unwrap().contains(" for "));
}

#[test]
fn exact_window_tap_state_at_eof_is_complete_without_a_recorded_end() {
    let file = channels(&["TCK", "TMS", "TDI", "TDO"], &[4000, 0, 0, 0]);
    let mut s = exact_lane(&file, include_str!("../../decoders/recipes/jtag.toml"));
    unknown_end(&mut s, TAP);
    s.window(&window(0, 1_000_250, 100_000.)).unwrap();
    let lane = &settled_answer(&mut s)[0];
    assert_eq!(lane["items"][0]["open"], false);
    let state = s.select(0, TAP);
    assert_eq!(state["status"], "complete");
    assert_eq!(state["end"], json!(null));
    assert_eq!(state["cut"], "recording-end");
    assert_eq!(state["frameEnd"], 1_000_250.);
}

#[test]
fn exact_window_wait_run_has_no_duration_even_after_eof() {
    let mut s = exact_lane(&waits(400), SYNTHETIC);
    unknown_end(&mut s, WAIT_RUN);
    s.window(&window(0, 1_527_260, 100_000.)).unwrap();
    let a = settled_answer(&mut s);
    let run = a[0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["key"]["kind"] == 11)
        .unwrap();
    assert_eq!(run["open"], false);
    assert_eq!(run["end"], 1_501_510.);
    assert_eq!(run["cut"], "recording-end");
    let hover = run["hover"].as_str().unwrap();
    assert!(
        hover.contains("end not recorded (recording ended)") && !hover.contains(" for "),
        "{hover}"
    );
    let sel = s.select(0, WAIT_RUN);
    assert_eq!(
        sel["status"],
        "incomplete: the recording ends before a retry or another request ends it"
    );
    assert_eq!(sel["end"], json!(null));
    assert_eq!(sel["cut"], "recording-end");
    assert!(!sel["when"].as_str().unwrap().contains(" for "));
}

#[test]
fn exact_window_a_wait_run_can_end_before_the_idle_gap_in_view() {
    let mut s = exact_lane(&waits(50), SYNTHETIC);
    unknown_end(&mut s, WAIT_RUN);
    s.window(&window(0, 1_527_260, 100_000.)).unwrap();
    settled_answer(&mut s);
    assert!(s.select(0, WAIT_RUN)["frameEnd"].as_f64().unwrap() < 500_000.);
    s.window(&window(500_000, 501_000, 970.)).unwrap();
    let a = settled_answer(&mut s);
    assert_eq!(a[0]["items"], json!([]));
}

#[test]
fn exact_window_over_budget_keeps_counts_until_one_block_is_visible() {
    let recipe = include_str!("../../decoders/recipes/jtag.toml");
    let file = split_channels(&["TCK", "TMS", "TDI", "TDO"], &[8192, 0, 0, 0], 32);
    let bytes = recorded_every(&file, recipe, u64::MAX);
    let boundary = 200 * 32 * PERIOD;
    for (end, skipped) in [(boundary + 1, true), (boundary, false)] {
        let (reads, held) = served(bytes.clone());
        opened(&held, &bytes);
        let mut s = Session::bind(held.clone(), &tables(recipe), vec![]).unwrap();
        let start = boundary - 32 * PERIOD;
        let w = window(start, end, 1200.);
        let blocks = s.running().recording.block_ranges(0, start, end).unwrap();
        assert_eq!(blocks.len(), 1 + usize::from(skipped));
        reads.reads.lock().unwrap().clear();
        // Both derive from the start. Only one can shrink its visible block count.
        let (bytes_read, _) = fetch_plan(&s, &held, &bytes, &w);
        assert_eq!(bytes_read == 0, skipped);
        s.window(&w).unwrap();
        let a = settled_answer(&mut s);
        assert_eq!(a[0]["skipped"], skipped);
        assert_eq!(a[0]["density"].is_object(), skipped);
        if !skipped {
            unknown_end(&mut s, TAP);
        }
        assert!(reads.reads.lock().unwrap().is_empty());
    }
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
fn an_aliass_derive_from_a_checkpoint_reads_only_what_its_plan_fetched() {
    let bytes = synthetic_recorded();
    // An item in the middle, past the record's first checkpoint.
    let cited = {
        let (_, held) = served(bytes.clone());
        let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
        s.window(&window(MIDDLE.start, MIDDLE.end, 1200.0)).unwrap();
        let a = settled_answer(&mut s);
        let key: Key = serde_json::from_value(a[0]["items"][0]["key"].clone()).unwrap();
        s.select(0, key)["citation"].as_str().unwrap().to_owned()
    };
    let (served, held) = served(bytes.clone());
    opened(&held, &bytes);
    let mut s = Session::bind(
        Arc::clone(&held),
        &tables(SYNTHETIC),
        vec![alias(0, &cited)],
    )
    .unwrap();
    let read = || served.reads.lock().unwrap().clone();
    assert_eq!(read(), [], "the bind read for the alias's derive itself");
    let (planned, rounds) = fetch_rounds(&held, &bytes, || s.plan_cites().unwrap());
    // Both channels' index pages in one round, then the frame and the blocks.
    assert_eq!(
        (rounds, planned > 0),
        (2, true),
        "{planned} bytes in {rounds} rounds"
    );
    settle(&mut s, |s| s.aliases()["markers"][0]["look"] != "pending");
    let a = s.aliases();
    assert_eq!(a["markers"][0]["look"], "current", "{a}");
    assert_eq!(
        read(),
        [],
        "the alias's derive read what its plan didn't fetch"
    );
}

#[test]
fn a_second_session_of_a_file_decodes_none_of_the_blocks_the_first_did() {
    let bytes = synthetic_recorded();
    let place = (Recording::open(Arc::new(bytes.clone()), Cache::new(1 << 20)).unwrap())
        .decode_place()
        .unwrap()
        .unwrap();
    let w = window(MIDDLE.start, MIDDLE.end, 1200.0);
    let with = BindWith::default();
    let (_, held) = served(bytes.clone());
    opened(&held, &bytes);
    let mut first =
        Session::bind_with(Arc::clone(&held), &tables(SYNTHETIC), vec![], with.clone()).unwrap();
    fetch_plan(&first, &held, &bytes, &w);
    first.window(&w).unwrap();
    let answer = settled_answer(&mut first);
    assert!(
        with.cache.bytes() > 0,
        "the first decoded nothing into the cache"
    );
    // The second's bytes hold what an open reads and the record, none of the channels: a block
    // it doesn't find in the cache it reads.
    let (served, held) = served(bytes.clone());
    opened(&held, &bytes);
    let record = place.offset as usize..(place.offset + place.length) as usize;
    held.add(place.offset, bytes[record].to_vec());
    let mut second = Session::bind_with(held, &tables(SYNTHETIC), vec![], with.clone()).unwrap();
    second.window(&w).unwrap();
    assert_eq!(settled_answer(&mut second), answer);
    assert_eq!(
        *served.reads.lock().unwrap(),
        [],
        "the second read blocks the first decoded"
    );
}

#[test]
fn a_session_without_ladders_builds_the_finest_level_alone_and_answers_as_one_with_them() {
    let bytes = synthetic_recorded();
    let w = window(MIDDLE.start, MIDDLE.end, 1200.0);
    // An item in the middle, which a session that has asked for no window doesn't hold.
    let cited = {
        let (_, held) = served(bytes.clone());
        let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
        s.window(&w).unwrap();
        let a = settled_answer(&mut s);
        let key: Key = serde_json::from_value(a[0]["items"][0]["key"].clone()).unwrap();
        s.select(0, key)["citation"].as_str().unwrap().to_owned()
    };
    let bound = |ladders: bool| {
        let (_, held) = served(bytes.clone());
        let with = BindWith {
            ladders,
            ..BindWith::default()
        };
        let mut s = Session::bind_with(held, &tables(SYNTHETIC), vec![], with).unwrap();
        let r = s.running();
        let levels: Vec<usize> = (r.lanes.iter())
            .map(|l| l.overview.as_ref().map_or(0, |o| o.heap().1.len()))
            .collect();
        let given: Vec<bool> = (0..r.lanes.len()).map(|k| r.held(k)).collect();
        if let Record::Read { reading, .. } = &r.record {
            let kept = reading.opened.density_bytes();
            assert_eq!(
                kept, 0,
                "the record's density bytes kept past its overviews"
            );
        }
        // The window to decode the item in, which the counts narrow from the whole recording.
        let found = s.cite(&cited, None)["window"].clone();
        s.window(&w).unwrap();
        (levels, given, found, settled_answer(&mut s))
    };
    let (levels, given, found, answer) = bound(true);
    assert!(levels.iter().all(|&n| n > 1), "{levels:?}");
    assert!(given.iter().all(|&g| g), "the record gives every chain");
    let length = Recording::open(Arc::new(bytes.clone()), Cache::new(1 << 20))
        .unwrap()
        .length() as f64;
    let span = found[1].as_f64().unwrap() - found[0].as_f64().unwrap();
    assert!(
        span < length / 2.0,
        "the citation's window, not narrowed: {found}"
    );
    let (one, given_without, found_without, answered) = bound(false);
    assert_eq!(one, vec![1; levels.len()], "levels built above the finest");
    assert_eq!(given_without, given, "the record gives the same chains");
    assert_eq!(found_without, found, "the citation's window");
    assert_eq!(answered, answer);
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

/// Steps `s` one host step at a time until `done` holds; the steps.
fn step_until(s: &mut Session, done: impl Fn(&Session) -> bool) -> usize {
    for n in 0..100_000 {
        if done(s) {
            return n;
        }
        s.step(&mut || false).unwrap();
    }
    panic!("never done");
}

/// identify-swd's sessions transfer of the probe's read of DP 0x0C, whose label reads its group,
/// and 60 µs about it.
const MEMBER: &str = "sessions/transfer/377278181";
const AROUND_MEMBER: std::ops::Range<i64> = 377_270_000..377_330_000;

/// A step whose time is up as it starts an alias's derive says it ran: the worker steps on for as
/// long as one does, and the alias would stay pending.
#[test]
fn an_alias_resolves_however_short_the_steps_are() {
    let bytes = recorded(&file("web/fixtures/identify-swd.tickwave"), SESSIONS);
    let (_, held) = served(bytes);
    let mut s = Session::bind(held, &tables(SESSIONS), vec![alias(0, MEMBER)]).unwrap();
    while s.step(&mut || false).unwrap()["ran"] == true {}
    let a = s.aliases()["annotations"][0].clone();
    assert_eq!(a["look"], "current", "{a}");
}

/// An alias whose item the chain drawn for the window holds, derived from the record's
/// checkpoint, is current from the record in the step that draws that chain, while its own derive,
/// older, has yet to settle: an inset that found the item there has its label with it. It is the
/// annotation its own derive resolves, its label read through the transfer's group.
#[test]
fn an_alias_is_current_from_the_record_once_the_window_holding_its_item_is_drawn() {
    let bytes = recorded(&file("web/fixtures/identify-swd.tickwave"), SESSIONS);
    let own = {
        let (_, held) = served(bytes.clone());
        let mut s = Session::bind(held, &tables(SESSIONS), vec![alias(0, MEMBER)]).unwrap();
        settle(&mut s, |s| s.aliases()["markers"][0]["look"] != "pending");
        s.aliases()["annotations"][0].clone()
    };
    assert_eq!(own["state"], "current, from the decode record", "{own}");
    let (_, held) = served(bytes);
    let mut s = Session::bind(held, &tables(SESSIONS), vec![alias(0, MEMBER)]).unwrap();
    // The alias's own derive starts at the first step.
    s.step(&mut || false).unwrap();
    assert_eq!(s.aliases()["annotations"][0]["deriving"], true);
    s.window(&window(AROUND_MEMBER.start, AROUND_MEMBER.end, 1200.0))
        .unwrap();
    let steps = step_until(&mut s, |s| !s.deriving());
    let a = s.aliases()["annotations"][0].clone();
    assert_eq!(a["look"], "current", "after {steps} steps: {a}");
    assert_eq!(a, own, "the window's against its own derive's");
    assert!(
        (a["annotation"]["label"].as_str().unwrap()).contains("(one of "),
        "{a}"
    );
}

/// `Served`, the reads that overlap a range of it failing as `kind` until that is taken away.
struct Failing {
    of: Reader,
    at: std::ops::Range<u64>,
    kind: Arc<Mutex<Option<io::ErrorKind>>>,
}

impl Fetch for Failing {
    fn fetch(&self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let hit = offset < self.at.end && self.at.start < offset + len as u64;
        match *self.kind.lock().unwrap() {
            Some(kind) if hit => Err(io::Error::new(kind, "the frame's read failed")),
            _ => self.of.fetch(offset, len),
        }
    }
}

/// What `fetch` reads, with room for little of it: an open's reads of the file's end, which can
/// cover the record's frames, are let go.
fn little_held(fetch: impl Fetch + 'static, size: usize) -> Arc<Held> {
    Arc::new(Held::new(size as u64, Box::new(fetch), 8 << 10))
}

/// The frame of `bytes`' decode record that `span`'s window derives from.
fn frame_of(bytes: &[u8], span: &std::ops::Range<i64>) -> std::ops::Range<u64> {
    let place = (Recording::open(Arc::new(bytes.to_vec()), Cache::new(1 << 20)).unwrap())
        .decode_place()
        .unwrap()
        .unwrap();
    let held = little_held(Reader(served(bytes.to_vec()).0), bytes.len());
    let s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
    let w = window(span.start, span.end, 1200.0);
    let mut frames = vec![];
    fetch_rounds(&held, bytes, || {
        let plan = s.plan(&w).unwrap();
        for r in plan["ranges"].as_array().unwrap() {
            let (o, l) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap());
            if (place.offset..place.offset + place.length).contains(&o) {
                frames.push(o..o + l);
            }
        }
        plan
    });
    assert_eq!(frames.len(), 1, "{frames:?}");
    frames.remove(0)
}

/// A read of a checkpoint's frame that fails says nothing of the record: a window derives from the
/// checkpoint once the frame can be read.
#[test]
fn a_checkpoints_frame_that_couldnt_be_read_leaves_the_record_in_use() {
    let bytes = synthetic_recorded();
    let w = window(MIDDLE.start, MIDDLE.end, 1200.0);
    let from_record = |s: &mut Session| {
        let a = settled_answer(s);
        assert_eq!(a[0]["provisional"], false, "{}", s.record_line());
        a[0]["items"].clone()
    };
    let expected = {
        let (_, held) = served(bytes.clone());
        let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
        s.window(&w).unwrap();
        from_record(&mut s)
    };
    for kind in [io::ErrorKind::WouldBlock, io::ErrorKind::Other] {
        let failing = Failing {
            of: Reader(served(bytes.clone()).0),
            at: frame_of(&bytes, &MIDDLE),
            kind: Arc::default(),
        };
        let fails = Arc::clone(&failing.kind);
        let held = little_held(failing, bytes.len());
        let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
        *fails.lock().unwrap() = Some(kind);
        s.window(&w).unwrap();
        // Bytes that come later are waited for. Any other failure holds no window up: the pass goes
        // on for it.
        let waits = kind == io::ErrorKind::WouldBlock;
        settle(&mut s, |s| !s.deriving());
        assert_eq!(s.deriving(), waits, "{kind}");
        let line = s.record_line();
        assert!(!line.to_string().contains("broken"), "{kind}: {line}");
        *fails.lock().unwrap() = None;
        if !waits {
            s.window(&w).unwrap();
        }
        assert_eq!(from_record(&mut s), expected, "{kind}");
    }
}

/// Bytes of a frame that arrived and don't decode do break the record; the aliases it was deriving
/// then go to the pass, and none is left deriving for a view to wait on.
#[test]
fn an_alias_deriving_from_a_record_that_breaks_goes_to_the_pass() {
    let mut bytes = synthetic_recorded();
    let cited = {
        let (_, held) = served(bytes.clone());
        let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
        s.window(&window(MIDDLE.start, MIDDLE.end, 1200.0)).unwrap();
        let a = settled_answer(&mut s);
        let key: Key = serde_json::from_value(a[0]["items"][0]["key"].clone()).unwrap();
        s.select(0, key)["citation"].as_str().unwrap().to_owned()
    };
    let late = 40_000_000..40_100_000;
    let (whole, broken) = (frame_of(&bytes, &MIDDLE), frame_of(&bytes, &late));
    assert_ne!(whole, broken);
    bytes[broken.start as usize..broken.end as usize].fill(0x5a);
    let (_, held) = served(bytes);
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![alias(0, &cited)]).unwrap();
    s.step(&mut || false).unwrap();
    let deriving = |s: &Session| s.aliases()["annotations"][0]["deriving"].clone();
    assert_eq!(deriving(&s), true, "{}", s.aliases());
    s.window(&window(late.start, late.end, 1200.0)).unwrap();
    assert_ne!(s.record_line(), Value::Null, "the record should be broken");
    s.step(&mut || false).unwrap();
    assert_eq!(deriving(&s), false, "{}", s.aliases());
    settle(&mut s, |s| s.aliases()["markers"][0]["look"] != "pending");
    assert_eq!(
        s.aliases()["markers"][0]["look"],
        "current",
        "{}",
        s.aliases()
    );
}

/// The SWD example's sidecar includes a generator named `swd`: SWD a reader adds takes `swd-2`,
/// which the tables are written with and its items cited by. With no generator it takes `swd`.
#[test]
fn an_analysis_added_takes_no_name_a_generator_of_the_sidecar_has() {
    let swd = json!({"add": [{"id": "swd", "decoder": "swd", "version": 1, "label": null, "inputs": {"SWCLK": "SWCLK", "SWDIO": "SWDIO"}, "settings": {}}]});
    let added = |generators: &[&str]| {
        let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
        let with = BindWith {
            generators: generators.iter().map(|g| (*g).to_owned()).collect(),
            ..BindWith::default()
        };
        let mut s = Session::bind_with(held, &[], vec![], with).unwrap();
        s.change(&swd).unwrap();
        s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
        let a = settled_answer(&mut s);
        let key: Key = serde_json::from_value(a[0]["items"][0]["key"].clone()).unwrap();
        let citation = s.select(0, key)["citation"].as_str().unwrap().to_owned();
        (s.recipe_text(), citation)
    };
    let (text, citation) = added(&["swd"]);
    assert!(text.contains("id = \"swd-2\"\n"), "{text}");
    let (bare, plain) = added(&[]);
    assert!(bare.contains("id = \"swd\"\n"), "{bare}");
    assert_eq!(plain.split_once('/').unwrap().0, "swd");
    assert_eq!(citation, plain.replacen("swd/", "swd-2/", 1));
}

/// A page's recipe is what its tables say. One that takes the name of a generator of the sidecar
/// is refused as the sidecar's check refuses it, whether its tables would be added a change at a
/// time, on an empty decode, or bound afresh, leaving out the analysis bound; the decode and its
/// recipe as they were.
#[test]
fn a_recipe_taking_a_generators_name_is_refused_added_or_bound_afresh() {
    let swd = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\ninputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }\n";
    for bound in [vec![], tables(SYNTHETIC)] {
        let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
        let with = BindWith {
            generators: vec!["swd".to_owned()],
            ..BindWith::default()
        };
        let mut s = Session::bind_with(held, &bound, vec![], with).unwrap();
        let before = s.recipe_text();
        let got = s.set_recipe(swd);
        assert_eq!(
            (got, s.recipe_text()),
            (
                Err("decode \"swd\": a generator in the sidecar has this name".to_owned()),
                before
            ),
            "{} bound",
            bound.len()
        );
    }
}

/// Every transfer `recipe`'s analysis `wire` decodes over `bytes`, each by its citation, from a
/// whole decode that keeps every item.
fn every_transfer(bytes: &[u8], recipe: &str) -> Vec<String> {
    use escapement_tickwave_decode::{HostOptions, Span, Tick};
    let rec = Arc::new(Recording::open(Arc::new(bytes.to_vec()), Cache::new(64 << 20)).unwrap());
    let all = [Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }];
    let mut host = (Recipe::parse(recipe).unwrap())
        .bind(&registry(), &rec, &all, HostOptions::default())
        .unwrap()
        .host;
    host.run_until(|_| false).unwrap();
    let a = host.index("wire").unwrap();
    let kind = host.definition(a).schema.kind_id("transfer").unwrap();
    (host.store(a).items().values())
        .filter(|i| i.id.kind == kind)
        .map(|i| format!("wire/transfer/{}", i.id.anchor))
        .collect()
}

/// `mirror`, a copy of a session's `aliases`, with `changed`, what `aliases_changed` gave,
/// taken in, as the page takes them in.
fn take_changed(mirror: &mut Value, changed: &Value) -> usize {
    let changed = changed.as_array().unwrap();
    for c in changed {
        let at = c["at"].as_u64().unwrap() as usize;
        mirror["markers"][at] = c["marker"].clone();
        mirror["lines"][at] = c["line"].clone();
        mirror["annotations"][at] = c["annotation"].clone();
    }
    changed.len()
}

/// The aliases a session gives as they change (`aliases_changed`), taken into a copy of the
/// bind's, are its aliases as they are (`aliases`): through a pass, or the derives from a decode
/// record, a setting changed and set back, the analysis bound afresh on other inputs and on its
/// own again, a citation watched, and every analysis left out. Over the pass it gives each alias
/// a few times at most, however many steps change some alias.
#[test]
fn the_aliases_changed_keep_a_copy_of_the_aliases_exact_and_grow_with_the_aliases() {
    for (bytes, derives) in [
        (synthetic(2000, false), false),
        (synthetic_recorded(), true),
    ] {
        aliases_changed_over(bytes, derives);
    }
}

/// The aliases changed over `bytes`, whose aliases resolve through derives from its record where
/// `derives`.
fn aliases_changed_over(bytes: Vec<u8>, derives: bool) {
    let every = every_transfer(&bytes, SYNTHETIC);
    let step = every.len() / 100;
    let mut cited: Vec<String> = every.iter().step_by(step).take(100).cloned().collect();
    cited.push("wire/transfer/1".into());
    let aliases = (cited.iter().enumerate())
        .map(|(place, c)| alias(place, c))
        .collect();
    let (_, held) = served(bytes);
    let mut s = Session::bind(held, &tables(SYNTHETIC), aliases).unwrap();
    let mut mirror = s.aliases();
    assert_eq!(
        s.aliases_changed(),
        json!([]),
        "the bind's answer has them all"
    );
    let (mut given, mut changed_steps, mut steps, mut deriving) = (0, 0, 0, false);
    loop {
        let stepped = s.step(&mut || false).unwrap();
        steps += 1;
        if stepped["changed"] == true {
            changed_steps += 1;
        }
        given += take_changed(&mut mirror, &s.aliases_changed());
        // Done once a step neither ran nor changed anything: a first step that starts the
        // aliases' derives runs nothing.
        let done = stepped["ran"] == false && stepped["changed"] == false;
        if steps % 16 == 0 || done {
            assert_eq!(mirror, s.aliases(), "after step {steps}");
        }
        // The derives from the record mark an alias as deriving, pending, while they run.
        if (mirror["annotations"].as_array().unwrap().iter()).any(|a| a["deriving"] == true) {
            deriving = true;
        }
        if done {
            break;
        }
    }
    let looks = |a: &Value| {
        (a["markers"].as_array().unwrap().iter())
            .map(|m| m["look"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let mut want = vec!["current".to_owned(); 100];
    want.push("missing".into());
    assert_eq!(looks(&mirror), want);
    assert_eq!(deriving, derives);
    assert!(
        given <= 3 * cited.len() && changed_steps > 20,
        "{given} given over {changed_steps} steps that changed some alias, of {steps}"
    );
    // A setting changed, then set back: the chain decodes again, its aliases pending again. Its
    // inputs swapped, then set back: bound afresh each time.
    let swapped = SYNTHETIC.replace(
        "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }",
        "inputs = { SWCLK = \"SWDIO\", SWDIO = \"SWCLK\" }",
    );
    assert_ne!(swapped, SYNTHETIC);
    for text in [
        with_turnaround(SYNTHETIC, 2),
        SYNTHETIC.to_owned(),
        swapped,
        SYNTHETIC.to_owned(),
    ] {
        s.set_recipe(&text).unwrap();
        take_changed(&mut mirror, &s.aliases_changed());
        assert_eq!(mirror, s.aliases(), "{text}");
        for _ in 0..64 {
            s.step(&mut || false).unwrap();
            take_changed(&mut mirror, &s.aliases_changed());
        }
        assert_eq!(mirror, s.aliases(), "stepped after {text}");
    }
    // A citation watched joins none of them.
    assert!(s.watch(&every[1]));
    take_changed(&mut mirror, &s.aliases_changed());
    assert_eq!(mirror, s.aliases(), "watched");
    // Every table left out: bound afresh, with nothing to cite.
    s.set_recipe("").unwrap();
    take_changed(&mut mirror, &s.aliases_changed());
    assert_eq!(mirror, s.aliases(), "bound afresh");
    assert_eq!(looks(&mirror), vec!["missing".to_owned(); 101]);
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
    let w = window(MIDDLE.start, MIDDLE.end, 1200.);
    let e = s.window(&w).unwrap_err();
    assert!(e.contains("503"), "{e}");
    // With the index available, the failure moves to the step reading a wire block.
    served.fail.store(false, Ordering::Relaxed);
    s.window(&w).unwrap();
    served.fail.store(true, Ordering::Relaxed);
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

/// The worker draws a window again where a step says it changed: a step that drew it and then failed
/// on a pass's read leaves that to the next.
#[test]
fn a_window_drawn_by_a_step_that_then_fails_is_told_by_the_next() {
    let (served, held) = served(synthetic(2000, true));
    let w = window(MIDDLE.start, MIDDLE.end, 1200.);
    let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
    // Its blocks held, as the worker fetches them ahead, and none of the pass's.
    loop {
        let plan = s.plan(&w).unwrap();
        for r in plan["ranges"].as_array().unwrap() {
            let (at, len) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap());
            held.add(at, served.bytes[at as usize..(at + len) as usize].to_vec());
        }
        if plan["ready"] == true {
            break;
        }
    }
    s.window(&w).unwrap();
    assert!(s.deriving());
    served.fail.store(true, Ordering::Relaxed);
    s.step(&mut || true).unwrap_err();
    assert!(!s.deriving());
    served.fail.store(false, Ordering::Relaxed);
    assert_eq!(s.step(&mut || false).unwrap()["changed"], true);
}

/// Where the pass's bytes aren't here yet, a step ends with what it drew and the panel's indexes
/// read, for the worker to go on with meanwhile.
#[test]
fn a_step_whose_bytes_arent_here_yet_tells_what_it_drew() {
    let bytes = synthetic(2000, true);
    let w = window(MIDDLE.start, MIDDLE.end, 1200.);
    let failing = Failing {
        of: Reader(served(bytes.clone()).0),
        at: 0..u64::MAX,
        kind: Arc::default(),
    };
    let fails = Arc::clone(&failing.kind);
    let held = Arc::new(Held::new(bytes.len() as u64, Box::new(failing), 64 << 20));
    let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
    fetch_plan(&s, &held, &bytes, &w);
    s.window(&w).unwrap();
    assert!(s.deriving());
    *fails.lock().unwrap() = Some(io::ErrorKind::WouldBlock);
    let stepped = s.step(&mut || true).unwrap();
    assert!(!s.deriving());
    assert_eq!(
        stepped,
        json!({"ran": true, "changed": true, "reading": false})
    );
    // Nothing is left that it can do.
    assert_eq!(s.step(&mut || true).unwrap()["ran"], false);
}

/// A change is made or refused whole: where only the window's own read fails, the change is made,
/// the window is still deriving, and the steps ask for it again.
#[test]
fn a_change_whose_window_cant_be_read_is_made_and_the_steps_ask_again() {
    let (served, held) = served(synthetic_recorded());
    let w = window(MIDDLE.start, MIDDLE.end, 1200.);
    let mut s = Session::bind(held, &[], vec![]).unwrap();
    s.window(&w).unwrap();
    served.fail.store(true, Ordering::Relaxed);
    s.set_recipe(SYNTHETIC).unwrap();
    assert_eq!(s.analyses()["analyses"].as_array().unwrap().len(), 1);
    assert!(s.deriving());
    let e = s.step(&mut || true).unwrap_err();
    assert!(e.contains("503"), "{e}");
    assert!(s.deriving());
    served.fail.store(false, Ordering::Relaxed);
    assert!(
        !settled_answer(&mut s)[0]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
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

/// The record lines in plain words beside the worker's: without a record, the pass as it goes
/// and done; with one, the analysis it gives, then one a setting change takes from it.
#[test]
fn the_record_lines_are_said_plainly_beside_the_workers_words() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let line = s.record_line_said();
    assert!(
        (line["said"].as_str().unwrap()).starts_with("Decoding from the start, ")
            && line["said"]
                .as_str()
                .unwrap()
                .ends_with(" %, as the recording has no decode record"),
        "{line}"
    );
    assert_eq!(line["worker"], s.record_line());
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    passed(&mut s);
    assert_eq!(
        s.record_line_said(),
        json!({"said": "Decoded from the start, as the recording has no decode record", "worker": "decode record: none; decoded"})
    );
    assert_eq!(
        s.analyses()["analyses"][0]["recordSaid"],
        "From the pass, as the recording has no decode record."
    );
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    assert_eq!(
        s.analyses()["analyses"][0]["recordSaid"],
        "From the recording's decode record."
    );
    assert_eq!(s.record_line_said(), Value::Null);
    s.change(&json!({"settings": {"analysis": "wire", "values": {"turnaround": 2}}}))
        .unwrap();
    let a = s.analyses();
    assert!(
        a["analyses"][0]["record"]
            .as_str()
            .unwrap()
            .starts_with("decode record: not used, stale, "),
        "{}",
        a["analyses"][0]["record"]
    );
    assert_eq!(
        a["analyses"][0]["recordSaid"],
        "From the pass, as the decode record was made for other settings."
    );
    let said = s.record_line_said()["said"].as_str().unwrap().to_owned();
    assert!(
        said.starts_with("SWD: decoding from the start, ")
            && said.ends_with(", as the decode record was made for other settings"),
        "{said}"
    );
}

#[test]
fn a_citation_finds_its_item_with_its_span_or_says_why_not() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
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

    let found = s.cite(&citation, None);
    assert_eq!(found["analysis"], 0);
    assert_eq!(found["key"], sel["key"]);
    assert_eq!(found["anchor"].as_f64(), Some(key.anchor as f64));
    assert_eq!(found["selected"]["citation"], citation.as_str());
    assert_eq!(found["why"], Value::Null);

    let unbound = s.cite("nowire/transfer/1", None);
    assert_eq!(unbound["analysis"], Value::Null);
    let why = unbound["why"].as_str().unwrap();
    assert!(
        why.starts_with("nowire/transfer/1: ") && why.contains("isn't decoded"),
        "{why}"
    );
    assert!(
        s.cite("wire/nokind/1", None)["why"]
            .as_str()
            .unwrap()
            .contains("has no kind")
    );
    let missing = s.cite("wire/transfer/1", None);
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
        let c = s.cite(citation, None);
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
        let again = s.cite(citation, None);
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

/// With a record, from the whole recording at a narrow view's width: the window a citation
/// answers for 1000 points is one the record's overview draws at 240, so a view that narrow
/// derives nothing there and misses the item; asked with the view's own window and width, it
/// answers one the view derives, and the item is there.
#[test]
fn a_citation_asked_with_the_views_width_answers_a_window_that_view_derives() {
    let length = 523_583_100;
    let (transfer, part) = read_citations();
    let bytes = recorded(&file("web/fixtures/identify-swd.tickwave"), SWD);
    let whole = window(0, length, 240.0);
    let span = |c: &Value| {
        let w = c["window"].as_array().unwrap();
        (w[0].as_f64().unwrap() as i64, w[1].as_f64().unwrap() as i64)
    };
    for citation in [transfer.as_str(), part.as_str()] {
        let fresh = || {
            let (_, held) = served(bytes.clone());
            Session::bind(held, &tables(SWD), vec![]).unwrap()
        };
        // Asked before any window, at no width of the view's own.
        let mut s = fresh();
        let (a, b) = span(&s.cite(citation, None));
        s.window(&window(a, b, 240.0)).unwrap();
        settled_answer(&mut s);
        assert!(
            s.running().skipped[0].is_some(),
            "{citation}: {a}..{b} derived at 240"
        );
        assert_eq!(
            s.cite(citation, None)["selected"],
            Value::Null,
            "{citation}"
        );
        // Asked with the view's.
        let mut s = fresh();
        let c = s.cite(citation, Some(&whole));
        assert_eq!(
            c["selected"],
            Value::Null,
            "{citation}: decoded before any window"
        );
        let (a, b) = span(&c);
        s.window(&window(a, b, 240.0)).unwrap();
        settled_answer(&mut s);
        let again = s.cite(citation, Some(&window(a, b, 240.0)));
        assert_eq!(
            again["selected"]["citation"], citation,
            "{citation}: {a}..{b}: {again}"
        );
        // The view's window and width over the window asked last, elsewhere and wider, as where
        // the view's hasn't reached the worker yet.
        let mut s = fresh();
        s.window(&window(0, 1_000_000, 1000.0)).unwrap();
        settled_answer(&mut s);
        let c = s.cite(citation, Some(&whole));
        assert_eq!(
            span(&c),
            (a, b),
            "{citation}: the window asked last over the view's"
        );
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

/// The recipe as TOML, its settings changed, an analysis added and one left out, then set back:
/// the alias's chain differs from the recording's, then doesn't; the record gives both analyses
/// whole again.
#[test]
fn a_recipe_sets_settings_adds_and_leaves_out_analyses() {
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
    let ids = |s: &Session| -> Vec<String> {
        (s.analyses()["analyses"].as_array().unwrap().iter())
            .map(|a| a["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let added = format!(
        "{SWD}\n[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = {{ clock = \"SWCLK\" }}\n"
    );
    s.set_recipe(&added).unwrap();
    assert_eq!(ids(&s), ["wire", "adi", "clock"]);
    assert!(
        !s.recipe_text().contains("turnaround"),
        "SWD's setting taken back"
    );
    let left_out = SWD
        .split("\n[[decode]]\nid = \"adi\"")
        .next()
        .unwrap()
        .to_owned();
    s.set_recipe(&left_out).unwrap();
    assert_eq!(ids(&s), ["wire"]);
    s.set_recipe(&text).unwrap();
    assert_eq!(ids(&s), ["wire", "adi"]);
    assert_eq!(s.alias_state("cited-0")["differs"], false);
    assert!(!s.recipe_text().contains("turnaround"));
    let from: Vec<Value> = (s.analyses()["analyses"].as_array().unwrap().iter())
        .map(|a| a["from"].clone())
        .collect();
    assert_eq!(from, ["record", "record"]);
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

/// Tables refused, wherever in them: a decoder or version the registry hasn't, a channel the
/// recording hasn't, a port with none, a decoder stacked on one it can't read, and settings a
/// decoder refuses, though the tables before them are fine. Every table is checked before any is
/// made, so the decode is left as it was; so is an add through the decoder dialog's change whose
/// second analysis is refused.
#[test]
fn a_recipe_refused_changes_nothing() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let text = s.recipe_text();
    let table = |id: &str, decoder: &str, inputs: &str| {
        format!(
            "\n[[decode]]\nid = \"{id}\"\ndecoder = \"{decoder}\"\nversion = 1\ninputs = {{ {inputs} }}\n"
        )
    };
    let refused = [
        (
            SWD.replacen("version = 1", "version = 2", 1),
            "wire: no decoder swd of major version 2",
        ),
        (
            format!("{SWD}{}", table("x", "nope", "clock = \"SWCLK\"")),
            "x: no decoder nope",
        ),
        (
            format!("{SWD}{}", table("x", "clock", "clock = \"NOPE\"")),
            "x: the recording has no channel NOPE",
        ),
        (
            format!("{SWD}{}", table("x", "swd", "SWCLK = \"SWCLK\"")),
            "x: port SWDIO needs a channel",
        ),
        (
            format!(
                "{SWD}{}",
                table("x", "mem-ap", "accesses = { analysis = \"wire\" }")
            ),
            "x: no input takes wire, an analysis of swd",
        ),
        (
            with_idr(&turnaround(2), "4294967296"),
            "adi: setting idr does not take that value",
        ),
    ];
    for (tables, words) in &refused {
        let why = s.set_recipe(tables).unwrap_err();
        assert_eq!(s.recipe_text(), text, "nothing made: {why}");
        assert!(why.starts_with(words), "{why}");
    }
    assert_eq!(s.analyses()["analyses"][0]["from"], "record");
    // The tab's add of a stack, its second analysis on a channel there isn't.
    let stack = json!([
        {"id": "c1", "decoder": "clock", "version": 1, "label": null, "inputs": {"clock": "SWCLK"}, "settings": {}},
        {"id": "c2", "decoder": "clock", "version": 1, "label": null, "inputs": {"clock": "NOPE"}, "settings": {}},
    ]);
    s.change(&json!({"add": stack})).unwrap();
    let a = s.analyses();
    assert_eq!(a["refused"], "c2: the recording has no channel NOPE");
    assert_eq!(a["analyses"].as_array().unwrap().len(), 2, "c1 not added");
}

/// A table whose id stays with other inputs replaces the analysis, bound afresh: an alias of
/// its item resolves against the new one, missing here, its wire read the other way round, and
/// so does one of an analysis reading it. One of an analysis left out goes missing. Set back,
/// both are current again.
#[test]
fn a_table_replaced_under_its_id_takes_its_aliases_with_it() {
    let (transfer, access) = (first_read(), first_access());
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let aliases = vec![alias(0, &transfer), alias(1, &access)];
    let mut s = Session::bind(held, &tables(SWD), aliases).unwrap();
    let looks = |s: &Session| ["cited-0", "cited-1"].map(|id| s.alias_state(id)["look"].clone());
    let resolved = |s: &mut Session| {
        settle(s, |s| !looks(s).contains(&json!("pending")));
        looks(s)
    };
    assert_eq!(resolved(&mut s), [json!("current"), json!("current")]);
    let swapped = SWD.replace(
        "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }",
        "inputs = { SWCLK = \"SWDIO\", SWDIO = \"SWCLK\" }",
    );
    s.set_recipe(&swapped).unwrap();
    assert!(s.recipe_text().contains("SWCLK = \"SWDIO\""));
    assert_eq!(resolved(&mut s), [json!("missing"), json!("missing")]);
    let left_out = SWD
        .split("\n[[decode]]\nid = \"adi\"")
        .next()
        .unwrap()
        .to_owned();
    s.set_recipe(&left_out).unwrap();
    let state = s.alias_state("cited-1");
    assert_eq!(state["look"], "missing", "{state}");
    s.set_recipe(SWD).unwrap();
    assert_eq!(resolved(&mut s), [json!("current"), json!("current")]);
}

/// The reader's settings a "use the recording's settings" control keeps go with any other
/// change, so "use my settings" undoes only that control's change. The toolbar's control
/// takes the tables back whole, an analysis the reader added gone, and keeps the reader's as the
/// reference's does: either control puts them back.
#[test]
fn another_change_lets_go_of_the_readers_settings_a_control_kept() {
    let cited = first_read();
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![alias(0, &cited)]).unwrap();
    let mine = |s: &Session| s.alias_state("cited-0")["mine"].as_bool().unwrap();
    s.set_recipe(&turnaround(2)).unwrap();
    s.use_recording("cited-0", true).unwrap();
    assert!(mine(&s));
    // ADIv5's setting, from the tab.
    let idr = json!({"settings": {"analysis": "adi", "values": {"idr": ["0x24770011"]}}});
    s.change(&idr).unwrap();
    assert!(!mine(&s), "the tab's change lets it go");
    let now = s.recipe_text();
    s.use_recording("cited-0", false).unwrap();
    assert_eq!(s.recipe_text(), now, "nothing to put back");
    // The same through recipe.
    s.set_recipe(&turnaround(3)).unwrap();
    s.use_recording("cited-0", true).unwrap();
    s.set_recipe(&turnaround(2)).unwrap();
    assert!(!mine(&s), "the page's recipe lets it go");
    // The tab's control: the tables back whole, a clock the reader added gone, then back.
    let added = format!(
        "{}\n[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = {{ clock = \"SWCLK\" }}\n",
        turnaround(2)
    );
    s.set_recipe(&added).unwrap();
    let readers = s.recipe_text();
    s.use_recording_all(true).unwrap();
    assert!(mine(&s), "kept, as the reference's line says");
    assert!(!s.recipe_text().contains("clock") && !s.recipe_text().contains("turnaround"));
    assert_eq!(s.analyses()["analyses"][0]["from"], "record");
    // The reference's control puts the reader's back as well as the tab's would.
    s.use_recording("cited-0", false).unwrap();
    assert_eq!(s.recipe_text(), readers);
    assert!(!mine(&s));
    s.use_recording_all(true).unwrap();
    s.use_recording_all(false).unwrap();
    assert_eq!(s.recipe_text(), readers);
}

/// The toolbar's control is told whether the reader's analyses differ from those the tables
/// bound: a setting that decodes otherwise, one added or one left out does; a setting put back,
/// even written out where the tables left it to its default, doesn't. While the control holds the
/// reader's, it says so.
#[test]
fn the_tab_is_told_whether_the_readers_analyses_differ_from_the_recordings() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let state = |s: &Session| {
        let a = s.analyses();
        (
            a["differs"].as_bool().unwrap(),
            a["mine"].as_bool().unwrap(),
        )
    };
    assert_eq!(state(&s), (false, false));
    // A whole number's bounds in its notation, for the tab to set its value as wide as the widest.
    let setting = |a: &Value, k: usize, name: &str| {
        (a["analyses"][k]["settings"].as_array().unwrap().iter())
            .find(|x| x["name"] == name)
            .unwrap()
            .clone()
    };
    let a = s.analyses();
    assert_eq!(setting(&a, 0, "turnaround")["bounds"], json!(["1", "4"]));
    assert_eq!(setting(&a, 1, "idr")["bounds"], json!(["-1", "0xFFFFFFFF"]));
    let turnaround =
        |n: i64| json!({"settings": {"analysis": "wire", "values": {"turnaround": n}}});
    s.change(&turnaround(2)).unwrap();
    assert_eq!(state(&s), (true, false));
    s.change(&turnaround(1)).unwrap();
    assert_eq!(state(&s), (false, false), "the default again");
    let clock = json!({"add": [{"id": "clock", "decoder": "clock", "version": 1, "label": null,
        "inputs": {"clock": "SWCLK"}, "settings": {}}]});
    s.change(&clock).unwrap();
    assert_eq!(state(&s), (true, false), "one added");
    s.use_recording_all(true).unwrap();
    assert_eq!(
        state(&s),
        (false, true),
        "the tables back, the reader's kept"
    );
    s.use_recording_all(false).unwrap();
    assert_eq!(state(&s), (true, false));
    s.change(&json!({"remove": "clock"})).unwrap();
    assert_eq!(state(&s), (false, false), "the one added left out again");
    s.change(&json!({"remove": "adi"})).unwrap();
    assert_eq!(state(&s), (true, false), "one of the tables' left out");
    s.set_recipe(SWD).unwrap();
    assert_eq!(state(&s), (false, false), "the tables again");
    s.set_recipe(&SWD.replace(
        "SWCLK = \"SWCLK\", SWDIO = \"SWDIO\"",
        "SWCLK = \"SWDIO\", SWDIO = \"SWCLK\"",
    ))
    .unwrap();
    assert_eq!(state(&s), (true, false), "an id bound otherwise");
}

/// The clock's share, a decimal: the tables' `share = 2` reads as 2, a typed 0.5 is taken and its
/// table writes it as the float TOML writes back, and more places than it takes is refused, by its
/// label, with what it takes.
#[test]
fn a_decimal_setting_is_shown_typed_and_written_in_as_few_places() {
    let clock = "[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = { clock = \"SWCLK\" }\nsettings = { share = 2 }\n";
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(clock), vec![]).unwrap();
    let share = |s: &Session| {
        let a = s.analyses();
        let x = (a["analyses"][0]["settings"].as_array().unwrap().iter())
            .find(|x| x["name"] == "share")
            .unwrap()
            .clone();
        (a, x)
    };
    let (_, x) = share(&s);
    assert_eq!(
        (
            &x["type"],
            &x["text"],
            &x["defaultText"],
            &x["bounds"],
            &x["places"]
        ),
        (
            &json!("decimal"),
            &json!("2"),
            &json!("2"),
            &json!(["0", "100"]),
            &json!(2)
        ),
        "{x}"
    );
    assert_eq!(
        x["recorded"],
        Value::Null,
        "the tables' 2 is the 2 it holds"
    );
    // 2 typed is the tables' 2: nothing differs from them.
    s.change(&json!({"settings": {"analysis": "clock", "values": {"share": "2"}}}))
        .unwrap();
    let (a, _) = share(&s);
    assert_eq!(
        (&a["refused"], &a["differs"]),
        (&Value::Null, &json!(false))
    );
    s.change(&json!({"settings": {"analysis": "clock", "values": {"share": "0.5"}}}))
        .unwrap();
    let (a, x) = share(&s);
    assert_eq!((&a["refused"], &x["text"]), (&Value::Null, &json!("0.5")));
    assert_eq!(a["tables"][0]["settings"]["share"], json!(0.5));
    assert!(
        s.recipe_text().contains("share = 0.5"),
        "{}",
        s.recipe_text()
    );
    // The tables' value, as the page sends a table back: 0.5 a JSON number.
    let table = a["tables"][0].clone();
    let text = s.recipe_text();
    s.change(&json!({"settings": {"analysis": "clock", "values": {"share": "0.125"}}}))
        .unwrap();
    let (a, _) = share(&s);
    assert_eq!(
        a["refused"],
        "Group share, %: A number from 0 to 100, with at most 2 decimal places."
    );
    assert_eq!(s.recipe_text(), text, "nothing made");
    let mut s = Session::bind(
        served(file("web/fixtures/identify-swd.tickwave")).1,
        &tables(clock),
        vec![],
    )
    .unwrap();
    s.change(&json!({"remove": "clock"})).unwrap();
    s.change(&json!({"add": [table]})).unwrap();
    let (a, x) = share(&s);
    assert_eq!(
        (&a["refused"], &x["text"]),
        (&Value::Null, &json!("0.5")),
        "{a}"
    );
}

/// A reader's values through the tab's change: typed in the setting's notation, or junk, which
/// is refused with what the setting takes and changes nothing, whatever it is.
#[test]
fn a_readers_values_are_taken_typed_or_refused() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let set = |s: &mut Session, id: &str, name: &str, v: Value| {
        s.change(&json!({"settings": {"analysis": id, "values": {name: v}}}))
            .unwrap();
        s.analyses()
    };
    let a = set(&mut s, "wire", "turnaround", json!(" 0x3 "));
    assert_eq!(
        (
            a["refused"].clone(),
            a["tables"][0]["settings"]["turnaround"].clone()
        ),
        (Value::Null, json!(3))
    );
    let a = set(&mut s, "adi", "idr", json!(["0x2477_0011", 5]));
    assert_eq!(a["tables"][1]["settings"]["idr"], json!([0x2477_0011, 5]));
    let setting = |a: &Value, k: usize, name: &str| {
        (a["analyses"][k]["settings"].as_array().unwrap().iter())
            .find(|x| x["name"] == name)
            .unwrap()
            .clone()
    };
    let idr = setting(&a, 1, "idr");
    assert_eq!(idr["text"], json!(["0x24770011", "0x00000005"]), "{idr}");
    let text = s.recipe_text();
    let big = "9".repeat(10_000);
    for junk in [
        json!("abc"),
        json!("0x"),
        json!(""),
        json!(big),
        json!(1.5),
        json!(9),
        json!(true),
        json!({"x": 1}),
        json!(null),
        json!([1]),
    ] {
        let a = set(&mut s, "wire", "turnaround", junk.clone());
        assert_eq!(
            a["refused"], "Turnaround cycles: A whole number from 1 to 4.",
            "{junk}"
        );
        assert_eq!(s.recipe_text(), text, "nothing made: {junk}");
    }
    let rows = vec![json!(0); 300];
    for junk in [json!(["zz"]), json!([1.5]), json!("0x1"), json!(rows)] {
        let a = set(&mut s, "adi", "idr", junk.clone());
        assert!(
            a["refused"]
                .as_str()
                .unwrap()
                .starts_with("APs' IDRs: At most 256 whole numbers"),
            "{junk}: {}",
            a["refused"]
        );
    }
    assert_eq!(s.recipe_text(), text);
}

/// A check binds what it checks over the bytes the decode holds: analyses added on a channel and
/// on another analysis, and one stacked on those, plan no read the decode hasn't made. The record
/// gives the chain whole, so the decode holds the window's blocks and few others.
#[test]
fn a_check_reads_nothing_the_decode_has_not() {
    let (_, held) = served(recorded(&synthetic(2000, true), SYNTHETIC));
    let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
    s.window(&window(MIDDLE.start, MIDDLE.end, 1200.0)).unwrap();
    settled_answer(&mut s);
    let rec = &s.running().recording;
    let blocks: Vec<(u64, u32)> = (["SWCLK", "SWDIO"].iter())
        .flat_map(|&c| (rec.block_ranges(rec.channel(c).unwrap(), 0, rec.length())).unwrap())
        .collect();
    let unheld = (blocks.iter()).filter(|&&(o, l)| !held.holds(o, l.into()));
    assert!(
        unheld.count() * 2 > blocks.len(),
        "the decode holds most of the recording's blocks"
    );
    let with = Recipe::parse(&format!(
        "{SWD}\n[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = {{ clock = \"SWCLK\" }}\n\n[[decode]]\nid = \"mem\"\ndecoder = \"mem-ap\"\nversion = 1\ninputs = {{ accesses = {{ analysis = \"adi\" }} }}\n"
    ))
    .unwrap();
    held.planning();
    s.running().check(&with).unwrap();
    // A plan refuses an unheld read rather than fetching it, so none is made either.
    assert_eq!(held.planned(), vec![], "no read planned");
}

/// `synthetic(2000, true)` with its decode record written in with no checkpoint, as the CLI
/// writes one for a recording this short: its overview's buckets far wider than a window zoomed
/// in, and no window derived from it.
fn spread_unspaced() -> Vec<u8> {
    static FILE: OnceLock<Vec<u8>> = OnceLock::new();
    (FILE.get_or_init(|| recorded_every(&synthetic(2000, true), SYNTHETIC, 1 << 40))).clone()
}

/// A window derived from the record's checkpoints stops once nothing more starts in it, and leaves
/// a TAP state open across its end open, whatever is stacked on it. One that reads as far as the
/// state's end gives it.
#[test]
fn a_recorded_window_gives_the_end_of_a_tap_state_it_reads_as_far_as() {
    let recipe = include_str!("../../decoders/recipes/cjtag-adi.toml");
    let bytes = recorded_every(&channels(&["TCKC", "TMSC"], &[4000, 0]), recipe, 512);
    let (_, held) = served(bytes);
    let mut s = Session::bind(held, &tables(recipe), vec![]).unwrap();
    for (start, open) in [(500_000, true), (999_000, false)] {
        s.window(&window(start, start + 1_000, 970.0)).unwrap();
        let answer = settled_answer(&mut s);
        assert_eq!(answer[1]["provisional"], false);
        let state = &answer[1]["items"][0];
        assert_eq!(
            (&state["start"], &state["open"]),
            (&json!(0.0), &json!(open))
        );
        let end = state["end"].as_f64().unwrap();
        assert_eq!(end == 1_000_250.0, !open, "{end}");
    }
}

#[test]
fn an_open_tap_state_and_select_context_do_not_delay_the_window() {
    let (_, held) = served(channels(&["TCKC", "TMSC"], &[4000, 0]));
    let recipe = include_str!("../../decoders/recipes/cjtag-adi.toml");
    let mut s = Session::bind(held, &tables(recipe), vec![]).unwrap();
    s.window(&window(500_000, 501_000, 970.0)).unwrap();
    step_until(&mut s, |s| !s.deriving());
    assert_eq!(s.taken(), json!([0, 1, 2, 3, 4]));
    let r = s.running();
    let c = r.chains[0].drawn.as_ref().unwrap();
    assert!(c.provisional);
    let run = |k: usize| r.host.window_run(c.id, r.lanes[k].id).unwrap();
    assert!(run(0).consumed() < r.recording.length(), "read to the end");
    assert_eq!(run(1).store().earliest_open(), Some(499_000));
    assert_eq!(run(3).store().earliest_open(), Some(499_000));
}

/// A setting changed decodes the window on screen at once, provisional until the pass behind it
/// reaches it (A5): the overview the record gave, which the lane keeps as its estimate, counts a
/// window inside one of its buckets as the whole bucket, and mustn't skip it. Once the pass has
/// finished, short of the end of a window at the recording's end, the window is exact.
#[test]
fn a_changed_setting_decodes_the_window_at_once_provisional() {
    let (_, held) = served(spread_unspaced());
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    let end = s.running().recording.length();
    let w = end - 60_000..end;
    s.window(&window(w.start, w.end, 970.0)).unwrap();
    assert!(
        !settled_answer(&mut s)[0]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(s.analyses()["analyses"][0]["from"], "record");
    // The record's count of the items no part of another: the transfers and what stands alone.
    let p = s.progress();
    assert_eq!(
        (p[0]["done"].clone(), p[0]["items"].as_u64()),
        (Value::Null, Some(4003))
    );
    s.set_recipe(&with_turnaround(SYNTHETIC, 2)).unwrap();
    // A step at a time, until the window has derived; the pass far behind it.
    let mut a = s.answer();
    for _ in 0..50 {
        if a[0]["deriving"] == false && a[0]["items"].as_array().is_some_and(|i| !i.is_empty()) {
            break;
        }
        s.step(&mut || false).unwrap();
        a = s.answer();
    }
    let settled = s.progress()[0]["settled"].as_f64().unwrap_or(0.0);
    assert!(
        settled < w.start as f64,
        "the pass behind the window: {settled}"
    );
    let done = s.progress()[0]["done"].as_f64().unwrap();
    assert!((0.0..0.5).contains(&done), "{done}");
    assert_eq!(
        (a[0]["skipped"].clone(), a[0]["provisional"].clone()),
        (json!(false), json!(true)),
        "{}",
        a[0]
    );
    assert!(!a[0]["items"].as_array().unwrap().is_empty());
    settle(&mut s, |_| false);
    let p = s.progress();
    assert!(p[0]["finished"].is_number());
    assert_eq!(p[0]["done"], Value::Null);
    assert!(p[0]["items"].as_u64().unwrap() > 0);
    let a = s.answer();
    assert_eq!(
        (a[0]["provisional"].clone(), a[0]["deriving"].clone()),
        (json!(false), json!(false)),
        "exact once the pass has finished"
    );
    assert!(!a[0]["items"].as_array().unwrap().is_empty());
}

/// What the decoder dialog can add, from the registry and the analyses there: each wire decoder and
/// preset as tables on the recording's channels, and each decoder reading an analysis here that
/// doesn't already; and a recipe that adds two, the reader before the one it reads, binds each
/// after the one it reads.
#[test]
fn the_tab_is_told_what_it_can_add_and_a_recipe_adds_in_the_order_they_read() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let a = s.analyses();
    let offer = |says: &str| {
        let mut all = a["add"].as_array().unwrap().iter();
        all.find(|o| o["says"] == says)
    };
    let swd = offer("SWD").unwrap();
    assert_eq!(
        swd["tables"][0]["inputs"],
        json!({"SWCLK": "SWCLK", "SWDIO": "SWDIO"}),
        "{swd}"
    );
    assert_eq!(offer("ADIv5 on SWD"), None, "it reads SWD already");
    let mem = &offer("MEM-AP on ADIv5").unwrap()["tables"][0];
    assert_eq!(mem["inputs"], json!({"accesses": {"analysis": "adi"}}));
    assert_eq!(offer("MEM-AP on SWD"), None);
    let preset = offer("SWD, ADIv5, MEM-AP").unwrap();
    assert_eq!(
        preset["tables"][0]["inputs"],
        json!({"SWCLK": "SWCLK", "SWDIO": "SWDIO"})
    );
    let added = format!(
        "{SWD}\n[[decode]]\nid = \"mem\"\ndecoder = \"mem-ap\"\nversion = 1\ninputs = {{ accesses = {{ analysis = \"adi2\" }} }}\n\n[[decode]]\nid = \"adi2\"\ndecoder = \"adiv5\"\nversion = 1\ninputs = {{ transfers = {{ analysis = \"wire\" }} }}\n"
    );
    s.set_recipe(&added).unwrap();
    let ids: Vec<Value> = (s.analyses()["analyses"].as_array().unwrap().iter())
        .map(|a| a["id"].clone())
        .collect();
    assert_eq!(ids, ["wire", "adi", "adi2", "mem"]);
}

/// A form starts its ports on the channels the page shows under their names.
#[test]
fn a_form_starts_its_ports_by_the_names_the_page_shows() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &[], vec![]).unwrap();
    let inputs = |s: &Session| {
        let a = s.analyses();
        let add = a["add"].as_array().unwrap();
        let swd = add.iter().find(|o| o["says"] == "SWD").unwrap();
        swd["tables"][0]["inputs"].clone()
    };
    let as_recorded = json!({"SWCLK": "SWCLK", "SWDIO": "SWDIO"});
    assert_eq!(inputs(&s), as_recorded);
    let shown = [("SWCLK", "swdio"), ("SWDIO", "probe/SWCLK")];
    s.set_names(shown.map(|(c, n)| (c.into(), n.into())).into());
    assert_eq!(inputs(&s), json!({"SWCLK": "SWDIO", "SWDIO": "SWCLK"}));
    s.set_names(Default::default());
    assert_eq!(inputs(&s), as_recorded);
}

/// A citation a page cites directly, watched: resolved as an alias with no fields of its own, so a
/// reference to it has its line, its label and its control, and drawn in no lane, marker or line.
#[test]
fn a_watched_citation_resolves_as_an_alias_drawn_nowhere() {
    let cited = first_read();
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    assert_eq!(s.alias_state(&cited), Value::Null);
    assert!(s.watch(&cited));
    assert!(!s.watch(&cited), "once");
    settle(&mut s, |s| s.alias_state(&cited)["look"] == "current");
    let state = s.alias_state(&cited);
    // Its own label is none: the item's alone.
    let label = state["label"].as_str().unwrap().to_owned();
    assert!(!label.is_empty() && !label.starts_with("cited"), "{state}");
    assert_eq!(state["line"], format!("current: {label}"));
    assert_eq!(state["differs"], false);
    let aliases = s.aliases();
    for list in ["markers", "lines", "annotations"] {
        assert_eq!(aliases[list], json!([]), "{list}");
    }
    // The reader's settings lose nothing here, but differ; the control puts them back.
    s.set_recipe(&turnaround(2)).unwrap();
    assert_eq!(s.alias_state(&cited)["differs"], true);
    s.use_recording(&cited, true).unwrap();
    let state = s.alias_state(&cited);
    assert_eq!(
        (state["differs"].clone(), state["mine"].clone()),
        (json!(false), json!(true))
    );
    assert!(!s.recipe_text().contains("turnaround"));
    // A recipe that leaves ADIv5 out binds the rest afresh: the citation is still watched, and
    // still drawn nowhere.
    let left_out = SWD
        .split("\n[[decode]]\nid = \"adi\"")
        .next()
        .unwrap()
        .to_owned();
    s.set_recipe(&left_out).unwrap();
    assert_ne!(
        s.alias_state(&cited),
        Value::Null,
        "watched through the rebind"
    );
    settle(&mut s, |s| s.alias_state(&cited)["look"] == "current");
    assert_eq!(s.alias_state(&cited)["label"], label.as_str());
    let aliases = s.aliases();
    for list in ["markers", "lines", "annotations"] {
        assert_eq!(aliases[list], json!([]), "{list}");
    }
}

/// The nearest stretch a row counts items in, either way from a tick, from the record's overview:
/// past the first WAIT, the second's; back from between the first two transfers, the first's; back
/// from the first transfer's start, the bucket holding the tick before it, which holds that start
/// too, as nothing in its row comes earlier; past the last WAIT, none, and the counts say so for the
/// whole recording.
#[test]
fn a_rows_nearest_stretch_comes_from_the_records_overview() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let kinds = s.analyses()["analyses"][0]["kinds"].clone();
    let kind = |name: &str| {
        (kinds.as_array().unwrap().iter())
            .position(|k| k == name)
            .unwrap() as u16
    };
    let span = |v: &Value| {
        let end = |i: usize| v["stretch"][i].as_f64().unwrap_or_else(|| panic!("{v}"));
        (end(0), end(1))
    };
    let wait = s.stretch(0, kind("wait"), 379_068_160, true);
    let (a, b) = span(&wait);
    assert!(a <= 380_384_379.0 && 380_384_379.0 < b, "{wait}");
    assert_eq!(wait["whole"], true);
    // The first transfer, Read DP 0x00, starts at 377 094 557; the second at 377 230 478.
    let first = 377_094_557;
    let between = s.stretch(0, kind("transfer"), 377_200_000, false);
    let (a, b) = span(&between);
    assert!(a <= first as f64 && (first as f64) < b, "{between}");
    let before = s.stretch(0, kind("transfer"), first, false);
    let (a, b) = span(&before);
    assert!(a <= first as f64 && (first as f64) < b, "{before}");
    let past = s.stretch(0, kind("wait"), 389_400_000, true);
    assert_eq!(past, json!({"stretch": null, "whole": true}));
}

/// Those of the window, for a look past what a track draws there: every kind that isn't hidden, each
/// where the list has it.
#[test]
fn the_windows_items_are_those_that_meet_it() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    lists(&mut s, &listing(0, &[1], 0..500_000_000, Near::Row(0)));
    let place = |i: &Value| [&i["key"], &i["start"], &i["end"], &i["frameEnd"]].map(Value::clone);
    let every = rows_there(&s);
    let meets = |r: &&Value| {
        let (start, end) = (r["start"].as_f64().unwrap(), r["end"].as_f64().unwrap());
        start < READ.end as f64 && end.max(start + 1.0) > READ.start as f64
    };
    let expected: Vec<_> = every.iter().filter(meets).map(place).collect();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    assert!(s.items(0, &[1]).is_empty(), "not decoded yet");
    settled_answer(&mut s);
    let items = s.items(0, &[1]);
    assert!(!items.is_empty() && items.iter().all(|i| i["analysis"] == 0));
    assert_eq!(items.iter().map(place).collect::<Vec<_>>(), expected);
}

/// A list kept to a stretch has the items that meet it, whatever window the view shows, and is gone
/// once it is let go.
#[test]
fn a_list_has_what_meets_its_stretch_whatever_the_window() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    let ask = |of| listing(0, &[], of, Near::Row(0));
    lists(&mut s, &ask(0..500_000_000));
    let stretch = 380_000_000..381_000_000;
    let meets = |r: &&Value| {
        let (start, end) = (r["start"].as_f64().unwrap(), r["end"].as_f64().unwrap());
        start < stretch.end as f64 && end.max(start + 1.0) > stretch.start as f64
    };
    let every = rows_there(&s);
    let expected: Vec<&Value> = every.iter().filter(meets).collect();
    assert!(expected.len() > 10, "{} of {}", expected.len(), every.len());
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    settled_answer(&mut s);
    let asked = ask(stretch.clone());
    assert_eq!(s.list_on(Some(&asked)), Ok(true));
    let at = s.listing();
    assert_ne!(at["state"], "listed", "decoded on request, not at once");
    assert_eq!(s.list(at["n"].as_u64().unwrap(), 0..1, None), Value::Null);
    let at = lists(&mut s, &asked);
    assert_eq!((&at["whole"], &at["exact"]), (&json!(true), &json!(false)));
    let there = rows_there(&s);
    assert_eq!(there.iter().collect::<Vec<_>>(), expected);
    let (lie, of) = (
        s.list_spans(at["n"].as_u64().unwrap(), 0),
        json!({"rows": there}),
    );
    assert_eq!(lie, spans(&of));
    s.list_on(None).unwrap();
    assert_eq!(s.listing(), Value::Null);
}

/// Without a record, a list of what the pass hasn't reached waits for it, nothing counting its items
/// before then, and has them once it has.
#[test]
fn a_list_ahead_of_the_pass_waits_for_it() {
    let (_, held) = served(synthetic(2000, false));
    let mut s = Session::bind(held, &tables(SYNTHETIC), vec![]).unwrap();
    s.window(&window(MIDDLE.start, MIDDLE.end, 1200.0)).unwrap();
    let ask = listing(0, &[], MIDDLE, Near::Row(0));
    s.list_on(Some(&ask)).unwrap();
    assert_eq!(s.listing()["state"], "waiting");
    assert_eq!(lists(&mut s, &ask)["state"], "listed");
    assert!(!rows_there(&s).is_empty());
}

/// `synthetic(2000, false)` with room for so many items in a list, its bytes fetched as the worker
/// does.
fn with_room(items: u64) -> Session {
    let (_, held) = served(synthetic(2000, false));
    let with = BindWith {
        list_at_most: items,
        ..BindWith::default()
    };
    let mut s = Session::bind_with(held, &tables(SYNTHETIC), vec![], with).unwrap();
    passed(&mut s);
    s
}

/// All of `synthetic(2000, false)` on the axis.
fn all_of_it() -> std::ops::Range<i64> {
    let file = Arc::new(synthetic(2000, false));
    let opened = Recording::open(file, Cache::new(64 << 20));
    0..opened.unwrap().length()
}

/// A list too long to decode at once has the rows around the ones in sight, wherever that is: those
/// a decode of it all has there, and it says by the counts how many come before them. The part it
/// had answers until the next one is there. Asked again it has as many more around those as it may
/// hold.
#[test]
fn a_long_list_has_the_rows_around_those_in_sight() {
    // Those of the row that stands for it, as the page lists them.
    let hidden: Vec<u16> = (1..32).collect();
    let long = all_of_it();
    let ask = |near| listing(0, &hidden, long.clone(), near);
    let mut whole = with_room(u64::MAX);
    assert_eq!(lists(&mut whole, &ask(Near::Row(0)))["whole"], true);
    let every = rows_there(&whole);
    assert!(every.len() > 3000, "{}", every.len());

    let mut s = with_room(400);
    let start = |n: usize| every[n]["start"].as_f64().unwrap();
    let last = every.len() - 1;
    let mut before: Option<Value> = None;
    for (near, n) in [
        (Near::Row(0), 0),
        (Near::Row(1500), 1500),
        (Near::Row(1700), 1700),
        (Near::Time(start(2600) as i64), 2600),
        (Near::Row(u64::MAX), last),
        (Near::Time(0), 0),
    ] {
        assert_eq!(s.list_on(Some(&ask(near))), Ok(true), "{near:?}");
        if let Some(was) = &before {
            let still = s.list(was["n"].as_u64().unwrap(), 0..1, None);
            assert!(still.is_object(), "{near:?}: the rows it had");
        }
        let has = |s: &Session, at: &Value| {
            let edge = |name: &str| at[name].as_u64().unwrap() as usize;
            let (first, end) = (edge("first"), edge("end"));
            assert_eq!(at["total"], every.len(), "{at}");
            assert_eq!((&at["whole"], &at["exact"]), (&json!(false), &json!(true)));
            assert!(first <= n && n < end, "{n} in {at}");
            assert!(end - first < 400, "{at}");
            assert_eq!(rows_there(s), every[first..end], "{near:?}");
            end - first
        };
        let at = lists(&mut s, &ask(near));
        let close = has(&s, &at);
        assert_eq!(at["more"], true, "{at}");
        assert_eq!(s.list_on(Some(&ask(near))), Ok(true), "{near:?}");
        assert!(s.list(at["n"].as_u64().unwrap(), 0..1, None).is_object());
        let on = lists(&mut s, &ask(near));
        assert!(has(&s, &on) > 2 * close, "{on} for {at}");
        assert_eq!(on["more"], false, "{on}");
        if let Some(was) = before.replace(on) {
            let gone = s.list(was["n"].as_u64().unwrap(), 0..1, None);
            assert_eq!(gone, Value::Null, "let go once the next is there");
        }
        // Asked for what it has, it goes on with that.
        assert_eq!(
            s.list_on(Some(&ask(Near::Row(n as u64)))),
            Ok(false),
            "{near:?}"
        );
    }
    // By the counts, a row of the whole starts in the stretch of the recording they say.
    let counts = s.list_counts(100);
    assert_eq!((counts.len(), counts[100]), (101, every.len() as f64));
    for (k, pair) in counts.windows(2).enumerate() {
        let edge = |k: usize| (long.end as f64 * k as f64 / 100.0).floor();
        let there = |r: &&Value| {
            let start = r["start"].as_f64().unwrap();
            edge(k) <= start && start < edge(k + 1)
        };
        let has = every.iter().filter(there).count() as f64;
        assert!(
            (has - (pair[1] - pair[0])).abs() < 5.0,
            "{k}: {has} of {pair:?}"
        );
    }
}

/// While more of a long list comes, the rows there are will do for a sight among them; one that has left
/// them has its own first.
#[test]
fn a_sight_that_leaves_the_rows_there_are_does_not_wait_for_many() {
    let hidden: Vec<u16> = (1..32).collect();
    let ask = |n| listing(0, &hidden, all_of_it(), Near::Row(n));
    let mut s = with_room(400);
    let near = lists(&mut s, &ask(1500));
    assert_eq!(s.list_on(Some(&ask(1500))), Ok(true));
    let far = s.listing();
    let past = near["end"].as_u64().unwrap() + 5;
    assert!(past + 10 < far["end"].as_u64().unwrap(), "{far}");
    assert_eq!(s.list_on(Some(&ask(1510))), Ok(false));
    assert_eq!(s.listing()["at"], far["at"]);
    assert_eq!(s.list_on(Some(&ask(past))), Ok(true));
    let (its, at) = (&s.listing()["at"], &far["at"]);
    assert!(its[0].as_i64() > at[0].as_i64(), "{its} in {at}");
    assert!(its[1].as_i64() < at[1].as_i64(), "{its} in {at}");
}

/// What may be held goes for the list there is: with less it is let go and comes back a part, with more
/// it has all its rows, and `list_keeps` said so before. A decode bound again keeps to it.
#[test]
fn a_list_holds_what_the_session_is_told_it_may() {
    let hidden: Vec<u16> = (1..32).collect();
    let ask = listing(0, &hidden, all_of_it(), Near::Row(1500));
    let mut s = with_room(u64::MAX);
    let window = MIDDLE;
    let every = s.list_keeps(Some("wire"), &window, 0)["all"]
        .as_u64()
        .unwrap();
    for (items, whole) in [(400, false), (u64::MAX, true)] {
        s.set_list_at_most(items);
        if !whole {
            assert_eq!(s.listing(), Value::Null);
        }
        for again in [false, true] {
            if again {
                s.set_shape(vec![]).unwrap();
                passed(&mut s);
            }
            let at = lists(&mut s, &ask);
            assert_eq!(at["whole"], whole, "{items}: {at}");
            let keeps = s.list_keeps(Some("wire"), &window, 40);
            assert_eq!(keeps["all"], every);
            assert_eq!(keeps["rows"] == every, whole, "{keeps}");
            // One in the bucket at a column's edge is in both.
            let columns = keeps["columns"].as_array().unwrap().iter();
            let sum = columns.map(|n| n.as_u64().unwrap()).sum::<u64>();
            assert!((every..every + 40).contains(&sum), "{sum}");
        }
    }
    // Of none that is named, the longest.
    let clock = json!({"id": "clock", "decoder": "clock", "version": 1, "label": null, "inputs": {"clock": "SWCLK"}, "settings": {}});
    assert_eq!(s.change(&json!({"add": [clock]})), Ok(true));
    let up = json!({"move": {"analysis": "clock", "to": 0}});
    assert_eq!(s.change(&up), Ok(true));
    s.set_shape(vec![]).unwrap();
    passed(&mut s);
    let of = |id| s.list_keeps(id, &window, 0);
    let [clock, wire] = ["clock", "wire"].map(|id| of(Some(id)));
    assert!(clock["all"].as_u64() < wire["all"].as_u64(), "{clock}");
    assert_eq!(
        (&clock["analysis"], &wire["analysis"]),
        (&json!(0), &json!(1))
    );
    assert_eq!(of(None), wire);
}

/// Values are written as the reader has them in the rows of the list, in the items drawn and in what is
/// selected, and a find goes by them; in a decode bound again too, and in one bound so.
#[test]
fn values_are_written_as_the_reader_has_them() {
    let of = |s: &mut Session| {
        s.window(&window(MIDDLE.start, MIDDLE.end, 1200.0)).unwrap();
        let drawn = json!(settled_answer(s)).to_string();
        lists(s, &listing(0, &[], MIDDLE, Near::Row(0)));
        let rows = rows_there(s);
        let key: Key = serde_json::from_value(rows[5]["key"].clone()).unwrap();
        let card = json!(s.select(0, key)).to_string();
        [drawn, json!(rows).to_string(), card]
    };
    let (_, held) = served(synthetic(2000, false));
    let bind = |values| {
        let with = BindWith {
            values,
            ..BindWith::default()
        };
        Session::bind_with(Arc::clone(&held), &tables(SYNTHETIC), vec![], with).unwrap()
    };
    let mut s = bind(Notation::Hex);
    passed(&mut s);
    for text in of(&mut s) {
        assert!(text.contains("0x"), "{text}");
    }
    let typed = "0x";
    let finds = |s: &mut Session| {
        while s.search(Find)["over"] == false {
            settle(s, Session::search_waits);
            if s.search_waits() {
                let plan = s.search_plan().unwrap();
                read_on(s, &plan);
            }
        }
        s.search(Find)["found"].as_u64()
    };
    s.find(Some("wire"), None, typed, vec![]);
    assert!(finds(&mut s) > Some(0));
    let begun = s.search(Find)["n"].as_u64();
    s.write_values(Notation::Decimal);
    assert_eq!(finds(&mut s), Some(0));
    assert_ne!(s.search(Find)["n"].as_u64(), begun);
    let decimal = of(&mut s);
    for text in &decimal {
        assert!(!text.contains("0x"), "{text}");
    }
    s.set_shape(vec![]).unwrap();
    passed(&mut s);
    assert_eq!(of(&mut s), decimal);
    let mut other = bind(Notation::Decimal);
    passed(&mut other);
    assert_eq!(of(&mut other), decimal);
}

/// Read through for a file, a long list has every row that one decoded whole has, as the page
/// writes them; and stopped, it reads no further.
#[test]
fn all_rows_of_a_long_list_are_read_for_a_file() {
    let hidden: Vec<u16> = (1..32).collect();
    let ask = listing(0, &hidden, all_of_it(), Near::Row(0));
    let mut whole = with_room(u64::MAX);
    lists(&mut whole, &ask);
    let every = rows_there(&whole);
    let mut s = with_room(400);
    lists(&mut s, &ask);
    s.read_all();
    let (mut text, mut rows, mut takes, mut lie) = (String::new(), 0, 0, vec![]);
    loop {
        let some = s.take_all();
        text += some["text"].as_str().expect("being read");
        lie.extend(some["spans"].as_array().unwrap().iter().map(|t| t.as_f64()));
        rows += some["rows"].as_u64().unwrap();
        takes += usize::from(some["rows"] != 0);
        if some["share"] == 1.0 {
            break;
        }
        s.step(&mut || false).unwrap();
        if s.search_waits() {
            let plan = s.search_plan().unwrap();
            read_on(&mut s, &plan);
        }
    }
    let line = |r: &Value| r["tabbed"].as_str().unwrap().to_owned() + "\n";
    assert_eq!(text, every.iter().map(line).collect::<String>());
    assert_eq!(rows, every.len() as u64);
    let ends = |r: &Value| ["start", "frameEnd"].map(|end| r[end].as_f64());
    assert_eq!(lie, every.iter().flat_map(ends).collect::<Vec<_>>());
    assert!(takes > 3, "{takes} pieces");
    assert_eq!(s.take_all(), Value::Null);
    s.read_all();
    s.drop_all();
    assert_eq!(s.take_all(), Value::Null);
    assert_eq!(s.listing()["state"], "listed", "the rows it has stay");
}

/// Runs `s`'s search `which` to its end as the worker does, fetching each piece's plan into `held`
/// before the search reads it; the bytes each piece fetched, and where it ended.
fn search_over(s: &mut Session, which: SearchFor, held: &Held, bytes: &[u8]) -> Vec<(u64, f64)> {
    let mut pieces = vec![];
    for _ in 0..10_000 {
        settle(s, Session::search_waits);
        if s.search(which)["over"] != false {
            return pieces;
        }
        let mut plan = Value::Null;
        let (fetched, _) = fetch_rounds(held, bytes, || {
            plan = s.search_plan().unwrap();
            plan.clone()
        });
        pieces.push((fetched, read_on(s, &plan)));
    }
    panic!("never over");
}

fn find_over(s: &mut Session, held: &Held, bytes: &[u8]) -> Vec<(u64, f64)> {
    search_over(s, Find, held, bytes)
}

fn errors_over(s: &mut Session, held: &Held, bytes: &[u8]) -> Vec<(u64, f64)> {
    search_over(s, Errors, held, bytes)
}

/// The rows a find has found: each one's key and what it says.
fn found_rows(s: &Session, hidden: &[u16]) -> Vec<(Value, String)> {
    let narrowed = Narrowed {
        hidden: hidden.to_vec(),
        ..Narrowed::default()
    };
    let page = s.found(Find, narrowed, 0..100_000, None);
    let rows = page["rows"].as_array().unwrap();
    assert_eq!(page["total"], rows.len());
    (rows.iter())
        .map(|r| (r["key"].clone(), r["label"].as_str().unwrap().to_owned()))
        .collect()
}

/// `synthetic_recorded` with its channels in many blocks, bound with `with`, the window its pass
/// is held for answered, and what the open fetched held.
fn many_blocks(with: BindWith) -> (Arc<Served>, Arc<Held>, Session) {
    static FILE: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = FILE.get_or_init(|| recorded_every(&synthetic(2000, true), SYNTHETIC, 1 << 9));
    let (served, held) = served(bytes.clone());
    let channels = ["SWCLK".to_owned(), "SWDIO".to_owned()];
    opened_reading(&held, bytes, &channels);
    let mut s = Session::bind_with(Arc::clone(&held), &tables(SYNTHETIC), vec![], with).unwrap();
    let w = window(MIDDLE.start, MIDDLE.end, 1200.0);
    fetch_plan(&s, &held, bytes, &w);
    s.window(&w).unwrap();
    settled_answer(&mut s);
    settle(&mut s, |_| false);
    (served, held, s)
}

/// A find reads the capture in pieces of no more bytes than asked for, each fetched before it is
/// read; and finds what one piece over the whole does, matches that lie in two pieces' blocks too.
#[test]
fn a_find_reads_only_what_its_plans_fetched_and_finds_across_its_pieces() {
    let whole = {
        let (served, held, mut s) = many_blocks(BindWith::default());
        assert!(s.find(Some("wire"), None, "ap ok dp ok", vec![]));
        let pieces = find_over(&mut s, &held, &served.bytes);
        assert_eq!(pieces.len(), 1, "{pieces:?}");
        found_rows(&s, &[])
    };
    // Each AP read with the RDBUFF read after it.
    assert_eq!(whole.len(), 2000);
    let with = BindWith {
        find_bytes: 16 << 10,
        ..BindWith::default()
    };
    let (served, held, mut s) = many_blocks(with);
    let reads = served.count.load(Ordering::Relaxed);
    assert!(s.find(Some("wire"), None, "ap ok dp ok", vec![]));
    let pieces = find_over(&mut s, &held, &served.bytes);
    assert!(pieces.len() > 4, "{pieces:?}");
    assert!(pieces.iter().all(|p| p.0 <= 16 << 10), "{pieces:?}");
    assert_eq!(
        served.count.load(Ordering::Relaxed),
        reads,
        "read before it was fetched: {:?}",
        served.reads.lock().unwrap()
    );
    assert_eq!(found_rows(&s, &[]), whole);
}

/// While a view's window derives, a find begins no piece, fetched or not.
#[test]
fn a_find_lets_the_window_go_first() {
    let with = BindWith {
        find_bytes: 16 << 10,
        ..BindWith::default()
    };
    let (served, held, mut s) = many_blocks(with);
    assert!(s.find(Some("wire"), None, "read", vec![]));
    settle(&mut s, Session::search_waits);
    let plan = s.search_plan().unwrap();
    for r in plan["ranges"].as_array().unwrap() {
        let (o, l) = (r[0].as_u64().unwrap(), r[1].as_u64().unwrap());
        held.add(o, served.bytes[o as usize..(o + l) as usize].to_vec());
    }
    s.window(&window(40_000_000, 40_100_000, 1200.0)).unwrap();
    read_on(&mut s, &plan);
    let mut steps = 0;
    while s.deriving() {
        s.step(&mut || false).unwrap();
        steps += 1;
        assert!(
            !s.deriving() || s.search(Find)["at"] == 0.0,
            "the find went on after {steps} steps, the window underived"
        );
    }
    assert!(steps > 0);
    // A piece that waits for the List's span begins once that is let go.
    settle(&mut s, Session::search_waits);
    let plan = || s.search_plan().unwrap();
    fetch_rounds(&held, &served.bytes, plan);
    let plan = plan();
    let ask = listing(0, &[], 10_000_000..10_100_000, Near::Row(0));
    s.list_on(Some(&ask)).unwrap();
    let to = read_on(&mut s, &plan);
    assert!(s.search(Find)["at"].as_f64().unwrap() < to);
    s.list_on(None).unwrap();
    settle(&mut s, Session::search_waits);
    assert_eq!(s.search(Find)["at"], to);
    find_over(&mut s, &held, &served.bytes);
    assert_eq!(found_rows(&s, &[]).len(), 4000);
}

/// Text typed while a find runs replaces it: the rows are the last text's alone, and none are
/// looked for where nothing is typed.
#[test]
fn the_last_text_typed_is_the_one_found() {
    let with = BindWith {
        find_bytes: 16 << 10,
        ..BindWith::default()
    };
    let (served, held, mut s) = many_blocks(with);
    assert!(s.find(Some("wire"), None, "read", vec![]));
    settle(&mut s, Session::search_waits);
    let n = s.search(Find)["n"].clone();
    fetch_rounds(&held, &served.bytes, || s.search_plan().unwrap());
    let plan = s.search_plan().unwrap();
    read_on(&mut s, &plan);
    settle(&mut s, Session::search_waits);
    assert!(!found_rows(&s, &[]).is_empty());
    assert!(s.find(Some("wire"), None, "0x23000012", vec![]));
    assert_ne!(s.search(Find)["n"], n);
    assert_eq!(found_rows(&s, &[]), []);
    find_over(&mut s, &held, &served.bytes);
    let rows = found_rows(&s, &[]);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].1.starts_with("Write"), "{rows:?}");
    assert!(!s.find(Some("wire"), None, "  ", vec![]));
    assert_eq!(s.search(Find), Value::Null);
    assert_eq!(s.found(Find, Narrowed::default(), 0..10, None), Value::Null);
    assert_eq!(s.search_plan().unwrap()["of"]["to"], Value::Null);
}

/// A changed setting finds the same text again over the analyses as they now decode, as does a
/// recipe bound afresh; and one that leaves the analysis out drops the find.
#[test]
fn a_changed_decode_finds_again() {
    let (served, held, mut s) = many_blocks(BindWith::default());
    s.find(Some("wire"), None, "read", vec![]);
    find_over(&mut s, &held, &served.bytes);
    let before = found_rows(&s, &[]);
    assert_eq!(before.len(), 4000);
    let n = s.search(Find)["n"].clone();
    s.set_recipe(&with_turnaround(SYNTHETIC, 2)).unwrap();
    assert_ne!(s.search(Find)["n"], n);
    assert_eq!(s.search(Find)["found"], 0);
    find_over(&mut s, &held, &served.bytes);
    assert_ne!(found_rows(&s, &[]), before, "read on another turnaround");
    s.set_recipe(&with_turnaround(SYNTHETIC, 1)).unwrap();
    find_over(&mut s, &held, &served.bytes);
    assert_eq!(found_rows(&s, &[]), before);
    s.set_shape(vec![shaped("SWCLK", 0, Some((24_000_000, 48_000_000)))])
        .unwrap();
    find_over(&mut s, &held, &served.bytes);
    let kept = found_rows(&s, &[]).len();
    assert!(kept > 1000 && kept < 3000, "{kept} in the half kept");
    s.change(&json!({"remove": "wire"})).unwrap();
    assert_eq!(s.search(Find), Value::Null);
}

/// The rows of a find as the List shows them: a page of them, the line over them, the row of the
/// item asked about, and the kinds left out; over a span, only what meets it.
#[test]
fn a_finds_rows_come_as_the_lists_do() {
    let (served, held, mut s) = many_blocks(BindWith::default());
    s.find(Some("wire"), None, "write", vec![]);
    let page = s.found(Find, Narrowed::default(), 0..10, None);
    assert_eq!(page["total"], 0);
    assert_eq!(page["line"], "None found, 0 %");
    find_over(&mut s, &held, &served.bytes);
    let page = s.found(Find, Narrowed::default(), 1..3, None);
    assert_eq!(page["line"], "3 found in the whole capture");
    assert_eq!(page["says"], Value::Null);
    assert_eq!(page["total"], 3);
    let rows = page["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows[0]["start"].as_f64() < rows[1]["start"].as_f64());
    // As the page gives it, with its analysis or without.
    let mut key = rows[1]["key"].clone();
    let row = |key: &Value| {
        let at: Placed = serde_json::from_value(key.clone()).unwrap();
        s.found(Find, Narrowed::default(), 0..1, Some(at))["row"].clone()
    };
    assert_eq!(row(&key), 2);
    key["analysis"] = json!(0);
    assert_eq!(row(&key), 2);
    key["analysis"] = json!(1);
    assert_eq!(row(&key), Value::Null);
    let kind = rows[0]["key"]["kind"].as_u64().unwrap() as u16;
    let narrowed = Narrowed {
        hidden: vec![kind],
        ..Narrowed::default()
    };
    let hidden = s.found(Find, narrowed, 0..10, None);
    assert_eq!(hidden["total"], 0);
    let line = "3 found, all hidden";
    assert_eq!(hidden["line"], line);
    let narrowed = Narrowed {
        conditions: true,
        ..Narrowed::default()
    };
    let marked = s.found(Find, narrowed, 0..10, None);
    assert_eq!(
        (&marked["total"], &marked["line"]),
        (&json!(0), &json!(line)),
        "none marked"
    );
    s.find(Some("wire"), Some(MIDDLE), "read", vec![]);
    find_over(&mut s, &held, &served.bytes);
    let page = s.found(Find, Narrowed::default(), 0..1000, None);
    let rows = page["rows"].as_array().unwrap();
    assert!(!rows.is_empty() && rows.len() < 40, "{}", rows.len());
    assert_eq!(page["line"], format!("{} found in the span", rows.len()));
    let meets = |r: &Value| {
        r["start"].as_f64().unwrap() < MIDDLE.end as f64
            && r["frameEnd"].as_f64().unwrap() > MIDDLE.start as f64
    };
    assert!(rows.iter().all(meets));
}

/// Without a decode record a find reads right behind the pass, which reads every block once: it
/// asks for nothing of its own.
#[test]
fn a_find_behind_the_pass_fetches_nothing_of_its_own() {
    let bytes = synthetic(2000, true);
    // Asked for once the pass has come some way, less than a piece ahead of it.
    let reads = |typed: &str| {
        let (served, held) = served(bytes.clone());
        let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
        s.window(&window(MIDDLE.start, MIDDLE.end, 1200.0)).unwrap();
        for _ in 0..60 {
            s.step(&mut || false).unwrap();
        }
        assert!(s.progress()[0]["items"].as_u64() > Some(100));
        if s.find(Some("wire"), None, typed, vec![]) {
            let plan = s.search_plan().unwrap();
            assert_eq!(plan["ranges"], json!([]));
            let to = read_on(&mut s, &plan);
            assert!(to > 48_000_000.0, "to the end, past {to}");
        }
        let pieces = find_over(&mut s, &held, &bytes);
        let found = s.search(Find)["found"].clone();
        let reads = served.reads.lock().unwrap();
        let read: usize = reads.iter().map(|r| r.1).sum();
        (found, pieces.iter().map(|p| p.0).sum::<u64>(), read)
    };
    let (none, _, alone) = reads("");
    assert_eq!(none, Value::Null);
    assert_eq!(reads("read"), (json!(4000), 0, alone));
}

/// `swd_bits(reads)` with a transfer answered FAULT before each DRW read that `at` names.
fn faulted(reads: u32, at: &[usize]) -> Vec<bool> {
    let (mut bits, starts) = swd_bits(reads);
    for k in at.iter().rev() {
        // A DRW read's request, its turnaround, FAULT, the turnaround back, and two idle cycles.
        let asked = [true, true, true, false, true, true, false, true, true];
        let fault = [false, false, true, true, false, false];
        let start = starts[3 + 2 * k];
        bits.splice(start..start, asked.into_iter().chain(fault));
    }
    bits
}

/// `recipe` bound over `bits` in many blocks, in a file with its decode record; with what an open
/// fetches held, and the errors asked for.
fn errors_of(bits: &[bool], recipe: &str, with: BindWith) -> (Arc<Served>, Arc<Held>, Session) {
    let bytes = recorded(&recorded_bits(bits, true, PERIOD), recipe);
    let (served, held) = served(bytes);
    let channels = ["SWCLK".to_owned(), "SWDIO".to_owned()];
    opened_reading(&held, &served.bytes, &channels);
    let mut s = Session::bind_with(Arc::clone(&held), &tables(recipe), vec![], with).unwrap();
    s.find_errors();
    (served, held, s)
}

fn twice() -> String {
    format!("{SYNTHETIC}{}", SYNTHETIC.replace("wire", "again"))
}

/// The errors' rows: each one's analysis, key and what it says.
fn error_rows(s: &Session) -> Vec<(u64, Value, String)> {
    let page = s.found(Errors, Narrowed::default(), 0..100_000, None);
    let rows = page["rows"].as_array().unwrap();
    assert_eq!(page["total"], rows.len());
    (rows.iter())
        .map(|r| {
            let says = r["label"].as_str().unwrap().to_owned();
            (r["analysis"].as_u64().unwrap(), r["key"].clone(), says)
        })
        .collect()
}

/// Three FAULTs in 12,000 reads, two next to each other and one far from them: with a decode record,
/// the errors fetch the blocks around the two places, 31,675 bytes of the file's 5,836,905. They
/// fetch none of a capture that holds none, and are over at once.
#[test]
fn the_errors_fetch_only_the_blocks_around_them() {
    let (served, held, mut s) = errors_of(
        &faulted(12_000, &[3_000, 3_002, 9_000]),
        SYNTHETIC,
        BindWith::default(),
    );
    let reads = served.count.load(Ordering::Relaxed);
    let pieces = errors_over(&mut s, &held, &served.bytes);
    let fetched: u64 = pieces.iter().map(|p| p.0).sum();
    assert_eq!(pieces.len(), 2, "a piece for each place: {pieces:?}");
    assert!(fetched > 0 && fetched < 40_000, "{fetched} bytes");
    assert!(served.bytes.len() > 5_800_000);
    assert_eq!(
        served.count.load(Ordering::Relaxed),
        reads,
        "read unfetched"
    );
    assert_eq!(error_rows(&s).len(), 3);

    let (_, _, s) = errors_of(&faulted(12_000, &[]), SYNTHETIC, BindWith::default());
    let stands = s.search(Errors);
    assert_eq!(
        (&stands["over"], &stands["found"]),
        (&json!(true), &json!(0))
    );
    assert!(!s.search_waits());
    assert_eq!(s.search_plan().unwrap()["of"]["analysis"], Value::Null);
}

/// Where errors lie all through a capture, they fetch it in pieces of no more bytes than asked for,
/// and find those of one piece over the whole.
#[test]
fn errors_all_through_a_capture_fetch_it_in_bounded_pieces() {
    let at: Vec<usize> = (0..2_000).step_by(10).collect();
    let found = |find_bytes: u64| {
        let with = BindWith {
            find_bytes,
            ..BindWith::default()
        };
        let (served, held, mut s) = errors_of(&faulted(2_000, &at), SYNTHETIC, with);
        let pieces = errors_over(&mut s, &held, &served.bytes);
        assert!(pieces.iter().all(|p| p.0 <= find_bytes), "{pieces:?}");
        (pieces.len(), error_rows(&s))
    };
    let (whole, every) = found(1 << 20);
    assert_eq!((whole, every.len()), (1, 200));
    let (pieces, rows) = found(64 << 10);
    assert!(pieces > 4, "{pieces} pieces");
    assert_eq!(rows, every);
}

/// The rows as the page takes them: those of every analysis in order of time, a page at a time,
/// each as a find gives the same item.
#[test]
fn the_errors_rows_name_their_analysis() {
    let (served, held, mut s) =
        errors_of(&faulted(600, &[100, 400]), &twice(), BindWith::default());
    // None is found yet, and none lies before the first place the record's counts give.
    let mut stands = s.search(Errors);
    let at = stands["at"].take().as_f64().unwrap();
    assert_eq!(
        stands,
        json!({"n": 1, "found": 0, "expected": 0, "full": false, "at": null, "over": false, "says": null})
    );
    errors_over(&mut s, &held, &served.bytes);
    let rows = error_rows(&s);
    let places: Vec<u64> = rows.iter().map(|r| r.0).collect();
    assert_eq!(places, [0, 1, 0, 1]);
    let page = s.found(Errors, Narrowed::default(), 1..3, None);
    assert!(
        at > 0.0
            && at
                <= s.found(Errors, Narrowed::default(), 0..1, None)["rows"][0]["start"]
                    .as_f64()
                    .unwrap()
    );
    assert_eq!(
        (&page["total"], page["rows"].as_array().unwrap().len()),
        (&json!(4), 2)
    );
    assert_eq!(page["header"], "time (ms)\tkind\tlabel\tmarked");
    assert!(s.find(Some("again"), None, "fault to", vec![]));
    find_over(&mut s, &held, &served.bytes);
    let mut found = s.found(Find, Narrowed::default(), 0..1, None)["rows"][0].take();
    assert_eq!(found["error"], Value::Null, "only the errors' rows say it");
    found["error"] = page["rows"][0]["error"].clone();
    assert_eq!(found, page["rows"][0]);
}

/// Errors that a reader expects have no rows, and the page still hears how many came by.
#[test]
fn errors_a_reader_expects_have_a_group_and_no_rows() {
    let (served, held, mut s) =
        errors_of(&faulted(600, &[100, 400]), &twice(), BindWith::default());
    errors_over(&mut s, &held, &served.bytes);
    let page = |s: &Session| s.found(Errors, Narrowed::default(), 0..100, None);
    let all = page(&s);
    assert_eq!(all["total"], 4);
    let of = &all["groups"][0]["of"];
    let row = &all["rows"][2];
    let error = json!({"of": of, "says": row["label"], "expected": false, "own": true});
    assert_eq!(row["error"], error);
    let cited = s.cite(row["citation"].as_str().unwrap(), None);
    assert_eq!(
        (&cited["key"], &cited["anchor"]),
        (&row["key"], &row["start"])
    );
    s.expect(serde_json::from_value(of.clone()).unwrap(), true);
    let none = page(&s);
    assert_eq!((&none["total"], &none["rows"]), (&json!(0), &json!([])));
    let group = json!([{"of": of, "count": 4, "expected": true}]);
    assert_eq!(none["groups"], group);
    s.expect(serde_json::from_value(of.clone()).unwrap(), false);
    errors_over(&mut s, &held, &served.bytes);
    assert_eq!(page(&s)["rows"], all["rows"]);
}

/// A find over every analysis: the rows of both in order of time, with the notes that match among
/// them, and what narrows them to a kind of one, to the notes, or for the errors to what they say.
/// The page gives a group back as it came.
#[test]
fn a_find_over_every_analysis_narrows_to_its_groups() {
    let (served, held, mut s) =
        errors_of(&faulted(600, &[100, 400]), &twice(), BindWith::default());
    errors_over(&mut s, &held, &served.bytes);
    let first = error_rows(&s)[0].1["anchor"].as_i64().unwrap();
    assert!(s.find(None, None, "fault to", vec![(0, 0), (first + 1, first + 1)]));
    find_over(&mut s, &held, &served.bytes);
    let page = |which, group: &Value| {
        let narrowed = serde_json::from_value(json!({ "group": group })).unwrap();
        s.found(which, narrowed, 0..100, None)
    };
    let all = page(Find, &Value::Null);
    let of = |r: &Value| match r["note"].as_u64() {
        Some(n) => format!("note {n}"),
        None => r["analysis"].to_string(),
    };
    let places =
        |page: &Value| -> Vec<String> { page["rows"].as_array().unwrap().iter().map(of).collect() };
    assert_eq!(places(&all), ["note 0", "0", "1", "note 1", "0", "1"]);
    let groups = all["groups"].as_array().unwrap();
    let counts: Vec<_> = groups
        .iter()
        .map(|g| g["count"].as_u64().unwrap())
        .collect();
    assert_eq!(counts, [2, 2, 2], "{groups:?}");
    // The one whose row comes first of those as large.
    assert_eq!(groups[0]["of"], "notes");
    assert_eq!(places(&page(Find, &groups[0]["of"])), ["note 0", "note 1"]);
    assert_eq!(groups[2]["of"]["kind"]["analysis"], 1);
    let narrowed = page(Find, &groups[2]["of"]);
    assert_eq!(
        (places(&narrowed), &narrowed["total"]),
        (vec!["1".into(); 2], &json!(2))
    );
    assert_eq!(narrowed["line"], "6 found, 4 hidden");
    assert_eq!(narrowed["groups"], all["groups"], "the way to the others");

    let errors = page(Errors, &Value::Null);
    let says = errors["rows"][0]["label"].clone();
    assert_eq!(
        errors["groups"],
        json!([{"of": {"words": says}, "count": 4, "expected": false}])
    );
    assert_eq!(page(Errors, &json!({"words": says}))["total"], 4);
    assert_eq!(page(Errors, &json!({"words": "none"}))["total"], 0);
    assert_eq!(errors["line"], Value::Null);
    // 64 times what each of them lasts, 12 of those before it.
    let at = |end: &str| errors["rows"][0][end].as_f64().unwrap() as i64;
    let long = at("end") - at("start");
    assert_eq!(errors["stretch"], json!([12 * long, 64 * long]));
}

/// Where each row of `page` starts, then where each ends, or starts where its end isn't known.
fn spans(page: &Value) -> Vec<f64> {
    let rows = page["rows"].as_array().unwrap();
    let start = |r: &Value| r["start"].as_f64().unwrap();
    let end = |r: &Value| r["end"].as_f64().unwrap_or(start(r));
    rows.iter().map(start).chain(rows.iter().map(end)).collect()
}

/// A search says where its rows start and end, those of a group alone where it's narrowed to one.
#[test]
fn a_search_says_where_its_rows_start_and_end() {
    let (served, held, mut s) =
        errors_of(&faulted(600, &[100, 400]), &twice(), BindWith::default());
    errors_over(&mut s, &held, &served.bytes);
    let every = s.found_spans(Errors, &Narrowed::default());
    assert_eq!(
        every,
        spans(&s.found(Errors, Narrowed::default(), 0..100, None))
    );
    assert!(every[0] < every[every.len() / 2], "it ends after its start");

    let note = every[0] as i64 - 10;
    assert!(s.find(None, None, "fault to", vec![(note, note + 5)]));
    find_over(&mut s, &held, &served.bytes);
    let found = s.found(Find, Narrowed::default(), 0..100, None);
    let groups = found["groups"].as_array().unwrap();
    assert!(groups.len() > 1, "{groups:?}");
    let mut notes = 0;
    for group in groups {
        let group: Narrowed = serde_json::from_value(json!({"group": group["of"]})).unwrap();
        let lie = s.found_spans(Find, &group);
        let page = s.found(Find, group, 0..100, None);
        assert!(page["total"].as_u64() < found["total"].as_u64());
        if page["rows"][0]["note"] == 0 {
            assert_eq!(lie, [note as f64, note as f64 + 5.0]);
            notes += 1;
        } else {
            assert_eq!(lie, spans(&page));
        }
    }
    assert_eq!(notes, 1);
}

/// The small traces of a list share a stretch: 16 times the middle one of its first hundred rows'
/// lengths. A long list's every part has its first one's.
#[test]
fn a_lists_small_traces_share_a_stretch() {
    let mut s = with_room(400);
    let ask = |near| listing(0, &[], all_of_it(), near);
    let page = |s: &Session| s.list(s.listing()["n"].as_u64().unwrap(), 0..100_000, None);
    lists(&mut s, &ask(Near::Row(0)));
    let first = page(&s);
    let long = |r: &Value| Some((r["end"].as_f64()? - r["start"].as_f64()?) as i64);
    let rows = first["rows"].as_array().unwrap();
    let mut lengths: Vec<i64> = rows.iter().take(100).filter_map(long).collect();
    lengths.sort_unstable();
    let middle = lengths[lengths.len() / 2];
    assert_eq!(first["stretch"], json!([3 * middle, 16 * middle]));
    lists(&mut s, &ask(Near::Time(MIDDLE.start)));
    let next = page(&s);
    assert_ne!(next["rows"], first["rows"]);
    assert_eq!(next["stretch"], first["stretch"]);
}

/// The foot as the page draws it, before the errors are asked for and once they are found.
#[test]
fn the_foot_comes_with_its_counts() {
    let (served, held, mut s) =
        errors_of(&faulted(600, &[100, 400]), SYNTHETIC, BindWith::default());
    errors_over(&mut s, &held, &served.bytes);
    // 600 reads of a register with an RDBUFF read after each, 3 transfers before them and 2 that
    // were answered FAULT.
    let count = |says: &str, widest: &str| json!({"says": says, "widest": widest, "grows": false});
    let entry = |opens: &str, analysis: Value, name: &str, count: Value| {
        let one = match opens {
            "errors" => Some("error"),
            "notes" => Some("note"),
            _ => None,
        };
        json!({"opens": opens, "analysis": analysis, "name": name, "one": one, "count": count, "text": false})
    };
    let foot = s.foot(2, false);
    let expected = json!([
        entry("find", Value::Null, "find", Value::Null),
        entry("errors", Value::Null, "errors", count("2", "2")),
        entry("decoder", json!(0), "SWD", count("1,205", "1,205")),
        entry("notes", Value::Null, "notes", count("2", "2")),
    ]);
    assert_eq!(foot, expected);
}

/// The errors go on over a changed decode: found again for a setting, for a view that keeps half
/// the capture, and for what a removal leaves.
#[test]
fn a_changed_decode_finds_its_errors_again() {
    let (served, held, mut s) =
        errors_of(&faulted(600, &[100, 400]), &twice(), BindWith::default());
    errors_over(&mut s, &held, &served.bytes);
    let before = error_rows(&s);
    let n = s.search(Errors)["n"].clone();
    s.change(&json!({"remove": "wire"})).unwrap();
    assert_ne!(s.search(Errors)["n"], n);
    errors_over(&mut s, &held, &served.bytes);
    let left: Vec<_> = (before.iter().filter(|r| r.0 == 1))
        .map(|(_, key, says)| (0, key.clone(), says.clone()))
        .collect();
    assert_eq!(error_rows(&s), left);
    let n = s.search(Errors)["n"].clone();
    let again = SYNTHETIC.replace("wire", "again");
    s.set_recipe(&with_turnaround(&again, 2)).unwrap();
    assert_ne!(s.search(Errors)["n"], n);
    assert_eq!(s.search(Errors)["at"], 0.0);
    errors_over(&mut s, &held, &served.bytes);
    assert_ne!(error_rows(&s), left, "read on another turnaround");
    s.set_recipe(&with_turnaround(&again, 1)).unwrap();
    s.set_shape(vec![shaped("SWCLK", 0, Some((0, 7_000_000)))])
        .unwrap();
    errors_over(&mut s, &held, &served.bytes);
    assert_eq!(error_rows(&s), left[..1]);
}

/// While a find reads, the errors ask for nothing, so that the worker fetches for the find alone.
#[test]
fn the_errors_ask_for_no_bytes_while_a_find_reads() {
    let (served, held, mut s) =
        errors_of(&faulted(600, &[100, 400]), SYNTHETIC, BindWith::default());
    let waits = |s: &Session| s.search_plan().unwrap()["of"]["search"].as_u64();
    let errors = waits(&s);
    assert!(errors.is_some());
    assert!(s.find(Some("wire"), None, "read", vec![]));
    settle(&mut s, Session::search_waits);
    assert!(waits(&s) > errors, "the find's number is the later one");
    find_over(&mut s, &held, &served.bytes);
    assert_eq!(waits(&s), errors);
    errors_over(&mut s, &held, &served.bytes);
    assert_eq!(error_rows(&s).len(), 2);
}

/// Without a decode record the errors read what the pass has just read, which reads the whole.
#[test]
fn the_errors_behind_the_pass_fetch_nothing_of_their_own() {
    let bytes = recorded_bits(&faulted(2_000, &[500, 1_500]), true, PERIOD);
    let read = |errors: bool| {
        let (served, held) = served(bytes.clone());
        let mut s = Session::bind(Arc::clone(&held), &tables(SYNTHETIC), vec![]).unwrap();
        let mut fetched = 0;
        if errors {
            s.find_errors();
            fetched = (errors_over(&mut s, &held, &bytes).iter())
                .map(|p| p.0)
                .sum();
            assert_eq!(error_rows(&s).len(), 2);
        }
        settle(&mut s, |_| false);
        let reads = served.reads.lock().unwrap();
        (fetched, reads.iter().map(|r| r.1).sum::<usize>())
    };
    assert_eq!(read(true), read(false));
}

/// An analysis's form saves its ports and settings as one change: both made, or the whole
/// refused, saying why, the analysis as it was. A form that moves no port changes the settings
/// alone.
#[test]
fn an_edit_moves_ports_and_sets_settings_as_one_change() {
    let (_, held) = served(recorded(&file("web/fixtures/identify-swd.tickwave"), SWD));
    let mut s = Session::bind(held, &tables(SWD), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    settled_answer(&mut s);
    let edit = |inputs: Value, values: Value| json!({"edit": {"analysis": "wire", "inputs": inputs, "values": values}});
    s.change(&edit(
        json!({"SWCLK": "SWDIO", "SWDIO": "SWCLK"}),
        json!({"turnaround": "2"}),
    ))
    .unwrap();
    let a = s.analyses();
    assert_eq!(a["refused"], Value::Null);
    assert_eq!(
        a["tables"][0]["inputs"],
        json!({"SWCLK": "SWDIO", "SWDIO": "SWCLK"})
    );
    assert_eq!(a["tables"][0]["settings"]["turnaround"], 2);
    assert_eq!(
        a["analyses"].as_array().unwrap().len(),
        2,
        "ADIv5 still on it"
    );
    // A value its setting doesn't take: refused whole, the port not moved either, and the
    // setting named.
    s.change(&edit(
        json!({"SWCLK": "SWCLK", "SWDIO": "SWDIO"}),
        json!({"turnaround": "nine"}),
    ))
    .unwrap();
    let a = s.analyses();
    assert!(
        a["refused"]
            .as_str()
            .unwrap()
            .starts_with("Turnaround cycles: "),
        "{}",
        a["refused"]
    );
    assert_eq!(
        a["refusedSetting"],
        json!({"table": 0, "name": "turnaround"})
    );
    assert_eq!(
        a["tables"][0]["inputs"],
        json!({"SWCLK": "SWDIO", "SWDIO": "SWCLK"})
    );
    s.change(&edit(json!({"SWCLK": "NOPE"}), json!({})))
        .unwrap();
    assert_eq!(s.analyses()["refused"], "the recording has no channel NOPE");
    assert_eq!(s.analyses()["refusedSetting"], Value::Null, "no setting's");
    // The settings alone: the ports stay, the turnaround back at its default.
    s.change(&edit(json!({}), json!({"turnaround": 1})))
        .unwrap();
    let a = s.analyses();
    assert_eq!(a["refused"], Value::Null);
    assert_eq!(
        a["tables"][0]["inputs"],
        json!({"SWCLK": "SWDIO", "SWDIO": "SWCLK"})
    );
    assert_eq!(a["tables"][0]["settings"].get("turnaround"), None);
}

/// The Add list gives each table its form's settings, every one its decoder takes on its input,
/// at its default; added, a table's settings are taken as typed, as an edit takes them, or
/// refused, saying why, nothing added.
#[test]
fn an_added_tables_settings_start_at_their_defaults_and_are_taken_as_typed() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &[], vec![]).unwrap();
    let a = s.analyses();
    let swd = (a["add"].as_array().unwrap().iter())
        .find(|o| o["says"] == "SWD")
        .unwrap()
        .clone();
    let form = swd["settings"][0].as_array().unwrap();
    let names: Vec<&str> = form.iter().map(|x| x["name"].as_str().unwrap()).collect();
    let labels: Vec<&str> = form.iter().map(|x| x["label"].as_str().unwrap()).collect();
    assert_eq!(
        labels,
        [
            "Turnaround cycles",
            "Overrun detection",
            "Ignore pulses under"
        ]
    );
    assert!(
        names.contains(&"turnaround") && names.contains(&"orundetect"),
        "{names:?}"
    );
    for x in form {
        assert_eq!(x["value"], x["default"], "{x}");
        assert!(!x["defaultText"].is_null(), "{x}");
    }
    let mut table = swd["tables"][0].clone();
    table["settings"] = json!({"turnaround": "nine"});
    // Second of two: the setting refused is named with its table's place among them.
    let clock = json!({"id": "clock", "decoder": "clock", "version": 1, "label": null, "inputs": {"clock": "SWCLK"}, "settings": {}});
    s.change(&json!({"add": [clock, table.clone()]})).unwrap();
    let a = s.analyses();
    assert!(
        a["refused"]
            .as_str()
            .unwrap()
            .starts_with("Turnaround cycles: "),
        "{}",
        a["refused"]
    );
    assert_eq!(
        a["refusedSetting"],
        json!({"table": 1, "name": "turnaround"})
    );
    assert_eq!(a["analyses"].as_array().unwrap().len(), 0);
    table["settings"] = json!({"turnaround": "2", "orundetect": true});
    s.change(&json!({"add": [table]})).unwrap();
    let a = s.analyses();
    assert_eq!(a["refused"], Value::Null);
    assert_eq!(
        a["tables"][0]["settings"],
        json!({"turnaround": 2, "orundetect": true})
    );
    // A decoder on an analysis here: its form's settings, for that input.
    let mut add = a["add"].as_array().unwrap().iter();
    let reader = add.find(|o| o["says"].as_str().unwrap().contains(" on "));
    assert!(reader.unwrap()["settings"][0].is_array());
}

/// The Selected tab says whether an item is of a summary kind, as a session is: what the List
/// can list the span of.
#[test]
fn a_session_selected_is_a_summary_and_a_transfer_isnt() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let mut s = Session::bind(held, &tables(SESSIONS), vec![]).unwrap();
    s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
    let a = settled_answer(&mut s);
    settle(&mut s, |_| false);
    let key =
        |k: usize| -> Key { serde_json::from_value(a[k]["items"][0]["key"].clone()).unwrap() };
    assert_eq!(s.select(0, key(0))["summary"], false);
    let session = s.select(1, key(1));
    assert_eq!(session["summary"], true, "{}", session["kind"]);
}

/// A group of transfers out of the window is still answered, from the summaries, but not with the
/// window's nearest group as its next: others lie between.
#[test]
fn a_summary_item_out_of_the_window_names_no_neighbours() {
    let raw = synthetic(2000, false);
    let opened = Recording::open(Arc::new(raw.clone()), Cache::new(64 << 20));
    let length = opened.unwrap().length();
    let (_, held) = served(raw);
    let mut s = Session::bind(held, &tables(SESSIONS), vec![]).unwrap();
    s.window(&window(0, 200_000, 1400.0)).unwrap();
    let a = settled_answer(&mut s);
    passed(&mut s);
    let group = (a[1]["items"].as_array().unwrap().iter())
        .map(|i| -> Key { serde_json::from_value(i["key"].clone()).unwrap() })
        .find(|&k| s.select(1, k)["kind"] == "group")
        .expect("a group in the window");
    s.window(&window(length - 200_000, length, 1400.0)).unwrap();
    settled_answer(&mut s);
    settle(&mut s, |_| false);
    let far = s.select(1, group);
    assert_eq!(far["kind"], "group", "{far}");
    assert_eq!([&far["previous"], &far["next"]], [&Value::Null; 2]);
    assert_eq!(far["beyond"]["next"], true, "looked for past it instead");
}

/// `synthetic(2000, false)` with 600 idle clocks between a DRW read in its middle and the transfer
/// that returns its data; and the tick the read ends at. SWD and ADIv5 are past the read while the
/// clock idles, and MEM-AP's access waits for the data.
fn data_after_an_idle() -> (Vec<u8>, i64) {
    let (mut bits, starts) = swd_bits(2000);
    let end = starts[3 + 2 * 1000 + 1];
    bits.splice(end..end, [false; 600]);
    let at = 10 + end as i64 * PERIOD;
    (recorded_bits(&bits, false, PERIOD), at)
}

/// Each analysis answers a new window from its chain once its own run is ready: SWD's lane and
/// ADIv5's before MEM-AP's, which answers what it answered over the window before until its run is.
/// `taken` names the analyses that have, and `answer_of` answers them alone. Settled, the answer of
/// a session asked for the window alone.
#[test]
fn each_analysis_answers_a_new_window_once_its_own_run_is_ready() {
    let (bytes, read) = data_after_an_idle();
    let recipe = format!(
        "{SWD}\n[[decode]]\nid = \"mem\"\ndecoder = \"mem-ap\"\nversion = 1\n\
         inputs = {{ accesses = {{ analysis = \"adi\" }} }}\n"
    );
    let bind = || {
        let (_, held) = served(bytes.clone());
        let mut s = Session::bind(held, &tables(&recipe), vec![]).unwrap();
        settle(&mut s, |_| false);
        s
    };
    // 100 µs, the chain derived for it (a width either side) ending with the read; and one a window
    // and a half before it, whose chain meets it.
    let next = window(read - 200_000, read - 100_000, 1200.0);
    let first = window(read - 350_000, read - 250_000, 1200.0);
    let keys = |lane: &Value| -> Vec<Value> {
        (lane["items"].as_array().into_iter().flatten())
            .map(|i| i["key"].clone())
            .collect()
    };
    let mut s = bind();
    s.window(&first).unwrap();
    settled_answer(&mut s);
    s.window(&next).unwrap();
    let before = s.answer().as_array().unwrap().clone();
    assert!(
        !keys(&before[2]).is_empty(),
        "MEM-AP answers some of the next window from the first's chain"
    );
    assert!(
        before.iter().all(|l| l["deriving"] == true),
        "a chain derives the next window"
    );
    let mut wire_first = false;
    for _ in 0..100_000 {
        let stepped = s.step(&mut || false).unwrap();
        let a = s.answer().as_array().unwrap().clone();
        if a[0]["deriving"] == false && a[2]["deriving"] == true {
            wire_first = true;
            assert!(!keys(&a[0]).is_empty(), "SWD answers its items");
            assert_eq!(s.taken(), json!([0, 1]), "all but MEM-AP have taken it");
            assert_eq!(s.answer_of(&[0]), json!([a[0]]), "SWD's lane alone");
        }
        if a[2]["deriving"] == true {
            assert_eq!(
                keys(&a[2]),
                keys(&before[2]),
                "MEM-AP answers what it answered"
            );
        }
        if stepped["ran"] == false && !s.deriving() {
            break;
        }
    }
    assert!(!s.deriving(), "never settled");
    assert!(
        wire_first,
        "SWD answered the next window while MEM-AP's run wasn't ready"
    );
    let mut alone = bind();
    alone.window(&next).unwrap();
    assert_eq!(settled_answer(&mut s), settled_answer(&mut alone));
}

/// A `[[decode]]` table as the session wrote one before the decode crate's `Analysis::to_table`
/// wrote it: the oracle the session's tables are held to, byte for byte.
fn table_json_before(a: &recipe::Analysis) -> Value {
    let inputs: serde_json::Map<String, Value> = (a.inputs.iter())
        .map(|(n, i)| {
            let v = match i {
                recipe::Input::Channel(c) => json!(c),
                recipe::Input::Analysis(x) => json!({"analysis": x}),
            };
            (n.clone(), v)
        })
        .collect();
    let settings: serde_json::Map<String, Value> = (a.settings.iter())
        .map(|(n, v)| (n.clone(), setting_json_before(v)))
        .collect();
    json!({"id": a.id, "decoder": a.decoder, "version": a.version, "label": a.label, "inputs": inputs, "settings": settings})
}

fn setting_json_before(v: &Setting) -> Value {
    match v {
        Setting::Flag(b) => json!(b),
        Setting::Int(i) => json!(i),
        Setting::Name(n) => json!(n),
        Setting::List(l) => json!(l),
        Setting::Time(t) => json!(t.to_string()),
        Setting::Decimal(d) if d.places() == 0 => json!(d.units()),
        Setting::Decimal(d) => (d.to_string().parse::<f64>().ok())
            .and_then(serde_json::Number::from_f64)
            .map_or(Value::Null, Value::Number),
        _ => Value::Null,
    }
}

/// Every fixture recipe with a recording that has its channels: the decoders' presets, the web's
/// recipe files, and the tables each fixture recording bundles, of those `web/scripts/generate.ts`
/// has written.
fn fixture_recipes() -> Vec<(String, Vec<u8>, Vec<Analysis>)> {
    let text = |path: &str| String::from_utf8(file(path)).unwrap();
    let mut out: Vec<(String, Vec<u8>, Vec<Analysis>)> = [
        (
            "crates/decoders/recipes/swd.toml",
            "web/fixtures/identify-swd.tickwave",
        ),
        (
            "crates/decoders/recipes/jtag.toml",
            "testdata/decoders/jtag-dap.tickwave",
        ),
        (
            "crates/decoders/recipes/jtag-adi.toml",
            "testdata/decoders/jtag-dap.tickwave",
        ),
        (
            "crates/decoders/recipes/cjtag.toml",
            "testdata/decoders/cjtag.tickwave",
        ),
        (
            "crates/decoders/recipes/cjtag-adi.toml",
            "testdata/decoders/cjtag.tickwave",
        ),
        (
            "web/fixtures/cjtag.recipe.toml",
            "testdata/decoders/cjtag.tickwave",
        ),
        (
            "web/fixtures/jtag-dap.recipe.toml",
            "testdata/decoders/jtag-dap.tickwave",
        ),
    ]
    .into_iter()
    .map(|(recipe, recording)| (recipe.to_owned(), file(recording), tables(&text(recipe))))
    .collect();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut bundles = Vec::new();
    for dir in ["web/fixtures", "testdata/decoders"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "tickwave") {
                bundles.push(format!(
                    "{dir}/{}",
                    path.file_name().unwrap().to_string_lossy()
                ));
            }
        }
    }
    bundles.sort();
    for path in bundles {
        let bytes = file(&path);
        let Ok(rec) = Recording::open(Arc::new(bytes.clone()), Cache::new(64 << 20)) else {
            continue;
        };
        let Ok((t, _)) = rec.analyses() else {
            continue;
        };
        if !t.is_empty() {
            out.push((path, bytes, t));
        }
    }
    out
}

#[test]
fn a_sessions_tables_are_written_as_they_were() {
    // Worked by hand: a label given and one left to the decoder, a whole number and a flag, inputs
    // from channels and from an analysis, each object's keys in order.
    const GIVEN: &str = r#"
[[decode]]
id = "wire"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWDIO = "SWDIO", SWCLK = "SWCLK" }
settings = { turnaround = 2, orundetect = true }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "wire" } }
"#;
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let s = Session::bind(held, &tables(GIVEN), vec![]).unwrap();
    assert_eq!(
        serde_json::to_string(&s.tables()).unwrap(),
        concat!(
            r#"[{"decoder":"swd","id":"wire","inputs":{"SWCLK":"SWCLK","SWDIO":"SWDIO"},"#,
            r#""label":"SWD","settings":{"orundetect":true,"turnaround":2},"version":1},"#,
            r#"{"decoder":"adiv5","id":"adi","inputs":{"transfers":{"analysis":"wire"}},"#,
            r#""label":null,"settings":{},"version":1}]"#,
        )
    );
    for (name, bytes, t) in &fixture_recipes() {
        let (_, held) = served(bytes.clone());
        let s = Session::bind(held, t, vec![]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let before: Vec<Value> = (Recipe::from_tables(t).unwrap().analyses.iter())
            .map(table_json_before)
            .collect();
        assert_eq!(
            serde_json::to_string(&s.tables()).unwrap(),
            serde_json::to_string(&before).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn each_kind_of_setting_is_written_as_it_was() {
    use escapement_tickwave_decode::{Decimal, Name, Time};
    let a = recipe::Analysis {
        id: "wire".into(),
        decoder: "clock".into(),
        version: 1,
        label: None,
        inputs: vec![("TCK".into(), recipe::Input::Channel("TCK".into()))],
        settings: vec![
            ("flag".into(), Setting::Flag(false)),
            ("int".into(), Setting::Int(-7)),
            ("name".into(), Setting::Name(Name::Borrowed("rising"))),
            ("list".into(), Setting::List(vec![0, 255])),
            ("time".into(), Setting::Time(Time::ns(1500))),
            (
                "whole".into(),
                Setting::Decimal(Decimal::new(300, 2).unwrap()),
            ),
            (
                "places".into(),
                Setting::Decimal(Decimal::new(-125, 3).unwrap()),
            ),
        ],
    };
    let now = serde_json::to_value(a.to_table()).unwrap();
    assert_eq!(
        serde_json::to_string(&now).unwrap(),
        serde_json::to_string(&table_json_before(&a)).unwrap()
    );
}

/// cJTAG with its TDO threshold at 200 ns: every Scan Packet of the cJTAG fixture, whose elements
/// run 150 ns from fall to fall, names no driver.
const CJTAG_SHORT: &str = r#"
[[decode]]
id = "cjtag"
decoder = "cjtag"
version = 1
inputs = { TCKC = "TCKC", TMSC = "TMSC" }
settings = { tdo_at_least = "200 ns" }

[[decode]]
id = "jtag"
decoder = "jtag"
version = 1
inputs = { clocks = { analysis = "cjtag" } }
settings = { chain = [4] }
"#;

/// Steps `s` a few at a time until it derives the window last asked for no more: how far each
/// pass has settled then.
fn derived_ahead(s: &mut Session) -> Vec<Value> {
    for _ in 0..100_000 {
        let mut left = 4;
        s.step(&mut || {
            left -= 1;
            left > 0
        })
        .unwrap();
        if !s.deriving() {
            return s.progress().as_array().unwrap().clone();
        }
    }
    panic!("never derived");
}

/// A cJTAG setting that changes only its output, changed, leaves the chain the record's
/// checkpoints: the window on screen derives from the one before it at once, exact while the pass
/// is still short of it, and answers what a session without the record answers with that setting
/// bound, once its pass is past. JTAG's chain changed, a middle layer, the chain decodes again from
/// its start, provisional ahead of the pass.
#[test]
fn an_output_only_setting_changed_derives_the_window_from_the_record_at_once() {
    let raw = file("testdata/decoders/cjtag.tickwave");
    let length = Recording::open(Arc::new(raw.clone()), Cache::new(1 << 20))
        .unwrap()
        .length();
    // 6 µs over 8,000 points: finer than the record's overview, whose buckets are a tick wide on
    // a recording this short, so the counts it estimates with don't crowd it.
    let span = length * 3 / 4..length * 3 / 4 + 6_000;
    let w = window(span.start, span.end, 8000.0);
    let (_, held) = served(raw);
    let mut pass = Session::bind(held, &tables(CJTAG_SHORT), vec![]).unwrap();
    pass.window(&w).unwrap();
    passed(&mut pass);
    let want = drawn(settled_answer(&mut pass), &span);
    let items = |a: &[Value]| -> usize {
        (a.iter())
            .map(|l| l["items"].as_array().map_or(0, Vec::len))
            .sum()
    };
    assert!(items(&want) > 4, "the window holds items: {want:?}");

    let recorded = recorded_every(&file("testdata/decoders/cjtag.tickwave"), CJTAG, 1 << 9);
    let (_, held) = served(recorded.clone());
    let mut s = Session::bind(held, &tables(CJTAG), vec![]).unwrap();
    s.window(&w).unwrap();
    let before = drawn(settled_answer(&mut s), &span);
    s.change(&json!({"settings": {"analysis": "cjtag", "values": {"tdo_at_least": "200 ns"}}}))
        .unwrap();
    let a = s.analyses();
    assert_eq!(
        a["analyses"][0]["held"], false,
        "the pass decodes the counts"
    );
    let said = a["analyses"][0]["record"].as_str().unwrap().to_owned();
    assert!(
        said.starts_with("decode record: checkpoints only, stale, "),
        "{said}"
    );
    s.window(&w).unwrap();
    let progress = derived_ahead(&mut s);
    let cjtag = &progress[0];
    assert!(
        cjtag["finished"].is_null()
            && cjtag["settled"]
                .as_f64()
                .is_none_or(|t| t < span.start as f64),
        "the pass short of the window: {cjtag}"
    );
    let got = drawn(s.answer().as_array().unwrap().clone(), &span);
    for lane in &got {
        assert_eq!(lane["provisional"], false, "{lane}");
    }
    assert_eq!(got, want, "as a pass under the setting answers");
    assert_ne!(got, before, "the setting changes what the window answers");
    // Zoomed out on the whole recording ahead of the pass, the record's overview from before the
    // change counts it, as without the checkpoints: no chain derives it.
    s.window(&window(0, length, 1200.0)).unwrap();
    s.step(&mut || false).unwrap();
    for lane in s.answer().as_array().unwrap() {
        assert_eq!(lane["skipped"], true, "{lane}");
    }

    // JTAG's chain: no checkpoints from the record, the window ahead of the pass provisional.
    let (_, held) = served(recorded);
    let mut s = Session::bind(held, &tables(CJTAG), vec![]).unwrap();
    s.window(&w).unwrap();
    settled_answer(&mut s);
    s.change(&json!({"settings": {"analysis": "jtag", "values": {"chain": ["5"]}}}))
        .unwrap();
    s.window(&w).unwrap();
    derived_ahead(&mut s);
    let got = s.answer();
    assert!(
        (got.as_array().unwrap().iter()).all(|l| l["provisional"] == true),
        "{got}"
    );
}

const SWD_ALONE: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

/// A shape set by channel name reads the recording moved and trimmed, as
/// testdata/view/decode-moved.json's rows for the SWD fixture give its items: both channels 1000
/// later, the first transfer's citation follows its tick; SWCLK alone, the first item is Save's, at
/// 377,141,060; both kept from inside the first transfers, those are gone and the first item is at
/// 377,230,978. The analyses stay as the reader has them, and what "use the recording's settings"
/// kept stays. A name the recording hasn't is refused in words, the decode as it was, and the next
/// bind afresh reads the shape it had.
#[test]
fn a_shape_by_name_reads_the_recording_as_save_writes_it() {
    let (_, held) = served(file("web/fixtures/identify-swd.tickwave"));
    let clock = "\n[[decode]]\nid = \"clock\"\ndecoder = \"clock\"\nversion = 1\ninputs = { clock = \"SWCLK\" }\n";
    let both = format!("{SWD_ALONE}{clock}");
    let mut s = Session::bind(held, &tables(&both), vec![]).unwrap();
    let change = json!({"settings": {"analysis": "swd", "values": {"turnaround": 2}}});
    s.change(&change).unwrap();
    let at = |s: &mut Session, citation: &str| {
        s.window(&window(READ.start, READ.end, 1200.0)).unwrap();
        settled_answer(s);
        !s.cite(citation, None)["selected"].is_null()
    };
    let moves = |m: &[(&str, i64)]| -> Vec<Shaped> {
        m.iter().map(|&(c, by)| shaped(c, by, None)).collect()
    };
    // The reader's turnaround of 2 decodes the fixture's transfers too.
    assert!(at(&mut s, "swd/transfer/377095057"));
    s.set_shape(moves(&[("SWCLK", 1000), ("SWDIO", 1000)]))
        .unwrap();
    assert_eq!(turnaround_of(&s), 2, "the reader's analyses");
    assert!(at(&mut s, "swd/transfer/377096057"));
    assert!(!at(&mut s, "swd/transfer/377095057"));
    s.use_recording_all(true).unwrap();
    s.set_shape(moves(&[("SWCLK", 1000)])).unwrap();
    assert_eq!(turnaround_of(&s), 1, "the recording's, as taken");
    assert!(at(&mut s, "swd/transfer/377141060"));
    let refused = s.set_shape(moves(&[("SWCLK", 1000), ("CLK", 5)]));
    assert_eq!(
        refused,
        Err("the recording has no channel CLK to shape".into())
    );
    assert!(at(&mut s, "swd/transfer/377141060"), "as it was");
    s.use_recording_all(false).unwrap();
    assert_eq!(turnaround_of(&s), 2, "the reader's back");
    // The clock left out binds SWD afresh: over SWCLK's move alone still.
    s.set_recipe(SWD_ALONE).unwrap();
    assert!(at(&mut s, "swd/transfer/377141060"), "the shape as it was");
    s.set_shape(vec![]).unwrap();
    assert!(at(&mut s, "swd/transfer/377095057"));
    let from = Some((377_145_057, i64::MAX));
    s.set_shape(vec![shaped("SWCLK", 0, from), shaped("SWDIO", 0, from)])
        .unwrap();
    assert!(!at(&mut s, "swd/transfer/377095057"), "trimmed out");
    assert!(at(&mut s, "swd/transfer/377230978"), "kept");
}

fn shaped(channel: &str, by: i64, keep: Option<(i64, i64)>) -> Shaped {
    let channel = channel.to_owned();
    Shaped { channel, by, keep }
}

/// SWD's turnaround as bound.
fn turnaround_of(s: &Session) -> Value {
    let settings = s.analyses()["analyses"][0]["settings"].clone();
    let settings = settings.as_array().unwrap();
    settings.iter().find(|x| x["name"] == "turnaround").unwrap()["value"].clone()
}

/// What a view marks along the recording: where each of an analysis's errors starts, and none of
/// another's.
#[test]
fn the_errors_say_where_each_analysis_has_its_own() {
    let recipe = twice();
    let (served, held, mut s) =
        errors_of(&faulted(2_000, &[500, 1_500]), &recipe, BindWith::default());
    assert_eq!(s.error_ticks(0), Vec::<f64>::new(), "none found yet");
    errors_over(&mut s, &held, &served.bytes);
    let page = s.found(Errors, Narrowed::default(), 0..100, None);
    let rows = page["rows"].as_array().unwrap();
    for a in 0..s.analyses()["analyses"].as_array().unwrap().len() {
        let own: Vec<f64> = (rows.iter().filter(|r| r["analysis"] == a))
            .map(|r| r["start"].as_f64().unwrap())
            .collect();
        assert_eq!(s.error_ticks(a), own, "analysis {a}");
    }
    assert_eq!(rows.len(), 4);
    assert_eq!(s.error_ticks(9), Vec::<f64>::new());
}

/// The recording `name` of testdata/decoders, decoded by `recipe` and drawn over `w`, and what each
/// analysis draws there.
fn decoded(name: &str, recipe: &str, w: Window, with: BindWith) -> (Session, Vec<Value>) {
    let (_, held) = served(file(&format!("testdata/decoders/{name}.tickwave")));
    let mut s = Session::bind_with(held, &tables(recipe), vec![], with).unwrap();
    s.window(&w).unwrap();
    settle(&mut s, |_| false);
    let answer = settled_answer(&mut s);
    (s, answer)
}

/// What a card shows of the first item of analysis `a` in `answer` whose fullest label is `label`.
fn card(s: &Session, answer: &[Value], a: usize, label: &str) -> Value {
    let items = answer[a]["items"].as_array().unwrap();
    let item = items.iter().find(|i| i["labels"][0] == label);
    let item = item.unwrap_or_else(|| panic!("no {label} in {items:?}"));
    s.select(a, serde_json::from_value(item["key"].clone()).unwrap())
}

/// The window around a write in i2c.tickwave that nobody answered, and one of two bytes of which the
/// second was refused.
fn refused() -> Window {
    window(535_000, 635_000, 1000.0)
}

/// An item comes with all that its card shows: its cells with who drove them, its place in its row,
/// the item it is part of, what went wrong with it, what its wires did, and what a decoder that
/// reads it found, drawn as its row in the view is.
#[test]
fn a_card_comes_whole_with_the_item() {
    let (s, answer) = decoded("i2c", BUS, refused(), BindWith::default());
    let write = card(&s, &answer, 0, "Write 0x2C, 0 bytes");
    let cells = |sel: &Value| -> Vec<Value> {
        (sel["cells"].as_array().unwrap().iter())
            .map(|c| json!([c["name"], c["texts"][0], c["driver"], c["line"], c["error"]]))
            .collect()
    };
    assert_eq!(
        cells(&write),
        [
            json!(["start", "", "controller", 0, false]),
            json!(["address", "Write 0x2C, NACK", null, 0, false]),
            json!(["ended by", "STOP", "controller", 0, false]),
            json!(["no-answer", "No answer from 0x2C", null, 1, true]),
        ]
    );
    let words = json!({"words": "No answer from 0x2C"});
    let error =
        |own| json!({"of": words, "says": "No answer from 0x2C", "expected": false, "own": own});
    assert_eq!(write["error"], error(false));
    assert_eq!(write["parent"], Value::Null);

    // The address that is part of it, and one bit of the seven it was read from, the highest first.
    let part = &write["cells"][1]["part"];
    let address = s.select(0, serde_json::from_value(part["key"].clone()).unwrap());
    assert_eq!(address["parent"]["says"], "Write 0x2C, 0 bytes");
    assert_eq!(address["parent"]["at"]["key"], write["key"]);
    let bits = address["cells"][0]["elements"].as_array().unwrap();
    assert_eq!(
        (bits.len(), &bits[2][0], &bits[2][1]),
        (7, &json!("4"), &json!("0"))
    );

    // What follows the one after it in their row is a byte, not another address.
    let to = |at: &Value| s.select(0, serde_json::from_value(at["key"].clone()).unwrap());
    let answered = to(&address["inRow"]["next"]);
    let byte = to(&answered["inRow"]["next"]);
    let kinds = [&address, &answered, &byte].map(|sel| sel["kind"].as_str().unwrap());
    assert_eq!(kinds, ["address", "address", "byte"]);
    let nth = |sel: &Value| sel["nth"][0].as_u64().unwrap();
    assert_eq!(
        [nth(&answered), nth(&byte)],
        [1, 2].map(|n| nth(&address) + n)
    );
    assert_eq!(byte["inRow"]["previous"]["key"], answered["key"]);

    // The bus's own row has it at its place; SMBus reads the bus, and draws one row.
    let [n, of] = [0, 1].map(|i| write["nth"][i].as_u64().unwrap());
    let next = card(&s, &answer, 0, "Write 0x50, 2 bytes: 0x10 0xEE");
    assert_eq!(next["nth"], json!([n + 1, of]));
    let moment = &write["moment"];
    let wires: Vec<_> = (moment["wires"].as_array().unwrap().iter())
        .map(|w| json!([w["channel"], w["did"], w["paint"].is_object()]))
        .collect();
    assert_eq!(
        wires,
        [
            json!(["SDA", "controller, then device, then controller", true]),
            json!(["SCL", "10 clocks", false]),
        ]
    );
    let beside = &moment["beside"][0];
    assert_eq!(beside["analysis"], 1);
    let drawn = beside["lane"]["items"].as_array().unwrap();
    let said = &beside["texts"][0];
    assert!(drawn.iter().any(|i| i["labels"][0] == *said), "{beside}");
}

/// A note is of no decoder: beside it stand the wires it names, the one that a decoder paints
/// first, and every decoder, the one that reads those wires too. One longer than 0.4 s has none.
#[test]
fn a_note_has_what_happened_meanwhile_too() {
    let (s, answer) = decoded("i2c", BUS, refused(), BindWith::default());
    let write = card(&s, &answer, 0, "Write 0x2C, 0 bytes");
    let [from, to] = ["start", "frameEnd"].map(|k| write[k].as_f64().unwrap() as i64);
    let on = ["SCL", "SDA", "nothing"].map(str::to_owned);
    let note = s.note_moment(from..to, &on);
    let own = &write["moment"];
    let wires = |m: &Value| -> Vec<Value> {
        let wires = m["wires"].as_array().unwrap().iter();
        let says = |w: &Value| json!([w["channel"], w["did"], w["paint"]["by"]]);
        wires.map(says).collect()
    };
    assert_eq!(wires(own)[1], json!(["SCL", "10 clocks", null]));
    assert_eq!(wires(&note), wires(own));
    let analyses = |m: &Value| -> Vec<Value> {
        let beside = m["beside"].as_array().unwrap().iter();
        beside.map(|b| b["analysis"].clone()).collect()
    };
    assert_eq!(
        (analyses(own), analyses(&note)),
        (vec![json!(1)], vec![json!(0), json!(1)])
    );
    assert_eq!(
        note["beside"][0]["at"]["key"],
        write["cells"][3]["part"]["key"]
    );
    assert_eq!(note["beside"][0]["texts"][0], "No answer from 0x2C");
    let one = s.note_moment(from..to, &on[..1]);
    assert_eq!(wires(&one), wires(own)[1..]);
    let ms = s.note_moment(from..from, &[]);
    assert_eq!((&ms["wires"], analyses(&ms).len()), (&json!([]), 2));
    let most = 400_000_000;
    assert!(s.note_moment(0..most, &on).is_object());
    assert_eq!(s.note_moment(0..most + 1, &on), Value::Null);
}

/// What the wires of a note did takes bytes that no decoder may have asked for: it says which.
#[test]
fn a_notes_moment_says_what_to_fetch_for_its_wires() {
    let bytes = synthetic(2000, false);
    let (_, held) = served(bytes.clone());
    let s = Session::bind(Arc::clone(&held), &tables(SWD), vec![]).unwrap();
    let moment = || s.note_moment(MIDDLE, &["SWCLK".to_owned()]);
    assert_eq!(moment()["wires"][0]["did"], Value::Null);
    fetch_rounds(&held, &bytes, || {
        let ranges = moment()["fetch"].clone();
        json!({"ready": ranges == json!([]), "ranges": ranges})
    });
    assert_eq!(moment()["wires"][0]["did"], "400 clocks");
}

/// What a short item's card draws around it is three times as long as it is, not as long as around
/// an instant of the recording.
#[test]
fn a_short_items_moment_is_near_it() {
    let bus = BUS.split("\n\n").next().unwrap();
    let (s, answer) = decoded("i2c", bus, refused(), BindWith::default());
    let ack = card(&s, &answer, 0, "0x10, ACK");
    let [from, to] = [0, 1].map(|i| ack["moment"]["stretch"][i].as_f64().unwrap());
    let lasts = ack["frameEnd"].as_f64().unwrap() - ack["start"].as_f64().unwrap();
    assert_eq!(to - from, 3.0 * lasts);
}

/// What another decoder found further from an item than a window zoomed in on it reaches is decoded
/// where the window is asked for with that around it, and the window's own answer stays as it was.
#[test]
fn a_card_has_what_lies_around_its_item_past_the_window() {
    let [bus, again] = ["bus", "again"].map(|id| {
        let table = BUS.split("\n\n").next().unwrap();
        table.replace("\"bus\"", &format!("\"{id}\""))
    });
    let zoomed = window(536_000, 560_000, 1000.0);
    let both = format!("{bus}\n{again}");
    let (mut s, answer) = decoded("i2c", &both, zoomed, BindWith::default());
    let write =
        |s: &Session, answer: &[Value]| card(s, answer, 0, "Write 0x2C, 0 bytes")["moment"].take();
    let before = write(&s, &answer);
    let around: [i64; 2] = serde_json::from_value(before["lacks"].clone()).unwrap();
    let found = |moment: &Value| {
        let items = moment["beside"][0]["lane"]["items"].as_array().unwrap();
        items.len()
    };
    s.window(&Window {
        around: Some(around),
        ..window(536_000, 560_000, 1000.0)
    })
    .unwrap();
    let further = settled_answer(&mut s);
    let items =
        |answer: &[Value]| -> Vec<Value> { answer.iter().map(|l| l["items"].clone()).collect() };
    assert_eq!(items(&further), items(&answer));
    let after = write(&s, &further);
    assert_eq!(after["lacks"], Value::Null);
    assert_eq!(after["stretch"], before["stretch"]);
    assert!(found(&after) > found(&before), "{after} after {before}");
}

/// A console beside an item is drawn by the lines it printed, not by a box for each letter, and a
/// line is marked where a byte that is drawn of it came wrong.
#[test]
fn a_console_beside_an_item_is_drawn_by_its_lines() {
    let console = |id: &str| {
        let id = format!("[[decode]]\nid = \"{id}\"");
        format!("{id}\ndecoder = \"uart\"\nversion = 1\ninputs = {{ line = \"TX\" }}\n")
    };
    let both = format!("{}\n{}", console("own"), console("other"));
    let near = window(500_000, 1_700_000, 1000.0);
    let (s, answer) = decoded("uart", &both, near, BindWith::default());
    let lines = |byte| {
        let drawn = card(&s, &answer, 0, byte)["moment"]["beside"][0]["lane"]["items"].take();
        let line = |i: &Value| json!([i["labels"], i["start"], i["wrong"].is_object()]);
        drawn
            .as_array()
            .unwrap()
            .iter()
            .map(line)
            .collect::<Vec<_>>()
    };
    let printed = r"\xb1\xc9\x95\x85\x91\xe5\x81sending boot ok";
    // Near the letter nothing is wrong in it, and beside the byte that came wrong more is drawn.
    assert_eq!(lines("0x62 'b'"), [json!([[printed], 30_383.0, false])]);
    let around = lines("0x81");
    assert_eq!(around[0], json!([[printed], 30_383.0, true]));
    assert_eq!(around[1..], [json!([[r"\x1b[0m\x0f"], 2_304_688.0, false])]);
}

/// A transaction of more bytes than a card shows says how many more, and which is the first of
/// them, where the list opens at the rest.
#[test]
fn the_cells_left_out_begin_at_the_first_part_not_shown() {
    const SPI: &str = r#"
        [[decode]]
        id = "bus"
        decoder = "spi"
        version = 1
        inputs = { SCK = "SCK", MOSI = "MOSI", MISO = "MISO", CS = "CS" }
    "#;
    let whole = window(0, 1_000_000, 200_000.0);
    let (s, answer) = decoded("spi", SPI, whole, BindWith::default());
    let long = (answer[0]["items"].as_array().unwrap().iter())
        .map(|i| s.select(0, serde_json::from_value(i["key"].clone()).unwrap()))
        .find(|sel| sel["moreCells"] != 0)
        .unwrap();
    let cells = long["cells"].as_array().unwrap();
    let after = &long["after"];
    let ends = cells.iter().map(|c| c["part"]["end"].as_f64().unwrap());
    let last = ends.fold(0.0, f64::max);
    assert!(cells.iter().all(|c| c["part"]["key"] != after["key"]));
    assert!(
        after["start"].as_f64().unwrap() >= last - 1.0,
        "{after} after {last}"
    );
    assert_eq!(long["parent"], Value::Null);
}

/// An error that a reader expects is drawn and said as any other item, and its card still has what
/// it is to take it back; the others stay errors.
#[test]
fn an_error_expected_marks_nothing_and_its_card_says_so() {
    let (mut s, answer) = decoded("i2c", BUS, refused(), BindWith::default());
    let write = card(&s, &answer, 0, "Write 0x2C, 0 bytes");
    s.expect(
        serde_json::from_value(write["error"]["of"].clone()).unwrap(),
        true,
    );
    let answer = settled_answer(&mut s);
    let marked: Vec<&Value> = (answer[0]["items"].as_array().unwrap().iter())
        .filter(|i| i.get("wrong").is_some())
        .map(|i| &i["labels"][0])
        .collect();
    assert_eq!(marked, ["Write 0x50, 2 bytes: 0x10 0xEE", "Byte refused"]);
    let write = card(&s, &answer, 0, "Write 0x2C, 0 bytes");
    assert_eq!(write["error"]["expected"], true);
    let wrong = |c: &Value| c["error"].as_bool().unwrap();
    assert!(!write["cells"].as_array().unwrap().iter().any(wrong));
    let next = card(&s, &answer, 0, "Write 0x50, 2 bytes: 0x10 0xEE");
    assert_eq!(next["error"]["expected"], false);
    assert!(next["cells"].as_array().unwrap().iter().any(wrong));
}

/// What a reader expects goes by names, so it holds once the analyses are bound again, whatever
/// their places, and for a session that is given it.
#[test]
fn what_a_reader_expects_holds_for_the_next_bind() {
    let expected = |s: &Session, answer: &[Value]| {
        let write = card(s, answer, 0, "Write 0x2C, 0 bytes");
        write["error"]["expected"].clone()
    };
    let (mut s, _) = decoded("i2c", BUS, refused(), BindWith::default());
    s.expect(
        serde_json::from_value(json!({"kind": {"analysis": 0, "kind": 3}})).unwrap(),
        true,
    );
    let answer = settled_answer(&mut s);
    assert_eq!(expected(&s, &answer), true);
    let names = s.expected();
    assert_eq!(
        names,
        json!([{"kind": {"analysis": "bus", "kind": "no-answer"}}])
    );

    // Bound again in place, as a recipe or a move does.
    s.set_shape(vec![]).unwrap();
    s.set_recipe(&BUS.replace("version = 1", "version = 1 "))
        .unwrap();
    s.window(&refused()).unwrap();
    settle(&mut s, |_| false);
    let answer = settled_answer(&mut s);
    assert_eq!(expected(&s, &answer), true);
    assert_eq!(s.expected(), names);

    let with = BindWith {
        expected: serde_json::from_value(names).unwrap(),
        ..BindWith::default()
    };
    let (s, answer) = decoded("i2c", BUS, refused(), with);
    assert_eq!(expected(&s, &answer), true);
    let (s, answer) = decoded("i2c", BUS, refused(), BindWith::default());
    assert_eq!(expected(&s, &answer), false);
}

/// What a sidecar read again says is expected takes the place of all that was, in the plot and in the
/// list of errors: one it has too stays, and one of an analysis that isn't there waits for it.
#[test]
fn what_is_expected_is_what_was_said_last_and_nothing_before() {
    let bytes = file("testdata/decoders/i2c.tickwave");
    let (_, held) = served(bytes.clone());
    let mut s = Session::bind(Arc::clone(&held), &tables(BUS), vec![]).unwrap();
    s.window(&refused()).unwrap();
    s.find_errors();
    let mut said = |named: Value| {
        s.expect_only(serde_json::from_value(named.clone()).unwrap());
        assert_eq!(s.expected(), named);
        errors_over(&mut s, &held, &bytes);
        let answer = settled_answer(&mut s);
        let marked: Vec<Value> = (answer[0]["items"].as_array().unwrap().iter())
            .filter(|i| i.get("wrong").is_some())
            .map(|i| i["labels"][0].clone())
            .collect();
        let errors = s.search(Errors);
        (
            json!(marked),
            errors["found"].clone(),
            errors["expected"].clone(),
        )
    };
    let nobody = json!({"words": "No answer from 0x2C"});
    let refused = json!({"kind": {"analysis": "bus", "kind": "refused"}});
    let elsewhere = json!({"kind": {"analysis": "wire", "kind": "parity"}});
    let [none, write] = [
        json!([]),
        json!(["Write 0x50, 2 bytes: 0x10 0xEE", "Byte refused"]),
    ];
    assert_eq!(said(json!([nobody])), (write.clone(), json!(1), json!(1)));
    assert_eq!(
        said(json!([refused, elsewhere, nobody])),
        (none, json!(0), json!(2))
    );
    assert_eq!(
        said(json!([nobody, elsewhere])),
        (write, json!(1), json!(1))
    );
    assert_eq!(said(json!([])).1, json!(2));
}
