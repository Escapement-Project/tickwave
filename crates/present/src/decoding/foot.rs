//! What stands along the foot of a view: its find, its errors, each decoder and its notes, with how
//! many there are of each. The counts are those there are, from a decode record or the pass under
//! way: asking for them decodes nothing.

use super::{Lane, Running, SearchFor};
use crate::Density;
use crate::find::FOUND_AT_MOST;
use escapement_tickwave_decode::grouped;
use escapement_tickwave_decode::recipe::Input;

/// What an entry of the foot opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    Find,
    Errors,
    /// The list of a lane's analysis.
    Decoder(usize),
    Notes,
}

/// An entry of the foot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub opens: Opens,
    pub name: String,
    /// None where nobody counts them: the find's, and the errors' until a host asks for them
    /// (`Running::find_errors`).
    pub count: Option<Count>,
    /// Whether its list is of lines of text, as a UART's.
    pub text: bool,
}

/// How many there are of something, as an entry says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Count {
    pub says: String,
    /// The widest it may come to say, and as wide still once it is whole: a view keeps this much
    /// room for it, so that nothing beside it moves. While a recording is live nobody knows, and it
    /// is what it `says`.
    pub widest: String,
    /// Whether it may still grow.
    pub grows: bool,
}

impl Count {
    /// `n` so far, and `most` at the end.
    fn of(n: u64, most: u64, grows: bool) -> Self {
        Self {
            says: grouped(n),
            widest: grouped(most.max(n)),
            grows,
        }
    }
}

/// The foot's entries, in order, over the decode `r`, where there is one, and `notes` notes, which
/// a reader may add to where they `may_write`.
pub fn foot(r: Option<&mut Running>, notes: usize, may_write: bool) -> Vec<Entry> {
    let entry = |opens, name: &str, count| Entry {
        opens,
        name: name.to_owned(),
        count,
        text: false,
    };
    let mut entries = vec![entry(Opens::Find, "find", None)];
    if let Some(r) = r {
        // A host may ask between a step and `after_step`, once the pass is past what it closed.
        r.tally_lanes();
        let r = &*r;
        if (r.lanes.iter()).any(|l| l.schema.kinds.iter().any(|k| k.error)) {
            entries.push(entry(Opens::Errors, "errors", r.count_of_errors()));
        }
        entries.extend(r.in_table_order().into_iter().map(|k| Entry {
            text: reads_text(&r.lanes[k]),
            ..entry(
                Opens::Decoder(k),
                &r.lanes[k].name,
                Some(r.count_of_lead(k)),
            )
        }));
    }
    if notes > 0 || may_write {
        let count = Count::of(notes as u64, 0, false);
        entries.push(entry(Opens::Notes, "notes", Some(count)));
    }
    entries
}

/// Whether every kind of the row that stands for `lane` holds text: a decoder of transfers may give
/// the text in them, on a row that holds more than that.
fn reads_text(lane: &Lane) -> bool {
    let schema = &lane.schema;
    let mut kinds = schema.kinds.iter().filter(|k| k.row == schema.lead);
    kinds.next().is_some_and(|k| k.text.is_some()) && kinds.all(|k| k.text.is_some())
}

/// How many items `counts` has of the schema's row `row`, read at its coarsest level.
fn whole(counts: &Density, row: usize) -> u64 {
    let row = counts.rows().iter().position(|&r| r == row);
    row.map_or(0, |r| {
        let scale = counts.row_scale(r, f64::INFINITY);
        counts.row_count(r, scale, i64::MIN, i64::MAX).0
    })
}

impl Running {
    /// A search holds no more than `FOUND_AT_MOST`, and finds no more than the rows of the error
    /// kinds hold, which a decode record knows before it begins.
    fn count_of_errors(&self) -> Option<Count> {
        let s = self.search(SearchFor::Errors)?;
        let all = FOUND_AT_MOST as u64;
        let held = |lane: &Lane| {
            let counts = lane.overview.as_ref()?;
            let errors = |row| lane.schema.kinds.iter().any(|k| k.error && k.row == row);
            let rows = counts.rows().iter().filter(|&&row| errors(row));
            Some(rows.map(|&row| whole(counts, row)).sum::<u64>())
        };
        let with = (self.lanes.iter()).filter(|l| l.schema.kinds.iter().any(|k| k.error));
        let most = with
            .map(held)
            .sum::<Option<u64>>()
            .map_or(all, |n| n.min(all));
        let mut count = Count::of(s.count() as u64, most, !s.over());
        if s.full() {
            count.says += "+";
        }
        if most == all {
            count.widest += "+";
        }
        Some(count)
    }

    /// How many items the row that stands for lane `k` holds (`Schema::lead`): all of them, or
    /// those closed so far.
    fn count_of_lead(&self, k: usize) -> Count {
        let lane = &self.lanes[k];
        let n = whole(lane.counting(true), lane.schema.lead);
        let recorded = lane.overview.is_some();
        let most = self.edges_read(lane.root).filter(|_| !recorded);
        Count::of(n, most.unwrap_or(n), !recorded && !self.host.over(lane.id))
    }

    /// How many edges the channels have that wire analysis lane `root` reads: an item takes one at
    /// least. None where the recording doesn't say.
    fn edges_read(&self, root: usize) -> Option<u64> {
        let of = &self.recipe.analyses[self.place(&self.recipe, root)?];
        let channels = of.inputs.iter().filter_map(|(_, input)| match input {
            Input::Channel(name) => Some(name),
            Input::Analysis(_) => None,
        });
        channels.map(|name| self.edges_of(name)).sum()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::walk::tests::{
        CAN, SMBUS, SPI, UARTS, WIRE, bound_to, opened, recorded, sample, swd,
    };
    use super::super::{DecodeOptions, Listing, SpanFor};
    use super::*;
    use escapement_tickwave_decode::Setting;
    use escapement_tickwave_view::Recording;

    /// ADIv5 and its memory accesses, on `WIRE`.
    const MEMORY: &str = r#"
[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "wire" } }

[[decode]]
id = "memory"
decoder = "mem-ap"
version = 1
inputs = { accesses = { analysis = "adi" } }
"#;

    fn bound(rec: &Arc<Recording>, recipe: &str) -> Running {
        bound_to(rec, recipe, &DecodeOptions::default())
    }

    fn names(r: Option<&mut Running>, notes: usize, may_write: bool) -> Vec<String> {
        let entries = foot(r, notes, may_write).into_iter();
        entries.map(|e| e.name).collect()
    }

    /// What the foot says of lane `k`.
    fn says(r: &mut Running, k: usize) -> Count {
        let entries = foot(Some(r), 0, false);
        let e = entries.into_iter().find(|e| e.opens == Opens::Decoder(k));
        e.unwrap().count.unwrap()
    }

    /// How many items of the row that stands for each lane a decode of the whole holds.
    fn leads(rec: &Arc<Recording>, recipe: &str) -> Vec<u64> {
        let mut r = bound(rec, recipe);
        let mut out = vec![0; r.lanes.len()];
        for root in (0..out.len())
            .filter(|&k| r.lanes[k].reads.is_none())
            .collect::<Vec<_>>()
        {
            r.list_span(SpanFor::List, root, 0..rec.length()).unwrap();
            while r.host.step().unwrap() | r.after_step() || r.listed() != Some(Listing::Listed) {}
            for (k, lane) in r.lanes.iter().enumerate().filter(|(_, l)| l.root == root) {
                let lead = |id: &escapement_tickwave_decode::Id| {
                    lane.schema.kinds[usize::from(id.kind.0)].row == lane.schema.lead
                };
                let items = r.listed_store(k).unwrap().items();
                out[k] = items.keys().filter(|id| lead(id)).count() as u64;
            }
        }
        out
    }

    /// Find first, then errors, the decoders in their tables' order and notes; the errors only over
    /// a decoder that has an error kind, and the notes where there is one or may be.
    #[test]
    fn the_entries_stand_in_their_order() {
        assert_eq!(names(None, 0, false), ["find"]);
        assert_eq!(names(None, 0, true), ["find", "notes"]);
        let smbus = &mut bound(&opened(sample("smbus"), None), SMBUS);
        assert_eq!(
            names(Some(smbus), 2, false),
            ["find", "errors", "I2C", "SMBus", "notes"]
        );
        let spi = &mut bound(&opened(sample("spi"), None), SPI);
        assert_eq!(names(Some(spi), 0, false), ["find", "SPI"]);
    }

    /// A UART's list is of lines. Decoders of transfers may give the text in some of them.
    #[test]
    fn a_uart_alone_reads_text() {
        // Reads of memory hold text, and stand on one row with the writes, which hold none.
        let memory = format!("{WIRE}{MEMORY}");
        for (name, file, recipe, text) in [
            ("uart", sample("uart"), UARTS, &[true, true][..]),
            ("can", sample("can"), CAN, &[false]),
            ("smbus", sample("smbus"), SMBUS, &[false, false]),
            ("spi", sample("spi"), SPI, &[false]),
            ("memory", swd(20), &memory, &[false; 3]),
        ] {
            let r = &mut bound(&opened(file, None), recipe);
            let of = |e: &Entry| matches!(e.opens, Opens::Decoder(_)).then_some(e.text);
            let reads: Vec<bool> = foot(Some(r), 0, false).iter().filter_map(of).collect();
            assert_eq!(reads, text, "{name}");
        }
    }

    /// From a decode record, before any step, each count is what a decode of the whole holds.
    #[test]
    fn a_records_counts_are_whole_at_once() {
        for (name, recipe) in [
            ("uart", UARTS),
            ("can", CAN),
            ("smbus", SMBUS),
            ("spi", SPI),
        ] {
            let file = sample(name);
            let every = leads(&opened(file.clone(), None), recipe);
            let mut r = bound(&opened(recorded(&file, recipe, 1 << 6), None), recipe);
            for (k, &n) in every.iter().enumerate() {
                let count = says(&mut r, k);
                assert_eq!(count, Count::of(n, n, false), "{name}, lane {k}");
                assert!(n > 0, "{name}, lane {k}");
            }
        }
    }

    /// Without one they grow as the pass goes on, and are whole once it is over, though a host asks
    /// between its last step and that step's end. The room for them stays the same throughout, and
    /// they never outgrow it.
    #[test]
    fn a_passs_counts_grow_in_the_room_they_have() {
        for (name, recipe) in [
            ("uart", UARTS),
            ("can", CAN),
            ("smbus", SMBUS),
            ("spi", SPI),
        ] {
            let rec = opened(sample(name), None);
            let every = leads(&rec, recipe);
            let mut r = bound(&rec, recipe);
            let first: Vec<Count> = (0..every.len()).map(|k| says(&mut r, k)).collect();
            assert!(first.iter().all(|c| c.grows && c.says == "0"));
            loop {
                let more = r.host.step().unwrap();
                for (k, &n) in every.iter().enumerate() {
                    let count = says(&mut r, k);
                    assert_eq!(count.widest, first[k].widest, "{name}, lane {k}");
                    assert!(count.says.len() <= count.widest.len());
                    assert_eq!(count.grows, !r.host.over(r.lanes[k].id));
                    if !count.grows {
                        assert_eq!(count.says, grouped(n), "{name}, lane {k}");
                    }
                }
                if !(r.after_step() | more) {
                    break;
                }
            }
        }
    }

    /// The errors have no count until a host asks for them. They have the room of as many as a
    /// search holds, or where a decode record counts them, of as many items as their rows hold.
    #[test]
    fn errors_are_counted_once_they_are_looked_for() {
        let count = |r: &mut Running| {
            let entries = foot(Some(r), 0, false);
            assert_eq!(entries[1].opens, Opens::Errors);
            entries[1].count.clone()
        };
        let file = sample("smbus");
        for (file, room) in [(recorded(&file, SMBUS, 1 << 6), "12"), (file, "10,000+")] {
            let mut r = bound(&opened(file, None), SMBUS);
            assert_eq!(count(&mut r), None);
            r.find_errors();
            loop {
                let more = r.host.step().unwrap() | r.after_step();
                let now = count(&mut r).unwrap();
                assert_eq!(now.widest, room);
                assert_eq!(now.grows, !r.search(SearchFor::Errors).unwrap().over());
                if !now.grows {
                    assert_eq!(now.says, "5");
                    break;
                }
                assert!(more);
            }
        }
    }

    /// A decoder set up anew counts from nothing again.
    #[test]
    fn a_count_starts_over_with_its_decoder() {
        let mut r = bound(&opened(swd(200), None), WIRE);
        while r.host.step().unwrap() | r.after_step() {}
        let whole = says(&mut r, 0);
        assert!(!whole.grows && whole.says == "200", "{whole:?}");
        r.rebind(0, &[("turnaround".to_owned(), Setting::Int(2))])
            .unwrap();
        let anew = says(&mut r, 0);
        assert!(anew.grows && anew.says == "0" && anew.widest == whole.widest);
    }
}
