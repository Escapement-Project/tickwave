//! A capture's errors, as the whole recording over the rows and a decoder's counted row mark them.

use escapement_tickwave_present::decoding::{Common, Hit, Running, SearchFor};
use std::time::{Duration, Instant};

/// Where the errors found so far are, in axis ticks, in order. A decode that takes another's place,
/// as a growing recording is read again, looks for them from the start, and so does one whose
/// reader takes back that they expect some: past where it has come, the marks are those found
/// before.
#[derive(Clone, Debug, Default)]
pub(crate) struct Errors {
    of: Option<Of>,
    pub all: Vec<i64>,
    /// Each lane's own.
    pub lanes: Vec<Vec<i64>>,
    /// The analysis each of `lanes` is of.
    names: Vec<String>,
    /// How far the recording has been looked through; None once it is, or where nothing looks.
    pub searched: Option<i64>,
    before: Option<Before>,
    /// When the decoders were changed since, and how long what was drawn before goes on being
    /// (`DecodeOptions::keeps_drawn`): none stands once the search has them all again or that is
    /// over.
    changed: Option<(Instant, Duration)>,
}

/// The run they are of, how many it had found, how far it had come, and what was expected then.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Of {
    run: u64,
    count: usize,
    through: i64,
    expected: Vec<Common>,
}

/// What was found before the search began again, `to` how far.
#[derive(Clone, Debug)]
struct Before {
    lanes: Vec<Vec<i64>>,
    to: i64,
}

impl Errors {
    /// The decoders are changed now: what was found stands for `most` at most.
    pub(super) fn change(&mut self, most: Duration) {
        self.changed = Some((Instant::now(), most));
    }

    /// Puts what was found where `r`, bound since, has the analyses it was found in: a lane's place
    /// is another one's now where one before it went.
    pub(super) fn move_to(&mut self, r: &Running) {
        let mut was: Vec<(String, Vec<i64>)> =
            (self.names.drain(..)).zip(self.lanes.drain(..)).collect();
        for lane in &r.lanes {
            let name = r.host.name(lane.id);
            let at = was.iter().position(|(n, _)| n == name);
            self.lanes
                .push(at.map_or(vec![], |at| was.swap_remove(at).1));
            self.names.push(name.to_owned());
        }
        self.sort_all();
    }

    fn sort_all(&mut self) {
        self.all = self.lanes.concat();
        self.all.sort_unstable();
    }

    /// Takes in what `r`, run `run`, has found since.
    pub(super) fn take_in(&mut self, r: &Running, run: u64) {
        let search = r.search(SearchFor::Errors);
        if let Some((since, most)) = self.changed {
            if since.elapsed() < most && search.is_none_or(|e| !e.over()) {
                return;
            }
            *self = Self::default();
        }
        let Some(e) = search else {
            return;
        };
        let (count, mut through) = (e.count(), e.through());
        let stands = |was: &Of| {
            (was.run, was.count, was.through) == (run, count, through)
                && was.expected == r.expected()
        };
        if self.of.as_ref().is_some_and(stands) {
            return;
        }
        if let Some(was) = self.of.take() {
            if was.run != run || through < was.through {
                // One that hadn't come as far as the search before it leaves that one's marks.
                let to = self.searched.unwrap_or(was.through);
                let lanes = std::mem::take(&mut self.lanes);
                self.before = (lanes.len() == r.lanes.len()).then_some(Before { lanes, to });
            }
            // Which of those marks are expected by now can't be told.
            if r.expected().iter().any(|of| !was.expected.contains(of)) {
                self.before = None;
            }
        }
        let mut lanes = vec![vec![]; r.lanes.len()];
        for hit in e.rows(None) {
            if let Hit::Item(k, m) = hit {
                lanes[k].push(r.lanes[k].map.axis_saturating(m.start));
            }
        }
        self.before = self.before.take().filter(|b| !e.over() && b.to > through);
        if let Some(before) = &self.before {
            for (lane, old) in lanes.iter_mut().zip(&before.lanes) {
                lane.retain(|&t| t < through);
                lane.extend(old.iter().filter(|&&t| t >= through));
            }
            through = before.to;
        }
        self.lanes = lanes;
        self.names = (r.lanes.iter())
            .map(|l| r.host.name(l.id).to_owned())
            .collect();
        self.sort_all();
        self.of = Some(Of {
            run,
            count,
            through: e.through(),
            expected: r.expected().to_vec(),
        });
        // Full of errors, it looks no further.
        self.searched = (!e.over() || e.full()).then_some(through);
    }
}
