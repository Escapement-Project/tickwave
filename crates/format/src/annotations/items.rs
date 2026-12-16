//! Decoded items as a hand-written file names them (ANNOTATIONS.md, "Decoded items"): a citation's
//! shape, an alias of an item, which waits for decoding, and how the alias joins the item once
//! decoding has it.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use serde::{Deserialize, Serialize};

use super::{Annotation, Measure};

/// The bound on an anchor's size: a tick lies within 2^53 of 0, so a page's number holds it.
const ANCHOR_BELOW: i64 = 1 << 53;

/// A decoded item's citation, `<analysis>/<kind>/<anchor>`, with `.<discriminator>` after it where
/// the decoder gives one: as `escapement_tickwave_decode::citation` writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Citation<'a> {
    pub analysis: &'a str,
    pub kind: &'a str,
    /// The tick on the analysis's timeline, its source's ticks, the item is anchored at.
    pub anchor: i64,
    /// A whole number, in digits.
    pub discriminator: Option<&'a str>,
}

const SHAPE: &str = "a decoded item's citation is <analysis>/<kind>/<anchor>, with .<discriminator> \
                     after it where the decoder gives one";

/// Why a citation's analysis or its kind can't stand, where it can't: a persistence anchor's
/// `<analysis>/<kind>` is held to the same.
pub(super) fn part_problem(part: &str) -> Option<&'static str> {
    if part.is_empty() {
        Some("is empty")
    } else if part.chars().any(char::is_whitespace) {
        Some("holds whitespace")
    } else {
        None
    }
}

/// Whether `digits` is a whole number written as `{}` writes one: digits, and no leading zero.
fn whole(digits: &str) -> bool {
    !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'))
}

impl<'a> Citation<'a> {
    /// `text` as a citation, or why it doesn't have a citation's shape: an anchor in digits, with
    /// a `-` before them where it is negative and no leading zero, within 2^53 of 0; a
    /// discriminator in digits, from 1, with no leading zero; and the analysis and kind not empty
    /// and holding no whitespace. Whether its analysis is one the file declares is the caller's to
    /// check.
    pub fn parse(text: &'a str) -> Result<Self, String> {
        let mut parts = text.split('/');
        let (Some(analysis), Some(kind), Some(last), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(SHAPE.into());
        };
        for (what, part) in [("analysis", analysis), ("kind", kind)] {
            if let Some(problem) = part_problem(part) {
                return Err(format!("{SHAPE}; its {what} {problem}"));
            }
        }
        let (anchor, discriminator) = match last.split_once('.') {
            Some((anchor, d)) => (anchor, Some(d)),
            None => (last, None),
        };
        if let Some(d) = discriminator
            && (!whole(d) || d == "0")
        {
            return Err(format!(
                "{SHAPE}; its discriminator {d:?} is not a whole number from 1 in digits, with no \
                 leading zero"
            ));
        }
        let magnitude = anchor.strip_prefix('-').unwrap_or(anchor);
        if !whole(magnitude) || anchor == "-0" {
            return Err(format!(
                "{SHAPE}; its anchor {anchor:?} is not a tick in digits, with a '-' only where it \
                 is negative and no leading zero"
            ));
        }
        let anchor = match anchor.parse::<i64>() {
            Ok(tick) if tick.unsigned_abs() < ANCHOR_BELOW.unsigned_abs() => tick,
            _ => {
                return Err(format!(
                    "{SHAPE}; its anchor {anchor} is not within 2^53 of 0"
                ));
            }
        };
        Ok(Self {
            analysis,
            kind,
            anchor,
            discriminator,
        })
    }

    /// The discriminator as an item's id holds it, 0 where the citation gives none; or why it
    /// names no item, where it is past what an id holds, 2^32 - 1, which no decoder gives.
    pub fn disc(&self) -> Result<u32, String> {
        (self.discriminator.map_or(Ok(0), str::parse))
            .map_err(|_| format!("its discriminator isn't one {} gives", self.analysis))
    }
}

/// A hand-written alias of a decoded item, which needs the item, so a decode, to resolve: its own
/// fields and the item's citation. The alias gives no span, channels or measure: they are the
/// item's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub id: String,
    /// The item's citation.
    #[serde(rename = "ref")]
    pub citation: String,
    pub label: Option<String>,
    pub kind: Option<String>,
    pub text: Option<String>,
    pub paint: Option<String>,
    pub values: Option<BTreeMap<String, String>>,
}

/// What a decode gives of the item an alias names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub start: i64,
    /// None for a point.
    pub end: Option<i64>,
    /// Empty means every channel.
    pub channels: Vec<String>,
    pub label: Option<String>,
    /// The measure the item's kind declares.
    pub measure: Option<Measure>,
    pub values: Option<BTreeMap<String, String>>,
}

/// An alias's label and its item's as one: the alias's first, then a colon and a space, then the
/// item's. An empty label counts as none: either alone where the other is none, and None where
/// both are.
pub fn joined_label(alias: Option<&str>, item: Option<&str>) -> Option<String> {
    let alias = alias.filter(|l| !l.is_empty());
    let item = item.filter(|l| !l.is_empty());
    match (alias, item) {
        (Some(alias), Some(item)) => Some(format!("{alias}: {item}")),
        (one, other) => one.or(other).map(str::to_owned),
    }
}

/// An alias's values and its item's as one, or a problem for each name the alias gives that the
/// item has: an alias adds figures the wire doesn't hold, and never restates one it does.
pub fn joined_values(
    alias: Option<&BTreeMap<String, String>>,
    item: Option<&BTreeMap<String, String>>,
) -> Result<Option<BTreeMap<String, String>>, Vec<String>> {
    if alias.is_none() && item.is_none() {
        return Ok(None);
    }
    let mut joined = item.cloned().unwrap_or_default();
    let mut problems = Vec::new();
    for (name, value) in alias.into_iter().flatten() {
        match joined.entry(name.clone()) {
            Entry::Occupied(_) => problems.push(format!(
                "values: {name} is the item's own; an alias of a decoded item adds values, and \
                 restates none"
            )),
            Entry::Vacant(v) => {
                v.insert(value.clone());
            }
        }
    }
    if problems.is_empty() {
        Ok(Some(joined))
    } else {
        Err(problems)
    }
}

impl Pending {
    /// The alias, resolved with the item it cites: the item's span, channels and measure, the two
    /// labels and the two sets of values joined, and the alias's own kind, text and paint, its kind
    /// being the citation's where it gives none. Or each problem: a value it names that the item
    /// has.
    pub fn resolve(&self, item: Item) -> Result<Annotation, Vec<String>> {
        let values = joined_values(self.values.as_ref(), item.values.as_ref())?;
        let cited = Citation::parse(&self.citation)
            .ok()
            .map(|c| c.kind.to_owned());
        Ok(Annotation {
            id: self.id.clone(),
            source: None,
            target: Some(self.citation.clone()),
            start: item.start,
            end: item.end,
            channels: item.channels,
            label: joined_label(self.label.as_deref(), item.label.as_deref()),
            kind: self.kind.clone().or(cited),
            text: self.text.clone(),
            paint: self.paint.clone(),
            measure: item.measure,
            values,
        })
    }
}
