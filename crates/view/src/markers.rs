//! A recording's annotations as markers: in order of their start tick, then of their arrival,
//! with a cursor that names one in that order. A finished file's are read a range at a time, from
//! the annotation parts the range meets, until something asks for all of them.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::{ControlFlow, Range};
use std::sync::Arc;

use escapement_tickwave_format::annotations::{
    self, Analysis, Annotation, Included, Pending, Role, Targets, View,
};
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_format::index::{self, Table};
use escapement_tickwave_format::parts::{self, Part, PartRow};

use crate::bytes::read;
use crate::cache::{Entry, Key, list_size};
use crate::notes::{self, NoteIn};
use crate::overlay::Overlay;
use crate::persistence::Persistence;
use crate::query::NoteLane;
use crate::read::NotHere;
use crate::recording::{ChannelKind, Error, Markers, Recording, bundled, marked, read_once, widen};

/// Where a marker sits in the order markers are listed: its start tick, then its arrival. A
/// finished file's arrival is its place in the sidecar's order: the hand-written file's
/// annotations by their place in it, then each generator file's lines, by the file's place, the
/// row of the part holding the line and the line's place in it. A live recording's is the same,
/// a part not yet written taking a row after the written ones', so its markers keep their order
/// once it is. It stays below 2^53, so a JavaScript number holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MarkerCursor {
    pub tick: i64,
    pub arrival: u64,
}

/// The key every list of markers is sorted by. Cursors are unique, so an unstable sort orders
/// markers as a stable one would; and one function lets every such sort share one copy.
pub(crate) fn by_cursor(m: &Marker) -> MarkerCursor {
    m.cursor
}

/// An annotation and its cursor. A host reads the annotation's `kind`, `label` and `values`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Marker {
    pub cursor: MarkerCursor,
    pub annotation: Annotation,
}

/// What moves an annotation on `channels` that measures `measure`, as a merge has it go
/// (ANNOTATIONS.md, "Merging"): the move of the channel it measures, else its channels' where they
/// all move alike. `of` gives a channel's move, None for one that doesn't count, and `every` what
/// all of them move by, for an annotation that names none.
pub fn moved_with<M: Copy + PartialEq>(
    channels: &[String],
    measure: Option<&str>,
    of: impl Fn(&str) -> Option<M>,
    every: Option<M>,
) -> Option<M> {
    let measured = measure.and_then(&of);
    measured.or_else(|| match channels {
        [] => every,
        on => alike(on.iter().filter_map(|c| of(c))),
    })
}

/// The one move that all of `moves` are; None where they differ, or there are none.
pub fn alike<M: Copy + PartialEq>(mut moves: impl Iterator<Item = M>) -> Option<M> {
    let first = moves.next()?;
    moves.all(|m| m == first).then_some(first)
}

/// An annotation that paints its channels over its span in a role's look (ANNOTATIONS.md,
/// "Roles"). Where several paint a channel at a tick, the latest in sidecar order draws it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Paint {
    /// Its place in sidecar order, as a marker's cursor has it.
    pub arrival: u64,
    pub role: String,
    pub span: Range<i64>,
    /// Empty: every channel.
    pub channels: Vec<String>,
}

/// The roles, the stored view and the overlays a sidecar declares, and its generators' names, as
/// a host's sidecar or a bundle gives them.
#[derive(Clone, Debug)]
pub(crate) struct Declared {
    pub roles: Vec<Role>,
    /// What's wrong with the `[view]` table, where it doesn't hold.
    pub view: Result<Option<View>, String>,
    /// Those that hold to the rules: the check names the rest.
    pub overlays: Vec<annotations::Overlay>,
    pub generators: Vec<String>,
    pub external_analyses: Option<(Vec<Analysis>, Vec<String>)>,
}

impl Default for Declared {
    fn default() -> Self {
        Self {
            roles: Vec::new(),
            view: Ok(None),
            overlays: Vec::new(),
            generators: Vec::new(),
            external_analyses: None,
        }
    }
}

impl Declared {
    pub(crate) fn from_sidecar(hand: &str, included: &[Included<'_>], header: &Header) -> Self {
        Self {
            roles: annotations::roles(hand, included).0,
            view: annotations::view(hand, header).map_err(|p| p.join("; ")),
            overlays: annotations::overlays(hand, header).0,
            generators: annotations::generator_names(included),
            external_analyses: None,
        }
    }
}

/// Markers in order from a cursor, at most a page of them.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Page {
    pub entries: Vec<Marker>,
    /// The cursor to ask from for the next page; None when this page has the last.
    pub next: Option<MarkerCursor>,
    /// How many markers the interval holds in all.
    pub total: usize,
}

/// The annotation parts a host has read of one recording through `Recording::annotations`, each kept
/// until this is dropped. Give each recording its own.
pub struct PartsRead {
    /// Each with its row, in the order of the rows.
    parts: Vec<(u64, Arc<PartMarkers>)>,
    at_most: usize,
}

impl PartsRead {
    /// None read yet. A read that would have it hold more than about `bytes` is refused.
    pub fn new(bytes: usize) -> Self {
        Self {
            parts: Vec::new(),
            at_most: bytes,
        }
    }
}

/// A bundled sidecar's annotations as far as its parts are read (`Recording::annotations`).
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct AnnotationsRead<'a> {
    /// In the sidecar's order: the hand-written file's, then each generator file's lines.
    pub list: Vec<Cow<'a, Annotation>>,
    /// The hand-written file's aliases of decoded items, each with the index it takes in `list`
    /// once those before it are put in.
    pub pending: Vec<(usize, Pending)>,
    /// What reading them left out, and why: the lines read, in order, then, once every part is
    /// read, what is wrong with the hand-written file and the generator files' first lines.
    pub problems: Vec<String>,
    /// What files of a later minor version hold that this version leaves out.
    pub notes: Vec<String>,
    /// Whether every part is read. Until then the hand-written file's refs are left out, and so are
    /// its problems, since a ref resolves only once every part is read.
    pub complete: bool,
}

/// A part's lines number fewer than 2^19: it decodes to at most 4 MiB, and a line takes 12 bytes
/// at least, `{"start":0}` and its newline. A recording has at most 256 generators, 9 bits.
const LINE_BITS: u32 = 19;
const ROW_BITS: u32 = 25;

/// The arrival of line `line` of the part at row `row`, of the generator whose file is
/// `rank`th in the sidecar's order, from 1. Past 2^25 rows, which only a crafted file reaches,
/// markers share arrivals and so their order within a tick.
pub(crate) fn arrival(rank: usize, row: u64, line: usize) -> u64 {
    (rank as u64) << (ROW_BITS + LINE_BITS)
        | row.min((1 << ROW_BITS) - 1) << LINE_BITS
        | (line as u64).min((1 << LINE_BITS) - 1)
}

/// The rank `arrival` was given.
fn rank_of(arrival: u64) -> usize {
    (arrival >> (ROW_BITS + LINE_BITS)) as usize
}

/// What reading a finished file's markers by range needs of its annotation bundle.
#[derive(Clone, Default)]
pub(crate) struct FileAnnotations {
    /// The bundle's files: the hand-written file, and each generator file's first line.
    files: BTreeMap<String, String>,
    heads: Heads,
    /// The hand-written file's annotations in order, those but its refs and those naming a
    /// channel this version can't read.
    plain: Vec<Marker>,
}

/// What each generator's file in a bundle says of its lines, by the generator's name.
type Heads = HashMap<String, Head>;

#[derive(Clone)]
struct Head {
    /// The file's rank in the sidecar's order, from 1; None where its first line breaks a rule,
    /// which leaves out every line of it.
    rank: Option<usize>,
    /// The file's name and first line, where that names a later minor version: its lines are read
    /// as `annotations::resolve_line` reads a later one's.
    later: Option<(String, String)>,
}

/// The heads of `files`, each a generator's name, its file's and the file's text; `order` is the
/// files in the sidecar's order, each with whether its lines are kept. Err with the generator that
/// two of the files are of.
fn heads_of<'f>(
    files: impl Iterator<Item = (String, &'f str, &'f str)>,
    order: &[(&str, bool)],
) -> Result<Heads, String> {
    let rank: HashMap<&str, Option<usize>> = (order.iter().enumerate())
        .map(|(i, &(name, kept))| (name, kept.then_some(i + 1)))
        .collect();
    let mut heads = Heads::new();
    for (source, name, text) in files {
        if heads.contains_key(&source) {
            return Err(source);
        }
        let later = annotations::later_generator(text);
        let head = Head {
            rank: rank.get(name).copied().flatten(),
            later: later.then(|| (name.to_owned(), text.to_owned())),
        };
        heads.insert(source, head);
    }
    Ok(heads)
}

/// An annotation part's lines as markers read them, each resolved alone.
pub(crate) struct PartMarkers {
    source: String,
    /// Each line, in order.
    lines: Vec<PartLine>,
    /// About the bytes it holds.
    size: usize,
}

enum PartLine {
    /// A line that starts at or past the length, left out, and why. It claims no id.
    Past(String),
    Read {
        /// Its id, where it reads.
        id: Option<String>,
        /// The annotation, or each rule it breaks.
        annotation: Result<Box<Annotation>, String>,
        /// What a later minor version's line held that was left out of it.
        left: BTreeSet<String>,
    },
}

impl PartMarkers {
    /// `later` says its generator's file names a later minor version.
    fn of(part: Part, header: &Header, later: bool) -> Self {
        let length = header.length;
        let lines: Vec<PartLine> = part
            .lines()
            .map(|line| {
                let id = annotations::line_id(line);
                let name = format!("{}/{}", part.source, id.as_deref().unwrap_or("(no id)"));
                // A decoded part's lines' spans read; `resolve_line` names what else is wrong.
                if let Ok((start, _)) = parts::line_span(line, header.timebase)
                    && start >= length
                {
                    return PartLine::Past(format!(
                        "{name}: starts at or past the length, {length}"
                    ));
                }
                match annotations::resolve_line(&part.source, line, header, later) {
                    Ok((a, left)) => PartLine::Read {
                        annotation: Ok(Box::new(a)),
                        id,
                        left,
                    },
                    Err(problems) => PartLine::Read {
                        annotation: Err(format!("{name}: {}", problems.join("; "))),
                        id,
                        left: BTreeSet::new(),
                    },
                }
            })
            .collect();
        Self {
            size: list_size(&lines) + 2 * part.lines.len(),
            source: part.source,
            lines,
        }
    }
}

/// The markers of some of a file's parts, each its cursor and its annotation in the part, and
/// what reading them left out.
#[derive(Default)]
struct Parts<'a> {
    markers: Vec<(MarkerCursor, &'a Annotation)>,
    /// Each line left out and why, in the order of the lines, and whether that is a rule it breaks
    /// itself, not the length or an id given before it.
    left_out: Vec<(bool, String)>,
    /// What was left out of the lines kept of a later minor version's generator file, by the
    /// generator's name.
    noted: BTreeMap<&'a str, BTreeSet<String>>,
}

/// The page `lane` lays out over `window` of `list`, every note the lane takes there in order of
/// cursor (`NoteLane`): in the lane's order, the notes `notes::place` places, thinned by room, at
/// most `limit` of them; `total` counts every note in `list`, and no query pages on from it.
fn lane_page(
    list: &mut [(MarkerCursor, &Annotation)],
    window: &Range<i64>,
    lane: &NoteLane,
    limit: usize,
) -> Page {
    // Stable: notes that tie keep the order of their cursors, as a host's lane has them.
    list.sort_by(|a, b| notes::by_time(a.1, b.1));
    let ins: Vec<NoteIn<'_>> = (list.iter())
        .map(|(_, a)| NoteIn {
            start: a.start,
            end: a.end,
            text: "",
            at: None,
        })
        .collect();
    let x_at = notes::lane_x(window, lane.width);
    let placed = notes::place(&ins, x_at, 0.0..f64::from(lane.width), lane.sub_lanes);
    // In each sub-lane, of the notes whose place starts in one whole unit, the last.
    let mut last: HashMap<(usize, i64), usize> = HashMap::new();
    for p in &placed {
        last.insert((p.lane, p.start().floor() as i64), p.note);
    }
    let mut kept: Vec<usize> = last.into_values().collect();
    // Stable, though no two tie: an unstable sort here brings a second copy of one into the
    // decode wasm.
    kept.sort();
    let to = kept.len().min(limit);
    Page {
        entries: (kept[..to].iter())
            .map(|&i| Marker {
                cursor: list[i].0,
                annotation: list[i].1.clone(),
            })
            .collect(),
        next: None,
        total: list.len(),
    }
}

/// The markers of `m`, sorted, that start in `interval`, after `after` where it is given, at most
/// `limit` of them.
fn page(m: &[Marker], interval: Range<i64>, after: Option<MarkerCursor>, limit: usize) -> Page {
    let (at, next, total) = page_of(m, |x| x.cursor, interval, after, limit);
    Page {
        entries: m[at].to_vec(),
        next,
        total,
    }
}

/// `page` of markers held by reference, each cloned only where the page takes it.
fn page_of_refs(
    m: &[(MarkerCursor, &Annotation)],
    interval: Range<i64>,
    after: Option<MarkerCursor>,
    limit: usize,
) -> Page {
    let (at, next, total) = page_of(m, |x| x.0, interval, after, limit);
    Page {
        entries: m[at]
            .iter()
            .map(|&(cursor, a)| Marker {
                cursor,
                annotation: a.clone(),
            })
            .collect(),
        next,
        total,
    }
}

/// Where `page`'s markers lie in `m`, sorted by `cursor`; the cursor to ask from for the next
/// page, and how many the interval holds.
fn page_of<T>(
    m: &[T],
    cursor: impl Fn(&T) -> MarkerCursor,
    interval: Range<i64>,
    after: Option<MarkerCursor>,
    limit: usize,
) -> (Range<usize>, Option<MarkerCursor>, usize) {
    let lo = m.partition_point(|x| cursor(x).tick < interval.start);
    let hi = m.partition_point(|x| cursor(x).tick < interval.end).max(lo);
    let from = match after {
        Some(c) => m[lo..hi].partition_point(|x| cursor(x) <= c) + lo,
        None => lo,
    };
    let to = hi.min(from.saturating_add(limit));
    let next = (to < hi && to > from).then(|| cursor(&m[to - 1]));
    (from..to, next, hi - lo)
}

/// A writer's annotation, `annotation` one line of generator `source`'s file with its times in
/// ticks, resolved as the sidecar would resolve it: id `<source>/<id>`. A line with no id is named
/// by its place in its part.
#[cfg(feature = "live")]
pub(crate) fn generated(
    source: &str,
    annotation: &serde_json::Map<String, serde_json::Value>,
    line: usize,
) -> Annotation {
    use serde_json::Value;
    let text = |key: &str| {
        annotation
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let id = text("id").unwrap_or_else(|| line.to_string());
    Annotation {
        id: format!("{source}/{id}"),
        source: Some(source.to_owned()),
        target: None,
        start: annotation.get("start").and_then(Value::as_i64).unwrap_or(0),
        end: annotation.get("end").and_then(Value::as_i64),
        channels: annotation
            .get("channels")
            .and_then(Value::as_array)
            .map(|cs| {
                cs.iter()
                    .filter_map(|c| c.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        label: text("label"),
        kind: text("kind"),
        text: text("text"),
        paint: text("paint"),
        measure: annotation
            .get("measure")
            .and_then(|m| serde_json::from_value(m.clone()).ok()),
        values: annotation
            .get("values")
            .and_then(Value::as_object)
            .map(|v| {
                v.iter()
                    .filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_owned())))
                    .collect::<std::collections::BTreeMap<_, _>>()
            }),
    }
}

impl Recording {
    /// The markers that start in `interval`, in order, after `after` where it is given, at most
    /// `limit` of them; none where they don't read (a query asking for markers says why). A
    /// finished file's come from the annotation parts the interval meets until every marker is
    /// read: a `ref` in its hand-written file shows only then, and the second of an id shows
    /// where the part holding the first isn't read (FORMAT.md, "Annotations").
    pub fn markers(&self, interval: Range<i64>, after: Option<MarkerCursor>, limit: usize) -> Page {
        self.try_markers(interval, after, limit).unwrap_or_default()
    }

    /// The marker after `cursor` in order, wherever it starts. A finished file's markers are
    /// read whole.
    pub fn marker_after(&self, cursor: MarkerCursor) -> Option<Marker> {
        let m = self.read_markers().map_or(&[][..], |m| &m.list);
        let i = m.partition_point(|x| x.cursor <= cursor);
        m.get(i).cloned()
    }

    /// `markers`, or why they don't read: the bundle, or a part the interval meets, doesn't
    /// decode or resolve. It reads what `markers` reads and no more.
    pub fn try_markers(
        &self,
        interval: Range<i64>,
        after: Option<MarkerCursor>,
        limit: usize,
    ) -> Result<Page, Error> {
        if let Some(m) = self.markers_held() {
            let m = m?;
            return Ok(page(&m.list, interval, after, limit));
        }
        let file = self.file_annotations()?;
        let Some(f) = self.finished() else {
            return Ok(Page::default());
        };
        if interval.start >= interval.end {
            return Ok(Page::default());
        }
        let _span = tracing::debug_span!("read markers in range").entered();
        let footer = f.footer();
        let rows = self.part_rows(&footer, &interval)?;
        let lo = file
            .plain
            .partition_point(|m| m.cursor.tick < interval.start);
        let hi = file
            .plain
            .partition_point(|m| m.cursor.tick < interval.end)
            .max(lo);
        let parts = self.read_parts(&file.heads, &footer, &rows)?;
        let read = kept_lines(&file.heads, &parts)?;
        let mut list: Vec<(MarkerCursor, &Annotation)> = file.plain[lo..hi]
            .iter()
            .map(|m| (m.cursor, &m.annotation))
            .collect();
        list.extend(read.markers.into_iter().filter(|&(cursor, a)| {
            interval.contains(&cursor.tick) && self.unavailable_in(a).is_none()
        }));
        list.sort_unstable_by_key(|m| m.0);
        Ok(page_of_refs(&list, interval, after, limit))
    }

    /// The page of notes `lane` lays out over `window`, at most `limit` of them
    /// (`MarkerQuery::notes`). A finished file's markers come from the annotation parts the window
    /// meets until every marker is read, as `try_markers`' do: a part's row spans every line in
    /// it, so the parts that meet the window hold every line that does. Until then a `ref` shows
    /// nothing, and the generated annotation it names shows as itself. Unlike `query`, it takes no
    /// cancel flag: a window holds few notes, so a host checks its own flag around the call.
    pub fn try_notes(
        &self,
        window: Range<i64>,
        lane: &NoteLane,
        limit: usize,
    ) -> Result<Page, Error> {
        let channels = &lane.channels[..];
        let meets =
            |a: &Annotation| a.start < window.end && a.end.unwrap_or(a.start) >= window.start;
        if let Some(m) = self.markers_held() {
            let m = m?;
            let named: HashSet<&str> = m.named.iter().map(String::as_str).collect();
            let before = m.list.partition_point(|x| x.cursor.tick < window.end);
            let mut list: Vec<(MarkerCursor, &Annotation)> = m.list[..before]
                .iter()
                .filter(|x| meets(&x.annotation) && notes::takes(&x.annotation, channels, &named))
                .map(|x| (x.cursor, &x.annotation))
                .collect();
            return Ok(lane_page(&mut list, &window, lane, limit));
        }
        let file = self.file_annotations()?;
        let Some(f) = self.finished() else {
            return Ok(Page::default());
        };
        if window.start >= window.end {
            return Ok(Page::default());
        }
        let _span = tracing::debug_span!("read notes in range").entered();
        let footer = f.footer();
        let rows = self.part_rows(&footer, &window)?;
        let parts = self.read_parts(&file.heads, &footer, &rows)?;
        let read = kept_lines(&file.heads, &parts)?;
        let none = HashSet::new();
        let takes = |a: &Annotation| meets(a) && notes::takes(a, channels, &none);
        let mut list: Vec<(MarkerCursor, &Annotation)> = (file.plain.iter())
            .filter(|m| takes(&m.annotation))
            .map(|m| (m.cursor, &m.annotation))
            .collect();
        list.extend(
            (read.markers.into_iter())
                .filter(|&(_, a)| takes(a) && self.unavailable_in(a).is_none()),
        );
        list.sort_unstable_by_key(|m| m.0);
        Ok(lane_page(&mut list, &window, lane, limit))
    }

    /// Whether any marker, painting or not, lies on one of `channels` or on every channel
    /// (`MarkerAnswer::notes_anywhere`); None until every marker is read, or where they don't
    /// read.
    pub fn notes_anywhere(&self, channels: &[String]) -> Option<bool> {
        let m = self.markers_held()?.ok()?;
        Some(m.list.iter().any(|x| {
            let c = &x.annotation.channels;
            c.is_empty() || c.iter().any(|c| channels.contains(c))
        }))
    }

    /// A finished file's markers whole: every part's lines, and the hand-written file's
    /// annotations with its refs followed. What breaks a rule, starts at or past the length,
    /// repeats an id its generator gave already or names a channel this version can't read is
    /// left out and named (FORMAT.md, "Annotations" and "Unavailable channels").
    pub(crate) fn every_marker(&self) -> Result<Markers, Error> {
        let file = self.file_annotations()?;
        let Some(f) = self.finished() else {
            return Ok(Markers::default());
        };
        let footer = f.footer();
        let rows = self.part_rows(&footer, &(i64::MIN..i64::MAX))?;
        let parts = self.read_parts(&file.heads, &footer, &rows)?;
        let read = kept_lines(&file.heads, &parts)?;
        // Read whole, a bundle's hand-written file is there: `read_file_annotations` refuses a
        // bundle without one, or with more. A file with no bundle has no part either, since
        // `kept_lines` refuses a part whose generator has no file in the bundle.
        let Ok((hand, included)) = bundled(&file.files) else {
            return Ok(Markers::default());
        };
        let by_id: HashMap<&str, &Annotation> = read
            .markers
            .iter()
            .map(|&(_, a)| (a.id.as_str(), a))
            .collect();
        let apart = annotations::resolve_apart(hand, &included, &footer.header, &|target| {
            by_id.get(target).map(|a| (*a).clone())
        });
        let (broken, joined): (Vec<_>, Vec<_>) = (read.left_out.into_iter()).partition(|l| l.0);
        let mut left_out: Vec<String> = (joined.into_iter().chain(broken))
            .map(|(_, why)| why)
            .collect();
        left_out.extend(apart.problems);
        left_out.extend(annotations::notes(hand, &included));
        left_out.extend(read.noted.iter().filter_map(|(source, left)| {
            let (name, first) = file.heads.get(*source)?.later.as_ref()?;
            annotations::lines_note(name, first, left)
        }));
        let mut list = hand_markers(apart.annotations);
        list.extend(read.markers.iter().map(|&(cursor, a)| Marker {
            cursor,
            annotation: a.clone(),
        }));
        self.keep_available(&mut list, &mut left_out);
        list.sort_unstable_by_key(by_cursor);
        let mut markers = Markers::of(list);
        markers.left_out = left_out;
        markers.decoded = apart.pending;
        Ok(markers)
    }

    /// A finished file's bundled annotations for a host that reads them a span at a time and shows
    /// all it has read: it adds the parts that meet ticks `span` to `read`, none for an empty span,
    /// and gives the lines of every part there with the annotations of `hand`. That is the
    /// hand-written file as JSON (`annotations::resolve_apart_json`), the bundle's or a reader's
    /// edit of it, and `included` the bundle's generator files.
    ///
    /// Where it fails, `read` stays as it was. For want of bytes that aren't here yet
    /// (`Held::planning`), it has asked for every page or every part it lacks. An annotation that
    /// names a channel this version can't read stays in the list, for the host to leave out, and one
    /// on a channel `shaped` moves lies where the file puts it.
    pub fn annotations<'a>(
        &self,
        hand: &str,
        included: &[Included<'_>],
        span: Range<i64>,
        read: &'a mut PartsRead,
    ) -> Result<AnnotationsRead<'a>, Error> {
        let Some(f) = self.finished() else {
            return Ok(AnnotationsRead::default());
        };
        let footer = f.footer();
        let header = &footer.header;
        let resolve =
            |targets: Targets<'_>| annotations::resolve_apart_json(hand, included, header, targets);
        let mut apart = resolve(&|_| None);
        let generators = (included.iter())
            .filter_map(|f| Some((annotations::source_named(f.text)?, f.name, f.text)));
        let heads = heads_of(generators, &apart.files).map_err(|source| {
            let why = format!("the annotation bundle holds two files of generator {source:?}");
            Error::Annotations(why)
        })?;
        if span.start < span.end {
            self.read_more(&heads, &footer, &span, read)?;
        }
        let parts = &read.parts;
        let kept = kept_lines(&heads, parts).map_err(|e| Error::Annotations(e.to_string()))?;
        let complete = parts.len() as u64 == header.annotation_parts.unwrap_or(0);
        if complete {
            let targets: HashMap<&str, &Annotation> = (kept.markers.iter())
                .map(|&(_, a)| (a.id.as_str(), a))
                .collect();
            apart = resolve(&|id| targets.get(id).map(|a| (*a).clone()));
        }
        let mut problems: Vec<String> = kept.left_out.into_iter().map(|(_, why)| why).collect();
        if complete {
            problems.append(&mut apart.problems);
        }
        let mut notes = annotations::notes_json(hand, included);
        notes.extend(notes_of(&heads, parts));
        let place = |at: usize| apart.annotations.partition_point(|&(p, _)| p < at);
        let pending = (apart.pending.into_iter().enumerate())
            .map(|(before, (at, alias))| (place(at) + before, alias))
            .collect();
        // The lines come in the order of the parts' rows, and the sidecar's order puts each
        // generator file's together: a sort by it would cost the page's module another sort's code.
        let mut files = vec![Vec::new(); included.len() + 1];
        for (cursor, a) in kept.markers {
            files[rank_of(cursor.arrival)].push(a);
        }
        let hand = apart.annotations.into_iter().map(|(_, a)| Cow::Owned(a));
        Ok(AnnotationsRead {
            list: (hand.chain(files.into_iter().flatten().map(Cow::Borrowed))).collect(),
            pending,
            problems,
            notes,
            complete,
        })
    }

    /// Adds to `read` the parts that meet `span` and aren't in it, all or none.
    fn read_more(
        &self,
        heads: &Heads,
        footer: &Footer,
        span: &Range<i64>,
        read: &mut PartsRead,
    ) -> Result<(), Error> {
        let mut rows = self.part_rows(footer, span)?;
        rows.retain(|(at, _)| read.parts.binary_search_by_key(at, |p| p.0).is_err());
        let fits = |bytes: usize| match bytes <= read.at_most {
            true => Ok(()),
            false => Err(DecodeError::Resource(format!(
                "the annotations read take more than the {} bytes kept for them",
                read.at_most
            ))),
        };
        let mut size: usize = read.parts.iter().map(|(_, p)| p.size).sum();
        // What the rows say their parts decode to, before any of them is asked for.
        let least = rows.iter().map(|(_, r)| 2 * r.decoded_length as usize);
        fits(least.fold(size, usize::saturating_add))?;
        let mut lacking = NotHere::default();
        let mut refused = None;
        let mut more = Vec::new();
        for (at, row) in &rows {
            match lacking.take(self.part(heads, footer, row)) {
                Ok(Some(part)) => {
                    size = size.saturating_add(part.size);
                    fits(size)?;
                    more.push((*at, part));
                }
                Ok(None) => {}
                // The rest go into the cache, so the next read asks for this one alone.
                Err(e) => {
                    refused.get_or_insert(e);
                }
            }
        }
        refused.map_or(Ok(()), Err)?;
        lacking.done()?;
        // Merged, both in the order of their rows.
        let mut old = std::mem::take(&mut read.parts).into_iter().peekable();
        for new in more {
            while let Some(p) = old.next_if(|p| p.0 < new.0) {
                read.parts.push(p);
            }
            read.parts.push(new);
        }
        read.parts.extend(old);
        Ok(())
    }

    /// The roles and view the sidecar declares: a host's sidecar's, else the bundle's, read the
    /// first time; none for a live recording or one without a bundle.
    pub(crate) fn declared(&self) -> Result<&Declared, Error> {
        if let Some(d) = self.declared.get() {
            return Ok(d);
        }
        let file = self.file_annotations()?;
        let declared = match (self.finished(), bundled(&file.files)) {
            (Some(f), Ok((hand, included))) => {
                let footer = f.footer();
                Declared::from_sidecar(hand, &included, &footer.header)
            }
            _ => Declared::default(),
        };
        Ok(self.declared.get_or_init(|| declared))
    }

    /// The names of the sidecar's generators, in include order, read as `roles` reads: what no
    /// analysis of its `[[decode]]` tables, or one a reader adds, takes as its id.
    pub fn generators(&self) -> Result<Vec<String>, Error> {
        Ok(self.declared()?.generators.clone())
    }

    /// Valid decoder tables in sidecar order, and any problems found in those tables.
    pub fn analyses(&self) -> Result<(Vec<Analysis>, Vec<String>), Error> {
        if let Some(tables) = self
            .declared
            .get()
            .and_then(|declared| declared.external_analyses.as_ref())
        {
            return Ok(tables.clone());
        }
        let file = self.file_annotations()?;
        Ok(match (self.finished(), bundled(&file.files)) {
            (Some(f), Ok((hand, included))) => {
                annotations::analyses(hand, &included, &f.footer().header)
            }
            _ => Default::default(),
        })
    }

    /// The paint roles the sidecar declares, in order (ANNOTATIONS.md, "Roles"): the hand-written
    /// file's, then each generator file's first line's, in include order. No annotation part is
    /// read, so a host knows them, and that the recording has roles, as it opens; a role's place
    /// in this order sets the look it falls back on.
    pub fn roles(&self) -> Result<Vec<Role>, Error> {
        Ok(self.declared()?.roles.clone())
    }

    /// The view the sidecar stores (ANNOTATIONS.md, "The stored view"): the channels shown and
    /// the span shown where the host gives neither, and the trace's colour; None where it stores
    /// none. Err where its `[view]` doesn't hold, or the bundle doesn't read.
    pub fn stored_view(&self) -> Result<Option<View>, Error> {
        self.declared()?.view.clone().map_err(Error::Annotations)
    }

    /// The overlays the sidecar declares (ANNOTATIONS.md, "Overlays"), in its order, their channels
    /// by index: those that hold to the rules, as the check names the rest. No annotation part is
    /// read. A host chooses among them, as `overlay` says; none for a live recording, or for one
    /// with no sidecar, bundled or the host's.
    pub fn overlays(&self) -> Result<Vec<Overlay>, Error> {
        Ok((self.declared()?.overlays.iter())
            .filter_map(|o| Overlay::declared(o, |name| self.channel(name)))
            .collect())
    }

    /// The persistence views the sidecar declares that hold to the rules, channels by index, in
    /// file order (ANNOTATIONS.md, "Persistence"): none for a live recording or one with no
    /// sidecar. A host's, given with its sidecar or alone (`with_persistences`), take the bundle's
    /// place, and a table naming a channel the recording lacks is left out. A bundle's are read on
    /// each call, so a host that shows none reads none.
    pub fn persistences(&self) -> Result<Vec<Persistence>, Error> {
        let index = |name: &str| self.channel(name);
        let digital = |c: usize| {
            matches!(
                self.channels.get(c).map(|ch| &ch.kind),
                Some(ChannelKind::Digital)
            )
        };
        let unavailable = |c: usize| {
            matches!(
                self.channels.get(c).map(|ch| &ch.kind),
                Some(ChannelKind::Unavailable)
            )
        };
        if let Some(tables) = &self.given_persistences {
            return Ok(tables
                .iter()
                .filter_map(|p| Persistence::declared(p, index, digital, unavailable))
                .collect());
        }
        let file = self.file_annotations()?;
        Ok(match (self.finished(), bundled(&file.files)) {
            (Some(f), Ok((hand, included))) => {
                let (tables, _) = annotations::persistences(hand, &included, &f.footer().header);
                (tables.iter())
                    .filter_map(|p| Persistence::declared(p, index, digital, unavailable))
                    .collect()
            }
            _ => Vec::new(),
        })
    }

    /// Every annotation that paints over `interval` with a role the sidecar declares, in sidecar
    /// order: however many, so a view draws each span its roles cover. A paint naming no declared
    /// role is left out, so its channels draw as if it painted nothing. A finished file's are read
    /// from the parts the interval meets, as `try_markers` reads them.
    pub fn paints(&self, interval: Range<i64>) -> Result<Vec<Paint>, Error> {
        let declared = &self.declared()?.roles;
        let meets = |a: &Annotation| {
            a.paint
                .as_ref()
                .is_some_and(|p| declared.iter().any(|r| &r.name == p))
                && a.end
                    .is_some_and(|end| end > interval.start && a.start < interval.end)
        };
        let paint = |arrival: u64, a: &Annotation| Paint {
            arrival,
            role: a.paint.clone().unwrap_or_default(),
            span: a.start..a.end.unwrap_or(a.start),
            channels: a.channels.clone(),
        };
        let mut out: Vec<Paint> = if let Some(m) = self.markers_held() {
            let m = m?;
            m.list
                .iter()
                .filter(|m| meets(&m.annotation))
                .map(|m| paint(m.cursor.arrival, &m.annotation))
                .collect()
        } else {
            let file = self.file_annotations()?;
            let Some(f) = self.finished() else {
                return Ok(Vec::new());
            };
            if interval.start >= interval.end {
                return Ok(Vec::new());
            }
            let footer = f.footer();
            let rows = self.part_rows(&footer, &interval)?;
            let parts = self.read_parts(&file.heads, &footer, &rows)?;
            let read = kept_lines(&file.heads, &parts)?;
            file.plain
                .iter()
                .map(|m| (m.cursor, &m.annotation))
                .chain(
                    read.markers
                        .into_iter()
                        .filter(|&(_, a)| self.unavailable_in(a).is_none()),
                )
                .filter(|&(_, a)| meets(a))
                .map(|(cursor, a)| paint(cursor.arrival, a))
                .collect()
        };
        out.sort_by_key(|p| p.arrival);
        Ok(out)
    }

    /// The span a finished file's own markers cover, from its hand-written annotations and its
    /// parts table, no part read, so it holds whether or not they are read: from the earliest
    /// row's start to past the latest row's end, within the length. It covers the lines the
    /// markers leave out too. Other markers' span, a live recording's or a sidecar's, and a moved
    /// recording's, which reads them whole. None where there is no marker, or the bundle doesn't
    /// read (`try_markers` says why).
    pub fn markers_span(&self) -> Option<Range<i64>> {
        if self.bundled.is_none() || self.is_shaped() {
            return self.markers_held()?.ok()?.span.clone();
        }
        let file = self.file_annotations().ok()?;
        let mut span = None;
        for m in &file.plain {
            widen(&mut span, marked(&m.annotation));
        }
        if let Some(f) = self.finished()
            && let Some((start, end)) = f.footer().parts_span()
        {
            widen(&mut span, start..end.saturating_add(1).min(self.length));
        }
        span
    }

    /// A finished file's bundle as reading markers needs it, read the first time: Err on every
    /// call while it doesn't read.
    fn file_annotations(&self) -> Result<&FileAnnotations, Error> {
        read_once(&self.bundle, || self.read_file_annotations())
    }

    fn read_file_annotations(&self) -> Result<FileAnnotations, Error> {
        let Some(f) = self.finished() else {
            return Ok(FileAnnotations::default());
        };
        let _span = tracing::debug_span!("read the annotation bundle").entered();
        let footer = f.footer();
        let fetch = |offset: u64, len: u32| -> Result<Vec<u8>, Error> {
            Ok(read(&*self.bytes, offset, len as usize)?)
        };
        let Some(files) = footer.read_bundle(fetch)? else {
            return Ok(FileAnnotations::default());
        };
        let by_source = parts::generator_files(&files)?;
        let (hand, included) = hand_and_included(&files)?;
        // A ref resolves once every part is read.
        let apart = annotations::resolve_apart(hand, &included, &footer.header, &|_| None);
        let generators = by_source.into_iter().filter_map(|(source, name)| {
            let (name, text) = files.get_key_value(&name)?;
            Some((source, name.as_str(), text.as_str()))
        });
        // No two of them are of one generator: `generator_files` refuses that.
        let heads = heads_of(generators, &apart.files).unwrap_or_default();
        let mut plain = hand_markers(apart.annotations);
        plain.retain(|m| self.unavailable_in(&m.annotation).is_none());
        plain.sort_unstable_by_key(by_cursor);
        drop(footer);
        Ok(FileAnnotations {
            files,
            heads,
            plain,
        })
    }

    /// The rows of the parts whose span meets ticks `span`, each with its place among the rows, in
    /// that order.
    fn part_rows(&self, footer: &Footer, span: &Range<i64>) -> Result<Vec<(u64, PartRow)>, Error> {
        let Some(table) = &footer.parts else {
            return Ok(Vec::new());
        };
        let mut fetch = |offset, len| self.parts_page(offset, len);
        let mut pages = Vec::new();
        table.locate(span.clone(), &mut fetch, |at| {
            pages.push(at);
            Ok::<_, Error>(ControlFlow::Continue(()))
        })?;
        let mut lacking = NotHere::default();
        let mut rows = Vec::new();
        for at in pages {
            let Some(bytes) = lacking.take(fetch(at.entry.offset, at.entry.length))? else {
                continue;
            };
            if let index::Page::Parts(page) = table.parse_page(0, at.j, &at.entry, &bytes)? {
                let first = at.j.saturating_mul(index::PAGE as u64);
                rows.extend((first..).zip(page).filter(|(_, r)| r.meets(span)));
            }
        }
        lacking.done()?;
        Ok(rows)
    }

    /// The parts at `rows`, each with its row, in the order of the rows.
    fn read_parts(
        &self,
        heads: &Heads,
        footer: &Footer,
        rows: &[(u64, PartRow)],
    ) -> Result<Vec<(u64, Arc<PartMarkers>)>, Error> {
        rows.iter()
            .map(|(at, row)| Ok((*at, self.part(heads, footer, row)?)))
            .collect()
    }

    /// The part at `row`, read and resolved the first time, then from the cache.
    fn part(
        &self,
        heads: &Heads,
        footer: &Footer,
        row: &PartRow,
    ) -> Result<Arc<PartMarkers>, Error> {
        let entry = self.cache.get_or_make(Key::Part(row.offset), || {
            let _span = tracing::debug_span!("read annotation part", offset = row.offset).entered();
            let frame = read(&*self.bytes, row.offset, row.length as usize)?;
            let part = footer.decode_part(row, &frame)?;
            let later = (heads.get(&part.source)).is_some_and(|h| h.later.is_some());
            let part = PartMarkers::of(part, &footer.header, later);
            let size = part.size;
            Ok::<_, Error>((Entry::Part(Arc::new(part)), size))
        })?;
        match entry {
            Entry::Part(p) => Ok(p),
            _ => Err(DecodeError::Corrupt(
                "an annotation part is listed where another kind of record is".into(),
            )
            .into()),
        }
    }

    /// A page of the annotation parts table, through the cache.
    fn parts_page(&self, offset: u64, len: u32) -> Result<Vec<u8>, Error> {
        let entry = self
            .cache
            .get_or_make(Key::Page(0, Table::Parts, offset), || {
                let bytes = read(&*self.bytes, offset, len as usize)?;
                let size = list_size(&bytes);
                Ok::<_, Error>((Entry::Bytes(Arc::new(bytes)), size))
            })?;
        match entry {
            Entry::Bytes(b) if b.len() == len as usize => Ok(b.to_vec()),
            _ => Err(DecodeError::Corrupt(
                "an annotation parts page is listed where another kind of record is".into(),
            )
            .into()),
        }
    }

    /// Leaves out of `list` each marker that names a channel this version can't read, and says
    /// so in `left_out`.
    pub(crate) fn keep_available(&self, list: &mut Vec<Marker>, left_out: &mut Vec<String>) {
        list.retain(|m| match self.unavailable_in(&m.annotation) {
            Some(c) => {
                left_out.push(format!(
                    "{}: names channel {c:?}, which this version can't read",
                    m.annotation.id
                ));
                false
            }
            None => true,
        });
    }

    /// The first channel `a` names, in `channels` or its measure, that this version can't read.
    fn unavailable_in<'a>(&self, a: &'a Annotation) -> Option<&'a str> {
        if self.channels.iter().all(|c| c.unavailable.is_none()) {
            return None;
        }
        a.channels
            .iter()
            .map(String::as_str)
            .chain(a.measure.as_ref().map(|m| m.channel.as_str()))
            .find(|name| {
                self.channels
                    .iter()
                    .any(|c| c.unavailable.is_some() && c.name == *name)
            })
    }
}

/// The markers of `parts`, given in the order of their rows: each line resolved alone, and the
/// second of an id its generator gave already among them left out.
fn kept_lines<'a>(heads: &Heads, parts: &'a [(u64, Arc<PartMarkers>)]) -> Result<Parts<'a>, Error> {
    let mut out = Parts::default();
    // Room for every line's id up front: the set never grows.
    let lines = parts.iter().map(|(_, part)| part.lines.len()).sum();
    let mut ids: HashSet<(&str, &str), foldhash::fast::RandomState> =
        HashSet::with_capacity_and_hasher(lines, Default::default());
    for (at, part) in parts {
        let Some(&Head { rank, .. }) = heads.get(&part.source) else {
            return Err(DecodeError::Corrupt(format!(
                "an annotation part of generator {:?}, which has no file in the bundle",
                part.source
            ))
            .into());
        };
        for (n, line) in part.lines.iter().enumerate() {
            let (id, annotation, left) = match line {
                PartLine::Past(why) => {
                    out.left_out.push((false, why.clone()));
                    continue;
                }
                PartLine::Read {
                    id,
                    annotation,
                    left,
                } => (id, annotation, left),
            };
            if let Some(id) = id
                && !ids.insert((&part.source, id))
            {
                let why = format!(
                    "{}/{id}: an id its generator has given already",
                    part.source
                );
                out.left_out.push((false, why));
                continue;
            }
            let Some(rank) = rank else {
                // Its file's first line breaks a rule, which the bundle's problems name.
                continue;
            };
            match annotation {
                Ok(a) => {
                    if !left.is_empty() {
                        out.noted
                            .entry(&part.source)
                            .or_default()
                            .extend(left.iter().cloned());
                    }
                    out.markers.push((
                        MarkerCursor {
                            tick: a.start,
                            arrival: arrival(rank, *at, n),
                        },
                        a,
                    ));
                }
                Err(why) => out.left_out.push((true, why.clone())),
            }
        }
    }
    Ok(out)
}

/// A note for each of `parts` whose lines held what this version leaves out of a later minor
/// version's, naming it, each once.
fn notes_of(heads: &Heads, parts: &[(u64, Arc<PartMarkers>)]) -> Vec<String> {
    let mut seen = HashSet::new();
    let note = |part: &PartMarkers| {
        let head = heads.get(&part.source).filter(|h| h.rank.is_some())?;
        let (name, first) = head.later.as_ref()?;
        let mut all = BTreeSet::new();
        for line in &part.lines {
            if let PartLine::Read { left, .. } = line {
                all.extend(left.iter().cloned());
            }
        }
        annotations::lines_note(name, first, &all)
    };
    (parts.iter().filter_map(|(_, part)| note(part)))
        .filter(|n| seen.insert(n.clone()))
        .collect()
}

/// The hand-written file of a bundle and its generator files. A bundle that holds another number
/// of TOML files than one is refused in the words of tickwave's command line.
fn hand_and_included(files: &BTreeMap<String, String>) -> Result<(&str, Vec<Included<'_>>), Error> {
    bundled(files).map_err(|n| {
        Error::Annotations(format!("the bundled sidecar holds {n} TOML files, not one"))
    })
}

/// Markers of the hand-written file's annotations, each arriving at its place in the file.
fn hand_markers(annotations: Vec<(usize, Annotation)>) -> Vec<Marker> {
    annotations
        .into_iter()
        .map(|(position, annotation)| Marker {
            cursor: MarkerCursor {
                tick: annotation.start,
                arrival: position as u64,
            },
            annotation,
        })
        .collect()
}
