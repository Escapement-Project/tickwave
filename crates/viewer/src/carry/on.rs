//! What is on a recording as the reader has it, saved or not, for the merge that takes it in.

use std::sync::Arc;

use escapement_tickwave_import::merge::Files;

use super::Opens;
use crate::annotation_bundle::{footer, whole};
use crate::sidecar::Sidecar;
use crate::source::Source;

#[derive(Clone, Default, PartialEq)]
pub struct On {
    /// None for the one the recording bundles.
    pub sidecar: Option<Arc<Sidecar>>,
    /// The decoders hidden and the persistence views, each where it's another than the sidecar says.
    pub opens: Opens,
}

impl On {
    /// The files of its sidecar with all of that in it, for the recording `source` holds. None where
    /// that is as the recording bundles it.
    pub fn files(&self, source: &Source) -> Result<Option<Files>, String> {
        if self.opens == Opens::default() {
            let own = self.sidecar.as_ref();
            return Ok(own.map(|s| s.bundle_files(s.hand.clone())));
        }
        let bytes = source.bytes().map_err(|e| e.to_string())?;
        let footer = footer(&*bytes).map_err(|e| e.to_string())?;
        let sidecar = match &self.sidecar {
            Some(own) => (**own).clone(),
            None => {
                let files = whole(&*bytes, &footer).map_err(|e| e.to_string())?;
                Sidecar::bundled_or_new(files, &source.path(), &footer.header)?
            }
        };
        let hand = match self.opens.hidden {
            Some(_) => self.opens.kept_in(&sidecar.hand, &footer.header)?.0,
            None => sidecar.hand.clone(),
        };
        let laid = (self.opens).laid_in(&hand, &sidecar.included(), &footer.header)?;
        Ok(Some(sidecar.bundle_files(laid.0)))
    }
}
