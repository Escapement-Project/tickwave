# escapement-tickwave-bench

These are instruction-count benches for the writer, repair and re-cutting, the view, decoding, the
native renderer's frames, `tickwave render`'s drawing, what a recording holds, and reading zips and
sigrok files, run under Callgrind by [gungraun](https://github.com/gungraun/gungraun). Each bench
covers one pattern that has cost a round of measurement on full-size captures:

- the per-item path;
- a block whose edge step shrinks late;
- a flush after a long idle span;
- a snapshot with marker lines pending, taken as an update or made live;
- one compression slice of each kind of data;
- repair of a cut file;
- warm and cold queries;
- statistics that sum each sample;
- markers by range, and a lane's page of notes over 36,000 generated markers and over a flood of
  20,000 narrow hand-written spans, from the parts a window meets or with every marker read;
- edges read back block by block: from one line changing at irregular times, from eight such lines
  and from one of them, from a clock and from SWD;
- a decoder's input merged from a running clock's channels, and from eight lines that often change
  at one tick;
- a UART over 4,000 bytes of text, some back to back and some spaced, at a given rate and with the
  rate measured, and over 2,000 single bytes far apart, read as a viewer reads;
- SPI over 4,800 bytes at 10 MHz, with a select and without, with the mode measured and given, and
  over 4,200 bytes of a flash's, most of them on four lines, alone and with the flash's commands
  read from them;
- I2C over 4,400 bytes at 400 kHz and 1 MHz, with short pulses passed over and with none, and with
  one to pass over at each clock;
- a whole decode of a recording in memory, its blocks read and its edges merged: SWD, JTAG and a
  UART, SWD and JTAG with what stacks on them;
- the same 4,000 bytes read by a small UART on the decoder contract alone, with no host behind it;
- the rows of summary kinds a crowded track draws among 100,000 summaries;
- a frame of egui's graph, a decode's tracks and the paint of who drives each wire included, that
  paint also in the host's colour for each driver, zoomed out and in;
- the same frame with AccessKit on, so each row's height handle and value scale gives its node;
  three traces, each on its own scale, with the pointer resting on one; and the traces and lanes
  interleaved, some with heights set;
- a frame of an article, at rest and in a pan, beside the same rows and card in a graph and a shelf of a
  host's own, and under a line that links to the item on the card and a figure of it;
- a frame of three analog traces with samples in every one of 3,840 pixels, and the triangles egui
  makes of its shapes, as recorded and with one trace painted in two roles;
- the probe's reading with the pointer resting or moved;
- a frame of the graph over a second that holds 1,000 of a recording's 36,000 markers, its lane of
  notes crowded, and over all of them;
- a window drawn as `tickwave render` draws it: every edge of a short one, a wide one's columns
  from an overview's buckets or from each of a million edges, analog rows and an overlaid one over
  a second, and a decode's tracks over one SWD read and over 4,000; and the SVG and PNG writers
  apart from the reading;
- a span's periods: a counter's two passes over a clock's edges and over many distinct periods, and
  a span over many blocks, its blocks held for the second pass where they are few enough, and read
  again where they aren't;
- the files of a zip unzipped, and a sigrok `.sr`, itself a zip, read;
- a synthetic `.sr` of a few MiB, with six lines and two analog channels, read, and read with
  every channel drained;
- a file of 10,000 markers cut at 60 %, repaired and re-cut through the import crate as `tickwave
  repair` and `tickwave recut` do, from a file to a copy;
- a merge of two recordings as `tickwave merge` makes one: two lines of 1.5 million edges as they
  are and each placed by an edge anchor, two clocks as they are and with their shared channels
  overlaid, and an edge anchor's search alone, far into a line and near its start;
- a sidecar's 64 persistence views read, from TOML and from JSON; and a persistence view's fold of a
  jittered clock and an analog channel ringing at its edges around 10,000 of its rises, cold and
  warm; each alone, the clock's level lines across many columns, the channel's line through its
  samples and its samples many to a column; and the decode worker's image of the fold;
- the edges of an analog channel's 1 M noisy samples, at one level and between two;
- the digital trace two levels give of an analog channel of 10 M samples over 1,600 columns, as one
  of them is dragged, and its edges counted;
- what a recording holds, told in statements: over a short SWD session, over a jittered clock's
  million edges with a pass that only reads them beside it, and over a clock with an analog channel.

Once they're built, all of them run in about seven minutes. From run to run a count moves by up to
0.2 % in egui's frames and 0.1 % in repair, and by a few hundredths of a percent or less in the
rest, so a change of a percent shows in every one. Confirm a change on full-size captures before you
trust it: counts don't model the page cache, the other threads or the 2 ms bound on a writer's call.

## Running

You need Valgrind, and `gungraun-runner` at the version in `Cargo.lock`
(`cargo install gungraun-runner --version <it>`).

    cargo bench -p escapement-tickwave-bench --target x86_64-unknown-linux-musl

They are built static against musl (`rustup target add x86_64-unknown-linux-musl`, and `musl-gcc`
for zstd's C code), so no system library runs under Valgrind. A dynamic loader built with AVX-512,
as some distributions build glibc, stops Valgrind at its first instruction. Don't build them with
`-C target-cpu=native` either, or incrementally: `CARGO_INCREMENTAL=0` overrides a cargo config's
`build.incremental`, whose different split of the code moved the render bench's counts by up to a
quarter. musl's allocator counts differently from glibc's, so compare counts with counts from this
target only.

Each run compares with the last. To keep a reference across several changes:

    cargo bench -p escapement-tickwave-bench --target x86_64-unknown-linux-musl --bench '*' -- --save-baseline=before
    cargo bench -p escapement-tickwave-bench --target x86_64-unknown-linux-musl --bench '*' -- --baseline=before

`--bench '*'` runs the benches alone. Without it the crate's library tests run first, and their
harness refuses the options. A baseline's name takes letters, digits and `_`.

A filter runs some benches only: `-- '*statistics*'`.

## What it writes

The recordings are written once into `target/tmp/` by `src/lib.rs`, the first time a bench needs
one (under Valgrind, so that first run takes a few seconds more); delete them to write them again.
Each bench's Callgrind output and a flamegraph of it are under `target/gungraun/`; open the output
with `callgrind_annotate` or KCachegrind to see where the instructions went.

View's `synth` example and egui's demo write the bench crate's layout through the same functions
(`declaration`, `edges`, `codes` and `marker`), so a change to them changes those recordings too.

## Examples

`edge_blocks` says how recordings store their digital edges, channel by channel: blocks, edges, bits
per edge, the commonest steps, and the share of blocks and of edges whose every interval takes one
byte. Run it on the captures a change to the edge decoder is meant for:

    cargo run --release -p escapement-tickwave-bench --example edge_blocks -- REC...

`seek_budget` times how soon a decode view's exact windows are ready, for each checkpoint budget
the host keeps: SWD alone, SWD with ADIv5 and MEM-AP, or cJTAG with JTAG. It times the forward pass,
windows at six places after it, and a window asked for ahead of it. The times are wall-clock, so run
it on a quiet machine and on one core. `gen` writes two recordings to run it on, 60,000 SWD
transfers and 20,000 cJTAG scans:

    cargo run --release -p escapement-tickwave-bench --example seek_budget -- gen DIR
    taskset -c 2 target/release/examples/seek_budget stack DIR/swd.tickwave reference

The comment at the top of each example says what each line it prints means.
