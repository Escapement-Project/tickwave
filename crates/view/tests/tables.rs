//! The shared tables in testdata/view/: the web viewer's TypeScript tests read the same rows, so
//! both implementations are held to one set of cases. testdata/view/README.md gives a row's
//! layout and how a result is matched.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_bench::{digital_declaration, digital_file};
use escapement_tickwave_format::decode::Footer;

use escapement_tickwave_format::annotations::roles::dash_fits;
use escapement_tickwave_format::annotations::{Annotation, Colour, OverlayScale};
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{Break, Gap, Ratio};
use escapement_tickwave_view::columns::{
    self, AnalogOverview, DigitalOverview, Edges, Grid, SampleRuns, Samples, State,
};
use escapement_tickwave_view::notes::{self, NoteIn};
use escapement_tickwave_view::overlay::{self, RowOf, TraceColour};
use escapement_tickwave_view::persistence::{
    self, Budget, Fold, Needs, PaintFrom, PaintSpan, Persistence, Progress, Row, RowGrid,
};
use escapement_tickwave_view::probe::{self, AnalogAt, Dense, EdgeAt, Known, Pulse, SourceTicks};
use escapement_tickwave_view::readouts::{self, Measure, PeriodCounter, PeriodStats, SourceEdges};
use escapement_tickwave_view::roles::{self, Dash, LookColour};
use escapement_tickwave_view::runs::{self, Runs};
use escapement_tickwave_view::scale::{self, ScaleLimits, ValueRange};
use escapement_tickwave_view::spans::{ChannelPlace, SourcePlace, Tick};
use escapement_tickwave_view::{
    Bytes, Cache, Recording, alike, axis, moved_with, shade, shape, time,
};
use serde_json::{Map, Value, json};

mod common;
#[path = "common/table.rs"]
mod table;

use table::{check, f};

fn table(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/view")
        .join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

fn num(x: f64) -> Value {
    match serde_json::Number::from_f64(x) {
        Some(n) => Value::Number(n),
        None if x.is_nan() => json!("NaN"),
        None if x > 0.0 => json!("Infinity"),
        None => json!("-Infinity"),
    }
}

fn int(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| panic!("not an integer: {v}"))
}

fn uint(v: &Value) -> u64 {
    v.as_u64().unwrap_or_else(|| panic!("not a count: {v}"))
}

/// A count that the tables may give as "Infinity", for a tile whose channel's count doesn't
/// matter.
fn count(v: &Value) -> u64 {
    if f(v) == f64::INFINITY {
        u64::MAX
    } else {
        uint(v)
    }
}

fn ratio(v: &Value) -> Ratio {
    Ratio::new(uint(&v[0]), uint(&v[1])).unwrap()
}

fn opt<T>(v: &Value, read: impl Fn(&Value) -> T) -> Option<T> {
    (!v.is_null()).then(|| read(v))
}

/// The ticks one tick of a reading's source spans, `[num, den]`; 1 where a row gives none.
fn step(args: &Value) -> Ratio {
    opt(&args["step"], ratio).unwrap_or(Ratio::ONE)
}

fn ticks(v: &Value) -> Vec<i64> {
    v.as_array().unwrap().iter().map(int).collect()
}

/// A row's `gap_ends`, each `[tick, level]`; none where it gives none.
fn gap_ends(args: &Value) -> Vec<(i64, bool)> {
    let ends = opt(&args["gap_ends"], |v| v.as_array().unwrap().clone());
    let end = |e: &Value| (int(&e[0]), bit(&e[1]));
    ends.unwrap_or_default().iter().map(end).collect()
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(f).collect()
}

fn floats_out(xs: &[f64]) -> Value {
    Value::Array(xs.iter().map(|&x| num(x)).collect())
}

fn bit(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        other => int(other) != 0,
    }
}

/// The functions of a table that egui answers, not the view core: a grip's words, which egui's
/// graph says and its own tests hold to shape.json.
const EGUI: &[&str] = &["grip_label", "aligned_by"];

/// Runs every row of `name`'s table through `call`, which gets a row's function, its arguments
/// and, for a row's `then`, the result before it. A row only the web answers, or one egui does
/// (`EGUI`), is left out.
fn run(name: &str, call: impl Fn(&str, &Value, Option<&Value>) -> Value) {
    run_groups(name, None, call);
}

/// `run`, over the groups `only` names where it names any: a file whose other groups another
/// crate reads.
fn run_groups(
    name: &str,
    only: Option<&[&str]>,
    call: impl Fn(&str, &Value, Option<&Value>) -> Value,
) {
    let t = table(name);
    let mut failures = Vec::new();
    let mut rows = 0;
    for group in t["tests"].as_array().unwrap() {
        let test = group["name"].as_str().unwrap();
        if only.is_some_and(|only| !only.contains(&test)) {
            continue;
        }
        for (i, row) in group["rows"].as_array().unwrap().iter().enumerate() {
            if row["only"] == "web" || EGUI.contains(&row["fn"].as_str().unwrap()) {
                continue;
            }
            rows += 1;
            let at = format!("{test} [{i}] {}", row["fn"].as_str().unwrap());
            let close = row["close"].as_f64();
            let result = call(row["fn"].as_str().unwrap(), &row["args"], None);
            let viewed = match row["view"].as_str() {
                None => result.clone(),
                Some("span_and_place") => {
                    let (lo, hi) = (f(&result["lo"]), f(&result["hi"]));
                    json!({"span": num(hi - lo), "place": num((f(&row["args"]["at"]) - lo) / (hi - lo))})
                }
                Some(other) => panic!("{at}: no view {other}"),
            };
            check(&viewed, &row["expect"], close, &at, &mut failures);
            for then in row["then"].as_array().into_iter().flatten() {
                let f = then["fn"].as_str().unwrap();
                let got = call(f, &then["args"], Some(&result));
                check(
                    &got,
                    &then["expect"],
                    then["close"].as_f64(),
                    &format!("{at} then {f}"),
                    &mut failures,
                );
            }
        }
    }
    assert!(rows > 0, "{name}: no rows");
    assert!(failures.is_empty(), "{name}:\n{}", failures.join("\n"));
}

/// A row's stats, each field written over those of one period: `PeriodStats` is built only in
/// the view core.
fn stats_in(v: &Value) -> PeriodStats {
    let edges = SourceEdges::new(false, vec![0, 1, 2], Vec::new(), Ratio::ONE);
    let mut s = readouts::period_stats(&edges).expect("one period");
    s.count = uint(&v["count"]);
    s.source_median = opt(&v["source_median"], int);
    s.source_min = int(&v["source_min"]);
    s.source_max = int(&v["source_max"]);
    s.used = uint(&v["used"]);
    s.runs = uint(&v["runs"]);
    s.source_span = int(&v["source_span"]);
    s
}

fn stats_out(s: &PeriodStats) -> Value {
    json!({
        "count": s.count,
        "source_median": s.source_median,
        "source_min": s.source_min,
        "source_max": s.source_max,
        "used": s.used,
        "runs": s.runs,
        "source_span": s.source_span,
    })
}

/// A row's edges in their source's ticks, `m` 1 where it gives none.
fn source_edges(a: &Value) -> SourceEdges {
    SourceEdges::new(bit(&a["level"]), ticks(&a["ticks"]), gap_ends(a), m(a))
}

/// A row's `m`: how many of the recording's ticks one of the source's lasts.
fn m(a: &Value) -> Ratio {
    opt(&a["m"], ratio).unwrap_or(Ratio::ONE)
}

/// The stats a `then` row reads: the row before's result, or its own `stats`.
fn stats(args: &Value, before: Option<&Value>) -> PeriodStats {
    stats_in(before.unwrap_or(&args["stats"]))
}

#[test]
fn readouts() {
    run("readouts", |name, a, before| match name {
        "tick_place" => json!(readouts::tick_place(ratio(&a["timebase"]), step(a))),
        "format_interval" => {
            json!(readouts::format_interval(
                int(&a["ticks"]),
                ratio(&a["timebase"]),
                step(a)
            ))
        }
        "format_brief" => {
            json!(readouts::format_brief(
                int(&a["ticks"]),
                ratio(&a["timebase"]),
                step(a)
            ))
        }
        "format_source_interval" => json!(readouts::format_source_interval(
            int(&a["ticks"]),
            ratio(&a["timebase"]),
            m(a)
        )),
        "format_bytes" => json!(readouts::format_bytes(uint(&a["n"]))),
        "nice_step" => readouts::nice_step(f(&a["x"])).map_or(
            Value::Null,
            |s| json!({"step": num(s.step), "place": s.place}),
        ),
        "format_rate" => json!(readouts::format_rate(
            uint(&a["periods"]),
            int(&a["span"]),
            ratio(&a["timebase"]),
            opt(&a["runs"], uint).unwrap_or(1),
            step(a)
        )),
        "period_stats" => {
            readouts::period_stats(&source_edges(a)).map_or(Value::Null, |s| stats_out(&s))
        }
        "format_clock_rate" => json!(readouts::format_clock_rate(
            &stats(a, before),
            ratio(&a["timebase"]),
            m(a)
        )),
        "format_clock_period" => json!(readouts::format_clock_period(
            &stats(a, before),
            ratio(&a["timebase"]),
            m(a)
        )),
        "clock_note" => json!(readouts::clock_note(&stats(a, before))),
        "format_tick" => json!(readouts::format_tick(ratio(&a["timebase"]), ratio(&a["m"]))),
        "format_difference" => json!(readouts::format_difference(
            f(&a["a"]),
            f(&a["b"]),
            opt(&a["resolution"], f),
            a["unit"].as_str().unwrap(),
            opt(&a["significant"], |v| uint(v) as u32)
        )),
        "format_value" => json!(readouts::format_value(
            f(&a["value"]),
            opt(&a["resolution"], f),
            a["unit"].as_str().unwrap(),
            opt(&a["significant"], |v| uint(v) as u32)
        )),
        "count_edges" => json!(readouts::count_edges(
            &ticks(&a["ticks"]),
            int(&a["start"]),
            int(&a["end"])
        )),
        "format_count" => json!(readouts::format_count(int(&a["n"]))),
        "format_marks_said" => json!(readouts::format_marks_said(
            f(&a["top"]),
            f(&a["bottom"]),
            int(&a["place"]) as i32,
            a["unit"].as_str().unwrap()
        )),
        "widest_mark" => json!(readouts::widest_mark(a["unit"].as_str().unwrap())),
        "format_marks" => readouts::format_marks(
            f(&a["top"]),
            f(&a["bottom"]),
            int(&a["place"]) as i32,
            a["unit"].as_str().unwrap(),
        )
        .map_or(Value::Null, |(top, bottom)| json!([top, bottom])),
        "measure_reading" => {
            let what = match a["what"].as_str().unwrap() {
                "rate" => Measure::Rate,
                "period" => Measure::Period,
                "duration" => Measure::Duration,
                other => panic!("no measure {other}"),
            };
            readouts::measure_reading(what, &source_edges(a), ratio(&a["timebase"]))
                .map_or(Value::Null, |r| json!({"value": r.value, "note": r.note}))
        }
        other => panic!("readouts has no {other}"),
    });
}

/// The edges of a periods row's `clock`: runs of periods, each `count` periods from `from` up by
/// `step`, `times` over; rising edges from tick 100, each high for a tick.
fn clock(runs: &Value) -> Vec<i64> {
    let mut periods = Vec::new();
    for run in runs.as_array().unwrap() {
        let (from, step, count) = (
            int(&run["from"]),
            opt(&run["step"], int).unwrap_or(0),
            int(&run["count"]),
        );
        for _ in 0..opt(&run["times"], int).unwrap_or(1) {
            periods.extend((0..count).map(|k| from + step * k));
        }
    }
    let mut ticks = vec![100, 101];
    for p in periods {
        let t = ticks[ticks.len() - 2] + p;
        ticks.extend([t, t + 1]);
    }
    ticks
}

/// One of a counter's passes over `ticks`, each of `gap_ends` before the first edge past it.
fn pass(
    c: &mut PeriodCounter,
    ticks: &[i64],
    ends: &[(i64, bool)],
    each: fn(&mut PeriodCounter, i64),
) {
    let mut ends = ends.iter().peekable();
    for &t in ticks {
        while let Some(&&(at, level)) = ends.peek()
            && at <= t
        {
            c.gap(level);
            ends.next();
        }
        each(c, t);
    }
    ends.for_each(|&(_, level)| c.gap(level));
}

#[test]
fn periods() {
    run("periods", |name, a, before| match name {
        "period_counter" => {
            let ticks = match opt(&a["clock"], clock) {
                Some(ticks) => ticks,
                None => ticks(&a["ticks"]),
            };
            let ends = gap_ends(a);
            let cap = opt(&a["distinct_at_most"], |v| uint(v) as usize);
            let mut counter =
                PeriodCounter::new(bit(&a["level"]), cap.unwrap_or(readouts::DISTINCT_AT_MOST));
            pass(&mut counter, &ticks, &ends, PeriodCounter::edge);
            if counter.fences() {
                pass(&mut counter, &ticks, &ends, PeriodCounter::again);
            }
            counter.stats().map_or(Value::Null, |s| stats_out(&s))
        }
        "clock_note" => json!(readouts::clock_note(&stats(a, before))),
        other => panic!("periods has no {other}"),
    });
}

#[test]
fn time() {
    run("time", |name, a, _| match name {
        "to_ticks" => {
            let text = a["text"].as_str().unwrap();
            let spec = time::parse_time(text).unwrap_or_else(|| panic!("{text} parses"));
            json!(time::to_ticks(&spec, ratio(&a["timebase"])))
        }
        "parse_time" => match time::parse_time(a["text"].as_str().unwrap()) {
            None => Value::Null,
            Some(time::TimeSpec::Ticks(t)) => json!({"ticks": t}),
            Some(time::TimeSpec::Seconds(s)) => {
                json!({"seconds": {"mantissa": s.mantissa.to_string(), "exp": s.exp}})
            }
        },
        "ticks_around" => {
            let spec = time::parse_time(a["text"].as_str().unwrap()).unwrap();
            let (floor, ceil) = time::ticks_around(&spec, ratio(&a["timebase"]), ratio(&a["m"]));
            json!([floor, ceil])
        }
        "typed_time" => {
            let text = |k: &str| a[k].as_str().unwrap();
            let typed = time::typed_time(text("text"), text("shown"));
            json!(typed.and_then(|t| time::to_ticks(&t, ratio(&a["timebase"]))))
        }
        other => panic!("time has no {other}"),
    });
}

/// A span `[from, to]`, `to` left out.
fn span(v: &Value) -> std::ops::Range<i64> {
    int(&v[0])..int(&v[1])
}

#[test]
fn shape() {
    run("shape", |name, a, _| match name {
        "snap" => {
            let rows = |v: &Value| v.as_array().unwrap().iter().map(ticks).collect::<Vec<_>>();
            let (moving, others) = (rows(&a["moving"]), rows(&a["others"]));
            let moving: Vec<&[i64]> = moving.iter().map(Vec::as_slice).collect();
            let others: Vec<&[i64]> = others.iter().map(Vec::as_slice).collect();
            let reach = f(&a["reach"]);
            json!(shape::snap(
                &moving,
                &others,
                int(&a["by"]),
                span(&a["window"]),
                reach
            ))
        }
        "held_keep" => {
            let kept = shape::held_keep(span(&a["keep"]), span(&a["data"]));
            json!(kept.map(|k| [k.start, k.end]))
        }
        "key_step" => json!(shape::key_step(
            f(&a["per_px"]),
            a["shift"].as_bool().unwrap(),
            a.get("step").map_or(Ratio::ONE, ratio)
        )),
        "on_source_ticks" => json!(shape::on_source_ticks(int(&a["ticks"]), ratio(&a["step"]))),
        "moved_with" => {
            let on: Vec<String> = serde_json::from_value(a["channels"].clone()).unwrap();
            let moves = a["moves"].as_object().unwrap();
            let every = alike(moves.values().map(int));
            let of = |c: &str| moves.get(c).map(int);
            json!(moved_with(&on, a["measure"].as_str(), of, every).unwrap_or(0))
        }
        other => panic!("shape has no {other}"),
    });
}

fn range_in(v: &Value) -> ValueRange {
    ValueRange {
        lo: f(&v["lo"]),
        hi: f(&v["hi"]),
    }
}

fn range_out(r: ValueRange) -> Value {
    json!({"lo": num(r.lo), "hi": num(r.hi)})
}

/// The limits `scale_limits` gives for a row's `whole` and `resolution`.
fn limits(v: &Value) -> ScaleLimits {
    scale::scale_limits(range_in(&v["whole"]), opt(&v["resolution"], f))
}

#[test]
fn scale() {
    run("scale", |name, a, _| match name {
        "scale_limits" => {
            let l = limits(a);
            json!({"whole": range_out(l.whole), "min_span": num(l.min_span), "max_span": num(l.max_span)})
        }
        "zoom_range" => range_out(scale::zoom_range(
            range_in(&a["range"]),
            f(&a["at"]),
            f(&a["factor"]),
            &limits(&a["limits"]),
        )),
        "move_range" => range_out(scale::move_range(
            range_in(&a["range"]),
            f(&a["by"]),
            &limits(&a["limits"]),
        )),
        "clamp_range" => range_out(scale::clamp_range(
            range_in(&a["range"]),
            &limits(&a["limits"]),
        )),
        "fit_range" => scale::fit_range(f(&a["min"]), f(&a["max"]), &limits(&a["limits"]))
            .map_or(Value::Null, range_out),
        "rounded" => scale::rounded(range_in(&a["range"]), opt(&a["resolution"], f)).map_or(
            Value::Null,
            |r| json!({"lo": num(r.lo), "hi": num(r.hi), "place": r.place}),
        ),
        "range_marks" => scale::range_marks(range_in(&a["range"]), opt(&a["resolution"], f))
            .map_or(
                Value::Null,
                |m| json!({"top": num(m.top), "bottom": num(m.bottom), "place": m.place}),
            ),
        "edge_place" => json!(scale::edge_place(
            range_in(&a["range"]),
            opt(&a["resolution"], f)
        )),
        "mark_places" => {
            let m = &a["marks"];
            let marks = scale::Marks {
                top: f(&m["top"]),
                bottom: f(&m["bottom"]),
                place: int(&m["place"]) as i32,
            };
            let places = scale::mark_places(range_in(&a["range"]), &marks);
            json!(
                places
                    .iter()
                    .map(|&(v, under)| json!([num(v), under]))
                    .collect::<Vec<_>>()
            )
        }
        other => panic!("scale has no {other}"),
    });
}

#[test]
fn axis() {
    run("axis", |name, a, _| match name {
        "time_axis" => {
            let per_char = f(&a["measure_per_char"]) as f32;
            let axis = axis::time_axis(
                f(&a["start"]),
                f(&a["end"]),
                f(&a["width"]),
                ratio(&a["timebase"]),
                |label: &str| label.chars().count() as f32 * per_char,
                opt(&a["gap"], f).unwrap_or(16.0),
            );
            let ticks: Vec<Value> = axis
                .ticks
                .iter()
                .map(|t| json!({"tick": num(t.tick), "x": num(t.x), "label": t.label, "width": num(f64::from(t.width))}))
                .collect();
            json!({"ticks": ticks, "unit": axis.unit.map(|u| json!({"exp": u.exp, "name": u.name}))})
        }
        other => panic!("axis has no {other}"),
    });
}

fn grid(v: &Value) -> Grid {
    Grid {
        x0: f(&v["x0"]),
        per: f(&v["per"]),
        count: uint(&v["count"]) as usize,
    }
}

fn state_name(s: State) -> &'static str {
    match s {
        State::None => "NONE",
        State::Low => "LOW",
        State::High => "HIGH",
        State::Busy => "BUSY",
        State::Rise => "RISE",
        State::Fall => "FALL",
    }
}

fn state_of(name: &str) -> State {
    match name {
        "NONE" => State::None,
        "LOW" => State::Low,
        "HIGH" => State::High,
        "BUSY" => State::Busy,
        "RISE" => State::Rise,
        "FALL" => State::Fall,
        other => panic!("no state {other}"),
    }
}

fn digital_out(c: &columns::DigitalColumns) -> Value {
    json!({
        "state": c.state.iter().map(|&s| state_name(s)).collect::<Vec<_>>(),
        "at": floats_out(&c.at),
        "edges": floats_out(&c.edges),
        "high": floats_out(&c.high),
        "known": floats_out(&c.known),
    })
}

fn analog_out(c: &columns::AnalogColumns) -> Value {
    json!({"min": floats_out(&c.min), "max": floats_out(&c.max)})
}

fn breaks(v: &Value) -> Vec<Break> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|b| Break {
            index: uint(&b["index"]),
            tick: int(&b["tick"]),
            lost: uint(&b["lost"]),
            phase: 0,
        })
        .collect()
}

/// Calls `then` with a row's samples and runs, as the borrowed types the functions take.
fn with_samples<R>(a: &Value, then: impl FnOnce(&Samples<f64>, &Runs) -> R) -> R {
    let values = floats(&a["samples"]["values"]);
    let (run_min, run_max) = match &a["samples"]["runs"] {
        Value::Null => (Vec::new(), Vec::new()),
        r => (floats(&r["min"]), floats(&r["max"])),
    };
    let samples = Samples {
        first: uint(&a["samples"]["first"]),
        values: &values,
        runs: (!a["samples"]["runs"].is_null()).then_some(SampleRuns {
            min: &run_min,
            max: &run_max,
        }),
    };
    let b = breaks(&a["runs"]["breaks"]);
    let runs = Runs {
        first: int(&a["runs"]["first"]),
        grid: escapement_tickwave_format::model::Grid::new(ratio(&a["runs"]["period"]), None)
            .unwrap(),
        count: count(&a["runs"]["count"]),
        breaks: &b,
        map: Mapping::IDENTITY,
    };
    then(&samples, &runs)
}

fn analog_overview<R>(v: &Value, then: impl FnOnce(&AnalogOverview<f64>) -> R) -> R {
    let (min, max) = (floats(&v["min"]), floats(&v["max"]));
    then(&AnalogOverview {
        bucket: int(&v["bucket"]),
        start: int(&v["start"]),
        min: &min,
        max: &max,
    })
}

#[test]
fn columns() {
    run("columns", |name, a, _| match name {
        "digital_from_edges" => {
            let t = ticks(&a["edges"]["ticks"]);
            let edges = Edges {
                level: bit(&a["edges"]["level"]),
                ticks: &t,
            };
            digital_out(&columns::digital_from_edges(
                &grid(&a["grid"]),
                &edges,
                f(&a["from"]),
                f(&a["to"]),
            ))
        }
        "digital_from_overview" => {
            let bytes = |v: &Value| {
                (v.as_array().unwrap().iter())
                    .map(|x| u8::try_from(uint(x)).unwrap())
                    .collect::<Vec<_>>()
            };
            let (density, duty) = (
                bytes(&a["overview"]["density"]),
                bytes(&a["overview"]["duty"]),
            );
            let ov = DigitalOverview {
                bucket: int(&a["overview"]["bucket"]),
                start: int(&a["overview"]["start"]),
                density: &density,
                duty: &duty,
            };
            digital_out(&columns::digital_from_overview(
                &grid(&a["grid"]),
                &ov,
                f(&a["from"]),
                f(&a["to"]),
            ))
        }
        "analog_from_samples" => with_samples(a, |s, runs| {
            analog_out(&columns::analog_from_samples(
                &grid(&a["grid"]),
                s,
                runs,
                f(&a["from"]),
                f(&a["to"]),
            ))
        }),
        "analog_from_overview" => analog_overview(&a["overview"], |ov| {
            analog_out(&columns::analog_from_overview(
                &grid(&a["grid"]),
                ov,
                f(&a["from"]),
                f(&a["to"]),
            ))
        }),
        "line_samples" => with_samples(a, |s, runs| {
            let (k0, k1) = columns::line_samples(
                &grid(&a["grid"]),
                s,
                runs,
                f(&a["from"]),
                f(&a["to"]),
                f(&a["pad"]),
            );
            json!([k0, k1])
        }),
        "line_runs" => {
            let flags = a["joined"].as_array().unwrap().iter().map(bit);
            let runs = columns::line_runs(floats(&a["values"]).into_iter().zip(flags));
            json!(runs.iter().map(|r| [r.start, r.end]).collect::<Vec<_>>())
        }
        "line_values" => {
            let points: Vec<(f64, f64, bool)> = (a["points"].as_array().unwrap().iter())
                .map(|p| (f(&p[0]), f(&p[1]), bit(&p[2])))
                .collect();
            let got = columns::line_values(&points, f(&a["from"]), f(&a["to"]));
            json!(
                got.iter()
                    .map(|&(lo, hi)| [num(lo), num(hi)])
                    .collect::<Vec<_>>()
            )
        }
        "line_fit" => {
            let points: Vec<(f64, f64, bool)> = (a["points"].as_array().unwrap().iter())
                .map(|p| (f(&p[0]), f(&p[1]), bit(&p[2])))
                .collect();
            columns::line_fit(points, f(&a["from"]), f(&a["to"])).map_or(
                Value::Null,
                |(lo, hi)| json!({"lo": num(lo), "hi": num(hi)}),
            )
        }
        other => panic!("columns has no {other}"),
    });
}

#[test]
fn shade() {
    let byte = |v: &Value| u8::try_from(uint(v)).unwrap();
    run("shade", |name, a, _| match name {
        "counts" => match shade::counts(byte(&a["density"])) {
            Some((lo, hi)) => json!([lo, hi]),
            None => Value::Null,
        },
        "count" => num(shade::count(byte(&a["density"]))),
        "rate" => num(shade::rate(
            f(&a["edges"]),
            f(&a["ticks"]),
            ratio(&a["timebase"]),
        )),
        "band" => num(shade::band(f(&a["rate"]))),
        "stroke" => num(shade::stroke(
            f(&a["band"]),
            f(&a["spacing"]),
            f(&a["width"]),
        )),
        "rails" => {
            let (h, l) = shade::rails(f(&a["high"]), bit(&a["edges"]), f(&a["band"]));
            json!([num(h), num(l)])
        }
        "looks" => {
            let c = &a["columns"];
            let cols = columns::DigitalColumns {
                state: (c["state"].as_array().unwrap().iter())
                    .map(|s| state_of(s.as_str().unwrap()))
                    .collect(),
                at: floats(&c["at"]),
                edges: floats(&c["edges"]),
                high: floats(&c["high"]),
                known: floats(&c["known"]),
            };
            let shown = uint(&a["shown"][0]) as usize..uint(&a["shown"][1]) as usize;
            let looks = shade::looks(
                &cols,
                shown,
                f(&a["width"]),
                f(&a["per"]),
                ratio(&a["timebase"]),
            );
            Value::Array(
                looks
                    .into_iter()
                    .map(|l| match l {
                        shade::Look::Flat => json!("flat"),
                        shade::Look::Stroke(a) => json!(["stroke", num(a)]),
                        shade::Look::Pulse { alpha, at } => json!(["pulse", num(alpha), num(at)]),
                        shade::Look::Shade { band, high, low } => {
                            json!(["shade", num(band), num(high), num(low)])
                        }
                        shade::Look::Held(a) => json!(["held", num(a)]),
                    })
                    .collect(),
            )
        }
        "duty_share" => match shade::duty_share(byte(&a["duty"])) {
            Some((mid, lo, hi)) => json!([num(mid), num(lo), num(hi)]),
            None => Value::Null,
        },
        other => panic!("no function {other}"),
    });
}

fn edge_in(v: &Value) -> EdgeAt {
    match v {
        Value::Null => EdgeAt::Open,
        Value::String(s) if s == "unread" => EdgeAt::Unread,
        other => EdgeAt::Tick(tick_in(other)),
    }
}

/// A tick alike on the axis and in its source, or `[axis, source]`.
fn tick_in(v: &Value) -> Tick {
    match v {
        Value::Array(pair) => Tick {
            axis: int(&pair[0]),
            source: int(&pair[1]),
        },
        both => Tick {
            axis: int(both),
            source: int(both),
        },
    }
}

fn tick_out(t: Tick) -> Value {
    match t.axis == t.source {
        true => json!(t.axis),
        false => json!([t.axis, t.source]),
    }
}

fn edge_out(e: EdgeAt) -> Value {
    match e {
        EdgeAt::Tick(t) => tick_out(t),
        EdgeAt::Open => Value::Null,
        EdgeAt::Unread => json!("unread"),
    }
}

fn known(v: &Value) -> Known {
    Known {
        start: tick_in(&v["start"]),
        end: tick_in(&v["end"]),
    }
}

/// Gaps as `[from, to]`; their levels don't matter to a span.
fn gaps_in(v: &Value) -> Vec<Gap> {
    (v.as_array().unwrap().iter())
        .map(|g| Gap {
            from: int(&g[0]),
            to: int(&g[1]),
            level: false,
        })
        .collect()
}

/// A row's `map`: its channel's ticks where the axis has them, where it gives none.
fn map_in(v: &Value) -> Mapping {
    opt(v, |m| {
        Mapping::new(int(&m["origin"]), int(&m["offset"]), ratio(&m["m"]))
    })
    .unwrap_or(Mapping::IDENTITY)
}

fn dense_in(v: &Value) -> Dense {
    Dense {
        edges: (uint(&v["edges"][0]), uint(&v["edges"][1])),
        ticks: f(&v["ticks"]),
        exact: opt(&v["exact"], |e| (f(&e["high"]), f(&e["known"]))),
        share: opt(&v["share"], |s| (f(&s[0]), f(&s[1]))),
    }
}

fn dense_out(d: Dense) -> Value {
    json!({
        "edges": [d.edges.0, d.edges.1],
        "ticks": num(d.ticks),
        "exact": d.exact.map(|(high, known)| json!({"high": num(high), "known": num(known)})),
        "share": d.share.map(|(least, most)| json!([num(least), num(most)])),
    })
}

fn analog_at(r: AnalogAt) -> Value {
    match r {
        AnalogAt::Value(v) => json!({"kind": "value", "value": num(v)}),
        AnalogAt::Range { min, max } => json!({"kind": "range", "min": num(min), "max": num(max)}),
        AnalogAt::None => json!({"kind": "none"}),
    }
}

#[test]
fn probe() {
    run("probe", |name, a, _| match name {
        "pulse_from_edges" => {
            let t = ticks(&a["edges"]["ticks"]);
            let edges = Edges {
                level: bit(&a["edges"]["level"]),
                ticks: &t,
            };
            let source = opt(&a["edges"]["source"], ticks);
            let source = SourceTicks {
                map: map_in(&a["map"]),
                ticks: source.as_deref(),
            };
            let p = probe::pulse_from_edges(
                &edges,
                source,
                int(&a["from"]),
                int(&a["to"]),
                known(&a["known"]),
                int(&a["tick"]),
            );
            json!({"level": u8::from(p.level), "start": edge_out(p.start), "end": edge_out(p.end), "next": edge_out(p.next)})
        }
        "pulse_figures" => {
            let p = &a["pulse"];
            let pulse = Pulse {
                level: bit(&p["level"]),
                start: edge_in(&p["start"]),
                end: edge_in(&p["end"]),
                next: edge_in(&p["next"]),
            };
            let fig = probe::pulse_figures(&pulse, ratio(&a["timebase"]), known(&a["known"]), m(a));
            let mut out = Map::new();
            out.insert("level".into(), json!(fig.level));
            out.insert("width".into(), json!(fig.width_said()));
            out.insert("inverse_width".into(), json!(fig.inverse_width));
            out.insert("period".into(), json!(fig.period));
            out.insert("frequency".into(), json!(fig.frequency));
            out.insert("duty".into(), json!(fig.duty));
            Value::Object(out)
        }
        "format_duty" => json!(probe::format_duty(int(&a["high"]), int(&a["period"]))),
        "analog_from_samples" => with_samples(a, |s, runs| {
            analog_at(probe::analog_from_samples(
                runs,
                int(&a["end"]),
                s,
                f(&a["t0"]),
                f(&a["t1"]),
                f(&a["tick"]),
            ))
        }),
        "analog_from_overview" => analog_overview(&a["overview"], |ov| {
            analog_at(probe::analog_from_overview(ov, f(&a["t0"]), f(&a["t1"])))
        }),
        "known_span" => {
            let c = &a["channel"];
            let gaps = gaps_in(&c["gaps"]);
            let source = opt(&c["source"], |s| SourcePlace {
                start: int(&s["start"]),
                end: int(&s["end"]),
                gaps: gaps_in(&s["gaps"]),
            });
            let place = ChannelPlace::Digital {
                start: int(&c["start"]),
                end: int(&c["end"]),
                gaps: &gaps,
                map: map_in(&c["map"]),
                source: source.as_ref(),
            };
            let k = probe::known_span(&place, opt(&a["tick"], int)).unwrap();
            json!({"start": tick_out(k.start), "end": tick_out(k.end)})
        }
        "data_end" => {
            let r = &a["runs"];
            let b = breaks(&r["breaks"]);
            let grid = escapement_tickwave_format::model::Grid::new(
                ratio(&r["period"]),
                opt(&r["phase"], ratio),
            )
            .unwrap();
            let runs = Runs {
                first: int(&r["first"]),
                grid,
                count: uint(&r["count"]),
                breaks: &b,
                map: map_in(&r["map"]),
            };
            json!(runs::data_end(
                &runs,
                opt(&a["kept_to"], int),
                int(&a["length"])
            ))
        }
        "dense_from_edges" => {
            let t = ticks(&a["edges"]["ticks"]);
            let edges = Edges {
                level: bit(&a["edges"]["level"]),
                ticks: &t,
            };
            let source = opt(&a["edges"]["source"], ticks);
            let source = SourceTicks {
                map: map_in(&a["map"]),
                ticks: source.as_deref(),
            };
            dense_out(probe::dense_from_edges(
                &edges,
                source,
                f(&a["t0"]),
                f(&a["t1"]),
                known(&a["known"]),
            ))
        }
        "dense_from_overview" => {
            let o = &a["overview"];
            let bytes = |v: &Value| {
                (v.as_array().unwrap().iter())
                    .map(|x| u8::try_from(uint(x)).unwrap())
                    .collect::<Vec<_>>()
            };
            let (density, duty) = (bytes(&o["density"]), bytes(&o["duty"]));
            let ov = DigitalOverview {
                bucket: int(&o["bucket"]),
                start: int(&o["start"]),
                density: &density,
                duty: &duty,
            };
            dense_out(probe::dense_from_overview(
                &ov,
                f(&a["t0"]),
                f(&a["t1"]),
                known(&a["known"]),
                int(&a["length"]),
                m(a),
            ))
        }
        "dense_figures" => json!(probe::dense_figures(
            &dense_in(&a["dense"]),
            ratio(&a["timebase"]),
            step(a)
        )),
        other => panic!("probe has no {other}"),
    });
}

fn role_in(v: &Value) -> escapement_tickwave_format::annotations::Role {
    escapement_tickwave_format::annotations::Role {
        name: v["name"].as_str().unwrap().into(),
        label: v["label"].as_str().unwrap().into(),
        colour: opt(&v["colour"], |c| {
            escapement_tickwave_format::annotations::Colour {
                day: c["day"].as_str().unwrap().into(),
                night: c["night"].as_str().unwrap().into(),
            }
        }),
        weight: f(&v["weight"]),
        dash: opt(&v["dash"], floats),
    }
}

#[test]
fn roles() {
    run("roles", |name, a, _| match name {
        "look" => {
            let roles: Vec<_> = a["roles"].as_array().unwrap().iter().map(role_in).collect();
            let h = &a["host"];
            let host = roles::Host {
                colour: h["colour"].as_str().map(str::to_owned),
                weight: h.get("weight").map(f),
                dash: h.get("dash").map(|d| match d.as_str() {
                    Some("none") => Dash::Solid,
                    _ => Dash::Pattern(floats(d)),
                }),
            };
            match roles::look(&roles, a["name"].as_str().unwrap(), host, bit(&a["night"])) {
                None => Value::Null,
                Some(l) => json!({
                    "label": l.label,
                    "colour": match l.colour {
                        LookColour::Host(c) => c,
                        LookColour::Stored([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}"),
                        LookColour::Trace => "trace".into(),
                        LookColour::Ink => "ink".into(),
                    },
                    "weight": num(l.weight),
                    "dash": match &l.dash {
                        Dash::Solid => Value::Null,
                        Dash::Pattern(p) => floats_out(p),
                    },
                }),
            }
        }
        "stretches" => {
            let names: Vec<&str> = a["roles"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_str().unwrap())
                .collect();
            let roles: Vec<_> = names
                .iter()
                .map(|&n| {
                    role_in(
                        &json!({"name": n, "label": n, "colour": null, "weight": 0, "dash": null}),
                    )
                })
                .collect();
            let spans: Vec<(i64, i64, &str)> = (a["spans"].as_array().unwrap().iter())
                .map(|s| (int(&s[0]), int(&s[1]), s[2].as_str().unwrap()))
                .collect();
            Value::Array(
                roles::stretches(&spans, &roles, int(&a["px0"]), int(&a["px1"]))
                    .into_iter()
                    .map(|s| json!([s.px0, s.px1, s.role.map(|r| names[r])]))
                    .collect(),
            )
        }
        "length_at" => {
            let paths: Vec<Vec<f64>> = a["paths"].as_array().unwrap().iter().map(floats).collect();
            num(roles::length_at(&paths, f(&a["x"])))
        }
        "dash_fits" => json!(dash_fits(&floats(&a["numbers"]))),
        other => panic!("no function {other}"),
    });
}

/// An annotation as a notes row gives it: the fields it names, the rest none.
fn annotation(v: &Value) -> Annotation {
    let text = |k: &str| v[k].as_str().map(str::to_owned);
    Annotation {
        id: text("id").unwrap(),
        source: None,
        target: None,
        start: v["start"].as_i64().unwrap_or(0),
        end: v["end"].as_i64(),
        channels: (v["channels"].as_array().into_iter().flatten())
            .map(|c| c.as_str().unwrap().to_owned())
            .collect(),
        label: text("label"),
        kind: None,
        text: None,
        paint: text("paint"),
        measure: None,
        values: v["values"].as_object().map(|m| {
            m.iter()
                .map(|(k, x)| (k.clone(), x.as_str().unwrap().to_owned()))
                .collect()
        }),
    }
}

fn names(v: &Value) -> Vec<String> {
    (v.as_array().unwrap().iter())
        .map(|x| x.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn notes() {
    run("notes", |name, a, _| match name {
        "layout" => {
            let given: Vec<(i64, Option<i64>, String, Option<i64>)> = (a["notes"].as_array())
                .unwrap()
                .iter()
                .map(|n| {
                    let text = n["text"].as_str().unwrap().to_owned();
                    (int(&n["start"]), n["end"].as_i64(), text, n["at"].as_i64())
                })
                .collect();
            let notes: Vec<NoteIn<'_>> = (given.iter())
                .map(|(start, end, text, at)| NoteIn {
                    start: *start,
                    end: *end,
                    text,
                    at: *at,
                })
                .collect();
            let per_char = f(&a["measure_per_char"]);
            let per_tick = a.get("per_tick").map_or(1.0, f);
            let out = notes::layout(
                &notes,
                |t| t as f64 * per_tick,
                f(&a["left"])..f(&a["right"]),
                uint(&a["lanes"]) as usize,
                |s: &str| s.chars().count() as f64 * per_char,
                f(&a["gap"]),
            );
            let out: Vec<Value> = (out.iter())
                .map(|n| {
                    json!({"note": n.note, "lane": n.lane, "x0": num(n.x0), "x1": num(n.x1),
                        "point": n.point, "label": n.label, "label_x": num(n.label_x),
                        "left": num(n.left), "right": num(n.right)})
                })
                .collect();
            Value::Array(out)
        }
        "elide" => {
            let per_char = f(&a["measure_per_char"]);
            let text = a["text"].as_str().unwrap();
            json!(notes::elide(text, f(&a["room"]), |s: &str| {
                s.chars().count() as f64 * per_char
            }))
        }
        "takes" => {
            let named = names(&a["named"]);
            let named: HashSet<&str> = named.iter().map(String::as_str).collect();
            json!(notes::takes(
                &annotation(&a["annotation"]),
                &names(&a["channels"]),
                &named
            ))
        }
        "by_time" => {
            let mut list: Vec<Annotation> = (a["annotations"].as_array().unwrap().iter())
                .map(annotation)
                .collect();
            list.sort_by(notes::by_time);
            json!(list.iter().map(|x| &x.id).collect::<Vec<_>>())
        }
        "text" => json!(notes::text(&annotation(&a["annotation"]))),
        "around" => {
            let r = notes::around(
                int(&a["start"]),
                a["end"].as_i64(),
                int(&a["length"]),
                int(&a["closest"]),
            );
            json!([r.start, r.end])
        }
        "inset_window" => {
            let pad = match (a["pad_share"].as_f64(), a["pad_ticks"].as_i64()) {
                (Some(share), _) => notes::Pad::Share(share),
                (None, Some(ticks)) => notes::Pad::Ticks(ticks),
                (None, None) => notes::Pad::default(),
            };
            let r =
                notes::inset_window(int(&a["start"]), a["end"].as_i64(), int(&a["length"]), pad);
            json!([r.start, r.end])
        }
        other => panic!("notes has no {other}"),
    });
}

fn dash_out(d: &Dash) -> Value {
    match d {
        Dash::Solid => json!("solid"),
        Dash::Pattern(p) => floats_out(p),
    }
}

fn dash_in(v: &Value) -> Dash {
    match v.as_str() {
        Some("solid") => Dash::Solid,
        _ => Dash::Pattern(floats(v)),
    }
}

fn overlay_scale(v: &Value) -> OverlayScale {
    match v.as_str() {
        Some("shared") => OverlayScale::Shared,
        Some("own") => OverlayScale::Own,
        other => panic!("no scale {other:?}"),
    }
}

fn ranges_in(v: &Value) -> Vec<Option<ValueRange>> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| opt(r, range_in))
        .collect()
}

fn ranges_out(rs: &[Option<ValueRange>]) -> Value {
    Value::Array(
        rs.iter()
            .map(|r| r.map_or(Value::Null, range_out))
            .collect(),
    )
}

fn limits_out(l: &ScaleLimits) -> Value {
    json!({"whole": range_out(l.whole), "min_span": num(l.min_span), "max_span": num(l.max_span)})
}

#[test]
fn overlay() {
    let indices = |v: &Value| -> Vec<usize> { ticks(v).into_iter().map(|c| c as usize).collect() };
    run("overlay", |name, a, _| match name {
        "rows" => {
            let members: Vec<Vec<usize>> = a["overlays"]
                .as_array()
                .unwrap()
                .iter()
                .map(indices)
                .collect();
            let rows = overlay::rows(&indices(&a["order"]), members, &indices(&a["unavailable"]));
            Value::Array(
                (rows.iter())
                    .map(|r| match r {
                        RowOf::Channel(c) => json!({"channel": c}),
                        RowOf::Overlay { overlay, traces } => {
                            json!({"overlay": overlay, "traces": traces})
                        }
                    })
                    .collect(),
            )
        }
        "ranges" => ranges_out(&overlay::ranges(
            overlay_scale(&a["scale"]),
            &ranges_in(&a["fits"]),
        )),
        "limits" => {
            let resolutions: Vec<Option<f64>> = a["resolutions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| opt(r, f))
                .collect();
            let got = overlay::limits(
                overlay_scale(&a["scale"]),
                &ranges_in(&a["wholes"]),
                &resolutions,
            );
            Value::Array(
                got.iter()
                    .map(|l| l.as_ref().map_or(Value::Null, limits_out))
                    .collect(),
            )
        }
        "zoom_each" | "move_each" => {
            let ranges: Vec<ValueRange> = a["ranges"]
                .as_array()
                .unwrap()
                .iter()
                .map(range_in)
                .collect();
            let lims: Vec<ScaleLimits> =
                a["limits"].as_array().unwrap().iter().map(limits).collect();
            let got = match name {
                "zoom_each" => overlay::zoom_each(&ranges, &lims, f(&a["place"]), f(&a["factor"])),
                _ => overlay::move_each(&ranges, &lims, f(&a["share"])),
            };
            Value::Array(got.into_iter().map(range_out).collect())
        }
        "resolutions" | "wholes" => {
            let own: Vec<Option<f64>> = (a["own"].as_array().unwrap().iter())
                .map(|r| opt(r, f))
                .collect();
            let scale = overlay_scale(&a["scale"]);
            match name {
                "resolutions" => Value::Array(
                    (overlay::resolutions(scale, &own).into_iter())
                        .map(|r| r.map_or(Value::Null, num))
                        .collect(),
                ),
                _ => Value::Array(
                    (overlay::wholes(scale, &ranges_in(&a["raws"]), &own).into_iter())
                        .map(|w| {
                            w.map_or(
                                Value::Null,
                                |w| json!({"lo": num(w.lo), "hi": num(w.hi), "place": w.place}),
                            )
                        })
                        .collect(),
                ),
            }
        }
        "dash_runs" => {
            let steep = (a["steep"].as_array().unwrap().iter()).map(|r| (f(&r[0]), f(&r[1])));
            let got = overlay::dash_runs(f(&a["a"]), f(&a["b"]), &floats(&a["pattern"]), steep);
            Value::Array(
                got.into_iter()
                    .map(|(x0, x1)| json!([num(x0), num(x1)]))
                    .collect(),
            )
        }
        "neutral" => overlay::neutral(uint(&a["place"]) as usize).map_or(
            Value::Null,
            |n| json!({"token": n.token, "fallback": floats_out(n.fallback)}),
        ),
        "dash" => {
            let given = opt(&a["dash"], floats);
            let tokens = a["tokens"].as_object().unwrap().clone();
            dash_out(&overlay::dash(
                given.as_deref(),
                uint(&a["place"]) as usize,
                |name| tokens.get(name).map(floats),
            ))
        }
        "colour" => {
            let own = opt(&a["colour"], |c| Colour {
                day: c["day"].as_str().unwrap().into(),
                night: c["night"].as_str().unwrap().into(),
            });
            match overlay::colour(
                a["series"].as_str().map(str::to_owned),
                own.as_ref(),
                uint(&a["place"]) as usize,
                bit(&a["night"]),
            ) {
                TraceColour::Series(c) => json!(c),
                TraceColour::Stored([r, g, b]) => json!(format!("#{r:02x}{g:02x}{b:02x}")),
                TraceColour::Trace => json!("trace"),
                TraceColour::Ink2 => json!("ink2"),
            }
        }
        "swatch_length" => num(overlay::swatch_length(
            &dash_in(&a["dash"]),
            f(&a["line_width"]),
            f(&a["at_least"]),
        )),
        other => panic!("overlay has no {other}"),
    });
}

/// The neutral dashes' fallbacks are the values tickwave's copy of the design system's tokens
/// gives, which the design job holds to the site's: the renderers that read the tokens and those
/// that can't draw alike.
#[test]
fn the_neutral_dashes_fallbacks_are_the_tokens() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../site/tokens.css");
    let css = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    for n in overlay::NEUTRAL {
        let at = css
            .find(&format!("{}:", n.token))
            .unwrap_or_else(|| panic!("no {}", n.token));
        let value = css[at + n.token.len() + 1..].split(';').next().unwrap();
        let numbers: Vec<f64> = value
            .split_whitespace()
            .map(|x| x.parse().unwrap())
            .collect();
        assert_eq!(numbers, n.fallback, "{}", n.token);
    }
}

/// shaped.json: the table's recording read with its channels moved by each row's `offsets`.
#[test]
fn shaped() {
    let file = common::tabled(&table("shaped")["recording"]);
    let rec = Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap();
    let never = AtomicBool::new(false);
    run("shaped", |name, args, _| {
        let offsets = args["offsets"].as_array().unwrap();
        let moves: Vec<(usize, i64)> = offsets.iter().map(int).enumerate().collect();
        let moved = rec.moved(&moves).unwrap();
        let c = || uint(&args["channel"]) as usize;
        let (from, to) = (|| int(&args["from"]), || int(&args["to"]));
        match name {
            "info" => {
                let channels: Vec<Value> = (0..moved.channels().len())
                    .map(|c| {
                        let known = moved.known(c).unwrap();
                        json!({"start": known.start(), "end": known.end()})
                    })
                    .collect();
                json!({"length": moved.length(), "channels": channels})
            }
            "edges" => {
                let (level, ticks) = moved.edges(c(), from(), to(), &never).unwrap();
                json!({"level": u8::from(level), "ticks": ticks})
            }
            "edge_count" => json!(moved.edge_count(c(), from(), to(), &never).unwrap()),
            "periods" => match moved.periods(c(), from()..to(), &never).unwrap().stats {
                None => Value::Null,
                Some(s) => stats_out(&s),
            },
            "samples" => {
                let first = moved.index_at(c(), from()).unwrap();
                let end = moved.index_at(c(), to()).unwrap();
                let mut values = Vec::new();
                moved
                    .each_sample(c(), first, end, &never, |_, v, _| {
                        values.push(num(v));
                        Ok(())
                    })
                    .unwrap();
                json!({"first": first, "values": values})
            }
            other => panic!("shaped: no fn {other}"),
        }
    });
}

/// A paint span as the table writes it: `{span: [start, end], role, from}`, `from` an analysis's
/// place or an annotation's arrival.
fn paint_span(v: &Value) -> PaintSpan {
    let from = &v["from"];
    PaintSpan {
        span: int(&v["span"][0])..int(&v["span"][1]),
        role: v["role"].as_str().unwrap().to_owned(),
        from: match from["by"].as_str().unwrap() {
            "decoded" => PaintFrom::Decoded {
                analysis: usize::try_from(uint(&from["analysis"])).unwrap(),
            },
            "sidecar" => PaintFrom::Sidecar {
                arrival: uint(&from["arrival"]),
            },
            other => panic!("no paint from {other}"),
        },
    }
}

fn count32(v: &Value) -> u32 {
    u32::try_from(uint(v)).unwrap()
}

/// A row's recording: its digital channels, each low at tick 0 with its edges, at 1 GHz, and the
/// row's one table over its trace, from a sidecar naming the recording.
fn fold_recording(a: &Value) -> (Recording, Persistence) {
    let channels = a["channels"].as_object().unwrap();
    let names: Vec<&str> = channels.keys().map(String::as_str).collect();
    let lines: Vec<Vec<i64>> = channels.values().map(ticks).collect();
    let length = int(&a["length"]);
    let file = digital_file(
        digital_declaration(&names, 1_000_000_000, "test", 6),
        &lines,
        length,
    );
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let span = opt(&a["span"], |v| {
        format!("span = \"{}\"\n", v.as_str().unwrap())
    });
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"t\"\nanchor = \"{}\"\naround = \"{}\"\n{}\
         traces = [{{ channel = \"{}\" }}]\n",
        a["anchor"].as_str().unwrap(),
        a["around"].as_str().unwrap(),
        span.unwrap_or_default(),
        a["trace"].as_str().unwrap(),
    );
    let bytes: Arc<dyn Bytes> = Arc::new(file);
    let rec = Recording::open(bytes, Cache::new(1 << 20))
        .unwrap()
        .with_sidecar(&hand, &[])
        .unwrap();
    let mut tables = rec.persistences().unwrap();
    assert_eq!(tables.len(), 1, "{hand}");
    (rec, tables.remove(0))
}

/// A row's fold to its end: what it folded, its total, whether it completed, and its trace's
/// counts, a list a pixel row.
fn fold_row(a: &Value) -> Value {
    let (rec, p) = fold_recording(a);
    let window = int(&a["window"][0])..int(&a["window"][1]);
    let columns = u32::try_from(uint(&a["columns"])).unwrap();
    let height = u32::try_from(uint(&a["height"])).unwrap();
    let grid = persistence::Grid::new(window, columns, vec![RowGrid::new(0, height, vec![])]);
    let mut fold = Fold::new(&p, grid).unwrap();
    let cancel = AtomicBool::new(false);
    for _ in 0..1000 {
        if fold
            .step(&rec, Budget::occurrences(1 << 20), &cancel)
            .unwrap()
            == Progress::Complete
        {
            break;
        }
    }
    let counts = fold.counts(0);
    let rows: Vec<Value> = (0..height as usize)
        .map(|y| json!(counts.get(y * columns as usize..(y + 1) * columns as usize)))
        .collect();
    json!({
        "folded": fold.folded(0),
        "total": fold.total(0),
        "complete": fold.complete(),
        "counts": rows,
    })
}

/// A table of a trace on each of channels C0, C1, ..., `n` of them, the trace's own.
fn table_of(n: usize) -> persistence::Persistence {
    let names: Vec<String> = (0..n).map(|c| format!("C{c}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let lines = vec![vec![10, 20]; names.len()];
    let file = digital_file(
        digital_declaration(&names, 1_000_000_000, "test", 6),
        &lines,
        100,
    );
    let id = Footer::parse_file(&file).unwrap().header.content_id;
    let traces: Vec<String> = (names.iter())
        .map(|n| format!("{{ channel = \"{n}\" }}"))
        .collect();
    let hand = format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"t\"\nanchor = \"C0:rise\"\naround = \"-1ns..1ns\"\n\
         traces = [{}]\n",
        traces.join(", ")
    );
    let bytes: Arc<dyn Bytes> = Arc::new(file);
    let rec = (Recording::open(bytes, Cache::new(1 << 20)).unwrap())
        .with_sidecar(&hand, &[])
        .unwrap();
    rec.persistences().unwrap().remove(0)
}

/// A row's table laid out (`table_of`), its traces digital where the row says and unavailable
/// where its `unavailable` says, none where it has none, as `rows` reads them through its
/// `digital` and `unavailable`.
fn rows_row(a: &Value) -> Value {
    let digital: Vec<bool> = a["digital"].as_array().unwrap().iter().map(bit).collect();
    let unavailable: Vec<bool> = (a["unavailable"].as_array()).map_or_else(
        || vec![false; digital.len()],
        |u| u.iter().map(bit).collect(),
    );
    let p = table_of(digital.len());
    let laid = persistence::rows(&p, |c| digital[c], |c| unavailable[c]);
    json!(
        (laid.into_iter())
            .map(|r| match r {
                Row::Digital { trace } => json!({ "digital": trace }),
                Row::Analog { traces } => json!({ "analog": traces }),
                _ => panic!("rows: a row of a kind this test doesn't know"),
            })
            .collect::<Vec<_>>()
    )
}

/// A row's table's looks' places (`table_of`), its traces digital where the row says.
fn places_row(a: &Value) -> Value {
    let digital: Vec<bool> = a["digital"].as_array().unwrap().iter().map(bit).collect();
    json!(persistence::places(&table_of(digital.len()), |c| digital[c]))
}

fn needs(v: &Value) -> Needs {
    let mut n = Needs::default();
    n.span = opt(&v["span"], |s| s.as_str().unwrap().to_owned());
    n.anchors = opt(&v["anchors"], |a| {
        a.as_array()
            .unwrap()
            .iter()
            .map(|x| uint(x) as usize)
            .collect()
    })
    .unwrap_or_default();
    n.paint = opt(&v["paint"], bit).unwrap_or(false);
    n.decoded = opt(&v["decoded"], bit).unwrap_or(false);
    n
}

#[test]
fn persistence() {
    let groups: &[&str] = &[
        "rows", "paint_at", "shade", "words", "readout", "limits", "rule", "fold", "waiting",
    ];
    run_groups("persistence", Some(groups), |name, a, _| match name {
        "rows" => rows_row(a),
        "places" => places_row(a),
        "paint_at" => {
            let spans: Vec<PaintSpan> = (a["paint"].as_array().unwrap().iter())
                .map(paint_span)
                .collect();
            json!(persistence::paint_at(&spans, int(&a["tick"])))
        }
        "shade" => json!(persistence::shade(count32(&a["count"]), uint(&a["folded"]))),
        "pixels_at_most" => json!(persistence::PIXELS_AT_MOST),
        "fold_ratio" => {
            // A grid of `width` by `height` CSS px at a ratio: its columns and its rows.
            let (width, height) = (f(&a["width"]), f(&a["height"]));
            let sides = |r: f64| ((width * r).round() as u64, (height * r).round() as u64);
            let r = persistence::fold_ratio(
                f(&a["dpr"]),
                |r| sides(r).0 * sides(r).1,
                persistence::PIXELS_AT_MOST,
            );
            json!([sides(r).0, sides(r).1])
        }
        "anchor_rule" => {
            let f = |v: &Value| v.as_f64().unwrap();
            json!(persistence::anchor_rule(
                f(&a["window"][0]),
                f(&a["window"][1]),
                f(&a["left"]),
                f(&a["right"]),
            ))
        }
        "key_words" => json!(persistence::key_words(
            uint(&a["folded"]),
            opt(&a["total"], uint),
            bit(&a["complete"]),
            bit(&a["spanned"]),
        )),
        "unreadable_words" => json!(persistence::unreadable_words(a["name"].as_str().unwrap())),
        "unavailable_words" => json!(persistence::unavailable_words(a["name"].as_str().unwrap())),
        "reading_words" => json!(persistence::reading_words(
            int(&a["from_anchor"]),
            ratio(&a["timebase"]),
            step(a),
            count32(&a["count"]),
            uint(&a["folded"]),
        )),
        "fold" => fold_row(a),
        "waiting_words" => json!(persistence::waiting_words(
            &needs(&a["needs"]),
            a["decode"].as_str(),
        )),
        other => panic!("persistence: no function {other}"),
    });
}
