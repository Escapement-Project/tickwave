//! What was decoded, in a recording that Save or a copy writes: a decode record, as `tickwave decode
//! --record` writes one, so that the file opens with its decoding done. The recording is decoded from
//! end to end for it, as the reader ticks it, so that what it adds to the file is known before the file
//! is written, or as the file is, where the decoders have changed since.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use eframe::egui;
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::view::readouts::format_bytes;
use escapement_tickwave_egui::view::{Bytes, Cache, Recording};
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::auxiliary::{decode_place, placed};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_present::keep;
use escapement_tickwave_words::tr;

use super::saving::Output;
use super::{Document, Home, message};
use crate::annotation_bundle;
use crate::sidecar::Sidecar;
use crate::source::Source;

/// What the blocks decoded for a record may hold, in bytes, as the command's.
const CACHE: usize = 64 << 20;

/// A record, and the decoders it is of.
pub struct Known {
    pub record: Vec<u8>,
    of: Recipe,
}

/// How many bytes the record had that a recording was opened with, and the decoders it is of.
#[derive(Clone, PartialEq)]
pub struct Held {
    bytes: u64,
    of: Recipe,
}

impl Held {
    /// That of the recording of `footer`, whose notes are `sidecar`.
    pub fn read(footer: &Footer, sidecar: &Sidecar) -> Option<Self> {
        let place = decode_place(footer)?.ok()?;
        let tables = annotations::analyses(&sidecar.hand, &sidecar.included(), &footer.header).0;
        Some(Self {
            bytes: place.length,
            of: Recipe::from_tables(&tables).unwrap_or_default(),
        })
    }
}

/// What a document keeps of it.
pub struct Decoded {
    /// What is written is to have one.
    on: bool,
    held: Option<Held>,
    /// The one made last, or found to hold still.
    known: Option<Arc<Known>>,
    pass: Option<Pass>,
    /// Why there is none, and the text that had its decoders.
    why: Option<(String, String)>,
    pub registry: Arc<Registry>,
}

/// A decode under way. Dropped, it ends at the next bytes it reads.
struct Pass {
    /// The text that has its decoders.
    hand: String,
    far: Arc<Far>,
    answer: Pending<Result<Option<Known>, String>>,
}

#[derive(Default)]
struct Far {
    percent: AtomicU64,
    stop: AtomicBool,
}

impl Far {
    /// It has reached the tick `at` of `length`. Whether there is something else to say.
    fn reach(&self, at: i64, length: i64) -> bool {
        let percent = 100 * i128::from(at) / i128::from(length.max(1));
        let percent = percent.clamp(0, 99) as u64;
        self.percent.swap(percent, Ordering::Relaxed) != percent
    }

    fn words(&self) -> String {
        match self.percent.load(Ordering::Relaxed) {
            0 => tr!("Decoding").to_owned(),
            percent => tr!("Decoding, {percent} %", percent),
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.far.stop.store(true, Ordering::Relaxed);
    }
}

/// The bytes of a recording, until its decode is to stop.
struct Until(Arc<dyn Bytes>, Arc<Far>);

impl Bytes for Until {
    fn size(&self) -> io::Result<u64> {
        self.0.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        match self.1.stop.load(Ordering::Relaxed) {
            true => Err(io::Error::other("the decode was stopped")),
            false => self.0.read_at(offset, buf),
        }
    }
}

impl Decoded {
    pub fn new(held: Option<Held>) -> Self {
        Self {
            on: held.is_some(),
            held,
            known: None,
            pass: None,
            why: None,
            registry: Arc::new(registry()),
        }
    }

    /// How many bytes it adds to a file with the decoders `recipe`, where that is known.
    fn adds(&self, recipe: &Recipe) -> Option<u64> {
        let known = self.known.as_ref().filter(|known| known.of == *recipe);
        let held = self.held.as_ref().filter(|held| held.of == *recipe);
        (known.map(|known| known.record.len() as u64)).or(held.map(|held| held.bytes))
    }

    fn far(&self) -> Option<String> {
        self.pass.as_ref().map(|pass| pass.far.words())
    }
}

/// What a decode reads.
struct Reads {
    capture: Source,
    hand: String,
    sidecar: Arc<Sidecar>,
    /// The notes in the recording's own file, where it has them.
    own: Option<Arc<Sidecar>>,
    known: Option<Arc<Known>>,
    registry: Arc<Registry>,
}

impl Reads {
    /// The record of its decoders, None where it has none. That of a decoder that isn't loaded can't be
    /// checked, or made again: it goes along as it is while the decoders are those it came with.
    fn record(self, far: &Arc<Far>, ctx: &egui::Context) -> Result<Option<Known>, String> {
        let bytes = self.capture.bytes().map_err(message)?;
        let footer = annotation_bundle::footer(&*bytes).map_err(message)?;
        let of = |hand: &str, sidecar: &Sidecar| {
            annotations::analyses(hand, &sidecar.included(), &footer.header)
        };
        let (tables, problems) = of(&self.hand, &self.sidecar);
        if tables.is_empty() && problems.is_empty() {
            return Ok(None);
        }
        let read = |at, len| annotation_bundle::read(&*bytes, at, len);
        let own = placed(&footer, read).map_err(message)?.and_then(Result::ok);
        let own = own.map(|(_, record)| record);
        let recipe = Recipe::from_tables(&tables).map_err(message);
        let made = match problems.into_iter().next() {
            Some(problem) => Err(problem),
            None => (recipe.clone())
                .and_then(|recipe| self.made(&recipe, own.clone(), &bytes, (&footer, far, ctx))),
        };
        let as_it_came = |sidecar: &Arc<Sidecar>| of(&sidecar.hand, sidecar).0 == tables;
        let record = match (made, own) {
            (Err(_), Some(record)) if self.own.as_ref().is_some_and(as_it_came) => record,
            (made, _) => made?,
        };
        let of = recipe.unwrap_or_default();
        Ok(Some(Known { record, of }))
    }

    /// The one known or the file's `own` where that still holds for `recipe`, else one written now.
    fn made(
        &self,
        recipe: &Recipe,
        own: Option<Vec<u8>>,
        bytes: &Arc<dyn Bytes>,
        (footer, far, ctx): (&Footer, &Arc<Far>, &egui::Context),
    ) -> Result<Vec<u8>, String> {
        let until = Until(Arc::clone(bytes), Arc::clone(far));
        let recording = Recording::open(Arc::new(until), Cache::new(CACHE)).map_err(message)?;
        let length = footer.header.length;
        let had = self.known.iter().map(|known| known.record.clone());
        let mut reached = |at| {
            #[cfg(test)]
            crate::testing::pass_gate(ctx);
            if far.reach(at, length) {
                ctx.request_repaint();
            }
        };
        let had = had.chain(own);
        keep::record(
            &Arc::new(recording),
            recipe,
            &self.registry,
            had,
            &mut reached,
        )
        .map(|kept| kept.record)
        .map_err(message)
    }
}

/// Whether what was decoded goes along, and what there is to say of that: what it adds to the file, how
/// far the decode is, or why there is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Too {
    pub on: bool,
    pub says: String,
}

/// What waits for the record that is to go into it.
pub struct Waits {
    path: PathBuf,
    output: Output,
    over: bool,
}

impl Document {
    /// What there is to say of it, with the decoders `recipe`.
    pub fn decoded_too(&self, recipe: &Recipe) -> Too {
        let decoded = &self.decoded;
        let says = || {
            if let Some((why, _)) = decoded.why.as_ref().filter(|(_, hand)| *hand == self.hand) {
                return tr!("It can't be decoded: {why}", why);
            }
            let adds = |bytes| tr!("Adds {size}", size = format_bytes(bytes));
            (decoded.far())
                .or_else(|| decoded.adds(recipe).map(adds))
                .unwrap_or_else(|| tr!("Decoded as it's saved").to_owned())
        };
        Too {
            on: decoded.on,
            says: if decoded.on { says() } else { String::new() },
        }
    }

    /// Has it go along, or not. The recording is decoded for it at once, where it hasn't been with the
    /// decoders `recipe`. What waited for that is written without, where it isn't to go.
    pub fn set_decoded_too(&mut self, ctx: &egui::Context, on: bool, recipe: &Recipe) {
        self.decoded.on = on;
        if on {
            if self.decoded.adds(recipe).is_none() {
                self.decode(ctx);
            }
            return;
        }
        self.decoded.pass = None;
        if let Some(Waits { path, output, over }) = self.waits.take() {
            self.write_with(ctx, (path, over), output, None);
        }
    }

    /// Writes `output` at `path`, as `write` does, with what was decoded in it, once it is.
    pub(super) fn write_decoded(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        output: Output,
        over: bool,
    ) {
        (self.problem, self.notice) = (None, None);
        self.waits = Some(Waits { path, output, over });
        if self.decoded.pass.is_none() {
            self.decode(ctx);
        }
    }

    /// Whether what is written as `output` has it.
    pub(super) fn has_decoded(&self, output: Output) -> bool {
        self.decoded.on && matches!(output, Output::Recording | Output::RecordingCopy)
    }

    /// How far the stretch being written is, or the decode that something waits for before it's
    /// written.
    pub fn write_line(&self) -> Option<String> {
        let decode = || self.waits.as_ref().and_then(|_| self.decoded.far());
        (self.cutting.as_ref().map(|progress| progress.line())).or_else(decode)
    }

    /// What `write_line` is of isn't written.
    pub fn cancel_write(&mut self) {
        if let Some(progress) = self.cutting.take() {
            progress.cancel();
            self.pending = None;
        }
        if self.waits.take().is_some() {
            self.decoded.pass = None;
        }
    }

    fn decode(&mut self, ctx: &egui::Context) {
        let in_it = matches!(self.home, Home::Recording { .. });
        let reads = Reads {
            capture: self.capture.clone(),
            hand: self.hand.clone(),
            sidecar: Arc::clone(&self.standing),
            own: in_it.then(|| Arc::clone(&self.baseline)),
            known: self.decoded.known.clone(),
            registry: Arc::clone(&self.decoded.registry),
        };
        let far = Arc::new(Far::default());
        let (reached, repaints) = (Arc::clone(&far), ctx.clone());
        let job = move || reads.record(&reached, &repaints);
        self.decoded.why = None;
        match Pending::spawn(ctx, "tickwave decode record", job) {
            Ok(answer) => {
                self.decoded.pass = Some(Pass {
                    hand: self.hand.clone(),
                    far,
                    answer,
                });
            }
            Err(error) => self.undecoded(message(error), self.hand.clone()),
        }
    }

    /// Takes in the record, once there is one, and writes what waited for it.
    pub(super) fn poll_decoded(&mut self, ctx: &egui::Context) {
        let pass = self.decoded.pass.as_ref();
        let Some(answer) = pass.and_then(|pass| pass.answer.poll()) else {
            return;
        };
        let of = (self.decoded.pass.take())
            .map_or_else(String::new, |mut pass| std::mem::take(&mut pass.hand));
        // One begun before the text was changed may be of other decoders: it's looked at again, and
        // taken where it isn't.
        let again = self.waits.is_some() && of != self.hand;
        let known = match answer.unwrap_or_else(|_| Err("the decode stopped".to_owned())) {
            Ok(known) => known.map(Arc::new),
            Err(_) if again => None,
            Err(why) => return self.undecoded(why, of),
        };
        if known.is_some() {
            self.decoded.known.clone_from(&known);
        }
        if again {
            return self.decode(ctx);
        }
        if let Some(Waits { path, output, over }) = self.waits.take() {
            self.write_with(ctx, (path, over), output, known);
        }
    }

    /// There is none of the text `hand`, for `why`: nothing is written without a word of that.
    fn undecoded(&mut self, why: String, hand: String) {
        if self.waits.take().is_some() {
            self.problem = Some(tr!(
                "Not saved, as it can't be decoded: {why}. To save it without, take the tick off What \
                 was decoded too.",
                why
            ));
        }
        self.decoded.why = Some((why, hand));
    }
}

#[cfg(test)]
mod tests;
