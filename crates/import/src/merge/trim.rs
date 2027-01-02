//! A stretch of one recording, written as a recording of its own: a merge of that one alone, cut.
//! The merge's rules place its channels and annotations. As its sidecar goes on being of one
//! recording, the hand-written file is edited in place: its notes move with the edges they mark, those
//! outside the stretch go, and all else that it says stays as it stands.
//!
//! A decoded item is cited by its source's tick, which a cut doesn't move, so a citation of one in
//! the stretch still names it. Start reading at `trim`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::Range;

use escapement_tickwave_format::annotations::{self, Analysis, Included, exact_ticks};
use escapement_tickwave_format::bundle::{Tail, bundled_tail_on};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{ContentId, Header};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Threads, bundled_head, generator_file_name};
use escapement_tickwave_words::Marked;
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value};

use super::along::own::{Own, Program};
use super::along::{Left, Map, UNNAMED};
use super::{Error, Input, Layout, Note, Place, Plan, Settings, halt, options, plan, written};
use crate::convert::{Pass, Progress, Step};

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
    let own = Own::of((0, &inputs[0]), &layout, &derived, &mut notes)?;
    let sidecar = own.map(|own| Sidecar::of(own, &layout, &mut notes));
    let open = || Ok(vec![open()?]);
    let made = options(&settings, "trim");
    let header = written(&open, inputs, &mut layout, made, progress, out)?;
    let (mut kept, mut outside) = (0, 0);
    if let Some(sidecar) = sidecar {
        (kept, outside) = (sidecar.kept, sidecar.outside);
        let files = sidecar.files(name, &settings.stem, header.content_id);
        bundle(out, files, settings.level, progress)?;
    }
    Ok(Trimmed {
        header,
        kept,
        outside,
        notes,
    })
}

/// A sidecar as a recording made from others has it, but for that one's id.
pub(super) struct Sidecar {
    pub hand: DocumentMut,
    /// The hand-written file's lines all end in CRLF, which a parsed document writes as LF.
    pub crlf: bool,
    /// Each generator's name, its file's first line's keys, and the lines of its annotations.
    pub generators: Vec<(String, Map, String)>,
    /// How many of a trimmed one's annotations came along, and how many are outside the stretch.
    pub kept: usize,
    pub outside: usize,
}

impl Sidecar {
    /// `own`'s. A program's file with no line left still declares its roles, which a note may paint
    /// with.
    fn of(mut own: Own<'_>, layout: &Layout, notes: &mut Vec<Note>) -> Self {
        let mut left = Left::default();
        let programs = own.generated(&mut left, notes);
        notes.extend((programs.iter()).filter_map(|p| p.says(1, &own.input.stem)));
        let lines: usize = programs.iter().map(|p| p.lines.len()).sum();
        // One that doesn't read is left out, as `Own` has noted.
        let mut doc: DocumentMut = own.hand.parse().unwrap_or_default();
        let hand = Hand::of(&own, &own.hand, layout.timebase);
        if !hand.opens(&mut doc) {
            notes.push(Note::OpensWhole);
        }
        let (kept, outside) = hand.moved(&mut doc);
        Self {
            hand: doc,
            crlf: all_crlf(&own.hand),
            generators: programs.into_iter().map(Program::written).collect(),
            kept: lines + kept,
            outside: left.count() + outside,
        }
    }

    /// The sidecar of `input` as it is, but for the recording it names.
    pub(super) fn whole(input: &Input) -> Result<Option<Self>, Error> {
        let Some(Parts { text, generated }) = Parts::of(input) else {
            return Ok(None);
        };
        Ok(Some(Self {
            hand: (text.parse())
                .map_err(|e: toml_edit::TomlError| Error::Sidecar(e.to_string()))?,
            crlf: all_crlf(text),
            generators: generators(input, text, &generated),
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
        let mut hand = self.hand.to_string();
        if self.crlf {
            // Those in a string over several lines are as they were.
            hand = hand.replace("\r\n", "\n").replace('\n', "\r\n");
        }
        files.insert(format!("{stem}.annotations.toml"), hand);
        files
    }
}

/// Whether every line of `text` ends in CRLF, one at least.
fn all_crlf(text: &str) -> bool {
    let ends = text.matches("\r\n").count();
    ends > 0 && text.matches('\n').count() == ends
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
/// `Sidecar` has them.
fn generators(input: &Input, text: &str, generated: &[Included<'_>]) -> Vec<(String, Map, String)> {
    let include = annotations::include_order(text).unwrap_or_default();
    (annotations::in_include_order(&include, generated).iter())
        .filter_map(|f| {
            let head = annotations::generator_head_keys(f.text).filter(|h| names(input, h))?;
            let source = annotations::generator_source(f.text)?;
            let lines = f.text.split_once('\n').map_or("", |(_, lines)| lines);
            Some((source, head, lines.to_owned()))
        })
        .collect()
}

/// `value` as `key` of `table`, in the place of what it holds, with the space and comment around
/// that.
pub(super) fn put(table: &mut dyn TableLike, key: &str, mut value: Value) {
    if let Some(old) = table.get(key).and_then(Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    // Of a table that has the key, this leaves its place and its comments.
    table.insert(key, Item::Value(value));
}

/// What a recording's hand-written file is moved by.
pub(super) struct Hand<'a> {
    own: &'a Own<'a>,
    /// The analyses whose items its annotations may name.
    pub analyses: Vec<Analysis>,
    /// The recording's own and the new one's.
    timebase: (Ratio, Ratio),
}

impl<'a> Hand<'a> {
    /// `own`'s, whose hand-written file is `text`, onto an axis that ticks at `timebase`.
    pub fn of(own: &'a Own<'a>, text: &str, timebase: Ratio) -> Self {
        let header = &own.input.header;
        Self {
            own,
            analyses: annotations::analyses(text, &own.heads(), header).0,
            timebase: (header.timebase, timebase),
        }
    }

    /// Moves the stretch that `file` has a view open on. Whether any of it is there.
    fn opens(&self, file: &mut Table) -> bool {
        let header = &self.own.input.header;
        // One that breaks a rule, which no view opens on, stays as it is.
        let Ok(Some(view)) = annotations::view(&self.own.hand, header) else {
            return true;
        };
        let span = (view.start.unwrap_or(0), view.end.unwrap_or(header.length));
        let place = (self.own.places).at([].into_iter(), None, (span.0, Some(span.1)));
        let (from, to) = match place {
            Place::At(from, to) => (Some(from), to),
            _ => (None, None),
        };
        let Some(table) = file.get_mut("view").and_then(Item::as_table_like_mut) else {
            return true;
        };
        // An end that the cut is at, or that isn't there, is the new recording's own.
        for (key, tick) in [
            ("start", from.filter(|&from| from > 0)),
            ("end", to.filter(|&to| to < self.own.places.length)),
        ] {
            match tick.filter(|_| table.contains_key(key)) {
                Some(tick) => set_time(table, key, tick, self.timebase.1),
                None => _ = table.remove(key),
            }
        }
        if table.is_empty() {
            file.remove("view");
        }
        from.is_some()
    }

    /// Moves what `file` holds of the recording's axis, and takes out what isn't in the stretch: how
    /// many of its annotations stay, and how many went.
    fn moved(&self, file: &mut Table) -> (usize, usize) {
        let (mut kept, mut outside) = (0, 0);
        let mut gone = BTreeSet::new();
        tables(file, "annotation", |table| {
            let stays = self.annotation(table).is_ok();
            if stays {
                kept += 1;
            } else {
                outside += 1;
                gone.extend(text(table, "id").map(str::to_owned));
            }
            stays
        });
        tables(file, "persistence", |table| {
            match text(table, "span").and_then(|span| span.strip_prefix('@')) {
                Some(id) => !gone.contains(id) && self.own.named.get(id).is_none_or(|n| n.1),
                None => self.span(table),
            }
        });
        (kept, outside)
    }

    /// Moves the stretch that a persistence view's `table` gives by its times, if it does. Whether any
    /// of it is there.
    pub fn span(&self, table: &mut Table) -> bool {
        let span = text(table, "span").and_then(|span| span.split_once(".."));
        let tick = |text| exact_ticks(text, self.timebase.0).ok()?.rounded();
        let Some((Some(from), Some(to))) = span.map(|(from, to)| (tick(from), tick(to))) else {
            return true;
        };
        let time = |tick| time_text(tick, self.timebase.1);
        let place = (self.own.places).at([].into_iter(), None, (from, Some(to)));
        let Place::At(from, Some(to)) = place else {
            return false;
        };
        // Without a span, it's taken from all there is.
        match (time(from), time(to)) {
            (Some(from), Some(to)) => put(table, "span", format!("{from}..{to}").into()),
            _ => _ = table.remove("span"),
        }
        true
    }

    /// Moves the annotation `table`, or says why it isn't there.
    pub fn annotation(&self, table: &mut Table) -> Result<(), Marked> {
        if let Some(named) = text(table, "ref") {
            return self.named(named).then_some(()).ok_or(UNNAMED);
        }
        let (own, new) = self.timebase;
        let time = |key| tick(table.get(key)?, own);
        // Without a start it can read, the file's own problem stays as it is.
        let Some(start) = time("start") else {
            return Ok(());
        };
        let end = time("end");
        let channels = (table.get("channels").and_then(Item::as_array).into_iter())
            .flatten()
            .filter_map(Value::as_str);
        let measure = (table.get("measure").and_then(Item::as_table_like))
            .and_then(|m| m.get("channel")?.as_str());
        let place = self.own.places.at(channels, measure, (start, end));
        let (start, end) = place.there()?;
        set_time(table, "start", start, new);
        if let Some(end) = end {
            set_time(table, "end", end, new);
        }
        Ok(())
    }

    /// Whether what a `ref` names came along: a decoded item, by the tick it's anchored at, or a
    /// generated annotation.
    pub fn named(&self, named: &str) -> bool {
        let generated = || self.own.named.get(named).is_some_and(|(_, comes)| *comes);
        let cited = self.own.places.cites(&self.analyses, named);
        cited.unwrap_or_else(generated)
    }
}

/// `f` of each table of the list `key`, and out of `file` with those it's false for.
pub(super) fn tables(file: &mut Table, key: &str, mut f: impl FnMut(&mut Table) -> bool) {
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

pub(super) fn text<'a>(table: &'a Table, key: &str) -> Option<&'a str> {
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
fn set_time(table: &mut dyn TableLike, key: &str, tick: i64, timebase: Ratio) {
    let text = table.get(key).and_then(Item::as_str);
    let time = text.and_then(|_| time_text(tick, timebase));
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
    progress: &dyn Progress,
) -> Result<(), Error> {
    let io = |e| Error::Io("the new recording".into(), e);
    let stop = progress.stop();
    halt(&stop)?;
    let size = file.seek(SeekFrom::End(0)).map_err(io)?;
    let footer = Footer::read(size, |at, length| read(file, at, length))?;
    let trailer = &footer.trailer;
    let record = read(file, trailer.footer_offset, trailer.footer_len)?;
    let fetch = |at, length| read(file, at, length);
    let mut step: Option<Step> = None;
    let tail = bundled_tail_on(
        &record,
        &footer,
        files,
        level,
        Threads::usual(),
        fetch,
        |done, all| {
            match &step {
                Some(step) if done > 0 => step(1),
                _ => step = Some(progress.start(Pass::Bundle, all as u64)),
            }
            halt(&stop)
        },
    )?;
    let Tail::Append { keep, tail } = tail else {
        unreachable!("a file with no annotations has no parts among its data");
    };
    file.cut_to(keep).map_err(io)?;
    file.seek(SeekFrom::Start(keep)).map_err(io)?;
    file.write_all(&tail).map_err(io)?;
    halt(&stop)?;
    progress.end(Pass::Bundle);
    Ok(())
}

fn read(file: &mut impl Output, at: u64, length: u32) -> Result<Vec<u8>, Error> {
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
