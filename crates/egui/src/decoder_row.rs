//! What can be done with a decoder's rows, for the sheet at its name and a host's menu.

use crate::channel_sheet::{RowEntry, RowWay, placed};
use crate::graph::Place;
use crate::icons::Mark;

/// A decoder's rows as its sheet and a host's menu have them (`Decode::decoder_row`).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DecoderRow {
    /// Its analysis's id.
    pub id: String,
    pub name: String,
    /// Whether its wires and its other rows show; None where it has none, or they have to show.
    pub open: Option<bool>,
    /// Whether the list of what it found is open, which is the host's to say; None for no list.
    pub listed: Option<bool>,
    /// Where they stand among the others; None where the host doesn't move them.
    pub place: Option<Place>,
}

impl DecoderRow {
    /// What can be done with it, in the order a menu has them; the last group is its sheet's.
    pub fn entries(&self) -> Vec<Vec<RowEntry<'_>>> {
        let set = RowEntry::new(Mark::Sliders, "Settings…", RowWay::Settings);
        let open = self.open.map(|open| {
            let words = match open {
                true => "Fold into one row",
                false => "Show its wires and rows",
            };
            RowEntry::new(Mark::Down, words, RowWay::Open(!open))
        });
        let list = self.listed.map(|listed| {
            let words = match listed {
                true => "Shut its list",
                false => "List what it found",
            };
            RowEntry::new(Mark::Text, words, RowWay::List(!listed))
        });
        vec![
            [Some(set), open, list].into_iter().flatten().collect(),
            lasts(&self.name, self.place.as_ref()),
        ]
    }
}

/// What can be done with the rows of the decoder `name`, which stand at `place`, from its sheet.
pub(crate) fn lasts<'r>(name: &str, place: Option<&Place>) -> Vec<RowEntry<'r>> {
    let says = format!("Take off {name}, and every decoder that reads it");
    let off = RowEntry {
        says: Some(says.into()),
        ..RowEntry::new(Mark::Bin, "Take it off", RowWay::TakeOut)
    };
    placed(place).chain([off]).collect()
}
