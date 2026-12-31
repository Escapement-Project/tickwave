//! The published checks (`escapement_tickwave_decode::testing`) on each reference decoder of the wire,
//! over wires as they're sent. Those that don't hold to one by design, or don't yet, are named there.

mod common;
#[path = "contract/sent.rs"]
mod sent;

use common::can_wire;
use common::i2c_wire::Bus;
use common::spi_wire;
use common::uart_wire::{N81, Sender};
use common::*;
use escapement_tickwave_decode::testing::{Checks, Failed, Layer};
use escapement_tickwave_decode::{Factory, Setting, Span, Tick};
use escapement_tickwave_decoders::{can, cjtag, clock, flash, i2c, jtag, smbus, spi, swd, uart};

/// Runs `check` on twelve sound wires of `wire`, given up to 24 ticks at which one of its lines
/// changes, or the tick after.
fn each_at(wire: Sent, check: impl Fn(&Wires, &[Tick]) -> Result<(), Failed>) {
    for seed in 0..12 {
        let mut r = fastrand::Rng::with_seed(seed);
        let w = wire(&mut r);
        let edges: Vec<Tick> = w.lines.iter().flat_map(|l| l.edges.clone()).collect();
        let at: Vec<Tick> = (0..24)
            .map(|_| edges[r.usize(..edges.len())] + r.i64(0..2))
            .collect();
        check(&w, &at).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}

fn sound_uart(r: &mut fastrand::Rng) -> Wires {
    let mut s = Sender::new(N81, 8.68, 4.0);
    for _ in 0..r.usize(5..40) {
        s.byte(r.u16(..256));
        s.idle(r.f64() * 15.0);
    }
    s.wires(2.0)
}

fn transfers(r: &mut fastrand::Rng) -> Vec<T> {
    let of = [dp_write, dp_read, ap_write, ap_read];
    let one = |r: &mut fastrand::Rng| of[r.usize(..4)](r.u8(0..4) * 4, r.u32(..));
    (0..r.usize(4..20)).map(|_| one(r)).collect()
}

/// Transfers whose bytes are acknowledged but for a few, most of them ended by a STOP.
fn sound_i2c(r: &mut fastrand::Rng) -> Wires {
    let mut b = Bus::new(100, r.i64(50..200));
    for _ in 0..r.usize(3..10) {
        b.start();
        b.address(r.u8(8..0x78), r.bool());
        (0..r.usize(1..6)).for_each(|_| b.byte(r.u8(..), r.u8(..) > 40));
        if r.u8(..) > 60 {
            b.stop();
        }
    }
    b.wires(1_000)
}

/// Frames of both formats, some with no pause between them.
fn sound_can(r: &mut fastrand::Rng) -> Wires {
    let mut bus = can_wire::Bus::new(CAN_BITS, 12.0);
    for _ in 0..r.usize(2..8) {
        bus.send(&can_wire::random(r, true));
        bus.idle([0.0, 20.0 * r.f64()][r.usize(..2)]);
    }
    bus.wires(12.0)
}

/// Its bits' lengths in ticks, at either rate.
const CAN_BITS: [f64; 2] = [400.0, 57.0];

/// A random wire.
type Sent = fn(&mut fastrand::Rng) -> Wires;

/// Each decoder with a wire of its own.
fn each() -> [(Checks, Sent); 8] {
    let of =
        |factory: Factory, settings: &[(&'static str, Setting)]| Checks::new(factory, settings);
    let baud = ("baud", Setting::Int(115_207_373));
    [
        (of(uart::factory(), &[baud]), sound_uart),
        (of(swd::factory(), &[]), |r| {
            wires(&bits(&transfers(r)).0, 20)
        }),
        (of(jtag::factory(), &[jtag::chain(&[4, 6])]), sent::jtag),
        (of(cjtag::factory(), &[]), sent::cjtag),
        (of(clock::factory(), &[]), sent::clock),
        (of(i2c::factory(), &[]), sound_i2c),
        (of(can::factory(), &can_wire::rates(CAN_BITS)), sound_can),
        (of(spi::factory(), &[]), spi_wire::mixed),
    ]
}

#[test]
fn decoders_give_the_same_restored_in_windows_and_beside_other_lines() {
    for (checks, wire) in each() {
        each_at(wire, |w, at| {
            checks.restored(w, 7)?;
            checks.undeclared(w)?;
            let quarter = |&start: &Tick| Span {
                start,
                end: start + w.end / 4,
            };
            checks.windows(w, &at.iter().take(4).map(quarter).collect::<Vec<Span>>())
        });
    }
}

/// TDO is the one port that a binding may leave out.
#[test]
fn jtag_holds_to_the_same_without_tdo() {
    let [_, _, (jtag, wire), ..] = each();
    let checks = jtag.without([jtag::TDO]);
    each_at(wire, |w, at| {
        checks.restored(w, 7)?;
        checks.undeclared(w)?;
        let gap = |&start: &Tick| Span {
            start,
            end: start + 100,
        };
        checks.after_a_gap(w, &at.iter().map(gap).collect::<Vec<Span>>())
    });
}

/// JTAG isn't among them, as it gives a scan as whole as far as the input went. Nor is SPI, whose mode
/// is measured from what the input holds; with one given, its own tests hold it to this.
#[test]
fn decoders_claim_nothing_whole_that_an_early_end_hides() {
    let [uart, swd, _, cjtag, clock, i2c, can, _] = each();
    for (checks, wire) in [uart, swd, cjtag, clock, i2c, can] {
        each_at(wire, |w, at| checks.ended_early(w, at));
    }
}

/// cJTAG isn't among them: it keeps what CNFG0 said of its controller.
#[test]
fn decoders_give_after_a_gap_what_they_would_beginning_there() {
    let [uart, swd, jtag, _, clock, i2c, can, spi] = each();
    for (checks, wire) in [uart, swd, jtag, clock, i2c, can, spi] {
        each_at(wire, |w, at| {
            let gap = |&start: &Tick| Span {
                start,
                end: start + 2_000,
            };
            checks.after_a_gap(w, &at.iter().map(gap).collect::<Vec<Span>>())
        });
    }
}

#[test]
fn a_flash_on_spi_holds_to_them_all() {
    let layer = |factory, settings, on| Layer {
        factory,
        settings,
        on,
    };
    let together = vec![("together", Setting::Name("flash commands".into()))];
    let checks = Checks::stack(vec![
        layer(spi::factory(), together, None),
        layer(flash::factory(), vec![], Some(0)),
    ]);
    for seed in 0..60 {
        let w = sent::flash(&mut fastrand::Rng::with_seed(seed));
        (checks.all(&w)).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}

#[test]
fn smbus_on_i2c_holds_to_them_all() {
    let layer = |factory, settings, on| Layer {
        factory,
        settings,
        on,
    };
    for pec in ["not said", "all"] {
        let settings = vec![("pec", Setting::Name(pec.into()))];
        let checks = Checks::stack(vec![
            layer(i2c::factory(), vec![], None),
            layer(smbus::factory(), settings, Some(0)),
        ]);
        for seed in 0..40 {
            let w = sent::smbus(&mut fastrand::Rng::with_seed(seed));
            (checks.all(&w)).unwrap_or_else(|e| panic!("{pec}, seed {seed}: {e}"));
        }
    }
}
