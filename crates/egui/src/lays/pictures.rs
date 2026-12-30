//! Small pictures of channels laid over themselves (`Pictures`): of each that a view has no row of, and
//! of what an entry of a menu lays over itself. A thread folds each as `viewer::fold` folds the
//! view, but from a few occurrences, out of every part of the recording that the view looks at.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use escapement_tickwave_view::format::annotations::overlays::OverlayScale;
use escapement_tickwave_view::format::annotations::persistence::Edge;
use escapement_tickwave_view::overlay;
use escapement_tickwave_view::persistence::{
    Budget, Fold, Given, Grid, Persistence, Progress, RowGrid, shades,
};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{ChannelKind, Error, Recording};

use crate::viewer::{Alone, Viewer, insist, passes, whole};

/// The most occurrences in a picture of a digital channel, and in one of values.
const TURNS: usize = 640;
const VALUED: usize = 64;
/// How many parts of the recording a wire's edges are taken from, and the most read of each.
const PARTS: usize = 16;
const READ: u64 = 1 << 16;

/// Where the occurrences come from.
#[derive(Clone)]
pub(super) enum Taken {
    /// Of a channel, by its place.
    Edge(usize, Edge),
    At(Arc<[i64]>),
}

/// What the pictures are of, by which they are made anew.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pictured {
    /// What each occurrence is of, as a table's text gives it.
    pub at: String,
    pub around: (i64, i64),
    /// The part of the recording they come from.
    pub within: Range<i64>,
    pub channels: Vec<String>,
    /// Pixels across and down.
    pub size: [u32; 2],
}

/// The pictures of one `Pictured`, and the thread that folds them.
#[derive(Default)]
pub(crate) struct Pictures {
    of: Option<Pictured>,
    folding: Option<Alone<(usize, Vec<u8>)>>,
    drawn: BTreeMap<String, TextureHandle>,
}

impl Pictures {
    /// Whether they are of `of` already, or are being made.
    pub(super) fn is_of(&self, of: &Pictured) -> bool {
        self.of.as_ref() == Some(of)
    }

    /// Makes them anew, of `of`: a table for each of its channels, with that alone on it, whose
    /// occurrences are `taken`.
    pub(super) fn make(
        &mut self,
        viewer: &Viewer,
        of: Pictured,
        tables: Vec<Persistence>,
        taken: Taken,
    ) {
        let (within, size) = (of.within.clone(), of.size);
        self.folding = Some(viewer.alone(move |rec, cancel, give| {
            let at = match &taken {
                Taken::Edge(c, edge) => {
                    insist(cancel, &|_| {}, || edges(rec, (*c, *edge), &within, cancel))
                }
                Taken::At(at) => Ok(spread(at.iter().copied().filter(|t| within.contains(t)))),
            };
            let Ok(at) = at else { return };
            for (k, table) in tables.iter().enumerate() {
                match insist(cancel, &|_| {}, || fold(rec, table, size, &at, cancel)) {
                    Ok(Some(shades)) => give((k, shades)),
                    Err(Error::Cancelled) => return,
                    _ => {}
                }
            }
        }));
        if (self.of.as_ref()).is_some_and(|was| was.at != of.at || was.size != of.size) {
            self.drawn.clear();
        }
        self.of = Some(of);
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.drawn.len()
    }

    /// Takes in those made since the last frame, and gives them all by their channels.
    pub(super) fn drawn(&mut self, ctx: &Context) -> &BTreeMap<String, TextureHandle> {
        if let (Some(folding), Some(of)) = (&self.folding, &self.of) {
            let (parts, ended) = folding.take();
            for (k, shades) in parts {
                let pixels = shades.into_iter().map(Color32::from_white_alpha).collect();
                let image = ColorImage::new(of.size.map(|n| n as usize), pixels);
                let name = format!("tickwave {} laid small", of.channels[k]);
                let texture = ctx.load_texture(name, image, TextureOptions::NEAREST);
                self.drawn.insert(of.channels[k].clone(), texture);
            }
            if ended {
                self.folding = None;
            }
        }
        &self.drawn
    }
}

/// `TURNS` of `all` at most, evenly.
fn spread(all: impl IntoIterator<Item = i64>) -> Vec<i64> {
    let all: Vec<i64> = all.into_iter().collect();
    let every = all.len().div_ceil(TURNS).max(1);
    all.into_iter().step_by(every).collect()
}

/// Edges of a channel from every part of `within`, in order.
fn edges(
    rec: &Recording,
    (c, edge): (usize, Edge),
    within: &Range<i64>,
    cancel: &AtomicBool,
) -> Result<Vec<i64>, Error> {
    let (start, end) = (within.start.max(0), within.end.min(rec.length()));
    let part = |k: usize| start + (((end - start) as i128 * k as i128) / PARTS as i128) as i64;
    let mut all = Vec::new();
    for k in 0..PARTS {
        match some_edges(rec, (c, edge), part(k)..part(k + 1), cancel) {
            Ok(some) => all.extend(some),
            Err(why) if passes(&why) || matches!(why, Error::Cancelled) => return Err(why),
            // What can't be read has none.
            Err(_) => {}
        }
    }
    Ok(all)
}

/// The first edges of a channel in `part`.
fn some_edges(
    rec: &Recording,
    (c, edge): (usize, Edge),
    part: Range<i64>,
    cancel: &AtomicBool,
) -> Result<Vec<i64>, Error> {
    let Range { start, mut end } = part;
    loop {
        let n = rec.edge_count(c, start, end, cancel)?;
        if n <= READ {
            break;
        }
        end = start + (((end - start) as i128 * i128::from(READ)) / i128::from(2 * n)) as i64;
    }
    let mut some = Vec::new();
    for t in rec.edges(c, start, end, cancel)?.1 {
        if some.len() == TURNS / PARTS {
            break;
        }
        // Each asked for by itself, as a gap may lie between two.
        let ours = match edge {
            Edge::Rise | Edge::Fall => rec.edges(c, t, t + 1, cancel)?.0 == (edge == Edge::Fall),
            _ => true,
        };
        if ours {
            some.push(t);
        }
    }
    Ok(some)
}

/// The shades of `table`'s channel around each of `at`; None where it can't be folded.
fn fold(
    rec: &Recording,
    table: &Persistence,
    [columns, height]: [u32; 2],
    at: &[i64],
    cancel: &AtomicBool,
) -> Result<Option<Vec<u8>>, Error> {
    let Some(c) = table.traces().first().map(|t| t.channel()) else {
        return Ok(None);
    };
    let digital = matches!(rec.channels()[c].kind, ChannelKind::Digital);
    let (values, every) = match digital {
        true => (vec![], 1),
        false => {
            let raw = whole(rec, c, cancel)?;
            let own = overlay::wholes(OverlayScale::Own, &[raw], &[None]);
            let range = own[0].map(|w| ValueRange { lo: w.lo, hi: w.hi });
            (vec![range], at.len().div_ceil(VALUED).max(1))
        }
    };
    let row = RowGrid::new(0, height, values);
    let mut fold = Fold::new(table, Grid::new(table.around(), columns, vec![row]))?;
    let mut given = Given::default();
    given.occurrences = vec![(0, at.iter().copied().step_by(every).collect())];
    (given.through, given.done) = (i64::MAX, true);
    fold.give(given);
    loop {
        match fold.step(rec, Budget::occurrences(TURNS as u64), cancel)? {
            Progress::Complete => break,
            Progress::Waiting => return Ok(None),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let of = fold.folded(0);
    shades(fold.counts(0), of, columns as usize, &[], &mut out);
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use escapement_tickwave_format::header::{
        Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
    };
    use escapement_tickwave_format::model::Ratio;
    use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};
    use escapement_tickwave_view::Cache;

    use super::*;

    /// C, which rises at 10 and every 20 after and falls 5 after each, 100,000 times, and D, which
    /// rises once, near the end.
    fn recording() -> Recording {
        let timebase = Ratio::integer(1_000_000).unwrap();
        let wire = |name: &str| DeclaredChannel::new(name.into(), DeclaredKind::digital(false));
        let source = SourceHeader::new(SourceFormat::Other("t".into()), timebase);
        let channels = vec![wire("C"), wire("D")];
        let declared = Declaration::new(timebase, channels, vec![source]);
        let mut w = Writer::new(declared, WriteOptions::default()).unwrap();
        for k in 0..100_000 {
            w.edge(0, 10 + 20 * k).unwrap();
            w.edge(0, 15 + 20 * k).unwrap();
        }
        w.edge(1, 1_999_000).unwrap();
        let mut file = w.take_output();
        let end = 2_000_000;
        file.extend(w.finish(end, &[end; 2], Finish::default()).unwrap().tail);
        Recording::open(Arc::new(file), Cache::new(1 << 20)).unwrap()
    }

    /// A few of the edges asked for, from every part of what is looked at, and a lone one.
    #[test]
    fn a_picture_is_of_edges_from_every_part() {
        let rec = recording();
        let never = AtomicBool::new(false);
        let all = 0..i64::MAX;
        let edges = |of, within: &Range<i64>| edges(&rec, of, within, &never).unwrap();
        let rises = edges((0, Edge::Rise), &all);
        assert_eq!(rises.len(), TURNS);
        assert!(rises.is_sorted() && rises.iter().all(|t| t % 20 == 10));
        assert!((1_875_000..1_880_000).contains(rises.last().unwrap()));
        let falls = edges((0, Edge::Fall), &(500..700));
        assert_eq!(falls, Vec::from_iter((515..700).step_by(20)));
        assert_eq!(edges((1, Edge::Rise), &all), [1_999_000]);
        assert!(edges((1, Edge::Fall), &all).is_empty());
    }
}
