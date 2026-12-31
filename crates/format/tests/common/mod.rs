//! Edits to a finished file's footer that keep it whole, so a reader sees what an edit says rather
//! than a record that does not check.

#![allow(dead_code)]

use escapement_tickwave_format::header::{
    AnalogCoding, BlockRow, ChannelHeader, ChannelKind, Header, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;

/// `file` with its footer's payload edited in place, and the footer record's check made again.
pub fn refooted(file: &[u8], edit: impl FnOnce(&mut [u8])) -> Vec<u8> {
    let mut out = file.to_vec();
    let t = out.len() - 24;
    let at = u64::from_le_bytes(out[t..t + 8].try_into().unwrap()) as usize;
    let len = u32::from_le_bytes(out[t + 8..t + 12].try_into().unwrap()) as usize;
    let payload = at + 5..at + len - 8;
    edit(&mut out[payload.clone()]);
    let mut h = blake3::Hasher::new();
    h.update(&[out[at]]);
    h.update(&(payload.len() as u32).to_le_bytes());
    h.update(&out[payload]);
    out[at + len - 8..at + len].copy_from_slice(&h.finalize().as_bytes()[..8]);
    out
}

/// `file` with `from` replaced by `to` in its footer's header, which must be the same length so
/// that every offset stays right.
pub fn patched(file: &[u8], from: &str, to: &str) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    refooted(file, |footer| {
        let at = footer
            .windows(from.len())
            .position(|w| w == from.as_bytes())
            .unwrap_or_else(|| panic!("{from} is not in the header"));
        footer[at..at + to.len()].copy_from_slice(to.as_bytes());
    })
}

/// `file` with channel `c`'s first index page of its blocks edited: its rows through `edit`, and
/// the page record's check made again, so a reader sees what the edit says.
pub fn rows_edited(file: &[u8], c: usize, edit: impl FnOnce(&mut [BlockRow])) -> Vec<u8> {
    let footer = escapement_tickwave_format::decode::Footer::parse_file(file).unwrap();
    let entry = footer.channels[c].blocks.as_ref().unwrap().levels[0][0];
    let at = entry.offset as usize;
    let len = entry.length as usize;
    let payload = &file[at + 5..at + len - 8];
    let head = escapement_tickwave_format::index::PAGE_HEAD;
    let (rows, _) = payload[head..].as_chunks::<{ BlockRow::SIZE }>();
    let mut rows: Vec<BlockRow> = rows.iter().map(|r| BlockRow::parse(r)).collect();
    edit(&mut rows);
    let mut edited = payload[..head].to_vec();
    for r in &rows {
        r.write(&mut edited);
    }
    let mut record = Vec::new();
    escapement_tickwave_format::record::write(
        &mut record,
        escapement_tickwave_format::record::Kind::IndexPage,
        &[&edited],
    );
    let mut out = file.to_vec();
    out[at..at + len].copy_from_slice(&record);
    out
}

/// `file` with its footer's header replaced by `header`, the top index and the strips kept.
pub fn with_header(file: &[u8], header: &escapement_tickwave_format::header::Header) -> Vec<u8> {
    with_header_text(file, |_| serde_json::to_string(header).unwrap())
}

/// `file` with its footer's header's JSON text edited, to any length, the top index and the
/// strips kept.
pub fn with_header_text(file: &[u8], edit: impl FnOnce(&str) -> String) -> Vec<u8> {
    let t = file.len() - 24;
    let at = u64::from_le_bytes(file[t..t + 8].try_into().unwrap()) as usize;
    let len = u32::from_le_bytes(file[t + 8..t + 12].try_into().unwrap()) as usize;
    let payload = &file[at + 5..at + len - 8];
    let header_len = u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
    let json = edit(std::str::from_utf8(&payload[8..8 + header_len]).unwrap()).into_bytes();
    let mut new = Vec::new();
    new.extend_from_slice(&(json.len() as u32).to_le_bytes());
    new.extend_from_slice(&payload[4..8]);
    new.extend_from_slice(&json);
    new.extend_from_slice(&payload[8 + header_len..]);
    let mut out = file[..at].to_vec();
    escapement_tickwave_format::record::write_footer(
        &mut out,
        0,
        &new,
        escapement_tickwave_format::header::Preamble::stating(&[], &[]),
    );
    out
}

/// Each generator's lines in `file`'s parts, as repair's generator files hold them, by
/// generator.
pub fn each_generated(file: &[u8]) -> std::collections::BTreeMap<String, Vec<String>> {
    let footer = escapement_tickwave_format::decode::Footer::parse_file(file).unwrap();
    let mut out: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    footer
        .each_generated_line(
            escapement_tickwave_format::decode::from_memory(file),
            |source, line| {
                out.entry(source.to_owned())
                    .or_default()
                    .push(line.to_owned());
                Ok::<_, escapement_tickwave_format::decode::DecodeError>(())
            },
        )
        .unwrap();
    out
}

/// Each generator's lines in `file`'s sidecar, joined from its bundle and parts, by generator.
pub fn generated(file: &[u8]) -> std::collections::BTreeMap<String, Vec<String>> {
    let footer = escapement_tickwave_format::decode::Footer::parse_file(file).unwrap();
    let sidecar = footer
        .read_sidecar(escapement_tickwave_format::decode::from_memory(file))
        .unwrap();
    let mut out = std::collections::BTreeMap::new();
    for text in sidecar.iter().flat_map(|s| s.files.values()) {
        if let Some(source) = escapement_tickwave_format::annotations::generator_source(text) {
            let lines = text.lines().skip(1).filter(|l| !l.trim().is_empty());
            out.insert(source, lines.map(str::to_owned).collect());
        }
    }
    out
}

/// `file`'s declaration's JSON, and its length.
pub fn declaration(file: &[u8]) -> (serde_json::Value, usize) {
    let at = escapement_tickwave_format::header::PREAMBLE_LEN;
    assert_eq!(
        file[at],
        escapement_tickwave_format::record::Kind::Declaration as u8
    );
    let len = u32::from_le_bytes(file[at + 1..at + 5].try_into().unwrap()) as usize;
    (
        serde_json::from_slice(&file[at + 5..at + 5 + len]).unwrap(),
        len,
    )
}

/// `file` with its declaration's JSON edited through `edit` and written again at its own length,
/// so that every offset stays right: the declaration's `title`, which must be long enough, takes
/// up the difference, and the footer's header takes the title it gives.
pub fn with_declaration(file: &[u8], edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let at = escapement_tickwave_format::header::PREAMBLE_LEN;
    let (mut d, len) = declaration(file);
    edit(&mut d);
    let title = d["title"]
        .as_str()
        .expect("a title to take up the difference")
        .len();
    let others = serde_json::to_vec(&d).unwrap().len() - title;
    d["title"] = "x"
        .repeat(len.checked_sub(others).expect("a title long enough"))
        .into();
    let json = serde_json::to_vec(&d).unwrap();
    assert_eq!(json.len(), len);
    let mut record = Vec::new();
    escapement_tickwave_format::record::write(
        &mut record,
        escapement_tickwave_format::record::Kind::Declaration,
        &[&json],
    );
    let mut out = file.to_vec();
    out[at..at + record.len()].copy_from_slice(&record);
    with_header_text(&out, |text| {
        let mut h: serde_json::Value = serde_json::from_str(text).unwrap();
        h["title"] = d["title"].clone();
        h.to_string()
    })
}

/// A header of two digital channels, `names`, ten edges each over `length` ticks at 1 ns a tick,
/// and content id `id`: a recording for checking a sidecar against.
pub fn header(length: i64, names: [&str; 2], id: &str) -> Header {
    let digital = |name: &str| ChannelHeader {
        name: name.into(),
        source_name: name.to_lowercase(),
        source: 0,
        data: ChannelKind::Digital {
            initial: true,
            end: length,
            edges: 10,
            gaps: Vec::new(),
            gap_count: None,
        },
        shaping: Default::default(),
        overview_shift: None,
        blocks: 1,
        overview_blocks: Vec::new(),
        codec: None,
        requires: Vec::new(),
    };
    Header {
        timebase: Ratio::integer(1_000_000_000).unwrap(),
        length,
        channels: names.map(digital).to_vec(),
        derived: Vec::new(),
        sources: vec![SourceHeader::new(
            SourceFormat::Vcd,
            Ratio::integer(1_000_000_000).unwrap(),
        )],
        title: None,
        meta: Default::default(),
        content_id: id.parse().unwrap(),
        overview_shift: 12,
        annotation_parts: None,
        auxiliary: None,
        requires: Vec::new(),
    }
}

/// `header` with an analog channel `name` in `unit` added: 1,000 samples, one each 1,000 ticks.
pub fn with_analog(mut header: Header, name: &str, unit: &str) -> Header {
    let mut c = header.channels[0].clone();
    c.name = name.into();
    c.source_name = name.to_lowercase();
    c.data = ChannelKind::Analog {
        unit: unit.into(),
        first: 0,
        period: Ratio::integer(1000).unwrap(),
        count: 1000,
        breaks: Vec::new(),
        break_count: None,
        coding: AnalogCoding::F32,
        significant: None,
        phase: None,
        lost_before: 0,
        lost_after: 0,
    };
    header.channels.push(c);
    header
}

/// Every record of `file` up to the first that is not whole: its kind, and its bytes, framing
/// included.
pub fn whole_records(file: &[u8]) -> Vec<(u8, &[u8])> {
    use escapement_tickwave_format::record::{Next, next};
    let mut out = Vec::new();
    let mut at = escapement_tickwave_format::header::PREAMBLE_LEN;
    while let Next::Record { kind, len, .. } = next(&file[at..], usize::MAX) {
        out.push((kind, &file[at..at + len]));
        at += len;
    }
    out
}

/// A record's payload.
pub fn payload(record: &[u8]) -> &[u8] {
    use escapement_tickwave_format::record::{CHECK_LEN, PAYLOAD_AT};
    &record[PAYLOAD_AT..record.len() - CHECK_LEN]
}

/// The preamble and a declaration of `d` in place of `file`'s, then its other records as they are.
pub fn redeclared(file: &[u8], d: &escapement_tickwave_format::header::Declaration) -> Vec<u8> {
    use escapement_tickwave_format::writer::{WriteOptions, Writer};
    let mut out = Writer::new(d.clone(), WriteOptions::default())
        .unwrap()
        .take_output();
    let preamble = escapement_tickwave_format::header::PREAMBLE_LEN;
    let declaration = whole_records(file)[0].1.len();
    out.extend(&file[preamble + declaration..]);
    out
}

/// `file` with its records in `order`, a permutation of theirs by index that leaves its pages, and
/// what comes after them, where they are: the places its index pages' rows give move with their
/// records.
pub fn permuted(file: &[u8], order: &[usize]) -> Vec<u8> {
    use escapement_tickwave_format::header::{OverviewRow, PREAMBLE_LEN};
    use escapement_tickwave_format::index::PAGE_HEAD;
    use escapement_tickwave_format::record::{self, Kind};
    let records = whole_records(file);
    let mut starts = vec![PREAMBLE_LEN];
    for (_, r) in &records {
        starts.push(starts.last().unwrap() + r.len());
    }
    let mut out = file[..PREAMBLE_LEN].to_vec();
    let mut moved: Vec<(usize, usize, usize)> = Vec::new();
    for &i in order {
        moved.push((starts[i], starts[i + 1], out.len()));
        out.extend(records[i].1);
    }
    moved.sort();
    assert_eq!(moved.len(), records.len());
    let place = |at: u64| {
        let (from, _, to) = moved[moved.partition_point(|m| m.1 <= at as usize)];
        at - from as u64 + to as u64
    };
    for (i, (kind, r)) in records.iter().enumerate() {
        let p = payload(r);
        // A block row and an overview row, by the size of an entry and where it gives a place.
        let (size, at) = match (*kind == Kind::IndexPage as u8).then(|| (p[4], p[6])) {
            Some((0, 0)) => (BlockRow::SIZE, 8),
            Some((1, 0)) => (OverviewRow::SIZE, 0),
            _ => continue,
        };
        assert_eq!(place(starts[i] as u64), starts[i] as u64, "a page stays");
        let mut p = p.to_vec();
        for row in p[PAGE_HEAD..].chunks_mut(size) {
            let offset = u64::from_le_bytes(row[at..at + 8].try_into().unwrap());
            row[at..at + 8].copy_from_slice(&place(offset).to_le_bytes());
        }
        let mut page = Vec::new();
        record::write(&mut page, Kind::IndexPage, &[&p]);
        out[starts[i]..starts[i + 1]].copy_from_slice(&page);
    }
    out.extend(&file[out.len()..]);
    out
}
