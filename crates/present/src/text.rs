//! What a view writes of decoded items: the labels a track's box tries and the one the pointer
//! shows, the heading an item is given, a List row, times on the recording's axis, and what the side
//! panel writes of an item's fields, status, links and the values it could not know.

use std::collections::BTreeMap;

use escapement_tickwave_decode::{
    Field, Id, Item, KindId, Label, LabelPiece, LinkId, LinkTo, Schema, Status, Tick, Value,
};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::{format_interval, format_source_interval, plain_interval};
use escapement_tickwave_words::{Marked, of, tr, tr_in, tr_mark};

use crate::condition;

/// Labels a host gives over those the schema declares, by kind, fullest first: a track draws the
/// first that applies to its item and fits it, else none.
#[derive(Clone, Debug, Default)]
pub struct Labels {
    by_kind: Vec<(KindId, Vec<Label>)>,
}

impl Labels {
    /// `kind`'s labels in place of its schema's.
    pub fn kind(mut self, kind: KindId, labels: Vec<Label>) -> Self {
        self.by_kind.push((kind, labels));
        self
    }

    /// `kind`'s labels: the host's, else `schema`'s.
    #[inline]
    pub fn of<'s>(&'s self, schema: &'s Schema, kind: KindId) -> &'s [Label] {
        (self.by_kind.iter())
            .find(|(k, _)| *k == kind)
            .map_or_else(|| schema.labels(kind), |(_, l)| l.as_slice())
    }
}

/// The first of `first`, and it as `numbered` from 2 on, that isn't `taken`.
pub fn free_name(
    first: &str,
    numbered: impl Fn(u32) -> String,
    taken: impl Fn(&str) -> bool,
) -> String {
    let mut all = std::iter::once(first.to_owned()).chain((2..).map(numbered));
    all.find(|name| !taken(name)).unwrap_or_default()
}

/// The kinds that the labels of `schema`'s kinds `of` takes read a field of through a link.
pub(crate) fn label_targets(schema: &Schema, of: impl Fn(KindId) -> bool) -> Vec<KindId> {
    let mut out = vec![];
    let kinds = schema.kinds.iter().enumerate();
    for (_, k) in kinds.filter(|(n, _)| of(KindId(*n as u16))) {
        for l in &k.labels {
            for p in &l.0 {
                let LabelPiece::Linked { link, .. } = p else {
                    continue;
                };
                let to = k.links.get(usize::from(link.0)).map(|l| &l.to[..]);
                if let Some([LinkTo::Own(n)]) = to
                    && let Some(t) = schema.kind_id(n)
                    && !out.contains(&t)
                {
                    out.push(t);
                }
            }
        }
    }
    out
}

/// What a view heads `item` with (`Schema::heading`), from the host's labels for its kind where
/// it gives them, reading the items its links point to among `items`, its analysis's.
pub fn heading(
    schema: &Schema,
    labels: &Labels,
    items: &BTreeMap<Id, Item>,
    item: &Item,
) -> String {
    let labels = labels.of(schema, item.id.kind);
    schema.heading_from_with(labels, item, &|id| closed(items, id))
}

/// What the pointer resting on `item`'s box shows first: the first of its labels that applies
/// (`Schema::label_from`), from the host's labels for its kind where it gives them, reading the
/// items its links point to among `items`, its analysis's.
pub fn label(schema: &Schema, labels: &Labels, items: &BTreeMap<Id, Item>, item: &Item) -> String {
    let labels = labels.of(schema, item.id.kind);
    schema.label_from_with(labels, item, &|id| closed(items, id))
}

/// The labels `item`'s box tries, fullest first: each of its kind's labels that applies to it,
/// the host's where it gives them, written for it, an empty one left out. A track draws the first
/// that fits the box. Each is written only when the one before it didn't fit.
#[inline]
pub fn candidates<'a>(
    schema: &'a Schema,
    labels: &'a Labels,
    items: &'a BTreeMap<Id, Item>,
    item: &'a Item,
) -> impl Iterator<Item = String> + 'a {
    let find = move |id: &Id| closed(items, id);
    (labels.of(schema, item.id.kind).iter())
        .filter(move |l| l.applies_with(item, &find))
        .map(move |l| schema.label_text_with(l, item, &find))
        .filter(|text| !text.is_empty())
}

/// The first of `labels`, fullest first as `candidates` gives them, as `lay` lays it out, that
/// `width` says is at most `room` wide: what a box draws. Each is laid out only until one fits;
/// None where none does.
#[inline]
pub fn first_fitting<T>(
    labels: impl IntoIterator<Item = String>,
    room: f32,
    lay: impl FnMut(String) -> T,
    width: impl Fn(&T) -> f32,
) -> Option<T> {
    labels.into_iter().map(lay).find(|t| width(t) <= room)
}

/// Item `id` of `items` once it has closed: what a label naming a linked item's field reads.
#[inline]
fn closed<'a>(items: &'a BTreeMap<Id, Item>, id: &Id) -> Option<&'a Item> {
    items.get(id).filter(|i| i.status.is_some())
}

/// What a spanned field's stretch of a track's bits row tries, fullest first: its value, its
/// field's name, and the short name the field declares or the name's first three letters. Any may
/// be empty. A track draws the first that fits.
#[inline]
pub fn part_texts(schema: &Schema, item: &Item, f: &Field) -> [String; 3] {
    let decl = (schema.kind(item.id.kind)).and_then(|k| k.fields.get(usize::from(f.field.0)));
    let value = schema.value_text(item.id.kind, f.field, &f.value);
    let field = decl.map_or(String::new(), |d| d.name.to_string());
    let short = (decl.and_then(|d| d.short.as_ref()))
        .map_or_else(|| field.chars().take(3).collect(), |s| s.to_string());
    [value, field, short]
}

/// A tick of an item's timeline as a time on the recording's axis, `timebase`'s ticks a second,
/// to the axis's resolution.
pub fn time(map: &Mapping, timebase: Ratio, t: Tick) -> String {
    format_interval(map.axis_saturating(t), timebase, map.m())
}

/// The time from `from` to `to`, two ticks of an item's timeline. Taken from those ticks, not the
/// axis ticks they map to, whose rounding can differ at either end (FORMAT.md, "Sources").
pub(crate) fn interval(map: &Mapping, timebase: Ratio, from: Tick, to: Tick) -> String {
    format_source_interval(to.saturating_sub(from), timebase, map.m())
}

/// A span's start and length, the length none while it is open.
pub fn when_parts(
    map: &Mapping,
    timebase: Ratio,
    start: Tick,
    end: Option<Tick>,
) -> (String, Option<String>) {
    let long = end.map(|e| interval(map, timebase, start, e));
    (time(map, timebase, start), long)
}

/// `when_parts` as one text, "1.250 ms for 4.000 µs".
pub fn when(map: &Mapping, timebase: Ratio, start: Tick, end: Option<Tick>) -> String {
    match when_parts(map, timebase, start, end) {
        (time, Some(duration)) => tr!("{time} for {duration}", time, duration),
        (time, None) => time,
    }
}

/// What a reader is told of an item's end where `cut` kept its decoder from seeing it. Held to
/// testdata/view/ends.json.
pub fn cut_label(cut: escapement_tickwave_decode::CutBy) -> &'static str {
    match cut {
        escapement_tickwave_decode::CutBy::Gap => tr!("end not recorded (gap)"),
        escapement_tickwave_decode::CutBy::RecordingEnd => {
            tr!("end not recorded (recording ended)")
        }
        escapement_tickwave_decode::CutBy::TooDense => tr!("end not decoded (too many edges)"),
        // One of a later kind: its end is still not known.
        _ => tr!("end not known"),
    }
}

/// What a reader is told where an exact window leaves an item's end unresolved.
pub const END_UNKNOWN: Marked = tr_mark!("end not yet known");

/// Whether to mark the end as unknown. A later SWD request can close a WAIT run before the view.
#[inline]
pub fn unknown_end(item: &Item, provisional: bool) -> bool {
    item.end.is_none() && item.status.is_none() && !provisional
}

/// The box's hover text, with times when available and a note if the end is unknown.
pub fn hover(
    label: String,
    map: &Mapping,
    timebase: Option<Ratio>,
    item: &Item,
    provisional: bool,
) -> String {
    let mut text = match timebase {
        Some(tb) => format!(
            "{label}\n{}",
            when(map, tb, item.start, item.recorded_end())
        ),
        None => label,
    };
    if let Some(cut) = item.cut {
        text.push('\n');
        text.push_str(cut_label(cut));
    } else if unknown_end(item, provisional) {
        text.push('\n');
        text.push_str(of(END_UNKNOWN));
    }
    text
}

/// A row of the List tab: an item's start, its kind's name where the list names each row's kind,
/// its heading, and whether it holds a condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub time: String,
    /// Its start in milliseconds as a plain ASCII number, as the List's Copy writes it.
    pub ms: String,
    pub kind: Option<String>,
    pub label: String,
    pub marked: bool,
}

impl Row {
    /// The row of `item`, an item of the analysis `schema` declares whose items are `items`,
    /// headed from `labels`, its start on the axis `map` places it on, whose ticks are
    /// `timebase`'s. `kinds` where the list names each row's kind.
    pub fn of(
        schema: &Schema,
        labels: &Labels,
        items: &BTreeMap<Id, Item>,
        item: &Item,
        map: &Mapping,
        timebase: Ratio,
        kinds: bool,
    ) -> Self {
        Self {
            label: heading(schema, labels, items, item),
            marked: condition(item),
            ..Self::at(schema, item.id.kind, item.start, map, timebase, kinds)
        }
    }

    /// A row of kind `kind` starting at `start`, with no label yet.
    pub(crate) fn at(
        schema: &Schema,
        kind: KindId,
        start: Tick,
        map: &Mapping,
        timebase: Ratio,
        kinds: bool,
    ) -> Self {
        Self {
            time: time(map, timebase, start),
            ms: plain_interval(map.axis_saturating(start), timebase, map.m(), "ms")
                .unwrap_or_default(),
            label: String::new(),
            kind: (kinds.then(|| schema.kind(kind)).flatten()).map(|k| k.name.to_string()),
            marked: false,
        }
    }

    /// The row as one line, its parts two spaces apart: what a screen reader reads of it.
    pub fn line(&self) -> String {
        match &self.kind {
            Some(k) => format!("{}  {k}  {}", self.time, self.label),
            None => format!("{}  {}", self.time, self.label),
        }
    }

    /// The row as the List's Copy writes it: its start in milliseconds as a plain number, its
    /// kind where the list names it, its label, and "!" where it holds a condition,
    /// tab-separated, with no line end. `header` names its columns.
    pub fn tabbed(&self) -> String {
        let mark = if self.marked { "!" } else { "" };
        match &self.kind {
            Some(k) => format!("{}\t{k}\t{}\t{mark}", self.ms, self.label),
            None => format!("{}\t{}\t{mark}", self.ms, self.label),
        }
    }

    /// The line naming each column `tabbed` writes, the kind's where the list names it.
    pub fn header(kinds: bool) -> &'static str {
        match kinds {
            true => "time (ms)\tkind\tlabel\tmarked",
            false => "time (ms)\tlabel\tmarked",
        }
    }
}

/// An item's status where it isn't complete: incomplete and why, or open.
pub fn status(schema: &Schema, item: &Item) -> Option<String> {
    match item.status {
        Some(Status::Complete) => None,
        Some(Status::Incomplete(c)) => {
            let why = schema.causes.get(usize::from(c.0)).map_or("?", |w| w);
            Some(tr!("incomplete: {why}", why))
        }
        _ => Some(tr_in!("an item's state", "open").to_owned()),
    }
}

/// The name `item`'s kind declares for field `f`, "?" where it declares none.
pub fn field_name(schema: &Schema, item: &Item, f: &Field) -> String {
    (schema.kind(item.id.kind))
        .and_then(|k| k.fields.get(usize::from(f.field.0)))
        .map_or_else(|| "?".to_owned(), |d| d.name.to_string())
}

/// An item's fields without a span and with a value known, as name and value.
pub fn flat_fields(schema: &Schema, item: &Item) -> Vec<(String, String)> {
    (item.fields.iter())
        .filter(|f| f.span.is_none() && !matches!(f.value, Value::Unknown { .. }))
        .map(|f| {
            let value = schema.value_text(item.id.kind, f.field, &f.value);
            (field_name(schema, item, f), value)
        })
        .collect()
}

/// A spanned field's section heading: its name and its value, "?" where it is not known.
pub fn part_title(schema: &Schema, item: &Item, f: &Field) -> String {
    let field = field_name(schema, item, f);
    let value = match f.value {
        Value::Unknown { .. } => "?".to_owned(),
        _ => schema.value_text(item.id.kind, f.field, &f.value),
    };
    match value.as_str() {
        "" => field,
        v => format!("{field}  {v}"),
    }
}

/// The values an item could not know, one sentence for each reason and need, naming the fields
/// it holds for.
pub fn unknowns(schema: &Schema, item: &Item) -> Vec<String> {
    let mut by: BTreeMap<(u16, Option<u16>), Vec<String>> = BTreeMap::new();
    for f in &item.fields {
        if let Value::Unknown { reason, needs } = f.value {
            let key = (reason.0, needs.map(|n| n.0));
            by.entry(key).or_default().push(field_name(schema, item, f));
        }
    }
    (by.into_iter())
        .map(|((reason, needs), fields)| {
            let why = schema.reasons.get(usize::from(reason)).map_or("?", |w| w);
            let need = needs.and_then(|n| schema.needs.get(usize::from(n)));
            let fields = fields.join(", ");
            match need {
                Some(need) => tr!("{fields} unknown: {why}; needs {need}", fields, why, need),
                None => tr!("{fields} unknown: {why}", fields, why),
            }
        })
        .collect()
}

/// The role `item`'s kind declares for its link `link`, "?" where it declares none.
pub fn link_role<'s>(schema: &'s Schema, item: &Item, link: LinkId) -> &'s str {
    (schema.kind(item.id.kind))
        .and_then(|k| k.links.get(usize::from(link.0)))
        .map_or("?", |d| &d.role)
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_decode::{
        Cause, CutBy, FieldDecl, FieldId, FieldType, KindDecl, Need, Reason, Span,
    };

    /// The words for an end the recording doesn't hold are testdata/view/ends.json's, which the
    /// web viewer's copies are held to too.
    #[test]
    fn the_words_for_an_end_not_recorded_are_the_shared_tables() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/view/ends.json");
        let table: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut checked = 0;
        for group in table["tests"].as_array().unwrap() {
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                let words = match row["fn"].as_str().unwrap() {
                    "cut_label" => {
                        let code = row["args"]["cut"].as_str().unwrap();
                        let cut = [CutBy::Gap, CutBy::RecordingEnd, CutBy::TooDense]
                            .into_iter()
                            .find(|c| c.code() == code);
                        cut_label(cut.unwrap_or_else(|| panic!("[{i}]: no cut {code}")))
                    }
                    other => panic!("[{i}]: ends.json has no {other}"),
                };
                assert_eq!(words, row["expect"], "[{i}]");
                checked += 1;
            }
        }
        assert_eq!(checked, 3);
    }

    /// A box draws the fullest of its labels that fits its room, laying each out only until one
    /// does: as wide as the room fits, a point less doesn't.
    #[test]
    fn a_box_draws_the_fullest_label_that_fits_laying_each_out_only_until_one_does() {
        let labels = ["READ 0x1234", "READ", "R"].map(String::from);
        let measured = std::cell::RefCell::new(Vec::new());
        let lay = |s: String| {
            measured.borrow_mut().push(s.clone());
            s
        };
        // Six points a character.
        let width = |s: &String| s.chars().count() as f32 * 6.0;
        let fit = |room: f32| first_fitting(labels.clone(), room, lay, width);
        assert_eq!(fit(66.0).as_deref(), Some("READ 0x1234"));
        assert_eq!(fit(65.0).as_deref(), Some("READ"));
        assert_eq!(fit(6.0).as_deref(), Some("R"));
        assert_eq!(fit(5.0), None);
        assert_eq!(
            measured.take(),
            [
                "READ 0x1234",
                "READ 0x1234",
                "READ",
                "READ 0x1234",
                "READ",
                "R",
                "READ 0x1234",
                "READ",
                "R",
            ]
        );
    }

    /// An item of kind 0 of a schema whose fields are `fields`, holding `values` in field order.
    fn item(values: Vec<Value>) -> Item {
        let mut item = Item::new(Id::new(KindId(0), 0), 0);
        item.fields = (values.into_iter().enumerate())
            .map(|(k, v)| Field::new(FieldId(k as u16), v))
            .collect();
        item
    }

    /// A row's Copy text: its start in milliseconds as a plain number, its kind only where the
    /// list names it, and its mark's column whether or not it is marked, under a header naming
    /// each column.
    #[test]
    fn a_rows_copy_text_is_its_columns_tab_separated() {
        let row = |kind: Option<&str>, marked| Row {
            time: "1.250\u{a0}ms".into(),
            ms: "1.250".into(),
            kind: kind.map(Into::into),
            label: "Read DP 0x00: OK".into(),
            marked,
        };
        assert_eq!(
            row(Some("transfer"), true).tabbed(),
            "1.250\ttransfer\tRead DP 0x00: OK\t!"
        );
        assert_eq!(row(None, false).tabbed(), "1.250\tRead DP 0x00: OK\t");
        assert_eq!(Row::header(true), "time (ms)\tkind\tlabel\tmarked");
        assert_eq!(Row::header(false), "time (ms)\tlabel\tmarked");
    }

    /// A start in milliseconds as a plain ASCII number, to the axis's tick: no unit, no no-break
    /// space, a hyphen for a minus.
    #[test]
    fn a_plain_interval_is_ascii_in_its_unit() {
        use escapement_tickwave_view::format::model::Ratio;
        let ns = Ratio::integer(1_000_000_000).unwrap();
        let one = Ratio::integer(1).unwrap();
        assert_eq!(
            plain_interval(377_094_557, ns, one, "ms").as_deref(),
            Some("377.094557")
        );
        assert_eq!(
            plain_interval(-1_500, ns, one, "ms").as_deref(),
            Some("-0.001500")
        );
        assert_eq!(plain_interval(1, ns, one, "parsec"), None);
    }

    /// Fields unknown for one reason and need share a sentence naming them all; another need, or
    /// none, takes a sentence of its own.
    #[test]
    fn the_values_an_item_could_not_know_read_one_sentence_a_reason_and_need() {
        let fields = ["a", "b", "c", "d"].map(|n| FieldDecl::new(n, FieldType::Bool));
        let schema = Schema::new(vec![KindDecl::new("x").with_fields(fields.to_vec())])
            .with_reasons(["not sampled"])
            .with_needs(["a clock", "the reset"]);
        let unknown = |needs| Value::Unknown {
            reason: Reason(0),
            needs,
        };
        let i = item(vec![
            unknown(Some(Need(0))),
            unknown(Some(Need(1))),
            unknown(Some(Need(0))),
            unknown(None),
        ]);
        assert_eq!(
            unknowns(&schema, &i),
            [
                "d unknown: not sampled",
                "a, c unknown: not sampled; needs a clock",
                "b unknown: not sampled; needs the reset",
            ]
        );
    }

    /// A box tries its kind's labels fullest first, the host's in place of the schema's, passing
    /// over one that names a field the item lacks and one that writes nothing.
    #[test]
    fn a_box_tries_the_labels_that_apply_and_write_something() {
        let fields = vec![
            FieldDecl::new("p", FieldType::Phase),
            FieldDecl::new("w", FieldType::Word { bits: 8 }),
            FieldDecl::new("n", FieldType::Bool),
        ];
        let schema = Schema::new(vec![KindDecl::new("x").with_fields(fields)]);
        let i = item(vec![Value::Phase, Value::Word { value: 42, bits: 8 }]);
        let host = Labels::default().kind(
            KindId(0),
            vec![
                Label::default().field(FieldId(0)),
                Label::default().text("n ").field(FieldId(2)),
                Label::default().text("w ").field(FieldId(1)),
                Label::default().text("x"),
            ],
        );
        let tried: Vec<String> = candidates(&schema, &host, &BTreeMap::new(), &i).collect();
        assert_eq!(tried, ["w 0x2A", "x"]);
    }

    /// A part tries its value, its field's name, then the short name the field declares, else the
    /// name's first three letters.
    #[test]
    fn a_part_tries_its_value_its_name_then_a_short_name() {
        let fields = vec![
            FieldDecl::new("parity", FieldType::Bool),
            FieldDecl::new("request", FieldType::Bool).with_short("req"),
        ];
        let schema = Schema::new(vec![KindDecl::new("x").with_fields(fields)]);
        let i = item(vec![Value::Bool(true), Value::Bool(false)]);
        assert_eq!(
            part_texts(&schema, &i, &i.fields[0]),
            ["1", "parity", "par"]
        );
        assert_eq!(
            part_texts(&schema, &i, &i.fields[1]),
            ["0", "request", "req"]
        );
    }

    #[test]
    fn a_status_reads_complete_incomplete_with_its_cause_or_open() {
        let schema = Schema::new(vec![KindDecl::new("x")]).with_causes(["cut short"]);
        let mut i = item(vec![]);
        assert_eq!(status(&schema, &i).as_deref(), Some("open"));
        i.status = Some(Status::Complete);
        assert_eq!(status(&schema, &i).as_deref(), None);
        i.status = Some(Status::Incomplete(Cause(0)));
        assert_eq!(
            status(&schema, &i).as_deref(),
            Some("incomplete: cut short")
        );
    }

    /// A heading passes over a label that shows a value the item could not know; the pointer's
    /// label writes it, with a question mark.
    #[test]
    fn a_heading_passes_over_an_unknown_value_the_pointers_label_writes() {
        let fields = vec![
            FieldDecl::new("w", FieldType::Word { bits: 8 }),
            FieldDecl::new("n", FieldType::Bool),
        ];
        let schema = Schema::new(vec![KindDecl::new("x").with_fields(fields)]).with_reasons(["r"]);
        let unknown = Value::Unknown {
            reason: Reason(0),
            needs: None,
        };
        let i = item(vec![unknown, Value::Bool(true)]);
        let host = Labels::default().kind(
            KindId(0),
            vec![
                Label::default().text("w ").field(FieldId(0)),
                Label::default().text("n ").field(FieldId(1)),
            ],
        );
        let items = BTreeMap::new();
        assert_eq!(heading(&schema, &host, &items, &i), "n 1");
        assert_eq!(label(&schema, &host, &items, &i), "w ?");
    }

    /// A span reads its start, then its length; an open one its start alone.
    #[test]
    fn a_span_reads_its_start_then_its_length() {
        let ns = Ratio::integer(1_000_000_000).unwrap();
        let map = Mapping::IDENTITY;
        assert_eq!(
            when(&map, ns, 1_250, Some(5_250)),
            "1.250\u{a0}µs for 4.000\u{a0}µs"
        );
        assert_eq!(when(&map, ns, 1_250, None), "1.250\u{a0}µs");
    }

    /// By exact fractions, 1,000 ticks of a 1 GS/s source stretched 100 ppm last 1000.1 ns, and
    /// shrunk 100 ppm 999.9 ns, whose last digit is a tenth. The axis ticks of 9,999 and 10,999 lie
    /// 1,001 and 999 apart. A move changes nothing.
    #[test]
    fn a_length_is_the_sources_ticks_not_the_axis_ticks_apart() {
        let ns = Ratio::integer(1_000_000_000).unwrap();
        for (num, length) in [(10_001, "1.000\u{a0}µs"), (9_999, "999.9\u{a0}ns")] {
            let m = Ratio::new(num, 10_000).unwrap();
            for map in [Mapping::new(0, 0, m), Mapping::new(-3, 7, m)] {
                let text = when(&map, ns, 9_999, Some(10_999));
                assert!(text.ends_with(&format!(" for {length}")), "{map:?}: {text}");
            }
        }
    }

    /// The flat fields are those with no span whose value is known.
    #[test]
    fn the_flat_fields_leave_out_a_spanned_field_and_an_unknown_value() {
        let fields = ["a", "b", "c"].map(|n| FieldDecl::new(n, FieldType::Bool));
        let schema =
            Schema::new(vec![KindDecl::new("x").with_fields(fields.to_vec())]).with_reasons(["r"]);
        let mut i = item(vec![
            Value::Bool(true),
            Value::Bool(false),
            Value::Unknown {
                reason: Reason(0),
                needs: None,
            },
        ]);
        i.fields[1].span = Some(Span { start: 0, end: 4 });
        assert_eq!(flat_fields(&schema, &i), [("a".to_owned(), "1".to_owned())]);
    }
}
