//! Where the decode record's pass takes a checkpoint, and what it leaves out (FORMAT.md, "Writing
//! the record"): none before the wire analysis has taken any input, however many operations its
//! chain admitted first, and one the record can't hold left out with the rest of the record kept.

#![cfg(feature = "record")]

use escapement_tickwave_decode::contract::{Cut, Out, Stop, Wire, WireDecoder, run};
use escapement_tickwave_decode::recipe::{Entry, Recipe, Registry};
use escapement_tickwave_decode::record::{self, Options, Written};
use escapement_tickwave_decode::{Bound, Definition, KindDecl, KindId, Schema, Tick};
use escapement_tickwave_view::format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{Cache, Recording};
use std::sync::Arc;

/// The recording's length: a millisecond at 1 GS/s.
const LENGTH: Tick = 1_000_000;

/// One digital channel, `line`, with an edge every 100 ns: some forty of the pass's reads.
fn recording() -> Arc<Recording> {
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let d = Declaration::new(
        timebase,
        vec![DeclaredChannel::new(
            "line".into(),
            DeclaredKind::digital(false),
        )],
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let mut bytes = w.take_output();
    for t in (100..LENGTH).step_by(100) {
        w.edge(0, t).unwrap();
    }
    bytes.extend(w.take_output());
    let finish = w.finish(LENGTH, &[LENGTH], Finish::default()).unwrap();
    bytes.extend(&finish.tail);
    Arc::new(Recording::open(Arc::new(bytes), Cache::new(1 << 20)).unwrap())
}

/// Reads three hundred edges a frame, more than the pass's first read gives it, and gives a `span`
/// over each. As its input begins, it gives a mark at tick 0: an item before it has taken any.
/// Where `FAR`, each span ends 2^62 ticks in, past the range a record holds.
struct Spans<const FAR: bool>;

const SPAN: KindId = KindId(0);
const MARK: KindId = KindId(1);

impl<const FAR: bool> WireDecoder for Spans<FAR> {
    type State = ();
    type Frame<'a> = (Tick, Tick);

    fn definition() -> Definition {
        let kinds = vec![KindDecl::new("span"), KindDecl::new("mark")];
        Definition::new("spans", 1, Schema::new(kinds))
            .with_versions(1, 1)
            .with_ports(["line"])
    }

    fn bind(_: &Bound) -> Self {
        Self
    }

    fn start(&self, _: Option<Tick>) {}

    fn begin(&self, (): &mut (), at: Tick, out: &mut Out<'_>) {
        out.item(MARK, at).close(at);
    }

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<(Tick, Tick), Stop> {
        let (first, mut last) = (wire.next()?.at, 0);
        for _ in 1..300 {
            last = wire.next()?.at;
        }
        Ok((first, last))
    }

    fn take(&self, (): &mut (), (first, last): (Tick, Tick), out: &mut Out<'_>) {
        let end = if FAR { 1 << 62 } else { last };
        out.item(SPAN, first).close(end);
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) {}
}

/// `Spans` as the only decoder.
fn registry<const FAR: bool>() -> Registry {
    let def = Arc::new(Spans::<FAR>::definition());
    let entry = Entry::new(def, "Spans", |_| run::frames::<Spans<FAR>>().factory)
        .with_restorer(|_| run::frames::<Spans<FAR>>().restorer);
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

/// With checkpoints a unit apart, one is due after the mark, before the first frame is whole, where
/// the wire analysis has taken no input: the pass waits for one where it has, and writes the record
/// with a checkpoint wherever a read made a frame whole.
#[test]
fn no_checkpoint_comes_before_the_wire_analysis_has_taken_input() {
    for spacing in [1, 2] {
        let w = written(&registry::<false>(), spacing)
            .unwrap_or_else(|e| panic!("spacing {spacing}: {e}"));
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

/// A chain holding items that end 2^62 ticks in: no checkpoint of it fits the record's range, so
/// each is left out, counted, and the record is written without them.
#[test]
fn a_checkpoint_the_record_cant_hold_is_left_out_and_the_record_kept() {
    let w = written(&registry::<true>(), 1 << 6).unwrap();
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
