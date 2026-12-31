//! What the capture shows, for a program that asks (`asked`): gathered on the window's thread, which
//! only copies what the capture holds, and put in words on the asker's, which reads the sidecar's
//! text and the file system for them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_egui::view::format::annotations::{self, Analysis};
use escapement_tickwave_egui::view::format::header::Header;
use escapement_tickwave_egui::view::shape::ChannelShape;
use escapement_tickwave_egui::{Folded, SelectedItem};
use escapement_tickwave_format::edit::{self, Fields};
use escapement_tickwave_present::persistence::By;
use escapement_tickwave_viewing::{
    Channel, Decoding, Item, Persistence, Shown, Times, Viewer, Viewing, decoding, stamp,
};
use escapement_tickwave_words::tr;

use super::Capture;
use crate::annotation_edit::Document;
use crate::sidecar::Sidecar;
use crate::source::{At, Source};

/// What a capture showed at a moment.
pub struct Showing {
    at: SystemTime,
    used: Option<SystemTime>,
    behind: bool,
    times: Times,
    recording: Shown,
    /// Its file as the viewer was given it, which may be from the folder the viewer runs in.
    path: Option<PathBuf>,
    window: Range<i64>,
    selection: Option<Range<i64>>,
    item: Option<Selected>,
    cursors: [Option<i64>; 2],
    channels: Vec<Channel>,
    recipe: Recipe,
    /// Why a decoder doesn't run, by its id.
    stopped: BTreeMap<String, String>,
    saved: Saved,
    /// The hand-written file as it stands; None where the editor hasn't read it, so has no change.
    hand: Option<String>,
    /// How many notes of agents the reader has taken out that Save hasn't.
    agents_gone: usize,
    persistence: Option<(String, Option<String>, Option<Folded>)>,
}

/// An item selected: its citation, and the rest where the window's decode holds it.
struct Selected {
    citation: Option<String>,
    item: Option<SelectedItem>,
}

/// Where the decoders and the notes as last saved are read from.
enum Saved {
    /// The sidecar's tables as the capture opened with it. No note has changed since.
    Opened(Arc<Vec<Analysis>>),
    /// The sidecar the editor last saved or read.
    Sidecar(Arc<Sidecar>, Arc<Header>),
    /// Nothing is: a capture that isn't saved.
    Nothing,
}

impl Capture {
    /// What it shows, as its last frame left it, the reader last at it at `used`, and whether it's
    /// `behind` another tab.
    pub fn showing(&self, at: SystemTime, used: Option<SystemTime>, behind: bool) -> Showing {
        let (id, extent) = self.viewer.recording(|r| {
            let id = r.content_id().map(|id| id.to_string());
            (id, r.extent().unwrap_or(0..r.length()))
        });
        let document = self.annotating.editing.document();
        let shaping = self.stage.shaping();
        let decode = self.decoding.decode.as_ref();
        let stopped = decode.map_or_else(Vec::new, |(decode, _)| match decode.failure() {
            Some(why) => {
                let ids = decode.recipe().analyses.into_iter().map(|a| a.id);
                ids.map(|id| (id, why.clone())).collect()
            }
            None => decode.left_out_each(),
        });
        Showing {
            at,
            used,
            behind,
            times: Times {
                timebase: self.timebase,
                step: self.cursor_step,
            },
            recording: self.shown_recording(id),
            path: self.source.file().map(Path::to_path_buf),
            // As the plot draws it: the data's extent can end before the recording's length.
            window: self.state.window.resolve(Some(&extent), None),
            selection: self.stretch(),
            item: decode
                .filter(|(_, state)| state.chosen.selected.is_some())
                .map(|(decode, state)| Selected {
                    citation: decode.cited(state),
                    item: decode.selected(state),
                }),
            cursors: self.cursors.resolved_ticks(),
            channels: self.shown_channels(),
            recipe: self.decoding.running(),
            stopped: stopped.into_iter().collect(),
            saved: match document {
                _ if shaping.is_some() || self.stage.reworked().is_some() => Saved::Nothing,
                None => Saved::Opened(Arc::clone(&self.decoding.saved)),
                Some(document) => {
                    let (sidecar, header) = document.saved();
                    Saved::Sidecar(sidecar, header)
                }
            },
            hand: document.map(|d| d.carrying().0),
            agents_gone: document.map_or(0, Document::agents_gone),
            persistence: self.folding.shown().map(|id| {
                let label = self.folding.lays.named(By::Whole).map(|(name, _)| name);
                let folded = self.folding.folded.clone().filter(|f| f.id == *id);
                (id.to_owned(), label, folded)
            }),
        }
    }

    /// The recording, or what Save would write one from: everything but its path, `id` a recording's
    /// own.
    fn shown_recording(&self, id: Option<String>) -> Shown {
        let shaping = self.stage.shaping();
        let reworked = self.stage.reworked();
        let made_of: Vec<String> = match (shaping.and_then(|s| s.first()), self.stage.merging()) {
            _ if let Some(reworked) = reworked => named(reworked.source()).into_iter().collect(),
            (Some(first), _) => files_of(first),
            (_, Some(merging)) => (merging.inputs.iter())
                .flat_map(|input| match &input.capture {
                    Some(first) => files_of(first),
                    None => named(&input.source).into_iter().collect(),
                })
                .collect(),
            _ => vec![],
        };
        let saved = shaping.is_none() && reworked.is_none();
        Shown {
            name: shaping.map_or_else(|| self.source.name(), |s| s.name().to_owned()),
            path: None,
            from: match (&self.source, shaping) {
                (Source::File(_), _) | (_, Some(_)) => None,
                (source, None) => named(source),
            },
            id: id.filter(|_| saved),
            saved,
            made_of,
        }
    }

    /// The channels with a row, from the top, each with what the list's unsaved shaping does to it.
    fn shown_channels(&self) -> Vec<Channel> {
        let shaping = self.stage.shaping();
        let names = shaping.map(|s| s.names()).unwrap_or_default();
        let shapes = shaping.map(|s| s.as_saved()).unwrap_or_default();
        let times = |c: usize| Times {
            timebase: self.timebase,
            step: self.steps[c],
        };
        (self.rows.shown())
            .map(|c| {
                let name = &self.channels[c].name;
                let typed = names.iter().find(|(t, typed)| *t == c && typed != name);
                let shape: Option<&ChannelShape> = shapes.iter().find(|s| s.channel == c);
                Channel {
                    name: name.clone(),
                    shown_as: typed.map(|(_, typed)| typed.clone()),
                    moved: (shape.map(|s| s.by).filter(|&by| by != 0)).map(|by| times(c).at(by)),
                    kept: (shape.and_then(|s| s.keep.as_ref()))
                        .map(|keep| times(c).span(keep.start, keep.end)),
                }
            })
            .collect()
    }
}

/// The files the capture `first` converted is read from, a zip's file as its place in the zip.
fn files_of(first: &crate::convert::First) -> Vec<String> {
    (first.origin.files.iter())
        .map(|item| match &item.at {
            At::Path(path) => absolute(path),
            At::Zipped(source) => named(source).unwrap_or_else(|| item.name.clone()),
            At::Text(_) => item.name.clone(),
        })
        .collect()
}

/// Where `source` is read from, as a line names it.
fn named(source: &Source) -> Option<String> {
    match source {
        Source::File(path) => Some(absolute(path)),
        Source::Zipped(_) => {
            let zip = absolute(source.read_from()?);
            Some(tr!("{name} in {input}", name = source.name(), input = zip))
        }
        Source::Url(http) => Some(http.url().to_owned()),
        Source::Converted(_) => None,
    }
}

/// `path` from the root, for a program that runs in another folder.
fn absolute(path: &Path) -> String {
    let whole = std::path::absolute(path);
    whole.as_deref().unwrap_or(path).display().to_string()
}

impl Showing {
    pub fn viewing(self) -> Viewing {
        let times = self.times;
        let span = |r: &Range<i64>| times.span(r.start, r.end);
        let (tables, was) = match &self.saved {
            Saved::Opened(tables) => (tables.to_vec(), None),
            Saved::Sidecar(sidecar, header) => {
                let included = sidecar.included();
                let (tables, _) = annotations::analyses(&sidecar.hand, &included, header);
                (tables, Some(sidecar.hand.as_str()))
            }
            Saved::Nothing => (Vec::new(), None),
        };
        let Decoding { decoders, recipe } =
            decoding(&self.recipe.to_tables(), &tables, &self.stopped);
        let notes =
            |hand: Option<&str>| hand.and_then(|h| edit::fields(h).ok()).unwrap_or_default();
        let (unsaved_notes, removed_notes) = match self.hand.as_deref() {
            now if now.is_none() || now == was => (0, 0),
            now => notes_changed(&notes(was), &notes(now)),
        };
        Viewing {
            viewer: Viewer::Native,
            behind: self.behind,
            at: stamp(self.at),
            last_used: self.used.map(stamp),
            recording: Shown {
                path: self.path.as_deref().map(absolute),
                ..self.recording
            },
            window: span(&self.window),
            selection: self.selection.as_ref().map(span),
            item: self.item.map(|selected| Item {
                label: selected.item.as_ref().map(|item| item.label.clone()),
                start: selected.item.as_ref().map(|item| times.at(item.start)),
                end: (selected.item.as_ref()).and_then(|item| Some(times.at(item.end?))),
                citation: selected.citation,
            }),
            cursors: times.cursors(self.cursors),
            channels: self.channels,
            decoders,
            recipe,
            persistence: self.persistence.map(|(id, label, folded)| {
                let cursors = folded.as_ref().map_or([None; 2], |f| f.cursors);
                let both = cursors[0].zip(cursors[1]).filter(|(a, b)| a != b);
                Persistence {
                    id,
                    label,
                    window: folded.map(|f| span(&f.window)),
                    selection: both.map(|(a, b)| span(&(a.min(b)..a.max(b)))),
                    cursors: times.cursors(cursors),
                }
            }),
            unsaved_notes,
            removed_notes: removed_notes + self.agents_gone,
        }
    }
}

/// How many of `now` aren't among `saved` as they are, and how many of `saved` have no note of
/// their id in `now`.
fn notes_changed(saved: &[Fields], now: &[Fields]) -> (usize, usize) {
    let mut left: HashMap<Option<&str>, Vec<&Fields>> = HashMap::new();
    for note in saved {
        left.entry(note.id.as_deref()).or_default().push(note);
    }
    let mut unsaved = 0;
    let mut here = HashSet::new();
    for note in now {
        here.insert(note.id.as_deref());
        let same = left.get_mut(&note.id.as_deref()).and_then(|was| {
            let place = was.iter().position(|&was| was == note)?;
            Some(was.swap_remove(place))
        });
        unsaved += usize::from(same.is_none());
    }
    let gone = saved.iter().filter(|n| !here.contains(&n.id.as_deref()));
    (unsaved, gone.count())
}
