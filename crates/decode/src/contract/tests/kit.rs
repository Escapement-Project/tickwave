//! Made-up lines, the ways to cut them into reads, and all that a decoder gives of them.

use crate::{
    contract::{
        Breach, Broke, Cut, StackedDecoder, Val,
        run::{Batch, Feed, ItemRun, OnEdges, OnFrames, OnItems, Reads, Step},
        *,
    },
    host::{Bound, Window},
    output::{CutBy, Element, FieldId, Id, KindId, LinkId, Ref, Role, SeqId, Span, Status, Tick},
    schema::{Definition, InputId, Schema},
};

/// Stretches of lines, all known in each.
#[derive(Clone, Debug)]
pub struct Lines {
    pub lines: usize,
    pub stretches: Vec<Stretch>,
    /// The recording's end.
    pub end: Tick,
}

#[derive(Clone, Debug)]
pub struct Stretch {
    pub start: Tick,
    pub end: Tick,
    pub levels: u64,
    /// Each a tick, a line and its level from there, in the order an edge takes them.
    pub changes: Vec<(Tick, u8, bool)>,
}

impl Stretch {
    /// Its edges, of so many lines.
    pub fn edges(&self, lines: usize) -> Vec<Edge> {
        let level = |line| Some(self.levels >> line & 1 == 1);
        let mut w = Window::default();
        w.begin(self.end, (0..lines).map(level));
        for &(at, line, level) in &self.changes {
            w.change(at, line, level);
        }
        w.edges().to_vec()
    }
}

/// One stretch from 0 to `end`.
pub fn wire(lines: usize, levels: u64, end: Tick, changes: Vec<(Tick, u8, bool)>) -> Lines {
    let stretch = Stretch {
        start: 0,
        end,
        levels,
        changes,
    };
    Lines {
        lines,
        stretches: vec![stretch],
        end,
    }
}

/// How the host cuts the lines into reads.
#[derive(Clone, Copy, Debug)]
pub struct Ways {
    /// The edges a read asks for.
    pub fill: usize,
    /// The most ticks the input goes on by, as one still being written does.
    pub creep: Option<Tick>,
    /// The records after which a call ends.
    pub room: usize,
    /// Whether each read goes to a run restored from a checkpoint taken after the one before.
    pub restored: bool,
    /// The most edges a frame holds.
    pub holds: usize,
}

/// All the input in one read, and one call.
pub const WHOLE: Ways = Ways {
    fill: usize::MAX >> 2,
    creep: None,
    room: usize::MAX,
    restored: false,
    holds: 1 << 16,
};

/// The ways a decoder's answer is compared over, where a test has no reason for others.
pub fn ways() -> Vec<Ways> {
    let filled = |fill| Ways {
        fill,
        room: 1 << 14,
        ..WHOLE
    };
    let mut out = [1, 7, 64, 256].map(filled).to_vec();
    out.extend([1, 7, 64].map(|fill| Ways {
        restored: true,
        ..filled(fill)
    }));
    out.push(Ways {
        creep: Some(3),
        ..filled(5)
    });
    out.push(Ways {
        room: 1,
        restored: true,
        ..filled(100)
    });
    out
}

/// Something a run told its host, in the order it did.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    Item(Box<Made>),
    Cut(Cut, Tick),
    Begin(Tick),
}

/// An item, or what a frame added to one.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub id: Id,
    pub parent: Option<Id>,
    pub start: Tick,
    pub opens: bool,
    pub inside: bool,
    pub closes: Option<(Tick, Status, Option<CutBy>)>,
    pub fields: Vec<(FieldId, String, Option<Span>, Option<Role>)>,
    pub elements: Vec<(SeqId, Element)>,
    pub links: Vec<(LinkId, Ref)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ran {
    pub told: Vec<Told>,
    pub broke: Option<Broke>,
}

impl Ran {
    pub fn items(&self) -> impl Iterator<Item = &Made> {
        self.told.iter().filter_map(|t| match t {
            Told::Item(i) => Some(&**i),
            _ => None,
        })
    }

    /// The rule it broke.
    pub fn why(&self) -> Option<Breach> {
        self.broke.as_ref().map(|b| b.why.clone())
    }

    pub fn cuts(&self) -> Vec<Cut> {
        let cut = |t: &Told| match t {
            Told::Cut(cut, _) => Some(*cut),
            _ => None,
        };
        self.told.iter().filter_map(cut).collect()
    }

    /// What it gave closed items' first fields.
    pub fn first_fields(&self) -> Vec<&str> {
        (self.items().filter(|i| i.closes.is_some()))
            .filter_map(|i| Some(i.fields.first()?.1.as_str()))
            .collect()
    }

    /// Takes in a batch, none of whose items may start before `floor`.
    fn take(&mut self, batch: &Batch, floor: Tick) {
        for i in &batch.items {
            let made = Made {
                id: i.id,
                parent: i.parent,
                start: i.start,
                opens: i.opens,
                inside: i.inside,
                closes: i.closes,
                fields: (i.fields.of(&batch.fields).iter())
                    .map(|f| (f.field, said(batch.value(f.value)), f.span, f.driver))
                    .collect(),
                elements: (i.seqs.of(&batch.seqs).iter())
                    .flat_map(|s| s.elements.of(&batch.elements).iter().map(|&e| (s.seq, e)))
                    .collect(),
                links: i.links.of(&batch.links).to_vec(),
            };
            let spans = made.fields.iter().filter_map(|f| f.2);
            let cells = made.elements.iter().map(|e| e.1.cell);
            let first = (spans.chain(cells).map(|s| s.start))
                .chain(i.opens.then_some(i.start))
                .min();
            assert!(
                first.is_none_or(|t| t >= floor),
                "an item from before {floor}, where the host was told none would start: {made:?}"
            );
            self.told.push(Told::Item(Box::new(made)));
        }
    }
}

fn said(v: Val<'_>) -> String {
    match v {
        Val::Word(n) => n.to_string(),
        v => format!("{v:?}"),
    }
}

/// A definition for a decoder no host binds: nothing is asked of it.
pub fn blank() -> Definition {
    Definition::new("test", 1, Schema::new(vec![]))
}

/// The part of a decoder that has no settings.
macro_rules! plain {
    () => {
        fn definition() -> crate::Definition {
            crate::contract::tests::kit::blank()
        }

        fn bind(_: &crate::Bound) -> Result<Self, crate::Refusal> {
            Ok(Self)
        }
    };
}
pub(super) use plain;

pub fn bound() -> Bound {
    Bound::new(&blank(), &[], vec![], InputId(0), None).unwrap()
}

/// Makes a wire run.
pub type Make<'a> = &'a dyn Fn() -> Box<dyn run::WireRun>;

pub fn frames<D: WireDecoder>() -> Box<dyn run::WireRun> {
    Box::new(OnFrames::<D>::new(&bound(), None).unwrap())
}

pub fn edges<D: EdgeDecoder>() -> Box<dyn run::WireRun> {
    Box::new(OnEdges::<D>::new(&bound(), None).unwrap())
}

/// A stacked decoder as its host carries it: what it reads, its run, what that gave.
struct Stacked {
    reads: Vec<Reads>,
    run: Box<dyn ItemRun>,
    make: fn() -> Box<dyn ItemRun>,
    room: usize,
    ran: Ran,
}

impl Stacked {
    /// Takes all of an upstream's batch, a call at a time.
    fn items(&mut self, of: &Batch) {
        let mut from = 0;
        while self.ran.broke.is_none() && from < of.items.len() {
            let mut out = room(self.room);
            match self.run.items(&self.reads, of, from, &mut out) {
                Ok(to) => {
                    assert!(to > from);
                    from = to;
                }
                Err(why) => self.ran.broke = Some(why),
            }
            self.ran.take(&out, Tick::MIN);
        }
    }

    fn call(&mut self, f: impl FnOnce(&mut dyn ItemRun, &mut Batch) -> Result<(), Broke>) {
        if self.ran.broke.is_none() {
            let mut out = room(self.room);
            self.ran.broke = f(&mut *self.run, &mut out).err();
            self.ran.take(&out, Tick::MIN);
        }
    }
}

fn room(room: usize) -> Batch {
    let mut batch = Batch::default();
    batch.room = room;
    batch
}

/// What `make`'s run gives of `lines`, cut into reads `how`.
pub fn run(make: Make<'_>, lines: &Lines, how: Ways) -> Ran {
    go(make, lines, how, None)
}

/// What a `D` stacked on `make`'s run gives, reading `reads`; and what that run does.
pub fn stacked<D: StackedDecoder>(
    make: Make<'_>,
    reads: Vec<Reads>,
    lines: &Lines,
    how: Ways,
) -> (Ran, Ran) {
    let on: fn() -> Box<dyn ItemRun> = || Box::new(OnItems::<D>::new(&bound(), None).unwrap());
    let mut up = Stacked {
        reads,
        run: on(),
        make: on,
        room: how.room,
        ran: Ran::default(),
    };
    let below = go(make, lines, how, Some(&mut up));
    (up.ran, below)
}

fn feed(run: Box<dyn run::WireRun>, lines: &Lines, how: Ways) -> Feed {
    let mut feed = Feed::new(run, lines.lines);
    feed.limit(how.fill, how.holds);
    feed
}

fn go(make: Make<'_>, lines: &Lines, how: Ways, mut up: Option<&mut Stacked>) -> Ran {
    let mut ran = Ran::default();
    let mut fed = feed(make(), lines, how);
    let mut batch = room(how.room);
    let (mut floor, mut begun) = (Tick::MIN, None);
    for s in &lines.stretches {
        fed.begin(s.start, s.levels);
        let edges = s.edges(lines.lines);
        let (mut next, mut ended, mut saved) = (0, false, (s.start, 0));
        for steps in 0.. {
            assert!(steps < 3_000_000, "it never ends");
            let step = fed.step(&mut batch);
            ran.take(&batch, floor);
            if let Some(up) = &mut up {
                up.items(&batch);
            }
            match step {
                Err(why) => {
                    ran.broke = Some(why);
                    return ran;
                }
                // A run just restored has less of its input at hand, and may promise less.
                Ok(Step::Reads { floor: to, .. }) => floor = floor.max(to),
                Ok(Step::Begins { at }) => {
                    assert!(at >= floor && begun < Some(at), "it goes on from {at}");
                    (floor, begun) = (at, Some(at));
                    ran.told.push(Told::Begin(at));
                    if let Some(up) = &mut up {
                        up.call(|run, out| run.begin(at, out));
                    }
                }
                Ok(Step::Cuts { cut, clear }) => {
                    ran.told.push(Told::Cut(cut, clear));
                    if let Some(up) = &mut up {
                        up.call(|run, out| run.cut(cut, clear, out));
                    }
                }
                Ok(Step::Wants) if ended => break,
                Ok(Step::Wants) => {
                    if how.restored {
                        let mut bytes = vec![];
                        fed.save(&mut bytes).unwrap();
                        let mut other = feed(make(), lines, how);
                        let at = other.load(&bytes).unwrap().unwrap();
                        // Input that a frame is still to be made of was given before.
                        let goes_on = (at, ran.told.len()) > saved;
                        if goes_on {
                            (fed, saved) = (other, (at, ran.told.len()));
                            next = edges.partition_point(|e| e.at < at);
                        }
                        if let Some(up) = &mut up {
                            let mut bytes = vec![];
                            up.run.save(&mut bytes).unwrap();
                            up.run = (up.make)();
                            up.run.load(&bytes).unwrap();
                        }
                        if goes_on {
                            // Its host may have nothing yet of what comes after.
                            fed.known(at);
                            continue;
                        }
                    }
                    ended = give(&mut fed, lines, s, &edges, &mut next, how.creep);
                }
            }
        }
    }
    ran
}

/// Gives `fed` as much of the stretch as it wants, from edge `next`. Whether that ends it.
fn give(
    fed: &mut Feed,
    lines: &Lines,
    s: &Stretch,
    edges: &[Edge],
    next: &mut usize,
    creep: Option<Tick>,
) -> bool {
    let (from, most) = fed.wants();
    let upto = creep.map_or(s.end, |c| s.end.min(from + c));
    let rest = &edges[*next..];
    // As many as it wants, and the rest of the last one's tick.
    let last = rest.get(..most).unwrap_or(rest).last();
    let given = last.map_or(0, |last| {
        rest.partition_point(|e| e.at < upto && e.at <= last.at)
    });
    fed.edges(&rest[..given]);
    *next += given;
    let known = edges.get(*next).map_or(upto, |e| upto.min(e.at));
    fed.known(known);
    if known < s.end {
        return false;
    }
    fed.end(match s.end == lines.end {
        true => CutBy::RecordingEnd,
        false => CutBy::Gap,
    });
    true
}

/// What `make`'s run gives of `lines`, which is the same every one of `ways`.
pub fn alike(make: Make<'_>, lines: &Lines, ways: &[Ways]) -> Ran {
    let holds = ways.first().map_or(WHOLE.holds, |w| w.holds);
    let whole = run(make, lines, Ways { holds, ..WHOLE });
    for &how in ways {
        let ran = run(make, lines, how);
        assert!(ran == whole, "{how:?}: {}", differ(&ran, &whole));
    }
    whole
}

/// Where two runs first differ.
pub fn differ(a: &Ran, b: &Ran) -> String {
    let k = (a.told.iter().zip(&b.told))
        .take_while(|(x, y)| x == y)
        .count();
    format!(
        "after {k} alike of {} and {}:\n  {:?}\n  whole: {:?}\n  broke {:?}, whole {:?}",
        a.told.len(),
        b.told.len(),
        a.told.get(k),
        b.told.get(k),
        a.broke,
        b.broke,
    )
}

/// SPI, mode 0, its lines CS, SCK and MOSI: `n` transactions of up to `most` bytes at random, and
/// where `shared`, as many for another device on the bus while CS is high.
pub fn spi(seed: u64, n: usize, most: usize, shared: bool) -> Lines {
    let mut r = fastrand::Rng::with_seed(seed);
    let (mut at, mut changes, mut now) = (100, vec![], [true, false, false]);
    let mut put = |changes: &mut Vec<_>, at: Tick, line: u8, level: bool| {
        let was = std::mem::replace(&mut now[usize::from(line)], level);
        if was != level {
            changes.push((at, line, level));
        }
    };
    for k in 0..n {
        let ours = !shared || k % 2 == 0;
        put(&mut changes, at, 0, !ours);
        at += 10;
        for _ in 0..8 * r.usize(1..=most) {
            put(&mut changes, at, 2, r.bool());
            put(&mut changes, at + 5, 1, true);
            put(&mut changes, at + 10, 1, false);
            at += 10;
        }
        at += 10;
        put(&mut changes, at, 0, true);
        at += r.i64(20..200);
    }
    changes.sort_by_key(|c| (c.0, c.1));
    wire(3, 1, at + 100, changes)
}

/// Two items' kinds, a field and a sequence, for decoders that need no more.
pub const WHOLE_KIND: KindId = KindId(0);
pub const PART_KIND: KindId = KindId(1);
pub const A: FieldId = FieldId(0);
pub const B: FieldId = FieldId(1);
pub const BITS: SeqId = SeqId(0);
