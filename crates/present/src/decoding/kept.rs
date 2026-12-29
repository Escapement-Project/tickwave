//! What a lane drew as its decoder changed, which it goes on drawing until the change has an
//! answer for the window: without it the rows stand empty for the frames between.

use std::ops::Range;

use super::{Lane, Running, Source};
use crate::{Density, Reach};
use escapement_tickwave_decode::{Span, StoppedAt, Store, Tick};

/// Each lane's, while it has one.
#[derive(Default)]
pub(super) struct Kept {
    /// Whether the host has them kept (`DecodeOptions::keeps_drawn`).
    on: bool,
    lanes: Vec<Option<Held>>,
    /// The window last asked for, and whether that was since the last change.
    window: Option<Range<i64>>,
    since: bool,
}

impl Kept {
    pub(super) fn new(on: bool) -> Self {
        Self {
            on,
            ..Self::default()
        }
    }

    /// The window last asked for is `window`.
    pub(super) fn asked(&mut self, window: &Range<i64>) {
        (self.window, self.since) = (Some(window.clone()), true);
    }

    pub(super) fn of(&self, k: usize) -> Option<&Held> {
        self.lanes.get(k)?.as_ref()
    }
}

/// What a lane drew over a window (`Source`), and its summaries.
pub(super) struct Held {
    lane: usize,
    store: Store,
    density: Density,
    settled: Tick,
    lost: Vec<Span>,
    stopped: Option<StoppedAt>,
    provisional: bool,
    to_counts: bool,
    pub(super) summaries: Option<(Store, Reach)>,
}

impl Held {
    pub(super) fn source(&self) -> Source<'_> {
        Source {
            items: self.store.items(),
            store: &self.store,
            density: &self.density,
            settled: self.settled,
            lost: &self.lost,
            stopped: self.stopped.as_ref(),
            provisional: self.provisional,
            to_counts: self.to_counts,
        }
    }
}

impl Running {
    /// What the lanes of `these` draw over the window last asked for, for them to go on drawing
    /// (`go_on_drawing`): none before one is asked for, or where the host keeps none
    /// (`DecodeOptions::keeps_drawn`).
    pub(super) fn drawn(&self, these: impl Fn(&Lane) -> bool) -> Vec<Held> {
        let Some(window) = self.kept.window.as_ref().filter(|_| self.kept.on) else {
            return vec![];
        };
        let lanes = self.lanes.iter().enumerate().filter(|(_, l)| these(l));
        let held = lanes.map(|(k, _)| {
            let from = self.source(k, window);
            Held {
                lane: k,
                store: from.store.clone(),
                density: from.density.clone(),
                settled: from.settled,
                lost: from.lost.to_vec(),
                stopped: from.stopped.cloned(),
                provisional: from.provisional,
                to_counts: from.to_counts,
                summaries: (self.summaries_drawn(k)).map(|(s, reach)| (s.clone(), reach)),
            }
        });
        held.collect()
    }

    /// Has each lane of `held` draw that until it has decoded the window, or `let_go_of_kept`.
    pub(super) fn go_on_drawing(&mut self, held: Vec<Held>) {
        self.kept.lanes.resize_with(self.lanes.len(), || None);
        self.kept.since = false;
        for h in held {
            let k = h.lane;
            self.kept.lanes[k] = Some(h);
        }
    }

    /// Has each analysis that `was` had too, by its id, draw what it drew there until it has
    /// decoded the window: for a decode bound afresh in `was`'s place.
    pub fn go_on_from(&mut self, was: &Running) {
        let mut held = was.drawn(|_| true);
        held.retain_mut(|h| {
            let id = was.lanes[h.lane].id;
            let (name, def) = (was.host.name(id), was.host.definition(id));
            let now = (self.lanes.iter()).position(|l| {
                let d = self.host.definition(l.id);
                self.host.name(l.id) == name && (&d.name, d.version) == (&def.name, def.version)
            });
            now.map(|k| h.lane = k).is_some()
        });
        self.kept.window = was.kept.window.clone();
        self.go_on_drawing(held);
    }

    /// Whether lane `k` still draws what it drew before a change of its decoder.
    pub fn keeps(&self, k: usize) -> bool {
        self.kept.of(k).is_some()
    }

    /// Has every lane draw what is decoded by now, though that be nothing: for a host that has
    /// nothing left to run, or has run long enough that how far it has come says more. Whether any
    /// drew something from before.
    pub fn let_go_of_kept(&mut self) -> bool {
        let lanes = std::mem::take(&mut self.kept.lanes);
        lanes.iter().any(Option::is_some)
    }

    /// Lets go of what was drawn before in each lane that has an answer for the window. Whether
    /// any has.
    pub(super) fn answered(&mut self) -> bool {
        let Some(window) = self.kept.window.clone().filter(|_| self.kept.since) else {
            return false;
        };
        let has = |k: &usize| self.keeps(*k) && self.answers(*k, &window);
        let done: Vec<usize> = (0..self.lanes.len()).filter(has).collect();
        for &k in &done {
            self.kept.lanes[k] = None;
        }
        !done.is_empty()
    }

    /// Whether lane `k` has decoded what it draws over `window`: its items there, as the pass will
    /// have them, or its counts where the window is left to them.
    fn answers(&self, k: usize, window: &Range<i64>) -> bool {
        let root = self.lanes[k].root;
        let chains = &self.chains[root];
        let counted = chains.to_counts && self.skipped[root].as_ref() == Some(window);
        counted || self.chain_over(k, window).is_some_and(|c| !c.provisional)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{WIRE, swd_open};
    use super::*;
    use crate::decoding::{Asked, Change, DecodeOptions};
    use escapement_tickwave_decode::Setting;
    use escapement_tickwave_decode::recipe::Recipe;
    use std::time::Duration;

    const ADIV5: &str = r#"[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "wire" } }
"#;

    const BYTES: &str = r#"[[decode]]
id = "bytes"
decoder = "uart"
version = 1
inputs = { line = "SWDIO" }
settings = { baud = 4000000 }
"#;

    fn bound(tables: &str, keeps_drawn: bool) -> (Running, Recipe) {
        let recipe = Recipe::parse(tables).unwrap();
        let registry = escapement_tickwave_decoders::recipe::registry();
        let options = DecodeOptions {
            keeps_drawn: keeps_drawn.then_some(Duration::MAX),
            ..DecodeOptions::default()
        };
        let r = Running::bind(&swd_open, &registry, &recipe, &options).unwrap();
        (r, recipe)
    }

    fn settle(r: &mut Running) {
        while r.host.step().unwrap() | r.after_step() {}
    }

    fn over(window: Range<i64>) -> Asked {
        Asked {
            window,
            width: 1000.0,
            per_second: 1e9,
        }
    }

    /// A stretch from the first of the items of `kind` of lane `k` on.
    fn first_of(r: &Running, k: usize, kind: &str) -> Range<i64> {
        let kind = r.lanes[k].schema.kind_id(kind).unwrap();
        let at = r.row_stretch(k, kind, 0, true).0.unwrap().start;
        at..at + 200_000
    }

    /// What lane `k` draws there.
    fn drawn(r: &Running, k: usize, window: &Range<i64>) -> Vec<String> {
        let items = r.source(k, window).items.values();
        items.map(|i| format!("{i:?}")).collect()
    }

    fn set(r: &mut Running, recipe: &mut Recipe, k: usize, (name, to): (&str, Setting)) {
        let registry = escapement_tickwave_decoders::recipe::registry();
        let to = vec![(name.to_owned(), to)];
        let mut refused = None;
        let afresh = r.apply(Change::Settings(k, to), recipe, &mut refused, &registry);
        assert_eq!((refused, afresh.is_none()), (None, true));
    }

    #[test]
    fn a_lane_draws_what_it_drew_until_a_changed_decoder_has_the_window() {
        let tables = format!("{WIRE}{ADIV5}{BYTES}");
        let (mut r, mut recipe) = bound(&tables, true);
        settle(&mut r);
        let window = first_of(&r, 0, "transfer");
        r.ask(&over(window.clone())).unwrap();
        settle(&mut r);
        let msb = || ("msb_first", Setting::Flag(true));
        let two = || ("turnaround", Setting::Int(2));
        // Of a chain of two, and of one alone.
        for (k, to, chain) in [(0, two(), vec![0, 1]), (2, msb(), vec![2])] {
            let was = [0, 1, 2].map(|k| drawn(&r, k, &window));
            assert!(was.iter().all(|items| !items.is_empty()));
            set(&mut r, &mut recipe, k, to);
            assert_eq!(
                [0, 1, 2].map(|k| r.keeps(k)),
                [0, 1, 2].map(|k| chain.contains(&k))
            );
            // However long the host is about asking for the window again.
            settle(&mut r);
            assert!(chain.iter().all(|&k| r.keeps(k)));
            r.ask(&over(window.clone())).unwrap();
            loop {
                for (k, was) in was.iter().enumerate() {
                    let now = drawn(&r, k, &window);
                    assert!(!now.is_empty());
                    assert!(!r.keeps(k) || now == *was);
                }
                if !(r.host.step().unwrap() | r.after_step()) {
                    break;
                }
            }
            assert!((0..3).all(|k| !r.keeps(k)));
        }

        let (mut anew, mut recipe) = bound(&tables, false);
        settle(&mut anew);
        anew.ask(&over(window.clone())).unwrap();
        settle(&mut anew);
        let was = drawn(&anew, 2, &window);
        set(&mut anew, &mut recipe, 0, two());
        set(&mut anew, &mut recipe, 2, msb());
        assert_eq!(drawn(&anew, 2, &window), Vec::<String>::new());
        settle(&mut anew);
        anew.ask(&over(window.clone())).unwrap();
        settle(&mut anew);
        assert_ne!(drawn(&anew, 2, &window), was);
        for k in 0..3 {
            assert_eq!(drawn(&r, k, &window), drawn(&anew, k, &window));
        }
    }

    /// Bound afresh, an analysis is known by its id and its decoder, wherever its lane is now.
    #[test]
    fn a_decode_bound_afresh_draws_what_the_one_before_drew() {
        let (mut was, _) = bound(&format!("{WIRE}{ADIV5}{BYTES}"), true);
        settle(&mut was);
        let window = first_of(&was, 0, "transfer");
        was.ask(&over(window.clone())).unwrap();
        settle(&mut was);

        let other = BYTES.replace("bytes", "adi");
        let (mut r, _) = bound(&format!("{BYTES}{WIRE}{other}"), true);
        r.go_on_from(&was);
        assert_eq!([0, 1, 2].map(|k| r.keeps(k)), [true, true, false]);
        assert_eq!(drawn(&r, 0, &window), drawn(&was, 2, &window));
        assert_eq!(drawn(&r, 1, &window), drawn(&was, 0, &window));
        // And on, through a change made before it had anything of its own.
        let mut third = bound(&format!("{WIRE}{BYTES}"), true).0;
        third.go_on_from(&r);
        assert_eq!(drawn(&third, 1, &window), drawn(&was, 2, &window));

        assert!(r.let_go_of_kept());
        assert_eq!(drawn(&r, 0, &window), Vec::<String>::new());
        assert!(!r.let_go_of_kept());
    }

    /// A window left to the counts has its answer once the pass has counted it.
    #[test]
    fn counts_from_before_stand_until_the_pass_has_counted_the_window() {
        let (mut r, mut recipe) = bound(WIRE, true);
        settle(&mut r);
        // Too crowded to decode, and well before the bus falls silent.
        let busy = 377_000_000..380_000_000;
        let asked = Asked {
            width: 100.0,
            ..over(busy.clone())
        };
        r.ask(&asked).unwrap();
        settle(&mut r);
        assert!(r.source(0, &busy).to_counts);
        let count = |r: &Running| {
            let density = r.source(0, &busy).density;
            let of = |row| density.row_count(row, density.row_scale(row, 0.0), i64::MIN, i64::MAX);
            (0..density.rows().len())
                .map(|row| of(row).0)
                .collect::<Vec<_>>()
        };
        let was = count(&r);
        set(&mut r, &mut recipe, 0, ("turnaround", Setting::Int(2)));
        loop {
            r.ask(&asked).unwrap();
            let more = r.host.step().unwrap() | r.after_step();
            if !r.keeps(0) {
                break;
            }
            assert!(more);
            assert_eq!(count(&r), was);
        }
        let (lane, settled) = (&r.lanes[0], r.host.settled(r.lanes[0].id));
        assert!(settled >= lane.map.first_at(busy.end) && !r.host.over(lane.id));
        assert_ne!(count(&r), was);
    }
}
