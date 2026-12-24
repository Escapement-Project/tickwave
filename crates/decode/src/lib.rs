//! tickwave's protocol decoder contract and its host.
//!
//! A decoder is a [`Definition`] (its name, its major version, the contract version it targets and
//! its [`Schema`]) and one of the traits of [`contract`]. The [`Host`] reads its input for it, a
//! frame or an edge of the wire at a time, or the items of the analysis it is stacked on. What it
//! emits is items of declared kinds, with their fields, sequences and links. The host checks each
//! against the schema and what the item holds so far, keeps whole items only where a view asked for
//! them, and hands them to the analyses stacked on it.
//!
//! The decoder-facing contract (the definition, the schema, the traits and what they are given) is
//! versioned on its own, apart from how the host schedules, stores and checkpoints. A host refuses
//! a decoder that targets a contract it does not support when the decoder is added, never mid-run.
//!
//! Every rule a decoder can break comes back as a [`BindError`] or stops that decoder
//! ([`StoppedAt`]), never a panic: a decoder loaded at run time is untrusted input, as a file is to
//! a reader.

pub mod contract;
mod host;
mod output;
#[cfg(feature = "recipe")]
pub mod recipe;
#[cfg(feature = "record")]
pub mod record;
mod schema;
mod store;
#[cfg(feature = "wire")]
pub mod wire;

pub use host::{
    AnalysisId, BindError, Binding, Bound, Checkpoint, CheckpointError, Derived, Factory, Host,
    HostOptions, InputSpec, Keeping, Kept, LeftOpen, Mode, Observed, ReadError, RunId, RunView,
    Seek, Source, SourceError, Stats, StopReason, StoppedAt, Window, WindowId, citation,
};
pub use output::{
    BitBytes, Cause, Cut, Element, FieldId, Id, KindId, LinkId, MAX_BITS, MAX_CHUNK, MAX_FIELDS,
    MAX_LINKS, MAX_TEXT, Need, Observation, Op, Reason, Ref, Role, SeqId, Span, Status, Tick,
    Value,
};
pub use schema::{
    CONTRACT, Contract, Decimal, Definition, ElementType, FieldDecl, FieldType, Find, InputDecl,
    InputId, KindDecl, Label, LabelPiece, LinkDecl, LinkTo, MAX_FIELD_NAMES, MAX_KINDS,
    MAX_LABEL_PIECES, MAX_LABELS, MAX_LANES, MAX_LINK_ROLES, MAX_LINK_TARGETS, MAX_LIST, MAX_NAME,
    MAX_PHRASE, MAX_ROLES, MAX_SEQUENCES, Measure, MeasureDecl, Mismatch, Name, Notation, PortDecl,
    Schema, SchemaError, SeqDecl, Setting, SettingDecl, SettingId, SettingType, TickLength, Time,
    UpstreamDecl, field, grouped, name, seq,
};
pub use store::{
    CHANGES_AT_MOST, Closed, Counts, Field, Item, ItemFault, Refused, Revision, Store,
};
