//! Reads that wait for a line their decoder doesn't declare, which never changes.

mod common;

use common::*;
use escapement_tickwave_decode::{
    Bound, Breach, Cut, Definition, Edge, Factory, Host, KindDecl, Out, Refusal, Schema, Stop,
    Tick, Wire, WireDecoder, name,
};

const NEXT: u8 = 0;
const FALL: u8 = 1;
const TURN: u8 = 2;
const CHANGE: u8 = 3;
const CHANGE_FAR: u8 = 4;
/// Finds an edge of the line it has first.
const LATER: u8 = 5;
/// Goes on after a find that comes to the input's end.
const PAST_END: u8 = 6;
/// Reads a level first, before any edge.
const LEVEL: u8 = 7;
/// Looks ahead with a clone of the cursor.
const CLONE: u8 = 8;

/// Gives an item at each rise of its line, and after three waits as `WAITS` says for line `LINE`.
struct Waits<const WAITS: u8, const LINE: u8>;

impl<const WAITS: u8, const LINE: u8> WireDecoder for Waits<WAITS, LINE> {
    type State = u8;
    type Frame<'a> = Edge;

    fn definition() -> Definition {
        Definition::new("waits", 1, Schema::new(vec![KindDecl::new("item")])).with_ports(["line"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) -> u8 {
        0
    }

    fn read(&self, &n: &u8, wire: &mut Wire<'_>) -> Result<Edge, Stop> {
        if n < 3 {
            return wire.rise(0);
        }
        match WAITS {
            NEXT => wire.rise(LINE),
            FALL => wire.fall(LINE),
            TURN => wire.turn(LINE, true),
            CHANGE | CHANGE_FAR => {
                let e = wire.next()?;
                let far = if WAITS == CHANGE { 1 } else { 1_000 };
                wire.change_before(LINE, e.at + far)?;
                Ok(e)
            }
            LATER => {
                let e = wire.rise(0)?;
                wire.fall(LINE)?;
                Ok(e)
            }
            PAST_END => {
                let _ = wire.find(|_| false);
                wire.fall(LINE)
            }
            LEVEL => {
                wire.level_at(0, 53)?;
                wire.fall(LINE)
            }
            _ => wire.clone().fall(LINE),
        }
    }

    fn take(&self, n: &mut u8, e: Edge, out: &mut Out<'_>) {
        *n = (*n + 1).min(3);
        out.item(FRAME, e.at).close(e.at);
    }

    fn cut(&self, _: &mut u8, _: Cut, _: &mut Out<'_>) {}
}

/// Where and why it stopped, by how many ticks a read has.
fn stops(factory: impl Fn() -> Factory) -> Vec<Option<(Tick, String)>> {
    let of = |most| {
        let line = Line {
            initial: false,
            edges: vec![10, 20, 30, 40, 50, 60, 75, 80, 90, 110, 130],
            gaps: vec![],
            end: 5_000,
        };
        let mut h = Host::default();
        let on = on_wire(Few(line, most));
        let a = h.add(name("waits"), factory(), on, &[], all()).unwrap();
        h.run_until(|_| false).unwrap();
        assert!(h.over(a));
        h.stopped(a).map(|s| (s.at, s.why.to_string()))
    };
    [1, 2, 3, 100].map(of).to_vec()
}

#[test]
fn a_wait_for_a_line_not_declared_stops_the_decoder_at_the_frame_that_waits() {
    let says = Breach::Undeclared.to_string();
    let at = |at: Tick| vec![Some((at, says.clone())); 4];
    // The third rise is at 50.
    assert_eq!(stops(Factory::frames::<Waits<NEXT, 1>>), at(51));
    assert_eq!(stops(Factory::frames::<Waits<FALL, 63>>), at(51));
    assert_eq!(stops(Factory::frames::<Waits<TURN, 200>>), at(51));
    assert_eq!(stops(Factory::frames::<Waits<CHANGE, 1>>), at(60));
    assert_eq!(stops(Factory::frames::<Waits<CHANGE_FAR, 1>>), at(60));
    assert_eq!(stops(Factory::frames::<Waits<LATER, 1>>), at(75));
    assert_eq!(stops(Factory::frames::<Waits<PAST_END, 1>>), at(5_000));
    assert_eq!(stops(Factory::frames::<Waits<LEVEL, 1>>), at(51));
    assert_eq!(stops(Factory::frames::<Waits<CLONE, 1>>), at(51));
}

#[test]
fn a_wait_for_one_that_is_declared_stops_none() {
    let none = vec![None; 4];
    assert_eq!(stops(Factory::frames::<Waits<NEXT, 0>>), none);
    assert_eq!(stops(Factory::frames::<Waits<CHANGE_FAR, 0>>), none);
    assert_eq!(stops(Factory::frames::<Waits<LATER, 0>>), none);
}
