//! What a decoder emits. Kinds, fields, sequences, links, roles, reasons and causes are named by
//! their index in the decoder's schema, so an operation carries no strings of the schema's and an
//! id stays small and `Copy`.
//!
//! With the `serde` feature, each type's field and variant order is part of the state bytes of any
//! decoder that holds it, so reordering them raises that decoder's state version.

use smallvec::SmallVec;

/// A position on the analysis's timeline: its source's ticks, moved by the channel's offset.
pub type Tick = i64;

macro_rules! index {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        pub struct $name(pub u16);
    };
}
index!(
    /// A kind, by its index in the schema's kinds.
    KindId
);
index!(
    /// A field, by its index in its kind's fields.
    FieldId
);
index!(
    /// A sequence, by its index in its kind's sequences.
    SeqId
);
index!(
    /// A link role, by its index in its kind's links.
    LinkId
);
index!(
    /// A driver role, in phase 7d's sense, by its index in the schema's roles.
    Role
);
index!(
    /// Why a value is unknown, by its index in the schema's reasons.
    Reason
);
index!(
    /// What an unknown value needs to be known, by its index in the schema's needs.
    Need
);
index!(
    /// Why an item closed incomplete, by its index in the schema's causes.
    Cause
);

/// An item's identity within its analysis: an input anchor, its kind, and a discriminator for
/// items of one kind that share an anchor. It holds no execution order or batch number, so a rerun
/// gives the same item the same id. The anchor lies at or after the item's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Id {
    pub anchor: Tick,
    pub kind: KindId,
    pub disc: u32,
}

impl Id {
    pub const fn new(kind: KindId, anchor: Tick) -> Self {
        Self {
            anchor,
            kind,
            disc: 0,
        }
    }
}

/// An item of this analysis, or of the analysis it is stacked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Ref {
    Own(Id),
    Upstream(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Span {
    pub start: Tick,
    pub end: Tick,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Value {
    /// A spanned part that carries no value, such as a turnaround.
    Phase,
    Bool(bool),
    Word {
        value: u64,
        bits: u8,
    },
    /// An enumerated value, by its index in the field's names.
    Name(u16),
    /// Bounded text: a command's effect, a format's name.
    Text(String),
    /// A bounded bit string, the first shifted bit in the lowest bit of `bytes[0]`.
    Bits {
        bytes: BitBytes,
        bits: u32,
    },
    Unknown {
        reason: Reason,
        needs: Option<Need>,
    },
}

/// A bit string's bytes: up to 16 inline, so a short value is made, cloned and dropped without
/// allocating.
#[derive(Default, PartialEq, Eq, Hash)]
pub struct BitBytes(SmallVec<[u8; 16]>);

impl Clone for BitBytes {
    // SmallVec's own clone extends byte by byte.
    fn clone(&self) -> Self {
        Self(SmallVec::from_slice(&self.0))
    }
}

impl std::ops::Deref for BitBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for BitBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.as_slice().fmt(f)
    }
}

impl From<&[u8]> for BitBytes {
    fn from(bytes: &[u8]) -> Self {
        Self(SmallVec::from_slice(bytes))
    }
}

impl From<Vec<u8>> for BitBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(SmallVec::from_vec(bytes))
    }
}

impl FromIterator<u8> for BitBytes {
    fn from_iter<I: IntoIterator<Item = u8>>(bytes: I) -> Self {
        Self(bytes.into_iter().collect())
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for BitBytes {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(&self.0)
    }
}

/// A bit string's bytes, no more than `MAX_BITS` fill.
#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for BitBytes {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Bytes;
        impl<'de> serde::de::Visitor<'de> for Bytes {
            type Value = BitBytes;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "at most {} bytes", MAX_BITS.div_ceil(8))
            }
            fn visit_bytes<E: serde::de::Error>(self, v: &[u8]) -> Result<BitBytes, E> {
                if v.len() > MAX_BITS.div_ceil(8) as usize {
                    return Err(E::invalid_length(v.len(), &self));
                }
                Ok(BitBytes::from(v))
            }
        }
        d.deserialize_bytes(Bytes)
    }
}

/// The input an element was decoded from: the wire observation that sampled it, or for a decoder
/// stacked on another, the upstream element, so a view can follow it down to the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Observation {
    Wire(Tick),
    Upstream { id: Id, seq: SeqId, index: u32 },
}

/// One member of a sequence: its value, the observation that defines it, and the cell a view
/// draws for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct Element {
    pub value: u8,
    pub at: Observation,
    pub cell: Span,
}

impl Element {
    pub const fn new(value: u8, at: Observation, cell: Span) -> Self {
        Self { value, at, cell }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Status {
    Complete,
    Incomplete(Cause),
}

/// The boundary that stopped observation before the item ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Cut {
    Gap,
    RecordingEnd,
}

impl Cut {
    pub fn code(self) -> &'static str {
        match self {
            Self::Gap => "gap",
            Self::RecordingEnd => "recording-end",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Op {
    Open {
        id: Id,
        parent: Option<Id>,
        start: Tick,
    },
    Set {
        id: Id,
        field: FieldId,
        value: Value,
        span: Option<Span>,
        driver: Option<Role>,
    },
    Extend {
        id: Id,
        seq: SeqId,
        offset: u32,
        elements: Vec<Element>,
    },
    Link {
        id: Id,
        link: LinkId,
        other: Ref,
    },
    Close {
        id: Id,
        end: Tick,
        cut: Option<Cut>,
        status: Status,
    },
}

impl Op {
    /// The item the operation belongs to.
    pub fn id(&self) -> &Id {
        match self {
            Op::Open { id, .. }
            | Op::Set { id, .. }
            | Op::Extend { id, .. }
            | Op::Link { id, .. }
            | Op::Close { id, .. } => id,
        }
    }

    pub(crate) fn letter(&self) -> char {
        match self {
            Op::Open { .. } => 'O',
            Op::Set { .. } => 'S',
            Op::Extend { .. } => 'X',
            Op::Link { .. } => 'L',
            Op::Close { .. } => 'C',
        }
    }
}

/// The most fields an item holds.
pub const MAX_FIELDS: usize = 32;
/// The most links an item holds.
pub const MAX_LINKS: usize = 16;
/// The most elements one extend carries.
pub const MAX_CHUNK: usize = 64;
/// The longest bit string a field holds.
pub const MAX_BITS: u32 = 256;
/// The longest text a field holds, in bytes.
pub const MAX_TEXT: usize = 256;

/// A turn's output as the decoder writes it.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Out {
    pub ops: Vec<Op>,
    /// The room `ops` takes at its first op: as many as the run's last batch held.
    pub(crate) hint: usize,
}

impl Out {
    fn push(&mut self, op: Op) {
        if self.ops.capacity() == 0 {
            self.ops.reserve(self.hint);
        }
        self.ops.push(op);
    }

    pub fn open(&mut self, id: Id, parent: Option<Id>, start: Tick) {
        self.push(Op::Open { id, parent, start });
    }

    pub fn set(&mut self, id: Id, field: FieldId, value: Value) {
        self.push(Op::Set {
            id,
            field,
            value,
            span: None,
            driver: None,
        });
    }

    /// A field with its own span, driven by `driver` where the decoder knows who drove it.
    pub fn part(&mut self, id: Id, field: FieldId, value: Value, span: Span, driver: Option<Role>) {
        self.push(Op::Set {
            id,
            field,
            value,
            span: Some(span),
            driver,
        });
    }

    /// Elements of a sequence that is still growing, from element `offset` on, in chunks the host
    /// admits.
    pub fn extend(&mut self, id: Id, seq: SeqId, offset: u32, elements: &[Element]) {
        let mut offset = offset;
        for chunk in elements.chunks(MAX_CHUNK) {
            self.push(Op::Extend {
                id,
                seq,
                offset,
                elements: chunk.to_vec(),
            });
            offset = offset.saturating_add(chunk.len() as u32);
        }
    }

    pub fn link(&mut self, id: Id, link: LinkId, other: Ref) {
        self.push(Op::Link { id, link, other });
    }

    pub fn close(&mut self, id: Id, end: Tick, status: Status) {
        self.close_with(id, end, status, None);
    }

    /// A cut retains its extent for drawing and indexing.
    pub fn cut(&mut self, id: Id, end: Tick, status: Status, cut: Cut) {
        self.close_with(id, end, status, Some(cut));
    }

    pub fn close_with(&mut self, id: Id, end: Tick, status: Status, cut: Option<Cut>) {
        self.push(Op::Close {
            id,
            end,
            status,
            cut,
        });
    }
}
