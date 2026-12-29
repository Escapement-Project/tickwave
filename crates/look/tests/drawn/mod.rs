//! Captures drawn from a description, as the rows of testdata/look/ have it. testdata/look/README.md gives
//! the layout.

use escapement_tickwave_format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, Kept, Shaping, SourceFormat,
    SourceHeader,
};
use escapement_tickwave_format::model::{Gap, Ratio};
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use serde_json::{Value, json};

/// A channel's edges and gaps in its source's ticks, or its samples and the breaks before some: how
/// many ticks after the sample before, and how many samples were lost there.
#[derive(Default)]
struct Wave {
    edges: Vec<i64>,
    gaps: Vec<Gap>,
    samples: Vec<f64>,
    breaks: Vec<(usize, i64, u64)>,
}

pub fn int(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| panic!("not an integer: {v}"))
}

pub fn list(v: &Value) -> &[Value] {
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
                let missing = int(&part["missing"]);
                let at = self.wave.samples.len();
                self.wave.breaks.push((at, missing, missing as u64));
            }
            _ if !part["paused"].is_null() => {
                let paused = int(&part["paused"]);
                self.wave.breaks.push((self.wave.samples.len(), paused, 0));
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
    if let Some(to) = v["lost_until"].as_i64() {
        let level = false;
        pen.wave.gaps.push(Gap { from: 0, to, level });
    }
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
pub fn recording(test: &Value) -> Vec<u8> {
    recording_in(test, WriteOptions::default())
}

/// `recording`, written as `options` say.
pub fn recording_in(test: &Value, options: WriteOptions) -> Vec<u8> {
    let described = test["channels"].as_object().unwrap();
    let mut drawn: Vec<(&String, i64, Wave)> = Vec::new();
    for (i, (name, v)) in described.iter().enumerate() {
        let leader = drawn.iter().find(|d| v["after"] == **d.0).map(|d| &d.2);
        let wave = wave(v, i as u64 + 1, leader);
        drawn.push((name, v["ticks"].as_i64().unwrap_or(1), wave));
    }
    let last = drawn.iter().map(|(_, ticks, wave)| {
        let missing: i64 = wave.breaks.iter().map(|b| b.1).sum();
        let edge = wave.edges.last().map_or(0, |t| t / ticks);
        edge.max(wave.samples.len() as i64 + missing)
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
    let mut w = Writer::new(declaration, options).unwrap();
    for (c, (_, _, wave)) in drawn.iter().enumerate() {
        write(&mut w, c, wave);
    }
    let digital = drawn.iter().filter(|d| d.2.samples.is_empty());
    let ends = digital.map(|d| {
        let ends = described[d.0]["ends"].as_i64();
        ends.unwrap_or(length * d.1)
    });
    let ends: Vec<i64> = ends.collect();
    let mut file = w.take_output();
    file.extend(w.finish(length, &ends, Finish::default()).unwrap().tail);
    file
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
        if let Some((_, ticks, lost)) = breaks.next_if(|b| b.0 == i) {
            at += ticks;
            w.run(c, at, *lost).unwrap();
        } else if i == 0 {
            w.run(c, 0, 0).unwrap();
        }
        w.sample(c, *v).unwrap();
        at += 1;
    }
}
