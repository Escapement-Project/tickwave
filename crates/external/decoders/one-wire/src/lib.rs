//! 1-Wire at standard speed: resets with their presence pulses, bytes and ROM codes.

use escapement_tickwave_kit::*;
use serde::{Deserialize, Serialize};

const LINE: u8 = 0;

pub struct OneWire {
    reset: Tick,
    zero: Tick,
}

/// What the slots after here are.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub enum Next {
    /// Nothing says, until a reset.
    #[default]
    Unknown,
    Command,
    Rom(Rom),
    Data,
}

/// A ROM code under way: how it came, as `via` names it, and its bits so far.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Rom {
    via: u16,
    code: Raw,
    bits: u8,
    item: Option<Item>,
}

const SEARCH: u16 = 2;

/// Slots that belong together, the first the lowest bit.
struct Slots {
    bits: u64,
    end: Tick,
    /// A reset came before the last of them.
    short: bool,
}

impl Protocol for OneWire {
    type State = Next;

    fn about() -> About {
        About::new("example/one-wire", 1)
            .shared_port("line", "The bus, which idles high.")
            .setting(
                SettingDecl::time("reset", Time::us(480)).label("Reset"),
                "The shortest low that is a reset.",
            )
            .setting(
                SettingDecl::time("zero", Time::us(15)).label("Zero"),
                "The shortest low that is a 0.",
            )
            .kind(
                "reset",
                [phase("low"), name("presence", ["yes", "no"])],
                ["Reset, presence: {presence}", "Reset"],
            )
            .kind("byte", [word("data", 8), word("slots", 4)], ["{data}"])
            .kind_on(
                1,
                "rom",
                [
                    word("code", 64),
                    name("crc", ["ok", "wrong"]),
                    name("via", ["read", "match", "search"]),
                    word("bits", 7),
                ],
                ["ROM {code}", "ROM"],
            )
            .rows(["bytes", "ROM codes"])
            .reasons(["the input ends before it is seen"])
            .causes(["a reset cuts it short"])
    }

    fn bind(settings: &Settings<'_>) -> Result<Self, Refusal> {
        Ok(Self {
            reset: settings.time("reset")?,
            zero: settings.time("zero")?,
        })
    }

    fn frame(&self, next: &mut Next, wire: &mut Reader<'_, '_>) -> Result<(), Stop> {
        let first = wire.low(LINE)?;
        if self.is_reset(first) {
            if let Next::Rom(Rom {
                item: Some(rom), ..
            }) = *next
            {
                wire.short(rom, first.start, "a reset cuts it short");
            }
            *next = Next::Command;
            return self.reset(first, wire);
        }
        if matches!(next, Next::Unknown) {
            return Ok(());
        }
        // A search sends each bit, its complement and the direction taken.
        if let Next::Rom(rom) = next
            && rom.via == SEARCH
        {
            let slots = self.slots(first, 3, None, wire)?;
            if !slots.short && rom.add(slots.bits >> 2, 1, first.start, slots.end, wire) {
                *next = Next::Data;
            }
            return Ok(());
        }
        let byte = wire.item("byte", first.start);
        let slots = self.slots(first, 8, Some(byte), wire)?;
        if slots.short {
            wire.short(byte, slots.end, "a reset cuts it short");
            return Ok(());
        }
        wire.set(byte, "data", slots.bits);
        wire.close(byte, slots.end);
        match next {
            Next::Command => {
                *next = match slots.bits {
                    0x33 => Rom::begins(0),
                    0x55 => Rom::begins(1),
                    0xF0 | 0xEC => Rom::begins(SEARCH),
                    _ => Next::Data,
                }
            }
            Next::Rom(rom) => {
                if rom.add(slots.bits, 8, first.start, slots.end, wire) {
                    *next = Next::Data;
                }
            }
            Next::Unknown | Next::Data => {}
        }
        Ok(())
    }
}

impl OneWire {
    fn is_reset(&self, low: Span) -> bool {
        low.end - low.start >= self.reset
    }

    fn reset(&self, low: Span, wire: &mut Reader<'_, '_>) -> Result<(), Stop> {
        let reset = wire.item("reset", low.start);
        wire.part(reset, "low", Value::Phase, low);
        let mut end = low.end;
        match seen(wire.change_before(LINE, low.end + self.reset))? {
            Some(None) => wire.set(reset, "presence", Value::Name(1)),
            Some(Some(_)) if let Some(pulse) = seen(wire.low(LINE))? => {
                wire.part(reset, "presence", Value::Name(0), pulse);
                end = pulse.end;
            }
            _ => wire.unknown(reset, "presence", "the input ends before it is seen"),
        }
        wire.close(reset, end);
        Ok(())
    }

    /// `n` slots from `first` on. `byte` is told how many came, should the input end.
    fn slots(
        &self,
        first: Span,
        n: u64,
        byte: Option<Item>,
        wire: &mut Reader<'_, '_>,
    ) -> Result<Slots, Stop> {
        let (mut bits, mut end) = (0, first.end);
        let mut low = first;
        for k in 0..n {
            if k > 0 {
                if let Some(byte) = byte {
                    wire.if_short(byte, "slots", k);
                }
                let here = wire.mark();
                low = wire.low(LINE)?;
                if self.is_reset(low) {
                    wire.back(here);
                    return Ok(Slots {
                        bits,
                        end,
                        short: true,
                    });
                }
            }
            bits |= u64::from(low.end - low.start < self.zero) << k;
            end = low.end;
        }
        Ok(Slots {
            bits,
            end,
            short: false,
        })
    }
}

impl Rom {
    fn begins(via: u16) -> Next {
        Next::Rom(Self {
            via,
            code: Raw(0),
            bits: 0,
            item: None,
        })
    }

    /// Adds the next `n` bits, and says whether the code is whole.
    fn add(&mut self, new: u64, n: u8, start: Tick, end: Tick, wire: &mut Reader<'_, '_>) -> bool {
        self.code.0 |= new << self.bits;
        self.bits += n;
        let item = *self.item.get_or_insert_with(|| {
            let item = wire.item("rom", start);
            wire.set(item, "via", Value::Name(self.via));
            item
        });
        wire.if_short(item, "bits", self.bits.into());
        if self.bits < 64 {
            return false;
        }
        wire.set(item, "code", self.code.0);
        wire.set(item, "crc", Value::Name((crc(self.code.0) != 0).into()));
        wire.close(item, end);
        true
    }
}

fn crc(code: u64) -> u8 {
    (0..64).fold(0, |crc: u8, k| {
        let mix = (crc ^ (code >> k) as u8) & 1;
        crc >> 1 ^ (mix * 0x8C)
    })
}

#[cfg(target_family = "wasm")]
export_decoders!(factory::<OneWire>());
