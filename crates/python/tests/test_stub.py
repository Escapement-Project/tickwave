import re
import subprocess
import sys
from pathlib import Path

import made
import pytest

import tickwave
import tickwave.saleae

HERE = Path(__file__).parent


def run(module, *args):
    pytest.importorskip(module.partition(".")[0])
    done = subprocess.run(
        [sys.executable, "-m", module, *map(str, args)], cwd=HERE, capture_output=True, text=True
    )
    assert done.returncode == 0, done.stdout + done.stderr


def test_the_stub_and_the_module_hold_the_same():
    """Every name, argument and default of either is in the other."""
    run("mypy.stubtest", "tickwave")


@pytest.mark.parametrize(
    "checker", [("mypy", "--strict"), ("pyright", "--warnings", "--pythonpath", sys.executable)]
)
def test_the_type_checkers_take_a_script(checker):
    run(*checker, "script.py")


@pytest.mark.parametrize(
    "checker", [("mypy", "--strict"), ("pyright", "--warnings", "--pythonpath", sys.executable)]
)
def test_the_type_checkers_refuse_what_only_the_module_makes(checker, tmp_path):
    """As the interpreter does."""
    pytest.importorskip(checker[0])
    classes = [n for n in tickwave.__all__ if n[0].isupper() and n != "NotFound"]
    for name in classes:
        with pytest.raises(TypeError):
            getattr(tickwave, name)()
    calls = [f"tickwave.{name}({given})" for name in classes for given in ("", "1")]
    (tmp_path / "calls.py").write_text("\n".join(["import tickwave", *calls]))
    done = subprocess.run(
        [sys.executable, "-m", *checker, "calls.py"], cwd=tmp_path, capture_output=True, text=True
    )
    refused = {int(line) for line in re.findall(r"calls\.py:(\d+):.*error", done.stdout)}
    assert refused == set(range(2, 2 + len(calls))), done.stdout + done.stderr


def test_the_script_runs():
    path = made.TESTDATA / "decoders/swd-wait-runs.tickwave"
    done = subprocess.run(
        [sys.executable, HERE / "script.py", path], capture_output=True, text=True
    )
    assert done.returncode == 0, done.stderr
    assert done.stdout.startswith("1039 bits, ")
    assert "55 transfers, 0 parity errors" in done.stdout
    assert "a mean of 1000.0 ns over 1038" in done.stdout


def test_everything_says_what_it_is_for():
    """The stub has no words, so `help` and an editor get them from the module."""
    assert tickwave.saleae.record.__doc__
    # What their names say already.
    plain = {"Recording.title", "Channel.name"}
    for name in tickwave.__all__:
        thing = getattr(tickwave, name)
        assert thing.__doc__, name
        for part, member in vars(thing).items() if isinstance(thing, type) else ():
            if not part.startswith("_") and f"{name}.{part}" not in plain:
                assert member.__doc__, f"{name}.{part}"
