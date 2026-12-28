//! The List's Find box.

use super::*;
use egui::accesskit::Role;
use egui::{Key, Rect};
use egui_kittest::kittest::{NodeT, by};
use escapement_tickwave_decode::{Id, Item};
use escapement_tickwave_present::Row;

/// The whole capture, decoded, its List shown.
fn whole() -> Harness<'static, Configuring> {
    let mut h = configuring(SWD, 0..open().length());
    stepped(&mut h, "decoded", finished);
    h.state_mut().decoded.panel.text = false;
    h.run_steps(3);
    h
}

fn the_box() -> egui_kittest::kittest::By<'static> {
    by().label("Find").role(Role::TextInput)
}

/// Types `text` over what the box holds.
fn typed(h: &mut Harness<'static, Configuring>, text: &str) {
    h.get(the_box()).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get(the_box()).type_text(text);
    h.run_steps(2);
}

fn finding<T>(d: &Decode, of: impl FnOnce(&crate::decode::Running) -> T) -> Option<T> {
    match &d.lock().phase {
        Phase::Running(r) => r.finding().map(|_| of(r)),
        _ => None,
    }
}

/// Steps until the find is over, and one frame more, which shows it.
fn found(h: &mut Harness<'static, Configuring>) {
    stepped(h, "found", |d| {
        finding(d, |r| r.finding().unwrap().over()) == Some(true)
    });
    h.run_steps(2);
}

/// SWD's transfers with their List rows, in order of time.
fn transfers() -> Vec<(Item, String)> {
    let all = kept();
    let a = all.index("swd").unwrap();
    let (schema, items) = (&all.definition(a).schema, all.store(a).items());
    let labels = escapement_tickwave_present::Labels::default();
    let rec = open();
    let mut out: Vec<_> = (items.values())
        .filter(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER)
        .map(|i| {
            let map = escapement_tickwave_view::format::mapping::Mapping::IDENTITY;
            let row = Row::of(schema, &labels, items, i, &map, rec.timebase(), true);
            (i.clone(), row.line())
        })
        .collect();
    out.sort_by_key(|(i, _)| i.start);
    out
}

/// The last word of row `row`: a transfer's data.
fn data(row: &str) -> &str {
    row.split_whitespace().last().unwrap()
}

/// The rows of the List, top to bottom: what each reads, and where it is.
fn rows(h: &Harness<'static, Configuring>) -> Vec<(String, Rect)> {
    let mut rows: Vec<_> = (h.query_all(by().role(Role::ListBoxOption)))
        .map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect()))
        .collect();
    rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    rows
}

fn selected(h: &Harness<'static, Configuring>) -> Option<Id> {
    h.state().decoded.panel.selected.map(|(_, id)| id)
}

/// Zoomed out to the whole capture, whose items the tracks count: what is typed is looked for in
/// all of it, and a click on a row zooms to its item, shown under the list. The box and what's
/// around it stay where they were, from before anything is typed. Escape empties the
/// box, and with nothing in it, gives the plot the focus.
#[test]
fn a_find_looks_in_the_whole_capture_and_its_row_zooms_to_the_item() {
    let mut h = whole();
    h.get_by_label("Zoom in to list items.");
    let places = |h: &Harness<'static, Configuring>| -> Vec<Rect> {
        let around = ["Items", "Text", "More for the List"];
        let around = around.map(|l| h.get(by().label(l).role(Role::Button)).rect());
        [h.get(the_box()).rect()]
            .into_iter()
            .chain(around)
            .collect()
    };
    let at = places(&h);
    let all = transfers();
    let (item, row) = &all[all.len() * 3 / 4];
    let want: Vec<&String> = (all.iter())
        .filter(|(_, r)| r.contains(data(row)))
        .map(|(_, r)| r)
        .collect();
    typed(&mut h, "no such");
    found(&mut h);
    let none = "None found in the whole capture";
    h.get_by_label(none);
    // The frame that asks for another says nothing of this one.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get(the_box()).type_text(data(row));
    h.step();
    assert!(h.query_by_label(none).is_none());
    h.get_by_label_contains(" found");
    assert_eq!(places(&h), at);
    found(&mut h);
    let shown: Vec<String> = rows(&h).into_iter().map(|(r, _)| r).collect();
    assert_eq!(shown.iter().collect::<Vec<_>>(), want);
    h.get_by_label(&format!("{} found in the whole capture", want.len()));
    assert_eq!(places(&h), at);

    h.get_by_label(row).click();
    h.run_steps(2);
    assert_eq!(selected(&h), Some(item.id));
    let Window::At(w) = h.state().state.window.clone() else {
        unreachable!("a window set by the panel");
    };
    let long = item.end.unwrap() - item.start;
    assert!(w.start <= item.start && item.end.unwrap() <= w.end, "{w:?}");
    assert!(w.end - w.start < 10 * long, "{w:?} around {long}");
    let t = Instant::now();
    while (h.state().decode.selected(&h.state().decoded)).is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "selected");
        h.step();
    }
    // Another picked from there pans, at the same zoom.
    let other = all
        .iter()
        .find(|(i, r)| r != row && i.start < item.start)
        .unwrap();
    typed(&mut h, data(&other.1));
    found(&mut h);
    h.get_by_label(&other.1).click();
    h.run_steps(2);
    let Window::At(to) = h.state().state.window.clone() else {
        unreachable!("a window set by the panel");
    };
    assert_eq!(to.end - to.start, w.end - w.start);
    assert!(to.start <= other.0.start && other.0.start < to.end);

    h.get(the_box()).focus();
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(finding(&h.state().decode, |_| ()).is_none(), "let go");
    assert!(h.query_by_label_contains(" found").is_none());
    assert!(h.get(the_box()).is_focused());
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.get(the_box()).is_focused());
}

/// Typed on, the rows are those of the last text alone, from the first of them; and a kind the
/// List hides leaves its rows out, and out of the count.
#[test]
fn a_finds_rows_are_the_last_texts_and_the_lists_filters_narrow_them() {
    let mut h = whole();
    typed(&mut h, "dp");
    found(&mut h);
    // Scrolled down, then typed on: from the top.
    let top = rows(&h)[0].1;
    h.hover_at(rows(&h)[3].1.center());
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Wheel,
        delta: egui::vec2(0.0, -300.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(10);
    let all = transfers();
    let first = |word: &str| &all.iter().find(|(_, r)| r.contains(word)).unwrap().1;
    assert_ne!(&rows(&h)[0].0, first("DP"));
    // Found all at once: rows coming in few at a time would bring the List to its top by themselves.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get(the_box()).type_text("read");
    h.step();
    let t = Instant::now();
    while finding(&h.state().decode, |r| r.finding().unwrap().over()) != Some(true) {
        assert!(t.elapsed() < Duration::from_secs(20), "found");
        std::thread::sleep(Duration::from_millis(1));
    }
    h.run_steps(2);
    assert_eq!(rows(&h)[0], (first("Read").clone(), top));
    assert!(
        rows(&h)
            .iter()
            .all(|(r, _)| r.to_lowercase().contains("read")),
        "{:?}",
        rows(&h)
    );

    let line = |h: &Harness<'static, Configuring>, says: &str| h.query_by_label(says).is_some();
    let transfer = escapement_tickwave_decoders::swd::TRANSFER;
    let (reads, others) = finding(&h.state().decode, |r| {
        let found = r.finding().unwrap().found();
        let others = found.iter().filter(|m| m.id.kind != transfer).count();
        (found.len(), others)
    })
    .unwrap();
    assert!(0 < others && others < reads);
    assert!(reads > 60, "{reads} rows, more than the List shows");
    assert!(line(&h, &format!("{reads} found in the whole capture")));
    h.get_by_label("All 12 kinds").click();
    h.run_steps(2);
    h.get(by().label("transfer").role(Role::CheckBox)).click();
    h.run_steps(2);
    let hidden = reads - others;
    let says = format!("{reads} found, {hidden} hidden");
    assert!(line(&h, &says));
    assert!(rows(&h).iter().all(|(r, _)| !r.contains("  transfer  ")));
}

/// Over the span the List lists, the box looks in that alone, and in the whole capture again once
/// the List lists the window.
#[test]
fn a_find_looks_in_the_span_the_list_lists() {
    let mut h = whole();
    let all = transfers();
    let some = &all[10..20];
    h.state_mut().state.selection = Some(some[0].0.start..some[9].0.end.unwrap());
    h.run_steps(2);
    items_over(&mut h, "In the selection");
    typed(&mut h, "dp");
    found(&mut h);
    let shown: Vec<String> = rows(&h).into_iter().map(|(r, _)| r).collect();
    let want: Vec<String> = some.iter().map(|(_, r)| r.clone()).collect();
    assert_eq!(shown, want);
    h.get_by_label("10 found in the span");
    items_over(&mut h, "In the window");
    h.run_steps(2);
    found(&mut h);
    h.get_by_label_contains(" found in the whole capture");
}

/// A row picked stays where it was picked, whatever its place among them.
#[test]
fn a_row_picked_stays_under_the_pointer() {
    let mut h = whole();
    typed(&mut h, "ok");
    found(&mut h);
    let (row, at) = rows(&h)[25].clone();
    h.get_by_label(&row).click();
    h.run_steps(6);
    assert!(selected(&h).is_some());
    assert_eq!(h.get_by_label(&row).rect(), at);
}

/// Bound anew, as with an analysis removed, the decode is looked through again for what the box
/// still holds.
#[test]
fn a_decode_bound_anew_is_looked_through_again() {
    let mut h = whole();
    typed(&mut h, "read");
    found(&mut h);
    let before = rows(&h);
    super::super::from_track_menu(&mut h, "ADIv5", "Remove");
    stepped(&mut h, "removed", |d| match &d.lock().phase {
        Phase::Running(r) => r.lanes.len() == 1,
        _ => false,
    });
    found(&mut h);
    assert_eq!(rows(&h), before);
    h.get_by_label_contains(" found in the whole capture");
}
