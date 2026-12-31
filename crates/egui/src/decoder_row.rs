//! What can be done with a decoder's rows, for the sheet at its name and a host's menu.

use escapement_tickwave_words::tr;

use crate::channel_sheet::{RowEntry, RowWay, hides, placed};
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
        let set = RowEntry::new(Mark::Sliders, tr!("Settings…"), RowWay::Settings);
        let open = self.open.map(|open| {
            let words = match open {
                true => tr!("Fold into one row"),
                false => tr!("Show its wires and rows"),
            };
            RowEntry::new(Mark::Down, words, RowWay::Open(!open))
        });
        let list = self.listed.map(|listed| {
            let words = match listed {
                true => tr!("Shut its list"),
                false => tr!("List what it found"),
            };
            RowEntry::new(Mark::Text, words, RowWay::List(!listed))
        });
        vec![
            [Some(set), open, list].into_iter().flatten().collect(),
            lasts(&self.name, self.place.as_ref(), true),
        ]
    }
}

/// What can be done with the rows of the decoder `name`, which stand at `place`, from its sheet: hidden
/// too where the host `can_hide` them.
pub(crate) fn lasts<'r>(name: &str, place: Option<&Place>, can_hide: bool) -> Vec<RowEntry<'r>> {
    let says = tr!("Take off {name}, and every decoder that reads it", name);
    let off = RowEntry {
        says: Some(says.into()),
        ..RowEntry::new(Mark::Bin, tr!("Take it off"), RowWay::TakeOut)
    };
    let hide = can_hide.then(hides);
    placed(place).chain(hide).chain([off]).collect()
}
