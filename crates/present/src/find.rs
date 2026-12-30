//! Finds decoded items by what a reader types: words that a label or a value holds, in the order
//! they stand along a row of the track. A note's words and a channel's name are found by the same
//! (`Query::matches`), and a time typed is one to go to (`typed_time`): the cases both viewers keep
//! to are in testdata/view/find.json. `decoding::Running::find_matches` looks through a whole capture.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use escapement_tickwave_decode::{Id, Item, KindDecl, KindId, Schema, Store, Tick, Value};

use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::time;

use crate::condition;
use crate::text::{self, Labels};

/// The most rows a search holds (`decoding::Search`).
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
    /// Whether any was typed: it is read as a label, where a value has to stand right after its word.
    marked: bool,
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
        let (mut within, mut marked) = (0, false);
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
                    marked = true;
                }
            }
        }
        query.truncate(WORDS_AT_MOST);
        (!query.is_empty()).then_some(Self {
            words: query,
            within,
            marked,
        })
    }

    /// Whether `text` alone holds all of it, in order: a note's words, or a channel's name as the
    /// view shows it.
    pub fn matches(&self, text: &str) -> bool {
        let words: Vec<String> = words(text).collect();
        let said = Said {
            headed: words.len(),
            words,
            text: text.as_bytes().to_vec(),
        };
        said.takes(self, 0) >> (self.words.len() - 1) & 1 == 1
    }
}

/// The tick on the axis that a find goes to where a reader typed a time with its unit, as "260.3
/// ms", in a recording `length` ticks long. None for anything else, a number alone among it.
pub fn typed_time(typed: &str, timebase: Ratio, length: i64) -> Option<i64> {
    let at = time::to_ticks(&time::typed_time(typed, "")?, timebase)?;
    (0..=length).contains(&at).then_some(at)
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
    /// Its label's words, `headed` of them, then those of the values its label leaves out, lower case.
    words: Vec<String>,
    headed: usize,
    /// The bytes of its text, where its kind declares a field as text.
    text: Vec<u8>,
}

fn said(schema: &Schema, item: &Item, label: &str) -> Said {
    let mut said: Vec<String> = words(label).collect();
    let headed = said.len();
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
        headed,
        text: text.unwrap_or_default(),
    }
}

impl Said {
    /// How many words of `query` it may take, in order from its word `from`: bit `n` for the first
    /// `n + 1`. A match's first item, whose `from` is 0, is taken from anywhere in what it says. One after
    /// it is taken from where that begins, up to its first value.
    fn takes(&self, query: &Query, from: usize) -> u32 {
        let marked = query.marked;
        let query = &query.words[from..];
        let values = || self.words.iter().map(|w| hex(w));
        let begun = values().position(|v| v.is_some()).filter(|_| from > 0);
        let (mut at, mut text, mut in_text) = (0, &self.text[..], false);
        let mut may = 0;
        for (n, q) in query.iter().enumerate() {
            let end = begun.filter(|_| n == 0).map_or(self.words.len(), |k| k + 1);
            let then = match query.get(n + 1) {
                Some(Word::Hex(d)) => Some(d.as_str()),
                _ => None,
            };
            let (next, alone) = match q {
                Word::Hex(d) => self.word(|w| hex(w) == Some(d), then, at..end, usize::MAX, false),
                Word::Part(p) => self.word(|w| begins(w, p), then, at..end, 1, !marked),
                // The bytes of a text stand side by side, or begin where this one's end.
                Word::Byte(b) => {
                    let from = match in_text {
                        true => (text.first() == Some(b)).then_some(0),
                        false => (0..text.len()).find(|&at| stands(&query[n..], &text[at..])),
                    };
                    in_text = true;
                    text = from.map_or(&[], |from| &text[from + 1..]);
                    (from.map(|_| at), true)
                }
            };
            let Some(next) = next else { break };
            if !matches!(q, Word::Byte(_)) {
                at = next + 1;
            }
            may |= u32::from(alone) << n;
        }
        may
    }

    /// The first of its words `among` those that `is` one asked for, with the value `then` typed after it;
    /// and whether a match's next item may take that. It may not where this one's label has a value within
    /// `reach` words of that word: that is the word's own, and has to be `then`, or one `later` in the item.
    fn word(
        &self,
        is: impl Fn(&str) -> bool,
        then: Option<&str>,
        among: Range<usize>,
        reach: usize,
        later: bool,
    ) -> (Option<usize>, bool) {
        let mut those = among.filter(|&k| is(&self.words[k]));
        let Some(then) = then else {
            return (those.next(), true);
        };
        let own = |k: usize| {
            let after = self.words[..self.headed].iter().skip(k + 1);
            after.take(reach).find_map(|w| hex(w))
        };
        let holds = |k: usize| self.words[k..].iter().skip(1).any(|w| hex(w) == Some(then));
        let found = those.find(|&k| own(k).is_none_or(|v| v == then || later && holds(k)));
        (found, found.is_some_and(|k| own(k).is_none()))
    }
}

/// Whether the bytes `query` begins with stand at the start of `text`, or as many as it has.
fn stands(query: &[Word], text: &[u8]) -> bool {
    let mut same = query.iter().zip(text).map_while(|(q, t)| match q {
        Word::Byte(b) => Some(b == t),
        _ => None,
    });
    same.all(|same| same)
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
    /// How much of `says` is the first item's.
    own: usize,
}

impl Match {
    /// `item` alone, which says `says`.
    pub(crate) fn of(item: &Item, says: String) -> Self {
        Self {
            id: item.id,
            start: item.start,
            end: item.end,
            marked: condition(item),
            own: says.len(),
            says,
            shown: 1,
        }
    }

    /// What the first item says (`text::heading`), without those named after it.
    pub fn own(&self) -> &str {
        &self.says[..self.own]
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

/// Which items a list has rows of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowsOf {
    /// The place of their analysis.
    pub lane: usize,
    pub kinds: Vec<KindId>,
    /// Only those that hold a condition (`condition`).
    pub marked: bool,
}

impl RowsOf {
    /// Every item of the analysis at place `lane`, of so many kinds.
    pub fn every(lane: usize, kinds: usize) -> Self {
        Self {
            lane,
            kinds: (0..kinds).map(|n| KindId(n as u16)).collect(),
            marked: false,
        }
    }
}

/// What a finder looks for.
#[derive(Clone, Debug)]
pub(crate) enum Question {
    /// Items of an error kind (`KindDecl::error`).
    Errors,
    Words(Query),
    /// The items that a list has rows of, which `Finder::kept` has, and all of these kinds, which
    /// their labels name.
    Rows(RowsOf, Vec<KindId>),
}

impl Question {
    /// Whether an item of `schema`'s kind `id` may be, or be part of, what it looks for.
    pub fn asks(&self, schema: &Schema, id: KindId) -> bool {
        match self {
            Self::Errors => schema.kind(id).is_some_and(|kind| kind.error),
            Self::Words(_) => true,
            Self::Rows(rows, named) => rows.kinds.contains(&id) || named.contains(&id),
        }
    }

    /// The kinds of `schema` it asks for.
    pub fn asked<'a>(&'a self, schema: &'a Schema) -> impl Iterator<Item = &'a KindDecl> {
        (schema.kinds.iter().enumerate())
            .filter(|(k, _)| self.asks(schema, KindId(*k as u16)))
            .map(|(_, kind)| kind)
    }
}

/// Finds what a question asks for among one analysis's items, taken in order of their starts.
pub(crate) struct Finder {
    question: Question,
    rows: HashMap<usize, Row>,
    found: Vec<Match>,
    /// The items of `Question::Rows`.
    kept: Store,
    /// The errors a reader expects, which aren't among those found, each with how many came by.
    expected: Vec<(Expected, usize)>,
}

/// Errors that a reader expects of one analysis: all of a kind, or those that say this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Expected {
    Kind(KindId),
    Words(String),
}

impl Expected {
    pub fn holds(&self, kind: KindId, says: &str) -> bool {
        match self {
            Self::Kind(k) => *k == kind,
            Self::Words(words) => words == says,
        }
    }
}

impl Finder {
    pub fn new(question: Question) -> Self {
        Self {
            question,
            rows: HashMap::new(),
            found: vec![],
            kept: Store::default(),
            expected: vec![],
        }
    }

    /// The items of the kinds asked for, where the question is of those.
    pub fn kept(&self) -> &Store {
        &self.kept
    }

    /// Those, which it lets go of.
    pub fn take_kept(&mut self) -> Store {
        std::mem::take(&mut self.kept)
    }

    /// Keeps `item`, of a piece that ends at `end`. One longer than a piece comes open, and is kept
    /// as though it ended with it. Its elements, of which a piece holds only its own, are left out.
    pub fn keep(&mut self, item: &Item, end: Tick) {
        if let Question::Rows(rows, named) = &self.question
            && rows.marked
            && !condition(item)
            && !named.contains(&item.id.kind)
        {
            return;
        }
        let mut item = item.clone();
        item.seqs = vec![];
        item.end.get_or_insert(end.max(item.start));
        self.kept.put_closed(item);
    }

    /// Lets go of the errors found that `of` holds, and passes over those to come.
    pub fn expect(&mut self, of: Expected) {
        let before = self.found.len();
        self.found.retain(|m| !of.holds(m.id.kind, &m.says));
        self.expected.push((of, before - self.found.len()));
    }

    /// How many of those `of` holds came by, where a reader expects them.
    pub fn expected(&self, of: &Expected) -> usize {
        let of = self.expected.iter().find(|(e, _)| e == of);
        of.map_or(0, |&(_, n)| n)
    }

    /// The matches so far, in the order they were completed: the first `FOUND_AT_MOST` to start,
    /// once none is `begun`, and maybe a few after those.
    pub fn found(&self) -> &[Match] {
        &self.found
    }

    /// Where the earliest match begun starts, which the items to come may complete.
    pub fn begun(&self) -> Option<Tick> {
        let begun = self.rows.values().flat_map(|r| &r.begun);
        begun.map(|b| b.of.start).min()
    }

    /// Whether nothing it takes now would be among the first `FOUND_AT_MOST`.
    pub fn full(&self) -> bool {
        self.found.len() >= FOUND_AT_MOST && self.begun().is_none()
    }

    /// Takes in `item`, among `items` of `schema`, which `labels` head: one of a kind the question
    /// asks for.
    pub fn take(
        &mut self,
        schema: &Schema,
        labels: &Labels,
        items: &BTreeMap<Id, Item>,
        item: &Item,
    ) {
        let label = text::heading(schema, labels, items, item);
        let full = self.found.len() >= FOUND_AT_MOST;
        let Question::Words(query) = &self.question else {
            let mut expected = self.expected.iter_mut();
            if let Some((_, n)) = expected.find(|(e, _)| e.holds(item.id.kind, &label)) {
                *n += 1;
            } else if !full {
                self.found.push(Match::of(item, label));
            }
            return;
        };
        let said = said(schema, item, &label);
        let (many, within) = (query.words.len(), query.within);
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
        let newest = row.begun.len();
        // Full, it begins no more, but those begun start before some it holds.
        if !full {
            row.begun.push(Begun {
                of: Match::of(item, label.clone()),
                taken: 1,
            });
        }
        let mut k = 0;
        // Of those this item completes, the one that began last: the others hold it whole.
        let mut shortest = None;
        row.begun.retain_mut(|b| {
            let mut taken = 0u32;
            for n in (0..many).filter(|n| b.taken >> n & 1 == 1) {
                taken |= said.takes(query, n) << (n + 1);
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
            let whole = taken >> many & 1 == 1;
            if whole {
                shortest = Some(b.of.clone());
            }
            taken != 0 && !whole
        });
        if let Some(m) = shortest {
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
    use serde_json::json;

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
        let mut finder = Finder::new(Question::Words(Query::parse(typed).unwrap()));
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
        // Nor do they without it: the second's address comes before its ACK.
        assert_eq!(starts(&rows, "Write 0x1A ACK"), [300]);
        assert_eq!(starts(&rows, "0x50, ACK 0x1A, ACK"), [100]);
    }

    /// An item takes as few of the words as leaves the rest to those after it: here the address
    /// could take both of the first two.
    #[test]
    fn an_item_leaves_a_word_to_the_next_where_the_rest_need_it() {
        let bus = bus(&[(false, 0x1a, &[0x1a, 0x20])]);
        assert_eq!(starts(&bus, "write 1a 0x20"), [1]);
        // This write has a value, and it isn't followed by 0x20.
        assert_eq!(starts(&bus, "write 0x1a 0x20"), [] as [Tick; 0]);
    }

    /// Messages that say their values by name, as SMBus's do. A value typed after a word is one that its
    /// message says after it, never the next message's; typed with the label's punctuation, it is that
    /// word's own.
    #[test]
    fn a_value_is_found_by_the_word_before_it() {
        let word = |name: &'static str| FieldDecl::new(name, FieldType::Word { bits: 8 });
        let field = |n| FieldId(n);
        let label = (Label::default().text("Write Byte ").field(field(0)))
            .text(", command ")
            .field(field(1))
            .text(": ")
            .field(field(2));
        let kind = KindDecl::new("message")
            .with_fields(vec![word("address"), word("command"), word("written")])
            .with_labels(vec![label]);
        let schema = Schema::new(vec![kind]);
        let sent = [
            [0x1a, 0x20, 0x03],
            [0x1a, 0x22, 0x20],
            [0x1a, 0x05, 0x7f],
            [0x50, 0x20, 0x13],
            [0x20, 0x07, 0x1a],
            [0x1a, 0x20, 0x13],
        ];
        let items = sent.iter().enumerate().map(|(k, of)| {
            let values = of.map(|value| Value::Word { value, bits: 8 });
            item(KindId(0), k as Tick * 100, None, &values)
        });
        let items: Vec<Item> = items.collect();
        let by: BTreeMap<Id, Item> = items.iter().map(|i| (i.id, i.clone())).collect();
        let starts = |typed: &str| -> Vec<Tick> {
            let mut finder = Finder::new(Question::Words(Query::parse(typed).unwrap()));
            for item in &items {
                finder.take(&schema, &Labels::default(), &by, item);
            }
            finder.found().iter().map(|m| m.start).collect()
        };
        assert_eq!(starts("Write Byte 0x1A, command 0x20"), [0, 500]);
        assert_eq!(starts("0x1A, command 0x20"), [0, 500]);
        assert_eq!(starts("command 0x20:"), [0, 300, 500]);
        assert_eq!(starts("command 0x20"), [0, 100, 300, 500]);
        assert_eq!(starts("write 0x20"), [0, 100, 300, 400, 500]);
        assert_eq!(starts("byte 0x20"), [0, 100, 300, 400, 500]);
        assert_eq!(starts("byte 0x20,"), [400]);
        assert_eq!(starts("command 0x1a"), [400]);
        assert_eq!(starts("command 0x20: 0x13"), [300, 500]);
        // A word with another between it and the value, and a value by itself.
        assert_eq!(starts("write 0x7f"), [200]);
        assert_eq!(starts("write 0x7f,"), [200]);
        assert_eq!(starts("0x20"), [0, 100, 300, 400, 500]);
        // Two in a row, the second from its beginning.
        assert_eq!(starts("command 0x05: 0x7F Write Byte 0x50"), [200]);
        assert_eq!(starts("0x7F 0x50, command 0x20"), [200]);
        // And two values, one right after the other.
        assert_eq!(starts("0x1A 0x20"), [0, 500]);
        assert_eq!(starts("0x13 0x20"), [300]);
        assert_eq!(starts("0x20 0x20"), [] as [Tick; 0]);
        assert_eq!(starts("0x7F command 0x20"), [] as [Tick; 0]);
    }

    /// A value the label leaves out is no word's: "held" comes last, and neither is its.
    #[test]
    fn a_value_left_out_of_the_label_is_found_after_any_of_its_words() {
        let word = |name: &'static str| FieldDecl::new(name, FieldType::Word { bits: 8 });
        let kind = KindDecl::new("held")
            .with_fields(vec![word("by"), word("at")])
            .with_labels(vec![Label::default().text("Clock held")]);
        let schema = Schema::new(vec![kind]);
        let values = [0x48, 0x20].map(|value| Value::Word { value, bits: 8 });
        let item = item(KindId(0), 0, None, &values);
        let by = BTreeMap::from([(item.id, item.clone())]);
        for typed in ["held 0x48", "held 0x20"] {
            let mut finder = Finder::new(Question::Words(Query::parse(typed).unwrap()));
            finder.take(&schema, &Labels::default(), &by, &item);
            assert_eq!(finder.found().len(), 1, "{typed}");
        }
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
        assert_eq!(matches(&bus, "0x07 0x08")[0].own(), "0x07, ACK");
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
            let mut finder = Finder::new(Question::Words(Query::parse("\"boot\"").unwrap()));
            let by = BTreeMap::from([(item.id, item.clone())]);
            finder.take(&schema, &Labels::default(), &by, &item);
            finder.found().len()
        };
        assert_eq!(said(b"reboot"), 1);
        assert_eq!(said(b"by oath"), 0);
        assert_eq!(said(b"boo out"), 0);
        assert_eq!(said(b"boo reboot"), 1);
    }

    #[test]
    fn nothing_typed_is_no_query() {
        for typed in ["", "  ", "\"", "\"\""] {
            assert_eq!(Query::parse(typed), None, "{typed:?}");
        }
    }

    /// What a find makes of what is typed, as testdata/view/find.json gives it.
    #[test]
    fn what_is_typed_reads_as_the_shared_table_says() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/view/find.json");
        let table: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let tests = table["tests"].as_array().unwrap();
        for row in tests.iter().flat_map(|t| t["rows"].as_array().unwrap()) {
            let (args, typed) = (&row["args"], row["args"]["typed"].as_str().unwrap());
            let got = match row["fn"].as_str().unwrap() {
                "matches" => {
                    let text = args["text"].as_str().unwrap();
                    json!(Query::parse(typed).is_some_and(|q| q.matches(text)))
                }
                "typed_time" => {
                    let of = |n: usize| args["timebase"][n].as_u64().unwrap();
                    let timebase = Ratio::new(of(0), of(1)).unwrap();
                    let length = args["length"].as_i64().unwrap();
                    json!(typed_time(typed, timebase, length))
                }
                other => panic!("find.json has no {other}"),
            };
            assert_eq!(got, row["expect"], "{args}");
        }
    }

    /// On two rows, a match begun first is completed last, by when the other row has filled the
    /// finder: it is held all the same, as it starts before the rest. Then nothing more is.
    #[test]
    fn a_full_finder_completes_what_began_before_it_was() {
        let schema = schema();
        let of = |kind, at| {
            let fields = [Value::Name(0), Value::Word { value: 1, bits: 8 }];
            item(KindId(kind), at, None, &fields)
        };
        let mut finder = Finder::new(Question::Words(Query::parse("write write").unwrap()));
        let take = |finder: &mut Finder, item: Item| {
            let by = BTreeMap::from([(item.id, item.clone())]);
            finder.take(&schema, &Labels::default(), &by, &item);
        };
        take(&mut finder, of(0, 5));
        let many = FOUND_AT_MOST as Tick + 3;
        (0..many).for_each(|k| take(&mut finder, of(1, 10 + k)));
        assert!(!finder.full() && finder.begun() == Some(5));
        take(&mut finder, of(0, 10 + many));
        assert!(finder.full());
        let mut starts: Vec<Tick> = finder.found().iter().map(|m| m.start).collect();
        starts.sort_unstable();
        starts.truncate(FOUND_AT_MOST);
        assert!(
            starts
                .into_iter()
                .eq(std::iter::once(5).chain(10..many + 6))
        );
    }
}
