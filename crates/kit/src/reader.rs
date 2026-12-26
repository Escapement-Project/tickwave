//! The wire as a frame's function reads it, and what it says of it, kept until the frame is whole.

use crate::about::Names;
use escapement_tickwave_decode::{
    Cause, Cut, Draft, Edge, FieldId, Id, KindId, Out, Raw, Reason, Span, Status, Stop, Tick, Val,
    Wire,
};
use serde::{Deserialize, Serialize};

/// An item under way. Keep it in the state for a later frame to add to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item(u8);

/// A field's value.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Value {
    /// It has none, only a span.
    Phase,
    Flag(bool),
    Word(u64),
    /// The place of a name, among those its field declares.
    Name(u16),
    Text(String),
    Unknown(Reason),
}

impl From<u64> for Value {
    fn from(n: u64) -> Self {
        Self::Word(n)
    }
}

impl From<bool> for Value {
    fn from(f: bool) -> Self {
        Self::Flag(f)
    }
}

impl From<String> for Value {
    fn from(t: String) -> Self {
        Self::Text(t)
    }
}

impl Value {
    fn as_val(&self) -> Val<'_> {
        match self {
            Self::Phase => Val::Phase,
            Self::Flag(f) => Val::Bool(*f),
            Self::Word(n) => Val::Word(*n),
            Self::Name(n) => Val::Name(*n),
            Self::Text(t) => Val::Text(t),
            Self::Unknown(why) => (*why).into(),
        }
    }
}

/// An item that frames so far left open, and what to say of it should it be cut short.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Open {
    id: Id,
    short: Vec<(u16, Raw)>,
}

impl Open {
    /// The item, with what was said of it for where it's cut short.
    pub fn short<'a>(&self, out: &'a mut Out<'_>) -> Draft<'a> {
        let mut item = out.again(self.id);
        say_short(&mut item, &self.short);
        item
    }
}

enum Say {
    Item(Item, KindId, Tick),
    Set(Item, FieldId, Value, Option<Span>),
    IfShort(Item, FieldId, u64),
    End(Item, Tick, Option<Cause>),
}

impl Say {
    fn item(&self) -> Item {
        match *self {
            Self::Item(item, ..)
            | Self::Set(item, ..)
            | Self::IfShort(item, ..)
            | Self::End(item, ..) => item,
        }
    }
}

/// What a frame said, in order, and what cut it short, where the input ends inside it.
pub(crate) struct Frame {
    said: Vec<Say>,
    cut: Option<(Cut, Cause)>,
}

impl Frame {
    pub fn is_empty(&self) -> bool {
        self.said.is_empty()
    }

    /// Says it to `out`: all it said of an item at once. One left open stays in `open`.
    pub fn give(self, open: &mut Vec<Option<Open>>, out: &mut Out<'_>) {
        let mut said: Vec<Option<Say>> = self.said.into_iter().map(Some).collect();
        for k in 0..said.len() {
            let Some(item) = said[k].as_ref().map(Say::item) else {
                continue;
            };
            let slot = usize::from(item.0);
            let (mut draft, mut short, new) = match said[k] {
                Some(Say::Item(_, kind, start)) => {
                    said[k] = None;
                    (out.item(kind, start), vec![], true)
                }
                _ => match open.get_mut(slot).and_then(Option::take) {
                    Some(o) => (out.again(o.id), o.short, false),
                    None => continue,
                },
            };
            let mut end = None;
            for s in &mut said[k..] {
                if s.as_ref().is_none_or(|s| s.item() != item) {
                    continue;
                }
                match s.take() {
                    Some(Say::Set(_, f, value, Some(span))) => {
                        draft.part(f, value.as_val(), span);
                    }
                    Some(Say::Set(_, f, value, None)) => {
                        draft.set(f, value.as_val());
                    }
                    Some(Say::IfShort(_, f, n)) => match short.iter_mut().find(|s| s.0 == f.0) {
                        Some((_, was)) => *was = Raw(n),
                        None => short.push((f.0, Raw(n))),
                    },
                    Some(Say::End(_, at, why)) => {
                        end = Some((at, why, None));
                        break;
                    }
                    Some(Say::Item(..)) | None => {}
                }
            }
            // One that began in this frame ends in it, where the input does.
            if let Some((cut, why)) = self.cut.filter(|_| new && end.is_none()) {
                end = Some((cut.at, Some(why), Some(cut.by)));
            }
            match end {
                Some((at, None, by)) => {
                    draft.end(at, Status::Complete, by);
                }
                Some((at, Some(why), by)) => {
                    say_short(&mut draft, &short);
                    draft.end(at, Status::Incomplete(why), by);
                }
                None => {
                    let id = draft.id();
                    if open.len() <= slot {
                        open.resize(slot + 1, None);
                    }
                    open[slot] = Some(Open { id, short });
                }
            }
        }
        while let Some(None) = open.last() {
            open.pop();
        }
    }
}

fn say_short(item: &mut Draft<'_>, short: &[(u16, Raw)]) {
    for (f, n) in short {
        item.set(FieldId(*f), Val::Word(n.0));
    }
}

/// A place in the wire to go back to.
pub struct Mark<'a>(Wire<'a>);

/// The wire from where the last frame ended, and where a frame says what it means.
///
/// It waits as [`Wire`] does, and what that says of where a frame begins holds here.
pub struct Reader<'r, 'a> {
    wire: &'r mut Wire<'a>,
    names: &'r Names,
    /// The kind of each item under way, by its place.
    kinds: Vec<Option<KindId>>,
    said: Vec<Say>,
}

impl<'r, 'a> Reader<'r, 'a> {
    pub(crate) fn new(wire: &'r mut Wire<'a>, names: &'r Names, open: &[Option<Open>]) -> Self {
        let kinds = open.iter().map(|o| o.as_ref().map(|o| o.id.kind));
        Self {
            wire,
            names,
            kinds: kinds.collect(),
            said: vec![],
        }
    }

    /// What the frame said, with what cut it, where the input did.
    pub(crate) fn over(self, cut: Option<Cut>) -> Frame {
        Frame {
            said: self.said,
            cut: cut.map(|c| (c, self.names.cut)),
        }
    }

    // ---- The wire -------------------------------------------------------------------------------

    /// The next edge of any line.
    pub fn next_edge(&mut self) -> Result<Edge, Stop> {
        self.wire.next()
    }

    pub fn rise(&mut self, line: u8) -> Result<Edge, Stop> {
        self.wire.rise(line)
    }

    pub fn fall(&mut self, line: u8) -> Result<Edge, Stop> {
        self.wire.fall(line)
    }

    /// The next edge that `wanted` takes.
    pub fn find(&mut self, wanted: impl Fn(&Edge) -> bool + Sync) -> Result<Edge, Stop> {
        self.wire.find(wanted)
    }

    /// The next time `line` is low, from its fall to its rise.
    pub fn low(&mut self, line: u8) -> Result<Span, Stop> {
        let start = self.fall(line)?.at;
        let end = self.rise(line)?.at;
        Ok(Span { start, end })
    }

    /// The next time `line` is high, from its rise to its fall.
    pub fn high(&mut self, line: u8) -> Result<Span, Stop> {
        let start = self.rise(line)?.at;
        let end = self.fall(line)?.at;
        Ok(Span { start, end })
    }

    /// `line`'s next change before tick `t`, left where it is, or None once it holds until then.
    pub fn change_before(&mut self, line: u8, t: Tick) -> Result<Option<Edge>, Stop> {
        self.wire.change_before(line, t)
    }

    /// `line`'s level at tick `t`, after anything at it.
    pub fn level_at(&mut self, line: u8, t: Tick) -> Result<bool, Stop> {
        self.wire.level_at(line, t)
    }

    /// `line`'s level here.
    pub fn is_high(&self, line: u8) -> bool {
        self.wire.high(line)
    }

    /// Where `line` came to its level. Asked before anything else, it begins the frame at the edge that
    /// ended the last one, so that an item may start there.
    pub fn since(&mut self, line: u8) -> Tick {
        self.wire.since(line)
    }

    /// Where `line` had come to the level it held until the edge just passed.
    pub fn held_from(&self, line: u8) -> Tick {
        self.wire.held_from(line)
    }

    /// The whole cursor, for what isn't here.
    pub fn wire(&mut self) -> &mut Wire<'a> {
        self.wire
    }

    /// Here, to go back to after looking ahead.
    pub fn mark(&self) -> Mark<'a> {
        Mark(self.wire.clone())
    }

    /// Goes back to `mark`. What the frame said since stands.
    pub fn back(&mut self, mark: Mark<'a>) {
        *self.wire = mark.0;
    }

    // ---- What it means --------------------------------------------------------------------------

    /// An item of `kind` from `start`, which is no earlier than the frame.
    #[track_caller]
    pub fn item(&mut self, kind: &str, start: Tick) -> Item {
        let kind = self.names.kind(kind);
        let k = match self.kinds.iter().position(Option::is_none) {
            Some(k) => k,
            None => {
                self.kinds.push(None);
                self.kinds.len() - 1
            }
        };
        self.kinds[k] = Some(kind);
        let item = Item(u8::try_from(k).unwrap_or(u8::MAX));
        self.said.push(Say::Item(item, kind, start));
        item
    }

    #[track_caller]
    fn field(&self, item: Item, name: &str) -> FieldId {
        let kind = self.kinds.get(usize::from(item.0)).copied().flatten();
        self.names.field(kind.unwrap_or(KindId(u16::MAX)), name)
    }

    #[track_caller]
    pub fn set(&mut self, item: Item, field: &str, value: impl Into<Value>) {
        let field = self.field(item, field);
        self.said.push(Say::Set(item, field, value.into(), None));
    }

    /// A field over a span of its own.
    #[track_caller]
    pub fn part(&mut self, item: Item, field: &str, value: impl Into<Value>, over: Span) {
        let field = self.field(item, field);
        self.said
            .push(Say::Set(item, field, value.into(), Some(over)));
    }

    /// A field whose value nobody can know, for a reason [`About::reasons`](crate::About::reasons)
    /// has.
    #[track_caller]
    pub fn unknown(&mut self, item: Item, field: &str, why: &str) {
        let why = self.names.reason(why);
        self.set(item, field, Value::Unknown(why));
    }

    /// What a word of the item is, should it be cut short from here on, by [`Self::short`] or by the
    /// input's end. The last such value stands.
    #[track_caller]
    pub fn if_short(&mut self, item: Item, field: &str, n: u64) {
        let field = self.field(item, field);
        let said = self.said.iter_mut().rev().find_map(|s| match s {
            Say::IfShort(i, f, was) if (*i, *f) == (item, field) => Some(was),
            _ => None,
        });
        match said {
            Some(was) => *was = n,
            None => self.said.push(Say::IfShort(item, field, n)),
        }
    }

    /// Ends the item, whole.
    pub fn close(&mut self, item: Item, end: Tick) {
        self.end(item, end, None);
    }

    /// Ends the item short, for a cause [`About::causes`](crate::About::causes) has.
    #[track_caller]
    pub fn short(&mut self, item: Item, end: Tick, why: &str) {
        let why = self.names.cause(why);
        self.end(item, end, Some(why));
    }

    fn end(&mut self, item: Item, end: Tick, why: Option<Cause>) {
        if let Some(k) = self.kinds.get_mut(usize::from(item.0)) {
            *k = None;
        }
        self.said.push(Say::End(item, end, why));
    }
}

/// What a wait gave, or None where the input ends first: for a frame that means something without it.
pub fn seen<T>(wait: Result<T, Stop>) -> Result<Option<T>, Stop> {
    match wait {
        Ok(t) => Ok(Some(t)),
        Err(stop) if stop.cut().is_some() => Ok(None),
        Err(stop) => Err(stop),
    }
}
