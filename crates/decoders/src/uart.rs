//! A UART's line, one direction of it: each byte framed from its start bit's fall, with its start,
//! data, parity and stop bits as fields and its data bits as elements; and an item for each framing
//! error, wrong parity, break and glitch.
//!
//! A bit is an exact fraction of the recording's ticks, from the `baud` setting. Each is sampled at
//! its middle, counted from the start bit's fall, and one and a half stop bits at the first's middle
//! and half a bit before they end; the level there is the one after every edge at or before that
//! tick. Nothing inside a frame moves the samples, as nothing does in a receiver, so what decodes
//! here is what a receiver at that rate takes. Levels are named as an uninverted line has them: it
//! idles high.
//!
//! A frame begins at a fall while none is under way. Where the line is high again at the start bit's
//! middle there was no frame, and the low is a glitch. A frame ends where its last stop bit does, or
//! at the next frame's start where that comes sooner. After a stop bit read low, a framing error,
//! the next frame begins at the next fall. A line low from a fall through the last stop bit's sample
//! is a break, until it rises, in place of the byte that would begin there.
//!
//! The fall a frame begins at may be a data bit's, where input begins inside a byte. It is surely a
//! start bit's where the line was high before it for half a bit longer than any high that a fall
//! ends inside a frame, or where the frame before it surely began at one and its stop bits held. Any
//! other byte's `start` is unknown. So where input begins, and after a gap, a break or a framing
//! error, every byte is marked until the line is high for that long.
//!
//! Where a gap or the recording's end cuts a frame, its byte keeps the bits sampled, and is complete
//! once its last stop bit is.

use crate::state;
use escapement_tickwave_decode::{
    Bound, Cause, Cut, Decoder, Definition, Element, ElementType, Exchange, Factory, FieldId,
    FieldType, Id, KindDecl, KindId, Label, Observation, Observed, Out, Pause, PortDecl, Reason,
    Request, Restorer, Schema, SeqId, SettingDecl, SettingId, Span, StateError, Status, Tick,
    TickLength, Value, field, name, seq,
};
use serde::{Deserialize, Serialize};
use std::{ops::RangeInclusive, sync::Arc};

pub const LINE: u8 = 0;

pub const BYTE: KindId = KindId(0);
/// A byte's errors: a stop bit read low, and else its parity bit wrong.
pub const FRAMING: KindId = KindId(1);
pub const PARITY_WRONG: KindId = KindId(2);
pub const BREAK: KindId = KindId(3);
pub const GLITCH: KindId = KindId(4);

/// `BYTE`'s fields.
pub const START: FieldId = FieldId(0);
/// The data bits, the lowest eight of nine.
pub const DATA: FieldId = FieldId(1);
/// The data as the character it is in ASCII, where it is one.
pub const CHAR: FieldId = FieldId(2);
/// The highest of nine data bits, which a multidrop bus marks an address with.
pub const NINTH: FieldId = FieldId(3);
pub const PARITY: FieldId = FieldId(4);
pub const STOP: FieldId = FieldId(5);
/// `BREAK`'s field: its span's length as text, for its label.
pub const LASTED: FieldId = FieldId(0);

/// `BYTE`'s data bits, in the order the line has them.
pub const BITS: SeqId = SeqId(0);

/// `PARITY`'s names.
pub const PARITY_OK: u16 = 0;
pub const PARITY_BAD: u16 = 1;
/// `STOP`'s names.
pub const STOP_OK: u16 = 0;
pub const STOP_BAD: u16 = 1;

/// Why a cut byte's data, parity or stop is unknown.
pub const UNSAMPLED: Reason = Reason(0);
/// Why a byte's start is unknown.
pub const DOUBTFUL: Reason = Reason(1);
/// Why a break's length is unknown.
pub const UNSEEN: Reason = Reason(2);

pub const GAP_CUT: Cause = Cause(0);
pub const END_CUT: Cause = Cause(1);

pub const BAUD: SettingId = SettingId(0);
pub const DATA_BITS: SettingId = SettingId(1);
pub const PARITY_BIT: SettingId = SettingId(2);
pub const STOP_BITS: SettingId = SettingId(3);
pub const MSB_FIRST: SettingId = SettingId(4);
pub const INVERTED: SettingId = SettingId(5);

/// The baud rates it takes and its default, in hundredths.
const BAUDS: RangeInclusive<i64> = 100..=100_000_000_000;
const BAUD_DEFAULT: i64 = 11_520_000;

pub fn schema() -> Schema {
    let error = |kind: &'static str, label: &'static str| {
        KindDecl::new(kind)
            .with_parents(["byte"])
            .with_row(1)
            .with_labels(vec![Label::default().text(label)])
    };
    Schema::new(vec![
        KindDecl::new("byte")
            .with_fields(vec![
                field("start", FieldType::Phase),
                field("data", FieldType::Word { bits: 8 }),
                field("char", FieldType::Text { max: 4 }),
                field("bit 9", FieldType::Bool),
                field("parity", FieldType::Name(vec![name("ok"), name("wrong")])).with_short("P"),
                field("stop", FieldType::Name(vec![name("ok"), name("wrong")])),
            ])
            .with_sequences(vec![seq("data", ElementType::Bit)])
            .with_labels(vec![
                (Label::default().field(DATA).text(" '"))
                    .field(CHAR)
                    .text("'"),
                Label::default().text("'").field(CHAR).text("'"),
                Label::default().field(CHAR),
                Label::default().field(DATA),
            ])
            .with_text(DATA),
        error("framing", "Framing error"),
        error("parity", "Parity wrong"),
        // A break can begin inside a byte whose stop bit is low, beside its framing error.
        KindDecl::new("break")
            .with_row(1)
            .with_lanes(2)
            .with_fields(vec![field("lasted", FieldType::Text { max: 32 })])
            .with_labels(vec![
                Label::default().text("Break, ").field(LASTED),
                Label::default().text("Break"),
            ]),
        KindDecl::new("glitch")
            .with_row(1)
            .with_labels(vec![Label::default().text("Glitch under half a bit long")]),
    ])
    .with_reasons([
        "a gap or the recording's end comes before its last bit is sampled",
        "this may be a data bit: the line hasn't idled long enough to tell since the decoder \
         started, a gap, a break or a framing error",
        "it had begun already where the decoder started or a gap ended",
    ])
    .with_causes([
        "a recording gap interrupts it",
        "the recording ends before its stop bit is sampled",
    ])
    .with_rows(["bytes", "errors"])
    // A byte and its error.
    .with_open_at_most(2)
}

pub fn definition() -> Arc<Definition> {
    Arc::new(
        Definition::new("uart", 1, schema())
            .with_versions(1, 1)
            .with_ports([PortDecl::new("line").about(
                "The line one end sends on. The other direction is an analysis of its own.",
            )])
            .with_settings(vec![
                SettingDecl::decimal("baud", 2, BAUDS, BAUD_DEFAULT)
                    .label("Baud rate")
                    .about(
                        "The bits the line carries a second, start, parity and stop bits included.",
                    ),
                SettingDecl::int("data", 5..=9, 8)
                    .label("Data bits")
                    .about("The data bits of a byte, its parity bit not counted."),
                SettingDecl::choice("parity", ["none", "even", "odd", "mark", "space"], 0)
                    .label("Parity bit")
                    .about(
                        "The bit after the data: none, one that makes the count of ones even or \
                         odd, or one that is always 1 (mark) or 0 (space).",
                    ),
                SettingDecl::choice("stop", ["1", "1.5", "2"], 0)
                    .label("Stop bits")
                    .about("The least time the line idles after a byte, in bits."),
                SettingDecl::flag("msb_first", false)
                    .label("Most significant bit first")
                    .about(
                        "Whether a byte's most significant bit comes first. Most lines send the \
                         least significant first.",
                    ),
                SettingDecl::flag("inverted", false)
                    .label("Inverted line")
                    .about("Whether the line idles low, as at an RS-232 connector."),
            ]),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parity {
    Even,
    Odd,
    Mark,
    Space,
}

impl Parity {
    /// The parity bit of `data`.
    fn of(self, data: u16) -> bool {
        let odd = data.count_ones() % 2 == 1;
        match self {
            Parity::Even => odd,
            Parity::Odd => !odd,
            Parity::Mark => true,
            Parity::Space => false,
        }
    }
}

/// What a frame holds besides its stop bits, and how the line sends it.
#[derive(Clone, Copy, Debug)]
struct Format {
    data: usize,
    parity: Option<Parity>,
    msb_first: bool,
    inverted: bool,
}

/// Where a frame's samples and the borders between its bits lie, in ticks after its start.
#[derive(Clone, Debug)]
struct Plan {
    /// Each bit's sample: the start's, the data's, the parity's where there is one, the stops'.
    samples: Vec<Tick>,
    /// Each bit's start, and the last one's end.
    borders: Vec<Tick>,
    /// A fall after a high longer than this is a start bit's.
    proof: Tick,
}

impl Plan {
    /// `baud` is in hundredths, and `stop` indexes the setting's choices. None for a tick of no
    /// length.
    fn new(tick: TickLength, baud: u64, f: &Format, stop: usize) -> Option<Self> {
        if tick.num == 0 {
            return None;
        }
        // An eighth of a bit is 100 / (8 baud) s, and a tick num / den s. The products' factors are
        // below 2^4, 2^37 and 2^64, and below 2^7, 2^7 and 2^64.
        let per = 8 * u128::from(baud) * u128::from(tick.num);
        let at = |eighths: u64| {
            let ticks = u128::from(eighths) * 100 * u128::from(tick.den) / per;
            // A bit of any length keeps a sum with a tick of the recording's in range.
            ticks.min(state::TICK_BOUND as u128) as Tick
        };
        let held = (f.data + usize::from(f.parity.is_some())) as u64;
        // The first's middle, and half a bit before the last ends.
        let stops: &[(u64, u64)] = match stop {
            0 => &[(4, 8)],
            1 => &[(4, 8), (8, 12)],
            _ => &[(4, 8), (12, 16)],
        };
        let first = 8 * (1 + held);
        let bits = (0..=held)
            .map(|k| (8 * k + 4, 8 * k + 8))
            .chain(stops.iter().map(|&(m, e)| (first + m, first + e)));
        let (samples, ends): (Vec<Tick>, Vec<Tick>) = bits.map(|(m, e)| (at(m), at(e))).unzip();
        Some(Self {
            samples,
            borders: [0].into_iter().chain(ends).collect(),
            // The longest high a fall ends inside a frame is every bit it holds but one.
            proof: at(8 * held - 4),
        })
    }

    fn last_sample(&self) -> Tick {
        self.samples.last().copied().unwrap_or(0)
    }

    fn end(&self) -> Tick {
        self.borders.last().copied().unwrap_or(0)
    }
}

/// A frame under way: its start bit's fall, how many of its bits are sampled, and those, the start
/// bit lowest.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Frame {
    start: Tick,
    sampled: u8,
    bits: u16,
}

/// Where the decoder stands on its line: its state, as it writes it. The settings and the
/// recording's tick are the binding's.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Line {
    next: Tick,
    eof: Option<Tick>,
    /// Where the line became unknown, while it is.
    lost: Option<Tick>,
    /// Its level where it is known, uninverted, since when, and whether an edge there was seen.
    level: Option<bool>,
    since: Tick,
    seen: bool,
    /// The last frame began at a start bit, and its stop bits held if it has ended.
    proven: bool,
    frame: Option<Frame>,
    /// A break is open, from `since`.
    broken: bool,
}

#[derive(Clone, Debug)]
pub struct Uart {
    format: Format,
    /// None where the source doesn't say how long a tick is: nothing is framed.
    plan: Option<Plan>,
    tick: Option<TickLength>,
    window: Tick,
    line: Line,
}

impl Uart {
    /// Makes runs reading windows of `window` ticks.
    pub fn factory(window: Tick) -> Factory {
        Box::new(move |b, local| Box::new(Self::bound(b, local, window)))
    }

    /// Makes runs of the UART from their state's bytes, reading windows of `window` ticks, with
    /// the settings as bound.
    pub fn restorer(window: Tick) -> Restorer {
        Box::new(move |b, bytes| Ok(Box::new(Self::bound(b, None, window).restored(bytes)?)))
    }

    /// A run from `local` with the settings `b` binds, which the host holds to their ranges.
    fn bound(b: &Bound, local: Option<Tick>, window: Tick) -> Self {
        let format = Format {
            data: b.int(DATA_BITS).map_or(8, |n| n.clamp(5, 9) as usize),
            parity: match b.choice(PARITY_BIT) {
                Some(1) => Some(Parity::Even),
                Some(2) => Some(Parity::Odd),
                Some(3) => Some(Parity::Mark),
                Some(4) => Some(Parity::Space),
                _ => None,
            },
            msb_first: b.flag(MSB_FIRST).unwrap_or(false),
            inverted: b.flag(INVERTED).unwrap_or(false),
        };
        let baud = b.decimal(BAUD).unwrap_or(BAUD_DEFAULT);
        let baud = baud.clamp(*BAUDS.start(), *BAUDS.end()) as u64;
        let stop = b.choice(STOP_BITS).unwrap_or(0);
        Self::new(local, window, b.tick(), baud, format, stop)
    }

    fn new(
        local: Option<Tick>,
        window: Tick,
        tick: Option<TickLength>,
        baud: u64,
        format: Format,
        stop: usize,
    ) -> Self {
        let at = local.unwrap_or(0);
        Self {
            format,
            plan: tick.and_then(|t| Plan::new(t, baud, &format, stop)),
            tick,
            window: window.max(1),
            line: Line {
                next: at,
                eof: None,
                lost: None,
                level: None,
                since: at,
                seen: false,
                proven: false,
                frame: None,
                broken: false,
            },
        }
    }

    /// This run, as made with its settings, holding the state `bytes` spell.
    fn restored(mut self, bytes: &[u8]) -> Result<Self, StateError> {
        let l: Line = state::read(bytes)?;
        let start = l.frame.map(|f| f.start);
        let ticks = [l.next, l.since].into_iter();
        state::ticks(ticks.chain(l.eof).chain(l.lost).chain(start))?;
        let read = [Some(l.since), l.eof, l.lost];
        state::check(
            read.into_iter().flatten().all(|t| t <= l.next),
            "a tick past what it has read",
        )?;
        state::check(
            l.lost.is_none() || (l.level.is_none() && !l.proven),
            "a line both lost and known",
        )?;
        state::check(
            !l.broken || (l.level == Some(false) && l.frame.is_none() && !l.proven),
            "a break on a line that isn't low",
        )?;
        if let Some(f) = l.frame {
            state::check(
                l.level.is_some() && f.start <= l.since,
                "a frame on a line that isn't known",
            )?;
            // It has sampled what its input reaches, and its start bit low.
            let upto = l.eof.unwrap_or(l.next);
            let reached = self
                .plan
                .as_ref()
                .map_or(0, |p| p.samples.partition_point(|&at| f.start + at < upto));
            state::check(
                usize::from(f.sampled) == reached && f.bits >> reached == 0 && f.bits & 1 == 0,
                "a frame's bits other than those its input reaches",
            )?;
        }
        self.line = l;
        Ok(self)
    }

    /// Carries the line on at its level to `upto`: takes the samples before there, closes the frame
    /// once it ends or proves none, and opens a break once the line has been low for long enough.
    fn advance(&mut self, upto: Tick, out: &mut Out) {
        let l = &mut self.line;
        let (Some(plan), Some(high)) = (&self.plan, l.level) else {
            return;
        };
        let (last, end) = (plan.last_sample(), plan.end());
        if let Some(f) = &mut l.frame {
            while let Some(at) = plan.samples.get(usize::from(f.sampled))
                && f.start + at < upto
            {
                f.bits |= u16::from(high) << f.sampled;
                f.sampled += 1;
            }
            let f = *f;
            if f.bits & 1 == 1 {
                l.frame = None;
                let id = Id::new(GLITCH, f.start);
                out.open(id, None, f.start);
                out.close(id, l.since, Status::Complete);
            } else if usize::from(f.sampled) == plan.samples.len() {
                if !high && l.since == f.start {
                    l.frame = None;
                } else if f.start + end <= upto {
                    self.byte(f, f.start + end, None, out);
                }
            }
        }
        let l = &mut self.line;
        if !high && !l.broken && l.frame.is_none() && l.since + last < upto {
            l.broken = true;
            l.proven = false;
            out.open(Id::new(BREAK, l.since), None, l.since);
        }
    }

    fn edge(&mut self, at: Tick, level: bool, out: &mut Out) {
        self.advance(at, out);
        if level ^ self.format.inverted {
            self.rise(at, out);
        } else {
            self.fall(at, out);
        }
        self.line.level = Some(level ^ self.format.inverted);
        self.line.since = at;
        self.line.seen = true;
    }

    fn rise(&mut self, at: Tick, out: &mut Out) {
        let l = &mut self.line;
        if !std::mem::take(&mut l.broken) {
            return;
        }
        let id = Id::new(BREAK, l.since);
        let lasted = match l.seen {
            true => Value::Text(crate::clock::duration_scaled(at - l.since, self.tick)),
            false => unknown(UNSEEN),
        };
        out.set(id, LASTED, lasted);
        out.close(id, at, Status::Complete);
    }

    fn fall(&mut self, at: Tick, out: &mut Out) {
        let Some(plan) = &self.plan else {
            return;
        };
        let proof = plan.proof;
        if let Some(f) = self.line.frame {
            if usize::from(f.sampled) < plan.samples.len() {
                return;
            }
            self.byte(f, at, None, out);
        }
        // Asked only where a frame begins: inside one, a high this long shows that the frame began at
        // a data bit, and proves nothing of the next.
        let l = &mut self.line;
        l.proven |= at - l.since > proof;
        l.frame = Some(Frame {
            start: at,
            sampled: 0,
            bits: 0,
        });
    }

    /// Emits frame `f` as the byte it holds, ending at `end`, where `cut` is what ends it before
    /// its last bit does.
    fn byte(&mut self, f: Frame, end: Tick, cut: Option<(Cause, Cut)>, out: &mut Out) {
        self.line.frame = None;
        let Some(plan) = &self.plan else {
            return;
        };
        let Format {
            data, msb_first, ..
        } = self.format;
        // Bits `a..z`, as far as the byte goes.
        let span = |a: usize, z: usize| Span {
            start: (f.start + plan.borders[a]).min(end),
            end: (f.start + plan.borders[z]).min(end),
        };
        let bit = |k: usize| f.bits >> k & 1 == 1;
        let sampled = usize::from(f.sampled);
        let id = Id::new(BYTE, f.start);
        out.open(id, None, f.start);
        let start = match self.line.proven {
            true => Value::Phase,
            false => unknown(DOUBTFUL),
        };
        out.part(id, START, start, span(0, 1), None);

        let raw = f.bits >> 1 & ((1 << data) - 1);
        let after = 1 + data;
        if sampled < after {
            out.part(id, DATA, unknown(UNSAMPLED), span(1, after), None);
        } else {
            let value = match msb_first {
                true => raw.reverse_bits() >> (16 - data),
                false => raw,
            };
            let [byte, ninth] = value.to_le_bytes();
            let word = Value::Word {
                value: byte.into(),
                bits: 8,
            };
            out.part(id, DATA, word, span(1, after), None);
            if value < 0x80 {
                out.set(id, CHAR, Value::Text(character(byte)));
            }
            if data == 9 {
                out.set(id, NINTH, Value::Bool(ninth == 1));
            }
        }
        let bits: Vec<Element> = (1..sampled.min(after))
            .map(|k| {
                let at = Observation::Wire(f.start + plan.samples[k]);
                Element::new(u8::from(bit(k)), at, span(k, k + 1))
            })
            .collect();
        out.extend(id, BITS, 0, &bits);

        let mut stop_at = after;
        let mut wrong = false;
        if let Some(parity) = self.format.parity {
            wrong = sampled > after && bit(after) != parity.of(raw);
            let value = match sampled > after {
                true => Value::Name(if wrong { PARITY_BAD } else { PARITY_OK }),
                false => unknown(UNSAMPLED),
            };
            out.part(id, PARITY, value, span(after, after + 1), None);
            stop_at += 1;
        }
        let whole = sampled == plan.samples.len();
        let low = (stop_at..sampled).any(|k| !bit(k));
        let stop = match (low, whole) {
            (true, _) => Value::Name(STOP_BAD),
            (false, true) => Value::Name(STOP_OK),
            (false, false) => unknown(UNSAMPLED),
        };
        out.part(id, STOP, stop, span(stop_at, plan.samples.len()), None);

        let boundary = cut.map(|(_, c)| c);
        let error = match (low, wrong) {
            (true, _) => Some(FRAMING),
            (false, true) => Some(PARITY_WRONG),
            (false, false) => None,
        };
        if let Some(kind) = error {
            let error = Id::new(kind, f.start);
            out.open(error, Some(id), f.start);
            out.close_with(error, end, Status::Complete, boundary);
        }
        let status = match cut {
            Some((cause, _)) if !whole => Status::Incomplete(cause),
            _ => Status::Complete,
        };
        out.close_with(id, end, status, boundary);
        self.line.proven &= !low;
    }

    /// Closes what is open at `at`, where a gap or the recording's end cuts it.
    fn cut(&mut self, at: Tick, cause: Cause, cut: Cut, out: &mut Out) {
        self.advance(at, out);
        if let Some(f) = self.line.frame {
            self.byte(f, at, Some((cause, cut)), out);
        }
        if std::mem::take(&mut self.line.broken) {
            out.cut(Id::new(BREAK, self.line.since), at, Status::Complete, cut);
        }
    }

    fn lose(&mut self, at: Tick, out: &mut Out) {
        if self.line.lost.is_none() {
            self.cut(at, GAP_CUT, Cut::Gap, out);
            self.line.lost = Some(at);
            self.line.level = None;
            self.line.proven = false;
        }
    }

    /// The line's level is known from `at`, where no edge was seen.
    fn know(&mut self, at: Tick, level: bool) {
        self.line.level = Some(level ^ self.format.inverted);
        self.line.since = at;
        self.line.seen = false;
    }

    /// Where its next item may start: at the frame under way's start, at the fall of a low that may
    /// yet be a break, or in a gap, where the gap did.
    fn frontier(&self, upto: Tick) -> Tick {
        let l = &self.line;
        let frame = l.frame.map(|f| f.start);
        let low = (l.level == Some(false) && !l.broken).then_some(l.since);
        l.lost.or(frame).or(low).unwrap_or(upto).min(upto)
    }
}

const fn unknown(reason: Reason) -> Value {
    Value::Unknown {
        reason,
        needs: None,
    }
}

/// `b`, of ASCII, as a label writes it: a control character by its escape.
fn character(b: u8) -> String {
    match b {
        b'\n' => "\\n".to_owned(),
        b'\r' => "\\r".to_owned(),
        b'\t' => "\\t".to_owned(),
        0x20..=0x7E => char::from(b).to_string(),
        _ => format!("\\x{b:02x}"),
    }
}

impl Decoder for Uart {
    fn turn(&mut self, ex: &mut Exchange<'_>) -> Pause {
        if let Some(end) = self.line.eof {
            self.cut(end, END_CUT, Cut::RecordingEnd, &mut ex.out);
            if let Some(from) = self.line.lost.take()
                && from < end
            {
                ex.lost(from, end);
            }
            ex.finish(end);
            return Pause::Finished;
        }
        if let Some(w) = ex.reply() {
            for e in &w.events {
                match *e {
                    Observed::Start { port: LINE, level } => match level {
                        None => self.lose(w.from, &mut ex.out),
                        Some(level) if self.line.level.is_none() => self.know(w.from, level),
                        Some(_) => {}
                    },
                    Observed::Edge {
                        at,
                        port: LINE,
                        level,
                    } if self.line.lost.is_none() => self.edge(at, level, &mut ex.out),
                    Observed::Known {
                        at,
                        port: LINE,
                        level,
                    } => {
                        if let Some(from) = self.line.lost.take() {
                            if from < at {
                                ex.lost(from, at);
                            }
                            self.know(at, level);
                        }
                    }
                    Observed::Unknown { at, port: LINE } if w.end != Some(at) => {
                        self.lose(at, &mut ex.out);
                    }
                    _ => {}
                }
            }
            self.advance(w.end.unwrap_or(w.upto), &mut ex.out);
            ex.frontier(self.frontier(w.upto));
            self.line.next = w.upto;
            if w.end.is_some() {
                self.line.eof = w.end;
                return Pause::Work;
            }
        }
        ex.request(Request::Window {
            from: self.line.next,
            upto: self.line.next.saturating_add(self.window),
        });
        Pause::Input
    }

    fn save(&self) -> Option<Box<dyn Decoder>> {
        Some(Box::new(self.clone()))
    }

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        state::write(&self.line, out)
    }

    fn heap_bytes(&self) -> usize {
        self.plan.as_ref().map_or(0, |p| {
            crate::held::<Tick>(p.samples.capacity() + p.borders.capacity())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N81: Format = Format {
        data: 8,
        parity: None,
        msb_first: false,
        inverted: false,
    };

    /// 30 Mbaud at 100 MS/s, 10/3 ticks a bit: each middle and border rounded down from its own
    /// place, never from the one before it.
    #[test]
    fn a_frames_places_are_counted_from_its_start_in_exact_fractions() {
        let tick = TickLength {
            num: 1,
            den: 100_000_000,
        };
        let p = Plan::new(tick, 3_000_000_000, &N81, 0).unwrap();
        assert_eq!(p.samples, [1, 5, 8, 11, 15, 18, 21, 25, 28, 31]);
        assert_eq!(p.borders, [0, 3, 6, 10, 13, 16, 20, 23, 26, 30, 33]);
        assert_eq!(p.proof, 25, "7.5 bits");
        // A parity bit and 1.5 stop bits: the last sample is half a bit before the end.
        let f = Format {
            data: 5,
            parity: Some(Parity::Even),
            ..N81
        };
        let p = Plan::new(tick, 1_000_000_000, &f, 1).unwrap();
        assert_eq!(p.samples, [5, 15, 25, 35, 45, 55, 65, 75, 80]);
        assert_eq!(p.borders, [0, 10, 20, 30, 40, 50, 60, 70, 80, 85]);
        assert_eq!(p.proof, 55, "5.5 bits");
    }

    #[test]
    fn a_bit_of_any_length_keeps_its_places_in_range() {
        let longest = TickLength {
            num: 1,
            den: u64::MAX,
        };
        let p = Plan::new(longest, *BAUDS.start() as u64, &N81, 2).unwrap();
        assert!(p.borders.iter().chain(&p.samples).all(|&t| state::tick(t)));
        let shortest = TickLength {
            num: u64::MAX,
            den: 1,
        };
        let p = Plan::new(shortest, *BAUDS.end() as u64, &N81, 2).unwrap();
        assert_eq!((p.last_sample(), p.end()), (0, 0));
        let none = TickLength { num: 0, den: 1 };
        assert!(Plan::new(none, 11_520_000, &N81, 0).is_none());
    }

    /// 8N1 at 10 ticks a bit, idle since tick 100 and read to 1000.
    fn idle() -> Line {
        Line {
            next: 1000,
            eof: None,
            lost: None,
            level: Some(true),
            since: 100,
            seen: true,
            proven: true,
            frame: None,
            broken: false,
        }
    }

    fn restored(l: &Line) -> Result<Uart, StateError> {
        let mut bytes = vec![];
        assert!(state::write(l, &mut bytes));
        let tick = TickLength {
            num: 1,
            den: 1_000_000_000,
        };
        Uart::new(None, 64, Some(tick), 10_000_000_000, N81, 0).restored(&bytes)
    }

    /// A frame that began at 970 has its start bit and two data bits sampled by tick 1000, at 975,
    /// 985 and 995.
    #[test]
    fn a_state_is_held_to_what_its_steps_leave() {
        let framed = |sampled, bits| Line {
            since: 980,
            frame: Some(Frame {
                start: 970,
                sampled,
                bits,
            }),
            ..idle()
        };
        let broken = Line {
            level: Some(false),
            proven: false,
            broken: true,
            ..idle()
        };
        let lost = Line {
            lost: Some(900),
            level: None,
            proven: false,
            ..idle()
        };
        let ended = Line {
            eof: Some(990),
            ..framed(2, 0b10)
        };
        for l in [&idle(), &framed(3, 0b110), &broken, &lost, &ended] {
            restored(l).unwrap();
        }
        let bits = "a frame's bits other than those its input reaches";
        let low = "a break on a line that isn't low";
        let known = "a line both lost and known";
        let past = "a tick past what it has read";
        for (l, why) in [
            (framed(2, 0b10), bits),
            (framed(4, 0b110), bits),
            (framed(255, 0b110), bits),
            (framed(3, 0b1110), bits),
            (framed(3, 0b111), bits),
            (
                Line {
                    since: 960,
                    ..framed(3, 0b110)
                },
                "a frame on a line that isn't known",
            ),
            (
                Line {
                    level: None,
                    ..framed(3, 0b110)
                },
                "a frame on a line that isn't known",
            ),
            (
                Line {
                    level: Some(true),
                    ..broken.clone()
                },
                low,
            ),
            (
                Line {
                    proven: true,
                    ..broken.clone()
                },
                low,
            ),
            (
                Line {
                    broken: true,
                    level: Some(false),
                    proven: false,
                    ..framed(3, 0b110)
                },
                low,
            ),
            (
                Line {
                    level: Some(true),
                    ..lost.clone()
                },
                known,
            ),
            (
                Line {
                    proven: true,
                    ..lost.clone()
                },
                known,
            ),
            (
                Line {
                    since: 1001,
                    ..idle()
                },
                past,
            ),
            (
                Line {
                    eof: Some(1001),
                    ..idle()
                },
                past,
            ),
            (
                Line {
                    lost: Some(1001),
                    ..lost.clone()
                },
                past,
            ),
            (
                Line {
                    next: (1 << 60) + 1,
                    ..idle()
                },
                "a tick past its bound",
            ),
        ] {
            match restored(&l) {
                Ok(_) => panic!("restored, not {why}: {l:?}"),
                Err(e) => assert!(e.to_string().contains(why), "{e}, not {why}: {l:?}"),
            }
        }
    }
}
