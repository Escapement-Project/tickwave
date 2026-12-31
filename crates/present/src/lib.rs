//! What tickwave's views show of decoded items, apart from how they draw it. The native renderer
//! (`escapement-tickwave-egui`) reads it. It has no drawing in it and builds for wasm32, so the
//! browser's decode module can read the same, and an item reads the same in either.
//!
//! - `Density`: how many items start where on the axis, at a ladder of bucket sizes. A zoomed-out
//!   track draws it in place of the items, and a window finds the items it meets through it.
//! - Text: the labels a track's box tries and the one the pointer shows, an item's heading, a List
//!   row, times on the recording's axis, and what the side panel writes of an item's fields,
//!   status, links and the values it could not know.
//! - `Index`: one analysis's store as the side panel reads it, a few thousand ids a frame: the
//!   List tab's rows, its text joined into lines, and the items that read an item.
//! - `decoding`: a recipe's analyses bound over a recording as a view decodes them: the record,
//!   the forward pass, the window chains a view derives, the sidecar's aliases of decoded items,
//!   a persistence view's walk over a span, what a find and the errors' list found and group by,
//!   what stands at a viewer's foot (`foot`), and a reader's changes. The host runs it on a thread
//!   or in a worker of its own.
//! - `pass`: a recipe's analyses run over a recording once, each item handed on as it closes, as
//!   `tickwave decode` writes them.
//! - `keep`: the decode record that a saved recording carries.
//! - Layout: the lanes a track lays its items on (`Lanes`), and the stretches of a wire a decode
//!   paints by who drives them (`driver_paint`).
//! - `selected`: the side panel's Selected tab, as text.
//! - `find`: items by what a reader types, in the order their words stand along a row.
//! - `rows`: which rows a view has, its decoders' folded or not.
//! - `one_row`: analog channels joined in one row and taken apart.
//! - `new_role`: the looks for a role that a reader adds.
//! - `cells`: what a card reads an item by, each value at its stretch of time.
//! - `moment`: what the other decoders found while an item lasted.
//! - `figures`: the figure beside each row of a list, of an analog channel over the row's stretch, and
//!   what all the rows come to together.
//! - `levels`: the two levels an analog channel's rises and falls are timed between.
//! - `pairs` and `spread`: what a view says of the time between two wires, how it draws how those
//!   times spread, and the limit a reader holds them against.
//! - `stretch`: the stretch of time the small traces of a list share.
//! - `trail`: where a view goes back and forward to.
//! - `taking`: what a capture that isn't saved says at its rows.
//! - `worked`: what a channel worked out from others takes.
//! - `rank`: a filtered list's choices ranked against what a reader typed.
//!
//! A view fits the text to its widths and draws it. Where a choice turns on a width, as whether a
//! window is too crowded to draw items apart, the width is in points.

use escapement_tickwave_decode::{Closed, Item, Schema, Status, Value};

// What a view calls for each item or column of a frame is `#[inline]`, with what it calls in turn:
// a frame drawn in egui would otherwise call each out of line, across the crate boundary.

pub mod cells;
pub mod decoding;
mod density;
pub mod figures;
pub mod find;
mod index;
pub mod keep;
mod layout;
pub mod levels;
pub mod moment;
pub mod new_role;
pub mod one_row;
pub mod pairs;
pub mod pass;
pub mod persistence;
mod rank;
pub mod rows;
pub mod selected;
pub mod spread;
pub mod stretch;
pub mod taking;
mod text;
pub mod trail;
pub mod worked;
pub mod wrong;

pub use density::{Density, Reach, RowScale, SummaryRows, summary_rows};
pub use index::{
    Found, Index, LINE_AT_MOST, Line, Lines, READ_AT_MOST, SAID_APART, SAID_WIDEST, Said, Shown,
    named_texts, rows_said, said_in_row, text_file, wrapped,
};
pub use layout::{Driven, Kept, Lanes, driver_paint, every_cell, painted, spans};
pub use rank::rank;
pub use text::{
    END_UNKNOWN, Labels, Row, candidates, cut_label, field_name, first_fitting, flat_fields,
    free_name, heading, hover, label, link_role, part_texts, part_title, status, time, unknown_end,
    unknowns, when, when_parts,
};

/// Whether an item is a condition: closed incomplete, or holding a value it could not know.
#[inline]
pub fn condition(item: &Item) -> bool {
    matches!(item.status, Some(Status::Incomplete(_)))
        || (item.fields.iter()).any(|f| matches!(f.value, Value::Unknown { .. }))
}

/// Whether an item's text is in doubt: it's a condition, or one of its fields holds the name its
/// schema calls wrong (`FieldDecl::wrong`).
pub fn doubted(schema: &Schema, item: &Item) -> bool {
    let fields = schema.kind(item.id.kind).map_or(&[][..], |k| &k.fields);
    condition(item)
        || (item.fields.iter()).any(|f| match f.value {
            Value::Name(n) => fields.get(usize::from(f.field.0)).and_then(|d| d.wrong) == Some(n),
            _ => false,
        })
}

/// `condition`, of an item as it closed.
#[inline]
pub fn closed_condition(c: &Closed) -> bool {
    matches!(c.status, Status::Incomplete(_)) || c.unknown
}
