//! A capture's decode: the decoders bound to it, what their opener reads, the Decoders menu and the
//! record line.

use std::sync::{Arc, Mutex};

use eframe::egui;
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_egui::panel::menu_item;
use escapement_tickwave_egui::view::format::annotations::Analysis;
use escapement_tickwave_egui::view::shape::ChannelShape;
use escapement_tickwave_egui::view::{Cache, Recording};
use escapement_tickwave_egui::{Decode, DecodeOptions, DecodeState, Palette, Step};

use super::annotating::Viewed;
use crate::capture_list::Shaping;
use crate::measurements;
use crate::source::Source;
use crate::stepper;

const DECODE_CACHE_BYTES: usize = 64 << 20;
/// The keys that move a grip or a trim bar of a shaped capture's rows while held.
const SHAPING_KEYS: [egui::Key; 4] = [
    egui::Key::ArrowLeft,
    egui::Key::ArrowRight,
    egui::Key::Home,
    egui::Key::End,
];

/// The decode of the capture's recording, where it has decoders.
#[derive(Default)]
pub(super) struct Decoding {
    pub(super) problem: Option<String>,
    pub(super) decode: Option<(Decode, DecodeState)>,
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
    /// How many decodes have started, or started again in place.
    #[cfg(test)]
    pub(super) starts: usize,
}

impl Decoding {
    /// No decode yet, `saved` the sidecar's tables and `problem` why others weren't read.
    pub(super) fn new(saved: Vec<Analysis>, problem: Option<String>) -> Self {
        Self {
            problem,
            saved: Arc::new(saved),
            registry: Arc::new(registry()),
            ..Self::default()
        }
    }

    /// The decoders as they are, none where nothing decodes.
    pub(super) fn running(&self) -> Recipe {
        (self.decode.as_ref()).map_or_else(Recipe::default, |(decode, _)| decode.recipe())
    }

    /// The sidecar's, none where they can't be read.
    pub(super) fn saved_recipe(&self) -> Recipe {
        Recipe::from_tables(&self.saved).unwrap_or_default()
    }

    pub(super) fn panel_shut(&self) -> bool {
        (self.decode.as_ref()).is_some_and(|(_, state)| state.panel.collapsed)
    }

    pub(super) fn shut_panel(&mut self, shut: bool) {
        if let Some((_, state)) = &mut self.decode {
            state.panel.collapsed = shut;
        }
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

    /// Starts a decode of `recipe` over the recording `source` holds, with the sidecar `viewed` holds
    /// as it opens.
    pub(super) fn start(
        &mut self,
        ctx: &egui::Context,
        source: &Source,
        viewed: &Viewed,
        recipe: Recipe,
    ) {
        let source = source.clone();
        #[cfg(test)]
        let path = source.path();
        let viewed = Arc::clone(viewed);
        let shape = Arc::clone(&self.shape);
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
                let recording = Recording::open(source.bytes()?, Cache::new(DECODE_CACHE_BYTES))?;
                // The sidecar the viewer reads as the decode opens, not as it started.
                let sidecar = viewed.lock().unwrap_or_else(|e| e.into_inner()).clone();
                #[cfg(test)]
                super::tests::opened(&path, sidecar.as_deref());
                let recording = match &sidecar {
                    Some(sidecar) => recording.with_sidecar(&sidecar.hand, &sidecar.included())?,
                    None => recording,
                };
                let shape = shape.lock().unwrap_or_else(|e| e.into_inner()).clone();
                Ok(Arc::new(match shape.is_empty() {
                    true => recording,
                    false => recording.shaped(&shape)?,
                }))
            },
        );
        let mut state = DecodeState::default();
        state.enable_modules(true);
        self.decode = Some((decode, state));
        self.record_shown = false;
    }

    /// Binds the decode again in place (`Decode::restart`): its opener reads the sidecar and the
    /// shape as they are now, and the panel, the dialog and what the decode started with stay. The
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

    /// The Decoders menu.
    pub(super) fn menu(&mut self, ui: &mut egui::Ui, source: &Source, viewed: &Viewed) {
        let start = match &mut self.decode {
            Some((decode, _)) if decode.failure().is_some() => {
                menu_item(ui, true, egui::Button::new("Start with no decoders"))
            }
            Some((decode, state)) => {
                decode.menu(ui, state);
                false
            }
            // A decode of none, its dialog open on what can be added once it binds.
            None if menu_item(ui, true, egui::Button::new("Add decoder…")) => {
                self.problem = None;
                self.start(ui.ctx(), source, viewed, Recipe::default());
                if let Some((_, state)) = &mut self.decode {
                    state.add_decoder(ui);
                }
                false
            }
            None => false,
        };
        if start {
            self.problem = None;
            self.start(ui.ctx(), source, viewed, Recipe::default());
        }
    }

    /// The item selected, as the stepper reads it.
    pub(super) fn selected(&self) -> stepper::Decoded {
        match &self.decode {
            Some((decode, state)) if state.panel.selected.is_some() => stepper::Decoded {
                selected: decode.selected(state),
                any: true,
                can: [Step::Previous, Step::Next].map(|s| decode.can_step(state, s)),
            },
            _ => stepper::Decoded {
                selected: None,
                any: false,
                can: [false; 2],
            },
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
        let height = measurements::row_height(ui, palette);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height), layout, |ui| {
            ui.set_min_size(egui::vec2(ui.available_width(), height));
            if hidden > 0 {
                let said = format!(
                    "{hidden} channel{} hidden",
                    if hidden == 1 { "" } else { "s" }
                );
                ui.weak(said)
                    .on_hover_text("Channels, in the toolbar, shows them");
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
