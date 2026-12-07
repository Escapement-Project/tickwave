# /// script
# requires-python = ">=3.11"
# ///
"""Wall-clock figures for the native viewer, under an Xvfb of its own (README.md beside this).

    uv run crates/viewer/figures/drive.py viewer VIEWER RECORDING OUT [--annotations TOML]
        [--gestures wheel,arrows,scale] [--name NAME] [--x SHARE]
    uv run crates/viewer/figures/drive.py followed DEMO RECORDING OUT [--seconds S]

`viewer` runs tickwave-viewer, built with the `figures` feature, on RECORDING: once it has drawn
and gone quiet, each gesture sends 40 inputs with xdotool, 300 ms apart, and the timing log gives
each input's latency, from just before xdotool runs to the end of the first frame that draws a
change (the window for the wheel and the arrows, a trace's values for the scale), and each frame's
CPU time while the gestures run.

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
import subprocess
import sys
import time

WIDTH, HEIGHT = 1440, 900
# A notch of the wheel with Ctrl held, which zooms time in a tree from before the plain wheel did,
# and still does.
ZOOM = ("keydown", "ctrl", "click")
GAP = 0.3
INPUTS = 40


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
        head, _, layout = line.partition(" ; ")
        began, ended, cpu, *drawn = head.split(" ")
        window = drawn[0] if drawn else ""
        out.append(
            {
                "began": int(began),
                "ended": int(ended),
                "cpu": int(cpu),
                "window": window,
                "ys": " ".join(drawn[1:]),
                "layout": layout.split(" ") if layout else [],
            }
        )
    return out


def quiet(log: pathlib.Path, for_s: float, within_s: float, settle_s: float = 10.0) -> list[dict]:
    """The frames once the log has gained no frame for `for_s`, the graph drawn; or, where a
    decode view keeps drawing, once the graph has been drawn for `settle_s`."""
    deadline = time.monotonic() + within_s
    last, since, drawn = -1, time.monotonic(), None
    while time.monotonic() < deadline:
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


def viewer(args):
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    log = out / f"{args.name}.frames"
    gestures = args.gestures.split(",")
    summary = {"recording": args.recording, "scaling_max_freq": max_freq()}
    with Xvfb() as x:
        env = x.env(out)
        env["TICKWAVE_FIGURES"] = str(log)
        cmd = [args.viewer, args.recording]
        if args.annotations:
            cmd += ["--annotations", args.annotations]
        app = subprocess.Popen(
            cmd, env=env, stdout=subprocess.DEVNULL, stderr=open(out / f"{args.name}.stderr", "w")
        )
        try:
            wid = xdo(env, "search", "--sync", "--onlyvisible", "--name", "tickwave").split()[0]
            xdo(env, "windowmove", wid, 0, 0)
            xdo(env, "windowsize", wid, WIDTH, HEIGHT)
            xdo(env, "windowfocus", "--sync", wid)
            f = quiet(log, 2.0, 120)
            layout = f[-1]["layout"]
            x0, x1, top, foot = map(float, layout[:4])
            point = (int(x0 + (x1 - x0) * args.x), int(top + min(60, (foot - top) / 3)))
            # The first row's scale, in the names column: a tree from before the graph gave its
            # scales says nowhere where they lie, so the same point serves both.
            scale = (int(x0 - 30), int(top + 40))
            summary["layout"] = layout
            results = {}
            for g in gestures:
                xdo(env, "mousemove", *point)
                time.sleep(GAP)
                # A press gives the plot the keys; three notches in leave the arrows room to move
                # in a short recording.
                if g in ("wheel", "arrows"):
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
    v.add_argument("--annotations")
    v.add_argument("--gestures", default="wheel,arrows,scale")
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
    args.run(args)


if __name__ == "__main__":
    main()
