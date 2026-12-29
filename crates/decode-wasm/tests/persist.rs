//! A persistence view's fold in the decode worker (`persist::Persist`), natively, over tickwave's
//! own SWD capture (web/fixtures/identify-swd.tickwave, 1 ns a tick) and synthetic recordings: its
//! counts against the edges read directly, its image and dash, traces sharing a row, the values
//! each shows, its looks changed with no refold, a decoded anchor and a paint filter fed from a
//! decode session's walk, a span an alias names, each refusal's words, and the plan that fetches
//! its blocks ahead, a stretch at a time.

use escapement_tickwave_decode_wasm::bytes::{Fetch, Held};
use escapement_tickwave_decode_wasm::persist::Persist;
use escapement_tickwave_decode_wasm::session::Session;
use escapement_tickwave_view::format::annotations::{self, Pending};
use escapement_tickwave_view::format::decode::Footer;
use escapement_tickwave_view::{Cache, Recording};
use serde_json::{Value, json};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

fn capture() -> Vec<u8> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read(root.join("web/fixtures/identify-swd.tickwave")).unwrap()
}

/// A file in memory, its synchronous reads counted.
struct Served {
    bytes: Vec<u8>,
    reads: AtomicU64,
}

struct Reader(Arc<Served>);

impl Fetch for Reader {
    fn fetch(&self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        self.0.reads.fetch_add(1, Ordering::Relaxed);
        let end = (offset as usize).checked_add(len);
        let end = end.filter(|&e| e <= self.0.bytes.len());
        Ok(self.0.bytes[offset as usize..end.ok_or(io::ErrorKind::UnexpectedEof)?].to_vec())
    }
}

fn served(bytes: Vec<u8>) -> (Arc<Served>, Arc<Held>) {
    let s = Arc::new(Served {
        bytes,
        reads: AtomicU64::new(0),
    });
    let size = s.bytes.len() as u64;
    (
        Arc::clone(&s),
        Arc::new(Held::new(size, Box::new(Reader(s)), 64 << 20)),
    )
}

const SWD: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;

/// The table `body` declares, as the sidecar's answer's `persistences` gives it to the worker.
fn table(file: &[u8], body: &str) -> String {
    let header = Footer::parse_file(file).unwrap().header;
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{}\"\n{SWD}\n\
         [[persistence]]\nid = \"t\"\n{body}",
        header.content_id
    );
    let (tables, problems) = annotations::persistences(&hand, &[], &header);
    assert!(problems.is_empty(), "{problems:?}");
    serde_json::to_string(&tables[0]).unwrap()
}

/// 400 columns over -1 µs to 3 µs; a digital row of 17 px from the top and, where `two`, a
/// second from 20.
fn grid(two: bool) -> String {
    let mut rows = vec![json!({"top": 0, "height": 17})];
    if two {
        rows.push(json!({"top": 20, "height": 17}));
    }
    json!({"window": [-1000, 3000], "columns": 400, "rows": rows}).to_string()
}

const INK: [u8; 3] = [10, 20, 30];

fn looks(n: usize, dash: Option<[f64; 2]>) -> String {
    Value::from(
        (0..n)
            .map(|_| json!({"rgb": INK, "dash": dash}))
            .collect::<Vec<_>>(),
    )
    .to_string()
}

fn persist(
    file: &[u8],
    held: &Arc<Held>,
    body: &str,
    two: bool,
    dash: Option<[f64; 2]>,
) -> Persist {
    let t = table(file, body);
    let n = if two { 2 } else { 1 };
    Persist::new(
        Arc::clone(held),
        Cache::new(64 << 20),
        &t,
        &grid(two),
        &looks(n, dash),
    )
    .unwrap()
}

/// Steps `p` until nothing more folds; where it stands.
fn settle(p: &mut Persist) -> Value {
    for _ in 0..100_000 {
        let state = p.step(&mut || true).unwrap();
        if state["complete"] == true || state["refused"] != Value::Null {
            return state;
        }
        if state["waiting"] != Value::Null {
            return state;
        }
    }
    panic!("never settled");
}

/// SWCLK's rises in `span`, from its edges: the level alternates from its level at the start.
fn rises(file: &[u8], span: std::ops::Range<i64>) -> u64 {
    let rec = Recording::open(Arc::new(file.to_vec()), Cache::new(64 << 20)).unwrap();
    let c = rec.channel("SWCLK").unwrap();
    let (high, edges) = rec
        .edges(c, span.start, span.end, &AtomicBool::new(false))
        .unwrap();
    (0..edges.len()).filter(|i| (i % 2 == 0) != high).count() as u64
}

const RISE: &str = "anchor = \"SWCLK:rise\"\naround = \"-1us..3us\"\n";
const SPAN: &str = "span = \"377.05ms..377.12ms\"\n";

/// The pixel at (`x`, `y`) of an image `w` wide.
fn pixel(image: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    image[(y * w + x) * 4..][..4].try_into().unwrap()
}

#[test]
fn a_fold_counts_each_rise_in_its_span_and_shades_where_each_passes() {
    let file = capture();
    let (_, held) = served(file.clone());
    let body =
        format!("{RISE}{SPAN}traces = [{{ channel = \"SWCLK\" }}, {{ channel = \"SWDIO\" }}]\n");
    let mut p = persist(&file, &held, &body, true, None);
    p.give("{}").unwrap();
    let state = settle(&mut p);
    // Digital traces show no values.
    assert_eq!(state["shown"], json!([null, null]));
    let want = rises(&file, 377_050_000..377_120_000);
    assert!(want > 0);
    assert_eq!(state["folded"], json!([want]));
    assert_eq!(state["complete"], true);
    // The whole recording holds more.
    let whole = format!("{RISE}traces = [{{ channel = \"SWCLK\" }}]\n");
    let mut all = persist(&file, &held, &whole, false, None);
    all.give("{}").unwrap();
    assert_eq!(
        settle(&mut all)["folded"],
        json!([rises(&file, 0..i64::MAX / 2)])
    );

    // A quarter of the way across is the anchor: every occurrence is low just before it and high
    // just after, on SWCLK's row, whose high rail is its top pixel row.
    assert_eq!(p.size(), (400, 37));
    let image = p.image();
    let zero = 100;
    assert_eq!(
        pixel(&image, 400, zero + 3, 0),
        [INK[0], INK[1], INK[2], 255]
    );
    assert_eq!(
        pixel(&image, 400, zero - 3, 16),
        [INK[0], INK[1], INK[2], 255]
    );
    assert_eq!(pixel(&image, 400, zero - 3, 0)[3], 0);
    assert_eq!(pixel(&image, 400, zero + 3, 16)[3], 0);
    // Between the rows, nothing.
    assert!((0..400).all(|x| pixel(&image, 400, x, 18)[3] == 0));
    // The count there, and the occurrences it is of.
    assert_eq!(
        p.count_at(zero as u32 + 3, 0),
        json!([{"trace": 0, "count": want, "folded": want}])
    );
}

#[test]
fn a_dash_cuts_the_image_and_a_face_change_shades_it_again_with_no_refold() {
    let file = capture();
    let (_, held) = served(file.clone());
    let body = format!("{RISE}{SPAN}traces = [{{ channel = \"SWCLK\" }}]\n");
    let mut plain = persist(&file, &held, &body, false, None);
    let mut dashed = persist(&file, &held, &body, false, Some([3.0, 1.5]));
    for p in [&mut plain, &mut dashed] {
        p.give("{}").unwrap();
        settle(p);
    }
    let (a, b) = (plain.image(), dashed.image());
    // 3 px drawn, then 1.5 px left out: a column is drawn where its middle is.
    let drawn = |x: usize| (x as f64 + 0.5) % 4.5 < 3.0;
    let (mut cut, mut kept) = (0, 0);
    for y in 0..17 {
        for x in 0..400 {
            let (pa, pb) = (pixel(&a, 400, x, y), pixel(&b, 400, x, y));
            match drawn(x) {
                true => assert_eq!(pa, pb, "({x}, {y})"),
                false => assert_eq!(pb[3], 0, "({x}, {y})"),
            }
            cut += usize::from(!drawn(x) && pa[3] > 0);
            kept += usize::from(drawn(x) && pa[3] > 0);
        }
    }
    assert!(cut > 0 && kept > 0);
    let before = plain.state();
    plain
        .set_looks(&json!([{"rgb": [200, 100, 0]}]).to_string())
        .unwrap();
    assert_eq!(plain.state(), before);
    assert_eq!(pixel(&plain.image(), 400, 103, 0), [200, 100, 0, 255]);
}

/// D digital, rising at ticks 100 and 300; A and B analog in volts, a sample a tick, 1 ms a tick:
/// A at 1 V throughout, and B at 1 V about D's first rise and 0 V about its second.
fn overlapping() -> Vec<u8> {
    use escapement_tickwave_view::format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_view::format::model::Ratio;
    use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
    let timebase = Ratio::integer(1000).unwrap();
    let analog = || DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), AnalogCoding::F32);
    let channel = |name: &str, kind| {
        DeclaredChannel::new(name.into(), kind).with_source_name(name.to_lowercase())
    };
    let d = Declaration::new(
        timebase,
        vec![
            channel("D", DeclaredKind::digital(false)),
            channel("A", analog()),
            channel("B", analog()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    );
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    for t in [100, 200, 300] {
        w.edge(0, t).unwrap();
    }
    for c in [1, 2] {
        w.run(c, 0, 0).unwrap();
        for k in 0..400 {
            let v: f32 = if c == 2 && k >= 200 { 0.0 } else { 1.0 };
            w.sample(c, v).unwrap();
        }
    }
    let mut file = w.take_output();
    file.extend(w.finish(400, &[400], Finish::default()).unwrap().tail);
    file
}

#[test]
fn traces_in_one_row_shade_each_over_those_before_it() {
    let file = overlapping();
    let (_, held) = served(file.clone());
    let body = "anchor = \"D:rise\"\naround = \"-10ms..10ms\"\nscale = \"shared\"\n\
                traces = [{ channel = \"A\" }, { channel = \"B\" }]\n";
    let grid = json!({"window": [-10, 10], "columns": 20,
        "rows": [{"top": 0, "height": 11, "values": [[0.0, 1.0], [0.0, 1.0]]}]});
    let looks = json!([{"rgb": [255, 0, 0]}, {"rgb": [0, 0, 255]}]);
    let t = table(&file, body);
    let mut p = Persist::new(
        Arc::clone(&held),
        Cache::new(1 << 20),
        &t,
        &grid.to_string(),
        &looks.to_string(),
    )
    .unwrap();
    p.give("{}").unwrap();
    let state = settle(&mut p);
    assert_eq!(state["folded"], json!([2]));
    // The values each took over the window (`Fold::values`): A 1 V throughout, B 0 to 1 V.
    assert_eq!(state["shown"], json!([[1.0, 1.0], [0.0, 1.0]]));
    let image = p.image();
    // Its top pixel row: A's 1 V both times, all of them; B's once, the floor, 51 of 255, over it.
    assert_eq!(pixel(&image, 20, 5, 0), [204, 0, 51, 255]);
    // Its bottom one: B's 0 V once, alone.
    assert_eq!(pixel(&image, 20, 5, 10), [0, 0, 255, 51]);
}

/// A session of `SWD` over `held`, with alias `read` of the transfer at 377,095,057.
fn session(held: &Arc<Held>) -> Session {
    let tables = annotations::recipe(SWD).unwrap();
    let alias: Pending = serde_json::from_value(json!({
        "id": "read", "ref": "swd/transfer/377095057", "label": "The read", "kind": null,
        "text": null, "paint": null, "values": null
    }))
    .unwrap();
    Session::bind(Arc::clone(held), &tables, vec![(0, alias)]).unwrap()
}

/// Steps the session and the fold by turns, as the worker does, until the fold settles.
fn walked(s: &mut Session, p: &mut Persist) -> Value {
    for _ in 0..1_000_000 {
        s.step(&mut || true).unwrap();
        p.feed(s);
        let state = p.step(&mut || true).unwrap();
        if state["complete"] == true || state["refused"] != Value::Null {
            return state;
        }
    }
    panic!("never settled");
}

#[test]
fn a_decoded_anchor_and_an_aliass_span_come_from_the_sessions_walk() {
    let file = capture();
    let (_, held) = served(file.clone());
    let mut s = session(&held);
    // The read is one transfer: its own start is the one transfer that starts in its span.
    let body = "anchor = \"swd/transfer\"\naround = \"-2us..60us\"\nspan = \"@read\"\n\
                traces = [{ channel = \"SWDIO\" }]\n";
    let mut p = persist(&file, &held, body, false, None);
    p.give(r#"{"decode": true}"#).unwrap();
    let state = walked(&mut s, &mut p);
    assert_eq!(state["folded"], json!([1]), "{state}");
    assert_eq!(state["failed"], Value::Null);
    // Over the whole recording, more than one.
    let body =
        "anchor = \"swd/transfer\"\naround = \"-2us..60us\"\ntraces = [{ channel = \"SWDIO\" }]\n";
    let mut p = persist(&file, &held, body, false, None);
    p.give(r#"{"decode": true}"#).unwrap();
    let state = walked(&mut s, &mut p);
    assert!(state["folded"][0].as_u64().unwrap() > 1, "{state}");
}

/// What a view set up on a decoded kind opens with, and where the strip marks it: known as soon as a
/// transfer's length is, and where its part has none, once that is all looked at.
#[test]
fn a_decoded_anchor_says_how_long_one_usually_is_and_where_they_are() {
    let file = capture();
    let (_, held) = served(file.clone());
    let mut s = session(&held);
    let mut taken = |span: &str| {
        let body = format!(
            "anchor = \"swd/transfer\"\naround = \"-2us..60us\"\n{span}\
             traces = [{{ channel = \"SWDIO\" }}]\n"
        );
        let mut p = persist(&file, &held, &body, false, None);
        p.give(r#"{"decode": true}"#).unwrap();
        assert_eq!(p.step(&mut || true).unwrap()["usual"], Value::Null);
        walked(&mut s, &mut p)
    };
    let state = taken("");
    let lasts = state["usual"]["lasts"].as_i64().unwrap();
    assert!((1000..100_000).contains(&lasts), "{lasts} ns");
    // One for each part of the recording that has any, however many it has.
    let part = Footer::parse_file(&file).unwrap().header.length / 2048;
    let starts = state["starts"].as_array().unwrap();
    let parts: Vec<i64> = starts.iter().map(|t| t.as_i64().unwrap() / part).collect();
    assert!(
        parts.len() > 1 && parts.is_sorted_by(|a, b| a < b),
        "{parts:?}"
    );
    assert!(state["folded"][0].as_u64().unwrap() > parts.len() as u64);
    let state = taken("span = \"0ns..1ns\"\n");
    assert!(state["usual"]["between"].is_i64(), "{state}");
    assert_eq!(state["starts"], json!([]));
}

/// An edge's is the page's to find: the fold says nothing of it.
#[test]
fn a_fold_at_an_edge_says_nothing_of_what_is_usual() {
    let file = capture();
    let (_, held) = served(file.clone());
    let body = format!("{RISE}traces = [{{ channel = \"SWCLK\" }}]\n");
    let mut p = persist(&file, &held, &body, false, None);
    p.give("{}").unwrap();
    let state = settle(&mut p);
    assert_eq!(
        (&state["usual"], &state["starts"]),
        (&Value::Null, &json!([]))
    );
}

#[test]
fn a_paint_filter_keeps_the_occurrences_the_decode_paints_its_role() {
    let file = capture();
    let (_, held) = served(file.clone());
    let mut s = session(&held);
    let body = format!(
        "{RISE}paint = {{ channel = \"SWDIO\", role = \"target\" }}\n\
         traces = [{{ channel = \"SWCLK\" }}]\n"
    );
    let mut p = persist(&file, &held, &body, false, None);
    p.give(r#"{"decode": true}"#).unwrap();
    let painted = walked(&mut s, &mut p)["folded"][0].as_u64().unwrap();
    let all = rises(&file, 0..i64::MAX / 2);
    assert!(0 < painted && painted < all, "{painted} of {all}");
}

#[test]
fn a_table_that_cant_fold_says_why_in_the_checks_words() {
    let file = capture();
    let (_, held) = served(file.clone());
    let refused = |body: &str, given: &str, decode: bool| {
        let mut p = persist(&file, &held, body, false, None);
        p.give(given).unwrap();
        let state = match decode {
            true => walked(&mut session(&held), &mut p),
            false => settle(&mut p),
        };
        state["refused"].as_str().map(str::to_owned)
    };
    let kind =
        "anchor = \"swd/transfr\"\naround = \"-1us..1us\"\ntraces = [{ channel = \"SWCLK\" }]\n";
    assert_eq!(
        refused(kind, r#"{"decode": true}"#, true).as_deref(),
        Some("anchor \"swd/transfr\": decoder swd declares no kind \"transfr\"")
    );
    let role = format!(
        "{RISE}paint = {{ channel = \"SWDIO\", role = \"targt\" }}\n\
         traces = [{{ channel = \"SWCLK\" }}]\n"
    );
    assert_eq!(
        refused(&role, r#"{"decode": true}"#, true).as_deref(),
        Some(concat!(
            "paint: no role \"targt\": ",
            "neither the sidecar nor a decoder of its analyses declares it"
        ))
    );
    // A role the sidecar declares is no refusal.
    assert_eq!(
        refused(&role, r#"{"decode": true, "roles": ["targt"]}"#, true),
        None
    );
    let nope = format!("{RISE}span = \"@nope\"\ntraces = [{{ channel = \"SWCLK\" }}]\n");
    for (given, decode) in [("{}", false), (r#"{"decode": true}"#, true)] {
        assert_eq!(
            refused(&nope, given, decode).as_deref(),
            Some("span names no annotation \"nope\""),
            "{given}"
        );
    }
    assert_eq!(
        refused(kind, "{}", false).as_deref(),
        Some("it needs the decoders, and the view's decode didn't bind")
    );
}

/// While the view shows a channel moved or trimmed, a fold refuses in words saying it folds the
/// capture as converted and folds nothing, whatever else it would refuse for; with none, the same
/// table folds.
#[test]
fn a_fold_refuses_while_a_channel_is_shaped() {
    let file = capture();
    let (_, held) = served(file.clone());
    let rises = format!("{RISE}traces = [{{ channel = \"SWCLK\" }}]\n");
    let words =
        "it folds the capture as converted: Save the capture to fold its channels moved or trimmed";
    let mut p = persist(&file, &held, &rises, false, None);
    p.give(r#"{"shaped": true}"#).unwrap();
    let state = settle(&mut p);
    assert_eq!(state["refused"], words);
    assert_eq!(state["folded"], json!([0]));
    assert_eq!(state["waiting"], Value::Null);
    let mut p = persist(&file, &held, &rises, false, None);
    p.give(r#"{"shaped": false}"#).unwrap();
    let state = settle(&mut p);
    assert_eq!(state["refused"], Value::Null);
    assert!(state["folded"][0].as_u64().unwrap() > 0, "{state}");
    // A table that would need the decoders says the shape first.
    let kind =
        "anchor = \"swd/transfr\"\naround = \"-1us..1us\"\ntraces = [{ channel = \"SWCLK\" }]\n";
    let mut p = persist(&file, &held, kind, false, None);
    p.give(r#"{"shaped": true}"#).unwrap();
    assert_eq!(settle(&mut p)["refused"], words);
}

#[test]
fn a_grid_whose_image_is_past_the_most_a_fold_draws_is_refused() {
    let file = capture();
    let (_, held) = served(file.clone());
    let t = table(
        &file,
        &format!("{RISE}traces = [{{ channel = \"SWCLK\" }}]\n"),
    );
    let grid = |top: u32| {
        json!({"window": [-1000, 3000], "columns": 4096, "rows": [{"top": top, "height": 16}]})
            .to_string()
    };
    let open = |top: u32| {
        Persist::new(
            Arc::clone(&held),
            Cache::new(1 << 20),
            &t,
            &grid(top),
            &looks(1, None),
        )
    };
    // 4,096 columns by 4,096 rows is the most: 2^24 pixels.
    assert!(open(4080).is_ok());
    let Err(why) = open(4081) else {
        panic!("a grid one pixel row past the most");
    };
    assert_eq!(
        why,
        "the grid: an image of 4096 by 4097 pixels is past the most a fold draws"
    );
}

/// Fetches what `p` plans, round by round, into `held`.
fn fetch_planned(p: &mut Persist, held: &Held, file: &[u8]) {
    for _ in 0..8 {
        let plan = p.plan().unwrap();
        for r in plan["ranges"].as_array().unwrap() {
            let (o, l) = (
                r[0].as_u64().unwrap() as usize,
                r[1].as_u64().unwrap() as usize,
            );
            held.add(o as u64, file[o..o + l].to_vec());
        }
        if plan["ready"] == true {
            break;
        }
    }
}

/// A clock CLK of about 50 MHz for 4 ms, 1 ns a tick, rising first at tick 10, each edge 7 to 13 ns
/// after the last as a probe's clock wanders, so its blocks of 4 KiB don't compress to nothing:
/// the file, and how many rises it holds.
fn clock() -> (Vec<u8>, u64) {
    use escapement_tickwave_view::format::header::{
        Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_view::format::model::Ratio;
    use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let d = Declaration::new(
        timebase,
        vec![
            DeclaredChannel::new("CLK".into(), DeclaredKind::digital(false))
                .with_source_name("clk".into()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    );
    let length = 4_000_000;
    let mut w = Writer::new(d, WriteOptions::default().with_block_bytes(4 << 10)).unwrap();
    let (mut t, mut seed, mut edges) = (10, 1u32, 0u64);
    while t < length {
        w.edge(0, t).unwrap();
        edges += 1;
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        t += 7 + i64::from(seed >> 16) % 7;
    }
    let mut file = w.take_output();
    file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
    (file, edges.div_ceil(2))
}

#[test]
fn the_plan_fetches_the_folds_blocks_ahead() {
    let (file, rises) = clock();
    let header = Footer::parse_file(&file).unwrap().header;
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{}\"\n\n\
         [[persistence]]\nid = \"clk\"\nanchor = \"CLK:rise\"\naround = \"-20ns..60ns\"\n\
         traces = [{{ channel = \"CLK\" }}]\n",
        header.content_id
    );
    let table =
        serde_json::to_string(&annotations::persistences(&hand, &[], &header).0[0]).unwrap();
    let grid = json!({"window": [-20, 60], "columns": 80, "rows": [{"top": 0, "height": 17}]});
    // The synchronous reads the steps make, the open's left out, planned or not. The file is
    // under one stretch of a plan: a plan past its first stretch isn't met here.
    let reads = |plan: bool| {
        let (s, held) = served(file.clone());
        let mut p = Persist::new(
            Arc::clone(&held),
            Cache::new(64 << 20),
            &table,
            &grid.to_string(),
            &looks(1, None),
        )
        .unwrap();
        p.give("{}").unwrap();
        let opened = s.reads.load(Ordering::Relaxed);
        for _ in 0..1_000_000 {
            if plan {
                fetch_planned(&mut p, &held, &file);
            }
            if p.step(&mut || false).unwrap()["complete"] == true {
                break;
            }
        }
        (
            s.reads.load(Ordering::Relaxed) - opened,
            p.state()["folded"].clone(),
        )
    };
    let (unplanned, folded) = reads(false);
    let (planned, same) = reads(true);
    assert_eq!(folded, same);
    assert_eq!(folded, json!([rises]));
    // Unplanned, the steps read the blocks synchronously; planned, they read none.
    assert!(unplanned > 0);
    assert_eq!(
        planned, 0,
        "{planned} synchronous reads planned, {unplanned} not"
    );
}

/// CLK, rising every microsecond, and A, a noisy analog line sampled every tick, its values
/// between 0 and 1 as a white noise's, which hardly compress: `length` ticks at 1 ns a tick, in
/// blocks of 64 KiB. The file, and how many rises CLK holds.
fn busy(length: i64) -> (Vec<u8>, u64) {
    use escapement_tickwave_view::format::header::{
        AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_view::format::model::Ratio;
    use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let analog = DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), AnalogCoding::F32);
    let d = Declaration::new(
        timebase,
        vec![
            DeclaredChannel::new("CLK".into(), DeclaredKind::digital(false))
                .with_source_name("clk".into()),
            DeclaredChannel::new("A".into(), analog).with_source_name("a".into()),
        ],
        vec![SourceHeader::new(
            SourceFormat::Other("test".into()),
            timebase,
        )],
    )
    // A bucket a sample: the file has to be longer than a few stretches of the plan.
    .with_overview_shift(0);
    let options = (WriteOptions::default().with_block_bytes(64 << 10))
        .with_level(1)
        .with_promise_with_items(true);
    let mut w = Writer::new(d, options).unwrap();
    w.run(1, 0, 0).unwrap();
    // The two lines' items in time order, as an instrument hands them over.
    let (mut clk, mut seed, mut rises) = (500, 7u32, 0);
    for t in 0..length {
        if t == clk {
            w.edge(0, clk).unwrap();
            rises += u64::from(clk % 1_000 == 500);
            clk += 500;
        }
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        w.sample(1, seed as f32 / u32::MAX as f32).unwrap();
    }
    let mut file = w.take_output();
    file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
    (file, rises)
}

#[test]
fn the_plan_moves_on_past_its_first_stretch() {
    let (file, rises) = busy(2_400_000);
    let header = Footer::parse_file(&file).unwrap().header;
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{}\"\n\n\
         [[persistence]]\nid = \"a\"\nanchor = \"CLK:rise\"\naround = \"-200ns..200ns\"\n\
         traces = [{{ channel = \"A\" }}]\n",
        header.content_id
    );
    let table =
        serde_json::to_string(&annotations::persistences(&hand, &[], &header).0[0]).unwrap();
    // Fine enough that the fold reads A's samples, not its overview.
    let grid = json!({"window": [-200, 200], "columns": 256,
        "rows": [{"top": 0, "height": 8, "values": [[0.0, 1.0]]}]});
    // The steps' synchronous reads, the open's left out; the plans that fetched blocks, the
    // stretches the fold's blocks came in; and what it folded. Planned or not.
    let run = |plan: bool| {
        let (s, held) = served(file.clone());
        let mut p = Persist::new(
            Arc::clone(&held),
            Cache::new(64 << 20),
            &table,
            &grid.to_string(),
            &looks(1, None),
        )
        .unwrap();
        p.give("{}").unwrap();
        let opened = s.reads.load(Ordering::Relaxed);
        let mut stretches = 0;
        for _ in 0..1_000_000 {
            for _ in 0..8 {
                if !plan {
                    break;
                }
                let planned = p.plan().unwrap();
                let ranges = planned["ranges"].as_array().unwrap();
                for r in ranges {
                    let (o, l) = (
                        r[0].as_u64().unwrap() as usize,
                        r[1].as_u64().unwrap() as usize,
                    );
                    held.add(o as u64, file[o..o + l].to_vec());
                }
                if planned["ready"] == true {
                    stretches += usize::from(!ranges.is_empty());
                    break;
                }
            }
            if p.step(&mut || false).unwrap()["complete"] == true {
                break;
            }
        }
        let sync = s.reads.load(Ordering::Relaxed) - opened;
        (sync, stretches, p.state()["folded"].clone())
    };
    assert!(file.len() > 3 * (4 << 20), "{} bytes", file.len());
    let (unplanned, _, folded) = run(false);
    let (planned, stretches, same) = run(true);
    assert_eq!(folded, json!([rises]));
    assert_eq!(same, folded);
    // More than one stretch: the plan moved on as the fold did. Only the step that passes a
    // stretch's end reads synchronously, the blocks it meets before the next plan.
    assert!(stretches > 1, "{stretches} stretches");
    assert!(
        planned * 4 < unplanned,
        "{planned} synchronous reads planned over {stretches} stretches, {unplanned} not"
    );
}
