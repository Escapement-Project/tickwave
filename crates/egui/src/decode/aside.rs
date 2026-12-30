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

/// What a citation names: its own words and the channels it is on, with the lane of its analysis and its
/// id where the decode has it.
pub(crate) type Known = (Box<Annotation>, Option<(usize, Id)>);

/// Where that stands in the decode.
#[derive(Clone, Debug)]
pub(crate) enum Stands {
    /// It isn't known yet, and why.
    Waits(Known, String),
    /// There is no such item, and why.
    Missing(Option<Known>, String),
    Is(Known),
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
            Err(why) => return Some(Stands::Missing(None, why)),
        }
    }
    let (cited, id) = r.cited(name)?;
    let known = (Box::new(cited.annotation), cited.analysis.zip(id));
    Some(match cited.look {
        Look::Current => Stands::Is(known),
        Look::Pending => Stands::Waits(known, cited.state),
        Look::Missing => Stands::Missing(Some(known), cited.state),
    })
}

/// Whether `name` can be only a citation, of an item of one of `recipe`'s analyses.
fn cites_item(recipe: &Recipe, name: &str) -> bool {
    let mut parts = name.split('/');
    let analysis = parts.next();
    parts.count() == 2 && recipe.analyses.iter().any(|a| Some(&*a.id) == analysis)
}

/// The row of a decoder that a figure's item is on, over the figure's stretch.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    /// None where it has too many items to keep: it is drawn from `Running::aside`, its counts too.
    pub held: Option<Held>,
    /// Who drives each channel that a decoder of its chain paints, with that decoder's lane.
    pub paints: Vec<(usize, usize, Vec<Driven>)>,
}

/// The row of lane `k` that item `id` is on.
pub(crate) fn row_of(r: &Running, k: usize, id: Id) -> usize {
    let schema = &r.lanes[k].schema;
    schema.kind(id.kind).map_or(schema.lead, |kind| kind.row)
}

impl Row {
    /// That of item `id`, of lane `k`, over `stretch`, which `Running::read_aside` asked for: None until
    /// it is decoded, and else why it won't be.
    pub fn read(
        r: &Running,
        (k, id): (usize, Id),
        stretch: &Range<i64>,
    ) -> Result<Option<Self>, String> {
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
            held: Held::of(r, (k, row_of(r, k, id)), &src, stretch),
            paints,
        }))
    }
}
