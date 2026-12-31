//! `tickwave info`: what a recording is, from its footer and its index.

use std::io::Write;
use std::ops::ControlFlow;
use std::path::Path;

use anyhow::Result;
use escapement_tickwave_format::decode::{DecodeError, Footer, Index};
use escapement_tickwave_format::header::{
    AnalogCoding, ChannelHeader, ChannelKind, Derived, Exact, Header, Kept, Levels, Op,
};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{Break, Gap};
use escapement_tickwave_format::samples::coding_name;
use escapement_tickwave_import::convert::Settings;
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_import::drift;

use crate::words::{describe_drift, number_of, origins, seconds, source_seconds};

/// Describes the recording at `file` on standard output.
pub fn run(file: &Path, json: bool, drift: bool) -> Result<()> {
    // It tells the sizes of the blocks that `tickwave convert` would write.
    let level = Settings::default().level;
    let (data, len, head) = crate::input::open_at(file, level)?;
    write_info(
        &mut std::io::stdout().lock(),
        head,
        len,
        json,
        &*data.input(file)?,
        drift,
    )
}

/// Frames below this many bytes are counted by length for `info`'s median; one this long or
/// longer takes as many bytes of the file, so the longer ones held one by one are few.
const SHORT_FRAME: usize = 1 << 16;

/// The frames `info` describes: every block's length for the median, each channel's blocks and
/// their bytes, and each overview channel's rows in overview blocks and their bytes.
struct Sizes {
    short: Vec<u64>,
    long: Vec<u32>,
    blocks: Vec<(u64, u64)>,
    overview: Vec<(u64, u64)>,
}

impl Sizes {
    fn new(footer: &Footer) -> Self {
        Self {
            short: vec![0; SHORT_FRAME],
            long: Vec::new(),
            blocks: vec![(0, 0); footer.header.channels.len()],
            overview: vec![(0, 0); footer.channels.len()],
        }
    }

    fn block(&mut self, c: usize, length: u32) {
        match self.short.get_mut(length as usize) {
            Some(n) => *n += 1,
            None => self.long.push(length),
        }
        self.blocks[c].0 += 1;
        self.blocks[c].1 += u64::from(length);
    }

    fn row(&mut self, o: usize, length: u32) {
        self.overview[o].0 += 1;
        self.overview[o].1 += u64::from(length);
    }

    /// Every channel's blocks a page at a time, each page checked as a whole index read is and
    /// dropped once counted, so a recording of any length is described in bounded memory. An
    /// unavailable channel's are not read.
    fn read(footer: &Footer, input: &dyn escapement_tickwave_import::input::Input) -> Result<Self> {
        let mut sizes = Self::new(footer);
        let mut fetch = escapement_tickwave_import::recording::fetch(input);
        for (c, ch) in footer.channels.iter().enumerate() {
            if !footer.available(c) {
                continue;
            }
            if let Some(table) = &ch.blocks {
                table.visit(&mut fetch, |at, page| {
                    for b in footer.block_page(c, &at, &page, None)? {
                        sizes.block(c, b.row.length);
                    }
                    Ok::<_, DecodeError>(ControlFlow::Continue(()))
                })?;
            }
            for (li, (_, table)) in ch.levels.iter().enumerate() {
                table.visit(&mut fetch, |at, page| {
                    for r in footer.level_page(c, li, &at, &page)? {
                        sizes.row(c, r.row.length);
                    }
                    Ok::<_, DecodeError>(ControlFlow::Continue(()))
                })?;
            }
        }
        Ok(sizes)
    }

    fn of_index(index: &Index) -> Self {
        let mut sizes = Self::new(&index.footer);
        for (c, blocks) in index.blocks.iter().enumerate() {
            for b in blocks {
                sizes.block(c, b.row.length);
            }
        }
        for (o, levels) in index.levels.iter().enumerate() {
            for r in levels.iter().flatten() {
                sizes.row(o, r.row.length);
            }
        }
        sizes
    }

    fn count(&self) -> u64 {
        self.blocks.iter().map(|b| b.0).sum()
    }

    fn total(&self) -> u64 {
        self.blocks.iter().map(|b| b.1).sum()
    }

    fn min(&self) -> Option<u32> {
        let short = self.short.iter().position(|&n| n > 0).map(|l| l as u32);
        short.or_else(|| self.long.iter().min().copied())
    }

    fn max(&self) -> Option<u32> {
        let long = self.long.iter().max().copied();
        long.or_else(|| self.short.iter().rposition(|&n| n > 0).map(|l| l as u32))
    }

    /// The length at place n / 2 of every block's in order, 0 for none.
    fn median(&mut self) -> u32 {
        let mut rank = self.count() / 2;
        for (length, &n) in self.short.iter().enumerate() {
            if rank < n {
                return length as u32;
            }
            rank -= n;
        }
        self.long.sort_unstable();
        self.long.get(rank as usize).copied().unwrap_or(0)
    }
}

/// What `info` prints of the recording `head` ends, `len` bytes long. It reads the index from
/// Operand `a` as the scaled channel `d` takes it: its zero, then its factor.
fn scaled(a: &str, d: &Derived) -> String {
    let Some(terms) = d.terms() else {
        return a.to_owned();
    };
    let ratio = |r: Exact| {
        let sign = if r.num() < 0 { "−" } else { "" };
        let num = r.num().unsigned_abs();
        match r.den() {
            1 => format!("{sign}{num}"),
            den => format!("{sign}{num}/{den}"),
        }
    };
    let (zero, factor) = (terms.zero(), ratio(terms.factor()));
    match zero.num() {
        0 => format!("{a} × {factor}"),
        n if n < 0 => {
            let up = Exact::new(-n, zero.den()).expect("positive");
            format!("({a} + {}) × {factor}", ratio(up))
        }
        _ => format!("({a} − {}) × {factor}", ratio(zero)),
    }
}

/// `input` a page at a time, and only `drift` reads blocks, holding the index whole to do so.
fn write_info(
    out: &mut impl Write,
    mut head: Footer,
    len: u64,
    json: bool,
    input: &dyn escapement_tickwave_import::input::Input,
    drift: bool,
) -> Result<()> {
    let fetch = || escapement_tickwave_import::recording::fetch(input);
    // The sidecar's files whole, each generator file's lines joined back from its parts.
    let bundled = head.read_sidecar(fetch())?.map(|s| s.files);
    let (head, drifts, mut sizes) = if drift {
        let index = Index::read(head, fetch())?;
        let drifts = drift::of_index(input, &index)?;
        let sizes = Sizes::of_index(&index);
        (index.footer, Some(drifts), sizes)
    } else {
        head.load_lists(fetch())?;
        let sizes = Sizes::read(&head, input)?;
        (head, None, sizes)
    };
    let (head, h) = (&head, &head.header);
    let candidates = drift::candidates_in(h, &sizes.blocks);
    let (median, blocks_total, blocks, min, max) = (
        sizes.median(),
        sizes.total(),
        sizes.count(),
        sizes.min(),
        sizes.max(),
    );
    let overview_count: u64 = sizes.overview.iter().map(|r| r.0).sum();
    let overview_total: u64 = sizes.overview.iter().map(|r| r.1).sum();
    if json {
        let report = serde_json::json!({
            "header": h,
            "file_bytes": len,
            "footer_bytes": head.trailer.footer_len,
            "block_bytes": { "total": blocks_total, "min": min, "median": median, "max": max },
            "overview_block_bytes": { "count": overview_count, "total": overview_total },
            "losses": (h.channels.iter().enumerate()).map(|(i, c)| match &c.data {
                ChannelKind::Digital { .. } => head.gaps(i).map(|gaps| serde_json::json!({
                    "gaps": gaps.len(),
                    "unknown_ticks": unknown_ticks(h, i, gaps),
                    "places": places(h, i, gaps).collect::<Vec<_>>(),
                })),
                ChannelKind::Analog { lost_before, lost_after, .. } => {
                    head.breaks(i).map(|breaks| {
                        let lost = lost_samples(breaks, *lost_before, *lost_after);
                        serde_json::json!({
                            "breaks": breaks.len(),
                            "lost_samples": sum(lost),
                        })
                    })
                }
                ChannelKind::Other { .. } => None,
            }).collect::<Vec<_>>(),
            "drift_candidates": candidates.map(|c| serde_json::json!({
                "channels": c.channels,
                "blocks": c.blocks,
                "bytes": c.bytes,
            })),
            "drift": drifts.as_ref().map(|drifts| drifts.iter().map(|d| serde_json::json!({
                "channels": [&h.channels[d.a.channel].name, &h.channels[d.b.channel].name],
                "ppm": d.ppm,
                "ppm_se": d.ppm_se,
                "periods_s": [d.a.period, d.b.period],
                "rises": [d.a.rises, d.b.rises],
                "rms_s": [d.a.rms, d.b.rms],
            })).collect::<Vec<_>>()),
        });
        writeln!(out, "{}", serde_json::to_string_pretty(&report)?)?;
        return Ok(());
    }
    if let Some(title) = &h.title {
        writeln!(out, "{title}")?;
    }
    writeln!(
        out,
        "{} at {}/{} ticks a second, {}, {}",
        seconds(h.length, h),
        h.timebase.num(),
        h.timebase.den(),
        number_of(h.channels.len() as u64, "channel", "channels"),
        h.content_id
    )?;
    for (i, s) in h.sources.iter().enumerate() {
        let align = s
            .align
            .map_or(String::new(), |a| format!(", aligned by {a}"));
        let files = if s.files.is_empty() {
            String::new()
        } else {
            format!(": {}", s.files.join(", "))
        };
        // A merged recording's source ticks slower than the recording: each of its ticks is m of
        // the recording's.
        let m = h
            .m(i)
            .filter(|m| m.num() != m.den())
            .map_or(String::new(), |m| match m.den() {
                1 => format!(" ({} of the recording's ticks each)", m.num()),
                d => format!(" ({}/{d} of the recording's ticks each)", m.num()),
            });
        let stretch = s.stretch.map_or(String::new(), |st| {
            let ppm = (st.num() as f64 / st.den() as f64 - 1.0) * 1e6;
            format!(", stretched {}/{} ({ppm:+.1} ppm)", st.num(), st.den())
        });
        writeln!(
            out,
            "  source {i}: {} at {}/{} ticks a second{m}, its tick 0 at {}{align}{stretch}{files}",
            s.format,
            s.timebase.num(),
            s.timebase.den(),
            s.origin
        )?;
        // A merged recording's source keeps the title and meta of the recording it came from.
        if let Some(title) = &s.title {
            writeln!(out, "    from {title}")?;
        }
        for (k, v) in &s.meta {
            writeln!(out, "    {k} = {v}")?;
        }
        for (kept, channels) in kept_of(h, i) {
            let time = |t| source_seconds(t, s.timebase);
            writeln!(
                out,
                "    holds {} to {} of the original{channels}",
                time(kept.from),
                time(kept.to)
            )?;
        }
    }
    let several = h.sources.len() > 1;
    // Why this version can't read channel `o`, where it can't.
    let unavailable = |o: usize| match head.check_available(o) {
        Ok(()) => String::new(),
        Err(e) => format!("; {e}"),
    };
    for (i, c) in h.channels.iter().enumerate() {
        let from = if several {
            format!(", source {}", c.source)
        } else {
            String::new()
        };
        match &c.data {
            ChannelKind::Digital {
                initial,
                end,
                edges,
                ..
            } => {
                let gaps = head.gaps(i).unwrap_or_default();
                let known = h
                    .mapping(i)
                    .and_then(|m| m.axis(*end))
                    .map_or_else(|| format!("source tick {end}"), |t| seconds(t, h));
                // A channel never known ends at its start, with no gap.
                let lost_from = gaps.first().map_or(*end, |g| g.from);
                let starts = match h.start(i) == Some(lost_from) {
                    true => "unknown".to_owned(),
                    false => u8::from(*initial).to_string(),
                };
                writeln!(
                    out,
                    "  {:<12} digital, {}, starts {starts}, known to {known}{} ({}{from}){}",
                    c.name,
                    edges_of(h, c, *edges),
                    unknown_for(h, i, gaps),
                    c.source_name,
                    unavailable(i)
                )?
            }
            ChannelKind::Analog {
                unit,
                count,
                coding,
                phase,
                lost_before,
                lost_after,
                ..
            } => {
                let breaks = head.breaks(i).unwrap_or_default();
                let losses = losses(breaks, *lost_before, *lost_after);
                let unit = if unit.is_empty() {
                    String::new()
                } else {
                    format!(" in {unit}")
                };
                let phase = phase.map_or(String::new(), |p| {
                    format!(
                        ", {}/{} of a tick past its grid's whole ticks",
                        p.num(),
                        p.den()
                    )
                });
                writeln!(
                    out,
                    "  {:<12} analog, {}{unit}{losses}{phase}, {} ({}{from}){}",
                    c.name,
                    number_of(*count, "sample", "samples"),
                    describe_coding(*coding),
                    c.source_name,
                    unavailable(i)
                )?
            }
            ChannelKind::Other { kind } => writeln!(
                out,
                "  {:<12} {kind} ({}{from}){}",
                c.name,
                c.source_name,
                unavailable(i)
            )?,
        }
    }
    for (k, d) in h.derived.iter().enumerate() {
        let of = match (&d.op, d.operands.as_slice()) {
            (Op::Multiply, [a, b]) if d.params.is_empty() => format!("{a} × {b}"),
            (Op::Subtract, [a, b]) if d.params.is_empty() => format!("{a} − {b}"),
            (Op::Scale, [a]) if d.declared().known() => scaled(a, &d.declared()),
            (Op::Multiply, [a, b]) if d.declared().known() => {
                format!("{a} × {}", scaled(b, &d.declared()))
            }
            (op, operands) => format!("{op}({})", operands.join(", ")),
        };
        writeln!(
            out,
            "  {:<12} derived, {of} in {}{}",
            d.name,
            d.unit,
            unavailable(h.channels.len() + k)
        )?;
    }
    writeln!(
        out,
        "{:.3} MB: footer {} bytes, {} of {}-{} bytes, median {median}",
        len as f64 / 1e6,
        head.trailer.footer_len,
        number_of(blocks, "block", "blocks"),
        min.unwrap_or(0),
        max.unwrap_or(0),
    )?;
    let names = h
        .channels
        .iter()
        .map(|c| &c.name)
        .chain(h.derived.iter().map(|d| &d.name));
    for (o, name) in names.enumerate() {
        let strip = head.channels[o].strip_shift;
        let levels = h.levels(o).unwrap_or_default();
        if levels.is_empty() {
            writeln!(out, "  {name:<12} overview strip at 2^{strip}")?;
            continue;
        }
        let shifts: Vec<String> = levels.iter().map(|l| format!("2^{}", l.shift)).collect();
        let (rows, bytes) = sizes.overview[o];
        writeln!(
            out,
            "  {name:<12} overview levels {} in {}, {bytes} bytes, strip at 2^{strip}",
            shifts.join(", "),
            number_of(rows, "block", "blocks"),
        )?;
    }
    for (k, v) in &h.meta {
        writeln!(out, "  {k} = {v}")?;
    }
    if let Some(parts) = h.annotation_parts {
        writeln!(
            out,
            "  {}",
            number_of(parts, "annotation part", "annotation parts")
        )?;
    }
    for (name, text) in bundled.iter().flatten() {
        let lines = text.lines().filter(|l| !l.trim().is_empty()).count();
        writeln!(
            out,
            "  bundled {name}, {}",
            number_of(lines as u64, "line", "lines")
        )?;
    }
    match (&drifts, candidates) {
        (Some(drifts), _) => {
            let origins = origins(h);
            for d in drifts {
                writeln!(out, "{}", describe_drift(h, d, &origins))?;
            }
        }
        (None, Some(c)) => writeln!(
            out,
            "drift: {} digital channels from two or more sources may share a signal; `tickwave \
             info --drift` measures it, decoding their {} blocks, {:.3} MB",
            c.channels,
            c.blocks,
            c.bytes as f64 / 1e6
        )?,
        (None, None) => {}
    }
    Ok(())
}

/// The `edges` of digital channel `c`, and what it was worked out from where it says so.
fn edges_of(h: &Header, c: &ChannelHeader, edges: u64) -> String {
    let edges = number_of(edges, "edge", "edges");
    let Some(Levels { of, low, high }) = &c.shaping.levels else {
        return edges;
    };
    let analog = h.channels.iter().filter_map(|c| match &c.data {
        ChannelKind::Analog { unit, .. } => Some((&c.name, unit)),
        _ => None,
    });
    let unit = (analog.chain(h.derived.iter().map(|d| (&d.name, &d.unit))))
        .find(|(name, _)| *name == of)
        .map_or("", |(_, unit)| unit);
    let rule = Rule::Levels {
        from: of.clone(),
        low: format!("{low}{unit}"),
        high: format!("{high}{unit}"),
    };
    let name = c.name.clone();
    format!("{edges}, {}", Derive { name, rule }.about())
}

/// How long the gaps `gaps` of channel `i` last together, in the recording's ticks: their lengths in
/// its source's, summed before they are mapped.
fn unknown_ticks(h: &Header, i: usize, gaps: &[Gap]) -> i64 {
    let own: i128 = gaps.iter().map(|g| i128::from(g.to - g.from)).sum();
    let m = h.m(h.channels[i].source as usize);
    let all = m.map_or(own, |m| own * i128::from(m.num()) / i128::from(m.den()));
    i64::try_from(all).unwrap_or(i64::MAX)
}

/// The samples the instrument lost of an analog channel: before its first, at its breaks, and after
/// its last. A break may state up to 2^53 lost, however short it is, so the sums saturate.
fn lost_samples(breaks: &[Break], before: u64, after: u64) -> [u64; 3] {
    [before, sum(breaks.iter().map(|b| b.lost)), after]
}

fn sum(counts: impl IntoIterator<Item = u64>) -> u64 {
    counts.into_iter().fold(0, u64::saturating_add)
}

/// Where each of the gaps `gaps` of channel `i` starts and ends, in the recording's ticks.
fn places(h: &Header, i: usize, gaps: &[Gap]) -> impl Iterator<Item = [i64; 2]> {
    let map = h.mapping(i).unwrap_or(Mapping::IDENTITY);
    gaps.iter()
        .map(move |g| [g.from, g.to].map(|t| map.axis_saturating(t)))
}

/// What `info` says of a digital channel's gaps, after how far it is known. The places of a few are
/// written as `--window` takes them.
fn unknown_for(h: &Header, i: usize, gaps: &[Gap]) -> String {
    let all = seconds(unknown_ticks(h, i, gaps), h);
    let said = match gaps.len() {
        0 => return String::new(),
        1 => format!(" but for 1 gap of {all}"),
        n => format!(" but for {n} gaps, {all} in all"),
    };
    if gaps.len() > 3 {
        return said;
    }
    let places: Vec<String> = places(h, i, gaps)
        .map(|[from, to]| format!("{from}..{to}"))
        .collect();
    format!("{said}: {}", places.join(", "))
}

/// What `info` says of an analog channel's breaks and the samples it lost, after its count.
fn losses(breaks: &[Break], before: u64, after: u64) -> String {
    let lost = lost_samples(breaks, before, after);
    let mut out = match breaks.len() {
        0 => String::new(),
        1 => ", 1 break".to_owned(),
        n => format!(", {n} breaks"),
    };
    match sum(lost) {
        0 => return out,
        1 => out += ", 1 sample lost",
        n => out += &format!(", {n} samples lost"),
    }
    if before > 0 || after > 0 {
        let at = ["before the first", "at breaks", "after the last"];
        let parts: Vec<String> = (lost.iter().zip(at))
            .filter(|&(&n, _)| n > 0)
            .map(|(n, at)| format!("{n} {at}"))
            .collect();
        out += &format!(" ({})", parts.join(", "));
    }
    out
}

/// The part of source `s` the channels taken from it hold, in its own ticks, where they state it:
/// one for them all, else one for each part, with the channels that hold it.
fn kept_of(h: &Header, s: usize) -> Vec<(Kept, String)> {
    let mut parts: Vec<(Kept, Vec<&str>)> = vec![];
    for c in h.channels.iter().filter(|c| c.source as usize == s) {
        let Some(kept) = c.shaping.kept else {
            continue;
        };
        match parts.iter_mut().find(|(k, _)| *k == kept) {
            Some((_, names)) => names.push(&c.name),
            None => parts.push((kept, vec![&c.name])),
        }
    }
    let several = parts.len() > 1;
    let named = |names: Vec<&str>| match several {
        true => format!(": {}", names.join(", ")),
        false => String::new(),
    };
    parts
        .into_iter()
        .map(|(k, names)| (k, named(names)))
        .collect()
}

/// A coding as `info` shows it.
fn describe_coding(coding: AnalogCoding) -> String {
    match coding {
        AnalogCoding::Int(int) => {
            let ratio =
                |r: escapement_tickwave_format::header::Exact| format!("{}/{}", r.num(), r.den());
            let scale = int
                .scale
                .map_or(String::new(), |s| format!(", scale {}", ratio(s)));
            let offset = int
                .offset
                .map_or(String::new(), |o| format!(", offset {}", ratio(o)));
            format!("{}{scale}{offset}", coding_name(coding))
        }
        other => coding_name(other),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use escapement_tickwave_format::header::{Scale, SourceHeader};
    use escapement_tickwave_format::model::{Recording, SourceFormat};
    use escapement_tickwave_format::writer::WriteOptions;
    use escapement_tickwave_import::merge;

    use super::*;
    use crate::merge::merge_files;

    /// A recording's bytes as an input that keeps the spans it reads.
    struct Counted {
        bytes: Vec<u8>,
        reads: std::sync::Mutex<Vec<std::ops::Range<u64>>>,
    }

    impl escapement_tickwave_import::input::Input for Counted {
        fn size(&self) -> u64 {
            self.bytes.len() as u64
        }
        fn read_at(&self, offset: u64, buf: &mut [u8]) {
            self.reads
                .lock()
                .unwrap()
                .push(offset..offset + buf.len() as u64);
            buf.copy_from_slice(&self.bytes[offset as usize..][..buf.len()]);
        }
    }

    /// A marker high for 2 ms every 10 ms, 200 times, as a source at `rate` Hz whose clock reads
    /// `ppm` fast sees it.
    fn marker(rate: u64, ppm: f64) -> Vec<u8> {
        use escapement_tickwave_format::model::{Channel, ChannelData, Digital, Ratio, Shaping};
        let scale = rate as f64 * 1e-3 * (1.0 + ppm / 1e6);
        let edges: Vec<i64> = (1..=200i64)
            .flat_map(|k| {
                let rise = (10.0 * k as f64 * scale).round() as i64;
                [rise, rise + (2.0 * scale).round() as i64]
            })
            .collect();
        let end = (2_020.0 * scale) as i64;
        let tb = Ratio::integer(rate).unwrap();
        escapement_tickwave_format::encode::encode(
            Recording {
                timebase: tb,
                length: end,
                channels: vec![Channel {
                    name: "M".into(),
                    source_name: "m".into(),
                    source: 0,
                    data: ChannelData::Digital(Digital {
                        initial: false,
                        end,
                        count: edges.len() as u64,
                        edges: Box::new(edges.into_iter()),
                        gaps: Vec::new(),
                    }),
                    shaping: Shaping::default(),
                }],
                derived: Vec::new(),
                sources: vec![escapement_tickwave_format::model::Source::new(
                    SourceFormat::Other("marker".into()),
                    tb,
                )],
            },
            &{
                let mut o = escapement_tickwave_format::encode::Options::default();
                o.level = 3;
                o.block_bytes = 1 << 10;
                o
            },
        )
        .unwrap()
    }

    /// A scaled channel reads as what works it out, its zero in its operand's unit.
    #[test]
    fn a_scaled_channel_reads_as_what_works_it_out() {
        let by = |zero: (i64, i64), factor: (i64, i64)| {
            let of = |(n, d)| Exact::new(n, d).unwrap();
            let scale = Scale::new(of(factor), of(zero)).unwrap();
            scaled("VSENSE", &Derived::scale("I", "A", "VSENSE", scale))
        };
        assert_eq!(by((0, 1), (1, 100)), "VSENSE × 1/100");
        assert_eq!(by((5, 2), (-20, 1)), "(VSENSE − 5/2) × −20");
        assert_eq!(by((-3, 1000), (1, 1)), "(VSENSE + 3/1000) × 1");
    }

    #[test]
    fn info_reads_the_index_alone_and_measures_the_drift_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, m) = (
            dir.path().join("a.tickwave"),
            dir.path().join("b.tickwave"),
            dir.path().join("m.tickwave"),
        );
        // B's clock 1,000 ppm fast: A takes a stretch of +1,000 ppm to tick as B does.
        fs::write(&a, marker(1_000_000, 0.0)).unwrap();
        fs::write(&b, marker(2_000_000, 1_000.0)).unwrap();
        merge_files(
            &[a, b],
            &m,
            &merge::Settings {
                inputs: vec![merge::InputSettings::default(); 2],
                level: 3,
                block_kib: 1,
                ..merge::Settings::default()
            },
        )
        .unwrap();
        let input = Counted {
            bytes: fs::read(&m).unwrap(),
            reads: Default::default(),
        };
        let index = Index::of_file(&input.bytes).unwrap();
        let frames: Vec<std::ops::Range<u64>> = index
            .blocks
            .iter()
            .flatten()
            .map(|b| b.row.offset..b.row.offset + u64::from(b.row.length))
            .collect();
        // Whether any read so far took bytes of a block.
        let read_a_block = || {
            let reads = input.reads.lock().unwrap();
            reads
                .iter()
                .any(|r| frames.iter().any(|f| r.start < f.end && f.start < r.end))
        };
        let len = input.bytes.len() as u64;
        for json in [false, true] {
            let mut out = Vec::new();
            let head = Footer::parse_file(&input.bytes).unwrap();
            write_info(&mut out, head, len, json, &input, false).unwrap();
            let out = String::from_utf8(out).unwrap();
            assert!(!input.reads.lock().unwrap().is_empty(), "the index is read");
            assert!(!read_a_block(), "{out}");
            if !json {
                let hint = format!(
                    "drift: 2 digital channels from two or more sources may share a signal; \
                     `tickwave info --drift` measures it, decoding their {} blocks",
                    frames.len()
                );
                assert!(out.contains(&hint), "{out}");
            }
        }
        let mut out = Vec::new();
        let head = Footer::parse_file(&input.bytes).unwrap();
        write_info(&mut out, head, len, false, &input, true).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(read_a_block());
        assert!(
            out.contains("drift: M (marker, source 0) against b/M (marker, source 1): +1000.0 ± "),
            "{out}"
        );
        assert!(!out.contains("--drift"), "{out}");
        // A channel this version can't read is no candidate: its list isn't read, nor its blocks.
        let mut header = Footer::parse_file(&input.bytes).unwrap().header;
        header.channels[1].requires = vec!["frobs".into()];
        let t = input.bytes.len() - 24;
        let at = u64::from_le_bytes(input.bytes[t..t + 8].try_into().unwrap()) as usize;
        let n = u32::from_le_bytes(input.bytes[t + 8..t + 12].try_into().unwrap()) as usize;
        let payload = &input.bytes[at + 5..at + n - 8];
        let header_len = u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
        let json = serde_json::to_vec(&header).unwrap();
        let mut new = (json.len() as u32).to_le_bytes().to_vec();
        new.extend_from_slice(&payload[4..8]);
        new.extend_from_slice(&json);
        new.extend_from_slice(&payload[8 + header_len..]);
        let mut edited = input.bytes[..at].to_vec();
        escapement_tickwave_format::record::write_footer(
            &mut edited,
            0,
            &new,
            escapement_tickwave_format::header::Preamble::stating(&[], &[]),
        );
        let input = Counted {
            bytes: edited,
            reads: Default::default(),
        };
        let len = input.bytes.len() as u64;
        for drift in [false, true] {
            let mut out = Vec::new();
            let head = Footer::parse_file(&input.bytes).unwrap();
            write_info(&mut out, head, len, false, &input, drift).unwrap();
            let out = String::from_utf8(out).unwrap();
            assert!(!out.contains("drift"), "{out}");
        }
    }

    /// Three recordings of one marker, the third's clock 1,000 ppm fast, and a merge of the first and
    /// the third: each drift names its recordings by their files, and gives the `--stretch` to merge
    /// with only where the recording's number is certain, and it's `merge`'s number, from 1.
    #[test]
    fn a_drift_names_its_recordings_and_gives_the_stretch_only_where_their_order_is_certain() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        let vcd = |name: &str, period: i64| {
            let mut text = String::from(
                "$timescale 1 us $end\n$var wire 1 ! MARK $end\n$enddefinitions $end\n#0\n0!\n",
            );
            for k in 1..=200 {
                let rise = k * period;
                text += &format!("#{rise}\n1!\n#{}\n0!\n", rise + 2_000);
            }
            fs::write(path(name), text).unwrap();
            let to = path(name).with_extension("tickwave");
            let args = ["convert", "vcd"].map(std::ffi::OsStr::new);
            let (from, to) = (path(name), to);
            let all = [&args[..], &[from.as_ref(), "-o".as_ref(), to.as_ref()]].concat();
            crate::tests::cli(&all).unwrap();
            to
        };
        let files = [("x.vcd", 10_000), ("y.vcd", 10_000), ("z.vcd", 10_010)];
        let [x, y, z] = files.map(|(name, period)| vcd(name, period));
        // The drift's lines up to the periods, of a merge of `inputs`, input `n` stretched by `s`.
        let drifts =
            |inputs: &[&std::path::PathBuf], stretch: Option<(usize, &str)>| -> Vec<String> {
                let m = path("m.tickwave");
                let mut settings = merge::Settings {
                    inputs: vec![merge::InputSettings::default(); inputs.len()],
                    level: 3,
                    ..merge::Settings::default()
                };
                if let Some((n, s)) = stretch {
                    settings.inputs[n - 1].stretch = Some(s.into());
                }
                let inputs: Vec<_> = inputs.iter().map(|&p| p.clone()).collect();
                merge_files(&inputs, &m, &settings).unwrap();
                let bytes = fs::read(&m).unwrap();
                let head = Footer::parse_file(&bytes).unwrap();
                let len = bytes.len() as u64;
                let mut out = Vec::new();
                write_info(&mut out, head, len, false, &bytes, true).unwrap();
                (String::from_utf8(out).unwrap().lines())
                    .filter_map(|l| l.strip_prefix("drift: "))
                    .map(|l| l.split(';').next().unwrap().to_owned())
                    .collect()
            };
        let would = "the stretch that would make the first tick as the second does";
        assert_eq!(
            drifts(&[&x, &z], None),
            [format!(
                "MARK (x.vcd) against z/MARK (z.vcd): +1000.0 ± 0.0 ppm, {would}, \
                 `--stretch 1=+1000.0ppm` in the merge"
            )]
        );
        // Given so, the drift is gone, and there's no stretch to add.
        assert_eq!(
            drifts(&[&x, &z], Some((1, "+1000.0ppm"))),
            [format!(
                "MARK (x.vcd) against z/MARK (z.vcd): +0.0 ± 0.0 ppm, {would}"
            )]
        );
        // One stated already would be lost to the option, so it isn't given.
        assert_eq!(
            drifts(&[&x, &z], Some((1, "+500ppm"))),
            [format!(
                "MARK (x.vcd) against z/MARK (z.vcd): +499.8 ± 0.0 ppm, {would}"
            )]
        );
        // Three sources can be a merge of merges: which recording is which isn't in the file.
        assert_eq!(
            drifts(&[&x, &y, &z], None),
            [
                format!("MARK (x.vcd) against y/MARK (y.vcd): +0.0 ± 0.0 ppm, {would}"),
                format!("MARK (x.vcd) against z/MARK (z.vcd): +1000.0 ± 0.0 ppm, {would}"),
                format!("y/MARK (y.vcd) against z/MARK (z.vcd): +1000.0 ± 0.0 ppm, {would}"),
            ]
        );
        // One file's name twice: told apart by the source's number, as the lines above the drift
        // give it.
        assert_eq!(
            drifts(&[&x, &x, &z], None)[2],
            format!("x/MARK (x.vcd, source 1) against z/MARK (z.vcd): +1000.0 ± 0.0 ppm, {would}")
        );
    }

    /// The median, least and greatest of lengths below and above the counted ones, against the
    /// lengths sorted: each count of a short length is a rank, and the long ones are held.
    #[test]
    fn info_takes_the_median_of_every_block_length_counted_or_held() {
        let energy = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fixtures/energy.tickwave"
        );
        let footer = Footer::parse_file(&fs::read(energy).unwrap()).unwrap();
        let mut x = 0x2545_f491_4f6c_dd1du64;
        for n in [1usize, 2, 3, 10, 1001] {
            for long in [0u64, 1, 2, 3] {
                let mut sizes = Sizes::new(&footer);
                let mut all = Vec::new();
                for i in 0..n {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    // Every long-th length past the counted ones, the rest below them.
                    let l = if long > 0 && x % 4 < long {
                        SHORT_FRAME as u32 + (x >> 40) as u32
                    } else {
                        (x >> 48) as u32
                    };
                    sizes.block(i % 2, l);
                    all.push(l);
                }
                all.sort_unstable();
                let at = format!("{n} lengths, {long} in 4 long");
                assert_eq!(sizes.min(), all.first().copied(), "{at}");
                assert_eq!(sizes.max(), all.last().copied(), "{at}");
                assert_eq!(sizes.median(), all[n / 2], "{at}");
                assert_eq!(sizes.count(), n as u64, "{at}");
            }
        }
    }

    /// What `info` prints of `file`, as text or JSON.
    fn info_of(file: &[u8], json: bool, drift: bool) -> String {
        let input = Counted {
            bytes: file.to_vec(),
            reads: Default::default(),
        };
        let mut out = Vec::new();
        let head = Footer::parse_file(file).unwrap();
        write_info(&mut out, head, file.len() as u64, json, &input, drift).unwrap();
        String::from_utf8(out).unwrap()
    }

    /// Each channel's gaps and losses, in the text and in the JSON: none, one, several, more than
    /// the header holds, and a level or samples lost at either end. The text has the places of three
    /// gaps at most, and the JSON of all.
    #[test]
    fn info_states_each_channels_gaps_and_losses() {
        use escapement_tickwave_format::header::{
            AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, IntCoding,
        };
        use escapement_tickwave_format::model::Ratio;
        use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
        let digital = |name: &str| DeclaredChannel::new(name.into(), DeclaredKind::digital(false));
        let analog = |name: &str| {
            let coding = AnalogCoding::Int(IntCoding::new(8, false));
            let kind = DeclaredKind::analog("V".into(), Ratio::integer(10).unwrap(), coding);
            DeclaredChannel::new(name.into(), kind)
        };
        let tb = Ratio::integer(1000).unwrap();
        let names = ["whole", "once", "start", "many", "never"];
        let mut channels: Vec<_> = names.iter().map(|n| digital(n)).collect();
        channels.extend([
            analog("kept"),
            analog("paused"),
            analog("ends"),
            analog("one"),
        ]);
        let source = SourceHeader::new(SourceFormat::Other("t".into()), tb);
        let d = Declaration::new(tb, channels, vec![source]).with_overview_shift(4);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        let mut gap = |c: usize, from: i64, to: i64| {
            let level = true;
            w.gap(c, Gap { from, to, level }).unwrap();
        };
        gap(1, 100, 350);
        gap(2, 0, 4000);
        gap(2, 4100, 9900);
        for k in 0..70 {
            gap(3, 100 * k + 10, 100 * k + 20);
        }
        // Four of 40 samples: whole; paused at 20 with none lost; 10 lost before the first, 5 at a
        // break and 30 after the last; and one lost at a break.
        for (c, before, at_break) in [
            (5, 0, None),
            (6, 0, Some(0)),
            (7, 10, Some(5)),
            (8, 0, Some(1)),
        ] {
            w.run(c, 1000, before).unwrap();
            for i in 0..40u64 {
                if let Some(lost) = at_break.filter(|_| i == 20) {
                    w.run(c, 3000, lost).unwrap();
                }
                w.sample(c, i).unwrap();
            }
        }
        let mut file = w.take_output();
        let mut finish = Finish::default();
        finish.lost_after = [(7, 30)].into();
        let ends = [10_000, 10_000, 10_000, 10_000, 0];
        file.extend(w.finish(10_000, &ends, finish).unwrap().tail);
        for drift in [false, true] {
            let out = info_of(&file, false, drift);
            let line = |name: &str| {
                let of = |l: &&str| l.trim_start().starts_with(&format!("{name} "));
                out.lines().find(of).unwrap().trim().to_owned()
            };
            let known = "known to 10.000 s";
            for (name, says) in [
                ("whole", format!("0 edges, starts 0, {known} (")),
                (
                    "once",
                    format!("starts 0, {known} but for 1 gap of 0.250 s: 100..350 ("),
                ),
                (
                    "start",
                    format!(
                        "starts unknown, {known} but for 2 gaps, 9.800 s in all: 0..4000, 4100..9900 ("
                    ),
                ),
                (
                    "many",
                    format!("starts 0, {known} but for 70 gaps, 0.700 s in all ("),
                ),
                ("never", "starts unknown, known to 0.000 s (".to_owned()),
                ("kept", "40 samples in V, unsigned".to_owned()),
                ("paused", "40 samples in V, 1 break, unsigned".to_owned()),
                (
                    "ends",
                    "1 break, 45 samples lost (10 before the first, 5 at breaks, 30 after the \
                     last), unsigned"
                        .to_owned(),
                ),
                ("one", "1 break, 1 sample lost, unsigned".to_owned()),
            ] {
                assert!(line(name).contains(&says), "{}", line(name));
            }
        }
        let json: serde_json::Value = serde_json::from_str(&info_of(&file, true, false)).unwrap();
        let digital = |ticks: u64, places: &[[i64; 2]]| serde_json::json!({"gaps": places.len(), "unknown_ticks": ticks, "places": places});
        let many: Vec<[i64; 2]> = (0..70).map(|k| [100 * k + 10, 100 * k + 20]).collect();
        let analog =
            |breaks: u64, lost: u64| serde_json::json!({"breaks": breaks, "lost_samples": lost});
        assert_eq!(
            json["losses"],
            serde_json::json!([
                digital(0, &[]),
                digital(250, &[[100, 350]]),
                digital(9800, &[[0, 4000], [4100, 9900]]),
                digital(700, &many),
                digital(0, &[]),
                analog(0, 0),
                analog(1, 0),
                analog(1, 45),
                analog(1, 1),
            ])
        );
    }

    /// More breaks than the header holds, each stating the most samples lost that one may: their
    /// sum is past a u64.
    #[test]
    fn the_samples_lost_at_crafted_breaks_are_counted_without_overflow() {
        let b = Break {
            index: 1,
            tick: 0,
            phase: 0,
            lost: (1 << 53) - 1,
        };
        let said = losses(&vec![b; 2049], 1, 0);
        assert_eq!(
            said,
            ", 2049 breaks, 18446744073709551615 samples lost (1 before the first, \
             18446744073709551615 at breaks)"
        );
    }

    /// `info` on the revision: a channel's phase, a channel this version can't read and the
    /// derived channel over it, each named as such and why, and the annotation parts. Its JSON
    /// keeps the keys the bench tools read.
    #[test]
    fn info_states_a_phase_an_unavailable_channel_and_the_annotation_parts() {
        use escapement_tickwave_format::header::{
            AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Derived, Exact, IntCoding,
        };
        use escapement_tickwave_format::model::Ratio;
        use escapement_tickwave_format::writer::{Bundle, Finish, WriteOptions, Writer};
        let analog = |name: &str, phase| {
            DeclaredChannel::new(
                name.into(),
                DeclaredKind::analog(
                    "V".into(),
                    Ratio::integer(1).unwrap(),
                    AnalogCoding::Int(IntCoding::new(16, false).with_scale(Exact::new(1, 1000))),
                )
                .with_phase(phase),
            )
            .with_source_name(name.to_lowercase())
        };
        let tb = Ratio::integer(1000).unwrap();
        let d = Declaration::new(
            tb,
            vec![analog("V", Ratio::new(1, 3)), analog("I", Ratio::new(1, 3))],
            vec![SourceHeader::new(SourceFormat::Other("t".into()), tb)],
        )
        .with_derived(vec![Derived::multiply("P", "W", "I", "V")])
        .with_overview_shift(4);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        for c in 0..2 {
            w.run(c, 0, 0).unwrap();
        }
        for i in 0..10u64 {
            w.sample(0, i).unwrap();
            w.sample(1, i + 1).unwrap();
        }
        let serde_json::Value::Object(m) = serde_json::json!({"id": "m", "start": 4}) else {
            unreachable!()
        };
        w.annotation("verge", m).unwrap();
        let mut file = w.take_output();
        let finish = Finish::default().with_bundle(Some(Bundle::generated("rec".into())));
        file.extend(w.finish(20, &[], finish).unwrap().tail);
        let mut header = Footer::parse_file(&file).unwrap().header;
        header.channels[1].requires = vec!["frobs".into()];
        // The footer's header replaced, its top index and strips kept.
        let t = file.len() - 24;
        let at = u64::from_le_bytes(file[t..t + 8].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(file[t + 8..t + 12].try_into().unwrap()) as usize;
        let payload = &file[at + 5..at + len - 8];
        let header_len = u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
        let json = serde_json::to_vec(&header).unwrap();
        let mut new = (json.len() as u32).to_le_bytes().to_vec();
        new.extend_from_slice(&payload[4..8]);
        new.extend_from_slice(&json);
        new.extend_from_slice(&payload[8 + header_len..]);
        let mut edited = file[..at].to_vec();
        escapement_tickwave_format::record::write_footer(
            &mut edited,
            0,
            &new,
            escapement_tickwave_format::header::Preamble::stating(&[], &[]),
        );

        let input = Counted {
            bytes: edited,
            reads: Default::default(),
        };
        let len = input.bytes.len() as u64;
        let mut out = Vec::new();
        let head = Footer::parse_file(&input.bytes).unwrap();
        write_info(&mut out, head, len, false, &input, false).unwrap();
        let out = String::from_utf8(out).unwrap();
        let line = |name: &str| {
            out.lines()
                .find(|l| l.trim_start().starts_with(&format!("{name} ")))
                .unwrap_or_else(|| panic!("{name}: {out}"))
                .to_owned()
        };
        assert!(
            line("V").contains(", 1/3 of a tick past its grid's whole ticks"),
            "{out}"
        );
        assert!(!line("V").contains("unavailable"), "{out}");
        assert!(
            line("I").contains("; channel I is unavailable to this reader"),
            "{out}"
        );
        assert!(
            line("P").contains("; channel P is unavailable to this reader"),
            "{out}"
        );
        assert!(out.contains("\n  1 annotation part\n"), "{out}");
        assert!(out.contains("bundled rec.verge.jsonl, 2 lines"), "{out}");
        let mut out = Vec::new();
        let head = Footer::parse_file(&input.bytes).unwrap();
        write_info(&mut out, head, len, true, &input, false).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out).unwrap();
        let h = &v["header"];
        assert!(
            h["timebase"].is_array() && h["content_id"].is_string(),
            "{v}"
        );
        let s = &h["sources"][0];
        assert!(s["timebase"].is_array() && s.get("origin").is_some(), "{s}");
        let c = &h["channels"][0];
        assert!(c["name"].is_string() && c["source"].is_number(), "{c}");
    }

    /// `info` on channels this version can't read: one of a kind it doesn't know, and one whose
    /// row states more than a block may decode, which a later version may allow. Each is named
    /// as such, and nothing of its index is read, a page at a time or whole.
    #[test]
    fn info_reads_nothing_of_an_unavailable_channels_index() {
        use escapement_tickwave_format::header::{
            AnalogCoding, BlockRow, Declaration, DeclaredChannel, DeclaredKind,
        };
        use escapement_tickwave_format::model::Ratio;
        use escapement_tickwave_format::record::{self, Kind};
        use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
        let channel = |name: &str, data| {
            DeclaredChannel::new(name.into(), data).with_source_name(name.to_lowercase())
        };
        let analog =
            DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), AnalogCoding::F32);
        let tb = Ratio::integer(1000).unwrap();
        let d = Declaration::new(
            tb,
            vec![
                channel("V", analog.clone()),
                channel("I", analog),
                channel("D", DeclaredKind::digital(false)),
            ],
            vec![SourceHeader::new(SourceFormat::Other("t".into()), tb)],
        )
        .with_overview_shift(4);
        let mut w = Writer::new(d, WriteOptions::default()).unwrap();
        for c in 0..2 {
            w.run(c, 0, 0).unwrap();
        }
        for i in 0..10 {
            w.sample(0, i as f32).unwrap();
            w.sample(1, i as f32).unwrap();
        }
        w.edge(2, 3).unwrap();
        let mut file = w.take_output();
        file.extend(w.finish(20, &[20], Finish::default()).unwrap().tail);
        // I's first row says its block decodes to 8 MiB.
        let footer = Footer::parse_file(&file).unwrap();
        let entry = footer.channels[1].blocks.as_ref().unwrap().levels[0][0];
        let (at, len) = (entry.offset as usize, entry.length as usize);
        let payload = file[at + 5..at + len - 8].to_vec();
        let head = escapement_tickwave_format::index::PAGE_HEAD;
        let mut edited = payload[..head].to_vec();
        for r in payload[head..].as_chunks::<{ BlockRow::SIZE }>().0 {
            let mut row = BlockRow::parse(r);
            row.decoded_length = 8 << 20;
            row.write(&mut edited);
        }
        let mut page = Vec::new();
        record::write(&mut page, Kind::IndexPage, &[&edited]);
        file[at..at + len].copy_from_slice(&page);
        let pages: Vec<u64> = [1, 2]
            .iter()
            .flat_map(|&o| {
                let ch = &footer.channels[o];
                ch.blocks
                    .iter()
                    .chain(ch.levels.iter().map(|(_, t)| t))
                    .flat_map(|t| t.levels[0].iter().map(|e| e.offset))
                    .collect::<Vec<_>>()
            })
            .collect();
        // I requires a feature that allows it; D is of a kind this version doesn't know.
        let mut header: serde_json::Value = serde_json::to_value(&footer.header).unwrap();
        header["channels"][1]["requires"] = serde_json::json!(["big-blocks"]);
        header["channels"][2]["kind"] = "events".into();
        let t = file.len() - 24;
        let at = u64::from_le_bytes(file[t..t + 8].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(file[t + 8..t + 12].try_into().unwrap()) as usize;
        let payload = &file[at + 5..at + len - 8];
        let header_len = u32::from_le_bytes(payload[..4].try_into().unwrap()) as usize;
        let json = serde_json::to_vec(&header).unwrap();
        let mut new = (json.len() as u32).to_le_bytes().to_vec();
        new.extend_from_slice(&payload[4..8]);
        new.extend_from_slice(&json);
        new.extend_from_slice(&payload[8 + header_len..]);
        let mut edited = file[..at].to_vec();
        record::write_footer(
            &mut edited,
            0,
            &new,
            escapement_tickwave_format::header::Preamble::stating(&[], &[]),
        );
        let input = Counted {
            bytes: edited,
            reads: Default::default(),
        };
        let len = input.bytes.len() as u64;
        for drift in [false, true] {
            input.reads.lock().unwrap().clear();
            let mut out = Vec::new();
            let head = Footer::parse_file(&input.bytes).unwrap();
            write_info(&mut out, head, len, false, &input, drift).unwrap();
            let out = String::from_utf8(out).unwrap();
            let line = |name: &str| {
                out.lines()
                    .find(|l| l.trim_start().starts_with(&format!("{name} ")))
                    .unwrap_or_else(|| panic!("{name}: {out}"))
                    .to_owned()
            };
            assert!(
                line("I").contains("; channel I is unavailable to this reader"),
                "{out}"
            );
            assert!(
                line("D").contains(
                    "events (d); channel D is unavailable to this reader: it is of kind events"
                ),
                "{out}"
            );
            let reads = input.reads.lock().unwrap();
            assert!(
                !reads.iter().any(|r| pages.contains(&r.start)),
                "drift {drift}: an unavailable channel's index page was read"
            );
        }
    }

    /// A channel's 70,000 blocks, in 18 pages under a directory, and its overview level's rows
    /// in two pages: `info` counts them a page at a time as the whole index gives them.
    #[test]
    fn info_counts_an_index_a_page_at_a_time_as_the_whole_index_gives_it() {
        use escapement_tickwave_format::header::{Declaration, DeclaredChannel, DeclaredKind};
        use escapement_tickwave_format::model::Ratio;
        use escapement_tickwave_format::writer::{Finish, Writer};
        let timebase = Ratio::integer(1_000_000_000).unwrap();
        let digital = |name: &str, shift| {
            DeclaredChannel::new(name.into(), DeclaredKind::digital(false))
                .with_overview_shift(shift)
        };
        let d = Declaration::new(
            timebase,
            vec![digital("D", None), digital("L", Some(0))],
            vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
        )
        .with_overview_shift(40);
        let options = WriteOptions::default()
            .with_block_bytes(1)
            .with_promise_with_items(true)
            .with_level(1);
        let mut w = Writer::new(d, options).unwrap();
        let mut file = w.take_output();
        // D's edges a block each; L's one in each 4,096-tick overview block, each in another
        // place, so its 4,100 rows are all apart.
        let mut edges: Vec<(i64, usize)> = (0..70_000i64).map(|k| (10 * k, 0)).collect();
        edges.extend((0..4_100i64).map(|k| (k * 4096 + 1 + (k * 37) % 4000, 1)));
        edges.sort();
        for (t, c) in edges {
            w.edge(c, t).unwrap();
            file.extend(w.take_output());
        }
        let length = 4_101 * 4096;
        file.extend(
            &w.finish(length, &[length, length], Finish::default())
                .unwrap()
                .tail,
        );
        let len = file.len() as u64;
        let info = |drift: bool, json: bool| {
            let mut out = Vec::new();
            let head = Footer::parse_file(&file).unwrap();
            write_info(&mut out, head, len, json, &file, drift).unwrap();
            String::from_utf8(out).unwrap()
        };
        let report =
            |drift| -> serde_json::Value { serde_json::from_str(&info(drift, true)).unwrap() };
        let (paged, whole) = (report(false), report(true));
        assert_eq!(paged["block_bytes"], whole["block_bytes"]);
        assert_eq!(paged["overview_block_bytes"], whole["overview_block_bytes"]);
        // At shifts 0, 4, 8 and 12, the last of 2^0's 4,101 blocks holding no edge.
        assert_eq!(whole["overview_block_bytes"]["count"], 4_101 + 257 + 17 + 2);
        let lines = |text: String| -> Vec<String> {
            text.lines()
                .filter(|l| l.contains("blocks"))
                .map(str::to_owned)
                .collect()
        };
        let text = lines(info(false, false));
        assert!(text.iter().any(|l| l.contains("74101 blocks")), "{text:?}");
        assert_eq!(text, lines(info(true, false)));
    }
}
