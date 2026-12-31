import subprocess
import sys
import textwrap

import made
import numpy as np
import pytest

import tickwave

pytestmark = pytest.mark.skipif(
    "sys.platform == 'win32'", reason="Windows can't send itself a Ctrl-C"
)

# Prints how long each kind of interrupt took to end `work`, which would run on for seconds.
SCRIPT = """
    import collections, os, signal, sys, threading, time
    import tickwave

    # Imported in the middle of a read, a Ctrl-C there would be lost or a panic.
    assert "numpy" in sys.modules

    def interrupted(by, work):
        sent = []
        def send():
            sent.append(time.perf_counter())
            os.kill(os.getpid(), signal.SIGINT)
        threading.Timer(0.2, send).start()
        try:
            work()
        except by:
            return time.perf_counter() - sent[0]

    # A busy disk can hold up one write for half a second. Work that doesn't look is late each time.
    def soonest(by, work):
        return min(interrupted(by, work) for _ in range(3))

    class Stop(Exception):
        pass
    def stop(*_):
        raise Stop

    def both(work):
        # A shell's background job has it ignored, and Python leaves it so.
        signal.signal(signal.SIGINT, signal.default_int_handler)
        took = soonest(KeyboardInterrupt, work)
        signal.signal(signal.SIGINT, stop)
        print(max(took, soonest(Stop, work)))
"""


def run(script, *args):
    done = subprocess.run(
        [sys.executable, "-c", textwrap.dedent(SCRIPT) + textwrap.dedent(script), *map(str, args)],
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert done.returncode == 0, done.stderr
    took, *rest = done.stdout.split()
    # Some 50 ms here.
    assert float(took) < 0.5
    return rest


def test_ctrl_c_stops_a_read(example):
    """A Ctrl-C in the middle of a read, then a handler of the script's own that raises, and a read
    after both. `deque` runs its reads with no step of Python's between them, where Python would see
    the signal by itself."""
    script = """
        rec = tickwave.open(sys.argv[1])
        both(lambda: collections.deque(map(rec.edges, ["D"] * 100), maxlen=0))
        print(len(rec.edges("Q").ticks))
    """
    assert run(script, example("burst") / "burst.tickwave") == ["359"]


def test_ctrl_c_stops_a_decode(example):
    script = """
        rec = tickwave.open(sys.argv[1])
        both(lambda: rec.items("mosi", recipe=["spi:sck=D,mosi=Q"] * 4))
        print(len(rec.edges("Q").ticks))
    """
    assert run(script, example("burst") / "burst.tickwave") == ["359"]


@pytest.mark.parametrize("kind", ["sigrok", "saleae", "vcd"])
def test_ctrl_c_stops_a_conversion_and_leaves_nothing(tmp_path, kind):
    noise = np.random.default_rng(1)
    if kind == "sigrok":
        source = tmp_path / "in.sr"
        made.write_sr(source, "V", noise.normal(size=20_000_000), 1_000_000)
    elif kind == "vcd":
        source = tmp_path / "in.vcd"
        ticks = np.cumsum(noise.integers(1, 1000, 4_000_000))
        made.write_vcd(source, {"CLK": (0, ticks)})
    else:
        source = tmp_path / "in"
        source.mkdir()
        times = np.cumsum(noise.integers(3, 400, 20_000_000)) / 50e6
        made.write_saleae(source / "digital_0.bin", times)
    (tmp_path / "out").mkdir()
    script = """
        both(lambda: tickwave.convert(sys.argv[1], sys.argv[2] + "/a.tickwave"))
        print(*os.listdir(sys.argv[2]))
    """
    assert run(script, source, tmp_path / "out") == []


@pytest.mark.parametrize("make", ["many.trim(to, 1)", "tickwave.merge([rec] * 50, to)"])
def test_ctrl_c_stops_a_trim_and_a_merge_and_leaves_nothing(example, tmp_path, make):
    """Of as many channels as take seconds to read."""
    rec = tickwave.open(example("burst") / "burst.tickwave")
    tickwave.merge([rec] * 20, tmp_path / "many.tickwave")
    (tmp_path / "out").mkdir()
    script = f"""
        rec, many = map(tickwave.open, sys.argv[1:3])
        to = sys.argv[3] + "/a.tickwave"
        both(lambda: {make})
        print(*os.listdir(sys.argv[3]))
    """
    assert run(script, rec.path, tmp_path / "many.tickwave", tmp_path / "out") == []


def test_ctrl_c_as_a_conversion_ends_leaves_nothing_either(tmp_path):
    """The second conversion is over before a read or a pass looks again."""
    for name in ("in", "first", "out"):
        (tmp_path / name).mkdir()
    times = np.cumsum(np.random.default_rng(1).integers(3, 400, 20_000)) / 50e6
    made.write_saleae(tmp_path / "in/digital_0.bin", times)
    script = """
        import os, signal, sys, threading
        import tickwave
        source, first, out = sys.argv[1:]
        def send():
            while not os.listdir(out):
                pass
            os.kill(os.getpid(), signal.SIGINT)
        signal.signal(signal.SIGINT, signal.default_int_handler)
        tickwave.convert(source, first + "/a.tickwave")
        threading.Thread(target=send).start()
        try:
            tickwave.convert(source, out + "/a.tickwave")
        except KeyboardInterrupt:
            print("stopped", *os.listdir(out))
    """
    paths = [tmp_path / name for name in ("in", "first", "out")]
    args = [sys.executable, "-c", textwrap.dedent(script), *paths]
    done = subprocess.run(args, capture_output=True, text=True, timeout=60)
    assert done.stdout == "stopped\n", done.stderr
