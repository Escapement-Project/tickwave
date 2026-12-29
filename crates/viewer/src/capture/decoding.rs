//! A capture's decode: the decoders bound to it, what their opener reads and the record line.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui;
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_egui::view::format::annotations::Analysis;
use escapement_tickwave_egui::view::shape::ChannelShape;
use escapement_tickwave_egui::view::{Cache, Recording};
use escapement_tickwave_egui::{
    BindFailure, Decode, DecodeOptions, DecodeState, Expected, Palette, Progress, Reached,
};

use super::annotating::Viewed;
use crate::capture_list::Shaping;
use crate::following::Copied;
use crate::read;
use crate::sidecar::Sidecar;
use crate::source::Source;

const DECODE_CACHE_BYTES: usize = 64 << 20;
/// The keys that move a grip or a trim bar of a shaped capture's rows while held.
const SHAPING_KEYS: [egui::Key; 4] = [
    egui::Key::ArrowLeft,
    egui::Key::ArrowRight,
    egui::Key::Home,
    egui::Key::End,
];

/// What the decode's opener reads in place of the file it started with.
#[derive(Clone)]
enum Instead {
    /// What there is by now of a recording followed.
    Copy(Arc<Copied>),
    /// The finished recording of one followed.
    Finished(Source),
}

/// The recording a decode reads, and the sidecar over it.
type Read = Result<(Recording, Option<Arc<Sidecar>>), BindFailure>;

/// `decode` has read all of the recording it opened, or can't.
fn read_all(decode: &Decode) -> bool {
    match decode.progress() {
        Progress::Running(reached) => reached.iter().all(Reached::over) && !decode.busy(),
        Progress::Refused(_) => true,
        _ => false,
    }
}

/// The decode of the capture's recording, where it has decoders.
#[derive(Default)]
pub(super) struct Decoding {
    pub(super) problem: Option<String>,
    pub(super) decode: Option<(Decode, DecodeState)>,
    /// The decoders to open in a decode started, by their ids (`opened`).
    open: Vec<String>,
    /// The errors to expect in a decode started (`expected`).
    expect: Vec<Expected>,
    /// Those the sidecar names, as last saved, or as the capture opened with it.
    pub(super) expect_saved: Vec<Expected>,
    /// Those the document has, or is to have once it's read.
    pub(super) expect_written: Vec<Expected>,
    /// The decode's record line has been shown: its row stays until another decode starts, so
    /// nothing moves under the reader as it comes and goes.
    record_shown: bool,
    /// The decoders as last bound or written into the document: a change the reader makes in
    /// the decoder dialog differs from it, and goes into the document's `[[decode]]` tables.
    pub(super) recipe: Recipe,
    /// The sidecar's `[[decode]]` tables as last saved, or as the capture opened with it.
    pub(super) saved: Arc<Vec<Analysis>>,
    /// The decoders they may name.
    registry: Arc<Registry>,
    /// The shape the decode's opener reads the recording with each time it opens it, by channel
    /// index: the shaped capture's, once it settles (`take_shape`). A name typed in the list
    /// renames nothing in the recording, so a channel keeps its shape.
    shape: Arc<Mutex<Vec<ChannelShape>>>,
    instead: Arc<Mutex<Option<Instead>>>,
    /// The recording has grown since the decoders last read it.
    grown: bool,
    /// They read it again here, beside the decode shown, since then.
    later: Option<(Decode, Instant)>,
    /// When they may read it again.
    rested: Option<Instant>,
    /// How many decodes have started, or started again in place.
    #[cfg(test)]
    pub(super) starts: usize,
}

impl Decoding {
    /// No decode yet, `saved` the sidecar's tables and `problem` why others weren't read, `expected`
    /// the errors it says are.
    pub(super) fn new(
        saved: Vec<Analysis>,
        problem: Option<String>,
        expected: Vec<Expected>,
    ) -> Self {
        Self {
            problem,
            saved: Arc::new(saved),
            expect: expected.clone(),
            expect_saved: expected.clone(),
            expect_written: expected,
            registry: Arc::new(registry()),
            ..Self::default()
        }
    }

    /// The decoders read what there is by now of a recording followed, whose copy is `copy`.
    pub(super) fn follow(&self, copy: Arc<Copied>) {
        self.read_instead(Instead::Copy(copy));
    }

    /// The recording has grown: the decoders read it again.
    pub(super) fn grew(&mut self) {
        self.grown = true;
    }

    /// Has the decoders read a recording that has grown, called every frame: once they have, what
    /// they read takes the place of what is shown.
    pub(super) fn keep_up(&mut self, ctx: &egui::Context) {
        let Some((decode, state)) = &mut self.decode else {
            self.later = None;
            return;
        };
        if let Some((later, began)) = self.later.take() {
            // Taken before it draws what is drawn, the rows would show counts for a moment.
            if !read_all(&later) || !decode.matched_by(&later) {
                self.later = Some((later, began));
                return;
            }
            self.rested = Some(read::rest(began));
            if later.failure().is_none() {
                decode.take_over(later, state);
            }
        }
        if self.grown && read_all(decode) && !read::resting(ctx, self.rested) {
            self.grown = false;
            self.later = Some((decode.again(), Instant::now()));
        }
    }

    /// The recording followed is `source` now, finished, which `opened` was opened with, and has no
    /// decoders of its own: these read on in it.
    pub(super) fn finish(&mut self, source: &Source, opened: Self) {
        self.read_instead(Instead::Finished(source.clone()));
        (self.problem, self.saved, self.recipe) = (opened.problem, opened.saved, opened.recipe);
        (self.expect_saved, self.expect_written) = (opened.expect_saved, opened.expect_written);
        if let Some((decode, _)) = &self.decode {
            decode.set_recorded(self.saved_recipe());
        }
        (self.grown, self.later, self.rested) = (true, None, None);
    }

    fn read_instead(&self, instead: Instead) {
        *self.instead.lock().unwrap_or_else(|e| e.into_inner()) = Some(instead);
    }

    /// The decoders as they are, none where nothing decodes.
    pub(super) fn running(&self) -> Recipe {
        (self.decode.as_ref()).map_or_else(Recipe::default, |(decode, _)| decode.recipe())
    }

    pub(super) fn registry(&self) -> Arc<Registry> {
        Arc::clone(&self.registry)
    }

    /// The decoders opened, by their ids: every row of each shows.
    pub(super) fn opened(&self) -> &[String] {
        (self.decode.as_ref()).map_or(&self.open, |(_, state)| state.opened())
    }

    pub(super) fn open(&mut self, open: Vec<String>) {
        if let Some((_, state)) = &mut self.decode {
            state.open(open.clone());
        }
        self.open = open;
    }

    /// The errors the reader expects.
    pub(super) fn expected(&self) -> &[Expected] {
        (self.decode.as_ref()).map_or(&self.expect, |(_, state)| state.expected())
    }

    /// The reader expects other errors than the sidecar says, in whatever order.
    pub(super) fn expects_otherwise(&self) -> bool {
        let (mine, saved) = (self.expected(), &self.expect_saved);
        mine.len() != saved.len() || !mine.iter().all(|e| saved.contains(e))
    }

    pub(super) fn expect(&mut self, expected: Vec<Expected>) {
        if let Some((_, state)) = &mut self.decode {
            state.expect(expected.clone());
        }
        self.expect = expected;
    }

    /// The sidecar's, none where they can't be read.
    pub(super) fn saved_recipe(&self) -> Recipe {
        Recipe::from_tables(&self.saved).unwrap_or_default()
    }

    /// The decoders the recording's tables may name are `registry`'s.
    pub(super) fn take_registry(&mut self, registry: &Arc<Registry>) {
        if Arc::ptr_eq(&self.registry, registry) {
            return;
        }
        self.registry = Arc::clone(registry);
        if let Some((decode, state)) = &mut self.decode {
            decode.set_registry(state, (**registry).clone());
        }
    }

    /// Opens the recording `source` holds as the decoders read it, in the shape the reader has given
    /// it, with the sidecar the viewer reads as it opens, not as this was asked for.
    pub(super) fn opener(&self, source: &Source, viewed: &Viewed) -> impl Fn() -> Read + use<> {
        let (source, viewed) = (source.clone(), Arc::clone(viewed));
        let (shape, instead) = (Arc::clone(&self.shape), Arc::clone(&self.instead));
        move || {
            let instead = instead.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let bytes = match instead {
                None => source.bytes()?,
                Some(Instead::Copy(copy)) => copy.finished()?,
                Some(Instead::Finished(source)) => source.bytes()?,
            };
            let mut recording = Recording::open(bytes, Cache::new(DECODE_CACHE_BYTES))?;
            let sidecar = viewed.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(sidecar) = &sidecar {
                recording = recording.with_sidecar(&sidecar.hand, &sidecar.included())?;
            }
            let shape = shape.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if !shape.is_empty() {
                recording = recording.shaped(&shape)?;
            }
            Ok((recording, sidecar))
        }
    }

    /// Starts a decode of `recipe` over the recording `source` holds, with the sidecar `viewed` holds
    /// as it opens.
    pub(super) fn start(
        &mut self,
        ctx: &egui::Context,
        source: &Source,
        viewed: &Viewed,
        recipe: Recipe,
    ) {
        #[cfg(test)]
        let path = source.path();
        let open = self.opener(source, viewed);
        self.recipe = recipe.clone();
        #[cfg(test)]
        {
            self.starts += 1;
        }
        let decode = Decode::start(
            ctx,
            DecodeOptions::default(),
            (*self.registry).clone(),
            recipe,
            move || {
                let (recording, _sidecar) = open()?;
                #[cfg(test)]
                super::tests::opened(&path, _sidecar.as_deref());
                Ok(Arc::new(recording))
            },
        );
        let mut state = DecodeState::default();
        state.enable_modules(true);
        state.open(self.opened().to_vec());
        state.expect(self.expected().to_vec());
        self.decode = Some((decode, state));
        self.record_shown = false;
    }

    /// Binds the decode again in place (`Decode::restart`): its opener reads the sidecar and the
    /// shape as they are now, and the shelf, the dialog and what the decode started with stay. The
    /// item selected stays where the recording opened now holds it.
    pub(super) fn restart(&mut self) {
        if let Some((decode, state)) = &mut self.decode {
            #[cfg(test)]
            {
                self.starts += 1;
            }
            decode.restart(state);
        }
    }

    /// The decode reads the shaped capture as Save's recording holds it: where the shape differs
    /// from the one it read with, it binds again with it, but not while a drag is under way or a
    /// key that moves a grip or a trim bar is held. A drag or a held key restarts it once, as it
    /// ends, wherever the focus is by then, and a typed Time as it lands.
    pub(super) fn take_shape(&mut self, ctx: &egui::Context, shaping: &Shaping, channels: usize) {
        let mut shape = shaping.as_saved();
        shape.retain(|s| s.channel < channels);
        let held = ctx.dragged_id().is_some()
            || ctx.input(|i| SHAPING_KEYS.iter().any(|&k| i.key_down(k)));
        let mut read = self.shape.lock().unwrap_or_else(|e| e.into_inner());
        if held || *read == shape {
            return;
        }
        *read = shape;
        drop(read);
        self.restart();
    }

    /// What the shaping does to the channels, as the decode reads them (`take_shape`).
    pub(super) fn shape(&self) -> Vec<ChannelShape> {
        self.shape.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    #[cfg(test)]
    pub(super) fn set_shape(&self, shape: Vec<ChannelShape>) {
        *self.shape.lock().unwrap_or_else(|e| e.into_inner()) = shape;
    }

    /// After a Discard, the decode takes the decoders the sidecar's `[[decode]]` tables give, none
    /// where it has none, starting again where the reader had changed them; `recipe` takes them too,
    /// so nothing is written back. Where the decoders are the sidecar's, it starts again only where
    /// the aliases changed, as after any change.
    pub(super) fn take_back(
        &mut self,
        ctx: &egui::Context,
        source: &Source,
        viewed: &Viewed,
        aliases: bool,
        tables: &[Analysis],
    ) {
        self.expect_written = self.expect_saved.clone();
        self.expect(self.expect_saved.clone());
        let Some((decode, _)) = &self.decode else {
            return;
        };
        let recipe = Recipe::from_tables(tables).unwrap_or_else(|error| {
            self.problem = Some(error.to_string());
            Recipe::default()
        });
        let bound = decode.recipe();
        if bound != recipe {
            self.start(ctx, source, viewed, recipe);
        } else if aliases {
            self.start(ctx, source, viewed, bound);
        }
    }

    /// The decode record line, as the web view's: why the decode record doesn't give every
    /// analysis and how far the pass has come, in plain words, with the record's own words as its
    /// hover text. At its other end, how many channels are `hidden`, where any are.
    pub(super) fn record_line(&mut self, ui: &mut egui::Ui, palette: &Palette, hidden: usize) {
        let line = self.decode.as_ref().and_then(|(d, _)| d.record_line());
        self.record_shown |= line.is_some() || hidden > 0;
        if !self.record_shown {
            return;
        }
        // The tallest there: its words, a figure or a control.
        let height = (ui.text_style_height(&egui::TextStyle::Body))
            .max(ui.fonts_mut(|fonts| fonts.row_height(&palette.figures)))
            .max(ui.spacing().interact_size.y);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height), layout, |ui| {
            ui.set_min_size(egui::vec2(ui.available_width(), height));
            if hidden > 0 {
                let said = format!(
                    "{hidden} channel{} hidden",
                    if hidden == 1 { "" } else { "s" }
                );
                ui.weak(said)
                    .on_hover_text("+ Row, under the last name, shows them");
            }
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.with_layout(layout, |ui| {
                if let Some(line) = line {
                    let job = record_job(&line.said, ui, palette);
                    ui.add(egui::Label::new(job).truncate())
                        .on_hover_text(line.worker);
                }
            });
        });
    }
}

/// The record line's words, its share decoded in the figures font, as the web sets it in tabular
/// figures.
pub(super) fn record_job(said: &str, ui: &egui::Ui, palette: &Palette) -> egui::text::LayoutJob {
    let color = ui.visuals().weak_text_color();
    let body = egui::TextStyle::Body.resolve(ui.style());
    let format = |font| egui::TextFormat {
        valign: egui::Align::Center,
        ..egui::TextFormat::simple(font, color)
    };
    let mut job = egui::text::LayoutJob::default();
    let share = said.find(" %").and_then(|at| {
        let from = said[..at]
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .len();
        (from < at).then_some((from, at + " %".len()))
    });
    match share {
        Some((from, to)) => {
            job.append(&said[..from], 0.0, format(body.clone()));
            job.append(&said[from..to], 0.0, format(palette.figures.clone()));
            job.append(&said[to..], 0.0, format(body));
        }
        None => job.append(said, 0.0, format(body)),
    }
    job
}
