//! What a host that draws for itself reads of a recording, a span at a time: the gaps or breaks a
//! span needs where the file keeps them in pages.

use std::ops::Range;

use escapement_tickwave_format::decode::List;
use escapement_tickwave_format::model::{Break, Gap};

use crate::cache::Reading;
use crate::read::NEVER;
use crate::recording::{Error, Recording, list_keys, sliced_place};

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

impl Recording {
    /// What axis ticks `span` of channel `channel` need of its gaps or breaks, where the file keeps
    /// them in list pages, from the pages the span needs: the last two that start at or before the
    /// span's start, every one that starts inside it, and the first at or past its end. A derived
    /// channel's are its first operand's. None for a channel whose header holds them, which `known`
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
