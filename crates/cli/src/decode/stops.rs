//! What the commands say and how they end where a decoder broke a rule, or left an item open.

use super::tests::{Hundreds, entry, opened, ticking};
use super::{Asked, CACHE, decode, run_pass};
use crate::record::{self, DIFFERS_EXIT, Tables};
use crate::{Exit, annotations, check};
use anyhow::Result;
use escapement_tickwave_decode::recipe::{Entry, Recipe, Registry};
use escapement_tickwave_decode::{
    Bound, Cut, Definition, Factory, Got, Id, KindDecl, KindId, Mode, Out, Refusal, Schema,
    StackedDecoder, Tick, UpstreamDecl,
};
use escapement_tickwave_present::pass::{Asking, Pass};
use escapement_tickwave_view::{Cache, Recording};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A beat at each hundredth tick, 40 long, and one long item from 1,000 to 4,000. One that `STOPS`
/// closes the long one at 3,000, before its start.
struct Beats<const STOPS: bool>;

const LONG: Id = Id::new(KindId(1), 1000);
/// Where the frame that gives the beat at 3,000 begins: past the tick the one before it read.
const STOP: Tick = 2901;

impl<const STOPS: bool> Hundreds for Beats<STOPS> {
    type Keeps = ();

    fn definition() -> Definition {
        let schema = Schema::new(vec![KindDecl::new("beat"), KindDecl::new("long")]);
        Definition::new("beats", 1, schema)
            .with_versions(1, 1)
            .with_ports(["line"])
    }

    fn at((): &mut (), t: Tick, out: &mut Out<'_>) {
        match t {
            1000 => drop(out.item(LONG.kind, t)),
            3000 if STOPS => drop(out.again(LONG).close(t - 2001)),
            4000 => drop(out.again(LONG).close(t)),
            _ => {}
        }
        out.item(KindId(0), t).close(t + 40);
    }
}

/// An item at tick 100 and one at 300, neither of which it closes.
struct Forgets;

impl Hundreds for Forgets {
    type Keeps = ();

    fn definition() -> Definition {
        let schema = Schema::new(vec![KindDecl::new("item")]).with_open_at_most(2);
        Definition::new("forgets", 1, schema).with_ports(["line"])
    }

    fn at((): &mut (), t: Tick, out: &mut Out<'_>) {
        if t == 100 || t == 300 {
            out.item(KindId(0), t);
        }
    }
}

/// A note for each beat, or each note, it's given.
struct Notes;

impl StackedDecoder for Notes {
    type State = ();

    fn definition() -> Definition {
        let up = UpstreamDecl::new("in", Mode::Whole).with_kinds(["beat"]);
        Definition::new("notes", 1, Schema::new(vec![KindDecl::new("beat")]))
            .with_versions(1, 1)
            .with_inputs([up])
    }

    fn bind(_: &Bound) -> Result<Self, Refusal> {
        Ok(Self)
    }

    fn start(&self, _: Option<Tick>) {}

    fn take(&self, (): &mut (), beat: &Got<'_>, out: &mut Out<'_>) {
        out.item(KindId(0), beat.start()).close(beat.end().unwrap());
    }

    fn cut(&self, (): &mut (), _: Cut, _: Tick, _: &mut Out<'_>) {}
}

fn registry<const STOPS: bool>() -> Registry {
    Registry {
        decoders: vec![
            entry::<Beats<STOPS>>("Beats"),
            entry::<Forgets>("Forgets"),
            Entry::new("Notes", Factory::items::<Notes>()),
        ],
        presets: vec![],
    }
}

const TABLES: &str = r#"
[[decode]]
id = "w"
decoder = "beats"
version = 1
inputs = { line = "line" }

[[decode]]
id = "notes"
decoder = "notes"
version = 1
inputs = { in = { analysis = "w" } }
"#;

const AGAIN: &str = r#"
[[decode]]
id = "again"
decoder = "notes"
version = 1
inputs = { in = { analysis = "notes" } }
"#;

const OTHER: &str = r#"
[[decode]]
id = "other"
decoder = "forgets"
version = 1
inputs = { line = "other" }
"#;

fn recording(origin: i64) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("line.tickwave");
    ticking(&path, origin);
    (dir, path)
}

/// What `decode` writes of `tables`, line by line, and how it ends.
fn decoded(path: &Path, tables: &str, asked: &Asked) -> (Vec<String>, Result<()>) {
    let mut out = vec![];
    let recipe = Recipe::parse(tables).unwrap();
    let ended = decode(
        &registry::<true>(),
        path,
        opened(path),
        recipe,
        asked,
        &mut out,
    );
    let out = String::from_utf8(out).unwrap();
    (out.lines().map(str::to_owned).collect(), ended)
}

fn failed(ended: Result<()>) -> Option<String> {
    ended.err().map(|e| e.to_string())
}

#[test]
fn a_decode_that_stops_writes_what_there_is_and_fails() {
    for origin in [0, 1000] {
        let (_dir, path) = recording(origin);
        let asked = Asked {
            json: true,
            ..Asked::default()
        };
        let (lines, ended) = decoded(&path, &[TABLES, AGAIN, OTHER].concat(), &asked);
        assert_eq!(failed(ended).as_deref(), Some("1 decoder stopped"));
        let lines: Vec<Value> = (lines.iter())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let of = |analysis: &str| {
            let mine = lines.iter().filter(|l| l["analysis"] == analysis);
            mine.map(|l| l["start"].as_i64().unwrap() - origin)
                .collect::<Vec<_>>()
        };
        // What came before stands, the chain that didn't stop goes on, and the long item never
        // closed.
        let beats: Vec<i64> = (0..3000).step_by(100).collect();
        assert_eq!((of("w"), of("notes")), (beats.clone(), beats.clone()));
        assert_eq!(
            (of("again"), of("other")),
            (beats, vec![100 - origin, 300 - origin])
        );
        // No key of an item's is in the last two, so a program that reads items can't take either
        // for one.
        let end = 5000 + origin;
        assert_eq!(
            lines[lines.len() - 2..],
            [
                json!({"left_open": {
                    "analysis": "other",
                    "count": 2,
                    "items": [
                        {"citation": "other/item/100", "at": end},
                        {"citation": "other/item/300", "at": end},
                    ],
                }}),
                json!({"stopped": {
                    "analysis": "w",
                    "at": STOP + origin,
                    "why": "an end before its start",
                    "item": "w/long/1000",
                    "with": ["notes", "again"],
                }}),
            ]
        );
    }
}

/// Each asks for items that all came before the stop, or for one that didn't.
#[test]
fn a_stop_past_what_was_asked_for_says_nothing() {
    let (_dir, path) = recording(0);
    let of = |tables: &str, kinds: &[&str], from: Option<i64>, to: Option<i64>| {
        let asked = Asked {
            kinds: kinds.iter().map(|&k| k.to_owned()).collect(),
            from: from.map(|t| t.to_string()),
            to: to.map(|t| t.to_string()),
            json: false,
            list: false,
        };
        let (lines, ended) = decoded(&path, tables, &asked);
        (lines, failed(ended).is_some())
    };
    let all = [TABLES, AGAIN, OTHER].concat();
    let ended = |kinds: &[&str], from, to| of(&all, kinds, from, to);
    let count = |s: &str| vec![s.to_owned()];
    assert_eq!(
        ended(&["notes/beat"], None, Some(900)),
        (count("notes/beat: 9"), false)
    );
    assert_eq!(
        ended(&["notes/beat"], None, Some(3500)),
        (count("notes/beat: 30"), true)
    );
    assert_eq!(
        ended(&["notes/beat"], Some(3500), None),
        (count("notes/beat: 0"), true)
    );
    // Open from before `--to`, and still at the stop.
    assert_eq!(
        ended(&["w/long"], None, Some(1500)),
        (count("w/long: 0"), true)
    );
    // The host runs the last chain first, so the stop comes before the other chain has begun. Notes
    // had given every beat before `--to` by then. The long item, which is open, isn't asked for.
    let last = [OTHER, TABLES].concat();
    assert_eq!(
        of(&last, &["notes/beat", "other/item"], None, Some(1500)),
        (
            vec!["other/item: 2".to_owned(), "notes/beat: 15".to_owned()],
            false
        )
    );
    // The one that stops isn't asked for, nor read by one that is.
    assert_eq!(
        ended(&["other/item"], None, None),
        (count("other/item: 2"), false)
    );
}

/// The words on stderr.
#[test]
fn a_stop_and_what_was_left_open_are_each_a_line() {
    let (_dir, path) = recording(1000);
    let file = fs::File::open(&path).unwrap();
    let rec = Arc::new(Recording::open(Arc::new(file), Cache::new(CACHE)).unwrap());
    let every = |ids: &[&str]| -> BTreeMap<String, Vec<String>> {
        ids.iter().map(|&id| (id.to_owned(), vec![])).collect()
    };
    let lines = |tables: &str, ids: &[&str]| {
        let asking = Asking {
            from: None,
            to: None,
            wanted: &every(ids),
        };
        let recipe = Recipe::parse(tables).unwrap();
        let mode = Pass::Write(BTreeMap::new());
        let (registry, each) = (registry::<true>(), &mut |_: &_, _: &_| Ok(()));
        let ended = run_pass("decode", &registry, &rec, &recipe, &asking, mode, each);
        let (_, faults) = ended.unwrap();
        let left = faults.left.iter().map(|l| l.to_string());
        left.chain(faults.stops.iter().map(|s| s.to_string()))
            .collect::<Vec<_>>()
    };
    let stop = "w stopped at tick 3901, 3.901 ms: an end before its start (w/long/1000)";
    let both = [TABLES, AGAIN, OTHER].concat();
    assert_eq!(
        lines(&both, &["w", "notes", "again", "other"]),
        [
            "other left 2 items open where its input ended, so they were closed there: the \
             first is other/item/100, at tick 6000, 6.000 ms",
            &format!("{stop}. notes and again, stacked on it, stopped there too"),
        ]
    );
    assert_eq!(
        lines(TABLES, &["notes"]),
        [format!("{stop}. notes, which reads it, stopped there too")]
    );
}

fn sidecar(path: &Path, body: &str) -> PathBuf {
    crate::record::tests::sidecar(path, &[TABLES, body].concat())
}

/// `annotations check --decode` of `cite` and the sidecar's aliases, through decoders that stop or
/// don't, with `--full` where `full`: each problem, and the exit status.
fn checked(path: &Path, sidecar: &Path, cite: &[&str], full: bool) -> (Vec<String>, u8) {
    let registry = registry::<true>();
    let (_, _, footer) = crate::recording::read_footer(path).unwrap();
    let (checked, files) = crate::sidecar::load_sidecar(&footer.header, path, sidecar).unwrap();
    let cite: Vec<String> = cite.iter().map(|&c| c.to_owned()).collect();
    let how = check::How {
        record: true,
        parts: full,
    };
    let hand = &files[0].1;
    let d = check::decode(&registry, path, &footer, hand, &[], &checked, &cite, how).unwrap();
    let asked = annotations::Asked {
        items: true,
        cite: &cite,
        persistence: &[],
        decoded: &[],
    };
    let ended = annotations::check_decoded(
        &registry,
        path,
        sidecar,
        &footer,
        &files,
        &checked,
        false,
        full,
        &asked,
        &mut vec![],
    );
    let status = ended.map_or_else(
        |e| match e.downcast_ref::<Exit>() {
            Some(e) => e.0,
            None if e.is::<check::OnlyNoRecord>() => check::NO_RECORD_EXIT,
            None => 1,
        },
        |()| 0,
    );
    let stops = d.stops.iter().map(|s| s.to_string());
    (d.problems.into_iter().chain(stops).collect(), status)
}

/// A build that takes a missing record, status 3, doesn't take a stop with it.
#[test]
fn an_annotations_check_fails_on_a_stop_and_says_which_items_it_lost() {
    let (_dir, path) = recording(0);
    let alias = |id: &str, to: &str| format!("[[annotation]]\nid = \"{id}\"\nref = \"{to}\"\n");
    let body = [
        alias("there", "notes/beat/2900"),
        alias("past", "notes/beat/3000"),
        alias("long", "w/long/1000"),
    ]
    .concat();
    let sidecar = sidecar(&path, &body);
    let (problems, status) = checked(&path, &sidecar, &["w/beat/3100", "w/beat/50"], false);
    let at = "at tick 2901, 2.901 ms";
    assert_eq!(
        problems,
        [
            format!("annotation \"past\": ref notes/beat/3000: notes stopped before it, {at}"),
            format!("annotation \"long\": ref w/long/1000: w stopped before it closed, {at}"),
            format!("--cite w/beat/3100: w stopped before it, {at}"),
            "--cite w/beat/50: names no item".to_owned(),
            check::NO_RECORD.to_owned(),
            format!(
                "w stopped {at}: an end before its start (w/long/1000). notes, which reads it, \
                 stopped there too"
            ),
        ]
    );
    assert_eq!(status, 1);
    // With every item asked for there, the stop is still a problem.
    let plain = self::sidecar(&path, "");
    let (problems, status) = checked(&path, &plain, &["w/beat/100"], false);
    assert_eq!((problems.len(), status), (2, 1));
}

/// A record that decoders of these very versions wrote, and that these don't come to.
#[test]
fn a_current_record_and_a_stop_are_tickwaves_fault() {
    let (_dir, path) = recording(0);
    let sidecar = sidecar(&path, "");
    let tables = Tables::Sidecar(&sidecar);
    let options = crate::record::tests::options();
    let e = record::write(&registry::<true>(), &path, None, tables, options).unwrap_err();
    let says = "w stopped at tick 2901, 2.901 ms: an end before its start (w/long/1000). notes, \
                which reads it, stopped there too";
    assert!(format!("{e:#}").ends_with(says), "{e:#}");
    record::write(&registry::<false>(), &path, None, tables, options).unwrap();
    let check = |full| {
        let ended = record::check(&registry::<true>(), &path, tables, full, options);
        ended.err().map(|e| e.downcast_ref::<Exit>().unwrap().0)
    };
    assert_eq!((check(false), check(true)), (None, Some(DIFFERS_EXIT)));
    let status = checked(&path, &sidecar, &["w/beat/100"], true).1;
    assert_eq!(status, check::BROKEN_RECORD_EXIT);
}

/// The picture shades each decoder's row from the stop to the window's edge, and says nothing of a stop the
/// window ends before.
#[test]
fn a_render_shades_what_comes_after_a_stop() {
    use escapement_tickwave_render::{Ask, Decode, render_with};
    let (_dir, path) = recording(0);
    let files = crate::sidecar::read_sidecar(&sidecar(&path, "")).unwrap();
    let rec = annotations::with_files(&path, &files).unwrap();
    let washes = |registry: &Registry, window: std::ops::Range<i64>| {
        let mut d = Decode::bind(&rec, registry, Some(&window), None)
            .unwrap()
            .unwrap();
        let never = std::sync::atomic::AtomicBool::new(false);
        d.run(&never).unwrap();
        let stops: Vec<String> = d.stops(window.end).iter().map(|s| s.to_string()).collect();
        let ask = Ask::new(window, vec![0]).width(1000.0);
        let scene = render_with(&rec, &ask, Some(d), &never, &|_, _, _| {}).unwrap();
        // Each over a row's whole height, from this x at two device pixels to a CSS one.
        let wash = |l: &str| {
            let of_x = l.strip_prefix("<rect x=\"")?.split('"').next()?;
            let washed = l.contains("class=\"f-ink\" fill-opacity=\"0.12\"");
            washed.then(|| of_x.parse::<f64>().unwrap())
        };
        let washes: Vec<f64> = scene.svg().unwrap().lines().filter_map(wash).collect();
        (stops.len(), washes)
    };
    // The plot is 864 px wide, from 126.
    let from = 2.0 * (126.0 + 864.0 * (STOP - 2000) as f64 / 2000.0);
    assert_eq!(washes(&registry::<true>(), 2000..4000), (1, vec![from; 2]));
    assert_eq!(washes(&registry::<true>(), 1000..2000), (0, vec![]));
    assert_eq!(washes(&registry::<false>(), 2000..4000), (0, vec![]));
}
