import made
import pytest

import tickwave


@pytest.fixture(scope="session")
def example(tmp_path_factory):
    """The folder an example of the format crate writes its recordings to: what each holds is in
    the first lines of `crates/format/examples/<name>.rs`."""
    folders = {}

    def write(name):
        if name not in folders:
            folders[name] = tmp_path_factory.mktemp(name)
            made.cargo(
                "run",
                "-q",
                "-p",
                "escapement-tickwave-format",
                "--example",
                name,
                "--",
                folders[name],
            )
        return folders[name]

    return write


@pytest.fixture(scope="session")
def energy(example):
    return tickwave.open(example("energy") / "energy.tickwave")


@pytest.fixture(scope="session")
def capture(tmp_path_factory):
    """A committed capture as a recording: its path, relative to `testdata`, and the names a Saleae
    export's channels take."""

    def convert(source, **names):
        source = made.TESTDATA / source
        kind = {".sr": "sigrok", ".vcd": "vcd"}.get(source.suffix, "saleae")
        out = tmp_path_factory.mktemp("capture") / f"{source.stem}.tickwave"
        named = [f"--channel={stem}={name}" for stem, name in names.items()]
        made.tickwave("convert", kind, source, "-o", out, *named)
        return out

    return convert
