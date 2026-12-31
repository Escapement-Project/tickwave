//! The list as it stands, taken for a step of Undo and put back from one.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Head, Row, Shaping, kept_own};
use crate::setup_stand::{HeadStand, RowStand, SetupStand};

impl Shaping {
    pub fn stand(&self) -> SetupStand {
        let row = |row: &Row| {
            let (unit, offset, keep) = self.its(row);
            RowStand {
                channel: row.channel,
                take: row.take,
                name: row.name.clone(),
                unit: unit.to_owned(),
                offset,
                keep,
            }
        };
        let head = |(g, _): (usize, &Head)| HeadStand {
            align: self.shape.align(g),
            clock: self.shape.clock(g).cloned(),
            met: self.shape.met(g).copied(),
        };
        SetupStand {
            rows: self.rows.iter().map(row).collect(),
            heads: self.heads.iter().enumerate().map(head).collect(),
            save_as: self.save_as.clone(),
            rest: self.rest.clone(),
            rate: self.rate.clone(),
            taken: self.taken.clone(),
        }
    }

    /// The unit of the channel of `row`, how far it's moved, and what it keeps, on its own ticks: none for
    /// one worked out from others, which has these from them.
    fn its<'a>(&self, row: &'a Row) -> (&'a str, i64, Option<Range<i64>>) {
        match row.derived {
            Some(_) => ("", 0, None),
            None => (
                &row.unit,
                self.shape.offset(row.channel),
                kept_own(&self.shape, row.channel),
            ),
        }
    }

    /// Whether it stands as `stand`, asked in every frame.
    pub fn stands_as(&self, stand: &SetupStand) -> bool {
        let row = |(is, row): (&Row, &RowStand)| {
            is.channel == row.channel
                && (is.take, &is.name) == (row.take, &row.name)
                && self.its(is) == (&row.unit, row.offset, row.keep.clone())
        };
        let head = |(g, head): (usize, &HeadStand)| {
            self.shape.align(g) == head.align
                && self.shape.clock(g) == head.clock.as_ref()
                && self.shape.met(g) == head.met.as_ref()
        };
        self.rows.len() == stand.rows.len()
            && self.rows.iter().zip(&stand.rows).all(row)
            && stand.heads.iter().enumerate().all(head)
            && (&self.save_as, &self.rate, &self.taken)
                == (&stand.save_as, &stand.rate, &stand.taken)
            && self.rest == stand.rest
    }

    /// Stands as `stand`, which was taken of it or of the merge that it was made again from.
    pub fn set_up_as(&mut self, stand: &SetupStand) {
        let every = self.rows.drain(..).chain(self.removed.drain(..));
        let mut every: BTreeMap<usize, Row> = every.map(|row| (row.channel, row)).collect();
        for to in &stand.rows {
            let Some(mut row) = every.remove(&to.channel) else {
                continue;
            };
            row.take = to.take;
            row.name.clone_from(&to.name);
            if row.derived.is_none() {
                row.unit.clone_from(&to.unit);
            }
            self.shape.set_offset(to.channel, to.offset);
            let read = self.shape.read(to.channel);
            let keep = (to.keep.as_ref()).map(|k| read.place(k.start)..read.place(k.end));
            self.shape.set_keep(to.channel, keep);
            self.rows.push(row);
        }
        self.removed = every.into_values().collect();
        for (g, head) in stand.heads.iter().enumerate() {
            self.shape.set_clock(g, head.clock.clone());
            self.shape.set_align(g, head.align);
        }
        // Whether edges still meet is held to where every recording lies.
        for (g, head) in stand.heads.iter().enumerate() {
            self.shape.set_met(g, head.met);
        }
        self.save_as.clone_from(&stand.save_as);
        self.rest = stand.rest.clone();
        self.rate.clone_from(&stand.rate);
        self.taken.clone_from(&stand.taken);
        self.problem = None;
        self.write_times();
        self.write_aligns();
    }
}
