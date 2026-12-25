//! Decoders loaded at run time, each from a WASM module that somebody else built.
//!
//! A module holds one or more decoders and runs them against the same contract as those built in.
//! The host gives it what a [`run`](crate::run) takes and checks what it answers, so a pass, a
//! window from a checkpoint and a live recording go on as they do for any other decoder. A module
//! imports nothing, so it can reach no file, clock or network, and it answers the same each time.
//!
//! This crate says what goes over the boundary and holds the module to it. Running WASM is the
//! program's to give ([`Module`]): a runtime natively, and the browser's own in a page.
//!
//! # The boundary
//!
//! A module exports its `memory` and three functions:
//!
//! | Export | What |
//! | --- | --- |
//! | `tickwave_abi_2()` | nothing: its name says which version of this boundary it was built for, [`ABI`] |
//! | `tickwave_room(len: i32) -> i32` | where the host may write `len` bytes, until it asks again |
//! | `tickwave_call(op: i32, len: i32) -> i64` | answers call `op` of the `len` bytes written there: where its answer is, in the low 32 bits, and how long, in the high |
//!
//! [`Op`] lists the calls. An instance serves one run, so one [`Op::Bind`]. Every number is
//! little-endian. The records are in `contract/flat.rs`, and a Rust decoder never sees them:
//! `export_decoders!` answers every call for it.

use crate::{
    Tick,
    contract::{
        Breach, Broke, Cut, Refusal, flat,
        run::{Answer, Batch, Input, ItemRun, Reads, Run, Stopped, WireRun},
    },
    host::{Bound, Factory, Made},
    output::CutBy,
    schema::{CONTRACT, Definition, SchemaError},
};
use std::{cell::RefCell, collections::HashSet, sync::Arc};

#[cfg(feature = "guest")]
#[doc(hidden)]
pub mod guest;

/// The version of the boundary: of the exports, the calls and their bytes. What a decoder may do
/// through them is the contract's ([`CONTRACT`]).
pub const ABI: u32 = 2;

/// A call that a module answers.
///
/// An answer that `Gives` begins with a [`REPLY`]-byte head, and then holds a batch. Any other
/// begins with a `u32`: 0, and what was asked for follows, or 1, and why not follows as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Op {
    /// Nothing to a JSON list of its decoders' definitions.
    Definitions = 0,
    /// Makes the instance's run: which decoder, its ports, runs of lines, settings and input, and
    /// where it begins. Why not is the decoder's own refusal of its input, for a reader to see.
    Bind = 1,
    /// `Run::begin`. Gives.
    Begin = 2,
    /// `WireRun::read`. Gives.
    Read = 3,
    /// Either run's `cut`. Gives.
    Cut = 4,
    /// `ItemRun::items`. Gives.
    Items = 5,
    /// Nothing to the state's bytes.
    Save = 6,
    /// A state's bytes to nothing.
    Load = 7,
    /// Nothing to its last words: what a panic said. It's asked after a call that failed.
    Said = 8,
}

/// How long the head of an answer that gives items is.
pub const REPLY: usize = 64;

/// The longest list of definitions a module gives.
const DEFINITIONS_AT_MOST: usize = 4 << 20;
/// The longest state it saves.
const STATE_AT_MOST: usize = 16 << 20;
/// The most of its last words that are passed on.
const SAID_AT_MOST: usize = 1024;

/// A module ready to run: compiled, and found to import nothing.
pub trait Module: Send + Sync {
    /// An instance with a memory of its own.
    fn instance(&self) -> Result<Box<dyn Instance>, Fault>;
}

pub trait Instance: Send {
    /// Has the module answer call `op` of `input`, and shows `answer` the bytes it gives. A call
    /// that runs too long is ended. After a fault, only [`Op::Said`] is asked of it.
    fn call(&mut self, op: Op, input: &[u8], answer: &mut dyn FnMut(&[u8])) -> Result<(), Fault>;
}

/// Why a call gave no answer.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    /// Its code did what none may: a panic, a read past its memory, a stack that ran out.
    #[error("{0}")]
    Failed(String),
    #[error("it ran for longer than a call may")]
    TooLong,
}

/// Why a module's decoders can't be loaded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    #[error("the module: {0}")]
    Fault(#[from] Fault),
    #[error("its list of decoders doesn't read: {0}")]
    Definitions(String),
    #[error("it holds no decoder")]
    Empty,
    #[error(
        "decoder {0:?}: one loaded at run time is named `<whose>/<decoder>`, in letters, digits, \
         `-`, `_` and `.`"
    )]
    Name(String),
    #[error("it holds two decoders {0}, of major version {1}")]
    Twice(String, u32),
    #[error("decoder {decoder} is built for contract {built}, not {CONTRACT}")]
    Contract { decoder: String, built: u32 },
    #[error("decoder {0}: a run of its lines isn't among its ports")]
    Lines(String),
    #[error("decoder {decoder}: {why}")]
    Schema { decoder: String, why: SchemaError },
}

/// What is told of the last words of a decoder that failed: its name, and what it said.
pub type Hear = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// The decoders `module` holds. `build` tells it from every other build, as a digest of its bytes
/// does: a decode record names it, so that one written by another build isn't taken for its own.
pub fn decoders(
    module: Arc<dyn Module>,
    build: &str,
    hear: Hear,
) -> Result<Vec<Factory>, LoadError> {
    let mut definitions = Err(LoadError::Empty);
    module
        .instance()?
        .call(Op::Definitions, &[], &mut |bytes| {
            definitions = match said(bytes) {
                Some(Ok(json)) if json.len() <= DEFINITIONS_AT_MOST => {
                    serde_json::from_slice::<Vec<Definition>>(json)
                        .map_err(|e| LoadError::Definitions(e.to_string()))
                }
                Some(Err(why)) => Err(LoadError::Definitions(why)),
                _ => Err(LoadError::Definitions("too long, or none".into())),
            };
        })?;
    let definitions = definitions?;
    if definitions.is_empty() {
        return Err(LoadError::Empty);
    }
    let mut names = HashSet::new();
    for d in &definitions {
        let decoder = || d.name.to_string();
        if !is_name(&d.name) {
            return Err(LoadError::Name(decoder()));
        }
        if !names.insert((&d.name, d.version)) {
            return Err(LoadError::Twice(decoder(), d.version));
        }
        let built = d.contract;
        if built != CONTRACT {
            let decoder = decoder();
            return Err(LoadError::Contract { decoder, built });
        }
        if d.lines.iter().any(|l| !l.is_among(d.ports.len())) {
            return Err(LoadError::Lines(decoder()));
        }
        d.check().map_err(|why| LoadError::Schema {
            decoder: decoder(),
            why,
        })?;
    }
    let factory = |(k, mut d): (u32, Definition)| {
        d.build = Some(build.to_owned().into());
        let (module, hear, name) = (Arc::clone(&module), Arc::clone(&hear), d.name.clone());
        let wire = d.wire_input();
        Factory::new(d, move |bound, from| {
            let hear = {
                let (hear, name) = (Arc::clone(&hear), name.clone());
                move |words: &str| hear(&name, words)
            };
            match Outside::new(&*module, k, bound, from, Box::new(hear)) {
                Ok(run) if wire == Some(bound.input()) => Made::Wire(Box::new(run)),
                Ok(run) => Made::Items(Box::new(run)),
                Err(why) => Made::Refused(why),
            }
        })
    };
    Ok((0..).zip(definitions).map(factory).collect())
}

/// Whether `name` says whose decoder it is. No decoder built in has such a name, so none is ever
/// taken for one.
fn is_name(name: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty() && (p.bytes()).all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    name.split_once('/')
        .is_some_and(|(whose, n)| part(whose) && part(n))
}

/// What an answer that gives no batch says: what was asked for, or why not. None where it's neither.
fn said(bytes: &[u8]) -> Option<Result<&[u8], String>> {
    let (tag, rest) = bytes.split_first_chunk()?;
    match u32::from_le_bytes(*tag) {
        0 => Some(Ok(rest)),
        1 => Some(Err(words(rest))),
        _ => None,
    }
}

fn words(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..bytes.len().min(SAID_AT_MOST)]).into_owned()
}

/// Why a decoder refused its input, on one line and with nothing that a terminal would act on.
fn refusal(why: &str) -> Refusal {
    let why = why.replace(char::is_control, " ");
    match why.trim() {
        "" => "its module can't read this input as it's bound".into(),
        why => why.into(),
    }
}

/// The head of an answer that gives a batch.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Head {
    /// 0 for more, 1 for a cut, 2 for full and 3 for a rule broken.
    pub stop: u32,
    pub framed: bool,
    pub taken: u64,
    /// How far a read came, or where a rule was broken.
    pub at: Tick,
    pub lets_go: Option<u64>,
    /// A read's floor, or where the earliest item a stacked run holds back may start: `Tick::MAX`
    /// for none.
    pub floor: Tick,
    pub from: Tick,
    /// A cut read's `clear`, or where what a decoder made nothing of began.
    pub clear: Option<Tick>,
    pub breach: u32,
}

const MORE: u32 = 0;
const CUT: u32 = 1;
const FULL: u32 = 2;
const BROKE: u32 = 3;

impl Head {
    #[cfg(feature = "guest")]
    pub fn put(&self, out: &mut Vec<u8>) {
        let flags = u32::from(self.framed)
            | u32::from(self.lets_go.is_some()) << 1
            | u32::from(self.clear.is_some()) << 2;
        out.extend_from_slice(&self.stop.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&self.taken.to_le_bytes());
        out.extend_from_slice(&self.at.to_le_bytes());
        out.extend_from_slice(&self.lets_go.unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&self.floor.to_le_bytes());
        out.extend_from_slice(&self.from.to_le_bytes());
        out.extend_from_slice(&self.clear.unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&u64::from(self.breach).to_le_bytes());
    }

    fn get(from: &mut flat::From<'_>) -> Option<Self> {
        let (stop, flags) = (from.u32()?, from.u32()?);
        let (taken, at, lets_go) = (from.u64()?, from.i64()?, from.u64()?);
        let (floor, begins, clear) = (from.i64()?, from.i64()?, from.i64()?);
        Some(Self {
            stop,
            framed: flags & 1 != 0,
            taken,
            at,
            lets_go: (flags & 2 != 0).then_some(lets_go),
            floor,
            from: begins,
            clear: (flags & 4 != 0).then_some(clear),
            breach: from.u64()?.try_into().ok()?,
        })
    }
}

/// The rules a module can say it broke, by their number less 1.
const BREACHES: [Breach; 8] = [
    Breach::Still,
    Breach::Late,
    Breach::Back,
    Breach::Astray,
    Breach::Kept,
    Breach::TooMuch,
    Breach::Lied,
    Breach::Undeclared,
];

#[cfg(feature = "guest")]
pub(crate) fn breach_number(why: Breach) -> u32 {
    let k = BREACHES.iter().position(|b| *b == why);
    k.map_or(0, |k| k as u32 + 1)
}

/// A run in an instance of its own.
struct Outside {
    /// The instance, until it fails.
    inner: RefCell<Inner>,
    /// Where an item still to come may start, as it was last told.
    floor: Tick,
    /// What a stacked run holds back.
    held: Tick,
    /// Bytes to give, their room kept between calls.
    given: Vec<u8>,
    chosen: flat::Chosen,
    /// What the instance was last told that its input reads.
    told: Option<Vec<Reads>>,
}

struct Inner {
    instance: Result<Box<dyn Instance>, Breach>,
    hear: Box<dyn Fn(&str) + Send>,
}

impl Inner {
    /// Asks `op` of the instance. One that fails is asked nothing more but its last words.
    fn ask(&mut self, op: Op, input: &[u8], answer: &mut dyn FnMut(&[u8])) -> Result<(), Breach> {
        let instance = self.instance.as_mut().map_err(|why| why.clone())?;
        let Err(fault) = instance.call(op, input, answer) else {
            return Ok(());
        };
        let mut last = String::new();
        let mut keep = |b: &[u8]| {
            if let Some(Ok(b)) = said(b) {
                last = words(b);
            }
        };
        let why = match fault {
            Fault::TooLong => Breach::TooLong,
            Fault::Failed(_) => Breach::Failed,
        };
        // Its words may be none, or fail in turn.
        let _ = instance.call(Op::Said, &[], &mut keep);
        match last.is_empty() {
            true => (self.hear)(&fault.to_string()),
            false => (self.hear)(&last),
        }
        self.instance = Err(why.clone());
        Err(why)
    }

    /// Asks `op`, whose answer is what was asked for or why not.
    fn ask_plain(&mut self, op: Op, input: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
        let mut told = Err(Breach::Garbled.to_string());
        self.ask(op, input, &mut |bytes| match said(bytes) {
            Some(Ok(b)) if b.len() <= STATE_AT_MOST => {
                out.extend_from_slice(b);
                told = Ok(());
            }
            Some(Err(why)) => told = Err(why),
            _ => {}
        })
        .map_err(|why| why.to_string())?;
        told
    }
}

impl Outside {
    fn new(
        module: &dyn Module,
        decoder: u32,
        bound: &Bound,
        from: Option<Tick>,
        hear: Box<dyn Fn(&str) + Send>,
    ) -> Result<Self, Refusal> {
        let instance = module.instance().map_err(|fault| {
            hear(&fault.to_string());
            Breach::Failed
        });
        let mut inner = Inner { instance, hear };
        let mut given = vec![];
        bound.put(decoder, from, &mut given);
        if let Err(why) = inner.ask_plain(Op::Bind, &given, &mut vec![])
            && inner.instance.is_ok()
        {
            return Err(refusal(&why));
        }
        Ok(Self {
            inner: RefCell::new(inner),
            floor: Tick::MIN,
            held: Tick::MAX,
            given,
            chosen: flat::Chosen::default(),
            told: None,
        })
    }

    /// Asks `op` of what `given` holds. What it gives is left in `out`, and none of it starts
    /// before `floor`. Where the instance broke a rule, what it gave before is there with it.
    fn gives(&mut self, op: Op, floor: Tick, out: &mut Batch) -> Result<Head, Breach> {
        let mut head = None;
        let asked = self.inner.get_mut().ask(op, &self.given, &mut |bytes| {
            let mut from = flat::From(bytes);
            head = Head::get(&mut from).filter(|_| flat::get_batch(&mut from, out).is_some());
        });
        let refused = |out: &mut Batch, why| {
            out.clear();
            Err(why)
        };
        if let Err(why) = asked {
            return refused(out, why);
        }
        let Some(head) = head else {
            return refused(out, Breach::Garbled);
        };
        if !flat::starts_from(out, floor) {
            return refused(out, Breach::Late);
        }
        Ok(head)
    }

    /// As `gives`, for a call that ends in one of two ways.
    fn told(&mut self, op: Op, at: Tick, floor: Tick, out: &mut Batch) -> Result<Head, Broke> {
        let head = (self.gives(op, floor, out)).map_err(|why| Broke { at, why })?;
        self.held = head.floor;
        match head.stop {
            BROKE => Err(broke(&head)),
            _ => Ok(head),
        }
    }

    fn put(&mut self, numbers: &[i64]) {
        self.given.clear();
        for n in numbers {
            self.given.extend_from_slice(&n.to_le_bytes());
        }
    }
}

fn broke(head: &Head) -> Broke {
    let k = (head.breach as usize).wrapping_sub(1);
    Broke {
        at: head.at,
        why: BREACHES.get(k).cloned().unwrap_or(Breach::Garbled),
    }
}

impl Run for Outside {
    fn begin(&mut self, at: Tick, out: &mut Batch) -> Result<(), Broke> {
        self.put(&[at]);
        let floor = at.min(self.held);
        self.told(Op::Begin, at, floor, out).map(drop)
    }

    fn save(&self, out: &mut Vec<u8>) -> Result<(), String> {
        self.inner.borrow_mut().ask_plain(Op::Save, &[], out)
    }

    fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
        let mut held = vec![];
        let inner = self.inner.get_mut();
        inner.ask_plain(Op::Load, bytes, &mut held)?;
        let held = held.first_chunk().ok_or("its module's answer is none")?;
        (self.floor, self.held) = (Tick::MIN, Tick::from_le_bytes(*held));
        Ok(())
    }
}

impl WireRun for Outside {
    fn read(&mut self, input: &Input<'_>, out: &mut Batch) -> Answer {
        self.given.clear();
        flat::put_input(input, flat::room_of(out), &mut self.given);
        let at = input.at();
        let head = self.gives(Op::Read, self.floor, out);
        let head = head.and_then(|h| match h.stop {
            MORE | CUT | FULL | BROKE => Ok(h),
            _ => Err(Breach::Garbled),
        });
        let h = match head {
            Ok(h) => h,
            Err(why) => {
                out.clear();
                return Answer {
                    taken: 0,
                    at,
                    framed: false,
                    lets_go: None,
                    floor: at,
                    stop: Stopped::Broke(Broke { at, why }),
                };
            }
        };
        // A count too large for the host is past the edges too, which the feed refuses.
        let count = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
        self.floor = self.floor.max(h.floor);
        Answer {
            taken: count(h.taken),
            at: h.at,
            framed: h.framed,
            lets_go: h.lets_go.map(count),
            floor: h.floor,
            stop: match h.stop {
                MORE => Stopped::More,
                FULL => Stopped::Full,
                CUT => Stopped::Cut {
                    from: h.from,
                    clear: h.clear.unwrap_or(h.from),
                },
                _ => Stopped::Broke(broke(&Head { at: h.from, ..h })),
            },
        }
    }

    fn cut(&mut self, cut: Cut, from: Tick, out: &mut Batch) -> Result<Option<Tick>, Broke> {
        self.put(&[cut.at, cut_number(cut.by), from]);
        let head = self.told(Op::Cut, cut.at, self.floor, out)?;
        Ok(head.clear)
    }
}

fn cut_number(by: CutBy) -> i64 {
    flat::put_cut(Some(by)).into()
}

impl ItemRun for Outside {
    fn items(
        &mut self,
        reads: &[Reads],
        of: &Batch,
        from: usize,
        out: &mut Batch,
    ) -> Result<usize, Broke> {
        let starts = self.chosen.pick(reads, of, from);
        if self.chosen.is_empty() {
            return Ok(of.items.len());
        }
        self.given.clear();
        self.given
            .extend_from_slice(&(flat::room_of(out) as u32).to_le_bytes());
        // What an analysis reads never changes, so an instance hears it once.
        let news = self.told.as_deref() != Some(reads);
        self.given.extend_from_slice(&u32::from(news).to_le_bytes());
        if news {
            flat::put_reads(reads, &mut self.given);
        }
        self.chosen.put(&mut self.given);
        let at = of.items[from].given;
        let head = self.told(Op::Items, at, self.held.min(starts), out)?;
        if news {
            self.told = Some(reads.to_vec());
        }
        let came = self.chosen.came_to(head.taken, of.items.len());
        came.ok_or(Broke {
            at,
            why: Breach::Lied,
        })
    }

    fn cut(&mut self, cut: Cut, clear: Tick, out: &mut Batch) -> Result<(), Broke> {
        self.put(&[cut.at, cut_number(cut.by), clear]);
        let floor = self.held.min(clear);
        self.told(Op::Cut, cut.at, floor, out).map(drop)
    }

    fn holds(&self) -> Option<Tick> {
        (self.held < Tick::MAX).then_some(self.held)
    }
}
