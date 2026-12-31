//! Where the reader left off in the last recordings, which each opens again as: the file it is kept
//! in, and what this window writes to it. A recording is known by its content id alone, so a copy or
//! a renamed one is the same, and the file holds no name of a file and no address.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use eframe::egui::Context;
use escapement_tickwave_desktop as desktop;
use escapement_tickwave_format::annotations::{Analysis, Overlay, Persistence, View};
use escapement_tickwave_words::tr;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::tabs::TabId;

/// Beside the settings, which are read at each start and held short.
pub const LEFT_OFF: &str = "tickwave-viewer-left-off.json";
/// The recordings kept, the last opened first.
const MOST: usize = 100;
/// Seconds from one write to the next while a recording is open.
const EVERY: f64 = 10.0;
/// Of the file's format: one that a later version wrote is neither read nor written.
const VERSION: u64 = 1;

/// What the reader changed of the sidecar's, and what that said then: a sidecar that says otherwise
/// since wins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Changed<T> {
    pub saved: T,
    pub mine: T,
}

/// How a recording was left, in what differs from how it was saved; the default where nothing does.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Left {
    /// The channels shown, in their order, and the stretch, where either differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<Changed<View>>,
    /// The rows' heights in points, by channel.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub heights: BTreeMap<String, f32>,
    /// The channels with a row of how long each pulse lasts, and how tall that is where it was set.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lengths: BTreeMap<String, Option<f32>>,
    /// The value scales set, by channel: the lowest value and the highest.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub scales: BTreeMap<String, (f64, f64)>,
    /// The channels whose values fit what the window shows.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fitted: Vec<String>,
    /// The channels whose rows stay in sight at the top.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// The decoders open, by their ids, where the reader has opened or shut any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened: Option<Vec<String>>,
    /// Cursors A and B, in ticks.
    pub cursors: [Option<i64>; 2],
    /// The decoders, as their `[[decode]]` tables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decoders: Option<Changed<Vec<Analysis>>>,
    /// The persistence views, as their `[[persistence]]` tables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub laid: Option<Changed<Vec<Persistence>>>,
    /// The analog channels that share rows, as their `[[overlay]]` tables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared: Option<Changed<Vec<Overlay>>>,
    /// The list open in the shelf.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lists: Option<Lists>,
    /// The errors the reader expects, where the sidecar says otherwise.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "errors")]
    pub expected: Option<Vec<Errors>>,
}

/// Errors the reader expects, by names that outlast a change of the decoders.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Errors {
    /// Those that say this.
    Words(String),
    /// All of a kind, by its name, of the decoder of this id.
    Kind { decoder: String, kind: String },
}

/// Without those that another viewer names otherwise.
fn errors<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Vec<Errors>>, D::Error> {
    let there = Value::deserialize(from)?;
    let known = |e: &Value| serde_json::from_value(e.clone()).ok();
    Ok(there
        .as_array()
        .map(|all| all.iter().filter_map(known).collect()))
}

/// A list that opens with nothing read for it: neither a find nor the errors, which are looked for
/// as the reader asks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lists {
    /// The decoder's of this id.
    Decoder(String),
    Notes,
    /// What each channel does from A to B.
    Cursors,
}

/// A recording as it stands, to be kept.
#[derive(Clone, Debug)]
pub struct Leaving {
    pub id: String,
    pub now: Left,
    /// As the file had it when this window last read or wrote it.
    pub had: Left,
}

/// What the file has of recording `id` since the tab `by` wrote it. Another tab with the same recording
/// hasn't seen that: it finds it in the file as another window does, and isn't written over it.
#[derive(Clone, Debug)]
pub struct Wrote {
    pub by: TabId,
    pub id: String,
    pub left: Left,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    id: String,
    #[serde(flatten)]
    left: Left,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct File {
    version: u64,
    /// An `Entry` each. One that doesn't read is passed over, and stays.
    recordings: Value,
}

impl Default for File {
    fn default() -> Self {
        Self {
            version: VERSION,
            recordings: Value::Null,
        }
    }
}

impl File {
    fn recordings(&mut self) -> io::Result<&mut Vec<Value>> {
        if self.version > VERSION {
            return Err(io::Error::other(tr!(
                "a later version of the viewer wrote it"
            )));
        }
        if !self.recordings.is_array() {
            self.recordings = Value::Array(Vec::new());
        }
        (self.recordings.as_array_mut()).ok_or_else(|| io::Error::other(tr!("it holds no list")))
    }
}

fn place(recordings: &[Value], id: &str) -> Option<usize> {
    recordings.iter().position(|r| r["id"] == id)
}

fn read(recording: &Value) -> Option<Left> {
    Some(
        serde_json::from_value::<Entry>(recording.clone())
            .ok()?
            .left,
    )
}

/// The file, for a recording that opens on a worker, and how much it takes from there.
#[derive(Clone)]
pub struct From {
    pub file: PathBuf,
    /// All of how it was left. Else what the reader has set up and hasn't saved: the decoders, the
    /// persistence views, the rows that channels share, and the errors they expect.
    pub whole: bool,
}

impl From {
    /// How recording `id` opens.
    pub fn open(&self, id: &str) -> Option<Left> {
        let left = open(&self.file, id)?;
        Some(match self.whole {
            true => left,
            false => Left {
                decoders: left.decoders,
                laid: left.laid,
                shared: left.shared,
                expected: left.expected,
                ..Left::default()
            },
        })
    }
}

/// How recording `id` was left, by the file at `path`, which has it as the last opened from now on.
pub fn open(path: &Path, id: &str) -> Option<Left> {
    let mut file: File = desktop::kept(path).ok()?;
    let recordings = file.recordings().ok()?;
    let at = place(recordings, id)?;
    let left = read(&recordings[at])?;
    if at > 0 {
        // Where it can't be written, it's only dropped sooner.
        let _ = desktop::change_spare(path, |file: &mut File| {
            let recordings = file.recordings()?;
            let at = place(recordings, id).unwrap_or(0);
            if let Some(first) = recordings.get_mut(..=at) {
                first.rotate_right(1);
            }
            Ok(at > 0)
        });
    }
    Some(left)
}

/// Writes how a recording stands to the file at `path`, and gives what this window has seen there.
/// Its decoders, its persistence views and the rows its channels share are in the file wherever this
/// succeeds.
fn keep(path: &Path, leaving: &Leaving) -> io::Result<Left> {
    let Leaving { id, now, had } = leaving;
    let sets_up = now.decoders.is_some() || now.laid.is_some() || now.shared.is_some();
    if now == had && !sets_up {
        // What another window has written since stays.
        return Ok(now.clone());
    }
    desktop::change_spare(path, |file: &mut File| {
        let recordings = file.recordings()?;
        let at = place(recordings, id);
        let there = at.and_then(|at| read(&recordings[at])).unwrap_or_default();
        let left = Left {
            decoders: together(&there.decoders, &now.decoders, &had.decoders)?,
            laid: together(&there.laid, &now.laid, &had.laid)?,
            shared: together(&there.shared, &now.shared, &had.shared)?,
            ..if now == had { there } else { now.clone() }
        };
        let entry = Entry {
            id: id.clone(),
            left: left.clone(),
        };
        let entry = serde_json::to_value(entry)?;
        match at {
            Some(at) if left == Left::default() => {
                recordings.remove(at);
            }
            None if left == Left::default() => return Ok(false),
            Some(at) if recordings[at] == entry => return Ok(false),
            Some(at) => recordings[at] = entry,
            None => recordings.insert(0, entry),
        }
        recordings.truncate(MOST);
        Ok(true)
    })?;
    Ok(now.clone())
}

/// The decoders, the persistence views, or the rows that channels share, that the file has from now
/// on, where it has those of `there`. Those another window has changed since stay where this one
/// changed none; where both did it's refused, for the reader to be asked rather than lose either.
fn together<T: Clone + PartialEq>(
    there: &Option<Changed<T>>,
    now: &Option<Changed<T>>,
    had: &Option<Changed<T>>,
) -> io::Result<Option<Changed<T>>> {
    match now {
        mine if there.is_none() || [had, mine].contains(&there) => Ok(mine.clone()),
        None => Ok(there.clone()),
        Some(_) => Err(io::Error::other(tr!("another window has others on it"))),
    }
}

/// The file, and what this window writes to it.
#[derive(Default)]
pub struct Memory {
    /// Without one, nothing is kept.
    file: Option<PathBuf>,
    /// When to look next whether there is something to write, in input time.
    due: f64,
    /// A write under way, of a tab's recording with this id.
    writing: Option<(TabId, String, JoinHandle<Option<Left>>)>,
    /// The tab last written.
    last: Option<TabId>,
}

impl Memory {
    pub fn new(file: Option<PathBuf>) -> Self {
        Self {
            file,
            ..Self::default()
        }
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Waits for a write under way, so that no older state lands on a newer one.
    pub fn wait(&mut self) -> Option<Wrote> {
        let (by, id, writing) = self.writing.take()?;
        let left = writing.join().ok()??;
        Some(Wrote { by, id, left })
    }

    /// Writes how a recording stands, and gives what the file has of it now; none where it couldn't
    /// be written. `wait` goes first.
    pub fn keep(&self, leaving: &Leaving) -> Option<Left> {
        keep(self.file.as_deref()?, leaving).ok()
    }

    /// Writes how a tab's recording stands, on a worker, where it's time to: at most once in `EVERY`,
    /// for a crash to lose little. Called each frame. `leaving` gives the tab's that is next after the
    /// one last written.
    pub fn keep_up(
        &mut self,
        ctx: &Context,
        leaving: impl FnOnce(Option<TabId>) -> Option<(TabId, Leaving)>,
    ) {
        let Some(file) = self.file.clone() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if now < self.due {
            ctx.request_repaint_after_secs((self.due - now) as f32);
            return;
        }
        self.due = now + EVERY;
        if self.writing.is_some() {
            return;
        }
        let Some((by, leaving)) = leaving(self.last).filter(|(_, l)| l.now != l.had) else {
            return;
        };
        self.last = Some(by);
        let id = leaving.id.clone();
        let writing = std::thread::Builder::new()
            .name("tickwave left off".into())
            .spawn(move || keep(&file, &leaving).ok());
        self.writing = writing.ok().map(|writing| (by, id, writing));
    }

    /// What a write under way left in the file, once it has ended.
    pub fn written(&mut self) -> Option<Wrote> {
        let ended = (self.writing.as_ref()).is_some_and(|(.., writing)| writing.is_finished());
        ended.then(|| self.wait()).flatten()
    }

    /// Forgets every recording. What is wrong, where it can't.
    pub fn clear(&self) -> Option<String> {
        let path = self.file.as_deref().filter(|path| path.exists())?;
        let cleared = desktop::change_spare(path, |file: &mut File| {
            let recordings = file.recordings()?;
            let any = !recordings.is_empty();
            recordings.clear();
            Ok(any)
        });
        let why = cleared.err()?;
        Some(tr!(
            "Could not forget where you left off, in {file}: {why}",
            file = path.display(),
            why
        ))
    }
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_format::annotations::Input;

    use super::*;

    fn at(start: i64) -> Left {
        Left {
            view: Some(Changed {
                saved: View::default(),
                mine: View::default().with_start(Some(start)).with_end(Some(900)),
            }),
            ..Left::default()
        }
    }

    /// A persistence view, as JSON.
    const LAID: &str = r#"{"id": "swd-transfer", "around": [-900719925474099, 4],
        "anchor": {"by": "decoded", "analysis": "swd", "kind": "transfer"},
        "span": {"by": "ticks", "start": 1, "end": 9007199254740993},
        "traces": [{"channel": "A/ä \"1\""}, {"channel": "B", "dash": [5.0, 2.0]}]}"#;

    /// Channels in one row, as JSON.
    const SHARED: &str = r#"{"label": "Rails", "scale": "own",
        "traces": [{"channel": "A/ä \"1\""}, {"channel": "B", "dash": [5.0, 2.5]}]}"#;

    /// A decoder reading SWCLK, with a setting.
    fn table(id: &str, share: f64) -> Analysis {
        Analysis {
            id: id.into(),
            decoder: "swd".into(),
            version: 1,
            label: None,
            inputs: [("SWCLK".to_owned(), Input::Channel("SWCLK".into()))].into(),
            settings: serde_json::from_value(serde_json::json!({ "share": share })).unwrap(),
        }
    }

    /// As left with the decoder `id` added, or with none.
    fn with(id: Option<&str>) -> Left {
        Left {
            decoders: id.map(|id| Changed {
                saved: vec![],
                mine: vec![table(id, 0.5)],
            }),
            ..at(1)
        }
    }

    fn leaving(id: &str, now: Left, had: Left) -> Leaving {
        Leaving {
            id: id.into(),
            now,
            had,
        }
    }

    fn ids(path: &Path) -> Vec<String> {
        let mut file: File = desktop::kept(path).unwrap();
        let recordings = file.recordings().unwrap().iter();
        recordings
            .map(|r| r["id"].as_str().unwrap().into())
            .collect()
    }

    /// Whatever a recording was left as reads back as it was, a figure's last digit too, and leaves
    /// the file once nothing differs from how it was saved.
    #[test]
    fn what_was_left_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("made").join("left.json");
        let left = Left {
            view: Some(Changed {
                saved: View::default().with_end(Some(12)),
                mine: (View::default())
                    .with_channels(Some(vec!["B".into(), "A/ä \"1\"".into()]))
                    .with_start(Some(-7))
                    .with_end(Some((1 << 53) + 1)),
            }),
            heights: [("A".to_owned(), 56.7)].into(),
            lengths: [("A".to_owned(), Some(90.5)), ("B".to_owned(), None)].into(),
            scales: [("A".to_owned(), (0.1 + 0.2, 1.0 / 3.0 * 1e-12))].into(),
            fitted: vec!["B".into()],
            kept: vec!["B".into()],
            opened: Some(vec!["swd".into()]),
            cursors: [None, Some(41)],
            decoders: Some(Changed {
                saved: vec![table("swd", 1.0 / 3.0)],
                mine: vec![],
            }),
            laid: Some(Changed {
                saved: vec![],
                mine: vec![serde_json::from_str(LAID).unwrap()],
            }),
            shared: Some(Changed {
                saved: vec![],
                mine: vec![serde_json::from_str(SHARED).unwrap()],
            }),
            lists: Some(Lists::Decoder("swd".into())),
            expected: Some(vec![
                Errors::Words("Parity \"odd\"".into()),
                Errors::Kind {
                    decoder: "bus".into(),
                    kind: "no-answer".into(),
                },
            ]),
        };
        assert_eq!(open(&path, "a"), None);
        let had = keep(&path, &leaving("a", left.clone(), Left::default())).unwrap();
        assert_eq!(had, left);
        assert_eq!(open(&path, "a"), Some(left.clone()));
        assert_eq!(open(&path, "b"), None);
        keep(&path, &leaving("a", Left::default(), left)).unwrap();
        assert_eq!(ids(&path), [""; 0]);
    }

    /// Decoders that another window left stay where this one has none of its own, go in where the file
    /// has lost this one's, and are never written over by this one's: that is refused.
    #[test]
    fn neither_window_loses_the_others_decoders() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("left.json");
        let there = || open(&path, "a").and_then(|l| Some(l.decoders?.mine[0].id.clone()));
        let write = |now: Option<&str>, had: Option<&str>| {
            keep(&path, &leaving("a", with(now), with(had))).is_ok()
        };
        assert!(write(Some("ours"), None));
        assert_eq!(there().as_deref(), Some("ours"));
        let moved = leaving("a", at(2), Left::default());
        keep(&path, &moved).unwrap();
        assert_eq!(there().as_deref(), Some("ours"), "with its own view kept");
        assert!(!write(Some("theirs"), None), "refused");
        assert_eq!(there().as_deref(), Some("ours"));
        assert!(write(Some("changed"), Some("ours")));
        assert_eq!(there().as_deref(), Some("changed"));
        assert!(write(None, Some("changed")), "saved since");
        assert_eq!(there(), None);
        assert!(write(Some("ours"), Some("ours")), "cleared by another");
        assert_eq!(there().as_deref(), Some("ours"));
    }

    /// The hundred opened last: opening one again keeps it from being the next that is dropped, and
    /// writing one doesn't. Two windows keep each other's.
    #[test]
    fn a_hundred_are_kept_the_last_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("left.json");
        for k in 0..MOST {
            keep(&path, &leaving(&k.to_string(), at(1), Left::default())).unwrap();
        }
        assert_eq!(open(&path, "0"), Some(at(1)));
        keep(&path, &leaving("1", at(2), at(1))).unwrap();
        keep(&path, &leaving("new", at(3), Left::default())).unwrap();
        let ids = ids(&path);
        assert_eq!(ids.len(), MOST);
        assert_eq!(ids[..2], ["new", "0"]);
        assert_eq!(
            ids.last().unwrap(),
            "2",
            "1 went, though it was written since"
        );
    }

    /// A recording left by a viewer that knew nothing of them expects no errors, and what another
    /// has beside the two kinds of here costs itself alone.
    #[test]
    fn errors_expected_that_another_viewer_wrote_cost_themselves_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("left.json");
        let old = r#"{"version": 1, "recordings": [
            {"id": "a", "cursors": [3, null]},
            {"id": "b", "cursors": [4, null], "expected":
                [{"words": "Parity wrong"}, {"of": {"any": 1}}, 7]},
            {"id": "c", "cursors": [5, null], "expected": "all"}]}"#;
        std::fs::write(&path, old).unwrap();
        let left = |at, expected| {
            let cursors = [Some(at), None];
            Some(Left {
                cursors,
                expected,
                ..Left::default()
            })
        };
        assert_eq!(open(&path, "a"), left(3, None));
        let words = Errors::Words("Parity wrong".into());
        assert_eq!(open(&path, "b"), left(4, Some(vec![words])));
        assert_eq!(open(&path, "c"), left(5, None));
    }

    /// A recording left by a viewer that had a panel beside it keeps the rest of what it was left as.
    #[test]
    fn an_older_viewers_panel_costs_the_panel_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("left.json");
        let old = r#"{"version": 1, "recordings": [
            {"id": "a", "cursors": [3, null], "tab": "decoders", "channels": true},
            {"id": "b", "cursors": [4, null], "tab": "recording"}]}"#;
        std::fs::write(&path, old).unwrap();
        let left = |at| {
            let cursors = [Some(at), None];
            Some(Left {
                cursors,
                ..Left::default()
            })
        };
        assert_eq!(open(&path, "a"), left(3));
        assert_eq!(open(&path, "b"), left(4));
    }

    /// A file that doesn't read is begun again, one entry that doesn't costs that recording alone,
    /// and a file of a later version stays as it is, cleared or not.
    #[test]
    fn a_file_that_does_not_read_costs_the_memory_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("left.json");
        std::fs::write(&path, "{\"version\": 1, \"recor").unwrap();
        assert_eq!(open(&path, "a"), None);
        keep(&path, &leaving("a", at(1), Left::default())).unwrap();
        assert_eq!(open(&path, "a"), Some(at(1)));

        let odd = r#"{"version": 1, "recordings": [{"id": "odd", "cursors": 4}, {"id": "a"}, 7]}"#;
        std::fs::write(&path, odd).unwrap();
        assert_eq!(open(&path, "odd"), None);
        assert_eq!(open(&path, "a"), Some(Left::default()));

        let memory = Memory::new(Some(path.clone()));
        let later = r#"{"version": 2, "recordings": {"a": "otherwise"}}"#;
        std::fs::write(&path, later).unwrap();
        assert_eq!(open(&path, "a"), None);
        assert_eq!(memory.keep(&leaving("a", at(1), Left::default())), None);
        let said = memory.clear().unwrap();
        assert!(
            said.ends_with("a later version of the viewer wrote it"),
            "{said}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), later);
    }

    /// A write while a recording is open waits ten seconds from the one before, and says when to look
    /// again; nothing is written where nothing changed.
    #[test]
    fn a_recording_open_is_written_every_ten_seconds_at_most() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("left.json");
        let mut memory = Memory::new(Some(path.clone()));
        let ctx = Context::default();
        let mut had = Left::default();
        let mut frame = |time: f64, now: Left| {
            let input = eframe::egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| {
                let leaving = leaving("a", now.clone(), had.clone());
                memory.keep_up(ui.ctx(), |_| Some((TabId::default(), leaving)));
            });
            let root = &out.viewport_output[&eframe::egui::ViewportId::ROOT];
            let again = root.repaint_delay.as_secs_f64();
            out.drop_without_applying_deltas();
            if let Some(wrote) = memory.wait() {
                had = wrote.left;
            }
            (open(&path, "a"), again)
        };
        // egui asks for a frame more after its first ones.
        for _ in 0..3 {
            assert_eq!(frame(1.0, Left::default()).0, None);
        }
        let (kept, again) = frame(4.0, at(1));
        assert_eq!(kept, None, "looked 3 s before");
        assert!((again - 7.0).abs() < 0.1, "{again}");
        assert_eq!(frame(11.0, at(1)).0, Some(at(1)));
        assert_eq!(frame(20.9, at(2)).0, Some(at(1)));
        assert_eq!(frame(21.0, at(2)).0, Some(at(2)));
    }
}
