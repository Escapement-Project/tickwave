//! A stretch of one recording, written as a recording of its own: a merge of that one alone, cut.
//! The merge's rules place its channels and generated annotations. What a merge leaves behind, since
//! it is one input's, comes along here: the hand-written file is edited in place, each of its notes
//! moved with the edges it marks and those outside the stretch left out, and its decoders, roles,
//! overlays and persistence views stay.
//!
//! A decoded item is cited by its source's tick, which a cut doesn't move, so a citation of one in
//! the stretch still names it. Start reading at `trim`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::Range;

use escapement_tickwave_format::annotations::{self, Analysis, Citation, Included, exact_ticks};
use escapement_tickwave_format::bundle::{Tail, bundled_tail};
use escapement_tickwave_format::decode::{DecodeError, FIRST_READ, Footer};
use escapement_tickwave_format::header::{ContentId, Header};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{bundled_head, generator_file_name};
use toml_edit::{Array, DocumentMut, Item, Table, Value};

use super::{
    Annotations, Error, Input, Layout, Map, Note, Place, Places, Plan, Settings, carried, options,
    plan, written,
};
use crate::convert::Progress;

/// Where `trim` writes: a file, or bytes in memory. Bundling the sidecar replaces the end of what
/// was written before it.
pub trait Output: Read + Write + Seek {
    /// Takes away what lies past `size`.
    fn cut_to(&mut self, size: u64) -> io::Result<()>;
}

impl Output for fs::File {
    fn cut_to(&mut self, size: u64) -> io::Result<()> {
        self.set_len(size)
    }
}

impl Output for io::Cursor<Vec<u8>> {
    fn cut_to(&mut self, size: u64) -> io::Result<()> {
        self.get_mut().truncate(size as usize);
        Ok(())
    }
}

/// What `trim` wrote.
pub struct Trimmed {
    pub header: Header,
    /// How many of its annotations came along, and how many are outside the stretch.
    pub kept: usize,
    pub outside: usize,
    /// What else of the sidecar didn't come along, and why.
    pub notes: Vec<Note>,
}

/// Writes the ticks `stretch` of the recording `open` gives into `out`, which is empty, with what of
/// its sidecar lies there bundled in it. `name` is what the file is to be called. `open` is called
/// twice where the stretch cuts a digital channel. As in `merge`, `progress` may stop it, and `out`
/// then holds nothing to keep.
pub fn trim<F: Output>(
    open: &dyn Fn() -> Result<Input, Error>,
    stretch: Range<i64>,
    name: &str,
    progress: &dyn Progress,
    out: &mut F,
) -> Result<Trimmed, Error> {
    let input = open()?;
    let stem = name.strip_suffix(".tickwave").unwrap_or(name).to_owned();
    let settings = Settings {
        keep_all: (
            Some(stretch.start.to_string()),
            Some(stretch.end.to_string()),
        ),
        title: input.header.title.clone(),
        meta: input.header.meta.clone(),
        stem,
        ..Settings::default()
    };
    let inputs = vec![input];
    let Plan {
        mut layout,
        derived,
        mut notes,
        ..
    } = plan(&inputs, &settings).map_err(|e| match e {
        Error::Outside { name, .. } => Error::NothingThere { name },
        e => e,
    })?;
    let (annotations, ..) = carried(&inputs, &layout, &derived, &mut notes)?;
    let (mut kept, mut outside) = (0, 0);
    notes.retain(|n| {
        match n {
            // These come along after all.
            Note::HandWrittenLeftOut { .. } | Note::TablesLeftOut { .. } => {}
            Note::AnnotationsCarried { count, .. } => kept += count,
            Note::AnnotationsLeftOut { count, .. } => outside += count,
            _ => return true,
        }
        false
    });
    let places = Places::of((0, &inputs[0]), &layout, &derived)?;
    let sidecar = Sidecar::of(&inputs[0], &layout, &places, annotations);
    let open = || Ok(vec![open()?]);
    let made = options(&settings, "trim");
    let header = written(&open, inputs, &mut layout, made, progress, out)?;
    if let Some(sidecar) = sidecar {
        kept += sidecar.kept;
        outside += sidecar.outside;
        let files = sidecar.files(name, &settings.stem, header.content_id);
        bundle(out, files, settings.level)?;
    }
    Ok(Trimmed {
        header,
        kept,
        outside,
        notes,
    })
}

/// A recording's sidecar as the recording of a stretch of it has it, but for that one's id.
pub(super) struct Sidecar {
    hand: DocumentMut,
    /// Each generator's name, its file's first line's keys, and the lines of its annotations.
    generators: Vec<(String, Map, String)>,
    kept: usize,
    outside: usize,
}

impl Sidecar {
    /// None where `input` has no sidecar, or one that was made for another recording.
    fn of(
        input: &Input,
        layout: &Layout,
        places: &Places<'_>,
        annotations: Annotations,
    ) -> Option<Self> {
        let Parts { text, generated } = Parts::of(input)?;
        // A file with no line left still declares its roles, which a note may paint with.
        let mut generators = generators(input, text, &generated, false);
        let mut ids = BTreeSet::new();
        for (source, line) in annotations {
            if let Some(id) = line.get("id").and_then(|id| id.as_str()) {
                ids.insert(format!("{source}/{id}"));
            }
            if let Some((.., lines)) = generators.iter_mut().find(|(name, ..)| *name == source) {
                *lines += &serde_json::to_string(&line).expect("a map serialises");
                lines.push('\n');
            }
        }
        let mut hand = Hand {
            analyses: annotations::analyses(text, &generated, &input.header).0,
            input,
            layout,
            places,
            generated: ids,
            timebase: (input.header.timebase, layout.timebase),
        };
        // One that doesn't read is left out, as `carried` has noted.
        let mut doc: DocumentMut = text.parse().unwrap_or_default();
        let (kept, outside) = hand.moved(&mut doc);
        Some(Self {
            hand: doc,
            generators,
            kept,
            outside,
        })
    }

    /// The sidecar of `input` as it is, but for the recording it names.
    pub(super) fn whole(input: &Input) -> Result<Option<Self>, Error> {
        let Some(Parts { text, generated }) = Parts::of(input) else {
            return Ok(None);
        };
        Ok(Some(Self {
            hand: (text.parse())
                .map_err(|e: toml_edit::TomlError| Error::Sidecar(e.to_string()))?,
            generators: generators(input, text, &generated, true),
            kept: 0,
            outside: 0,
        }))
    }

    /// Its files for the recording `id`, called `name`.
    pub(super) fn files(
        mut self,
        name: &str,
        stem: &str,
        id: ContentId,
    ) -> BTreeMap<String, String> {
        let hand = self.hand.as_table_mut();
        if !hand.contains_key("format") {
            put(hand, "format", "tickwave-annotations/1".into());
        }
        if hand.contains_key("recording") {
            put(hand, "recording", name.into());
        }
        put(hand, "recording_id", id.to_string().into());
        let mut files = BTreeMap::new();
        let mut include = Array::new();
        for (source, head, lines) in self.generators {
            let file = generator_file_name(stem, &source);
            let head = bundled_head(&source, id, Some(&head), &[]);
            include.push(file.as_str());
            files.insert(file, format!("{head}\n{lines}"));
        }
        match include.is_empty() {
            true => _ = hand.remove("include"),
            false => put(hand, "include", include.into()),
        }
        files.insert(format!("{stem}.annotations.toml"), self.hand.to_string());
        files
    }
}

/// A recording's sidecar as it came: its hand-written file's text, and its other files.
struct Parts<'a> {
    text: &'a str,
    generated: Vec<Included<'a>>,
}

impl<'a> Parts<'a> {
    /// None where `input` has none, or one that was made for another recording.
    fn of(input: &'a Input) -> Option<Self> {
        let files = input.bundled.as_ref()?;
        let named = annotations::hand_written(files.keys().map(String::as_str)).ok();
        let text = named.map_or("", |name| files[name].as_str());
        if annotations::hand_keys(text).is_some_and(|keys| !names(input, &keys)) {
            return None;
        }
        let generated = (files.iter())
            .filter(|(name, _)| Some(name.as_str()) != named)
            .map(|(name, text)| Included { name, text })
            .collect();
        Some(Self { text, generated })
    }
}

/// Whether a sidecar's file with `keys` is for the recording `input`.
fn names(input: &Input, keys: &Map) -> bool {
    let own = input.header.content_id.to_string();
    (keys.get("recording_id")).is_none_or(|id| *id == *own)
}

/// The generators' files that the hand-written file `text` includes of `generated`, in that order, as
/// `Sidecar` has them: `whole`, or with no line but the first.
fn generators(
    input: &Input,
    text: &str,
    generated: &[Included<'_>],
    whole: bool,
) -> Vec<(String, Map, String)> {
    let include = annotations::include_order(text).unwrap_or_default();
    (annotations::in_include_order(&include, generated).iter())
        .filter_map(|f| {
            let head = annotations::generator_head_keys(f.text).filter(|h| names(input, h))?;
            let source = annotations::generator_source(f.text)?;
            let lines = f.text.split_once('\n').filter(|_| whole);
            Some((
                source,
                head,
                lines.map_or("", |(_, lines)| lines).to_owned(),
            ))
        })
        .collect()
}

/// `value` as `key` of `table`, in the place of what it holds, with the space and comment around
/// that.
fn put(table: &mut Table, key: &str, mut value: Value) {
    if let Some(old) = table.get(key).and_then(Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    // Of a table that has the key, this leaves its place and its comments.
    table.insert(key, Item::Value(value));
}

/// What a recording's hand-written file is moved by.
struct Hand<'a> {
    input: &'a Input,
    layout: &'a Layout,
    places: &'a Places<'a>,
    analyses: Vec<Analysis>,
    /// The generated annotations that came along, by their full ids.
    generated: BTreeSet<String>,
    /// The recording's own and the new one's.
    timebase: (Ratio, Ratio),
}

impl Hand<'_> {
    /// Moves what `file` holds of the recording's axis, and takes out what isn't in the stretch: how
    /// many of its annotations stay, and how many went.
    fn moved(&mut self, file: &mut Table) -> (usize, usize) {
        // The file opened on a stretch of the whole recording. The new one is a stretch already.
        if let Some(view) = file.get_mut("view").and_then(Item::as_table_like_mut) {
            view.remove("start");
            view.remove("end");
            if view.is_empty() {
                file.remove("view");
            }
        }
        let (mut kept, mut outside) = (0, 0);
        let mut gone = BTreeSet::new();
        tables(file, "annotation", |table| {
            let stays = self.annotation(table);
            if stays {
                kept += 1;
            } else {
                outside += 1;
                gone.extend(text(table, "id").map(str::to_owned));
            }
            stays
        });
        tables(file, "persistence", |table| {
            let Some(span) = text(table, "span").map(str::to_owned) else {
                return true;
            };
            if let Some(id) = span.strip_prefix('@') {
                return !gone.contains(id);
            }
            let Some((from, to)) = span.split_once("..") else {
                return true;
            };
            let tick = |text| exact_ticks(text, self.timebase.0).ok()?.rounded();
            let (Some(from), Some(to)) = (tick(from), tick(to)) else {
                return true;
            };
            let time = |tick| time_text(tick, self.timebase.1);
            match self.places.at([].into_iter(), None, (from, Some(to))) {
                Place::At(from, Some(to)) => {
                    // Without a span, it's taken from all there is.
                    match (time(from), time(to)) {
                        (Some(from), Some(to)) => {
                            put(table, "span", format!("{from}..{to}").into())
                        }
                        _ => _ = table.remove("span"),
                    }
                    true
                }
                _ => false,
            }
        });
        (kept, outside)
    }

    /// Moves the annotation `table`. Whether any of it is in the stretch.
    fn annotation(&self, table: &mut Table) -> bool {
        if let Some(named) = text(table, "ref") {
            return self.named(named);
        }
        let (own, new) = self.timebase;
        let time = |key| tick(table.get(key)?, own);
        // Without a start it can read, the file's own problem stays as it is.
        let Some(start) = time("start") else {
            return true;
        };
        let end = time("end");
        let channels = (table.get("channels").and_then(Item::as_array).into_iter())
            .flatten()
            .filter_map(Value::as_str);
        let measure = (table.get("measure").and_then(Item::as_table_like))
            .and_then(|m| m.get("channel")?.as_str());
        let Place::At(start, end) = self.places.at(channels, measure, (start, end)) else {
            return false;
        };
        set_time(table, "start", start, new);
        if let Some(end) = end {
            set_time(table, "end", end, new);
        }
        true
    }

    /// Whether what a `ref` names came along: a generated annotation, or a decoded item, by the tick
    /// it's anchored at.
    fn named(&self, named: &str) -> bool {
        let Some(cited) = (Citation::parse(named).ok())
            .filter(|c| self.analyses.iter().any(|a| a.id == c.analysis))
        else {
            return self.generated.contains(named);
        };
        let channels = &self.input.recording.channels;
        let read = self.wire(cited.analysis);
        let read = read.and_then(|name| {
            (self.layout.channels.iter()).find(|c| channels[c.channel].name == name)
        });
        read.is_some_and(|c| (c.from..c.to).contains(&cited.anchor))
    }

    /// A channel that analysis `id` reads, by itself or through the analyses it reads.
    fn wire(&self, id: &str) -> Option<&str> {
        let mut at = id;
        // The tables that read hold no cycle.
        loop {
            let a = self.analyses.iter().find(|a| a.id == at)?;
            match a.inputs.values().next()? {
                annotations::Input::Channel(name) => return Some(name),
                annotations::Input::Analysis { analysis } => at = analysis,
            }
        }
    }
}

/// `f` of each table of the list `key`, and out of `file` with those it's false for.
fn tables(file: &mut Table, key: &str, mut f: impl FnMut(&mut Table) -> bool) {
    let Some(item) = file.get_mut(key) else {
        return;
    };
    if item.is_array() {
        // `key = [{ … }]` is the same list.
        *item = match std::mem::take(item).into_array_of_tables() {
            Ok(list) => Item::ArrayOfTables(list),
            Err(item) => item,
        };
    }
    let Some(list) = item.as_array_of_tables_mut() else {
        return;
    };
    let stay: Vec<bool> = list.iter_mut().map(&mut f).collect();
    for (at, _) in stay.iter().enumerate().rev().filter(|(_, stays)| !**stays) {
        list.remove(at);
    }
    if list.is_empty() {
        file.remove(key);
    }
}

fn text<'a>(table: &'a Table, key: &str) -> Option<&'a str> {
    table.get(key)?.as_str()
}

/// The time `item` is at `timebase`.
fn tick(item: &Item, timebase: Ratio) -> Option<i64> {
    match item.as_str() {
        Some(text) => exact_ticks(text, timebase).ok()?.rounded(),
        None => item.as_integer(),
    }
}

/// `tick` as `key` of `table`: in ticks where it was, or where no decimal says it.
fn set_time(table: &mut Table, key: &str, tick: i64, timebase: Ratio) {
    let time = text(table, key).and_then(|_| time_text(tick, timebase));
    put(
        table,
        key,
        time.map_or_else(|| tick.into(), |text| text.into()),
    );
}

/// `tick`, from 0 up, as a decimal in the largest unit it fills, with no more places than read back
/// as the same tick; None where 15 are too few.
fn time_text(tick: i64, timebase: Ratio) -> Option<String> {
    if tick == 0 {
        return Some("0 s".into());
    }
    let units = [("s", 0), ("ms", 3), ("us", 6), ("ns", 9), ("ps", 12)];
    let (num, den) = (i128::from(timebase.num()), i128::from(timebase.den()));
    let seconds = i128::from(tick) * den;
    let fills = |&&(_, power): &&(_, u32)| {
        let of_unit = seconds.checked_mul(10i128.pow(power));
        of_unit.is_none_or(|n| n >= num)
    };
    let (unit, power) = units.iter().find(fills).unwrap_or(&units[4]);
    (0..=15).find_map(|places| {
        let scale = 10i128.checked_pow(power + places)?;
        let scaled = seconds.checked_mul(scale)?.checked_mul(2)?;
        let n = (scaled + num) / (2 * num);
        let (whole, part) = (n / 10i128.pow(places), n % 10i128.pow(places));
        let text = match places {
            0 => format!("{whole} {unit}"),
            _ => format!("{whole}.{part:0width$} {unit}", width = places as usize),
        };
        let back = exact_ticks(&text, timebase).ok()?.rounded();
        (back == Some(tick)).then_some(text)
    })
}

/// Bundles `files` in the recording `file` holds, which bundles nothing yet.
pub(super) fn bundle(
    file: &mut impl Output,
    files: BTreeMap<String, String>,
    level: i32,
) -> Result<(), Error> {
    let io = |e| Error::Io("the new recording".into(), e);
    let size = file.seek(SeekFrom::End(0)).map_err(io)?;
    let from = size.saturating_sub(FIRST_READ as u64);
    let footer = match Footer::parse(&read(file, from, size - from)?, size) {
        Err(DecodeError::NeedFrom(at)) => Footer::parse(&read(file, at, size - at)?, size),
        footer => footer,
    };
    let footer = footer.map_err(crate::recording::Error::from)?;
    let trailer = &footer.trailer;
    let record = read(file, trailer.footer_offset, u64::from(trailer.footer_len))?;
    let tail = bundled_tail(&record, &footer, files, level, |at, length| {
        read(file, at, u64::from(length)).map_err(|e| DecodeError::Corrupt(e.to_string()))
    });
    let tail = tail.map_err(crate::recording::Error::from)?;
    let Tail::Append { keep, tail } = tail else {
        unreachable!("a file with no annotations has no parts among its data");
    };
    file.cut_to(keep).map_err(io)?;
    file.seek(SeekFrom::Start(keep)).map_err(io)?;
    file.write_all(&tail).map_err(io)
}

fn read(file: &mut impl Output, at: u64, length: u64) -> Result<Vec<u8>, Error> {
    let mut bytes = vec![0; length as usize];
    let sought = file.seek(SeekFrom::Start(at));
    let read = sought.and_then(|_| file.read_exact(&mut bytes));
    read.map_err(|e| Error::Io("the new recording".into(), e))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each reads back as its tick, at rates whose ticks no decimal says exactly too, and in no more
    /// places than that takes.
    #[test]
    fn a_time_reads_back_as_the_tick_it_was_written_for() {
        let mut rng = fastrand::Rng::with_seed(28);
        let rates = [
            (1, 1),
            (1_000_000_000, 1),
            (96_000_000, 1),
            (100_000_000, 3),
            (8_000_000_000_000, 1),
        ];
        for (num, den) in rates {
            let timebase = Ratio::new(num, den).unwrap();
            for _ in 0..2_000 {
                let bits = rng.u32(1..53);
                let tick = rng.i64(0..1 << bits);
                let text = time_text(tick, timebase).unwrap();
                let reads = |text: &str| exact_ticks(text, timebase).unwrap().rounded();
                assert_eq!(reads(&text), Some(tick), "{text}");
                if let Some((whole, part)) = text.split_once('.') {
                    let (part, unit) = part.split_once(' ').unwrap();
                    let shorter = format!("{whole}.{} {unit}", &part[..part.len() - 1]);
                    let shorter = shorter.replace(". ", " ");
                    assert_ne!(reads(&shorter), Some(tick), "{text}");
                }
            }
        }
        let ns = Ratio::integer(1_000_000_000).unwrap();
        for (tick, text) in [
            (0, "0 s"),
            (1, "1 ns"),
            (1_500, "1.5 us"),
            (2_000_000, "2 ms"),
        ] {
            assert_eq!(time_text(tick, ns).as_deref(), Some(text));
        }
    }
}
