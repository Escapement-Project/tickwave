//! `Writer::copy_block`: a block taken whole from another recording's file. A recording written
//! again from its own blocks' frames is the same recording, a channel takes items and copied
//! blocks in turn, and each frame or span the writer can't take is refused in words that say why.

use std::io;
use std::sync::Arc;

use escapement_tickwave_format::compress::compress;
use escapement_tickwave_format::decode::{BlockChannel, BlockRef, Index, LevelRef, inflate};
use escapement_tickwave_format::encode::{
    CopiedBlock, CopiedBlocks, EncodeError, Options, encode, encode_to,
};
use escapement_tickwave_format::header::{
    AnalogCoding, ChannelKind, Declaration, DeclaredChannel, DeclaredKind, Derived, Header,
    IntCoding, PREAMBLE_LEN, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Digital, Gap, Ratio, Recording, Samples, Shaping, Source,
};
use escapement_tickwave_format::record::{self, Kind, Next};
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_format::writer::{Finish, WriteError, WriteOptions, Writer};

const BLOCK: usize = 512;

fn digital(name: &str, initial: bool, edges: Vec<i64>, gaps: Vec<Gap>, end: i64) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Digital(Digital {
            initial,
            end,
            count: edges.len() as u64,
            edges: Box::new(edges.into_iter()),
            gaps,
        }),
        shaping: Shaping::default(),
    }
}

fn analog(name: &str, first: i64, period: Ratio, samples: Samples, count: u64) -> Analog {
    let _ = name;
    Analog {
        unit: "V".into(),
        first,
        period,
        count,
        breaks: Vec::new(),
        significant: None,
        samples,
        lost_before: 0,
        lost_after: 0,
        phase: None,
    }
}

fn channel(name: &str, a: Analog) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelData::Analog(a),
        shaping: Shaping::default(),
    }
}

const LENGTH: i64 = 300_000;

/// Edges at irregular ticks: a pattern that repeats every 7, its intervals 3 to 60 ticks.
fn edges(from: i64, n: usize) -> Vec<i64> {
    let mut t = from;
    (0..n)
        .map(|i| {
            t += 3 + (i as i64 * 37 % 58);
            t
        })
        .collect()
}

/// Every kind a channel's blocks can hold, each over several blocks of `BLOCK` bytes: two
/// digital channels, an f32 channel with a phase and samples lost at both ends, two 12-bit
/// `int` channels and their product, and a `codes` channel.
fn kinds() -> Recording {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let int = IntCoding::new(12, false);
    let a = Analog {
        phase: Some(Ratio::new(1, 3).unwrap()),
        lost_before: 2,
        lost_after: 3,
        ..analog(
            "A",
            10,
            Ratio::new(4, 3).unwrap(),
            Samples::F32(Box::new((0..4_000).map(|i| (i as f32).sin()))),
            4_000,
        )
    };
    let v = analog(
        "V",
        0,
        Ratio::integer(100).unwrap(),
        Samples::U64(int, Box::new((0..2_900).map(|i| i % 4096))),
        2_900,
    );
    let i = analog(
        "I",
        0,
        Ratio::integer(100).unwrap(),
        Samples::U64(int, Box::new((0..2_900).map(|i| (i * 7) % 4096))),
        2_900,
    );
    let c = analog(
        "C",
        5,
        Ratio::integer(50).unwrap(),
        Samples::F32(Box::new((0..5_000).map(|i| (i % 1024) as f32 * 0.5))),
        5_000,
    );
    Recording {
        timebase,
        length: LENGTH,
        channels: vec![
            digital("D0", false, edges(0, 3_000), Vec::new(), LENGTH),
            digital("D1", true, edges(500, 1_500), Vec::new(), 200_000),
            channel("A", a),
            channel("V", v),
            channel("I", i),
            channel("C", c),
        ],
        derived: vec![Derived::multiply("P", "W", "V", "I")],
        sources: vec![Source::new(SourceFormat::Other("kinds".into()), timebase)],
    }
}

fn options() -> Options {
    let mut o = Options::default();
    o.level = 3;
    o.block_bytes = BLOCK;
    o.analog = vec![
        None,
        None,
        None,
        None,
        None,
        Some(AnalogCoding::Codes {
            bits: 10,
            scale: 0.5,
            offset: 0.0,
        }),
    ];
    o
}

/// Channel `c`'s blocks in `file`, each with its frame.
fn blocks(index: &Index, file: &[u8], c: usize) -> Vec<(BlockRef, Vec<u8>)> {
    index.blocks[c]
        .iter()
        .map(|b| {
            let at = b.row.offset as usize;
            (*b, file[at..at + b.row.length as usize].to_vec())
        })
        .collect()
}

/// A writer of `h`'s declaration, at another zstd level and block size than `options`: neither
/// applies to a copied block.
fn writer(h: &Header) -> Writer {
    Writer::new(
        h.declaration(),
        WriteOptions::default()
            .with_level(1)
            .with_block_bytes(64 << 10)
            .with_promise_with_items(true),
    )
    .unwrap()
}

/// What `h` states each channel starts with before its first block: an analog channel's first
/// run, from its first tick and its losses before.
fn first_runs(w: &mut Writer, h: &Header) {
    for (c, ch) in h.channels.iter().enumerate() {
        if let ChannelKind::Analog {
            first, lost_before, ..
        } = ch.data
        {
            w.run(c, first, lost_before).unwrap();
        }
    }
}

/// `w` finished as `h` says: the length, each digital channel's end and each analog
/// channel's losses after its last sample.
fn finish(mut w: Writer, h: &Header, mut out: Vec<u8>) -> Vec<u8> {
    let ends: Vec<i64> = (h.channels.iter())
        .filter_map(|c| match c.data {
            ChannelKind::Digital { end, .. } => Some(end),
            _ => None,
        })
        .collect();
    let lost_after = (h.channels.iter().enumerate())
        .filter_map(|(c, ch)| match ch.data {
            ChannelKind::Analog { lost_after, .. } => Some((c, lost_after)),
            _ => None,
        })
        .collect();
    out.extend(w.take_output());
    let finished = w
        .finish(
            h.length,
            &ends,
            Finish::default().with_lost_after(lost_after),
        )
        .unwrap();
    out.extend(finished.tail);
    out
}

/// `file` written again from its blocks' frames, every channel's in order of their starts, each
/// a block's span as its index gives it. Before each block go the gaps it lists and the run its
/// first sample starts.
fn rebuilt(file: &[u8]) -> Vec<u8> {
    let index = Index::of_file(file).unwrap();
    let h = &index.footer.header;
    let mut w = writer(h);
    first_runs(&mut w, h);
    let mut all: Vec<(usize, BlockRef, Vec<u8>)> = (0..h.channels.len())
        .flat_map(|c| {
            blocks(&index, file, c)
                .into_iter()
                .map(move |(b, f)| (c, b, f))
        })
        .collect();
    all.sort_by_key(|(c, b, _)| (b.start, *c));
    let mut gaps: Vec<_> = (h.channels.iter())
        .map(|ch| match &ch.data {
            ChannelKind::Digital { gaps, .. } => gaps.clone().into_iter().peekable(),
            _ => Vec::new().into_iter().peekable(),
        })
        .collect();
    let mut out = Vec::new();
    for (c, b, frame) in all {
        let map = index.footer.mapping(c).unwrap();
        while let Some(g) = gaps[c].next_if(|g| map.axis(g.to).unwrap() < b.end) {
            w.gap(c, g).unwrap();
        }
        if let ChannelKind::Analog { breaks, .. } = &h.channels[c].data
            && let Some(r) = breaks.iter().find(|r| r.index == b.first_index)
        {
            w.run_at(c, r.tick, r.phase, r.lost).unwrap();
        }
        w.copy_block(c, b.start..b.end, &frame, b.row.decoded_length)
            .unwrap_or_else(|e| panic!("channel {c}'s block at {}: {e}", b.start));
        out.extend(w.take_output());
    }
    finish(w, h, out)
}

/// Each record of `file`: its kind and its payload.
fn records(file: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut at = PREAMBLE_LEN;
    let mut out = Vec::new();
    while let Next::Record { kind, payload, len } = record::next(&file[at..], usize::MAX) {
        out.push((kind, payload.to_vec()));
        at += len;
    }
    out
}

/// Where `a` and `b` first differ, by record: each one's number, kind and payload length.
fn first_difference(a: &[u8], b: &[u8]) -> Option<String> {
    let (ra, rb) = (records(a), records(b));
    (0..ra.len().max(rb.len())).find_map(|i| {
        let (x, y) = (ra.get(i), rb.get(i));
        (x != y).then(|| {
            let say = |r: Option<&(u8, Vec<u8>)>| {
                r.map_or("none".into(), |(k, p)| {
                    format!("kind {k} of {} bytes", p.len())
                })
            };
            format!("record {i}: {} against {}", say(x), say(y))
        })
    })
}

/// `again`, `file` written again from its blocks, holds the same recording: its content id,
/// every channel's header, every block's row and frame, the overview's levels and strips, and
/// every record but those that place others: the index pages and the footer, and the
/// known-through records a flush writes. Where their bytes first differ.
fn same_recording(file: &[u8], again: &[u8]) -> Option<String> {
    let (a, b) = (
        Index::of_file(file).unwrap(),
        Index::of_file(again).unwrap(),
    );
    let (ha, hb) = (&a.footer.header, &b.footer.header);
    assert_eq!(hb.content_id, ha.content_id);
    assert_eq!(
        hb.channels, ha.channels,
        "every channel's header, its counts and lists"
    );
    assert_eq!(hb.derived, ha.derived);
    for (c, ch) in ha.channels.iter().enumerate() {
        let (x, y) = (blocks(&a, file, c), blocks(&b, again, c));
        let name = &ch.name;
        assert!(x.len() > 2, "{name}: {} blocks", x.len());
        assert_eq!(x.len(), y.len(), "{name}'s blocks");
        let row = |b: &BlockRef| {
            (
                b.start,
                b.end,
                b.first_index,
                b.row.word,
                b.row.decoded_length,
            )
        };
        for ((p, fp), (q, fq)) in x.iter().zip(&y) {
            assert_eq!(row(p), row(q), "{name}'s block at {}", p.start);
            assert_eq!(fp, fq, "{name}'s frame at {}", p.start);
        }
    }
    assert_eq!(b.levels.len(), a.levels.len());
    for (o, (x, y)) in a.levels.iter().zip(&b.levels).enumerate() {
        assert_eq!(x.len(), y.len(), "overview channel {o}'s levels");
        for (li, (lx, ly)) in x.iter().zip(y).enumerate() {
            let frames = |rows: &[LevelRef], f: &[u8]| {
                (rows.iter())
                    .map(|r| {
                        let at = r.row.offset as usize;
                        (r.k, f[at..at + r.row.length as usize].to_vec())
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(frames(lx, file), frames(ly, again), "level {li} of {o}");
        }
        assert_eq!(
            a.footer.strip_bytes(o, inflate).unwrap(),
            b.footer.strip_bytes(o, inflate).unwrap(),
            "overview channel {o}'s strip"
        );
    }
    let placing = [Kind::IndexPage, Kind::Footer, Kind::KnownThrough].map(|k| k as u8);
    let placed = |f: &[u8]| {
        let mut r: Vec<_> = (records(f).into_iter())
            .filter(|(k, _)| !placing.contains(k))
            .collect();
        r.sort();
        r
    };
    assert_eq!(
        placed(file),
        placed(again),
        "the records but those that place others"
    );
    first_difference(file, again)
}

#[test]
fn a_recording_written_again_from_its_own_blocks_is_the_same_recording() {
    let file = encode(kinds(), &options()).unwrap();
    let again = rebuilt(&file);
    // The same records in another order: records follow in the order the blocks closed, and
    // items close a block later than a copy does. The encoder's first record after the
    // declaration is A's run, which its first sample writes; the copy's is D0's first block.
    assert_eq!(
        same_recording(&file, &again).as_deref(),
        Some("record 1: kind 4 of 32 bytes against kind 2 of 110 bytes"),
    );
}

/// D's gaps each start after the last edge of a block and end in the next, before that block's
/// first edge; A's second and third runs, each after 2 samples lost, start blocks. Flushes cut
/// the blocks there.
fn cut_at_gaps_and_runs() -> Vec<u8> {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let source = SourceHeader::new(SourceFormat::Other("cut".into()), timebase);
    let declaration = Declaration::new(
        timebase,
        vec![
            DeclaredChannel::new("D".into(), DeclaredKind::digital(false))
                .with_source_name("d".into()),
            DeclaredChannel::new(
                "A".into(),
                DeclaredKind::analog("V".into(), Ratio::integer(2).unwrap(), AnalogCoding::F32),
            )
            .with_source_name("a".into()),
        ],
        vec![source],
    );
    let mut w = Writer::new(declaration, WriteOptions::default().with_level(3)).unwrap();
    w.run(1, 0, 0).unwrap();
    let mut file = Vec::new();
    for b in 0..3i64 {
        let from = 1_010 * b;
        if b > 0 {
            w.gap(
                0,
                Gap {
                    from: from - 4,
                    to: from + 3,
                    level: false,
                },
            )
            .unwrap();
            w.run_at(1, from + 10, 0, 2).unwrap();
        }
        for i in 0..100 {
            w.edge(0, from + 5 + 10 * i).unwrap();
        }
        for i in 0..400 {
            w.sample(1, i as f32).unwrap();
        }
        w.flush(from + 1_010).unwrap();
        file.extend(w.take_output());
    }
    let finished = w.finish(4_000, &[4_000], Finish::default()).unwrap();
    file.extend(finished.tail);
    file
}

/// `cut_at_gaps_and_runs`'s recording.
fn cut_model() -> Recording {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let edges = (0..3i64)
        .flat_map(|b| (0..100).map(move |i| 1_010 * b + 5 + 10 * i))
        .collect();
    let gap = |b: i64| Gap {
        from: 1_010 * b - 4,
        to: 1_010 * b + 3,
        level: false,
    };
    let run = |b: i64| Break {
        index: 400 * b as u64,
        tick: 1_010 * b + 10,
        lost: 2,
        phase: 0,
    };
    let mut d = digital("D", false, edges, vec![gap(1), gap(2)], 4_000);
    d.source_name = "d".into();
    let mut a = channel(
        "A",
        Analog {
            breaks: vec![run(1), run(2)],
            ..analog(
                "A",
                0,
                Ratio::integer(2).unwrap(),
                Samples::F32(Box::new((0..1_200).map(|i| (i % 400) as f32))),
                1_200,
            )
        },
    );
    a.source_name = "a".into();
    Recording {
        timebase,
        length: 4_000,
        channels: vec![d, a],
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("cut".into()), timebase)],
    }
}

#[test]
fn gaps_and_runs_at_a_blocks_start_go_in_before_it() {
    let file = cut_at_gaps_and_runs();
    let h = Index::of_file(&file).unwrap().footer.header;
    assert_eq!(h.channels[0].data.list_len(), 2);
    assert_eq!(h.channels[1].data.list_len(), 2);
    let again = rebuilt(&file);
    assert_eq!(
        same_recording(&file, &again).as_deref(),
        Some("record 1: kind 4 of 32 bytes against kind 2 of 50 bytes"),
    );
}

/// A recording of one channel of `edges`, `block` bytes a block.
fn one_digital(edges: Vec<i64>, gaps: Vec<Gap>) -> Recording {
    let timebase = Ratio::integer(1_000_000).unwrap();
    Recording {
        timebase,
        length: LENGTH,
        channels: vec![digital("D", false, edges, gaps, LENGTH)],
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("one".into()), timebase)],
    }
}

fn file_of(r: Recording) -> Vec<u8> {
    let mut o = Options::default();
    o.level = 3;
    o.block_bytes = BLOCK;
    encode(r, &o).unwrap()
}

#[test]
fn a_channel_takes_items_and_copied_blocks_in_turn_beside_one_written_from_items() {
    let all = edges(0, 3_000);
    let source = file_of(one_digital(all.clone(), Vec::new()));
    let index = Index::of_file(&source).unwrap();
    let h = &index.footer.header;
    let b = blocks(&index, &source, 0);
    assert!(b.len() >= 5, "{} blocks", b.len());
    // D gets block 0 as items, blocks 1 and 2 copied, then the rest as items again; E, beside
    // it, every edge as an item. At another level than the source's, so only a copied frame
    // is the source's, and a larger block size, so the block D's items fill isn't full where
    // the first copied block starts: the copy closes it.
    let mut decl = h.declaration();
    let mut e = decl.channels[0].clone();
    e.name = "E".into();
    decl.channels.push(e);
    let mut w = Writer::new(
        decl,
        WriteOptions::default()
            .with_level(1)
            .with_block_bytes(64 << 10)
            .with_promise_with_items(true),
    )
    .unwrap();
    let (copied_from, copied_to) = (b[1].0.start, b[2].0.end);
    let mut out = Vec::new();
    let mut e_next = all.iter().copied().peekable();
    let mut d_items = all
        .iter()
        .copied()
        .filter(|&t| t < copied_from || t >= copied_to);
    let mut copies = b[1..3].iter();
    loop {
        // Every channel's next item in axis order, as an encoder hands them in.
        let d_next = d_items.clone().next();
        let copy = copies.clone().next();
        let d_at = match (d_next, copy) {
            (Some(t), Some((c, _))) => Some(t.min(c.start)),
            (t, c) => t.or(c.map(|(c, _)| c.start)),
        };
        match (d_at, e_next.peek().copied()) {
            (Some(d), e) if e.is_none_or(|e| d <= e) => {
                if let Some((c, frame)) = copy.filter(|(c, _)| c.start == d) {
                    w.copy_block(0, c.start..c.end, frame, c.row.decoded_length)
                        .unwrap();
                    copies.next();
                } else {
                    w.edge(0, d_items.next().unwrap()).unwrap();
                }
            }
            (_, Some(e)) => {
                w.edge(1, e).unwrap();
                e_next.next();
            }
            (None, None) => break,
            _ => unreachable!(),
        }
        out.extend(w.take_output());
    }
    out.extend(w.take_output());
    let finished = w
        .finish(LENGTH, &[LENGTH, LENGTH], Finish::default())
        .unwrap();
    out.extend(finished.tail);
    let index = Index::of_file(&out).unwrap();
    // The two copied blocks are D's, frame for frame, between blocks written from its items.
    let d = blocks(&index, &out, 0);
    let starts: Vec<i64> = d.iter().map(|(r, _)| r.start).collect();
    let at = (starts.iter().position(|&s| s == copied_from))
        .unwrap_or_else(|| panic!("no block of D starts at {copied_from}: {starts:?}"));
    assert!(at > 0 && at + 2 < d.len(), "{at} of {}", d.len());
    for k in 0..2 {
        assert_eq!(d[at + k].1, b[1 + k].1, "copied block {k}");
        assert_eq!(d[at + k].0.end, b[1 + k].0.end);
    }
    // Both channels hold every edge, read back block by block and checked against the source.
    for c in 0..2 {
        let read: Vec<i64> = (index.channel_blocks(&out, c).unwrap().into_iter())
            .flat_map(|b| match b.data {
                BlockChannel::Digital { edges, .. } => edges,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(read, all, "channel {c}");
    }
    let mut model = one_digital(all.clone(), Vec::new());
    let mut e = digital("E", false, all.clone(), Vec::new(), LENGTH);
    e.source_name = "d".into();
    model.channels.push(e);
    verify(&out[..], model).unwrap();
}

/// A fresh writer for `source`'s recording of one channel, and its blocks.
fn copying(source: &[u8]) -> (Writer, Vec<(BlockRef, Vec<u8>)>) {
    let index = Index::of_file(source).unwrap();
    let h = &index.footer.header;
    let mut w = writer(h);
    first_runs(&mut w, h);
    (w, blocks(&index, source, 0))
}

fn refusal(r: Result<(), WriteError>) -> String {
    r.expect_err("refused").to_string()
}

#[test]
fn a_frame_or_span_the_writer_cant_take_is_refused() {
    let source = file_of(one_digital(edges(0, 3_000), Vec::new()));
    let (mut w, b) = copying(&source);
    let (first, frame) = &b[0];
    let (span, len) = (first.start..first.end, first.row.decoded_length);
    // The frame's own faults.
    assert_eq!(
        refusal(w.copy_block(0, span.clone(), b"not a frame", len)),
        "D: a copied block doesn't decode: the bytes are not one zstd frame"
    );
    let raw = inflate(frame, len as usize).unwrap();
    let unchecked = zstd::bulk::Compressor::new(3)
        .and_then(|mut z| {
            z.include_checksum(false)?;
            z.compress(&raw)
        })
        .unwrap();
    assert_eq!(
        refusal(w.copy_block(0, span.clone(), &unchecked, len)),
        "D: a copied block doesn't decode: a frame carries no checksum"
    );
    let mut trailing = frame.clone();
    trailing.push(0);
    assert_eq!(
        refusal(w.copy_block(0, span.clone(), &trailing, len)),
        "D: a copied block doesn't decode: the bytes hold more than one frame"
    );
    assert_eq!(
        refusal(w.copy_block(0, span.clone(), frame, len + 1)),
        format!(
            "D: a copied block doesn't decode: a frame decoded to {len} bytes, not {}",
            len + 1
        )
    );
    assert!(
        refusal(w.copy_block(0, span.clone(), frame, len - 1))
            .starts_with("D: a copied block doesn't decode: zstd: "),
    );
    let past = compress(&vec![0u8; (4 << 20) + 1], 1).unwrap();
    assert_eq!(
        refusal(w.copy_block(0, span.clone(), &past, (4 << 20) + 1)),
        "D: a copied block doesn't decode: it decodes to 4194305 bytes, more than this reader \
         holds (4194304)"
    );
    // A section that isn't a digital channel's: a step of 0.
    let zero_step = compress(&[0, 5], 3).unwrap();
    assert_eq!(
        refusal(w.copy_block(0, span.clone(), &zero_step, 2)),
        "D: a copied block isn't a digital channel's section: its step is 0"
    );
    // Its span: empty, or not holding every item.
    assert_eq!(
        refusal(w.copy_block(0, 5..5, frame, len)),
        "D: a copied block spans axis ticks 5 to 5, which is empty or runs backwards"
    );
    let last = *edges(0, 3_000)
        .iter()
        .take_while(|&&t| t < first.end)
        .last()
        .unwrap();
    assert_eq!(
        refusal(w.copy_block(0, span.start..last, frame, len)),
        format!(
            "D: a copied block holds an item at axis tick {last}, outside its span, 0 to {last}"
        )
    );
    let first_edge = edges(0, 1)[0];
    assert_eq!(
        refusal(w.copy_block(0, first_edge + 1..span.end, frame, len)),
        format!(
            "D: a copied block holds an item at axis tick {first_edge}, outside its span, {} to {}",
            first_edge + 1,
            span.end
        )
    );
    // Every refusal so far left the writer as it was: the block goes in now.
    w.copy_block(0, span.clone(), frame, len).unwrap();
    // A span before the open block, and one at its last item.
    let (second, frame2) = &b[1];
    assert_eq!(
        refusal(w.copy_block(0, span.clone(), frame, len)),
        format!(
            "D: a copied block starts at axis tick 0, before the channel's open block, at {}",
            span.end
        )
    );
    let next = edges(0, 3_000)[first.row.word as usize & 0x7fff_ffff];
    w.edge(0, next).unwrap();
    assert_eq!(
        refusal(w.copy_block(0, next..second.end, frame2, second.row.decoded_length)),
        format!(
            "D: a copied block starts at axis tick {next}, at or before the open block's last \
             item, at {next}"
        )
    );
}

/// A copied block whose first item comes before the writer's promise is refused, a digital
/// channel's and an analog one's alike, as `edge` and `sample` refuse that item.
#[test]
fn a_copied_block_before_the_promise_is_refused() {
    let source = file_of(kinds());
    let index = Index::of_file(&source).unwrap();
    let h = &index.footer.header;
    let mut kinds = Vec::new();
    for (c, ch) in h.channels.iter().enumerate() {
        let b = blocks(&index, &source, c);
        let (first, frame) = &b[0];
        let mut w = writer(h);
        first_runs(&mut w, h);
        w.promise(first.end).unwrap();
        let got = w.copy_block(c, first.start..first.end, frame, first.row.decoded_length);
        assert!(
            matches!(got, Err(WriteError::BeforePromise { promise, .. }) if promise == first.end),
            "{}: {got:?}",
            ch.name
        );
        kinds.push(matches!(ch.data, ChannelKind::Digital { .. }));
    }
    assert!(kinds.contains(&true) && kinds.contains(&false));
}

#[test]
fn a_copied_blocks_items_meet_the_rules_edge_and_sample_hold_items_to() {
    // An edge inside a gap given before the block: `edge`'s own refusal, nothing taken.
    let all = edges(0, 3_000);
    let source = file_of(one_digital(all.clone(), Vec::new()));
    let (mut w, b) = copying(&source);
    let (first, frame) = &b[0];
    let gap = Gap {
        from: 0,
        to: all[3],
        level: false,
    };
    w.gap(0, gap).unwrap();
    assert_eq!(
        refusal(w.copy_block(0, first.start..first.end, frame, first.row.decoded_length)),
        format!(
            "D: an edge at tick {} lies inside the gap to {}",
            all[0], all[3]
        )
    );
    // A gap a block lists that ends after its first edge can't go in after the block either.
    let (mut w, b) = copying(&source);
    let (first, frame) = &b[0];
    w.copy_block(0, first.start..first.end, frame, first.row.decoded_length)
        .unwrap();
    let last = all[(first.row.word & 0x7fff_ffff) as usize - 1];
    assert_eq!(
        refusal(w.gap(
            0,
            Gap {
                from: last + 1,
                to: first.end - 1,
                level: false
            }
        )),
        format!(
            "D: a gap ending at {} comes after the block that holds it, which ended at {}",
            first.end - 1,
            first.end
        )
    );
    // An analog frame of another coding: 12-bit codes from a 16-bit channel's samples.
    let timebase = Ratio::integer(1_000).unwrap();
    let wide = |bits: u8| Recording {
        timebase,
        length: 10_000,
        channels: vec![channel(
            "W",
            analog(
                "W",
                0,
                Ratio::integer(10).unwrap(),
                Samples::U64(
                    IntCoding::new(bits, false),
                    Box::new((0..900u64).map(move |i| (i * 61) % (1 << bits))),
                ),
                900,
            ),
        )],
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("w".into()), timebase)],
    };
    let sixteen = file_of(wide(16));
    let (_, from16) = copying(&sixteen);
    let (mut w, _) = copying(&file_of(wide(12)));
    let (b16, f16) = &from16[0];
    let refused = refusal(w.copy_block(0, b16.start..b16.end, f16, b16.row.decoded_length));
    assert!(
        refused
            .starts_with("W: a copied block isn't a section of unsigned 12-bit int samples: code ")
            && refused.ends_with(" is wider than 12 bits"),
        "{refused}"
    );
    // f32 samples, 4 bytes, into an f64 channel: an odd count isn't a whole number of 8.
    let floats = |samples: Samples| Recording {
        timebase,
        length: 10_000,
        channels: vec![channel(
            "F",
            analog("F", 0, Ratio::integer(10).unwrap(), samples, 901),
        )],
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("f".into()), timebase)],
    };
    let f32s = file_of(floats(Samples::F32(Box::new((0..901).map(|i| i as f32)))));
    let (_, b32) = copying(&f32s);
    let (mut w, _) = copying(&file_of(floats(Samples::F64(Box::new(
        (0..901).map(f64::from),
    )))));
    let odd = b32.iter().find(|(b, _)| b.row.word % 2 == 1).unwrap();
    assert_eq!(
        refusal(w.copy_block(0, odd.0.start..odd.0.end, &odd.1, odd.0.row.decoded_length)),
        format!(
            "F: a copied block decodes to {} bytes, not a whole number of f64's 8-byte samples",
            odd.0.row.decoded_length
        )
    );
}

/// Channel `c`'s blocks in `file` as the encoder copies them, at their own spans.
fn copied_from(file: &[u8], c: usize) -> (usize, CopiedBlocks) {
    let index = Index::of_file(file).unwrap();
    let b = blocks(&index, file, c);
    let get = move |k: usize| {
        let (r, frame) = b.get(k)?;
        let frame: Arc<[u8]> = frame.clone().into();
        Some(Ok(CopiedBlock::new(
            r.start..r.end,
            frame,
            r.row.decoded_length,
        )))
    };
    (c, Arc::new(get))
}

fn frames(file: &[u8], c: usize) -> Vec<Vec<u8>> {
    let index = Index::of_file(file).unwrap();
    blocks(&index, file, c)
        .into_iter()
        .map(|(_, f)| f)
        .collect()
}

#[test]
fn the_encoder_copies_the_blocks_its_options_name_and_encodes_the_rest() {
    let source = encode(kinds(), &options()).unwrap();
    // D0, A and V copied; D1, I and C encoded from their items, and P over V and I. At another
    // level and block size than the source's, so only a copied channel keeps its frames.
    let copied = [0, 2, 3];
    let mut o = options();
    o.level = 1;
    o.block_bytes = 4096;
    o.copied = copied.iter().map(|&c| copied_from(&source, c)).collect();
    let file = encode(kinds(), &o).unwrap();
    let id = |f: &[u8]| Index::of_file(f).unwrap().footer.header.content_id;
    assert_eq!(id(&file), id(&source));
    for c in 0..6 {
        let same = frames(&file, c) == frames(&source, c);
        assert_eq!(same, copied.contains(&c), "channel {c}'s frames");
    }
    verify(&file[..], kinds()).unwrap();
}

#[test]
fn the_encoder_refuses_a_copy_it_cant_make() {
    let source = encode(kinds(), &options()).unwrap();
    let refused = |copied: Vec<(usize, CopiedBlocks)>, recording: Recording| {
        let mut o = options();
        o.copied = copied;
        encode(recording, &o).map(|_| ()).unwrap_err().to_string()
    };
    assert_eq!(
        refused(vec![(9, Arc::new(|_| None))], kinds()),
        "no channel 9"
    );
    // A copied channel with no block: its items aren't read from the recording instead.
    assert_eq!(
        refused(vec![(0, Arc::new(|_| None))], kinds()),
        "D0: 3000 items promised, 0 delivered"
    );
    let gone: CopiedBlocks =
        Arc::new(|_| Some(Err(EncodeError::Io(io::Error::other("the input is gone")))));
    assert_eq!(
        refused(vec![(0, gone)], kinds()),
        "writing: the input is gone"
    );
    // A block over no time at all, which ends where it starts.
    let (_, blocks) = copied_from(&source, 0);
    let empty: CopiedBlocks = Arc::new(move |k| {
        blocks(k).map(|b| b.map(|b| CopiedBlock::new(5..5, b.frame, b.decoded_length)))
    });
    assert_eq!(
        refused(vec![(0, empty)], kinds()),
        "D0: a copied block spans axis ticks 5 to 5, which is empty or runs backwards"
    );
    // The recording says D0 holds one more edge than its blocks do.
    let mut more = kinds();
    let ChannelData::Digital(d) = &mut more.channels[0].data else {
        unreachable!()
    };
    d.count += 1;
    assert_eq!(
        refused(vec![copied_from(&source, 0)], more),
        "D0: 3001 items promised, 3000 delivered"
    );
    // Fewer than its first block holds: refused at that block, not at the end.
    let first = Index::of_file(&source).unwrap().blocks[0][0]
        .row
        .items(true);
    let mut fewer = kinds();
    let ChannelData::Digital(d) = &mut fewer.channels[0].data else {
        unreachable!()
    };
    d.count = u64::from(first) - 1;
    assert_eq!(
        refused(vec![copied_from(&source, 0)], fewer),
        format!("D0: {} items promised, {first} delivered", first - 1)
    );
    // A run that starts inside a block can't go in before it.
    let timebase = Ratio::integer(1_000).unwrap();
    let broken = || Recording {
        timebase,
        length: 20_000,
        channels: vec![channel(
            "W",
            Analog {
                breaks: vec![Break {
                    index: 300,
                    tick: 5_000,
                    lost: 0,
                    phase: 0,
                }],
                ..analog(
                    "W",
                    0,
                    Ratio::integer(10).unwrap(),
                    Samples::F32(Box::new((0..1_000).map(|i| i as f32))),
                    1_000,
                )
            },
        )],
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Other("w".into()), timebase)],
    };
    let file = file_of(broken());
    assert_eq!(
        refused(vec![copied_from(&file, 0)], broken()),
        "W: a copied block holds samples of two runs, the second from sample 300"
    );
}

#[test]
fn the_encoder_gives_a_copied_blocks_gaps_and_runs_before_it() {
    let source = cut_at_gaps_and_runs();
    let mut o = options();
    o.analog = Vec::new();
    o.level = 1;
    o.copied = vec![copied_from(&source, 0), copied_from(&source, 1)];
    let file = encode(cut_model(), &o).unwrap();
    let id = |f: &[u8]| Index::of_file(f).unwrap().footer.header.content_id;
    assert_eq!(id(&file), id(&source));
    for c in 0..2 {
        assert_eq!(frames(&file, c), frames(&source, c), "channel {c}'s frames");
    }
    verify(&file[..], cut_model()).unwrap();
}

/// What is copied leaves as it goes in, a block or so at a time, so no more waits in memory.
#[test]
fn copied_blocks_dont_pile_up() {
    #[derive(Default)]
    struct Writes(usize);
    impl io::Write for Writes {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += 1;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let recording = || one_digital(edges(0, 9_000), Vec::new());
    let source = encode(recording(), &options()).unwrap();
    let blocks = frames(&source, 0).len();
    let mut o = options();
    o.copied = vec![copied_from(&source, 0)];
    let mut out = Writes::default();
    encode_to(recording(), &o, &mut out).unwrap();
    assert!(
        blocks > 10 && out.0 >= blocks,
        "{blocks} blocks, {} writes",
        out.0
    );
}

/// A gap to the recording's end is no block's: it is told of after the last one copied.
#[test]
fn a_copied_channels_gap_to_the_end_is_written_too() {
    let edges = edges(0, 3_000);
    let gap = Gap {
        from: edges[edges.len() - 1] + 1,
        to: LENGTH,
        level: true,
    };
    let recording = || one_digital(edges.clone(), vec![gap]);
    let source = encode(recording(), &options()).unwrap();
    let mut o = options();
    o.copied = vec![copied_from(&source, 0)];
    let file = encode(recording(), &o).unwrap();
    let gaps = |file: &[u8]| (records(file).iter().filter(|r| r.0 == Kind::Gap as u8)).count();
    assert_eq!((gaps(&source), gaps(&file)), (1, 1));
}
