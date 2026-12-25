//! The view's `Recording::open` on any file, and on a file that opens: queries, an extend, the
//! statistics, the markers by range and whole, edges read and counted, its persistence views,
//! their rows and a short fold of each, and the readers' helpers, at spans and columns the input
//! picks; then the file read with channels moved and trimmed, and two channels merged on their
//! source's timeline as a wire source reads them; and what a page asks, over bytes handed in as each
//! read says it lacks them, held to what the whole file answers.
#![no_main]

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use arbitrary::{Arbitrary, Unstructured};
use escapement_tickwave_view::cursor::{Budget, DigitalCursor, Groups, Merge, Until, timeline_map};
use escapement_tickwave_view::format::annotations::Included;
use escapement_tickwave_view::format::decode::{Footer, MAX_DECODED, from_memory};
use escapement_tickwave_view::format::header::ChannelKind as HeaderKind;
use escapement_tickwave_view::persistence::{Fold, Grid, Persistence, Progress, Row, RowGrid};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::shape::ChannelShape;
use escapement_tickwave_view::{
    AnnotationsRead, Bytes, Cache, ChannelKind, Error, Fetch, Held, MarkerCursor, MarkerQuery,
    PartsRead, Query, Recording, persistence, probe, readouts, runs, spans,
};
use libfuzzer_sys::fuzz_target;

/// Where the input puts a tick: a fraction of the recording, or any tick.
#[derive(Arbitrary, Debug, Clone, Copy)]
enum At {
    Part(u16),
    Any(i64),
}

impl At {
    fn tick(self, length: i64) -> i64 {
        match self {
            At::Part(p) => ((i128::from(length) * i128::from(p)) >> 15) as i64 - length / 4,
            At::Any(t) => t,
        }
    }
}

#[derive(Arbitrary, Debug)]
struct Asks {
    from: At,
    to: At,
    columns: u16,
    aligned: bool,
    strip: Option<(u8, u16)>,
    flag: Option<(u8, u8)>,
    limit: u8,
    moved: u16,
    stats: (At, At),
    index: u64,
    /// Channels moved, each by any number of ticks.
    moves: [(u8, i64); 2],
    /// The channels merged on their source's timeline, and where on it the merge starts.
    ports: (u8, u8),
    on: At,
}

/// What a wire source reads of a merge for a host's step: at most so many groups, and no block
/// larger than a fuzzed file's reads take elsewhere.
const TURN: Budget = Budget {
    items: 256,
    block_bytes: 1 << 20,
    keep: true,
};

/// `rec` with the channels `a.moves` names moved, the first of them trimmed to the query's window
/// where `a.aligned`, and two of its channels merged on their source's timeline from `a.on`, a few
/// turns as a wire source reads them; each one's end there, its timeline's mapping, its edges
/// counted and its blocks.
fn shaped(rec: &Recording, a: &Asks, cancel: &AtomicBool) {
    let n = rec.channels().len().max(1);
    let (from, to) = (a.from.tick(rec.length()), a.to.tick(rec.length()));
    let mut keep = a.aligned.then(|| from.min(to)..from.max(to));
    let shape = a.moves.map(|(c, by)| ChannelShape {
        channel: usize::from(c) % n,
        by,
        keep: keep.take(),
    });
    let Ok(rec) = rec.shaped(&shape) else {
        return;
    };
    let ports = [a.ports.0, a.ports.1].map(|p| usize::from(p) % n);
    for c in ports {
        let _ = (DigitalCursor::bounds(&rec, c), timeline_map(&rec, c));
        let _ = (rec.edge_total(c), rec.block_ranges(c, from, to));
        let _ = rec.known(c);
    }
    let from = a.on.tick(rec.length());
    let cursors = ports.map(|c| DigitalCursor::seek_timeline(&rec, c, from, &TURN, cancel));
    let Ok(cursors) = cursors.into_iter().collect::<Result<Vec<_>, _>>() else {
        return;
    };
    let mut merge = Merge::new(cursors);
    let (mut groups, mut until) = (Groups::new(), from);
    for _ in 0..4 {
        groups.clear();
        until = until.saturating_add(1 << 17);
        let Ok(b) = merge.next_in(&rec, Until::Source(until), &TURN, cancel, &mut groups) else {
            return;
        };
        for g in groups.iter() {
            let _ = merge.timeline(&g);
        }
        until = b.reached;
    }
}

/// A short fold of table `p`: its rows on a grid of a few columns over its window, the
/// annotations its host would give over `span`, and a few steps of at most `a.limit` occurrences.
fn fold(rec: &Recording, p: &Persistence, a: &Asks, span: Range<i64>, cancel: &AtomicBool) {
    let digital = |c: usize| {
        matches!(
            rec.channels().get(c).map(|ch| &ch.kind),
            Some(ChannelKind::Digital)
        )
    };
    let unavailable = |c: usize| {
        matches!(
            rec.channels().get(c).map(|ch| &ch.kind),
            Some(ChannelKind::Unavailable)
        )
    };
    let mut top = 0;
    let rows = (persistence::rows(p, digital, unavailable).iter())
        .map(|row| {
            let values = match row {
                Row::Analog { traces } => {
                    vec![Some(ValueRange { lo: -1.0, hi: 1.0 }); traces.len()]
                }
                _ => Vec::new(),
            };
            top += 4;
            RowGrid::new(top - 4, 4, values)
        })
        .collect();
    let grid = Grid::new(p.around(), u32::from(a.columns % 64) + 1, rows);
    let Ok(mut fold) = Fold::new(p, grid) else {
        return;
    };
    if let Ok(given) = persistence::annotation_given(rec, p, span) {
        fold.give(given);
    }
    for _ in 0..8 {
        let budget = persistence::Budget::occurrences(u64::from(a.limit) + 1)
            .pixels(u64::from(a.limit) << 6);
        match fold.step(rec, budget, cancel) {
            Ok(Progress::Folded(_)) => {}
            _ => break,
        }
    }
    let _ = persistence::waiting_words(&fold.needs(), None);
    let _ = (
        fold.total(0),
        fold.complete(),
        fold.counts(0),
        fold.values(0),
        fold.at(0, 1),
    );
}

/// Fetches nothing: a read outside a plan is a bug.
struct Nothing;

impl Fetch for Nothing {
    fn fetch(&self, offset: u64, _: usize) -> std::io::Result<Vec<u8>> {
        panic!("a fetch from {offset} while a plan is made")
    }
}

/// `read` of a recording over `held`, asked again with every range of `file` it lacked handed in:
/// what `whole` gives, or a refusal where that refuses. Each round names ranges not named before.
fn handed<T: std::fmt::Debug>(
    file: &[u8],
    held: &Held,
    whole: Result<T, Error>,
    mut read: impl FnMut() -> Result<T, Error>,
) {
    let mut mine: Vec<(u64, u32)> = Vec::new();
    let got = loop {
        held.planning();
        for &(offset, len) in &mine {
            held.add(offset, file[offset as usize..][..len as usize].to_vec());
        }
        let got = read();
        let lacked = held.planned();
        match got {
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(!lacked.is_empty() && lacked.iter().all(|r| !mine.contains(r)));
                mine.extend(lacked);
                mine.sort_unstable();
                mine.dedup();
            }
            got => break got,
        }
    };
    match (got, whole) {
        // As text: a sample can be NaN.
        (Ok(got), Ok(whole)) => assert_eq!(format!("{got:?}"), format!("{whole:?}")),
        (Err(_), Err(_)) => {}
        (got, whole) => panic!("handed in, {got:?}; whole, {whole:?}"),
    }
}

/// A bundled sidecar's annotations as a page reads them, the parts `span` meets and then every one:
/// the bundle's generator files under a hand-written file that includes them all and names one of
/// their annotations, and one that isn't there.
fn annotated(file: &[u8], held: &Held, rec: &Recording, whole: &Recording, span: Range<i64>) {
    let Ok(footer) = Footer::parse_file(file) else {
        return;
    };
    let Ok(Some(files)) = footer.read_bundle(from_memory(file)) else {
        return;
    };
    let included: Vec<Included<'_>> = (files.iter())
        .filter(|(name, _)| !name.ends_with(".toml"))
        .map(|(name, text)| Included { name, text })
        .collect();
    let named = (whole
        .markers(i64::MIN..i64::MAX, None, 64)
        .entries
        .into_iter())
    .find(|m| m.annotation.source.is_some())
    .map_or("a/b".into(), |m| m.annotation.id);
    let hand = serde_json::json!({
        "format": "tickwave-annotations/1.3",
        "recording_id": footer.header.content_id.to_string(),
        "include": included.iter().map(|i| i.name).collect::<Vec<_>>(),
        "annotation": [
            {"id": "r", "ref": named}, {"id": "p", "start": 0}, {"id": "n", "ref": "a/none"},
        ],
    })
    .to_string();
    let text = |r: Result<AnnotationsRead<'_>, Error>| r.map(|a| format!("{a:?}"));
    let (mut mine, mut its) = (PartsRead::new(1 << 24), PartsRead::new(1 << 24));
    for span in [0..0, span, i64::MIN..i64::MAX, 0..0] {
        let want = text(whole.annotations(&hand, &included, span.clone(), &mut its));
        handed(file, held, want, || {
            text(rec.annotations(&hand, &included, span.clone(), &mut mine))
        });
    }
}

/// Items a recording may hold for `paged` to read it whole.
const WHOLE_AT_MOST: u64 = 1 << 17;

/// What a page asks of the annotations and of each channel over `span`, and over the whole of a
/// small recording, its levels up to 2^`shift` and at a few set widths: over handed bytes and over
/// the whole file.
fn paged(file: &[u8], span: Range<i64>, shift: u32, cancel: &AtomicBool) {
    let (Ok(footer), Ok(whole)) = (
        Footer::parse_file(file),
        Recording::open(Arc::new(file.to_vec()), Cache::new(1 << 20)),
    ) else {
        return;
    };
    let items = footer.header.channels.iter().map(|c| match &c.data {
        HeaderKind::Digital { edges, .. } => *edges,
        HeaderKind::Analog { count, .. } => *count,
        HeaderKind::Other { .. } => 0,
    });
    let mut asked = vec![(span, vec![shift])];
    if items.fold(0, u64::saturating_add) <= WHOLE_AT_MOST {
        asked.push((0..whole.length(), vec![4, 6, 8, 12, 16, 62]));
    }
    let held = Arc::new(Held::new(file.len() as u64, Box::new(Nothing), 0));
    let bytes = Arc::clone(&held) as Arc<dyn Bytes>;
    let rec = Recording::from_footer(footer, bytes, Cache::new(1 << 20), MAX_DECODED);
    annotated(file, &held, &rec, &whole, asked[0].0.clone());
    for (span, shifts) in asked {
        let (a, b) = (span.start, span.end);
        for c in 0..=whole.channels().len() {
            // First, before another read has brought its pages in.
            let listed = |r: &Recording| r.listed(c, a..b);
            handed(file, &held, listed(&whole), || listed(&rec));
            let edges = |r: &Recording| r.edges(c, a, b, cancel);
            handed(file, &held, edges(&whole), || edges(&rec));
            let count = |r: &Recording| r.edge_count(c, a, b, cancel);
            handed(file, &held, count(&whole), || count(&rec));
            let ends = |r: &Recording| r.source_gap_ends(c, a..b, cancel);
            handed(file, &held, ends(&whole), || ends(&rec));
            let sourced = |r: &Recording| r.source_edges(c, a..b, cancel);
            handed(file, &held, sourced(&whole), || sourced(&rec));
            let samples = |r: &Recording| r.samples(c, a..b, cancel);
            handed(file, &held, samples(&whole), || samples(&rec));
            for shift in &shifts {
                let at_most = 2f64.powi(*shift as i32);
                let level = |r: &Recording| r.overview(c, a..b, at_most, cancel);
                handed(file, &held, level(&whole), || level(&rec));
            }
            let blocks = |r: &Recording| r.block_ranges(c, a, b);
            handed(file, &held, blocks(&whole), || blocks(&rec));
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let (asks, file) = data.split_at(data.len().min(escapement_tickwave_fuzz::VIEW_ASKS));
    let file = escapement_tickwave_fuzz::file(file);
    let Ok(rec) = Recording::open(Arc::new(file.clone()), Cache::new(1 << 20)) else {
        return;
    };
    let Ok(a) = Asks::arbitrary(&mut Unstructured::new(asks)) else {
        return;
    };
    let cancel = AtomicBool::new(false);
    let length = rec.length();
    let n = rec.channels().len();
    let (from, to) = (a.from.tick(length), a.to.tick(length));
    #[expect(
        clippy::single_range_in_vec_init,
        reason = "one interval to measure, not its ticks"
    )]
    let statistics = vec![a.stats.0.tick(length)..a.stats.1.tick(length)];
    let q = {
        let mut query = Query::new(from..to, u32::from(a.columns % 2048));
        query.channels = (0..n).collect();
        query.flags = a
            .flag
            .map(|(x, y)| vec![(usize::from(x) % n.max(1), usize::from(y) % n.max(1))])
            .unwrap_or_default();
        query.strip = a
            .strip
            .map(|(c, w)| (usize::from(c) % n.max(1), u32::from(w % 1024)));
        query.statistics = statistics;
        query.markers = {
            let mut markers = MarkerQuery::default();
            markers.limit = usize::from(a.limit);
            markers.list = Some((None, usize::from(a.limit)));
            markers.successor_of = Some(MarkerCursor {
                tick: from,
                arrival: 0,
            });
            markers
        };
        query.aligned = a.aligned;
        query
    };
    if let Ok(answer) = rec.query(&q, &cancel) {
        let width = i128::from(to.saturating_sub(from).max(1));
        let shift = (width * i128::from(a.moved) / 65536) as i64;
        let later = {
            let mut query = q.clone();
            query.window = from.saturating_add(shift)..to.saturating_add(shift);
            query
        };
        let _ = rec.extend(&answer, &q, &later, &cancel);
    }
    let _ = rec.statistics(i64::MIN..i64::MAX, &cancel);
    let _ = rec.markers(from..to, None, usize::from(a.limit));
    let _ = rec.extent();
    let _ = rec.markers(i64::MIN..i64::MAX, None, usize::MAX);
    let _ = rec.markers_left_out();
    let step = rec.mapping(0).map(|m| m.m()).unwrap_or(rec.timebase());
    let _ = readouts::format_interval(to.saturating_sub(from), rec.timebase(), step);
    let _ = readouts::format_brief(to.saturating_sub(from), rec.timebase(), step);
    let _ = readouts::format_rate(3, to.saturating_sub(from), rec.timebase(), 1, step);
    if let Ok(tables) = rec.persistences() {
        for p in &tables {
            let _ = persistence::rows(p, |c| c < n, |c| c == n / 2);
            let _ = persistence::places(p, |c| c < n);
            fold(&rec, p, &a, from..to, &cancel);
        }
    }
    let _ = persistence::shade(u32::from(a.columns), a.index);
    let _ = persistence::reading_words(
        to.saturating_sub(from),
        rec.timebase(),
        step,
        u32::from(a.limit),
        a.index,
    );
    for c in 0..=n {
        let _ = rec.edges(c, from, to, &cancel);
        let _ = rec.edge_count(c, from, to, &cancel);
        let _ = rec.each_sample(
            c,
            a.index,
            a.index.saturating_add(4096),
            &cancel,
            |_, _, _| Ok(()),
        );
        let _ = rec.index_at(c, from);
        let _ = probe::find_edge(&rec, c, from, to, true, &cancel);
        let _ = probe::find_edge(&rec, c, from, to, false, &cancel);
        if let Ok(known) = rec.known(c) {
            let _ = spans::known_spans(&known, from, to);
        }
        if let Ok(r) = rec.runs(c) {
            let _ = runs::lost_spans(&r);
            let _ = runs::sample_at_or_before(&r, length, from as f64);
            let _ = runs::index_at_or_after(&r, to as f64);
            let _ = r.support(a.index, length);
        }
        let _ = (rec.lost(c), rec.gaps(c), rec.mapping(c));
    }
    shaped(&rec, &a, &cancel);
    paged(&file, from..to, u32::from(a.columns % 64), &cancel);
});
