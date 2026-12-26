//! Recordings merged as the reader adds them, as the Open page's Add merges them: the recording
//! shown, or the merge shown, then each recording added in the set's order with its sidecar, then
//! a capture added, converted whole first. Each is named in the merge as the page names it, and
//! they are merged on one time axis into a spool file on a worker with each pass's progress, at
//! zstd level 1 with no annotations, copying blocks where they can be copied; then opened from
//! there, shaped, with the list's fields as they were. Cancel stops the merge at its next channel
//! or run of items, and the spool goes with the worker's end. Remove merges what is left the same
//! way, or opens the one left alone. Save merges them again with their sidecars and the list's
//! settings (crate::save::save_merge).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use eframe::egui;
use escapement_tickwave_egui::view::format::header::Header;
use escapement_tickwave_egui::view::format::mapping::Mapping;
use escapement_tickwave_egui::view::format::model::Ratio;
use escapement_tickwave_import::merge;

use crate::capture::Capture;
use crate::capture_list::{First, TableFields};
use crate::capture_words::{
    added_unopened, capture_name, failed, input_name, left_out, merged_name, no_channels,
    not_added, not_merged, unread_to_add,
};
use crate::convert::{self, Progress, Unconverted};
use crate::explain::Failure;
use crate::facts::finest;
use crate::files::{CaptureFiles, beside_capture, sidecar};
use crate::source::{self, Hand, Item, Source};
use crate::spool;

/// The preview's zstd level: its encoding barely moves a merge's cost, and Save writes at the
/// level the list gives.
const PREVIEW_LEVEL: i32 = 1;

/// A recording a merge takes.
#[derive(Clone)]
pub struct Input {
    /// Its name in the merge: its file's, or `name (2)` where another has that.
    pub name: String,
    /// Its file's name without .tickwave, which names a clashing channel apart.
    pub stem: String,
    pub source: Source,
    /// Its sidecar's hand-written file, chosen with it; without one, the one beside it.
    pub hand: Option<Hand>,
    /// A capture's first conversion, which shapes the capture alone again where a Remove leaves
    /// it the only one.
    pub capture: Option<First>,
    /// The channels worked out on that capture that the merge doesn't take under their own names,
    /// by those names, as its list had them: each's new name, None for one not taken.
    pub added: Vec<(String, Option<String>)>,
    /// Its ticks a second, and the ticks of it one tick of its finest source spans, once read.
    pub timebase: Ratio,
    pub step: Ratio,
}

impl Input {
    /// The recording `source` holds, with its sidecar `hand`, named `name` and, where another of
    /// `inputs` has that, `name (2)` and on.
    pub fn named(
        name: &str,
        stem: String,
        source: Source,
        hand: Option<Hand>,
        inputs: &[Input],
    ) -> Self {
        let names: Vec<&str> = inputs.iter().map(|i| i.name.as_str()).collect();
        Self {
            name: input_name(name, &names),
            stem,
            source,
            hand,
            capture: None,
            added: Vec::new(),
            timebase: Ratio::ONE,
            step: Ratio::ONE,
        }
    }

    /// The recording, as the merge reads it, with no annotations.
    fn read(&self) -> Result<merge::Input, merge::Error> {
        let mut input = self.carrying(None)?;
        input.bundled = None;
        Ok(input)
    }

    /// The recording, as the merge reads it, with the sidecar it bundles, else `sidecar`.
    pub fn carrying(
        &self,
        sidecar: Option<BTreeMap<String, String>>,
    ) -> Result<merge::Input, merge::Error> {
        let bytes = (self.source.input()).map_err(|e| merge::Error::Io(self.name.clone(), e))?;
        let mut input = merge::Input::read(bytes, self.stem.clone())?;
        if input.bundled.is_none() {
            input.bundled = sidecar;
        }
        Ok(input)
    }

    /// Its sidecar's files by name, as the viewer would open it with the recording: the one
    /// chosen with it, else the one beside it; None where it has none.
    pub fn sidecar(&self) -> Result<Option<BTreeMap<String, String>>, String> {
        let loaded = Hand::load(self.hand.clone(), &self.source);
        // The merge would leave out an include's lines without a word.
        if !loaded.unread.is_empty() {
            return Err(loaded.unread.join("; "));
        }
        Ok(loaded.sidecar?.map(|s| {
            let mut files: BTreeMap<String, String> = s.files.into_iter().collect();
            files.insert(source::filename(&s.path), s.hand);
            files
        }))
    }

    /// The recording read, its timebase and step taken from it.
    fn check(&mut self) -> Result<merge::Input, merge::Error> {
        let read = self.read()?;
        let r = &read.recording;
        self.timebase = r.timebase;
        self.step = finest(
            r.timebase,
            r.sources.iter().map(|s| (s.stretch, s.timebase)),
        );
        Ok(read)
    }
}

/// A recording's file name without .tickwave, in any case.
pub fn stem_of(name: &str) -> String {
    let end = ".tickwave";
    match name.to_ascii_lowercase().ends_with(end) {
        // The end is ASCII, so it is as many bytes in `name` as in its lower case.
        true => name[..name.len() - end.len()].to_owned(),
        false => name.to_owned(),
    }
}

/// A channel of a merged recording: its name in the merge, the recording it came from, its name
/// there, and whether it is derived from others; its source's ticks a second and the merged ticks
/// one of them spans, None for a derived one or a merge that states no sources; and where its
/// source's ticks lie in the recording it came from, None for a derived one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub name: String,
    pub input: usize,
    pub own: String,
    pub derived: bool,
    pub source: Option<(Ratio, Ratio)>,
    pub mapping: Option<Mapping>,
}

/// The recordings a merge shown merged, in order, and where each of its channels came from.
pub struct Merging {
    pub inputs: Vec<Input>,
    pub channels: Vec<Channel>,
}

impl Merging {
    /// What the merge takes `channel` as in place of its own name, where it was worked out on a
    /// capture: its new name, or None where it wasn't taken there.
    pub fn added(&self, channel: &Channel) -> Option<&Option<String>> {
        let added = &self.inputs.get(channel.input)?.added;
        let (_, to) = (added.iter()).find(|(own, _)| channel.derived && *own == channel.own)?;
        Some(to)
    }
}

/// Each channel of the merge `header` describes, as it came from the recordings `read`: a stored
/// channel's recording is the one whose run of sources holds its source, and each takes the next
/// of that recording's channels, as the merge takes every channel of each in order; a derived
/// one's is its first operand's.
fn channels(read: &[merge::Input], header: &Header) -> Vec<Channel> {
    let firsts: Vec<usize> = (read.iter())
        .scan(0, |at, r| {
            let first = *at;
            *at += r.recording.sources.len();
            Some(first)
        })
        .collect();
    let input_of = |s: u32| firsts.iter().rposition(|&f| f <= s as usize).unwrap_or(0);
    let (mut stored, mut derived) = (vec![0; read.len()], vec![0; read.len()]);
    let mut out: Vec<Channel> = Vec::new();
    for c in &header.channels {
        let input = input_of(c.source);
        let own = read[input].recording.channels.get(stored[input]);
        let mapping = read[input].mapping(stored[input]);
        stored[input] += 1;
        let s = c.source as usize;
        out.push(Channel {
            name: c.name.clone(),
            input,
            own: own.map_or_else(|| c.name.clone(), |o| o.name.clone()),
            derived: false,
            source: (header.sources.get(s))
                .and_then(|source| Some((source.timebase, header.m(s)?))),
            mapping,
        });
    }
    for d in &header.derived {
        let first = d.operands.first();
        let input = (out.iter())
            .find(|c| Some(&c.name) == first)
            .map_or(0, |c| c.input);
        let own = read[input].recording.derived.get(derived[input]);
        derived[input] += 1;
        out.push(Channel {
            name: d.name.clone(),
            input,
            own: own.map_or_else(|| d.name.clone(), |o| o.name.clone()),
            derived: true,
            source: None,
            mapping: None,
        });
    }
    out
}

/// What an Add merges: the recordings merged so far, or the one shown; then the recordings added,
/// by their places in `items`, in the set's order, each with its sidecar's files there; then the
/// capture added, where there is one. The list's fields go on the merge's list as they were.
pub struct Adding {
    pub inputs: Vec<Input>,
    pub recordings: Vec<(usize, Vec<usize>)>,
    pub capture: Option<CaptureFiles>,
    pub items: Vec<Item>,
    pub fields: Option<TableFields>,
}

impl Adding {
    /// The merged recording's name, without .tickwave.
    pub fn name(&self) -> String {
        let added = (self.recordings.iter()).map(|(r, _)| stem_of(&self.items[*r].name));
        let capture = self.capture.iter().map(|c| c.stem.clone());
        let stems: Vec<String> = (self.inputs.iter().map(|i| i.stem.clone()))
            .chain(added)
            .chain(capture)
            .collect();
        merged_name(&stems)
    }
}

/// What `adding` merges, merged into a spool file in `spools` and opened, with the recordings it
/// merged; or why not, in the Open page's words. `cancelled` is the open's own flag, which Cancel
/// sets too.
pub fn add(
    ctx: &egui::Context,
    adding: Adding,
    spools: &Path,
    progress: &Progress,
    cancelled: &AtomicBool,
) -> Result<Capture, Failure> {
    let say = |message: String| Failure::Other { message };
    let name = adding.name();
    let Adding {
        mut inputs,
        recordings,
        capture,
        items,
        fields,
    } = adding;
    for (r, sidecar) in &recordings {
        let item = &items[*r];
        let Some(source) = item.source() else {
            continue;
        };
        let jsonl: Vec<&Item> = sidecar.iter().skip(1).map(|&j| &items[j]).collect();
        let hand = (sidecar.first()).and_then(|&h| source::hand(&items[h], &jsonl, &source.path()));
        let input = Input::named(&item.name, stem_of(&item.name), source, hand, &inputs);
        inputs.push(input);
    }
    // A recording that won't read isn't added, nor is the capture converted.
    let mut read = Vec::with_capacity(inputs.len() + 1);
    for input in &mut inputs {
        read.push((input.check()).map_err(|e| say(not_added(&e.to_string())))?);
    }
    if let Some(chosen) = capture {
        let first = chosen.files.first().map_or("", |&i| items[i].name.as_str());
        let captured = capture_name(chosen.kind, &chosen.stem, first);
        // A sidecar among the files goes with a recording there, not with the capture.
        let names = items.iter().map(|i| &i.name).filter(|n| !sidecar(n));
        let beside = beside_capture(&names.cloned().collect::<Vec<_>>());
        let converted = convert::convert(&chosen, &items, beside, spools, progress, cancelled);
        let (source, first) = converted.map_err(|why| {
            say(match why {
                Unconverted::Unread(why) => unread_to_add(&captured, &why),
                Unconverted::Empty(skipped) => {
                    let words = [no_channels(&captured), left_out(&skipped)];
                    words.join(" ").trim_end().to_owned()
                }
                Unconverted::Failed(why) => failed(&why, false),
            })
        })?;
        let mut input = Input::named(&captured, chosen.stem, source, None, &inputs);
        input.capture = Some(first);
        let checked = input.check();
        read.push(checked.map_err(|e| say(added_unopened(&captured, &e.to_string())))?);
        inputs.push(input);
    }
    let settings = merge::Settings {
        level: PREVIEW_LEVEL,
        stem: name.clone(),
        ..merge::Settings::default()
    };
    let open = || inputs.iter().map(Input::read).collect();
    let mut spool = spool::create(spools).map_err(|e| say(failed(&e.to_string(), true)))?;
    progress.merging();
    let merged = merge::merge(&open, &settings, progress, spool.as_file_mut())
        .map_err(|e| say(not_merged(&e.to_string())))?;
    let beside = (inputs.first())
        .and_then(|i| i.source.path().parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let spooled = source::Converted {
        spool,
        name: format!("{name}.tickwave"),
        beside,
    };
    let mut capture = Capture::open_source(ctx, Source::Converted(Arc::new(spooled)), None)?;
    let channels = channels(&read, &merged.header);
    capture.start_merging(Merging { inputs, channels }, fields);
    Ok(capture)
}

/// The recording `input` alone, as Remove leaves it: a capture shaped again from its first
/// conversion with the list's `fields`, or a recording opened with its sidecar; or why not.
pub fn alone(
    ctx: &egui::Context,
    input: Input,
    fields: Option<TableFields>,
) -> Result<Capture, Failure> {
    let Some(first) = input.capture else {
        return Capture::open_source(ctx, input.source, input.hand);
    };
    let mut capture = Capture::open_source(ctx, input.source, None)?;
    capture.start_shaping(first);
    if let Some(mut fields) = fields {
        fields.add(&input.added);
        capture.restore_fields(fields);
    }
    Ok(capture)
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use escapement_tickwave_egui::view::shape::ChannelShape;
    use escapement_tickwave_egui::view::{Cache, Recording};
    use escapement_tickwave_format::encode::{Options, encode};
    use escapement_tickwave_format::model::{
        self, ChannelData, Digital, Kept, Offset, Shaping as Stated, SourceFormat,
    };

    use super::*;
    use crate::capture_list::Shaping;

    /// A recording at `hz` of one wire, `name`, an edge every 7 of its ticks: `length` ticks from
    /// the source's tick `from`, the wire moved by `offset`, as Save writes one trimmed and moved.
    fn wire(name: &str, hz: u64, from: i64, offset: i64, length: i64) -> Vec<u8> {
        let to = from + length;
        let edges: Vec<i64> = (from + 3..to).step_by(7).collect();
        let hz = Ratio::integer(hz).unwrap();
        let mut source = model::Source::new(SourceFormat::Other("test".into()), hz);
        source.origin = -(from + offset);
        let delay = (offset != 0).then(|| Offset::new(offset, Offset::DELAY.into()));
        let kept = (from != 0 || offset != 0).then_some(Kept { from, to });
        let recording = model::Recording {
            timebase: hz,
            length,
            channels: vec![model::Channel {
                name: name.into(),
                source_name: name.into(),
                source: 0,
                data: ChannelData::Digital(Digital {
                    initial: false,
                    end: to,
                    count: edges.len() as u64,
                    edges: Box::new(edges.into_iter()),
                    gaps: Vec::new(),
                }),
                shaping: Stated::default().with_offset(delay).with_kept(kept),
            }],
            derived: Vec::new(),
            sources: vec![source],
        };
        encode(recording, &Options::default()).unwrap()
    }

    #[test]
    fn an_include_that_doesnt_read_is_an_error_and_not_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.tickwave");
        std::fs::write(
            dir.path().join("a.annotations.toml"),
            "include = [\"g.jsonl\"]",
        )
        .unwrap();
        std::fs::write(dir.path().join("g.jsonl"), [0xff]).unwrap();
        let input = Input::named("a", "a".into(), Source::File(path), None, &[]);
        assert!(input.sidecar().unwrap_err().contains("g.jsonl"));
        std::fs::write(dir.path().join("g.jsonl"), "{}").unwrap();
        assert_eq!(input.sidecar().unwrap().unwrap().len(), 2);
    }

    fn merged(inputs: &[Input], settings: &merge::Settings) -> Result<Vec<u8>, merge::Error> {
        let open = || inputs.iter().map(Input::read).collect();
        let mut out = std::io::Cursor::new(Vec::new());
        merge::merge(&open, settings, &Quiet, &mut out)?;
        Ok(out.into_inner())
    }

    struct Quiet;

    impl escapement_tickwave_import::convert::Progress for Quiet {
        fn start(
            &self,
            _: escapement_tickwave_import::convert::Pass<'_>,
            _: u64,
        ) -> escapement_tickwave_import::convert::Step {
            Arc::new(|_| {})
        }
    }

    /// A merge's trims reach the decode where Save cuts, at any merged tick: over rates that share
    /// a multiple, and rates whose multiple is past 2^53, which merge at the fastest one, a tick of
    /// the slower spanning part of a tick more than one of the merge's; and of each, recordings
    /// whole, recordings trimmed and moved before, and a merge merged again. The ticks as the bars
    /// have them aren't Save's for many, so the landing is what makes them so.
    #[test]
    fn a_merges_trims_land_where_save_cuts() {
        let dir = tempfile::tempdir().unwrap();
        // Shares no factor with 1 GHz, whose tick is less than two of its.
        let near = 599_999_983;
        let whole = |name: &str, hz| wire(name, hz, 0, 0, 30_000);
        let cut = |name: &str, hz| wire(name, hz, 1_234_567, -89, 30_000);
        let again = {
            let path = |n: &str| dir.path().join(n);
            std::fs::write(path("p.tickwave"), whole("P", 7_000_003)).unwrap();
            std::fs::write(path("q.tickwave"), cut("Q", 9_999_991)).unwrap();
            let input = |n: &str| Input::named(n, stem_of(n), Source::File(path(n)), None, &[]);
            let inputs = [input("p.tickwave"), input("q.tickwave")];
            merged(&inputs, &merge::Settings::default()).unwrap()
        };
        let cases: [(&str, Vec<Vec<u8>>, bool); 6] = [
            (
                "a shared multiple",
                vec![whole("A", 100_000_000), whole("B", 12_000_000)],
                true,
            ),
            (
                "a shared multiple, trimmed before",
                vec![cut("A", 100_000_000), cut("B", 12_000_000)],
                true,
            ),
            (
                "the fastest rate",
                vec![whole("A", 1_000_000_000), whole("B", near)],
                false,
            ),
            (
                "the fastest rate, trimmed before",
                vec![cut("A", 1_000_000_000), cut("B", near)],
                false,
            ),
            (
                "the fastest rate, far apart",
                vec![cut("A", 1_000_000_000), cut("B", 299_999_977)],
                false,
            ),
            (
                "a merge again, at the fastest rate",
                vec![cut("A", 999_999_999), again],
                false,
            ),
        ];
        // xorshift64*: the same trims every run.
        let mut state = 0x5EED_u64;
        let mut between = |from: i64, to: i64| {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            from + (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 8) as i64 % (to - from)
        };
        for (what, files, multiple) in cases {
            let mut inputs = Vec::new();
            for (k, file) in files.iter().enumerate() {
                let name = format!("{what} {k}.tickwave");
                let path = dir.path().join(&name);
                std::fs::write(&path, file).unwrap();
                let input = Input::named(&name, stem_of(&name), Source::File(path), None, &inputs);
                inputs.push(input);
            }
            let read: Vec<merge::Input> = inputs.iter_mut().map(|i| i.check().unwrap()).collect();
            let file = merged(&inputs, &merge::Settings::default()).unwrap();
            let open =
                |file: Vec<u8>| Recording::open(Arc::new(file), Cache::new(1 << 24)).unwrap();
            let header = |file: &[u8]| {
                escapement_tickwave_format::decode::Footer::parse_file(file)
                    .unwrap()
                    .header
            };
            let channels = channels(&read, &header(&file));
            let preview = open(file);
            let tb = preview.timebase();
            let whole_multiple = inputs.iter().all(|i| {
                let ticks = u128::from(tb.num()) * u128::from(i.timebase.den());
                ticks % (u128::from(tb.den()) * u128::from(i.timebase.num())) == 0
            });
            assert_eq!(whole_multiple, multiple, "{what}: the axis's rate");
            let merging = Merging { inputs, channels };
            let n = preview.channels().len();
            let known: Vec<_> = (0..n)
                .map(|c| preview.known(c).ok().map(|k| k.start()..k.end()))
                .collect();
            let mappings: Vec<_> = (0..n).map(|c| preview.mapping(c).ok()).collect();
            let list = || {
                let infos = preview.channels();
                Shaping::merging(&merging, "m".into(), infos, known.clone(), &mappings, tb)
            };
            let (mut held, mut apart) = (0, 0);
            for _ in 0..60 {
                let mut list = list();
                for (c, span) in known.iter().enumerate() {
                    let span = span.clone().unwrap();
                    let from = between(span.start, span.end - 100);
                    let to = between(from + 50, span.end);
                    list.shape.set_keep(c, Some(from..to));
                }
                let settings = merge::Settings {
                    level: 1,
                    ..list.merge_settings(&merging, "m".into()).unwrap()
                };
                let saved = header(&merged(&merging.inputs, &settings).unwrap());
                let trims = |shape: &[ChannelShape]| -> Vec<_> {
                    let shaped = preview.shaped(shape).unwrap();
                    (0..n).map(|c| shaped.trim(c).unwrap()).collect()
                };
                let kept: Vec<Range<i64>> = (saved.channels.iter())
                    .map(|c| c.shaping.kept.unwrap())
                    .map(|k| k.from..k.to)
                    .collect();
                assert_eq!(trims(&list.as_saved()), kept, "{what}");
                let as_drawn = trims(&list.shape.shaped());
                apart += as_drawn.iter().zip(&kept).filter(|(a, b)| a != b).count();
                held += n;
            }
            assert!(
                apart > held / 20,
                "{what}: {apart} of {held} land elsewhere"
            );
        }
    }
}
