//! The gaps and breaks a block lists when it closes (FORMAT.md, "Index" and "Limits"): they come
//! together after its record, so a page they fill can have more of them behind it. A reader in
//! order, verify and repair take as many as a writer can list at once, and refuse more.

use escapement_tickwave_format::compress::compress;
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, IntCoding, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Digital, Gap, Ratio, Recording, Samples, Source,
};
use escapement_tickwave_format::reader::{Ending, Event, Reader};
use escapement_tickwave_format::record::{self, BlockHead, Kind, Next};
use escapement_tickwave_format::repair::repair;
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

/// The table codes of a channel's blocks, an overview level, a gap list and a break list.
const BLOCKS: u8 = 0;
const LEVEL: u8 = 1;
const GAPS: u8 = 2;
const BREAKS: u8 = 3;

fn timebase() -> Ratio {
    Ratio::integer(1_000_000_000).unwrap()
}

fn declaration(channels: Vec<DeclaredChannel>) -> Declaration {
    Declaration::new(
        timebase(),
        channels,
        vec![SourceHeader::new(
            SourceFormat::Other("t".into()),
            timebase(),
        )],
    )
    .with_overview_shift(12)
}

fn digital(name: &str) -> DeclaredChannel {
    DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
        .with_source_name(name.to_lowercase())
}

fn int8() -> IntCoding {
    IntCoding::new(8, false)
}

fn analog(name: &str, period: i64) -> DeclaredChannel {
    DeclaredChannel::new(
        name.into(),
        DeclaredKind::analog(
            "V".into(),
            Ratio::integer(period as u64).unwrap(),
            AnalogCoding::Int(int8()),
        ),
    )
    .with_source_name(name.to_lowercase())
}

/// The default options but for a faster zstd level: the default block size.
fn options() -> WriteOptions {
    WriteOptions::default().with_level(3)
}

fn model(length: i64, channels: Vec<(&str, ChannelData)>) -> Recording {
    Recording {
        timebase: timebase(),
        length,
        channels: channels
            .into_iter()
            .map(|(name, data)| Channel {
                name: name.into(),
                source_name: name.to_lowercase(),
                source: 0,
                data,
                shaping: Default::default(),
            })
            .collect(),
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("t".into()), timebase())],
    }
}

fn model_digital(length: i64, edges: Vec<i64>, gaps: Vec<Gap>) -> ChannelData {
    ChannelData::Digital(Digital {
        initial: false,
        end: length,
        count: edges.len() as u64,
        edges: Box::new(edges.into_iter()),
        gaps,
    })
}

fn model_analog(period: i64, codes: Vec<u64>, breaks: Vec<Break>) -> ChannelData {
    ChannelData::Analog(Analog {
        unit: "V".into(),
        first: 0,
        phase: None,
        period: Ratio::integer(period as u64).unwrap(),
        count: codes.len() as u64,
        breaks,
        lost_before: 0,
        lost_after: 0,
        significant: None,
        samples: Samples::U64(int8(), Box::new(codes.into_iter())),
    })
}

/// Every event a reader in order takes from `file`, or its first error and the offset of the
/// record it refused.
fn read_in_order(file: &[u8]) -> Result<(Vec<Event>, Ending), (DecodeError, u64)> {
    let mut r = Reader::default();
    r.feed(file);
    let mut events = Vec::new();
    loop {
        match r.next_event() {
            Ok(Some(e)) => events.push(e),
            Ok(None) => break,
            Err(e) => return Err((e, r.record_at())),
        }
    }
    Ok((events, r.end().map_err(|e| (e, r.record_at()))?))
}

/// Each record's kind, offset and length, framing included.
fn records(file: &[u8]) -> Vec<(u8, usize, usize, Vec<u8>)> {
    let mut out = Vec::new();
    let mut at = escapement_tickwave_format::header::PREAMBLE_LEN;
    while let Next::Record { kind, payload, len } = record::next(&file[at..], usize::MAX) {
        out.push((kind, at, len, payload.to_vec()));
        at += len;
    }
    out
}

/// Whether a record is a page of channel `c`'s `table`.
fn page_of(r: &(u8, usize, usize, Vec<u8>), c: u32, table: u8) -> bool {
    let kind = match table {
        GAPS | BREAKS => Kind::ListPage,
        _ => Kind::IndexPage,
    };
    r.0 == kind as u8 && r.3[..4] == c.to_le_bytes() && r.3[4] == table
}

/// The most pages of channel `c`'s `table` that come together right after one of its blocks.
/// With three, the block listed more than two pages' worth: more than 4,096 entries came behind
/// the first page.
fn most_pages_after_a_block(events: &[Event], c: u32, table: u8) -> usize {
    let mut most = 0;
    let mut run = None;
    for e in events {
        match e {
            Event::Block(b) if b.head.channel == c => run = Some(0),
            Event::Page { head, .. } if head.channel == c && head.table == table => {
                if let Some(n) = run.as_mut() {
                    *n += 1;
                    most = most.max(*n);
                }
            }
            _ => run = None,
        }
    }
    most
}

/// `file`, finished, cut before its footer and repaired: the file it was.
fn repairs_to_itself(file: &[u8]) {
    let footer_at = Footer::parse_file(file).unwrap().trailer.footer_offset as usize;
    let r = repair(&file[..footer_at], 3).unwrap();
    let fixed = [&file[..r.keep as usize], &r.tail[..]].concat();
    assert!(fixed == file, "the repaired file differs");
}

/// D, a period every 1,000 ticks: rising at 100, not known from 300 to 400 and high after,
/// falling at 600. With the default block size a block lists about 50,000 gaps when it closes,
/// a dozen pages of them.
#[test]
fn a_block_that_lists_many_pages_of_gaps_is_read_verified_and_repaired() {
    const PERIODS: i64 = 60_000;
    let length = PERIODS * 1_000;
    let mut w = Writer::new(
        declaration(vec![digital("D")]),
        options().with_promise_with_items(true),
    )
    .unwrap();
    let mut file = w.take_output();
    let (mut edges, mut gaps) = (Vec::new(), Vec::new());
    for k in 0..PERIODS {
        let at = k * 1_000;
        let gap = Gap {
            from: at + 300,
            to: at + 400,
            level: true,
        };
        w.edge(0, at + 100).unwrap();
        w.gap(0, gap).unwrap();
        w.edge(0, at + 600).unwrap();
        edges.extend([at + 100, at + 600]);
        gaps.push(gap);
        file.extend(w.take_output());
    }
    file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
    let (events, ending) = read_in_order(&file).unwrap();
    assert_eq!(ending, Ending::Complete);
    let pages = most_pages_after_a_block(&events, 0, GAPS);
    assert!(pages >= 3, "{pages} pages after a block");
    verify(
        &file[..],
        model(length, vec![("D", model_digital(length, edges, gaps))]),
    )
    .unwrap();
    repairs_to_itself(&file);
}

/// A run of one sample every 10 ticks: a block of 20,000 samples lists 19,999 breaks.
#[test]
fn a_block_that_lists_many_pages_of_breaks_is_read_verified_and_repaired() {
    const RUNS: u64 = 20_000;
    let length = RUNS as i64 * 10;
    let mut w = Writer::new(declaration(vec![analog("V", 1)]), options()).unwrap();
    let mut file = w.take_output();
    let (mut codes, mut breaks) = (Vec::new(), Vec::new());
    for k in 0..RUNS {
        let tick = k as i64 * 10;
        w.run(0, tick, 0).unwrap();
        w.sample(0, k % 256).unwrap();
        codes.push(k % 256);
        if k > 0 {
            breaks.push(Break::new(k, tick, 0));
        }
        file.extend(w.take_output());
    }
    file.extend(w.finish(length, &[], Finish::default()).unwrap().tail);
    let (events, ending) = read_in_order(&file).unwrap();
    assert_eq!(ending, Ending::Complete);
    let pages = most_pages_after_a_block(&events, 0, BREAKS);
    assert!(pages >= 3, "{pages} pages after a block");
    verify(
        &file[..],
        model(length, vec![("V", model_analog(1, codes, breaks))]),
    )
    .unwrap();
    repairs_to_itself(&file);
}

/// Q's gaps in each half of the quiet recording, and the tick between the halves.
const QUIET: i64 = 20_000;
const TURN: i64 = QUIET * 100;

fn quiet_gap(k: i64) -> Gap {
    Gap {
        from: 100 * k + 10,
        to: 100 * k + 20,
        level: false,
    }
}

/// Periods `ks` of the quiet recording: a gap of Q, and two samples of V.
fn quiet(w: &mut Writer, out: &mut Vec<u8>, ks: std::ops::Range<i64>) {
    for k in ks {
        w.gap(0, quiet_gap(k)).unwrap();
        w.sample(1, (k % 256) as u64).unwrap();
        w.sample(1, ((k + 128) % 256) as u64).unwrap();
        out.extend(w.take_output());
    }
}

fn quiet_writer() -> (Writer, Vec<u8>) {
    let mut w = Writer::new(declaration(vec![digital("Q"), analog("V", 50)]), options()).unwrap();
    w.run(1, 0, 0).unwrap();
    let out = w.take_output();
    (w, out)
}

/// Q, quiet as Verge's range flags and DIO pins are, beside V, sampled every 50 ticks: Q has gaps
/// and no edges, so its block stays open while they pile up. The flush at `TURN` closes it and
/// lists the first 20,000 together, and the finish closes the next and lists the rest.
#[test]
fn a_quiet_channels_gaps_wait_for_one_block_and_a_crash_among_them_is_repaired() {
    let length = 2 * TURN;
    let (mut w, mut file) = quiet_writer();
    quiet(&mut w, &mut file, 0..QUIET);
    w.flush(TURN).unwrap();
    file.extend(w.take_output());
    quiet(&mut w, &mut file, QUIET..2 * QUIET);
    let crashed_at = file.len();
    let f = w.finish(length, &[length], Finish::default()).unwrap();
    file.extend(&f.tail);
    assert_eq!(
        f.header.channels[0].blocks, 2,
        "Q's blocks: the flush's and the finish's"
    );

    // A crash after the second 20,000 gaps' records, half a record into the finish: repair keeps
    // the records to the flush's known-through record, and writes what a writer finished there
    // writes.
    let flushed = records(&file)
        .iter()
        .find(|r| r.0 == Kind::KnownThrough as u8)
        .map(|r| r.1 + r.2)
        .unwrap();
    let crashed = [&file[..crashed_at], &file[crashed_at..][..9]].concat();
    let r = repair(&crashed, 3).unwrap();
    assert_eq!(r.keep, flushed as u64);
    let fixed = [&crashed[..flushed], &r.tail[..]].concat();
    let (mut w, mut finished) = quiet_writer();
    quiet(&mut w, &mut finished, 0..QUIET);
    w.flush(TURN).unwrap();
    finished.extend(w.take_output());
    let f = w.finish(TURN, &[TURN], Finish::default()).unwrap();
    finished.extend(&f.tail);
    assert!(fixed == finished, "the repaired file differs");
    assert_eq!(r.header, f.header);
    let (events, ending) = read_in_order(&fixed).unwrap();
    assert_eq!(ending, Ending::Complete);
    let pages = most_pages_after_a_block(&events, 0, GAPS);
    assert!(pages >= 3, "{pages} pages after a block");

    // The whole recording.
    let (events, ending) = read_in_order(&file).unwrap();
    assert_eq!(ending, Ending::Complete);
    let pages = most_pages_after_a_block(&events, 0, GAPS);
    assert!(pages >= 3, "{pages} pages after a block");
    let codes = (0..2 * QUIET)
        .flat_map(|k| [(k % 256) as u64, ((k + 128) % 256) as u64])
        .collect();
    let gaps = (0..2 * QUIET).map(quiet_gap).collect();
    verify(
        &file[..],
        model(
            length,
            vec![
                ("Q", model_digital(length, Vec::new(), gaps)),
                ("V", model_analog(50, codes, Vec::new())),
            ],
        ),
    )
    .unwrap();
    repairs_to_itself(&file);
}

/// D's gaps in two batches, `first` and then `second`, each closed by a flush, with the pages
/// the first batch fills taken out: the second batch's gaps then come behind the first's page
/// due. The reader's error, and where it stopped: the record of the block that lists the second
/// batch, or the page after it.
fn behind_a_missing_page(first: i64, second: i64) -> (String, &'static str) {
    let gap = |k: i64| Gap {
        from: 3 * k,
        to: 3 * k + 1,
        level: false,
    };
    let mut w = Writer::new(declaration(vec![digital("D")]), options()).unwrap();
    for k in 0..first {
        w.gap(0, gap(k)).unwrap();
    }
    w.flush(3 * first).unwrap();
    for k in first..first + second {
        w.gap(0, gap(k)).unwrap();
    }
    let length = 3 * (first + second);
    w.flush(length).unwrap();
    let mut file = w.take_output();
    file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);

    let rs = records(&file);
    let block = |n: usize| {
        rs.iter()
            .enumerate()
            .filter(|(_, r)| r.0 == Kind::Block as u8)
            .nth(n)
            .unwrap()
            .0
    };
    let after = block(0) + 1;
    let pages = rs[after..]
        .iter()
        .take_while(|r| page_of(r, 0, GAPS))
        .count();
    assert_eq!(
        pages,
        first as usize / 4096,
        "the pages the first batch fills"
    );
    let (from, to) = (rs[after].1, rs[after + pages].1);
    let spliced = [&file[..from], &file[to..]].concat();
    let second_block = rs[block(1)].1 - (to - from);
    let (e, at) = read_in_order(&spliced).unwrap_err();
    let place = if at == second_block as u64 {
        "the block"
    } else if records(&spliced)
        .iter()
        .any(|r| r.1 as u64 == at && page_of(r, 0, GAPS))
    {
        "a page"
    } else {
        "elsewhere"
    };
    (e.to_string(), place)
}

/// The first batch's first page takes 4,096 of its gaps. Behind it, 246,723 gaps of the two
/// batches can wait, as many as a writer holds waiting; the next is refused at the block that
/// brings it. One fewer, and the reader goes on to the page after that block, which is not the
/// one due.
#[test]
fn more_gaps_behind_a_page_due_than_a_writer_holds_waiting_are_refused() {
    let first = 125_410;
    let (error, place) = behind_a_missing_page(first, 4096 + 246_723 - first);
    assert!(
        error
            .contains("a page of channel 0's gaps differs from the one the records before it give"),
        "{error}"
    );
    assert_eq!(place, "a page");
    let (error, place) = behind_a_missing_page(first, 4096 + 246_723 - first + 1);
    assert!(
        error.contains("channel 0's gaps: an entry comes where a page is due"),
        "{error}"
    );
    assert_eq!(place, "the block");
}

/// A block table's page comes right after the block that fills it: a block of the same channel
/// before it is refused at once.
#[test]
fn a_block_after_a_blocks_page_due_is_refused() {
    let mut w = Writer::new(
        declaration(vec![digital("D")]),
        options().with_block_bytes(1).with_promise_with_items(true),
    )
    .unwrap();
    for k in 0..4100 {
        w.edge(0, 1_000 * k).unwrap();
    }
    let mut file = w.take_output();
    file.extend(
        w.finish(5_000_000, &[5_000_000], Finish::default())
            .unwrap()
            .tail,
    );
    let rs = records(&file);
    let page = rs
        .iter()
        .position(|r| page_of(r, 0, 0))
        .expect("D's first page of blocks");
    assert_eq!(rs[page - 1].0, Kind::Block as u8, "right after its block");
    let (from, len) = (rs[page].1, rs[page].2);
    let spliced = [&file[..from], &file[from + len..]].concat();
    let next_block = rs[page + 1..]
        .iter()
        .find(|r| r.0 == Kind::Block as u8)
        .unwrap()
        .1
        - len;
    let (e, at) = read_in_order(&spliced).unwrap_err();
    assert!(
        e.to_string()
            .contains("channel 0's blocks: an entry comes where a page is due"),
        "{e}"
    );
    assert_eq!(at, next_block as u64);
}

/// The finish's last page of D's blocks closes the table: a block of D after it, from the length
/// on with no edge, is refused there rather than taken into a table already finished.
#[test]
fn a_block_after_its_tables_last_page_is_refused() {
    let mut w = Writer::new(
        declaration(vec![digital("D")]),
        options().with_block_bytes(1).with_promise_with_items(true),
    )
    .unwrap();
    for k in 0..10 {
        w.edge(0, 1_000 * k).unwrap();
    }
    let mut file = w.take_output();
    let length = 20_000;
    file.extend(w.finish(length, &[length], Finish::default()).unwrap().tail);
    let rs = records(&file);
    let page = rs
        .iter()
        .position(|r| page_of(r, 0, BLOCKS))
        .expect("D's last page of blocks");
    assert!(
        rs[page + 1..].iter().all(|r| r.0 != Kind::Block as u8),
        "the finish's page, after every block"
    );
    let head = BlockHead {
        channel: 0,
        start: length,
        end: length + 1_000,
        word: 0,
        decoded_length: 0,
    };
    let mut block = Vec::new();
    let frame = compress(&[], 3).unwrap();
    record::write(&mut block, Kind::Block, &[&head.to_bytes(), &frame]);
    let at = rs[page].1 + rs[page].2;
    let spliced = [&file[..at], &block[..], &file[at..]].concat();
    let (e, refused_at) = read_in_order(&spliced).unwrap_err();
    assert!(
        e.to_string()
            .contains("channel 0's blocks: an entry comes where a page is due"),
        "{e}"
    );
    assert_eq!(refused_at, at as u64);
}

/// `file` cut right before its first page of channel 0's `table`, and repaired: the bytes kept
/// end with the record that made that page due, and the repaired file reads in order.
fn repaired_before_its_first_page(
    file: &[u8],
    table: u8,
) -> escapement_tickwave_format::repair::Repaired {
    let rs = records(file);
    let page = rs
        .iter()
        .position(|r| page_of(r, 0, table))
        .expect("a page of the table");
    let cut = &file[..rs[page].1];
    let r = repair(cut, 3).unwrap();
    assert_eq!(r.keep, rs[page].1 as u64);
    let fixed = [cut, &r.tail[..]].concat();
    let (_, ending) = read_in_order(&fixed).unwrap_or_else(|(e, at)| panic!("{e} at byte {at}"));
    assert_eq!(ending, Ending::Complete);
    r
}

/// D, a block an edge, each closed by D's own promise; E's one block, closed by its promise
/// first, ends at 9.5 ms, past every block of D's. Cut before D's first page of blocks, which its
/// 4,096th block made due: repair writes that page before the block that closes D to the length,
/// as a reader in order wants it.
#[test]
fn a_cut_before_a_page_of_blocks_due_is_repaired_with_the_page_first() {
    let mut w = Writer::new(
        declaration(vec![digital("D"), digital("E")]),
        options().with_block_bytes(1),
    )
    .unwrap();
    w.edge(1, 9_000_000).unwrap();
    w.promise_channel(1, 9_500_000).unwrap();
    for k in 0..4100 {
        w.edge(0, 1_000 * k).unwrap();
        w.promise_channel(0, 1_000 * k + 1).unwrap();
    }
    let mut file = w.take_output();
    file.extend(
        w.finish(10_000_000, &[10_000_000, 10_000_000], Finish::default())
            .unwrap()
            .tail,
    );
    let r = repaired_before_its_first_page(&file, BLOCKS);
    assert_eq!(r.header.length, 9_500_000);
    assert_eq!(
        r.header.channels[0].blocks, 4097,
        "D's blocks kept, and its closing one"
    );
}

/// D's edges 2^24 ticks apart, so each settles an overview block of its finest level, and E's
/// block far past them: cut before the first page of D's finest level, which its 4,096th overview
/// block made due. Repair writes that page before the level's next overview block.
#[test]
fn a_cut_before_a_page_of_overview_blocks_due_is_repaired_with_the_page_first() {
    let far = 4100 * (1 << 24);
    let mut w = Writer::new(declaration(vec![digital("D"), digital("E")]), options()).unwrap();
    w.edge(1, 10).unwrap();
    w.promise_channel(1, far + 1_000_000).unwrap();
    w.edge(0, 10).unwrap();
    for k in 1..4100 {
        w.edge(0, k << 24).unwrap();
        w.promise_channel(0, (k << 24) + 1).unwrap();
    }
    let mut file = w.take_output();
    let length = far + 2_000_000;
    file.extend(
        w.finish(length, &[length, length], Finish::default())
            .unwrap()
            .tail,
    );
    repaired_before_its_first_page(&file, LEVEL);
}

/// E's first block, twice `block_bytes` edges closed by its promise past the rest, comes first;
/// then `n` periods of `step` ticks of channel 0, `items` and then its promise each, in blocks of
/// `block_bytes`; then the finish.
fn ahead_of_e(
    first: DeclaredChannel,
    block_bytes: usize,
    items: impl Fn(&mut Writer, i64),
    n: i64,
    step: i64,
) -> Vec<u8> {
    let far = n * step * 2;
    let digital_first = matches!(first.data, DeclaredKind::Digital { .. });
    let mut w = Writer::new(
        declaration(vec![first, digital("E")]),
        options().with_block_bytes(block_bytes),
    )
    .unwrap();
    let edges = 2 * block_bytes as i64;
    for e in 0..edges {
        w.edge(1, far + e * 1_000 + (e * 7_919) % 997).unwrap();
    }
    w.promise_channel(1, far + edges * 1_000).unwrap();
    let mut file = w.take_output();
    for k in 0..n {
        items(&mut w, k * step);
        w.promise_channel(0, (k + 1) * step).unwrap();
        file.extend(w.take_output());
    }
    let length = far + edges * 1_000 + 1_000_000;
    let ends: Vec<i64> = match digital_first {
        true => vec![length, length],
        false => vec![length],
    };
    file.extend(w.finish(length, &ends, Finish::default()).unwrap().tail);
    file
}

/// D's gaps, one a period, and V's breaks, one a sample, fill a list's first page when their
/// first block closes; E's block runs past it. Cut before that page: repair closes the channel
/// with a block to E's end and writes the page, and the file reads in order.
#[test]
fn a_cut_before_a_lists_page_due_is_repaired() {
    let gaps = ahead_of_e(
        digital("D"),
        128 << 10,
        |w, at| {
            w.edge(0, at + 100).unwrap();
            let gap = Gap {
                from: at + 300,
                to: at + 400,
                level: true,
            };
            w.gap(0, gap).unwrap();
            w.edge(0, at + 600).unwrap();
        },
        8_000,
        1_000,
    );
    let breaks = ahead_of_e(
        analog("V", 1),
        8 << 10,
        |w, at| {
            w.run(0, at, 0).unwrap();
            w.sample(0, (at / 10 % 256) as u64).unwrap();
        },
        10_000,
        10,
    );
    // Each with the ticks channel 0's items span: E's block, kept, runs past them.
    for (file, table, span) in [(gaps, GAPS, 8_000_000), (breaks, BREAKS, 100_000)] {
        let r = repaired_before_its_first_page(&file, table);
        assert_eq!(
            r.header.channels[0].blocks, 2,
            "the block kept, and the closing one"
        );
        assert!(r.header.length > span, "{}", r.header.length);
    }
}
