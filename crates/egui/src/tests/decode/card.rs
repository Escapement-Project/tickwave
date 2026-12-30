//! The card of the item selected: its cells and their keys, the arrows and what they go through,
//! the card kept beside the next one, and what else happened at its moment.

use super::shelf::{H, bus, cells, heading, items, selected, show, until, whole};
use super::*;
use crate::Expected;
use crate::decode::about::Of;
use crate::decode::{Asked, Chosen, SearchFor};
use crate::shelf::analyses;
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, by};
use escapement_tickwave_decode::{Id, Item, Store};
use escapement_tickwave_decoders::{adiv5, i2c, swd, uart};

fn click(h: &mut H, at: egui::Pos2) {
    super::super::click(h, at);
    h.run_steps(3);
}

fn press(h: &mut H, name: &str) {
    let at = h.get_by_label(name).rect().center();
    click(h, at);
}

/// The transfer `n` of the recording.
fn transfer(n: usize) -> Item {
    let mut all = items("swd").into_iter();
    all.by_ref()
        .filter(|i| i.id.kind == swd::TRANSFER)
        .nth(n)
        .unwrap()
}

/// The shelf's upper edge.
fn edge(h: &H) -> egui::Rect {
    h.get(by().role(Role::Splitter).label_contains("shelf"))
        .rect()
}

/// An arrow, "Previous " or "Next ".
fn arrow(h: &H, starts: &str) -> egui::Rect {
    h.get(by().role(Role::Button).label_contains(starts)).rect()
}

/// The values a decoder leaves to the view are written as the reader has them, in the list, in the
/// card that is open and in what a host is told, and so they are once it is bound again; a find goes
/// by what is shown then.
#[test]
fn values_are_written_as_the_reader_has_them_everywhere() {
    use escapement_tickwave_decode::Notation;
    let mut h = whole(1400.0);
    list(&mut h, "swd");
    show(&mut h, 0, transfer(0).id);
    let says = |h: &H| {
        let told = h.state().decode.selected(&h.state().decoded).unwrap().label;
        let row = rows(h).iter().any(|(_, says)| says.contains(&told));
        assert!(row, "{told}: {:?}", rows(h));
        let cells: Vec<String> = cells(h).into_iter().map(|(says, _)| says).collect();
        (heading(h), told, cells.join(", "))
    };
    let hex = says(&h);
    for (how, prefix) in [(Notation::Decimal, ""), (Notation::Binary, "0b")] {
        h.state().decode.write_values(how);
        h.run_steps(4);
        let now = says(&h);
        for (now, was) in [(&now.0, &hex.0), (&now.1, &hex.1), (&now.2, &hex.2)] {
            assert!(was.contains("0x") && !now.contains("0x"), "{was}: {now}");
            assert!(now.contains(prefix), "{now}");
        }
    }
    let Configuring {
        decode, decoded, ..
    } = h.state_mut();
    decode.restart(decoded);
    until(&mut h, "the rows again", |h| !rows(h).is_empty());
    let again = rows(&h);
    let hex = |(_, says): &(egui::Rect, String)| says.contains("0x");
    assert!(!again.iter().any(hex), "{again:?}");
    h.state_mut().shelf.open(Some(List::Find));
    h.run_steps(2);
    h.get_by_label("Find").type_text("0x");
    let found = |h: &H| match &h.state().decode.lock().phase {
        Phase::Running(r) => (r.search(SearchFor::Find)).is_some_and(|s| s.over() && s.count() > 0),
        _ => false,
    };
    h.run_steps(20);
    assert!(!found(&h), "none says that");
    h.state().decode.write_values(Notation::Hex);
    until(&mut h, "they do again", found);
}

/// Whatever the next item holds, the arrows stay under the pointer that presses them.
#[test]
fn the_arrows_stand_still_as_the_items_change() {
    let mut h = whole(920.0);
    list(&mut h, "swd");
    kinds(&mut h, "all kinds");
    show(&mut h, 0, transfer(0).id);
    let places = |h: &H| ["Previous ", "Next "].map(|starts| arrow(h, starts));
    let stood = places(&h);
    let mut headings = vec![heading(&h)];
    for _ in 0..14 {
        let before = selected(&h);
        click(&mut h, stood[1].center());
        until(&mut h, "the next", |h| selected(h) != before);
        h.run_steps(3);
        assert_eq!(places(&h), stood, "at {}", heading(&h));
        headings.push(heading(&h));
    }
    headings.sort();
    headings.dedup();
    assert!(headings.len() > 6, "unlike one another: {headings:?}");
}

/// A card has its room at once: what it says can grow, as it's read or with the next item, and the
/// shelf stays as tall.
#[test]
fn the_shelf_stays_as_tall_from_one_item_to_the_next() {
    let mut h = whole(920.0);
    // One that says what it read and what it waited for has a line more than the one before it.
    let says_both = |t: &Item| !t.links.is_empty() && t.field(swd::DATA).is_some();
    let n = (0..).find(|&n| says_both(&transfer(n))).unwrap();
    show(&mut h, 0, transfer(n - 1).id);
    let stood = edge(&h);
    let next = arrow(&h, "Next ");
    click(&mut h, next.center());
    until(&mut h, "the next", |h| selected(h) == Some(transfer(n).id));
    h.run_steps(5);
    assert_eq!((edge(&h), arrow(&h, "Next ")), (stood, next));
    // Gone to by a press elsewhere, as on its box.
    show(&mut h, 0, transfer(n - 1).id);
    click(&mut h, egui::pos2(4.0, 4.0));
    show(&mut h, 0, transfer(n).id);
    assert_eq!(edge(&h), stood);
}

/// The arrows go through the rows of the list open where the item is one of them, with it shut
/// through its row. Which of those it is stands between them either way.
#[test]
fn the_arrows_go_through_the_open_list() {
    let mut h = whole(920.0);
    list(&mut h, "swd");
    kinds(&mut h, "all kinds");
    let all = items("swd");
    let first = transfer(0);
    let at = all.iter().position(|i| i.id == first.id).unwrap();
    show(&mut h, 0, first.id);
    let transfers = all.iter().filter(|i| i.id.kind == swd::TRANSFER).count();
    let place = format!("1 of {transfers}");
    h.get_by_label(&place);
    press(&mut h, "Next transfer");
    assert_eq!(selected(&h), Some(all[at + 1].id), "the next row");
    assert_ne!(all[at + 1].id.kind, swd::TRANSFER);
    show(&mut h, 0, first.id);
    h.state_mut().shelf.open(None);
    h.run_steps(3);
    h.get_by_label(&place);
    press(&mut h, "Next transfer");
    assert_eq!(selected(&h), Some(transfer(1).id), "the next in its row");
}

/// The pin keeps an item's card at the right of the next one's, which alone has arrows, until it
/// is pressed again.
#[test]
fn a_card_kept_stays_beside_the_next_until_it_is_let_go() {
    let mut h = whole(920.0);
    show(&mut h, 0, transfer(0).id);
    let first = heading(&h);
    press(&mut h, "Keep it beside the next one");
    assert!(
        h.query_by_label("Kept beside").is_none(),
        "it is the one selected"
    );
    press(&mut h, "Next transfer");
    let kept = h.get_by_label("Kept beside");
    let says = kept.get_by_role(Role::Heading).accesskit_node().label();
    assert_eq!(says, Some(first));
    let is = h.get_by_label("Selected");
    assert!(
        is.get_by_role(Role::Heading).rect().right()
            < kept.get_by_role(Role::Heading).rect().left()
    );
    assert!(kept.query_by_label("Next transfer").is_none());
    is.get_by_label("Next transfer");
    // The kept one's start goes back to it.
    press(&mut h, "Let it go");
    assert!(h.query_by_label("Kept beside").is_none());
    assert_eq!(selected(&h), Some(transfer(1).id));
    press(&mut h, "Next transfer");
    assert!(
        h.query_by_label("Kept beside").is_none(),
        "none is kept in its place"
    );
}

/// The decode that comes between two passes of a frame is read in the frame after it, and the card
/// then says what it brought; decoders that are bound between them are read at once.
#[test]
fn a_card_has_what_came_between_two_passes_of_a_frame() {
    use crate::decode::about::Of;
    let mut h = whole(920.0);
    let t = transfer(0);
    show(&mut h, 0, t.id);
    let g = h.state().decode.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running")
    };
    let (window, none) = (t.start - 1000..t.start + 200_000, Store::default());
    let now = crate::shelf::analyses(r, &window);
    let mut before = now.clone();
    before[1].store = &none;
    let of = Of {
        r,
        recipe: &g.recipe,
        window: &window,
        moment: true,
    };
    let mut chosen = crate::Chosen::default();
    chosen.selected = Some((0, t.id));
    let readers = |c: &crate::Chosen| c.shown().unwrap().sel.readers.len();
    chosen.read(1, &before);
    let (_, behind) = chosen.read(1, &now);
    chosen.keep(&now, Some(&t), &of);
    assert_eq!((behind, readers(&chosen)), (true, 0), "a frame reads once");
    let (_, behind) = chosen.read(2, &now);
    chosen.keep(&now, Some(&t), &of);
    assert_eq!((behind, readers(&chosen)), (false, 1));
    chosen.read(3, &[]);
    let (_, behind) = chosen.read(3, &now);
    chosen.keep(&now, Some(&t), &of);
    assert_eq!((behind, readers(&chosen)), (false, 1));
}

/// A recording that moved can't be opened again: the card of what was selected in it goes, and the
/// one kept beside it, for nothing is left that says what they are.
#[test]
fn a_card_goes_with_the_decoders_it_is_of() {
    let mut h = whole(920.0);
    show(&mut h, 0, transfer(0).id);
    press(&mut h, "Keep it beside the next one");
    press(&mut h, "Next transfer");
    h.get_by_label("Kept beside");
    h.state().decode.lock().phase = Phase::Refused("it moved".to_owned());
    h.run_steps(3);
    for card in ["Selected", "Kept beside"] {
        assert!(h.query_by_label(card).is_none(), "{card}");
    }
}

/// A decoder may be called as a wire it reads is: each has a row of its own on the card, and a
/// press of the wire's goes nowhere.
#[test]
fn a_wire_and_a_decoder_of_one_name_are_two_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uart.tickwave");
    let sent = [(100_000, "x"), (300_000, "ok")];
    std::fs::write(&path, uart_sent(sent, 1_000_000)).unwrap();
    let recipe = UARTS.replace("id = \"rx\"", "id = \"rx\"\nlabel = \"TX\"");
    let options = DecodeOptions::default();
    let mut h = configured_on(path, vec![0, 1], &recipe, 0..1_000_000, options);
    stepped(&mut h, "decoded", finished);
    let id = Id::new(uart::BYTE, 100_000);
    show(&mut h, 0, id);
    let row = |h: &H, role| {
        let rows = h.query_all(by().role(role).label_contains("TX, "));
        let mut at = rows.map(|n| n.rect());
        at.find(|r| r.top() > edge(h).bottom())
    };
    until(&mut h, "both", |h| {
        row(h, Role::Label).is_some() && row(h, Role::Button).is_some()
    });
    let [wire, decoder] = [Role::Label, Role::Button].map(|role| row(&h, role).unwrap());
    let at = |r: egui::Rect| r.left_center() + egui::vec2(3.0, 0.0);
    click(&mut h, at(wire));
    assert_eq!(selected(&h), Some(id));
    click(&mut h, at(decoder));
    let of = |h: &H| h.state().decoded.chosen.selected.unwrap().0;
    until(&mut h, "gone to", |h| of(h) == 1);
}

/// Where its cells don't fit, the first and the last stay at the edges as the others scroll.
#[test]
fn the_first_and_the_last_cell_stay_as_the_others_scroll() {
    let mut h = whole(400.0);
    show(&mut h, 0, transfer(0).id);
    let holds = h.get_by_label("What it holds").rect();
    let at = |h: &H, name: &str| {
        let mut all = cells(h).into_iter();
        all.find(|c| c.0.starts_with(name)).map(|c| c.1)
    };
    let was = ["request", "ack", "idle"].map(|name| at(&h, name).unwrap());
    h.get_by_label("What it holds").focus();
    h.run_steps(2);
    h.key_press(Key::End);
    h.run_steps(3);
    assert!(
        at(&h, "ack").is_none_or(|r| r.left() < was[1].left()),
        "they scroll"
    );
    for (name, was) in [("request", was[0]), ("idle", was[2])] {
        assert_eq!(at(&h, name), Some(was), "{name}");
    }
    assert_eq!(
        (was[0].left(), was[2].right()),
        (holds.left(), holds.right())
    );
}

/// The cells are one Tab stop: the arrows go from one to the next, and Enter does what a press
/// does. One that stands for a part goes to it, from which the way back is under its arrows.
#[test]
fn the_keys_go_from_cell_to_cell_and_to_a_part() {
    let (mut h, all) = spi(0..1_000_000);
    let id = Some(all[4].id);
    show(&mut h, 0, all[4].id);
    let whole = heading(&h);
    h.get_by_label("What it holds").focus();
    h.run_steps(2);
    for key in [Key::ArrowRight, Key::ArrowRight, Key::Enter] {
        h.key_press(key);
        h.run_steps(2);
    }
    until(&mut h, "a part", |h| selected(h) != id);
    until(&mut h, "its card", |h| heading(h) != whole);
    let (_, kept) = h.state().decoded.chosen.selected.unwrap();
    // The keys go along the line of what is sent.
    let byte = {
        let g = h.state().decode.lock();
        let Phase::Running(r) = &g.phase else {
            panic!("running")
        };
        let items = r.source(0, &(0..1_000_000)).items;
        let sent = items
            .values()
            .filter(|i| i.parent == id && i.id.kind == kept.kind);
        sent.map(|i| i.id)
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(byte.iter().nth(2), Some(&kept));
    press(&mut h, &whole);
    assert_eq!(selected(&h), id);
}

/// A transaction lasts from its chip select's fall to its rise, past what was read of it at both
/// ends: its cells fill their box all the same.
#[test]
fn cells_run_from_the_first_ones_start_to_the_lasts_end() {
    let (mut h, all) = spi(0..1_000_000);
    show(&mut h, 0, all[4].id);
    let room = h.get_by_label("What it holds").rect().x_range();
    let cells = cells(&h).into_iter().map(|c| c.1.x_range());
    let filled = cells.reduce(|a, b| a.union(b)).unwrap();
    let apart = [filled.min - room.min, room.max - filled.max];
    assert!(apart.iter().all(|x| x.abs() <= 1.5), "{apart:?}");
}

/// What goes out and what comes back lie over each other in time, and are a line of cells each. Of
/// a transaction with more than a card holds the last cell says how many more, and opens the list
/// of them over its stretch.
#[test]
fn both_ways_of_a_bus_are_a_line_each_and_the_rest_a_list() {
    let (mut h, all) = spi(0..3_000_000);
    let long = all.iter().max_by_key(|i| i.end.unwrap() - i.start).unwrap();
    show(&mut h, 0, long.id);
    let first = |h: &H, name: &str| {
        let mut all = cells(h).into_iter();
        all.find(|c| c.0.starts_with(name)).unwrap().1
    };
    let [out, back] = ["mosi", "miso"].map(|name| first(&h, name));
    assert_eq!((out.x_range(), out.bottom()), (back.x_range(), back.top()));
    assert!(h.state().shelf.opened().is_none());
    // 217 bytes each way, of which it holds 32.
    press(&mut h, "and 370 more");
    assert_eq!(
        h.state().shelf.opened(),
        Some(&List::Decoder("spi".to_owned()))
    );
    until(&mut h, "their rows", |h| rows(h).len() > 5);
}

/// The stretch of the cell under the pointer is washed over the item's own on the plot, and a
/// press of the cell brings it into view.
#[test]
fn a_cells_stretch_is_washed_over_the_plot_and_comes_into_view() {
    let mut h = whole(920.0);
    let t = transfer(0);
    show(&mut h, 0, t.id);
    let data = t.field(swd::DATA).unwrap().span.unwrap();
    let washed = |h: &H| {
        let (wash, shelf) = (palette().wash, edge(h).top());
        let shapes = super::super::flat(&h.output().shapes);
        let rects = shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == wash && r.rect.bottom() <= shelf => Some(r.rect),
            _ => None,
        });
        rects.map(|r| r.x_range()).collect::<Vec<_>>()
    };
    let plain = washed(&h);
    let item = plain[0];
    assert!(
        plain.iter().all(|x| *x == item),
        "the item's alone: {plain:?}"
    );
    let per = item.span() / (t.end.unwrap() - t.start) as f32;
    let place = |tick: i64| item.min + (tick - t.start) as f32 * per;
    let mut all = cells(&h).into_iter();
    let at = all.find(|c| c.0.starts_with("data")).unwrap().1.center();
    h.hover_at(at);
    h.run_steps(3);
    let lit = washed(&h);
    let cell = |x: &egui::Rangef| {
        (x.min - place(data.start)).abs() < 0.5 && (x.max - place(data.end)).abs() < 0.5
    };
    assert!(lit.contains(&item) && lit.iter().any(cell), "{lit:?}");
    // Far from it, the item keeps its card.
    let length = open().length();
    h.state_mut().state.window = Window::At(length - 500_000..length);
    h.run_steps(5);
    assert!(washed(&h).is_empty());
    click(&mut h, at);
    h.run_steps(10);
    let Window::At(w) = h.state().state.window.clone() else {
        panic!("a window of its own")
    };
    assert!(w.start <= data.start && data.end <= w.end, "{w:?}");
}

const UARTS: &str = r#"
[[decode]]
id = "tx"
decoder = "uart"
version = 1
inputs = { line = "TX" }

[[decode]]
id = "rx"
decoder = "uart"
version = 1
inputs = { line = "RX" }
"#;

/// What other decoders found nearest an item is said however little of the recording the window
/// shows, once it has been selected for a moment; pressed, it is gone to.
#[test]
fn what_lies_near_is_said_though_the_window_doesnt_hold_it() {
    // TX's first byte, 1.4 ms before RX's, in a window as long as itself: none was wider before.
    let byte = 100_000..186_805;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uart.tickwave");
    std::fs::write(&path, uart_lines(TX.0, UART_END)).unwrap();
    let options = DecodeOptions::default();
    let mut h = configured_on(path, vec![0, 1], UARTS, byte.clone(), options);
    stepped(&mut h, "decoded", finished);
    h.run_steps(3);
    let id = Id::new(uart::BYTE, byte.start);
    h.state_mut().decoded.chosen.selected = Some((0, id));
    h.state_mut().shelf.show_item();
    let row = |h: &H| {
        let mut rows = h.query_all_by_label_contains(" after");
        rows.next()
            .map(|n| (n.accesskit_node().label().unwrap(), n.rect()))
    };
    until(&mut h, "what RX has", |h| {
        row(h).is_some_and(|(says, _)| says.contains("ok, go on"))
    });
    let at = row(&h).unwrap().1.left_center() + egui::vec2(3.0, 0.0);
    click(&mut h, at);
    until(&mut h, "gone to", |h| {
        h.state()
            .decoded
            .chosen
            .selected
            .is_some_and(|(k, _)| k == 1)
    });
}

/// What a decoder of text found has its lines in the row's trace, a box each, and not their
/// letters: one with a wrong letter in it is as wrong.
#[test]
fn a_decoder_of_text_has_its_lines_in_an_items_moment() {
    // Sent without a parity bit, whose place the eighth of the data has: right for an even number
    // of ones, which all of these letters have but `a`.
    let recipe = UARTS.replace(
        "inputs = { line = \"RX\" }",
        "inputs = { line = \"RX\" }\nsettings = { data = 7, parity = \"even\" }",
    );
    for (text, wrong) in [("feef", false), ("cafe", true)] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uart.tickwave");
        std::fs::write(
            &path,
            uart_sent([(100_000, "x"), (300_000, text)], 1_000_000),
        )
        .unwrap();
        let options = DecodeOptions::default();
        let mut h = configured_on(path, vec![0, 1], &recipe, 0..1_000_000, options);
        stepped(&mut h, "decoded", finished);
        show(&mut h, 0, Id::new(uart::BYTE, 100_000));
        let shelf = edge(&h).bottom();
        let said: Vec<_> = (super::super::flat(&h.output().shapes).iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.pos.y > shelf => {
                    Some((t.galley.text().to_owned(), t.fallback_color))
                }
                _ => None,
            })
            .collect();
        let p = palette();
        let ink = if wrong { p.fault_ink } else { p.ink };
        assert!(said.contains(&(text.to_owned(), ink)), "{said:?}");
        assert!(!said.iter().any(|(says, _)| says == "f"), "{said:?}");
    }
}

/// The rows of an item's moment: the wires its decoder reads first, then the analog channels, then
/// what others found, and last those who found nothing. Around what went wrong the wires come
/// after all that may say why.
#[test]
fn what_may_say_why_comes_before_the_wires_of_an_item_that_went_wrong() {
    // Right for an even number of ones, as `a_decoder_of_text_has_its_lines…` has it.
    let uart = |line: &str| {
        format!(
            r#"
[[decode]]
id = "{line}"
label = "of {line}"
decoder = "uart"
version = 1
inputs = {{ line = "{line}" }}
settings = {{ data = 7, parity = "even" }}
"#
        )
    };
    let recipe = ["TX", "IDLE", "RX"].map(uart).concat();
    let orders = [
        ("f", ["TX", "3V3", "of RX", "of IDLE"]),
        ("a", ["3V3", "of RX", "TX", "of IDLE"]),
    ];
    for (byte, order) in orders {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uart.tickwave");
        let sent = [(300_000, byte), (500_000, "ok")];
        let file = lines_and_supply(&["TX", "RX", "IDLE"], &sent, &[3.3; 100], 1_000_000);
        std::fs::write(&path, file).unwrap();
        let options = DecodeOptions::default();
        let mut h = configured_on(path, vec![0, 1, 2], &recipe, 0..1_000_000, options);
        h.state_mut().traces = vec![crate::TraceState::new(3)];
        stepped(&mut h, "decoded", finished);
        h.state_mut().shelf.set_height(Some(400.0));
        show(&mut h, 0, Id::new(uart::BYTE, 300_000));
        let row = |h: &H, name: &str| {
            let says = format!("{name}, ");
            let rows = h.query_all_by_label_contains(&says);
            let mut tops = rows.map(|n| n.rect().top());
            tops.find(|&top| top > edge(h).bottom())
        };
        until(&mut h, "all four", |h| {
            order.iter().all(|n| row(h, n).is_some())
        });
        let tops = order.map(|n| row(&h, n).unwrap());
        assert!(tops.is_sorted_by(|a, b| a < b), "{order:?} at {tops:?}");
    }
}

/// What the channels did at an item's moment is said once it can be read, where it couldn't be for a
/// while.
#[test]
fn a_moment_that_fails_to_read_comes_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uart.tickwave");
    let file = uart_sent([(300_000, "a"), (500_000, "ok")], 1_000_000);
    std::fs::write(&path, &file).unwrap();
    let options = DecodeOptions::default();
    let mut h = configured_on(path, vec![0, 1], UARTS, 0..1_000_000, options);
    stepped(&mut h, "decoded", finished);
    let gate = Arc::new(super::super::Gate::default());
    h.state_mut().viewer = super::super::gated(&h.ctx, file, &gate, false);
    h.state_mut().shelf.set_height(Some(400.0));
    h.run_steps(3);
    gate.fail(true);
    show(&mut h, 0, Id::new(uart::BYTE, 300_000));
    let edges = |h: &H| {
        let texts = super::super::texts_of(&super::super::flat(&h.output().shapes));
        texts.iter().filter(|t| t.ends_with(" edges")).count()
    };
    until(&mut h, "reads that fail", |_| gate.failed() > 3);
    assert_eq!(edges(&h), 0);
    gate.fail(false);
    until(&mut h, "what TX did", |h| edges(h) > 0);
}

/// The small trace of a wire is in the role of a note that paints it, as the wire is over the shelf: once
/// the sidecar says so, and as long as it does.
#[test]
fn a_moments_wires_draw_in_the_roles_of_the_notes_on_them() {
    let orange = egui::Color32::from_rgb(230, 120, 0);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("uart.tickwave");
    let file = uart_sent([(300_000, "a"), (500_000, "ok")], 1_000_000);
    std::fs::write(&path, file).unwrap();
    let options = DecodeOptions::default();
    let mut h = configured_on(path, vec![0, 1], UARTS, 0..1_000_000, options);
    stepped(&mut h, "decoded", finished);
    h.state_mut().shelf.set_height(Some(400.0));
    show(&mut h, 0, Id::new(uart::BYTE, 300_000));
    // How many of its lines the card has in the role, and the graph.
    let lines = |h: &H| {
        let is = |shape: &egui::Shape| match shape {
            egui::Shape::Mesh(m) => m.vertices.iter().any(|v| v.color == orange),
            egui::Shape::LineSegment { stroke, .. } => stroke.color == orange,
            _ => false,
        };
        let shapes = super::super::flat(&h.output().shapes);
        let edge = edge(h).center().y;
        let (over, under): (Vec<_>, Vec<_>) =
            (shapes.iter().filter(|s| is(&s.shape))).partition(|s| s.clip_rect.center().y < edge);
        [over.len(), under.len()]
    };
    let id = h.state().viewer.recording(|r| r.content_id()).unwrap();
    let hand = |on: &str| {
        format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\n\
             [[role]]\nname = \"mine\"\ncolour = \"#e67800\"\n\n\
             [[annotation]]\nid = \"n\"\nstart = 250000\nend = 350000\n\
             channels = [\"{on}\"]\npaint = \"mine\"\n"
        )
    };
    assert_eq!(lines(&h), [0, 0]);
    let annotate = |h: &H, on: &str| h.state().viewer.annotate(Some((&hand(on), &[]))).unwrap();
    annotate(&h, "TX");
    until(&mut h, "both in the role", |h| {
        lines(h).iter().all(|&n| n > 0)
    });
    annotate(&h, "RX");
    until(&mut h, "the graph's alone", |h| {
        let [over, under] = lines(h);
        over > 0 && under == 0
    });
}

/// The two UARTs over all of a recording in which TX sends too much for so wide a window to tell
/// its bytes apart, up to 70 ms, and RX a word at `at`: the first byte of that selected.
fn beside_many(at: i64) -> (H, tempfile::TempDir) {
    let (dir, end) = (tempfile::tempdir().unwrap(), 100_000_000);
    let path = dir.path().join("uart.tickwave");
    let many = "x".repeat(800);
    std::fs::write(&path, uart_sent([(100_000, &many), (at, "ok")], end)).unwrap();
    let mut h = configured_on(path, vec![0, 1], UARTS, 0..end, DecodeOptions::default());
    stepped(&mut h, "decoded", finished);
    h.run_steps(3);
    // Its list holds the byte, which the window is too wide for as well.
    list(&mut h, "rx");
    let id = Id::new(uart::BYTE, at);
    h.state_mut().decoded.chosen.selected = Some((1, id));
    h.state_mut().shelf.show_item();
    until(&mut h, "the byte's card", |h| {
        h.query_by_label("Selected").is_some()
    });
    h.run_steps(3);
    (h, dir)
}

/// Where the window only counts what another decoder found, its row says that it is there to read,
/// and a press reads it; where those counts have none by the item, there is nothing.
#[test]
fn what_is_only_counted_beside_an_item_is_there_to_zoom_in_to() {
    let (mut h, _dir) = beside_many(20_000_000);
    let at = h.get_by_label("UART, zoom in to read it").rect();
    click(&mut h, at.left_center() + egui::vec2(3.0, 0.0));
    until(&mut h, "read", |h| {
        h.query_by_label_contains("zoom in").is_none()
            && h.query_by_label_contains("UART, xxx").is_some()
    });
    let (h, _dir) = beside_many(90_000_000);
    h.get_by_label("UART, nothing");
}

/// The card of a note read before the decoders had come to it, over a window that only counts what they
/// find, says that there is something to read once they have.
#[test]
fn what_is_counted_beside_a_note_comes_as_it_is_found() {
    let (dir, end) = (tempfile::tempdir().unwrap(), 100_000_000);
    let path = dir.path().join("uart.tickwave");
    let many = "x".repeat(800);
    std::fs::write(&path, uart_sent([(100_000, &many), (100_000, "ok")], end)).unwrap();
    let (recipe, options) = (Recipe::parse(UARTS).unwrap(), DecodeOptions::default());
    let mut r = Running::bind(&opening(path), &registry(), &recipe, &options).unwrap();
    let window = 0..end;
    r.ask(&Asked {
        window: window.clone(),
        width: 900.0,
        per_second: 1e9,
    })
    .unwrap();
    let mut chosen = Chosen::default();
    let mut counted = |r: &Running| {
        let of = Of {
            r,
            recipe: &recipe,
            window: &window,
            moment: true,
        };
        let note = (&(20_000_000..20_050_000), &[0, 1][..]);
        chosen.note(note, (&analyses(r, &window), &of));
        let beside = &chosen.meanwhile().unwrap().beside;
        beside.iter().map(|b| b.counted).collect::<Vec<_>>()
    };
    // Both a little further than the second's word.
    let behind = |r: &Running| r.lanes.iter().any(|l| r.host.settled(l.id) < 1_000_000);
    while behind(&r) {
        assert!(r.host.step().unwrap() | r.after_step());
    }
    assert_eq!(counted(&r), [false, false]);
    while r.host.step().unwrap() | r.after_step() {}
    assert_eq!(counted(&r), [true, false]);
}

/// `testdata/decoders/i2c.tickwave`, and what went wrong in it: a transfer nobody answered, and
/// that nobody did.
fn unanswered() -> (H, [Id; 2]) {
    let of = [
        Id::new(i2c::TRANSFER, 535_000),
        Id::new(i2c::NO_ANSWER, 537_500),
    ];
    (bus(), of)
}

/// `testdata/decoders/swd-wait-runs.tickwave` over `window`, with what its accesses read or
/// without.
fn waits(window: Range<i64>, accesses: bool) -> H {
    const SWD: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }
"#;
    const ACCESSES: &str = r#"
[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testdata/decoders/swd-wait-runs.tickwave"
    );
    let (path, options) = (PathBuf::from(path), DecodeOptions::default());
    let recipe = match accesses {
        true => format!("{SWD}{ACCESSES}"),
        false => SWD.to_owned(),
    };
    let mut h = configured_on(path, vec![0, 1], &recipe, window, options);
    stepped(&mut h, "decoded", finished);
    h
}

/// Rows of an item's moment that don't fit are behind "1 more", which takes them back; a card that
/// has only the fewest there may be has nothing to take back.
#[test]
fn a_low_card_offers_the_rows_it_leaves_out_and_none_where_there_are_none() {
    let low = |accesses: bool| {
        let mut h = waits(500_000..520_000, accesses);
        h.state_mut().shelf.set_height(Some(1.0));
        show(&mut h, 0, Id::new(swd::TRANSFER, 500_510));
        until(&mut h, "its moment", |h| {
            h.query_by_label_contains("SWCLK, ").is_some()
        });
        let has = |name: &str| h.query_by_label(name).is_some();
        (has("1 more"), has("Fewer"), h)
    };
    let (more, fewer, mut h) = low(true);
    assert_eq!((more, fewer), (true, false));
    h.get_by_label("1 more").click_accesskit();
    h.run_steps(3);
    assert!(h.query_by_label("Fewer").is_some());
    let (more, fewer, _) = low(false);
    assert_eq!((more, fewer), (false, false));
}

/// What a decoder on the item's own wires found is said as far as the window holds it: nothing
/// more is decoded for it, and a wider window says more.
#[test]
fn what_lies_near_on_the_same_wires_is_said_as_the_window_grows() {
    // One of many attempts at an access that is done 0.4 ms later.
    let mut h = waits(500_000..520_000, true);
    h.state_mut().decoded.chosen.selected = Some((0, Id::new(swd::TRANSFER, 500_510)));
    h.state_mut().shelf.show_item();
    let moment = |h: &H| (h.state().decoded.chosen.shown()).and_then(|k| k.about.moment.clone());
    let read = |h: &H| {
        let texts = moment(h)
            .into_iter()
            .flat_map(|m| m.beside[0].found.texts.clone());
        texts.collect::<Vec<_>>()
    };
    until(&mut h, "the access", |h| read(h) == ["AP read"]);
    assert!(moment(&h).unwrap().lacks().is_none());
    h.state_mut().state.window = Window::At(0..1_000_000);
    until(&mut h, "what it read", |h| {
        read(h).iter().any(|says| says.contains("0x24770011"))
    });
}

/// Of the lowest row in `room`, the stretches of its trace too fast for its edges to be told
/// apart, a rect to a column.
fn fast(h: &H, room: egui::Rect) -> Vec<egui::Rect> {
    let shapes = super::super::flat(&h.output().shapes);
    let quads = shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Mesh(m) if room.contains_rect(s.clip_rect) => Some(&m.vertices),
        _ => None,
    });
    let quads = quads.flat_map(|v| v.as_chunks::<4>().0);
    let rects = quads.map(|q| egui::Rect::from_points(&q.map(|v| v.pos)));
    let mut rects: Vec<_> = rects.filter(|r| r.height() > 4.0).collect();
    let last = rects.iter().map(|r| r.top()).fold(0.0, f32::max);
    rects.retain(|r| r.top() == last);
    rects.sort_by(|a, b| a.left().total_cmp(&b.left()));
    rects
}

/// What is too fast for a trace is as dark all along it, on a card and in a list: no two of the
/// columns it was read in lie over one another.
#[test]
fn a_fast_wire_is_even_in_its_small_traces() {
    let mut h = waits(0..1_000_000, false);
    let even = |h: &mut H, room: &dyn Fn(&H) -> egui::Rect| {
        until(h, "its trace", |h| !fast(h, room(h)).is_empty());
        let columns = fast(h, room(h));
        assert!(columns.len() > 100, "a column each: {}", columns.len());
        for two in columns.windows(2) {
            assert!(two[0].right() <= two[1].left() + 0.01, "{two:?}");
        }
    };
    // The stretch around what went wrong is 832 clocks long, on the card and in the list.
    show(&mut h, 0, Id::new(swd::TRANSFER, 227_510));
    even(&mut h, &|h| {
        let holds = h.get_by_label("What it holds").rect();
        holds.with_min_y(holds.bottom()).with_max_y(1300.0)
    });
    h.get_by_label("Shut what's selected").click();
    h.run_steps(3);
    h.state_mut().shelf.open(Some(List::Errors));
    h.set_size(egui::vec2(870.0, 1300.0));
    h.run_steps(3);
    even(&mut h, &|h| {
        h.ctx.content_rect().with_min_y(edge(h).bottom())
    });
}

/// What shuts a card grows into it where the host's buttons are tall, not out of its corner.
#[test]
fn what_shuts_a_card_keeps_its_corner_with_a_hosts_tall_buttons() {
    let mut h = waits(0..1_000_000, false);
    show(&mut h, 0, Id::new(swd::TRANSFER, 227_510));
    let at = |h: &H| h.get_by_label("Shut what's selected").rect();
    let was = at(&h);
    (h.ctx).all_styles_mut(|style| style.spacing.button_padding.y = 12.0);
    h.run_steps(3);
    let now = at(&h);
    assert!(now.height() > 26.0, "taller than its corner: {now}");
    assert!(now.right() <= was.left() + 26.0, "{was} {now}");
}

/// What went wrong is said by its words, not by its kind's name under them, which stays for who
/// doesn't see the cell.
#[test]
fn a_cell_of_an_error_says_its_words_alone() {
    let (mut h, [transfer, _]) = unanswered();
    show(&mut h, 0, transfer);
    let (says, at) = cells(&h)
        .into_iter()
        .find(|(says, _)| says.contains("an error"))
        .unwrap();
    assert!(says.starts_with("no-answer, No answer from"), "{says}");
    let painted: Vec<String> = (super::super::flat(&h.output().shapes).iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if at.contains(t.pos) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    assert!(
        matches!(&painted[..], [one] if one.starts_with("No answer from")),
        "{painted:?}"
    );
}

/// Around what went wrong, and what it happened to, the stretch shows as much as beside its row in
/// the list of errors; that the reader expects it changes nothing in it.
#[test]
fn what_led_to_an_error_is_in_its_moment_expected_or_not() {
    use escapement_tickwave_present::stretch::Stretch;
    let (mut h, both) = unanswered();
    for id in both {
        show(&mut h, 0, id);
        let moment = |h: &H| {
            let kept = h.state().decoded.chosen.shown().unwrap();
            let m = kept.about.moment.as_ref().unwrap();
            (m.item.clone(), m.stretch.clone(), kept.about.wrong())
        };
        let (at, stretch, wrong) = moment(&h);
        assert!(wrong);
        let length = {
            let g = h.state().decode.lock();
            let Phase::Running(r) = &g.phase else {
                panic!("running")
            };
            r.recording.length()
        };
        let row = Stretch::around_errors([Some(at.end - at.start)], length).around(at.start);
        assert!(
            stretch.start <= row.start.max(0) && row.end.min(length) <= stretch.end,
            "{stretch:?} of {row:?}"
        );
        let expected = Expected::Kind {
            analysis: "bus".to_owned(),
            kind: "no-answer".to_owned(),
        };
        h.state_mut().decoded.expect(vec![expected]);
        h.run_steps(5);
        assert_eq!(moment(&h), (at, stretch, false));
        h.state_mut().decoded.expect(vec![]);
    }
}

/// A reader that doesn't see the card is told of the item it stops at, not of each it passes with
/// the key held down.
#[test]
fn what_is_selected_is_told_once_the_key_is_let_go() {
    let mut h = whole(920.0);
    let access = items("adi")
        .into_iter()
        .find(|i| i.id.kind == adiv5::DP_READ)
        .unwrap();
    show(&mut h, 1, access.id);
    let told = |h: &H| {
        h.get_by_role(Role::Status)
            .accesskit_node()
            .label()
            .unwrap()
    };
    let first = heading(&h);
    assert_eq!(told(&h), first);
    h.get_by_label_contains("Plot.").focus();
    h.run_steps(2);
    h.key_down(Key::N);
    h.run_steps(4);
    assert_ne!(selected(&h), Some(access.id));
    assert_eq!(told(&h), first, "while it is held");
    h.key_up(Key::N);
    h.run_steps(4);
    assert_eq!(told(&h), heading(&h));
}

/// The decoders' SPI bus over `window`, decoded; and its transactions.
fn spi(window: Range<i64>) -> (H, Vec<Item>) {
    const RECIPE: &str = r#"
[[decode]]
id = "spi"
decoder = "spi"
version = 1
inputs = { SCK = "SCK", CS = "CS", MOSI = "MOSI", MISO = "MISO", IO2 = "IO2", IO3 = "IO3" }
"#;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testdata/decoders/spi.tickwave"
    );
    let options = DecodeOptions::default();
    let within = window.clone();
    let mut h = configured_on(
        PathBuf::from(path),
        (0..6).collect(),
        RECIPE,
        window,
        options,
    );
    // Of a decode of the window, all of it.
    let all = |d: &Decode| -> Option<Vec<Item>> {
        let g = d.lock();
        let Phase::Running(r) = &g.phase else {
            return None;
        };
        let src = r.source(0, &within);
        let whole = !src.provisional && !src.to_counts && src.settled >= within.end;
        let whole = whole.then(|| src.items.values().filter(|i| i.parent.is_none()));
        whole.map(|items| items.cloned().collect())
    };
    stepped(&mut h, "decoded", |d| all(d).is_some());
    let all = all(&h.state().decode).unwrap();
    (h, all)
}
