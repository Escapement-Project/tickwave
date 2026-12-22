//! `tickwave`: convert captures into tickwave's recording format, describe a recording, check one
//! against its source, repair one cut off before its end, re-cut one into full-size blocks, run
//! protocol decoders over one, and open one in a viewer.

mod chart;
mod check;
mod convert;
mod decode;
mod info;
mod open;
mod output;
mod persistence;
mod progress;
mod record;
mod recording;
mod render;
mod sidecar;
mod words;

use std::fs;
use std::io::{BufReader, IsTerminal, Read, Seek, SeekFrom, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use escapement_tickwave_format::annotations;
use escapement_tickwave_format::bundle::Tail;
use escapement_tickwave_format::decode::{DecodeError, FIRST_READ, Footer};
use escapement_tickwave_format::header::{ChannelKind, Header, TRAILER_LEN};
use escapement_tickwave_format::model::{Recording, SourceFormat};
use escapement_tickwave_format::recut::Recutter;
#[cfg(test)]
use escapement_tickwave_format::repair::RepairError;
use escapement_tickwave_format::verify::verify_limited;
#[cfg(test)]
use escapement_tickwave_format::writer::generator_file;
use escapement_tickwave_format::writer::{Compression, MAX_TARGET, WriteOptions};
use escapement_tickwave_import::capture::Capture;
use escapement_tickwave_import::convert::{Keep, Pass, Progress, Settings, counted, set_units};
use escapement_tickwave_import::input::map;
use escapement_tickwave_import::saleae;
use escapement_tickwave_import::saleae::SampleRate;
use escapement_tickwave_import::shape::{Plan, check_time};
use escapement_tickwave_import::{drift, merge, repair};
use tracing::{info, warn};
use tracing_indicatif::IndicatifLayer;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::convert::capture_file;
use crate::output::{copy_then, write_atomically};
use crate::progress::Bars;
use crate::recording::{is_recording, read_footer};
use crate::sidecar::{
    SidecarFiles, include_names, included, load_sidecar, read_sidecar, reported, resolve_bundled,
    resolve_files, resolve_sidecar, sidecar_beside, with_includes,
};
use crate::words::{annotations, blocks, describe_drift, seconds};

/// The most `--block-kib` takes: the writer's largest block size target, in KiB.
const MAX_BLOCK_KIB: i64 = (MAX_TARGET / 1024) as i64;

/// The target the commands' lines are logged under, which each line prints: `INFO tickwave: …`,
/// whichever file logs it.
const TARGET: &str = "tickwave";

#[derive(Parser)]
#[command(
    name = "tickwave",
    version,
    about = "Convert, describe, verify, repair, re-cut, decode, render and open tickwave recordings"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// The most to decode from one block, overview block or strip, in MiB. A recording that needs
    /// more is refused, as a page's reader refuses it unless configured.
    #[arg(long, global = true, default_value_t = 64, value_name = "MIB")]
    max_decoded_mib: u16,
}

#[derive(Subcommand)]
enum Command {
    /// Convert a capture into a tickwave recording. `tickwave verify` checks it against the
    /// capture.
    Convert {
        #[command(subcommand)]
        from: Source,
    },
    /// Describe a recording.
    Info {
        file: PathBuf,
        /// Print the header and the block statistics as JSON.
        #[arg(long)]
        json: bool,
        /// Measure the drift between sources that recorded one periodic signal. It decodes every
        /// block; without it, `info` reads the footer alone.
        #[arg(long)]
        drift: bool,
    },
    /// Check a recording against the source it was converted from, edge by edge and sample by
    /// sample. A moved or trimmed channel is checked through its offset and kept span, and a
    /// merged recording through each source's origin and alignment. Without --against, the
    /// recording is checked on its own, as a recorder's file has no other source: every record's
    /// check, every block decoded and held to the blocks its index places, the overview blocks
    /// and strips against the content, and the content id.
    Verify {
        file: PathBuf,
        /// The source: a capture (for a Saleae export, its directory) or a .tickwave recording.
        /// A merged recording takes one for each recording merged into it, in the merge's order.
        #[arg(long)]
        against: Vec<PathBuf>,
    },
    /// Merge recordings onto one time axis, at the least common multiple of their tick rates, or
    /// at the fastest of them where the multiple has a term past 2^53. A capture goes through
    /// `tickwave convert` first. `tickwave verify` checks the merge against its inputs. A channel
    /// keeps its recording's blocks as they are, unless it is cut, stretched, moved by part of a
    /// tick of its recording, or holds a gap or a break, or its recording's ticks aren't a whole
    /// number of the merge's: such a channel is encoded again.
    Merge(MergeArgs),
    /// Write a copy of a recording with its sidecar's files inside, for a single-file share. The
    /// sidecar is checked first. The copy holds no decode record.
    Bundle {
        recording: PathBuf,
        /// The hand-written TOML file. Its includes are read from beside it.
        sidecar: PathBuf,
        #[arg(
            short,
            long,
            required_unless_present = "check",
            conflicts_with = "check"
        )]
        output: Option<PathBuf>,
        /// Write nothing: compare the recording with the copy bundling it with the sidecar would
        /// write, leaving out both files' auxiliary records, such as a decode record. Exits with
        /// status 0 where they are alike, and 3 where they differ, saying where. Any other
        /// problem, such as a sidecar that fails its check, exits with status 1.
        #[arg(long)]
        check: bool,
    },
    /// Work with a recording's sidecar annotations.
    Annotations {
        #[command(subcommand)]
        command: AnnotationsCommand,
    },
    /// Run protocol decoders over a recording, from its start, and count the items of each kind
    /// they decode, or with --json write each item out. With --record, write what they decode into
    /// the recording as its decode record; with --check, say whether the one it holds is current.
    Decode(DecodeArgs),
    /// Draw a window of a recording as an SVG or a PNG, as the web view draws it: its channels in
    /// rows on one time axis, overlaid where its sidecar overlays them, its annotations in a lane
    /// over the rows, and under them the tracks of any decode its sidecar's [[decode]] tables give.
    /// The decode runs to the recording's end first, from its decode record where that is current.
    /// An SVG follows its reader's day or night, and keeps its text as text.
    Render {
        recording: PathBuf,
        /// The window, as START..END: each end a whole number of the recording's ticks or a
        /// decimal with a unit, as `tickwave open --window` takes it, such as 8ms..27ms. Without it
        /// or --annotation, the span the recording's stored view opens at (its sidecar's `[view]`),
        /// else the whole recording.
        #[arg(long, value_name = "START..END", value_parser = parse_window, conflicts_with = "annotation")]
        window: Option<(String, String)>,
        /// Draw the window an inset shows an annotation over: its span with 6 % of the span either
        /// side, or for a point, the larger of 1,000 ticks and a two-thousandth of the recording
        /// either side. Give an annotation's ID, or a decoded item's citation, such as
        /// swd/transfer/377095057, which the recording's decode record finds where it is current
        /// and a decode from the start finds where it isn't. The lane of notes is the inset's: one
        /// row, of the annotations that lie inside this one's span, and none for a point or where
        /// none does.
        #[arg(long, value_name = "ID")]
        annotation: Option<String>,
        /// A sidecar's hand-written TOML file to draw the recording with, in place of the one it
        /// bundles, as a viewer takes one: its annotations, roles, overlays, decoders and stored
        /// view apply, and --annotation looks in it. Its includes are read from beside it. It is
        /// checked against the recording first, and a problem stops the render.
        #[arg(long)]
        sidecar: Option<PathBuf>,
        /// A channel to draw, by name. Give it once for each, in the order they draw. Without it,
        /// the channels the recording's stored view shows, else every channel. An annotation's own
        /// channels don't choose them, as they don't choose an inset's.
        #[arg(long = "channel", value_name = "NAME")]
        channels: Vec<String>,
        /// The width the image is shown at, in CSS px. Names, axis labels and how crowded a channel
        /// reads are decided at it.
        #[arg(long, default_value_t = 960.0)]
        width: f64,
        /// Draw each channel in a row of its own, though the recording's sidecar overlays some of
        /// them in one.
        #[arg(long)]
        no_overlays: bool,
        /// The values each analog row shows, as a page's `values` attribute: `whole`, the
        /// channel's whole range out to round steps, or `fit`, from the least to the greatest the
        /// window shows. Either way, the names column keeps room for the widest marks each unit
        /// takes.
        #[arg(long, value_enum, default_value = "whole")]
        values: render::Values,
        /// Device pixels a CSS px, at least 0.25. A trace is read and drawn a column a device
        /// pixel, and a PNG has a pixel for each.
        #[arg(long, default_value_t = 2.0)]
        scale: f64,
        /// How finely a channel is read. One whose window holds at most 64 × K edges or samples a
        /// device pixel is read from every one of them, and a busier one from the coarsest
        /// overview level with at least K buckets a device pixel. A K of 1 reads as a viewer does.
        /// `exact` reads every edge or sample, however many, with a bar for its progress.
        #[arg(long, default_value = "64", value_name = "K|exact", value_parser = render::parse_oversample)]
        oversample: escapement_tickwave_view::Oversample,
        /// What to write, svg or png. Where it isn't given, -o's extension says which, .svg or
        /// .png, and without either it's an SVG.
        #[arg(long, value_enum)]
        format: Option<render::Format>,
        /// The face whose colours a PNG takes, day or night: those the SVG falls back on, as a page
        /// that sets none of the design system's tokens shows it. Day where not given. An SVG
        /// takes no --face: it carries both, and follows its reader's.
        #[arg(long, value_enum)]
        face: Option<render::Face>,
        /// The file to write, whole once the image is drawn; standard output without it.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Draw the persistence view the sidecar's [[persistence]] table of this ID gives, in
        /// place of a window: every occurrence of its anchor laid over the others, its window
        /// around each, each pixel shaded by the share of occurrences that pass through it. It
        /// folds every occurrence, decoding the recording first where the table needs decoded
        /// items. The SVG holds the shade as an image the size of the PNG's.
        #[arg(
            long,
            value_name = "ID",
            conflicts_with_all = [
                "window", "annotation", "channels", "no_overlays", "values", "oversample"
            ]
        )]
        persistence: Option<String>,
    },
    /// Write the `tickwave-chart/1` files a chart recipe describes, beside the recipe. Each point
    /// is a sidecar annotation of a recording the recipe names, resolved as `annotations check
    /// --decode` resolves it, and its figures are the annotation's values or its measure as an
    /// inset reads it. A recording whose decode record is missing or stale is decoded instead,
    /// with a line saying so. A problem with the recipe, a sidecar or a figure writes nothing and
    /// exits with status 1, listing every problem found. A broken decode record, its stamps
    /// matching and a part of it not reading, is a problem too, and where it's the only one, the
    /// status is 4, as `annotations check --decode` gives.
    Chart {
        /// The recipe: a TOML file of format `tickwave-chart-recipe/1`. The recordings and
        /// sidecars it names are found relative to it.
        recipe: PathBuf,
        /// Write nothing: compare each chart file with what the recipe writes, byte for byte, and
        /// list each one stale or missing. Exits with status 3 where any is.
        #[arg(long)]
        check: bool,
    },
    /// Finish a recording cut off before its footer, by a crash, a power cut or a full disk: a
    /// copy with every whole record and a footer for them. Each annotation generator's file goes
    /// beside the copy, as `<name>.<source>.jsonl`. Where a record before the cut can't stay in
    /// the copy, a loss's the header can't leave out or an auxiliary one, the recording is re-cut
    /// instead, as `recut` does.
    Repair {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// The zstd level for the overview repair writes.
        #[arg(long, default_value_t = 19)]
        level: i32,
    },
    /// Write a recording again with blocks of the usual size, as one a recorder flushed often
    /// needs. The copy holds the same content, with the same id, and is checked before it is
    /// written. A recording cut off before its end is finished as `repair` would finish it, and
    /// each annotation generator's file goes beside the copy.
    Recut {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// The decoded size each block aims for, in KiB: at most 2048, half the most a block
        /// holds.
        #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(1..=MAX_BLOCK_KIB))]
        block_kib: u32,
        /// The zstd level.
        #[arg(long, default_value_t = 19)]
        level: i32,
    },
    /// Open a recording in the browser or the native viewer. In the browser, the viewer and the
    /// files are served on 127.0.0.1 until Ctrl-C. The page can save annotations to the sidecar.
    Open(OpenArgs),
}

#[derive(Args)]
struct MergeArgs {
    /// Two or more .tickwave recordings, in order.
    #[arg(required = true, num_args = 2..)]
    inputs: Vec<PathBuf>,
    #[arg(short, long)]
    output: PathBuf,
    /// A channel to take, as `<input>:<name>` or `<input>:<name>=<new name>`, inputs counted
    /// from 1. An input with none named gives every channel under its own name; a name
    /// another input took is then `<file stem>/<name>`.
    #[arg(long = "channel", value_name = "N:NAME[=NEW]", value_parser = taken)]
    channels: Vec<(usize, String, Option<String>)>,
    /// Move an input's channels together, as `<input>=<time>`, at the merged rate: a whole
    /// number of merged ticks, or a decimal with a unit, within 0.01 of a merged tick.
    /// Positive moves it later. Or place it by two marks, `<input>=<x>@<y>,<x>@<y>`: each
    /// an event's time in the input's own time and the merged time it takes, which give the
    /// input's move and its stretch.
    #[arg(long = "align", value_name = "N=TIME", value_parser = align)]
    aligns: Vec<(usize, String)>,
    /// Stretch an input's ticks, as `<input>=<a>/<b>` or `<input>=<±N>ppm`: above 1, or a
    /// positive change, says its clock ran slow, so each of its ticks takes longer.
    #[arg(long = "stretch", value_name = "N=RATIO", value_parser = stretch)]
    stretches: Vec<(usize, String)>,
    /// Move an input so its anchor lands on the tick where input 1's lies: `<anchor>` gives
    /// every input one, and `<input>=<anchor>` one input its own, in place of that. An anchor
    /// is `@<id>`, the start of the annotation of that id in the input's sidecar, bundled or
    /// else beside it, resolved as `annotations check --decode` resolves one. Or it is
    /// `<channel>:rise` or `<channel>:fall`, that digital channel's first such edge, and with
    /// `@<time>` after it, its first at or after that time in the input's own time. A channel
    /// goes by the input's own name for it. Input 1 takes an anchor where any input does, and
    /// an input takes an anchor or --align, not both.
    #[arg(long = "anchor", value_name = "[N=]ANCHOR", value_parser = anchor)]
    anchors: Vec<(Option<usize>, String, Given)>,
    /// Move an output channel, as `<name>=<time>`, in its source's own ticks: a whole number
    /// of them, or a decimal with a unit, within 0.01 of one. Positive is later.
    #[arg(long = "offset", value_name = "NAME=TIME", value_parser = offset)]
    offsets: Vec<(String, String)>,
    /// Keep only part of an output channel, as `<name>=<from>..<to>`, in its input's own
    /// time, before any alignment or --offset moves it.
    #[arg(long = "keep", value_name = "NAME=FROM..TO", value_parser = keep)]
    keeps: Vec<Keep>,
    /// An analog output channel's unit, as `<name>=<unit>`.
    #[arg(long = "unit", value_parser = pair)]
    units: Vec<(String, String)>,
    /// Overlay the channels the inputs share: for each name two or more inputs give an analog
    /// or derived channel, an `[[overlay]]` table of each input's, by its name in the merge.
    /// The merged recording then bundles nothing, and its whole sidecar goes beside it: a
    /// hand-written file, `<name>.annotations.toml`, with the tables, and the generator files
    /// it carries. Each is a new file, and none overwrites one. Where no name is shared, the
    /// merge bundles its sidecar as it does without --overlay.
    #[arg(long)]
    overlay: bool,
    #[arg(long)]
    title: Option<String>,
    /// Free metadata, as `<key>=<value>`.
    #[arg(long = "meta", value_parser = pair)]
    meta: Vec<(String, String)>,
    /// The zstd level of the channels the merge encodes again.
    #[arg(long, default_value_t = 19)]
    level: i32,
    /// The decoded size each block of a channel the merge encodes again aims for, in KiB: at
    /// most 2048, half the most a block holds.
    #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(1..=MAX_BLOCK_KIB))]
    block_kib: u32,
    #[command(flatten)]
    and_open: AndOpen,
}

#[derive(Args)]
struct DecodeArgs {
    recording: PathBuf,
    /// A recipe: a TOML file of `[[decode]]` tables, each naming a decoder and the channels or
    /// the analysis it reads. Without it or --sidecar, the tables of the sidecar bundled in the
    /// recording.
    #[arg(long, conflicts_with = "sidecar")]
    recipe: Option<PathBuf>,
    /// A sidecar's hand-written TOML file, whose `[[decode]]` tables to run. Its includes are
    /// read from beside it, and it is checked against the recording first.
    #[arg(long)]
    sidecar: Option<PathBuf>,
    /// Only these kinds of item, separated by commas, each `<kind>` of any analysis or
    /// `<analysis>/<kind>`. Analyses that none of them needs are not run.
    #[arg(long, value_delimiter = ',', value_name = "KINDS")]
    kinds: Vec<String>,
    /// Only items that end after this time on the recording's axis: a whole number of its
    /// ticks, or a decimal with a unit, such as 1.5ms.
    #[arg(long, value_name = "TIME")]
    from: Option<String>,
    /// Only items that start before this time. The decoders stop once each of those has
    /// closed.
    #[arg(long, value_name = "TIME")]
    to: Option<String>,
    /// Write one JSON object a line for each item, in the order the items close: its
    /// citation, kind, span in axis ticks, label, fields, links, who drives the line, and
    /// its kind's measure as an inset shows it.
    #[arg(long)]
    json: bool,
    /// Decode the whole recording and write its decode record into it, in place: its
    /// summaries, how many items start where, and checkpoints, from which a view decodes any
    /// stretch at once. Where the record it holds gives the same result already, the file is
    /// left as it is.
    #[arg(long, conflicts_with_all = ["check", "kinds", "from", "to", "json"])]
    record: bool,
    /// With --record: write a copy with the record here instead, leaving the recording as it
    /// is.
    #[arg(short, long, requires = "record")]
    output: Option<PathBuf>,
    /// Write nothing: exit with status 0 where the recording's decode record is current for
    /// these tables and this version's decoders; 3 where it is missing or stale, its stamps
    /// differing from what the tables bind, naming the analysis; and 4 where its stamps match
    /// and a part of it doesn't read, broken. Any other problem exits with status 1.
    #[arg(long, conflicts_with_all = ["kinds", "from", "to", "json"])]
    check: bool,
    /// With --check: also decode the whole recording again and compare the result with the
    /// record's, exiting with status 4 where the versions match and the results differ.
    #[arg(long, requires = "check", conflicts_with_all = ["kinds", "from", "to", "json"])]
    full: bool,
}

#[derive(Args)]
struct OpenArgs {
    /// The recording: a file, or with --native an http:// or https:// address.
    recording: PathBuf,
    /// Start the installed tickwave-viewer app.
    #[arg(long, conflicts_with_all = ["port", "no_browser"])]
    native: bool,
    /// The sidecar's hand-written TOML file; with --native, a file or an address. Defaults
    /// to `<name>.annotations.toml` beside the recording if it exists.
    #[arg(long)]
    annotations: Option<PathBuf>,
    /// Open at an annotation's ID or a decoded citation, such as swd/read/377094557.
    #[arg(long, value_name = "ID")]
    at: Option<String>,
    /// Open over START..END, in ticks or with time units, such as 377ms..378ms.
    #[arg(long, value_name = "START..END", value_parser = parse_window)]
    window: Option<(String, String)>,
    /// Open on the persistence view the sidecar's `[[persistence]]` table of this ID gives, in
    /// place of the plot.
    #[arg(long, value_name = "ID")]
    persistence: Option<String>,
    #[command(flatten)]
    serve: Serve,
}

#[derive(Args)]
struct Serve {
    /// Browser: the port to serve on. 0 lets the system choose one.
    #[arg(long, default_value_t = 0)]
    port: u16,
    /// Print the viewer's address without starting a browser.
    #[arg(long)]
    no_browser: bool,
}

#[derive(Args)]
struct AndOpen {
    /// Open the recording in the browser once it is written, as `tickwave open` does, and serve
    /// it until Ctrl-C.
    #[arg(long)]
    open: bool,
    /// With --open: the port to serve on. Without it, the system chooses one.
    #[arg(long, requires = "open")]
    port: Option<u16>,
    /// With --open: print the viewer's address without starting a browser.
    #[arg(long, requires = "open")]
    no_browser: bool,
}

impl AndOpen {
    /// The viewer, if the recording is to be opened: had before a conversion starts, so a build
    /// without one is refused before the work rather than after it.
    fn viewer(&self) -> Result<Option<Box<dyn open::Site>>> {
        self.open.then(open::viewer).transpose()
    }

    /// Opens `recording` with `viewer`, if there is one.
    fn serve(&self, viewer: Option<Box<dyn open::Site>>, recording: &Path) -> Result<()> {
        match viewer {
            Some(site) => open_file(
                site,
                recording,
                None,
                &open::At::default(),
                self.port.unwrap_or(0),
                !self.no_browser,
            ),
            None => Ok(()),
        }
    }
}

#[derive(Subcommand)]
enum AnnotationsCommand {
    /// Check a sidecar against its recording: ids, refs, includes, channels, times and the
    /// recording id. Exits non-zero, listing every problem, if any is found.
    Check {
        recording: PathBuf,
        /// The hand-written TOML file. Its includes are read from beside it.
        sidecar: PathBuf,
        /// Print the resolved annotations as JSON.
        #[arg(long)]
        json: bool,
        /// Bind the sidecar's [[decode]] tables and resolve each alias of a decoded item with its
        /// item: its span, label, measure and values. Summaries come from the recording's decode
        /// record and other items from its nearest checkpoint. Where the record is missing, stale
        /// for these tables and this version's decoders, or broken, it decodes the whole recording
        /// instead and reports the record as a problem. Where that is the only one, it exits with
        /// status 3 for a missing or stale record and 4 for a broken one.
        #[arg(long)]
        decode: bool,
        /// Check that the decoded item a page cites directly exists and is of the kind its
        /// citation names, as `<analysis>/<kind>/<anchor>`. Give it once for each citation. Decodes
        /// as --decode does. With --json, prints an object of the annotations and each citation's
        /// kind and span.
        #[arg(long, value_name = "CITATION")]
        cite: Vec<String>,
        /// Decode as --decode does, then resolve each alias and citation again by a pass from the
        /// start of the recording, and compare the two items whole: span, parent, status, fields,
        /// links and parts, though not elements, which the decode record and the check keep none
        /// of. Exits with status 4 where they differ, naming the citation and the first
        /// difference. Without a current decode record there is nothing to compare, and it exits
        /// as --decode does.
        #[arg(long)]
        full: bool,
        /// Check a persistence view a page shows, by its [[persistence]] table's ID: the sidecar
        /// has the table and keeps it, and each of its anchors has an occurrence in its span. Give
        /// it once for each table. Decodes as --decode does where an anchor, the paint or an
        /// `@<id>` span needs decoded items. It stops at each table's first occurrences, so it
        /// counts none. With --json, prints an object of the annotations and the tables checked.
        #[arg(long, value_name = "ID")]
        persistence: Vec<String>,
    },
}

#[derive(Subcommand)]
enum Source {
    /// Saleae Logic 2's binary export: a directory with one file a channel.
    Saleae {
        dir: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// A channel to take, as `<file stem>=<name>`, such as `digital_3_0=SWCLK`. Channels not
        /// named are left out.
        #[arg(long = "channel", value_parser = pair, required = true)]
        channels: Vec<(String, String)>,
        /// The sample rate, in hertz, with an optional k, M or G, such as 50M. A version 0
        /// export (from a Logic 8, Logic Pro 8 or Logic Pro 16) doesn't record its digital
        /// channels' rate: without this, it is inferred from the export's edges.
        #[arg(long, value_name = "HZ")]
        rate: Option<SampleRate>,
        #[command(flatten)]
        common: Common,
        #[command(flatten)]
        and_open: AndOpen,
    },
    /// A sigrok session file (`.sr`), as PulseView, sigrok-cli and verge write them.
    Sigrok {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// A channel to take, as `<probe name>=<name>`. Without any, every enabled channel goes
        /// in under its own name.
        #[arg(long = "channel", value_parser = pair)]
        channels: Vec<(String, String)>,
        #[command(flatten)]
        common: Common,
        #[command(flatten)]
        and_open: AndOpen,
    },
    /// A value change dump (`.vcd`). One-bit signals only; the rest are listed as skipped.
    Vcd {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// A signal to take, as `<scope path>=<name>`, such as `top.dut.clk=CLK`. Without any,
        /// every one-bit signal goes in under its scope path.
        #[arg(long = "channel", value_parser = pair)]
        channels: Vec<(String, String)>,
        #[command(flatten)]
        common: Common,
        #[command(flatten)]
        and_open: AndOpen,
    },
}

#[derive(Args)]
struct Common {
    #[arg(long)]
    title: Option<String>,
    /// Free metadata, as `<key>=<value>`, such as `firmware=verge`.
    #[arg(long = "meta", value_parser = pair)]
    meta: Vec<(String, String)>,
    /// The zstd level.
    #[arg(long, default_value_t = 19)]
    level: i32,
    /// The decoded size each block aims for, in KiB: at most 2048, half the most a block holds.
    #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(1..=MAX_BLOCK_KIB))]
    block_kib: u32,
    /// An analog channel's unit, as `<name>=<unit>`, where the source does not state one.
    #[arg(long = "unit", value_parser = pair)]
    units: Vec<(String, String)>,
    /// Move a channel along the time axis, as `<name>=<time>`, such as `SWCLK=-40ns`. A positive
    /// time moves it later. The name is the one stored, after --channel. The time is the source's:
    /// a whole number of its ticks, or a decimal with a unit (s, ms, us, ns, ps), within 0.01 of a
    /// tick.
    #[arg(long = "offset", value_name = "NAME=TIME", value_parser = offset)]
    offsets: Vec<(String, String)>,
    /// Keep only part of a channel, as `<name>=<from>..<to>`, such as `SWCLK=1.2ms..2ms`; either
    /// end may be left open, as in `SWCLK=1.2ms..`. The times are the channel's own in the
    /// source, before any --offset moves it, and round to the nearest tick.
    #[arg(long = "keep", value_name = "NAME=FROM..TO", value_parser = keep)]
    keeps: Vec<Keep>,
}

fn pair(s: &str) -> Result<(String, String), String> {
    let (k, v) = s
        .split_once('=')
        .ok_or_else(|| format!("expected <key>=<value>, got {s:?}"))?;
    if k.is_empty() || v.is_empty() {
        return Err(format!("expected <key>=<value>, got {s:?}"));
    }
    Ok((k.to_owned(), v.to_owned()))
}

/// `<input>:<name>` or `<input>:<name>=<new>`, the input counted from 1.
fn taken(s: &str) -> Result<(usize, String, Option<String>), String> {
    let wrong = || format!("expected <input>:<name> or <input>:<name>=<new name>, got {s:?}");
    let (input, rest) = s.split_once(':').ok_or_else(wrong)?;
    let input: usize = input.parse().ok().filter(|&n| n >= 1).ok_or_else(wrong)?;
    let (name, new) = match rest.split_once('=') {
        Some((name, new)) => (name, Some(new)),
        None => (rest, None),
    };
    if name.is_empty() || new.is_some_and(str::is_empty) {
        return Err(wrong());
    }
    Ok((input, name.to_owned(), new.map(str::to_owned)))
}

/// `<input>=<time>` or `<input>=<x>@<y>,<x>@<y>`, the input counted from 1.
fn align(s: &str) -> Result<(usize, String), String> {
    let wrong = || format!("expected <input>=<time> or <input>=<x>@<y>,<x>@<y>, got {s:?}");
    let (input, time) = s.split_once('=').ok_or_else(wrong)?;
    let input: usize = input.parse().ok().filter(|&n| n >= 1).ok_or_else(wrong)?;
    match time.split_once(',') {
        None => check_time(time)?,
        Some((a, b)) => {
            for mark in [a, b] {
                let (x, y) = mark.split_once('@').ok_or_else(wrong)?;
                check_time(x)?;
                check_time(y)?;
            }
        }
    }
    Ok((input, time.to_owned()))
}

/// `<input>=<a>/<b>` or `<input>=<±N>ppm`, the input counted from 1.
fn stretch(s: &str) -> Result<(usize, String), String> {
    let wrong = || format!("expected <input>=<a>/<b> or <input>=<±N>ppm, got {s:?}");
    let (input, ratio) = s.split_once('=').ok_or_else(wrong)?;
    let input: usize = input.parse().ok().filter(|&n| n >= 1).ok_or_else(wrong)?;
    merge::parse_stretch(ratio)?;
    Ok((input, ratio.to_owned()))
}

/// What an `--anchor` gives: an annotation's id, or an edge.
#[derive(Clone)]
enum Given {
    Annotation(String),
    Edge(merge::Anchor),
}

/// `<anchor>` or `<input>=<anchor>`, the input counted from 1, with the anchor's text: `@<id>`, or
/// an edge as `merge::Anchor::edge` reads one.
fn anchor(s: &str) -> Result<(Option<usize>, String, Given), String> {
    let numbered = s
        .split_once('=')
        .and_then(|(n, rest)| Some((n.parse::<usize>().ok()?, rest)));
    let (input, text) = match numbered {
        Some((0, _)) => return Err(format!("{s:?}: inputs are counted from 1")),
        Some((n, rest)) => (Some(n), rest),
        None => (None, s),
    };
    let given = match text.strip_prefix('@') {
        Some("") => return Err(format!("{s:?}: an annotation's anchor is @<id>")),
        Some(id) => Given::Annotation(id.to_owned()),
        None => Given::Edge(merge::Anchor::edge(text)?),
    };
    Ok((input, text.to_owned(), given))
}

fn offset(s: &str) -> Result<(String, String), String> {
    let (name, time) = pair(s).map_err(|_| format!("expected <name>=<time>, got {s:?}"))?;
    check_time(&time)?;
    Ok((name, time))
}

fn keep(s: &str) -> Result<Keep, String> {
    let wrong = || format!("expected <name>=<from>..<to>, got {s:?}");
    let (name, span) = s
        .split_once('=')
        .filter(|(name, _)| !name.is_empty())
        .ok_or_else(wrong)?;
    let (from, to) = span.split_once("..").ok_or_else(wrong)?;
    let end = |time: &str| -> Result<Option<String>, String> {
        if time.trim().is_empty() {
            return Ok(None);
        }
        check_time(time)?;
        Ok(Some(time.to_owned()))
    };
    Ok((name.to_owned(), end(from)?, end(to)?))
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        // A reader that stops early, as `head` does, closes the pipe: it has what it wanted.
        Err(e)
            if e.chain().any(|c| {
                c.downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe)
            }) =>
        {
            std::process::ExitCode::SUCCESS
        }
        // The problems are printed already: the status tells this one from the rest.
        Err(e) if e.downcast_ref::<check::OnlyNoRecord>().is_some() => {
            std::process::ExitCode::from(check::NO_RECORD_EXIT)
        }
        Err(e) if let Some(&Exit(status)) = e.downcast_ref::<Exit>() => {
            std::process::ExitCode::from(status)
        }
        Err(e) => {
            eprintln!("Error: {e:?}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// A command that has said what it found, and ends with this exit status.
#[derive(Debug)]
pub struct Exit(pub u8);

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "exit status {}", self.0)
    }
}

impl std::error::Error for Exit {}

fn run() -> Result<()> {
    let indicatif = IndicatifLayer::new();
    tracing_subscriber::registry()
        .with(LevelFilter::INFO)
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(indicatif.get_stderr_writer())
                // Colour only for a person at a terminal: a pipe, a log or CI takes the codes as text.
                .with_ansi(
                    std::io::stderr().is_terminal()
                        && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()),
                ),
        )
        .with(indicatif)
        .init();
    let cli = Cli::parse();
    execute(cli.command, usize::from(cli.max_decoded_mib) << 20)
}

/// Runs `command`, decoding at most `max` bytes from one frame.
fn execute(command: Command, max: usize) -> Result<()> {
    match command {
        Command::Convert { from } => convert::run(from),
        Command::Info { file, json, drift } => info::run(&file, json, drift),
        Command::Verify { file, against } => verify_file(&file, &against, max),
        Command::Merge(MergeArgs {
            inputs,
            output,
            channels,
            aligns,
            stretches,
            anchors,
            offsets,
            keeps,
            units,
            overlay,
            title,
            meta,
            level,
            block_kib,
            and_open,
        }) => {
            let viewer = and_open.viewer()?;
            let hand = sidecar_beside(&output);
            if overlay && fs::symlink_metadata(&hand).is_ok() {
                return Err(there_already(&hand));
            }
            let mut settings = merge::Settings {
                inputs: vec![merge::InputSettings::default(); inputs.len()],
                offsets,
                keeps,
                units,
                title,
                meta: meta.into_iter().collect(),
                level,
                block_kib,
                stem: stem_of(&output),
                overlay,
            };
            for (n, name, new) in channels {
                settings
                    .inputs
                    .get_mut(n - 1)
                    .with_context(|| {
                        format!("--channel {n}:{name}: there are {} inputs", inputs.len())
                    })?
                    .channels
                    .push((name, new));
            }
            for (n, time) in aligns {
                let input = settings.inputs.get_mut(n - 1).with_context(|| {
                    format!("--align {n}={time}: there are {} inputs", inputs.len())
                })?;
                if input.align.replace(time).is_some() {
                    bail!("input {n} is given an alignment twice");
                }
            }
            for (n, ratio) in stretches {
                let input = settings.inputs.get_mut(n - 1).with_context(|| {
                    format!("--stretch {n}={ratio}: there are {} inputs", inputs.len())
                })?;
                if input.stretch.replace(ratio).is_some() {
                    bail!("input {n} is given a stretch twice");
                }
            }
            anchor_inputs(&inputs, anchors, &mut settings)?;
            merge_files(&inputs, &output, &settings)?;
            and_open.serve(viewer, &output)
        }
        Command::Bundle {
            recording,
            sidecar,
            output,
            check,
        } => match output {
            Some(output) if !check => bundle_file(&recording, &sidecar, &output),
            _ => bundle_check(&recording, &sidecar),
        },
        Command::Annotations {
            command:
                AnnotationsCommand::Check {
                    recording,
                    sidecar,
                    json,
                    decode,
                    cite,
                    full,
                    persistence,
                },
        } => check_annotations(
            &recording,
            &sidecar,
            json,
            decode || full,
            full,
            &cite,
            &persistence,
            &mut std::io::stdout(),
        ),
        Command::Decode(DecodeArgs {
            recording,
            recipe,
            sidecar,
            kinds,
            from,
            to,
            json,
            record,
            output,
            check,
            full,
        }) => {
            let tables = match (&recipe, &sidecar) {
                (Some(r), _) => record::Tables::Recipe(r),
                (None, Some(s)) => record::Tables::Sidecar(s),
                (None, None) => record::Tables::Bundled,
            };
            let registry = escapement_tickwave_decoders::recipe::registry();
            let options = escapement_tickwave_decode::record::Options::default();
            if record {
                return record::write(&registry, &recording, output.as_deref(), tables, options);
            }
            if check {
                return record::check(&registry, &recording, tables, full, options);
            }
            let (mut file, _, footer) = read_footer(&recording)?;
            let recipe = record::recipe_of(&recording, &mut file, &footer, tables)?;
            drop(file);
            let asked = decode::Asked {
                kinds,
                from,
                to,
                json,
            };
            // Through the bars' writer only on a terminal, where they share the screen.
            if std::io::stdout().is_terminal()
                && let Some(w) = tracing_indicatif::writer::get_indicatif_stdout_writer()
            {
                let mut out = std::io::BufWriter::with_capacity(1 << 16, w);
                decode::decode(&registry, &recording, recipe, &asked, &mut out)
            } else {
                let mut out = std::io::BufWriter::with_capacity(1 << 16, std::io::stdout().lock());
                decode::decode(&registry, &recording, recipe, &asked, &mut out)
            }
        }
        Command::Render {
            recording,
            window,
            annotation,
            sidecar,
            channels,
            width,
            no_overlays,
            values,
            scale,
            oversample,
            format,
            face,
            output,
            persistence,
        } => {
            let registry = escapement_tickwave_decoders::recipe::registry();
            render::run(
                &registry,
                render::Asked {
                    recording,
                    window,
                    annotation,
                    sidecar,
                    channels,
                    width,
                    overlays: !no_overlays,
                    values,
                    scale,
                    oversample,
                    format,
                    face,
                    output,
                    persistence,
                },
            )
        }
        Command::Chart { recipe, check } => chart::run(
            &escapement_tickwave_decoders::recipe::registry(),
            &recipe,
            check,
        ),
        Command::Repair {
            file,
            output,
            level,
        } => repair_file(&file, &output, level),
        Command::Recut {
            input,
            output,
            block_kib,
            level,
        } => recut_file(
            &input,
            &output,
            WriteOptions::default()
                .with_level(level)
                .with_block_bytes(block_kib as usize * 1024)
                .with_compression(Compression::Offload),
        ),
        Command::Open(OpenArgs {
            recording,
            native,
            annotations,
            at,
            window,
            persistence,
            serve,
        }) => {
            let at = open::At {
                annotation: at,
                window,
                persistence,
            };
            if native {
                let annotations = annotations.as_deref().map(Path::as_os_str);
                open::launch_native(&open::native_args(recording.as_os_str(), annotations, &at))
            } else if is_address(&recording) {
                bail!(
                    "tickwave open serves recordings from this computer: open {} on the Open \
                     page, or with --native",
                    recording.display()
                )
            } else {
                open_file(
                    open::viewer()?,
                    &recording,
                    annotations.as_deref(),
                    &at,
                    serve.port,
                    !serve.no_browser,
                )
            }
        }
    }
}

/// The capture at `against` imported as the source `source` of the recording `h` says it was: its
/// channels of that source by their source names, under the recording's names and units.
fn capture(h: &Header, source: usize, against: &Path) -> Result<Recording> {
    let wanted: Vec<(String, String)> = h
        .channels
        .iter()
        .filter(|c| c.source as usize == source)
        .map(|c| (c.source_name.clone(), c.name.clone()))
        .collect();
    let stated = &h.sources[source];
    let (capture, rate) = match &stated.format {
        SourceFormat::SaleaeBinary1 => (Capture::Saleae(saleae::export_files(against)?), None),
        // A version 0 export's digital files don't record the rate the recording was made at.
        SourceFormat::SaleaeBinary0 => (
            Capture::Saleae(saleae::export_files(against)?),
            Some(
                SampleRate::of_timebase(stated.timebase)
                    .context("the source's timebase is not a whole number of hertz")?,
            ),
        ),
        SourceFormat::SigrokSr => {
            let (name, input) = capture_file(against)?;
            (Capture::Sigrok { name, input }, None)
        }
        SourceFormat::Vcd => {
            let (name, input) = capture_file(against)?;
            (Capture::Vcd { name, input }, None)
        }
        SourceFormat::Other(name) => bail!(
            "{}: verifying against {name} sources is not supported; give its .tickwave",
            against.display()
        ),
    };
    let recording = capture.read(&wanted, rate, &Bars::default())?;
    let units: Vec<(String, String)> = h
        .channels
        .iter()
        .filter(|c| c.source as usize == source)
        .filter_map(|c| match &c.data {
            ChannelKind::Analog { unit, .. } => Some((c.name.clone(), unit.clone())),
            ChannelKind::Digital { .. } | ChannelKind::Other { .. } => None,
        })
        .collect();
    Ok(set_units(recording, &units)?)
}

fn verify_file(file: &Path, against: &[PathBuf], max: usize) -> Result<()> {
    let (mut opened, _, head) = read_footer(file)?;
    let h = &head.header;
    let one_capture = h.sources.len() == 1 && against.len() == 1 && !is_recording(&against[0]);
    let source = if against.is_empty() {
        // The recording as its index places its blocks, against its records read in order.
        let input = map(file).with_context(|| format!("reading {}", file.display()))?;
        escapement_tickwave_import::recording::read(input)
            .with_context(|| format!("reading {}", file.display()))?
            .1
    } else if one_capture {
        // A conversion: its moves and cuts from the header, its origin among them.
        let source = capture(h, 0, &against[0])?;
        let mut plan = Plan::of_header(&source, h)
            .context("the recording's moves and cuts do not fit its source")?;
        if plan.cuts_edges() {
            plan.count(capture(h, 0, &against[0])?);
        }
        plan.apply(source)
    } else {
        let mut recordings = Vec::with_capacity(against.len());
        let mut at = 0;
        for path in against {
            let recording = if is_recording(path) {
                let input = map(path).with_context(|| format!("reading {}", path.display()))?;
                escapement_tickwave_import::recording::read(input)
                    .with_context(|| format!("reading {}", path.display()))?
                    .1
            } else {
                if at >= h.sources.len() {
                    bail!(
                        "{}: the recording has {} sources, and the recordings before cover them",
                        path.display(),
                        h.sources.len()
                    );
                }
                capture(h, at, path)?
            };
            at += recording.sources.len();
            recordings.push(recording);
        }
        merge::expected(h, recordings).context("the recording does not follow from its inputs")?
    };
    let bars = Bars::default();
    opened.seek(SeekFrom::Start(0))?;
    verify_limited(
        BufReader::with_capacity(1 << 20, opened),
        counted(source, &bars, Pass::Verify),
        max,
    )
    .context("the recording does not match its source")?;
    bars.end(Pass::Verify);
    if against.is_empty() {
        info!(
            target: TARGET,
            "{}: checks on its own: its records, blocks, overview and content id",
            file.display()
        );
    } else {
        let names: Vec<String> = against.iter().map(|p| p.display().to_string()).collect();
        info!(target: TARGET, "{}: matches {}", file.display(), names.join(", "));
    }
    let (h, drifts) = drift::of_file(map(file)?)?;
    for d in &drifts {
        info!(target: TARGET, "{}", describe_drift(&h, d));
    }
    Ok(())
}

/// A path's file name without its extension.
fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// The input at `path` for a merge: its bundled sidecar, or else the one beside it, as `tickwave
/// open` finds one.
/// An input's recording and its sidecar; the caller says which file a failure is about.
fn merge_input(path: &Path) -> Result<merge::Input> {
    if !is_recording(path) {
        bail!("it isn't a tickwave recording: convert a capture with `tickwave convert` first");
    }
    let mut input = merge::Input::read(map(path)?, stem_of(path))?;
    if input.bundled.is_none() {
        let beside = sidecar_beside(path);
        if beside.is_file() {
            input.bundled = Some(read_sidecar(&beside)?.into_iter().collect());
        }
    }
    Ok(input)
}

/// Each input's anchor from `--anchor`'s values, one for an input in place of one for every
/// input: an edge as given, an annotation's start found in the input's sidecar.
fn anchor_inputs(
    inputs: &[PathBuf],
    given: Vec<(Option<usize>, String, Given)>,
    settings: &mut merge::Settings,
) -> Result<()> {
    let mut every = None;
    let mut own = vec![None; inputs.len()];
    for (n, text, anchor) in given {
        let slot = match n {
            None => &mut every,
            Some(n) => own.get_mut(n - 1).with_context(|| {
                format!("--anchor {n}={text}: there are {} inputs", inputs.len())
            })?,
        };
        if slot.replace((text, anchor)).is_some() {
            match n {
                Some(n) => bail!("input {n} is given an anchor twice"),
                None => bail!("every input is given an anchor twice"),
            }
        }
    }
    let mut registry = None;
    for (j, (path, mine)) in inputs.iter().zip(own).enumerate() {
        let Some((text, given)) = mine.or_else(|| every.clone()) else {
            continue;
        };
        let anchor = match given {
            Given::Edge(anchor) => anchor,
            Given::Annotation(id) => {
                let registry =
                    registry.get_or_insert_with(escapement_tickwave_decoders::recipe::registry);
                merge::Anchor::Tick(annotation_start(registry, path, &id).map_err(|e| {
                    anyhow::anyhow!(
                        "input {} ({}): its anchor {text}: {e:#}",
                        j + 1,
                        stem_of(path)
                    )
                })?)
            }
        };
        settings.inputs[j].anchor = Some(anchor);
    }
    Ok(())
}

/// The start of the annotation `id` in the sidecar a merge takes with the recording at `path`,
/// the one it bundles or else the one beside it, resolved as `annotations check --decode`
/// resolves it.
fn annotation_start(
    registry: &escapement_tickwave_decode::recipe::Registry,
    path: &Path,
    id: &str,
) -> Result<i64> {
    let (mut file, _, footer) = read_footer(path)?;
    let (sidecar, files, checked) = match record::bundled(path, &mut file, &footer)? {
        Some((name, files)) => {
            let checked = reported(&name, resolve_bundled(&footer.header, &files))?;
            (name, files, checked)
        }
        None => {
            let beside = sidecar_beside(path);
            if !beside.is_file() {
                bail!(
                    "it bundles no sidecar, and has none beside it, {}",
                    beside.display()
                );
            }
            let (checked, files) = load_sidecar(&footer.header, path, &beside)?;
            (beside, files, checked)
        }
    };
    let (annotations, broken) =
        check::resolved(registry, path, &footer, &sidecar, &files, &checked)?;
    if broken > 0 {
        bail!(
            "{}: the recording's decode record is broken",
            sidecar.display()
        );
    }
    (annotations.iter())
        .find(|a| a["id"] == id)
        .and_then(|a| a["start"].as_i64())
        .with_context(|| format!("{} has no annotation {id:?}", sidecar.display()))
}

/// The refusal of a merge whose sidecar would go where `path` is already.
fn there_already(path: &Path) -> anyhow::Error {
    anyhow::anyhow!(
        "{} is there already, and --overlay writes the merged recording's sidecar beside it: \
         move it, or merge without --overlay",
        path.display()
    )
}

/// Writes each of `files` beside `output`, each a new file, or fails naming the one it can't
/// write. Each file it creates goes in `written`, the one it failed to fill too, for the caller to
/// remove where the merge fails.
fn write_beside(
    output: &Path,
    files: &[(String, String)],
    written: &mut Vec<PathBuf>,
) -> Result<()> {
    for (name, text) in files {
        let path = output.with_file_name(name);
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut f| {
                written.push(path.clone());
                f.write_all(text.as_bytes())?;
                f.sync_all()
            })
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => there_already(&path),
                _ => anyhow::Error::new(e).context(format!("writing {}", path.display())),
            })?;
    }
    Ok(())
}

fn merge_files(
    inputs: &[PathBuf],
    output: &Path,
    settings: &merge::Settings,
) -> Result<merge::Merged> {
    let started = Instant::now();
    let open = || -> Result<Vec<merge::Input>, merge::Error> {
        inputs
            .iter()
            .map(|p| {
                merge_input(p).map_err(|e| {
                    merge::Error::Io(
                        p.display().to_string(),
                        std::io::Error::other(format!("{e:#}")),
                    )
                })
            })
            .collect()
    };
    // A sidecar's files are written before the merged recording is renamed into place: it is
    // kept only once they are, and they are removed where it isn't.
    let mut beside = Vec::new();
    let merged = write_atomically(output, |file| {
        let merged = merge::merge(&open, settings, &Bars::default(), file)?;
        if let Some(files) = &merged.sidecar {
            write_beside(output, files, &mut beside)?;
        }
        Ok(merged)
    });
    let merged = merged.inspect_err(|_| {
        for p in &beside {
            let _ = fs::remove_file(p);
        }
    })?;
    for note in &merged.notes {
        if note.warns() {
            warn!(target: TARGET, "{note}");
        } else {
            info!(target: TARGET, "{note}");
        }
    }
    let len = fs::metadata(output)?.len();
    info!(
        target: TARGET,
        "{}: {:.2} MB, {} blocks, {} in {:.1} s",
        output.display(),
        len as f64 / 1e6,
        blocks(&merged.header),
        merged.header.content_id,
        started.elapsed().as_secs_f64()
    );
    if let Some(files) = &merged.sidecar {
        let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        info!(target: TARGET, "its sidecar, beside it: {}", names.join(", "));
    }
    Ok(merged)
}

/// The JSON `annotations check --json` prints: the annotations alone, or with `--cite` or
/// `--persistence` an object of them with what is cited and the tables checked.
fn check_json(
    annotations: Vec<serde_json::Value>,
    cited: Option<&[check::Cited]>,
    tables: Option<&[String]>,
) -> Result<serde_json::Value> {
    if cited.is_none() && tables.is_none() {
        return Ok(serde_json::Value::Array(annotations));
    }
    let mut printed = serde_json::json!({ "annotations": annotations });
    if let Some(c) = cited {
        printed["cited"] = serde_json::to_value(c)?;
    }
    if let Some(t) = tables {
        printed["persistence"] = (t.iter())
            .map(|id| serde_json::json!({ "id": id }))
            .collect();
    }
    Ok(printed)
}

/// The recording with the sidecar `files`, as a view opens it, for its `[[persistence]]` tables.
fn with_files(
    recording: &Path,
    files: &SidecarFiles,
) -> Result<Arc<escapement_tickwave_view::Recording>> {
    let file = fs::File::open(recording)?;
    let cache = escapement_tickwave_view::Cache::new(64 << 20);
    let rec = escapement_tickwave_view::Recording::open(Arc::new(file), cache)
        .with_context(|| format!("reading {}", recording.display()))?;
    Ok(Arc::new(rec.with_sidecar(&files[0].1, &included(files))?))
}

/// Checks a sidecar against its recording, the JSON written to `out`.
#[expect(clippy::too_many_arguments, reason = "each is the check's own")]
fn check_annotations(
    recording: &Path,
    sidecar: &Path,
    json: bool,
    decode: bool,
    full: bool,
    cite: &[String],
    persistence: &[String],
    out: &mut dyn Write,
) -> Result<()> {
    let (_, _, head) = read_footer(recording)?;
    let (resolved, files) = load_sidecar(&head.header, recording, sidecar)?;
    let rec = match persistence {
        [] => None,
        _ => Some(with_files(recording, &files)?),
    };
    // The views asked for that need the decode, by `Persistence::decodes`, as the check and a
    // render take them.
    let mut decoded = vec![];
    if let Some(rec) = &rec {
        let tables = rec.persistences()?;
        for id in persistence {
            if let Some(t) = tables.iter().find(|t| t.id() == id)
                && t.decodes(rec)?
            {
                decoded.push(id.clone());
            }
        }
    }
    let registry = escapement_tickwave_decoders::recipe::registry();
    if decode || !cite.is_empty() || !decoded.is_empty() {
        let asked = Asked {
            items: decode || !cite.is_empty() || !resolved.pending.is_empty(),
            cite,
            persistence,
            decoded: &decoded,
        };
        return check_decoded(
            &registry, recording, sidecar, &head, &files, &resolved, json, full, &asked, out,
        );
    }
    let mut problems = vec![];
    let checked = match &rec {
        None => vec![],
        Some(rec) => {
            let checked =
                persistence::check(&registry, rec, persistence, &|_| false, &mut problems)?;
            checked.into_iter().map(|(id, _)| id).collect()
        }
    };
    if json {
        // An alias of a decoded item has its `ref` and no span until a decode resolves it
        // (ANNOTATIONS.md, "Resolved annotations").
        let mut list = resolved
            .annotations
            .iter()
            .map(serde_json::to_value)
            .collect::<serde_json::Result<Vec<_>>>()?;
        for (at, alias) in &resolved.pending {
            let mut alias = serde_json::to_value(alias)?;
            alias["source"] = serde_json::Value::Null;
            list.insert((*at).min(list.len()), alias);
        }
        let tables = (!persistence.is_empty()).then_some(&checked[..]);
        let printed = check_json(list, None, tables)?;
        writeln!(out, "{}", serde_json::to_string_pretty(&printed)?)?;
    } else {
        let all = &resolved.annotations;
        let generated = all.iter().filter(|a| a.source.is_some()).count();
        let waiting = match resolved.pending.len() {
            0 => String::new(),
            1 => ", and 1 alias of a decoded item, which a decode resolves".into(),
            n => format!(", and {n} aliases of decoded items, which a decode resolves"),
        };
        info!(
            target: TARGET,
            "{}: {}, {} hand-written and {generated} generated, all check{waiting}",
            sidecar.display(),
            annotations(all.len() as u64),
            all.len() - generated
        );
        if !checked.is_empty() {
            info!(target: TARGET, "{}: {}", sidecar.display(), tables_checked(checked.len()));
        }
    }
    for problem in &problems {
        eprintln!("{}: {problem}", sidecar.display());
    }
    match problems.len() {
        0 => Ok(()),
        1 => bail!("1 problem"),
        n => bail!("{n} problems"),
    }
}

/// `n` persistence tables found an occurrence of each anchor in.
fn tables_checked(n: usize) -> String {
    match n {
        1 => "1 persistence view has an occurrence of each anchor".into(),
        n => format!("{n} persistence views have an occurrence of each anchor"),
    }
}

/// What a check that decodes was asked for.
struct Asked<'a> {
    /// Whether it says what it resolved of the decoded items: `--decode` or `--cite` asked, or the
    /// sidecar has aliases of decoded items.
    items: bool,
    cite: &'a [String],
    persistence: &'a [String],
    /// The views of `persistence` that need the decode.
    decoded: &'a [String],
}

/// Where a check's decoded items came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Resolved {
    /// The decode record, and a pass from the start compared with it (`--full`).
    Compared,
    Record,
    /// A pass from the start alone.
    Pass,
}

/// The lines a check that decodes says what it decoded for: `aliases` aliases of decoded items and
/// `cites` citations where `items`, and each of the persistence views `decoded` names.
fn decoded_lines(
    how: Resolved,
    items: bool,
    aliases: usize,
    cites: usize,
    decoded: &[String],
) -> Vec<String> {
    let mut lines = vec![];
    if items {
        let aliases = match aliases {
            1 => "1 alias of a decoded item".to_owned(),
            n => format!("{n} aliases of decoded items"),
        };
        let cited = match cites {
            1 => "1 citation".to_owned(),
            n => format!("{n} citations"),
        };
        lines.push(match how {
            Resolved::Compared => format!(
                "resolved {aliases} and {cited} from the decode record and by a pass from the \
                 start, and compared them"
            ),
            Resolved::Record => format!("resolved {aliases} and {cited} from the decode record"),
            Resolved::Pass => format!("decoded the recording for {aliases} and {cited}"),
        });
    }
    let quoted: Vec<String> = decoded.iter().map(|id| format!("{id:?}")).collect();
    let views = match &quoted[..] {
        [] => return lines,
        [one] => format!("persistence view {one}"),
        [rest @ .., last] => format!("persistence views {} and {last}", rest.join(", ")),
    };
    lines.push(match how {
        Resolved::Pass => format!("decoded the recording for {views}"),
        Resolved::Compared | Resolved::Record => format!("read the decode record for {views}"),
    });
    lines
}

/// `check --decode` and `--cite`, and `--persistence` of a view that needs the decode: the
/// sidecar's decoded items resolved and its citations checked through `registry`, the JSON
/// written to `out`, with each problem; with `full`, each item from the record compared with an
/// unbroken pass's.
#[expect(clippy::too_many_arguments, reason = "each is the check's own")]
fn check_decoded(
    registry: &escapement_tickwave_decode::recipe::Registry,
    recording: &Path,
    sidecar: &Path,
    footer: &Footer,
    files: &SidecarFiles,
    resolved: &annotations::Checked,
    json: bool,
    full: bool,
    asked: &Asked,
    out: &mut dyn Write,
) -> Result<()> {
    let Asked {
        cite, persistence, ..
    } = *asked;
    let included = included(files);
    let decoded = |how| {
        check::decode(
            registry,
            recording,
            footer,
            &files[0].1,
            &included,
            resolved,
            cite,
            how,
        )
    };
    let mut d = decoded(check::How {
        record: true,
        parts: full,
    })?;
    // Without a current record the first decode was the pass from the start: nothing to compare.
    let compared = full && d.from_record;
    if compared {
        let pass = decoded(check::How {
            record: false,
            parts: true,
        })?;
        let differs = check::compared(&d, &pass);
        d.problems.extend(differs);
    }
    let rec = with_files(recording, files)?;
    let hand = &files[0].1;
    d.problems.extend(check::persistence_bound(
        registry,
        &rec,
        &footer.header,
        hand,
        &included,
    ));
    let checked = match persistence {
        [] => vec![],
        ids => {
            let named = |id: &str| {
                let id = format!("({id:?}): ");
                d.problems.iter().any(|p| p.contains(&id))
            };
            let mut problems = vec![];
            let checked = persistence::check(registry, &rec, ids, &named, &mut problems)?;
            d.problems.extend(problems);
            checked.into_iter().map(|(id, _)| id).collect()
        }
    };
    if json {
        let cited = (!cite.is_empty()).then_some(&d.cited[..]);
        let tables = (!persistence.is_empty()).then_some(&checked[..]);
        let printed = check_json(d.annotations, cited, tables)?;
        writeln!(out, "{}", serde_json::to_string_pretty(&printed)?)?;
    } else {
        let how = match (compared, d.from_record) {
            (true, _) => Resolved::Compared,
            (false, true) => Resolved::Record,
            (false, false) => Resolved::Pass,
        };
        let (aliases, cites) = (resolved.pending.len(), cite.len());
        for line in decoded_lines(how, asked.items, aliases, cites, asked.decoded) {
            info!(target: TARGET, "{}: {line}", sidecar.display());
        }
        if !checked.is_empty() {
            info!(target: TARGET, "{}: {}", sidecar.display(), tables_checked(checked.len()));
        }
    }
    for problem in &d.problems {
        eprintln!("{}: {problem}", sidecar.display());
    }
    match &d.problems[..] {
        [] => Ok(()),
        [only] if check::record_exit(only) == Some(check::NO_RECORD_EXIT) => {
            Err(check::OnlyNoRecord.into())
        }
        [only] if let Some(status) = check::record_exit(only) => Err(Exit(status).into()),
        // A difference is tickwave's fault, as a broken record is (DECODING.md, "From the command
        // line").
        all if all.iter().all(|p| {
            p.starts_with(check::DIFFERS)
                || check::record_exit(p) == Some(check::BROKEN_RECORD_EXIT)
        }) =>
        {
            Err(Exit(check::BROKEN_RECORD_EXIT).into())
        }
        [_] => bail!("1 problem"),
        all => bail!("{} problems", all.len()),
    }
}

/// The copy bundling a sidecar's files into a recording writes, to compare: the recording's first
/// `keep` bytes, then `tail`; or, where the recording is written again, a file of its own and its
/// length.
enum Bundled {
    Append { keep: u64, tail: Vec<u8> },
    Whole(fs::File, u64),
}

impl Bundled {
    fn len(&self) -> u64 {
        match self {
            Bundled::Append { keep, tail } => keep + tail.len() as u64,
            Bundled::Whole(_, len) => *len,
        }
    }

    /// Reads `len` bytes of the copy from `at`, the recording's bytes from `file`.
    fn fetch<'a>(
        &'a mut self,
        file: &'a mut fs::File,
    ) -> impl FnMut(u64, u32) -> Result<Vec<u8>> + 'a {
        let total = self.len();
        move |at, len| {
            let end = at
                .checked_add(u64::from(len))
                .filter(|&e| e <= total)
                .with_context(|| format!("bytes {at} to {at} + {len} past the copy's end"))?;
            match &mut *self {
                Bundled::Whole(copy, _) => record::fetch(copy)(at, len),
                Bundled::Append { keep, tail } => {
                    let mut out = Vec::with_capacity(len as usize);
                    if at < *keep {
                        let upto = end.min(*keep);
                        out.extend(record::fetch(file)(at, (upto - at) as u32)?);
                    }
                    if end > *keep {
                        let from = (at.max(*keep) - *keep) as usize;
                        out.extend_from_slice(&tail[from..(end - *keep) as usize]);
                    }
                    Ok(out)
                }
            }
        }
    }
}

/// What bundling `files` into the recording open as `file`, with footer `head`, changes, at the
/// converter's level.
fn bundled_tail(file: &mut fs::File, head: &Footer, files: SidecarFiles) -> Result<Tail> {
    let footer_record = record::fetch(file)(head.trailer.footer_offset, head.trailer.footer_len)?;
    escapement_tickwave_format::bundle::bundled_tail(
        &footer_record,
        head,
        files.into_iter().collect(),
        bundle_level(),
        record::fetch(file),
    )
}

/// A sidecar is small, and read once: bundled at the converter's level.
fn bundle_level() -> i32 {
    Settings::default().level
}

/// Writes the recording at `recording`, open as `file`, again into `out` through a `Recutter`
/// with `files` as its sidecar, a megabyte at a time.
fn recut_with_sidecar(
    recording: &Path,
    file: &mut fs::File,
    files: std::collections::BTreeMap<String, String>,
    out: &mut dyn Write,
) -> Result<()> {
    let mut recutter = Recutter::new(WriteOptions::default().with_level(bundle_level()));
    recutter.sidecar(files);
    file.seek(SeekFrom::Start(0))?;
    let mut chunk = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        recutter
            .feed(&chunk[..n])
            .with_context(|| format!("reading {}", recording.display()))?;
        out.write_all(recutter.output())?;
        let written = recutter.output().len();
        recutter.consume(written);
    }
    out.write_all(&recutter.finish()?.tail)?;
    Ok(())
}

fn bundle_file(recording: &Path, sidecar: &Path, output: &Path) -> Result<()> {
    let (mut file, _, head) = read_footer(recording)?;
    let (resolved, files) = load_sidecar(&head.header, recording, sidecar)?;
    match bundled_tail(&mut file, &head, files)? {
        Tail::Append { keep, tail } => {
            write_atomically(output, |out| copy_then(&mut file, keep, &tail, out))?
        }
        // A recorder's file: its annotations are written again in parts with the copy.
        Tail::Recut(files) => write_atomically(output, |out| {
            recut_with_sidecar(recording, &mut file, files, out)
        })?,
    }
    let (_, _, check) = read_footer(output)?;
    if check.header.content_id != head.header.content_id {
        bail!("bundling changed the content id");
    }
    info!(
        target: TARGET,
        "{}: {} with {}",
        output.display(),
        recording.display(),
        annotations((resolved.annotations.len() + resolved.pending.len()) as u64)
    );
    Ok(())
}

/// `bundle --check`: whether the recording is alike, but for both files' auxiliary records, to
/// the copy bundling the sidecar into it would write (FORMAT.md, "Files alike but for their
/// auxiliary records"). Fails with `record::STALE_EXIT` where they differ, saying where. The
/// recording is a bundle of the one the sidecar names, so its name isn't held against it.
fn bundle_check(recording: &Path, sidecar: &Path) -> Result<()> {
    use escapement_tickwave_format::auxiliary::{Segment, auxiliary_free};
    let (mut file, _, head) = read_footer(recording)?;
    let files = read_sidecar(sidecar)?;
    reported(sidecar, resolve_bundled(&head.header, &files))?;
    // A copy written again goes to a file of its own, as a recorder's file runs to gigabytes.
    let mut copy = match bundled_tail(&mut file, &head, files)? {
        Tail::Append { keep, tail } => Bundled::Append { keep, tail },
        Tail::Recut(files) => {
            let mut out = tempfile::tempfile().context("a temporary file for the copy")?;
            let mut writer = std::io::BufWriter::new(&mut out);
            recut_with_sidecar(recording, &mut file, files, &mut writer)?;
            writer.flush()?;
            drop(writer);
            let len = out.seek(SeekFrom::End(0))?;
            Bundled::Whole(out, len)
        }
    };
    let footer_record =
        record::fetch(&mut file)(head.trailer.footer_offset, head.trailer.footer_len)?;
    let ours = auxiliary_free(&footer_record, &head, record::fetch(&mut file))?;
    let mut copy_file = file.try_clone()?;
    let copy_head = {
        let len = copy.len();
        let from = len.saturating_sub(FIRST_READ as u64);
        let mut fetch = copy.fetch(&mut copy_file);
        let mut from = from;
        loop {
            let tail = fetch(from, (len - from) as u32)?;
            match Footer::parse(&tail, len) {
                Ok(footer) => break footer,
                Err(DecodeError::NeedFrom(at)) if at < from => from = at,
                Err(e) => return Err(e).context("parsing the copy's footer"),
            }
        }
    };
    let copy_record = copy.fetch(&mut copy_file)(
        copy_head.trailer.footer_offset,
        copy_head.trailer.footer_len,
    )?;
    let theirs = auxiliary_free(&copy_record, &copy_head, copy.fetch(&mut copy_file))?;
    let differ = |why: String| -> Result<()> {
        eprintln!(
            "{}: differs from the copy bundling {} would write: {why}",
            recording.display(),
            sidecar.display()
        );
        Err(Exit(record::STALE_EXIT).into())
    };
    let (ours, theirs) = match (ours, theirs) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(why), _) => return differ(format!("the recording is alike to no file: {why}")),
        (_, Err(why)) => return differ(format!("the copy is alike to no file: {why}")),
    };
    let total: u64 = (ours.iter())
        .map(|s| match s {
            Segment::File { len, .. } => *len,
            Segment::Bytes(b) => b.len() as u64,
        })
        .sum();
    let tail_len = match ours.last() {
        Some(Segment::Bytes(b)) => b.len() as u64,
        _ => 0,
    };
    let at = first_difference(
        &ours,
        &mut record::fetch(&mut file),
        &theirs,
        &mut copy.fetch(&mut copy_file),
    )?;
    if let Some(at) = at {
        let part = if at >= total {
            "past the recording's end".to_owned()
        } else if at < total - tail_len {
            "in its records".to_owned()
        } else if at < total - TRAILER_LEN as u64 {
            "in its footer".to_owned()
        } else {
            "in its trailer".to_owned()
        };
        return differ(format!(
            "at byte {at} of their auxiliary-free forms, {part}"
        ));
    }
    info!(
        target: TARGET,
        "{}: carries {} as it is, but for its auxiliary records",
        recording.display(),
        sidecar.display()
    );
    Ok(())
}

/// Where two auxiliary-free forms first differ, each read through its fetch; None where they are
/// equal, byte for byte.
fn first_difference(
    a: &[escapement_tickwave_format::auxiliary::Segment],
    fa: &mut dyn FnMut(u64, u32) -> Result<Vec<u8>>,
    b: &[escapement_tickwave_format::auxiliary::Segment],
    fb: &mut dyn FnMut(u64, u32) -> Result<Vec<u8>>,
) -> Result<Option<u64>> {
    let mut ra = Form::new(a);
    let mut rb = Form::new(b);
    let mut at = 0u64;
    loop {
        let x = ra.read(1 << 20, fa)?;
        let y = rb.read(1 << 20, fb)?;
        if let Some(k) = x.iter().zip(&y).position(|(p, q)| p != q) {
            return Ok(Some(at + k as u64));
        }
        if x.len() != y.len() {
            return Ok(Some(at + x.len().min(y.len()) as u64));
        }
        if x.is_empty() {
            return Ok(None);
        }
        at += x.len() as u64;
    }
}

/// A reader of an auxiliary-free form, from its start.
struct Form<'a> {
    segments: &'a [escapement_tickwave_format::auxiliary::Segment],
    /// The segment under way, and how far into it.
    k: usize,
    into: u64,
}

impl<'a> Form<'a> {
    fn new(segments: &'a [escapement_tickwave_format::auxiliary::Segment]) -> Self {
        Self {
            segments,
            k: 0,
            into: 0,
        }
    }

    /// The form's next `n` bytes, fewer only at its end.
    fn read(
        &mut self,
        n: usize,
        fetch: &mut dyn FnMut(u64, u32) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        use escapement_tickwave_format::auxiliary::Segment;
        let mut out = Vec::with_capacity(n);
        while out.len() < n && self.k < self.segments.len() {
            let want = (n - out.len()) as u64;
            let (left, got) = match &self.segments[self.k] {
                Segment::File { at, len } => {
                    let take = want.min(len - self.into);
                    (len - self.into, fetch(at + self.into, take as u32)?)
                }
                Segment::Bytes(bytes) => {
                    let from = self.into as usize;
                    let take = (want as usize).min(bytes.len() - from);
                    (
                        (bytes.len() - from) as u64,
                        bytes[from..from + take].to_vec(),
                    )
                }
            };
            self.into += got.len() as u64;
            out.extend_from_slice(&got);
            if got.len() as u64 == left {
                self.k += 1;
                self.into = 0;
            }
        }
        Ok(out)
    }
}

fn repair_file(file: &Path, output: &Path, level: i32) -> Result<()> {
    let len = fs::metadata(file)
        .with_context(|| format!("reading {}", file.display()))?
        .len();
    let repaired =
        match repair::repair_file(file, output, level, &mut |_| ControlFlow::Continue(())) {
            Ok(repaired) => repaired,
            Err(e @ (repair::Error::Shaped | repair::Error::Damaged { .. })) => {
                bail!("{} {e}", file.display())
            }
            Err(repair::Error::Repair(e)) => {
                return Err(e).with_context(|| format!("repairing {}", file.display()));
            }
            Err(repair::Error::Recut(e)) => {
                return Err(e).with_context(|| format!("re-cutting {}", file.display()));
            }
            Err(e) => return Err(e.into()),
        };
    for g in &repaired.generated {
        info!(target: TARGET, "{}: {}", g.path.display(), annotations(g.lines));
    }
    Lines {
        left_out: repaired.left_out,
        carried: repaired.carried,
    }
    .report();
    let h = &repaired.header;
    match repaired.made {
        repair::Made::Kept { bytes } => info!(
            target: TARGET,
            "{}: {bytes} of {len} bytes kept, {} blocks to {}, {}",
            output.display(),
            blocks(h),
            seconds(h.length, h),
            h.content_id
        ),
        repair::Made::Recut { why } => info!(
            target: TARGET,
            "{}: re-cut, as {why}; {} blocks to {}, {}",
            output.display(),
            blocks(h),
            seconds(h.length, h),
            h.content_id
        ),
        _ => {}
    }
    Ok(())
}

/// What repair or a re-cut says of the annotation lines it wrote again: each it left out, as it
/// would not resolve, and, by generator, what it carried that this version doesn't know.
struct Lines {
    left_out: Vec<String>,
    carried: Vec<String>,
}

impl Lines {
    fn report(&self) {
        for why in &self.left_out {
            warn!(target: TARGET, "left out an annotation that would not resolve: {why}");
        }
        for what in &self.carried {
            info!(target: TARGET, "{what}");
        }
    }
}

fn recut_file(input: &Path, output: &Path, options: WriteOptions) -> Result<()> {
    let len = fs::metadata(input)
        .with_context(|| format!("reading {}", input.display()))?
        .len();
    let started = Instant::now();
    let recut = match repair::recut_file(input, output, options, &mut |_| ControlFlow::Continue(()))
    {
        Ok(recut) => recut,
        Err(repair::Error::Shaped) => bail!(
            "{} is cut off, and it states the spans its channels keep, as a moved, trimmed or \
             merged recording does, so it isn't finished: make it again from its sources",
            input.display()
        ),
        Err(repair::Error::Recut(e)) => {
            return Err(e).with_context(|| format!("re-cutting {}", input.display()));
        }
        Err(e) => return Err(e.into()),
    };
    Lines {
        left_out: recut.left_out,
        carried: recut.carried,
    }
    .report();
    info!(
        target: TARGET,
        "{}: {:.2} MB from {:.2} MB, {} blocks, {} in {:.1} s",
        output.display(),
        fs::metadata(output)?.len() as f64 / 1e6,
        len as f64 / 1e6,
        blocks(&recut.header),
        recut.header.content_id,
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// A file's name, as the viewer is given it.
fn file_name(path: &Path) -> Result<String> {
    Ok(path
        .file_name()
        .with_context(|| format!("{} names no file", path.display()))?
        .to_string_lossy()
        .into_owned())
}

/// Serves `recording` and its sidecar with `site` until the process is stopped: the sidecar given,
/// or the one beside the recording by its name.
fn open_file(
    site: Box<dyn open::Site>,
    recording: &Path,
    sidecar: Option<&Path>,
    at: &open::At,
    port: u16,
    browser: bool,
) -> Result<()> {
    let (_, _, head) = read_footer(recording)?;
    let files = open::Files {
        recording: open::Named {
            name: file_name(recording)?,
            path: recording.to_owned(),
        },
        sidecar: sidecar_for(&head.header, recording, sidecar)?,
    };
    open::serve(site, files, at, port, browser)
}

/// Whether `path` is an address: http:// or https://, as the viewer takes one.
fn is_address(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let scheme = text.get(..8).unwrap_or(&text).to_ascii_lowercase();
    scheme.starts_with("http://") || scheme.starts_with("https://")
}

/// `--window`'s START..END, each end in ticks or with time units as the viewers read them.
fn parse_window(text: &str) -> std::result::Result<(String, String), String> {
    (escapement_tickwave_view::time::parse_span(text))
        .and_then(|_| text.split_once(".."))
        .map(|(start, end)| (start.trim().to_owned(), end.trim().to_owned()))
        .ok_or_else(|| "expected START..END in ticks or with time units, such as 0ms..5ms".into())
}

/// The sidecar `open` serves with `recording`: the one `given`, or `<stem>.annotations.toml`
/// beside the recording. The page may save it when it checks, or when there is none beside the
/// recording, which the page then starts.
fn sidecar_for(
    header: &Header,
    recording: &Path,
    given: Option<&Path>,
) -> Result<Option<open::Sidecar>> {
    let (path, exists) = match given {
        Some(given) => (given.to_owned(), true),
        None => {
            let beside = sidecar_beside(recording);
            match fs::metadata(&beside) {
                Ok(m) if m.is_file() => (beside, true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (beside, false),
                _ => return Ok(None),
            }
        }
    };
    let hand = open::Named {
        name: file_name(&path)?,
        path: path.clone(),
    };
    if !exists {
        info!(
            target: TARGET,
            "{}: no sidecar, so the page starts {} when it saves annotations",
            recording.display(),
            path.display()
        );
        let check = save_check(header.clone(), recording.to_owned(), path, Vec::new());
        return Ok(Some(open::Sidecar {
            hand,
            included: Vec::new(),
            exists,
            check: Some(check),
        }));
    }
    let read = read_sidecar(&path)?;
    let checks = match resolve_sidecar(header, recording, &path, &read) {
        Ok(resolved) => {
            info!(
                target: TARGET,
                "{}: with its sidecar {}, {}",
                recording.display(),
                path.display(),
                annotations((resolved.annotations.len() + resolved.pending.len()) as u64)
            );
            true
        }
        Err(e) => {
            warn!(
                target: TARGET,
                "{}: {e}, so the viewer shows the recording without its annotations and the \
                 page can't save over them",
                path.display()
            );
            false
        }
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    let included: Vec<open::Named> = read[1..]
        .iter()
        .map(|(name, _)| open::Named {
            name: name.clone(),
            path: dir.join(name),
        })
        .collect();
    let served = included.iter().map(|n| n.name.clone()).collect();
    Ok(Some(open::Sidecar {
        hand,
        included,
        exists,
        check: checks.then(|| save_check(header.clone(), recording.to_owned(), path, served)),
    }))
}

/// Checks a text the page saves as the sidecar at `sidecar` as `annotations check` does, with its
/// includes read from disk. It must include the files in `served`, which the page reads from this
/// server, and no others.
fn save_check(
    header: Header,
    recording: PathBuf,
    sidecar: PathBuf,
    mut served: Vec<String>,
) -> open::Check {
    served.sort();
    served.dedup();
    Box::new(move |text| {
        if let Some(mut names) = include_names(text) {
            names.sort();
            names.dedup();
            if names != served {
                return Err(vec![format!(
                    "the sidecar includes {names:?}, but tickwave open serves {served:?}: \
                     restart it to serve other files"
                )]);
            }
        }
        let files = with_includes(&sidecar, text.to_owned());
        resolve_files(&header, &recording, &files).map(drop)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::convert;
    use crate::convert::tests::{common, sigrok_at, vcd_at};
    use escapement_tickwave_format::annotations::Included;
    use escapement_tickwave_format::header::{ChannelHeader, SourceHeader};

    /// A check names the persistence views it decoded for; the aliases and citations only where it
    /// says what it resolved of the decoded items, in their words as before.
    #[test]
    fn a_check_that_decodes_says_what_for() {
        let views = |ids: &[&str]| ids.iter().map(|&s| s.to_owned()).collect::<Vec<_>>();
        assert_eq!(
            decoded_lines(Resolved::Pass, false, 0, 0, &views(&["reads"])),
            ["decoded the recording for persistence view \"reads\""]
        );
        assert_eq!(
            decoded_lines(Resolved::Record, false, 0, 0, &views(&["a", "b", "c"])),
            ["read the decode record for persistence views \"a\", \"b\" and \"c\""]
        );
        assert_eq!(
            decoded_lines(Resolved::Pass, true, 1, 2, &views(&["reads"])),
            [
                "decoded the recording for 1 alias of a decoded item and 2 citations",
                "decoded the recording for persistence view \"reads\""
            ]
        );
        assert_eq!(
            decoded_lines(Resolved::Compared, true, 0, 1, &[]),
            [
                "resolved 0 aliases of decoded items and 1 citation from the decode record and by \
                 a pass from the start, and compared them"
            ]
        );
    }

    /// A recording's header at 1 GS/s, 1 ms long, with digital SWCLK and SWDIO.
    pub(crate) fn header() -> Header {
        let digital = |name: &str| ChannelHeader {
            name: name.into(),
            source_name: name.into(),
            source: 0,
            data: ChannelKind::Digital {
                initial: true,
                end: 1_000_000,
                edges: 10,
                gaps: Vec::new(),
                gap_count: None,
            },
            shaping: Default::default(),
            overview_shift: None,
            blocks: 1,
            overview_blocks: Vec::new(),
            codec: None,
            requires: Vec::new(),
        };
        Header {
            timebase: escapement_tickwave_format::model::Ratio::integer(1_000_000_000).unwrap(),
            length: 1_000_000,
            channels: vec![digital("SWCLK"), digital("SWDIO")],
            derived: Vec::new(),
            sources: vec![SourceHeader::new(
                SourceFormat::Vcd,
                escapement_tickwave_format::model::Ratio::integer(1_000_000_000).unwrap(),
            )],
            title: None,
            meta: Default::default(),
            content_id: "blake3:00ff000000000000000000000000000000000000000000000000000000000000"
                .parse()
                .unwrap(),
            overview_shift: 12,
            annotation_parts: None,
            auxiliary: None,
            requires: Vec::new(),
        }
    }

    const HAND: &str = "format = \"tickwave-annotations/1\"\nrecording_id = \
                        \"blake3:00ff000000000000000000000000000000000000000000000000000000000000\"\n";

    /// A recorder's file, its markers in records and in parts before its last pages, bundled
    /// with another sidecar: the copy is written again with that sidecar's annotations alone.
    #[test]
    fn bundling_a_recorders_file_writes_it_again_with_the_sidecar_given() {
        use escapement_tickwave_format::reader::{Event, Reader};
        let dir = tempfile::tempdir().unwrap();
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave");
        let recording = dir.path().join("energy.tickwave");
        fs::copy(&fixture, &recording).unwrap();
        let (_, _, head) = read_footer(&recording).unwrap();
        let id = head.header.content_id;
        let hand = format!(
            "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\ninclude = \
             [\"energy.notes.jsonl\"]\n"
        );
        let notes = generator_file("notes", None, id, &[r#"{"id":"n/1","start":100}"#.into()]);
        let sidecar = dir.path().join("energy.annotations.toml");
        fs::write(&sidecar, &hand).unwrap();
        fs::write(dir.path().join("energy.notes.jsonl"), &notes).unwrap();
        let output = dir.path().join("shared.tickwave");
        bundle_file(&recording, &sidecar, &output).unwrap();
        let bytes = fs::read(&output).unwrap();
        let footer = Footer::parse_file(&bytes).unwrap();
        assert_eq!(footer.header.content_id, id);
        let files = footer
            .read_sidecar(escapement_tickwave_format::decode::from_memory(&bytes))
            .unwrap()
            .unwrap()
            .files;
        assert_eq!(
            files,
            [
                ("energy.annotations.toml".to_owned(), hand),
                ("energy.notes.jsonl".to_owned(), notes)
            ]
            .into()
        );
        let mut r = Reader::default();
        r.feed(&bytes);
        while let Some(e) = r.next_event().unwrap() {
            assert!(!matches!(e, Event::Annotation(_)), "a record left in");
        }
    }

    #[test]
    fn the_page_may_save_a_sidecar_that_checks() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        fs::write(dir.path().join("rec.annotations.toml"), HAND).unwrap();
        let sidecar = sidecar_for(&header(), &recording, None).unwrap().unwrap();
        assert!(sidecar.exists);
        assert_eq!(sidecar.hand.name, "rec.annotations.toml");
        let check = sidecar.check.expect("a sidecar that checks may be saved");
        assert_eq!(check(HAND), Ok(()));
    }

    #[test]
    fn the_page_may_not_save_over_a_sidecar_with_problems() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        let given = dir.path().join("other.toml");
        fs::write(&given, HAND.replace("00ff", "11ff")).unwrap();
        let sidecar = sidecar_for(&header(), &recording, Some(&given))
            .unwrap()
            .unwrap();
        assert!(sidecar.exists);
        assert_eq!(sidecar.hand.name, "other.toml");
        assert!(sidecar.check.is_none());
    }

    #[test]
    fn the_page_starts_a_sidecar_beside_the_recording_when_there_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        let sidecar = sidecar_for(&header(), &recording, None).unwrap().unwrap();
        assert!(!sidecar.exists);
        assert_eq!(sidecar.hand.path, dir.path().join("rec.annotations.toml"));
        assert!(sidecar.included.is_empty());
        let check = sidecar.check.expect("the page may start one");
        assert_eq!(check(HAND), Ok(()));
        // Something else by that name: nothing to show, and nowhere to save.
        fs::create_dir(dir.path().join("rec.annotations.toml")).unwrap();
        assert!(sidecar_for(&header(), &recording, None).unwrap().is_none());
    }

    /// A record whose stamps match the sidecar's tables and one of whose summaries its schema
    /// refuses, as chart's tests break one: an annotation anchor in that recording is refused, as
    /// `tickwave chart` refuses its points, though the annotation is written by hand.
    #[test]
    fn an_annotation_anchor_in_a_recording_with_a_broken_decode_record_is_refused() {
        use escapement_tickwave_format::decode_record as rec;

        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/charts");
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        for d in [&one, &two] {
            fs::create_dir(d).unwrap();
            for name in ["clock.tickwave", "clock.annotations.toml"] {
                fs::copy(fixtures.join(name), d.join(name)).unwrap();
            }
        }
        let (a, b, m) = (
            one.join("clock.tickwave"),
            two.join("clock.tickwave"),
            dir.path().join("m.tickwave"),
        );
        let merge = || {
            let mut args: Vec<std::ffi::OsString> = vec![
                "merge".into(),
                a.clone().into(),
                b.clone().into(),
                "-o".into(),
                m.clone().into(),
            ];
            args.extend(["--level", "3", "--anchor", "@by-hand"].map(Into::into));
            let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
            cli(&args).map_err(|e| format!("{e:#}"))
        };
        // Without a record, the recording is decoded around.
        merge().unwrap();
        let sidecar = record::Tables::Sidecar(&two.join("clock.annotations.toml"));
        let registry = escapement_tickwave_decoders::recipe::registry();
        let (mut file, _, footer) = read_footer(&b).unwrap();
        let recipe = record::recipe_of(&b, &mut file, &footer, sidecar).unwrap();
        let open = escapement_tickwave_view::Recording::open(
            Arc::new(file),
            escapement_tickwave_view::Cache::new(64 << 20),
        )
        .unwrap();
        let w = escapement_tickwave_decode::record::write_with(
            &Arc::new(open),
            &recipe,
            &registry,
            record::tests::options(),
        )
        .unwrap();
        let mut head = w.head.clone();
        let clocks = head.analyses.iter().position(|a| a.id == "clocks").unwrap();
        head.analyses[clocks].summaries[0].fields.push(rec::Field {
            field: 63,
            value: rec::Value::Flag(true),
            span: None,
            driver: None,
        });
        let (payload, _) = rec::payload(&head, &w.density, &w.chains).unwrap();
        record::tests::with_record(&b, Some(&rec::record(&payload)));
        assert_eq!(
            merge().unwrap_err(),
            format!(
                "input 2 (clock): its anchor @by-hand: {}: the recording's decode record is broken",
                two.join("clock.annotations.toml").display()
            )
        );
    }

    /// `--anchor`'s values read as testdata/view/persistence.json's `anchor` rows say. Its
    /// `edge_anchor` rows hold format's split of a persistence anchor's edge to the same cases.
    #[test]
    fn each_anchor_reads_as_the_shared_table_says() {
        use serde_json::{Value, json};
        fn matches(expect: &Value, got: &Value) -> bool {
            match (expect, got) {
                (Value::Object(e), Value::Object(g)) => {
                    (e.iter()).all(|(k, v)| g.get(k).is_some_and(|w| matches(v, w)))
                }
                _ => expect == got,
            }
        }
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/view/persistence.json");
        let table: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let rows = (table["tests"].as_array().unwrap().iter())
            .flat_map(|t| t["rows"].as_array().unwrap())
            .filter(|row| row["fn"] == "anchor");
        let (mut ran, mut wrong) = (0, Vec::new());
        for row in rows {
            let text = row["args"]["text"].as_str().unwrap();
            let got = match anchor(text) {
                Err(why) => json!({ "refused": why }),
                Ok((input, text, Given::Annotation(id))) => {
                    json!({ "input": input, "text": text, "annotation": id })
                }
                Ok((input, text, Given::Edge(edge))) => match edge {
                    merge::Anchor::Edge {
                        channel,
                        rise,
                        from,
                    } => json!({
                        "input": input, "text": text, "channel": channel, "rise": rise, "from": from
                    }),
                    other => json!({ "unread": other.to_string() }),
                },
            };
            ran += 1;
            if !matches(&row["expect"], &got) {
                wrong.push(format!("{text:?}: {got}, not {}", row["expect"]));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {ran} rows:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
        assert!(ran >= 10, "{ran} rows");
    }

    #[test]
    fn a_merge_takes_a_stretch_or_two_marks_for_an_input() {
        let dir = tempfile::tempdir().unwrap();
        let testdata = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import");
        let (a, b, m) = (
            dir.path().join("a.tickwave"),
            dir.path().join("b.tickwave"),
            dir.path().join("m.tickwave"),
        );
        let logic = testdata.join("demo-logic.sr");
        let mixed = testdata.join("demo-mixed.vcd");
        convert(
            &sigrok_at(&logic),
            &[],
            None,
            &a,
            &common(&["sigrok", "x.sr", "-o", "x"]),
        )
        .unwrap();
        convert(
            &vcd_at(&mixed),
            &[],
            None,
            &b,
            &common(&["vcd", "x.vcd", "-o", "x"]),
        )
        .unwrap();
        let merge = |flags: &[&str]| {
            let mut args = vec![
                std::ffi::OsString::from("merge"),
                a.clone().into(),
                b.clone().into(),
                "-o".into(),
                m.clone().into(),
            ];
            args.extend(flags.iter().map(std::ffi::OsString::from));
            let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
            cli(&args).map_err(|e| format!("{e:#}"))
        };
        use escapement_tickwave_format::model::Ratio;
        merge(&["--stretch", "2=+1000ppm"]).unwrap();
        let (_, _, head) = read_footer(&m).unwrap();
        let stretches: Vec<_> = head.header.sources.iter().map(|s| s.stretch).collect();
        assert_eq!(stretches, [None, Ratio::new(1001, 1000)]);
        verify_file(&m, &[a.clone(), b.clone()], 64 << 20).unwrap();
        // Two marks: the VCD's 0 at 10 us and its 1 s at 1.00201 s, a stretch of 1.002.
        merge(&["--align", "2=0@10us,1s@1.00201s"]).unwrap();
        let (_, _, head) = read_footer(&m).unwrap();
        let s = &head.header.sources[1];
        assert_eq!(
            (s.stretch, s.origin, s.align),
            (Ratio::new(501, 500), 100, Some(100))
        );
        verify_file(&m, &[a.clone(), b.clone()], 64 << 20).unwrap();
        for (flags, why) in [
            (
                &["--stretch", "2=+1ppm", "--align", "2=0@0,1ms@1ms"][..],
                "input 2 is given a stretch and two marks, which give one each",
            ),
            (
                &["--stretch", "3=+1ppm"],
                "--stretch 3=+1ppm: there are 2 inputs",
            ),
            (
                &["--stretch", "2=+1ppm", "--stretch", "2=-1ppm"],
                "input 2 is given a stretch twice",
            ),
            (
                &["--stretch", "2=fast"],
                "\"fast\": a stretch is a ratio a/b, or a change such as +20ppm",
            ),
            (
                &["--align", "2=0@0,1ms"],
                "expected <input>=<time> or <input>=<x>@<y>,<x>@<y>, got \"2=0@0,1ms\"",
            ),
        ] {
            let err = merge(flags).unwrap_err();
            assert!(err.contains(why), "{flags:?}: {err}");
        }
    }

    #[test]
    fn render_persistence_takes_none_of_a_windows_flags() {
        let parsed = |args: &[&str]| {
            let all = [
                &["tickwave", "render", "r.tickwave", "--persistence", "p"],
                args,
            ]
            .concat();
            Cli::try_parse_from(all).map(|_| ()).map_err(|e| e.kind())
        };
        for flags in [
            &["--window", "1..2"][..],
            &["--annotation", "a"],
            &["--channel", "SWCLK"],
            &["--no-overlays"],
            &["--values", "fit"],
            &["--oversample", "4"],
        ] {
            assert_eq!(
                parsed(flags),
                Err(clap::error::ErrorKind::ArgumentConflict),
                "{flags:?}"
            );
        }
        let taken = [
            "--sidecar",
            "s.toml",
            "--width",
            "480",
            "--scale",
            "1",
            "--format",
            "png",
            "--face",
            "night",
            "-o",
            "p.png",
        ];
        assert_eq!(parsed(&taken), Ok(()));
    }

    #[test]
    fn each_cite_takes_one_citation_so_the_paths_may_follow_it() {
        let parsed = |args: &[&str]| {
            let all = [&["tickwave", "annotations", "check"], args].concat();
            match Cli::try_parse_from(all).map(|c| c.command) {
                Ok(Command::Annotations {
                    command:
                        AnnotationsCommand::Check {
                            recording,
                            sidecar,
                            cite,
                            ..
                        },
                }) => Some((recording, sidecar, cite)),
                _ => None,
            }
        };
        let want = |cite: &[&str]| {
            Some((
                PathBuf::from("r.tickwave"),
                PathBuf::from("r.annotations.toml"),
                cite.iter().map(|c| c.to_string()).collect::<Vec<_>>(),
            ))
        };
        let (one, two) = ("swd/transfer/100", "adi/dp-read/100");
        assert_eq!(
            parsed(&["--cite", one, "r.tickwave", "r.annotations.toml"]),
            want(&[one])
        );
        assert_eq!(
            parsed(&[
                "r.tickwave",
                "--cite",
                one,
                "r.annotations.toml",
                "--cite",
                two
            ]),
            want(&[one, two])
        );
    }

    /// Runs `tickwave` as a user would, with `args`.
    fn cli(args: &[&std::ffi::OsStr]) -> Result<()> {
        let cli = Cli::try_parse_from(
            std::iter::once(std::ffi::OsStr::new("tickwave")).chain(args.iter().copied()),
        )?;
        execute(cli.command, 64 << 20)
    }

    #[test]
    fn a_merge_of_conversions_verifies_against_their_captures_and_their_recordings() {
        let dir = tempfile::tempdir().unwrap();
        let testdata = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import");
        let (logic, mixed) = (
            testdata.join("demo-logic.sr"),
            testdata.join("demo-mixed.vcd"),
        );
        let (a, b, m) = (
            dir.path().join("a.tickwave"),
            dir.path().join("b.tickwave"),
            dir.path().join("m.tickwave"),
        );
        // A conversion moved and cut, and one whole.
        let logic_session = sigrok_at(&logic);
        let common_a = common(&[
            "sigrok",
            "x.sr",
            "-o",
            "x",
            "--offset",
            "D0=-5",
            "--keep",
            "D1=10..100",
        ]);
        convert(&logic_session, &[], None, &a, &common_a).unwrap();
        let mixed_vcd = vcd_at(&mixed);
        convert(
            &mixed_vcd,
            &[],
            None,
            &b,
            &common(&["vcd", "x.vcd", "-o", "x"]),
        )
        .unwrap();
        let os = |s: &Path| s.as_os_str().to_owned();
        let arg = |s: &str| std::ffi::OsString::from(s);
        cli(&[
            &arg("merge"),
            &os(&a),
            &os(&b),
            &arg("-o"),
            &os(&m),
            &arg("--align"),
            &arg("2=100"),
        ])
        .unwrap();
        let (_, _, head) = read_footer(&m).unwrap();
        let h = &head.header;
        // 2.5 MHz and 10 MHz: an m of 4 and of 1. The conversion's source tick 0, 5 of its ticks
        // in, is 20 merged ticks in; the VCD's, aligned by 100, at 100.
        assert_eq!(
            h.timebase,
            escapement_tickwave_format::model::Ratio::integer(10_000_000).unwrap()
        );
        assert_eq!(
            h.sources
                .iter()
                .map(|s| (s.origin, s.align))
                .collect::<Vec<_>>(),
            [(20, None), (100, Some(100))]
        );
        let verify = |against: &[&Path]| {
            let mut args = vec![arg("verify"), os(&m)];
            for path in against {
                args.push(arg("--against"));
                args.push(os(path));
            }
            let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
            cli(&args)
        };
        // Against the captures themselves: the conversion's offset and cut fold into the merge's.
        verify(&[&logic, &mixed]).unwrap();
        verify(&[&a, &b]).unwrap();
        verify(&[&a, &mixed]).unwrap();
        // Swapped: the order check names both.
        let err = format!("{:#}", verify(&[&b, &a]).unwrap_err());
        assert!(
            err.ends_with(
                "input 1's source 0 is vcd [demo-mixed.vcd], its tick 0 at 0 s, but the merged \
                 recording's source 0 is sigrok-sr [demo-logic.sr]: the recordings are given in \
                 another order than the merge's, or another recording"
            ),
            "{err}"
        );
        // Tampered, in its declaration and its footer: an origin, an align, a kept span.
        let bytes = fs::read(&m).unwrap();
        let tampered = dir.path().join("t.tickwave");
        for (from, to, why) in [
            // The VCD's channels end at the length: a tick later, they pass it.
            (
                r#""origin":100,"align":100"#,
                r#""origin":101,"align":100"#,
                "channel libsigrok.D0 is kept from source tick 0 to 952381, which is empty or \
                 maps outside the axis's 0 to 952481",
            ),
            (
                r#""origin":100,"align":100"#,
                r#""origin":100,"align":101"#,
                "the content id does not match the content",
            ),
            // A kept span the reader takes and the inputs rebuild: the id pins it.
            (
                r#""kept":[10,100]"#,
                r#""kept":[10,101]"#,
                "the content id does not match the content",
            ),
        ] {
            fs::write(&tampered, rewritten(&bytes, from, to)).unwrap();
            let args = [
                arg("verify"),
                os(&tampered),
                arg("--against"),
                os(&a),
                arg("--against"),
                os(&b),
            ];
            let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
            let err = format!("{:#}", cli(&args).unwrap_err());
            assert!(err.contains(why), "{to}: {err}");
        }
        // More recordings than the merged one has sources.
        let err = format!("{:#}", verify(&[&logic, &mixed, &mixed]).unwrap_err());
        assert!(
            err.ends_with("the recording has 2 sources, and the recordings before cover them"),
            "{err}"
        );
        // A recording of one source checks against a .tickwave too, as a merge of one.
        let args = [arg("verify"), os(&a), arg("--against"), os(&a)];
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        cli(&args).unwrap();
        // Inputs count from 1: input 1's D1, renamed, and nothing else of it.
        let m2 = dir.path().join("m2.tickwave");
        cli(&[
            &arg("merge"),
            &os(&a),
            &os(&b),
            &arg("-o"),
            &os(&m2),
            &arg("--channel"),
            &arg("1:D1=clock"),
        ])
        .unwrap();
        let (_, _, head) = read_footer(&m2).unwrap();
        assert_eq!(head.header.channels[0].name, "clock");
        verify_file(&m2, &[a.clone(), b.clone()], 64 << 20).unwrap();
        assert_eq!(
            head.header
                .channels
                .iter()
                .filter(|c| c.source == 0)
                .count(),
            1
        );
        let err = cli(&[
            &arg("merge"),
            &os(&a),
            &os(&b),
            &arg("-o"),
            &os(&m2),
            &arg("--align"),
            &arg("2=1"),
            &arg("--align"),
            &arg("2=2"),
        ])
        .unwrap_err();
        assert_eq!(err.to_string(), "input 2 is given an alignment twice");
        for (flag, value) in [("--channel", "0:D1"), ("--align", "0=1")] {
            let parsed = Cli::try_parse_from([
                "tickwave",
                "merge",
                "a.tickwave",
                "b.tickwave",
                "-o",
                "m.tickwave",
                flag,
                value,
            ]);
            assert!(parsed.is_err(), "{flag} {value}");
        }
        // A merge takes two inputs at least.
        let one = Cli::try_parse_from(["tickwave", "merge", "a.tickwave", "-o", "m.tickwave"]);
        assert!(one.is_err());
    }

    #[test]
    fn a_merge_carries_the_sidecar_beside_an_input_and_each_source_has_its_m() {
        let dir = tempfile::tempdir().unwrap();
        let testdata = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import");
        let (a, b, m) = (
            dir.path().join("a.tickwave"),
            dir.path().join("b b.tickwave"),
            dir.path().join("m.tickwave"),
        );
        let logic = testdata.join("demo-logic.sr");
        let logic_session = sigrok_at(&logic);
        convert(
            &logic_session,
            &[],
            None,
            &a,
            &common(&["sigrok", "x.sr", "-o", "x"]),
        )
        .unwrap();
        let mixed = testdata.join("demo-mixed.vcd");
        let mixed_vcd = vcd_at(&mixed);
        convert(
            &mixed_vcd,
            &[],
            None,
            &b,
            &common(&["vcd", "x.vcd", "-o", "x"]),
        )
        .unwrap();
        let (_, _, head) = read_footer(&b).unwrap();
        let id = head.header.content_id;
        // B's sidecar beside it: a generator's file, and a hand-written annotation of its own.
        fs::write(
            dir.path().join("b b.annotations.toml"),
            format!(
                "format = \"tickwave-annotations/1\"\nrecording_id = \"{id}\"\n\
                 include = [\"b b.dec.jsonl\"]\n\n[[annotation]]\nid = \"mine\"\nstart = 3\n"
            ),
        )
        .unwrap();
        fs::write(
            dir.path().join("b b.dec.jsonl"),
            generator_file(
                "dec",
                None,
                id,
                &[r#"{"id":"x/7","start":7,"channels":["libsigrok.D0"]}"#.to_owned()],
            ),
        )
        .unwrap();
        let args = [
            std::ffi::OsString::from("merge"),
            a.clone().into_os_string(),
            b.clone().into_os_string(),
            "-o".into(),
            m.clone().into_os_string(),
        ];
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        cli(&args).unwrap();
        verify_file(&m, &[a, b], 64 << 20).unwrap();
        let (_, _, head) = read_footer(&m).unwrap();
        let h = &head.header;
        let bytes = fs::read(&m).unwrap();
        let files = head
            .read_sidecar(escapement_tickwave_format::decode::from_memory(&bytes))
            .unwrap()
            .map(|s| s.files);
        let files = files.as_ref().expect("bundled");
        let jsonl = &files["m.dec.jsonl"];
        // At 10 MHz the VCD's tick is the recording's: 7 stays 7.
        assert!(
            jsonl.contains(r#""channels":["libsigrok.D0"],"id":"x/7","start":7"#),
            "{jsonl}"
        );
        // `annotations check` passes on the merged bundle.
        let included: Vec<Included<'_>> = files
            .iter()
            .filter(|(n, _)| n.ends_with(".jsonl"))
            .map(|(name, text)| Included { name, text })
            .collect();
        annotations::resolve(
            &files["m.annotations.toml"],
            &included,
            h,
            Some("m.tickwave"),
        )
        .unwrap();
        // Each source's m, which info states.
        let ms: Vec<_> = (0..h.sources.len()).map(|i| h.m(i)).collect();
        assert_eq!(
            ms,
            [
                escapement_tickwave_format::model::Ratio::new(4, 1),
                Some(escapement_tickwave_format::model::Ratio::ONE)
            ]
        );
    }

    /// `file` with `from` replaced by `to`, of the same length, in every record that holds it, and
    /// each such record's check made again.
    pub(crate) fn rewritten(file: &[u8], from: &str, to: &str) -> Vec<u8> {
        use escapement_tickwave_format::record::{self, Kind, Next};
        assert_eq!(from.len(), to.len());
        let mut out = file[..12].to_vec();
        let mut pos = 12;
        let mut changed = 0;
        while let Next::Record { kind, payload, len } = record::next(&file[pos..], usize::MAX) {
            match payload
                .windows(from.len())
                .position(|w| w == from.as_bytes())
            {
                Some(at) => {
                    let mut payload = payload.to_vec();
                    payload[at..at + to.len()].copy_from_slice(to.as_bytes());
                    record::write(&mut out, Kind::from_byte(kind).unwrap(), &[&payload]);
                    changed += 1;
                }
                None => out.extend_from_slice(&file[pos..pos + len]),
            }
            pos += len;
        }
        assert_eq!(changed, 2, "the declaration and the footer");
        out.extend_from_slice(&file[pos..]);
        out
    }

    #[test]
    fn a_moved_or_trimmed_recording_cut_off_is_refused_and_a_whole_one_repairs() {
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-mixed.sr");
        let session = sigrok_at(&source);
        let converted = |name: &str, flags: &[&str]| {
            let path = dir.path().join(name);
            // Small blocks, so a file cut off part way still holds whole ones.
            let common = common(
                &[
                    &["sigrok", "x.sr", "-o", "x.tickwave", "--block-kib", "1"],
                    flags,
                ]
                .concat(),
            );
            convert(&session, &[], None, &path, &common).unwrap();
            fs::read(path).unwrap()
        };
        let shaped = converted(
            "shaped.tickwave",
            &["--offset", "D0=-5", "--keep", "A0=100.."],
        );
        let whole = converted("whole.tickwave", &[]);
        for percent in [40, 70, 99] {
            let cut = |file: &[u8], name: &str| {
                let path = dir.path().join(format!("{name}-{percent}.tickwave"));
                fs::write(&path, &file[..file.len() * percent / 100]).unwrap();
                path
            };
            let input = cut(&shaped, "shaped");
            let output = dir
                .path()
                .join(format!("shaped-{percent}-repaired.tickwave"));
            let err = repair_file(&input, &output, 3).expect_err("refused");
            assert_eq!(
                err.to_string(),
                format!(
                    "{} states the spans its channels keep, as a moved, trimmed or merged \
                     recording does, so it isn't repaired: make it again from its sources",
                    input.display()
                )
            );
            let mut partial = output.clone().into_os_string();
            partial.push(".partial");
            assert!(!output.exists() && !Path::new(&partial).exists());

            let input = cut(&whole, "whole");
            let output = dir
                .path()
                .join(format!("whole-{percent}-repaired.tickwave"));
            repair_file(&input, &output, 3).unwrap();
            let (_, _, head) = read_footer(&output).unwrap();
            assert!(head.header.channels.iter().all(|c| c.shaping.is_whole()));
            // The converter closes a sparse channel's one block at the finish. D0 and D7, high
            // at their start, have none before the 40 % cut: never known there, their declared
            // level kept.
            if percent == 40 {
                for name in ["D0", "D7"] {
                    let c = head
                        .header
                        .channels
                        .iter()
                        .find(|c| c.name == name)
                        .unwrap();
                    let ChannelKind::Digital { initial, end, .. } = c.data else {
                        panic!("{name} is digital")
                    };
                    assert!(initial, "{name}");
                    assert_eq!(Some(end), head.header.start(0), "{name}");
                }
            }
        }
    }

    /// The energy fixture cut halfway: DIO0's loss record lies before the cut, and an annotation
    /// after it takes the length past the loss's end, so repair can't keep the record. `repair`
    /// re-cuts the file instead, to the content `recut` gives, and the copy reads in order.
    #[test]
    fn repair_re_cuts_a_file_whose_gap_record_before_the_cut_cant_stay() {
        use escapement_tickwave_format::decode::Footer;
        use escapement_tickwave_format::reader::{Ending, Reader};
        let dir = tempfile::tempdir().unwrap();
        let energy = fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/fixtures/energy.tickwave"),
        )
        .unwrap();
        let at = Footer::parse_file(&energy).unwrap().trailer.footer_offset as usize / 2;
        assert!(matches!(
            escapement_tickwave_format::repair::repair(&energy[..at], 3),
            Err(RepairError::GapRecordKept { .. })
        ));
        let input = dir.path().join("cut.tickwave");
        fs::write(&input, &energy[..at]).unwrap();
        let output = dir.path().join("rec.tickwave");
        repair_file(&input, &output, 3).unwrap();
        let recut = dir.path().join("recut.tickwave");
        recut_file(&input, &recut, WriteOptions::default()).unwrap();
        let id = |p: &Path| read_footer(p).unwrap().2.header.content_id;
        assert_eq!(id(&output), id(&recut));
        let mut r = Reader::default();
        r.feed(&fs::read(&output).unwrap());
        while r.next_event().unwrap().is_some() {}
        assert_eq!(r.end().unwrap(), Ending::Complete);
        assert!(dir.path().join("rec.verge.jsonl").is_file());
    }

    /// A cut-off file whose annotation record names the generator `x/../../escaped`, beside a
    /// folder `rec.x`: its file, `rec.x/../../escaped.jsonl`, would lie outside the output's
    /// folder. Repair refuses it and writes nothing; a plain name repairs.
    #[test]
    fn a_generator_name_from_the_file_names_nothing_outside_the_output_s_folder() {
        use escapement_tickwave_format::decode::Footer;
        use escapement_tickwave_format::record::{self, Kind};
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-mixed.sr");
        let session = sigrok_at(&source);
        let whole = dir.path().join("whole.tickwave");
        let common = common(&["sigrok", "x.sr", "-o", "x.tickwave"]);
        convert(&session, &[], None, &whole, &common).unwrap();
        let mut file = fs::read(&whole).unwrap();
        let footer = Footer::parse_file(&file).unwrap();
        file.truncate(footer.trailer.footer_offset as usize);
        let out = dir.path().join("a").join("b");
        fs::create_dir_all(out.join("rec.x")).unwrap();
        let escaped = dir.path().join("a").join("escaped.jsonl");
        let output = out.join("rec.tickwave");
        for source in ["x", "x/../../escaped"] {
            let mut cut = file.clone();
            let a = record::Annotation {
                source: source.into(),
                line: r#"{"id":"m","start":1}"#.into(),
            };
            record::write(&mut cut, Kind::Annotation, &[&a.to_payload()]);
            let input = dir.path().join("cut.tickwave");
            fs::write(&input, &cut).unwrap();
            let got = repair_file(&input, &output, 3);
            assert!(!escaped.exists(), "{source}: wrote {}", escaped.display());
            if source == "x" {
                got.unwrap();
                assert!(out.join("rec.x.jsonl").exists());
                fs::remove_file(&output).unwrap();
            } else {
                let err = format!("{:#}", got.expect_err("refused"));
                assert!(err.contains("generator name"), "{err}");
                assert!(!output.exists());
            }
        }
    }

    /// The generator file repair writes beside the copy: the head with the copy's content id,
    /// then each line in the order it came, one whose span ends past the length ending there.
    #[test]
    fn repair_writes_each_generator_s_file_from_the_copy_held_to_its_length() {
        use escapement_tickwave_format::decode::Footer;
        use escapement_tickwave_format::record::{self, Kind};
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-mixed.sr");
        let session = sigrok_at(&source);
        let whole = dir.path().join("whole.tickwave");
        let common = common(&["sigrok", "x.sr", "-o", "x.tickwave"]);
        convert(&session, &[], None, &whole, &common).unwrap();
        let mut cut = fs::read(&whole).unwrap();
        let footer = Footer::parse_file(&cut).unwrap();
        cut.truncate(footer.trailer.footer_offset as usize);
        let lines = [
            r#"{"id":"c","start":3}"#,
            r#"{"id":"a","start":1,"end":4000000000000}"#,
            r#"{"id":"b","start":2}"#,
        ];
        for line in lines {
            let a = record::Annotation {
                source: "x".into(),
                line: line.into(),
            };
            record::write(&mut cut, Kind::Annotation, &[&a.to_payload()]);
        }
        let input = dir.path().join("cut.tickwave");
        fs::write(&input, &cut).unwrap();
        let output = dir.path().join("rec.tickwave");
        repair_file(&input, &output, 3).unwrap();
        let (_, _, head) = read_footer(&output).unwrap();
        let length = head.header.length;
        assert!(length < 4_000_000_000_000, "{length}");
        let want = format!(
            "{{\"format\":\"tickwave-annotations/1\",\"source\":\"x\",\"recording_id\":\"{}\"}}\n\
             {}\n{{\"end\":{length},\"id\":\"a\",\"start\":1}}\n{}\n",
            head.header.content_id, lines[0], lines[2]
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("rec.x.jsonl")).unwrap(),
            want
        );
        let mut partial = dir.path().join("rec.x.jsonl").into_os_string();
        partial.push(".partial");
        assert!(!Path::new(&partial).exists());
    }

    /// Generators x, y and z, and a folder where y's file goes: renaming y's fails. x's file,
    /// renamed before, stays; no `.partial` file is left, y's or z's.
    #[test]
    fn a_failed_rename_of_a_generator_file_leaves_no_partial_file() {
        use escapement_tickwave_format::decode::Footer;
        use escapement_tickwave_format::record::{self, Kind};
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/import/demo-mixed.sr");
        let session = sigrok_at(&source);
        let whole = dir.path().join("whole.tickwave");
        let common = common(&["sigrok", "x.sr", "-o", "x.tickwave"]);
        convert(&session, &[], None, &whole, &common).unwrap();
        let mut cut = fs::read(&whole).unwrap();
        let footer = Footer::parse_file(&cut).unwrap();
        cut.truncate(footer.trailer.footer_offset as usize);
        for source in ["x", "y", "z"] {
            let a = record::Annotation {
                source: source.into(),
                line: r#"{"id":"m","start":1}"#.into(),
            };
            record::write(&mut cut, Kind::Annotation, &[&a.to_payload()]);
        }
        let input = dir.path().join("cut.tickwave");
        fs::write(&input, &cut).unwrap();
        fs::create_dir(dir.path().join("rec.y.jsonl")).unwrap();
        let err = repair_file(&input, &dir.path().join("rec.tickwave"), 3).expect_err("refused");
        assert!(format!("{err:#}").contains("rec.y.jsonl"), "{err:#}");
        assert!(dir.path().join("rec.x.jsonl").is_file());
        let partials: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".partial"))
            .collect();
        assert!(partials.is_empty(), "{partials:?}");
    }

    #[test]
    fn a_sidecar_named_that_is_not_there_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("rec.tickwave");
        let given = dir.path().join("missing.toml");
        let e = sidecar_for(&header(), &recording, Some(&given))
            .err()
            .expect("refused");
        assert!(e.to_string().starts_with("reading "), "{e}");
    }

    /// A recut whose last `consume` leaves bytes in the output: the finish's tail holds them, so
    /// the copy holds them once and reads back.
    #[test]
    fn a_recut_writes_what_its_last_feed_left_waiting_once() {
        use escapement_tickwave_format::model::{Analog, Channel, ChannelData, Ratio, Samples};
        let dir = tempfile::tempdir().unwrap();
        let mut x = 0x2545_f491_4f6c_dd1du64;
        // Blocks of 1,024 samples in and out: each output block one slice, so the one the last
        // input block's promise closes is still to compress when the last feed ends.
        let n = 200 * 1024u64;
        let samples: Vec<f32> = (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x % 4096) as f32
            })
            .collect();
        let tb = escapement_tickwave_format::model::Ratio::integer(1_000_000).unwrap();
        let bytes = escapement_tickwave_format::encode::encode(
            Recording {
                timebase: tb,
                length: n as i64,
                channels: vec![Channel {
                    name: "A".into(),
                    source_name: "a".into(),
                    source: 0,
                    data: ChannelData::Analog(Analog {
                        unit: "V".into(),
                        first: 0,
                        period: Ratio::ONE,
                        count: n,
                        breaks: Vec::new(),
                        significant: None,
                        samples: Samples::F32(Box::new(samples.into_iter())),
                        lost_before: 0,
                        lost_after: 0,
                        phase: None,
                    }),
                    shaping: Default::default(),
                }],
                derived: Vec::new(),
                sources: vec![escapement_tickwave_format::model::Source::new(
                    SourceFormat::Other("probe".into()),
                    tb,
                )],
            },
            &{
                let mut o = escapement_tickwave_format::encode::Options::default();
                o.level = 1;
                o.block_bytes = 4 << 10;
                o
            },
        )
        .unwrap();
        let input = dir.path().join("in.tickwave");
        fs::write(&input, &bytes).unwrap();
        let options = WriteOptions::default()
            .with_level(1)
            .with_block_bytes(4 << 10);
        // The case: recut_file's loop, as its reads come, leaves bytes waiting.
        let mut r = Recutter::new(options.clone());
        for chunk in bytes.chunks(1 << 20) {
            r.feed(chunk).unwrap();
            let n = r.output().len();
            r.consume(n);
        }
        assert!(
            !r.output().is_empty(),
            "nothing waits after the last consume"
        );
        let output = dir.path().join("out.tickwave");
        recut_file(&input, &output, options).unwrap();
        let (_, _, head) = read_footer(&output).unwrap();
        let (_, _, was) = read_footer(&input).unwrap();
        assert_eq!(head.header.content_id, was.header.content_id);
    }

    /// A Saleae export whose files record two rates, 25 MS/s analog beside 1 GHz digital, as
    /// version 1 and as version 0, where the digital edges, 8 ns apart, put the inferred rate at
    /// 125 MHz. The analog file begins 16 ns after the digital one, or 10.0005 ns before it,
    /// which moves tick 0 back. Each verifies against its export: a version 0 one at the rate it
    /// was made at.
    #[test]
    fn an_export_of_two_rates_verifies_against_its_export() {
        let root = tempfile::tempdir().unwrap();
        // Each with the time of its tick 0: 11 ticks of 1 ns, or 2 of 8 ns, back.
        for (version, analog_begin, timebase, begin) in [
            (1i32, 16e-9f64, 1_000_000_000, 0.0),
            (0, 16e-9, 125_000_000, 0.0),
            (1, -10.0005e-9, 1_000_000_000, -11e-9),
            (0, -10.0005e-9, 125_000_000, -16e-9),
        ] {
            let case = format!("v{version} from {analog_begin:e} s");
            let dir = root.path().join(&case);
            fs::create_dir(&dir).unwrap();
            let preamble = |kind: i32| {
                let mut b = b"<SALEAE>".to_vec();
                b.extend(version.to_le_bytes());
                b.extend(kind.to_le_bytes());
                if version == 1 {
                    b.extend(1i64.to_le_bytes());
                }
                b
            };
            let mut digital = preamble(0);
            digital.extend(0u32.to_le_bytes());
            if version == 1 {
                digital.extend(1e9f64.to_le_bytes());
            }
            let edges = [8u32, 16, 24, 56, 4_000];
            // Its begin, its end and its count.
            digital.extend(0f64.to_le_bytes());
            digital.extend(10e-6f64.to_le_bytes());
            digital.extend((edges.len() as u64).to_le_bytes());
            for k in edges {
                digital.extend((f64::from(k) * 1e-9).to_le_bytes());
            }
            fs::write(dir.join("digital_0.bin"), digital).unwrap();
            let mut analog = preamble(1);
            analog.extend(analog_begin.to_le_bytes());
            if version == 1 {
                analog.extend(0f64.to_le_bytes());
                analog.extend(25e6f64.to_le_bytes());
            } else {
                analog.extend(25_000_000u64.to_le_bytes());
            }
            analog.extend(1u64.to_le_bytes());
            analog.extend(300u64.to_le_bytes());
            for i in 0..300u16 {
                analog.extend((f32::from(i) * 0.5).to_le_bytes());
            }
            fs::write(dir.join("analog_0.bin"), analog).unwrap();
            let output = root.path().join(format!("{case}.tickwave"));
            let cli = Cli::try_parse_from([
                "tickwave".as_ref(),
                "convert".as_ref(),
                "saleae".as_ref(),
                dir.as_os_str(),
                "-o".as_ref(),
                output.as_os_str(),
                "--channel".as_ref(),
                "digital_0=D".as_ref(),
                "--channel".as_ref(),
                "analog_0=A".as_ref(),
            ])
            .unwrap();
            execute(cli.command, 64 << 20).unwrap();
            let (_, _, head) = read_footer(&output).unwrap();
            assert_eq!(head.header.timebase.num(), timebase, "{case}");
            assert_eq!(head.header.sources[0].begin_s, Some(begin), "{case}");
            verify_file(&output, std::slice::from_ref(&dir), 64 << 20)
                .unwrap_or_else(|e| panic!("{case}: {e:#}"));
        }
    }
}
