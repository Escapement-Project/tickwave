//! The tables in testdata/look/: what each rule says of a small capture, and what it leaves out.
//! testdata/look/README.md gives a row's layout.

mod drawn;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_look::{
    Analog, Back, Beside, Channel, Class, Digital, Dots, Lasts, Lengths, Look, Place, Spot, Unseen,
    beside, look, pulses, swings,
};
use escapement_tickwave_view::{Cache, Recording};
use serde_json::{Map, Value, json};

use drawn::{int, list};

fn looked(rec: &Recording) -> Look {
    look(rec, &[], &(0..rec.length()), &AtomicBool::new(false)).unwrap()
}

/// `expect` against `got`: a number to a millionth, or as `near` as `by` says, and of an object the
/// fields that `expect` names.
fn matches(expect: &Value, got: &Value) -> bool {
    match (expect, got) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            (a - b).abs() <= 1e-6 * a.abs().max(b.abs())
        }
        (Value::Object(a), Value::Number(b)) => {
            let [near, by] = ["near", "by"].map(|k| a[k].as_f64().unwrap());
            (near - b.as_f64().unwrap()).abs() <= by
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| matches(a, b))
        }
        (Value::Object(a), Value::Object(b)) => a
            .iter()
            .all(|(k, v)| b.get(k).is_some_and(|b| matches(v, b))),
        _ => expect == got,
    }
}

/// Holds every row of testdata/look/`table`.json to what `say` makes of its recording.
fn check(table: &str, say: impl Fn(&Value, &Recording) -> Value) {
    check_rows(table, |test| {
        let file = Arc::new(drawn::recording(test));
        say(test, &Recording::open(file, Cache::new(1 << 20)).unwrap())
    });
}

/// Holds every row of testdata/look/`table`.json to what `say` makes of it.
fn check_rows(table: &str, say: impl Fn(&Value) -> Value) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/look")
        .join(format!("{table}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let read: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let mut wrong = Vec::new();
    for test in list(&read["tests"]) {
        let got = say(test);
        if !matches(&test["expect"], &got) {
            let (name, expect) = (&test["name"], &test["expect"]);
            wrong.push(format!("{name}\n  expected {expect}\n  got      {got}"));
        }
    }
    assert!(wrong.is_empty(), "{table}.json:\n{}", wrong.join("\n"));
}

/// What `say` makes of each digital channel, by its name.
fn each_digital(rec: &Recording, say: impl Fn(&Digital) -> Value) -> Value {
    let channels = looked(rec).channels;
    let named = rec.channels().iter().zip(channels);
    let told = named.filter_map(|(info, channel)| match channel {
        Channel::Digital(d) => Some((info.name.clone(), say(&d))),
        _ => None,
    });
    Value::Object(told.collect::<Map<_, _>>())
}

fn unseen(u: &Unseen) -> Value {
    let first: Value = u.first.iter().map(|r| json!([r.start, r.end])).collect();
    json!({"count": u.count, "ticks": u.ticks, "samples": u.samples, "first": first})
}

#[test]
fn edges_and_what_was_not_seen() {
    check("edges", |_, rec| {
        let told = rec.channels().iter().zip(looked(rec).channels);
        let told = told.map(|(info, channel)| {
            let said = match channel {
                Channel::Digital(d) => {
                    let e = &d.edges;
                    json!({
                        "starts": e.starts, "count": e.count, "first": e.first, "last": e.last,
                        "low": e.time[0], "high": e.time[1], "unseen": unseen(&d.unseen),
                    })
                }
                Channel::Analog(a) => {
                    let range = a.range.map(|(least, most, mean)| [least, most, mean]);
                    json!({"samples": a.samples, "range": range, "unseen": unseen(&a.unseen)})
                }
                Channel::Untold => Value::Null,
            };
            (info.name.clone(), said)
        });
        Value::Object(told.collect::<Map<_, _>>())
    });
}

fn classes(classes: &[Class]) -> Value {
    let one = |c: &Class| json!([c.count, c.least, c.most, c.median, c.total, c.first]);
    classes.iter().map(one).collect()
}

#[test]
fn lengths_by_class() {
    check("lengths", |_, rec| {
        each_digital(
            rec,
            |d| json!({"low": classes(&d.low), "high": classes(&d.high), "all": classes(&d.all)}),
        )
    });
}

/// The pulses of `window` in a grid, a character a cell.
fn drawn_dots(dots: &Dots) -> Value {
    let cell = |cell: &u8| match *cell {
        0 => '.',
        c if c & Dots::ODD != 0 => '!',
        Dots::LOW => '_',
        Dots::HIGH => '^',
        _ => 'x',
    };
    let lines = dots.cells.chunks(dots.across);
    lines
        .map(|line| line.iter().map(cell).collect::<String>())
        .collect()
}

#[test]
fn pulses_unlike_the_rest_by_how_long_they_last() {
    let cancel = AtomicBool::new(false);
    check("lasts", |test, rec| {
        let channels = (0..).zip(rec.channels()).map(|(c, info)| {
            let lasts = Lasts::of(rec, c, &cancel).unwrap();
            let mut odd = Vec::new();
            pulses(rec, c, &(0..rec.length()), &cancel, |p| {
                if lasts.is_odd(p) {
                    odd.push(json!([p.length(), p.from.axis]));
                }
            })
            .unwrap();
            let mut said = json!({"odd": odd});
            if let Some(grid) = test["grid"].as_object() {
                let scale = lasts.scale().unwrap();
                let window = int(&grid["window"][0])..int(&grid["window"][1]);
                let size = (int(&grid["across"]) as f64, int(&grid["down"]) as usize);
                let dots = lasts.dots(rec, &window, size, &scale, &cancel).unwrap();
                said["dots"] = drawn_dots(&dots);
                let near = grid.get("near").map(|places| {
                    let of = |p: &Value| {
                        let at = [0, 1, 2].map(|k| p[k].as_f64().unwrap());
                        let spot = Spot {
                            across: size.0,
                            tall: (size.1 - 1) as f64,
                            at: (at[0], at[1]),
                        };
                        let near = lasts.near(rec, &window, (&spot, at[2]), &scale, &cancel);
                        near.unwrap().map(|p| json!([p.length(), p.from.axis]))
                    };
                    list(places).iter().map(of).collect::<Value>()
                });
                if let Some(near) = near {
                    said["near"] = near;
                }
                let marks = scale.labels(0.0);
                said["marks"] = marks.map(|(_, says)| says.replace('\u{a0}', " ")).collect();
            }
            (info.name.clone(), said)
        });
        Value::Object(channels.collect::<Map<_, _>>())
    });
}

#[test]
fn whether_one_figure_stands_for_lengths() {
    check_rows("mixed", |test| {
        let mut lengths = Lengths::default();
        for part in list(&test["lengths"]) {
            (0..int(&part[0])).for_each(|_| lengths.add(int(&part[1]), 0));
        }
        let figures = lengths
            .figures()
            .map(|f| json!([f.count, f.least, f.p5, f.median, f.p95, f.most, f.mean]));
        let step = test["step"].as_f64().unwrap_or(1.0);
        json!({"mixed": lengths.mixed(step), "figures": figures})
    });
}

#[test]
fn rises_and_falls_between_two_values() {
    let way = |lengths: &Lengths| {
        let f = lengths.figures()?;
        let first = lengths.classes().iter().map(|c| c.first).min()?;
        Some(json!([f.count, f.least, f.most, first]))
    };
    let back = |back: &Back| {
        let (f, farthest) = (back.lengths.figures()?, back.farthest?);
        Some(json!([f.count, f.least, f.most, farthest.0, farthest.1]))
    };
    check("swings", |test, rec| {
        let between = [0, 1].map(|i| test["between"][i].as_f64().unwrap());
        let all = 0..rec.length();
        let s = swings(rec, 0, between, &all, &AtomicBool::new(false)).unwrap();
        json!({
            "rises": way(&s.rises), "falls": way(&s.falls),
            "low_and_back": back(&s.low_and_back), "high_and_back": back(&s.high_and_back),
            "open": s.open, "across": s.across, "samples": s.samples, "range": s.range,
        })
    });
}

fn stretches(d: &Digital) -> Value {
    let Some(s) = &d.stretches else {
        return Value::Null;
    };
    let kinds: Vec<Value> = s
        .kinds
        .iter()
        .map(|k| {
            let classes: Vec<Value> = k
                .classes
                .iter()
                .map(|c| json!([c.count, c.median]))
                .collect();
            json!({
                "count": k.count, "first": [k.first.start, k.first.end], "edges": k.edges,
                "length": k.length, "whole": k.whole, "classes": classes,
            })
        })
        .collect();
    json!({"count": s.count, "pauses": [s.pauses.0, s.pauses.1], "kinds": kinds, "others": s.others})
}

#[test]
fn stretches_and_pauses() {
    check("stretches", |_, rec| each_digital(rec, stretches));
}

fn unit(d: &Digital) -> Value {
    d.unit.as_ref().map_or(Value::Null, |u| {
        let at: Value = u.at.iter().map(|p| p.at).collect();
        let sure: Value = u.at.iter().map(|p| p.sure).collect();
        json!({
            "ticks": u.ticks, "pulses": u.pulses, "odd": u.odd, "places": u.places, "at": at,
            "sure": sure,
        })
    })
}

#[test]
fn the_unit_of_a_line() {
    check("unit", |_, rec| each_digital(rec, unit));
}

fn extra(d: &Digital) -> Value {
    let one = |e: &escapement_tickwave_look::ExtraEdge| json!([e.at, e.short, e.until]);
    d.extra_edges.iter().map(one).collect()
}

#[test]
fn an_edge_too_many() {
    check("extra", |_, rec| each_digital(rec, extra));
}

fn follows(rec: &Recording) -> Value {
    let name = |c: usize| &rec.channels()[c].name;
    let told = looked(rec).follows.into_iter().map(|f| {
        let after = f.after.iter().map(|a| {
            let edges = if a.rises { "rises" } else { "falls" };
            json!({"edges": edges, "share": a.share, "lag": [a.lag.0, a.lag.1]})
        });
        json!({
            "channel": name(f.channel), "leader": name(f.leader),
            "after": after.collect::<Value>(), "picks_up": f.picks_up.map(|(a, b)| [a, b]),
        })
    });
    told.collect()
}

#[test]
fn which_channel_follows_which() {
    check("follows", |_, rec| follows(rec));
}

#[test]
fn beside_whose_edges() {
    check("beside", |test, rec| {
        let of = |key: &str, sure| {
            let ticks = test[key].as_array().into_iter().flatten().map(int);
            ticks.map(move |at| Place { at, sure }).collect::<Vec<_>>()
        };
        let places = [of("places", true), of("unsure", false)].concat();
        let all = 0..rec.length();
        let told = beside(rec, &[places], &all, &AtomicBool::new(false)).unwrap();
        let named = |answer: fn(&Digital) -> Value| each_digital(rec, answer);
        let mut answers = named(|_| Value::Null);
        for (c, b) in &told[0] {
            let answer = match b {
                Beside::Chance => json!("chance"),
                Beside::Edges {
                    near,
                    of,
                    within,
                    median,
                    ..
                } => {
                    json!({"near": near, "of": of, "within": within, "median": median})
                }
            };
            answers[&rec.channels()[*c].name] = answer;
        }
        answers
    });
}

fn levels(l: &Analog) -> Value {
    let kept = l.kept.iter().map(|k| {
        json!({"median": k.median, "least": k.least, "most": k.most, "samples": k.samples, "of_sum": k.of_sum})
    });
    let bursts = l.bursts.as_ref().map(|b| {
        let kinds = b.kinds.iter().map(|k| {
            json!({
                "count": k.count, "first": [k.first.start, k.first.end], "samples": k.samples,
                "mean": k.mean, "whole": k.whole,
            })
        });
        let between = b.between.iter().map(|x| json!([x.count, x.level, x.from]));
        json!({
            "over": b.over, "count": b.count, "others": b.others,
            "kinds": kinds.collect::<Value>(), "between": between.collect::<Value>(),
        })
    });
    json!({"samples": l.samples, "kept": kept.collect::<Value>(), "bursts": bursts})
}

#[test]
fn levels_an_analog_channel_keeps() {
    check("levels", |_, rec| match &looked(rec).channels[0] {
        Channel::Analog(l) if !l.kept.is_empty() => levels(l),
        _ => Value::Null,
    });
}

/// Every statement but the lengths, by the names of the rules that make one.
#[test]
fn healthy_captures_get_no_wrong_statement() {
    check("healthy", |_, rec| {
        let mut said: Vec<String> = Vec::new();
        let rules = [
            ("stretches", stretches as fn(&Digital) -> Value),
            ("unit", unit),
            ("extra", extra),
        ];
        for (rule, say) in rules {
            for (channel, told) in each_digital(rec, say).as_object().unwrap() {
                if !told.is_null() && *told != json!([]) {
                    said.push(format!("{channel}: {rule}"));
                }
            }
        }
        for f in list(&follows(rec)) {
            let (channel, leader) = (
                f["channel"].as_str().unwrap(),
                f["leader"].as_str().unwrap(),
            );
            said.push(format!("{channel}: follows {leader}"));
        }
        json!(said)
    });
}
