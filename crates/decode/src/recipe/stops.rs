//! Where a decoder broke a rule, as a command says it.

use crate::{AnalysisId, Host, StopReason, Tick};
use escapement_tickwave_view::format::mapping::Mapping;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::readouts::format_interval;
use std::fmt;

/// A decoder that broke a rule, by names a reader of the recording knows. It reads as "swd stopped
/// at tick 60000, 60.000 ms: an end before its start (swd/transfer/60000)", and then what stopped
/// with it. Written as data, it's what `tickwave decode --json` says of it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[non_exhaustive]
pub struct Stop {
    /// Its analysis's id in the recipe.
    pub analysis: String,
    /// Where, on the recording's axis.
    pub at: i64,
    #[serde(skip)]
    pub reason: StopReason,
    /// `reason` in words, but for which item it was.
    pub why: String,
    /// The citation of the item refused, where it was one.
    pub item: Option<String>,
    /// The analyses stacked on it, near or far, which stopped with it.
    pub with: Vec<String>,
    #[serde(skip)]
    when: String,
}

/// "tick 60000, 60.000 ms": where tick `at` of the timeline `map` places is on the recording's
/// axis, whose timebase is `timebase`.
pub fn place(at: Tick, map: &Mapping, timebase: Ratio) -> String {
    let at = map.axis_saturating(at);
    // A plain space, for a terminal and what searches its text.
    let time = format_interval(at, timebase, map.m()).replace('\u{a0}', " ");
    format!("tick {at}, {time}")
}

/// Each decoder that broke a rule and so stopped an analysis that `matters`, in the order of
/// `analyses`: those of `host`, each with its timeline on the recording's axis.
pub fn stops(
    host: &Host,
    analyses: impl IntoIterator<Item = (AnalysisId, Mapping)>,
    timebase: Ratio,
    matters: impl Fn(AnalysisId) -> bool,
) -> Vec<Stop> {
    let analyses: Vec<_> = (analyses.into_iter())
        .map(|(a, map)| (a, map, host.stopped_by(a)))
        .collect();
    let stop_of = |&(a, map, _): &(AnalysisId, Mapping, _)| {
        let stop = host.stopped(a)?;
        let stopped = || (analyses.iter().filter(|s| s.2 == Some(a))).map(|s| s.0);
        if !stopped().any(&matters) {
            return None;
        }
        let with = stopped().filter(|&s| s != a);
        Some(Stop {
            analysis: host.name(a).to_owned(),
            at: map.axis_saturating(stop.at),
            reason: stop.why.clone(),
            why: stop.why.says(&host.definition(a).schema),
            item: stop.why.item().map(|id| host.id_text(a, id)),
            with: with.map(|s| host.name(s).to_owned()).collect(),
            when: place(stop.at, &map, timebase),
        })
    };
    analyses.iter().filter_map(stop_of).collect()
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} stopped at {}: {}",
            self.analysis, self.when, self.why
        )?;
        if let Some(item) = &self.item {
            write!(f, " ({item})")?;
        }
        match &self.with[..] {
            [] => Ok(()),
            [one] => write!(f, ". {one}, which reads it, stopped there too"),
            [rest @ .., last] => {
                let rest = rest.join(", ");
                write!(f, ". {rest} and {last}, stacked on it, stopped there too")
            }
        }
    }
}
