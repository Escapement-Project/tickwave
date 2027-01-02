//! `tickwave`: convert captures into tickwave's recording format and recordings into other tools',
//! describe a recording, say what its channels do, check one against its source, repair one cut off
//! before its end, re-cut one into full-size blocks, run protocol decoders over one, open one in a
//! viewer, and say what the viewers open show.

// They panic where nobody reads what they write.
#![warn(clippy::print_stderr, clippy::print_stdout)]

mod annotations;
mod bundle;
mod chart;
mod check;
mod convert;
mod decode;
mod decoders;
mod edges;
mod export;
mod info;
mod input;
mod interrupt;
mod look;
mod measure;
mod merge;
mod notes;
mod open;
mod output;
mod persistence;
mod progress;
mod question;
mod record;
mod recording;
mod recut;
mod render;
mod repair;
mod sidecar;
mod skill;
mod trim;
mod verify;
mod viewing;
mod window;
mod words;

use std::convert::Infallible;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use decoders::Modules;
use escapement_tickwave_decode::recipe::RecipeError;
use escapement_tickwave_format::writer::{MAX_TARGET, Threads, WriteOptions};
use escapement_tickwave_import as import;
use escapement_tickwave_import::convert::{Keep, KeepAll};
use escapement_tickwave_import::derive::{Derive, Rule};
use escapement_tickwave_import::merge::{Anchor, check_mark, parse_stretch};
use escapement_tickwave_import::saleae::SampleRate;
use escapement_tickwave_import::shape::{bare_ticks, check_time};
use escapement_tickwave_present::decoding::given::Refused;
use tracing_indicatif::IndicatifLayer;
use tracing_subscriber::Layer;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;

use window::{At, NotedWindow, Place, Window};

/// The most `--block-kib` takes: the writer's largest block size target, in KiB.
const MAX_BLOCK_KIB: i64 = (MAX_TARGET / 1024) as i64;

/// The target the commands' lines are logged under, which each line prints with --verbose:
/// `INFO tickwave: …`, whichever file logs it.
const TARGET: &str = "tickwave";

/// An example of each command, in the order the first page of help lists them.
const EXAMPLES: &str = "\
Examples:
  tickwave convert sigrok capture.sr -o capture.tickwave
  tickwave convert saleae export --channel digital_0=CLK -o export.tickwave
  tickwave info capture.sr
  tickwave look capture.sr
  tickwave edges capture.sr CLK --at 8.6ms --around -1us..1us
  tickwave measure capture.sr DATA --after CLK:rise
  tickwave verify capture.tickwave --against capture.sr
  tickwave merge capture.tickwave dump.tickwave -o both.tickwave
  tickwave trim capture.tickwave --window 10ms..12ms -o part.tickwave
  tickwave bundle capture.tickwave --sidecar notes.toml -o shared.tickwave
  tickwave annotations check capture.tickwave --sidecar notes.toml
  tickwave decode capture.sr -d uart:line=TX --list
  tickwave decoders uart
  tickwave render capture.tickwave --window 1ms..2ms -o capture.svg
  tickwave export capture.tickwave -o capture.vcd
  tickwave chart clock.chart.toml
  tickwave repair cut.tickwave -o whole.tickwave
  tickwave recut live.tickwave -o compact.tickwave
  tickwave open capture.tickwave
  tickwave viewing
  tickwave skill --install

`tickwave <COMMAND> --help` says all a command does, and its options.";

#[derive(Parser)]
#[command(
    name = "tickwave",
    version,
    about = "Make tickwave recordings from captures, and check, decode, draw and open them",
    after_help = EXAMPLES
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// The most MiB to decode from a block.
    #[arg(long, global = true, default_value_t = 64, value_name = "MIB")]
    max_decoded_mib: u16,
    /// Say more on standard error: each line's time, and the blocks and content id of a recording
    /// made.
    #[arg(short, long, global = true)]
    verbose: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Convert a capture into a tickwave recording.
    ///
    /// `tickwave verify` checks it against the capture.
    Convert {
        #[command(subcommand)]
        from: Source,
    },
    /// Describe a recording, or what a capture converts to.
    Info {
        /// The recording, or a capture: a sigrok session, a VCD file, a CSV table or the folder
        /// of a Saleae export. A capture is converted in memory, and nothing is written.
        file: PathBuf,
        /// Print the header and the block statistics as JSON.
        #[arg(long)]
        json: bool,
        /// Measure the drift between sources that recorded one periodic signal. It decodes every
        /// block; without it, `info` reads the footer alone.
        #[arg(long)]
        drift: bool,
    },
    /// Say what each channel of a recording does, and what stands out.
    ///
    /// For a first look at a recording nothing is known of: each channel's edges, how long its
    /// pulses last and its bursts, or an analog one's levels; which channel follows which; what is
    /// unlike the rest, and whose edges it lies beside; the protocols the lines carry, each with the
    /// command that decodes it; and what it didn't look at.
    ///
    /// Every time it prints can be given to --window as it stands. What it can't tell, it leaves
    /// out: a recording in which nothing stands out can have a fault still.
    ///
    /// Exits with status 5 where a CHANNEL or a note isn't there, saying what is, and with status 6
    /// where @ID is a decoded item's. Any other problem exits with status 1, or 2 where it's in the
    /// arguments.
    Look(LookArgs),
    /// List the edges of digital channels, in the order they come.
    ///
    /// Each is a row: its tick and its time, the channel, the level from there on, and how long the
    /// channel had been still before it. Where samples were lost, a row says that the level isn't
    /// known from there, and another where it's known again. No length is measured across that. In
    /// the text, a line that isn't a row starts with a #, and the last ones say how many rows there
    /// are. An answer without them was cut off.
    ///
    /// Exits with status 5 where a CHANNEL or a note isn't there, saying what is, and with status 6
    /// where a channel has no edges to list, as an analog one, or can't be read. Any other problem
    /// exits with status 1, or 2 where it's in the arguments.
    Edges(EdgesArgs),
    /// Measure periods, delays, and an analog channel's rises and falls.
    ///
    /// CHANNEL alone is timed from each rise to the next, as a clock's periods are, and CHANNEL:fall
    /// from fall to fall. With --after, each of the channel's edges is timed from the other channel's
    /// edge before it: the two are a pair where no other edge of either kind lies between them. With
    /// --level-of, those that begin with a third channel low are told apart from those that begin with it
    /// high. With --between, an analog channel is timed from its last sample at one value to its first at
    /// the other. One that turns back on the way is counted apart, with how far it got.
    ///
    /// It says how many lengths there are, the shortest, the median and the longest, from where to
    /// where the middle nine tenths of them lie, and the mean of them all, pauses with them. Where no
    /// one figure stands for them, as for a clock that changes speed, it says so. Then comes each
    /// length, with where the first of it begins. Nothing is measured across lost samples, and what
    /// was left out is counted. In the text, a line that isn't a row starts with a #.
    ///
    /// Exits with status 5 where a CHANNEL or a note isn't there, saying what is, and with status 6
    /// where a channel can't be read, or is analog without --between or digital with it. Any other
    /// problem exits with status 1, or 2 where it's in the arguments. Nothing to measure is an
    /// answer, and exits with 0.
    Measure(MeasureArgs),
    /// Check a recording against its source, or on its own.
    ///
    /// It compares the recording with the source it was converted from, edge by edge and sample by
    /// sample. A moved or trimmed channel is checked through its offset and kept span, and a merged
    /// recording through each source's origin and alignment. Without --against, the recording is
    /// checked on its own, as a recorder's file has no other source: every record's check, every
    /// block decoded and held to the blocks its index places, the overview blocks and strips
    /// against the content, and the content id.
    Verify {
        /// The recording.
        file: PathBuf,
        /// The source: a capture (for a Saleae export, its directory) or a .tickwave recording.
        /// A merged recording takes one for each recording merged into it, in the merge's order.
        #[arg(long)]
        against: Vec<PathBuf>,
    },
    /// Merge recordings onto one time axis.
    ///
    /// It ticks at the least common multiple of their tick rates, or at the fastest of them where
    /// the multiple has a term past 2^53. A capture goes through `tickwave convert` first.
    /// `tickwave verify` checks the merge against its inputs. A channel keeps its recording's
    /// blocks as they are, unless it is cut, stretched, moved by part of a tick of its recording,
    /// or holds a gap or a break, or its recording's ticks aren't a whole number of the merge's:
    /// such a channel is encoded again. What each recording's sidecar holds comes along: its
    /// annotations, decoders, overlays and persistence views.
    Merge(MergeArgs),
    /// Write a stretch of a recording as a recording of its own.
    ///
    /// Its notes in the stretch come along, and so do its decoders, inside the new file. So does what
    /// a page cites: a decoded item keeps its citation. It opens where the recording does, if that's in
    /// the stretch. Times count from the new start, and the recording says which part of its source it
    /// holds, so `tickwave verify` checks it against the recording it's cut from. It holds no decode
    /// record. For a capture that isn't converted yet, use `tickwave convert --keep`.
    Trim(trim::TrimArgs),
    /// Write a copy of a recording with its notes and decoders inside.
    ///
    /// They're in the sidecar's files beside the recording. With those inside it's one file to send,
    /// which opens with them anywhere. The sidecar is checked first. The copy holds no decode record.
    Bundle {
        /// The recording.
        recording: PathBuf,
        /// The sidecar's hand-written TOML file. Its includes are read from beside it. Defaults to
        /// `<name>.annotations.toml` beside the recording.
        #[arg(long, value_name = "FILE")]
        sidecar: Option<PathBuf>,
        #[arg(hide = true, value_name = "SIDECAR", value_parser = moved_to_sidecar)]
        _sidecar: Option<Infallible>,
        /// The copy to write, which can be the recording itself.
        #[arg(
            short,
            long,
            required_unless_present = "check",
            conflicts_with = "check"
        )]
        output: Option<PathBuf>,
        /// Take in the notes of agents too, those that `tickwave annotations add` wrote. Without it
        /// they're left out, and a line says how many.
        #[arg(long)]
        agent_notes: bool,
        /// Write nothing: compare the recording with the copy bundling it with the sidecar would
        /// write, leaving out both files' auxiliary records, such as a decode record. Exits with
        /// status 0 where they are alike, and 3 where they differ, saying where. Any other
        /// problem, such as a sidecar that fails its check, exits with status 1.
        #[arg(long)]
        check: bool,
    },
    /// Work with a recording's sidecar annotations.
    ///
    /// A sidecar's files lie beside the recording, and somebody who is sent the recording alone doesn't
    /// have them. `tickwave bundle` puts them inside, which makes one file to send.
    Annotations {
        #[command(subcommand)]
        command: AnnotationsCommand,
    },
    /// Run protocol decoders over a recording.
    ///
    /// They run from its start, and the command counts the items of each kind they decode, or with
    /// --json writes each item out. With --record, it writes what they decode into the recording as
    /// its decode record; with --check, it says whether the one it holds is current. Where a
    /// decoder breaks a rule of its contract, it's stopped there: what came before is written, and
    /// the command says where and why and exits with status 1.
    Decode(DecodeArgs),
    /// List the decoders, or say what one takes.
    ///
    /// They are those `tickwave decode` and `render` run, each with what it reads. Given one, it
    /// says its channels, its inputs and its settings, and gives a `-d` line to copy.
    Decoders {
        /// The decoder to say more of, by its name or the start of it.
        name: Option<String>,
        #[command(flatten)]
        modules: Modules,
    },
    /// Draw a window of a recording as an SVG or a PNG.
    ///
    /// It's drawn as the web view draws it: its channels in rows under one time axis, overlaid where
    /// its sidecar overlays them, its annotations in a lane over them, and each decoder its sidecar's
    /// [[decode]] tables give in a row under its wires, with what went wrong in red. The decode runs
    /// to the recording's end first, from its decode record where that is current. An SVG follows its
    /// reader's day or night, and keeps its text as text.
    ///
    /// Where no window is given, it's the span the recording's stored view opens at (its sidecar's
    /// `[view]`), or else the whole recording.
    Render(RenderArgs),
    /// Write a recording as a VCD, or as a sigrok session file.
    ///
    /// In a VCD, digital channels are wires and analog ones reals. Where a channel wasn't recorded
    /// or lost samples, a wire is `x` and a real is `nan`. Times are the recording's own, on the
    /// coarsest timescale that counts every tick exactly. Where there is none, they're rounded, and
    /// a line says by how much. The dots in a name are scopes. Any other character that a VCD's
    /// names can't hold is replaced, and a line gives the channel's new name.
    ///
    /// A session file (.sr), for PulseView or sigrok-cli, is samples at one rate, and starts at 0.
    /// The rate is the lowest that has a sample at every edge and every analog sample, or --rate.
    /// Where a channel wasn't recorded or lost samples, a digital one keeps the level before, and
    /// an analog one is NaN. A line says what else the file couldn't hold.
    ///
    /// A derived channel is left out.
    Export(ExportArgs),
    /// Write the chart files a chart recipe describes.
    ///
    /// They are `tickwave-chart/1` files, written beside the recipe. Each point is a sidecar
    /// annotation of a recording the recipe names, resolved as `annotations check --decode`
    /// resolves it, and its figures are the annotation's values or its measure as an inset reads
    /// it. A recording whose decode record is missing or stale is decoded instead, with a line
    /// saying so. A problem with the recipe, a sidecar or a figure writes nothing and exits with
    /// status 1, listing every problem found. A broken decode record, its stamps matching and a
    /// part of it not reading, is a problem too, and where it's the only one, the status is 4, as
    /// `annotations check --decode` gives.
    Chart {
        /// The recipe: a TOML file of format `tickwave-chart-recipe/1`. The recordings and
        /// sidecars it names are found relative to it.
        recipe: PathBuf,
        /// Write nothing: compare each chart file with what the recipe writes, byte for byte, and
        /// list each one stale or missing. Exits with status 3 where any is.
        #[arg(long)]
        check: bool,
        #[command(flatten)]
        modules: Modules,
    },
    /// Finish a recording cut off before its end.
    ///
    /// A crash, a power cut or a full disk leaves one without its footer. This writes a copy with
    /// every whole record and a footer for them. Each annotation generator's file goes beside the
    /// copy, as `<name>.<source>.jsonl`. Where those records can't be finished as they lie, the
    /// recording is re-cut instead, as `recut` does, and a line says why.
    Repair {
        /// The recording cut off.
        file: PathBuf,
        /// The finished copy to write.
        #[arg(short, long)]
        output: PathBuf,
        /// The zstd level for the overview repair writes, from 1 to 22.
        #[arg(long, default_value_t = 19, value_parser = clap::value_parser!(i32).range(1..=22))]
        level: i32,
    },
    /// Write a recording again with blocks of the usual size.
    ///
    /// One that a recorder flushed often needs it. The copy holds the same content, with the same
    /// id, and is checked before it is written. A recording cut off before its end is finished as
    /// `repair` would finish it, but the copy alone holds its annotations: `repair` also writes
    /// each generator's file beside it.
    Recut {
        /// The recording.
        input: PathBuf,
        /// The copy to write.
        #[arg(short, long)]
        output: PathBuf,
        /// The decoded size each block aims for, in KiB: at most 2048, half the most a block
        /// holds.
        #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(1..=MAX_BLOCK_KIB))]
        block_kib: u32,
        /// The zstd level, from 1 to 22.
        #[arg(long, default_value_t = 19, value_parser = clap::value_parser!(i32).range(1..=22))]
        level: i32,
    },
    /// Open a recording in the app, or in the browser.
    ///
    /// The app is tickwave-viewer, and opens it where that is beside this program or on PATH. Where it
    /// isn't, over SSH, and with --browser, a page opens in the browser. The page and the files are
    /// served on 127.0.0.1 until Ctrl-C, and the page can save annotations to the sidecar.
    Open(OpenArgs),
    /// Say what the viewers open on this computer show.
    ///
    /// It's for a program to work from what its reader is looking at: the recording, the window,
    /// what's selected, the cursors, the channels, and the decoders with the settings they run
    /// with, saved or not. It asks each viewer now, tickwave-viewer and the pages of `tickwave
    /// open`, and only reads: nothing in them changes.
    ///
    /// Exits with status 0 where one viewer answers and something is selected in it, 5 where
    /// nothing is, and 6 where more than one answers, the one last used first. 3 says that no
    /// viewer is open, or none on RECORDING; 7 that one is with nothing to say, as with no
    /// recording open in it; and 4 that this program may not look, as in a sandbox, which doesn't
    /// say that none is open. Any other problem exits with status 1.
    Viewing(ViewingArgs),
    /// Print the skills for coding agents, or install them.
    ///
    /// A skill is a text that tells an agent how to go about something with tickwave: which command
    /// answers what, in which order, and what not to conclude. Alone, it lists them with what each is
    /// for. They're those of this version, and nothing is fetched. After an update, install them again:
    /// that replaces the ones it wrote before.
    Skill(SkillArgs),
}

#[derive(Args)]
struct LookArgs {
    /// The recording, or a capture: a sigrok session, a VCD file, a CSV table or the folder of a
    /// Saleae export. A capture is converted in memory, and nothing is written.
    recording: PathBuf,
    /// Only these channels, each by its name, with all their bursts and all the lengths of
    /// their pulses in place of the first few.
    #[arg(value_name = "CHANNEL")]
    channels: Vec<String>,
    /// Say what differs between this recording and another, such as that of a board that works. They're
    /// lined up by an edge that both have, and their channels go by name. A window is of this
    /// recording, and then the same stretch of the other.
    #[arg(long, value_name = "OTHER")]
    against: Option<PathBuf>,
    #[command(flatten)]
    window: NotedWindow,
    /// Print it as one JSON object, its times in the recording's ticks. Its keys:
    /// <https://escapement-project.github.io/tickwave/docs/answers.html>
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct EdgesArgs {
    /// The recording, or a capture: a sigrok session, a VCD file, a CSV table or the folder of a
    /// Saleae export. Of a capture, only the channels you name are converted, in memory, and nothing is
    /// written.
    recording: PathBuf,
    /// The channels, each by its name, or by what follows the last . or / in it where no other
    /// channel has the same there. With :rise or :fall after it, only its edges that way,
    /// each still timed from the edge before it, which goes the other way.
    #[arg(required = true, value_name = "CHANNEL[:rise|:fall]")]
    channels: Vec<String>,
    #[command(flatten)]
    window: NotedWindow,
    /// Say with each row what level this channel has just before it, or an analog one what value. One
    /// that changes at the very same time changes after it. Give it once for each channel.
    #[arg(long, value_name = "CHANNEL")]
    level_of: Vec<String>,
    /// The most rows to list, or all of them. 0 says only how many there are. Without it, 40 in the
    /// text and all in the JSON.
    #[arg(long, value_name = "N|all", value_parser = edges::parse_limit)]
    limit: Option<edges::Limit>,
    /// Print it as JSON, an object a line: the question, each row, and last the `closing`, which only
    /// a whole answer has. Its times are in the recording's ticks. Its keys:
    /// <https://escapement-project.github.io/tickwave/docs/answers.html>
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct MeasureArgs {
    /// The recording, or a capture: a sigrok session, a VCD file, a CSV table or the folder of a
    /// Saleae export. Of a capture, only the channels you name are converted, in memory, and nothing is
    /// written.
    recording: PathBuf,
    /// The channel, by its name, or by what follows the last . or / in it where no other channel has
    /// the same there. With :rise, :fall or :edge after it, those of its edges.
    /// Without, its rises, or all its edges with --after.
    #[arg(value_name = "CHANNEL[:rise|:fall|:edge]")]
    channel: String,
    #[command(flatten)]
    window: NotedWindow,
    /// Time each edge from the last of these before it, such as CLK:rise.
    #[arg(
        long,
        value_name = "CHANNEL:rise|:fall|:edge",
        allow_hyphen_values = true,
        conflicts_with = "between"
    )]
    after: Option<String>,
    /// Time an analog channel from one value to the other and back, such as 0.5V..2.8V. Each has its
    /// unit, that of the channel, with a prefix or without.
    #[arg(
        long,
        value_name = "LOW..HIGH",
        value_parser = measure::parse_between,
        allow_hyphen_values = true
    )]
    between: Option<measure::Between>,
    /// Tell them apart by the level this digital channel has where each begins: just before the edge it
    /// is timed from. One that changes at the very same time changes after it.
    #[arg(long, value_name = "CHANNEL", conflicts_with = "between")]
    level_of: Option<String>,
    /// Print it as JSON, an object a line: the question, each row, and last the `closing`, which only
    /// a whole answer has. Its times are in the recording's ticks. Its keys:
    /// <https://escapement-project.github.io/tickwave/docs/answers.html>
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct SkillArgs {
    /// The one to print, or to install alone.
    #[arg(value_parser = skill::names())]
    name: Option<String>,
    /// Write them where agents look for skills: `.agents/skills` in your home folder, for every
    /// project, or in FOLDER, for the project there. If there's a `.claude` folder too, they also go
    /// into its `skills`, where Claude Code looks.
    #[arg(long, value_name = "FOLDER", num_args = 0..=1, require_equals = true)]
    install: Option<Option<PathBuf>>,
}

#[derive(Args)]
struct ViewingArgs {
    /// Only the viewers on this recording: its file, a copy of it, or its content id.
    recording: Option<PathBuf>,
    /// Print one JSON object: `viewers`, each with what it shows, its times in ticks and as times
    /// with units, and `unanswered`, those with nothing to say and why.
    #[arg(long, conflicts_with = "recipe")]
    json: bool,
    /// Print only the decoders with their settings, as the `[[decode]]` tables that `tickwave
    /// decode --recipe` takes. The status is then 0 whether or not something is selected, and
    /// where more than one viewer answers, nothing is printed but their names.
    #[arg(long)]
    recipe: bool,
}

#[derive(Args)]
struct MergeArgs {
    /// Two or more .tickwave recordings, in order.
    #[arg(required = true, num_args = 2..)]
    inputs: Vec<PathBuf>,
    /// The merged recording to write.
    #[arg(short, long)]
    output: PathBuf,
    /// A channel to take, as `<input>:<name>` or `<input>:<name>=<new name>`, inputs counted
    /// from 1. The new name is what follows the last `=`. An input with none named gives every
    /// channel under its own name; a name another input took is then `<file stem>/<name>`.
    #[arg(long = "channel", value_name = "N:NAME[=NEW]", value_parser = taken)]
    channels: Vec<(usize, String, Option<String>)>,
    /// Move an input's channels together, as `<input>=<time>`, at the merged rate: a whole
    /// number of merged ticks, or a decimal with a unit, within 0.01 of a merged tick. Where a
    /// merged tick is under 1/100 of the fastest input's, it goes to the nearest instead.
    /// Positive moves it later. Or place it by two marks, `<input>=<x>@<y>,<x>@<y>`: each
    /// an event's time in the input's own time and the merged time it takes, both with a unit,
    /// such as 1.5ms@2.25ms, which give the input's move and its stretch.
    #[arg(long = "align", value_name = "N=TIME", value_parser = align)]
    aligns: Vec<(usize, String)>,
    /// Stretch an input's ticks, as `<input>=<a>/<b>` or `<input>=<±N>ppm`: above 1, or a
    /// positive change, says its clock ran slow, so each of its ticks takes longer.
    #[arg(long = "stretch", value_name = "N=RATIO", value_parser = stretch)]
    stretches: Vec<(usize, String)>,
    /// Move an input so its anchor lands on the tick where input 1's lies: `<anchor>` gives
    /// every input one, and `<input>=<anchor>` one input its own, in place of that. An anchor
    /// is `@<id>`, the start of the annotation of that id in the input's sidecar, beside it or
    /// else bundled, resolved as `annotations check --decode` resolves one. Or it is
    /// `<channel>:rise` or `<channel>:fall`, that digital channel's first such edge, and with
    /// `@<time>` after it, its first at or after that time in the input's own time. A channel
    /// goes by the input's own name for it. Input 1 takes an anchor where any input does, and
    /// an input takes an anchor or --align, not both.
    #[arg(long = "anchor", value_name = "[N=]ANCHOR", value_parser = anchor)]
    anchors: Vec<(Option<usize>, String, Given)>,
    #[command(flatten)]
    modules: Modules,
    /// Move an output channel, as `<name>=<time>`, in its source's own ticks: a whole number
    /// of them, or a decimal with a unit, within 0.01 of one. Positive is later.
    #[arg(long = "offset", value_name = "NAME=TIME", value_parser = offset)]
    offsets: Vec<(String, String)>,
    /// Keep only part of each input, as `<from>..<to>`, or of an output channel, as
    /// `<name>=<from>..<to>`, in the input's own time, before any alignment or --offset moves it.
    /// Both times take a unit, or neither. A channel named takes its own in place of the other.
    #[arg(long = "keep", value_name = "[NAME=]FROM..TO", value_parser = keep, allow_hyphen_values = true)]
    keeps: Vec<(Option<String>, KeepAll)>,
    /// An analog output channel's unit, as `<name>=<unit>`.
    #[arg(long = "unit", value_name = "NAME=UNIT", value_parser = named)]
    units: Vec<(String, String)>,
    /// Overlay the channels the inputs share: for each name two or more inputs give an analog
    /// or derived channel, an `[[overlay]]` table of each input's, by its name in the merge.
    /// The merged recording then bundles nothing, and its whole sidecar goes beside it: a
    /// hand-written file, `<name>.annotations.toml`, with the tables and what the inputs' own
    /// hold, and the generator files. Each is a new file, and none overwrites one. Where no
    /// name is shared, the merge bundles its sidecar as it does without --overlay.
    #[arg(long)]
    overlay: bool,
    /// The recording's title, which a view shows. Without one, a view shows the file's name.
    #[arg(long)]
    title: Option<String>,
    /// Free metadata, as `<key>=<value>`.
    #[arg(long = "meta", value_parser = pair)]
    meta: Vec<(String, String)>,
    /// The zstd level of the channels the merge encodes again, from 1 to 22.
    #[arg(long, default_value_t = 19, value_parser = clap::value_parser!(i32).range(1..=22))]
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
    /// The recording, or a capture: a sigrok session, a VCD file, a CSV table or the folder
    /// of a Saleae export. A capture is converted in memory, and nothing is written.
    recording: PathBuf,
    /// A decoder to run, such as `uart:line=D0,baud=115200`. Give it once for each. A key is one
    /// of the decoder's channels, inputs or settings, which `tickwave decoders <NAME>` lists. A
    /// channel left out is found by its name, a clock by its edges, or as the only one no decoder
    /// reads yet, and a line says which it is. A decoder that reads another's output, such as
    /// adiv5, reads the last one before it. ID= names it, as in `tx=uart:line=D0`: citations of
    /// its items start with its ID.
    #[arg(
        short,
        long = "decoder",
        value_name = "[ID=]DECODER[:KEY=VALUE,...]",
        conflicts_with_all = ["recipe", "sidecar"]
    )]
    decoders: Vec<String>,
    /// A recipe: a TOML file of `[[decode]]` tables, each naming a decoder and the channels or
    /// the analysis it reads. Without it, -d or --sidecar, the tables of the sidecar beside the
    /// recording, `<name>.annotations.toml`, or else of the one it bundles.
    #[arg(long, conflicts_with = "sidecar")]
    recipe: Option<PathBuf>,
    /// A sidecar's hand-written TOML file, whose `[[decode]]` tables to run. Its includes are
    /// read from beside it, and it is checked against the recording first.
    #[arg(long)]
    sidecar: Option<PathBuf>,
    #[command(flatten)]
    modules: Modules,
    /// Only these kinds of item, separated by commas, each `<kind>` of any analysis,
    /// `<analysis>/<kind>`, or `<analysis>/*` for every kind of one. Analyses that none of them
    /// needs are not run.
    #[arg(long, value_delimiter = ',', value_name = "KINDS")]
    kinds: Vec<String>,
    /// Only items that end after this time on the recording's axis: a whole number of its
    /// ticks, or a decimal with a unit, such as 1.5ms.
    #[arg(long, value_name = "TIME", allow_hyphen_values = true)]
    from: Option<String>,
    /// Only items that start before this time. The decoders stop once each of those has
    /// closed.
    #[arg(long, value_name = "TIME", allow_hyphen_values = true)]
    to: Option<String>,
    /// Write one JSON object a line for each item, each analysis's in the order they close: its
    /// citation, kind, span in axis ticks, label, fields, links, who drives the line, and
    /// its kind's measure as an inset shows it. After them, a line whose one key is `stopped` for
    /// each decoder that broke a rule, and `left_open` for each that left items open.
    #[arg(long)]
    json: bool,
    /// Write a line for each item, in the order they start in: its start, its kind and its label.
    /// A decoder of text, such as UART, gives the lines of its text instead, or their bytes in hex
    /// where they are hardly text. A bus whose bytes belong to its transfers, such as I2C, gives
    /// the transfers, each with its first 16 bytes in hex, and what went wrong in them. --kinds
    /// lists the items of any kind. Where several decoders run, each line names its own. Lines that
    /// come three times or more in a row, one or several together, are written once, with how often
    /// they came and when the last began: --json writes each. The counts go to stderr
    #[arg(long, conflicts_with_all = ["json", "record", "check"])]
    list: bool,
    /// With --list, write after each line's start how long that is after the end of everything
    /// listed before it, as +48.752 us: the pause between two transfers, or before an answer. A line
    /// that starts before that has a - there
    #[arg(long, requires = "list")]
    gaps: bool,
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
struct RenderArgs {
    /// The recording, or a capture to convert first.
    recording: PathBuf,
    /// A decoder to draw, in place of those the sidecar's [[decode]] tables give, as
    /// `tickwave decode` takes one, such as `uart:line=D0,baud=115200`. Give it once for each.
    #[arg(
        short,
        long = "decoder",
        value_name = "[ID=]DECODER[:KEY=VALUE,...]",
        conflicts_with = "sidecar"
    )]
    decoders: Vec<String>,
    #[command(flatten)]
    modules: Modules,
    #[command(flatten)]
    window: Window,
    /// Draw the window an inset shows an annotation over: its span with 6 % of the span either
    /// side, or for a point, the larger of 1,000 ticks and a two-thousandth of the recording
    /// either side. Give an annotation's ID, or a decoded item's citation, such as
    /// swd/transfer/377095057, which the recording's decode record finds where it is current
    /// and a decode from the start finds where it isn't. The figure draws the annotation's own
    /// label over its span, and the annotations that lie inside that span, and no others.
    #[arg(long, value_name = "ID", conflicts_with_all = ["window", "at"])]
    annotation: Option<String>,
    /// A sidecar's hand-written TOML file to draw the recording with, in place of the one it
    /// bundles, as a viewer takes one: its annotations, roles, overlays, decoders and stored
    /// view apply, and --annotation looks in it. Its includes are read from beside it. It is
    /// checked against the recording first, and a problem stops the render. Defaults to
    /// `<name>.annotations.toml` beside a recording if it exists.
    #[arg(long)]
    sidecar: Option<PathBuf>,
    /// A channel to draw, by name. Give it once for each, in the order they draw, but for those a
    /// decoder reads, which stand together over it. Without it, the channels the recording's stored view shows, else every channel. An annotation's own
    /// channels don't choose them, as they don't choose an inset's.
    #[arg(long = "channel", value_name = "NAME")]
    channels: Vec<String>,
    /// Draw the lengths of a channel's pulses under it: a dot for each pulse, where it begins across
    /// and how long it lasts up, on a scale of decades. The few that are unlike the rest stand out,
    /// with how long they are. Give it once for each channel.
    #[arg(long, value_name = "CHANNEL")]
    lengths: Vec<String>,
    /// The width the image is shown at: in CSS px, such as 720, or on paper in millimetres, such
    /// as 85mm. Names, axis labels and how crowded a channel reads are decided at it. On paper a
    /// name is set at 9.75 pt and an axis label at 8.25 pt, whatever the width.
    #[arg(long, value_name = "PX|MMmm", default_value = "960", value_parser = render::parse_width)]
    width: render::Width,
    /// Draw every row of a decoder that has something in the window, and its bits, by its ID, such
    /// as i2c, or of all of them with `all`. Give it once for each. Without it a decoder has one
    /// row, the one that stands for it in a viewer until it's opened there. Where --annotation gives
    /// a decoded item, that item's own row and bits are drawn whatever this says.
    #[arg(long, value_name = "ID|all")]
    unfold: Vec<String>,
    /// Mark a time in the window, such as 377.2ms, or where the note @ID starts: a line down the
    /// rows, with the time over it. Give it twice for A and B, and how long it is between them.
    #[arg(
        long = "cursor",
        value_name = "TIME|@ID",
        value_parser = At::read,
        allow_hyphen_values = true
    )]
    cursors: Vec<At>,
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
    /// Device pixels a CSS px, at least 0.25, 2 unless given: how finely a --width in CSS px
    /// is drawn. A trace is read and drawn a column a device pixel, and a PNG has a pixel for
    /// each.
    #[arg(long)]
    scale: Option<f64>,
    /// Device pixels an inch, at least 24, 300 unless given: how finely a --width in
    /// millimetres is drawn, as --scale says it of one in CSS px. The PNG carries it, so a
    /// program that places the image takes its size, and an SVG gives its size in mm.
    #[arg(long)]
    dpi: Option<f64>,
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
    /// What to draw on, for paper or a slide: white, a colour as '#rrggbb', in quotes, as a
    /// shell takes a bare # for a comment, or none, so that what the figure lies on shows
    /// through. On a colour the ink is day's or night's, the one that reads on it, so a colour
    /// takes no --face, and an SVG looks the same to every reader. With none, a PNG takes the ink
    /// of --face, and an SVG follows its reader's. Without this, the colour of the design system's
    /// pages.
    #[arg(long, value_name = "COLOUR|none", value_parser = render::parse_background)]
    background: Option<escapement_tickwave_render::Background>,
    /// The file to write, whole once the image is drawn; standard output without it, or with `-`.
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
            "window", "at", "annotation", "channels", "lengths", "unfold", "cursors", "no_overlays",
            "values", "oversample"
        ]
    )]
    persistence: Option<String>,
}

#[derive(Args)]
struct ExportArgs {
    /// The recording, or a capture to convert first.
    recording: PathBuf,
    /// A channel to write, by name. Give it once for each, in the order they are written. Without
    /// it, every channel.
    #[arg(long = "channel", value_name = "NAME")]
    channels: Vec<String>,
    #[command(flatten)]
    window: NotedWindow,
    /// What to write. Where it isn't given, -o's extension says which, and without either it's a
    /// VCD.
    #[arg(long, value_enum)]
    format: Option<export::Format>,
    /// The sample rate of a session file, in hertz, with an optional k, M or G, such as 50M. An
    /// edge between two samples is then at the later one, and a pulse between two is left out.
    #[arg(long, value_name = "HZ")]
    rate: Option<SampleRate>,
    /// The file to write, whole once the export is done; standard output without it, or with `-`.
    #[arg(short, long)]
    output: Option<PathBuf>,
}

#[derive(Args)]
struct OpenArgs {
    /// The recording: a file, or for the app an http:// or https:// address too.
    recording: PathBuf,
    /// Open it in your browser though the app is installed, and serve it until Ctrl-C.
    #[arg(long)]
    browser: bool,
    /// Open it in the app, or fail where tickwave-viewer isn't installed.
    #[arg(long, conflicts_with_all = ["browser", "port", "no_browser"])]
    native: bool,
    /// Open the app in a window of its own. Without it, the window that has the recording open comes
    /// to the front, else it gets a tab in a window that's there.
    #[arg(long, conflicts_with_all = ["browser", "port", "no_browser"])]
    new_window: bool,
    /// The sidecar's hand-written TOML file; for the app, a file or an address. Defaults
    /// to `<name>.annotations.toml` beside the recording if it exists.
    #[arg(long, value_name = "FILE")]
    sidecar: Option<PathBuf>,
    #[arg(long, hide = true, value_name = "FILE", value_parser = moved_to_sidecar)]
    _annotations: Option<Infallible>,
    /// Open at an annotation's ID or a decoded citation, such as swd/read/377094557.
    #[arg(long, value_name = "ID")]
    at: Option<String>,
    /// Open over START..END, both in ticks or both with time units, such as 377ms..378ms.
    #[arg(long, value_name = "START..END", value_parser = parse_window, allow_hyphen_values = true)]
    window: Option<(String, String)>,
    /// Open with a cursor at a time, in ticks or with a unit, such as 377.2ms. Give it twice for A
    /// and B.
    #[arg(
        long = "cursor",
        value_name = "TIME",
        value_parser = parse_cursor,
        allow_hyphen_values = true
    )]
    cursors: Vec<String>,
    /// Open on the persistence view the sidecar's `[[persistence]]` table of this ID gives, in
    /// place of the plot.
    #[arg(long, value_name = "ID")]
    persistence: Option<String>,
    #[command(flatten)]
    modules: Modules,
    /// The page's port. Without it, the system chooses one.
    #[arg(long)]
    port: Option<u16>,
    /// Serve the page and print its address without starting a browser.
    #[arg(long)]
    no_browser: bool,
}

impl OpenArgs {
    fn wanted(&self) -> open::Wanted {
        match self.native || self.new_window {
            true => open::Wanted::App,
            false => open::Wanted::page(self.browser, self.port, self.no_browser),
        }
    }
}

#[derive(Args)]
struct AndOpen {
    /// Open the recording once it is written, as `tickwave open` does: in the app where that is
    /// installed, else in the browser, served until Ctrl-C.
    #[arg(long)]
    open: bool,
    /// With --open: open it in the browser, served on this port.
    #[arg(long, requires = "open")]
    port: Option<u16>,
    /// With --open: serve the page and print its address without starting a browser.
    #[arg(long, requires = "open")]
    no_browser: bool,
}

impl AndOpen {
    /// The viewer, if the recording is to be opened: had before a conversion starts, so where there
    /// is none that is said before the work rather than after it.
    fn viewer(&self) -> Result<Option<open::Viewer>> {
        let wanted = open::Wanted::page(false, self.port, self.no_browser);
        self.open.then(|| open::Viewer::find(wanted)).transpose()
    }

    /// Opens `recording` with `viewer`, if there is one.
    fn serve(&self, viewer: Option<open::Viewer>, recording: &Path) -> Result<()> {
        match viewer {
            Some(viewer) => viewer.open(recording, None, &open::At::default()),
            None => Ok(()),
        }
    }
}

#[derive(Subcommand)]
enum AnnotationsCommand {
    /// Check a sidecar against its recording.
    ///
    /// It checks ids, refs, includes, channels, times and the recording id. Exits non-zero,
    /// listing every problem, if any is found.
    Check {
        /// The recording.
        recording: PathBuf,
        /// The sidecar's hand-written TOML file. Its includes are read from beside it. Defaults to
        /// `<name>.annotations.toml` beside the recording.
        #[arg(long, value_name = "FILE")]
        sidecar: Option<PathBuf>,
        #[arg(hide = true, value_name = "SIDECAR", value_parser = moved_to_sidecar)]
        _sidecar: Option<Infallible>,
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
        #[command(flatten)]
        modules: Modules,
    },
    /// Write a note of what a program found, where a person sees it in either viewer.
    ///
    /// It's for a program, such as a coding agent. A person's notes are made in a viewer. The note
    /// goes in `<name>.agent.jsonl` beside the recording, a file that `<name>.annotations.toml`
    /// includes: what a person wrote there stays as it was. Where the recording has no sidecar
    /// beside it, the one it bundles is put there, or else a new one. The note's id is its --kind
    /// and the tick it starts at. The same note twice changes nothing. Nothing is written where the
    /// sidecar wouldn't check.
    Add(AddArgs),
    /// Change a note that `add` wrote: what is given is set, and the rest of it stays.
    ///
    /// An empty one, as --text "", takes that out of the note. Its id stays too.
    Change(ChangeArgs),
    /// Remove a note that `add` wrote.
    Remove(RemoveArgs),
}

#[derive(Args)]
struct AddArgs {
    /// The recording.
    recording: PathBuf,
    #[command(flatten)]
    place: Place,
    /// What it says: a short text, drawn at the note.
    #[arg(long, value_name = "TEXT", value_parser = notes::label)]
    label: String,
    #[command(flatten)]
    note: NoteArgs,
    /// Whose note it is, for more than one agent on a recording: `agent`, or a name that starts
    /// with `agent-`. Each has a file of its own.
    #[arg(long, value_name = "NAME", default_value = import::sidecar::AGENT, value_parser = notes::agent_name)]
    source: String,
    /// The sidecar's hand-written TOML file, where it isn't `<name>.annotations.toml` beside the
    /// recording.
    #[arg(long, value_name = "FILE")]
    sidecar: Option<PathBuf>,
}

/// What `add` and `change` both take of a note.
#[derive(Args)]
struct NoteArgs {
    /// A channel it's about, by its whole name. Give it once for each. Without it, it's about them
    /// all.
    #[arg(long, value_name = "NAME")]
    channel: Vec<String>,
    /// What kind of thing it is, in a word, such as runt.
    #[arg(long, value_name = "WORD", value_parser = notes::kind)]
    kind: Option<String>,
    /// More than the label has room for.
    #[arg(long, value_name = "TEXT")]
    text: Option<String>,
    /// A figure of it by name, a decimal and its unit, such as start_bit="3.03 us". A name has
    /// lower-case letters, digits and _. Give it once for each.
    #[arg(long, value_name = "NAME=FIGURE", value_parser = notes::value)]
    value: Vec<(String, String)>,
}

#[derive(Args)]
struct ChangeArgs {
    /// The recording.
    recording: PathBuf,
    /// The note's id, as `add` said it, such as agent/runt/8603640.
    id: String,
    #[command(flatten)]
    place: Place,
    /// What it says: a short text, drawn at the note.
    #[arg(long, value_name = "TEXT", value_parser = notes::label)]
    label: Option<String>,
    #[command(flatten)]
    note: NoteArgs,
    /// Change a note that a person wrote, in their file.
    #[arg(long)]
    hand_written: bool,
    /// The sidecar's hand-written TOML file, where it isn't `<name>.annotations.toml` beside the
    /// recording.
    #[arg(long, value_name = "FILE")]
    sidecar: Option<PathBuf>,
}

#[derive(Args)]
struct RemoveArgs {
    /// The recording.
    recording: PathBuf,
    /// The note's id, as `add` said it, such as agent/runt/8603640.
    id: String,
    /// Remove a note that a person wrote, from their file.
    #[arg(long)]
    hand_written: bool,
    /// The sidecar's hand-written TOML file, where it isn't `<name>.annotations.toml` beside the
    /// recording.
    #[arg(long, value_name = "FILE")]
    sidecar: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Source {
    /// Saleae Logic 2's binary export: a directory with one file a channel.
    Saleae {
        /// The export's directory.
        dir: PathBuf,
        /// The recording to write.
        #[arg(short, long)]
        output: PathBuf,
        /// A channel to take, as `<file stem>=<name>`, such as `digital_3_0=SWCLK`. Channels not
        /// named are left out.
        #[arg(long = "channel", value_name = "STEM=NAME", value_parser = named, required = true)]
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
        /// The session file.
        file: PathBuf,
        /// The recording to write.
        #[arg(short, long)]
        output: PathBuf,
        /// A channel to take, as `<probe name>=<name>`. Without any, every enabled channel goes
        /// in under its own name.
        #[arg(long = "channel", value_name = "PROBE=NAME", value_parser = named)]
        channels: Vec<(String, String)>,
        #[command(flatten)]
        common: Common,
        #[command(flatten)]
        and_open: AndOpen,
    },
    /// A value change dump (`.vcd`), as simulators and others write them.
    ///
    /// A bus goes in as a channel for each bit, and a level that is neither 0 nor 1 as unknown.
    /// Real signals are listed as skipped.
    Vcd {
        /// The dump.
        file: PathBuf,
        /// The recording to write.
        #[arg(short, long)]
        output: PathBuf,
        /// A signal to take, as `<scope path>=<name>`, such as `top.dut.clk=CLK`, or
        /// `top.dut.data[3]=D3` for a bit of a bus. Without any, every signal goes in under its
        /// scope path.
        #[arg(long = "channel", value_name = "PATH=NAME", value_parser = named)]
        channels: Vec<(String, String)>,
        #[command(flatten)]
        common: Common,
        #[command(flatten)]
        and_open: AndOpen,
    },
    /// A table (`.csv`) with a column of times, as oscilloscopes, Logic 2 and others export.
    ///
    /// A column of 0s and 1s is a digital channel, and one of other numbers, evenly spaced in time,
    /// an analog one. The rest are listed as skipped.
    Csv {
        /// The table.
        file: PathBuf,
        /// The recording to write.
        #[arg(short, long)]
        output: PathBuf,
        /// A column to take, as `<header>=<name>`, without the unit the header ends with. Without
        /// any, every column goes in under its header.
        #[arg(long = "channel", value_name = "HEADER=NAME", value_parser = named)]
        channels: Vec<(String, String)>,
        #[command(flatten)]
        common: Common,
        #[command(flatten)]
        and_open: AndOpen,
    },
}

#[derive(Args)]
struct Common {
    /// The recording's title, which a view shows. Without one, a view shows the file's name.
    #[arg(long)]
    title: Option<String>,
    /// Free metadata, as `<key>=<value>`, such as `firmware=verge`.
    #[arg(long = "meta", value_parser = pair)]
    meta: Vec<(String, String)>,
    /// The zstd level, from 1 to 22.
    #[arg(long, default_value_t = 19, value_parser = clap::value_parser!(i32).range(1..=22))]
    level: i32,
    /// The decoded size each block aims for, in KiB: at most 2048, half the most a block holds.
    #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(1..=MAX_BLOCK_KIB))]
    block_kib: u32,
    /// An analog channel's unit, as `<name>=<unit>`, where the source does not state one.
    #[arg(long = "unit", value_name = "NAME=UNIT", value_parser = named)]
    units: Vec<(String, String)>,
    /// Move a channel along the time axis, as `<name>=<time>`, such as `SWCLK=-40ns`. A positive
    /// time moves it later. The name is the one stored, after --channel. The time is the source's:
    /// a whole number of its ticks, or a decimal with a unit (s, ms, us, ns, ps), within 0.01 of a
    /// tick.
    #[arg(long = "offset", value_name = "NAME=TIME", value_parser = offset)]
    offsets: Vec<(String, String)>,
    /// Keep only part of the capture, as `<from>..<to>`, such as `1.2ms..2ms`, or of one channel,
    /// as `<name>=<from>..<to>`, such as `SWCLK=1.2ms..2ms`; a channel named takes its own in
    /// place of the other. Either end may be left open, as in `1.2ms..`. Both take a unit, or
    /// neither. The times are the source's own, before any --offset moves a channel, and round to
    /// the nearest tick.
    #[arg(long = "keep", value_name = "[NAME=]FROM..TO", value_parser = keep, allow_hyphen_values = true)]
    keeps: Vec<(Option<String>, KeepAll)>,
    /// Add what a sensor measures, worked out from the channel that records its output, as
    /// `<name>=<channel>:<output>=<reading>`: `I=VSENSE:100mV=1mA` for a current sensor that gives
    /// 100 mV for each mA. Where it gives something at 0, say what: `I=VSENSE:100mV=1mA,0=3mV`.
    /// The channel stays as it was recorded. Names here are the ones stored, after --channel.
    #[arg(
        long = "sensor",
        value_name = "NAME=CHANNEL:OUTPUT=READING[,0=OUTPUT]",
        value_parser = sensor
    )]
    sensors: Vec<Derive>,
    /// Add the power of a voltage and a current, as `<name>=<channel>,<channel>`, such as
    /// `P=VDD,I`. One of the two may be a --sensor's.
    #[arg(long = "power", value_name = "NAME=CHANNEL,CHANNEL", value_parser = power)]
    powers: Vec<Derive>,
    /// Add the first of two channels less the second, as `<name>=<channel>,<channel>`, such as
    /// `D=DP,DN`.
    #[arg(long = "difference", value_name = "NAME=CHANNEL,CHANNEL", value_parser = difference)]
    differences: Vec<Derive>,
    /// Add a digital channel worked out from an analog one, as `<name>=<channel>:<low>..<high>`:
    /// `RX=V:0.8V..2V` is high once V is at 2 V or over, until it is at 0.8 V or under. One level
    /// alone, `RX=V:1.5V`, is both. A level takes a unit, or is in the channel's own. The channel
    /// can be a --sensor's, a --power's or a --difference's, and it stays as it was recorded.
    #[arg(
        long = "digital",
        value_name = "NAME=CHANNEL:LOW..HIGH",
        value_parser = digital
    )]
    digitals: Vec<Derive>,
}

/// `<name>=<channel>:<output>=<reading>`, with `,0=<output>` after it or not. A channel's name can
/// hold a `:` or a `=`, and a new name or a figure can't.
fn sensor(s: &str) -> Result<Derive, String> {
    let read = || {
        let (name, rest) = s.split_once('=')?;
        let (from, figures) = rest.rsplit_once(':')?;
        let (figures, zero) = match figures.split_once(',') {
            Some((figures, zero)) => (figures, Some(zero.trim().strip_prefix("0=")?.to_owned())),
            None => (figures, None),
        };
        let (output, reading) = figures.split_once('=')?;
        let given = ![name, from, output, reading].contains(&"") && zero.as_deref() != Some("");
        given.then(|| Derive {
            name: name.to_owned(),
            rule: Rule::Sensor {
                from: from.to_owned(),
                output: output.to_owned(),
                reading: reading.to_owned(),
                zero,
            },
        })
    };
    read().ok_or_else(|| {
        format!(
            "expected <name>=<channel>:<output>=<reading>, such as I=VSENSE:100mV=1mA, got {s:?}"
        )
    })
}

/// `<name>=<channel>,<channel>`, a channel worked out from two.
fn two(s: &str) -> Result<(String, [String; 2]), String> {
    s.split_once('=')
        .and_then(|(name, of)| Some((name, of.split_once(',')?)))
        .filter(|(name, (a, b))| !name.is_empty() && !a.is_empty() && !b.is_empty())
        .map(|(name, (a, b))| (name.to_owned(), [a.to_owned(), b.to_owned()]))
        .ok_or_else(|| format!("expected <name>=<channel>,<channel>, got {s:?}"))
}

fn power(s: &str) -> Result<Derive, String> {
    let (name, from) = two(s)?;
    let rule = Rule::Power { from };
    Ok(Derive { name, rule })
}

fn difference(s: &str) -> Result<Derive, String> {
    let (name, from) = two(s)?;
    let rule = Rule::Difference { from };
    Ok(Derive { name, rule })
}

/// `<name>=<channel>:<low>..<high>`, or one level alone for both. A channel's name can hold a `:` or
/// a `=`, as in `sensor`.
fn digital(s: &str) -> Result<Derive, String> {
    let read = || {
        let (name, rest) = s.split_once('=')?;
        let (from, levels) = rest.rsplit_once(':')?;
        let (low, high) = levels.split_once("..").unwrap_or((levels, levels));
        (![name, from, low, high].contains(&"")).then(|| Derive {
            name: name.to_owned(),
            rule: Rule::Levels {
                from: from.to_owned(),
                low: low.to_owned(),
                high: high.to_owned(),
            },
        })
    };
    read().ok_or_else(|| {
        format!("expected <name>=<channel>:<low>..<high>, such as RX=V:0.8V..2V, got {s:?}")
    })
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

/// `<name>=<value>`, split at the last `=`: a channel's name can hold one, and a time, a span, a unit
/// or a new name given here can't.
fn named(s: &str) -> Result<(String, String), String> {
    s.rsplit_once('=')
        .filter(|(name, value)| !name.is_empty() && !value.is_empty())
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .ok_or_else(|| format!("expected <name>=<value>, got {s:?}"))
}

/// `<input>:<name>` or `<input>:<name>=<new>`, the input counted from 1.
fn taken(s: &str) -> Result<(usize, String, Option<String>), String> {
    let wrong = || format!("expected <input>:<name> or <input>:<name>=<new name>, got {s:?}");
    let (input, rest) = s.split_once(':').ok_or_else(wrong)?;
    let input: usize = input.parse().ok().filter(|&n| n >= 1).ok_or_else(wrong)?;
    let (name, new) = match rest.rsplit_once('=') {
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
                if !mark.contains('@') {
                    return Err(wrong());
                }
                check_mark(mark)?;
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
    parse_stretch(ratio)?;
    Ok((input, ratio.to_owned()))
}

/// What an `--anchor` gives: an annotation's id, or an edge.
#[derive(Clone)]
enum Given {
    Annotation(String),
    Edge(Anchor),
}

/// `<anchor>` or `<input>=<anchor>`, the input counted from 1, with the anchor's text: `@<id>`, or
/// an edge as `Anchor::edge` reads one.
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
        None => Given::Edge(Anchor::edge(text)?),
    };
    Ok((input, text.to_owned(), given))
}

fn offset(s: &str) -> Result<(String, String), String> {
    let (name, time) = named(s).map_err(|_| format!("expected <name>=<time>, got {s:?}"))?;
    check_time(&time)?;
    Ok((name, time))
}

/// Refuses a sidecar given as it was before `--sidecar`.
fn moved_to_sidecar(s: &str) -> Result<Infallible, String> {
    let sidecar = words::quoted(s);
    Err(format!(
        "the sidecar goes after its option: --sidecar {sidecar}"
    ))
}

/// A `--keep`: of the channel it names, or of all.
fn keep(s: &str) -> Result<(Option<String>, KeepAll), String> {
    let wrong = || format!("expected <from>..<to>, or <name>=<from>..<to>, got {s:?}");
    let (name, span) = match s.rsplit_once('=') {
        Some(("", _)) => return Err(wrong()),
        Some((name, span)) => (Some(name.to_owned()), span),
        None => (None, s),
    };
    // A third dot would read as the point of a time below 1.
    if span.contains("...") {
        return Err(format!(
            "{span:?}: a span has two dots, and a time below 1 takes its 0, as 0..0.5ms"
        ));
    }
    let (from, to) = span.split_once("..").ok_or_else(wrong)?;
    let end = |time: &str| -> Result<Option<String>, String> {
        if time.trim().is_empty() {
            return Ok(None);
        }
        check_time(time)?;
        Ok(Some(time.to_owned()))
    };
    let (from, to) = (end(from)?, end(to)?);
    if let (Some(from), Some(to)) = (&from, &to)
        && let (Some(n), None) | (None, Some(n)) = (bare_ticks(from), bare_ticks(to))
        && n != 0
    {
        return Err(format!("{span:?}: give both times a unit, or neither"));
    }
    Ok((name, (from, to)))
}

/// The `--keep`s `given`: those that name a channel, and the one of all the others.
fn keeps(given: &[(Option<String>, KeepAll)]) -> anyhow::Result<(Vec<Keep>, KeepAll)> {
    let named = |(name, (from, to)): &(Option<String>, KeepAll)| {
        Some((name.clone()?, from.clone(), to.clone()))
    };
    let mut all = given.iter().filter(|(name, _)| name.is_none());
    let keep_all = all.next().map(|(_, span)| span.clone()).unwrap_or_default();
    if let Some((_, (from, to))) = all.next() {
        anyhow::bail!(
            "a second --keep without a channel's name, {}..{}: give one for the whole file, and \
             <name>=<from>..<to> for a channel that differs",
            from.as_deref().unwrap_or_default(),
            to.as_deref().unwrap_or_default()
        );
    }
    Ok((given.iter().filter_map(named).collect(), keep_all))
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
            words::complain(format_args!("Error: {}", with_causes(&e)));
            std::process::ExitCode::from(if no_channel(&e) { NOT_THERE } else { FAILED })
        }
    }
}

/// Whether `e` is for a channel that isn't there.
fn no_channel(e: &anyhow::Error) -> bool {
    e.chain().any(|e| {
        e.downcast_ref()
            .is_some_and(import::convert::Error::no_channel)
            || e.downcast_ref()
                .is_some_and(import::merge::Error::no_channel)
            || matches!(
                e.downcast_ref(),
                Some(import::export_vcd::Error::NoChannel { .. })
            )
            || matches!(e.downcast_ref(), Some(RecipeError::NoChannel { .. }))
            || matches!(e.downcast_ref(), Some(Refused::NoChannel(_)))
    })
}

/// `e` and its causes, but for a cause the message before it ends with.
fn with_causes(e: &anyhow::Error) -> String {
    let mut said: Vec<String> = vec![];
    for cause in e.chain().map(ToString::to_string) {
        if said.last().is_none_or(|before| !before.ends_with(&cause)) {
            said.push(cause);
        }
    }
    match &said[..] {
        [] | [_] => said.concat(),
        [first, causes @ ..] => format!("{first}\n\nCaused by:\n    {}", causes.join("\n    ")),
    }
}

const FAILED: u8 = 1;
/// The exit status of an argument that can't be taken, as clap has it.
const REFUSED: u8 = 2;
/// The exit status where something asked for isn't in the recording.
const NOT_THERE: u8 = 5;
/// The exit status where the recording can't say what was asked.
const NOT_TOLD: u8 = 6;

/// A command that has said what it found, and ends with this exit status.
#[derive(Debug)]
pub struct Exit(pub u8);

impl Exit {
    /// Says `why`, for the command to end with `status`.
    pub fn saying(status: u8, why: impl std::fmt::Display) -> anyhow::Error {
        words::complain(format_args!("Error: {why}"));
        Self(status).into()
    }
}

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "exit status {}", self.0)
    }
}

impl std::error::Error for Exit {}

fn run() -> Result<()> {
    let cli = Cli::parse();
    say_status(cli.verbose);
    interrupt::watch();
    execute(cli.command, usize::from(cli.max_decoded_mib) << 20)
}

/// Has the lines and the progress bars of a command go to standard error: each line as it reads, or
/// where `verbose`, with its time, level and target, the debug lines of this program among them.
fn say_status(verbose: bool) {
    let indicatif = IndicatifLayer::new();
    let lines = tracing_subscriber::fmt::layer()
        .with_writer(indicatif.get_stderr_writer())
        // Colour only for a person at a terminal: a pipe, a log or CI takes the codes as text.
        .with_ansi(
            std::io::stderr().is_terminal()
                && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()),
        );
    let (lines, own) = match verbose {
        true => (lines.boxed(), LevelFilter::DEBUG),
        false => (lines.event_format(Plain).boxed(), LevelFilter::INFO),
    };
    let shown = Targets::new()
        .with_default(LevelFilter::INFO)
        .with_target(TARGET, own);
    tracing_subscriber::registry()
        .with(shown)
        .with(lines)
        .with(indicatif)
        .init();
}

/// A line as it reads, after "Warning: " where it is one.
struct Plain;

impl<S, N> FormatEvent<S, N> for Plain
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        context: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &tracing::Event<'_>,
    ) -> std::fmt::Result {
        if *event.metadata().level() <= tracing::Level::WARN {
            writer.write_str("Warning: ")?;
        }
        context.format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}

/// Runs `command`, decoding at most `max` bytes from one frame.
fn execute(command: Command, max: usize) -> Result<()> {
    match command {
        Command::Convert { from } => convert::run(from),
        Command::Info { file, json, drift } => info::run(&file, json, drift),
        Command::Look(args) => look::run(&args),
        Command::Edges(args) => edges::run(&args),
        Command::Measure(args) => measure::run(&args),
        Command::Verify { file, against } => verify::verify_file(&file, &against, max),
        Command::Merge(args) => merge::run(args),
        Command::Trim(args) => trim::run(args),
        Command::Bundle {
            recording,
            sidecar,
            output,
            agent_notes,
            check,
            ..
        } => {
            let sidecar = sidecar::given_or_beside(&recording, sidecar)?;
            bundle::run(&recording, &sidecar, output.as_deref(), agent_notes, check)
        }
        Command::Annotations { command } => annotate(command),
        Command::Decode(args) => decode::run(args),
        Command::Decoders { name, modules } => {
            decoders::list(&modules, name.as_deref(), &mut std::io::stdout().lock())
        }
        Command::Render(args) => render::run(&args.modules.registry()?, args),
        Command::Export(args) => export::run(args),
        Command::Chart {
            recipe,
            check,
            modules,
        } => chart::run(&modules.registry()?, &recipe, check),
        Command::Repair {
            file,
            output,
            level,
        } => repair::repair_file(&file, &output, level),
        Command::Recut {
            input,
            output,
            block_kib,
            level,
        } => recut::recut_file(
            &input,
            &output,
            WriteOptions::default()
                .with_level(level)
                .with_block_bytes(block_kib as usize * 1024)
                .with_threads(Threads::Pool),
        ),
        Command::Open(args) => open::run(args),
        Command::Viewing(args) => viewing::run(&args),
        Command::Skill(args) => skill::run(&args),
    }
}

/// Runs a command of `tickwave annotations`.
fn annotate(command: AnnotationsCommand) -> Result<()> {
    match command {
        AnnotationsCommand::Check {
            recording,
            sidecar,
            json,
            decode,
            cite,
            full,
            persistence,
            modules,
            ..
        } => {
            let sidecar = sidecar::given_or_beside(&recording, sidecar)?;
            annotations::check_annotations(
                &modules.registry()?,
                &recording,
                &sidecar,
                json,
                decode || full,
                full,
                &cite,
                &persistence,
                &mut std::io::stdout(),
            )
        }
        AnnotationsCommand::Add(args) => notes::add(&args),
        AnnotationsCommand::Change(args) => notes::change(&args),
        AnnotationsCommand::Remove(args) => notes::remove(&args),
    }
}

/// `open --window`'s START..END, each end as the viewers read it, which it is handed on to: they take
/// both, and no note's id. The other commands' is `Window`.
fn parse_window(text: &str) -> std::result::Result<(String, String), String> {
    (escapement_tickwave_view::time::parse_span(text))
        .and_then(|_| text.split_once(".."))
        .map(|(start, end)| (start.trim().to_owned(), end.trim().to_owned()))
        .ok_or_else(|| {
            "expected START..END, both in ticks or both with a unit, such as 0ms..5ms".into()
        })
}

/// `text`, where it reads as a time: the viewer is given it as it is.
fn parse_cursor(text: &str) -> std::result::Result<String, String> {
    (escapement_tickwave_view::time::parse_time(text).map(|_| text.trim().to_owned()))
        .ok_or_else(|| "expected a time, in ticks or with a unit, such as 8.6ms".into())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use clap::CommandFactory;

    use super::*;

    /// The first page of help fits a terminal's 80 columns and a screen's height or so, and has an
    /// example of each command that the command takes.
    #[test]
    fn the_first_page_of_help_is_short_with_an_example_of_each_command() {
        let page = (Cli::command().term_width(80))
            .try_get_matches_from(["tickwave", "--help"])
            .unwrap_err()
            .to_string();
        let long: Vec<&str> = page.lines().filter(|l| l.chars().count() > 80).collect();
        assert!(long.is_empty(), "{long:#?}");
        assert!(page.lines().count() <= 58, "{page}");
        let mut shown: Vec<String> = Vec::new();
        for line in page.lines().filter_map(|l| l.strip_prefix("  tickwave ")) {
            let args = std::iter::once("tickwave").chain(line.split_whitespace());
            if let Err(e) = Cli::try_parse_from(args) {
                panic!("{line}: {e}");
            }
            let command = line.split_whitespace().next().unwrap().to_owned();
            if shown.last() != Some(&command) {
                shown.push(command);
            }
        }
        let commands: Vec<String> = (Cli::command().get_subcommands())
            .map(|c| c.get_name().to_owned())
            .collect();
        assert_eq!(shown, commands);
    }

    /// Every command, argument and option that help shows says what it is.
    #[test]
    fn help_leaves_nothing_unsaid() {
        fn unsaid(command: &clap::Command, path: &str, out: &mut Vec<String>) {
            let path = format!("{path} {}", command.get_name());
            if command.get_about().is_none() {
                out.push(path.clone());
            }
            let shown = command.get_arguments().filter(|a| !a.is_hide_set());
            for arg in shown.filter(|a| a.get_help().is_none()) {
                out.push(format!("{path}: {}", arg.get_id()));
            }
            for command in command.get_subcommands() {
                unsaid(command, &path, out);
            }
        }
        let mut out = Vec::new();
        unsaid(&Cli::command(), "", &mut out);
        assert!(out.is_empty(), "{out:#?}");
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
                    Anchor::Edge {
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
            &["--at", "1"],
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
    fn each_cite_takes_one_citation_so_the_recording_may_follow_it() {
        let parsed = |args: &[&str]| {
            let all = [&["tickwave", "annotations", "check"], args].concat();
            match Cli::try_parse_from(all).map(|c| c.command) {
                Ok(Command::Annotations {
                    command:
                        AnnotationsCommand::Check {
                            recording, cite, ..
                        },
                }) => Some((recording, cite)),
                _ => None,
            }
        };
        let want = |cite: &[&str]| {
            Some((
                PathBuf::from("r.tickwave"),
                cite.iter().map(|c| c.to_string()).collect::<Vec<_>>(),
            ))
        };
        let (one, two) = ("swd/transfer/100", "adi/dp-read/100");
        assert_eq!(parsed(&["--cite", one, "r.tickwave"]), want(&[one]));
        assert_eq!(
            parsed(&["--cite", one, "r.tickwave", "--cite", two]),
            want(&[one, two])
        );
    }

    /// The merge settings a flag gives, or why it's refused.
    fn merge_args(flags: &[&str]) -> Result<MergeArgs, String> {
        let all = [&["tickwave", "merge", "a", "b", "-o", "m"], flags].concat();
        match Cli::try_parse_from(all).map(|c| c.command) {
            Ok(Command::Merge(args)) => Ok(args),
            Ok(_) => unreachable!("a merge"),
            Err(e) => Err(e.to_string()),
        }
    }

    /// A channel's name can hold `=`: what is said of the channel follows the last one. Metadata's
    /// value can hold one, and its key can't.
    #[test]
    fn a_name_ends_at_the_last_equals_sign() {
        let text = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let args = merge_args(&[
            "--channel=1:A=B=NEW",
            "--channel=2:CLK",
            "--offset=A=B=-5ns",
            "--keep=A=B=1ms..2ms",
            "--unit=A=B=V",
            "--meta=url=x?a=b",
        ])
        .unwrap();
        assert_eq!(
            args.channels,
            [
                (1, "A=B".to_owned(), Some("NEW".to_owned())),
                (2, "CLK".to_owned(), None)
            ]
        );
        assert_eq!(args.offsets, [text("A=B", "-5ns")]);
        assert_eq!(
            args.keeps,
            [(
                Some("A=B".to_owned()),
                (Some("1ms".into()), Some("2ms".into()))
            )]
        );
        assert_eq!(args.units, [text("A=B", "V")]);
        assert_eq!(args.meta, [text("url", "x?a=b")]);
        for (from, flag) in [
            ("saleae", "--channel=digital_0=A"),
            ("sigrok", "--channel=A=B=C"),
            ("csv", "--channel=A=B=C"),
        ] {
            let all = ["tickwave", "convert", from, "x", "-o", "y", flag];
            let Ok(Command::Convert { from }) = Cli::try_parse_from(all).map(|c| c.command) else {
                panic!("{flag}")
            };
            let (Source::Saleae { channels, .. }
            | Source::Sigrok { channels, .. }
            | Source::Vcd { channels, .. }
            | Source::Csv { channels, .. }) = from;
            assert!(channels == [text("digital_0", "A")] || channels == [text("A=B", "C")]);
        }
    }

    #[test]
    fn a_kept_span_has_two_dots_and_a_unit_on_both_ends_or_neither() {
        let kept = |span: &str| {
            let flags = ["CLK=", ""].map(|name| format!("--keep={name}{span}"));
            merge_args(&flags.each_ref().map(String::as_str)).map(|a| a.keeps)
        };
        for (span, from, to) in [
            ("1ms..2ms", Some("1ms"), Some("2ms")),
            ("1000..2000", Some("1000"), Some("2000")),
            ("0..5ms", Some("0"), Some("5ms")),
            ("-1us..0", Some("-1us"), Some("0")),
            ("7..", Some("7"), None),
            ("..2ms", None, Some("2ms")),
        ] {
            let want: KeepAll = (from.map(Into::into), to.map(Into::into));
            let named = Some("CLK".to_owned());
            let all = [(named, want.clone()), (None, want)];
            assert_eq!(kept(span).unwrap(), all, "{span}");
        }
        for (span, why) in [
            ("1..2ms", "give both times a unit, or neither"),
            ("1ms..2", "give both times a unit, or neither"),
            ("0ms..5", "give both times a unit, or neither"),
            ("0...5ms", "a span has two dots"),
            ("...5ms", "a span has two dots"),
        ] {
            let err = kept(span).unwrap_err();
            assert!(err.contains(why), "{span}: {err}");
        }
    }

    /// Ticks in an alignment's move, and in a mark nothing says whose: they take a unit there.
    #[test]
    fn a_marks_times_take_a_unit_or_are_0() {
        let aligned = |to: &str| merge_args(&[&format!("--align=2={to}")]).map(|a| a.aligns);
        for taken in ["-1000", "0@0,1ms@1.001ms", "-1us@0,1ms@1ms"] {
            assert_eq!(aligned(taken).unwrap(), [(2, taken.to_owned())]);
        }
        for refused in ["3000@2000,9000@8000", "0@1,1ms@1ms", "1ms@1ms,2ms@2"] {
            let err = aligned(refused).unwrap_err();
            assert!(
                err.contains("a mark's time takes a unit"),
                "{refused}: {err}"
            );
        }
    }

    /// Runs `tickwave` as a user would, with `args`.
    pub(crate) fn cli(args: &[&std::ffi::OsStr]) -> Result<()> {
        let cli = Cli::try_parse_from(
            std::iter::once(std::ffi::OsStr::new("tickwave")).chain(args.iter().copied()),
        )?;
        execute(cli.command, 64 << 20)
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

    mod round_trip;
}
