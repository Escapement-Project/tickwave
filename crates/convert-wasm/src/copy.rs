//! A recording's copy as `bundle` puts it together: the start of the file it is of, and a tail of
//! its own.

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;

use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::annotations::{Included, analyses, hand_written, include_order};
use escapement_tickwave_format::auxiliary::place_decode_record;
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_import::input::Input;
use escapement_tickwave_present::keep;
use escapement_tickwave_view::{Bytes, Cache, Recording};

/// What the blocks decoded for a decode record may hold, in bytes, as the command's.
const CACHE: usize = 64 << 20;

#[derive(Clone)]
pub struct Copy {
    of: Arc<dyn Input>,
    /// How many of its bytes the copy starts with.
    pub keep: u64,
    pub tail: Vec<u8>,
}

impl Copy {
    pub fn new(of: Arc<dyn Input>, keep: u64, tail: Vec<u8>) -> Self {
        Self { of, keep, tail }
    }

    fn len(&self) -> u64 {
        self.keep + self.tail.len() as u64
    }

    fn fill(&self, at: u64, into: &mut [u8]) -> Result<(), String> {
        if at
            .checked_add(into.len() as u64)
            .is_none_or(|end| end > self.len())
        {
            return Err(format!("{} bytes from {at} are past its end", into.len()));
        }
        let kept = self.keep.saturating_sub(at).min(into.len() as u64) as usize;
        let (kept, own) = into.split_at_mut(kept);
        if !kept.is_empty() {
            self.of.read_at(at, kept);
        }
        let from = at.max(self.keep) - self.keep;
        own.copy_from_slice(&self.tail[from as usize..][..own.len()]);
        Ok(())
    }

    fn fetch(&self, at: u64, len: u32) -> Result<Vec<u8>, DecodeError> {
        let mut out = vec![0; len as usize];
        self.fill(at, &mut out).map_err(DecodeError::Corrupt)?;
        Ok(out)
    }

    pub fn footer(&self) -> Result<Footer, DecodeError> {
        let len = self.len();
        crate::footer_at(len, |from| self.fetch(from, (len - from) as u32))
    }

    /// It with the decode record `record` in place of the one it holds.
    fn holding(self, footer: &Footer, record: &[u8]) -> Result<Self, DecodeError> {
        let trailer = &footer.trailer;
        let own = self.fetch(trailer.footer_offset, trailer.footer_len)?;
        let new = place_decode_record(&own, footer, Some(record), |at, len| self.fetch(at, len))?;
        let (keep, mut tail) = (self.keep.min(new.keep), self.tail);
        tail.truncate((new.keep - keep) as usize);
        tail.extend_from_slice(&new.tail);
        Ok(Self { keep, tail, ..self })
    }

    /// It with a decode record of the decoders in `files`, its sidecar's, and that record: the first of
    /// `had` that a reader takes all of, else one written now, `reached` then hearing how far the
    /// recording is decoded and how long it is. As it is, where they have no decoder.
    pub fn decoded(
        self,
        files: &BTreeMap<String, String>,
        had: impl IntoIterator<Item = Vec<u8>>,
        reached: &mut dyn FnMut(i64, i64),
    ) -> Result<(Self, Option<Vec<u8>>), String> {
        let footer = self.footer().map_err(|e| e.to_string())?;
        let hand = hand_written(files.keys().map(String::as_str))
            .map_err(|n| format!("the sidecar holds {n} TOML files"))?;
        let hand = &files[hand];
        let included: Vec<Included<'_>> = (include_order(hand).unwrap_or_default().iter())
            .filter_map(|name| files.get_key_value(name))
            .map(|(name, text)| Included { name, text })
            .collect();
        let (tables, problems) = analyses(hand, &included, &footer.header);
        if let Some(problem) = problems.first() {
            return Err(problem.clone());
        }
        if tables.is_empty() {
            return Ok((self, None));
        }
        let recipe = Recipe::from_tables(&tables).map_err(|e| e.to_string())?;
        let bytes: Arc<dyn Bytes> = Arc::new(self.clone());
        let recording = Recording::open(bytes, Cache::new(CACHE)).map_err(|e| e.to_string())?;
        let length = recording.length();
        let recording = Arc::new(recording);
        let kept = keep::record(&recording, &recipe, &registry(), had, &mut |at| {
            reached(at, length);
        });
        let record = kept.map_err(|e| e.to_string())?.record;
        let copy = self.holding(&footer, &record).map_err(|e| e.to_string())?;
        Ok((copy, Some(record)))
    }
}

impl Bytes for Copy {
    fn size(&self) -> io::Result<u64> {
        Ok(self.len())
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.fill(offset, buf).map_err(io::Error::other)
    }
}
