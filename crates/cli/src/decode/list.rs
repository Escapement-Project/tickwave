//! `tickwave decode --list`: a line for each item, or for each line of an analysis's text, in the
//! order they start in, those that repeat written once.
//!
//! Where no kinds were asked for, `Listed::of` picks what an analysis's list has from its schema: a
//! UART's text, and an I2C bus's transfers with their bytes.

use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroU64;

use escapement_tickwave_decode::recipe::Binding;
use escapement_tickwave_decode::{Host, Id, KindDecl, KindId, Schema};
use escapement_tickwave_decoders::i2c;
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_present::pass::{bind, faults_of, past};
use escapement_tickwave_present::{Labels, Line as TextLine, Lines, Row};
use escapement_tickwave_view::readouts::format_interval;

use super::fold::{Folded, Line};
use super::*;

/// The most lines held back for one that starts before them and hasn't ended. Past it they are
/// written, and that one comes after them once it ends.
const HELD_AT_MOST: usize = 1 << 16;

/// Where a line comes: its start on the axis, its analysis, and the item and the byte in it that
/// it starts at.
type Place = (i64, usize, Id, usize);

/// Says how long after all lines before it had ended each starts.
struct Gaps {
    timebase: Ratio,
    /// The coarsest step the times of what is listed have, in ticks.
    step: Ratio,
    /// Where the last of them to end does.
    ended: Option<i64>,
}

impl Gaps {
    fn of(rec: &Recording, chains: &[Chain<'_>]) -> Self {
        let steps = chains.iter().flat_map(|c| &c.runs).map(|r| r.map.m());
        let ticks = |r: &Ratio| r.num() as f64 / r.den() as f64;
        let coarsest = steps.max_by(|a, b| ticks(a).total_cmp(&ticks(b)));
        Self {
            timebase: rec.timebase(),
            step: coarsest.unwrap_or(Ratio::whole(NonZeroU64::MIN)),
            ended: None,
        }
    }

    fn before(&mut self, (start, ..): Place, end: i64) -> String {
        let after = self.ended.and_then(|ended| start.checked_sub(ended));
        self.ended = self.ended.max(Some(end));
        match after.filter(|&ticks| ticks >= 0) {
            Some(ticks) => {
                let long = format_interval(ticks, self.timebase, self.step);
                format!("+{}", plain(long))
            }
            None => "-".to_owned(),
        }
    }
}

/// The lines on their way to `out`, in the order they start in.
struct Written<'a, 'b> {
    out: &'a mut Folded<'b>,
    /// Those that wait for one that starts before them, each with where it ends on the axis.
    held: BTreeMap<Place, (Line, i64)>,
    held_at_most: usize,
    gaps: Option<Gaps>,
}

impl Written<'_, '_> {
    /// Writes those held that start before `next`, and past the most that may wait those after it.
    fn up_to(&mut self, next: i64) -> Result<()> {
        while let Some(first) = self.held.first_entry()
            && (first.key().0 < next || self.held.len() > self.held_at_most)
        {
            self.write_first()?;
        }
        Ok(())
    }

    fn write_first(&mut self) -> Result<()> {
        let (place, (mut line, end)) = self.held.pop_first().context("a line held")?;
        line.gap = self.gaps.as_mut().map(|g| g.before(place, end));
        Ok(self.out.push(line)?)
    }
}

/// A wire analysis and those stacked on it, in a host of their own: a host decodes one wire
/// analysis to its end before the next, so one host's lines could be put in order only by holding
/// an analysis's whole.
struct Chain<'a> {
    bound: Binding,
    runs: Vec<Run>,
    /// What the list has of each run.
    listed: Vec<Listed<'a>>,
    over: bool,
}

/// The most bytes of a kind that a row has of its parts.
const BYTES_AT_MOST: usize = 16;

/// What the list has of an analysis.
struct Listed<'a> {
    /// Its text, in place of its items; none where they are written.
    texts: Vec<Text<'a>>,
    /// Whether each kind's items are written, by kind.
    items: Vec<bool>,
    /// The kinds whose bytes go on the row of the item they are part of.
    parts: Vec<&'a KindDecl>,
    /// Those bytes, for each of `parts`, by the item, which closes after its last part.
    bytes: BTreeMap<Id, Vec<Bytes>>,
}

impl<'a> Listed<'a> {
    /// Of an analysis of `schema`: the items of the kinds asked for or, where it's asked for `whole`,
    /// what tells what went over the wire. Bytes that are part of nothing and read from nothing are a
    /// text, as a UART's are. Those that are part of something, as an I2C transfer's are, go on its row,
    /// and the other parts drawn beside them, such as its address, are left out: the transfer sums them
    /// up, and what went wrong has a row of its own.
    fn of(schema: &'a Schema, whole: bool) -> Self {
        let part = |k: &KindDecl| !k.parents.is_empty();
        let alone = |k: &KindDecl| !part(k) && k.links.is_empty();
        let bytes = |k: &&KindDecl| whole && k.text.is_some() && part(k);
        let parts: Vec<&KindDecl> = schema.kinds.iter().filter(bytes).collect();
        let texts = Lines::of(schema).into_iter();
        Self {
            texts: texts
                .filter(|l| whole && schema.kind(l.kind()).is_some_and(alone))
                .map(Text::new)
                .collect(),
            items: (schema.kinds.iter())
                .map(|k| !part(k) || parts.iter().all(|p| p.row != k.row))
                .collect(),
            parts,
            bytes: BTreeMap::new(),
        }
    }

    /// Takes `item`, the next to close: its bytes for the item it's part of, if it's one of `parts`.
    /// Else gives what its own row has after its label.
    fn take(&mut self, schema: &Schema, item: &Item) -> Vec<Bytes> {
        let kind = schema.kind(item.id.kind).map(|k| &k.name);
        let part = self.parts.iter().position(|p| Some(&p.name) == kind);
        if let (Some(part), Some(parent)) = (part, item.parent) {
            let mut bytes = bytes_of(schema, item);
            if matches!(item.status, Some(Status::Incomplete(_))) {
                // One cut short is no byte yet, and its transfer doesn't count it.
                bytes.retain(Option::is_some);
            }
            let of = self.bytes.entry(parent).or_default();
            of.resize_with(self.parts.len(), Bytes::default);
            of[part].add(&bytes);
        }
        self.bytes.remove(&item.id).unwrap_or_default()
    }

    /// `line`, with the `bytes` of its item's parts after its label, unless that says them. The first
    /// of them that end the label are left out.
    fn with_bytes(&self, mut line: Line, bytes: &[Bytes]) -> Line {
        for b in bytes {
            line.says.truncate(b.before(&line.says));
        }
        let each = self.parts.iter().zip(bytes).filter(|(_, b)| {
            !b.first.is_empty() && !format!("{} ", line.says).contains(&format!(" {} ", b.first))
        });
        let each = each.map(|(kind, b)| {
            let name = match self.parts.len() {
                1 => String::new(),
                _ => format!("{} ", kind.name),
            };
            let more = match b.more {
                0 => String::new(),
                more => format!(" and {} more", format_count(more)),
            };
            format!("{name}{}{more}", b.first)
        });
        let each = each.collect::<Vec<_>>().join(", ");
        if !each.is_empty() {
            line.says += &format!(": {each}");
        }
        line
    }

    fn has(&self, kind: KindId) -> bool {
        self.items.get(usize::from(kind.0)) == Some(&true)
    }
}

/// The bytes of an item's parts of one kind.
#[derive(Default)]
struct Bytes {
    /// In hex, up to `BYTES_AT_MOST` of them.
    first: String,
    count: usize,
    /// How many there are past those.
    more: i64,
}

impl Bytes {
    /// How much of `label` comes before the first of these, where it ends with those: ": 0x20 0x03 …".
    fn before(&self, label: &str) -> usize {
        let Some((head, said)) = label.rsplit_once(": ") else {
            return label.len();
        };
        let mut each = self.first.split(' ');
        let mut said = said.strip_suffix(" …").unwrap_or(said).split(' ');
        let same = said.all(|b| b.strip_prefix("0x").is_some_and(|b| Some(b) == each.next()));
        if same { head.len() } else { label.len() }
    }

    /// Adds those of the next part.
    fn add(&mut self, bytes: &[Option<u8>]) {
        let (first, more) = bytes.split_at(bytes.len().min(BYTES_AT_MOST - self.count));
        if self.count > 0 && !first.is_empty() {
            self.first.push(' ');
        }
        self.first += &in_hex(first);
        self.count += first.len();
        self.more += more.len() as i64;
    }
}

/// The bytes that `item`'s text is, None for one that isn't known.
fn bytes_of(schema: &Schema, item: &Item) -> Vec<Option<u8>> {
    let field = schema.kind(item.id.kind).and_then(|k| k.text);
    match field.and_then(|f| item.field(f)).map(|f| &f.value) {
        Some(&Value::Word { value, .. }) => vec![Some(value as u8)],
        Some(Value::Bits { bytes, .. }) => bytes.iter().copied().map(Some).collect(),
        Some(Value::Unknown { .. }) => vec![None],
        _ => vec![],
    }
}

fn in_hex(bytes: &[Option<u8>]) -> String {
    let said = |b: &Option<u8>| b.map_or("??".to_owned(), |b| format!("{b:02X}"));
    bytes.iter().map(said).collect::<Vec<_>>().join(" ")
}

/// The text of one of an analysis's kinds on its way into lines.
struct Text<'a> {
    lines: Lines<'a>,
    /// Its closed items that one before them may still come to.
    waiting: BTreeMap<Id, Item>,
    /// Each item that no line has come of yet: where it ends, and its bytes, None for one that isn't
    /// known.
    bytes: VecDeque<(Id, Tick, Vec<Option<u8>>)>,
}

impl<'a> Text<'a> {
    fn new(lines: Lines<'a>) -> Self {
        Self {
            lines,
            waiting: BTreeMap::new(),
            bytes: VecDeque::new(),
        }
    }

    /// The lines that `item` ends, each with where it ends, and its bytes in hex where it's hardly
    /// text.
    fn push(&mut self, schema: &Schema, item: &Item) -> Vec<(TextLine, Tick, Option<String>)> {
        let end = item.end.unwrap_or(item.start);
        self.bytes.push_back((item.id, end, bytes_of(schema, item)));
        let lines = self.lines.push(item);
        self.with_hex(lines)
    }

    fn finish(&mut self) -> Vec<(TextLine, Tick, Option<String>)> {
        let lines = self.lines.finish();
        self.with_hex(lines)
    }

    fn with_hex(&mut self, lines: Vec<TextLine>) -> Vec<(TextLine, Tick, Option<String>)> {
        let with = |line: TextLine| {
            // Up to its last character's item, so a carriage return its text leaves out is there.
            let last = line.from.last().copied();
            let (mut bytes, mut ends) = (vec![], line.start);
            while let Some((id, ..)) = self.bytes.front()
                && Some(*id) <= last
                && let Some((_, end, its)) = self.bytes.pop_front()
            {
                bytes.extend(its);
                ends = ends.max(end);
            }
            (line, ends, hex(&bytes))
        };
        lines.into_iter().map(with).collect()
    }
}

/// `bytes` in hex, where fewer than three in five are text. About half of a text's bytes are still
/// text by chance where it's read at a wrong rate.
fn hex(bytes: &[Option<u8>]) -> Option<String> {
    let text = |b: &&Option<u8>| matches!(b, Some(b' '..=b'~' | b'\t' | b'\n' | b'\r'));
    let texts = bytes.iter().filter(text).count();
    (5 * texts < 3 * bytes.len()).then(|| in_hex(bytes))
}

/// Writes a line to `out` for each item asked for, with the gap before it where `gaps` asks for
/// that, and gives how many there were of each kind.
pub(super) fn write(
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    asking: &Asking<'_>,
    closed: &Closed,
    gaps: bool,
    out: &mut dyn Write,
) -> Result<(Vec<Run>, Faults)> {
    let mut out = Folded::new(out);
    let wrote = write_holding(
        (HELD_AT_MOST, gaps),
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

/// Each wire analysis of `recipe` with those stacked on it, bound over `rec`.
fn chains_of<'a>(
    registry: &'a Registry,
    rec: &Arc<Recording>,
    recipe: &'a Recipe,
    asking: &Asking<'_>,
    closed: &Closed,
) -> Result<Vec<Chain<'a>>> {
    let schemas: BTreeMap<&str, &Schema> = (recipe.analyses.iter())
        .filter_map(|a| {
            let entry = registry.find(&a.decoder, a.version)?;
            Some((a.id.as_str(), &entry.definition().schema))
        })
        .collect();
    let listed = |run: &Run| {
        let whole = asking.wanted.get(&run.name).is_some_and(Vec::is_empty);
        Listed::of(schemas[run.name.as_str()], whole)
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
            listed: runs.iter().map(listed).collect(),
            runs,
            over: false,
        });
    }
    Ok(chains)
}

fn write_holding(
    (held_at_most, gaps): (usize, bool),
    registry: &Registry,
    rec: &Arc<Recording>,
    recipe: &Recipe,
    asking: &Asking<'_>,
    closed: &Closed,
    out: &mut Folded<'_>,
) -> Result<(Vec<Run>, Faults)> {
    let place = |id: &str| recipe.analyses.iter().position(|a| a.id == id);
    let mut chains = chains_of(registry, rec, recipe, asking, closed)?;
    let rows = Rows {
        rec,
        several: asking.wanted.len() > 1,
    };
    let mut written = Written {
        out,
        held: BTreeMap::new(),
        held_at_most,
        gaps: gaps.then(|| Gaps::of(rec, &chains)),
    };
    let bar = super::bar("decode", rec);
    let entered = bar.enter();
    let mut steps = 0u64;
    // The chain furthest behind reads on.
    while let Some(c) = (chains.iter_mut().filter(|c| !c.over)).min_by_key(|c| c.reached()) {
        let more = c.bound.host.step()?;
        let Chain {
            bound,
            runs,
            listed,
            over,
        } = &mut *c;
        for (run, listed) in runs.iter_mut().zip(listed.iter_mut()) {
            let at = place(&run.name).unwrap_or(0);
            let wire = bound.host.bound(run.id).is_none();
            for item in bound.host.handed(run.id) {
                let bytes = listed.take(&run.schema, &item);
                if !run.takes(asking, &item) {
                    continue;
                }
                let texts = &mut listed.texts;
                if let Some(t) = texts.iter_mut().find(|t| t.lines.kind() == item.id.kind) {
                    t.waiting.insert(item.id, item);
                } else if texts.is_empty() && listed.has(item.id.kind) {
                    let start = run.map.axis_saturating(item.start);
                    let mut line = listed.with_bytes(rows.item(run, &item, wire), &bytes);
                    if recipe.analyses[at].decoder == "i2c" && goes_on(&item) {
                        line.says += ", then a repeated START";
                    }
                    let end = run.map.axis_saturating(item.end.unwrap_or(item.start));
                    written.held.insert((start, at, item.id, 0), (line, end));
                }
            }
        }
        *over = !more
            || asking.to.is_some_and(|t| {
                let mut writing = runs.iter().filter(|r| r.written.contains(&true));
                writing.all(|r| past(&bound.host, r, t) || bound.host.over(r.id))
            });
        for (run, Listed { texts, .. }) in runs.iter().zip(listed.iter_mut()) {
            let at = place(&run.name).unwrap_or(0);
            let settled = if *over {
                Tick::MAX
            } else {
                settled(&bound.host, run)
            };
            let several = texts.len() > 1;
            for t in texts.iter_mut() {
                let kind = &run.schema.kinds[usize::from(t.lines.kind().0)].name;
                let mut put = |(line, end, hex): (TextLine, Tick, Option<String>)| {
                    let start = run.map.axis_saturating(line.start);
                    let kind = (several || hex.is_some()).then_some(kind.as_ref());
                    let label = hex.unwrap_or(line.text);
                    let row = rows.text(run, kind, line.start, label);
                    let end = run.map.axis_saturating(end);
                    written
                        .held
                        .insert((start, at, line.at.0, line.at.1), (row, end));
                };
                while let Some(first) = t.waiting.first_entry()
                    && (first.key().anchor < settled || t.waiting.len() > held_at_most)
                {
                    let (_, item) = t.waiting.pop_first().context("the item just found")?;
                    t.push(&run.schema, &item).into_iter().for_each(&mut put);
                }
                if *over {
                    t.finish().into_iter().for_each(&mut put);
                }
            }
        }
        let next = chains.iter().filter(|c| !c.over).map(Chain::next).min();
        written.up_to(next.unwrap_or(i64::MAX))?;
        steps += 1;
        if steps.is_multiple_of(STEPS_A_BAR) {
            let reached = chains.iter().map(Chain::reached).min().unwrap_or(0);
            bar.pb_set_position(reached.clamp(0, rec.length().max(1)) as u64);
        }
    }
    while !written.held.is_empty() {
        written.write_first()?;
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

/// Writes the rows of the analyses of `rec`.
struct Rows<'a> {
    rec: &'a Recording,
    /// Whether they are of more analyses than one, so that each names its own.
    several: bool,
}

impl Rows<'_> {
    /// `item`'s, `wire` where its analysis reads the wire itself.
    fn item(&self, run: &Run, item: &Item, wire: bool) -> Line {
        let mut row = Row::of(
            &run.schema,
            &Labels::default(),
            &run.closed,
            item,
            &run.map,
            self.rec.timebase(),
            true,
        );
        if self.several {
            row.kind = row.kind.map(|k| format!("{}/{k}", run.name));
        }
        shown(row, wire && item.parent.is_none())
    }

    /// That of the line of text `label`, of kind `kind` where that needs saying.
    fn text(&self, run: &Run, kind: Option<&str>, start: Tick, label: String) -> Line {
        let kind = match (self.several, kind) {
            (true, Some(kind)) => Some(format!("{}/{kind}", run.name)),
            (true, None) => Some(run.name.clone()),
            (false, kind) => kind.map(str::to_owned),
        };
        let row = Row {
            time: escapement_tickwave_present::time(&run.map, self.rec.timebase(), start),
            ms: String::new(),
            kind,
            label,
            marked: false,
        };
        shown(row, true)
    }
}

/// Whether an I2C transfer goes on in the next, with no STOP between them: their rows look the same
/// either way.
fn goes_on(transfer: &Item) -> bool {
    let ended_by = transfer.field(i2c::ENDED_BY).map(|f| &f.value);
    transfer.id.kind == i2c::TRANSFER && ended_by == Some(&Value::Name(i2c::BY_START))
}

/// `text` for a terminal, whose words part at spaces that break.
fn plain(text: String) -> String {
    text.replace('\u{a0}', " ")
}

/// `row` as a line of a terminal.
fn shown(row: Row, starts: bool) -> Line {
    Line {
        time: plain(row.time),
        gap: None,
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
            .zip(&self.listed)
            .filter(|(r, _)| r.written.contains(&true));
        let next = writing.map(|(run, Listed { texts, .. })| {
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

    /// Bytes that share their transfer's row leave it there.
    #[test]
    fn what_a_part_shares_its_row_with_stays() {
        let registry = escapement_tickwave_decoders::recipe::registry();
        let entry = registry.find("i2c", 1).unwrap();
        let mut schema = entry.definition().schema.clone();
        let kinds = ["transfer", "address", "byte"].map(|k| schema.kind_id(k).unwrap());
        for kind in kinds {
            schema.kinds[usize::from(kind.0)].row = 0;
        }
        let listed = Listed::of(&schema, true);
        assert_eq!(kinds.map(|k| listed.has(k)), [true, false, false]);
    }

    /// A transfer takes its bytes with it once it's written, however many there are in a recording.
    #[test]
    fn bytes_are_held_until_their_transfer_closes() {
        let registry = escapement_tickwave_decoders::recipe::registry();
        let schema = &registry.find("i2c", 1).unwrap().definition().schema;
        let mut listed = Listed::of(schema, true);
        let [transfer, mut byte] = ["transfer", "byte"].map(|k| {
            let id = Id::new(schema.kind_id(k).unwrap(), 5);
            Item::new(id, 5)
        });
        byte.parent = Some(transfer.id);
        assert!(listed.take(schema, &byte).is_empty());
        assert_eq!(listed.take(schema, &transfer).len(), 1);
        assert!(listed.bytes.is_empty());
    }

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
                (held, false),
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
