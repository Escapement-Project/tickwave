//! A render's read of one channel over a window: a still image is drawn once, so it reads finer
//! than a view's overview level. A window that holds few enough edges or samples is read from
//! them, exactly; any other from the coarsest overview level with at least `k` buckets a column,
//! each straddling bucket split in proportion; and every item, a block at a time, on request.

use std::cell::Cell;
use std::num::NonZeroU32;
use std::ops::Range;
use std::sync::atomic::AtomicBool;

use crate::cache::Reading;
use crate::columns::{self, AnalogColumns, DigitalColumns, Edges, Grid};
use crate::query::{Drawn, How, put};
use crate::read::{check, index_in};
use crate::recording::{Error, Place, Recording};

/// The items a channel's finest overview bucket holds, by the writers' rule (FORMAT.md,
/// "Overview"): a window holding at most this many a bucket asked for reads its items instead.
const ITEMS_A_BUCKET: u64 = 64;
/// The samples a render's read of every sample takes at once.
const SAMPLES_A_CHUNK: u64 = 1 << 16;

/// How finely `Recording::render_columns` reads a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Oversample {
    /// At least this many overview buckets a column: the coarsest level that has them, or the
    /// finest where none does. A window holding at most `64 × k` edges or samples a column is
    /// read from them instead. 1 asks for the level a view reads.
    By(NonZeroU32),
    /// Every edge or sample, however many: exact, at a cost that follows their count.
    Exact,
}

impl Default for Oversample {
    /// `By(64)`.
    fn default() -> Self {
        Self::By(NonZeroU32::new(64).expect("64 is not 0"))
    }
}

impl Recording {
    /// Channel `channel`'s columns over `window`, `columns` of them a whole window wide, as a
    /// render draws them: the window alone, with an analog channel's single samples where there
    /// are no more than columns, and its fit. `progress` is told the edges or samples read so far
    /// and how many the window holds, after each block's or chunk's worth; an overview read calls
    /// it never. Cancel is checked at the start and at each block read; a cancelled read returns
    /// `Error::Cancelled`.
    pub fn render_columns(
        &self,
        channel: usize,
        window: Range<i64>,
        columns: u32,
        oversample: Oversample,
        cancel: &AtomicBool,
        progress: &dyn Fn(u64, u64),
    ) -> Result<Drawn, Error> {
        check(cancel)?;
        let (window, d) = self.back(channel, window);
        let width = window.end.saturating_sub(window.start).max(1);
        let window = window.start..window.start.saturating_add(width);
        let columns = columns.max(1);
        let g = Grid {
            x0: window.start as f64,
            per: width as f64 / f64::from(columns),
            count: columns as usize,
        };
        let items = self.items_in(&Reading::new(cancel), channel, &window)?;
        let done = Cell::new(0);
        let read = |n: u64| {
            done.set(done.get() + n);
            progress(done.get(), items);
        };
        let r = Reading::new(cancel).with_progress(&read);
        let how = How::Render {
            over: oversample,
            items,
        };
        Ok(self.rendered(channel, &g, &window, &r, how)?.moved(d))
    }

    /// The edges or samples channel `c` holds in `window`.
    fn items_in(&self, r: &Reading, c: usize, window: &Range<i64>) -> Result<u64, Error> {
        match self.places.get(c).ok_or(Error::NoChannel(c))? {
            Place::Digital { .. } => self.edges_between(r, c, window.start, window.end),
            Place::Analog { .. } => {
                let place = self.place_over(r, c, window.clone())?;
                let (i0, i1) = (
                    index_in(c, &place, window.start)?,
                    index_in(c, &place, window.end)?,
                );
                Ok(i1.saturating_sub(i0))
            }
            Place::Unavailable(_) => Ok(0),
        }
    }

    /// The level a render reads channel `c` from on `g`, holding `items` over the window; None
    /// for its edges or samples.
    pub(crate) fn render_level(
        &self,
        c: usize,
        g: &Grid,
        over: Oversample,
        items: u64,
    ) -> Option<usize> {
        let Oversample::By(k) = over else {
            return None;
        };
        let k = u64::from(k.get());
        let budget = ITEMS_A_BUCKET
            .saturating_mul(k)
            .saturating_mul(g.count as u64);
        if items <= budget {
            return None;
        }
        // A burst far denser than the channel's finest level was cut for leaves no level that
        // fine: the finest is the best there is, as a view's `EDGES_AT_MOST` takes it.
        self.level_for(c, g.per / k as f64)
            .or_else(|| self.levels.get(c)?.iter().position(|l| l.covered > 0))
    }

    /// Digital channel `c`'s columns over `span` from every edge, as `digital_span` sets them,
    /// read a block at a time, each in a read of its own: past the cache, which the host bounds,
    /// one block and its edges are held at a time.
    #[expect(
        clippy::too_many_arguments,
        reason = "a channel's span, its place and grid, two buffers and the read"
    )]
    pub(crate) fn render_edges(
        &self,
        c: usize,
        place: &Place,
        g: &Grid,
        span: Range<i64>,
        cols: &mut DigitalColumns,
        piece: &mut DigitalColumns,
        r: &Reading,
    ) -> Result<(), Error> {
        let ends: Vec<i64> = (self.blocks_covering(r, c, span.start, span.end)?.iter())
            .map(|b| b.end)
            .collect();
        let mut at = span.start;
        for to in ends.into_iter().chain([span.end]) {
            let to = to.min(span.end);
            if to <= at {
                continue;
            }
            // A read of its own: `r` would hold every block it decoded until the render ends.
            let block = Reading::new(r.cancel);
            let (initial, ticks) = self.edges_in(&block, c, place, at, to)?;
            let edges = Edges {
                level: initial,
                ticks: &ticks,
            };
            let reached = columns::digital_from_edges_into(g, &edges, at as f64, to as f64, piece);
            put(reached, piece, cols);
            r.read(ticks.len() as u64);
            at = to;
        }
        Ok(())
    }

    /// Analog or derived channel `c`'s ranges over `span` from every sample, as `analog_span`
    /// widens them, read `SAMPLES_A_CHUNK` samples at a time, each chunk's blocks held as one
    /// block's are in `render_edges`.
    pub(crate) fn render_samples(
        &self,
        c: usize,
        place: &Place,
        g: &Grid,
        span: Range<i64>,
        part: &mut AnalogColumns,
        r: &Reading,
    ) -> Result<(), Error> {
        let runs = place.runs().ok_or(Error::NoChannel(c))?;
        let (mut i, last) = (
            index_in(c, place, span.start)?,
            index_in(c, place, span.end)?,
        );
        let mut at = span.start;
        while at < span.end {
            let j = i.saturating_add(SAMPLES_A_CHUNK).min(last);
            let to = match j < last {
                true => runs.tick(j),
                false => span.end,
            };
            let chunk = Reading::new(r.cancel);
            self.analog_span(c, place, g, at..to, None, part, &chunk)?;
            r.read(j - i);
            (at, i) = (to, j);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use escapement_tickwave_bench::{digital_declaration, digital_file_with};
    use escapement_tickwave_format::writer::WriteOptions;

    use super::*;
    use crate::cache::Cache;

    #[test]
    fn a_read_of_every_edge_holds_no_block_past_its_own() {
        let edges: Vec<i64> = (1..200_000).map(|k| k * 5).collect();
        let d = digital_declaration(&["D"], 1_000_000_000, "test", 6);
        let options = WriteOptions::default().with_block_bytes(4096);
        let file = digital_file_with(d, &[edges], 1_000_010, options);
        let rec = Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap();
        let cancel = AtomicBool::new(false);
        let r = Reading::new(&cancel);
        let len = rec.length();
        let place = rec.place_over(&r, 0, 0..len).unwrap();
        let g = Grid {
            x0: 0.0,
            per: len as f64 / 10.0,
            count: 10,
        };
        let blocks = rec.blocks_covering(&r, 0, 0, len).unwrap().len();
        assert!(blocks > 10, "{blocks} blocks");
        let held = r.held();
        let (mut cols, mut piece) = (DigitalColumns::empty(10), DigitalColumns::empty(10));
        rec.render_edges(0, &place, &g, 0..len, &mut cols, &mut piece, &r)
            .unwrap();
        assert_eq!(r.held(), held, "the render's read held its {blocks} blocks");
        assert_eq!(cols.edges.iter().sum::<f64>(), 199_999.0);
    }

    #[test]
    fn a_read_of_every_sample_holds_no_block_past_its_chunks() {
        use escapement_tickwave_format::header::{
            AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
        };
        use escapement_tickwave_format::model::Ratio;
        use escapement_tickwave_format::writer::{Finish, Writer};

        let timebase = Ratio::integer(1_000_000).unwrap();
        let kind = DeclaredKind::analog("V".into(), Ratio::integer(1).unwrap(), AnalogCoding::F32);
        let d = Declaration::new(
            timebase,
            vec![DeclaredChannel::new("V".into(), kind).with_source_name("v".into())],
            vec![SourceHeader::new(
                SourceFormat::Other("test".into()),
                timebase,
            )],
        )
        .with_overview_shift(6);
        let options = WriteOptions::default()
            .with_block_bytes(4096)
            .with_promise_with_items(true);
        let mut w = Writer::new(d, options).unwrap();
        let mut file = w.take_output();
        w.run(0, 0, 0).unwrap();
        for i in 0..200_000u32 {
            w.sample(0, (i % 977) as f32).unwrap();
            file.extend(w.take_output());
        }
        file.extend(w.finish(200_000, &[], Finish::default()).unwrap().tail);
        let rec = Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap();
        let cancel = AtomicBool::new(false);
        let r = Reading::new(&cancel);
        let place = rec.place_over(&r, 0, 0..200_000).unwrap();
        let g = Grid {
            x0: 0.0,
            per: 20_000.0,
            count: 10,
        };
        let blocks = rec.blocks_covering(&r, 0, 0, 200_000).unwrap().len();
        assert!(blocks > 10, "{blocks} blocks");
        let held = r.held();
        let mut part = AnalogColumns {
            min: vec![f64::INFINITY; 10],
            max: vec![f64::NEG_INFINITY; 10],
        };
        rec.render_samples(0, &place, &g, 0..200_000, &mut part, &r)
            .unwrap();
        assert_eq!(r.held(), held, "the render's read held its {blocks} blocks");
        assert_eq!((part.min[0], part.max[9]), (0.0, 976.0));
    }
}
