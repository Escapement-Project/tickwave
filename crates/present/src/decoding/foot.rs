//! What stands along the foot of a view: its find, its errors, each decoder and its notes, with how
//! many there are of each. The counts are those there are, from a decode record or the pass under
//! way: asking for them decodes nothing.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Lane, Running, SearchFor, summaries_only};
use crate::Density;
use crate::find::FOUND_AT_MOST;
use escapement_tickwave_decode::recipe::Input;
use escapement_tickwave_decode::{Id, Item, grouped};
use escapement_tickwave_words::{count_forms, tr, tr_n};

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
    /// What a single one is called, where that is another word. A view keeps the room of `name`
    /// for it, so that nothing beside it moves.
    pub one: Option<&'static str>,
    /// The words its count may take, where that changes the word: a view keeps the widest's room.
    pub forms: Vec<&'static str>,
    /// None where nobody counts them: the find's, and the errors' until a host asks for them
    /// (`Running::find_errors`).
    pub count: Option<Count>,
    /// Whether its list is of lines of text, as a UART's.
    pub text: bool,
}

impl Entry {
    /// Its name beside its count: "1 error", "2 errors".
    pub fn named(&self) -> &str {
        let one = self.count.as_ref().is_some_and(|c| c.says == "1");
        self.one.filter(|_| one).unwrap_or(&self.name)
    }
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
        one: match opens {
            Opens::Errors => Some(tr_n!(1, "error", "errors")),
            Opens::Notes => Some(tr_n!(1, "note", "notes")),
            Opens::Find | Opens::Decoder(_) => None,
        },
        forms: match opens {
            Opens::Errors => count_forms("error", "errors"),
            Opens::Notes => count_forms("note", "notes"),
            Opens::Find | Opens::Decoder(_) => Vec::new(),
        },
        count,
        text: false,
    };
    // `name` is what stands beside any count but 1, and what room is kept for.
    let beside = |n: usize| if n == 1 { 2 } else { n };
    let mut entries = vec![entry(Opens::Find, tr!("find"), None)];
    if let Some(r) = r {
        // A host may ask between a step and `after_step`, once the pass is past what it closed.
        r.tally_lanes();
        let r = &*r;
        if (r.lanes.iter()).any(|l| l.schema.kinds.iter().any(|k| k.error)) {
            let found = r.search(SearchFor::Errors).map_or(0, |s| s.count());
            let name = tr_n!(beside(found), "error", "errors");
            entries.push(entry(Opens::Errors, name, r.count_of_errors()));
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
        let name = tr_n!(beside(notes), "note", "notes");
        entries.push(entry(Opens::Notes, name, Some(count)));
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
pub(super) fn whole(counts: &Density, row: usize) -> u64 {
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

    /// Which item of its row lane `k`'s `id` is, by when they start, from 1, and how many the row
    /// holds so far. Nothing decodes for it: None where the items that `window` or the List holds
    /// don't reach back to the last start counted before it, or it is ahead of the pass.
    pub fn nth(&self, k: usize, window: &Range<i64>, id: &Id) -> Option<(u64, u64)> {
        let lane = &self.lanes[k];
        let row = |id: &Id| lane.schema.kind(id.kind).map(|kind| kind.row);
        let counts = lane.counting(true);
        let r = counts.rows().iter().position(|&r| Some(r) == row(id))?;
        let (items, from) =
            (self.held_from(k, window).into_iter()).find(|(items, _)| items.contains_key(id))?;
        let item = items.get(id)?;
        if lane.overview.is_none() && item.start >= self.host.settled(lane.id) {
            return None;
        }
        let (before, bucket) = counts.row_before(r, lane.map.axis(item.start)?);
        if bucket < from {
            return None;
        }
        let upto = (item.start, id);
        let within = (items.values()).filter(|i| {
            row(&i.id) == row(id)
                && (i.start, &i.id) <= upto
                && lane.map.axis_saturating(i.start) >= bucket
        });
        let nth = before + within.count() as u64;
        Some((nth, whole(counts, row(id)?).max(nth)))
    }

    /// Lane `k`'s items as the window and the List hold them, each with where on the axis they
    /// begin to be all there are.
    fn held_from(&self, k: usize, window: &Range<i64>) -> Vec<(&BTreeMap<Id, Item>, i64)> {
        let lane = &self.lanes[k];
        if summaries_only(&lane.schema) {
            return (self.summaries_of(k).into_iter())
                .map(|s| (s.items(), i64::MIN))
                .collect();
        }
        let drawn = self.source(k, window);
        let chain =
            (self.chains[lane.root].of(k)).filter(|_| !drawn.to_counts && !drawn.provisional);
        let list = self
            .listing
            .as_ref()
            .filter(|l| self.lanes[l.lane].root == lane.root);
        (chain.map(|c| (drawn.items, c.axis.start)).into_iter())
            .chain(
                self.listed_whole(k)
                    .zip(list)
                    .map(|(s, l)| (s.items(), l.axis.start)),
            )
            .collect()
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
        CAN, SMBUS, SPI, UARTS, WIRE, bits_of, bound_to, opened, recorded, sample, slowly, swd,
    };
    use super::super::{Asked, DecodeOptions, Listing};
    use super::*;
    use crate::moment::wire_did;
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
            r.list_span(root, 0..rec.length()).unwrap();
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

    /// A single error or note is called one, and a decoder by its name whatever it holds.
    #[test]
    fn one_of_a_kind_is_said_as_one() {
        let said = |notes| foot(None, notes, true)[1].named().to_owned();
        assert_eq!([0, 1, 2, 11].map(said), ["notes", "note", "notes", "notes"]);
        let smbus = &mut bound(&opened(sample("smbus"), None), SMBUS);
        let mut entries = foot(Some(smbus), 0, false);
        let said = |e: &mut Entry, n| {
            e.count = Some(Count::of(n, 0, true));
            e.named().to_owned()
        };
        assert_eq!(
            [0, 1, 2].map(|n| said(&mut entries[1], n)),
            ["errors", "error", "errors"]
        );
        assert_eq!([1, 2].map(|n| said(&mut entries[2], n)), ["I2C", "I2C"]);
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

    /// The items of lane `k` in a decode of the whole, those of one row in order.
    fn whole_rows(rec: &Arc<Recording>, recipe: &str) -> Vec<Vec<Vec<Id>>> {
        let mut r = bound(rec, recipe);
        let mut out = vec![vec![]; r.lanes.len()];
        for root in 0..out.len() {
            if r.lanes[root].reads.is_some() {
                continue;
            }
            r.list_span(root, 0..rec.length()).unwrap();
            while r.host.step().unwrap() | r.after_step() || r.listed() != Some(Listing::Listed) {}
            for (k, lane) in r.lanes.iter().enumerate().filter(|(_, l)| l.root == root) {
                let mut rows = BTreeMap::<usize, Vec<Id>>::new();
                for id in r.listed_store(k).unwrap().items().keys() {
                    let row = lane.schema.kind(id.kind).unwrap().row;
                    rows.entry(row).or_default().push(*id);
                }
                out[k] = rows.into_values().collect();
            }
        }
        out
    }

    /// `window` over a plot wide enough to draw all of its items apart.
    fn asked(window: &Range<i64>) -> Asked {
        Asked {
            window: window.clone(),
            width: 1e6,
            per_second: 1e9,
        }
    }

    /// Asks for a window about item `id` of lane `k`, a share `of` of the whole, and gives the
    /// item's place once that is decoded: None where the window doesn't hold it.
    fn placed(r: &mut Running, k: usize, id: &Id, of: i64) -> Option<Option<(u64, u64)>> {
        let at = r.lanes[k].map.axis_saturating(id.anchor);
        let len = (r.recording.length() / of).max(2);
        let from = (at - len / 3).max(0);
        let window = from..from + len;
        r.ask(&asked(&window)).unwrap();
        while r.host.step().unwrap() | r.after_step() {}
        r.item_in(k, &window, id)?;
        Some(r.nth(k, &window, id))
    }

    /// An item's place in its row is the one it has in a decode of the whole, from a record and
    /// from the pass. Where the window is narrower than what is counted together, it isn't known.
    #[test]
    fn an_items_place_is_the_one_it_has_in_the_whole() {
        for (name, file, recipe, shares) in [
            ("uart", sample("uart"), UARTS, [1_000, 40, 2]),
            ("can", sample("can"), CAN, [1_000, 40, 2]),
            ("smbus", sample("smbus"), SMBUS, [1_000, 40, 2]),
            ("spi", sample("spi"), SPI, [1_000, 40, 2]),
            (
                "long",
                slowly(&[bits_of(1_000)], 1 << 14),
                WIRE,
                [1 << 22, 100, 10],
            ),
        ] {
            let plain = opened(file.clone(), None);
            let every = whole_rows(&plain, recipe);
            let rows = || {
                (every.iter().enumerate()).flat_map(|(k, rows)| rows.iter().map(move |r| (k, r)))
            };
            let mut unknown = [0; 3];
            for rec in [plain, opened(recorded(&file, recipe, 1 << 6), None)] {
                let mut r = bound(&rec, recipe);
                while r.host.step().unwrap() | r.after_step() {}
                for (k, row) in rows() {
                    for (n, id) in row.iter().enumerate().step_by(row.len().div_ceil(9)) {
                        for (of, unknown) in shares.iter().zip(&mut unknown) {
                            match placed(&mut r, k, id, *of) {
                                Some(Some(place)) => assert_eq!(
                                    place,
                                    (n as u64 + 1, row.len() as u64),
                                    "{name}, lane {k}, {id:?} in 1/{of}"
                                ),
                                Some(None) => *unknown += 1,
                                None => {}
                            }
                        }
                    }
                }
            }
            assert_eq!(unknown[1..], [0, 0], "{name}");
            assert_eq!(unknown[0] > 0, name == "long", "{name}: {unknown:?}");
        }
    }

    /// Ahead of the pass nobody has counted what comes before an item: its place isn't known until
    /// the pass has been there. A record's checkpoints give the items at once, where they are all
    /// that can be taken from it.
    #[test]
    fn an_items_place_ahead_of_the_pass_isnt_known_yet() {
        let made = r#"
[[decode]]
id = "cjtag"
decoder = "cjtag"
version = 1
inputs = { TCKC = "TCKC", TMSC = "TMSC" }
"#;
        let now = format!("{made}settings = {{ tdo_at_least = \"200 ns\" }}\n");
        let file = sample("cjtag");
        let rows = whole_rows(&opened(file.clone(), None), &now).swap_remove(0);
        let row = rows.into_iter().max_by_key(Vec::len).unwrap();
        let rec = opened(recorded(&file, made, 1 << 9), None);
        let mut r = bound(&rec, &now);
        let at = rec.length() * 3 / 4;
        let window = at..at + 900;
        r.ask(&asked(&window)).unwrap();
        let (mut waited, mut placed) = (0, 0);
        loop {
            let more = r.host.step().unwrap() | r.after_step();
            for (n, id) in row.iter().enumerate() {
                let held = r.source(0, &window).items.contains_key(id);
                match r.nth(0, &window, id) {
                    Some((nth, of)) => {
                        placed += 1;
                        assert_eq!(nth, n as u64 + 1, "{id:?}");
                        assert!(of <= row.len() as u64);
                    }
                    None => waited += usize::from(held),
                }
            }
            if !more {
                break;
            }
        }
        assert!(waited > 0 && placed > 0, "{waited} waited, {placed} placed");
    }

    /// Who drove the wire over each item, from what paints it. A decoder that reads its wires
    /// apart says nothing.
    #[test]
    fn the_wire_an_item_is_on_has_its_drivers() {
        let drivers = |file: Vec<u8>, recipe: &str, start: &str| {
            let rec = opened(file, None);
            let mut r = bound(&rec, recipe);
            let whole = 0..rec.length();
            r.ask(&asked(&whole)).unwrap();
            while r.host.step().unwrap() | r.after_step() {}
            let (lane, items) = (&r.lanes[0], r.source(0, &whole).items);
            let heading = |i: &Item| crate::heading(&lane.schema, &lane.labels, items, i);
            let item = items.values().find(|i| heading(i).starts_with(start));
            let item = item.unwrap();
            let span =
                lane.map.axis_saturating(item.start)..lane.map.axis_saturating(item.end.unwrap());
            let (wire, by) = r.drivers(0, &whole, &span)?;
            Some((wire, wire_did(true, 9, false, Some(&by))))
        };
        let read = drivers(swd(20), WIRE, "Read AP");
        let (wire, did) = read.unwrap();
        assert_eq!((&*wire, &*did), ("SWDIO", "probe, then target, then probe"));
        let spi = drivers(sample("spi"), SPI, "");
        assert_eq!(spi, None);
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
