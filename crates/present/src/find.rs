//! Finds decoded items by what a reader types: words that a label or a value holds, in the order
//! they stand along a row of the track.

use std::collections::{BTreeMap, HashMap};

use escapement_tickwave_decode::{Id, Item, Schema, Tick, Value};

use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;

use crate::condition;
use crate::text::{self, Labels};

/// The most matches a find holds.
pub const FOUND_AT_MOST: usize = 10_000;

/// The most words a query holds: the rest of a longer one is dropped.
const WORDS_AT_MOST: usize = 31;

/// How many items of its row a match shows, from its first.
const SHOWN_AT_MOST: usize = 8;

/// What a reader typed: words split at spaces, and each character of a quoted text by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    words: Vec<Word>,
    /// Bit `n` says that no item may take only the first `n` words: punctuation keeps word `n` with
    /// the one before it.
    within: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Word {
    /// Digits after `0x`, lower case and without leading zeros: it matches a value alone, however
    /// many digits that's written with.
    Hex(String),
    /// Lower case: it matches a word it begins, or a part of one after its punctuation ("reset"
    /// in "test-logic-reset"), and any digits of a hex value.
    Part(String),
    /// A byte of quoted text.
    Byte(u8),
}

/// The punctuation that ends a word of a label.
const ENDS: &str = ",;:()";

/// The words of a label or of what a reader typed, so a label pasted finds what it heads: lower
/// case, without the spaces and the punctuation between them.
fn words(text: &str) -> impl Iterator<Item = String> {
    let ends = |c: char| c.is_whitespace() || ENDS.contains(c);
    let of = text.split(ends).filter(|w| !w.is_empty());
    of.map(str::to_lowercase)
}

/// The digits of a word written in hex, without leading zeros; None for any other word.
fn hex(word: &str) -> Option<&str> {
    let digits = word.strip_prefix("0x")?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| digits.trim_start_matches('0'))
}

impl Query {
    /// The query `typed` spells; None where it holds no word.
    pub fn parse(typed: &str) -> Option<Self> {
        let mut query = vec![];
        let mut within = 0;
        // A quote left open runs to the end, as one is while it's being typed.
        for (k, part) in typed.split('"').enumerate() {
            if k % 2 == 1 {
                query.extend(part.bytes().map(Word::Byte));
                continue;
            }
            // Split at each mark, which keeps the words either side of it to one item.
            for (n, piece) in part.split(|c| ENDS.contains(c)).enumerate() {
                let before = query.len();
                query.extend(words(piece).map(|w| match hex(&w) {
                    Some(d) => Word::Hex(d.to_owned()),
                    None => Word::Part(w),
                }));
                if n > 0 {
                    within |= joined(&query, before, within);
                }
            }
        }
        query.truncate(WORDS_AT_MOST);
        (!query.is_empty()).then_some(Self {
            words: query,
            within,
        })
    }
}

/// The places within one item that a mark before word `at` of `query` makes, `within` holding those
/// of the marks before it: there, and back to the word that begins what the item says, as "Write"
/// does in "Write 0x1A, ACK". The word after an earlier mark ends another item's, as the first ACK
/// in "0x50, ACK 0x1A, ACK", unless it counts the next, as in "0x1A, 3 bytes, NACK". None between
/// two hex values, which a mark lists.
fn joined(query: &[Word], at: usize, within: u32) -> u32 {
    let is_hex = |k: usize| matches!(query.get(k), Some(Word::Hex(_)));
    if at == 0 || at >= query.len().min(WORDS_AT_MOST) || (is_hex(at - 1) && is_hex(at)) {
        return 0;
    }
    let mut places = 1 << at;
    let mut k = at - 1;
    while k > 0 {
        let Word::Part(before) = &query[k - 1] else {
            break;
        };
        if within >> (k - 1) & 1 == 1 && !before.starts_with(|c: char| c.is_ascii_digit()) {
            break;
        }
        places |= 1 << k;
        k -= 1;
    }
    places
}

/// Whether `part` begins `word`, or a part of it after its punctuation; or is among the digits of a
/// hex value.
fn begins(word: &str, part: &str) -> bool {
    hex(word).is_some_and(|digits| digits.contains(part))
        || (word.match_indices(part)).any(|(at, _)| !word[..at].ends_with(char::is_alphanumeric))
}

/// What an item says, as a query reads it.
struct Said {
    /// Its label's words, then those of the values its label leaves out, lower case.
    words: Vec<String>,
    /// The bytes of its text, where its kind declares a field as text.
    text: Vec<u8>,
}

fn said(schema: &Schema, item: &Item, label: &str) -> Said {
    let mut said: Vec<String> = words(label).collect();
    let kind = item.id.kind;
    for f in &item.fields {
        let value: Vec<String> = words(&schema.value_text(kind, f.field, &f.value)).collect();
        if !value.is_empty() && !said.windows(value.len()).any(|w| w == value) {
            said.extend(value);
        }
    }
    let text = (schema.kind(kind).and_then(|k| k.text))
        .and_then(|f| item.field(f))
        .map(|f| match &f.value {
            &Value::Word { value, bits: 1..=8 } => vec![value as u8],
            Value::Bits { bytes, .. } => bytes.to_vec(),
            _ => vec![],
        });
    Said {
        words: said,
        text: text.unwrap_or_default(),
    }
}

impl Said {
    /// How many of `query` from its first it takes, in order.
    fn takes(&self, query: &[Word]) -> usize {
        let (mut words, mut text) = (self.words.iter(), &self.text[..]);
        let mut in_text = false;
        (query.iter())
            .take_while(|q| match q {
                Word::Hex(d) => words.any(|w| hex(w) == Some(d)),
                Word::Part(p) => words.any(|w| begins(w, p)),
                // The bytes of a text stand side by side.
                Word::Byte(b) => {
                    let at = match in_text {
                        true => (text.first() == Some(b)).then_some(0),
                        false => text.iter().position(|t| t == b),
                    };
                    in_text = true;
                    at.is_some_and(|at| {
                        text = &text[at + 1..];
                        true
                    })
                }
            })
            .count()
    }
}

/// A place the query matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// The first item that takes a word of it.
    pub id: Id,
    pub start: Tick,
    /// Where the last item that takes a word of it ends; None while that isn't known.
    pub end: Option<Tick>,
    /// Whether an item that takes a word of it holds a condition.
    pub marked: bool,
    /// What it says: the label of each item from the first, as many as took a word and, where they
    /// have a parent, those after them in it, `SHOWN_AT_MOST` in all.
    pub says: String,
    /// How many items `says` names.
    shown: usize,
}

impl Match {
    /// `item` alone, which says `says`.
    pub(crate) fn of(item: &Item, says: String) -> Self {
        Self {
            id: item.id,
            start: item.start,
            end: item.end,
            marked: condition(item),
            says,
            shown: 1,
        }
    }

    /// Its row of the List: as an item's (`Row::of`), headed by what it says.
    pub fn row(&self, schema: &Schema, map: &Mapping, timebase: Ratio, kinds: bool) -> text::Row {
        text::Row {
            label: self.says.clone(),
            marked: self.marked,
            ..text::Row::at(schema, self.id.kind, self.start, map, timebase, kinds)
        }
    }
}

/// A match begun: bit `n` of `taken` says that its items so far take the first `n` words.
struct Begun {
    of: Match,
    taken: u32,
}

/// One row of a track as the items come: what's begun or still being shown in one parent.
#[derive(Default)]
struct Row {
    parent: Option<Id>,
    begun: Vec<Begun>,
    /// Matches by their place that go on naming what follows them.
    showing: Vec<usize>,
}

/// Finds a query's matches among one analysis's items, taken in order of their starts.
pub struct Finder {
    query: Query,
    rows: HashMap<usize, Row>,
    found: Vec<Match>,
}

impl Finder {
    pub fn new(query: Query) -> Self {
        Self {
            query,
            rows: HashMap::new(),
            found: vec![],
        }
    }

    /// The matches so far, in the order they were completed.
    pub fn found(&self) -> &[Match] {
        &self.found
    }

    /// Whether it holds as many as it may: it finds no more.
    pub fn full(&self) -> bool {
        self.found.len() >= FOUND_AT_MOST
    }

    /// Takes in `item`, among `items` of `schema`, which `labels` head.
    pub fn take(
        &mut self,
        schema: &Schema,
        labels: &Labels,
        items: &BTreeMap<Id, Item>,
        item: &Item,
    ) {
        let label = text::heading(schema, labels, items, item);
        let said = said(schema, item, &label);
        let (query, within) = (&self.query.words[..], self.query.within);
        let row = schema.kind(item.id.kind).map_or(0, |k| k.row);
        let row = self.rows.entry(row).or_default();
        if row.parent != item.parent {
            *row = Row {
                parent: item.parent,
                ..Row::default()
            };
        }
        let short = || {
            text::candidates(schema, labels, items, item)
                .last()
                .unwrap_or_else(|| label.clone())
        };
        let found = &mut self.found;
        row.showing.retain(|&k| {
            let m = &mut found[k];
            m.says = format!("{} {}", m.says, short());
            m.shown += 1;
            m.shown < SHOWN_AT_MOST
        });
        row.begun.push(Begun {
            of: Match::of(item, label.clone()),
            taken: 1,
        });
        let newest = row.begun.len() - 1;
        let mut k = 0;
        // Of those this item completes, the one that began last: the others hold it whole.
        let mut shortest = None;
        row.begun.retain_mut(|b| {
            let mut taken = 0u32;
            for n in (0..query.len()).filter(|n| b.taken >> n & 1 == 1) {
                let takes = said.takes(&query[n..]);
                taken |= ((1u32 << takes) - 1) << (n + 1);
            }
            taken &= !within;
            b.taken = taken;
            b.of.end = item.end;
            b.of.marked |= condition(item);
            if k != newest && taken != 0 && b.of.shown < SHOWN_AT_MOST {
                b.of.says = format!("{} {}", b.of.says, short());
                b.of.shown += 1;
            }
            k += 1;
            let whole = taken >> query.len() & 1 == 1;
            if whole {
                shortest = Some(b.of.clone());
            }
            taken != 0 && !whole
        });
        if let Some(m) = shortest.filter(|_| found.len() < FOUND_AT_MOST) {
            if item.parent.is_some() && m.shown < SHOWN_AT_MOST {
                row.showing.push(found.len());
            }
            found.push(m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_decode::{
        Field, FieldDecl, FieldId, FieldType, KindDecl, KindId, Label, Reason,
    };

    const TRANSFER: KindId = KindId(0);
    const ADDRESS: KindId = KindId(1);
    const BYTE: KindId = KindId(2);
    const NOTE: KindId = KindId(3);

    /// A bus as the I2C decoder says one: a transfer over its address and bytes, on one row, and
    /// notes on a row below.
    fn schema() -> Schema {
        let word = |name: &'static str| FieldDecl::new(name, FieldType::Word { bits: 8 });
        let name = |name: &'static str, of: [&'static str; 2]| {
            FieldDecl::new(name, FieldType::Name(of.map(Into::into).to_vec()))
        };
        let to = || {
            Label::default()
                .field(FieldId(0))
                .text(" ")
                .field(FieldId(1))
        };
        let data = || Label::default().field(FieldId(0));
        let ack = || name("ack", ["ACK", "NACK"]);
        Schema::new(vec![
            KindDecl::new("transfer")
                .with_fields(vec![name("direction", ["Write", "Read"]), word("address")])
                .with_labels(vec![to()]),
            KindDecl::new("address")
                .with_parents(["transfer"])
                .with_row(1)
                .with_fields(vec![
                    name("direction", ["Write", "Read"]),
                    word("address"),
                    ack(),
                ])
                .with_labels(vec![to().text(", ").field(FieldId(2)), to()]),
            KindDecl::new("byte")
                .with_parents(["transfer"])
                .with_row(1)
                .with_fields(vec![word("data"), ack()])
                .with_labels(vec![data().text(", ").field(FieldId(1)), data()])
                .with_text(FieldId(0)),
            KindDecl::new("held")
                .with_parents(["transfer"])
                .with_row(2)
                .with_labels(vec![Label::default().text("Clock held")]),
        ])
    }

    fn item(kind: KindId, at: Tick, parent: Option<Id>, values: &[Value]) -> Item {
        let mut item = Item::new(Id::new(kind, at), at);
        item.parent = parent;
        item.fields = (values.iter().enumerate())
            .map(|(k, v)| Field::new(FieldId(k as u16), v.clone()))
            .collect();
        item
    }

    /// The items of one transfer for each of `transfers`, a hundred ticks apart: whether it reads,
    /// its address and its bytes, ten ticks apart, a held clock beside the first.
    fn bus(transfers: &[(bool, u64, &[u8])]) -> Vec<Item> {
        let (word, name) = (|value| Value::Word { value, bits: 8 }, |n| Value::Name(n));
        let mut out = vec![];
        for (k, &(reads, address, bytes)) in transfers.iter().enumerate() {
            let at = k as Tick * 100;
            let way = name(u16::from(reads));
            let id = Id::new(TRANSFER, at);
            out.push(item(TRANSFER, at, None, &[way.clone(), word(address)]));
            out.push(item(
                ADDRESS,
                at + 1,
                Some(id),
                &[way, word(address), name(0)],
            ));
            for (n, &b) in bytes.iter().enumerate() {
                let at = at + 10 * (n as Tick + 1);
                out.push(item(BYTE, at, Some(id), &[word(u64::from(b)), name(0)]));
                if n == 0 {
                    out.push(item(NOTE, at + 1, Some(id), &[]));
                }
            }
        }
        out
    }

    /// What `typed` finds among `items`.
    fn matches(items: &[Item], typed: &str) -> Vec<Match> {
        let schema = schema();
        let by: BTreeMap<Id, Item> = items.iter().map(|i| (i.id, i.clone())).collect();
        let mut finder = Finder::new(Query::parse(typed).unwrap());
        for item in items {
            finder.take(&schema, &Labels::default(), &by, item);
        }
        finder.found().to_vec()
    }

    /// Where each match starts and what it says.
    fn find(items: &[Item], typed: &str) -> Vec<(Tick, String)> {
        let found = matches(items, typed).into_iter();
        found.map(|m| (m.start, m.says)).collect()
    }

    fn starts(items: &[Item], typed: &str) -> Vec<Tick> {
        find(items, typed).into_iter().map(|(t, _)| t).collect()
    }

    const CODEC: &[(bool, u64, &[u8])] = &[
        (false, 0x1a, &[0x20, 0x03]),
        (false, 0x50, &[0x20, 0x20, 0x13]),
        (true, 0x1a, &[0x20]),
        (false, 0x1a, &[0x07, 0x20]),
        (false, 0x1a, &[0x20, 0x13]),
    ];

    /// Every write to register 0x20 of the device at 0x1A: the words follow one another along a
    /// row, so a data byte of 0x20 is none, nor is another device's or a read. A row says what was
    /// written, and a note between two bytes stands on a row of its own.
    #[test]
    fn the_words_typed_match_items_side_by_side_on_a_row() {
        let bus = bus(CODEC);
        assert_eq!(
            find(&bus, "write 0x1a 0x20"),
            [
                (1, "Write 0x1A, ACK 0x20 0x03".to_owned()),
                (401, "Write 0x1A, ACK 0x20 0x13".to_owned()),
            ]
        );
        assert_eq!(starts(&bus, "0x1A 0x20"), [1, 201, 401]);
        assert_eq!(starts(&bus, "0x20 0x20 0x13"), [110]);
        assert_eq!(starts(&bus, "0x20 0x13"), [120, 410]);
        assert_eq!(starts(&bus, "0x20 0x03 0x50"), [] as [Tick; 0]);
        assert_eq!(starts(&bus, "held"), [11, 111, 211, 311, 411]);
        // Words of one item stand in its label's order, its punctuation aside.
        assert_eq!(starts(&bus, "0x50 ack 0x20"), [101]);
        assert_eq!(starts(&bus, "ack 0x50"), [] as [Tick; 0]);
        // A label as it is shown.
        assert_eq!(starts(&bus, "Write 0x50, ACK"), [101]);
        // Commas between bytes list them.
        assert_eq!(starts(&bus, "0x20, 0x20, 0x13"), [110]);
    }

    /// Punctuation keeps the words around it to one item, so a label pasted from the List finds
    /// that label, and none that two neighbours spell between them.
    #[test]
    fn a_label_typed_with_its_punctuation_matches_one_item() {
        let within = |typed| Query::parse(typed).unwrap().within;
        assert_eq!(within("Read 0x1A, 3 bytes, NACK"), 0b11110);
        assert_eq!(within("0x1A 0x20, 0x30"), 0);
        let (word, name) = (|value| Value::Word { value, bits: 8 }, |n| Value::Name(n));
        let rows: Vec<Item> = [
            (false, 0x1a, 1),
            (false, 0x50, 0),
            (true, 0x1a, 0),
            (false, 0x1a, 0),
        ]
        .iter()
        .enumerate()
        .map(|(k, &(reads, address, ack))| {
            let of = [name(u16::from(reads)), word(address), name(ack)];
            item(ADDRESS, k as Tick * 100, None, &of)
        })
        .collect();
        assert_eq!(starts(&rows, "Write 0x1A, ACK"), [300]);
        assert_eq!(starts(&rows, "write 0x1a: ack"), [300]);
        assert_eq!(starts(&rows, "Write 0x1A, ACK Write"), [] as [Tick; 0]);
        // Without it, neighbours may share the words.
        assert_eq!(starts(&rows, "Write 0x1A ACK"), [0, 100, 300]);
        assert_eq!(starts(&rows, "0x50, ACK 0x1A, ACK"), [100]);
    }

    /// An item takes as few of the words as leaves the rest to those after it: here the address
    /// could take both of the first two.
    #[test]
    fn an_item_leaves_a_word_to_the_next_where_the_rest_need_it() {
        let bus = bus(&[(false, 0x1a, &[0x1a, 0x20])]);
        assert_eq!(starts(&bus, "write 0x1a 0x20"), [1]);
    }

    /// Of the runs one item completes, the shortest is the match: the write before a write to 0x50
    /// says "write" too, and isn't one.
    #[test]
    fn a_match_holds_no_shorter_one() {
        let rows: Vec<Item> = [(false, 0x1a), (false, 0x50), (true, 0x50), (false, 0x50)]
            .iter()
            .enumerate()
            .map(|(k, &(reads, address))| {
                let word = Value::Word {
                    value: address,
                    bits: 8,
                };
                let of = [Value::Name(u16::from(reads)), word, Value::Name(0)];
                item(ADDRESS, k as Tick * 100, None, &of)
            })
            .collect();
        assert_eq!(starts(&rows, "write 0x50"), [100, 300]);
        assert_eq!(starts(&rows, "0x50 write 0x50"), [200]);
        assert_eq!(starts(&rows, "0x50 0x50"), [100, 200]);
    }

    /// A match goes on naming the items after it in its transfer, eight in all.
    #[test]
    fn a_match_shows_what_follows_it() {
        let bus = bus(&[(false, 0x1a, &[1, 2, 3, 4, 5, 6, 7, 8, 9]), (false, 2, &[])]);
        let says = |typed: &str| find(&bus, typed)[0].1.clone();
        assert_eq!(
            says("0x1a ack"),
            "Write 0x1A, ACK 0x01 0x02 0x03 0x04 0x05 0x06 0x07"
        );
        assert_eq!(says("0x07 0x08"), "0x07, ACK 0x08 0x09");
    }

    /// A match ends with the last item that takes a word of it, and is marked where one that does
    /// is, not by one it goes on to name.
    #[test]
    fn a_match_spans_and_is_marked_by_the_items_that_match() {
        let mut bus = bus(&[(false, 0x1a, &[1, 2, 3])]);
        for item in &mut bus {
            item.end = Some(item.start + 5);
        }
        let second = bus.iter_mut().find(|i| i.start == 20).unwrap();
        second.fields[1].value = Value::Unknown {
            reason: Reason(0),
            needs: None,
        };
        let one = |typed: &str| matches(&bus, typed).remove(0);
        assert_eq!(
            (one("0x1a 0x01").end, one("0x1a 0x01").marked),
            (Some(15), false)
        );
        let two = one("0x01 0x02");
        assert_eq!((two.end, two.marked), (Some(25), true));
        assert!(!one("0x03").marked);
        let row = two.row(
            &schema(),
            &Mapping::IDENTITY,
            Ratio::new(1_000_000, 1).unwrap(),
            true,
        );
        assert_eq!(row.tabbed(), "0.010\tbyte\t0x01, ACK 0x02 0x03\t!");
        assert_eq!(row.time, "10\u{a0}µs");
    }

    /// A value in hex matches by what it's worth, and no other way; any other word where one holds
    /// it, whatever its case.
    #[test]
    fn hex_matches_by_value_and_a_word_by_its_letters() {
        let bus = bus(&[(false, 0x1a, &[0x02, 0x20]), (true, 0x02, &[0xac])]);
        assert_eq!(starts(&bus, "0x2"), [10, 100, 101]);
        assert_eq!(starts(&bus, "0x0020"), [20]);
        assert_eq!(starts(&bus, "REA"), [100, 101]);
        // An acknowledge, and 0xAC.
        assert_eq!(starts(&bus, "ac").len(), 5);
        // A word from its start, or from that of a part of it.
        assert!(begins("test-logic-reset", "reset") && begins("nack", "nac"));
        assert!(!begins("nack", "ack"));
    }

    /// Quoted text is its characters, a byte each, one after another.
    #[test]
    fn quoted_text_matches_the_bytes_that_spell_it() {
        let bus = bus(&[
            (false, 0x50, b"reboot"),
            (false, 0x50, b"bo"),
            (false, 0x50, b"ot"),
        ]);
        assert_eq!(starts(&bus, "\"boot\""), [30]);
        assert_eq!(starts(&bus, "\"boo"), [30]);
        assert_eq!(starts(&bus, "\"o"), [40, 50, 120, 210]);
    }

    /// An item of several bytes holds a text only where its bytes stand side by side.
    #[test]
    fn quoted_text_matches_a_run_of_bytes_inside_one_item() {
        let line = FieldDecl::new("line", FieldType::Bits { max: 64 });
        let schema = Schema::new(vec![
            KindDecl::new("line")
                .with_fields(vec![line])
                .with_labels(vec![Label::default().field(FieldId(0))])
                .with_text(FieldId(0)),
        ]);
        let said = |text: &[u8]| {
            let bits = 8 * text.len() as u32;
            let bytes = text.to_vec().into();
            let item = item(KindId(0), 0, None, &[Value::Bits { bytes, bits }]);
            let mut finder = Finder::new(Query::parse("\"boot\"").unwrap());
            let by = BTreeMap::from([(item.id, item.clone())]);
            finder.take(&schema, &Labels::default(), &by, &item);
            finder.found().len()
        };
        assert_eq!(said(b"reboot"), 1);
        assert_eq!(said(b"by oath"), 0);
        assert_eq!(said(b"boo out"), 0);
    }

    #[test]
    fn nothing_typed_is_no_query() {
        for typed in ["", "  ", "\"", "\"\""] {
            assert_eq!(Query::parse(typed), None, "{typed:?}");
        }
    }
}
