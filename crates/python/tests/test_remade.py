"""`Recording.trim` and `merge` against `tickwave trim` and `tickwave merge`, which write the same
bytes."""

import shutil
import subprocess
import sys

import made
import numpy as np
import pytest

import tickwave

DECODERS = made.TESTDATA / "decoders"

SIDECAR = """format = "tickwave-annotations/1.1"
recording = "clock.tickwave"
recording_id = "{id}"
[[decode]]
id = "clocks"
decoder = "clock"
version = 1
inputs = {{ clock = "CLK" }}
[[annotation]]
id = "early"
start = "1 ms"
[[annotation]]
id = "fast"
start = "4.5 ms"
end = "5 ms"
channels = ["CLK"]
"""


@pytest.fixture
def clock(tmp_path):
    """A recording with a sidecar beside it."""
    path = shutil.copy(made.TESTDATA / "charts/clock.tickwave", tmp_path / "clock.tickwave")
    text = SIDECAR.format(id=tickwave.open(path).content_id)
    path.with_name("clock.annotations.toml").write_text(text)
    return path


def by_command(out, *args):
    """The recording that a command writes at `out`, and what it warns of."""
    said = made.tickwave(*args, "-o", out, errors=True).splitlines()
    return out, [w.removeprefix("Warning: ") for w in said if w.startswith("Warning: ")]


def test_a_trim_gives_the_commands_bytes(clock, tmp_path):
    (tmp_path / "a").mkdir()
    (tmp_path / "b").mkdir()
    rec = tickwave.open(clock)
    window = ["--window", "4ms..6ms"]
    want, _ = by_command(tmp_path / "a/part.tickwave", "trim", clock, *window)
    part = rec.trim(tmp_path / "b/part.tickwave", "4 ms", "6 ms")
    assert part.path == tmp_path / "b/part.tickwave"
    assert part.path.read_bytes() == want.read_bytes()
    four = int(rec.ticks_per_second / 250)
    assert part.length == four // 2
    at = rec.edges("CLK", "4 ms", "6 ms").ticks - four
    assert part.edges("CLK").ticks.tolist() == at.tolist() != []
    [fast] = part.annotations
    assert (fast.id, fast.start) == ("fast", rec.annotations["fast"].start - four)
    # By the sidecar's own table.
    assert len(part.items("clock")) == len(rec.items("clock", "4 ms", "6 ms")) > 0


def test_a_merge_gives_the_commands_bytes(clock, tmp_path, recwarn):
    """Two rates, names that two have, and a note that breaks a rule."""
    sidecar = clock.with_name("clock.annotations.toml")
    sidecar.write_text(sidecar.read_text() + '[[annotation]]\nid = "bad"\nstart = "soon"\n')
    (tmp_path / "a").mkdir()
    (tmp_path / "b").mkdir()
    uart = shutil.copy(DECODERS / "uart.tickwave", tmp_path / "uart.tickwave")
    paths = [clock, uart, uart]
    recs = [tickwave.open(path) for path in paths]
    want, left_out = by_command(tmp_path / "a/all.tickwave", "merge", *paths)
    rec = tickwave.merge(recs, tmp_path / "b/all.tickwave")
    assert rec.path.read_bytes() == want.read_bytes()
    assert [str(w.message) for w in recwarn] == left_out != []
    assert len({c.name for c in rec.channels}) == sum(len(r.channels) for r in recs)


def test_a_merge_puts_the_moments_it_is_given_together(tmp_path):
    """Recordings of 1 ns and of 1/3 ns a tick, each with a wire that rises once."""
    recs = []
    for name, rise in (("a", 5_000), ("b", 70_000), ("c", 9)):
        made.write_vcd(tmp_path / f"{name}.vcd", {name: (0, [rise, 100_000])})
        recs.append(tickwave.convert(tmp_path / f"{name}.vcd", tmp_path / f"{name}.tickwave"))
    rises = [rec.edges(name).rises[0] for rec, name in zip(recs, "abc")]
    rec = tickwave.merge(recs, tmp_path / "all.tickwave", align=rises)
    assert len({int(rec.edges(name).rises[0]) for name in "abc"}) == 1
    # As times, and with the second recording's a little later than its rise.
    rec = tickwave.merge(recs[:2], tmp_path / "two.tickwave", align=["5 us", "70.5 us"])
    assert rec.edges("a").rises[0] - rec.edges("b").rises[0] == 500


def test_what_comes_along_is_what_the_recording_was_opened_with(clock, tmp_path):
    rec = tickwave.open(clock)
    clock.with_name("clock.annotations.toml").unlink()
    other = tickwave.open(clock.read_bytes())
    assert len(other.annotations) == 0
    part = rec.trim(tmp_path / "part.tickwave")
    assert {a.id for a in part.annotations} == {"early", "fast"}
    assert len(other.trim(tmp_path / "other.tickwave").annotations) == 0
    both = tickwave.merge([rec, other], tmp_path / "both.tickwave")
    assert {a.id for a in both.annotations} == {"early", "fast"}
    names = [c.name for c in rec.channels]
    assert [c.name for c in both.channels] == names + [f"recording/{name}" for name in names]


def test_a_sidecar_that_doesnt_read_is_said(clock, tmp_path):
    clock.with_name("clock.annotations.toml").write_text("format = ")
    rec = tickwave.open(clock)
    for make in (
        lambda: rec.trim(tmp_path / "part.tickwave"),
        lambda: tickwave.merge([rec, rec], tmp_path / "all.tickwave"),
    ):
        with pytest.warns(UserWarning, match="clock.annotations.toml: .* left out") as said:
            make()
        assert said[0].filename == __file__


def test_a_damaged_recording_is_named(example, tmp_path):
    whole = bytearray((example("energy") / "energy.tickwave").read_bytes())
    third = len(whole) // 3
    whole[third : third + 64] = bytes(64)
    (tmp_path / "bad.tickwave").write_bytes(whole)
    good, bad = tickwave.open(DECODERS / "uart.tickwave"), tickwave.open(tmp_path / "bad.tickwave")
    for make in (
        lambda: bad.trim(tmp_path / "a.tickwave", 5),
        lambda: tickwave.merge([good, bad], tmp_path / "a.tickwave"),
    ):
        with pytest.raises(ValueError, match="bad.tickwave: "):
            make()
    assert [p.name for p in tmp_path.iterdir()] == ["bad.tickwave"]


def test_what_cant_be_made_leaves_nothing(tmp_path):
    out = tmp_path / "out"
    out.mkdir()
    whole = (DECODERS / "uart.tickwave").read_bytes()
    rec = tickwave.open(DECODERS / "uart.tickwave")
    to = out / "a.tickwave"
    for make, error, why in [
        (lambda: rec.trim(to, rec.length), ValueError, "nothing of the recording is in ticks"),
        (lambda: rec.trim(to, 7, 7), ValueError, "nothing of the recording is in ticks 7 to 7"),
        (lambda: rec.trim(to, 9, 7), ValueError, "ends before it starts"),
        (lambda: tickwave.merge([rec], to), ValueError, "at least two recordings; 1 given"),
        (lambda: tickwave.merge([rec, rec], to, [1]), ValueError, "1 moments for 2 recordings"),
        (lambda: tickwave.merge([rec, rec], to, []), ValueError, "0 moments for 2"),
        (lambda: tickwave.merge([rec, rec], to, ["1 ms", "soon"]), ValueError, "align: .soon."),
        (lambda: tickwave.merge([rec, whole], to), TypeError, "Recording"),
    ]:
        with pytest.raises(error, match=why):
            make()
        assert list(out.iterdir()) == []
    to.write_bytes(b"the evidence")
    for make in (lambda: rec.trim(to), lambda: tickwave.merge([rec, rec], to)):
        with pytest.raises(FileExistsError) as e:
            make()
        assert e.value.filename == str(to)
    assert to.read_bytes() == b"the evidence" and list(out.iterdir()) == [to]
