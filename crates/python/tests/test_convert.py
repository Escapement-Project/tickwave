"""`convert` against `tickwave convert`, which writes the same bytes."""

import re
import subprocess
import sys
import warnings

import made
import numpy as np
import pytest

import tickwave

IMPORT = made.TESTDATA / "import"
SALEAE = made.TESTDATA / "saleae/session50-cut"


def by_command(kind, source, out, channels={}):
    """The command's recording at `out`, and what it warns of."""
    named = [f"--channel={stem}={name}" for stem, name in channels.items()]
    args = ["convert", kind, source, "-o", out, *named]
    said = made.tickwave(*args, errors=True).splitlines()
    return out, [w.removeprefix("Warning: ") for w in said if w.startswith("Warning: ")]


@pytest.mark.parametrize(
    "kind, source, channels",
    [
        ("sigrok", IMPORT / "demo-mixed.sr", None),
        ("sigrok", IMPORT / "demo-disabled.sr", None),
        ("sigrok", IMPORT / "demo-logic.sr", {"D3": "SCK", "D0": "CS"}),
        ("vcd", IMPORT / "demo-mixed.vcd", None),
        ("vcd", IMPORT / "demo-logic.vcd", {"libsigrok.D3": "SCK"}),
        ("csv", IMPORT / "markers-1000.csv", None),
        ("saleae", SALEAE, {"digital_4_0": "TRIG", "analog_1": "V"}),
    ],
)
def test_a_conversion_gives_the_commands_bytes(kind, source, channels, tmp_path, recwarn):
    want, left_out = by_command(kind, source, tmp_path / "want.tickwave", channels or {})
    rec = tickwave.convert(source, tmp_path / "got.tickwave", channels)
    assert rec.path == tmp_path / "got.tickwave"
    assert rec.path.read_bytes() == want.read_bytes()
    assert [str(w.message) for w in recwarn] == [f"{source}: {why}" for why in left_out]
    if channels:
        assert [c.name for c in rec.channels] == list(channels.values())


def test_the_captures_with_something_left_out_say_so(tmp_path):
    """What the test above rests on."""
    for name, n in [("demo-disabled.sr", 9), ("markers-1000.csv", 2)]:
        with pytest.warns(UserWarning, match="left out") as said:
            tickwave.convert(IMPORT / name, tmp_path / f"{name}.tickwave")
        assert len(said) == n
        assert {w.filename for w in said} == {__file__}


def test_a_saleae_export_keeps_its_files_names_without_others(tmp_path):
    rec = tickwave.convert(str(SALEAE), str(tmp_path / "a.tickwave"))
    names = ["analog_0", "analog_1", "digital_4_0"]
    assert [c.name for c in rec.channels] == names
    want, _ = by_command("saleae", SALEAE, tmp_path / "b.tickwave", {n: n for n in names})
    assert rec.path.read_bytes() == want.read_bytes()


def test_a_file_that_is_there_stays(tmp_path):
    there = tmp_path / "there.tickwave"
    there.write_bytes(b"the evidence")
    with pytest.raises(FileExistsError) as e:
        tickwave.convert(IMPORT / "demo-logic.sr", there)
    assert e.value.filename == str(there)
    assert there.read_bytes() == b"the evidence"
    assert list(tmp_path.iterdir()) == [there]


def test_what_fails_is_named_and_leaves_nothing(tmp_path):
    source, out = tmp_path / "in", tmp_path / "out"
    source.mkdir()
    out.mkdir()
    (source / "cut.sr").write_bytes((IMPORT / "demo-logic.sr").read_bytes()[:-40])
    (source / "cut.vcd").write_text("$timescale 1 ns $end\n$var wire 1 ! D")
    (source / "empty").mkdir()
    short = source / "short"
    short.mkdir()
    for f in SALEAE.iterdir():
        (short / f.name).write_bytes(f.read_bytes()[: 100 if f.name == "analog_1.bin" else None])
    recording = made.TESTDATA / "decoders/uart.tickwave"
    logic = IMPORT / "demo-logic.sr"
    for path, channels, error, why in [
        (source / "none.sr", None, FileNotFoundError, "none.sr"),
        (source / "cut.sr", None, ValueError, "cut.sr"),
        (source / "cut.vcd", None, ValueError, "cut.vcd"),
        (source / "empty", None, ValueError, "empty: this folder holds no Saleae"),
        (short, {"analog_1": "V"}, ValueError, "analog_1.bin: 100 bytes"),
        (short, {"analog_7": "V"}, tickwave.NotFound, 'no channel "analog_7"; the source has .*"analog_0"'),
        (recording, None, ValueError, "a recording already"),
        (logic, {"D9": "CS"}, tickwave.NotFound, 'no channel "D9"; the source has .*"D7"'),
        (logic, {"D1": "CS", "D2": "CS"}, ValueError, 'D1 and D2 would both be named "CS"'),
        (logic, {"D1": ""}, ValueError, "D1's name is empty"),
        (logic, {}, ValueError, "channels names none"),
    ]:
        with pytest.raises(error, match=why):
            tickwave.convert(path, out / "a.tickwave", channels)
        assert list(out.iterdir()) == [], path
    with pytest.raises(FileNotFoundError):
        tickwave.convert(logic, tmp_path / "none/a.tickwave")


def test_a_rate_the_export_doesnt_record_is_inferred_and_said(tmp_path, caplog):
    """Its first files record none, and a script can't ask the recording how it was found."""
    (tmp_path / "old").mkdir()
    times = np.cumsum(np.random.default_rng(1).integers(3, 400, 500)) / 50e6
    made.write_saleae(tmp_path / "old/digital_0.bin", times)
    caplog.set_level("INFO", "tickwave")
    rec = tickwave.convert(tmp_path / "old", tmp_path / "a.tickwave", {"digital_0": "CLK"})
    np.testing.assert_allclose(rec.seconds(rec.edges("CLK").ticks), times, atol=1e-12)
    rate = int(rec.ticks_per_second)
    assert f"sample rate {rate} Hz, inferred from the edges" in caplog.text

    made.write_saleae(tmp_path / "old/digital_0.bin", times[:0])
    with pytest.raises(ValueError, match="tickwave convert saleae --rate"):
        tickwave.convert(tmp_path / "old", tmp_path / "b.tickwave")


def test_files_that_start_apart_convert_with_a_warning(tmp_path):
    """A folder can hold files of two captures. One of its channels alone starts at one time."""
    ports = made.TESTDATA / "saleae/two-starts"
    both = {"digital_3_0": "SWCLK", "digital_4_0": "SWO"}
    with pytest.warns(UserWarning) as warned:
        rec = tickwave.convert(ports, tmp_path / "both.tickwave", both)
    says = "digital_4_0.bin 30.809 ms after digital_3_0.bin.*two captures"
    assert len(warned) == 1 and re.search(says, str(warned[0].message))
    assert warned[0].filename == __file__
    assert rec.edges("SWO").unknown.tolist() == [[0, 30_809_160]]
    with warnings.catch_warnings():
        warnings.simplefilter("error")
        tickwave.convert(ports, tmp_path / "one.tickwave", {"digital_4_0": "SWO"})


def test_a_capture_cut_short_while_it_converts_is_an_error(tmp_path):
    """In a process of its own: a file read as memory would end the interpreter there."""
    (tmp_path / "in").mkdir()
    source = tmp_path / "in/digital_0.bin"
    times = np.cumsum(np.random.default_rng(1).integers(3, 400, 20_000_000)) / 50e6
    made.write_saleae(source, times)
    script = (
        "import os, sys, threading, tickwave\n"
        "source, out = sys.argv[1:]\n"
        "threading.Timer(0.1, os.truncate, (source, 4096)).start()\n"
        "try:\n"
        "    tickwave.convert(os.path.dirname(source), out)\n"
        "except ValueError as e:\n"
        "    print(e)\n"
    )
    out = tmp_path / "a.tickwave"
    args = [sys.executable, "-c", script, source, out]
    done = subprocess.run(args, capture_output=True, text=True, timeout=60)
    assert done.returncode == 0, done.stderr
    assert done.stdout.startswith(f"{source}: ")
    # It was found by a read, and not by the header before any.
    assert "the header promises" not in done.stdout
    assert [p.name for p in tmp_path.iterdir()] == ["in"]
