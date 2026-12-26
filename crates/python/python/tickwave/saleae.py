"""A capture that Saleae's automation API holds, as a recording. It works with their objects and
doesn't need their package."""

from __future__ import annotations

import os
import sys
import tempfile
from collections.abc import Iterator, Mapping, Sequence
from pathlib import Path
from typing import Any, Protocol

from . import NotFound, Recording, _convert_one_capture, _ready

__all__ = ["record"]


class _Capture(Protocol):
    def export_raw_data_binary(
        self,
        directory: str,
        *,
        analog_channels: list[int] | None = ...,
        digital_channels: list[int] | None = ...,
        mso_channels: list[Any] | None = ...,
    ) -> object: ...


class _LogicDevice(Protocol):
    @property
    def enabled_analog_channels(self) -> Sequence[Any]: ...
    @property
    def enabled_digital_channels(self) -> Sequence[Any]: ...


class _MsoDevice(Protocol):
    @property
    def analog_channels(self) -> Sequence[Any]: ...
    @property
    def derived_digital_channels(self) -> Sequence[Any]: ...
    @property
    def instruments(self) -> Sequence[Any]: ...


def record(
    capture: _Capture,
    channels: _LogicDevice | _MsoDevice | Mapping[Any, str],
    path: str | os.PathLike[str],
) -> Recording:
    """Exports channels of `capture`, a `saleae.automation` capture that has ended, converts them to
    a new recording at `path`, and opens it.

    `channels` is the device configuration the capture was started with, or one that has fewer
    channels, whose names they keep. A channel without a name takes its export file's. One recorded
    as analog and digital has one name there: the digital one gets `_digital` after it. For a Logic
    MSO it can also name the channels to take, as `{DigitalInstrumentChannel(2, 0): "SWCLK"}`.

    A Logic 8's or a Logic Pro's export doesn't record its digital sample rate, so the recording
    takes the configuration's. Where the edges don't fit that one, it's inferred from them.

    The export goes to a folder beside `path` for the time it takes, so the disk needs room for the
    raw samples too. A file already at `path` is a `FileExistsError`. Save the capture first: what
    fails here ends the `with` that holds it."""
    path = Path(path)
    wanted = [
        (by, channel, name, repr(channel) if by == "mso" else f"{by} channel {channel}")
        for by, channel, name in _wanted(channels)
    ]
    # What the conversion would refuse, before an export that can take long.
    _ready(path, [(what, what if name is None else name) for _, _, name, what in wanted])
    names = {}
    with tempfile.TemporaryDirectory(
        prefix=f"{path.name}-", dir=path.absolute().parent, ignore_cleanup_errors=True
    ) as folder:
        for by, channel, name, what in wanted:
            stem = _export(capture, folder, by, channel, what)
            names[stem] = stem if name is None else name
        rate = getattr(channels, "digital_sample_rate", None)
        return _convert_one_capture(folder, path, names, rate)


def _wanted(channels: Any) -> Iterator[tuple[str, Any, str | None]]:
    """What the export calls each channel: `<by>_channels=[channel]`. And its name."""
    if isinstance(channels, Mapping):
        for channel, name in channels.items():
            if not hasattr(channel, "port_index") and not hasattr(channel, "type"):
                raise TypeError(
                    f"{channel!r} is no DigitalInstrumentChannel or ScopeChannel. For a device "
                    "other than a Logic MSO, pass a LogicDeviceConfiguration that names its channels"
                )
            yield "mso", channel, name
    elif hasattr(channels, "enabled_digital_channels"):
        analog = _named(channels.enabled_analog_channels)
        for index, name in analog:
            yield "analog", index, name
        for index, name in _named(channels.enabled_digital_channels):
            yield "digital", index, _apart(index, name, analog)
    elif hasattr(channels, "instruments"):
        # The export takes objects of their classes alone, which are where the configuration's is.
        theirs = sys.modules[type(channels).__module__]
        analog = [(c.index, c.name) for c in channels.analog_channels]
        for index, name in analog:
            yield "mso", theirs.ScopeChannel(index, theirs.ScopeChannelType.ANALOG), name
        for c in channels.derived_digital_channels:
            scope = theirs.ScopeChannel(c.index, theirs.ScopeChannelType.DIGITAL)
            yield "mso", scope, _apart(c.index, c.name, analog)
        for port in channels.instruments:
            for c in port.channels:
                yield "mso", theirs.DigitalInstrumentChannel(port.port_index, c.index), c.name
    else:
        raise TypeError(
            f"channels is a {type(channels).__name__}, not a device configuration or a mapping of "
            "channels to names"
        )


def _named(enabled: Sequence[Any]) -> list[tuple[int, str | None]]:
    """The index and the name of each channel in a Logic's list, which may hold indexes alone."""
    pairs = (c if isinstance(c, tuple) else (c,) for c in enabled)
    return [(c[0], c[1] if len(c) > 1 else None) for c in pairs]


def _apart(index: int, name: str | None, analog: list[tuple[int, str | None]]) -> str | None:
    """The name of a digital channel. Their package takes one name for what a channel records as
    analog and as digital, and a recording holds two channels. The analog one keeps it."""
    return f"{name}_digital" if name and (index, name) in analog else name


def _export(capture: _Capture, folder: str, by: str, channel: Any, what: str) -> str:
    """Exports one channel to `folder`: its file's name there, without the ending. One at a time,
    since the server refuses every channel of a request for one it doesn't have, and since the file
    that's new is then the channel's."""
    before = set(os.listdir(folder))
    try:
        capture.export_raw_data_binary(folder, **{f"{by}_channels": [channel]})
    except Exception as e:
        if type(e).__name__ != "InvalidRequestError":
            raise
        raise NotFound(f"Saleae's server refused to export {what}: {e}") from e
    new = set(os.listdir(folder)) - before
    if len(new) != 1:
        raise FileNotFoundError(
            f"Saleae's server wrote {len(new)} files for {what} to {folder}, not one. It has to run "
            "on this machine"
        )
    return Path(new.pop()).stem
