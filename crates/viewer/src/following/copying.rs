//! The copy of a recording that another program is still writing, made record by record as they
//! come: a writer of the viewer's own, whose snapshots a live view reads.

use std::collections::VecDeque;
use std::io;

use escapement_tickwave_egui::view::Bytes;
use escapement_tickwave_format::decode::BlockChannel;
use escapement_tickwave_format::header::Declaration;
use escapement_tickwave_format::mapping::Mapping;
use escapement_tickwave_format::model::{Break, Gap};
use escapement_tickwave_format::reader::{Ending, Event, ReadBlock, Reader};
use escapement_tickwave_format::snapshot::Snapshot;
use escapement_tickwave_format::writer::{WriteError, WriteOptions, Writer};

/// The zstd level of what the copy compresses itself, which goes with it: a fast one.
const LEVEL: i32 = 3;

/// Why no more of a recording can be copied, in words that follow "Stopped: ".
pub type Error = Box<dyn std::error::Error + Send + Sync>;

const NEWER: &str = "it holds what this version can't read";

#[derive(Default)]
pub struct Copier {
    reader: Reader,
    /// None until the recording's declaration, its first record, is read.
    copy: Option<Copy>,
    /// The footer was read.
    finished: bool,
}

struct Copy {
    writer: Writer,
    maps: Vec<Mapping>,
    /// Each channel's gaps and runs that came before their place: a writer takes a gap before the
    /// edges after it, and the file lists it once its block is closed.
    gaps: Vec<VecDeque<Gap>>,
    runs: Vec<VecDeque<Break>>,
    /// The channels whose writer has a block open: a flush closes that at its tick, which can be
    /// past where the recording's own ends.
    open: Vec<bool>,
    known: i64,
    /// How far the data goes that was copied.
    end: i64,
    annotations: Vec<Annotation>,
}

/// One of the recording's own annotations: what wrote it, and its line of JSON.
pub type Annotation = (String, String);

pub fn writer(d: Declaration) -> Result<Writer, WriteError> {
    Writer::new(d, WriteOptions::default().with_level(LEVEL))
}

impl Copier {
    pub fn started(&self) -> bool {
        self.copy.is_some()
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    /// How long the copy is.
    pub fn length(&self) -> i64 {
        self.copy.as_ref().map_or(0, |c| c.end.max(c.known))
    }

    /// What the recording says of itself.
    pub fn declaration(&self) -> Option<&Declaration> {
        self.copy.as_ref().map(|c| c.writer.declaration())
    }

    /// The annotations copied since they were last taken.
    pub fn take_annotations(&mut self) -> Vec<Annotation> {
        (self.copy.as_mut()).map_or_else(Vec::new, |c| std::mem::take(&mut c.annotations))
    }

    /// The copy as it stands. What it covers is in the file once `write` wrote it.
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.copy.as_ref().map(|c| c.writer.snapshot())
    }

    /// Reads the file's next `bytes`; `file` is all there is of it, which a block is copied from.
    pub fn feed(&mut self, bytes: &[u8], file: &dyn Bytes) -> Result<(), Error> {
        self.reader.feed(bytes);
        while let Some(event) = self.reader.next_event()? {
            self.take(event, file)?;
        }
        Ok(())
    }

    /// The byte that the record under way starts at.
    pub fn at(&self) -> u64 {
        match self.reader.end() {
            Ok(Ending::CutOff { at }) => at,
            _ => self.reader.position(),
        }
    }

    /// The byte that the last record read starts at, one refused too.
    pub fn last_at(&self) -> u64 {
        self.reader.record_at()
    }

    /// Writes what the copy has to be written.
    pub fn write(&mut self, out: &mut dyn io::Write) -> io::Result<()> {
        let Some(copy) = &mut self.copy else {
            return Ok(());
        };
        while copy.writer.pending() {
            out.write_all(&copy.writer.take_output())?;
        }
        out.write_all(&copy.writer.take_output())
    }

    #[cfg(test)]
    pub fn into_writer(self) -> Writer {
        self.copy.expect("started").writer
    }

    fn take(&mut self, event: Event, file: &dyn Bytes) -> Result<(), Error> {
        let event = match event {
            Event::Declaration(d) => {
                self.copy = Some(Copy::of(*d)?);
                return Ok(());
            }
            event => event,
        };
        // The reader gives the declaration first.
        let Some(copy) = &mut self.copy else {
            return Err(NEWER.into());
        };
        match event {
            Event::Gap { channel, gap } => copy.gaps[channel].push_back(gap),
            Event::Run { channel, run } => copy.runs[channel].push_back(run),
            Event::Block(block) => copy.block(&block, file)?,
            Event::KnownThrough { tick } => {
                for c in 0..copy.gaps.len() {
                    copy.gaps_before(c, tick)?;
                }
                copy.writer.flush(tick)?;
                copy.known = tick;
            }
            Event::Annotation(a) => copy.annotate(&a.source, &a.line)?,
            // The lines of any other part came before it, one by one.
            Event::Part {
                part, covers: 0, ..
            } => {
                for line in part.lines() {
                    copy.annotate(&part.source, line)?;
                }
            }
            Event::UnreadBlock(_) | Event::UnreadOverviewBlock(_) => return Err(NEWER.into()),
            Event::Footer(_) => self.finished = true,
            // The overview, the pages and the parts: the copy's writer makes its own.
            _ => {}
        }
        Ok(())
    }
}

impl Copy {
    fn of(d: Declaration) -> Result<Self, Error> {
        let n = d.channels.len();
        let maps = d.mappings().ok_or(NEWER)?;
        Ok(Self {
            writer: writer(d)?,
            maps,
            gaps: vec![VecDeque::new(); n],
            runs: vec![VecDeque::new(); n],
            open: vec![false; n],
            known: 0,
            end: 0,
            annotations: Vec::new(),
        })
    }

    fn annotate(&mut self, source: &str, line: &str) -> Result<(), Error> {
        (self.writer).carried_annotation(source, serde_json::from_str(line)?)?;
        self.annotations.push((source.into(), line.into()));
        Ok(())
    }

    /// Hands on channel `c`'s gaps that start before `to` on the axis.
    fn gaps_before(&mut self, c: usize, to: i64) -> Result<(), Error> {
        let map = self.maps[c];
        while let Some(&gap) = self.gaps[c]
            .front()
            .filter(|g| map.axis_saturating(g.from) < to)
        {
            self.writer.gap(c, gap)?;
            self.gaps[c].pop_front();
            self.open[c] = true;
        }
        Ok(())
    }

    /// Copies `block` as it is, still compressed, or where a gap or a run stands among its edges or
    /// its samples, what it holds.
    fn block(&mut self, block: &ReadBlock, file: &dyn Bytes) -> Result<(), Error> {
        let (c, head) = (block.head.channel as usize, &block.head);
        let start = match self.open[c] {
            true => head.start.max(self.known),
            false => head.start,
        };
        if start >= head.end {
            return Ok(());
        }
        let whole = match &block.data {
            BlockChannel::Digital { .. } => self.edges(c, block)?,
            BlockChannel::Analog {
                first_index,
                values,
            } => self.samples(c, *first_index, values.len() as u64, block)?,
        };
        if whole {
            let mut frame = vec![0; block.frame_len as usize];
            file.read_at(block.frame_offset, &mut frame)?;
            let span = start..head.end;
            (self.writer).copy_block(c, span, &frame, head.decoded_length)?;
        }
        self.open[c] = !whole;
        self.gaps_before(c, head.end)?;
        self.writer.promise_channel(c, head.end)?;
        self.end = self.end.max(head.end);
        Ok(())
    }

    /// Hands on the gaps before a block of edges, and where another is among them, the edges with
    /// it. Whether the block is still to be copied whole.
    fn edges(&mut self, c: usize, block: &ReadBlock) -> Result<bool, Error> {
        let map = self.maps[c];
        let edges = block.data.source_ticks().unwrap_or_default();
        let first = edges.first().copied().unwrap_or(i64::MAX);
        let ends_in = |g: &&Gap| map.axis_saturating(g.to) < block.head.end;
        let before = self.gaps[c].iter().take_while(ends_in);
        let n = before.clone().count();
        if before.clone().all(|g| g.to < first) {
            for gap in self.gaps[c].drain(..n) {
                self.writer.gap(c, gap)?;
            }
            return Ok(true);
        }
        for &edge in edges.iter() {
            while let Some(&gap) = self.gaps[c].front().filter(|g| g.from < edge) {
                self.writer.gap(c, gap)?;
                self.gaps[c].pop_front();
            }
            self.writer.edge(c, edge)?;
        }
        Ok(false)
    }

    /// `edges`, for the `n` samples of a block, the first the channel's sample `first`, and the runs
    /// they begin.
    fn samples(&mut self, c: usize, first: u64, n: u64, block: &ReadBlock) -> Result<bool, Error> {
        let inside = |r: &Break| r.index > first && r.index < first + n;
        if !self.runs[c].iter().any(inside) {
            if n > 0 {
                self.runs_to(c, first)?;
            }
            return Ok(true);
        }
        let BlockChannel::Analog { values, .. } = &block.data else {
            return Ok(true);
        };
        for (index, i) in (first..first + n).zip(0..) {
            self.runs_to(c, index)?;
            let Some(value) = values.get(i) else { break };
            self.writer.sample(c, value)?;
        }
        Ok(false)
    }

    /// Begins channel `c`'s runs up to the one that sample `index` begins.
    fn runs_to(&mut self, c: usize, index: u64) -> Result<(), Error> {
        while let Some(run) = self.runs[c].front().filter(|r| r.index <= index) {
            (self.writer).run_at(c, run.tick, run.phase, run.lost)?;
            self.runs[c].pop_front();
        }
        Ok(())
    }
}
