//! `tickwave render`: a window of a recording drawn as the web view draws it, written as an SVG.
//! The window is two times, or an annotation's or a decoded item's span with an inset's padding,
//! else the stored view's span, else the whole recording; the channels the recording's sidecar
//! overlays share a row unless asked otherwise. A sidecar given draws the recording in place of
//! the bundled one. The drawing is the render crate's.

use std::cell::RefCell;
use std::collections::HashSet;
use std::io::{IsTerminal, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use escapement_tickwave_decode::recipe::{Recipe, Registry};
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::Header;
use escapement_tickwave_render::{Ask, Background, Colours, Decode, Scene, Unfold, render_with};
use escapement_tickwave_view::notes::{Pad, inset_window};
use escapement_tickwave_view::persistence::Persistence;
use escapement_tickwave_view::{Cache, Oversample, Recording};
use indicatif::ProgressStyle;
use tracing::span::EnteredSpan;
use tracing::{info, info_span, warn};
use tracing_indicatif::span_ext::IndicatifSpanExt;

use crate::RenderArgs;
use crate::decoders::Made;
use crate::input::Data;
use crate::question::{Named, called, digital, needed, no_channel};
use crate::sidecar::{self, Note, SidecarFiles};
use crate::words::{complain, number_of, seconds};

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

/// `--width`'s value: CSS px on a screen, or millimetres on paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    Px(f64),
    Mm(f64),
}

/// `--width`'s value: a number of CSS px, or one with `mm` after it.
pub fn parse_width(s: &str) -> Result<Width, String> {
    let (number, of): (&str, fn(f64) -> Width) = match s.strip_suffix("mm") {
        Some(n) => (n.trim_end(), Width::Mm),
        None => (s, Width::Px),
    };
    match number.parse::<f64>() {
        Ok(n) => Ok(of(n)),
        Err(_) => Err("give CSS px as a number, such as 720, or millimetres, such as 85mm".into()),
    }
}

/// `--background`'s value: `white`, `none` or `#rrggbb`.
pub fn parse_background(s: &str) -> Result<Background, String> {
    match s {
        "white" => Ok(Background::Colour([255; 3])),
        "none" => Ok(Background::Transparent),
        _ => escapement_tickwave_view::roles::rgb(s)
            .map(Background::Colour)
            .ok_or_else(|| "give white, none, or a colour as '#rrggbb', in quotes".into()),
    }
}

/// The most device pixels across a render draws, more than an A0 poster's long side takes at
/// 600 dpi: past it, a width or a resolution is a typing mistake that would take the memory.
const WIDEST: f64 = 65_536.0;

/// The most device pixels a PNG takes, across by down. Drawing one holds about seven bytes for each,
/// so 4 GB here; an SVG's memory grows with its width alone, which `WIDEST` holds.
const MOST: u64 = 1 << 29;

/// Refuses an image `across` device pixels wide past `WIDEST`: `asked` is the options that give
/// it, the second of them `finely`.
fn drawable(across: f64, asked: String, finely: &str) -> Result<()> {
    let across = across.ceil();
    if across > WIDEST {
        bail!(
            "{asked} is {across} device pixels across, and render draws at most {WIDEST}: give a \
             smaller --width or {finely}"
        );
    }
    Ok(())
}

/// How large a render is, and how finely it is drawn: a width in CSS px goes with a scale, and one
/// in mm with a resolution, so no two of the three can disagree.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    Screen { px: f64, scale: f64 },
    Paper { mm: f64, dpi: f64 },
}

impl Size {
    fn of(width: Width, scale: Option<f64>, dpi: Option<f64>) -> Result<Self> {
        let above_0 = |n: f64| n.is_finite() && n > 0.0;
        match (width, scale, dpi) {
            (Width::Px(px), ..) if !above_0(px) => {
                bail!("--width {px}: a width in CSS px above 0")
            }
            (Width::Mm(mm), ..) if !above_0(mm) => {
                bail!("--width {mm}mm: a width in millimetres above 0")
            }
            (Width::Px(px), scale, None) => {
                let scale = scale.unwrap_or(2.0);
                if !(scale.is_finite() && scale >= 0.25) {
                    bail!("--scale {scale}: device px a CSS px, at least 0.25");
                }
                let asked = format!("--width {px} at --scale {scale}");
                drawable(px * scale, asked, "--scale")?;
                Ok(Size::Screen { px, scale })
            }
            (Width::Mm(mm), None, dpi) => {
                let dpi = dpi.unwrap_or(300.0);
                if !(dpi.is_finite() && dpi >= 24.0) {
                    bail!("--dpi {dpi}: device pixels an inch, at least 24");
                }
                let asked = format!("--width {mm}mm at --dpi {dpi}");
                drawable(mm / 25.4 * dpi, asked, "--dpi")?;
                Ok(Size::Paper { mm, dpi })
            }
            (Width::Px(px), _, Some(dpi)) => bail!(
                "--dpi {dpi} is for a width on paper, and this one is {px} CSS px: give --width in \
                 millimetres, such as --width 85mm, or --scale in place of --dpi"
            ),
            (Width::Mm(mm), Some(scale), _) => bail!(
                "--scale {scale} is for a width in CSS px, and this one is {mm} mm: give --dpi in \
                 place of --scale, such as --dpi 300"
            ),
        }
    }

    fn apply(self, ask: Ask) -> Ask {
        match self {
            Size::Screen { px, scale } => ask.width(px).scale(scale),
            Size::Paper { mm, dpi } => ask.paper(mm, dpi),
        }
    }

    /// `scene`, laid out at this size, as a PNG, where it takes no more than `MOST` pixels.
    fn png(self, scene: &Scene, colours: Colours) -> Result<Vec<u8>> {
        self.held(scene.pixels())?;
        Ok(scene.png(colours)?)
    }

    /// Refuses a PNG `w` by `h` device pixels past `MOST` of them.
    fn held(self, (w, h): (u32, u32)) -> Result<()> {
        let pixels = u64::from(w) * u64::from(h);
        if pixels > MOST {
            let (asked, finely) = match self {
                Size::Screen { px, scale } => (format!("{px} at --scale {scale}"), "--scale"),
                Size::Paper { mm, dpi } => (format!("{mm}mm at --dpi {dpi}"), "--dpi"),
            };
            bail!(
                "--width {asked} is a PNG of {w} by {h} device pixels, {pixels} in all, and render \
                 draws at most {MOST}: draw an SVG, or give a smaller --width or {finely}"
            );
        }
        Ok(())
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

/// Where a render's window comes from: given, with the annotation it is over where it is one's;
/// or a decoded item's span, which the render's decode finds, `id` an alias of it or its citation,
/// looked for in `sidecar`.
enum Window {
    Given(Range<i64>, Option<Note>),
    Decoded { sidecar: PathBuf, id: String },
}

/// The span of the decoded item `id` names, an alias of one or its citation, as `decode` found
/// it; `sidecar` names the sidecar looked in.
fn decoded_span(decode: Option<&Decode>, sidecar: &Path, id: &str) -> Result<Note> {
    let found = match decode {
        Some(d) => d.item(id),
        None => Err("the sidecar binds no decoder".into()),
    };
    match found {
        Ok((start, end)) => Ok(Note { start, end }),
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
    file: &mut crate::input::Data,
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
        None => match sidecar::bundled(path, file, footer)? {
            Some(bundled) => bundled,
            None => bail!(
                "{}: bundles no sidecar to find [[persistence]] {id:?} in; give --sidecar",
                path.display()
            ),
        },
    };
    let named = format!("({id:?}): ");
    if let Err(problems) = sidecar::resolve_bundled(&footer.header, &files) {
        let own: Vec<&String> = problems.iter().filter(|p| p.contains(&named)).collect();
        for problem in &own {
            complain(format_args!("{}: {problem}", name.display()));
        }
        if !own.is_empty() {
            bail!("{}: [[persistence]] {id:?} is left out", name.display());
        }
    }
    bail!("{}: no [[persistence]] table {id:?}", name.display())
}

/// Says that analysis `name` is decoded from the start, and the command whose decode record saves
/// that. A capture holds no record.
fn say_from_start(asked: &RenderArgs, name: &str) {
    let path = asked.recording.display();
    if !crate::recording::is_recording(&asked.recording) {
        return;
    }
    let sidecar = asked
        .sidecar
        .iter()
        .map(|s| format!(" --sidecar {}", s.display()));
    let decoders = (asked.decoders.iter()).map(|d| format!(" -d {}", crate::words::quoted(d)));
    let modules = [asked.modules.flags()];
    let given: String = modules.into_iter().chain(sidecar).chain(decoders).collect();
    info!(
        "{path}: decoding {name} from the start, as no current decode record gives it; \
         `tickwave decode {path} --record{given}` writes one"
    );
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
    size: Size,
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
        say_from_start(asked, name);
    }
    let anchors: Vec<String> = (table.anchors().iter())
        .map(|a| a.text(rec.channels()))
        .collect();
    let id = table.id().to_owned();
    let ask = (size.apply(Ask::fold(table))).background(asked.background.unwrap_or_default());
    let cancel = AtomicBool::new(false);
    let folds = Folds::default();
    let scene = render_with(rec, &ask, decode, &cancel, &|a, folded, total| {
        folds.tell(&anchors, a, folded, total)
    })
    .with_context(|| format!("{}: [[persistence]] {id:?}", path.display()))?;
    drop(folds);
    let bytes = match format {
        Format::Svg => scene.svg()?.into_bytes(),
        Format::Png => size.png(&scene, colours)?,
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

/// The files of the sidecar `sidecar`, found beside the recording at `path`: what of it resolves is
/// drawn, as a viewer shows it, and the rest is said. None where none of it is this recording's.
fn beside(path: &Path, sidecar: &Path, footer: &Footer) -> Option<SidecarFiles> {
    let without = |why: &dyn std::fmt::Display| {
        warn!("{}: {why}", sidecar.display());
        warn!("{}: drawn without the sidecar beside it", path.display());
    };
    let files = match sidecar::read_sidecar(sidecar) {
        Ok(files) => files,
        Err(e) => {
            without(&format!("{e:#}"));
            return None;
        }
    };
    let included = sidecar::included(&files);
    let resolved = annotations::resolve_lenient(&files[0].1, &included, &footer.header, None);
    if resolved.refused {
        without(&resolved.problems.join("; "));
        return None;
    }
    sidecar::say_later(sidecar, &files);
    info!(
        "{}: drawn with the sidecar beside it, {}",
        path.display(),
        sidecar.display()
    );
    for problem in &resolved.problems {
        warn!("{}: {problem}", sidecar.display());
    }
    Some(files)
}

/// The recording `asked` names and its footer. Of a capture, only the channels `asked` names are converted
/// and those its -d reads, and the last is what that makes over them all.
fn opened(registry: &Registry, asked: &RenderArgs) -> Result<(Data, Footer, Option<Made>)> {
    let path = &asked.recording;
    let mut made = None;
    let (file, _, footer, _) = crate::input::open_some(path, &mut |channels| {
        // A sidecar is held against the whole recording.
        if asked.sidecar.is_some() || asked.channels.is_empty() {
            return Ok(None);
        }
        let mut reads = HashSet::new();
        if !asked.decoders.is_empty() {
            let made = made.insert(Made::over(registry, channels, &asked.decoders)?);
            reads = made.reads();
        }
        let named = asked.channels.iter().chain(&asked.lengths);
        let named: Vec<Named> = named.map(|c| Named::Channel(c)).collect();
        reads.extend(needed(path, channels, &named)?);
        Ok(Some(reads))
    })?;
    Ok((file, footer, made))
}

/// The recipe of the decoders `asked` names: `made`, where `opened` gave one.
fn recipe(
    registry: &Registry,
    asked: &RenderArgs,
    footer: &Footer,
    made: Option<Made>,
) -> Result<Option<Recipe>> {
    Ok(match (made, &asked.decoders[..]) {
        (Some(made), _) => Some(made.said()),
        (None, []) => None,
        (None, given) => Some(crate::decoders::recipe(registry, &footer.header, given)?),
    })
}

/// The channels to draw, in order, and those whose pulse lengths go under them. They're the channels
/// asked for, else the stored view's, else every one, as an inset takes them: an annotation's channels
/// aren't the view's.
fn drawn(
    path: &Path,
    rec: &Recording,
    asked: &RenderArgs,
    stored: Option<Vec<String>>,
) -> Result<(Vec<usize>, Vec<usize>)> {
    let named = |n: &String| called(rec, n).ok_or_else(|| no_channel(path, rec, n, ""));
    let mut channels = match (&asked.channels[..], stored) {
        ([], None) => (0..rec.channels().len()).collect(),
        ([], Some(shown)) => shown.iter().map(named).collect::<Result<_>>()?,
        (asked, _) => asked.iter().map(named).collect::<Result<Vec<_>>>()?,
    };
    let mut lengths = Vec::new();
    for name in &asked.lengths {
        let c = digital(path, rec, named(name)?)?;
        if !channels.contains(&c) {
            channels.push(c);
        }
        lengths.push(c);
    }
    Ok((channels, lengths))
}

/// `channels` over `window`, in the look `asked` for.
fn plain(asked: &RenderArgs, size: Size, window: Range<i64>, channels: Vec<usize>) -> Ask {
    size.apply(Ask::new(window, channels))
        .background(asked.background.unwrap_or_default())
        .oversample(asked.oversample)
        .overlays(asked.no_overlays.then(Vec::new))
        .values(match asked.values {
            Values::Whole => escapement_tickwave_render::Values::Whole,
            Values::Fit => escapement_tickwave_render::Values::Fit,
        })
}

/// The decoders `asked` names to draw every row of, each an analysis that `decode` has.
fn unfolded(asked: &[String], decode: Option<&Decode>) -> Result<Unfold> {
    if asked.iter().any(|id| id == "all") {
        return Ok(Unfold::All);
    }
    let has: Vec<&str> = decode.into_iter().flat_map(Decode::analyses).collect();
    if let Some(id) = asked.iter().find(|id| !has.contains(&id.as_str())) {
        match has.is_empty() {
            true => bail!("--unfold {id}: nothing is decoded here; name a decoder with -d"),
            false => bail!(
                "--unfold {id}: no decoder here has that ID. Those there are: {}",
                has.join(", ")
            ),
        }
    }
    Ok(Unfold::Only(asked.to_vec()))
}

/// Those of the decoders `hidden` that `--unfold` doesn't ask for: one to unfold is one to draw.
fn still_hidden(mut hidden: Vec<String>, unfold: &[String]) -> Vec<String> {
    hidden.retain(|id| !unfold.iter().any(|asked| asked == id || asked == "all"));
    hidden
}

/// `ask` with the cursors at the ticks `at`, which `window` has to show.
fn marked(ask: Ask, at: &[i64], window: &Range<i64>, header: &Header) -> Result<Ask> {
    if let Some(&out) = at.iter().find(|&&t| t < window.start || t > window.end) {
        let said = |t| seconds(t, header);
        bail!(
            "--cursor: {} is outside the window, which goes from {} to {}",
            said(out),
            said(window.start),
            said(window.end)
        );
    }
    Ok(match *at {
        [] => ask,
        [a] => ask.cursors([Some(a), None]),
        [a, b] => ask.cursors([Some(a), Some(b)]),
        _ => bail!("--cursor marks one time or two, A and B"),
    })
}

/// Runs `tickwave render`.
pub fn run(registry: &Registry, mut asked: RenderArgs) -> Result<()> {
    // `-` is standard output, as no -o is.
    let to_standard = (asked.output.take_if(|o| crate::output::is_standard(o))).is_some();
    let format = format_of(asked.format, asked.output.as_deref())?;
    if to_standard && format == Format::Png && std::io::stdout().is_terminal() {
        bail!("-o -: standard output is a terminal, and a PNG isn't text. Give a file's name");
    }
    if let (Some(Background::Colour(_)), Some(_)) = (asked.background, asked.face) {
        bail!(
            "--face with a --background colour: a colour takes the ink that reads on it; leave out \
             --face"
        );
    }
    let colours = match (format, asked.face) {
        (Format::Svg, Some(_)) => {
            bail!("--face is a PNG's: an SVG follows the reader's face, day or night")
        }
        (_, Some(Face::Night)) => Colours::Night,
        _ => Colours::Day,
    };
    let size = Size::of(asked.width, asked.scale, asked.dpi)?;
    let found = asked.sidecar.is_none() && crate::recording::is_recording(&asked.recording);
    if found {
        asked.sidecar = sidecar::found(&asked.recording);
    }
    let path = &asked.recording;
    if let Some(output) = &asked.output {
        let reads = [Some(path), asked.sidecar.as_ref()];
        crate::output::check_or_standard(output, reads.into_iter().flatten().map(|p| &**p))?;
    }
    let (mut file, footer, made) = opened(registry, &asked)?;
    let sidecar = match &asked.sidecar {
        Some(s) if found => beside(path, s, &footer).map(|files| (s.as_path(), files)),
        Some(s) => Some((
            s.as_path(),
            sidecar::load_sidecar(&footer.header, path, s)?.1,
        )),
        None => {
            sidecar::say_later_bundled(path, &mut file, &footer);
            None
        }
    };
    let rec = Recording::open(Arc::new(file.try_clone()?), Cache::new(CACHE))
        .with_context(|| format!("reading {}", path.display()))?;
    let rec = match &sidecar {
        Some((s, files)) => rec
            .with_sidecar(&files[0].1, &sidecar::included(files))
            .with_context(|| format!("reading {}", s.display()))?,
        None => rec,
    };
    let given = recipe(registry, &asked, &footer, made)?;
    let rec = match &given {
        Some(recipe) => rec.with_analyses(recipe.to_tables())?,
        None => rec,
    };
    // A citation of an item that one of the decoders given decodes.
    let cites = |id: &str| {
        let analyses = given.iter().flat_map(|r| &r.analyses);
        analyses
            .map(|a| a.id.as_str())
            .any(|a| id.split('/').next() == Some(a))
    };
    let rec = Arc::new(rec);
    if let Some(id) = &asked.persistence {
        let sidecar = sidecar.as_ref().map(|(s, files)| (*s, files));
        let table = table_of(path, &mut file, &footer, sidecar, &rec, id)?;
        return fold(registry, &asked, &rec, table, size, format, colours);
    }
    // A sidecar that doesn't read stores no view: the whole recording and every channel.
    let stored = rec.stored_view().ok().flatten().unwrap_or_default();
    let given = sidecar.as_ref().map(|(s, files)| (*s, files));
    let at = asked.window.of(&footer.header, |id| {
        sidecar::note(path, &mut file, &footer, given, id)
    })?;
    let window = match (at, &asked.annotation) {
        (Some(at), None) => Window::Given(at, None),
        (None, Some(id)) if cites(id) => Window::Decoded {
            sidecar: path.clone(),
            id: id.clone(),
        },
        (None, Some(id)) => {
            let found = sidecar::notes_of(path, &mut file, &footer, given)?;
            let (sidecar, notes) = found.with_context(|| {
                format!(
                    "{}: bundles no sidecar to find {id} in; give --sidecar",
                    path.display()
                )
            })?;
            match Note::of(&notes, id) {
                Some(s) => {
                    let window = inset_window(s.start, s.end, rec.length(), Pad::default());
                    Window::Given(window, Some(s))
                }
                // An alias of a decoded item or a citation, which the render's decode finds.
                None => Window::Decoded {
                    sidecar,
                    id: id.clone(),
                },
            }
        }
        (None, None) => {
            // The stored view's span, as a viewer opens at it where the host gives no window.
            let start = stored.start.unwrap_or(0);
            let end = stored.end.unwrap_or(rec.length());
            if start >= end {
                bail!("{}: holds no span to draw; give --window", path.display());
            }
            Window::Given(start..end, None)
        }
        (Some(_), Some(_)) => bail!("give --window or --annotation, one of the two"),
    };
    let (channels, lengths) = drawn(path, &rec, &asked, stored.channels)?;
    let name = |&c: &usize| rec.channels()[c].name.clone();
    let names: Vec<String> = channels.iter().map(name).collect();
    // Ctrl-C ends the process, before anything is written: the image goes out whole once drawn.
    let cancel = AtomicBool::new(false);
    // One decode draws the rows and finds the decoded item a window is asked over.
    let mut decode = match &window {
        Window::Given(window, _) => Decode::bind(&rec, registry, Some(window), None)?,
        Window::Decoded { id, .. } => Decode::bind(&rec, registry, None, Some(id))?,
    };
    say_left_out(path, decode.as_ref());
    if let Some(d) = &mut decode {
        d.hide(still_hidden(stored.hidden_decoders, &asked.unfold));
        if let Some(name) = d.from_start() {
            say_from_start(&asked, name);
        }
        d.run(&cancel)?;
    }
    let (window, over) = match window {
        Window::Given(window, over) => (window, over),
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
    let ask = plain(&asked, size, window.clone(), channels)
        .lengths(lengths)
        .unfold(unfolded(&asked.unfold, decode.as_ref())?);
    let ask = match (over, &asked.annotation) {
        (Some(s), Some(id)) => ask.annotation(id, s.start, s.end),
        _ => ask,
    };
    let cursors = asked.cursors.iter().map(|at| {
        at.of(&footer.header, "--cursor", |id| {
            sidecar::note(path, &mut file, &footer, given, id)
        })
    });
    let cursors = cursors.collect::<Result<Vec<_>>>()?;
    let ask = marked(ask, &cursors, &window, &footer.header)?;
    let bars = Bars::default();
    let scene = render_with(&rec, &ask, decode, &cancel, &|row, done, total| {
        bars.tell(&names, row, done, total)
    })?;
    drop(bars);
    let bytes = match format {
        Format::Svg => scene.svg()?.into_bytes(),
        Format::Png => size.png(&scene, colours)?,
    };
    match &asked.output {
        Some(o) => {
            crate::output::write_atomically(o, |f| Ok(f.write_all(&bytes)?))?;
            info!(
                "{}: {} to {} ticks, {}, {} bytes",
                o.display(),
                window.start,
                window.end,
                number_of(names.len() as u64, "channel", "channels"),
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
    fn a_width_draws_at_most_65536_device_pixels_across() {
        let refusal = |width, scale, dpi| {
            Size::of(width, scale, dpi)
                .err()
                .map(|e: anyhow::Error| e.to_string())
        };
        assert_eq!(refusal(Width::Px(32_768.0), None, None), None);
        assert_eq!(
            refusal(Width::Px(32_768.1), None, None).unwrap(),
            "--width 32768.1 at --scale 2 is 65537 device pixels across, and render draws at most \
             65536: give a smaller --width or --scale"
        );
        // An A0 poster's long side at 600 dpi is 28,087.
        assert_eq!(refusal(Width::Mm(1189.0), None, Some(600.0)), None);
        // 85 mm with two digits too many in its dpi.
        assert_eq!(
            refusal(Width::Mm(85.0), None, Some(30_000.0)).unwrap(),
            "--width 85mm at --dpi 30000 is 100394 device pixels across, and render draws at most \
             65536: give a smaller --width or --dpi"
        );
    }

    #[test]
    fn a_png_takes_at_most_2_to_the_29_device_pixels() {
        let screen = Size::Screen {
            px: 32_768.0,
            scale: 2.0,
        };
        let paper = Size::Paper {
            mm: 1189.0,
            dpi: 600.0,
        };
        let refusal = |size: Size, px| size.held(px).err().map(|e| e.to_string());
        assert_eq!(refusal(screen, (65_536, 8192)), None);
        assert_eq!(
            refusal(screen, (65_536, 8193)).unwrap(),
            "--width 32768 at --scale 2 is a PNG of 65536 by 8193 device pixels, 536936448 in all, \
             and render draws at most 536870912: draw an SVG, or give a smaller --width or --scale"
        );
        assert!(refusal(screen, (65_537, 8192)).is_some());
        // An A0 sheet at 600 dpi.
        assert_eq!(
            refusal(paper, (28_087, 19_867)).unwrap(),
            "--width 1189mm at --dpi 600 is a PNG of 28087 by 19867 device pixels, 558004429 in \
             all, and render draws at most 536870912: draw an SVG, or give a smaller --width or \
             --dpi"
        );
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
