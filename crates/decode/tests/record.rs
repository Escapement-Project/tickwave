//! Where the decode record's pass takes a checkpoint, and what it leaves out (FORMAT.md, "Writing
//! the record"): none before the wire analysis has taken any input, however many operations its
//! chain admitted first, and one the record can't hold left out with the rest of the record kept.

#![cfg(feature = "record")]

use escapement_tickwave_decode::recipe::{Entry, Recipe, Registry};
use escapement_tickwave_decode::record::{self, Options, Written};
use escapement_tickwave_decode::{
    Decoder, Definition, Exchange, Id, KindDecl, KindId, Pause, Request, Schema, StateError,
    Status, Tick,
};
use escapement_tickwave_view::format::header::{
    Declaration, DeclaredChannel, DeclaredKind, Shaping, SourceFormat, SourceHeader,
};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{Cache, Recording};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The recording's length: a millisecond at 1 GS/s, several of the pass's 100 µs windows.
const LENGTH: Tick = 1_000_000;

/// One digital channel, `line`, with an edge every microsecond.
fn recording() -> Arc<Recording> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let d = Declaration {
        timebase,
        channels: vec![DeclaredChannel {
            name: "line".into(),
            source_name: "line".into(),
            source: 0,
            data: DeclaredKind::Digital { initial: false },
            shaping: Shaping::default(),
            overview_shift: None,
            codec: None,
            requires: Vec::new(),
        }],
        derived: vec![],
        sources: vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
        title: None,
        meta: BTreeMap::new(),
        overview_shift: 6,
        requires: Vec::new(),
    };
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let mut bytes = w.take_output();
    for t in (1_000..LENGTH).step_by(1_000) {
        w.edge(0, t).unwrap();
    }
    bytes.extend(w.take_output());
    let finish = w.finish(LENGTH, &[LENGTH], Finish::default()).unwrap();
    bytes.extend(&finish.tail);
    Arc::new(Recording::open(Arc::new(bytes), Cache::new(1 << 20)).unwrap())
}

/// Reads the line a window at a time, `span` an item over each. Before its first window, it
/// opens and closes a mark at tick 0, two operations before any input. Where `far`, it opens
/// one more item 2^62 ticks past its first window, past the range a record holds, and closes it
/// at its end.
struct Spans {
    at: Tick,
    window: Tick,
    started: bool,
    far: bool,
}

const SPAN: KindId = KindId(0);
const MARK: KindId = KindId(1);
const FAR: Tick = 1 << 62;

impl Decoder for Spans {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        if !self.started {
            self.started = true;
            ex.out.open(Id::new(MARK, 0), None, 0);
            ex.out.close(Id::new(MARK, 0), 0, Status::Complete);
            if self.far {
                ex.out.open(Id::new(SPAN, FAR), None, FAR);
            }
        }
        if let Some(w) = ex.reply() {
            let upto = w.end.map_or(w.upto, |e| e.min(w.upto));
            if w.from < upto {
                let id = Id::new(SPAN, w.from);
                ex.out.open(id, None, w.from);
                ex.out.close(id, upto, Status::Complete);
            }
            self.at = w.upto;
            ex.frontier(w.upto);
            if let Some(end) = w.end {
                if self.far {
                    ex.out.close(Id::new(SPAN, FAR), FAR + 1, Status::Complete);
                }
                ex.finish(end);
                return Pause::Finished;
            }
        }
        ex.request(Request::Window {
            from: self.at,
            upto: self.at + self.window,
        });
        Pause::Input
    }

    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(Spans { ..*self }))
    }

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        out.extend(self.at.to_le_bytes());
        out.push(u8::from(self.far));
        true
    }
}

/// `Spans` as the only decoder, opening its far item where `far`.
fn registry(far: bool) -> Registry {
    let schema =
        Schema::new(vec![KindDecl::new("span"), KindDecl::new("mark")]).with_open_at_most(2);
    let def = Definition::new("spans", 1, schema)
        .with_versions(1, 1)
        .with_ports(["line"]);
    let entry = Entry::new(Arc::new(def), "Spans", move |window| {
        Box::new(move |_, local| {
            Box::new(Spans {
                at: local.unwrap_or(0),
                window,
                started: false,
                far,
            })
        })
    })
    .with_restorer(|window| {
        Box::new(move |_, bytes: &[u8]| match bytes {
            [at @ .., far] if at.len() == 8 => Ok(Box::new(Spans {
                at: Tick::from_le_bytes(at.try_into().unwrap()),
                window,
                started: true,
                far: *far == 1,
            }) as Box<dyn Decoder>),
            _ => Err(StateError::new("not a spans state")),
        })
    });
    Registry {
        decoders: vec![entry],
        presets: vec![],
    }
}

const RECIPE: &str = r#"
[[decode]]
id = "spans"
decoder = "spans"
version = 1
inputs = { line = "line" }
"#;

fn written(registry: &Registry, spacing: u64) -> Result<Written, String> {
    let mut options = Options::default();
    options.spacing = spacing;
    let recipe = Recipe::parse(RECIPE).unwrap();
    record::write_with(&recording(), &recipe, registry, options).map_err(|e| e.to_string())
}

/// With checkpoints a unit apart, one is due after the two operations before the first window,
/// where the wire analysis has taken no input: the pass waits for one where it has, and writes
/// the record with a checkpoint after each window.
#[test]
fn no_checkpoint_comes_before_the_wire_analysis_has_taken_input() {
    for spacing in [1, 2] {
        let w =
            written(&registry(false), spacing).unwrap_or_else(|e| panic!("spacing {spacing}: {e}"));
        let consumed: Vec<Tick> = (w.chains[0].checkpoints.iter()).map(|c| c.0).collect();
        assert!(consumed.len() >= 5, "spacing {spacing}: {consumed:?}");
        assert!(
            consumed.iter().all(|&c| c > 0),
            "spacing {spacing}: {consumed:?}"
        );
        assert_eq!(
            w.stats.left_out, 0,
            "spacing {spacing}: one due before any input"
        );
    }
}

/// A chain holding an item 2^62 ticks past the input taken: no checkpoint of it fits the record's
/// range, so each is left out, counted, and the record is written without them.
#[test]
fn a_checkpoint_the_record_cant_hold_is_left_out_and_the_record_kept() {
    let w = written(&registry(true), 1 << 6).unwrap();
    assert!(w.stats.left_out > 0, "{:?}", w.stats);
    assert_eq!(w.chains[0].checkpoints.len(), 0, "{:?}", w.stats);
}

/// The writer's checkpoint spacing is the one FORMAT.md's "Writing the record" states.
#[test]
fn the_writers_spacing_is_the_one_format_md_states() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../FORMAT.md");
    let text = std::fs::read_to_string(path).unwrap();
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let said = "once the chain has done at least 2^";
    let at = flat.find(said).expect("FORMAT.md states the spacing") + said.len();
    let power: u32 = flat[at..].split(' ').next().unwrap().parse().unwrap();
    assert_eq!(record::SPACING, 1 << power, "FORMAT.md says 2^{power}");
    assert_eq!(Options::default().spacing, record::SPACING);
}
