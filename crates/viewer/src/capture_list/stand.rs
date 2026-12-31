//! The list as it stands, taken for a step of Undo and put back from one.

use std::collections::BTreeMap;

use super::{Head, Row, Shaping, kept_own};
use crate::setup_stand::{HeadStand, RowStand, SetupStand};

impl Shaping {
    pub fn stand(&self) -> SetupStand {
        let row = |row: &Row| {
            // One worked out from others has these from them.
            let (unit, offset, keep) = match row.derived {
                Some(_) => (String::new(), 0, None),
                None => (
                    row.unit.clone(),
                    self.shape.offset(row.channel),
                    kept_own(&self.shape, row.channel),
                ),
            };
            RowStand {
                channel: row.channel,
                take: row.take,
                name: row.name.clone(),
                unit,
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
