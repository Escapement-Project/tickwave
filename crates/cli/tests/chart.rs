//! `tickwave chart` on testdata/charts: a recipe over a synthetic clock and two sidecars, the
//! charts it writes, and each of the recipe's rules (CHARTS.md, "Charts from recordings").
//! `TICKWAVE_FIXTURES=write` writes the fixture's recording again.

use std::path::{Path, PathBuf};
use std::process::Command;

use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
use serde_json::{Value, json};

mod common;

use common::tickwave;

/// The clock's sessions: each 100 periods of this many ticks, 2 ms apart.
const PERIODS: [i64; 4] = [100, 50, 40, 20];
const SESSIONS_APART: i64 = 2_000_000;
/// The first session's first rise.
const FIRST: i64 = 1_000;
const CHARTS: [&str; 2] = ["clock-rate.chart.json", "clock-period.chart.json"];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/charts")
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(fixtures().join(name)).unwrap()
}

/// CLK on a 1 GS/s axis: a session at each of `PERIODS`, high for the first half of each period.
fn clock() -> Vec<u8> {
    let mut edges = vec![];
    for (k, period) in PERIODS.into_iter().enumerate() {
        let start = FIRST + k as i64 * SESSIONS_APART;
        for n in 0..100 {
            let rise = start + n * period;
            edges.extend([rise, rise + period / 2]);
        }
    }
    let end = FIRST + PERIODS.len() as i64 * SESSIONS_APART;
    let timebase = Ratio::integer(1_000_000_000).unwrap();
    let clk = DeclaredChannel::new("CLK".into(), DeclaredKind::digital(false))
        .with_source_name("clk".into());
    let d = Declaration::new(
        timebase,
        vec![clk],
        vec![SourceHeader::new(SourceFormat::Other("t".into()), timebase)],
    )
    .with_overview_shift(6);
    let mut w = Writer::new(d, WriteOptions::default().with_block_bytes(256)).unwrap();
    let mut bytes = w.take_output();
    for t in edges {
        w.edge(0, t).unwrap();
    }
    bytes.extend(w.take_output());
    bytes.extend(&w.finish(end, &[end], Finish::default()).unwrap().tail);
    bytes
}

/// Writes testdata/charts/clock.tickwave where `TICKWAVE_FIXTURES=write`.
#[test]
fn the_fixture_recording_is_written_on_request() {
    if std::env::var("TICKWAVE_FIXTURES").as_deref() != Ok("write") {
        return;
    }
    std::fs::create_dir_all(fixtures()).unwrap();
    std::fs::write(fixtures().join("clock.tickwave"), clock()).unwrap();
}

/// `text` with `from` replaced by `to`, where `from` is in it.
fn with(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "{from:?} isn't in the text");
    text.replacen(from, to, 1)
}

/// A copy of the fixture's recording and sidecars in a directory of its own.
struct Case {
    dir: tempfile::TempDir,
}

impl Case {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "clock.tickwave",
            "clock.annotations.toml",
            "clock-b.annotations.toml",
        ] {
            std::fs::copy(fixtures().join(name), dir.path().join(name)).unwrap();
        }
        Case { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path(name), text).unwrap();
    }

    /// `tickwave chart` on `recipe`, written as clock.chart.toml, with `args`: its exit status and
    /// its errors.
    fn chart(&self, recipe: &str, args: &[&str]) -> (i32, String) {
        self.write("clock.chart.toml", recipe);
        let recipe = self.path("clock.chart.toml");
        let out = Command::new(env!("CARGO_BIN_EXE_tickwave"))
            .arg("chart")
            .arg(&recipe)
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.status.code().unwrap(), err)
    }

    /// The problems `tickwave chart` reports of `recipe`, each without the recipe's path; it must
    /// fail.
    fn problems(&self, recipe: &str) -> Vec<String> {
        let (status, err) = self.chart(recipe, &[]);
        assert_eq!(status, 1, "{err}");
        let prefix = format!("{}: ", self.path("clock.chart.toml").display());
        let problems: Vec<String> = (err.lines())
            .filter_map(|l| l.strip_prefix(&prefix))
            .map(str::to_owned)
            .collect();
        for chart in CHARTS {
            assert!(!self.path(chart).exists(), "a problem writes nothing");
        }
        problems
    }

    fn json(&self, name: &str) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.path(name)).unwrap()).unwrap()
    }
}

#[test]
fn the_fixtures_recipe_writes_the_expected_charts() {
    let recipe = fixtures().join("clock.chart.toml");
    let (ok, _, err) = tickwave(&["chart", recipe.to_str().unwrap(), "--check"]);
    assert!(ok, "{err}");
}

/// A recording without a current decode record is decoded, with a line saying so for each
/// sidecar, and gives the same charts.
#[test]
fn a_missing_record_is_decoded_and_said() {
    let case = Case::new();
    let recipe = fixture("clock.chart.toml");
    let (status, err) = case.chart(&recipe, &[]);
    assert_eq!(status, 0, "{err}");
    let said: Vec<&str> = (err.lines())
        .filter(|l| l.contains("no decode record"))
        .collect();
    assert_eq!(said.len(), 2, "one line for each sidecar: {err}");
    for chart in CHARTS {
        assert_eq!(
            std::fs::read(case.path(chart)).unwrap(),
            std::fs::read(fixtures().join(chart)).unwrap(),
            "{chart}"
        );
        std::fs::remove_file(case.path(chart)).unwrap();
    }

    let rec = case.path("clock.tickwave");
    let sidecar = case.path("clock.annotations.toml");
    let (ok, _, e) = tickwave(&[
        "decode",
        rec.to_str().unwrap(),
        "--sidecar",
        sidecar.to_str().unwrap(),
        "--record",
    ]);
    assert!(ok, "{e}");
    let (status, err) = case.chart(&recipe, &[]);
    assert_eq!(status, 0, "{err}");
    assert!(!err.contains("decode record"), "{err}");
    for chart in CHARTS {
        assert_eq!(
            std::fs::read(case.path(chart)).unwrap(),
            std::fs::read(fixtures().join(chart)).unwrap(),
            "{chart}, from the record"
        );
    }
}

#[test]
fn check_lists_each_chart_stale_or_missing_and_writes_nothing() {
    let case = Case::new();
    let recipe = fixture("clock.chart.toml");
    // As long as the file it stands for, so only its bytes tell them apart.
    let stale = fixture(CHARTS[0]).replace("10.000", "10.001");
    case.write(CHARTS[0], &stale);
    let (status, err) = case.chart(&recipe, &["--check"]);
    assert_eq!(
        status, 3,
        "as bundle --check and decode --check exit: {err}"
    );
    let listed: Vec<&str> = (err.lines())
        .filter(|l| l.ends_with(": stale") || l.ends_with(": missing"))
        .collect();
    assert_eq!(
        listed,
        [
            format!("{}: stale", case.path(CHARTS[0]).display()),
            format!("{}: missing", case.path(CHARTS[1]).display())
        ]
    );
    assert_eq!(
        std::fs::read_to_string(case.path(CHARTS[0])).unwrap(),
        stale
    );
    assert!(!case.path(CHARTS[1]).exists());

    case.write(CHARTS[0], &fixture(CHARTS[0]));
    case.write(CHARTS[1], &fixture(CHARTS[1]));
    let (status, err) = case.chart(&recipe, &["--check"]);
    assert_eq!(status, 0, "{err}");
}

/// Picked by its ref's analysis and kind, so the alias of a session counts and the sessions no
/// alias names don't.
#[test]
fn only_aliases_of_the_kind_picked_are_points() {
    let case = Case::new();
    let recipe = fixture("clock.chart.toml");
    let recipe = with(&recipe, "kind = \"clock\"", "kind = \"session\"");
    let recipe = recipe
        .split("[[series]]")
        .take(2)
        .collect::<Vec<_>>()
        .join("[[series]]");
    let recipe = with(
        &recipe,
        "points.\"20\" = { note = \"a note from the recipe\" }",
        "",
    );
    let recipe = with(&recipe, "points.\"50.0\" = { ring = true }", "");
    let (status, err) = case.chart(&recipe, &[]);
    assert_eq!(status, 0, "{err}");
    let rate = case.json(CHARTS[0]);
    assert_eq!(rate["x"]["values"], json!(["25"]));
    assert_eq!(
        rate["series"][0]["points"],
        json!([{ "evidence": {
            "recording": "clock.tickwave", "annotations": "clock.annotations.toml",
            "annotation": "session-25"
        } }]),
        "a session has no measure: a point with evidence and no value"
    );
}

/// Without `pick.analysis`, a hand-written annotation of the kind; here its measure is x.
#[test]
fn without_an_analysis_hand_written_annotations_are_picked_by_kind() {
    let case = Case::new();
    let recipe = fixture("clock.chart.toml");
    let recipe = with(&recipe, "analysis = \"clocks\"\n", "");
    let recipe = with(&recipe, "key = \"asked\"", "measure = true");
    let recipe = recipe
        .split("[[series]]")
        .take(2)
        .collect::<Vec<_>>()
        .join("[[series]]");
    let recipe = with(
        &recipe,
        "points.\"20\" = { note = \"a note from the recipe\" }",
        "",
    );
    let recipe = with(&recipe, "points.\"50.0\" = { ring = true }", "");
    let (status, err) = case.chart(&recipe, &[]);
    assert_eq!(status, 0, "{err}");
    let rate = case.json(CHARTS[0]);
    assert_eq!(
        rate["x"]["values"],
        json!(["25.000"]),
        "the inset's 25.000 MHz"
    );
    assert_eq!(rate["series"][0]["points"][0]["value"], "25.000");
    assert_eq!(
        rate["series"][0]["points"][0]["evidence"]["annotation"],
        "by-hand"
    );
}

#[test]
fn a_picked_annotation_without_the_x_figure_is_a_problem() {
    let case = Case::new();
    let b = with(
        &fixture("clock-b.annotations.toml"),
        "ref = \"clocks/clock/4001000\"\nvalues = { asked = \"25 MHz\" }",
        "ref = \"clocks/clock/4001000\"",
    );
    case.write("clock-b.annotations.toml", &b);
    let recipe = with(
        &fixture("clock.chart.toml"),
        "points.\"25\" = { failed = true }",
        "",
    );
    assert_eq!(
        case.problems(&recipe),
        ["series \"second\": clock.tickwave: annotation \"fast\": x: no value asked"]
    );
}

#[test]
fn a_picked_annotation_without_the_y_figure_is_a_point_with_evidence_and_no_value() {
    let case = Case::new();
    let b = with(
        &fixture("clock-b.annotations.toml"),
        "values = { asked = \"10 MHz\" }",
        "values = { asked = \"10 MHz\", extra = \"7 MHz\" }",
    );
    case.write("clock-b.annotations.toml", &b);
    let recipe = with(
        &fixture("clock.chart.toml"),
        "measure = true",
        "key = \"extra\"",
    );
    let (status, err) = case.chart(&recipe, &[]);
    assert_eq!(status, 0, "{err}");
    let rate = case.json(CHARTS[0]);
    assert_eq!(
        rate["series"][0]["points"][0],
        json!({ "evidence": {
            "recording": "clock.tickwave", "annotations": "clock.annotations.toml",
            "annotation": "asked-10"
        } })
    );
    assert_eq!(rate["series"][1]["points"][0]["value"], "7");
}

#[test]
fn one_number_written_two_ways_is_a_problem() {
    let case = Case::new();
    let recipe = fixture("clock.chart.toml");
    let b = fixture("clock-b.annotations.toml");
    case.write(
        "clock-b.annotations.toml",
        &with(&b, "asked = \"10 MHz\"", "asked = \"10.0 MHz\""),
    );
    assert_eq!(
        case.problems(&recipe),
        ["series \"first\" and \"second\" write x 10 and 10.0: one number written two ways"]
    );

    case.write("clock-b.annotations.toml", &b);
    let a = with(
        &fixture("clock.annotations.toml"),
        "asked = \"20 MHz\"",
        "asked = \"10.0 MHz\"",
    );
    case.write("clock.annotations.toml", &a);
    let recipe = with(
        &recipe,
        "points.\"20\" = { note = \"a note from the recipe\" }",
        "",
    );
    let recipe = with(&recipe, "x = \"20\"", "x = \"10\"");
    assert_eq!(
        case.problems(&recipe),
        [
            "series \"first\": clock.tickwave: annotations \"asked-10\" and \"asked-20\" are both \
          at x 10 and 10.0"
        ],
        "within one series, two annotations at one x"
    );

    let a = with(
        &fixture("clock.annotations.toml"),
        "asked = \"20 MHz\"",
        "asked = \"10 MHz\"",
    );
    case.write("clock.annotations.toml", &a);
    assert_eq!(
        case.problems(&recipe),
        [
            "series \"first\": clock.tickwave: annotations \"asked-10\" and \"asked-20\" are both \
          at x 10"
        ],
        "two annotations at one x written alike"
    );
}

/// "5" sorts after "10" as text, and before it as a number.
#[test]
fn the_x_values_ascend_by_number() {
    let case = Case::new();
    let b = with(
        &fixture("clock-b.annotations.toml"),
        "asked = \"10 MHz\"",
        "asked = \"5 MHz\"",
    );
    case.write("clock-b.annotations.toml", &b);
    let (status, err) = case.chart(&fixture("clock.chart.toml"), &[]);
    assert_eq!(status, 0, "{err}");
    let rate = case.json(CHARTS[0]);
    assert_eq!(rate["x"]["values"], json!(["5", "10", "20", "25", "50"]));
    let at = |s: usize| {
        (rate["series"][s]["points"].as_array().unwrap().iter())
            .map(|p| p["evidence"]["annotation"].as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        at(0),
        [
            None,
            Some("asked-10"),
            Some("asked-20"),
            None,
            Some("asked-50")
        ]
    );
    assert_eq!(at(1), [Some("slow"), None, None, Some("fast"), None]);
}

/// A series that picks nothing is a problem listed with the others, not one that ends the run.
#[test]
fn a_series_that_picks_nothing_is_listed_with_the_other_problems() {
    let case = Case::new();
    let b = fixture("clock-b.annotations.toml");
    let b = with(
        &b,
        "ref = \"clocks/clock/1000\"",
        "ref = \"clocks/session/1000\"",
    );
    let b = with(
        &b,
        "ref = \"clocks/clock/4001000\"",
        "ref = \"clocks/session/4001000\"",
    );
    case.write("clock-b.annotations.toml", &b);
    let recipe = with(
        &fixture("clock.chart.toml"),
        "points.\"25\" = { failed = true }",
        "",
    );
    let recipe = with(
        &recipe,
        "points.\"50.0\" = { ring = true }",
        "points.\"50.0\" = { ring = true }\npoints.\"30\" = { note = \"none here\" }",
    );
    assert_eq!(
        case.problems(&recipe),
        [
            "series \"second\": clock-b.annotations.toml has no annotation whose ref names an \
             item clocks/clock",
            "series \"first\": points.\"30\": no annotation it picks of clock.tickwave is at x 30",
        ]
    );
}

#[test]
fn a_points_key_that_matches_no_annotation_is_a_problem() {
    let case = Case::new();
    let recipe = with(
        &fixture("clock.chart.toml"),
        "points.\"50.0\" = { ring = true }",
        "points.\"50.0\" = { ring = true }\npoints.\"25\" = { note = \"none here\" }",
    );
    assert_eq!(
        case.problems(&recipe),
        ["series \"first\": points.\"25\": no annotation it picks of clock.tickwave is at x 25"]
    );
}

#[test]
fn a_limit_matches_an_x_by_number_and_names_a_series() {
    let case = Case::new();
    let recipe = fixture("clock.chart.toml");
    let (status, err) = case.chart(&with(&recipe, "x = \"20\"", "x = \"20.00\""), &[]);
    assert_eq!(status, 0, "{err}");
    assert_eq!(
        case.json(CHARTS[0])["limits"][0]["x"],
        "20",
        "written as x.values writes it"
    );
    for chart in CHARTS {
        std::fs::remove_file(case.path(chart)).unwrap();
    }
    assert_eq!(
        case.problems(&with(&recipe, "x = \"20\"", "x = \"30\"")),
        ["limits[0].x: \"30\" is not one of the x values"]
    );
    assert_eq!(
        case.problems(&with(&recipe, "series = \"first\"", "series = \"third\"")),
        ["limits[0].series: no series \"third\""]
    );
}

/// A page draws nothing of a chart file it finds a problem in, so none is written with one: what's
/// wrong in every chart said once, and what's wrong in one with its place among them.
#[test]
fn a_chart_a_page_would_refuse_is_not_written() {
    let case = Case::new();
    let recipe = fixture("clock.chart.toml");
    let recipe = with(&recipe, "colour = \"verge\"", "colour = \"Verge 2\"");
    let recipe = with(&recipe, "unit = \"µs\"", "unit = \"µs\", step = \"0\"");
    let problems = [
        "series[0].colour: \"Verge 2\" is not a series token name",
        "chart[1]: y.step: not above 0",
    ];
    assert_eq!(case.problems(&recipe), problems);
    let (status, err) = case.chart(&recipe, &["--check"]);
    assert_eq!(status, 1, "{err}");
    let fits = with(&fixture("clock.chart.toml"), "\"verge\"", "\"verge_2-b\"");
    let (status, err) = case.chart(&fits, &[]);
    assert_eq!(status, 0, "{err}");
}

/// The period chart in µs converts the decoder's "100 ns" to "0.100"; in ps it would need digits
/// the figure doesn't have.
#[test]
fn a_prefix_conversion_that_would_add_a_digit_is_a_problem() {
    let case = Case::new();
    let recipe = with(
        &fixture("clock.chart.toml"),
        "unit = \"µs\"",
        "unit = \"ps\"",
    );
    let problems = case.problems(&recipe);
    assert_eq!(problems.len(), 4, "{problems:#?}");
    assert_eq!(
        problems[0],
        "series \"first\": clock.tickwave: annotation \"asked-10\": y of clock-period.chart.json: \
         \"100 ns\" in ps needs digits it doesn't have"
    );
}

#[test]
fn a_figure_in_another_unit_is_a_problem() {
    let case = Case::new();
    let recipe = with(
        &fixture("clock.chart.toml"),
        "unit = \"µs\"",
        "unit = \"Hz\"",
    );
    let problems = case.problems(&recipe);
    assert_eq!(
        problems[0],
        "series \"first\": clock.tickwave: annotation \"asked-10\": y of clock-period.chart.json: \
         \"100 ns\" is not in Hz or another prefix of it"
    );
}

#[test]
fn an_axis_takes_exactly_one_figure() {
    let case = Case::new();
    let recipe = fixture("clock.chart.toml");
    let both = with(
        &recipe,
        "key = \"asked\"",
        "key = \"asked\"\nmeasure = true",
    );
    let neither = with(&recipe, ", measure = true", "");
    assert_eq!(
        case.problems(&both),
        ["x: give key or measure = true, exactly one"]
    );
    assert_eq!(
        case.problems(&neither),
        ["chart[0].y: give key or measure = true, exactly one"]
    );
}

#[test]
fn an_unknown_key_anywhere_is_a_problem() {
    let case = Case::new();
    let recipe = fixture("clock.chart.toml");
    assert_eq!(
        case.problems(&with(
            &recipe,
            "short = \"First\"",
            "short = \"First\"\ndash = \"2 1\""
        )),
        ["series[0]: unknown key \"dash\""]
    );
    let judged = with(&recipe, "{ failed = true }", "{ failled = true }");
    let problems = case.problems(&judged);
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].starts_with("series[1].points.\"25\": unknown field `failled`"),
        "{problems:?}"
    );
    for (before, key) in [
        ("[x]\n", "values = [\"10\"]\n"),
        ("[pick]\n", "id = \"x\"\n"),
        ("[[limits]]\n", "colour = \"verge\"\n"),
        ("", "title = \"t\"\n"),
    ] {
        let recipe = match before {
            "" => format!("{key}{recipe}"),
            _ => with(&recipe, before, &format!("{before}{key}")),
        };
        let (status, err) = case.chart(&recipe, &[]);
        let field = key.split(' ').next().unwrap();
        assert_eq!(status, 1, "{err}");
        assert!(err.contains(&format!("unknown field `{field}`")), "{err}");
    }
}

/// Every judgement passes through, `partial` taking the place of the value; and so do the
/// recipe's `source` and `reference`.
#[test]
fn judgements_reference_and_source_pass_through() {
    let case = Case::new();
    let recipe = with(
        &fixture("clock.chart.toml"),
        "[x]",
        "reference = \"y=x\"\n\n[x]",
    );
    let recipe = with(
        &recipe,
        "points.\"20\" = { note = \"a note from the recipe\" }",
        "points.\"10\" = { partial = { failed = 1, of = 2, value = \"9.9\" }, verdict = \"wrong\", \
         range = [\"9.8\", \"10.1\"] }\npoints.\"20\" = { note = \"a note from the recipe\" }",
    );
    let (status, err) = case.chart(&recipe, &[]);
    assert_eq!(status, 0, "{err}");
    let rate = case.json(CHARTS[0]);
    assert_eq!(rate["reference"], "y=x");
    assert!(
        rate["source"]
            .as_str()
            .unwrap()
            .starts_with("a test fixture")
    );
    assert_eq!(
        rate["series"][0]["points"][0],
        json!({
            "verdict": "wrong", "partial": { "failed": 1, "of": 2, "value": "9.9" },
            "range": ["9.8", "10.1"],
            "evidence": {
                "recording": "clock.tickwave", "annotations": "clock.annotations.toml",
                "annotation": "asked-10"
            }
        })
    );
}
