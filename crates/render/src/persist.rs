//! A persistence view drawn (ANNOTATIONS.md, "Persistence"): a table's fold of its anchors'
//! occurrences, each trace's counts shaded on the log of their share, in its colour. The rows are a
//! view's: each digital trace in a row of its own, the others in one named as an overlaid row, and
//! each trace's colour and dash by its place in its row, as an overlaid trace's, the dash cutting
//! its shade along x. Over the rows a line for each anchor says what it counted; under them the
//! time axis runs from the anchor. The fold runs to its end before anything is drawn, a decode's
//! walk feeding it where the table needs decoded items.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use escapement_tickwave_present::decoding::persist::Feed;
use escapement_tickwave_view::format::annotations::OverlayScale;
use escapement_tickwave_view::overlay;
use escapement_tickwave_view::persistence::{
    Anchor, Budget, Fold, Grid, Persistence, Progress, Row, RowGrid, SpanOf, anchor_rule,
    annotation_given, key_words, named_span, places, rows, shades, unavailable_words,
    unreadable_words,
};
use escapement_tickwave_view::roles::Dash;
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{ChannelInfo, ChannelKind, Recording};

use crate::decoded::Decode;
use crate::plot::{self, LABEL_PX, LEVEL_INSET, LINE_WEIGHT, Layout, View, layout};
use crate::scene::{self, Item, OverlaidColour, Paint, Scene, Trace};
use crate::text::{Face, Text, fit_name};
use crate::{Ask, Error, analog, info, overlaid, resolution, tokens};

/// Occurrences a fold step takes at most, between reports of its progress.
const STEP: u64 = 1 << 16;
/// A line of the key over the rows, in CSS px.
const KEY_LINE: f64 = LABEL_PX + 3.0;
/// A key's swatch's height, and the room after it, in CSS px.
const SWATCH_HEIGHT: f64 = 8.0;
const SWATCH_GAP: f64 = 4.0;

/// The rows of a table as the render lays them out: each digital trace's, and the analog row's
/// traces each with its range, where the table has any.
enum Laid {
    Digital(usize),
    Analog {
        traces: Vec<usize>,
        ranges: Vec<Option<analog::Values>>,
    },
}

/// `p` folded over `ask`'s width and scale, laid out as a view lays out its rows. `decode` feeds
/// its decoded anchors and paint; `progress` is told each anchor's occurrences folded, under its
/// place among `p.anchors()`, and how many there are, 0 until that is known.
pub(crate) fn scene(
    rec: &Arc<Recording>,
    ask: &Ask,
    p: &Persistence,
    decode: Option<Decode>,
    cancel: &AtomicBool,
    progress: &dyn Fn(usize, u64, u64),
) -> Result<Scene, Error> {
    if !cfg!(feature = "png") {
        return Err(Error::Persistence(crate::NO_PNG.into()));
    }
    let s = ask.scale.max(0.25);
    let width = ask.width;
    let infos = &named(rec, ask)[..];
    let text = Text::default();
    let laid = lay(rec, p, infos, cancel)?;
    let places = places(p, |c| {
        matches!(infos.get(c).map(|i| &i.kind), Some(ChannelKind::Digital))
    });
    let place = |k: usize| places[k];
    let looks: Vec<analog::Look> = (p.traces().iter().enumerate())
        .map(|(k, t)| analog::Look {
            paint: Paint::Overlaid(k),
            dash: match overlay::dash(t.dash(), place(k), tokens::pattern) {
                Dash::Pattern(d) => Some(d),
                _ => None,
            },
        })
        .collect();
    let colours: Vec<OverlaidColour> = (p.traces().iter().enumerate())
        .map(|(k, t)| OverlaidColour {
            series: t.series().map(str::to_owned),
            own: t.colour().cloned(),
            place: place(k),
        })
        .collect();
    let shared = p.scale() != Some(OverlayScale::Own);
    let label = analog_label(p, &laid, infos)?;
    let mut gutter: f64 = 0.0;
    for row in &laid {
        gutter = gutter.max(match row {
            Laid::Digital(k) => {
                let name = &info(infos, p.traces()[*k].channel())?.name;
                f64::from(text.width(Face::Text500, LABEL_PX as f32, name))
            }
            Laid::Analog { traces, ranges } => {
                let keys = keys(p, traces, ranges, &looks, infos)?;
                let marks = |_: &analog::Values, unit: &str| analog::widest(&text, unit);
                overlaid::gutter(&text, &label, &keys, shared, &marks)
            }
        });
    }
    let unavailable: Vec<&str> = (p.traces().iter())
        .filter_map(|t| infos.get(t.channel()))
        .filter(|c| matches!(c.kind, ChannelKind::Unavailable))
        .map(|c| c.name.as_str())
        .collect();
    let lines = usize::from(ask.says.is_some()) + p.anchors().len() + unavailable.len();
    let sizes: Vec<(f64, f64)> = (laid.iter().enumerate())
        .map(|(k, row)| match row {
            Laid::Digital(_) => (0.0, plot::ROW),
            Laid::Analog { traces, .. } => {
                let above = if k > 0 { analog::ABOVE } else { 0.0 };
                let least = overlaid::least(traces.len(), shared);
                (above, analog::ROW.max(least))
            }
        })
        .collect();
    let l = layout(width, gutter, lines as f64 * KEY_LINE + 4.0, &sizes);
    let columns = ((l.right - l.left) * s).round().max(1.0) as u32;
    let grids: Vec<RowGrid> = (laid.iter().zip(&l.rows))
        .map(|(row, &(top, height))| match row {
            Laid::Digital(_) => {
                let high = ((top + LEVEL_INSET) * s).round();
                let low = ((top + height - LEVEL_INSET) * s).round();
                RowGrid::new(high as u32, (low - high) as u32 + 1, vec![])
            }
            Laid::Analog { ranges, .. } => {
                let y0 = ((top + analog::INSET) * s).round();
                let y1 = ((top + height - analog::INSET) * s).round();
                let values = (ranges.iter())
                    .map(|r| r.map(|r| ValueRange { lo: r.lo, hi: r.hi }))
                    .collect();
                RowGrid::new(y0 as u32, (y1 - y0).max(1.0) as u32, values)
            }
        })
        .collect();
    let grid = Grid::new(p.around(), columns, grids.clone());
    let (fold, failed) = folded(rec, p, grid, decode, cancel, progress)?;

    let mut items = scene::ground(ask.background, width * s, l.height * s);
    let of = (&**rec, p, infos);
    let words = key_lines(
        of,
        (&fold, failed.as_deref()),
        ask.says.as_deref(),
        &unavailable,
    )?;
    key(&text, &l, &words, &looks, s, &mut items);
    for (row, &rect) in laid.iter().zip(&l.rows) {
        match row {
            Laid::Digital(k) => {
                let name = &info(infos, p.traces()[*k].channel())?.name;
                plot::name(&text, &l, rect, name, s, &mut items);
            }
            Laid::Analog { traces, ranges } => {
                let keys = keys(p, traces, ranges, &looks, infos)?;
                overlaid::names(&text, &l, rect, &label, &keys, shared, s, &mut items);
            }
        }
    }
    let left = (l.left * s).round();
    for (k, t) in p.traces().iter().enumerate() {
        let Some(r) = laid.iter().position(|row| row.place(k).is_some()) else {
            continue;
        };
        let folded = fold.folded(t.anchor());
        let dash = in_pixels(looks[k].dash.as_deref(), s);
        let mut alpha = Vec::new();
        shades(fold.counts(k), folded, columns as usize, &dash, &mut alpha);
        if alpha.iter().all(|&a| a == 0) {
            continue;
        }
        items.push(Item::Shade {
            left,
            top: f64::from(grids[r].top),
            width: columns,
            height: grids[r].height,
            alpha,
            paint: Paint::Overlaid(k),
        });
    }
    let around = p.around();
    let rule = anchor_rule(around.start as f64, around.end as f64, l.left, l.right);
    if let (Some(x), Some(&(top, _))) = (rule, l.rows.first()) {
        items.push(Item::Path {
            runs: vec![vec![(x * s, top * s), (x * s, l.axis_top * s)]],
            width: s,
            paint: Paint::Role("rule"),
            dash: None,
        });
    }
    let v = View {
        layout: &l,
        window: &around,
    };
    plot::axis(&text, &v, rec.timebase(), &[], s, &mut items);
    let stored = (rec.stored_view().ok().flatten()).and_then(|v| v.colour);
    Ok(Scene {
        width,
        height: l.height,
        scale: s,
        paper: ask.paper,
        background: ask.background,
        items,
        trace: Trace {
            series: ask.series.clone(),
            stored: stored.map(|c| (c.day, c.night)),
        },
        overlaid: colours,
        roles: vec![],
        drawn: text.drawn(),
    })
}

impl Laid {
    /// Trace `trace`'s place in the row, where the row holds it.
    fn place(&self, trace: usize) -> Option<usize> {
        match self {
            Laid::Digital(k) => (*k == trace).then_some(0),
            Laid::Analog { traces, .. } => traces.iter().position(|&k| k == trace),
        }
    }
}

fn is_unavailable(infos: &[ChannelInfo], c: usize) -> bool {
    matches!(
        infos.get(c).map(|i| &i.kind),
        Some(ChannelKind::Unavailable)
    )
}

/// `p`'s rows, as `rows` lays them out, the analog row's traces each over its whole range, shared
/// or its own as the table's `scale` says. A trace on a channel this version can't read takes no
/// row.
fn lay(
    rec: &Recording,
    p: &Persistence,
    infos: &[ChannelInfo],
    cancel: &AtomicBool,
) -> Result<Vec<Laid>, Error> {
    let digital = |c: usize| matches!(infos.get(c).map(|i| &i.kind), Some(ChannelKind::Digital));
    let mut out = Vec::new();
    let unavailable = |c: usize| is_unavailable(infos, c);
    for row in rows(p, digital, unavailable) {
        out.push(match row {
            Row::Digital { trace } => Laid::Digital(trace),
            Row::Analog { traces } => {
                let channel = |k: usize| p.traces()[k].channel();
                let mut fits = Vec::with_capacity(traces.len());
                for &k in &traces {
                    fits.push(match crate::is_analog(infos, channel(k)) {
                        true => {
                            let (lo, hi) = analog::extremes(rec, channel(k), cancel)?;
                            Some(ValueRange { lo, hi })
                        }
                        false => None,
                    });
                }
                let own: Vec<Option<f64>> = traces
                    .iter()
                    .map(|&k| resolution(infos, channel(k)))
                    .collect();
                let scale = p.scale().unwrap_or(OverlayScale::Shared);
                let ranges = (overlay::wholes(scale, &fits, &own).into_iter())
                    .map(|w| w.map(analog::Values::of))
                    .collect();
                Laid::Analog { traces, ranges }
            }
            _ => continue,
        });
    }
    Ok(out)
}

/// The analog row's label: the table's, else its traces' channel names joined, as an overlay's.
fn analog_label(p: &Persistence, laid: &[Laid], infos: &[ChannelInfo]) -> Result<String, Error> {
    if let Some(label) = p.label() {
        return Ok(label.to_owned());
    }
    let Some(Laid::Analog { traces, .. }) = laid.iter().find(|r| matches!(r, Laid::Analog { .. }))
    else {
        return Ok(String::new());
    };
    Ok((traces.iter())
        .map(|&k| info(infos, p.traces()[k].channel()).map(|c| c.name.as_str()))
        .collect::<Result<Vec<_>, _>>()?
        .join(" / "))
}

/// The analog row's traces as its names column shows them.
fn keys<'a>(
    p: &Persistence,
    traces: &[usize],
    ranges: &'a [Option<analog::Values>],
    looks: &'a [analog::Look],
    infos: &'a [ChannelInfo],
) -> Result<Vec<overlaid::Key<'a>>, Error> {
    (traces.iter().zip(ranges))
        .map(|(&k, range)| {
            let ch = info(infos, p.traces()[k].channel())?;
            let look = &looks[k];
            let dash = match &look.dash {
                Some(d) => Dash::Pattern(d.clone()),
                None => Dash::Solid,
            };
            Ok(overlaid::Key {
                name: &ch.name,
                look,
                swatch: overlay::swatch_length(&dash, LINE_WEIGHT, overlaid::KEY_SWATCH),
                range: range.as_ref().map(|r| (r, ch.unit.as_str())),
            })
        })
        .collect()
}

/// `dash`, in line widths, in the output's pixels at scale `s`; none for a solid line.
fn in_pixels(dash: Option<&[f64]>, s: f64) -> Vec<f64> {
    let d = dash.unwrap_or_default();
    d.iter().map(|w| w * LINE_WEIGHT * s).collect()
}

/// What the key says of an anchor: that it has no occurrence where its channel is `unreadable` to
/// this version, the decode's failure where it waits on the decode, else its count's words.
fn said(unreadable: Option<&str>, failed: Option<&str>, counted: String) -> String {
    match (unreadable, failed) {
        (Some(name), _) => unreadable_words(name),
        (None, Some(why)) => format!("the decode failed: {why}"),
        (None, None) => counted,
    }
}

/// A line of the key: the traces whose swatches lead it, the occurrences they shade over, and its
/// words; or over the key, what the view is `of`.
struct Line {
    traces: Vec<usize>,
    folded: u64,
    said: String,
    of: bool,
}

impl Line {
    fn plain(said: String) -> Self {
        Self {
            traces: vec![],
            folded: 0,
            said,
            of: false,
        }
    }
}

/// The channels of `rec`, those called something else as `ask` names them.
fn named(rec: &Recording, ask: &Ask) -> Vec<ChannelInfo> {
    let mut infos = rec.channels().to_vec();
    for (&c, name) in &ask.names {
        if let Some(info) = infos.get_mut(c) {
            info.name.clone_from(name);
        }
    }
    infos
}

/// The lines over the rows of `p`: what the view `says` it is of, a line for each anchor as `fold` has
/// counted it or its decode has `failed`, and one for each channel this version can't read.
fn key_lines(
    (rec, p, infos): (&Recording, &Persistence, &[ChannelInfo]),
    (fold, failed): (&Fold, Option<&str>),
    says: Option<&str>,
    unavailable: &[&str],
) -> Result<Vec<Line>, Error> {
    let mut lines: Vec<Line> = (says.into_iter())
        .map(|says| Line {
            of: true,
            ..Line::plain(says.to_owned())
        })
        .collect();
    for (a, anchor) in p.anchors().iter().enumerate() {
        let unreadable = match anchor {
            Anchor::Edge { channel, .. } if is_unavailable(infos, *channel) => {
                Some(info(infos, *channel)?.name.as_str())
            }
            _ => None,
        };
        let failed = failed.filter(|_| needs_decode(rec, p, anchor));
        let spanned = p.span().is_some();
        let counted = key_words(fold.folded(a), fold.total(a), fold.complete(), spanned);
        let said = said(unreadable, failed, counted);
        let said = match p.anchors().len() {
            1 => said,
            _ => format!("{}: {said}", anchor.text(infos)),
        };
        let traces = (p.traces().iter().enumerate())
            .filter(|(_, t)| t.anchor() == a && !is_unavailable(infos, t.channel()))
            .map(|(k, _)| k)
            .collect();
        lines.push(Line {
            traces,
            folded: fold.folded(a),
            ..Line::plain(said)
        });
    }
    let unread = unavailable.iter();
    lines.extend(unread.map(|name| Line::plain(unavailable_words(name))));
    Ok(lines)
}

/// The key over the rows, a line each from the plot's left: where its anchor folded any, a swatch
/// for each of its traces shading from one occurrence to all of them, in its look, then its words.
fn key(
    text: &Text,
    l: &Layout,
    lines: &[Line],
    looks: &[analog::Look],
    s: f64,
    out: &mut Vec<Item>,
) {
    for (k, line) in lines.iter().enumerate() {
        let (face, ink) = match line.of {
            true => (Face::Text500, "ink"),
            false => (Face::Text400, "ink-2"),
        };
        let measure = |t: &str| text.width(face, LABEL_PX as f32, t);
        let base = 2.0 + (k + 1) as f64 * KEY_LINE - 3.0;
        let mut x = l.left;
        if line.folded > 0 {
            for &trace in &line.traces {
                let dash = looks.get(trace).and_then(|l| l.dash.as_deref());
                out.push(swatch(
                    x,
                    base - SWATCH_HEIGHT - 1.0,
                    line.folded,
                    trace,
                    dash,
                    s,
                ));
                x += overlaid::KEY_SWATCH + SWATCH_GAP;
            }
        }
        let room = l.right - x;
        let Some(shown) = fit_name(&line.said, room as f32, measure) else {
            continue;
        };
        let wide = f64::from(measure(&shown));
        text.draw(face, &shown);
        out.push(Item::Text {
            x: x * s,
            y: base * s,
            face,
            size: LABEL_PX * s,
            paint: Paint::Role(ink),
            squeeze: (wide > room).then_some(room * s),
            text: shown,
        });
    }
}

/// A key's swatch for trace `trace` from (`x`, `y`) in CSS px: each column shaded as a pixel that
/// a share of `folded` occurrences passes through, from one of them at its left to all of them at
/// its right, evenly on the shade's log scale, and cut by the trace's `dash`.
fn swatch(x: f64, y: f64, folded: u64, trace: usize, dash: Option<&[f64]>, s: f64) -> Item {
    let width = (overlaid::KEY_SWATCH * s).round().max(1.0) as u32;
    let height = (SWATCH_HEIGHT * s).round().max(1.0) as u32;
    let columns: Vec<u32> = (0..width)
        .map(|c| {
            let at = f64::from(c) / f64::from(width.saturating_sub(1).max(1));
            let count = (folded as f64)
                .powf(at)
                .round()
                .clamp(1.0, f64::from(u32::MAX));
            count as u32
        })
        .collect();
    let counts: Vec<u32> = (0..height).flat_map(|_| columns.iter().copied()).collect();
    let (dash, mut alpha) = (in_pixels(dash, s), Vec::new());
    shades(&counts, folded, width as usize, &dash, &mut alpha);
    Item::Shade {
        left: (x * s).round(),
        top: (y * s).round(),
        width,
        height,
        alpha,
        paint: Paint::Overlaid(trace),
    }
}

/// Whether `anchor`'s count depends on the decode: a decoded item's, or any where the paint does.
fn needs_decode(rec: &Recording, p: &Persistence, anchor: &Anchor) -> bool {
    matches!(anchor, Anchor::Decoded { .. }) || paint_decoded(rec, p)
}

/// Whether the table's paint filter takes decoded paint: the recording has analyses to paint.
fn paint_decoded(rec: &Recording, p: &Persistence) -> bool {
    p.paint().is_some() && rec.analyses().is_ok_and(|(t, _)| !t.is_empty())
}

/// The span `p` names: its ticks, the annotation or decoded item `@<id>` names, else the whole
/// recording. A point's span is its tick alone. An alias runs `decode` to its end to find its item.
fn span_of(
    rec: &Recording,
    p: &Persistence,
    decode: Option<&mut Decode>,
    cancel: &AtomicBool,
) -> Result<Range<i64>, Error> {
    let point = |start: i64, end: Option<i64>| start..end.unwrap_or(start).max(start + 1);
    let id = match p.span() {
        Some(SpanOf::Ticks { start, end }) => return Ok(*start..*end),
        Some(SpanOf::Annotation { id }) => id,
        _ => return Ok(0..rec.length()),
    };
    if let Some(span) = named_span(rec, id)? {
        return Ok(span);
    }
    // The format check's words where the id is no alias either.
    let none = || Error::Persistence(format!("span names no annotation {id:?}"));
    let Some(d) = decode.filter(|d| d.running.cites.iter().any(|c| c.alias.id == *id)) else {
        return Err(none());
    };
    d.run(cancel)?;
    match d.item(id) {
        Ok((start, end)) => Ok(point(start, end)),
        Err(why) => Err(Error::Persistence(format!("span names {id:?}: {why}"))),
    }
}

/// `p` folded over `grid` to its end, and why its decode's walk failed where it did.
fn folded(
    rec: &Arc<Recording>,
    p: &Persistence,
    grid: Grid,
    mut decode: Option<Decode>,
    cancel: &AtomicBool,
    progress: &dyn Fn(usize, u64, u64),
) -> Result<(Fold, Option<String>), Error> {
    let walks = p
        .anchors()
        .iter()
        .any(|a| matches!(a, Anchor::Decoded { .. }))
        || paint_decoded(rec, p);
    if walks && decode.is_none() {
        let why = "it needs the decoders, and the render binds none";
        return Err(Error::Persistence(why.into()));
    }
    let span = span_of(rec, p, decode.as_mut(), cancel)?;
    // The first feed binds the walk, or says why it can't, before the fold reads anything.
    let mut fed = match decode.as_mut().filter(|_| walks) {
        Some(d) => {
            let roles = (rec.roles().unwrap_or_default().into_iter()).map(|r| r.name);
            let mut feed = Feed::new(p, Some(span.clone()), roles.collect());
            let first = feed.feed(&mut d.running);
            if let Some(why) = feed.refused() {
                return Err(Error::Persistence(why.into()));
            }
            Some((feed, first))
        }
        None => None,
    };
    let mut fold = Fold::new(p, grid)?;
    let mut given = annotation_given(rec, p, span.clone())?;
    let step = |fold: &mut Fold| -> Result<Progress, Error> {
        loop {
            let at = fold.step(rec, Budget::occurrences(STEP), cancel)?;
            for a in 0..p.anchors().len() {
                let n = fold.folded(a);
                progress(a, n, fold.total(a).unwrap_or(0));
            }
            if !matches!(at, Progress::Folded(_)) {
                return Ok(at);
            }
        }
    };
    let mut failed = None;
    match (decode.as_mut(), fed.as_mut()) {
        (Some(d), Some((feed, first))) => {
            // The annotations are given whole; the walk gives the rest, and says when it's done.
            (given.done, given.through) = (false, i64::MIN);
            fold.give(given);
            let r = &mut d.running;
            let (mut next, mut idle, mut last) = (first.take(), 0, i64::MIN);
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(Error::View(escapement_tickwave_view::Error::Cancelled));
                }
                let Some(g) = next.take().or_else(|| feed.feed(r)) else {
                    break;
                };
                let (done, through) = (g.done, g.through);
                fold.give(g);
                step(&mut fold)?;
                if done {
                    break;
                }
                let did = (r.host.step()).map_err(|e| Error::Decode(r.unread_says(&e)))?;
                let moved = r.after_step();
                idle = if did || moved || through > last {
                    0
                } else {
                    idle + 1
                };
                last = last.max(through);
                if idle > 2 {
                    let why = "its walk stopped short of the span's end";
                    return Err(Error::Decode(why.into()));
                }
            }
            failed = feed.failed().map(str::to_owned);
        }
        _ => fold.give(given),
    }
    match step(&mut fold)? {
        Progress::Complete => Ok((fold, failed)),
        _ => Err(Error::Persistence(
            "its fold waits for what nothing gives it".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use escapement_tickwave_view::persistence::shade;

    #[test]
    fn the_key_says_an_unreadable_channel_then_a_failed_decode_then_the_count() {
        let counted = || "share of 4 occurrences".to_owned();
        assert_eq!(
            said(Some("E"), Some("a piece"), counted()),
            "no occurrence: E is unavailable to this version"
        );
        assert_eq!(
            said(None, Some("a piece"), counted()),
            "the decode failed: a piece"
        );
        assert_eq!(said(None, None, counted()), "share of 4 occurrences");
    }

    #[test]
    fn a_swatch_shades_from_one_occurrence_to_all_of_them() {
        let Item::Shade {
            width,
            height,
            alpha,
            ..
        } = swatch(0.0, 0.0, 1000, 0, None, 1.0)
        else {
            panic!("a swatch is a shade");
        };
        assert_eq!((width, height), (18, 8));
        let row = &alpha[..width as usize];
        assert_eq!((row[0], row[17]), (shade(1, 1000), 255));
        assert!(row.windows(2).all(|w| w[0] <= w[1]), "{row:?}");
        assert!(alpha.chunks(width as usize).all(|r| r == row));
    }
}

#[cfg(all(test, not(feature = "png")))]
mod without_png {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use escapement_tickwave_view::{Cache, Recording};

    use crate::{Ask, Error, render};

    const HAND: &str = r#"format = "tickwave-annotations/1.3"
recording_id = "blake3:9e71183051c6054d8da817e686ce27f3ec68d9ec9e24efcfbe9535ef8fc72493"

[[persistence]]
id = "en"
anchor = "EN:rise"
around = "-1us..1us"
traces = [{ channel = "EN" }]
"#;

    /// A build without the encoder refuses a fold, whose SVG embeds a PNG.
    #[test]
    fn a_fold_is_refused_without_the_png_encoder() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let bytes = std::fs::read(root.join("web/fixtures/overlaid.tickwave")).unwrap();
        let rec = Recording::open(Arc::new(bytes), Cache::new(1 << 20))
            .unwrap()
            .with_sidecar(HAND, &[])
            .unwrap();
        let table = rec.persistences().unwrap().remove(0);
        let never = AtomicBool::new(false);
        match render(&Arc::new(rec), &Ask::fold(table), &never, &|_, _, _| {}) {
            Err(Error::Persistence(why)) => assert_eq!(why, crate::NO_PNG),
            other => panic!("{:?}", other.map(|_| ())),
        }
    }
}
