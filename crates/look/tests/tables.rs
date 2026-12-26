//! The tables in testdata/look/: what each rule says of a small capture, and what it leaves out.
//! testdata/look/README.md gives a row's layout.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Kept, Shaping, SourceFormat,
    SourceHeader,
};
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_look::{Beside, Channel, Class, Digital, Levels, Look, beside, look};
use escapement_tickwave_view::{Cache, Recording};
use serde_json::{Map, Value, json};

/// A channel's edges and gaps in its source's ticks, or its samples and the breaks before some.
#[derive(Default)]
struct Wave {
    edges: Vec<i64>,
    gaps: Vec<Gap>,
    samples: Vec<f64>,
    breaks: Vec<(usize, u64)>,
}

fn int(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| panic!("not an integer: {v}"))
}

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap_or_else(|| panic!("not a list: {v}"))
}

/// Numbers in no order, the same each run and unlike for each seed.
struct Any(u64);

impl Any {
    /// A number of `range`, both its ends included.
    fn of(&mut self, range: &Value) -> i64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let x = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let (least, most) = (int(&range[0]), int(&range[1]));
        least + ((x ^ (x >> 31)) % (most - least + 1) as u64) as i64
    }
}

/// Draws a wave from its description, from an edge at `at` on.
struct Pen {
    any: Any,
    at: i64,
    wave: Wave,
}

impl Pen {
    fn level(&mut self, length: i64) {
        self.at += length;
        self.wave.edges.push(self.at);
    }

    fn draw(&mut self, part: &Value) {
        match part {
            Value::Number(_) => self.level(int(part)),
            Value::Array(parts) => {
                for _ in 0..int(&parts[0]) {
                    parts[1..].iter().for_each(|p| self.draw(p));
                }
            }
            _ if !part["any"].is_null() => {
                for _ in 0..part["times"].as_i64().unwrap_or(1) {
                    let length = self.any.of(&part["any"]);
                    self.level(length);
                }
            }
            _ if !part["value"].is_null() => {
                let value = part["value"].as_f64().unwrap();
                for _ in 0..int(&part["times"]) {
                    let noise = self.any.of(&json!([-1000, 1000])) as f64 / 1000.0;
                    let by = part["noise"].as_f64().unwrap_or(0.0);
                    self.wave.samples.push(value + noise * by);
                }
            }
            _ if !part["missing"].is_null() => {
                let missing = int(&part["missing"]) as u64;
                self.wave.breaks.push((self.wave.samples.len(), missing));
            }
            _ => {
                let lost = list(&part["lost"]);
                let from = self.at + int(&lost[0]);
                let to = from + int(&lost[1]);
                let level = part["then"] == "high";
                self.wave.gaps.push(Gap { from, to, level });
                self.at = to;
                self.level(int(&lost[2]));
            }
        }
    }
}

/// A channel that toggles after another's edges, as `{"after", "edges", "by", "one_in", "lasts"}`.
fn follower(v: &Value, leader: &Wave, any: &mut Any) -> Wave {
    let rises = |i: usize| i.is_multiple_of(2);
    let mut edges = Vec::new();
    for (i, t) in leader.edges.iter().enumerate() {
        let wanted = match v["edges"].as_str() {
            Some("rises") => rises(i),
            Some("falls") => !rises(i),
            _ => true,
        };
        let one_in = v["one_in"].as_i64().unwrap_or(1);
        if wanted && any.of(&json!([1, one_in])) == 1 {
            edges.push(t + any.of(&v["by"]));
            if !v["lasts"].is_null() {
                edges.push(edges[edges.len() - 1] + any.of(&v["lasts"]));
            }
        }
    }
    Wave {
        edges,
        ..Wave::default()
    }
}

fn wave(v: &Value, seed: u64, leader: Option<&Wave>) -> Wave {
    let mut any = Any(seed);
    if let Some(leader) = leader {
        return follower(v, leader, &mut any);
    }
    let from = v["from"].as_i64().unwrap_or(0);
    let mut pen = Pen {
        any,
        at: from,
        wave: Wave::default(),
    };
    if !v["wave"].is_null() {
        pen.wave.edges.push(from);
        list(&v["wave"]).iter().for_each(|p| pen.draw(p));
    } else {
        list(&v["samples"]).iter().for_each(|p| pen.draw(p));
    }
    pen.wave
}

/// A recording of `test`'s channels, at 1 GHz, that ends 1,000 ticks after the last item. A channel
/// that gives its `ticks` has a source of its own with that many a nanosecond.
fn recording(test: &Value) -> Recording {
    let described = test["channels"].as_object().unwrap();
    let mut drawn: Vec<(&String, i64, Wave)> = Vec::new();
    for (i, (name, v)) in described.iter().enumerate() {
        let leader = drawn.iter().find(|d| v["after"] == **d.0).map(|d| &d.2);
        let wave = wave(v, i as u64 + 1, leader);
        drawn.push((name, v["ticks"].as_i64().unwrap_or(1), wave));
    }
    let last = drawn.iter().map(|(_, ticks, wave)| {
        let missing: u64 = wave.breaks.iter().map(|b| b.1).sum();
        let edge = wave.edges.last().map_or(0, |t| t / ticks);
        edge.max(wave.samples.len() as i64 + missing as i64)
    });
    let length = last.max().unwrap() + 1000;
    let mut rates: Vec<i64> = drawn.iter().map(|d| d.1).collect();
    rates.sort_unstable();
    rates.dedup();
    let declared = drawn.iter().map(|(name, ticks, wave)| {
        let kind = match wave.samples.is_empty() {
            true => DeclaredKind::digital(described[*name]["starts"] == "high"),
            false => {
                DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), AnalogCoding::F64)
            }
        };
        let kept = (rates.len() > 1).then_some(Kept {
            from: 0,
            to: length * ticks,
        });
        DeclaredChannel::new((*name).clone(), kind)
            .with_source(rates.iter().position(|r| r == ticks).unwrap() as u32)
            .with_shaping(Shaping::default().with_kept(kept))
    });
    let ghz = |n: i64| Ratio::integer(n as u64 * 1_000_000_000).unwrap();
    let source = |r: &i64| SourceHeader::new(SourceFormat::Other("test".into()), ghz(*r));
    let sources = rates.iter().map(source).collect();
    let declaration = Declaration::new(ghz(rates[0]), declared.collect(), sources);
    let mut w = Writer::new(declaration, WriteOptions::default()).unwrap();
    for (c, (_, _, wave)) in drawn.iter().enumerate() {
        write(&mut w, c, wave);
    }
    let digital = drawn.iter().filter(|d| d.2.samples.is_empty());
    let ends: Vec<i64> = digital.map(|d| length * d.1).collect();
    let mut file = w.take_output();
    file.extend(w.finish(length, &ends, Finish::default()).unwrap().tail);
    Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap()
}

fn write(w: &mut Writer, c: usize, wave: &Wave) {
    let mut gaps = wave.gaps.iter().peekable();
    for &t in &wave.edges {
        while let Some(gap) = gaps.next_if(|g| g.to <= t) {
            w.gap(c, *gap).unwrap();
        }
        w.edge(c, t).unwrap();
    }
    let mut breaks = wave.breaks.iter().peekable();
    let mut at = 0;
    for (i, v) in wave.samples.iter().enumerate() {
        if let Some((_, lost)) = breaks.next_if(|b| b.0 == i) {
            at += *lost as i64;
            w.run(c, at, *lost).unwrap();
        } else if i == 0 {
            w.run(c, 0, 0).unwrap();
        }
        w.sample(c, *v).unwrap();
        at += 1;
    }
}

fn looked(rec: &Recording) -> Look {
    look(rec, &(0..rec.length()), &AtomicBool::new(false)).unwrap()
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
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/look")
        .join(format!("{table}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let read: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let mut wrong = Vec::new();
    for test in list(&read["tests"]) {
        let got = say(test, &recording(test));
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
        json!({"ticks": u.ticks, "pulses": u.pulses, "odd": u.odd, "places": u.places, "at": u.at})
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
        let places: Vec<i64> = list(&test["places"]).iter().map(int).collect();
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

fn levels(l: &Levels) -> Value {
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
        Channel::Analog(l) => levels(l),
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
