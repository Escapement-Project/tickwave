//! `merge` against testdata/import/merge.json and merged.json. web/test/merged-source.test.ts holds
//! the page's preview to merge.json, and web/test/convert.test.ts the browser's merge and the CLI
//! to merged.json, which crates/cli/tests/merge.rs holds the CLI to as well.

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use escapement_tickwave_format::decode::{Footer, from_memory};
use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::header::{Derived, Header};
use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Ratio, Recording, Samples, Shaping, Source, SourceFormat,
};
use escapement_tickwave_format::verify::verify;
use escapement_tickwave_import::convert::{Keep, Pass, Progress, Step};
use escapement_tickwave_import::merge::{Input, InputSettings, Settings, expected, merge};
use escapement_tickwave_import::recording::read;
use serde::Deserialize;

struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

fn root(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn cases<T: for<'de> Deserialize<'de>>(file: &str) -> Vec<T> {
    #[derive(Deserialize)]
    struct Table<T> {
        cases: Vec<T>,
    }
    let path = root(&format!("testdata/import/{file}"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let table: Table<T> = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
    table.cases
}

/// A .tickwave's bytes, its stem, and the sidecar given beside it.
type File = (Vec<u8>, String, Option<BTreeMap<String, String>>);

/// Merges `inputs` and checks the merge against them as `tickwave verify` does.
fn merged(inputs: &[File], settings: &Settings) -> Vec<u8> {
    let open = || {
        (inputs.iter())
            .map(|(bytes, stem, sidecar)| {
                let mut input = Input::read(Arc::new(bytes.clone()), stem.clone())?;
                if input.bundled.is_none() {
                    input.bundled = sidecar.clone();
                }
                Ok(input)
            })
            .collect()
    };
    let mut out = Cursor::new(Vec::new());
    let m = merge(&open, settings, &Quiet, &mut out).unwrap_or_else(|e| panic!("{e}"));
    let out = out.into_inner();
    let against = (inputs.iter())
        .map(|(b, ..)| read(Arc::new(b.clone())).unwrap().1)
        .collect();
    let expected = expected(&m.header, against)
        .unwrap_or_else(|e| panic!("the merge's header doesn't fit its inputs: {e}"));
    verify(&out[..], expected)
        .unwrap_or_else(|e| panic!("the merge does not map back to its inputs: {e}"));
    out
}

fn header(file: &[u8]) -> Header {
    Footer::parse_file(file).unwrap().header
}

fn report(wrong: Vec<String>, of: usize) {
    assert!(
        wrong.is_empty(),
        "{} of {of} cases differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// An input as merge.json gives it.
#[derive(Deserialize)]
struct AxisInput {
    stem: String,
    timebase: (u64, u64),
    length: i64,
    channels: Vec<AxisChannel>,
    /// For an input of several sources.
    sources: Option<Vec<AxisSource>>,
    /// How an input of several sources is made.
    parts: Option<Parts>,
}

#[derive(Deserialize)]
struct AxisChannel {
    name: String,
    kind: String,
    #[serde(default)]
    unit: String,
    #[serde(default)]
    operands: Vec<String>,
    #[serde(default)]
    source: u32,
    /// On the input's axis; the length where none is given.
    end: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct AxisSource {
    timebase: (u64, u64),
    origin: i64,
    align: Option<i64>,
}

#[derive(Deserialize)]
struct Parts {
    inputs: Vec<AxisInput>,
    align: Vec<Option<String>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Axis {
    timebase: (u64, u64),
    ratios: Vec<(u64, u64)>,
    length: i64,
    channels: Vec<(String, usize)>,
    sources: Vec<((u64, u64), i64, Option<i64>)>,
    derived: Vec<(String, Vec<String>)>,
}

#[derive(Deserialize)]
struct AxisCase {
    name: String,
    inputs: Vec<AxisInput>,
    expect: Axis,
}

fn ratio((num, den): (u64, u64)) -> Ratio {
    Ratio::new(num, den).unwrap()
}

fn terms(r: Ratio) -> (u64, u64) {
    (r.num(), r.den())
}

/// `a / b`, in lowest terms.
fn over(a: Ratio, b: Ratio) -> (u64, u64) {
    let (mut n, mut d) = (
        u128::from(a.num()) * u128::from(b.den()),
        u128::from(a.den()) * u128::from(b.num()),
    );
    let (mut x, mut y) = (n, d);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    (n, d) = (n / x, d / x);
    (n as u64, d as u64)
}

/// The recording a merge.json input of one source describes, as a file at level 3.
fn axis_file(i: &AxisInput) -> Vec<u8> {
    let timebase = ratio(i.timebase);
    let mut channels = Vec::new();
    let mut derived = Vec::new();
    for c in &i.channels {
        let end = c.end.unwrap_or(i.length);
        let data = match c.kind.as_str() {
            "digital" => ChannelData::Digital(Digital {
                initial: false,
                end,
                count: 1,
                edges: Box::new([1].into_iter()),
                gaps: Vec::new(),
            }),
            "analog" => ChannelData::Analog(Analog {
                unit: c.unit.clone(),
                first: 0,
                period: Ratio::integer(1).unwrap(),
                count: end as u64,
                breaks: Vec::new(),
                significant: None,
                samples: Samples::F32(Box::new((0..end).map(|k| k as f32))),
                lost_before: 0,
                lost_after: 0,
                phase: None,
            }),
            "derived" => {
                let [a, b] = &c.operands[..] else {
                    panic!("{}: a product of two", c.name)
                };
                derived.push(Derived::multiply(&c.name, &c.unit, a, b));
                continue;
            }
            kind => panic!("{}: {kind}", c.name),
        };
        channels.push(Channel {
            name: c.name.clone(),
            source_name: c.name.clone(),
            source: 0,
            data,
            shaping: Shaping::default(),
        });
    }
    let recording = Recording {
        timebase,
        length: i.length,
        channels,
        derived,
        sources: vec![Source::new(SourceFormat::Other("table".into()), timebase)],
    };
    encode(recording, &{
        let mut o = Options::default();
        o.level = 3;
        o
    })
    .unwrap()
}

fn quick(inputs: Vec<InputSettings>) -> Settings {
    Settings {
        inputs,
        level: 3,
        ..Settings::default()
    }
}

/// The file a merge.json input describes: one source's recording, or the merge of its parts, which
/// must be the input the row states, as the page's reader would have it.
fn input_file(i: &AxisInput) -> Result<Vec<u8>, String> {
    let Some(parts) = &i.parts else {
        return Ok(axis_file(i));
    };
    let inputs: Vec<_> = (parts.inputs.iter())
        .map(|p| (axis_file(p), p.stem.clone(), None))
        .collect();
    let aligns = (parts.align.iter())
        .map(|a| InputSettings {
            align: a.clone(),
            ..InputSettings::default()
        })
        .collect();
    let file = merged(&inputs, &quick(aligns));
    let h = header(&file);
    // Each channel's end on the input's axis: its source's origin, then its kept span's end in
    // the source's ticks, each `m` of the input's.
    let end = |c: &escapement_tickwave_format::header::ChannelHeader| {
        let s = c.source as usize;
        let m = h.m(s).unwrap();
        let to = c.shaping.kept.unwrap().to;
        h.sources[s].origin + (i128::from(to) * i128::from(m.num()) / i128::from(m.den())) as i64
    };
    let got = (
        terms(h.timebase),
        h.length,
        (h.channels.iter())
            .map(|c| (c.name.clone(), c.source, end(c)))
            .collect::<Vec<_>>(),
        (h.sources.iter())
            .map(|s| AxisSource {
                timebase: terms(s.timebase),
                origin: s.origin,
                align: s.align,
            })
            .collect::<Vec<_>>(),
    );
    let stated = (
        i.timebase,
        i.length,
        (i.channels.iter())
            .map(|c| (c.name.clone(), c.source, c.end.unwrap_or(i.length)))
            .collect::<Vec<_>>(),
        i.sources.clone().unwrap_or_default(),
    );
    if got != stated {
        return Err(format!("its parts merge to {got:?}, not {stated:?}"));
    }
    Ok(file)
}

impl Axis {
    /// With its channels and derived channels in name order, as the table leaves their order.
    fn sorted(mut self) -> Self {
        self.channels.sort();
        self.derived.sort();
        self
    }
}

#[test]
fn every_merge_json_case_lands_on_the_axis_it_states() {
    let cases: Vec<AxisCase> = cases("merge.json");
    let mut wrong = Vec::new();
    for case in cases.iter() {
        let files = match case
            .inputs
            .iter()
            .map(input_file)
            .collect::<Result<Vec<_>, _>>()
        {
            Ok(files) => files,
            Err(why) => {
                wrong.push(format!("{}: {why}", case.name));
                continue;
            }
        };
        let inputs: Vec<_> = (files.iter().zip(&case.inputs))
            .map(|(f, i)| (f.clone(), i.stem.clone(), None))
            .collect();
        let h = header(&merged(&inputs, &quick(Vec::new())));
        let heads: Vec<Header> = files.iter().map(|f| header(f)).collect();
        // Each input's first source in the merged list: its ticks are the source's, scaled.
        let firsts: Vec<usize> = (heads.iter())
            .scan(0, |at, head| {
                let first = *at;
                *at += head.sources.len();
                Some(first)
            })
            .collect();
        let input_of = |s: u32| firsts.iter().rposition(|&f| f <= s as usize).unwrap();
        let channel_input = |name: &str| {
            let c = h.channels.iter().find(|c| c.name == name).unwrap();
            input_of(c.source)
        };
        let got = Axis {
            timebase: terms(h.timebase),
            ratios: (firsts.iter().zip(&heads))
                .map(|(&f, head)| over(h.m(f).unwrap(), head.m(0).unwrap()))
                .collect(),
            length: h.length,
            channels: (h.channels.iter())
                .map(|c| (c.name.clone(), input_of(c.source)))
                .chain((h.derived.iter()).map(|d| (d.name.clone(), channel_input(&d.operands[0]))))
                .collect(),
            sources: (h.sources.iter())
                .map(|s| (terms(s.timebase), s.origin, s.align))
                .collect(),
            derived: (h.derived.iter())
                .map(|d| (d.name.clone(), d.operands.clone()))
                .collect(),
        }
        .sorted();
        let expect = case.expect.clone().sorted();
        if got != expect {
            wrong.push(format!("{}: {got:?}, expected {expect:?}", case.name));
        }
    }
    report(wrong, cases.len());
}

/// An input as merged.json gives it.
#[derive(Deserialize)]
struct FileInput {
    /// Under the repository's root.
    file: String,
    /// Under web/fixtures.
    sidecar: Vec<String>,
    align: Option<String>,
    channels: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Request {
    offsets: Vec<(String, String)>,
    keeps: Vec<Keep>,
    units: Vec<(String, String)>,
    title: Option<String>,
    meta: Vec<(String, String)>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Facts {
    content_id: String,
    title: Option<String>,
    meta: BTreeMap<String, String>,
    sources: Vec<SourceFacts>,
    bundled: Vec<String>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct SourceFacts {
    files: Vec<String>,
    title: Option<String>,
    converter: Option<String>,
    origin: i64,
    align: Option<i64>,
}

#[derive(Deserialize)]
struct MergedCase {
    name: String,
    inputs: Vec<FileInput>,
    settings: Request,
    stem: String,
    expect: Facts,
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap().to_string_lossy().into_owned()
}

#[test]
fn every_merged_json_case_merges_to_the_facts_it_pins() {
    let cases: Vec<MergedCase> = cases("merged.json");
    let mut wrong = Vec::new();
    let mut skipped = 0;
    'case: for case in &cases {
        let mut inputs = Vec::new();
        for i in &case.inputs {
            let path = root(&i.file);
            let mut sidecar = BTreeMap::new();
            for name in &i.sidecar {
                let at = root("web/fixtures").join(name);
                // A file web/scripts/generate.ts writes rather than commits.
                let Ok(text) = fs::read_to_string(&at) else {
                    eprintln!("{}: skipped, {} is missing", case.name, at.display());
                    skipped += 1;
                    continue 'case;
                };
                sidecar.insert(name.clone(), text);
            }
            let sidecar = (!sidecar.is_empty()).then_some(sidecar);
            inputs.push((fs::read(&path).unwrap(), stem(&path), sidecar));
        }
        let r = &case.settings;
        let settings = Settings {
            inputs: (case.inputs.iter())
                .map(|i| InputSettings {
                    align: i.align.clone(),
                    channels: (i.channels.iter())
                        .map(|(name, new)| (name.clone(), Some(new.clone())))
                        .collect(),
                    ..InputSettings::default()
                })
                .collect(),
            offsets: r.offsets.clone(),
            keeps: r.keeps.clone(),
            units: r.units.clone(),
            title: r.title.clone(),
            meta: r.meta.iter().cloned().collect(),
            stem: case.stem.clone(),
            ..Settings::default()
        };
        let out = merged(&inputs, &settings);
        let h = header(&out);
        let bundled = Footer::parse_file(&out)
            .unwrap()
            .read_sidecar(from_memory(&out))
            .unwrap()
            .map(|s| s.files.into_keys().collect())
            .unwrap_or_default();
        let got = Facts {
            content_id: h.content_id.to_string(),
            title: h.title.clone(),
            meta: h.meta.clone(),
            sources: (h.sources.iter())
                .map(|s| SourceFacts {
                    files: s.files.clone(),
                    title: s.title.clone(),
                    converter: (s.converter.as_deref())
                        .map(|c| c.splitn(3, ' ').nth(2).unwrap_or_default().to_owned()),
                    origin: s.origin,
                    align: s.align,
                })
                .collect(),
            bundled,
        };
        if got != case.expect {
            wrong.push(format!(
                "{}: {got:?}, expected {:?}",
                case.name, case.expect
            ));
        }
    }
    report(wrong, cases.len() - skipped);
}
