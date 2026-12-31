//! tickwave's native renderer: a recording drawn with egui through the view core.
//!
//! A `Viewer` opens a recording, finished or still being written, and answers queries on a thread
//! of its own. A `Graph` draws analog traces and digital lanes on one time axis, in the host's
//! order, and a `Strip` the whole recording small; both turn the reader's gestures into changes
//! of the host's `ViewState`. Every colour and font comes from the host's `Palette`.
//!
//! A frame's work is in `tracing` spans at debug level: `graph`, and in it `layout`,
//! `build query`, `axes`, `trace`, `lane`, `notes` and `tessellate`, and `strip`. The query
//! thread's are `sketch job`, `query job`, `shape job`, `fold job` and `snapshot`, around the view
//! core's own.

#[cfg(feature = "article")]
mod article;
mod cells;
#[cfg(feature = "decode")]
mod channel_sheet;
mod column;
pub mod controls;
mod cursors;
#[cfg(feature = "decode")]
mod decode;
#[cfg(feature = "decode")]
mod decoded;
#[cfg(feature = "decode")]
mod decoder_row;
#[cfg(feature = "decode")]
mod decoders;
mod draw;
mod graph;
pub mod grip;
#[cfg_attr(
    not(feature = "decode"),
    expect(dead_code, reason = "most are the shelf's and the foot's")
)]
pub mod icons;
mod keyboard;
pub mod keys;
mod layout;
#[cfg(feature = "decode")]
mod lays;
#[cfg(feature = "decode")]
mod lengths;
mod met;
pub mod modal;
mod note_moves;
mod notes;
mod palette;
#[cfg(feature = "decode")]
pub mod pick;
#[cfg(feature = "decode")]
mod pictures;
mod probe;
mod rows;
pub mod sheet;
#[cfg(feature = "decode")]
pub mod shelf;
#[cfg(feature = "decode")]
mod small;
mod small_recording;
mod state;
mod strip;
mod sync;
#[cfg(feature = "decode")]
pub mod track;
pub mod two_clocks;
#[cfg(feature = "decode")]
mod two_levels;
mod viewer;

#[cfg(test)]
mod tests;

#[cfg(feature = "article")]
pub use article::{Article, Linked};
pub use cells::RowSays;
#[cfg(feature = "decode")]
pub use channel_sheet::{ChannelRow, ChannelSheet, RowEntry, RowWay};
pub use cursors::Cursors;
#[cfg(feature = "decode")]
pub use decode::{
    AHEAD_AT_MOST, Aliased, BindFailure, Bound, Chosen, Decode, DecodeOptions, DecodeState,
    Expected, ItemMenu, Keeps, Look, Progress, Reached, RecordLine, RowMenu, SelectedItem,
    Settings, WINDOW_ITEMS_AT_MOST,
};
#[cfg(feature = "decode")]
pub use decoded::DecodedGraph;
#[cfg(feature = "decode")]
pub use decoder_row::DecoderRow;
#[cfg(feature = "decode")]
pub use decoders::{OtherRows, RowAsk};
pub use draw::DecodedPaint;
pub use escapement_tickwave_view as view;
pub use escapement_tickwave_view::roles::Driven;
pub use graph::{
    Corner, CursorTool, CursorTools, Extras, Folded, FoldedAnchor, Goes, Graph, HeadRoom, Notes,
    Overview, Place, Placing, Rooms, RowAt, RowsMoved, ShapeChange, Share, Shown, Taking,
    TraceState, Wheel, typed_tick,
};
pub use layout::{Name, Names};
#[cfg(feature = "decode")]
pub use lays::{LaySaid, Lays};
#[cfg(feature = "decode")]
pub use lengths::Lengths;
pub use met::{EdgeOf, Met};
pub use note_moves::NoteMoves;
pub use notes::{ClickedNote, WrittenNote};
pub use palette::Palette;
#[cfg(feature = "decode")]
pub use pictures::Pictures;
pub use probe::{Flag, Reading};
pub use small_recording::SmallRecording;
#[cfg(feature = "decode")]
pub use state::Step;
pub use state::{Clock, ShapeState, ViewState, Window, Y};
pub use strip::Strip;
#[cfg(feature = "decode")]
pub use two_levels::{LevelsAsked, TwoLevels};
pub use viewer::{Viewer, ViewerOptions};

/// A probe's reading is `non_exhaustive`, so a field added later breaks no host: outside this
/// crate none is built, by a literal or by a struct update.
///
/// ```compile_fail,E0639
/// # use escapement_tickwave_egui::*;
/// fn again(r: &Reading) -> Reading { Reading { ..r.clone() } }
/// ```
/// ```
/// # use escapement_tickwave_egui::*;
/// fn lines(r: &Reading) -> &[String] { &r.lines }
/// ```
#[cfg(doctest)]
pub struct NonExhaustive;

// One of its programs is of an article.
#[cfg(all(doctest, feature = "article"))]
#[doc = include_str!("../README.md")]
pub struct Readme;
