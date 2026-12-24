//! `tickwave render`: a window of a recording drawn as the web view draws it, written as an SVG.
//! The window is two times, or an annotation's or a decoded item's span with an inset's padding,
//! else the stored view's span, else the whole recording; the channels the recording's sidecar
//! overlays share a row unless asked otherwise. A sidecar given draws the recording in place of
//! the bundled one. The drawing is the render crate's.

use std::cell::RefCell;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, anyhow, bail};
use escapement_tickwave_decode::recipe::Registry;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_render::{Ask, Colours, Decode, render_with};
use escapement_tickwave_view::notes::{Pad, inset_window};
use escapement_tickwave_view::persistence::Persistence;
use escapement_tickwave_view::time;
use escapement_tickwave_view::{Cache, Oversample, Recording};
use indicatif::ProgressStyle;
use tracing::span::EnteredSpan;
use tracing::{info, info_span, warn};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::sidecar::SidecarFiles;
use crate::{RenderArgs, record};

/// What the decoded blocks may hold, in bytes, as a view's cache.
const CACHE: usize = 64 << 20;

/// What a render writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    Svg,
    Png,
}

/// The face a PNG takes its colours for (`escapement_tickwave_render::Colours`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Face {
    Day,
    Night,
}

/// The values an analog row shows (`escapement_tickwave_render::Values`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Values {
    Whole,
    Fit,
}

/// `--oversample`'s value: a whole number from 1, or `exact`.
pub fn parse_oversample(s: &str) -> Result<Oversample, String> {
    if s == "exact" {
        return Ok(Oversample::Exact);
    }
    match s.parse::<std::num::NonZeroU32>() {
        Ok(k) => Ok(Oversample::By(k)),
        Err(_) => Err(format!(
            "{s:?} is neither a whole number from 1 nor `exact`"
        )),
    }
}

/// The format to write: as asked, else `output`'s extension, else SVG.
fn format_of(asked: Option<Format>, output: Option<&Path>) -> Result<Format> {
    if let Some(f) = asked {
        return Ok(f);
    }
    let ext = output
        .and_then(|o| o.extension())
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        None | Some("svg") => Ok(Format::Svg),
        Some("png") => Ok(Format::Png),
        Some(other) => bail!("-o ends in .{other}: give --format, or name the file .svg or .png"),
    }
}

/// A time on the recording's axis as the viewers read one (`time::parse_time`): a whole number of
/// its ticks, or a decimal with a unit.
fn axis_time(t: &str, timebase: escapement_tickwave_format::model::Ratio) -> Result<i64> {
    let at = time::parse_time(t)
        .with_context(|| format!("--window: {t:?}: neither ticks nor a time with a unit"))?;
    time::to_ticks(&at, timebase).with_context(|| format!("--window: {t:?}: out of range"))
}

/// An annotation's span, a point where it has no end, and its id and the one it refers to, which
/// an inset's lane leaves out.
struct Span {
    start: i64,
    end: Option<i64>,
    own: Vec<String>,
}

/// Where a render's window comes from: given, with the annotation an inset shows where it is one's;
/// or a decoded item's span, which the render's decode finds, `id` an alias of it or its citation,
/// looked for in `sidecar`.
enum Window {
    Given(Range<i64>, Option<Span>),
    Decoded { sidecar: PathBuf, id: String },
}

/// The sidecar `id` is looked for in, by name, and the span of its annotation `id`; None where it
/// has none, as `id` is an alias of a decoded item or a citation, which the render's decode finds.
fn annotation_of(
    path: &Path,
    file: &mut std::fs::File,
    footer: &Footer,
    sidecar: Option<(&Path, &SidecarFiles)>,
    id: &str,
) -> Result<(PathBuf, Option<Span>)> {
    let (name, files): (PathBuf, SidecarFiles) = match sidecar {
        Some((s, files)) => (s.to_owned(), files.clone()),
        None => match record::bundled(path, file, footer)? {
            Some(bundled) => bundled,
            None => bail!(
                "{}: bundles no sidecar to find {id} in; give --sidecar",
                path.display()
            ),
        },
    };
    let checked = match sidecar {
        Some(_) => crate::sidecar::resolve_files(&footer.header, path, &files),
        None => crate::sidecar::resolve_bundled(&footer.header, &files),
    };
    let checked = crate::sidecar::reported(&name, checked)?;
    let span = (checked.annotations.iter().find(|a| a.id == id)).map(|a| Span {
        start: a.start,
        end: a.end,
        own: [Some(id.to_owned()), a.target.clone()]
            .into_iter()
            .flatten()
            .collect(),
    });
    Ok((name, span))
}

/// The span of the decoded item `id` names, an alias of one or its citation, as `decode` found
/// it; `sidecar` names the sidecar looked in.
fn decoded_span(decode: Option<&Decode>, sidecar: &Path, id: &str) -> Result<Span> {
    let found = match decode {
        Some(d) => d.item(id),
        None => Err("the sidecar binds no decoder".into()),
    };
    match found {
        Ok((start, end, own)) => Ok(Span { start, end, own }),
        Err(why) => bail!(
            "{}: no annotation or decoded item {id}: {why}",
            sidecar.display()
        ),
    }
}

/// Draws each channel's read of every edge as a span with a bar, from its first count on.
#[derive(Default)]
struct Bars {
    spans: RefCell<Vec<Option<EnteredSpan>>>,
}

impl Bars {
    fn tell(&self, names: &[String], row: usize, done: u64, total: u64) {
        let mut spans = self.spans.borrow_mut();
        if spans.len() <= row {
            spans.resize_with(row + 1, || None);
        }
        let span = spans[row].get_or_insert_with(|| {
            let span = info_span!("render", channel = %names[row]);
            span.pb_set_style(
                &ProgressStyle::with_template(
                    "{span_name} {span_fields} {wide_bar} {pos}/{len} {eta}",
                )
                .expect("a fixed template"),
            );
            span.pb_set_length(total);
            span.entered()
        });
        span.pb_set_position(done);
        if done >= total {
            spans[row] = None;
        }
    }
}

/// Each anchor's fold as a span with its count, and a bar once its total is known.
#[derive(Default)]
struct Folds {
    spans: RefCell<Vec<Option<(EnteredSpan, bool)>>>,
}

impl Folds {
    fn tell(&self, anchors: &[String], a: usize, folded: u64, total: u64) {
        let mut spans = self.spans.borrow_mut();
        if spans.len() <= a {
            spans.resize_with(a + 1, || None);
        }
        let (span, known) = spans[a].get_or_insert_with(|| {
            let span = info_span!("fold", anchor = %anchors[a]);
            let style = "{span_name} {span_fields} {pos} occurrences";
            span.pb_set_style(&ProgressStyle::with_template(style).expect("a fixed template"));
            (span.entered(), false)
        });
        if total > 0 && !*known {
            let style = "{span_name} {span_fields} {wide_bar} {pos}/{len} {eta}";
            span.pb_set_style(&ProgressStyle::with_template(style).expect("a fixed template"));
            span.pb_set_length(total);
            *known = true;
        }
        span.pb_set_position(folded);
    }
}

/// The `[[persistence]]` table `id` of `rec`'s sidecar, `sidecar` where given and else the bundled
/// one; where it is left out, its problems, printed, fail.
fn table_of(
    path: &Path,
    file: &mut std::fs::File,
    footer: &Footer,
    sidecar: Option<(&Path, &SidecarFiles)>,
    rec: &Recording,
    id: &str,
) -> Result<Persistence> {
    let tables = rec
        .persistences()
        .with_context(|| format!("reading {}", path.display()))?;
    if let Some(t) = tables.into_iter().find(|t| t.id() == id) {
        return Ok(t);
    }
    // A given sidecar was checked whole, so only a bundled one can have left the table out.
    let (name, files) = match sidecar {
        Some((s, _)) => bail!("{}: no [[persistence]] table {id:?}", s.display()),
        None => match record::bundled(path, file, footer)? {
            Some(bundled) => bundled,
            None => bail!(
                "{}: bundles no sidecar to find [[persistence]] {id:?} in; give --sidecar",
                path.display()
            ),
        },
    };
    let named = format!("({id:?}): ");
    if let Err(problems) = crate::sidecar::resolve_bundled(&footer.header, &files) {
        let own: Vec<&String> = problems.iter().filter(|p| p.contains(&named)).collect();
        for problem in &own {
            eprintln!("{}: {problem}", name.display());
        }
        if !own.is_empty() {
            bail!("{}: [[persistence]] {id:?} is left out", name.display());
        }
    }
    bail!("{}: no [[persistence]] table {id:?}", name.display())
}

/// Names each analysis `decode`, over the recording at `path`, leaves out.
fn say_left_out(path: &Path, decode: Option<&Decode>) {
    for why in decode.into_iter().flat_map(Decode::left_out) {
        warn!("{}: {why}", path.display());
    }
}

/// `tickwave render --persistence`: `table` folded and drawn, decoding the recording where the
/// table needs decoded items.
fn fold(
    registry: &Registry,
    asked: &RenderArgs,
    rec: &Arc<Recording>,
    table: Persistence,
    format: Format,
    colours: Colours,
) -> Result<()> {
    let path = &asked.recording;
    let decode = match table.decodes(rec)? {
        true => Decode::bind(rec, registry, None, None)?,
        false => None,
    };
    say_left_out(path, decode.as_ref());
    if let Some(name) = decode.as_ref().and_then(|d| d.from_start()) {
        let given = (asked.sidecar.as_ref())
            .map_or_else(String::new, |s| format!(" --sidecar {}", s.display()));
        info!(
            "{}: decoding {name} from the start, as no current decode record gives it; \
             `tickwave decode {} --record{given}` writes one",
            path.display(),
            path.display()
        );
    }
    let anchors: Vec<String> = (table.anchors().iter())
        .map(|a| a.text(rec.channels()))
        .collect();
    let id = table.id().to_owned();
    let ask = Ask::fold(table).width(asked.width).scale(asked.scale);
    let cancel = AtomicBool::new(false);
    let folds = Folds::default();
    let scene = render_with(rec, &ask, decode, &cancel, &|a, folded, total| {
        folds.tell(&anchors, a, folded, total)
    })
    .with_context(|| format!("{}: [[persistence]] {id:?}", path.display()))?;
    drop(folds);
    let bytes = match format {
        Format::Svg => scene.svg()?.into_bytes(),
        Format::Png => scene.png(colours)?,
    };
    match &asked.output {
        Some(o) => {
            crate::output::write_atomically(o, |f| Ok(f.write_all(&bytes)?))?;
            info!(
                "{}: [[persistence]] {id:?}, {} bytes",
                o.display(),
                bytes.len()
            );
        }
        None => std::io::stdout().lock().write_all(&bytes)?,
    }
    Ok(())
}

/// `output::check`, which says of a stream how to write to one.
fn check_output(output: &Path, reads: [Option<&PathBuf>; 2]) -> Result<()> {
    let reads = reads.into_iter().flatten().map(PathBuf::as_path);
    crate::output::check(output, reads).map_err(|e| match e.downcast_ref::<std::io::Error>() {
        Some(io) if io.kind() == std::io::ErrorKind::InvalidInput => {
            anyhow!("{e:#}. Leave out -o to write to standard output")
        }
        _ => e,
    })
}

/// Runs `tickwave render`.
pub fn run(registry: &Registry, asked: RenderArgs) -> Result<()> {
    let format = format_of(asked.format, asked.output.as_deref())?;
    let colours = match (format, asked.face) {
        (Format::Svg, Some(_)) => {
            bail!("--face is a PNG's: an SVG follows the reader's face, day or night")
        }
        (_, Some(Face::Night)) => Colours::Night,
        _ => Colours::Day,
    };
    if !(asked.width.is_finite() && asked.width > 0.0) {
        bail!("--width {}: a width in CSS px above 0", asked.width);
    }
    if !(asked.scale.is_finite() && asked.scale >= 0.25) {
        bail!("--scale {}: device px a CSS px, at least 0.25", asked.scale);
    }
    let path = &asked.recording;
    if let Some(output) = &asked.output {
        check_output(output, [Some(path), asked.sidecar.as_ref()])?;
    }
    let (mut file, _, footer) = crate::recording::read_footer(path)?;
    let sidecar = match &asked.sidecar {
        Some(s) => {
            let files = crate::sidecar::read_sidecar(s)?;
            crate::sidecar::say_later(s, &files);
            crate::sidecar::reported(
                s,
                crate::sidecar::resolve_files(&footer.header, path, &files),
            )?;
            Some((s.as_path(), files))
        }
        None => {
            record::say_later(path, &mut file, &footer);
            None
        }
    };
    let rec = Recording::open(Arc::new(file.try_clone()?), Cache::new(CACHE))
        .with_context(|| format!("reading {}", path.display()))?;
    let rec = match &sidecar {
        Some((s, files)) => rec
            .with_sidecar(&files[0].1, &crate::sidecar::included(files))
            .with_context(|| format!("reading {}", s.display()))?,
        None => rec,
    };
    let rec = Arc::new(rec);
    if let Some(id) = &asked.persistence {
        let sidecar = sidecar.as_ref().map(|(s, files)| (*s, files));
        let table = table_of(path, &mut file, &footer, sidecar, &rec, id)?;
        return fold(registry, &asked, &rec, table, format, colours);
    }
    let tb = rec.timebase();
    // A sidecar that doesn't read stores no view: the whole recording and every channel.
    let stored = rec.stored_view().ok().flatten();
    let window = match (&asked.window, &asked.annotation) {
        (Some((from, to)), None) => {
            let (from, to) = (axis_time(from, tb)?, axis_time(to, tb)?);
            if from == to {
                bail!(
                    "--window {from}..{to}: the window holds no time, both its ends at tick {from}"
                );
            }
            if from > to {
                bail!("--window {from}..{to}: it ends before it starts, in ticks");
            }
            Window::Given(from..to, None)
        }
        (None, Some(id)) => {
            let given = sidecar.as_ref().map(|(s, files)| (*s, files));
            match annotation_of(path, &mut file, &footer, given, id)? {
                (_, Some(s)) => {
                    let window = inset_window(s.start, s.end, rec.length(), Pad::default());
                    Window::Given(window, Some(s))
                }
                (sidecar, None) => Window::Decoded {
                    sidecar,
                    id: id.clone(),
                },
            }
        }
        (None, None) => {
            // The stored view's span, as a viewer opens at it where the host gives no window.
            let view = stored.as_ref();
            let start = view.and_then(|v| v.start).unwrap_or(0);
            let end = view.and_then(|v| v.end).unwrap_or(rec.length());
            if start >= end {
                bail!("{}: holds no span to draw; give --window", path.display());
            }
            Window::Given(start..end, None)
        }
        (Some(_), Some(_)) => bail!("give --window or --annotation, one of the two"),
    };
    // The channels asked for, else the stored view's, else every one, as an inset takes them: an
    // annotation's channels aren't the view's.
    let names: Vec<String> = match (&asked.channels[..], stored.and_then(|v| v.channels)) {
        ([], None) => rec.channels().iter().map(|c| c.name.clone()).collect(),
        ([], Some(shown)) => shown,
        (asked, _) => asked.to_vec(),
    };
    let channels = (names.iter())
        .map(|n| {
            rec.channel(n)
                .with_context(|| format!("{}: no channel {n:?}", path.display()))
        })
        .collect::<Result<Vec<_>>>()?;
    // Ctrl-C ends the process, before anything is written: the image goes out whole once drawn.
    let cancel = AtomicBool::new(false);
    // One decode draws the tracks and finds the decoded item a window is asked over.
    let mut decode = match &window {
        Window::Given(window, _) => Decode::bind(&rec, registry, Some(window), None)?,
        Window::Decoded { id, .. } => Decode::bind(&rec, registry, None, Some(id))?,
    };
    say_left_out(path, decode.as_ref());
    if let Some(d) = &mut decode {
        if let Some(name) = d.from_start() {
            let given = (asked.sidecar.as_ref())
                .map_or_else(String::new, |s| format!(" --sidecar {}", s.display()));
            info!(
                "{}: decoding {name} from the start, as no current decode record gives it; \
                 `tickwave decode {} --record{given}` writes one",
                path.display(),
                path.display()
            );
        }
        d.run(&cancel)?;
    }
    let (window, inset) = match window {
        Window::Given(window, inset) => (window, inset),
        Window::Decoded { sidecar, id } => {
            let s = decoded_span(decode.as_ref(), &sidecar, &id)?;
            let window = inset_window(s.start, s.end, rec.length(), Pad::default());
            (window, Some(s))
        }
    };
    // The picture shades what a decoder that stopped leaves out.
    for stop in decode.iter().flat_map(|d| d.stops(window.end)) {
        warn!("{}: {stop}", path.display());
    }
    let ask = Ask::new(window.clone(), channels)
        .width(asked.width)
        .scale(asked.scale)
        .oversample(asked.oversample)
        .overlays(asked.no_overlays.then(Vec::new))
        .values(match asked.values {
            Values::Whole => escapement_tickwave_render::Values::Whole,
            Values::Fit => escapement_tickwave_render::Values::Fit,
        });
    // An inset's lane: the annotations inside this one.
    let ask = match inset {
        Some(s) => ask.inset(s.start, s.end, s.own),
        None => ask,
    };
    let bars = Bars::default();
    let scene = render_with(&rec, &ask, decode, &cancel, &|row, done, total| {
        bars.tell(&names, row, done, total)
    })?;
    drop(bars);
    let bytes = match format {
        Format::Svg => scene.svg()?.into_bytes(),
        Format::Png => scene.png(colours)?,
    };
    match &asked.output {
        Some(o) => {
            crate::output::write_atomically(o, |f| Ok(f.write_all(&bytes)?))?;
            info!(
                "{}: {} to {} ticks, {} channels, {} bytes",
                o.display(),
                window.start,
                window.end,
                names.len(),
                bytes.len()
            );
        }
        None => std::io::stdout().lock().write_all(&bytes)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_format_is_asked_else_the_outputs_extension_else_svg() {
        assert_eq!(format_of(None, None).unwrap(), Format::Svg);
        assert_eq!(
            format_of(None, Some(Path::new("a.SVG"))).unwrap(),
            Format::Svg
        );
        assert_eq!(
            format_of(None, Some(Path::new("a.png"))).unwrap(),
            Format::Png
        );
        assert_eq!(
            format_of(Some(Format::Svg), Some(Path::new("a.png"))).unwrap(),
            Format::Svg
        );
        assert!(format_of(None, Some(Path::new("a.jpg"))).is_err());
    }

    #[test]
    fn oversampling_is_a_whole_number_from_one_or_exact() {
        assert_eq!(parse_oversample("exact"), Ok(Oversample::Exact));
        assert_eq!(
            parse_oversample("16"),
            Ok(Oversample::By(std::num::NonZeroU32::new(16).unwrap()))
        );
        assert!(parse_oversample("0").is_err());
        assert!(parse_oversample("1.5").is_err());
    }
}
