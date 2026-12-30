//! A recording's copy as `bundle` puts it together: the start of the file it is of, and a tail of
//! its own.

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;

use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::annotations::{
    Analysis, Included, analyses, hand_written, include_order,
};
use escapement_tickwave_format::auxiliary::place_decode_record;
use escapement_tickwave_format::decode::{DecodeError, Footer};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::input::Input;
use escapement_tickwave_present::keep;
use escapement_tickwave_view::{Bytes, Cache, Recording};

/// What the blocks decoded for a decode record may hold, in bytes, as the command's.
const CACHE: usize = 64 << 20;

/// What a recording holds besides its data.
pub struct Own {
    /// Its sidecar's, by name.
    pub files: BTreeMap<String, String>,
    pub record: Option<Vec<u8>>,
}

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
        Footer::read(self.len(), |at, len| self.fetch(at, len))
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

    /// It with a decode record of the decoders in `files`, its sidecar's, and that record: `own`'s or
    /// `had` where a reader takes all of it, else one written now, `reached` then hearing how far the
    /// recording is decoded and how long it is. As it is, where they have no decoder.
    ///
    /// The record of a decoder that isn't in the page can't be checked, or made again: `own`'s goes
    /// along as it is while the decoders are those it came with.
    pub fn decoded(
        self,
        files: &BTreeMap<String, String>,
        (own, had): (Own, Option<Vec<u8>>),
        reached: &mut dyn FnMut(i64, i64),
    ) -> Result<(Self, Option<Vec<u8>>), String> {
        let footer = self.footer().map_err(|e| e.to_string())?;
        let (tables, problems) = decoders(files, &footer.header)?;
        let made = match problems.into_iter().next() {
            Some(problem) => Err(problem),
            None if tables.is_empty() => return Ok((self, None)),
            None => self.record(&tables, own.record.clone().into_iter().chain(had), reached),
        };
        let as_it_came =
            || decoders(&own.files, &footer.header).is_ok_and(|(own, _)| own == tables);
        let record = match (made, own.record) {
            (Err(_), Some(record)) if as_it_came() => record,
            (made, _) => made?,
        };
        let copy = self.holding(&footer, &record).map_err(|e| e.to_string())?;
        Ok((copy, Some(record)))
    }

    fn record(
        &self,
        tables: &[Analysis],
        had: impl IntoIterator<Item = Vec<u8>>,
        reached: &mut dyn FnMut(i64, i64),
    ) -> Result<Vec<u8>, String> {
        let recipe = Recipe::from_tables(tables).map_err(|e| e.to_string())?;
        let bytes: Arc<dyn Bytes> = Arc::new(self.clone());
        let recording = Recording::open(bytes, Cache::new(CACHE)).map_err(|e| e.to_string())?;
        let length = recording.length();
        let recording = Arc::new(recording);
        let kept = keep::record(&recording, &recipe, &registry(), had, &mut |at| {
            reached(at, length);
        });
        Ok(kept.map_err(|e| e.to_string())?.record)
    }
}

/// The tables of the decoders in a sidecar's `files`, and what is wrong with them.
fn decoders(
    files: &BTreeMap<String, String>,
    header: &Header,
) -> Result<(Vec<Analysis>, Vec<String>), String> {
    let hand = hand_written(files.keys().map(String::as_str))
        .map_err(|n| format!("the sidecar holds {n} TOML files"))?;
    let hand = &files[hand];
    let included: Vec<Included<'_>> = (include_order(hand).unwrap_or_default().iter())
        .filter_map(|name| files.get_key_value(name))
        .map(|(name, text)| Included { name, text })
        .collect();
    Ok(analyses(hand, &included, header))
}

impl Bytes for Copy {
    fn size(&self) -> io::Result<u64> {
        Ok(self.len())
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.fill(offset, buf).map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_format::auxiliary::placed;

    /// The record of a decoder that the page hasn't goes along as it is with new notes, while the
    /// decoders are those it came with. With others there is none for them, and it says why.
    #[test]
    fn a_record_of_a_decoder_that_is_not_here_goes_along() {
        let recording = include_bytes!("../../../web/fixtures/identify-swd.tickwave");
        let footer = Footer::parse(recording, recording.len() as u64).unwrap();
        let id = &footer.header.content_id;
        let files = |decoder: &str, notes: &str| {
            let hand = format!(
                "format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n\
                 [[decode]]\nid = \"d\"\ndecoder = \"{decoder}\"\nversion = 1\n\
                 inputs = {{ SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }}\n{notes}"
            );
            BTreeMap::from([("r.annotations.toml".to_owned(), hand)])
        };
        let copy = Copy::new(Arc::new(recording.to_vec()), recording.len() as u64, vec![]);
        let decoded = |of: &str, record: Option<Vec<u8>>, new: &BTreeMap<String, String>| {
            let own = Own {
                files: files(of, ""),
                record,
            };
            (copy.clone()).decoded(new, (own, None), &mut |_, _| {})
        };
        let (_, found) = decoded("swd", None, &files("swd", "")).unwrap();
        let note = "[[annotation]]\nid = \"mine\"\nstart = 5\nlabel = \"Mine\"\n";
        let noted = files("ours", note);
        let (kept, record) = decoded("ours", found.clone(), &noted).unwrap();
        assert!(record.is_some() && record == found);
        let there = placed(&kept.footer().unwrap(), |at, len| kept.fetch(at, len)).unwrap();
        assert_eq!(there.unwrap().map(|(_, record)| record).ok(), found);

        for (of, record) in [("theirs", found), ("ours", None)] {
            let why = decoded(of, record, &noted).map(|_| ()).unwrap_err();
            assert!(why.contains("ours"), "{why}");
        }
    }
}
