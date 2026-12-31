//! Channels a conversion adds, worked out from the capture's.

use std::io::Cursor;
use std::sync::Arc;

use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::{Derived, Exact, Header, Scale, SourceFormat};
use escapement_tickwave_format::model::{
    Analog, Break, Channel, ChannelData, Digital, Ratio, Recording, Samples, Shaping, Source,
};
use escapement_tickwave_import::convert::{self, Pass, Progress, Settings, Step};
use escapement_tickwave_import::derive::{Derive, Rule, levels, resolve};

fn sensor(name: &str, from: &str, output: &str, reading: &str, zero: Option<&str>) -> Derive {
    Derive {
        name: name.into(),
        rule: Rule::Sensor {
            from: from.into(),
            output: output.into(),
            reading: reading.into(),
            zero: zero.map(Into::into),
        },
    }
}

fn power(name: &str, a: &str, b: &str) -> Derive {
    let from = [a.into(), b.into()];
    Derive {
        name: name.into(),
        rule: Rule::Power { from },
    }
}

fn difference(name: &str, a: &str, b: &str) -> Derive {
    let from = [a.into(), b.into()];
    Derive {
        name: name.into(),
        rule: Rule::Difference { from },
    }
}

fn between(name: &str, from: &str, low: &str, high: &str) -> Derive {
    Derive {
        name: name.into(),
        rule: Rule::Levels {
            from: from.into(),
            low: low.into(),
            high: high.into(),
        },
    }
}

fn by(factor: (i64, i64), zero: (i64, i64)) -> Scale {
    let of = |(n, d)| Exact::new(n, d).unwrap();
    Scale::new(of(factor), of(zero)).unwrap()
}

/// A bench supply's rail, a shunt amplifier's output, a pair in millivolts, a current probe in
/// milliamps, a channel that states no unit, and a digital one.
const OFFERED: [(&str, Option<&str>); 7] = [
    ("VDD", Some("V")),
    ("VSENSE", Some("V")),
    ("DP", Some("mV")),
    ("DN", Some("mV")),
    ("PROBE", Some("mA")),
    ("RAW", Some("")),
    ("CLK", None),
];

/// Each scale worked by hand: the reading over the output, both without their prefixes, the
/// output in the channel's own unit.
#[test]
fn a_sensors_figures_give_its_scale() {
    let one = |d: Derive| resolve(&OFFERED, &[], &[d]).unwrap().remove(0);
    // 1/1000 A over 100/1000 V, and 3/1000 V.
    for (output, reading, zero) in [
        ("100mV", "1mA", "3mV"),
        (" 0.1 V ", "1 mA", "+3 mV"),
        ("100 mV", "1000 uA", "0.003V"),
        ("-100mV", "−1mA", "3000µV"),
    ] {
        let got = one(sensor("I", "VSENSE", output, reading, Some(zero)));
        let want = Derived::scale("I", "A", "VSENSE", by((1, 100), (3, 1000)));
        assert_eq!(got, want, "{output} is {reading}, 0 at {zero}");
    }
    // A thermometer: 1 °C over 1/100 V.
    let got = one(sensor("T", "VDD", "10 mV", "1 °C", Some("500 mV")));
    assert_eq!(got, Derived::scale("T", "°C", "VDD", by((100, 1), (1, 2))));
    // Pressure falls as the output rises, and psi is no pico-anything.
    let got = one(sensor("H", "VDD", "20mV", "-1psi", None));
    assert_eq!(got, Derived::scale("H", "psi", "VDD", by((-50, 1), (0, 1))));
    // A channel in mV: 5/1000 A over 10 mV.
    let got = one(sensor("J", "DP", "0.01V", "5mA", Some("1 V")));
    assert_eq!(
        got,
        Derived::scale("J", "A", "DP", by((1, 2000), (1000, 1)))
    );
}

#[test]
fn a_power_takes_a_recorded_current_or_a_sensors() {
    let i = sensor("I", "VSENSE", "100mV", "1mA", None);
    let scale = by((1, 100), (0, 1));
    let got = resolve(
        &OFFERED,
        &[],
        &[
            power("P", "VDD", "I"),
            i,
            power("Q", "I", "VDD"),
            power("R", "PROBE", "VDD"),
            power("S", "DP", "PROBE"),
            difference("D", "DP", "DN"),
        ],
    );
    let want = vec![
        Derived::multiply_scaled("P", "W", "VDD", "VSENSE", scale),
        Derived::scale("I", "A", "VSENSE", scale),
        Derived::multiply_scaled("Q", "W", "VDD", "VSENSE", scale),
        // Milliamps by volts, and by millivolts.
        Derived::multiply("R", "mW", "PROBE", "VDD"),
        Derived::multiply("S", "µW", "DP", "PROBE"),
        Derived::subtract("D", "mV", "DP", "DN"),
    ];
    assert_eq!(got.unwrap(), want);
}

#[test]
fn what_cant_be_worked_out_is_refused_in_words() {
    let of = |output: &str, reading: &str| sensor("I", "VSENSE", output, reading, None);
    let i = || of("100mV", "1mA");
    let cases = [
        (
            vec![of("100", "1mA")],
            r#"I: "100" isn't a number with a unit, such as 100 mV"#,
        ),
        (
            vec![of("1e2mV", "1mA")],
            r#"I: "1e2mV" isn't a number with a unit, such as 100 mV"#,
        ),
        (
            vec![of("1.2.3V", "1mA")],
            r#"I: "1.2.3V" isn't a number with a unit, such as 100 mV"#,
        ),
        (
            vec![of("1 m V", "1mA")],
            r#"I: "1 m V" isn't a number with a unit, such as 100 mV"#,
        ),
        (
            vec![of("100mA", "1mA")],
            r#"I: "100mA" isn't in V, as VSENSE is"#,
        ),
        (
            vec![of("0mV", "1mA")],
            r#"I: "0mV" is 0, and a sensor's output and reading can't be"#,
        ),
        (
            vec![of("1V", "0A")],
            r#"I: "0A" is 0, and a sensor's output and reading can't be"#,
        ),
        (
            vec![of("0.1234567890123456789V", "1A")],
            "I: its figures come to a ratio with a term past 2^53",
        ),
        (
            vec![sensor("I", "RAW", "1V", "1A", None)],
            "I: RAW states no unit; give it one first",
        ),
        (
            vec![sensor("I", "CLK", "1V", "1A", None)],
            "I: CLK is digital",
        ),
        (
            vec![power("P", "VDD", "VSENSE")],
            r#"P: power is a voltage times a current, and VDD is in "V", VSENSE in "V""#,
        ),
        (
            vec![difference("D", "VDD", "DN")],
            r#"D: a difference is of two channels in one unit, and VDD is in "V", DN in "mV""#,
        ),
        (
            vec![i(), difference("D", "VDD", "I")],
            "D: I is worked out too, and only power takes such a channel, one that is a sensor's",
        ),
        (
            vec![i(), sensor("J", "I", "1mA", "1A", None)],
            "J: I is worked out too, and only power takes such a channel, one that is a sensor's",
        ),
        (
            vec![power("P", "VDD", "PROBE"), power("Q", "VDD", "P")],
            "Q: P is worked out too, and only power takes such a channel, one that is a sensor's",
        ),
        (
            vec![
                i(),
                sensor("U", "VDD", "1V", "2V", None),
                power("P", "U", "I"),
            ],
            "P: U and I are both worked out, and power takes one such channel",
        ),
        (
            vec![sensor("VDD", "VSENSE", "1V", "1A", None)],
            "VDD: there are two channels by this name",
        ),
        (vec![i(), i()], "I: there are two channels by this name"),
    ];
    for (asked, want) in cases {
        let got = resolve(&OFFERED, &[], &asked).unwrap_err().to_string();
        assert_eq!(got, want);
    }
    let got = resolve(&OFFERED[..2], &[], &[power("P", "VDD", "AMPS")]).unwrap_err();
    let want = r#"P: there's no channel "AMPS" to work it out from; there are ["VDD", "VSENSE"]"#;
    assert_eq!(got.to_string(), want);
}

/// The levels in the unit of the channel they are of, as decimals written out.
#[test]
fn levels_are_stated_in_their_channels_unit() {
    let i = Derived::scale("I", "A", "VSENSE", by((1, 100), (0, 1)));
    let one = |from: &str, low: &str, high: &str| {
        let asked = between("RX", from, low, high);
        let got = levels(&OFFERED, std::slice::from_ref(&i), &[asked]).unwrap();
        let [(name, levels)] = &got[..] else {
            panic!("{got:?}")
        };
        assert_eq!((&**name, &*levels.of), ("RX", from));
        (levels.low.clone(), levels.high.clone())
    };
    for (from, (low, high), want) in [
        ("VDD", ("0.8V", "2 V"), ("0.8", "2")),
        ("VDD", ("0.80", "800 mV"), ("0.8", "0.8")),
        ("VDD", ("-.5", "+1.250"), ("-0.5", "1.25")),
        ("VDD", ("−20mV", "-0.0"), ("-0.02", "0")),
        ("DP", ("0.8V", "1000.5"), ("800", "1000.5")),
        ("RAW", ("10", "100"), ("10", "100")),
        ("I", ("5 mA", "0.01"), ("0.005", "0.01")),
    ] {
        let got = one(from, low, high);
        assert_eq!((&*got.0, &*got.1), want, "{from}: {low}..{high}");
    }
}

#[test]
fn levels_that_cant_be_are_refused_in_words() {
    let rx = |from: &str, low: &str, high: &str| vec![between("RX", from, low, high)];
    let cases = [
        (
            rx("VDD", "1e0", "2"),
            r#"RX: "1e0" isn't a level, such as 0.8 V or 0.8"#,
        ),
        (
            rx("VDD", "0", ""),
            r#"RX: "" isn't a level, such as 0.8 V or 0.8"#,
        ),
        (rx("VDD", "0", "2A"), r#"RX: "2A" isn't in V, as VDD is"#),
        (
            rx("RAW", "0", "2V"),
            "RX: RAW states no unit; give it one first",
        ),
        (
            rx("VDD", "2 V", "1999mV"),
            "RX: its low level, 2 V, is over its high, 1999mV",
        ),
        (rx("CLK", "0", "1"), "RX: CLK is digital"),
        (
            vec![
                between("CK", "RX", "0", "1"),
                between("RX", "VDD", "0", "1"),
            ],
            "CK: RX is digital",
        ),
    ];
    for (asked, want) in cases {
        assert_eq!(resolve(&OFFERED, &[], &asked), Ok(vec![]));
        let got = levels(&OFFERED, &[], &asked).unwrap_err();
        assert_eq!((&*got.to_string(), got.no_channel), (want, false));
    }
    let got = levels(&OFFERED[..2], &[], &rx("SDA", "0", "1")).unwrap_err();
    let want = r#"RX: there's no channel "SDA" to work it out from; there are ["VDD", "VSENSE"]"#;
    assert_eq!((&*got.to_string(), got.no_channel), (want, true));
    let twice = [between("VDD", "VSENSE", "0", "1")];
    let got = resolve(&OFFERED, &[], &twice).unwrap_err().to_string();
    assert_eq!(got, "VDD: there are two channels by this name");
}

#[test]
fn levels_say_what_they_are_of() {
    let about = |low: &str, high: &str| between("RX", "V", low, high).about();
    assert_eq!(
        about("0.8V", "2 V"),
        "from V: high from 2 V, low from 0.8 V"
    );
    assert_eq!(about("1.5", " 1.5"), "from V: high from 1.5, low below it");
}

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

/// VDD and VSENSE on one grid, SLOW at half their rate, LATE stopping once where they don't, each
/// of f32s, and a clock.
fn capture() -> Recording {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let analog = |name: &str, period: u64, breaks: Vec<Break>| {
        let count = 1000 / period;
        let at = move |k: u64| (k % 7) as f32 / 1000.0;
        Channel {
            name: name.into(),
            source_name: name.to_lowercase(),
            source: 0,
            data: ChannelData::Analog(Analog {
                unit: "V".into(),
                first: 0,
                phase: None,
                period: Ratio::integer(period).unwrap(),
                count,
                breaks,
                lost_before: 0,
                lost_after: 0,
                significant: None,
                samples: Samples::F32(Box::new((0..count).map(at))),
            }),
            shaping: Shaping::default(),
        }
    };
    let clock = Digital {
        initial: false,
        end: 1000,
        count: 2,
        edges: Box::new([100, 200].into_iter()),
        gaps: Vec::new(),
    };
    Recording {
        timebase,
        length: 1000,
        channels: vec![
            analog("VDD", 10, Vec::new()),
            analog("VSENSE", 10, Vec::new()),
            analog("SLOW", 20, Vec::new()),
            analog("LATE", 10, vec![Break::new(99, 991, 0)]),
            Channel {
                name: "CLK".into(),
                source_name: "clk".into(),
                source: 0,
                data: ChannelData::Digital(clock),
                shaping: Shaping::default(),
            },
        ],
        derived: Vec::new(),
        sources: vec![Source::new(SourceFormat::Vcd, timebase)],
    }
}

fn converted(settings: &Settings) -> Result<(Header, Vec<u8>), convert::Error> {
    let mut out = Cursor::new(Vec::new());
    let made = convert::convert(&|| Ok(capture()), settings, &Quiet, &mut out)?;
    Ok((made.header, out.into_inner()))
}

#[test]
fn a_conversion_writes_the_channels_it_was_asked_to_add() {
    let i = || sensor("I", "VSENSE", "100mV", "1mA", Some("3mV"));
    let keep = |name: &str| {
        (
            name.to_owned(),
            Some("200".to_owned()),
            Some("800".to_owned()),
        )
    };
    let whole = Settings {
        derived: vec![i(), power("P", "VDD", "I")],
        ..Settings::default()
    };
    // Cut alike, the two still pair, whatever else is cut.
    let cut = Settings {
        keeps: vec![keep("VDD"), keep("VSENSE"), keep("CLK")],
        ..whole.clone()
    };
    for settings in [&whole, &cut] {
        let (header, file) = converted(settings).unwrap();
        let scale = by((1, 100), (3, 1000));
        let got: Vec<Derived> = header.derived.iter().map(|d| d.declared()).collect();
        let want = [
            Derived::scale("I", "A", "VSENSE", scale),
            Derived::multiply_scaled("P", "W", "VDD", "VSENSE", scale),
        ];
        assert_eq!(got, want);
        assert_eq!(Footer::parse_file(&file).unwrap().header, header);
    }
    // One operand of a product cut, moved, slower, or stopped where the other isn't.
    let apart = |settings: Settings, a: &str, b: &str| {
        let got = converted(&settings).unwrap_err().to_string();
        assert_eq!(
            got,
            format!("P: {a} and {b} weren't sampled at the same times")
        );
    };
    apart(
        Settings {
            keeps: vec![keep("VSENSE")],
            ..whole.clone()
        },
        "VDD",
        "VSENSE",
    );
    apart(
        Settings {
            offsets: vec![("VDD".into(), "5us".into())],
            ..whole.clone()
        },
        "VDD",
        "VSENSE",
    );
    for other in ["SLOW", "LATE"] {
        apart(
            Settings {
                derived: vec![difference("P", "VDD", other)],
                ..Settings::default()
            },
            "VDD",
            other,
        );
    }
}
