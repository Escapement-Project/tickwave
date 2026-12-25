//! 1-Wire at standard speed: resets with their presence pulses, bytes and ROM codes.

use escapement_tickwave_decode::{
    Bound, Cause, Cut, Definition, Factory, FieldId, FieldType, Id, KindDecl, KindId, Label, Out,
    PortDecl, Raw, Reason, Refusal, Schema, SettingDecl, SettingId, Span, Status, Stop, Tick, Time,
    Val, Wire, WireDecoder, export_decoders, field, name,
};
use serde::{Deserialize, Serialize};

pub const LINE: u8 = 0;

pub const RESET: KindId = KindId(0);
pub const BYTE: KindId = KindId(1);
pub const ROM: KindId = KindId(2);

/// `RESET`'s fields.
pub const LOW: FieldId = FieldId(0);
pub const PRESENCE: FieldId = FieldId(1);
/// `BYTE`'s fields: the slots of it seen, where it's cut short.
pub const DATA: FieldId = FieldId(0);
pub const SLOTS: FieldId = FieldId(1);
/// `ROM`'s fields: the bits of it seen, where it's cut short.
pub const CODE: FieldId = FieldId(0);
pub const CRC: FieldId = FieldId(1);
pub const VIA: FieldId = FieldId(2);
pub const BITS: FieldId = FieldId(3);

pub const PRESENT: u16 = 0;
pub const ABSENT: u16 = 1;

pub const UNSEEN: Reason = Reason(0);

pub const RESET_CUT: Cause = Cause(0);
pub const INPUT_CUT: Cause = Cause(1);

pub const RESET_LOW: SettingId = SettingId(0);
pub const ZERO_LOW: SettingId = SettingId(1);

pub fn schema() -> Schema {
    Schema::new(vec![
        KindDecl::new("reset")
            .with_fields(vec![
                field("low", FieldType::Phase),
                field("presence", FieldType::Name(vec![name("yes"), name("no")])),
            ])
            .with_labels(vec![
                Label::default().text("Reset, presence: ").field(PRESENCE),
                Label::default().text("Reset"),
            ]),
        KindDecl::new("byte")
            .with_fields(vec![
                field("data", FieldType::Word { bits: 8 }),
                field("slots", FieldType::Word { bits: 4 }),
            ])
            .with_labels(vec![Label::default().field(DATA)]),
        KindDecl::new("rom")
            .with_row(1)
            .with_fields(vec![
                field("code", FieldType::Word { bits: 64 }),
                field("crc", FieldType::Name(vec![name("ok"), name("wrong")])),
                field(
                    "via",
                    FieldType::Name(vec![name("read"), name("match"), name("search")]),
                ),
                field("bits", FieldType::Word { bits: 7 }),
            ])
            .with_labels(vec![
                Label::default().text("ROM ").field(CODE),
                Label::default().text("ROM"),
            ]),
    ])
    .with_reasons(["the input ends before it is seen"])
    .with_causes(["a reset cuts it short", "the input ends inside it"])
    .with_rows(["bytes", "ROM codes"])
    .with_open_at_most(1)
}

fn factory() -> Factory {
    Factory::frames::<OneWire>()
}

/// What the slots after here are.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Next {
    /// Nothing says, until a reset.
    Unknown,
    Command,
    Rom {
        via: Via,
        code: Raw,
        bits: u8,
        open: Option<Id>,
    },
    Data,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Via {
    Read,
    Match,
    Search,
}

#[derive(Clone, Copy, Debug)]
struct Pulse {
    fall: Tick,
    rise: Tick,
}

#[derive(Clone, Copy, Debug)]
pub enum Presence {
    At(Span),
    Absent,
    Unseen,
}

#[derive(Debug)]
pub enum Frame {
    Reset {
        low: Span,
        presence: Presence,
    },
    /// Slots before any reset.
    Stray,
    /// Slots that belong together, the first the lowest bit: all, or as many as came.
    Slots {
        span: Span,
        bits: u8,
        n: u8,
        short: Option<Short>,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Short {
    Reset,
    Input(Cut),
}

pub struct OneWire {
    reset: Tick,
    zero: Tick,
}

fn pulse(wire: &mut Wire<'_>) -> Result<Pulse, Stop> {
    let fall = wire.fall(LINE)?.at;
    let rise = wire.rise(LINE)?.at;
    Ok(Pulse { fall, rise })
}

fn crc(code: u64) -> u8 {
    let mut crc = 0;
    for k in 0..64 {
        let mix = (crc ^ (code >> k) as u8) & 1;
        crc = crc >> 1 ^ (mix * 0x8C);
    }
    crc
}

impl OneWire {
    fn is_reset(&self, p: Pulse) -> bool {
        p.rise - p.fall >= self.reset
    }

    fn is_one(&self, p: Pulse) -> bool {
        p.rise - p.fall < self.zero
    }

    fn reset(&self, p: Pulse, wire: &mut Wire<'_>) -> Result<Frame, Stop> {
        let low = Span {
            start: p.fall,
            end: p.rise,
        };
        let presence = match wire.change_before(LINE, p.rise + self.reset) {
            Ok(None) => Presence::Absent,
            Ok(Some(_)) => match pulse(wire) {
                Ok(p) => Presence::At(Span {
                    start: p.fall,
                    end: p.rise,
                }),
                Err(stop) => stop.cut().map(|_| Presence::Unseen).ok_or(stop)?,
            },
            Err(stop) => stop.cut().map(|_| Presence::Unseen).ok_or(stop)?,
        };
        Ok(Frame::Reset { low, presence })
    }
}

impl WireDecoder for OneWire {
    type State = Next;
    type Frame<'a> = Frame;

    fn definition() -> Definition {
        Definition::new("example/one-wire", 1, schema())
            .with_versions(1, 1)
            .with_ports([PortDecl::new("line")
                .about("The bus, which idles high.")
                .shared()])
            .with_settings(vec![
                SettingDecl::time("reset", Time::us(480))
                    .label("Reset")
                    .about("The shortest low that is a reset."),
                SettingDecl::time("zero", Time::us(15))
                    .label("Zero")
                    .about("The shortest low that is a 0."),
            ])
    }

    fn bind(b: &Bound) -> Result<Self, Refusal> {
        Ok(Self {
            reset: b.time(RESET_LOW)?,
            zero: b.time(ZERO_LOW)?,
        })
    }

    fn start(&self, _: Option<Tick>) -> Next {
        Next::Unknown
    }

    fn read(&self, next: &Next, wire: &mut Wire<'_>) -> Result<Frame, Stop> {
        let first = pulse(wire)?;
        if self.is_reset(first) {
            return self.reset(first, wire);
        }
        let want = match next {
            Next::Unknown => return Ok(Frame::Stray),
            Next::Rom {
                via: Via::Search, ..
            } => 3,
            _ => 8,
        };
        let mut span = Span {
            start: first.fall,
            end: first.rise,
        };
        let mut bits = u8::from(self.is_one(first));
        for n in 1..want {
            let mut ahead = wire.clone();
            let short = match pulse(&mut ahead) {
                Ok(p) if self.is_reset(p) => Short::Reset,
                Ok(p) => {
                    bits |= u8::from(self.is_one(p)) << n;
                    span.end = p.rise;
                    *wire = ahead;
                    continue;
                }
                Err(stop) => Short::Input(stop.cut().ok_or(stop)?),
            };
            return Ok(Frame::Slots {
                span,
                bits,
                n,
                short: Some(short),
            });
        }
        Ok(Frame::Slots {
            span,
            bits,
            n: want,
            short: None,
        })
    }

    fn take(&self, next: &mut Next, frame: Frame, out: &mut Out<'_>) {
        match frame {
            Frame::Stray => {}
            Frame::Reset { low, presence } => {
                close_short(next, low.start, Short::Reset, out);
                *next = Next::Command;
                let mut item = out.item(RESET, low.start);
                item.part(LOW, Val::Phase, low);
                let end = match presence {
                    Presence::At(span) => {
                        item.part(PRESENCE, Val::Name(PRESENT), span);
                        span.end
                    }
                    Presence::Absent => {
                        item.set(PRESENCE, Val::Name(ABSENT));
                        low.end
                    }
                    Presence::Unseen => {
                        item.set(PRESENCE, UNSEEN);
                        low.end
                    }
                };
                item.close(end);
            }
            Frame::Slots {
                span,
                bits,
                n,
                short,
            } => {
                let search = matches!(
                    next,
                    Next::Rom {
                        via: Via::Search,
                        ..
                    }
                );
                if !search {
                    let mut item = out.item(BYTE, span.start);
                    match short {
                        None => {
                            item.set(DATA, Val::Word(bits.into()));
                            item.close(span.end);
                        }
                        Some(short) => {
                            item.set(SLOTS, Val::Word(n.into()));
                            match short {
                                Short::Reset => item.incomplete(span.end, RESET_CUT),
                                Short::Input(cut) => {
                                    item.cut(cut.at, Status::Incomplete(INPUT_CUT), cut.by)
                                }
                            };
                        }
                    }
                }
                if short.is_none() {
                    // A search's third slot is the direction taken.
                    let (bits, n) = if search { (bits >> 2, 1) } else { (bits, 8) };
                    self.follow(next, span, bits, n, out);
                }
            }
        }
    }

    fn cut(&self, next: &mut Next, cut: Cut, out: &mut Out<'_>) {
        close_short(next, cut.at, Short::Input(cut), out);
        *next = Next::Unknown;
    }
}

impl OneWire {
    /// Moves `next` on by `n` whole bits.
    fn follow(&self, next: &mut Next, span: Span, new: u8, n: u8, out: &mut Out<'_>) {
        let rom = |via| Next::Rom {
            via,
            code: Raw(0),
            bits: 0,
            open: None,
        };
        match next {
            Next::Unknown | Next::Data => {}
            Next::Command => {
                *next = match new {
                    0x33 => rom(Via::Read),
                    0x55 => rom(Via::Match),
                    0xF0 | 0xEC => rom(Via::Search),
                    _ => Next::Data,
                }
            }
            Next::Rom {
                via,
                code,
                bits,
                open,
            } => {
                code.0 |= u64::from(new) << *bits;
                *bits += n;
                let mut item = match *open {
                    Some(id) => out.again(id),
                    None => out.item(ROM, span.start),
                };
                *open = Some(item.id());
                if *bits == 64 {
                    item.set(CODE, Val::Word(code.0));
                    item.set(CRC, Val::Name(u16::from(crc(code.0) != 0)));
                    item.set(VIA, Val::Name(*via as u16));
                    item.close(span.end);
                    *next = Next::Data;
                }
            }
        }
    }
}

/// Closes the ROM code open, if one is, at a reset or where the input ends.
fn close_short(next: &Next, at: Tick, short: Short, out: &mut Out<'_>) {
    if let Next::Rom {
        open: Some(id),
        bits,
        via,
        ..
    } = *next
    {
        let mut item = out.again(id);
        item.set(BITS, Val::Word(bits.into()));
        item.set(VIA, Val::Name(via as u16));
        match short {
            Short::Reset => item.incomplete(at, RESET_CUT),
            Short::Input(Cut { by, .. }) => item.cut(at, Status::Incomplete(INPUT_CUT), by),
        };
    }
}

export_decoders!(factory());
