//! An article as it is shown (`Article::show`), in a page of an app's that scrolls.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, Pos2, Rect, Role, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use escapement_tickwave_format::bundle::bundle;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_view::{Error, notes};

use super::{TABLES, hand, swd};
use crate::decode::Progress;
use crate::graph::Shown;
use crate::tests::decode::uart_lines;
use crate::tests::record::{fixture, open};
use crate::tests::{click, drag, palette, right_click, wheel};
use crate::{Article, Decode, Linked, Window};

/// `super::NOTES`, with a point that says more, on the clock.
const NOTES: &str = r#"
[[annotation]]
id = "clocked"
start = 377094557
end = 377140560
channels = ["SWCLK"]
label = "The read's clock"
text = "It runs only while it is needed."
kind = "clock"
measure = { channel = "SWCLK", what = "rate" }

[[annotation]]
id = "dpidr-read"
ref = "swd/transfer/377095057"
label = "Reading the ID register"
text = "The first thing a probe asks."
"#;
const READ: &str = super::READ;
/// Under the last row.
const UNDER: f32 = 6.0;

/// An app's page: a line with links into its first article and figures of it, a stretch of its own, its
/// articles one under the other, and as much again.
pub(super) struct Page {
    pub articles: Vec<Article>,
    /// The words of each and what it cites, and how far down their line is.
    pub links: (Vec<(&'static str, &'static str)>, f32),
    /// That line is under the articles.
    pub below: bool,
    pub linked: Vec<Linked>,
    /// What each figure is of.
    pub figures: Vec<&'static str>,
    pub figured: Vec<Linked>,
    /// How often one said that the view is away.
    pub away: usize,
    pub above: f32,
    /// It has its articles put away.
    pub hides: bool,
    /// Where each lay in the last frame, and how far the page has scrolled.
    pub at: Vec<Rect>,
    pub scrolled: f32,
}

fn links(ui: &mut egui::Ui, page: &mut Page) {
    let (links, down) = &page.links;
    if links.is_empty() {
        return;
    }
    ui.add_space(*down);
    ui.horizontal_wrapped(|ui| {
        for (words, citation) in links {
            ui.label("See");
            let linked = page.articles[0].link(ui, *words, citation);
            page.away += usize::from(linked.away);
            page.linked.push(linked);
        }
    });
}

pub(super) fn page(
    size: Vec2,
    open: impl Fn(&egui::Context) -> Vec<Article>,
) -> Harness<'static, Page> {
    let mut h = Harness::builder().with_size(size).build_ui_state(
        |ui, page: &mut Page| {
            let all = egui::ScrollArea::vertical().show(ui, |ui| {
                page.linked.clear();
                if !page.below {
                    links(ui, page);
                }
                page.figured.clear();
                for citation in &page.figures {
                    page.figured.push(page.articles[0].figure(ui, citation));
                }
                ui.add_space(page.above);
                page.at.clear();
                let shown = page.articles.iter_mut().filter(|_| !page.hides);
                for article in shown {
                    page.at.push(article.show(ui).rect);
                }
                if page.below {
                    links(ui, page);
                }
                ui.add_space(900.0);
            });
            page.scrolled = all.state.clamped_offset().y;
        },
        Page {
            articles: vec![],
            links: (vec![], 0.0),
            below: false,
            linked: vec![],
            figures: vec![],
            figured: vec![],
            away: 0,
            above: 40.0,
            hides: false,
            at: vec![],
            scrolled: 0.0,
        },
    );
    h.state_mut().articles = open(&h.ctx.clone());
    rests(&mut h);
    h
}

/// The SWD fixture decoded, with `NOTES`.
pub(super) fn read(size: Vec2) -> Harness<'static, Page> {
    page(size, |ctx| {
        let notes = hand(&swd(), &format!("{TABLES}{NOTES}"));
        let article = Article::of_bytes(ctx, "swd.tickwave", swd(), Some(&notes)).unwrap();
        vec![dressed(article)]
    })
}

pub(super) fn dressed(mut article: Article) -> Article {
    article.palette(palette());
    article
}

pub(super) const WIDE: Vec2 = vec2(1000.0, 700.0);

/// Steps until nothing is still read or decoded, and nothing goes on moving. The frames are a display's
/// (`frames`): what an article gives up after a second would be given up here before it is read.
pub(super) fn rests(h: &mut Harness<'_, Page>) {
    let t = Instant::now();
    let mut quiet = 0;
    while quiet < 3 {
        assert!(t.elapsed() < Duration::from_secs(30), "it comes to rest");
        frames(h, 1);
        let waits = |a: &Article| {
            let decodes = (a.decoded.as_ref()).is_some_and(|(d, _)| d.busy() || passing(d));
            a.viewer().busy() || decodes || a.going.is_some() || !a.reads.idle()
        };
        let still = !h.state().articles.iter().any(waits);
        quiet = if still { quiet + 1 } else { 0 };
    }
    h.run_steps(10);
}

/// Whether an analysis of `decode`'s is still on its way through the recording.
fn passing(decode: &Decode) -> bool {
    match decode.progress() {
        Progress::Binding => true,
        Progress::Running(of) => of.iter().any(|r| !r.over()),
        Progress::Refused(_) | Progress::Released => false,
    }
}

/// `n` frames of a display's, where the harness's own take a quarter of a second, with some time for what
/// is read meanwhile.
pub(super) fn frames(h: &mut Harness<'_, Page>, n: usize) {
    for _ in 0..n {
        let now = h.ctx.input(|i| i.time);
        h.input_mut().time = Some(now + 1.0 / 60.0);
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    // Else the time stands still from here on.
    h.input_mut().time = None;
}

pub(super) fn article<'a>(h: &'a Harness<'_, Page>) -> &'a Article {
    &h.state().articles[0]
}

pub(super) fn go_to(h: &mut Harness<'_, Page>, citation: &str) {
    h.state_mut().articles[0].go_to(citation);
    rests(h);
}

/// What the graph of article `n` drew last.
fn shown(h: &Harness<'_, Page>, n: usize) -> Shown {
    let (_, state) = h.state().articles[n].decoded.as_ref().unwrap();
    state.shown.clone().unwrap()
}

/// Whether anything there is called, or says, `words`.
pub(super) fn says(h: &Harness<'_, Page>, words: &str) -> bool {
    let has = |text: Option<String>| text.is_some_and(|text| text.contains(words));
    h.query_all(by())
        .any(|n| has(n.accesskit_node().label()) || has(n.accesskit_node().value()))
}

fn height(h: &Harness<'_, Page>) -> f32 {
    h.state().at[0].height()
}

/// Where tick `t` is on the plot of article `n`, on its first row.
fn on_plot(h: &Harness<'_, Page>, n: usize, t: i64) -> Pos2 {
    let s = shown(h, n);
    let across = (t - s.window.start) as f32 / (s.window.end - s.window.start) as f32;
    let row = s.rows[0].1.at.center();
    pos2(s.plot.start + across * (s.plot.end - s.plot.start), row)
}

/// The first line of notes.
fn noted(h: &Harness<'_, Page>) -> f32 {
    shown(h, 0).ground.top() + 12.0
}

fn middle(h: &Harness<'_, Page>, n: usize) -> Pos2 {
    let window = h.state().articles[n].window();
    on_plot(h, n, window.start + (window.end - window.start) / 2)
}

/// It has its name, what it is of and its rows, and none of what a viewer works with.
#[test]
fn it_has_its_name_its_facts_and_its_rows_and_no_tools() {
    let h = read(WIDE);
    assert!(says(&h, "swd.tickwave"));
    let facts = "524\u{a0}ms; 2 channels: SWCLK, SWDIO; 2 notes";
    assert!(says(&h, facts));
    let rows: Vec<Option<usize>> = shown(&h, 0).rows.iter().map(|r| r.0).collect();
    assert_eq!(rows, [Some(0), Some(1), None], "its wires and its decoder");
    for not in [
        "Close",
        "Measure",
        "Errors",
        "Row",
        "Pin",
        "Every pair",
        "Move",
    ] {
        assert!(!says(&h, not), "{not}");
    }
    // As tall as its rows need, and no more.
    let (at, s) = (h.state().at[0], shown(&h, 0));
    let last = s.rows.last().unwrap().1.at.max;
    assert!((at.bottom() - last - UNDER).abs() < 1.0, "{at:?} {last}");
}

/// The wheel is the page's until the plot has been pressed, and then the plot's; with Ctrl it zooms at
/// once.
#[test]
fn the_wheel_scrolls_the_page_until_the_plot_is_pressed() {
    let mut h = read(WIDE);
    let (whole, on) = (article(&h).window(), middle(&h, 0));
    wheel(&mut h, on, vec2(0.0, -30.0), Modifiers::NONE);
    rests(&mut h);
    assert_eq!(h.state().scrolled, 30.0);
    assert_eq!(article(&h).window(), whole);

    let on = middle(&h, 0);
    wheel(&mut h, on, vec2(0.0, 30.0), Modifiers::COMMAND);
    rests(&mut h);
    let zoomed = article(&h).window();
    assert!(zoomed.end - zoomed.start < whole.end - whole.start);
    assert_eq!(h.state().scrolled, 30.0);

    let on = middle(&h, 0);
    click(&mut h, on);
    wheel(&mut h, on, vec2(0.0, 30.0), Modifiers::NONE);
    rests(&mut h);
    let closer = article(&h).window();
    assert!(closer.end - closer.start < zoomed.end - zoomed.start);
    assert_eq!(h.state().scrolled, 30.0);
}

/// A drag on the plot moves it, and one on the axis sets the cursors, whose cross takes them away.
#[test]
fn a_drag_moves_the_plot_and_one_on_the_axis_sets_the_cursors() {
    let mut h = read(WIDE);
    go_to(&mut h, "clocked");
    let before = article(&h).window();
    let on = middle(&h, 0);
    drag(&mut h, on, vec2(-200.0, 0.0), 8);
    rests(&mut h);
    let after = article(&h).window();
    assert!(after.start > before.start, "{after:?}");
    assert_eq!(after.end - after.start, before.end - before.start);
    assert_eq!(article(&h).cursors(), [None, None]);

    let axis = pos2(on.x, shown(&h, 0).corner.unwrap().lane.center().y);
    drag(&mut h, axis, vec2(100.0, 0.0), 8);
    rests(&mut h);
    let [Some(a), Some(b)] = article(&h).cursors() else {
        panic!("both are placed");
    };
    assert!(a < b && after.contains(&a) && after.contains(&b));
    assert_eq!(article(&h).window(), after);
    h.get_by_label_contains("Take A and B away").click();
    rests(&mut h);
    assert_eq!(article(&h).cursors(), [None, None]);
}

/// A decoded item's citation and the alias of it go to the same item: its surroundings, its card with
/// its fields and the notes on it with their measures, and its row.
#[test]
fn a_citation_goes_to_the_item_with_its_card() {
    for cited in [READ, "dpidr-read"] {
        let mut h = read(WIDE);
        go_to(&mut h, cited);
        let at = super::READ_AT;
        let around = notes::around(
            at.start,
            Some(at.end),
            article(&h).viewer().facts().length,
            1,
        );
        assert_eq!(article(&h).window(), around, "{cited}");
        // A note on it with what that measures after its words, as the page has it.
        let measured = "SWCLK 999.93\u{a0}kHz mean of 45 periods";
        for words in [
            "Read DP 0x00",
            "0x6BA02477",
            "Reading the ID register",
            measured,
        ] {
            assert!(says(&h, words), "{cited}: {words}");
        }
        // Its row stands with its wires, and a line has the rest.
        assert_eq!(shown(&h, 0).rows.len(), 4, "{cited}");
        let stands = shown(&h, 0).rows.last().unwrap().1.at.max + UNDER - h.state().at[0].top();
        assert!(height(&h) > stands + 60.0, "{cited}");
        // The card's cross puts it away, and leaves the window.
        h.get_by_label("Shut what's selected").click();
        rests(&mut h);
        assert!(!says(&h, "0x6BA02477"), "{cited}");
        assert_eq!(height(&h), stands, "{cited}");
        assert_eq!(article(&h).window(), around);
    }
}

/// A note's card has its text and what it measures, and an alias's own words are a press away from the
/// card of its item.
#[test]
fn a_notes_card_has_its_text_and_its_measure() {
    let mut h = read(WIDE);
    go_to(&mut h, "clocked");
    for words in [
        "The read's clock",
        "It runs only while",
        "SWCLK 999.93\u{a0}kHz mean",
    ] {
        assert!(says(&h, words), "{words}");
    }
    go_to(&mut h, "dpidr-read");
    assert!(!says(&h, "It runs only while"));
    let words = "The first thing a probe asks.";
    assert!(!says(&h, words));
    let to = article(&h).window();
    h.state_mut().articles[0].set_window(377_050_000..377_160_000);
    rests(&mut h);
    h.get_by_role_and_label(
        Role::Button,
        "Reading the ID register: Read DP 0x00: OK, 0x6BA02477",
    )
    .click();
    rests(&mut h);
    assert!(says(&h, words));
    assert_eq!(article(&h).window(), to, "it goes there");
}

/// A press on an item selects it where the view stands, and one on a note eases to it and shows it in
/// the item's place.
#[test]
fn a_press_on_the_plot_selects_what_is_there() {
    let mut h = read(WIDE);
    h.state_mut().articles[0].set_window(377_050_000..377_160_000);
    rests(&mut h);
    let window = article(&h).window();
    let row = shown(&h, 0).rows[2].1.at.center();
    let on = pos2(middle(&h, 0).x, row);
    click(&mut h, on);
    rests(&mut h);
    assert!(says(&h, "Read DP 0x00") && !says(&h, "It runs only while"));
    assert_eq!(article(&h).window(), window);

    let on = pos2(on.x, noted(&h));
    click(&mut h, on);
    let on_the_way = shown(&h, 0);
    assert_ne!(on_the_way.window, on_the_way.target);
    rests(&mut h);
    assert!(says(&h, "It runs only while"));
    assert_ne!(article(&h).window(), window);
    let (_, state) = article(&h).decoded.as_ref().unwrap();
    assert!(state.chosen.selected.is_none(), "the note alone");
}

/// A citation that names nothing is said so, and the view stays where it was.
#[test]
fn a_citation_that_names_nothing_is_said() {
    let mut h = read(WIDE);
    let before = article(&h).window();
    for cited in [
        "nowhere",
        "swd/transfer/1",
        "swd/nothing/377095057",
        "",
        "//",
    ] {
        go_to(&mut h, cited);
        assert!(says(&h, "Not here"), "{cited:?}");
        assert_eq!(article(&h).window(), before);
    }
    assert!(says(&h, "no annotation //"));
}

/// While the card of another item is read, the one before keeps its room: what is under it stands still.
#[test]
fn the_card_keeps_its_room_while_another_is_read() {
    let mut h = read(WIDE);
    go_to(&mut h, READ);
    let was = height(&h);
    h.state_mut().articles[0].go_to("swd/transfer/384245612");
    let mut least = was;
    h.step();
    while article(&h).going.is_some() || article(&h).decoded.as_ref().unwrap().0.busy() {
        h.step();
        least = least.min(height(&h));
    }
    rests(&mut h);
    assert!(!says(&h, "0x6BA02477"), "another has its place");
    assert!(least >= was.min(height(&h)) - 1.0, "{was} {least}");
}

/// Back and forward ease through where it was, and stand at none before it has moved.
#[test]
fn back_and_forward_go_through_where_it_was() {
    let mut h = read(WIDE);
    let whole = article(&h).window();
    assert_eq!(article(&h).trail.leads(), [false; 2]);
    go_to(&mut h, "clocked");
    let near = article(&h).window();
    h.get_by_label_contains("Back to what was shown before")
        .click();
    frames(&mut h, 4);
    let on_the_way = shown(&h, 0).window;
    assert!(on_the_way != near && on_the_way != whole, "{on_the_way:?}");
    rests(&mut h);
    assert_eq!(article(&h).window(), whole);
    h.get_by_label_contains("Forward again").click();
    rests(&mut h);
    assert_eq!(article(&h).window(), near);
}

/// The errors are counted beside the buttons where there are any, and a press goes to the first.
#[test]
fn a_press_on_the_errors_goes_to_the_first() {
    const MISREAD: &str = r#"
[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }
settings = { data = 8, parity = "even" }
"#;
    let clean = read(WIDE);
    assert!(!says(&clean, "go to the first"));
    let misread = |expected: &str| {
        let notes = format!("{MISREAD}{expected}");
        page(WIDE, move |ctx| {
            let words = "The quick brown fox jumps over the lazy dog, twice";
            let file = uart_lines(words, 5_000_000);
            let notes = hand(&file, &notes);
            let article = Article::of_bytes(ctx, "uart", file, Some(&notes));
            vec![dressed(article.unwrap())]
        })
    };
    // Those that the stored view expects don't count.
    let expected = misread("[view]\nexpected_kinds = [\"tx/parity\"]\n");
    assert!(says(&expected, "30 errors: go to the first"));
    let mut h = misread("");
    let whole = article(&h).window();
    assert!(says(&h, "33 errors: go to the first"));
    h.get_by_label_contains("go to the first").click();
    rests(&mut h);
    let (_, state) = article(&h).decoded.as_ref().unwrap();
    let kept = state.chosen.shown().expect("its card");
    let first = state.errors.all[0];
    assert!(kept.about.at.start <= first && first <= kept.about.at.end);
    let window = article(&h).window();
    assert!(window != whole && window.contains(&first));
}

/// The row of an item cited stands with the wires it was read from and its bits. The rest are behind a
/// line, which stays under the pointer as they come and go: the page scrolls, or of a height given the
/// rows in it.
#[test]
fn the_rows_beside_a_cited_item_are_a_press_away() {
    for height in [None, Some(300.0)] {
        presses_the_rest(height);
    }
}

fn presses_the_rest(height: Option<f32>) {
    let mut h = page(WIDE, |ctx| {
        let again = TABLES.replace("id = \"swd\"", "id = \"again\"");
        let notes = hand(&swd(), &format!("{TABLES}{again}"));
        let mut article = Article::of_bytes(ctx, "swd.tickwave", swd(), Some(&notes)).unwrap();
        article.height(height);
        vec![dressed(article)]
    });
    let rows = |h: &Harness<'_, Page>| shown(h, 0).rows.len();
    assert_eq!(rows(&h), 4, "two wires and two decoders");
    go_to(&mut h, READ);
    assert_eq!(
        rows(&h),
        5,
        "the wires, the item's row, its bits and the line"
    );
    let on = pos2(middle(&h, 0).x, shown(&h, 0).ground.top() + 10.0);
    if height.is_some() {
        // Down to the line, which is under the rows' foot.
        wheel(&mut h, on, vec2(0.0, -200.0), Modifiers::NONE);
        rests(&mut h);
    }
    let line = |h: &Harness<'_, Page>| h.get_by_label("Every row").rect().center().y;
    let was = line(&h);
    h.get_by_label("Every row").click();
    rests(&mut h);
    assert!(rows(&h) > 5);
    assert_eq!(line(&h), was, "{height:?}");
    h.get_by_label("Every row").click();
    rests(&mut h);
    assert_eq!((rows(&h), line(&h)), (5, was), "{height:?}");
}

/// The notes on the channels shown take as many lines as they need, two at the most, and no room where
/// none is on those.
#[test]
fn the_notes_take_the_lines_they_need() {
    let tall = |notes: &str| {
        let notes = notes.to_owned();
        height(&page(WIDE, move |ctx| {
            let notes = hand(&swd(), &notes);
            let article = Article::of_bytes(ctx, "swd.tickwave", swd(), Some(&notes));
            vec![dressed(article.unwrap())]
        }))
    };
    let note = |n: i64, on: &str| {
        let start = 377_000_000 + n * 100;
        let end = start + 50_000;
        let on = format!("channels = [\"{on}\"]");
        format!(
            "[[annotation]]\nid = \"n{n}\"\nstart = {start}\nend = {end}\n{on}\nlabel = \"{n}\"\n"
        )
    };
    let clock = "[view]\nchannels = [\"SWCLK\"]\n";
    let (one, two) = (note(0, "SWCLK"), note(1, "SWCLK"));
    let none = tall(clock);
    assert_eq!(tall(&format!("{}{clock}", note(0, "SWDIO"))), none);
    let line = tall(&format!("{one}{clock}")) - none;
    assert!(line > 10.0, "{line}");
    let lines = tall(&format!("{one}{two}{clock}")) - none;
    assert!((line * 1.5..line * 2.5).contains(&lines), "{line} {lines}");
    let three = format!("{one}{two}{}{clock}", note(2, "SWCLK"));
    assert_eq!(tall(&three) - none, lines);
}

/// Of a height given it is that tall, whatever stands under its rows, which scroll in what is left.
#[test]
fn a_height_given_is_kept_and_the_rows_scroll_in_it() {
    let mut h = read(WIDE);
    h.state_mut().articles[0].height(Some(240.0));
    // However little of the page is left on the screen under its top.
    for above in [600.0, 40.0] {
        h.state_mut().above = above;
        rests(&mut h);
        assert_eq!(height(&h), 240.0);
    }
    go_to(&mut h, READ);
    assert_eq!(height(&h), 240.0);
    // The page stays, and the rows go under their axis.
    let on = pos2(middle(&h, 0).x, shown(&h, 0).ground.center().y);
    let before = shown(&h, 0).rows[0].1.at.min;
    wheel(&mut h, on, vec2(0.0, -20.0), Modifiers::NONE);
    rests(&mut h);
    assert_eq!(h.state().scrolled, 0.0);
    assert!(shown(&h, 0).rows[0].1.at.min < before);
}

/// A right click on an item or a note offers its words and its citation, to copy.
#[test]
fn a_right_click_copies_a_citation() {
    let mut h = read(WIDE);
    go_to(&mut h, "clocked");
    let row = shown(&h, 0).rows[2].1.at.center();
    let item = pos2(middle(&h, 0).x, row);
    let note = pos2(item.x, noted(&h));
    for (at, entry, copies) in [
        (item, "Copy its citation", READ),
        (item, "Copy", "Read DP 0x00: OK, 0x6BA02477"),
        (note, "Copy its citation", "clocked"),
        (note, "Copy", "The read's clock"),
    ] {
        right_click(&mut h, at);
        h.run_steps(2);
        h.get_by_label(entry).click();
        h.step();
        let commands = &h.output().platform_output.commands;
        let copied = commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(copied, Some(copies), "{entry}");
        rests(&mut h);
    }
}

/// Two of the same recording in a page are each their own.
#[test]
fn two_of_the_same_recording_are_apart() {
    let mut h = page(vec2(1000.0, 900.0), |ctx| {
        let notes = hand(&swd(), &format!("{TABLES}{NOTES}"));
        let open = || Article::of_bytes(ctx, "swd.tickwave", swd(), Some(&notes)).unwrap();
        vec![dressed(open()), dressed(open())]
    });
    let whole = article(&h).window();
    h.state_mut().articles[1].go_to("clocked");
    rests(&mut h);
    assert_eq!(article(&h).window(), whole);
    let row = shown(&h, 1).rows[2].1.at.center();
    let on = pos2(middle(&h, 1).x, row);
    click(&mut h, on);
    rests(&mut h);
    let selected = |n: usize| {
        let (_, state) = h.state().articles[n].decoded.as_ref().unwrap();
        state.chosen.selected.is_some()
    };
    assert_eq!([0, 1].map(selected), [false, true]);
}

/// The rows and the stretch are those that the recording's stored view opens it with.
#[test]
fn it_opens_as_the_recording_stores() {
    let stored = |channels: &str| {
        let view = "start = 377000000\nend = 378000000\nhidden_decoders = [\"swd\"]";
        let notes = format!("{TABLES}[view]\nchannels = {channels}\n{view}\n");
        page(WIDE, move |ctx| {
            let notes = hand(&swd(), &notes);
            vec![Article::of_bytes(ctx, "swd", swd(), Some(&notes)).unwrap()]
        })
    };
    let h = stored(r#"["SWDIO"]"#);
    assert_eq!(article(&h).window(), 377_000_000..378_000_000);
    assert_eq!(article(&h).rows.order, [1]);
    assert!(says(&h, "1 channel: SWDIO"));
    assert!(article(&h).problems().is_empty());
    assert_eq!(shown(&h, 0).rows.len(), 1, "none of the hidden decoder");

    let h = stored(r#"["gone"]"#);
    assert_eq!(article(&h).window(), 0..article(&h).viewer().facts().length);
    let problems = article(&h).problems();
    assert!(problems[0].contains("no channel \"gone\""), "{problems:?}");
}

/// A recording cut off, or one that is no recording, gives an error with words for a reader.
#[test]
fn one_that_was_cut_off_is_an_error_with_words() {
    let ctx = egui::Context::default();
    let whole = swd();
    let open = |bytes: Vec<u8>| Article::of_bytes(&ctx, "cut", bytes, None).err();
    let cut = open(whole[..whole.len() / 2].to_vec()).expect("no footer");
    assert!(matches!(cut, Error::Unfinished), "{cut:?}");
    assert!(!cut.to_string().is_empty());
    assert!(open(b"not a recording".to_vec()).is_some());
    assert!(open(Vec::new()).is_some());
    assert!(matches!(
        Article::open(&ctx, "/nowhere/at/all.tickwave").err(),
        Some(Error::Io(_))
    ));
}

/// `read`'s recording as a file in `dir`, its notes bundled.
pub(super) fn filed(dir: &Path) -> PathBuf {
    let path = dir.join("swd.tickwave");
    let notes = hand(&swd(), &format!("{TABLES}{NOTES}"));
    let footer = Footer::parse_file(&swd()).unwrap();
    let files = [("swd.annotations.toml".to_owned(), notes)].into();
    std::fs::write(&path, bundle(&swd(), &footer, files, 3).unwrap()).unwrap();
    path
}

/// Dropped, it lets go of its file at once, though it is still decoding.
#[cfg(target_os = "linux")]
#[test]
fn dropped_it_lets_go_of_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = filed(dir.path());
    let held = || {
        let open = std::fs::read_dir("/proc/self/fd").unwrap();
        let on = |e: std::io::Result<std::fs::DirEntry>| std::fs::read_link(e.unwrap().path()).ok();
        open.filter_map(on).filter(|to| *to == path).count()
    };
    let mut h = page(WIDE, |ctx| vec![Article::open(ctx, &path).unwrap()]);
    assert_eq!(held(), 2, "the view's and the decode's");
    h.state_mut().articles.clear();
    assert_eq!(held(), 0);
}

/// An analog recording with no decoders has its rows as names and scales, and no lane for notes.
#[test]
fn one_without_decoders_shows_its_traces() {
    let h = page(WIDE, |ctx| {
        vec![Article::of_bytes(ctx, "energy", fixture("energy.tickwave"), None).unwrap()]
    });
    let a = article(&h);
    assert!(a.decoded.is_none() && !a.rows.traces.is_empty());
    let named = |c: &usize| a.viewer().facts().channels[*c].name.clone();
    for name in a.rows.order.iter().map(named) {
        assert!(says(&h, &name), "{name}");
    }
}

/// At rest it asks for no frame, and the keys of tools it doesn't have do nothing.
#[test]
fn it_rests_and_passes_over_keys_it_has_no_tool_for() {
    let mut h = read(WIDE);
    go_to(&mut h, READ);
    let on = middle(&h, 0);
    click(&mut h, on);
    rests(&mut h);
    let (window, tall) = (article(&h).window(), height(&h));
    for key in [Key::M, Key::E, Key::N, Key::F, Key::S, Key::P, Key::Slash] {
        h.key_press(key);
        rests(&mut h);
    }
    h.event(Event::PointerGone);
    h.run_steps(5);
    assert_eq!((article(&h).window(), height(&h)), (window, tall));
    assert!(!h.ctx.has_requested_repaint());
}

/// An app sets the window and the cursors, and reads them back.
#[test]
fn an_app_sets_the_window_and_the_cursors() {
    let mut h = read(WIDE);
    let a = &mut h.state_mut().articles[0];
    a.set_window(1_000..2_000);
    a.set_cursors([Some(1_200), Some(1_700)]);
    rests(&mut h);
    assert_eq!(article(&h).window(), 1_000..2_000);
    assert_eq!(article(&h).cursors(), [Some(1_200), Some(1_700)]);
    h.state_mut().articles[0].state_mut().window = Window::At(5..50);
    h.state_mut().articles[0].set_cursors([None, None]);
    rests(&mut h);
    assert_eq!(article(&h).window(), 5..50);
    assert_eq!(article(&h).cursors(), [None, None]);
    assert_eq!(open(swd()).length(), article(&h).viewer().facts().length);
}
