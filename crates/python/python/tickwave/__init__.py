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
    open,
)
from ._tickwave import ready as _ready  # For `saleae`.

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
    "open",
]
