//! A file's auxiliary records (FORMAT.md, "Records"): the decode record a header places, the decode
//! record written or replaced just before the annotation bundle or the footer, and a file's
//! auxiliary-free form, which `tickwave bundle --check` compares (FORMAT.md, "Decode record").

use crate::decode::{DecodeError, Footer, corrupt};
use crate::decode_record::{self, Place};
use crate::header::{Auxiliary, Trailer};
use crate::record::{self, Kind};

/// A file written again: its first `keep` bytes, then `tail`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Placed {
    pub keep: u64,
    pub tail: Vec<u8>,
}

/// A stretch of a file's auxiliary-free form: `len` of the file's bytes from `at`, or bytes of its
/// own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    File { at: u64, len: u64 },
    Bytes(Vec<u8>),
}

/// The decode record a header places and its bytes, framing included, or why a reader ignores it.
pub type Found = Result<(Place, Vec<u8>), String>;

/// Where the header's `auxiliary` places the decode record, fetching nothing: None where it places
/// none, and why a reader ignores it where the place lies outside the records between the
/// preamble and the footer, or its head is longer than the record.
pub fn decode_place(footer: &Footer) -> Option<Result<Place, String>> {
    let place = footer.header.auxiliary.and_then(|a| a.decode)?;
    let fits = (place.offset.checked_add(place.length))
        .is_some_and(|end| end <= footer.trailer.footer_offset)
        && place.offset >= crate::header::PREAMBLE_LEN as u64;
    Some(if !fits {
        Err(format!(
            "the header places it at bytes {} to {}, outside the records between the preamble's \
             end at {} and the footer's start at {}",
            place.offset,
            place.offset.saturating_add(place.length),
            crate::header::PREAMBLE_LEN,
            footer.trailer.footer_offset
        ))
    } else if place.head > place.length {
        Err(format!(
            "the header places a head of {} bytes in a record of {}",
            place.head, place.length
        ))
    } else {
        Ok(place)
    })
}

/// The decode record the header's `auxiliary` places, through `fetch`: None where it places none,
/// and why a reader ignores it where its place lies outside the records (`decode_place`) or those
/// bytes are not one whole decode record of that length, its check verified.
pub fn placed<E: From<DecodeError>>(
    footer: &Footer,
    mut fetch: impl FnMut(u64, u32) -> Result<Vec<u8>, E>,
) -> Result<Option<Found>, E> {
    let place = match decode_place(footer) {
        None => return Ok(None),
        Some(Err(why)) => return Ok(Some(Err(why))),
        Some(Ok(place)) => place,
    };
    let Ok(len) = u32::try_from(place.length) else {
        return Ok(Some(Err(
            "the header places one longer than a record".into()
        )));
    };
    let bytes = fetch(place.offset, len)?;
    Ok(Some(match record::next(&bytes, bytes.len()) {
        record::Next::Record { kind, len, .. }
            if kind == decode_record::KIND && len == bytes.len() =>
        {
            Ok((place, bytes))
        }
        _ => Err(format!(
            "the header places one at byte {}, and there is no whole decode record of {} bytes \
             there",
            place.offset, place.length
        )),
    }))
}

/// The file `footer` reads, with decode record `record` (framing included) in place of its own:
/// just before its annotation bundle, or its footer where it has none, every byte before it kept
/// and the bundle record after it as it was. With `record` None, the file without one. The footer
/// differs from the file's only in its header's `auxiliary` and in the bundle's offset, and the
/// trailer keeps the file's versions. `footer_record` is the footer record, framing included.
/// Refused where a decode record lies anywhere else, or the header states `auxiliary` other than
/// as its last member.
pub fn place_decode_record<E: From<DecodeError>>(
    footer_record: &[u8],
    footer: &Footer,
    record: Option<&[u8]>,
    mut fetch: impl FnMut(u64, u32) -> Result<Vec<u8>, E>,
) -> Result<Placed, E> {
    let parts = FooterParts::of(footer_record)?;
    let data_end = footer
        .bundle
        .map_or(footer.trailer.footer_offset, |(at, _)| at);
    let mut keep = data_end;
    for (at, kind, len) in footer.placed_from_128(&mut fetch)? {
        if kind != decode_record::KIND {
            continue;
        }
        if at.checked_add(len) != Some(data_end) || keep != data_end {
            return Err(corrupt(format!(
                "a decode record lies at byte {at}, not just before the {}",
                if footer.bundle.is_some() {
                    "annotation bundle"
                } else {
                    "footer"
                }
            ))
            .into());
        }
        keep = at;
    }
    let mut tail = Vec::new();
    let header = match record {
        Some(r) => {
            let head = (r.get(record::PAYLOAD_AT..r.len().saturating_sub(record::CHECK_LEN)))
                .and_then(decode_record::head_length)
                .ok_or_else(|| corrupt("not a decode record"))?;
            tail.extend_from_slice(r);
            let place = Place {
                offset: keep,
                length: r.len() as u64,
                head,
            };
            let aux = Auxiliary {
                decode: Some(place),
            };
            with_auxiliary(parts.header, &aux).map_err(corrupt)?
        }
        None => without_auxiliary(parts.header).map_err(corrupt)?,
    };
    let mut index = parts.index.to_vec();
    if let Some((at, len)) = footer.bundle {
        tail.extend_from_slice(&fetch(at, len)?);
        let moved = keep + (tail.len() as u64 - u64::from(len));
        index[..8].copy_from_slice(&moved.to_le_bytes());
    }
    let new = record::footer_bytes(&header, &index, parts.strips).map_err(|n| {
        corrupt(format!(
            "the footer would be {n} bytes, past a record's length"
        ))
    })?;
    write_footer(&mut tail, keep, &new, footer.trailer);
    Ok(Placed { keep, tail })
}

/// The file's auxiliary-free form (FORMAT.md, "Files alike but for their auxiliary records"): its
/// records before the footer but the auxiliary ones, its footer without the header's `auxiliary`
/// and with the bundle's offset lowered by the auxiliary records' length, and a trailer for that
/// footer with the file's versions. Why the file is alike to no file without them, where its
/// auxiliary records don't all lie together just before its bundle or its footer, or its header
/// states `auxiliary` other than as its last member.
pub fn auxiliary_free<E: From<DecodeError>>(
    footer_record: &[u8],
    footer: &Footer,
    mut fetch: impl FnMut(u64, u32) -> Result<Vec<u8>, E>,
) -> Result<Result<Vec<Segment>, String>, E> {
    let parts = FooterParts::of(footer_record)?;
    let data_end = footer
        .bundle
        .map_or(footer.trailer.footer_offset, |(at, _)| at);
    let mut start = data_end;
    let auxiliary: Vec<(u64, u64)> = (footer.placed_from_128(&mut fetch)?.into_iter())
        .filter(|&(_, kind, _)| record::auxiliary(kind))
        .map(|(at, _, len)| (at, len))
        .collect();
    for &(at, len) in auxiliary.iter().rev() {
        if at.checked_add(len) != Some(start) {
            return Ok(Err(format!(
                "its auxiliary record at byte {at} doesn't lie with the others just before its {}",
                if footer.bundle.is_some() {
                    "annotation bundle"
                } else {
                    "footer"
                }
            )));
        }
        start = at;
    }
    let header = match without_auxiliary(parts.header) {
        Ok(h) => h,
        Err(why) => return Ok(Err(why)),
    };
    let cut = data_end - start;
    let mut index = parts.index.to_vec();
    if let Some((at, _)) = footer.bundle {
        index[..8].copy_from_slice(&(at - cut).to_le_bytes());
    }
    let new = record::footer_bytes(&header, &index, parts.strips).map_err(|n| {
        corrupt(format!(
            "the footer would be {n} bytes, past a record's length"
        ))
    })?;
    let footer_at = footer.trailer.footer_offset - cut;
    let mut tail = Vec::new();
    write_footer(&mut tail, footer_at, &new, footer.trailer);
    let mut form = vec![Segment::File { at: 0, len: start }];
    if data_end < footer.trailer.footer_offset {
        form.push(Segment::File {
            at: data_end,
            len: footer.trailer.footer_offset - data_end,
        });
    }
    form.push(Segment::Bytes(tail));
    Ok(Ok(form))
}

/// Appends footer record `footer`, which starts at `at` in the file, and a trailer with `like`'s
/// versions.
fn write_footer(out: &mut Vec<u8>, at: u64, footer: &[u8], like: Trailer) {
    let start = out.len();
    record::write(out, Kind::Footer, &[footer]);
    let trailer = Trailer {
        footer_offset: at + start as u64,
        footer_len: (out.len() - start) as u32,
        ..like
    };
    out.extend_from_slice(&trailer.to_bytes());
}

/// A footer record's header, top index and strips.
struct FooterParts<'a> {
    header: &'a [u8],
    index: &'a [u8],
    strips: &'a [u8],
}

impl<'a> FooterParts<'a> {
    fn of(footer_record: &'a [u8]) -> Result<Self, DecodeError> {
        let payload = match record::next(footer_record, footer_record.len()) {
            record::Next::Record { kind, payload, len }
                if kind == Kind::Footer as u8 && len == footer_record.len() =>
            {
                payload
            }
            _ => return Err(corrupt("the footer record is not whole")),
        };
        let u32_at = |at: usize| {
            (payload.get(at..at + 4)).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
        };
        let short = || corrupt("the footer record is shorter than its lengths");
        let (header_len, index_len) = (u32_at(0).ok_or_else(short)?, u32_at(4).ok_or_else(short)?);
        let top = record::FOOTER_HEAD_LEN + header_len;
        let strips = top.checked_add(index_len).filter(|&s| s <= payload.len());
        // The top index starts with the bundle's offset and length.
        let Some(strips) = strips.filter(|_| index_len >= 12) else {
            return Err(short());
        };
        Ok(Self {
            header: &payload[record::FOOTER_HEAD_LEN..top],
            index: &payload[top..strips],
            strips: &payload[strips..],
        })
    }
}

/// Header JSON `json` without its `auxiliary` member: the text from the comma before it up to the
/// closing brace taken out. Why not, where it states `auxiliary` other than as its last member,
/// or isn't one JSON object.
pub fn without_auxiliary(json: &[u8]) -> Result<Vec<u8>, String> {
    let m = Members::of(json).ok_or("the header is not one JSON object")?;
    let Some(k) = m.members.iter().position(|m| m.key == "auxiliary") else {
        return Ok(json.to_vec());
    };
    if k + 1 != m.members.len() {
        return Err("the header states auxiliary before its last member".into());
    }
    // The first member's `before` is the brace itself, which stays.
    let from = m.members[k].before + usize::from(k == 0);
    Ok([&json[..from], &json[m.close..]].concat())
}

/// Header JSON `json` with `aux` as its `auxiliary`, its last member, in place of any it states.
pub fn with_auxiliary(json: &[u8], aux: &Auxiliary) -> Result<Vec<u8>, String> {
    let base = without_auxiliary(json)?;
    let m = Members::of(&base).ok_or("the header is not one JSON object")?;
    let value = serde_json::to_vec(aux).expect("an auxiliary object serialises");
    let comma = if m.members.is_empty() { "" } else { "," };
    let member = [comma.as_bytes(), b"\"auxiliary\":", &value].concat();
    Ok([&base[..m.close], &member, &base[m.close..]].concat())
}

/// Where a JSON object's members lie at its top level, and its closing brace.
struct Members {
    members: Vec<Member>,
    close: usize,
}

/// A member: the comma before it (the opening brace, for the first) and its key.
struct Member {
    before: usize,
    key: String,
}

impl Members {
    /// None where `json` is not one JSON object, with only whitespace around it.
    fn of(json: &[u8]) -> Option<Self> {
        let ws = |mut i: usize| {
            while json.get(i).is_some_and(|b| b" \t\r\n".contains(b)) {
                i += 1;
            }
            i
        };
        let mut i = ws(0);
        if json.get(i) != Some(&b'{') {
            return None;
        }
        let mut before = i;
        let mut members = vec![];
        i = ws(i + 1);
        if json.get(i) == Some(&b'}') {
            return (ws(i + 1) == json.len()).then_some(Self { members, close: i });
        }
        loop {
            let key_end = string_end(json, i)?;
            let key: String = serde_json::from_slice(&json[i..key_end]).ok()?;
            i = ws(key_end);
            if json.get(i) != Some(&b':') {
                return None;
            }
            i = ws(value_end(json, ws(i + 1))?);
            members.push(Member { before, key });
            match json.get(i) {
                Some(b',') => {
                    before = i;
                    i = ws(i + 1);
                }
                Some(b'}') if ws(i + 1) == json.len() => return Some(Self { members, close: i }),
                _ => return None,
            }
        }
    }
}

/// Where the JSON string starting at `i` ends, past its closing quote.
fn string_end(json: &[u8], i: usize) -> Option<usize> {
    if json.get(i) != Some(&b'"') {
        return None;
    }
    let mut j = i + 1;
    loop {
        match json.get(j)? {
            b'\\' => j += 2,
            b'"' => return Some(j + 1),
            _ => j += 1,
        }
    }
}

/// Where the JSON value starting at `i` ends.
fn value_end(json: &[u8], i: usize) -> Option<usize> {
    match json.get(i)? {
        b'"' => string_end(json, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            loop {
                match json.get(j)? {
                    b'"' => j = string_end(json, j)?,
                    b'{' | b'[' => {
                        depth += 1;
                        j += 1;
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        j += 1;
                        if depth == 0 {
                            return Some(j);
                        }
                    }
                    _ => j += 1,
                }
            }
        }
        _ => {
            let mut j = i;
            while json.get(j).is_some_and(|b| !b",}] \t\r\n".contains(b)) {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::from_memory;

    fn place(offset: u64) -> Auxiliary {
        Auxiliary {
            decode: Some(Place {
                offset,
                length: 40,
                head: 30,
            }),
        }
    }

    /// The member goes last, a second replaces the first, and taking it out gives back the text
    /// it was added to, however that text is spaced.
    #[test]
    fn auxiliary_goes_last_and_comes_out_again_leaving_the_rest_as_it_was() {
        for json in [
            r#"{"a":1,"b":{"c":[1,"}"]}}"#,
            "{ \"a\" : 1 ,\n \"b\" : \"x\\\"}\" \n}\n",
            "{}",
        ] {
            let with = with_auxiliary(json.as_bytes(), &place(7)).unwrap();
            let v: serde_json::Value = serde_json::from_slice(&with).unwrap();
            assert_eq!(v["auxiliary"]["decode"]["offset"], 7, "{json}");
            let again = with_auxiliary(&with, &place(9)).unwrap();
            let v: serde_json::Value = serde_json::from_slice(&again).unwrap();
            assert_eq!(v["auxiliary"]["decode"]["offset"], 9, "{json}");
            assert_eq!(
                without_auxiliary(&again).unwrap(),
                json.as_bytes(),
                "{json}"
            );
            assert_eq!(without_auxiliary(json.as_bytes()).unwrap(), json.as_bytes());
        }
        let compact = with_auxiliary(br#"{"a":1}"#, &place(7)).unwrap();
        assert_eq!(
            String::from_utf8(compact).unwrap(),
            r#"{"a":1,"auxiliary":{"decode":{"offset":7,"length":40,"head":30}}}"#
        );
    }

    /// A recording of one digital channel with a few edges, bundled with a sidecar's file where
    /// `bundled`.
    #[cfg(feature = "encode")]
    fn file(bundled: bool) -> Vec<u8> {
        use crate::header::{
            Declaration, DeclaredChannel, DeclaredKind, Shaping, SourceFormat, SourceHeader,
        };
        use crate::model::Ratio;
        use crate::writer::{Finish, WriteOptions, Writer};
        let timebase = Ratio::integer(1_000_000).unwrap();
        let d = Declaration {
            timebase,
            channels: vec![DeclaredChannel {
                name: "a".into(),
                source_name: "a".into(),
                source: 0,
                data: DeclaredKind::Digital { initial: false },
                shaping: Shaping::default(),
                overview_shift: None,
                codec: None,
                requires: Vec::new(),
            }],
            derived: vec![],
            sources: vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
            title: None,
            meta: Default::default(),
            overview_shift: 6,
            requires: Vec::new(),
        };
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        let mut bytes = w.take_output();
        for t in [10, 20, 35, 50] {
            w.edge(0, t).unwrap();
        }
        bytes.extend(w.take_output());
        bytes.extend(w.finish(100, &[100], Finish::default()).unwrap().tail);
        if !bundled {
            return bytes;
        }
        let f = Footer::parse(&bytes, bytes.len() as u64).unwrap();
        let files = [("r.annotations.toml".to_owned(), "# by hand\n".to_owned())].into();
        crate::bundle::bundle(&bytes, &f, files, 3).unwrap()
    }

    /// A decode record of `n` bytes of payload past a prefix of no frames: enough to place.
    #[cfg(feature = "encode")]
    fn fake(n: usize) -> Vec<u8> {
        let mut payload = decode_record::VERSION.to_le_bytes().to_vec();
        payload.extend([0; 20]);
        payload.extend(vec![7; n]);
        decode_record::record(&payload)
    }

    #[cfg(feature = "encode")]
    fn placed_in(file: &[u8], record: Option<&[u8]>) -> Result<Vec<u8>, DecodeError> {
        let f = Footer::parse(file, file.len() as u64)?;
        let at = f.trailer.footer_offset as usize;
        let footer = &file[at..at + f.trailer.footer_len as usize];
        let p = place_decode_record(footer, &f, record, from_memory(file))?;
        Ok([&file[..p.keep as usize], &p.tail].concat())
    }

    /// `file`'s auxiliary-free form, written out.
    #[cfg(feature = "encode")]
    fn free(file: &[u8]) -> Result<Vec<u8>, String> {
        let f = Footer::parse(file, file.len() as u64).unwrap();
        let at = f.trailer.footer_offset as usize;
        let footer = &file[at..at + f.trailer.footer_len as usize];
        let form = auxiliary_free(footer, &f, from_memory(file)).unwrap()?;
        Ok(form
            .into_iter()
            .flat_map(|s| match s {
                Segment::File { at, len } => file[at as usize..(at + len) as usize].to_vec(),
                Segment::Bytes(b) => b,
            })
            .collect())
    }

    /// Placed, replaced and taken out, the record leaves every byte before it, and the file's
    /// auxiliary-free form is the file it was placed in, byte for byte.
    #[cfg(feature = "encode")]
    #[test]
    fn a_record_placed_keeps_what_comes_before_it_and_leaving_it_out_gives_the_file_back() {
        for bundled in [false, true] {
            let plain = file(bundled);
            let f = Footer::parse(&plain, plain.len() as u64).unwrap();
            let keep = f.bundle.map_or(f.trailer.footer_offset, |(at, _)| at) as usize;
            assert_eq!(free(&plain).unwrap(), plain, "bundled {bundled}");
            let one = placed_in(&plain, Some(&fake(40))).unwrap();
            assert_eq!(one[..keep], plain[..keep]);
            let g = Footer::parse(&one, one.len() as u64).unwrap();
            let (place, bytes) = placed(&g, from_memory(&one)).unwrap().unwrap().unwrap();
            assert_eq!((place.offset as usize, bytes), (keep, fake(40)));
            assert_eq!(
                place.head,
                (record::PAYLOAD_AT + decode_record::PREFIX) as u64
            );
            assert_eq!(g.bundle.map(|(_, len)| len), f.bundle.map(|(_, len)| len));
            // A header read back writes it out again last, as a tool handing it on does.
            let json = serde_json::to_vec(&g.header).unwrap();
            let last = format!(
                ",\"auxiliary\":{{\"decode\":{{\"offset\":{},\"length\":{},\"head\":{}}}}}}}",
                place.offset, place.length, place.head
            );
            assert!(
                json.ends_with(last.as_bytes()),
                "{}",
                String::from_utf8_lossy(&json)
            );
            let again: crate::header::Header = serde_json::from_slice(&json).unwrap();
            assert_eq!(again.auxiliary, g.header.auxiliary);
            assert_eq!(free(&one).unwrap(), plain, "bundled {bundled}");
            let two = placed_in(&one, Some(&fake(90))).unwrap();
            assert_eq!(free(&two).unwrap(), plain);
            assert_eq!(placed_in(&two, None).unwrap(), plain, "taken out");
        }
    }

    #[cfg(feature = "encode")]
    #[test]
    fn records_from_128_apart_from_the_end_are_alike_to_no_file_and_refused_a_place() {
        let plain = file(true);
        // An optional record after the decode record, before the bundle.
        let mut both = fake(40);
        record::write_of(&mut both, 150, &[b"later"]);
        let file = placed_in(&plain, Some(&both)).unwrap();
        assert!(
            free(&file)
                .unwrap_err()
                .contains("doesn't lie with the others")
        );
        let e = placed_in(&file, Some(&fake(40))).unwrap_err();
        assert!(
            e.to_string()
                .contains("not just before the annotation bundle"),
            "{e}"
        );
    }

    /// A reader ignores a place that runs past the footer or holds no whole decode record.
    #[cfg(feature = "encode")]
    #[test]
    fn a_place_that_holds_no_whole_decode_record_is_ignored() {
        let one = placed_in(&file(false), Some(&fake(40))).unwrap();
        let f = Footer::parse(&one, one.len() as u64).unwrap();
        let moved = |p: Place| {
            let mut g = f.clone();
            g.header.auxiliary = Some(Auxiliary { decode: Some(p) });
            placed(&g, from_memory(&one)).unwrap().unwrap()
        };
        let good = f.header.auxiliary.unwrap().decode.unwrap();
        assert!(moved(good).is_ok());
        for bad in [
            Place {
                offset: good.offset + 1,
                ..good
            },
            Place {
                length: good.length - 1,
                ..good
            },
            Place {
                length: good.length + 1,
                ..good
            },
            Place {
                offset: f.trailer.footer_offset,
                ..good
            },
            Place {
                offset: u64::MAX - 1,
                ..good
            },
            Place {
                offset: one.len() as u64 - 10,
                ..good
            },
            Place {
                head: good.length + 1,
                ..good
            },
            Place {
                head: u64::MAX,
                ..good
            },
        ] {
            assert!(moved(bad).is_err(), "{bad:?}");
        }
        // A whole record of another kind: the declaration.
        let preamble = crate::header::PREAMBLE_LEN;
        let declaration = match record::next(&one[preamble..], one.len()) {
            record::Next::Record { len, .. } => len as u64,
            other => panic!("{other:?}"),
        };
        let other = Place {
            offset: preamble as u64,
            length: declaration,
            head: declaration,
        };
        assert!(moved(other).is_err(), "the declaration");
    }

    /// The trailer written with the record keeps the file's versions, a later minor one too.
    #[cfg(feature = "encode")]
    #[test]
    fn a_record_placed_in_a_file_of_a_later_minor_version_keeps_its_versions() {
        let mut later = file(false);
        later[10..12].copy_from_slice(&1u16.to_le_bytes());
        let n = later.len();
        later[n - 10..n - 8].copy_from_slice(&1u16.to_le_bytes());
        let one = placed_in(&later, Some(&fake(40))).unwrap();
        let f = Footer::parse(&one, one.len() as u64).unwrap();
        assert_eq!((f.trailer.major, f.trailer.minor), (1, 1));
        assert_eq!(free(&one).unwrap(), later);
    }

    #[test]
    fn auxiliary_anywhere_but_last_or_text_not_one_object_is_refused() {
        let first = br#"{"auxiliary":{},"a":1}"#;
        assert!(without_auxiliary(first).is_err());
        assert!(with_auxiliary(first, &place(1)).is_err());
        for bad in [&b"[1]"[..], b"{\"a\":1", b"{\"a\":1} x", b"{\"a\" 1}", b""] {
            assert!(
                without_auxiliary(bad).is_err(),
                "{:?}",
                String::from_utf8_lossy(bad)
            );
        }
    }
}
