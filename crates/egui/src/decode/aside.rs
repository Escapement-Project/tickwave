//! What an article's figures have of the decode: the item that each cites, as it stands, and its row
//! over a stretch of its own, decoded aside from the view's window.

use std::ops::Range;

use escapement_tickwave_decode::Id;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_present::driver_paint;
use escapement_tickwave_view::format::annotations::Annotation;
use escapement_tickwave_view::roles::Driven;

use super::about::Held;
use super::{Look, Running};

/// Where what a citation names stands in the decode.
#[derive(Clone, Debug)]
pub(crate) enum Stands {
    /// It isn't known yet, and why.
    Waits(String),
    /// There is no such item, and why.
    Missing(String),
    /// Resolved, with the lane of its analysis.
    Item(Box<Annotation>, usize, Id),
}

/// Where the item or the alias `name` stands in `r`, which decodes by `recipe`. An item cited for the
/// first time is asked for, and `asked` set: the worker then has more to do. None where it is neither
/// an alias nor an item of an analysis.
pub(crate) fn stands(
    r: &mut Running,
    recipe: &Recipe,
    name: &str,
    asked: &mut bool,
) -> Option<Stands> {
    if r.cited(name).is_none() {
        if !cites_item(recipe, name) {
            return None;
        }
        match r.request_item(name) {
            Ok(new) => *asked |= new,
            Err(why) => return Some(Stands::Missing(why)),
        }
    }
    let (cited, id) = r.cited(name)?;
    Some(match (cited.look, cited.analysis, id) {
        (Look::Current, Some(k), Some(id)) => Stands::Item(Box::new(cited.annotation), k, id),
        (Look::Missing, ..) => Stands::Missing(cited.state),
        _ => Stands::Waits(cited.state),
    })
}

/// Whether `name` can be only a citation, of an item of one of `recipe`'s analyses.
fn cites_item(recipe: &Recipe, name: &str) -> bool {
    let mut parts = name.split('/');
    let analysis = parts.next();
    parts.count() == 2 && recipe.analyses.iter().any(|a| Some(&*a.id) == analysis)
}

/// The row of one analysis over a figure's stretch.
#[derive(Clone, Debug)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "an article's figure, which comes next, draws it")
)]
pub(crate) struct Row {
    /// None where it has too many items to keep: it is drawn from `Running::aside`, its counts too.
    pub held: Option<Held>,
    /// Who drives each channel that a decoder of its chain paints, with that decoder's lane.
    pub paints: Vec<(usize, usize, Vec<Driven>)>,
}

impl Row {
    /// Lane `k` over `stretch`, which `Running::read_aside` asked for: None until it is decoded, and
    /// else why it won't be.
    pub fn read(r: &Running, k: usize, stretch: &Range<i64>) -> Result<Option<Self>, String> {
        let Some(src) = r.aside(k, stretch)? else {
            return Ok(None);
        };
        let mut paints = Vec::new();
        for (name, by) in r.painted() {
            if r.lanes[by].root != r.lanes[k].root {
                continue;
            }
            let (Some(c), Ok(Some(src))) = (r.recording.channel(&name), r.aside(by, stretch))
            else {
                continue;
            };
            let (lane, whole) = (&r.lanes[by], f32::INFINITY);
            let (items, density) = (src.items, src.density);
            let paint = driver_paint(&lane.schema, items, density, &lane.map, stretch, whole);
            paints.push((c, by, paint));
        }
        Ok(Some(Self {
            held: Held::of(r, k, &src, stretch),
            paints,
        }))
    }
}
