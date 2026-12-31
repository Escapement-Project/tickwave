//! The side panel's Selected tab, as text: what it shows of an item, whichever view draws it.

use std::collections::BTreeMap;

use escapement_tickwave_decode::{
    Element, ElementType, Field, FieldId, Id, Item, Ref, Schema, SeqId, Span, Status, Tick, Value,
    citation,
};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_words::{of, tr};

use crate::text::interval;
use crate::{
    END_UNKNOWN, Found, Labels, field_name, flat_fields, heading, link_role, part_title, status,
    time, unknowns, when, when_parts,
};

/// The most elements a part's section lists; the rest are counted.
pub const ELEMENTS_AT_MOST: usize = 64;

/// One analysis as a panel reads it: its id, which citations name it by; its name, as its track
/// shows it; its schema, the labels its track draws it with, its items, the analysis it is stacked
/// on by its place among the panel's, and where its items' ticks lie on the recording's axis.
pub struct Panelled<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub schema: &'a Schema,
    pub labels: &'a Labels,
    pub items: &'a BTreeMap<Id, Item>,
    pub reads: Option<usize>,
    pub map: Mapping,
}

/// What the Selected tab shows of an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    /// Its kind's name, which previous and next step through.
    pub kind: String,
    pub heading: String,
    /// When it starts, and how long it is where its end is recorded.
    pub when: (String, Option<String>),
    /// None where it is complete.
    pub status: Option<String>,
    pub cut: Option<escapement_tickwave_decode::CutBy>,
    /// Why its track marks it, outlined in the attention ink and marked along its row zoomed out,
    /// where it is a condition (`condition`).
    pub marked: Option<String>,
    pub citation: String,
    /// Its unspanned fields with a value, as name and value.
    pub fields: Vec<(String, String)>,
    /// Its spanned fields, each a section.
    pub parts: Vec<Part>,
    /// The values it could not know, a sentence for each reason.
    pub unknowns: Vec<String>,
    pub links: Vec<Link>,
    /// The items stacked on it that read it, as many as the index found.
    pub readers: Vec<Reader>,
    /// How many more read it than are listed.
    pub more_readers: Option<String>,
    pub previous: Option<Id>,
    pub next: Option<Id>,
    /// An index is still reading its store: its neighbours and readers may be missing.
    pub reading: bool,
}

/// A spanned field's section: its title, its span, and the role that drives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub field: FieldId,
    pub title: String,
    pub span: Option<Span>,
    pub when: Option<String>,
    pub driver: Option<String>,
}

/// A link: its role, the citation of the item it names, and that item, by its analysis's place,
/// where the panel holds that analysis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub role: String,
    pub citation: String,
    pub target: Option<(usize, Id)>,
    /// The item it names in words, where the panel holds it: its analysis's name, its kind and its
    /// fullest label, as "the SWD transfer Read AP 0x0C: OK".
    pub name: Option<String>,
}

/// An item that reads the selected one: "read as AP read DRW 0x...  (ADIv5, its request)", and its
/// fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reader {
    pub analysis: usize,
    pub id: Id,
    pub title: String,
    pub fields: Vec<(String, String)>,
    pub span: Span,
}

/// Item `item` of analysis `a` among `analyses`, its neighbours and readers as `found` gives them,
/// on an axis of `timebase`'s ticks.
pub fn selected(
    analyses: &[Panelled<'_>],
    found: &Found,
    a: usize,
    item: &Item,
    timebase: Ratio,
) -> Selected {
    let an = &analyses[a];
    let schema = an.schema;
    let parts = (item.fields.iter())
        .filter(|f| f.span.is_some())
        .map(|f| Part {
            field: f.field,
            title: part_title(schema, item, f),
            span: f.span,
            when: f
                .span
                .map(|s| when(&an.map, timebase, s.start, Some(s.end))),
            driver: (f.driver)
                .and_then(|d| schema.roles.get(usize::from(d.0)).map(|r| r.to_string())),
        })
        .collect();
    let links = (item.links.iter())
        .map(|&(l, ref r)| {
            let (citation, target) = link_to(analyses, a, r);
            let name = target.and_then(|(b, id)| {
                let to = analyses.get(b)?;
                let linked = to.items.get(&id)?;
                let kind = &to.schema.kind(linked.id.kind)?.name;
                let label = heading(to.schema, to.labels, to.items, linked);
                // An item with no label of its own is headed by its kind.
                Some(match label == kind.as_ref() {
                    true => tr!("the {name} {kind}", name = to.name, kind),
                    false => tr!("the {name} {kind} {label}", name = to.name, kind, label),
                })
            });
            Link {
                role: link_role(schema, item, l).to_owned(),
                citation,
                target,
                name,
            }
        })
        .collect();
    let readers = (found.readers.iter())
        .filter_map(|&(b, id, link)| {
            let rb = analyses.get(b)?;
            let reader = rb.items.get(&id)?;
            let title = tr!(
                "read as {label}  ({name}, its {role})",
                label = heading(rb.schema, rb.labels, rb.items, reader),
                name = rb.name,
                role = link_role(rb.schema, reader, link)
            );
            Some(Reader {
                analysis: b,
                id,
                title,
                fields: flat_fields(rb.schema, reader),
                span: span_of(reader),
            })
        })
        .collect();
    Selected {
        kind: (schema.kind(item.id.kind))
            .map_or_else(|| tr!("item").to_owned(), |k| k.name.to_string()),
        heading: heading(schema, an.labels, an.items, item),
        when: when_parts(&an.map, timebase, item.start, item.recorded_end()),
        status: status(schema, item),
        cut: item.cut,
        marked: marked(item),
        citation: citation(an.id, schema, &item.id),
        fields: flat_fields(schema, item),
        parts,
        unknowns: unknowns(schema, item),
        links,
        readers,
        more_readers: found.more_readers(),
        previous: found.previous,
        next: found.next,
        reading: found.reading,
    }
}

/// Why an item's track marks it, where it is a condition: cut short, a value decoding couldn't
/// know, or both.
fn marked(item: &Item) -> Option<String> {
    let short = matches!(item.status, Some(Status::Incomplete(_)));
    let unknown = (item.fields.iter()).any(|f| matches!(f.value, Value::Unknown { .. }));
    let why = match (short, unknown) {
        (true, true) => tr!(
            "Marked on its track: decoding cut it short, and it holds a value decoding couldn't know."
        ),
        (true, false) => tr!("Marked on its track: decoding cut it short."),
        (false, true) => tr!("Marked on its track: it holds a value decoding couldn't know."),
        (false, false) => return None,
    };
    Some(why.to_owned())
}

/// An item's span, an open one's at its start.
pub fn span_of(item: &Item) -> Span {
    Span {
        start: item.start,
        end: item.end.unwrap_or(item.start),
    }
}

/// Where a link of an item of analysis `a` goes: its citation, and the item it names by its
/// analysis, where the panel holds that analysis.
pub fn link_to(analyses: &[Panelled<'_>], a: usize, r: &Ref) -> (String, Option<(usize, Id)>) {
    let an = &analyses[a];
    match (r, an.reads) {
        (Ref::Own(id), _) => (citation(an.id, an.schema, id), Some((a, *id))),
        (Ref::Upstream(id), Some(u)) => match analyses.get(u) {
            Some(up) => (citation(up.id, up.schema, id), Some((u, *id))),
            None => (format!("upstream {}", id.anchor), None),
        },
        (Ref::Upstream(id), None) => (format!("upstream {}", id.anchor), None),
        _ => ("?".to_owned(), None),
    }
}

/// Whether the bits `all` of the word `value` came lowest first. None where it isn't a word of as many
/// bits, or reads the same both ways.
fn lowest_first(value: &Value, all: &[Element]) -> Option<bool> {
    let &Value::Word { value, bits } = value else {
        return None;
    };
    if all.len() != usize::from(bits) || all.len() > 64 || all.iter().any(|e| e.value > 1) {
        return None;
    }
    let read = |v: u64, e: &Element| v << 1 | u64::from(e.value);
    let (highest, lowest) = (all.iter().fold(0, read), all.iter().rev().fold(0, read));
    (highest != lowest && (highest == value || lowest == value)).then_some(lowest == value)
}

/// A part's elements, where its field has a sequence of its name: what each is called, its value, and
/// its time from the part's start, at most `ELEMENTS_AT_MOST`; and how many more it holds. One without
/// a name is called by its place. Where that, or its name, is a number, a word's bits have those of
/// their places in the word.
pub fn part_elements(
    schema: &Schema,
    map: &Mapping,
    timebase: Ratio,
    item: &Item,
    f: &Field,
) -> (Vec<(String, String, String)>, usize) {
    let field = field_name(schema, item, f);
    let kind = schema.kind(item.id.kind);
    let Some((k, decl)) =
        kind.and_then(|k| (k.sequences.iter().enumerate()).find(|(_, s)| s.name == field))
    else {
        return (vec![], 0);
    };
    let offset = |from: Tick, to: Tick| {
        let sign = if to < from { "" } else { "+" };
        format!("{sign}{}", interval(map, timebase, from, to))
    };
    let all = item.seq(SeqId(k as u16));
    let lowest_first = lowest_first(&f.value, all);
    let shown = (all.iter().enumerate().take(ELEMENTS_AT_MOST))
        .map(|(n, e)| {
            let value = match &decl.element {
                ElementType::Name(names) => names
                    .get(usize::from(e.value))
                    .map_or_else(|| "?".to_owned(), |v| v.to_string()),
                of => of.figure(e.value),
            };
            // From the part's start, which the section's line gives in full.
            let at = match f.span {
                Some(span) => offset(span.start, e.at),
                None => time(map, timebase, e.at),
            };
            let name = match (decl.names.get(n), lowest_first) {
                (Some(name), _) if name.parse::<usize>().is_err() => name.to_string(),
                (_, Some(true)) => n.to_string(),
                (_, Some(false)) => (all.len() - 1 - n).to_string(),
                (Some(name), None) => name.to_string(),
                (None, None) => n.to_string(),
            };
            (name, value, at)
        })
        .collect();
    (shown, all.len().saturating_sub(ELEMENTS_AT_MOST))
}

impl Selected {
    /// Says that the recording doesn't hold its end.
    pub fn end_unknown(&mut self) {
        self.status = Some(of(END_UNKNOWN).to_owned());
    }

    /// What the tab shows as lines of text: what its sections hold when closed, and none of their
    /// elements.
    pub fn as_text(&self) -> String {
        let when = match &self.when {
            (time, Some(duration)) => tr!("{time} for {duration}", time, duration),
            (time, None) => time.clone(),
        };
        let status = self.status.clone();
        let status = status.unwrap_or_else(|| tr!("complete").to_owned());
        let mut lines = vec![self.heading.clone(), when, status];
        if let Some(cut) = self.cut {
            lines.push(crate::cut_label(cut).into());
        }
        lines.push(self.citation.clone());
        lines.extend(self.marked.iter().cloned());
        lines.extend((self.fields.iter()).map(|(n, v)| format!("{n}  {v}")));
        lines.extend(self.parts.iter().map(|p| p.title.clone()));
        lines.extend(self.unknowns.iter().cloned());
        lines.extend((self.links.iter()).map(|l| format!("{}  {}", l.role, l.citation)));
        lines.extend(self.readers.iter().map(|r| r.title.clone()));
        lines.extend(self.more_readers.iter().cloned());
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_decode::{
        FieldDecl, FieldType, KindDecl, KindId, LinkDecl, LinkId, LinkTo, SeqDecl, Value,
    };

    fn item(kind: u16, anchor: Tick, values: Vec<Value>) -> Item {
        let mut item = Item::new(Id::new(KindId(kind), anchor), anchor);
        item.end = Some(anchor + 100);
        item.fields = (values.into_iter().enumerate())
            .map(|(k, v)| Field::new(FieldId(k as u16), v))
            .collect();
        item
    }

    /// A condition's track marks it, and the tab says why: cut short, a value decoding couldn't
    /// know, or both; an item that is neither says nothing.
    #[test]
    fn a_condition_says_why_its_track_marks_it() {
        let unknown = || Value::Unknown {
            reason: escapement_tickwave_decode::Reason(0),
            needs: None,
        };
        let mut short = item(0, 10, vec![Value::Bool(true)]);
        short.status = Some(Status::Incomplete(escapement_tickwave_decode::Cause(0)));
        let mut both = item(0, 10, vec![unknown()]);
        both.status = short.status;
        let cases = [
            (item(0, 10, vec![Value::Bool(true)]), None),
            (short, Some("Marked on its track: decoding cut it short.")),
            (
                item(0, 10, vec![unknown()]),
                Some("Marked on its track: it holds a value decoding couldn't know."),
            ),
            (
                both,
                Some(
                    "Marked on its track: decoding cut it short, and it holds a value decoding \
                     couldn't know.",
                ),
            ),
        ];
        for (i, want) in cases {
            assert_eq!(marked(&i).as_deref(), want);
            assert_eq!(marked(&i).is_some(), crate::condition(&i));
        }
    }

    /// An element's time from its part's start is its source's ticks apart, on either side of it: by
    /// exact fractions, 1,000 ticks of a 1 GS/s source shrunk 100 ppm last 999.9 ns, where the axis
    /// ticks lie 1,000 apart before it and 999 after.
    #[test]
    fn an_elements_time_from_its_parts_start_is_the_sources_ticks() {
        let schema = Schema::new(vec![
            KindDecl::new("word")
                .with_fields(vec![FieldDecl::new("data", FieldType::Phase)])
                .with_sequences(vec![SeqDecl::new("data", ElementType::Bit)]),
        ]);
        let mut i = item(0, 9_999, vec![Value::Phase]);
        let cell = Span { start: 0, end: 0 };
        i.fields[0].span = Some(Span {
            start: 9_999,
            end: 10_999,
        });
        let at = |at| Element { at, cell, value: 1 };
        i.seqs = vec![(SeqId(0), vec![at(8_999), at(10_999)])];
        let map = Mapping::new(0, 0, Ratio::new(9_999, 10_000).unwrap());
        let ns = Ratio::integer(1_000_000_000).unwrap();
        let (elements, _) = part_elements(&schema, &map, ns, &i, &i.fields[0]);
        let times: Vec<&str> = elements.iter().map(|e| e.2.as_str()).collect();
        assert_eq!(times, ["\u{2212}999.9\u{a0}ns", "+999.9\u{a0}ns"]);
        let mut wide = schema;
        wide.kinds[0].sequences[0].element = ElementType::Lines(8);
        i.seqs[0].1[0].value = 0xA5;
        let (elements, _) = part_elements(&wide, &map, ns, &i, &i.fields[0]);
        let values: Vec<&str> = elements.iter().map(|e| e.1.as_str()).collect();
        assert_eq!(values, ["A5", "1"], "several lines in hex");
        wide.kinds[0].sequences[0].names = vec!["start".into()];
        let (elements, _) = part_elements(&wide, &map, ns, &i, &i.fields[0]);
        let names: Vec<&str> = elements.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(names, ["start", "1"], "its place where it has no name");
    }

    /// A bit has the number of its place in the word, whichever end was sent first. A word that reads the
    /// same both ways goes by what its decoder calls them, and a name that is no number stands.
    #[test]
    fn a_words_bits_are_numbered_by_their_places_in_it() {
        let schema = |names: &[&'static str]| {
            let data = FieldDecl::new("data", FieldType::Word { bits: 4 });
            let bits = SeqDecl::new("data", ElementType::Bit).with_names(names.iter().copied());
            let word = KindDecl::new("word").with_fields(vec![data]);
            Schema::new(vec![word.with_sequences(vec![bits])])
        };
        let (none, highest, words) = (
            schema(&[]),
            schema(&["3", "2", "1", "0"]),
            schema(&["go", "RnW", "A2", "A3"]),
        );
        let called = |schema: &Schema, value, sent: [u8; 4]| {
            let mut i = item(0, 0, vec![value]);
            let cell = Span { start: 0, end: 0 };
            i.seqs = vec![(
                SeqId(0),
                sent.map(|value| Element { at: 0, cell, value }).into(),
            )];
            let ns = Ratio::integer(1_000_000_000).unwrap();
            let map = Mapping::new(0, 0, Ratio::integer(1).unwrap());
            let (elements, _) = part_elements(schema, &map, ns, &i, &i.fields[0]);
            elements.into_iter().map(|e| e.0).collect::<Vec<_>>()
        };
        let word = |value| Value::Word { value, bits: 4 };
        for schema in [&none, &highest] {
            assert_eq!(
                called(schema, word(0b0001), [0, 0, 0, 1]),
                ["3", "2", "1", "0"]
            );
            assert_eq!(
                called(schema, word(0b1000), [0, 0, 0, 1]),
                ["0", "1", "2", "3"]
            );
        }
        assert_eq!(
            called(&none, word(0b0110), [0, 1, 1, 0]),
            ["0", "1", "2", "3"]
        );
        assert_eq!(
            called(&highest, word(0b0110), [0, 1, 1, 0]),
            ["3", "2", "1", "0"]
        );
        assert_eq!(
            called(&words, word(0b0001), [0, 0, 0, 1]),
            ["go", "RnW", "A2", "A3"]
        );
        // A word its bits don't make, or none, says nothing of their order.
        assert_eq!(
            called(&none, word(0b0101), [0, 0, 0, 1]),
            ["0", "1", "2", "3"]
        );
        assert_eq!(
            called(&highest, Value::Phase, [1, 0, 0, 0]),
            ["3", "2", "1", "0"]
        );
    }

    /// An item is cited by its analysis's id and read as by its name; a link to the analysis it is
    /// stacked on names that analysis's item; and the text holds what the tab shows, in order.
    #[test]
    fn an_item_is_cited_by_its_analysis_id_and_read_as_by_its_name() {
        let lower = Schema::new(vec![
            KindDecl::new("transfer").with_fields(vec![FieldDecl::new("ack", FieldType::Bool)]),
        ]);
        let upper = Schema::new(vec![KindDecl::new("access").with_links(vec![
            LinkDecl::new(
                "request",
                vec![LinkTo::Upstream(escapement_tickwave_decode::name(
                    "transfer",
                ))],
            ),
        ])]);
        let low = item(0, 1_000, vec![Value::Bool(true)]);
        let mut high = item(0, 1_000, vec![]);
        high.links = vec![(LinkId(0), Ref::Upstream(low.id))];
        let (lows, highs) = (
            BTreeMap::from([(low.id, low.clone())]),
            BTreeMap::from([(high.id, high.clone())]),
        );
        let labels = Labels::default();
        let map = Mapping::IDENTITY;
        let analyses = [
            Panelled {
                id: "wire",
                name: "SWD",
                schema: &lower,
                labels: &labels,
                items: &lows,
                reads: None,
                map,
            },
            Panelled {
                id: "adi",
                name: "ADIv5",
                schema: &upper,
                labels: &labels,
                items: &highs,
                reads: Some(0),
                map,
            },
        ];
        let found = Found {
            previous: None,
            next: None,
            readers: vec![(1, high.id, LinkId(0))],
            read_by: 3,
            reading: false,
        };
        let tb = Ratio::integer(1_000_000_000).unwrap();
        let sel = selected(&analyses, &found, 0, &low, tb);
        assert_eq!(sel.citation, "wire/transfer/1000");
        assert_eq!(sel.kind, "transfer");
        assert_eq!(sel.readers.len(), 1);
        assert!(
            sel.readers[0].title.contains("(ADIv5, its request)"),
            "{}",
            sel.readers[0].title
        );
        assert_eq!(sel.more_readers.as_deref(), Some("and 2 more that read it"));
        let up = selected(
            &analyses,
            &Found {
                readers: vec![],
                read_by: 0,
                ..found
            },
            1,
            &high,
            tb,
        );
        assert_eq!(
            up.links,
            [Link {
                role: "request".into(),
                citation: "wire/transfer/1000".into(),
                target: Some((0, low.id)),
                // Headed by its kind, which has no label here: the kind once.
                name: Some("the SWD transfer".into()),
            }]
        );
        let text = sel.as_text();
        let lines: Vec<&str> = text.lines().collect();
        let (start, long) = &sel.when;
        let when = format!("{start} for {}", long.as_deref().expect("its end"));
        assert_eq!(
            lines[..4],
            [
                sel.heading.as_str(),
                when.as_str(),
                sel.status.as_deref().unwrap_or("complete"),
                "wire/transfer/1000"
            ]
        );
        assert_eq!(lines.last(), Some(&"and 2 more that read it"));
    }
}
