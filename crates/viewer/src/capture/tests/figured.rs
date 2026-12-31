//! The figure beside the small trace of each row, on the recording the page's tests make
//! (web/e2e/figure.spec.ts): eight wakes of a device, each of a current of its own and a sample of
//! 1 mA more, so that each figure is worked out from the table below, 12 ms at 10 mA and 0.1 ms at 1
//! being 120.1 µC.

use egui::Key;
use egui::accesskit::Role;
use escapement_tickwave_egui::view::format::encode::{Options, encode};
use escapement_tickwave_egui::view::format::header::{Exact, IntCoding};
use escapement_tickwave_egui::view::format::model::{
    self, Analog, Channel, ChannelData, Digital, Ratio, Samples, Shaping, Source, SourceFormat,
};

use super::pairs::{FOOT_ENTRY, limits, opened, still_written, takes, until, waits};
use super::*;

/// How long each wake is in ms, its current in mA, and its charge in µC.
const WAKES: [(i64, i64, &str); 8] = [
    (12, 10, "120.1"),
    (20, 2, "40.10"),
    (12, 4, "48.10"),
    (30, 1, "30.10"),
    (16, 20, "320.1"),
    (12, 1, "12.10"),
    (50, 3, "150.1"),
    (12, 8, "96.10"),
];
/// What it says as it wakes, 11 ms a byte, two of them of a parity that is wrong.
const SAID: &[u8; 8] = b"Wake Wax";
const WRONG: [usize; 2] = [2, 5];
const PER_MS: i64 = 10;
const NOTES: &str = r#"
[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { baud = 1000, parity = "even" }

[[annotation]]
id = "first"
start = "100 ms"
end = "112 ms"
channels = ["I"]
label = "The first wake"

[[annotation]]
id = "asleep"
start = "250 ms"
channels = ["WAKE"]
label = "Asleep"

[[annotation]]
id = "long"
start = "700 ms"
end = "750 ms"
channels = ["I"]
label = "The long one"
"#;

fn starts(wake: usize) -> i64 {
    1000 * (wake as i64 + 1)
}

fn charges(wakes: impl IntoIterator<Item = usize>) -> Vec<String> {
    (wakes.into_iter().map(|k| format!("{} µC", WAKES[k].2))).collect()
}

fn channel(name: &str, data: ChannelData) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data,
        shaping: Shaping::default(),
    }
}

fn wire(name: &str, levels: &[bool]) -> Channel {
    let edges: Vec<i64> = (levels.windows(2).zip(1..))
        .filter(|(pair, _)| pair[0] != pair[1])
        .map(|(_, at)| at)
        .collect();
    let data = Digital {
        initial: levels[0],
        end: levels.len() as i64,
        count: edges.len() as u64,
        edges: Box::new(edges.into_iter()),
        gaps: vec![],
    };
    channel(name, ChannelData::Digital(data))
}

/// `n` samples of a current, a tick apart.
fn current(n: u64, samples: Samples) -> Channel {
    let data = Analog {
        unit: "A".into(),
        first: 0,
        phase: None,
        period: Ratio::integer(1).unwrap(),
        count: n,
        breaks: vec![],
        lost_before: 0,
        lost_after: 0,
        significant: None,
        samples,
    };
    channel("I", ChannelData::Analog(data))
}

fn written(dir: &tempfile::TempDir, length: i64, channels: Vec<Channel>) -> PathBuf {
    let rate = Ratio::integer(10_000).unwrap();
    let recording = model::Recording {
        timebase: rate,
        length,
        channels,
        derived: vec![],
        sources: vec![Source::new(SourceFormat::Other("figure-test".into()), rate)],
    };
    let path = dir.path().join("wakes.tickwave");
    fs::write(&path, encode(recording, &Options::default()).unwrap()).unwrap();
    path
}

fn wakes(dir: &tempfile::TempDir) -> PathBuf {
    let (mut wake, mut tx) = (vec![false; 10_000], vec![true; 10_000]);
    let mut tenths = vec![5; 10_000];
    for (k, (ms, current, _)) in WAKES.into_iter().enumerate() {
        let from = starts(k) as usize;
        let long = (ms * PER_MS) as usize;
        wake[from..from + long].fill(true);
        tenths[from..from + long].fill(current * 10);
        tenths[from + 5] += 10;
        let data = (0..8).map(|b| SAID[k] >> b & 1 == 1);
        let parity = (SAID[k].count_ones() % 2 == 1) != WRONG.contains(&k);
        let bits = [false].into_iter().chain(data).chain([parity]);
        for (at, bit) in (from..).step_by(PER_MS as usize).zip(bits) {
            tx[at..at + PER_MS as usize].fill(bit);
        }
    }
    let coding = IntCoding::new(16, true).with_scale(Exact::new(1, 10_000));
    let current = current(10_000, Samples::I64(coding, Box::new(tenths.into_iter())));
    let channels = vec![wire("WAKE", &wake), wire("TX", &tx), current];
    written(dir, 10_000, channels)
}

/// The list open on WAKE's rises to its falls, I beside them.
fn listed(path: PathBuf) -> Scene {
    beside_i(opened(path))
}

fn beside_i(mut scene: Scene) -> Scene {
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 7");
    takes(&mut scene, "To which of its edges: rises", "falls");
    until(&mut scene, "all 8");
    takes(&mut scene, "Channel: WAKE", "I");
    reads(&mut scene, &["10.0 mA", "2.0 mA", "4.0 mA"]);
    scene
}

/// The same with `NOTES` beside the recording.
fn noted(dir: &tempfile::TempDir) -> Scene {
    let path = wakes(dir);
    let bare = Capture::open(&context(), path.clone(), None).unwrap();
    let id = bare.viewer.recording(|r| r.content_id()).unwrap();
    let head = format!("format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n");
    fs::write(sidecar::beside(&path), head + NOTES).unwrap();
    listed(path)
}

/// Has the figure be `then`, which was `now`.
fn figure(scene: &mut Scene, now: &str, then: &str) {
    takes(scene, &format!("Figure: {now}"), then);
}

/// What stands over the figures beside the rows, and whether that is a choice; none till the list is
/// there.
fn over(scene: &mut Scene) -> Option<(String, bool, egui::Rect)> {
    let (nodes, texts) = scene.seen();
    let choice = nodes.iter().find_map(|n| {
        let now = n.label.strip_prefix("Figure: ")?;
        Some((now.to_owned(), true, n.rect))
    });
    choice.or_else(|| {
        let (says, at) = texts.iter().find(|(says, _)| says == "as it starts")?;
        Some((says.clone(), false, *at))
    })
}

/// The figure of each row in sight: what ends where the words over them do.
fn values(scene: &mut Scene) -> Vec<String> {
    let Some((.., words)) = over(scene) else {
        return vec![];
    };
    let ends = words.right();
    let rows = scene.rows_in_sight();
    let texts = scene.seen().1;
    let within = |row: &Node| {
        let is = |(_, at): &&(String, egui::Rect)| {
            row.rect.contains(at.center()) && (at.right() - ends).abs() < 1.5
        };
        let says = texts.iter().find(is).map(|(says, _)| says.clone());
        says.unwrap_or_default().replace('\u{a0}', " ")
    };
    rows.iter().map(within).collect()
}

/// Frames until the first rows' figures are `first`; those of all in sight.
#[track_caller]
fn reads<S: AsRef<str>>(scene: &mut Scene, first: &[S]) -> Vec<String> {
    let t = Instant::now();
    loop {
        let now = values(scene);
        let is = (now.iter().zip(first)).all(|(now, first)| now == first.as_ref());
        if now.len() >= first.len() && is && now.iter().all(|v| !v.is_empty()) {
            return now;
        }
        let first: Vec<_> = first.iter().map(AsRef::as_ref).collect();
        assert!(t.elapsed() < HANGS, "{now:?} for {first:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What the rows come to together, as it stands over them; none where nothing does.
fn sum(scene: &mut Scene) -> Option<String> {
    sum_in(&scene.seen().0)
}

fn sum_in(nodes: &[Node]) -> Option<String> {
    let rows = nodes.iter().find(|n| n.role == Role::ListBox)?.rect;
    let over = |n: &&Node| {
        let within = rows.x_range().contains(n.rect.center().x);
        n.role == Role::Label && within && (0.0..120.0).contains(&(rows.top() - n.rect.center().y))
    };
    let is = |says: &str| {
        ["µC", "mC", "V·s", "in all"]
            .iter()
            .any(|end| says.ends_with(end))
    };
    let mut says = nodes.iter().filter(over).map(|n| n.value.clone());
    says.find(|says| is(says) || says == "…" || says == "–")
}

/// Frames until they come to `to`.
#[track_caller]
fn comes_to(scene: &mut Scene, to: Option<&str>) {
    let t = Instant::now();
    loop {
        let now = sum(scene);
        if now.as_deref() == to {
            return;
        }
        assert!(t.elapsed() < HANGS, "{now:?} for {to:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What Copy gives, once that is read.
fn copied(scene: &mut Scene) -> String {
    let mut texts = scene.copies("Copy what it shows");
    let t = Instant::now();
    while texts.is_empty() {
        assert!(t.elapsed() < HANGS, "a copy");
        let output = scene.whole_output(vec![]);
        texts = copy_texts(&output);
        output.drop_without_applying_deltas();
    }
    texts.remove(0)
}

/// Over an analog channel's figures the words are a choice of five, each what the list A to B says of the
/// same stretch.
#[test]
fn the_figure_beside_an_analog_channel_is_a_choice_of_five() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(wakes(&dir));
    scene.press("Figure: as it starts");
    let nodes = scene.seen().0;
    let words = ["as it starts", "least", "most", "mean", "charge"];
    let mut offered: Vec<&Node> = (nodes.iter())
        .filter(|n| n.role == Role::Button && words.contains(&n.label.as_str()))
        .collect();
    offered.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
    let offered: Vec<_> = offered.iter().map(|n| n.label.as_str()).collect();
    assert_eq!(offered, words);
    scene.whole(vec![pressed(Key::Escape)]);

    // Each starts with another figure than the one before it, which stands until its own is read.
    let mut now = "as it starts";
    let read = [
        ("most", "11.0 mA"),
        ("least", "10.0 mA"),
        ("charge", "120.1 µC"),
        ("mean", "10.0 mA"),
    ]
    .map(|(word, first)| {
        figure(&mut scene, now, word);
        now = word;
        (word, reads(&mut scene, &[first]))
    });
    assert_eq!(read[2].1, charges(0..8)[..read[2].1.len()]);
    assert!(read[2].1.len() > 4, "{read:?}");
    for k in [0, 1, 4] {
        scene.place_cursors([starts(k), starts(k) + WAKES[k].0 * PER_MS]);
        scene.shelf.open(Some(List::Cursors));
        let of = |word: &str| &read.iter().find(|(w, _)| *w == word).unwrap().1[k];
        let says = format!(
            "least {}, greatest {}, mean {}, of {} samples, charge {}",
            of("least"),
            of("most"),
            of("mean"),
            WAKES[k].0 * PER_MS,
            of("charge")
        );
        let t = Instant::now();
        loop {
            let rows = scene.measures();
            if rows
                .iter()
                .any(|r| r.starts_with("I, ") && r.ends_with(&says))
            {
                break;
            }
            assert!(t.elapsed() < HANGS, "{rows:#?} for {says}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// Beside a wire they stand as they were, and the figure chosen is there again beside the channel.
#[test]
fn beside_a_wire_there_is_no_choice_and_the_one_made_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(wakes(&dir));
    figure(&mut scene, "as it starts", "charge");
    reads(&mut scene, &charges(0..3));
    comes_to(&mut scene, Some("816.8 µC"));
    takes(&mut scene, "Channel: I", "TX");
    assert_eq!(reads(&mut scene, &["low"])[1], "low");
    let (words, choice, _) = over(&mut scene).unwrap();
    assert_eq!((words.as_str(), choice), ("as it starts", false));
    assert_eq!(sum(&mut scene), None);
    takes(&mut scene, "Channel: TX", "I");
    reads(&mut scene, &charges(0..3));
    comes_to(&mut scene, Some("816.8 µC"));
    assert_eq!(over(&mut scene).unwrap().0, "charge");
}

/// Neither the choice nor what is chosen moves a row, a figure's edge or a button.
#[test]
fn nothing_moves_as_another_figure_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let path = wakes(&dir);
    for wide in [1440.0, 1200.0, 640.0] {
        let mut scene = Scene::open(path.clone(), None, egui::vec2(wide, 1000.0));
        scene.tall = Some(420.0);
        scene.until("the view", |s| s.viewer_answered() && !s.viewer_busy());
        let mut scene = beside_i(scene);
        let at = |scene: &mut Scene| {
            let nodes = scene.seen().0;
            let of = |name: &str| nodes.iter().find(|n| n.label.starts_with(name)).unwrap();
            let rows = nodes.iter().find(|n| n.role == Role::ListBox).unwrap();
            let figure = over(scene).unwrap().2;
            (rows.rect, figure, of("Copy what").rect, of("Order: ").rect)
        };
        let was = at(&mut scene);
        let mut now = "as it starts";
        for (word, first) in [
            ("least", "10.0 mA"),
            ("charge", "120.1 µC"),
            ("most", "11.0 mA"),
        ] {
            figure(&mut scene, now, word);
            reads(&mut scene, &[first]);
            comes_to(&mut scene, (word == "charge").then_some("816.8 µC"));
            assert_eq!(at(&mut scene), was, "{wide}: {word}");
            now = word;
        }
        takes(&mut scene, "Channel: I", "TX");
        reads(&mut scene, &["low"]);
        let rows = scene.seen().0;
        let rows = rows.iter().find(|n| n.role == Role::ListBox).unwrap();
        assert_eq!(rows.rect, was.0, "{wide}: a wire");
    }
}

/// A charge has all of them together, of those that the limit leaves. No other figure has.
#[test]
fn a_charge_comes_with_what_all_of_them_come_to() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(wakes(&dir));
    assert_eq!(sum(&mut scene), None);
    figure(&mut scene, "as it starts", "charge");
    comes_to(&mut scene, Some("816.8 µC"));
    limits(&mut scene, "25 ms");
    scene.press("2 over 25 ms");
    comes_to(&mut scene, Some("180.2 µC"));
    until(&mut scene, "2 of 8, ");
    reads(&mut scene, &charges([3, 6]));
    let mut now = "charge";
    for word in ["least", "most", "mean", "as it starts"] {
        figure(&mut scene, now, word);
        assert_eq!(sum(&mut scene), None, "{word}");
        now = word;
    }
}

/// It stands beside how many they are, as one reads, where the line has room for the widest there is; else
/// by the word that says what the figures are.
#[test]
fn what_they_come_to_stands_by_their_count_where_there_is_room() {
    let dir = tempfile::tempdir().unwrap();
    let path = wakes(&dir);
    for (wide, beside) in [(1440.0, true), (1200.0, false)] {
        let mut scene = Scene::open(path.clone(), None, egui::vec2(wide, 1000.0));
        scene.tall = Some(420.0);
        scene.until("the view", |s| s.viewer_answered() && !s.viewer_busy());
        let mut scene = beside_i(scene);
        figure(&mut scene, "as it starts", "charge");
        comes_to(&mut scene, Some("816.8 µC"));
        let texts = scene.seen().1;
        let at = |says: &str| {
            let is = |(text, _): &&(String, egui::Rect)| text.replace('\u{a0}', " ") == says;
            texts.iter().find(is).map(|(_, at)| *at)
        };
        let sum = at("816.8 µC").expect("what they come to");
        let words = over(&mut scene).unwrap().2;
        if beside {
            let count = at("all 8, ").expect("how many, and a comma");
            assert!((count.center().y - sum.center().y).abs() < 2.0);
            assert!(
                (0.0..sum.height()).contains(&(sum.left() - count.right())),
                "{count}, {sum}"
            );
        } else {
            assert!(at("all 8").is_some(), "{texts:#?}");
            assert!((words.center().y - sum.center().y).abs() < 2.0);
            assert!(
                (0.0..sum.height()).contains(&(words.left() - sum.right())),
                "{sum}, {words}"
            );
        }
    }
}

/// The pairs go by the most charge or the least, until another figure or channel stands beside them.
#[test]
fn the_pairs_go_by_charge_while_that_is_the_figure() {
    const OWN: &str = "Order: In order of time";
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(wakes(&dir));
    let offered = |scene: &mut Scene, now: &str| {
        scene.press(now);
        let nodes = scene.seen().0;
        scene.whole(vec![pressed(Key::Escape)]);
        scene.whole(vec![]);
        nodes
            .iter()
            .filter(|n| n.label.ends_with("charge first"))
            .count()
    };
    figure(&mut scene, "as it starts", "mean");
    assert_eq!(offered(&mut scene, OWN), 0);
    let most = [4, 6, 0, 7, 2, 1, 3, 5];
    type Other = (&'static str, fn(&mut Scene));
    let others: [Other; 2] = [
        ("mean", |scene| figure(scene, "charge", "mean")),
        ("WAKE", |scene| takes(scene, "Channel: I", "WAKE")),
    ];
    for (other, stands) in others {
        figure(&mut scene, "mean", "charge");
        reads(&mut scene, &charges(0..3));
        assert_eq!(offered(&mut scene, OWN), 2);
        scene.choose(OWN, "Most charge first");
        reads(&mut scene, &charges(most[..5].iter().copied()));
        scene.choose("Order: Most charge first", "Least charge first");
        reads(&mut scene, &charges(most.iter().rev().take(5).copied()));
        stands(&mut scene);
        waits(&mut scene, other, |says| {
            says.rows[0].starts_with("100.0 ms")
        });
        assert_eq!(offered(&mut scene, OWN), 0, "{other}");
    }
}

/// What is copied and saved has the figure as its last column, the unit in its heading.
#[test]
fn copy_and_save_have_the_figure_as_the_last_column() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = listed(wakes(&dir));
    let head = "WAKE rise (ms)\tWAKE fall (ms)\tlength (ms)";
    let table = |heads: &str, last: &dyn Fn(usize) -> String| {
        let rows = (WAKES.iter().enumerate()).map(|(k, (ms, ..))| {
            let from = 100 * (k as i64 + 1);
            format!("{from}.0\t{}.0\t{ms}.0{}\n", from + ms, last(k))
        });
        format!("{head}{heads}\n{}", rows.collect::<String>())
    };
    // As it starts is what the list says beside its rows, and no figure of them.
    assert_eq!(copied(&mut scene), table("", &|_| String::new()));
    figure(&mut scene, "as it starts", "charge");
    let charged = table("\tI charge (µC)", &|k| format!("\t{}", WAKES[k].2));
    assert_eq!(copied(&mut scene), charged);
    scene.enable_export(true);
    scene.press("Save what it shows…");
    let t = Instant::now();
    let saved = loop {
        if let Some(export) = scene.take_export() {
            break export;
        }
        assert!(t.elapsed() < HANGS, "a file");
        scene.whole(vec![]);
    };
    assert_eq!(
        (saved.filename.as_str(), &saved.text),
        ("pairs.tsv", &charged)
    );
    figure(&mut scene, "charge", "most");
    let most = table("\tI most (mA)", &|k| format!("\t{}.0", WAKES[k].1 + 1));
    assert_eq!(copied(&mut scene), most);
}

/// Every list has the choice, which stays from one to the next, and what its own rows come to.
#[test]
fn every_list_has_the_figure_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let mut scene = noted(&dir);
    figure(&mut scene, "as it starts", "charge");
    reads(&mut scene, &charges(0..3));
    // One of no length has none, and the sum is of the others.
    scene.shelf.open(Some(List::Notes));
    assert_eq!(reads(&mut scene, &["120.1 µC", "–", "150.1 µC"]).len(), 3);
    comes_to(&mut scene, Some("270.2 µC"));
    assert_eq!(over(&mut scene).unwrap().0, "charge");
    // A byte is 11 of its wake's 12 ms.
    scene.shelf.open(Some(List::Errors));
    assert_eq!(reads(&mut scene, &["44.10 µC", "11.10 µC"]).len(), 2);
    comes_to(&mut scene, Some("55.20 µC"));
    let copy = copied(&mut scene);
    let last = copy.lines().map(|line| line.rsplit('\t').next().unwrap());
    assert_eq!(
        last.collect::<Vec<_>>(),
        ["I charge (µC)", "44.10", "11.10"]
    );
    // From the first byte's start to the last one's end, asleep in between at 0.5 mA.
    scene.shelf.open(Some(List::Decoder("tx".into())));
    assert_eq!(reads(&mut scene, &["1.083 mC"]).len(), 1);
    scene.shelf.open(Some(List::Find));
    scene.whole(vec![]);
    scene.whole(vec![egui::Event::Text("first wake".into())]);
    assert_eq!(reads(&mut scene, &["120.1 µC"]).len(), 1);
    comes_to(&mut scene, Some("120.1 µC"));
}

/// A row of more samples than are read one by one has a dash, and so has the sum.
#[test]
fn a_row_too_long_to_read_has_a_dash() {
    let dir = tempfile::tempdir().unwrap();
    let most = escapement_tickwave_present::figures::SAMPLES_AT_MOST as i64;
    let length = most + 1_000;
    let edges = [100, 200, 300, 301 + most];
    let data = Digital {
        initial: false,
        end: length,
        count: 4,
        edges: Box::new(edges.into_iter()),
        gaps: vec![],
    };
    let current = std::iter::repeat_n(5e-4, length as usize);
    let current = self::current(length as u64, Samples::F32(Box::new(current)));
    let channels = vec![channel("WAKE", ChannelData::Digital(data)), current];
    let mut scene = opened(written(&dir, length, channels));
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 1");
    takes(&mut scene, "To which of its edges: rises", "falls");
    until(&mut scene, "all 2");
    takes(&mut scene, "Channel: WAKE", "I");
    figure(&mut scene, "as it starts", "charge");
    reads(&mut scene, &["5.000 µC", "–"]);
    comes_to(&mut scene, Some("–"));
}

/// While a recording is written the rows are read again now and then, and the sum with them: it is never
/// that of fewer rows than are said to be there.
#[test]
fn a_recording_still_written_has_its_sum_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let (mut recorder, mut scene) = still_written(&dir, 2000);
    scene.tall = Some(420.0);
    scene.press(FOOT_ENTRY);
    until(&mut scene, "all 999");
    takes(&mut scene, "Channel: CLK", "V");
    figure(&mut scene, "as it starts", "integral");
    // 0 to 99 mV over and over, a sample a µs: all of the first 1,998.
    comes_to(&mut scene, Some("98.80 µV·s"));
    recorder.write(1000);
    let t = Instant::now();
    loop {
        let nodes = scene.seen().0;
        let tally = nodes.iter().find(|n| n.value.starts_with("all "));
        let tally = tally.unwrap().value.trim_end_matches(", ").to_owned();
        let sum = sum_in(&nodes).unwrap();
        assert!(t.elapsed() < HANGS, "{tally}: {sum}");
        match (tally.as_str(), sum.as_str()) {
            ("all 999", "98.80 µV·s") | ("all 1,499", "…") => {}
            ("all 1,499", "148.3 µV·s") => break,
            other => panic!("{other:?}"),
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
