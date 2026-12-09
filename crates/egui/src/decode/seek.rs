//! The look for a selected decoded item's previous or next of its kind past the window, as
//! `Decode::step` asks where the window's items hold none: where to look, in what order, and when
//! to stop. It does no looking itself: the decode view answers each step it asks for across
//! frames, and it says what to ask next. It is the web's `web/src/decode/seek.ts`, and both are
//! held to testdata/view/seek.json. Ticks are numbers, as the web's view holds them: a halved
//! window may fall between them, and the decode view rounds a window out to whole ticks as it sets
//! it.

use super::Step;

/// The most windows a seek moves the view through past its own.
pub(crate) const SEEK_MOVES: u32 = 24;

/// Where the row's counts say items of the kind start, the nearest stretch past a tick, and
/// whether those counts cover that way whole rather than stopping where the pass has come to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Counted {
    pub stretch: Option<(f64, f64)>,
    pub whole: bool,
}

/// What a seek asks next: the row's stretch past a tick; a window shown and settled; the window's
/// items of the kind listed; or, at its end, the item found, by its place among those listed,
/// with the window centred on it, or none, with the window to go back to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ask {
    Stretch(f64),
    Show(f64, f64),
    List,
    Found(usize, f64, f64),
    NotFound(f64, f64),
}

/// A seek from the window `from` for the item after, or before, the one selected, which starts at
/// `selected`, in a recording `length` ticks long. The view jumps, at its own width, to the nearest
/// stretch past it where the row's counts say items start, and lists them, halving the width where
/// the track counts its items there rather than drawing them. Where none is of the kind, it goes
/// on past. Within a stretch wider than the window, as counts a bucket coarser than the view give,
/// and past where the pass has come, which its tally can't say, each window is twice as wide as the
/// last. `SEEK_MOVES` moves at most. The one found is centred at the view's width; where none turns
/// up, the view goes back.
#[derive(Clone, Debug)]
pub(crate) struct Planner {
    next: bool,
    from: (f64, f64),
    width: f64,
    length: f64,
    selected: f64,
    at: f64,
    /// The stretch the last window lay in.
    last: Option<(f64, f64)>,
    /// That window's width.
    wide: f64,
    moves: u32,
    near: f64,
    start: f64,
    end: f64,
}

impl Planner {
    pub(crate) fn new(step: Step, from: (f64, f64), length: f64, selected: f64) -> Self {
        let next = step == Step::Next;
        let width = from.1 - from.0;
        Self {
            next,
            from,
            width,
            length,
            selected,
            at: if next { from.1 } else { from.0 },
            last: None,
            wide: width,
            moves: 0,
            near: 0.0,
            start: 0.0,
            end: 0.0,
        }
    }

    /// The windows shown so far.
    #[cfg(test)]
    pub(crate) fn moves(&self) -> u32 {
        self.moves
    }

    /// The first step.
    pub(crate) fn begin(&mut self) -> Ask {
        self.onward()
    }

    /// The row's counts past the tick the last step asked about; None where the kind isn't known
    /// to the analysis.
    pub(crate) fn stretched(&mut self, counted: Option<Counted>) -> Ask {
        let stretch = counted.and_then(|c| c.stretch);
        if stretch.is_none() && counted.is_some_and(|c| c.whole) {
            return self.none();
        }
        // Unknown ahead of the pass: a stretch from here on.
        let (a, b) = stretch.unwrap_or(match self.next {
            true => (self.at, self.length),
            false => (0.0, self.at),
        });
        self.near = match self.next {
            true => self.at.max(a),
            false => self.at.min(b),
        };
        self.wide = match self.last == Some((a, b)) {
            true => self.wide * 2.0,
            false => self.width,
        };
        self.last = Some((a, b));
        self.show()
    }

    /// The window the last step asked for, settled: whether its track counts its items there
    /// rather than drawing them.
    pub(crate) fn shown(&mut self, counted: bool) -> Ask {
        if !counted || self.moves >= SEEK_MOVES {
            return Ask::List;
        }
        self.wide /= 2.0;
        self.show()
    }

    /// The window's items of the kind, in order, each its start and end.
    pub(crate) fn listed(&mut self, rows: &[(f64, f64)]) -> Ask {
        let sel = self.selected;
        let found = match self.next {
            true => rows.iter().position(|r| r.0 > sel),
            false => rows.iter().rposition(|r| r.0 < sel),
        };
        if let Some(i) = found {
            let middle = (rows[i].0 + rows[i].1) / 2.0;
            let half = self.width / 2.0;
            return Ask::Found(i, middle - half, middle + half);
        }
        self.at = if self.next { self.end } else { self.start };
        self.onward()
    }

    fn onward(&mut self) -> Ask {
        if self.moves < SEEK_MOVES && self.at > 0.0 && self.at < self.length {
            return Ask::Stretch(self.at);
        }
        self.none()
    }

    fn show(&mut self) -> Ask {
        let near = self.near;
        (self.start, self.end) = match self.next {
            true => (near, self.length.min(near + self.wide)),
            false => ((near - self.wide).max(0.0), near),
        };
        self.moves += 1;
        Ask::Show(self.start, self.end)
    }

    fn none(&self) -> Ask {
        Ask::NotFound(self.from.0, self.from.1)
    }
}

#[cfg(test)]
mod tests {
    use super::{Ask, Counted, Planner};
    use crate::decode::Step;
    use serde_json::{Value, json};

    fn n(v: &Value) -> f64 {
        v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
    }

    fn pair(v: &Value) -> (f64, f64) {
        (n(&v[0]), n(&v[1]))
    }

    /// A row's seek, its host's answers taken in the order the planner asks for them: a missing
    /// one is no counts, a window drawn, and no items.
    fn seek(args: &Value) -> Value {
        let step = match args["which"].as_str() {
            Some("next") => Step::Next,
            Some("previous") => Step::Previous,
            other => panic!("which: {other:?}"),
        };
        let mut plan = Planner::new(
            step,
            pair(&args["from"]),
            n(&args["length"]),
            n(&args["selected"]),
        );
        let answers = |key: &str| {
            args[key]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
        };
        let (mut stretches, mut counted, mut lists) =
            (answers("stretches"), answers("counted"), answers("lists"));
        let (mut asked, mut shown) = (vec![], vec![]);
        let mut ask = plan.begin();
        loop {
            ask = match ask {
                Ask::Stretch(at) => {
                    asked.push(at);
                    let counts = stretches.next().filter(|c| !c.is_null()).map(|c| Counted {
                        stretch: (!c["stretch"].is_null()).then(|| pair(&c["stretch"])),
                        whole: c["whole"].as_bool().unwrap(),
                    });
                    plan.stretched(counts)
                }
                Ask::Show(start, end) => {
                    shown.push([start, end]);
                    plan.shown(counted.next().is_some_and(|c| c.as_bool().unwrap()))
                }
                Ask::List => {
                    let rows: Vec<(f64, f64)> = (lists.next().into_iter())
                        .flat_map(|l| l.as_array().cloned().unwrap_or_default())
                        .map(|r| (n(&r["start"]), n(&r["end"])))
                        .collect();
                    plan.listed(&rows)
                }
                Ask::Found(found, start, end) => {
                    let (asks, moves) = (asked.len(), plan.moves());
                    return json!({"asked": asked, "asks": asks, "shown": shown, "moves": moves,
                        "found": found, "window": [start, end]});
                }
                Ask::NotFound(start, end) => {
                    let (asks, moves) = (asked.len(), plan.moves());
                    return json!({"asked": asked, "asks": asks, "shown": shown, "moves": moves,
                        "none": [start, end]});
                }
            }
        }
    }

    /// `actual` holds what `expect` states, as testdata/view/README.md matches a result: numbers
    /// equal to the bit, an object expected of an array naming the indices checked, one expected
    /// of an object the keys.
    fn check(actual: &Value, expect: &Value, at: &str, out: &mut Vec<String>) {
        match (actual, expect) {
            (Value::Number(a), Value::Number(e)) => {
                let (a, e) = (a.as_f64().unwrap(), e.as_f64().unwrap());
                if a.to_bits() != e.to_bits() {
                    out.push(format!("{at}: {a:?}, expected {e:?}"));
                }
            }
            (Value::Array(a), Value::Array(e)) if a.len() != e.len() => {
                out.push(format!("{at}: {actual}, expected {expect}"));
            }
            (Value::Array(a), Value::Array(e)) => {
                for (i, (a, e)) in a.iter().zip(e).enumerate() {
                    check(a, e, &format!("{at}[{i}]"), out);
                }
            }
            (Value::Array(a), Value::Object(e)) => {
                for (k, e) in e {
                    match k.parse::<usize>().ok().and_then(|i| a.get(i)) {
                        Some(a) => check(a, e, &format!("{at}[{k}]"), out),
                        None => out.push(format!("{at}: no item {k}")),
                    }
                }
            }
            (Value::Object(a), Value::Object(e)) => {
                for (k, e) in e {
                    match a.get(k) {
                        Some(a) => check(a, e, &format!("{at}.{k}"), out),
                        None => out.push(format!("{at}: no {k} in {actual}")),
                    }
                }
            }
            (a, e) if a == e => {}
            (a, e) => out.push(format!("{at}: {a}, expected {e}")),
        }
    }

    /// The planner looks where testdata/view/seek.json says, which the web's is held to too.
    #[test]
    fn the_planner_looks_as_the_shared_table_says() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/view/seek.json");
        let table: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut failures, mut rows) = (vec![], 0);
        for group in table["tests"].as_array().unwrap() {
            let name = group["name"].as_str().unwrap();
            for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
                assert_eq!(row["fn"], "seek", "{name} [{i}]");
                rows += 1;
                let at = format!("{name} [{i}]");
                check(&seek(&row["args"]), &row["expect"], &at, &mut failures);
            }
        }
        assert!(rows > 0, "no rows");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
