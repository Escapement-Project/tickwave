//! Writes what the "How it works" page's decoders' figure shows, from a real SWD
//! recording decoded by the real host: a passage taken a transfer at a time, with what each of the
//! three stacked decoders had emitted after each. `web/scripts/how-it-works.ts`
//! runs it and compresses what it writes; run it from the repository:
//!
//!     cargo run --release -p escapement-tickwave-decoders --example how_it_works -- \
//!         gcc-swd-reads.tickwave FOLDER 392705800 392727950

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

use escapement_tickwave_decode::{
    AnalysisId, Binding, Host, HostOptions, Id, InputSpec, Item, Ref, Schema, Source, SourceError,
    Span, Status, Tick, TickLength, Value, Window, name, wire::WireSource,
};
use escapement_tickwave_decoders::{adiv5, swd};
use escapement_tickwave_format::decode::Index;
use escapement_tickwave_format::header::LEVEL_BIT;
use escapement_tickwave_view::{Cache, Recording};
use serde_json::json;

type Failure = Box<dyn std::error::Error>;

/// Whether a source gives its edges a tick at a time, and where the last it gave began.
#[derive(Default)]
struct Pace {
    one: AtomicBool,
    given: AtomicI64,
}

/// A source at a pace.
struct Stepped {
    inner: WireSource,
    pace: Arc<Pace>,
}

impl Source for Stepped {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let one = self.pace.one.load(Relaxed);
        self.inner
            .window(from, upto, if one { 1 } else { most }, w)?;
        // A window of one tick of edges ends at the next: it starts at the last one's end.
        self.pace.given.store(from, Relaxed);
        Ok(())
    }
    fn binding(&self) -> Binding {
        self.inner.binding()
    }
    fn ports(&self) -> Vec<bool> {
        self.inner.ports()
    }
    fn fork(&self) -> Option<Box<dyn Source>> {
        self.inner.fork()
    }
    fn tick(&self) -> Option<TickLength> {
        self.inner.tick()
    }
}

/// A host over the recording with SWD, ADIv5 and MEM-AP stacked on it, keeping the items of `keep`.
fn host(
    rec: &Arc<Recording>,
    pace: &Arc<Pace>,
    keep: Span,
) -> Result<(Host, [AnalysisId; 3]), Failure> {
    let ports = ["SWCLK", "SWDIO"].map(|n| rec.channel(n).expect("an SWD recording"));
    let inner = WireSource::new(rec.clone(), ports.to_vec())?;
    let source = Box::new(Stepped {
        inner,
        pace: pace.clone(),
    });
    let mut h = Host::new(HostOptions::default());
    let wire = InputSpec::Wire {
        source,
        local: None,
    };
    let s = h.add(name("swd"), swd::factory(), wire, &[], vec![keep])?;
    let a = h.add(
        name("adi"),
        adiv5::adi_factory(),
        InputSpec::Upstream(s),
        &[],
        vec![keep],
    )?;
    let m = h.add(
        name("mem"),
        adiv5::mem_factory(),
        InputSpec::Upstream(a),
        &[],
        vec![keep],
    )?;
    Ok((h, [s, a, m]))
}

/// An item's id in the figures: its analysis, its kind and its anchor.
fn key(a: usize, schema: &Schema, id: &Id) -> String {
    let kind = schema.kind(id.kind).map_or("?", |k| &k.name);
    format!("{a}/{kind}/{}.{}", id.anchor, id.disc)
}

/// An item as it stands: its label, with a question mark for what it can't know, where it starts and
/// ends, and whether it is closed, complete and known.
fn state(schema: &Schema, item: &Item) -> serde_json::Value {
    let unknown = item
        .fields
        .iter()
        .any(|f| matches!(f.value, Value::Unknown { .. }));
    let label = schema.label_from(schema.labels(item.id.kind), item);
    json!({
        "label": label, "start": item.start, "end": item.end,
        "ok": item.status.is_none_or(|s| s == Status::Complete), "unknown": unknown,
    })
}

/// What a figure draws of an item besides its states: its fields that lie on the wire, and what it
/// links to.
fn detail(a: usize, schemas: &[Schema], item: &Item) -> serde_json::Value {
    let schema = &schemas[a];
    let kind = schema.kind(item.id.kind).expect("its own schema");
    let fields: Vec<_> = (item.fields.iter())
        .filter_map(|f| {
            let span = f.span?;
            let decl = &kind.fields[usize::from(f.field.0)];
            let driver = f.driver.map(|d| schema.roles[usize::from(d.0)].to_string());
            let text = schema.value_text(item.id.kind, f.field, &f.value);
            Some(json!([
                decl.name.to_string(),
                text,
                span.start,
                span.end,
                driver
            ]))
        })
        .collect();
    let links: Vec<_> = (item.links.iter())
        .map(|(l, to)| {
            let to = match to {
                Ref::Own(id) => key(a, schema, id),
                Ref::Upstream(id) => key(a - 1, &schemas[a - 1], id),
                _ => "?".into(),
            };
            json!([kind.links[usize::from(l.0)].role.to_string(), to])
        })
        .collect();
    let bits: Vec<_> = (item.seqs.iter())
        .flat_map(|(_, s)| s.iter())
        .map(|e| json!([e.value, e.at]))
        .collect();
    json!({ "fields": fields, "links": links, "bits": bits })
}

/// Edges of channel `c` in `[from, to)`, after the level at `from`.
fn edges(
    file: &[u8],
    ix: &Index,
    c: usize,
    from: Tick,
    to: Tick,
) -> Result<serde_json::Value, Failure> {
    let mut high = None;
    let mut out: Vec<Tick> = vec![];
    for (k, b) in ix.blocks[c].iter().enumerate() {
        if b.end <= from || b.start >= to {
            continue;
        }
        let block = ix.block_in(file, c, k)?;
        let ticks = block.data.source_ticks().ok_or("a digital block")?;
        let before = ticks.partition_point(|&t| t < from);
        high.get_or_insert((b.row.word & LEVEL_BIT != 0) ^ (before % 2 == 1));
        out.extend(ticks[before..].iter().take_while(|&&t| t < to));
    }
    let steps: Vec<Tick> = (out
        .iter()
        .scan(from, |last, &t| Some(t - std::mem::replace(last, t))))
    .collect();
    Ok(json!({ "high": high, "steps": steps }))
}

fn main() -> Result<(), Failure> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, out, from, to] = &args[..] else {
        return Err("how_it_works RECORDING FOLDER FROM TO".into());
    };
    let (from, to): (Tick, Tick) = (from.parse()?, to.parse()?);
    let file = std::fs::read(input)?;
    let ix = Index::of_file(&file)?;
    let rec = Arc::new(Recording::open(
        Arc::new(std::fs::File::open(input)?),
        Cache::new(64 << 20),
    )?);
    let pace = Arc::new(Pace::default());
    let all = Span {
        start: Tick::MIN,
        end: Tick::MAX,
    };
    let [clock, data] = ["SWCLK", "SWDIO"].map(|n| rec.channel(n).expect("an SWD recording"));

    // The passage, a transfer at a time: each item's states, and where the transfer ends whose
    // closing brought it to each. The source gives an edge at a time so that no step closes two.
    // The host reads ahead of a frame's end before it tries the frame again, so when an item came is
    // told by the transfer that brought it, not by how far the host had read.
    let (mut h, ids) = host(&rec, &pace, all)?;
    let schemas: Vec<Schema> = ids
        .iter()
        .map(|&a| h.definition(a).schema.clone())
        .collect();
    h.run_until(|_| pace.given.load(Relaxed) >= from - 40_000)?;
    pace.one.store(true, Relaxed);
    let mut states: BTreeMap<String, Vec<serde_json::Value>> = BTreeMap::new();
    let mut closed = from;
    loop {
        let ends = (h.store(ids[0]).items().values().rev().take(40))
            .filter(|i| i.id.kind == swd::TRANSFER)
            .filter_map(|i| i.end)
            .filter(|&e| e > closed);
        let ends: Vec<Tick> = ends.collect();
        if ends.len() > 1 {
            return Err("two transfers closed in one step".into());
        }
        closed = ends.first().copied().unwrap_or(closed);
        for (a, &id) in ids.iter().enumerate() {
            for (i, item) in h.store(id).items() {
                if item.start < from || item.start >= to {
                    continue;
                }
                let mut now = state(&schemas[a], item);
                let was = states.entry(key(a, &schemas[a], i)).or_default();
                let same = was.last().is_some_and(|w| {
                    ["label", "start", "end", "ok", "unknown"]
                        .iter()
                        .all(|k| w[k] == now[k])
                });
                if !same {
                    now["at"] = json!(closed);
                    was.push(now);
                }
            }
        }
        if closed >= to || !h.step()? {
            break;
        }
    }
    pace.one.store(false, Relaxed);
    h.run_until(|_| false)?;
    let mut items = vec![];
    let mut elsewhere: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    for (a, &id) in ids.iter().enumerate() {
        for (i, item) in h.store(id).items() {
            let k = key(a, &schemas[a], i);
            let Some(states) = states.get(&k) else {
                continue;
            };
            let what = detail(a, &schemas, item);
            let parent = item.parent.map(|p| key(a, &schemas[a], &p));
            let kind = schemas[a].kind(i.kind).map(|k| k.name.to_string());
            items.push(json!({ "id": k, "a": a, "kind": kind, "parent": parent, "states": states, "what": what }));
            // What it links to outside the passage: long before it, as the write that set a register.
            for (_, to) in &item.links {
                let (b, to) = match to {
                    Ref::Own(t) => (a, t),
                    Ref::Upstream(t) => (a - 1, t),
                    _ => continue,
                };
                if let Some(t) = h.store(ids[b]).items().get(to) {
                    elsewhere.insert(key(b, &schemas[b], to), state(&schemas[b], t));
                }
            }
        }
    }
    elsewhere.retain(|k, _| !states.contains_key(k));
    let stack = json!({
        "from": from, "to": to, "clock": edges(&file, &ix, clock, from, to)?, "data": edges(&file, &ix, data, from, to)?,
        "items": items, "elsewhere": elsewhere,
    });
    let out = std::path::Path::new(out);
    std::fs::write(out.join("stack.json"), serde_json::to_vec(&stack)?)?;
    Ok(())
}
