//! How the capture stands, against how it was saved: what is kept of it as it's left, and what it
//! opens again as.

use std::ops::Range;

use eframe::egui;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::shelf::List;
use escapement_tickwave_egui::view::format::annotations::{Analysis, View};
use escapement_tickwave_egui::view::{ChannelInfo, ChannelKind, Recording};
use escapement_tickwave_egui::{Expected, Window, Y};
use escapement_tickwave_words::{Marked, of, tr, tr_mark};

use super::off::Offer;
use super::rows::Rows;
use super::{Capture, Document, Stage, bundled_hand};
use crate::carry;
use crate::left::{Changed, Errors, Leaving, Left, Lists};

const AS_SAVED: Marked = tr_mark!("Reset the view to how it was saved");

/// What the recording's stored view says of the rows and the stretch, by the recording it is of.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Stored {
    /// The channels shown, in their order.
    pub(super) shown: Vec<usize>,
    /// The stretch, where it isn't the whole recording.
    pub(super) stretch: Option<Range<i64>>,
    /// The ids of the decoders hidden, those no decoder has too.
    pub(super) hidden: Vec<String>,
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
            hidden: view.map_or_else(Vec::new, |v| v.hidden_decoders.clone()),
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
            .with_hidden_decoders(self.hidden.clone())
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

impl Capture {
    /// The recording as it stands, to be kept; none for a capture or a merge, which has no content
    /// id until it's saved, or for one still being written.
    pub fn leaving(&self) -> Option<Leaving> {
        let had = (self.had.clone()).filter(|_| self.recorded())?;
        Some(Leaving {
            id: self.viewer.recording(|r| r.content_id())?.to_string(),
            now: self.stands(),
            had,
        })
    }

    pub(super) fn recorded(&self) -> bool {
        matches!(self.stage, Stage::Recording | Stage::Saved(_))
    }

    /// The words of the entry that puts the view and the decoders back as they were
    /// saved, and pressed again, as the reader had them.
    pub fn back_words(&self) -> &'static str {
        match self.before.is_some() && self.unchanged() {
            true => tr!("Go back to how I had the view"),
            false => of(AS_SAVED),
        }
    }

    /// The view and the decoders are as they were saved.
    pub(super) fn unchanged(&self) -> bool {
        self.changes() == Left::default()
    }

    /// What that entry does. The notes, the cursors, the shelf, the rows that channels share and the
    /// errors the reader expects stay.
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
            lists: None,
            shared: None,
            expected: None,
            ..self.stands()
        }
    }

    /// The file has `left` of the recording `id` now. Whether that is this one.
    pub fn kept_as(&mut self, id: &str, left: Left) -> bool {
        let own = self.viewer.recording(|r| r.content_id());
        let its = own.is_some_and(|own| own.to_string() == id);
        if let Some(had) = self.had.as_mut().filter(|_| its) {
            *had = left;
        }
        its
    }

    /// The rows' heights and the traces, which the reader's gestures change.
    #[cfg(test)]
    pub fn rows_mut(
        &mut self,
    ) -> (
        &mut std::collections::BTreeMap<usize, f32>,
        &mut Vec<escapement_tickwave_egui::TraceState>,
    ) {
        (&mut self.state.heights, &mut self.rows.traces)
    }

    /// The decoders' ids.
    #[cfg(test)]
    pub fn decoders(&self) -> Vec<String> {
        let tables = self.decoding.running().to_tables();
        tables.into_iter().map(|t| t.id).collect()
    }

    /// Nothing is kept of it until it's opened again.
    pub fn forget(&mut self) {
        self.had = None;
    }

    /// The rows and the stretch as they are.
    fn now(&self) -> Stored {
        let stretch = match &self.state.window {
            Window::At(window) => part(window.clone(), self.length),
            Window::Follow { .. } => None,
        };
        Stored {
            shown: self.rows.shown().collect(),
            stretch,
            hidden: self.hidden_decoders(),
        }
    }

    /// The ids of the decoders hidden, as a stored view is to list them: those it does already, one no
    /// decoder has too, and then the others.
    pub(super) fn hidden_decoders(&self) -> Vec<String> {
        let (stored, hidden) = (&self.stored.hidden, self.decoding.hidden());
        let mut hid: Vec<String> = (hidden.iter().filter(|id| !stored.contains(id)))
            .cloned()
            .collect();
        if !hid.is_empty() {
            let there = self.decoding.running().analyses;
            hid.retain(|id| there.iter().any(|a| a.id == *id));
            hid.sort();
        }
        let stay = stored.iter().filter(|id| hidden.contains(id));
        stay.cloned().chain(hid).collect()
    }

    /// The rows, the stretch or the persistence views aren't what the recording opens with, as Save
    /// then has it.
    pub(super) fn opens_otherwise(&self) -> bool {
        let otherwise = || self.now() != self.stored || self.folding.lays.unsaved();
        self.recorded() && self.off(Offer::Annotate).is_none() && otherwise()
    }

    /// How it stands, in what differs from how it was saved.
    fn stands(&self) -> Left {
        let name = |c: usize| self.channels.get(c).map(|c| c.name.clone());
        let now = self.now();
        let (mine, saved) = (self.decoding.running(), self.decoding.saved_recipe());
        let is = |id: &String| mine.analyses.iter().any(|a| a.id == *id);
        let open = self
            .decoding
            .left_open()
            .filter(|_| !mine.analyses.is_empty());
        Left {
            view: (now != self.stored).then(|| Changed {
                saved: self.stored.view(&self.channels),
                mine: now.view(&self.channels),
            }),
            heights: (self.state.heights.iter())
                .filter_map(|(&c, &height)| Some((name(c)?, height)))
                .collect(),
            lengths: (self.lengths.channels())
                .filter_map(|c| Some((name(c)?, self.state.length_heights.get(&c).copied())))
                .collect(),
            scales: (self.rows.traces.iter())
                .filter_map(|t| match t.y {
                    Y::Fixed { low, high } => Some((name(t.channel)?, (low, high))),
                    Y::Whole | Y::Fit => None,
                })
                .collect(),
            fitted: (self.rows.traces.iter())
                .filter(|t| t.y == Y::Fit && !self.fitted)
                .filter_map(|t| name(t.channel))
                .collect(),
            kept: self.rows.kept.iter().filter_map(|&c| name(c)).collect(),
            opened: open.map(|open| open.iter().filter(|id| is(id)).cloned().collect()),
            cursors: self.cursors.resolved_ticks(),
            decoders: (mine != saved).then(|| Changed {
                saved: self.decoding.saved.to_vec(),
                mine: mine.to_tables(),
            }),
            laid: self.folding.lays.unsaved().then(|| Changed {
                saved: self.folding.lays.filed().to_vec(),
                mine: self.folding.lays.written(),
            }),
            shared: (self.annotating.editing.document()).and_then(Document::shares),
            lists: match self.shelf.opened() {
                Some(List::Decoder(id)) => Some(Lists::Decoder(id.clone())),
                Some(List::Notes) => Some(Lists::Notes),
                Some(List::Cursors) => Some(Lists::Cursors),
                Some(List::Find | List::Errors | List::Pairs) | None => None,
            },
            // Also those of a decoder that is gone, which may come back.
            expected: self.decoding.expects_otherwise().then(|| {
                let expected = self.decoding.expected().iter().cloned();
                expected
                    .map(|e| match e {
                        Expected::Words(words) => Errors::Words(words),
                        Expected::Kind { analysis, kind } => Errors::Kind {
                            decoder: analysis,
                            kind,
                        },
                    })
                    .collect()
            }),
        }
    }

    /// Opens as `left`, which the file has of it.
    pub fn open_as(&mut self, ctx: &egui::Context, left: Left) {
        self.stand(&left);
        if let Some(shared) = &left.shared {
            self.share_as(shared);
        }
        self.decode_as(ctx, &left);
        self.shelf.open(left.lists.clone().map(|list| match list {
            Lists::Decoder(id) => List::Decoder(id),
            Lists::Notes => List::Notes,
            Lists::Cursors => List::Cursors,
        }));
        if let Some(expected) = left.expected.clone() {
            let named = expected.into_iter().map(|e| match e {
                Errors::Words(words) => Expected::Words(words),
                Errors::Kind { decoder, kind } => Expected::Kind {
                    analysis: decoder,
                    kind,
                },
            });
            self.decoding.expect(named.collect());
        }
        let [a, b] = left.cursors;
        if let Some(a) = a {
            self.cursors.place_a_at(a);
        }
        if let Some(b) = b {
            self.cursors.place_b_at(b);
        }
        self.had = Some(left);
    }

    /// Stands as `left`: as saved, but for what it has.
    fn stand(&mut self, left: &Left) {
        let index = |name: &String| self.channels.iter().position(|c| c.name == *name);
        let mut now = self.stored.clone();
        if let Some(Changed { saved, mine }) = &left.view {
            let [saved, mine] =
                [saved, mine].map(|v| self.viewer.recording(|r| Stored::of(r, Some(v))));
            // The channels, the stretch and the decoders hidden each, where the sidecar says of it
            // what it said then, or nothing: a copy may be without it.
            if now.every(&self.channels) || saved.shown == now.shown {
                now.shown = mine.shown;
            }
            if now.stretch.is_none() || saved.stretch == now.stretch {
                now.stretch = mine.stretch;
            }
            if now.hidden.is_empty() || saved.hidden == now.hidden {
                now.hidden = mine.hidden;
            }
        }
        self.state.window = now.window();
        self.state.heights = (left.heights.iter())
            .filter_map(|(name, &height)| Some((index(name)?, height)))
            .collect();
        for (name, height) in &left.lengths {
            let digital = |c: &usize| self.channels[*c].kind == ChannelKind::Digital;
            if let Some(channel) = index(name).filter(digital) {
                self.lengths.show(channel, true);
                (self.state.length_heights).extend(height.map(|height| (channel, height)));
            }
        }
        let order = ordered(&self.rows.order, &now.shown);
        let mut rows = Rows::new(&self.channels, order, &now.shown, self.rows.scale);
        for trace in &mut rows.traces {
            trace.y = self.scale(trace.channel, left);
        }
        rows.kept = left.kept.iter().filter_map(index).collect();
        self.rows = rows;
        self.decoding.open(left.opened.clone());
        self.decoding.hide(now.hidden);
        self.folding.stand(left.laid.as_ref());
    }

    /// Decodes with the decoders of `left`, else the sidecar's. The document takes them as it takes a
    /// change in the decoder dialog.
    pub(super) fn decode_as(&mut self, ctx: &egui::Context, left: &Left) {
        let recipe = self.decoders_of(left);
        if recipe != self.decoding.running() {
            let written = self.decoding.recipe.clone();
            self.decode(ctx, recipe);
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
            _ if left.fitted.contains(name) => Y::Fit,
            _ => self.rows.scale,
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
