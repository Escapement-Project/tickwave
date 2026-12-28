# /// script
# requires-python = ">=3.11"
# ///
"""Wall-clock figures for the native viewer, under an Xvfb of its own (README.md beside this).

    uv run crates/viewer/figures/drive.py viewer VIEWER RECORDING OUT [--sidecar TOML]
        [--gestures wheel,arrows,scale,select,cursors] [--name NAME] [--x SHARE] [--measured]
        [--repeats N]
    uv run crates/viewer/figures/drive.py followed DEMO RECORDING OUT [--seconds S]

`viewer` runs tickwave-viewer, built with the `figures` feature, on RECORDING: once it has drawn
and gone quiet, each gesture sends 40 inputs with xdotool, 300 ms apart, and the timing log gives
each input's latency, from just before xdotool runs to the end of the first frame that draws a
change (the window for the wheel and the arrows, a trace's values for the scale), and each frame's
CPU time while the gestures run. `select` and `cursors` time a read of the list A to B, open,
`--repeats` times each: from the end of a Shift-drag across the first row, or from B's
click with A at the plot's other end, to the end of the first frame whose rows no longer wait,
with each frame's CPU time while the read runs. `--measured` opens the list and has it read before
the other gestures; B's click leaves the plot the keys, so the wheel and the arrows then press
nothing.

`followed` runs the egui demo's `--replay` on RECORDING, writing it again at its own pace with the
window following, frames held to 60 a second, for S seconds (30 by default), and gives each frame's
CPU time and how long each batch of new data took to reach the screen: from the batch's write to
the end of the first frame whose answer reaches its last sample. The first 5 s are left out.

Times are CLOCK_MONOTONIC's. OUT gets the logs and a summary, summary.json.
"""

import argparse
import json
import os
import pathlib
import shutil
import subprocess
import sys
import time

WIDTH, HEIGHT = 1440, 900
# A notch of the wheel with Ctrl held, which zooms time in a tree from before the plain wheel did,
# and still does.
ZOOM = ("keydown", "ctrl", "click")
GAP = 0.3
INPUTS = 40
# The share of the plot a stretch goes to: Xvfb's pointer may go no further than 1,280 pixels.
FAR = 0.9
GESTURES = ("wheel", "arrows", "scale", "select", "cursors")
# How long the viewer's window has to appear.
WINDOW_S = 30


def free_display() -> int:
    for n in range(90, 400):
        if not os.path.exists(f"/tmp/.X11-unix/X{n}") and not os.path.exists(f"/tmp/.X{n}-lock"):
            return n
    sys.exit("no free display number")


class Xvfb:
    """An Xvfb of our own, stopped by its PID."""

    def __enter__(self):
        self.n = free_display()
        self.proc = subprocess.Popen(
            ["Xvfb", f":{self.n}", "-screen", "0", f"{WIDTH}x{HEIGHT}x24", "-nolisten", "tcp"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        for _ in range(100):
            if os.path.exists(f"/tmp/.X11-unix/X{self.n}"):
                break
            time.sleep(0.05)
        else:
            self.proc.kill()
            sys.exit("Xvfb didn't start")
        return self

    def env(self, out: pathlib.Path) -> dict:
        env = {k: v for k, v in os.environ.items() if k != "WAYLAND_DISPLAY"}
        env.update(
            DISPLAY=f":{self.n}",
            WINIT_UNIX_BACKEND="x11",
            WGPU_BACKEND="gl",
            LIBGL_ALWAYS_SOFTWARE="1",
            XDG_CONFIG_HOME=str(out / "config"),
        )
        return env

    def __exit__(self, *_):
        self.proc.terminate()
        self.proc.wait(timeout=10)


def xdo(env, *args) -> str:
    return subprocess.run(
        ["xdotool", *map(str, args)], env=env, check=True, capture_output=True, text=True
    ).stdout


def quantiles(values) -> dict:
    v = sorted(values)
    if not v:
        return {"n": 0}

    def p(q):
        return v[min(len(v) - 1, int(round(q * (len(v) - 1))))]

    return {"n": len(v), "p50": p(0.5), "p95": p(0.95), "max": v[-1]}


# The viewer ----------------------------------------------------------------------------------


def frames(log: pathlib.Path) -> list[dict]:
    out = []
    for line in log.read_text().splitlines():
        head, _, rest = line.partition(" ; ")
        layout, _, read = rest.partition(" ; ")
        began, ended, cpu, *drawn = head.split(" ")
        window = drawn[0] if drawn else ""
        # With the list A to B open: its rows waiting for a read, and its rows.
        waiting, lines = map(int, read.split(" ")) if read else (0, 0)
        out.append(
            {
                "began": int(began),
                "ended": int(ended),
                "cpu": int(cpu),
                "window": window,
                "ys": " ".join(drawn[1:]),
                "layout": layout.split(" ") if layout else [],
                "waiting": waiting,
                "lines": lines,
            }
        )
    return out


def exited(app: subprocess.Popen, stderr: pathlib.Path, waiting: str):
    """Stops the run where the viewer has exited while it waited for `waiting`."""
    if app.poll() is not None:
        sys.exit(f"the viewer exited ({app.returncode}) before {waiting}: see {stderr}")


def window_of(env, app: subprocess.Popen, stderr: pathlib.Path) -> str:
    """The viewer's window, once it shows, within `WINDOW_S`."""
    deadline = time.monotonic() + WINDOW_S
    while time.monotonic() < deadline:
        exited(app, stderr, "its window appeared")
        # Without --sync, which waits for a window however long it takes.
        found = subprocess.run(
            ["xdotool", "search", "--onlyvisible", "--name", "tickwave"],
            env=env,
            check=False,
            capture_output=True,
            text=True,
        ).stdout.split()
        if found:
            return found[0]
        time.sleep(0.2)
    sys.exit(f"no window named tickwave appeared within {WINDOW_S} s: see {stderr}")


def quiet(
    log: pathlib.Path,
    for_s: float,
    within_s: float,
    app: subprocess.Popen,
    stderr: pathlib.Path,
    settle_s: float = 10.0,
) -> list[dict]:
    """The frames once the log has gained no frame for `for_s`, the graph drawn; or, where a
    decode view keeps drawing, once the graph has been drawn for `settle_s`."""
    deadline = time.monotonic() + within_s
    last, since, drawn = -1, time.monotonic(), None
    while time.monotonic() < deadline:
        exited(app, stderr, "it drew and went quiet")
        f = frames(log) if log.exists() else []
        if f and f[-1]["layout"] and drawn is None:
            drawn = time.monotonic()
        if len(f) != last:
            last, since = len(f), time.monotonic()
        elif f and f[-1]["layout"] and time.monotonic() - since >= for_s:
            return f
        if drawn is not None and time.monotonic() - drawn >= settle_s:
            return f
        time.sleep(0.1)
    sys.exit(f"{log}: never drew")


def latencies(f: list[dict], inputs: list[tuple[int, str]], key: str) -> tuple[list[float], int]:
    """Each input's latency in ms, to the end of the first frame after it that changes `key`;
    and how many inputs no frame showed within a second."""
    out, missed = [], 0
    for sent, _ in inputs:
        shown = None
        for i in range(1, len(f) - 1):
            if f[i]["began"] <= sent:
                continue
            if f[i]["began"] > sent + 1_000_000_000:
                break
            if f[i][key] != f[i - 1][key]:
                shown = i
                break
        if shown is None or f[shown + 1]["cpu"] < 0:
            missed += 1
            continue
        end = f[shown]["began"] + f[shown + 1]["cpu"] * 1000
        out.append((end - sent) / 1e6)
    return out, missed


def read_done(
    log: pathlib.Path,
    sent: int,
    within_s: float,
    alive,
    pending: bool = False,
) -> tuple[list[dict], int | None]:
    """The frames, and the index of the first frame after `sent` whose list's rows no longer wait,
    after one that did; None where none did within `within_s`. With `pending`, rows waiting in
    the last frame before `sent` count as ones that did, and where none waited then or in the
    second after it, the rows shown having been read before `sent`, the index is -1. `alive`
    stops the run where the viewer has exited."""
    deadline = time.monotonic() + within_s
    while time.monotonic() < deadline:
        alive("the list's read")
        f = frames(log)
        before = [fr for fr in f if fr["began"] <= sent]
        waited = pending and bool(before) and before[-1]["waiting"] > 0
        for i, fr in enumerate(f):
            if fr["began"] <= sent:
                continue
            if fr["waiting"] > 0:
                waited = True
            elif waited and i + 1 < len(f):
                return f, i
        late = time.monotonic_ns() > sent + 1_000_000_000
        if pending and not waited and late and f and f[-1]["lines"] > 0:
            return f, -1
        time.sleep(0.05)
    return frames(log), None


def drag_select(env, y: int, a: int, b: int) -> int:
    """A Shift-drag at height `y` on the plot from x `a` to `b`, which sets A and B there; the time
    just before its release."""
    xdo(env, "mousemove", a, y)
    time.sleep(GAP)
    xdo(env, "keydown", "shift")
    xdo(env, "mousedown", 1)
    for k in range(1, 11):
        xdo(env, "mousemove", a + (b - a) * k // 10, y)
        time.sleep(0.03)
    sent = time.monotonic_ns()
    xdo(env, "mouseup", 1)
    xdo(env, "keyup", "shift")
    return sent


def vm_hwm_kib(pid: int) -> int | None:
    for line in pathlib.Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("VmHWM:"):
            return int(line.split()[1])
    return None


def viewer(args):
    # The settings' folder is in it, and one that isn't absolute is passed over.
    out = pathlib.Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    log = out / f"{args.name}.frames"
    gestures = args.gestures.split(",")
    # The viewer would open the recording as the last run left it, its list open.
    shutil.rmtree(out / "config", ignore_errors=True)
    summary = {"recording": args.recording, "scaling_max_freq": max_freq()}
    with Xvfb() as x:
        env = x.env(out)
        env["TICKWAVE_FIGURES"] = str(log)
        # Of its own: a window open on this machine would take the recording.
        cmd = [args.viewer, "--new-window", args.recording]
        if args.sidecar:
            cmd += ["--sidecar", args.sidecar]
        stderr = out / f"{args.name}.stderr"
        app = subprocess.Popen(cmd, env=env, stdout=subprocess.DEVNULL, stderr=open(stderr, "w"))
        try:
            wid = window_of(env, app, stderr)
            xdo(env, "windowmove", wid, 0, 0)
            xdo(env, "windowsize", wid, WIDTH, HEIGHT)
            xdo(env, "windowfocus", "--sync", wid)
            f = quiet(log, 2.0, 120, app, stderr)

            def alive(waiting: str):
                exited(app, stderr, waiting)

            layout = f[-1]["layout"]
            x0, x1, top, foot = map(float, layout[:4])
            point = (int(x0 + (x1 - x0) * args.x), int(top + min(60, (foot - top) / 3)))
            # The first row's scale, in the names column: a tree from before the graph gave its
            # scales says nowhere where they lie, so the same point serves both.
            scale = (int(x0 - 30), int(top + 40))
            # In the first row.
            row_y = int(top + min(14, (foot - top) / 4))

            def across(share: float) -> int:
                return int(x0 + (x1 - x0) * share)

            summary["layout"] = layout
            results = {}
            if args.measured or {"select", "cursors"} & set(gestures):
                # The list opens with a cursor placed, and stays open while there is one.
                drag_select(env, row_y, across(0.2), across(0.8))
                time.sleep(GAP)
                xdo(env, "key", "m")
                time.sleep(1.0)
            if args.measured:
                for share in (0.3, 0.7):
                    xdo(env, "mousemove", across(share), row_y)
                    xdo(env, "click", 1)
                    time.sleep(GAP)
                _, done = read_done(log, time.monotonic_ns() - 5_000_000_000, 120, alive)
                summary["measured_read"] = done is not None
                time.sleep(1.0)
            for g in gestures:
                if g in ("select", "cursors"):
                    reads, cpu, unread, before = [], [], 0, 0
                    for k in range(args.repeats):
                        if g == "select":
                            # Of the last stretch again, nothing would be read.
                            sent = drag_select(env, row_y, across(0.01), across(FAR - 0.01 * k))
                        else:
                            xdo(env, "mousemove", across(0.01), row_y)
                            xdo(env, "click", 1)
                            read_done(log, time.monotonic_ns() - 500_000_000, 120, alive)
                            time.sleep(1.0)
                            xdo(env, "mousemove", across(FAR), row_y)
                            sent = time.monotonic_ns()
                            xdo(env, "click", 1)
                        # A drag's moves read each span they select, so the last one may be read,
                        # or still waiting, when the button comes up.
                        f, done = read_done(log, sent, 120, alive, pending=g == "select")
                        if done is None:
                            unread += 1
                            continue
                        if done == -1:
                            before += 1
                            time.sleep(1.0)
                            continue
                        reads.append((f[done]["began"] + f[done + 1]["cpu"] * 1000 - sent) / 1e6)
                        cpu += [
                            fr["cpu"] / 1000
                            for fr in f[: done + 1]
                            if fr["began"] > sent and fr["cpu"] >= 0
                        ]
                        time.sleep(1.0)
                    results[g] = {
                        "read_ms": quantiles(reads),
                        "reads": reads,
                        "unread": unread,
                        "read_before_release": before,
                        "frame_cpu_ms": quantiles(cpu),
                    }
                    print(args.name, g, json.dumps(results[g]), flush=True)
                    continue
                xdo(env, "mousemove", *point)
                time.sleep(GAP)
                # A press gives the plot the keys; three notches in leave the arrows room to move
                # in a short recording. With the panel's lines read, B's click has given them, and
                # a press would move A.
                if g in ("wheel", "arrows") and not args.measured:
                    xdo(env, "click", 1)
                    time.sleep(1.0)
                if g == "arrows":
                    for _ in range(3):
                        xdo(env, *ZOOM, 4, "keyup", "ctrl")
                        time.sleep(GAP)
                    time.sleep(1.0)
                inputs = []
                if g == "wheel":
                    for k in range(INPUTS):
                        sent = time.monotonic_ns()
                        xdo(env, *ZOOM, 4 if k % 2 == 0 else 5, "keyup", "ctrl")
                        inputs.append((sent, g))
                        time.sleep(GAP)
                    key = "window"
                elif g == "arrows":
                    for k in range(INPUTS):
                        sent = time.monotonic_ns()
                        xdo(env, "key", "Right" if k % 2 == 0 else "Left")
                        inputs.append((sent, g))
                        time.sleep(GAP)
                    key = "window"
                elif g == "scale":
                    at = scale
                    xdo(env, "mousemove", *at)
                    time.sleep(GAP)
                    xdo(env, "mousedown", 1)
                    # Past egui's drag threshold, then each move timed.
                    xdo(env, "mousemove", at[0], at[1] + 10)
                    time.sleep(GAP)
                    for k in range(INPUTS):
                        sent = time.monotonic_ns()
                        xdo(env, "mousemove", at[0], at[1] + 10 + (3 if k % 2 == 0 else -3))
                        inputs.append((sent, g))
                        time.sleep(GAP)
                    xdo(env, "mouseup", 1)
                    key = "ys"
                time.sleep(1.0)
                alive(f"the {g} gesture's figures")
                f = frames(log)
                lat, missed = latencies(f, inputs, key)
                first, last = inputs[0][0], inputs[-1][0] + 1_000_000_000
                cpu = [
                    fr["cpu"] / 1000 for fr in f if first <= fr["began"] <= last and fr["cpu"] >= 0
                ]
                results[g] = {
                    "latency_ms": quantiles(lat),
                    "missed": missed,
                    "frame_cpu_ms": quantiles(cpu),
                }
                print(args.name, g, json.dumps(results[g]), flush=True)
            summary["gestures"] = results
            summary["vm_hwm_kib"] = vm_hwm_kib(app.pid)
        finally:
            app.terminate()
            app.wait(timeout=20)
    (out / f"{args.name}.json").write_text(json.dumps(summary, indent=1))


def max_freq() -> list[int]:
    paths = pathlib.Path("/sys/devices/system/cpu").glob("cpu*/cpufreq/scaling_max_freq")
    return sorted({int(p.read_text()) for p in paths})


# The followed window -------------------------------------------------------------------------


def followed(args):
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    log = out / f"{args.name}.frames"
    summary = {"recording": args.recording, "scaling_max_freq": max_freq(), "seconds": args.seconds}
    with Xvfb() as x:
        env = x.env(out)
        cmd = [
            args.demo,
            "--replay",
            args.recording,
            "--figures",
            str(log),
            "--pace",
            "--quit-after",
            str(args.seconds + 2),
        ]
        subprocess.run(
            cmd,
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=open(out / f"{args.name}.stderr", "w"),
            timeout=args.seconds + 120,
        )
    rows = [list(map(int, line.split())) for line in log.read_text().splitlines()]
    batches = [
        list(map(int, line.split()))
        for line in log.with_suffix(".batches").read_text().splitlines()
    ]
    skip = 5_000_000
    cpu = [r[2] / 1000 for r in rows if r[0] >= skip and r[2] >= 0]
    lat, missed = [], 0
    for at, end in batches:
        if at < skip:
            continue
        shown = next(
            (i for i in range(len(rows) - 1) if rows[i][0] >= at and rows[i][3] >= end), None
        )
        if shown is None or rows[shown + 1][2] < 0:
            missed += 1
            continue
        lat.append((rows[shown][0] + rows[shown + 1][2] - at) / 1000)
    summary["frame_cpu_ms"] = quantiles(cpu)
    summary["new_data_to_screen_ms"] = quantiles(lat)
    summary["batches_unseen"] = missed
    summary["frames"] = len(rows)
    print(args.name, json.dumps(summary), flush=True)
    (out / f"{args.name}.json").write_text(json.dumps(summary, indent=1))


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(required=True)
    v = sub.add_parser("viewer")
    v.add_argument("viewer")
    v.add_argument("recording")
    v.add_argument("out")
    v.add_argument("--sidecar")
    v.add_argument(
        "--gestures", default="wheel,arrows,scale", help=f"of {', '.join(GESTURES)}, by commas"
    )
    v.add_argument("--measured", action="store_true", help="open the list A to B first")
    v.add_argument("--repeats", type=int, default=5, help="reads for select and cursors")
    v.add_argument("--name", default="run")
    v.add_argument(
        "--x", type=float, default=0.4, help="where across the plot the wheel and clicks go"
    )
    v.set_defaults(run=viewer)
    f = sub.add_parser("followed")
    f.add_argument("demo")
    f.add_argument("recording")
    f.add_argument("out")
    f.add_argument("--seconds", type=int, default=30)
    f.add_argument("--name", default="followed")
    f.set_defaults(run=followed)
    args = p.parse_args()
    if args.run is viewer:
        unknown = [g for g in args.gestures.split(",") if g not in GESTURES]
        if unknown:
            p.error(f"no gesture {', '.join(unknown)}: the gestures are {', '.join(GESTURES)}")
    args.run(args)


if __name__ == "__main__":
    main()
