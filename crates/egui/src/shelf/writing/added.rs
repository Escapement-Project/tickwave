//! Who drives a note's wires, where none of the roles there are does: one more that the reader adds with
//! the note, by its name and a look (`present::new_role`).

use escapement_tickwave_present::new_role::{NewLook, looks};
use escapement_tickwave_view::format::annotations::{Colour, Role};
use escapement_tickwave_words::tr;

/// A role that goes into the file with the note it paints. Its host names it.
#[derive(Clone, Debug, PartialEq)]
pub struct AddedRole {
    pub label: String,
    pub colour: Colour,
    /// (dash, gap) pairs in line widths; None for a solid line.
    pub dash: Option<Vec<f64>>,
}

pub(in crate::shelf) struct Adding {
    /// What the roles there are called.
    there: Vec<String>,
    looks: Vec<NewLook>,
    pub on: bool,
    pub label: String,
    pub look: usize,
    pub wrong: Option<String>,
}

impl Adding {
    pub fn beside(roles: &[Role]) -> Self {
        Self {
            there: roles.iter().map(|r| r.label.clone()).collect(),
            looks: looks(roles),
            on: false,
            label: String::new(),
            look: 0,
            wrong: None,
        }
    }

    pub fn looks(&self) -> &[NewLook] {
        &self.looks
    }

    /// It as the reader has it so far; None where they add none.
    pub fn role(&self) -> Option<AddedRole> {
        let look = self.on.then(|| &self.looks[self.look])?;
        Some(AddedRole {
            label: self.label.trim().to_owned(),
            colour: look.colour.clone(),
            dash: look.dash.clone(),
        })
    }

    /// Whether one that the reader adds can't be as it is, which it then says.
    pub fn unready(&mut self) -> bool {
        if !self.on {
            return false;
        }
        let label = self.label.trim().to_lowercase();
        let there = self.there.iter().find(|of| of.to_lowercase() == label);
        self.wrong = match there {
            Some(there) => Some(tr!("{name} is there already", name = there)),
            None => label.is_empty().then(|| tr!("Say who it is").to_owned()),
        };
        self.wrong.is_some()
    }
}
