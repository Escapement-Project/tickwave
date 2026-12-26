//! `tickwave decode --list`: a line for each item, or for each line of an analysis's text, in the
//! order they start in, those that repeat written once.

use std::collections::BTreeMap;

use escapement_tickwave_decode::recipe::Binding;
use escapement_tickwave_decode::{Host, Id, Schema};
use escapement_tickwave_present::pass::{bind, faults_of, past};
use escapement_tickwave_present::{Labels, Line as TextLine, Lines, Row};

use super::fold::{Folded, Line};
use super::*;

/// The most lines held back for one that starts before them and hasn't ended. Past it they are
/// written, and that one comes after them once it ends.
const HELD_AT_MOST: usize = 1 << 16;

/// Where a line comes: its start on the axis, its analysis, and the item and the byte in it that
/// it starts at.
type Place = (i64, usize, Id, usize);

/// A wire analysis and those stacked on it, in a host of their own: a host decodes one wire
/// analysis to its end before the next, so one host's lines could be put in order only by holding
/// an analysis's whole.
struct Chain<'a> {
    bound: Binding,
    runs: Vec<Run>,
    /// Of each run, its kinds of text; none where its items are written.
    texts: Vec<Vec<Text<'a>>>,
    over: bool,
}

/// The text of one of an analysis's kinds on its way into lines.
struct Text<'a> {
    lines: Lines<'a>,
    /// Its closed items that one before them may still come to.
    waiting: BTreeMap<Id, Item>,
}

/// Writes a line to `out` for each item asked for, and gives how many there were of each kind.
pub(super) fn write(
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    asking: &Asking<'_>,
    closed: &Closed,
    out: &mut dyn Write,
) -> Result<(Vec<Run>, Faults)> {
    let mut out = Folded::new(out);
    let wrote = write_holding(
        HELD_AT_MOST,
        registry,
        rec,
        recipe,
        asking,
        closed,
        &mut out,
    );
    // What came before a failure too.
    out.finish()?;
    wrote
}

fn write_holding(
    held_at_most: usize,
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    asking: &Asking<'_>,
    closed: &Closed,
    out: &mut Folded<'_>,
) -> Result<(Vec<Run>, Faults)> {
    let place = |id: &str| recipe.analyses.iter().position(|a| a.id == id);
    let schemas: BTreeMap<&str, &Schema> = (recipe.analyses.iter())
        .filter_map(|a| {
            let entry = registry.find(&a.decoder, a.version)?;
            Some((a.id.as_str(), &entry.definition().schema))
        })
        .collect();
    // Text in place of items, unless kinds were asked for.
    let text = |run: &Run| {
        let all = asking.wanted.get(&run.name).is_some_and(Vec::is_empty);
        let lines = all.then(|| Lines::of(schemas[run.name.as_str()]));
        let text = |lines| Text {
            lines,
            waiting: BTreeMap::new(),
        };
        lines.into_iter().flatten().map(text).collect::<Vec<_>>()
    };
    let mut closed = closed.clone();
    let mut chains = vec![];
    for root in recipe.analyses.iter().filter(|a| a.upstream().is_none()) {
        let others = recipe
            .analyses
            .iter()
            .filter(|a| a.upstream().is_none() && a.id != root.id);
        let chain = others.fold(recipe.clone(), |r, a| r.without(&a.id));
        let (bound, runs) = bind(registry, rec, &chain, asking, false, &mut closed)?;
        chains.push(Chain {
            bound,
            texts: runs.iter().map(text).collect(),
            runs,
            over: false,
        });
    }
    let several = asking.wanted.len() > 1;
    let row = |run: &Run, item: &Item, wire: bool| {
        let timebase = rec.timebase();
        let mut row = Row::of(
            &run.schema,
            &Labels::default(),
            &run.closed,
            item,
            &run.map,
            timebase,
            true,
        );
        if several {
            row.kind = row.kind.map(|k| format!("{}/{k}", run.name));
        }
        shown(row, wire && item.parent.is_none())
    };
    // `kind` where the analysis has more than one kind of text.
    let text_row = |run: &Run, kind: Option<&str>, line: TextLine| {
        let time = escapement_tickwave_present::time(&run.map, rec.timebase(), line.start);
        let kind = match (several, kind) {
            (true, Some(kind)) => Some(format!("{}/{kind}", run.name)),
            (true, None) => Some(run.name.clone()),
            (false, kind) => kind.map(str::to_owned),
        };
        let row = Row {
            time,
            ms: String::new(),
            kind,
            label: line.text,
            marked: false,
        };
        shown(row, true)
    };
    let bar = super::bar("decode", rec);
    let entered = bar.enter();
    let mut held: BTreeMap<Place, Line> = BTreeMap::new();
    let mut steps = 0u64;
    // The chain furthest behind reads on.
    while let Some(c) = (chains.iter_mut().filter(|c| !c.over)).min_by_key(|c| c.reached()) {
        let more = c.bound.host.step()?;
        let Chain {
            bound,
            runs,
            texts,
            over,
        } = &mut *c;
        for (run, texts) in runs.iter_mut().zip(texts.iter_mut()) {
            let at = place(&run.name).unwrap_or(0);
            let wire = bound.host.bound(run.id).is_none();
            for item in bound.host.handed(run.id) {
                if !run.takes(asking, &item) {
                    continue;
                }
                if texts.is_empty() {
                    let start = run.map.axis_saturating(item.start);
                    held.insert((start, at, item.id, 0), row(run, &item, wire));
                } else if let Some(t) = texts.iter_mut().find(|t| t.lines.kind() == item.id.kind) {
                    t.waiting.insert(item.id, item);
                }
            }
        }
        *over = !more
            || asking.to.is_some_and(|t| {
                let mut writing = runs.iter().filter(|r| r.written.contains(&true));
                writing.all(|r| past(&bound.host, r, t) || bound.host.over(r.id))
            });
        for (run, texts) in runs.iter().zip(texts.iter_mut()) {
            let at = place(&run.name).unwrap_or(0);
            let settled = if *over {
                Tick::MAX
            } else {
                settled(&bound.host, run)
            };
            let several = texts.len() > 1;
            for t in texts.iter_mut() {
                let kind = &run.schema.kinds[usize::from(t.lines.kind().0)].name;
                let kind = several.then_some(kind.as_ref());
                let mut put = |line: TextLine| {
                    let start = run.map.axis_saturating(line.start);
                    held.insert((start, at, line.at.0, line.at.1), text_row(run, kind, line));
                };
                while let Some(first) = t.waiting.first_entry()
                    && (first.key().anchor < settled || t.waiting.len() > held_at_most)
                {
                    let (_, item) = t.waiting.pop_first().context("the item just found")?;
                    t.lines.push(&item).into_iter().for_each(&mut put);
                }
                if *over {
                    t.lines.finish().into_iter().for_each(&mut put);
                }
            }
        }
        let next = chains.iter().filter(|c| !c.over).map(Chain::next).min();
        let next = next.unwrap_or(i64::MAX);
        while let Some(first) = held.first_entry()
            && (first.key().0 < next || held.len() > held_at_most)
        {
            let (_, line) = held.pop_first().context("the line just found")?;
            out.push(line)?;
        }
        steps += 1;
        if steps.is_multiple_of(STEPS_A_BAR) {
            let reached = chains.iter().map(Chain::reached).min().unwrap_or(0);
            bar.pb_set_position(reached.clamp(0, rec.length().max(1)) as u64);
        }
    }
    for line in held.into_values() {
        out.push(line)?;
    }
    drop(entered);
    let mut faults = Faults::default();
    let mut runs = vec![];
    for c in chains {
        let of = faults_of(&c.bound, &c.runs, rec, asking.to);
        faults.stops.extend(of.stops);
        faults.left.extend(of.left);
        faults.doubts.extend(of.doubts);
        runs.extend(c.runs);
    }
    runs.sort_by_key(|r| place(&r.name));
    Ok((runs, faults))
}

/// `row` as a line of a terminal, whose words part at spaces that break.
fn shown(row: Row, starts: bool) -> Line {
    let plain = |text: String| text.replace('\u{a0}', " ");
    Line {
        time: plain(row.time),
        says: plain(match row.kind {
            Some(kind) => format!("{kind}  {}", row.label),
            None => row.label,
        }),
        starts,
    }
}

/// The tick no item that `run`'s analysis has still to close starts before.
fn settled(host: &Host, run: &Run) -> Tick {
    if host.over(run.id) {
        return Tick::MAX;
    }
    let open = host.store(run.id).earliest_open();
    open.map_or(host.start_frontier(run.id), |o| {
        o.min(host.start_frontier(run.id))
    })
}

impl Chain<'_> {
    /// How far along the axis its wire analysis has read.
    fn reached(&self) -> i64 {
        let root = self
            .runs
            .iter()
            .find(|r| self.bound.host.bound(r.id).is_none());
        root.map_or(0, |r| r.map.axis_saturating(self.bound.host.consumed(r.id)))
    }

    /// The axis tick that no line it has still to give starts before.
    fn next(&self) -> i64 {
        let writing = self
            .runs
            .iter()
            .zip(&self.texts)
            .filter(|(r, _)| r.written.contains(&true));
        let next = writing.map(|(run, texts)| {
            let settled = settled(&self.bound.host, run);
            let first = texts.iter().flat_map(|t| {
                let waiting = t.waiting.first_key_value().map(|(_, i)| i.start);
                [t.lines.under_way(), waiting]
            });
            match first.flatten().fold(settled, Tick::min) {
                Tick::MAX => i64::MAX,
                t => run.map.axis_saturating(t),
            }
        });
        next.min().unwrap_or(i64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{GROUPS, groups_registry, ticking};
    use super::*;

    /// The group spans its members and closes last, and its line still comes first, unless more
    /// lines wait for it than may.
    #[test]
    fn a_line_comes_where_its_item_starts_unless_too_many_wait_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("line.tickwave");
        ticking(&path, 0);
        let (file, ..) = crate::input::open(&path).unwrap();
        let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(CACHE)).unwrap());
        let (registry, recipe) = (groups_registry(), Recipe::parse(GROUPS).unwrap());
        let wanted = pass::wanted_kinds(&registry, &recipe, &[]).unwrap();
        let asking = Asking {
            from: None,
            to: None,
            wanted: &wanted,
        };
        let lines = |held: usize| {
            let mut out = vec![];
            let closed = Closed::new();
            let mut folded = Folded::new(&mut out);
            let (runs, _) = write_holding(
                held,
                &registry,
                &rec,
                &recipe,
                &asking,
                &closed,
                &mut folded,
            )
            .unwrap();
            folded.finish().unwrap();
            assert_eq!(runs[0].counts, [1, 2]);
            let out = String::from_utf8(out).unwrap();
            let kind = |l: &str| l.split("  ").nth(1).unwrap().to_owned();
            out.lines().map(kind).collect::<Vec<_>>()
        };
        assert_eq!(lines(2), ["group", "member", "member"]);
        assert_eq!(lines(1), ["member", "group", "member"]);
        assert_eq!(lines(0), ["member", "member", "group"]);
    }
}
