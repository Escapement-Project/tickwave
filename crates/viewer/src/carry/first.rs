//! What is on the recording a merge began with, its first, as Save has it go along into the merge: each
//! note and persistence view lies where the merge has that recording's own ticks.

use std::collections::HashSet;
use std::sync::Arc;

use escapement_tickwave_egui::view::{Cache, Recording};
use escapement_tickwave_format::annotations::persistence::{Persistence, SpanOf};
use escapement_tickwave_format::annotations::{self, Analysis, Overlay};
use escapement_tickwave_format::edit::{self, Op};
use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::merge::{self, Place, Places};
use escapement_tickwave_present::one_row::Rows;
use escapement_tickwave_present::persistence::renamed;

use super::{Axis, Carried, Kept, Laid, Note, Saved, carry, notes, rescale};
use crate::annotation_bundle;
use crate::sidecar::{Sidecar, declares};
use crate::source::Source;

/// For where its channels' data lies.
const CACHE: usize = 1 << 20;

/// The recording a merge began with, and what is on it.
pub struct OnFirst {
    /// As the merge calls it.
    pub name: String,
    pub source: Source,
    /// As the reader has it, saved or not.
    pub sidecar: Option<Arc<Sidecar>>,
    /// That is the one in the recording's own file, as it was opened.
    pub bundled: bool,
    pub laid: Vec<Persistence>,
    /// Those of its channels that Save keeps, each with its name in the merge.
    pub channels: Vec<(String, String)>,
}

/// The merge that Save wrote.
pub struct Merge<'a> {
    pub source: &'a Source,
    pub header: &'a Header,
    /// The sidecar it has so far: what programs wrote of its recordings, and its decoders.
    pub sidecar: &'a Sidecar,
    /// Where it has its first recording's ticks.
    pub places: &'a Places,
    /// The decoders it is to have.
    pub decode: &'a [Analysis],
}

/// What goes along into the merge's sidecar.
pub struct Landed {
    /// Its hand-written file, with the roles, the notes and the rows that channels share.
    pub hand: String,
    /// The notes there are in it, and how many were left out.
    pub notes: Carried,
    pub laid: Laid,
}

impl OnFirst {
    /// Has the merge take what programs wrote from the sidecar it shows, where `input`, its recording
    /// as the merge read it, has another.
    pub fn lay_over(&self, input: &mut merge::Input) {
        if self.bundled {
            return;
        }
        let shown = self.sidecar.as_ref().filter(|s| !s.files.is_empty());
        input.bundled = shown.map(|s| s.bundle_files(s.hand.clone()));
    }

    fn named(&self, channel: &str) -> Option<String> {
        let mut channels = self.channels.iter();
        channels.find_map(|(own, now)| (own == channel).then(|| now.clone()))
    }

    /// What of it goes into `merge`, or why its notes can't.
    pub fn land(&self, merge: &Merge<'_>) -> Result<Landed, String> {
        let bytes = self.source.bytes().map_err(|e| e.to_string())?;
        let from = annotation_bundle::footer(&*bytes).map_err(|e| e.to_string())?;
        let from = from.header;
        let none = Sidecar {
            path: self.source.path(),
            hand: String::new(),
            files: Vec::new(),
        };
        let sidecar = self.sidecar.as_deref().unwrap_or(&none);
        let (hand, included) = (&sidecar.hand, sidecar.included());
        let has = merge.sidecar.included();
        let generated = annotations::resolve_lenient(&merge.sidecar.hand, &has, merge.header, None);
        let mut there: HashSet<String> = generated.annotations.into_iter().map(|a| a.id).collect();
        // By the names it gives the channels, as its citations are of those.
        let mut decode = annotations::analyses(hand, &included, &from).0;
        decode.retain(|own| merge.decode.iter().any(|d| d.id == own.id));
        let notes = notes(hand, &included, &from)?;
        let named = notes.iter().filter_map(|n| n.fields.target.clone());
        let holds = |id: &String| {
            let cited = merge.places.cites(&decode, id);
            cited.unwrap_or_else(|| there.contains(id))
        };
        let saved = self.saved(merge, named.filter(holds).collect())?;
        let notes: Vec<Note> = notes.into_iter().map(|n| placed(n, merge)).collect();
        let notes = carry(&notes, &[], &saved);

        let declared = annotations::roles(&merge.sidecar.hand, &has).0;
        let new = annotations::roles(hand, &[]).0.into_iter();
        let new = new.filter(|role| declared.iter().all(|d| d.name != role.name));
        let mut ops: Vec<Op> = new
            .map(|role| Op::Role {
                fields: declares(&role),
            })
            .collect();
        let fields = notes.fields.iter().cloned().enumerate();
        ops.extend(fields.map(|(index, fields)| Op::Insert { index, fields }));
        ops.extend(self.rows(annotations::overlays(hand, &from).0));
        let hand = (ops.iter())
            .try_fold(merge.sidecar.hand.clone(), |hand, op| edit::edit(&hand, op))
            .map_err(|e| e.to_string())?;
        annotations::resolve(&hand, &has, merge.header, None).map_err(|why| why.join("; "))?;
        there.extend(notes.fields.iter().filter_map(|n| n.id.clone()));
        let laid = self.laid(&from, merge, &there);
        Ok(Landed { hand, notes, laid })
    }

    /// Its channels as `merge` has them, on that one's axis; `there` is what of those its notes name
    /// went along.
    fn saved(&self, merge: &Merge<'_>, there: Vec<String>) -> Result<Saved, String> {
        let bytes = merge.source.bytes().map_err(|e| e.to_string())?;
        let recording = Recording::open(bytes, Cache::new(CACHE)).map_err(|e| e.to_string())?;
        let kept = |name: &String| {
            let known = recording.known(recording.channel(name)?).ok()?;
            Some(Kept {
                name: name.clone(),
                moved: 0,
                from: known.start(),
                to: known.end(),
            })
        };
        let channels = self.channels.iter();
        let axis = Axis::of(merge.header.timebase, &merge.header.sources);
        Ok(Saved {
            channels: channels
                .filter_map(|(own, now)| Some((own.clone(), kept(now)?)))
                .collect(),
            from: axis,
            to: axis,
            length: merge.header.length,
            there,
        })
    }

    /// The rows that its channels share, of the two or more of them that went along.
    fn rows(&self, mut shared: Vec<Overlay>) -> impl Iterator<Item = Op> {
        for row in &mut shared {
            row.traces
                .retain_mut(|trace| match self.named(&trace.channel) {
                    Some(now) => {
                        trace.channel = now;
                        true
                    }
                    None => false,
                });
        }
        shared.retain(|row| row.traces.len() > 1);
        let none = Rows {
            overlays: &[],
            unit: &|_| None,
        };
        let new = none.replaced(&shared).into_iter();
        new.map(|row| Op::Overlay {
            of: row.of,
            fields: row.fields,
        })
    }

    /// Its persistence views, but one over a note that isn't `there`.
    fn laid(&self, from: &Header, merge: &Merge<'_>, there: &HashSet<String>) -> Laid {
        let decoder = |id: &str| merge.decode.iter().any(|d| d.id == id);
        let over = |span: &SpanOf| match span {
            SpanOf::Annotation { id } => there.contains(id),
            _ => true,
        };
        let ticks = |t: i64| rescale(t, from.timebase, merge.header.timebase);
        let views = self
            .laid
            .iter()
            .filter(|v| v.span.as_ref().is_none_or(over));
        let tables: Vec<Persistence> = views
            .filter_map(|view| renamed(view, |c| self.named(c), decoder))
            .map(|mut view| {
                view.around = (ticks(view.around.0), ticks(view.around.1));
                if let Some(SpanOf::Ticks { start, end }) = view.span {
                    let every = std::iter::empty();
                    view.span = match merge.places.at(every, None, (start, Some(end))) {
                        Place::At(start, Some(end)) => Some(SpanOf::Ticks { start, end }),
                        _ => None,
                    };
                }
                view
            })
            .collect();
        Laid {
            left_out: self.laid.len() - tables.len(),
            tables,
            on: Axis::of(merge.header.timebase, &merge.header.sources),
        }
    }
}

/// `note` where `merge` has it. One it has nowhere lies past its end, which `carry` counts.
fn placed(note: Note, merge: &Merge<'_>) -> Note {
    let on = note.channels.iter().flatten().map(String::as_str);
    let measures = note.fields.measure.as_ref().map(|m| m.channel.as_str());
    let (start, end) = match merge.places.at(on, measures, (note.start, note.end)) {
        Place::At(start, end) => (start, end),
        _ => (merge.header.length, None),
    };
    Note { start, end, ..note }
}
