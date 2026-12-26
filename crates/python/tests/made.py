"""Recordings to read, and what else says about them: the command line, a VCD, a capture's own
files. Nothing here reads a recording through the package."""

import json
import re
import struct
import subprocess
import zipfile
from fractions import Fraction
from pathlib import Path

import numpy as np

ROOT = Path(__file__).parents[3]
TESTDATA = ROOT / "testdata"
FEMTO = {"fs": 1, "ps": 10**3, "ns": 10**6, "us": 10**9, "ms": 10**12, "s": 10**15}


def cargo(*args, errors=False):
    """What it writes, or with `errors` what it writes as errors."""
    done = subprocess.run(["cargo", *map(str, args)], cwd=ROOT, capture_output=True, text=True)
    assert done.returncode == 0, done.stderr
    return done.stderr if errors else done.stdout


def tickwave(*args, errors=False):
    return cargo("run", "-q", "-p", "escapement-tickwave-cli", "--", *args, errors=errors)


def info(path):
    return json.loads(tickwave("info", "--json", path))


def rate(path):
    return Fraction(*info(path)["header"]["timebase"])


def read_vcd(path, ticks_per_second):
    """Each signal's changes as `(tick, value)`, in order."""
    head, body = path.read_text().split("$enddefinitions $end", 1)
    count, unit = re.search(r"\$timescale\s+(\d+)\s*(\w+)", head).groups()
    femto = int(count) * FEMTO[unit]
    names = {m[1]: m[2] for m in re.finditer(r"\$var \w+ \d+ (\S+) (\S+)", head)}
    signals, tick = {name: [] for name in names.values()}, 0
    for change in re.finditer(r"#(\d+)|r(\S+) (\S+)|([01x])(\S+)", body):
        time, real, of_real, bit, of_bit = change.groups()
        if time:
            tick = round(int(time) * femto * ticks_per_second / 10**15)
        else:
            signals[names[of_real or of_bit]].append((tick, real or bit))
    return signals


def write_vcd(path, signals):
    """One wire for each of `signals`, `{name: (first level, ticks of its edges)}`, a tick 1 ns."""
    codes = dict(zip(signals, '!"#$%'))
    lines = ["$timescale 1 ns $end"]
    lines += [f"$var wire 1 {codes[name]} {name} $end" for name in signals]
    lines += ["$enddefinitions $end", "#0"]
    lines += [f"{first}{codes[name]}" for name, (first, _) in signals.items()]
    edges = [
        (int(t), f"{(first + k + 1) % 2}{codes[name]}")
        for name, (first, ticks) in signals.items()
        for k, t in enumerate(ticks)
    ]
    lines += [f"#{t}\n{change}" for t, change in sorted(edges)]
    path.write_text("\n".join(lines) + "\n")


def write_sr(path, name, samples, hertz):
    """A sigrok session of one analog channel, which holds its samples as they are."""
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("version", "2")
        z.writestr(
            "metadata",
            f"[global]\nsigrok version=0.5.2\n\n[device 1]\nsamplerate={hertz} Hz\n"
            f"total analog=1\nanalog1={name}\n",
        )
        z.writestr("analog-1-1-1", np.asarray(samples, "<f4").tobytes())


def write_saleae(path, times, begin=0.0, end=None):
    """A digital channel of a Saleae export, low at first, its edges at `times` in seconds. It is of
    version 0, which records no sample rate."""
    end = times[-1] + 1e-6 if end is None and len(times) else end or 1.0
    head = struct.pack("<8siiIddQ", b"<SALEAE>", 0, 0, 0, begin, end, len(times))
    path.write_bytes(head + np.asarray(times, "<f8").tobytes())


def write_saleae_analog(path, volts, hertz):
    """An analog channel of the same export, which does record its rate."""
    head = struct.pack("<8siidQQQ", b"<SALEAE>", 0, 1, 0.0, hertz, 1, len(volts))
    path.write_bytes(head + np.asarray(volts, "<f4").tobytes())


class Levels:
    """A digital channel's levels as a list of `(tick, "0", "1" or "x")` says, the plain way: a
    list as long as the recording, so only for a short one."""

    def __init__(self, changes, length):
        after = np.full(length, -1, np.int8)
        for tick, value in changes:
            after[tick:] = {"0": 0, "1": 1, "x": -1}[value]
        self.after, self.length = after, length

    def at(self, tick):
        return int(self.after[tick]) if 0 <= tick < self.length else -1

    def before(self, tick):
        return int(self.after[tick - 1]) if 0 < tick <= self.length else -1


def edges_of(changes):
    """The ticks where the level goes up, and where it goes down. Coming from or going to "x" is
    neither."""
    pairs = list(zip(changes, changes[1:]))
    ups = [t for (_, was), (t, now) in pairs if was + now == "01"]
    downs = [t for (_, was), (t, now) in pairs if was + now == "10"]
    return ups, downs


def unknown_of(changes, length):
    """The spans of "x", and what comes before the first change."""
    out = [[0, changes[0][0]]] if changes[0][0] else []
    ends = [t for t, _ in changes[1:]] + [length]
    return out + [[t, end] for (t, value), end in zip(changes, ends) if value == "x" and t < end]
