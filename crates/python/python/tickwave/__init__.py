"""Recordings of digital and analog signals as numpy arrays, with exact times and what isn't known."""

from ._tickwave import (
    Annotation,
    Annotations,
    Channel,
    Edges,
    NotFound,
    Periods,
    Recording,
    Samples,
    open,
)

__all__ = [
    "Annotation",
    "Annotations",
    "Channel",
    "Edges",
    "NotFound",
    "Periods",
    "Recording",
    "Samples",
    "open",
]
