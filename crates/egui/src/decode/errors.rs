//! A capture's errors, as the whole recording over the rows and a decoder's counted row mark them.

use escapement_tickwave_present::decoding::{Hit, Running, SearchFor};

/// Where the errors found so far are, in axis ticks, in order. A decode that takes another's place,
/// as a growing recording is read again, looks for them from the start: past where it has come, the
/// marks are those the other found.
#[derive(Clone, Debug, Default)]
pub(super) struct Errors {
    /// The run they are of, how many it had found, and how far it had come.
    of: Option<(u64, usize, i64)>,
    pub all: Vec<i64>,
    /// Each lane's own.
    pub lanes: Vec<Vec<i64>>,
    /// How far the recording has been looked through; None once it is, or where nothing looks.
    pub searched: Option<i64>,
    before: Option<Before>,
}

/// What another run found, `to` how far.
#[derive(Clone, Debug)]
struct Before {
    lanes: Vec<Vec<i64>>,
    to: i64,
}

impl Errors {
    /// Takes in what `r`, run `run`, has found since.
    pub(super) fn take_in(&mut self, r: &Running, run: u64) {
        let Some(e) = r.search(SearchFor::Errors) else {
            return;
        };
        let of = (run, e.count(), e.through());
        if self.of == Some(of) {
            return;
        }
        if let Some((_, _, to)) = self.of.filter(|&(was, ..)| was != run) {
            // One that hadn't come as far as the run before it leaves that one's marks.
            let to = self.searched.unwrap_or(to);
            let lanes = std::mem::take(&mut self.lanes);
            self.before = (lanes.len() == r.lanes.len()).then_some(Before { lanes, to });
        }
        let mut lanes = vec![vec![]; r.lanes.len()];
        for hit in e.rows(None) {
            if let Hit::Item(k, m) = hit {
                lanes[k].push(r.lanes[k].map.axis_saturating(m.start));
            }
        }
        let mut through = e.through();
        self.before = self.before.take().filter(|b| !e.over() && b.to > through);
        if let Some(before) = &self.before {
            for (lane, old) in lanes.iter_mut().zip(&before.lanes) {
                lane.retain(|&t| t < through);
                lane.extend(old.iter().filter(|&&t| t >= through));
            }
            through = before.to;
        }
        self.all = lanes.concat();
        self.all.sort_unstable();
        (self.lanes, self.of) = (lanes, Some(of));
        // Full of errors, it looks no further.
        self.searched = (!e.over() || e.full()).then_some(through);
    }
}
