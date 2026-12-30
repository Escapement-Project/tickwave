//! Decoders without rows (`DecodeState::hide`): what shows in their place, that they go on decoding,
//! and what gives them their rows back.

use super::*;
use crate::tests::{form_open, right_click};

/// Three decoders on one wire, each on the one before, and another on the first.
const STACK: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adiv5"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "mem-ap"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adiv5" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

fn hide(h: &mut Harness<'_, Arranged>, ids: &[&str]) {
    let ids = ids.iter().map(|id| id.to_string()).collect();
    h.state_mut().decoded.hide(ids);
    h.run_steps(2);
}

/// The names of the rows with their insets, but for the keys of who drives a wire.
fn insets(h: &Harness<'_, Arranged>) -> Vec<(String, f32)> {
    let named = (column(h).into_iter()).map(|(_, row)| (row[0].0.clone(), row[0].1.left()));
    named.filter(|(name, _)| name != "probe").collect()
}

/// Only its own rows go: its wires stand as the channels they are, what it found goes on being found
/// and read under the pointer's tick by nothing else, and shown again it stands as it did, open.
#[test]
fn a_hidden_decoders_wires_stand_as_channels_while_it_goes_on_decoding() {
    let mut h = arranged(SWD_TABLE);
    h.state_mut().decoded.unfold("swd", true);
    h.run_steps(2);
    let (open, at) = (names(&h), first_write(&h).start as f64 + 10.0);
    let on_item = over(&h, at);
    let found = |h: &Harness<'_, Arranged>| (decoded(h), super::super::counted(&h.state().decode));
    let before = found(&h);
    hide(&mut h, &["swd"]);
    let without: Vec<String> = insets(&h).into_iter().map(|(name, _)| name).collect();
    assert_eq!(without, ["SWCLK", "SWDIO", "CLK2", "DIO2"]);
    assert_eq!(found(&h), before);
    let v = h.state();
    assert!(v.decode.decoder_row(&v.decoded, "swd").is_none());
    right_click(&mut h, on_item);
    let v = h.state_mut();
    assert_eq!(v.decoded.take_row_menu(), None);
    assert_eq!(v.decoded.take_menu(), None);
    assert_ne!(v.shown.as_ref().unwrap().menu_row, None, "a channel's");
    hide(&mut h, &["no such decoder"]);
    assert_eq!(names(&h), open);
}

/// One stacked on a hidden one stands on what that did, a line leading to it from there, and says what
/// it reads all the same; and the wires a hidden one shares keep their rows over the last one left.
#[test]
fn what_reads_a_hidden_decoder_stands_on_what_that_did() {
    let mut h = arranged(STACK);
    let all = insets(&h);
    let inset = |name: &str| all.iter().find(|(n, _)| n == name).unwrap().1;
    hide(&mut h, &["adiv5"]);
    let rest = insets(&h);
    let named: Vec<&str> = rest.iter().map(|(name, _)| name.as_str()).collect();
    let decoders = ["SWD", "MEM-AP", "SWD sessions"];
    assert_eq!(named[..2], ["SWCLK", "SWDIO"]);
    assert_eq!(named[2..5], decoders);
    assert_eq!(rest[3].1, inset("ADIv5"));
    assert_eq!(said(&h, "MEM-AP"), ["on ADIv5"]);
    let ends = |h: &Harness<'_, Arranged>| -> Vec<f32> {
        let across = tree_lines(h).into_iter().filter(|[a, b]| a.y == b.y);
        across.map(|[_, b]| b.y).collect()
    };
    let middle = |h: &Harness<'_, Arranged>, name: &str| {
        let rows = column(h);
        rows.iter().find(|(_, row)| row[0].0 == name).unwrap().0
    };
    assert_eq!(ends(&h)[1..], decoders.map(|name| middle(&h, name)));
    hide(&mut h, &[]);
    let last = tree_lines(&h).into_iter().rfind(|[a, b]| a.x == b.x);
    let from = last.unwrap()[0].y;
    assert!(
        middle(&h, "SWD") < from && from < middle(&h, "ADIv5"),
        "past the stack on the other one"
    );

    hide(&mut h, &["swd", "adiv5", "sessions"]);
    let rest = insets(&h);
    assert_eq!(rest[2], ("MEM-AP".to_owned(), inset("SWD")));
    assert_eq!(rest[1], ("SWDIO".to_owned(), inset("SWDIO")));
    assert_eq!(ends(&h)[1..], [middle(&h, "MEM-AP")]);
}

/// The reader hides it by its form, which shuts; a host that has no list to bring it back from offers
/// no such thing there.
#[test]
fn a_decoders_sheet_hides_its_rows() {
    let mut h = arranged(SWD_TABLE);
    open_form(&mut h, "SWD");
    assert!(h.query_by_label("Hide it").is_none());
    h.state_mut().places = true;
    h.run_steps(SHEET_STEPS);
    let (hide, off) = (h.get_by_label("Hide it"), h.get_by_label("Take it off"));
    assert!(hide.rect().bottom() <= off.rect().top());
    hide.click();
    h.run_steps(SHEET_STEPS);
    assert!(!form_open(&h));
    assert_eq!(h.state().decoded.hidden(), ["swd"]);
    assert!(!names(&h).contains(&"SWD".to_owned()));
}

/// One taken off isn't hidden any more, nor is one put on under an id that was; what else changes
/// leaves both as they are.
#[test]
fn a_decoder_put_on_has_its_rows() {
    use crate::decode::Change;
    let mut h = arranged(STACK);
    hide(&mut h, &["mem-ap", "swd", "gone"]);
    let change = |h: &mut Harness<'_, Arranged>, change| {
        h.state_mut().decoded.decoders.change = Some(change);
        still(h);
        h.state().decoded.hidden().to_vec()
    };
    let mut table = h.state().decode.recipe().analyses[2].clone();
    let renamed = change(&mut h, Change::Name(2, Some("Memory".into())));
    assert_eq!(renamed, ["mem-ap", "swd", "gone"]);
    assert_eq!(change(&mut h, Change::Remove(2)), ["swd", "gone"]);
    table.id = "gone".into();
    let added = Recipe {
        analyses: vec![table],
    };
    assert_eq!(change(&mut h, Change::Add(added)), ["swd"]);
    assert!(names(&h).contains(&"MEM-AP".to_owned()));
}
