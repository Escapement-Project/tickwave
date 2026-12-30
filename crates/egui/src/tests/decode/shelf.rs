//! The foot and the shelf over it: what the foot says, the one list with its keys, its small traces
//! and its copies, and the item beside it.

use super::super::record::swd_blocks;
use super::reads::Noted;
use super::*;
use crate::ViewerOptions;
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, by};
use escapement_tickwave_decode::{Id, Item, citation};
use escapement_tickwave_decoders::{adiv5, swd};
use escapement_tickwave_view::Bytes;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) type H = Harness<'static, Configuring>;

/// SWD and ADIv5 over all of the fixture, `wide`, nothing open.
pub(super) fn whole(wide: f32) -> H {
    let mut h = configuring(SWD, 0..open().length());
    h.set_size(egui::vec2(wide, 1300.0));
    stepped(&mut h, "decoded", finished);
    h.run_steps(2);
    h
}

/// Steps until `done`, for at most 20 s.
pub(super) fn until(h: &mut H, what: &str, done: impl Fn(&H) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(t.elapsed() < Duration::from_secs(20), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The items of decoder `id`, in order.
pub(super) fn items(id: &str) -> Vec<Item> {
    let all = kept();
    let store = all.store(all.index(id).unwrap());
    let mut items: Vec<Item> = store.items().values().cloned().collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

fn cite(id: &str, item: &Id) -> String {
    let all = kept();
    citation(id, &all.definition(all.index(id).unwrap()).schema, item)
}

pub(super) fn selected(h: &H) -> Option<Id> {
    h.state().decoded.chosen.selected.map(|(_, id)| id)
}

/// Item `item` of analysis `k` selected and shown.
pub(super) fn show(h: &mut H, k: usize, item: Id) {
    let window = item.anchor - 200_000..item.anchor + 300_000;
    h.state_mut().state.window = Window::At(window.clone());
    h.state_mut().decoded.chosen.selected = Some((k, item));
    h.state_mut().shelf.show_item();
    until(h, "the item", |h| {
        h.state().decode.selected(&h.state().decoded).is_some()
    });
    until(h, "all there is to say of it", |h| says_all(h, &window));
    h.run_steps(3);
}

/// Whether every decoder has read `window`, and the card what they found: a line that came later
/// would move what a test presses.
fn says_all(h: &H, window: &std::ops::Range<i64>) -> bool {
    let kept = h.state().decoded.chosen.shown();
    let read = kept.is_some_and(|kept| !kept.sel.reading);
    let decode = h.state().decode.lock();
    let Phase::Running(r) = &decode.phase else {
        return false;
    };
    read && (0..r.lanes.len()).all(|k| {
        let src = r.source(k, window);
        let to = r.lanes[k].map.axis_saturating(src.settled);
        !src.provisional && !src.to_counts && to >= window.end.min(r.recording.length())
    })
}

fn copied(h: &H) -> Option<String> {
    (h.output().platform_output.commands.iter()).find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    })
}

/// What the button named `name` copies.
fn copy(h: &mut H, name: &str) -> String {
    let at = h.get_by_label(name).rect().center();
    super::super::click(h, at);
    copied(h).unwrap_or_else(|| panic!("{name} copies"))
}

/// The foot's entries from the left: what each says, whether it is pressed, and its place.
pub(super) fn foot(h: &H) -> Vec<(String, bool, egui::Rect)> {
    let at = h.state().shelf.room(h.ctx.content_rect().shrink(8.0)).foot;
    let mut entries: Vec<_> = h
        .get_all_by_role(Role::Button)
        .filter(|n| at.contains_rect(n.rect()))
        .map(|n| {
            let node = n.accesskit_node();
            let on = node.toggled() == Some(egui::accesskit::Toggled::True);
            (node.label().unwrap(), on, n.rect())
        })
        .collect();
    entries.sort_by(|a, b| a.2.left().total_cmp(&b.2.left()));
    entries
}

/// The words drawn in the foot, and where.
fn foot_words(h: &H) -> Vec<(String, egui::Rect)> {
    let at = h.state().shelf.room(h.ctx.content_rect().shrink(8.0)).foot;
    (super::super::flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((
                t.galley.text().to_owned(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .filter(|(_, r)| at.contains(r.center()))
        .collect()
}

pub(super) fn said(h: &H) -> Vec<String> {
    foot(h).into_iter().map(|(says, ..)| says).collect()
}

pub(super) fn drawn<S>(h: &Harness<'_, S>) -> Vec<String> {
    super::super::texts_of(&h.output().shapes)
}

/// What the foot's last entry is called.
pub(super) const TIMING: &str = "time between two wires";

/// The foot has the find, the errors and each decoder with how many it has of what it lists, in
/// that order, and the time between two wires. Pressed, one opens its list and looks pressed, and
/// pressed again it shuts it: none of them moves, nor does the plot over them.
#[test]
fn the_foot_opens_each_list_and_shuts_it_and_nothing_moves() {
    let mut h = whole(920.0);
    let some = |id: &str| {
        let all = kept();
        let a = all.index(id).unwrap();
        let lead = all.definition(a).schema.lead;
        let schema = &all.definition(a).schema;
        items(id)
            .iter()
            .filter(|i| schema.kind(i.id.kind).unwrap().row == lead)
            .count()
    };
    let says = [
        "find".into(),
        "errors".into(),
        format!("{} SWD", some("swd")),
        format!("{} ADIv5", some("adi")),
        TIMING.into(),
    ];
    until(&mut h, "the counts", |h| said(h) == says);
    let places = |h: &H| -> Vec<egui::Rect> {
        let plot = h.get_by_label_contains("Plot.").rect();
        let names = ["errors", "SWD", "ADIv5"].map(|name| {
            let mut words = foot_words(h).into_iter();
            words.find(|(says, _)| says == name).expect(name).1
        });
        let foot = foot(h).into_iter().map(|(.., at)| at);
        std::iter::once(plot.with_max_y(plot.top()))
            .chain(foot)
            .chain(names)
            .collect()
    };
    let before = places(&h);
    for k in 0..says.len() {
        for on in [true, false] {
            let at = foot(&h)[k].2.center();
            super::super::click(&mut h, at);
            h.run_steps(3);
            assert_eq!(h.state().shelf.shows(), on, "{}", says[k]);
            let pressed: Vec<usize> = (0..says.len()).filter(|&n| foot(&h)[n].1).collect();
            assert_eq!(pressed, if on { vec![k] } else { vec![] });
            assert_eq!(places(&h), before, "{}", says[k]);
        }
    }
}

/// An entry whose list is of lines says no figure, as what is counted is the bytes they are of:
/// not while they are read, nor after, but a 0 where there turn out to be none.
#[test]
fn an_entry_that_reads_text_says_no_figure_but_a_0() {
    let end = 2_000_000_000;
    let long = "a line of text\n".repeat(150);
    let mut growing = 0;
    for (sent, says) in [(&*long, vec!["UART"]), ("", vec!["0", "UART"])] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uart.tickwave");
        std::fs::write(&path, uart_lines(sent, end)).unwrap();
        let options = DecodeOptions::default();
        let mut h = configured_on(path, vec![0, 1], UART_TX, 0..end, options);
        let entry = |h: &H| -> Option<Vec<String>> {
            let of = foot(h).get(2)?.2;
            let words = foot_words(h).into_iter();
            let words = words.filter(|(_, at)| of.contains(at.center()));
            Some(words.map(|(says, _)| says).collect())
        };
        let t = Instant::now();
        loop {
            h.step();
            let drawn = entry(&h);
            if finished(&h.state().decode) {
                break;
            }
            if let Some(drawn) = drawn {
                assert_eq!(drawn, ["UART"], "while it reads");
                growing += 1;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "decoded");
        }
        until(&mut h, "said whole", |h| {
            entry(h).is_some_and(|e| e == says)
        });
        assert_eq!(said(&h)[2], says.join(" "));
    }
    assert!(growing > 0, "drawn while it read");
}

/// Where the foot is too narrow for all of it, its names go and its figures stay.
#[test]
fn the_foots_names_go_before_its_figures() {
    let mut h = whole(920.0);
    until(&mut h, "the counts", |h| {
        said(h).len() == 5 && said(h)[3].starts_with("144")
    });
    let has = |h: &H, words: &str| {
        let at = h.state().shelf.room(h.ctx.content_rect()).foot;
        (super::super::flat(&h.output().shapes).iter()).any(|s| match &s.shape {
            egui::Shape::Text(t) => t.pos.y > at.top() - 8.0 && t.galley.text() == words,
            _ => false,
        })
    };
    assert_eq!([has(&h, "ADIv5"), has(&h, "144")], [true, true]);
    assert!(has(&h, TIMING));
    h.set_size(egui::vec2(430.0, 1300.0));
    h.run_steps(3);
    assert_eq!([has(&h, "ADIv5"), has(&h, "144")], [false, true]);
    assert_eq!(said(&h)[3], "144 ADIv5", "its button is named all the same");
    assert!(has(&h, "timing"));
}

/// SWD under the id `id` over `clk` and `dio`, called `label` where there is one, and ADIv5 over it.
fn chained(id: &str, (clk, dio): (&str, &str), label: &str) -> String {
    let label = match label {
        "" => String::new(),
        label => format!("label = \"{label}\"\n"),
    };
    format!(
        "[[decode]]\nid = \"{id}\"\ndecoder = \"swd\"\nversion = 1\n{label}\
         inputs = {{ SWDIO = \"{dio}\", SWCLK = \"{clk}\" }}\n\
         [[decode]]\nid = \"adi-{id}\"\ndecoder = \"adiv5\"\nversion = 1\n\
         inputs = {{ transfers = {{ analysis = \"{id}\" }} }}\n"
    )
}

/// The foot of a view of `recipe`, the clock called `clock`: what each decoder's entry says but for
/// its count.
fn decoders_said(recipe: &str, clock: &'static str) -> (H, Vec<String>) {
    let mut h = configuring(recipe, 0..open().length());
    h.state_mut().names = vec![(0, clock)];
    h.set_size(egui::vec2(1300.0, 1300.0));
    stepped(&mut h, "decoded", finished);
    h.run_steps(2);
    let said = said(&h).into_iter().skip(2);
    let said = said.map(|s| {
        s.trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ')
            .into()
    });
    let said: Vec<String> = said.filter(|s| s != TIMING).collect();
    (h, said)
}

/// Decoders of one name have their first wire after it, by the name the rows show that under: the
/// first of the decoder's own, whatever the order in the file. One that reads another decoder has
/// that one's. One that is the only one of its name says nothing more.
#[test]
fn decoders_of_one_name_say_their_first_wire() {
    let first = chained("a", ("SWCLK", "SWDIO"), "");
    let (_, alone) = decoders_said(&first, "clock");
    assert_eq!(alone, ["SWD", "ADIv5"]);
    let both = first.clone() + &chained("b", ("SWDIO", "SWCLK"), "");
    let (h, said) = decoders_said(&both, "clock");
    let wires = ["SWD clock", "ADIv5 clock", "SWD SWDIO", "ADIv5 SWDIO"];
    assert_eq!(said, wires);
    // Each beside its name, in its entry.
    let words = foot_words(&h);
    let places = foot(&h);
    for (k, wire) in [(2, "clock"), (4, "SWDIO")] {
        let within = |says: &str| {
            let at = words
                .iter()
                .filter(|(s, at)| s == says && places[k].2.contains_rect(*at));
            at.map(|(_, at)| *at).next().expect(says)
        };
        let (name, wire) = (within("SWD"), within(wire));
        assert!(wire.left() > name.right() && wire.height() < name.height());
    }
    let named = first + &chained("b", ("SWDIO", "SWCLK"), "Sensors");
    let (_, said) = decoders_said(&named, "clock");
    assert_eq!(said, ["SWD", "ADIv5 clock", "Sensors", "ADIv5 SWDIO"]);
}

/// A wire's long name is cut in the foot, and shown whole under the pointer. Where there is no room
/// for the names, the wires go with them.
#[test]
fn a_foots_long_wire_is_cut_and_goes_with_the_names() {
    let both = chained("a", ("SWCLK", "SWDIO"), "") + &chained("b", ("SWDIO", "SWCLK"), "");
    let long = "the clock of the second board's debug port";
    let (mut h, said) = decoders_said(&both, long);
    assert_eq!(said[0], format!("SWD {long}"));
    h.set_size(egui::vec2(1700.0, 1300.0));
    h.run_steps(2);
    let cut = |h: &H| {
        foot_words(h)
            .iter()
            .filter(|(s, _)| s.starts_with("the clock"))
            .count()
    };
    assert_eq!(cut(&h), 2);
    let at = foot(&h)[2].2;
    let words = foot_words(&h);
    let wire = words
        .iter()
        .find(|(s, _)| s.starts_with("the clock"))
        .unwrap();
    assert!(
        wire.1.width() <= 132.0 && at.contains_rect(wire.1),
        "{wire:?} {at:?}"
    );
    h.hover_at(at.center());
    h.run_steps(60);
    let said = format!("SWD {long}");
    assert!(drawn(&h).iter().any(|s| s.ends_with(&said)), "shown whole");
    h.set_size(egui::vec2(430.0, 1300.0));
    h.run_steps(3);
    assert_eq!(cut(&h), 0);
    assert!(
        foot(&h)[2].0.ends_with(long),
        "its button is named all the same"
    );
}

/// The words of the card's heading.
pub(super) fn heading<S>(h: &Harness<'_, S>) -> String {
    let heading = h.get_by_role(Role::Heading);
    heading.accesskit_node().label().unwrap()
}

/// The cells of the item's card, from the left: what each says, its name first, and where it is.
pub(super) fn cells(h: &H) -> Vec<(String, egui::Rect)> {
    let group = h.get_by_label("What it holds");
    let mut cells: Vec<_> = (group.children_recursive())
        .filter(|n| n.accesskit_node().role() == Role::Button)
        .map(|n| (n.accesskit_node().label().unwrap(), n.rect()))
        .collect();
    cells.sort_by(|a, b| {
        (a.1.top(), a.1.left())
            .partial_cmp(&(b.1.top(), b.1.left()))
            .unwrap()
    });
    cells
}

/// An item's card: its fullest words over its cells, one for each stretch of it, in their order
/// and each with its value. The one with the word opens it, a bit at a time, and shuts it again.
/// Its links and what reads it select what they name.
#[test]
fn a_card_says_what_an_item_holds_and_its_links_go_to_what_they_name() {
    let mut h = whole(920.0);
    let accesses = items("adi");
    let reads = |t: &Item| -> Vec<Id> {
        let of = escapement_tickwave_decode::Ref::Upstream(t.id);
        let reads = accesses
            .iter()
            .filter(|i| i.links.iter().any(|(_, r)| *r == of));
        reads.map(|i| i.id).collect()
    };
    let all = items("swd");
    // A transfer that a DP read reads, and nothing else.
    let t = (all.iter())
        .filter(|i| i.id.kind == swd::TRANSFER && i.field(swd::DATA).is_some())
        .find(|t| matches!(reads(t)[..], [id] if id.kind == adiv5::DP_READ))
        .unwrap();
    show(&mut h, 0, t.id);
    let host = kept();
    let schema = &host.definition(host.index("swd").unwrap()).schema;
    let [dir, port, a, ack, data] = [swd::DIR, swd::PORT, swd::A, swd::ACK, swd::DATA]
        .map(|f| schema.value_text(t.id.kind, f, &t.field(f).unwrap().value));
    assert_eq!(heading(&h), format!("{dir} {port} {a}: {ack}, {data}"));
    let said: Vec<String> = cells(&h).into_iter().map(|(says, _)| says).collect();
    let data = format!("data, {data}");
    let want = [
        "request, 0xA5",
        "trn",
        "ack, OK",
        &*data,
        "parity, ok",
        "trn2",
        "idle",
    ];
    assert_eq!(said, want);
    let word = |h: &H| cells(h).into_iter().find(|(s, _)| s.starts_with("data, "));
    let (says, at) = word(&h).unwrap();
    assert_eq!(says, data);
    let opened = |h: &H| h.query_by_label_contains("data, one by one: ").is_some();
    for open in [true, false] {
        assert_eq!(opened(&h), !open);
        super::super::click(&mut h, at.center());
        h.run_steps(3);
        assert_eq!(opened(&h), open);
        assert_eq!(word(&h).unwrap().1, at, "it stays where it was pressed");
    }
    h.get_by_label_contains("read as ").click();
    h.run_steps(3);
    assert_eq!(h.state().decoded.chosen.selected, Some((1, reads(t)[0])));
    h.get_by_label_contains("the SWD transfer Read DP ").click();
    h.run_steps(3);
    assert_eq!(h.state().decoded.chosen.selected, Some((0, t.id)));
}

/// An access's heading says whether it reads or writes.
#[test]
fn an_access_says_whether_it_reads_or_writes() {
    let mut h = whole(920.0);
    for (kind, head) in [
        (adiv5::DP_READ, "DP read "),
        (adiv5::DP_WRITE, "DP write "),
        (adiv5::AP_READ, "AP read "),
        (adiv5::AP_WRITE, "AP write "),
    ] {
        let item = items("adi")
            .into_iter()
            .find(|i| i.id.kind == kind)
            .unwrap();
        show(&mut h, 1, item.id);
        assert!(heading(&h).starts_with(head), "{head}: {}", heading(&h));
    }
}

/// Previous and next go through the items of the one selected's row, whatever their kinds, and stand
/// where they stood however much the next item says.
#[test]
fn previous_and_next_go_through_the_row_and_keep_their_place() {
    let mut h = whole(920.0);
    let accesses: Vec<Id> = items("adi").iter().map(|i| i.id).collect();
    let first = (accesses.windows(3))
        .position(|w| w[0].kind == adiv5::DP_WRITE && w[1].kind != w[0].kind)
        .expect("a write that another kind follows");
    let accesses = &accesses[first..first + 3];
    show(&mut h, 1, accesses[0]);
    let (previous, next) = ("Previous item", "Next item");
    let places = |h: &H| [previous, next].map(|n| h.get_by_label(n).rect());
    let stood = places(&h);
    for (press, want) in [(next, 1), (next, 2), (previous, 1), (previous, 0)] {
        let at = h.get_by_label(press).rect().center();
        super::super::click(&mut h, at);
        until(&mut h, press, |h| selected(h) == Some(accesses[want]));
        h.run_steps(3);
        assert_eq!(places(&h), stood, "after {press}");
    }
}

/// An item as text has what its card shows of it and what it doesn't: its heading, its time, its
/// status, its citation, and its fields and links, each on a line.
#[test]
fn an_item_copies_as_text_with_its_links() {
    let mut h = whole(920.0);
    let access = (items("adi").into_iter())
        .find(|i| i.end.is_some() && !i.links.is_empty())
        .unwrap();
    show(&mut h, 1, access.id);
    let text = h.state().decoded.item_text().unwrap().text;
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[1].contains(" for "), "{text}");
    assert_eq!(
        &lines[2..4],
        ["complete", &*cite("adi", &access.id)],
        "{text}"
    );
    let host = kept();
    let schema = &host.definition(host.index("adi").unwrap()).schema;
    for (l, r) in &access.links {
        let role = &schema.kind(access.id.kind).unwrap().links[usize::from(l.0)].role;
        let escapement_tickwave_decode::Ref::Upstream(id) = r else {
            continue;
        };
        let says = format!("{role}  {}", cite("swd", id));
        assert!(lines.contains(&&*says), "{says} in {text}");
    }
    assert!(lines.iter().any(|l| l.starts_with("reg  ")), "{text}");
}

/// A card too narrow for a link's words ends them in its room, and nothing it says lies over
/// anything else.
#[test]
fn a_narrow_card_keeps_all_it_says_apart() {
    let mut h = whole(230.0);
    let access = (items("adi").into_iter())
        .find(|i| i.id.kind == adiv5::DP_READ && !i.links.is_empty())
        .unwrap();
    show(&mut h, 1, access.id);
    let link = h.get_by_label_contains("the SWD transfer ").rect();
    assert!(
        link.right() <= h.ctx.content_rect().right() - 8.0,
        "{link:?}"
    );
    assert_eq!(cut_or_crowded(&h), [""; 0]);
}

/// What a list shows copies as a line for each row, tab-separated, under a header: the kind only
/// where the rows are of more than one, and the mark's column on every row. Saved, it is named
/// after its decoder.
#[test]
fn a_list_copies_the_rows_it_shows_tab_separated() {
    let mut h = whole(920.0);
    h.state_mut().shelf.enable_export(true);
    list(&mut h, "adi");
    let marked = |i: &Item| crate::track::condition(i);
    let all = items("adi");
    let of = |keeps: &dyn Fn(&Item) -> bool| all.iter().filter(|i| keeps(i)).count();
    kinds(&mut h, "all kinds");
    let text = copy(&mut h, "Copy what it shows");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "time (ms)\tkind\tlabel\tmarked");
    assert_eq!(lines.len() - 1, all.len());
    let host = kept();
    let schema = &host.definition(host.index("adi").unwrap()).schema;
    for (line, item) in lines[1..].iter().zip(&all) {
        let cells: Vec<&str> = line.split('\t').collect();
        // Milliseconds, a plain number, to the nanosecond the recording has.
        let ms = format!("{}.{:06}", item.start / 1_000_000, item.start % 1_000_000);
        let kind = &*schema.kind(item.id.kind).unwrap().name;
        assert_eq!((cells.len(), cells[0], cells[1]), (4, &*ms, kind), "{line}");
        assert_eq!(cells[3] == "!", marked(item), "{line}");
    }
    kinds(&mut h, "marked only");
    let text = copy(&mut h, "Copy what it shows");
    assert_eq!(text.lines().count() - 1, of(&marked), "{text}");
    assert!(
        of(&marked) > 0 && text.lines().skip(1).all(|l| l.ends_with("\t!")),
        "{text}"
    );
    // SWD's list is of its transfers alone to begin with: no column for the kind.
    list(&mut h, "swd");
    h.get_by_label("Save what it shows…").click();
    h.run_steps(2);
    let export = h.state_mut().shelf.take_export().expect("saved");
    assert_eq!(export.filename, "swd.tsv");
    assert_eq!(export.text.lines().next(), Some("time (ms)\tlabel\tmarked"));
    let transfers = items("swd")
        .iter()
        .filter(|i| i.id.kind == swd::TRANSFER)
        .count();
    assert_eq!(export.text.lines().count() - 1, transfers);
}

/// The rows a list shows whole, without what their channel was there, and which is selected.
fn sight(h: &H) -> (Vec<String>, Option<usize>) {
    let (rows, on) = with_values(h);
    let bare = |r: &String| {
        let r = r
            .strip_suffix("  high")
            .or(r.strip_suffix("  low"))
            .unwrap_or(r);
        r.to_owned()
    };
    (rows.iter().map(bare).collect(), on)
}

/// `sight`, with the values that have been read.
fn with_values(h: &H) -> (Vec<String>, Option<usize>) {
    let room = h.get(by().role(Role::ListBox)).rect();
    let inside = h.get_all_by_role(Role::ListBoxOption);
    let mut rows: Vec<_> = (inside.filter(|n| room.contains_rect(n.rect())))
        .map(|n| {
            (
                n.rect().top(),
                n.accesskit_node().label().unwrap(),
                n.accesskit_node().is_selected(),
            )
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let on = rows.iter().position(|r| r.2 == Some(true));
    (rows.into_iter().map(|r| r.1).collect(), on)
}

/// One Tab stop, however many rows: ↑ ↓, Page Up, Page Down, Home and End move its active row, held
/// at either end, and Enter goes to it. From the selected row where none is active, and on from one
/// that is clicked.
#[test]
fn a_lists_keys_move_its_active_row_and_enter_goes_to_it() {
    use Key::{ArrowDown, ArrowUp, End, Home, PageDown, PageUp};
    let ids: Vec<Id> = of_kind(swd::TRANSFER)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let mut h = whole(920.0);
    list(&mut h, "swd");
    let keys = |h: &mut H, keys: &[Key]| {
        for &k in keys.iter().chain([&Key::Enter]) {
            h.key_press(k);
            h.run_steps(2);
        }
        // An item gone to can put the shelf's rows and the item side by side.
        h.run_steps(3);
        ids.iter().position(|&id| selected(h) == Some(id))
    };
    assert!(
        h.get(by().role(Role::ListBox)).is_focused() || {
            // The focus reads as the active row's, once one is.
            h.query(by().predicate(|n| n.is_focused())).is_some()
        }
    );
    assert_eq!(keys(&mut h, &[ArrowDown, ArrowDown]), Some(1), "from none");
    let page = sight(&h).0.len() - 1;
    assert!(page > 3);
    assert_eq!(keys(&mut h, &[PageDown]), Some(1 + page), "a page");
    assert_eq!(keys(&mut h, &[PageUp]), Some(1), "a page back");
    assert_eq!(keys(&mut h, &[ArrowUp; 3]), Some(0), "held at the first");
    assert_eq!(
        keys(&mut h, &[End, ArrowDown, PageDown]),
        Some(ids.len() - 1),
        "held at the last"
    );
    assert_eq!(keys(&mut h, &[Home]), Some(0));
    // Opened with an item selected, from that.
    h.state_mut().shelf.open(None);
    h.state_mut().decoded.chosen.selected = Some((0, ids[5]));
    h.run_steps(2);
    list(&mut h, "swd");
    assert_eq!(keys(&mut h, &[ArrowDown]), Some(6), "from the selected row");
    let (rows, on) = (rows(&h), sight(&h).1.unwrap());
    super::super::click(&mut h, rows[on + 2].0.center());
    h.run_steps(3);
    assert_eq!(selected(&h), Some(ids[8]));
    assert_eq!(
        keys(&mut h, &[ArrowDown]),
        Some(9),
        "on from the one clicked"
    );
    let mut stops = vec![];
    for _ in 0..40 {
        h.key_press(Key::Tab);
        h.run_steps(2);
        let focused = h.query(by().predicate(|n| n.is_focused())).unwrap();
        stops.push(focused.accesskit_node().role());
        if focused
            .accesskit_node()
            .label()
            .is_some_and(|l| l.starts_with("Plot."))
        {
            break;
        }
    }
    let rows = |r: &&Role| matches!(r, Role::ListBox | Role::ListBoxOption);
    assert!(stops.iter().filter(rows).count() <= 1, "{stops:?}");
}

/// The text of a UART in as many lines as `lines`, a character each.
fn text_of(lines: usize) -> (H, tempfile::TempDir) {
    let sent: String = (0..lines)
        .flat_map(|k| [char::from(b'a' + (k % 26) as u8), '\n'])
        .collect();
    let (mut h, dir) = uart_decoding(&sent, 400_000_000, UART_TX);
    stepped(&mut h, "decoded", finished);
    (h, dir)
}

/// A list as text is one Tab stop, its lines none, and its keys scroll it. It copies as its lines,
/// each after its time, and is saved under its decoder's name.
#[test]
fn a_lists_text_scrolls_by_its_keys_and_copies() {
    let (mut h, _dir) = text_of(300);
    h.state_mut().shelf.enable_export(true);
    reads_as(&mut h, "tx", &[]);
    let lines = |h: &H| -> Vec<(f32, String)> {
        let room = h.get(by().role(Role::ScrollView)).rect();
        let mut at: Vec<_> = (h.query_all_by_role(Role::Button))
            .filter(|n| room.contains_rect(n.rect()))
            .filter_map(|n| Some((n.rect().top(), n.accesskit_node().label()?)))
            .collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        at
    };
    until(&mut h, "the lines", |h| {
        h.query(by().role(Role::ScrollView)).is_some() && !lines(h).is_empty()
    });
    h.get(by().role(Role::ScrollView)).focus();
    h.run_steps(2);
    let press = |h: &mut H, key| {
        h.key_press(key);
        h.run_steps(3);
        lines(h)
    };
    let first = lines(&h);
    let down = press(&mut h, Key::PageDown);
    // The lines go through the alphabet: what was last is first, or cut just over it.
    let letter = |(_, line): &(f32, String)| line.trim_end_matches("\\n").bytes().last();
    let last = letter(first.last().unwrap()).unwrap();
    let next = letter(&down[0]).unwrap();
    assert!([last, last + 1].contains(&next), "a page down: {down:?}");
    assert_eq!(press(&mut h, Key::PageUp), first);
    let last = press(&mut h, Key::End);
    // The three hundredth line.
    assert!(last.last().unwrap().1.contains("  n\\n"), "{last:?}");
    assert_eq!(press(&mut h, Key::Home), first);

    let text = copy(&mut h, "Copy what it shows");
    let words: Vec<&str> = text
        .lines()
        .map(|l| l.split_once('\t').unwrap().1)
        .collect();
    assert_eq!((words.len(), &words[..2]), (300, &["a\\n", "b\\n"][..]));
    h.get_by_label("Save what it shows…").click();
    h.run_steps(2);
    let export = h.state_mut().shelf.take_export().expect("saved");
    assert_eq!((&*export.filename, export.text), ("tx.txt", text));
}

/// An item selected elsewhere comes into sight in the list, near its middle, and the list stays as
/// it is where it shows that row already, and as the reader scrolls it.
#[test]
fn a_list_brings_the_item_selected_into_sight_and_moves_for_nothing_else() {
    let ids: Vec<Id> = of_kind(swd::TRANSFER)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let mut h = whole(920.0);
    list(&mut h, "swd");
    let select = |h: &mut H, k: usize| {
        h.state_mut().decoded.chosen.selected = Some((0, ids[k]));
        h.run_steps(3);
        sight(h)
    };
    let (top, on) = select(&mut h, 0);
    assert_eq!(on, Some(0));
    let last = top.len() - 1;
    assert_eq!(
        select(&mut h, last),
        (top.clone(), Some(last)),
        "the last in sight"
    );
    let (rows, on) = select(&mut h, 100);
    let on = on.expect("in sight");
    assert!(on.abs_diff(rows.len() / 2) <= 1, "{on} of {}", rows.len());
    let at = h.get(by().role(Role::ListBox)).rect().center();
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Wheel,
        delta: egui::vec2(0.0, 9000.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    until(&mut h, "scrolled away from it", |h| {
        sight(h) == (top.clone(), None)
    });
    h.run_steps(20);
    assert_eq!(sight(&h), (top, None), "and left there");
}

/// A list opens at the time the plot shows, and stays there as the plot moves on.
#[test]
fn a_list_opens_at_the_time_the_plot_shows() {
    let transfers = of_kind(swd::TRANSFER);
    let at = |k: usize| transfers[k].1.start - 1_000..transfers[k].1.end + 1_000;
    let mut h = configuring(SWD, at(100));
    stepped(&mut h, "decoded", finished);
    let first = |k: usize| {
        let map = escapement_tickwave_view::format::mapping::Mapping::IDENTITY;
        escapement_tickwave_present::time(&map, open().timebase(), transfers[k].1.start)
    };
    list(&mut h, "swd");
    assert!(sight(&h).0[0].starts_with(&first(100)), "{:?}", sight(&h));
    let there = sight(&h);
    h.state_mut().state.window = Window::At(at(20));
    h.run_steps(5);
    assert_eq!(sight(&h), there);
    // The find too, though its rows come from the recording's start on.
    h.state_mut().shelf.open(Some(List::Find));
    h.run_steps(2);
    h.get(by().label("Find").role(Role::TextInput))
        .type_text("ok");
    h.state_mut().state.window = Window::At(at(100));
    until(&mut h, "found", |h| match &h.state().decode.lock().phase {
        Phase::Running(r) => r
            .search(escapement_tickwave_present::decoding::SearchFor::Find)
            .is_some_and(|s| s.over()),
        _ => false,
    });
    h.run_steps(3);
    assert!(sight(&h).0[0].starts_with(&first(100)), "{:?}", sight(&h));
}

/// The shelf's upper edge goes where the pointer drags it, the list and the item keeping what it is
/// given as others open, and leaves the plot and itself room. Its keys move it too.
#[test]
fn the_shelfs_edge_is_dragged_and_stays_as_set() {
    let mut h = whole(920.0);
    list(&mut h, "swd");
    let edge = || by().label("Height of the shelf").role(Role::Splitter);
    let tall = |h: &H| {
        let foot = foot(h)[0].2.top();
        foot - h.get(edge()).rect().top()
    };
    let drag = |h: &mut H, by: f32| {
        let at = h.get(edge()).rect().center();
        h.event(egui::Event::PointerMoved(at));
        h.step();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        h.event(button(at, true));
        h.step();
        for part in 1..=4 {
            h.event(egui::Event::PointerMoved(
                at + egui::vec2(0.0, by * part as f32 / 4.0),
            ));
            h.step();
        }
        h.event(button(at + egui::vec2(0.0, by), false));
        h.run_steps(3);
    };
    let before = tall(&h);
    drag(&mut h, 100.0);
    assert_eq!(tall(&h), before - 100.0);
    list(&mut h, "adi");
    assert_eq!(tall(&h), before - 100.0, "another list");
    h.state_mut().shelf.open(None);
    h.run_steps(3);
    list(&mut h, "swd");
    assert_eq!(tall(&h), before - 100.0, "opened again");
    drag(&mut h, 5_000.0);
    let least = tall(&h);
    assert!((100.0..200.0).contains(&least), "{least}");
    drag(&mut h, -5_000.0);
    let plot = h.get_by_label_contains("Plot.").rect();
    let left = h.get(edge()).rect().top() - plot.top();
    assert!((40.0..200.0).contains(&left), "{left} of the plot left");
    h.get(edge()).focus();
    h.run_steps(2);
    let was = tall(&h);
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    assert!(tall(&h) < was, "the arrows move it");
}

/// Where the shelf is too narrow for both, the item takes the list's place as the reader goes to
/// one, with the way back to the list, which leaves it selected.
#[test]
fn an_item_takes_the_lists_place_in_a_narrow_shelf() {
    let mut h = whole(500.0);
    list(&mut h, "swd");
    let shows = |h: &H| {
        let list = h.query_by_role(Role::ListBox).is_some();
        (list, h.query_by_label("Selected").is_some())
    };
    let row = |h: &mut H| {
        let at = rows(h)[0].0.center();
        super::super::click(h, at);
        h.run_steps(3);
    };
    assert_eq!(shows(&h), (true, false));
    row(&mut h);
    assert_eq!(shows(&h), (false, true));
    let on = selected(&h);
    h.get_by_label("Back to the list").click();
    h.run_steps(3);
    assert_eq!(shows(&h), (true, false));
    assert!(on.is_some() && selected(&h) == on, "it stays selected");
    row(&mut h);
    assert_eq!(shows(&h), (false, true), "its row again");
    // Side by side, once there is the room.
    h.set_size(egui::vec2(920.0, 1300.0));
    h.run_steps(3);
    assert_eq!(shows(&h), (true, true));
    assert!(h.query_by_label("Back to the list").is_none());
}

/// Chooses SWCLK for the rows' small traces, which are of SWDIO.
fn of_the_clock(h: &mut H) {
    h.get_by_label("Channel: SWDIO").click();
    h.run_steps(2);
    (h.get_all_by_label("SWCLK").last()).unwrap().click();
    h.run_steps(3);
}

/// Each row says what the channel of its small trace was as its item began, to begin with the first
/// wire the decoder reads that isn't its clock, and the list's head changes it for all of them.
#[test]
fn a_row_has_what_its_small_traces_channel_was_there() {
    let rec = open();
    let mut h = whole(920.0);
    kinds_of(&mut h);
    for name in ["SWDIO", "SWCLK"] {
        if name != "SWDIO" {
            of_the_clock(&mut h);
        }
        h.get_by_label(&format!("Channel: {name}"));
        let c = rec.channel(name).unwrap();
        let level = |t: i64| {
            let (first, edges) = rec.edges(c, t, t + 1, &AtomicBool::new(false)).unwrap();
            match first != (edges.len() % 2 == 1) {
                true => "high",
                false => "low",
            }
        };
        let all = items("swd");
        let map = escapement_tickwave_view::format::mapping::Mapping::IDENTITY;
        let time = |i: &Item| escapement_tickwave_present::time(&map, rec.timebase(), i.start);
        until(&mut h, "the traces read", |h| {
            with_values(h)
                .0
                .iter()
                .all(|r| r.ends_with("  high") || r.ends_with("  low"))
        });
        let mut seen = std::collections::BTreeSet::new();
        for row in with_values(&h).0 {
            let item = all.iter().find(|i| row.starts_with(&time(i))).unwrap();
            assert!(
                row.ends_with(&format!("  {}", level(item.start))),
                "{name}: {row}"
            );
            seen.insert(level(item.start));
        }
        assert_eq!(seen.len(), 2, "rows of both levels: {name}");
    }
}

/// A row's trace goes where the row does as the list scrolls.
#[test]
fn a_rows_small_trace_scrolls_with_it() {
    let mut h = whole(920.0);
    list(&mut h, "swd");
    // What is drawn under each row's words, from its corner.
    let traces = |h: &H| -> std::collections::BTreeMap<String, Vec<egui::Vec2>> {
        let shapes = super::super::flat(&h.output().shapes);
        let room = h.get(by().role(Role::ListBox)).rect();
        (rows(h)
            .into_iter()
            .filter(|(at, _)| room.contains_rect(*at)))
        .map(|(at, row)| {
            let mut points: Vec<egui::Vec2> = (shapes.iter())
                .filter(|s| at.contains_rect(s.clip_rect) && s.clip_rect.height() > 4.0)
                .filter_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) => Some(m),
                    _ => None,
                })
                .flat_map(|m| m.vertices.iter().map(|v| v.pos - at.min))
                .collect();
            points.iter_mut().for_each(|p| *p = (*p * 8.0).round());
            (row.split("  ").next().unwrap().to_owned(), points)
        })
        .collect()
    };
    until(&mut h, "the traces read", |h| {
        let all = traces(h);
        all.len() > 5 && all.values().all(|t| t.len() > 8)
    });
    let before = traces(&h);
    let first = sight(&h).0[0].clone();
    let at = h.get(by().role(Role::ListBox)).rect().center();
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Wheel,
        delta: egui::vec2(0.0, -61.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    until(&mut h, "scrolled", |h| sight(h).0[0] != first);
    h.run_steps(30);
    let after = traces(&h);
    let both: Vec<&String> = before.keys().filter(|k| after.contains_key(*k)).collect();
    assert!(both.len() > 2 && both.len() < before.len(), "{both:?}");
    for row in both {
        assert_eq!(before[row], after[row], "{row}");
    }
}

/// The rows in sight that say what their channel was, and those that don't.
fn valued(h: &H) -> (Vec<String>, Vec<String>) {
    let read = |r: &String| r.ends_with("  high") || r.ends_with("  low");
    with_values(h).0.into_iter().partition(read)
}

/// A row's time, which tells it from the others.
fn time_of(row: &str) -> String {
    row.split("  ").next().unwrap().to_owned()
}

/// The list of `reads` SWD transfers of a file of their own, over the window that `window` gives of
/// the recording's length.
fn transfers(
    reads: u32,
    window: impl FnOnce(i64) -> Range<i64>,
) -> (H, Vec<u8>, tempfile::TempDir) {
    let (file, length) = swd_blocks(&swd_bits(reads), 200);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.tickwave");
    std::fs::write(&path, &file).unwrap();
    let options = DecodeOptions::default();
    let mut h = configured_on(path, vec![0, 1], SWD, window(length), options);
    stepped(&mut h, "decoded", finished);
    (h, file, dir)
}

/// The rows in sight keep the traces they have, however many the list has gone past.
#[test]
fn rows_in_sight_keep_their_traces_as_others_are_let_go() {
    let (mut h, _, _dir) = transfers(1_500, |length| 0..length / 100);
    list(&mut h, "swd");
    let at = h.get(by().role(Role::ListBox)).rect().center();
    h.event(egui::Event::PointerMoved(at));
    let mut read = std::collections::BTreeSet::new();
    let mut had: Vec<String> = Vec::new();
    let t = Instant::now();
    // Past the 512 it keeps, and as many again.
    while read.len() < 1_100 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Wheel,
            delta: egui::vec2(0.0, -200.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        loop {
            h.step();
            let (with, without) = valued(&h);
            let blank: Vec<String> = without.iter().map(|r| time_of(r)).collect();
            let lost = had.iter().find(|r| blank.contains(r));
            assert_eq!(lost, None, "after {} rows", read.len());
            had = with.iter().map(|r| time_of(r)).collect();
            assert!(t.elapsed() < Duration::from_secs(60), "{} read", read.len());
            if blank.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        read.extend(had.iter().cloned());
    }
}

/// Part of the recording that doesn't read, or whose read panics, costs the rows there their traces
/// and the list its scale: the others have theirs, and the list doesn't ask in every frame. What failed
/// to read comes once it can be.
#[test]
fn a_block_that_doesnt_read_leaves_the_other_rows_their_traces() {
    for panics in [false, true] {
        // The plot's window is two transfers of 12 us, and the list goes on from there.
        let from = |length: i64, k: i64| length / 10 + k * 12_000;
        let (mut h, file, _dir) = transfers(1_500, |length| from(length, 0)..from(length, 2));
        // The decode's file reads: what fails does so in the viewer's.
        let noted = Noted::new(file);
        let length = h.state().viewer.recording(|r| r.length());
        let row = |k| noted.offsets(from(length, k)..from(length, k + 1));
        let (whole, near, far) = (noted.offsets(0..length), row(0), row(11));
        let block = &far - &near;
        let coarse = &whole - &(&near | &far);
        assert!(
            !block.is_empty() && !coarse.is_empty(),
            "{block:?} {coarse:?}"
        );
        let fail = |offsets: &[&std::collections::BTreeSet<u64>]| {
            let each = offsets.iter().copied().flatten().map(|&o| o..o + 1);
            *noted.fails.lock().unwrap() = each.collect();
        };
        fail(&[&block, &coarse]);
        noted.panics.store(panics, Ordering::Relaxed);
        let bytes = noted.clone();
        let open = move || Ok(bytes.clone() as Arc<dyn Bytes>);
        let options = ViewerOptions {
            cache_bytes: 0,
            ..ViewerOptions::default()
        };
        h.state_mut().viewer = Viewer::open_bytes(&h.ctx.clone(), open, options, None).unwrap();
        list(&mut h, "swd");
        // SWDIO has the two transfers in one block.
        of_the_clock(&mut h);
        until(&mut h, "the rows that read have their traces", |h| {
            valued(h).0.len() > 5
        });
        // The plot tries the coarse read again by itself, and only the list reads the block.
        fail(&[&block]);
        let (before, tried) = (valued(&h), noted.failed());
        assert!(tried > 0 && !before.1.is_empty(), "{tried} {before:?}");
        for _ in 0..30 {
            h.step();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!((valued(&h), noted.failed()), (before, tried));
        fail(&[]);
        if !panics {
            until(&mut h, "every row has its trace", |h| {
                valued(h).1.is_empty()
            });
        }
    }
}

/// SWD's list with every kind of its items.
fn kinds_of(h: &mut H) {
    list(h, "swd");
    kinds(h, "all kinds");
}

/// `/` opens the find with the caret in its field, wherever the focus is; typed there it is what it
/// is. The field keeps the caret as its rows come. Enter goes to the next found, with Shift to the
/// one before, and ↓ into the rows. N and P go on from there once the field has let go.
#[test]
fn slash_opens_the_find_and_n_and_p_go_through_what_it_found() {
    let mut h = whole(920.0);
    let slash = |h: &mut H| {
        h.event(egui::Event::Text("/".into()));
        h.run_steps(3);
    };
    let field = || by().label("Find").role(Role::TextInput);
    h.get_by_label_contains("Plot.").focus();
    h.run_steps(2);
    slash(&mut h);
    assert_eq!(h.state().shelf.opened(), Some(&List::Find));
    assert!(h.get(field()).is_focused());
    slash(&mut h);
    assert_eq!(
        h.get(field()).accesskit_node().value().as_deref(),
        Some("/")
    );
    h.key_press(Key::Backspace);
    h.get(field()).type_text("read ap");
    until(&mut h, "found", |h| {
        h.query_by_role(Role::ListBox).is_some() && rows(h).len() > 5
    });
    h.run_steps(3);
    assert!(h.get(field()).is_focused(), "its rows leave it the caret");
    // The rows' times, by which the item gone to is told.
    let time = |row: &str| row.split("  ").next().unwrap().to_owned();
    let found: Vec<String> = rows(&h).iter().take(4).map(|(_, r)| time(r)).collect();
    let on = |h: &H| sight(h).1.map(|k| time(&sight(h).0[k]));
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(on(&h).as_ref(), Some(&found[0]));
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(on(&h).as_ref(), Some(&found[1]));
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Enter);
    h.run_steps(3);
    assert_eq!(on(&h).as_ref(), Some(&found[0]));
    // A letter typed there is one.
    h.key_press(Key::N);
    h.run_steps(3);
    assert_eq!(
        on(&h).as_ref(),
        Some(&found[0]),
        "N in a field goes nowhere"
    );
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    assert!(!h.get(field()).is_focused());
    h.key_press(Key::N);
    h.run_steps(3);
    assert_eq!(on(&h).as_ref(), Some(&found[1]));
    h.key_press(Key::P);
    h.run_steps(3);
    assert_eq!(on(&h).as_ref(), Some(&found[0]));
}

/// With no list open N and P step through the selected item's kind, and with nothing open they are
/// nobody's.
#[test]
fn n_and_p_step_from_the_item_that_stands_alone() {
    let ids: Vec<Id> = of_kind(swd::TRANSFER)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let mut h = whole(920.0);
    h.key_press(Key::N);
    h.run_steps(3);
    assert!(selected(&h).is_none() && !h.state().shelf.shows());
    show(&mut h, 0, ids[4]);
    for (key, k) in [(Key::N, 5), (Key::N, 6), (Key::P, 5)] {
        h.key_press(key);
        until(&mut h, "stepped", |h| selected(h) == Some(ids[k]));
        h.run_steps(3);
        assert_eq!(selected(&h), Some(ids[k]), "{key:?}");
    }
}

/// A list takes the keys as it opens. Where its rows come only after the reader went elsewhere, it
/// leaves the focus there.
#[test]
fn a_list_leaves_the_focus_where_the_reader_went_before_its_rows_came() {
    for goes in [false, true] {
        let mut h = whole(920.0);
        let at = foot(&h)[2].2.center();
        super::super::click(&mut h, at);
        assert!(
            h.query_by_role(Role::ListBox).is_none(),
            "its rows are yet to come"
        );
        if goes {
            h.get_by_label_contains("Plot.").focus();
        }
        until(&mut h, "listed", |h| listed(&h.state().decode, 0).is_some());
        h.run_steps(3);
        let plot = h.get_by_label_contains("Plot.").is_focused();
        let list = h.get(by().role(Role::ListBox)).is_focused();
        assert_eq!((plot, list), (goes, !goes));
    }
}

/// `testdata/decoders/i2c.tickwave` over all of it, decoded.
pub(super) fn bus() -> H {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/decoders/i2c.tickwave");
    let recipe = r#"
[[decode]]
id = "bus"
decoder = "i2c"
version = 1
inputs = { SCL = "SCL", SDA = "SDA" }
"#;
    let length = Recording::open(
        Arc::new(std::fs::File::open(&path).unwrap()),
        Cache::new(16 << 20),
    )
    .unwrap()
    .length();
    let mut h = configured_on(
        path,
        vec![0, 1],
        recipe,
        0..length,
        DecodeOptions::default(),
    );
    stepped(&mut h, "decoded", finished);
    h
}

/// The errors of the capture in groups by their words, each with how many it has, the largest
/// first: pressed, one narrows the list to it, which says how many of how many show, and pressed
/// again it goes back to all. Its list open, they are looked for again once the decoders change.
#[test]
fn errors_come_in_groups_that_narrow_the_list() {
    let mut h = bus();
    let at = foot(&h)[1].2.center();
    super::super::click(&mut h, at);
    use escapement_tickwave_present::decoding::SearchFor;
    let search = |h: &H| match &h.state().decode.lock().phase {
        Phase::Running(r) => r.search(SearchFor::Errors).filter(|s| s.over()).map(|s| {
            let groups: Vec<usize> = s.groups().iter().map(|g| g.count).collect();
            (s.count(), groups)
        }),
        _ => None,
    };
    until(&mut h, "searched", |h| search(h).is_some());
    h.run_steps(3);
    let (all, groups) = search(&h).unwrap();
    assert!(all > 1 && groups.len() > 1, "{groups:?}");
    assert!(groups.is_sorted_by(|a, b| a >= b), "{groups:?}");
    assert_eq!(said(&h)[1], format!("{all} errors"));
    assert_eq!(rows(&h).len(), all);
    let chip = || by().role(Role::Button).label("No answer from 0x2C1");
    for on in [true, false] {
        h.get(chip()).click();
        h.run_steps(3);
        assert_eq!(rows(&h).iter().all(|(_, r)| r.contains("No answer")), on);
    }
    // One picked has no row of its own while its decoder is shut: the one that stands for it.
    let at = rows(&h)[1].0.center();
    super::super::click(&mut h, at);
    h.run_steps(3);
    assert!(h.state().decoded.chosen.row.is_some());
    // The decoders bound again have let go of what was found: it is looked for again.
    let Configuring {
        decode, decoded, ..
    } = h.state_mut();
    decode.restart(decoded);
    until(&mut h, "searched again", |h| search(h).is_some());
    h.run_steps(3);
    assert_eq!(rows(&h).len(), all);
}
