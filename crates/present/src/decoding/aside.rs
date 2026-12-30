//! Stretches decoded aside from the window that a view shows: what the figures of a page have of the
//! items decoded there, wherever in the recording that is. Each is decoded once, one after the other,
//! in a window chain of its own that the view neither draws nor moves: from the decode record's
//! checkpoints, or once the pass has been over it, from the pass's. One with too many items for that
//! has the counts. Only a host that asks for one (`read_aside`) has to call `aside_step`.

use std::ops::Range;

use super::reads::NotYet;
use super::{Running, Source, WINDOW_ITEMS_AT_MOST};
use crate::{Density, condition};
use escapement_tickwave_decode::{AnalysisId, RunId, Span, Tick, WindowId};

/// A stretch asked for, of the chain of one wire analysis.
pub(super) struct Aside {
    root: AnalysisId,
    axis: Range<i64>,
    /// The pass it was decoded beside: under another, as after a setting changed, it is decoded again.
    run: RunId,
    stands: Stands,
}

enum Stands {
    Waits,
    Decodes(WindowId),
    /// With each lane's density over it, by lane; None for a lane not in the chain.
    Decoded(WindowId, Vec<Option<Density>>),
    Counted,
    Failed(String),
}

impl Aside {
    fn chain(&self) -> Option<WindowId> {
        match self.stands {
            Stands::Decodes(id) | Stands::Decoded(id, _) => Some(id),
            _ => None,
        }
    }
}

impl Running {
    /// Has each of `wanted`, a lane and a stretch of the axis, decoded with the rest of the lane's
    /// chain for `aside` to give, and lets go of every other asked for before. Whether one of them is
    /// new: the decode then has more to do.
    pub fn read_aside(&mut self, wanted: &[(usize, Range<i64>)]) -> bool {
        let root = |k: usize| Some(self.lanes[self.lanes.get(k)?.root].id);
        let wanted: Vec<(AnalysisId, &Range<i64>)> = (wanted.iter())
            .filter_map(|(k, axis)| Some((root(*k)?, axis)))
            .collect();
        let host = &mut self.host;
        self.asides.retain(|a| {
            let keeps = wanted.contains(&(a.root, &a.axis));
            if !keeps && let Some(id) = a.chain() {
                host.retire(id);
            }
            keeps
        });
        let had = self.asides.len();
        for (root, axis) in wanted {
            if !(self.asides.iter()).any(|a| a.root == root && a.axis == *axis) {
                self.asides.push(Aside {
                    root,
                    axis: axis.clone(),
                    run: self.host.run_id(root),
                    stands: Stands::Waits,
                });
            }
        }
        self.asides.len() > had
    }

    /// What lane `k` has over `axis`, which `read_aside` asked for: None until it is decoded, and else
    /// why it won't be. Where that has too many items, it is what the lane's counts have.
    pub fn aside(&self, k: usize, axis: &Range<i64>) -> Result<Option<Source<'_>>, &str> {
        let Some(lane) = self.lanes.get(k) else {
            return Ok(None);
        };
        let root = self.lanes[lane.root].id;
        let asked = (self.asides.iter()).find(|a| a.root == root && a.axis == *axis);
        match asked.map(|a| &a.stands) {
            Some(Stands::Decoded(id, densities)) => Ok((self.host.window_run(*id, lane.id))
                .zip(densities.get(k).and_then(Option::as_ref))
                .map(|(run, density)| self.source_run(k, run, density, false))),
            Some(Stands::Counted) => Ok(Some(self.source_counts(k))),
            Some(Stands::Failed(why)) => Err(why),
            Some(Stands::Waits | Stands::Decodes(_)) | None => Ok(None),
        }
    }

    /// After a step, and `after_step`: the stretch being decoded is given once it is whole, and the
    /// next one starts. Whether `aside` gives more than before.
    pub fn aside_step(&mut self) -> bool {
        let mut asides = std::mem::take(&mut self.asides);
        let mut gives = false;
        for a in &mut asides {
            let run = self.host.run_id(a.root);
            if a.run != run {
                // The host retired its chain with the pass.
                (a.run, a.stands) = (run, Stands::Waits);
            }
            gives |= self.end_aside(a);
        }
        // One at a time, so that a page of them doesn't keep a view's own window waiting.
        if !(asides.iter()).any(|a| matches!(a.stands, Stands::Decodes(_))) {
            for a in asides
                .iter_mut()
                .filter(|a| matches!(a.stands, Stands::Waits))
            {
                match self.begin_aside(a) {
                    Ok(None) | Err(NotYet::Unread) => continue,
                    Ok(Some(stands)) => a.stands = stands,
                    Err(NotYet::Failed(why)) => a.stands = Stands::Failed(why),
                }
                // One with nothing to read has come to its end already, and no step follows.
                if matches!(a.stands, Stands::Decodes(_)) && !self.end_aside(a) {
                    break;
                }
                gives = true;
            }
        }
        self.asides = asides;
        gives
    }

    /// Has `a` give what it decoded, where its chain reads no more. Whether it now does.
    fn end_aside(&mut self, a: &mut Aside) -> bool {
        let Stands::Decodes(id) = a.stands else {
            return false;
        };
        let ended = self.host.window_settled(id);
        if ended {
            self.close_summaries(id);
            a.stands = Stands::Decoded(id, self.densities_of(id, &a.axis));
        }
        ended
    }

    /// Starts `a`, which waits: None while it must wait for the pass.
    fn begin_aside(&mut self, a: &Aside) -> Result<Option<Stands>, NotYet> {
        let Some(root) = self.lanes.iter().position(|l| l.id == a.root) else {
            return Ok(None);
        };
        let (id, map) = (a.root, self.lanes[root].map);
        if self.summary_chain(root) {
            let whole = |k: usize| self.lanes[k].summaries.is_some() || self.host.over(id);
            let mut chain = (0..self.lanes.len()).filter(|&k| self.lanes[k].root == root);
            return Ok(chain.all(whole).then_some(Stands::Counted));
        }
        let span = Span {
            start: map.first_at(a.axis.start),
            end: map.first_at(a.axis.end),
        };
        // Before the record's first checkpoint, only a chain held at its start derives.
        let recorded = (self.checkpoints(root))
            .is_some_and(|r| self.host.held(id) || r.latest_at(id, span.start).is_some());
        if !recorded && !self.host.over(id) && self.host.consumed(id) < span.end {
            return Ok(None);
        }
        let items = self.list_items(root, &a.axis, span).unwrap_or(0);
        if items > WINDOW_ITEMS_AT_MOST
            || !self.derive_frames(root, span, recorded, Some(&a.axis), None)?
        {
            return Ok(Some(Stands::Counted));
        }
        let derived = self.derive_chain(root, span)?;
        if derived.provisional {
            // Its checkpoint broke, and the pass has yet to come this far.
            self.host.retire(derived.window);
            return Ok(None);
        }
        Ok(Some(Stands::Decodes(derived.window)))
    }

    /// Each lane's density over chain `id`, which reads no more, its buckets over `axis`.
    fn densities_of(&self, id: WindowId, axis: &Range<i64>) -> Vec<Option<Density>> {
        let density = |lane: &super::Lane| {
            let run = self.host.window_run(id, lane.id)?;
            let frontier = match run.over() {
                true => Tick::MAX,
                false => run.start_frontier(),
            };
            let mut density = Density::within(&lane.schema, axis);
            density.grow(run.store().items(), &lane.map, condition, frontier);
            Some(density)
        };
        self.lanes.iter().map(density).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::walk::tests::{
        WIRE, bound, half_broken, opened, recorded, swd, transfer, written,
    };
    use super::super::{Asked, DecodeOptions, Running, WINDOW_ITEMS_AT_MOST};
    use escapement_tickwave_decode::{Id, Item, Setting, Tick};
    use std::ops::Range;

    /// How many transfers the recordings hold, of 48 bits each, a bit every 4 ticks.
    const TRANSFERS: u32 = 2_000;

    fn asked(window: &Range<i64>) -> Asked {
        Asked {
            window: window.clone(),
            width: 1000.0,
            per_second: 1e9,
        }
    }

    /// The axis from inside transfer `from` to inside transfer `to`.
    fn stretch(from: i64, to: i64) -> Range<i64> {
        from * 192 + 50..to * 192 + 50
    }

    /// Runs `r` to where nothing is left to do, as a host does. How many steps that took.
    fn settle(r: &mut Running) -> usize {
        for n in 0..1_000_000 {
            let gave = r.after_step() | r.aside_step();
            if !(r.host.step().unwrap() | gave) {
                return n;
            }
        }
        panic!("it never settles");
    }

    /// Every item of `items` meeting `axis`, with what it holds there: a window's items keep only
    /// the bits in what it derived.
    fn meeting<'a>(items: impl Iterator<Item = &'a Item>, axis: &Range<i64>) -> Vec<(Id, String)> {
        let meets = |s: Tick, e: Option<Tick>| s < axis.end && e.is_none_or(|e| e > axis.start);
        (items.filter(|i| meets(i.start, i.end)))
            .map(|i| {
                let mut i = i.clone();
                for (_, elements) in &mut i.seqs {
                    elements.retain(|e| meets(e.cell.start, Some(e.cell.end)));
                }
                i.seqs.retain(|(_, elements)| !elements.is_empty());
                (i.id, format!("{i:?}"))
            })
            .collect()
    }

    fn aside(r: &Running, axis: &Range<i64>) -> Vec<(Id, String)> {
        let s = r.aside(0, axis).unwrap().expect("a stretch decoded");
        assert!(!s.provisional && !s.to_counts);
        assert!(s.settled >= axis.end, "{} short of {axis:?}", s.settled);
        meeting(s.items.values(), axis)
    }

    /// What a view shown `axis` draws of it.
    fn shown(r: &mut Running, axis: &Range<i64>) -> Vec<(Id, String)> {
        r.ask(&asked(axis)).unwrap();
        settle(r);
        let s = r.source(0, axis);
        assert!(!s.provisional && !s.to_counts);
        meeting(s.items.values(), axis)
    }

    /// Stretches away from the window hold what a view shown each of them would, from the pass and
    /// from a decode record, and one whose checkpoint is broken once the pass is there. The view's
    /// window stays as it was.
    #[test]
    fn a_stretch_aside_holds_what_a_window_there_would() {
        let file = recorded(&swd(TRANSFERS), WIRE, 20_000);
        let wanted = [
            stretch(300, 310),
            stretch(990, 1_010),
            stretch(1_800, 1_803),
        ];
        for (name, file) in [
            ("no record", swd(TRANSFERS)),
            ("a record", file.clone()),
            ("a broken record", half_broken(file)),
        ] {
            let rec = opened(file, None);
            let mut view = bound(&rec, &DecodeOptions::default());
            let mut r = bound(&rec, &DecodeOptions::default());
            let window = stretch(20, 30);
            let before = shown(&mut r, &window);
            assert!(
                r.read_aside(&wanted.clone().map(|axis| (0, axis))),
                "{name}"
            );
            settle(&mut r);
            for axis in &wanted {
                let there = shown(&mut view, axis);
                assert!(there.len() > 10, "{name}: {}", there.len());
                assert_eq!(aside(&r, axis), there, "{name}, {axis:?}");
            }
            let s = r.source(0, &window);
            assert_eq!(meeting(s.items.values(), &window), before, "{name}");
        }
    }

    /// Ahead of the pass and with no record, a stretch waits: what a view draws there meanwhile is
    /// decoded without what came before it.
    #[test]
    fn a_stretch_ahead_of_the_pass_waits_for_it() {
        let rec = opened(swd(TRANSFERS), None);
        let mut r = bound(&rec, &DecodeOptions::default());
        let axis = stretch(1_500, 1_510);
        r.read_aside(&[(0, axis.clone())]);
        let id = r.lanes[0].id;
        while r.host.consumed(id) < axis.end {
            r.aside_step();
            assert!(r.aside(0, &axis).unwrap().is_none());
            assert!(r.host.step().unwrap());
            r.after_step();
        }
        settle(&mut r);
        assert!(aside(&r, &axis).len() > 10);
    }

    /// From the record, a stretch is decoded with no pass, and asked for again it isn't decoded
    /// again.
    #[test]
    fn a_stretch_is_decoded_once_and_without_a_pass_from_a_record() {
        let rec = opened(recorded(&swd(TRANSFERS), WIRE, 20_000), None);
        let mut r = bound(&rec, &DecodeOptions::default());
        settle(&mut r);
        let axis = stretch(1_500, 1_510);
        assert!(r.read_aside(&[(0, axis.clone())]));
        assert!(settle(&mut r) > 0);
        assert!(r.host.held(r.lanes[0].id), "the pass ran");
        assert!(!r.read_aside(&[(0, axis.clone())]));
        assert_eq!(settle(&mut r), 0);
        aside(&r, &axis);
    }

    /// One no longer asked for is let go of, whether it is decoded or half-way, and the others stay.
    #[test]
    fn a_stretch_not_asked_for_is_let_go() {
        let rec = opened(swd(TRANSFERS), None);
        let mut r = bound(&rec, &DecodeOptions::default());
        settle(&mut r);
        let (a, b, c) = (stretch(300, 310), stretch(900, 910), stretch(1_200, 1_210));
        let id = |r: &Running, axis: &Range<i64>| {
            (r.asides.iter().find(|x| x.axis == *axis)).and_then(super::Aside::chain)
        };
        r.read_aside(&[(0, a.clone()), (0, b.clone())]);
        settle(&mut r);
        r.read_aside(&[(0, a.clone()), (0, b.clone()), (0, c.clone())]);
        r.aside_step();
        let (of_a, of_c) = (id(&r, &a).unwrap(), id(&r, &c).unwrap());
        assert!(!r.host.window_settled(of_c), "decoded already");
        assert!(!r.read_aside(&[(0, b.clone())]));
        for w in [of_a, of_c] {
            assert!(r.host.window_run(w, r.lanes[0].id).is_none());
        }
        assert!(r.aside(0, &a).unwrap().is_none());
        assert!(!aside(&r, &b).is_empty());
    }

    /// Under another setting it is decoded again, as the view is.
    #[test]
    fn a_stretch_is_decoded_again_where_its_analysis_is_bound_again() {
        // With no line reset to set the turnaround back.
        let mut bits = vec![false; 8];
        for k in 0..TRANSFERS {
            transfer(&mut bits, true, k % 3 == 0, 0xC, k);
        }
        let rec = opened(written(&[bits]), None);
        let mut r = bound(&rec, &DecodeOptions::default());
        let axis = stretch(1_500, 1_510);
        r.read_aside(&[(0, axis.clone())]);
        settle(&mut r);
        let before = aside(&r, &axis);
        r.rebind(0, &[("turnaround".into(), Setting::Int(2))])
            .unwrap();
        r.aside_step();
        assert!(r.aside(0, &axis).unwrap().is_none(), "of the pass before");
        settle(&mut r);
        let after = aside(&r, &axis);
        assert_ne!(after, before);
        assert_eq!(after, shown(&mut r, &axis));
    }

    /// One with more items than a window decodes has the counts, and says so.
    #[test]
    fn a_stretch_of_too_many_items_has_the_counts() {
        let rec = opened(swd(20_000), None);
        let mut r = bound(&rec, &DecodeOptions::default());
        let axis = 0..rec.length();
        r.read_aside(&[(0, axis.clone())]);
        settle(&mut r);
        let s = r.aside(0, &axis).unwrap().unwrap();
        assert!(s.to_counts);
        assert!(s.density.every(axis.start, axis.end) > WINDOW_ITEMS_AT_MOST);
    }
}
