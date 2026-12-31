//! The names of a simulator's wires: drawn without the scopes that all of the recording's channels
//! share, and whole for a screen reader and in what stands over them.

use egui::Rect;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use super::channel_sheet::Sheeted;
use super::lays::wired;
use super::*;

const WIRES: [&str; 3] = [
    "bench.board.i2c.scl",
    "bench.board.i2c.sda",
    "bench.board.spi.scl",
];

/// The rows of `WIRES`, their names in a column as buttons.
fn simulated() -> Harness<'static, Host> {
    let (mut h, _) = showing(wired(&WIRES, 20, &[100]), ViewState::default(), true);
    let host = h.state_mut();
    (host.trace, host.column) = (None, true);
    host.flags.clear();
    (host.lanes, host.order) = (vec![0, 1, 2], vec![0, 1, 2]);
    host.sheeted = Some(Sheeted::default());
    h.run_steps(3);
    h
}

/// What the column draws at the rows' names, from the top.
fn column(h: &Harness<'_, Host>) -> Vec<String> {
    let l = drawn(h).layout;
    let names = Rect::everything_left_of(l.plot.left());
    let mut rows: Vec<_> = texts(h)
        .into_iter()
        .filter(|(_, at)| names.intersects(*at))
        .collect();
    rows.retain(|(words, _)| words.contains('.'));
    rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    rows.into_iter().map(|(words, _)| words).collect()
}

/// The names that a screen reader has for the rows' buttons.
fn said(h: &Harness<'_, Host>) -> Vec<String> {
    let names = h.query_all_by_role(Role::Button);
    let names = names.filter(|n| n.accesskit_node().data().is_expanded().is_some());
    names.filter_map(|n| n.accesskit_node().label()).collect()
}

#[test]
fn rows_go_without_the_scopes_that_all_share_and_are_said_whole() {
    let mut h = simulated();
    assert_eq!(column(&h), ["i2c.scl", "i2c.sda", "spi.scl"]);
    assert_eq!(said(&h), WIRES);
    // Not by those that show: these two would be scl and sda.
    let host = h.state_mut();
    (host.lanes, host.order) = (vec![0, 1], vec![1, 0]);
    h.run_steps(3);
    assert_eq!(column(&h), ["i2c.sda", "i2c.scl"]);
}

/// The reader's name stays as given, and another channel's isn't shortened to the same.
#[test]
fn a_name_given_stays_and_no_other_reads_the_same() {
    let mut h = simulated();
    h.state_mut().names = vec![(2, "i2c.scl")];
    h.run_steps(3);
    assert_eq!(column(&h), [WIRES[0], "i2c.sda", "i2c.scl"]);
}

#[test]
fn the_sheet_at_a_short_name_has_the_whole_one() {
    let mut h = simulated();
    h.get_by_role_and_label(Role::Button, WIRES[2]).click();
    h.run_steps(3);
    let sheet = sheet_titled(&h, "spi.scl").expect("its sheet");
    sheet.get_by_label(WIRES[2]);
}
