//! Overlaid channels (ANNOTATIONS.md, "Overlays"): the hand-written file's `[[overlay]]` tables,
//! each two or more analog or derived channels a view draws in one row, on one value range or each
//! on its own, held to the recording's header.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::roles::{Colour, DASH_AT_MOST, DASH_NUMBERS, DASH_PERIOD_AT_LEAST, NAME_BYTES};
use super::roles::{colour_field, dash_fits};
use crate::header::{ChannelKind, Header};

/// An `[[overlay]]` table's keys, and a trace's.
pub(crate) const KEYS: [&str; 3] = ["label", "scale", "traces"];
pub(crate) const TRACE_KEYS: [&str; 4] = ["channel", "series", "colour", "dash"];

/// The most `[[overlay]]` tables a file holds.
pub const OVERLAYS_AT_MOST: usize = 64;
/// The longest label, in bytes.
pub const LABEL_BYTES: usize = 200;
/// The most traces an overlay may give no dash: the first draws solid, the second to fourth take
/// the neutral `--dash-overlay-2` to `-4`. A trace past them gives its own, as the views have no
/// further pattern that differs from those.
pub const UNDASHED_AT_MOST: usize = 4;

/// How an overlay's traces take their values' range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum OverlayScale {
    /// One range over every trace, their units alike.
    Shared,
    /// Each trace its own.
    Own,
}

/// One channel of an overlay and how it looks: the page's series it takes, its own colour under
/// that, and its dash.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OverlayTrace {
    pub channel: String,
    pub series: Option<String>,
    pub colour: Option<Colour>,
    /// (dash, gap) pairs, in line widths; None where the table gives none.
    pub dash: Option<Vec<f64>>,
}

/// An `[[overlay]]` table as a reader keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Overlay {
    pub label: Option<String>,
    pub scale: OverlayScale,
    /// Two or more, in the table's order.
    pub traces: Vec<OverlayTrace>,
}

/// The overlays that hold to the rules, in the file's order, and every problem. One that breaks
/// a rule is left out, so its channels draw as rows of their own.
#[derive(Debug, Default)]
pub(crate) struct Read {
    pub kept: Vec<Overlay>,
    pub problems: Vec<String>,
}

/// A channel's unit, where it is analog or derived; None for a kind this version doesn't know,
/// which an overlay is not held to; or why the channel can't be a trace.
fn unit_of<'h>(header: &'h Header, name: &str) -> Result<Option<&'h str>, String> {
    if let Some(c) = header.channels.iter().find(|c| c.name == name) {
        return match &c.data {
            ChannelKind::Analog { unit, .. } => Ok(Some(unit)),
            ChannelKind::Other { .. } => Ok(None),
            ChannelKind::Digital { .. } => {
                Err(format!("{name:?} is not an analog or derived channel"))
            }
        };
    }
    match header.derived.iter().find(|d| d.name == name) {
        Some(d) => Ok(Some(&d.unit)),
        None => Err(format!("no channel {name:?}")),
    }
}

/// Whether `name` can name a series: lower-case ASCII letters, digits, `_` and `-`, starting with a
/// letter, at most `NAME_BYTES`. A page's `series` and a chart's `colour` take the same letters
/// (web/src/tokens.ts).
fn series_fits(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
        && name.len() <= NAME_BYTES
}

/// A trace's channel, as the table gives it, or why it gives none.
pub(super) fn trace_channel(fields: &serde_json::Map<String, Value>) -> Result<String, String> {
    match fields.get("channel") {
        Some(Value::String(c)) => Ok(c.clone()),
        Some(_) => Err("a trace's channel is a name".into()),
        None => Err("a trace names no channel".into()),
    }
}

/// One trace, as the table gives it, with its channel's unit, or why it doesn't hold.
fn trace(v: &Value, header: &Header) -> Result<(OverlayTrace, Option<String>), String> {
    let Some(fields) = v.as_object() else {
        return Err("a trace is a table".into());
    };
    if let Some(key) = fields.keys().find(|k| !TRACE_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "a trace: unknown field {key:?}; a trace takes channel, series, colour and dash"
        ));
    }
    let channel = trace_channel(fields)?;
    let unit = unit_of(header, &channel)?.map(str::to_owned);
    let (series, colour, dash) = look(fields, &channel)?;
    let t = OverlayTrace {
        channel,
        series,
        colour,
        dash,
    };
    Ok((t, unit))
}

/// A trace's series, colour and dash.
pub(super) type Look = (Option<String>, Option<Colour>, Option<Vec<f64>>);

/// A trace's look as `fields` give it, or why it doesn't hold, named by its `channel`: an
/// overlay's trace and a persistence table's are held to the same.
pub(super) fn look(fields: &serde_json::Map<String, Value>, channel: &str) -> Result<Look, String> {
    let who = |problem: &str| format!("{channel:?}: {problem}");
    let series = match fields.get("series") {
        None => None,
        Some(Value::String(s)) if series_fits(s) => Some(s.clone()),
        Some(_) => {
            return Err(who(&format!(
                "a series is lower-case letters, digits, '_' and '-', starting with a letter, at \
                 most {NAME_BYTES} bytes"
            )));
        }
    };
    let colour = match fields.get("colour").map(colour_field) {
        None => None,
        Some(Ok(c)) => Some(c),
        Some(Err(problem)) => return Err(who(&problem)),
    };
    let dash = match fields.get("dash") {
        None => None,
        Some(Value::Array(d)) => match d.iter().map(Value::as_f64).collect::<Option<Vec<_>>>() {
            Some(n) if dash_fits(&n) => Some(n),
            _ => {
                return Err(who(&format!(
                    "dash is (dash, gap) pairs, at most {DASH_NUMBERS} numbers, each from 0 to \
                     {DASH_AT_MOST} line widths, together at least {DASH_PERIOD_AT_LEAST}"
                )));
            }
        },
        Some(_) => return Err(who("dash is a list of numbers")),
    };
    Ok((series, colour, dash))
}

/// One table, as the file gives it, or every problem with it. `taken` holds the channels the
/// overlays before it hold: a channel is in one overlay at most.
fn overlay(v: &Value, header: &Header, taken: &[String]) -> Result<Overlay, Vec<String>> {
    let Some(fields) = v.as_object() else {
        return Err(vec!["not a table".into()]);
    };
    let mut problems = Vec::new();
    if let Some(key) = fields.keys().find(|k| !KEYS.contains(&k.as_str())) {
        problems.push(format!(
            "unknown field {key:?}; an overlay takes label, scale and traces"
        ));
    }
    let label = match fields.get("label") {
        None => None,
        Some(Value::String(l)) if l.len() <= LABEL_BYTES => Some(l.clone()),
        Some(Value::String(_)) => {
            problems.push(format!("label is longer than {LABEL_BYTES} bytes"));
            None
        }
        Some(_) => {
            problems.push("label is not text".into());
            None
        }
    };
    let scale = match fields.get("scale").map(Value::as_str) {
        Some(Some("shared")) => Some(OverlayScale::Shared),
        Some(Some("own")) => Some(OverlayScale::Own),
        Some(_) => {
            problems.push("scale is \"shared\" or \"own\"".into());
            None
        }
        None => {
            problems.push(
                "scale is missing: \"shared\" for one range over every trace, \"own\" for one each"
                    .into(),
            );
            None
        }
    };
    let mut traces: Vec<(OverlayTrace, Option<String>)> = Vec::new();
    match fields.get("traces") {
        Some(Value::Array(list)) => {
            for (place, t) in list.iter().enumerate() {
                match trace(t, header) {
                    Ok((t, _)) if traces.iter().any(|(u, _)| u.channel == t.channel) => {
                        problems.push(format!("{:?} is named twice", t.channel));
                    }
                    Ok((t, _)) if taken.contains(&t.channel) => {
                        problems.push(format!("{:?} is in an overlay before this one", t.channel));
                    }
                    Ok((t, _)) if place >= UNDASHED_AT_MOST && t.dash.is_none() => {
                        problems.push(format!(
                            "{:?}: a trace past the fourth needs a dash of its own",
                            t.channel
                        ));
                    }
                    Ok(t) => traces.push(t),
                    Err(p) => problems.push(p),
                }
            }
            if list.len() < 2 {
                problems.push("traces names fewer than two channels".into());
            }
        }
        Some(_) => problems.push("traces is a list of tables".into()),
        None => problems.push("traces is missing".into()),
    }
    let units: Vec<(&OverlayTrace, &str)> = (traces.iter())
        .filter_map(|(t, u)| Some((t, u.as_deref()?)))
        .collect();
    if scale == Some(OverlayScale::Shared)
        && let Some(&(first, unit)) = units.first()
        && let Some(&(other, theirs)) = units.iter().find(|(_, u)| *u != unit)
    {
        problems.push(format!(
            "a shared scale takes channels of one unit: {:?} is in {unit:?}, {:?} in {theirs:?}",
            first.channel, other.channel
        ));
    }
    match (scale, problems.is_empty()) {
        (Some(scale), true) => Ok(Overlay {
            label,
            scale,
            traces: traces.into_iter().map(|(t, _)| t).collect(),
        }),
        _ => Err(problems),
    }
}

/// The tables `tables` give, held to `header`, as `Read` keeps them. Tables past
/// `OVERLAYS_AT_MOST` are not read.
pub(crate) fn read(tables: &[Value], header: &Header) -> Read {
    let mut out = Read::default();
    if tables.len() > OVERLAYS_AT_MOST {
        out.problems.push(format!(
            "the TOML file holds {} [[overlay]] tables, more than {OVERLAYS_AT_MOST}",
            tables.len()
        ));
    }
    let mut taken: Vec<String> = Vec::new();
    for (k, v) in tables.iter().take(OVERLAYS_AT_MOST).enumerate() {
        match overlay(v, header, &taken) {
            Ok(o) => {
                taken.extend(o.traces.iter().map(|t| t.channel.clone()));
                out.kept.push(o);
            }
            Err(problems) => {
                // Named by a label it takes: one too long isn't repeated in each problem.
                let label =
                    (v.get("label").and_then(Value::as_str)).filter(|l| l.len() <= LABEL_BYTES);
                let which = match label {
                    Some(l) => format!("overlay {} ({l:?})", k + 1),
                    None => format!("overlay {}", k + 1),
                };
                out.problems
                    .extend(problems.into_iter().map(|p| format!("{which}: {p}")));
            }
        }
    }
    out
}
