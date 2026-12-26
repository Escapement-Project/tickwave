//! Decoders for the host's tests. `test/faulty` goes wrong: it takes a pulse at a time until the
//! 100th, where it does what its `fault` setting says, or refuses its input. `test/bus` reads a word
//! of one line or four at each strobe. `test/mistyped` sets a field that it doesn't declare.

use escapement_tickwave_decode::{
    Bound, Cut, Definition, Edge, EdgeDecoder, Element, ElementType, Factory, FieldId, FieldType,
    KindDecl, KindId, LineSet, LinesDecl, LinesId, Out, PortDecl, Refusal, Schema, SeqId,
    SettingDecl, SettingId, Span, Stop, Tick, Val, Wire, WireDecoder, export_decoders, field, seq,
};
use escapement_tickwave_kit::{About, Protocol, Reader, Settings, factory, word};

const PULSE: KindId = KindId(0);
const FAULTS: [&str; 8] = [
    "none", "panic", "loop", "recurse", "allocate", "late", "refuse", "misread",
];

struct Faulty(usize);

impl WireDecoder for Faulty {
    type State = u64;
    type Frame<'a> = (Tick, Tick);

    fn definition() -> Definition {
        let schema = Schema::new(vec![KindDecl::new("pulse")]);
        Definition::new("test/faulty", 1, schema)
            .with_versions(1, 1)
            .with_ports(["line"])
            .with_settings(vec![SettingDecl::choice("fault", FAULTS, 0)])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        let fault = b.choice(SettingId(0))?;
        match FAULTS[fault] {
            // The line's end and the escape are what a terminal would act on.
            "refuse" => Err(format!("fault {fault} can't be\n\x1b[31mread").into()),
            "misread" => b.flag(SettingId(0)).map(|_| Self(fault)),
            _ => Ok(Self(fault)),
        }
    }

    fn start(&self, _: Option<Tick>) -> u64 {
        0
    }

    fn read(&self, _: &u64, wire: &mut Wire<'_>) -> Result<(Tick, Tick), Stop> {
        Ok((wire.rise(0)?.at, wire.fall(0)?.at))
    }

    fn take(&self, n: &mut u64, (rise, fall): (Tick, Tick), out: &mut Out<'_>) {
        *n += 1;
        let mut from = rise;
        if *n == 100 {
            match FAULTS[self.0] {
                "panic" => panic!("the pulse at {rise} is one too many"),
                "loop" => while std::hint::black_box(true) {},
                "recurse" => assert!(deep(1) > 0),
                "allocate" => {
                    let mut all = vec![];
                    while std::hint::black_box(true) {
                        all.push(vec![1u8; 1 << 20]);
                    }
                }
                "late" => from = 0,
                _ => {}
            }
        }
        out.item(PULSE, from).close(fall);
    }

    fn cut(&self, _: &mut u64, _: Cut, _: &mut Out<'_>) {}
}

#[expect(unconditional_recursion, reason = "it runs out of stack")]
fn deep(n: u64) -> u64 {
    let here = std::hint::black_box([n; 64]);
    deep(n + 1) + here[7]
}

struct Bus(LineSet);

impl EdgeDecoder for Bus {
    type State = ();

    fn definition() -> Definition {
        let word = KindDecl::new("word")
            .with_fields(vec![field("value", FieldType::Word { bits: 4 })])
            .with_sequences(vec![seq("lines", ElementType::Lines(4))]);
        Definition::new("test/bus", 1, Schema::new(vec![word]))
            .with_versions(1, 1)
            .with_ports([PortDecl::new("WR").also("STROBE")])
            .with_lines(LinesDecl::numbered("D", [1, 4]))
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self(b.lines(LinesId(0))?))
    }

    fn start(&self, _: Option<Tick>) {}

    fn edge(&self, (): &mut (), e: &Edge, out: &mut Out<'_>) {
        if e.rose(0) {
            let (at, value) = (e.at, e.all_before(self.0));
            let mut word = out.item(KindId(0), at);
            word.set(FieldId(0), Val::Word(value));
            let cell = Span { start: at, end: at };
            let value = value as u8;
            word.elements(SeqId(0), [Element { at, cell, value }]);
            word.close(at);
        }
    }

    fn cut(&self, (): &mut (), _: Cut, _: &mut Out<'_>) -> Option<Tick> {
        None
    }

    fn holds(&self, (): &()) -> Option<Tick> {
        None
    }
}

struct Mistyped;

impl Protocol for Mistyped {
    type State = ();

    fn about() -> About {
        About::new("test/mistyped", 1)
            .port("line", "Any line.")
            .kind("reading", [word("address", 7)], ["{address}"])
    }

    fn bind(_: &Settings<'_>) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn frame(&self, (): &mut (), wire: &mut Reader<'_, '_>) -> Result<(), Stop> {
        let pulse = wire.high(0)?;
        let reading = wire.item("reading", pulse.start);
        wire.set(reading, "adress", 1);
        wire.close(reading, pulse.end);
        Ok(())
    }
}

export_decoders!(
    Factory::frames::<Faulty>(),
    Factory::edges::<Bus>(),
    factory::<Mistyped>()
);
