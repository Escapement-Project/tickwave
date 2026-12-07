# Wall-clock figures for the native viewer

`drive.py` runs the viewer, and the egui demo for a followed window, under an Xvfb of its own, sends
inputs with xdotool, and reads each frame's timing from the program's log. It never touches the
desktop's display: it unsets `WAYLAND_DISPLAY`, points `DISPLAY` at its own server, renders through
software GL, and stops the server by its PID.

## What it measures

- **Frame CPU time:** eframe's own measure of each frame, from its start to the end of its paint,
  the wait for vsync left out. The demo's `--pace` holds frames to 60 a second, and its wait is
  taken out of the figure.
- **Input to paint:** from just before xdotool sends an input to the end of the first frame that
  draws its effect. A frame's end is its start plus its CPU time. The wheel and the arrows change
  the window drawn; a scale's drag changes the trace's values drawn. An eased step draws its first
  change in the frame after the one that takes it.
- **New data to the screen, following a recording:** from a batch of samples written to the end of
  the first frame whose answer reaches the batch's last sample.
- **A read of the Measurements panel:** from the end of a selection's drag, or from B's click, to
  the end of the first frame whose lines no longer wait for it, with each frame's CPU time while
  the read runs. The viewer's log says, each frame, how many of the panel's lines wait and how
  many it shows. A finished recording brings no new data while a read runs.
- **Peak memory:** the viewer's VmHWM once the gestures are done.

The times are CLOCK_MONOTONIC's, the same clock in the driver and the programs.

## Running

Build the viewer with the `figures` feature, and the demo, then run the driver. You need Xvfb and
xdotool.

    cargo build --release -p escapement-tickwave-viewer --features figures
    cargo build --release -p escapement-tickwave-egui --features decode,face --example demo
    uv run crates/viewer/figures/drive.py viewer target/release/tickwave-viewer \
        web/fixtures/energy.tickwave OUT --name energy
    uv run crates/viewer/figures/drive.py viewer target/release/tickwave-viewer \
        web/fixtures/identify-swd.tickwave OUT --name identify-swd --gestures wheel,arrows
    uv run crates/viewer/figures/drive.py followed target/release/examples/demo \
        RECORDING.tickwave OUT

`viewer` waits until the viewer has drawn and gone quiet, so a recording's decoders have finished
first, or, where a decode keeps it drawing, until it has drawn for 10 s. Each gesture sends 40
inputs, 300 ms apart:

- **Wheel:** a notch in, then out, with Ctrl held, which zooms time in older trees too, so a run
  can compare them.
- **Arrows:** → then ←, after three notches in, so a short recording leaves the window room to move.
- **Scale:** a drag on the first row's scale, 40 points under the graph's top, 3 points down then
  up.
- **Select:** a Shift-drag across the first row over the whole plot, the Measurements panel open,
  five times (`--repeats`), Escape clearing the last. A drag reads each span it selects on the way,
  so the last may be read before the release: such a read counts in `read_before_release`, not in
  the times.
- **Cursors:** a click on the first row at the plot's left end for A, then, once its read is in,
  one at its right end for B, timed from B's click; five times, Escape clearing the last.

`--measured` opens the panel and reads a selection, A and B before the other gestures. B's click
leaves the plot the keys, so the wheel and the arrows then press nothing, and A stays where it was.

Without it, a click on the plot comes before the wheel and the arrows. `--x` says where across
the plot the wheel and the clicks go, 0.4 by default. `--annotations` opens a sidecar, one with
`[[decode]]` tables to decode the recording. `followed` writes the recording again at its own pace
for 30 s (`--seconds`) and leaves the first 5 s out.

Each run writes its frame log, the program's standard error and a summary, `NAME.json`, into OUT.
Quantiles are the nearest rank.
