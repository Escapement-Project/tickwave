//! The decode record that a saved recording carries, so that it opens with its decoding done.

use std::sync::Arc;

use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_decode::record::{Options, Reading, WriteError, write_reporting};
use escapement_tickwave_decode::{HostOptions, Tick};
use escapement_tickwave_view::Recording;
use escapement_tickwave_view::format::decode_record::{Expect, Opened, Place, head_length};
use escapement_tickwave_view::format::record::{CHECK_LEN, PAYLOAD_AT};

/// A decode record, framing included, and whether it was written just now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub record: Vec<u8>,
    pub made: bool,
}

/// The decode record of `recipe` over `recording`, through `registry`'s decoders: the first of `had`,
/// those written before, that a reader would take all of, and else one written now, for which the
/// recording is decoded from end to end. `reached` hears how far that is on the recording's axis: 0 as
/// it begins, and then now and then.
pub fn record(
    recording: &Arc<Recording>,
    recipe: &Recipe,
    registry: &Registry,
    had: impl IntoIterator<Item = Vec<u8>>,
    reached: &mut dyn FnMut(Tick),
) -> Result<Kept, WriteError> {
    let mut had = had.into_iter();
    if let Some(record) = had.find(|record| current(record, recording, recipe, registry)) {
        return Ok(Kept {
            record,
            made: false,
        });
    }
    reached(0);
    let written = write_reporting(recording, recipe, registry, Options::default(), reached)?;
    Ok(Kept {
        record: written.record,
        made: true,
    })
}

/// Whether a reader of `recording` takes all of `record` for `recipe`.
fn current(
    record: &[u8],
    recording: &Arc<Recording>,
    recipe: &Recipe,
    registry: &Registry,
) -> bool {
    let opened = || {
        let payload = record.get(PAYLOAD_AT..record.len().checked_sub(CHECK_LEN)?)?;
        let head = head_length(payload)?;
        let place = Place::new(0, record.len() as u64, head);
        let id = *recording.content_id()?.as_bytes();
        let expect = Expect::new(id, recording.length());
        Opened::open(record.get(..head as usize)?, place, &expect).ok()
    };
    let bound = recipe.bind(registry, recording, &[], HostOptions::default());
    match (opened(), bound) {
        (Some(opened), Ok(bound)) => {
            let reading = Reading::new(opened, &bound.host, recipe);
            reading.stale(recipe).is_none()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_decoders::recipe::registry;
    use escapement_tickwave_view::Cache;

    use super::*;

    const FILE: &[u8] = include_bytes!("../../../web/fixtures/identify-swd.tickwave");

    fn recipe(id: &str) -> Recipe {
        let inputs = "inputs = { SWCLK = \"SWCLK\", SWDIO = \"SWDIO\" }";
        let table =
            format!("[[decode]]\nid = \"{id}\"\ndecoder = \"swd\"\nversion = 1\n{inputs}\n");
        Recipe::parse(&table).unwrap()
    }

    /// The first that still holds is taken as it is. Where none does, the recording is decoded, which
    /// `reached` hears of.
    #[test]
    fn a_record_is_written_only_where_none_of_those_had_still_holds() {
        let recording = Recording::open(Arc::new(FILE.to_vec()), Cache::new(1 << 24)).unwrap();
        let (recording, registry) = (Arc::new(recording), registry());
        let keep = |recipe: &Recipe, had: Vec<Vec<u8>>| {
            let mut heard = Vec::new();
            let mut reached = |at| heard.push(at);
            let kept = record(&recording, recipe, &registry, had, &mut reached).unwrap();
            assert_eq!(heard.first(), kept.made.then_some(&0));
            kept
        };
        let [wire, link] = ["wire", "link"].map(recipe);
        let own = keep(&wire, vec![]);
        assert!(own.made);
        let other = keep(&link, vec![own.record.clone()]);
        assert!(other.made && other.record != own.record);

        let cut = own.record[..own.record.len() - 1].to_vec();
        let mut changed = own.record.clone();
        changed[60] ^= 1;
        let broken = [
            vec![],
            own.record[..40].to_vec(),
            cut,
            changed,
            other.record.clone(),
        ];
        assert_eq!(keep(&wire, broken.to_vec()), own);
        let again = keep(
            &wire,
            broken.into_iter().chain([own.record.clone()]).collect(),
        );
        assert_eq!((again.made, again.record), (false, own.record));
    }
}
