//! A recipe decoded over a recording, as a view of it decodes it, and the converter's quiet
//! progress: what the tests of a shaped capture against Save's recording share.

use std::sync::Arc;

use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decode::{HostOptions, Tick};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_import::convert::{Pass, Progress, Step};
use escapement_tickwave_view::{Cache, Recording};

pub struct Quiet;

impl Progress for Quiet {
    fn start(&self, _: Pass<'_>, _: u64) -> Step {
        Arc::new(|_| {})
    }
}

pub fn open(file: Vec<u8>) -> Recording {
    Recording::open(Arc::new(file), Cache::new(64 << 20)).unwrap()
}

/// What a recipe decodes over a recording: its items, each as its `Debug` and its start on the
/// axis, and how many losses of its input each analysis declared.
#[derive(Debug, PartialEq)]
pub struct Decoded {
    pub items: Vec<(String, i64)>,
    pub lost: Vec<u64>,
}

/// `recipe` over `r`, read `window` axis ticks at a time; or why binding was refused, or the pass
/// stopped.
pub fn decode(r: Recording, recipe: &str, window: Tick) -> Result<Decoded, String> {
    let r = Arc::new(r);
    let recipe = Recipe::parse(recipe).unwrap();
    let mut bound = (recipe.bind(&registry(), &r, window, &[], HostOptions::default()))
        .map_err(|e| e.to_string())?;
    let lanes: Vec<_> = bound.analyses.iter().map(|b| (b.id, b.map)).collect();
    for &(id, _) in &lanes {
        bound.host.hand_over(id);
    }
    let mut items = Vec::new();
    loop {
        let more = bound.host.step().map_err(|e| format!("stopped: {e}"))?;
        for &(id, map) in &lanes {
            for item in bound.host.handed(id) {
                items.push((format!("{item:?}"), map.axis_saturating(item.start)));
            }
        }
        if !more {
            break;
        }
    }
    let lost = lanes.iter().map(|&(id, _)| bound.host.lost_total(id));
    Ok(Decoded {
        items,
        lost: lost.collect(),
    })
}
