//! Zips unzipped on a worker, before their files are taken as a set's.

use escapement_tickwave_desktop::Pending;

use crate::source::Item;

/// Zips being unzipped, `names` theirs, before their files are taken with the rest of a set, or
/// added to a merge where `adding`: a Saleae export among them is named after `folder`.
pub struct Unzipping {
    pub names: String,
    pub folder: Option<String>,
    pub adding: bool,
    pub result: Pending<Result<Vec<Item>, String>>,
}
