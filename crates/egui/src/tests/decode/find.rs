//! The find: what is typed looked for among all there is.

use super::shelf::until;
use super::*;
use egui::accesskit::Role;
use egui::{Key, Rect};
use egui_kittest::kittest::{NodeT, by};
use escapement_tickwave_decode::{Id, Item};
use escapement_tickwave_present::Row;
use escapement_tickwave_present::decoding::{Search, SearchFor};

/// The whole capture, decoded, the find open.
fn whole() -> Harness<'static, Configuring> {
    let mut h = configuring(SWD, 0..open().length());
    stepped(&mut h, "decoded", finished);
    h.state_mut().shelf.open(Some(List::Find));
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

fn finding<T>(d: &Decode, of: impl FnOnce(&Search) -> T) -> Option<T> {
    match &d.lock().phase {
        Phase::Running(r) => r.search(SearchFor::Find).map(of),
        _ => None,
    }
}

/// Steps until the find is over, and one frame more, which shows it.
fn found(h: &mut Harness<'static, Configuring>) {
    stepped(h, "found", |d| finding(d, Search::over) == Some(true));
    h.run_steps(2);
}

/// SWD's transfers with what their rows say, in order of time.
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
            let row = Row {
                kind: Some("SWD".to_owned()),
                ..Row::of(schema, &labels, items, i, &map, rec.timebase(), false)
            };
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

/// Presses the row that says `words`.
fn press(h: &mut Harness<'static, Configuring>, words: &str) -> Rect {
    let shown = rows(h);
    let (at, _) = shown
        .iter()
        .find(|(_, r)| r.starts_with(words))
        .expect(words);
    super::super::click(h, at.center());
    h.run_steps(2);
    *at
}

fn selected(h: &Harness<'static, Configuring>) -> Option<Id> {
    h.state().decoded.chosen.selected.map(|(_, id)| id)
}

fn window(h: &Harness<'static, Configuring>) -> Range<i64> {
    match h.state().state.window.clone() {
        Window::At(w) => w,
        w => panic!("{w:?}"),
    }
}

/// Zoomed out to the whole capture, whose items the tracks count: what is typed is looked for in
/// all of it, and a press on a row zooms to its item, which shows beside the list. The field and
/// what is around it stay where they were, from before anything is typed. Escape empties the field,
/// and with nothing in it, gives the plot the focus.
#[test]
fn a_find_looks_in_the_whole_capture_and_its_row_zooms_to_the_item() {
    let mut h = whole();
    let places = |h: &Harness<'static, Configuring>| {
        let shut = h.get_by_label("Shut the list").rect();
        [h.get(the_box()).rect(), shut]
    };
    let at = places(&h);
    let all = transfers();
    let (item, row) = &all[all.len() * 3 / 4];
    let want: Vec<&String> = (all.iter())
        .filter(|(_, r)| r.contains(data(row)))
        .map(|(_, r)| r)
        .collect();
    let says = |h: &Harness<'static, Configuring>, words: &str| {
        (super::super::texts_of(&h.output().shapes).iter()).any(|t| t == words)
    };
    typed(&mut h, "no such");
    found(&mut h);
    assert!(says(&h, "Nothing found."));
    // The frame that asks for another says nothing of this one.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get(the_box()).type_text(data(row));
    h.step();
    assert!(!says(&h, "Nothing found."));
    assert_eq!(places(&h), at);
    found(&mut h);
    // What reads them has rows of its own among them.
    let (swd, others): (Vec<String>, Vec<String>) = rows(&h)
        .into_iter()
        .map(|(_, r)| r)
        .partition(|r| r.contains("  SWD  "));
    let same = swd.len() == want.len() && swd.iter().zip(&want).all(|(r, w)| r.starts_with(*w));
    assert!(same, "{want:?}: {swd:?}");
    assert!(
        !others.is_empty() && others.iter().all(|r| r.contains(data(row))),
        "{others:?}"
    );
    assert_eq!(places(&h), at);

    press(&mut h, row);
    assert_eq!(selected(&h), Some(item.id));
    let w = window(&h);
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
    press(&mut h, &other.1);
    let to = window(&h);
    assert_eq!(to.end - to.start, w.end - w.start);
    assert!(to.start <= other.0.start && other.0.start < to.end);

    h.get(the_box()).focus();
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(finding(&h.state().decode, |_| ()).is_none(), "let go");
    assert_eq!(rows(&h), []);
    assert!(h.get(the_box()).is_focused());
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.get(the_box()).is_focused());
}

/// Typed on, the rows are those of the last text alone, from the first of them. A chip for each
/// kind of thing found keeps them to that, says how many it has, and leads back to all.
#[test]
fn a_finds_rows_are_the_last_texts_and_a_chip_narrows_them() {
    use escapement_tickwave_present::decoding::Common;
    let mut h = whole();
    typed(&mut h, "dp");
    found(&mut h);
    // Scrolled down, then typed on: from the top.
    let top = rows(&h)[0].0;
    h.hover_at(rows(&h)[3].0.center());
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
    assert!(!rows(&h)[0].1.starts_with(first("DP")));
    // Found all at once: rows coming in few at a time would bring the list to its top by themselves.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get(the_box()).type_text("read");
    h.step();
    let t = Instant::now();
    while finding(&h.state().decode, Search::over) != Some(true) {
        assert!(t.elapsed() < Duration::from_secs(20), "found");
        std::thread::sleep(Duration::from_millis(1));
    }
    h.run_steps(2);
    let (at, says) = rows(&h)[0].clone();
    assert!(
        at == top && says.starts_with(first("Read")),
        "{at:?} {says}"
    );
    let all_read = rows(&h)
        .iter()
        .all(|(_, r)| r.to_lowercase().contains("read"));
    assert!(all_read, "{:?}", rows(&h));

    let transfer = escapement_tickwave_decoders::swd::TRANSFER;
    let (reads, some) = finding(&h.state().decode, |f| {
        let of = Common::Kind(0, transfer);
        let group = f.groups().iter().find(|g| g.of == of);
        (f.count(), group.unwrap().count)
    })
    .unwrap();
    assert!(0 < some && some < reads, "{some} of {reads}");
    let chip = |words: &str, n: usize| {
        let n = escapement_tickwave_decode::grouped(n as u64);
        by().role(Role::Button).label(format!("{words}{n}").leak())
    };
    h.get(chip("SWD transfer", some)).click();
    h.run_steps(3);
    let others =
        |h: &Harness<'static, Configuring>| rows(h).iter().any(|(_, r)| !r.contains("  SWD  "));
    assert!(!others(&h));
    h.get(chip("all", reads)).click();
    h.run_steps(3);
    assert!(others(&h), "all again");
}

/// The buttons in the line of the kinds that were found, that for all of them first: what each says,
/// where it is and whether it's chosen.
fn chips(h: &Harness<'static, Configuring>) -> Vec<(String, Rect, bool)> {
    let all: Vec<_> = (h.query_all_by_role(Role::Button))
        .filter_map(|n| {
            let on = n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
            Some((n.accesskit_node().label()?, n.rect(), on))
        })
        .collect();
    let of_all = |words: &str| {
        words
            .strip_prefix("all")
            .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))
    };
    let at = all.iter().find(|(words, ..)| of_all(words)).unwrap().1;
    let mut row: Vec<_> = (all.into_iter())
        .filter(|(_, r, _)| (r.center().y - at.center().y).abs() < 1.0 && r.left() >= at.left())
        .collect();
    row.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    row
}

/// As a kind is chosen, and as the list is narrowed to the window, which has it say how many of all
/// there are, the kinds stand as they stood, that for all of them whole before them. So it is in a
/// window of any width.
#[test]
fn a_kind_chosen_moves_none_of_them() {
    let mut h = whole();
    h.state_mut().state.window = Window::At(0..open().length() / 2);
    let count = |h: &Harness<'static, Configuring>| {
        (super::super::flat(&h.output().shapes).iter()).find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains(" of ") => {
                Some((t.pos.x, s.clip_rect))
            }
            _ => None,
        })
    };
    let mut lasts = std::collections::BTreeSet::new();
    for wide in (340u16..=900).step_by(40) {
        h.set_size(egui::vec2(wide.into(), 600.0));
        h.run_steps(3);
        typed(&mut h, "read");
        found(&mut h);
        h.run_steps(10);
        let stood = chips(&h);
        assert!(stood.len() > 2 && stood[0].2, "{stood:?}");
        // The last that is whole in sight, beside where the count comes.
        let texts = super::super::flat(&h.output().shapes);
        let seen = |(words, at, _): &(String, Rect, bool)| {
            texts.iter().any(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    t.galley.text() == words && s.clip_rect.x_range().contains(at.right())
                }
                _ => false,
            })
        };
        let last = (1..stood.len())
            .rev()
            .find(|&k| seen(&stood[k]))
            .unwrap_or(1);
        lasts.insert(last);
        let (says, at, _) = &stood[last];
        super::super::click(&mut h, egui::pos2(at.left() + 8.0, at.center().y));
        h.run_steps(20);
        let now = chips(&h);
        assert!(now[last].2, "{says} at {wide}: {now:?}");
        let places =
            |all: &[(String, Rect, bool)]| -> Vec<Rect> { all.iter().map(|c| c.1).collect() };
        assert_eq!(places(&now), places(&stood), "{wide}");
        assert_eq!(count(&h), None, "the buttons say it");
        h.get_by_label("this window").click();
        h.run_steps(20);
        assert_eq!(places(&chips(&h)), places(&stood), "{wide}");
        let (left, clip) = count(&h).unwrap();
        assert!(left >= clip.left(), "{left} {clip:?}");
        h.get(by().role(Role::Button).label("all")).click();
        h.run_steps(3);
        super::super::click(&mut h, now[0].1.center());
        h.run_steps(3);
    }
    assert!(lasts.len() > 2, "{lasts:?}");
}

/// Where what's typed finds none of the kind that was chosen, the list has all that was found, and
/// the kind is chosen again as there are some of it.
#[test]
fn a_kind_no_longer_found_leaves_all() {
    let mut h = whole();
    typed(&mut h, "read");
    found(&mut h);
    let of = "SWD transfer";
    let chosen = |h: &Harness<'static, Configuring>| -> Vec<String> {
        chips(h).into_iter().filter(|c| c.2).map(|c| c.0).collect()
    };
    let (_, at, _) = (chips(&h).into_iter())
        .find(|c| c.0.starts_with(of))
        .unwrap();
    super::super::click(&mut h, at.center());
    h.run_steps(3);
    assert!(chosen(&h)[0].starts_with(of), "{:?}", chosen(&h));
    // What a row's small trace reads comes after the row.
    let read = |h: &Harness<'static, Configuring>| {
        let ends = |says: &str| says.ends_with("  high") || says.ends_with("  low");
        rows(h).iter().all(|(_, says)| ends(says))
    };
    until(&mut h, "the traces read", read);
    let transfers = rows(&h);
    typed(&mut h, "idr");
    found(&mut h);
    assert_eq!(chosen(&h), ["all2"]);
    let two = rows(&h);
    assert_eq!(two.len(), 2, "{two:?}");
    assert!(two.iter().all(|(_, r)| r.contains("  ADIv5  ")), "{two:?}");
    typed(&mut h, "read");
    found(&mut h);
    assert!(chosen(&h)[0].starts_with(of), "{:?}", chosen(&h));
    until(&mut h, "the traces read again", read);
    assert_eq!(rows(&h), transfers);
}

/// A find looks in the whole capture and keeps to a span where the reader says so.
#[test]
fn a_find_keeps_to_the_stretch_from_a_to_b() {
    let mut h = whole();
    let all = transfers();
    let some = &all[10..20];
    h.state_mut().cursors = Some((some[0].0.start, some[9].0.end.unwrap()));
    typed(&mut h, "ok");
    found(&mut h);
    keep_to(&mut h, "from A to B");
    let want: Vec<&String> = some.iter().map(|(_, r)| r).collect();
    let swd: Vec<(Rect, String)> = (rows(&h).into_iter())
        .filter(|(_, r)| want.iter().any(|w| r.starts_with(*w)))
        .collect();
    assert_eq!(swd.len(), 10, "{want:?}: {:?}", rows(&h));
    let there = finding(&h.state().decode, Search::count).unwrap();
    let of_all = |h: &Harness<'static, Configuring>| {
        let of = format!(" of {}", escapement_tickwave_decode::grouped(there as u64));
        (super::super::texts_of(&h.output().shapes).iter()).any(|t| t.ends_with(&of))
    };
    assert!(of_all(&h), "how many of them");
    h.get_by_label("all").click();
    h.run_steps(3);
    assert!(!of_all(&h), "all of them again");
}

/// A row picked stays where it was picked, whatever its place among them.
#[test]
fn a_row_picked_stays_under_the_pointer() {
    let mut h = whole();
    typed(&mut h, "ok");
    found(&mut h);
    let shown = rows(&h);
    let (_, row) = shown[shown.len() * 2 / 3].clone();
    let at = press(&mut h, &row);
    h.run_steps(6);
    assert!(selected(&h).is_some());
    let now = rows(&h);
    let (now, _) = (now.iter().find(|(_, r)| r[..24] == row[..24])).expect("the row");
    assert_eq!(now.top(), at.top());
}

/// What a find finds besides items: a time typed with its unit, first, and the channels of that
/// name, which stand before all that has a time. Enter goes to the first.
#[test]
fn a_find_finds_channels_and_a_time_typed() {
    let mut h = whole();
    let length = open().length();
    let to = 380_000_000;
    h.state_mut().state.window = Window::At(377_000_000..378_000_000);
    typed(&mut h, "380 ms");
    found(&mut h);
    assert!(rows(&h)[0].1.contains("Go to this time"), "{:?}", rows(&h));
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(window(&h), to - 500_000..to + 500_000);
    assert!(to < length);
    typed(&mut h, "swclk");
    found(&mut h);
    let says = rows(&h);
    assert!(says[0].1.contains("channel  SWCLK"), "{says:?}");
}

/// A citation typed goes to the item it names, whichever the window holds, and one that names none
/// says why.
#[test]
fn a_citation_typed_goes_to_its_item() {
    let mut h = whole();
    let (last, _) = transfers().pop().unwrap();
    h.state_mut().state.window = Window::At(377_000_000..377_010_000);
    typed(&mut h, &format!("swd/transfer/{}", last.id.anchor));
    found(&mut h);
    assert!(rows(&h)[0].1.contains("Go to this item"), "{:?}", rows(&h));
    let how = |h: &Harness<'static, Configuring>| {
        h.query_by_label_contains("Type what a row says").is_some()
    };
    assert!(!how(&h), "how to find, where there is something");
    h.key_press(Key::Enter);
    let chosen = |c: &Configuring| c.decoded.chosen.selected.map(|(_, id)| id);
    let t = Instant::now();
    while chosen(h.state()) != Some(last.id) {
        assert!(t.elapsed() < Duration::from_secs(20), "selected");
        h.step();
    }
    h.run_steps(3);
    let shown = window(&h);
    assert!(shown.contains(&last.start), "{shown:?}");
    typed(&mut h, "swd/transfer/1");
    found(&mut h);
    h.key_press(Key::Enter);
    let t = Instant::now();
    while !rows(&h)[0].1.contains("no item") {
        assert!(t.elapsed() < Duration::from_secs(20), "{:?}", rows(&h));
        h.step();
    }
    assert_eq!(chosen(h.state()), Some(last.id), "as it was");
    typed(&mut h, "nothing says this");
    found(&mut h);
    assert!(how(&h));
}

/// Bound anew, as with an analysis removed, the decode is looked through again for what the field
/// still holds.
#[test]
fn a_decode_bound_anew_is_looked_through_again() {
    let mut h = whole();
    typed(&mut h, "read");
    found(&mut h);
    let count = |h: &Harness<'static, Configuring>, adi: bool| {
        let analyses = h.state().decode.analyses().len();
        assert_eq!(analyses, if adi { 2 } else { 1 });
        rows(h)
            .iter()
            .filter(|(_, r)| r.contains("  SWD  "))
            .count()
    };
    assert!(count(&h, true) > 0);
    super::super::remove_decoder(&mut h, "ADIv5");
    stepped(&mut h, "removed", |d| match &d.lock().phase {
        Phase::Running(r) => r.lanes.len() == 1,
        _ => false,
    });
    found(&mut h);
    let shown = rows(&h);
    assert_eq!(count(&h, false), shown.len(), "{shown:?}");
    assert!(!shown.is_empty());
}
