//! What a decoder's own tests need: lines of the wire written in memory ([`Wires`]), and checks of
//! any decoder that need no expected answers ([`Checks`]), since each compares the decoder with
//! itself. They find what the host can't see, such as something kept outside the state.
//!
//! ```
//! use escapement_tickwave_decode::testing::{Checks, Line, Wires};
//! # use escapement_tickwave_decode::*;
//! # struct Pulses;
//! # impl WireDecoder for Pulses {
//! #     type State = ();
//! #     type Frame<'a> = (Tick, Tick);
//! #     fn definition() -> Definition {
//! #         let schema = Schema::new(vec![KindDecl::new("pulse")]);
//! #         Definition::new("pulses", 1, schema).with_ports(["line"])
//! #     }
//! #     fn bind(_: &Bound) -> Result<Self, Refusal> {
//! #         Ok(Self)
//! #     }
//! #     fn start(&self, _: Option<Tick>) {}
//! #     fn read(&self, _: &(), wire: &mut Wire<'_>) -> Result<(Tick, Tick), Stop> {
//! #         Ok((wire.rise(0)?.at, wire.fall(0)?.at))
//! #     }
//! #     fn take(&self, _: &mut (), (rise, fall): (Tick, Tick), out: &mut Out<'_>) {
//! #         out.item(KindId(0), rise).close(fall);
//! #     }
//! #     fn cut(&self, _: &mut (), _: Cut, _: &mut Out<'_>) {}
//! # }
//! let line = Line { edges: vec![100, 250, 400, 470], ..Line::default() };
//! let on = Wires { lines: vec![line], end: 1_000, reversed: false };
//! let checks = Checks::new(Factory::frames::<Pulses>(), &[]);
//! assert_eq!(checks.pass(&on).unwrap()[0].len(), 2);
//! checks.all(&on).unwrap();
//! ```

mod lines;

pub use lines::{Few, Line, NS, Wires, Without};

use crate::{
    contract::LINES_AT_MOST,
    host::{AnalysisId, Derived, Factory, Host, InputSpec, Keeping},
    output::{FieldId, Span, Status, Tick, Value},
    schema::{PortDecl, Setting},
    store::Item,
};
use std::{
    fmt::{self, Display},
    sync::Arc,
};

const WHOLE: Span = Span {
    start: Tick::MIN,
    end: Tick::MAX,
};

/// How a decoder fails a check, in words. Its `Debug` is those words, for a test's `unwrap`.
#[derive(Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Failed(String);

impl fmt::Debug for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn failed(why: impl Display) -> Failed {
    Failed(why.to_string())
}

/// A decoder of a stack.
#[derive(Clone)]
pub struct Layer {
    pub factory: Factory,
    pub settings: Vec<(&'static str, Setting)>,
    /// The place in the stack of the one it reads, or None for the wire.
    pub on: Option<usize>,
}

/// Checks of a decoder with its settings, or of a stack.
#[derive(Clone)]
pub struct Checks {
    stack: Vec<Layer>,
    most: usize,
    /// The ports without a channel.
    without: Vec<u8>,
}

impl Checks {
    /// Of a decoder of the wire.
    pub fn new(factory: Factory, settings: &[(&'static str, Setting)]) -> Self {
        Self::stack(vec![Layer {
            factory,
            settings: settings.to_vec(),
            on: None,
        }])
    }

    /// Of decoders each after the one it reads, the first of which reads the wire.
    pub fn stack(stack: Vec<Layer>) -> Self {
        Self {
            stack,
            most: 60,
            without: vec![],
        }
    }

    /// With at most `most` ticks at which something happens given at a time, rather than 60. The
    /// fewer, the more often a read begins again.
    pub fn reading(mut self, most: usize) -> Self {
        self.most = most;
        self
    }

    /// With `ports` left without a channel, as a binding may leave an optional one. `Wires` still have
    /// a line for each, which isn't read, so the same ones do for a decoder bound either way.
    pub fn without(mut self, ports: impl IntoIterator<Item = u8>) -> Self {
        self.without = ports.into_iter().collect();
        self
    }

    /// The stack in a host of its own on `on`, keeping the items in `keep`, not run yet.
    pub fn host(&self, on: &Wires, keep: &[Span]) -> Result<(Host, Vec<AnalysisId>), Failed> {
        let mut h = Host::default();
        let mut ids: Vec<AnalysisId> = vec![];
        for l in &self.stack {
            let input = match l.on {
                None => InputSpec::Wire {
                    source: Box::new(Few {
                        of: Without {
                            wires: on.clone(),
                            ports: self.without.clone(),
                        },
                        most: self.most,
                    }),
                    local: None,
                },
                Some(up) => InputSpec::Upstream(ids[up]),
            };
            let name = l.factory.definition().name.clone();
            let a = h.add(name, l.factory.clone(), input, &l.settings, keep.to_vec());
            ids.push(a.map_err(failed)?);
        }
        Ok((h, ids))
    }

    fn ran(&self, on: &Wires) -> Result<(Host, Vec<AnalysisId>), Failed> {
        let (mut h, ids) = self.host(on, &[WHOLE])?;
        h.run_until(|_| false).map_err(failed)?;
        for (l, &a) in self.stack.iter().zip(&ids) {
            let name = &l.factory.definition().name;
            if let Some(s) = h.stopped(a) {
                return Err(Failed(format!("{name} stopped at {}: {}", s.at, s.why)));
            }
            let open = h.left_open(a).1;
            if open > 0 {
                return Err(Failed(format!("{name} left {open} items open")));
            }
        }
        Ok((h, ids))
    }

    /// The items each decoder gives over the whole input, in the store's order. The host stops none
    /// of them, and none leaves an item open.
    pub fn pass(&self, on: &Wires) -> Result<Vec<Vec<Item>>, Failed> {
        let (h, ids) = self.ran(on)?;
        Ok(ids.iter().map(|&a| items(&h, a)).collect())
    }

    /// Every check here, over windows of a tenth of the input, and with cuts and gaps at about 25 of
    /// the ticks at which a line changes and as many just after. Where one of them isn't the
    /// decoder's to keep, call the others.
    pub fn all(&self, on: &Wires) -> Result<(), Failed> {
        let tenth = |k: Tick| on.end * k / 10;
        let windows: Vec<Span> = (0..10)
            .map(|k| Span {
                start: tenth(k),
                end: tenth(k + 1).max(tenth(k) + 1),
            })
            .collect();
        let changes = changes(on);
        let every = (changes.len() / 25).max(1);
        let cuts: Vec<Tick> = (changes.iter().step_by(every))
            .flat_map(|&t| [t, t + 1])
            .collect();
        let gaps: Vec<Span> = (cuts.iter())
            .map(|&start| Span {
                start,
                end: start + on.end / 20 + 1,
            })
            .collect();
        // Each checkpoint copies every item so far.
        self.restored(on, changes.len() / 500 + 1)?;
        self.windows(on, &windows)?;
        self.ended_early(on, &cuts)?;
        self.after_a_gap(on, &gaps)?;
        self.undeclared(on)
    }

    /// A pass that's restored from its own checkpoint after every `every`th step gives what an
    /// unbroken one does. One that keeps anything outside its state fails, as does one whose state's
    /// bytes leave something out.
    pub fn restored(&self, on: &Wires, every: usize) -> Result<(), Failed> {
        let whole = self.pass(on)?;
        let (mut h, ids) = self.host(on, &[WHOLE])?;
        // One with a frame under way holds none of the frame's edges, which are read again. So it's
        // taken only where some were, or a source that gives a few would never give a whole frame.
        let (mut steps, mut last) = (0, Tick::MIN);
        while h.step().map_err(failed)? {
            steps += 1;
            let due = steps % every.max(1) == 0;
            if due && h.consumed(ids[0]) > last && h.finished(ids[0]).is_none() {
                last = h.consumed(ids[0]);
                let cut = h.checkpoint(ids[0]).map_err(failed)?;
                h.restore(&cut).map_err(failed)?;
            }
        }
        let after: Vec<Vec<Item>> = ids.iter().map(|&a| items(&h, a)).collect();
        self.alike(&whole, &after)
            .map_err(|e| Failed(format!("restored now and then, {e}")))
    }

    /// Each of `windows`, derived from the nearest checkpoint, holds what the pass has there.
    pub fn windows(&self, on: &Wires, windows: &[Span]) -> Result<(), Failed> {
        let (pass, ids) = self.ran(on)?;
        let (mut h, _) = self.host(on, &[])?;
        h.keep_checkpoints(ids[0], Keeping::new(on.end / 20 + 1, 1 << 24))
            .map_err(failed)?;
        h.run_until(|_| false).map_err(failed)?;
        for &s in windows {
            let d = h.derive(ids[0], s).map_err(failed)?;
            window_holds(&mut h, &d, &ids, s, &pass)?;
        }
        Ok(())
    }

    /// With the input ended at each of `at`, an item given as whole is one that the whole input
    /// gives too, each of its values the same: any other the decoder couldn't know. It's whole where
    /// its status is complete and no cut closed it. A value it calls unknown may be any, and so may a
    /// summary kind's items, which are of the input so far.
    pub fn ended_early(&self, on: &Wires, at: &[Tick]) -> Result<(), Failed> {
        let whole = self.pass(on)?;
        for &end in at {
            let mut to = on.clone();
            to.end = end;
            let fails = |why: String| Failed(format!("with its input ended at {end}, {why}"));
            let got = self.pass(&to).map_err(|e| fails(e.0))?;
            for (l, (got, whole)) in self.stack.iter().zip(got.iter().zip(&whole)) {
                let name = &l.factory.definition().name;
                let kinds = &l.factory.definition().schema;
                let claimed = |i: &&Item| {
                    let summary = kinds.kind(i.id.kind).is_some_and(|k| k.summary);
                    i.status == Some(Status::Complete) && i.cut.is_none() && !summary
                };
                for i in got.iter().filter(claimed) {
                    let Some(w) = whole.iter().find(|w| w.id == i.id) else {
                        let why = format!("{name} gives as whole one that isn't there: {i:?}");
                        return Err(fails(why));
                    };
                    if let Some(what) = contradicts(i, w) {
                        let why = format!("{name} gives as whole {:?} with {what}", i.id);
                        return Err(fails(why));
                    }
                }
            }
        }
        Ok(())
    }

    /// After each of `gaps`, in which nothing is known of any line, the decoder gives what it would
    /// were the input to begin there. One that means to carry something over a gap, such as a mode
    /// it was put in, doesn't hold to this.
    pub fn after_a_gap(&self, on: &Wires, gaps: &[Span]) -> Result<(), Failed> {
        for &gap in gaps.iter().filter(|g| g.end < on.end) {
            let after = |start| -> Result<Vec<Vec<Item>>, Failed> {
                let mut to = on.clone();
                for l in &mut to.lines {
                    l.gaps.retain(|g| g.end > gap.end);
                    // One that this gap runs into is part of it.
                    match l.gaps.iter_mut().find(|g| g.start <= gap.end) {
                        Some(g) => g.start = start,
                        None => l.gaps.insert(0, Span { start, ..gap }),
                    }
                }
                let mut all = self.pass(&to)?;
                all.iter_mut()
                    .for_each(|items| items.retain(|i| i.start >= gap.end));
                Ok(all)
            };
            // The one that begins there has nothing known before.
            self.alike(&after(0)?, &after(gap.start)?)
                .map_err(|e| Failed(format!("after a gap over {gap:?}, {e}")))?;
        }
        Ok(())
    }

    /// The decoder gives the same with changes on lines past those it declares, which it has no
    /// business to read. In a recording such a line reads low. Here each does as one it does declare
    /// does, and then the opposite. So it changes at no tick of its own, whatever pulses the host is
    /// set to leave out, and `Wire::next` gives no more edges than it would.
    pub fn undeclared(&self, on: &Wires) -> Result<(), Failed> {
        let declared = on.lines.len();
        let bound: Vec<&Line> = (0..)
            .zip(&on.lines)
            .filter(|(p, _)| !self.without.contains(p))
            .map(|(_, l)| l)
            .collect();
        if bound.is_empty() {
            return Ok(());
        }
        let mut with = self.clone();
        for l in with.stack.iter_mut().filter(|l| l.on.is_none()) {
            let mut def = (**l.factory.definition()).clone();
            def.ports
                .extend((declared..LINES_AT_MOST).map(|n| PortDecl::new(format!("line {n}"))));
            let factory = l.factory.clone();
            l.factory = Factory::by_input(Arc::new(def), move |_| factory.clone());
        }
        let pass = self.pass(on)?;
        for opposite in [false, true] {
            let mut to = on.clone();
            let others = bound.iter().copied().cycle().take(LINES_AT_MOST - declared);
            to.lines.extend(others.map(|l| Line {
                initial: l.initial ^ opposite,
                ..l.clone()
            }));
            self.alike(&pass, &with.pass(&to)?)
                .map_err(|e| Failed(format!("with changes on lines it doesn't declare, {e}")))?;
        }
        Ok(())
    }

    /// Whether each decoder gave the same twice, and where it first didn't.
    fn alike(&self, first: &[Vec<Item>], second: &[Vec<Item>]) -> Result<(), Failed> {
        for (l, (a, b)) in self.stack.iter().zip(first.iter().zip(second)) {
            let same = a.iter().zip(b).take_while(|(a, b)| same(a, b)).count();
            if same < a.len() || same < b.len() {
                let of = |i: Option<&Item>| i.map_or("nothing".into(), |i| format!("{i:?}"));
                return Err(Failed(format!(
                    "{} gives {}\nrather than {}",
                    l.factory.definition().name,
                    of(b.get(same)),
                    of(a.get(same)),
                )));
            }
        }
        Ok(())
    }
}

/// Runs window `d` of `h`, derived over `s`, and retires it: it holds what `pass`, a host that kept
/// every item, has there of each of `ids`. Gives how many items it compared.
pub fn window_holds(
    h: &mut Host,
    d: &Derived,
    ids: &[AnalysisId],
    s: Span,
    pass: &Host,
) -> Result<usize, Failed> {
    h.run_until(|h| h.window_settled(d.window))
        .map_err(failed)?;
    let fails = |why: String| Failed(format!("window {s:?} from {:?} {why}", d.restored));
    let mut n = 0;
    for &a in ids {
        let run = h.window_run(d.window, a);
        let run = run.ok_or_else(|| fails("isn't there".into()))?;
        if let Some(stop) = run.stopped() {
            return Err(fails(format!("stopped at {}: {}", stop.at, stop.why)));
        }
        let got = run.store().items();
        let whole = pass.store(a).items();
        for (id, w) in whole.iter().filter(|(_, i)| meets(i, s)) {
            let g = got.get(id).ok_or_else(|| fails(format!("lacks {w:?}")))?;
            // One that ends far past the window is still open in it.
            if g.end.is_some() && !same(g, w) {
                return Err(fails(format!("has {g:?}\nrather than {w:?}")));
            }
            n += 1;
        }
        let more = (got.values()).find(|i| meets(i, s) && !whole.contains_key(&i.id));
        if let Some(i) = more {
            return Err(fails(format!("has {i:?}, which the pass doesn't")));
        }
    }
    h.retire(d.window);
    Ok(n)
}

fn items(h: &Host, a: AnalysisId) -> Vec<Item> {
    h.store(a).items().values().cloned().collect()
}

/// The ticks at which a line changes, in order.
fn changes(on: &Wires) -> Vec<Tick> {
    let all = on.lines.iter().flat_map(|l| l.edges.iter().copied());
    let mut all: Vec<Tick> = all.filter(|&t| 0 < t && t < on.end).collect();
    all.sort_unstable();
    all.dedup();
    all
}

fn meets(i: &Item, s: Span) -> bool {
    i.start < s.end && s.start < i.end.map_or(Tick::MAX, |e| e.max(i.start + 1))
}

/// The same item, but for its elements, of which a checkpoint holds only how many there were.
fn same(a: &Item, b: &Item) -> bool {
    let of = |i: &Item| {
        let mut i = i.clone();
        i.seqs.clear();
        format!("{i:?}")
    };
    of(a) == of(b)
}

/// What `i`, given as whole, says otherwise than `w` does.
fn contradicts(i: &Item, w: &Item) -> Option<String> {
    let known = |i: &Item, f: FieldId| -> Option<Value> {
        let v = i.field(f).map(|f| f.value.clone());
        v.filter(|v| !matches!(v, Value::Unknown { .. }))
    };
    let mut fields = i.fields.iter().map(|f| f.field);
    let all_known = fields.clone().all(|f| known(i, f).is_some());
    if all_known && i.end != w.end {
        return Some(format!("its end at {:?}, not {:?}", i.end, w.end));
    }
    let f = fields.find(|&f| known(i, f).is_some_and(|v| known(w, f) != Some(v)))?;
    Some(format!("{f:?} {:?}, not {:?}", known(i, f), known(w, f)))
}
