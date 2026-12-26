//! The I2C decoder of `crates/external/decoders/i2c`: what it says of a transfer that it's sent, and
//! that it holds to the contract wherever its input ends.

#[path = "../../external/decoders/i2c/src/lib.rs"]
mod i2c;
#[path = "../../external/tests/common/i2c_wire.rs"]
mod i2c_wire;

use escapement_tickwave_decode::{Item, KindId, Status, Value, testing::Checks};
use escapement_tickwave_kit::factory;
use i2c_wire::Sent;

fn checks() -> Checks {
    Checks::new(factory::<i2c::I2c>(), &[])
}

/// An item's kind, its fields in the order declared, and whether it's whole.
fn told(item: &Item) -> String {
    let mut fields: Vec<_> = item.fields.iter().collect();
    fields.sort_by_key(|f| f.field);
    let mut told = ["transfer", "address", "byte"][usize::from(item.id.kind.0)].to_owned();
    for f in fields {
        match &f.value {
            Value::Word { value, .. } => told += &format!(" {value:#x}"),
            Value::Name(n) => told += &format!(" {n}"),
            other => panic!("{other:?}"),
        }
    }
    if matches!(item.status, Some(Status::Incomplete(_))) {
        told += " short";
    }
    told
}

#[test]
fn a_register_read_is_two_transfers() {
    let mut sent = Sent::default();
    sent.start();
    sent.byte(0x50 << 1, false);
    sent.byte(0x0F, false);
    sent.start();
    sent.byte(0x50 << 1 | 1, false);
    sent.byte(0xA5, true);
    sent.stop();
    let items = checks().pass(&sent.wires()).unwrap().remove(0);
    let of = |kind| {
        let items = items.iter().filter(move |i| i.id.kind == KindId(kind));
        items.map(told).collect::<Vec<_>>()
    };
    // A direction is Write or Read, an acknowledge ACK or NACK, and an end STOP or START.
    assert_eq!(of(0), ["transfer 0x50 0 1", "transfer 0x50 1 0"]);
    assert_eq!(of(1), ["address 0x50 0 0", "address 0x50 1 0"]);
    assert_eq!(of(2), ["byte 0xf 0", "byte 0xa5 1"]);
}

#[test]
fn a_stop_inside_a_byte_cuts_it_short() {
    let mut sent = Sent::default();
    sent.start();
    sent.byte(0x50 << 1, false);
    sent.bits(&[true, false, true]);
    sent.stop();
    let items = checks().pass(&sent.wires()).unwrap().remove(0);
    let byte = items.iter().find(|i| i.id.kind == KindId(2)).unwrap();
    assert_eq!(told(byte), "byte 0x3 short");
}

#[test]
fn it_holds_to_the_contract() {
    for seed in 0..60 {
        let w = Sent::random(&mut fastrand::Rng::with_seed(seed)).wires();
        checks()
            .all(&w)
            .unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}
