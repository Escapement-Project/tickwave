//! Where the decode record's pass takes a checkpoint, and what it leaves out
//! (DECODE-RECORD.md, "Writing the record"): none before the wire analysis has taken any input, however many operations its
//! chain admitted first, and one the record can't hold left out with the rest of the record kept.
//! And that the record is the same however its recording is cut into blocks, and a cut as too dense
//! reads back.

#![cfg(feature = "record")]

use escapement_tickwave_decode::recipe::{Entry, Recipe, Registry};
use escapement_tickwave_decode::record::{self, Options, Reading, Written};
use escapement_tickwave_decode::{
    Bound, Cause, Cut, CutBy, Definition, Factory, HostOptions, KindDecl, KindId, Out, Refusal,
    Schema, Status, Stop, Tick, Wire, WireDecoder,
};
use escapement_tickwave_view::format::decode_record;
use escapement_tickwave_view::format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{Cache, Recording};
use std::sync::Arc;

/// The recording's length: a millisecond at 1 GS/s.
const LENGTH: Tick = 1_000_000;

/// An edge every 100 ns: some forty of the pass's reads.
fn recording() -> Arc<Recording> {
    line((100..LENGTH).step_by(100))
}

/// One digital channel, `line`, with these edges.
fn line(edges: impl Iterator<Item = Tick>) -> Arc<Recording> {
    let (file, cache) = (file(edges, WriteOptions::default()), Cache::new(1 << 20));
    Arc::new(Recording::open(Arc::new(file), cache).unwrap())
}

fn file(edges: impl Iterator<Item = Tick>, options: WriteOptions) -> Vec<u8> {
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
    let mut w = Writer::new(d, options).unwrap();
    let mut bytes = w.take_output();
    for t in edges {
        w.edge(0, t).unwrap();
    }
    bytes.extend(w.take_output());
    let finish = w.finish(LENGTH, &[LENGTH], Finish::default()).unwrap();
    bytes.extend(&finish.tail);
    bytes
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

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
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
    only(Factory::frames::<Spans<FAR>>())
}

fn only(factory: Factory) -> Registry {
    Registry {
        decoders: vec![Entry::new("Spans", factory)],
        presets: vec![],
    }
}

/// Reads until its line rests for 100 ns, and gives two items at each cut: one complete, and one
/// incomplete for its cause.
struct Rests;

impl WireDecoder for Rests {
    type State = ();
    type Frame<'a> = ();

    fn definition() -> Definition {
        let kinds = vec![KindDecl::new("cut").as_summary()];
        let schema = Schema::new(kinds).with_causes(["too many edges"]);
        Definition::new("spans", 1, schema)
            .with_versions(1, 1)
            .with_ports(["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn read(&self, (): &(), wire: &mut Wire<'_>) -> Result<(), Stop> {
        let mut last = wire.next()?.at;
        while let Some(edge) = wire.change_before(0, last + 100)? {
            last = edge.at;
            wire.next()?;
        }
        Ok(())
    }

    fn take(&self, (): &mut (), (): (), _: &mut Out<'_>) {}

    fn cut(&self, (): &mut (), cut: Cut, out: &mut Out<'_>) {
        for status in [Status::Complete, Status::Incomplete(Cause(0))] {
            out.item(KindId(0), cut.at).cut(cut.at, status, cut.by);
        }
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

/// The writer's checkpoint spacing is the one DECODE-RECORD.md's "Writing the record" states.
#[test]
fn the_writers_spacing_is_the_one_its_document_states() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../DECODE-RECORD.md");
    let text = std::fs::read_to_string(path).unwrap();
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let said = "once the chain has done at least 2^";
    let at = flat
        .find(said)
        .expect("DECODE-RECORD.md states the spacing")
        + said.len();
    let power: u32 = flat[at..].split(' ').next().unwrap().parse().unwrap();
    assert_eq!(
        record::SPACING,
        1 << power,
        "DECODE-RECORD.md says 2^{power}"
    );
    assert_eq!(Options::default().spacing, record::SPACING);
}

/// The steps, the units and the checkpoints between them as DECODE-RECORD.md's "Writing the record" says,
/// worked out here from the edges alone, for `Spans` on `recording`.
#[test]
fn checkpoints_come_where_the_document_says() {
    let edges: Vec<Tick> = (100..LENGTH).step_by(100).collect();
    // The second is what the mark and two frames come to, in edges and operations.
    for spacing in [1, 2 + 2 * (300 + 2), 2_000] {
        let written = written(&registry::<false>(), spacing).unwrap();
        // `begin` gives a mark: an item opened and closed.
        let (mut read, mut taken, mut units, mut due) = (0, 0, 2, spacing);
        let (mut want, mut last) = (vec![], 0);
        // The first tick a step reads is 0, where the line is first known.
        let mut step = 255;
        while read + step < edges.len() {
            read += step;
            // A span is one more item, and each frame takes three hundred edges.
            while read - taken >= 300 {
                (taken, units) = (taken + 300, units + 300 + 2);
            }
            if units >= due && taken > last {
                want.push((edges[taken - 1] + 1, taken as u64));
                (due, last) = (units + spacing, taken);
            }
            step = 256.max(2 * (read - taken));
        }
        let checkpoints = &written.chains[0].checkpoints;
        let got: Vec<_> = checkpoints.iter().map(|c| (c.0, c.1)).collect();
        assert!(got.len() > 3, "spacing {spacing}: {got:?}");
        assert_eq!(got, want, "spacing {spacing}");
    }
}

/// The record says nothing of how the recording's blocks are cut, or of how many are held at once.
#[test]
fn a_record_is_the_same_whatever_blocks_its_recording_is_cut_into() {
    let edges = || (100..LENGTH).step_by(100);
    let cut = |block_bytes, cache| {
        let options = WriteOptions::default()
            .with_block_bytes(block_bytes)
            .with_promise_with_items(true);
        let file = file(edges(), options);
        let rec = Recording::open(Arc::new(file.clone()), Cache::new(cache)).unwrap();
        let mut options = Options::default();
        options.spacing = 1_000;
        let recipe = Recipe::parse(RECIPE).unwrap();
        let written =
            record::write_with(&Arc::new(rec), &recipe, &registry::<false>(), options).unwrap();
        assert!(written.stats.checkpoints > 3, "{:?}", written.stats);
        (file, written.record)
    };
    let (whole, record) = cut(1 << 20, 1 << 20);
    let (small, same) = cut(64, 1);
    assert!(small.len() > whole.len() + 1_000, "many blocks for one");
    assert!(record == same);
}

/// A cut as too dense goes into a record and comes back as it was.
#[test]
fn an_item_cut_as_too_dense_reads_back_from_a_record() {
    // One more than a frame holds, 10 ns apart; the line rests, and then changes once more.
    let rec = line((0..=65_536).map(|k| 10 + 10 * k).chain([900_000]));
    let (registry, recipe) = (
        only(Factory::frames::<Rests>()),
        Recipe::parse(RECIPE).unwrap(),
    );
    let written = record::write_with(&rec, &recipe, &registry, Options::default()).unwrap();
    let content = *rec.content_id().unwrap().as_bytes();
    let expect = decode_record::Expect::new(content, rec.length());
    let opened = decode_record::Opened::open_whole(&written.record, &expect).unwrap();
    let bound = recipe.bind(&registry, &rec, &[], HostOptions::default());
    let host = bound.unwrap().host;
    let a = host.index("spans").unwrap();
    let reading = Reading::new(opened, &host, &recipe);
    let items = reading.summaries(a).unwrap().iter();
    let ends: Vec<_> = items.map(|i| (i.start, i.end, i.status, i.cut)).collect();
    let at = |at, by| {
        let status = [Status::Complete, Status::Incomplete(Cause(0))];
        status.map(|status| (at, Some(at), Some(status), Some(by)))
    };
    let (dense, ended) = (10 + 10 * 65_536, LENGTH);
    let want = [at(dense, CutBy::TooDense), at(ended, CutBy::RecordingEnd)];
    assert_eq!(ends, want.concat());
}
