//! What a merge brings along of its inputs' notes, before there is a merge: for a viewer that draws the
//! recordings on one axis itself, as the page does.

use std::collections::HashMap;

use escapement_tickwave_format::annotations::Citation;
use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Ratio, Recording, Samples, Shaping, Source, SourceFormat,
};
use escapement_tickwave_words::{tr, tr_n};
use toml_edit::{Array, Item};

use super::along::{Along, DECODER, GENERATED, OVERLAY, VIEW, WRITTEN, along};
use super::trim::{Output, Sidecar, bundle, put, tables, text};
use super::{
    Error, Held, Input, Layout, Merged, Note, Plan, Settings, encoded, listed, options, plan,
};
use crate::convert::Progress;

/// Writes into `out`, which is empty, a recording of the channels that merging `inputs` gives, with
/// nothing in them, and in it their notes as the merge has them. Decoders, the names of what they
/// decode, shared rows and persistence views stay out, though `Merged::notes` counts them.
pub fn alongside<F: Output>(
    inputs: &[Input],
    settings: &Settings,
    progress: &dyn Progress,
    out: &mut F,
) -> Result<Merged, Error> {
    let Plan {
        layout,
        derived,
        mut notes,
        ..
    } = plan(inputs, settings)?;
    let Along { sidecar, loose } = along(inputs, (&layout, &derived), &[], &mut notes)?;
    let options = options(settings, "merge");
    let header = encoded(empty(&layout, inputs), Vec::new(), options, progress, out)?;
    if let Some(mut sidecar) = sidecar {
        sidecar.notes_alone();
        let name = format!("{}.tickwave", settings.stem);
        let files = sidecar.files(&name, &settings.stem, header.content_id);
        bundle(out, files, settings.level, progress)?;
    }
    Ok(Merged {
        header,
        notes,
        sidecar: None,
        loose,
    })
}

/// What `notes`, a merge's or `alongside`'s, count of what comes along of the recordings `names`, for a
/// reader who adds one to another, and which files stay behind whole; empty for nothing. `later` says
/// which show only in the recording saved: decoders, shared rows, persistence views.
pub fn coming_along(notes: &[Note], names: &[impl AsRef<str>], later: [bool; 3]) -> String {
    let (each, worked) = by_recording(notes, names);
    let mut says = Vec::new();
    if !each.is_empty() {
        says.push(tr!("What comes along: {list}.", list = each.join("; ")));
    }
    let [decoders, rows, views] = worked;
    let kinds = [
        (decoders, tr_n!(decoders, "decoder", "decoders")),
        (rows, tr_n!(rows, "shared row", "shared rows")),
        (views, tr_n!(views, "persistence view", "persistence views")),
    ];
    let waiting = kinds.into_iter().zip(later);
    let waiting = waiting.filter(|((count, _), later)| *later && *count > 0);
    let (counts, kinds): (Vec<usize>, Vec<&str>) = waiting.map(|(kind, _)| kind).unzip();
    let all: usize = counts.iter().sum();
    if all > 0 {
        says.push(tr_n!(
            all,
            "The {list} shows once you've saved.",
            "The {list} show once you've saved.",
            list = listed(&kinds)
        ));
    }
    says.extend(notes.iter().filter_map(|note| {
        let (file, why) = match note {
            Note::Unread { file, .. } => (file, tr!("it doesn't read")),
            Note::OtherRecording { file, .. } => (file, tr!("it was made for another recording")),
            _ => return None,
        };
        Some(tr!("Nothing of {file} comes along: {why}.", file, why))
    }));
    says.join(" ")
}

/// What `notes`, a merge's, say once it's saved: first what came along of the recordings `names`, then
/// the rest as they are.
pub fn came_along(notes: &[Note], names: &[impl AsRef<str>]) -> Vec<String> {
    let (each, _) = by_recording(notes, names);
    let came = (!each.is_empty()).then(|| tr!("What came along: {list}.", list = each.join("; ")));
    let rest = notes
        .iter()
        .filter(|note| !matches!(note, Note::Carried { .. }));
    came.into_iter()
        .chain(rest.map(ToString::to_string))
        .collect()
}

/// What `notes` count of what comes along of each of the recordings `names`, in words, and how many
/// decoders, shared rows and persistence views of all of them.
fn by_recording(notes: &[Note], names: &[impl AsRef<str>]) -> (Vec<String>, [usize; 3]) {
    let (mut each, mut waiting) = (Vec::new(), [0; 3]);
    for note in notes {
        let Note::Carried { input, counts, .. } = note else {
            continue;
        };
        let of = |whats: &[Held]| {
            let counts = counts.iter().filter(|(_, what)| whats.contains(what));
            counts.map(|(count, _)| count).sum::<usize>()
        };
        let worked = [of(&[DECODER]), of(&[OVERLAY]), of(&[VIEW])];
        waiting = std::array::from_fn(|k| waiting[k] + worked[k]);
        let [decoders, rows, views] = worked;
        let notes = of(&[GENERATED, WRITTEN]);
        let some = [
            (
                notes,
                tr_n!(notes, "{n} note", "{n} notes", n = thousands(notes)),
            ),
            (
                decoders,
                tr_n!(
                    decoders,
                    "{n} decoder",
                    "{n} decoders",
                    n = thousands(decoders)
                ),
            ),
            (
                rows,
                tr_n!(
                    rows,
                    "{n} shared row",
                    "{n} shared rows",
                    n = thousands(rows)
                ),
            ),
            (
                views,
                tr_n!(
                    views,
                    "{n} persistence view",
                    "{n} persistence views",
                    n = thousands(views)
                ),
            ),
        ];
        let some = some.into_iter().filter(|(count, _)| *count > 0);
        let some: Vec<String> = some.map(|(_, says)| says).collect();
        each.push(tr!(
            "{label} on {name}",
            label = listed(&some),
            name = names[input - 1].as_ref()
        ));
    }
    (each, waiting)
}

/// `count` as `12,345`.
fn thousands(count: usize) -> String {
    let digits = count.to_string();
    let groups: Vec<&[u8]> = digits.as_bytes().rchunks(3).rev().collect();
    String::from_utf8(groups.join(&b',')).expect("digits and commas")
}

/// A recording as long as `layout`'s and with its channels, each of its kind and with its unit.
fn empty(layout: &Layout, inputs: &[Input]) -> Recording {
    let data =
        |input: &Input, c: usize, unit: &Option<String>| match &input.recording.channels[c].data {
            ChannelData::Digital(_) => ChannelData::Digital(Digital {
                initial: false,
                end: layout.length,
                edges: Box::new(std::iter::empty()),
                count: 0,
                gaps: Vec::new(),
            }),
            // No analog channel is without a sample.
            ChannelData::Analog(a) => ChannelData::Analog(Analog {
                unit: unit.as_ref().unwrap_or(&a.unit).clone(),
                first: 0,
                phase: None,
                period: Ratio::integer(1).expect("1 is a ratio"),
                count: 1,
                breaks: Vec::new(),
                lost_before: 0,
                lost_after: 0,
                significant: None,
                samples: Samples::F32(Box::new(std::iter::once(0.0))),
            }),
        };
    let channels = layout.channels.iter().map(|c| Channel {
        name: c.name.clone(),
        source_name: c.name.clone(),
        source: 0,
        data: data(&inputs[c.input], c.channel, &c.unit),
        shaping: Shaping::default(),
    });
    let format = SourceFormat::Other("notes".into());
    Recording {
        timebase: layout.timebase,
        length: layout.length,
        channels: channels.collect(),
        derived: layout.derived.clone(),
        sources: vec![Source::new(format, layout.timebase)],
    }
}

impl Sidecar {
    /// Has the annotations `loose`, which are on no channel, be on those that `layout` has of the input
    /// each is of.
    pub(super) fn on_channels(&mut self, loose: &[Vec<String>], layout: &Layout) {
        let of = (loose.iter().enumerate())
            .flat_map(|(input, ids)| ids.iter().map(move |id| (id.as_str(), input)));
        let of: HashMap<&str, usize> = of.collect();
        tables(self.hand.as_table_mut(), "annotation", |table| {
            if let Some(&input) = text(table, "id").and_then(|id| of.get(id)) {
                let own = layout.channels.iter().filter(|c| c.input == input);
                let own: Array = own.map(|c| c.name.as_str()).collect();
                put(table, "channels", own.into());
            }
            true
        });
    }

    fn notes_alone(&mut self) {
        let hand = self.hand.as_table_mut();
        let mut decoders = Vec::new();
        tables(hand, "decode", |table| {
            decoders.extend(text(table, "id").map(str::to_owned));
            false
        });
        for key in ["overlay", "persistence"] {
            tables(hand, key, |_| false);
        }
        hand.remove("view");
        tables(hand, "annotation", |table| {
            let cited = table.get("ref").and_then(Item::as_str);
            let cited = cited.and_then(|named| Citation::parse(named).ok());
            !cited.is_some_and(|c| decoders.iter().any(|id| id == c.analysis))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_along_is_counted_by_recording() {
        let carried = |input, counts: &[(usize, Held)]| Note::Carried {
            input,
            stem: String::new(),
            counts: counts.to_vec(),
        };
        let names = ["a.tickwave", "b.tickwave"];
        let both = [
            carried(
                1,
                &[(1_200, GENERATED), (34, WRITTEN), (2, DECODER), (6, VIEW)],
            ),
            Note::NoOverlays,
            carried(2, &[(1, WRITTEN)]),
        ];
        let what = "What comes along: 1,234 notes, 2 decoders and 6 persistence views on a.tickwave; \
                    1 note on b.tickwave.";
        let later = " The decoders and persistence views show once you've saved.";
        let all = [true; 3];
        assert_eq!(coming_along(&both, &names, all), format!("{what}{later}"));
        assert_eq!(coming_along(&both, &names, [false; 3]), what);
        assert_eq!(
            coming_along(&both, &names, [false, true, true]),
            format!("{what} The persistence views show once you've saved.")
        );
        let one = [carried(2, &[(1, DECODER)])];
        let what =
            "What comes along: 1 decoder on b.tickwave. The decoder shows once you've saved.";
        assert_eq!(coming_along(&one, &names, all), what);
        assert_eq!(
            coming_along(&both[2..], &names, all),
            "What comes along: 1 note on b.tickwave."
        );
        assert_eq!(coming_along(&both[1..2], &names, all), "");
        let unread = Note::Unread {
            input: 1,
            stem: String::new(),
            file: "a.annotations.toml".into(),
        };
        assert_eq!(
            coming_along(&[unread, both[2].clone()], &names, all),
            "What comes along: 1 note on b.tickwave. Nothing of a.annotations.toml comes along: it \
             doesn't read."
        );
        let came = "What came along: 1,234 notes, 2 decoders and 6 persistence views on a.tickwave; \
                    1 note on b.tickwave.";
        assert_eq!(
            came_along(&both, &names),
            [came.to_owned(), Note::NoOverlays.to_string()]
        );
        assert_eq!(
            came_along(&both[1..2], &names),
            [Note::NoOverlays.to_string()]
        );
    }
}
