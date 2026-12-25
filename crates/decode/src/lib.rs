//! tickwave's protocol decoder contract and its host.
//!
//! A decoder has a [`Definition`] (its name, its versions, what it reads and its [`Schema`]), and
//! is one of three kinds:
//!
//! - A [`WireDecoder`] reads the wire by frames. `read` finds the next one, `take` says what it
//!   means.
//! - An [`EdgeDecoder`] is given every edge, for a protocol where an edge's meaning shows only long
//!   after it.
//! - A [`StackedDecoder`] is given the items of the decoder it is stacked on.
//!
//! What it emits is items of declared kinds, with their fields, sequences and links. The [`Host`]
//! reads its input for it and checks each item against the schema and what the item holds so far.
//! It keeps items only where a view asked for them, and hands them to the analyses stacked on it.
//!
//! A recording has one answer, however the host cuts it into reads. A forward pass, a window from a
//! checkpoint and a recording still being written all give it. The types keep most of what that
//! takes: a read can't change the state, and can't ask how much input is at hand. The rest is held
//! to rules as a decoder runs, by the frame, edge or item, so one that breaks a rule is stopped at
//! the same place each time ([`StoppedAt`]). What neither can keep is in the traits' own
//! documentation.
//!
//! The contract between a decoder and its host has a version of its own ([`CONTRACT`]), apart from
//! how the host schedules, stores and checkpoints. A decoder built for another is refused when it's
//! added, never mid-run. Every rule a decoder can break is a [`BindError`] or stops that decoder,
//! never a panic: one loaded at run time is untrusted input, as a file is to a reader.

mod contract;
#[cfg(feature = "external")]
#[cfg_attr(
    feature = "guest",
    expect(dead_code, reason = "a module's own side comes in the next change")
)]
pub mod external;
mod host;
mod output;
#[cfg(feature = "recipe")]
pub mod recipe;
#[cfg(feature = "record")]
pub mod record;
mod schema;
mod store;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(feature = "wire")]
pub mod wire;

pub use contract::{
    Breach, Cut, Draft, Edge, EdgeDecoder, Got, LINES_AT_MOST, LineSet, Out, Raw, Refusal,
    StackedDecoder, State, Stop, Val, Wire, WireDecoder, run, writes_the_same,
};
pub use host::{
    AnalysisId, BindError, Binding, Bound, Checkpoint, CheckpointError, Derived, Factory, Host,
    HostOptions, InputSpec, Keeping, Kept, LeftOpen, Mode, ReadError, RunId, RunView, Seek, Source,
    SourceError, StopReason, StoppedAt, Window, WindowId, WireRead, citation,
};
pub use output::{
    BitBytes, Cause, CutBy, Element, FieldId, Id, KindId, LinkId, MAX_BITS, MAX_FIELDS, MAX_LINKS,
    MAX_TEXT, Need, Reason, Ref, Role, SeqId, Span, Status, Tick, Value,
};
pub use schema::{
    BITS_ROW, BitsRow, CONTRACT, Decimal, Definition, ElementType, FieldDecl, FieldType, Find,
    InputDecl, InputId, KindDecl, Label, LabelPiece, LinesDecl, LinesId, LinkDecl, LinkTo,
    MAX_FIELD_NAMES, MAX_KINDS, MAX_LABEL_PIECES, MAX_LABELS, MAX_LANES, MAX_LINK_ROLES,
    MAX_LINK_TARGETS, MAX_LIST, MAX_NAME, MAX_PHRASE, MAX_ROLES, MAX_SEQUENCES, Measure,
    MeasureDecl, Mismatch, Name, Notation, PULSE_AT_LEAST, PortDecl, Schema, SchemaError, SeqDecl,
    Setting, SettingDecl, SettingId, SettingType, TickLength, Time, UpstreamDecl, WrongLines,
    field, grouped, name, seq,
};
pub use store::{
    CHANGES_AT_MOST, Closed, Counts, Field, Item, ItemFault, Refused, Revision, Store,
};
