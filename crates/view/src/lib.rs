//! tickwave's view logic, apart from the drawing: a recording opened finished or read live, the
//! columns, samples, statistics and markers a view asks of it, and the readouts, times, value
//! scale, time axis and probes the web viewer has. Each module that ports one of the web's
//! TypeScript modules takes the same inputs and gives the same outputs, held to the same tables of
//! cases in `testdata/view/`.

pub mod axis;
mod bytes;
mod cache;
pub mod columns;
pub mod cursor;
mod held;
mod js;
mod markers;
pub mod notes;
pub mod overlay;
pub mod pairs;
mod periods;
pub mod persistence;
pub mod probe;
mod query;
mod raw;
mod read;
pub mod readouts;
mod recording;
mod render;
pub mod roles;
pub mod runs;
pub mod scale;
pub mod shade;
pub mod shape;
pub mod spans;
mod statistics;
pub mod time;

pub use bytes::Bytes;
pub use cache::Cache;
pub use escapement_tickwave_format as format;
pub use held::{Fetch, Held};
pub use markers::{
    AnnotationsRead, Marker, MarkerCursor, Page, Paint, PartsRead, alike, moved_with,
};
pub use periods::Periods;
pub use query::{
    AnalogColumns, Answer, Crowded, Cut, Drawn, MarkerAnswer, MarkerQuery, NoteLane, Point, Query,
    SpanEdges, StripAnswer,
};
pub use raw::{Listed, Overview};
pub use recording::{ChannelInfo, ChannelKind, Error, Recording, Resolution, Revision};
pub use render::Oversample;
pub use statistics::{
    ChannelStatistics, Statistics, StatisticsCost, Sum, Ticks, statistics_names, total_name,
};

/// The answer and its parts are `non_exhaustive`, so a field added later breaks no host: outside
/// the view core none is built, by a literal or by a struct update, a pattern of one names its
/// fields with `..`, and a match on `Drawn` has an arm for what it doesn't name.
///
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &Answer) -> Answer { Answer { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &StripAnswer) -> StripAnswer { StripAnswer { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &Cut) -> Cut { Cut { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &MarkerAnswer) -> MarkerAnswer { MarkerAnswer { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &AnalogColumns) -> AnalogColumns { AnalogColumns { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &Point) -> Point { Point { ..*a } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &Statistics) -> Statistics { Statistics { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &ChannelStatistics) -> ChannelStatistics { ChannelStatistics { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &Page) -> Page { Page { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again<'a>(a: &AnnotationsRead<'a>) -> AnnotationsRead<'a> { AnnotationsRead { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &Marker) -> Marker { Marker { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &Paint) -> Paint { Paint { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &SpanEdges) -> SpanEdges { SpanEdges { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::*;
/// fn again(a: &Periods) -> Periods { Periods { ..a.clone() } }
/// ```
/// ```compile_fail,E0639
/// # use escapement_tickwave_view::readouts::PeriodStats;
/// fn again(a: &PeriodStats) -> PeriodStats { PeriodStats { ..*a } }
/// ```
/// ```compile_fail,E0638
/// # use escapement_tickwave_view::*;
/// fn read(d: &Drawn) {
///     if let Drawn::Analog { columns, samples, lost, fit } = d {}
/// }
/// ```
/// ```compile_fail,E0638
/// # use escapement_tickwave_view::*;
/// fn read(d: &Drawn) {
///     if let Drawn::Digital { columns, gaps, edges, crowded } = d {}
/// }
/// ```
/// ```compile_fail,E0638
/// # use escapement_tickwave_view::*;
/// fn read(o: &Overview) {
///     if let Overview::Digital { bucket, start, density, duty } = o {}
/// }
/// ```
/// ```compile_fail,E0638
/// # use escapement_tickwave_view::*;
/// fn read(l: &Listed) {
///     if let Listed::Breaks { breaks, end } = l {}
/// }
/// ```
/// ```compile_fail,E0004
/// # use escapement_tickwave_view::*;
/// fn kind(d: &Drawn) -> u8 {
///     match d {
///         Drawn::Analog { .. } => 0,
///         Drawn::Digital { .. } => 1,
///         Drawn::Unavailable => 2,
///     }
/// }
/// ```
/// What a host does write:
///
/// ```
/// # use escapement_tickwave_view::*;
/// fn kind(d: &Drawn) -> u8 {
///     match d {
///         Drawn::Analog { columns, .. } => u8::from(columns.min.is_empty()),
///         Drawn::Digital { edges, .. } => 2 + u8::from(edges.is_some()),
///         _ => 4,
///     }
/// }
/// fn first(e: &SpanEdges) -> Option<i64> {
///     e.ticks.first().copied().filter(|&t| e.span.contains(&t))
/// }
/// fn named(a: &Answer, b: &Answer) -> bool {
///     let mut a = a.clone();
///     a.revision = b.revision;
///     a == *b
/// }
/// ```
#[cfg(doctest)]
pub struct NonExhaustive;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct Readme;
