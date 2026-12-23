//! What a host that draws for itself reads of a recording, a span at a time: a channel's samples, its
//! buckets at a level of its overview, and the gaps or breaks the span needs where the file keeps
//! them in pages.

use std::ops::Range;
use std::sync::atomic::AtomicBool;

use escapement_tickwave_format::decode::{DecodeError, List};
use escapement_tickwave_format::header::AnalogCoding;
use escapement_tickwave_format::model::{Break, Gap};
use escapement_tickwave_format::overview::buckets;
use escapement_tickwave_format::samples::Values;

use crate::cache::Reading;
use crate::read::{NEVER, index_in};
use crate::recording::{Error, Place, Recording, Rule, list_keys, sliced_place};

/// The most buckets `overview` gives. How many a level has is the header's to say, and a run of
/// empty ones takes a few bytes however long it is, so a small file can claim any number.
const BUCKETS_AT_MOST: u64 = 1 << 24;

/// The gaps or breaks of a channel that a span of it needs, where the file keeps them in list pages
/// (`Recording::listed`).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Listed {
    /// A digital channel's gaps, on the axis.
    #[non_exhaustive]
    Gaps {
        gaps: Vec<Gap>,
        /// Where its level is first known, where the span reaches a gap from its start, which is
        /// not among `gaps`.
        start: Option<i64>,
    },
    /// An analog or derived channel's breaks, in its source's ticks, which its mapping places.
    #[non_exhaustive]
    Breaks {
        breaks: Vec<Break>,
        /// The end of its last sample's time on the axis, where the pages read reach its last run.
        end: Option<i64>,
    },
}

/// A channel's buckets over a span at one level of its overview (`Recording::overview`), each of
/// `bucket` ticks, the first starting at tick `start`, as the level stores them (FORMAT.md,
/// "Overview").
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Overview {
    #[non_exhaustive]
    Digital {
        bucket: i64,
        start: i64,
        /// Each bucket's density: 0 for no edge, one step up a quarter of a doubling of its edges.
        density: Vec<u8>,
        /// Each bucket's duty: 0 wholly low to 14 wholly high, 15 wholly outside the kept span.
        duty: Vec<u8>,
    },
    /// An analog or derived channel's.
    #[non_exhaustive]
    Analog {
        bucket: i64,
        start: i64,
        /// The smallest and largest value in each bucket; +∞ and −∞ in one with no sample.
        min: Vec<f64>,
        max: Vec<f64>,
    },
}

impl Recording {
    /// Channel `channel`'s buckets over axis ticks `span`, at the coarsest level of its overview
    /// whose buckets hold no more than `at_most` ticks: from the one the span starts in to the one
    /// it ends in, or the channel's data, as its header alone gives its end, if that is sooner. None
    /// where its finest level's hold more, and an error where the span holds more than 16 million of
    /// them. A finished file's coarsest level is in its footer, so an infinite `at_most` reads
    /// nothing.
    pub fn overview(
        &self,
        channel: usize,
        span: Range<i64>,
        at_most: f64,
        cancel: &AtomicBool,
    ) -> Result<Option<Overview>, Error> {
        let place = self.sketch_place(channel)?;
        if let Place::Unavailable(why) = &*place {
            return Err(Error::Unavailable {
                channel,
                why: why.clone(),
            });
        }
        let Some(level) = self.level_for(channel, at_most) else {
            return Ok(None);
        };
        let (span, d) = self.back(channel, span);
        let shift = self.levels[channel][level].shift;
        let bucket = 1i64 << shift;
        let count = buckets(self.length, shift);
        let first = (span.start.max(0) as u64 >> shift).min(count);
        let end = span.end.min(place.known().end()).max(0) as u64;
        let to = end.div_ceil(bucket as u64).clamp(first, count);
        if to - first > BUCKETS_AT_MOST {
            let n = to - first;
            let why = format!(
                "channel {channel}: {n} buckets of {bucket} ticks, more than a read holds ({BUCKETS_AT_MOST})"
            );
            return Err(DecodeError::Resource(why).into());
        }
        let start = (first as i64).saturating_mul(bucket).saturating_add(d);
        let r = Reading::new(cancel);
        Ok(Some(match &*place {
            Place::Digital { .. } => {
                let (density, duty) = self.digital_buckets(&r, channel, level, first, to)?;
                Overview::Digital {
                    bucket,
                    start,
                    density,
                    duty,
                }
            }
            _ => {
                let read = self.analog_buckets(&r, channel, level, first, to)?;
                Overview::Analog {
                    bucket,
                    start,
                    min: read.min,
                    max: read.max,
                }
            }
        }))
    }

    /// Analog or derived channel `channel`'s samples whose axis ticks lie in `span`: the index of
    /// the first, or of the one after where there are none, and their values. They are
    /// `Values::F32` where the channel stores those or `codes`, and `Values::F64` for any other, an
    /// `int` channel's through its scale and a derived one's by its rule. The blocks it decodes are
    /// kept in the cache, and cancel is checked between them.
    pub fn samples(
        &self,
        channel: usize,
        span: Range<i64>,
        cancel: &AtomicBool,
    ) -> Result<(u64, Values), Error> {
        let (span, _) = self.back(channel, span);
        let r = Reading::new(cancel);
        let over = span.start..span.end.max(span.start.saturating_add(1));
        let place = self.place_over(&r, channel, over)?;
        let rule = match &*place {
            Place::Analog { rule, .. } => *rule,
            Place::Digital { .. } => return Err(Error::NoChannel(channel)),
            Place::Unavailable(why) => {
                return Err(Error::Unavailable {
                    channel,
                    why: why.clone(),
                });
            }
        };
        let from = index_in(channel, &place, span.start)?;
        let to = index_in(channel, &place, span.end)?.max(from);
        let values = match rule {
            Rule::Coding(AnalogCoding::F32 | AnalogCoding::Codes { .. }) => {
                let put = |out: &mut [f32], values: &Values, of: Range<usize>| {
                    if let Values::F32(v) = values {
                        out[..of.len()].copy_from_slice(&v[of]);
                    }
                };
                Values::F32(self.gathered(&r, channel, &place, from..to, f32::NAN, put)?)
            }
            _ => Values::F64(self.values(&r, channel, &place, from, to)?),
        };
        Ok((from, values))
    }

    /// What axis ticks `span` of channel `channel` need of its gaps or breaks, where the file keeps
    /// them in list pages, from the pages the span needs: the last two that start at or before the
    /// span's start, every one that starts inside it, and the first at or past its end, with an
    /// entry more either side at most. A derived channel's are its first operand's. None for a channel whose header holds them, which `known`
    /// gives whole, and while live.
    pub fn listed(&self, channel: usize, span: Range<i64>) -> Result<Option<Listed>, Error> {
        self.untrimmed(channel)?;
        let Some(f) = self.finished() else {
            return Ok(None);
        };
        let stored = self.places.len() - self.products.len();
        let c = match channel.checked_sub(stored) {
            Some(k) if k < self.products.len() => self.product(k)?.0,
            _ => channel,
        };
        let map = {
            let footer = f.footer();
            footer.check_available(c)?;
            if footer.channels.get(c).is_none_or(|ch| ch.list.is_none()) {
                return Ok(None);
            }
            footer.mapping(c).ok_or(Error::NoChannel(c))?
        };
        let (span, d) = self.back(channel, span);
        let slice = self.list_slice(&Reading::new(&NEVER), f, c, span.clone(), true)?;
        let (lo, hi) = list_keys(&map, &span);
        // From the one before the last at or before `lo` through the first at or past `hi`.
        let needed = |upto: usize, before: usize, n: usize| {
            upto.saturating_sub(2)..before.max(upto).saturating_add(1).min(n)
        };
        let on_axis = |t: i64| map.axis_saturating(t).saturating_add(d);
        Ok(Some(match &slice.list {
            List::Gaps(all) => {
                let upto = all.partition_point(|g| g.from <= lo);
                let range = needed(upto, all.partition_point(|g| g.from < hi), all.len());
                // A gap from the channel's start says where its level is first known.
                let leading = (all.first())
                    .filter(|g| slice.first && f.footer().channel_start(c) == Some(g.from))
                    .filter(|_| range.start == 0);
                Listed::Gaps {
                    gaps: (all[range].iter().skip(usize::from(leading.is_some())))
                        .map(|g| Gap {
                            from: on_axis(g.from),
                            to: on_axis(g.to),
                            level: g.level,
                        })
                        .collect(),
                    start: leading.map(|g| on_axis(g.to)),
                }
            }
            List::Breaks(all) => {
                let upto = all.partition_point(|b| b.tick <= lo);
                let range = needed(upto, all.partition_point(|b| b.tick < hi), all.len());
                let breaks = all[range].to_vec();
                let end = (slice.to_end)
                    .then(|| sliced_place(&f.footer(), c, slice).known().end())
                    .map(|end| end.saturating_add(d));
                Listed::Breaks { breaks, end }
            }
        }))
    }
}
