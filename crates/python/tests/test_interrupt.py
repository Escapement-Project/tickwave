import subprocess
import sys
import textwrap

import pytest


@pytest.mark.skipif("sys.platform == 'win32'", reason="Windows can't send itself a Ctrl-C")
def test_ctrl_c_stops_a_read(example):
    """A Ctrl-C in the middle of a read, then a handler of the script's own that raises, and a read
    after both. `deque` runs its reads with no step of Python's between them, where Python would see
    the signal by itself."""
    script = """
        import collections, os, signal, sys, threading, time
        import tickwave

        # Imported in the middle of a read, a Ctrl-C there would be lost or a panic.
        assert "numpy" in sys.modules
        rec = tickwave.open(sys.argv[1])

        def interrupted(by):
            sent = []
            def send():
                sent.append(time.perf_counter())
                os.kill(os.getpid(), signal.SIGINT)
            threading.Timer(0.2, send).start()
            try:
                collections.deque(map(rec.edges, ["D"] * 100), maxlen=0)
            except by:
                return time.perf_counter() - sent[0]

        class Stop(Exception):
            pass
        def stop(*_):
            raise Stop

        # A shell's background job has it ignored, and Python leaves it so.
        signal.signal(signal.SIGINT, signal.default_int_handler)
        took = [interrupted(KeyboardInterrupt)]
        signal.signal(signal.SIGINT, stop)
        took.append(interrupted(Stop))
        print(max(took), len(rec.edges("Q").ticks))
    """
    path = example("burst") / "burst.tickwave"
    done = subprocess.run(
        [sys.executable, "-c", textwrap.dedent(script), path],
        capture_output=True,
        text=True,
        timeout=60,
    )
    assert done.returncode == 0, done.stderr
    took, edges = done.stdout.split()
    # 50 ms here, and the reads would take some 10 s.
    assert float(took) < 0.5
    assert int(edges) == 359
