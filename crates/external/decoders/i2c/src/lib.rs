//! I2C (NXP UM10204 Rev. 7.0): transfers from START to STOP or the next START, with their 7-bit
//! address, direction and bytes.

use escapement_tickwave_kit::*;
use serde::{Deserialize, Serialize};

const SCL: u8 = 0;
const SDA: u8 = 1;

pub struct I2c;

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Bus {
    /// The transfer under way, from its START.
    transfer: Option<Item>,
    /// Whether its address came.
    addressed: bool,
}

/// What the bus does next: a bit, from SCL's fall before it to the one after, or a condition.
enum Next {
    Bit { high: bool, from: Tick, end: Tick },
    Start(Tick),
    Stop(Tick),
}

impl Protocol for I2c {
    type State = Bus;

    fn about() -> About {
        let ack = || name("ack", ["ACK", "NACK"]);
        let direction = || name("direction", ["Write", "Read"]);
        About::new("example/i2c", 1)
            .port("SCL", "The clock. SDA is read while it's high.")
            .shared_port(
                "SDA",
                "The data, which the controller and the devices drive in turn.",
            )
            .kind(
                "transfer",
                [
                    word("address", 7),
                    direction(),
                    name("ended by", ["STOP", "START"]),
                ],
                ["{direction} {address}", "{address}"],
            )
            .kind_on(
                1,
                "address",
                [word("address", 7), direction(), ack(), word("bits", 4)],
                ["{direction} {address}, {ack}", "{address}"],
            )
            .kind_on(
                1,
                "byte",
                [word("data", 8), ack(), word("bits", 4)],
                ["{data}, {ack}", "{data}"],
            )
            .rows(["transfers", "bytes"])
            .causes(["a START or a STOP cuts it short"])
    }

    fn bind(_: &Settings<'_>) -> Result<Self, Refusal> {
        Ok(Self)
    }

    /// Outside a transfer, its START. In one, a byte and its acknowledge, or what ends the transfer.
    fn frame(&self, bus: &mut Bus, wire: &mut Reader<'_, '_>) -> Result<(), Stop> {
        let Some(transfer) = bus.transfer else {
            let start = wire.find(|e| e.fell(SDA) && e.after(SCL) && !e.changed(SCL))?;
            bus.begin(start.at, wire);
            return Ok(());
        };
        // The byte begins at the fall that ended the last one.
        wire.since(SCL);
        let mut byte = None;
        let mut sent = 0;
        for n in 0..9 {
            match next(wire)? {
                Next::Bit { high, from, end } => {
                    sent = sent << 1 | u64::from(high);
                    let kind = if bus.addressed { "byte" } else { "address" };
                    let byte = *byte.get_or_insert_with(|| wire.item(kind, from));
                    wire.if_short(byte, "bits", n + 1);
                    match n {
                        7 => bus.value(transfer, byte, sent, wire),
                        8 => {
                            wire.set(byte, "ack", Value::Name(high.into()));
                            wire.close(byte, end);
                            bus.addressed = true;
                        }
                        _ => {}
                    }
                }
                Next::Start(at) => {
                    ends(byte, transfer, 1, at, wire);
                    bus.begin(at, wire);
                    break;
                }
                Next::Stop(at) => {
                    ends(byte, transfer, 0, at, wire);
                    *bus = Bus::default();
                    break;
                }
            }
        }
        Ok(())
    }
}

impl Bus {
    fn begin(&mut self, at: Tick, wire: &mut Reader<'_, '_>) {
        *self = Self {
            transfer: Some(wire.item("transfer", at)),
            addressed: false,
        };
    }

    /// Eight bits came: data, or an address and the direction.
    fn value(&self, transfer: Item, byte: Item, sent: u64, wire: &mut Reader<'_, '_>) {
        if self.addressed {
            return wire.set(byte, "data", sent);
        }
        for item in [transfer, byte] {
            wire.set(item, "address", sent >> 1);
            wire.set(item, "direction", Value::Name((sent & 1) as u16));
        }
    }
}

/// Ends the transfer, and the byte that came part-way.
fn ends(byte: Option<Item>, transfer: Item, by: u16, at: Tick, wire: &mut Reader<'_, '_>) {
    if let Some(byte) = byte {
        wire.short(byte, at, "a START or a STOP cuts it short");
    }
    wire.set(transfer, "ended by", Value::Name(by));
    wire.close(transfer, at);
}

fn next(wire: &mut Reader<'_, '_>) -> Result<Next, Stop> {
    let mut bit = None;
    loop {
        let e = wire.next_edge()?;
        if e.rose(SCL) {
            bit = Some((e.after(SDA), wire.held_from(SCL)));
        } else if e.fell(SCL) {
            if let Some((high, from)) = bit {
                return Ok(Next::Bit {
                    high,
                    from,
                    end: e.at,
                });
            }
        } else if e.after(SCL) {
            return Ok(match e.after(SDA) {
                true => Next::Stop(e.at),
                false => Next::Start(e.at),
            });
        }
    }
}

#[cfg(target_family = "wasm")]
export_decoders!(factory::<I2c>());
