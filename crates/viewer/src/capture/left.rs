//! How the capture stands, against how it was saved: what is kept of it as it's left, and what it
//! opens again as.

use std::ops::Range;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::view::format::annotations::{Analysis, View};
use escapement_tickwave_egui::view::{ChannelInfo, Recording};
use escapement_tickwave_egui::{TraceState, Window, Y};

use super::{Capture, Stage, UNFINISHED, UNSAVED, analog, bundled_hand, lane};
use crate::carry;
use crate::left::{Changed, Leaving, Left};
use crate::side::Tab;

const AS_SAVED: &str = "As it was saved";

/// What the recording's stored view says of the rows and the stretch, by the recording it is of.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Stored {
    /// The channels shown, in their order.
    pub(super) shown: Vec<usize>,
    /// The stretch, where it isn't the whole recording.
    pub(super) stretch: Option<Range<i64>>,
}

impl Stored {
    /// `view` over `recording`: every channel and all of it, where it says nothing of them. A
    /// channel the recording doesn't have is passed over.
    pub(super) fn of(recording: &Recording, view: Option<&View>) -> Self {
        let shown = match view.and_then(|v| v.channels.as_ref()) {
            // The kept file may be damaged, and a channel named twice would take another's place.
            Some(names) => (names.iter().enumerate())
                .filter(|(at, name)| !names[..*at].contains(name))
                .filter_map(|(_, name)| recording.channel(name))
                .collect(),
            None => (0..recording.channels().len()).collect(),
        };
        let length = recording.length();
        let stretch = view.map(|v| v.start.unwrap_or(0)..v.end.unwrap_or(length));
        Self {
            shown,
            stretch: stretch.and_then(|s| part(s, length)),
        }
    }

    /// Every one of the recording's `channels` shown, in its order.
    fn every(&self, channels: &[ChannelInfo]) -> bool {
        self.shown.iter().copied().eq(0..channels.len())
    }

    /// The view that `of` reads as this.
    fn view(&self, channels: &[ChannelInfo]) -> View {
        let named = |&c: &usize| Some(channels.get(c)?.name.clone());
        View::default()
            .with_channels(
                (!self.every(channels)).then(|| self.shown.iter().filter_map(named).collect()),
            )
            .with_start(self.stretch.as_ref().map(|s| s.start))
            .with_end(self.stretch.as_ref().map(|s| s.end))
    }

    pub(super) fn window(&self) -> Window {
        match &self.stretch {
            Some(stretch) => Window::At(stretch.clone()),
            None => Window::Follow { span: i64::MAX },
        }
    }
}

/// `stretch`, where it isn't all of a recording `length` ticks long, or nothing.
fn part(stretch: Range<i64>, length: i64) -> Option<Range<i64>> {
    let whole = stretch.start <= 0 && stretch.end >= length;
    (!whole && stretch.start < stretch.end).then_some(stretch)
}

/// `order` with the channels `shown` in their order, in the places they have between them: one that
/// isn't shown keeps its place.
fn ordered(order: &[usize], shown: &[usize]) -> Vec<usize> {
    let mut next = shown.iter().copied();
    (order.iter())
        .map(|&c| match shown.contains(&c) {
            true => next.next().unwrap_or(c),
            false => c,
        })
        .collect()
}

/// The decoders as the reader `left` them, over those the sidecar has `now`: one it has changed since,
/// added or dropped is as it has it.
fn merged(left: &Changed<Vec<Analysis>>, now: &[Analysis]) -> Vec<Analysis> {
    fn of<'a>(tables: &'a [Analysis], id: &str) -> Option<&'a Analysis> {
        tables.iter().find(|t| t.id == id)
    }
    let Changed { saved, mine } = left;
    let kept = mine.iter().filter_map(|m| {
        let now = of(now, &m.id);
        match of(saved, &m.id) == now {
            true => Some(m),
            false => now,
        }
    });
    let new = (now.iter()).filter(|n| of(mine, &n.id).is_none() && of(saved, &n.id) != Some(n));
    kept.chain(new).cloned().collect()
}

/// The tab a recording opens with, by the decoders `saved` with it.
pub(super) fn own_tab(saved: &Recipe) -> Option<Tab> {
    (!saved.analyses.is_empty()).then_some(Tab::Decoders)
}

impl Capture {
    /// The recording as it stands, to be kept; none for a capture or a merge, which has no content
    /// id until it's saved, or for one still being written.
    pub fn leaving(&self) -> Option<Leaving> {
        if self.forgotten || !self.recorded() {
            return None;
        }
        Some(Leaving {
            id: self.viewer.recording(|r| r.content_id())?.to_string(),
            now: self.stands(),
            had: self.had.clone(),
        })
    }

    fn recorded(&self) -> bool {
        matches!(self.stage, Stage::Recording | Stage::Saved(_))
    }

    /// The File menu's entry that puts the view and the decoders back as they were saved, and pressed
    /// again, as the reader had them: its words, and why it's off.
    pub fn back_entry(&self) -> (&'static str, Option<&'static str>) {
        if !self.recorded() {
            let followed = self.stage.followed().map(|_| UNFINISHED);
            return (AS_SAVED, Some(followed.unwrap_or(UNSAVED)));
        }
        match (self.changes() == Left::default(), &self.before) {
            (false, _) => (AS_SAVED, None),
            (true, Some(_)) => ("As I had it", None),
            (true, None) => (AS_SAVED, Some("Nothing differs from how it was saved")),
        }
    }

    /// What that entry does. The notes, the cursors and the panel stay.
    pub fn go_back(&mut self, ctx: &egui::Context) {
        let changes = self.changes();
        let to = match changes == Left::default() {
            true => self.before.take().unwrap_or_default(),
            false => {
                self.before = Some(changes);
                Left::default()
            }
        };
        self.stand(&to);
        self.decode_as(ctx, &to);
    }

    /// How it stands, in what `go_back` takes back.
    fn changes(&self) -> Left {
        Left {
            cursors: [None; 2],
            tab: None,
            panel_shut: false,
            ..self.stands()
        }
    }

    /// The file has `left` of the recording `id` now.
    pub fn kept_as(&mut self, id: &str, left: Left) {
        let own = self.viewer.recording(|r| r.content_id());
        if own.is_some_and(|own| own.to_string() == id) {
            self.had = left;
        }
    }

    /// The rows' heights and the traces, which the reader's gestures change.
    #[cfg(test)]
    pub fn rows_mut(
        &mut self,
    ) -> (
        &mut std::collections::BTreeMap<usize, f32>,
        &mut Vec<TraceState>,
    ) {
        (&mut self.state.heights, &mut self.traces)
    }

    /// The decoders' ids, and the tab open.
    #[cfg(test)]
    pub fn decoders(&self) -> (Vec<String>, Option<Tab>) {
        let tables = self.decoding.running().to_tables();
        let ids = tables.into_iter().map(|t| t.id).collect();
        (ids, self.tab())
    }

    /// Nothing is kept of it until it's opened again.
    pub fn forget(&mut self) {
        self.forgotten = true;
    }

    /// How it stands, in what differs from how it was saved.
    fn stands(&self) -> Left {
        let name = |c: usize| self.channels.get(c).map(|c| c.name.clone());
        let shown: Vec<usize> = (self.order.iter().copied())
            .filter(|&c| self.shows(c))
            .collect();
        let stretch = match &self.state.window {
            Window::At(window) => part(window.clone(), self.length),
            Window::Follow { .. } => None,
        };
        let now = Stored { shown, stretch };
        let (mine, saved) = (self.decoding.running(), self.decoding.saved_recipe());
        let own = own_tab(&saved);
        Left {
            view: (now != self.stored).then(|| Changed {
                saved: self.stored.view(&self.channels),
                mine: now.view(&self.channels),
            }),
            heights: (self.state.heights.iter())
                .filter_map(|(&c, &height)| Some((name(c)?, height)))
                .collect(),
            scales: (self.traces.iter())
                .filter_map(|t| match t.y {
                    Y::Fixed { low, high } => Some((name(t.channel)?, (low, high))),
                    Y::Fit => None,
                })
                .collect(),
            cursors: self.cursors.resolved_ticks(),
            decoders: (mine != saved).then(|| Changed {
                saved: self.decoding.saved.to_vec(),
                mine: mine.to_tables(),
            }),
            tab: self.tabs.open.filter(|_| self.tabs.open != own),
            panel_shut: self.tabs.open.is_none() && own.is_some() && !self.tabs.unasked,
        }
    }

    /// Opens as `left`, which the file has of it.
    pub fn open_as(&mut self, ctx: &egui::Context, left: Left) {
        self.stand(&left);
        self.decode_as(ctx, &left);
        match left.tab {
            Some(tab) => self.tabs.show(tab),
            None if left.panel_shut => self.tabs.close(),
            None => {}
        }
        let [a, b] = left.cursors;
        if let Some(a) = a {
            self.cursors.place_a_at(a);
        }
        if let Some(b) = b {
            self.cursors.place_b_at(b);
        }
        self.had = left;
    }

    /// Stands as `left`: as saved, but for what it has.
    fn stand(&mut self, left: &Left) {
        let index = |name: &String| self.channels.iter().position(|c| c.name == *name);
        let mut now = self.stored.clone();
        if let Some(Changed { saved, mine }) = &left.view {
            let [saved, mine] =
                [saved, mine].map(|v| self.viewer.recording(|r| Stored::of(r, Some(v))));
            // The channels and the stretch each, where the sidecar says of it what it said then, or
            // nothing: a copy may be without it.
            if now.every(&self.channels) || saved.shown == now.shown {
                now.shown = mine.shown;
            }
            if now.stretch.is_none() || saved.stretch == now.stretch {
                now.stretch = mine.stretch;
            }
        }
        self.order = ordered(&self.order, &now.shown);
        self.state.window = now.window();
        self.state.heights = (left.heights.iter())
            .filter_map(|(name, &height)| Some((index(name)?, height)))
            .collect();
        let rows = |kind: fn(_) -> bool| -> Vec<usize> {
            (self.ordered(kind).into_iter())
                .filter(|c| now.shown.contains(c))
                .collect()
        };
        let (traces, lanes) = (rows(analog), rows(lane));
        self.traces = (traces.into_iter())
            .map(|channel| TraceState {
                channel,
                y: self.scale(channel, left),
            })
            .collect();
        self.lanes = lanes;
    }

    /// Decodes with the decoders of `left`, else the sidecar's. The document takes them as it takes a
    /// change in the decoder dialog.
    pub(super) fn decode_as(&mut self, ctx: &egui::Context, left: &Left) {
        let recipe = self.decoders_of(left);
        if recipe != self.decoding.running() {
            let written = self.decoding.recipe.clone();
            (self.decoding).start(ctx, &self.source, &self.annotating.viewed, recipe);
            if let Some((decode, _)) = &self.decoding.decode {
                decode.set_recorded(self.decoding.saved_recipe());
            }
            self.decoding.recipe = written;
        }
    }

    /// The decoders of `left`, else the sidecar's.
    pub(super) fn decoders_of(&self, left: &Left) -> Recipe {
        let left = left.decoders.as_ref().map(|left| {
            // With no sidecar, as beside a copy of the recording, nothing says otherwise.
            let bare =
                self.annotating.sidecar.is_none() && self.viewer.recording(bundled_hand).is_none();
            let tables = match bare {
                true => left.mine.clone(),
                false => merged(left, &self.decoding.saved),
            };
            // One reading a decoder that the sidecar has dropped goes with it.
            carry::decoders(&tables, |channel| Some(channel.to_owned()))
        });
        let recipe = left.and_then(|tables| Recipe::from_tables(&tables).ok());
        recipe.unwrap_or_else(|| self.decoding.saved_recipe())
    }

    fn scale(&self, channel: usize, left: &Left) -> Y {
        let ChannelInfo { name, .. } = &self.channels[channel];
        match left.scales.get(name) {
            Some(&(low, high)) if low < high && !self.fitted => Y::Fixed { low, high },
            _ => Y::Fit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reader's changes over a sidecar that changed since: each decoder as the sidecar has it
    /// where that changed, came or went, and as the reader left it where it didn't.
    #[test]
    fn a_decoder_changed_in_the_sidecar_since_wins() {
        let table = |id: &str, version| Analysis {
            id: id.into(),
            decoder: "swd".into(),
            version,
            label: None,
            inputs: Default::default(),
            settings: Default::default(),
        };
        let tables = |of: &[(&str, u32)]| -> Vec<_> {
            of.iter().map(|&(id, version)| table(id, version)).collect()
        };
        let saved = [("same", 1), ("theirs", 1), ("gone", 1), ("removed", 1)];
        let left = Changed {
            saved: tables(&saved),
            mine: tables(&[("mine", 9), ("theirs", 9), ("same", 9), ("gone", 9)]),
        };
        assert_eq!(
            merged(&left, &left.saved),
            left.mine,
            "the sidecar as it was"
        );
        let now = tables(&[("new", 2), ("theirs", 2), ("same", 1), ("removed", 1)]);
        let expected = [("mine", 9), ("theirs", 2), ("same", 9), ("new", 2)];
        assert_eq!(merged(&left, &now), tables(&expected));
        let now = tables(&[("mine", 3), ("removed", 2)]);
        assert_eq!(
            merged(&left, &now),
            now,
            "one of the reader's id, and one changed"
        );
    }
}
