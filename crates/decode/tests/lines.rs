//! Runs of numbered lines, of which a binding gives one of several counts: what's refused, and what
//! a decoder reads of them.

mod common;

use common::*;
use escapement_tickwave_decode::{
    BindError, Bound, Cut, Definition, Edge, EdgeDecoder, Element, ElementType, Factory, FieldType,
    Host, InputDecl, InputSpec, KindDecl, KindId, LineSet, LinesDecl, LinesId, Mode, Out, PortDecl,
    Refusal, Schema, SchemaError, SeqId, Source, SourceError, Span, Tick, UpstreamDecl, Val, Value,
    Window, field, name, seq,
};

const STROBE: u8 = 0;
const DATA: LinesId = LinesId(0);

/// A bus read at each rise of its strobe, its lines there an element of `ROW` lines. It asks for run
/// `RUN`, and declares run 0.
struct Strobed<const ROW: u8, const RUN: u16 = 0>(LineSet);

impl<const ROW: u8, const RUN: u16> EdgeDecoder for Strobed<ROW, RUN> {
    type State = ();

    fn definition() -> Definition {
        let word = KindDecl::new("word").with_fields(vec![
            field("value", FieldType::Word { bits: 16 }),
            field("lines", FieldType::Word { bits: 8 }),
        ]);
        let word = word.with_sequences(vec![seq("value", ElementType::Lines(ROW))]);
        Definition::new("strobed", 1, Schema::new(vec![word]))
            .with_ports([PortDecl::new("WR")])
            .with_optional_ports([PortDecl::new("CS")])
            .with_lines(LinesDecl::numbered("D", [1, 2, 4, 8]))
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self(b.lines(LinesId(RUN))?))
    }

    fn start(&self, _: Option<Tick>) {}

    fn edge(&self, (): &mut (), e: &Edge, out: &mut Out<'_>) {
        if e.rose(STROBE) {
            let mut word = out.item(KindId(0), e.at);
            word.set(V, Val::Word(e.all_before(self.0)));
            word.set(N, Val::Word(self.0.count().into()));
            let cell = Span {
                start: e.at,
                end: e.at,
            };
            let value = e.all_before(self.0) as u8;
            word.elements(
                SeqId(0),
                [Element {
                    at: e.at,
                    cell,
                    value,
                }],
            );
            word.close(e.at);
        }
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, (): &()) -> Option<Tick> {
        None
    }
}

/// The strobe on port 0 and each of `words` on the data lines before its rise, at tens of ticks.
/// Every data line turns over at the rise itself, which the rise doesn't sample.
struct Words {
    ports: Vec<bool>,
    words: Vec<u8>,
}

impl Source for Words {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        _: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let end = 10 * self.words.len() as Tick + 10;
        w.begin(upto, self.ports.iter().map(|_| (from > 0).then_some(false)));
        let ports: Vec<u8> = (0..)
            .zip(&self.ports)
            .filter_map(|(p, &b)| b.then_some(p))
            .collect();
        let mut points = vec![];
        for &p in &ports {
            points.push((0, p, false));
        }
        for (k, &word) in self.words.iter().enumerate() {
            let at = 10 * k as Tick + 5;
            for &p in ports.iter().filter(|&&p| p >= 2) {
                let high = word >> (p - 2) & 1 == 1;
                if high {
                    points.push((at, p, true));
                    points.push((at + 3, p, false));
                }
            }
            points.push((at + 3, STROBE, true));
            points.push((at + 4, STROBE, false));
        }
        points.sort_by_key(|p| p.0);
        for (at, p, level) in points {
            if from <= at && at < upto {
                match at {
                    0 => w.found(at, p, level),
                    _ => w.change(at, p, level),
                }
            }
        }
        w.end = (end < upto).then_some(end);
        Ok(())
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        escapement_tickwave_decode::Binding::new([])
    }

    fn ports(&self) -> Vec<bool> {
        self.ports.clone()
    }
}

/// SPI's ports: a controller's line or a device's may be left out, but not where more are given.
fn spi(data: &[usize]) -> Result<Bound, String> {
    let named = ["IO2", "IO3", "IO4", "IO5", "IO6", "IO7"].map(PortDecl::new);
    let either = ["MOSI", "MISO"].map(|n| PortDecl::new(n).optional());
    let run = LinesDecl::new("data", [2, 4, 8], either.into_iter().chain(named));
    let def = Definition::new("spi", 1, Schema::new(vec![KindDecl::new("k")]))
        .with_ports(["SCK"])
        .with_lines(run);
    let given = (0..8).map(|k| data.contains(&k));
    let source = Nothing([true].into_iter().chain(given).collect(), None);
    let mut h = Host::default();
    let a = swallow(&mut h, "spi", def.into(), on_wire(source), &[]);
    a.map(|a| h.settings(a).clone()).map_err(|e| e.to_string())
}

#[test]
fn a_run_with_optional_ports_may_leave_them_out_at_its_least_count() {
    let miso = spi(&[1]).unwrap().lines(DATA).unwrap();
    assert_eq!(miso.count(), 2);
    assert_eq!(
        (miso.line(0), miso.line(1), miso.line(2)),
        (None, Some(2), None)
    );
    let four = spi(&[0, 1, 2, 3]).unwrap().lines(DATA).unwrap();
    assert_eq!(
        (four.count(), four.first(1).count(), four.first(9).count()),
        (4, 1, 4)
    );
    assert_eq!(four.past(2).line(0), Some(3), "IO2");
    assert_eq!((four.past(2).line(2), four.past(9).count()), (None, 0));
    let says = |data: &[usize]| spi(data).unwrap_err();
    assert_eq!(says(&[]), "data needs a channel for MOSI or MISO");
    assert_eq!(
        says(&[1, 2, 3]),
        "data takes 2, 4 or 8 lines: for 4, MOSI needs a channel"
    );
    assert_eq!(
        says(&[0, 1, 3]),
        "data takes 2, 4 or 8 lines: for 4, IO2 needs a channel"
    );
}

/// Ports WR and CS, then the data lines `data` gives.
fn ports(data: &[u8]) -> Vec<bool> {
    let given = (0..8).map(|k| data.contains(&k));
    [true, false].into_iter().chain(given).collect()
}

fn refused(data: &[u8]) -> Option<String> {
    let mut h = Host::default();
    let input = on_wire(Nothing(ports(data), None));
    match h.add(
        name("bus"),
        Factory::edges::<Strobed<8>>(),
        input,
        &[],
        all(),
    ) {
        Ok(_) => None,
        Err(e @ (BindError::Lines(_) | BindError::Unbound(_))) => Some(e.to_string()),
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn a_run_takes_its_counts_and_no_other() {
    let first = |n: u8| (0..n).collect::<Vec<_>>();
    for n in [1, 2, 4, 8] {
        assert_eq!(refused(&first(n)), None, "{n}");
    }
    let says = |s: &str| Some(s.to_owned());
    let four = |s: &str| says(&format!("D takes 1, 2, 4 or 8 lines: for 4, {s}"));
    assert_eq!(refused(&[0, 1, 2]), four("D3 needs a channel"));
    assert_eq!(refused(&[0, 1, 3]), four("D2 needs a channel"));
    assert_eq!(refused(&[0, 3]), four("D1 and D2 need a channel each"));
    assert_eq!(
        refused(&[0, 1, 2, 3, 4]),
        says("D takes 1, 2, 4 or 8 lines: for 8, D5, D6 and D7 need a channel each")
    );
    assert_eq!(
        refused(&[]),
        says("port D0 needs a channel"),
        "every count takes it in"
    );
}

#[test]
fn a_decoder_reads_its_lines_as_a_number() {
    for count in [1_u8, 2, 4, 8] {
        let words = [0xA5, 0x00, 0xFF, 0x3C, 0x81];
        let source = Words {
            ports: ports(&(0..count).collect::<Vec<_>>()),
            words: words.to_vec(),
        };
        let mut h = Host::default();
        let input = InputSpec::Wire {
            source: Box::new(source),
            local: None,
        };
        let a = h.add(
            name("bus"),
            Factory::edges::<Strobed<8>>(),
            input,
            &[],
            all(),
        );
        let a = a.unwrap();
        h.run_until(|_| false).unwrap();
        let mask = (1_u64 << count) - 1;
        let got: Vec<Value> = (h.store(a).items().values())
            .map(|i| i.field(V).unwrap().value.clone())
            .collect();
        let want: Vec<Value> = (words.iter())
            .map(|&w| Value::Word {
                value: u64::from(w) & mask,
                bits: 16,
            })
            .collect();
        assert_eq!(got, want, "{count} lines");
        let rows = (h.store(a).items().values()).map(|i| i.seq(SeqId(0))[0].value);
        assert_eq!(rows.collect::<Vec<_>>(), words.map(|w| w & mask as u8));
    }
}

/// An element holds no more than its lines do: `0x81` is refused of four, and `0xC` isn't.
#[test]
fn an_element_of_several_lines_holds_what_they_do() {
    let mut h = Host::default();
    let input = InputSpec::Wire {
        source: Box::new(Words {
            ports: ports(&[0, 1, 2, 3, 4, 5, 6, 7]),
            words: vec![0xC, 0xF, 0x81, 0x1],
        }),
        local: None,
    };
    let a = h.add(
        name("bus"),
        Factory::edges::<Strobed<4>>(),
        input,
        &[],
        all(),
    );
    let a = a.unwrap();
    h.run_until(|_| false).unwrap();
    assert_eq!(h.store(a).items().len(), 2);
    let stopped = h.stopped(a).unwrap();
    assert_eq!(
        (stopped.at, stopped.why.to_string().as_str()),
        (28, "item 0:28: KindId(0)'s sequence 0 has no element 129")
    );
    let four = ElementType::Lines(4);
    assert_eq!(
        (four.figure(0xC), ElementType::Bit.figure(1)),
        ("C".to_owned(), "1".to_owned())
    );
    let said = Definition::new(
        "wide",
        1,
        Schema::new(vec![
            KindDecl::new("word").with_sequences(vec![seq("data", ElementType::Lines(16))]),
        ]),
    );
    let input = on_wire(Nothing(vec![], None));
    let e = swallow(&mut h, "wide", said.into(), input, &[]).unwrap_err();
    assert_eq!(
        e.to_string(),
        "kind word's sequence data has 16 lines an element, and an element holds 1 to 8: on a \
         wider bus, give each clock's word an item of its own"
    );
}

#[test]
fn a_run_may_be_left_out_where_it_counts_none() {
    let sd = LinesDecl::numbered("DAT", [0, 1, 4]);
    let has = |given: &'static [usize]| move |k: usize| given.contains(&k);
    assert_eq!(sd.count(has(&[])), Ok(0));
    assert_eq!(sd.count(has(&[0])), Ok(1));
    assert_eq!(sd.count(has(&[0, 1, 2, 3])), Ok(4));
    assert_eq!(sd.count(has(&[1])).unwrap_err().wants, 4);
    assert_eq!((sd.filled(has(&[])), sd.filled(has(&[0, 1]))), (0, 1));
    let i2s = LinesDecl::numbered("SD", 1..=8);
    assert_eq!(i2s.count(has(&[0, 1, 2])), Ok(3));
    assert_eq!(i2s.count(has(&[0, 2])).unwrap_err().missing, [name("SD1")]);
    assert_eq!(i2s.filled(has(&[0, 1, 3])), 2);
}

#[test]
fn a_form_calls_a_port_by_both_its_names() {
    let mosi = PortDecl::new("MOSI").also("IO0");
    assert_eq!(mosi.called(), "MOSI, IO0");
    assert_eq!(PortDecl::new("IO2").called(), "IO2");
}

#[test]
fn a_run_is_checked_when_its_decoder_is_added() {
    let kinds = || Schema::new(vec![KindDecl::new("k")]);
    let add = |def: Definition| {
        let n = def.ports.len();
        let input = on_wire(Nothing(vec![true; n], None));
        swallow(&mut Host::default(), "a", def.into(), input, &[]).err()
    };
    let bad = |of: &'static str| Some(BindError::Schema(SchemaError::Lines(name(of))));
    let with = |counts: &[u8]| {
        let lines = LinesDecl::numbered("D", counts.iter().copied());
        Definition::new("d", 1, kinds()).with_lines(lines)
    };
    assert_eq!(add(with(&[1, 4])), None);
    for wrong in [&[][..], &[0], &[4, 1], &[2, 2], &[4, 8, 6]] {
        assert_eq!(add(with(wrong)), bad("D"), "{wrong:?}");
    }
    assert_eq!(
        add(with(&[4]).with_ports(["D0", "CLK"])),
        bad("D"),
        "its ports replaced"
    );
    let twice = with(&[2])
        .with_ports(["D1"])
        .with_lines(LinesDecl::numbered("D", [2]));
    assert!(add(twice).is_some());
    let also = |n: &'static str| {
        let ports = [
            PortDecl::new("MOSI").also(n),
            PortDecl::new("MISO").also("IO1"),
        ];
        Definition::new("d", 1, kinds()).with_ports(ports)
    };
    assert_eq!(add(also("IO0")), None);
    for taken in ["IO1", "MISO", "MOSI"] {
        let twice = SchemaError::DuplicatePort(name(taken));
        assert_eq!(add(also(taken)), Some(BindError::Schema(twice)), "{taken}");
    }
    assert_eq!(add(with(&[65])), Some(BindError::TooManyLines(65)));
}

/// A run its decoder doesn't declare has no lines to read, and reading none would give a word of
/// zeros at each clock. So it stops where its input begins, and no other decoder with it. One that
/// it declares, on a bus stacked on, has none and is no mistake.
#[test]
fn a_decoder_that_asks_for_a_run_it_doesnt_declare_stops() {
    let mut h = Host::default();
    let mut add = |n: &'static str, factory| {
        let source = Words {
            ports: ports(&[0, 1]),
            words: vec![1, 2, 3],
        };
        h.add(name(n), factory, on_wire(source), &[], all())
            .unwrap()
    };
    let sound = add("sound", Factory::edges::<Strobed<8>>());
    let astray = add("astray", Factory::edges::<Strobed<8, 1>>());
    h.run_until(|_| false).unwrap();
    assert_eq!(h.stopped(sound), None);
    assert_eq!(h.store(sound).items().len(), 3);
    let stopped = h.stopped(astray).unwrap();
    assert_eq!(
        (stopped.at, stopped.why.to_string().as_str()),
        (0, "it asks for run of lines 1, which it doesn't declare")
    );
    assert_eq!(h.store(astray).items().len(), 0);

    let kinds = Schema::new(vec![KindDecl::new("k")]);
    let either = Definition::new("either", 1, kinds)
        .with_lines(LinesDecl::numbered("D", [1, 2]))
        .with_inputs([
            InputDecl::Wire,
            UpstreamDecl::new("bus", Mode::Whole).into(),
        ]);
    let on = InputSpec::Upstream(sound);
    let either = swallow(&mut h, "either", either.into(), on, &[]).unwrap();
    let bound = h.settings(either);
    assert_eq!(bound.lines(DATA).map(LineSet::count), Ok(0));
    assert!(bound.lines(LinesId(1)).is_err());
}
