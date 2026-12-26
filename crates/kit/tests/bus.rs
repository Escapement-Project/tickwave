//! A bus of one data line or four, which the kit reads as many of as the recording has.

use escapement_tickwave_decode::{
    Value as Field,
    testing::{Checks, Line, Wires},
};
use escapement_tickwave_kit::*;

struct Bus(LineSet);

impl Protocol for Bus {
    type State = ();

    fn about() -> About {
        About::new("test/bus", 1)
            .port_run(LinesDecl::numbered("D", [1, 4]))
            .port("WR", "The strobe, whose rise takes a word.")
            .kind("word", [word("value", 4), word("lines", 3)], ["{value}"])
    }

    fn bind(settings: &Settings<'_>) -> Result<Self, Refusal> {
        assert!(settings.lines("E").is_err());
        Ok(Self(settings.lines("D")?))
    }

    fn frame(&self, _: &mut (), wire: &mut Reader<'_, '_>) -> Result<(), Stop> {
        let rise = wire.rise(4)?;
        let word = wire.item("word", rise.at);
        wire.set(word, "value", rise.all_before(self.0));
        wire.set(word, "lines", u64::from(self.0.count()));
        wire.close(word, rise.at);
        Ok(())
    }
}

/// A word every ten ticks, each line held from three ticks before the strobe.
fn wires(words: &[u8]) -> Wires {
    let at = |k: usize| 10 * k as Tick + 5;
    let data = |l: u8| {
        let mut edges = vec![];
        for (k, w) in words.iter().enumerate() {
            if (edges.len() % 2 == 1) != (w >> l & 1 == 1) {
                edges.push(at(k) - 3);
            }
        }
        edges
    };
    let strobe = (0..words.len()).flat_map(|k| [at(k), at(k) + 2]).collect();
    let line = |edges| Line {
        edges,
        ..Line::default()
    };
    Wires {
        lines: (0..4).map(data).chain([strobe]).map(line).collect(),
        end: at(words.len()),
        reversed: false,
    }
}

#[test]
fn a_run_of_ports_reads_as_many_lines_as_are_bound() {
    let sent = [0x3u8, 0xF, 0x0, 0xA, 0x5];
    let w = wires(&sent);
    for (count, left_out, mask) in [(4, vec![], 0xF), (1, vec![1, 2, 3], 0x1)] {
        let checks = Checks::new(factory::<Bus>(), &[]).without(left_out);
        checks.all(&w).unwrap();
        let items = checks.pass(&w).unwrap().remove(0);
        let words: Vec<_> = items.iter().map(|i| &i.fields).collect();
        assert_eq!(words.len(), sent.len());
        for (fields, sent) in words.iter().zip(sent) {
            assert_eq!(
                fields[0].value,
                Field::Word {
                    value: u64::from(sent & mask),
                    bits: 4
                }
            );
            assert_eq!(
                fields[1].value,
                Field::Word {
                    value: count,
                    bits: 3
                }
            );
        }
    }
    let two = Checks::new(factory::<Bus>(), &[]).without([2, 3]);
    let why = two.pass(&w).unwrap_err().to_string();
    assert!(why.contains("D takes 1 or 4 lines"), "{why}");
}
