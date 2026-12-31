"""Recordings of digital and analog signals as numpy arrays, with exact times and what isn't known."""

from ._tickwave import (
    Annotation,
    Annotations,
    Channel,
    Edges,
    Items,
    NotFound,
    Periods,
    Recording,
    Samples,
    convert,
    merge,
    open,
)
from ._tickwave import convert_one_capture as _convert_one_capture  # For `saleae`, as the next.
from ._tickwave import ready as _ready

__all__ = [
    "Annotation",
    "Annotations",
    "Channel",
    "Edges",
    "Items",
    "NotFound",
    "Periods",
    "Recording",
    "Samples",
    "convert",
    "merge",
    "open",
]
