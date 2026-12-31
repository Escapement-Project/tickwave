//! The names in a graph's column as buttons (`Graph::name_buttons`) and the sheet a name drops down
//! (`ChannelSheet`).

use egui::accesskit::Role;
use egui::{Key, Ui};
use egui_kittest::Node;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::*;
use crate::{ChannelRow, ChannelSheet, Place, Placing, RowWay, RowsMoved, Y};

/// What a host with the sheet keeps: it does what `asked` says of a row's scale, and no more.
#[derive(Default)]
pub struct Sheeted {
    sheet: ChannelSheet,
    asked: Vec<RowWay>,
    /// What the host has a row be able to do.
    can: Option<fn(&mut ChannelRow<'_>)>,
    /// The channel that the host has given no row since.
    gone: Option<usize>,
}

const NAMES: [&str; 6] = ["V5", "V3", "V1", "Load", "EN", "P"];

/// Before the graph is drawn: the channel whose sheet is open, for its names.
pub fn before(ui: &Ui, host: &mut Host) -> Option<Option<usize>> {
    let of = host.sheeted.as_mut()?;
    let viewer = host.viewer.as_ref()?;
    let shown = host.shown.clone();
    let names = viewer.names(&host.names);
    let row = (of.sheet.channel().filter(|c| of.gone != Some(*c)))
        .zip(shown.as_ref())
        .and_then(|(c, shown)| {
            let mut row = ChannelRow::of(shown, c, &names)?;
            let mut traces = host.traces.iter().filter(|t| t.channel == c);
            row.zoomed = traces.next().map(|t| t.y != Y::Whole);
            if let Some(can) = of.can {
                can(&mut row);
            }
            Some(row)
        });
    let asked = (of.sheet).show(ui.ctx(), &host.palette, viewer, row.as_ref());
    if let (Some(RowWay::Fit(on)), Some(row)) = (&asked, &row) {
        let of_row = |t: &&mut TraceState| row.channels.iter().any(|(c, _)| *c == t.channel);
        let to = if *on { Y::Fit } else { Y::Whole };
        host.traces.iter_mut().filter(of_row).for_each(|t| t.y = to);
    }
    of.asked.extend(asked);
    Some(of.sheet.channel())
}

/// Once it is drawn.
pub fn after(host: &mut Host) {
    if let (Some(of), Some(shown)) = (&mut host.sheeted, &host.shown)
        && let Some((channel, by)) = shown.name_pressed()
    {
        of.sheet.toggle(channel, by);
    }
}

/// The rails in one row, the load, its power and its enable, the names of their own but the load's.
fn sheeted(sidecar: Option<&str>) -> Harness<'static, Host> {
    let mut h = overlaid(sidecar, &[V5, V3, V1, LOAD], 0..5_000);
    let host = h.state_mut();
    (host.column, host.kept) = (true, Some(0));
    host.order = vec![V5, V3, V1, LOAD, EN];
    host.names = vec![(LOAD, "Load")];
    host.traces.iter_mut().for_each(|t| t.y = Y::Whole);
    host.sheeted = Some(Sheeted::default());
    wait(&mut h);
    h.run_steps(2);
    h
}

fn name<'h>(h: &'h Harness<'_, Host>, name: &'h str) -> Node<'h> {
    let of = |n: &Node<'_>| n.accesskit_node().data().is_expanded().is_some();
    (h.query_all_by_role_and_label(Role::Button, name))
        .find(of)
        .unwrap_or_else(|| panic!("no name {name}"))
}

/// Whether the name `of` says that its sheet is open.
fn says(h: &Harness<'_, Host>, of: &str) -> bool {
    name(h, of).accesskit_node().data().is_expanded() == Some(true)
}

fn press(h: &mut Harness<'_, Host>, of: &str) {
    let at = name(h, of).rect().center();
    click(h, at);
    h.run_steps(3);
}

fn is_open(h: &Harness<'_, Host>, of: &str) -> bool {
    h.query_by_role_and_label(Role::Dialog, of).is_some()
}

/// Presses the entry of these words: as wide as its sheet, unlike a control under that.
fn choose(h: &mut Harness<'_, Host>, words: &str) {
    let all = h.query_all_by_role_and_label(Role::Button, words);
    let entry = all.max_by(|a, b| a.rect().width().total_cmp(&b.rect().width()));
    let at = entry.expect("an entry").rect().center();
    click(h, at);
    h.run_steps(2);
}

fn asked<'h>(h: &'h Harness<'_, Host>) -> &'h [RowWay] {
    &h.state().sheeted.as_ref().unwrap().asked
}

/// The words in the sheet named `of`, from its top, under its name.
fn words(h: &Harness<'_, Host>, of: &str) -> Vec<String> {
    let at = h.get_by_role_and_label(Role::Dialog, of).rect();
    // The sheet is painted over the graph.
    let mut on = texts(h);
    let title = on.iter().rposition(|(words, _)| words == of).unwrap();
    on.drain(..=title);
    on.retain(|(_, r)| at.contains(r.center()));
    on.into_iter().map(|(words, _)| words).collect()
}

/// A press on a name opens the sheet of its channel, one on another name that one's, and another there
/// shuts it, as Escape does; the name has the focus then, and says whether its sheet is open.
#[test]
fn a_name_opens_its_channels_sheet_and_shuts_it() {
    let mut h = sheeted(None);
    assert!(!says(&h, "V5"));
    press(&mut h, "V5");
    assert!(is_open(&h, "V5") && says(&h, "V5"));
    press(&mut h, "EN");
    assert!(is_open(&h, "EN") && !is_open(&h, "V5"));
    assert_eq!([says(&h, "V5"), says(&h, "EN")], [false, true]);
    press(&mut h, "EN");
    assert!(!is_open(&h, "EN"));
    assert!(name(&h, "EN").accesskit_node().is_focused());
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(is_open(&h, "EN"));
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!is_open(&h, "EN"));
    assert!(name(&h, "EN").accesskit_node().is_focused());
}

/// A picture of the graph has nothing at a name of the pointer or the focus on it.
#[test]
fn a_picture_shows_a_name_as_no_button() {
    let mut h = sheeted(None);
    press(&mut h, "EN");
    press(&mut h, "EN");
    let round = |h: &Harness<'_, Host>| {
        let at = name(h, "EN").rect();
        let of = |s: &&ClippedShape| matches!(&s.shape, Shape::Rect(r) if r.rect == at);
        shapes(h).iter().filter(of).count()
    };
    assert_eq!(round(&h), 2, "the wash and the ring");
    h.state_mut().grips = false;
    h.run_steps(2);
    assert_eq!(round(&h), 0);
    assert!(name(&h, "EN").accesskit_node().is_focused());
}

/// The sheet says how far a channel's values go over all of the recording, whatever the window shows of
/// them, and how many edges a digital one has; and what the channel was recorded as.
#[test]
fn the_sheet_says_how_far_all_of_a_channel_goes() {
    let mut h = sheeted(None);
    press(&mut h, "Load");
    let first = ["recorded as I", "120.6\u{a0}mA", "10.0\u{a0}mA"];
    // The load is off in all of the window.
    let read = |h: &Harness<'_, Host>| words(h, "Load")[..3] == first;
    stepped(&mut h, "how far the load goes", read);
    press(&mut h, "EN");
    assert_eq!(words(&h, "EN")[0], "2 edges");
}

/// What fits the scale stays in place with the focus, and then says what puts it back.
#[test]
fn an_entry_for_the_scale_turns_into_what_undoes_it() {
    let mut h = sheeted(None);
    press(&mut h, "V5");
    let (fits, back) = ("Fit its values to the window", "Back to the whole scale");
    let at = |h: &Harness<'_, Host>, of: &str| {
        let entry = h.query_by_role_and_label(Role::Button, of)?;
        Some((entry.rect(), entry.accesskit_node().is_focused()))
    };
    let (rect, _) = at(&h, fits).expect(fits);
    choose(&mut h, fits);
    assert_eq!((at(&h, fits), at(&h, back)), (None, Some((rect, true))));
    assert_eq!(h.state().traces[0].y, Y::Fit);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(at(&h, fits), Some((rect, true)));
    assert_eq!(asked(&h), [RowWay::Fit(true), RowWay::Fit(false)]);
}

/// A row that several channels share has one sheet, at its label, with each of them in it; a right
/// click on a name is one on its row.
#[test]
fn an_overlaid_rows_label_opens_one_sheet_for_all_of_it() {
    let mut h = sheeted(Some(&overlaid_sidecar(RAILS)));
    press(&mut h, "Rails");
    assert_eq!(
        h.state().sheeted.as_ref().unwrap().sheet.channel(),
        Some(V5)
    );
    let said = words(&h, "Rails");
    let of: Vec<&str> = (said.iter().map(String::as_str))
        .filter(|w| NAMES.contains(w))
        .collect();
    assert_eq!(of, ["V5", "V3", "V1"]);
    choose(&mut h, "Fit its values to the window");
    assert!(h.state().traces[..3].iter().all(|t| t.y == Y::Fit));
    assert_eq!(h.state().traces[3].y, Y::Whole);

    h.key_press(Key::Escape);
    h.run_steps(3);
    let at = name(&h, "Rails").rect().center();
    right_click(&mut h, at);
    assert_eq!(drawn(&h).menu_row, Some(vec![V5, V3, V1]));
    let at = name(&h, "EN").rect().center();
    right_click(&mut h, at);
    assert_eq!(drawn(&h).menu_row, Some(vec![EN]));
    h.step();
    assert_eq!(drawn(&h).menu_row, None);
}

/// One that hides the row shuts the sheet, with the focus back at the name while that is there, and so
/// does the row's going some other way.
#[test]
fn the_sheet_goes_with_its_row() {
    let mut h = sheeted(None);
    press(&mut h, "EN");
    choose(&mut h, "Hide it");
    assert_eq!(asked(&h), [RowWay::Hide]);
    assert!(!is_open(&h, "EN"));
    assert!(name(&h, "EN").accesskit_node().is_focused());
    press(&mut h, "EN");
    assert!(is_open(&h, "EN"));
    h.state_mut().sheeted.as_mut().unwrap().gone = Some(EN);
    h.run_steps(2);
    assert!(!is_open(&h, "EN") && !says(&h, "EN"));
}

/// The entries, for a sheet and for a menu, in one order: what a row can't do isn't there, and what it
/// can't do now asks for nothing.
#[test]
fn a_rows_entries_are_what_it_can_do_in_one_order() {
    let mut h = sheeted(None);
    let can = |row: &mut ChannelRow<'_>| {
        row.lengths = Some(row.name == "EN");
        row.every = Some([&row.name, &row.whole].map(|name| format!("every rise of {name}")));
        row.out = Some(Err("A note is on it"));
        row.only = true;
    };
    h.state_mut().sheeted.as_mut().unwrap().can = Some(can);
    press(&mut h, "EN");
    let entries = [
        "Take away the row of how long each pulse lasts",
        "Lay every rise of EN over the others",
        "Move up",
        "Move down",
        "Keep it at the top",
        "Hide it",
        "the only row",
        "Take it out",
        "A note is on it",
    ];
    assert_eq!(words(&h, "EN")[1..], entries);
    // Nothing is under it.
    let offs = ["Move down", "Hide it", "Take it out"];
    let shown = drawn(&h);
    let names = h.state().viewer.as_ref().unwrap().names(&[]);
    let mut row = ChannelRow::of(&shown, EN, &names).unwrap();
    can(&mut row);
    let mut none = row.entries().concat();
    none.retain(|entry| entry.way.is_none());
    assert_eq!(none.iter().map(|e| &*e.words).collect::<Vec<_>>(), offs);
    for off in offs {
        choose(&mut h, off);
        assert!(is_open(&h, "EN") && asked(&h).is_empty(), "{off}");
    }
    choose(&mut h, "Move up");
    choose(&mut h, entries[0]);
    choose(&mut h, entries[1]);
    assert!(
        !is_open(&h, "EN"),
        "it lays the view it goes to over the graph"
    );
    let up = RowsMoved {
        channels: vec![EN],
        before: Some(LOAD),
    };
    let ways = [
        RowWay::Place(Placing::Move(up)),
        RowWay::Lengths(false),
        RowWay::Lay,
    ];
    assert_eq!(asked(&h), ways);
    let place = drawn(&h).place_of(EN).map(Place::ways).unwrap();
    assert_eq!(place[1], ("Move down", None));
}

#[test]
fn a_row_of_analog_channels_offers_a_digital_one_from_each() {
    let mut h = sheeted(Some(&overlaid_sidecar(RAILS)));
    let can: fn(&mut ChannelRow<'_>) = |row| row.digital = Some(Ok(()));
    h.state_mut().sheeted.as_mut().unwrap().can = Some(can);
    press(&mut h, "Rails");
    let offered = [
        "Digital from V5\u{2026}",
        "Digital from V3\u{2026}",
        "Digital from V1\u{2026}",
    ];
    assert!(words(&h, "Rails").ends_with(&offered.map(String::from)));
    choose(&mut h, offered[1]);
    assert_eq!(asked(&h), [RowWay::Digital(V3)]);
    assert!(!is_open(&h, "Rails"));
    let cannot: fn(&mut ChannelRow<'_>) = |row| row.digital = Some(Err("It is being written"));
    h.state_mut().sheeted.as_mut().unwrap().can = Some(cannot);
    press(&mut h, "Rails");
    assert_eq!(words(&h, "Rails").last().unwrap(), "It is being written");
    choose(&mut h, offered[0]);
    assert_eq!(asked(&h).len(), 1);
}

#[test]
fn a_digital_channel_made_from_an_analog_one_says_so_and_its_levels_can_change() {
    let mut h = sheeted(None);
    let can = |row: &mut ChannelRow<'_>| {
        row.levels = Some(("from V5: high from 4 V, low from 3 V".into(), Ok(())));
    };
    h.state_mut().sheeted.as_mut().unwrap().can = Some(can);
    press(&mut h, "EN");
    let says = words(&h, "EN");
    assert_eq!(says[0], "from V5: high from 4 V, low from 3 V");
    choose(&mut h, "Change its levels\u{2026}");
    assert_eq!(asked(&h), [RowWay::Levels]);
    let cannot = |row: &mut ChannelRow<'_>| {
        row.levels = Some((
            "from V5: high from 4 V, low from 3 V".into(),
            Err("It is being saved"),
        ));
    };
    h.state_mut().sheeted.as_mut().unwrap().can = Some(cannot);
    press(&mut h, "EN");
    assert_eq!(words(&h, "EN").last().unwrap(), "It is being saved");
    choose(&mut h, "Change its levels\u{2026}");
    assert_eq!(asked(&h).len(), 1);
}

/// The sheet of an analog row offers the nearest analog row over it and under it to share one with,
/// and each channel but the first of those it shares a row of its own; that of a digital row offers
/// neither.
#[test]
fn an_analog_rows_entries_have_it_share_a_row_and_take_channels_out() {
    use crate::Share::{Join, Split};
    let mut h = sheeted(Some(&overlaid_sidecar(RAILS)));
    h.state_mut().traces.push(TraceState::new(POWER));
    // The load and its power, whose row the file names, stand under the enable.
    h.state_mut().order = vec![V5, V3, V1, EN, LOAD, POWER];
    h.run_steps(2);
    let shares = |h: &Harness<'_, Host>, of: &str| -> Vec<String> {
        let all = words(h, of).into_iter();
        all.filter(|w| w.contains(" row ")).collect()
    };
    press(&mut h, "Rails");
    assert_eq!(shares(&h, "Rails"), Vec::<String>::new());
    h.state_mut().shares = true;
    h.run_steps(2);
    let rails = [
        "Put it in one row with Load / P",
        "Give V3 a row of its own",
        "Give V1 a row of its own",
    ];
    assert_eq!(shares(&h, "Rails"), rails);
    choose(&mut h, rails[0]);
    assert!(!is_open(&h, "Rails"));
    press(&mut h, "Rails");
    choose(&mut h, rails[2]);
    press(&mut h, "EN");
    assert_eq!(shares(&h, "EN"), Vec::<String>::new());
    h.key_press(Key::Escape);
    h.run_steps(2);
    // Any of the names opens the sheet of the row.
    press(&mut h, "P");
    let load = ["Put it in one row with Rails", "Give P a row of its own"];
    assert_eq!(shares(&h, "Load / P"), load);
    choose(&mut h, load[0]);
    let (rails, load) = (V5, LOAD);
    let joins = |from, onto| RowWay::Share(Join { from, onto });
    let asked = [
        joins(rails, load),
        RowWay::Share(Split(V1)),
        joins(load, rails),
    ];
    assert_eq!(self::asked(&h), asked);
}
