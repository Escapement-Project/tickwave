//! What the worker answers where a decoder broke a rule.

use super::{BindWith, Session, Window};
use crate::bytes::{Fetch, Held};
use escapement_tickwave_decode::recipe::{Entry, Registry};
use escapement_tickwave_decode::{
    Bound, Cut, Definition, Factory, KindDecl, KindId, Out, Refusal, Schema, Stop, Tick, Wire,
    WireDecoder,
};
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_present::decoding::SpanFor;
use escapement_tickwave_view::format::annotations;
use serde_json::{Value, json};
use std::sync::Arc;

/// A beat 40 ticks long every 100, and at 60,000 one that ends before its start.
struct Beats;

impl WireDecoder for Beats {
    /// The next beat.
    type State = Tick;
    type Frame<'a> = Tick;

    fn definition() -> Definition {
        Definition::new("beats", 1, Schema::new(vec![KindDecl::new("beat")]))
            .with_versions(1, 1)
            .with_ports(["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, from: Option<Tick>) -> Tick {
        from.unwrap_or(0)
    }

    fn begin(&self, next: &mut Tick, at: Tick, _: &mut Out<'_>) {
        *next = (at.max(*next) as u64).next_multiple_of(100) as Tick;
    }

    fn read(&self, &next: &Tick, wire: &mut Wire<'_>) -> Result<Tick, Stop> {
        wire.level_at(0, next).map(|_| next)
    }

    fn take(&self, next: &mut Tick, t: Tick, out: &mut Out<'_>) {
        *next += 100;
        let end = if t == 60_000 { t - 1 } else { t + 40 };
        out.item(KindId(0), t).close(end);
    }

    fn cut(&self, _: &mut Tick, _: Cut, _: &mut Out<'_>) {}
}

/// A recording's bytes, all at hand.
struct Whole(Vec<u8>);

impl Fetch for Whole {
    fn fetch(&self, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
        Ok(self.0[offset as usize..][..len].to_vec())
    }
}

/// `Beats` over a line that changes every 10 ticks for 200,000, a tick a microsecond.
fn session() -> Session {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let line = DeclaredChannel::new("line".into(), DeclaredKind::digital(false));
    let source = SourceHeader::new(SourceFormat::Other("t".into()), timebase);
    let d = Declaration::new(timebase, vec![line], vec![source]).with_overview_shift(6);
    let mut w = Writer::new(d, WriteOptions::default()).unwrap();
    let mut bytes = w.take_output();
    for t in (1..200_000).step_by(10) {
        w.edge(0, t).unwrap();
    }
    bytes.extend(w.take_output());
    bytes.extend(
        &w.finish(200_000, &[200_000], Finish::default())
            .unwrap()
            .tail,
    );

    let registry = Registry {
        decoders: vec![Entry::new("Beats", Factory::frames::<Beats>())],
        presets: vec![],
    };
    let tables = annotations::recipe(
        "[[decode]]\nid = \"b\"\ndecoder = \"beats\"\nversion = 1\ninputs = { line = \"line\" }\n",
    );
    let held = Held::new(bytes.len() as u64, Box::new(Whole(bytes)), 64 << 20);
    let with = BindWith {
        registry,
        ..BindWith::default()
    };
    Session::bind_with(Arc::new(held), &tables.unwrap(), vec![], with).unwrap()
}

/// Steps `s` as the worker does, until nothing is left to do.
fn settle(s: &mut Session) {
    for _ in 0..100_000 {
        let stepped = s.step(&mut || true).unwrap();
        if stepped["ran"] == false && stepped["reading"] == false {
            return;
        }
    }
    panic!("it never settles");
}

/// The answer for `start..end`, once no chain derives it, as the worker waits for before it gives
/// one.
fn answered(s: &mut Session, start: i64, end: i64) -> Value {
    s.window(&Window {
        start,
        end,
        width: 1000.0,
        columns: None,
        bit: None,
        drawn: true,
        around: None,
    })
    .unwrap();
    settle(s);
    assert!(!s.deriving(), "{start}..{end}");
    s.answer()[0].clone()
}

#[test]
fn an_answer_says_where_its_decoder_stopped() {
    let mut s = session();
    settle(&mut s);
    let why = "an end before its start (b/beat/60000)";
    let stopped =
        json!({"at": 59_901.0, "said": format!("Beats stopped at 59.901\u{a0}ms\n{why}")});
    for (start, items) in [(20_000, 20), (59_000, 10), (100_000, 0)] {
        let lane = answered(&mut s, start, start + 2000);
        assert_eq!(lane["stopped"], stopped, "{start}");
        assert_eq!(lane["provisional"], false);
        let beats = lane["items"].as_array().unwrap();
        let there = beats
            .iter()
            .filter(|i| i["start"].as_f64() >= Some(start as f64));
        assert_eq!(there.count(), items, "{start}");
        // What the List and the Text say in place of rows.
        let says = json!(format!("Beats stopped at 59.901\u{a0}ms: {why}"));
        let list = s.list(0, &[], false, 0..10, None, false);
        match start {
            100_000 => assert_eq!((&list["says"], &list["total"]), (&says, &json!(0))),
            _ => assert_eq!(list["says"], Value::Null, "{start}"),
        }
        let nothing = json!("No text here.");
        let text = if start < 59_000 { &nothing } else { &says };
        assert_eq!(&s.text(0, 0, 0..10, 80)["says"], text, "{start}");
    }

    let p = &s.progress()[0];
    assert_eq!(
        (&p["over"], &p["finished"], &p["done"]),
        (&json!(true), &Value::Null, &Value::Null)
    );
    assert_eq!(
        p["pass"],
        format!("stopped at 59.901\u{a0}ms, 600 items: {why}")
    );
    let line = s.record_line_said();
    assert_eq!(line["said"], "Beats stopped at 59.901\u{a0}ms");
    assert_eq!(
        line["worker"],
        format!("Beats stopped at 59.901\u{a0}ms: {why}")
    );
}

/// A span the List decodes for itself past the stop comes to its end, and says why it's empty.
#[test]
fn a_listed_span_past_a_stop_says_so() {
    let mut s = session();
    settle(&mut s);
    // The window lies before the stop, and the span past it.
    answered(&mut s, 20_000, 22_000);
    s.list_span(SpanFor::List, 0, Some(100_000..110_000))
        .unwrap();
    settle(&mut s);
    assert_eq!(s.listing()["state"], "listed");
    let says = s.list(0, &[], false, 0..10, None, true)["says"].clone();
    assert!(
        says.as_str()
            .unwrap()
            .starts_with("Beats stopped at 59.901")
    );
}

/// Ahead of the pass, an answer is as it was: where its own decoder stops is no word on the pass.
#[test]
fn an_answer_ahead_of_the_pass_says_nothing_of_a_stop() {
    let mut s = session();
    s.window(&Window {
        start: 59_000,
        end: 61_000,
        width: 1000.0,
        columns: None,
        bit: None,
        drawn: true,
        around: None,
    })
    .unwrap();
    while s.deriving() {
        s.step(&mut || false).unwrap();
    }
    let lane = s.answer()[0].clone();
    assert_eq!(
        (&lane["provisional"], &lane["stopped"]),
        (&json!(true), &Value::Null)
    );
    let p = &s.progress()[0];
    assert_eq!((&p["over"], &p["finished"]), (&json!(false), &Value::Null));
}
