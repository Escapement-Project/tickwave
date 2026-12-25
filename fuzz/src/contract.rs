//! The host facing decoders that do anything its cursor and its output let them: each
//! plays a program of what to look for in a frame and what to make of it. Nothing may panic. What
//! they give is the same however their input is cut into reads and wherever they go on from a
//! checkpoint, in a pass and in a window. So it is while the host keeps checkpoints, derives and
//! retires windows, seeks and replaces the pass, and it stays inside its bounds. And a checkpoint
//! with bytes changed is refused or gone on from.

use crate::wires::{self, LineIn, Wires};
use arbitrary::{Arbitrary, Result, Unstructured};
use escapement_tickwave_decode::{
    AnalysisId, Bound, Cause, Cut, CutBy, Definition, Draft, Edge, EdgeDecoder, Element,
    ElementType, Factory, FieldId, FieldType, Got, Host, HostOptions, Id, InputSpec, Keeping,
    KindDecl, KindId, LinkDecl, LinkId, LinkTo, Mode, Need, Out, PULSE_AT_LEAST, Raw, Reason, Ref,
    Refusal, Role, Schema, SeqId, Setting, Source, SourceError, Span, StackedDecoder, Status, Stop,
    Tick, TickLength, Time, UpstreamDecl, Val, Window, WindowId, Wire, WireDecoder, field, name,
    seq,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::sync::Arc;

/// A byte from here on asks for what breaks a rule. Below it a player keeps to the contract, as far
/// as it knows it, so that most programs are played to the input's end.
const ODD: u8 = 250;

/// From here to `ODD`, an item starts where what its decoder holds does.
const HELD: u8 = 200;

/// One of `n`, or now and then none of them.
fn below(v: u8, n: u16) -> u16 {
    match v {
        ODD.. => 9,
        _ => u16::from(v) % n,
    }
}

/// `by` ticks on from `at`, or now and then before it.
fn near(at: Tick, by: u8) -> Tick {
    match by {
        ODD.. => at - Tick::from(by - ODD + 1),
        _ => at + Tick::from(by % 16),
    }
}

/// At most `N` of them, their number read first: a derived list ends at its first even byte.
fn some<'a, T: Arbitrary<'a>, const N: usize>(u: &mut Unstructured<'a>) -> Result<Vec<T>> {
    let n = u.int_in_range(0..=N)?;
    (0..n).map(|_| u.arbitrary()).collect()
}

fn lines(u: &mut Unstructured<'_>) -> Result<Vec<LineIn>> {
    let line = |_| {
        Ok(LineIn {
            initial: u.arbitrary()?,
            steps: some::<_, 120>(u)?,
            gaps: some::<_, 3>(u)?,
        })
    };
    (0..3).map(line).collect()
}

/// Something a read asks of the wire. A tick is an offset from the last edge it was given.
#[derive(Arbitrary, Clone, Debug)]
pub enum Look {
    Next,
    Peek,
    Turn(u8, bool),
    Find(u8),
    LevelAt(u8, u8),
    ChangeBefore(u8, u8),
    High(u8),
    Since(u8),
    Before(u8),
}

/// A value a field is given, of any type.
#[derive(Arbitrary, Clone, Debug)]
pub enum Given {
    Phase,
    Bool(bool),
    Name(u8),
    Text(String),
    Bits(Vec<u8>, u8),
    Unknown(u8, Option<u8>),
}

/// How an item ends, at a tick or left open.
#[derive(Arbitrary, Clone, Debug)]
pub enum Ends {
    Open(u8),
    At(u8),
    Incomplete(u8, u8),
    Cut(u8),
}

#[derive(Arbitrary, Clone, Debug)]
pub struct FieldIn {
    pub field: u8,
    /// Where odd, what it's given, of any type. Otherwise all that the frame was told, as far as the
    /// field's type holds it: what shows that two reads were told different things.
    pub odd: u8,
    pub value: Given,
    pub over: Option<(u8, u8)>,
    pub driver: Option<u8>,
}

/// What a decoder puts in an item, each tick from where the item starts.
#[derive(Arbitrary, Clone, Debug)]
pub struct Holds {
    #[arbitrary(with = some::<_, 4>)]
    pub fields: Vec<FieldIn>,
    pub elements: Option<(u8, u8)>,
    #[arbitrary(with = some::<_, 2>)]
    pub links: Vec<(u8, u8)>,
    pub ends: Ends,
}

/// Something a decoder emits, about the frame's tick.
#[derive(Arbitrary, Clone, Debug)]
pub enum Act {
    Give {
        kind: u8,
        start: u8,
        anchor: u8,
        /// One of those it left open.
        within: Option<u8>,
        holds: Holds,
        /// A part built inside it.
        part: Option<Holds>,
    },
    /// Goes on with one it left open.
    Again { which: u8, holds: Holds },
}

#[derive(Arbitrary, Clone, Debug)]
pub struct Frame {
    /// Each with whether the read goes on where it finds nothing.
    #[arbitrary(with = some::<_, 5>)]
    pub looks: Vec<(Look, bool)>,
    /// Where odd, it may take no input.
    pub still: u8,
    #[arbitrary(with = some::<_, 3>)]
    pub acts: Vec<Act>,
}

#[derive(Arbitrary, Clone, Debug, Default)]
pub struct Program {
    /// What each frame does, over and over.
    #[arbitrary(with = some::<_, 6>)]
    pub frames: Vec<Frame>,
    #[arbitrary(with = some::<_, 2>)]
    pub cut: Vec<Act>,
    /// How many edges a decoder given them holds on to one.
    pub holds: u8,
}

/// What the host is asked between its steps.
#[derive(Arbitrary, Clone, Debug)]
pub enum Control {
    Step(u8),
    /// Checkpoints so many ticks apart.
    Keep(u8),
    Derive(u16, u8),
    Retire(u8),
    Seek(u16),
    /// The pass from its start again, or from a tick on.
    Replace(Option<u16>),
}

#[derive(Arbitrary, Debug)]
pub struct Case {
    pub wire: Program,
    /// Whether that's given its edges.
    pub edges: bool,
    /// Another stacked on it, which follows the items or has them whole.
    pub stacked: Option<(bool, Program)>,
    /// The most ticks with edges in a read, for each read in turn.
    #[arbitrary(with = some::<_, 8>)]
    pub reads: Vec<u8>,
    /// The steps between two checkpoints.
    pub every: u8,
    /// Where a window starts, among the ticks that have edges, and how long it is.
    pub window: (u16, u8),
    /// Bytes of a checkpoint to change: the analysis, the byte and what to flip in it.
    #[arbitrary(with = some::<_, 4>)]
    pub flips: Vec<(bool, u16, u8)>,
    #[arbitrary(with = lines)]
    pub lines: Vec<LineIn>,
    pub end: u16,
    #[arbitrary(with = some::<_, 12>)]
    pub control: Vec<Control>,
    /// How many ids and losses a run may hold, where that's fewer than the host's own bound.
    pub few: Option<u8>,
    /// Pulses of fewer ticks than this are ignored.
    pub least: u8,
}

thread_local! {
    /// The wire decoder's program and the stacked one's, for `bind`.
    static PROGRAMS: RefCell<[Arc<Program>; 2]> = RefCell::default();
}

fn program(which: usize) -> Arc<Program> {
    PROGRAMS.with_borrow(|p| p[which].clone())
}

#[derive(Serialize, Deserialize)]
struct Playing {
    frame: u32,
    seen: Raw,
    open: Vec<Left>,
    held: Option<(Tick, u8)>,
    /// What it held before the call it's in, where an item may still start.
    from: Option<Tick>,
}

/// An item it left open, and what that holds so far.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Left {
    id: Id,
    parent: Option<Id>,
    fields: u32,
    links: u32,
    last: Tick,
}

/// The most items its schema lets it leave open.
const OPEN: usize = 4;

fn mix(sum: &mut u64, v: u64) {
    *sum = (sum.rotate_left(5) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
}

impl Playing {
    fn new(from: Option<Tick>) -> Self {
        Self {
            frame: 0,
            seen: Raw(from.unwrap_or(-1) as u64),
            open: vec![],
            held: None,
            from: None,
        }
    }

    /// Lets go of what it holds after `holds` more, and takes hold of `at`.
    fn hold(&mut self, at: Tick, holds: u8) {
        self.from = self.held.map(|h| h.0);
        self.held = match self.held {
            Some((at, left)) if left > 0 => Some((at, left - 1)),
            _ => Some((at, holds)).filter(|h| h.1 > 0),
        };
    }

    fn at<'p>(&self, p: &'p Program) -> Option<&'p Frame> {
        p.frames.get(self.frame as usize % p.frames.len().max(1))
    }

    /// One it left open that may hold a part, or now and then any.
    fn holder(&self, which: u8) -> Option<Id> {
        let may = |l: &&Left| which >= ODD || l.id.kind.0 == 0;
        let n = self.open.iter().filter(may).count();
        let l = self
            .open
            .iter()
            .filter(may)
            .nth(usize::from(which) % n.max(1));
        l.map(|l| l.id)
    }

    fn plays(&mut self, acts: &[Act], at: Tick, out: &mut Out<'_>) {
        for act in acts {
            match act {
                Act::Give {
                    kind,
                    start,
                    anchor,
                    within,
                    holds,
                    part,
                } => {
                    let start = match (*start, self.from) {
                        (HELD..ODD, Some(from)) => from,
                        _ => near(at, *start),
                    };
                    let part_kind = below(*kind, 2) == 1;
                    let kind = KindId(below(*kind, 2));
                    let mut item = out.anchored(kind, start, near(start, *anchor));
                    let parent =
                        within.and_then(|k| self.holder(k).filter(|_| part_kind || k >= ODD));
                    if let Some(p) = parent {
                        item = item.within(p);
                    }
                    let id = item.id();
                    let new = |id, parent| Left {
                        id,
                        parent,
                        fields: 0,
                        links: 0,
                        last: start,
                    };
                    let mut left = new(id, parent);
                    if let Some(part) = part.as_ref().filter(|_| !part_kind) {
                        let child = item.child(KindId(1), start);
                        let made = new(child.id(), Some(id));
                        left.last = self.fills(child, part, start, made);
                    }
                    self.fills(item, holds, start, left);
                }
                Act::Again { which, holds } => {
                    let k = usize::from(*which) % self.open.len().max(1);
                    if k < self.open.len() {
                        let left = self.open.remove(k);
                        self.fills(out.again(left.id), holds, at, left);
                    }
                }
            }
        }
    }

    /// Puts `holds` in `item`, which holds `left`. Where the last of it ends.
    fn fills(&mut self, mut item: Draft<'_>, holds: &Holds, from: Tick, mut left: Left) -> Tick {
        let id = left.id;
        // A part has one field and no more.
        let (fields, seqs) = if id.kind.0 == 0 { (6, 2) } else { (1, 0) };
        for f in &holds.fields {
            let field = below(f.field, fields);
            if f.field < ODD && left.fields >> field & 1 == 1 {
                continue;
            }
            left.fields |= 1 << field;
            let seen = self.seen.0;
            let value = match (f.odd, &f.value) {
                (..ODD, _) => match field {
                    0 => Val::Word(seen & 0xff),
                    1 => Val::Name((seen & 1) as u16),
                    2 => Val::Bool(seen & 1 == 1),
                    _ => Val::Unknown(Reason(0), None),
                },
                (_, Given::Phase) => Val::Phase,
                (_, Given::Bool(b)) => Val::Bool(*b),
                (_, Given::Name(n)) => Val::Name(below(*n, 2)),
                (_, Given::Text(t)) => Val::Text(t),
                (_, Given::Bits(bytes, bits)) => {
                    // The bits lie within the bytes, as whoever gives them owes.
                    let most = u32::try_from(bytes.len() * 8).unwrap_or(u32::MAX);
                    Val::Bits(bytes, u32::from(*bits).min(most))
                }
                (_, Given::Unknown(why, needs)) => {
                    Val::Unknown(Reason(below(*why, 1)), needs.map(|n| Need(below(n, 1))))
                }
            };
            let field = FieldId(field);
            let Some((at, len)) = f.over else {
                item.set(field, value);
                continue;
            };
            let start = near(from, at);
            let span = Span {
                start,
                end: start + Tick::from(len % 32),
            };
            left.last = left.last.max(span.end);
            match f.driver {
                Some(d) => item.driven(field, value, span, Role(below(d, 2))),
                None => item.part(field, value, span),
            };
        }
        if let Some((seq, n)) = holds.elements.filter(|&(seq, _)| seqs > 0 || seq >= ODD) {
            let element = |k: Tick| Element {
                at: from + k,
                cell: Span {
                    start: from + k,
                    end: from + k + 1,
                },
                value: (k % 2) as u8,
            };
            item.elements(
                SeqId(below(seq, seqs.max(1))),
                (0..Tick::from(n)).map(element),
            );
            left.last = left.last.max(from + Tick::from(n));
        }
        for &(link, to) in holds.links.iter().filter(|l| seqs > 0 || l.0 >= ODD) {
            if link < ODD && left.links >= 16 {
                break;
            }
            left.links += 1;
            let to = self.holder(to).unwrap_or(id);
            item.link(LinkId(below(link, 1)), Ref::Own(to));
        }
        // What holds an open part can't close, and only so many may stay open.
        let held = self.open.iter().any(|l| l.parent == Some(id));
        let room = self.open.len() < OPEN;
        if held || matches!(holds.ends, Ends::Open(odd) if room || odd >= ODD) {
            drop(item);
            self.open.push(left);
            return left.last;
        }
        let (t, status, cut) = match holds.ends {
            Ends::Open(t) | Ends::At(t) => (t, Status::Complete, None),
            Ends::Incomplete(t, why) => (t, Status::Incomplete(Cause(below(why, 2))), None),
            Ends::Cut(t) => (t, Status::Complete, Some(CutBy::Gap)),
        };
        let end = near(left.last, t);
        if let Some(l) = self.open.iter_mut().find(|l| left.parent == Some(l.id)) {
            l.last = l.last.max(end);
        }
        item.end(end, status, cut);
        end
    }
}

/// What a read was told, and the last edge it was given.
struct Told {
    seen: u64,
    at: Option<Tick>,
}

impl Told {
    fn edge(&mut self, e: &Edge) {
        self.at = Some(e.at);
        mix(&mut self.seen, e.at as u64);
        for line in 0..4 {
            let of = [e.changed(line), e.before(line), e.after(line)];
            mix(
                &mut self.seen,
                of.iter().fold(0, |v, &b| v << 1 | u64::from(b)),
            );
        }
    }

    fn look(&mut self, look: &Look, wire: &mut Wire<'_>) -> Result<(), Stop> {
        let line = |line: u8| below(line, 3) as u8;
        match *look {
            Look::Next => self.edge(&wire.next()?),
            Look::Peek => self.edge(&wire.peek()?),
            Look::Turn(l, level) => self.edge(&wire.turn(line(l), level)?),
            Look::Find(l) => {
                self.edge(&wire.find(|e| e.rose(line(l)) || e.changed(line(l.wrapping_add(1))))?);
            }
            Look::LevelAt(l, by) => {
                if let Some(at) = self.at {
                    let high = wire.level_at(line(l), near(at, by))?;
                    mix(&mut self.seen, u64::from(high));
                }
            }
            Look::ChangeBefore(l, by) => {
                let Some(at) = self.at else { return Ok(()) };
                match wire.change_before(line(l), near(at, by))? {
                    Some(e) => self.edge(&e),
                    None => mix(&mut self.seen, 2),
                }
            }
            Look::High(l) => mix(&mut self.seen, u64::from(wire.high(line(l)))),
            Look::Since(l) => mix(&mut self.seen, wire.since(line(l)) as u64),
            Look::Before(l) => mix(&mut self.seen, wire.held_from(line(l)) as u64),
        }
        Ok(())
    }
}

struct ByFrames(Arc<Program>);

impl WireDecoder for ByFrames {
    type State = Playing;
    type Frame<'a> = Told;

    fn definition() -> Definition {
        definition("wire", 4).with_ports(["a", "b", "c"])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self(program(0)))
    }

    fn start(&self, from: Option<Tick>) -> Playing {
        Playing::new(from)
    }

    fn read(&self, state: &Playing, wire: &mut Wire<'_>) -> Result<Told, Stop> {
        let mut told = Told {
            seen: state.seen.0,
            at: None,
        };
        let looks = state.at(&self.0).map_or(&[][..], |f| &f.looks);
        for (look, goes_on) in looks {
            if let Err(stop) = told.look(look, wire) {
                if !goes_on {
                    return Err(stop);
                }
                let cut = stop.cut().map_or(-1, |cut| cut.at);
                mix(&mut told.seen, cut as u64);
            }
        }
        if wire.passed().is_empty() && state.at(&self.0).is_none_or(|f| f.still < ODD) {
            told.edge(&wire.next()?);
        }
        Ok(told)
    }

    fn take(&self, state: &mut Playing, told: Told, out: &mut Out<'_>) {
        state.seen = Raw(told.seen);
        if let (Some(at), Some(f)) = (told.at, state.at(&self.0)) {
            state.plays(&f.acts, at, out);
        }
        state.frame = state.frame.wrapping_add(1);
    }

    fn cut(&self, state: &mut Playing, cut: Cut, out: &mut Out<'_>) {
        state.plays(&self.0.cut, cut.at, out);
        state.open.clear();
    }
}

struct ByEdges(Arc<Program>);

impl EdgeDecoder for ByEdges {
    type State = Playing;

    fn definition() -> Definition {
        ByFrames::definition()
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self(program(0)))
    }

    fn start(&self, from: Option<Tick>) -> Playing {
        Playing::new(from)
    }

    fn edge(&self, state: &mut Playing, edge: &Edge, out: &mut Out<'_>) {
        let mut told = Told {
            seen: state.seen.0,
            at: None,
        };
        told.edge(edge);
        state.seen = Raw(told.seen);
        state.hold(edge.at, self.0.holds);
        if let Some(f) = state.at(&self.0) {
            state.plays(&f.acts, edge.at, out);
        }
        state.frame = state.frame.wrapping_add(1);
    }

    fn cut(&self, state: &mut Playing, cut: Cut, out: &mut Out<'_>) -> Option<Tick> {
        state.from = state.held.map(|h| h.0);
        state.plays(&self.0.cut, cut.at, out);
        state.open.clear();
        state.held.take().map(|h| h.0)
    }

    fn holds(&self, state: &Playing) -> Option<Tick> {
        state.held.map(|h| h.0)
    }
}

struct OnItems(Arc<Program>);

impl StackedDecoder for OnItems {
    type State = Playing;

    fn definition() -> Definition {
        definition("stacked", 4)
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self(program(1)))
    }

    fn start(&self, from: Option<Tick>) -> Playing {
        Playing::new(from)
    }

    fn take(&self, state: &mut Playing, got: &Got<'_>, out: &mut Out<'_>) {
        let seen = &mut state.seen.0;
        let id = got.id();
        for v in [
            id.anchor,
            id.disc.into(),
            got.start(),
            got.end().unwrap_or(-1),
        ] {
            mix(seen, v as u64);
        }
        for f in 0..3 {
            let v = (got.word(f)).or_else(|| got.name(f).map(u64::from));
            mix(seen, v.unwrap_or(1 << 60));
            mix(seen, got.span(f).map_or(-1, |s| s.start) as u64);
        }
        let elements = got.elements(0).chain(got.elements(1));
        elements.for_each(|e| mix(seen, e.at as u64 ^ u64::from(e.value) << 62));
        mix(seen, got.links().count() as u64);
        state.hold(got.start(), self.0.holds);
        if let Some(f) = state.at(&self.0) {
            state.plays(&f.acts, got.start(), out);
        }
        state.frame = state.frame.wrapping_add(1);
    }

    fn cut(&self, state: &mut Playing, cut: Cut, clear: Tick, out: &mut Out<'_>) {
        mix(&mut state.seen.0, clear as u64);
        state.from = state.held.take().map(|h| h.0);
        state.plays(&self.0.cut, cut.at, out);
        state.open.clear();
    }

    fn holds(&self, state: &Playing) -> Option<Tick> {
        state.held.map(|h| h.0)
    }
}

/// Two kinds, the second a part of the first, with a field and an element of every type.
fn definition(name_: &'static str, open: usize) -> Definition {
    let schema = Schema::new(vec![
        KindDecl::new("a")
            .with_lanes(2)
            .with_fields(vec![
                field("w", FieldType::Word { bits: 8 }),
                field("n", FieldType::Name(vec![name("x"), name("y")])),
                field("b", FieldType::Bool),
                field("s", FieldType::Bits { max: 16 }),
                field("t", FieldType::Text { max: 8 }),
                field("p", FieldType::Phase),
            ])
            .with_sequences(vec![
                seq("bits", ElementType::Bit),
                seq("names", ElementType::Name(vec![name("u"), name("v")])),
            ])
            .with_links(vec![LinkDecl::new("next", vec![LinkTo::Own(name("a"))])]),
        KindDecl::new("b")
            .with_parents(["a"])
            .with_row(1)
            .with_fields(vec![field("w", FieldType::Word { bits: 8 })]),
    ])
    .with_roles(["probe", "target"])
    .with_reasons(["a reason"])
    .with_needs(["a need"])
    .with_causes(["a cause", "another"])
    .with_open_at_most(open);
    Definition::new(name_, 1, schema).with_versions(1, 1)
}

/// The wires, each read cut to as many ticks as its turn says.
#[derive(Clone)]
struct Cuts {
    inner: Wires,
    reads: Vec<u8>,
    next: usize,
}

impl Source for Cuts {
    fn window(
        &mut self,
        from: Tick,
        upto: Tick,
        most: usize,
        w: &mut Window,
    ) -> Result<(), SourceError> {
        let cut = self.reads.get(self.next % self.reads.len().max(1));
        self.next += 1;
        let most = match cut {
            Some(&n) if n < ODD => most.min(usize::from(n % 16) + 1),
            _ => most,
        };
        self.inner.window(from, upto, most, w)
    }

    fn binding(&self) -> escapement_tickwave_decode::Binding {
        self.inner.binding()
    }

    fn ports(&self) -> Vec<bool> {
        self.inner.ports()
    }

    fn tick(&self) -> Option<TickLength> {
        self.inner.tick()
    }

    fn fork(&self) -> Option<Box<dyn Source>> {
        Some(Box::new(self.clone()))
    }
}

fn all() -> Vec<Span> {
    vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }]
}

/// A host of the case's decoders, its input read `reads` at a time.
fn host(case: &Case, reads: &[u8], keep: &[Span], options: HostOptions) -> (Host, Vec<AnalysisId>) {
    let source = Cuts {
        inner: wires::source(&case.lines, case.end),
        reads: reads.to_vec(),
        next: 0,
    };
    let mut h = Host::new(options);
    let input = InputSpec::Wire {
        source: Box::new(source),
        local: None,
    };
    let makes = match case.edges {
        true => Factory::edges::<ByEdges>(),
        false => Factory::frames::<ByFrames>(),
    };
    let least = Setting::Time(Time::ns(case.least.into()));
    let settings = [(PULSE_AT_LEAST, least)];
    let wire = h.add(name("wire"), makes, input, &settings, keep.to_vec());
    let wire = wire.expect("it binds");
    let mut ids = vec![wire];
    if let Some((follows, _)) = &case.stacked {
        let input = match follows {
            true => UpstreamDecl::new("in", Mode::Parts).with_sequences(["bits", "names"]),
            false => UpstreamDecl::new("in", Mode::Whole),
        };
        let input = input
            .with_kinds(["a", "b"])
            .with_fields("a", ["w", "n", "b"]);
        let def = OnItems::definition().with_inputs([input]);
        let makes = Factory::items::<OnItems>();
        let factory = Factory::by_input(def, move |_| makes.clone());
        let on = InputSpec::Upstream(wire);
        let a = h.add(name("stacked"), factory, on, &[], keep.to_vec());
        let a = a.expect("it binds");
        ids.push(a);
    }
    (h, ids)
}

fn items(h: &Host, a: AnalysisId) -> Vec<String> {
    h.store(a)
        .items()
        .values()
        .map(|i| format!("{i:?}"))
        .collect()
}

/// All that a run came to.
pub(crate) fn came_to(h: &Host, a: AnalysisId) -> impl PartialEq + std::fmt::Debug + use<> {
    let (left, total) = h.left_open(a);
    let left = (left.to_vec(), total);
    let stopped = h.stopped(a).cloned();
    (
        items(h, a),
        h.lost(a).to_vec(),
        stopped,
        left,
        h.finished(a),
    )
}

/// What a case reached.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reached {
    pub items: usize,
    pub finished: usize,
    pub restored: usize,
    pub windows: usize,
    pub derived: usize,
    pub changed: usize,
}

pub fn run(case: &Case) {
    reach(case);
}

/// Holds the items of window chain `w`, over `window`, to those `whole`'s pass has there: how many.
pub(crate) fn holds_the_passs(
    h: &Host,
    w: WindowId,
    window: Span,
    whole: &Host,
    analyses: &[AnalysisId],
) -> usize {
    let mut held = 0;
    for &a in analyses {
        let got = h.window_run(w, a).expect("a run of it").store().items();
        // A decoder stopped past the window took more input to do so than the window may.
        for (id, i) in whole.store(a).items() {
            let over = i.start < window.end && i.end.is_some_and(|e| e > window.start);
            if !over || whole.stopped(a).is_some() {
                continue;
            }
            let g = got
                .get(id)
                .unwrap_or_else(|| panic!("{window:?} lacks {i:?}"));
            let is = |i: &escapement_tickwave_decode::Item| {
                format!(
                    "{:?}",
                    (
                        i.start, i.end, i.status, i.cut, i.parent, &i.fields, &i.links
                    )
                )
            };
            assert!(
                g.end.is_none() || is(g) == is(i),
                "{window:?}: {g:?}, not {i:?}"
            );
            held += 1;
        }
    }
    held
}

/// Plays the case's controls on a host that keeps nothing, and holds it to its bounds after each. A
/// window it says is exact has the items of `whole`, whose lines' edges end by `last`. Gives how
/// many of those it held.
fn controlled(
    case: &Case,
    reads: &[u8],
    whole: &Host,
    analyses: &[AnalysisId],
    last: Tick,
) -> usize {
    let mut options = HostOptions::default();
    if let Some(few) = case.few {
        options.recent_at_most = usize::from(few) + 1;
    }
    let (mut h, _) = host(case, reads, &[], options);
    let wire = analyses[0];
    for &a in analyses {
        h.hand_over(a);
    }
    let there = |t: &u16| Tick::from(*t) % (last + 1);
    // Each with whether it's one of the pass that `whole` ran.
    let mut windows: Vec<(WindowId, Span, bool)> = vec![];
    let (mut same, mut held) = (case.few.is_none(), 0);
    for c in &case.control {
        match c {
            Control::Step(n) => {
                for _ in 0..*n {
                    if !h.step().expect("no refusal") {
                        break;
                    }
                }
            }
            Control::Keep(every) => {
                let keeping = Keeping::new(Tick::from(*every) + 1, 1 << 16);
                h.keep_checkpoints(wire, keeping).expect("it's a wire's");
            }
            Control::Derive(start, len) => {
                let start = there(start);
                let window = Span {
                    start,
                    end: start + Tick::from(*len) + 1,
                };
                let d = h.derive(wire, window).expect("a source that forks");
                windows.push((d.window, window, same && !d.provisional));
            }
            Control::Retire(k) => {
                if let Some(k) = usize::from(*k).checked_rem(windows.len()) {
                    let (w, window, exact) = windows.remove(k);
                    if exact && h.window_settled(w) {
                        held += holds_the_passs(&h, w, window, whole, analyses);
                    }
                    h.retire(w);
                }
            }
            Control::Seek(t) => {
                h.seek(wire, there(t)).expect("its own checkpoint");
            }
            Control::Replace(local) => {
                same &= local.is_none();
                let local = local.as_ref().map(there);
                h.replace(wire, local).expect("it's a wire's");
            }
        }
        for &a in analyses {
            for i in h.handed(a) {
                let closed = i.end.is_some_and(|e| e >= i.start) && i.status.is_some();
                assert!(closed, "{i:?} handed over open");
            }
            let lost = h.lost(a).len();
            let most = options.recent_at_most + 1;
            assert!(lost <= most, "{lost} losses held, past {most}");
            let of = windows.iter().filter_map(|w| h.window_run(w.0, a));
            for s in of.map(|r| r.store()).chain([h.store(a)]) {
                assert!(s.open_count() <= OPEN, "{} open", s.open_count());
            }
        }
    }
    h.run_until(|_| false).expect("no refusal");
    for (w, window, exact) in windows {
        assert!(h.window_settled(w), "{window:?} isn't settled at the end");
        if exact {
            held += holds_the_passs(&h, w, window, whole, analyses);
        }
    }
    held
}

pub fn reach(case: &Case) -> Reached {
    let stacked = case.stacked.as_ref().map(|s| s.1.clone());
    PROGRAMS.set([case.wire.clone(), stacked.unwrap_or_default()].map(Arc::new));
    let mut reached = Reached::default();

    let usual = HostOptions::default();
    let (mut whole, ids) = host(case, &[], &all(), usual);
    whole.run_until(|_| false).expect("no refusal");
    let wire = ids[0];
    reached.finished += usize::from(whole.stopped(wire).is_none());
    reached.items = whole.store(wire).items().len();

    let (mut cut, _) = host(case, &case.reads, &all(), usual);
    let mut last = Tick::MIN;
    let every = u32::from(case.every % 8) + 1;
    for step in 1.. {
        if !cut.step().expect("no refusal") {
            break;
        }
        if step % every == 0 && cut.consumed(wire) > last {
            last = cut.consumed(wire);
            // A state may be one that wouldn't be read back, and nothing goes on from there.
            if let Ok(at) = cut.checkpoint(wire) {
                cut.restore(&at).expect("its own checkpoint");
                reached.restored += 1;
            }
        }
    }
    for &a in &ids {
        assert_eq!(came_to(&whole, a), came_to(&cut, a), "{}", whole.name(a));
    }

    let long = |l: &LineIn| l.steps.iter().map(|&s| Tick::from(s) + 1).sum::<Tick>();
    let last = case.lines.iter().map(long).max().unwrap_or(0);
    let start = Tick::from(case.window.0) % (last.min(case.end.into()) + 1);
    let window = Span {
        start,
        end: start + 8 * Tick::from(case.window.1) + 1,
    };
    let reads = if case.reads.is_empty() {
        &[2][..]
    } else {
        &case.reads
    };
    reached.derived = controlled(case, reads, &whole, &ids, last);

    let (mut h, _) = host(case, reads, &[], usual);
    let mut kept = None;
    for step in 1.. {
        if !h.step().expect("no refusal") {
            break;
        }
        if step % every == 0 && h.consumed(wire) <= window.start {
            kept = h.checkpoint_data(wire).ok().or(kept);
        }
    }
    let Some((consumed, edges, data)) = kept else {
        return reached;
    };
    let at = h.checkpoint_from_data(wire, consumed, edges, &data);
    let at = at.expect("its own checkpoint, as data");
    let d = h.derive_from(wire, window, &at).expect("a window from it");
    h.run_until(|h| h.window_settled(d.window))
        .expect("no refusal");
    reached.windows = holds_the_passs(&h, d.window, window, &whole, &ids);

    let mut changed = data;
    for &(which, at, flip) in &case.flips {
        let which = usize::from(which) % changed.analyses.len();
        let bytes = &mut changed.analyses[which].decoder;
        if let Some(n) = usize::from(at).checked_rem(bytes.len()) {
            bytes[n] ^= flip;
        }
    }
    if let Ok(at) = h.checkpoint_from_data(wire, consumed, edges, &changed) {
        reached.changed += 1;
        h.restore(&at).expect("what it took");
        h.run_until(|_| false).expect("no refusal");
    }
    reached
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the corpus reaches: `cargo test --lib -- --ignored --nocapture contract`.
    #[test]
    #[ignore = "reads fuzz/corpus/contract"]
    fn contract_reach_of_the_corpus() {
        let (mut n, mut all) = (0, Reached::default());
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/corpus/contract");
        for e in std::fs::read_dir(dir).unwrap() {
            let bytes = std::fs::read(e.unwrap().path()).unwrap();
            let Ok(case) = Case::arbitrary(&mut arbitrary::Unstructured::new(&bytes)) else {
                continue;
            };
            let r = reach(&case);
            n += 1;
            all.items += r.items;
            all.finished += r.finished;
            all.restored += r.restored;
            all.windows += r.windows;
            all.derived += r.derived;
            all.changed += r.changed;
        }
        println!("{n} cases: {all:?}");
    }
}
