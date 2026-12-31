//! A capture converted as it opened, while it is shaped: the list of what is taken of it, whose
//! fields stand at the graph's rows as the Open page has them, and what the conversion found. The
//! list and the view edit one shape: a channel's move and trim in its sheet, its name as typed,
//! whether it is taken, and its row's place. The list's fields are what Save converts the capture
//! with. A merge being made has the same list, its rows under a head a recording, which gives the
//! recording's alignment in time and takes it out; Save merges the recordings with its fields.

mod beneath;
mod heads;
mod met;
mod rows;
mod sheet;
mod stand;
mod storing;
mod worked_out;

pub use sheet::AtSheet;
pub use worked_out::in_unit;

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Ui, UiBuilder};
use escapement_tickwave_desktop::Pending;
use escapement_tickwave_egui::two_clocks::Lie;
use escapement_tickwave_egui::view::ChannelInfo;
use escapement_tickwave_egui::view::ChannelKind;
use escapement_tickwave_egui::view::format::mapping::{Mapping, axis_ratio};
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_egui::view::shape::{ChannelShape, held_keep};
use escapement_tickwave_egui::{Clock, Names, Palette, ShapeChange, ShapeState, Shown};
use escapement_tickwave_format::annotations::Analysis;
use escapement_tickwave_format::header::Derived;
use escapement_tickwave_import::capture::Described;
use escapement_tickwave_import::derive::{self, Derive};
use escapement_tickwave_import::merge;
use escapement_tickwave_words::tr;

use crate::capture_words::{
    Trimmed, Unreadable, bad_time, beside_facts, capture_facts, channel_about, input_name,
    merging_facts, merging_heading, meta_of, not_merged, notes_in, recording_about, setting_time,
    skipped_in, stored, taken_problem, ticks_of, time_of, took, trimmed,
};
use crate::carry::Kept;
use crate::convert::{Adding, First};
use crate::folders::filename;
use crate::merge::{Merging, stem_of};
use crate::merge_settings::{Landing, MergingInput, MergingRow, merge_settings};
use crate::save::{CapturePlan, Carry, Chosen};
use crate::setup::{self, Given, Setup};
use crate::setup_stand::Rest;

/// The most a block aims for, in KiB, as the command line's `--block-kib` takes, and the zstd
/// levels it takes.
const MOST_BLOCK_KIB: u32 = 2048;
const LEVELS: std::ops::RangeInclusive<i32> = 1..=22;

/// A channel the capture offers, and what the list says to do with it.
struct Row {
    /// The capture's own name for it; a merge's, its name in the merge.
    source: String,
    /// Its place among the recording's channels.
    channel: usize,
    /// In a merge, the recording it came from, and its name there.
    input: Option<usize>,
    own: String,
    analog: bool,
    /// Its place in the capture: "digital, 15,286 edges"; in its recording: "analog, V".
    about: String,
    take: bool,
    /// The name it gets as typed, empty while that is the one it has.
    name: String,
    unit: String,
    /// The unit the capture gives it, where it gives one.
    own_unit: String,
    /// Moved by, Keep from and Keep to as typed, and as the shape last wrote them: a field left
    /// with other text takes it.
    times: [String; 3],
    written: [String; 3],
    /// Which of them read as no time.
    unreadable: [bool; 3],
    /// For a channel worked out from others, how, each by its row's `source`. `source` is then its
    /// name in the conversion that has it.
    derived: Option<Derive>,
}

impl Row {
    /// The row of `channel`, taken under its own name.
    fn new(name: &str, channel: usize, analog: bool, unit: &str, about: String) -> Self {
        Self {
            source: name.to_owned(),
            channel,
            input: None,
            own: name.to_owned(),
            analog,
            about,
            take: true,
            name: String::new(),
            unit: unit.to_owned(),
            own_unit: unit.to_owned(),
            times: Default::default(),
            written: Default::default(),
            unreadable: [false; 3],
            derived: None,
        }
    }

    /// The name it gets: the one typed, else the one it has.
    fn called(&self) -> &str {
        let typed = self.name.trim();
        if typed.is_empty() {
            &self.source
        } else {
            typed
        }
    }

    /// Takes what a setup has `given` it, or is left out where that doesn't know it. Whether it shows.
    fn set_up(&mut self, given: Option<Given>) -> bool {
        self.take = given.is_some();
        let Some(given) = given else {
            return true;
        };
        let other = given.name != self.source;
        self.name = if other { given.name } else { String::new() };
        if let Some(unit) = given.unit.filter(|u| !u.is_empty()) {
            self.unit = unit;
        }
        !given.hidden
    }

    /// The unit that Save gives it.
    fn saved_unit(&self) -> &str {
        self.typed_unit().unwrap_or(&self.own_unit)
    }

    /// The unit typed for it, where that isn't the one the capture gives it.
    fn typed_unit(&self) -> Option<&str> {
        let typed = self.unit.trim();
        Some(typed).filter(|u| !u.is_empty() && *u != self.own_unit)
    }
}

/// What the view takes of a recording's setup the list took.
pub struct TakenSetup {
    /// The list's channels, in their new order, and whether each shows; None for one worked out here,
    /// which stays as it is.
    pub rows: Vec<(usize, Option<bool>)>,
    pub decoders: Vec<Analysis>,
    /// The ids of those that have no rows.
    pub hidden: Vec<String>,
}

/// A capture while it is shaped: what it offered, the list's fields, the shape it and the view
/// edit, and what its conversion found.
pub struct Shaping {
    /// The capture as the list's heading names it.
    name: String,
    /// What it is and offers, and which analog channels have no unit.
    facts: String,
    /// What it took of a recording's setup, in words; empty where it took none.
    taken: String,
    /// The setup being read, of the recording chosen last.
    setup: Option<Pending<Result<Setup, String>>>,
    rows: Vec<Row>,
    /// Those that the reader took away, for Undo to bring back.
    removed: Vec<Row>,
    /// What the reader left out, and why, and what else its notes say; empty where it's nothing.
    beside_facts: String,
    /// A Saleae export of version 0 records no sample rate: the list offers a field for it.
    rate_missing: bool,
    rate: String,
    rest: Rest,
    /// The recording's size and the seconds its conversion took, and how each analog channel is
    /// stored.
    took: String,
    stored: String,
    /// Each channel's move and kept span, which the view draws and the Time fields show.
    pub shape: ShapeState,
    /// Where each of the recording's channels' data lies, in its own ticks: what a trim keeps
    /// within. None for one this version can't read.
    spans: Vec<Option<Range<i64>>>,
    /// Where Save lands each merged channel's trim, by channel. None for a capture's, whose ticks
    /// are its source's.
    landings: Vec<Option<Landing>>,
    derived_in: Vec<DerivedIn>,
    /// Those of them that `Merging::added` says otherwise of than their own names.
    added: Vec<(usize, Option<String>)>,
    timebase: Ratio,
    /// The source's own time at a capture's tick 0, in seconds, where it states one.
    begin_s: Option<f64>,
    /// What shaping last couldn't do, in the Open page's words, until it next does something.
    pub problem: Option<String>,
    /// What Save is to call the recording, without `.tickwave`, as typed; and what it is called
    /// while nothing else is.
    save_as: String,
    stem: String,
    /// How many edges each digital channel has, by channel, where the recording says.
    pub edges: Vec<Option<u64>>,
    /// The recording's own names, whole and as they are shown.
    pub names: Names,
    of: Of,
    /// A merge's head rows, one a recording.
    heads: Vec<Head>,
    /// Where the last Save wrote, which the next offers.
    pub last: Option<PathBuf>,
    /// The channel whose name takes the focus as the rows are next drawn.
    naming: Option<usize>,
    /// The channel whose sheet is open, at its row.
    opened: Option<sheet::Opened>,
    /// The field of how it is stored that the reader is to be put in, once that shows.
    storing: Option<Storing>,
    asked: Option<Asked>,
    /// The channel whose fields had the focus as they were last drawn.
    held: Option<usize>,
    /// The recording whose Hold it here was pressed, for the graph to hold it as it's next drawn.
    holds: Option<usize>,
    /// The stretches that the merge was last to be made again with, or the units that the capture was.
    merged_for: Option<Vec<Ratio>>,
    converted_for: Option<Vec<(String, String)>>,
}

/// What the fields at the rows asked for in a frame, besides what they changed in the list.
#[derive(Default)]
pub struct AtRows {
    /// The channel whose menu was asked for, and where it goes.
    pub menu: Option<(usize, egui::Pos2)>,
    /// The reader left them for the plot.
    pub left: bool,
}

/// A channel of a merge that one of its recordings works out. It has nothing to type.
struct DerivedIn {
    channel: usize,
    name: String,
    /// Its name in its recording.
    own: String,
    operands: [usize; 2],
}

fn derived_in(merging: &Merging, channels: &[ChannelInfo]) -> Vec<DerivedIn> {
    let worked = merging.channels.iter().filter(|c| c.derived);
    let worked = worked.filter_map(|c| {
        let channel = channels.iter().position(|i| i.name == c.name)?;
        let ChannelKind::Derived { operands: (a, b) } = channels[channel].kind else {
            return None;
        };
        let own = c.own.clone();
        let operands = [a, b];
        Some(DerivedIn {
            channel,
            name: c.name.clone(),
            own,
            operands,
        })
    });
    worked.collect()
}

/// What the reader asks that makes the capture or the merge anew.
pub enum Asked {
    /// The merge's recording to take out, by its place.
    Remove(usize),
    /// The capture to convert again, with a channel added.
    Add(Adding),
}

/// A field of how a recording is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storing {
    Rate,
    Meta,
}

/// `typed` without the space around it, where that leaves any.
fn given(typed: &str) -> Option<String> {
    Some(typed.trim().to_owned()).filter(|t| !t.is_empty())
}

/// What the list shapes.
enum Of {
    /// A capture: what its first conversion gave, or the one that added a channel, with its reader
    /// and files, which Save converts again; and what that conversion took, which Save with the
    /// list as it left it writes again.
    Capture { from: Box<First>, first: Chosen },
    /// Recordings being merged.
    Merge(Merging),
}

/// A merge's recording, at the head of its rows: its name, and its alignment as typed and as the
/// shape last wrote it, which a field left with other text takes, and whether that reads as no
/// time.
#[derive(Default)]
struct Head {
    name: String,
    align: String,
    written: String,
    unreadable: bool,
    /// The alignment has the focus, to type one.
    typing: bool,
    /// Its rows are put away under it.
    folded: bool,
}

/// The list's fields, kept across a merge's previews: each row's, by its name in the capture or
/// the merge, and each head's, by its recording's name, times as times with a unit, since a tick count
/// would be another time on another merge's time axis; the name to save as, where one is typed; and
/// the title, encoding and metadata.
pub struct TableFields {
    rows: Vec<RowFields>,
    heads: Vec<HeadFields>,
    save_as: Option<String>,
    rest: Rest,
}

/// A merge's head's fields: its alignment, whether it is folded, where its recording is held its
/// stretch and its pins, and the edges that met as it was let go of.
struct HeadFields {
    name: String,
    align: String,
    folded: bool,
    clock: Option<(Ratio, Vec<String>)>,
    met: Option<met::MetFields>,
}

impl TableFields {
    fn head(&self, name: &str) -> Option<&HeadFields> {
        self.heads.iter().find(|h| h.name == name)
    }

    /// How many times as long the recording `name` has its ticks.
    pub fn stretch(&self, name: &str) -> Ratio {
        let clock = self.head(name).and_then(|h| h.clock.as_ref());
        clock.map_or(Ratio::ONE, |c| c.0)
    }

    /// A merge's fields with those of the channels worked out on a capture of it, which have no
    /// rows in it: `added` as `Shaping::added_as` gave them.
    pub fn add(&mut self, added: &[(String, Option<String>)]) {
        for (own, to) in added {
            self.rows.retain(|r| r.source != *own);
            self.rows.push(RowFields {
                source: own.clone(),
                take: to.is_some(),
                name: to.clone().filter(|to| to != own).unwrap_or_default(),
                unit: String::new(),
                times: Default::default(),
            });
        }
    }
}

/// A row's fields, kept by its name in the capture or the merge: Take, Name, Unit and its Time
/// fields.
struct RowFields {
    source: String,
    take: bool,
    name: String,
    unit: String,
    times: [String; 3],
}

impl Shaping {
    /// What `first` described as the list shows it, every channel taken under its own name with
    /// the converter's defaults, as the first conversion took them, with what that conversion
    /// found. `channels` are the recording's, `spans` where each one's data lies, `timebase` its
    /// ticks a second, and `begin_s` its source's own time at its tick 0. A channel the conversion
    /// worked out from others stands under the first of them.
    pub fn new(
        first: First,
        channels: &[ChannelInfo],
        spans: Vec<Option<Range<i64>>>,
        timebase: Ratio,
        begin_s: Option<f64>,
    ) -> Self {
        let described = &first.described;
        // A unit the capture gives empty, as a sigrok session's analog channels' are, is none.
        let unitless: Vec<&str> = (described.channels.iter())
            .filter(|c| c.analog && c.unit.as_deref().is_none_or(str::is_empty))
            .map(|c| c.name.as_str())
            .collect();
        let facts = capture_facts(first.kind, described.channels.len(), &unitless);
        let skipped = skipped(described);
        let (codes, size, seconds) = &first.found;
        // The first conversion takes every channel under its own name, in the capture's order.
        let mut rows: Vec<Row> = (described.channels.iter().enumerate())
            .map(|(i, c)| {
                let channel = channels.iter().position(|n| n.name == c.name).unwrap_or(i);
                let (unit, about) = (c.unit.as_deref(), channel_about(c.analog, c.count));
                Row::new(&c.name, channel, c.analog, unit.unwrap_or_default(), about)
            })
            .collect();
        for d in &first.added.derived {
            let Some(channel) = channels.iter().position(|c| c.name == d.name) else {
                continue;
            };
            let under = (rows.iter()).position(|r| Some(&r.source) == d.operands().first());
            let info = &channels[channel];
            let row = Row {
                derived: Some(d.clone()),
                ..Row::new(
                    &d.name,
                    channel,
                    info.kind != ChannelKind::Digital,
                    &info.unit,
                    String::new(),
                )
            };
            rows.insert(under.map_or(rows.len(), |i| i + 1), row);
        }
        let took = took(*size, *seconds, false);
        let mut list = Self {
            name: first.name.clone(),
            facts,
            beside_facts: beside_facts(&skipped, &notes(described)),
            rate_missing: described.rate_missing,
            took,
            stored: stored(codes),
            begin_s,
            ..Self::of(
                stem_of(&first.recording),
                Of::Capture {
                    first: Chosen {
                        units: first.added.units.clone(),
                        derived: first.added.derived.clone(),
                        ..Chosen::plain(described)
                    },
                    from: Box::new(first),
                },
                rows,
                spans,
                timebase,
            )
        };
        list.lead();
        list
    }

    /// The list of what `merging` merged into the recording `recording`, a head a recording with
    /// its channels' rows under it, every channel taken under its name in the merge with the
    /// converter's defaults. A derived channel has no row here: it is taken while its operands
    /// are. `channels` are the recording's channels, `spans` where each one's data lies,
    /// `mappings` where each one's source's ticks lie, and `timebase` its ticks a second.
    pub fn merging(
        merging: Merging,
        recording: &str,
        channels: &[ChannelInfo],
        spans: Vec<Option<Range<i64>>>,
        mappings: &[Option<Mapping>],
        timebase: Ratio,
    ) -> Self {
        let inputs = &merging.inputs;
        let landing = |(info, merged): (&ChannelInfo, &Option<Mapping>)| {
            let c = merging.channels.iter().find(|c| c.name == info.name)?;
            let input = inputs.get(c.input)?;
            Some(Landing {
                q: axis_ratio(Ratio::ONE, timebase, input.timebase)?,
                read: Lie {
                    align: 0,
                    stretch: input.stretch,
                },
                own: c.mapping?,
                merged: (*merged)?,
            })
        };
        let landings = channels.iter().zip(mappings).map(landing).collect();
        let added = (merging.channels.iter())
            .filter_map(|c| {
                let channel = channels.iter().position(|i| i.name == c.name)?;
                Some((channel, merging.added(c)?.clone()))
            })
            .collect();
        let facts: Vec<(&str, Ratio, Ratio)> = (inputs.iter())
            .map(|i| (i.name.as_str(), i.timebase, i.step))
            .collect();
        let rows = (merging.channels.iter())
            .filter(|c| !c.derived && merging.added(c).is_none())
            .filter_map(|c| {
                let channel = channels.iter().position(|i| i.name == c.name)?;
                let info = &channels[channel];
                let analog = !matches!(info.kind, ChannelKind::Digital);
                let about = recording_about(analog, &info.unit);
                Some(Row {
                    input: Some(c.input),
                    own: c.own.clone(),
                    ..Row::new(&c.name, channel, analog, &info.unit, about)
                })
            })
            .collect();
        let heads = (inputs.iter())
            .map(|i| Head {
                name: i.name.clone(),
                ..Head::default()
            })
            .collect();
        let skipped: Vec<(String, String)> = (inputs.iter())
            .filter_map(|i| Some((i, i.capture.as_ref()?)))
            .flat_map(|(i, first)| skipped_in(&skipped(&first.described), &i.name))
            .collect();
        let notes: Vec<String> = (inputs.iter())
            .filter_map(|i| Some((i, i.capture.as_ref()?)))
            .flat_map(|(i, first)| notes_in(&notes(&first.described), &i.name))
            .collect();
        let mut list = Self {
            name: merging_heading(inputs.len()),
            facts: merging_facts(&facts),
            beside_facts: beside_facts(&skipped, &notes),
            landings,
            derived_in: derived_in(&merging, channels),
            added,
            heads,
            ..Self::of(
                stem_of(recording),
                Of::Merge(merging),
                rows,
                spans,
                timebase,
            )
        };
        let follows = list.derived_in.iter().map(|d| (d.channel, d.operands[0]));
        list.shape.set_follows(follows.collect::<Vec<_>>());
        list
    }

    /// Takes how the merge has its recordings stretched, and each channel's step without that, of
    /// `channels` whose steps in it are `steps`: an own move lands on the ticks its source's clock says.
    pub fn set_clocks(&mut self, channels: &[ChannelInfo], steps: &[Ratio]) {
        let Of::Merge(merging) = &self.of else {
            return;
        };
        let step = |(info, &step): (&ChannelInfo, &Ratio)| {
            let c = merging.channels.iter().find(|c| c.name == info.name);
            c.and_then(|c| c.source).map_or(step, |(_, step)| step)
        };
        self.shape
            .set_steps(channels.iter().zip(steps).map(step).collect());
        self.set_read();
    }

    /// A list of `rows` with nothing typed, moved or said yet.
    fn of(
        stem: String,
        of: Of,
        rows: Vec<Row>,
        spans: Vec<Option<Range<i64>>>,
        timebase: Ratio,
    ) -> Self {
        Self {
            name: String::new(),
            facts: String::new(),
            taken: String::new(),
            setup: None,
            rows,
            removed: Vec::new(),
            beside_facts: String::new(),
            rate_missing: false,
            rate: String::new(),
            rest: Rest::default(),
            took: String::new(),
            stored: String::new(),
            shape: ShapeState::default(),
            spans,
            landings: Vec::new(),
            derived_in: Vec::new(),
            added: Vec::new(),
            timebase,
            begin_s: None,
            problem: None,
            save_as: stem.clone(),
            stem,
            edges: Vec::new(),
            names: Names::default(),
            of,
            heads: Vec::new(),
            last: None,
            naming: None,
            opened: None,
            storing: None,
            asked: None,
            held: None,
            holds: None,
            merged_for: None,
            converted_for: None,
        }
    }

    /// What Save calls the recording: the name typed, without what a file's can't have, else its
    /// own.
    fn stem(&self) -> String {
        let typed = stem_of(self.save_as.trim()).replace(['/', '\\'], "_");
        if typed.is_empty() {
            return self.stem.clone();
        }
        typed
    }

    /// What Save is to call the recording as typed, to type in, and what it is called while nothing
    /// is.
    pub fn save_as(&mut self) -> (&mut String, &str) {
        (&mut self.save_as, &self.stem)
    }

    /// The name of the recording Save makes.
    pub fn recording(&self) -> String {
        format!("{}.tickwave", self.stem())
    }

    /// Where Save offers to write: where it last wrote, else beside what it is of, which is at `at`,
    /// by the name it's to have.
    pub fn destination(&self, at: PathBuf) -> PathBuf {
        match &self.last {
            Some(last) if self.stem() == self.stem => last.clone(),
            last => (last.as_ref().unwrap_or(&at)).with_file_name(self.recording()),
        }
    }

    /// Takes where a Save has just written, whose name it goes by from here. What was being made again
    /// comes to nothing with that, so it's asked for again once this is shown again.
    pub fn saved_to(&mut self, destination: PathBuf) {
        (self.merged_for, self.converted_for) = (None, None);
        self.stem = stem_of(&filename(&destination));
        self.save_as.clone_from(&self.stem);
        self.last = Some(destination);
    }

    /// What the reader asked for since the last call that makes it anew.
    pub fn take_asked(&mut self) -> Option<Asked> {
        self.asked.take()
    }

    /// What the capture's first conversion gave, where the list shapes a capture.
    pub fn first(&self) -> Option<&First> {
        match &self.of {
            Of::Capture { from, .. } => Some(from),
            Of::Merge(_) => None,
        }
    }

    /// The recordings merged, where the list shapes a merge.
    pub fn merged(&self) -> Option<&Merging> {
        match &self.of {
            Of::Merge(merging) => Some(merging),
            Of::Capture { .. } => None,
        }
    }

    /// What Save converts the capture with, or what is wrong with the list, as the Open page's
    /// Save checks it: the channels taken in the list's order under their names as typed, a unit
    /// typed where it isn't the capture's, the rate, the title and metadata, the encoding, and
    /// each taken channel's move and trim as Save's settings write them, in the recording's order.
    pub fn chosen(&self) -> Result<Chosen, String> {
        let (added, taken): (Vec<&Row>, Vec<&Row>) =
            (self.rows.iter().filter(|r| r.take)).partition(|r| r.derived.is_some());
        let named = |r: &&Row| (r.source.clone(), r.called().to_owned());
        let channels: Vec<(String, String)> = taken.iter().map(named).collect();
        for row in &added {
            if let Some(without) = self.from(row).find(|r| !r.take) {
                let (row, its) = (self.shown(row), self.shown(without));
                return Err(tr!(
                    "{name} is worked out from {other}: take {other} too.",
                    name = row,
                    other = its
                ));
            }
        }
        let every: Vec<_> = channels
            .iter()
            .cloned()
            .chain(added.iter().map(named))
            .collect();
        if let Some(problem) = taken_problem(&every) {
            return Err(problem);
        }
        let derived = (added.iter())
            .filter_map(|r| Some((r.derived.as_ref()?).renamed(r.called(), |c| self.named(c))))
            .collect();
        let meta = meta_of(&self.rest.meta)?;
        let units = (taken.iter().zip(&channels))
            .filter(|(r, _)| r.analog)
            .filter_map(|(r, (_, to))| Some((to.clone(), r.typed_unit()?.to_owned())))
            .collect();
        let (mut offsets, mut keeps) = (Vec::new(), Vec::new());
        let tb = self.timebase;
        for c in 0..self.spans.len() {
            // A digital channel from an analog one goes where that does, but is cut by its own name.
            let is = |r: &&&Row| r.channel == c && (r.derived.is_none() || !r.analog);
            let Some(row) = taken.iter().chain(&added).find(is) else {
                continue;
            };
            let name = row.called().to_owned();
            let d = self.shape.offset(c);
            if d != 0 && row.derived.is_none() {
                offsets.push((name.clone(), setting_time(d, tb)));
            }
            if let Some(k) = self.shape.keep(c) {
                keeps.push((
                    name.clone(),
                    Some(setting_time(k.start, tb)),
                    Some(setting_time(k.end, tb)),
                ));
            }
        }
        Ok(Chosen {
            channels,
            rate: self.rate_missing.then(|| given(&self.rate)).flatten(),
            title: given(&self.rest.title),
            meta,
            level: self.rest.level,
            block_kib: self.rest.block_kib,
            units,
            offsets,
            keeps_begin_s: self.begin_s.filter(|_| !keeps.is_empty()),
            keeps,
            derived,
        })
    }

    /// The rows that `row` is worked out from; none for one of the capture's own.
    fn from<'a>(&'a self, row: &'a Row) -> impl Iterator<Item = &'a Row> {
        let from = row.derived.iter().flat_map(Derive::operands);
        from.filter_map(|of| self.rows.iter().find(|r| r.source == *of))
    }

    /// The name typed for the row of `source`, or its own where none is.
    fn named(&self, source: &str) -> String {
        let row = self.rows.iter().find(|r| r.source == source);
        row.map_or(source, Row::called).to_owned()
    }

    /// The conversion that adds `asked`, a channel worked out from the rows it names by their
    /// `source`, in place of the one whose row is `instead` where there is one; or why it can't be.
    fn adding(&self, asked: Derive, instead: Option<&str>) -> Result<Adding, String> {
        let added = |r: &&Row| r.derived.is_some();
        let channels: Vec<(String, Option<&str>)> = (self.rows.iter().filter(|r| !added(r)))
            .map(|r| (self.named(&r.source), r.analog.then(|| r.unit.trim())))
            .collect();
        let offered: Vec<_> = channels.iter().map(|(n, u)| (n.as_str(), *u)).collect();
        let mut named: Vec<Derive> = (self.rows.iter().filter_map(|r| r.derived.as_ref()))
            .filter(|d| Some(&*d.name) != instead)
            .map(|d| d.renamed(&self.named(&d.name), |c| self.named(c)))
            .collect();
        named.push(asked.renamed(&asked.name, |c| self.named(c)));
        let analog = derive::resolve(&offered, &[], &named).map_err(|e| e.to_string())?;
        derive::levels(&offered, &analog, &named).map_err(|e| e.to_string())?;
        // Its name in the conversion, which no other channel has there.
        let sources: Vec<&str> = self.rows.iter().map(|r| &*r.source).collect();
        let key = instead.map_or_else(|| input_name(&asked.name, &sources), str::to_owned);
        // In the rows' order, where its own stands under the first channel it's from.
        let asked = Derive { name: key, ..asked };
        let from = asked.operands().first().cloned();
        let mut derived = Vec::with_capacity(named.len());
        for row in &self.rows {
            if Some(&*row.source) == instead {
                derived.push(asked.clone());
                continue;
            }
            derived.extend(row.derived.clone());
            if instead.is_none() && Some(&row.source) == from.as_ref() {
                derived.push(asked.clone());
            }
        }
        let units = self.units();
        Ok(Adding { units, derived })
    }

    /// The units typed for the capture's own channels, each by its row's `source`.
    fn units(&self) -> Vec<(String, String)> {
        (self.rows.iter())
            .filter(|r| r.derived.is_none() && r.analog)
            .filter_map(|r| Some((r.source.clone(), r.typed_unit()?.to_owned())))
            .collect()
    }

    /// The conversion that has the capture's channels in the units typed, and whether those are all it
    /// has. One removed stays in it for Undo, without a row, unless it can't be worked out in them.
    pub fn in_units(&self) -> Option<(Adding, bool)> {
        let units = self.units();
        let mut derived = self.first()?.added.derived.clone();
        let every = self.come_out(&units, &derived).is_ok();
        if !every {
            derived.retain(|d| self.rows.iter().any(|r| r.source == d.name));
        }
        Some((Adding { units, derived }, every))
    }

    /// The analog ones of `derived`, worked out from the capture's own channels, as they come out in
    /// `units`, or why one can't be.
    fn come_out(
        &self,
        units: &[(String, String)],
        derived: &[Derive],
    ) -> Result<Vec<Derived>, String> {
        let own = self.rows.iter().filter(|r| r.derived.is_none());
        let own: Vec<(&str, Option<&str>)> = own
            .map(|r| {
                let typed = units.iter().find(|(of, _)| *of == r.source);
                let unit = typed.map_or(&r.own_unit, |(_, unit)| unit);
                (&*r.source, r.analog.then_some(&**unit))
            })
            .collect();
        derive::resolve(&own, &[], derived).map_err(|e| e.to_string())
    }

    /// This list as `shown`'s stands, which it was converted again from to add a channel: each
    /// row's fields, its place, move and trim, and the rest of the list; or which was made again to
    /// go `on` as it is.
    pub fn take_over(&mut self, shown: &mut Self, on: bool) {
        if on {
            return self.go_on_as(shown);
        }
        self.restore_fields(&shown.table_fields());
        let place = |r: &Row| shown.rows.iter().position(|s| s.source == r.source);
        for row in self.rows.iter().filter(|r| r.derived.is_none()) {
            self.shape
                .set_offset(row.channel, shown.shape.offset(row.channel));
            self.shape
                .set_keep(row.channel, shown.shape.keep(row.channel));
        }
        let (mut rows, new): (Vec<Row>, Vec<Row>) = std::mem::take(&mut self.rows)
            .into_iter()
            .partition(|r| place(r).is_some());
        rows.sort_by_key(|r| place(r));
        for row in new {
            let from = row.derived.as_ref().and_then(|d| d.operands().first());
            let under = rows.iter().position(|r| Some(&r.source) == from);
            rows.insert(under.map_or(rows.len(), |i| i + 1), row);
        }
        self.rows = rows;
        self.write_times();
        self.rate.clone_from(&shown.rate);
        self.last.clone_from(&shown.last);
        self.stem.clone_from(&shown.stem);
        self.save_as.clone_from(&shown.save_as);
    }

    /// Is `shown`, the list of the capture or the merge that this one's was made again from, but of the
    /// recording this one is of: that comes unasked, so what the reader has open or types in stays so.
    fn go_on_as(&mut self, shown: &mut Self) {
        std::mem::swap(self, shown);
        let kept = |r: &Row| (r.channel, self.kept_own(r.channel));
        let kept: Vec<_> = self.rows.iter().map(kept).collect();
        std::mem::swap(&mut self.of, &mut shown.of);
        std::mem::swap(&mut self.spans, &mut shown.spans);
        std::mem::swap(&mut self.landings, &mut shown.landings);
        std::mem::swap(&mut self.edges, &mut shown.edges);
        std::mem::swap(&mut self.took, &mut shown.took);
        std::mem::swap(&mut self.stored, &mut shown.stored);
        let every = self.rows.iter_mut().chain(&mut self.removed);
        for row in every.filter(|r| r.derived.is_some()) {
            if let Some(new) = shown.rows.iter().find(|r| r.source == row.source) {
                (row.unit, row.own_unit) = (new.unit.clone(), new.own_unit.clone());
            }
        }
        self.set_read();
        for (c, keep) in kept {
            let read = self.shape.read(c);
            let keep = keep.map(|k| read.place(k.start)..read.place(k.end));
            self.shape.set_keep(c, keep);
        }
    }

    /// The shape's word on how the merge has its recordings stretched.
    fn set_read(&mut self) {
        let Of::Merge(merging) = &self.of else {
            return;
        };
        for (g, input) in merging.inputs.iter().enumerate() {
            self.shape.set_read(g, input.stretch);
        }
    }

    fn kept_own(&self, channel: usize) -> Option<Range<i64>> {
        kept_own(&self.shape, channel)
    }

    /// Whether the merge is to be made again, as the clocks of its recordings aren't what it has them
    /// at, or the capture, as a channel worked out from others comes out otherwise in the units typed.
    /// Says so once for the same clocks or units, so that what fails isn't asked for again.
    pub fn is_stale(&mut self) -> bool {
        if let Of::Capture { from, .. } = &self.of {
            let (had, units) = (&from.added.units, self.units());
            if units == *self.converted_for.as_ref().unwrap_or(had) {
                return false;
            }
            let listed: Vec<_> = self.rows.iter().filter_map(|r| r.derived.clone()).collect();
            let (was, now) = (self.come_out(had, &listed), self.come_out(&units, &listed));
            self.converted_for = Some(units);
            self.problem = now.as_ref().err().cloned();
            return now.is_ok() && now != was;
        }
        let of = |g| self.shape.lie(g).stretch;
        let clocks: Vec<Ratio> = (0..self.heads.len()).map(of).collect();
        let stale = !self.shape.is_read() && self.merged_for.as_ref() != Some(&clocks);
        if stale {
            self.merged_for = Some(clocks);
        }
        stale
    }

    /// Each channel moved or trimmed, as the recording Save writes has it: the shape, a merge's
    /// trims landed where Save lands them.
    pub fn as_saved(&self) -> Vec<ChannelShape> {
        let mut shape = self.shape.shaped();
        for s in &mut shape {
            if let Some(Some(landing)) = self.landings.get(s.channel)
                && let Some(keep) = &mut s.keep
            {
                *keep = landing.at(keep.start)..landing.at(keep.end);
            }
        }
        shape
    }

    /// The list or the view differs from the capture as it is, or can't be saved as it stands: what
    /// a Save would write isn't the capture as first converted, or has another name. Never so of a
    /// merge, whose preview is left without asking.
    pub fn changed(&self) -> bool {
        match &self.of {
            Of::Capture { from, .. } => {
                self.stem() != self.stem
                    || self.chosen().as_ref() != Ok(&Chosen::plain(&from.described))
            }
            Of::Merge(_) => false,
        }
    }

    /// What Save merges `merging`'s recordings with, the merged file named `stem`, or what is wrong
    /// with the list, as the Open page's Save checks a merge: each recording's alignment and
    /// channels and the channels' units, moves and kept spans by `merge_settings`, in the list's
    /// order, then the metadata, title and encoding.
    pub fn merge_settings(
        &self,
        merging: &Merging,
        stem: String,
    ) -> Result<merge::Settings, String> {
        let tb = self.timebase;
        let inputs = (merging.inputs.iter().enumerate())
            .map(|(g, i)| {
                let q = axis_ratio(Ratio::ONE, tb, i.timebase).ok_or_else(|| {
                    let (a, b) = (tb, i.timebase);
                    not_merged(&tr!(
                        "{first} over {second} has a term past 2^53",
                        first = format!("{}/{}", a.num(), a.den()),
                        second = format!("{}/{}", b.num(), b.den())
                    ))
                })?;
                Ok(MergingInput {
                    name: &i.name,
                    timebase: i.timebase,
                    q,
                    align: self.shape.align(g),
                    stretch: self.shape.lie(g).stretch,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let source = |name: &str| (merging.channels.iter().find(|c| c.name == name))?.source;
        let rows: Vec<MergingRow> = (0..inputs.len())
            .flat_map(|g| self.rows.iter().filter(move |r| r.input == Some(g)))
            .map(|r| MergingRow {
                key: &r.source,
                input: r.input.unwrap_or_default(),
                own: &r.own,
                unit: r.analog.then_some(r.own_unit.as_str()),
                source: source(&r.source),
                take: r.take,
                name: r.called(),
                typed_unit: &r.unit,
                offset: self.shape.offset(r.channel),
                keep: self.kept_own(r.channel).map(|k| (k.start, k.end)),
            })
            .collect();
        let chosen = merge_settings(&inputs, tb, &rows)?;
        let meta = meta_of(&self.rest.meta)?;
        let mut settings = chosen.settings();
        let derived = merging.channels.iter().filter(|c| c.derived);
        for c in derived {
            if let Some(to) = merging.added(c) {
                let of = &mut settings.inputs[c.input].derived;
                of.push((c.own.clone(), to.clone()));
            }
        }
        Ok(merge::Settings {
            title: given(&self.rest.title),
            meta: meta.into_iter().collect(),
            level: self.rest.level,
            block_kib: self.rest.block_kib,
            stem,
            ..settings
        })
    }

    /// Each channel `chosen` takes as Save keeps it, by its name in the capture: its new name,
    /// its move, and the part of its data kept, all in the capture's ticks. A channel worked out
    /// from others lies where the first of them does.
    pub fn kept(&self, chosen: &Chosen) -> Vec<(String, Kept)> {
        let mut kept: Vec<(String, Kept)> = (chosen.channels.iter())
            .filter_map(|(source, name)| {
                let c = self.rows.iter().find(|r| r.source == *source)?.channel;
                let span = self.spans.get(c).cloned().flatten().unwrap_or(0..0);
                let keep = self.shape.keep(c);
                Some((
                    source.clone(),
                    Kept {
                        name: name.clone(),
                        moved: self.shape.offset(c),
                        from: keep.as_ref().map_or(span.start, |k| k.start),
                        to: keep.map_or(span.end, |k| k.end),
                    },
                ))
            })
            .collect();
        for row in self.rows.iter().filter(|r| r.take && r.derived.is_some()) {
            let on = self.first_from(row);
            if let Some((_, k)) = kept.iter().find(|(source, _)| *source == on.source) {
                let name = row.called().to_owned();
                kept.push((row.source.clone(), Kept { name, ..k.clone() }));
            }
        }
        kept
    }

    /// The row of the capture's own channel that `row` is worked out from first; `row`, where it's one.
    fn first_from<'a>(&'a self, row: &'a Row) -> &'a Row {
        let mut on = row;
        while let Some(next) = self.from(on).next() {
            on = next;
        }
        on
    }

    /// The Save of `chosen` to `destination` with what `carry` carries: a copy of the first
    /// conversion's recording, read from `first`, where `chosen` is what that conversion took. None
    /// where the list is a merge's.
    pub fn plan(
        &self,
        chosen: Chosen,
        carry: Carry,
        first: Option<std::fs::File>,
        destination: PathBuf,
    ) -> Option<CapturePlan> {
        let Of::Capture { from, first: took } = &self.of else {
            return None;
        };
        let first =
            (first.filter(|_| chosen == *took)).map(|f| (f, from.found.2, self.stored.clone()));
        Some(CapturePlan {
            origin: Arc::clone(&from.origin),
            chosen,
            first,
            carry,
            destination,
        })
    }

    /// Each channel under the name typed for it, where one is typed, as the view shows it.
    pub fn names(&self) -> Vec<(usize, String)> {
        let added = (self.added.iter()).filter_map(|(c, to)| Some((*c, to.clone()?)));
        (self.rows.iter())
            .filter(|r| !r.name.trim().is_empty())
            .map(|r| (r.channel, r.name.trim().to_owned()))
            .chain(added)
            .collect()
    }

    /// `row`'s own name as it is drawn: whole where another goes by the short one.
    fn shown_own<'a>(&'a self, row: &'a Row) -> &'a str {
        let own = self.names.of(row.channel);
        let another = |short: &str| {
            let mut others = self.rows.iter().filter(|r| r.channel != row.channel);
            others.any(|r| r.called() == short)
        };
        match own.whole == row.own && own.is_short() && !another(own.shown) {
            true => own.shown,
            false => &row.own,
        }
    }

    /// What `row` is called as it is drawn: the name typed, else its own.
    fn shown<'a>(&'a self, row: &'a Row) -> &'a str {
        match row.name.trim() {
            "" if row.own == row.source => self.shown_own(row),
            _ => row.called(),
        }
    }

    /// The rows' channels, in the list's order.
    pub fn order(&self) -> Vec<usize> {
        self.rows.iter().map(|r| r.channel).collect()
    }

    /// The channels worked out here that a merge has no rows for and doesn't take under their own
    /// names: each by its own name with the one typed, None where it isn't taken or was removed.
    pub fn added_as(&self) -> Vec<(String, Option<String>)> {
        let removed = self.removed.iter().map(|r| (r.source.clone(), None));
        (self.rows.iter())
            .filter(|r| r.derived.is_some() && r.analog)
            .map(|r| (r.source.clone(), r.take.then(|| self.named(&r.source))))
            .filter(|(own, to)| to.as_ref() != Some(own))
            .chain(removed)
            .collect()
    }

    /// Where the last channel's data ends, none moved.
    pub fn end(&self) -> i64 {
        let ends = self.spans.iter().flatten().map(|s| s.end);
        ends.max().unwrap_or(0)
    }

    /// Reads the setup of the recording at `path` on a worker, in place of one being read.
    pub fn read_setup(&mut self, ctx: &egui::Context, path: PathBuf) {
        match Pending::spawn(ctx, "read a setup", || Setup::read(path)) {
            Ok(reading) => (self.setup, self.problem) = (Some(reading), None),
            Err(why) => self.problem = Some(tr!("Could not start reading it: {why}", why)),
        }
    }

    pub fn reading_setup(&self) -> bool {
        self.setup.is_some()
    }

    /// A setup read, once it is, taken by the list, and what the view takes of it.
    pub fn poll_setup(&mut self) -> Option<TakenSetup> {
        let read = self.setup.as_ref()?.poll()?;
        self.setup = None;
        let channels: Vec<setup::Channel> = (self.rows.iter())
            .map(|r| setup::Channel {
                source: r.source.clone(),
                name: r.called().to_owned(),
                analog: r.analog,
                worked_out: r.derived.is_some(),
            })
            .collect();
        let read = read.unwrap_or_else(|stopped| Err(stopped.to_string()));
        let taken = match read.and_then(|setup| setup.on(&channels)) {
            Ok(taken) => taken,
            Err(why) => {
                self.problem = Some(why);
                return None;
            }
        };
        (self.taken, self.problem) = (taken.said, None);
        // One worked out here goes with the channel it's from.
        let place = |r: &Row| {
            let on = &self.first_from(r).source;
            (r.channel, taken.rows.iter().position(|t| t.source == *on))
        };
        let places: HashMap<usize, _> = self.rows.iter().map(place).collect();
        self.rows.sort_by_key(|r| places[&r.channel]);
        let mut own = taken.rows.into_iter();
        let rows = (self.rows.iter_mut())
            .map(|row| {
                let new = if row.derived.is_some() {
                    None
                } else {
                    own.next()
                };
                (row.channel, new.map(|new| row.set_up(new.given)))
            })
            .collect();
        Some(TakenSetup {
            rows,
            decoders: taken.decoders,
            hidden: taken.hidden,
        })
    }

    /// What the view changed of the shape: the Time fields show it, and the rows follow `order`,
    /// the recording's channels as the view orders them.
    pub fn follow(&mut self, change: ShapeChange, order: &[usize]) {
        if let ShapeChange::Reordered { .. } = change {
            let mut rest = std::mem::take(&mut self.rows);
            for &c in order {
                if let Some(at) = rest.iter().position(|r| r.channel == c) {
                    self.rows.push(rest.remove(at));
                }
            }
            self.rows.append(&mut rest);
        }
        self.write_times();
        self.write_aligns();
    }

    /// Every head's Aligned by as the shape has it: no alignment empty.
    fn write_aligns(&mut self) {
        for (g, head) in self.heads.iter_mut().enumerate() {
            let ticks = self.shape.align(g);
            let sign = if ticks > 0 { "+" } else { "" };
            head.written = match ticks {
                0 => String::new(),
                ticks => format!("{sign}{}", time_of(ticks, self.timebase)),
            };
            head.align = head.written.clone();
            head.unreadable = false;
        }
    }

    /// Head `g`'s Aligned by into the shape: its recording moves by it, an empty field by none.
    /// Where it reads as no time, the shape stays and the list says so.
    fn take_align(&mut self, g: usize) {
        if self.read_align(g) {
            self.write_aligns();
        }
    }

    /// `take_align`, the field left as typed: whether it read.
    fn read_align(&mut self, g: usize) -> bool {
        let head = &mut self.heads[g];
        match ticks_of(unsigned(&head.align), self.timebase) {
            Ok(ticks) => {
                head.unreadable = false;
                self.problem = None;
                self.shape.set_align(g, ticks.unwrap_or(0));
                true
            }
            Err(Unreadable) => {
                head.unreadable = true;
                self.problem = Some(bad_time(&head.name));
                false
            }
        }
    }

    /// Every row's Time fields as the shape has it: a move of none and a kept span of all of it
    /// empty.
    fn write_times(&mut self) {
        let tb = self.timebase;
        for row in &mut self.rows {
            let d = self.shape.offset(row.channel);
            let keep = kept_own(&self.shape, row.channel);
            row.written = [
                if d == 0 {
                    String::new()
                } else {
                    time_of(d, tb)
                },
                keep.as_ref()
                    .map_or_else(String::new, |k| time_of(k.start, tb)),
                keep.as_ref()
                    .map_or_else(String::new, |k| time_of(k.end, tb)),
            ];
            row.times = row.written.clone();
            row.unreadable = [false; 3];
        }
    }

    /// Row `r`'s Time fields into the shape: its move, and its kept span held inside its data and
    /// a tick long at least, an empty end its data's own. Where one reads as no time, the shape
    /// stays and the list says so.
    fn take_times(&mut self, r: usize) {
        if self.read_times(r) {
            self.write_times();
        }
    }

    /// `take_times`, the fields left as typed: whether they read.
    fn read_times(&mut self, r: usize) -> bool {
        let row = &mut self.rows[r];
        let read = row.times.each_ref().map(|t| ticks_of(t, self.timebase));
        row.unreadable = read.map(|t| t == Err(Unreadable));
        let [Ok(offset), Ok(from), Ok(to)] = read else {
            let row = &self.rows[r];
            let name = match row.own == row.source {
                true => self.shown_own(row),
                false => &row.source,
            };
            self.problem = Some(bad_time(name));
            return false;
        };
        self.problem = None;
        let c = row.channel;
        self.shape.set_offset(c, offset.unwrap_or(0));
        if let Some(span) = self.spans.get(c).cloned().flatten() {
            let read = self.shape.read(c);
            let keep = (from.is_some() || to.is_some()).then(|| {
                from.map_or(i64::MIN, |t| read.place(t))..to.map_or(i64::MAX, |t| read.place(t))
            });
            self.shape
                .set_keep(c, keep.and_then(|k| held_keep(k, span)));
        }
        true
    }

    /// The list's fields, to keep across a merge's previews, as the Open page's keeps them.
    pub fn table_fields(&self) -> TableFields {
        let tb = self.timebase;
        let time = |text: &str| match ticks_of(text, tb) {
            Ok(Some(ticks)) => time_of(ticks, tb),
            Ok(None) => String::new(),
            Err(Unreadable) => text.to_owned(),
        };
        TableFields {
            rows: (self.rows.iter())
                .map(|r| RowFields {
                    source: r.source.clone(),
                    take: r.take,
                    name: r.name.clone(),
                    unit: r.unit.clone(),
                    times: r.times.each_ref().map(|t| time(t)),
                })
                .collect(),
            heads: (self.heads.iter())
                .enumerate()
                .map(|(g, h)| HeadFields {
                    name: h.name.clone(),
                    align: time(unsigned(&h.align)),
                    folded: h.folded,
                    clock: self.shape.clock(g).map(|c| {
                        let pins = c.pins.iter().map(|&t| time_of(t, tb));
                        (c.stretch, pins.collect())
                    }),
                    met: self.met_fields(g),
                })
                .collect(),
            save_as: (self.stem() != self.stem).then(|| self.save_as.clone()),
            rest: self.rest.clone(),
        }
    }

    /// `fields` on this list, each row's and head's by its name, into the shape, as the Open
    /// page restores them, then each row's and head's shape taken.
    pub fn restore_fields(&mut self, fields: &TableFields) {
        for row in &mut self.rows {
            if let Some(kept) = fields.rows.iter().find(|k| k.source == row.source) {
                row.take = kept.take;
                row.name.clone_from(&kept.name);
                // One worked out from others has neither to type.
                if row.derived.is_none() {
                    row.unit.clone_from(&kept.unit);
                    row.times.clone_from(&kept.times);
                }
            }
        }
        for (g, head) in self.heads.iter_mut().enumerate() {
            let kept = fields.head(&head.name);
            (head.align, head.folded) =
                kept.map_or_else(Default::default, |k| (k.align.clone(), k.folded));
            let clock = kept.and_then(|k| k.clock.as_ref()).map(|(stretch, pins)| {
                let pins = pins.iter().filter_map(|t| ticks_of(t, self.timebase).ok()?);
                Clock {
                    stretch: *stretch,
                    pins: pins.collect(),
                }
            });
            self.shape.set_clock(g, clock);
        }
        if let Some(save_as) = &fields.save_as {
            self.save_as.clone_from(save_as);
        }
        self.rest.clone_from(&fields.rest);
        // Every one read, whether or not one before it didn't.
        let mut read = true;
        for r in 0..self.rows.len() {
            read &= self.read_times(r);
        }
        let mut aligned = true;
        for g in 0..self.heads.len() {
            aligned &= self.read_align(g);
        }
        for g in 0..self.heads.len() {
            let kept = fields.head(&self.heads[g].name);
            let met = kept.and_then(|k| self.met_again(k.met.as_ref()?));
            self.shape.set_met(g, met);
        }
        // Fields that read are written as the shape has them; one that doesn't stays as kept.
        if read {
            self.write_times();
        }
        if aligned {
            self.write_aligns();
        }
    }

    /// Whether the recording's channel `channel` is taken; None where the list doesn't say.
    pub fn taken(&self, channel: usize) -> Option<bool> {
        let row = self.rows.iter().find(|r| r.channel == channel);
        let added = || self.added.iter().find(|(c, _)| *c == channel);
        (row.map(|r| r.take)).or_else(|| added().map(|(_, to)| to.is_some()))
    }

    /// How much of the capture Save writes, where a channel taken is trimmed.
    fn trimmed(&self) -> Option<String> {
        let shapes = self.shape.shaped();
        let channels: Vec<Trimmed> = (self.rows.iter().filter(|r| r.take))
            .filter_map(|r| {
                let shape = shapes.iter().find(|s| s.channel == r.channel);
                Some(Trimmed {
                    data: self.spans.get(r.channel)?.clone()?,
                    moved: shape.map_or(0, |s| s.by),
                    keep: self.shape.keep(r.channel),
                })
            })
            .collect();
        trimmed(&channels, self.timebase)
    }

    /// What the conversion found: the recording's size and how long it took, with every channel though
    /// one is left out, or how much of the capture Save writes once a channel is trimmed, and how each
    /// analog channel is stored.
    pub fn found(&self) -> Option<String> {
        let whole = match self.rows.iter().all(|r| r.take) || self.took.is_empty() {
            true => self.took.clone(),
            false => tr!("{facts}, with every channel", facts = self.took),
        };
        let took = self.trimmed().unwrap_or(whole);
        said([&took, &self.stored, ""])
    }

    /// The capture as it was before it's converted, or what a merge is.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the list has a row for `channel`.
    pub fn lists(&self, channel: usize) -> bool {
        self.rows.iter().any(|r| r.channel == channel)
    }

    /// Whether `channel` can have a row in the view: one of the list's, or one that a merge derives,
    /// where the capture it was worked out on took it.
    pub fn holds(&self, channel: usize) -> bool {
        let derives = || self.merged().is_some() && self.taken(channel) != Some(false);
        self.lists(channel) || derives()
    }

    /// Puts the reader in `channel`'s name, as its row is next drawn.
    pub fn rename(&mut self, channel: usize) {
        self.naming = Some(channel);
    }

    /// Takes row `r`, a channel worked out from others, off the list, unless another is worked out
    /// from it. The channel it was.
    fn take_away(&mut self, r: usize) -> Option<usize> {
        let source = self.rows[r].source.clone();
        let user = (self.rows.iter())
            .find(|u| (u.derived.as_ref()).is_some_and(|d| d.operands().contains(&source)));
        if let Some(user) = user {
            let (user, its) = (self.shown(user), self.shown(&self.rows[r]));
            self.problem = Some(tr!(
                "{name} is worked out from {other}: remove it first.",
                name = user,
                other = its
            ));
            return None;
        }
        self.problem = None;
        let row = self.rows.remove(r);
        let channel = row.channel;
        self.removed.push(row);
        Some(channel)
    }

    /// Lays the list's fields out in the room that the graph `shown` has for them, over which they are
    /// drawn, `idle` where they take changes.
    pub fn at_rows(&mut self, ui: &mut Ui, p: &Palette, shown: &Shown, idle: bool) -> AtRows {
        let mut asked = AtRows::default();
        let Some(rooms) = &shown.rooms else {
            return asked;
        };
        let all = ui.clip_rect();
        let mut inside = UiBuilder::new().max_rect(all);
        if !idle {
            inside = inside.disabled();
        }
        let mut ui = ui.new_child(inside);
        let names = shown.plot.start;
        self.on_heads(&mut ui, p, rooms, names);
        self.fields(&mut ui, p, (rooms, all, names), &mut asked);
        asked
    }
}

/// The list set as a test asks, as a reader's typing and ticking would set it.
#[cfg(test)]
impl Shaping {
    /// Each `[name in the capture, name]` of `channels` taken under its name, in that order; the
    /// rest not taken, after them.
    pub fn take_as(&mut self, channels: &[(String, String)]) {
        let place = |r: &Row| channels.iter().position(|(c, _)| *c == r.source);
        self.rows.sort_by_key(|r| place(r).unwrap_or(usize::MAX));
        for row in &mut self.rows {
            row.take = place(row).is_some();
            if let Some(i) = place(row) {
                let (own, to) = &channels[i];
                row.name = if own == to { String::new() } else { to.clone() };
            }
        }
    }

    /// The unit typed for the channel named `name`.
    pub fn unit_as(&mut self, name: &str, unit: &str) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.called() == name) {
            row.unit = unit.into();
        }
    }

    /// The rate, the title, the metadata field's text and the encoding, as typed.
    pub fn fields_as(&mut self, rate: &str, title: &str, meta: &str, level: i32, block_kib: u32) {
        self.rate = rate.into();
        self.rest.title = title.into();
        self.rest.meta = meta.into();
        self.rest.level = level;
        self.rest.block_kib = block_kib;
    }

    /// The recording's channel the row named `name` stands for, and where its data lies.
    pub fn channel_named(&self, name: &str) -> Option<(usize, Range<i64>)> {
        let row = self.rows.iter().find(|r| r.called() == name)?;
        Some((row.channel, self.spans.get(row.channel)?.clone()?))
    }
}

/// An alignment without the + that one is shown with.
fn unsigned(align: &str) -> &str {
    let align = align.trim();
    align.strip_prefix('+').unwrap_or(align)
}

/// What `shape` keeps of `channel`'s data, in ticks as long as its own clock says.
fn kept_own(shape: &ShapeState, channel: usize) -> Option<Range<i64>> {
    let read = shape.read(channel);
    let keep = shape.keep(channel)?;
    Some(read.tick(keep.start)..read.tick(keep.end))
}

/// The `parts` there are, as one line.
pub fn said(parts: [&str; 3]) -> Option<String> {
    let said: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    (!said.is_empty()).then(|| said.join("  "))
}

/// What the capture's reader left out, each with why, in the form its words take it.
fn skipped(described: &Described) -> Vec<(String, String)> {
    (described.skipped.iter())
        .map(|s| (s.name.clone(), s.reason.clone()))
        .collect()
}

fn notes(described: &Described) -> Vec<String> {
    described.notes.iter().map(ToString::to_string).collect()
}

/// Marks `edit` as one whose text says none of what it is for, where that is so.
fn say_unreadable(ui: &egui::Ui, edit: &egui::Response, unreadable: bool) {
    if unreadable {
        ui.ctx().accesskit_node_builder(edit.id, |node| {
            node.set_invalid(egui::accesskit::Invalid::True);
        });
    }
}

/// Puts the reader in the field `edit` with all of its `text` selected.
pub(crate) fn take_whole(ctx: &egui::Context, edit: egui::Id, text: &str) {
    let all = egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(text.chars().count()),
    );
    let mut state = egui::text_edit::TextEditState::load(ctx, edit).unwrap_or_default();
    state.cursor.set_char_range(Some(all));
    state.store(ctx, edit);
    ctx.memory_mut(|m| m.request_focus(edit));
}
